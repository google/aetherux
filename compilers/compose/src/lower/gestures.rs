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

//! Gesture physics (STATE_SEMANTICS.md §31) authored in Compose:
//!
//! - `detectTransformGestures { _, pan, zoom, rotation -> ... }` and
//!   `Modifier.transformable(rememberTransformableState { zoom, pan, rotation -> ... })`: the
//!   state a body multiplies by the zoom is the pinch scale key (with `coerceIn(lo, hi)` as its
//!   limits), the state it adds the rotation to is the rotation key, and the states it adds
//!   `pan.x` / `pan.y` to are the drag keys.
//! - The Aether modifiers `Modifier.dragBounds(...)`, `Modifier.snapPoints(...)` and
//!   `Modifier.releaseSpring(spring(...))`.
//!
//! Everything lowers to the TSX attributes the JSX backend reads (`onPinch`, `onRotate`,
//! `onDrag`, `minScale`, `maxScale`, `dragBounds`, `snapPointsX` / `snapPointsY`,
//! `snapIndexKey`, `releaseSpring`), so every dialect reaches the same `GestureConfig`.

use crate::ast::{AssignOp, CallArg, Expr, LambdaExpr, LambdaParam, Stmt};
use crate::expr::const_fold::eval_const_float_with_ctx;
use crate::expr::ExprLowerContext;
use crate::lower::modifiers::LoweredModifier;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

fn num(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

fn param_name(p: Option<&LambdaParam>) -> Option<&str> {
    match p {
        Some(LambdaParam::Single(n)) if n != "_" => Some(n.as_str()),
        _ => None,
    }
}

/// Whether `e` reads the identifier `name` (or a member of it, `name.x`).
fn reads(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Ident(n, _) => n == name,
        Expr::Member { target, .. } => reads(target, name),
        Expr::Binary { left, right, .. } => reads(left, name) || reads(right, name),
        Expr::Unary { expr, .. } | Expr::TypeCast { expr, .. } => reads(expr, name),
        Expr::Call { callee, args, .. } => {
            reads(callee, name) || args.iter().any(|a| reads(&a.value, name))
        }
        _ => false,
    }
}

/// `lo` / `hi` of a `.coerceIn(lo, hi)` (or `coerceAtLeast` / `coerceAtMost`) wrapped around
/// `e`.
fn coerce_limits(e: &Expr, ctx: &ExprLowerContext) -> (Option<f64>, Option<f64>) {
    if let Expr::Call { callee, args, .. } = e {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            let arg = |i: usize| args.get(i).and_then(|a| eval_const_float_with_ctx(&a.value, ctx));
            let (lo, hi) = match name.as_str() {
                "coerceIn" => (arg(0), arg(1)),
                "coerceAtLeast" => (arg(0), None),
                "coerceAtMost" => (None, arg(0)),
                _ => return (None, None),
            };
            let (ilo, ihi) = coerce_limits(target, ctx);
            return (lo.or(ilo), hi.or(ihi));
        }
    }
    (None, None)
}

/// The state a transform body writes from the gesture's zoom / rotation / pan.
#[derive(Default, Debug, PartialEq)]
pub struct TransformTargets {
    pub scale: Option<String>,
    pub min_scale: Option<f64>,
    pub max_scale: Option<f64>,
    pub rotation: Option<String>,
    pub min_rotation: Option<f64>,
    pub max_rotation: Option<f64>,
    pub pan_x: Option<String>,
    pub pan_y: Option<String>,
}

