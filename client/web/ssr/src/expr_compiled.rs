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

//! Compiled row expressions (`CompiledExpr`, `CompiledRowPlan`).

use super::*;

#[derive(Clone, Debug)]
pub enum CompiledScalar {
    Str(String),
    Int(i64),
    Uint(u64),
    Bool(bool),
    Null,
}

impl CompiledScalar {
    #[inline(always)]
    pub fn as_eval_scalar(&self) -> EvalScalar<'_> {
        match self {
            CompiledScalar::Str(s) => EvalScalar::Str(std::borrow::Cow::Borrowed(s.as_str())),
            CompiledScalar::Int(n) => EvalScalar::Int(*n),
            CompiledScalar::Uint(n) => EvalScalar::Uint(*n),
            CompiledScalar::Bool(b) => EvalScalar::Bool(*b),
            CompiledScalar::Null => EvalScalar::Null,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CompiledPath {
    pub full: String,
    pub clean: String,
    pub has_state_prefix: bool,
    pub split_clean: Option<(String, String)>,
    pub is_plat_ident: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum CompiledCmpOp {
    Gt,
    Lt,
    Ge,
    Le,
}

#[derive(Clone, Debug)]
pub enum CompiledExpr {
    Const(CompiledScalar),
    Path(usize),
    Cond {
        cond: Box<CompiledExpr>,
        cond_fallback: Option<expr_rust_proto::Expr>,
        t_branch: Box<CompiledExpr>,
        f_branch: Box<CompiledExpr>,
    },
    Eq {
        is_eq: bool,
        left: Box<CompiledExpr>,
        right: Box<CompiledExpr>,
        left_plat: bool,
        right_plat: bool,
    },
    Cmp {
        op: CompiledCmpOp,
        left: Box<CompiledExpr>,
        right: Box<CompiledExpr>,
        /// The operands' source, read only when both evaluate to text: two
        /// texts compare as texts (`js_text_operands_order`), not numbers.
        operands: Box<(expr_rust_proto::Expr, expr_rust_proto::Expr)>,
    },
    Not {
        arg: Box<CompiledExpr>,
        arg_fallback: Option<expr_rust_proto::Expr>,
    },
    Fallback(expr_rust_proto::Expr),
}

#[derive(Clone, Debug, Default)]
pub struct CompiledRowPlan {
    pub paths: Vec<CompiledPath>,
    pub exprs: Vec<Option<CompiledExpr>>,
}

impl CompiledRowPlan {
    pub fn compile_expr(&mut self, expr: &ProtoExprView<'_>) -> CompiledExpr {
        if expr.has_const_expr() {
            let c = expr.const_expr();
            if c.has_null_value() {
                return CompiledExpr::Const(CompiledScalar::Null);
            }
            if c.has_string_value() {
                return CompiledExpr::Const(CompiledScalar::Str(
                    c.string_value().to_str().unwrap_or("").to_string(),
                ));
            }
            if c.has_int64_value() {
                return CompiledExpr::Const(CompiledScalar::Int(c.int64_value()));
            }
            if c.has_uint64_value() {
                return CompiledExpr::Const(CompiledScalar::Uint(c.uint64_value()));
            }
            if c.has_double_value() {
                let d = c.double_value();
                if d.fract() == 0.0 && d.is_finite() {
                    return CompiledExpr::Const(CompiledScalar::Int(d as i64));
                }
                return CompiledExpr::Const(CompiledScalar::Str(d.to_string()));
            }
            if c.has_bool_value() {
                return CompiledExpr::Const(CompiledScalar::Bool(c.bool_value()));
            }
        }
        if expr.has_ident_expr() || expr.has_select_expr() {
            let mut path_buf = [0u8; 128];
            let mut path_len = 0;
            let full = if expr.has_ident_expr() {
                expr.ident_expr().name().to_str().unwrap_or("").to_string()
            } else if append_select_path_buf(expr, &mut path_buf, &mut path_len) {
                std::str::from_utf8(&path_buf[..path_len]).unwrap_or("").to_string()
            } else {
                flatten_proto_select_path(expr).unwrap_or_default()
            };
            let is_plat_ident = expr.has_ident_expr()
                && matches!(
                    expr.ident_expr().name().to_str(),
                    Ok("sys.platform"
                        | "Platform.OS"
                        | "Aether.Platform.OS"
                        | "Aether.sys.platform"
                        | "state.sys.platform")
                );
            let idx = if let Some(pos) =
                self.paths.iter().position(|p| p.full == full && p.is_plat_ident == is_plat_ident)
            {
                pos
            } else {
                let clean = full
                    .trim_start_matches("state.")
                    .trim_start_matches("session.")
                    .trim_start_matches("storage.")
                    .trim_start_matches("props.")
                    .to_string();
                let has_state_prefix = clean.len() != full.len();
                let split_clean =
                    clean.split_once('.').map(|(a, b)| (a.to_string(), b.to_string()));
                let pos = self.paths.len();
                self.paths.push(CompiledPath {
                    full,
                    clean,
                    has_state_prefix,
                    split_clean,
                    is_plat_ident,
                });
                pos
            };
            return CompiledExpr::Path(idx);
        }
        if expr.has_call_expr() {
            let call = expr.call_expr();
            let func = call.function().to_str().unwrap_or("");
            let args = call.args();
            let args_len = args.len();
            if (func == "conditional" || func == "_?_:_") && args_len == 3 {
                let a0 = args.get(0).unwrap();
                let a1 = args.get(1).unwrap();
                let a2 = args.get(2).unwrap();
                let cond = self.compile_expr(&a0);
                let cond_fallback =
                    matches!(cond, CompiledExpr::Path(_) | CompiledExpr::Fallback(_))
                        .then(|| a0.to_owned());
                return CompiledExpr::Cond {
                    cond: Box::new(cond),
                    cond_fallback,
                    t_branch: Box::new(self.compile_expr(&a1)),
                    f_branch: Box::new(self.compile_expr(&a2)),
                };
            }
            if matches!(func, "==" | "_==_" | "===" | "!=" | "_!=_" | "!==") && args_len == 2 {
                let is_eq = matches!(func, "==" | "_==_" | "===");
                let a0 = args.get(0).unwrap();
                let a1 = args.get(1).unwrap();
                let left = self.compile_expr(&a0);
                let right = self.compile_expr(&a1);
                let left_plat =
                    matches!(&left, CompiledExpr::Path(idx) if self.paths[*idx].is_plat_ident);
                let right_plat =
                    matches!(&right, CompiledExpr::Path(idx) if self.paths[*idx].is_plat_ident);
                return CompiledExpr::Eq {
                    is_eq,
                    left: Box::new(left),
                    right: Box::new(right),
                    left_plat,
                    right_plat,
                };
            }
            if matches!(func, ">" | "_>_" | "<" | "_<_" | ">=" | "_>=_" | "<=" | "_<=_")
                && args_len == 2
            {
                let op = match func {
                    ">" | "_>_" => CompiledCmpOp::Gt,
                    "<" | "_<_" => CompiledCmpOp::Lt,
                    ">=" | "_>=_" => CompiledCmpOp::Ge,
                    _ => CompiledCmpOp::Le,
                };
                let a0 = args.get(0).unwrap();
                let a1 = args.get(1).unwrap();
                return CompiledExpr::Cmp {
                    op,
                    left: Box::new(self.compile_expr(&a0)),
                    right: Box::new(self.compile_expr(&a1)),
                    operands: Box::new((a0.to_owned(), a1.to_owned())),
                };
            }
            if (func == "!" || func == "_!_" || func == "!_") && args_len == 1 {
                let a0 = args.get(0).unwrap();
                let arg = self.compile_expr(&a0);
                let arg_fallback = matches!(arg, CompiledExpr::Path(_) | CompiledExpr::Fallback(_))
                    .then(|| a0.to_owned());
                return CompiledExpr::Not { arg: Box::new(arg), arg_fallback };
            }
        }
        CompiledExpr::Fallback(expr.to_owned())
    }

    #[inline(always)]
    pub fn precompute_outer<'a>(
        &self,
        state: Option<&'a Value>,
        out: &mut Vec<Option<EvalScalar<'a>>>,
    ) {
        out.clear();
        out.reserve(self.paths.len());
        for p in &self.paths {
            let val = state.and_then(|ctx| lookup_state_scalar(ctx, &p.full));
            out.push(val);
        }
    }

    #[inline(always)]
    fn eval_path<'a>(
        &'a self,
        path_id: usize,
        scope: &ScopeContext<'a>,
        precomputed_outer: &[Option<EvalScalar<'a>>],
        row_cache: &mut [Option<Option<EvalScalar<'a>>>],
    ) -> Option<EvalScalar<'a>> {
        if let Some(Some(cached)) = row_cache.get(path_id) {
            return cached.clone();
        }
        let path = &self.paths[path_id];
        if path.has_state_prefix
            && !scope.item_var_name.is_empty()
            && path.clean != scope.item_var_name
            && path.split_clean.as_ref().is_none_or(|(h, _)| h != scope.item_var_name)
        {
            return precomputed_outer.get(path_id).and_then(|v| v.clone());
        }
        let res = 'resolve: {
            if let Some((ref head, ref tail)) = path.split_clean {
                if head == scope.item_var_name
                    && !scope.index_var_name.contains('.')
                    && path.full != scope.index_var_name
                    && path.full != scope.item_var_name
                {
                    if let Some(val) = scope.item_val.get(tail.as_str()) {
                        break 'resolve scalar_from_scope_value(val);
                    }
                }
            }
            if path.full == scope.index_var_name {
                break 'resolve Some(EvalScalar::Uint(scope.index as u64));
            }
            if path.full == scope.item_var_name {
                break 'resolve scalar_from_scope_value(scope.item_val);
            }
            if let Some(val) = scope.item_val.get(path.clean.as_str()) {
                break 'resolve scalar_from_scope_value(val);
            }
            precomputed_outer.get(path_id).and_then(|v| v.clone())
        };
        if let Some(slot) = row_cache.get_mut(path_id) {
            *slot = Some(res.clone());
        }
        res
    }

    #[inline(always)]
    pub fn eval_compiled<'a>(
        &'a self,
        expr: &'a CompiledExpr,
        state: Option<&'a Value>,
        scope: &ScopeContext<'a>,
        precomputed_outer: &[Option<EvalScalar<'a>>],
        row_cache: &mut [Option<Option<EvalScalar<'a>>>],
    ) -> Option<EvalScalar<'a>> {
        match expr {
            CompiledExpr::Const(c) => Some(c.as_eval_scalar()),
            CompiledExpr::Path(id) => self.eval_path(*id, scope, precomputed_outer, row_cache),
            CompiledExpr::Cond { cond, cond_fallback, t_branch, f_branch } => {
                let is_true = if let Some(val) =
                    self.eval_compiled(cond, state, scope, precomputed_outer, row_cache)
                {
                    val.is_truthy_conditional()
                } else if let Some(fb) = cond_fallback {
                    matches!(
                        proto_expr_to_json_value(&fb.as_view(), state, Some(scope)),
                        Some(Value::Array(_) | Value::Object(_))
                    )
                } else {
                    false
                };
                if is_true {
                    self.eval_compiled(t_branch, state, scope, precomputed_outer, row_cache)
                } else {
                    self.eval_compiled(f_branch, state, scope, precomputed_outer, row_cache)
                }
            }
            CompiledExpr::Eq { is_eq, left, right, left_plat, right_plat } => {
                let mut l = self.eval_compiled(left, state, scope, precomputed_outer, row_cache);
                let mut r = self.eval_compiled(right, state, scope, precomputed_outer, row_cache);
                if *left_plat {
                    if let Some(EvalScalar::Int(code)) = r {
                        if let Some(s) = aether_style_kv::platform_code_to_str(code) {
                            r = Some(EvalScalar::Str(std::borrow::Cow::Borrowed(s)));
                        }
                    }
                    if let Some(EvalScalar::Str(ref s)) = l {
                        if let Some(p) = aether_style_kv::parse_platform_enum(s) {
                            l = Some(EvalScalar::Str(std::borrow::Cow::Borrowed(
                                aether_style_kv::platform_enum_to_str(p),
                            )));
                        }
                    }
                } else if *right_plat {
                    if let Some(EvalScalar::Int(code)) = l {
                        if let Some(s) = aether_style_kv::platform_code_to_str(code) {
                            l = Some(EvalScalar::Str(std::borrow::Cow::Borrowed(s)));
                        }
                    }
                    if let Some(EvalScalar::Str(ref s)) = r {
                        if let Some(p) = aether_style_kv::parse_platform_enum(s) {
                            r = Some(EvalScalar::Str(std::borrow::Cow::Borrowed(
                                aether_style_kv::platform_enum_to_str(p),
                            )));
                        }
                    }
                }
                let eq = EvalScalar::eq_or_empty(l.as_ref(), r.as_ref());
                Some(EvalScalar::Bool(if *is_eq { eq } else { !eq }))
            }
            CompiledExpr::Cmp { op, left, right, operands } => {
                let lv = self.eval_compiled(left, state, scope, precomputed_outer, row_cache);
                let rv = self.eval_compiled(right, state, scope, precomputed_outer, row_cache);
                if matches!((&lv, &rv), (Some(EvalScalar::Str(_)), Some(EvalScalar::Str(_)))) {
                    let (a0, a1) = operands.as_ref();
                    if let Some(order) =
                        js_text_operands_order(&a0.as_view(), &a1.as_view(), state, Some(scope))
                    {
                        let func = match op {
                            CompiledCmpOp::Gt => ">",
                            CompiledCmpOp::Lt => "<",
                            CompiledCmpOp::Ge => ">=",
                            CompiledCmpOp::Le => "<=",
                        };
                        return Some(EvalScalar::Bool(cmp_op_holds(func, order)));
                    }
                }
                let l = Self::scalar_number(lv?);
                let r = Self::scalar_number(rv?);
                if l.is_finite() && r.is_finite() {
                    let res = match op {
                        CompiledCmpOp::Gt => l > r,
                        CompiledCmpOp::Lt => l < r,
                        CompiledCmpOp::Ge => l >= r,
                        CompiledCmpOp::Le => l <= r,
                    };
                    Some(EvalScalar::Bool(res))
                } else {
                    None
                }
            }
            CompiledExpr::Not { arg, arg_fallback } => {
                let is_true = if let Some(val) =
                    self.eval_compiled(arg, state, scope, precomputed_outer, row_cache)
                {
                    val.is_truthy_logical()
                } else if let Some(fb) = arg_fallback {
                    matches!(
                        proto_expr_to_json_value(&fb.as_view(), state, Some(scope)),
                        Some(Value::Array(_) | Value::Object(_))
                    )
                } else {
                    false
                };
                Some(EvalScalar::Bool(!is_true))
            }
            CompiledExpr::Fallback(fb) => {
                evaluate_proto_expr_scalar_with_scope(&fb.as_view(), state, Some(scope))
            }
        }
    }

    /// JavaScript's `Number(value)` of an evaluated scalar.
    fn scalar_number(val: EvalScalar<'_>) -> f64 {
        match val {
            EvalScalar::Int(n) => n as f64,
            EvalScalar::Uint(n) => n as f64,
            EvalScalar::Bool(b) => {
                if b {
                    1.0
                } else {
                    0.0
                }
            }
            EvalScalar::Null => f64::NAN,
            EvalScalar::Str(s) => match s.as_ref() {
                "null" | "undefined" => f64::NAN,
                "false" => 0.0,
                "true" => 1.0,
                other if other.trim().is_empty() => f64::NAN,
                other => aether_common::number_format::js_string_to_number(other),
            },
        }
    }

    #[inline(always)]
    pub fn extract_text_scalar<'p, 'a>(
        &'a self,
        plan: &'p TextSlotPlan,
        compiled_expr: Option<&'a CompiledExpr>,
        raw_val_opt: Option<&'a str>,
        state: Option<&'a Value>,
        scope: &ScopeContext<'a>,
        precomputed_outer: &[Option<EvalScalar<'a>>],
        row_cache: &mut [Option<Option<EvalScalar<'a>>>],
    ) -> Option<(&'p Option<String>, EvalScalar<'a>)> {
        let (TextSlotPlan::Simple { key }, Some(ce)) = (plan, compiled_expr) else {
            return None;
        };
        let value = self.eval_compiled(ce, state, scope, precomputed_outer, row_cache);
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

pub fn extract_proto_text_slot_and_affixes_with_scope(
    bind_expr_opt: Option<&ProtoExprView<'_>>,
    raw_val_opt: Option<&str>,
    state_context: Option<&serde_json::Value>,
    scope_context: Option<&ScopeContext<'_>>,
) -> (String, Option<String>, String, String) {
    if let Some(expr) = bind_expr_opt {
        let mut segments = Vec::new();
        flatten_proto_concat_ast(*expr, &mut segments);

        if segments.len() > 1 && !expr_contains_locale_format(expr) {
            let key_idx = segments.iter().position(|s| find_proto_input_binding_key(s).is_some());
            if let Some(idx) = key_idx.filter(|&i| {
                is_splittable_text_slot_segment(&segments[i])
                    && segments
                        .iter()
                        .enumerate()
                        .all(|(j, s)| j == i || find_proto_input_binding_key(s).is_none())
            }) {
                let mut prefix = String::new();
                for seg in &segments[..idx] {
                    if seg.has_const_expr() && seg.const_expr().has_string_value() {
                        prefix.push_str(seg.const_expr().string_value().to_str().unwrap_or(""));
                    } else if let Some(ev) = crate::expr::evaluate_proto_expr_value_with_scope(
                        seg,
                        state_context,
                        scope_context,
                    ) {
                        prefix.push_str(&ev);
                    }
                }
                let bind_key = find_proto_input_binding_key(&segments[idx]);
                let dyn_val = crate::expr::evaluate_proto_expr_value_with_scope(
                    &segments[idx],
                    state_context,
                    scope_context,
                )
                .unwrap_or_else(|| {
                    if let Some(ref k) = bind_key {
                        format!("${{{}}}", k)
                    } else {
                        "".to_string()
                    }
                });
                let mut suffix = String::new();
                for seg in &segments[idx + 1..] {
                    if seg.has_const_expr() && seg.const_expr().has_string_value() {
                        suffix.push_str(seg.const_expr().string_value().to_str().unwrap_or(""));
                    } else if let Some(ev) = crate::expr::evaluate_proto_expr_value_with_scope(
                        seg,
                        state_context,
                        scope_context,
                    ) {
                        suffix.push_str(&ev);
                    }
                }
                return (prefix, bind_key, dyn_val, suffix);
            }
        }

        if let Some(key) = find_proto_input_binding_key(expr) {
            let dyn_val = crate::expr::evaluate_proto_expr_value_with_scope(
                expr,
                state_context,
                scope_context,
            )
            .unwrap_or_else(|| {
                if let Some(raw) = raw_val_opt {
                    if !raw.is_empty() {
                        return raw.to_string();
                    }
                }
                "".to_string()
            });
            return ("".to_string(), Some(key), dyn_val, "".to_string());
        }

        if let Some(dyn_val) =
            crate::expr::evaluate_proto_expr_value_with_scope(expr, state_context, scope_context)
        {
            return ("".to_string(), None, dyn_val, "".to_string());
        }
    }

    if let Some(raw) = raw_val_opt {
        if let Some(start_idx) = raw.find("${") {
            if let Some(end_idx) = raw[start_idx..].find('}') {
                let actual_end = start_idx + end_idx;
                let prefix = raw[..start_idx].to_string();
                let key_raw = &raw[start_idx + 2..actual_end];
                let suffix = raw[actual_end + 1..].to_string();
                let clean = key_raw
                    .strip_prefix("props.")
                    .or_else(|| key_raw.strip_prefix("state."))
                    .unwrap_or(key_raw);
                let dynamic_val = if let Some(ctx) = state_context {
                    if let Some(found) = lookup_state_scalar_cow(ctx, clean) {
                        found.into_owned()
                    } else {
                        format!("${{{}}}", clean)
                    }
                } else {
                    format!("${{{}}}", clean)
                };
                return (prefix, Some(clean.to_string()), dynamic_val, suffix);
            }
        }
        return ("".to_string(), None, raw.to_string(), "".to_string());
    }

    ("".to_string(), None, "".to_string(), "".to_string())
}
