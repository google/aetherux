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

//! Lowers `@ViewBuilder` statement lists (`Stmt::If`, `Stmt::Switch`, `Stmt::Prop`,
//! `Stmt::Expr`), custom `struct SubView: View` calls, and same-struct / same-file
//! `@ViewBuilder` computed properties & helper functions into canonical TSX.

use crate::ast::{BinOp, CallArg, ClosureExpr, ConditionItem, Expr, FuncDecl, Stmt, SwitchCase};
use crate::expr::{quote_js_string, ExprLowerContext, ViewHelperDecl};
use crate::lower::actions::lower_action_handler;
use crate::lower::modifiers::{
    escape_jsx_double_quoted, format_jsx_attr_val, lower_swiftui_modifiers,
    split_view_and_modifiers, wrap_with_outer_layers, LoweredModifier, LoweredViewModifiers,
};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::views::{extract_binding_read_and_write, lower_swiftui_view_call};

/// Formats an opening JSX tag (`<VStack className="..." style={{...}}>` or `<Box ... />`).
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

/// Checks if `stmts` is a single unstyled `Text(...)` call without modifiers.
pub fn extract_single_unstyled_text_child(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
) -> Option<String> {
    if stmts.len() != 1 {
        return None;
    }
    let Stmt::Expr(Expr::Call {
        callee,
        args,
        trailing_closure: None,
        additional_trailing_closures,
        ..
    }) = &stmts[0]
    else {
        return None;
    };
    if !additional_trailing_closures.is_empty() || args.len() != 1 {
        return None;
    }
    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return None;
    };
    if fn_name != "Text" || args[0].label.is_some() {
        return None;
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
                format!("{{{}}}", quote_js_string(s))
            } else {
                escape_jsx_double_quoted(s)
            }
        }
        // `Text("\(count)")`: text content stringifies its child, so a lone interpolation is the
        // value itself (`{count}`).
        Expr::StringTemplate(parts, _) if single_interpolation(parts).is_some() => {
            format!("{{{}}}", ctx.lower_expr(single_interpolation(parts).unwrap_or(expr)))
        }
        other => format!("{{{}}}", ctx.lower_expr(other)),
    }
}

/// The interpolated expression of a string template that is exactly `"\(x)"`.
fn single_interpolation(parts: &[crate::ast::StringPart]) -> Option<&Expr> {
    let mut found = None;
    for p in parts {
        match p {
            crate::ast::StringPart::Literal(l) if l.is_empty() => {}
            crate::ast::StringPart::Interpolation(e) if found.is_none() => found = Some(e),
            _ => return None,
        }
    }
    found
}

/// Lowers a slice of statements inside a `@ViewBuilder` block into JSX lines.
pub fn lower_stmt_list_to_jsx(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    lower_stmt_list_to_jsx_with_parent(stmts, false, ctx, hooks, indent)
}

pub fn lower_stmt_list_to_jsx_with_parent(
    stmts: &[Stmt],
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut local_ctx = ctx.clone();

    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    if !prop.destructured_names.is_empty() {
                        if !prop
                            .destructured_names
                            .iter()
                            .all(|dn| local_ctx.top_level_derived_vars.contains(dn))
                        {
                            let val_js = local_ctx.lower_expr(init);
                            for (i, dn) in prop.destructured_names.iter().enumerate() {
                                local_ctx.local_vars.remove(dn);
                                local_ctx.expr_aliases.remove(dn);
                                local_ctx.aliases.insert(dn.clone(), format!("({val_js})[{i}]"));
                            }
                        }
                        continue;
                    }
                    if !local_ctx.top_level_derived_vars.contains(&prop.name) {
                        let val_js = local_ctx.lower_expr(init);
                        local_ctx.local_vars.remove(&prop.name);
                        local_ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                        local_ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                        if local_ctx.is_list_expr(init) {
                            local_ctx.list_vars.insert(prop.name.clone());
                        }
                        if local_ctx.is_int_expr(init) {
                            local_ctx.int_vars.insert(prop.name.clone());
                        }
                    }
                }
            }
            Stmt::LocalFunc(f) => {
                if f.is_view_builder() {
                    local_ctx.view_helpers.insert(f.name.clone(), ViewHelperDecl::Func(f.clone()));
                } else {
                    local_ctx.helper_funcs.insert(f.name.clone(), f.clone());
                }
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                out.extend(lower_if_stmt_to_jsx(
                    conditions,
                    then_branch,
                    else_branch,
                    parent_is_hstack,
                    &local_ctx,
                    hooks,
                    indent,
                ));
            }
            Stmt::Switch { subject, cases, .. } => {
                out.extend(lower_switch_stmt_to_jsx(
                    subject,
                    cases,
                    parent_is_hstack,
                    &local_ctx,
                    hooks,
                    indent,
                ));
            }
            Stmt::Return { value: Some(expr), .. } | Stmt::Expr(expr) => {
                out.extend(lower_view_expr_to_jsx(
                    expr,
                    parent_is_hstack,
                    &local_ctx,
                    hooks,
                    indent,
                ));
            }
            _ => {}
        }
    }

    out
}

