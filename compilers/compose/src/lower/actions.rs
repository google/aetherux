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

//! Lowers Compose event and action DSL expressions (`setState`, `updateState`,
//! `toggleState`, `actions(...)`, `dispatchAction`, `fetchResource`,
//! `navigate`, `goBack`, `openDialog`, `closeDialog`, `alert`, `confirm`,
//! `showToast`, `copyToClipboard`, `shareSheet`, `haptic`, `focus`, `blur`,
//! `scrollTo`, `scrollBy`, `scrollIntoView`, `openUrl`, `rememberEntity`
//! updaters, and Kotlin lambda blocks) into canonical TSX event handler arrow functions.

use crate::ast::{AssignOp, BinOp, CallArg, Expr, LambdaExpr, LambdaParam, Stmt, UnaryOp};
use crate::expr::{quote_js_string, ExprLowerContext};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// Lowers the statements inside a `.also { ... }` block into a `;`-joined JS statement string.
pub fn lower_also_block(stmts: &[Stmt], ctx: &ExprLowerContext) -> String {
    lower_action_stmt_block(stmts, ctx, &ExtractedHooks::default()).join("; ")
}

/// Lowers an action expression or lambda into a TSX arrow function string
/// suitable for `onClick={...}`, `onChange={...}`, etc.
pub fn lower_action_handler(
    expr: &Expr,
    event_attr: &str,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let expr = ctx.resolve_expr(expr);
    // 1. Check special standalone action combinators that return a complete handler
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if matches!(name.as_str(), "debounce" | "throttle") {
                let ms = args
                    .first()
                    .map(|a| ctx.lower_expr(&a.value))
                    .unwrap_or_else(|| "250".to_string());
                let inner = lower_action_handler(target, event_attr, ctx, hooks);
                return format!("{name}({inner}, {ms})");
            }
        }
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            match fn_name.as_str() {
                "debounce" | "throttle" if args.len() >= 2 => {
                    let inner = lower_action_handler(&args[0].value, event_attr, ctx, hooks);
                    let ms = ctx.lower_expr(&args[1].value);
                    return format!("{fn_name}({inner}, {ms})");
                }
                "preventDefault" => {
                    return "(e: any) => { e.preventDefault(); }".to_string();
                }
                _ => {}
            }
        }
    }

    // 2. Lambda expression `{ ... }` or inlined `@Composable` helper callback parameter
    if let Expr::Ident(id, _) = expr {
        if let Some((slot_lambda, caller_ctx)) = ctx.slot_lambdas.get(id) {
            return lower_lambda_action(slot_lambda, event_attr, caller_ctx, hooks);
        }
    }
    if let Expr::Lambda(lambda) = expr {
        return lower_lambda_action(lambda, event_attr, ctx, hooks);
    }

    // 3. Action DSL call (`setState(...)`, `actions(...)`, `router.push(...)`, etc.)
    let mut local_ctx = ctx.clone();
    let mut stmts = Vec::new();
    lower_action_expr_into_stmts(expr, &mut local_ctx, hooks, &mut stmts);
    let body = stmts.join("; ");
    if (event_attr == "onKeyDown" && !body.contains(".key")) || event_attr == "onImeAction" {
        return format!("(e: any) => {{ if (e.key === 'Enter') {{ {body}; }} }}");
    }
    let needs_event = references_event_param(&body) || event_attr == "onSubmit";
    let param_sig = if needs_event { "(e: any)" } else { "()" };
    if stmts.len() <= 1 && !body.contains('\n') && !is_js_stmt_requiring_braces(&body) {
        format!("{param_sig} => {}", body.trim_end_matches(';'))
    } else {
        format!("{param_sig} => {{ {body}; }}")
    }
}

fn is_js_stmt_requiring_braces(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with("if ")
        || t.starts_with("if(")
        || t.starts_with("const ")
        || t.starts_with("let ")
        || t.starts_with("for ")
        || t.starts_with("for(")
        || t.starts_with("while ")
        || t.starts_with("while(")
        || t.starts_with("switch ")
        || t.starts_with("switch(")
        || t.starts_with("try ")
        || t.starts_with("try{")
        || t.starts_with("return")
}

fn first_lambda_param_name(lambda: &LambdaExpr) -> Option<&str> {
    match lambda.params.first()? {
        LambdaParam::Single(s) => Some(s.as_str()),
        LambdaParam::Destructured(names) => names.first().map(String::as_str),
    }
}

fn lower_lambda_action(
    lambda: &LambdaExpr,
    event_attr: &str,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let mut inner_ctx = ctx.clone();
    let is_value_change = matches!(event_attr, "onValueChange" | "onChange");
    let is_checked_change = event_attr == "onCheckedChange";

    let mut force_event_param = false;
    let mut use_implicit_it = false;
    if is_value_change {
        let param_name = first_lambda_param_name(lambda).unwrap_or("it");
        if param_name != "e" && param_name != "event" {
            inner_ctx.aliases.insert(param_name.to_string(), "e.target.value".to_string());
            force_event_param = true;
        }
    } else if is_checked_change {
        let param_name = first_lambda_param_name(lambda).unwrap_or("it");
        if param_name != "e" && param_name != "event" {
            inner_ctx.aliases.insert(param_name.to_string(), "e.target.checked".to_string());
            force_event_param = true;
        }
    } else if lambda.params.is_empty()
        && matches!(
            event_attr,
            "execute" | "onToolCall" | "onMessage" | "onContextUpdate" | "onOpenLink" | "onError"
        )
        && stmts_reference_ident(&lambda.body, "it")
    {
        inner_ctx.local_vars.insert("it".to_string());
        use_implicit_it = true;
    } else {
        for param in &lambda.params {
            match param {
                LambdaParam::Single(p) => {
                    inner_ctx.local_vars.insert(p.clone());
                }
                LambdaParam::Destructured(names) => {
                    for p in names {
                        inner_ctx.local_vars.insert(p.clone());
                    }
                }
            }
        }
    }

    let mut stmts = lower_action_stmt_block(&lambda.body, &inner_ctx, hooks);
    if matches!(event_attr, "execute" | "onToolCall") && stmts.len() > 1 {
        if let Some(last) = stmts.last_mut() {
            if !last.starts_with("return ") && is_pure_value_js(last) {
                *last = format!("return {last}");
            }
        }
    }
    let body = stmts.join("; ");
    // A stock `KeyboardActions(onDone = { ... })` key: the field's Enter key on the web.
    if event_attr == "onImeAction" {
        if body.trim().is_empty() {
            return "() => {}".to_string();
        }
        return format!("(e: any) => {{ if (e.key === 'Enter') {{ {body}; }} }}");
    }
    let needs_event =
        force_event_param || references_event_param(&body) || event_attr == "onSubmit";

    let param_sig = if needs_event {
        "(e: any)".to_string()
    } else if use_implicit_it {
        "(it: any)".to_string()
    } else if !lambda.params.is_empty() && !is_value_change && !is_checked_change {
        let names: Vec<String> = lambda
            .params
            .iter()
            .map(|p| match p {
                LambdaParam::Single(s) => format!("{s}: any"),
                LambdaParam::Destructured(v) => format!("[{}]: any", v.join(", ")),
            })
            .collect();
        format!("({})", names.join(", "))
    } else {
        "()".to_string()
    };

    if stmts.len() == 1 && body.starts_with("return ") {
        let expr = body.trim_start_matches("return ").trim_end_matches(';').trim();
        if expr.is_empty() {
            format!("{param_sig} => {{}}")
        } else if expr.starts_with('{') {
            format!("{param_sig} => ({expr})")
        } else {
            format!("{param_sig} => {expr}")
        }
    } else if stmts.len() == 1 && !is_js_stmt_requiring_braces(&body) {
        let expr = body.trim_end_matches(';').trim();
        if expr.starts_with('{') {
            format!("{param_sig} => ({expr})")
        } else {
            format!("{param_sig} => {expr}")
        }
    } else {
        format!("{param_sig} => {{ {body}; }}")
    }
}

