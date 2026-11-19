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

//! Lowers Compose `Svg`, `VectorCanvas`, `Canvas`, and SVG/Canvas child
//! primitives (`Line`, `Rect`, `Circle`, `Ellipse`, `Path`, `Polygon`,
//! `Polyline`, `Text`, `Group`/`G`, `Defs`, `LinearGradient`,
//! `RadialGradient`, `Stop`, `Animate`, `AnimateTransform`) into canonical
//! `<svg>` and `<canvas>` TSX trees.

use crate::ast::{AssignOp, CallArg, Expr, LambdaExpr, Stmt};
use crate::expr::{quote_js_string, ExprLowerContext};
use crate::lower::components::format_opening_tag;
use crate::lower::modifiers::{
    escape_jsx_double_quoted, format_jsx_attr_val, lower_modifier_chain,
};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{find_arg, try_lower_color_expr};
use std::collections::BTreeSet;

/// Lowers `Svg(...) { ... }` or `VectorCanvas(...) { ... }` into `<svg ...>...</svg>`.
pub fn lower_svg_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    // Move `width` and `height` from `modi.styles` to SVG attributes (`width="100%" height="100%"`)
    let mut svg_width = None;
    let mut svg_height = None;
    modi.styles.retain(|(k, v)| {
        if k == "width" {
            svg_width = Some(v.trim_matches('\'').to_string());
            false
        } else if k == "height" {
            svg_height = Some(v.trim_matches('\'').to_string());
            false
        } else {
            true
        }
    });

    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        if name == "modifier" {
            continue;
        }
        modi.attrs.push((name.to_string(), format_svg_attr(&arg.value, ctx)));
    }
    if let Some(w) = svg_width {
        if !modi.attrs.iter().any(|(k, _)| k == "width") {
            modi.attrs.push(("width".to_string(), format!("\"{w}\"")));
        }
    }
    if let Some(h) = svg_height {
        if !modi.attrs.iter().any(|(k, _)| k == "height") {
            modi.attrs.push(("height".to_string(), format!("\"{h}\"")));
        }
    }

    let Some(tl) = trailing_lambda else {
        let open = format_opening_tag("svg", &modi, true);
        return vec![format!("{pad}{open}")];
    };

    let mut out = Vec::new();
    let open = format_opening_tag("svg", &modi, false);
    out.push(format!("{pad}{open}"));
    out.extend(lower_svg_stmt_list(&tl.body, ctx, hooks, indent + 2));
    out.push(format!("{pad}</svg>"));
    out
}

/// Lowers `Canvas(...)` (`DrawScope`) into `<svg ...>...</svg>` when its body is declarative
/// (static, state-reactive, or `rememberInfiniteTransition` shapes/text/transforms), falling back
/// to immediate-mode `<canvas ... onDraw={...} />` for procedural / frame-stepped drawings.
pub fn lower_canvas_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", Some(0))
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let draw_lambda = trailing_lambda.or_else(|| {
        find_arg(args, "onDraw", None)
            .and_then(|e| match ctx.resolve_expr(e) {
                Expr::Lambda(l) => Some(l),
                _ => None,
            })
            .or_else(|| {
                args.iter().skip(1).rev().filter(|a| a.name.is_none()).find_map(|a| {
                    match ctx.resolve_expr(&a.value) {
                        Expr::Lambda(l) => Some(l),
                        _ => None,
                    }
                })
            })
    });
    let positional_desc = args
        .get(1)
        .filter(|a| a.name.is_none() && !matches!(ctx.resolve_expr(&a.value), Expr::Lambda(_)))
        .map(|a| &a.value);

    let has_explicit_animate_or_js_draw = args.iter().any(|a| match a.name.as_deref() {
        Some("animate" | "targetFps") => true,
        Some("onDraw") => matches!(ctx.resolve_expr(&a.value), Expr::StringLit(_, _)),
        _ => false,
    });
    if !has_explicit_animate_or_js_draw {
        if let Some(tl) = draw_lambda {
            if let Some(svg_lines) =
                try_lower_draw_scope_to_svg(args, tl, &modi, ctx, hooks, indent)
            {
                return svg_lines;
            }
        }
    }

    let mut has_width_attr = false;
    let mut has_height_attr = false;
    let mut has_on_draw = false;
    let mut has_animate_attr = false;

    if let Some(desc) = positional_desc {
        if !matches!(desc, Expr::NullLit(_)) && !modi.attrs.iter().any(|(k, _)| k == "aria-label") {
            modi.attrs.push(("aria-label".to_string(), format_jsx_attr_val(desc, ctx)));
        }
    }

    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        if name == "modifier" {
            continue;
        }
        if name == "contentDescription" {
            if !matches!(arg.value, Expr::NullLit(_)) {
                modi.attrs.push(("aria-label".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            continue;
        }
        if name == "width" {
            has_width_attr = true;
        } else if name == "height" {
            has_height_attr = true;
        } else if name == "animate" {
            has_animate_attr = true;
        }
        if name == "onDraw" {
            if matches!(ctx.resolve_expr(&arg.value), Expr::Lambda(_)) {
                continue;
            }
            has_on_draw = true;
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
                modi.attrs.push(("onDraw".to_string(), format!("{{{fn_expr}}}")));
                continue;
            }
        }
        modi.attrs.push((name.to_string(), format_svg_attr(&arg.value, ctx)));
    }

    if !has_width_attr {
        if let Some((_, w_val)) = modi.styles.iter().find(|(k, _)| k == "width") {
            let clean = w_val.trim_matches('\'').trim_end_matches("px");
            if clean.parse::<f64>().is_ok() {
                modi.attrs.push(("width".to_string(), format!("{{{clean}}}")));
            }
        } else if let Some(cw) = ctx.container_width {
            modi.attrs.push(("width".to_string(), format!("{{{}}}", fmt_clean_num(cw))));
        }
    }
    if !has_height_attr {
        if let Some((_, h_val)) = modi.styles.iter().find(|(k, _)| k == "height") {
            let clean = h_val.trim_matches('\'').trim_end_matches("px");
            if clean.parse::<f64>().is_ok() {
                modi.attrs.push(("height".to_string(), format!("{{{clean}}}")));
            }
        } else if let Some(ch) = ctx.container_height {
            modi.attrs.push(("height".to_string(), format!("{{{}}}", fmt_clean_num(ch))));
        }
    }

    if !has_on_draw {
        if let Some(tl) = draw_lambda {
            let mut referenced_anims = BTreeSet::new();
            collect_referenced_infinite_anims(&tl.body, ctx, &mut referenced_anims);
            if !referenced_anims.is_empty() && !has_animate_attr {
                modi.attrs.push(("animate".to_string(), "{true}".to_string()));
            }
            let draw_js = lower_draw_scope_lambda_with_anims(tl, ctx, &referenced_anims);
            modi.attrs.push(("onDraw".to_string(), format!("{{{draw_js}}}")));
        }
    }

    let open = format_opening_tag("canvas", &modi, true);
    vec![format!("{pad}{open}")]
}

fn callee_short_name(callee: &Expr) -> Option<&str> {
    match callee {
        Expr::Ident(n, _) => Some(n.as_str()),
        Expr::Member { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

fn is_path_ctor_call(
    callee: &Expr,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
) -> bool {
    callee_short_name(callee) == Some("Path") && args.is_empty() && trailing_lambda.is_none()
}

fn is_path_apply_call(callee: &Expr) -> bool {
    if let Expr::Member { target, name, .. } = callee {
        if name == "apply" {
            if let Expr::Call { callee: c, args, trailing_lambda, .. } = target.as_ref() {
                return is_path_ctor_call(c, args, trailing_lambda.as_deref());
            }
        }
    }
    false
}

fn scan_draw_stmts_for_paths(stmts: &[Stmt], path_decls: &mut usize, has_add_path: &mut bool) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(Expr::Call { callee, args, trailing_lambda, .. }) = &prop.init {
                    if is_path_ctor_call(callee, args, trailing_lambda.as_deref()) {
                        *path_decls += 1;
                    } else if is_path_apply_call(callee) {
                        *path_decls += 1;
                        if let Some(tl) = trailing_lambda {
                            scan_draw_stmts_for_paths(&tl.body, path_decls, has_add_path);
                        }
                    }
                }
            }
            Stmt::If { then_branch, else_branch, .. } => {
                scan_draw_stmts_for_paths(then_branch, path_decls, has_add_path);
                scan_draw_stmts_for_paths(else_branch, path_decls, has_add_path);
            }
            Stmt::For { body, .. } | Stmt::While { body, .. } => {
                scan_draw_stmts_for_paths(body, path_decls, has_add_path);
            }
            Stmt::Expr(expr) => {
                if let Some(loop_stmt) = crate::lower::try_desugar_loop_call_stmt(expr) {
                    scan_draw_stmts_for_paths(&[loop_stmt], path_decls, has_add_path);
                    continue;
                }
                if let Expr::Call { callee, .. } = expr {
                    if callee_short_name(callee) == Some("addPath") {
                        *has_add_path = true;
                    }
                }
            }
            _ => {}
        }
    }
}

fn lower_draw_scope_lambda_with_anims(
    tl: &LambdaExpr,
    ctx: &ExprLowerContext,
    referenced_anims: &BTreeSet<String>,
) -> String {
    let mut draw_ctx = ctx.clone();
    draw_ctx.draw_scope = true;
    draw_ctx.aliases.insert("size".to_string(), "({ width: w, height: h })".to_string());
    draw_ctx.aliases.insert("size.width".to_string(), "w".to_string());
    draw_ctx.aliases.insert("size.height".to_string(), "h".to_string());
    draw_ctx.aliases.insert("size.minDimension".to_string(), "Math.min(w, h)".to_string());
    draw_ctx.aliases.insert("size.maxDimension".to_string(), "Math.max(w, h)".to_string());
    draw_ctx.aliases.insert("center".to_string(), "({ x: w / 2, y: h / 2 })".to_string());
    draw_ctx.aliases.insert("center.x".to_string(), "(w / 2)".to_string());
    draw_ctx.aliases.insert("center.y".to_string(), "(h / 2)".to_string());
    draw_ctx.aliases.insert("pointer.isDown".to_string(), "pointer.isDown".to_string());
    draw_ctx.aliases.insert("pointer.x".to_string(), "pointer.x".to_string());
    draw_ctx.aliases.insert("pointer.y".to_string(), "pointer.y".to_string());

    let mut path_decls = 0usize;
    let mut has_add_path = false;
    scan_draw_stmts_for_paths(&tl.body, &mut path_decls, &mut has_add_path);
    let recorded_paths = path_decls > 1 || has_add_path;

    let mut path_vars = BTreeSet::new();
    let mut body_js = vec![
        "const w = frame.width, h = frame.height, t = frame.t, dt = frame.dt, pointer = frame.pointer, scratch = frame.scratch;".to_string(),
        "ctx.clearRect(0, 0, w, h);".to_string(),
    ];
    for anim_var in referenced_anims {
        if let Some(spec) = ctx.infinite_anims.get(anim_var) {
            if !spec.is_color {
                let dur_s = (spec.duration_ms as f64) / 1000.0;
                let delay_s = (spec.delay_ms as f64) / 1000.0;
                let elapsed = if delay_s > 0.0 {
                    format!("Math.max(0, t - {})", fmt_clean_num(delay_s))
                } else {
                    "t".to_string()
                };
                let dur_str = fmt_clean_num(dur_s);
                let progress = if spec.reverse {
                    format!(
                        "(() => {{ const __p = ({elapsed} / {dur_str}) % 2; return __p <= 1 ? __p : 2 - __p; }})()"
                    )
                } else {
                    format!("(({elapsed} / {dur_str}) % 1)")
                };
                draw_ctx.aliases.remove(anim_var);
                draw_ctx.local_vars.insert(anim_var.clone());
                body_js.push(format!(
                    "const {anim_var} = ({}) + (({}) - ({})) * {progress};",
                    spec.initial_value, spec.target_value, spec.initial_value
                ));
            }
        }
    }
    lower_draw_stmts(&tl.body, &mut draw_ctx, &mut path_vars, recorded_paths, &mut body_js);
    format!("(ctx: any, frame: any, state: any, props: any) => {{ {} }}", body_js.join(" "))
}

