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

//! Lowers SwiftUI `Canvas { context, size in ... }` (`GraphicsContext` + `Path`
//! drawing commands), `Svg(...) { ... }` vector trees, and `Canvas(onDraw:)`
//! frame callbacks into canonical `<svg>` and `<canvas>` TSX trees.

use crate::ast::{CallArg, ClosureExpr, ClosureParam, Expr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::components::format_opening_tag;
use crate::lower::modifiers::{
    escape_jsx_double_quoted, extract_numeric_style, format_jsx_attr_val, wrap_with_outer_layers,
    LoweredViewModifiers,
};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    find_arg, lower_color_style_val, try_lower_color_expr, try_lower_color_expr_with_ctx,
};
use std::collections::BTreeMap;

/// Lowers `Svg(...) { ... }` into `<svg ...>...</svg>`.
pub fn lower_svg_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut svg_w = None;
    let mut svg_h = None;
    view_mods.inner.styles.retain(|(k, v)| {
        if k == "width" {
            svg_w = Some(v.trim_matches('\'').to_string());
            false
        } else if k == "height" {
            svg_h = Some(v.trim_matches('\'').to_string());
            false
        } else {
            true
        }
    });

    for arg in args {
        let Some(lbl) = arg.label.as_deref() else {
            continue;
        };
        view_mods.inner.attrs.push((lbl.to_string(), format_svg_attr(&arg.value, ctx)));
    }
    if let Some(w) = svg_w {
        if !view_mods.inner.attrs.iter().any(|(k, _)| k == "width") {
            view_mods.inner.attrs.push(("width".to_string(), format!("\"{w}\"")));
        }
    }
    if let Some(h) = svg_h {
        if !view_mods.inner.attrs.iter().any(|(k, _)| k == "height") {
            view_mods.inner.attrs.push(("height".to_string(), format!("\"{h}\"")));
        }
    }

    let lines = if let Some(tc) = trailing_closure {
        let mut out = Vec::new();
        out.push(format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, false)));
        out.extend(lower_svg_stmt_list(&tc.body, ctx, hooks, indent + 2));
        out.push(format!("{pad}</svg>"));
        out
    } else {
        vec![format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, true))]
    };

    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// Lowers SwiftUI `Canvas { context, size in ... }` into static/reactive `<svg>` vector elements,