pub fn lower_action_stmt_block(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut local_ctx = ctx.clone();
    for (idx, stmt) in stmts.iter().enumerate() {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init @ Expr::Lambda(_)) = &prop.init {
                    local_ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                    continue;
                }
                if let Some(Expr::Binary { op: BinOp::Elvis, left, right, .. }) = &prop.init {
                    if let Expr::Call { callee, args, .. } = right.as_ref() {
                        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "__aether_return") {
                            let kw = if prop.is_var { "let" } else { "const" };
                            let lhs_js = local_ctx.lower_expr(left);
                            let ret_js = args
                                .first()
                                .map(|a| format!(" {}", local_ctx.lower_expr(&a.value)))
                                .unwrap_or_default();
                            local_ctx.local_vars.insert(prop.name.clone());
                            out.push(format!(
                                "{kw} {} = {lhs_js}; if ({} == null || Number.isNaN({})) {{ return{ret_js}; }}",
                                prop.name, prop.name, prop.name
                            ));
                            continue;
                        }
                    }
                }
                local_ctx.local_vars.insert(prop.name.clone());
                local_ctx.aliases.remove(&prop.name);
                local_ctx.expr_aliases.remove(&prop.name);
                if let Some(init) = &prop.init {
                    if local_ctx.is_list_expr(init) {
                        local_ctx.list_vars.insert(prop.name.clone());
                    }
                    if local_ctx.is_int_expr(init)
                        || matches!(prop.type_ann.as_deref(), Some("Int" | "Long"))
                    {
                        local_ctx.int_vars.insert(prop.name.clone());
                    } else {
                        local_ctx.int_vars.remove(&prop.name);
                    }
                }
                let kw = if prop.is_var { "let" } else { "const" };
                let init_js = prop
                    .init
                    .as_ref()
                    .map(|e| lower_action_init_expr(e, &local_ctx, hooks))
                    .unwrap_or_else(|| "undefined".to_string());
                if !prop.destructured_names.is_empty() {
                    if let Some(init) = &prop.init {
                        let tmp_var = format!("__destruct_{}", prop.name);
                        out.push(format!("const {tmp_var} = {init_js}"));
                        local_ctx.bind_destructured_prop(&prop.destructured_names, init, &tmp_var);
                        continue;
                    }
                }
                out.push(format!("{kw} {} = {init_js}", prop.name));
            }
            Stmt::LocalFun(f) => {
                local_ctx.helper_funs.insert(f.name.clone(), f.clone());
                let mutates = !crate::lower::collect_mutated_state_keys_in_fun(
                    f,
                    &local_ctx.helper_funs,
                    hooks,
                )
                .is_empty();
                if crate::lower::fun_is_recursive_in_map(f, &local_ctx.helper_funs)
                    || !can_inline_action_helper_safely(f)
                    || !crate::expr::can_inline_helper_as_expr(f)
                    || mutates
                {
                    out.push(crate::lower::lower_js_helper_fn_with_hooks(
                        f,
                        &local_ctx,
                        Some(hooks),
                        "",
                    ));
                }
            }
            Stmt::Assign { target, op, value, .. } => {
                if let Expr::Member { target: inner, name: prop_name, .. } = target {
                    if let Expr::Ident(recv_name, _) = inner.as_ref() {
                        if hooks.handle_vars.get(recv_name).is_some_and(|(k, _)| k == "exo_player")
                        {
                            match prop_name.as_str() {
                                "volume" => {
                                    out.push(format!(
                                        "{recv_name}.setVolume({})",
                                        local_ctx.lower_expr(value)
                                    ));
                                    continue;
                                }
                                "playWhenReady" => {
                                    match crate::expr::const_fold::eval_static_bool(
                                        value, &local_ctx,
                                    ) {
                                        Some(true) => out.push(format!("{recv_name}.play()")),
                                        Some(false) => out.push(format!("{recv_name}.pause()")),
                                        None => {
                                            let cond_js = local_ctx.lower_expr(value);
                                            out.push(format!(
                                                "if ({cond_js}) {{ {recv_name}.play(); }} else {{ {recv_name}.pause(); }}"
                                            ));
                                        }
                                    }
                                    continue;
                                }
                                "playbackParameters" => {
                                    if let Expr::Call { callee, args, .. } =
                                        local_ctx.resolve_expr(value)
                                    {
                                        if matches!(
                                            callee.as_ref(),
                                            Expr::Ident(n, _) if n == "PlaybackParameters"
                                        ) {
                                            if let Some(speed) = find_arg(args, "speed", Some(0)) {
                                                out.push(format!(
                                                    "{recv_name}.setPlaybackRate({})",
                                                    local_ctx.lower_expr(speed)
                                                ));
                                                continue;
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                let state_var = match target {
                    Expr::Ident(name, _) => Some(name.as_str()),
                    Expr::Member { target: inner, name, .. } if name == "value" => {
                        match inner.as_ref() {
                            Expr::Ident(n, _) => Some(n.as_str()),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(sv) = state_var {
                    let canonical = hooks.resolve_state_ident(sv);
                    if !local_ctx.local_vars.contains(sv)
                        && (hooks.state_keys.contains(canonical)
                            || hooks.var_to_state_ident.contains_key(sv))
                    {
                        let setter = hooks.setter_for(sv);
                        let rhs = local_ctx.lower_expr(value);
                        let cur = local_ctx
                            .aliases
                            .get(sv)
                            .or_else(|| local_ctx.aliases.get(canonical))
                            .map(String::as_str)
                            .unwrap_or(canonical);
                        let new_val = match op {
                            AssignOp::Assign => rhs,
                            AssignOp::AddAssign => {
                                if local_ctx.list_vars.contains(sv)
                                    || local_ctx.list_vars.contains(canonical)
                                {
                                    if local_ctx.is_list_expr(value) {
                                        format!("[...{cur}, ...{rhs}]")
                                    } else {
                                        format!("[...{cur}, {rhs}]")
                                    }
                                } else {
                                    format!("{cur} + ({rhs})")
                                }
                            }
                            AssignOp::SubAssign => format!("{cur} - ({rhs})"),
                            AssignOp::MulAssign => format!("{cur} * ({rhs})"),
                            AssignOp::DivAssign => format!("{cur} / ({rhs})"),
                            AssignOp::RemAssign => format!("{cur} % ({rhs})"),
                        };
                        out.push(format!("{setter}({new_val})"));
                        local_ctx.local_vars.remove(sv);
                        local_ctx.aliases.insert(sv.to_string(), format!("({new_val})"));
                        if canonical != sv {
                            local_ctx.local_vars.remove(canonical);
                            local_ctx.aliases.insert(canonical.to_string(), format!("({new_val})"));
                        }
                        continue;
                    }
                }
                if let Expr::Index { target: coll_target, index: idx_expr, .. } = target {
                    if let Expr::Ident(sv, _) = coll_target.as_ref() {
                        let canonical = hooks.resolve_state_ident(sv);
                        if !local_ctx.local_vars.contains(sv)
                            && (hooks.state_keys.contains(canonical)
                                || hooks.var_to_state_ident.contains_key(sv))
                        {
                            let setter = hooks.setter_for(sv);
                            let idx_js = local_ctx.lower_expr(idx_expr);
                            let rhs_js = local_ctx.lower_expr(value);
                            let cur = local_ctx
                                .aliases
                                .get(sv)
                                .or_else(|| local_ctx.aliases.get(canonical))
                                .map(String::as_str)
                                .unwrap_or(canonical);
                            let elem_rhs = match op {
                                AssignOp::Assign => rhs_js,
                                AssignOp::AddAssign => format!("(__v + ({rhs_js}))"),
                                AssignOp::SubAssign => format!("(__v - ({rhs_js}))"),
                                AssignOp::MulAssign => format!("(__v * ({rhs_js}))"),
                                AssignOp::DivAssign => format!("(__v / ({rhs_js}))"),
                                AssignOp::RemAssign => format!("(__v % ({rhs_js}))"),
                            };
                            let new_val = format!(
                                "{cur}.map((__v: any, __i: number) => __i === {idx_js} ? {elem_rhs} : __v)"
                            );
                            out.push(format!("{setter}({new_val})"));
                            local_ctx.local_vars.remove(sv);
                            local_ctx.aliases.insert(sv.to_string(), format!("({new_val})"));
                            if canonical != sv {
                                local_ctx.local_vars.remove(canonical);
                                local_ctx
                                    .aliases
                                    .insert(canonical.to_string(), format!("({new_val})"));
                            }
                            continue;
                        }
                    } else if let Expr::Index { target: outer_coll, index: row_idx_expr, .. } =
                        coll_target.as_ref()
                    {
                        if let Expr::Ident(sv, _) = outer_coll.as_ref() {
                            let canonical = hooks.resolve_state_ident(sv);
                            if !local_ctx.local_vars.contains(sv)
                                && (hooks.state_keys.contains(canonical)
                                    || hooks.var_to_state_ident.contains_key(sv))
                            {
                                let setter = hooks.setter_for(sv);
                                let r_js = local_ctx.lower_expr(row_idx_expr);
                                let c_js = local_ctx.lower_expr(idx_expr);
                                let rhs_js = local_ctx.lower_expr(value);
                                let cur = local_ctx
                                    .aliases
                                    .get(sv)
                                    .or_else(|| local_ctx.aliases.get(canonical))
                                    .map(String::as_str)
                                    .unwrap_or(canonical);
                                let new_val = format!(
                                    "{cur}.map((__row: any, __r: number) => __r === {r_js} ? __row.map((__v: any, __c: number) => __c === {c_js} ? {rhs_js} : __v) : __row)"
                                );
                                out.push(format!("{setter}({new_val})"));
                                local_ctx.local_vars.remove(sv);
                                local_ctx.aliases.insert(sv.to_string(), format!("({new_val})"));
                                if canonical != sv {
                                    local_ctx.local_vars.remove(canonical);
                                    local_ctx
                                        .aliases
                                        .insert(canonical.to_string(), format!("({new_val})"));
                                }
                                continue;
                            }
                        }
                    }
                }
                let lhs = local_ctx.lower_expr(target);
                let rhs = local_ctx.lower_expr(value);
                let op_str = match op {
                    AssignOp::Assign => "=",
                    AssignOp::AddAssign => "+=",
                    AssignOp::SubAssign => "-=",
                    AssignOp::MulAssign => "*=",
                    AssignOp::DivAssign => "/=",
                    AssignOp::RemAssign => "%=",
                };
                out.push(format!("{lhs} {op_str} {rhs}"));
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if let Some(static_cond) =
                    crate::expr::const_fold::eval_static_bool(cond, &local_ctx)
                {
                    if static_cond {
                        if matches!(then_branch.last(), Some(Stmt::Return { value: None, .. })) {
                            let early_slice = &then_branch[..then_branch.len() - 1];
                            out.extend(lower_action_stmt_block(early_slice, &local_ctx, hooks));
                            break;
                        }
                        out.extend(lower_action_stmt_block(then_branch, &local_ctx, hooks));
                    } else if !else_branch.is_empty() {
                        out.extend(lower_action_stmt_block(else_branch, &local_ctx, hooks));
                    }
                    continue;
                }
                // Early-return guard transformation: `if (cond) { early; return }; rest...`
                if else_branch.is_empty()
                    && idx + 1 < stmts.len()
                    && matches!(then_branch.last(), Some(Stmt::Return { value: None, .. }))
                {
                    let cond_js = local_ctx.lower_expr(cond);
                    let early_slice = &then_branch[..then_branch.len() - 1];
                    let rest_stmts = lower_action_stmt_block(&stmts[idx + 1..], &local_ctx, hooks);
                    let rest_js = rest_stmts.join("; ");
                    if early_slice.is_empty() {
                        out.push(format!("if (!({cond_js})) {{ {rest_js}; }}"));
                    } else {
                        let early_stmts = lower_action_stmt_block(early_slice, &local_ctx, hooks);
                        let early_js = early_stmts.join("; ");
                        out.push(format!("if ({cond_js}) {{ {early_js}; }} else {{ {rest_js}; }}"));
                    }
                    break;
                }
                let cond_js = local_ctx.lower_expr(cond);
                let then_stmts = lower_action_stmt_block(then_branch, &local_ctx, hooks);
                let then_js = then_stmts.join("; ");
                if else_branch.is_empty() {
                    out.push(format!("if ({cond_js}) {{ {then_js}; }}"));
                } else {
                    let else_stmts = lower_action_stmt_block(else_branch, &local_ctx, hooks);
                    let else_js = else_stmts.join("; ");
                    out.push(format!("if ({cond_js}) {{ {then_js}; }} else {{ {else_js}; }}"));
                }
            }
            Stmt::When { subject, branches, .. } => {
                let subj_js = subject.as_ref().map(|s| local_ctx.lower_expr(s));
                let mut chain = String::new();
                for (b_idx, branch) in branches.iter().enumerate() {
                    let body_stmts = lower_action_stmt_block(&branch.body, &local_ctx, hooks);
                    let body_js = body_stmts.join("; ");
                    if branch.is_else || branch.conditions.is_empty() {
                        if chain.is_empty() {
                            chain.push_str(&format!("{body_js}"));
                        } else {
                            chain.push_str(&format!(" else {{ {body_js}; }}"));
                        }
                        break;
                    }
                    let conds: Vec<String> = branch
                        .conditions
                        .iter()
                        .map(|c| match c {
                            crate::ast::WhenCond::Expr(e) => {
                                let rhs = local_ctx.lower_expr(e);
                                if let Some(s) = &subj_js {
                                    format!("({s} === {rhs})")
                                } else {
                                    rhs
                                }
                            }
                            crate::ast::WhenCond::In { negated, expr } => {
                                let s = subj_js.as_deref().unwrap_or("true");
                                local_ctx.lower_in_condition(s, expr, *negated)
                            }
                            crate::ast::WhenCond::Is { .. } => "true".to_string(),
                        })
                        .collect();
                    let cond_str = conds.join(" || ");
                    if b_idx == 0 {
                        chain.push_str(&format!("if ({cond_str}) {{ {body_js}; }}"));
                    } else {
                        chain.push_str(&format!(" else if ({cond_str}) {{ {body_js}; }}"));
                    }
                }
                if !chain.is_empty() {
                    out.push(chain);
                }
            }
            Stmt::For { vars, iterable, body, .. } => {
                if let Some(mapped_call) =
                    try_lower_for_loop_as_state_map(vars, body, &mut local_ctx, hooks)
                {
                    out.push(mapped_call);
                    continue;
                }
                let mut iter_ctx = local_ctx.clone();
                for v in vars {
                    iter_ctx.local_vars.insert(v.clone());
                    iter_ctx.top_level_derived_vars.remove(v);
                    iter_ctx.expr_aliases.remove(v);
                    iter_ctx.aliases.remove(v);
                }
                let header = crate::lower::format_js_for_header(vars, iterable, &local_ctx);
                let body_stmts = lower_action_stmt_block(body, &iter_ctx, hooks);
                out.push(format!("for ({header}) {{ {}; }}", body_stmts.join("; ")));
            }
            Stmt::While { cond, body, .. } => {
                let cond_js = local_ctx.lower_expr(cond);
                let body_stmts = lower_action_stmt_block(body, &local_ctx, hooks);
                out.push(format!("while ({cond_js}) {{ {}; }}", body_stmts.join("; ")));
            }
            Stmt::Expr(expr) => {
                if let Some(loop_stmt) = crate::lower::try_desugar_loop_call_stmt(expr) {
                    out.extend(lower_action_stmt_block(&[loop_stmt], &local_ctx, hooks));
                    continue;
                }
                lower_action_expr_into_stmts(expr, &mut local_ctx, hooks, &mut out);
            }
            Stmt::Return { value: Some(expr), .. } => {
                let mut sub = Vec::new();
                lower_action_expr_into_stmts(expr, &mut local_ctx, hooks, &mut sub);
                if sub.len() == 1 && is_pure_value_js(&sub[0]) {
                    out.push(format!("return {}", sub[0]));
                } else {
                    out.extend(sub);
                }
            }
            Stmt::Return { value: None, .. } => {}
        }
    }
    out
}

fn try_lower_for_loop_as_state_map(
    vars: &[String],
    body: &[Stmt],
    local_ctx: &mut ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    if vars.is_empty() || vars.len() > 2 || body.is_empty() {
        return None;
    }
    let idx_var = &vars[0];
    let item_param = vars.get(1).map(String::as_str).unwrap_or("__v");

    let mut map_ctx = local_ctx.clone();
    map_ctx.local_vars.insert(idx_var.clone());
    map_ctx.int_vars.insert(idx_var.clone());
    map_ctx.local_vars.insert(item_param.to_string());

    let mut cursor = 0usize;
    while cursor + 1 < body.len() {
        let Stmt::Prop(prop) = &body[cursor] else {
            return None;
        };
        if prop.is_var || !prop.destructured_names.is_empty() {
            return None;
        }
        let init = prop.init.as_ref()?;
        let init_js = map_ctx.lower_expr(init);
        map_ctx.local_vars.remove(&prop.name);
        map_ctx.aliases.insert(prop.name.clone(), format!("({init_js})"));
        map_ctx.expr_aliases.insert(prop.name.clone(), init.clone());
        cursor += 1;
    }

    let extract_indexed_assign = |stmt: &Stmt| -> Option<(String, Expr)> {
        if let Stmt::Assign {
            target: Expr::Index { target: coll_target, index: idx_expr, .. },
            op: AssignOp::Assign,
            value,
            ..
        } = stmt
        {
            if matches!(idx_expr.as_ref(), Expr::Ident(id, _) if id == idx_var) {
                if let Expr::Ident(sv, _) = coll_target.as_ref() {
                    let canonical = hooks.resolve_state_ident(sv);
                    if hooks.state_keys.contains(canonical)
                        || hooks.var_to_state_ident.contains_key(sv)
                    {
                        return Some((sv.clone(), value.clone()));
                    }
                }
            }
        }
        None
    };

    let (sv, map_body_js) = match &body[cursor] {
        stmt @ Stmt::Assign { .. } => {
            let (sv, value) = extract_indexed_assign(stmt)?;
            (sv, map_ctx.lower_expr(&value))
        }
        Stmt::If { cond, then_branch, else_branch, .. } if then_branch.len() == 1 => {
            let (sv, then_val) = extract_indexed_assign(&then_branch[0])?;
            let cond_js = map_ctx.lower_expr(cond);
            let then_js = map_ctx.lower_expr(&then_val);
            let else_js = if else_branch.is_empty() {
                item_param.to_string()
            } else if else_branch.len() == 1 {
                let (else_sv, else_val) = extract_indexed_assign(&else_branch[0])?;
                if else_sv != sv {
                    return None;
                }
                map_ctx.lower_expr(&else_val)
            } else {
                return None;
            };
            (sv, format!("({cond_js}) ? ({then_js}) : ({else_js})"))
        }
        _ => return None,
    };

    let canonical = hooks.resolve_state_ident(&sv);
    let setter = hooks.setter_for(&sv);
    let cur = local_ctx
        .aliases
        .get(&sv)
        .or_else(|| local_ctx.aliases.get(canonical))
        .cloned()
        .unwrap_or_else(|| canonical.to_string());
    let new_val = format!("{cur}.map(({item_param}: any, {idx_var}: number) => {map_body_js})");
    local_ctx.local_vars.remove(&sv);
    local_ctx.aliases.insert(sv.clone(), format!("({new_val})"));
    if canonical != sv {
        local_ctx.local_vars.remove(canonical);
        local_ctx.aliases.insert(canonical.to_string(), format!("({new_val})"));
    }
    Some(format!("{setter}({new_val})"))
}

fn lower_action_init_expr(expr: &Expr, ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    if matches!(expr, Expr::Call { .. }) {
        let mut local_ctx = ctx.clone();
        let mut stmts = Vec::new();
        lower_action_expr_into_stmts(expr, &mut local_ctx, hooks, &mut stmts);
        if stmts.len() == 1 && !stmts[0].starts_with("if ") && !stmts[0].starts_with("try ") {
            return stmts.pop().unwrap();
        }
    }
    ctx.lower_expr(expr)
}

fn lower_action_expr_into_stmts(
    expr: &Expr,
    ctx: &mut ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Unary { op: UnaryOp::PostInc | UnaryOp::PreInc, expr: inner, .. } => {
            if let Expr::Ident(name, _) = inner.as_ref() {
                let canonical = hooks.resolve_state_ident(name);
                if !ctx.local_vars.contains(name)
                    && (hooks.state_keys.contains(canonical)
                        || hooks.var_to_state_ident.contains_key(name))
                {
                    let setter = hooks.setter_for(name);
                    let cur = ctx
                        .aliases
                        .get(name)
                        .or_else(|| ctx.aliases.get(canonical))
                        .cloned()
                        .unwrap_or_else(|| canonical.to_string());
                    let new_val = format!("{cur} + 1");
                    out.push(format!("{setter}({new_val})"));
                    ctx.local_vars.remove(name);
                    ctx.aliases.insert(name.clone(), format!("({new_val})"));
                    if canonical != name {
                        ctx.local_vars.remove(canonical);
                        ctx.aliases.insert(canonical.to_string(), format!("({new_val})"));
                    }
                    return;
                }
            }
        }
        Expr::Unary { op: UnaryOp::PostDec | UnaryOp::PreDec, expr: inner, .. } => {
            if let Expr::Ident(name, _) = inner.as_ref() {
                let canonical = hooks.resolve_state_ident(name);
                if !ctx.local_vars.contains(name)
                    && (hooks.state_keys.contains(canonical)
                        || hooks.var_to_state_ident.contains_key(name))
                {
                    let setter = hooks.setter_for(name);
                    let cur = ctx
                        .aliases
                        .get(name)
                        .or_else(|| ctx.aliases.get(canonical))
                        .cloned()
                        .unwrap_or_else(|| canonical.to_string());
                    let new_val = format!("{cur} - 1");
                    out.push(format!("{setter}({new_val})"));
                    ctx.local_vars.remove(name);
                    ctx.aliases.insert(name.clone(), format!("({new_val})"));
                    if canonical != name {
                        ctx.local_vars.remove(canonical);
                        ctx.aliases.insert(canonical.to_string(), format!("({new_val})"));
                    }
                    return;
                }
            }
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            let cond_js = ctx.lower_expr(cond);
            let then_stmts = lower_action_stmt_block(then_branch, ctx, hooks);
            let then_js = then_stmts.join("; ");
            if else_branch.is_empty() {
                out.push(format!("if ({cond_js}) {{ {then_js}; }}"));
            } else {
                let else_stmts = lower_action_stmt_block(else_branch, ctx, hooks);
                let else_js = else_stmts.join("; ");
                out.push(format!("if ({cond_js}) {{ {then_js}; }} else {{ {else_js}; }}"));
            }
            return;
        }
        Expr::TryExpr { try_body, catch_body, .. } => {
            let try_stmts = lower_action_stmt_block(try_body, ctx, hooks);
            let mut catch_ctx = ctx.clone();
            catch_ctx.local_vars.insert("__err".to_string());
            let catch_stmts = lower_action_stmt_block(catch_body, &catch_ctx, hooks);
            out.push(format!(
                "try {{ {}; }} catch (__err) {{ {}; }}",
                try_stmts.join("; "),
                catch_stmts.join("; ")
            ));
            return;
        }
        Expr::Call { callee, args, trailing_lambda, .. } => {
            // Google Code Scanner: `scanner.startScan().addOnSuccessListener { ... }...`
            if let Some(lowered) = crate::lower::code_scanner::lower_scan_chain(expr, ctx, hooks) {
                out.push(lowered);
                return;
            }
            // Receiver calls: `router.push(...)`, `router.back()`, `Aether.setLocale(...)`,
            // `Aether.mcpApp.*`, `Clipboard.writeText(...)`, `camera.*`, `dialogHandle.*`,
            // `auth.*`, `notif.*`
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if is_mcp_app_receiver(target) {
                    if let Some(lowered) = lower_mcp_app_action_call(
                        name,
                        args,
                        trailing_lambda.as_deref(),
                        ctx,
                        hooks,
                    ) {
                        out.push(lowered);
                        return;
                    }
                }
                if let Expr::Member { target: inner_target, name: inner_name, .. } = target.as_ref()
                {
                    if inner_name == "current" {
                        if let Expr::Ident(local_sym, _) = inner_target.as_ref() {
                            if let Some(lowered) =
                                lower_composition_local_call(local_sym, name, args, ctx)
                            {
                                out.push(lowered);
                                return;
                            }
                        }
                    }
                }
                if let Expr::Ident(recv_name, _) = target.as_ref() {
                    if recv_name == "router"
                        || hooks.handle_vars.get(recv_name).is_some_and(|(k, _)| k == "router")
                    {
                        let push_callee = format!("{recv_name}.push");
                        let replace_callee = format!("{recv_name}.replace");
                        match name.as_str() {
                            "push" | "navigate" => {
                                out.push(lower_navigate_call(&push_callee, args, ctx));
                                return;
                            }
                            "replace" => {
                                out.push(lower_navigate_call(&replace_callee, args, ctx));
                                return;
                            }
                            "back" | "goBack" | "pop" | "popBackStack" | "navigateUp" => {
                                out.push(format!("{recv_name}.back()"));
                                return;
                            }
                            _ => {}
                        }
                    }
                    if recv_name == "i18n" && name == "changeLanguage" {
                        let lang =
                            args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_default();
                        out.push(format!("i18n.changeLanguage({lang})"));
                        return;
                    }
                    if recv_name == "Aether" && name == "setLocale" {
                        let lang = args
                            .first()
                            .and_then(|a| {
                                if matches!(&a.value, Expr::StringLit(s, _) if s.is_empty()) {
                                    None
                                } else {
                                    Some(ctx.lower_expr(&a.value))
                                }
                            })
                            .unwrap_or_default();
                        out.push(format!("i18n.changeLanguage({lang})"));
                        return;
                    }
                    if recv_name == "Aether" && name == "host" {
                        out.push(lower_host_call(args, ctx));
                        return;
                    }
                    if matches!(recv_name.as_str(), "Clipboard" | "clipboard") {
                        match name.as_str() {
                            "writeText" | "write" => {
                                if let Some(first) = args.first() {
                                    let text_js = ctx.lower_expr(&first.value);
                                    out.push(format!("navigator.clipboard.writeText({text_js})"));
                                    return;
                                }
                            }
                            "readText" | "read" => {
                                out.push(lower_clipboard_read_call(args, ctx));
                                return;
                            }
                            _ => {}
                        }
                    }
                    if matches!(recv_name.as_str(), "Camera" | "camera") {
                        match name.as_str() {
                            "scanQrCode" | "scanQr" | "scan" => {
                                out.push(lower_camera_call(
                                    "Aether.camera.scanQrCode",
                                    args,
                                    ctx,
                                    hooks,
                                ));
                                return;
                            }
                            "capturePhoto" | "capture" | "takePhoto" => {
                                out.push(lower_camera_call(
                                    "Aether.camera.capturePhoto",
                                    args,
                                    ctx,
                                    hooks,
                                ));
                                return;
                            }
                            "pickImage" | "pick" | "pickPhoto" => {
                                out.push(lower_camera_call(
                                    "Aether.camera.pickImage",
                                    args,
                                    ctx,
                                    hooks,
                                ));
                                return;
                            }
                            "requestPermission" | "requestCameraPermissionsAsync" => {
                                out.push(lower_camera_call(
                                    "Aether.camera.requestPermission",
                                    args,
                                    ctx,
                                    hooks,
                                ));
                                return;
                            }
                            _ => {}
                        }
                    }
                    if let Some((kind, target_id)) = hooks.handle_vars.get(recv_name) {
                        if kind == "dialog" {
                            match name.as_str() {
                                "showModal" => {
                                    out.push(format!(
                                        "Aether.dialog.show({{targetNodeId: {target_id}, open: true, modal: true}})"
                                    ));
                                    return;
                                }
                                "show" | "open" => {
                                    out.push(format!(
                                        "Aether.dialog.show({{targetNodeId: {target_id}, open: true}})"
                                    ));
                                    return;
                                }
                                "close" => {
                                    out.push(format!("Aether.dialog.close({target_id})"));
                                    return;
                                }
                                _ => {}
                            }
                        }
                        if kind == "drawer_state" {
                            let setter = hooks.setter_for(target_id);
                            match name.as_str() {
                                "open" => {
                                    out.push(format!("{setter}(true)"));
                                    return;
                                }
                                "close" => {
                                    out.push(format!("{setter}(false)"));
                                    return;
                                }
                                _ => {}
                            }
                        }
                        if kind == "auth" || kind == "notifications" {
                            out.push(lower_auth_or_notif_call(recv_name, name, args, ctx, hooks));
                            return;
                        }
                        if kind == "focus_requester" {
                            match name.as_str() {
                                "requestFocus" | "focus" => {
                                    out.push(format!("Aether.focus({target_id})"));
                                    return;
                                }
                                "freeFocus" | "clearFocus" | "blur" => {
                                    out.push(format!("Aether.blur({target_id})"));
                                    return;
                                }
                                _ => {}
                            }
                        }
                        if kind == "exo_player" {
                            match name.as_str() {
                                "play" if args.is_empty() => {
                                    out.push(format!("{recv_name}.play()"));
                                    return;
                                }
                                "pause" if args.is_empty() => {
                                    out.push(format!("{recv_name}.pause()"));
                                    return;
                                }
                                "stop" if args.is_empty() => {
                                    out.push(format!("{recv_name}.stop()"));
                                    return;
                                }
                                "seekTo" => {
                                    if let Some(ms_arg) = find_arg(args, "positionMs", Some(0)) {
                                        let sec_js = if let Some(ms) =
                                            crate::expr::const_fold::eval_const_float_with_ctx(
                                                ms_arg, ctx,
                                            ) {
                                            let sec = ms / 1000.0;
                                            if (sec - sec.round()).abs() < 1e-9 {
                                                format!("{}", sec.round() as i64)
                                            } else {
                                                format!("{sec}")
                                            }
                                        } else {
                                            format!("(({}) / 1000)", ctx.lower_expr(ms_arg))
                                        };
                                        out.push(format!("{recv_name}.seek({sec_js})"));
                                        return;
                                    }
                                }
                                "seekBack" if args.is_empty() => {
                                    out.push(format!("{recv_name}.seekBy(-5)"));
                                    return;
                                }
                                "seekForward" if args.is_empty() => {
                                    out.push(format!("{recv_name}.seekBy(15)"));
                                    return;
                                }
                                "setPlaybackSpeed" => {
                                    if let Some(r_arg) = find_arg(args, "speed", Some(0)) {
                                        out.push(format!(
                                            "{recv_name}.setPlaybackRate({})",
                                            ctx.lower_expr(r_arg)
                                        ));
                                        return;
                                    }
                                }
                                "prepare" | "release" => {
                                    return;
                                }
                                _ => {}
                            }
                        }
                        if let Some(lowered) = lower_composition_local_call(kind, name, args, ctx) {
                            out.push(lowered);
                            return;
                        }
                    }
                    if name == "launch" {
                        if let Some(tl) = trailing_lambda {
                            if let Some(Stmt::Expr(Expr::Call {
                                callee: d_callee,
                                args: d_args,
                                ..
                            })) = tl.body.first()
                            {
                                if matches!(d_callee.as_ref(), Expr::Ident(n, _) if n == "delay")
                                    && d_args.len() == 1
                                {
                                    let ms = ctx.lower_expr(&d_args[0].value);
                                    let rest_stmts =
                                        lower_action_stmt_block(&tl.body[1..], ctx, hooks);
                                    let rest_js = rest_stmts.join("; ");
                                    out.push(format!("setTimeout(() => {{ {rest_js}; }}, {ms})"));
                                    return;
                                }
                            }
                            out.extend(lower_action_stmt_block(&tl.body, ctx, hooks));
                            return;
                        }
                    }
                    // State or local list mutation (`list.add(x)`, `list.removeAt(i)`,
                    // `list.clear()`)
                    let canonical = hooks.resolve_state_ident(recv_name);
                    if !ctx.local_vars.contains(recv_name)
                        && (hooks.state_keys.contains(canonical)
                            || hooks.var_to_state_ident.contains_key(recv_name))
                    {
                        let setter = hooks.setter_for(recv_name);
                        let cur = ctx
                            .aliases
                            .get(recv_name)
                            .or_else(|| ctx.aliases.get(canonical))
                            .cloned()
                            .unwrap_or_else(|| canonical.to_string());
                        let new_val_opt = match name.as_str() {
                            "add" | "addLast" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                Some(format!("[...{cur}, {item_js}]"))
                            }
                            "addFirst" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                Some(format!("[{item_js}, ...{cur}]"))
                            }
                            "addAll" if args.len() == 1 => {
                                let items_js = ctx.lower_expr(&args[0].value);
                                Some(format!("[...{cur}, ...{items_js}]"))
                            }
                            "removeFirst" | "removeFirstOrNull" if args.is_empty() => {
                                Some(format!("{cur}.slice(1)"))
                            }
                            "removeLast" | "removeLastOrNull" if args.is_empty() => {
                                Some(format!("{cur}.slice(0, -1)"))
                            }
                            "removeAt" if args.len() == 1 => {
                                let idx_js = ctx.lower_expr(&args[0].value);
                                Some(format!("{cur}.filter((_, __i) => __i !== {idx_js})"))
                            }
                            "remove" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                Some(format!("{cur}.filter((__v) => __v !== {item_js})"))
                            }
                            "fill" if args.len() == 1 => {
                                let val_js = ctx.lower_expr(&args[0].value);
                                Some(format!("{cur}.map(() => {val_js})"))
                            }
                            "clear" if args.is_empty() => Some("[]".to_string()),
                            _ => None,
                        };
                        if let Some(new_val) = new_val_opt {
                            out.push(format!("{setter}({new_val})"));
                            ctx.local_vars.remove(recv_name);
                            ctx.aliases.insert(recv_name.clone(), format!("({new_val})"));
                            if canonical != recv_name {
                                ctx.local_vars.remove(canonical);
                                ctx.aliases.insert(canonical.to_string(), format!("({new_val})"));
                            }
                            return;
                        }
                    } else if ctx.local_vars.contains(recv_name) {
                        match name.as_str() {
                            "add" | "addLast" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                out.push(format!("{recv_name}.push({item_js})"));
                                return;
                            }
                            "addFirst" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                out.push(format!("{recv_name}.unshift({item_js})"));
                                return;
                            }
                            "addAll" if args.len() == 1 => {
                                let items_js = ctx.lower_expr(&args[0].value);
                                out.push(format!("{recv_name}.push(...{items_js})"));
                                return;
                            }
                            "removeFirst" | "removeFirstOrNull" if args.is_empty() => {
                                out.push(format!("{recv_name}.shift()"));
                                return;
                            }
                            "removeLast" | "removeLastOrNull" if args.is_empty() => {
                                out.push(format!("{recv_name}.pop()"));
                                return;
                            }
                            "removeAt" if args.len() == 1 => {
                                let idx_js = ctx.lower_expr(&args[0].value);
                                out.push(format!("{recv_name}.splice({idx_js}, 1)"));
                                return;
                            }
                            "clear" if args.is_empty() => {
                                out.push(format!("{recv_name}.length = 0"));
                                return;
                            }
                            _ => {}
                        }
                    }
                }
            }

            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                match fn_name.as_str() {
                    "actions" | "sequence" | "batch" => {
                        for arg in args {
                            lower_action_expr_into_stmts(&arg.value, ctx, hooks, out);
                        }
                        if let Some(tl) = trailing_lambda {
                            for s in lower_action_stmt_block(&tl.body, ctx, hooks) {
                                out.push(s);
                            }
                        }
                        return;
                    }
                    "setState" | "updateState" | "SetState" => {
                        if args.len() >= 2 {
                            let key_raw = extract_str_lit(&args[0].value)
                                .unwrap_or_else(|| ctx.lower_expr(&args[0].value));
                            let val_js = ctx.lower_expr(&args[1].value);
                            let canonical = hooks.resolve_state_ident(&key_raw);
                            if hooks.state_keys.contains(canonical) {
                                let setter = hooks.setter_for(&key_raw);
                                out.push(format!("{setter}({val_js})"));
                            } else if let Some(sess_key) = key_raw.strip_prefix("session.") {
                                out.push(format!(
                                    "sessionStorage.setItem({}, {val_js})",
                                    quote_js_string(sess_key)
                                ));
                            } else if let Some(stor_key) = key_raw.strip_prefix("storage.") {
                                out.push(format!(
                                    "localStorage.setItem({}, {val_js})",
                                    quote_js_string(stor_key)
                                ));
                            } else {
                                out.push(format!(
                                    "Aether.setState({}, {val_js})",
                                    quote_js_string(&key_raw)
                                ));
                            }
                            return;
                        }
                    }
                    "toggleState" => {
                        if let Some(first) = args.first() {
                            if let Some(key_raw) = extract_str_lit(&first.value) {
                                let canonical = hooks.resolve_state_ident(&key_raw);
                                let setter = hooks.setter_for(&key_raw);
                                out.push(format!("{setter}(!{canonical})"));
                                return;
                            }
                        }
                    }
                    "navigate" | "navigateTo" => {
                        out.push(lower_navigate_call("Aether.navigate", args, ctx));
                        return;
                    }
                    "historyGo" => {
                        let d = args
                            .first()
                            .map(|a| ctx.lower_expr(&a.value))
                            .unwrap_or_else(|| "-1".to_string());
                        out.push(format!("history.go({d})"));
                        return;
                    }
                    "back" | "goBack" | "navigateBack" => {
                        let router_var = hooks
                            .handle_vars
                            .iter()
                            .find(|(_, (kind, _))| kind == "router")
                            .map(|(name, _)| format!("{name}.back()"))
                            .unwrap_or_else(|| "Aether.back()".to_string());
                        out.push(router_var);
                        return;
                    }
                    "preventDefault" => {
                        out.push("e.preventDefault()".to_string());
                        return;
                    }
                    "stopPropagation" => {
                        out.push("e.stopPropagation()".to_string());
                        return;
                    }
                    "changeLanguage" | "setLocale" => {
                        let lang = args
                            .first()
                            .and_then(|a| {
                                if matches!(&a.value, Expr::StringLit(s, _) if s.is_empty()) {
                                    None
                                } else {
                                    Some(ctx.lower_expr(&a.value))
                                }
                            })
                            .unwrap_or_default();
                        out.push(format!("i18n.changeLanguage({lang})"));
                        return;
                    }
                    "focus" | "focusNode" | "requestFocus" => {
                        if let Some(first) = args.first() {
                            let target_id = ctx.lower_expr(&first.value);
                            if let Some(sa) = find_arg(args, "selectAll", Some(1)) {
                                out.push(format!(
                                    "Aether.focus({target_id}, {{selectAll: {}}})",
                                    ctx.lower_expr(sa)
                                ));
                            } else {
                                out.push(format!("Aether.focus({target_id})"));
                            }
                            return;
                        }
                    }
                    "select" | "selectNode" => {
                        if let Some(first) = args.first() {
                            let target_id = ctx.lower_expr(&first.value);
                            out.push(format!("Aether.select({target_id})"));
                            return;
                        }
                    }
                    "blur" | "blurNode" | "clearFocus" => {
                        let arg_s =
                            args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_default();
                        out.push(format!("Aether.blur({arg_s})"));
                        return;
                    }
                    "toggleClass" => {
                        out.push(lower_class_list_call("toggle", args, ctx));
                        return;
                    }
                    "addClass" => {
                        out.push(lower_class_list_call("add", args, ctx));
                        return;
                    }
                    "removeClass" => {
                        out.push(lower_class_list_call("remove", args, ctx));
                        return;
                    }
                    "scroll" | "scrollTo" => {
                        out.push(lower_scroll_call("scrollTo", args, ctx));
                        return;
                    }
                    "scrollBy" => {
                        out.push(lower_scroll_call("scrollBy", args, ctx));
                        return;
                    }
                    "scrollIntoView" => {
                        out.push(lower_scroll_into_view_call(args, ctx));
                        return;
                    }
                    "openUrl" | "launchUrl" => {
                        let url_js = find_arg(args, "url", Some(0))
                            .map(|e| ctx.lower_expr(e))
                            .unwrap_or_else(|| "''".to_string());
                        out.push(format!("location.assign({url_js})"));
                        return;
                    }
                    "copyToClipboard" | "clipboardWrite" | "clipboardWriteText" => {
                        let text_js = find_arg(args, "text", Some(0))
                            .map(|e| ctx.lower_expr(e))
                            .unwrap_or_else(|| "''".to_string());
                        out.push(format!("navigator.clipboard.writeText({text_js})"));
                        return;
                    }
                    "clipboardRead" | "clipboardReadText" | "pasteFromClipboard" => {
                        out.push(lower_clipboard_read_call(args, ctx));
                        return;
                    }
                    "cameraScanQr" | "cameraScanQrCode" | "scanQrCode" => {
                        out.push(lower_camera_call("Aether.camera.scanQrCode", args, ctx, hooks));
                        return;
                    }
                    "cameraCapturePhoto" | "capturePhoto" | "takePhoto" => {
                        out.push(lower_camera_call("Aether.camera.capturePhoto", args, ctx, hooks));
                        return;
                    }
                    "cameraPickImage" | "pickImage" | "pickPhoto" => {
                        out.push(lower_camera_call("Aether.camera.pickImage", args, ctx, hooks));
                        return;
                    }
                    "cameraRequestPermission" | "requestCameraPermission" => {
                        out.push(lower_camera_call(
                            "Aether.camera.requestPermission",
                            args,
                            ctx,
                            hooks,
                        ));
                        return;
                    }
                    "shareSheet" | "share" => {
                        out.push(lower_share_call(args, ctx));
                        return;
                    }
                    "hapticFeedback" | "haptic" => {
                        if args.len() > 1
                            || args
                                .iter()
                                .any(|a| a.name.is_some() && a.name.as_deref() != Some("pattern"))
                        {
                            let mut parts = Vec::new();
                            if let Some(p) = find_arg(args, "pattern", Some(0)) {
                                parts.push(format!("pattern: {}", lower_haptic_pattern(p, ctx)));
                            }
                            if let Some(d) = find_arg(args, "durationMs", Some(1))
                                .or_else(|| find_arg(args, "duration", None))
                            {
                                parts.push(format!("durationMs: {}", ctx.lower_expr(d)));
                            }
                            if let Some(i) = find_arg(args, "intensity", Some(2)) {
                                parts.push(format!("intensity: {}", ctx.lower_expr(i)));
                            }
                            out.push(format!("Aether.haptics({{{}}})", parts.join(", ")));
                        } else {
                            let kind = args
                                .first()
                                .map(|a| lower_haptic_pattern(&a.value, ctx))
                                .unwrap_or_else(|| "'light'".to_string());
                            out.push(format!("Aether.haptics({kind})"));
                        }
                        return;
                    }
                    "alert" => {
                        let has_extra_opts = args.iter().any(|a| {
                            matches!(
                                a.name.as_deref(),
                                Some(
                                    "targetStateKey"
                                        | "targetBinding"
                                        | "confirmLabel"
                                        | "cancelLabel"
                                        | "onConfirm"
                                        | "onCancel"
                                        | "onDismiss"
                                        | "buttons"
                                )
                            )
                        });
                        if has_extra_opts {
                            out.push(lower_dialog_call("Aether.dialog.alert", args, ctx, hooks));
                        } else {
                            let msg = find_arg(args, "message", Some(0))
                                .map(|e| ctx.lower_expr(e))
                                .unwrap_or_else(|| "''".to_string());
                            let title = find_arg(args, "title", Some(1)).map(|e| ctx.lower_expr(e));
                            if let Some(t) = title {
                                out.push(format!("Alert.alert({t}, {msg})"));
                            } else {
                                out.push(format!("Aether.dialog.alert({msg})"));
                            }
                        }
                        return;
                    }
                    "confirm" => {
                        out.push(lower_confirm_call(args, ctx, hooks));
                        return;
                    }
                    "dialog" | "openDialog" | "showDialog" | "dialogOpen" => {
                        if fn_name != "dialog" {
                            if let Some(first) = args.first() {
                                if let Some(key_s) = extract_str_lit(&first.value) {
                                    let canonical = hooks.resolve_state_ident(&key_s);
                                    if hooks.state_keys.contains(canonical) {
                                        let setter = hooks.setter_for(&key_s);
                                        out.push(format!("{setter}(true)"));
                                        return;
                                    }
                                }
                            }
                        }
                        out.push(lower_dialog_call("Aether.dialog.show", args, ctx, hooks));
                        return;
                    }
                    "closeDialog" | "dismissDialog" | "dialogClose" => {
                        if let Some(first) = args.first() {
                            if let Some(key_s) = extract_str_lit(&first.value) {
                                let canonical = hooks.resolve_state_ident(&key_s);
                                if hooks.state_keys.contains(canonical) {
                                    let setter = hooks.setter_for(&key_s);
                                    out.push(format!("{setter}(false)"));
                                    return;
                                }
                            }
                        }
                        let id_js =
                            args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_default();
                        out.push(format!("Aether.dialog.close({id_js})"));
                        return;
                    }
                    "fetchResource" => {
                        out.push(lower_fetch_resource_call(args, ctx));
                        return;
                    }
                    "invalidateResources" | "invalidate" | "revalidate" => {
                        let pat = args
                            .first()
                            .map(|a| ctx.lower_expr(&a.value))
                            .unwrap_or_else(|| "'*'".to_string());
                        out.push(format!("Aether.invalidateResources({pat})"));
                        return;
                    }
                    "serializeForm" | "serialize" => {
                        out.push(lower_serialize_form_call(args, ctx));
                        return;
                    }
                    "delayed" | "setTimeout" | "setInterval" => {
                        out.push(lower_timer_call(
                            fn_name,
                            args,
                            trailing_lambda.as_deref(),
                            ctx,
                            hooks,
                        ));
                        return;
                    }
                    "parallel" => {
                        out.push(lower_parallel_call(args, ctx, hooks));
                        return;
                    }
                    "signIn" | "signOut" | "switchAccount" | "refresh" => {
                        out.push(lower_auth_or_notif_call(
                            "Aether.auth",
                            fn_name,
                            args,
                            ctx,
                            hooks,
                        ));
                        return;
                    }
                    "requestPermission" | "register" | "unregister" => {
                        out.push(lower_auth_or_notif_call(
                            "Aether.notifications",
                            fn_name,
                            args,
                            ctx,
                            hooks,
                        ));
                        return;
                    }
                    name if hooks.handle_vars.get(name).is_some_and(|(kind, _)| {
                        kind == crate::lower::state_hooks::ENTITY_UPDATE
                            || kind == crate::lower::state_hooks::ENTITY_REMOVE
                    }) =>
                    {
                        let remove = hooks.handle_vars.get(name).is_some_and(|(kind, _)| {
                            kind == crate::lower::state_hooks::ENTITY_REMOVE
                        });
                        out.push(lower_entity_update_call(fn_name, remove, args, ctx));
                        return;
                    }
                    "dispatchAction" | "serverAction" => {
                        out.push(lower_dispatch_action_call(args, ctx, hooks));
                        return;
                    }
                    "callTool" | "callServerTool" | "sendMessage" | "updateModelContext"
                    | "openLink" | "requestDisplayMode" | "downloadFile" | "requestTeardown"
                    | "onTeardown" => {
                        if let Some(lowered) = lower_mcp_app_action_call(
                            fn_name,
                            args,
                            trailing_lambda.as_deref(),
                            ctx,
                            hooks,
                        ) {
                            out.push(lowered);
                            return;
                        }
                    }
                    _ => {
                        // Check inlined `@Composable` helper callback parameter (`onClick()`,
                        // `onDrop()`, `onSelect(item)`)
                        if let Some((slot_lambda, caller_ctx)) = ctx.slot_lambdas.get(fn_name) {
                            let mut sub_ctx = (**caller_ctx).clone();
                            if slot_lambda.params.is_empty() {
                                if let Some(arg) = args.first() {
                                    let js_val = ctx.lower_expr(&arg.value);
                                    sub_ctx.local_vars.remove("it");
                                    sub_ctx.top_level_derived_vars.remove("it");
                                    sub_ctx.aliases.insert("it".to_string(), js_val);
                                    sub_ctx.expr_aliases.insert(
                                        "it".to_string(),
                                        ctx.resolve_expr(&arg.value).clone(),
                                    );
                                }
                            } else {
                                for (idx, param) in slot_lambda.params.iter().enumerate() {
                                    if let (LambdaParam::Single(p_name), Some(arg)) =
                                        (param, args.get(idx))
                                    {
                                        let js_val = ctx.lower_expr(&arg.value);
                                        sub_ctx.local_vars.remove(p_name);
                                        sub_ctx.top_level_derived_vars.remove(p_name);
                                        sub_ctx.aliases.insert(p_name.clone(), js_val);
                                        sub_ctx.expr_aliases.insert(
                                            p_name.clone(),
                                            ctx.resolve_expr(&arg.value).clone(),
                                        );
                                    }
                                }
                            }
                            out.extend(lower_action_stmt_block(&slot_lambda.body, &sub_ctx, hooks));
                            return;
                        }
                        // Check local lambda variable (`val onKey = { k: String -> ... };
                        // onKey("7")`)
                        if let Expr::Lambda(lambda) = ctx.resolve_expr(callee) {
                            let mut sub_ctx = ctx.clone();
                            if lambda.params.is_empty() {
                                if let Some(arg) = args.first() {
                                    let js_val = ctx.lower_expr(&arg.value);
                                    sub_ctx.local_vars.remove("it");
                                    sub_ctx.top_level_derived_vars.remove("it");
                                    sub_ctx.aliases.insert("it".to_string(), js_val);
                                    sub_ctx.expr_aliases.insert(
                                        "it".to_string(),
                                        ctx.resolve_expr(&arg.value).clone(),
                                    );
                                }
                            } else {
                                for (idx, param) in lambda.params.iter().enumerate() {
                                    if let (LambdaParam::Single(p_name), Some(arg)) =
                                        (param, args.get(idx))
                                    {
                                        let js_val = ctx.lower_expr(&arg.value);
                                        sub_ctx.local_vars.remove(p_name);
                                        sub_ctx.top_level_derived_vars.remove(p_name);
                                        sub_ctx.aliases.insert(p_name.clone(), js_val);
                                        sub_ctx.expr_aliases.insert(
                                            p_name.clone(),
                                            ctx.resolve_expr(&arg.value).clone(),
                                        );
                                    }
                                }
                            }
                            out.extend(lower_action_stmt_block(&lambda.body, &sub_ctx, hooks));
                            return;
                        }
                        // Check helper function (`fun applyOp(op: String) { ... }; applyOp("+")`)
                        if let Some(helper) = ctx.helper_funs.get(fn_name).cloned() {
                            if !crate::lower::fun_is_recursive_in_map(&helper, &ctx.helper_funs)
                                && can_inline_action_helper_safely(&helper)
                                && !ctx.inline_stack.contains(fn_name)
                            {
                                let mut sub_ctx = ctx.clone();
                                sub_ctx.inline_stack.push(fn_name.clone());
                                let mut param_names = std::collections::BTreeSet::new();
                                for param in &helper.params {
                                    param_names.insert(param.name.clone());
                                    if let Some(def_expr) = &param.default_value {
                                        let js_val = ctx.lower_expr(def_expr);
                                        sub_ctx.local_vars.remove(&param.name);
                                        sub_ctx.aliases.insert(param.name.clone(), js_val);
                                        sub_ctx
                                            .expr_aliases
                                            .insert(param.name.clone(), def_expr.clone());
                                    }
                                }
                                let mut pos_idx = 0usize;
                                for arg in args {
                                    let p_name_opt = if let Some(n) = &arg.name {
                                        Some(n.clone())
                                    } else {
                                        let p = helper.params.get(pos_idx).map(|p| p.name.clone());
                                        pos_idx += 1;
                                        p
                                    };
                                    if let Some(p_name) = p_name_opt {
                                        let js_val = ctx.lower_expr(&arg.value);
                                        sub_ctx.local_vars.remove(&p_name);
                                        sub_ctx.aliases.insert(p_name.clone(), js_val);
                                        sub_ctx
                                            .expr_aliases
                                            .insert(p_name, ctx.resolve_expr(&arg.value).clone());
                                    }
                                }
                                if let Some(eb) = &helper.expr_body {
                                    lower_action_expr_into_stmts(eb, &mut sub_ctx, hooks, out);
                                } else {
                                    out.extend(lower_action_stmt_block(
                                        &helper.body,
                                        &sub_ctx,
                                        hooks,
                                    ));
                                }
                                let mutated = crate::lower::collect_mutated_state_keys_in_fun(
                                    &helper,
                                    &ctx.helper_funs,
                                    hooks,
                                );
                                invalidate_mutated_state_aliases(ctx, hooks, &mutated);
                                for (k, v) in &sub_ctx.aliases {
                                    if !param_names.contains(k)
                                        && (hooks.state_keys.contains(k)
                                            || hooks.var_to_state_ident.contains_key(k))
                                    {
                                        ctx.aliases.insert(k.clone(), v.clone());
                                    }
                                }
                                return;
                            } else {
                                let mutated = crate::lower::collect_mutated_state_keys_in_fun(
                                    &helper,
                                    &ctx.helper_funs,
                                    hooks,
                                );
                                invalidate_mutated_state_aliases(ctx, hooks, &mutated);
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    out.push(ctx.lower_expr(expr));
}

fn lower_navigate_call(callee: &str, args: &[CallArg], ctx: &ExprLowerContext) -> String {
    if let Some(delta) =
        find_arg(args, "historyDelta", None).or_else(|| find_arg(args, "delta", None))
    {
        return format!("history.go({})", ctx.lower_expr(delta));
    }
    let dest = find_arg(args, "route", Some(0))
        .or_else(|| find_arg(args, "screenId", None))
        .or_else(|| find_arg(args, "to", None))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let mut effective_callee = callee.to_string();
    let mut opt_parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        if idx == 0 && matches!(arg.name.as_deref(), None | Some("route" | "screenId" | "to")) {
            continue;
        }
        if let Some(k) = &arg.name {
            if matches!(k.as_str(), "route" | "screenId" | "to") {
                continue;
            }
            if k == "replace" && callee.ends_with(".push") {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    effective_callee = format!("{}.replace", callee.trim_end_matches(".push"));
                }
                continue;
            }
            let key_out = if k == "prefetchStrategy" { "prefetch" } else { k.as_str() };
            let val_out = crate::lower::modifiers::extract_string_or_enum_lower(&arg.value)
                .map(|s| quote_js_string(&s))
                .unwrap_or_else(|| ctx.lower_expr(&arg.value));
            opt_parts.push(format!("{key_out}: {val_out}"));
        }
    }
    if opt_parts.is_empty() {
        format!("{effective_callee}({dest})")
    } else {
        format!("{effective_callee}({dest}, {{{}}})", opt_parts.join(", "))
    }
}

fn lower_class_list_call(method: &str, args: &[CallArg], ctx: &ExprLowerContext) -> String {
    let target = find_arg(args, "targetNodeId", Some(0))
        .or_else(|| find_arg(args, "target", None))
        .or_else(|| find_arg(args, "nodeId", None))
        .or_else(|| find_arg(args, "id", None))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let cls = find_arg(args, "className", Some(1))
        .or_else(|| find_arg(args, "cls", None))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    if method == "toggle" {
        if let Some(force) =
            find_arg(args, "toggle", Some(2)).or_else(|| find_arg(args, "force", None))
        {
            return format!("Aether.classList.toggle({target}, {cls}, {})", ctx.lower_expr(force));
        }
    }
    format!("Aether.classList.{method}({target}, {cls})")
}

fn lower_clipboard_read_call(args: &[CallArg], ctx: &ExprLowerContext) -> String {
    if args.is_empty() {
        return "navigator.clipboard.readText()".to_string();
    }
    if args.len() == 1 && args[0].name.is_none() {
        return format!("navigator.clipboard.readText({})", ctx.lower_expr(&args[0].value));
    }
    let mut parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(if idx == 0 {
            "targetStateKey"
        } else {
            "targetBinding"
        });
        parts.push(format!("{key}: {}", ctx.lower_expr(&arg.value)));
    }
    format!("navigator.clipboard.readText({{{}}})", parts.join(", "))
}

fn lower_camera_call(
    callee: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    if args.is_empty() {
        return format!("{callee}()");
    }
    if args.len() == 1 && args[0].name.is_none() {
        return format!("{callee}({})", ctx.lower_expr(&args[0].value));
    }
    let mut parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(if idx == 0 { "targetStateKey" } else { "" });
        if key.is_empty() || matches!(key, "onSuccess" | "onError") {
            continue;
        }
        let val = if key == "facing" {
            crate::lower::modifiers::extract_string_or_enum_lower(&arg.value)
                .map(|s| quote_js_string(&s))
                .unwrap_or_else(|| ctx.lower_expr(&arg.value))
        } else {
            ctx.lower_expr(&arg.value)
        };
        parts.push(format!("{key}: {val}"));
    }
    let mut call_str = format!("{callee}({{{}}})", parts.join(", "));
    if let Some(on_succ) = find_arg(args, "onSuccess", None) {
        let handler = lower_action_handler(on_succ, "onSuccess", ctx, hooks);
        call_str.push_str(&format!(".then({handler})"));
    }
    if let Some(on_err) = find_arg(args, "onError", None) {
        let handler = lower_action_handler(on_err, "onError", ctx, hooks);
        call_str.push_str(&format!(".catch({handler})"));
    }
    call_str
}

fn lower_host_call(args: &[CallArg], ctx: &ExprLowerContext) -> String {
    let id_js = args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "''".to_string());
    if args.len() <= 1 {
        return format!("Aether.host({id_js})");
    }
    let mut kv_parts = Vec::new();
    for arg in &args[1..] {
        if let Some(k) = &arg.name {
            kv_parts.push(format!("{k}: {}", ctx.lower_expr(&arg.value)));
        } else if let Expr::Binary { op: BinOp::To, left, right, .. } = &arg.value {
            let k = extract_str_lit(left).unwrap_or_else(|| ctx.lower_expr(left));
            let v = ctx.lower_expr(right);
            kv_parts.push(format!("{k}: {v}"));
        } else {
            kv_parts.push(ctx.lower_expr(&arg.value));
        }
    }
    format!("Aether.host({id_js}, {{{}}})", kv_parts.join(", "))
}

fn lower_serialize_form_call(args: &[CallArg], ctx: &ExprLowerContext) -> String {
    if args.is_empty() {
        return "Aether.serializeForm()".to_string();
    }
    if args.iter().all(|a| a.name.is_none()) {
        let vals: Vec<String> = args.iter().map(|a| ctx.lower_expr(&a.value)).collect();
        return format!("Aether.serializeForm({})", vals.join(", "));
    }
    let mut parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(match idx {
            0 => "formNodeId",
            1 => "targetBinding",
            _ => "targetStateKey",
        });
        parts.push(format!("{key}: {}", ctx.lower_expr(&arg.value)));
    }
    format!("Aether.serializeForm({{{}}})", parts.join(", "))
}

fn lower_timer_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    if fn_name == "delayed" {
        let ms = find_arg(args, "ms", Some(0))
            .or_else(|| find_arg(args, "delayMs", None))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "0".to_string());
        let act_expr = trailing_lambda
            .map(|tl| Expr::Lambda(tl.clone()))
            .or_else(|| find_arg(args, "action", Some(1)).cloned());
        if let Some(act) = act_expr {
            let h = lower_action_handler(&act, "delayed", ctx, hooks);
            return format!("delayed({ms}, {h})");
        }
    }
    let act_expr = trailing_lambda
        .map(|tl| Expr::Lambda(tl.clone()))
        .or_else(|| args.first().map(|a| a.value.clone()));
    let ms = args.get(1).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "0".to_string());
    if let Some(act) = act_expr {
        let h = lower_action_handler(&act, fn_name, ctx, hooks);
        format!("{fn_name}({h}, {ms})")
    } else {
        format!("{fn_name}(() => {{}}, {ms})")
    }
}

