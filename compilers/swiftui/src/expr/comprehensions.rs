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

//! Lowers Swift sequence higher-order methods (`.filter`, `.map`, `.compactMap`,
//! `.flatMap`, `.reduce`, `.contains`, `.allSatisfy`, `.first`, `.firstIndex`,
//! `.sorted`, `.forEach`) and `$0`/`$1` shorthand closures into canonical JS/TSX.

use crate::ast::{CallArg, ClosureExpr, ClosureParam, ConditionItem, Expr, Stmt};
use crate::expr::{js_safe_ident, ExprLowerContext};

/// Try lowering a receiver collection method taking a trailing closure or closure argument.
pub fn try_lower_comprehension(
    target: &Expr,
    method: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    ctx: &ExprLowerContext,
) -> Option<String> {
    let closure = trailing_closure.or_else(|| {
        args.last().and_then(|a| match &a.value {
            Expr::Closure(c) => Some(c),
            _ => None,
        })
    });

    let recv = ctx.lower_expr(target);

    match method {
        "filter" => {
            let cl = closure?;
            let fn_js = lower_filter_closure_to_arrow(cl, ctx);
            Some(format!("{recv}.filter({fn_js})"))
        }
        "map" => {
            let cl = closure?;
            let fn_js = lower_closure_to_arrow(cl, 1, ctx);
            Some(format!("{recv}.map({fn_js})"))
        }
        "compactMap" => {
            let cl = closure?;
            let fn_js = lower_closure_to_arrow(cl, 1, ctx);
            Some(format!("{recv}.map({fn_js}).filter((__v: any) => __v != null)"))
        }
        "flatMap" => {
            let cl = closure?;
            let fn_js = lower_closure_to_arrow(cl, 1, ctx);
            Some(format!("{recv}.flatMap({fn_js})"))
        }
        "contains" => {
            if let Some(cl) = closure {
                let fn_js = lower_closure_to_arrow(cl, 1, ctx);
                return Some(format!("{recv}.some({fn_js})"));
            }
            if args.len() == 1 {
                let needle = ctx.lower_expr(&args[0].value);
                return Some(format!("{recv}.includes({needle})"));
            }
            None
        }
        "allSatisfy" => {
            let cl = closure?;
            let fn_js = lower_closure_to_arrow(cl, 1, ctx);
            Some(format!("{recv}.every({fn_js})"))
        }
        "first" => {
            let cl = closure?;
            let fn_js = lower_closure_to_arrow(cl, 1, ctx);
            Some(format!("{recv}.find({fn_js})"))
        }
        "last" => {
            let cl = closure?;
            let fn_js = lower_closure_to_arrow(cl, 1, ctx);
            Some(format!("[...{recv}].reverse().find({fn_js})"))
        }
        "firstIndex" => {
            if let Some(cl) = closure {
                let fn_js = lower_closure_to_arrow(cl, 1, ctx);
                return Some(format!(
                    "((__idx: number) => __idx >= 0 ? __idx : null)({recv}.findIndex({fn_js}))"
                ));
            }
            if let Some(of_arg) =
                args.iter().find(|a| a.label.as_deref() == Some("of") || a.label.is_none())
            {
                let needle = ctx.lower_expr(&of_arg.value);
                return Some(format!(
                    "((__idx: number) => __idx >= 0 ? __idx : null)({recv}.indexOf({needle}))"
                ));
            }
            None
        }
        "reduce" => {
            let cl = closure?;
            let init_arg = args.first()?;
            let init_js = ctx.lower_expr(&init_arg.value);
            if init_arg.label.as_deref() == Some("into") {
                // `items.reduce(into: []) { acc, el in acc.append(...) }`
                let fn_js = lower_reduce_into_closure(cl, ctx);
                Some(format!("{recv}.reduce({fn_js}, {init_js})"))
            } else {
                let fn_js = lower_closure_to_arrow(cl, 2, ctx);
                Some(format!("{recv}.reduce({fn_js}, {init_js})"))
            }
        }
        "sorted" => {
            if let Some(cl) = closure {
                let (p_sig, inner_ctx) = bind_closure_params(cl, 2, ctx);
                let pred = lower_closure_expr_body(&cl.body, &inner_ctx);
                return Some(format!("[...{recv}].sort({p_sig} => (({pred}) ? -1 : 1))"));
            }
            if args.is_empty() {
                return Some(format!(
                    "[...{recv}].sort((__a: any, __b: any) => (__a < __b ? -1 : (__a > __b ? 1 : 0)))"
                ));
            }
            None
        }
        "min" | "max" if closure.is_some() => {
            let cl = closure?;
            let (p_sig, inner_ctx) = bind_closure_params(cl, 2, ctx);
            let pred = lower_closure_expr_body(&cl.body, &inner_ctx);
            let order = if method == "min" { "-1 : 1" } else { "1 : -1" };
            Some(format!(
                "({recv}.length === 0 ? null : [...{recv}].sort({p_sig} => (({pred}) ? {order}))[0])"
            ))
        }
        // `xs.max()` / `xs.min()` on a numeric sequence (optional, `nil` when empty).
        "min" | "max" if closure.is_none() && args.is_empty() => {
            let f = if method == "min" { "Math.min" } else { "Math.max" };
            Some(format!("({recv}.length === 0 ? null : {f}(...{recv}))"))
        }
        _ => None,
    }
}

