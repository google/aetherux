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

//! Gesture physics (STATE_SEMANTICS.md §31) authored in SwiftUI:
//!
//! - `MagnifyGesture` / `MagnificationGesture` `.onChanged { value in scale = ... }`: the state
//!   assigned from the magnification is the pinch scale key; `min(max(..., lo), hi)` around it
//!   gives the limits.
//! - `RotateGesture` / `RotationGesture` `.onChanged { value in angle = ... }`: the state
//!   assigned from the rotation is the rotation key (degrees).
//! - The Aether view modifiers `.dragBounds(minX:maxX:minY:maxY:behavior:)`,
//!   `.snapPoints(x:y:indexKey:)` and `.releaseSpring(_:)`.
//!
//! Everything lowers to the TSX attributes the JSX backend reads, so every dialect reaches the
//! same `GestureConfig`.

use crate::ast::{AssignOp, CallArg, ClosureExpr, ClosureParam, Expr, Stmt};
use crate::expr::const_fold::eval_const_float_with_ctx;
use crate::expr::ExprLowerContext;
use crate::lower::modifiers::LoweredModifier;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

fn num(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

fn reads(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Ident(n, _) => n == name,
        Expr::ClosureShorthand(0, _) => name == "$0",
        Expr::Member { target, .. } => reads(target, name),
        Expr::Binary { left, right, .. } => reads(left, name) || reads(right, name),
        Expr::Unary { expr, .. } => reads(expr, name),
        Expr::Call { callee, args, .. } => {
            reads(callee, name) || args.iter().any(|a| reads(&a.value, name))
        }
        _ => false,
    }
}

/// `(lo, hi)` of `min(max(x, lo), hi)` / `max(min(x, hi), lo)` around `e`.
fn clamp_limits(e: &Expr, ctx: &ExprLowerContext) -> (Option<f64>, Option<f64>) {
    let Expr::Call { callee, args, .. } = e else { return (None, None) };
    let Expr::Ident(f, _) = callee.as_ref() else { return (None, None) };
    if args.len() != 2 || !matches!(f.as_str(), "min" | "max") {
        return (None, None);
    }
    let (inner, bound) = match (
        eval_const_float_with_ctx(&args[0].value, ctx),
        eval_const_float_with_ctx(&args[1].value, ctx),
    ) {
        (None, Some(b)) => (&args[0].value, b),
        (Some(b), None) => (&args[1].value, b),
        _ => return (None, None),
    };
    let (lo, hi) = clamp_limits(inner, ctx);
    if f == "min" {
        (lo, Some(bound))
    } else {
        (Some(bound), hi)
    }
}

fn first_param(tc: &ClosureExpr) -> String {
    match tc.params.first() {
        Some(ClosureParam::Single { name, .. }) => name.clone(),
        _ => "$0".to_string(),
    }
}

/// The state a gesture closure assigns from its value, with any clamp around it.
fn assigned_from_value(
    tc: &ClosureExpr,
    ctx: &ExprLowerContext,
) -> Option<(String, Option<f64>, Option<f64>)> {
    let p = first_param(tc);
    tc.body.iter().find_map(|s| match s {
        Stmt::Assign { target: Expr::Ident(state, _), op: AssignOp::Assign, value, .. }
            if reads(value, &p) =>
        {
            let (lo, hi) = clamp_limits(value, ctx);
            Some((state.clone(), lo, hi))
        }
        _ => None,
    })
}