fn lower_parallel_call(args: &[CallArg], ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    let mut parts = Vec::new();
    for arg in args {
        parts.push(lower_action_init_expr(&arg.value, ctx, hooks));
    }
    format!("parallel({})", parts.join(", "))
}

fn lower_auth_or_notif_call(
    recv: &str,
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    if args.is_empty() {
        return format!("{recv}.{method}()");
    }
    if args.len() == 1 && args[0].name.is_none() && method == "switchAccount" {
        return format!("{recv}.{method}({})", ctx.lower_expr(&args[0].value));
    }
    let mut parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(if idx == 0 && method == "switchAccount" {
            "accountId"
        } else if idx == 0 && method == "signIn" {
            "loginHint"
        } else {
            ""
        });
        if key.is_empty() {
            continue;
        }
        if matches!(key, "onSuccess" | "onError") {
            let h = lower_action_handler(&arg.value, key, ctx, hooks);
            parts.push(format!("{key}: {h}"));
        } else {
            parts.push(format!("{key}: {}", ctx.lower_expr(&arg.value)));
        }
    }
    format!("{recv}.{method}({{{}}})", parts.join(", "))
}

fn lower_fetch_resource_call(args: &[CallArg], ctx: &ExprLowerContext) -> String {
    let id = find_arg(args, "id", Some(0))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let force = find_arg(args, "force", Some(1)).map(|e| ctx.lower_expr(e));
    let url = find_arg(args, "url", Some(2)).map(|e| ctx.lower_expr(e));
    match (url, force) {
        (Some(u), Some(f)) => format!("Aether.fetchResource({id}, {u}, {f})"),
        (None, Some(f)) => format!("Aether.fetchResource({id}, {f})"),
        (Some(u), None) => format!("Aether.fetchResource({id}, {u})"),
        (None, None) => format!("Aether.fetchResource({id})"),
    }
}