/// Reads a transform lambda's body. `zoom`, `pan`, `rotation` name its parameters.
pub fn transform_targets(
    body: &[Stmt],
    zoom: Option<&str>,
    pan: Option<&str>,
    rotation: Option<&str>,
    ctx: &ExprLowerContext,
) -> TransformTargets {
    let mut out = TransformTargets::default();
    for stmt in body {
        let Stmt::Assign { target: Expr::Ident(state, _), op, value, .. } = stmt else {
            continue;
        };
        let state = state.clone();
        if let Some(z) = zoom.filter(|z| reads(value, z)) {
            let _ = z;
            // `scale *= zoom`, `scale = scale * zoom`, `scale = (scale * zoom).coerceIn(a, b)`.
            if matches!(op, AssignOp::MulAssign | AssignOp::Assign) {
                let (lo, hi) = coerce_limits(value, ctx);
                out.scale = Some(state);
                out.min_scale = lo;
                out.max_scale = hi;
            }
            continue;
        }
        if let Some(r) = rotation.filter(|r| reads(value, r)) {
            let _ = r;
            if matches!(op, AssignOp::AddAssign | AssignOp::Assign) {
                let (lo, hi) = coerce_limits(value, ctx);
                out.rotation = Some(state);
                out.min_rotation = lo;
                out.max_rotation = hi;
            }
            continue;
        }
        if let Some(p) = pan {
            let axis = |e: &Expr, a: &str| -> bool {
                fn has(e: &Expr, p: &str, a: &str) -> bool {
                    match e {
                        Expr::Member { target, name, .. } => {
                            (name == a && matches!(target.as_ref(), Expr::Ident(n, _) if n == p))
                                || has(target, p, a)
                        }
                        Expr::Binary { left, right, .. } => has(left, p, a) || has(right, p, a),
                        Expr::Call { callee, args, .. } => {
                            has(callee, p, a) || args.iter().any(|x| has(&x.value, p, a))
                        }
                        _ => false,
                    }
                }
                has(e, p, a)
            };
            if matches!(op, AssignOp::AddAssign | AssignOp::Assign) {
                if axis(value, "x") {
                    out.pan_x = Some(state);
                } else if axis(value, "y") {
                    out.pan_y = Some(state);
                }
            }
        }
    }
    out
}

/// Pushes the TSX attributes of `t` onto `out`.
pub fn push_transform_attrs(
    t: &TransformTargets,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) {
    if let Some(s) = &t.scale {
        let setter = hooks.setter_for(s);
        out.attrs.push(("onPinch".to_string(), format!("{{(s: number) => {setter}(s)}}")));
        if let Some(lo) = t.min_scale {
            out.attrs.push(("minScale".to_string(), format!("{{{}}}", num(lo))));
        }
        if let Some(hi) = t.max_scale {
            out.attrs.push(("maxScale".to_string(), format!("{{{}}}", num(hi))));
        }
    }
    if let Some(r) = &t.rotation {
        let setter = hooks.setter_for(r);
        out.attrs.push(("onRotate".to_string(), format!("{{(deg: number) => {setter}(deg)}}")));
        if let Some(lo) = t.min_rotation {
            out.attrs.push(("minRotation".to_string(), format!("{{{}}}", num(lo))));
        }
        if let Some(hi) = t.max_rotation {
            out.attrs.push(("maxRotation".to_string(), format!("{{{}}}", num(hi))));
        }
    }
    match (&t.pan_x, &t.pan_y) {
        (Some(x), Some(y)) => {
            let (sx, sy) = (hooks.setter_for(x), hooks.setter_for(y));
            out.attrs.push((
                "onDrag".to_string(),
                format!("{{(dx: number, dy: number) => {{ {sx}(dx); {sy}(dy); }}}}"),
            ));
        }
        (Some(x), None) => {
            let sx = hooks.setter_for(x);
            out.attrs.push(("onDrag".to_string(), format!("{{(dx: number) => {sx}(dx)}}")));
        }
        (None, Some(y)) => {
            let sy = hooks.setter_for(y);
            out.attrs
                .push(("onDrag".to_string(), format!("{{(_dx: number, dy: number) => {sy}(dy)}}")));
        }
        (None, None) => {}
    }
}

/// `detectTransformGestures { centroid, pan, zoom, rotation -> ... }`.
pub fn lower_detect_transform(
    lam: &LambdaExpr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) {
    let t = transform_targets(
        &lam.body,
        param_name(lam.params.get(2)),
        param_name(lam.params.get(1)),
        param_name(lam.params.get(3)),
        ctx,
    );
    push_transform_attrs(&t, hooks, out);
}

