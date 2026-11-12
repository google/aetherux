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

//! Dynamic attributed strings: a text and its runs as one runtime value
//! (`__ae_attributed`, `{"t": text, "r": [run, ...]}`), laid out into
//! non-overlapping runs over the final text.
//!
//! The runs come from data (a server's attributed string, a chat message, a
//! search highlight), so their number, ranges and styles are only known at
//! runtime. [`layout_attributed`] is the one definition of what such a value
//! means; the core (Android, iOS) and the web SSR call it, and the web runtime
//! ports it (`attributed.ts`), all held to
//! `tools/testing/testdata/attributed_run_vectors.json`.
//!
//! Rules, in order:
//! 1. At most [`MAX_RUNS_PER_NODE`] entries are read, in list order.
//! 2. Offsets are UTF-16 code units. A missing `s` is 0. A range is clamped to the text, and a
//!    missing `l` runs to the end. Range ends that split a surrogate pair widen to the whole code
//!    point. A run that is empty after clamping is dropped.
//! 3. Overlapping runs merge field by field: for each field, the run later in the list that sets it
//!    wins. A run never clears what it does not set, and a field whose value is invalid is not set.
//!    `cmd` (the tap command: a key in the screen's command table, or a list of keys) is a field
//!    like any other, so the last command over a character wins.
//! 4. A run with `att` is an inline image. `l` missing or 0 inserts it at `s`; otherwise it
//!    replaces `[s, s + l)`. Either way it becomes one U+FFFC. It takes the attributes shared by
//!    all of the text it replaces (or, when inserted, by the characters on both sides of it), then
//!    its own fields. An attachment that overlaps an earlier one is dropped.
//! 5. Adjacent runs with the same fields are coalesced.
//!
//! Boolean fields (`italic`, `underline`, `strike`, `mono`) only add: every
//! renderer reads `false` as unset (a native `StyledRun` flag cannot take back
//! a node's italic or line), though `false` still wins an overlap.

use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Entries read from one value's run list; the rest are dropped with a
/// warning. Long texts (comments of about 10,000 characters) stay well below
/// one run per UTF-16 unit of this.
pub const MAX_RUNS_PER_NODE: usize = 16_384;

/// U+FFFC OBJECT REPLACEMENT CHARACTER, which an inline image stands on.
pub const OBJECT_REPLACEMENT: u16 = 0xFFFC;

/// `text-decoration-style` values a run's `decoStyle` accepts.
pub const DECORATION_STYLES: [&str; 5] = ["solid", "dotted", "dashed", "double", "wavy"];

/// Text-level semantics a run's `sem` accepts (the HTML element it renders as
/// on the web, and the `SemanticTag` on Android and iOS).
pub const SEMANTIC_TAGS: [&str; 17] = [
    "strong", "b", "em", "i", "u", "s", "del", "ins", "code", "mark", "small", "sub", "sup", "kbd",
    "samp", "var", "q",
];

/// Vertical alignments an attachment's `align` accepts.
pub const ATTACHMENT_ALIGNS: [&str; 3] = ["bottom", "baseline", "center"];

/// An inline image.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// Image source: a URL, or a host scheme (`client_resource://`).
    pub src: String,
    /// Width in dp (> 0).
    pub w: f64,
    /// Height in dp (> 0).
    pub h: f64,
    /// One of [`ATTACHMENT_ALIGNS`]; `None` is `bottom`.
    pub align: Option<String>,
    /// Accessibility label.
    pub alt: Option<String>,
}