fn lower_share_call(args: &[CallArg], ctx: &ExprLowerContext) -> String {
    let mut parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let key = arg.name.as_deref().unwrap_or(match idx {
            0 => "title",
            1 => "url",
            2 => "text",
            3 => "dialogTitle",
            4 => "files",
            _ => "",
        });
        if !key.is_empty() {
            parts.push(format!("{key}: {}", ctx.lower_expr(&arg.value)));
        }
    }
    format!("Aether.share({{{}}})", parts.join(", "))
}

fn lower_haptic_pattern(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Member { name, .. } = expr {
        let mapped = match name.as_str() {
            "HAPTIC_PATTERN_IMPACT_LIGHT" | "Light" | "TextHandleMove" => "light",
            "HAPTIC_PATTERN_IMPACT_MEDIUM" | "Medium" => "medium",
            "HAPTIC_PATTERN_IMPACT_HEAVY" | "Heavy" | "LongPress" => "heavy",
            "HAPTIC_PATTERN_NOTIFICATION_SUCCESS" | "Success" | "Confirm" => "success",
            "HAPTIC_PATTERN_NOTIFICATION_WARNING" | "Warning" => "warning",
            "HAPTIC_PATTERN_NOTIFICATION_ERROR" | "Error" | "Reject" => "error",
            "HAPTIC_PATTERN_SELECTION" | "Selection" | "SegmentTick" | "SegmentFrequentTick" => {
                "selection"
            }
            other => other,
        };
        return quote_js_string(mapped);
    }
    ctx.lower_expr(expr)
}

