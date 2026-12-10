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

//! Lowers Compose `LazyColumn`, `LazyRow`, `LazyVerticalGrid`, `items`,
//! `itemsIndexed`, `item`, `for` loops, `.forEach`, `.forEachIndexed`, and
//! `repeat(n)` into canonical TSX `.map(...)` repeater expressions.

use crate::ast::{CallArg, Expr, LambdaExpr, LambdaParam, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::lower_modifier_chain;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    find_arg, lower_alignment_single, lower_arrangement, lower_dimension_style_val,
};

/// Filter metadata passed on `LazyColumn(filterQuery = ..., filterFields = ...)`.
#[derive(Clone, Debug, Default)]
pub struct RepeaterFilterSpec {
    pub query_var: Option<String>,
    pub fields: Vec<String>,
}

/// Lowers `LazyColumn`, `LazyRow`, or `LazyVerticalGrid`.
pub fn lower_lazy_container(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let Some(tl) = trailing_lambda else {
        return Vec::new();
    };

    // Extract optional `filterQuery` and `filterFields`
    let mut filter_spec = RepeaterFilterSpec::default();
    if let Some(Expr::StringLit(q, _)) = find_arg(args, "filterQuery", None) {
        filter_spec.query_var = Some(hooks.resolve_state_ident(q).to_string());
    }
    if let Some(Expr::Call { callee, args: f_args, .. }) = find_arg(args, "filterFields", None) {
        if let Expr::Ident(cname, _) = callee.as_ref() {
            if matches!(cname.as_str(), "listOf" | "arrayOf") {
                for fa in f_args {
                    if let Expr::StringLit(field_s, _) = &fa.value {
                        filter_spec.fields.push(field_s.clone());
                    }
                }
            }
        }
    }

    // Check if the container has explicit layout/style arguments (`modifier`,
    // `verticalArrangement`, etc.)
    // Scroll-linked state (§13): `LazyColumn(state = listState)` with a remembered list state.
    let scroll_state_id = find_arg(args, "state", None).and_then(|e| match e {
        Expr::Ident(name, _)
            if hooks.handle_vars.get(name).is_some_and(|(k, _)| k == "scroll_state") =>
        {
            Some(name.clone())
        }
        _ => None,
    });
    let has_wrapper_props = fn_name == "LazyVerticalGrid"
        || scroll_state_id.is_some()
        || find_arg(args, "modifier", None).is_some()
        || find_arg(args, "contentPadding", None).is_some()
        || find_arg(args, "verticalArrangement", None).is_some()
        || find_arg(args, "horizontalArrangement", None).is_some()
        || find_arg(args, "horizontalAlignment", None).is_some()
        || find_arg(args, "verticalAlignment", None).is_some()
        || find_arg(args, "id", None).is_some()
        || find_arg(args, "debugId", None).is_some();

    let child_indent = if has_wrapper_props { indent + 2 } else { indent };
    let mut inner_lines = Vec::new();
    for stmt in &tl.body {
        if let Some(lines) = try_lower_lazy_scope_stmt(stmt, &filter_spec, ctx, hooks, child_indent)
        {
            inner_lines.extend(lines);
        } else {
            inner_lines.extend(lower_stmt_list_to_jsx(
                std::slice::from_ref(stmt),
                ctx,
                hooks,
                child_indent,
            ));
        }
    }

    if !has_wrapper_props {
        return inner_lines;
    }

    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    if let Some(name) = &scroll_state_id {
        modi.attrs.push(("id".to_string(), format!("\"{name}\"")));
    }
    if let Some(id_expr) = find_arg(args, "id", None).or_else(|| find_arg(args, "debugId", None)) {
        modi.attrs
            .push(("id".to_string(), crate::lower::modifiers::format_jsx_attr_val(id_expr, ctx)));
    }

    let tag = match fn_name {
        "LazyRow" => "HStack",
        "LazyVerticalGrid" => "div",
        _ => "VStack",
    };

    if fn_name == "LazyVerticalGrid" {
        modi.styles.push(("display".to_string(), "'grid'".to_string()));
        if let Some(cols_expr) = find_arg(args, "columns", Some(0)) {
            if let Some(template) = resolve_grid_cells(cols_expr, ctx) {
                modi.styles.push(("gridTemplateColumns".to_string(), template));
            }
        }
    }

    if let Some(cp_expr) = find_arg(args, "contentPadding", None) {
        crate::lower::modifiers::apply_padding_values_expr(cp_expr, ctx, &mut modi.styles);
    }

    if let Some(arr) = find_arg(args, "verticalArrangement", None)
        .or_else(|| find_arg(args, "horizontalArrangement", None))
    {
        let (jc, gap) = lower_arrangement(arr, ctx);
        if let Some(j) = jc {
            modi.styles.push(("justifyContent".to_string(), j));
        }
        if let Some(g) = gap {
            modi.styles.push(("gap".to_string(), g));
        }
    }
    if let Some(al) = find_arg(args, "horizontalAlignment", None)
        .or_else(|| find_arg(args, "verticalAlignment", None))
    {
        if let Some(ai) = lower_alignment_single(al) {
            modi.styles.push(("alignItems".to_string(), ai));
        }
    }

    let mut out = Vec::new();
    let open = format_opening_tag(tag, &modi, false);
    out.push(format!("{pad}{open}"));
    out.extend(inner_lines);
    out.push(format!("{pad}</{tag}>"));
    out
}