/// Lowers a `.filter { ... }` closure to an arrow function, rewriting a leading `query.isEmpty ||`
/// guard on a `String` variable to `!query ||` so the JSX repeater filter recognizer can extract
/// a typed `RepeaterInfo.filter` (`query_state_key`, `match_fields`).
fn lower_filter_closure_to_arrow(closure: &ClosureExpr, ctx: &ExprLowerContext) -> String {
    if closure.body.len() == 1 {
        let expr_opt = match &closure.body[0] {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => Some(e),
            _ => None,
        };
        if let Some(expr) = expr_opt {
            if let Some(rewritten) = rewrite_filter_empty_query_guard(expr, ctx) {
                let mut cloned = closure.clone();
                cloned.body = vec![Stmt::Expr(rewritten)];
                return lower_closure_to_arrow(&cloned, 1, ctx);
            }
        }
    }
    lower_closure_to_arrow(closure, 1, ctx)
}

fn rewrite_filter_empty_query_guard(expr: &Expr, ctx: &ExprLowerContext) -> Option<Expr> {
    use crate::ast::{BinOp, UnaryOp};
    match expr {
        Expr::Binary { op: BinOp::Or, left, right, span } => {
            if let Expr::Member { target, name, optional_chain: false, span: mspan } = left.as_ref()
            {
                if name == "isEmpty" && ctx.is_definitely_string(target) {
                    return Some(Expr::Binary {
                        op: BinOp::Or,
                        left: Box::new(Expr::Unary {
                            op: UnaryOp::Not,
                            expr: target.clone(),
                            span: *mspan,
                        }),
                        right: right.clone(),
                        span: *span,
                    });
                }
            }
            let new_left = rewrite_filter_empty_query_guard(left, ctx)?;
            Some(Expr::Binary {
                op: BinOp::Or,
                left: Box::new(new_left),
                right: right.clone(),
                span: *span,
            })
        }
        _ => None,
    }
}

/// Lowers a Swift closure (`{ item in ... }` or `{ $0.done }`) into a JS arrow function.
pub fn lower_closure_to_arrow(
    closure: &ClosureExpr,
    default_arity: usize,
    ctx: &ExprLowerContext,
) -> String {
    let (param_sig, inner_ctx) = bind_closure_params(closure, default_arity, ctx);
    let body_js = lower_closure_expr_body(&closure.body, &inner_ctx);
    if let Some(block_inner) = body_js.strip_prefix("(() => ").and_then(|s| s.strip_suffix(")()")) {
        return format!("{param_sig} => {block_inner}");
    }
    if body_js.starts_with('{') && !body_js.starts_with("{ ") {
        format!("{param_sig} => ({body_js})")
    } else if body_js.starts_with('{') {
        // Check if it's an object literal vs statement block
        if closure.body.len() == 1
            && matches!(
                closure.body[0],
                Stmt::Expr(Expr::DictLit(_, _) | Expr::Call { .. })
                    | Stmt::Return { value: Some(Expr::DictLit(_, _) | Expr::Call { .. }), .. }
            )
        {
            format!("{param_sig} => ({body_js})")
        } else {
            format!("{param_sig} => {body_js}")
        }
    } else {
        format!("{param_sig} => {body_js}")
    }
}