/// Wraps a branch of `@ViewBuilder` statements into a single JSX expression suitable inside
/// `{cond ? (...) : (...)}` or `{items.map(...) => (...)}`.
pub fn wrap_branch_jsx(
    stmts: &[Stmt],
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let lines = lower_stmt_list_to_jsx_with_parent(stmts, parent_is_hstack, ctx, hooks, indent);
    if lines.is_empty() {
        let pad = " ".repeat(indent);
        return vec![format!("{pad}null")];
    }
    // Check if `stmts` produced more than 1 top-level sibling view
    let view_stmt_count = stmts
        .iter()
        .filter(|s| {
            matches!(
                s,
                Stmt::Expr(_)
                    | Stmt::Return { value: Some(_), .. }
                    | Stmt::If { .. }
                    | Stmt::Switch { .. }
            )
        })
        .count();
    if view_stmt_count <= 1 && !has_multiple_jsx_roots(&lines, indent) {
        let mut lines = lines;
        let starts_with_jsx_expr = lines.first().is_some_and(|l| l.trim_start().starts_with('{'));
        let ends_with_jsx_expr = lines.last().is_some_and(|l| l.trim_end().ends_with('}'));
        if starts_with_jsx_expr && ends_with_jsx_expr {
            if let Some(first) = lines.first_mut() {
                let leading_ws = first.len() - first.trim_start().len();
                let stripped =
                    first[leading_ws..].strip_prefix('{').unwrap_or(&first[leading_ws..]);
                *first = format!("{}{stripped}", &first[..leading_ws]);
            }
            if let Some(last) = lines.last_mut() {
                let trimmed = last.trim_end();
                if let Some(stripped) = trimmed.strip_suffix('}') {
                    *last = stripped.to_string();
                }
            }
        }
        return lines;
    }
    let pad = " ".repeat(indent);
    let mut wrapped = Vec::with_capacity(lines.len() + 2);
    wrapped.push(format!("{pad}<>"));
    for l in lines {
        wrapped.push(format!("  {l}"));
    }
    wrapped.push(format!("{pad}</>"));
    wrapped
}

fn has_multiple_jsx_roots(lines: &[String], indent: usize) -> bool {
    let mut root_open_count = 0usize;
    for l in lines {
        let trimmed = l.trim_start();
        let leading = l.len() - trimmed.len();
        if leading == indent && trimmed.starts_with('<') && !trimmed.starts_with("</") {
            root_open_count += 1;
            if root_open_count > 1 {
                return true;
            }
        }
    }
    false
}

fn lower_if_stmt_to_jsx(
    conditions: &[ConditionItem],
    then_branch: &[Stmt],
    else_branch: &[Stmt],
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let cond_js = ctx.lower_conditions(conditions);
    let mut then_ctx = ctx.clone();
    ctx.bind_let_conditions(conditions, &mut then_ctx);

    // An `if` on a state a `withAnimation` block writes: SwiftUI inserts and removes the
    // branch's views with that animation, fading them (`.opacity`) unless they set a
    // `.transition` of their own.
    let animated = crate::lower::motion::with_animation_condition(conditions, ctx);
    let (then_owned, else_owned);
    let (then_branch, else_branch, else_ctx) = match &animated {
        Some(m) => {
            then_ctx.with_animation_branch = Some(m.clone());
            let mut ec = ctx.clone();
            ec.with_animation_branch = Some(m.clone());
            then_owned = crate::lower::motion::with_default_fade(then_branch);
            else_owned = crate::lower::motion::with_default_fade(else_branch);
            (&then_owned[..], &else_owned[..], std::borrow::Cow::Owned(ec))
        }
        None => (then_branch, else_branch, std::borrow::Cow::Borrowed(ctx)),
    };

    let then_lines = wrap_branch_jsx(then_branch, parent_is_hstack, &then_ctx, hooks, indent + 2);

    if else_branch.is_empty() {
        let mut out = Vec::new();
        out.push(format!("{pad}{{({cond_js}) ? ("));
        out.extend(then_lines);
        out.push(format!("{pad}) : null}}"));
        return out;
    }

    let else_lines = wrap_branch_jsx(else_branch, parent_is_hstack, &else_ctx, hooks, indent + 2);
    let mut out = Vec::new();
    out.push(format!("{pad}{{({cond_js}) ? ("));
    out.extend(then_lines);
    out.push(format!("{pad}) : ("));
    out.extend(else_lines);
    out.push(format!("{pad})}}"));
    out
}

