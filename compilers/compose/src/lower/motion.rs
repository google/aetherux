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

//! Compose animation specs and visibility transitions as declarative transitions
//! (STATE_SEMANTICS.md §17, §30).
//!
//! `animate*AsState(..., animationSpec = ...)` values, `Modifier.animateContentSize()` and
//! `AnimatedVisibility(enter = ..., exit = ...)` lower to the JSX backend's
//! `style={{ transition: ... }}`, `enterFrom` and `exitTo`, the same forms every dialect
//! lowers to:
//!
//! * `spring()` is the platform default spring; `spring(dampingRatio, stiffness)` (literals or
//!   `Spring.*` constants) an explicit one; `MaterialTheme.motionScheme.*Spec()` the matching
//!   preset.
//! * `tween(durationMillis, delayMillis, easing)` a duration and exact cubic-bezier (Compose's
//!   and Material's named easings map to their control points); `snap()` no animation.

use crate::ast::{BinOp, CallArg, Expr, LambdaExpr, LambdaParam, Stmt, UnaryOp};
use crate::expr::const_fold::{eval_const_float_with_ctx, eval_const_int_with_ctx};
use crate::expr::{AnimatedValueSpec, ExprLowerContext};
use crate::lower::styles::find_arg;

/// The callee name of a call (`spring`, `defaultSpatialSpec`).
fn callee_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident(n, _) | Expr::Member { name: n, .. } => Some(n.as_str()),
            _ => None,
        },
        _ => None,
    }
}

fn call_args(expr: &Expr) -> &[CallArg] {
    match expr {
        Expr::Call { args, .. } => args.as_slice(),
        _ => &[],
    }
}

/// `Spring.DampingRatio*` / `Spring.Stiffness*` constants and literals.
fn spring_number(expr: &Expr, ctx: &ExprLowerContext) -> Option<f64> {
    if let Expr::Member { name, .. } = expr {
        let v = match name.as_str() {
            "DampingRatioHighBouncy" => 0.2,
            "DampingRatioMediumBouncy" => 0.5,
            "DampingRatioLowBouncy" => 0.75,
            "DampingRatioNoBouncy" => 1.0,
            "StiffnessHigh" => 10_000.0,
            "StiffnessMedium" => 1500.0,
            "StiffnessMediumLow" => 400.0,
            "StiffnessLow" => 200.0,
            "StiffnessVeryLow" => 50.0,
            _ => return None,
        };
        return Some(v);
    }
    eval_const_float_with_ctx(expr, ctx)
}

/// `380`, `0.5`: the shortest text of a number.
fn num(v: f64) -> String {
    let s = format!("{}", (v * 10_000.0).round() / 10_000.0);
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// A named easing's CSS form: Compose's `*Easing` constants and the `Ease*` family.
fn named_easing(name: &str) -> Option<&'static str> {
    Some(match name {
        "LinearEasing" | "Linear" => "linear",
        "FastOutSlowInEasing" => "cubic-bezier(0.4, 0, 0.2, 1)",
        "LinearOutSlowInEasing" => "cubic-bezier(0, 0, 0.2, 1)",
        "FastOutLinearInEasing" => "cubic-bezier(0.4, 0, 1, 1)",
        "Ease" => "ease",
        "EaseIn" => "ease-in",
        "EaseOut" => "ease-out",
        "EaseInOut" => "ease-in-out",
        "EaseInCubic" => "cubic-bezier(0.32, 0, 0.67, 0)",
        "EaseOutCubic" => "cubic-bezier(0.33, 1, 0.68, 1)",
        "EaseInOutCubic" => "cubic-bezier(0.65, 0, 0.35, 1)",
        "EaseInQuad" => "cubic-bezier(0.11, 0, 0.5, 0)",
        "EaseOutQuad" => "cubic-bezier(0.5, 1, 0.89, 1)",
        "EaseInOutQuad" => "cubic-bezier(0.45, 0, 0.55, 1)",
        "EaseInSine" => "cubic-bezier(0.12, 0, 0.39, 0)",
        "EaseOutSine" => "cubic-bezier(0.61, 1, 0.88, 1)",
        "EaseInOutSine" => "cubic-bezier(0.37, 0, 0.63, 1)",
        "EaseInExpo" => "cubic-bezier(0.7, 0, 0.84, 0)",
        "EaseOutExpo" => "cubic-bezier(0.16, 1, 0.3, 1)",
        "EaseInOutExpo" => "cubic-bezier(0.87, 0, 0.13, 1)",
        "EaseInBack" => "cubic-bezier(0.36, 0, 0.66, -0.56)",
        "EaseOutBack" => "cubic-bezier(0.34, 1.56, 0.64, 1)",
        "EaseInOutBack" => "cubic-bezier(0.68, -0.6, 0.32, 1.6)",
        // Material 3 easing tokens (`MotionTokens` / `EasingTokens`).
        "EmphasizedEasing" | "EasingEmphasizedCubicBezier" => "cubic-bezier(0.2, 0, 0, 1)",
        "EmphasizedDecelerateEasing" | "EasingEmphasizedDecelerateCubicBezier" => {
            "cubic-bezier(0.05, 0.7, 0.1, 1)"
        }
        "EmphasizedAccelerateEasing" | "EasingEmphasizedAccelerateCubicBezier" => {
            "cubic-bezier(0.3, 0, 0.8, 0.15)"
        }
        "StandardEasing" | "EasingStandardCubicBezier" => "cubic-bezier(0.2, 0, 0, 1)",
        "StandardDecelerateEasing" | "EasingStandardDecelerateCubicBezier" => {
            "cubic-bezier(0, 0, 0, 1)"
        }
        "StandardAccelerateEasing" | "EasingStandardAccelerateCubicBezier" => {
            "cubic-bezier(0.3, 0, 1, 1)"
        }
        _ => return None,
    })
}

