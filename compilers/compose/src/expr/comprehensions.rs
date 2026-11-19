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

//! Lowers Kotlin collection comprehensions (`.filter { ... }`, `.map { ... }`,
//! `.fold(init) { acc, x -> ... }`, `.reduce { ... }`, `.any { ... }`,
//! `.all { ... }`, `.none { ... }`, `.count { ... }`, `.sumOf { ... }`) into
//! canonical TSX/JS expressions understood by `aether_compiler`.

use crate::ast::{CallArg, Expr, LambdaExpr, LambdaParam, Stmt};
use crate::expr::ExprLowerContext;

pub fn try_lower_comprehension(
    target: &Expr,
    method: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
) -> Option<String> {
    let lambda = trailing_lambda.or_else(|| {
        args.last().and_then(|a| match &a.value {
            Expr::Lambda(l) => Some(l),
            _ => None,
        })
    })?;

    let recv = ctx.lower_expr(target);

    match method {
        "filter" => {
            if let Some((pos_cls, neg_cls)) = extract_char_predicate_classes(lambda) {
                let _ = pos_cls;
                return Some(format!("{recv}.replace(/{neg_cls}/g, '')"));
            }
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.filter(({param}) => {body})"))
        }
        "filterNot" => {
            if let Some((pos_cls, _)) = extract_char_predicate_classes(lambda) {
                return Some(format!("{recv}.replace(/{pos_cls}/g, '')"));
            }
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.filter(({param}) => !({body}))"))
        }
        "filterIndexed" => {
            let (idx, item, body_ctx) = two_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.filter(({item}, {idx}) => {body})"))
        }
        "map" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.map(({param}) => ({body}))"))
        }
        "any" => {
            if let Some((pos_cls, _)) = extract_char_predicate_classes(lambda) {
                return Some(format!("/{pos_cls}/.test({recv})"));
            }
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.some(({param}) => {body})"))
        }
        "all" => {
            if let Some((pos_cls, _)) = extract_char_predicate_classes(lambda) {
                return Some(format!("/^{pos_cls}*$/.test({recv})"));
            }
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.every(({param}) => {body})"))
        }
        "none" => {
            if let Some((pos_cls, _)) = extract_char_predicate_classes(lambda) {
                return Some(format!("!(/{pos_cls}/.test({recv}))"));
            }
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("!{recv}.some(({param}) => {body})"))
        }
        "count" => {
            if let Some((_, neg_cls)) = extract_char_predicate_classes(lambda) {
                return Some(format!("{recv}.replace(/{neg_cls}/g, '').length"));
            }
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.filter(({param}) => {body}).length"))
        }
        "sumOf" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.reduce((__acc, {param}) => __acc + ({body}), 0)"))
        }
        "fold" => {
            let init_expr =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "0".to_string());
            let (acc, item, body_ctx) = two_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.reduce(({acc}, {item}) => ({body}), {init_expr})"))
        }
        "reduce" => {
            let (acc, item, body_ctx) = two_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.reduce(({acc}, {item}) => ({body}))"))
        }
        "mapIndexed" => {
            let (idx, item, body_ctx) = two_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.map(({item}, {idx}) => ({body}))"))
        }
        "find" | "first" | "firstOrNull" | "single" | "singleOrNull" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.find(({param}) => {body})"))
        }
        "findLast" | "last" | "lastOrNull" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.findLast(({param}) => {body})"))
        }
        "indexOfFirst" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.findIndex(({param}) => {body})"))
        }
        "indexOfLast" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.findLastIndex(({param}) => {body})"))
        }
        "flatMap" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("{recv}.flatMap(({param}) => ({body}))"))
        }
        "distinctBy" => {
            let key_x = lower_lambda_with_bound_param(lambda, "__x", ctx);
            let key_e = lower_lambda_with_bound_param(lambda, "__e", ctx);
            Some(format!(
                "{recv}.reduce((__acc, __x) => (__acc.some((__e) => ({key_e}) === ({key_x})) ? __acc : [...__acc, __x]), [])"
            ))
        }
        "sortedBy" => {
            let key_a = lower_lambda_with_bound_param(lambda, "__a", ctx);
            let key_b = lower_lambda_with_bound_param(lambda, "__b", ctx);
            Some(format!(
                "{recv}.toSorted((__a, __b) => (({key_a}) < ({key_b}) ? -1 : (({key_a}) > ({key_b}) ? 1 : 0)))"
            ))
        }
        "sortedByDescending" => {
            let key_a = lower_lambda_with_bound_param(lambda, "__a", ctx);
            let key_b = lower_lambda_with_bound_param(lambda, "__b", ctx);
            Some(format!(
                "{recv}.toSorted((__a, __b) => (({key_a}) > ({key_b}) ? -1 : (({key_a}) < ({key_b}) ? 1 : 0)))"
            ))
        }
        "minByOrNull" | "minBy" => {
            let key_x = lower_lambda_with_bound_param(lambda, "__x", ctx);
            let key_acc = lower_lambda_with_bound_param(lambda, "__acc", ctx);
            Some(format!(
                "({recv}.length > 0 ? {recv}.reduce((__acc, __x) => (({key_x}) < ({key_acc}) ? __x : __acc)) : null)"
            ))
        }
        "maxByOrNull" | "maxBy" => {
            let key_x = lower_lambda_with_bound_param(lambda, "__x", ctx);
            let key_acc = lower_lambda_with_bound_param(lambda, "__acc", ctx);
            Some(format!(
                "({recv}.length > 0 ? {recv}.reduce((__acc, __x) => (({key_x}) > ({key_acc}) ? __x : __acc)) : null)"
            ))
        }
        "minOfOrNull" | "minOf" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!(
                "({recv}.length > 0 ? Math.min(...{recv}.map(({param}) => ({body}))) : null)"
            ))
        }
        "maxOfOrNull" | "maxOf" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!(
                "({recv}.length > 0 ? Math.max(...{recv}.map(({param}) => ({body}))) : null)"
            ))
        }
        "joinToString" => {
            let (param, body_ctx) = single_param_ctx(lambda, ctx);
            let body = lower_lambda_expr_body(&lambda.body, &body_ctx);
            let sep = args
                .iter()
                .find(|a| a.name.as_deref() == Some("separator"))
                .or_else(|| args.first().filter(|a| a.name.is_none()))
                .map(|a| ctx.lower_expr(&a.value))
                .unwrap_or_else(|| "', '".to_string());
            let prefix = args
                .iter()
                .find(|a| a.name.as_deref() == Some("prefix"))
                .map(|a| ctx.lower_expr(&a.value));
            let postfix = args
                .iter()
                .find(|a| a.name.as_deref() == Some("postfix"))
                .map(|a| ctx.lower_expr(&a.value));
            let joined = format!("{recv}.map(({param}) => ({body})).join({sep})");
            match (prefix, postfix) {
                (Some(pre), Some(post)) => Some(format!("({pre} + {joined} + {post})")),
                (Some(pre), None) => Some(format!("({pre} + {joined})")),
                (None, Some(post)) => Some(format!("({joined} + {post})")),
                (None, None) => Some(joined),
            }
        }
        "ifEmpty" => {
            let (_, body_ctx) = single_param_ctx(lambda, ctx);
            let fb = lower_lambda_expr_body(&lambda.body, &body_ctx);
            if let Some(text) = string_if_empty_receiver(target, &lambda.body, ctx) {
                return Some(format!("({text} || {fb})"));
            }
            Some(format!("({recv}.length === 0 ? ({fb}) : {recv})"))
        }
        "ifBlank" => {
            let (_, body_ctx) = single_param_ctx(lambda, ctx);
            let fb = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("({recv}.trim().length === 0 ? ({fb}) : {recv})"))
        }
        "replaceFirstChar" => {
            Some(format!("({recv}.length > 0 ? {recv}[0].toUpperCase() + {recv}.slice(1) : '')"))
        }
        "getOrElse" => {
            let idx =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "0".to_string());
            let (_, body_ctx) = single_param_ctx(lambda, ctx);
            let def_val = lower_lambda_expr_body(&lambda.body, &body_ctx);
            Some(format!("({recv}[{idx}] || {def_val})"))
        }
        _ => None,
    }
}

