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

//! Lowers SwiftUI `ForEach`, `LazyVStack`, `LazyHStack`, `LazyVGrid`, `LazyHGrid`,
//! and `List` repeaters into canonical TSX `.map(...)` expressions and grid/flex
//! containers, including `$item` element binding projections (`ForEach($items)`).

use crate::ast::{CallArg, ClosureExpr, ClosureParam, Expr};
use crate::expr::ExprLowerContext;
use crate::lower::components::{format_opening_tag, wrap_branch_jsx};
use crate::lower::modifiers::{wrap_with_outer_layers, LoweredViewModifiers};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    find_arg, lower_dimension_style_val, lower_horizontal_alignment, lower_vertical_alignment,
};

/// Renames closure parameters that shadow forbidden JS global identifiers (`window`, `document`,
/// etc.) so `compilers/jsx` (`AE1003`) does not reject valid Swift `ForEach` loop bindings.
fn safe_foreach_param(name: &str) -> String {
    if matches!(
        name,
        "window"
            | "document"
            | "globalThis"
            | "localStorage"
            | "sessionStorage"
            | "navigator"
            | "location"
            | "fetch"
            | "XMLHttpRequest"
            | "WebSocket"
            | "Worker"
            | "indexedDB"
    ) {
        format!("__ae_item_{name}")
    } else {
        name.to_string()
    }
}

/// Lowers `ForEach(data, id: \.id) { item in ... }` or `ForEach($items) { $item in ... }`
/// into `{data.map((item: any, __idx: number) => (...))}` JSX lines.
pub fn lower_foreach_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    parent_is_hstack: bool,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let content_closure = trailing_closure.or_else(|| {
        find_arg(args, "content", None).and_then(|e| match e {
            Expr::Closure(c) => Some(c),
            _ => None,
        })
    });
    let Some(cl) = content_closure else {
        return Vec::new();
    };
    let Some(data_arg) = args.first().map(|a| &a.value) else {
        return Vec::new();
    };

    // Unwrap `$items` binding source (`ForEach($items) { $item in ... }`)
    let unwrapped_data = match data_arg {
        Expr::Binding { target, .. } => target.as_ref(),
        other => other,
    };

    // Unwrap `Array(items.enumerated())` or `items.enumerated()` when closure binds `(idx, item)`!
    let two_param_names: Option<(String, String)> = if cl.params.len() == 2 {
        match (&cl.params[0], &cl.params[1]) {
            (ClosureParam::Single { name: p0, .. }, ClosureParam::Single { name: p1, .. }) => {
                Some((p0.clone(), p1.clone()))
            }
            _ => None,
        }
    } else if let Some(ClosureParam::Tuple(names)) = cl.params.first() {
        if names.len() == 2 {
            Some((names[0].clone(), names[1].clone()))
        } else {
            None
        }
    } else {
        None
    };

    if let (Some((idx_p, item_p)), Some(inner_coll)) =
        (&two_param_names, unwrap_enumerated_collection(unwrapped_data))
    {
        let coll_js = ctx.lower_expr(inner_coll);
        let mut inner_ctx = ctx.clone();
        for p in [idx_p, item_p] {
            if p != "_" {
                inner_ctx.top_level_derived_vars.remove(p);
                inner_ctx.aliases.remove(p);
                inner_ctx.expr_aliases.remove(p);
                inner_ctx.local_vars.insert(p.clone());
            }
        }
        inner_ctx.int_vars.insert(idx_p.clone());
        let map_sig = format!("({item_p}: any, {idx_p}: number)");
        let key_js = find_arg(args, "id", None).and_then(|id_expr| match id_expr {
            Expr::KeyPath { path, .. } => {
                if path.len() == 1 && (path[0] == "offset" || path[0] == "self") {
                    Some(idx_p.clone())
                } else if path.len() >= 2 && path[0] == "element" {
                    Some(format!("{item_p}.{}", path[1..].join(".")))
                } else if !path.is_empty() {
                    Some(format!("{item_p}.{}", path.join(".")))
                } else {
                    None
                }
            }
            _ => None,
        });
        let mut body_lines =
            wrap_branch_jsx(&cl.body, parent_is_hstack, &inner_ctx, hooks, indent + 2);
        if let Some(k) = key_js {
            inject_key_attr(&mut body_lines, &k);
        }
        let mut out = Vec::new();
        out.push(format!("{pad}{{{coll_js}.map({map_sig} => ("));
        out.extend(body_lines);
        out.push(format!("{pad}))}}"));
        return out;
    }

    let coll_js = ctx.lower_expr(unwrapped_data);

    let mut inner_ctx = ctx.clone();
    let idx_var = "__idx".to_string();
    inner_ctx.local_vars.insert(idx_var.clone());
    inner_ctx.int_vars.insert(idx_var.clone());

    let (map_sig, item_ident) = if let Some((p0, p1)) = two_param_names {
        for n in [&p0, &p1] {
            if n != "_" {
                inner_ctx.top_level_derived_vars.remove(n);
                inner_ctx.aliases.remove(n);
                inner_ctx.local_vars.insert(n.clone());
            }
        }
        (format!("([{p0}, {p1}]: any, {idx_var}: number)"), p1)
    } else {
        match cl.params.first() {
            Some(ClosureParam::Single { name, .. }) => {
                let raw_name = name.strip_prefix('$').unwrap_or(name);
                let safe_name = safe_foreach_param(raw_name);
                inner_ctx.top_level_derived_vars.remove(raw_name);
                inner_ctx.aliases.remove(raw_name);
                inner_ctx.expr_aliases.remove(raw_name);
                if safe_name != raw_name {
                    inner_ctx.aliases.insert(raw_name.to_string(), safe_name.clone());
                }
                inner_ctx.local_vars.insert(safe_name.clone());
                inner_ctx.element_bindings.remove(raw_name);
                if name.starts_with('$') {
                    if let (Expr::Binding { .. }, Expr::Ident(coll, _)) = (data_arg, unwrapped_data)
                    {
                        if hooks.is_state_var(coll) && !ctx.local_vars.contains(coll) {
                            inner_ctx
                                .element_bindings
                                .insert(raw_name.to_string(), (coll.clone(), idx_var.clone()));
                        }
                    }
                }
                if matches!(
                    ctx.resolve_expr(unwrapped_data),
                    Expr::Binary {
                        op: crate::ast::BinOp::ClosedRange | crate::ast::BinOp::HalfOpenRange,
                        ..
                    }
                ) {
                    inner_ctx.int_vars.insert(safe_name.clone());
                }
                (format!("({safe_name}: any, {idx_var}: number)"), safe_name)
            }
            Some(ClosureParam::Tuple(names)) => {
                for n in names {
                    if n != "_" {
                        inner_ctx.top_level_derived_vars.remove(n);
                        inner_ctx.aliases.remove(n);
                        inner_ctx.local_vars.insert(n.clone());
                    }
                }
                (
                    format!("([{}]: any, {idx_var}: number)", names.join(", ")),
                    names.last().cloned().unwrap_or_else(|| "__item".to_string()),
                )
            }
            None => {
                inner_ctx.local_vars.insert("__p0".to_string());
                (format!("(__p0: any, {idx_var}: number)"), "__p0".to_string())
            }
        }
    };

    // Extract `id: \.id` or `id: \.self` key expression
    let key_js = find_arg(args, "id", None).and_then(|id_expr| match id_expr {
        Expr::KeyPath { path, .. } => {
            if path.len() == 1 && path[0] == "self" {
                Some(item_ident.clone())
            } else if !path.is_empty() {
                Some(format!("{item_ident}.{}", path.join(".")))
            } else {
                None
            }
        }
        _ => None,
    });

    let mut body_lines = wrap_branch_jsx(&cl.body, parent_is_hstack, &inner_ctx, hooks, indent + 2);
    if let Some(k) = key_js {
        inject_key_attr(&mut body_lines, &k);
    }

    let mut out = Vec::new();
    out.push(format!("{pad}{{{coll_js}.map({map_sig} => ("));
    out.extend(body_lines);
    out.push(format!("{pad}))}}"));
    out
}