/// The CSS timing function of an easing expression, `None` when it is not a named easing or a
/// literal `CubicBezierEasing`.
fn easing_css(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    match expr {
        Expr::Ident(n, _) | Expr::Member { name: n, .. } => named_easing(n).map(str::to_string),
        Expr::Call { .. } if callee_name(expr) == Some("CubicBezierEasing") => {
            let a = call_args(expr);
            let v: Option<Vec<f64>> = (0..4)
                .map(|i| a.get(i).and_then(|x| eval_const_float_with_ctx(&x.value, ctx)))
                .collect();
            let v = v?;
            Some(format!(
                "cubic-bezier({}, {}, {}, {})",
                num(v[0]),
                num(v[1]),
                num(v[2]),
                num(v[3])
            ))
        }
        _ => None,
    }
}

/// An `AnimationSpec` expression as a transition timing, or `None` when it has no declarative
/// equivalent (`keyframes`, `infiniteRepeatable`, a spec built at run time).
pub fn motion_of_spec(expr: &Expr, ctx: &ExprLowerContext) -> Option<AnimatedValueSpec> {
    let resolved = ctx.resolve_expr(expr);
    let name = callee_name(resolved)?;
    let args = call_args(resolved);
    match name {
        "spring" => {
            let z = find_arg(args, "dampingRatio", Some(0)).and_then(|e| spring_number(e, ctx));
            let k = find_arg(args, "stiffness", Some(1)).and_then(|e| spring_number(e, ctx));
            if z.is_none() && k.is_none() {
                return Some(AnimatedValueSpec::spring("spring"));
            }
            // Compose's own defaults for the field the author left out.
            let (z, k) = (z.unwrap_or(1.0), k.unwrap_or(1500.0));
            Some(AnimatedValueSpec::spring(&format!("spring({}, {})", num(k), num(z))))
        }
        "defaultSpatialSpec" => Some(AnimatedValueSpec::spring("spring")),
        "fastSpatialSpec" => Some(AnimatedValueSpec::spring("spring(snappy)")),
        "slowSpatialSpec" => Some(AnimatedValueSpec::spring("spring(gentle)")),
        "defaultEffectsSpec" | "fastEffectsSpec" | "slowEffectsSpec" => {
            Some(AnimatedValueSpec::spring("spring(effects)"))
        }
        "tween" => {
            let duration = find_arg(args, "durationMillis", Some(0))
                .map(|e| eval_const_int_with_ctx(e, ctx))
                .unwrap_or(Some(300))?;
            let delay = find_arg(args, "delayMillis", Some(1))
                .map(|e| eval_const_int_with_ctx(e, ctx))
                .unwrap_or(Some(0))?;
            let easing = match find_arg(args, "easing", Some(2)) {
                Some(e) => easing_css(ctx.resolve_expr(e), ctx)?,
                None => "cubic-bezier(0.4, 0, 0.2, 1)".to_string(),
            };
            Some(AnimatedValueSpec::curve(duration.max(0), delay.max(0), &easing))
        }
        "snap" => {
            let delay = find_arg(args, "delayMillis", Some(0))
                .and_then(|e| eval_const_int_with_ctx(e, ctx))
                .unwrap_or(0);
            Some(AnimatedValueSpec::curve(0, delay.max(0), "linear"))
        }
        _ => None,
    }
}

/// The timing of an `animate*AsState` call: its `animationSpec`, else Compose's default for
/// that call (a spring), which is the platform default spring.
pub fn motion_of_animate_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
) -> Option<AnimatedValueSpec> {
    match find_arg(args, "animationSpec", Some(1)) {
        Some(spec) => motion_of_spec(spec, ctx),
        None => Some(AnimatedValueSpec::spring("spring")),
    }
}

/// The CSS property a modifier animates when its value is an animated state, if any.
pub fn modifier_property(modifier: &str) -> Option<&'static str> {
    Some(match modifier {
        "alpha" | "opacity" => "opacity",
        "scale" | "rotate" | "offset" | "absoluteOffset" | "graphicsLayer" => "transform",
        "background" => "background-color",
        "width" | "requiredWidth" => "width",
        "height" | "requiredHeight" => "height",
        "size" | "requiredSize" => "width,height",
        _ => return None,
    })
}

