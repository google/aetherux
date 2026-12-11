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

//! Lowers Swift event closures, `@State` / `@Binding` value-type mutations
//! (`count += 1`, `flag.toggle()`, `items.append(...)`, `items[i].done.toggle()`,
//! `items.removeAll { ... }`), `guard ... else { return }`, `withAnimation`,
//! and Aether runtime navigation / host actions into canonical TSX handlers.

use std::collections::HashMap;

use crate::ast::{
    AssignOp, CallArg, ClosureExpr, ClosureParam, ConditionItem, Expr, ForPattern, Stmt,
};
use crate::expr::comprehensions::lower_closure_to_arrow;
use crate::expr::methods::format_obj_key;
use crate::expr::ExprLowerContext;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// Lowers a Swift closure or action expression into a TSX event handler arrow function.
pub fn lower_action_handler(
    expr: &Expr,
    event_attr: &str,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    let resolved = ctx.resolve_expr(expr);

    // Check bound helper callback slot (`action()`)
    if let Expr::Ident(id, _) = resolved {
        if let Some((slot_cl, caller_ctx)) = ctx.slot_closures.get(id) {
            return lower_closure_action(slot_cl, event_attr, caller_ctx, hooks);
        }
        // Zero-arg helper function reference (`onTap: resetGame`)
        if ctx.helper_funcs.contains_key(id) {
            return format!("() => {id}()");
        }
        // Forward callback prop or local closure variable (`Button(label, action: onPress)`)
        if ctx.local_vars.contains(id) && !hooks.is_state_var(id) {
            return id.clone();
        }
    }

    if let Expr::Closure(cl) = resolved {
        return lower_closure_action(cl, event_attr, ctx, hooks);
    }

    let stmts =
        lower_action_stmt_block_with_mode(&[Stmt::Expr(resolved.clone())], ctx, hooks, false);
    let body = stmts.join("; ");
    if stmts.len() == 1 && !needs_braces(&body) {
        format!("() => {}", body.trim_end_matches(';'))
    } else {
        format!("() => {{ {body}; }}")
    }
}

