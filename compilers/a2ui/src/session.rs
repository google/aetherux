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

//! A live A2UI surface: messages stream in, screens and deltas stream out.
//!
//! A [`Session`] owns the message stream as text (A2UI streams are JSONL, so
//! appending a chunk keeps the buffer a valid stream). Each [`Session::push`]
//! validates the chunk, re-runs the single-pass compile over the buffer -- the
//! borrowed fold makes that cheap and keeps the session free of
//! self-referential state -- and diffs the result against the previous screen:
//!
//! * `TreePatches` for the components that changed ([`crate::diff`]);
//! * a `StateDelta` for the data-model keys that changed.
//!
//! When the buffer grows past [`COMPACT_AT_BYTES`] it is rewritten as one
//! canonical `createSurface` per live surface, so a long conversation does
//! not make every compile slower.

use std::collections::BTreeMap;

use aether_common::DiagnosticSink;
use layout_rust_proto::{
    ActionResponse, LayoutResponse, PatchOpType, StateDelta, TreePatches, UIScreen,
};
use protobuf::Serialize as _;

use crate::json::{write_json_string, Doc, Value};
use crate::model::{self, Surfaces};
use crate::{diff, CompileOptions};

/// Buffer size beyond which the stream is compacted.
pub const COMPACT_AT_BYTES: usize = 256 * 1024;

/// What one [`Session::push`] produced.
pub struct Update {
    /// The full screen after the chunk.
    pub screen: UIScreen,
    /// Its serialization (what a layout request serves).
    pub screen_bytes: Vec<u8>,
    /// Edits from the previous screen to this one.
    pub tree_patches: TreePatches,
    /// Data-model keys added, changed or removed.
    pub state_delta: StateDelta,
    /// Increments on every accepted chunk.
    pub revision: u64,
    /// Serialized `rendererFunctionResponse` envelopes for any
    /// `callRendererFunction` (or v0.9 `callFunction`) messages in the chunk.
    pub function_responses: Vec<String>,
}

impl Update {
    /// A `LayoutResponse` carrying the incremental update (`tree_patches` +
    /// `state_delta`), for clients mounted on the previous revision.
    pub fn incremental_response(&self) -> LayoutResponse {
        let mut r = LayoutResponse::new();
        r.set_tree_patches(self.tree_patches.clone());
        r.set_state_delta(self.state_delta.clone());
        r.set_state_version(self.revision.to_string());
        r
    }

    /// An `ActionResponse` carrying the incremental update (`tree_patches` +
    /// `state_delta`), for server actions answering native or gRPC clients.
    pub fn action_response(&self) -> ActionResponse {
        let mut r = ActionResponse::new();
        r.set_tree_patches(self.tree_patches.clone());
        r.set_state_delta(self.state_delta.clone());
        r
    }
}

/// A streaming A2UI surface session.
pub struct Session {
    route: String,
    file: String,
    action_url: Option<String>,
    state_prefix: Option<String>,
    endpoints: Option<aether_common::endpoints::EndpointsConfig>,
    strict: bool,
    base_dir: Option<std::path::PathBuf>,
    catalogs: Option<crate::catalog::CatalogRegistry>,
    buffer: String,
    screen_bytes: Vec<u8>,
    last_incremental_bytes: Vec<u8>,
    state: BTreeMap<String, Vec<u8>>,
    revision: u64,
    processed_renderer_calls: usize,
}

impl Session {
    /// A session for the surface served at `route`.
    pub fn new(route: &str) -> Self {
        Self {
            route: route.to_string(),
            file: format!("{route}.a2ui.jsonl"),
            action_url: None,
            state_prefix: None,
            endpoints: None,
            strict: false,
            base_dir: None,
            catalogs: None,
            buffer: String::new(),
            screen_bytes: Vec::new(),
            last_incremental_bytes: Vec::new(),
            state: BTreeMap::new(),
            revision: 0,
            processed_renderer_calls: 0,
        }
    }

    pub fn with_action_url(mut self, url: &str) -> Self {
        self.action_url = Some(url.to_string());
        self
    }

    /// Overrides the data-model state prefix (see [`CompileOptions::state_prefix`]).
    pub fn with_state_prefix(mut self, prefix: &str) -> Self {
        self.state_prefix = Some(prefix.to_string());
        self
    }

    /// Sets the `endpoints` configuration used to stamp `ServerActionParams`.
    pub fn with_endpoints(mut self, endpoints: aether_common::endpoints::EndpointsConfig) -> Self {
        self.endpoints = Some(endpoints);
        self
    }

    /// Enables or disables Strict Mode (`Decision 2.1` vs `Decision 2.2`).
    pub fn with_strict(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }

    /// Sets the application base directory for resolving relative catalog paths
    /// and `native_views/` manifests.
    pub fn with_base_dir(mut self, base_dir: impl Into<std::path::PathBuf>) -> Self {
        self.base_dir = Some(base_dir.into());
        self
    }

    /// Sets pre-loaded custom component catalogs.
    pub fn with_catalogs(mut self, catalogs: crate::catalog::CatalogRegistry) -> Self {
        self.catalogs = Some(catalogs);
        self
    }

    pub fn route(&self) -> &str {
        &self.route
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The message stream so far (compacted).
    pub fn source(&self) -> &str {
        &self.buffer
    }

    /// The current screen, serialized (empty before the first push).
    pub fn screen_bytes(&self) -> &[u8] {
        &self.screen_bytes
    }

    /// The incremental `LayoutResponse` (`tree_patches` + `state_delta` +
    /// `state_version`) produced by the most recent [`Session::push`],
    /// serialized (empty before the first push).
    pub fn incremental_response_bytes(&self) -> &[u8] {
        &self.last_incremental_bytes
    }

    /// Discards every message.
    pub fn reset(&mut self) {
        self.buffer.clear();
        self.screen_bytes.clear();
        self.last_incremental_bytes.clear();
        self.state.clear();
        self.processed_renderer_calls = 0;
    }

    fn options(&self) -> CompileOptions<'_> {
        CompileOptions {
            file: &self.file,
            route: &self.route,
            action_url: self.action_url.as_deref(),
            state_prefix: self.state_prefix.as_deref(),
            endpoints: self.endpoints.as_ref(),
            strict: self.strict,
            base_dir: self.base_dir.as_deref(),
            catalogs: self.catalogs.as_ref(),
            ..CompileOptions::default()
        }
    }

    /// Appends `chunk` (one or more A2UI JSON/JSONL messages or an A2UI
    /// Express `.a2ui` fragment) and recompiles. Returns `None`, leaving the
    /// session unchanged, when the chunk cannot be parsed or contains protocol
    /// errors.
    pub fn push(&mut self, chunk: &str, sink: &mut DiagnosticSink) -> Option<Update> {
        let owned_jsonl;
        let effective_chunk = if crate::express::is_express_source(chunk, &self.file) {
            match crate::express::compile_express_to_a2ui_jsonl(chunk, !self.buffer.is_empty()) {
                Ok(jsonl) => {
                    owned_jsonl = jsonl;
                    owned_jsonl.as_str()
                }
                Err(errs) => {
                    for err in errs {
                        crate::diag::error(sink, crate::Code::InvalidJson, &self.file, &err);
                    }
                    return None;
                }
            }
        } else {
            if let Err(e) = Doc::parse(chunk) {
                let (line, col) = e.line_col(chunk);
                crate::diag::error(
                    sink,
                    crate::Code::InvalidJson,
                    &self.file,
                    &format!("{} at line {line}, column {col}", e.message),
                );
                return None;
            }
            chunk
        };
        let prev_len = self.buffer.len();
        let errors_before = sink.total_errors;
        if !self.buffer.is_empty() && !self.buffer.ends_with('\n') {
            self.buffer.push('\n');
        }
        self.buffer.push_str(effective_chunk.trim());
        self.buffer.push('\n');

        let Ok(doc) = Doc::parse(&self.buffer) else {
            self.buffer.truncate(prev_len);
            return None;
        };
        let msgs = model::messages(&doc);
        let mut surfaces = Surfaces::default();
        model::fold(&msgs, &mut surfaces, sink, &self.file);
        let opts = self.options();
        let screen = crate::lower_surfaces(&surfaces, &opts, sink);
        if sink.total_errors > errors_before {
            drop(surfaces);
            drop(msgs);
            drop(doc);
            self.buffer.truncate(prev_len);
            return None;
        }
        let new_calls = surfaces
            .renderer_calls
            .get(self.processed_renderer_calls..)
            .unwrap_or(&[])
            .iter()
            .map(|rc| eval_renderer_call(rc, &surfaces, &opts))
            .collect::<Vec<_>>();
        self.revision += 1;
        let compacted = (self.buffer.len() > COMPACT_AT_BYTES).then(|| canonical_stream(&surfaces));
        let total_calls = surfaces.renderer_calls.len();
        drop(surfaces);
        drop(msgs);
        drop(doc);
        if let Some(c) = compacted {
            self.buffer = c;
            self.processed_renderer_calls = 0;
        } else {
            self.processed_renderer_calls = total_calls;
        }

        let screen_bytes = screen.serialize().map(|b| b.to_vec()).unwrap_or_default();
        let tree_patches =
            diff::diff_screens(&self.screen_bytes, &screen_bytes).unwrap_or_default();
        let state = state_map(&screen);
        let state_delta = state_diff(&self.state, &state, &screen);
        self.screen_bytes.clone_from(&screen_bytes);
        self.state = state;
        let update = Update {
            screen,
            screen_bytes,
            tree_patches,
            state_delta,
            revision: self.revision,
            function_responses: new_calls,
        };
        self.last_incremental_bytes =
            update.incremental_response().serialize().map(|b| b.to_vec()).unwrap_or_default();
        Some(update)
    }
}