/// The `animate*AsState` values `args` read.
pub fn animated_values_in<'c>(
    args: &[CallArg],
    trailing: Option<&LambdaExpr>,
    ctx: &'c ExprLowerContext,
) -> Vec<&'c AnimatedValueSpec> {
    let mut names = Vec::new();
    for a in args {
        collect_idents(&a.value, &mut names);
    }
    if let Some(l) = trailing {
        for s in &l.body {
            collect_stmt_idents(s, &mut names);
        }
    }
    let mut out: Vec<&AnimatedValueSpec> = Vec::new();
    for n in names {
        if let Some(spec) = ctx.animated_values.get(&n) {
            if !out.contains(&spec) {
                out.push(spec);
            }
        }
    }
    out
}

fn collect_stmt_idents(s: &Stmt, out: &mut Vec<String>) {
    match s {
        Stmt::Expr(e) => collect_idents(e, out),
        Stmt::Assign { value, .. } => collect_idents(value, out),
        _ => {}
    }
}

fn collect_idents(e: &Expr, out: &mut Vec<String>) {
    match e {
        Expr::Ident(n, _) => out.push(n.clone()),
        Expr::Unary { expr, .. } | Expr::TypeCast { expr, .. } | Expr::IsCheck { expr, .. } => {
            collect_idents(expr, out)
        }
        Expr::Binary { left, right, .. } => {
            collect_idents(left, out);
            collect_idents(right, out);
        }
        Expr::Member { target, .. } => collect_idents(target, out),
        Expr::Index { target, index, .. } => {
            collect_idents(target, out);
            collect_idents(index, out);
        }
        Expr::Call { callee, args, trailing_lambda, .. } => {
            collect_idents(callee, out);
            for a in args {
                collect_idents(&a.value, out);
            }
            if let Some(l) = trailing_lambda {
                for s in &l.body {
                    collect_stmt_idents(s, out);
                }
            }
        }
        Expr::Lambda(l) => {
            for s in &l.body {
                collect_stmt_idents(s, out);
            }
        }
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            collect_idents(cond, out);
            for s in then_branch.iter().chain(else_branch) {
                collect_stmt_idents(s, out);
            }
        }
        _ => {}
    }
}

/// Appends `entry` (`opacity 300ms ease`) to the `transition` style in `styles`, a quoted JS
/// string.
pub fn push_transition(styles: &mut Vec<(String, String)>, entry: &str) {
    if let Some((_, v)) = styles.iter_mut().find(|(k, _)| k == "transition") {
        let inner = v.trim_matches('\'');
        if inner.split(", ").any(|e| e == entry) {
            return;
        }
        *v = format!("'{inner}, {entry}'");
    } else {
        styles.push(("transition".to_string(), format!("'{entry}'")));
    }
}

/// One `AnimatedVisibility` enter or exit transition: the endpoints (`opacity: 0`, a
/// `transform`, `height: 0`) and the timing per CSS property.
#[derive(Default)]
pub struct VisibilityMotion {
    pub opacity: Option<f64>,
    pub transforms: Vec<String>,
    pub height: Option<f64>,
    pub width: Option<f64>,
    pub timings: Vec<(String, AnimatedValueSpec)>,
}

impl VisibilityMotion {
    /// The `enterFrom` / `exitTo` object literal, or `None` when it moves nothing.
    pub fn endpoints_js(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(o) = self.opacity {
            parts.push(format!("opacity: {}", num(o)));
        }
        if !self.transforms.is_empty() {
            parts.push(format!("transform: '{}'", self.transforms.join(" ")));
        }
        if let Some(w) = self.width {
            parts.push(format!("width: {}", num(w)));
        }
        if let Some(h) = self.height {
            parts.push(format!("height: {}", num(h)));
        }
        (!parts.is_empty()).then(|| format!("{{{{ {} }}}}", parts.join(", ")))
    }
}

/// `fadeIn() + slideInVertically { 40 }` as endpoints and timings. `exit` reads the `*Out`
/// family. A slide by a fraction of the content size (`{ it }`, Compose's default `-it / 2`)
/// slides by that fraction of the node's own size.
pub fn visibility_motion(expr: &Expr, ctx: &ExprLowerContext, exit: bool) -> VisibilityMotion {
    let mut m = VisibilityMotion::default();
    add_visibility(ctx.resolve_expr(expr), ctx, exit, &mut m);
    m
}

/// The lambda of a slide transition: the named `name` argument, the second positional one
/// (`slideInVertically(animationSpec, initialOffsetY)`), or the trailing lambda.
fn slide_lambda<'a>(
    args: &'a [CallArg],
    trailing: Option<&'a LambdaExpr>,
    name: &str,
) -> Option<&'a LambdaExpr> {
    find_arg(args, name, Some(1))
        .and_then(|e| if let Expr::Lambda(l) = e { Some(l) } else { None })
        .or(trailing)
}

/// The lambda's size parameter (`it` when unnamed) and its result expression.
fn lambda_result(l: &LambdaExpr) -> (&str, Option<&Expr>) {
    let param = match l.params.first() {
        Some(LambdaParam::Single(p)) => p.as_str(),
        _ => "it",
    };
    let body = match l.body.last() {
        Some(Stmt::Expr(e)) | Some(Stmt::Return { value: Some(e), .. }) => Some(e),
        _ => None,
    };
    (param, body)
}