/// or `Canvas(onDraw: "...")` into `<canvas ... />`.
pub fn lower_canvas_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);

    // 1. SwiftUI `Canvas { context, size in ... }` -> `<svg viewBox="0 0 W H">`!
    if let Some(tc) = trailing_closure {
        let mut pad_t = 0.0_f64;
        let mut pad_b = 0.0_f64;
        let mut pad_l = 0.0_f64;
        let mut pad_r = 0.0_f64;
        let mut extracted_padding = Vec::new();
        view_mods.inner.styles.retain(|(k, v)| {
            if k.starts_with("padding") {
                if let Ok(pv) = v.parse::<f64>() {
                    match k.as_str() {
                        "padding" => {
                            pad_t += pv;
                            pad_b += pv;
                            pad_l += pv;
                            pad_r += pv;
                        }
                        "paddingTop" | "paddingBlockStart" => pad_t += pv,
                        "paddingBottom" | "paddingBlockEnd" => pad_b += pv,
                        "paddingLeft" | "paddingInlineStart" => pad_l += pv,
                        "paddingRight" | "paddingInlineEnd" => pad_r += pv,
                        _ => {}
                    }
                }
                extracted_padding.push((k.clone(), v.clone()));
                false
            } else {
                true
            }
        });
        let w = extract_numeric_style(&view_mods.inner.styles, "width")
            .unwrap_or_else(|| (300.0 - pad_l - pad_r).max(1.0));
        let h = extract_numeric_style(&view_mods.inner.styles, "height").unwrap_or_else(|| {
            ctx.container_height.map(|ch| (ch - pad_t - pad_b).max(1.0)).unwrap_or(180.0)
        });
        if !extracted_padding.is_empty() {
            let mut pad_box = crate::lower::modifiers::LoweredModifier::default();
            pad_box.styles = extracted_padding;
            view_mods.outer_wrappers.insert(0, crate::lower::modifiers::OuterWrapper::Box(pad_box));
        }
        let vb_w = crate::expr::format_float(w);
        let vb_h = crate::expr::format_float(h);

        let mut canvas_ctx = ctx.clone();
        let ctx_param = tc
            .params
            .first()
            .and_then(|p| match p {
                ClosureParam::Single { name, .. } => Some(name.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "context".to_string());
        let size_param = tc
            .params
            .get(1)
            .and_then(|p| match p {
                ClosureParam::Single { name, .. } => Some(name.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "size".to_string());

        canvas_ctx.aliases.insert(format!("{size_param}.width"), vb_w.clone());
        canvas_ctx.aliases.insert(format!("{size_param}.height"), vb_h.clone());

        let svg_children =
            lower_graphics_context_stmts(&tc.body, &ctx_param, &canvas_ctx, indent + 2);

        view_mods.inner.attrs.push(("viewBox".to_string(), format!("\"0 0 {vb_w} {vb_h}\"")));
        view_mods.inner.attrs.push(("width".to_string(), format!("{{{vb_w}}}")));
        view_mods.inner.attrs.push(("height".to_string(), format!("{{{vb_h}}}")));

        let lines = if svg_children.is_empty() {
            vec![format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, true))]
        } else {
            let mut out = Vec::new();
            out.push(format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, false)));
            out.extend(svg_children);
            out.push(format!("{pad}</svg>"));
            out
        };
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }

    // 2. `<canvas onDraw={...} />`
    for arg in args {
        let Some(lbl) = arg.label.as_deref() else {
            continue;
        };
        if lbl == "onDraw" {
            if let Expr::StringLit(code, _) = &arg.value {
                let trimmed = code.trim();
                let fn_expr = if trimmed.starts_with("function")
                    || trimmed.starts_with('(')
                    || trimmed.contains("=>")
                {
                    trimmed.to_string()
                } else {
                    format!(
                        "(ctx: any, frame: any, state: any, props: any) => {{ const w = frame.width, h = frame.height, t = frame.t, dt = frame.dt, pointer = frame.pointer; {trimmed} }}"
                    )
                };
                view_mods.inner.attrs.push(("onDraw".to_string(), format!("{{{fn_expr}}}")));
                continue;
            }
        }
        view_mods.inner.attrs.push((lbl.to_string(), format_svg_attr(&arg.value, ctx)));
    }

    let lines = vec![format!("{pad}{}", format_opening_tag("canvas", &view_mods.inner, true))];
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

#[derive(Clone, Debug)]
enum RecordedShape {
    PathCmds(Vec<String>),
    Ellipse { x: String, y: String, w: String, h: String },
    Rect { x: String, y: String, w: String, h: String, rx: Option<String> },
}

fn lower_graphics_context_stmts(
    stmts: &[Stmt],
    ctx_param: &str,
    ctx: &ExprLowerContext,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut local_ctx = ctx.clone();
    let mut shapes: BTreeMap<String, RecordedShape> = BTreeMap::new();
    let mut out = Vec::new();
    exec_graphics_context_stmts(stmts, ctx_param, &mut local_ctx, &mut shapes, &pad, &mut out);
    out
}

