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

// client/web/ssr/src/expr.rs
// CEL and AST Expression compiler and JavaScript manifest generator for AetherUX

use expr_rust_proto::{ExprView, ExprView as ProtoExprView};
use serde_json::Value;

pub type ActiveScreenMessagesMap =
    std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>;

thread_local! {
    static ACTIVE_SCREEN_MESSAGES: std::cell::RefCell<Option<std::rc::Rc<ActiveScreenMessagesMap>>> =
        const { std::cell::RefCell::new(None) };
}

pub struct ActiveScreenMessagesGuard {
    prev: Option<std::rc::Rc<ActiveScreenMessagesMap>>,
}

impl Drop for ActiveScreenMessagesGuard {
    fn drop(&mut self) {
        ACTIVE_SCREEN_MESSAGES.with(|cell| {
            *cell.borrow_mut() = self.prev.take();
        });
    }
}

pub fn install_active_screen_messages(
    messages: std::rc::Rc<ActiveScreenMessagesMap>,
) -> ActiveScreenMessagesGuard {
    let prev = ACTIVE_SCREEN_MESSAGES.with(|cell| cell.borrow_mut().replace(messages));
    ActiveScreenMessagesGuard { prev }
}

pub fn is_proto_ast_expression(expr: &ExprView<'_>) -> bool {
    expr.has_ident_expr()
        || expr.has_call_expr()
        || expr.has_select_expr()
        || expr.has_comprehension_expr()
}