/// A slide offset as a CSS translate length: linear in the size (`is_unit`) as a percentage of
/// the node's own size (§17.3), a constant in px, `None` otherwise.
fn offset_length(
    e: &Expr,
    is_unit: &dyn Fn(&Expr) -> bool,
    ctx: &ExprLowerContext,
) -> Option<String> {
    if let Some(f) = size_fraction(e, is_unit, ctx) {
        return Some(format!("{}%", num(f * 100.0)));
    }
    eval_const_float_with_ctx(e, ctx).map(|v| format!("{}px", num(v)))
}

/// The slide offset of `slideInVertically { ... }` (and the other one-axis slides) as a CSS
/// translate length: a literal lambda (`{ 40 }`) in px, one linear in the lambda's size parameter
/// (`{ it }`, `{ -it / 2 }`, `{ fullHeight * 3 / 4 }`) as a percentage of the node's own size
/// (§17.3), and no lambda as Compose's default, half the size toward the start (`-50%`). Any
/// other form slides by 24 px; the validator warns about it (`AE2002`).
fn lambda_offset(
    args: &[CallArg],
    trailing: Option<&LambdaExpr>,
    name: &str,
    ctx: &ExprLowerContext,
) -> String {
    let Some(l) = slide_lambda(args, trailing, name) else { return "-50%".to_string() };
    let (param, body) = lambda_result(l);
    body.and_then(|e| offset_length(e, &|x| is_ident(x, param), ctx))
        .unwrap_or_else(|| "24px".to_string())
}

/// `slideIn { IntOffset(x, y) }` / `slideOut { ... }`: the two offset expressions, each relative
/// to the size parameter's `width` / `height`.
fn int_offset_parts(l: &LambdaExpr) -> Option<(&str, &Expr, &Expr)> {
    let (param, body) = lambda_result(l);
    let body = body?;
    if callee_name(body) != Some("IntOffset") {
        return None;
    }
    let args = call_args(body);
    let x = find_arg(args, "x", Some(0))?;
    let y = find_arg(args, "y", Some(1))?;
    Some((param, x, y))
}

fn is_ident(e: &Expr, param: &str) -> bool {
    matches!(e, Expr::Ident(n, _) if n == param)
}

fn is_size_member(e: &Expr, param: &str, member: &str) -> bool {
    matches!(e, Expr::Member { target, name, .. } if name == member && is_ident(target, param))
}

/// `expr` as `k * unit` (`it`, `-it`, `it / 2`, `it.div(2)`, `fullHeight * 3 / 4`): `Some(k)`, or
/// `None` when it isn't linear in the unit with constant factors.
fn size_fraction(
    expr: &Expr,
    is_unit: &dyn Fn(&Expr) -> bool,
    ctx: &ExprLowerContext,
) -> Option<f64> {
    if let Expr::Call { callee, args, .. } = expr {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            match (name.as_str(), args.len()) {
                // `(it * 0.75f).toInt()`, `(it / 2).roundToInt()`: the conversion keeps the fraction.
                ("toInt" | "roundToInt" | "toFloat", 0) => {
                    return size_fraction(target, is_unit, ctx);
                }
                ("times", 1) => {
                    let k = eval_const_float_with_ctx(&args[0].value, ctx)?;
                    return size_fraction(target, is_unit, ctx).map(|f| f * k);
                }
                ("div", 1) => {
                    let k = eval_const_float_with_ctx(&args[0].value, ctx).filter(|k| *k != 0.0)?;
                    return size_fraction(target, is_unit, ctx).map(|f| f / k);
                }
                ("unaryMinus", 0) => return size_fraction(target, is_unit, ctx).map(|f| -f),
                _ => {}
            }
        }
    }
    if is_unit(expr) {
        return Some(1.0);
    }
    match expr {
        Expr::Unary { op: UnaryOp::Neg, expr, .. } => size_fraction(expr, is_unit, ctx).map(|f| -f),
        Expr::Unary { op: UnaryOp::Pos, expr, .. } => size_fraction(expr, is_unit, ctx),
        Expr::Binary { op: BinOp::Mul, left, right, .. } => size_fraction(left, is_unit, ctx)
            .zip(eval_const_float_with_ctx(right, ctx))
            .or_else(|| {
                size_fraction(right, is_unit, ctx).zip(eval_const_float_with_ctx(left, ctx))
            })
            .map(|(f, k)| f * k),
        Expr::Binary { op: BinOp::Div, left, right, .. } => {
            let k = eval_const_float_with_ctx(right, ctx).filter(|k| *k != 0.0)?;
            size_fraction(left, is_unit, ctx).map(|f| f / k)
        }
        _ => None,
    }
}

/// Whether `e` mentions the size (`is_unit`) anywhere.
fn mentions_unit(e: &Expr, is_unit: &dyn Fn(&Expr) -> bool) -> bool {
    if is_unit(e) {
        return true;
    }
    match e {
        Expr::Unary { expr, .. } => mentions_unit(expr, is_unit),
        Expr::Binary { left, right, .. } => {
            mentions_unit(left, is_unit) || mentions_unit(right, is_unit)
        }
        Expr::Member { target, .. } => mentions_unit(target, is_unit),
        Expr::Call { callee, args, .. } => {
            mentions_unit(callee, is_unit) || args.iter().any(|a| mentions_unit(&a.value, is_unit))
        }
        _ => false,
    }
}