pub fn lower_closure_action(
    closure: &ClosureExpr,
    event_attr: &str,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> String {
    // Unwrap single-call slot forwarder `{ onTap() }` when inlining a custom `View` helper
    if closure.body.len() == 1 {
        if let Stmt::Expr(Expr::Call { callee, args, trailing_closure: None, .. }) =
            &closure.body[0]
        {
            if args.is_empty() {
                if let Expr::Ident(fn_id, _) = callee.as_ref() {
                    if let Some((slot_cl, caller_ctx)) = ctx.slot_closures.get(fn_id) {
                        return lower_closure_action(slot_cl, event_attr, caller_ctx, hooks);
                    }
                }
            }
        }
    }

    let mut inner_ctx = ctx.clone();
    let is_input_change = event_attr == "onChange";
    let mut force_event_sig = false;

    if is_input_change && !closure.params.is_empty() {
        if let ClosureParam::Single { name: p, .. } = &closure.params[0] {
            if p != "e" && p != "event" {
                inner_ctx.aliases.insert(p.clone(), "e.target.value".to_string());
                force_event_sig = true;
            }
        }
    } else {
        for p in &closure.params {
            match p {
                ClosureParam::Single { name, .. } => {
                    if name != "_" {
                        inner_ctx.aliases.remove(name);
                        inner_ctx.local_vars.insert(name.clone());
                    }
                }
                ClosureParam::Tuple(names) => {
                    for n in names {
                        if n != "_" {
                            inner_ctx.aliases.remove(n);
                            inner_ctx.local_vars.insert(n.clone());
                        }
                    }
                }
            }
        }
    }

    let mut stmts = lower_action_stmt_block_with_mode(&closure.body, &inner_ctx, hooks, false);
    if matches!(event_attr, "execute" | "onToolCall") && !stmts.is_empty() {
        if let Some(last) = stmts.last_mut() {
            if !last.starts_with("return ") && !needs_braces(last) {
                *last = format!("return {last}");
            }
        }
    }

    let body = stmts.join("; ");
    let param_sig = if force_event_sig || event_attr == "onSubmit" {
        "(e: any)".to_string()
    } else if !closure.params.is_empty() && !is_input_change {
        let parts: Vec<String> = closure
            .params
            .iter()
            .map(|p| match p {
                ClosureParam::Single { name, .. } => format!("{name}: any"),
                ClosureParam::Tuple(ns) => format!("[{}]: any", ns.join(", ")),
            })
            .collect();
        format!("({})", parts.join(", "))
    } else {
        "()".to_string()
    };

    if stmts.is_empty() {
        format!("{param_sig} => {{}}")
    } else if stmts.len() == 1 && !needs_braces(&body) {
        let clean = body.trim_end_matches(';').trim();
        if clean.starts_with('{') {
            format!("{param_sig} => ({clean})")
        } else {
            format!("{param_sig} => {clean}")
        }
    } else {
        format!("{param_sig} => {{ {body}; }}")
    }
}

fn needs_braces(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with("if ")
        || t.starts_with("if(")
        || t.starts_with("const ")
        || t.starts_with("let ")
        || t.starts_with("for ")
        || t.starts_with("while ")
        || t.starts_with("do ")
        || t.starts_with("switch ")
        || t.starts_with("try ")
        || t.starts_with("return")
}

/// Lowers a block of imperative Swift statements inside an action closure, `.task` / `.onAppear`
/// effect, or hoisted JS helper function.
/// When `prefer_functional_updaters` is `true` (inside timers & helper functions), `@State`
/// self-updates emit `setCount((__prev: any) => __prev + 1)` so closures never read stale state!
pub fn lower_action_stmt_block_with_mode(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    prefer_functional_updaters: bool,
) -> Vec<String> {
    let prefer_functional_updaters =
        prefer_functional_updaters || needs_functional_updaters(stmts, ctx, hooks);
    let mut out = Vec::new();
    let mut local_ctx = ctx.clone();

    for (stmt_idx, stmt) in stmts.iter().enumerate() {
        // Presenting a QR scanner sheet is the one-shot system scan (`lower/code_scanner.rs`).
        if let Some(sheet) = crate::lower::code_scanner::trigger_of(stmt, &local_ctx) {
            out.push(crate::lower::code_scanner::lower_trigger(sheet, None, &local_ctx, hooks));
            continue;
        }
        if let Some(lines) =
            crate::lower::code_scanner::lower_availability_if(stmt, &local_ctx, hooks)
        {
            out.extend(lines);
            continue;
        }
        match stmt {
            Stmt::Prop(prop) => {
                local_ctx.aliases.remove(&prop.name);
                local_ctx.expr_aliases.remove(&prop.name);
                local_ctx.local_vars.insert(prop.name.clone());
                if let Some(init) = &prop.init {
                    if local_ctx.is_list_expr(init) {
                        local_ctx.list_vars.insert(prop.name.clone());
                    }
                    if local_ctx.is_dict_expr(init) {
                        local_ctx.dict_vars.insert(prop.name.clone());
                    }
                    if local_ctx.is_int_expr(init)
                        || matches!(prop.type_ann.as_deref(), Some("Int" | "Int64" | "Int32"))
                    {
                        local_ctx.int_vars.insert(prop.name.clone());
                    }
                    if local_ctx.is_definitely_string(init)
                        || prop.type_ann.as_deref() == Some("String")
                    {
                        local_ctx.string_vars.insert(prop.name.clone());
                    }
                }
                let kw = if prop.is_var { "let" } else { "const" };
                // `let moved = next.remove(at: idx)` on a local `var` array mutates `next` in place
                // (`const [moved] = next.splice(idx, 1)`), matching Swift's value-type array
                // semantics and the JSX compiler's splice-reorder pattern.
                if prop.destructured_names.is_empty() {
                    if let Some(Expr::Call { callee, args, .. }) = &prop.init {
                        if let Expr::Member { target, name, optional_chain: false, .. } =
                            callee.as_ref()
                        {
                            if name == "remove" && args.len() == 1 {
                                if let (Expr::Ident(arr_var, _), Some(at_expr)) =
                                    (target.as_ref(), find_arg(args, "at", None))
                                {
                                    if local_ctx.local_vars.contains(arr_var) {
                                        let idx_js = local_ctx.lower_expr(at_expr);
                                        out.push(format!(
                                            "{kw} [{}] = {}.splice({idx_js}, 1)",
                                            crate::expr::js_safe_ident(&prop.name),
                                            crate::expr::js_safe_ident(arr_var),
                                        ));
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                }
                let init_js = prop
                    .init
                    .as_ref()
                    .map(|e| {
                        let v = local_ctx.lower_expr(e);
                        // Swift arrays have value semantics: `var next = cards` copies the array so
                        // subsequent mutations on `next` do not alias `cards`.
                        if prop.is_var
                            && local_ctx.is_list_expr(e)
                            && !matches!(e, Expr::ArrayLit(..))
                        {
                            format!("[...{v}]")
                        } else {
                            v
                        }
                    })
                    .unwrap_or_else(|| "undefined".to_string());
                if !prop.destructured_names.is_empty() {
                    for dn in &prop.destructured_names {
                        local_ctx.local_vars.insert(dn.clone());
                    }
                    out.push(format!("{kw} [{}] = {init_js}", prop.destructured_names.join(", ")));
                } else {
                    out.push(format!(
                        "{kw} {} = {init_js}",
                        crate::expr::js_safe_ident(&prop.name)
                    ));
                }
            }
            Stmt::LocalFunc(f) => {
                local_ctx.helper_funcs.insert(f.name.clone(), f.clone());
            }
            Stmt::Assign { target, op, value, .. } => {
                // `UIPasteboard.general.string = text` writes the system clipboard.
                if is_general_pasteboard_string(target) && matches!(op, AssignOp::Assign) {
                    out.push(format!(
                        "Aether.clipboard.writeText({})",
                        local_ctx.lower_expr(value)
                    ));
                    continue;
                }
                if let Some(assign_js) = lower_state_or_local_assignment(
                    target,
                    *op,
                    value,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                ) {
                    out.push(assign_js);
                }
            }
            Stmt::Guard { conditions, else_branch, .. } => {
                // Bind `guard let x = opt` before checking condition so `x` is in scope for rest of
                // block!
                let mut bool_checks = Vec::new();
                for c in conditions {
                    match c {
                        ConditionItem::Let { name, value, .. } => {
                            let rhs = value
                                .as_ref()
                                .map(|v| local_ctx.lower_expr(v))
                                .unwrap_or_else(|| local_ctx.resolve_ident_js(name));
                            // `guard let v = v` / `guard let v` re-binds an identifier that already
                            // lowers to `v`; emitting `const v = v` would redeclare a parameter
                            // (SyntaxError) or hit the TDZ, so just narrow in place.
                            if rhs != crate::expr::js_safe_ident(name) {
                                out.push(format!(
                                    "const {} = {rhs}",
                                    crate::expr::js_safe_ident(name)
                                ));
                            }
                            local_ctx.aliases.remove(name);
                            local_ctx.local_vars.insert(name.clone());
                            if let Some(v) = value {
                                if local_ctx.is_int_expr(v) {
                                    local_ctx.int_vars.insert(name.clone());
                                }
                                if local_ctx.is_list_expr(v) {
                                    local_ctx.list_vars.insert(name.clone());
                                }
                            }
                            bool_checks.push(format!("({name} != null)"));
                        }
                        ConditionItem::Bool(e) => {
                            bool_checks.push(local_ctx.lower_expr(e));
                        }
                        ConditionItem::Case { pattern, value, .. } => {
                            let subj = local_ctx.lower_expr(value);
                            bool_checks.push(local_ctx.lower_switch_pattern_cond(&subj, pattern));
                        }
                        ConditionItem::Available { .. } => {}
                    }
                }
                let cond_js = if bool_checks.is_empty() {
                    "true".to_string()
                } else {
                    bool_checks.join(" && ")
                };
                let else_stmts = lower_action_stmt_block_with_mode(
                    else_branch,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                out.push(format!("if (!({cond_js})) {{ {}; }}", else_stmts.join("; ")));
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                let cond_js = local_ctx.lower_conditions(conditions);
                // A condition folded to a constant (e.g. a field of an unrolled constant row)
                // keeps only the branch that runs.
                let folded = cond_js.trim_start_matches('(').trim_end_matches(')').trim();
                if folded == "true" || folded == "false" {
                    let branch = if folded == "true" { then_branch } else { else_branch };
                    out.extend(lower_action_stmt_block_with_mode(
                        branch,
                        &local_ctx,
                        hooks,
                        prefer_functional_updaters,
                    ));
                    continue;
                }
                let mut then_ctx = local_ctx.clone();
                local_ctx.bind_let_conditions(conditions, &mut then_ctx);
                let then_js = lower_action_stmt_block_with_mode(
                    then_branch,
                    &then_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                if else_branch.is_empty() {
                    out.push(format!("if ({cond_js}) {{ {}; }}", then_js.join("; ")));
                } else {
                    let else_js = lower_action_stmt_block_with_mode(
                        else_branch,
                        &local_ctx,
                        hooks,
                        prefer_functional_updaters,
                    );
                    out.push(format!(
                        "if ({cond_js}) {{ {}; }} else {{ {}; }}",
                        then_js.join("; "),
                        else_js.join("; ")
                    ));
                }
            }
            Stmt::Switch { subject, cases, .. } => {
                let subj_js = local_ctx.lower_expr(subject);
                let mut chain = String::new();
                for (i, c) in cases.iter().enumerate() {
                    let filtered_body: Vec<Stmt> =
                        c.body.iter().filter(|s| !matches!(s, Stmt::Break(_))).cloned().collect();
                    let body_js = lower_action_stmt_block_with_mode(
                        &filtered_body,
                        &local_ctx,
                        hooks,
                        prefer_functional_updaters,
                    )
                    .join("; ");
                    if c.is_default {
                        if chain.is_empty() {
                            chain.push_str(&body_js);
                        } else {
                            chain.push_str(&format!(" else {{ {body_js}; }}"));
                        }
                    } else {
                        let conds: Vec<String> = c
                            .items
                            .iter()
                            .map(|(pat, g)| {
                                let pc = local_ctx.lower_switch_pattern_cond(&subj_js, pat);
                                if let Some(ge) = g {
                                    format!("({pc} && ({}))", local_ctx.lower_expr(ge))
                                } else {
                                    pc
                                }
                            })
                            .collect();
                        let cond_s = conds.join(" || ");
                        if i == 0 {
                            chain.push_str(&format!("if ({cond_s}) {{ {body_js}; }}"));
                        } else {
                            chain.push_str(&format!(" else if ({cond_s}) {{ {body_js}; }}"));
                        }
                    }
                }
                if !chain.is_empty() {
                    out.push(chain);
                }
            }
            Stmt::For { pattern, iterable, where_clause, body, .. } => {
                let iter_js = local_ctx.lower_expr(iterable);
                let is_int_iter = crate::expr::const_fold::eval_static_int_range_with_ctx(
                    iterable, &local_ctx,
                )
                .is_some()
                    || matches!(
                        local_ctx.resolve_expr(iterable),
                        Expr::Binary {
                            op: crate::ast::BinOp::ClosedRange | crate::ast::BinOp::HalfOpenRange,
                            ..
                        }
                    )
                    || matches!(
                        local_ctx.resolve_expr(iterable),
                        Expr::ArrayLit(items, _) if !items.is_empty() && items.iter().all(|e| local_ctx.is_int_expr(e))
                    );
                let mut loop_ctx = local_ctx.clone();
                let pat_js = match pattern {
                    ForPattern::Single(v) => {
                        loop_ctx.aliases.remove(v);
                        loop_ctx.local_vars.insert(v.clone());
                        if is_int_iter {
                            loop_ctx.int_vars.insert(v.clone());
                        }
                        v.clone()
                    }
                    ForPattern::Tuple(vs) => {
                        for (idx, v) in vs.iter().enumerate() {
                            loop_ctx.aliases.remove(v);
                            loop_ctx.local_vars.insert(v.clone());
                            if idx == 0 {
                                loop_ctx.int_vars.insert(v.clone());
                            }
                        }
                        format!("[{}]", vs.join(", "))
                    }
                };
                let mut body_js = lower_action_stmt_block_with_mode(
                    body,
                    &loop_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                if let Some(w) = where_clause {
                    let w_js = loop_ctx.lower_expr(w);
                    body_js.insert(0, format!("if (!({w_js})) continue"));
                }
                out.push(format!(
                    "for (const {pat_js} of {iter_js}) {{ {}; }}",
                    body_js.join("; ")
                ));
            }
            Stmt::While { conditions, body, .. } => {
                let cond_js = local_ctx.lower_conditions(conditions);
                let mut loop_ctx = local_ctx.clone();
                local_ctx.bind_let_conditions(conditions, &mut loop_ctx);
                let body_js = lower_action_stmt_block_with_mode(
                    body,
                    &loop_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                out.push(format!("while ({cond_js}) {{ {}; }}", body_js.join("; ")));
            }
            Stmt::RepeatWhile { body, cond, .. } => {
                let cond_js = local_ctx.lower_expr(cond);
                let body_js = lower_action_stmt_block_with_mode(
                    body,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                out.push(format!("do {{ {}; }} while ({cond_js})", body_js.join("; ")));
            }
            Stmt::DoCatch { do_body, catch_clauses, .. } => {
                // `do { A; try await call(); B } catch { D }` -> `A; call().then(() => { B })
                // .catch((error) => { D })`, the continuation form a typed command carries.
                if let Some(js) = lower_do_catch_with_single_await(
                    do_body,
                    catch_clauses,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                ) {
                    out.extend(js);
                    continue;
                }
                let try_js = lower_action_stmt_block_with_mode(
                    do_body,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                if let Some((err_pat, cb)) = catch_clauses.first() {
                    // Swift binds the caught value to an implicit `error` constant.
                    let err_name = err_pat.as_deref().unwrap_or("error");
                    let mut c_ctx = local_ctx.clone();
                    c_ctx.local_vars.insert(err_name.to_string());
                    let catch_js = lower_action_stmt_block_with_mode(
                        cb,
                        &c_ctx,
                        hooks,
                        prefer_functional_updaters,
                    );
                    out.push(format!(
                        "try {{ {}; }} catch ({err_name}) {{ {}; }}",
                        try_js.join("; "),
                        catch_js.join("; ")
                    ));
                } else {
                    out.extend(try_js);
                }
            }
            Stmt::Defer { body, .. } => {
                out.extend(lower_action_stmt_block_with_mode(
                    body,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                ));
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    out.push(format!("return {}", local_ctx.lower_expr(v)));
                } else {
                    out.push("return".to_string());
                }
            }
            Stmt::Break(_) => out.push("break".to_string()),
            Stmt::Continue(_) => out.push("continue".to_string()),
            Stmt::Fallthrough(_) => {}
            Stmt::Expr(expr) => {
                if let Some(delay_ms) = crate::lower::state_hooks::extract_task_sleep_ms(expr) {
                    let rest = lower_action_stmt_block_with_mode(
                        &stmts[stmt_idx + 1..],
                        &local_ctx,
                        hooks,
                        prefer_functional_updaters,
                    );
                    if !rest.is_empty() {
                        out.push(format!(
                            "setTimeout(() => {{ {}; }}, {delay_ms})",
                            rest.join("; ")
                        ));
                    }
                    break;
                }
                lower_action_expr_stmt(
                    expr,
                    &local_ctx,
                    hooks,
                    prefer_functional_updaters,
                    &mut out,
                );
            }
        }
    }

    out
}

fn lower_state_or_local_assignment(
    target: &Expr,
    op: AssignOp,
    value: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    prefer_functional_updaters: bool,
) -> Option<String> {
    let unwrapped_target =
        ctx.rewrite_element_binding(target).unwrap_or_else(|| strip_self_root(target));

    // 1. Direct variable assignment (`count = 1`, `count += 1`)
    if let Expr::Ident(var_name, _) = &unwrapped_target {
        if !ctx.local_vars.contains(var_name) {
            if let Some(default_id) = hooks.focus_vars.get(var_name) {
                if matches!(value, Expr::BoolLit(true, _)) {
                    return Some(format!(
                        "Aether.focus({})",
                        crate::expr::quote_js_string(default_id)
                    ));
                }
                if matches!(value, Expr::BoolLit(false, _) | Expr::NilLit(_)) {
                    return Some(format!(
                        "Aether.blur({})",
                        crate::expr::quote_js_string(default_id)
                    ));
                }
                if let Some(eq_key) = crate::lower::state_hooks::focus_equals_key(value) {
                    let target_id = hooks
                        .focus_value_vars
                        .get(&(var_name.clone(), eq_key))
                        .unwrap_or(default_id);
                    return Some(format!(
                        "Aether.focus({})",
                        crate::expr::quote_js_string(target_id)
                    ));
                }
            }
            if let Some(init_path) = hooks.nav_path_vars.get(var_name) {
                if let Expr::ArrayLit(items, _) = value {
                    if items.is_empty() {
                        return Some(format!(
                            "router.replace({})",
                            crate::expr::quote_js_string(init_path)
                        ));
                    }
                    if let Some(last) = items.last() {
                        return Some(format!("router.replace({})", ctx.lower_expr(last)));
                    }
                }
            }
        }
        if hooks.binding_vars.contains(var_name) {
            let cb = ExtractedHooks::binding_callback_for(var_name);
            let cur_js = crate::expr::js_safe_ident(var_name);
            let rhs_js = apply_assign_op_js(&cur_js, op, &ctx.lower_expr(value));
            return Some(format!("{cb}({rhs_js})"));
        }
        if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
            let setter = hooks.setter_for(var_name);
            let state_ident = hooks.resolve_state_ident(var_name);
            if prefer_functional_updaters && op != AssignOp::Assign {
                let rhs = ctx.lower_expr(value);
                let next = apply_assign_op_js("__prev", op, &rhs);
                return Some(format!("{setter}((__prev: any) => {next})"));
            }
            if prefer_functional_updaters && expr_mentions_ident(value, var_name) {
                let mut f_ctx = ctx.clone();
                f_ctx.aliases.insert(var_name.clone(), "__prev".to_string());
                f_ctx.aliases.insert(state_ident.to_string(), "__prev".to_string());
                let rhs = f_ctx.lower_expr(value);
                return Some(format!("{setter}((__prev: any) => {rhs})"));
            }
            let rhs_js = apply_assign_op_js(state_ident, op, &ctx.lower_expr(value));
            return Some(format!("{setter}({rhs_js})"));
        }
        // Local mutable `var`
        let js_op = match op {
            AssignOp::Assign => "=",
            AssignOp::AddAssign => "+=",
            AssignOp::SubAssign => "-=",
            AssignOp::MulAssign => "*=",
            AssignOp::DivAssign => "/=",
            AssignOp::RemAssign => "%=",
        };
        let rhs = ctx.lower_expr(value);
        if op == AssignOp::AddAssign && ctx.list_vars.contains(var_name) {
            return Some(format!("{var_name} = [...{var_name}, ...{rhs}]"));
        }
        return Some(format!("{var_name} {js_op} {rhs}"));
    }

    // 2. `@State` struct property mutation (`form.email = val`) or `UIPasteboard.general.string =
    //    val`
    if let Expr::Member { target: base, name: field, .. } = &unwrapped_target {
        if field == "string" {
            if let Expr::Member { target: root, name: mid, .. } = base.as_ref() {
                if mid == "general"
                    && matches!(root.as_ref(), Expr::Ident(r, _) if r == "UIPasteboard")
                {
                    return Some(format!("Aether.clipboard.writeText({})", ctx.lower_expr(value)));
                }
            }
        }
        if let Expr::Ident(var_name, _) = base.as_ref() {
            if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                let setter = hooks.setter_for(var_name);
                let state_ident = hooks.resolve_state_ident(var_name);
                if prefer_functional_updaters {
                    let f_ctx = functional_ctx(ctx, var_name, state_ident);
                    let next_val = apply_assign_op_js(
                        &format!("__prev.{field}"),
                        op,
                        &f_ctx.lower_expr(value),
                    );
                    return Some(format!(
                        "{setter}((__prev: any) => ({{...__prev, {}: {next_val}}}))",
                        format_obj_key(field)
                    ));
                }
                let cur_field = format!("{state_ident}.{field}");
                let next_val = apply_assign_op_js(&cur_field, op, &ctx.lower_expr(value));
                return Some(format!(
                    "{setter}({{...{state_ident}, {}: {next_val}}})",
                    format_obj_key(field)
                ));
            }
        }
        // `@State` array element field mutation (`items[i].done = true`)!
        if let Expr::Subscript { target: arr_base, args: sub_args, .. } = base.as_ref() {
            if let (Expr::Ident(var_name, _), Some(idx_arg)) = (arr_base.as_ref(), sub_args.first())
            {
                if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                    let setter = hooks.setter_for(var_name);
                    let state_ident = hooks.resolve_state_ident(var_name);
                    let l_ctx = if prefer_functional_updaters {
                        functional_ctx(ctx, var_name, state_ident)
                    } else {
                        ctx.clone()
                    };
                    let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                    let idx_js = l_ctx.lower_expr(&idx_arg.value);
                    let next_val =
                        apply_assign_op_js(&format!("__el.{field}"), op, &l_ctx.lower_expr(value));
                    let mapped = format!(
                        "{cur}.map((__el: any, __i: number) => __i === ({idx_js}) ? {{...__el, {}: {next_val}}} : __el)",
                        format_obj_key(field)
                    );
                    return Some(wrap_setter(&setter, &mapped, prefer_functional_updaters));
                }
            }
            // 2D `@State` array element field mutation (`grid[r][c].done = true`)!
            if let (Expr::Subscript { target: outer_base, args: outer_args, .. }, Some(col_arg)) =
                (arr_base.as_ref(), sub_args.first())
            {
                if let (Expr::Ident(var_name, _), Some(row_arg)) =
                    (outer_base.as_ref(), outer_args.first())
                {
                    if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                        let setter = hooks.setter_for(var_name);
                        let state_ident = hooks.resolve_state_ident(var_name);
                        let l_ctx = if prefer_functional_updaters {
                            functional_ctx(ctx, var_name, state_ident)
                        } else {
                            ctx.clone()
                        };
                        let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                        let r_js = l_ctx.lower_expr(&row_arg.value);
                        let c_js = l_ctx.lower_expr(&col_arg.value);
                        let next_val = apply_assign_op_js(
                            &format!("__el.{field}"),
                            op,
                            &l_ctx.lower_expr(value),
                        );
                        let mapped = format!(
                            "{cur}.map((__row: any, __r: number) => __r === ({r_js}) ? __row.map((__el: any, __c: number) => __c === ({c_js}) ? {{...__el, {}: {next_val}}} : __el) : __row)",
                            format_obj_key(field)
                        );
                        return Some(wrap_setter(&setter, &mapped, prefer_functional_updaters));
                    }
                }
            }
        }
    }

    // 3. `@State` array or dictionary subscript mutation (`board[idx] = turn`, `counts[k] = v`,
    //    `grid[r][c] = v`)
    if let Expr::Subscript { target: coll_base, args: sub_args, .. } = &unwrapped_target {
        if let (Expr::Subscript { target: outer_base, args: outer_args, .. }, Some(col_arg)) =
            (coll_base.as_ref(), sub_args.first())
        {
            if let (Expr::Ident(var_name, _), Some(row_arg)) =
                (outer_base.as_ref(), outer_args.first())
            {
                if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                    let setter = hooks.setter_for(var_name);
                    let state_ident = hooks.resolve_state_ident(var_name);
                    let l_ctx = if prefer_functional_updaters {
                        functional_ctx(ctx, var_name, state_ident)
                    } else {
                        ctx.clone()
                    };
                    let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                    let r_js = l_ctx.lower_expr(&row_arg.value);
                    let c_js = l_ctx.lower_expr(&col_arg.value);
                    let next_v = apply_assign_op_js("__el", op, &l_ctx.lower_expr(value));
                    let next = format!(
                        "{cur}.map((__row: any, __r: number) => __r === ({r_js}) ? __row.map((__el: any, __c: number) => __c === ({c_js}) ? {next_v} : __el) : __row)"
                    );
                    return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                }
            }
        }
        if let (Expr::Ident(var_name, _), Some(key_arg)) = (coll_base.as_ref(), sub_args.first()) {
            if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                let setter = hooks.setter_for(var_name);
                let state_ident = hooks.resolve_state_ident(var_name);
                let is_dict =
                    ctx.dict_vars.contains(var_name) || ctx.dict_vars.contains(state_ident);
                let l_ctx = if prefer_functional_updaters {
                    functional_ctx(ctx, var_name, state_ident)
                } else {
                    ctx.clone()
                };
                let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                let key_js = l_ctx.lower_expr(&key_arg.value);
                if is_dict {
                    if matches!(value, Expr::NilLit(_)) {
                        let next = format!(
                            "((__d: any) => {{ const {{[{key_js}]: _, ...__rest}} = __d; return __rest; }})({cur})"
                        );
                        return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                    }
                    let cur_v = if let Some(def_arg) =
                        sub_args.iter().find(|a| a.label.as_deref() == Some("default"))
                    {
                        format!("({cur}[{key_js}] ?? {})", l_ctx.lower_expr(&def_arg.value))
                    } else {
                        format!("{cur}[{key_js}]")
                    };
                    let next_v = apply_assign_op_js(&cur_v, op, &l_ctx.lower_expr(value));
                    let next = format!("{{...{cur}, [{key_js}]: {next_v}}}");
                    return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                }
                let next_v = apply_assign_op_js("__el", op, &l_ctx.lower_expr(value));
                let next = format!(
                    "{cur}.map((__el: any, __i: number) => __i === ({key_js}) ? {next_v} : __el)"
                );
                return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
            }
        }
    }

    let lhs = ctx.lower_expr(&unwrapped_target);
    let rhs = ctx.lower_expr(value);
    let js_op = match op {
        AssignOp::Assign => "=",
        AssignOp::AddAssign => "+=",
        AssignOp::SubAssign => "-=",
        AssignOp::MulAssign => "*=",
        AssignOp::DivAssign => "/=",
        AssignOp::RemAssign => "%=",
    };
    Some(format!("{lhs} {js_op} {rhs}"))
}

/// Rewrites a `self.x...` chain root into the bare identifier `x...`.
fn strip_self_root(expr: &Expr) -> Expr {
    match expr {
        Expr::Member { target, name, span, .. } if matches!(target.as_ref(), Expr::SelfRef(_)) => {
            Expr::Ident(name.clone(), *span)
        }
        Expr::Member { target, optional_chain, name, span } => Expr::Member {
            target: Box::new(strip_self_root(target)),
            optional_chain: *optional_chain,
            name: name.clone(),
            span: *span,
        },
        Expr::Subscript { target, optional_chain, args, span } => Expr::Subscript {
            target: Box::new(strip_self_root(target)),
            optional_chain: *optional_chain,
            args: args.clone(),
            span: *span,
        },
        other => other.clone(),
    }
}

/// Clones `ctx` with the state variable aliased to `__prev` for functional updaters.
fn functional_ctx(ctx: &ExprLowerContext, var_name: &str, state_ident: &str) -> ExprLowerContext {
    let mut f_ctx = ctx.clone();
    f_ctx.aliases.insert(var_name.to_string(), "__prev".to_string());
    f_ctx.aliases.insert(state_ident.to_string(), "__prev".to_string());
    f_ctx
}

/// Emits `setter(next)` or, in functional mode, `setter((__prev: any) => next)`.
fn wrap_setter(setter: &str, next: &str, functional: bool) -> String {
    if functional {
        if next.starts_with('{') {
            format!("{setter}((__prev: any) => ({next}))")
        } else {
            format!("{setter}((__prev: any) => {next})")
        }
    } else {
        format!("{setter}({next})")
    }
}

/// Returns the root identifier written by an assignment target (`a`, `a.b`, `a[i].c`, `self.a`).
fn assign_root_ident(target: &Expr) -> Option<&str> {
    match target {
        Expr::Ident(n, _) => Some(n.as_str()),
        Expr::Member { target: t, name, .. } => {
            if matches!(t.as_ref(), Expr::SelfRef(_)) {
                Some(name.as_str())
            } else {
                assign_root_ident(t)
            }
        }
        Expr::Subscript { target: t, .. } => assign_root_ident(t),
        _ => None,
    }
}

const MUTATING_METHODS: &[&str] = &[
    "toggle",
    "append",
    "insert",
    "remove",
    "removeFirst",
    "removeLast",
    "removeAll",
    "removeValue",
    "reverse",
    "sort",
    "swapAt",
    "shuffle",
];

pub(crate) fn count_state_writes(stmts: &[Stmt], counts: &mut HashMap<String, usize>) {
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, .. } => {
                if let Some(root) = assign_root_ident(target) {
                    *counts.entry(root.to_string()).or_default() += 1;
                }
            }
            Stmt::Expr(Expr::Call { callee, trailing_closure, .. }) => {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    if MUTATING_METHODS.contains(&name.as_str()) {
                        if let Some(root) = assign_root_ident(target) {
                            *counts.entry(root.to_string()).or_default() += 1;
                        }
                    }
                }
                if let (Expr::Ident(f, _), Some(tc)) = (callee.as_ref(), trailing_closure) {
                    if f == "withAnimation" {
                        count_state_writes(&tc.body, counts);
                    }
                }
            }
            Stmt::If { then_branch, else_branch, .. } => {
                count_state_writes(then_branch, counts);
                count_state_writes(else_branch, counts);
            }
            Stmt::Guard { else_branch, .. } => count_state_writes(else_branch, counts),
            Stmt::Switch { cases, .. } => {
                for c in cases {
                    count_state_writes(&c.body, counts);
                }
            }
            // A single write inside a loop body may execute many times.
            Stmt::For { body, .. } | Stmt::While { body, .. } | Stmt::RepeatWhile { body, .. } => {
                let mut inner = HashMap::new();
                count_state_writes(body, &mut inner);
                for (k, v) in inner {
                    *counts.entry(k).or_default() += v.max(1) * 2;
                }
            }
            Stmt::DoCatch { do_body, catch_clauses, .. } => {
                count_state_writes(do_body, counts);
                for (_, cb) in catch_clauses {
                    count_state_writes(cb, counts);
                }
            }
            Stmt::Defer { body, .. } => count_state_writes(body, counts),
            _ => {}
        }
    }
}

/// `true` when a block writes the same `@State` variable more than once (or inside a loop), in
/// which case plain `setX({...x, ...})` updaters would each spread the same stale snapshot.
fn needs_functional_updaters(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> bool {
    let mut counts = HashMap::new();
    count_state_writes(stmts, &mut counts);
    counts
        .iter()
        .any(|(name, n)| *n >= 2 && !ctx.local_vars.contains(name) && hooks.is_state_var(name))
}

fn apply_assign_op_js(cur_js: &str, op: AssignOp, rhs_js: &str) -> String {
    match op {
        AssignOp::Assign => rhs_js.to_string(),
        AssignOp::AddAssign => format!("{cur_js} + ({rhs_js})"),
        AssignOp::SubAssign => format!("{cur_js} - ({rhs_js})"),
        AssignOp::MulAssign => format!("{cur_js} * ({rhs_js})"),
        AssignOp::DivAssign => format!("{cur_js} / ({rhs_js})"),
        AssignOp::RemAssign => format!("{cur_js} % ({rhs_js})"),
    }
}

fn lower_action_expr_stmt(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    prefer_functional_updaters: bool,
    out: &mut Vec<String>,
) {
    let Expr::Call { callee, args, trailing_closure, .. } = expr else {
        out.push(ctx.lower_expr(expr));
        return;
    };

    // `updateProduct(["price": p], rollbackId: "save")` -> `updateProduct({price: p},
    // {rollbackId: 'save'})`: trailing labeled arguments are the updater's options object.
    if let Expr::Ident(fn_name, _) = callee.as_ref() {
        let is_entity_updater =
            hooks.entity_vars.values().any(|(upd, rem)| upd == fn_name || rem == fn_name);
        if is_entity_updater && args.iter().any(|a| a.label.is_some()) {
            let fn_js = ctx.resolve_ident_js(fn_name);
            out.push(format!("{fn_js}({})", lower_args_with_options_bag(args, ctx).join(", ")));
            return;
        }
    }

    // 1. `withAnimation(...) { ... }` -> unwrap and lower closure statements directly!
    if let Expr::Ident(fn_name, _) = callee.as_ref() {
        match fn_name.as_str() {
            "print" | "debugPrint" | "NSLog" | "dump" => return,
            // `Task { ... }` starts an async context; handlers are already asynchronous.
            "withAnimation" | "Task" => {
                // The body is the trailing closure, or the last argument
                // (`withAnimation(.snappy, { ... })`).
                let body = trailing_closure.as_deref().or_else(|| match args.last() {
                    Some(CallArg { value: Expr::Closure(c), .. }) => Some(c),
                    _ => None,
                });
                if let Some(tc) = body {
                    out.extend(lower_action_stmt_block_with_mode(
                        &tc.body,
                        ctx,
                        hooks,
                        prefer_functional_updaters,
                    ));
                }
                return;
            }
            "navigate" if !args.is_empty() => {
                let p = ctx.lower_expr(&args[0].value);
                out.push(format!("Aether.router.push({p})"));
                return;
            }
            "goBack" => {
                out.push("Aether.router.back()".to_string());
                return;
            }
            "copyToClipboard" if !args.is_empty() => {
                out.push(format!("Aether.clipboard.writeText({})", ctx.lower_expr(&args[0].value)));
                return;
            }
            "showToast" if !args.is_empty() => {
                out.push(format!("Aether.toast({})", ctx.lower_expr(&args[0].value)));
                return;
            }
            "haptic" => {
                let style = args
                    .first()
                    .map(|a| ctx.lower_expr(&a.value))
                    .unwrap_or_else(|| "'light'".to_string());
                out.push(format!("Aether.haptic({style})"));
                return;
            }
            _ => {}
        }
    }

    // 2. Value-type mutating methods on `@State` / `@Binding` / local `var` (`flag.toggle()`,
    //    `items.append(...)`, etc.), projected `$entity.update(...)` / `$items.reload(...)`, and
    //    UIKit haptic generator shims (`UIImpactFeedbackGenerator(style:).impactOccurred()`).
    let unwrapped_callee = match callee.as_ref() {
        Expr::Binding { target: inner, .. } => inner.as_ref(),
        other => other,
    };
    if let Expr::Member { target, name, .. } = unwrapped_callee {
        if matches!(name.as_str(), "async" | "asyncAfter") {
            if let Some(tc) = trailing_closure {
                out.extend(lower_action_stmt_block_with_mode(
                    &tc.body,
                    ctx,
                    hooks,
                    prefer_functional_updaters,
                ));
                return;
            }
        }
        if let Some(tc) = trailing_closure {
            if matches!(target.as_ref(), Expr::Ident(ns, _) if ns == "Aether")
                && matches!(name.as_str(), "delayed" | "throttle" | "debounce")
            {
                let ms = args
                    .first()
                    .map(|a| ctx.lower_expr(&a.value))
                    .unwrap_or_else(|| "0".to_string());
                let stmts_js = lower_action_stmt_block_with_mode(
                    &tc.body,
                    ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                let body = stmts_js.join("; ");
                if name == "delayed" {
                    out.push(format!("Aether.delayed({ms}, () => {{ {body}; }})"));
                } else {
                    out.push(format!("Aether.{name}({ms}, () => {{ {body}; }})()"));
                }
                return;
            }
            if matches!(
                target.as_ref(),
                Expr::Member { target: outer, name: sub, .. }
                    if sub == "clipboard" && matches!(outer.as_ref(), Expr::Ident(ns, _) if ns == "Aether")
            ) && name == "readText"
            {
                let param = match tc.params.first() {
                    Some(ClosureParam::Single { name, .. }) => name.as_str(),
                    _ => "text",
                };
                let mut inner_ctx = ctx.clone();
                inner_ctx.local_vars.insert(param.to_string());
                let stmts_js = lower_action_stmt_block_with_mode(
                    &tc.body,
                    &inner_ctx,
                    hooks,
                    prefer_functional_updaters,
                );
                out.push(format!(
                    "Aether.clipboard.readText().then(({param}: any) => {{ {}; }})",
                    stmts_js.join("; ")
                ));
                return;
            }
        }
        let inner_target = match target.as_ref() {
            Expr::Binding { target: inner, .. } => inner.as_ref(),
            other => other,
        };
        if let Expr::Ident(var_name, _) = inner_target {
            if let Some((upd, rem)) = hooks.entity_vars.get(var_name) {
                match name.as_str() {
                    "update" => {
                        out.push(format!(
                            "{upd}({})",
                            lower_args_with_options_bag(args, ctx).join(", ")
                        ));
                        return;
                    }
                    "remove" | "delete" => {
                        out.push(format!("{rem}()"));
                        return;
                    }
                    _ => {}
                }
            }
            if let Some(res_id) =
                ctx.entity_set_vars.get(var_name).or_else(|| ctx.query_vars.get(var_name))
            {
                if matches!(name.as_str(), "reload" | "refresh") {
                    let res_q = crate::expr::quote_js_string(res_id);
                    if args.is_empty() {
                        out.push(format!("Aether.fetchResource({res_q})"));
                    } else {
                        out.push(format!(
                            "Aether.fetchResource({res_q}, {})",
                            lower_args_with_options_bag(args, ctx).join(", ")
                        ));
                    }
                    return;
                }
            }
        }
        if let Expr::Call { callee: gen_callee, args: gen_args, .. } = target.as_ref() {
            if let Expr::Ident(gen_name, _) = gen_callee.as_ref() {
                match (gen_name.as_str(), name.as_str()) {
                    ("UIImpactFeedbackGenerator", "impactOccurred") => {
                        let style = gen_args
                            .first()
                            .map(|a| ctx.lower_expr(&a.value))
                            .unwrap_or_else(|| "'medium'".to_string());
                        out.push(format!("Aether.haptic({style})"));
                        return;
                    }
                    ("UINotificationFeedbackGenerator", "notificationOccurred") => {
                        let style = args
                            .first()
                            .map(|a| ctx.lower_expr(&a.value))
                            .unwrap_or_else(|| "'success'".to_string());
                        out.push(format!("Aether.haptic({style})"));
                        return;
                    }
                    ("UISelectionFeedbackGenerator", "selectionChanged") => {
                        out.push("Aether.haptic('selection')".to_string());
                        return;
                    }
                    _ => {}
                }
            }
        }
        if let Some(mut_js) = try_lower_mutating_method(
            target,
            name,
            args,
            trailing_closure.as_deref(),
            ctx,
            hooks,
            prefer_functional_updaters,
        ) {
            out.push(mut_js);
            return;
        }
    }

    out.push(ctx.lower_expr(expr));
}

fn try_lower_mutating_method(
    target: &Expr,
    method: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    prefer_functional_updaters: bool,
) -> Option<String> {
    // `self.flag.toggle()` / `self.items.append(x)` mutate the plain state variable.
    let stripped = ctx.rewrite_element_binding(target).unwrap_or_else(|| strip_self_root(target));
    let target = &stripped;
    // `.toggle()` on Bool (`flag.toggle()`, `items[i].done.toggle()`, or `@Binding isOn.toggle()`)
    if method == "toggle" && args.is_empty() {
        if let Expr::Ident(var_name, _) = target {
            if hooks.binding_vars.contains(var_name) {
                let cb = ExtractedHooks::binding_callback_for(var_name);
                let js_id = crate::expr::js_safe_ident(var_name);
                return Some(format!("{cb}(!{js_id})"));
            }
            if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                let setter = hooks.setter_for(var_name);
                let state_ident = hooks.resolve_state_ident(var_name);
                if prefer_functional_updaters {
                    return Some(format!("{setter}((__prev: any) => !__prev)"));
                }
                return Some(format!("{setter}(!{state_ident})"));
            }
            return Some(format!("{var_name} = !{var_name}"));
        }
        if let Expr::Member { target: sub_t, name: field, .. } = target {
            if let Expr::Subscript { target: arr_base, args: sub_args, .. } = sub_t.as_ref() {
                if let (Expr::Ident(var_name, _), Some(idx_arg)) =
                    (arr_base.as_ref(), sub_args.first())
                {
                    if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                        let setter = hooks.setter_for(var_name);
                        let state_ident = hooks.resolve_state_ident(var_name);
                        let l_ctx = if prefer_functional_updaters {
                            functional_ctx(ctx, var_name, state_ident)
                        } else {
                            ctx.clone()
                        };
                        let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                        let idx_js = l_ctx.lower_expr(&idx_arg.value);
                        let next = format!(
                            "{cur}.map((__el: any, __i: number) => __i === ({idx_js}) ? {{...__el, {}: !__el.{field}}} : __el)",
                            format_obj_key(field)
                        );
                        return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                    }
                }
                // 2D `@State` array element field `.toggle()` (`grid[r][c].isActive.toggle()`)
                if let (
                    Expr::Subscript { target: outer_base, args: outer_args, .. },
                    Some(col_arg),
                ) = (arr_base.as_ref(), sub_args.first())
                {
                    if let (Expr::Ident(var_name, _), Some(row_arg)) =
                        (outer_base.as_ref(), outer_args.first())
                    {
                        if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                            let setter = hooks.setter_for(var_name);
                            let state_ident = hooks.resolve_state_ident(var_name);
                            let l_ctx = if prefer_functional_updaters {
                                functional_ctx(ctx, var_name, state_ident)
                            } else {
                                ctx.clone()
                            };
                            let cur =
                                if prefer_functional_updaters { "__prev" } else { state_ident };
                            let r_js = l_ctx.lower_expr(&row_arg.value);
                            let c_js = l_ctx.lower_expr(&col_arg.value);
                            let next = format!(
                                "{cur}.map((__row: any, __r: number) => __r === ({r_js}) ? __row.map((__el: any, __c: number) => __c === ({c_js}) ? {{...__el, {}: !__el.{field}}} : __el) : __row)",
                                format_obj_key(field)
                            );
                            return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                        }
                    }
                }
            }
            // `@State` struct field toggle (`settings.isOn.toggle()`).
            if let Expr::Ident(var_name, _) = sub_t.as_ref() {
                if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                    let setter = hooks.setter_for(var_name);
                    let state_ident = hooks.resolve_state_ident(var_name);
                    let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                    let next = format!("{{...{cur}, {}: !{cur}.{field}}}", format_obj_key(field));
                    return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                }
            }
        }
        // 1D or 2D `@State` Bool array `.toggle()` (`flags[i].toggle()`, `grid[r][c].toggle()`)
        if let Expr::Subscript { target: arr_base, args: sub_args, .. } = target {
            if let (Expr::Ident(var_name, _), Some(idx_arg)) = (arr_base.as_ref(), sub_args.first())
            {
                if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                    let setter = hooks.setter_for(var_name);
                    let state_ident = hooks.resolve_state_ident(var_name);
                    let l_ctx = if prefer_functional_updaters {
                        functional_ctx(ctx, var_name, state_ident)
                    } else {
                        ctx.clone()
                    };
                    let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                    let idx_js = l_ctx.lower_expr(&idx_arg.value);
                    let next = format!(
                        "{cur}.map((__el: any, __i: number) => __i === ({idx_js}) ? !__el : __el)"
                    );
                    return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                }
            }
            if let (Expr::Subscript { target: outer_base, args: outer_args, .. }, Some(col_arg)) =
                (arr_base.as_ref(), sub_args.first())
            {
                if let (Expr::Ident(var_name, _), Some(row_arg)) =
                    (outer_base.as_ref(), outer_args.first())
                {
                    if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                        let setter = hooks.setter_for(var_name);
                        let state_ident = hooks.resolve_state_ident(var_name);
                        let l_ctx = if prefer_functional_updaters {
                            functional_ctx(ctx, var_name, state_ident)
                        } else {
                            ctx.clone()
                        };
                        let cur = if prefer_functional_updaters { "__prev" } else { state_ident };
                        let r_js = l_ctx.lower_expr(&row_arg.value);
                        let c_js = l_ctx.lower_expr(&col_arg.value);
                        let next = format!(
                            "{cur}.map((__row: any, __r: number) => __r === ({r_js}) ? __row.map((__el: any, __c: number) => __c === ({c_js}) ? !__el : __el) : __row)"
                        );
                        return Some(wrap_setter(&setter, &next, prefer_functional_updaters));
                    }
                }
            }
        }
    }

    // Collection mutations on `Expr::Ident(var_name)`
    let Expr::Ident(var_name, _) = target else {
        return None;
    };

    if !ctx.local_vars.contains(var_name) {
        if let Some(init_path) = hooks.nav_path_vars.get(var_name) {
            match method {
                "append" if args.len() == 1 => {
                    let v = ctx.lower_expr(&args[0].value);
                    return Some(format!("router.push({v})"));
                }
                "removeLast" => {
                    return Some("router.back()".to_string());
                }
                "removeAll" if trailing_closure.is_none() && args.is_empty() => {
                    return Some(format!(
                        "router.replace({})",
                        crate::expr::quote_js_string(init_path)
                    ));
                }
                _ => {}
            }
        }
    }

    let is_state = !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name);
    let is_binding = !is_state && hooks.binding_vars.contains(var_name);
    let binding_cur = crate::expr::js_safe_ident(var_name);
    let cur = if is_state {
        if prefer_functional_updaters {
            "__prev"
        } else {
            hooks.resolve_state_ident(var_name)
        }
    } else if is_binding {
        binding_cur.as_str()
    } else {
        var_name.as_str()
    };

    let next_coll = match method {
        "append" if args.len() == 1 => {
            let v = ctx.lower_expr(&args[0].value);
            if args[0].label.as_deref() == Some("contentsOf") {
                Some(format!("[...{cur}, ...{v}]"))
            } else {
                if !is_state && !is_binding {
                    return Some(format!("{var_name}.push({v})"));
                }
                Some(format!("[...{cur}, {v}]"))
            }
        }
        "insert" if args.len() == 2 => {
            let v = ctx.lower_expr(&args[0].value);
            let idx = find_arg(args, "at", Some(1)).map(|e| ctx.lower_expr(e))?;
            if !is_state && !is_binding {
                return Some(format!("{var_name}.splice({idx}, 0, {v})"));
            }
            Some(format!("[...{cur}.slice(0, {idx}), {v}, ...{cur}.slice({idx})]"))
        }
        // `Set.insert(elem)`: Sets lower to arrays, so keep elements unique.
        "insert" if args.len() == 1 && args[0].label.is_none() => {
            let v = ctx.lower_expr(&args[0].value);
            Some(format!("(({cur}).includes({v}) ? {cur} : [...{cur}, {v}])"))
        }
        "remove" if args.len() == 1 => {
            if let Some(at_expr) = find_arg(args, "at", None) {
                let idx = ctx.lower_expr(at_expr);
                Some(format!("{cur}.filter((_: any, __i: number) => __i !== ({idx}))"))
            } else {
                // `Set.remove(elem)`
                let elem = ctx.lower_expr(&args[0].value);
                Some(format!("{cur}.filter((__x: any) => __x !== ({elem}))"))
            }
        }
        "removeFirst" => {
            let n =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "1".to_string());
            Some(format!("{cur}.slice({n})"))
        }
        "removeLast" => {
            let n =
                args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "1".to_string());
            Some(format!("{cur}.slice(0, Math.max(0, {cur}.length - ({n})))"))
        }
        "removeAll" => {
            let cl_opt = trailing_closure.or_else(|| {
                args.first().and_then(|a| match &a.value {
                    Expr::Closure(c) => Some(c),
                    _ => None,
                })
            });
            if let Some(cl) = cl_opt {
                let pred_fn = lower_closure_to_arrow(cl, 1, ctx);
                Some(format!("{cur}.filter((__el: any) => !({pred_fn})(__el))"))
            } else if ctx.dict_vars.contains(var_name) {
                Some("{}".to_string())
            } else {
                Some("[]".to_string())
            }
        }
        "removeValue" if args.len() == 1 => {
            let k = ctx.lower_expr(&args[0].value);
            Some(format!(
                "((__d: any) => {{ const {{[{k}]: _, ...__rest}} = __d; return __rest; }})({cur})"
            ))
        }
        "reverse" if args.is_empty() => Some(format!("[...{cur}].reverse()")),
        "shuffle" if args.is_empty() => Some(format!("[...{cur}].reverse()")),
        "swapAt" if args.len() == 2 => {
            let i = ctx.lower_expr(&args[0].value);
            let j = ctx.lower_expr(&args[1].value);
            Some(format!(
                "{cur}.map((__el: any, __k: number) => (__k === ({i}) ? {cur}[{j}] : (__k === ({j}) ? {cur}[{i}] : __el)))"
            ))
        }
        "sort" => {
            if let Some(cl) = trailing_closure {
                let (p_sig, inner_ctx) =
                    crate::expr::comprehensions::bind_closure_params(cl, 2, ctx);
                let pred =
                    crate::expr::comprehensions::lower_closure_expr_body(&cl.body, &inner_ctx);
                Some(format!("[...{cur}].sort({p_sig} => (({pred}) ? -1 : 1))"))
            } else {
                Some(format!(
                    "[...{cur}].sort((__a: any, __b: any) => (__a < __b ? -1 : (__a > __b ? 1 : 0)))"
                ))
            }
        }
        _ => None,
    }?;

    if is_state {
        let setter = hooks.setter_for(var_name);
        if prefer_functional_updaters && next_coll.contains("__prev") {
            Some(format!("{setter}((__prev: any) => {next_coll})"))
        } else {
            Some(format!("{setter}({next_coll})"))
        }
    } else if is_binding {
        let cb = ExtractedHooks::binding_callback_for(var_name);
        Some(format!("{cb}({next_coll})"))
    } else {
        Some(format!("{var_name} = {next_coll}"))
    }
}