fn lower_composition_local_call(
    local_or_kind: &str,
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    match (local_or_kind, method) {
        ("LocalClipboardManager" | "clipboard_manager", "setText") => {
            let text_expr = find_arg(args, "annotatedString", Some(0))
                .or_else(|| args.first().map(|a| &a.value));
            let text_js = if let Some(Expr::Call { callee, args: inner_args, .. }) = text_expr {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "AnnotatedString") {
                    find_arg(inner_args, "text", Some(0))
                        .map(|e| ctx.lower_expr(e))
                        .unwrap_or_else(|| "''".to_string())
                } else {
                    ctx.lower_expr(text_expr.unwrap())
                }
            } else {
                text_expr.map(|e| ctx.lower_expr(e)).unwrap_or_else(|| "''".to_string())
            };
            Some(format!("navigator.clipboard.writeText({text_js})"))
        }
        ("LocalClipboardManager" | "clipboard_manager", "getText") => {
            Some("navigator.clipboard.readText()".to_string())
        }
        ("LocalHapticFeedback" | "haptic_feedback", "performHapticFeedback") => {
            let kind = args
                .first()
                .map(|a| lower_haptic_pattern(&a.value, ctx))
                .unwrap_or_else(|| "'medium'".to_string());
            Some(format!("Aether.haptics({kind})"))
        }
        ("LocalFocusManager" | "focus_manager", "clearFocus" | "moveFocus") => {
            Some("Aether.blur()".to_string())
        }
        ("LocalUriHandler" | "uri_handler", "openUri") => {
            let url_js = find_arg(args, "uri", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "''".to_string());
            Some(format!("location.assign({url_js})"))
        }
        _ => None,
    }
}