/// `Modifier.transformable(state = rememberTransformableState { zoom, pan, rotation -> ... })`.
pub fn lower_transformable(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) -> bool {
    let Some(state) = find_arg(args, "state", Some(0)) else { return false };
    let state = ctx.resolve_expr(state);
    let lam = match state {
        Expr::Call { callee, trailing_lambda: Some(l), .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "rememberTransformableState") => {
            l.as_ref()
        }
        Expr::Call { callee, args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "rememberTransformableState") => {
            match find_arg(args, "onTransformation", Some(0)) {
                Some(Expr::Lambda(l)) => l,
                _ => return false,
            }
        }
        _ => return false,
    };
    let t = transform_targets(
        &lam.body,
        param_name(lam.params.first()),
        param_name(lam.params.get(1)),
        param_name(lam.params.get(2)),
        ctx,
    );
    push_transform_attrs(&t, hooks, out);
    true
}

fn list_numbers(e: &Expr, ctx: &ExprLowerContext) -> Option<Vec<f64>> {
    match ctx.resolve_expr(e) {
        Expr::Call { callee, args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if matches!(n.as_str(), "listOf" | "floatArrayOf" | "arrayOf")) => {
            args.iter().map(|a| eval_const_float_with_ctx(&a.value, ctx)).collect()
        }
        _ => None,
    }
}

/// `Modifier.dragBounds(...)`, `Modifier.snapPoints(...)`, `Modifier.releaseSpring(...)`.
/// Returns whether `name` was one of them. Values that are not compile-time constants are
/// dropped (the validator reports them).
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
            if let Some(Expr::Member { name, .. } | Expr::Ident(name, _)) =
                find_arg(args, "behavior", None)
            {
                let b = match name.as_str() {
                    "Clamp" => "clamp",
                    "RubberBand" => "rubberBand",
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
                if let Some(points) = find_arg(args, key, None).and_then(|e| list_numbers(e, ctx)) {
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
        // `Modifier.transformBounds(minRotation, maxRotation, behavior)`: rotation limits and what
        // a pinch or rotation past its limits does (§31.4).
        "transformBounds" => {
            for key in ["minRotation", "maxRotation"] {
                if let Some(v) =
                    find_arg(args, key, None).and_then(|e| eval_const_float_with_ctx(e, ctx))
                {
                    out.attrs.push((key.to_string(), format!("{{{}}}", num(v))));
                }
            }
            if let Some(Expr::Member { name, .. } | Expr::Ident(name, _)) =
                find_arg(args, "behavior", None)
            {
                let b = match name.as_str() {
                    "Clamp" => "clamp",
                    "RubberBand" => "rubberBand",
                    _ => "platform",
                };
                out.attrs.push(("transformBehavior".to_string(), format!("\"{b}\"")));
            }
            true
        }
        "releaseSpring" => {
            if let Some(spec) = find_arg(args, "spec", Some(0))
                .and_then(|e| crate::lower::motion::motion_of_spec(e, ctx))
                .filter(|s| s.is_spring)
            {
                out.attrs.push(("releaseSpring".to_string(), format!("\"{}\"", spec.timing)));
            }
            true
        }
        _ => false,
    }
}

/// An `AnchoredDraggableState(initialValue, anchors = DraggableAnchors { K at v; ... },
/// animationSpec)` declared with `remember { ... }` (§31.3): its anchors become snap points, its
/// offset a drag key (`<state>Offset`), its `currentValue` / `targetValue` / `settledValue` the
/// snap index (`<state>Index`), and a spring `animationSpec` the release spring.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnchoredSpec {
    /// The anchor keys as written (`Page.First`, `"open"`), in declaration order.
    pub keys: Vec<String>,
    /// Their offsets, dp.
    pub values: Vec<f64>,
    /// The index of `initialValue` (0 when it names no anchor).
    pub initial: usize,
    /// The `releaseSpring` timing of a spring `animationSpec`.
    pub spring: Option<String>,
}