fn lower_reduce_into_closure(closure: &ClosureExpr, ctx: &ExprLowerContext) -> String {
    let (param_sig, inner_ctx) = bind_closure_params(closure, 2, ctx);
    let acc_name = match closure.params.first() {
        Some(ClosureParam::Single { name, .. }) => name.clone(),
        _ => "__p0".to_string(),
    };
    let mut stmts_js = Vec::new();
    let mut local_ctx = inner_ctx;
    for st in &closure.body {
        match st {
            Stmt::Expr(Expr::Call { callee, args, .. }) => {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    if matches!(target.as_ref(), Expr::Ident(id, _) if id == &acc_name)
                        && name == "append"
                        && args.len() == 1
                    {
                        let v = local_ctx.lower_expr(&args[0].value);
                        stmts_js.push(format!("{acc_name}.push({v})"));
                        continue;
                    }
                }
                stmts_js.push(local_ctx.lower_expr(match st {
                    Stmt::Expr(e) => e,
                    _ => unreachable!(),
                }));
            }
            Stmt::Assign { target, value, .. } => {
                let lhs = local_ctx.lower_expr(target);
                let rhs = local_ctx.lower_expr(value);
                stmts_js.push(format!("{lhs} = {rhs}"));
            }
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    let rhs = local_ctx.lower_expr(init);
                    local_ctx.local_vars.insert(p.name.clone());
                    stmts_js.push(format!("const {} = {rhs}", js_safe_ident(&p.name)));
                }
            }
            _ => {}
        }
    }
    stmts_js.push(format!("return {acc_name}"));
    format!("{param_sig} => {{ {}; }}", stmts_js.join("; "))
}

pub fn bind_closure_params(
    closure: &ClosureExpr,
    default_arity: usize,
    ctx: &ExprLowerContext,
) -> (String, ExprLowerContext) {
    let mut inner_ctx = ctx.clone();
    if !closure.params.is_empty() {
        let mut sig_parts = Vec::new();
        for p in &closure.params {
            match p {
                ClosureParam::Single { name, .. } => {
                    if name == "_" {
                        sig_parts.push("_: any".to_string());
                    } else {
                        inner_ctx.aliases.remove(name);
                        inner_ctx.expr_aliases.remove(name);
                        inner_ctx.element_bindings.remove(name);
                        inner_ctx.local_vars.insert(name.clone());
                        sig_parts.push(format!("{}: any", js_safe_ident(name)));
                    }
                }
                ClosureParam::Tuple(names) => {
                    for n in names {
                        if n != "_" {
                            inner_ctx.aliases.remove(n);
                            inner_ctx.expr_aliases.remove(n);
                            inner_ctx.local_vars.insert(n.clone());
                        }
                    }
                    sig_parts.push(format!("[{}]: any", names.join(", ")));
                }
            }
        }
        return (format!("({})", sig_parts.join(", ")), inner_ctx);
    }

    let max_shorthand = max_shorthand_in_stmts(&closure.body);
    let arity = match max_shorthand {
        Some(idx) => (idx + 1).max(default_arity),
        None => 0,
    };
    if arity == 0 {
        return ("()".to_string(), inner_ctx);
    }
    let mut sig_parts = Vec::new();
    for i in 0..arity {
        let pname = format!("__p{i}");
        inner_ctx.local_vars.insert(pname.clone());
        sig_parts.push(format!("{pname}: any"));
    }
    (format!("({})", sig_parts.join(", ")), inner_ctx)
}