/// Whether `e` has the shape `size_fraction` lowers, judged without constant values: the unit
/// scaled by factors that don't mention it.
fn linear_shape(e: &Expr, is_unit: &dyn Fn(&Expr) -> bool) -> bool {
    if is_unit(e) {
        return true;
    }
    match e {
        Expr::Unary { op: UnaryOp::Neg | UnaryOp::Pos, expr, .. } => linear_shape(expr, is_unit),
        Expr::Binary { op: BinOp::Mul, left, right, .. } => {
            (linear_shape(left, is_unit) && !mentions_unit(right, is_unit))
                || (linear_shape(right, is_unit) && !mentions_unit(left, is_unit))
        }
        Expr::Binary { op: BinOp::Div, left, right, .. } => {
            linear_shape(left, is_unit) && !mentions_unit(right, is_unit)
        }
        Expr::Call { callee, args, .. } => match callee.as_ref() {
            Expr::Member { target, name, .. } => match (name.as_str(), args.len()) {
                ("toInt" | "roundToInt" | "toFloat" | "unaryMinus", 0) => {
                    linear_shape(target, is_unit)
                }
                ("times" | "div", 1) => {
                    linear_shape(target, is_unit) && !mentions_unit(&args[0].value, is_unit)
                }
                _ => false,
            },
            _ => false,
        },
        _ => false,
    }
}

/// Whether a slide offset falls back to 24 px: it mentions the size but isn't linear in it.
/// Offsets that don't mention the size are constants the lowering folds (or named values it
/// resolves), so they aren't flagged here.
fn offset_falls_back(e: &Expr, is_unit: &dyn Fn(&Expr) -> bool) -> bool {
    mentions_unit(e, is_unit) && !linear_shape(e, is_unit)
}

fn add_visibility(expr: &Expr, ctx: &ExprLowerContext, exit: bool, m: &mut VisibilityMotion) {
    if let Expr::Binary { op: BinOp::Add, left, right, .. } = expr {
        add_visibility(ctx.resolve_expr(left), ctx, exit, m);
        add_visibility(ctx.resolve_expr(right), ctx, exit, m);
        return;
    }
    let Some(name) = callee_name(expr) else { return };
    let args = call_args(expr);
    let trailing = match expr {
        Expr::Call { trailing_lambda, .. } => trailing_lambda.as_deref(),
        _ => None,
    };
    // Every enter / exit transition takes `animationSpec` first (`fadeIn(tween(150))`);
    // `motion_of_spec` ignores a first argument that is not a spec.
    let spec = find_arg(args, "animationSpec", Some(0))
        .and_then(|s| motion_of_spec(s, ctx))
        .unwrap_or_else(|| AnimatedValueSpec::spring("spring"));
    let property = match (name, exit) {
        ("fadeIn", false) | ("fadeOut", true) => {
            let key = if exit { "targetAlpha" } else { "initialAlpha" };
            m.opacity = Some(
                find_arg(args, key, Some(1))
                    .and_then(|e| eval_const_float_with_ctx(e, ctx))
                    .unwrap_or(0.0),
            );
            "opacity"
        }
        ("scaleIn", false) | ("scaleOut", true) => {
            let key = if exit { "targetScale" } else { "initialScale" };
            let s = find_arg(args, key, Some(1))
                .and_then(|e| eval_const_float_with_ctx(e, ctx))
                .unwrap_or(0.0);
            m.transforms.push(format!("scale({})", num(s)));
            "transform"
        }
        ("slideInVertically", false) | ("slideOutVertically", true) => {
            let key = if exit { "targetOffsetY" } else { "initialOffsetY" };
            m.transforms.push(format!("translateY({})", lambda_offset(args, trailing, key, ctx)));
            "transform"
        }
        ("slideInHorizontally", false) | ("slideOutHorizontally", true) => {
            let key = if exit { "targetOffsetX" } else { "initialOffsetX" };
            m.transforms.push(format!("translateX({})", lambda_offset(args, trailing, key, ctx)));
            "transform"
        }
        ("slideIn", false) | ("slideOut", true) => {
            let key = if exit { "targetOffset" } else { "initialOffset" };
            let Some((param, x, y)) = slide_lambda(args, trailing, key).and_then(int_offset_parts)
            else {
                return;
            };
            let x = offset_length(x, &|e| is_size_member(e, param, "width"), ctx);
            let y = offset_length(y, &|e| is_size_member(e, param, "height"), ctx);
            let before = m.transforms.len();
            for (axis, len) in [("X", x), ("Y", y)] {
                let len = len.unwrap_or_else(|| "24px".to_string());
                if len != "0px" && len != "0%" {
                    m.transforms.push(format!("translate{axis}({len})"));
                }
            }
            if m.transforms.len() == before {
                return;
            }
            "transform"
        }
        ("expandVertically", false) | ("shrinkVertically", true) => {
            m.height = Some(0.0);
            "height"
        }
        ("expandHorizontally", false) | ("shrinkHorizontally", true) => {
            m.width = Some(0.0);
            "width"
        }
        ("expandIn", false) | ("shrinkOut", true) => {
            m.width = Some(0.0);
            m.height = Some(0.0);
            m.timings.push(("width".into(), spec.clone()));
            "height"
        }
        _ => return,
    };
    m.timings.push((property.to_string(), spec));
}