/// The source text of a name path (`Page.First`) or literal anchor key.
fn path_text(e: &Expr) -> Option<String> {
    match e {
        Expr::Ident(n, _) => Some(n.clone()),
        Expr::Member { target, name, .. } => Some(format!("{}.{name}", path_text(target)?)),
        Expr::StringLit(s, _) => Some(format!("\"{s}\"")),
        Expr::IntLit(v, _) => Some(v.to_string()),
        _ => None,
    }
}

/// The [`AnchoredSpec`] of a `remember { AnchoredDraggableState(...) }` body, else `None`.
pub fn anchored_state(body: &[Stmt], ctx: &ExprLowerContext) -> Option<AnchoredSpec> {
    let [Stmt::Expr(Expr::Call { callee, args, .. })] = body else { return None };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "AnchoredDraggableState") {
        return None;
    }
    let anchors = ctx.resolve_expr(find_arg(args, "anchors", None)?);
    let Expr::Call { callee, trailing_lambda: Some(lam), .. } = anchors else { return None };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "DraggableAnchors") {
        return None;
    }
    let mut spec = AnchoredSpec::default();
    for stmt in &lam.body {
        let Stmt::Expr(Expr::Call { callee, args, .. }) = stmt else { continue };
        let Expr::Member { target, name, .. } = callee.as_ref() else { continue };
        if name != "at" {
            continue;
        }
        let (Some(key), Some(v)) = (
            path_text(target),
            args.first().and_then(|a| eval_const_float_with_ctx(&a.value, ctx)),
        ) else {
            continue;
        };
        spec.keys.push(key);
        spec.values.push(v);
    }
    if spec.keys.is_empty() {
        return None;
    }
    if let Some(initial) = find_arg(args, "initialValue", Some(0)).and_then(path_text) {
        spec.initial = spec.keys.iter().position(|k| *k == initial).unwrap_or(0);
    }
    spec.spring = find_arg(args, "animationSpec", None)
        .or_else(|| find_arg(args, "snapAnimationSpec", None))
        .and_then(|e| crate::lower::motion::motion_of_spec(e, ctx))
        .filter(|s| s.is_spring)
        .map(|s| s.timing);
    Some(spec)
}

/// The state keys an anchored-draggable state `name` lowers to: `(offset, index)`.
pub fn anchored_keys(name: &str) -> (String, String) {
    (format!("{name}Offset"), format!("{name}Index"))
}

/// The hook lines and aliases of an anchored-draggable state `name` (see [`AnchoredSpec`]).
pub fn declare_anchored_state(
    name: &str,
    spec: &AnchoredSpec,
    ctx: &mut ExprLowerContext,
    hooks: &mut ExtractedHooks,
) {
    let (offset, index) = anchored_keys(name);
    let start = spec.values.get(spec.initial).copied().unwrap_or(0.0);
    for (key, init) in [(&offset, num(start)), (&index, spec.initial.to_string())] {
        let setter = format!("set{}{}", key[..1].to_uppercase(), &key[1..]);
        hooks.hook_lines.push(format!("  const [{key}, {setter}] = useState({init});"));
        hooks.state_keys.insert(key.clone());
    }
    ctx.int_vars.insert(index.clone());
    for member in ["offset", "requireOffset()"] {
        ctx.aliases.insert(format!("{name}.{member}"), offset.clone());
    }
    for member in ["currentValue", "targetValue", "settledValue"] {
        ctx.aliases.insert(format!("{name}.{member}"), index.clone());
    }
    for (i, key) in spec.keys.iter().enumerate() {
        if !key.starts_with('"') {
            ctx.aliases.insert(key.clone(), i.to_string());
        }
    }
    hooks.anchored.insert(name.to_string(), spec.clone());
}