fn lower_switch_stmt_to_jsx(
    subject: &Expr,
    cases: &[SwitchCase],
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let subj_js = ctx.lower_expr(subject);

    let mut fallback_lines = vec![format!("{pad}  null")];
    let mut cond_branches: Vec<(String, Vec<String>)> = Vec::new();

    for c in cases {
        let b_lines = wrap_branch_jsx(&c.body, parent_is_hstack, ctx, hooks, indent + 2);
        if c.is_default {
            fallback_lines = b_lines;
            continue;
        }
        let conds: Vec<String> = c
            .items
            .iter()
            .map(|(pat, g)| {
                let pc = ctx.lower_switch_pattern_cond(&subj_js, pat);
                if let Some(ge) = g {
                    format!("({pc} && ({}))", ctx.lower_expr(ge))
                } else {
                    pc
                }
            })
            .collect();
        let combined =
            if conds.len() == 1 { conds[0].clone() } else { format!("({})", conds.join(" || ")) };
        cond_branches.push((combined, b_lines));
    }

    if cond_branches.is_empty() {
        return fallback_lines;
    }

    let mut acc = fallback_lines;
    for (cond_s, b_lines) in cond_branches.into_iter().rev() {
        let mut next = Vec::new();
        next.push(format!("{pad}({cond_s} ? ("));
        next.extend(b_lines);
        next.push(format!("{pad}) : ("));
        next.extend(acc);
        next.push(format!("{pad}))"));
        acc = next;
    }

    if let Some(first) = acc.first_mut() {
        let trimmed = first.trim_start().to_string();
        *first = format!("{pad}{{{trimmed}");
    }
    if let Some(last) = acc.last_mut() {
        last.push('}');
    }
    acc
}

/// Lowers any expression in `@ViewBuilder` position (unwrapping postfix `.modifier(...)` chains).
pub fn lower_view_expr_to_jsx(
    expr: &Expr,
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    // A view's `.textFieldStyle` styles the text fields inside it (SwiftUI environment).
    let (base, mod_steps) = split_view_and_modifiers(expr);
    let mut lines = crate::lower::modifiers::with_text_field_style_env(&mod_steps, || {
        lower_view_expr_in_env(expr, parent_is_hstack, ctx, hooks, indent)
    });
    let sp = base.span();
    aether_compiler::span_table::inject_span_marks_in_lines(&mut lines, sp.line, sp.col, sp.offset);
    lines
}