#[derive(Clone, Copy, Debug)]
pub struct ScopeContext<'s> {
    pub item_val: &'s Value,
    pub item_var_name: &'s str,
    pub index: usize,
    pub index_var_name: &'s str,
}

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Encodes a URI component according to ECMAScript standard encodeURIComponent (RFC 3986).
/// Preserves A-Z, a-z, 0-9, -, _, ., !, ~, *, ', (, ).
/// All other bytes are percent-encoded in uppercase hexadecimal (%XX).
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => {
                out.push(*b as char);
            }
            byte => {
                out.push('%');
                out.push(HEX_DIGITS[(byte >> 4) as usize] as char);
                out.push(HEX_DIGITS[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

pub fn lookup_state_value<'a>(ctx: &'a Value, ident: &str) -> Option<&'a Value> {
    if let Some(v) = ctx.get(ident) {
        return Some(v);
    }
    let clean = ident
        .trim_start_matches("state.")
        .trim_start_matches("session.")
        .trim_start_matches("storage.")
        .trim_start_matches("props.");
    if clean.len() != ident.len() {
        if let Some(v) = ctx.get(clean) {
            return Some(v);
        }
    }
    if clean.bytes().any(|b| b == b'.') {
        let mut curr = ctx;
        let mut ok = true;
        for p in clean.split('.') {
            if let Some(next) = curr.get(p) {
                curr = next;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return Some(curr);
        }
    }
    if let Some(sub) = clean.strip_prefix("sys.auth.account.") {
        if let Some(mut curr) = ctx.get("sys.auth.account") {
            let mut ok = true;
            for p in sub.split('.') {
                if let Some(next) = curr.get(p) {
                    curr = next;
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                return Some(curr);
            }
        }
    }
    if clean == "sys.colorScheme" || clean == "Aether.sys.colorScheme" {
        return lookup_state_value(ctx, "sys.theme");
    }
    if clean == "sys.theme" || clean == "Aether.sys.theme" {
        if let Some(v) = ctx.get("sys.colorScheme") {
            return Some(v);
        }
        if let Some(v) = ctx.get("sys").and_then(|s| s.get("colorScheme")) {
            return Some(v);
        }
    }
    if clean == "sys.notifications.permission" || clean == "Aether.sys.notifications.permission" {
        static DEFAULT_NOTIF_PERM: std::sync::LazyLock<Value> =
            std::sync::LazyLock::new(|| Value::String("default".to_string()));
        return Some(&DEFAULT_NOTIF_PERM);
    }
    if clean == "sys.notifications.registered" || clean == "Aether.sys.notifications.registered" {
        return Some(&Value::Bool(false));
    }
    None
}

#[inline(always)]
pub(crate) fn fmt_u64_stack(mut n: u64, buf: &mut [u8; 24]) -> &str {
    if n == 0 {
        return "0";
    }
    let mut pos = buf.len();
    while n > 0 {
        pos -= 1;
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    std::str::from_utf8(&buf[pos..]).unwrap_or("")
}

#[inline(always)]
pub(crate) fn fmt_i64_stack(n: i64, buf: &mut [u8; 24]) -> &str {
    if n >= 0 {
        return fmt_u64_stack(n as u64, buf);
    }
    let digits_len = fmt_u64_stack(n.unsigned_abs(), buf).len();
    let pos = buf.len() - digits_len - 1;
    buf[pos] = b'-';
    std::str::from_utf8(&buf[pos..]).unwrap_or("")
}

/// A scalar value produced by evaluating an expression against state/scope,
/// borrowing strings from state or the AST and keeping numbers/booleans
/// unformatted until needed.
#[derive(Clone, Debug)]
pub enum EvalScalar<'a> {
    Str(std::borrow::Cow<'a, str>),
    Int(i64),
    Uint(u64),
    Bool(bool),
    Null,
}

impl<'a> EvalScalar<'a> {
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        matches!(self, EvalScalar::Str(s) if s.is_empty())
    }

    #[inline(always)]
    pub fn with_str<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        let mut buf = [0u8; 24];
        let s = match self {
            EvalScalar::Str(s) => s.as_ref(),
            EvalScalar::Int(n) => fmt_i64_stack(*n, &mut buf),
            EvalScalar::Uint(n) => fmt_u64_stack(*n, &mut buf),
            EvalScalar::Bool(true) => "true",
            EvalScalar::Bool(false) => "false",
            EvalScalar::Null => "null",
        };
        f(s)
    }

    #[inline(always)]
    pub fn eq_str(&self, other: &str) -> bool {
        self.with_str(|s| s == other)
    }

    #[inline(always)]
    pub fn eq_option_str(opt: Option<&Self>, other: Option<&str>) -> bool {
        match (opt, other) {
            (Some(a), Some(b)) => a.eq_str(b),
            (None, None) => true,
            _ => false,
        }
    }

    /// Equality under the evaluator's `==` / `!=` coercion (`None` compares as `""`).
    ///
    /// `None` is also how a state read of null or of a missing key arrives
    /// here (`lookup_state_scalar`), and the web client reads both as null
    /// (`format_identifier_js`'s `?? null`), so `None` equals null too:
    /// `v === null` over a null seed is true at first paint as it is after
    /// hydration.
    #[inline(always)]
    fn eq_or_empty(a: Option<&Self>, b: Option<&Self>) -> bool {
        match (a, b) {
            (Some(EvalScalar::Null), None) | (None, Some(EvalScalar::Null)) => true,
            (Some(EvalScalar::Int(x)), Some(EvalScalar::Int(y))) => x == y,
            (Some(EvalScalar::Uint(x)), Some(EvalScalar::Uint(y))) => x == y,
            (Some(EvalScalar::Bool(x)), Some(EvalScalar::Bool(y))) => x == y,
            (Some(a), Some(b)) => a.with_str(|sa| b.with_str(|sb| sa == sb)),
            (Some(a), None) => a.is_empty(),
            (None, Some(b)) => b.is_empty(),
            (None, None) => true,
        }
    }

    #[inline(always)]
    fn is_truthy_conditional(&self) -> bool {
        match self {
            EvalScalar::Bool(b) => *b,
            EvalScalar::Int(n) => *n != 0,
            EvalScalar::Uint(n) => *n != 0,
            EvalScalar::Null => false,
            EvalScalar::Str(s) => {
                let s = s.as_ref();
                !s.is_empty() && s != "false" && s != "0" && s != "null" && s != "undefined"
            }
        }
    }

    #[inline(always)]
    fn is_truthy_logical(&self) -> bool {
        match self {
            EvalScalar::Bool(b) => *b,
            EvalScalar::Int(n) => *n != 0,
            EvalScalar::Uint(n) => *n != 0,
            EvalScalar::Null => false,
            EvalScalar::Str(s) => {
                let s = s.as_ref();
                !s.is_empty() && s != "false" && s != "0"
            }
        }
    }

    #[inline(always)]
    pub fn into_string(self) -> String {
        match self {
            EvalScalar::Str(s) => s.into_owned(),
            other => other.with_str(str::to_owned),
        }
    }
}

#[inline(always)]
fn scalar_from_scope_value(val: &Value) -> Option<EvalScalar<'_>> {
    match val {
        Value::String(s) => Some(EvalScalar::Str(std::borrow::Cow::Borrowed(s.as_str()))),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(EvalScalar::Int(i))
            } else if let Some(u) = n.as_u64() {
                Some(EvalScalar::Uint(u))
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.is_finite() && f.abs() < (i64::MAX as f64) {
                    Some(EvalScalar::Int(f as i64))
                } else {
                    Some(EvalScalar::Str(std::borrow::Cow::Owned(
                        aether_common::number_format::js_number_to_string(f),
                    )))
                }
            } else {
                Some(EvalScalar::Str(std::borrow::Cow::Owned(n.to_string())))
            }
        }
        Value::Bool(b) => Some(EvalScalar::Bool(*b)),
        _ => None,
    }
}