fn lower_confirm_call(args: &[CallArg], ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    let has_target_key = find_arg(args, "targetStateKey", None).is_some()
        || find_arg(args, "targetBinding", None).is_some();
    if has_target_key {
        return lower_dialog_call("Aether.dialog.confirm", args, ctx, hooks);
    }
    let msg = find_arg(args, "message", Some(0))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let title = find_arg(args, "title", Some(1))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let mut btns = Vec::new();
    if let Some(on_confirm) = find_arg(args, "onConfirm", None) {
        let confirm_lbl = find_arg(args, "confirmLabel", None)
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "'Confirm'".to_string());
        let h = lower_action_handler(on_confirm, "onConfirm", ctx, hooks);
        btns.push(format!("{{text: {confirm_lbl}, action: {h}}}"));
    }
    if let Some(on_cancel) = find_arg(args, "onCancel", None) {
        let cancel_lbl = find_arg(args, "cancelLabel", None)
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "'Cancel'".to_string());
        let h = lower_action_handler(on_cancel, "onCancel", ctx, hooks);
        btns.push(format!("{{text: {cancel_lbl}, action: {h}}}"));
    } else if !btns.is_empty() {
        btns.push("{text: 'Cancel', action: () => {}}".to_string());
    }
    format!("Aether.dialog.show({title}, {msg}, [{}])", btns.join(", "))
}

