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

//! A2UI v1.0 dynamic values -> CEL ASTs, written in place.
//!
//! A `DynamicValue` is a literal, a `{"@path": ...}` data binding, or a
//! `{"@call": ...}` function call. Each is lowered directly into an
//! `ExprMut` that lives in the screen's arena (a `StateBinding.ast`, a
//! `ValidationRule.cel_condition`, a server action's `params_expr`, ...):
//! there is no intermediate expression tree and no `Expr` is built and then
//! copied in.
//!
//! The v1.0 basic catalog's functions all have native equivalents in
//! Aether's evaluator (core `ast_evaluator_calls.rs`, mirrored by the web
//! transcoder), so every one of them lowers to plain CEL.

use aether_common::DiagnosticSink;
use expr_rust_proto::ExprMut;

use crate::data::{is_index_segment, pointer_segments, DataModel};
use crate::diag::{self, Code};
use crate::json::Value;

/// The pattern `email` checks against (the WHATWG `type=email` grammar,
/// simplified to what every regex engine on every client agrees on).
const EMAIL_PATTERN: &str = r"^[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+@[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)+$";

/// One collection scope (a `ChildList` template being lowered).
#[derive(Clone, Debug)]
pub struct ItemScope {
    /// The repeater's item variable (`item`, `item_1`, ...).
    pub item_var: String,
    /// The repeater's index variable (`index`, `index_1`, ...).
    pub index_var: String,
}

/// What a dynamic value is resolved against.
pub struct Scope<'a, 'd> {
    /// The state-key prefix the surface's data model lives under.
    pub prefix: &'a str,
    /// Enclosing collection scopes, innermost last.
    pub items: &'a [ItemScope],
    pub data: &'a DataModel<'d>,
    pub file: &'a str,
    pub component_id: &'a str,
}

