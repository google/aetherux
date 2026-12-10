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

//! `.scrollTransition { content, phase in ... }` (STATE_SEMANTICS.md §13, scroll transition) as
//! the JSX `scrollTransition` attribute. The closure must return `content` with a chain of
//! `.opacity`, `.scaleEffect`, `.offset(x:y:)` and `.rotationEffect(.degrees(...))`, each value
//! either `phase.isIdentity ? <identity> : v` (v at both edges) or `phase.value * k` / `k *
//! phase.value` (`-k` at the leading edge, `k` at the trailing one). Anything else is `AE1109`.

use crate::ast::{BinOp, ClosureExpr, ClosureParam, Expr, Stmt, UnaryOp};
use crate::lower::modifiers::{LoweredModifier, ModifierStep};
use crate::lower::styles::find_arg;

/// One edge's effect: opacity, scale, offset x, offset y, rotation (degrees).
type Edge = [Option<f64>; 5];

const NAMES: [&str; 5] = ["opacity", "scale", "offsetX", "offsetY", "rotation"];
const IDENTITY: [f64; 5] = [1.0, 1.0, 0.0, 0.0, 0.0];

fn number(e: &Expr) -> Option<f64> {
    match e {
        Expr::IntLit(v, _) => Some(*v as f64),
        Expr::FloatLit(v, _) => Some(*v),
        Expr::Unary { op: UnaryOp::Neg, expr, .. } => number(expr).map(|v| -v),
        Expr::Unary { op: UnaryOp::Pos, expr, .. } => number(expr),
        Expr::Call { callee, args, .. }
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "CGFloat" || n == "Double")
                && args.len() == 1 =>
        {
            number(&args[0].value)
        }
        _ => None,
    }
}

fn is_phase_member(e: &Expr, phase: &str, member: &str) -> bool {
    matches!(e, Expr::Member { target, name, .. }
        if name == member && matches!(target.as_ref(), Expr::Ident(p, _) if p == phase))
}

/// `(leading, trailing)` of one effect value, with `identity` its value at phase 0.
fn edge_values(e: &Expr, phase: &str, identity: f64) -> Result<(f64, f64), String> {
    match e {
        Expr::Ternary { cond, then_expr, else_expr, .. }
            if is_phase_member(cond, phase, "isIdentity") =>
        {
            let at_identity = number(then_expr)
                .ok_or("the `isIdentity` branch must be a number literal".to_string())?;
            if (at_identity - identity).abs() > 1e-9 {
                return Err(format!(
                    "the `isIdentity` branch must be the identity ({identity}), not {at_identity}"
                ));
            }
            let v = number(else_expr)
                .ok_or("the other branch must be a number literal".to_string())?;
            Ok((v, v))
        }
        Expr::Binary { op: BinOp::Mul, left, right, .. } if identity == 0.0 => {
            let k = if is_phase_member(left, phase, "value") {
                number(right)
            } else if is_phase_member(right, phase, "value") {
                number(left)
            } else {
                None
            }
            .ok_or("a product must be `phase.value * k` with k a number literal".to_string())?;
            Ok((-k, k))
        }
        _ if is_phase_member(e, phase, "value") && identity == 0.0 => Ok((-1.0, 1.0)),
        _ => Err(
            "each value must be `phase.isIdentity ? identity : v` or (offsets, rotation) `phase.value * k`"
                .to_string(),
        ),
    }
}

/// The expression a single-expression closure returns.
fn returned(c: &ClosureExpr) -> Option<&Expr> {
    match c.body.as_slice() {
        [Stmt::Expr(e)] => Some(e),
        [Stmt::Return { value: Some(e), .. }] => Some(e),
        _ => None,
    }
}

fn param(c: &ClosureExpr, i: usize) -> Option<String> {
    match c.params.get(i) {
        Some(ClosureParam::Single { name, .. }) => Some(name.clone()),
        _ => None,
    }
}

/// The transition closure of a `.scrollTransition` call: its trailing closure or `transition:`.
fn transition_closure<'a>(
    args: &'a [crate::ast::CallArg],
    trailing: Option<&'a ClosureExpr>,
) -> Option<&'a ClosureExpr> {
    trailing.or_else(|| match find_arg(args, "transition", None) {
        Some(Expr::Closure(c)) => Some(c),
        _ => None,
    })
}

