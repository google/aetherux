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

//! Selection-aware chart editing with a model: prompts that carry the current code, the data
//! schema, the selected marks (with their data and edge endpoints) and the instruction; code
//! extraction; a validate-and-repair loop; and optional constraints checked before a host swaps
//! the new chart in (the running chart is never replaced by one that fails).
//!
//! Engine-agnostic: the caller passes a validator (D3-Live's `validate`, Mermaid-Live's
//! `validate`, or a host's FFI call).

use serde_json::{json, Value};

use crate::provider::{complete, Message, Provider, Transport};

/// The chart language being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    D3,
    Mermaid,
}

impl Dialect {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "d3" | "d3-live" | "javascript" | "js" => Some(Self::D3),
            "mermaid" | "mermaid-live" => Some(Self::Mermaid),
            _ => None,
        }
    }

    fn fence(self) -> &'static str {
        match self {
            Self::D3 => "js",
            Self::Mermaid => "mermaid",
        }
    }
}

/// D3-Live's rules, in the shape a model follows.
pub const D3_SYSTEM_PROMPT: &str = "You write D3 v7 chart code for D3-Live, which runs it natively \
on web, Android and iOS with no browser DOM and no network.\n\
Your code is the BODY of `(d3, svg, data, state, width, height, theme, emit) => { ... }`.\n\
- Draw into `svg` (already sized, with a viewBox). Never d3.select('body'/'#id'), d3.create('svg'), \
document.*, or `return svg.node()`.\n\
- Read the dataset from `data` and host state from `state`. Never d3.csv/d3.json/fetch.\n\
- Color with `theme`: theme.text, theme.muted, theme.axis, theme.grid, theme.accent, theme.palette[i] \
(10 colors). Axes: `.call(d3.axisBottom(x)).attr('color', theme.axis)`.\n\
- Give every mark a stable id (`.attr('id', d => ...)`) and an aria-label; links bound to \
{source, target} become selectable edges.\n\
- Keep marks and labels inside the margins; no overlapping labels; font-size >= 10.\n\
- No .html(), <foreignObject>, <script>, or javascript: links.\n\
- Interactions: .on('click'|'pointermove', (event, d) => ...), d3.zoom, d3.brushX, d3.drag, \
transitions and emit(name, payload) work.\n\
Reply with the complete updated code in one ```js block, then one short sentence describing the change.";

/// Mermaid-Live's rules.
pub const MERMAID_SYSTEM_PROMPT: &str = "You edit Mermaid diagrams for Mermaid-Live. Supported: \
flowchart/graph, sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie, xychart-beta. \
Keep node ids stable (hosts react to them), put display text in labels, close every block, use \
`click id callback` (never href). Reply with the complete updated diagram in one ```mermaid block, \
then one short sentence describing the change.";

/// What a validator reports about a candidate.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Validation {
    /// Compiled and drew (no errors).
    pub ok: bool,
    /// `{code, severity, message, hint}` objects.
    pub diagnostics: Vec<Value>,
    /// Hit target ids in the drawn chart.
    pub pick_ids: Vec<String>,
}

impl Validation {
    pub fn from_json(v: &Value) -> Self {
        Self {
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false),
            diagnostics: v.get("diagnostics").and_then(Value::as_array).cloned().unwrap_or_default(),
            pick_ids: v
                .get("pickIds")
                .or_else(|| v.get("hits"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|h| h.as_str().map(str::to_string).or_else(|| h.get("id")?.as_str().map(str::to_string))).collect())
                .unwrap_or_default(),
        }
    }

    fn codes(&self) -> Vec<String> {
        self.diagnostics.iter().filter_map(|d| d.get("code")?.as_str().map(str::to_string)).collect()
    }

    fn errors(&self) -> Vec<&Value> {
        self.diagnostics.iter().filter(|d| d.get("severity").and_then(Value::as_str) == Some("error")).collect()
    }
}