/// The three shapes of a `DynamicValue`.
#[derive(Clone, Copy, Debug)]
pub enum Dyn<'d> {
    Literal(Value<'d>),
    Path(&'d str),
    Call(Value<'d>),
}

/// Classifies `v` per the A2UI v1.0 (`@path` / `@call`) and v0.9 (`{"path": ...}`
/// / `{"call": ..., "args": ..., "returnType": ...}`) dynamic value rules;
/// anything else is a literal.
pub fn classify(v: Value<'_>) -> Dyn<'_> {
    if v.is_object() {
        if let Some(path) = v.get("@path").and_then(|p| p.as_str()) {
            return Dyn::Path(path);
        }
        if v.len() == 1 {
            if let Some(path) = v.get("path").and_then(|p| p.as_str()).filter(|p| !p.is_empty()) {
                return Dyn::Path(path);
            }
        }
        if v.get("@call").is_some() || is_v09_function_call(v) {
            return Dyn::Call(v);
        }
    }
    Dyn::Literal(v)
}

/// Whether `v` is an A2UI v0.9 `FunctionCall` object (`{"call": "<name>",
/// "args": {...}, "returnType": "..."}`).
pub(crate) fn is_v09_function_call(v: Value<'_>) -> bool {
    v.is_object()
        && v.get("call").and_then(|c| c.as_str()).is_some_and(|c| !c.is_empty())
        && v.get("args").map_or(true, |a| a.is_object())
        && v.get("returnType").map_or(true, |r| r.is_string())
        && v.members().all(|(k, _)| matches!(k, "call" | "args" | "returnType" | "catalogId"))
}

/// The function name of a v1.0 (`@call`) or v0.9 (`call`) `FunctionCall` object.
pub(crate) fn call_name(v: Value<'_>) -> Option<&str> {
    v.get("@call").and_then(|c| c.as_str()).or_else(|| {
        is_v09_function_call(v).then(|| v.get("call").and_then(|c| c.as_str())).flatten()
    })
}

/// Unescapes a v1.0 literal object key: `@@x` is the literal key `@x`.
fn literal_key(k: &str) -> &str {
    if k.starts_with("@@") {
        &k[1..]
    } else {
        k
    }
}

// ---------------------------------------------------------------------------
// Small in-place builders.
// ---------------------------------------------------------------------------

pub(crate) fn ident(out: &mut ExprMut<'_>, name: &str) {
    out.ident_expr_mut().set_name(name);
}

pub(crate) fn cstr(out: &mut ExprMut<'_>, s: &str) {
    out.const_expr_mut().set_string_value(s);
}

pub(crate) fn cnum(out: &mut ExprMut<'_>, n: f64) {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        out.const_expr_mut().set_int64_value(n as i64);
    } else {
        out.const_expr_mut().set_double_value(n);
    }
}

pub(crate) fn cbool(out: &mut ExprMut<'_>, b: bool) {
    out.const_expr_mut().set_bool_value(b);
}

pub(crate) fn cnull(out: &mut ExprMut<'_>) {
    out.const_expr_mut().set_null_value(Default::default());
}

/// Writes a call `function(arg0, arg1, ...)`; `fill(i, arg)` writes argument `i`.
pub(crate) fn call(
    out: &mut ExprMut<'_>,
    function: &str,
    arity: usize,
    mut fill: impl FnMut(usize, &mut ExprMut<'_>),
) {
    let mut c = out.call_expr_mut();
    c.set_function(function);
    let mut args = c.args_mut();
    for i in 0..arity {
        let mut a = args.push_default();
        fill(i, &mut a);
    }
}

/// `prefix.k1.k2` for a data-model key relative to the surface.
pub fn state_key(prefix: &str, rel: &str) -> String {
    if rel.is_empty() {
        return prefix.to_string();
    }
    let mut s = String::with_capacity(prefix.len() + 1 + rel.len());
    s.push_str(prefix);
    s.push('.');
    s.push_str(rel);
    s
}

// ---------------------------------------------------------------------------
// Paths.
// ---------------------------------------------------------------------------

/// Where a data binding resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathTarget {
    /// A flat state key, writable by an input (`input_state_key`).
    State(String),
    /// A field of a repeater row (or an index into a list): readable only.
    Computed,
}

/// Resolves `path` to a writable state key when it addresses one.
pub fn path_target(scope: &Scope<'_, '_>, path: &str) -> PathTarget {
    let relative = !path.starts_with('/') && !scope.items.is_empty();
    if relative {
        return PathTarget::Computed;
    }
    let segs = pointer_segments(path);
    if segs.iter().any(|s| is_index_segment(s)) {
        return PathTarget::Computed;
    }
    let rel = crate::data::join_key(&segs);
    PathTarget::State(state_key(scope.prefix, &rel))
}

/// Writes the CEL reading `path`.
pub fn write_path(scope: &Scope<'_, '_>, path: &str, out: &mut ExprMut<'_>) {
    let segs = pointer_segments(path);
    let relative = !path.starts_with('/') && !scope.items.is_empty();
    if relative {
        let item = &scope.items[scope.items.len() - 1].item_var;
        write_chain(out, item, &segs, true);
        return;
    }
    // Absolute: leading plain segments form the flat state key.
    let split = segs.iter().position(|s| is_index_segment(s)).unwrap_or(segs.len());
    let rel = crate::data::join_key(&segs[..split]);
    if split == segs.len() && scope.data.is_object_prefix(&rel) && scope.data.leaf(&rel).is_none() {
        // An object: its leaves live under separate keys, so read it as a
        // struct literal over them.
        write_object_literal(scope, &rel, out);
        return;
    }
    let key = state_key(scope.prefix, &rel);
    if split == segs.len() {
        ident(out, &key);
    } else {
        write_index_chain(out, &key, &segs[split..]);
    }
}

/// `base.a.b` while segments are plain identifiers-in-data, then `_[_]`.
fn write_chain(
    out: &mut ExprMut<'_>,
    base: &str,
    segs: &[std::borrow::Cow<'_, str>],
    data_fields: bool,
) {
    let plain = segs
        .iter()
        .position(|s| is_index_segment(s) || (data_fields && s.contains('.')) || s.is_empty())
        .unwrap_or(segs.len());
    let mut name =
        String::with_capacity(base.len() + segs.iter().map(|s| s.len() + 1).sum::<usize>());
    name.push_str(base);
    for s in &segs[..plain] {
        name.push('.');
        name.push_str(s);
    }
    if plain == segs.len() {
        ident(out, &name);
    } else {
        write_index_chain(out, &name, &segs[plain..]);
    }
}

/// `_[_](..._[_](ident(base), s0)..., sN)`.
fn write_index_chain(out: &mut ExprMut<'_>, base: &str, segs: &[std::borrow::Cow<'_, str>]) {
    match segs.split_last() {
        None => ident(out, base),
        Some((last, init)) => call(out, "_[_]", 2, |i, a| {
            if i == 0 {
                write_index_chain(a, base, init);
            } else if is_index_segment(last) {
                cnum(a, last.parse::<f64>().unwrap_or(0.0));
            } else {
                cstr(a, last);
            }
        }),
    }
}

/// A struct literal whose fields read the leaves under `rel`.
fn write_object_literal(scope: &Scope<'_, '_>, rel: &str, out: &mut ExprMut<'_>) {
    let leaves: Vec<(&str, String)> = scope
        .data
        .leaves_under(rel)
        .map(|(k, _)| {
            (
                k,
                state_key(
                    scope.prefix,
                    &if rel.is_empty() { k.to_string() } else { format!("{rel}.{k}") },
                ),
            )
        })
        .collect();
    write_nested_struct(out, &leaves, "");
}

fn write_nested_struct(out: &mut ExprMut<'_>, leaves: &[(&str, String)], at: &str) {
    // Group leaves by their next key segment under `at`.
    let mut st = out.struct_expr_mut();
    let mut entries = st.entries_mut();
    let mut i = 0;
    while i < leaves.len() {
        let rest = if at.is_empty() { leaves[i].0 } else { &leaves[i].0[at.len() + 1..] };
        let head = rest.split('.').next().unwrap_or(rest);
        let child_at = if at.is_empty() { head.to_string() } else { format!("{at}.{head}") };
        let mut j = i;
        while j < leaves.len()
            && (leaves[j].0 == child_at || leaves[j].0.starts_with(&format!("{child_at}.")))
        {
            j += 1;
        }
        let mut entry = entries.push_default();
        entry.set_field_key(head);
        let mut v = entry.value_mut();
        if j == i + 1 && leaves[i].0 == child_at {
            ident(&mut v, &leaves[i].1);
        } else {
            write_nested_struct(&mut v, &leaves[i..j], &child_at);
        }
        i = j.max(i + 1);
    }
}

// ---------------------------------------------------------------------------
// Values.
// ---------------------------------------------------------------------------

/// Writes any `DynamicValue`.
pub fn write_value(
    scope: &Scope<'_, '_>,
    v: Value<'_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match classify(v) {
        Dyn::Literal(lit) => write_literal_expr(lit, out),
        Dyn::Path(p) => write_path(scope, p, out),
        Dyn::Call(c) => write_call(scope, c, out, sink),
    }
}

/// Writes a `DynamicBoolean` or `CheckRule.condition`, coercing structured
/// `ValidationResult` objects (`{"valid": bool, "message": ...}`) in literals
/// or in the data model to their `.valid` boolean leaf.
pub fn write_boolean(
    scope: &Scope<'_, '_>,
    v: Value<'_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match classify(v) {
        Dyn::Literal(lit) => {
            if let Some(b) = lit.as_bool().or_else(|| lit.get("valid").and_then(|v| v.as_bool())) {
                cbool(out, b);
            } else {
                write_literal_expr(lit, out);
            }
        }
        Dyn::Path(p) => {
            let relative = !p.starts_with('/') && !scope.items.is_empty();
            if !relative {
                let segs = pointer_segments(p);
                if !segs.iter().any(|s| is_index_segment(s)) {
                    let rel = crate::data::join_key(&segs);
                    if scope.data.leaf(&rel).is_none() {
                        let valid_rel = if rel.is_empty() {
                            "valid".to_string()
                        } else {
                            format!("{rel}.valid")
                        };
                        if scope.data.leaf(&valid_rel).is_some() {
                            ident(out, &state_key(scope.prefix, &valid_rel));
                            return;
                        }
                    }
                }
            }
            write_path(scope, p, out);
        }
        Dyn::Call(c) => write_call(scope, c, out, sink),
    }
}