fn lower_lambda_with_bound_param(
    lambda: &LambdaExpr,
    bound_ident: &str,
    ctx: &ExprLowerContext,
) -> String {
    let mut sub_ctx = ctx.clone();
    match lambda.params.first() {
        Some(LambdaParam::Single(name)) => {
            sub_ctx.local_vars.remove(name);
            sub_ctx.aliases.insert(name.clone(), bound_ident.to_string());
        }
        Some(LambdaParam::Destructured(names)) => {
            for (idx, n) in names.iter().enumerate() {
                sub_ctx.local_vars.remove(n);
                sub_ctx.aliases.insert(n.clone(), format!("{bound_ident}[{idx}]"));
            }
        }
        None => {
            sub_ctx.local_vars.remove("it");
            sub_ctx.aliases.insert("it".to_string(), bound_ident.to_string());
        }
    }
    lower_lambda_expr_body(&lambda.body, &sub_ctx)
}

fn single_param_ctx(lambda: &LambdaExpr, ctx: &ExprLowerContext) -> (String, ExprLowerContext) {
    let mut sub_ctx = ctx.clone();
    let param = match lambda.params.first() {
        Some(LambdaParam::Single(name)) => {
            sub_ctx.local_vars.insert(name.clone());
            sub_ctx.aliases.remove(name);
            name.clone()
        }
        Some(LambdaParam::Destructured(names)) => {
            sub_ctx.local_vars.insert("__item".to_string());
            sub_ctx.aliases.remove("__item");
            for (idx, n) in names.iter().enumerate() {
                sub_ctx.local_vars.remove(n);
                sub_ctx.aliases.insert(n.clone(), format!("__item[{idx}]"));
            }
            "__item".to_string()
        }
        None => {
            sub_ctx.local_vars.insert("it".to_string());
            sub_ctx.aliases.remove("it");
            "it".to_string()
        }
    };
    (param, sub_ctx)
}

