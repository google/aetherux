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

//! Lowers Jetpack Compose `Color`, `Dp`/`Sp`, `AetherTheme`/`MaterialTheme`,
//! `FontWeight`, `TextAlign`, `Arrangement`, `Alignment`, and `ContentScale`
//! expressions into canonical CSS / `LayoutStyle` values.

use crate::ast::{CallArg, Expr};
use crate::expr::const_fold::{
    eval_static_float, eval_static_int, fold_argb_color_int, fold_rgb_color,
};
use crate::expr::{format_float, quote_js_string, ExprLowerContext};

/// Resolves `AetherTheme.colors.<prop>` or `MaterialTheme.colorScheme.<prop>`
/// into a CSS variable string (`var(--color-primary)`, etc.).
pub fn try_lower_theme_expr(expr: &Expr) -> Option<String> {
    if let Expr::Member { target, name, .. } = expr {
        if let Expr::Member { target: root, name: group, .. } = target.as_ref() {
            if let Expr::Ident(root_name, _) = root.as_ref() {
                if matches!(root_name.as_str(), "AetherTheme" | "MaterialTheme") {
                    match group.as_str() {
                        "colors" | "colorScheme" => {
                            let token = material_color_role_token(name)
                                .map(str::to_string)
                                .unwrap_or_else(|| camel_to_kebab(name));
                            return Some(format!("var(--color-{token})"));
                        }
                        "spacing" | "space" => {
                            let kebab = camel_to_kebab(name);
                            return Some(format!("var(--space-{kebab})"));
                        }
                        "radius" | "shapes" => {
                            let kebab = camel_to_kebab(name);
                            return Some(format!("var(--radius-{kebab})"));
                        }
                        "typography" => {
                            let kebab = camel_to_kebab(name);
                            return Some(format!("var(--font-{kebab})"));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    None
}

/// The Aether color token (`tokens.json` `color.*`) a Material 3 `ColorScheme` role stands for,
/// for the roles Aether has no token of the same name: `MaterialTheme.colorScheme.onSurfaceVariant`
/// is `var(--color-text-muted)`. `None` for a role that is already a token (`primary`, `surface`,
/// `error`, `onPrimary`, ...) or a name that is not a role.
pub(crate) fn material_color_role_token(role: &str) -> Option<&'static str> {
    Some(match role {
        "background" | "surfaceBright" | "surfaceContainerLowest" => "surface",
        "onBackground" | "onSurface" | "inverseSurface" => "text",
        "onSurfaceVariant" => "text-muted",
        "inverseOnSurface" => "text-inverse",
        "surfaceVariant" | "surfaceDim" | "surfaceContainerHigh" | "surfaceContainerHighest" => {
            "surface-container"
        }
        "surfaceContainerLow" => "surface-subtle",
        "surfaceTint" => "primary",
        "primaryContainer" | "inversePrimary" => "primary-subtle",
        "onPrimaryContainer" => "primary",
        "secondary" => "accent",
        "onSecondary" => "on-accent",
        "secondaryContainer" => "accent-subtle",
        "onSecondaryContainer" => "accent",
        "tertiary" => "info",
        "onTertiary" => "on-info",
        "tertiaryContainer" => "info-subtle",
        "onTertiaryContainer" => "on-info-subtle",
        "errorContainer" => "error-subtle",
        "onErrorContainer" => "on-error-subtle",
        "outline" => "border-hover",
        "outlineVariant" => "border",
        "scrim" => "surface-overlay",
        _ => return None,
    })
}

/// Resolves `Color(...)` or `Color.<Named>` into a CSS color string (`#rrggbb`,
/// `rgba(...)`, `var(--...)`, or `transparent`).
pub fn try_lower_color_expr(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Member { target, name, .. } => {
            if let Expr::Ident(t_name, _) = target.as_ref() {
                if t_name == "Color" || t_name == "Colors" {
                    return match name.as_str() {
                        "White" | "white" => Some("#ffffff".to_string()),
                        "Black" | "black" => Some("#000000".to_string()),
                        "Transparent" | "transparent" => Some("transparent".to_string()),
                        "Red" | "red" => Some("#ef4444".to_string()),
                        "Green" | "green" => Some("#10b981".to_string()),
                        "Blue" | "blue" => Some("#3b82f6".to_string()),
                        "Yellow" | "yellow" => Some("#eab308".to_string()),
                        "Cyan" | "cyan" => Some("#06b6d4".to_string()),
                        "Magenta" | "magenta" => Some("#d946ef".to_string()),
                        "Gray" | "Grey" | "gray" | "grey" => Some("#6b7280".to_string()),
                        "LightGray" | "LightGrey" => Some("#d1d5db".to_string()),
                        "DarkGray" | "DarkGrey" => Some("#374151".to_string()),
                        _ => None,
                    };
                }
            }
            try_lower_theme_expr(expr)
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if fn_name == "Color" {
                    if args.len() == 1 {
                        match &args[0].value {
                            Expr::StringLit(s, _) => return Some(s.clone()),
                            other => {
                                if let Some(raw_int) = eval_static_int(other) {
                                    return Some(fold_argb_color_int(raw_int));
                                }
                            }
                        }
                    } else if args.len() == 3 || args.len() == 4 {
                        let r = eval_static_int(&args[0].value)?;
                        let g = eval_static_int(&args[1].value)?;
                        let b = eval_static_int(&args[2].value)?;
                        let a =
                            if args.len() == 4 { eval_static_float(&args[3].value) } else { None };
                        return Some(fold_rgb_color(r, g, b, a));
                    }
                }
            } else if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "copy" {
                    if let Some(base_col) = try_lower_color_expr(target) {
                        if base_col.starts_with('#') && base_col.len() == 7 {
                            if let (Ok(r), Ok(g), Ok(b)) = (
                                i64::from_str_radix(&base_col[1..3], 16),
                                i64::from_str_radix(&base_col[3..5], 16),
                                i64::from_str_radix(&base_col[5..7], 16),
                            ) {
                                let alpha_arg = find_arg(args, "alpha", Some(0));
                                if let Some(a_expr) = alpha_arg {
                                    if let Some(a_val) = eval_static_float(a_expr) {
                                        return Some(fold_rgb_color(r, g, b, Some(a_val)));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Applies a static alpha (`0.0..=1.0`) to a static color, conditional (`if`/`when`) color
/// expression, or enum/data-class color getter, returning a JS expression of `'rgba(...)'` strings.
pub fn try_apply_color_alpha(expr: &Expr, alpha: f64, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    if let Some(base_col) = try_lower_color_expr(resolved) {
        if base_col.starts_with('#') && base_col.len() == 7 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                i64::from_str_radix(&base_col[1..3], 16),
                i64::from_str_radix(&base_col[3..5], 16),
                i64::from_str_radix(&base_col[5..7], 16),
            ) {
                return Some(quote_js_string(&fold_rgb_color(r, g, b, Some(alpha))));
            }
        }
    }
    match resolved {
        Expr::Member { target, name, .. } => {
            if let Expr::Ident(t_ident, _) = target.as_ref() {
                if let Some(aliased) = ctx.expr_aliases.get(&format!("{t_ident}.{name}")) {
                    return try_apply_color_alpha(aliased, alpha, ctx);
                }
            }
            if let Some((field_names, getter_expr)) = ctx.data_class_getters.get(name) {
                let recv = ctx.lower_expr(target);
                let mut sub_ctx = ctx.clone();
                sub_ctx.aliases.insert("this".to_string(), recv.clone());
                sub_ctx.expr_aliases.insert("this".to_string(), ctx.resolve_expr(target).clone());
                for f in field_names {
                    sub_ctx.local_vars.remove(f);
                    sub_ctx.aliases.insert(f.clone(), format!("{recv}.{f}"));
                }
                return try_apply_color_alpha(getter_expr, alpha, &sub_ctx);
            }
            None
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            let t_expr = match then_branch.last()? {
                crate::ast::Stmt::Expr(e) | crate::ast::Stmt::Return { value: Some(e), .. } => e,
                _ => return None,
            };
            let e_expr = match else_branch.last()? {
                crate::ast::Stmt::Expr(e) | crate::ast::Stmt::Return { value: Some(e), .. } => e,
                _ => return None,
            };
            let t_rgba = try_apply_color_alpha(t_expr, alpha, ctx)?;
            let e_rgba = try_apply_color_alpha(e_expr, alpha, ctx)?;
            let c_js = ctx.lower_expr(cond);
            Some(format!("({c_js} ? {t_rgba} : {e_rgba})"))
        }
        Expr::WhenExpr { subject, branches, .. } => {
            let subj_js = subject.as_ref().map(|s| ctx.lower_expr(s));
            let mut pairs = Vec::new();
            let mut fallback: Option<String> = None;
            for branch in branches {
                let b_expr = match branch.body.last()? {
                    crate::ast::Stmt::Expr(e) | crate::ast::Stmt::Return { value: Some(e), .. } => {
                        e
                    }
                    _ => return None,
                };
                let b_rgba = try_apply_color_alpha(b_expr, alpha, ctx)?;
                if branch.is_else || branch.conditions.is_empty() {
                    fallback = Some(b_rgba);
                    break;
                }
                let mut conds = Vec::new();
                for c in &branch.conditions {
                    if let crate::ast::WhenCond::Expr(ce) = c {
                        let rhs = ctx.lower_expr(ce);
                        if let Some(s) = &subj_js {
                            conds.push(format!("({s} === {rhs})"));
                        } else {
                            conds.push(rhs);
                        }
                    } else {
                        return None;
                    }
                }
                pairs.push((conds.join(" || "), b_rgba));
            }
            let mut acc = fallback.unwrap_or_else(|| "'transparent'".to_string());
            for (c_js, v_js) in pairs.into_iter().rev() {
                acc = format!("({c_js} ? {v_js} : {acc})");
            }
            Some(acc)
        }
        _ => None,
    }
}

/// Lowers a color expression into a TSX style value (quoted string `'...'` or dynamic expression).
pub fn lower_color_style_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let resolved = ctx.resolve_expr(expr);
    if let Some(c) = try_lower_color_expr(resolved) {
        return quote_js_string(&c);
    }
    if let Expr::Call { callee, args, .. } = resolved {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if name == "copy" {
                if let Some(a_expr) = find_arg(args, "alpha", Some(0)) {
                    if let Some(alpha) = eval_static_float(a_expr) {
                        if let Some(rgba_js) = try_apply_color_alpha(target, alpha, ctx) {
                            return rgba_js;
                        }
                    }
                }
            }
        }
    }
    if let Expr::StringLit(s, _) = resolved {
        return quote_js_string(s);
    }
    ctx.lower_expr(expr)
}

/// Lowers a dimension expression (`16.dp`, `14.sp`, `"100%"`, `16`, or dynamic expr)
/// into a TSX style value (`16`, `'100%'`, `'var(--space-4)'`, or dynamic expr).
pub fn lower_dimension_style_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        Expr::IntLit(v, _) => v.to_string(),
        Expr::FloatLit(v, _) => format_float(*v),
        Expr::StringLit(s, _) => quote_js_string(s),
        Expr::Member { target, name, .. } if matches!(name.as_str(), "dp" | "sp") => {
            if let Some(iv) = crate::expr::const_fold::eval_const_int_with_ctx(target, ctx) {
                return iv.to_string();
            }
            if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(target, ctx) {
                return format_float(fv);
            }
            ctx.lower_expr(target)
        }
        Expr::Member { target, name, .. } if matches!(name.as_str(), "pct" | "percent") => {
            if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(target, ctx) {
                return quote_js_string(&format!("{}%", format_float(fv)));
            }
            let inner = ctx.lower_expr(target);
            format!("`21347ee2-dc33-483f-8182-5a519d8bbd5e`")
                .replace("21347ee2-dc33-483f-8182-5a519d8bbd5e", &format!("${{{inner}}}%"))
        }
        Expr::Member { target, name, .. }
            if matches!(target.as_ref(), Expr::Ident(t, _) if t == "ButtonDefaults")
                && crate::lower::composables::expressive_container_height(name).is_some() =>
        {
            let (_, dp) = crate::lower::composables::expressive_container_height(name).unwrap();
            dp.to_string()
        }
        _ => {
            if let Some(theme) = try_lower_theme_expr(expr) {
                return quote_js_string(&theme);
            }
            if let Some(iv) = crate::expr::const_fold::eval_const_int_with_ctx(expr, ctx) {
                return iv.to_string();
            }
            if let Some(fv) = crate::expr::const_fold::eval_const_float_with_ctx(expr, ctx) {
                return format_float(fv);
            }
            ctx.lower_expr(expr)
        }
    }
}

/// Lowers a `FontWeight` expression into a TSX style value (`'700'`, `'bold'`, etc.).
pub fn lower_font_weight_style_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        Expr::Member { target, name, .. } => {
            if let Expr::Ident(t, _) = target.as_ref() {
                if t == "FontWeight" {
                    let w = match name.as_str() {
                        "Thin" | "W100" => "100",
                        "ExtraLight" | "W200" => "200",
                        "Light" | "W300" => "300",
                        "Normal" | "Regular" | "W400" => "400",
                        "Medium" | "W500" => "500",
                        "SemiBold" | "W600" => "600",
                        "Bold" | "W700" => "700",
                        "ExtraBold" | "W800" => "800",
                        "Black" | "W900" => "900",
                        _ => "400",
                    };
                    return quote_js_string(w);
                }
            }
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if fn_name == "FontWeight" && !args.is_empty() {
                    if let Some(iv) = eval_static_int(&args[0].value) {
                        return quote_js_string(&iv.to_string());
                    }
                }
            }
        }
        Expr::StringLit(s, _) => {
            let mapped = match s.trim().to_ascii_lowercase().as_str() {
                "thin" => "100",
                "extralight" => "200",
                "light" => "300",
                "medium" => "500",
                "semibold" => "600",
                "extrabold" => "800",
                "black" => "900",
                _ => s.as_str(),
            };
            return quote_js_string(mapped);
        }
        Expr::IntLit(v, _) => return quote_js_string(&v.to_string()),
        _ => {}
    }
    ctx.lower_expr(expr)
}

/// Lowers a `FontStyle` expression (`FontStyle.Italic` / `"italic"`).
pub fn lower_font_style_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Member { name, .. } = expr {
        return match name.as_str() {
            "Italic" | "italic" => "'italic'".to_string(),
            _ => "'normal'".to_string(),
        };
    }
    if let Expr::StringLit(s, _) = expr {
        return quote_js_string(s);
    }
    ctx.lower_expr(expr)
}

/// Lowers a `TextAlign` expression (`TextAlign.Center`, `"center"`, etc.).
pub fn lower_text_align_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Member { name, .. } = expr {
        let a = match name.as_str() {
            "Center" | "center" => "center",
            "End" | "Right" | "end" | "right" => "right",
            "Justify" | "justify" => "justify",
            _ => "left",
        };
        return quote_js_string(a);
    }
    if let Expr::StringLit(s, _) = expr {
        return quote_js_string(s);
    }
    ctx.lower_expr(expr)
}

/// Lowers a `TextDecoration` expression (`TextDecoration.Underline`, `TextDecoration.LineThrough`).
pub fn lower_text_decoration_val(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Expr::Member { name, .. } = expr {
        let d = match name.as_str() {
            "Underline" | "underline" => "underline",
            "LineThrough" | "lineThrough" => "line-through",
            _ => "none",
        };
        return quote_js_string(d);
    }
    if let Expr::StringLit(s, _) = expr {
        return quote_js_string(s);
    }
    ctx.lower_expr(expr)
}

/// Lowers an `Arrangement` expression into `(justifyContent, gap)` style values.
pub fn lower_arrangement(expr: &Expr, ctx: &ExprLowerContext) -> (Option<String>, Option<String>) {
    match expr {
        Expr::Call { callee, args, .. } => {
            if let Expr::Member { name, .. } = callee.as_ref() {
                if name == "spacedBy" && !args.is_empty() {
                    let gap = lower_dimension_style_val(&args[0].value, ctx);
                    let align = args.get(1).and_then(|a| lower_alignment_single(&a.value));
                    return (align, Some(gap));
                }
            }
            (None, None)
        }
        Expr::Member { name, .. } => {
            let jc = match name.as_str() {
                "SpaceBetween" => Some("'space-between'".to_string()),
                "SpaceAround" => Some("'space-around'".to_string()),
                "SpaceEvenly" => Some("'space-evenly'".to_string()),
                "Center" => Some("'center'".to_string()),
                "End" | "Bottom" | "Right" => Some("'flex-end'".to_string()),
                "Start" | "Top" | "Left" => Some("'flex-start'".to_string()),
                _ => None,
            };
            (jc, None)
        }
        _ => (None, None),
    }
}

/// Lowers a 1D `Alignment.Horizontal` or `Alignment.Vertical` into an `alignItems` value.
pub fn lower_alignment_single(expr: &Expr) -> Option<String> {
    if let Expr::Member { name, .. } = expr {
        return match name.as_str() {
            "CenterHorizontally" | "CenterVertically" | "Center" => Some("'center'".to_string()),
            "End" | "Bottom" | "Right" => Some("'flex-end'".to_string()),
            "Start" | "Top" | "Left" => Some("'flex-start'".to_string()),
            _ => None,
        };
    }
    None
}

/// Lowers a 2D `Alignment` on `Modifier.align(...)` into `(alignSelf, justifySelf)`.
pub fn lower_alignment_2d_self(expr: &Expr) -> Option<(&'static str, &'static str)> {
    if let Expr::Member { name, .. } = expr {
        return match name.as_str() {
            "TopStart" => Some(("'flex-start'", "'flex-start'")),
            "TopCenter" => Some(("'flex-start'", "'center'")),
            "TopEnd" => Some(("'flex-start'", "'flex-end'")),
            "CenterStart" => Some(("'center'", "'flex-start'")),
            "CenterEnd" => Some(("'center'", "'flex-end'")),
            "BottomStart" => Some(("'flex-end'", "'flex-start'")),
            "BottomCenter" => Some(("'flex-end'", "'center'")),
            "BottomEnd" => Some(("'flex-end'", "'flex-end'")),
            _ => None,
        };
    }
    None
}

/// Lowers a 2D `Alignment` on `Box(contentAlignment = ...)` into `(alignItems,
/// justifyItemsOrContent)`.
pub fn lower_box_content_alignment(expr: &Expr) -> (Option<String>, Option<String>) {
    if let Expr::Member { name, .. } = expr {
        return match name.as_str() {
            "Center" => (Some("'center'".to_string()), Some("'center'".to_string())),
            "CenterHorizontally" => (Some("'center'".to_string()), None),
            "CenterVertically" => (None, Some("'center'".to_string())),
            // The leading edge is where a `Box` places a child by default, so a `*Start` alignment
            // sets only the vertical axis (`CenterStart` is a stock Compose "centered vertically").
            "TopStart" => (Some("'flex-start'".to_string()), None),
            "TopCenter" => (Some("'flex-start'".to_string()), Some("'center'".to_string())),
            "TopEnd" => (Some("'flex-start'".to_string()), Some("'flex-end'".to_string())),
            "CenterStart" => (Some("'center'".to_string()), None),
            "CenterEnd" => (Some("'center'".to_string()), Some("'flex-end'".to_string())),
            "BottomStart" => (Some("'flex-end'".to_string()), None),
            "BottomCenter" => (Some("'flex-end'".to_string()), Some("'center'".to_string())),
            "BottomEnd" => (Some("'flex-end'".to_string()), Some("'flex-end'".to_string())),
            "Start" | "Top" => (Some("'flex-start'".to_string()), None),
            "End" | "Bottom" => (Some("'flex-end'".to_string()), None),
            _ => (None, None),
        };
    }
    (None, None)
}

/// Lowers a `ContentScale` expression into CSS `objectFit`.
pub fn lower_content_scale(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Member { name, .. } => match name.as_str() {
            "Crop" | "crop" | " cover" | "Cover" => Some("'cover'".to_string()),
            "Fit" | "fit" | "Inside" | "Contain" => Some("'contain'".to_string()),
            "FillBounds" | "FillWidth" | "FillHeight" | "Fill" => Some("'fill'".to_string()),
            "None" => Some("'none'".to_string()),
            _ => None,
        },
        Expr::StringLit(s, _) => Some(quote_js_string(s)),
        _ => None,
    }
}

