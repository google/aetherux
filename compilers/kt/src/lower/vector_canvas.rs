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

/// Lowers `Canvas(...)` or `Canvas(modifier = ...) { ... }` (`DrawScope`) into `<canvas ... />`.
pub fn lower_canvas_call(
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

    let mut has_width_attr = false;
    let mut has_height_attr = false;
    let mut has_on_draw = false;

    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        if name == "modifier" {
            continue;
        }
        if name == "width" {
            has_width_attr = true;
        } else if name == "height" {
            has_height_attr = true;
        }
        if name == "onDraw" {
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
        }
    }
    if !has_height_attr {
        if let Some((_, h_val)) = modi.styles.iter().find(|(k, _)| k == "height") {
            let clean = h_val.trim_matches('\'').trim_end_matches("px");
            if clean.parse::<f64>().is_ok() {
                modi.attrs.push(("height".to_string(), format!("{{{clean}}}")));
            }
        }
    }

    if !has_on_draw {
        if let Some(tl) = trailing_lambda {
            let draw_js = lower_draw_scope_lambda(tl, ctx);
            modi.attrs.push(("onDraw".to_string(), format!("{{{draw_js}}}")));
        }
    }

    let open = format_opening_tag("canvas", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_draw_scope_lambda(tl: &LambdaExpr, ctx: &ExprLowerContext) -> String {
    let mut draw_ctx = ctx.clone();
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

    let mut path_vars = BTreeSet::new();
    let mut body_js = vec![
        "const w = frame.width, h = frame.height, t = frame.t, dt = frame.dt, pointer = frame.pointer, scratch = frame.scratch;".to_string(),
        "ctx.clearRect(0, 0, w, h);".to_string(),
    ];
    lower_draw_stmts(&tl.body, &mut draw_ctx, &mut path_vars, &mut body_js);
    format!("(ctx: any, frame: any, state: any, props: any) => {{ {} }}", body_js.join(" "))
}

fn lower_draw_stmts(
    stmts: &[Stmt],
    ctx: &mut ExprLowerContext,
    path_vars: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    if let Expr::Call { callee, args, trailing_lambda, .. } = init {
                        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Path")
                            && args.is_empty()
                            && trailing_lambda.is_none()
                        {
                            path_vars.insert(prop.name.clone());
                            out.push("ctx.beginPath();".to_string());
                            continue;
                        }
                        if let Expr::Member { target, name, .. } = callee.as_ref() {
                            if name == "apply"
                                && matches!(target.as_ref(), Expr::Call { callee: c, .. } if matches!(c.as_ref(), Expr::Ident(n, _) if n == "Path"))
                            {
                                path_vars.insert(prop.name.clone());
                                out.push("ctx.beginPath();".to_string());
                                if let Some(tl) = trailing_lambda {
                                    lower_path_apply_stmts(&tl.body, ctx, out);
                                }
                                continue;
                            }
                        }
                    }
                    let kw = if prop.is_var { "let" } else { "const" };
                    ctx.local_vars.insert(prop.name.clone());
                    let rhs = lower_draw_value(init, ctx);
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
                lower_draw_stmts(then_branch, &mut then_ctx, path_vars, &mut then_js);
                if else_branch.is_empty() {
                    out.push(format!("if ({cond_js}) {{ {} }}", then_js.join(" ")));
                } else {
                    let mut else_js = Vec::new();
                    let mut else_ctx = ctx.clone();
                    lower_draw_stmts(else_branch, &mut else_ctx, path_vars, &mut else_js);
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
                lower_draw_stmts(body, &mut iter_ctx, path_vars, &mut loop_js);
                out.push(format!("for ({header}) {{ {} }}", loop_js.join(" ")));
            }
            Stmt::While { cond, body, .. } => {
                let cond_js = ctx.lower_expr(cond);
                let mut loop_js = Vec::new();
                let mut loop_ctx = ctx.clone();
                lower_draw_stmts(body, &mut loop_ctx, path_vars, &mut loop_js);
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
                    lower_draw_stmts(&[loop_stmt], ctx, path_vars, out);
                    continue;
                }
                lower_draw_expr_stmt(expr, ctx, path_vars, out);
            }
            _ => {}
        }
    }
}

fn lower_path_apply_stmts(stmts: &[Stmt], ctx: &ExprLowerContext, out: &mut Vec<String>) {
    for stmt in stmts {
        if let Stmt::Expr(Expr::Call { callee, args, .. }) = stmt {
            let name = match callee.as_ref() {
                Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                _ => continue,
            };
            if let Some(op_js) = lower_path_method(name, args, ctx) {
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

fn lower_draw_value(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(col) = try_lower_color_expr(expr) {
        return quote_js_string(&col);
    }
    ctx.lower_expr(expr)
}

fn extract_draw_offset(expr: &Expr, ctx: &ExprLowerContext) -> (String, String) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Offset") {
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
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Size") {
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
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CornerRadius") {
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
    if let Expr::Ident(n, _) = resolved {
        if n == "Fill" {
            return None;
        }
    }
    if let Expr::Call { callee, args, .. } = resolved {
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Stroke") {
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
    out: &mut Vec<String>,
) {
    let Expr::Call { callee, args, .. } = expr else {
        out.push(format!("{};", ctx.lower_expr(expr)));
        return;
    };

    if let Expr::Member { target, name, .. } = callee.as_ref() {
        if let Expr::Ident(recv, _) = target.as_ref() {
            if path_vars.contains(recv) {
                if let Some(op_js) = lower_path_method(name, args, ctx) {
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
            let col = find_arg(args, "color", Some(0))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
            let col = find_arg(args, "color", Some(0))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
            let col = find_arg(args, "color", Some(0))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
            let col = find_arg(args, "color", Some(0))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
            let col = find_arg(args, "color", Some(0))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
            let col = find_arg(args, "color", Some(0))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
            let col = find_arg(args, "color", Some(1))
                .map(|e| lower_draw_value(e, ctx))
                .unwrap_or_else(|| "'#000000'".to_string());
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