fn expr_mentions_ident(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Ident(n, _) => n == target,
        Expr::Member { target: t, .. }
        | Expr::Unary { expr: t, .. }
        | Expr::Binding { target: t, .. }
        | Expr::Try { expr: t, .. }
        | Expr::Await { expr: t, .. }
        | Expr::TypeCast { expr: t, .. }
        | Expr::IsType { expr: t, .. } => expr_mentions_ident(t, target),
        Expr::Binary { left, right, .. } => {
            expr_mentions_ident(left, target) || expr_mentions_ident(right, target)
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => {
            expr_mentions_ident(cond, target)
                || expr_mentions_ident(then_expr, target)
                || expr_mentions_ident(else_expr, target)
        }
        Expr::Subscript { target: t, args, .. } => {
            expr_mentions_ident(t, target)
                || args.iter().any(|a| expr_mentions_ident(&a.value, target))
        }
        Expr::Call { callee, args, .. } => {
            expr_mentions_ident(callee, target)
                || args.iter().any(|a| expr_mentions_ident(&a.value, target))
        }
        Expr::ArrayLit(items, _) => items.iter().any(|e| expr_mentions_ident(e, target)),
        Expr::DictLit(pairs, _) => pairs
            .iter()
            .any(|(k, v)| expr_mentions_ident(k, target) || expr_mentions_ident(v, target)),
        Expr::StringTemplate(parts, _) => parts.iter().any(|p| match p {
            crate::ast::StringPart::Interpolation(sub) => expr_mentions_ident(sub, target),
            crate::ast::StringPart::Literal(_) => false,
        }),
        _ => false,
    }
}