/// Extracts a corner radius value from `RoundedCornerShape(12.dp)` or `CircleShape`.
pub fn extract_shape_radius(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    match ctx.resolve_expr(expr) {
        Expr::Ident(name, _) if name == "CircleShape" => Some("9999".to_string()),
        Expr::Member { name, .. } if name == "CircleShape" => Some("9999".to_string()),
        Expr::Ident(name, _) if name == "RectangleShape" => Some("0".to_string()),
        Expr::Member { name, .. } if name == "RectangleShape" => Some("0".to_string()),
        Expr::Call { callee, args, .. } => {
            if let Expr::Ident(fn_name, _) = callee.as_ref() {
                if matches!(
                    fn_name.as_str(),
                    "RoundedCornerShape" | "AbsoluteRoundedCornerShape" | "CornerBasedShape"
                ) && !args.is_empty()
                {
                    return Some(lower_dimension_style_val(&args[0].value, ctx));
                }
            }
            None
        }
        other => Some(lower_dimension_style_val(other, ctx)),
    }
}

/// Applies shape corner radii (uniform or per-corner `RoundedCornerShape` /
/// `AbsoluteRoundedCornerShape`) to `styles`.
pub fn apply_shape_radius(expr: &Expr, ctx: &ExprLowerContext, styles: &mut Vec<(String, String)>) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(
                fn_name.as_str(),
                "RoundedCornerShape" | "AbsoluteRoundedCornerShape" | "CornerBasedShape"
            ) {
                let has_named_corners = args.iter().any(|a| {
                    matches!(
                        a.name.as_deref(),
                        Some(
                            "topStart"
                                | "topEnd"
                                | "bottomEnd"
                                | "bottomStart"
                                | "topLeft"
                                | "topRight"
                                | "bottomRight"
                                | "bottomLeft"
                        )
                    )
                });
                if has_named_corners {
                    for a in args {
                        let Some(corner_name) = a.name.as_deref() else { continue };
                        let css_key = match corner_name {
                            "topStart" => "borderTopStartRadius",
                            "topEnd" => "borderTopEndRadius",
                            "bottomEnd" => "borderBottomEndRadius",
                            "bottomStart" => "borderBottomStartRadius",
                            "topLeft" => "borderTopLeftRadius",
                            "topRight" => "borderTopRightRadius",
                            "bottomRight" => "borderBottomRightRadius",
                            "bottomLeft" => "borderBottomLeftRadius",
                            _ => continue,
                        };
                        styles
                            .push((css_key.to_string(), lower_dimension_style_val(&a.value, ctx)));
                    }
                    return;
                }
                if args.len() == 4 && args.iter().all(|a| a.name.is_none()) {
                    let keys = if fn_name == "AbsoluteRoundedCornerShape" {
                        [
                            "borderTopLeftRadius",
                            "borderTopRightRadius",
                            "borderBottomRightRadius",
                            "borderBottomLeftRadius",
                        ]
                    } else {
                        [
                            "borderTopStartRadius",
                            "borderTopEndRadius",
                            "borderBottomEndRadius",
                            "borderBottomStartRadius",
                        ]
                    };
                    for (k, a) in keys.into_iter().zip(args.iter()) {
                        styles.push((k.to_string(), lower_dimension_style_val(&a.value, ctx)));
                    }
                    return;
                }
            }
        }
    }
    if let Some(rad) = extract_shape_radius(resolved, ctx) {
        styles.push(("borderRadius".to_string(), rad));
    }
}