fn lower_view_expr_in_env(
    expr: &Expr,
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let (base, mod_steps) = split_view_and_modifiers(expr);
    // SwiftUI applies a `Group`'s modifiers to each view in it: `Group { if wide { A } else { B }
    // }.padding(16)` pads whichever branch shows. A group holding one view (an `if`, a `switch`
    // or a single view) is lowered as that view with the modifiers.
    if !mod_steps.is_empty() {
        if let Expr::Call { callee, args, trailing_closure: Some(tc), .. } = base {
            if args.is_empty()
                && matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Group")
                && tc
                    .body
                    .iter()
                    .filter(|s| !matches!(s, Stmt::Prop(_) | Stmt::LocalFunc(_)))
                    .count()
                    == 1
            {
                let body: Vec<Stmt> =
                    tc.body.iter().map(|st| apply_group_modifiers(st, expr, base)).collect();
                return lower_stmt_list_to_jsx_with_parent(
                    &body,
                    parent_is_hstack,
                    ctx,
                    hooks,
                    indent,
                );
            }
        }
    }
    let view_mods = lower_swiftui_modifiers(&mod_steps, parent_is_hstack, ctx, hooks);

    // Handle standalone Color / `Color.black.opacity(0.4)` in `@ViewBuilder`!
    if try_lower_color_expr_is_some(base, ctx) {
        return lower_swiftui_view_call(
            "Color",
            base,
            &[],
            None,
            &[],
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }

    match base {
        // 1. Same-struct computed `var headerSection: some View` (`headerSection` or
        //    `self.headerSection`)
        Expr::Ident(name, _) => {
            if let Some(ViewHelperDecl::ComputedProp(prop)) = ctx.view_helpers.get(name) {
                if !ctx.inline_stack.contains(name) {
                    if let Some(getter) = &prop.getter {
                        let mut sub_ctx = ctx.clone();
                        sub_ctx.inline_stack.push(name.clone());
                        adjust_sub_ctx_container_height(&mut sub_ctx, &view_mods.inner.styles);
                        let inner = lower_stmt_list_to_jsx_with_parent(
                            getter,
                            parent_is_hstack,
                            &sub_ctx,
                            hooks,
                            indent,
                        );
                        return apply_mods_around_inlined_helper(
                            inner, view_mods, ctx, hooks, indent,
                        );
                    }
                }
            }
            // `@ViewBuilder let content: () -> Content` slot property or `Color.clear`
            if name == "content" {
                let pad = " ".repeat(indent);
                return vec![format!("{pad}{{props.children}}")];
            }
            Vec::new()
        }
        Expr::Member { target, name, .. } => {
            if matches!(target.as_ref(), Expr::SelfRef(_)) {
                if let Some(ViewHelperDecl::ComputedProp(prop)) = ctx.view_helpers.get(name) {
                    if !ctx.inline_stack.contains(name) {
                        if let Some(getter) = &prop.getter {
                            let mut sub_ctx = ctx.clone();
                            sub_ctx.inline_stack.push(name.clone());
                            adjust_sub_ctx_container_height(&mut sub_ctx, &view_mods.inner.styles);
                            let inner = lower_stmt_list_to_jsx_with_parent(
                                getter,
                                parent_is_hstack,
                                &sub_ctx,
                                hooks,
                                indent,
                            );
                            return apply_mods_around_inlined_helper(
                                inner, view_mods, ctx, hooks, indent,
                            );
                        }
                    }
                }
            }
            // `ContentUnavailableView.search` (optionally `.search(text: q)`).
            if name == "search"
                && matches!(target.as_ref(), Expr::Ident(t, _) if t == "ContentUnavailableView")
            {
                let span = base.span();
                let synth = [
                    CallArg {
                        label: None,
                        value: Expr::StringLit("No Results".to_string(), span),
                        span,
                    },
                    CallArg {
                        label: Some("systemImage".to_string()),
                        value: Expr::StringLit("magnifyingglass".to_string(), span),
                        span,
                    },
                ];
                return lower_swiftui_view_call(
                    "ContentUnavailableView",
                    base,
                    &synth,
                    None,
                    &[],
                    view_mods,
                    ctx,
                    hooks,
                    indent,
                );
            }
            // Standalone `Color.blue` / `Color.clear` in `@ViewBuilder` (e.g. `ZStack {
            // Color.black; ... }`)
            if try_lower_color_expr_is_some(base, ctx) {
                return lower_swiftui_view_call(
                    "Color",
                    base,
                    &[],
                    None,
                    &[],
                    view_mods,
                    ctx,
                    hooks,
                    indent,
                );
            }
            Vec::new()
        }
        Expr::LeadingDot { .. } if try_lower_color_expr_is_some(base, ctx) => {
            lower_swiftui_view_call("Color", base, &[], None, &[], view_mods, ctx, hooks, indent)
        }
        Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } => {
            let fn_name_opt = match callee.as_ref() {
                Expr::Ident(n, _) => Some(n.as_str()),
                Expr::Member { target, name, .. }
                    if matches!(target.as_ref(), Expr::SelfRef(_)) =>
                {
                    Some(name.as_str())
                }
                _ => None,
            };
            let Some(fn_name) = fn_name_opt else {
                return Vec::new();
            };

            // `@ViewBuilder content()` slot invocation inside a child `View` struct!
            if fn_name == "content" && args.is_empty() && trailing_closure.is_none() {
                if let Some((slot_cl, caller_ctx)) = ctx.slot_closures.get("content") {
                    let inner = lower_stmt_list_to_jsx_with_parent(
                        &slot_cl.body,
                        parent_is_hstack,
                        caller_ctx,
                        hooks,
                        indent,
                    );
                    return apply_mods_around_inlined_helper(inner, view_mods, ctx, hooks, indent);
                }
                let pad = " ".repeat(indent);
                return vec![format!("{pad}{{props.children}}")];
            }

            // Same-struct / same-file `@ViewBuilder func rowHelper(...)` inlining!
            if let Some(ViewHelperDecl::Func(helper_fn)) = ctx.view_helpers.get(fn_name).cloned() {
                if !ctx.inline_stack.contains(&helper_fn.name) {
                    let mut sub_ctx = ctx.clone();
                    adjust_sub_ctx_container_height(&mut sub_ctx, &view_mods.inner.styles);
                    let inner = inline_view_builder_func_call(
                        &helper_fn,
                        args,
                        trailing_closure.as_deref(),
                        parent_is_hstack,
                        &sub_ctx,
                        hooks,
                        indent,
                    );
                    return apply_mods_around_inlined_helper(inner, view_mods, ctx, hooks, indent);
                }
            }

            lower_swiftui_view_call(
                fn_name,
                base,
                args,
                trailing_closure.as_deref(),
                additional_trailing_closures,
                view_mods,
                ctx,
                hooks,
                indent,
            )
        }
        // `Text("Hello, ").bold() + Text(name)` -> inline `<span>` runs inside one `<span>`.
        Expr::Binary { op: BinOp::Add, .. } => {
            let mut operands = Vec::new();
            flatten_text_concat(base, &mut operands);
            let pad = " ".repeat(indent);
            let mut lines =
                vec![format!("{pad}{}", format_opening_tag("span", &view_mods.inner, false))];
            for operand in operands {
                lines.extend(lower_view_expr_to_jsx(operand, true, ctx, hooks, indent + 2));
            }
            lines.push(format!("{pad}</span>"));
            wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
        }
        Expr::Ternary { cond, then_expr, else_expr, .. } => {
            let pad = " ".repeat(indent);
            let c_js = ctx.lower_expr(cond);
            let t_lines =
                lower_view_expr_to_jsx(then_expr, parent_is_hstack, ctx, hooks, indent + 2);
            let e_lines =
                lower_view_expr_to_jsx(else_expr, parent_is_hstack, ctx, hooks, indent + 2);
            let mut out = Vec::new();
            out.push(format!("{pad}{{({c_js}) ? ("));
            out.extend(t_lines);
            out.push(format!("{pad}) : ("));
            out.extend(e_lines);
            out.push(format!("{pad})}}"));
            out
        }
        _ => Vec::new(),
    }
}

