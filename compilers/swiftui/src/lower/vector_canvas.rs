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
//! drawing commands), Aether `Svg(...) { SvgCircle(...) ... }` vector trees, and
//! Aether `ScriptCanvas(onDraw:)` JavaScript frame callbacks (also accepted as the legacy
//! `Canvas(onDraw:)`) into canonical `<svg>` and `<canvas>` TSX trees.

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
/// or `ScriptCanvas(onDraw: "...")` (legacy `Canvas(onDraw:)`) into `<canvas ... />`.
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
    try_parse_shape_or_path_init_with_size(expr, ctx, 200.0, 100.0)
}

fn try_parse_shape_or_path_init_with_size(
    expr: &Expr,
    ctx: &ExprLowerContext,
    shape_w: f64,
    shape_h: f64,
) -> Option<RecordedShape> {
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
            let w_s = crate::expr::format_float(shape_w);
            let h_s = crate::expr::format_float(shape_h);
            let mid_x_s = crate::expr::format_float(shape_w / 2.0);
            let mid_y_s = crate::expr::format_float(shape_h / 2.0);
            path_ctx.aliases.insert(format!("{rect_param}.width"), w_s.clone());
            path_ctx.aliases.insert(format!("{rect_param}.height"), h_s.clone());
            path_ctx.aliases.insert(format!("{rect_param}.size.width"), w_s.clone());
            path_ctx.aliases.insert(format!("{rect_param}.size.height"), h_s.clone());
            path_ctx.aliases.insert(format!("{rect_param}.midX"), mid_x_s);
            path_ctx.aliases.insert(format!("{rect_param}.midY"), mid_y_s);
            path_ctx.aliases.insert(format!("{rect_param}.minX"), "0".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.minY"), "0".to_string());
            path_ctx.aliases.insert(format!("{rect_param}.maxX"), w_s);
            path_ctx.aliases.insert(format!("{rect_param}.maxY"), h_s);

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
    crate::lower::views::clamp_greedy_view_to_finite_max(&mut view_mods.inner.styles);
    let explicit_w = extract_numeric_style(&view_mods.inner.styles, "width");
    let explicit_h = extract_numeric_style(&view_mods.inner.styles, "height");
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "height") {
        if view_mods.parent_is_hstack && explicit_w.is_some() {
            if let Some(outer_box) = view_mods.outer_wrappers.iter_mut().find_map(|w| match w {
                crate::lower::modifiers::OuterWrapper::Box(m) => Some(m),
                _ => None,
            }) {
                outer_box.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
                outer_box.styles.push(("display".to_string(), "'flex'".to_string()));
                outer_box.styles.push(("flexDirection".to_string(), "'column'".to_string()));
                view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
            } else {
                view_mods.inner.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
            }
        } else {
            view_mods.inner.styles.push(("height".to_string(), "'100%'".to_string()));
        }
    }

    let is_custom_shape = matches!(
        ctx.resolve_expr(base_expr),
        Expr::Call { callee, .. }
            if matches!(callee.as_ref(), Expr::Ident(n, _) if ctx.shape_structs.contains_key(n))
    );
    let shape_w = explicit_w.unwrap_or(200.0);
    let shape_h = explicit_h.unwrap_or(100.0);

    let mut stroke_color: Option<String> = None;
    let mut stroke_width: Option<String> = None;
    let mut fill_color: Option<String> = None;
    let mut fg_color: Option<String> = None;
    view_mods.inner.styles.retain(|(k, v)| match k.as_str() {
        "borderColor" => {
            stroke_color = Some(v.clone());
            false
        }
        "borderWidth" => {
            stroke_width = Some(v.clone());
            false
        }
        "borderStyle" => false,
        "backgroundColor" => {
            fill_color = Some(v.clone());
            false
        }
        "color" => {
            fg_color = Some(v.clone());
            false
        }
        _ => true,
    });
    if fill_color.is_none() && stroke_color.is_none() {
        fill_color = fg_color;
    }

    if is_custom_shape {
        let vb_w = crate::expr::format_float(shape_w);
        let vb_h = crate::expr::format_float(shape_h);
        view_mods.inner.attrs.push(("viewBox".to_string(), format!("\"0 0 {vb_w} {vb_h}\"")));
        if (explicit_w.is_none() || explicit_h.is_none())
            && !view_mods.inner.attrs.iter().any(|(k, _)| k == "preserveAspectRatio")
        {
            view_mods.inner.attrs.push(("preserveAspectRatio".to_string(), "\"none\"".to_string()));
        }
    } else if let (Some(w), Some(h)) = (explicit_w, explicit_h) {
        let vb_w = crate::expr::format_float(w);
        let vb_h = crate::expr::format_float(h);
        view_mods.inner.attrs.push(("viewBox".to_string(), format!("\"0 0 {vb_w} {vb_h}\"")));
    }
    if let Some(w) = explicit_w {
        let vb_w = crate::expr::format_float(w);
        view_mods.inner.attrs.push(("width".to_string(), format!("{{{vb_w}}}")));
    }
    if let Some(h) = explicit_h {
        let vb_h = crate::expr::format_float(h);
        view_mods.inner.attrs.push(("height".to_string(), format!("{{{vb_h}}}")));
    }

    let fmt_style_color_attr = |raw: &str| {
        let is_plain_literal = raw.len() >= 2
            && raw.starts_with('\'')
            && raw.ends_with('\'')
            && !raw[1..raw.len() - 1].contains('\'');
        if is_plain_literal {
            format!("\"{}\"", &raw[1..raw.len() - 1])
        } else {
            format!("{{{raw}}}")
        }
    };
    let paint_attrs = match (&stroke_color, &fill_color) {
        (Some(sc), Some(fc)) => {
            let sw = stroke_width.unwrap_or_else(|| "2".to_string());
            format!(
                "fill={} stroke={} strokeWidth={{{sw}}}",
                fmt_style_color_attr(fc),
                fmt_style_color_attr(sc)
            )
        }
        (Some(sc), None) => {
            let sw = stroke_width.unwrap_or_else(|| "2".to_string());
            format!("fill=\"none\" stroke={} strokeWidth={{{sw}}}", fmt_style_color_attr(sc))
        }
        (None, Some(fc)) => format!("fill={}", fmt_style_color_attr(fc)),
        (None, None) => "fill=\"currentColor\"".to_string(),
    };

    let mut svg_children = Vec::new();
    if let Some(rec) = try_parse_shape_or_path_init_with_size(base_expr, ctx, shape_w, shape_h) {
        match rec {
            RecordedShape::PathCmds(cmds) if !cmds.is_empty() => {
                let joined = cmds.join(" ");
                let d_attr = if joined.contains("${") {
                    format!("{{`{joined}`}}")
                } else {
                    format!("\"{joined}\"")
                };
                svg_children.push(format!("{pad}  <path d={d_attr} {paint_attrs} />"));
            }
            RecordedShape::Ellipse { x, y, w, h } => {
                svg_children.push(format!(
                    "{pad}  <ellipse cx={{({x}) + ({w}) / 2}} cy={{({y}) + ({h}) / 2}} rx={{({w}) / 2}} ry={{({h}) / 2}} {paint_attrs} />"
                ));
            }
            RecordedShape::Rect { x, y, w, h, rx } => {
                let rx_attr = rx.map(|r| format!(" rx={{{r}}}")).unwrap_or_default();
                svg_children.push(format!(
                    "{pad}  <rect x={{{x}}} y={{{y}}} width={{{w}}} height={{{h}}}{rx_attr} {paint_attrs} />"
                ));
            }
            RecordedShape::PathCmds(_) => {}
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

/// Lowers SwiftUI's animated canvas, `TimelineView(.animation) { timeline in Canvas { context,
/// size in ... } }`, where `timeline.date.timeIntervalSinceReferenceDate` (or
/// `timeIntervalSince1970`) is the clock, in seconds.
///
/// A drawing that repeats with a period the compiler can read (`t.truncatingRemainder(dividingBy:
/// p)`, or `sin` / `cos` of `k * t`) and fills or strokes ellipses and rectangles becomes an
/// `<svg>` whose time-varying attributes are `<animate>` keyframes sampled over one period, as
/// Compose's `rememberInfiniteTransition` driving a `Canvas` does. Any other drawing becomes
/// `<canvas animate onDraw={...}>`, the `GraphicsContext` calls as Canvas 2D calls run every
/// frame. `None` when the timeline's content is not a single `Canvas { context, size in ... }`.
pub fn lower_timeline_canvas(
    timeline_tc: &ClosureExpr,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    let [Stmt::Expr(content)] = timeline_tc.body.as_slice() else { return None };
    let (base, _) = crate::lower::modifiers::split_view_and_modifiers(content);
    let Expr::Call { callee, trailing_closure: Some(canvas_tc), .. } = base else { return None };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Canvas") {
        return None;
    }
    let param_name = |params: &[ClosureParam], idx: usize, default: &str| {
        params
            .get(idx)
            .and_then(|p| match p {
                ClosureParam::Single { name, .. } => Some(name.clone()),
                _ => None,
            })
            .unwrap_or_else(|| default.to_string())
    };
    let timeline = param_name(&timeline_tc.params, 0, "timeline");
    let ctx_param = param_name(&canvas_tc.params, 0, "context");
    let size_param = param_name(&canvas_tc.params, 1, "size");

    if let Some(lines) = lower_timeline_canvas_to_svg(
        canvas_tc,
        &timeline,
        &ctx_param,
        view_mods.clone(),
        ctx,
        hooks,
        indent,
    ) {
        return Some(lines);
    }

    let mut draw_ctx = ctx.clone();
    for clock in ["timeIntervalSinceReferenceDate", "timeIntervalSince1970"] {
        draw_ctx.aliases.insert(format!("{timeline}.date.{clock}"), "t".to_string());
    }
    draw_ctx.aliases.insert(format!("{size_param}.width"), "w".to_string());
    draw_ctx.aliases.insert(format!("{size_param}.height"), "h".to_string());
    let mut body = vec![
        "const w = frame.width, h = frame.height, t = frame.t;".to_string(),
        "ctx.clearRect(0, 0, w, h);".to_string(),
    ];
    let mut shapes: BTreeMap<String, RecordedShape> = BTreeMap::new();
    exec_graphics_context_js(&canvas_tc.body, &ctx_param, &mut draw_ctx, &mut shapes, &mut body);

    for key in ["width", "height"] {
        if let Some(v) = extract_numeric_style(&view_mods.inner.styles, key) {
            view_mods
                .inner
                .attrs
                .push((key.to_string(), format!("{{{}}}", crate::expr::format_float(v))));
        }
    }
    view_mods.inner.attrs.push(("animate".to_string(), "{true}".to_string()));
    view_mods.inner.attrs.push((
        "onDraw".to_string(),
        format!("{{(ctx: any, frame: any, state: any, props: any) => {{ {} }}}}", body.join(" ")),
    ));
    let pad = " ".repeat(indent);
    let lines = vec![format!("{pad}{}", format_opening_tag("canvas", &view_mods.inner, true))];
    Some(wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent))
}

/// [`exec_graphics_context_stmts`] for a frame callback: the same shapes and paints, as Canvas 2D
/// calls on `ctx`.
fn exec_graphics_context_js(
    stmts: &[Stmt],
    ctx_param: &str,
    local_ctx: &mut ExprLowerContext,
    shapes: &mut BTreeMap<String, RecordedShape>,
    out: &mut Vec<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                let Some(init) = &prop.init else { continue };
                if let Some(rec) = try_parse_shape_or_path_init(init, local_ctx) {
                    shapes.insert(prop.name.clone(), rec);
                    continue;
                }
                let val_js = local_ctx.lower_expr(init);
                out.push(format!("const {} = {val_js};", prop.name));
                local_ctx.aliases.insert(prop.name.clone(), prop.name.clone());
                local_ctx.local_vars.insert(prop.name.clone());
            }
            Stmt::If { conditions, then_branch, else_branch, .. } => {
                let cond_js = local_ctx.lower_conditions(conditions);
                let mut then_ctx = local_ctx.clone();
                let mut then_out = Vec::new();
                exec_graphics_context_js(
                    then_branch,
                    ctx_param,
                    &mut then_ctx,
                    shapes,
                    &mut then_out,
                );
                let mut else_ctx = local_ctx.clone();
                let mut else_out = Vec::new();
                exec_graphics_context_js(
                    else_branch,
                    ctx_param,
                    &mut else_ctx,
                    shapes,
                    &mut else_out,
                );
                out.push(format!("if ({cond_js}) {{ {} }}", then_out.join(" ")));
                if !else_out.is_empty() {
                    out.push(format!("else {{ {} }}", else_out.join(" ")));
                }
            }
            Stmt::Expr(Expr::Call { callee, args, .. }) => {
                let Expr::Member { target, name, .. } = callee.as_ref() else { continue };
                let Expr::Ident(p_var, _) = target.as_ref() else { continue };
                if let Some(RecordedShape::PathCmds(cmds)) = shapes.get_mut(p_var) {
                    append_path_method_cmd(name, args, local_ctx, cmds);
                    continue;
                }
                if p_var == ctx_param && matches!(name.as_str(), "fill" | "stroke") {
                    if let Some(js) = lower_context_paint_js(name, args, shapes, local_ctx) {
                        out.push(js);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `context.fill(shape, with: .color(c))` / `context.stroke(shape, with:, lineWidth:)` as Canvas
/// 2D calls.
fn lower_context_paint_js(
    method: &str,
    args: &[CallArg],
    shapes: &BTreeMap<String, RecordedShape>,
    ctx: &ExprLowerContext,
) -> Option<String> {
    let rec = match &args.first()?.value {
        Expr::Ident(v, _) => shapes.get(v).cloned()?,
        other => try_parse_shape_or_path_init(other, ctx)?,
    };
    let with_expr = find_arg(args, "with", Some(1))?;
    let attr = format_shading_attr(with_expr, ctx);
    let color_js = match attr.strip_prefix('{').and_then(|a| a.strip_suffix('}')) {
        Some(expr) => expr.to_string(),
        None => format!("'{}'", attr.trim_matches('"').replace("&quot;", "\\\"")),
    };
    let mut js = vec!["ctx.beginPath();".to_string()];
    match rec {
        RecordedShape::Ellipse { x, y, w, h } => js.push(format!(
            "ctx.ellipse(({x}) + ({w}) / 2, ({y}) + ({h}) / 2, ({w}) / 2, ({h}) / 2, 0, 0, Math.PI * 2);"
        )),
        RecordedShape::Rect { x, y, w, h, rx: Some(r) } => {
            js.push(format!("ctx.roundRect({x}, {y}, {w}, {h}, {r});"))
        }
        RecordedShape::Rect { x, y, w, h, rx: None } => {
            js.push(format!("ctx.rect({x}, {y}, {w}, {h});"))
        }
        RecordedShape::PathCmds(cmds) => js.extend(path_cmds_to_canvas_js(&cmds)?),
    }
    if method == "stroke" {
        let lw = find_arg(args, "lineWidth", Some(2))
            .map(|e| ctx.lower_expr(e))
            .unwrap_or_else(|| "1".to_string());
        js.push(format!("ctx.strokeStyle = {color_js}; ctx.lineWidth = {lw}; ctx.stroke();"));
    } else {
        js.push(format!("ctx.fillStyle = {color_js}; ctx.fill();"));
    }
    Some(js.join(" "))
}

/// SVG path commands (`M x y`, `L x y`, `Q cx cy x y`, `C ...`, `Z`; an operand is a number or a
/// `${js}` placeholder) as Canvas 2D path calls; `None` for any other command.
fn path_cmds_to_canvas_js(cmds: &[String]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for cmd in cmds {
        let mut tokens: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut depth = 0usize;
        for ch in cmd.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    cur.push(ch);
                }
                '}' => {
                    depth = depth.saturating_sub(1);
                    cur.push(ch);
                }
                ' ' | ',' if depth == 0 => {
                    if !cur.is_empty() {
                        tokens.push(std::mem::take(&mut cur));
                    }
                }
                _ => cur.push(ch),
            }
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }
        let (op, operands) = tokens.split_first()?;
        let vals: Vec<String> = operands
            .iter()
            .map(|t| {
                t.strip_prefix("${").and_then(|v| v.strip_suffix('}')).unwrap_or(t).to_string()
            })
            .collect();
        let call = match (op.as_str(), vals.len()) {
            ("M", 2) => "moveTo",
            ("L", 2) => "lineTo",
            ("Q", 4) => "quadraticCurveTo",
            ("C", 6) => "bezierCurveTo",
            ("Z", 0) => "closePath",
            _ => return None,
        };
        out.push(format!("ctx.{call}({});", vals.join(", ")));
    }
    Some(out)
}

/// A time-sampled attribute of an animated canvas shape: one value per sample.
type Samples = Vec<f64>;

/// [`lower_timeline_canvas`]'s `<svg>` + `<animate>` form; `None` when the drawing does not fit it.
fn lower_timeline_canvas_to_svg(
    canvas_tc: &ClosureExpr,
    timeline: &str,
    ctx_param: &str,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    // The drawing: `let` bindings, then `context.fill` / `context.stroke` of shapes.
    let mut lets: BTreeMap<String, Expr> = BTreeMap::new();
    let mut paints: Vec<(&str, &[CallArg])> = Vec::new();
    for stmt in &canvas_tc.body {
        match stmt {
            Stmt::Prop(prop) => {
                lets.insert(prop.name.clone(), prop.init.clone()?);
            }
            Stmt::Expr(Expr::Call { callee, args, .. }) => {
                let Expr::Member { target, name, .. } = callee.as_ref() else { return None };
                if !matches!(target.as_ref(), Expr::Ident(n, _) if n == ctx_param)
                    || !matches!(name.as_str(), "fill" | "stroke")
                {
                    return None;
                }
                paints.push((name.as_str(), args.as_slice()));
            }
            _ => return None,
        }
    }
    if paints.is_empty() {
        return None;
    }
    let clock = TimeClock { timeline, lets: &lets, ctx };
    let period = lets
        .values()
        .chain(paints.iter().flat_map(|(_, a)| a.iter().map(|a| &a.value)))
        .find_map(|e| clock.period(e))?;
    let attr_exprs: Vec<_> = paints
        .iter()
        .map(|(method, args)| {
            let rect_call = |e: &Expr| -> Option<(String, Vec<Expr>, Option<Expr>)> {
                let Expr::Call { callee, args: p_args, .. } = clock.resolve(e) else { return None };
                if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Path") {
                    return None;
                }
                let (kind, rect) = if let Some(r) = find_arg(p_args, "ellipseIn", None) {
                    ("ellipse", r)
                } else if let Some(r) = find_arg(p_args, "roundedRect", None) {
                    ("rect", r)
                } else if let [only] = p_args.as_slice() {
                    ("rect", &only.value)
                } else {
                    return None;
                };
                let Expr::Call { callee: rc, args: r_args, .. } = clock.resolve(rect) else {
                    return None;
                };
                if !matches!(rc.as_ref(), Expr::Ident(n, _) if n == "CGRect") {
                    return None;
                }
                let parts = ["x", "y", "width", "height"]
                    .iter()
                    .map(|k| find_arg(r_args, k, None).cloned())
                    .collect::<Option<Vec<_>>>()?;
                let radius = find_arg(p_args, "cornerRadius", None).cloned();
                Some((kind.to_string(), parts, radius))
            };
            let (kind, parts, radius) = rect_call(&args.first()?.value)?;
            Some((*method, args, kind, parts, radius))
        })
        .collect::<Option<Vec<_>>>()?;

    // Sample every attribute over one period, doubling the samples until straight lines between
    // them match the curve (to 0.01) at four points between each pair.
    let sample_all = |n: usize| -> Option<Vec<Vec<Samples>>> {
        attr_exprs
            .iter()
            .map(|(_, _, _, parts, radius)| {
                parts
                    .iter()
                    .chain(radius.iter())
                    .map(|e| (0..=n).map(|i| clock.eval(e, period * i as f64 / n as f64)).collect())
                    .collect()
            })
            .collect()
    };
    let mut n = 2;
    let samples = loop {
        let coarse = sample_all(n)?;
        let fine = sample_all(n * 4)?;
        let fits = coarse.iter().zip(&fine).all(|(c_shape, f_shape)| {
            c_shape.iter().zip(f_shape).all(|(c, f)| {
                (0..=n * 4).all(|j| {
                    let pos = j as f64 / 4.0;
                    let i = (pos.floor() as usize).min(n - 1);
                    let frac = pos - i as f64;
                    (c[i] + (c[i + 1] - c[i]) * frac - f[j]).abs() < 0.01
                })
            })
        });
        if fits {
            break coarse;
        }
        if n >= 64 {
            return None;
        }
        n *= 2;
    };

    let dur = format!("{}s", crate::expr::format_float(period));
    let pad = " ".repeat(indent);
    let mut children = Vec::new();
    for ((method, args, kind, _, _), s) in attr_exprs.iter().zip(&samples) {
        let (x, y, w, h) = (&s[0], &s[1], &s[2], &s[3]);
        let attrs: Vec<(&str, Samples)> = if kind == "ellipse" {
            let cx = x.iter().zip(w).map(|(x, w)| x + w / 2.0).collect();
            let cy = y.iter().zip(h).map(|(y, h)| y + h / 2.0).collect();
            let rx: Samples = w.iter().map(|w| w / 2.0).collect();
            let ry: Samples = h.iter().map(|h| h / 2.0).collect();
            if rx.iter().zip(&ry).all(|(a, b)| (a - b).abs() < 1e-9) {
                vec![("cx", cx), ("cy", cy), ("r", rx)]
            } else {
                vec![("cx", cx), ("cy", cy), ("rx", rx), ("ry", ry)]
            }
        } else {
            let mut v = vec![
                ("x", x.clone()),
                ("y", y.clone()),
                ("width", w.clone()),
                ("height", h.clone()),
            ];
            if let Some(r) = s.get(4) {
                v.push(("rx", r.clone()));
            }
            v
        };
        let tag = match (kind.as_str(), attrs.iter().any(|(k, _)| *k == "r")) {
            ("ellipse", true) => "circle",
            ("ellipse", false) => "ellipse",
            _ => "rect",
        };
        let color = format_shading_attr(find_arg(args, "with", Some(1))?, ctx);
        let paint = if *method == "stroke" {
            let lw = find_arg(args, "lineWidth", Some(2))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "1".to_string());
            format!("fill=\"none\" stroke={color} strokeWidth={{{lw}}}")
        } else {
            format!("fill={color}")
        };
        let fmt = |v: f64| crate::expr::format_float((v * 1000.0).round() / 1000.0);
        let statics: Vec<String> =
            attrs.iter().map(|(k, v)| format!("{k}={{{}}}", fmt(v[0]))).collect();
        let animated: Vec<String> = attrs
            .iter()
            .filter(|(_, v)| v.iter().any(|x| (x - v[0]).abs() > 1e-9))
            .map(|(k, v)| {
                let values: Vec<String> = v.iter().map(|x| fmt(*x)).collect();
                format!(
                    "{pad}    <animate attributeName=\"{k}\" values=\"{}\" dur=\"{dur}\" repeatCount=\"indefinite\" />",
                    values.join(";")
                )
            })
            .collect();
        let open = format!("{pad}  <{tag} {} {paint}", statics.join(" "));
        if animated.is_empty() {
            children.push(format!("{open} />"));
        } else {
            children.push(format!("{open}>"));
            children.extend(animated);
            children.push(format!("{pad}  </{tag}>"));
        }
    }

    let w = extract_numeric_style(&view_mods.inner.styles, "width");
    let h = extract_numeric_style(&view_mods.inner.styles, "height");
    // As an unframed `Canvas`: 300 wide, its container's height (else 180) tall.
    let (vb_w, vb_h) = (w.unwrap_or(300.0), h.or(ctx.container_height).unwrap_or(180.0));
    view_mods.inner.attrs.push((
        "viewBox".to_string(),
        format!("\"0 0 {} {}\"", crate::expr::format_float(vb_w), crate::expr::format_float(vb_h)),
    ));
    view_mods.inner.attrs.push(("width".to_string(), "\"100%\"".to_string()));
    view_mods.inner.attrs.push(("height".to_string(), "\"100%\"".to_string()));
    let mut lines = vec![format!("{pad}{}", format_opening_tag("svg", &view_mods.inner, false))];
    lines.extend(children);
    lines.push(format!("{pad}</svg>"));
    Some(wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent))
}