/// Built-in `@layer components` class (`core/styles/aether-components.css`) for a
/// `MaterialTheme.typography.*` / `AetherTheme.typography.*` role, so app stylesheets can
/// override type-scale defaults without fighting inline styles.
pub fn typography_role_class(role: &str) -> Option<&'static str> {
    match role {
        "displayLarge" => Some("ae-display-lg"),
        "displayMedium" => Some("ae-display-md"),
        "displaySmall" => Some("ae-display-sm"),
        "headlineLarge" => Some("ae-headline-lg"),
        "headlineMedium" => Some("ae-headline-md"),
        "headlineSmall" => Some("ae-headline-sm"),
        "titleLarge" => Some("ae-title-lg"),
        "titleMedium" => Some("ae-title-md"),
        "titleSmall" => Some("ae-title-sm"),
        "bodyLarge" => Some("ae-body-lg"),
        "bodyMedium" => Some("ae-body-md"),
        "bodySmall" => Some("ae-body-sm"),
        "labelLarge" => Some("ae-label-lg"),
        "labelMedium" => Some("ae-label-md"),
        "labelSmall" => Some("ae-label-sm"),
        _ => None,
    }
}

/// Applies `TextStyle(...)`, `.copy(...)`, or `MaterialTheme.typography.*` /
/// `AetherTheme.typography.*` properties to `classes` (for theme type roles) and `styles`
/// (for explicit inline overrides).
pub fn apply_text_style_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    classes: &mut Vec<String>,
    styles: &mut Vec<(String, String)>,
) {
    let resolved = ctx.resolve_expr(expr);
    match resolved {
        Expr::Call { callee, args, .. } => {
            let is_text_style = match callee.as_ref() {
                Expr::Ident(fn_name, _)
                    if matches!(fn_name.as_str(), "TextStyle" | "SpanStyle") =>
                {
                    true
                }
                Expr::Member { target, name, .. }
                    if matches!(name.as_str(), "copy" | "toSpanStyle") =>
                {
                    apply_text_style_expr(target, ctx, classes, styles);
                    true
                }
                _ => false,
            };
            if is_text_style {
                for arg in args {
                    let Some(k) = arg.name.as_deref() else { continue };
                    match k {
                        "color" => {
                            styles.push((
                                "color".to_string(),
                                lower_color_style_val(&arg.value, ctx),
                            ));
                        }
                        "background" | "backgroundColor" => {
                            styles.push((
                                "backgroundColor".to_string(),
                                lower_color_style_val(&arg.value, ctx),
                            ));
                        }
                        "fontSize" => {
                            styles.push((
                                "fontSize".to_string(),
                                lower_dimension_style_val(&arg.value, ctx),
                            ));
                        }
                        "lineHeight" => {
                            styles.push((
                                "lineHeight".to_string(),
                                lower_dimension_style_val(&arg.value, ctx),
                            ));
                        }
                        "letterSpacing" => {
                            styles.push((
                                "letterSpacing".to_string(),
                                lower_dimension_style_val(&arg.value, ctx),
                            ));
                        }
                        "fontWeight" => {
                            styles.push((
                                "fontWeight".to_string(),
                                lower_font_weight_style_val(&arg.value, ctx),
                            ));
                        }
                        "fontStyle" => {
                            styles.push((
                                "fontStyle".to_string(),
                                lower_font_style_val(&arg.value, ctx),
                            ));
                        }
                        "fontFamily" => {
                            let fam = match &arg.value {
                                Expr::StringLit(s, _) => quote_js_string(s),
                                Expr::Member { name, .. } => {
                                    quote_js_string(&name.to_ascii_lowercase())
                                }
                                other => ctx.lower_expr(other),
                            };
                            styles.push(("fontFamily".to_string(), fam));
                        }
                        "textAlign" => {
                            styles.push((
                                "textAlign".to_string(),
                                lower_text_align_val(&arg.value, ctx),
                            ));
                        }
                        "textDecoration" => {
                            styles.push((
                                "textDecoration".to_string(),
                                lower_text_decoration_val(&arg.value, ctx),
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        Expr::Member { name, .. } => {
            if let Some(cls) = typography_role_class(name) {
                if !classes.iter().any(|c| c == cls) {
                    classes.push(cls.to_string());
                }
            }
        }
        _ => {}
    }
}

/// Helper to convert `camelCase` to `kebab-case`.
pub fn camel_to_kebab(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Finds a named argument or falls back to positional index `pos`.
pub fn find_arg<'a>(args: &'a [CallArg], name: &str, pos: Option<usize>) -> Option<&'a Expr> {
    if let Some(found) = args.iter().find(|a| a.name.as_deref() == Some(name)) {
        return Some(&found.value);
    }
    if let Some(idx) = pos {
        if let Some(arg) = args.get(idx) {
            if arg.name.is_none() {
                return Some(&arg.value);
            }
        }
    }
    None
}

/// Lowers `Brush.verticalGradient(...)`, `Brush.horizontalGradient(...)`,
/// `Brush.linearGradient(...)`, or `Brush.radialGradient(...)` to a quoted CSS
/// `linear-gradient(...)` / `radial-gradient(...)` string.
pub fn try_lower_brush_gradient(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    let Expr::Call { callee, args, .. } = resolved else {
        return None;
    };
    let fn_name = match callee.as_ref() {
        Expr::Member { name, .. } => name.as_str(),
        Expr::Ident(name, _) => name.as_str(),
        _ => return None,
    };
    let (is_radial, angle) = match fn_name {
        "verticalGradient" => (false, "180deg"),
        "horizontalGradient" => (false, "90deg"),
        "linearGradient" => (false, "180deg"),
        "radialGradient" => (true, ""),
        _ => return None,
    };

    let mut stop_exprs: Vec<&Expr> = Vec::new();
    if let Some(colors_arg) = find_arg(args, "colors", Some(0)) {
        let resolved_colors = ctx.resolve_expr(colors_arg);
        if let Expr::Call { callee: c_callee, args: c_args, .. } = resolved_colors {
            if matches!(c_callee.as_ref(), Expr::Ident(n, _) if matches!(n.as_str(), "listOf" | "mutableListOf" | "arrayOf"))
            {
                for a in c_args {
                    stop_exprs.push(&a.value);
                }
            }
        }
    }
    if stop_exprs.is_empty() {
        for a in args {
            if a.name.is_none() {
                stop_exprs.push(&a.value);
            }
        }
    }

    let mut stops = Vec::new();
    for se in stop_exprs {
        if let Expr::Binary { op: crate::ast::BinOp::To, left, right, .. } = se {
            let color_raw = lower_color_style_val(right, ctx);
            let color_unquoted = color_raw.trim_matches('\'');
            let pct = eval_static_float(left).map(|v| (v * 100.0).round() as i64);
            if let Some(p) = pct {
                stops.push(format!("{color_unquoted} {p}%"));
            } else {
                stops.push(color_unquoted.to_string());
            }
        } else {
            let color_raw = lower_color_style_val(se, ctx);
            stops.push(color_raw.trim_matches('\'').to_string());
        }
    }
    if stops.len() < 2 {
        return None;
    }
    let css = if is_radial {
        format!("radial-gradient(circle, {})", stops.join(", "))
    } else {
        format!("linear-gradient({angle}, {})", stops.join(", "))
    };
    Some(quote_js_string(&css))
}
