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

//! SwiftUI animations and transitions as declarative transitions (STATE_SEMANTICS.md §17, §30).
//!
//! `.animation(_:value:)` lowers to the JSX backend's `style={{ transition: ... }}` for the
//! view's paint properties, and `.transition(...)` to `enterFrom` / `exitTo`:
//!
//! * `.smooth`, `.snappy`, `.bouncy` (and `.default`) are presets; with `duration:` /
//!   `extraBounce:` (or `.spring(duration:bounce:)`, `.spring(response:dampingFraction:)`,
//!   `.interpolatingSpring(...)`) explicit springs.
//! * `.linear`, `.easeIn`, `.easeOut`, `.easeInOut` (`duration:` default 0.35 s) and
//!   `.timingCurve(...)` are curves; `.delay(_:)` adds a delay.

use crate::ast::{CallArg, Expr};
use crate::expr::const_fold::eval_const_float_with_ctx;
use crate::expr::ExprLowerContext;
use crate::lower::styles::find_arg;

/// A transition timing: `(css timing, duration ms, delay ms, is spring)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    pub timing: String,
    pub duration_ms: i64,
    pub delay_ms: i64,
    pub is_spring: bool,
}

impl Motion {
    fn spring(timing: String) -> Self {
        Self { timing, duration_ms: 0, delay_ms: 0, is_spring: true }
    }

    fn curve(easing: &str, duration_ms: i64) -> Self {
        Self { timing: easing.to_string(), duration_ms, delay_ms: 0, is_spring: false }
    }

    /// The CSS `transition` entry for `property`.
    pub fn css_entry(&self, property: &str) -> String {
        match (self.is_spring, self.delay_ms) {
            (true, 0) => format!("{property} {}", self.timing),
            (true, d) => format!("{property} 0ms {} {d}ms", self.timing),
            (false, 0) => format!("{property} {}ms {}", self.duration_ms, self.timing),
            (false, d) => format!("{property} {}ms {} {d}ms", self.duration_ms, self.timing),
        }
    }
}

