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

//! Reactivity checks, input binding keys and text-slot plans.

use super::*;

pub fn parse_size_rust(val: &str) -> String {
    let val_trimmed = val.trim();
    if val_trimmed.is_empty() {
        return "".to_string();
    }
    if val_trimmed == "match_parent" || val_trimmed == "fill" {
        return "100%".to_string();
    }
    if val_trimmed == "wrap" || val_trimmed == "auto" {
        return "auto".to_string();
    }
    if val_trimmed.starts_with("var(")
        || val_trimmed.starts_with("calc(")
        || val_trimmed.ends_with("px")
        || val_trimmed.ends_with("dp")
        || val_trimmed.ends_with("%")
        || val_trimmed.ends_with("rem")
        || val_trimmed.ends_with("em")
    {
        return val_trimmed.to_string();
    }
    if let Ok(f) = val_trimmed.parse::<f64>() {
        if f.fract() == 0.0 {
            return format!("{}px", f as i64);
        } else {
            return format!("{}px", f);
        }
    }
    val_trimmed.to_string()
}

/// The `prop: value` declarations of a `style={{...}}` object that arrived as
/// JSON text. The object is state, so its keys are request-reachable: a key
/// that is not a CSS property name (an identifier, optionally `-`/`--`
/// prefixed) is dropped, since anything else -- `color: red; background`,
/// `}` -- is a declaration boundary pretending to be a name. Values are
/// attribute-escaped where the declaration is written.
pub fn parse_style_obj(s: &str) -> Vec<String> {
    let mut res = Vec::new();
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(s) {
        if let Some(obj) = val.as_object() {
            for (k, v) in obj {
                let css_prop = match k.as_str() {
                    "backgroundColor" => "background".to_string(),
                    "boxShadow" => "box-shadow".to_string(),
                    "borderRadius" => "border-radius".to_string(),
                    _ => k.to_string(),
                };
                if !crate::is_safe_css_property_name(&css_prop) {
                    continue;
                }
                if let Some(v_str) = v.as_str() {
                    res.push(format!("{}: {}", css_prop, v_str));
                } else {
                    res.push(format!("{}: {}", css_prop, v));
                }
            }
        }
    }
    res
}

pub fn is_valid_state_identifier_or_path(s: &str) -> bool {
    if s.is_empty()
        || s.contains(' ')
        || s.contains(':')
        || s.contains(';')
        || s.contains('\n')
        || s.contains('\t')
        || s.contains('/')
        || s.contains('\\')
        || s.contains('(')
        || s.contains(')')
        || s.contains('[')
        || s.contains(']')
        || s.contains('{')
        || s.contains('}')
    {
        return false;
    }
    s.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == '$')
}

pub fn is_proto_ast_reactive(expr: &ProtoExprView<'_>) -> bool {
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        if name != "true" && name != "false" && name != "null" && name != "undefined" {
            return true;
        }
    }
    if expr.has_call_expr()
        || expr.has_list_expr()
        || expr.has_struct_expr()
        || expr.has_comprehension_expr()
    {
        return true;
    }
    false
}

/// The member path `expr` names (`row.id`, `state.selected`), without a
/// leading `state.` / `props.`; `None` for anything else, including the
/// literal identifiers `true`, `false`, `null` and `undefined` and a negated
/// (`!`-prefixed) identifier.
pub(crate) fn proto_plain_member_path(expr: &ProtoExprView<'_>) -> Option<String> {
    let raw = if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        if name.is_empty()
            || name.starts_with('!')
            || matches!(name, "true" | "false" | "null" | "undefined")
        {
            return None;
        }
        name.to_string()
    } else if expr.has_select_expr() {
        let sel = expr.select_expr();
        let field = sel.field().to_str().unwrap_or("");
        if field.is_empty() {
            return None;
        }
        let base = proto_plain_member_path(&sel.operand())?;
        format!("{base}.{field}")
    } else {
        return None;
    };
    let clean = raw.strip_prefix("state.").or_else(|| raw.strip_prefix("props.")).unwrap_or(&raw);
    (!clean.is_empty()).then(|| clean.to_string())
}

fn path_root(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}