/// The `onChanged` of a magnify / rotate gesture, as `onPinch` / `onRotate` (+ scale limits).
/// Returns whether the gesture was one of them.
pub fn lower_pinch_rotate(
    gesture: &str,
    step: &str,
    tc: &ClosureExpr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    attrs: &mut Vec<(String, String)>,
) -> bool {
    let pinch = matches!(gesture, "MagnifyGesture" | "MagnificationGesture");
    let rotate = matches!(gesture, "RotateGesture" | "RotationGesture");
    if !pinch && !rotate {
        return false;
    }
    if step == "onEnded" {
        // Once when the fingers lift (§31.4): `onPinchEnd` / `onRotateEnd`, with the gesture value
        // read as the end event (`value.magnification` → `$event.scale`, ...). Bookkeeping such as
        // `lastScale = scale` is harmless there: the key starts each gesture from its value anyway.
        let p = first_param(tc);
        let mut g_ctx = ctx.clone();
        for (member, event) in [
            ("magnification", "e.scale"),
            ("rotation.degrees", "e.rotation"),
            ("rotation.radians", "(e.rotation * Math.PI / 180)"),
            ("startLocation.x", "e.focalX"),
            ("startLocation.y", "e.focalY"),
        ] {
            g_ctx.aliases.insert(format!("{p}.{member}"), event.to_string());
        }
        let stmts = crate::lower::actions::lower_action_stmt_block_with_mode(
            &tc.body, &g_ctx, hooks, false,
        );
        if !stmts.is_empty() {
            let attr = if pinch { "onPinchEnd" } else { "onRotateEnd" };
            attrs.push((attr.to_string(), format!("{{(e: any) => {{ {}; }}}}", stmts.join("; "))));
        }
        return true;
    }
    if step != "onChanged" {
        return true;
    }
    let Some((state, lo, hi)) = assigned_from_value(tc, ctx) else { return true };
    let setter = hooks.setter_for(&state);
    if pinch {
        attrs.push(("onPinch".to_string(), format!("{{(s: number) => {setter}(s)}}")));
        if let Some(lo) = lo {
            attrs.push(("minScale".to_string(), format!("{{{}}}", num(lo))));
        }
        if let Some(hi) = hi {
            attrs.push(("maxScale".to_string(), format!("{{{}}}", num(hi))));
        }
    } else {
        attrs.push(("onRotate".to_string(), format!("{{(deg: number) => {setter}(deg)}}")));
        if let Some(lo) = lo {
            attrs.push(("minRotation".to_string(), format!("{{{}}}", num(lo))));
        }
        if let Some(hi) = hi {
            attrs.push(("maxRotation".to_string(), format!("{{{}}}", num(hi))));
        }
    }
    true
}

fn array_numbers(e: &Expr, ctx: &ExprLowerContext) -> Option<Vec<f64>> {
    match ctx.resolve_expr(e) {
        Expr::ArrayLit(items, _) => {
            items.iter().map(|i| eval_const_float_with_ctx(i, ctx)).collect()
        }
        _ => None,
    }
}