fn lower_draw_stmts(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    path_vars: &mut BTreeSet<String>,
    recorded_paths: bool,
    out: &mut Vec<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    if let Expr::Call { callee, args, trailing_lambda, .. } = init {
                        if is_path_ctor_call(callee, args, trailing_lambda.as_deref()) {
                            path_vars.insert(prop.name.clone());
                            ctx.local_vars.insert(prop.name.clone());
                            if recorded_paths {
                                out.push(format!("const {}: any[] = [];", prop.name));
                            } else {
                                out.push("ctx.beginPath();".to_string());
                            }
                            continue;
                        }
                        if is_path_apply_call(callee) {
                            path_vars.insert(prop.name.clone());
                            ctx.local_vars.insert(prop.name.clone());
                            if recorded_paths {
                                out.push(format!("const {}: any[] = [];", prop.name));
                                if let Some(tl) = trailing_lambda {
                                    lower_path_apply_stmts(&tl.body, Some(&prop.name), ctx, out);
                                }
                            } else {
                                out.push("ctx.beginPath();".to_string());
                                if let Some(tl) = trailing_lambda {
                                    lower_path_apply_stmts(&tl.body, None, ctx, out);
                                }
                            }
                            continue;
                        }
                    }
                    let kw = if prop.is_var { "let" } else { "const" };
                    let rhs = lower_draw_value(init, ctx);
                    if !prop.is_var {
                        ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                    }
                    if matches!(prop.name.as_str(), "w" | "h" | "t" | "dt" | "pointer" | "scratch")
                    {
                        if rhs == prop.name {
                            ctx.local_vars.insert(prop.name.clone());
                            continue;
                        }
                        let shadow = format!("__ae_draw_{}", prop.name);
                        ctx.aliases.insert(prop.name.clone(), shadow.clone());
                        out.push(format!("{kw} {shadow} = {rhs};"));
                        continue;
                    }
                    ctx.local_vars.insert(prop.name.clone());
                    out.push(format!("{kw} {} = {rhs};", prop.name));
                }
            }
            Stmt::Assign { target, op, value, .. } => {
                let tgt = ctx.lower_expr(target);
                let rhs = lower_draw_value(value, ctx);
                let op_s = match op {
                    AssignOp::Assign => "=",
                    AssignOp::AddAssign => "+=",
                    AssignOp::SubAssign => "-=",
                    AssignOp::MulAssign => "*=",
                    AssignOp::DivAssign => "/=",
                    AssignOp::RemAssign => "%=",
                };
                out.push(format!("{tgt} {op_s} {rhs};"));
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                let cond_js = ctx.lower_expr(cond);
                let mut then_js = Vec::new();
                let mut then_ctx = ctx.clone();
                lower_draw_stmts(
                    then_branch,
                    &mut then_ctx,
                    path_vars,
                    recorded_paths,
                    &mut then_js,
                );
                if else_branch.is_empty() {
                    out.push(format!("if ({cond_js}) {{ {} }}", then_js.join(" ")));
                } else {
                    let mut else_js = Vec::new();
                    let mut else_ctx = ctx.clone();
                    lower_draw_stmts(
                        else_branch,
                        &mut else_ctx,
                        path_vars,
                        recorded_paths,
                        &mut else_js,
                    );
                    out.push(format!(
                        "if ({cond_js}) {{ {} }} else {{ {} }}",
                        then_js.join(" "),
                        else_js.join(" ")
                    ));
                }
            }
            Stmt::For { vars, iterable, body, .. } => {
                let mut iter_ctx = ctx.clone();
                for v in vars {
                    iter_ctx.local_vars.insert(v.clone());
                }
                let header = crate::lower::format_js_for_header(vars, iterable, ctx);
                let mut loop_js = Vec::new();
                lower_draw_stmts(body, &mut iter_ctx, path_vars, recorded_paths, &mut loop_js);
                out.push(format!("for ({header}) {{ {} }}", loop_js.join(" ")));
            }
            Stmt::While { cond, body, .. } => {
                let cond_js = ctx.lower_expr(cond);
                let mut loop_js = Vec::new();
                let mut loop_ctx = ctx.clone();
                lower_draw_stmts(body, &mut loop_ctx, path_vars, recorded_paths, &mut loop_js);
                out.push(format!("while ({cond_js}) {{ {} }}", loop_js.join(" ")));
            }
            Stmt::Return { value: None, .. } => {
                out.push("return;".to_string());
            }
            Stmt::Return { value: Some(v), .. } => {
                out.push(format!("return {};", lower_draw_value(v, ctx)));
            }
            Stmt::Expr(expr) => {
                if let Some(loop_stmt) = crate::lower::try_desugar_loop_call_stmt(expr) {
                    lower_draw_stmts(&[loop_stmt], ctx, path_vars, recorded_paths, out);
                    continue;
                }
                lower_draw_expr_stmt(expr, ctx, path_vars, recorded_paths, out);
            }
            _ => {}
        }
    }
}

fn lower_path_apply_stmts(
    stmts: &[Stmt],
    target_path_var: Option<&str>,
    ctx: &ExprLowerContext,
    out: &mut Vec<String>,
) {
    for stmt in stmts {
        if let Stmt::Expr(Expr::Call { callee, args, .. }) = stmt {
            let Some(name) = callee_short_name(callee) else {
                continue;
            };
            let op_js = if let Some(pv) = target_path_var {
                lower_recorded_path_method(pv, name, args, ctx)
            } else {
                lower_path_method(name, args, ctx)
            };
            if let Some(op_js) = op_js {
                out.push(op_js);
            }
        }
    }
}

fn lower_path_method(method: &str, args: &[CallArg], ctx: &ExprLowerContext) -> Option<String> {
    let a = |idx: usize| -> String {
        args.get(idx).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "0".to_string())
    };
    match method {
        "moveTo" => Some(format!("ctx.moveTo({}, {});", a(0), a(1))),
        "lineTo" => Some(format!("ctx.lineTo({}, {});", a(0), a(1))),
        "quadraticBezierTo" | "quadraticTo" => {
            Some(format!("ctx.quadraticCurveTo({}, {}, {}, {});", a(0), a(1), a(2), a(3)))
        }
        "cubicTo" => Some(format!(
            "ctx.bezierCurveTo({}, {}, {}, {}, {}, {});",
            a(0),
            a(1),
            a(2),
            a(3),
            a(4),
            a(5)
        )),
        "close" => Some("ctx.closePath();".to_string()),
        "reset" => Some("ctx.beginPath();".to_string()),
        _ => None,
    }
}

fn lower_recorded_path_method(
    path_var: &str,
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<String> {
    let a = |idx: usize| -> String {
        args.get(idx).map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "0".to_string())
    };
    match method {
        "moveTo" => Some(format!("{path_var}.push([0, {}, {}]);", a(0), a(1))),
        "lineTo" => Some(format!("{path_var}.push([1, {}, {}]);", a(0), a(1))),
        "quadraticBezierTo" | "quadraticTo" => {
            Some(format!("{path_var}.push([2, {}, {}, {}, {}]);", a(0), a(1), a(2), a(3)))
        }
        "cubicTo" => Some(format!(
            "{path_var}.push([3, {}, {}, {}, {}, {}, {}]);",
            a(0),
            a(1),
            a(2),
            a(3),
            a(4),
            a(5)
        )),
        "close" => Some(format!("{path_var}.push([4]);")),
        "reset" => Some(format!("{path_var}.length = 0;")),
        "addPath" => {
            let other = find_arg(args, "path", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "[]".to_string());
            Some(format!("for (const __c of {other}) {{ {path_var}.push(__c); }}"))
        }
        _ => None,
    }
}

fn lower_draw_value(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(col) = try_lower_color_expr(expr) {
        return quote_js_string(&col);
    }
    let resolved = ctx.resolve_expr(expr);
    if !std::ptr::eq(resolved, expr) {
        if let Some(col) = try_lower_color_expr(resolved) {
            return quote_js_string(&col);
        }
    }
    ctx.lower_expr(expr)
}