fn lower_scroll_call(fn_name: &str, args: &[CallArg], ctx: &ExprLowerContext) -> String {
    let mut target_id = None;
    let mut opt_parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        match arg.name.as_deref() {
            Some("target" | "targetId" | "nodeId" | "id") => {
                target_id = Some(ctx.lower_expr(&arg.value));
            }
            None if idx == 0 => {
                target_id = Some(ctx.lower_expr(&arg.value));
            }
            Some(k) => {
                let v = ctx.lower_expr(&arg.value);
                opt_parts.push(format!("{k}: {v}"));
            }
            None => {}
        }
    }
    let opts = format!("{{{}}}", opt_parts.join(", "));
    if let Some(tid) = target_id {
        format!("Aether.{fn_name}({tid}, {opts})")
    } else {
        format!("Aether.{fn_name}({opts})")
    }
}

fn lower_scroll_into_view_call(args: &[CallArg], ctx: &ExprLowerContext) -> String {
    let target_id = find_arg(args, "targetId", Some(0))
        .or_else(|| find_arg(args, "nodeId", None))
        .or_else(|| find_arg(args, "target", None))
        .or_else(|| find_arg(args, "id", None))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let mut opt_parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        if let Some(k) = &arg.name {
            if !matches!(k.as_str(), "targetId" | "nodeId" | "target" | "id") {
                opt_parts.push(format!("{k}: {}", ctx.lower_expr(&arg.value)));
            }
        } else if idx > 0 {
            opt_parts.push(format!("behavior: {}", ctx.lower_expr(&arg.value)));
        }
    }
    if opt_parts.is_empty() {
        format!("Aether.scrollIntoView({target_id})")
    } else {
        format!("Aether.scrollIntoView({target_id}, {{{}}})", opt_parts.join(", "))
    }
}

fn lower_dialog_call(
    callee: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let mut parts = Vec::new();
    for (idx, arg) in args.iter().enumerate() {
        let name_str = arg.name.as_deref().unwrap_or(match idx {
            0 if callee.ends_with(".alert") || callee.ends_with(".confirm") => "message",
            1 if callee.ends_with(".alert") || callee.ends_with(".confirm") => "title",
            0 => "targetNodeId",
            _ => "",
        });
        if name_str.is_empty() {
            continue;
        }
        if matches!(name_str, "onConfirm" | "onCancel" | "onDismiss") {
            let handler = lower_action_handler(&arg.value, name_str, ctx, hooks);
            parts.push(format!("{name_str}: {handler}"));
        } else {
            parts.push(format!("{name_str}: {}", ctx.lower_expr(&arg.value)));
        }
    }
    format!("{callee}({{{}}})", parts.join(", "))
}

fn lower_entity_update_call(
    fn_name: &str,
    remove: bool,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> String {
    if remove {
        if let Some(rb) = find_arg(args, "rollbackId", Some(0)) {
            return format!("{fn_name}({{rollbackId: {}}})", ctx.lower_expr(rb));
        }
        return format!("{fn_name}()");
    }
    let mut patch_fields = Vec::new();
    let mut opt_fields = Vec::new();
    for arg in args {
        if let Some(name) = &arg.name {
            if name == "rollbackId" {
                opt_fields.push(format!("rollbackId: {}", ctx.lower_expr(&arg.value)));
            } else {
                patch_fields.push(format!("{name}: {}", ctx.lower_expr(&arg.value)));
            }
        } else if let Expr::Binary { op: BinOp::To, left, right, .. } = &arg.value {
            let k = extract_str_lit(left).unwrap_or_else(|| ctx.lower_expr(left));
            let v = ctx.lower_expr(right);
            patch_fields.push(format!("{k}: {v}"));
        } else if let Expr::Call { callee, args: map_args, .. } = &arg.value {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "mapOf" || n == "mutableMapOf") {
                for ma in map_args {
                    if let Expr::Binary { op: BinOp::To, left, right, .. } = &ma.value {
                        let k = extract_str_lit(left).unwrap_or_else(|| ctx.lower_expr(left));
                        let v = ctx.lower_expr(right);
                        patch_fields.push(format!("{k}: {v}"));
                    }
                }
            }
        }
    }
    if opt_fields.is_empty() {
        format!("{fn_name}({{{}}})", patch_fields.join(", "))
    } else {
        format!("{fn_name}({{{}}}, {{{}}})", patch_fields.join(", "), opt_fields.join(", "))
    }
}

fn lower_dispatch_action_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let url = find_arg(args, "url", Some(0))
        .or_else(|| find_arg(args, "endpoint", None))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "''".to_string());
    let params = find_arg(args, "params", None)
        .or_else(|| find_arg(args, "payload", None))
        .or_else(|| args.get(1).filter(|a| a.name.is_none()).map(|a| &a.value))
        .map(|e| ctx.lower_expr(e));

    let mut opt_parts = Vec::new();
    for key in [
        "targetStateKey",
        "targetBinding",
        "errorStateKey",
        "encType",
        "optimisticState",
        "rollbackOnError",
        "rollbackId",
    ] {
        if let Some(val_expr) = find_arg(args, key, None) {
            let val_js = if key == "encType" {
                crate::lower::modifiers::extract_string_or_enum_lower(val_expr)
                    .map(|s| quote_js_string(&s))
                    .unwrap_or_else(|| ctx.lower_expr(val_expr))
            } else {
                ctx.lower_expr(val_expr)
            };
            opt_parts.push(format!("{key}: {val_js}"));
        }
    }

    let mut call_str = if !opt_parts.is_empty() {
        let p_arg = params.as_deref().unwrap_or("undefined");
        format!(
            "Aether.dispatchAction({url}, {p_arg}, undefined, undefined, {{{}}})",
            opt_parts.join(", ")
        )
    } else if let Some(p_arg) = params {
        format!("Aether.dispatchAction({url}, {p_arg})")
    } else {
        format!("Aether.dispatchAction({url})")
    }
    .to_string();

    if let Some(on_succ) = find_arg(args, "onSuccess", None) {
        let handler = lower_action_handler(on_succ, "onSuccess", ctx, hooks);
        call_str.push_str(&format!(".then({handler})"));
    }
    if let Some(on_err) = find_arg(args, "onError", None) {
        let handler = lower_action_handler(on_err, "onError", ctx, hooks);
        call_str.push_str(&format!(".catch({handler})"));
    }

    call_str
}