macro_rules! run_fields {
    ($( $idx:literal $field:ident : $ty:ty = $key:literal ),* $(,)?) => {
        /// A run's attributes. Every field is optional; `None` inherits the node's.
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct RunFields {
            $( pub $field: Option<$ty>, )*
            /// Inline image; only ever set on an attachment run.
            pub att: Option<Attachment>,
        }

        const FIELD_COUNT: usize = [$($idx),*].len();

        impl RunFields {
            fn sets(&self, i: usize) -> bool {
                match i {
                    $( $idx => self.$field.is_some(), )*
                    _ => false,
                }
            }

            fn copy_field(&mut self, i: usize, from: &RunFields) {
                match i {
                    $( $idx => self.$field = from.$field.clone(), )*
                    _ => {}
                }
            }

            /// Keeps only the fields `other` sets to the same value.
            fn retain_shared(&mut self, other: &RunFields) {
                $( if self.$field != other.$field { self.$field = None; } )*
                if self.att != other.att { self.att = None; }
            }

            /// Sets every field `over` sets.
            fn overlay(&mut self, over: &RunFields) {
                $( if over.$field.is_some() { self.$field = over.$field.clone(); } )*
                if over.att.is_some() { self.att = over.att.clone(); }
            }

            fn read(&mut self, obj: &Map<String, Value>) {
                $( self.$field = obj.get($key).and_then(|v| parse_field::<$ty>($key, v)); )*
            }

            fn write(&self, out: &mut Map<String, Value>) {
                $( if let Some(v) = &self.$field { out.insert($key.to_string(), field_json(v)); } )*
                if let Some(a) = &self.att { out.insert("att".to_string(), attachment_json(a)); }
            }

            pub fn is_empty(&self) -> bool {
                *self == RunFields::default()
            }
        }
    };
}

run_fields! {
    0 color: String = "color",
    1 bg: String = "bg",
    2 bg_radius: f64 = "bgRadius",
    3 size: f64 = "size",
    4 weight: u32 = "weight",
    5 italic: bool = "italic",
    6 underline: bool = "underline",
    7 strike: bool = "strike",
    8 mono: bool = "mono",
    9 deco_style: String = "decoStyle",
    10 family: String = "family",
    11 tracking: f64 = "tracking",
    12 link: String = "link",
    13 cmd: Value = "cmd",
    14 sem: String = "sem",
}

/// One laid-out run: `[s, s + l)` of [`AttributedText::text`], in UTF-16 units.
#[derive(Clone, Debug, PartialEq)]
pub struct AttributedRun {
    pub s: usize,
    pub l: usize,
    pub fields: RunFields,
}

/// A value laid out: the text (with U+FFFC for each image) and its runs,
/// sorted and non-overlapping.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttributedText {
    pub text: String,
    pub runs: Vec<AttributedRun>,
    /// Dev-mode diagnostics: what was dropped and why. Never shown to users.
    pub warnings: Vec<String>,
}

impl AttributedText {
    /// `{"text", "runs": [{"s", "l", fields...}]}`, the form the shared vectors compare.
    pub fn to_json(&self) -> Value {
        let runs = self
            .runs
            .iter()
            .map(|r| {
                let mut m = Map::new();
                m.insert("s".into(), Value::from(r.s));
                m.insert("l".into(), Value::from(r.l));
                r.fields.write(&mut m);
                Value::Object(m)
            })
            .collect();
        let mut out = Map::new();
        out.insert("text".into(), Value::String(self.text.clone()));
        out.insert("runs".into(), Value::Array(runs));
        Value::Object(out)
    }
}

trait FieldValue: Sized {
    fn parse(key: &str, v: &Value) -> Option<Self>;
}

/// A packed `0xAARRGGBB` colour as CSS hex: `#rrggbb` when opaque, else
/// `#rrggbbaa` (the form every runtime parses the same way).
pub fn argb_css(argb: u32) -> String {
    let (a, rgb) = (argb >> 24, argb & 0x00FF_FFFF);
    if a == 0xFF {
        format!("#{rgb:06x}")
    } else {
        format!("#{rgb:06x}{a:02x}")
    }
}

impl FieldValue for String {
    fn parse(key: &str, v: &Value) -> Option<Self> {
        // `color` / `bg` may also be a packed ARGB integer (as Android writes colors).
        if matches!(key, "color" | "bg") {
            if let Some(n) = v.as_f64() {
                return (n.fract() == 0.0 && (0.0..=4_294_967_295.0).contains(&n))
                    .then(|| argb_css(n as u32));
            }
        }
        let s = v.as_str()?.trim();
        if s.is_empty() {
            return None;
        }
        match key {
            "decoStyle" => DECORATION_STYLES.contains(&s).then(|| s.to_string()),
            "sem" => SEMANTIC_TAGS.contains(&s).then(|| s.to_string()),
            _ => Some(s.to_string()),
        }
    }
}