fn lower_draw_brush(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if let Some(method) = callee_short_name(callee) {
            let colors_expr = find_arg(args, "colors", Some(0));
            let mut stop_colors = Vec::new();
            if let Some(ce) = colors_expr {
                let ce_res = ctx.resolve_expr(ce);
                if let Expr::Call { callee: lc, args: largs, .. } = ce_res {
                    if matches!(callee_short_name(lc), Some("listOf" | "mutableListOf" | "arrayOf"))
                    {
                        for la in largs {
                            stop_colors.push(lower_draw_value(&la.value, ctx));
                        }
                    }
                }
            }
            if stop_colors.len() == 1 {
                return stop_colors.remove(0);
            }
            if stop_colors.len() >= 2 {
                let n = stop_colors.len() - 1;
                let stops_js: String = stop_colors
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let offset = if i == 0 {
                            "0".to_string()
                        } else if i == n {
                            "1".to_string()
                        } else {
                            format!("{:.4}", (i as f64) / (n as f64))
                        };
                        format!("__g.addColorStop({offset}, {c});")
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let sanitize_coord = |raw: String, fallback: &str| -> String {
                    if raw.contains("POSITIVE_INFINITY") || raw == "Infinity" {
                        fallback.to_string()
                    } else {
                        raw
                    }
                };
                match method {
                    "verticalGradient" => {
                        let start_y = find_arg(args, "startY", Some(1))
                            .map(|e| sanitize_coord(ctx.lower_expr(e), "0"))
                            .unwrap_or_else(|| "0".to_string());
                        let end_y = find_arg(args, "endY", Some(2))
                            .map(|e| sanitize_coord(ctx.lower_expr(e), "h"))
                            .unwrap_or_else(|| "h".to_string());
                        return format!(
                            "(() => {{ const __g = ctx.createLinearGradient(0, {start_y}, 0, {end_y}); {stops_js} return __g; }})()"
                        );
                    }
                    "horizontalGradient" => {
                        let start_x = find_arg(args, "startX", Some(1))
                            .map(|e| sanitize_coord(ctx.lower_expr(e), "0"))
                            .unwrap_or_else(|| "0".to_string());
                        let end_x = find_arg(args, "endX", Some(2))
                            .map(|e| sanitize_coord(ctx.lower_expr(e), "w"))
                            .unwrap_or_else(|| "w".to_string());
                        return format!(
                            "(() => {{ const __g = ctx.createLinearGradient({start_x}, 0, {end_x}, 0); {stops_js} return __g; }})()"
                        );
                    }
                    "linearGradient" => {
                        let (x0, y0) = find_arg(args, "start", Some(1))
                            .map(|e| extract_draw_offset(e, ctx))
                            .unwrap_or_else(|| ("0".to_string(), "0".to_string()));
                        let (x1, y1) = find_arg(args, "end", Some(2))
                            .map(|e| extract_draw_offset(e, ctx))
                            .unwrap_or_else(|| ("w".to_string(), "h".to_string()));
                        let x1 = sanitize_coord(x1, "w");
                        let y1 = sanitize_coord(y1, "h");
                        return format!(
                            "(() => {{ const __g = ctx.createLinearGradient({x0}, {y0}, {x1}, {y1}); {stops_js} return __g; }})()"
                        );
                    }
                    "radialGradient" | "sweepGradient" => {
                        let (cx, cy) = find_arg(args, "center", Some(1))
                            .map(|e| extract_draw_offset(e, ctx))
                            .unwrap_or_else(|| ("(w / 2)".to_string(), "(h / 2)".to_string()));
                        let r = find_arg(args, "radius", Some(2))
                            .map(|e| sanitize_coord(ctx.lower_expr(e), "(Math.min(w, h) / 2)"))
                            .unwrap_or_else(|| "(Math.min(w, h) / 2)".to_string());
                        return format!(
                            "(() => {{ const __g = ctx.createRadialGradient({cx}, {cy}, 0, {cx}, {cy}, {r}); {stops_js} return __g; }})()"
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    lower_draw_value(expr, ctx)
}

fn lower_draw_paint_source(
    args: &[CallArg],
    color_pos: Option<usize>,
    ctx: &ExprLowerContext,
) -> String {
    if let Some(c) = find_arg(args, "color", color_pos) {
        return lower_draw_value(c, ctx);
    }
    if let Some(b) = find_arg(args, "brush", color_pos) {
        return lower_draw_brush(b, ctx);
    }
    "'#000000'".to_string()
}

fn extract_draw_offset(expr: &Expr, ctx: &ExprLowerContext) -> (String, String) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if callee_short_name(callee) == Some("Offset") {
            let x = find_arg(args, "x", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let y = find_arg(args, "y", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            return (x, y);
        }
    }
    if matches!(resolved, Expr::Ident(n, _) if n == "center") {
        return ("(w / 2)".to_string(), "(h / 2)".to_string());
    }
    let s = ctx.lower_expr(resolved);
    (format!("{s}.x"), format!("{s}.y"))
}

fn extract_draw_size(expr: &Expr, ctx: &ExprLowerContext) -> (String, String) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if callee_short_name(callee) == Some("Size") {
            let w_v = find_arg(args, "width", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "w".to_string());
            let h_v = find_arg(args, "height", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "h".to_string());
            return (w_v, h_v);
        }
    }
    if matches!(resolved, Expr::Ident(n, _) if n == "size") {
        return ("w".to_string(), "h".to_string());
    }
    let s = ctx.lower_expr(resolved);
    (format!("{s}.width"), format!("{s}.height"))
}

fn extract_corner_radius(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if callee_short_name(callee) == Some("CornerRadius") {
            return find_arg(args, "x", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
        }
    }
    ctx.lower_expr(resolved)
}

fn extract_draw_stroke_width(style_expr: Option<&Expr>, ctx: &ExprLowerContext) -> Option<String> {
    let expr = style_expr?;
    let resolved = ctx.resolve_expr(expr);
    if callee_short_name(resolved) == Some("Fill") {
        return None;
    }
    if let Expr::Call { callee, args, .. } = resolved {
        if callee_short_name(callee) == Some("Stroke") {
            let sw = find_arg(args, "width", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "1".to_string());
            return Some(sw);
        }
    }
    None
}

fn lower_draw_expr_stmt(
    expr: &Expr,
    ctx: &ExprLowerContext,
    path_vars: &BTreeSet<String>,
    recorded_paths: bool,
    out: &mut Vec<String>,
) {
    let Expr::Call { callee, args, .. } = expr else {
        out.push(format!("{};", ctx.lower_expr(expr)));
        return;
    };

    if let Expr::Member { target, name, .. } = callee.as_ref() {
        if let Expr::Ident(recv, _) = target.as_ref() {
            if path_vars.contains(recv) {
                let op_js = if recorded_paths {
                    lower_recorded_path_method(recv, name, args, ctx)
                } else {
                    lower_path_method(name, args, ctx)
                };
                if let Some(op_js) = op_js {
                    out.push(op_js);
                    return;
                }
            }
        }
        out.push(format!("{};", ctx.lower_expr(expr)));
        return;
    }

    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        out.push(format!("{};", ctx.lower_expr(expr)));
        return;
    };

    match fn_name.as_str() {
        "drawLine" => {
            let col = lower_draw_paint_source(args, Some(0), ctx);
            let (x1, y1) = find_arg(args, "start", Some(1))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("0".to_string(), "0".to_string()));
            let (x2, y2) = find_arg(args, "end", Some(2))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("w".to_string(), "h".to_string()));
            let sw = find_arg(args, "strokeWidth", Some(3))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "1".to_string());
            out.push(format!(
                "ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.beginPath(); ctx.moveTo({x1}, {y1}); ctx.lineTo({x2}, {y2}); ctx.stroke();"
            ));
        }
        "drawCircle" => {
            let col = lower_draw_paint_source(args, Some(0), ctx);
            let r = find_arg(args, "radius", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "Math.min(w, h) / 2".to_string());
            let (cx, cy) = find_arg(args, "center", Some(2))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("(w / 2)".to_string(), "(h / 2)".to_string()));
            let style = find_arg(args, "style", Some(4));
            out.push(format!("ctx.beginPath(); ctx.arc({cx}, {cy}, {r}, 0, Math.PI * 2);"));
            if let Some(sw) = extract_draw_stroke_width(style, ctx) {
                out.push(format!("ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.stroke();"));
            } else {
                out.push(format!("ctx.fillStyle = {col}; ctx.fill();"));
            }
        }
        "drawRect" => {
            let col = lower_draw_paint_source(args, Some(0), ctx);
            let (x, y) = find_arg(args, "topLeft", Some(1))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("0".to_string(), "0".to_string()));
            let (rw, rh) = find_arg(args, "size", Some(2))
                .map(|e| extract_draw_size(e, ctx))
                .unwrap_or_else(|| ("w".to_string(), "h".to_string()));
            let style = find_arg(args, "style", Some(4));
            if let Some(sw) = extract_draw_stroke_width(style, ctx) {
                out.push(format!(
                    "ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.strokeRect({x}, {y}, {rw}, {rh});"
                ));
            } else {
                out.push(format!("ctx.fillStyle = {col}; ctx.fillRect({x}, {y}, {rw}, {rh});"));
            }
        }
        "drawRoundRect" => {
            let col = lower_draw_paint_source(args, Some(0), ctx);
            let (x, y) = find_arg(args, "topLeft", Some(1))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("0".to_string(), "0".to_string()));
            let (rw, rh) = find_arg(args, "size", Some(2))
                .map(|e| extract_draw_size(e, ctx))
                .unwrap_or_else(|| ("w".to_string(), "h".to_string()));
            let cr = find_arg(args, "cornerRadius", Some(3))
                .map(|e| extract_corner_radius(e, ctx))
                .unwrap_or_else(|| "0".to_string());
            let style = find_arg(args, "style", Some(5));
            out.push(format!("ctx.beginPath(); ctx.roundRect({x}, {y}, {rw}, {rh}, {cr});"));
            if let Some(sw) = extract_draw_stroke_width(style, ctx) {
                out.push(format!("ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.stroke();"));
            } else {
                out.push(format!("ctx.fillStyle = {col}; ctx.fill();"));
            }
        }
        "drawOval" => {
            let col = lower_draw_paint_source(args, Some(0), ctx);
            let (x, y) = find_arg(args, "topLeft", Some(1))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("0".to_string(), "0".to_string()));
            let (rw, rh) = find_arg(args, "size", Some(2))
                .map(|e| extract_draw_size(e, ctx))
                .unwrap_or_else(|| ("w".to_string(), "h".to_string()));
            let style = find_arg(args, "style", Some(4));
            out.push(format!(
                "ctx.beginPath(); ctx.ellipse(({x}) + ({rw}) / 2, ({y}) + ({rh}) / 2, ({rw}) / 2, ({rh}) / 2, 0, 0, Math.PI * 2);"
            ));
            if let Some(sw) = extract_draw_stroke_width(style, ctx) {
                out.push(format!("ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.stroke();"));
            } else {
                out.push(format!("ctx.fillStyle = {col}; ctx.fill();"));
            }
        }
        "drawArc" => {
            let col = lower_draw_paint_source(args, Some(0), ctx);
            let start_deg = find_arg(args, "startAngle", Some(1))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "0".to_string());
            let sweep_deg = find_arg(args, "sweepAngle", Some(2))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "90".to_string());
            let use_center = find_arg(args, "useCenter", Some(3))
                .is_some_and(|e| matches!(e, Expr::BoolLit(true, _)));
            let (x, y) = find_arg(args, "topLeft", Some(4))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("0".to_string(), "0".to_string()));
            let (rw, rh) = find_arg(args, "size", Some(5))
                .map(|e| extract_draw_size(e, ctx))
                .unwrap_or_else(|| ("w".to_string(), "h".to_string()));
            let style = find_arg(args, "style", Some(7));
            let s_rad = format!("(({start_deg}) * Math.PI / 180)");
            let e_rad = format!("((({start_deg}) + ({sweep_deg})) * Math.PI / 180)");
            let acw = format!("(({sweep_deg}) < 0)");
            let center_cmd = if use_center {
                format!("ctx.moveTo(({x}) + ({rw}) / 2, ({y}) + ({rh}) / 2); ")
            } else {
                String::new()
            };
            let close_cmd = if use_center { " ctx.closePath();" } else { "" };
            out.push(format!(
                "ctx.beginPath(); {center_cmd}ctx.ellipse(({x}) + ({rw}) / 2, ({y}) + ({rh}) / 2, ({rw}) / 2, ({rh}) / 2, 0, {s_rad}, {e_rad}, {acw});{close_cmd}"
            ));
            if let Some(sw) = extract_draw_stroke_width(style, ctx) {
                out.push(format!("ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.stroke();"));
            } else {
                out.push(format!("ctx.fillStyle = {col}; ctx.fill();"));
            }
        }
        "drawPath" => {
            if recorded_paths {
                if let Some(p_expr) = find_arg(args, "path", Some(0)) {
                    let p_js = ctx.lower_expr(p_expr);
                    out.push(format!(
                        "ctx.beginPath(); for (const __c of {p_js}) {{ if (__c[0] === 0) ctx.moveTo(__c[1], __c[2]); else if (__c[0] === 1) ctx.lineTo(__c[1], __c[2]); else if (__c[0] === 2) ctx.quadraticCurveTo(__c[1], __c[2], __c[3], __c[4]); else if (__c[0] === 3) ctx.bezierCurveTo(__c[1], __c[2], __c[3], __c[4], __c[5], __c[6]); else if (__c[0] === 4) ctx.closePath(); }}"
                    ));
                }
            }
            let col = lower_draw_paint_source(args, Some(1), ctx);
            let style = find_arg(args, "style", Some(3));
            if let Some(sw) = extract_draw_stroke_width(style, ctx) {
                out.push(format!("ctx.strokeStyle = {col}; ctx.lineWidth = {sw}; ctx.stroke();"));
            } else {
                out.push(format!("ctx.fillStyle = {col}; ctx.fill();"));
            }
        }
        "drawText" => {
            let text_js = find_arg(args, "text", Some(0))
                .map(|e| ctx.lower_expr(e))
                .unwrap_or_else(|| "''".to_string());
            let (tx, ty) = find_arg(args, "topLeft", Some(1))
                .map(|e| extract_draw_offset(e, ctx))
                .unwrap_or_else(|| ("0".to_string(), "16".to_string()));
            out.push(format!("ctx.fillText({text_js}, {tx}, {ty});"));
        }
        _ => {
            out.push(format!("{};", ctx.lower_expr(expr)));
        }
    }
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
            Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) => {
                if let Expr::Ident(fn_name, _) = callee.as_ref() {
                    out.extend(lower_svg_element(
                        fn_name,
                        args,
                        trailing_lambda.as_deref(),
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
    trailing_lambda: Option<&LambdaExpr>,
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
            arg.name.as_deref().unwrap_or(if svg_tag == "text" && idx == 0 { "text" } else { "" });
        if name.is_empty() || name == "modifier" {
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

    if let Some(tl) = trailing_lambda {
        let mut out = Vec::new();
        out.push(format!("{pad}<{svg_tag}{attr_str}>"));
        out.extend(lower_svg_stmt_list(&tl.body, ctx, hooks, indent + 2));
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

fn fmt_clean_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn collect_referenced_infinite_anims(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    out: &mut BTreeSet<String>,
) {
    if ctx.infinite_anims.is_empty() {
        return;
    }
    for s in stmts {
        match s {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    collect_referenced_infinite_anims_expr(init, ctx, out);
                }
            }
            Stmt::Assign { target, value, .. } => {
                collect_referenced_infinite_anims_expr(target, ctx, out);
                collect_referenced_infinite_anims_expr(value, ctx, out);
            }
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                collect_referenced_infinite_anims_expr(e, ctx, out);
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                collect_referenced_infinite_anims_expr(cond, ctx, out);
                collect_referenced_infinite_anims(then_branch, ctx, out);
                collect_referenced_infinite_anims(else_branch, ctx, out);
            }
            Stmt::For { iterable, body, .. } => {
                collect_referenced_infinite_anims_expr(iterable, ctx, out);
                collect_referenced_infinite_anims(body, ctx, out);
            }
            Stmt::While { cond, body, .. } => {
                collect_referenced_infinite_anims_expr(cond, ctx, out);
                collect_referenced_infinite_anims(body, ctx, out);
            }
            _ => {}
        }
    }
}

fn collect_referenced_infinite_anims_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    out: &mut BTreeSet<String>,
) {
    match expr {
        Expr::Ident(n, _) => {
            if ctx.infinite_anims.contains_key(n) {
                out.insert(n.clone());
            } else if let Some(aliased) = ctx.expr_aliases.get(n) {
                if !std::ptr::eq(aliased, expr) {
                    collect_referenced_infinite_anims_expr(aliased, ctx, out);
                }
            }
        }
        Expr::Call { callee, args, trailing_lambda, .. } => {
            collect_referenced_infinite_anims_expr(callee, ctx, out);
            for a in args {
                collect_referenced_infinite_anims_expr(&a.value, ctx, out);
            }
            if let Some(tl) = trailing_lambda {
                collect_referenced_infinite_anims(&tl.body, ctx, out);
            }
        }
        Expr::Member { target, .. } | Expr::Unary { expr: target, .. } => {
            collect_referenced_infinite_anims_expr(target, ctx, out);
        }
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            collect_referenced_infinite_anims_expr(left, ctx, out);
            collect_referenced_infinite_anims_expr(right, ctx, out);
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            collect_referenced_infinite_anims_expr(cond, ctx, out);
            collect_referenced_infinite_anims(then_branch, ctx, out);
            collect_referenced_infinite_anims(else_branch, ctx, out);
        }
        _ => {}
    }
}

// =========================================================================
// DECLARATIVE `Canvas { ... }` (`DrawScope`) -> `<svg>` LOWERER
// =========================================================================

#[derive(Clone, Debug)]
struct SvgPathSeg {
    is_static: bool,
    piece: String,
}

#[derive(Clone, Default)]
struct SvgDrawBuilder {
    defs: Vec<String>,
    next_grad_id: usize,
}

#[derive(Clone, Default)]
struct SvgStrokeSpec {
    width: String,
    cap: Option<String>,
    join: Option<String>,
    dash_array: Option<String>,
    dash_offset: Option<String>,
    anims: Vec<String>,
}

fn try_lower_draw_scope_to_svg(
    args: &[CallArg],
    tl: &LambdaExpr,
    base_modi: &crate::lower::modifiers::LoweredModifier,
    ctx: &ExprLowerContext,
    _hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    if stmts_require_immediate_canvas(&tl.body, ctx, &BTreeSet::new()) {
        return None;
    }

    let pad = " ".repeat(indent);
    let mut svg_modi = base_modi.clone();

    if let Some(desc) = args
        .iter()
        .find(|a| a.name.as_deref() == Some("contentDescription"))
        .map(|a| &a.value)
        .or_else(|| {
            args.get(1)
                .filter(|a| {
                    a.name.is_none() && !matches!(ctx.resolve_expr(&a.value), Expr::Lambda(_))
                })
                .map(|a| &a.value)
        })
    {
        if !matches!(desc, Expr::NullLit(_))
            && !svg_modi.attrs.iter().any(|(k, _)| k == "aria-label")
        {
            svg_modi.attrs.push(("aria-label".to_string(), format_jsx_attr_val(desc, ctx)));
        }
    }

    let mut raw_w: Option<String> = None;
    let mut raw_h: Option<String> = None;
    svg_modi.styles.retain(|(k, v)| {
        if k == "width" {
            raw_w = Some(v.trim_matches('\'').to_string());
            false
        } else if k == "height" {
            raw_h = Some(v.trim_matches('\'').to_string());
            false
        } else {
            true
        }
    });

    let parse_dim =
        |raw: &Option<String>, parent_fallback: Option<f64>, def: f64| -> (f64, String) {
            match raw.as_deref() {
                Some(s) if s.ends_with('%') => (parent_fallback.unwrap_or(def), format!("\"{s}\"")),
                Some(s) => {
                    let clean = s.trim_end_matches("px");
                    if let Ok(n) = clean.parse::<f64>() {
                        let cs = fmt_clean_num(n);
                        (n, format!("{{{cs}}}"))
                    } else {
                        (parent_fallback.unwrap_or(def), format!("\"{s}\""))
                    }
                }
                None => {
                    let n = parent_fallback.unwrap_or(def);
                    let cs = fmt_clean_num(n);
                    (n, format!("{{{cs}}}"))
                }
            }
        };

    let (vb_w, width_attr) = parse_dim(&raw_w, ctx.container_width, 300.0);
    let (vb_h, height_attr) = parse_dim(&raw_h, ctx.container_height, 180.0);
    let vb_w_s = fmt_clean_num(vb_w);
    let vb_h_s = fmt_clean_num(vb_h);

    let mut svg_ctx = ctx.clone();
    let dspan = crate::diag::Span::default();
    let bind_num = |c: &mut ExprLowerContext, key: &str, val: f64| {
        c.aliases.insert(key.to_string(), fmt_clean_num(val));
        c.expr_aliases.insert(key.to_string(), Expr::FloatLit(val, dspan));
    };
    bind_num(&mut svg_ctx, "size.width", vb_w);
    bind_num(&mut svg_ctx, "size.height", vb_h);
    bind_num(&mut svg_ctx, "size.minDimension", vb_w.min(vb_h));
    bind_num(&mut svg_ctx, "size.maxDimension", vb_w.max(vb_h));
    bind_num(&mut svg_ctx, "center.x", vb_w / 2.0);
    bind_num(&mut svg_ctx, "center.y", vb_h / 2.0);
    svg_ctx.expr_aliases.insert(
        "center".to_string(),
        Expr::Call {
            callee: Box::new(Expr::Ident("Offset".to_string(), dspan)),
            type_args: Vec::new(),
            args: vec![
                CallArg { name: None, value: Expr::FloatLit(vb_w / 2.0, dspan), span: dspan },
                CallArg { name: None, value: Expr::FloatLit(vb_h / 2.0, dspan), span: dspan },
            ],
            trailing_lambda: None,
            span: dspan,
        },
    );
    svg_ctx.expr_aliases.insert(
        "size".to_string(),
        Expr::Call {
            callee: Box::new(Expr::Ident("Size".to_string(), dspan)),
            type_args: Vec::new(),
            args: vec![
                CallArg { name: None, value: Expr::FloatLit(vb_w, dspan), span: dspan },
                CallArg { name: None, value: Expr::FloatLit(vb_h, dspan), span: dspan },
            ],
            trailing_lambda: None,
            span: dspan,
        },
    );

    let mut builder = SvgDrawBuilder::default();
    let mut paths: std::collections::BTreeMap<String, Vec<SvgPathSeg>> =
        std::collections::BTreeMap::new();
    let children =
        exec_draw_scope_svg_stmts(&tl.body, &mut svg_ctx, &mut paths, &mut builder, indent + 2)?;

    svg_modi.attrs.push(("viewBox".to_string(), format!("\"0 0 {vb_w_s} {vb_h_s}\"")));
    if !svg_modi.attrs.iter().any(|(k, _)| k == "width") {
        svg_modi.attrs.push(("width".to_string(), width_attr));
    }
    if !svg_modi.attrs.iter().any(|(k, _)| k == "height") {
        svg_modi.attrs.push(("height".to_string(), height_attr));
    }

    if children.is_empty() && builder.defs.is_empty() {
        let open = format_opening_tag("svg", &svg_modi, true);
        return Some(vec![format!("{pad}{open}")]);
    }

    let mut out = Vec::new();
    let open = format_opening_tag("svg", &svg_modi, false);
    out.push(format!("{pad}{open}"));
    if !builder.defs.is_empty() {
        let inner_pad = " ".repeat(indent + 2);
        out.push(format!("{inner_pad}<defs>"));
        for d in &builder.defs {
            out.push(format!("{inner_pad}  {d}"));
        }
        out.push(format!("{inner_pad}</defs>"));
    }
    out.extend(children);
    out.push(format!("{pad}</svg>"));
    Some(out)
}

fn stmts_require_immediate_canvas(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    outer_paths: &BTreeSet<String>,
) -> bool {
    let mut local_paths = outer_paths.clone();
    for stmt in stmts {
        match stmt {
            Stmt::While { .. } | Stmt::Assign { .. } | Stmt::LocalFun(_) | Stmt::Return { .. } => {
                return true;
            }
            Stmt::Prop(prop) => {
                if prop.is_var {
                    return true;
                }
                if let Some(init) = &prop.init {
                    if let Expr::Call { callee, args, trailing_lambda, .. } = init {
                        if is_path_ctor_call(callee, args, trailing_lambda.as_deref())
                            || is_path_apply_call(callee)
                        {
                            local_paths.insert(prop.name.clone());
                            if let Some(tl) = trailing_lambda {
                                if expr_list_uses_canvas_globals_or_nonlinear_anim_stmts(
                                    &tl.body, ctx,
                                ) {
                                    return true;
                                }
                            }
                            continue;
                        }
                    }
                    if expr_uses_canvas_globals_or_nonlinear_anim(init, ctx, false) {
                        return true;
                    }
                }
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if expr_uses_canvas_globals_or_nonlinear_anim(cond, ctx, false)
                    || stmts_require_immediate_canvas(then_branch, ctx, &local_paths)
                    || stmts_require_immediate_canvas(else_branch, ctx, &local_paths)
                {
                    return true;
                }
            }
            Stmt::For { iterable, body, .. } => {
                if expr_uses_canvas_globals_or_nonlinear_anim(iterable, ctx, false) {
                    return true;
                }
                if stmts_mutate_any_path(body, &local_paths) {
                    return true;
                }
                if stmts_require_immediate_canvas(body, ctx, &local_paths) {
                    return true;
                }
            }
            Stmt::Expr(expr) => {
                if let Some(loop_stmt) = crate::lower::try_desugar_loop_call_stmt(expr) {
                    if stmts_require_immediate_canvas(&[loop_stmt], ctx, &local_paths) {
                        return true;
                    }
                    continue;
                }
                if expr_uses_canvas_globals_or_nonlinear_anim(expr, ctx, true) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    false
}

fn stmts_mutate_any_path(stmts: &[Stmt], outer_paths: &BTreeSet<String>) -> bool {
    for s in stmts {
        match s {
            Stmt::Expr(Expr::Call { callee, .. }) => {
                if let Expr::Member { target, .. } = callee.as_ref() {
                    if let Expr::Ident(id, _) = target.as_ref() {
                        if outer_paths.contains(id) {
                            return true;
                        }
                    }
                }
            }
            Stmt::If { then_branch, else_branch, .. } => {
                if stmts_mutate_any_path(then_branch, outer_paths)
                    || stmts_mutate_any_path(else_branch, outer_paths)
                {
                    return true;
                }
            }
            Stmt::For { body, .. } => {
                if stmts_mutate_any_path(body, outer_paths) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn expr_list_uses_canvas_globals_or_nonlinear_anim_stmts(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(e) => expr_uses_canvas_globals_or_nonlinear_anim(e, ctx, false),
        Stmt::Prop(p) => p
            .init
            .as_ref()
            .is_some_and(|i| expr_uses_canvas_globals_or_nonlinear_anim(i, ctx, false)),
        _ => true,
    })
}

fn expr_uses_canvas_globals_or_nonlinear_anim(
    expr: &Expr,
    ctx: &ExprLowerContext,
    is_top_draw_call: bool,
) -> bool {
    match expr {
        Expr::Ident(n, _) => {
            if matches!(n.as_str(), "t" | "frame" | "pointer" | "scratch" | "ctx" | "drawContext") {
                return true;
            }
            if !is_top_draw_call && ctx.infinite_anims.contains_key(n) {
                return true;
            }
            false
        }
        Expr::Member { target, name, .. } => {
            if name == "nativeCanvas" {
                return true;
            }
            expr_uses_canvas_globals_or_nonlinear_anim(target, ctx, false)
        }
        Expr::Call { callee, args, trailing_lambda, .. } => {
            let cname = callee_short_name(callee).unwrap_or("");
            let allows_direct_anim_arg =
                is_top_draw_call || matches!(cname, "Offset" | "Size" | "CornerRadius" | "Stroke");
            if expr_uses_canvas_globals_or_nonlinear_anim(callee, ctx, false) {
                return true;
            }
            for a in args {
                if allows_direct_anim_arg {
                    if let Expr::Ident(id, _) = &a.value {
                        if ctx.infinite_anims.contains_key(id) {
                            continue;
                        }
                    }
                }
                let child_top = is_top_draw_call
                    && matches!(
                        cname,
                        "drawCircle"
                            | "drawRect"
                            | "drawRoundRect"
                            | "drawOval"
                            | "drawLine"
                            | "drawArc"
                            | "drawPath"
                            | "rotate"
                            | "scale"
                            | "translate"
                    );
                if expr_uses_canvas_globals_or_nonlinear_anim(&a.value, ctx, child_top) {
                    return true;
                }
            }
            if let Some(tl) = trailing_lambda {
                let inner_is_group =
                    matches!(cname, "rotate" | "scale" | "translate" | "inset" | "withTransform");
                if inner_is_group {
                    if cname == "withTransform" {
                        if let Some(t_arg) = args.first() {
                            if let Expr::Lambda(t_lam) = &t_arg.value {
                                if expr_list_uses_canvas_globals_or_nonlinear_anim_stmts(
                                    &t_lam.body,
                                    ctx,
                                ) {
                                    return true;
                                }
                            }
                        }
                    }
                    if stmts_require_immediate_canvas(&tl.body, ctx, &BTreeSet::new()) {
                        return true;
                    }
                } else if expr_list_uses_canvas_globals_or_nonlinear_anim_stmts(&tl.body, ctx) {
                    return true;
                }
            }
            false
        }
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            expr_uses_canvas_globals_or_nonlinear_anim(left, ctx, false)
                || expr_uses_canvas_globals_or_nonlinear_anim(right, ctx, false)
        }
        Expr::Unary { expr: inner, .. }
        | Expr::TypeCast { expr: inner, .. }
        | Expr::IsCheck { expr: inner, .. } => {
            expr_uses_canvas_globals_or_nonlinear_anim(inner, ctx, false)
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            expr_uses_canvas_globals_or_nonlinear_anim(cond, ctx, false)
                || expr_list_uses_canvas_globals_or_nonlinear_anim_stmts(then_branch, ctx)
                || expr_list_uses_canvas_globals_or_nonlinear_anim_stmts(else_branch, ctx)
        }
        _ => false,
    }
}

fn exec_draw_scope_svg_stmts(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    paths: &mut std::collections::BTreeMap<String, Vec<SvgPathSeg>>,
    builder: &mut SvgDrawBuilder,
    indent: usize,
) -> Option<Vec<String>> {
    let pad = " ".repeat(indent);
    let mut out = Vec::new();

    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                let Some(init) = &prop.init else {
                    continue;
                };
                if let Expr::Call { callee, args, trailing_lambda, .. } = init {
                    if is_path_ctor_call(callee, args, trailing_lambda.as_deref()) {
                        paths.insert(prop.name.clone(), Vec::new());
                        continue;
                    }
                    if is_path_apply_call(callee) {
                        let mut segs = Vec::new();
                        if let Some(tl) = trailing_lambda {
                            collect_svg_path_apply_stmts(&tl.body, ctx, &mut segs)?;
                        }
                        paths.insert(prop.name.clone(), segs);
                        continue;
                    }
                    if callee_short_name(callee)
                        .is_some_and(|n| matches!(n, "TextStyle" | "Stroke" | "measure"))
                    {
                        ctx.local_vars.remove(&prop.name);
                        ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                        continue;
                    }
                }
                let val_js = ctx.lower_expr(init);
                ctx.local_vars.remove(&prop.name);
                ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                ctx.expr_aliases.insert(prop.name.clone(), init.clone());
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, ctx) {
                    let branch = if b { then_branch } else { else_branch };
                    let mut b_ctx = ctx.clone();
                    let mut b_paths = paths.clone();
                    out.extend(exec_draw_scope_svg_stmts(
                        branch,
                        &mut b_ctx,
                        &mut b_paths,
                        builder,
                        indent,
                    )?);
                } else {
                    let cond_js = ctx.lower_expr(cond);
                    let mut t_ctx = ctx.clone();
                    let mut t_paths = paths.clone();
                    let t_lines = exec_draw_scope_svg_stmts(
                        then_branch,
                        &mut t_ctx,
                        &mut t_paths,
                        builder,
                        0,
                    )?;
                    let wrap = |lines: &[String]| -> String {
                        if lines.len() == 1 {
                            lines[0].trim().to_string()
                        } else {
                            format!("<g>{}</g>", lines.join(" "))
                        }
                    };
                    if else_branch.is_empty() {
                        out.push(format!("{pad}{{{cond_js} && {}}}", wrap(&t_lines)));
                    } else {
                        let mut e_ctx = ctx.clone();
                        let mut e_paths = paths.clone();
                        let e_lines = exec_draw_scope_svg_stmts(
                            else_branch,
                            &mut e_ctx,
                            &mut e_paths,
                            builder,
                            0,
                        )?;
                        out.push(format!(
                            "{pad}{{{cond_js} ? {} : {}}}",
                            wrap(&t_lines),
                            wrap(&e_lines)
                        ));
                    }
                }
            }
            Stmt::For { vars, iterable, body, .. } => {
                if vars.len() != 1 {
                    return None;
                }
                let var_name = &vars[0];
                let items = eval_static_svg_loop_items(iterable, ctx)?;
                if items.len() > 64 {
                    return None;
                }
                for item_expr in items {
                    let mut iter_ctx = ctx.clone();
                    let v_js = ctx.lower_expr(&item_expr);
                    iter_ctx.local_vars.remove(var_name);
                    iter_ctx.aliases.insert(var_name.clone(), format!("({v_js})"));
                    iter_ctx.expr_aliases.insert(var_name.clone(), item_expr);
                    let mut iter_paths = paths.clone();
                    out.extend(exec_draw_scope_svg_stmts(
                        body,
                        &mut iter_ctx,
                        &mut iter_paths,
                        builder,
                        indent,
                    )?);
                }
            }
            Stmt::Expr(expr) => {
                if let Some(loop_stmt) = crate::lower::try_desugar_loop_call_stmt(expr) {
                    out.extend(exec_draw_scope_svg_stmts(
                        &[loop_stmt],
                        ctx,
                        paths,
                        builder,
                        indent,
                    )?);
                    continue;
                }
                let Expr::Call { callee, args, trailing_lambda, .. } = expr else {
                    return None;
                };
                if let Expr::Member { target, name, .. } = callee.as_ref() {
                    if let Expr::Ident(recv, _) = target.as_ref() {
                        if let Some(segs) = paths.get_mut(recv) {
                            append_svg_path_method(name, args, ctx, segs)?;
                            continue;
                        }
                    }
                    return None;
                }
                let Expr::Ident(fn_name, _) = callee.as_ref() else {
                    return None;
                };
                out.extend(lower_draw_scope_svg_call(
                    fn_name,
                    args,
                    trailing_lambda.as_deref(),
                    ctx,
                    paths,
                    builder,
                    indent,
                )?);
            }
            _ => return None,
        }
    }
    Some(out)
}

fn eval_static_svg_loop_items(iterable: &Expr, ctx: &ExprLowerContext) -> Option<Vec<Expr>> {
    if let Some(range) = crate::expr::const_fold::eval_static_int_range_with_ctx(iterable, ctx) {
        if range.len() <= 64 {
            return Some(range.into_iter().map(|i| Expr::IntLit(i, iterable.span())).collect());
        }
        return None;
    }
    let res = ctx.resolve_expr(iterable);
    if let Expr::Call { callee, args, .. } = res {
        if matches!(
            callee_short_name(callee),
            Some("listOf" | "arrayOf" | "floatArrayOf" | "intArrayOf")
        ) {
            return Some(args.iter().map(|a| a.value.clone()).collect());
        }
    }
    None
}

fn collect_svg_path_apply_stmts(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    segs: &mut Vec<SvgPathSeg>,
) -> Option<()> {
    let mut local_ctx = ctx.clone();
    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    let val_js = local_ctx.lower_expr(init);
                    local_ctx.local_vars.remove(&prop.name);
                    local_ctx.aliases.insert(prop.name.clone(), format!("({val_js})"));
                    local_ctx.expr_aliases.insert(prop.name.clone(), init.clone());
                }
            }
            Stmt::Expr(Expr::Call { callee, args, .. }) => {
                let name = callee_short_name(callee)?;
                append_svg_path_method(name, args, &local_ctx, segs)?;
            }
            _ => return None,
        }
    }
    Some(())
}

