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

use std::collections::{BTreeMap, HashMap};

use expr_rust_proto::ExprView;
use serde_json::Value;

const MAX_DERIVED_EVAL_DEPTH: usize = 128;
const MAX_COMPREHENSION_ITERS: usize = 10_000;

#[derive(Clone, Debug, PartialEq)]
enum DerivedVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<DerivedVal>),
    Obj(BTreeMap<String, DerivedVal>),
}

impl DerivedVal {
    fn from_json(v: &Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(*b),
            Value::Number(n) => Self::Num(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => Self::Str(s.clone()),
            Value::Array(items) => Self::Arr(items.iter().map(Self::from_json).collect()),
            Value::Object(map) => {
                let mut out = BTreeMap::new();
                for (k, val) in map {
                    out.insert(k.clone(), Self::from_json(val));
                }
                Self::Obj(out)
            }
        }
    }

    fn into_json(self) -> Option<Value> {
        match self {
            Self::Null => Some(Value::Null),
            Self::Bool(b) => Some(Value::Bool(b)),
            Self::Num(n) => {
                if !n.is_finite() {
                    return None;
                }
                let normalized = if n == 0.0 { 0.0 } else { n };
                if normalized.fract() == 0.0
                    && (-9_007_199_254_740_991.0..=9_007_199_254_740_991.0).contains(&normalized)
                {
                    Some(Value::Number((normalized as i64).into()))
                } else {
                    serde_json::Number::from_f64(normalized).map(Value::Number)
                }
            }
            Self::Str(s) => Some(Value::String(s)),
            Self::Arr(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(item.into_json().unwrap_or(Value::Null));
                }
                Some(Value::Array(out))
            }
            Self::Obj(map) => {
                let mut out = serde_json::Map::with_capacity(map.len());
                for (k, v) in map {
                    if let Some(jv) = v.into_json() {
                        out.insert(k, jv);
                    } else {
                        out.insert(k, Value::Null);
                    }
                }
                Some(Value::Object(out))
            }
        }
    }

    fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Num(n) => *n != 0.0 && !n.is_nan(),
            Self::Str(s) => !s.is_empty(),
            Self::Arr(_) | Self::Obj(_) => true,
        }
    }

    fn to_number(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Num(n) => *n,
            Self::Str(s) => aether_common::number_format::js_string_to_number(s),
            Self::Arr(items) => match items.as_slice() {
                [] => 0.0,
                [single] => {
                    aether_common::number_format::js_string_to_number(&single.to_js_string())
                }
                _ => f64::NAN,
            },
            Self::Obj(_) => f64::NAN,
        }
    }

    fn to_js_string(&self) -> String {
        match self {
            Self::Null => "null".to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Num(n) => aether_common::number_format::js_number_to_string(*n),
            Self::Str(s) => s.clone(),
            Self::Arr(items) => items
                .iter()
                .map(|v| match v {
                    Self::Null => String::new(),
                    other => other.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            Self::Obj(_) => "[object Object]".to_string(),
        }
    }

    fn get_field(&self, field: &str) -> DerivedVal {
        match self {
            Self::Obj(map) => map.get(field).cloned().unwrap_or(Self::Null),
            Self::Arr(items) => {
                if field == "length" {
                    Self::Num(items.len() as f64)
                } else if let Ok(idx) = field.parse::<usize>() {
                    items.get(idx).cloned().unwrap_or(Self::Null)
                } else {
                    Self::Null
                }
            }
            Self::Str(s) => {
                if field == "length" {
                    Self::Num(s.encode_utf16().count() as f64)
                } else if let Ok(idx) = field.parse::<usize>() {
                    s.encode_utf16()
                        .nth(idx)
                        .map(|u| Self::Str(String::from_utf16_lossy(&[u])))
                        .unwrap_or(Self::Null)
                } else {
                    Self::Null
                }
            }
            _ => Self::Null,
        }
    }

    fn strict_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Num(a), Self::Num(b)) => a == b,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::Arr(a), Self::Arr(b)) => a == b,
            (Self::Obj(a), Self::Obj(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
struct EvalEnv<'a, 's> {
    state_context: Option<&'a Value>,
    scope_context: Option<&'s super::ScopeContext<'a>>,
    allow_missing_state: bool,
    is_ssr_scalar: bool,
}

/// Evaluates a screen-level `UIScreen.derived_bindings` CEL `Expr` against `state_context`
/// during SSR, returning a typed JSON `Value` (`Number`, `Bool`, `String`, `Array`, `Object`,
/// or `Null`) so both `SinglePassVisitor` HTML bindings and `<script id="__aether_state">`
/// observe the exact initial derived state on first paint.
pub fn evaluate_derived_proto_expr_json(
    expr: &ExprView<'_>,
    state_context: &Value,
) -> Option<Value> {
    let locals = HashMap::new();
    let env = EvalEnv {
        state_context: Some(state_context),
        scope_context: None,
        allow_missing_state: true,
        is_ssr_scalar: false,
    };
    eval_derived(expr, &env, &locals, 0)?.into_json()
}

/// Evaluates an expression against optional `state_context` and `scope_context` with full JS
/// coercion, array/object/comprehension semantics, and built-in vocabulary functions, returning
/// `Some(EvalScalar)` when the top-level result is a non-null scalar (`Bool`, `Num`, `Str`).
pub fn evaluate_derived_scalar_with_scope<'a>(
    expr: &ExprView<'a>,
    state_context: Option<&'a Value>,
    scope_context: Option<&super::ScopeContext<'a>>,
) -> Option<super::EvalScalar<'a>> {
    let locals = HashMap::new();
    let env = EvalEnv {
        state_context,
        scope_context,
        allow_missing_state: state_context.is_some() || scope_context.is_some(),
        is_ssr_scalar: true,
    };
    match eval_derived(expr, &env, &locals, 0)? {
        DerivedVal::Null | DerivedVal::Arr(_) | DerivedVal::Obj(_) => None,
        DerivedVal::Bool(b) => Some(super::EvalScalar::Bool(b)),
        DerivedVal::Str(s) => Some(super::EvalScalar::Str(std::borrow::Cow::Owned(s))),
        DerivedVal::Num(n) => {
            if n.fract() == 0.0
                && n.is_finite()
                && (i64::MIN as f64..=(i64::MAX as f64)).contains(&n)
                && n.abs() < 1e21
            {
                Some(super::EvalScalar::Int(n as i64))
            } else {
                Some(super::EvalScalar::Str(std::borrow::Cow::Owned(
                    aether_common::number_format::js_number_to_string(n),
                )))
            }
        }
    }
}

/// Evaluates all `screen.derived_bindings()` in topological order into `state_val`, keeping an
/// in-memory `DerivedVal` overlay across steps so non-JSON-finite intermediates (`NaN`,
/// `±Infinity`) propagate accurately to downstream derived bindings before serializing finite
/// results into `state_val`.
pub fn evaluate_screen_derived_bindings_into_state(
    screen: &layout_rust_proto::UIScreenView<'_>,
    state_val: &mut Value,
) {
    let mut overlay: HashMap<String, DerivedVal> = HashMap::new();
    for db in screen.derived_bindings().iter() {
        let Ok(key) = db.key().to_str() else { continue };
        if key.is_empty() || !db.has_expr() {
            continue;
        }
        let env = EvalEnv {
            state_context: Some(state_val),
            scope_context: None,
            allow_missing_state: true,
            is_ssr_scalar: false,
        };
        if let Some(val) = eval_derived(&db.expr(), &env, &overlay, 0) {
            if let Some(jv) = val.clone().into_json() {
                if let Value::Object(ref mut map) = state_val {
                    map.insert(key.to_string(), jv);
                }
            }
            overlay.insert(key.to_string(), val);
        }
    }
}

fn resolve_ident(
    name: &str,
    env: &EvalEnv<'_, '_>,
    locals: &HashMap<String, DerivedVal>,
) -> Option<DerivedVal> {
    match name {
        "Infinity" => return Some(DerivedVal::Num(f64::INFINITY)),
        "NaN" => return Some(DerivedVal::Num(f64::NAN)),
        "undefined" => return Some(DerivedVal::Null),
        _ => {}
    }
    let clean_cow: std::borrow::Cow<'_, str> =
        if matches!(name, "Platform.OS" | "Aether.Platform.OS") {
            std::borrow::Cow::Borrowed("sys.platform")
        } else if let Some(env_field) = name.strip_prefix("Aether.sys.") {
            std::borrow::Cow::Owned(format!("sys.{env_field}"))
        } else {
            std::borrow::Cow::Borrowed(
                name.strip_prefix("Aether.state.")
                    .or_else(|| name.strip_prefix("state."))
                    .or_else(|| name.strip_prefix("session."))
                    .or_else(|| name.strip_prefix("storage."))
                    .or_else(|| name.strip_prefix("props."))
                    .unwrap_or(name),
            )
        };
    let clean = clean_cow.as_ref();
    if let Some(v) = locals.get(name).or_else(|| locals.get(clean)) {
        return Some(v.clone());
    }
    if let Some((head, rest)) = clean.split_once('.') {
        if let Some(base) = locals.get(head) {
            let mut cur = base.clone();
            for seg in rest.split('.') {
                cur = cur.get_field(seg);
            }
            return Some(cur);
        }
    }
    if let Some(scope) = env.scope_context {
        if name == scope.index_var_name || clean == scope.index_var_name {
            return Some(DerivedVal::Num(scope.index as f64));
        }
        if name == scope.item_var_name || clean == scope.item_var_name {
            return Some(DerivedVal::from_json(scope.item_val));
        }
        if let Some(sub_prop) =
            clean.strip_prefix(scope.item_var_name).and_then(|s| s.strip_prefix('.'))
        {
            if let Some(val) = scope.item_val.get(sub_prop) {
                return Some(DerivedVal::from_json(val));
            }
            let mut cur = DerivedVal::from_json(scope.item_val);
            for seg in sub_prop.split('.') {
                cur = cur.get_field(seg);
            }
            return Some(cur);
        }
        if let Some(val) = scope.item_val.get(clean) {
            return Some(DerivedVal::from_json(val));
        }
    }
    if let Some(ctx) = env.state_context {
        if let Some(v) =
            super::lookup_state_value(ctx, name).or_else(|| super::lookup_state_value(ctx, clean))
        {
            return Some(DerivedVal::from_json(v));
        }
        if let Some((head, rest)) = clean.split_once('.') {
            if let Some(base) = super::lookup_state_value(ctx, head) {
                let mut cur = DerivedVal::from_json(base);
                for seg in rest.split('.') {
                    cur = cur.get_field(seg);
                }
                return Some(cur);
            }
        }
    }
    if env.allow_missing_state {
        if env.is_ssr_scalar
            && env.scope_context.is_none()
            && (clean == "item" || clean.starts_with("item."))
        {
            Some(DerivedVal::Str(String::new()))
        } else {
            Some(DerivedVal::Null)
        }
    } else {
        None
    }
}