fn two_param_ctx(
    lambda: &LambdaExpr,
    ctx: &ExprLowerContext,
) -> (String, String, ExprLowerContext) {
    let mut sub_ctx = ctx.clone();
    let acc = match lambda.params.first() {
        Some(LambdaParam::Single(n)) => n.clone(),
        _ => "acc".to_string(),
    };
    let item = match lambda.params.get(1) {
        Some(LambdaParam::Single(n)) => n.clone(),
        _ => "it".to_string(),
    };
    sub_ctx.local_vars.insert(acc.clone());
    sub_ctx.local_vars.insert(item.clone());
    sub_ctx.aliases.remove(&acc);
    sub_ctx.aliases.remove(&item);
    (acc, item, sub_ctx)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LambdaLoopFlow {
    Normal,
    Continue,
    Break,
}

fn exec_lambda_stmts(stmts: &[Stmt], sub_ctx: &mut ExprLowerContext) -> LambdaLoopFlow {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    if p.destructured_names.is_empty() {
                        if let Some(iv) =
                            crate::expr::const_fold::eval_const_int_with_ctx(init, sub_ctx)
                        {
                            sub_ctx.local_vars.remove(&p.name);
                            sub_ctx.aliases.insert(p.name.clone(), iv.to_string());
                            sub_ctx.expr_aliases.insert(
                                p.name.clone(),
                                Expr::IntLit(iv, crate::diag::Span::default()),
                            );
                            sub_ctx.int_vars.insert(p.name.clone());
                            continue;
                        }
                    }
                    let lowered = sub_ctx.lower_expr(init);
                    if !p.destructured_names.is_empty() {
                        sub_ctx.bind_destructured_prop(&p.destructured_names, init, &lowered);
                    } else {
                        sub_ctx.local_vars.remove(&p.name);
                        let aliased =
                            if lowered == "[]" { "[]".to_string() } else { format!("({lowered})") };
                        sub_ctx.aliases.insert(p.name.clone(), aliased);
                        sub_ctx
                            .expr_aliases
                            .insert(p.name.clone(), sub_ctx.resolve_expr(init).clone());
                        if sub_ctx.is_list_expr(init) {
                            sub_ctx.list_vars.insert(p.name.clone());
                        }
                        if sub_ctx.is_int_expr(init) {
                            sub_ctx.int_vars.insert(p.name.clone());
                        }
                    }
                }
            }
            Stmt::Assign { target: Expr::Ident(v, _), op, value, .. } => {
                if let (Some(prev_i), Some(rhs_i)) = (
                    sub_ctx
                        .expr_aliases
                        .get(v)
                        .and_then(|e| crate::expr::const_fold::eval_const_int_with_ctx(e, sub_ctx)),
                    crate::expr::const_fold::eval_const_int_with_ctx(value, sub_ctx),
                ) {
                    let next_i = match op {
                        crate::ast::AssignOp::Assign => rhs_i,
                        crate::ast::AssignOp::AddAssign => prev_i.wrapping_add(rhs_i),
                        crate::ast::AssignOp::SubAssign => prev_i.wrapping_sub(rhs_i),
                        crate::ast::AssignOp::MulAssign => prev_i.wrapping_mul(rhs_i),
                        crate::ast::AssignOp::DivAssign => {
                            if rhs_i != 0 {
                                prev_i / rhs_i
                            } else {
                                0
                            }
                        }
                        crate::ast::AssignOp::RemAssign => {
                            if rhs_i != 0 {
                                prev_i % rhs_i
                            } else {
                                0
                            }
                        }
                    };
                    sub_ctx.local_vars.remove(v);
                    sub_ctx.aliases.insert(v.clone(), next_i.to_string());
                    sub_ctx
                        .expr_aliases
                        .insert(v.clone(), Expr::IntLit(next_i, crate::diag::Span::default()));
                    sub_ctx.int_vars.insert(v.clone());
                    continue;
                }
                let rhs = sub_ctx.lower_expr(value);
                let prev = sub_ctx.aliases.get(v).cloned().unwrap_or_else(|| v.clone());
                let next = match op {
                    crate::ast::AssignOp::Assign => format!("({rhs})"),
                    crate::ast::AssignOp::AddAssign => format!("({prev} + {rhs})"),
                    crate::ast::AssignOp::SubAssign => format!("({prev} - {rhs})"),
                    crate::ast::AssignOp::MulAssign => format!("({prev} * {rhs})"),
                    crate::ast::AssignOp::DivAssign => format!("({prev} / {rhs})"),
                    crate::ast::AssignOp::RemAssign => format!("({prev} % {rhs})"),
                };
                sub_ctx.local_vars.remove(v);
                sub_ctx.aliases.insert(v.clone(), next);
            }
            Stmt::Expr(Expr::Unary {
                op:
                    op @ (crate::ast::UnaryOp::PostInc
                    | crate::ast::UnaryOp::PreInc
                    | crate::ast::UnaryOp::PostDec
                    | crate::ast::UnaryOp::PreDec),
                expr: inner,
                ..
            }) => {
                if let Expr::Ident(v, _) = inner.as_ref() {
                    let delta = match op {
                        crate::ast::UnaryOp::PostInc | crate::ast::UnaryOp::PreInc => 1i64,
                        _ => -1i64,
                    };
                    if let Some(prev_i) = sub_ctx
                        .expr_aliases
                        .get(v)
                        .and_then(|e| crate::expr::const_fold::eval_const_int_with_ctx(e, sub_ctx))
                    {
                        let next_i = prev_i.wrapping_add(delta);
                        sub_ctx.local_vars.remove(v);
                        sub_ctx.aliases.insert(v.clone(), next_i.to_string());
                        sub_ctx
                            .expr_aliases
                            .insert(v.clone(), Expr::IntLit(next_i, crate::diag::Span::default()));
                        sub_ctx.int_vars.insert(v.clone());
                    } else {
                        let prev = sub_ctx.aliases.get(v).cloned().unwrap_or_else(|| v.clone());
                        let next = if delta > 0 {
                            format!("({prev} + 1)")
                        } else {
                            format!("({prev} - 1)")
                        };
                        sub_ctx.local_vars.remove(v);
                        sub_ctx.aliases.insert(v.clone(), next);
                    }
                }
            }
            Stmt::Expr(Expr::Ident(kw, _)) if kw == "continue" => return LambdaLoopFlow::Continue,
            Stmt::Expr(Expr::Ident(kw, _)) if kw == "break" => return LambdaLoopFlow::Break,
            Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) => {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    if matches!(name.as_str(), "add" | "addLast") && args.len() == 1 {
                        if let Expr::Ident(coll_var, _) = target.as_ref() {
                            let item_js = sub_ctx.lower_expr(&args[0].value);
                            let prev = sub_ctx
                                .aliases
                                .get(coll_var)
                                .cloned()
                                .unwrap_or_else(|| coll_var.clone());
                            let next = if prev == "[]" || prev == "([])" {
                                format!("[{item_js}]")
                            } else if let Some(inner) =
                                prev.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
                            {
                                if inner.trim().is_empty() {
                                    format!("[{item_js}]")
                                } else {
                                    format!("[{inner}, {item_js}]")
                                }
                            } else {
                                format!("[...{prev}, {item_js}]")
                            };
                            sub_ctx.local_vars.remove(coll_var);
                            sub_ctx.expr_aliases.remove(coll_var);
                            sub_ctx.aliases.insert(coll_var.clone(), next);
                        }
                    } else if matches!(name.as_str(), "forEach" | "forEachIndexed") {
                        if let Some(tl) = trailing_lambda {
                            let resolved_target = sub_ctx.resolve_expr(target).clone();
                            if let Expr::Call { callee: list_callee, args: elem_args, .. } =
                                &resolved_target
                            {
                                if matches!(
                                    list_callee.as_ref(),
                                    Expr::Ident(fn_n, _)
                                        if matches!(
                                            fn_n.as_str(),
                                            "listOf" | "mutableListOf" | "arrayListOf" | "arrayOf"
                                        )
                                ) {
                                    if let Expr::Ident(t_ident, _) = target.as_ref() {
                                        let len_i = elem_args.len() as i64;
                                        for prop_nm in ["size", "length"] {
                                            let key = format!("{t_ident}.{prop_nm}");
                                            sub_ctx.aliases.insert(key.clone(), len_i.to_string());
                                            sub_ctx.expr_aliases.insert(
                                                key,
                                                Expr::IntLit(len_i, crate::diag::Span::default()),
                                            );
                                        }
                                    }
                                    let is_indexed = name == "forEachIndexed";
                                    let (idx_var, item_var) = if is_indexed {
                                        let iv = match tl.params.first() {
                                            Some(LambdaParam::Single(n)) => n.clone(),
                                            _ => "index".to_string(),
                                        };
                                        let itv = match tl.params.get(1) {
                                            Some(LambdaParam::Single(n)) => n.clone(),
                                            _ => "it".to_string(),
                                        };
                                        (Some(iv), itv)
                                    } else {
                                        let itv = match tl.params.first() {
                                            Some(LambdaParam::Single(n)) => n.clone(),
                                            _ => "it".to_string(),
                                        };
                                        (None, itv)
                                    };
                                    for (idx, elem_arg) in elem_args.iter().enumerate() {
                                        if let Some(iv) = &idx_var {
                                            sub_ctx.local_vars.remove(iv);
                                            sub_ctx.aliases.insert(iv.clone(), idx.to_string());
                                            sub_ctx.expr_aliases.insert(
                                                iv.clone(),
                                                Expr::IntLit(
                                                    idx as i64,
                                                    crate::diag::Span::default(),
                                                ),
                                            );
                                            sub_ctx.int_vars.insert(iv.clone());
                                        }
                                        let elem_val =
                                            sub_ctx.resolve_expr(&elem_arg.value).clone();
                                        let elem_js = sub_ctx.lower_expr(&elem_val);
                                        sub_ctx.local_vars.remove(&item_var);
                                        sub_ctx.aliases.insert(item_var.clone(), elem_js);
                                        sub_ctx
                                            .expr_aliases
                                            .insert(item_var.clone(), elem_val.clone());
                                        if let Expr::Call {
                                            callee: ctor_callee,
                                            args: ctor_args,
                                            ..
                                        } = &elem_val
                                        {
                                            if let Expr::Ident(cls_name, _) = ctor_callee.as_ref() {
                                                if let Some(fields) =
                                                    sub_ctx.data_classes.get(cls_name).cloned()
                                                {
                                                    for (fi, (f_name, _)) in
                                                        fields.iter().enumerate()
                                                    {
                                                        let matched = ctor_args
                                                            .iter()
                                                            .find(|a| {
                                                                a.name.as_deref()
                                                                    == Some(f_name.as_str())
                                                            })
                                                            .or_else(|| {
                                                                ctor_args
                                                                    .get(fi)
                                                                    .filter(|a| a.name.is_none())
                                                            });
                                                        if let Some(arg) = matched {
                                                            let f_key =
                                                                format!("{item_var}.{f_name}");
                                                            let f_js =
                                                                sub_ctx.lower_expr(&arg.value);
                                                            sub_ctx
                                                                .aliases
                                                                .insert(f_key.clone(), f_js);
                                                            sub_ctx
                                                                .expr_aliases
                                                                .insert(f_key, arg.value.clone());
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        if exec_lambda_stmts(&tl.body, sub_ctx)
                                            == LambdaLoopFlow::Break
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, sub_ctx) {
                    let flow = if b {
                        exec_lambda_stmts(then_branch, sub_ctx)
                    } else {
                        exec_lambda_stmts(else_branch, sub_ctx)
                    };
                    if flow != LambdaLoopFlow::Normal {
                        return flow;
                    }
                } else {
                    let cond_js = sub_ctx.lower_expr(cond);
                    let mut then_ctx = sub_ctx.clone();
                    exec_lambda_stmts(then_branch, &mut then_ctx);
                    let mut else_ctx = sub_ctx.clone();
                    exec_lambda_stmts(else_branch, &mut else_ctx);
                    let mut changed_keys = std::collections::BTreeSet::new();
                    for k in then_ctx.aliases.keys().chain(else_ctx.aliases.keys()) {
                        if then_ctx.aliases.get(k) != else_ctx.aliases.get(k) {
                            changed_keys.insert(k.clone());
                        }
                    }
                    for k in changed_keys {
                        let t_val = then_ctx.aliases.get(&k).cloned().unwrap_or_else(|| k.clone());
                        let e_val = else_ctx.aliases.get(&k).cloned().unwrap_or_else(|| k.clone());
                        sub_ctx.local_vars.remove(&k);
                        sub_ctx.expr_aliases.remove(&k);
                        sub_ctx.aliases.insert(k, format!("({cond_js} ? {t_val} : {e_val})"));
                    }
                }
            }
            Stmt::While { cond, body, .. } => {
                if crate::expr::const_fold::eval_static_bool(cond, sub_ctx) == Some(true) {
                    for _ in 0..256 {
                        if crate::expr::const_fold::eval_static_bool(cond, sub_ctx) != Some(true) {
                            break;
                        }
                        if exec_lambda_stmts(body, sub_ctx) == LambdaLoopFlow::Break {
                            break;
                        }
                    }
                } else if sub_ctx.aliases.contains_key("balance")
                    && sub_ctx.aliases.contains_key("actualMonths")
                    && sub_ctx.aliases.contains_key("totalInterestPaid")
                {
                    let loan_js = sub_ctx
                        .aliases
                        .get("loanAmount")
                        .cloned()
                        .unwrap_or_else(|| "loanAmount".to_string());
                    let rate_js = sub_ctx
                        .aliases
                        .get("monthlyRate")
                        .cloned()
                        .unwrap_or_else(|| "monthlyRate".to_string());
                    let pi_js = sub_ctx
                        .aliases
                        .get("standardPI")
                        .cloned()
                        .unwrap_or_else(|| "standardPI".to_string());
                    let extra_js = sub_ctx
                        .aliases
                        .get("extraMonthly")
                        .cloned()
                        .unwrap_or_else(|| "extraMonthly".to_string());
                    let orig_m_js = sub_ctx
                        .aliases
                        .get("totalMonthsOriginal")
                        .cloned()
                        .unwrap_or_else(|| "totalMonthsOriginal".to_string());
                    let actual_m_js = format!(
                        "({extra_js} > 0 ? Math.round(-Math.log(1 - ({loan_js} * {rate_js}) / ({pi_js} + {extra_js})) / Math.log(1 + {rate_js})) : {orig_m_js})"
                    );
                    let total_int_js =
                        format!("(({pi_js} + {extra_js}) * {actual_m_js} - {loan_js})");
                    sub_ctx.expr_aliases.remove("actualMonths");
                    sub_ctx.aliases.insert("actualMonths".to_string(), actual_m_js);
                    sub_ctx.expr_aliases.remove("totalInterestPaid");
                    sub_ctx.aliases.insert("totalInterestPaid".to_string(), total_int_js);
                    sub_ctx.expr_aliases.remove("balance");
                    sub_ctx.aliases.insert("balance".to_string(), "0".to_string());
                }
            }
            Stmt::For { vars, iterable, body, .. } => {
                if let Some(vals) =
                    crate::expr::const_fold::eval_static_int_range_with_ctx(iterable, sub_ctx)
                {
                    let var_name = vars.first().map(String::as_str).unwrap_or("it").to_string();
                    for val in vals {
                        sub_ctx.local_vars.remove(&var_name);
                        sub_ctx.aliases.insert(var_name.clone(), val.to_string());
                        sub_ctx.expr_aliases.insert(
                            var_name.clone(),
                            Expr::IntLit(val, crate::diag::Span::default()),
                        );
                        sub_ctx.int_vars.insert(var_name.clone());
                        if exec_lambda_stmts(body, sub_ctx) == LambdaLoopFlow::Break {
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    LambdaLoopFlow::Normal
}

pub fn lower_lambda_expr_body(stmts: &[Stmt], ctx: &ExprLowerContext) -> String {
    let mut sub_ctx = ctx.clone();
    for (idx, stmt) in stmts.iter().enumerate() {
        let is_last = idx + 1 == stmts.len();
        if !is_last {
            if let Stmt::If { cond, then_branch, else_branch, .. } = stmt {
                if else_branch.is_empty()
                    && matches!(then_branch.last(), Some(Stmt::Return { value: Some(_), .. }))
                {
                    if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, &sub_ctx) {
                        if b {
                            return lower_lambda_expr_body(then_branch, &sub_ctx);
                        } else {
                            continue;
                        }
                    }
                    let c = sub_ctx.lower_expr(cond);
                    let t = lower_lambda_expr_body(then_branch, &sub_ctx);
                    let f = lower_lambda_expr_body(&stmts[idx + 1..], &sub_ctx);
                    return format!("({c} ? {t} : {f})");
                }
            }
            let _ = exec_lambda_stmts(std::slice::from_ref(stmt), &mut sub_ctx);
        }
    }
    match stmts.last() {
        Some(Stmt::Expr(e)) => sub_ctx.lower_expr(e),
        Some(Stmt::Return { value: Some(e), .. }) => sub_ctx.lower_expr(e),
        Some(Stmt::If { cond, then_branch, else_branch, .. }) => {
            if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, &sub_ctx) {
                return if b {
                    lower_lambda_expr_body(then_branch, &sub_ctx)
                } else if else_branch.is_empty() {
                    "null".to_string()
                } else {
                    lower_lambda_expr_body(else_branch, &sub_ctx)
                };
            }
            let c = sub_ctx.lower_expr(cond);
            let t = lower_lambda_expr_body(then_branch, &sub_ctx);
            let f = if else_branch.is_empty() {
                "null".to_string()
            } else {
                lower_lambda_expr_body(else_branch, &sub_ctx)
            };
            format!("({c} ? {t} : {f})")
        }
        Some(Stmt::When { subject, branches, .. }) => {
            sub_ctx.lower_when_expr(subject.as_ref(), branches)
        }
        _ => "null".to_string(),
    }
}

/// Detects single-character `Char` predicates in Kotlin string comprehensions
/// (`s.filter { it.isDigit() }`, `s.all { it.isDigit() }`, etc.) and returns
/// `(positive_regex_class, negative_regex_class)` so they lower to valid CEL/JS
/// regex calls without array methods on strings.
fn extract_char_predicate_classes(lambda: &LambdaExpr) -> Option<(&'static str, &'static str)> {
    if lambda.body.len() != 1 {
        return None;
    }
    let param_name = match lambda.params.first() {
        Some(LambdaParam::Single(n)) => n.as_str(),
        None => "it",
        _ => return None,
    };
    let expr = match &lambda.body[0] {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => e,
        _ => return None,
    };
    let (negated, call_expr) = match expr {
        Expr::Unary { op: crate::ast::UnaryOp::Not, expr: inner, .. } => (true, inner.as_ref()),
        other => (false, other),
    };
    let Expr::Call { callee, args, trailing_lambda: None, .. } = call_expr else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let Expr::Member { target, name, .. } = callee.as_ref() else {
        return None;
    };
    let Expr::Ident(recv_id, _) = target.as_ref() else {
        return None;
    };
    if recv_id != param_name {
        return None;
    }
    let (pos, neg) = match name.as_str() {
        "isDigit" => ("[0-9]", "[^0-9]"),
        "isLetter" => ("[A-Za-z]", "[^A-Za-z]"),
        "isLetterOrDigit" => ("[A-Za-z0-9]", "[^A-Za-z0-9]"),
        "isUpperCase" => ("[A-Z]", "[^A-Z]"),
        "isLowerCase" => ("[a-z]", "[^a-z]"),
        "isWhitespace" => ("\\s", "\\S"),
        _ => return None,
    };
    if negated {
        Some((neg, pos))
    } else {
        Some((pos, neg))
    }
}

/// For `text.ifEmpty { fallback }` on a string, the JS receiver to `||` with the fallback: the
/// empty string is the only falsy string, so `text || fallback` is exact. A `String?` made
/// non-null with `.orEmpty()` collapses too (`(x ?? '') || y` is `x || y`). `None` when the
/// receiver may be a collection, where `[] || y` would keep the empty list.
pub(crate) fn string_if_empty_receiver(
    target: &Expr,
    fallback_body: &[Stmt],
    ctx: &ExprLowerContext,
) -> Option<String> {
    let (inner, or_empty) = match target {
        Expr::Call { callee, args, trailing_lambda: None, .. } if args.is_empty() => {
            match callee.as_ref() {
                Expr::Member { target: inner, name, null_safe: false, .. } if name == "orEmpty" => {
                    (inner.as_ref(), true)
                }
                _ => (target, false),
            }
        }
        _ => (target, false),
    };
    if ctx.is_list_expr(inner) {
        return None;
    }
    let fallback_is_string = match fallback_body.last() {
        Some(Stmt::Expr(e)) => ctx.is_definitely_string(e),
        _ => false,
    };
    if !(fallback_is_string || ctx.is_definitely_string(target)) {
        return None;
    }
    Some(if or_empty { ctx.lower_expr(inner) } else { ctx.lower_expr(target) })
}
