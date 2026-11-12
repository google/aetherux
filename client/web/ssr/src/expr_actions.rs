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

//! Action normalization and ids, expression hashes, and SVG values at t=0.

use super::*;

/// Rewrites a handler's text so that a list row's fields resolve through the
/// row's props: `item.x` becomes `(__ae_props?.item?.x ?? __ae_props?.x)`,
/// and the established `"${item.route}"` spelling of the markdown compiler
/// (`compilers/md`), a quoted string that is one interpolation, becomes the
/// same lookup.
///
/// A template literal is JavaScript's own interpolation and is kept as one:
/// inside `` `...` `` only the expressions between `${` and `}` are
/// rewritten (with the `item.` rule), and the braces stay. The pass used to
/// treat `${nextStatus}` inside a template as its own spelling and replace
/// the whole interpolation with parenthesised code, which inside backticks
/// is text -- ``setEntityStatus(`HTTP ${res.status} Not Found`)`` reached the
/// page as the literal words `HTTP (__ae_props?.item?.status ?? ...) Not
/// Found`.
pub fn normalize_item_action_expr(expr: &str) -> String {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return "".to_string();
    }
    if (trimmed.starts_with('[') || trimmed.starts_with('{'))
        && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
    {
        return trimmed.to_string();
    }

    let mut result = String::with_capacity(trimmed.len() + 32);
    let bytes = trimmed.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut chunk_start = 0;

    while i < len {
        if bytes[i] == b'`' {
            if let Some((end, holes)) = template_literal_span(bytes, i) {
                if chunk_start < i {
                    result.push_str(&trimmed[chunk_start..i]);
                }
                let mut text_start = i;
                for (hole_start, hole_end) in holes {
                    // The text up to and including `${`, the rewritten
                    // expression, then the `}` travels with the next text.
                    result.push_str(&trimmed[text_start..hole_start]);
                    result.push_str(&normalize_item_action_expr(&trimmed[hole_start..hole_end]));
                    text_start = hole_end;
                }
                result.push_str(&trimmed[text_start..=end]);
                i = end + 1;
                chunk_start = i;
                continue;
            }
        }

        if (bytes[i] == b'"' || bytes[i] == b'\'')
            && i + 2 < len
            && bytes[i + 1] == b'$'
            && bytes[i + 2] == b'{'
        {
            let quote = bytes[i];
            if let Some(end_brace) = bytes[i + 3..].iter().position(|&b| b == b'}') {
                let end_idx = i + 3 + end_brace;
                if end_idx + 1 < len && bytes[end_idx + 1] == quote {
                    if chunk_start < i {
                        result.push_str(&trimmed[chunk_start..i]);
                    }
                    let inside = &trimmed[i + 3..end_idx];
                    let prop = if let Some(dot_idx) = inside.rfind('.') {
                        &inside[dot_idx + 1..]
                    } else {
                        inside
                    };
                    result.push_str(&format!(
                        "(__ae_props?.item?.{} ?? __ae_props?.{} ?? __ae_props?.{})",
                        prop, inside, prop
                    ));
                    i = end_idx + 2;
                    chunk_start = i;
                    continue;
                }
            }
        }

        if bytes[i] == b'$' && i + 1 < len && bytes[i + 1] == b'{' {
            if let Some(end_brace) = bytes[i + 2..].iter().position(|&b| b == b'}') {
                let end_idx = i + 2 + end_brace;
                if chunk_start < i {
                    result.push_str(&trimmed[chunk_start..i]);
                }
                let inside = &trimmed[i + 2..end_idx];
                let prop = if let Some(dot_idx) = inside.rfind('.') {
                    &inside[dot_idx + 1..]
                } else {
                    inside
                };
                result.push_str(&format!(
                    "(__ae_props?.item?.{} ?? __ae_props?.{} ?? __ae_props?.{})",
                    prop, inside, prop
                ));
                i = end_idx + 1;
                chunk_start = i;
                continue;
            }
        }

        if bytes[i] == b'i' && i + 4 < len && &bytes[i..i + 5] == b"item." {
            let is_prev_ident = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'.');
            if !is_prev_ident {
                let start = i + 5;
                let mut end = start;
                while end < len && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                    end += 1;
                }
                if end > start {
                    if chunk_start < i {
                        result.push_str(&trimmed[chunk_start..i]);
                    }
                    let prop_name = &trimmed[start..end];
                    result.push_str(&format!(
                        "(__ae_props?.item?.{} ?? __ae_props?.{})",
                        prop_name, prop_name
                    ));
                    i = end;
                    chunk_start = i;
                    continue;
                }
            }
        }

        i += 1;
    }

    if chunk_start < len {
        result.push_str(&trimmed[chunk_start..len]);
    }

    result
}