fn fmt_path_coord(expr: &Expr, ctx: &ExprLowerContext) -> SvgPathSeg {
    if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(expr, ctx) {
        SvgPathSeg { is_static: true, piece: fmt_clean_num(fv) }
    } else {
        SvgPathSeg { is_static: false, piece: format!("${{{}}}", ctx.lower_expr(expr)) }
    }
}

fn append_svg_path_method(
    method: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    segs: &mut Vec<SvgPathSeg>,
) -> Option<()> {
    let c =
        |idx: usize| -> Option<SvgPathSeg> { args.get(idx).map(|a| fmt_path_coord(&a.value, ctx)) };
    let join_segs = |cmd: &str, parts: &[SvgPathSeg]| -> SvgPathSeg {
        let is_static = parts.iter().all(|p| p.is_static);
        let joined = parts.iter().map(|p| p.piece.as_str()).collect::<Vec<_>>().join(" ");
        SvgPathSeg { is_static, piece: format!("{cmd} {joined}") }
    };
    match method {
        "moveTo" => segs.push(join_segs("M", &[c(0)?, c(1)?])),
        "relativeMoveTo" => segs.push(join_segs("m", &[c(0)?, c(1)?])),
        "lineTo" => segs.push(join_segs("L", &[c(0)?, c(1)?])),
        "relativeLineTo" => segs.push(join_segs("l", &[c(0)?, c(1)?])),
        "quadraticBezierTo" | "quadraticTo" => {
            segs.push(join_segs("Q", &[c(0)?, c(1)?, c(2)?, c(3)?]))
        }
        "relativeQuadraticBezierTo" | "relativeQuadraticTo" => {
            segs.push(join_segs("q", &[c(0)?, c(1)?, c(2)?, c(3)?]))
        }
        "cubicTo" => segs.push(join_segs("C", &[c(0)?, c(1)?, c(2)?, c(3)?, c(4)?, c(5)?])),
        "relativeCubicTo" => segs.push(join_segs("c", &[c(0)?, c(1)?, c(2)?, c(3)?, c(4)?, c(5)?])),
        "close" => segs.push(SvgPathSeg { is_static: true, piece: "Z".to_string() }),
        "reset" => segs.clear(),
        _ => return None,
    }
    Some(())
}

