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

//! Lowers statement lists (`Stmt::If`, `Stmt::When`, `Stmt::For`, `Stmt::Prop`,
//! `Stmt::Expr`), custom `@Composable` helper declarations, and custom
//! component call sites into canonical TSX.

use crate::ast::{CallArg, Expr, FunDecl, LambdaExpr, Stmt, WhenBranch, WhenCond};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_handler;
use crate::lower::composables::lower_composable_call;
use crate::lower::modifiers::{
    escape_jsx_double_quoted, format_jsx_attr_val, lower_modifier_chain, LoweredModifier,
};
use crate::lower::repeaters::{
    extract_lambda_item_and_index, lower_for_or_foreach_to_jsx, try_lower_lazy_scope_stmt,
    RepeaterFilterSpec,
};
use crate::lower::state_hooks::{extract_hooks_from_stmts, is_hook_prop, ExtractedHooks};
use crate::lower::styles::find_arg;

/// Formats an opening JSX tag (`<div className="..." style={{...}} id="...">` or `<div ... />`).
pub fn format_opening_tag(tag: &str, modi: &LoweredModifier, self_closing: bool) -> String {
    let mut parts = Vec::new();
    let mut deduped_attrs: Vec<(String, String)> = Vec::with_capacity(modi.attrs.len());
    for (k, v) in &modi.attrs {
        if let Some(existing) = deduped_attrs.iter_mut().find(|(ek, _)| ek == k) {
            existing.1 = v.clone();
        } else {
            deduped_attrs.push((k.clone(), v.clone()));
        }
    }
    for (k, v) in deduped_attrs {
        parts.push(format!("{k}={v}"));
    }
    if let Some(cls_attr) = modi.format_class_name_attr() {
        parts.push(cls_attr);
    }
    if !modi.styles.is_empty() {
        // Deduplicate style keys keeping the last occurrence while preserving order of first
        // occurrence
        let mut deduped: Vec<(String, String)> = Vec::with_capacity(modi.styles.len());
        for (k, v) in &modi.styles {
            if let Some(existing) = deduped.iter_mut().find(|(ek, _)| ek == k) {
                existing.1 = v.clone();
            } else {
                deduped.push((k.clone(), v.clone()));
            }
        }
        let style_entries: Vec<String> =
            deduped.into_iter().map(|(k, v)| format!("{k}: {v}")).collect();
        parts.push(format!("style={{{{{}}}}}", style_entries.join(", ")));
    }
    let suffix = if self_closing { " />" } else { ">" };
    if parts.is_empty() {
        format!("<{tag}{suffix}")
    } else {
        format!("<{tag} {}{suffix}", parts.join(" "))
    }
}

/// Checks if `stmts` consists of a single `Text(...)` call without modifiers or styling,
/// returning its inline JSX text or `{expr}` representation.
pub fn extract_single_unstyled_text_child(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
) -> Option<String> {
    if stmts.len() != 1 {
        return None;
    }
    let Stmt::Expr(Expr::Call { callee, args, trailing_lambda: None, .. }) = &stmts[0] else {
        return None;
    };
    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return None;
    };
    if fn_name != "Text" {
        return None;
    }
    // Must only have a single text argument (named `text` or positional 0) and no styling/modifier
    // args
    if args.len() != 1 {
        return None;
    }
    if let Some(name) = &args[0].name {
        if name != "text" {
            return None;
        }
    }
    Some(format_inline_text_expr(&args[0].value, ctx))
}

pub fn format_inline_text_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        Expr::StringLit(s, _) => {
            if s.contains('\n')
                || s.contains('{')
                || s.contains('}')
                || s.contains('<')
                || s.contains('>')
            {
                format!("{{{}}}", crate::expr::quote_js_string(s))
            } else {
                escape_jsx_double_quoted(s)
            }
        }
        // `Text(count.toString())` on an `Int` / `Long`: a JSX text child already renders the
        // number as its decimal string, so the binding stays the plain value (`{count}`).
        Expr::Call { callee, args, trailing_lambda: None, .. }
            if args.is_empty()
                && matches!(callee.as_ref(), Expr::Member { name, target, null_safe: false, .. }
                    if name == "toString" && ctx.is_int_expr(target)) =>
        {
            let Expr::Member { target, .. } = callee.as_ref() else { unreachable!() };
            format!("{{{}}}", ctx.lower_expr(target))
        }
        other => format!("{{{}}}", ctx.lower_expr(other)),
    }
}

