// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A zero-copy, single-pass JSON reader that writes a flat tape.
//!
//! The whole input is scanned exactly once into one preallocated `Vec<Node>`
//! (the tape). Every node is 16 bytes; containers record where their subtree
//! ends, so skipping a value is O(1) and nothing is ever re-scanned. Strings
//! are borrowed straight out of the source (`&'src str`) unless they contain an
//! escape, in which case they are decoded once into a single side buffer that
//! is also preallocated. No `serde_json::Value`, no per-node allocation, no
//! intermediate tree: the A2UI lowering reads the tape directly while it writes
//! protobuf into the screen's arena.
//!
//! The reader also accepts a *sequence* of top-level values (JSONL, or values
//! concatenated with whitespace), which is how A2UI streams are written.
//!
//! Untrusted input: depth is bounded by [`MAX_DEPTH`] and the input size by
//! [`MAX_INPUT_BYTES`], so a hostile agent can neither overflow the stack nor
//! make the tape unbounded.

/// The deepest container nesting accepted. A2UI payloads are shallow (a
/// message envelope, a component list, a component, a dynamic value); 128
/// leaves ample room for deeply nested data models while keeping the
/// recursive descent far from any stack limit.
pub const MAX_DEPTH: usize = 128;

/// The largest input accepted (16 MiB). Tape offsets are `u32`.
pub const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;

/// One tape entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Node {
    Null,
    Bool(bool),
    /// A number, kept as its source text `[start, end)` and parsed on demand.
    Num {
        start: u32,
        end: u32,
    },
    /// A string. `decoded == false`: `[start, end)` indexes the source and is
    /// the text between the quotes. `decoded == true`: it indexes the side
    /// buffer holding the unescaped text.
    Str {
        start: u32,
        end: u32,
        decoded: bool,
    },
    /// An array of `len` values; its subtree ends (exclusive) at tape index `end`.
    Arr {
        len: u32,
        end: u32,
    },
    /// An object of `len` members, each a key `Str` followed by its value.
    Obj {
        len: u32,
        end: u32,
    },
}

/// A parse failure, with the byte offset it was detected at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    pub offset: usize,
    pub message: String,
}

impl JsonError {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Self { offset, message: message.into() }
    }

    /// 1-based `(line, column)` of [`JsonError::offset`] in `src`.
    pub fn line_col(&self, src: &str) -> (usize, usize) {
        let upto = &src.as_bytes()[..self.offset.min(src.len())];
        let line = upto.iter().filter(|&&b| b == b'\n').count() + 1;
        let col = upto.iter().rev().take_while(|&&b| b != b'\n').count() + 1;
        (line, col)
    }
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (at byte {})", self.message, self.offset)
    }
}

/// A parsed document: the source, its tape and the roots of every top-level
/// value in order.
pub struct Doc<'src> {
    src: &'src str,
    nodes: Vec<Node>,
    decoded: String,
    roots: Vec<u32>,
}

impl<'src> Doc<'src> {
    /// Parses one or more whitespace-separated JSON values from `src`.
    pub fn parse(src: &'src str) -> Result<Self, JsonError> {
        if src.len() > MAX_INPUT_BYTES {
            return Err(JsonError::new(0, "input exceeds the 16 MiB A2UI payload limit"));
        }
        // A JSON value costs at least ~2 source bytes per tape node in the
        // densest realistic case (`[1,2,3]`); A2UI is far sparser (long keys
        // and strings), so `len / 8` is a capacity that almost never grows.
        let mut parser = Parser {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            nodes: Vec::with_capacity(src.len() / 8 + 8),
            decoded: String::new(),
        };
        let mut roots = Vec::with_capacity(4);
        parser.skip_ws();
        // A UTF-8 byte-order mark is tolerated at the very start.
        if parser.bytes[parser.pos..].starts_with(b"\xEF\xBB\xBF") {
            parser.pos += 3;
            parser.skip_ws();
        }
        while parser.pos < parser.bytes.len() {
            roots.push(parser.nodes.len() as u32);
            parser.value(0)?;
            parser.skip_ws();
            // JSONL tolerates (and some writers emit) a comma between records.
            if parser.peek() == Some(b',') {
                parser.pos += 1;
                parser.skip_ws();
            }
        }
        Ok(Self { src, nodes: parser.nodes, decoded: parser.decoded, roots })
    }