/// Lowers positional arguments in order, then any labeled ones as one trailing options object
/// (`f(a, key: v)` -> `f(a, {key: v})`), the JS convention for Swift argument labels.
pub fn lower_args_with_options_bag(args: &[CallArg], ctx: &ExprLowerContext) -> Vec<String> {
    let mut out: Vec<String> =
        args.iter().filter(|a| a.label.is_none()).map(|a| ctx.lower_expr(&a.value)).collect();
    let opts: Vec<String> = args
        .iter()
        .filter_map(|a| a.label.as_deref().map(|l| format!("{l}: {}", ctx.lower_expr(&a.value))))
        .collect();
    if !opts.is_empty() {
        out.push(format!("{{{}}}", opts.join(", ")));
    }
    out
}

/// The awaited call of `try await call()` / `await call()` as a statement, if it is one.
fn awaited_call(stmt: &Stmt) -> Option<&Expr> {
    let Stmt::Expr(e) = stmt else {
        return None;
    };
    let mut e = e;
    let mut saw_await = false;
    loop {
        match e {
            Expr::Try { expr, .. } => e = expr,
            Expr::Await { expr, .. } => {
                saw_await = true;
                e = expr;
            }
            _ => break,
        }
    }
    (saw_await && matches!(e, Expr::Call { .. })).then_some(e)
}