/// Lowers a slice of statements inside a `@Composable` block into JSX lines.
pub fn lower_stmt_list_to_jsx(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut local_ctx = ctx.clone();

    for (idx, stmt) in stmts.iter().enumerate() {
        // Check `item { ... }`, `items(...) { ... }`, `itemsIndexed(...) { ... }`
        if let Some(mut lazy_lines) = try_lower_lazy_scope_stmt(
            stmt,
            &RepeaterFilterSpec::default(),
            &local_ctx,
            hooks,
            indent,
        ) {
            if let Stmt::Expr(e) = stmt {
                let sp = e.span();
                aether_compiler::span_table::inject_span_marks_in_lines(
                    &mut lazy_lines,
                    sp.line,
                    sp.col,
                    sp.offset,
                );
            }
            out.extend(lazy_lines);
            continue;
        }

        if try_apply_composable_local_mutation(stmt, &mut local_ctx, hooks) {
            continue;
        }

        match stmt {
            Stmt::Prop(prop) => {
                if !is_hook_prop(prop) {
                    if let Some(init) = &prop.init {
                        if !local_ctx.top_level_derived_vars.contains(&prop.name) {
                            if matches!(init, Expr::Lambda(_))
                                || crate::lower::modifiers::is_modifier_expr(init, &local_ctx)
                            {
                                local_ctx.local_vars.remove(&prop.name);
                                local_ctx.expr_aliases.insert(
                                    prop.name.clone(),
                                    local_ctx.resolve_expr(init).clone(),
                                );
                            } else {
                                let val_js = local_ctx.lower_expr(init);
                                if !prop.destructured_names.is_empty() {
                                    local_ctx.bind_destructured_prop(
                                        &prop.destructured_names,
                                        init,
                                        &val_js,
                                    );
                                } else {
                                    local_ctx.local_vars.remove(&prop.name);
                                    local_ctx.aliases.insert(prop.name.clone(), val_js);
                                    local_ctx.expr_aliases.insert(
                                        prop.name.clone(),
                                        local_ctx.resolve_expr(init).clone(),
                                    );
                                    if local_ctx.is_list_expr(init) {
                                        local_ctx.list_vars.insert(prop.name.clone());
                                    }
                                    if local_ctx.is_int_expr(init) {
                                        local_ctx.int_vars.insert(prop.name.clone());
                                    } else {
                                        local_ctx.int_vars.remove(&prop.name);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Stmt::LocalFun(f) => {
                if f.is_composable() {
                    local_ctx.composable_helpers.insert(f.name.clone(), f.clone());
                } else {
                    local_ctx.helper_funs.insert(f.name.clone(), f.clone());
                }
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                // Early-return composable guard: `if (cond) { ...; return }` followed by rest of
                // body
                if else_branch.is_empty()
                    && idx + 1 < stmts.len()
                    && matches!(then_branch.last(), Some(Stmt::Return { value: None, .. }))
                {
                    let early_slice = &then_branch[..then_branch.len() - 1];
                    let rest_slice = &stmts[idx + 1..];
                    out.extend(lower_if_stmt_to_jsx(
                        cond,
                        early_slice,
                        rest_slice,
                        &local_ctx,
                        hooks,
                        indent,
                    ));
                    break;
                }
                out.extend(lower_if_stmt_to_jsx(
                    cond,
                    then_branch,
                    else_branch,
                    &local_ctx,
                    hooks,
                    indent,
                ));
            }
            Stmt::When { subject, branches, .. } => {
                out.extend(lower_when_stmt_to_jsx(
                    subject.as_ref(),
                    branches,
                    &local_ctx,
                    hooks,
                    indent,
                ));
            }
            Stmt::For { vars, iterable, body, span } => {
                let mut for_lines =
                    lower_for_or_foreach_to_jsx(vars, iterable, body, &local_ctx, hooks, indent);
                aether_compiler::span_table::inject_span_marks_in_lines(
                    &mut for_lines,
                    span.line,
                    span.col,
                    span.offset,
                );
                out.extend(for_lines);
            }
            Stmt::Expr(e) => {
                out.extend(lower_expr_stmt_to_jsx(e, &local_ctx, hooks, indent));
            }
            Stmt::Assign { .. } | Stmt::While { .. } | Stmt::Return { .. } => {}
        }
    }

    out
}

/// Checks if `stmts` (when non-empty) consists exclusively of non-UI local variable
/// mutations (`Stmt::Assign`, `list.add(...)`, or nested `Stmt::If` of pure mutations).
fn is_pure_local_mutation_block(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> bool {
    stmts.iter().all(|s| match s {
        Stmt::Assign { target: Expr::Ident(v, _), .. } => {
            !hooks.state_keys.contains(hooks.resolve_state_ident(v))
        }
        Stmt::Assign {
            target: Expr::Index { target: coll, .. },
            op: crate::ast::AssignOp::Assign,
            ..
        } => matches!(
            coll.as_ref(),
            Expr::Ident(v, _)
                if !hooks.state_keys.contains(hooks.resolve_state_ident(v))
                    && !ctx.list_vars.contains(v)
        ),
        Stmt::Expr(Expr::Call { callee, args, .. }) => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if let Expr::Ident(coll_var, _) = target.as_ref() {
                    if hooks.state_keys.contains(hooks.resolve_state_ident(coll_var)) {
                        return false;
                    }
                    if ctx.list_vars.contains(coll_var) {
                        return matches!(
                            (name.as_str(), args.len()),
                            ("add" | "addLast" | "addFirst" | "addAll" | "removeAt", 1)
                                | (
                                    "removeFirst"
                                        | "removeFirstOrNull"
                                        | "removeLast"
                                        | "removeLastOrNull"
                                        | "clear",
                                    0
                                )
                        );
                    }
                    return matches!(
                        (name.as_str(), args.len()),
                        ("put" | "set", 2) | ("clear", 0)
                    );
                }
            }
            false
        }
        Stmt::Prop(p) => !is_hook_prop(p) && p.init.is_some(),
        Stmt::If { then_branch, else_branch, .. } => {
            !then_branch.is_empty()
                && is_pure_local_mutation_block(then_branch, ctx, hooks)
                && is_pure_local_mutation_block(else_branch, ctx, hooks)
        }
        _ => false,
    })
}

/// Applies local variable mutations (`x = ...`, `x += ...`, `list.add(...)`,
/// conditional `if/else` assignments, and non-UI `for` loop accumulations) to `ctx.aliases`.
/// Returns `true` if `stmt` was consumed as a local mutation.
pub fn try_apply_composable_local_mutation(
    stmt: &Stmt,
    ctx: &mut ExprLowerContext,
    hooks: &ExtractedHooks,
) -> bool {
    match stmt {
        Stmt::Assign { target: Expr::Ident(var_name, _), op, value, .. } => {
            if hooks.state_keys.contains(hooks.resolve_state_ident(var_name)) {
                return false;
            }
            let rhs_js = ctx.lower_expr(value);
            let prev = ctx.aliases.get(var_name).cloned().unwrap_or_else(|| var_name.clone());
            let next = match op {
                crate::ast::AssignOp::Assign => rhs_js,
                crate::ast::AssignOp::AddAssign => format!("({prev} + {rhs_js})"),
                crate::ast::AssignOp::SubAssign => format!("({prev} - {rhs_js})"),
                crate::ast::AssignOp::MulAssign => format!("({prev} * {rhs_js})"),
                crate::ast::AssignOp::DivAssign => {
                    if ctx.int_vars.contains(var_name) && ctx.is_int_expr(value) {
                        format!("Math.trunc({prev} / {rhs_js})")
                    } else {
                        format!("({prev} / {rhs_js})")
                    }
                }
                crate::ast::AssignOp::RemAssign => format!("({prev} % {rhs_js})"),
            };
            ctx.local_vars.remove(var_name);
            ctx.top_level_derived_vars.remove(var_name);
            ctx.expr_aliases.remove(var_name);
            ctx.aliases.insert(var_name.clone(), next);
            true
        }
        Stmt::Assign {
            target: Expr::Index { target: coll, index, .. },
            op: crate::ast::AssignOp::Assign,
            value,
            ..
        } => {
            let Expr::Ident(map_var, _) = coll.as_ref() else {
                return false;
            };
            if hooks.state_keys.contains(hooks.resolve_state_ident(map_var))
                || ctx.list_vars.contains(map_var)
            {
                return false;
            }
            let k_js = ctx.lower_expr(index);
            let v_js = ctx.lower_expr(value);
            let prev = ctx.aliases.get(map_var).cloned().unwrap_or_else(|| map_var.clone());
            let next = if prev == "{}" || prev == "({})" {
                format!("({{[{k_js}]: {v_js}}})")
            } else {
                format!("({{...{prev}, [{k_js}]: {v_js}}})")
            };
            ctx.local_vars.remove(map_var);
            ctx.top_level_derived_vars.remove(map_var);
            ctx.expr_aliases.remove(map_var);
            ctx.aliases.insert(map_var.clone(), next);
            true
        }
        Stmt::Expr(Expr::Call { callee, args, .. }) => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if let Expr::Ident(coll_var, _) = target.as_ref() {
                    if hooks.state_keys.contains(hooks.resolve_state_ident(coll_var)) {
                        return false;
                    }
                    if ctx.list_vars.contains(coll_var) {
                        let prev =
                            ctx.aliases.get(coll_var).cloned().unwrap_or_else(|| coll_var.clone());
                        let next_opt = match name.as_str() {
                            "add" | "addLast" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                Some(if prev == "[]" {
                                    format!("[{item_js}]")
                                } else {
                                    format!("[...{prev}, {item_js}]")
                                })
                            }
                            "addFirst" if args.len() == 1 => {
                                let item_js = ctx.lower_expr(&args[0].value);
                                Some(if prev == "[]" {
                                    format!("[{item_js}]")
                                } else {
                                    format!("[{item_js}, ...{prev}]")
                                })
                            }
                            "addAll" if args.len() == 1 => {
                                let items_js = ctx.lower_expr(&args[0].value);
                                Some(if prev == "[]" {
                                    format!("[...{items_js}]")
                                } else {
                                    format!("[...{prev}, ...{items_js}]")
                                })
                            }
                            "removeFirst" | "removeFirstOrNull" if args.is_empty() => {
                                Some(format!("{prev}.slice(1)"))
                            }
                            "removeLast" | "removeLastOrNull" if args.is_empty() => {
                                Some(format!("{prev}.slice(0, -1)"))
                            }
                            "removeAt" if args.len() == 1 => {
                                let idx_js = ctx.lower_expr(&args[0].value);
                                Some(format!("{prev}.filter((_, __i) => __i !== {idx_js})"))
                            }
                            "clear" if args.is_empty() => Some("[]".to_string()),
                            _ => None,
                        };
                        if let Some(next) = next_opt {
                            ctx.local_vars.remove(coll_var);
                            ctx.top_level_derived_vars.remove(coll_var);
                            ctx.expr_aliases.remove(coll_var);
                            ctx.aliases.insert(coll_var.clone(), next);
                            return true;
                        }
                    } else if matches!(name.as_str(), "put" | "set") && args.len() == 2 {
                        let k_js = ctx.lower_expr(&args[0].value);
                        let v_js = ctx.lower_expr(&args[1].value);
                        let prev =
                            ctx.aliases.get(coll_var).cloned().unwrap_or_else(|| coll_var.clone());
                        let next = if prev == "{}" || prev == "({})" {
                            format!("({{[{k_js}]: {v_js}}})")
                        } else {
                            format!("({{...{prev}, [{k_js}]: {v_js}}})")
                        };
                        ctx.local_vars.remove(coll_var);
                        ctx.top_level_derived_vars.remove(coll_var);
                        ctx.expr_aliases.remove(coll_var);
                        ctx.aliases.insert(coll_var.clone(), next);
                        return true;
                    } else if name == "clear" && args.is_empty() {
                        ctx.local_vars.remove(coll_var);
                        ctx.top_level_derived_vars.remove(coll_var);
                        ctx.expr_aliases.remove(coll_var);
                        ctx.aliases.insert(coll_var.clone(), "({})".to_string());
                        return true;
                    }
                }
            }
            false
        }
        Stmt::If { cond, then_branch, else_branch, .. } => {
            if then_branch.is_empty()
                || !is_pure_local_mutation_block(then_branch, ctx, hooks)
                || !is_pure_local_mutation_block(else_branch, ctx, hooks)
            {
                return false;
            }
            if let Some(static_val) = crate::expr::const_fold::eval_static_bool(cond, ctx) {
                let branch = if static_val { then_branch } else { else_branch };
                for s in branch {
                    try_apply_composable_local_mutation(s, ctx, hooks);
                }
                return true;
            }
            let cond_js = ctx.lower_expr(cond);
            let mut then_ctx = ctx.clone();
            for s in then_branch {
                try_apply_composable_local_mutation(s, &mut then_ctx, hooks);
            }
            let mut else_ctx = ctx.clone();
            for s in else_branch {
                try_apply_composable_local_mutation(s, &mut else_ctx, hooks);
            }
            let mut changed_keys = std::collections::BTreeSet::new();
            for k in then_ctx.aliases.keys().chain(else_ctx.aliases.keys()) {
                if then_ctx.aliases.get(k) != else_ctx.aliases.get(k) {
                    changed_keys.insert(k.clone());
                }
            }
            for k in changed_keys {
                let t_val = then_ctx.aliases.get(&k).cloned().unwrap_or_else(|| k.clone());
                let e_val = else_ctx.aliases.get(&k).cloned().unwrap_or_else(|| k.clone());
                ctx.local_vars.remove(&k);
                ctx.top_level_derived_vars.remove(&k);
                ctx.expr_aliases.remove(&k);
                ctx.aliases.insert(k, format!("({cond_js} ? {t_val} : {e_val})"));
            }
            true
        }
        Stmt::For { vars, iterable, body, .. } => {
            if body.is_empty() || !is_pure_local_mutation_block(body, ctx, hooks) {
                return false;
            }
            // 1. Static integer range unrolling (`for (i in 0 until 5) { ... }`)
            if vars.len() == 1 {
                if let Some(nums) =
                    crate::expr::const_fold::eval_static_int_range_with_ctx(iterable, ctx)
                {
                    if nums.len() <= 32 {
                        let iv = &vars[0];
                        for n in nums {
                            ctx.local_vars.remove(iv);
                            ctx.aliases.insert(iv.clone(), n.to_string());
                            ctx.int_vars.insert(iv.clone());
                            for s in body {
                                try_apply_composable_local_mutation(s, ctx, hooks);
                            }
                        }
                        return true;
                    }
                }
            }
            // 2. Collection accumulation (`list.add(...)`, `if (cond) list.add(...)`, `if (cond)
            //    acc = val`, `acc += ...`), optionally preceded by local `val` props.
            if vars.len() == 1 && body[..body.len() - 1].iter().all(|s| matches!(s, Stmt::Prop(_)))
            {
                let item_var = &vars[0];
                let coll_js = if let Some(nums) =
                    crate::expr::const_fold::eval_static_int_range_with_ctx(iterable, ctx)
                {
                    let elems: Vec<String> = nums.into_iter().map(|n| n.to_string()).collect();
                    format!("[{}]", elems.join(", "))
                } else {
                    ctx.lower_expr(iterable)
                };
                let mut inner_ctx = ctx.clone();
                inner_ctx.top_level_derived_vars.remove(item_var);
                inner_ctx.expr_aliases.remove(item_var);
                inner_ctx.aliases.remove(item_var);
                inner_ctx.local_vars.insert(item_var.clone());
                for s in &body[..body.len() - 1] {
                    if let Stmt::Prop(p) = s {
                        if let Some(init) = &p.init {
                            let val_js = inner_ctx.lower_expr(init);
                            inner_ctx.local_vars.remove(&p.name);
                            inner_ctx.aliases.insert(p.name.clone(), format!("({val_js})"));
                            inner_ctx
                                .expr_aliases
                                .insert(p.name.clone(), inner_ctx.resolve_expr(init).clone());
                            if inner_ctx.is_int_expr(init) {
                                inner_ctx.int_vars.insert(p.name.clone());
                            }
                        }
                    }
                }
                match body.last().unwrap() {
                    Stmt::Expr(Expr::Call { callee, args, .. }) => {
                        if let Expr::Member { target, name, .. } = callee.as_ref() {
                            if matches!(name.as_str(), "add" | "addLast") && args.len() == 1 {
                                if let Expr::Ident(list_var, _) = target.as_ref() {
                                    if ctx.list_vars.contains(list_var) {
                                        let item_js = inner_ctx.lower_expr(&args[0].value);
                                        let mapped =
                                            format!("{coll_js}.map(({item_var}) => ({item_js}))");
                                        let prev = ctx
                                            .aliases
                                            .get(list_var)
                                            .cloned()
                                            .unwrap_or_else(|| list_var.clone());
                                        let next = if prev == "[]" {
                                            mapped
                                        } else {
                                            format!("[...{prev}, ...{mapped}]")
                                        };
                                        ctx.local_vars.remove(list_var);
                                        ctx.top_level_derived_vars.remove(list_var);
                                        ctx.expr_aliases.remove(list_var);
                                        ctx.aliases.insert(list_var.clone(), next);
                                        return true;
                                    }
                                }
                            }
                        }
                    }
                    Stmt::If { cond, then_branch, else_branch, .. }
                        if else_branch.is_empty() && then_branch.len() == 1 =>
                    {
                        match &then_branch[0] {
                            Stmt::Expr(Expr::Call { callee, args, .. }) => {
                                if let Expr::Member { target, name, .. } = callee.as_ref() {
                                    if matches!(name.as_str(), "add" | "addLast") && args.len() == 1
                                    {
                                        if let Expr::Ident(list_var, _) = target.as_ref() {
                                            if ctx.list_vars.contains(list_var) {
                                                let cond_js = inner_ctx.lower_expr(cond);
                                                let item_js = inner_ctx.lower_expr(&args[0].value);
                                                let mapped = format!(
                                                    "{coll_js}.filter(({item_var}) => ({cond_js})).map(({item_var}) => ({item_js}))"
                                                );
                                                let prev = ctx
                                                    .aliases
                                                    .get(list_var)
                                                    .cloned()
                                                    .unwrap_or_else(|| list_var.clone());
                                                let next = if prev == "[]" {
                                                    mapped
                                                } else {
                                                    format!("[...{prev}, ...{mapped}]")
                                                };
                                                ctx.local_vars.remove(list_var);
                                                ctx.top_level_derived_vars.remove(list_var);
                                                ctx.expr_aliases.remove(list_var);
                                                ctx.aliases.insert(list_var.clone(), next);
                                                return true;
                                            }
                                        }
                                    }
                                }
                            }
                            Stmt::Assign {
                                target: Expr::Ident(acc_var, _),
                                op: crate::ast::AssignOp::Assign,
                                value,
                                ..
                            } => {
                                let prev = ctx
                                    .aliases
                                    .get(acc_var)
                                    .cloned()
                                    .unwrap_or_else(|| acc_var.clone());
                                inner_ctx.local_vars.remove(acc_var);
                                inner_ctx.top_level_derived_vars.remove(acc_var);
                                inner_ctx.expr_aliases.remove(acc_var);
                                inner_ctx.aliases.insert(acc_var.clone(), "__acc".to_string());
                                let cond_js = inner_ctx.lower_expr(cond);
                                let val_js = inner_ctx.lower_expr(value);
                                let next = format!(
                                    "{coll_js}.reduce((__acc, {item_var}) => (({cond_js}) ? ({val_js}) : __acc), {prev})"
                                );
                                ctx.local_vars.remove(acc_var);
                                ctx.top_level_derived_vars.remove(acc_var);
                                ctx.expr_aliases.remove(acc_var);
                                ctx.aliases.insert(acc_var.clone(), next);
                                return true;
                            }
                            _ => {}
                        }
                    }
                    Stmt::Assign {
                        target: Expr::Ident(acc_var, _),
                        op: crate::ast::AssignOp::AddAssign,
                        value,
                        ..
                    } => {
                        let val_js = inner_ctx.lower_expr(value);
                        let prev =
                            ctx.aliases.get(acc_var).cloned().unwrap_or_else(|| acc_var.clone());
                        let next = format!(
                            "{coll_js}.reduce((__acc, {item_var}) => (__acc + ({val_js})), {prev})"
                        );
                        ctx.local_vars.remove(acc_var);
                        ctx.top_level_derived_vars.remove(acc_var);
                        ctx.expr_aliases.remove(acc_var);
                        ctx.aliases.insert(acc_var.clone(), next);
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        _ => false,
    }
}

pub(crate) fn lower_if_stmt_to_jsx(
    cond: &Expr,
    then_branch: &[Stmt],
    else_branch: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    if else_branch.is_empty() && then_branch.len() == 1 {
        if let Stmt::Expr(Expr::Call { callee, args, trailing_lambda, span, .. }) = &then_branch[0]
        {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                let is_overlay = matches!(
                    fn_name.as_str(),
                    "AlertDialog" | "Dialog" | "Modal" | "ModalBottomSheet" | "BottomSheet"
                );
                let has_explicit_open = args.iter().enumerate().any(|(idx, a)| {
                    matches!(a.name.as_deref(), Some("open" | "visibleKey"))
                        || (a.name.is_none()
                            && idx == 0
                            && fn_name != "AlertDialog"
                            && matches!(a.value, Expr::StringLit(_, _) | Expr::Ident(_, _)))
                });
                if is_overlay && !has_explicit_open {
                    let mut augmented_args = args.clone();
                    augmented_args.push(CallArg {
                        name: Some("open".to_string()),
                        value: cond.clone(),
                        span: *span,
                    });
                    return lower_composable_call(
                        fn_name,
                        &augmented_args,
                        trailing_lambda.as_deref(),
                        ctx,
                        hooks,
                        indent,
                    );
                }
            }
        }
    }

    if let Some(static_val) = crate::expr::const_fold::eval_static_bool(cond, ctx) {
        if static_val {
            return lower_stmt_list_to_jsx(then_branch, ctx, hooks, indent);
        } else {
            return lower_stmt_list_to_jsx(else_branch, ctx, hooks, indent);
        }
    }

    let pad = " ".repeat(indent);
    let cond_js = ctx.lower_expr(cond);
    let then_lines = wrap_branch_jsx(then_branch, ctx, hooks, indent + 2);
    if then_lines.is_empty() && else_branch.is_empty() {
        return Vec::new();
    }

    if else_branch.is_empty() {
        let mut out = Vec::new();
        out.push(format!("{pad}{{{cond_js} && ("));
        out.extend(then_lines);
        out.push(format!("{pad})}}"));
        return out;
    }

    let else_lines = wrap_branch_jsx(else_branch, ctx, hooks, indent + 2);
    let mut out = Vec::new();
    out.push(format!("{pad}{{{cond_js} ? ("));
    out.extend(then_lines);
    out.push(format!("{pad}) : ("));
    out.extend(else_lines);
    out.push(format!("{pad})}}"));
    out
}

fn lower_when_stmt_to_jsx(
    subject: Option<&Expr>,
    branches: &[WhenBranch],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let subj_js = subject.map(|s| ctx.lower_expr(s));
    let mut parts = Vec::new();
    let mut has_else = false;

    for branch in branches {
        let body_lines = wrap_branch_jsx(&branch.body, ctx, hooks, indent + 2);
        let body_str = body_lines.join("\n");
        if branch.is_else || branch.conditions.is_empty() {
            parts.push(format!("(\n{body_str}\n{pad})"));
            has_else = true;
            break;
        }
        let conds: Vec<String> = branch
            .conditions
            .iter()
            .map(|c| match c {
                WhenCond::Expr(e) => {
                    let rhs = ctx.lower_expr(e);
                    if let Some(s) = &subj_js {
                        format!("{s} === {rhs}")
                    } else {
                        rhs
                    }
                }
                WhenCond::In { negated, expr } => {
                    let s = subj_js.as_deref().unwrap_or("undefined");
                    ctx.lower_in_condition(s, expr, *negated)
                }
                WhenCond::Is { .. } => "true".to_string(),
            })
            .collect();
        let cond_str =
            if conds.len() == 1 { conds[0].clone() } else { format!("({})", conds.join(" || ")) };
        parts.push(format!("{cond_str} ? (\n{body_str}\n{pad}) : "));
    }
    if !has_else {
        parts.push("null".to_string());
    }
    vec![format!("{pad}{{{}}}", parts.join(""))]
}

pub fn wrap_branch_jsx(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let lines = lower_stmt_list_to_jsx(stmts, ctx, hooks, indent);
    // Count top-level sibling elements at `indent`, or check if the single
    // child starts with `{` (a nested conditional/repeater JSXExpressionContainer
    // is only valid inside a JSXElement/JSXFragment `<>...</>`, never bare inside `(...)`).
    let pad = " ".repeat(indent);
    let top_starts = lines
        .iter()
        .filter(|l| {
            l.starts_with(&pad) && {
                let rest = &l[pad.len()..];
                (rest.starts_with('<') && !rest.starts_with("</")) || rest.starts_with('{')
            }
        })
        .count();
    let starts_with_brace = lines.first().is_some_and(|l| l.trim_start().starts_with('{'));
    if top_starts > 1 || starts_with_brace {
        let inner = lower_stmt_list_to_jsx(stmts, ctx, hooks, indent + 2);
        let mut wrapped = Vec::with_capacity(inner.len() + 2);
        wrapped.push(format!("{pad}<>"));
        wrapped.extend(inner);
        wrapped.push(format!("{pad}</>"));
        wrapped
    } else {
        lines
    }
}

fn lower_expr_stmt_to_jsx(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut lines = lower_expr_stmt_to_jsx_inner(expr, ctx, hooks, indent);
    let sp = expr.span();
    aether_compiler::span_table::inject_span_marks_in_lines(&mut lines, sp.line, sp.col, sp.offset);
    lines
}

fn lower_expr_stmt_to_jsx_inner(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let Expr::Call { callee, args, trailing_lambda, .. } = expr else {
        return Vec::new();
    };

    // 1. Check receiver calls (`coll.forEach { ... }`, `coll.forEachIndexed { ... }`, `coll.map {
    //    ... }`)
    if let Expr::Member { target, name, .. } = callee.as_ref() {
        if matches!(name.as_str(), "forEach" | "forEachIndexed" | "map" | "mapIndexed") {
            if let Some(tl) = trailing_lambda {
                let indexed = matches!(name.as_str(), "forEachIndexed" | "mapIndexed");
                if !indexed {
                    if let Some(crate::ast::LambdaParam::Destructured(names)) = tl.params.first() {
                        return lower_for_or_foreach_to_jsx(
                            names.as_slice(),
                            target,
                            &tl.body,
                            ctx,
                            hooks,
                            indent,
                        );
                    }
                } else if let (
                    Some(crate::ast::LambdaParam::Single(iv)),
                    Some(crate::ast::LambdaParam::Destructured(names)),
                ) = (tl.params.first(), tl.params.get(1))
                {
                    let mut sub_ctx = ctx.clone();
                    for (i, n) in names.iter().enumerate() {
                        sub_ctx.local_vars.remove(n);
                        sub_ctx.aliases.insert(n.clone(), format!("__item[{i}]"));
                    }
                    let with_idx = Expr::Call {
                        callee: Box::new(Expr::Member {
                            target: target.clone(),
                            null_safe: false,
                            name: "withIndex".to_string(),
                            span: target.span(),
                        }),
                        type_args: Vec::new(),
                        args: Vec::new(),
                        trailing_lambda: None,
                        span: target.span(),
                    };
                    return lower_for_or_foreach_to_jsx(
                        &[iv.clone(), "__item".to_string()],
                        &with_idx,
                        &tl.body,
                        &sub_ctx,
                        hooks,
                        indent,
                    );
                }
                let (item_var, idx_var) = extract_lambda_item_and_index(tl, indexed);
                if let Some(iv) = idx_var {
                    let with_idx = Expr::Call {
                        callee: Box::new(Expr::Member {
                            target: target.clone(),
                            null_safe: false,
                            name: "withIndex".to_string(),
                            span: target.span(),
                        }),
                        type_args: Vec::new(),
                        args: Vec::new(),
                        trailing_lambda: None,
                        span: target.span(),
                    };
                    return lower_for_or_foreach_to_jsx(
                        &[iv, item_var],
                        &with_idx,
                        &tl.body,
                        ctx,
                        hooks,
                        indent,
                    );
                }
                return lower_for_or_foreach_to_jsx(
                    &[item_var],
                    target,
                    &tl.body,
                    ctx,
                    hooks,
                    indent,
                );
            }
        }
    }

    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return Vec::new();
    };

    if matches!(
        fn_name.as_str(),
        "rememberEntitySet"
            | "useEntitySet"
            | "rememberState"
            | "LaunchedEffect"
            | "DisposableEffect"
            | "rememberTool"
            | "useTool"
            | "rememberMcpApp"
            | "useMcpApp"
    ) {
        return Vec::new();
    }

    // 2. Check `If(cond) { ... }` composable helper
    if fn_name == "If" {
        if let (Some(first), Some(tl)) = (args.first(), trailing_lambda.as_deref()) {
            return lower_if_stmt_to_jsx(&first.value, &tl.body, &[], ctx, hooks, indent);
        }
    }

    // 3. Check `repeat(n) { ... }`
    if fn_name == "repeat" {
        if let (Some(first), Some(tl)) = (args.first(), trailing_lambda.as_deref()) {
            let (item_var, _) = extract_lambda_item_and_index(tl, false);
            let range_expr = Expr::Binary {
                op: crate::ast::BinOp::RangeUntil,
                left: Box::new(Expr::IntLit(0, first.span)),
                right: Box::new(first.value.clone()),
                span: first.span,
            };
            return lower_for_or_foreach_to_jsx(
                &[item_var],
                &range_expr,
                &tl.body,
                ctx,
                hooks,
                indent,
            );
        }
    }

    // 4. Check `CompositionLocalProvider(...) { ... }`
    if fn_name == "CompositionLocalProvider" {
        if let Some(tl) = trailing_lambda {
            let dir_val = args.iter().find_map(|a| extract_provided_layout_dir(&a.value, ctx));
            let mut child_ctx = ctx.clone();
            let is_right_drawer_trick = matches!(dir_val.as_deref(), Some("rtl" | "end"))
                && body_is_drawer_with_ltr_reset(&tl.body, ctx);
            let is_ltr_reset_inside_drawer =
                matches!(dir_val.as_deref(), Some("ltr" | "inherit")) && ctx.drawer_rtl_active;
            if let Some(ref dir) = dir_val {
                if dir == "inherit" {
                    child_ctx.layout_direction = None;
                } else {
                    child_ctx.layout_direction = Some(dir.clone());
                }
            }
            if is_right_drawer_trick {
                child_ctx.drawer_rtl_active = true;
            } else if is_ltr_reset_inside_drawer || dir_val.as_deref() == Some("inherit") {
                child_ctx.drawer_rtl_active = false;
            }
            let mut inner = lower_stmt_list_to_jsx(&tl.body, &child_ctx, hooks, indent);
            if let Some(dir) = dir_val {
                if !is_right_drawer_trick
                    && !is_ltr_reset_inside_drawer
                    && !matches!(dir.as_str(), "end" | "inherit")
                {
                    inject_dir_attr_on_first_element(&mut inner, &dir);
                }
            }
            return inner;
        }
    }

    // 5. Check slot parameter invocation (`content()`)
    if args.is_empty() && trailing_lambda.is_none() {
        if let Some((slot_lambda, caller_ctx)) = ctx.slot_lambdas.get(fn_name) {
            return lower_stmt_list_to_jsx(&slot_lambda.body, caller_ctx, hooks, indent);
        }
        if ctx.local_vars.contains(&format!("__slot_{fn_name}")) {
            let pad = " ".repeat(indent);
            return vec![format!("{pad}{{{fn_name}}}")];
        }
    }

    // 6. Delegate to `lower_composable_call` (built-ins + custom composables)
    lower_composable_call(fn_name, args, trailing_lambda.as_deref(), ctx, hooks, indent)
}

fn extract_provided_layout_dir(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            let is_layout_dir_local = match target.as_ref() {
                Expr::Ident(n, _) => n == "LocalLayoutDirection",
                Expr::Member { name: n, .. } => n == "LocalLayoutDirection",
                _ => true,
            };
            if matches!(name.as_str(), "provides" | "providesDefault") && is_layout_dir_local {
                if let Some(first) = args.first() {
                    let val_expr = ctx.resolve_expr(&first.value);
                    if let Expr::Member { target: vt, name: vname, .. } = val_expr {
                        if vname == "current"
                            && matches!(
                                vt.as_ref(),
                                Expr::Ident(n, _) | Expr::Member { name: n, .. }
                                    if n == "LocalLayoutDirection"
                            )
                        {
                            return Some("inherit".to_string());
                        }
                        return match vname.to_ascii_lowercase().as_str() {
                            "rtl" => Some("rtl".to_string()),
                            "ltr" => Some("ltr".to_string()),
                            "auto" => Some("auto".to_string()),
                            _ => None,
                        };
                    }
                    if is_opposite_layout_dir_expr(val_expr) {
                        return Some("end".to_string());
                    }
                }
            }
        }
    }
    None
}

fn is_opposite_layout_dir_expr(expr: &Expr) -> bool {
    let Expr::IfExpr { cond, then_branch, else_branch, .. } = expr else {
        return false;
    };
    fn branch_dir(stmts: &[Stmt]) -> Option<&str> {
        match stmts.last()? {
            Stmt::Expr(Expr::Member { name, .. }) => Some(name.as_str()),
            _ => None,
        }
    }
    let (Some(t_dir), Some(e_dir)) = (branch_dir(then_branch), branch_dir(else_branch)) else {
        return false;
    };
    match cond.as_ref() {
        Expr::Binary { op: crate::ast::BinOp::Eq, right, .. } => {
            if matches!(right.as_ref(), Expr::Member { name, .. } if name == "Ltr") {
                return t_dir == "Rtl" && e_dir == "Ltr";
            }
            if matches!(right.as_ref(), Expr::Member { name, .. } if name == "Rtl") {
                return t_dir == "Ltr" && e_dir == "Rtl";
            }
            false
        }
        Expr::Binary { op: crate::ast::BinOp::NotEq, right, .. } => {
            if matches!(right.as_ref(), Expr::Member { name, .. } if name == "Rtl") {
                return t_dir == "Rtl" && e_dir == "Ltr";
            }
            if matches!(right.as_ref(), Expr::Member { name, .. } if name == "Ltr") {
                return t_dir == "Ltr" && e_dir == "Rtl";
            }
            false
        }
        _ => false,
    }
}

fn body_is_drawer_with_ltr_reset(stmts: &[Stmt], ctx: &ExprLowerContext) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) => {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "ModalNavigationDrawer") {
                let dc_has_ltr = args.iter().any(|a| {
                    matches!(a.name.as_deref(), Some("drawerContent" | "content"))
                        && matches!(&a.value, Expr::Lambda(l) if stmts_contain_ltr_provider(&l.body, ctx))
                });
                let body_has_ltr = trailing_lambda
                    .as_ref()
                    .is_some_and(|l| stmts_contain_ltr_provider(&l.body, ctx));
                return dc_has_ltr || body_has_ltr;
            }
            false
        }
        _ => false,
    })
}