/// The `(leading, trailing)` effects of a `.scrollTransition` call, or the problem.
pub fn scroll_transition_effects(
    args: &[crate::ast::CallArg],
    trailing: Option<&ClosureExpr>,
) -> Result<(Edge, Edge), String> {
    let closure = transition_closure(args, trailing)
        .ok_or("it needs a `{ content, phase in ... }` transition closure".to_string())?;
    let (Some(content), Some(phase)) = (param(closure, 0), param(closure, 1)) else {
        return Err("the closure must name its `content` and `phase` parameters".to_string());
    };
    let mut expr = returned(closure)
        .ok_or("the closure must be a single `content.opacity(...)...` expression".to_string())?;
    let (mut leading, mut trailing): (Edge, Edge) = ([None; 5], [None; 5]);
    let mut set = |i: usize, (l, t): (f64, f64)| {
        leading[i] = Some(l);
        trailing[i] = Some(t);
    };
    loop {
        match expr {
            Expr::Ident(n, _) if *n == content => break,
            Expr::Call { callee, args, .. } => {
                let Expr::Member { target, name, .. } = callee.as_ref() else {
                    return Err("the closure must chain modifiers on `content`".to_string());
                };
                match name.as_str() {
                    "opacity" => {
                        let v = find_arg(args, "", Some(0)).ok_or("`.opacity` needs a value")?;
                        set(0, edge_values(v, &phase, 1.0)?);
                    }
                    "scaleEffect" if args.len() == 1 && args[0].label.is_none() => {
                        set(1, edge_values(&args[0].value, &phase, 1.0)?);
                    }
                    "offset" => {
                        for (label, i) in [("x", 2), ("y", 3)] {
                            if let Some(v) = find_arg(args, label, None) {
                                set(i, edge_values(v, &phase, 0.0)?);
                            }
                        }
                    }
                    "rotationEffect" => {
                        let angle = find_arg(args, "", Some(0))
                            .ok_or("`.rotationEffect` needs an angle")?;
                        let degrees = match angle {
                            Expr::Call { callee, args, .. }
                                if matches!(callee.as_ref(),
                                    Expr::LeadingDot { name, .. } if name == "degrees")
                                    || matches!(callee.as_ref(),
                                    Expr::Member { name, .. } if name == "degrees") =>
                            {
                                find_arg(args, "", Some(0))
                            }
                            _ => None,
                        }
                        .ok_or("`.rotationEffect` takes `.degrees(...)`")?;
                        set(4, edge_values(degrees, &phase, 0.0)?);
                    }
                    other => {
                        return Err(format!(
                            "`.{other}` is not a scroll transition effect (opacity, scaleEffect, offset, rotationEffect)"
                        ));
                    }
                }
                expr = target;
            }
            _ => return Err("the closure must chain modifiers on `content`".to_string()),
        }
    }
    if leading.iter().all(Option::is_none) {
        return Err("the closure applies no effect".to_string());
    }
    // Values equal to the identity on both edges change nothing.
    for i in 0..5 {
        if leading[i] == Some(IDENTITY[i]) && trailing[i] == Some(IDENTITY[i]) {
            leading[i] = None;
            trailing[i] = None;
        }
    }
    Ok((leading, trailing))
}

fn edge_object(edge: &Edge) -> String {
    let parts: Vec<String> =
        edge.iter().zip(NAMES).filter_map(|(v, name)| v.map(|v| format!("{name}: {v}"))).collect();
    format!("{{ {} }}", parts.join(", "))
}

/// `.scrollTransition` as `scrollTransition={{ leading: {...}, trailing: {...} }}`. Returns
/// whether the step was one; an unsupported closure is left to the validator (`AE1109`).
pub fn lower_scroll_transition(step: &ModifierStep<'_>, out: &mut LoweredModifier) -> bool {
    if step.name != "scrollTransition" {
        return false;
    }
    if let Ok((leading, trailing)) = scroll_transition_effects(step.args, step.trailing_closure) {
        out.attrs.push((
            "scrollTransition".to_string(),
            format!(
                "{{{{ leading: {}, trailing: {} }}}}",
                edge_object(&leading),
                edge_object(&trailing)
            ),
        ));
    }
    true
}