/// The extent of the template literal whose opening backtick is at `start`:
/// the index of its closing backtick and, for each `${...}` hole, the byte
/// range of the expression inside it (after the `${`, up to the `}`), or
/// `None` when the literal is not terminated, in which case the text is left
/// as it was. Escapes are honoured; inside a hole, braces nest and string and
/// template literals are skipped, so a `}` inside a nested string does not
/// end the hole. Every index returned sits on an ASCII byte, so slicing at
/// it is on a character boundary.
fn template_literal_span(bytes: &[u8], start: usize) -> Option<(usize, Vec<(usize, usize)>)> {
    let mut holes = Vec::new();
    let mut j = start + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 2,
            b'`' => return Some((j, holes)),
            b'$' if j + 1 < bytes.len() && bytes[j + 1] == b'{' => {
                let expr_start = j + 2;
                let expr_end = template_hole_end(bytes, expr_start)?;
                holes.push((expr_start, expr_end));
                j = expr_end + 1;
            }
            _ => j += 1,
        }
    }
    None
}

/// The index of the `}` that closes the template hole whose expression
/// starts at `start`.
fn template_hole_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut j = start;
    while j < bytes.len() {
        match bytes[j] {
            b'{' => {
                depth += 1;
                j += 1;
            }
            b'}' => {
                if depth == 0 {
                    return Some(j);
                }
                depth -= 1;
                j += 1;
            }
            b'\'' | b'"' => j = quoted_string_end(bytes, j)? + 1,
            b'`' => j = template_literal_span(bytes, j)?.0 + 1,
            _ => j += 1,
        }
    }
    None
}

/// The index of the quote that closes the string literal opened at `start`.
fn quoted_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let quote = bytes[start];
    let mut j = start + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 2,
            b if b == quote => return Some(j),
            _ => j += 1,
        }
    }
    None
}

pub fn compute_expression_hash(expr: &str) -> String {
    format!("e_{}", aether_common::base62::hash_to_base62_6(expr.as_bytes()))
}

pub fn expr_references_frame_vars(expr: &ExprView<'_>) -> bool {
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        return matches!(
            name,
            "t" | "dt" | "pointer.x" | "pointer.y" | "pointer.down" | "pointer.vx" | "pointer.vy"
        );
    }
    if expr.has_select_expr() {
        if let Some(flat_path) = flatten_proto_select_path(expr) {
            if flat_path.starts_with("pointer.") {
                return true;
            }
        }
        return expr_references_frame_vars(&expr.select_expr().operand());
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        if call.has_target() && expr_references_frame_vars(&call.target()) {
            return true;
        }
        return call.args().iter().any(|a| expr_references_frame_vars(&a));
    }
    if expr.has_list_expr() {
        return expr.list_expr().elements().iter().any(|e| expr_references_frame_vars(&e));
    }
    false
}