/// Lowers a closure body used in value/predicate position (`{ !$0.done }`) into a JS expression.
pub fn lower_closure_expr_body(stmts: &[Stmt], ctx: &ExprLowerContext) -> String {
    if stmts.is_empty() {
        return "undefined".to_string();
    }
    if stmts.len() == 1 {
        match &stmts[0] {
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => return ctx.lower_expr(e),
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                let cond_js = ctx.lower_conditions(conditions);
                let mut then_ctx = ctx.clone();
                ctx.bind_let_conditions(conditions, &mut then_ctx);
                let t_js = lower_closure_expr_body(then_branch, &then_ctx);
                let e_js = if else_branch.is_empty() {
                    "null".to_string()
                } else {
                    lower_closure_expr_body(else_branch, ctx)
                };
                return format!("({cond_js} ? {t_js} : {e_js})");
            }
            Stmt::Switch { subject, cases, .. } => {
                return lower_switch_to_ternary(subject, cases, ctx);
            }
            _ => {}
        }
    }

    // Pure functional reduction: inline leading immutable `let` bindings (`!p.is_var`) or
    // early-return `if` guards so computed getters stay pure single-expression CEL!
    if let Some((first, rest)) = stmts.split_first() {
        match first {
            Stmt::Prop(p) if !p.is_var && p.init.is_some() && !stmts_mutate_var(rest, &p.name) => {
                let init_js = ctx.lower_expr(p.init.as_ref().unwrap());
                let mut next_ctx = ctx.clone();
                if !p.destructured_names.is_empty() {
                    for (i, dn) in p.destructured_names.iter().enumerate() {
                        next_ctx.local_vars.remove(dn);
                        next_ctx.expr_aliases.remove(dn);
                        next_ctx.aliases.insert(dn.clone(), format!("({init_js})[{i}]"));
                    }
                    return lower_closure_expr_body(rest, &next_ctx);
                }
                next_ctx.local_vars.remove(&p.name);
                next_ctx.aliases.insert(p.name.clone(), format!("({init_js})"));
                return lower_closure_expr_body(rest, &next_ctx);
            }
            Stmt::If { conditions, then_branch, else_branch, .. }
                if else_branch.is_empty() && branch_always_returns(then_branch) =>
            {
                let cond_js = ctx.lower_conditions(conditions);
                let mut then_ctx = ctx.clone();
                ctx.bind_let_conditions(conditions, &mut then_ctx);
                let t_js = lower_closure_expr_body(then_branch, &then_ctx);
                let e_js = lower_closure_expr_body(rest, ctx);
                return format!("({cond_js} ? {t_js} : {e_js})");
            }
            Stmt::Guard { conditions, else_branch, .. } if branch_always_returns(else_branch) => {
                let cond_js = ctx.lower_conditions(conditions);
                let e_js = lower_closure_expr_body(else_branch, ctx);
                let mut next_ctx = ctx.clone();
                ctx.bind_let_conditions(conditions, &mut next_ctx);
                let t_js = lower_closure_expr_body(rest, &next_ctx);
                return format!("({cond_js} ? {t_js} : {e_js})");
            }
            _ => {}
        }
    }

    let mut local_ctx = ctx.clone();
    let mut out = Vec::new();
    for (idx, stmt) in stmts.iter().enumerate() {
        let is_last = idx + 1 == stmts.len();
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    let v = local_ctx.lower_expr(init);
                    let kw = if p.is_var || stmts_mutate_var(&stmts[idx + 1..], &p.name) {
                        "let"
                    } else {
                        "const"
                    };
                    if !p.destructured_names.is_empty() {
                        for dn in &p.destructured_names {
                            local_ctx.aliases.remove(dn);
                            local_ctx.local_vars.insert(dn.clone());
                        }
                        out.push(format!("{kw} [{}] = {v}", p.destructured_names.join(", ")));
                        continue;
                    }
                    local_ctx.aliases.remove(&p.name);
                    local_ctx.local_vars.insert(p.name.clone());
                    out.push(format!("{kw} {} = {v}", js_safe_ident(&p.name)));
                } else if p.destructured_names.is_empty() {
                    local_ctx.aliases.remove(&p.name);
                    local_ctx.local_vars.insert(p.name.clone());
                    out.push(format!("let {}", js_safe_ident(&p.name)));
                }
            }
            Stmt::Assign { target, value, .. } => {
                let lhs = local_ctx.lower_expr(target);
                let rhs = local_ctx.lower_expr(value);
                out.push(format!("{lhs} = {rhs}"));
            }
            Stmt::Guard { conditions, else_branch, .. } => {
                let cond_js = local_ctx.lower_conditions(conditions);
                let else_js = lower_closure_expr_body(else_branch, &local_ctx);
                for c in conditions {
                    if let ConditionItem::Let { name, value, .. } = c {
                        let rhs = value
                            .as_ref()
                            .map(|v| local_ctx.lower_expr(v))
                            .unwrap_or_else(|| local_ctx.resolve_ident_js(name));
                        // Skip `const v = v` (redeclares a parameter / TDZ error).
                        if rhs != js_safe_ident(name) {
                            out.push(format!("const {} = {rhs}", js_safe_ident(name)));
                        }
                        local_ctx.aliases.remove(name);
                        local_ctx.local_vars.insert(name.clone());
                    }
                }
                out.push(format!("if (!({cond_js})) {{ return {else_js}; }}"));
            }
            Stmt::Switch { subject, cases, .. } => {
                if is_last && !switch_cases_contain_assign(cases) {
                    let sw_js = lower_switch_to_ternary(subject, cases, &local_ctx);
                    out.push(format!("return {sw_js}"));
                } else {
                    out.push(lower_switch_to_if_stmt(subject, cases, &local_ctx, is_last));
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    out.push(format!("return {}", local_ctx.lower_expr(v)));
                } else {
                    out.push("return".to_string());
                }
            }
            Stmt::For { pattern, iterable, where_clause, body, .. } => {
                let iter_js = local_ctx.lower_expr(iterable);
                let mut loop_ctx = local_ctx.clone();
                let pat_js = match pattern {
                    crate::ast::ForPattern::Single(v) => {
                        loop_ctx.aliases.remove(v);
                        loop_ctx.local_vars.insert(v.clone());
                        js_safe_ident(v)
                    }
                    crate::ast::ForPattern::Tuple(vs) => {
                        for v in vs {
                            loop_ctx.aliases.remove(v);
                            loop_ctx.local_vars.insert(v.clone());
                        }
                        format!(
                            "[{}]",
                            vs.iter().map(|v| js_safe_ident(v)).collect::<Vec<_>>().join(", ")
                        )
                    }
                };
                let mut body_parts = lower_closure_stmt_block(body, &loop_ctx, false);
                if let Some(w) = where_clause {
                    let w_js = loop_ctx.lower_expr(w);
                    body_parts.insert(0, format!("if (!({w_js})) continue"));
                }
                out.push(format!(
                    "for (const {pat_js} of {iter_js}) {{ {}; }}",
                    body_parts.join("; ")
                ));
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                let cond_js = local_ctx.lower_conditions(conditions);
                let mut then_ctx = local_ctx.clone();
                local_ctx.bind_let_conditions(conditions, &mut then_ctx);
                let then_parts = lower_closure_stmt_block(then_branch, &then_ctx, is_last);
                if else_branch.is_empty() {
                    out.push(format!("if ({cond_js}) {{ {}; }}", then_parts.join("; ")));
                } else {
                    let else_parts = lower_closure_stmt_block(else_branch, &local_ctx, is_last);
                    out.push(format!(
                        "if ({cond_js}) {{ {}; }} else {{ {}; }}",
                        then_parts.join("; "),
                        else_parts.join("; ")
                    ));
                }
            }
            Stmt::Expr(e) => {
                let v = local_ctx.lower_expr(e);
                if is_last {
                    out.push(format!("return {v}"));
                } else {
                    out.push(v);
                }
            }
            _ => {}
        }
    }
    format!("(() => {{ {}; }})()", out.join("; "))
}