fn stmts_contain_ltr_provider(stmts: &[Stmt], ctx: &ExprLowerContext) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(Expr::Call { callee, args, .. }) => {
            matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CompositionLocalProvider")
                && args.iter().any(|a| {
                    matches!(
                        extract_provided_layout_dir(&a.value, ctx).as_deref(),
                        Some("ltr" | "inherit")
                    )
                })
        }
        _ => false,
    })
}

fn inject_dir_attr_on_first_element(lines: &mut [String], dir: &str) {
    for line in lines.iter_mut() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('<') && !trimmed.starts_with("</") && !trimmed.starts_with("<>") {
            let indent_len = line.len() - trimmed.len();
            let after_lt = &trimmed[1..];
            let tag_len = after_lt
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(after_lt.len());
            let insert_pos = indent_len + 1 + tag_len;
            line.insert_str(insert_pos, &format!(" dir=\"{dir}\""));
            return;
        }
    }
}

fn inject_component_name_on_first_element(lines: &mut [String], comp_name: &str) {
    for line in lines.iter_mut() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('<') && !trimmed.starts_with("</") && !trimmed.starts_with("<>") {
            if trimmed.contains("component_name=") {
                return;
            }
            let indent_len = line.len() - trimmed.len();
            let after_lt = &trimmed[1..];
            let tag_len = after_lt
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(after_lt.len());
            let insert_pos = indent_len + 1 + tag_len;
            line.insert_str(insert_pos, &format!(" component_name=\"{comp_name}\""));
            return;
        }
    }
}