/// `Modifier.anchoredDraggable(state, orientation)` on a state [`declare_anchored_state`] saw:
/// the drag key, the anchors as snap points (and bounds, which `anchoredDraggable` stops at), the
/// snap index key, and the release spring. Returns whether it lowered.
pub fn lower_anchored_draggable(
    args: &[CallArg],
    hooks: &ExtractedHooks,
    out: &mut LoweredModifier,
) -> bool {
    let Some(Expr::Ident(state, _)) = find_arg(args, "state", Some(0)) else { return false };
    let Some(spec) = hooks.anchored.get(state) else { return false };
    let vertical = matches!(
        find_arg(args, "orientation", Some(1)),
        Some(Expr::Member { name, .. }) if name == "Vertical"
    );
    let (offset, index) = anchored_keys(state);
    let setter = format!("set{}{}", offset[..1].to_uppercase(), &offset[1..]);
    let (axis, lo, hi) = if vertical { ("Y", "minY", "maxY") } else { ("X", "minX", "maxX") };
    let handler = if vertical {
        format!("{{(_dx: number, dy: number) => {setter}(dy)}}")
    } else {
        format!("{{(dx: number) => {setter}(dx)}}")
    };
    out.attrs.push(("onDrag".to_string(), handler));
    let points: Vec<String> = spec.values.iter().copied().map(num).collect();
    out.attrs.push((format!("snapPoints{axis}"), format!("{{[{}]}}", points.join(", "))));
    let min = spec.values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = spec.values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    out.attrs.push((
        "dragBounds".to_string(),
        format!("{{{{ {lo}: {}, {hi}: {} }}}}", num(min), num(max)),
    ));
    out.attrs.push(("snapIndexKey".to_string(), format!("\"{index}\"")));
    if let Some(timing) = &spec.spring {
        out.attrs.push(("releaseSpring".to_string(), format!("\"{timing}\"")));
    }
    true
}