/// `do { A; try await call(); B } catch { D }` with exactly one top-level `await` and at most one
/// `catch` -> `A; call().then(() => { B; }).catch((error) => { D; })`.
fn lower_do_catch_with_single_await(
    do_body: &[Stmt],
    catch_clauses: &[(Option<String>, Vec<Stmt>)],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    prefer_functional_updaters: bool,
) -> Option<Vec<String>> {
    if catch_clauses.len() > 1 {
        return None;
    }
    let awaits: Vec<usize> =
        (0..do_body.len()).filter(|&i| awaited_call(&do_body[i]).is_some()).collect();
    let [i] = awaits[..] else {
        return None;
    };
    let call = awaited_call(&do_body[i])?;
    let mut out =
        lower_action_stmt_block_with_mode(&do_body[..i], ctx, hooks, prefer_functional_updaters);
    let call_js = ctx.lower_expr(call);
    let rest = lower_action_stmt_block_with_mode(
        &do_body[i + 1..],
        ctx,
        hooks,
        prefer_functional_updaters,
    );
    let mut js = format!("{call_js}.then(() => {{ {}; }})", rest.join("; "));
    if let Some((err_pat, cb)) = catch_clauses.first() {
        let err_name = err_pat.as_deref().unwrap_or("error");
        let mut c_ctx = ctx.clone();
        c_ctx.local_vars.insert(err_name.to_string());
        let catch_js =
            lower_action_stmt_block_with_mode(cb, &c_ctx, hooks, prefer_functional_updaters);
        js.push_str(&format!(".catch(({err_name}: any) => {{ {}; }})", catch_js.join("; ")));
    }
    out.push(js);
    Some(out)
}

/// `UIPasteboard.general.string`.
fn is_general_pasteboard_string(target: &Expr) -> bool {
    let Expr::Member { target: general, name, .. } = target else {
        return false;
    };
    let Expr::Member { target: pb, name: g, .. } = general.as_ref() else {
        return false;
    };
    name == "string"
        && g == "general"
        && matches!(pb.as_ref(), Expr::Ident(n, _) if n == "UIPasteboard")
}