#[inline(always)]
fn scalar_from_owned_value(val: Value) -> Option<EvalScalar<'static>> {
    match val {
        Value::String(s) => Some(EvalScalar::Str(std::borrow::Cow::Owned(s))),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(EvalScalar::Int(i))
            } else if let Some(u) = n.as_u64() {
                Some(EvalScalar::Uint(u))
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.is_finite() && f.abs() < (i64::MAX as f64) {
                    Some(EvalScalar::Int(f as i64))
                } else {
                    Some(EvalScalar::Str(std::borrow::Cow::Owned(
                        aether_common::number_format::js_number_to_string(f),
                    )))
                }
            } else {
                Some(EvalScalar::Str(std::borrow::Cow::Owned(n.to_string())))
            }
        }
        Value::Bool(b) => Some(EvalScalar::Bool(b)),
        Value::Null => Some(EvalScalar::Null),
        _ => None,
    }
}

#[inline(always)]
pub fn lookup_state_scalar<'a>(ctx: &'a Value, ident: &str) -> Option<EvalScalar<'a>> {
    let curr = lookup_state_value(ctx, ident)?;
    match curr {
        Value::String(s) => Some(EvalScalar::Str(std::borrow::Cow::Borrowed(s.as_str()))),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(EvalScalar::Int(i))
            } else if let Some(u) = n.as_u64() {
                Some(EvalScalar::Uint(u))
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.is_finite() && f.abs() < (i64::MAX as f64) {
                    Some(EvalScalar::Int(f as i64))
                } else {
                    Some(EvalScalar::Str(std::borrow::Cow::Owned(
                        aether_common::number_format::js_number_to_string(f),
                    )))
                }
            } else {
                Some(EvalScalar::Str(std::borrow::Cow::Owned(n.to_string())))
            }
        }
        Value::Bool(b) => Some(EvalScalar::Bool(*b)),
        _ => None,
    }
}

pub fn lookup_state_scalar_cow<'a>(
    ctx: &'a Value,
    ident: &str,
) -> Option<std::borrow::Cow<'a, str>> {
    let curr = lookup_state_value(ctx, ident)?;
    match curr {
        Value::String(s) => Some(std::borrow::Cow::Borrowed(s.as_str())),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(std::borrow::Cow::Owned(i.to_string()))
            } else if let Some(f) = n.as_f64() {
                if f.fract() == 0.0 && f.is_finite() && f.abs() < (i64::MAX as f64) {
                    Some(std::borrow::Cow::Owned((f as i64).to_string()))
                } else {
                    Some(std::borrow::Cow::Owned(
                        aether_common::number_format::js_number_to_string(f),
                    ))
                }
            } else {
                Some(std::borrow::Cow::Owned(n.to_string()))
            }
        }
        Value::Bool(b) => Some(std::borrow::Cow::Borrowed(if *b { "true" } else { "false" })),
        _ => None,
    }
}