fn resolve_grid_cells(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Member { name, .. } = callee.as_ref() {
            match name.as_str() {
                "Fixed" => {
                    let count = args.first().map(|a| ctx.lower_expr(&a.value))?;
                    return Some(format!("'repeat({count}, minmax(0, 1fr))'"));
                }
                "Adaptive" => {
                    let min_px = args.first().map(|a| lower_dimension_style_val(&a.value, ctx))?;
                    let clean = min_px.trim_matches('\'');
                    let px_str = if clean.chars().all(|c| c.is_ascii_digit()) {
                        format!("{clean}px")
                    } else {
                        clean.to_string()
                    };
                    return Some(format!("'repeat(auto-fit, minmax({px_str}, 1fr))'"));
                }
                _ => {}
            }
        }
    }
    None
}

/// Lowers `items(...)`, `itemsIndexed(...)`, or `item { ... }` inside a lazy container or block.
pub fn try_lower_lazy_scope_stmt(
    stmt: &Stmt,
    filter_spec: &RepeaterFilterSpec,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    let Stmt::Expr(Expr::Call { callee, args, trailing_lambda: Some(tl), .. }) = stmt else {
        return None;
    };

    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return None;
    };

    match fn_name.as_str() {
        "item" => Some(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent)),
        "items" => Some(lower_items_call(false, args, tl, filter_spec, ctx, hooks, indent)),
        "itemsIndexed" => Some(lower_items_call(true, args, tl, filter_spec, ctx, hooks, indent)),
        _ => None,
    }
}