/// Checks applied to an edit before it is accepted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Constraints {
    /// Keep reading `data` (no new `DL407`).
    pub preserve_data_binding: bool,
    /// Keep axes, labels or a legend (no new `DL406`).
    pub preserve_axes: bool,
    /// No new layout or accessibility findings (`DL4xx`, `DL6xx`, `ML4xx`).
    pub no_lint_regressions: bool,
    /// These hit ids must still exist.
    pub preserve_picks: Vec<String>,
}

impl Constraints {
    pub fn from_json(v: &Value) -> Self {
        let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        Self {
            preserve_data_binding: b("preserveDataBinding"),
            preserve_axes: b("preserveAxes"),
            no_lint_regressions: b("noLintRegressions"),
            preserve_picks: v
                .get("preservePicks")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
        }
    }
}

/// The violated constraints of `after` relative to `before`.
pub fn check_constraints(c: &Constraints, before: &Validation, after: &Validation) -> Vec<String> {
    let (b, a) = (before.codes(), after.codes());
    let new = |code: &str| a.iter().any(|x| x == code) && !b.iter().any(|x| x == code);
    let mut out = Vec::new();
    if c.preserve_data_binding && new("DL407") {
        out.push("The edit stopped binding `data` (DL407): draw marks from `data`.".to_string());
    }
    if c.preserve_axes && new("DL406") {
        out.push("The edit removed axes, labels or the legend (DL406): keep them.".to_string());
    }
    if c.no_lint_regressions {
        for code in a.iter().filter(|x| x.starts_with("DL4") || x.starts_with("DL6") || x.starts_with("ML4")) {
            if !b.contains(code) && !out.iter().any(|o| o.contains(code.as_str())) {
                out.push(format!("The edit introduced {code}: fix it."));
            }
        }
    }
    let missing: Vec<&String> = c.preserve_picks.iter().filter(|id| !after.pick_ids.contains(id)).collect();
    if !missing.is_empty() {
        out.push(format!(
            "These mark ids must still exist: {}.",
            missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        ));
    }
    out
}

/// An edit to make.
#[derive(Debug, Clone)]
pub struct EditRequest {
    pub dialect: Dialect,
    /// Current source; empty to write a new chart.
    pub code: String,
    pub instruction: String,
    pub data: Value,
    pub state: Value,
    /// Selected picks (`id`, `kind`, `label`, `from`, `to`, `datum`).
    pub selection: Vec<Value>,
    pub constraints: Constraints,
    pub max_repairs: usize,
}

impl EditRequest {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        Ok(Self {
            dialect: v.get("dialect").and_then(Value::as_str).and_then(Dialect::parse).unwrap_or(Dialect::D3),
            code: v.get("code").and_then(Value::as_str).unwrap_or("").to_string(),
            instruction: v.get("instruction").and_then(Value::as_str).ok_or("`instruction` is required")?.to_string(),
            data: v.get("data").cloned().unwrap_or(Value::Null),
            state: v.get("state").cloned().unwrap_or(Value::Null),
            selection: v.get("selection").and_then(Value::as_array).cloned().unwrap_or_default(),
            constraints: v.get("constraints").map(Constraints::from_json).unwrap_or_default(),
            max_repairs: v.get("maxRepairs").and_then(Value::as_u64).unwrap_or(2).min(5) as usize,
        })
    }
}