/// `.dragBounds(...)`, `.snapPoints(...)`, `.releaseSpring(...)`. Returns whether `name` was one
/// of them.
pub fn lower_physics_modifier(
    name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    out: &mut LoweredModifier,
) -> bool {
    match name {
        "dragBounds" => {
            let mut parts = Vec::new();
            for key in ["minX", "maxX", "minY", "maxY"] {
                if let Some(v) =
                    find_arg(args, key, None).and_then(|e| eval_const_float_with_ctx(e, ctx))
                {
                    parts.push(format!("{key}: {}", num(v)));
                }
            }
            if let Some(Expr::LeadingDot { name, .. }) = find_arg(args, "behavior", None) {
                let b = match name.as_str() {
                    "clamp" => "clamp",
                    "rubberBand" => "rubberBand",
                    _ => "platform",
                };
                parts.push(format!("behavior: '{b}'"));
            }
            if let Some(c) = find_arg(args, "rubberBandCoefficient", None)
                .and_then(|e| eval_const_float_with_ctx(e, ctx))
            {
                parts.push(format!("rubberBandCoefficient: {}", num(c)));
            }
            out.attrs.push(("dragBounds".to_string(), format!("{{{{ {} }}}}", parts.join(", "))));
            true
        }
        "snapPoints" => {
            for (key, attr) in [("x", "snapPointsX"), ("y", "snapPointsY")] {
                if let Some(points) = find_arg(args, key, None).and_then(|e| array_numbers(e, ctx))
                {
                    if !points.is_empty() {
                        let list: Vec<String> = points.into_iter().map(num).collect();
                        out.attrs.push((attr.to_string(), format!("{{[{}]}}", list.join(", "))));
                    }
                }
            }
            if let Some(Expr::StringLit(k, _)) = find_arg(args, "indexKey", None) {
                if !k.is_empty() {
                    out.attrs.push(("snapIndexKey".to_string(), format!("\"{k}\"")));
                }
            }
            true
        }
        // `.transformBounds(minRotation:maxRotation:behavior:)` (§31.4).
        "transformBounds" => {
            for key in ["minRotation", "maxRotation"] {
                if let Some(v) =
                    find_arg(args, key, None).and_then(|e| eval_const_float_with_ctx(e, ctx))
                {
                    out.attrs.push((key.to_string(), format!("{{{}}}", num(v))));
                }
            }
            if let Some(Expr::LeadingDot { name, .. }) = find_arg(args, "behavior", None) {
                let b = match name.as_str() {
                    "clamp" => "clamp",
                    "rubberBand" => "rubberBand",
                    _ => "platform",
                };
                out.attrs.push(("transformBehavior".to_string(), format!("\"{b}\"")));
            }
            true
        }
        "releaseSpring" => {
            if let Some(m) = find_arg(args, "", Some(0))
                .and_then(|e| crate::lower::motion::motion_of_animation(e, ctx))
                .filter(|m| m.is_spring)
            {
                out.attrs.push(("releaseSpring".to_string(), format!("\"{}\"", m.timing)));
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::{compile_swift_str, transpile_swift_str_to_tsx};
    use layout_rust_proto::{BoundsBehavior, SpringPreset, UINodeView, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import SwiftUI

struct Photo: View {
    @State private var scale: Double = 1
    @State private var angle: Double = 0
    @State private var offsetX: Double = 0
    @State private var page: Int = 0

    var body: some View {
        Text("Page \(page)")
            .scaleEffect(scale)
            .offset(x: offsetX)
            .gesture(
                MagnifyGesture()
                    .onChanged { value in
                        scale = min(max(value.magnification, 0.5), 4)
                    }
            )
            .simultaneousGesture(
                RotateGesture()
                    .onChanged { value in
                        angle = value.rotation.degrees
                    }
            )
            .simultaneousGesture(
                DragGesture()
                    .onChanged { value in
                        offsetX = value.translation.width
                    }
            )
            .dragBounds(minX: -600, maxX: 0, behavior: .rubberBand)
            .snapPoints(x: [0, -300, -600], indexKey: "page")
            .releaseSpring(.snappy)
    }
}
"#;

    fn find(n: UINodeView<'_>) -> Option<UINodeView<'_>> {
        if n.has_gesture() && !n.gesture().scale_key().is_empty() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }

    #[test]
    fn magnify_rotate_and_physics_modifiers_lower_to_gesture_config() {
        let opts = crate::SwiftCompileOptions::default();
        let mut sink = crate::SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(SRC, Path::new("Photo.swift"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("onPinch"), "{tsx}");
        let pb =
            compile_swift_str(SRC, Path::new("Photo.swift"), &opts, &mut sink).expect("compiles");
        let screen = UIScreen::parse(&pb).expect("parses");
        let node = find(screen.root()).expect("a node with gestures");
        let g = node.gesture();
        assert_eq!(g.scale_key(), "scale");
        assert_eq!(g.rotation_key(), "angle");
        assert_eq!(g.drag_x_key(), "offsetX");
        assert_eq!((g.min_scale(), g.max_scale()), (0.5, 4.0));
        assert_eq!(g.bounds().behavior(), BoundsBehavior::RubberBand);
        assert_eq!(g.snap_points_x().len(), 3);
        assert_eq!(g.snap_index_key(), "page");
        assert_eq!(g.release_spring().preset(), SpringPreset::Snappy);
    }
}