fn lower_closure_stmt_block(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    implicit_return_last: bool,
) -> Vec<String> {
    let mut local_ctx = ctx.clone();
    let mut out = Vec::new();
    for (idx, stmt) in stmts.iter().enumerate() {
        let is_last = implicit_return_last && idx + 1 == stmts.len();
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    let v = local_ctx.lower_expr(init);
                    let kw = if p.is_var || stmts_mutate_var(&stmts[idx + 1..], &p.name) {
                        "let"
                    } else {
                        "const"
                    };
                    local_ctx.aliases.remove(&p.name);
                    local_ctx.local_vars.insert(p.name.clone());
                    out.push(format!("{kw} {} = {v}", js_safe_ident(&p.name)));
                } else if p.destructured_names.is_empty() {
                    local_ctx.aliases.remove(&p.name);
                    local_ctx.local_vars.insert(p.name.clone());
                    out.push(format!("let {}", js_safe_ident(&p.name)));
                }
            }
            Stmt::Assign { target, op, value, .. } => {
                let lhs = local_ctx.lower_expr(target);
                let rhs = local_ctx.lower_expr(value);
                let js_op = match op {
                    crate::ast::AssignOp::Assign => "=",
                    crate::ast::AssignOp::AddAssign => "+=",
                    crate::ast::AssignOp::SubAssign => "-=",
                    crate::ast::AssignOp::MulAssign => "*=",
                    crate::ast::AssignOp::DivAssign => "/=",
                    crate::ast::AssignOp::RemAssign => "%=",
                };
                out.push(format!("{lhs} {js_op} {rhs}"));
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    out.push(format!("return {}", local_ctx.lower_expr(v)));
                } else {
                    out.push("return".to_string());
                }
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                let cond_js = local_ctx.lower_conditions(conditions);
                let mut then_ctx = local_ctx.clone();
                local_ctx.bind_let_conditions(conditions, &mut then_ctx);
                let then_parts = lower_closure_stmt_block(then_branch, &then_ctx, is_last);
                if else_branch.is_empty() {
                    out.push(format!("if ({cond_js}) {{ {}; }}", then_parts.join("; ")));
                } else {
                    let else_parts = lower_closure_stmt_block(else_branch, &local_ctx, is_last);
                    out.push(format!(
                        "if ({cond_js}) {{ {}; }} else {{ {}; }}",
                        then_parts.join("; "),
                        else_parts.join("; ")
                    ));
                }
            }
            Stmt::Switch { subject, cases, .. } => {
                if is_last && !switch_cases_contain_assign(cases) {
                    let sw_js = lower_switch_to_ternary(subject, cases, &local_ctx);
                    out.push(format!("return {sw_js}"));
                } else {
                    out.push(lower_switch_to_if_stmt(subject, cases, &local_ctx, is_last));
                }
            }
            Stmt::Expr(e) => {
                let v = local_ctx.lower_expr(e);
                if is_last {
                    out.push(format!("return {v}"));
                } else {
                    out.push(v);
                }
            }
            _ => {}
        }
    }
    out
}