fn lower_items_call(
    indexed: bool,
    args: &[CallArg],
    tl: &LambdaExpr,
    filter_spec: &RepeaterFilterSpec,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let Some(coll_arg) = find_arg(args, "items", None)
        .or_else(|| find_arg(args, "count", None))
        .or_else(|| args.first().map(|a| &a.value))
    else {
        return Vec::new();
    };

    let destructured_names = if !indexed {
        match tl.params.first() {
            Some(LambdaParam::Destructured(names)) if names.len() >= 2 => Some(names.clone()),
            _ => None,
        }
    } else {
        match tl.params.get(1) {
            Some(LambdaParam::Destructured(names)) if names.len() >= 2 => Some(names.clone()),
            _ => None,
        }
    };
    let (item_var, idx_var) = if destructured_names.is_some() {
        let idx = if indexed {
            match tl.params.first() {
                Some(LambdaParam::Single(s)) => Some(s.clone()),
                _ => Some("idx".to_string()),
            }
        } else {
            None
        };
        ("__item".to_string(), idx)
    } else {
        extract_lambda_item_and_index(tl, indexed)
    };

    let mut coll_js = lower_collection_source(coll_arg, ctx, hooks);

    // Apply `filterQuery` + `filterFields` if specified on `LazyColumn`
    if let Some(q_var) = &filter_spec.query_var {
        if !filter_spec.fields.is_empty() {
            let field_checks: Vec<String> = filter_spec
                .fields
                .iter()
                .map(|f| {
                    format!("({item_var}.{f} || '').toLowerCase().includes({q_var}.toLowerCase())")
                })
                .collect();
            coll_js = format!(
                "{coll_js}.filter(({item_var}) => !{q_var} || {})",
                field_checks.join(" || ")
            );
        }
    }

    let mut inner_ctx = ctx.clone();
    inner_ctx.top_level_derived_vars.remove(&item_var);
    inner_ctx.expr_aliases.remove(&item_var);
    inner_ctx.aliases.remove(&item_var);
    inner_ctx.local_vars.insert(item_var.clone());
    if matches!(
        ctx.resolve_expr(coll_arg),
        Expr::Binary { op: crate::ast::BinOp::Range | crate::ast::BinOp::RangeUntil, .. }
    ) || (ctx.is_int_expr(coll_arg) && !ctx.is_list_expr(coll_arg))
    {
        inner_ctx.int_vars.insert(item_var.clone());
    } else {
        inner_ctx.int_vars.remove(&item_var);
    }
    if let Some(iv) = &idx_var {
        inner_ctx.top_level_derived_vars.remove(iv);
        inner_ctx.expr_aliases.remove(iv);
        inner_ctx.aliases.remove(iv);
        inner_ctx.local_vars.insert(iv.clone());
        inner_ctx.int_vars.insert(iv.clone());
    }
    if let Some(d_names) = &destructured_names {
        for (i, dn) in d_names.iter().enumerate() {
            inner_ctx.top_level_derived_vars.remove(dn);
            inner_ctx.expr_aliases.remove(dn);
            inner_ctx.local_vars.remove(dn);
            inner_ctx.aliases.insert(dn.clone(), format!("{item_var}[{i}]"));
        }
    }

    // Extract optional `key = { ... }`
    let key_js = find_arg(args, "key", None).map(|k_expr| {
        if let Expr::Lambda(kl) = k_expr {
            let mut key_ctx = inner_ctx.clone();
            let (kit, ki_opt) = extract_lambda_item_and_index(kl, indexed);
            if let Some(ki) = ki_opt {
                if ki != "_" {
                    if let Some(actual_i) = &idx_var {
                        key_ctx.aliases.insert(ki, actual_i.clone());
                    }
                }
            }
            if kit != "_" && kit != item_var {
                key_ctx.aliases.insert(kit, item_var.clone());
            }
            crate::expr::comprehensions::lower_lambda_expr_body(&kl.body, &key_ctx)
        } else {
            inner_ctx.lower_expr(k_expr)
        }
    });

    let mut body_lines =
        crate::lower::components::wrap_branch_jsx(&tl.body, &inner_ctx, hooks, indent + 2);
    if body_lines.is_empty() {
        return Vec::new();
    }
    if let Some(k) = key_js {
        inject_key_attr_on_first_element(&mut body_lines, &k);
    }

    let map_sig = if let Some(iv) = idx_var {
        format!("({item_var}: any, {iv}: number)")
    } else {
        format!("({item_var}: any)")
    };

    let mut out = Vec::new();
    out.push(format!("{pad}{{{coll_js}.map({map_sig} => ("));
    out.extend(body_lines);
    out.push(format!("{pad}))}}"));
    out
}