fn format_svg_path_d_attr(segs: &[SvgPathSeg]) -> String {
    if segs.iter().all(|s| s.is_static) {
        let raw = segs.iter().map(|s| s.piece.as_str()).collect::<Vec<_>>().join(" ");
        format!("\"{}\"", escape_jsx_double_quoted(&raw))
    } else {
        let raw = segs.iter().map(|s| s.piece.as_str()).collect::<Vec<_>>().join(" ");
        format!("{{`{raw}`}}")
    }
}

fn format_smil_animate_tag(attr_name: &str, spec: &crate::expr::InfiniteAnimSpec) -> String {
    let begin_attr = if spec.delay_ms > 0 {
        format!(" begin=\"{}s\"", fmt_clean_num((spec.delay_ms as f64) / 1000.0))
    } else {
        String::new()
    };
    if spec.reverse {
        let cycle_s = fmt_clean_num(((spec.duration_ms * 2) as f64) / 1000.0);
        format!(
            "<animate attributeName=\"{attr_name}\" values=\"{};{};{}\" dur=\"{cycle_s}s\"{begin_attr} repeatCount=\"indefinite\" />",
            spec.initial_value, spec.target_value, spec.initial_value
        )
    } else {
        let dur_s = fmt_clean_num((spec.duration_ms as f64) / 1000.0);
        format!(
            "<animate attributeName=\"{attr_name}\" from=\"{}\" to=\"{}\" dur=\"{dur_s}s\"{begin_attr} repeatCount=\"indefinite\" />",
            spec.initial_value, spec.target_value
        )
    }
}

fn fmt_svg_num_with_anim(
    expr: &Expr,
    attr_name: &str,
    ctx: &ExprLowerContext,
    anims: &mut Vec<String>,
) -> String {
    if let Expr::Ident(id, _) = expr {
        if let Some(spec) = ctx.infinite_anims.get(id) {
            anims.push(format_smil_animate_tag(attr_name, spec));
            return format!("{{{}}}", spec.initial_value);
        }
    }
    if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(expr, ctx) {
        return format!("{{{}}}", fmt_clean_num(fv));
    }
    format!("{{{}}}", ctx.lower_expr(expr))
}

fn extract_svg_offset_with_anim(
    expr: Option<&Expr>,
    def_x: &str,
    def_y: &str,
    attr_x: &str,
    attr_y: &str,
    ctx: &ExprLowerContext,
    anims: &mut Vec<String>,
) -> (String, String) {
    let Some(e) = expr else {
        return (format!("{{{def_x}}}"), format!("{{{def_y}}}"));
    };
    let resolved = ctx.resolve_expr(e);
    if let Expr::Call { callee, args, .. } = resolved {
        if callee_short_name(callee) == Some("Offset") {
            let x = find_arg(args, "x", Some(0))
                .map(|xe| fmt_svg_num_with_anim(xe, attr_x, ctx, anims))
                .unwrap_or_else(|| format!("{{{def_x}}}"));
            let y = find_arg(args, "y", Some(1))
                .map(|ye| fmt_svg_num_with_anim(ye, attr_y, ctx, anims))
                .unwrap_or_else(|| format!("{{{def_y}}}"));
            return (x, y);
        }
    }
    if let Expr::Member { name, .. } = resolved {
        if name == "Zero" {
            return ("{0}".to_string(), "{0}".to_string());
        }
    }
    let s = ctx.lower_expr(resolved);
    (format!("{{{s}.x}}"), format!("{{{s}.y}}"))
}

fn extract_svg_size_with_anim(
    expr: Option<&Expr>,
    ctx: &ExprLowerContext,
    anims: &mut Vec<String>,
) -> (String, String) {
    let def_w = ctx.aliases.get("size.width").cloned().unwrap_or_else(|| "300".to_string());
    let def_h = ctx.aliases.get("size.height").cloned().unwrap_or_else(|| "180".to_string());
    let Some(e) = expr else {
        return (format!("{{{def_w}}}"), format!("{{{def_h}}}"));
    };
    let resolved = ctx.resolve_expr(e);
    if let Expr::Call { callee, args, .. } = resolved {
        if callee_short_name(callee) == Some("Size") {
            let w = find_arg(args, "width", Some(0))
                .map(|we| fmt_svg_num_with_anim(we, "width", ctx, anims))
                .unwrap_or_else(|| format!("{{{def_w}}}"));
            let h = find_arg(args, "height", Some(1))
                .map(|he| fmt_svg_num_with_anim(he, "height", ctx, anims))
                .unwrap_or_else(|| format!("{{{def_h}}}"));
            return (w, h);
        }
    }
    let s = ctx.lower_expr(resolved);
    (format!("{{{s}.width}}"), format!("{{{s}.height}}"))
}

fn fmt_svg_color_or_brush_attr(
    args: &[CallArg],
    color_pos: Option<usize>,
    attr_name: &str,
    ctx: &ExprLowerContext,
    builder: &mut SvgDrawBuilder,
    anims: &mut Vec<String>,
) -> String {
    if let Some(c_expr) = find_arg(args, "color", color_pos) {
        if let Expr::Ident(id, _) = c_expr {
            if let Some(spec) = ctx.infinite_anims.get(id) {
                if spec.is_color {
                    anims.push(format_smil_animate_tag(attr_name, spec));
                    return format!("\"{}\"", escape_jsx_double_quoted(&spec.initial_value));
                }
            }
        }
        return fmt_svg_color_expr(c_expr, ctx);
    }
    if let Some(b_expr) = find_arg(args, "brush", color_pos) {
        if let Some(url_ref) = try_emit_svg_gradient_def(b_expr, ctx, builder) {
            return format!("\"{url_ref}\"");
        }
        return fmt_svg_color_expr(b_expr, ctx);
    }
    "\"#000000\"".to_string()
}

fn fmt_svg_color_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let res = ctx.resolve_expr(expr);
    if let Some(c) = try_lower_color_expr(res) {
        return format!("\"{}\"", escape_jsx_double_quoted(&c));
    }
    let c_val = crate::lower::styles::lower_color_style_val(res, ctx);
    if (c_val.starts_with('\'') && c_val.ends_with('\''))
        || (c_val.starts_with('"') && c_val.ends_with('"'))
    {
        format!("\"{}\"", escape_jsx_double_quoted(&c_val[1..c_val.len() - 1]))
    } else {
        format!("{{{c_val}}}")
    }
}

fn try_emit_svg_gradient_def(
    brush_expr: &Expr,
    ctx: &ExprLowerContext,
    builder: &mut SvgDrawBuilder,
) -> Option<String> {
    let Expr::Call { callee, args, .. } = ctx.resolve_expr(brush_expr) else {
        return None;
    };
    let method = callee_short_name(callee)?;
    let colors_expr = find_arg(args, "colors", Some(0))?;
    let Expr::Call { callee: lc, args: l_args, .. } = ctx.resolve_expr(colors_expr) else {
        return None;
    };
    if !matches!(callee_short_name(lc), Some("listOf" | "mutableListOf" | "arrayOf"))
        || l_args.is_empty()
    {
        return None;
    }
    if l_args.len() == 1 {
        let single = fmt_svg_color_expr(&l_args[0].value, ctx);
        return Some(single.trim_matches('"').to_string());
    }
    let grad_id = format!("ae_grad_{}", builder.next_grad_id);
    builder.next_grad_id += 1;
    let n = l_args.len() - 1;
    let stops: Vec<String> = l_args
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let pct = fmt_clean_num((i as f64) * 100.0 / (n as f64));
            let col = fmt_svg_color_expr(&a.value, ctx);
            format!("<stop offset=\"{pct}%\" stopColor={col} />")
        })
        .collect();

    let vb_w: f64 = ctx.aliases.get("size.width").and_then(|s| s.parse().ok()).unwrap_or(300.0);
    let vb_h: f64 = ctx.aliases.get("size.height").and_then(|s| s.parse().ok()).unwrap_or(180.0);

    match method {
        "horizontalGradient" => {
            builder.defs.push(format!(
                "<linearGradient id=\"{grad_id}\" x1=\"0%\" y1=\"0%\" x2=\"100%\" y2=\"0%\">{}</linearGradient>",
                stops.join("")
            ));
        }
        "verticalGradient" => {
            builder.defs.push(format!(
                "<linearGradient id=\"{grad_id}\" x1=\"0%\" y1=\"0%\" x2=\"0%\" y2=\"100%\">{}</linearGradient>",
                stops.join("")
            ));
        }
        "linearGradient" => {
            let mut dummy = Vec::new();
            let (x1, y1) = extract_svg_offset_with_anim(
                find_arg(args, "start", Some(1)),
                "0",
                "0",
                "x1",
                "y1",
                ctx,
                &mut dummy,
            );
            let (x2, y2) = extract_svg_offset_with_anim(
                find_arg(args, "end", Some(2)),
                &fmt_clean_num(vb_w),
                &fmt_clean_num(vb_h),
                "x2",
                "y2",
                ctx,
                &mut dummy,
            );
            builder.defs.push(format!(
                "<linearGradient id=\"{grad_id}\" gradientUnits=\"userSpaceOnUse\" x1={x1} y1={y1} x2={x2} y2={y2}>{}</linearGradient>",
                stops.join("")
            ));
        }
        "radialGradient" | "sweepGradient" => {
            builder.defs.push(format!(
                "<radialGradient id=\"{grad_id}\" cx=\"50%\" cy=\"50%\" r=\"50%\">{}</radialGradient>",
                stops.join("")
            ));
        }
        _ => return None,
    }
    Some(format!("url(#{grad_id})"))
}

fn parse_svg_draw_style(
    style_expr: Option<&Expr>,
    ctx: &ExprLowerContext,
) -> Option<SvgStrokeSpec> {
    let res = ctx.resolve_expr(style_expr?);
    if callee_short_name(res) == Some("Fill") {
        return None;
    }
    let Expr::Call { callee, args, .. } = res else {
        return None;
    };
    if callee_short_name(callee) != Some("Stroke") {
        return None;
    }
    let mut anims = Vec::new();
    let width = find_arg(args, "width", Some(0))
        .map(|w| fmt_svg_num_with_anim(w, "stroke-width", ctx, &mut anims))
        .unwrap_or_else(|| "{1}".to_string());
    let cap = find_arg(args, "cap", Some(2)).and_then(|c| parse_stroke_cap(c, ctx));
    let join = find_arg(args, "join", Some(3)).and_then(|j| parse_stroke_join(j, ctx));
    let mut dash_array = None;
    let mut dash_offset = None;
    if let Some(pe) = find_arg(args, "pathEffect", Some(4)) {
        if let Expr::Call { callee: pc, args: pa, .. } = ctx.resolve_expr(pe) {
            if callee_short_name(pc) == Some("dashPathEffect") {
                if let Some(intervals) = find_arg(pa, "intervals", Some(0)) {
                    if let Expr::Call { args: ia, .. } = ctx.resolve_expr(intervals) {
                        let nums: Vec<String> = ia
                            .iter()
                            .filter_map(|x| {
                                crate::expr::const_fold::eval_const_float_with_ctx(&x.value, ctx)
                                    .map(fmt_clean_num)
                            })
                            .collect();
                        if !nums.is_empty() {
                            dash_array = Some(nums.join(" "));
                        }
                    }
                }
                if let Some(ph) = find_arg(pa, "phase", Some(1)) {
                    if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(ph, ctx) {
                        if fv != 0.0 {
                            dash_offset = Some(fmt_clean_num(fv));
                        }
                    }
                }
            }
        }
    }
    Some(SvgStrokeSpec { width, cap, join, dash_array, dash_offset, anims })
}