/// Lowers a custom `@Composable` call (`TutorialHeader(...)`, `GreetingCard(...)`, `MyCard(...)`)
/// into JSX, inlining same-file `@Composable` helpers directly at the call site.
pub fn lower_custom_composable_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    if let Some(helper_fn) = ctx.composable_helpers.get(fn_name) {
        if !ctx.inline_stack.contains(&fn_name.to_string()) {
            return inline_composable_helper(helper_fn, args, trailing_lambda, ctx, hooks, indent);
        }
    }
    if let Some(overloads) = ctx.composable_overloads.get(fn_name) {
        let mut best: Option<&FunDecl> = None;
        for f in overloads {
            let guard = format!("{}#{}", f.name, f.params.len());
            if ctx.inline_stack.contains(&guard) {
                continue;
            }
            let named_ok = args
                .iter()
                .filter_map(|a| a.name.as_deref())
                .all(|n| f.params.iter().any(|p| p.name == n));
            if named_ok && f.params.len() >= args.len() {
                best = Some(f);
                if f.params.len() == args.len() {
                    break;
                }
            }
        }
        if let Some(helper_fn) = best {
            let mut ov_ctx = ctx.clone();
            ov_ctx.inline_stack.push(format!("{}#{}", helper_fn.name, helper_fn.params.len()));
            return inline_composable_helper(
                helper_fn,
                args,
                trailing_lambda,
                &ov_ctx,
                hooks,
                indent,
            );
        }
        return Vec::new();
    }

    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let comp_params = ctx.component_param_names.get(fn_name);
    let mut pos_idx = 0usize;
    for arg in args {
        let resolved_name = if let Some(n) = arg.name.as_deref() {
            Some(n.to_string())
        } else {
            let p = comp_params.and_then(|names| names.get(pos_idx).cloned());
            pos_idx += 1;
            p
        };
        let Some(name_str) = resolved_name else {
            continue;
        };
        let name = name_str.as_str();
        if name == "modifier" {
            continue;
        }
        if name.starts_with("on") && name.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let handler = lower_action_handler(&arg.value, name, ctx, hooks);
            modi.attrs.push((name.to_string(), format!("{{{handler}}}")));
            continue;
        }
        if let Expr::Lambda(slot_lambda) = &arg.value {
            let slot_lines = lower_stmt_list_to_jsx(&slot_lambda.body, ctx, hooks, 0);
            let slot_joined = slot_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join(" ");
            modi.attrs.push((name.to_string(), format!("{{{slot_joined}}}")));
            continue;
        }
        modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
    }

    if let Some(tl) = trailing_lambda {
        let mut out = Vec::new();
        let open = format_opening_tag(fn_name, &modi, false);
        out.push(format!("{pad}{open}"));
        out.extend(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 2));
        out.push(format!("{pad}</{fn_name}>"));
        return out;
    }

    let open = format_opening_tag(fn_name, &modi, true);
    vec![format!("{pad}{open}")]
}