/// The `transition` entries of an enter and exit motion: one per CSS property, the enter's
/// timing winning when both name one.
pub fn visibility_transition(enter: &VisibilityMotion, exit: &VisibilityMotion) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for (prop, spec) in enter.timings.iter().chain(&exit.timings) {
        if seen.contains(&prop.as_str()) {
            continue;
        }
        seen.push(prop);
        out.push(spec.css_entry(prop));
    }
    out
}

/// The finding for an animation construct with no declarative equivalent (STATE_SEMANTICS.md
/// §17, §30), reported by the validator as a warning: the value still lowers to its target, so
/// the screen renders, but it does not animate.
pub fn unsupported_animation(
    callee: &str,
    args: &[CallArg],
    trailing: Option<&LambdaExpr>,
) -> Option<String> {
    let ctx = ExprLowerContext::new();
    let name = callee.rsplit('.').next().unwrap_or(callee);
    match name {
        "animateFloatAsState"
        | "animateDpAsState"
        | "animateIntAsState"
        | "animateColorAsState"
        | "animateSizeAsState"
        | "animateOffsetAsState" => {
            let spec = find_arg(args, "animationSpec", Some(1))?;
            if motion_of_spec(spec, &ctx).is_some() || !matches!(spec, Expr::Call { .. }) {
                return None;
            }
            Some(format!(
                "`{name}` animationSpec `{}` has no declarative equivalent; the value jumps to \
                 its target. Use `spring(...)`, `tween(...)`, `snap()` or a \
                 `MaterialTheme.motionScheme` spec.",
                callee_name(spec).unwrap_or("?")
            ))
        }
        "AnimatedVisibility" => {
            for (key, exit, pos) in [("enter", false, 2), ("exit", true, 3)] {
                let Some(e) = find_arg(args, key, Some(pos)) else { continue };
                let mut unknown = Vec::new();
                collect_unknown_visibility(e, exit, &mut unknown);
                if !unknown.is_empty() {
                    return Some(format!(
                        "`AnimatedVisibility` {key} transition `{}` has no declarative \
                         equivalent and is skipped. Use fade, scale, slide, expand and shrink \
                         transitions.",
                        unknown.join("`, `")
                    ));
                }
            }
            None
        }
        "AnimatedContent" => {
            let Some(Expr::Lambda(l)) = find_arg(args, "transitionSpec", None) else {
                return None;
            };
            let Some((enter, exit)) = split_together_with(&l.body) else {
                return Some(
                    "`AnimatedContent` transitionSpec is not `enter togetherWith exit`; branches \
                     switch without a transition."
                        .to_string(),
                );
            };
            if is_keep_until_finished(&exit) {
                return Some(
                    "`AnimatedContent` exit `ExitTransition.KeepUntilTransitionsFinished` has no \
                     declarative equivalent; the outgoing branch is removed at once."
                        .to_string(),
                );
            }
            for (side, e, is_exit) in [("enter", &enter, false), ("exit", &exit, true)] {
                let mut unknown = Vec::new();
                collect_unknown_visibility(e, is_exit, &mut unknown);
                if !unknown.is_empty() {
                    return Some(format!(
                        "`AnimatedContent` {side} transition `{}` has no declarative equivalent \
                         and is skipped. Use fade, scale, slide, expand and shrink transitions.",
                        unknown.join("`, `")
                    ));
                }
            }
            None
        }
        "slideInVertically"
        | "slideOutVertically"
        | "slideInHorizontally"
        | "slideOutHorizontally" => {
            let key = match name {
                "slideInVertically" => "initialOffsetY",
                "slideOutVertically" => "targetOffsetY",
                "slideInHorizontally" => "initialOffsetX",
                _ => "targetOffsetX",
            };
            let l = slide_lambda(args, trailing, key)?;
            let (param, body) = lambda_result(l);
            let falls_back = body.map_or(true, |e| offset_falls_back(e, &|x| is_ident(x, param)));
            falls_back.then(|| slide_fallback_message(name))
        }
        "slideIn" | "slideOut" => {
            let key = if name == "slideIn" { "initialOffset" } else { "targetOffset" };
            let l = slide_lambda(args, trailing, key)?;
            let Some((param, x, y)) = int_offset_parts(l) else {
                return Some(format!(
                    "`{name}` offset isn't `IntOffset(x, y)`; the transition is skipped. Return \
                     `IntOffset(x, y)` with constants or multiples of the size's width / height."
                ));
            };
            (offset_falls_back(x, &|e| is_size_member(e, param, "width"))
                || offset_falls_back(y, &|e| is_size_member(e, param, "height")))
            .then(|| slide_fallback_message(name))
        }
        "Crossfade" => {
            let spec = find_arg(args, "animationSpec", None)?;
            if motion_of_spec(spec, &ctx).is_some() || !matches!(spec, Expr::Call { .. }) {
                return None;
            }
            Some(format!(
                "`Crossfade` animationSpec `{}` has no declarative equivalent; branches fade in \
                 and out with the platform default spring. Use `spring(...)`, `tween(...)` or `snap()`.",
                callee_name(spec).unwrap_or("?")
            ))
        }
        _ => None,
    }
}