/// Evaluates a canvas drawing's numbers at a time `t` (seconds) on the timeline's clock.
struct TimeClock<'a> {
    timeline: &'a str,
    lets: &'a BTreeMap<String, Expr>,
    ctx: &'a ExprLowerContext,
}

impl TimeClock<'_> {
    fn resolve<'e>(&'e self, e: &'e Expr) -> &'e Expr {
        match e {
            Expr::Ident(n, _) => self.lets.get(n).map(|l| self.resolve(l)).unwrap_or(e),
            Expr::Tuple(items, _) if items.len() == 1 && items[0].0.is_none() => {
                self.resolve(&items[0].1)
            }
            _ => e,
        }
    }

    /// Whether `e` is the clock (`timeline.date.timeIntervalSinceReferenceDate`).
    fn is_clock(&self, e: &Expr) -> bool {
        let Expr::Member { target, name, .. } = self.resolve(e) else { return false };
        if !matches!(name.as_str(), "timeIntervalSinceReferenceDate" | "timeIntervalSince1970") {
            return false;
        }
        let Expr::Member { target: root, name: date, .. } = target.as_ref() else { return false };
        date == "date" && matches!(root.as_ref(), Expr::Ident(n, _) if n == self.timeline)
    }

    fn depends_on_clock(&self, e: &Expr) -> bool {
        if self.is_clock(e) {
            return true;
        }
        match self.resolve(e) {
            Expr::Unary { expr, .. } => self.depends_on_clock(expr),
            Expr::Binary { left, right, .. } => {
                self.depends_on_clock(left) || self.depends_on_clock(right)
            }
            Expr::Call { callee, args, .. } => {
                self.depends_on_clock(callee)
                    || args.iter().any(|a| self.depends_on_clock(&a.value))
            }
            Expr::Member { target, .. } => self.depends_on_clock(target),
            _ => false,
        }
    }

    /// The period, in seconds, of a repeating clock expression inside `e`:
    /// `<clock expr>.truncatingRemainder(dividingBy: p)` is `p`, `sin` / `cos` of `k * t` is
    /// `2 * pi / k`.
    fn period(&self, e: &Expr) -> Option<f64> {
        match self.resolve(e) {
            Expr::Call { callee, args, .. } => {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    if name == "truncatingRemainder" && self.depends_on_clock(target) {
                        let p =
                            self.eval_static(&find_arg(args, "dividingBy", Some(0))?.clone())?;
                        return (p > 0.0).then_some(p);
                    }
                }
                if let (Expr::Ident(f, _), [arg]) = (callee.as_ref(), args.as_slice()) {
                    if matches!(f.as_str(), "sin" | "cos") && self.depends_on_clock(&arg.value) {
                        // `k * t`: the slope of the argument.
                        let k = (self.eval(&arg.value, 1.0)? - self.eval(&arg.value, 0.0)?).abs();
                        if k > 0.0 {
                            return Some(2.0 * std::f64::consts::PI / k);
                        }
                    }
                }
                std::iter::once(callee.as_ref())
                    .chain(args.iter().map(|a| &a.value))
                    .find_map(|c| self.period(c))
            }
            Expr::Unary { expr, .. } => self.period(expr),
            Expr::Binary { left, right, .. } => self.period(left).or_else(|| self.period(right)),
            _ => None,
        }
    }

    fn eval_static(&self, e: &Expr) -> Option<f64> {
        (!self.depends_on_clock(e)).then(|| self.eval(e, 0.0)).flatten()
    }

    fn eval(&self, e: &Expr, t: f64) -> Option<f64> {
        if self.is_clock(e) {
            return Some(t);
        }
        let e = self.resolve(e);
        match e {
            Expr::Unary { op: crate::ast::UnaryOp::Neg, expr, .. } => {
                self.eval(expr, t).map(|v| -v)
            }
            Expr::Binary { op, left, right, .. } => {
                let (l, r) = (self.eval(left, t)?, self.eval(right, t)?);
                match op {
                    crate::ast::BinOp::Add => Some(l + r),
                    crate::ast::BinOp::Sub => Some(l - r),
                    crate::ast::BinOp::Mul => Some(l * r),
                    crate::ast::BinOp::Div if r != 0.0 => Some(l / r),
                    _ => None,
                }
            }
            Expr::Call { callee, args, .. } => {
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    if name == "truncatingRemainder" {
                        let d = self.eval(find_arg(args, "dividingBy", Some(0))?, t)?;
                        return (d != 0.0).then(|| self.eval(target, t).map(|v| v % d)).flatten();
                    }
                    return None;
                }
                let Expr::Ident(f, _) = callee.as_ref() else { return None };
                let vals =
                    args.iter().map(|a| self.eval(&a.value, t)).collect::<Option<Vec<_>>>()?;
                match (f.as_str(), vals.as_slice()) {
                    ("abs", [v]) => Some(v.abs()),
                    ("sin", [v]) => Some(v.sin()),
                    ("cos", [v]) => Some(v.cos()),
                    ("min", [a, b]) => Some(a.min(*b)),
                    ("max", [a, b]) => Some(a.max(*b)),
                    ("CGFloat" | "Double" | "Float", [v]) => Some(*v),
                    _ => None,
                }
            }
            _ => crate::expr::const_fold::eval_const_float_with_ctx(e, self.ctx),
        }
    }
}