fn eval_derived(
    expr: &ExprView<'_>,
    env: &EvalEnv<'_, '_>,
    locals: &HashMap<String, DerivedVal>,
    depth: usize,
) -> Option<DerivedVal> {
    if depth > MAX_DERIVED_EVAL_DEPTH {
        return None;
    }
    if expr.has_const_expr() {
        let c = expr.const_expr();
        if c.has_null_value() {
            return Some(DerivedVal::Null);
        }
        if c.has_bool_value() {
            return Some(DerivedVal::Bool(c.bool_value()));
        }
        if c.has_int64_value() {
            return Some(DerivedVal::Num(c.int64_value() as f64));
        }
        if c.has_uint64_value() {
            return Some(DerivedVal::Num(c.uint64_value() as f64));
        }
        if c.has_double_value() {
            return Some(DerivedVal::Num(c.double_value()));
        }
        if c.has_string_value() {
            return Some(DerivedVal::Str(c.string_value().to_str().ok()?.to_string()));
        }
        return Some(DerivedVal::Null);
    }

    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().ok()?;
        return resolve_ident(name, env, locals);
    }

    if expr.has_select_expr() {
        let sel = expr.select_expr();
        let field = sel.field().to_str().ok()?;
        if sel.test_only() {
            let target = eval_derived(&sel.operand(), env, locals, depth + 1)?;
            let present = match target {
                DerivedVal::Obj(map) => map.get(field).is_some_and(|v| *v != DerivedVal::Null),
                _ => false,
            };
            return Some(DerivedVal::Bool(present));
        }
        if let Some(full_path) = try_flatten_select_path(expr) {
            let root_seg = full_path.split('.').next().unwrap_or("");
            let shadowed_in_locals = locals.contains_key(root_seg);
            let shadowed_in_scope = env
                .scope_context
                .is_some_and(|sc| root_seg == sc.item_var_name || root_seg == sc.index_var_name);
            if !shadowed_in_locals && !shadowed_in_scope {
                if let Some(ctx) = env.state_context {
                    if let Some(v) = super::lookup_state_value(ctx, &full_path) {
                        return Some(DerivedVal::from_json(v));
                    }
                }
            }
        }
        let target = eval_derived(&sel.operand(), env, locals, depth + 1)?;
        return Some(target.get_field(field));
    }

    if expr.has_list_expr() {
        let elems = expr.list_expr().elements();
        let mut out = Vec::with_capacity(elems.len());
        for e in elems.iter() {
            out.push(eval_derived(&e, env, locals, depth + 1)?);
        }
        return Some(DerivedVal::Arr(out));
    }

    if expr.has_struct_expr() {
        let st = expr.struct_expr();
        let mut out = BTreeMap::new();
        for entry in st.entries().iter() {
            let key = if !entry.field_key().is_empty() {
                entry.field_key().to_str().ok()?.to_string()
            } else if entry.has_map_key() {
                eval_derived(&entry.map_key(), env, locals, depth + 1)?.to_js_string()
            } else {
                continue;
            };
            if !entry.has_value() {
                continue;
            }
            let val = eval_derived(&entry.value(), env, locals, depth + 1)?;
            if key == "_ae_base" {
                if let DerivedVal::Obj(base_map) = val {
                    for (bk, bv) in base_map {
                        out.insert(bk, bv);
                    }
                }
            } else {
                out.insert(key, val);
            }
        }
        return Some(DerivedVal::Obj(out));
    }

    if expr.has_comprehension_expr() {
        let comp = expr.comprehension_expr();
        let iter_var = comp.iter_var().to_str().ok()?;
        let accu_var = comp.accu_var().to_str().ok()?;
        let range = eval_derived(&comp.iter_range(), env, locals, depth + 1)?;
        let items: Vec<DerivedVal> = match range {
            DerivedVal::Arr(v) => v,
            DerivedVal::Str(s) => {
                s.encode_utf16().map(|u| DerivedVal::Str(String::from_utf16_lossy(&[u]))).collect()
            }
            DerivedVal::Obj(m) => m.keys().cloned().map(DerivedVal::Str).collect(),
            DerivedVal::Null => Vec::new(),
            _ => return None,
        };
        if items.len() > MAX_COMPREHENSION_ITERS {
            return None;
        }
        let idx_var = format!("_idx_{iter_var}");
        let mut child_locals = locals.clone();
        let is_unseeded_reduce = comp.accu_init().has_ident_expr()
            && comp.accu_init().ident_expr().name().to_str().ok() == Some("_ae_init");
        let (mut accu, start_idx) = if is_unseeded_reduce {
            let first = items.first()?.clone();
            (first, 1usize)
        } else {
            (eval_derived(&comp.accu_init(), env, &child_locals, depth + 1)?, 0usize)
        };
        child_locals.insert(accu_var.to_string(), accu.clone());
        for (idx, item) in items.into_iter().enumerate().skip(start_idx) {
            child_locals.insert(iter_var.to_string(), item);
            child_locals.insert(idx_var.clone(), DerivedVal::Num(idx as f64));
            if comp.has_loop_condition() {
                let cond = eval_derived(&comp.loop_condition(), env, &child_locals, depth + 1)?;
                if !cond.is_truthy() {
                    break;
                }
            }
            accu = eval_derived(&comp.loop_step(), env, &child_locals, depth + 1)?;
            child_locals.insert(accu_var.to_string(), accu.clone());
        }
        child_locals.remove(iter_var);
        child_locals.remove(&idx_var);
        if comp.has_result() {
            return eval_derived(&comp.result(), env, &child_locals, depth + 1);
        }
        return Some(accu);
    }

    if expr.has_call_expr() {
        return eval_derived_call(expr, env, locals, depth + 1);
    }

    None
}

fn try_flatten_select_path(expr: &ExprView<'_>) -> Option<String> {
    if expr.has_ident_expr() {
        return expr.ident_expr().name().to_str().ok().map(str::to_string);
    }
    if expr.has_select_expr() {
        let sel = expr.select_expr();
        if sel.test_only() {
            return None;
        }
        let base = try_flatten_select_path(&sel.operand())?;
        let field = sel.field().to_str().ok()?;
        return Some(format!("{base}.{field}"));
    }
    None
}

fn resolve_index(len: usize, raw: f64) -> usize {
    if raw.is_nan() || raw == 0.0 {
        return 0;
    }
    if raw == f64::INFINITY {
        return len;
    }
    if raw == f64::NEG_INFINITY {
        return 0;
    }
    let t = raw.trunc() as isize;
    if t < 0 {
        (len as isize + t).max(0) as usize
    } else {
        (t as usize).min(len)
    }
}