/// A compact description of `data` for prompts: shape, fields with types, and sample rows.
pub fn describe_data(data: &Value) -> String {
    match data {
        Value::Array(rows) if rows.is_empty() => "data: [] (empty)".into(),
        Value::Array(rows) => {
            let mut fields: Vec<(String, &'static str)> = Vec::new();
            for r in rows.iter().take(50) {
                if let Value::Object(o) = r {
                    for (k, v) in o {
                        if !fields.iter().any(|(f, _)| f == k) {
                            let t = match v {
                                Value::Number(_) => "number",
                                Value::String(_) => "string",
                                Value::Bool(_) => "boolean",
                                Value::Array(_) => "array",
                                Value::Object(_) => "object",
                                Value::Null => "null",
                            };
                            fields.push((k.clone(), t));
                        }
                    }
                }
            }
            let sample: Vec<String> = rows.iter().take(3).map(|r| truncate(&r.to_string(), 200)).collect();
            if fields.is_empty() {
                format!("data: array of {} values, e.g. {}", rows.len(), sample.join(", "))
            } else {
                format!(
                    "data: array of {} rows with fields {}; first rows: {}",
                    rows.len(),
                    fields.iter().map(|(k, t)| format!("{k}: {t}")).collect::<Vec<_>>().join(", "),
                    sample.join(", ")
                )
            }
        }
        Value::Object(o) => format!(
            "data: object with keys {}: {}",
            o.keys().take(12).cloned().collect::<Vec<_>>().join(", "),
            truncate(&data.to_string(), 400)
        ),
        Value::Null => "data: none".into(),
        other => format!("data: {}", truncate(&other.to_string(), 200)),
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

fn describe_selection(sel: &[Value]) -> String {
    sel.iter()
        .take(24)
        .map(|p| {
            let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
            let mut line = format!("- {} `{}`", if s("kind").is_empty() { "mark" } else { s("kind") }, s("id"));
            if !s("label").is_empty() && s("label") != s("id") {
                line.push_str(&format!(" \"{}\"", s("label")));
            }
            if !s("from").is_empty() {
                line.push_str(&format!(" ({} → {})", s("from"), s("to")));
            }
            if let Some(d) = p.get("datum").filter(|d| !d.is_null()) {
                line.push_str(&format!(" datum {}", truncate(&d.to_string(), 160)));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first chat turn(s) for `req`.
pub fn edit_messages(req: &EditRequest) -> Vec<Message> {
    let system = match req.dialect {
        Dialect::D3 => D3_SYSTEM_PROMPT,
        Dialect::Mermaid => MERMAID_SYSTEM_PROMPT,
    };
    let mut user = String::new();
    if req.code.trim().is_empty() {
        user.push_str(&format!("Write a new chart: {}\n", req.instruction));
    } else {
        user.push_str(&format!("Current code:\n```{}\n{}\n```\n", req.dialect.fence(), req.code.trim_end()));
    }
    if req.dialect == Dialect::D3 {
        user.push_str(&format!("\n{}\n", describe_data(&req.data)));
        if req.state.as_object().is_some_and(|o| !o.is_empty()) {
            user.push_str(&format!("state: {}\n", truncate(&req.state.to_string(), 400)));
        }
    }
    if !req.selection.is_empty() {
        user.push_str(&format!(
            "\nThe user has selected these marks; \"this\", \"these\", \"selected\" and \"it\" refer to them:\n{}\n",
            describe_selection(&req.selection)
        ));
    }
    if !req.code.trim().is_empty() {
        user.push_str(&format!("\nChange: {}\n", req.instruction));
    }
    let c = &req.constraints;
    let mut rules = Vec::new();
    if c.preserve_data_binding {
        rules.push("keep drawing from `data`".to_string());
    }
    if c.preserve_axes {
        rules.push("keep the axes, labels and legend".to_string());
    }
    if !c.preserve_picks.is_empty() {
        rules.push(format!("keep these mark ids: {}", c.preserve_picks.join(", ")));
    }
    if !rules.is_empty() {
        user.push_str(&format!("Constraints: {}.\n", rules.join("; ")));
    }
    vec![Message::text("system", system), Message::text("user", user)]
}

/// The follow-up turn after a failed candidate.
pub fn repair_message(dialect: Dialect, diagnostics: &[Value], violations: &[String]) -> Message {
    let mut text = String::from("That code has problems. Fix them and reply with the complete code again.\n");
    for d in diagnostics.iter().take(12) {
        let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("");
        text.push_str(&format!("- {} ({}): {}", s("code"), s("severity"), s("message")));
        let hint = if s("hint").is_empty() { s("suggestedFix") } else { s("hint") };
        if !hint.is_empty() {
            text.push_str(&format!(" Hint: {hint}"));
        }
        text.push('\n');
    }
    for v in violations {
        text.push_str(&format!("- {v}\n"));
    }
    text.push_str(&format!("Reply with one ```{} block.", dialect.fence()));
    Message::text("user", text)
}

/// The code in a model reply: the longest fenced block of the dialect (or any fence), else the
/// whole reply minus prose lines.
pub fn extract_code(reply: &str, dialect: Dialect) -> String {
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut rest = reply;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let lang_end = after.find('\n').unwrap_or(after.len());
        let lang = after[..lang_end].trim().to_lowercase();
        let body_start = (lang_end + 1).min(after.len());
        let Some(end) = after[body_start..].find("```") else {
            // Unclosed fence (truncated reply): take the rest.
            blocks.push((lang, after[body_start..].to_string()));
            break;
        };
        blocks.push((lang, after[body_start..body_start + end].to_string()));
        rest = &after[body_start + end + 3..];
    }
    let wanted: &[&str] = match dialect {
        Dialect::D3 => &["js", "javascript", "d3", "ts", "typescript", "jsx"],
        Dialect::Mermaid => &["mermaid", "mmd"],
    };
    let pick = blocks
        .iter()
        .filter(|(l, _)| wanted.contains(&l.as_str()))
        .max_by_key(|(_, b)| b.len())
        .or_else(|| blocks.iter().filter(|(l, _)| l != "json").max_by_key(|(_, b)| b.len()));
    match pick {
        Some((_, b)) => b.trim().to_string() + "\n",
        None => reply.trim().to_string() + "\n",
    }
}

/// The first ```json block in a reply, parsed.
pub fn extract_json_block(reply: &str) -> Option<Value> {
    let i = reply.find("```json")?;
    let body = &reply[i + 7..];
    let end = body.find("```")?;
    serde_json::from_str(body[..end].trim()).ok()
}

/// The outcome of [`edit`].
#[derive(Debug, Clone, PartialEq)]
pub struct EditResult {
    /// Whether `code` is new and passed validation and constraints.
    pub applied: bool,
    /// The accepted code, or the original when nothing passed.
    pub code: String,
    /// The best failing candidate, when nothing passed (for showing what went wrong).
    pub rejected: Option<String>,
    pub attempts: usize,
    pub diagnostics: Vec<Value>,
    pub violations: Vec<String>,
    /// The model's one-line description of the change.
    pub summary: String,
}

impl EditResult {
    pub fn to_json(&self) -> Value {
        json!({
            "applied": self.applied,
            "code": self.code,
            "rejected": self.rejected,
            "attempts": self.attempts,
            "diagnostics": self.diagnostics,
            "violations": self.violations,
            "summary": self.summary,
        })
    }
}

fn summary_of(reply: &str) -> String {
    let after = reply.rsplit("```").next().unwrap_or("").trim();
    truncate(after.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim(), 200)
}

/// Edits with validate-and-repair. `validate` checks a candidate (and the original, for
/// constraints). Model errors end the loop and keep the original.
pub fn edit(
    req: &EditRequest,
    provider: &Provider,
    transport: &dyn Transport,
    validate: &mut dyn FnMut(&str) -> Validation,
) -> EditResult {
    let before = if req.code.trim().is_empty() { Validation { ok: true, ..Validation::default() } } else { validate(&req.code) };
    let mut messages = edit_messages(req);
    let mut result = EditResult {
        applied: false,
        code: req.code.clone(),
        rejected: None,
        attempts: 0,
        diagnostics: vec![],
        violations: vec![],
        summary: String::new(),
    };
    for _ in 0..=req.max_repairs {
        result.attempts += 1;
        let reply = match complete(provider, &messages, transport) {
            Ok(r) => r,
            Err(e) => {
                result.violations = vec![e];
                return result;
            }
        };
        let candidate = extract_code(&reply, req.dialect);
        let after = validate(&candidate);
        let violations = if after.ok { check_constraints(&req.constraints, &before, &after) } else { vec![] };
        result.diagnostics = after.diagnostics.clone();
        result.violations = violations.clone();
        if after.ok && violations.is_empty() {
            result.applied = true;
            result.code = candidate;
            result.rejected = None;
            result.summary = summary_of(&reply);
            return result;
        }
        result.rejected = Some(candidate);
        messages.push(Message::text("assistant", reply));
        let problems: Vec<Value> = after.errors().into_iter().cloned().collect();
        let problems = if problems.is_empty() { after.diagnostics.clone() } else { problems };
        messages.push(repair_message(req.dialect, if after.ok { &[] } else { &problems }, &violations));
    }
    result
}

/// Chat turns asking a model to pick hit ids for a selection query (when [`crate::select`] is
/// unsure).
pub fn select_messages(picks: &[Value], query: &str) -> Vec<Message> {
    let catalog: Vec<String> = picks
        .iter()
        .take(128)
        .map(|p| {
            let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
            let mut l = format!("{} [{}] {}", s("id"), if s("kind").is_empty() { "mark" } else { s("kind") }, s("label"));
            if !s("from").is_empty() {
                l.push_str(&format!(" {}→{}", s("from"), s("to")));
            }
            if let Some(d) = p.get("datum").filter(|d| !d.is_null()) {
                l.push_str(&format!(" {}", truncate(&d.to_string(), 100)));
            }
            l
        })
        .collect();
    vec![
        Message::text(
            "system",
            "You map a user's request to chart marks. Reply with JSON only: \
             {\"ids\": [mark ids], \"mode\": \"replace\"|\"add\"|\"remove\"|\"clear\"}. Use only ids from the list.",
        ),
        Message::text("user", format!("Marks:\n{}\n\nRequest: {query}", catalog.join("\n"))),
    ]
}

/// Parses a [`select_messages`] reply, keeping only known ids.
pub fn parse_select_reply(reply: &str, picks: &[Value]) -> crate::select::Selection {
    use crate::select::{SelectMode, Selection};
    let start = reply.find('{').unwrap_or(0);
    let end = reply.rfind('}').map_or(reply.len(), |e| e + 1);
    let v: Value = serde_json::from_str(reply.get(start..end).unwrap_or("{}")).unwrap_or(Value::Null);
    let known: Vec<&str> = picks.iter().filter_map(|p| p.get("id")?.as_str()).collect();
    let ids: Vec<String> = v
        .get("ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).filter(|id| known.contains(id)).map(str::to_string).collect())
        .unwrap_or_default();
    let mode = match v.get("mode").and_then(Value::as_str) {
        Some("add") => SelectMode::Add,
        Some("remove") => SelectMode::Remove,
        Some("clear") => SelectMode::Clear,
        Some("toggle") => SelectMode::Toggle,
        _ => SelectMode::Replace,
    };
    let confidence = if ids.is_empty() && mode != SelectMode::Clear { 0.0 } else { 0.8 };
    Selection { ids, mode, confidence, candidates: vec![], reason: "model".into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{ApiKind, MockTransport};

    fn provider() -> Provider {
        Provider { kind: ApiKind::OpenAi, endpoint: "http://mock".into(), model: "m".into(), api_key: None, temperature: None, max_tokens: 100 }
    }

    fn req(code: &str, instruction: &str) -> EditRequest {
        EditRequest {
            dialect: Dialect::D3,
            code: code.into(),
            instruction: instruction.into(),
            data: json!([{"month": "Jan", "total": 4}]),
            state: json!({}),
            selection: vec![json!({"id": "bar-Jan", "kind": "mark", "datum": {"month": "Jan", "total": 4}})],
            constraints: Constraints::default(),
            max_repairs: 2,
        }
    }

    #[test]
    fn prompts_carry_code_data_and_selection() {
        let m = edit_messages(&req("svg.append('g');", "make it orange"));
        let u = m[1].text_content();
        assert!(u.contains("```js\nsvg.append('g');\n```"));
        assert!(u.contains("fields month: string, total: number"));
        assert!(u.contains("mark `bar-Jan` datum {\"month\":\"Jan\",\"total\":4}"));
        assert!(u.ends_with("Change: make it orange\n"));
    }

    #[test]
    fn extracts_fenced_code() {
        assert_eq!(extract_code("Sure:\n```javascript\nsvg.append('g');\n```\nDone.", Dialect::D3), "svg.append('g');\n");
        assert_eq!(extract_code("```json\n[1]\n```\n```js\na();\n```", Dialect::D3), "a();\n");
        assert_eq!(extract_code("```mermaid\nflowchart LR\n A-->B", Dialect::Mermaid), "flowchart LR\n A-->B\n");
        assert_eq!(extract_code("svg.append('g');", Dialect::D3), "svg.append('g');\n");
        assert_eq!(extract_json_block("x ```json\n{\"a\":1}\n``` y"), Some(json!({"a": 1})));
    }

    #[test]
    fn repairs_until_valid_and_reports_summary() {
        let t = MockTransport::new(["```js\nbroken(\n```".to_string(), "```js\nok();\n```\nMade the bar orange.".to_string()]);
        let mut calls = Vec::new();
        let mut validate = |c: &str| {
            calls.push(c.to_string());
            if c.contains("broken") {
                Validation { ok: false, diagnostics: vec![json!({"code": "DL101", "severity": "error", "message": "SyntaxError"})], pick_ids: vec![] }
            } else {
                Validation { ok: true, diagnostics: vec![], pick_ids: vec!["bar-Jan".into()] }
            }
        };
        let r = edit(&req("orig();", "orange"), &provider(), &t, &mut validate);
        assert!(r.applied, "{r:?}");
        assert_eq!(r.code, "ok();\n");
        assert_eq!(r.attempts, 2);
        assert_eq!(r.summary, "Made the bar orange.");
        let second = &t.seen.lock().unwrap()[1];
        assert!(second.contains("DL101"), "repair turn carries diagnostics");
    }

    #[test]
    fn constraints_reject_and_keep_the_original() {
        let t = MockTransport::new(std::iter::repeat_n("```js\nx();\n```".to_string(), 3));
        let mut validate = |c: &str| {
            if c.starts_with("orig") {
                Validation { ok: true, diagnostics: vec![], pick_ids: vec!["bar-Jan".into()] }
            } else {
                Validation { ok: true, diagnostics: vec![json!({"code": "DL402", "severity": "warning", "message": "overlap"})], pick_ids: vec![] }
            }
        };
        let mut r0 = req("orig();", "x");
        r0.constraints = Constraints { no_lint_regressions: true, preserve_picks: vec!["bar-Jan".into()], ..Constraints::default() };
        let r = edit(&r0, &provider(), &t, &mut validate);
        assert!(!r.applied);
        assert_eq!(r.code, "orig();");
        assert_eq!(r.rejected.as_deref(), Some("x();\n"));
        assert_eq!(r.attempts, 3);
        assert!(r.violations.iter().any(|v| v.contains("DL402")) && r.violations.iter().any(|v| v.contains("bar-Jan")));
    }

    #[test]
    fn model_selection_keeps_known_ids() {
        let picks = vec![json!({"id": "a"}), json!({"id": "b"})];
        let s = parse_select_reply("Here: {\"ids\": [\"b\", \"zzz\"], \"mode\": \"add\"}", &picks);
        assert_eq!(s.ids, ["b"]);
        assert_eq!(s.mode, crate::select::SelectMode::Add);
        assert!(select_messages(&picks, "the second")[1].text_content().contains("b [mark]"));
    }
}