pub fn evaluate_svg_expr_at_t0(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> Option<String> {
    fn fmt_num(f: f64) -> String {
        if !f.is_finite() {
            return "0".to_string();
        }
        if f.fract() == 0.0 && f.abs() < (i64::MAX as f64) {
            format!("{}", f as i64)
        } else {
            format!("{}", f)
        }
    }
    if expr.has_const_expr() {
        return evaluate_proto_expr_value_with_scope(expr, state_context, scope_context);
    }
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        return match name {
            "t" | "pointer.x" | "pointer.y" | "pointer.vx" | "pointer.vy" => Some("0".to_string()),
            "dt" => Some("0.016".to_string()),
            "pointer.down" => Some("false".to_string()),
            _ => evaluate_proto_expr_value_with_scope(expr, state_context, scope_context),
        };
    }
    if expr.has_select_expr() {
        if let Some(flat_path) = flatten_proto_select_path(expr) {
            match flat_path.as_str() {
                "pointer.x" | "pointer.y" | "pointer.vx" | "pointer.vy" => {
                    return Some("0".to_string());
                }
                "pointer.down" => return Some("false".to_string()),
                _ => {}
            }
        }
        return evaluate_proto_expr_value_with_scope(expr, state_context, scope_context);
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        let args = call.args();
        let args_len = args.len();
        if func == "toString" && call.has_target() {
            return evaluate_svg_expr_at_t0(&call.target(), state_context, scope_context);
        }
        let eval_f64 = |idx: usize| -> Option<f64> {
            let a = args.get(idx)?;
            evaluate_svg_expr_at_t0(&a, state_context, scope_context)?.parse::<f64>().ok()
        };
        match (func, args_len) {
            ("-_", 1) => return eval_f64(0).map(|x| fmt_num(-x)),
            ("sin", 1) => return eval_f64(0).map(|x| fmt_num(x.sin())),
            ("cos", 1) => return eval_f64(0).map(|x| fmt_num(x.cos())),
            ("tan", 1) => return eval_f64(0).map(|x| fmt_num(x.tan())),
            ("asin", 1) => return eval_f64(0).map(|x| fmt_num(x.asin())),
            ("acos", 1) => return eval_f64(0).map(|x| fmt_num(x.acos())),
            ("atan", 1) => return eval_f64(0).map(|x| fmt_num(x.atan())),
            ("sqrt", 1) => return eval_f64(0).map(|x| fmt_num(x.sqrt())),
            ("abs", 1) => return eval_f64(0).map(|x| fmt_num(x.abs())),
            ("floor", 1) => return eval_f64(0).map(|x| fmt_num(x.floor())),
            ("ceil", 1) => return eval_f64(0).map(|x| fmt_num(x.ceil())),
            ("round", 1) => return eval_f64(0).map(|x| fmt_num(x.round())),
            ("atan2", 2) => return Some(fmt_num(eval_f64(0)?.atan2(eval_f64(1)?))),
            ("hypot", 2) => return Some(fmt_num(eval_f64(0)?.hypot(eval_f64(1)?))),
            ("min", 2) => return Some(fmt_num(eval_f64(0)?.min(eval_f64(1)?))),
            ("max", 2) => return Some(fmt_num(eval_f64(0)?.max(eval_f64(1)?))),
            ("pow", 2) => return Some(fmt_num(eval_f64(0)?.powf(eval_f64(1)?))),
            ("clamp", 3) => {
                let v = eval_f64(0)?;
                let lo = eval_f64(1)?;
                let hi = eval_f64(2)?;
                return Some(fmt_num(v.max(lo).min(hi)));
            }
            ("lerp", 3) => {
                let a = eval_f64(0)?;
                let b = eval_f64(1)?;
                let t = eval_f64(2)?;
                return Some(fmt_num(a + (b - a) * t));
            }
            ("_+_", 2) => {
                let a0 = args.get(0)?;
                let a1 = args.get(1)?;
                let s0 = evaluate_svg_expr_at_t0(&a0, state_context, scope_context)?;
                let s1 = evaluate_svg_expr_at_t0(&a1, state_context, scope_context)?;
                if let (Ok(n0), Ok(n1)) = (s0.parse::<f64>(), s1.parse::<f64>()) {
                    return Some(fmt_num(n0 + n1));
                }
                return Some(format!("{}{}", s0, s1));
            }
            ("_-_", 2) => return Some(fmt_num(eval_f64(0)? - eval_f64(1)?)),
            ("_*_", 2) => return Some(fmt_num(eval_f64(0)? * eval_f64(1)?)),
            ("_/_", 2) => {
                let d = eval_f64(1)?;
                if d != 0.0 {
                    return Some(fmt_num(eval_f64(0)? / d));
                }
            }
            ("_%_", 2) => {
                let d = eval_f64(1)?;
                if d != 0.0 {
                    return Some(fmt_num(eval_f64(0)? % d));
                }
            }
            // JS conversions, so `160 - Number(bar)` renders at SSR. A value
            // that is not a number yields nothing (JS would give NaN, which is
            // not a valid attribute value either).
            ("Number", 1) | ("parseFloat", 1) => {
                let s = evaluate_svg_expr_at_t0(&args.get(0)?, state_context, scope_context)?;
                let s = s.trim();
                return match s {
                    "" | "false" | "null" if func == "Number" => Some("0".to_string()),
                    "true" if func == "Number" => Some("1".to_string()),
                    _ => s.parse::<f64>().ok().filter(|f| f.is_finite()).map(fmt_num),
                };
            }
            ("String", 1) => {
                return evaluate_svg_expr_at_t0(&args.get(0)?, state_context, scope_context);
            }
            _ => {}
        }
    }
    evaluate_proto_expr_value_with_scope(expr, state_context, scope_context)
}

