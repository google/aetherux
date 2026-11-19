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

//! Lowers SwiftUI `Color`, `LinearGradient`, `RadialGradient`, `Font`,
//! `Font.Weight`, `Alignment`, `HorizontalAlignment`, `VerticalAlignment`,
//! `TextAlignment`, `Edge.Set`, `EdgeInsets`, and `Shape` expressions into
//! canonical CSS / `LayoutStyle` values.

use crate::ast::{CallArg, Expr};
use crate::expr::const_fold::{
    eval_const_float_with_ctx, eval_const_int_with_ctx, eval_static_float, eval_static_int,
    fold_hex_color_int, fold_swift_rgb_color,
};
use crate::expr::{format_float, quote_js_string, ExprLowerContext};
use crate::workspace::camel_to_kebab;

/// Finds an argument in `args` by `label` or fallback positional `pos`.
pub fn find_arg<'a>(args: &'a [CallArg], label: &str, pos: Option<usize>) -> Option<&'a Expr> {
    if let Some(found) = args.iter().find(|a| a.label.as_deref() == Some(label)) {
        return Some(&found.value);
    }
    if let Some(idx) = pos {
        if let Some(arg) = args.get(idx) {
            if arg.label.is_none() {
                return Some(&arg.value);
            }
        }
    }
    None
}

/// Resolves `AetherTheme.colors.<prop>` or `Color.theme.<prop>` into `var(--color-...)`.
pub fn try_lower_theme_expr(expr: &Expr) -> Option<String> {
    if let Expr::Member { target, name, .. } = expr {
        if let Expr::Member { target: root, name: group, .. } = target.as_ref() {
            if let Expr::Ident(root_name, _) = root.as_ref() {
                if root_name == "AetherTheme" {
                    let kebab = camel_to_kebab(name);
                    return match group.as_str() {
                        "colors" => Some(format!("var(--color-{kebab})")),
                        "spacing" | "space" => Some(format!("var(--space-{kebab})")),
                        "radius" | "shapes" => Some(format!("var(--radius-{kebab})")),
                        "typography" => Some(format!("var(--font-{kebab})")),
                        "leading" | "lineHeight" => Some(format!("var(--leading-{kebab})")),
                        // `AetherTheme.elevation.level2` -> the `shadow.2` token.
                        "elevation" | "shadows" => {
                            Some(format!("var(--shadow-{})", name.trim_start_matches("level")))
                        }
                        _ => None,
                    };
                }
            }
        }
        if let Expr::Ident(root_name, _) = target.as_ref() {
            if root_name == "Color" {
                match name.as_str() {
                    "accentColor" => return Some("var(--color-primary)".to_string()),
                    "primary" => return Some("var(--color-text)".to_string()),
                    "secondary" => return Some("var(--color-text-muted)".to_string()),
                    _ => {}
                }
            }
        }
    }
    None
}

fn named_swiftui_color(name: &str) -> Option<&'static str> {
    match name {
        "white" | "White" => Some("#ffffff"),
        "black" | "Black" => Some("#000000"),
        "clear" | "transparent" | "Clear" => Some("transparent"),
        "red" | "Red" => Some("#ef4444"),
        "orange" | "Orange" => Some("#f97316"),
        "yellow" | "Yellow" => Some("#eab308"),
        "green" | "Green" => Some("#22c55e"),
        "mint" | "Mint" => Some("#10b981"),
        "teal" | "Teal" => Some("#14b8a6"),
        "cyan" | "Cyan" => Some("#06b6d4"),
        "blue" | "Blue" => Some("#3b82f6"),
        "indigo" | "Indigo" => Some("#6366f1"),
        "purple" | "Purple" => Some("#a855f7"),
        "pink" | "Pink" => Some("#ec4899"),
        "brown" | "Brown" => Some("#a16207"),
        "gray" | "grey" | "Gray" | "systemGray" => Some("#8e8e93"),
        "systemGray2" => Some("#aeaeb2"),
        "systemGray3" => Some("#c7c7cc"),
        "systemGray4" => Some("#d1d1d6"),
        "systemGray5" => Some("#e5e5ea"),
        "systemGray6" => Some("#f2f2f7"),
        "systemBlue" => Some("#007aff"),
        "systemGreen" => Some("#34c759"),
        "systemRed" => Some("#ff3b30"),
        "systemOrange" => Some("#ff9500"),
        "systemYellow" => Some("#ffcc00"),
        "systemPink" => Some("#ff2d55"),
        "systemPurple" => Some("#af52de"),
        "systemTeal" => Some("#5ac8fa"),
        "systemIndigo" => Some("#5856d6"),
        "label" => Some("var(--color-text)"),
        "secondaryLabel" | "tertiaryLabel" => Some("var(--color-text-muted)"),
        "systemBackground" | "secondarySystemBackground" | "tertiarySystemBackground" => {
            Some("var(--color-surface)")
        }
        "separator" => Some("var(--color-border)"),
        "primary" => Some("var(--color-text)"),
        "secondary" | "textMuted" | "textSecondary" => Some("var(--color-text-muted)"),
        "accentColor" => Some("var(--color-primary)"),
        "surface" => Some("var(--color-surface)"),
        "surfaceSubtle" | "surfaceContainer" => Some("var(--color-surface-subtle)"),
        "surfaceElevated" => Some("var(--color-surface-elevated)"),
        "background" => Some("var(--color-bg)"),
        "border" => Some("var(--color-border)"),
        "text" => Some("var(--color-text)"),
        "primarySubtle" => Some("var(--color-primary-subtle)"),
        "onPrimary" => Some("var(--color-on-primary)"),
        "accent" => Some("var(--color-accent)"),
        "accentSubtle" => Some("var(--color-accent-subtle)"),
        "successSubtle" => Some("var(--color-success-subtle)"),
        "warningSubtle" => Some("var(--color-warning-subtle)"),
        "errorSubtle" => Some("var(--color-error-subtle)"),
        _ => None,
    }
}