/// `380`, `0.8`: the shortest text of a number.
fn num(v: f64) -> String {
    let s = format!("{}", (v * 10_000.0).round() / 10_000.0);
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// The member name a leading-dot or `Animation.` / `AnyTransition.` expression names, with the
/// call's arguments.
fn name_and_args(expr: &Expr) -> Option<(&str, &[CallArg], Option<&Expr>)> {
    match expr {
        Expr::LeadingDot { name, .. } => Some((name.as_str(), &[], None)),
        Expr::Member { target, name, .. } => {
            let receiver = match target.as_ref() {
                Expr::Ident(t, _) if t == "Animation" || t == "AnyTransition" => None,
                other => Some(other),
            };
            Some((name.as_str(), &[], receiver))
        }
        Expr::Call { callee, args, .. } => {
            let (name, _, receiver) = name_and_args(callee)?;
            Some((name, args.as_slice(), receiver))
        }
        _ => None,
    }
}

/// SwiftUI's `Spring(duration:bounce:)` as explicit stiffness and damping ratio.
fn duration_bounce(duration: f64, bounce: f64) -> String {
    let w = 2.0 * std::f64::consts::PI / duration.max(0.01);
    format!("spring({}, {})", num(w * w), num((1.0 - bounce).max(0.01)))
}

/// An `Animation` expression as a transition timing, or `None` when it has no declarative
/// equivalent (`.repeatForever()`, a value built at run time).
pub fn motion_of_animation(expr: &Expr, ctx: &ExprLowerContext) -> Option<Motion> {
    let expr = ctx.resolve_expr(expr);
    let (name, args, receiver) = name_and_args(expr)?;
    let f = |label: &str, pos: Option<usize>| {
        find_arg(args, label, pos).and_then(|e| eval_const_float_with_ctx(e, ctx))
    };
    if let Some(r) = receiver {
        // `.delay(0.1)` / `.speed(2)` on another animation.
        let mut base = motion_of_animation(r, ctx)?;
        match name {
            "delay" => base.delay_ms += (f("", Some(0))? * 1000.0).round() as i64,
            "speed" => {
                let s = f("", Some(0))?;
                if base.is_spring || s <= 0.0 {
                    return None;
                }
                base.duration_ms = (base.duration_ms as f64 / s).round() as i64;
            }
            _ => return None,
        }
        return Some(base);
    }
    let base_bounce = match name {
        "smooth" => Some(0.0),
        "snappy" => Some(0.15),
        "bouncy" => Some(0.3),
        _ => None,
    };
    if let Some(b) = base_bounce {
        let duration = f("duration", None);
        let extra = f("extraBounce", None);
        if duration.is_none() && extra.is_none() {
            let preset = match name {
                "snappy" => "spring(snappy)",
                "bouncy" => "spring(bouncy)",
                _ => "spring",
            };
            return Some(Motion::spring(preset.to_string()));
        }
        return Some(Motion::spring(duration_bounce(
            duration.unwrap_or(0.5),
            b + extra.unwrap_or(0.0),
        )));
    }
    let curve_duration =
        |default: f64| (f("duration", None).unwrap_or(default) * 1000.0).round() as i64;
    Some(match name {
        "default" => Motion::spring("spring".to_string()),
        "spring" => {
            if let Some(r) = f("response", None) {
                let w = 2.0 * std::f64::consts::PI / r.max(0.01);
                let z = f("dampingFraction", None).unwrap_or(0.825);
                Motion::spring(format!("spring({}, {})", num(w * w), num(z)))
            } else if f("duration", None).is_some() || f("bounce", None).is_some() {
                Motion::spring(duration_bounce(
                    f("duration", None).unwrap_or(0.5),
                    f("bounce", None).unwrap_or(0.0),
                ))
            } else {
                Motion::spring("spring".to_string())
            }
        }
        "interpolatingSpring" => {
            let m = f("mass", None).unwrap_or(1.0);
            let k = f("stiffness", None)?;
            let c = f("damping", None)?;
            let z = c / (2.0 * (k * m).sqrt());
            if (m - 1.0).abs() < 1e-9 {
                Motion::spring(format!("spring({}, {})", num(k), num(z)))
            } else {
                Motion::spring(format!("spring({}, {}, {})", num(k), num(z), num(m)))
            }
        }
        "linear" => Motion::curve("linear", curve_duration(0.35)),
        "easeIn" => Motion::curve("ease-in", curve_duration(0.35)),
        "easeOut" => Motion::curve("ease-out", curve_duration(0.35)),
        "easeInOut" => Motion::curve("ease-in-out", curve_duration(0.35)),
        "timingCurve" => {
            let p: Option<Vec<f64>> = (0..4).map(|i| f("", Some(i))).collect();
            let p = p?;
            Motion::curve(
                &format!(
                    "cubic-bezier({}, {}, {}, {})",
                    num(p[0]),
                    num(p[1]),
                    num(p[2]),
                    num(p[3])
                ),
                curve_duration(0.35),
            )
        }
        _ => return None,
    })
}

/// The paint properties `.animation(_:value:)` animates on a view.
pub const ANIMATED_PROPERTIES: [&str; 3] = ["opacity", "transform", "background-color"];

/// A transition's endpoints: `(opacity, transforms)`.
#[derive(Default, Debug, PartialEq)]
pub struct Endpoints {
    pub opacity: Option<f64>,
    pub transforms: Vec<String>,
}

impl Endpoints {
    /// The `enterFrom` / `exitTo` object literal, `None` when it moves nothing.
    pub fn js(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(o) = self.opacity {
            parts.push(format!("opacity: {}", num(o)));
        }
        if !self.transforms.is_empty() {
            parts.push(format!("transform: '{}'", self.transforms.join(" ")));
        }
        (!parts.is_empty()).then(|| format!("{{{{ {} }}}}", parts.join(", ")))
    }

    /// The CSS properties these endpoints move.
    pub fn properties(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.opacity.is_some() {
            out.push("opacity");
        }
        if !self.transforms.is_empty() {
            out.push("transform");
        }
        out
    }
}

/// The insertion and removal endpoints of a `.transition(...)` value. A transition that moves by
/// the view's size (`.slide`, `.move(edge:)`) moves 24 dp, toward its edge.
pub fn transition_endpoints(expr: &Expr, ctx: &ExprLowerContext) -> Option<(Endpoints, Endpoints)> {
    let expr = ctx.resolve_expr(expr);
    let (name, args, receiver) = name_and_args(expr)?;
    if let Some(r) = receiver {
        if name != "combined" {
            return None;
        }
        let (mut a_in, mut a_out) = transition_endpoints(r, ctx)?;
        let (b_in, b_out) = transition_endpoints(find_arg(args, "with", Some(0))?, ctx)?;
        a_in.opacity = a_in.opacity.or(b_in.opacity);
        a_in.transforms.extend(b_in.transforms);
        a_out.opacity = a_out.opacity.or(b_out.opacity);
        a_out.transforms.extend(b_out.transforms);
        return Some((a_in, a_out));
    }
    let f = |label: &str, pos: Option<usize>| {
        find_arg(args, label, pos).and_then(|e| eval_const_float_with_ctx(e, ctx))
    };
    let same = |e: Endpoints| -> (Endpoints, Endpoints) {
        let copy = Endpoints { opacity: e.opacity, transforms: e.transforms.clone() };
        (e, copy)
    };
    let edge_move = |edge: &str| -> String {
        match edge {
            "top" => "translateY(-24px)".into(),
            "bottom" => "translateY(24px)".into(),
            "leading" => "translateX(-24px)".into(),
            _ => "translateX(24px)".into(),
        }
    };
    Some(match name {
        "opacity" => same(Endpoints { opacity: Some(0.0), transforms: Vec::new() }),
        "scale" => {
            let s = f("scale", None).unwrap_or(0.0);
            same(Endpoints { opacity: None, transforms: vec![format!("scale({})", num(s))] })
        }
        "offset" => {
            let x = f("x", None).unwrap_or(0.0);
            let y = f("y", None).unwrap_or(0.0);
            same(Endpoints {
                opacity: None,
                transforms: vec![format!("translate({}px, {}px)", num(x), num(y))],
            })
        }
        "move" => {
            let edge = match find_arg(args, "edge", Some(0)) {
                Some(Expr::LeadingDot { name, .. }) => name.as_str(),
                _ => "bottom",
            };
            same(Endpoints { opacity: None, transforms: vec![edge_move(edge)] })
        }
        "slide" => (
            Endpoints { opacity: None, transforms: vec![edge_move("leading")] },
            Endpoints { opacity: None, transforms: vec![edge_move("trailing")] },
        ),
        "push" => {
            let edge = match find_arg(args, "from", Some(0)) {
                Some(Expr::LeadingDot { name, .. }) => name.as_str(),
                _ => "trailing",
            };
            let opposite = match edge {
                "top" => "bottom",
                "bottom" => "top",
                "leading" => "trailing",
                _ => "leading",
            };
            (
                Endpoints { opacity: Some(0.0), transforms: vec![edge_move(edge)] },
                Endpoints { opacity: Some(0.0), transforms: vec![edge_move(opposite)] },
            )
        }
        "identity" => same(Endpoints::default()),
        "asymmetric" => {
            let (i, _) = transition_endpoints(find_arg(args, "insertion", Some(0))?, ctx)?;
            let (_, r) = transition_endpoints(find_arg(args, "removal", Some(1))?, ctx)?;
            (i, r)
        }
        _ => return None,
    })
}

/// The finding for an `.animation(_:value:)` or `.transition(_:)` with no declarative
/// equivalent (STATE_SEMANTICS.md §17, §30), or a `withAnimation` block, which animates every
/// change its body makes where Aether animates per view. Reported by the validator as a warning.
pub fn unsupported_animation(callee: &Expr, args: &[CallArg]) -> Option<String> {
    let ctx = ExprLowerContext::default();
    let name = match callee {
        Expr::Member { name, .. } | Expr::LeadingDot { name, .. } | Expr::Ident(name, _) => {
            name.as_str()
        }
        _ => return None,
    };
    let first = args.first().map(|a| &a.value);
    match (name, first) {
        ("animation", Some(v)) if !matches!(v, Expr::NilLit(_)) => {
            motion_of_animation(v, &ctx).is_none().then(|| {
                "`.animation(_:value:)` with an animation that has no declarative equivalent \
                 (`.repeatForever()`, a value built at run time): the view does not animate. Use \
                 `.smooth`, `.snappy`, `.bouncy`, `.spring(...)`, or an `.easeInOut(duration:)`-style \
                 curve."
                    .to_string()
            })
        }
        ("transition", Some(v)) => transition_endpoints(v, &ctx).is_none().then(|| {
            "`.transition(_:)` with a transition that has no declarative equivalent: the view \
             appears and disappears at once. Use `.opacity`, `.scale`, `.offset`, `.move(edge:)`, \
             `.slide`, `.push(from:)`, `.asymmetric(...)` or `.combined(with:)`."
                .to_string()
        }),
        ("withAnimation", _) if matches!(callee, Expr::Ident(..)) => Some(
            "`withAnimation` animates every change its body makes; Aether animates per view. Its \
             body runs without animation: add `.animation(_:value:)` to the views that should \
             animate."
                .to_string(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{compile_swift_str, transpile_swift_str_to_tsx};
    use layout_rust_proto::{AnimatedPropertyType as P, SpringPreset, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import SwiftUI

struct MotionScreen: View {
    @State private var on = false

    var body: some View {
        VStack {
            Text("Card")
                .opacity(on ? 1 : 0.4)
                .animation(.bouncy, value: on)
            Text("Eased")
                .scaleEffect(on ? 1.2 : 1)
                .animation(.easeInOut(duration: 0.3).delay(0.05), value: on)
            Text("Explicit")
                .opacity(on ? 1 : 0.5)
                .animation(.spring(response: 0.4, dampingFraction: 0.7), value: on)
            if on {
                Text("Shown")
                    .transition(.opacity.combined(with: .move(edge: .bottom)))
            }
            Button("Toggle") { on.toggle() }
            Text("Tinted")
                .foregroundColor(on ? .blue : .gray)
                .animation(.easeOut(duration: 0.2), value: on)
        }
    }
}
"#;

    #[test]
    fn animations_and_transitions_lower_to_declarative_transitions() {
        let opts = crate::SwiftCompileOptions::default();
        let mut sink = crate::SwiftDiagnosticSink::new();
        let tsx =
            transpile_swift_str_to_tsx(SRC, Path::new("MotionScreen.swift"), &opts, &mut sink)
                .expect("transpiles")
                .tsx_source;
        assert!(
            tsx.contains(
                "transition: 'opacity spring(bouncy), transform spring(bouncy), background-color spring(bouncy)'"
            ),
            "{tsx}"
        );
        assert!(tsx.contains("opacity 300ms ease-in-out 50ms"), "{tsx}");
        // A view that sets its own foreground color animates it too (§17.3).
        assert!(tsx.contains("color 200ms ease-out"), "{tsx}");
        assert!(tsx.contains("background-color 200ms ease-out, color 200ms ease-out"), "{tsx}");
        assert!(tsx.contains("opacity spring(246.7401, 0.7)"), "{tsx}");
        assert!(tsx.contains("enterFrom={{ opacity: 0, transform: 'translateY(24px)' }}"), "{tsx}");
        assert!(tsx.contains("exitTo={{ opacity: 0, transform: 'translateY(24px)' }}"), "{tsx}");

        let bytes = compile_swift_str(SRC, Path::new("MotionScreen.swift"), &opts, &mut sink)
            .expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        let card = screen.root().children().get(0).expect("card");
        let op = card.animation().tracks().get(0).expect("opacity");
        assert_eq!(op.property(), P::AnimatedPropertyOpacity);
        assert_eq!(op.spring().preset(), SpringPreset::Bouncy);
        let shown = screen.root().children().get(3).expect("shown");
        assert!(shown.animation().animate_on_mount() && shown.animation().animate_on_unmount());
        assert!(sink.diagnostics().iter().all(|d| d.code != "AE2002"), "{:?}", sink.diagnostics());
    }

    #[test]
    fn animations_without_a_declarative_equivalent_are_warnings() {
        let src = r#"
import SwiftUI

struct MotionScreen: View {
    @State private var on = false

    var body: some View {
        VStack {
            Text("Pulse")
                .opacity(on ? 1 : 0.4)
                .animation(.easeInOut.repeatForever(), value: on)
            Button("Toggle") {
                withAnimation(.bouncy) { on.toggle() }
            }
        }
    }
}
"#;
        let opts = crate::SwiftCompileOptions::default();
        let mut sink = crate::SwiftDiagnosticSink::new();
        let _ = transpile_swift_str_to_tsx(src, Path::new("MotionScreen.swift"), &opts, &mut sink);
        let warnings: Vec<String> = sink
            .diagnostics()
            .iter()
            .filter(|d| d.code == "AE2002")
            .map(|d| d.message.clone())
            .collect();
        assert!(warnings.iter().any(|m| m.contains("repeatForever")), "{warnings:?}");
        assert!(warnings.iter().any(|m| m.contains("withAnimation")), "{warnings:?}");
    }

    #[test]
    fn only_a_text_keeps_its_color_transition() {
        let src = r#"
import SwiftUI

struct TintScreen: View {
    @State private var on = false

    var body: some View {
        VStack {
            Text("Label")
            Button("Toggle") { on.toggle() }
        }
        .foregroundColor(on ? .blue : .gray)
        .animation(.easeOut(duration: 0.2), value: on)
    }
}
"#;
        let opts = crate::SwiftCompileOptions::default();
        let mut sink = crate::SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(src, Path::new("TintScreen.swift"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        // Native clients animate a text's own color only (§17.3): a container keeps none.
        assert!(tsx.contains("opacity 200ms ease-out"), "{tsx}");
        assert!(!tsx.contains(", color 200ms"), "{tsx}");
    }
}