/// `initial_state` as `key -> serialized LiteralValue`.
fn state_map(screen: &UIScreen) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for (k, v) in screen.initial_state().iter() {
        let key = k.to_str().unwrap_or_default().to_string();
        let bytes = v.to_owned().serialize().map(|b| b.to_vec()).unwrap_or_default();
        out.insert(key, bytes);
    }
    out
}

fn state_diff(
    old: &BTreeMap<String, Vec<u8>>,
    new: &BTreeMap<String, Vec<u8>>,
    screen: &UIScreen,
) -> StateDelta {
    let mut delta = StateDelta::new();
    let mut ops = delta.operations_mut();
    for (k, bytes) in new {
        if old.get(k) != Some(bytes) {
            if let Some(v) = screen.initial_state().get(k.as_str()) {
                let mut op = ops.push_default();
                op.set_op(PatchOpType::PatchOpReplace);
                op.set_state_path(k);
                op.set_value(v.to_owned());
            }
        }
    }
    for k in old.keys() {
        if !new.contains_key(k) {
            let mut op = ops.push_default();
            op.set_op(PatchOpType::PatchOpRemove);
            op.set_state_path(k);
        }
    }
    delta
}

/// One `createSurface` per surface, carrying its components and data model:
/// the shortest stream that rebuilds the same surfaces.
fn canonical_stream(surfaces: &Surfaces<'_>) -> String {
    let mut out = String::with_capacity(16 * 1024);
    for s in &surfaces.surfaces {
        out.push_str("{\"version\":\"");
        out.push_str(s.version);
        out.push_str("\",\"createSurface\":{\"surfaceId\":");
        write_json_string(&mut out, s.id);
        if let Some(cat) = s.catalog_id {
            out.push_str(",\"catalogId\":");
            write_json_string(&mut out, cat);
        }
        if let Some(theme) = s.theme {
            out.push_str(",\"theme\":");
            theme.write_json(&mut out);
        }
        if s.send_data_model {
            out.push_str(",\"sendDataModel\":true");
        }
        let mut ids: Vec<&&str> = s.components.keys().collect();
        ids.sort();
        if !ids.is_empty() {
            out.push_str(",\"components\":[");
            for (i, id) in ids.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if let Some(c) = s.components.get(**id) {
                    c.write_json(&mut out);
                }
            }
            out.push(']');
        }
        if !s.data.is_empty() {
            out.push_str(",\"dataModel\":");
            write_unflattened(&mut out, &s.data.iter().collect::<Vec<_>>(), "");
        }
        out.push_str("}}\n");
        for p in s.data.patches() {
            out.push_str("{\"version\":\"");
            out.push_str(s.version);
            out.push_str("\",\"updateDataModel\":{\"surfaceId\":");
            write_json_string(&mut out, s.id);
            out.push_str(",\"path\":");
            let mut path = String::new();
            for seg in p.list_key.split('.').map(str::to_string).chain(p.segments.iter().cloned()) {
                path.push('/');
                path.push_str(&seg.replace('~', "~0").replace('/', "~1"));
            }
            write_json_string(&mut out, &path);
            if let Some(val) = p.value {
                out.push_str(",\"value\":");
                val.write_json(&mut out);
            } else if !s.is_v09() {
                out.push_str(",\"value\":null");
            }
            out.push_str("}}\n");
        }
    }
    out
}