fn append_select_path_buf(expr: &ProtoExprView<'_>, buf: &mut [u8; 128], len: &mut usize) -> bool {
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        if name.is_empty() || *len + name.len() > buf.len() {
            return false;
        }
        buf[*len..*len + name.len()].copy_from_slice(name.as_bytes());
        *len += name.len();
        return true;
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        if !append_select_path_buf(&sel.operand(), buf, len) {
            return false;
        }
        let field = sel.field().to_str().unwrap_or("");
        if *len == 0 || field.is_empty() || *len + 1 + field.len() > buf.len() {
            return false;
        }
        buf[*len] = b'.';
        *len += 1;
        buf[*len..*len + field.len()].copy_from_slice(field.as_bytes());
        *len += field.len();
        return true;
    }
    false
}

pub fn evaluate_proto_expr_value(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
) -> Option<String> {
    evaluate_proto_expr_value_with_scope(expr, state_context, None)
}

/// JavaScript's `text.slice(from, to)`: UTF-16 unit indices, negative ones counted from the
/// end, fractions truncated. A cut through a surrogate pair drops the lone half (as U+FFFD,
/// what the browser would then render).
fn js_slice_utf16(text: &str, from: f64, to: Option<f64>) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len() as f64;
    let resolve = |i: f64| -> usize {
        let i = if i.is_nan() { 0.0 } else { i.trunc() };
        (if i < 0.0 { (len + i).max(0.0) } else { i.min(len) }) as usize
    };
    let start = resolve(from);
    let end = to.map_or(units.len(), resolve);
    if end <= start {
        return String::new();
    }
    String::from_utf16_lossy(&units[start..end])
}