fn eval_derived_call(
    expr: &ExprView<'_>,
    env: &EvalEnv<'_, '_>,
    locals: &HashMap<String, DerivedVal>,
    depth: usize,
) -> Option<DerivedVal> {
    let call = expr.call_expr();
    let func = call.function().to_str().ok()?;
    let args = call.args();
    let args_len = args.len();

    // Short-circuiting operators first.
    if !call.has_target() {
        if (func == "_?_:_" || func == "conditional") && args_len == 3 {
            let cond = eval_derived(&args.get(0)?, env, locals, depth)?;
            let branch = if cond.is_truthy() { args.get(1)? } else { args.get(2)? };
            return eval_derived(&branch, env, locals, depth);
        }
        if (func == "_&&_" || func == "&&") && args_len == 2 {
            let lhs = eval_derived(&args.get(0)?, env, locals, depth)?;
            if !lhs.is_truthy() {
                return Some(lhs);
            }
            return eval_derived(&args.get(1)?, env, locals, depth);
        }
        if (func == "_||_" || func == "||") && args_len == 2 {
            let lhs = eval_derived(&args.get(0)?, env, locals, depth)?;
            if lhs.is_truthy() {
                return Some(lhs);
            }
            return eval_derived(&args.get(1)?, env, locals, depth);
        }
        if func == "??" && args_len == 2 {
            let lhs = eval_derived(&args.get(0)?, env, locals, depth)?;
            if lhs != DerivedVal::Null {
                return Some(lhs);
            }
            return eval_derived(&args.get(1)?, env, locals, depth);
        }
    }

    let is_namespace_target = call.has_target()
        && call.target().has_ident_expr()
        && call.target().ident_expr().name().to_str().is_ok_and(|n| {
            matches!(n, "Math" | "Date" | "Number" | "Array" | "Aether") && !locals.contains_key(n)
        });
    let target_val = if call.has_target() && !is_namespace_target {
        Some(eval_derived(&call.target(), env, locals, depth)?)
    } else {
        None
    };
    let mut eval_args = Vec::with_capacity(args_len);
    for a in args.iter() {
        eval_args.push(eval_derived(&a, env, locals, depth)?);
    }

    // Receiver + args combined list for functions that lower either as `target.fn(a)` or
    // `fn(target, a)`.
    let with_target = |target: &Option<DerivedVal>, args: &[DerivedVal]| -> Vec<DerivedVal> {
        let mut all = Vec::with_capacity(args.len() + usize::from(target.is_some()));
        if let Some(t) = target {
            all.push(t.clone());
        }
        all.extend_from_slice(args);
        all
    };

    match func {
        "!_" | "!" if target_val.is_none() && eval_args.len() == 1 => {
            Some(DerivedVal::Bool(!eval_args[0].is_truthy()))
        }
        "-_" | "neg" if target_val.is_none() && eval_args.len() == 1 => {
            Some(DerivedVal::Num(-eval_args[0].to_number()))
        }
        "_+_" | "+" if target_val.is_none() && eval_args.len() == 2 => {
            let (a, b) = (&eval_args[0], &eval_args[1]);
            if let (DerivedVal::Arr(la), DerivedVal::Arr(lb)) = (a, b) {
                let mut out = Vec::with_capacity(la.len() + lb.len());
                out.extend_from_slice(la);
                out.extend_from_slice(lb);
                return Some(DerivedVal::Arr(out));
            }
            let is_text = |v: &DerivedVal| {
                matches!(v, DerivedVal::Str(_) | DerivedVal::Arr(_) | DerivedVal::Obj(_))
            };
            if is_text(a) || is_text(b) {
                return Some(DerivedVal::Str(format!("{}{}", a.to_js_string(), b.to_js_string())));
            }
            Some(DerivedVal::Num(a.to_number() + b.to_number()))
        }
        "_-_" | "-" if target_val.is_none() && eval_args.len() == 2 => {
            Some(DerivedVal::Num(eval_args[0].to_number() - eval_args[1].to_number()))
        }
        "_*_" | "*" if target_val.is_none() && eval_args.len() == 2 => {
            Some(DerivedVal::Num(eval_args[0].to_number() * eval_args[1].to_number()))
        }
        "_/_" | "/" if target_val.is_none() && eval_args.len() == 2 => {
            Some(DerivedVal::Num(eval_args[0].to_number() / eval_args[1].to_number()))
        }
        "_%_" | "%" if target_val.is_none() && eval_args.len() == 2 => {
            Some(DerivedVal::Num(eval_args[0].to_number() % eval_args[1].to_number()))
        }
        "_**_" | "**" if target_val.is_none() && eval_args.len() == 2 => {
            Some(DerivedVal::Num(eval_args[0].to_number().powf(eval_args[1].to_number())))
        }
        "_==_" | "==" | "===" | "_!=_" | "!=" | "!=="
            if target_val.is_none() && eval_args.len() == 2 =>
        {
            let is_eq = matches!(func, "_==_" | "==" | "===");
            let is_plat_ident = |e: &ExprView<'_>| {
                e.has_ident_expr()
                    && matches!(
                        e.ident_expr().name().to_str(),
                        Ok("sys.platform"
                            | "Platform.OS"
                            | "Aether.Platform.OS"
                            | "Aether.sys.platform"
                            | "state.sys.platform")
                    )
            };
            let mut left = eval_args[0].clone();
            let mut right = eval_args[1].clone();
            if args.get(0).is_some_and(|a0| is_plat_ident(&a0)) {
                if let DerivedVal::Num(code) = right {
                    if code.fract() == 0.0 && code.is_finite() {
                        if let Some(s) = aether_style_kv::platform_code_to_str(code as i64) {
                            right = DerivedVal::Str(s.to_string());
                        }
                    }
                }
                if let DerivedVal::Str(ref s) = left {
                    if let Some(p) = aether_style_kv::parse_platform_enum(s) {
                        left =
                            DerivedVal::Str(aether_style_kv::platform_enum_to_str(p).to_string());
                    }
                }
            } else if args.get(1).is_some_and(|a1| is_plat_ident(&a1)) {
                if let DerivedVal::Num(code) = left {
                    if code.fract() == 0.0 && code.is_finite() {
                        if let Some(s) = aether_style_kv::platform_code_to_str(code as i64) {
                            left = DerivedVal::Str(s.to_string());
                        }
                    }
                }
                if let DerivedVal::Str(ref s) = right {
                    if let Some(p) = aether_style_kv::parse_platform_enum(s) {
                        right =
                            DerivedVal::Str(aether_style_kv::platform_enum_to_str(p).to_string());
                    }
                }
            }
            let eq = left.strict_eq(&right);
            Some(DerivedVal::Bool(if is_eq { eq } else { !eq }))
        }
        "_<_" | "<" | "_<=_" | "<=" | "_>_" | ">" | "_>=_" | ">="
            if target_val.is_none() && eval_args.len() == 2 =>
        {
            let cmp = match (&eval_args[0], &eval_args[1]) {
                (DerivedVal::Str(a), DerivedVal::Str(b)) => {
                    Some(a.encode_utf16().cmp(b.encode_utf16()))
                }
                (a, b) => a.to_number().partial_cmp(&b.to_number()),
            };
            let res = match func {
                "_<_" | "<" => cmp == Some(std::cmp::Ordering::Less),
                "_<=_" | "<=" => {
                    matches!(cmp, Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal))
                }
                "_>_" | ">" => cmp == Some(std::cmp::Ordering::Greater),
                "_>=_" | ">=" => {
                    matches!(cmp, Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal))
                }
                _ => false,
            };
            Some(DerivedVal::Bool(res))
        }
        "_[_]" if target_val.is_none() && eval_args.len() == 2 => {
            let (base, key) = (&eval_args[0], &eval_args[1]);
            match base {
                DerivedVal::Arr(items) => {
                    let n = key.to_number();
                    if n.is_finite() && n >= 0.0 && n.fract() == 0.0 {
                        Some(items.get(n as usize).cloned().unwrap_or(DerivedVal::Null))
                    } else {
                        Some(DerivedVal::Null)
                    }
                }
                DerivedVal::Obj(map) => {
                    let k = key.to_js_string();
                    Some(map.get(&k).cloned().unwrap_or(DerivedVal::Null))
                }
                DerivedVal::Str(s) => {
                    let n = key.to_number();
                    if n.is_finite() && n >= 0.0 && n.fract() == 0.0 {
                        Some(
                            s.encode_utf16()
                                .nth(n as usize)
                                .map(|u| DerivedVal::Str(String::from_utf16_lossy(&[u])))
                                .unwrap_or(DerivedVal::Null),
                        )
                    } else {
                        Some(DerivedVal::Null)
                    }
                }
                _ => Some(DerivedVal::Null),
            }
        }
        "@in" | "_in_" if target_val.is_none() && eval_args.len() == 2 => {
            let (needle, hay) = (&eval_args[0], &eval_args[1]);
            let found = match hay {
                DerivedVal::Arr(items) => items.iter().any(|x| x.strict_eq(needle)),
                DerivedVal::Obj(map) => map.contains_key(&needle.to_js_string()),
                DerivedVal::Str(s) => s.contains(&needle.to_js_string()),
                _ => false,
            };
            Some(DerivedVal::Bool(found))
        }
        "size" | "length" => {
            let all = with_target(&target_val, &eval_args);
            let v = all.first()?;
            let len = match v {
                DerivedVal::Str(s) => s.encode_utf16().count(),
                DerivedVal::Arr(a) => a.len(),
                _ => 0,
            };
            Some(DerivedVal::Num(len as f64))
        }
        "Number" | "double" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Num(eval_args[0].to_number()))
        }
        "parseFloat" if eval_args.len() == 1 && target_val.is_none() => {
            let s = eval_args[0].to_js_string();
            let trimmed = s.trim_start();
            // Extract longest valid float prefix like JS `parseFloat`.
            let end = trimmed
                .char_indices()
                .take_while(|&(i, c)| {
                    c.is_ascii_digit()
                        || c == '.'
                        || ((c == '+' || c == '-') && i == 0)
                        || matches!(c, 'e' | 'E')
                        || ((c == '+' || c == '-')
                            && trimmed
                                .as_bytes()
                                .get(i.wrapping_sub(1))
                                .is_some_and(|p| matches!(*p, b'e' | b'E')))
                })
                .map(|(i, c)| i + c.len_utf8())
                .last()
                .unwrap_or(0);
            let parsed = trimmed[..end].parse::<f64>().unwrap_or(f64::NAN);
            Some(DerivedVal::Num(parsed))
        }
        "parseInt" | "int"
            if target_val.is_none() && (eval_args.len() == 1 || eval_args.len() == 2) =>
        {
            let s = eval_args[0].to_js_string();
            let radix = eval_args.get(1).and_then(|r| match r {
                DerivedVal::Null => None,
                other => Some(other.to_number()),
            });
            Some(DerivedVal::Num(aether_common::number_format::js_parse_int(&s, radix)))
        }
        "String" | "string" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Str(eval_args[0].to_js_string()))
        }
        "Boolean" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(eval_args[0].is_truthy()))
        }
        "isNaN" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(eval_args[0].to_number().is_nan()))
        }
        "Number.isNaN" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(matches!(eval_args[0], DerivedVal::Num(n) if n.is_nan())))
        }
        "isFinite" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(eval_args[0].to_number().is_finite()))
        }
        "Number.isFinite" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(matches!(eval_args[0], DerivedVal::Num(n) if n.is_finite())))
        }
        "Number.isInteger" | "isInteger" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(
                matches!(eval_args[0], DerivedVal::Num(n) if n.is_finite() && n.fract() == 0.0),
            ))
        }
        "Number.isSafeInteger" | "isSafeInteger"
            if eval_args.len() == 1 && target_val.is_none() =>
        {
            Some(DerivedVal::Bool(matches!(
                eval_args[0],
                DerivedVal::Num(n)
                    if n.is_finite() && n.fract() == 0.0 && n.abs() <= 9007199254740991.0
            )))
        }
        "isArray" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Bool(matches!(eval_args[0], DerivedVal::Arr(_))))
        }
        "stateValue" if target_val.is_none() && eval_args.len() == 1 => {
            let key = match &eval_args[0] {
                DerivedVal::Null => return Some(DerivedVal::Null),
                other => other.to_js_string(),
            };
            if key.is_empty() {
                return Some(DerivedVal::Null);
            }
            resolve_ident(&key, env, locals)
        }
        "encodeURIComponent" if target_val.is_none() && eval_args.len() == 1 => {
            Some(DerivedVal::Str(super::encode_uri_component(&eval_args[0].to_js_string())))
        }
        "abs" | "floor" | "ceil" | "round" | "trunc" | "sign" | "sqrt" | "cbrt" | "sin" | "cos"
        | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "exp" | "expm1" | "log"
        | "ln" | "log2" | "log10" | "log1p" | "fround" | "clz32" | "degToRad" | "radToDeg"
            if target_val.is_none() && eval_args.len() == 1 =>
        {
            let v = eval_args[0].to_number();
            let out = match func {
                "abs" => v.abs(),
                "floor" => v.floor(),
                "ceil" => v.ceil(),
                "round" => {
                    if !v.is_finite() || v == 0.0 {
                        v
                    } else {
                        let fl = v.floor();
                        if v - fl >= 0.5 {
                            fl + 1.0
                        } else {
                            fl
                        }
                    }
                }
                "trunc" => v.trunc(),
                "sign" => {
                    if v.is_nan() || v == 0.0 {
                        v
                    } else if v > 0.0 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                "sqrt" => v.sqrt(),
                "cbrt" => v.cbrt(),
                "sin" => v.sin(),
                "cos" => v.cos(),
                "tan" => v.tan(),
                "asin" => v.asin(),
                "acos" => v.acos(),
                "atan" => v.atan(),
                "sinh" => v.sinh(),
                "cosh" => v.cosh(),
                "tanh" => v.tanh(),
                "exp" => v.exp(),
                "expm1" => v.exp_m1(),
                "log" | "ln" => v.ln(),
                "log2" => v.log2(),
                "log10" => v.log10(),
                "log1p" => v.ln_1p(),
                "fround" => (v as f32) as f64,
                "clz32" => {
                    let u = if v.is_finite() { (v.trunc() as i64 as i32) as u32 } else { 0 };
                    u.leading_zeros() as f64
                }
                "degToRad" => v.to_radians(),
                "radToDeg" => v.to_degrees(),
                _ => unreachable!(),
            };
            Some(DerivedVal::Num(out))
        }
        "clamp" | "lerp" | "smoothstep" if target_val.is_none() && eval_args.len() == 3 => {
            let a = eval_args[0].to_number();
            let b = eval_args[1].to_number();
            let c = eval_args[2].to_number();
            let out = match func {
                "clamp" => a.clamp(b, c),
                "lerp" => a + (b - a) * c,
                "smoothstep" => {
                    let span = b - a;
                    let t = if span.abs() < 1e-12 { 0.0 } else { ((c - a) / span).clamp(0.0, 1.0) };
                    t * t * (3.0 - 2.0 * t)
                }
                _ => unreachable!(),
            };
            Some(DerivedVal::Num(out))
        }
        "pow" | "atan2" | "imul" if target_val.is_none() && eval_args.len() == 2 => {
            let a = eval_args[0].to_number();
            let b = eval_args[1].to_number();
            let out = match func {
                "pow" => a.powf(b),
                "atan2" => a.atan2(b),
                "imul" => {
                    let ia = if a.is_finite() { a.trunc() as i64 as i32 } else { 0 };
                    let ib = if b.is_finite() { b.trunc() as i64 as i32 } else { 0 };
                    ia.wrapping_mul(ib) as f64
                }
                _ => unreachable!(),
            };
            Some(DerivedVal::Num(out))
        }
        "hypot" if target_val.is_none() => {
            let mut sum = 0.0f64;
            let mut saw_nan = false;
            for arg in &eval_args {
                let mut visit = |n: f64| -> bool {
                    if n.is_infinite() {
                        return true;
                    }
                    if n.is_nan() {
                        saw_nan = true;
                    } else {
                        sum += n * n;
                    }
                    false
                };
                match arg {
                    DerivedVal::Arr(items) => {
                        for item in items {
                            if visit(item.to_number()) {
                                return Some(DerivedVal::Num(f64::INFINITY));
                            }
                        }
                    }
                    other => {
                        if visit(other.to_number()) {
                            return Some(DerivedVal::Num(f64::INFINITY));
                        }
                    }
                }
            }
            Some(DerivedVal::Num(if saw_nan { f64::NAN } else { sum.sqrt() }))
        }
        "min" | "max" if target_val.is_none() => {
            let is_min = func == "min";
            let mut acc = if is_min { f64::INFINITY } else { f64::NEG_INFINITY };
            let mut visit = |n: f64| -> bool {
                if n.is_nan() {
                    return false;
                }
                if is_min {
                    if n < acc {
                        acc = n;
                    }
                } else if n > acc {
                    acc = n;
                }
                true
            };
            for arg in &eval_args {
                match arg {
                    DerivedVal::Arr(items) => {
                        for item in items {
                            if !visit(item.to_number()) {
                                return Some(DerivedVal::Num(f64::NAN));
                            }
                        }
                    }
                    other => {
                        if !visit(other.to_number()) {
                            return Some(DerivedVal::Num(f64::NAN));
                        }
                    }
                }
            }
            Some(DerivedVal::Num(acc))
        }
        "toFixed" | "to_fixed" => {
            let all = with_target(&target_val, &eval_args);
            let n = all.first()?.to_number();
            if !n.is_finite() {
                return Some(DerivedVal::Str(DerivedVal::Num(n).to_js_string()));
            }
            let digits_opt = all.get(1).map(|d| d.to_number());
            Some(DerivedVal::Str(aether_common::number_format::format_to_fixed(n, digits_opt)))
        }
        "toExponential" | "to_exponential" => {
            let all = with_target(&target_val, &eval_args);
            let n = all.first()?.to_number();
            let digits_opt = all.get(1).and_then(|d| match d {
                DerivedVal::Null => None,
                other => Some(other.to_number()),
            });
            Some(DerivedVal::Str(aether_common::number_format::format_to_exponential(
                n, digits_opt,
            )))
        }
        "toPrecision" | "to_precision" => {
            let all = with_target(&target_val, &eval_args);
            let n = all.first()?.to_number();
            let precision_opt = all.get(1).and_then(|p| match p {
                DerivedVal::Null => None,
                other => Some(other.to_number()),
            });
            Some(DerivedVal::Str(aether_common::number_format::format_to_precision(
                n,
                precision_opt,
            )))
        }
        "toLowerCase" | "lowerAscii" | "lowercase" => {
            let all = with_target(&target_val, &eval_args);
            Some(DerivedVal::Str(all.first()?.to_js_string().to_lowercase()))
        }
        "toUpperCase" | "upperAscii" | "uppercase" => {
            let all = with_target(&target_val, &eval_args);
            Some(DerivedVal::Str(all.first()?.to_js_string().to_uppercase()))
        }
        "trim" => {
            let all = with_target(&target_val, &eval_args);
            Some(DerivedVal::Str(all.first()?.to_js_string().trim().to_string()))
        }
        "trimStart" => {
            let all = with_target(&target_val, &eval_args);
            Some(DerivedVal::Str(all.first()?.to_js_string().trim_start().to_string()))
        }
        "trimEnd" => {
            let all = with_target(&target_val, &eval_args);
            Some(DerivedVal::Str(all.first()?.to_js_string().trim_end().to_string()))
        }
        "startsWith" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let prefix = all.get(1)?.to_js_string();
            Some(DerivedVal::Bool(s.starts_with(&prefix)))
        }
        "endsWith" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let suffix = all.get(1)?.to_js_string();
            Some(DerivedVal::Bool(s.ends_with(&suffix)))
        }
        "contains" | "includes" => {
            let all = with_target(&target_val, &eval_args);
            let base = all.first()?;
            let needle = all.get(1)?;
            let found = match base {
                DerivedVal::Arr(items) => items.iter().any(|x| x.strict_eq(needle)),
                _ => base.to_js_string().contains(&needle.to_js_string()),
            };
            Some(DerivedVal::Bool(found))
        }
        "indexOf" => {
            let all = with_target(&target_val, &eval_args);
            let base = all.first()?;
            let needle = all.get(1)?;
            let from_opt = all.get(2).map(|v| {
                let n = v.to_number();
                if n.is_nan() {
                    0i64
                } else {
                    n.trunc() as i64
                }
            });
            match base {
                DerivedVal::Arr(items) => {
                    let len = items.len() as i64;
                    if len == 0 {
                        return Some(DerivedVal::Num(-1.0));
                    }
                    let n = from_opt.unwrap_or(0);
                    if n >= len {
                        return Some(DerivedVal::Num(-1.0));
                    }
                    let start = if n >= 0 { n as usize } else { (len + n).max(0) as usize };
                    let pos = items[start..]
                        .iter()
                        .position(|x| x.strict_eq(needle))
                        .map(|i| (start + i) as f64)
                        .unwrap_or(-1.0);
                    Some(DerivedVal::Num(pos))
                }
                DerivedVal::Str(s) => {
                    let hay_units: Vec<u16> = s.encode_utf16().collect();
                    let needle_units: Vec<u16> = needle.to_js_string().encode_utf16().collect();
                    let len = hay_units.len() as i64;
                    let start = from_opt.unwrap_or(0).clamp(0, len) as usize;
                    if needle_units.is_empty() {
                        return Some(DerivedVal::Num(start as f64));
                    }
                    if needle_units.len() > hay_units.len()
                        || start + needle_units.len() > hay_units.len()
                    {
                        return Some(DerivedVal::Num(-1.0));
                    }
                    let found = (start..=(hay_units.len() - needle_units.len()))
                        .find(|&i| hay_units[i..i + needle_units.len()] == needle_units[..])
                        .map(|i| i as f64)
                        .unwrap_or(-1.0);
                    Some(DerivedVal::Num(found))
                }
                DerivedVal::Null => Some(DerivedVal::Null),
                _ => Some(DerivedVal::Num(-1.0)),
            }
        }
        "lastIndexOf" => {
            let all = with_target(&target_val, &eval_args);
            let base = all.first()?;
            let needle = all.get(1)?;
            let from_opt = all.get(2).map(|v| {
                let n = v.to_number();
                if n.is_nan() {
                    0i64
                } else {
                    n.trunc() as i64
                }
            });
            match base {
                DerivedVal::Arr(items) => {
                    let len = items.len() as i64;
                    if len == 0 {
                        return Some(DerivedVal::Num(-1.0));
                    }
                    let n = from_opt.unwrap_or(len - 1);
                    let end = if n >= 0 { n.min(len - 1) } else { len + n };
                    if end < 0 {
                        return Some(DerivedVal::Num(-1.0));
                    }
                    let end_usize = end as usize;
                    let found = (0..=end_usize)
                        .rev()
                        .find(|&i| items[i].strict_eq(needle))
                        .map(|pos| pos as f64)
                        .unwrap_or(-1.0);
                    Some(DerivedVal::Num(found))
                }
                DerivedVal::Str(s) => {
                    let hay_units: Vec<u16> = s.encode_utf16().collect();
                    let needle_units: Vec<u16> = needle.to_js_string().encode_utf16().collect();
                    if needle_units.len() > hay_units.len() {
                        return Some(DerivedVal::Num(-1.0));
                    }
                    let max_start = (hay_units.len() - needle_units.len()) as i64;
                    let start_limit = from_opt.unwrap_or(max_start).clamp(0, max_start) as usize;
                    if needle_units.is_empty() {
                        return Some(DerivedVal::Num(start_limit as f64));
                    }
                    let found = (0..=start_limit)
                        .rev()
                        .find(|&i| hay_units[i..i + needle_units.len()] == needle_units[..])
                        .map(|i| i as f64)
                        .unwrap_or(-1.0);
                    Some(DerivedVal::Num(found))
                }
                DerivedVal::Null => Some(DerivedVal::Null),
                _ => Some(DerivedVal::Num(-1.0)),
            }
        }
        "matches" => {
            let all = with_target(&target_val, &eval_args);
            let text = all.first()?.to_js_string();
            let pattern = all.get(1)?.to_js_string();
            if pattern.chars().count() > 4096 || text.len() > 1_048_576 {
                return None;
            }
            let re = regex::RegexBuilder::new(&pattern)
                .size_limit(1 << 20)
                .nest_limit(64)
                .build()
                .ok()?;
            Some(DerivedVal::Bool(re.is_match(&text)))
        }
        "replaceRegex" => {
            let all = with_target(&target_val, &eval_args);
            let text = all.first()?.to_js_string();
            let pattern = all.get(1)?.to_js_string();
            let replacement = all.get(2)?.to_js_string();
            if pattern.chars().count() > 4096 || text.len() > 1_048_576 {
                return None;
            }
            let re = regex::RegexBuilder::new(&pattern)
                .size_limit(1 << 20)
                .nest_limit(64)
                .build()
                .ok()?;
            Some(DerivedVal::Str(re.replace_all(&text, regex::NoExpand(&replacement)).into_owned()))
        }
        "slice" => {
            let all = with_target(&target_val, &eval_args);
            let base = all.first()?;
            match base {
                DerivedVal::Null | DerivedVal::Obj(_) => Some(DerivedVal::Null),
                DerivedVal::Arr(items) => {
                    let len = items.len();
                    let start = all.get(1).map(|v| resolve_index(len, v.to_number())).unwrap_or(0);
                    let end = all.get(2).map(|v| resolve_index(len, v.to_number())).unwrap_or(len);
                    let slice = if start < end { items[start..end].to_vec() } else { Vec::new() };
                    Some(DerivedVal::Arr(slice))
                }
                _ => {
                    let units: Vec<u16> = base.to_js_string().encode_utf16().collect();
                    let len = units.len();
                    let start = all.get(1).map(|v| resolve_index(len, v.to_number())).unwrap_or(0);
                    let end = all.get(2).map(|v| resolve_index(len, v.to_number())).unwrap_or(len);
                    let slice = if start < end {
                        String::from_utf16_lossy(&units[start..end])
                    } else {
                        String::new()
                    };
                    Some(DerivedVal::Str(slice))
                }
            }
        }
        "substring" => {
            let all = with_target(&target_val, &eval_args);
            let units: Vec<u16> = all.first()?.to_js_string().encode_utf16().collect();
            let len = units.len();
            let clamp = |v: f64| -> usize {
                if v.is_nan() || v <= 0.0 {
                    0
                } else if v >= len as f64 {
                    len
                } else {
                    v.trunc() as usize
                }
            };
            let a = all.get(1).map(|v| clamp(v.to_number())).unwrap_or(0);
            let b = all.get(2).map(|v| clamp(v.to_number())).unwrap_or(len);
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            Some(DerivedVal::Str(String::from_utf16_lossy(&units[lo..hi])))
        }
        "charAt" => {
            let all = with_target(&target_val, &eval_args);
            let units: Vec<u16> = all.first()?.to_js_string().encode_utf16().collect();
            let idx = all.get(1).map(|v| v.to_number().trunc() as isize).unwrap_or(0);
            if idx < 0 || (idx as usize) >= units.len() {
                Some(DerivedVal::Str(String::new()))
            } else {
                Some(DerivedVal::Str(String::from_utf16_lossy(&units[idx as usize..=idx as usize])))
            }
        }
        "replace" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let from = all.get(1)?.to_js_string();
            let to = all.get(2)?.to_js_string();
            Some(DerivedVal::Str(s.replacen(&from, &to, 1)))
        }
        "replaceAll" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let from = all.get(1)?.to_js_string();
            let to = all.get(2)?.to_js_string();
            Some(DerivedVal::Str(s.replace(&from, &to)))
        }
        "split" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let sep = all.get(1).map(DerivedVal::to_js_string).unwrap_or_default();
            let mut parts: Vec<DerivedVal> = if sep.is_empty() {
                s.encode_utf16().map(|u| DerivedVal::Str(String::from_utf16_lossy(&[u]))).collect()
            } else {
                s.split(&sep).map(|p| DerivedVal::Str(p.to_string())).collect()
            };
            if let Some(limit_val) = all.get(2) {
                let lim = limit_val.to_number();
                if lim.is_finite() && lim >= 0.0 {
                    parts.truncate(lim.trunc() as usize);
                }
            }
            Some(DerivedVal::Arr(parts))
        }
        "at" => {
            let all = with_target(&target_val, &eval_args);
            let base = all.first()?;
            let raw = all.get(1).map(DerivedVal::to_number).unwrap_or(0.0);
            if !raw.is_finite() {
                return Some(DerivedVal::Null);
            }
            let idx = raw.trunc() as isize;
            match base {
                DerivedVal::Arr(items) => {
                    let resolved = if idx < 0 { items.len() as isize + idx } else { idx };
                    if resolved < 0 || (resolved as usize) >= items.len() {
                        Some(DerivedVal::Null)
                    } else {
                        Some(items[resolved as usize].clone())
                    }
                }
                DerivedVal::Str(s) => {
                    let units: Vec<u16> = s.encode_utf16().collect();
                    let resolved = if idx < 0 { units.len() as isize + idx } else { idx };
                    if resolved < 0 || (resolved as usize) >= units.len() {
                        Some(DerivedVal::Null)
                    } else {
                        Some(DerivedVal::Str(String::from_utf16_lossy(
                            &units[resolved as usize..=resolved as usize],
                        )))
                    }
                }
                _ => Some(DerivedVal::Null),
            }
        }
        "concat" => {
            let all = with_target(&target_val, &eval_args);
            let base = all.first()?;
            match base {
                DerivedVal::Arr(items) => {
                    let mut out = items.clone();
                    for arg in &all[1..] {
                        match arg {
                            DerivedVal::Arr(more) => out.extend_from_slice(more),
                            other => out.push(other.clone()),
                        }
                    }
                    Some(DerivedVal::Arr(out))
                }
                _ => {
                    let mut out = base.to_js_string();
                    for arg in &all[1..] {
                        out.push_str(&arg.to_js_string());
                    }
                    Some(DerivedVal::Str(out))
                }
            }
        }
        "jsonStringify" if target_val.is_none() => {
            let s = match eval_args.first() {
                Some(v) => v.clone().into_json().unwrap_or(Value::Null).to_string(),
                None => "null".to_string(),
            };
            Some(DerivedVal::Str(s))
        }
        "join" => {
            let all = with_target(&target_val, &eval_args);
            let DerivedVal::Arr(items) = all.first()? else {
                return None;
            };
            let sep = all.get(1).map(DerivedVal::to_js_string).unwrap_or_else(|| ",".to_string());
            let joined = items
                .iter()
                .map(|x| match x {
                    DerivedVal::Null => String::new(),
                    other => other.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(&sep);
            Some(DerivedVal::Str(joined))
        }
        "repeat" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let count = all.get(1)?.to_number();
            if !count.is_finite() || count < 0.0 || count > 10_000.0 {
                return None;
            }
            Some(DerivedVal::Str(s.repeat(count.trunc() as usize)))
        }
        "padStart" | "padEnd" => {
            let all = with_target(&target_val, &eval_args);
            let s = all.first()?.to_js_string();
            let target_len = all.get(1)?.to_number().trunc().max(0.0) as usize;
            if target_len > 10_000 {
                return None;
            }
            let cur_len = s.encode_utf16().count();
            if cur_len >= target_len {
                return Some(DerivedVal::Str(s));
            }
            let fill = all
                .get(2)
                .map(DerivedVal::to_js_string)
                .filter(|f| !f.is_empty())
                .unwrap_or_else(|| " ".to_string());
            let fill_units: Vec<u16> = fill.encode_utf16().collect();
            let needed = target_len - cur_len;
            let mut pad_units = Vec::with_capacity(needed);
            while pad_units.len() < needed {
                let take = (needed - pad_units.len()).min(fill_units.len());
                pad_units.extend_from_slice(&fill_units[..take]);
            }
            let pad = String::from_utf16_lossy(&pad_units);
            Some(DerivedVal::Str(if func == "padStart" {
                format!("{pad}{s}")
            } else {
                format!("{s}{pad}")
            }))
        }
        "encodeURIComponent" if eval_args.len() == 1 && target_val.is_none() => {
            Some(DerivedVal::Str(super::encode_uri_component(&eval_args[0].to_js_string())))
        }
        "list_flatten" if target_val.is_none() && eval_args.len() == 1 => {
            let DerivedVal::Arr(outer) = &eval_args[0] else {
                return Some(DerivedVal::Arr(Vec::new()));
            };
            let mut out = Vec::new();
            for elem in outer {
                match elem {
                    DerivedVal::Arr(inner) => out.extend(inner.iter().cloned()),
                    other => out.push(other.clone()),
                }
            }
            Some(DerivedVal::Arr(out))
        }
        "keys" if eval_args.len() == 1 && target_val.is_none() => match &eval_args[0] {
            DerivedVal::Obj(m) => {
                Some(DerivedVal::Arr(m.keys().cloned().map(DerivedVal::Str).collect()))
            }
            _ => Some(DerivedVal::Arr(Vec::new())),
        },
        "values" if eval_args.len() == 1 && target_val.is_none() => match &eval_args[0] {
            DerivedVal::Obj(m) => Some(DerivedVal::Arr(m.values().cloned().collect())),
            _ => Some(DerivedVal::Arr(Vec::new())),
        },
        "entries" if eval_args.len() == 1 && target_val.is_none() => match &eval_args[0] {
            DerivedVal::Obj(m) => Some(DerivedVal::Arr(
                m.iter()
                    .map(|(k, v)| DerivedVal::Arr(vec![DerivedVal::Str(k.clone()), v.clone()]))
                    .collect(),
            )),
            _ => Some(DerivedVal::Arr(Vec::new())),
        },
        "now" if target_val.is_none() && eval_args.is_empty() => {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as f64)
                .unwrap_or(0.0);
            Some(DerivedVal::Num(now_ms))
        }
        "parseDate" | "parse_date" if target_val.is_none() && eval_args.len() == 1 => {
            let epoch_ms = match &eval_args[0] {
                DerivedVal::Str(s) => parse_iso_date_to_epoch_ms(s)
                    .or_else(|| s.parse::<i64>().ok())
                    .map_or(f64::NAN, |ms| ms as f64),
                DerivedVal::Num(n) => *n,
                _ => f64::NAN,
            };
            Some(DerivedVal::Num(epoch_ms))
        }
        "date" | "makeDate" | "UTC" if target_val.is_none() && !eval_args.is_empty() => {
            let mut fields = [f64::NAN, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
            for (i, slot) in fields.iter_mut().enumerate().take(eval_args.len().min(7)) {
                *slot = eval_args[i].to_number();
            }
            Some(DerivedVal::Num(js_date_utc(fields)))
        }
        "getFullYear" | "getUTCFullYear" | "getMonth" | "getUTCMonth" | "getDate"
        | "getUTCDate" | "getDayOfMonth" | "getDay" | "getUTCDay" | "getDayOfWeek" | "getHours"
        | "getUTCHours" | "getMinutes" | "getUTCMinutes" | "getSeconds" | "getUTCSeconds"
        | "getMilliseconds" | "getUTCMilliseconds" => {
            let all = with_target(&target_val, &eval_args);
            let ts_val = all.first().cloned().unwrap_or(DerivedVal::Null);
            let ts_millis = match ts_val {
                DerivedVal::Num(n) => n,
                DerivedVal::Str(ref s) => {
                    if let Ok(n) = s.parse::<i64>() {
                        n as f64
                    } else {
                        parse_iso_date_to_epoch_ms(s).map_or_else(
                            || {
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis() as f64)
                                    .unwrap_or(0.0)
                            },
                            |ms| ms as f64,
                        )
                    }
                }
                _ => std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as f64)
                    .unwrap_or(0.0),
            };
            let clipped = time_clip(ts_millis);
            if clipped.is_nan() {
                return Some(DerivedVal::Num(f64::NAN));
            }
            let (year, month_idx, day, dow, hours, minutes, seconds, millis) =
                decompose_epoch_ms(clipped as i64);
            let out = match func {
                "getFullYear" | "getUTCFullYear" => year as f64,
                "getMonth" | "getUTCMonth" => month_idx as f64,
                "getDate" | "getUTCDate" | "getDayOfMonth" => day as f64,
                "getDay" | "getUTCDay" | "getDayOfWeek" => dow as f64,
                "getHours" | "getUTCHours" => hours as f64,
                "getMinutes" | "getUTCMinutes" => minutes as f64,
                "getSeconds" | "getUTCSeconds" => seconds as f64,
                "getMilliseconds" | "getUTCMilliseconds" => millis as f64,
                _ => unreachable!(),
            };
            Some(DerivedVal::Num(out))
        }
        "formatDateTime" | "format_datetime" if !env.is_ssr_scalar => {
            let all = with_target(&target_val, &eval_args);
            let ts_val = all.first().cloned().unwrap_or(DerivedVal::Null);
            let ts_millis = match ts_val {
                DerivedVal::Num(n) => {
                    if !n.is_finite() {
                        return None;
                    }
                    n as i64
                }
                DerivedVal::Str(ref s) => {
                    if let Ok(n) = s.parse::<i64>() {
                        n
                    } else {
                        parse_iso_date_to_epoch_ms(s).unwrap_or_else(|| {
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as i64)
                                .unwrap_or(0)
                        })
                    }
                }
                DerivedVal::Null => std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0),
                _ => return None,
            };
            let opt1 = all.get(1).and_then(|v| v.clone().into_json());
            let opt2 = all.get(2).and_then(|v| v.clone().into_json());
            let options = aether_common::number_format::DateTimeFormatOptions::from_json_args(
                opt1.as_ref(),
                opt2.as_ref(),
            );
            Some(DerivedVal::Str(format_epoch_ms_with_options(ts_millis, &options)))
        }
        "formatNumber" | "format_number" => {
            let all = with_target(&target_val, &eval_args);
            let first = all.first()?;
            let val = match first {
                DerivedVal::Null => f64::NAN,
                DerivedVal::Str(s) if s.trim().is_empty() => f64::NAN,
                other => other.to_number(),
            };
            let opt1 = all.get(1).and_then(|v| v.clone().into_json());
            let opt2 = all.get(2).and_then(|v| v.clone().into_json());
            let mut opts = aether_common::number_format::NumberFormatOptions::from_json_args(
                opt1.as_ref(),
                opt2.as_ref(),
            );
            opts.normalize();
            Some(DerivedVal::Str(aether_common::number_format::format_number_fallback(val, &opts)))
        }
        "parseNumber" | "parse_number" => {
            // Server-side: the deterministic `en-US` formats are the probes.
            let all = with_target(&target_val, &eval_args);
            let text = match all.first()? {
                DerivedVal::Num(n) => return Some(DerivedVal::Num(*n)),
                DerivedVal::Str(s) => s.clone(),
                _ => return Some(DerivedVal::Null),
            };
            let parsed = match all.get(1).and_then(|v| v.clone().into_json()) {
                None => aether_common::number_format::parse_number_strict(&text),
                Some(raw) => {
                    let mut opts =
                        aether_common::number_format::NumberFormatOptions::from_json_args(
                            Some(&raw),
                            None,
                        );
                    opts.normalize();
                    let percent = opts.style.as_deref() == Some("percent");
                    let separators = aether_common::number_format::format_number_fallback(
                        1234.5,
                        &aether_common::number_format::parse_separator_probe_options(&opts),
                    );
                    let affixes = aether_common::number_format::format_number_fallback(0.0, &opts);
                    aether_common::number_format::parse_number_localized(
                        &text,
                        &separators,
                        &affixes,
                        percent,
                    )
                }
            };
            Some(parsed.map_or(DerivedVal::Null, DerivedVal::Num))
        }
        "formatRelativeTime" | "format_relative_time" => {
            let all = with_target(&target_val, &eval_args);
            let first = all.first()?;
            let val = match first {
                DerivedVal::Null => f64::NAN,
                DerivedVal::Str(s) if s.trim().is_empty() => f64::NAN,
                other => other.to_number(),
            };
            let unit = match all.get(1) {
                None | Some(DerivedVal::Null) => "day".to_string(),
                Some(other) => other.to_js_string(),
            };
            let opts = all
                .get(2)
                .and_then(|v| v.clone().into_json())
                .map(|v| {
                    aether_common::relative_list_format::RelativeTimeFormatOptions::from_json_value(
                        &v,
                    )
                })
                .unwrap_or_default();
            Some(DerivedVal::Str(
                aether_common::relative_list_format::format_relative_time_fallback(
                    val, &unit, &opts,
                ),
            ))
        }
        "formatList" | "format_list" => {
            let all = with_target(&target_val, &eval_args);
            let items = all
                .first()
                .and_then(|v| v.clone().into_json())
                .map(|v| aether_common::relative_list_format::list_items_from_json(&v))
                .unwrap_or_default();
            let opts = all
                .get(1)
                .and_then(|v| v.clone().into_json())
                .map(|v| {
                    aether_common::relative_list_format::ListFormatOptions::from_json_value(&v)
                })
                .unwrap_or_default();
            Some(DerivedVal::Str(aether_common::relative_list_format::format_list_fallback(
                &items, &opts,
            )))
        }
        "formatMessage" | "format_message" | "formatMessageRuns" | "format_message_runs" => {
            let all = with_target(&target_val, &eval_args);
            let is_runs = matches!(func, "formatMessageRuns" | "format_message_runs");
            let key = match all.first()? {
                DerivedVal::Null => String::new(),
                other => other.to_js_string(),
            };
            if key.is_empty() {
                return Some(DerivedVal::Str(String::new()));
            }
            let mut params = BTreeMap::new();
            for (idx, arg) in all.iter().enumerate().skip(1).take(2) {
                match arg {
                    DerivedVal::Str(def) if idx == 1 => {
                        params.insert("defaultValue".to_string(), def.clone());
                    }
                    DerivedVal::Obj(map) => {
                        for (k, v) in map {
                            if *v != DerivedVal::Null {
                                params.insert(k.clone(), v.to_js_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
            let locale = params
                .get("lng")
                .or_else(|| params.get("locale"))
                .cloned()
                .or_else(|| {
                    env.state_context.and_then(|ctx| {
                        super::lookup_state_value(ctx, "sys.locale")
                            .or_else(|| super::lookup_state_value(ctx, "sys.deviceLocale"))
                            .or_else(|| super::lookup_state_value(ctx, "__i18n_screen_locale"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "en-US".to_string());
            let format_with_msgs = |msgs: &super::ActiveScreenMessagesMap| -> String {
                if is_runs {
                    let (_, runs) = aether_common::i18n_message::resolve_and_format_message_rich(
                        msgs,
                        &key,
                        &params,
                        &locale,
                        &aether_common::i18n_message::FallbackI18nValueFormatter,
                    );
                    aether_common::i18n_message::rich_runs_to_json(&runs)
                } else {
                    aether_common::i18n_message::resolve_and_format_message(
                        msgs,
                        &key,
                        &params,
                        &locale,
                        &aether_common::i18n_message::FallbackI18nValueFormatter,
                    )
                }
            };
            let formatted = super::ACTIVE_SCREEN_MESSAGES
                .with(|cell| cell.borrow().as_ref().map(|msgs| format_with_msgs(msgs)))
                .unwrap_or_else(|| {
                    let fallback_msgs: super::ActiveScreenMessagesMap = env
                        .state_context
                        .and_then(|ctx| ctx.get("__i18n_messages"))
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    format_with_msgs(&fallback_msgs)
                });
            Some(DerivedVal::Str(formatted))
        }
        _ => None,
    }
}

fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let z = days + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    let y = y + i64::from(m <= 2);
    (y, m, d)
}

fn civil_to_epoch_ms(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64, ms: i64) -> i64 {
    let y_adj = y.saturating_sub(if m <= 2 { 1 } else { 0 });
    let era = (if y_adj >= 0 { y_adj } else { y_adj.saturating_sub(399) }) / 400;
    let yoe = y_adj.saturating_sub(era.saturating_mul(400));
    let month_index = if m > 2 { m.saturating_sub(3) } else { m.saturating_add(9) };
    let doy =
        (month_index.saturating_mul(153).saturating_add(2) / 5).saturating_add(d).saturating_sub(1);
    let doe = yoe
        .saturating_mul(365)
        .saturating_add(yoe / 4)
        .saturating_sub(yoe / 100)
        .saturating_add(doy);
    let days = era.saturating_mul(146097).saturating_add(doe).saturating_sub(719468);
    let secs = days
        .saturating_mul(86400)
        .saturating_add(hh.saturating_mul(3600))
        .saturating_add(mm.saturating_mul(60))
        .saturating_add(ss);
    secs.saturating_mul(1000).saturating_add(ms)
}

fn time_clip(t: f64) -> f64 {
    if !t.is_finite() || t.abs() > 8.64e15 {
        f64::NAN
    } else {
        t.trunc() + 0.0
    }
}

fn js_date_utc(f: [f64; 7]) -> f64 {
    let year = f[0];
    let yr = if year.is_finite() && (0.0..=99.0).contains(&year.trunc()) {
        1900.0 + year.trunc()
    } else {
        year
    };
    if !yr.is_finite()
        || !f[1].is_finite()
        || !f[2].is_finite()
        || !f[3].is_finite()
        || !f[4].is_finite()
        || !f[5].is_finite()
        || !f[6].is_finite()
    {
        return f64::NAN;
    }
    let (y, m, dt) = (yr.trunc(), f[1].trunc(), f[2].trunc());
    let ym = y + (m / 12.0).floor();
    if ym.abs() > 2.7e8 {
        return f64::NAN;
    }
    let mn = m.rem_euclid(12.0);
    let first = civil_to_epoch_ms(ym as i64, mn as i64 + 1, 1, 0, 0, 0, 0) / 86_400_000;
    let day = first as f64 + dt - 1.0;
    let time =
        f[3].trunc() * 3_600_000.0 + f[4].trunc() * 60_000.0 + f[5].trunc() * 1000.0 + f[6].trunc();
    time_clip(day * 86_400_000.0 + time)
}

fn decompose_epoch_ms(ts_millis: i64) -> (i64, u8, u8, u8, u8, u8, u8, i64) {
    let secs = if ts_millis >= 0 { ts_millis / 1000 } else { (ts_millis - 999) / 1000 };
    let days = if secs >= 0 { secs / 86400 } else { (secs - 86399) / 86400 };
    let mut rem_secs = secs % 86400;
    if rem_secs < 0 {
        rem_secs += 86400;
    }
    let hours = (rem_secs / 3600) as u8;
    let minutes = ((rem_secs % 3600) / 60) as u8;
    let seconds = (rem_secs % 60) as u8;
    let millis = (((ts_millis % 1000) + 1000) % 1000) as i64;
    let (year, month, day) = civil_from_days(days);
    let day_of_week = (((days + 4) % 7 + 7) % 7) as u8;
    (year, month - 1, day, day_of_week, hours, minutes, seconds, millis)
}

fn parse_iso_date_to_epoch_ms(s: &str) -> Option<i64> {
    static ISO_RE: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    let re = ISO_RE
        .get_or_init(|| {
            regex::Regex::new(
                r"^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d+))?)?)?(Z|[+-]\d{2}:?\d{2})?$",
            )
            .ok()
        })
        .as_ref()?;
    let caps = re.captures(s)?;
    let y: i64 = caps.get(1)?.as_str().parse().ok()?;
    let m: i64 = caps.get(2)?.as_str().parse().ok()?;
    let d: i64 = caps.get(3)?.as_str().parse().ok()?;
    let hh: i64 = caps.get(4).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let mm: i64 = caps.get(5).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let ss: i64 = caps.get(6).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let ms: i64 = caps
        .get(7)
        .map(|m| format!("{:0<3}", &m.as_str()[..m.as_str().len().min(3)]))
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    let offset_ms: i64 = match caps.get(8).map(|m| m.as_str()) {
        Some(z) if z != "Z" => {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let digits: String = z[1..].chars().filter(|c| c.is_ascii_digit()).collect();
            let oh: i64 = digits.get(..2).and_then(|t| t.parse().ok()).unwrap_or(0);
            let om: i64 = digits.get(2..4).and_then(|t| t.parse().ok()).unwrap_or(0);
            sign * (oh * 60 + om) * 60_000
        }
        _ => 0,
    };
    Some(civil_to_epoch_ms(y, m, d, hh, mm, ss, ms) - offset_ms)
}

fn format_epoch_ms_with_options(
    ts_millis: i64,
    options: &aether_common::number_format::DateTimeFormatOptions,
) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const SHORT_MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

    let (year, month_idx, day, _dow, hours, minutes, seconds, millis) =
        decompose_epoch_ms(ts_millis);
    let month = month_idx + 1;
    let (h12, ampm) = if hours == 0 {
        (12, "AM")
    } else if hours < 12 {
        (hours, "AM")
    } else if hours == 12 {
        (12, "PM")
    } else {
        (hours - 12, "PM")
    };
    let time_12h = format!("{}:{:02} {}", h12, minutes, ampm);
    let m_idx = (month.clamp(1, 12) - 1) as usize;

    if let Some(ds) = options.date_style.as_deref() {
        let date_part = match ds {
            "short" => format!("{}/{}/{}", month, day, year),
            "long" | "full" => format!("{} {}, {}", MONTHS[m_idx], day, year),
            _ => format!("{} {}, {}", SHORT_MONTHS[m_idx], day, year),
        };
        if options.time_style.is_some() {
            return format!("{}, {}", date_part, time_12h);
        }
        return date_part;
    }
    if options.time_style.is_some() {
        return time_12h;
    }

    let has_time = options.hour.is_some() || options.minute.is_some() || options.second.is_some();
    let has_date = options.month.is_some() || options.day.is_some() || options.year.is_some();
    if has_time && !has_date {
        return time_12h;
    } else if has_date && !has_time {
        return format!("{} {}", SHORT_MONTHS[m_idx], day);
    } else if has_date && has_time {
        return format!("{} {}, {}", SHORT_MONTHS[m_idx], day, time_12h);
    }

    let preset = options.preset.as_deref().unwrap_or("dateTime");
    match preset {
        "iso" => format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            year, month, day, hours, minutes, seconds, millis
        ),
        "date" => format!("{:04}-{:02}-{:02}", year, month, day),
        "time" | "shortTime" | "short_time" | "longTime" | "long_time" => {
            format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
        }
        "shortDate" | "short_date" => format!("{}/{}/{}", month, day, year),
        "longDate" | "long_date" => format!("{} {}, {}", MONTHS[m_idx], day, year),
        "relative_time" | "relativeTime" => {
            let now_millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let diff_days = (now_millis - ts_millis) / 86_400_000;
            if diff_days <= 0 {
                format!("Today, {}", time_12h)
            } else if diff_days == 1 {
                format!("Yesterday, {}", time_12h)
            } else {
                format!("{} {}, {}", SHORT_MONTHS[m_idx], day, time_12h)
            }
        }
        "relative" => {
            let now_millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let diff_sec = (now_millis - ts_millis).max(0) / 1000;
            if diff_sec < 60 {
                "just now".to_string()
            } else if diff_sec < 3600 {
                let m = diff_sec / 60;
                format!("{} minute{} ago", m, if m == 1 { "" } else { "s" })
            } else if diff_sec < 86400 {
                let h = diff_sec / 3600;
                format!("{} hour{} ago", h, if h == 1 { "" } else { "s" })
            } else {
                let d = diff_sec / 86400;
                format!("{} day{} ago", d, if d == 1 { "" } else { "s" })
            }
        }
        _ => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            year, month, day, hours, minutes, seconds
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ident(name: &str) -> expr_rust_proto::Expr {
        let mut e = expr_rust_proto::Expr::new();
        let mut id = expr_rust_proto::expr::Ident::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    }

    fn str_const(s: &str) -> expr_rust_proto::Expr {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::Constant::new();
        c.set_string_value(s);
        e.set_const_expr(c);
        e
    }

    fn num_const(n: f64) -> expr_rust_proto::Expr {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::Constant::new();
        c.set_double_value(n);
        e.set_const_expr(c);
        e
    }

    fn null_const() -> expr_rust_proto::Expr {
        let mut e = expr_rust_proto::Expr::new();
        e.const_expr_mut().set_null_value(Default::default());
        e
    }

    fn call(
        target: Option<expr_rust_proto::Expr>,
        func: &str,
        args: Vec<expr_rust_proto::Expr>,
    ) -> expr_rust_proto::Expr {
        let mut e = expr_rust_proto::Expr::new();
        let mut c = expr_rust_proto::expr::Call::new();
        if let Some(t) = target {
            c.set_target(t);
        }
        c.set_function(func);
        for a in args {
            c.args_mut().push(a);
        }
        e.set_call_expr(c);
        e
    }

    #[test]
    fn derived_evaluator_matches_js_coercion_and_utf16_semantics() {
        let state = serde_json::json!({
            "emoji": "😀b",
            "items": [1, null, 3],
            "nums": [2, 3, 4],
        });

        // `"" + null` -> `"null"`, whereas `[1, null, 3].join(",")` -> `"1,,3"`.
        let null_concat = call(None, "_+_", vec![str_const(""), null_const()]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&null_concat.as_view(), &state),
            Some(serde_json::json!("null"))
        );

        let arr_join = call(Some(ident("items")), "join", vec![str_const(",")]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&arr_join.as_view(), &state),
            Some(serde_json::json!("1,,3"))
        );

        // UTF-16 code-unit length and indexing (`"😀b"` has 3 UTF-16 code units; index 2 is `"b"`).
        let emoji_len = call(Some(ident("emoji")), "size", vec![]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&emoji_len.as_view(), &state),
            Some(serde_json::json!(3))
        );
        let emoji_idx = call(None, "_[_]", vec![ident("emoji"), num_const(2.0)]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&emoji_idx.as_view(), &state),
            Some(serde_json::json!("b"))
        );

        // Exponentiation `2 ** 10` -> `1024`.
        let pow_expr = call(None, "_**_", vec![num_const(2.0), num_const(10.0)]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&pow_expr.as_view(), &state),
            Some(serde_json::json!(1024))
        );

        // Comprehension `nums.map(x => x * 2)` -> `[4, 6, 8]`.
        let mut comp_expr = expr_rust_proto::Expr::new();
        let mut comp = expr_rust_proto::expr::Comprehension::new();
        comp.set_iter_var("x");
        comp.set_iter_range(ident("nums"));
        comp.set_accu_var("__res");
        comp.set_accu_init(expr_rust_proto::Expr::default());
        comp.accu_init_mut().set_list_expr(expr_rust_proto::expr::CreateList::new());
        let mut t = expr_rust_proto::Expr::new();
        let mut tc = expr_rust_proto::Constant::new();
        tc.set_bool_value(true);
        t.set_const_expr(tc);
        comp.set_loop_condition(t);
        let mut single = expr_rust_proto::Expr::new();
        let mut sl = expr_rust_proto::expr::CreateList::new();
        sl.elements_mut().push(call(None, "_*_", vec![ident("x"), num_const(2.0)]));
        single.set_list_expr(sl);
        comp.set_loop_step(call(None, "_+_", vec![ident("__res"), single]));
        comp.set_result(ident("__res"));
        comp_expr.set_comprehension_expr(comp);
        assert_eq!(
            evaluate_derived_proto_expr_json(&comp_expr.as_view(), &state),
            Some(serde_json::json!([4, 6, 8]))
        );
    }

    #[test]
    fn ssr_transcode_evaluates_chained_derived_bindings_and_emits_derive_runner() {
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("ssr_derived_test");
        let mut init_count = layout_rust_proto::LiteralValue::new();
        init_count.set_double_value(14.0);
        screen.initial_state_mut().insert("count", init_count);

        let mut db0 = layout_rust_proto::DerivedBinding::new();
        db0.set_key("__ae_derived_cel_0");
        db0.set_expr(call(None, "_*_", vec![ident("count"), num_const(3.0)]));
        screen.derived_bindings_mut().push(db0);

        let mut db1 = layout_rust_proto::DerivedBinding::new();
        db1.set_key("__ae_derived_cel_1");
        db1.set_expr(call(
            None,
            "_+_",
            vec![str_const("Total: "), call(None, "String", vec![ident("__ae_derived_cel_0")])],
        ));
        screen.derived_bindings_mut().push(db1);

        let mut text_node = layout_rust_proto::UINode::new();
        text_node.set_id("lbl");
        text_node.set_type(layout_rust_proto::NodeType::Text);
        let mut sb = layout_rust_proto::StateBinding::new();
        sb.set_key("text");
        sb.set_ast(ident("__ae_derived_cel_1"));
        text_node.state_bindings_mut().push(sb);

        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_rust_proto::NodeType::Box);
        root.children_mut().push(text_node);
        screen.set_root(root);

        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        let artifacts = crate::html::entry::transcode_upb_screen_direct(
            &screen,
            "/derived",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
        )
        .expect("SSR transcode succeeds");

        assert!(
            artifacts.shell_root_html.contains("Total: 42"),
            "SSR HTML should pre-render chained derived text, got:\n{}",
            artifacts.shell_root_html
        );
        assert_eq!(artifacts.dynamic_state["__ae_derived_cel_0"], serde_json::json!(42));
        assert_eq!(artifacts.dynamic_state["__ae_derived_cel_1"], serde_json::json!("Total: 42"));
        assert!(
            artifacts.route_scripts.page_js.contains("__ae_derive"),
            "page_js should register window.__ae_derive for client updates, got:\n{}",
            artifacts.route_scripts.page_js
        );
    }

    #[test]
    fn ssr_derived_evaluator_handles_vocab_builtins_nan_overlay_and_comprehension_hashes() {
        let state = serde_json::json!({
            "nums": [3, 1, 2],
            "text": "ababa",
            "iso": "2026-05-15T12:30:00Z",
        });

        // Variadic array list argument `min([3, 1, 2])` -> `1`.
        let min_arr = call(None, "min", vec![ident("nums")]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&min_arr.as_view(), &state),
            Some(serde_json::json!(1))
        );

        // UTF-16 code-unit ordering: `"\u{1F600}"` (0xD83D 0xDE00) < `"\u{FFFD}"` (0xFFFD) is true.
        let utf16_lt = call(None, "_<_", vec![str_const("\u{1F600}"), str_const("\u{FFFD}")]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&utf16_lt.as_view(), &state),
            Some(serde_json::json!(true))
        );

        // `indexOf` with `fromIndex` and `lastIndexOf`.
        let idx_from = call(Some(ident("text")), "indexOf", vec![str_const("ba"), num_const(2.0)]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&idx_from.as_view(), &state),
            Some(serde_json::json!(3))
        );
        let last_idx = call(Some(ident("text")), "lastIndexOf", vec![str_const("ba")]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&last_idx.as_view(), &state),
            Some(serde_json::json!(3))
        );

        // Regex & date/formatting built-ins.
        let re_match = call(Some(ident("text")), "matches", vec![str_const("^a(ba)+$")]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&re_match.as_view(), &state),
            Some(serde_json::json!(true))
        );
        let re_rep =
            call(Some(ident("text")), "replaceRegex", vec![str_const("ba"), str_const("X")]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&re_rep.as_view(), &state),
            Some(serde_json::json!("aXX"))
        );
        let parsed_ts = call(None, "parseDate", vec![ident("iso")]);
        let utc_year = call(Some(parsed_ts), "getUTCFullYear", vec![]);
        assert_eq!(
            evaluate_derived_proto_expr_json(&utc_year.as_view(), &state),
            Some(serde_json::json!(2026))
        );

        // Chained `NaN` propagation across `DerivedBinding`s (`isNaN(0/0)` must be `true`, not
        // `isNaN(null) == false` from lossy JSON round-tripping) + distinct comprehension hashes.
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("ssr_nan_and_comp_test");
        let mut init_list = layout_rust_proto::LiteralValue::new();
        for v in [2.0, 5.0] {
            let mut lv = layout_rust_proto::LiteralValue::new();
            lv.set_double_value(v);
            init_list.list_value_mut().items_mut().push(lv);
        }
        screen.initial_state_mut().insert("vals", init_list);

        let mut db_nan = layout_rust_proto::DerivedBinding::new();
        db_nan.set_key("__ae_derived_cel_0");
        db_nan.set_expr(call(None, "_/_", vec![num_const(0.0), num_const(0.0)]));
        screen.derived_bindings_mut().push(db_nan);

        let mut db_isnan = layout_rust_proto::DerivedBinding::new();
        db_isnan.set_key("__ae_derived_cel_1");
        db_isnan.set_expr(call(
            None,
            "_!=_",
            vec![ident("__ae_derived_cel_0"), ident("__ae_derived_cel_0")],
        ));
        screen.derived_bindings_mut().push(db_isnan);

        let make_map_comp = |factor: f64| {
            let mut comp_expr = expr_rust_proto::Expr::new();
            let mut comp = expr_rust_proto::expr::Comprehension::new();
            comp.set_iter_var("x");
            comp.set_iter_range(ident("vals"));
            comp.set_accu_var("__res");
            comp.set_accu_init(expr_rust_proto::Expr::default());
            comp.accu_init_mut().set_list_expr(expr_rust_proto::expr::CreateList::new());
            let mut t = expr_rust_proto::Expr::new();
            let mut tc = expr_rust_proto::Constant::new();
            tc.set_bool_value(true);
            t.set_const_expr(tc);
            comp.set_loop_condition(t);
            let mut single = expr_rust_proto::Expr::new();
            let mut sl = expr_rust_proto::expr::CreateList::new();
            sl.elements_mut().push(call(None, "_*_", vec![ident("x"), num_const(factor)]));
            single.set_list_expr(sl);
            comp.set_loop_step(call(None, "_+_", vec![ident("__res"), single]));
            comp.set_result(ident("__res"));
            comp_expr.set_comprehension_expr(comp);
            comp_expr
        };

        let mut db_c2 = layout_rust_proto::DerivedBinding::new();
        db_c2.set_key("__ae_derived_cel_2");
        db_c2.set_expr(make_map_comp(2.0));
        screen.derived_bindings_mut().push(db_c2);

        let mut db_c3 = layout_rust_proto::DerivedBinding::new();
        db_c3.set_key("__ae_derived_cel_3");
        db_c3.set_expr(make_map_comp(3.0));
        screen.derived_bindings_mut().push(db_c3);

        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_rust_proto::NodeType::Box);
        screen.set_root(root);

        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        let artifacts = crate::html::entry::transcode_upb_screen_direct(
            &screen,
            "/nan_comp",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
        )
        .expect("SSR transcode succeeds");

        assert_eq!(artifacts.dynamic_state["__ae_derived_cel_0"], serde_json::Value::Null);
        assert_eq!(artifacts.dynamic_state["__ae_derived_cel_1"], serde_json::json!(true));
        assert_eq!(artifacts.dynamic_state["__ae_derived_cel_2"], serde_json::json!([4, 10]));
        assert_eq!(artifacts.dynamic_state["__ae_derived_cel_3"], serde_json::json!([6, 15]));
        // Both comprehension bindings must appear in the JS manifest under distinct hash IDs.
        assert!(
            artifacts.route_scripts.page_js.contains("(x) * (2)")
                && artifacts.route_scripts.page_js.contains("(x) * (3)"),
            "distinct comprehension DerivedBindings should not collide in manifest:\n{}",
            artifacts.route_scripts.page_js
        );
    }
}