/// Rebuilds nested JSON from sorted flattened leaves under `at`.
fn write_unflattened(out: &mut String, leaves: &[(&str, Value<'_>)], at: &str) {
    out.push('{');
    let mut i = 0;
    let mut first = true;
    while i < leaves.len() {
        let rest = if at.is_empty() { leaves[i].0 } else { &leaves[i].0[at.len() + 1..] };
        let head = rest.split('.').next().unwrap_or(rest);
        let child = if at.is_empty() { head.to_string() } else { format!("{at}.{head}") };
        let prefix = format!("{child}.");
        let mut j = i;
        while j < leaves.len() && (leaves[j].0 == child || leaves[j].0.starts_with(&prefix)) {
            j += 1;
        }
        if !first {
            out.push(',');
        }
        first = false;
        write_json_string(out, head);
        out.push(':');
        if j == i + 1 && leaves[i].0 == child {
            leaves[i].1.write_json(out);
        } else {
            write_unflattened(out, &leaves[i..j], &child);
        }
        i = j.max(i + 1);
    }
    out.push('}');
}

fn format_renderer_fn_ok(version: &str, call_id: &str, value_json: &str) -> String {
    let mut out = String::with_capacity(64 + call_id.len() + value_json.len());
    out.push_str("{\"version\":");
    write_json_string(&mut out, version);
    out.push_str(",\"rendererFunctionResponse\":{\"functionCallId\":");
    write_json_string(&mut out, call_id);
    out.push_str(",\"value\":");
    out.push_str(value_json);
    out.push_str("}}");
    out
}

fn format_renderer_fn_err(version: &str, call_id: &str, code: &str, message: &str) -> String {
    let mut out = String::with_capacity(96 + call_id.len() + code.len() + message.len());
    out.push_str("{\"version\":");
    write_json_string(&mut out, version);
    out.push_str(",\"rendererFunctionResponse\":{\"functionCallId\":");
    write_json_string(&mut out, call_id);
    out.push_str(",\"error\":{\"code\":");
    write_json_string(&mut out, code);
    out.push_str(",\"message\":");
    write_json_string(&mut out, message);
    out.push_str("}}}");
    out
}

fn eval_renderer_call(
    rc: &model::RendererFunctionCall<'_>,
    surfaces: &Surfaces<'_>,
    opts: &CompileOptions<'_>,
) -> String {
    let surface =
        rc.surface_id.and_then(|sid| surfaces.get(sid)).or_else(|| surfaces.surfaces.first());
    let cat_id = rc
        .call
        .get("catalogId")
        .and_then(|c| c.as_str())
        .or_else(|| surface.and_then(|s| s.catalog_id));
    let cat = match crate::catalog::resolve_surface_catalog(cat_id, opts) {
        Ok(c) => c,
        Err(reason) => {
            return format_renderer_fn_err(
                rc.version,
                rc.function_call_id,
                "UNKNOWN_CATALOG",
                &reason,
            );
        }
    };
    let fn_name =
        rc.call.get("@call").or_else(|| rc.call.get("call")).and_then(|v| v.as_str()).unwrap_or("");
    let Some(spec) = cat.function_spec(fn_name) else {
        return format_renderer_fn_err(
            rc.version,
            rc.function_call_id,
            "UNKNOWN_FUNCTION",
            &format!("Function '{fn_name}' is not declared in catalog '{}'", cat.catalog_id),
        );
    };
    if !spec.allowed_callers.allows_agent() {
        return format_renderer_fn_err(
            rc.version,
            rc.function_call_id,
            "UNALLOWED_CALLER",
            &format!(
                "Function '{fn_name}' has allowedCallers '{}' and cannot be invoked by the agent",
                spec.allowed_callers.as_str()
            ),
        );
    }
    if spec.requires_user_activation {
        return format_renderer_fn_err(
            rc.version,
            rc.function_call_id,
            "USER_ACTIVATION_REQUIRED",
            &format!(
                "Function '{fn_name}' requires user activation and cannot be invoked via callRendererFunction"
            ),
        );
    }
    let args = rc.call.get("args").filter(|a| a.is_object());
    for req in &spec.required_args {
        if args.and_then(|a| a.get(req)).is_none() {
            return format_renderer_fn_err(
                rc.version,
                rc.function_call_id,
                "INVALID_ARGUMENTS",
                &format!("Function '{fn_name}' is missing required argument '{req}'"),
            );
        }
    }
    if let Some(args_obj) = args {
        for (ak, av) in args_obj.members() {
            if !spec.allow_additional_args && !spec.args.contains_key(ak) {
                return format_renderer_fn_err(
                    rc.version,
                    rc.function_call_id,
                    "INVALID_ARGUMENTS",
                    &format!("Function '{fn_name}' does not allow additional argument '{ak}'"),
                );
            }
            if let Some(prop_ty) = spec.args.get(ak) {
                if let crate::expr::Dyn::Literal(lit) = crate::expr::classify(av) {
                    if let Err(expected) = prop_ty.validate_literal(lit) {
                        return format_renderer_fn_err(
                            rc.version,
                            rc.function_call_id,
                            "INVALID_ARGUMENTS",
                            &format!("Function '{fn_name}' argument '{ak}' expects {expected}"),
                        );
                    }
                }
            }
        }
    }
    let data = surface.map(|s| &s.data);
    let value_json = eval_function_value(fn_name, args, &spec, data, &cat);
    format_renderer_fn_ok(rc.version, rc.function_call_id, &value_json)
}

fn eval_dynamic_json(
    v: Value<'_>,
    data: Option<&crate::data::DataModel<'_>>,
    cat: &crate::catalog::CatalogSchema,
) -> String {
    match crate::expr::classify(v) {
        crate::expr::Dyn::Literal(lit) => lit.to_json(),
        crate::expr::Dyn::Path(path) => {
            let segs = crate::data::pointer_segments(path);
            let rel = crate::data::join_key(&segs);
            if let Some(d) = data {
                if let Some(leaf) = d.leaf(&rel) {
                    return leaf.to_json();
                }
                if d.is_object_prefix(&rel) {
                    let leaves: Vec<(&str, Value<'_>)> = d.leaves_under(&rel).collect();
                    let mut out = String::new();
                    write_unflattened(&mut out, &leaves, &rel);
                    return out;
                }
            }
            "null".to_string()
        }
        crate::expr::Dyn::Call(call) => {
            let fn_name = crate::expr::call_name(call).unwrap_or("");
            let args = call.get("args").filter(|a| a.is_object());
            if let Some(spec) = cat.function_spec(fn_name) {
                eval_function_value(fn_name, args, &spec, data, cat)
            } else {
                "null".to_string()
            }
        }
    }
}

fn eval_dynamic_str(
    v: Value<'_>,
    data: Option<&crate::data::DataModel<'_>>,
    cat: &crate::catalog::CatalogSchema,
) -> String {
    let raw = eval_dynamic_json(v, data, cat);
    if let Ok(doc) = Doc::parse(&raw) {
        if let Some(root) = doc.roots().next() {
            if let Some(s) = root.as_str() {
                return s.to_string();
            }
            if root.is_null() {
                return String::new();
            }
        }
    }
    raw
}

fn eval_dynamic_f64(
    v: Value<'_>,
    data: Option<&crate::data::DataModel<'_>>,
    cat: &crate::catalog::CatalogSchema,
) -> Option<f64> {
    let raw = eval_dynamic_json(v, data, cat);
    if let Ok(doc) = Doc::parse(&raw) {
        if let Some(root) = doc.roots().next() {
            if let Some(n) = root.as_f64() {
                return Some(n);
            }
            if let Some(s) = root.as_str() {
                return s.trim().parse::<f64>().ok();
            }
        }
    }
    None
}

fn eval_dynamic_bool(
    v: Value<'_>,
    data: Option<&crate::data::DataModel<'_>>,
    cat: &crate::catalog::CatalogSchema,
) -> bool {
    let raw = eval_dynamic_json(v, data, cat);
    if let Ok(doc) = Doc::parse(&raw) {
        if let Some(root) = doc.roots().next() {
            if let Some(b) = root.as_bool() {
                return b;
            }
            if let Some(s) = root.as_str() {
                return !s.is_empty() && s != "false";
            }
            if let Some(n) = root.as_f64() {
                return n != 0.0;
            }
            if root.is_object() {
                if let Some(valid) = root.get("valid").and_then(|v| v.as_bool()) {
                    return valid;
                }
            }
        }
    }
    false
}

fn json_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_json_string(&mut out, s);
    out
}

fn simple_regex_matches(text: &str, pattern: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    if pattern.contains('|') && !pattern.contains('[') {
        return pattern.split('|').any(|branch| simple_regex_matches(text, branch));
    }
    let anchored_start = pattern.starts_with('^');
    let anchored_end = pattern.ends_with('$') && !pattern.ends_with("\\$");
    let core = pattern
        .strip_prefix('^')
        .unwrap_or(pattern)
        .strip_suffix('$')
        .unwrap_or_else(|| pattern.strip_prefix('^').unwrap_or(pattern));
    let tokens = parse_regex_tokens(core);
    let chars: Vec<char> = text.chars().collect();
    if anchored_start {
        match_tokens(&chars, 0, &tokens, 0, anchored_end)
    } else {
        (0..=chars.len()).any(|start| match_tokens(&chars, start, &tokens, 0, anchored_end))
    }
}

#[derive(Clone, Debug)]
enum RxAtom {
    Any,
    Lit(char),
    Digit,
    Word,
    Space,
    Class { negated: bool, ranges: Vec<(char, char)> },
}

impl RxAtom {
    fn matches(&self, c: char) -> bool {
        match self {
            RxAtom::Any => c != '\n',
            RxAtom::Lit(x) => c == *x,
            RxAtom::Digit => c.is_ascii_digit(),
            RxAtom::Word => c.is_ascii_alphanumeric() || c == '_',
            RxAtom::Space => c.is_whitespace(),
            RxAtom::Class { negated, ranges } => {
                let hit = ranges.iter().any(|(lo, hi)| c >= *lo && c <= *hi);
                if *negated {
                    !hit
                } else {
                    hit
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum RxQuant {
    One,
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
}

fn parse_regex_tokens(pat: &str) -> Vec<(RxAtom, RxQuant)> {
    let chars: Vec<char> = pat.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let atom = match chars[i] {
            '.' => {
                i += 1;
                RxAtom::Any
            }
            '\\' if i + 1 < chars.len() => {
                let esc = chars[i + 1];
                i += 2;
                match esc {
                    'd' => RxAtom::Digit,
                    'w' => RxAtom::Word,
                    's' => RxAtom::Space,
                    other => RxAtom::Lit(other),
                }
            }
            '[' => {
                i += 1;
                let negated = if i < chars.len() && chars[i] == '^' {
                    i += 1;
                    true
                } else {
                    false
                };
                let mut ranges = Vec::new();
                while i < chars.len() && chars[i] != ']' {
                    let lo = chars[i];
                    if i + 2 < chars.len() && chars[i + 1] == '-' && chars[i + 2] != ']' {
                        ranges.push((lo, chars[i + 2]));
                        i += 3;
                    } else {
                        ranges.push((lo, lo));
                        i += 1;
                    }
                }
                if i < chars.len() && chars[i] == ']' {
                    i += 1;
                }
                RxAtom::Class { negated, ranges }
            }
            c => {
                i += 1;
                RxAtom::Lit(c)
            }
        };
        let quant = if i < chars.len() {
            match chars[i] {
                '?' => {
                    i += 1;
                    RxQuant::ZeroOrOne
                }
                '*' => {
                    i += 1;
                    RxQuant::ZeroOrMore
                }
                '+' => {
                    i += 1;
                    RxQuant::OneOrMore
                }
                _ => RxQuant::One,
            }
        } else {
            RxQuant::One
        };
        out.push((atom, quant));
    }
    out
}

fn match_tokens(
    chars: &[char],
    ci: usize,
    tokens: &[(RxAtom, RxQuant)],
    ti: usize,
    anchored_end: bool,
) -> bool {
    if ti == tokens.len() {
        return !anchored_end || ci == chars.len();
    }
    let (atom, quant) = &tokens[ti];
    match quant {
        RxQuant::One => {
            ci < chars.len()
                && atom.matches(chars[ci])
                && match_tokens(chars, ci + 1, tokens, ti + 1, anchored_end)
        }
        RxQuant::ZeroOrOne => {
            (ci < chars.len()
                && atom.matches(chars[ci])
                && match_tokens(chars, ci + 1, tokens, ti + 1, anchored_end))
                || match_tokens(chars, ci, tokens, ti + 1, anchored_end)
        }
        RxQuant::ZeroOrMore => {
            (ci < chars.len()
                && atom.matches(chars[ci])
                && match_tokens(chars, ci + 1, tokens, ti, anchored_end))
                || match_tokens(chars, ci, tokens, ti + 1, anchored_end)
        }
        RxQuant::OneOrMore => {
            ci < chars.len()
                && atom.matches(chars[ci])
                && (match_tokens(chars, ci + 1, tokens, ti, anchored_end)
                    || match_tokens(chars, ci + 1, tokens, ti + 1, anchored_end))
        }
    }
}

fn eval_function_value(
    fn_name: &str,
    args: Option<Value<'_>>,
    spec: &crate::catalog::FunctionSpec,
    data: Option<&crate::data::DataModel<'_>>,
    cat: &crate::catalog::CatalogSchema,
) -> String {
    match fn_name {
        "required" => {
            let Some(val) = args.and_then(|a| a.get("value")) else {
                return "false".to_string();
            };
            let raw = eval_dynamic_json(val, data, cat);
            let ok = raw != "null" && raw != "\"\"" && raw != "[]";
            if ok {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "not" => {
            let b =
                args.and_then(|a| a.get("value")).is_some_and(|v| eval_dynamic_bool(v, data, cat));
            if !b {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "and" => {
            let Some(arr) = args.and_then(|a| a.get("values")).filter(|v| v.is_array()) else {
                return "false".to_string();
            };
            let ok = arr.elements().all(|el| eval_dynamic_bool(el, data, cat));
            if ok {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "or" => {
            let Some(arr) = args.and_then(|a| a.get("values")).filter(|v| v.is_array()) else {
                return "false".to_string();
            };
            let ok = arr.elements().any(|el| eval_dynamic_bool(el, data, cat));
            if ok {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "email" => {
            let s = args
                .and_then(|a| a.get("value"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            let ok = s.split_once('@').is_some_and(|(local, domain)| {
                !local.is_empty()
                    && domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
            });
            if ok {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "regex" => {
            let s = args
                .and_then(|a| a.get("value"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            let pat = args
                .and_then(|a| a.get("pattern"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            if simple_regex_matches(&s, &pat) {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "length" => {
            let s = args
                .and_then(|a| a.get("value"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            let len = s.chars().count() as f64;
            let min_ok = args
                .and_then(|a| a.get("min"))
                .and_then(|m| eval_dynamic_f64(m, data, cat))
                .map_or(true, |min| len >= min);
            let max_ok = args
                .and_then(|a| a.get("max"))
                .and_then(|m| eval_dynamic_f64(m, data, cat))
                .map_or(true, |max| len <= max);
            if min_ok && max_ok {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "numeric" => {
            let Some(n) =
                args.and_then(|a| a.get("value")).and_then(|v| eval_dynamic_f64(v, data, cat))
            else {
                return "false".to_string();
            };
            let min_ok = args
                .and_then(|a| a.get("min"))
                .and_then(|m| eval_dynamic_f64(m, data, cat))
                .map_or(true, |min| n >= min);
            let max_ok = args
                .and_then(|a| a.get("max"))
                .and_then(|m| eval_dynamic_f64(m, data, cat))
                .map_or(true, |max| n <= max);
            if min_ok && max_ok {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        "capitalize" => {
            let s = args
                .and_then(|a| a.get("value"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            json_quoted(&s.to_uppercase())
        }
        "pluralize" => {
            let n = args
                .and_then(|a| a.get("value"))
                .and_then(|v| eval_dynamic_f64(v, data, cat))
                .unwrap_or(0.0);
            let branch = if n == 0.0 {
                args.and_then(|a| a.get("zero")).or_else(|| args.and_then(|a| a.get("other")))
            } else if n == 1.0 {
                args.and_then(|a| a.get("one")).or_else(|| args.and_then(|a| a.get("other")))
            } else if n == 2.0 {
                args.and_then(|a| a.get("two")).or_else(|| args.and_then(|a| a.get("other")))
            } else {
                args.and_then(|a| a.get("other"))
            };
            let s = branch.map(|v| eval_dynamic_str(v, data, cat)).unwrap_or_default();
            json_quoted(&s)
        }
        "formatNumber" => {
            let n = args
                .and_then(|a| a.get("value"))
                .and_then(|v| eval_dynamic_f64(v, data, cat))
                .unwrap_or(0.0);
            let decimals = args
                .and_then(|a| a.get("decimals"))
                .and_then(|d| eval_dynamic_f64(d, data, cat))
                .map(|d| d.max(0.0) as usize);
            let formatted = match decimals {
                Some(dec) => format!("{n:.dec$}"),
                None if n.fract() == 0.0 => format!("{}", n as i64),
                None => format!("{n}"),
            };
            json_quoted(&formatted)
        }
        "formatCurrency" => {
            let n = args
                .and_then(|a| a.get("value"))
                .and_then(|v| eval_dynamic_f64(v, data, cat))
                .unwrap_or(0.0);
            let cur = args
                .and_then(|a| a.get("currency"))
                .map(|c| eval_dynamic_str(c, data, cat))
                .unwrap_or_else(|| "USD".to_string());
            let dec = args
                .and_then(|a| a.get("decimals"))
                .and_then(|d| eval_dynamic_f64(d, data, cat))
                .map(|d| d.max(0.0) as usize)
                .unwrap_or(2);
            let sym = match cur.as_str() {
                "USD" => "$",
                "EUR" => "€",
                "GBP" => "£",
                "JPY" => "¥",
                other => other,
            };
            let formatted = if matches!(sym, "$" | "€" | "£" | "¥") {
                format!("{sym}{n:.dec$}")
            } else {
                format!("{sym} {n:.dec$}")
            };
            json_quoted(&formatted)
        }
        "formatDate" => {
            let s = args
                .and_then(|a| a.get("value"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            json_quoted(&s)
        }
        "formatString" => {
            let tpl = args
                .and_then(|a| a.get("value"))
                .map(|v| eval_dynamic_str(v, data, cat))
                .unwrap_or_default();
            let mut out = String::with_capacity(tpl.len());
            let mut rest = tpl.as_str();
            while let Some(start) = rest.find("${") {
                out.push_str(&rest[..start]);
                let after = &rest[start + 2..];
                if let Some(end) = after.find('}') {
                    let expr = after[..end].trim();
                    if expr.starts_with('/') {
                        let segs = crate::data::pointer_segments(expr);
                        let rel = crate::data::join_key(&segs);
                        if let Some(leaf) = data.and_then(|d| d.leaf(&rel)) {
                            if let Some(s) = leaf.as_str() {
                                out.push_str(s);
                            } else if !leaf.is_null() {
                                out.push_str(&leaf.to_json());
                            }
                        }
                    } else {
                        out.push_str(expr);
                    }
                    rest = &after[end + 1..];
                } else {
                    out.push_str(&rest[start..]);
                    rest = "";
                }
            }
            out.push_str(rest);
            json_quoted(&out)
        }
        _ => match spec.return_type.as_str() {
            "boolean" => "true".to_string(),
            "number" | "integer" => "0".to_string(),
            "string" => json_quoted(""),
            "array" => "[]".to_string(),
            "void" => "null".to_string(),
            _ => {
                if let Some(a) = args {
                    let mut out = String::from("{");
                    for (i, (k, v)) in a.members().enumerate() {
                        if i > 0 {
                            out.push(',');
                        }
                        write_json_string(&mut out, k);
                        out.push(':');
                        out.push_str(&eval_dynamic_json(v, data, cat));
                    }
                    out.push('}');
                    out
                } else {
                    "{}".to_string()
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATE: &str = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","catalogId":"https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json"}}"#;

    #[test]
    fn streaming_components_then_data_yields_patches_and_deltas() {
        let mut session = Session::new("/live");
        let mut sink = DiagnosticSink::new();
        let first = session.push(CREATE, &mut sink).unwrap();
        assert_eq!(first.revision, 1);
        let comps = r#"{"version":"v1.0","updateComponents":{"surfaceId":"s","components":[{"id":"root","component":"Column","children":["t"]},{"id":"t","component":"Text","text":{"@path":"/title"}}]}}"#;
        let second = session.push(comps, &mut sink).unwrap();
        assert!(second.tree_patches.patches().len() >= 1);
        let data = r#"{"version":"v1.0","updateDataModel":{"surfaceId":"s","path":"/title","value":"Hello"}}"#;
        let third = session.push(data, &mut sink).unwrap();
        // Data only: no structural change, one replaced key.
        assert_eq!(third.tree_patches.patches().len(), 0);
        let ops = third.state_delta.operations();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops.get(0).unwrap().state_path().to_str().unwrap(), "sandbox.a2ui.s.title");
        let remove = r#"{"version":"v1.0","updateDataModel":{"surfaceId":"s","path":"/title","value":null}}"#;
        let fourth = session.push(remove, &mut sink).unwrap();
        assert_eq!(
            fourth.state_delta.operations().get(0).unwrap().op(),
            PatchOpType::PatchOpRemove
        );
    }

    #[test]
    fn invalid_chunks_are_rejected_without_side_effects() {
        let mut session = Session::new("/live");
        let mut sink = DiagnosticSink::new();
        session.push(CREATE, &mut sink).unwrap();
        let before = session.source().to_string();
        assert!(session.push("{not json", &mut sink).is_none());
        assert_eq!(session.source(), before);
        assert_eq!(session.revision(), 1);
        assert!(session
            .push(r#"{"version":"v0.8","createSurface":{"surfaceId":"bad"}}"#, &mut sink)
            .is_none());
        assert_eq!(session.source(), before);
        assert_eq!(session.revision(), 1);
    }

    #[test]
    fn canonical_stream_round_trips() {
        let src = format!(
            "{CREATE}\n{}\n{}",
            r#"{"version":"v1.0","updateComponents":{"surfaceId":"s","components":[{"id":"root","component":"Text","text":{"@path":"/a/b"}}]}}"#,
            r#"{"version":"v1.0","updateDataModel":{"surfaceId":"s","value":{"a":{"b":"x","c":[1,2]},"d":true}}}"#
        );
        let doc = Doc::parse(&src).unwrap();
        let mut surfaces = Surfaces::default();
        let mut sink = DiagnosticSink::new();
        model::fold(&model::messages(&doc), &mut surfaces, &mut sink, "t");
        let canon = canonical_stream(&surfaces);
        assert!(canon.contains(r#""dataModel":{"a":{"b":"x","c":[1,2]},"d":true}"#), "{canon}");
        let doc2 = Doc::parse(&canon).unwrap();
        let mut again = Surfaces::default();
        model::fold(&model::messages(&doc2), &mut again, &mut sink, "t");
        assert_eq!(again.surfaces[0].data.len(), surfaces.surfaces[0].data.len());
        assert_eq!(sink.total_errors, 0);
    }
}