fn exec_graphics_context_stmts(
    stmts: &[Stmt],
    ctx_param: &str,
    local_ctx: &mut ExprLowerContext,
    shapes: &mut BTreeMap<String, RecordedShape>,
    pad: &str,
    out: &mut Vec<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    if let Some(rec) = try_parse_shape_or_path_init(init, local_ctx) {
                        shapes.insert(prop.name.clone(), rec);
                        continue;
                    }
                    let val_js = local_ctx.lower_expr(init);
                    local_ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                    local_ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                }
            }
            Stmt::For { pattern, iterable, body, .. } => {
                if let crate::ast::ForPattern::Single(var_name) = pattern {
                    if let Some(vals) =
                        crate::expr::const_fold::eval_static_int_range_with_ctx(iterable, local_ctx)
                    {
                        if vals.len() <= 64 {
                            for v in vals {
                                let mut iter_ctx = local_ctx.clone();
                                iter_ctx.aliases.insert(var_name.clone(), v.to_string());
                                iter_ctx
                                    .expr_aliases
                                    .insert(var_name.clone(), Expr::IntLit(v, iterable.span()));
                                exec_graphics_context_stmts(
                                    body,
                                    ctx_param,
                                    &mut iter_ctx,
                                    shapes,
                                    pad,
                                    out,
                                );
                            }
                            continue;
                        }
                    }
                    if let Expr::ArrayLit(items, _) = local_ctx.resolve_expr(iterable).clone() {
                        if items.len() <= 64 {
                            for item in items {
                                let mut iter_ctx = local_ctx.clone();
                                let v_js = local_ctx.lower_expr(&item);
                                iter_ctx.aliases.insert(var_name.clone(), format!("({v_js})"));
                                iter_ctx.expr_aliases.insert(var_name.clone(), item);
                                exec_graphics_context_stmts(
                                    body,
                                    ctx_param,
                                    &mut iter_ctx,
                                    shapes,
                                    pad,
                                    out,
                                );
                            }
                            continue;
                        }
                    }
                }
            }
            Stmt::If { then_branch, else_branch, .. } => {
                exec_graphics_context_stmts(then_branch, ctx_param, local_ctx, shapes, pad, out);
                exec_graphics_context_stmts(else_branch, ctx_param, local_ctx, shapes, pad, out);
            }
            Stmt::Expr(Expr::Call { callee, args, trailing_closure, .. }) => {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    // `path.move(to:)`, `path.addLine(to:)`, `path.addQuadCurve(...)`,
                    // `path.closeSubpath()`
                    if let Expr::Ident(p_var, _) = target.as_ref() {
                        if let Some(RecordedShape::PathCmds(cmds)) = shapes.get_mut(p_var) {
                            append_path_method_cmd(name, args, local_ctx, cmds);
                            continue;
                        }
                        if p_var == ctx_param {
                            if let Some(svg_el) = lower_context_draw_call(
                                name,
                                args,
                                trailing_closure.as_deref(),
                                shapes,
                                local_ctx,
                                pad,
                            ) {
                                out.push(svg_el);
                                continue;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn try_parse_shape_or_path_init(expr: &Expr, ctx: &ExprLowerContext) -> Option<RecordedShape> {
    let Expr::Call { callee, args, trailing_closure, .. } = ctx.resolve_expr(expr) else {
        return None;
    };
    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return None;
    };
    match fn_name.as_str() {
        "Path" => {
            if let Some(tc) = trailing_closure {
                // `Path { p in p.move(to: ...); p.addLine(to: ...) }`
                let p_name = tc
                    .params
                    .first()
                    .and_then(|p| match p {
                        ClosureParam::Single { name, .. } => Some(name.as_str()),
                        _ => None,
                    })
                    .unwrap_or("p");
                let mut cmds = Vec::new();
                let mut path_ctx = ctx.clone();
                collect_path_closure_cmds(&tc.body, p_name, &mut path_ctx, &mut cmds);
                return Some(RecordedShape::PathCmds(cmds));
            }
            if let Some(rect_e) = find_arg(args, "ellipseIn", None) {
                let (x, y, w, h) = extract_cgrect_parts(rect_e, ctx)?;
                return Some(RecordedShape::Ellipse { x, y, w, h });
            }
            if let Some(rect_e) = find_arg(args, "roundedRect", None) {
                let (x, y, w, h) = extract_cgrect_parts(rect_e, ctx)?;
                let rx = find_arg(args, "cornerRadius", None).map(|e| ctx.lower_expr(e));
                return Some(RecordedShape::Rect { x, y, w, h, rx });
            }
            if args.len() == 1 {
                if let Some((x, y, w, h)) = extract_cgrect_parts(&args[0].value, ctx) {
                    return Some(RecordedShape::Rect { x, y, w, h, rx: None });
                }
            }
            Some(RecordedShape::PathCmds(Vec::new()))
        }
        other if ctx.shape_structs.contains_key(other) => {
            let shape_decl = ctx.shape_structs.get(other)?;
            let path_fn = shape_decl.methods.iter().find(|m| m.name == "path")?;
            let mut path_ctx = ctx.clone();
            let stored_props: Vec<&crate::ast::PropDecl> = shape_decl
                .properties
                .iter()
                .filter(|p| !p.is_static && p.getter.is_none())
                .collect();
            for (idx, prop) in stored_props.iter().enumerate() {
                let provided = args
                    .iter()
                    .find(|a| a.label.as_deref() == Some(prop.name.as_str()))
                    .or_else(|| args.get(idx).filter(|a| a.label.is_none()));
                if let Some(arg) = provided {
                    let val_js = ctx.lower_expr(&arg.value);
                    path_ctx.local_vars.remove(&prop.name);
                    path_ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                    path_ctx
                        .expr_aliases
                        .insert(prop.name.clone(), ctx.resolve_expr(&arg.value).clone());
                } else if let Some(def) = &prop.init {
                    let val_js = ctx.lower_expr(def);
                    path_ctx.local_vars.remove(&prop.name);
                    path_ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                    path_ctx.expr_aliases.insert(prop.name.clone(), def.clone());
                }
            }
            let rect_param = path_fn.params.first().map(|p| p.name.as_str()).unwrap_or("rect");
            path_ctx.aliases.insert(format!("{rect_param}.width"), "200".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.height"), "100".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.size.width"), "200".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.size.height"), "100".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.midX"), "100".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.midY"), "50".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.minX"), "0".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.minY"), "0".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.maxX"), "200".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.maxY"), "100".to_string());

            let p_name = path_fn
                .body
                .iter()
                .find_map(|s| match s {
                    Stmt::Prop(p) => {
                        if let Some(Expr::Call { callee, .. }) = &p.init {
                            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Path") {
                                return Some(p.name.as_str());
                            }
                        }
                        None
                    }
                    _ => None,
                })
                .unwrap_or("path");
            let mut cmds = Vec::new();
            collect_path_closure_cmds(&path_fn.body, p_name, &mut path_ctx, &mut cmds);
            Some(RecordedShape::PathCmds(cmds))
        }
        _ => None,
    }
}

