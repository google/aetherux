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

//! A2UI Express v1.0 (`.a2ui`) front-end and decompiler.
//!
//! Compiles the compact A2UI Express v1.0 DSL (`<a2ui> ... </a2ui>`) into
//! A2UI v1.0 JSON/JSONL messages for [`crate::compile`] and
//! [`crate::session::Session`], and decompiles A2UI v1.0 JSON/JSONL surfaces
//! back into canonical A2UI Express v1.0 DSL.
//!
//! Supported A2UI Express v1.0 features:
//! * Sentinel tags (`<a2ui> ... </a2ui>`) and markdown code fences
//! * Line and block comments (`#`, `//`, `--`, `/* ... */`)
//! * Surface declarations (`surface("id", catalogId="...", sendDataModel=true, theme={...})`)
//! * Positional and keyword component constructors (`var = Comp(arg1, _, k=v)`)
//! * Inline nested component flattening (`Card(Column([Text("Hello")]))`)
//! * Data model assignments (`$/path/to/key = value`)
//! * Data bindings (`$/abs/path`, `$rel/path`, `$`) -> `{"@path": "..."}`
//! * Dynamic list templates (`_template($/list, itemTpl)`) -> `{"path": "/list", "componentId":
//!   "itemTpl"}`
//! * Action events (`Event("name", {k: v}, userMessage=...)`) -> `{"event": {"name": "name",
//!   "context": {...}}}`
//! * Validation checks (`?required("msg")`, `[?email("msg"), ...]`) with automatic sibling `value`
//!   binding injection
//! * Basic catalog functions (`formatString`, `formatDate`, `formatCurrency`, `formatNumber`,
//!   `pluralize`, `openUrl`, `and`, `or`, `not`, `required`, `email`, `regex`, `length`, `numeric`)
//! * Custom catalog and native-view components (`Lottie(src="...", loop=true)`)

use std::collections::BTreeMap;

use crate::json::{write_json_string, Doc, Value};
use crate::model::{self, BASIC_CATALOG_ID, PROTOCOL_VERSION};

const DEFAULT_SURFACE_ID: &str = "main";
const OPEN_TAG: &str = "<a2ui>";
const CLOSE_TAG: &str = "</a2ui>";

type JMap = BTreeMap<String, JVal>;

#[derive(Clone, Debug, PartialEq)]
enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(JMap),
}

impl JVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_object(&self) -> Option<&JMap> {
        match self {
            Self::Obj(m) => Some(m),
            _ => None,
        }
    }

    fn as_object_mut(&mut self) -> Option<&mut JMap> {
        match self {
            Self::Obj(m) => Some(m),
            _ => None,
        }
    }

    fn is_object(&self) -> bool {
        matches!(self, Self::Obj(_))
    }

    fn get(&self, key: &str) -> Option<&JVal> {
        self.as_object()?.get(key)
    }

    fn write_json(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Self::Int(i) => out.push_str(&i.to_string()),
            Self::Float(f) => {
                if !f.is_finite() {
                    out.push_str("null");
                } else if f.fract() == 0.0 && f.abs() < 1e15 {
                    out.push_str(&format!("{f:.1}"));
                } else {
                    out.push_str(&f.to_string());
                }
            }
            Self::Str(s) => write_json_string(out, s),
            Self::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Self::Obj(map) => {
                out.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PropKind {
    Any,
    String,
    Number,
    Bool,
    Ref,
    RefOrTemplate,
    TabsArray,
    OptionsArray,
    Action,
}

struct ExpressComponentSpec {
    name: &'static str,
    props: &'static [(&'static str, PropKind)],
    required: &'static [&'static str],
    checkable: bool,
}

struct ExpressFunctionSpec {
    name: &'static str,
    props: &'static [(&'static str, PropKind)],
    required: &'static [&'static str],
}