fn parse_stroke_cap(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let name = match ctx.resolve_expr(expr) {
        Expr::Member { name, .. } | Expr::Ident(name, _) => name.as_str(),
        _ => return None,
    };
    match name {
        "Round" => Some("round".to_string()),
        "Square" => Some("square".to_string()),
        "Butt" => Some("butt".to_string()),
        _ => None,
    }
}

fn parse_stroke_join(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let name = match ctx.resolve_expr(expr) {
        Expr::Member { name, .. } | Expr::Ident(name, _) => name.as_str(),
        _ => return None,
    };
    match name {
        "Round" => Some("round".to_string()),
        "Bevel" => Some("bevel".to_string()),
        "Miter" => Some("miter".to_string()),
        _ => None,
    }
}

fn append_paint_and_alpha_attrs(
    args: &[CallArg],
    color_pos: Option<usize>,
    style_pos: Option<usize>,
    alpha_pos: Option<usize>,
    ctx: &ExprLowerContext,
    builder: &mut SvgDrawBuilder,
    attrs: &mut Vec<String>,
    anims: &mut Vec<String>,
) {
    let stroke_opt = parse_svg_draw_style(find_arg(args, "style", style_pos), ctx);
    if let Some(st) = stroke_opt {
        let col = fmt_svg_color_or_brush_attr(args, color_pos, "stroke", ctx, builder, anims);
        attrs.push(format!("stroke={col}"));
        attrs.push(format!("strokeWidth={}", st.width));
        attrs.push("fill=\"none\"".to_string());
        if let Some(cap) = st.cap {
            attrs.push(format!("strokeLinecap=\"{cap}\""));
        }
        if let Some(join) = st.join {
            attrs.push(format!("strokeLinejoin=\"{join}\""));
        }
        if let Some(da) = st.dash_array {
            attrs.push(format!("strokeDasharray=\"{da}\""));
        }
        if let Some(doff) = st.dash_offset {
            attrs.push(format!("strokeDashoffset=\"{doff}\""));
        }
        anims.extend(st.anims);
    } else {
        let col = fmt_svg_color_or_brush_attr(args, color_pos, "fill", ctx, builder, anims);
        attrs.push(format!("fill={col}"));
    }
    if let Some(alpha_e) = find_arg(args, "alpha", alpha_pos) {
        let skip = crate::expr::const_fold::eval_const_float_with_ctx(alpha_e, ctx)
            .is_some_and(|v| (v - 1.0).abs() < 1e-9);
        if !skip {
            let op = fmt_svg_num_with_anim(alpha_e, "opacity", ctx, anims);
            attrs.push(format!("opacity={op}"));
        }
    }
}

fn finish_svg_shape_tag(
    pad: &str,
    tag: &str,
    attrs: &[String],
    anims: &[String],
    indent: usize,
) -> Vec<String> {
    let attr_str = if attrs.is_empty() { String::new() } else { format!(" {}", attrs.join(" ")) };
    if anims.is_empty() {
        vec![format!("{pad}<{tag}{attr_str} />")]
    } else {
        let inner_pad = " ".repeat(indent + 2);
        let mut out = vec![format!("{pad}<{tag}{attr_str}>")];
        for a in anims {
            out.push(format!("{inner_pad}{a}"));
        }
        out.push(format!("{pad}</{tag}>"));
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_draw_scope_svg_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    paths: &std::collections::BTreeMap<String, Vec<SvgPathSeg>>,
    builder: &mut SvgDrawBuilder,
    indent: usize,
) -> Option<Vec<String>> {
    let pad = " ".repeat(indent);
    match fn_name {
        "drawLine" => {
            let mut anims = Vec::new();
            let col =
                fmt_svg_color_or_brush_attr(args, Some(0), "stroke", ctx, builder, &mut anims);
            let def_w = ctx.aliases.get("size.width").cloned().unwrap_or_else(|| "300".to_string());
            let def_h =
                ctx.aliases.get("size.height").cloned().unwrap_or_else(|| "180".to_string());
            let (x1, y1) = extract_svg_offset_with_anim(
                find_arg(args, "start", Some(1)),
                "0",
                "0",
                "x1",
                "y1",
                ctx,
                &mut anims,
            );
            let (x2, y2) = extract_svg_offset_with_anim(
                find_arg(args, "end", Some(2)),
                &def_w,
                &def_h,
                "x2",
                "y2",
                ctx,
                &mut anims,
            );
            let sw = find_arg(args, "strokeWidth", Some(3))
                .map(|e| fmt_svg_num_with_anim(e, "stroke-width", ctx, &mut anims))
                .unwrap_or_else(|| "{1}".to_string());
            let mut attrs = vec![
                format!("x1={x1}"),
                format!("y1={y1}"),
                format!("x2={x2}"),
                format!("y2={y2}"),
                format!("stroke={col}"),
                format!("strokeWidth={sw}"),
            ];
            if let Some(cap) = find_arg(args, "cap", Some(4)).and_then(|c| parse_stroke_cap(c, ctx))
            {
                attrs.push(format!("strokeLinecap=\"{cap}\""));
            }
            if let Some(alpha_e) = find_arg(args, "alpha", Some(6)) {
                if !crate::expr::const_fold::eval_const_float_with_ctx(alpha_e, ctx)
                    .is_some_and(|v| (v - 1.0).abs() < 1e-9)
                {
                    let op = fmt_svg_num_with_anim(alpha_e, "opacity", ctx, &mut anims);
                    attrs.push(format!("opacity={op}"));
                }
            }
            Some(finish_svg_shape_tag(&pad, "line", &attrs, &anims, indent))
        }
        "drawRect" => {
            let mut anims = Vec::new();
            let (x, y) = extract_svg_offset_with_anim(
                find_arg(args, "topLeft", Some(1)),
                "0",
                "0",
                "x",
                "y",
                ctx,
                &mut anims,
            );
            let (w, h) =
                extract_svg_size_with_anim(find_arg(args, "size", Some(2)), ctx, &mut anims);
            let mut attrs = vec![
                format!("x={x}"),
                format!("y={y}"),
                format!("width={w}"),
                format!("height={h}"),
            ];
            append_paint_and_alpha_attrs(
                args,
                Some(0),
                Some(4),
                Some(3),
                ctx,
                builder,
                &mut attrs,
                &mut anims,
            );
            Some(finish_svg_shape_tag(&pad, "rect", &attrs, &anims, indent))
        }
        "drawRoundRect" => {
            let mut anims = Vec::new();
            let (x, y) = extract_svg_offset_with_anim(
                find_arg(args, "topLeft", Some(1)),
                "0",
                "0",
                "x",
                "y",
                ctx,
                &mut anims,
            );
            let (w, h) =
                extract_svg_size_with_anim(find_arg(args, "size", Some(2)), ctx, &mut anims);
            let mut attrs = vec![
                format!("x={x}"),
                format!("y={y}"),
                format!("width={w}"),
                format!("height={h}"),
            ];
            append_paint_and_alpha_attrs(
                args,
                Some(0),
                Some(4),
                Some(5),
                ctx,
                builder,
                &mut attrs,
                &mut anims,
            );
            if let Some(cr_expr) = find_arg(args, "cornerRadius", Some(3)) {
                let (rx, ry) = extract_svg_corner_radius(cr_expr, ctx, &mut anims);
                attrs.push(format!("rx={rx}"));
                if let Some(ry_v) = ry {
                    attrs.push(format!("ry={ry_v}"));
                }
            }
            Some(finish_svg_shape_tag(&pad, "rect", &attrs, &anims, indent))
        }
        "drawCircle" => {
            let mut anims = Vec::new();
            let cx_def = ctx.aliases.get("center.x").cloned().unwrap_or_else(|| "150".to_string());
            let cy_def = ctx.aliases.get("center.y").cloned().unwrap_or_else(|| "90".to_string());
            let r_def = ctx
                .aliases
                .get("size.minDimension")
                .and_then(|s| s.parse::<f64>().ok())
                .map(|m| fmt_clean_num(m / 2.0))
                .unwrap_or_else(|| "50".to_string());
            let (cx, cy) = extract_svg_offset_with_anim(
                find_arg(args, "center", Some(2)),
                &cx_def,
                &cy_def,
                "cx",
                "cy",
                ctx,
                &mut anims,
            );
            let r = find_arg(args, "radius", Some(1))
                .map(|re| fmt_svg_num_with_anim(re, "r", ctx, &mut anims))
                .unwrap_or_else(|| format!("{{{r_def}}}"));
            let mut attrs = vec![format!("cx={cx}"), format!("cy={cy}"), format!("r={r}")];
            append_paint_and_alpha_attrs(
                args,
                Some(0),
                Some(4),
                Some(3),
                ctx,
                builder,
                &mut attrs,
                &mut anims,
            );
            Some(finish_svg_shape_tag(&pad, "circle", &attrs, &anims, indent))
        }
        "drawOval" => {
            let mut anims = Vec::new();
            let tx = find_arg(args, "topLeft", Some(1));
            let sz = find_arg(args, "size", Some(2));
            let (x0, y0) = calc_static_or_js_offset(tx, 0.0, 0.0, ctx);
            let def_w =
                ctx.aliases.get("size.width").and_then(|s| s.parse::<f64>().ok()).unwrap_or(300.0);
            let def_h =
                ctx.aliases.get("size.height").and_then(|s| s.parse::<f64>().ok()).unwrap_or(180.0);
            let (sw, sh) = calc_static_or_js_size(sz, def_w, def_h, ctx);
            let cx = add_half_dim(&x0, &sw);
            let cy = add_half_dim(&y0, &sh);
            let rx = half_dim(&sw);
            let ry = half_dim(&sh);
            let mut attrs = vec![
                format!("cx={cx}"),
                format!("cy={cy}"),
                format!("rx={rx}"),
                format!("ry={ry}"),
            ];
            append_paint_and_alpha_attrs(
                args,
                Some(0),
                Some(4),
                Some(3),
                ctx,
                builder,
                &mut attrs,
                &mut anims,
            );
            Some(finish_svg_shape_tag(&pad, "ellipse", &attrs, &anims, indent))
        }
        "drawArc" => {
            let mut anims = Vec::new();
            let start_deg = find_arg(args, "startAngle", Some(1))
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))?;
            let sweep_deg = find_arg(args, "sweepAngle", Some(2))
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))?;
            let use_center = find_arg(args, "useCenter", Some(3))
                .and_then(|e| crate::expr::const_fold::eval_static_bool(e, ctx))
                .unwrap_or(false);
            let (Some(x), Some(y)) =
                extract_static_offset_pair(find_arg(args, "topLeft", Some(4)), 0.0, 0.0, ctx)
            else {
                return None;
            };
            let def_w =
                ctx.aliases.get("size.width").and_then(|s| s.parse::<f64>().ok()).unwrap_or(300.0);
            let def_h =
                ctx.aliases.get("size.height").and_then(|s| s.parse::<f64>().ok()).unwrap_or(180.0);
            let (Some(w), Some(h)) =
                extract_static_size_pair(find_arg(args, "size", Some(5)), def_w, def_h, ctx)
            else {
                return None;
            };
            let rx = w / 2.0;
            let ry = h / 2.0;
            let cx = x + rx;
            let cy = y + ry;
            if sweep_deg.abs() >= 359.999 {
                let mut attrs = vec![
                    format!("cx={{{}}}", fmt_clean_num(cx)),
                    format!("cy={{{}}}", fmt_clean_num(cy)),
                    format!("rx={{{}}}", fmt_clean_num(rx)),
                    format!("ry={{{}}}", fmt_clean_num(ry)),
                ];
                append_paint_and_alpha_attrs(
                    args,
                    Some(0),
                    Some(7),
                    Some(6),
                    ctx,
                    builder,
                    &mut attrs,
                    &mut anims,
                );
                return Some(finish_svg_shape_tag(&pad, "ellipse", &attrs, &anims, indent));
            }
            let s_rad = start_deg.to_radians();
            let e_rad = (start_deg + sweep_deg).to_radians();
            let sx = cx + rx * s_rad.cos();
            let sy = cy + ry * s_rad.sin();
            let ex = cx + rx * e_rad.cos();
            let ey = cy + ry * e_rad.sin();
            let large_arc = if sweep_deg.abs() > 180.0 { 1 } else { 0 };
            let sweep_flag = if sweep_deg >= 0.0 { 1 } else { 0 };
            let d = if use_center {
                format!(
                    "M {} {} L {} {} A {} {} 0 {} {} {} {} Z",
                    fmt_clean_num(cx),
                    fmt_clean_num(cy),
                    fmt_clean_num(sx),
                    fmt_clean_num(sy),
                    fmt_clean_num(rx),
                    fmt_clean_num(ry),
                    large_arc,
                    sweep_flag,
                    fmt_clean_num(ex),
                    fmt_clean_num(ey)
                )
            } else {
                format!(
                    "M {} {} A {} {} 0 {} {} {} {}",
                    fmt_clean_num(sx),
                    fmt_clean_num(sy),
                    fmt_clean_num(rx),
                    fmt_clean_num(ry),
                    large_arc,
                    sweep_flag,
                    fmt_clean_num(ex),
                    fmt_clean_num(ey)
                )
            };
            let mut attrs = vec![format!("d=\"{d}\"")];
            append_paint_and_alpha_attrs(
                args,
                Some(0),
                Some(7),
                Some(6),
                ctx,
                builder,
                &mut attrs,
                &mut anims,
            );
            Some(finish_svg_shape_tag(&pad, "path", &attrs, &anims, indent))
        }
        "drawPath" => {
            let mut anims = Vec::new();
            let path_expr = find_arg(args, "path", Some(0))?;
            let segs = match path_expr {
                Expr::Ident(pvar, _) => paths.get(pvar)?.clone(),
                other => {
                    let res = ctx.resolve_expr(other);
                    if let Expr::Call { callee, trailing_lambda: Some(ptl), .. } = res {
                        if is_path_apply_call(callee) {
                            let mut inline_segs = Vec::new();
                            collect_svg_path_apply_stmts(&ptl.body, ctx, &mut inline_segs)?;
                            inline_segs
                        } else {
                            return None;
                        }
                    } else {
                        return None;
                    }
                }
            };
            let d_attr = format_svg_path_d_attr(&segs);
            let mut attrs = vec![format!("d={d_attr}")];
            append_paint_and_alpha_attrs(
                args,
                Some(1),
                Some(3),
                Some(2),
                ctx,
                builder,
                &mut attrs,
                &mut anims,
            );
            Some(finish_svg_shape_tag(&pad, "path", &attrs, &anims, indent))
        }
        "drawPoints" => {
            let mut anims = Vec::new();
            let pts_expr = find_arg(args, "points", Some(0))?;
            let Expr::Call { callee: lc, args: pt_args, .. } = ctx.resolve_expr(pts_expr) else {
                return None;
            };
            if !matches!(callee_short_name(lc), Some("listOf" | "arrayOf" | "mutableListOf")) {
                return None;
            }
            let mode = find_arg(args, "pointMode", Some(1))
                .and_then(|e| match ctx.resolve_expr(e) {
                    Expr::Member { name, .. } | Expr::Ident(name, _) => Some(name.as_str()),
                    _ => None,
                })
                .unwrap_or("Points");
            let col =
                fmt_svg_color_or_brush_attr(args, Some(2), "stroke", ctx, builder, &mut anims);
            let sw = find_arg(args, "strokeWidth", Some(3))
                .map(|e| fmt_svg_num_with_anim(e, "stroke-width", ctx, &mut anims))
                .unwrap_or_else(|| "{2}".to_string());
            match mode {
                "Polygon" => {
                    let mut coords = Vec::new();
                    for pa in pt_args {
                        let (Some(px), Some(py)) =
                            extract_static_offset_pair(Some(&pa.value), 0.0, 0.0, ctx)
                        else {
                            return None;
                        };
                        coords.push(format!("{},{}", fmt_clean_num(px), fmt_clean_num(py)));
                    }
                    let attrs = vec![
                        format!("points=\"{}\"", coords.join(" ")),
                        "fill=\"none\"".to_string(),
                        format!("stroke={col}"),
                        format!("strokeWidth={sw}"),
                    ];
                    Some(finish_svg_shape_tag(&pad, "polyline", &attrs, &anims, indent))
                }
                "Lines" => {
                    let mut lines = Vec::new();
                    for pair in pt_args.chunks(2) {
                        if pair.len() < 2 {
                            break;
                        }
                        let mut l_anims = Vec::new();
                        let (x1, y1) = extract_svg_offset_with_anim(
                            Some(&pair[0].value),
                            "0",
                            "0",
                            "x1",
                            "y1",
                            ctx,
                            &mut l_anims,
                        );
                        let (x2, y2) = extract_svg_offset_with_anim(
                            Some(&pair[1].value),
                            "0",
                            "0",
                            "x2",
                            "y2",
                            ctx,
                            &mut l_anims,
                        );
                        let attrs = vec![
                            format!("x1={x1}"),
                            format!("y1={y1}"),
                            format!("x2={x2}"),
                            format!("y2={y2}"),
                            format!("stroke={col}"),
                            format!("strokeWidth={sw}"),
                        ];
                        lines.extend(finish_svg_shape_tag(&pad, "line", &attrs, &l_anims, indent));
                    }
                    Some(lines)
                }
                _ => {
                    let r_val = find_arg(args, "strokeWidth", Some(3))
                        .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                        .map(|v| fmt_clean_num((v / 2.0).max(1.0)))
                        .unwrap_or_else(|| "2".to_string());
                    let fill_col = fmt_svg_color_or_brush_attr(
                        args,
                        Some(2),
                        "fill",
                        ctx,
                        builder,
                        &mut anims,
                    );
                    let mut circles = Vec::new();
                    for pa in pt_args {
                        let mut c_anims = Vec::new();
                        let (cx, cy) = extract_svg_offset_with_anim(
                            Some(&pa.value),
                            "0",
                            "0",
                            "cx",
                            "cy",
                            ctx,
                            &mut c_anims,
                        );
                        let attrs = vec![
                            format!("cx={cx}"),
                            format!("cy={cy}"),
                            format!("r={{{r_val}}}"),
                            format!("fill={fill_col}"),
                        ];
                        circles
                            .extend(finish_svg_shape_tag(&pad, "circle", &attrs, &c_anims, indent));
                    }
                    Some(circles)
                }
            }
        }
        "drawText" => lower_draw_scope_svg_text(args, ctx, &pad),
        "rotate" | "scale" | "translate" | "inset" | "withTransform" => {
            let inner_tl = trailing_lambda?;
            lower_draw_scope_svg_transform(fn_name, args, inner_tl, ctx, paths, builder, indent)
        }
        _ => None,
    }
}