pub fn evaluate_proto_expr_value_with_scope(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> Option<String> {
    evaluate_proto_expr_scalar_with_scope(expr, state_context, scope_context)
        .map(EvalScalar::into_string)
}

pub fn evaluate_proto_expr_scalar_with_scope<'a>(
    expr: &ExprView<'a>,
    state_context: Option<&'a Value>,
    scope_context: Option<&ScopeContext<'a>>,
) -> Option<EvalScalar<'a>> {
    if expr.has_const_expr() {
        let c = expr.const_expr();
        if c.has_null_value() {
            return Some(EvalScalar::Null);
        }
        if c.has_string_value() {
            return Some(EvalScalar::Str(std::borrow::Cow::Borrowed(
                c.string_value().to_str().unwrap_or(""),
            )));
        }
        if c.has_int64_value() {
            return Some(EvalScalar::Int(c.int64_value()));
        }
        if c.has_uint64_value() {
            return Some(EvalScalar::Uint(c.uint64_value()));
        }
        if c.has_double_value() {
            let d = c.double_value();
            if d.fract() == 0.0 && d.is_finite() && d.abs() < (i64::MAX as f64) {
                return Some(EvalScalar::Int(d as i64));
            }
            return Some(EvalScalar::Str(std::borrow::Cow::Owned(
                aether_common::number_format::js_number_to_string(d),
            )));
        }
        if c.has_bool_value() {
            return Some(EvalScalar::Bool(c.bool_value()));
        }
    }
    if expr.has_ident_expr() || expr.has_select_expr() {
        // Fast path for `item.field`, the read nearly every list row makes:
        // the general path below would build the string "item.field" to look
        // it up. Same result: that path, given this name, finds the field in
        // the item first (the guards keep the prefix trimming and the
        // index-variable check from applying), and falls through to the rest
        // of the lookup when the item has no such field.
        if let Some(scope) = scope_context {
            if expr.has_select_expr() && !scope.item_var_name.is_empty() {
                let sel = expr.select_expr();
                let operand = sel.operand();
                if operand.has_ident_expr()
                    && operand.ident_expr().name().to_str().unwrap_or("") == scope.item_var_name
                    && !scope.item_var_name.contains('.')
                    && !scope.index_var_name.contains('.')
                    && !matches!(scope.item_var_name, "state" | "session" | "storage" | "props")
                {
                    let field = sel.field().to_str().unwrap_or("");
                    if !field.is_empty() {
                        if let Some(val) = scope.item_val.get(field) {
                            return scalar_from_scope_value(val);
                        }
                    }
                }
            }
        }
        if state_context.is_some() || scope_context.is_some() {
            let mut path_buf = [0u8; 128];
            let mut path_len = 0;
            let ident_owned;
            let ident = if expr.has_ident_expr() {
                expr.ident_expr().name().to_str().unwrap_or("")
            } else if append_select_path_buf(expr, &mut path_buf, &mut path_len) {
                std::str::from_utf8(&path_buf[..path_len]).unwrap_or("")
            } else if let Some(p) = flatten_proto_select_path(expr) {
                ident_owned = p;
                ident_owned.as_str()
            } else {
                ""
            };

            // 1. Check scoped context (e.g. repeaters) first without cloning
            if let Some(scope) = scope_context {
                if ident == scope.index_var_name {
                    return Some(EvalScalar::Uint(scope.index as u64));
                }
                if ident == scope.item_var_name {
                    return scalar_from_scope_value(scope.item_val);
                }
                let clean_ident = ident
                    .trim_start_matches("state.")
                    .trim_start_matches("session.")
                    .trim_start_matches("storage.")
                    .trim_start_matches("props.");
                if let Some(sub_prop) =
                    clean_ident.strip_prefix(scope.item_var_name).and_then(|s| s.strip_prefix('.'))
                {
                    if let Some(val) = scope.item_val.get(sub_prop) {
                        return scalar_from_scope_value(val);
                    }
                }
                if let Some(val) = scope.item_val.get(clean_ident) {
                    return scalar_from_scope_value(val);
                }
            }

            // 2. Fall back to root state_context
            if let Some(ctx) = state_context {
                if let Some(val) = lookup_state_scalar(ctx, ident) {
                    return Some(val);
                }
            }
        }
        if expr.has_select_expr() {
            let sel = expr.select_expr();
            let field = sel.field().to_str().unwrap_or("");
            if !field.is_empty() {
                if let Some(Value::Object(mut map)) =
                    proto_expr_to_json_value(&sel.operand(), state_context, scope_context)
                {
                    if let Some(val) = map.remove(field) {
                        return scalar_from_owned_value(val);
                    }
                }
            }
            return expr_derived::evaluate_derived_scalar_with_scope(
                expr,
                state_context,
                scope_context,
            );
        }
    }
    if expr.has_call_expr() || expr.has_comprehension_expr() {
        return expr_derived::evaluate_derived_scalar_with_scope(
            expr,
            state_context,
            scope_context,
        );
    }
    None
}