/// Largest magnitude of a dp/px quantity (`size`, `bgRadius`, `tracking`, an
/// attachment's `w`/`h`); larger values clamp to it.
pub const MAX_DIMENSION: f64 = 10_000.0;

/// `n` clamped to +-[`MAX_DIMENSION`] and rounded to 1/1000. Bounded values
/// print the same in Rust and JavaScript (no exponent form), so every runtime
/// writes identical CSS.
fn dimension(n: f64) -> f64 {
    let r = (n.clamp(-MAX_DIMENSION, MAX_DIMENSION) * 1000.0).round() / 1000.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

impl FieldValue for f64 {
    fn parse(key: &str, v: &Value) -> Option<Self> {
        let n = dimension(v.as_f64().filter(|n| n.is_finite())?);
        match key {
            "size" => (n > 0.0).then_some(n),
            "bgRadius" => (n >= 0.0).then_some(n),
            _ => Some(n),
        }
    }
}

impl FieldValue for u32 {
    fn parse(_key: &str, v: &Value) -> Option<Self> {
        // `weight`: 1 to 1000, as CSS `font-weight`.
        let n = v.as_f64().filter(|n| n.is_finite() && n.fract() == 0.0)?;
        (1.0..=1000.0).contains(&n).then_some(n as u32)
    }
}

impl FieldValue for bool {
    fn parse(_key: &str, v: &Value) -> Option<Self> {
        v.as_bool()
    }
}

impl FieldValue for Value {
    /// `cmd`: a key in the screen's command table, or a list of keys (or of
    /// such lists), run in order -- the value of an `Action.commands_ref`.
    fn parse(_key: &str, v: &Value) -> Option<Self> {
        fn is_keys(v: &Value, depth: usize) -> bool {
            match v {
                Value::String(s) => !s.trim().is_empty(),
                Value::Array(a) => {
                    depth < 4 && !a.is_empty() && a.iter().all(|e| is_keys(e, depth + 1))
                }
                _ => false,
            }
        }
        is_keys(v, 0).then(|| v.clone())
    }
}

fn parse_field<T: FieldValue>(key: &str, v: &Value) -> Option<T> {
    T::parse(key, v)
}

trait ToJson {
    fn to_json(&self) -> Value;
}
impl ToJson for String {
    fn to_json(&self) -> Value {
        Value::String(self.clone())
    }
}
impl ToJson for f64 {
    fn to_json(&self) -> Value {
        if self.fract() == 0.0 && self.abs() < 1e15 {
            Value::from(*self as i64)
        } else {
            Value::from(*self)
        }
    }
}
impl ToJson for u32 {
    fn to_json(&self) -> Value {
        Value::from(*self)
    }
}
impl ToJson for bool {
    fn to_json(&self) -> Value {
        Value::Bool(*self)
    }
}
impl ToJson for Value {
    fn to_json(&self) -> Value {
        self.clone()
    }
}

fn field_json<T: ToJson>(v: &T) -> Value {
    v.to_json()
}

fn attachment_json(a: &Attachment) -> Value {
    let mut m = Map::new();
    m.insert("src".into(), Value::String(a.src.clone()));
    m.insert("w".into(), a.w.to_json());
    m.insert("h".into(), a.h.to_json());
    if let Some(al) = &a.align {
        m.insert("align".into(), Value::String(al.clone()));
    }
    if let Some(alt) = &a.alt {
        m.insert("alt".into(), Value::String(alt.clone()));
    }
    Value::Object(m)
}

fn parse_attachment(v: &Value) -> Option<Attachment> {
    let o = v.as_object()?;
    let src = o.get("src")?.as_str()?.trim();
    let dim = |k: &str| {
        o.get(k)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .map(dimension)
            .filter(|n| *n > 0.0)
    };
    if src.is_empty() {
        return None;
    }
    let text = |k: &str| {
        o.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Some(Attachment {
        src: src.to_string(),
        w: dim("w")?,
        h: dim("h")?,
        align: text("align").filter(|a| ATTACHMENT_ALIGNS.contains(&a.as_str())),
        alt: text("alt"),
    })
}

/// A non-negative integer offset or length; `None` when absent or invalid.
fn offset(v: Option<&Value>) -> Result<Option<usize>, ()> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v.as_f64().ok_or(())?;
            if n.is_finite() && n >= 0.0 && n.fract() == 0.0 {
                Ok(Some(if n > usize::MAX as f64 { usize::MAX } else { n as usize }))
            } else {
                Err(())
            }
        }
    }
}