fn inline_composable_helper(
    helper_fn: &FunDecl,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut inline_ctx = ctx.clone();
    inline_ctx.inline_stack.push(helper_fn.name.clone());

    // 1. Bind parameter default values
    for param in &helper_fn.params {
        inline_ctx.local_vars.remove(&param.name);
        if param.is_composable_slot() {
            inline_ctx.slot_lambdas.remove(&param.name);
            if let Some(Expr::Lambda(def_l)) = &param.default_value {
                inline_ctx
                    .slot_lambdas
                    .insert(param.name.clone(), (def_l.clone(), Box::new(ctx.clone())));
            }
        } else if let Some(def_expr) = &param.default_value {
            let js_val = ctx.lower_expr(def_expr);
            inline_ctx.aliases.insert(param.name.clone(), js_val);
            inline_ctx.expr_aliases.insert(param.name.clone(), ctx.resolve_expr(def_expr).clone());
            if ctx.is_list_expr(def_expr) {
                inline_ctx.list_vars.insert(param.name.clone());
            } else {
                inline_ctx.list_vars.remove(&param.name);
            }
            if ctx.is_int_expr(def_expr)
                || matches!(param.type_ann.as_deref(), Some("Int" | "Long"))
            {
                inline_ctx.int_vars.insert(param.name.clone());
            } else {
                inline_ctx.int_vars.remove(&param.name);
            }
        }
    }

    // 2. Bind call arguments (positional and named)
    let mut pos_idx = 0usize;
    for arg in args {
        let target_param = if let Some(name) = &arg.name {
            helper_fn.params.iter().find(|p| p.name == *name)
        } else {
            let p = helper_fn.params.get(pos_idx);
            pos_idx += 1;
            p
        };
        if let Some(param) = target_param {
            inline_ctx.local_vars.remove(&param.name);
            if param.is_composable_slot() {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    inline_ctx
                        .slot_lambdas
                        .insert(param.name.clone(), (l.clone(), Box::new(ctx.clone())));
                    continue;
                }
            }
            let js_val = ctx.lower_expr(&arg.value);
            inline_ctx.aliases.insert(param.name.clone(), js_val);
            inline_ctx
                .expr_aliases
                .insert(param.name.clone(), ctx.resolve_expr(&arg.value).clone());
            if ctx.is_list_expr(&arg.value) {
                inline_ctx.list_vars.insert(param.name.clone());
            } else {
                inline_ctx.list_vars.remove(&param.name);
            }
            if ctx.is_int_expr(&arg.value)
                || matches!(param.type_ann.as_deref(), Some("Int" | "Long"))
            {
                inline_ctx.int_vars.insert(param.name.clone());
            } else {
                inline_ctx.int_vars.remove(&param.name);
            }
        }
    }

    // 3. Bind trailing lambda to the last slot parameter (or last parameter)
    if let Some(tl) = trailing_lambda {
        let slot_param = helper_fn
            .params
            .iter()
            .rev()
            .find(|p| p.is_composable_slot())
            .or_else(|| helper_fn.params.last());
        if let Some(param) = slot_param {
            inline_ctx.slot_lambdas.insert(param.name.clone(), (tl.clone(), Box::new(ctx.clone())));
        }
    }

    let mut lines = lower_stmt_list_to_jsx(&helper_fn.body, &inline_ctx, hooks, indent);
    if !helper_fn.params.is_empty() {
        inject_component_name_on_first_element(&mut lines, &helper_fn.name);
    }
    lines
}