fn flatten_text_concat<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match expr {
        Expr::Binary { op: BinOp::Add, left, right, .. } => {
            flatten_text_concat(left, out);
            flatten_text_concat(right, out);
        }
        Expr::Tuple(elems, _) if elems.len() == 1 && elems[0].0.is_none() => {
            flatten_text_concat(&elems[0].1, out);
        }
        other => out.push(other),
    }
}

fn try_lower_color_expr_is_some(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    crate::lower::styles::try_lower_color_expr_with_ctx(expr, ctx).is_some()
}

fn inline_view_builder_func_call(
    helper_fn: &FuncDecl,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut sub_ctx = ctx.clone();
    sub_ctx.inline_stack.push(helper_fn.name.clone());

    let matched = crate::ast::match_call_args(&helper_fn.params, args);
    for (idx, param) in helper_fn.params.iter().enumerate() {
        let provided = matched[idx];
        if let Some(arg) = provided {
            if let Expr::Closure(cl) = &arg.value {
                sub_ctx
                    .slot_closures
                    .insert(param.name.clone(), (cl.clone(), Box::new(ctx.clone())));
            } else {
                let val_js = ctx.lower_expr(&arg.value);
                sub_ctx.local_vars.remove(&param.name);
                sub_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
                sub_ctx.expr_aliases.insert(param.name.clone(), arg.value.clone());
            }
        } else if idx + 1 == helper_fn.params.len() && trailing_closure.is_some() {
            sub_ctx.slot_closures.insert(
                param.name.clone(),
                (trailing_closure.unwrap().clone(), Box::new(ctx.clone())),
            );
        } else if let Some(def) = &param.default_value {
            let val_js = ctx.lower_expr(def);
            sub_ctx.local_vars.remove(&param.name);
            sub_ctx.aliases.insert(param.name.clone(), format!("({val_js})"));
        }
    }

    lower_stmt_list_to_jsx_with_parent(&helper_fn.body, parent_is_hstack, &sub_ctx, hooks, indent)
}