/// Walks `expr` for [`proto_key_equality_pairs`]: every `==` / `!=` whose two
/// operands are both member paths goes to `pairs`, and every other path read
/// to `refs`. False when the expression reads state in a way the walk cannot
/// account for (a computed `stateValue` key, a comprehension, a struct).
fn collect_key_equality_operands(
    expr: &ProtoExprView<'_>,
    pairs: &mut Vec<(String, String)>,
    refs: &mut Vec<String>,
) -> bool {
    if expr.has_comprehension_expr() || expr.has_struct_expr() {
        return false;
    }
    if let Some(path) = proto_plain_member_path(expr) {
        refs.push(path);
        return true;
    }
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        let name = name.trim_start_matches('!');
        let clean =
            name.strip_prefix("state.").or_else(|| name.strip_prefix("props.")).unwrap_or(name);
        if !clean.is_empty() {
            refs.push(clean.to_string());
        }
        return true;
    }
    if expr.has_select_expr() {
        return collect_key_equality_operands(&expr.select_expr().operand(), pairs, refs);
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        if func == "stateValue" {
            return false;
        }
        let args = call.args();
        if matches!(func, "_==_" | "==" | "===" | "_!=_" | "!=" | "!==")
            && !call.has_target()
            && args.len() == 2
        {
            if let (Some(a), Some(b)) = (
                args.get(0).and_then(|e| proto_plain_member_path(&e)),
                args.get(1).and_then(|e| proto_plain_member_path(&e)),
            ) {
                pairs.push((a, b));
                return true;
            }
        }
        if call.has_target() && !collect_key_equality_operands(&call.target(), pairs, refs) {
            return false;
        }
        return args.iter().all(|arg| collect_key_equality_operands(&arg, pairs, refs));
    }
    if expr.has_list_expr() {
        return expr
            .list_expr()
            .elements()
            .iter()
            .all(|e| collect_key_equality_operands(&e, pairs, refs));
    }
    true
}

/// The key-equality pairs of a list-row binding, which the runtime reads from
/// the expression manifest (`KEY_EQ_HINT_PREFIX` in `html.rs`).
///
/// A row binding such as `row.id == selected ? 'danger' : ''` changes, when
/// `selected` changes, only in the row whose key was the old value and the row
/// whose key is the new one, so the runtime can rebind those two rows instead
/// of all of them. That holds exactly when the external key is read nowhere in
/// the expression except as one operand of `==` / `!=` tests whose other
/// operand is the row's key. This is decided here from the CEL AST, never from
/// the text of the compiled JavaScript.
///
/// Each `[p, k]` says "`k`, a root state key, is read only through `p == k` /
/// `p != k`". The compiler does not know which side is the row key, so both
/// orders are listed when both qualify; the runtime accepts a pair only when
/// `p` is the row's key path and `k` is the binding's sole external key. Empty
/// when there is no such test, when the tests compare more than one pair of
/// paths, or when the expression reads state the walk cannot account for.
pub fn proto_key_equality_pairs(expr: &ProtoExprView<'_>) -> Vec<[String; 2]> {
    let mut pairs = Vec::new();
    let mut refs = Vec::new();
    if !collect_key_equality_operands(expr, &mut pairs, &mut refs) {
        return Vec::new();
    }
    let Some((a, b)) = pairs.first().cloned() else {
        return Vec::new();
    };
    if a == b || !pairs.iter().all(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a)) {
        return Vec::new();
    }
    let mut out: Vec<[String; 2]> = Vec::new();
    for (p, k) in [(&a, &b), (&b, &a)] {
        if !k.contains('.')
            && path_root(p) != k.as_str()
            && !refs.iter().any(|r| path_root(r) == k.as_str())
        {
            out.push([p.clone(), k.clone()]);
        }
    }
    out
}

pub fn collect_proto_input_binding_keys(expr: &ProtoExprView<'_>, keys: &mut Vec<String>) {
    collect_proto_input_binding_keys_scoped(expr, &[], keys);
}