/// Returns the `.message` string from a structured `ValidationResult` object
/// (`{"valid": bool, "message": "..."}`) when `v` is a literal object or a
/// data-model path pointing to one.
pub fn validation_result_message<'a, 'd>(scope: &Scope<'a, 'd>, v: Value<'d>) -> Option<&'d str> {
    match classify(v) {
        Dyn::Literal(lit) => lit.get("message").and_then(|m| m.as_str()).filter(|s| !s.is_empty()),
        Dyn::Path(p) => {
            let relative = !p.starts_with('/') && !scope.items.is_empty();
            if relative {
                return None;
            }
            let segs = pointer_segments(p);
            if segs.iter().any(|s| is_index_segment(s)) {
                return None;
            }
            let rel = crate::data::join_key(&segs);
            let msg_rel =
                if rel.is_empty() { "message".to_string() } else { format!("{rel}.message") };
            scope.data.leaf(&msg_rel).and_then(|m| m.as_str()).filter(|s| !s.is_empty())
        }
        Dyn::Call(c) => match call_name(c) {
            Some("not") => c
                .get("args")
                .and_then(|a| a.get("value"))
                .and_then(|inner| validation_result_message(scope, inner)),
            Some("and" | "or") => {
                c.get("args").and_then(|a| a.get("values")).filter(|v| v.is_array()).and_then(
                    |arr| arr.elements().find_map(|el| validation_result_message(scope, el)),
                )
            }
            _ => None,
        },
    }
}

/// A JSON literal as a CEL constant, list or map.
pub fn write_literal_expr(v: Value<'_>, out: &mut ExprMut<'_>) {
    if let Some(s) = v.as_str() {
        cstr(out, s);
    } else if let Some(b) = v.as_bool() {
        cbool(out, b);
    } else if v.is_number() {
        match v.as_i64() {
            Some(i) => out.const_expr_mut().set_int64_value(i),
            None => out.const_expr_mut().set_double_value(v.as_f64().unwrap_or(0.0)),
        }
    } else if v.is_array() {
        let mut list = out.list_expr_mut();
        let mut els = list.elements_mut();
        for el in v.elements() {
            let mut e = els.push_default();
            write_literal_expr(el, &mut e);
        }
    } else if v.is_object() {
        let mut st = out.struct_expr_mut();
        let mut entries = st.entries_mut();
        for (k, val) in v.members() {
            let mut entry = entries.push_default();
            entry.set_field_key(literal_key(k));
            write_literal_expr(val, &mut entry.value_mut());
        }
    } else {
        cnull(out);
    }
}

/// `String(v)` -- every string-typed argument goes through it, matching the
/// renderer-side coercion A2UI specifies for `DynamicString`.
fn write_string_of(
    scope: &Scope<'_, '_>,
    arg: Arg<'_, '_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    if let Some(s) = arg.literal_str() {
        cstr(out, &s);
        return;
    }
    call(out, "String", 1, |_, a| write_arg(scope, arg, a, sink));
}

fn write_number_of(
    scope: &Scope<'_, '_>,
    arg: Arg<'_, '_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    if let Some(n) = arg.literal_f64() {
        cnum(out, n);
        return;
    }
    call(out, "Number", 1, |_, a| write_arg(scope, arg, a, sink));
}

// ---------------------------------------------------------------------------
// Function calls.
// ---------------------------------------------------------------------------

/// A function argument: from a JSON `args` object, or from a `formatString`
/// template.
#[derive(Clone, Copy)]
pub(crate) enum Arg<'a, 'd> {
    Json(Value<'d>),
    Tpl(&'a Tpl),
}

impl Arg<'_, '_> {
    fn literal_str(&self) -> Option<String> {
        match self {
            Arg::Json(v) => match classify(*v) {
                Dyn::Literal(l) => l.as_str().map(str::to_string),
                _ => None,
            },
            Arg::Tpl(Tpl::Str(s)) => Some(s.clone()),
            Arg::Tpl(_) => None,
        }
    }

    fn literal_f64(&self) -> Option<f64> {
        match self {
            Arg::Json(v) => match classify(*v) {
                Dyn::Literal(l) => l.as_f64(),
                _ => None,
            },
            Arg::Tpl(Tpl::Num(n)) => Some(*n),
            Arg::Tpl(_) => None,
        }
    }

    fn literal_bool(&self) -> Option<bool> {
        match self {
            Arg::Json(v) => match classify(*v) {
                Dyn::Literal(l) => l.as_bool(),
                _ => None,
            },
            Arg::Tpl(Tpl::Bool(b)) => Some(*b),
            Arg::Tpl(_) => None,
        }
    }
}

fn write_arg(
    scope: &Scope<'_, '_>,
    arg: Arg<'_, '_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match arg {
        Arg::Json(v) => write_value(scope, v, out, sink),
        Arg::Tpl(t) => write_tpl(scope, t, out, sink),
    }
}

/// Named arguments of one call.
struct Args<'a, 'd> {
    json: Option<Value<'d>>,
    tpl: &'a [(String, Tpl)],
}

impl<'a, 'd> Args<'a, 'd> {
    fn get(&self, name: &str) -> Option<Arg<'a, 'd>> {
        if let Some(j) = self.json {
            return j.get(name).map(Arg::Json);
        }
        self.tpl.iter().find(|(k, _)| k == name).map(|(_, t)| Arg::Tpl(t))
    }
}

/// Writes a `{"@call": ...}` (or v0.9 `{"call": ...}`) function call.
pub fn write_call(
    scope: &Scope<'_, '_>,
    v: Value<'_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    let name = call_name(v).unwrap_or("");
    let args = Args { json: v.get("args").filter(|a| a.is_object()), tpl: &[] };
    write_function(scope, name, &args, out, sink);
}

fn missing(
    scope: &Scope<'_, '_>,
    sink: &mut DiagnosticSink,
    f: &str,
    arg: &str,
    out: &mut ExprMut<'_>,
) {
    diag::component_warning(
        sink,
        Code::UnsupportedExpression,
        scope.file,
        scope.component_id,
        &format!("{f}() requires the '{arg}' argument"),
    );
    cstr(out, "");
}

fn write_function(
    scope: &Scope<'_, '_>,
    name: &str,
    args: &Args<'_, '_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match name {
        "@index" | "index" => {
            let Some(inner) = scope.items.last() else {
                diag::component_warning(
                    sink,
                    Code::UnsupportedExpression,
                    scope.file,
                    scope.component_id,
                    "@index is only defined inside a ChildList template",
                );
                cnum(out, 0.0);
                return;
            };
            let offset = args.get("offset");
            match offset {
                Some(o) if o.literal_f64() == Some(0.0) => ident(out, &inner.index_var),
                Some(o) => call(out, "_+_", 2, |i, a| {
                    if i == 0 {
                        ident(a, &inner.index_var)
                    } else {
                        write_number_of(scope, o, a, sink)
                    }
                }),
                None => ident(out, &inner.index_var),
            }
        }
        "and" | "or" => {
            let op = if name == "and" { "_&&_" } else { "_||_" };
            let values: Vec<Value<'_>> = match args.get("values") {
                Some(Arg::Json(list)) if list.is_array() => list.elements().collect(),
                _ => {
                    missing(scope, sink, name, "values", out);
                    return;
                }
            };
            write_fold(scope, op, &values, out, sink);
        }
        "not" => match args.get("value") {
            Some(Arg::Json(v)) => call(out, "!_", 1, |_, e| write_boolean(scope, v, e, sink)),
            Some(a) => call(out, "!_", 1, |_, e| write_arg(scope, a, e, sink)),
            None => missing(scope, sink, name, "value", out),
        },
        "required" => match args.get("value") {
            // `v != null && String(v) != ""`: empty text and empty lists fail;
            // `0` and `false` are values.
            Some(a) => call(out, "_&&_", 2, |i, e| {
                if i == 0 {
                    call(e, "_!=_", 2, |j, x| {
                        if j == 0 {
                            write_arg(scope, a, x, sink)
                        } else {
                            cnull(x)
                        }
                    });
                } else {
                    call(e, "_!=_", 2, |j, x| {
                        if j == 0 {
                            write_string_of(scope, a, x, sink)
                        } else {
                            cstr(x, "")
                        }
                    });
                }
            }),
            None => missing(scope, sink, name, "value", out),
        },
        "regex" | "email" => {
            let Some(value) = args.get("value") else {
                missing(scope, sink, name, "value", out);
                return;
            };
            let pattern = if name == "email" {
                Some(EMAIL_PATTERN.to_string())
            } else {
                args.get("pattern").and_then(|p| p.literal_str())
            };
            let Some(pattern) = pattern else {
                missing(scope, sink, name, "pattern", out);
                return;
            };
            call(out, "matches", 2, |i, e| {
                if i == 0 {
                    write_string_of(scope, value, e, sink)
                } else {
                    cstr(e, &pattern)
                }
            });
        }
        "length" | "numeric" => {
            let Some(value) = args.get("value") else {
                missing(scope, sink, name, "value", out);
                return;
            };
            let min = args.get("min").and_then(|m| m.literal_f64());
            let max = args.get("max").and_then(|m| m.literal_f64());
            let is_length = name == "length";
            let measure = |e: &mut ExprMut<'_>, sink: &mut DiagnosticSink| {
                if is_length {
                    call(e, "size", 1, |_, x| write_string_of(scope, value, x, sink));
                } else {
                    write_number_of(scope, value, e, sink);
                }
            };
            let mut bounds: Vec<(&str, f64)> = Vec::with_capacity(2);
            if let Some(m) = min {
                bounds.push(("_>=_", m));
            }
            if let Some(m) = max {
                bounds.push(("_<=_", m));
            }
            // `numeric` also requires the text to be non-empty: Number("") is 0.
            let nonempty = !is_length;
            let terms = bounds.len() + usize::from(nonempty);
            if terms == 0 {
                cbool(out, true);
                return;
            }
            write_conj(out, terms, &mut |k, e| {
                if nonempty && k == 0 {
                    call(e, "_!=_", 2, |j, x| {
                        if j == 0 {
                            write_string_of(scope, value, x, sink)
                        } else {
                            cstr(x, "")
                        }
                    });
                } else {
                    let (op, bound) = bounds[k - usize::from(nonempty)];
                    call(e, op, 2, |j, x| if j == 0 { measure(x, sink) } else { cnum(x, bound) });
                }
            });
        }
        "formatString" => match args.get("value") {
            Some(a) => match a.literal_str() {
                Some(template) => {
                    let parsed = parse_template(&template);
                    write_tpl(scope, &parsed, out, sink);
                }
                None => write_string_of(scope, a, out, sink),
            },
            None => missing(scope, sink, name, "value", out),
        },
        "formatNumber" | "formatCurrency" => {
            let Some(value) = args.get("value") else {
                missing(scope, sink, name, "value", out);
                return;
            };
            let currency = args.get("currency");
            if name == "formatCurrency" && currency.is_none() {
                missing(scope, sink, name, "currency", out);
                return;
            }
            let decimals = args.get("decimals");
            let grouping = args.get("grouping");
            call(out, "formatNumber", 2, |i, e| {
                if i == 0 {
                    write_number_of(scope, value, e, sink);
                    return;
                }
                let mut st = e.struct_expr_mut();
                let mut entries = st.entries_mut();
                if let Some(c) = currency {
                    let mut s = entries.push_default();
                    s.set_field_key("style");
                    cstr(&mut s.value_mut(), "currency");
                    let mut cur = entries.push_default();
                    cur.set_field_key("currency");
                    write_string_of(scope, c, &mut cur.value_mut(), sink);
                }
                if let Some(d) = decimals {
                    for key in ["minimumFractionDigits", "maximumFractionDigits"] {
                        let mut en = entries.push_default();
                        en.set_field_key(key);
                        write_number_of(scope, d, &mut en.value_mut(), sink);
                    }
                }
                if let Some(g) = grouping {
                    let mut en = entries.push_default();
                    en.set_field_key("useGrouping");
                    match g.literal_bool() {
                        Some(b) => cbool(&mut en.value_mut(), b),
                        None => write_arg(scope, g, &mut en.value_mut(), sink),
                    }
                }
            });
        }
        "formatDate" => {
            let Some(value) = args.get("value") else {
                missing(scope, sink, name, "value", out);
                return;
            };
            let pattern = args.get("format").and_then(|f| f.literal_str());
            if pattern.is_none() {
                diag::component_warning(
                    sink,
                    Code::UnsupportedExpression,
                    scope.file,
                    scope.component_id,
                    "formatDate() with a dynamic 'format' uses the locale's default date format",
                );
            }
            let components = pattern.as_deref().map(tr35_components).unwrap_or_default();
            call(out, "formatDateTime", 2, |i, e| {
                if i == 0 {
                    write_arg(scope, value, e, sink);
                    return;
                }
                let mut st = e.struct_expr_mut();
                let mut entries = st.entries_mut();
                for (k, v) in &components {
                    let mut en = entries.push_default();
                    en.set_field_key(*k);
                    match v {
                        DateOpt::Str(s) => cstr(&mut en.value_mut(), s),
                        DateOpt::Bool(b) => cbool(&mut en.value_mut(), *b),
                    }
                }
            });
        }
        "pluralize" => {
            let (Some(value), Some(other)) = (args.get("value"), args.get("other")) else {
                missing(scope, sink, name, "value' and 'other", out);
                return;
            };
            // CLDR categories reduced to the exact-number cases every locale
            // shares (`zero` = 0, `one` = 1, `two` = 2); `few` / `many` fall
            // back to `other`.
            let cases: Vec<(f64, Arg<'_, '_>)> = [("zero", 0.0), ("one", 1.0), ("two", 2.0)]
                .iter()
                .filter_map(|(k, n)| args.get(k).map(|a| (*n, a)))
                .collect();
            write_plural(scope, value, &cases, other, out, sink);
        }
        "capitalize" => match args.get("value") {
            Some(a) => call(out, "toUpperCase", 1, |_, e| write_string_of(scope, a, e, sink)),
            None => missing(scope, sink, name, "value", out),
        },
        "openUrl" => {
            diag::component_warning(
                sink,
                Code::UnsupportedExpression,
                scope.file,
                scope.component_id,
                "openUrl() has no value; it is only valid as an action",
            );
            cstr(out, "");
        }
        other => {
            diag::component_warning(
                sink,
                Code::UnsupportedExpression,
                scope.file,
                scope.component_id,
                &format!("unknown function '{other}' (not in the v1.0 basic catalog)"),
            );
            cstr(out, "");
        }
    }
}

/// The conjunction of `values` (`true` when empty).
pub(crate) fn write_all(
    scope: &Scope<'_, '_>,
    values: &[Value<'_>],
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    write_fold(scope, "_&&_", values, out, sink);
}

/// Left-nested `op(op(a, b), c)` over `values`.
fn write_fold(
    scope: &Scope<'_, '_>,
    op: &str,
    values: &[Value<'_>],
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match values.len() {
        0 => cbool(out, op == "_&&_"),
        1 => write_boolean(scope, values[0], out, sink),
        n => call(out, op, 2, |i, e| {
            if i == 0 {
                write_fold(scope, op, &values[..n - 1], e, sink)
            } else {
                write_boolean(scope, values[n - 1], e, sink)
            }
        }),
    }
}

/// `t0 && t1 && ... && t(n-1)`, `term(k, out)` writing term `k`.
fn write_conj(out: &mut ExprMut<'_>, n: usize, term: &mut dyn FnMut(usize, &mut ExprMut<'_>)) {
    if n == 1 {
        term(0, out);
        return;
    }
    let mut c = out.call_expr_mut();
    c.set_function("_&&_");
    let mut args = c.args_mut();
    {
        let mut lhs = args.push_default();
        write_conj_prefix(&mut lhs, n - 1, term);
    }
    let mut rhs = args.push_default();
    term(n - 1, &mut rhs);
}

fn write_conj_prefix(
    out: &mut ExprMut<'_>,
    n: usize,
    term: &mut dyn FnMut(usize, &mut ExprMut<'_>),
) {
    write_conj(out, n, term);
}

fn write_plural(
    scope: &Scope<'_, '_>,
    value: Arg<'_, '_>,
    cases: &[(f64, Arg<'_, '_>)],
    other: Arg<'_, '_>,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match cases.split_first() {
        None => write_string_of(scope, other, out, sink),
        Some(((n, text), rest)) => call(out, "_?_:_", 3, |i, e| match i {
            0 => call(e, "_==_", 2, |j, x| {
                if j == 0 {
                    write_number_of(scope, value, x, sink)
                } else {
                    cnum(x, *n)
                }
            }),
            1 => write_string_of(scope, *text, e, sink),
            _ => write_plural(scope, value, rest, other, e, sink),
        }),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum DateOpt {
    Str(&'static str),
    Bool(bool),
}

/// Maps a Unicode TR35 date pattern onto `Intl.DateTimeFormat` component
/// options, which is what `formatDateTime` takes on every client. The locale
/// decides field order and separators; the pattern decides which fields
/// appear and how wide they are.
fn tr35_components(pattern: &str) -> Vec<(&'static str, DateOpt)> {
    let mut out: Vec<(&'static str, DateOpt)> = Vec::new();
    let bytes = pattern.as_bytes();
    let mut i = 0;
    let mut in_quote = false;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\'' {
            in_quote = !in_quote;
            i += 1;
            continue;
        }
        let mut run = 1;
        while i + run < bytes.len() && bytes[i + run] == c {
            run += 1;
        }
        if !in_quote {
            let opt: Option<(&'static str, DateOpt)> = match (c, run) {
                (b'y', 2) => Some(("year", DateOpt::Str("2-digit"))),
                (b'y', _) => Some(("year", DateOpt::Str("numeric"))),
                (b'M' | b'L', 1) => Some(("month", DateOpt::Str("numeric"))),
                (b'M' | b'L', 2) => Some(("month", DateOpt::Str("2-digit"))),
                (b'M' | b'L', 3) => Some(("month", DateOpt::Str("short"))),
                (b'M' | b'L', _) => Some(("month", DateOpt::Str("long"))),
                (b'd', 1) => Some(("day", DateOpt::Str("numeric"))),
                (b'd', _) => Some(("day", DateOpt::Str("2-digit"))),
                (b'E', 1..=3) => Some(("weekday", DateOpt::Str("short"))),
                (b'E', _) => Some(("weekday", DateOpt::Str("long"))),
                (b'h' | b'K', 1) => Some(("hour", DateOpt::Str("numeric"))),
                (b'h' | b'K', _) => Some(("hour", DateOpt::Str("2-digit"))),
                (b'H' | b'k', 1) => Some(("hour", DateOpt::Str("numeric"))),
                (b'H' | b'k', _) => Some(("hour", DateOpt::Str("2-digit"))),
                (b'm', _) => Some(("minute", DateOpt::Str("2-digit"))),
                (b's', _) => Some(("second", DateOpt::Str("2-digit"))),
                _ => None,
            };
            if let Some((k, v)) = opt {
                if !out.iter().any(|(ek, _)| *ek == k) {
                    out.push((k, v));
                }
            }
            if matches!(c, b'h' | b'K') && !out.iter().any(|(k, _)| *k == "hour12") {
                out.push(("hour12", DateOpt::Bool(true)));
            }
            if matches!(c, b'H' | b'k') && !out.iter().any(|(k, _)| *k == "hour12") {
                out.push(("hour12", DateOpt::Bool(false)));
            }
        }
        i += run;
    }
    out
}

// ---------------------------------------------------------------------------
// formatString templates.
// ---------------------------------------------------------------------------

/// A parsed `formatString` template or template expression.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tpl {
    /// Literal text and `${...}` expressions, concatenated.
    Concat(Vec<Tpl>),
    Str(String),
    Num(f64),
    Bool(bool),
    Path(String),
    Call {
        name: String,
        args: Vec<(String, Tpl)>,
    },
}

/// Parses `Hello ${/user/name}, ${formatDate(value:${/d}, format:'MMM d')}`.
pub(crate) fn parse_template(s: &str) -> Tpl {
    let mut parts: Vec<Tpl> = Vec::new();
    let mut lit = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && s[i + 1..].starts_with("${") {
            lit.push_str("${");
            i += 3;
            continue;
        }
        if s[i..].starts_with("${") {
            if let Some(end) = matching_brace(s, i + 2) {
                if !lit.is_empty() {
                    parts.push(Tpl::Str(std::mem::take(&mut lit)));
                }
                parts.push(parse_tpl_expr(s[i + 2..end].trim()));
                i = end + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        lit.push(ch);
        i += ch.len_utf8();
    }
    if !lit.is_empty() {
        parts.push(Tpl::Str(lit));
    }
    match parts.len() {
        0 => Tpl::Str(String::new()),
        1 if matches!(parts[0], Tpl::Str(_)) => parts.pop().unwrap_or(Tpl::Str(String::new())),
        _ => Tpl::Concat(parts),
    }
}

/// The index of the `}` closing a `${` whose body starts at `from`.
fn matching_brace(s: &str, from: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 1usize;
    let mut quote: Option<u8> = None;
    let mut i = from;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None => match b {
                b'\'' | b'"' => quote = Some(b),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    None
}

fn parse_tpl_expr(e: &str) -> Tpl {
    if let Some(open) = e.find('(') {
        let name = e[..open].trim();
        if e.ends_with(')')
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'@')
        {
            let body = &e[open + 1..e.len() - 1];
            let args = split_top_level(body)
                .into_iter()
                .filter(|a| !a.trim().is_empty())
                .filter_map(|a| {
                    let (k, v) = a.split_once(':')?;
                    Some((k.trim().to_string(), parse_tpl_value(v.trim())))
                })
                .collect();
            return Tpl::Call { name: name.to_string(), args };
        }
    }
    Tpl::Path(e.to_string())
}

fn parse_tpl_value(v: &str) -> Tpl {
    if v.starts_with("${") && v.ends_with('}') {
        return parse_tpl_expr(v[2..v.len() - 1].trim());
    }
    if v.len() >= 2
        && ((v.starts_with('\'') && v.ends_with('\'')) || (v.starts_with('"') && v.ends_with('"')))
    {
        let inner = &v[1..v.len() - 1];
        if inner.contains("${") {
            return parse_template(inner);
        }
        return Tpl::Str(inner.to_string());
    }
    if v == "true" || v == "false" {
        return Tpl::Bool(v == "true");
    }
    if let Ok(n) = v.parse::<f64>() {
        return Tpl::Num(n);
    }
    if v.contains("${") {
        return parse_template(v);
    }
    Tpl::Path(v.to_string())
}

/// Splits on commas outside quotes, parentheses and `${...}`.
fn split_top_level(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    let mut quote: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None => match b {
                b'\'' | b'"' => quote = Some(b),
                b'(' | b'{' => depth += 1,
                b')' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + 1;
                }
                _ => {}
            },
        }
    }
    out.push(&s[start..]);
    out
}

/// Writes a `formatString` template whose top-level literal pieces are first
/// passed through `map_literal` (the `Text` lowering strips inline Markdown
/// markers there, since a bound string cannot carry styled runs).
pub(crate) fn write_template_with(
    scope: &Scope<'_, '_>,
    template: &str,
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
    map_literal: &dyn Fn(&str) -> String,
) {
    let mapped = match parse_template(template) {
        Tpl::Str(s) => Tpl::Str(map_literal(&s)),
        Tpl::Concat(parts) => Tpl::Concat(
            parts
                .into_iter()
                .map(|p| match p {
                    Tpl::Str(s) => Tpl::Str(map_literal(&s)),
                    other => other,
                })
                .filter(|p| !matches!(p, Tpl::Str(s) if s.is_empty()))
                .collect(),
        ),
        other => other,
    };
    write_tpl(scope, &mapped, out, sink);
}

fn write_tpl(scope: &Scope<'_, '_>, t: &Tpl, out: &mut ExprMut<'_>, sink: &mut DiagnosticSink) {
    match t {
        Tpl::Str(s) => cstr(out, s),
        Tpl::Num(n) => cnum(out, *n),
        Tpl::Bool(b) => cbool(out, *b),
        Tpl::Path(p) => write_path(scope, p, out),
        Tpl::Call { name, args } => {
            let a = Args { json: None, tpl: args };
            write_function(scope, name, &a, out, sink);
        }
        Tpl::Concat(parts) => write_concat(scope, parts, out, sink),
    }
}

/// `"a" + String(x) + ...`, left-nested.
fn write_concat(
    scope: &Scope<'_, '_>,
    parts: &[Tpl],
    out: &mut ExprMut<'_>,
    sink: &mut DiagnosticSink,
) {
    match parts.len() {
        0 => cstr(out, ""),
        1 => match &parts[0] {
            Tpl::Str(s) => cstr(out, s),
            other => call(out, "String", 1, |_, a| write_tpl(scope, other, a, sink)),
        },
        n => call(out, "_+_", 2, |i, a| {
            if i == 0 {
                write_concat(scope, &parts[..n - 1], a, sink)
            } else {
                match &parts[n - 1] {
                    Tpl::Str(s) => cstr(a, s),
                    other => call(a, "String", 1, |_, x| write_tpl(scope, other, x, sink)),
                }
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::Doc;

    fn scope<'a, 'd>(data: &'a DataModel<'d>, items: &'a [ItemScope]) -> Scope<'a, 'd> {
        Scope { prefix: "sandbox.a2ui.s", items, data, file: "t", component_id: "c" }
    }

    fn lower(src: &str, items: &[ItemScope]) -> expr_rust_proto::Expr {
        let doc = Doc::parse(src).unwrap();
        let v = doc.roots().next().unwrap();
        let dm = DataModel::new();
        let mut out = expr_rust_proto::Expr::new();
        let mut sink = DiagnosticSink::new();
        write_value(&scope(&dm, items), v, &mut out.as_mut(), &mut sink);
        assert_eq!(sink.total_errors, 0);
        out
    }

    fn render(e: &expr_rust_proto::ExprView<'_>) -> String {
        if e.has_ident_expr() {
            return e.ident_expr().name().to_str().unwrap().to_string();
        }
        if e.has_const_expr() {
            let c = e.const_expr();
            if c.has_string_value() {
                return format!("{:?}", c.string_value().to_str().unwrap());
            }
            if c.has_int64_value() {
                return c.int64_value().to_string();
            }
            if c.has_double_value() {
                return c.double_value().to_string();
            }
            if c.has_bool_value() {
                return c.bool_value().to_string();
            }
            return "null".into();
        }
        if e.has_call_expr() {
            let c = e.call_expr();
            let args: Vec<String> = c.args().iter().map(|a| render(&a)).collect();
            return format!("{}({})", c.function().to_str().unwrap(), args.join(", "));
        }
        if e.has_struct_expr() {
            let parts: Vec<String> = e
                .struct_expr()
                .entries()
                .iter()
                .map(|en| format!("{}: {}", en.field_key().to_str().unwrap(), render(&en.value())))
                .collect();
            return format!("{{{}}}", parts.join(", "));
        }
        if e.has_list_expr() {
            let parts: Vec<String> = e.list_expr().elements().iter().map(|x| render(&x)).collect();
            return format!("[{}]", parts.join(", "));
        }
        "?".into()
    }

    fn row() -> Vec<ItemScope> {
        vec![ItemScope { item_var: "item".into(), index_var: "index".into() }]
    }

    #[test]
    fn paths_resolve_to_state_keys_and_row_fields() {
        assert_eq!(
            render(&lower(r#"{"@path":"/contact/email"}"#, &[]).as_view()),
            "sandbox.a2ui.s.contact.email"
        );
        assert_eq!(render(&lower(r#"{"@path":"name"}"#, &row()).as_view()), "item.name");
        assert_eq!(
            render(&lower(r#"{"@path":"/items/0/name"}"#, &[]).as_view()),
            "_[_](_[_](sandbox.a2ui.s.items, 0), \"name\")"
        );
        // Outside a template a relative path resolves against the root.
        assert_eq!(render(&lower(r#"{"@path":"title"}"#, &[]).as_view()), "sandbox.a2ui.s.title");
    }

    #[test]
    fn literals_unescape_reserved_keys() {
        assert_eq!(
            render(&lower(r#"{"@@path":"x","n":[1,true]}"#, &[]).as_view()),
            "{@path: \"x\", n: [1, true]}"
        );
    }

    #[test]
    fn validation_functions_lower_to_cel() {
        let req = lower(r#"{"@call":"required","args":{"value":{"@path":"/e"}}}"#, &[]);
        assert_eq!(
            render(&req.as_view()),
            "_&&_(_!=_(sandbox.a2ui.s.e, null), _!=_(String(sandbox.a2ui.s.e), \"\"))"
        );
        let num =
            lower(r#"{"@call":"numeric","args":{"value":{"@path":"/n"},"min":1,"max":20}}"#, &[]);
        assert_eq!(
            render(&num.as_view()),
            "_&&_(_&&_(_!=_(String(sandbox.a2ui.s.n), \"\"), _>=_(Number(sandbox.a2ui.s.n), 1)), _<=_(Number(sandbox.a2ui.s.n), 20))"
        );
        let and = lower(
            r#"{"@call":"and","args":{"values":[true,{"@call":"not","args":{"value":false}}]}}"#,
            &[],
        );
        assert_eq!(render(&and.as_view()), "_&&_(true, !_(false))");
    }

    #[test]
    fn format_string_interpolates_paths_and_calls() {
        let e = lower(
            r#"{"@call":"formatString","args":{"value":"Party of ${/partySize} at ${formatDate(value:${/t}, format:'h:mm a')}"}}"#,
            &[],
        );
        assert_eq!(
            render(&e.as_view()),
            "_+_(_+_(_+_(\"Party of \", String(sandbox.a2ui.s.partySize)), \" at \"), String(formatDateTime(sandbox.a2ui.s.t, {hour: \"numeric\", hour12: true, minute: \"2-digit\"})))"
        );
        assert_eq!(parse_template(r"cost \${x}"), Tpl::Str("cost ${x}".into()));
    }

    #[test]
    fn index_and_currency() {
        assert_eq!(
            render(&lower(r#"{"@call":"@index","args":{"offset":1}}"#, &row()).as_view()),
            "_+_(index, 1)"
        );
        let c = lower(
            r#"{"@call":"formatCurrency","args":{"value":{"@path":"/p"},"currency":"USD","decimals":2}}"#,
            &[],
        );
        assert_eq!(
            render(&c.as_view()),
            "formatNumber(Number(sandbox.a2ui.s.p), {style: \"currency\", currency: \"USD\", minimumFractionDigits: 2, maximumFractionDigits: 2})"
        );
    }

    #[test]
    fn object_paths_read_as_struct_literals() {
        let doc = Doc::parse(r#"{"contact":{"email":"e","prefs":{"sms":true}}}"#).unwrap();
        let mut dm = DataModel::new();
        dm.update("/", doc.roots().next().unwrap()).unwrap();
        let p = Doc::parse(r#"{"@path":"/contact"}"#).unwrap();
        let mut out = expr_rust_proto::Expr::new();
        let mut sink = DiagnosticSink::new();
        write_value(&scope(&dm, &[]), p.roots().next().unwrap(), &mut out.as_mut(), &mut sink);
        assert_eq!(
            render(&out.as_view()),
            "{email: sandbox.a2ui.s.contact.email, prefs: {sms: sandbox.a2ui.s.contact.prefs.sms}}"
        );
    }

    #[test]
    fn pluralize_reduces_to_exact_cases() {
        let e = lower(
            r#"{"@call":"pluralize","args":{"value":{"@path":"/n"},"one":"1 item","other":"many"}}"#,
            &[],
        );
        assert_eq!(
            render(&e.as_view()),
            "_?_:_(_==_(Number(sandbox.a2ui.s.n), 1), \"1 item\", \"many\")"
        );
    }

    #[test]
    fn path_targets() {
        let dm = DataModel::new();
        assert_eq!(
            path_target(&scope(&dm, &[]), "/a/b"),
            PathTarget::State("sandbox.a2ui.s.a.b".into())
        );
        assert_eq!(path_target(&scope(&dm, &row()), "name"), PathTarget::Computed);
        assert_eq!(path_target(&scope(&dm, &[]), "/l/0"), PathTarget::Computed);
        let _ = crate::data::key_segment("x");
    }
}