fn is_low_surrogate(u: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&u)
}

/// `i` moved back to the start of the code point it falls inside.
fn snap_down(units: &[u16], i: usize) -> usize {
    if i > 0 && i < units.len() && is_low_surrogate(units[i]) {
        i - 1
    } else {
        i
    }
}

/// `i` moved forward to the end of the code point it falls inside.
fn snap_up(units: &[u16], i: usize) -> usize {
    if i > 0 && i < units.len() && is_low_surrogate(units[i]) {
        i + 1
    } else {
        i
    }
}

struct StyleRun {
    start: usize,
    end: usize,
    fields: RunFields,
}

struct AttachmentRun {
    start: usize,
    /// `== start` for an insertion.
    end: usize,
    fields: RunFields,
}

/// Lays out an `__ae_attributed` value as a binding delivers it: an object as
/// JSON text, anything else (a string, a number) as its text. JSON that does
/// not parse is shown as text, with a warning.
pub fn layout_attributed_json(json: &str) -> AttributedText {
    if !json.trim_start().starts_with('{') {
        return layout_attributed(&Value::String(json.to_string()));
    }
    match serde_json::from_str::<Value>(json) {
        Ok(v) => layout_attributed(&v),
        Err(e) => {
            let mut out = layout_attributed(&Value::String(json.to_string()));
            out.warnings.push(format!("attributed value is not JSON: {e}"));
            out
        }
    }
}

/// Lays out an `__ae_attributed` value: `{"t": text, "r": [run, ...]}`. A
/// plain string is text without runs. See the module docs for the rules.
pub fn layout_attributed(value: &Value) -> AttributedText {
    let mut warnings = Vec::new();
    let (text, runs): (&str, &[Value]) = match value {
        Value::String(s) => (s, &[]),
        Value::Object(o) => {
            let text = match o.get("t") {
                Some(Value::String(s)) => s.as_str(),
                None | Some(Value::Null) => "",
                Some(_) => {
                    warnings.push("attributed value's `t` is not a string".to_string());
                    ""
                }
            };
            let runs: &[Value] = match o.get("r") {
                Some(Value::Array(a)) => a,
                None | Some(Value::Null) => &[],
                Some(_) => {
                    warnings.push("attributed value's `r` is not a list".to_string());
                    &[]
                }
            };
            (text, runs)
        }
        Value::Null => ("", &[]),
        _ => {
            warnings.push("attributed value is not an object".to_string());
            ("", &[])
        }
    };
    let runs = if runs.len() > MAX_RUNS_PER_NODE {
        warnings.push(format!("{} runs; only the first {MAX_RUNS_PER_NODE} are used", runs.len()));
        &runs[..MAX_RUNS_PER_NODE]
    } else {
        runs
    };

    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len();
    let mut styles: Vec<StyleRun> = Vec::new();
    let mut attachments: Vec<AttachmentRun> = Vec::new();
    let mut invalid = 0usize;
    for run in runs {
        let Some(obj) = run.as_object() else {
            invalid += 1;
            continue;
        };
        // A missing `s` is 0: proto3 JSON omits zero fields.
        let (Ok(s), Ok(l)) = (offset(obj.get("s")), offset(obj.get("l"))) else {
            invalid += 1;
            continue;
        };
        let s = s.unwrap_or(0);
        let mut fields = RunFields::default();
        fields.read(obj);
        if let Some(att_value) = obj.get("att").filter(|v| !v.is_null()) {
            let Some(att) = parse_attachment(att_value) else {
                invalid += 1;
                continue;
            };
            fields.att = Some(att);
            let start = snap_down(&units, s.min(len));
            let end = match l {
                None | Some(0) => start,
                Some(l) => snap_up(&units, s.saturating_add(l).min(len)).max(start),
            };
            attachments.push(AttachmentRun { start, end, fields });
            continue;
        }
        let start = snap_down(&units, s.min(len));
        let end = match l {
            None => len,
            Some(l) => snap_up(&units, s.saturating_add(l).min(len)),
        };
        if end > start && !fields.is_empty() {
            styles.push(StyleRun { start, end, fields });
        }
    }
    if invalid > 0 {
        warnings.push(format!("{invalid} malformed runs dropped"));
    }

    let segments = overlay(&styles);

    // Attachments in text order (list order at one offset); drop any that
    // overlaps an earlier one's replaced range.
    let mut order: Vec<usize> = (0..attachments.len()).collect();
    order.sort_by_key(|&i| (attachments[i].start, i));
    let mut accepted: Vec<&AttachmentRun> = Vec::new();
    let mut frontier = 0usize;
    let mut overlapping = 0usize;
    for i in order {
        let a = &attachments[i];
        if a.start < frontier {
            overlapping += 1;
            continue;
        }
        frontier = frontier.max(a.end);
        accepted.push(a);
    }
    if overlapping > 0 {
        warnings.push(format!("{overlapping} overlapping attachments dropped"));
    }

    let mut out = Emitter { units: &units, text: Vec::with_capacity(len), runs: Vec::new() };
    let mut cursor = 0usize;
    for a in accepted {
        out.emit_text(cursor, a.start, &segments);
        let mut fields = if a.end > a.start {
            shared_fields(&segments, a.start, a.end)
        } else if a.start > 0 && a.start < len {
            let mut before = fields_at(&segments, a.start - 1);
            before.retain_shared(&fields_at(&segments, a.start));
            before
        } else {
            RunFields::default()
        };
        fields.overlay(&a.fields);
        out.push(OBJECT_REPLACEMENT, fields);
        cursor = a.end;
    }
    out.emit_text(cursor, len, &segments);
    AttributedText { text: String::from_utf16_lossy(&out.text), runs: out.runs, warnings }
}