fn switch_cases_contain_assign(cases: &[crate::ast::SwitchCase]) -> bool {
    fn stmts_have_assign(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|s| match s {
            Stmt::Assign { .. } => true,
            Stmt::If { then_branch, else_branch, .. } => {
                stmts_have_assign(then_branch) || stmts_have_assign(else_branch)
            }
            Stmt::Switch { cases, .. } => switch_cases_contain_assign(cases),
            Stmt::For { body, .. } => stmts_have_assign(body),
            _ => false,
        })
    }
    cases.iter().any(|c| stmts_have_assign(&c.body))
}

fn lower_switch_to_if_stmt(
    subject: &Expr,
    cases: &[crate::ast::SwitchCase],
    ctx: &ExprLowerContext,
    implicit_return_last: bool,
) -> String {
    let subj_js = ctx.lower_expr(subject);
    let mut default_parts: Option<Vec<String>> = None;
    let mut cond_arms: Vec<(String, Vec<String>)> = Vec::new();
    for case in cases {
        let body_parts = lower_closure_stmt_block(&case.body, ctx, implicit_return_last);
        if case.is_default || case.items.is_empty() {
            default_parts = Some(body_parts);
            continue;
        }
        let mut pat_conds = Vec::new();
        for (pat, guard_opt) in &case.items {
            let p_cond = ctx.lower_switch_pattern_cond(&subj_js, pat);
            if let Some(guard) = guard_opt {
                let g_js = ctx.lower_expr(guard);
                pat_conds.push(format!("(({p_cond}) && ({g_js}))"));
            } else {
                pat_conds.push(p_cond);
            }
        }
        let combined = pat_conds.join(" || ");
        cond_arms.push((combined, body_parts));
    }
    let mut pieces = Vec::new();
    for (idx, (cond, parts)) in cond_arms.iter().enumerate() {
        let prefix = if idx == 0 { "if" } else { "else if" };
        pieces.push(format!("{prefix} ({cond}) {{ {}; }}", parts.join("; ")));
    }
    if let Some(def) = default_parts {
        if pieces.is_empty() {
            return def.join("; ");
        }
        pieces.push(format!("else {{ {}; }}", def.join("; ")));
    }
    pieces.join(" ")
}