fn slide_fallback_message(name: &str) -> String {
    format!(
        "`{name}` offset isn't a constant or a constant multiple of the content size; it slides \
         by 24 px. Use a constant (`{{ 40 }}`) or a fraction of the size (`{{ it / 2 }}`)."
    )
}

/// `enter togetherWith exit` from an `AnimatedContent` `transitionSpec` body: its last
/// expression, looking through `using SizeTransform(...)` and taking the first branch of an
/// `if` / `when` that picks a spec per direction.
pub fn split_together_with(stmts: &[Stmt]) -> Option<(Expr, Expr)> {
    fn from_expr(e: &Expr) -> Option<(Expr, Expr)> {
        match e {
            Expr::Call { callee, args, .. } => match callee.as_ref() {
                Expr::Member { target, name, .. } if name == "togetherWith" => {
                    Some((target.as_ref().clone(), args.first()?.value.clone()))
                }
                Expr::Member { target, name, .. } if name == "using" => from_expr(target),
                _ => None,
            },
            Expr::IfExpr { then_branch, .. } => split_together_with(then_branch),
            Expr::WhenExpr { branches, .. } => {
                branches.iter().find_map(|b| split_together_with(&b.body))
            }
            _ => None,
        }
    }
    match stmts.last()? {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => from_expr(e),
        Stmt::If { then_branch, .. } => split_together_with(then_branch),
        Stmt::When { branches, .. } => branches.iter().find_map(|b| split_together_with(&b.body)),
        _ => None,
    }
}

/// `ExitTransition.KeepUntilTransitionsFinished` (or the bare name).
fn is_keep_until_finished(e: &Expr) -> bool {
    match e {
        Expr::Member { name, .. } | Expr::Ident(name, _) => name == "KeepUntilTransitionsFinished",
        _ => false,
    }
}