fn collect_path_closure_cmds(
    stmts: &[Stmt],
    p_name: &str,
    local_ctx: &mut ExprLowerContext,
    cmds: &mut Vec<String>,
) {
    for s in stmts {
        match s {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    let val_js = local_ctx.lower_expr(init);
                    local_ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                    local_ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                }
            }
            Stmt::Expr(Expr::Call { callee: sc, args: sa, .. }) => {
                if let Expr::Member { target: st, name: mname, .. } = sc.as_ref() {
                    if matches!(st.as_ref(), Expr::Ident(id, _) if id == p_name) {
                        append_path_method_cmd(mname, sa, local_ctx, cmds);
                    }
                }
            }
            Stmt::For { pattern, iterable, body, .. } => {
                if let crate::ast::ForPattern::Single(var_name) = pattern {
                    if let Some(vals) =
                        crate::expr::const_fold::eval_static_int_range_with_ctx(iterable, local_ctx)
                    {
                        if vals.len() <= 64 {
                            for v in vals {
                                let mut iter_ctx = local_ctx.clone();
                                iter_ctx.aliases.insert(var_name.clone(), v.to_string());
                                iter_ctx
                                    .expr_aliases
                                    .insert(var_name.clone(), Expr::IntLit(v, iterable.span()));
                                collect_path_closure_cmds(body, p_name, &mut iter_ctx, cmds);
                            }
                        }
                    }
                }
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                let mut known_cond: Option<bool> = None;
                if conditions.len() == 1 {
                    if let crate::ast::ConditionItem::Bool(Expr::Binary {
                        op, left, right, ..
                    }) = &conditions[0]
                    {
                        if let (Some(l), Some(r)) = (
                            crate::expr::const_fold::eval_const_float_with_ctx(left, local_ctx),
                            crate::expr::const_fold::eval_const_float_with_ctx(right, local_ctx),
                        ) {
                            known_cond = match op {
                                crate::ast::BinOp::Eq => Some((l - r).abs() < 1e-9),
                                crate::ast::BinOp::NotEq => Some((l - r).abs() >= 1e-9),
                                crate::ast::BinOp::Lt => Some(l < r),
                                crate::ast::BinOp::LtEq => Some(l <= r),
                                crate::ast::BinOp::Gt => Some(l > r),
                                crate::ast::BinOp::GtEq => Some(l >= r),
                                _ => None,
                            };
                        }
                    }
                }
                let run_then =
                    known_cond.unwrap_or_else(|| cmds.is_empty() || else_branch.is_empty());
                if run_then {
                    collect_path_closure_cmds(then_branch, p_name, local_ctx, cmds);
                } else {
                    collect_path_closure_cmds(else_branch, p_name, local_ctx, cmds);
                }
            }
            _ => {}
        }
    }
}