const COMPONENT_SPECS: &[ExpressComponentSpec] = &[
    ExpressComponentSpec {
        name: "AudioPlayer",
        props: &[
            ("url", PropKind::String),
            ("description", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["url"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Button",
        props: &[
            ("child", PropKind::Ref),
            ("variant", PropKind::String),
            ("action", PropKind::Action),
            ("weight", PropKind::Number),
        ],
        required: &["child", "action"],
        checkable: true,
    },
    ExpressComponentSpec {
        name: "Card",
        props: &[("child", PropKind::Ref), ("weight", PropKind::Number)],
        required: &["child"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "CheckBox",
        props: &[
            ("label", PropKind::String),
            ("value", PropKind::Bool),
            ("weight", PropKind::Number),
        ],
        required: &["label", "value"],
        checkable: true,
    },
    ExpressComponentSpec {
        name: "ChoicePicker",
        props: &[
            ("label", PropKind::String),
            ("variant", PropKind::String),
            ("options", PropKind::OptionsArray),
            ("value", PropKind::Any),
            ("displayStyle", PropKind::String),
            ("filterable", PropKind::Bool),
            ("weight", PropKind::Number),
        ],
        required: &["options", "value"],
        checkable: true,
    },
    ExpressComponentSpec {
        name: "Column",
        props: &[
            ("children", PropKind::RefOrTemplate),
            ("justify", PropKind::String),
            ("align", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["children"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "DateTimeInput",
        props: &[
            ("value", PropKind::String),
            ("enableDate", PropKind::Bool),
            ("enableTime", PropKind::Bool),
            ("min", PropKind::String),
            ("max", PropKind::String),
            ("label", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["value"],
        checkable: true,
    },
    ExpressComponentSpec {
        name: "Divider",
        props: &[("axis", PropKind::String), ("weight", PropKind::Number)],
        required: &[],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Icon",
        props: &[("name", PropKind::Any), ("weight", PropKind::Number)],
        required: &["name"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Image",
        props: &[
            ("url", PropKind::String),
            ("description", PropKind::String),
            ("fit", PropKind::String),
            ("variant", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["url"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "List",
        props: &[
            ("children", PropKind::RefOrTemplate),
            ("direction", PropKind::String),
            ("align", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["children"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Modal",
        props: &[
            ("trigger", PropKind::Ref),
            ("content", PropKind::Ref),
            ("weight", PropKind::Number),
        ],
        required: &["trigger", "content"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Row",
        props: &[
            ("children", PropKind::RefOrTemplate),
            ("justify", PropKind::String),
            ("align", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["children"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Slider",
        props: &[
            ("label", PropKind::String),
            ("min", PropKind::Number),
            ("max", PropKind::Number),
            ("value", PropKind::Number),
            ("steps", PropKind::Number),
            ("weight", PropKind::Number),
        ],
        required: &["value", "max"],
        checkable: true,
    },
    ExpressComponentSpec {
        name: "Tabs",
        props: &[("tabs", PropKind::TabsArray), ("weight", PropKind::Number)],
        required: &["tabs"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "Text",
        props: &[
            ("text", PropKind::String),
            ("variant", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["text"],
        checkable: false,
    },
    ExpressComponentSpec {
        name: "TextField",
        props: &[
            ("label", PropKind::String),
            ("value", PropKind::Any),
            ("placeholder", PropKind::String),
            ("variant", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["label"],
        checkable: true,
    },
    ExpressComponentSpec {
        name: "Video",
        props: &[
            ("url", PropKind::String),
            ("posterUrl", PropKind::String),
            ("weight", PropKind::Number),
        ],
        required: &["url"],
        checkable: false,
    },
];

const FUNCTION_SPECS: &[ExpressFunctionSpec] = &[
    ExpressFunctionSpec { name: "and", props: &[("values", PropKind::Any)], required: &["values"] },
    ExpressFunctionSpec {
        name: "email",
        props: &[("value", PropKind::String)],
        required: &["value"],
    },
    ExpressFunctionSpec {
        name: "formatCurrency",
        props: &[
            ("value", PropKind::Number),
            ("currency", PropKind::String),
            ("decimals", PropKind::Number),
            ("grouping", PropKind::Bool),
        ],
        required: &["currency", "value"],
    },
    ExpressFunctionSpec {
        name: "formatDate",
        props: &[("value", PropKind::String), ("format", PropKind::String)],
        required: &["format", "value"],
    },
    ExpressFunctionSpec {
        name: "formatNumber",
        props: &[
            ("value", PropKind::Number),
            ("decimals", PropKind::Number),
            ("grouping", PropKind::Bool),
        ],
        required: &["value"],
    },
    ExpressFunctionSpec {
        name: "formatString",
        props: &[("value", PropKind::String)],
        required: &["value"],
    },
    ExpressFunctionSpec {
        name: "length",
        props: &[("value", PropKind::String), ("min", PropKind::Number), ("max", PropKind::Number)],
        required: &["value"],
    },
    ExpressFunctionSpec { name: "not", props: &[("value", PropKind::Bool)], required: &["value"] },
    ExpressFunctionSpec {
        name: "numeric",
        props: &[("value", PropKind::Number), ("min", PropKind::Number), ("max", PropKind::Number)],
        required: &["value"],
    },
    ExpressFunctionSpec {
        name: "openUrl",
        props: &[("url", PropKind::String)],
        required: &["url"],
    },
    ExpressFunctionSpec { name: "or", props: &[("values", PropKind::Any)], required: &["values"] },
    ExpressFunctionSpec {
        name: "pluralize",
        props: &[
            ("value", PropKind::Number),
            ("zero", PropKind::String),
            ("one", PropKind::String),
            ("two", PropKind::String),
            ("few", PropKind::String),
            ("many", PropKind::String),
            ("other", PropKind::String),
        ],
        required: &["value", "other"],
    },
    ExpressFunctionSpec {
        name: "regex",
        props: &[("value", PropKind::String), ("pattern", PropKind::String)],
        required: &["value", "pattern"],
    },
    ExpressFunctionSpec {
        name: "required",
        props: &[("value", PropKind::Any)],
        required: &["value"],
    },
];

fn find_component_spec(name: &str) -> Option<&'static ExpressComponentSpec> {
    COMPONENT_SPECS.iter().find(|s| s.name == name)
}

fn find_function_spec(name: &str) -> Option<&'static ExpressFunctionSpec> {
    FUNCTION_SPECS.iter().find(|s| s.name == name)
}

#[derive(Clone, Debug)]
enum NumLit {
    Int(i64),
    Float(f64),
}

#[derive(Clone, Debug)]
enum Expr {
    String(String),
    Number(NumLit),
    Bool(bool),
    Null,
    Placeholder,
    Var(String),
    Path(String),
    Check { name: String, args: Vec<Expr>, kwargs: Vec<(String, Expr)> },
    Call { name: String, args: Vec<Expr>, kwargs: Vec<(String, Expr)> },
    Array(Vec<Expr>),
    Map(Vec<(String, Expr)>),
}

#[derive(Clone, Debug)]
enum Target {
    Var(String),
    Path(String),
}

#[derive(Clone, Debug)]
enum Stmt {
    Assign { target: Target, value: Expr },
    Call { name: String, args: Vec<Expr>, kwargs: Vec<(String, Expr)> },
}

/// Returns `true` when `src` (or `file`) should be parsed as A2UI Express v1.0
/// DSL rather than JSON/JSONL.
///
/// Any input whose first non-whitespace character is `{` or `[` is always
/// treated as JSON/JSONL so malformed JSON diagnostics remain unchanged.
pub fn is_express_source(src: &str, file: &str) -> bool {
    let trimmed = src.trim_start_matches('\u{FEFF}').trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return false;
    }
    if file.ends_with(".a2ui") {
        return true;
    }
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.get(..6).is_some_and(|p| p.eq_ignore_ascii_case(OPEN_TAG))
        || trimmed.get(..7).is_some_and(|p| p.eq_ignore_ascii_case(CLOSE_TAG))
        || trimmed.starts_with("```")
        || trimmed.starts_with('#')
        || trimmed.starts_with("//")
        || trimmed.starts_with("--")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('$')
    {
        return true;
    }
    let bytes = trimmed.as_bytes();
    if Parser::is_ident_start(bytes[0]) {
        let mut i = 1;
        while i < bytes.len() && Parser::is_ident_continue(bytes[i]) {
            i += 1;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && matches!(bytes[i], b'=' | b'(') {
            return true;
        }
    }
    false
}

/// Counts non-empty, non-comment A2UI Express DSL lines (excluding `<a2ui>` /
/// `</a2ui>` sentinel tags and markdown code fences).
pub fn count_express_loc(raw_src: &str) -> usize {
    let body = extract_express_body(raw_src).unwrap_or_else(|_| raw_src.to_string());
    let mut loc = 0usize;
    let mut in_block_comment = false;
    for raw_line in body.lines() {
        let mut line = raw_line.trim();
        if in_block_comment {
            if let Some(end_idx) = line.find("*/") {
                in_block_comment = false;
                line = line[end_idx + 2..].trim();
            } else {
                continue;
            }
        }
        if line.starts_with("/*") {
            if let Some(end_idx) = line.find("*/") {
                line = line[end_idx + 2..].trim();
            } else {
                in_block_comment = true;
                continue;
            }
        }
        if line.is_empty()
            || line.eq_ignore_ascii_case(OPEN_TAG)
            || line.eq_ignore_ascii_case(CLOSE_TAG)
            || line.starts_with("```")
            || line.starts_with('#')
            || line.starts_with("//")
            || line.starts_with("--")
        {
            continue;
        }
        loc += 1;
    }
    loc
}

fn find_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let nlen = needle.len();
    if nlen == 0 || haystack.len() < nlen {
        return None;
    }
    let hbytes = haystack.as_bytes();
    let nbytes = needle.as_bytes();
    (0..=hbytes.len() - nlen).find(|&i| hbytes[i..i + nlen].eq_ignore_ascii_case(nbytes))
}

fn extract_express_body(raw_src: &str) -> Result<String, String> {
    if find_case_insensitive(raw_src, OPEN_TAG).is_some() {
        let mut blocks = Vec::new();
        let mut rest = raw_src;
        while let Some(start) = find_case_insensitive(rest, OPEN_TAG) {
            let after_open = &rest[start + OPEN_TAG.len()..];
            let Some(end) = find_case_insensitive(after_open, CLOSE_TAG) else {
                return Err("Unclosed <a2ui> tag: missing closing </a2ui> sentinel tag".to_string());
            };
            blocks.push(after_open[..end].trim());
            rest = &after_open[end + CLOSE_TAG.len()..];
        }
        return Ok(blocks.join("\n"));
    }
    if find_case_insensitive(raw_src, CLOSE_TAG).is_some() {
        return Err("Found closing </a2ui> tag without opening <a2ui> sentinel tag".to_string());
    }
    let trimmed = raw_src.trim();
    if let Some(after_fence) = trimmed.strip_prefix("```") {
        if let Some(nl) = after_fence.find('\n') {
            let inner = &after_fence[nl + 1..];
            if let Some(body) = inner.strip_suffix("```") {
                return Ok(body.trim().to_string());
            }
        }
    }
    Ok(trimmed.to_string())
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, bytes: src.as_bytes(), pos: 0 }
    }

    fn line_col(&self, offset: usize) -> (usize, usize) {
        let clamped = offset.min(self.src.len());
        let prefix = &self.src[..clamped];
        let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
        let last_nl = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
        let col = clamped - last_nl + 1;
        (line, col)
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, String> {
        let (line, col) = self.line_col(self.pos);
        Err(format!("Express syntax error at line {line}, column {col}: {}", msg.into()))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_at(&self, delta: usize) -> Option<u8> {
        self.bytes.get(self.pos + delta).copied()
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.src[self.pos..].starts_with(prefix)
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), String> {
        loop {
            while let Some(b) = self.peek() {
                if b.is_ascii_whitespace() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.starts_with("//") || self.starts_with("--") || self.peek() == Some(b'#') {
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            if self.starts_with("/*") {
                let open_pos = self.pos;
                self.pos += 2;
                if let Some(rel_end) = self.src[self.pos..].find("*/") {
                    self.pos += rel_end + 2;
                    continue;
                } else {
                    self.pos = open_pos;
                    return self.err("Unclosed block comment /* ... */");
                }
            }
            if self.starts_with("```") {
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            while self.peek() == Some(b';') {
                self.pos += 1;
                self.skip_ws_and_comments()?;
            }
            if self.pos >= self.src.len() {
                break;
            }
            stmts.push(self.parse_stmt()?);
            self.skip_ws_and_comments()?;
            while self.peek() == Some(b';') {
                self.pos += 1;
                self.skip_ws_and_comments()?;
            }
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        self.skip_ws_and_comments()?;
        if self.peek() == Some(b'$') {
            let path = self.parse_path()?;
            self.skip_ws_and_comments()?;
            if self.peek() != Some(b'=') {
                return self.err(format!("Expected '=' after data path '${path}'"));
            }
            self.pos += 1;
            let value = self.parse_expr()?;
            return Ok(Stmt::Assign { target: Target::Path(path), value });
        }

        let ident = self.parse_ident()?;
        self.skip_ws_and_comments()?;
        match self.peek() {
            Some(b'=') => {
                self.pos += 1;
                let value = self.parse_expr()?;
                Ok(Stmt::Assign { target: Target::Var(ident), value })
            }
            Some(b'(') => {
                let (args, kwargs) = self.parse_call_args()?;
                Ok(Stmt::Call { name: ident, args, kwargs })
            }
            _ => self
                .err(format!("Expected '=' or '(' after identifier '{ident}' at statement start")),
        }
    }

    fn is_ident_start(b: u8) -> bool {
        b.is_ascii_alphabetic() || b == b'_'
    }

    fn is_ident_continue(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_'
    }

    fn parse_ident(&mut self) -> Result<String, String> {
        self.skip_ws_and_comments()?;
        let Some(first) = self.peek() else {
            return self.err("Unexpected end of input while expecting identifier");
        };
        if !Self::is_ident_start(first) {
            return self.err(format!(
                "Unexpected character '{}' while expecting identifier",
                first as char
            ));
        }
        let start = self.pos;
        self.pos += 1;
        while let Some(b) = self.peek() {
            if Self::is_ident_continue(b) {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn parse_path(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'$') {
            return self.err("Expected '$' at start of data binding path");
        }
        self.pos += 1;
        if self.peek() == Some(b'{') {
            self.pos += 1;
            let start = self.pos;
            while let Some(b) = self.peek() {
                if b == b'}' {
                    let inner = self.src[start..self.pos].trim().to_string();
                    self.pos += 1;
                    return Ok(inner);
                }
                self.pos += 1;
            }
            return self.err("Unclosed '${...}' data path");
        }
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'-' | b'.' | b'~') {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.skip_ws_and_comments()?;
        let Some(b) = self.peek() else {
            return self.err("Unexpected end of input while expecting expression");
        };

        if matches!(b, b'r' | b'R') && self.peek_at(1) == Some(b'"') {
            return self.parse_string(true);
        }

        match b {
            b'"' | b'\'' => self.parse_string(false),
            b'$' => Ok(Expr::Path(self.parse_path()?)),
            b'?' => {
                self.pos += 1;
                let name = self.parse_ident()?;
                self.skip_ws_and_comments()?;
                if self.peek() == Some(b'(') {
                    let (args, kwargs) = self.parse_call_args()?;
                    Ok(Expr::Check { name, args, kwargs })
                } else {
                    Ok(Expr::Check { name, args: Vec::new(), kwargs: Vec::new() })
                }
            }
            b'[' => self.parse_array(),
            b'{' => self.parse_map(),
            b'+' | b'-' | b'.' | b'0'..=b'9' => self.parse_number(),
            _ if Self::is_ident_start(b) => {
                let ident = self.parse_ident()?;
                self.skip_ws_and_comments()?;
                if self.peek() == Some(b'(') {
                    let (args, kwargs) = self.parse_call_args()?;
                    return Ok(Expr::Call { name: ident, args, kwargs });
                }
                match ident.as_str() {
                    "true" => Ok(Expr::Bool(true)),
                    "false" => Ok(Expr::Bool(false)),
                    "null" => Ok(Expr::Null),
                    "_" => Ok(Expr::Placeholder),
                    _ => Ok(Expr::Var(ident)),
                }
            }
            _ => self.err(format!("Unexpected character '{}' in expression", b as char)),
        }
    }

    fn parse_string(&mut self, is_raw: bool) -> Result<Expr, String> {
        let start_pos = self.pos;
        if is_raw {
            self.pos += 1;
        }
        let quote = self.peek().unwrap_or(b'"');
        let is_triple = if quote == b'"' && self.starts_with("\"\"\"") {
            self.pos += 3;
            true
        } else {
            self.pos += 1;
            false
        };
        let content_start = self.pos;
        if is_triple {
            loop {
                if self.pos >= self.src.len() {
                    self.pos = start_pos;
                    return self.err("Unclosed triple-quoted string literal");
                }
                if self.starts_with("\"\"\"") {
                    let raw_slice = &self.src[content_start..self.pos];
                    self.pos += 3;
                    let val = if is_raw {
                        raw_slice.to_string()
                    } else {
                        unescape_express_string(raw_slice)
                    };
                    return Ok(Expr::String(val));
                }
                if !is_raw && self.peek() == Some(b'\\') && self.pos + 1 < self.src.len() {
                    self.pos += 2;
                } else {
                    self.pos += 1;
                }
            }
        } else {
            loop {
                let Some(ch) = self.peek() else {
                    self.pos = start_pos;
                    return self.err("Unclosed string literal");
                };
                if ch == quote {
                    let raw_slice = &self.src[content_start..self.pos];
                    self.pos += 1;
                    let val = if is_raw {
                        raw_slice.to_string()
                    } else {
                        unescape_express_string(raw_slice)
                    };
                    return Ok(Expr::String(val));
                }
                if ch == b'\\' && self.pos + 1 < self.src.len() {
                    self.pos += 2;
                } else {
                    self.pos += 1;
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<Expr, String> {
        let start = self.pos;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.pos += 1;
        }
        let mut has_digits = false;
        let mut is_float = false;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                has_digits = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    has_digits = true;
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        if !has_digits {
            self.pos = start;
            return self.err("Invalid numeric literal");
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.pos == exp_start {
                return self.err("Invalid exponent in numeric literal");
            }
        }
        let raw = &self.src[start..self.pos];
        let normalized = if let Some(rest) = raw.strip_prefix('+') {
            rest.to_string()
        } else if raw.starts_with('.') {
            format!("0{raw}")
        } else if let Some(rest) = raw.strip_prefix("-.") {
            format!("-0.{rest}")
        } else {
            raw.to_string()
        };

        if !is_float {
            if let Ok(i) = normalized.parse::<i64>() {
                return Ok(Expr::Number(NumLit::Int(i)));
            }
        }
        let f = normalized.parse::<f64>().map_err(|e| format!("Invalid number '{raw}': {e}"))?;
        if !f.is_finite() {
            return Err(format!("Non-finite number '{raw}'"));
        }
        Ok(Expr::Number(NumLit::Float(f)))
    }

    fn parse_call_args(&mut self) -> Result<(Vec<Expr>, Vec<(String, Expr)>), String> {
        if self.peek() != Some(b'(') {
            return self.err("Expected '(' to start argument list");
        }
        self.pos += 1;
        let mut args = Vec::new();
        let mut kwargs = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            if self.peek() == Some(b')') {
                self.pos += 1;
                break;
            }
            let saved_pos = self.pos;
            let mut is_kwarg = false;
            if let Some(b) = self.peek() {
                if Self::is_ident_start(b) {
                    if let Ok(key) = self.parse_ident() {
                        self.skip_ws_and_comments()?;
                        if self.peek() == Some(b'=') && self.peek_at(1) != Some(b'=') {
                            self.pos += 1;
                            let val = self.parse_expr()?;
                            kwargs.push((key, val));
                            is_kwarg = true;
                        }
                    }
                }
            }
            if !is_kwarg {
                self.pos = saved_pos;
                let expr = self.parse_expr()?;
                args.push(expr);
            }
            self.skip_ws_and_comments()?;
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b')') => {
                    self.pos += 1;
                    break;
                }
                _ => return self.err("Expected ',' or ')' in argument list"),
            }
        }
        Ok((args, kwargs))
    }

    fn parse_array(&mut self) -> Result<Expr, String> {
        if self.peek() != Some(b'[') {
            return self.err("Expected '[' to start array");
        }
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            if self.peek() == Some(b']') {
                self.pos += 1;
                break;
            }
            items.push(self.parse_expr()?);
            self.skip_ws_and_comments()?;
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return self.err("Expected ',' or ']' in array"),
            }
        }
        Ok(Expr::Array(items))
    }

    fn parse_map(&mut self) -> Result<Expr, String> {
        if self.peek() != Some(b'{') {
            return self.err("Expected '{' to start map");
        }
        self.pos += 1;
        let mut entries = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            if self.peek() == Some(b'}') {
                self.pos += 1;
                break;
            }
            let key = match self.peek() {
                Some(b'"' | b'\'') => match self.parse_string(false)? {
                    Expr::String(s) => s,
                    _ => unreachable!(),
                },
                Some(b) if Self::is_ident_start(b) => self.parse_ident()?,
                _ => return self.err("Expected identifier or string key in map"),
            };
            self.skip_ws_and_comments()?;
            if !matches!(self.peek(), Some(b':' | b'=')) {
                return self.err(format!("Expected ':' after map key '{key}'"));
            }
            self.pos += 1;
            let val = self.parse_expr()?;
            entries.push((key, val));
            self.skip_ws_and_comments()?;
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return self.err("Expected ',' or '}' in map"),
            }
        }
        Ok(Expr::Map(entries))
    }
}

fn unescape_express_string(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\'') => out.push('\''),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('b') => out.push('\u{0008}'),
                Some('f') => out.push('\u{000c}'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    let mut hex = String::with_capacity(4);
                    for _ in 0..4 {
                        if let Some(hc) = chars.clone().next() {
                            if hc.is_ascii_hexdigit() {
                                hex.push(hc);
                                let _ = chars.next();
                            } else {
                                break;
                            }
                        }
                    }
                    if hex.len() == 4 {
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(decoded) = char::from_u32(code) {
                                out.push(decoded);
                                continue;
                            }
                        }
                    }
                    out.push('\\');
                    out.push('u');
                    out.push_str(&hex);
                }
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Default)]
struct SurfaceScope {
    surface_id: Option<String>,
    explicit_surface: bool,
    catalog_id: Option<String>,
    send_data_model: Option<bool>,
    theme: Option<Expr>,
    is_update: bool,
    components: Vec<(String, Expr)>,
    data_assignments: Vec<(String, Expr)>,
    standalone_op: Option<Stmt>,
}

impl SurfaceScope {
    fn is_empty(&self) -> bool {
        self.surface_id.is_none()
            && self.components.is_empty()
            && self.data_assignments.is_empty()
            && self.standalone_op.is_none()
    }
}

/// Compiles A2UI Express v1.0 DSL text into a serialized A2UI v1.0 JSON
/// document (`{"messages": [...]}`).
pub fn compile_express_to_a2ui_json(raw_src: &str) -> Result<String, Vec<String>> {
    let messages = compile_express_messages(raw_src, false)?;
    let mut root = JMap::new();
    root.insert("messages".to_string(), JVal::Arr(messages));
    let mut out = String::with_capacity(512);
    JVal::Obj(root).write_json(&mut out);
    Ok(out)
}

/// Compiles A2UI Express v1.0 DSL text into newline-delimited A2UI v1.0 JSONL
/// messages. When `default_update` is `true` and a scope does not explicitly
/// invoke `surface(...)`, component and data assignments emit incremental
/// `updateComponents` / `updateDataModel` messages without re-creating the
/// surface.
pub fn compile_express_to_a2ui_jsonl(
    raw_src: &str,
    default_update: bool,
) -> Result<String, Vec<String>> {
    let messages = compile_express_messages(raw_src, default_update)?;
    let mut out = String::with_capacity(512);
    for msg in &messages {
        msg.write_json(&mut out);
        out.push('\n');
    }
    Ok(out)
}

fn compile_express_messages(raw_src: &str, default_update: bool) -> Result<Vec<JVal>, Vec<String>> {
    let body = extract_express_body(raw_src).map_err(|e| vec![e])?;
    if body.trim().is_empty() {
        return Err(vec!["A2UI Express source is empty".to_string()]);
    }
    let mut parser = Parser::new(&body);
    let stmts = parser.parse_program().map_err(|e| vec![e])?;
    if stmts.is_empty() {
        return Err(vec!["A2UI Express source contains no statements".to_string()]);
    }

    let mut scopes: Vec<SurfaceScope> = Vec::new();
    let mut current = SurfaceScope::default();
    let mut current_surface_id = DEFAULT_SURFACE_ID.to_string();

    for stmt in stmts {
        match &stmt {
            Stmt::Call { name, args, kwargs } if name == "surface" => {
                if !current.is_empty() {
                    scopes.push(current);
                    current = SurfaceScope::default();
                }
                current.explicit_surface = true;
                if let Some(Expr::String(sid)) = args.first() {
                    current_surface_id = sid.clone();
                }
                if let Some(Expr::String(cid)) = args.get(1) {
                    current.catalog_id = Some(cid.clone());
                }
                for (k, v) in kwargs {
                    match (k.as_str(), v) {
                        ("surfaceId", Expr::String(sid)) => current_surface_id = sid.clone(),
                        ("catalogId", Expr::String(cid)) => current.catalog_id = Some(cid.clone()),
                        ("sendDataModel", Expr::Bool(b)) => current.send_data_model = Some(*b),
                        ("theme", expr) => current.theme = Some(expr.clone()),
                        ("update", Expr::Bool(b)) => current.is_update = *b,
                        _ => {}
                    }
                }
                current.surface_id = Some(current_surface_id.clone());
            }
            Stmt::Call { .. } => {
                if !current.is_empty() {
                    scopes.push(current);
                    current = SurfaceScope::default();
                }
                let mut op_scope = SurfaceScope::default();
                op_scope.standalone_op = Some(stmt);
                scopes.push(op_scope);
            }
            Stmt::Assign { target: Target::Var(var), value } => {
                if current.surface_id.is_none() {
                    current.surface_id = Some(current_surface_id.clone());
                }
                current.components.push((var.clone(), value.clone()));
            }
            Stmt::Assign { target: Target::Path(path), value } => {
                if current.surface_id.is_none() {
                    current.surface_id = Some(current_surface_id.clone());
                }
                current.data_assignments.push((path.clone(), value.clone()));
            }
        }
    }
    if !current.is_empty() {
        scopes.push(current);
    }

    let mut messages: Vec<JVal> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut call_counter = 0usize;

    for scope in scopes {
        if let Some(op) = scope.standalone_op {
            if let Stmt::Call { name, args, kwargs } = op {
                if name == "deleteSurface" {
                    let sid = match args.first() {
                        Some(Expr::String(s)) => s.clone(),
                        _ => {
                            errors.push(
                                "deleteSurface(surfaceId) requires a string surfaceId".to_string(),
                            );
                            continue;
                        }
                    };
                    let mut del = JMap::new();
                    del.insert("surfaceId".to_string(), JVal::Str(sid));
                    let mut msg = JMap::new();
                    msg.insert("version".to_string(), JVal::Str(PROTOCOL_VERSION.to_string()));
                    msg.insert("deleteSurface".to_string(), JVal::Obj(del));
                    messages.push(JVal::Obj(msg));
                } else {
                    call_counter += 1;
                    let mut compiler = ScopeCompiler::new(BTreeMap::new());
                    let call_expr = Expr::Call { name, args, kwargs };
                    match compiler.compile_function_call(&call_expr) {
                        Ok(mut call_obj) => {
                            let fn_call_id = call_obj
                                .as_object_mut()
                                .and_then(|m| m.remove("functionCallId"))
                                .and_then(|v| v.as_str().map(str::to_string))
                                .unwrap_or_else(|| format!("call_{call_counter}"));
                            let mut crf = JMap::new();
                            crf.insert("functionCallId".to_string(), JVal::Str(fn_call_id));
                            crf.insert("callFunction".to_string(), call_obj);
                            let mut msg = JMap::new();
                            msg.insert(
                                "version".to_string(),
                                JVal::Str(PROTOCOL_VERSION.to_string()),
                            );
                            msg.insert("callRendererFunction".to_string(), JVal::Obj(crf));
                            messages.push(JVal::Obj(msg));
                        }
                        Err(e) => errors.push(e),
                    }
                    errors.extend(compiler.errors);
                }
            }
            continue;
        }

        let sid = scope.surface_id.unwrap_or_else(|| DEFAULT_SURFACE_ID.to_string());
        let cat_id = scope.catalog_id.unwrap_or_else(|| BASIC_CATALOG_ID.to_string());
        let is_update = if scope.explicit_surface { scope.is_update } else { default_update };

        let mut var_to_id: BTreeMap<String, String> = BTreeMap::new();
        for (var_name, expr) in &scope.components {
            let mut explicit_id = var_name.clone();
            if let Expr::Call { kwargs, .. } = expr {
                for (k, v) in kwargs {
                    if k == "id" {
                        if let Expr::String(s) = v {
                            explicit_id = s.clone();
                        }
                    }
                }
            }
            var_to_id.insert(var_name.clone(), explicit_id);
        }

        let mut compiler = ScopeCompiler::new(var_to_id);
        let mut compiled_components = Vec::new();
        for (var_name, expr) in &scope.components {
            match compiler.compile_component(var_name, expr) {
                Ok(comp_val) => compiled_components.push(comp_val),
                Err(e) => compiler.errors.push(e),
            }
        }
        compiled_components.extend(compiler.inlined_components.drain(..));

        let mut data_model = JMap::new();
        for (raw_path, val_expr) in &scope.data_assignments {
            let compiled_val = compiler.compile_value(val_expr, "dataModel", false);
            assign_json_pointer(&mut data_model, raw_path, compiled_val, &mut compiler.errors);
        }

        let compiled_theme =
            scope.theme.as_ref().map(|t| compiler.compile_value(t, "theme", false));

        errors.extend(compiler.errors);

        if is_update
            || (!scope.explicit_surface && compiled_components.is_empty() && !data_model.is_empty())
        {
            if !compiled_components.is_empty() {
                let mut uc = JMap::new();
                uc.insert("surfaceId".to_string(), JVal::Str(sid.clone()));
                uc.insert("components".to_string(), JVal::Arr(compiled_components));
                let mut msg = JMap::new();
                msg.insert("version".to_string(), JVal::Str(PROTOCOL_VERSION.to_string()));
                msg.insert("updateComponents".to_string(), JVal::Obj(uc));
                messages.push(JVal::Obj(msg));
            }
            if !data_model.is_empty() {
                let mut udm = JMap::new();
                udm.insert("surfaceId".to_string(), JVal::Str(sid));
                udm.insert("path".to_string(), JVal::Str("/".to_string()));
                udm.insert("value".to_string(), JVal::Obj(data_model));
                let mut msg = JMap::new();
                msg.insert("version".to_string(), JVal::Str(PROTOCOL_VERSION.to_string()));
                msg.insert("updateDataModel".to_string(), JVal::Obj(udm));
                messages.push(JVal::Obj(msg));
            }
        } else {
            let mut cs = JMap::new();
            cs.insert("surfaceId".to_string(), JVal::Str(sid.clone()));
            cs.insert("catalogId".to_string(), JVal::Str(cat_id));
            if let Some(send_dm) = scope.send_data_model {
                cs.insert("sendDataModel".to_string(), JVal::Bool(send_dm));
            } else if !data_model.is_empty() {
                cs.insert("sendDataModel".to_string(), JVal::Bool(true));
            }
            if let Some(theme_val) = compiled_theme {
                cs.insert("theme".to_string(), theme_val);
            }
            let mut cs_msg = JMap::new();
            cs_msg.insert("version".to_string(), JVal::Str(PROTOCOL_VERSION.to_string()));
            cs_msg.insert("createSurface".to_string(), JVal::Obj(cs));
            messages.push(JVal::Obj(cs_msg));

            if !compiled_components.is_empty() {
                let mut uc = JMap::new();
                uc.insert("surfaceId".to_string(), JVal::Str(sid.clone()));
                uc.insert("components".to_string(), JVal::Arr(compiled_components));
                let mut uc_msg = JMap::new();
                uc_msg.insert("version".to_string(), JVal::Str(PROTOCOL_VERSION.to_string()));
                uc_msg.insert("updateComponents".to_string(), JVal::Obj(uc));
                messages.push(JVal::Obj(uc_msg));
            }

            if !data_model.is_empty() {
                let mut udm = JMap::new();
                udm.insert("surfaceId".to_string(), JVal::Str(sid));
                udm.insert("path".to_string(), JVal::Str("/".to_string()));
                udm.insert("value".to_string(), JVal::Obj(data_model));
                let mut udm_msg = JMap::new();
                udm_msg.insert("version".to_string(), JVal::Str(PROTOCOL_VERSION.to_string()));
                udm_msg.insert("updateDataModel".to_string(), JVal::Obj(udm));
                messages.push(JVal::Obj(udm_msg));
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(messages)
}

fn assign_json_pointer(root: &mut JMap, raw_path: &str, val: JVal, errors: &mut Vec<String>) {
    let trimmed = raw_path.trim_start_matches('/');
    if trimmed.is_empty() {
        if let JVal::Obj(map) = val {
            for (k, v) in map {
                root.insert(k, v);
            }
        } else {
            errors.push("Root data path '$/' assignment requires a map value".to_string());
        }
        return;
    }
    let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    let mut cur = root;
    for (idx, seg) in segments.iter().enumerate() {
        if idx + 1 == segments.len() {
            cur.insert((*seg).to_string(), val);
            return;
        }
        let entry = cur.entry((*seg).to_string()).or_insert_with(|| JVal::Obj(JMap::new()));
        if !entry.is_object() {
            *entry = JVal::Obj(JMap::new());
        }
        cur = entry.as_object_mut().expect("object entry");
    }
}

struct ScopeCompiler {
    var_to_id: BTreeMap<String, String>,
    inlined_components: Vec<JVal>,
    inline_counter: usize,
    errors: Vec<String>,
}

impl ScopeCompiler {
    fn new(var_to_id: BTreeMap<String, String>) -> Self {
        Self { var_to_id, inlined_components: Vec::new(), inline_counter: 0, errors: Vec::new() }
    }

    fn resolve_var_id(&self, var_name: &str) -> String {
        self.var_to_id.get(var_name).cloned().unwrap_or_else(|| var_name.to_string())
    }

    fn is_known_component_ref(&self, s: &str) -> bool {
        self.var_to_id.contains_key(s) || self.var_to_id.values().any(|id| id == s)
    }

    fn next_inline_id(&mut self, base: &str) -> String {
        if !self.is_known_component_ref(base)
            && !self
                .inlined_components
                .iter()
                .any(|c| c.get("id").and_then(JVal::as_str) == Some(base))
        {
            return base.to_string();
        }
        loop {
            self.inline_counter += 1;
            let cand = format!("{base}_{}", self.inline_counter);
            if !self.is_known_component_ref(&cand)
                && !self
                    .inlined_components
                    .iter()
                    .any(|c| c.get("id").and_then(JVal::as_str) == Some(&cand))
            {
                return cand;
            }
        }
    }

    fn compile_component(&mut self, var_name: &str, expr: &Expr) -> Result<JVal, String> {
        let Expr::Call { name, args, kwargs } = expr else {
            return Err(format!(
                "Component variable '{var_name}' must be assigned a component constructor call"
            ));
        };

        let mut comp_id = var_name.to_string();
        for (k, v) in kwargs {
            if k == "id" {
                if let Expr::String(s) = v {
                    comp_id = s.clone();
                }
            }
        }

        let mut obj = JMap::new();
        obj.insert("id".to_string(), JVal::Str(comp_id.clone()));
        obj.insert("component".to_string(), JVal::Str(name.clone()));

        let Some(spec) = find_component_spec(name) else {
            return self.compile_custom_component(&comp_id, name, args, kwargs, obj);
        };

        let mut collected_check_exprs: Vec<Expr> = Vec::new();
        let mut prop_idx = 0usize;

        for arg in args {
            if matches!(arg, Expr::Placeholder) {
                prop_idx += 1;
                continue;
            }
            if matches!(arg, Expr::Check { .. }) {
                collected_check_exprs.push(arg.clone());
                continue;
            }
            if let Expr::Array(items) = arg {
                if !items.is_empty() && items.iter().all(|it| matches!(it, Expr::Check { .. })) {
                    collected_check_exprs.extend(items.iter().cloned());
                    continue;
                }
            }

            if matches!(arg, Expr::Number(_)) && prop_idx < spec.props.len() {
                let (_, cur_kind) = spec.props[prop_idx];
                if cur_kind != PropKind::Number && cur_kind != PropKind::Any {
                    let numeric_matches: Vec<usize> = (prop_idx..spec.props.len())
                        .filter(|&i| spec.props[i].1 == PropKind::Number)
                        .collect();
                    if numeric_matches.len() == 1 {
                        prop_idx = numeric_matches[0];
                    }
                }
            }
            if spec.name == "Button" && prop_idx == 1 {
                if matches!(arg, Expr::Call { name: fn_name, .. } if fn_name == "Event" || fn_name == "openUrl")
                    || matches!(arg, Expr::Map(_))
                {
                    prop_idx = 2;
                }
            }
            if spec.name == "ChoicePicker" && prop_idx == 1 && matches!(arg, Expr::Array(_)) {
                prop_idx = 2;
            }
            if spec.name == "Slider" && prop_idx == 0 && matches!(arg, Expr::Number(_)) {
                prop_idx = 1;
            }

            if prop_idx >= spec.props.len() {
                return Err(format!(
                    "Too many positional arguments for component '{name}' ('{comp_id}')"
                ));
            }

            let (prop_name, prop_kind) = spec.props[prop_idx];
            let val = self.compile_component_prop(&comp_id, prop_name, prop_kind, arg);
            obj.insert(prop_name.to_string(), val);
            prop_idx += 1;
        }

        for (k, v) in kwargs {
            if k == "id" {
                continue;
            }
            if k == "catalogId" {
                if let Expr::String(s) = v {
                    obj.insert("catalogId".to_string(), JVal::Str(s.clone()));
                }
                continue;
            }
            if k == "accessibility" {
                let val = self.compile_value(v, &format!("{comp_id}_accessibility"), false);
                obj.insert("accessibility".to_string(), val);
                continue;
            }
            if k == "checks" {
                if !spec.checkable {
                    return Err(format!("Component '{name}' does not support 'checks'"));
                }
                match v {
                    Expr::Check { .. } | Expr::Call { .. } => {
                        collected_check_exprs.push(v.clone());
                    }
                    Expr::Array(items) => {
                        collected_check_exprs.extend(items.iter().cloned());
                    }
                    _ => {
                        return Err(format!(
                            "Keyword argument 'checks' on '{comp_id}' must be a ?check or array of ?checks"
                        ));
                    }
                }
                continue;
            }

            let mapped_key = match (spec.name, k.as_str()) {
                ("Modal", "entryPointChild") => "trigger",
                ("Modal", "contentChild") => "content",
                _ => k.as_str(),
            };

            let Some(&(_, prop_kind)) = spec.props.iter().find(|&&(p, _)| p == mapped_key) else {
                // Forward additional properties so `lower::Emitter` can validate or rescue them.
                let val = self.compile_value(v, &format!("{comp_id}_{mapped_key}"), false);
                obj.insert(mapped_key.to_string(), val);
                continue;
            };
            let val = self.compile_component_prop(&comp_id, mapped_key, prop_kind, v);
            obj.insert(mapped_key.to_string(), val);
        }

        let sibling_value_path = obj
            .get("value")
            .and_then(JVal::as_object)
            .and_then(|m| m.get("@path"))
            .and_then(JVal::as_str)
            .map(str::to_string);

        if !collected_check_exprs.is_empty() {
            if !spec.checkable {
                return Err(format!("Component '{name}' ('{comp_id}') does not support checks"));
            }
            let mut compiled_checks = Vec::new();
            for chk_expr in &collected_check_exprs {
                compiled_checks.push(self.compile_check(chk_expr, sibling_value_path.as_deref())?);
            }
            obj.insert("checks".to_string(), JVal::Arr(compiled_checks));
        }

        for &req in spec.required {
            if !obj.contains_key(req) {
                return Err(format!(
                    "Component '{name}' ('{comp_id}') is missing required property '{req}'"
                ));
            }
        }

        Ok(JVal::Obj(obj))
    }

    fn compile_custom_component(
        &mut self,
        comp_id: &str,
        name: &str,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        mut obj: JMap,
    ) -> Result<JVal, String> {
        if args.len() == 1 {
            match &args[0] {
                Expr::Map(entries) => {
                    for (k, v) in entries {
                        let kind = custom_prop_kind(k);
                        let val = self.compile_component_prop(comp_id, k, kind, v);
                        obj.insert(k.clone(), val);
                    }
                }
                Expr::Array(_) => {
                    let val = self.compile_component_prop(
                        comp_id,
                        "children",
                        PropKind::RefOrTemplate,
                        &args[0],
                    );
                    obj.insert("children".to_string(), val);
                }
                other => {
                    let val = self.compile_component_prop(comp_id, "child", PropKind::Ref, other);
                    obj.insert("child".to_string(), val);
                }
            }
        } else if args.len() > 1 {
            return Err(format!(
                "Custom component '{name}' ('{comp_id}') requires keyword arguments (k=v)"
            ));
        }
        for (k, v) in kwargs {
            if k == "id" {
                continue;
            }
            let kind = custom_prop_kind(k);
            let val = self.compile_component_prop(comp_id, k, kind, v);
            obj.insert(k.clone(), val);
        }
        Ok(JVal::Obj(obj))
    }

    fn compile_component_prop(
        &mut self,
        comp_id: &str,
        prop_name: &str,
        prop_kind: PropKind,
        expr: &Expr,
    ) -> JVal {
        let ctx_id = format!("{comp_id}_{prop_name}");
        match prop_kind {
            PropKind::Ref => match expr {
                Expr::Var(v) => JVal::Str(self.resolve_var_id(v)),
                Expr::Call { name, .. }
                    if find_component_spec(name).is_some()
                        || (name != "Event"
                            && name != "_template"
                            && find_function_spec(name).is_none()) =>
                {
                    let inline_id = self.next_inline_id(&ctx_id);
                    match self.compile_component(&inline_id, expr) {
                        Ok(inlined) => self.inlined_components.push(inlined),
                        Err(e) => self.errors.push(e),
                    }
                    JVal::Str(inline_id)
                }
                Expr::String(s) => {
                    let resolved = self.resolve_var_id(s);
                    if self.is_known_component_ref(s) {
                        JVal::Str(resolved)
                    } else if comp_id != s && (prop_name == "child" || prop_name == "trigger") {
                        let inline_id = self.next_inline_id(&ctx_id);
                        let mut text_obj = JMap::new();
                        text_obj.insert("id".to_string(), JVal::Str(inline_id.clone()));
                        text_obj.insert("component".to_string(), JVal::Str("Text".to_string()));
                        text_obj.insert("text".to_string(), JVal::Str(s.clone()));
                        self.inlined_components.push(JVal::Obj(text_obj));
                        JVal::Str(inline_id)
                    } else {
                        JVal::Str(s.clone())
                    }
                }
                _ => self.compile_value(expr, &ctx_id, false),
            },
            PropKind::RefOrTemplate => match expr {
                Expr::Array(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for (idx, item) in items.iter().enumerate() {
                        let item_ctx = format!("{ctx_id}_{idx}");
                        match item {
                            Expr::Var(v) => out.push(JVal::Str(self.resolve_var_id(v))),
                            Expr::Call { name, .. }
                                if find_component_spec(name).is_some()
                                    || (name != "Event"
                                        && name != "_template"
                                        && find_function_spec(name).is_none()) =>
                            {
                                let inline_id = self.next_inline_id(&item_ctx);
                                match self.compile_component(&inline_id, item) {
                                    Ok(inlined) => self.inlined_components.push(inlined),
                                    Err(e) => self.errors.push(e),
                                }
                                out.push(JVal::Str(inline_id));
                            }
                            Expr::String(s) => out.push(JVal::Str(self.resolve_var_id(s))),
                            _ => out.push(self.compile_value(item, &item_ctx, false)),
                        }
                    }
                    JVal::Arr(out)
                }
                _ => self.compile_value(expr, &ctx_id, false),
            },
            PropKind::OptionsArray => {
                let val = self.compile_value(expr, &ctx_id, false);
                if let JVal::Arr(items) = val {
                    let expanded = items
                        .into_iter()
                        .map(|item| match item {
                            JVal::Str(s) => {
                                let mut m = JMap::new();
                                m.insert("label".to_string(), JVal::Str(s.clone()));
                                m.insert("value".to_string(), JVal::Str(s));
                                JVal::Obj(m)
                            }
                            other => other,
                        })
                        .collect();
                    JVal::Arr(expanded)
                } else {
                    val
                }
            }
            PropKind::Action => self.compile_value(expr, &ctx_id, true),
            _ => self.compile_value(expr, &ctx_id, false),
        }
    }

    fn compile_value(&mut self, expr: &Expr, ctx_id: &str, in_action: bool) -> JVal {
        match expr {
            Expr::String(s) => JVal::Str(s.clone()),
            Expr::Number(NumLit::Int(i)) => JVal::Int(*i),
            Expr::Number(NumLit::Float(f)) => JVal::Float(*f),
            Expr::Bool(b) => JVal::Bool(*b),
            Expr::Null | Expr::Placeholder => JVal::Null,
            Expr::Var(v) => JVal::Str(self.resolve_var_id(v)),
            Expr::Path(p) => {
                let mut m = JMap::new();
                m.insert("@path".to_string(), JVal::Str(p.clone()));
                JVal::Obj(m)
            }
            Expr::Array(items) => JVal::Arr(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, it)| self.compile_value(it, &format!("{ctx_id}_{i}"), false))
                    .collect(),
            ),
            Expr::Map(entries) => {
                let mut m = JMap::new();
                for (k, v) in entries {
                    let sub_ctx = format!("{ctx_id}_{k}");
                    let val = if k == "child" || k == "componentId" {
                        self.compile_component_prop(ctx_id, k, PropKind::Ref, v)
                    } else {
                        self.compile_value(v, &sub_ctx, false)
                    };
                    m.insert(k.clone(), val);
                }
                JVal::Obj(m)
            }
            Expr::Check { name, args, kwargs } => {
                let call_expr =
                    Expr::Call { name: name.clone(), args: args.clone(), kwargs: kwargs.clone() };
                match self.compile_function_call(&call_expr) {
                    Ok(v) => v,
                    Err(e) => {
                        self.errors.push(e);
                        JVal::Null
                    }
                }
            }
            Expr::Call { name, args, kwargs } => {
                if name == "Event" {
                    let ev_name = match args.first() {
                        Some(first) => self.compile_value(first, &format!("{ctx_id}_ev"), false),
                        None => {
                            self.errors.push("Event() requires an event name string".to_string());
                            JVal::Str("click".to_string())
                        }
                    };
                    let mut ev_body = JMap::new();
                    ev_body.insert("name".to_string(), ev_name);
                    if let Some(ctx_arg) = args.get(1) {
                        if !matches!(ctx_arg, Expr::Placeholder) {
                            let ctx_val =
                                self.compile_value(ctx_arg, &format!("{ctx_id}_ctx"), false);
                            ev_body.insert("context".to_string(), ctx_val);
                        }
                    }
                    if let Some(umsg_arg) = args.get(2) {
                        if !matches!(umsg_arg, Expr::Placeholder) {
                            let umsg_val =
                                self.compile_value(umsg_arg, &format!("{ctx_id}_umsg"), false);
                            ev_body.insert("userMessage".to_string(), umsg_val);
                        }
                    }
                    for (k, v) in kwargs {
                        match k.as_str() {
                            "context" => {
                                let ctx_val =
                                    self.compile_value(v, &format!("{ctx_id}_ctx"), false);
                                ev_body.insert("context".to_string(), ctx_val);
                            }
                            "userMessage" => {
                                let umsg_val =
                                    self.compile_value(v, &format!("{ctx_id}_umsg"), false);
                                ev_body.insert("userMessage".to_string(), umsg_val);
                            }
                            _ => {}
                        }
                    }
                    let mut outer = JMap::new();
                    outer.insert("event".to_string(), JVal::Obj(ev_body));
                    return JVal::Obj(outer);
                }

                if name == "_template" {
                    if args.len() != 2 {
                        self.errors.push(
                            "_template(path, templateComponent) requires exactly 2 arguments"
                                .to_string(),
                        );
                        return JVal::Null;
                    }
                    let path_str = match &args[0] {
                        Expr::Path(p) => p.clone(),
                        Expr::String(s) => s.clone(),
                        _ => {
                            self.errors.push(
                                "_template() first argument must be a data path (e.g. $/items)"
                                    .to_string(),
                            );
                            String::new()
                        }
                    };
                    let comp_id_val =
                        self.compile_component_prop(ctx_id, "template", PropKind::Ref, &args[1]);
                    let mut tpl = JMap::new();
                    tpl.insert("path".to_string(), JVal::Str(path_str));
                    tpl.insert("componentId".to_string(), comp_id_val);
                    return JVal::Obj(tpl);
                }

                if find_component_spec(name).is_some() {
                    let inline_id = self.next_inline_id(ctx_id);
                    match self.compile_component(&inline_id, expr) {
                        Ok(inlined) => self.inlined_components.push(inlined),
                        Err(e) => self.errors.push(e),
                    }
                    return JVal::Str(inline_id);
                }

                match self.compile_function_call(expr) {
                    Ok(call_val) => {
                        if in_action {
                            let mut wrap = JMap::new();
                            wrap.insert("functionCall".to_string(), call_val);
                            JVal::Obj(wrap)
                        } else {
                            call_val
                        }
                    }
                    Err(e) => {
                        self.errors.push(e);
                        JVal::Null
                    }
                }
            }
        }
    }

    fn compile_function_call(&mut self, expr: &Expr) -> Result<JVal, String> {
        let Expr::Call { name, args, kwargs } = expr else {
            return Err("Expected function call expression".to_string());
        };
        let Some(spec) = find_function_spec(name) else {
            return Err(format!("Unknown A2UI catalog function '{name}'"));
        };

        let mut compiled_args = JMap::new();
        for (idx, arg) in args.iter().enumerate() {
            if matches!(arg, Expr::Placeholder) {
                continue;
            }
            if idx >= spec.props.len() {
                return Err(format!(
                    "Too many positional arguments ({}) for function '{name}'",
                    args.len()
                ));
            }
            let (prop_name, _) = spec.props[idx];
            let val = self.compile_value(arg, &format!("fn_{name}_{prop_name}"), false);
            compiled_args.insert(prop_name.to_string(), val);
        }

        let mut extra_fields = JMap::new();
        for (k, v) in kwargs {
            if k == "catalogId" || k == "functionCallId" {
                if let Expr::String(s) = v {
                    extra_fields.insert(k.clone(), JVal::Str(s.clone()));
                }
                continue;
            }
            let val = self.compile_value(v, &format!("fn_{name}_{k}"), false);
            compiled_args.insert(k.clone(), val);
        }

        for &req in spec.required {
            if !compiled_args.contains_key(req) {
                return Err(format!("Function '{name}' is missing required argument '{req}'"));
            }
        }

        let mut out = JMap::new();
        out.insert("@call".to_string(), JVal::Str(name.clone()));
        out.insert("args".to_string(), JVal::Obj(compiled_args));
        for (k, v) in extra_fields {
            out.insert(k, v);
        }
        Ok(JVal::Obj(out))
    }

    fn compile_check(
        &mut self,
        expr: &Expr,
        sibling_value_path: Option<&str>,
    ) -> Result<JVal, String> {
        let (name, args, kwargs) = match expr {
            Expr::Check { name, args, kwargs } | Expr::Call { name, args, kwargs } => {
                (name, args, kwargs)
            }
            _ => return Err("Invalid check rule expression".to_string()),
        };

        let Some(spec) = find_function_spec(name) else {
            return Err(format!("Unknown check function '?{name}'"));
        };

        let mut compiled_args = JMap::new();
        let mut message: Option<String> = None;
        let mut catalog_id: Option<String> = None;

        let mut effective_args: &[Expr] = args.as_slice();
        if let Some(Expr::Map(entries)) = effective_args.last() {
            if entries.len() == 1 && entries[0].0 == "catalogId" {
                if let Expr::String(cid) = &entries[0].1 {
                    catalog_id = Some(cid.clone());
                    effective_args = &effective_args[..effective_args.len() - 1];
                }
            }
        }

        let mut prop_target_idx = 0usize;
        if !spec.props.is_empty() && spec.props[0].0 == "value" {
            let first_is_explicit_value = effective_args.first().is_some_and(|first| {
                matches!(first, Expr::Path(_) | Expr::Call { .. })
                    || (sibling_value_path.is_none()
                        && !matches!(first, Expr::Placeholder)
                        && effective_args.len() > spec.props.len())
            });
            if !first_is_explicit_value {
                if let Some(sib_path) = sibling_value_path {
                    let mut pmap = JMap::new();
                    pmap.insert("@path".to_string(), JVal::Str(sib_path.to_string()));
                    compiled_args.insert("value".to_string(), JVal::Obj(pmap));
                    prop_target_idx = 1;
                }
            }
        }

        for arg in effective_args {
            if matches!(arg, Expr::Placeholder) {
                prop_target_idx += 1;
                continue;
            }
            if let Expr::String(s) = arg {
                if prop_target_idx >= spec.props.len() {
                    message = Some(s.clone());
                    prop_target_idx += 1;
                    continue;
                }
                let (_, expected_kind) = spec.props[prop_target_idx];
                if matches!(expected_kind, PropKind::Number | PropKind::Bool) {
                    message = Some(s.clone());
                    prop_target_idx += 1;
                    continue;
                }
            }
            if prop_target_idx < spec.props.len() {
                let (p_name, _) = spec.props[prop_target_idx];
                let val = self.compile_value(arg, &format!("chk_{name}_{p_name}"), false);
                compiled_args.insert(p_name.to_string(), val);
            }
            prop_target_idx += 1;
        }

        for (k, v) in kwargs {
            if k == "message" {
                if let Expr::String(s) = v {
                    message = Some(s.clone());
                }
                continue;
            }
            if k == "catalogId" {
                if let Expr::String(s) = v {
                    catalog_id = Some(s.clone());
                }
                continue;
            }
            let val = self.compile_value(v, &format!("chk_{name}_{k}"), false);
            compiled_args.insert(k.clone(), val);
        }

        let mut cond = JMap::new();
        cond.insert("@call".to_string(), JVal::Str(name.clone()));
        cond.insert("args".to_string(), JVal::Obj(compiled_args));
        if let Some(cid) = catalog_id {
            cond.insert("catalogId".to_string(), JVal::Str(cid));
        }

        let msg_str = message.unwrap_or_else(|| {
            let mut ch = name.chars();
            let cap = match ch.next() {
                Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            };
            format!("{cap} check failed")
        });

        let mut rule = JMap::new();
        rule.insert("condition".to_string(), JVal::Obj(cond));
        rule.insert("message".to_string(), JVal::Str(msg_str));
        Ok(JVal::Obj(rule))
    }
}

fn custom_prop_kind(k: &str) -> PropKind {
    match k {
        "child" | "trigger" | "content" | "entryPointChild" | "contentChild" => PropKind::Ref,
        "children" => PropKind::RefOrTemplate,
        "action" => PropKind::Action,
        _ => PropKind::Any,
    }
}

/// Decompiles an A2UI v1.0 JSON/JSONL source string (`{"messages": [...]}`, a
/// JSON array, or JSONL records) into canonical A2UI Express v1.0 DSL wrapped
/// in `<a2ui> ... </a2ui>` sentinel tags.
pub fn decompile_a2ui_json_to_express(src: &str) -> Result<String, String> {
    let doc = Doc::parse(src).map_err(|e| format!("Invalid A2UI JSON: {e}"))?;
    decompile_doc_to_express(&doc)
}

/// Decompiles a parsed [`Doc`] into canonical A2UI Express v1.0 DSL wrapped in
/// `<a2ui> ... </a2ui>` sentinel tags.
pub fn decompile_doc_to_express(doc: &Doc<'_>) -> Result<String, String> {
    let msgs = model::messages(doc);
    if msgs.is_empty() {
        return Err("A2UI JSON document contains no messages".to_string());
    }

    let mut surface_id = DEFAULT_SURFACE_ID.to_string();
    let mut catalog_id: Option<String> = None;
    let mut send_data_model: Option<bool> = None;
    let mut theme: Option<Value<'_>> = None;
    let mut components: Vec<Value<'_>> = Vec::new();
    let mut flat_data: BTreeMap<String, Value<'_>> = BTreeMap::new();

    for msg in msgs {
        if !msg.is_object() {
            continue;
        }
        if let Some(cs) = msg.get("createSurface").filter(Value::is_object) {
            if let Some(sid) = cs.get("surfaceId").and_then(|v| v.as_str()) {
                surface_id = sid.to_string();
            }
            if let Some(cid) = cs.get("catalogId").and_then(|v| v.as_str()) {
                catalog_id = Some(cid.to_string());
            }
            if let Some(sdm) = cs.get("sendDataModel").and_then(|v| v.as_bool()) {
                send_data_model = Some(sdm);
            }
            if let Some(t) = cs.get("theme").filter(Value::is_object) {
                theme = Some(t);
            }
            if let Some(comps) = cs.get("components").filter(Value::is_array) {
                for c in comps.elements() {
                    if c.is_object() {
                        components.push(c);
                    }
                }
            }
            if let Some(dm) = cs.get("dataModel").filter(Value::is_object) {
                flatten_data_model(dm, "", &mut flat_data);
            }
        }
        if let Some(uc) = msg.get("updateComponents").filter(Value::is_object) {
            if let Some(sid) = uc.get("surfaceId").and_then(|v| v.as_str()) {
                surface_id = sid.to_string();
            }
            if let Some(comps) = uc.get("components").filter(Value::is_array) {
                for c in comps.elements() {
                    if c.is_object() {
                        components.push(c);
                    }
                }
            }
        }
        if let Some(udm) = msg.get("updateDataModel").filter(Value::is_object) {
            let raw_path = udm.get("path").and_then(|v| v.as_str()).unwrap_or("/");
            let prefix = raw_path.trim_end_matches('/');
            if let Some(val) = udm.get("value") {
                flatten_data_model(val, prefix, &mut flat_data);
            }
        }
    }

    let mut lines: Vec<String> = Vec::new();
    let non_default_catalog = catalog_id.as_deref().is_some_and(|c| c != BASIC_CATALOG_ID);
    if surface_id != DEFAULT_SURFACE_ID
        || non_default_catalog
        || send_data_model.is_some()
        || theme.is_some()
    {
        let mut s_args = vec![decompile_string(&surface_id)];
        if let Some(cid) = &catalog_id {
            if non_default_catalog {
                s_args.push(format!("catalogId={}", decompile_string(cid)));
            }
        }
        if let Some(sdm) = send_data_model {
            s_args.push(format!("sendDataModel={}", if sdm { "true" } else { "false" }));
        }
        if let Some(t) = theme {
            s_args.push(format!("theme={}", decompile_value(t, false)));
        }
        lines.push(format!("surface({})", s_args.join(", ")));
    }

    for (path, val) in flat_data {
        lines.push(format!("${path} = {}", decompile_value(val, false)));
    }

    for comp in components {
        lines.push(decompile_component(comp)?);
    }

    Ok(format!("{OPEN_TAG}\n{}\n{CLOSE_TAG}", lines.join("\n")))
}

fn flatten_data_model<'d>(current: Value<'d>, path: &str, out: &mut BTreeMap<String, Value<'d>>) {
    if current.is_object() {
        let members: Vec<(&'d str, Value<'d>)> = current.members().collect();
        if !members.is_empty()
            && members.iter().all(|(k, _)| {
                !k.is_empty()
                    && k.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~')
                    })
            })
        {
            for (k, v) in members {
                flatten_data_model(v, &format!("{path}/{k}"), out);
            }
            return;
        }
    }
    let norm_path = if path.is_empty() { "/".to_string() } else { path.to_string() };
    out.insert(norm_path, current);
}

fn is_valid_ident(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    if matches!(s, "true" | "false" | "null" | "_") {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn decompile_string(val: &str) -> String {
    let mut out = String::with_capacity(val.len() + 2);
    write_json_string(&mut out, val);
    out
}

fn decompile_key(key: &str) -> String {
    if is_valid_ident(key) {
        key.to_string()
    } else {
        decompile_string(key)
    }
}

fn decompile_path(path_str: &str) -> String {
    if let Some(rest) = path_str.strip_prefix('/') {
        format!("$/{rest}")
    } else {
        format!("${path_str}")
    }
}

fn strip_trailing_placeholders(args: &mut Vec<String>) {
    while args.last().is_some_and(|s| s == "_") {
        args.pop();
    }
}

fn decompile_component(comp: Value<'_>) -> Result<String, String> {
    let comp_id = comp
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Component is missing string 'id'".to_string())?;
    let comp_name = comp
        .get("component")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("Component '{comp_id}' is missing 'component' type"))?;

    let mut args_reprs: Vec<String> = Vec::new();
    if let Some(spec) = find_component_spec(comp_name) {
        for (idx, &(prop_name, prop_kind)) in spec.props.iter().enumerate() {
            if let Some(val) = comp.get(prop_name) {
                let is_ref = matches!(prop_kind, PropKind::Ref | PropKind::RefOrTemplate);
                args_reprs.push(decompile_value(val, is_ref));
            } else if spec.props[idx + 1..].iter().any(|&(later, _)| comp.get(later).is_some()) {
                args_reprs.push("_".to_string());
            }
        }

        if let Some(checks_val) = comp.get("checks").filter(Value::is_array) {
            if checks_val.len() > 0 {
                let mut check_strs = Vec::with_capacity(checks_val.len());
                for rule in checks_val.elements() {
                    check_strs.push(decompile_check(rule, comp)?);
                }
                if check_strs.len() == 1 {
                    args_reprs.push(check_strs.remove(0));
                } else {
                    args_reprs.push(format!("[{}]", check_strs.join(", ")));
                }
            }
        }

        strip_trailing_placeholders(&mut args_reprs);

        if let Some(a11y) = comp.get("accessibility") {
            args_reprs.push(format!("accessibility={}", decompile_value(a11y, false)));
        }
        if let Some(cid) = comp.get("catalogId").and_then(|v| v.as_str()) {
            args_reprs.push(format!("catalogId={}", decompile_string(cid)));
        }
    } else {
        for (k, v) in comp.members() {
            if k == "id" || k == "component" {
                continue;
            }
            let is_ref = matches!(custom_prop_kind(k), PropKind::Ref | PropKind::RefOrTemplate);
            args_reprs.push(format!("{k}={}", decompile_value(v, is_ref)));
        }
    }

    let var_name = if is_valid_ident(comp_id) {
        comp_id.to_string()
    } else {
        args_reprs.push(format!("id={}", decompile_string(comp_id)));
        let sanitized: String = comp_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect();
        if sanitized.starts_with(|c: char| c.is_ascii_digit()) {
            format!("_{sanitized}")
        } else {
            sanitized
        }
    };

    Ok(format!("{var_name} = {comp_name}({})", args_reprs.join(", ")))
}

fn decompile_check(rule: Value<'_>, comp: Value<'_>) -> Result<String, String> {
    if !rule.is_object() {
        return Err("Check rule must be an object".to_string());
    }
    let cond = rule.get("condition").filter(Value::is_object).unwrap_or(rule);
    let check_name = cond
        .get("@call")
        .or_else(|| cond.get("call"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Check condition is missing '@call'".to_string())?;
    let spec = find_function_spec(check_name)
        .ok_or_else(|| format!("Unknown check function '{check_name}'"))?;
    let check_args = cond.get("args").filter(Value::is_object);

    let comp_val = comp.get("value");
    let mut start_idx = 0usize;
    if !spec.props.is_empty() && spec.props[0].0 == "value" {
        if let (Some(cv), Some(ca)) = (comp_val, check_args) {
            if cv.is_object()
                && (cv.get("@path").is_some() || cv.get("path").is_some())
                && ca.get("value").is_some_and(|av| av.json_eq(&cv))
            {
                start_idx = 1;
            }
        }
    }

    let mut args_reprs = Vec::new();
    for &(p_name, _) in &spec.props[start_idx..] {
        if let Some(arg_val) = check_args.and_then(|m| m.get(p_name)) {
            args_reprs.push(decompile_value(arg_val, false));
        } else {
            args_reprs.push("_".to_string());
        }
    }

    let message = rule.get("message").and_then(|v| v.as_str()).unwrap_or("");
    let mut ch = check_name.chars();
    let default_msg = match ch.next() {
        Some(f) => format!("{}{} check failed", f.to_uppercase(), ch.as_str()),
        None => String::new(),
    };
    if !message.is_empty() && message != default_msg {
        args_reprs.push(decompile_string(message));
    } else {
        strip_trailing_placeholders(&mut args_reprs);
    }

    if args_reprs.is_empty() {
        Ok(format!("?{check_name}"))
    } else {
        Ok(format!("?{check_name}({})", args_reprs.join(", ")))
    }
}

fn decompile_call(fn_obj: Value<'_>) -> String {
    let name =
        fn_obj.get("@call").or_else(|| fn_obj.get("call")).and_then(|v| v.as_str()).unwrap_or("");
    let Some(spec) = find_function_spec(name) else {
        return format!("{name}()");
    };
    let args = fn_obj.get("args").filter(Value::is_object);
    let mut args_reprs = Vec::new();
    for &(p_name, _) in spec.props {
        if let Some(v) = args.and_then(|m| m.get(p_name)) {
            args_reprs.push(decompile_value(v, false));
        } else {
            args_reprs.push("_".to_string());
        }
    }
    strip_trailing_placeholders(&mut args_reprs);
    format!("{name}({})", args_reprs.join(", "))
}

fn decompile_value(val: Value<'_>, is_ref: bool) -> String {
    if val.is_object() {
        if let (Some(cid), Some(path)) = (
            val.get("componentId").and_then(|v| v.as_str()),
            val.get("path").and_then(|v| v.as_str()),
        ) {
            let cid_repr =
                if is_valid_ident(cid) { cid.to_string() } else { decompile_string(cid) };
            return format!("_template({}, {cid_repr})", decompile_path(path));
        }
        if val.len() == 1 {
            if let Some(p) = val.get("@path").or_else(|| val.get("path")).and_then(|v| v.as_str()) {
                return decompile_path(p);
            }
        }
        if let Some(evt) = val.get("event").filter(Value::is_object) {
            let name = evt.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let mut ev_args = vec![decompile_string(name)];
            if let Some(ctx) = evt.get("context").filter(Value::is_object) {
                let ctx_items: Vec<String> = ctx
                    .members()
                    .map(|(k, v)| format!("{}: {}", decompile_key(k), decompile_value(v, false)))
                    .collect();
                ev_args.push(format!("{{{}}}", ctx_items.join(", ")));
            }
            if let Some(umsg) = evt.get("userMessage") {
                ev_args.push(format!("userMessage={}", decompile_value(umsg, false)));
            }
            return format!("Event({})", ev_args.join(", "));
        }
        if let Some(fc) = val.get("functionCall").filter(Value::is_object) {
            return decompile_call(fc);
        }
        if val.get("@call").is_some() || (val.get("call").is_some() && val.get("args").is_some()) {
            return decompile_call(val);
        }
        let items: Vec<String> = val
            .members()
            .map(|(k, v)| {
                let sub_ref = is_ref || k == "child" || k == "componentId";
                format!("{}: {}", decompile_key(k), decompile_value(v, sub_ref))
            })
            .collect();
        return format!("{{{}}}", items.join(", "));
    }
    if val.is_array() {
        let items: Vec<String> = val.elements().map(|it| decompile_value(it, is_ref)).collect();
        return format!("[{}]", items.join(", "));
    }
    if let Some(s) = val.as_str() {
        if is_ref && is_valid_ident(s) {
            return s.to_string();
        }
        return decompile_string(s);
    }
    if let Some(b) = val.as_bool() {
        return if b { "true" } else { "false" }.to_string();
    }
    if let Some(num) = val.number_text() {
        return num.to_string();
    }
    "null".to_string()
}