fn collect_proto_input_binding_keys_scoped(
    expr: &ProtoExprView<'_>,
    local_vars: &[&str],
    keys: &mut Vec<String>,
) {
    if expr.has_ident_expr() {
        let ident_raw = expr.ident_expr().name().to_str().unwrap_or("");
        let ident_trimmed = ident_raw.trim_start_matches('!');
        let clean = ident_trimmed
            .strip_prefix("props.")
            .or_else(|| ident_trimmed.strip_prefix("state."))
            .unwrap_or(ident_trimmed);
        let is_local = local_vars
            .iter()
            .any(|&v| clean == v || clean.strip_prefix(v).is_some_and(|s| s.starts_with('.')));
        if !clean.is_empty()
            && !is_local
            && is_valid_state_identifier_or_path(clean)
            && clean != "item"
            && !clean.starts_with("item.")
            && clean != "index"
            && !clean.starts_with("index.")
            && clean != "state"
            && clean != "props"
            && clean != "session"
            && clean != "storage"
            && clean != "sys"
        {
            let s = clean.to_string();
            if !keys.contains(&s) {
                keys.push(s);
            }
        }
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        let op = sel.operand();
        if op.has_ident_expr() {
            let op_name = op.ident_expr().name().to_str().unwrap_or("");
            if local_vars.contains(&op_name) {
                return;
            }
            if matches!(op_name, "state" | "props" | "session" | "storage" | "sys") {
                let field = sel.field().to_str().unwrap_or("");
                if !field.is_empty() {
                    let s = if matches!(op_name, "storage" | "session" | "sys") {
                        format!("{}.{}", op_name, field)
                    } else {
                        field.to_string()
                    };
                    if !keys.contains(&s) {
                        keys.push(s);
                    }
                    return;
                }
            }
        }
        collect_proto_input_binding_keys_scoped(&op, local_vars, keys);
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        if call.function().to_str().unwrap_or("") == "stateValue" {
            if let Some(arg) = call.args().get(0) {
                if arg.has_const_expr() && arg.const_expr().has_string_value() {
                    let raw = arg.const_expr().string_value().to_str().unwrap_or("");
                    // Same prefixes the runtime helper below and the core's
                    // `resolve_identifier_name` strip from a computed key.
                    let clean = raw
                        .strip_prefix("Aether.state.")
                        .or_else(|| raw.strip_prefix("state."))
                        .unwrap_or(raw);
                    if !clean.is_empty() && is_valid_state_identifier_or_path(clean) {
                        let s = clean.to_string();
                        if !keys.contains(&s) {
                            keys.push(s);
                        }
                    }
                }
            }
        }
        if call.has_target() {
            collect_proto_input_binding_keys_scoped(&call.target(), local_vars, keys);
        }
        for arg in call.args().iter() {
            collect_proto_input_binding_keys_scoped(&arg, local_vars, keys);
        }
    }
    if expr.has_struct_expr() {
        let obj = expr.struct_expr();
        for entry in obj.entries().iter() {
            if entry.has_map_key() {
                collect_proto_input_binding_keys_scoped(&entry.map_key(), local_vars, keys);
            }
            if entry.has_value() {
                collect_proto_input_binding_keys_scoped(&entry.value(), local_vars, keys);
            }
        }
    }
    if expr.has_list_expr() {
        let list = expr.list_expr();
        for elem in list.elements().iter() {
            collect_proto_input_binding_keys_scoped(&elem, local_vars, keys);
        }
    }
    if expr.has_comprehension_expr() {
        let comp = expr.comprehension_expr();
        if comp.has_iter_range() {
            collect_proto_input_binding_keys_scoped(&comp.iter_range(), local_vars, keys);
        }
        if comp.has_accu_init() {
            collect_proto_input_binding_keys_scoped(&comp.accu_init(), local_vars, keys);
        }
        let iter_var = comp.iter_var().to_str().unwrap_or("");
        let accu_var = comp.accu_var().to_str().unwrap_or("");
        let mut sub_locals = local_vars.to_vec();
        if !iter_var.is_empty() {
            sub_locals.push(iter_var);
        }
        if !accu_var.is_empty() {
            sub_locals.push(accu_var);
        }
        if comp.has_loop_condition() {
            collect_proto_input_binding_keys_scoped(&comp.loop_condition(), &sub_locals, keys);
        }
        if comp.has_loop_step() {
            collect_proto_input_binding_keys_scoped(&comp.loop_step(), &sub_locals, keys);
        }
        if comp.has_result() {
            collect_proto_input_binding_keys_scoped(&comp.result(), &sub_locals, keys);
        }
    }
}

pub fn extract_proto_form_binding_key(expr: &ProtoExprView<'_>) -> Option<String> {
    if expr.has_ident_expr() {
        let ident_raw = expr.ident_expr().name().to_str().unwrap_or("");
        let trimmed = ident_raw.trim_start_matches('!');
        let clean = trimmed
            .strip_prefix("props.")
            .or_else(|| trimmed.strip_prefix("state."))
            .unwrap_or(trimmed);
        if !clean.is_empty() && is_valid_state_identifier_or_path(clean) {
            return Some(clean.to_string());
        }
    }
    if expr.has_select_expr() {
        if let Some(flat) = flatten_proto_select_path(expr) {
            let clean = flat
                .strip_prefix("props.")
                .or_else(|| flat.strip_prefix("state."))
                .unwrap_or(&flat);
            if !clean.is_empty() && is_valid_state_identifier_or_path(clean) {
                return Some(clean.to_string());
            }
        }
    }
    find_proto_input_binding_key(expr)
}