/// The `AE2002` warning for a gesture API with no declarative equivalent, else `None`: an
/// `AnchoredDraggableState` without inline `anchors = DraggableAnchors { ... }` (anchors set
/// later with `updateAnchors`, which the compiler cannot follow). The inline form lowers
/// ([`anchored_state`]).
pub fn unsupported_gesture(callee: &str, args: &[CallArg]) -> Option<String> {
    let name = callee.rsplit('.').next().unwrap_or(callee);
    (name == "AnchoredDraggableState" && find_arg(args, "anchors", None).is_none()).then(|| {
        "`AnchoredDraggableState` is lowered only with inline anchors: \
         `AnchoredDraggableState(initialValue = ..., anchors = DraggableAnchors { key at offset; ... })` \
         with constant offsets. Anchors set later with `updateAnchors` are not followed; declare \
         them inline, or bind the drag with `detectDragGestures` and \
         `Modifier.snapPoints(x = listOf(...))`."
            .to_string()
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        compile_compose_str, transpile_compose_str_to_tsx, ComposeCompileOptions,
        ComposeDiagnosticSink,
    };
    use layout_rust_proto::{BoundsBehavior, SpringPreset, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import androidx.compose.animation.core.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import com.google.aetherux.*

@Composable
fun Photo() {
    var scale by remember { mutableFloatStateOf(1f) }
    var angle by remember { mutableFloatStateOf(0f) }
    var offsetX by remember { mutableFloatStateOf(0f) }
    var page by remember { mutableIntStateOf(0) }
    Box(
        modifier = Modifier
            .pointerInput(Unit) {
                detectTransformGestures { _, pan, zoom, rotation ->
                    scale = (scale * zoom).coerceIn(0.5f, 4f)
                    angle += rotation
                    offsetX += pan.x
                }
            }
            .dragBounds(minX = -600f, maxX = 0f, behavior = BoundsBehavior.RubberBand)
            .snapPoints(x = listOf(0f, -300f, -600f), indexKey = "page")
            .releaseSpring(spring(stiffness = Spring.StiffnessMedium))
            .graphicsLayer { scaleX = scale; scaleY = scale; rotationZ = angle; translationX = offsetX }
    ) {
        Text("Page $page")
    }
}
"#;

    #[test]
    fn anchored_draggable_is_a_warning() {
        assert!(super::unsupported_gesture("AnchoredDraggableState", &[]).is_some());
        assert!(super::unsupported_gesture("Modifier.anchoredDraggable", &[]).is_none());
        assert!(super::unsupported_gesture("Modifier.draggable", &[]).is_none());
    }

    #[test]
    fn transform_gestures_and_physics_modifiers_lower_to_gesture_config() {
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(SRC, Path::new("Photo.kt"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("onPinch"), "{tsx}");
        let pb =
            compile_compose_str(SRC, Path::new("Photo.kt"), &opts, &mut sink).expect("compiles");
        let screen = UIScreen::parse(&pb).expect("parses");
        fn find<'a>(
            n: layout_rust_proto::UINodeView<'a>,
        ) -> Option<layout_rust_proto::UINodeView<'a>> {
            if n.has_gesture() && !n.gesture().scale_key().is_empty() {
                return Some(n);
            }
            n.children().iter().find_map(find)
        }
        let node = find(screen.root()).expect("a node with gestures");
        let g = node.gesture();
        assert_eq!(g.scale_key(), "scale");
        assert_eq!(g.rotation_key(), "angle");
        assert_eq!(g.drag_x_key(), "offsetX");
        assert_eq!((g.min_scale(), g.max_scale()), (0.5, 4.0));
        assert_eq!(g.bounds().behavior(), BoundsBehavior::RubberBand);
        assert_eq!(g.snap_points_x().len(), 3);
        assert_eq!(g.snap_index_key(), "page");
        assert!(
            g.release_spring().preset() != SpringPreset::Unspecified
                || g.release_spring().has_stiffness()
        );
    }

    const ANCHORED: &str = r#"
import androidx.compose.animation.core.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import com.google.aetherux.*

@Composable
fun Pager() {
    val pager = remember {
        AnchoredDraggableState(
            initialValue = "middle",
            anchors = DraggableAnchors {
                "start" at 0f
                "middle" at -300f
                "end" at -600f
            },
            animationSpec = spring(stiffness = Spring.StiffnessMedium),
        )
    }
    var lastScale by remember { mutableFloatStateOf(1f) }
    Box(
        modifier = Modifier
            .anchoredDraggable(pager, Orientation.Horizontal)
            .onPinchEnd { e -> lastScale = e.scale }
            .graphicsLayer { translationX = pager.requireOffset() }
    ) {
        Text("Page ${pager.currentValue} at $lastScale")
    }
}
"#;

    #[test]
    fn anchored_draggable_lowers_to_snap_points_and_an_index_key() {
        let opts = ComposeCompileOptions::default();
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(ANCHORED, Path::new("Pager.kt"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("useState(-300)"), "{tsx}");
        assert!(tsx.contains("snapIndexKey=\"pagerIndex\""), "{tsx}");
        let pb = compile_compose_str(ANCHORED, Path::new("Pager.kt"), &opts, &mut sink)
            .unwrap_or_else(|e| panic!("compiles: {e:?} {:?}\n{tsx}", sink.diagnostics()));
        assert!(!sink.diagnostics().iter().any(|d| d.code == "AE2002"), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).expect("parses");
        fn find<'a>(
            n: layout_rust_proto::UINodeView<'a>,
        ) -> Option<layout_rust_proto::UINodeView<'a>> {
            if n.has_gesture() && !n.gesture().drag_x_key().is_empty() {
                return Some(n);
            }
            n.children().iter().find_map(find)
        }
        let node = find(screen.root()).expect("a node with a drag key");
        let g = node.gesture();
        assert_eq!(g.drag_x_key(), "pagerOffset");
        assert_eq!(g.snap_index_key(), "pagerIndex");
        assert_eq!(g.snap_points_x().iter().collect::<Vec<f32>>(), vec![0.0, -300.0, -600.0]);
        assert_eq!((g.bounds().min_x(), g.bounds().max_x()), (-600.0, 0.0));
        assert!(
            g.release_spring().has_stiffness()
                || g.release_spring().preset() != SpringPreset::Unspecified
        );
        assert!(node.actions().iter().any(|a| a.trigger() == "onPinchEnd"));
    }
}