/// Lowers a non-entry `@Composable fun` declaration into a TSX component function.
pub fn lower_helper_composable_decl(
    func: &FunDecl,
    base_ctx: &ExprLowerContext,
    export: bool,
) -> String {
    let mut ctx = base_ctx.clone();
    let mut hooks = ExtractedHooks::default();

    let mut param_bindings = Vec::new();
    let last_idx = func.params.len().saturating_sub(1);
    for (idx, param) in func.params.iter().enumerate() {
        if param.name == "modifier" {
            continue;
        }
        let is_slot = param.is_composable_slot();
        let jsx_prop_name =
            if is_slot && idx == last_idx { "children".to_string() } else { param.name.clone() };
        if is_slot {
            ctx.local_vars.insert(format!("__slot_{}", param.name));
            if jsx_prop_name != param.name {
                param_bindings.push(format!("children: {}", param.name));
            } else {
                param_bindings.push(param.name.clone());
            }
        } else {
            ctx.local_vars.insert(param.name.clone());
            if let Some(def_expr) = &param.default_value {
                if !matches!(def_expr, Expr::NullLit(_)) {
                    let def_js = ctx.lower_expr(def_expr);
                    param_bindings.push(format!("{} = {def_js}", param.name));
                } else {
                    param_bindings.push(param.name.clone());
                }
            } else {
                param_bindings.push(param.name.clone());
            }
        }
    }

    extract_hooks_from_stmts(&func.body, &mut ctx, &mut hooks, true);

    let mut jsx_lines = lower_stmt_list_to_jsx(&func.body, &ctx, &hooks, 4);
    if !func.params.is_empty() {
        inject_component_name_on_first_element(&mut jsx_lines, &func.name);
    }
    let sig = if param_bindings.is_empty() {
        "()".to_string()
    } else {
        format!("({{{}}}: any)", param_bindings.join(", "))
    };
    let export_kw = if export { "export " } else { "" };

    let mut lines = Vec::new();
    lines.push(format!("{export_kw}function {}{sig} {{", func.name));
    let uses_i18n = hooks.needs_translation
        || hooks.derived_lines.iter().chain(jsx_lines.iter()).any(|l| l.contains("i18n."));
    if uses_i18n {
        lines.push("  const {t, i18n} = useTranslation();".to_string());
    }
    let helper_fn_lines = crate::lower::emit_referenced_js_helpers(&ctx, &hooks, &jsx_lines);
    let readers = [hooks.derived_lines.as_slice(), &helper_fn_lines].concat();
    lines.extend(crate::lower::scroll_link::used_hook_lines(
        &hooks.hook_lines,
        &readers,
        &jsx_lines,
    ));
    lines.extend(hooks.derived_lines.clone());
    lines.extend(helper_fn_lines);
    lines.push("  return (".to_string());
    if jsx_lines.is_empty() {
        lines.push("    <div />".to_string());
    } else {
        lines.extend(jsx_lines);
    }
    lines.push("  );".to_string());
    lines.push("}".to_string());
    lines.join("\n")
}