fn append_path_method_cmd(
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    cmds: &mut Vec<String>,
) {
    match method {
        "move" => {
            if let Some(pt) = find_arg(args, "to", Some(0)) {
                if let Some((x, y)) = extract_cgpoint_parts(pt, ctx) {
                    cmds.push(format!("M {} {}", fmt_path_coord(&x), fmt_path_coord(&y)));
                }
            }
        }
        "addLine" => {
            if let Some(pt) = find_arg(args, "to", Some(0)) {
                if let Some((x, y)) = extract_cgpoint_parts(pt, ctx) {
                    cmds.push(format!("L {} {}", fmt_path_coord(&x), fmt_path_coord(&y)));
                }
            }
        }
        "addQuadCurve" => {
            if let (Some(to_pt), Some(ctrl_pt)) =
                (find_arg(args, "to", Some(0)), find_arg(args, "control", Some(1)))
            {
                if let (Some((tx, ty)), Some((cx, cy))) =
                    (extract_cgpoint_parts(to_pt, ctx), extract_cgpoint_parts(ctrl_pt, ctx))
                {
                    cmds.push(format!(
                        "Q {} {} {} {}",
                        fmt_path_coord(&cx),
                        fmt_path_coord(&cy),
                        fmt_path_coord(&tx),
                        fmt_path_coord(&ty)
                    ));
                }
            }
        }
        "addCurve" => {
            if let (Some(to_pt), Some(c1), Some(c2)) = (
                find_arg(args, "to", Some(0)),
                find_arg(args, "control1", Some(1)),
                find_arg(args, "control2", Some(2)),
            ) {
                if let (Some((tx, ty)), Some((c1x, c1y)), Some((c2x, c2y))) = (
                    extract_cgpoint_parts(to_pt, ctx),
                    extract_cgpoint_parts(c1, ctx),
                    extract_cgpoint_parts(c2, ctx),
                ) {
                    cmds.push(format!(
                        "C {} {} {} {} {} {}",
                        fmt_path_coord(&c1x),
                        fmt_path_coord(&c1y),
                        fmt_path_coord(&c2x),
                        fmt_path_coord(&c2y),
                        fmt_path_coord(&tx),
                        fmt_path_coord(&ty)
                    ));
                }
            }
        }
        "addArc" => {
            if let (Some(center_e), Some(radius_e)) =
                (find_arg(args, "center", Some(0)), find_arg(args, "radius", Some(1)))
            {
                if let Some((cx, cy)) = extract_cgpoint_parts(center_e, ctx) {
                    let r = ctx.lower_expr(radius_e);
                    let x_left = format!("({cx}) - ({r})");
                    let x_right = format!("({cx}) + ({r})");
                    let rc = fmt_path_coord(&r);
                    let cyc = fmt_path_coord(&cy);
                    cmds.push(format!(
                        "M {} {cyc} A {rc} {rc} 0 1 0 {} {cyc} A {rc} {rc} 0 1 0 {} {cyc}",
                        fmt_path_coord(&x_left),
                        fmt_path_coord(&x_right),
                        fmt_path_coord(&x_left)
                    ));
                }
            }
        }
        "addRect" | "addRoundedRect" => {
            if let Some(rect_e) =
                find_arg(args, "in", Some(0)).or_else(|| args.first().map(|a| &a.value))
            {
                if let Some((x, y, w, h)) = extract_cgrect_parts(rect_e, ctx) {
                    let x2 = format!("({x}) + ({w})");
                    let y2 = format!("({y}) + ({h})");
                    let xc = fmt_path_coord(&x);
                    let yc = fmt_path_coord(&y);
                    let x2c = fmt_path_coord(&x2);
                    let y2c = fmt_path_coord(&y2);
                    cmds.push(format!("M {xc} {yc} L {x2c} {yc} L {x2c} {y2c} L {xc} {y2c} Z"));
                }
            }
        }
        "closeSubpath" => cmds.push("Z".to_string()),
        _ => {}
    }
}

fn fmt_path_coord(js: &str) -> String {
    if js.parse::<f64>().is_ok() {
        js.to_string()
    } else {
        format!("${{{js}}}")
    }
}

fn split_two_path_coords(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ' ' if depth == 0 => {
                let left = s[..idx].trim();
                let right = s[idx + 1..].trim();
                if !left.is_empty() && !right.is_empty() && !right.contains(' ') || depth == 0 {
                    return Some((left, right));
                }
            }
            _ => {}
        }
    }
    None
}