fn adjust_sub_ctx_container_height(sub_ctx: &mut ExprLowerContext, styles: &[(String, String)]) {
    let mut pad_v = 0.0_f64;
    let mut explicit_h: Option<f64> = None;
    for (k, v) in styles {
        if let Ok(fv) = v.parse::<f64>() {
            match k.as_str() {
                "height" => explicit_h = Some(fv),
                "padding" => pad_v += fv * 2.0,
                "paddingTop" | "paddingBottom" | "paddingBlockStart" | "paddingBlockEnd" => {
                    pad_v += fv;
                }
                _ => {}
            }
        }
    }
    if let Some(eh) = explicit_h {
        sub_ctx.container_height = Some((eh - pad_v).max(1.0));
    } else if let Some(ch) = sub_ctx.container_height {
        if pad_v > 0.0 {
            sub_ctx.container_height = Some((ch - pad_v).max(1.0));
        }
    }
}

fn apply_mods_around_inlined_helper(
    lines: Vec<String>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let has_inner = !view_mods.inner.styles.is_empty()
        || !view_mods.inner.attrs.is_empty()
        || !view_mods.inner.classes.is_empty();
    let wrapped = if has_inner {
        crate::lower::modifiers::propagate_child_sizing_to_wrapper_box(
            &lines,
            &mut view_mods.inner,
        );
        let pad = " ".repeat(indent);
        let open = format_opening_tag("Box", &view_mods.inner, false);
        let mut box_lines = Vec::with_capacity(lines.len() + 2);
        box_lines.push(format!("{pad}{open}"));
        for l in lines {
            box_lines.push(format!("  {l}"));
        }
        box_lines.push(format!("{pad}</Box>"));
        box_lines
    } else {
        lines
    };
    wrap_with_outer_layers(wrapped, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// Lowers a call to a custom `struct SubView: View` (same-file or workspace-imported) into
/// `<SubView prop1={...} isOn={flag} onIsOnChange={(__v: any) => setFlag(__v)}>...</SubView>`.
#[allow(clippy::too_many_arguments)]
pub fn lower_custom_view_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    _additional_trailing_closures: &[(String, ClosureExpr)],
    view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut comp_modi = LoweredModifier::default();
    let param_specs = ctx.component_params.get(fn_name);

    for (idx, arg) in args.iter().enumerate() {
        let inferred_name = arg.label.as_deref().or_else(|| {
            param_specs
                .and_then(|specs| specs.get(idx))
                .map(|(internal_name, _, _)| internal_name.as_str())
        });
        let Some(prop_name) = inferred_name else {
            continue;
        };

        let is_binding_arg = matches!(arg.value, Expr::Binding { .. })
            || param_specs
                .and_then(|specs| {
                    specs
                        .iter()
                        .find(|(int_n, ext_lbl, _)| {
                            int_n == prop_name || ext_lbl.as_deref() == Some(prop_name)
                        })
                        .map(|(_, _, is_b)| *is_b)
                })
                .unwrap_or(false);

        // Map external call label to internal prop name if declared (`GreetingCard(for: "Alice")`
        // -> `name="Alice"`)
        let target_prop = param_specs
            .and_then(|specs| {
                specs
                    .iter()
                    .find(|(int_n, ext_lbl, _)| {
                        ext_lbl.as_deref() == Some(prop_name) || int_n == prop_name
                    })
                    .map(|(int_n, _, _)| int_n.as_str())
            })
            .unwrap_or(prop_name);

        if is_binding_arg {
            let (read_js, write_opt) = extract_binding_read_and_write(&arg.value, ctx, hooks);
            comp_modi.attrs.push((target_prop.to_string(), format!("{{{read_js}}}")));
            if let Some(write_fn) = write_opt {
                let cb_name = ExtractedHooks::binding_callback_for(target_prop);
                let set_stmt = write_fn("__v");
                comp_modi.attrs.push((cb_name, format!("{{(__v: any) => {set_stmt}}}")));
            }
            continue;
        }

        if matches!(arg.value, Expr::Closure(_))
            || (target_prop.starts_with("on")
                && target_prop.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()))
            || target_prop == "action"
        {
            let handler = lower_action_handler(&arg.value, target_prop, ctx, hooks);
            comp_modi.attrs.push((target_prop.to_string(), format!("{{{handler}}}")));
            continue;
        }

        comp_modi.attrs.push((target_prop.to_string(), format_jsx_attr_val(&arg.value, ctx)));
    }

    let comp_lines = if let Some(tc) = trailing_closure {
        let inferred_action_prop = ctx
            .component_action_params
            .get(fn_name)
            .and_then(|ap_list| {
                ap_list
                    .iter()
                    .find(|ap| !comp_modi.attrs.iter().any(|(k, _)| k == *ap))
                    .map(String::as_str)
            })
            .or_else(|| {
                param_specs.and_then(|specs| {
                    specs.iter().map(|(int_n, _, _)| int_n.as_str()).find(|n| {
                        matches!(
                            *n,
                            "action" | "onTap" | "onSelect" | "onPress" | "onClick" | "onToggle"
                        ) && !comp_modi.attrs.iter().any(|(k, _)| k == *n)
                    })
                })
            });
        if let Some(act_prop) = inferred_action_prop {
            let handler = crate::lower::actions::lower_closure_action(tc, act_prop, ctx, hooks);
            comp_modi.attrs.push((act_prop.to_string(), format!("{{{handler}}}")));
            let open = format_opening_tag(fn_name, &comp_modi, true);
            vec![format!("{pad}{open}")]
        } else {
            let mut lines = Vec::new();
            let open = format_opening_tag(fn_name, &comp_modi, false);
            lines.push(format!("{pad}{open}"));
            lines.extend(lower_stmt_list_to_jsx(&tc.body, ctx, hooks, indent + 2));
            lines.push(format!("{pad}</{fn_name}>"));
            lines
        }
    } else {
        let open = format_opening_tag(fn_name, &comp_modi, true);
        vec![format!("{pad}{open}")]
    };

    apply_mods_around_inlined_helper(comp_lines, view_mods, ctx, hooks, indent)
}