/// Resolves `Color(...)`, `Color.blue`, `.blue`, `.white.opacity(0.5)`, etc. into a CSS color
/// string.
pub fn try_lower_color_expr(expr: &Expr) -> Option<String> {
    match expr {
        Expr::LeadingDot { name, .. } => named_swiftui_color(name).map(ToString::to_string),
        Expr::Member { target, name, .. } => {
            if let Expr::Ident(t_name, _) = target.as_ref() {
                if t_name == "Color" {
                    return named_swiftui_color(name).map(ToString::to_string);
                }
            }
            try_lower_theme_expr(expr)
        }
        Expr::Call { callee, args, .. } => {
            match callee.as_ref() {
                Expr::Ident(fn_name, _) if fn_name == "Color" => {
                    // `Color(hex: 0x1E293B, opacity: 0.8)`, `Color(0xFF1E293B)`, `Color("#1e293b")`
                    if let Some(hex_expr) = find_arg(args, "hex", Some(0)) {
                        let op = find_arg(args, "opacity", Some(1)).and_then(eval_static_float);
                        if let Expr::StringLit(s, _) = hex_expr {
                            if let Some(stripped) = s.strip_prefix('#') {
                                if stripped.len() == 6 {
                                    if let Ok(raw) = i64::from_str_radix(stripped, 16) {
                                        return Some(fold_hex_color_int(raw, op));
                                    }
                                }
                            }
                            return Some(s.clone());
                        }
                        if let Some(raw_int) = eval_static_int(hex_expr) {
                            return Some(fold_hex_color_int(raw_int, op));
                        }
                    }
                    // `Color(red: ..., green: ..., blue: ..., opacity: ...)`
                    if let (Some(r_e), Some(g_e), Some(b_e)) = (
                        find_arg(args, "red", None).or_else(|| find_arg(args, "r", None)),
                        find_arg(args, "green", None).or_else(|| find_arg(args, "g", None)),
                        find_arg(args, "blue", None).or_else(|| find_arg(args, "b", None)),
                    ) {
                        let r = eval_static_float(r_e)?;
                        let g = eval_static_float(g_e)?;
                        let b = eval_static_float(b_e)?;
                        let op = find_arg(args, "opacity", None)
                            .or_else(|| find_arg(args, "alpha", None))
                            .and_then(eval_static_float);
                        return Some(fold_swift_rgb_color(r, g, b, op));
                    }
                    // `Color(.systemGray4)` or `Color(UIColor.systemGray4)` /
                    // `Color(NSColor.label)`
                    if args.len() == 1 && args[0].label.is_none() {
                        match &args[0].value {
                            Expr::LeadingDot { name, .. } => {
                                if let Some(c) = named_swiftui_color(name) {
                                    return Some(c.to_string());
                                }
                            }
                            Expr::Member { target, name, .. } => {
                                if matches!(
                                    target.as_ref(),
                                    Expr::Ident(t, _) if t == "UIColor" || t == "NSColor" || t == "Color"
                                ) {
                                    if let Some(c) = named_swiftui_color(name) {
                                        return Some(c.to_string());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    // `Color(white: 0.9, opacity: 0.5)`
                    if let Some(w_e) = find_arg(args, "white", None) {
                        let w = eval_static_float(w_e)?;
                        let op = find_arg(args, "opacity", None).and_then(eval_static_float);
                        return Some(fold_swift_rgb_color(w, w, w, op));
                    }
                    None
                }
                // `Color.white.opacity(0.6)` or `.blue.opacity(0.2)`!
                Expr::Member { target, name, .. } if name == "opacity" && !args.is_empty() => {
                    let alpha = eval_static_float(&args[0].value)?;
                    let base = try_lower_color_expr(target)?;
                    apply_opacity_to_css_color(&base, alpha)
                }
                Expr::LeadingDot { name, .. } if name == "color" && !args.is_empty() => {
                    // `GraphicsContext.Shading.color(Color.blue)` -> `.color(.blue)`
                    try_lower_color_expr(&args[0].value)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Like `try_lower_color_expr`, but resolves named color constants (`let brandRed = Color(...)`)
/// and constant float expressions via `ctx`.
pub fn try_lower_color_expr_with_ctx(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    if let Some(c) = try_lower_color_expr(resolved) {
        return Some(c);
    }
    if let Expr::Subscript { target, args, .. } = resolved {
        if let Some(first) = args.first() {
            if let Some(idx) = eval_const_int_with_ctx(&first.value, ctx) {
                if idx >= 0 {
                    if let Expr::ArrayLit(items, _) = ctx.resolve_expr(target) {
                        if let Some(elem) = items.get(idx as usize) {
                            return try_lower_color_expr_with_ctx(elem, ctx);
                        }
                    }
                }
            }
        }
    }
    if let Expr::Call { callee, args, .. } = resolved {
        match callee.as_ref() {
            Expr::Ident(fn_name, _) if fn_name == "Color" => {
                if let Some(hex_expr) = find_arg(args, "hex", Some(0)) {
                    let op = find_arg(args, "opacity", Some(1))
                        .and_then(|e| eval_const_float_with_ctx(e, ctx));
                    if let Expr::StringLit(s, _) = ctx.resolve_expr(hex_expr) {
                        if let Some(stripped) = s.strip_prefix('#') {
                            if stripped.len() == 6 {
                                if let Ok(raw) = i64::from_str_radix(stripped, 16) {
                                    return Some(fold_hex_color_int(raw, op));
                                }
                            }
                        }
                        return Some(s.clone());
                    }
                    if let Some(raw_int) = eval_const_int_with_ctx(hex_expr, ctx) {
                        return Some(fold_hex_color_int(raw_int, op));
                    }
                }
                if let (Some(r_e), Some(g_e), Some(b_e)) = (
                    find_arg(args, "red", None).or_else(|| find_arg(args, "r", None)),
                    find_arg(args, "green", None).or_else(|| find_arg(args, "g", None)),
                    find_arg(args, "blue", None).or_else(|| find_arg(args, "b", None)),
                ) {
                    let r = eval_const_float_with_ctx(r_e, ctx)?;
                    let g = eval_const_float_with_ctx(g_e, ctx)?;
                    let b = eval_const_float_with_ctx(b_e, ctx)?;
                    let op = find_arg(args, "opacity", None)
                        .or_else(|| find_arg(args, "alpha", None))
                        .and_then(|e| eval_const_float_with_ctx(e, ctx));
                    return Some(fold_swift_rgb_color(r, g, b, op));
                }
                if let Some(w_e) = find_arg(args, "white", None) {
                    let w = eval_const_float_with_ctx(w_e, ctx)?;
                    let op = find_arg(args, "opacity", None)
                        .and_then(|e| eval_const_float_with_ctx(e, ctx));
                    return Some(fold_swift_rgb_color(w, w, w, op));
                }
                None
            }
            Expr::Member { target, name, .. } if name == "opacity" && !args.is_empty() => {
                let alpha = eval_const_float_with_ctx(&args[0].value, ctx)?;
                let base = try_lower_color_expr_with_ctx(target, ctx)?;
                apply_opacity_to_css_color(&base, alpha)
            }
            Expr::LeadingDot { name, .. } if name == "color" && !args.is_empty() => {
                try_lower_color_expr_with_ctx(&args[0].value, ctx)
            }
            _ => None,
        }
    } else {
        None
    }
}

pub fn apply_opacity_to_css_color(base: &str, alpha: f64) -> Option<String> {
    if alpha <= 0.0 {
        return Some("transparent".to_string());
    }
    if let Some(hex) = base.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let rounded = (alpha.clamp(0.0, 1.0) * 100.0).round() / 100.0;
            return Some(format!("rgba({r}, {g}, {b}, {rounded})"));
        }
    }
    if base.starts_with("var(") {
        let pct = (alpha.clamp(0.0, 1.0) * 100.0).round();
        return Some(format!("color-mix(in srgb, {base} {pct}%, transparent)"));
    }
    None
}

/// Lowers a SwiftUI `LinearGradient` or `RadialGradient` into a CSS `linear-gradient(...)` /
/// `radial-gradient(...)` string.
pub fn try_lower_gradient_expr(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    let Expr::Call { callee, args, .. } = resolved else {
        return None;
    };
    let name = match callee.as_ref() {
        Expr::Ident(n, _) => n.as_str(),
        Expr::LeadingDot { name, .. } => name.as_str(),
        _ => return None,
    };
    match name {
        "LinearGradient" | "linearGradient" => {
            let colors_expr = find_arg(args, "colors", None).or_else(|| {
                find_arg(args, "gradient", None).and_then(|g| {
                    if let Expr::Call { args: g_args, .. } = ctx.resolve_expr(g) {
                        find_arg(g_args, "colors", Some(0))
                    } else {
                        None
                    }
                })
            })?;
            let stops = extract_gradient_color_stops(colors_expr, ctx)?;
            let start_pt = find_arg(args, "startPoint", None).and_then(extract_unit_point_name);
            let end_pt = find_arg(args, "endPoint", None).and_then(extract_unit_point_name);
            let deg = match (start_pt.as_deref(), end_pt.as_deref()) {
                (Some("leading"), Some("trailing")) => "90deg",
                (Some("trailing"), Some("leading")) => "270deg",
                (Some("bottom"), Some("top")) => "0deg",
                (Some("topLeading"), Some("bottomTrailing")) => "135deg",
                (Some("bottomLeading"), Some("topTrailing")) => "45deg",
                _ => "180deg",
            };
            Some(format!("linear-gradient({deg}, {})", stops.join(", ")))
        }
        "RadialGradient" | "radialGradient" => {
            let colors_expr = find_arg(args, "colors", None).or_else(|| {
                find_arg(args, "gradient", None).and_then(|g| {
                    if let Expr::Call { args: g_args, .. } = ctx.resolve_expr(g) {
                        find_arg(g_args, "colors", Some(0))
                    } else {
                        None
                    }
                })
            })?;
            let stops = extract_gradient_color_stops(colors_expr, ctx)?;
            Some(format!("radial-gradient(circle, {})", stops.join(", ")))
        }
        _ => None,
    }
}

fn extract_gradient_color_stops(expr: &Expr, ctx: &ExprLowerContext) -> Option<Vec<String>> {
    let Expr::ArrayLit(items, _) = ctx.resolve_expr(expr) else {
        return None;
    };
    let mut out = Vec::new();
    for item in items {
        if let Some(c) = try_lower_color_expr_with_ctx(item, ctx) {
            out.push(c);
        } else {
            return None;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn extract_unit_point_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => Some(name.clone()),
        _ => None,
    }
}

/// Lowers a color expression into a TSX style value (`'#3b82f6'` or dynamic JS expression).
pub fn lower_color_style_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let resolved = ctx.resolve_expr(expr);
    if let Some(c) = try_lower_color_expr_with_ctx(resolved, ctx) {
        return quote_js_string(&c);
    }
    // Distribute `.opacity(alpha)` across a conditional color `(flag ? Color.blue :
    // Color.gray).opacity(0.2)`
    if let Expr::Call { callee, args, span, .. } = resolved {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if name == "opacity" && !args.is_empty() {
                if let Expr::Ternary { cond, then_expr, else_expr, .. } = ctx.resolve_expr(target) {
                    let make_op = |branch: &Expr| Expr::Call {
                        callee: Box::new(Expr::Member {
                            target: Box::new(branch.clone()),
                            optional_chain: false,
                            name: "opacity".to_string(),
                            span: *span,
                        }),
                        type_args: Vec::new(),
                        args: args.clone(),
                        trailing_closure: None,
                        additional_trailing_closures: Vec::new(),
                        span: *span,
                    };
                    let c_js = ctx.lower_expr(cond);
                    let t_js = lower_color_style_val(&make_op(then_expr), ctx);
                    let e_js = lower_color_style_val(&make_op(else_expr), ctx);
                    return format!("({c_js} ? {t_js} : {e_js})");
                }
            }
        }
    }
    // Conditional `flag ? Color.blue : Color.gray`!
    if let Expr::Ternary { cond, then_expr, else_expr, .. } = resolved {
        let c_js = ctx.lower_expr(cond);
        let t_js = lower_color_style_val(then_expr, ctx);
        let e_js = lower_color_style_val(else_expr, ctx);
        return format!("({c_js} ? {t_js} : {e_js})");
    }
    if let Expr::StringLit(s, _) = resolved {
        return quote_js_string(s);
    }
    ctx.lower_expr(expr)
}

/// Lowers a SwiftUI dimension expression (`16`, `.infinity`, `CGFloat(w)`, etc.) into TSX style
/// value.
pub fn lower_dimension_style_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::LeadingDot { name, .. } if name == "infinity" => "'100%'".to_string(),
        Expr::Member { target, name, .. }
            if name == "infinity"
                && matches!(target.as_ref(), Expr::Ident(t, _) if matches!(t.as_str(), "CGFloat" | "Double")) =>
        {
            "'100%'".to_string()
        }
        Expr::IntLit(v, _) => v.to_string(),
        Expr::FloatLit(v, _) => format_float(*v),
        Expr::StringLit(s, _) => quote_js_string(s),
        _ => {
            if let Some(theme) = try_lower_theme_expr(resolved) {
                return quote_js_string(&theme);
            }
            if let Some(iv) = eval_const_int_with_ctx(resolved, ctx) {
                return iv.to_string();
            }
            if let Some(fv) = eval_const_float_with_ctx(resolved, ctx) {
                return format_float(fv);
            }
            let js = ctx.lower_expr(expr);
            if js == "__ae_viewportWidth" {
                return "'100%'".to_string();
            }
            if js.contains("__ae_viewportWidth") && is_proportional_to_viewport_width(resolved, ctx)
            {
                let pct_expr = js.replace("__ae_viewportWidth", "100");
                return format!("`${{{pct_expr}}}%`");
            }
            js
        }
    }
}

fn is_proportional_to_viewport_width(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    let resolved = ctx.resolve_expr(expr);
    if ctx.lower_expr(resolved) == "__ae_viewportWidth" {
        return true;
    }
    match resolved {
        Expr::Tuple(elems, _) if elems.len() == 1 && elems[0].0.is_none() => {
            is_proportional_to_viewport_width(&elems[0].1, ctx)
        }
        Expr::Call { callee, args, .. }
            if args.len() == 1
                && matches!(
                    callee.as_ref(),
                    Expr::Ident(n, _) if matches!(n.as_str(), "CGFloat" | "Double" | "Float")
                ) =>
        {
            is_proportional_to_viewport_width(&args[0].value, ctx)
        }
        Expr::Binary { op: crate::ast::BinOp::Mul, left, right, .. } => {
            let l_has = ctx.lower_expr(left).contains("__ae_viewportWidth");
            let r_has = ctx.lower_expr(right).contains("__ae_viewportWidth");
            (l_has && !r_has && is_proportional_to_viewport_width(left, ctx))
                || (r_has && !l_has && is_proportional_to_viewport_width(right, ctx))
        }
        Expr::Binary { op: crate::ast::BinOp::Div, left, right, .. } => {
            !ctx.lower_expr(right).contains("__ae_viewportWidth")
                && is_proportional_to_viewport_width(left, ctx)
        }
        _ => false,
    }
}

/// The fraction of a `GeometryReader`'s size a dimension is, on one axis: the size itself, the
/// size times (or divided by) a factor that does not read it, and such a fraction clamped to the
/// size (`min(geo.size.width, geo.size.width * p)`) or to zero (`max(0, ...)`).
enum GeoFraction {
    /// The whole size.
    One,
    /// The size times this JS factor.
    Times(String),
    /// [`Self::Times`] clamped to `[0, 1]` of the size.
    Clamped(String),
}

fn unwrap_numeric_cast<'e>(mut expr: &'e Expr, ctx: &'e ExprLowerContext) -> &'e Expr {
    loop {
        expr = ctx.resolve_expr(expr);
        match expr {
            Expr::Tuple(elems, _) if elems.len() == 1 && elems[0].0.is_none() => {
                expr = &elems[0].1;
            }
            Expr::Call { callee, args, .. }
                if args.len() == 1
                    && args[0].label.is_none()
                    && matches!(
                        callee.as_ref(),
                        Expr::Ident(n, _) if matches!(n.as_str(), "CGFloat" | "Double" | "Float")
                    ) =>
            {
                expr = &args[0].value;
            }
            _ => return expr,
        }
    }
}

fn geo_fraction(expr: &Expr, ctx: &ExprLowerContext, size_js: &str) -> Option<GeoFraction> {
    let expr = unwrap_numeric_cast(expr, ctx);
    let js = ctx.lower_expr(expr);
    if js == size_js {
        return Some(GeoFraction::One);
    }
    if !js.contains(size_js) {
        return None;
    }
    let scale = |f: GeoFraction, factor: String, op: &str| match f {
        GeoFraction::One => Some(GeoFraction::Times(factor)),
        GeoFraction::Times(g) => Some(GeoFraction::Times(format!("({g}) {op} ({factor})"))),
        GeoFraction::Clamped(_) => None,
    };
    match expr {
        Expr::Binary { op: crate::ast::BinOp::Mul, left, right, .. } => {
            let (l_js, r_js) = (ctx.lower_expr(left), ctx.lower_expr(right));
            if l_js.contains(size_js) && !r_js.contains(size_js) {
                scale(geo_fraction(left, ctx, size_js)?, r_js, "*")
            } else if r_js.contains(size_js) && !l_js.contains(size_js) {
                scale(geo_fraction(right, ctx, size_js)?, l_js, "*")
            } else {
                None
            }
        }
        Expr::Binary { op: crate::ast::BinOp::Div, left, right, .. } => {
            let r_js = ctx.lower_expr(right);
            if r_js.contains(size_js) {
                return None;
            }
            match geo_fraction(left, ctx, size_js)? {
                GeoFraction::One => Some(GeoFraction::Times(format!("1 / ({r_js})"))),
                GeoFraction::Times(g) => Some(GeoFraction::Times(format!("({g}) / ({r_js})"))),
                GeoFraction::Clamped(_) => None,
            }
        }
        Expr::Call { callee, args, .. }
            if args.len() == 2 && args.iter().all(|a| a.label.is_none()) =>
        {
            let Expr::Ident(name, _) = callee.as_ref() else { return None };
            let (a, b) = (&args[0].value, &args[1].value);
            let to_clamped = |f: GeoFraction| match f {
                GeoFraction::One => GeoFraction::One,
                GeoFraction::Times(g) | GeoFraction::Clamped(g) => GeoFraction::Clamped(g),
            };
            match name.as_str() {
                // `min(size, x)`: at most the whole size.
                "min" => {
                    let a_one = matches!(geo_fraction(a, ctx, size_js), Some(GeoFraction::One));
                    let b_one = matches!(geo_fraction(b, ctx, size_js), Some(GeoFraction::One));
                    if a_one {
                        Some(to_clamped(geo_fraction(b, ctx, size_js)?))
                    } else if b_one {
                        Some(to_clamped(geo_fraction(a, ctx, size_js)?))
                    } else {
                        None
                    }
                }
                // `max(0, x)`: never negative.
                "max" => {
                    let zero = |e: &Expr| eval_const_float_with_ctx(e, ctx) == Some(0.0);
                    if zero(a) {
                        Some(to_clamped(geo_fraction(b, ctx, size_js)?))
                    } else if zero(b) {
                        Some(to_clamped(geo_fraction(a, ctx, size_js)?))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Lowers a `.frame(...)` `width` (`height` false) or `height` (`height` true): inside a
/// `GeometryReader`, a size computed from the proxy's size on the same axis
/// (`geo.size.width * p`, also clamped with `min` / `max`) is that percentage of the reader,
/// which fills its parent as in SwiftUI. Any other dimension lowers as
/// [`lower_dimension_style_val`] does.
pub fn lower_axis_dimension_style_val(expr: &Expr, ctx: &ExprLowerContext, height: bool) -> String {
    let size_js = if height { "__ae_viewportHeight" } else { "__ae_viewportWidth" };
    let pct = |f: f64| format!("'{}%'", format_float((f * 100.0 * 1000.0).round() / 1000.0));
    match geo_fraction(expr, ctx, size_js) {
        Some(GeoFraction::One) => "'100%'".to_string(),
        Some(GeoFraction::Times(f)) => match f.trim().parse::<f64>() {
            Ok(v) => pct(v),
            Err(_) => format!("`${{({f}) * 100}}%`"),
        },
        Some(GeoFraction::Clamped(f)) => match f.trim().parse::<f64>() {
            Ok(v) => pct(v.clamp(0.0, 1.0)),
            Err(_) => format!("`${{Math.min(Math.max(({f}), 0), 1) * 100}}%`"),
        },
        // A height read from the width (or a width from the height) is no fraction of the
        // parent on this axis: it keeps the size it reads.
        None if height && ctx.lower_expr(expr).contains("__ae_viewportWidth") => {
            ctx.lower_expr(expr)
        }
        None if !height && ctx.lower_expr(expr).contains("__ae_viewportHeight") => {
            ctx.lower_expr(expr)
        }
        None => lower_dimension_style_val(expr, ctx),
    }
}

/// Applies a SwiftUI `.font(...)` expression (`.largeTitle`, `.headline`,
/// `.system(size:weight:design:)`, `.custom("Inter", size: 18)`) onto `styles`
/// (used by SVG `<text>` presentation attributes where `className` is not used).
pub fn apply_swiftui_font_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    apply_swiftui_font_expr_inner(expr, ctx, None, styles);
}

/// Applies a SwiftUI `.font(...)` expression onto a view's `classes` and `styles`:
/// named semantic presets (`.largeTitle` … `.caption2`) emit `@layer components`
/// classes (`.ae-font-*`), while explicit numeric constructors (`.system(size: ...)`,
/// `.custom("...", size: ...)`) and chained modifiers (`.bold()`, `.weight(...)`,
/// `.monospaced()`) emit inline `styles`.
pub fn apply_swiftui_font_expr_with_classes(
    expr: &Expr,
    ctx: &ExprLowerContext,
    classes: &mut Vec<String>,
    styles: &mut Vec<(String, String)>,
) {
    apply_swiftui_font_expr_inner(expr, ctx, Some(classes), styles);
}

fn apply_swiftui_font_expr_inner(
    expr: &Expr,
    ctx: &ExprLowerContext,
    mut classes: Option<&mut Vec<String>>,
    styles: &mut Vec<(String, String)>,
) {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::LeadingDot { name, .. } => {
            apply_semantic_font_preset(name, classes.as_deref_mut(), styles);
        }
        Expr::Member { target, name, .. } => {
            if matches!(target.as_ref(), Expr::Ident(t, _) if t == "Font") {
                apply_semantic_font_preset(name, classes.as_deref_mut(), styles);
            } else {
                // Chained font modifier like `.font(.title2.bold())` or
                // `.font(.body.monospaced())`!
                apply_swiftui_font_expr_inner(target, ctx, classes.as_deref_mut(), styles);
                apply_chained_font_method(name, &[], ctx, styles);
            }
        }
        Expr::Call { callee, args, .. } => match callee.as_ref() {
            Expr::LeadingDot { name, .. } => {
                apply_font_constructor_call(name, args, ctx, classes.as_deref_mut(), styles);
            }
            Expr::Member { target, name, .. } => {
                if matches!(target.as_ref(), Expr::Ident(t, _) if t == "Font") {
                    apply_font_constructor_call(name, args, ctx, classes.as_deref_mut(), styles);
                } else {
                    apply_swiftui_font_expr_inner(target, ctx, classes.as_deref_mut(), styles);
                    apply_chained_font_method(name, args, ctx, styles);
                }
            }
            _ => {}
        },
        _ => {}
    }
}

/// Built-in `@layer components` class (`core/styles/aether-components.css`) for a
/// SwiftUI semantic `Font` text style (`.largeTitle` … `.caption2`).
pub fn swiftui_font_preset_class(name: &str) -> Option<&'static str> {
    match name {
        "largeTitle" => Some("ae-font-large-title"),
        "title" => Some("ae-font-title"),
        "title2" => Some("ae-font-title2"),
        "title3" => Some("ae-font-title3"),
        "headline" => Some("ae-font-headline"),
        "body" => Some("ae-font-body"),
        "callout" => Some("ae-font-callout"),
        "subheadline" => Some("ae-font-subheadline"),
        "footnote" => Some("ae-font-footnote"),
        "caption" => Some("ae-font-caption"),
        "caption2" => Some("ae-font-caption2"),
        _ => None,
    }
}

/// SwiftUI's text styles, sized from the app's type scale in `tokens.json` (`text-xs` ..
/// `text-3xl`): the nearest step to the style's default iOS point size, so a theme's scale applies
/// to SwiftUI screens as it does to the other dialects.
fn apply_semantic_font_preset(
    name: &str,
    classes: Option<&mut Vec<String>>,
    styles: &mut Vec<(String, String)>,
) {
    if let Some(classes) = classes {
        if let Some(cls) = swiftui_font_preset_class(name) {
            if !classes.iter().any(|c| c == cls) {
                classes.push(cls.to_string());
            }
        }
        return;
    }
    let (token, weight) = match name {
        "largeTitle" => ("text-3xl", Some("'700'")),
        "title" => ("text-3xl", Some("'700'")),
        "title2" => ("text-2xl", Some("'700'")),
        "title3" => ("text-xl", Some("'600'")),
        "headline" => ("text-lg", Some("'600'")),
        "body" => ("text-base", None),
        "callout" => ("text-base", None),
        "subheadline" => ("text-sm", None),
        "footnote" => ("text-sm", None),
        "caption" => ("text-xs", None),
        "caption2" => ("text-xs", None),
        _ => return,
    };
    styles.push(("fontSize".to_string(), format!("'var(--{token})'")));
    if let Some(w) = weight {
        styles.push(("fontWeight".to_string(), w.to_string()));
    }
}

fn apply_font_constructor_call(
    name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    classes: Option<&mut Vec<String>>,
    styles: &mut Vec<(String, String)>,
) {
    match name {
        "system" => {
            if let Some(sz) = find_arg(args, "size", Some(0)) {
                if let Expr::LeadingDot { name: style_name, .. } = sz {
                    apply_semantic_font_preset(style_name, classes, styles);
                } else {
                    styles.push(("fontSize".to_string(), lower_dimension_style_val(sz, ctx)));
                }
            }
            if let Some(w) = find_arg(args, "weight", None) {
                styles.push(("fontWeight".to_string(), lower_font_weight_val(w, ctx)));
            }
            if let Some(d) = find_arg(args, "design", None) {
                if let Some(fam) = lower_font_design_family(d) {
                    styles.push(("fontFamily".to_string(), fam));
                }
            }
        }
        "custom" => {
            if let Some(fam) = find_arg(args, "name", Some(0)) {
                styles.push(("fontFamily".to_string(), lower_string_or_expr(fam, ctx)));
            }
            if let Some(sz) =
                find_arg(args, "size", Some(1)).or_else(|| find_arg(args, "fixedSize", None))
            {
                styles.push(("fontSize".to_string(), lower_dimension_style_val(sz, ctx)));
            }
        }
        _ => apply_semantic_font_preset(name, classes, styles),
    }
}

fn apply_chained_font_method(
    name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) {
    match name {
        "bold" => styles.push(("fontWeight".to_string(), "'700'".to_string())),
        "italic" => styles.push(("fontStyle".to_string(), "'italic'".to_string())),
        "monospaced" => {
            styles.push(("fontFamily".to_string(), "'monospace'".to_string()));
        }
        // `.font(.caption.monospacedDigit())`: the same font with fixed-width digits.
        "monospacedDigit" => {
            styles.push(("fontVariantNumeric".to_string(), "'tabular-nums'".to_string()));
        }
        "weight" if !args.is_empty() => {
            styles.push(("fontWeight".to_string(), lower_font_weight_val(&args[0].value, ctx)));
        }
        _ => {}
    }
}

pub fn lower_font_weight_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let name = match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => Some(name.as_str()),
        _ => None,
    };
    if let Some(n) = name {
        let w = match n {
            "ultraLight" => "100",
            "thin" => "200",
            "light" => "300",
            "regular" | "normal" => "400",
            "medium" => "500",
            "semibold" | "semiBold" => "600",
            "bold" => "700",
            "heavy" | "extraBold" => "800",
            "black" => "900",
            _ => "400",
        };
        return quote_js_string(w);
    }
    ctx.lower_expr(expr)
}

pub fn lower_font_design_family(expr: &Expr) -> Option<String> {
    let name = match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
        _ => return None,
    };
    match name {
        "monospaced" => Some("'monospace'".to_string()),
        "serif" => Some("'serif'".to_string()),
        "rounded" | "default" => Some("'sans-serif'".to_string()),
        _ => None,
    }
}

/// Lowers `HorizontalAlignment` (`.leading`, `.center`, `.trailing`) into flexbox `alignItems`.
pub fn lower_horizontal_alignment(expr: &Expr) -> Option<String> {
    let name = match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
        _ => return None,
    };
    match name {
        "leading" | "start" => Some("'flex-start'".to_string()),
        "center" => Some("'center'".to_string()),
        "trailing" | "end" => Some("'flex-end'".to_string()),
        _ => None,
    }
}

/// Lowers `VerticalAlignment` (`.top`, `.center`, `.bottom`, `.firstTextBaseline`) into flexbox
/// `alignItems`.
pub fn lower_vertical_alignment(expr: &Expr) -> Option<String> {
    let name = match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
        _ => return None,
    };
    match name {
        "top" => Some("'flex-start'".to_string()),
        "center" => Some("'center'".to_string()),
        "bottom" => Some("'flex-end'".to_string()),
        "firstTextBaseline" | "lastTextBaseline" => Some("'baseline'".to_string()),
        _ => None,
    }
}

/// Lowers 2D `Alignment` (`.center`, `.leading`, `.topLeading`, `.bottomTrailing`, etc.) into
/// `(justify_content_row_or_col, align_items)` for flex/ZStack containers!
pub fn lower_2d_alignment(expr: &Expr) -> Option<(&'static str, &'static str)> {
    let name = match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
        _ => return None,
    };
    // Returns `(horizontal_flex, vertical_flex)`
    match name {
        "topLeading" => Some(("'flex-start'", "'flex-start'")),
        "top" => Some(("'center'", "'flex-start'")),
        "topTrailing" => Some(("'flex-end'", "'flex-start'")),
        "leading" => Some(("'flex-start'", "'center'")),
        "center" => Some(("'center'", "'center'")),
        "trailing" => Some(("'flex-end'", "'center'")),
        "bottomLeading" => Some(("'flex-start'", "'flex-end'")),
        "bottom" => Some(("'center'", "'flex-end'")),
        "bottomTrailing" => Some(("'flex-end'", "'flex-end'")),
        _ => None,
    }
}

pub fn lower_text_alignment(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let name = match expr {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => Some(name.as_str()),
        _ => None,
    };
    if let Some(n) = name {
        let mapped = match n {
            "leading" | "left" | "start" => "start",
            "center" => "center",
            "trailing" | "right" | "end" => "end",
            _ => "start",
        };
        return quote_js_string(mapped);
    }
    ctx.lower_expr(expr)
}

/// Applies shape border-radius (`Circle()`, `Capsule()`, `RoundedRectangle(cornerRadius: r)`,
/// `.rect(cornerRadius: r)`, `UnevenRoundedRectangle(...)`) onto `styles`.
pub fn apply_shape_expr_radius(
    expr: &Expr,
    ctx: &ExprLowerContext,
    styles: &mut Vec<(String, String)>,
) -> bool {
    match expr {
        Expr::LeadingDot { name, .. } => match name.as_str() {
            // A full radius (clamped to half the shorter side) draws a circle on every client;
            // a percentage radius only rounds on web and Flutter.
            "circle" => {
                styles.push(("borderRadius".to_string(), "9999".to_string()));
                true
            }
            "capsule" => {
                styles.push(("borderRadius".to_string(), "9999".to_string()));
                true
            }
            "rect" => {
                styles.push(("borderRadius".to_string(), "0".to_string()));
                true
            }
            _ => false,
        },
        Expr::Call { callee, args, .. } => {
            let name = match callee.as_ref() {
                Expr::Ident(n, _) => n.as_str(),
                Expr::LeadingDot { name, .. } => name.as_str(),
                Expr::Member { target, .. } => {
                    // Unwrap `.stroke(...)` / `.fill(...)` on a Shape
                    // (`RoundedRectangle(cornerRadius: 12).stroke(...)`)
                    return apply_shape_expr_radius(target, ctx, styles);
                }
                _ => return false,
            };
            match name {
                "Circle" | "circle" => {
                    styles.push(("borderRadius".to_string(), "9999".to_string()));
                    true
                }
                "Capsule" | "capsule" => {
                    styles.push(("borderRadius".to_string(), "9999".to_string()));
                    true
                }
                "Rectangle" => {
                    styles.push(("borderRadius".to_string(), "0".to_string()));
                    true
                }
                "RoundedRectangle" | "rect" => {
                    if let Some(cr) = find_arg(args, "cornerRadius", Some(0)) {
                        styles
                            .push(("borderRadius".to_string(), lower_dimension_style_val(cr, ctx)));
                    } else if let Some(cs) = find_arg(args, "cornerSize", None) {
                        if let Expr::Call { args: cs_args, .. } = cs {
                            if let Some(w) = find_arg(cs_args, "width", Some(0)) {
                                styles.push((
                                    "borderRadius".to_string(),
                                    lower_dimension_style_val(w, ctx),
                                ));
                            }
                        }
                    }
                    true
                }
                "UnevenRoundedRectangle" => {
                    for (lbl, css_key) in [
                        ("topLeadingRadius", "borderTopStartRadius"),
                        ("topTrailingRadius", "borderTopEndRadius"),
                        ("bottomTrailingRadius", "borderBottomEndRadius"),
                        ("bottomLeadingRadius", "borderBottomStartRadius"),
                    ] {
                        if let Some(v) = find_arg(args, lbl, None) {
                            styles.push((css_key.to_string(), lower_dimension_style_val(v, ctx)));
                        }
                    }
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

pub fn lower_string_or_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::StringLit(s, _) = expr {
        quote_js_string(s)
    } else {
        ctx.lower_expr(expr)
    }
}

/// Maps common SF Symbol names (`"plus.circle.fill"`, `"magnifyingglass"`, `"gearshape"`, etc.)
/// to Aether's cross-platform Material / semantic icon names when an exact SF Symbol alias exists.
pub fn normalize_sf_symbol_name(sym: &str) -> &str {
    match sym {
        "plus" | "plus.circle" | "plus.circle.fill" => "add",
        "minus" | "minus.circle" | "minus.circle.fill" => "remove",
        "checkmark" => "check",
        "checkmark.circle" | "checkmark.circle.fill" | "checkmark.seal" => "check_circle",
        "checkmark.seal.fill" | "seal.fill" => "verified",
        "circle" | "circle.fill" => "circle",
        "flag" | "flag.fill" => "flag",
        "cloud" | "cloud.fill" | "cloud.sun" | "cloud.sun.fill" => "cloud",
        "person.circle.fill"
        | "person.crop.circle"
        | "person.crop.circle.fill"
        | "person.2.fill" => "person",
        "waveform" | "waveform.path.ecg" => "graphic_eq",
        "clock.fill" => "schedule",
        "battery.100" | "battery.75" | "battery.50" => "battery_full",
        "tag" | "tag.fill" => "label",
        "shield" | "shield.fill" | "checkmark.shield" | "checkmark.shield.fill" => "shield",
        "flame" | "flame.fill" => "local_fire_department",
        "xmark" | "xmark.circle" | "xmark.circle.fill" => "close",
        "chevron.left" => "chevron_left",
        "chevron.right" => "chevron_right",
        "chevron.up" => "expand_less",
        "chevron.down" => "expand_more",
        "arrow.left" | "chevron.backward" => "back",
        "arrow.right" | "chevron.forward" => "forward",
        "arrow.up" | "arrow.up.circle" | "arrow.up.circle.fill" => "arrow_up",
        "arrow.down"
        | "arrow.down.circle"
        | "arrow.down.circle.fill"
        | "arrow.down.right"
        | "arrow.down.left" => "arrow_down",
        "arrow.clockwise" | "arrow.triangle.2.circlepath" => "refresh",
        "arrow.up.right" | "arrow.up.right.square" => "open_in_new",
        "magnifyingglass" => "search",
        "gear" | "gearshape" | "gearshape.fill" => "settings",
        "house" | "house.fill" => "home",
        "person" | "person.fill" | "person.circle" | "person.2" => "person",
        "bell" | "bell.fill" | "bell.slash" => "notifications",
        "heart" => "favorite_border",
        "heart.fill" => "favorite",
        "star" | "star.fill" => "star",
        "bookmark" | "bookmark.fill" => "bookmark",
        "trash" | "trash.fill" => "delete",
        "pencil" | "square.and.pencil" => "edit",
        "doc.on.doc" => "copy",
        "doc.text" => "description",
        "folder" | "folder.fill" => "folder",
        "paperplane" | "paperplane.fill" => "send",
        "envelope" | "envelope.fill" => "mail",
        "camera" | "camera.fill" => "photo_camera",
        "photo" | "photo.fill" => "image",
        "play" | "play.fill" => "play_arrow",
        "pause" | "pause.fill" => "pause",
        "stop" | "stop.fill" => "stop",
        "speaker.wave.2" => "volume_up",
        "speaker.slash" => "volume_off",
        "cart" | "cart.fill" => "shopping_cart",
        "lock" | "lock.fill" => "lock",
        "lock.open" => "lock_open",
        "wifi" => "wifi",
        "wifi.slash" => "wifi_off",
        "icloud" | "icloud.and.arrow.down" => "cloud",
        "icloud.slash" => "cloud_off",
        "location" | "location.fill" | "map" | "map.fill" => "location_on",
        "globe" => "language",
        "calendar" => "calendar_today",
        "clock" => "schedule",
        "sun.max" | "sun.max.fill" => "light_mode",
        "moon" | "moon.fill" => "dark_mode",
        "sparkles" => "auto_awesome",
        "bolt" | "bolt.fill" => "bolt",
        "exclamationmark.triangle" | "exclamationmark.triangle.fill" => "warning",
        "exclamationmark.circle" => "error",
        "info.circle" | "info.circle.fill" => "info",
        "questionmark.circle" => "help",
        "line.3.horizontal" => "menu",
        "line.3.horizontal.decrease.circle" => "filter_list",
        "ellipsis" => "more_horiz",
        "ellipsis.circle" => "more_vert",
        "slider.horizontal.3" => "tune",
        "square.and.arrow.up" => "share",
        "square.and.arrow.down" => "download",
        "link" => "link",
        "eye" => "visibility",
        "eye.slash" => "visibility_off",
        "hand.thumbsup" => "thumb_up",
        other => {
            if aether_common::icons::table().find(other).is_none() {
                if let Some(stripped) = other.strip_suffix(".fill") {
                    if let Some(m) = aether_common::icons::table().find(stripped) {
                        return m.name;
                    }
                }
            }
            other
        }
    }
}