fn lower_context_draw_call(
    method: &str,
    args: &[CallArg],
    _trailing_closure: Option<&ClosureExpr>,
    shapes: &BTreeMap<String, RecordedShape>,
    ctx: &ExprLowerContext,
    pad: &str,
) -> Option<String> {
    if method == "draw" {
        return lower_context_draw_text(args, ctx, pad);
    }
    if !matches!(method, "stroke" | "fill") {
        return None;
    }
    let path_expr = args.first()?.value.clone();
    let rec = match &path_expr {
        Expr::Ident(v, _) => shapes.get(v).cloned()?,
        other => try_parse_shape_or_path_init(other, ctx)?,
    };

    let with_expr = find_arg(args, "with", Some(1))?;
    let color_attr = format_shading_attr(with_expr, ctx);
    let lw = find_arg(args, "lineWidth", Some(2))
        .or_else(|| {
            find_arg(args, "style", None).and_then(|st| {
                if let Expr::Call { args: st_args, .. } = ctx.resolve_expr(st) {
                    find_arg(st_args, "lineWidth", Some(0))
                } else {
                    None
                }
            })
        })
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "1".to_string());
    let paint_attrs = if method == "stroke" {
        format!("fill=\"none\" stroke={color_attr} strokeWidth={{{lw}}}")
    } else {
        format!("fill={color_attr}")
    };

    match rec {
        RecordedShape::PathCmds(cmds) => {
            if method == "stroke" && cmds.len() == 2 {
                if let (Some(rest0), Some(rest1)) =
                    (cmds[0].strip_prefix("M "), cmds[1].strip_prefix("L "))
                {
                    if let (Some((x1, y1)), Some((x2, y2))) =
                        (split_two_path_coords(rest0), split_two_path_coords(rest1))
                    {
                        let fmt_num = |s: &str| {
                            if let Some(inner) =
                                s.strip_prefix("${").and_then(|v| v.strip_suffix('}'))
                            {
                                format!("{{{inner}}}")
                            } else {
                                format!("{{{s}}}")
                            }
                        };
                        return Some(format!(
                            "{pad}<line x1={} y1={} x2={} y2={} stroke={color_attr} strokeWidth={{{lw}}} />",
                            fmt_num(x1),
                            fmt_num(y1),
                            fmt_num(x2),
                            fmt_num(y2),
                        ));
                    }
                }
            }
            let joined = cmds.join(" ");
            let d_attr = if joined.contains("${") {
                format!("{{`{joined}`}}")
            } else {
                format!("\"{joined}\"")
            };
            Some(format!("{pad}<path d={d_attr} {paint_attrs} />"))
        }
        RecordedShape::Ellipse { x, y, w, h } => Some(format!(
            "{pad}<ellipse cx={{({x}) + ({w}) / 2}} cy={{({y}) + ({h}) / 2}} rx={{({w}) / 2}} ry={{({h}) / 2}} {paint_attrs} />"
        )),
        RecordedShape::Rect { x, y, w, h, rx } => {
            let rx_attr = rx.map(|r| format!(" rx={{{r}}}")).unwrap_or_default();
            Some(format!(
                "{pad}<rect x={{{x}}} y={{{y}}} width={{{w}}} height={{{h}}}{rx_attr} {paint_attrs} />"
            ))
        }
    }
}

/// `context.draw(Text("Q1").font(.system(size: 11)).foregroundStyle(c), at: p, anchor: .bottom)`
/// -> an SVG `<text>`. The anchor's horizontal part picks `textAnchor`; a bottom anchor puts the
/// baseline at the point, as SVG does.
fn lower_context_draw_text(args: &[CallArg], ctx: &ExprLowerContext, pad: &str) -> Option<String> {
    let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(&args.first()?.value);
    let Expr::Call { callee, args: t_args, .. } = base else {
        return None;
    };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text") {
        return None;
    }
    let content = match &t_args.first()?.value {
        Expr::StringLit(s, _) => escape_jsx_double_quoted(s),
        other => format!("{{{}}}", ctx.lower_expr(other)),
    };
    let at = find_arg(args, "at", Some(1))?;
    let (x, y) = extract_cgpoint_parts(at, ctx)?;
    let mut attrs = vec![format!("x={{{x}}}"), format!("y={{{y}}}")];
    for st in &steps {
        match st.name {
            "foregroundStyle" | "foregroundColor" => {
                if let Some(c) = st.args.first() {
                    attrs.push(format!("fill={}", format_shading_attr(&c.value, ctx)));
                }
            }
            "font" => {
                let mut styles = Vec::new();
                if let Some(f) = st.args.first() {
                    crate::lower::styles::apply_swiftui_font_expr(&f.value, ctx, &mut styles);
                }
                for (k, v) in styles {
                    attrs.push(format!("{k}={{{v}}}"));
                }
            }
            _ => {}
        }
    }
    let anchor = find_arg(args, "anchor", None).and_then(|e| match e {
        Expr::LeadingDot { name, .. } => Some(name.as_str()),
        _ => None,
    });
    let text_anchor = match anchor {
        Some(a) if a.ends_with("eading") => "start",
        Some(a) if a.ends_with("railing") => "end",
        _ => "middle",
    };
    attrs.push(format!("textAnchor=\"{text_anchor}\""));
    Some(format!("{pad}<text {}>{content}</text>", attrs.join(" ")))
}