fn extract_svg_corner_radius(
    expr: &Expr,
    ctx: &ExprLowerContext,
    anims: &mut Vec<String>,
) -> (String, Option<String>) {
    let res = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = res {
        if callee_short_name(callee) == Some("CornerRadius") {
            let rx = find_arg(args, "x", Some(0))
                .map(|e| fmt_svg_num_with_anim(e, "rx", ctx, anims))
                .unwrap_or_else(|| "{0}".to_string());
            let ry = find_arg(args, "y", Some(1)).and_then(|e| {
                let s = fmt_svg_num_with_anim(e, "ry", ctx, anims);
                if s != rx {
                    Some(s)
                } else {
                    None
                }
            });
            return (rx, ry);
        }
    }
    (fmt_svg_num_with_anim(res, "rx", ctx, anims), None)
}

fn extract_static_offset_pair(
    expr: Option<&Expr>,
    def_x: f64,
    def_y: f64,
    ctx: &ExprLowerContext,
) -> (Option<f64>, Option<f64>) {
    let Some(e) = expr else {
        return (Some(def_x), Some(def_y));
    };
    let res = ctx.resolve_expr(e);
    if let Expr::Call { callee, args, .. } = res {
        if callee_short_name(callee) == Some("Offset") {
            let x = find_arg(args, "x", Some(0))
                .and_then(|xe| crate::expr::const_fold::eval_const_float_with_ctx(xe, ctx));
            let y = find_arg(args, "y", Some(1))
                .and_then(|ye| crate::expr::const_fold::eval_const_float_with_ctx(ye, ctx));
            return (x, y);
        }
    }
    if matches!(res, Expr::Member { name, .. } if name == "Zero") {
        return (Some(0.0), Some(0.0));
    }
    (None, None)
}

fn extract_static_size_pair(
    expr: Option<&Expr>,
    def_w: f64,
    def_h: f64,
    ctx: &ExprLowerContext,
) -> (Option<f64>, Option<f64>) {
    let Some(e) = expr else {
        return (Some(def_w), Some(def_h));
    };
    let res = ctx.resolve_expr(e);
    if let Expr::Call { callee, args, .. } = res {
        if callee_short_name(callee) == Some("Size") {
            let w = find_arg(args, "width", Some(0))
                .and_then(|we| crate::expr::const_fold::eval_const_float_with_ctx(we, ctx));
            let h = find_arg(args, "height", Some(1))
                .and_then(|he| crate::expr::const_fold::eval_const_float_with_ctx(he, ctx));
            return (w, h);
        }
    }
    (None, None)
}

enum NumOrJs {
    Num(f64),
    Js(String),
}

fn calc_static_or_js_offset(
    expr: Option<&Expr>,
    def_x: f64,
    def_y: f64,
    ctx: &ExprLowerContext,
) -> (NumOrJs, NumOrJs) {
    let (sx, sy) = extract_static_offset_pair(expr, def_x, def_y, ctx);
    if let (Some(x), Some(y)) = (sx, sy) {
        return (NumOrJs::Num(x), NumOrJs::Num(y));
    }
    let mut dummy = Vec::new();
    let (jx, jy) = extract_svg_offset_with_anim(expr, "0", "0", "x", "y", ctx, &mut dummy);
    (
        NumOrJs::Js(jx.trim_matches('{').trim_matches('}').to_string()),
        NumOrJs::Js(jy.trim_matches('{').trim_matches('}').to_string()),
    )
}

fn calc_static_or_js_size(
    expr: Option<&Expr>,
    def_w: f64,
    def_h: f64,
    ctx: &ExprLowerContext,
) -> (NumOrJs, NumOrJs) {
    let (sw, sh) = extract_static_size_pair(expr, def_w, def_h, ctx);
    if let (Some(w), Some(h)) = (sw, sh) {
        return (NumOrJs::Num(w), NumOrJs::Num(h));
    }
    let mut dummy = Vec::new();
    let (jw, jh) = extract_svg_size_with_anim(expr, ctx, &mut dummy);
    (
        NumOrJs::Js(jw.trim_matches('{').trim_matches('}').to_string()),
        NumOrJs::Js(jh.trim_matches('{').trim_matches('}').to_string()),
    )
}

fn half_dim(d: &NumOrJs) -> String {
    match d {
        NumOrJs::Num(v) => format!("{{{}}}", fmt_clean_num(v / 2.0)),
        NumOrJs::Js(s) => format!("{{({s}) / 2}}"),
    }
}

fn add_half_dim(pos: &NumOrJs, sz: &NumOrJs) -> String {
    match (pos, sz) {
        (NumOrJs::Num(p), NumOrJs::Num(s)) => format!("{{{}}}", fmt_clean_num(p + s / 2.0)),
        (NumOrJs::Num(0.0), NumOrJs::Js(s)) => format!("{{({s}) / 2}}"),
        (NumOrJs::Num(p), NumOrJs::Js(s)) => format!("{{{} + ({s}) / 2}}", fmt_clean_num(*p)),
        (NumOrJs::Js(p), NumOrJs::Num(s)) => format!("{{({p}) + {}}}", fmt_clean_num(s / 2.0)),
        (NumOrJs::Js(p), NumOrJs::Js(s)) => format!("{{({p}) + ({s}) / 2}}"),
    }
}