pub fn find_all_proto_input_binding_keys(expr: &ProtoExprView<'_>) -> Vec<String> {
    let mut keys = Vec::new();
    collect_proto_input_binding_keys(expr, &mut keys);
    keys
}

pub fn find_proto_input_binding_key(expr: &ProtoExprView<'_>) -> Option<String> {
    find_all_proto_input_binding_keys(expr).into_iter().next()
}

/// Whether `expr` certainly evaluates to a string: a string literal, a `+`
/// with such an operand (a string join), a conditional whose branches both
/// are, or a call that returns a string. Conservative: anything unknown is
/// not, so it is evaluated as a whole rather than split.
pub(crate) fn is_provably_string_proto(expr: &ProtoExprView<'_>) -> bool {
    if expr.has_const_expr() {
        return expr.const_expr().has_string_value();
    }
    if !expr.has_call_expr() {
        return false;
    }
    let call = expr.call_expr();
    let func = call.function().to_str().unwrap_or("");
    match func {
        "+" | "_+_" => call.args().iter().any(|a| is_provably_string_proto(&a)),
        "_?_:_" if call.args().len() == 3 => {
            matches!(
                (call.args().get(1), call.args().get(2)),
                (Some(t), Some(e)) if is_provably_string_proto(&t) && is_provably_string_proto(&e)
            )
        }
        "String"
        | "string"
        | "encodeURIComponent"
        | "jsonStringify"
        | "trim"
        | "trimStart"
        | "trimEnd"
        | "toUpperCase"
        | "toLowerCase"
        | "substring"
        | "formatNumber"
        | "format_number"
        | "formatDateTime"
        | "format_datetime"
        | "formatRelativeTime"
        | "format_relative_time"
        | "formatList"
        | "format_list"
        | "formatMessage"
        | "format_message" => true,
        _ => false,
    }
}

/// The segments of a string join, in order: `"Hi " + name + "!"` is
/// `["Hi ", name, "!"]`. Only a `+` that joins strings
/// ([`is_provably_string_proto`]) is split, as JavaScript evaluates it: in
/// `"LEVEL " + (level + 1)` the inner `+` adds numbers and stays one segment,
/// and in `level + 1 + " items"` the leading numeric `+` does too.
pub fn flatten_proto_concat_ast<'a>(expr: ProtoExprView<'a>, list: &mut Vec<ProtoExprView<'a>>) {
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        if (func == "+" || func == "_+_") && is_provably_string_proto(&expr) {
            for arg in call.args().iter() {
                flatten_proto_concat_ast(arg, list);
            }
            return;
        }
    }
    list.push(expr);
}

pub fn is_direct_proto_text_slot(bind_expr_opt: Option<&ProtoExprView<'_>>) -> bool {
    let Some(expr) = bind_expr_opt else {
        return true;
    };
    let mut segments = Vec::new();
    flatten_proto_concat_ast(*expr, &mut segments);
    if segments.len() > 1 {
        let Some(idx) = segments.iter().position(|s| find_proto_input_binding_key(s).is_some())
        else {
            return false;
        };
        let dyn_seg = &segments[idx];
        if !dyn_seg.has_ident_expr() && !dyn_seg.has_select_expr() {
            return false;
        }
        return segments
            .iter()
            .enumerate()
            .all(|(i, s)| i == idx || find_proto_input_binding_key(s).is_none());
    }
    expr.has_ident_expr() || expr.has_select_expr()
}

/// The key of a static message: a `formatMessage('key')` call with exactly one
/// argument, a non-empty string literal, and no receiver. Its value depends on
/// nothing but the active catalog, so a text element showing it needs no
/// compiled closure (`ATTR_I18N`).
pub fn static_format_message_key(expr: &ProtoExprView<'_>) -> Option<String> {
    if !expr.has_call_expr() {
        return None;
    }
    let call = expr.call_expr();
    let func = call.function().to_str().unwrap_or("");
    if !matches!(func, "formatMessage" | "format_message") || call.has_target() {
        return None;
    }
    let args = call.args();
    if args.len() != 1 {
        return None;
    }
    let arg = args.get(0)?;
    if !(arg.has_const_expr() && arg.const_expr().has_string_value()) {
        return None;
    }
    let key = arg.const_expr().string_value().to_str().ok()?;
    (!key.trim().is_empty()).then(|| key.to_string())
}