fn lower_switch_to_ternary(
    subject: &Expr,
    cases: &[crate::ast::SwitchCase],
    ctx: &ExprLowerContext,
) -> String {
    let subj_js = ctx.lower_expr(subject);
    let mut fallback = "null".to_string();
    let mut cond_arms: Vec<(String, String)> = Vec::new();
    for case in cases {
        let arm_js = lower_closure_expr_body(&case.body, ctx);
        if case.is_default || case.items.is_empty() {
            fallback = arm_js;
            continue;
        }
        let mut pat_conds = Vec::new();
        for (pat, guard_opt) in &case.items {
            let p_cond = ctx.lower_switch_pattern_cond(&subj_js, pat);
            if let Some(guard) = guard_opt {
                let g_js = ctx.lower_expr(guard);
                pat_conds.push(format!("(({p_cond}) && ({g_js}))"));
            } else {
                pat_conds.push(p_cond);
            }
        }
        let combined = pat_conds.join(" || ");
        cond_arms.push((combined, arm_js));
    }
    cond_arms
        .into_iter()
        .rev()
        .fold(fallback, |acc, (cond, arm)| format!("({cond} ? {arm} : {acc})"))
}

fn branch_always_returns(stmts: &[Stmt]) -> bool {
    matches!(stmts.last(), Some(Stmt::Return { .. }))
}

fn stmts_mutate_var(stmts: &[Stmt], name: &str) -> bool {
    for s in stmts {
        match s {
            Stmt::Assign { target: Expr::Ident(id, _), .. } if id == name => return true,
            Stmt::If { then_branch, else_branch, .. } => {
                if stmts_mutate_var(then_branch, name) || stmts_mutate_var(else_branch, name) {
                    return true;
                }
            }
            Stmt::Guard { else_branch, .. } if stmts_mutate_var(else_branch, name) => return true,
            Stmt::Switch { cases, .. } => {
                if cases.iter().any(|c| stmts_mutate_var(&c.body, name)) {
                    return true;
                }
            }
            Stmt::For { body, .. } if stmts_mutate_var(body, name) => return true,
            _ => {}
        }
    }
    false
}

fn max_shorthand_in_stmts(stmts: &[Stmt]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for s in stmts {
        if let Some(v) = max_shorthand_in_stmt(s) {
            best = Some(best.map_or(v, |b| b.max(v)));
        }
    }
    best
}