/// Lowers `for (vars in iterable) { ... }`, `collection.forEach { ... }`,
/// `collection.forEachIndexed { ... }`, or `repeat(n) { ... }` into JSX `.map(...)`.
pub fn lower_for_or_foreach_to_jsx(
    vars: &[String],
    iterable: &Expr,
    body: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);

    // Check if `iterable` is `coll.withIndex()`
    let (actual_iter, is_with_index) = if let Expr::Call { callee, args, .. } = iterable {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if name == "withIndex" && args.is_empty() {
                (target.as_ref(), true)
            } else {
                (iterable, false)
            }
        } else {
            (iterable, false)
        }
    } else {
        (iterable, false)
    };

    if !is_with_index && vars.len() == 1 {
        if let Some(nums) =
            crate::expr::const_fold::eval_static_int_range_with_ctx(actual_iter, ctx)
        {
            if nums.len() <= 32 {
                let item_var = &vars[0];
                let mut unrolled = Vec::new();
                for n in nums {
                    let mut iter_ctx = ctx.clone();
                    iter_ctx.top_level_derived_vars.remove(item_var);
                    iter_ctx.local_vars.remove(item_var);
                    iter_ctx.aliases.insert(item_var.clone(), n.to_string());
                    iter_ctx
                        .expr_aliases
                        .insert(item_var.clone(), Expr::IntLit(n, actual_iter.span()));
                    iter_ctx.int_vars.insert(item_var.clone());
                    unrolled.extend(crate::lower::components::lower_stmt_list_to_jsx(
                        body, &iter_ctx, hooks, indent,
                    ));
                }
                return unrolled;
            }
        }
    }

    let coll_js = if let Some(nums) =
        crate::expr::const_fold::eval_static_int_range_with_ctx(actual_iter, ctx)
    {
        let elems: Vec<String> = nums.into_iter().map(|n| n.to_string()).collect();
        format!("[{}]", elems.join(", "))
    } else {
        lower_collection_source(actual_iter, ctx, hooks)
    };

    let is_destructured_tuple = !is_with_index && vars.len() >= 2;
    let (item_var, idx_var) = if is_with_index && vars.len() >= 2 {
        (vars[1].clone(), Some(vars[0].clone()))
    } else if is_destructured_tuple {
        ("__item".to_string(), None)
    } else {
        (vars.first().cloned().unwrap_or_else(|| "it".to_string()), None)
    };

    let mut inner_ctx = ctx.clone();
    inner_ctx.top_level_derived_vars.remove(&item_var);
    inner_ctx.expr_aliases.remove(&item_var);
    inner_ctx.aliases.remove(&item_var);
    inner_ctx.local_vars.insert(item_var.clone());
    if matches!(
        ctx.resolve_expr(actual_iter),
        Expr::Binary { op: crate::ast::BinOp::Range | crate::ast::BinOp::RangeUntil, .. }
            | Expr::Member { .. }
    ) {
        inner_ctx.int_vars.insert(item_var.clone());
    } else {
        inner_ctx.int_vars.remove(&item_var);
    }
    if let Some(iv) = &idx_var {
        inner_ctx.top_level_derived_vars.remove(iv);
        inner_ctx.expr_aliases.remove(iv);
        inner_ctx.aliases.remove(iv);
        inner_ctx.local_vars.insert(iv.clone());
        inner_ctx.int_vars.insert(iv.clone());
    }
    if is_destructured_tuple {
        for (i, dn) in vars.iter().enumerate() {
            inner_ctx.top_level_derived_vars.remove(dn);
            inner_ctx.expr_aliases.remove(dn);
            inner_ctx.local_vars.remove(dn);
            inner_ctx.aliases.insert(dn.clone(), format!("{item_var}[{i}]"));
        }
    }

    let body_lines = crate::lower::components::wrap_branch_jsx(body, &inner_ctx, hooks, indent + 2);
    if body_lines.is_empty() {
        return Vec::new();
    }
    let map_sig = if let Some(iv) = idx_var {
        format!("({item_var}: any, {iv}: number)")
    } else {
        format!("({item_var}: any)")
    };

    let mut out = Vec::new();
    out.push(format!("{pad}{{{coll_js}.map({map_sig} => ("));
    out.extend(body_lines);
    out.push(format!("{pad}))}}"));
    out
}