fn format_shading_attr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let resolved = ctx.resolve_expr(expr);
    if let Some(c) = try_lower_color_expr_with_ctx(resolved, ctx) {
        return format!("\"{}\"", escape_jsx_double_quoted(&c));
    }
    if let Expr::Call { callee, args, .. } = resolved {
        let name = match callee.as_ref() {
            Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
            _ => "",
        };
        if name == "color" && !args.is_empty() {
            if let Some(c) = try_lower_color_expr_with_ctx(&args[0].value, ctx) {
                return format!("\"{}\"", escape_jsx_double_quoted(&c));
            }
            return format!("{{{}}}", lower_color_style_val(&args[0].value, ctx));
        }
        if matches!(name, "linearGradient" | "radialGradient") && !args.is_empty() {
            if let Expr::Call { args: g_args, .. } = ctx.resolve_expr(&args[0].value) {
                if let Some(Expr::ArrayLit(items, _)) =
                    find_arg(g_args, "colors", Some(0)).map(|e| ctx.resolve_expr(e))
                {
                    if let Some(first) = items.first() {
                        if let Some(c) = try_lower_color_expr_with_ctx(first, ctx) {
                            return format!("\"{}\"", escape_jsx_double_quoted(&c));
                        }
                        return format!("{{{}}}", lower_color_style_val(first, ctx));
                    }
                }
            }
            return "\"#3b82f6\"".to_string();
        }
    }
    format!("{{{}}}", lower_color_style_val(resolved, ctx))
}

fn extract_cgpoint_parts(expr: &Expr, ctx: &ExprLowerContext) -> Option<(String, String)> {
    let expr = ctx.resolve_expr(expr);
    if let Expr::LeadingDot { name, .. } = expr {
        if name == "zero" {
            return Some(("0".to_string(), "0".to_string()));
        }
    }
    let Expr::Call { callee, args, .. } = expr else {
        return None;
    };
    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CGPoint") {
        let x = find_arg(args, "x", Some(0)).map(|e| ctx.lower_expr(e))?;
        let y = find_arg(args, "y", Some(1)).map(|e| ctx.lower_expr(e))?;
        return Some((x, y));
    }
    None
}

fn extract_cgrect_parts(
    expr: &Expr,
    ctx: &ExprLowerContext,
) -> Option<(String, String, String, String)> {
    let expr = ctx.resolve_expr(expr);
    let Expr::Call { callee, args, .. } = expr else {
        return None;
    };
    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CGRect") {
        let x = find_arg(args, "x", Some(0))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "0".to_string());
        let y = find_arg(args, "y", Some(1))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "0".to_string());
        let w = find_arg(args, "width", Some(2)).map(|e| ctx.lower_expr(e))?;
        let h = find_arg(args, "height", Some(3)).map(|e| ctx.lower_expr(e))?;
        return Some((x, y, w, h));
    }
    None
}