pub fn expr_contains_locale_format(expr: &ProtoExprView<'_>) -> bool {
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        if matches!(
            func,
            "formatNumber"
                | "format_number"
                | "parseNumber"
                | "parse_number"
                | "formatDateTime"
                | "format_datetime"
                | "formatRelativeTime"
                | "format_relative_time"
                | "formatList"
                | "format_list"
                | "formatMessage"
                | "format_message"
                | "formatMessageRuns"
                | "format_message_runs"
        ) {
            return true;
        }
        if call.has_target() && expr_contains_locale_format(&call.target()) {
            return true;
        }
        for arg in call.args().iter() {
            if expr_contains_locale_format(&arg) {
                return true;
            }
        }
    }
    if expr.has_select_expr() {
        return expr_contains_locale_format(&expr.select_expr().operand());
    }
    if expr.has_list_expr() {
        for elem in expr.list_expr().elements().iter() {
            if expr_contains_locale_format(&elem) {
                return true;
            }
        }
    }
    if expr.has_struct_expr() {
        for entry in expr.struct_expr().entries().iter() {
            if entry.has_map_key() && expr_contains_locale_format(&entry.map_key()) {
                return true;
            }
            if entry.has_value() && expr_contains_locale_format(&entry.value()) {
                return true;
            }
        }
    }
    false
}

pub fn extract_proto_text_slot_and_affixes(
    bind_expr_opt: Option<&ProtoExprView<'_>>,
    raw_val_opt: Option<&str>,
    state_context: Option<&serde_json::Value>,
) -> (String, Option<String>, String, String) {
    extract_proto_text_slot_and_affixes_with_scope(bind_expr_opt, raw_val_opt, state_context, None)
}

/// What [`extract_proto_text_slot_and_affixes_with_scope`] does with a text
/// binding that depends only on the expression, worked out once so that a
/// list row (`html::row_template::RowTemplate`) only redoes the evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextSlotPlan {
    /// The expression is not a concatenation the extraction splits into
    /// prefix, slot and suffix; `key` is its binding key.
    Simple { key: Option<String> },
    /// Anything else: run the extraction.
    General,
}

pub(super) fn is_splittable_text_slot_segment(seg: &ProtoExprView<'_>) -> bool {
    seg.has_ident_expr() || seg.has_select_expr()
}

impl TextSlotPlan {
    pub fn new(bind_expr_opt: Option<&ProtoExprView<'_>>) -> Self {
        let Some(expr) = bind_expr_opt else {
            return TextSlotPlan::General;
        };
        let mut segments = Vec::new();
        flatten_proto_concat_ast(*expr, &mut segments);
        if segments.len() > 1 && !expr_contains_locale_format(expr) {
            if let Some(idx) =
                segments.iter().position(|s| find_proto_input_binding_key(s).is_some())
            {
                if is_splittable_text_slot_segment(&segments[idx])
                    && segments
                        .iter()
                        .enumerate()
                        .all(|(i, s)| i == idx || find_proto_input_binding_key(s).is_none())
                {
                    return TextSlotPlan::General;
                }
            }
        }
        TextSlotPlan::Simple { key: find_proto_input_binding_key(expr) }
    }

    /// The extraction's `(bind_key, value)` (with empty prefix and suffix),
    /// when the plan settles it without the full extraction; `None` means run
    /// it. Same result as `extract_proto_text_slot_and_affixes_with_scope` for
    /// the expression the plan was made from.
    #[inline(always)]
    pub fn extract_scalar<'p, 'a>(
        &'p self,
        bind_expr_opt: Option<&ProtoExprView<'a>>,
        raw_val_opt: Option<&'a str>,
        state_context: Option<&'a serde_json::Value>,
        scope_context: Option<&ScopeContext<'a>>,
    ) -> Option<(&'p Option<String>, EvalScalar<'a>)> {
        let (TextSlotPlan::Simple { key }, Some(expr)) = (self, bind_expr_opt) else {
            return None;
        };
        let value = evaluate_proto_expr_scalar_with_scope(expr, state_context, scope_context);
        match key {
            Some(_) => {
                let value = value.unwrap_or_else(|| {
                    let raw = raw_val_opt.filter(|raw| !raw.is_empty()).unwrap_or("");
                    EvalScalar::Str(std::borrow::Cow::Borrowed(raw))
                });
                Some((key, value))
            }
            None => value.map(|v| (key, v)),
        }
    }
}