fn extract_str_lit(expr: &Expr) -> Option<String> {
    match expr {
        Expr::StringLit(s, _) => Some(s.clone()),
        _ => None,
    }
}

fn references_event_param(s: &str) -> bool {
    s.contains("e.target")
        || s.contains("e.data")
        || s.contains("e.key")
        || s.contains("e.preventDefault")
        || s.contains("e.stopPropagation")
}

fn is_mcp_app_receiver(expr: &Expr) -> bool {
    match expr {
        Expr::Ident(n, _) => n == "mcpApp" || n == "AetherMcpApp",
        Expr::Member { target, name, .. } => {
            name == "mcpApp" && matches!(target.as_ref(), Expr::Ident(r, _) if r == "Aether")
        }
        _ => false,
    }
}

fn lower_mcp_app_action_call(
    method: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    match method {
        "callTool" | "callServerTool" => {
            let name_expr = find_arg(args, "name", Some(0))?;
            let name_js = ctx.lower_expr(name_expr);
            let args_expr =
                find_arg(args, "args", Some(1)).or_else(|| find_arg(args, "arguments", None));
            if let Some(ae) = args_expr {
                Some(format!("Aether.mcpApp.callTool({name_js}, {})", ctx.lower_expr(ae)))
            } else {
                Some(format!("Aether.mcpApp.callTool({name_js})"))
            }
        }
        "sendMessage" => {
            let content_expr =
                find_arg(args, "content", Some(0)).or_else(|| find_arg(args, "text", None))?;
            let content_js = ctx.lower_expr(content_expr);
            if let Some(role_expr) = find_arg(args, "role", Some(1)) {
                let role_js = crate::lower::modifiers::extract_string_or_enum_lower(role_expr)
                    .map(|s| quote_js_string(&s))
                    .unwrap_or_else(|| ctx.lower_expr(role_expr));
                Some(format!("Aether.mcpApp.sendMessage({content_js}, {role_js})"))
            } else {
                Some(format!("Aether.mcpApp.sendMessage({content_js})"))
            }
        }
        "updateModelContext" => {
            let ctx_expr =
                find_arg(args, "context", Some(0)).or_else(|| args.first().map(|a| &a.value))?;
            Some(format!("Aether.mcpApp.updateModelContext({})", ctx.lower_expr(ctx_expr)))
        }
        "openLink" => {
            let url_expr =
                find_arg(args, "url", Some(0)).or_else(|| args.first().map(|a| &a.value))?;
            Some(format!("Aether.mcpApp.openLink({})", ctx.lower_expr(url_expr)))
        }
        "requestDisplayMode" => {
            let mode_expr =
                find_arg(args, "mode", Some(0)).or_else(|| args.first().map(|a| &a.value))?;
            let mode_js = crate::lower::modifiers::extract_string_or_enum_lower(mode_expr)
                .map(|s| quote_js_string(&s))
                .unwrap_or_else(|| ctx.lower_expr(mode_expr));
            Some(format!("Aether.mcpApp.requestDisplayMode({mode_js})"))
        }
        "downloadFile" => {
            let contents_expr =
                find_arg(args, "contents", Some(0)).or_else(|| args.first().map(|a| &a.value))?;
            Some(format!("Aether.mcpApp.downloadFile({})", ctx.lower_expr(contents_expr)))
        }
        "requestTeardown" => Some("Aether.mcpApp.requestTeardown()".to_string()),
        "onTeardown" => {
            if let Some(tl) = trailing_lambda {
                let fn_js = lower_lambda_action(tl, "onTeardown", ctx, hooks);
                return Some(format!("Aether.mcpApp.onTeardown({fn_js})"));
            }
            let fn_expr =
                find_arg(args, "fn", Some(0)).or_else(|| args.first().map(|a| &a.value))?;
            let fn_js = if let Expr::Lambda(lam) = fn_expr {
                lower_lambda_action(lam, "onTeardown", ctx, hooks)
            } else {
                ctx.lower_expr(fn_expr)
            };
            Some(format!("Aether.mcpApp.onTeardown({fn_js})"))
        }
        _ => None,
    }
}

fn is_pure_value_js(js: &str) -> bool {
    let trimmed = js.trim();
    if trimmed.is_empty() {
        return false;
    }
    for prefix in [
        "if ",
        "if(",
        "for ",
        "for(",
        "while ",
        "while(",
        "try ",
        "try{",
        "const ",
        "let ",
        "return ",
        "Aether.",
        "router.",
        "history.",
        "navigator.",
        "window.",
        "localStorage.",
        "sessionStorage.",
        "i18n.",
        "Alert.",
        "delayed(",
        "setTimeout(",
        "setInterval(",
        "parallel(",
        "e.preventDefault(",
        "e.stopPropagation(",
    ] {
        if trimmed.starts_with(prefix) {
            return false;
        }
    }
    if trimmed.starts_with("set")
        && trimmed.as_bytes().get(3).is_some_and(|b| b.is_ascii_uppercase())
        && trimmed.contains('(')
    {
        return false;
    }
    if trimmed.contains(".push(") || trimmed.contains(".splice(") || trimmed.contains(".length = 0")
    {
        return false;
    }
    true
}

fn stmts_reference_ident(stmts: &[Stmt], target_ident: &str) -> bool {
    stmts.iter().any(|s| stmt_references_ident(s, target_ident))
}

fn stmt_references_ident(stmt: &Stmt, target_ident: &str) -> bool {
    match stmt {
        Stmt::Prop(p) => p.init.as_ref().is_some_and(|e| expr_references_ident(e, target_ident)),
        Stmt::LocalFun(f) => stmts_reference_ident(&f.body, target_ident),
        Stmt::Assign { target, value, .. } => {
            expr_references_ident(target, target_ident)
                || expr_references_ident(value, target_ident)
        }
        Stmt::If { cond, then_branch, else_branch, .. } => {
            expr_references_ident(cond, target_ident)
                || stmts_reference_ident(then_branch, target_ident)
                || stmts_reference_ident(else_branch, target_ident)
        }
        Stmt::When { subject, branches, .. } => {
            subject.as_ref().is_some_and(|e| expr_references_ident(e, target_ident))
                || branches.iter().any(|b| stmts_reference_ident(&b.body, target_ident))
        }
        Stmt::For { iterable, body, .. } => {
            expr_references_ident(iterable, target_ident)
                || stmts_reference_ident(body, target_ident)
        }
        Stmt::While { cond, body, .. } => {
            expr_references_ident(cond, target_ident) || stmts_reference_ident(body, target_ident)
        }
        Stmt::Return { value, .. } => {
            value.as_ref().is_some_and(|e| expr_references_ident(e, target_ident))
        }
        Stmt::Expr(e) => expr_references_ident(e, target_ident),
    }
}

fn expr_references_ident(expr: &Expr, target_ident: &str) -> bool {
    match expr {
        Expr::Ident(n, _) => n == target_ident,
        Expr::Member { target, .. }
        | Expr::Unary { expr: target, .. }
        | Expr::TypeCast { expr: target, .. }
        | Expr::IsCheck { expr: target, .. } => expr_references_ident(target, target_ident),
        Expr::Index { target, index, .. } => {
            expr_references_ident(target, target_ident)
                || expr_references_ident(index, target_ident)
        }
        Expr::Binary { left, right, .. } => {
            expr_references_ident(left, target_ident) || expr_references_ident(right, target_ident)
        }
        Expr::Call { callee, args, trailing_lambda, .. } => {
            expr_references_ident(callee, target_ident)
                || args.iter().any(|a| expr_references_ident(&a.value, target_ident))
                || trailing_lambda
                    .as_ref()
                    .is_some_and(|l| stmts_reference_ident(&l.body, target_ident))
        }
        Expr::StringTemplate(parts, _) => parts.iter().any(|p| match p {
            crate::ast::StringPart::Interpolation(e) => expr_references_ident(e, target_ident),
            crate::ast::StringPart::Literal(_) => false,
        }),
        Expr::Lambda(l) => {
            let shadows = l.params.iter().any(|p| match p {
                LambdaParam::Single(s) => s == target_ident,
                LambdaParam::Destructured(names) => names.iter().any(|n| n == target_ident),
            });
            !shadows && stmts_reference_ident(&l.body, target_ident)
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            expr_references_ident(cond, target_ident)
                || stmts_reference_ident(then_branch, target_ident)
                || stmts_reference_ident(else_branch, target_ident)
        }
        Expr::WhenExpr { subject, branches, .. } => {
            subject.as_ref().is_some_and(|e| expr_references_ident(e, target_ident))
                || branches.iter().any(|b| stmts_reference_ident(&b.body, target_ident))
        }
        Expr::TryExpr { try_body, catch_body, .. } => {
            stmts_reference_ident(try_body, target_ident)
                || stmts_reference_ident(catch_body, target_ident)
        }
        _ => false,
    }
}

fn can_inline_action_helper_safely(helper: &crate::ast::FunDecl) -> bool {
    let is_unit = helper.return_type.is_none() || helper.return_type.as_deref() == Some("Unit");
    if !is_unit {
        return false;
    }
    if helper.expr_body.is_some() {
        return true;
    }
    stmts_can_inline_in_action(&helper.body, true)
}

fn stmts_can_inline_in_action(stmts: &[Stmt], top_level: bool) -> bool {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(_) | Stmt::LocalFun(_) | Stmt::For { .. } | Stmt::While { .. } => {
                return false;
            }
            Stmt::Return { .. } => return false,
            Stmt::If { then_branch, else_branch, .. } => {
                if top_level
                    && else_branch.is_empty()
                    && matches!(then_branch.last(), Some(Stmt::Return { value: None, .. }))
                {
                    if !stmts_can_inline_in_action(&then_branch[..then_branch.len() - 1], false) {
                        return false;
                    }
                    continue;
                }
                if !stmts_can_inline_in_action(then_branch, false)
                    || !stmts_can_inline_in_action(else_branch, false)
                {
                    return false;
                }
            }
            Stmt::When { branches, .. } => {
                if branches.iter().any(|b| !stmts_can_inline_in_action(&b.body, false)) {
                    return false;
                }
            }
            Stmt::Expr(Expr::Call { callee, trailing_lambda: Some(_), .. }) => {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "repeat")
                    || matches!(
                        callee.as_ref(),
                        Expr::Member { name, .. } if name == "forEach" || name == "forEachIndexed"
                    )
                {
                    return false;
                }
            }
            Stmt::Assign { .. } | Stmt::Expr(_) => {}
        }
    }
    true
}

fn invalidate_mutated_state_aliases(
    ctx: &mut ExprLowerContext,
    hooks: &ExtractedHooks,
    mutated_canonical_keys: &std::collections::BTreeSet<String>,
) {
    if mutated_canonical_keys.is_empty() {
        return;
    }
    for k in mutated_canonical_keys {
        ctx.aliases.remove(k);
        ctx.expr_aliases.remove(k);
    }
    for (var_name, canonical) in &hooks.var_to_state_ident {
        if mutated_canonical_keys.contains(canonical) {
            ctx.aliases.remove(var_name);
            ctx.expr_aliases.remove(var_name);
        }
    }
}