/// Lowers `Path { path in ... }.stroke(...)` or `.fill(...)` used directly as a SwiftUI `View` into
/// `<svg viewBox="0 0 W H"><path ... /></svg>`.
pub fn lower_path_view_call(
    base_expr: &Expr,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let w = extract_numeric_style(&view_mods.inner.styles, "width").unwrap_or(200.0);
    let h = extract_numeric_style(&view_mods.inner.styles, "height").unwrap_or(100.0);
    let vb_w = crate::expr::format_float(w);
    let vb_h = crate::expr::format_float(h);

    let mut stroke_color: Option<String> = None;
    let mut stroke_width: Option<String> = None;
    let mut fill_color: Option<String> = None;
    view_mods.inner.styles.retain(|(k, v)| match k.as_str() {
        "borderColor" => {
            stroke_color = Some(v.trim_matches('\'').to_string());
            false
        }
        "borderWidth" => {
            stroke_width = Some(v.clone());
            false
        }
        "borderStyle" => false,
        "backgroundColor" => {
            fill_color = Some(v.trim_matches('\'').to_string());
            false
        }
        _ => true,
    });

    view_mods.inner.attrs.push(("viewBox".to_string(), format!("\"0 0 {vb_w} {vb_h}\"")));
    view_mods.inner.attrs.push(("width".to_string(), format!("{{{vb_w}}}")));
    view_mods.inner.attrs.push(("height".to_string(), format!("{{{vb_h}}}")));

    let paint_attrs = if let Some(sc) = stroke_color {
        let sw = stroke_width.unwrap_or_else(|| "2".to_string());
        let stroke_attr =
            if sc.starts_with('(') { format!("{{{sc}}}") } else { format!("\"{sc}\"") };
        format!("fill=\"none\" stroke={stroke_attr} strokeWidth={{{sw}}}")
    } else if let Some(fc) = fill_color {
        let fill_attr = if fc.starts_with('(') { format!("{{{fc}}}") } else { format!("\"{fc}\"") };
        format!("fill={fill_attr}")
    } else {
        "fill=\"currentColor\"".to_string()
    };

    let mut svg_children = Vec::new();
    if let Some(RecordedShape::PathCmds(cmds)) = try_parse_shape_or_path_init(base_expr, ctx) {
        if !cmds.is_empty() {
            let joined = cmds.join(" ");
            let d_attr = if joined.contains("${") {
                format!("{{`{joined}`}}")
            } else {
                format!("\"{joined}\"")
            };
            svg_children.push(format!("{pad}  <path d={d_attr} {paint_attrs} />"));
        }
    }

    let lines = if svg_children.is_empty() {
        vec![format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, true))]
    } else {
        let mut out = Vec::new();
        out.push(format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, false)));
        out.extend(svg_children);
        out.push(format!("{pad}</svg>"));
        out
    };
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_svg_stmt_list(
    stmts: &[Stmt],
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
                    let val_js = local_ctx.lower_expr(init);
                    local_ctx.aliases.insert(prop.name.clone(), val_js);
                }
            }
            Stmt::Expr(Expr::Call { callee, args, trailing_closure, .. }) => {
                if let Expr::Ident(fn_name, _) = callee.as_ref() {
                    out.extend(lower_svg_element(
                        fn_name,
                        args,
                        trailing_closure.as_deref(),
                        &local_ctx,
                        hooks,
                        indent,
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

fn lower_svg_element(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let svg_tag = match fn_name {
        "Line" | "SvgLine" => "line",
        "Rect" | "SvgRect" => "rect",
        "Circle" | "SvgCircle" => "circle",
        "Ellipse" | "SvgEllipse" => "ellipse",
        "Path" | "SvgPath" => "path",
        "Polygon" | "SvgPolygon" => "polygon",
        "Polyline" | "SvgPolyline" => "polyline",
        "Text" | "SvgText" => "text",
        "Group" | "SvgGroup" | "G" => "g",
        "Defs" | "SvgDefs" => "defs",
        "LinearGradient" | "SvgLinearGradient" => "linearGradient",
        "RadialGradient" | "SvgRadialGradient" => "radialGradient",
        "Stop" | "SvgStop" => "stop",
        "Animate" | "SvgAnimate" => "animate",
        "AnimateTransform" | "SvgAnimateTransform" => "animateTransform",
        _ => return Vec::new(),
    };

    let mut attrs = Vec::new();
    let mut text_content: Option<String> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name =
            arg.label.as_deref().unwrap_or(if svg_tag == "text" && idx == 0 { "text" } else { "" });
        if name.is_empty() {
            continue;
        }
        if svg_tag == "text" && (name == "text" || name == "content") {
            text_content = Some(match &arg.value {
                Expr::StringLit(s, _) => escape_jsx_double_quoted(s),
                other => format!("{{{}}}", ctx.lower_expr(other)),
            });
            continue;
        }
        attrs.push(format!("{name}={}", format_svg_attr(&arg.value, ctx)));
    }

    let attr_str = if attrs.is_empty() { String::new() } else { format!(" {}", attrs.join(" ")) };
    if let Some(txt) = text_content {
        return vec![format!("{pad}<{svg_tag}{attr_str}>{txt}</{svg_tag}>")];
    }
    if let Some(tc) = trailing_closure {
        let mut out = Vec::new();
        out.push(format!("{pad}<{svg_tag}{attr_str}>"));
        out.extend(lower_svg_stmt_list(&tc.body, ctx, hooks, indent + 2));
        out.push(format!("{pad}</{svg_tag}>"));
        return out;
    }
    vec![format!("{pad}<{svg_tag}{attr_str} />")]
}

fn format_svg_attr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(c) = try_lower_color_expr(expr) {
        return format!("\"{}\"", escape_jsx_double_quoted(&c));
    }
    format_jsx_attr_val(expr, ctx)
}