/// Splits `styles` into non-overlapping segments, each field taken from the
/// last run (in list order) over the segment that sets it.
fn overlay(styles: &[StyleRun]) -> Vec<AttributedRun> {
    let mut bounds: Vec<usize> = styles.iter().flat_map(|r| [r.start, r.end]).collect();
    bounds.sort_unstable();
    bounds.dedup();
    let mut starts: Vec<usize> = (0..styles.len()).collect();
    starts.sort_by_key(|&i| styles[i].start);
    let mut ends: Vec<usize> = (0..styles.len()).collect();
    ends.sort_by_key(|&i| styles[i].end);
    let mut active: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); FIELD_COUNT];
    let (mut si, mut ei) = (0usize, 0usize);
    let mut out: Vec<AttributedRun> = Vec::new();
    for w in bounds.windows(2) {
        let (lo, hi) = (w[0], w[1]);
        while ei < ends.len() && styles[ends[ei]].end <= lo {
            let i = ends[ei];
            for f in 0..FIELD_COUNT {
                if styles[i].fields.sets(f) {
                    active[f].remove(&i);
                }
            }
            ei += 1;
        }
        while si < starts.len() && styles[starts[si]].start <= lo {
            let i = starts[si];
            if styles[i].end > lo {
                for f in 0..FIELD_COUNT {
                    if styles[i].fields.sets(f) {
                        active[f].insert(i);
                    }
                }
            }
            si += 1;
        }
        let mut fields = RunFields::default();
        for (f, set) in active.iter().enumerate() {
            if let Some(&i) = set.last() {
                fields.copy_field(f, &styles[i].fields);
            }
        }
        if fields.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(prev) if prev.s + prev.l == lo && prev.fields == fields => prev.l += hi - lo,
            _ => out.push(AttributedRun { s: lo, l: hi - lo, fields }),
        }
    }
    out
}

/// The fields over UTF-16 unit `i` of the original text.
fn fields_at(segments: &[AttributedRun], i: usize) -> RunFields {
    let idx = segments.partition_point(|r| r.s + r.l <= i);
    match segments.get(idx) {
        Some(r) if r.s <= i => r.fields.clone(),
        _ => RunFields::default(),
    }
}