fn evaluate_proto_expr_number_with_scope(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> Option<f64> {
    if expr.has_const_expr() {
        let c = expr.const_expr();
        if c.has_double_value() {
            return Some(c.double_value());
        }
        if c.has_int64_value() {
            return Some(c.int64_value() as f64);
        }
        if c.has_uint64_value() {
            return Some(c.uint64_value() as f64);
        }
        if c.has_bool_value() {
            return Some(if c.bool_value() { 1.0 } else { 0.0 });
        }
        if c.has_null_value() {
            return Some(f64::NAN);
        }
        if c.has_string_value() {
            let s = c.string_value().to_str().unwrap_or("");
            if s.trim().is_empty() {
                return Some(f64::NAN);
            }
            return Some(aether_common::number_format::js_string_to_number(s));
        }
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        let args = call.args();
        if (func == "-_" || func == "neg" || func == "-") && args.len() == 1 {
            let a0 = args.get(0).unwrap();
            return evaluate_proto_expr_number_with_scope(&a0, state_context, scope_context)
                .map(|n| -n);
        }
    }
    let s = evaluate_proto_expr_value_with_scope(expr, state_context, scope_context)?;
    Some(match s.as_str() {
        "null" | "undefined" => f64::NAN,
        "false" => 0.0,
        "true" => 1.0,
        other if other.trim().is_empty() => f64::NAN,
        other => aether_common::number_format::js_string_to_number(other),
    })
}

/// Whether [`evaluate_proto_expr_json_with_scope`] evaluates `expr` exactly: it
/// is built only of maps, lists, constants and state reads (no call or
/// comprehension, which it would flatten to text).
pub fn is_json_evaluable(expr: &ExprView<'_>) -> bool {
    if expr.has_const_expr() || expr.has_ident_expr() {
        return true;
    }
    if expr.has_select_expr() {
        return flatten_proto_select_path(expr).is_some();
    }
    if expr.has_list_expr() {
        return expr.list_expr().elements().iter().all(|e| is_json_evaluable(&e));
    }
    if expr.has_struct_expr() {
        return expr.struct_expr().entries().iter().all(|e| {
            (!e.has_map_key() || is_json_evaluable(&e.map_key()))
                && e.has_value()
                && is_json_evaluable(&e.value())
        });
    }
    false
}

/// `expr`'s value as JSON: maps, lists, constants and state reads keep their
/// shape (anything else is its scalar text). For bindings whose value is
/// structured, such as `__ae_attributed`.
pub fn evaluate_proto_expr_json_with_scope(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> Option<Value> {
    proto_expr_to_json_value(expr, state_context, scope_context)
}

fn is_expr_truthy_with_scope(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
    logical: bool,
) -> bool {
    if let Some(val) = evaluate_proto_expr_scalar_with_scope(expr, state_context, scope_context) {
        return if logical { val.is_truthy_logical() } else { val.is_truthy_conditional() };
    }
    matches!(
        proto_expr_to_json_value(expr, state_context, scope_context),
        Some(Value::Array(_) | Value::Object(_))
    )
}

/// The order of two relational operands when both are texts, which
/// JavaScript compares as texts -- by UTF-16 code units, so `"2" < "10"` is
/// false -- rather than as numbers. `None` when either operand is not a text.
fn js_text_operands_order(
    left: &ExprView<'_>,
    right: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> Option<std::cmp::Ordering> {
    let Some(Value::String(l)) = proto_expr_to_json_value(left, state_context, scope_context)
    else {
        return None;
    };
    let Some(Value::String(r)) = proto_expr_to_json_value(right, state_context, scope_context)
    else {
        return None;
    };
    Some(l.encode_utf16().cmp(r.encode_utf16()))
}

/// Whether the relational operator `func` holds for operands in `order`.
fn cmp_op_holds(func: &str, order: std::cmp::Ordering) -> bool {
    match func {
        ">" | "_>_" => order.is_gt(),
        "<" | "_<_" => order.is_lt(),
        ">=" | "_>=_" => order.is_ge(),
        _ => order.is_le(),
    }
}

fn proto_expr_to_json_value(
    expr: &ExprView<'_>,
    state_context: Option<&Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> Option<Value> {
    if expr.has_comprehension_expr() {
        let comp = expr.comprehension_expr();
        let iter_var = comp.iter_var().to_str().unwrap_or("item");
        let accu_var = comp.accu_var().to_str().unwrap_or("__accu__");
        let is_ident = |e: &ProtoExprView<'_>, name: &str| {
            e.has_ident_expr() && e.ident_expr().name().to_str().ok() == Some(name)
        };
        let is_bool_const = |e: &ProtoExprView<'_>, val: bool| {
            e.has_const_expr()
                && e.const_expr().has_bool_value()
                && e.const_expr().bool_value() == val
        };
        let has_trivial_cond =
            !comp.has_loop_condition() || is_bool_const(&comp.loop_condition(), true);
        let has_trivial_result = !comp.has_result() || is_ident(&comp.result(), accu_var);
        let loop_step = comp.loop_step();
        if loop_step.has_call_expr() && has_trivial_cond && has_trivial_result {
            let call = loop_step.call_expr();
            let func = call.function().to_str().unwrap_or("");
            let args = call.args();
            if (func == "_?_:_" || func == "conditional") && args.len() == 3 {
                let a0 = args.get(0).unwrap();
                let a1 = args.get(1).unwrap();
                let a2 = args.get(2).unwrap();
                if is_filter_step(&a1, &a2, accu_var, iter_var) {
                    if let Some(Value::Array(items)) =
                        proto_expr_to_json_value(&comp.iter_range(), state_context, scope_context)
                    {
                        let mut filtered = Vec::new();
                        for (idx, item) in items.into_iter().enumerate() {
                            let child_scope = ScopeContext {
                                item_val: &item,
                                index: idx,
                                item_var_name: iter_var,
                                index_var_name: "__idx__",
                            };
                            if is_expr_truthy_with_scope(
                                &a0,
                                state_context,
                                Some(&child_scope),
                                false,
                            ) {
                                filtered.push(item);
                            }
                        }
                        return Some(Value::Array(filtered));
                    }
                }
            }
        }
    }
    if expr.has_list_expr() {
        let items = expr
            .list_expr()
            .elements()
            .iter()
            .map(|e| {
                proto_expr_to_json_value(&e, state_context, scope_context).unwrap_or(Value::Null)
            })
            .collect();
        return Some(Value::Array(items));
    }
    if expr.has_struct_expr() {
        let obj = expr.struct_expr();
        let mut map = serde_json::Map::new();
        for entry in obj.entries().iter() {
            let key = if !entry.field_key().is_empty() {
                entry.field_key().to_str().unwrap_or("").to_string()
            } else if entry.has_map_key() {
                evaluate_proto_expr_value_with_scope(&entry.map_key(), state_context, scope_context)
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if !key.is_empty() && entry.has_value() {
                if let Some(val) =
                    proto_expr_to_json_value(&entry.value(), state_context, scope_context)
                {
                    if key == "_ae_base" {
                        if let Value::Object(base_map) = val {
                            for (bk, bv) in base_map {
                                map.insert(bk, bv);
                            }
                        }
                    } else {
                        map.insert(key, val);
                    }
                }
            }
        }
        return Some(Value::Object(map));
    }
    if expr.has_const_expr() {
        let c = expr.const_expr();
        if c.has_null_value() {
            return Some(Value::Null);
        }
        if c.has_bool_value() {
            return Some(Value::Bool(c.bool_value()));
        }
        if c.has_int64_value() {
            return Some(Value::from(c.int64_value()));
        }
        if c.has_uint64_value() {
            return Some(Value::from(c.uint64_value()));
        }
        if c.has_double_value() {
            return Some(Value::from(c.double_value()));
        }
        if c.has_string_value() {
            return Some(Value::String(c.string_value().to_str().unwrap_or("").to_string()));
        }
    }
    if expr.has_ident_expr() || expr.has_select_expr() {
        let ident_owned;
        let ident = if expr.has_ident_expr() {
            expr.ident_expr().name().to_str().unwrap_or("")
        } else if let Some(p) = flatten_proto_select_path(expr) {
            ident_owned = p;
            ident_owned.as_str()
        } else {
            ""
        };
        if !ident.is_empty() {
            if let Some(scope) = scope_context {
                if ident == scope.index_var_name {
                    return Some(Value::from(scope.index));
                }
                if ident == scope.item_var_name {
                    return Some(scope.item_val.clone());
                }
                let clean_ident = ident
                    .trim_start_matches("state.")
                    .trim_start_matches("session.")
                    .trim_start_matches("storage.")
                    .trim_start_matches("props.");
                if let Some(sub_prop) =
                    clean_ident.strip_prefix(scope.item_var_name).and_then(|s| s.strip_prefix('.'))
                {
                    if let Some(val) = scope.item_val.get(sub_prop) {
                        return Some(val.clone());
                    }
                }
                if let Some(val) = scope.item_val.get(clean_ident) {
                    return Some(val.clone());
                }
            }
            if let Some(ctx) = state_context {
                if let Some(val) = lookup_state_value(ctx, ident) {
                    return Some(val.clone());
                }
            }
        } else if expr.has_select_expr() {
            let sel = expr.select_expr();
            let field = sel.field().to_str().unwrap_or("");
            if !field.is_empty() {
                if let Some(Value::Object(mut map)) =
                    proto_expr_to_json_value(&sel.operand(), state_context, scope_context)
                {
                    return map.remove(field);
                }
            }
        }
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let func = call.function().to_str().unwrap_or("");
        let args = call.args();
        let args_len = args.len();
        if func == "_[_]" && args_len == 2 {
            let a0 = args.get(0)?;
            let a1 = args.get(1)?;
            match proto_expr_to_json_value(&a0, state_context, scope_context) {
                Some(Value::Object(mut map)) => {
                    let key =
                        evaluate_proto_expr_value_with_scope(&a1, state_context, scope_context)?;
                    return map.remove(&key);
                }
                Some(Value::Array(mut arr)) => {
                    let idx =
                        evaluate_proto_expr_number_with_scope(&a1, state_context, scope_context)?;
                    if idx >= 0.0 && idx.fract() == 0.0 && (idx as usize) < arr.len() {
                        return Some(arr.swap_remove(idx as usize));
                    }
                    return None;
                }
                _ => return None,
            }
        }
        if func == "??" && args_len == 2 {
            let a0 = args.get(0)?;
            if let Some(v) = proto_expr_to_json_value(&a0, state_context, scope_context) {
                if !v.is_null() {
                    return Some(v);
                }
            }
            let a1 = args.get(1)?;
            return proto_expr_to_json_value(&a1, state_context, scope_context);
        }
        if (func == "conditional" || func == "_?_:_") && args_len == 3 {
            let a0 = args.get(0).unwrap();
            let branch = if is_expr_truthy_with_scope(&a0, state_context, scope_context, false) {
                args.get(1).unwrap()
            } else {
                args.get(2).unwrap()
            };
            return proto_expr_to_json_value(&branch, state_context, scope_context);
        }
        if (func == "||" || func == "_||_") && args_len == 2 {
            let a0 = args.get(0).unwrap();
            if is_expr_truthy_with_scope(&a0, state_context, scope_context, true) {
                return proto_expr_to_json_value(&a0, state_context, scope_context);
            }
            let a1 = args.get(1).unwrap();
            return proto_expr_to_json_value(&a1, state_context, scope_context);
        }
        if (func == "&&" || func == "_&&_") && args_len == 2 {
            let a0 = args.get(0).unwrap();
            if !is_expr_truthy_with_scope(&a0, state_context, scope_context, true) {
                return proto_expr_to_json_value(&a0, state_context, scope_context);
            }
            let a1 = args.get(1).unwrap();
            return proto_expr_to_json_value(&a1, state_context, scope_context);
        }
        if (func == "-_" || func == "neg" || func == "-") && args_len == 1 {
            if let Some(n) =
                evaluate_proto_expr_number_with_scope(&args.get(0)?, state_context, scope_context)
            {
                return serde_json::Number::from_f64(-n).map(Value::Number);
            }
        }
    }
    evaluate_proto_expr_value_with_scope(expr, state_context, scope_context).map(Value::String)
}

#[path = "expr_actions.rs"]
mod expr_actions;
#[path = "expr_bindings.rs"]
mod expr_bindings;
#[path = "expr_compiled.rs"]
mod expr_compiled;
#[path = "expr_derived.rs"]
mod expr_derived;
#[path = "expr_js.rs"]
mod expr_js;
#[cfg(test)]
#[path = "expr_tests.rs"]
mod tests;

pub use expr_actions::*;
pub use expr_bindings::*;
pub use expr_compiled::*;
pub use expr_derived::*;
pub use expr_js::*;