fn unwrap_enumerated_collection(expr: &Expr) -> Option<&Expr> {
    if let Expr::Call { callee, args, .. } = expr {
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Array") && args.len() == 1 {
            return unwrap_enumerated_collection(&args[0].value);
        }
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if name == "enumerated" && args.is_empty() {
                return Some(target);
            }
        }
    }
    None
}

fn inject_key_attr(lines: &mut [String], key_js: &str) {
    let Some(first) = lines.first_mut() else {
        return;
    };
    let trimmed = first.trim_start();
    if !trimmed.starts_with('<') || trimmed.starts_with("<>") || trimmed.contains(" key=") {
        return;
    }
    let lead = first.len() - trimmed.len();
    let after_lt = &trimmed[1..];
    let tag_end = after_lt
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(after_lt.len());
    let insert_pos = lead + 1 + tag_end;
    first.insert_str(insert_pos, &format!(" key={{{key_js}}}"));
}

/// Lowers `LazyVStack`, `LazyHStack`, `LazyVGrid`, or `LazyHGrid` into JSX.
pub fn lower_lazy_stack_or_grid(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let is_horiz = matches!(fn_name, "LazyHStack" | "LazyHGrid");
    let is_grid = matches!(fn_name, "LazyVGrid" | "LazyHGrid");

    let tag = if is_grid {
        "div"
    } else if is_horiz {
        "HStack"
    } else {
        "VStack"
    };

    if is_grid {
        view_mods.inner.styles.push(("display".to_string(), "'grid'".to_string()));
        if let Some(cols_expr) =
            find_arg(args, "columns", Some(0)).or_else(|| find_arg(args, "rows", Some(0)))
        {
            if let Some(tmpl) = resolve_swiftui_grid_items(cols_expr, ctx) {
                let prop =
                    if fn_name == "LazyHGrid" { "gridTemplateRows" } else { "gridTemplateColumns" };
                view_mods.inner.styles.push((prop.to_string(), tmpl));
            }
        }
        if let Some(sp) = find_arg(args, "spacing", None) {
            view_mods.inner.styles.push(("gap".to_string(), lower_dimension_style_val(sp, ctx)));
        }
        // A `LazyVGrid` takes the width it is offered and splits it among its columns;
        // unsized, a grid of `.flexible()` columns would shrink to its content inside a
        // centered stack.
        if fn_name == "LazyVGrid"
            && !view_mods.inner.styles.iter().any(|(k, _)| k == "width" || k == "flex")
        {
            if view_mods.parent_is_hstack {
                // Beside siblings in a row it shares the row's width, as a flexible view does.
                view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
                view_mods.inner.styles.push(("minWidth".to_string(), "0".to_string()));
            } else {
                view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
            }
        }
    } else {
        if let Some(al) = find_arg(args, "alignment", None) {
            let align_opt = if is_horiz {
                lower_vertical_alignment(al)
            } else {
                lower_horizontal_alignment(al)
            };
            if let Some(ai) = align_opt {
                view_mods.inner.styles.push(("alignItems".to_string(), ai));
            }
        } else {
            view_mods.inner.styles.push(("alignItems".to_string(), "'center'".to_string()));
        }
        let gap = find_arg(args, "spacing", None)
            .map(|e| lower_dimension_style_val(e, ctx))
            .unwrap_or_else(|| "8".to_string());
        view_mods.inner.styles.push(("gap".to_string(), gap));
        if !is_horiz && !view_mods.inner.styles.iter().any(|(k, _)| k == "width" || k == "flex") {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
    }

    let mut lines = Vec::new();
    let Some(tc) = trailing_closure else {
        let open = format_opening_tag(tag, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };
    let open = format_opening_tag(tag, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(crate::lower::components::lower_stmt_list_to_jsx_with_parent(
        &tc.body,
        is_horiz && !is_grid,
        ctx,
        hooks,
        indent + 2,
    ));
    lines.push(format!("{pad}</{tag}>"));

    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn resolve_swiftui_grid_items(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    // `Array(repeating: GridItem(.flexible()), count: 3)`
    if let Expr::Call { callee, args, .. } = resolved {
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Array") && args.len() == 2 {
            let count = find_arg(args, "count", Some(1)).map(|e| ctx.lower_expr(e))?;
            return Some(format!("'repeat({count}, minmax(0, 1fr))'"));
        }
    }
    // `[GridItem(.flexible()), GridItem(.fixed(80))]` or `[GridItem(.adaptive(minimum: 140))]`
    if let Expr::ArrayLit(items, _) = resolved {
        if items.len() == 1 {
            if let Some(adap) = extract_adaptive_grid_item_min(&items[0], ctx) {
                return Some(format!("'repeat(auto-fit, minmax({adap}, 1fr))'"));
            }
        }
        let mut tracks = Vec::new();
        for it in items {
            tracks.push(lower_single_grid_item_track(it, ctx));
        }
        if !tracks.is_empty() {
            return Some(format!("'{}'", tracks.join(" ")));
        }
    }
    None
}

fn extract_adaptive_grid_item_min(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let Expr::Call { args, .. } = expr else {
        return None;
    };
    let first = args.first()?.value.clone();
    if let Expr::Call { callee, args: s_args, .. } = &first {
        let name = match callee.as_ref() {
            Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
            _ => "",
        };
        if name == "adaptive" {
            let min_e = find_arg(s_args, "minimum", Some(0))?;
            let min_s = lower_dimension_style_val(min_e, ctx);
            let clean = min_s.trim_matches('\'');
            if clean.parse::<f64>().is_ok() {
                return Some(format!("{clean}px"));
            }
            return Some(clean.to_string());
        }
    }
    None
}

fn lower_single_grid_item_track(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Call { args, .. } = expr {
        if let Some(first) = args.first() {
            if let Expr::Call { callee, args: s_args, .. } = &first.value {
                let name = match callee.as_ref() {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                    _ => "",
                };
                if name == "fixed" {
                    if let Some(w_e) = s_args.first() {
                        let w = lower_dimension_style_val(&w_e.value, ctx);
                        return format!("{}px", w.trim_matches('\''));
                    }
                }
            }
        }
    }
    "minmax(0, 1fr)".to_string()
}