fn lower_draw_scope_svg_text(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    pad: &str,
) -> Option<Vec<String>> {
    // Support:
    // 1. `drawText(textMeasurer, text, topLeft, style, ..., size)` (stock Compose `TextMeasurer`)
    // 2. `drawText(textLayoutResult, color, topLeft, ...)` (pre-measured
    //    `textMeasurer.measure(...)`)
    // 3. `drawText(text, topLeft)` (2-arg convenience)
    let mut text_expr: Option<&Expr> = find_arg(args, "text", None);
    let mut style_expr: Option<&Expr> = find_arg(args, "style", None);
    let mut color_override: Option<&Expr> = find_arg(args, "color", None);
    let top_left_expr: Option<&Expr> = find_arg(args, "topLeft", None).or_else(|| {
        if args.len() == 2 && args[0].name.is_none() && args[1].name.is_none() {
            Some(&args[1].value)
        } else {
            None
        }
    });
    let size_expr: Option<&Expr> = find_arg(args, "size", None);

    if let Some(layout_arg) = find_arg(args, "textLayoutResult", None).or_else(|| {
        args.first().filter(|a| a.name.is_none()).and_then(|a| {
            let res = ctx.resolve_expr(&a.value);
            if matches!(res, Expr::Call { callee, .. } if callee_short_name(callee) == Some("measure"))
            {
                Some(res)
            } else {
                None
            }
        })
    }) {
        if let Expr::Call { args: m_args, .. } = ctx.resolve_expr(layout_arg) {
            if text_expr.is_none() {
                text_expr = find_arg(m_args, "text", Some(0));
            }
            if style_expr.is_none() {
                style_expr = find_arg(m_args, "style", Some(1));
            }
        }
    }

    if text_expr.is_none() {
        let unnamed: Vec<&Expr> =
            args.iter().filter(|a| a.name.is_none()).map(|a| &a.value).collect();
        if unnamed.len() >= 2 {
            // Positional `drawText(textMeasurer, "Q1", Offset(...), style)` vs `drawText("Q1",
            // Offset(...))`
            let first_res = ctx.resolve_expr(unnamed[0]);
            if matches!(first_res, Expr::StringLit(_, _) | Expr::StringTemplate(_, _)) {
                text_expr = Some(unnamed[0]);
            } else {
                text_expr = Some(unnamed[1]);
                if style_expr.is_none() && unnamed.len() >= 4 {
                    style_expr = Some(unnamed[3]);
                }
            }
        } else if unnamed.len() == 1 {
            text_expr = Some(unnamed[0]);
        }
    }

    let te = text_expr?;
    let te_unwrapped = match ctx.resolve_expr(te) {
        Expr::Call { callee, args: a_args, .. }
            if callee_short_name(callee) == Some("AnnotatedString") =>
        {
            a_args.first().map(|a| &a.value).unwrap_or(te)
        }
        _ => te,
    };

    let mut font_size_num = 12.0_f64;
    let mut font_size_attr: Option<String> = None;
    let mut fill_attr: Option<String> = None;
    let mut text_anchor: Option<&'static str> = None;
    let mut font_weight_attr: Option<String> = None;

    if let Some(se) = style_expr {
        if let Expr::Call { callee, args: s_args, .. } = ctx.resolve_expr(se) {
            if callee_short_name(callee) == Some("TextStyle") {
                if let Some(ce) = find_arg(s_args, "color", None) {
                    fill_attr = Some(fmt_svg_color_expr(ce, ctx));
                }
                if let Some(fse) = find_arg(s_args, "fontSize", None) {
                    if let Some(fv) = extract_sp_or_float(fse, ctx) {
                        font_size_num = fv;
                        font_size_attr = Some(format!("{{{}}}", fmt_clean_num(fv)));
                    }
                }
                if let Some(tae) = find_arg(s_args, "textAlign", None) {
                    if let Expr::Member { name, .. } | Expr::Ident(name, _) = ctx.resolve_expr(tae)
                    {
                        text_anchor = match name.as_str() {
                            "Center" => Some("middle"),
                            "End" | "Right" => Some("end"),
                            "Start" | "Left" => Some("start"),
                            _ => None,
                        };
                    }
                }
                if let Some(fwe) = find_arg(s_args, "fontWeight", None) {
                    if let Expr::Member { name, .. } = ctx.resolve_expr(fwe) {
                        let fw = match name.as_str() {
                            "Bold" => Some("700"),
                            "SemiBold" => Some("600"),
                            "Medium" => Some("500"),
                            _ => None,
                        };
                        if let Some(w) = fw {
                            font_weight_attr = Some(format!("\"{w}\""));
                        }
                    }
                }
            }
        }
    }
    if let Some(co) = color_override.take() {
        fill_attr = Some(fmt_svg_color_expr(co, ctx));
    }

    let (sx, sy) = extract_static_offset_pair(top_left_expr, 0.0, 0.0, ctx);
    let (sw_opt, _) = extract_static_size_pair(size_expr, 0.0, 0.0, ctx);
    let has_explicit_size = size_expr.is_some();

    let (x_attr, y_attr) = if let (Some(mut x), Some(y)) = (sx, sy) {
        if has_explicit_size {
            if let Some(box_w) = sw_opt {
                match text_anchor {
                    Some("middle") => x += box_w / 2.0,
                    Some("end") => x += box_w,
                    _ => {}
                }
            }
        }
        let baseline_y = y + font_size_num;
        (format!("{{{}}}", fmt_clean_num(x)), format!("{{{}}}", fmt_clean_num(baseline_y)))
    } else {
        let mut dummy = Vec::new();
        let (rx, ry) =
            extract_svg_offset_with_anim(top_left_expr, "0", "0", "x", "y", ctx, &mut dummy);
        let ry_inner = ry.trim_matches('{').trim_matches('}');
        (rx, format!("{{({ry_inner}) + {}}}", fmt_clean_num(font_size_num)))
    };

    let mut attrs = vec![format!("x={x_attr}"), format!("y={y_attr}")];
    if let Some(fill) = fill_attr {
        attrs.push(format!("fill={fill}"));
    }
    if let Some(fs) = font_size_attr {
        attrs.push(format!("fontSize={fs}"));
    }
    if let Some(fw) = font_weight_attr {
        attrs.push(format!("fontWeight={fw}"));
    }
    if let Some(anchor) = text_anchor {
        attrs.push(format!("textAnchor=\"{anchor}\""));
    }

    let content = match ctx.resolve_expr(te_unwrapped) {
        Expr::StringLit(s, _) => {
            if s.chars().any(|c| matches!(c, '<' | '>' | '{' | '}' | '&'))
                || s.starts_with(char::is_whitespace)
                || s.ends_with(char::is_whitespace)
            {
                format!("{{{}}}", quote_js_string(s))
            } else {
                s.clone()
            }
        }
        other => format!("{{{}}}", ctx.lower_expr(other)),
    };
    Some(vec![format!("{pad}<text {}>{content}</text>", attrs.join(" "))])
}

fn extract_sp_or_float(expr: &Expr, ctx: &ExprLowerContext) -> Option<f64> {
    let res = ctx.resolve_expr(expr);
    if let Expr::Member { target, name, .. } = res {
        if matches!(name.as_str(), "sp" | "dp") {
            return crate::expr::const_fold::eval_const_float_with_ctx(target, ctx);
        }
    }
    crate::expr::const_fold::eval_const_float_with_ctx(res, ctx)
}

fn lower_draw_scope_svg_transform(
    fn_name: &str,
    args: &[CallArg],
    inner_tl: &LambdaExpr,
    ctx: &ExprLowerContext,
    paths: &std::collections::BTreeMap<String, Vec<SvgPathSeg>>,
    builder: &mut SvgDrawBuilder,
    indent: usize,
) -> Option<Vec<String>> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 2);
    let mut g_ctx = ctx.clone();
    let mut g_paths = paths.clone();
    let mut transform_parts: Vec<String> = Vec::new();
    let mut anim_transforms: Vec<String> = Vec::new();

    match fn_name {
        "translate" => {
            let left = find_arg(args, "left", Some(0))
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                .unwrap_or(0.0);
            let top = find_arg(args, "top", Some(1))
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                .unwrap_or(0.0);
            transform_parts.push(format!(
                "translate({}, {})",
                fmt_clean_num(left),
                fmt_clean_num(top)
            ));
        }
        "rotate" => {
            let deg_expr = find_arg(args, "degrees", Some(0))?;
            let cx_def =
                ctx.aliases.get("center.x").and_then(|s| s.parse::<f64>().ok()).unwrap_or(150.0);
            let cy_def =
                ctx.aliases.get("center.y").and_then(|s| s.parse::<f64>().ok()).unwrap_or(90.0);
            let (Some(px), Some(py)) =
                extract_static_offset_pair(find_arg(args, "pivot", Some(1)), cx_def, cy_def, ctx)
            else {
                return None;
            };
            if let Expr::Ident(id, _) = deg_expr {
                if let Some(spec) = ctx.infinite_anims.get(id) {
                    let p_str = format!("{} {}", fmt_clean_num(px), fmt_clean_num(py));
                    let dur_s = if spec.reverse {
                        fmt_clean_num(((spec.duration_ms * 2) as f64) / 1000.0)
                    } else {
                        fmt_clean_num((spec.duration_ms as f64) / 1000.0)
                    };
                    let tag = if spec.reverse {
                        format!(
                            "<animateTransform attributeName=\"transform\" type=\"rotate\" values=\"{} {p_str};{} {p_str};{} {p_str}\" dur=\"{dur_s}s\" repeatCount=\"indefinite\" />",
                            spec.initial_value, spec.target_value, spec.initial_value
                        )
                    } else {
                        format!(
                            "<animateTransform attributeName=\"transform\" type=\"rotate\" from=\"{} {p_str}\" to=\"{} {p_str}\" dur=\"{dur_s}s\" repeatCount=\"indefinite\" />",
                            spec.initial_value, spec.target_value
                        )
                    };
                    anim_transforms.push(tag);
                }
            }
            if anim_transforms.is_empty() {
                let deg = crate::expr::const_fold::eval_const_float_with_ctx(deg_expr, ctx)?;
                transform_parts.push(format!(
                    "rotate({} {} {})",
                    fmt_clean_num(deg),
                    fmt_clean_num(px),
                    fmt_clean_num(py)
                ));
            }
        }
        "scale" => {
            let sx = find_arg(args, "scaleX", None)
                .or_else(|| find_arg(args, "scale", Some(0)))
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))?;
            let sy = find_arg(args, "scaleY", None)
                .or_else(|| {
                    if args.len() >= 2 && args[1].name.is_none() {
                        crate::expr::const_fold::eval_const_float_with_ctx(&args[1].value, ctx)
                            .map(|_| &args[1].value)
                    } else {
                        None
                    }
                })
                .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
                .unwrap_or(sx);
            let cx_def =
                ctx.aliases.get("center.x").and_then(|s| s.parse::<f64>().ok()).unwrap_or(150.0);
            let cy_def =
                ctx.aliases.get("center.y").and_then(|s| s.parse::<f64>().ok()).unwrap_or(90.0);
            let pivot_arg = find_arg(args, "pivot", None);
            if let Some(pe) = pivot_arg {
                let (Some(px), Some(py)) =
                    extract_static_offset_pair(Some(pe), cx_def, cy_def, ctx)
                else {
                    return None;
                };
                transform_parts.push(format!(
                    "translate({}, {}) scale({}, {}) translate({}, {})",
                    fmt_clean_num(px),
                    fmt_clean_num(py),
                    fmt_clean_num(sx),
                    fmt_clean_num(sy),
                    fmt_clean_num(-px),
                    fmt_clean_num(-py)
                ));
            } else {
                transform_parts.push(format!(
                    "scale({}, {})",
                    fmt_clean_num(sx),
                    fmt_clean_num(sy)
                ));
            }
        }
        "inset" => {
            let (left, top, right, bottom) = parse_inset_args(args, ctx)?;
            if left != 0.0 || top != 0.0 {
                transform_parts.push(format!(
                    "translate({}, {})",
                    fmt_clean_num(left),
                    fmt_clean_num(top)
                ));
            }
            let cur_w = g_ctx
                .aliases
                .get("size.width")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(300.0);
            let cur_h = g_ctx
                .aliases
                .get("size.height")
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(180.0);
            let nw = (cur_w - left - right).max(0.0);
            let nh = (cur_h - top - bottom).max(0.0);
            let dspan = crate::diag::Span::default();
            g_ctx.aliases.insert("size.width".to_string(), fmt_clean_num(nw));
            g_ctx.expr_aliases.insert("size.width".to_string(), Expr::FloatLit(nw, dspan));
            g_ctx.aliases.insert("size.height".to_string(), fmt_clean_num(nh));
            g_ctx.expr_aliases.insert("size.height".to_string(), Expr::FloatLit(nh, dspan));
            g_ctx.aliases.insert("center.x".to_string(), fmt_clean_num(nw / 2.0));
            g_ctx.expr_aliases.insert("center.x".to_string(), Expr::FloatLit(nw / 2.0, dspan));
            g_ctx.aliases.insert("center.y".to_string(), fmt_clean_num(nh / 2.0));
            g_ctx.expr_aliases.insert("center.y".to_string(), Expr::FloatLit(nh / 2.0, dspan));
        }
        "withTransform" => {
            let Expr::Lambda(t_lam) = &args.first()?.value else {
                return None;
            };
            for s in &t_lam.body {
                let Stmt::Expr(Expr::Call { callee: tc, args: ta, .. }) = s else {
                    return None;
                };
                let tname = callee_short_name(tc)?;
                match tname {
                    "translate" => {
                        let lx = find_arg(ta, "left", Some(0))
                            .and_then(|e| {
                                crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                            })
                            .unwrap_or(0.0);
                        let ty = find_arg(ta, "top", Some(1))
                            .and_then(|e| {
                                crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                            })
                            .unwrap_or(0.0);
                        transform_parts.push(format!(
                            "translate({}, {})",
                            fmt_clean_num(lx),
                            fmt_clean_num(ty)
                        ));
                    }
                    "rotate" => {
                        let deg = find_arg(ta, "degrees", Some(0)).and_then(|e| {
                            crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                        })?;
                        let cx_def = ctx
                            .aliases
                            .get("center.x")
                            .and_then(|s| s.parse::<f64>().ok())
                            .unwrap_or(150.0);
                        let cy_def = ctx
                            .aliases
                            .get("center.y")
                            .and_then(|s| s.parse::<f64>().ok())
                            .unwrap_or(90.0);
                        let (px, py) = extract_static_offset_pair(
                            find_arg(ta, "pivot", Some(1)),
                            cx_def,
                            cy_def,
                            ctx,
                        );
                        transform_parts.push(format!(
                            "rotate({} {} {})",
                            fmt_clean_num(deg),
                            fmt_clean_num(px?),
                            fmt_clean_num(py?)
                        ));
                    }
                    "scale" => {
                        let sx = find_arg(ta, "scaleX", Some(0)).and_then(|e| {
                            crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                        })?;
                        let sy = find_arg(ta, "scaleY", Some(1))
                            .and_then(|e| {
                                crate::expr::const_fold::eval_const_float_with_ctx(e, ctx)
                            })
                            .unwrap_or(sx);
                        transform_parts.push(format!(
                            "scale({}, {})",
                            fmt_clean_num(sx),
                            fmt_clean_num(sy)
                        ));
                    }
                    _ => return None,
                }
            }
        }
        _ => return None,
    }

    let children =
        exec_draw_scope_svg_stmts(&inner_tl.body, &mut g_ctx, &mut g_paths, builder, indent + 2)?;
    let t_attr = if transform_parts.is_empty() {
        String::new()
    } else {
        format!(" transform=\"{}\"", transform_parts.join(" "))
    };
    let mut out = vec![format!("{pad}<g{t_attr}>")];
    for at in anim_transforms {
        out.push(format!("{inner_pad}{at}"));
    }
    out.extend(children);
    out.push(format!("{pad}</g>"));
    Some(out)
}

fn parse_inset_args(args: &[CallArg], ctx: &ExprLowerContext) -> Option<(f64, f64, f64, f64)> {
    if args.len() == 1 && args[0].name.is_none() {
        let all = crate::expr::const_fold::eval_const_float_with_ctx(&args[0].value, ctx)?;
        return Some((all, all, all, all));
    }
    if args.len() == 2
        && args.iter().all(|a| {
            a.name.is_none() || matches!(a.name.as_deref(), Some("horizontal" | "vertical"))
        })
    {
        let h = find_arg(args, "horizontal", Some(0))
            .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
            .unwrap_or(0.0);
        let v = find_arg(args, "vertical", Some(1))
            .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
            .unwrap_or(0.0);
        return Some((h, v, h, v));
    }
    let l = find_arg(args, "left", Some(0))
        .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
        .unwrap_or(0.0);
    let t = find_arg(args, "top", Some(1))
        .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
        .unwrap_or(0.0);
    let r = find_arg(args, "right", Some(2))
        .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
        .unwrap_or(0.0);
    let b = find_arg(args, "bottom", Some(3))
        .and_then(|e| crate::expr::const_fold::eval_const_float_with_ctx(e, ctx))
        .unwrap_or(0.0);
    Some((l, t, r, b))
}