fn collect_unknown_visibility(e: &Expr, exit: bool, out: &mut Vec<String>) {
    if let Expr::Binary { op: BinOp::Add, left, right, .. } = e {
        collect_unknown_visibility(left, exit, out);
        collect_unknown_visibility(right, exit, out);
        return;
    }
    let Some(name) = callee_name(e) else { return };
    let known = if exit {
        matches!(
            name,
            "fadeOut"
                | "scaleOut"
                | "slideOut"
                | "slideOutVertically"
                | "slideOutHorizontally"
                | "shrinkVertically"
                | "shrinkHorizontally"
                | "shrinkOut"
        )
    } else {
        matches!(
            name,
            "fadeIn"
                | "scaleIn"
                | "slideIn"
                | "slideInVertically"
                | "slideInHorizontally"
                | "expandVertically"
                | "expandHorizontally"
                | "expandIn"
        )
    };
    if !known {
        out.push(name.to_string());
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compile_compose_str, transpile_compose_str_to_tsx, ComposeCompileOptions,
        ComposeDiagnosticSink,
    };
    use layout_rust_proto::{AnimatedPropertyType as P, SpringPreset, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp

@Composable
fun MotionScreen() {
  var on by remember { mutableStateOf(false) }
  val fade by animateFloatAsState(
    targetValue = if (on) 1f else 0.4f,
    animationSpec = tween(durationMillis = 300, easing = LinearOutSlowInEasing),
  )
  val grow by animateFloatAsState(
    targetValue = if (on) 1.2f else 1f,
    animationSpec = spring(dampingRatio = Spring.DampingRatioMediumBouncy, stiffness = Spring.StiffnessLow),
  )
  Column {
    Box(modifier = Modifier.alpha(fade).scale(grow)) { Text("Card") }
    Box(modifier = Modifier.animateContentSize()) { Text("Grows") }
    AnimatedVisibility(
      visible = on,
      enter = fadeIn(animationSpec = tween(200)) + slideInVertically { 40 },
      exit = fadeOut(),
    ) {
      Text("Shown")
    }
    Button(onClick = { on = !on }) { Text("Toggle") }
  }
}
"#;

    #[test]
    fn animation_specs_lower_to_transitions() {
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(SRC, Path::new("MotionScreen.kt"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(
            tsx.contains(
                "transition: 'opacity 300ms cubic-bezier(0, 0, 0.2, 1), transform spring(200, 0.5)'"
            ),
            "{tsx}"
        );
        assert!(tsx.contains("transition: 'width spring, height spring'"), "{tsx}");
        assert!(tsx.contains("enterFrom={{ opacity: 0, transform: 'translateY(40px)' }}"), "{tsx}");
        assert!(tsx.contains("exitTo={{ opacity: 0 }}"), "{tsx}");
        assert!(
            tsx.contains(
                "transition: 'opacity 200ms cubic-bezier(0.4, 0, 0.2, 1), transform spring'"
            ),
            "{tsx}"
        );

        let bytes = compile_compose_str(SRC, Path::new("MotionScreen.kt"), &opts, &mut sink)
            .expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        let card = screen.root().children().get(0).expect("card");
        let tracks: Vec<_> = card.animation().tracks().iter().collect();
        assert_eq!(tracks[0].property(), P::AnimatedPropertyOpacity);
        assert_eq!(tracks[0].duration_ms(), 300);
        assert_eq!(tracks[1].property(), P::AnimatedPropertyTranslationX);
        assert_eq!(tracks[1].spring().stiffness(), 200.0);
        assert_eq!(tracks[1].spring().damping_ratio(), 0.5);
        let shown = screen.root().children().get(2).expect("visibility box");
        assert!(shown.animation().animate_on_mount() && shown.animation().animate_on_unmount());
        assert_eq!(shown.animation().spring().preset(), SpringPreset::PlatformDefault);
        assert!(sink.diagnostics().iter().all(|d| d.code != "AE2002"), "{:?}", sink.diagnostics());
    }

    #[test]
    fn specs_without_a_declarative_equivalent_are_warnings() {
        let src = r#"
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha

@Composable
fun MotionScreen() {
  var on by remember { mutableStateOf(false) }
  val fade by animateFloatAsState(
    targetValue = if (on) 1f else 0f,
    animationSpec = keyframes { durationMillis = 300 },
  )
  Column {
    Box(modifier = Modifier.alpha(fade)) { Text("Card") }
    AnimatedVisibility(visible = on, enter = slideIn { IntOffset(it.width + 8, 0) }) { Text("Shown") }
    AnimatedVisibility(visible = on, enter = slideInVertically { it + 8 }) { Text("Plus") }
    AnimatedVisibility(visible = on, enter = slideInHorizontally { size -> size.div(2) }) { Text("Div") }
  }
}
"#;
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let _ = transpile_compose_str_to_tsx(src, Path::new("MotionScreen.kt"), &opts, &mut sink);
        let warnings: Vec<_> = sink
            .diagnostics()
            .iter()
            .filter(|d| d.code == "AE2002")
            .map(|d| d.message.clone())
            .collect();
        assert!(warnings.iter().any(|m| m.contains("keyframes")), "{warnings:?}");
        assert!(warnings.iter().any(|m| m.contains("`slideIn` offset")), "{warnings:?}");
        assert!(warnings.iter().any(|m| m.contains("`slideInVertically` offset")), "{warnings:?}");
        // `size.div(2)` is a fraction of the size: it lowers, so it isn't flagged.
        assert!(!warnings.iter().any(|m| m.contains("slideInHorizontally")), "{warnings:?}");
    }

    #[test]
    fn slide_in_int_offsets_lower_per_axis() {
        let src = r#"
import androidx.compose.ui.unit.IntOffset

@Composable
fun Sheet() {
  var on by remember { mutableStateOf(false) }
  val gap = 12
  Column {
    AnimatedVisibility(visible = on, enter = slideIn { IntOffset(-it.width / 2, 40) }, exit = slideOut { size -> IntOffset(0, size.height) }) {
      Text("Diagonal")
    }
    AnimatedVisibility(visible = on, enter = slideInVertically { gap }) { Text("Named") }
    AnimatedVisibility(visible = on, enter = slideIn { IntOffset(0, 0) }) { Text("Still") }
    Button(onClick = { on = !on }) { Text("Toggle") }
  }
}
"#;
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(src, Path::new("Sheet.kt"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(
            tsx.contains("enterFrom={{ transform: 'translateX(-50%) translateY(40px)' }}"),
            "{tsx}"
        );
        assert!(tsx.contains("exitTo={{ transform: 'translateY(100%)' }}"), "{tsx}");
        assert!(sink.diagnostics().iter().all(|d| d.code != "AE2002"), "{:?}", sink.diagnostics());
    }

    #[test]
    fn content_size_slides_lower_to_percentages() {
        let src = r#"
@Composable
fun Sheet() {
  var on by remember { mutableStateOf(false) }
  Column {
    AnimatedVisibility(visible = on, enter = slideInVertically { it }, exit = slideOutVertically()) {
      Text("Full")
    }
    AnimatedVisibility(visible = on, enter = slideInHorizontally { fullWidth -> -fullWidth / 4 }) {
      Text("Quarter")
    }
    AnimatedVisibility(visible = on, enter = slideInVertically { (it * 0.75f).toInt() }) {
      Text("Rounded")
    }
    Button(onClick = { on = !on }) { Text("Toggle") }
  }
}
"#;
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(src, Path::new("Sheet.kt"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("enterFrom={{ transform: 'translateY(100%)' }}"), "{tsx}");
        // Compose's default slide is half the size toward the start.
        assert!(tsx.contains("exitTo={{ transform: 'translateY(-50%)' }}"), "{tsx}");
        assert!(tsx.contains("enterFrom={{ transform: 'translateX(-25%)' }}"), "{tsx}");
        assert!(tsx.contains("enterFrom={{ transform: 'translateY(75%)' }}"), "{tsx}");
        let bytes =
            compile_compose_str(src, Path::new("Sheet.kt"), &opts, &mut sink).expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        let full = screen.root().children().get(0).expect("full");
        let ty = full.animation().tracks().get(0).expect("translate y");
        assert_eq!(ty.property(), P::AnimatedPropertyTranslationY);
        assert!(ty.enter_from_fraction() && ty.exit_to_fraction());
        assert_eq!((ty.enter_from(), ty.exit_to()), (1.0, -0.5));
    }
}