/// `chain` (a modifier chain on `base`) with `base` replaced by `new_base`.
fn rebase_modifier_chain(chain: &Expr, base: &Expr, new_base: &Expr) -> Expr {
    if std::ptr::eq(chain, base) {
        return new_base.clone();
    }
    if let Expr::Call {
        callee,
        type_args,
        args,
        trailing_closure,
        additional_trailing_closures,
        span,
    } = chain
    {
        if let Expr::Member { target, name, optional_chain, span: m_span } = callee.as_ref() {
            return Expr::Call {
                callee: Box::new(Expr::Member {
                    target: Box::new(rebase_modifier_chain(target, base, new_base)),
                    name: name.clone(),
                    optional_chain: *optional_chain,
                    span: *m_span,
                }),
                type_args: type_args.clone(),
                args: args.clone(),
                trailing_closure: trailing_closure.clone(),
                additional_trailing_closures: additional_trailing_closures.clone(),
                span: *span,
            };
        }
    }
    chain.clone()
}

/// `st` with a `Group`'s modifier `chain` (on `base`) applied to the view it produces, through
/// `if` and `switch` branches.
fn apply_group_modifiers(st: &Stmt, chain: &Expr, base: &Expr) -> Stmt {
    let each = |body: &[Stmt]| body.iter().map(|s| apply_group_modifiers(s, chain, base)).collect();
    match st {
        Stmt::Expr(e) => Stmt::Expr(rebase_modifier_chain(chain, base, e)),
        Stmt::If { conditions, then_branch, else_branch, span } => Stmt::If {
            conditions: conditions.clone(),
            then_branch: each(then_branch),
            else_branch: each(else_branch),
            span: *span,
        },
        Stmt::Switch { subject, cases, span } => Stmt::Switch {
            subject: subject.clone(),
            cases: cases.iter().map(|c| SwitchCase { body: each(&c.body), ..c.clone() }).collect(),
            span: *span,
        },
        other => other.clone(),
    }
}