fn lower_collection_source(expr: &Expr, ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    if let Expr::StringLit(s, _) = expr {
        let clean = hooks.resolve_state_ident(s);
        if hooks.state_keys.contains(clean) || ctx.local_vars.contains(clean) {
            return clean.to_string();
        }
        return format!("(props.{s} || [])");
    }
    let resolved = ctx.resolve_expr(expr);
    if ctx.is_int_expr(resolved) && !ctx.is_list_expr(resolved) {
        if let Some(n) = crate::expr::const_fold::eval_static_int(resolved) {
            if (0..=256).contains(&n) {
                let elems: Vec<String> = (0..n).map(|i| i.to_string()).collect();
                return format!("[{}]", elems.join(", "));
            }
        }
        let n_js = ctx.lower_expr(resolved);
        return format!("Array.from({{length: {n_js}}}, (_, __i) => __i)");
    }
    if let Some(normalized) = try_normalize_conditional_filter_collection(resolved, ctx) {
        return normalized;
    }
    // Collapse chained `.filter { ... }.filter { ... }` / `.filterNot { ... }` into a single
    // `.filter(...)` on the base collection so `aether_compiler`'s repeater parser accepts it.
    if let Expr::Call { callee, .. } = resolved {
        if let Expr::Member { target: outer_target, name: outer_name, .. } = callee.as_ref() {
            if matches!(outer_name.as_str(), "filter" | "filterNot") {
                let inner_resolved = ctx.resolve_expr(outer_target);
                let is_chained_filter = match inner_resolved {
                    Expr::Call { callee: inner_c, .. } => matches!(
                        inner_c.as_ref(),
                        Expr::Member { name, .. } if matches!(name.as_str(), "filter" | "filterNot")
                    ),
                    Expr::IfExpr { .. } | Expr::WhenExpr { .. } => true,
                    _ => false,
                };
                if is_chained_filter {
                    let item_var = "__filter_it";
                    if let Some((Some(base), pred)) =
                        extract_base_and_predicate(resolved, item_var, ctx)
                    {
                        return format!("{base}.filter(({item_var}: any) => {pred})");
                    }
                }
            }
        }
    }
    ctx.lower_expr(expr)
}

/// Rewrites a conditional collection expression (`when (tab) { "done" -> tasks.filter { ... }; else
/// -> tasks }` or `if (cond) tasks.filter { ... } else tasks`) into `{base}.filter((__it) => ...)`
/// so `aether_compiler`'s repeater source parser accepts it cleanly.
fn try_normalize_conditional_filter_collection(
    expr: &Expr,
    ctx: &ExprLowerContext,
) -> Option<String> {
    let item_var = "__filter_it";
    match expr {
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            let t_expr = extract_last_branch_expr(then_branch)?;
            let e_expr = extract_last_branch_expr(else_branch)?;
            let (t_base, t_pred) = extract_base_and_predicate(t_expr, item_var, ctx)?;
            let (e_base, e_pred) = extract_base_and_predicate(e_expr, item_var, ctx)?;
            let base = t_base.or(e_base)?;
            let cond_js = ctx.lower_expr(cond);
            Some(format!("{base}.filter(({item_var}: any) => ({cond_js} ? {t_pred} : {e_pred}))"))
        }
        Expr::WhenExpr { subject, branches, .. } => {
            let subj_js = subject.as_ref().map(|s| ctx.lower_expr(s));
            let mut base_collection: Option<String> = None;
            let mut cond_pairs: Vec<(String, String)> = Vec::new();
            let mut fallback = "true".to_string();

            for branch in branches {
                let b_expr = extract_last_branch_expr(&branch.body)?;
                let (b_base, b_pred) = extract_base_and_predicate(b_expr, item_var, ctx)?;
                if let Some(b) = b_base {
                    if let Some(existing) = &base_collection {
                        if existing != &b {
                            return None;
                        }
                    } else {
                        base_collection = Some(b);
                    }
                }
                if branch.is_else || branch.conditions.is_empty() {
                    fallback = b_pred;
                    continue;
                }
                let mut c_parts = Vec::new();
                for c in &branch.conditions {
                    if let crate::ast::WhenCond::Expr(ce) = c {
                        let rhs = ctx.lower_expr(ce);
                        if let Some(s) = &subj_js {
                            c_parts.push(format!("({s} === {rhs})"));
                        } else {
                            c_parts.push(rhs);
                        }
                    } else {
                        return None;
                    }
                }
                cond_pairs.push((c_parts.join(" || "), b_pred));
            }
            let base = base_collection?;
            let mut acc = fallback;
            for (c_js, p_js) in cond_pairs.into_iter().rev() {
                acc = format!("({c_js} ? {p_js} : {acc})");
            }
            Some(format!("{base}.filter(({item_var}: any) => {acc})"))
        }
        _ => None,
    }
}