fn max_shorthand_in_stmt(stmt: &Stmt) -> Option<usize> {
    match stmt {
        Stmt::Prop(p) => p.init.as_ref().and_then(max_shorthand_in_expr),
        Stmt::Assign { target, value, .. } => {
            merge_opt_max(max_shorthand_in_expr(target), max_shorthand_in_expr(value))
        }
        Stmt::If { conditions, then_branch, else_branch, .. } => {
            let mut m = None;
            for c in conditions {
                if let ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } = c
                {
                    m = merge_opt_max(m, max_shorthand_in_expr(e));
                }
            }
            m = merge_opt_max(m, max_shorthand_in_stmts(then_branch));
            merge_opt_max(m, max_shorthand_in_stmts(else_branch))
        }
        Stmt::Guard { conditions, else_branch, .. } => {
            let mut m = None;
            for c in conditions {
                if let ConditionItem::Bool(e)
                | ConditionItem::Let { value: Some(e), .. }
                | ConditionItem::Case { value: e, .. } = c
                {
                    m = merge_opt_max(m, max_shorthand_in_expr(e));
                }
            }
            merge_opt_max(m, max_shorthand_in_stmts(else_branch))
        }
        Stmt::Switch { subject, cases, .. } => {
            let mut m = max_shorthand_in_expr(subject);
            for case in cases {
                for (_, guard_opt) in &case.items {
                    if let Some(g) = guard_opt {
                        m = merge_opt_max(m, max_shorthand_in_expr(g));
                    }
                }
                m = merge_opt_max(m, max_shorthand_in_stmts(&case.body));
            }
            m
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Expr(e) => max_shorthand_in_expr(e),
        _ => None,
    }
}

fn max_shorthand_in_expr(expr: &Expr) -> Option<usize> {
    match expr {
        Expr::ClosureShorthand(idx, _) => Some(*idx),
        Expr::StringTemplate(parts, _) => {
            let mut m = None;
            for p in parts {
                if let crate::ast::StringPart::Interpolation(sub) = p {
                    m = merge_opt_max(m, max_shorthand_in_expr(sub));
                }
            }
            m
        }
        Expr::ArrayLit(items, _) => {
            items.iter().fold(None, |acc, e| merge_opt_max(acc, max_shorthand_in_expr(e)))
        }
        Expr::DictLit(pairs, _) => pairs.iter().fold(None, |acc, (k, v)| {
            merge_opt_max(acc, merge_opt_max(max_shorthand_in_expr(k), max_shorthand_in_expr(v)))
        }),
        Expr::Tuple(elems, _) => {
            elems.iter().fold(None, |acc, (_, e)| merge_opt_max(acc, max_shorthand_in_expr(e)))
        }
        Expr::Binding { target, .. }
        | Expr::Unary { expr: target, .. }
        | Expr::IsType { expr: target, .. }
        | Expr::TypeCast { expr: target, .. }
        | Expr::Try { expr: target, .. }
        | Expr::Await { expr: target, .. }
        | Expr::Member { target, .. } => max_shorthand_in_expr(target),
        Expr::Subscript { target, args, .. } => {
            args.iter().fold(max_shorthand_in_expr(target), |acc, a| {
                merge_opt_max(acc, max_shorthand_in_expr(&a.value))
            })
        }
        Expr::Binary { left, right, .. } => {
            merge_opt_max(max_shorthand_in_expr(left), max_shorthand_in_expr(right))
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => merge_opt_max(
            max_shorthand_in_expr(cond),
            merge_opt_max(max_shorthand_in_expr(then_expr), max_shorthand_in_expr(else_expr)),
        ),
        Expr::Call { callee, args, .. } => {
            // Do NOT descend into nested `trailing_closure` or `Expr::Closure` because inner
            // closures have their own `$0`!
            args.iter().fold(max_shorthand_in_expr(callee), |acc, a| {
                merge_opt_max(acc, max_shorthand_in_expr(&a.value))
            })
        }
        Expr::Closure(_) => None,
        _ => None,
    }
}

fn merge_opt_max(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.max(y)),
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}