/// Whether a `.scrollTransition` configuration argument is `.animated` (which SwiftUI animates to
/// each phase instead of tracking the scroll; lowered as the interactive form).
pub fn is_animated_configuration(args: &[crate::ast::CallArg]) -> bool {
    fn animated(e: &Expr) -> bool {
        match e {
            Expr::LeadingDot { name, .. } => name == "animated",
            Expr::Member { target, name, .. } => name == "animated" || animated(target),
            Expr::Call { callee, .. } => animated(callee),
            _ => false,
        }
    }
    args.iter().any(|a| a.label.is_none() && animated(&a.value))
}

#[cfg(test)]
mod tests {
    use crate::compile_swift_str;
    use layout_rust_proto::{UINodeView, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    fn find_transition(n: UINodeView<'_>) -> Option<UINodeView<'_>> {
        if n.has_scroll_transition() {
            return Some(n);
        }
        n.children().iter().find_map(find_transition)
    }

    fn compile(body: &str) -> (Vec<u8>, Vec<String>) {
        let src = format!(
            "import SwiftUI\n\nstruct Feed: View {{\n  var body: some View {{\n    ScrollView {{\n      VStack {{\n        Text(\"Card\")\n          {body}\n      }}\n    }}\n  }}\n}}\n"
        );
        let mut sink = crate::SwiftDiagnosticSink::new();
        let pb = compile_swift_str(
            &src,
            Path::new("Feed.swift"),
            &crate::SwiftCompileOptions::default(),
            &mut sink,
        )
        .unwrap_or_default();
        (pb, sink.diagnostics().iter().map(|d| d.code.to_string()).collect())
    }

    #[test]
    fn identity_ternaries_set_both_edges() {
        let (pb, codes) = compile(
            ".scrollTransition { content, phase in content.opacity(phase.isIdentity ? 1 : 0.3).scaleEffect(phase.isIdentity ? 1 : 0.75) }",
        );
        assert!(!codes.iter().any(|c| c == "AE1109" || c == "AE2002"), "{codes:?}");
        let screen = UIScreen::parse(&pb).expect("parses");
        let st = find_transition(screen.root()).expect("scroll transition").scroll_transition();
        assert_eq!((st.leading().opacity(), st.leading().scale()), (0.3, 0.75));
        assert_eq!((st.trailing().opacity(), st.trailing().scale()), (0.3, 0.75));
    }

    #[test]
    fn phase_value_products_are_signed() {
        let (pb, codes) = compile(
            ".scrollTransition(.interactive, axis: .vertical) { content, phase in content.offset(y: phase.value * 20).rotationEffect(.degrees(phase.value * 8)) }",
        );
        assert!(!codes.iter().any(|c| c == "AE1109"), "{codes:?}");
        let screen = UIScreen::parse(&pb).expect("parses");
        let st = find_transition(screen.root()).expect("scroll transition").scroll_transition();
        assert_eq!((st.leading().offset_y(), st.leading().rotation_deg()), (-20.0, -8.0));
        assert_eq!((st.trailing().offset_y(), st.trailing().rotation_deg()), (20.0, 8.0));
        assert!(!st.leading().has_opacity());
    }

    #[test]
    fn unsupported_effects_are_ae1109_and_animated_warns() {
        let (_, codes) = compile(
            ".scrollTransition { content, phase in content.blur(radius: phase.isIdentity ? 0 : 4) }",
        );
        assert!(codes.iter().any(|c| c == "AE1109"), "{codes:?}");
        let (_, codes) = compile(
            ".scrollTransition { content, phase in content.opacity(phase.isIdentity ? 0.9 : 0.3) }",
        );
        assert!(codes.iter().any(|c| c == "AE1109"), "a non-identity isIdentity branch: {codes:?}");
        let (pb, codes) = compile(
            ".scrollTransition(.animated) { content, phase in content.opacity(phase.isIdentity ? 1 : 0) }",
        );
        assert!(codes.iter().any(|c| c == "AE2002"), "{codes:?}");
        let screen = UIScreen::parse(&pb).expect("parses");
        assert!(find_transition(screen.root()).is_some(), "still lowered");
    }
}