fn extract_last_branch_expr(stmts: &[Stmt]) -> Option<&Expr> {
    match stmts.last()? {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => Some(e),
        _ => None,
    }
}

fn extract_base_and_predicate(
    expr: &Expr,
    item_var: &str,
    ctx: &ExprLowerContext,
) -> Option<(Option<String>, String)> {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, trailing_lambda, .. } = resolved {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if fn_name == "emptyList" || (fn_name == "listOf" && args.is_empty()) {
                return Some((None, "false".to_string()));
            }
        }
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if matches!(name.as_str(), "filter" | "filterNot") {
                let lambda = trailing_lambda.as_deref().or_else(|| {
                    args.last().and_then(|a| match &a.value {
                        Expr::Lambda(l) => Some(l),
                        _ => None,
                    })
                })?;
                let mut sub_ctx = ctx.clone();
                let p_name = match lambda.params.first() {
                    Some(LambdaParam::Single(s)) => s.as_str(),
                    None => "it",
                    _ => return None,
                };
                sub_ctx.local_vars.remove(p_name);
                sub_ctx.aliases.insert(p_name.to_string(), item_var.to_string());
                let body_js =
                    crate::expr::comprehensions::lower_lambda_expr_body(&lambda.body, &sub_ctx);
                let pred = if name == "filterNot" { format!("!({body_js})") } else { body_js };
                if let Some((inner_base, inner_pred)) =
                    extract_base_and_predicate(target, item_var, ctx)
                {
                    let combined = if inner_pred == "true" {
                        pred
                    } else {
                        format!("({inner_pred} && ({pred}))")
                    };
                    return Some((inner_base, combined));
                }
                let base_js = ctx.lower_expr(target);
                return Some((Some(base_js), pred));
            }
        }
    }
    if matches!(resolved, Expr::Ident(_, _) | Expr::Member { .. }) {
        return Some((Some(ctx.lower_expr(resolved)), "true".to_string()));
    }
    None
}

pub fn extract_lambda_item_and_index(tl: &LambdaExpr, indexed: bool) -> (String, Option<String>) {
    let flat: Vec<String> = tl
        .params
        .iter()
        .flat_map(|p| match p {
            LambdaParam::Single(s) => vec![s.clone()],
            LambdaParam::Destructured(v) => v.clone(),
        })
        .collect();
    if indexed {
        let i_var = flat.first().cloned().unwrap_or_else(|| "idx".to_string());
        let it_var = flat.get(1).cloned().unwrap_or_else(|| "item".to_string());
        (it_var, Some(i_var))
    } else {
        let it_var = flat.first().cloned().unwrap_or_else(|| "it".to_string());
        (it_var, None)
    }
}

fn inject_key_attr_on_first_element(lines: &mut [String], key_js: &str) {
    for line in lines.iter_mut() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('<') && !trimmed.starts_with("</") && !trimmed.starts_with("<>") {
            if trimmed.contains(" key=") {
                return;
            }
            // Find end of tag name
            let indent_len = line.len() - trimmed.len();
            let after_lt = &trimmed[1..];
            let tag_len = after_lt
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .unwrap_or(after_lt.len());
            let insert_pos = indent_len + 1 + tag_len;
            line.insert_str(insert_pos, &format!(" key={{{key_js}}}"));
            return;
        }
    }
}