/// Where a handler's JavaScript came from, which decides both its manifest id
/// prefix and how an untrusted route may run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionSource {
    /// Typed `Command`s lowered by the renderer (`extract_single_command_js`).
    /// Server-generated with the untrusted-route rules already applied, so an
    /// `a_` entry runs in the main realm on every route.
    Commands,
    /// The compiler's `script_payload`: author code. An `s_` entry runs in the
    /// main realm only on a trusted route; on an untrusted one it is shipped
    /// as a string for the sandbox frame.
    Script,
}

/// The manifest id of a handler: `a_` or `s_` and a 6-character Base62 digest
/// of the handler's normalized text (`62^6` = ~35.7 bits).
pub fn compute_action_id(source: ActionSource, normalized: &str) -> String {
    let prefix = match source {
        ActionSource::Commands => "a",
        ActionSource::Script => "s",
    };
    format!("{prefix}_{}", aether_common::base62::hash_to_base62_6(normalized.as_bytes()))
}

/// `Action.trusted_web_script`: on a trusted route, the call to the authored
/// helper the action's typed `commands` were lowered from
/// (`Aether.helpers.swapRows();`), which the renderer runs as an `s_` entry
/// instead of lowering the commands. `None` on an untrusted route (whose
/// manifest must never name `helpers.`: the route's helpers live in its
/// sandbox frame), when the field is blank, and when the action is not the
/// plain typed shape the script replaces -- no `commands`, or a
/// `commands_ref` whose commands the helper would not run.
pub fn trusted_web_script<'a>(
    act: &crate::layout_rust_proto::ActionView<'a>,
    is_trusted: bool,
) -> Option<&'a str> {
    if !is_trusted || act.commands().is_empty() || act.has_commands_ref() {
        return None;
    }
    let script = act.trusted_web_script().to_str().ok()?.trim();
    (!script.is_empty()).then_some(script)
}

pub fn format_helper_call_if_needed(js_body: &str) -> String {
    let trimmed = js_body.trim();
    if trimmed.starts_with("if ")
        || trimmed.starts_with("if(")
        || trimmed.contains("Aether.")
        || trimmed.contains("Aether?.")
        || trimmed.contains("state.")
        || trimmed.contains("session.")
        || trimmed.contains("storage.")
    {
        return trimmed.to_string();
    }
    if let Some(paren_idx) = trimmed.find('(') {
        let fn_name = trimmed[..paren_idx].trim();
        if !fn_name.is_empty()
            && fn_name.chars().all(|c| c.is_alphanumeric() || c == '_')
            && !fn_name.contains('.')
        {
            let is_builtin = matches!(
                fn_name,
                "Math"
                    | "JSON"
                    | "Date"
                    | "String"
                    | "Number"
                    | "Boolean"
                    | "Array"
                    | "Object"
                    | "RegExp"
                    | "parseInt"
                    | "parseFloat"
                    | "isNaN"
                    | "isFinite"
                    | "encodeURIComponent"
                    | "decodeURIComponent"
                    | "navigateTo"
                    | "navigate"
                    | "back"
                    | "alert"
                    | "console"
                    | "setTimeout"
                    | "clearTimeout"
                    | "setInterval"
                    | "clearInterval"
                    | "state"
                    | "props"
                    | "sys"
                    | "Aether"
                    | "formatNumber"
                    | "format_number"
                    | "toFixed"
                    | "to_fixed"
                    | "toExponential"
                    | "to_exponential"
                    | "toPrecision"
                    | "to_precision"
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
                    | "if"
                    | "for"
                    | "while"
                    | "switch"
            );
            if !is_builtin {
                let rest = &trimmed[paren_idx..];
                return format!("Aether.helpers.{}{}", fn_name, rest);
            }
        }
    }
    trimmed.to_string()
}