    /// Every top-level value, in source order.
    pub fn roots(&self) -> impl Iterator<Item = Value<'_>> + '_ {
        self.roots.iter().map(move |&idx| Value { doc: self, idx })
    }

    /// The number of top-level values.
    pub fn root_count(&self) -> usize {
        self.roots.len()
    }

    /// The tape length (for tests and capacity diagnostics).
    #[cfg(test)]
    pub(crate) fn tape_len(&self) -> usize {
        self.nodes.len()
    }

    fn str_at(&self, start: u32, end: u32, decoded: bool) -> &str {
        let (s, e) = (start as usize, end as usize);
        if decoded {
            &self.decoded[s..e]
        } else {
            &self.src[s..e]
        }
    }

    /// The tape index just past the subtree rooted at `idx`.
    fn subtree_end(&self, idx: u32) -> u32 {
        match self.nodes[idx as usize] {
            Node::Arr { end, .. } | Node::Obj { end, .. } => end,
            _ => idx + 1,
        }
    }
}

/// A borrowed handle to one value in a [`Doc`]. `Copy` and two words wide.
#[derive(Clone, Copy)]
pub struct Value<'d> {
    doc: &'d Doc<'d>,
    idx: u32,
}

impl std::fmt::Debug for Value<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_json())
    }
}

impl<'d> Value<'d> {
    fn node(&self) -> Node {
        self.doc.nodes[self.idx as usize]
    }

    /// A stable identity for this value within its document.
    pub fn tape_index(&self) -> u32 {
        self.idx
    }

    pub fn is_null(&self) -> bool {
        matches!(self.node(), Node::Null)
    }

    pub fn is_object(&self) -> bool {
        matches!(self.node(), Node::Obj { .. })
    }

    pub fn is_array(&self) -> bool {
        matches!(self.node(), Node::Arr { .. })
    }

    pub fn is_string(&self) -> bool {
        matches!(self.node(), Node::Str { .. })
    }

    pub fn is_number(&self) -> bool {
        matches!(self.node(), Node::Num { .. })
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.node() {
            Node::Bool(b) => Some(b),
            _ => None,
        }
    }

    /// The string, borrowed from the source when it had no escapes.
    pub fn as_str(&self) -> Option<&'d str> {
        match self.node() {
            Node::Str { start, end, decoded } => Some(self.doc.str_at(start, end, decoded)),
            _ => None,
        }
    }

    /// The number's source text (`-1.5e3`).
    pub fn number_text(&self) -> Option<&'d str> {
        match self.node() {
            Node::Num { start, end } => Some(&self.doc.src[start as usize..end as usize]),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        self.number_text().and_then(|t| t.parse::<f64>().ok())
    }

    /// The number as an `i64` when its source text is an integer literal.
    pub fn as_i64(&self) -> Option<i64> {
        let t = self.number_text()?;
        if t.bytes().any(|b| matches!(b, b'.' | b'e' | b'E')) {
            return None;
        }
        t.parse::<i64>().ok()
    }

    /// The member `key` of an object (the last one, if repeated, as JSON
    /// parsers conventionally resolve duplicates).
    pub fn get(&self, key: &str) -> Option<Value<'d>> {
        let mut found = None;
        for (k, v) in self.members() {
            if k == key {
                found = Some(v);
            }
        }
        found
    }

    /// Number of elements (arrays) or members (objects); 0 otherwise.
    pub fn len(&self) -> usize {
        match self.node() {
            Node::Arr { len, .. } | Node::Obj { len, .. } => len as usize,
            _ => 0,
        }
    }

    /// The elements of an array (empty for any other value).
    pub fn elements(&self) -> Elements<'d> {
        match self.node() {
            Node::Arr { len, .. } => Elements { doc: self.doc, next: self.idx + 1, left: len },
            _ => Elements { doc: self.doc, next: 0, left: 0 },
        }
    }

    /// The `(key, value)` members of an object (empty for any other value).
    pub fn members(&self) -> Members<'d> {
        match self.node() {
            Node::Obj { len, .. } => Members { doc: self.doc, next: self.idx + 1, left: len },
            _ => Members { doc: self.doc, next: 0, left: 0 },
        }
    }

    /// Whether two values (possibly from different documents) are equal as
    /// JSON values. Object member order is significant only through
    /// duplicate resolution, which A2UI never relies on.
    pub fn json_eq(&self, other: &Value<'_>) -> bool {
        match (self.node(), other.node()) {
            (Node::Null, Node::Null) => true,
            (Node::Bool(a), Node::Bool(b)) => a == b,
            (Node::Num { .. }, Node::Num { .. }) => match (self.as_f64(), other.as_f64()) {
                (Some(a), Some(b)) => a == b,
                _ => false,
            },
            (Node::Str { .. }, Node::Str { .. }) => self.as_str() == other.as_str(),
            (Node::Arr { len: a, .. }, Node::Arr { len: b, .. }) => {
                a == b && self.elements().zip(other.elements()).all(|(x, y)| x.json_eq(&y))
            }
            (Node::Obj { len: a, .. }, Node::Obj { len: b, .. }) => {
                a == b
                    && self
                        .members()
                        .all(|(k, v)| other.get(k).map(|ov| v.json_eq(&ov)).unwrap_or(false))
            }
            _ => false,
        }
    }

    /// Re-serializes the value as compact JSON (diagnostics, tests, and the
    /// rare owned copy a streaming session needs).
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(64);
        self.write_json(&mut out);
        out
    }

    pub fn write_json(&self, out: &mut String) {
        match self.node() {
            Node::Null => out.push_str("null"),
            Node::Bool(b) => out.push_str(if b { "true" } else { "false" }),
            Node::Num { .. } => out.push_str(self.number_text().unwrap_or("0")),
            Node::Str { .. } => write_json_string(out, self.as_str().unwrap_or("")),
            Node::Arr { .. } => {
                out.push('[');
                for (i, el) in self.elements().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    el.write_json(out);
                }
                out.push(']');
            }
            Node::Obj { .. } => {
                out.push('{');
                for (i, (k, v)) in self.members().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_string(out, k);
                    out.push(':');
                    v.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

/// Writes `s` as a JSON string literal.
pub fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Iterator over array elements.
pub struct Elements<'d> {
    doc: &'d Doc<'d>,
    next: u32,
    left: u32,
}

impl<'d> Iterator for Elements<'d> {
    type Item = Value<'d>;
    fn next(&mut self) -> Option<Value<'d>> {
        if self.left == 0 {
            return None;
        }
        let v = Value { doc: self.doc, idx: self.next };
        self.next = self.doc.subtree_end(self.next);
        self.left -= 1;
        Some(v)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left as usize, Some(self.left as usize))
    }
}