/// The fields every unit of `[start, end)` shares.
fn shared_fields(segments: &[AttributedRun], start: usize, end: usize) -> RunFields {
    let mut shared = fields_at(segments, start);
    let mut i = start;
    while i < end && !shared.is_empty() {
        let idx = segments.partition_point(|r| r.s + r.l <= i);
        match segments.get(idx) {
            Some(r) if r.s <= i => {
                shared.retain_shared(&r.fields);
                i = r.s + r.l;
            }
            // A gap: no fields there.
            _ => return RunFields::default(),
        }
    }
    shared
}

struct Emitter<'a> {
    units: &'a [u16],
    text: Vec<u16>,
    runs: Vec<AttributedRun>,
}

impl Emitter<'_> {
    /// Appends original units `[from, to)` with the segments over them.
    fn emit_text(&mut self, from: usize, to: usize, segments: &[AttributedRun]) {
        if to <= from {
            return;
        }
        let base = self.text.len();
        self.text.extend_from_slice(&self.units[from..to]);
        let first = segments.partition_point(|r| r.s + r.l <= from);
        for r in &segments[first..] {
            if r.s >= to {
                break;
            }
            let s = r.s.max(from);
            let e = (r.s + r.l).min(to);
            self.add_run(base + (s - from), e - s, r.fields.clone());
        }
    }

    fn push(&mut self, unit: u16, fields: RunFields) {
        let at = self.text.len();
        self.text.push(unit);
        if !fields.is_empty() {
            self.add_run(at, 1, fields);
        }
    }

    fn add_run(&mut self, s: usize, l: usize, fields: RunFields) {
        match self.runs.last_mut() {
            Some(prev) if prev.s + prev.l == s && prev.fields == fields && fields.att.is_none() => {
                prev.l += l
            }
            _ => self.runs.push(AttributedRun { s, l, fields }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const VECTORS: &str = include_str!("../../tools/testing/testdata/attributed_run_vectors.json");

    #[test]
    fn shared_vectors() {
        let doc: Value = serde_json::from_str(VECTORS).expect("vectors parse");
        let cases = doc["cases"].as_array().expect("cases");
        assert!(cases.len() >= 20, "vector file looks truncated");
        for case in cases {
            let name = case["name"].as_str().expect("name");
            let got = layout_attributed(&case["input"]);
            assert_eq!(got.to_json(), case["expected"], "{name}: {:?}", got.warnings);
            if let Some(w) = case.get("warnings") {
                assert_eq!(
                    got.warnings.len(),
                    w.as_u64().unwrap() as usize,
                    "{name}: {:?}",
                    got.warnings
                );
            }
        }
    }

    #[test]
    fn caps_the_run_list() {
        let runs: Vec<Value> = (0..MAX_RUNS_PER_NODE + 5)
            .map(|i| json!({"s": i % 3, "l": 1, "weight": 700}))
            .collect();
        let got = layout_attributed(&json!({"t": "abc", "r": runs}));
        assert_eq!(got.warnings.len(), 1);
        assert_eq!(got.runs.len(), 1);
        assert_eq!((got.runs[0].s, got.runs[0].l), (0, 3));
    }

    #[test]
    fn many_overlapping_runs_stay_fast() {
        // Every run covers the whole text and sets one field: a quadratic
        // overlay would take ~10^8 steps here.
        let runs: Vec<Value> = (0..MAX_RUNS_PER_NODE)
            .map(|i| json!({"s": i % 1000, "l": 2000, "size": 10 + i % 7}))
            .collect();
        let t = "x".repeat(3000);
        let start = std::time::Instant::now();
        let got = layout_attributed(&json!({"t": t, "r": runs}));
        assert!(!got.runs.is_empty());
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn binding_text_that_is_not_an_object_is_plain_text() {
        let got = layout_attributed_json("{not json");
        assert_eq!(got.text, "{not json");
        assert_eq!(got.warnings.len(), 1);
        for plain in ["hello", "42", "[1,2]", ""] {
            let got = layout_attributed_json(plain);
            assert_eq!((got.text.as_str(), got.runs.len(), got.warnings.len()), (plain, 0, 0));
        }
        let got = layout_attributed_json(r#"{"t":"ab","r":[{"s":1,"weight":700}]}"#);
        assert_eq!((got.text.as_str(), got.runs.len()), ("ab", 1));
    }
}