/// Iterator over object members.
pub struct Members<'d> {
    doc: &'d Doc<'d>,
    next: u32,
    left: u32,
}

impl<'d> Iterator for Members<'d> {
    type Item = (&'d str, Value<'d>);
    fn next(&mut self) -> Option<(&'d str, Value<'d>)> {
        if self.left == 0 {
            return None;
        }
        let key = match self.doc.nodes[self.next as usize] {
            Node::Str { start, end, decoded } => self.doc.str_at(start, end, decoded),
            _ => "",
        };
        let v = Value { doc: self.doc, idx: self.next + 1 };
        self.next = self.doc.subtree_end(self.next + 1);
        self.left -= 1;
        Some((key, v))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left as usize, Some(self.left as usize))
    }
}

struct Parser<'src> {
    src: &'src str,
    bytes: &'src [u8],
    pos: usize,
    nodes: Vec<Node>,
    decoded: String,
}

impl Parser<'_> {
    #[inline]
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    #[inline]
    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<(), JsonError> {
        if depth > MAX_DEPTH {
            return Err(JsonError::new(self.pos, "JSON nesting exceeds the maximum depth of 128"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => {
                let node = self.string()?;
                self.nodes.push(node);
                Ok(())
            }
            Some(b't') => self.literal(b"true", Node::Bool(true)),
            Some(b'f') => self.literal(b"false", Node::Bool(false)),
            Some(b'n') => self.literal(b"null", Node::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b) => {
                Err(JsonError::new(self.pos, format!("unexpected character '{}'", b as char)))
            }
            None => Err(JsonError::new(self.pos, "unexpected end of input")),
        }
    }

    fn literal(&mut self, word: &[u8], node: Node) -> Result<(), JsonError> {
        if self.bytes[self.pos..].starts_with(word) {
            self.pos += word.len();
            self.nodes.push(node);
            Ok(())
        } else {
            Err(JsonError::new(self.pos, "invalid literal"))
        }
    }

    fn number(&mut self) -> Result<(), JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let int_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == int_start {
            return Err(JsonError::new(self.pos, "expected digits"));
        }
        if self.bytes[int_start] == b'0' && self.pos - int_start > 1 {
            return Err(JsonError::new(int_start, "leading zeros are not allowed"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac {
                return Err(JsonError::new(self.pos, "expected fraction digits"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp {
                return Err(JsonError::new(self.pos, "expected exponent digits"));
            }
        }
        self.nodes.push(Node::Num { start: start as u32, end: self.pos as u32 });
        Ok(())
    }

    /// Scans a string starting at the opening quote. Escape-free strings are
    /// recorded as a source range (zero-copy); others are decoded once.
    fn string(&mut self) -> Result<Node, JsonError> {
        debug_assert_eq!(self.peek(), Some(b'"'));
        self.pos += 1;
        let start = self.pos;
        loop {
            match self.peek() {
                Some(b'"') => {
                    let end = self.pos;
                    self.pos += 1;
                    return Ok(Node::Str { start: start as u32, end: end as u32, decoded: false });
                }
                Some(b'\\') => break,
                Some(b) if b < 0x20 => {
                    return Err(JsonError::new(self.pos, "unescaped control character in string"))
                }
                Some(_) => self.pos += 1,
                None => return Err(JsonError::new(start, "unterminated string")),
            }
        }
        // Slow path: copy the clean prefix, then decode escapes.
        let dstart = self.decoded.len();
        self.decoded.push_str(&self.src[start..self.pos]);
        loop {
            match self.peek() {
                Some(b'"') => {
                    self.pos += 1;
                    let dend = self.decoded.len();
                    return Ok(Node::Str { start: dstart as u32, end: dend as u32, decoded: true });
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let esc = self.peek().ok_or_else(|| JsonError::new(self.pos, "bad escape"))?;
                    self.pos += 1;
                    match esc {
                        b'"' => self.decoded.push('"'),
                        b'\\' => self.decoded.push('\\'),
                        b'/' => self.decoded.push('/'),
                        b'b' => self.decoded.push('\u{8}'),
                        b'f' => self.decoded.push('\u{c}'),
                        b'n' => self.decoded.push('\n'),
                        b'r' => self.decoded.push('\r'),
                        b't' => self.decoded.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let c = if (0xD800..0xDC00).contains(&hi) {
                                if !self.bytes[self.pos..].starts_with(b"\\u") {
                                    return Err(JsonError::new(self.pos, "lone high surrogate"));
                                }
                                self.pos += 2;
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return Err(JsonError::new(self.pos, "invalid low surrogate"));
                                }
                                char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00))
                            } else {
                                char::from_u32(hi)
                            };
                            self.decoded.push(
                                c.ok_or_else(|| JsonError::new(self.pos, "invalid \\u escape"))?,
                            );
                        }
                        _ => return Err(JsonError::new(self.pos - 1, "invalid escape")),
                    }
                }
                Some(b) if b < 0x20 => {
                    return Err(JsonError::new(self.pos, "unescaped control character in string"))
                }
                Some(_) => {
                    // Copy the run up to the next quote or backslash in one go.
                    let run_start = self.pos;
                    while let Some(b) = self.peek() {
                        if b == b'"' || b == b'\\' || b < 0x20 {
                            break;
                        }
                        self.pos += 1;
                    }
                    self.decoded.push_str(&self.src[run_start..self.pos]);
                }
                None => return Err(JsonError::new(start, "unterminated string")),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let digits = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| JsonError::new(self.pos, "truncated \\u escape"))?;
        let mut v = 0u32;
        for &d in digits {
            let n = (d as char)
                .to_digit(16)
                .ok_or_else(|| JsonError::new(self.pos, "invalid hex digit in \\u escape"))?;
            v = v * 16 + n;
        }
        self.pos += 4;
        Ok(v)
    }

    fn array(&mut self, depth: usize) -> Result<(), JsonError> {
        let slot = self.nodes.len();
        self.nodes.push(Node::Arr { len: 0, end: 0 });
        self.pos += 1;
        let mut len = 0u32;
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
        } else {
            loop {
                self.value(depth + 1)?;
                len += 1;
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return Err(JsonError::new(self.pos, "expected ',' or ']' in array")),
                }
            }
        }
        self.nodes[slot] = Node::Arr { len, end: self.nodes.len() as u32 };
        Ok(())
    }

    fn object(&mut self, depth: usize) -> Result<(), JsonError> {
        let slot = self.nodes.len();
        self.nodes.push(Node::Obj { len: 0, end: 0 });
        self.pos += 1;
        let mut len = 0u32;
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
        } else {
            loop {
                self.skip_ws();
                if self.peek() != Some(b'"') {
                    return Err(JsonError::new(self.pos, "expected a string key"));
                }
                let key = self.string()?;
                self.nodes.push(key);
                self.skip_ws();
                if self.peek() != Some(b':') {
                    return Err(JsonError::new(self.pos, "expected ':' after key"));
                }
                self.pos += 1;
                self.value(depth + 1)?;
                len += 1;
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return Err(JsonError::new(self.pos, "expected ',' or '}' in object")),
                }
            }
        }
        self.nodes[slot] = Node::Obj { len, end: self.nodes.len() as u32 };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrows_plain_strings_and_decodes_escaped_ones() {
        let src = r#"{"a":"plain","b":"esc\"aped\u00e9","c":[1,-2.5e1,true,null]}"#;
        let doc = Doc::parse(src).unwrap();
        let root = doc.roots().next().unwrap();
        let a = root.get("a").unwrap().as_str().unwrap();
        // Zero-copy: the slice points into `src`.
        let src_range = src.as_bytes().as_ptr_range();
        assert!(src_range.contains(&a.as_ptr()));
        assert_eq!(root.get("b").unwrap().as_str(), Some("esc\"apedé"));
        let c: Vec<_> = root.get("c").unwrap().elements().collect();
        assert_eq!(c[0].as_i64(), Some(1));
        assert_eq!(c[1].as_f64(), Some(-25.0));
        assert_eq!(c[1].as_i64(), None);
        assert_eq!(c[2].as_bool(), Some(true));
        assert!(c[3].is_null());
    }

    #[test]
    fn skipping_is_constant_time_over_nested_values() {
        let doc = Doc::parse(r#"{"x":{"deep":[[1,[2]],{"k":3}]},"y":7}"#).unwrap();
        let root = doc.roots().next().unwrap();
        assert_eq!(root.get("y").unwrap().as_i64(), Some(7));
        assert_eq!(root.len(), 2);
    }

    #[test]
    fn parses_jsonl_streams() {
        let src = "{\"a\":1}\n{\"b\":2}\n\n[3]\n";
        let doc = Doc::parse(src).unwrap();
        assert_eq!(doc.root_count(), 3);
        let roots: Vec<_> = doc.roots().map(|r| r.to_json()).collect();
        assert_eq!(roots, vec!["{\"a\":1}", "{\"b\":2}", "[3]"]);
    }

    #[test]
    fn surrogate_pairs_decode() {
        let doc = Doc::parse(r#""\ud83c\udf55""#).unwrap();
        assert_eq!(doc.roots().next().unwrap().as_str(), Some("🍕"));
    }

    #[test]
    fn rejects_malformed_input_with_offsets() {
        for bad in ["{", "[1,]", "{\"a\" 1}", "01", "\"\\x\"", "tru", "{\"a\":1,}", "\"\u{1}\""] {
            assert!(Doc::parse(bad).is_err(), "{:?} should fail", bad);
        }
        let err = Doc::parse("{\n  \"a\": ?\n}").err().unwrap();
        assert_eq!(err.line_col("{\n  \"a\": ?\n}"), (2, 8));
    }

    #[test]
    fn depth_is_bounded() {
        let deep = "[".repeat(MAX_DEPTH + 5) + &"]".repeat(MAX_DEPTH + 5);
        assert!(Doc::parse(&deep).is_err());
        let ok = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
        assert!(Doc::parse(&ok).is_ok());
    }

    #[test]
    fn json_eq_and_roundtrip() {
        let a = Doc::parse(r#"{"x":[1,{"y":"z"}],"n":1.0}"#).unwrap();
        let b = Doc::parse(r#"{"n":1,"x":[1,{"y":"z"}]}"#).unwrap();
        let (ra, rb) = (a.roots().next().unwrap(), b.roots().next().unwrap());
        assert!(ra.json_eq(&rb));
        assert_eq!(ra.to_json(), r#"{"x":[1,{"y":"z"}],"n":1.0}"#);
    }

    #[test]
    fn tape_is_preallocated_and_flat() {
        let src = r#"{"components":[{"id":"root","component":"Text","text":"hi"}]}"#;
        let doc = Doc::parse(src).unwrap();
        // 1 obj + key + arr + obj + 3*(key+value)
        assert_eq!(doc.tape_len(), 1 + 1 + 1 + 1 + 6);
    }
}
