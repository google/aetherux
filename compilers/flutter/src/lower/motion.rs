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

//! Flutter implicit animations as declarative transitions (STATE_SEMANTICS.md §17, §30).
//!
//! `AnimatedOpacity`, `AnimatedScale`, `AnimatedRotation`, `AnimatedSlide`, `AnimatedSize`,
//! `AnimatedContainer`, `AnimatedPadding` and `AnimatedAlign` lower to the JSX backend's
//! `style={{ transition: ... }}` with their `duration:` and `curve:` (`Curves.*` as their exact
//! cubic-bezier; the elastic and bounce curves, which no bezier draws, as the bouncy spring);
//! `AnimatedSwitcher` to a fade on mount and unmount (`enterFrom` / `exitTo`).

use crate::ast::{DartCode, WidgetNode};
use crate::lower::wrapper_fold::FoldedWrapperProps;

/// `Duration(milliseconds: 300)` / `const Duration(seconds: 1, milliseconds: 500)` in ms.
pub fn duration_ms(code: &DartCode) -> Option<i64> {
    duration_ms_text(code.as_str())
}

/// [`duration_ms`] on source text. `Duration.zero` is 0.
pub fn duration_ms_text(text: &str) -> Option<i64> {
    if text.trim().trim_start_matches("const").trim() == "Duration.zero" {
        return Some(0);
    }
    let inner = text.trim().trim_start_matches("const").trim();
    let args = inner.strip_prefix("Duration(")?.strip_suffix(')')?;
    let mut ms = 0f64;
    for part in args.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once(':')?;
        let v: f64 = v.trim().parse().ok()?;
        ms += match k.trim() {
            "milliseconds" => v,
            "seconds" => v * 1000.0,
            "microseconds" => v / 1000.0,
            "minutes" => v * 60_000.0,
            _ => return None,
        };
    }
    Some(ms.round() as i64)
}

/// A `Curves.*` (or `Easing.*`) constant as a CSS timing function or spring. The elastic and
/// bounce curves overshoot in ways no cubic-bezier draws: they are the bouncy spring.
pub fn curve_timing(name: &str) -> Option<(&'static str, bool)> {
    let curve = match name {
        "linear" => "linear",
        "ease" => "ease",
        "easeIn" => "ease-in",
        "easeOut" => "ease-out",
        "easeInOut" => "ease-in-out",
        "fastOutSlowIn" => "cubic-bezier(0.4, 0, 0.2, 1)",
        "slowMiddle" => "cubic-bezier(0.15, 0.85, 0.85, 0.15)",
        "linearToEaseOut" => "cubic-bezier(0.35, 0.91, 0.33, 0.97)",
        "easeInToLinear" => "cubic-bezier(0.67, 0.03, 0.65, 0.09)",
        "fastLinearToSlowEaseIn" => "cubic-bezier(0.18, 1, 0.04, 1)",
        "easeInSine" => "cubic-bezier(0.47, 0, 0.745, 0.715)",
        "easeInQuad" => "cubic-bezier(0.55, 0.085, 0.68, 0.53)",
        "easeInCubic" => "cubic-bezier(0.55, 0.055, 0.675, 0.19)",
        "easeInQuart" => "cubic-bezier(0.895, 0.03, 0.685, 0.22)",
        "easeInQuint" => "cubic-bezier(0.755, 0.05, 0.855, 0.06)",
        "easeInExpo" => "cubic-bezier(0.95, 0.05, 0.795, 0.035)",
        "easeInCirc" => "cubic-bezier(0.6, 0.04, 0.98, 0.335)",
        "easeInBack" => "cubic-bezier(0.6, -0.28, 0.735, 0.045)",
        "easeOutSine" => "cubic-bezier(0.39, 0.575, 0.565, 1)",
        "easeOutQuad" => "cubic-bezier(0.25, 0.46, 0.45, 0.94)",
        "easeOutCubic" => "cubic-bezier(0.215, 0.61, 0.355, 1)",
        "easeOutQuart" => "cubic-bezier(0.165, 0.84, 0.44, 1)",
        "easeOutQuint" => "cubic-bezier(0.23, 1, 0.32, 1)",
        "easeOutExpo" => "cubic-bezier(0.19, 1, 0.22, 1)",
        "easeOutCirc" => "cubic-bezier(0.075, 0.82, 0.165, 1)",
        "easeOutBack" => "cubic-bezier(0.175, 0.885, 0.32, 1.275)",
        "easeInOutSine" => "cubic-bezier(0.445, 0.05, 0.55, 0.95)",
        "easeInOutQuad" => "cubic-bezier(0.455, 0.03, 0.515, 0.955)",
        "easeInOutCubic" => "cubic-bezier(0.645, 0.045, 0.355, 1)",
        "easeInOutQuart" => "cubic-bezier(0.77, 0, 0.175, 1)",
        "easeInOutQuint" => "cubic-bezier(0.86, 0, 0.07, 1)",
        "easeInOutExpo" => "cubic-bezier(1, 0, 0, 1)",
        "easeInOutCirc" => "cubic-bezier(0.785, 0.135, 0.15, 0.86)",
        "easeInOutBack" => "cubic-bezier(0.68, -0.55, 0.265, 1.55)",
        // Material 3 `Easing` tokens.
        "emphasizedDecelerate" => "cubic-bezier(0.05, 0.7, 0.1, 1)",
        "emphasizedAccelerate" => "cubic-bezier(0.3, 0, 0.8, 0.15)",
        "standard" => "cubic-bezier(0.2, 0, 0, 1)",
        "standardAccelerate" => "cubic-bezier(0.3, 0, 1, 1)",
        "standardDecelerate" => "cubic-bezier(0, 0, 0, 1)",
        "legacy" => "cubic-bezier(0.4, 0, 0.2, 1)",
        "legacyDecelerate" => "cubic-bezier(0, 0, 0.2, 1)",
        "legacyAccelerate" => "cubic-bezier(0.4, 0, 1, 1)",
        "elasticIn" | "elasticOut" | "elasticInOut" | "bounceIn" | "bounceOut" | "bounceInOut" => {
            return Some(("spring(bouncy)", true))
        }
        _ => return None,
    };
    Some((curve, false))
}

/// The `transition` entry timing of an implicitly animated widget: its `duration:` and `curve:`
/// (Flutter's default curve is linear). `None` without a literal duration.
pub fn widget_timing(w: &WidgetNode) -> Option<(i64, String, bool)> {
    let duration = duration_ms(w.named_args.get("duration")?)?;
    let (timing, spring) = match w.named_args.get("curve") {
        None => ("linear", false),
        Some(c) => {
            let text = c.as_str().trim();
            let name = text.strip_prefix("Curves.").or_else(|| text.strip_prefix("Easing."))?;
            curve_timing(name)?
        }
    };
    Some((duration, timing.to_string(), spring))
}

fn entry(property: &str, timing: &(i64, String, bool)) -> String {
    if timing.2 {
        format!("{property} {}", timing.1)
    } else {
        format!("{property} {}ms {}", timing.0, timing.1)
    }
}

/// Appends `entry` to the `transition` style of `out`.
fn push(out: &mut FoldedWrapperProps, e: String) {
    let next = match out.get_style("transition") {
        Some(v) => {
            let inner = v.trim_matches('\'');
            if inner.split(", ").any(|x| x == e) {
                return;
            }
            format!("'{inner}, {e}'")
        }
        None => format!("'{e}'"),
    };
    out.set_style("transition", next);
}

/// The transitions of an implicitly animated wrapper widget folded into its child.
pub fn apply_wrapper_motion(w: &WidgetNode, out: &mut FoldedWrapperProps) {
    let properties: &[&str] = match w.widget_type.as_str() {
        "AnimatedOpacity" => &["opacity"],
        "AnimatedScale" | "AnimatedRotation" | "AnimatedSlide" => &["transform"],
        "AnimatedSize" => &["width", "height"],
        // The texts that inherit the color animate it (§17.3).
        "AnimatedDefaultTextStyle" => &["color"],
        // Padding and alignment have no track: the node-level duration animates them. They name
        // their properties rather than `all`, which would also animate the descendant texts'
        // inherited color (§17.3); Flutter's widgets don't.
        "AnimatedPadding" => &["padding"],
        "AnimatedAlign" => &["justify-content", "align-items"],
        "AnimatedFractionallySizedBox" => &["width", "height"],
        "AnimatedContainer" => {
            apply_container_motion(w, out);
            return;
        }
        "AnimatedSwitcher" => {
            let Some(d) = w.named_args.get("duration").and_then(duration_ms) else { return };
            out.enter_from = Some("{{ opacity: 0 }}".to_string());
            // `reverseDuration: Duration.zero` removes the outgoing child at once.
            let instant_exit = w.named_args.get("reverseDuration").and_then(duration_ms) == Some(0);
            if !instant_exit {
                out.exit_to = Some("{{ opacity: 0 }}".to_string());
            }
            push(out, format!("opacity {d}ms linear"));
            return;
        }
        _ => return,
    };
    let Some(t) = widget_timing(w) else { return };
    for p in properties {
        push(out, entry_or_node(p, &t));
    }
}

/// [`entry`] for a property with no track (`padding`, `margin`, ...): the node-level duration
/// animates it, which a spring can't set, so a spring timing (an elastic / bounce curve) becomes
/// its duration with an overshooting ease-out there.
fn entry_or_node(property: &str, timing: &(i64, String, bool)) -> String {
    let has_track = matches!(
        property,
        "opacity" | "transform" | "width" | "height" | "color" | "background-color"
    );
    if timing.2 && !has_track {
        format!("{property} {}ms cubic-bezier(0.175, 0.885, 0.32, 1.275)", timing.0)
    } else {
        entry(property, timing)
    }
}

/// `AnimatedContainer(duration:, curve:)`: its color, size and transform animate as tracks, and
/// the other properties it sets (padding, margin, decoration, alignment) with the node-level
/// duration. It names them rather than `all`, which would also animate the descendant texts'
/// inherited color (§17.3); Flutter's `AnimatedContainer` doesn't.
pub fn apply_container_motion(w: &WidgetNode, out: &mut FoldedWrapperProps) {
    let Some(t) = widget_timing(w) else { return };
    for p in ["background-color", "width", "height", "transform"] {
        push(out, entry(p, &t));
    }
    let set = |k: &str| w.named_args.contains_key(k);
    let mut node: Vec<&str> = Vec::new();
    if set("padding") {
        node.push("padding");
    }
    if set("margin") {
        node.push("margin");
    }
    if set("decoration") || set("foregroundDecoration") {
        node.extend(["border-radius", "border-color", "border-width", "box-shadow"]);
    }
    if set("alignment") {
        node.extend(["justify-content", "align-items"]);
    }
    for p in node {
        push(out, entry_or_node(p, &t));
    }
}

const IMPLICIT: &[&str] = &[
    "AnimatedOpacity",
    "AnimatedScale",
    "AnimatedRotation",
    "AnimatedSlide",
    "AnimatedSize",
    "AnimatedContainer",
    "AnimatedPadding",
    "AnimatedAlign",
    "AnimatedFractionallySizedBox",
    "AnimatedSwitcher",
    "AnimatedDefaultTextStyle",
];

/// The finding for an implicitly animated widget whose `duration:` or `curve:` has no
/// declarative equivalent, or an elastic / bounce curve approximated by the bouncy spring.
/// Reported by the validator as a warning.
pub fn unsupported_animation(w: &WidgetNode) -> Option<String> {
    let ty = w.widget_type.as_str();
    if !IMPLICIT.contains(&ty) {
        return None;
    }
    if let Some(d) = w.named_args.get("duration") {
        if duration_ms(d).is_none() {
            return Some(format!(
                "`{ty}` duration `{}` is not a literal `Duration(...)`; the change does not \
                 animate.",
                d.as_str().trim()
            ));
        }
    }
    let c = w.named_args.get("curve")?;
    let text = c.as_str().trim();
    let name = text.strip_prefix("Curves.").or_else(|| text.strip_prefix("Easing."));
    match name.and_then(curve_timing) {
        None => Some(format!(
            "`{ty}` curve `{text}` has no declarative equivalent; the change does not animate. \
             Use a `Curves.*` constant."
        )),
        Some((_, true)) => Some(format!(
            "`{ty}` curve `{text}` is not a cubic-bezier; it animates as the bouncy spring."
        )),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{compile_dart_str, transpile_dart_str_to_tsx};
    use layout_rust_proto::{AnimatedPropertyType as P, SpringPreset, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import 'package:flutter/material.dart';

class MotionScreen extends StatefulWidget {
  const MotionScreen({super.key});
  @override
  State<MotionScreen> createState() => _MotionScreenState();
}

class _MotionScreenState extends State<MotionScreen> {
  bool on = false;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        AnimatedOpacity(
          opacity: on ? 1.0 : 0.4,
          duration: const Duration(milliseconds: 300),
          curve: Curves.fastOutSlowIn,
          child: const Text('Card'),
        ),
        AnimatedScale(
          scale: on ? 1.2 : 1.0,
          duration: const Duration(milliseconds: 500),
          curve: Curves.elasticOut,
          child: const Text('Pop'),
        ),
        AnimatedContainer(
          width: on ? 200 : 100,
          height: 40,
          color: on ? Colors.blue : Colors.grey,
          padding: EdgeInsets.all(on ? 8 : 4),
          duration: const Duration(milliseconds: 250),
          curve: Curves.easeInOut,
          child: const Text('Box'),
        ),
        ElevatedButton(
          onPressed: () => setState(() => on = !on),
          child: const Text('Toggle'),
        ),
      ],
    );
  }
}
"#;

    #[test]
    fn implicit_animations_lower_to_transitions() {
        let opts = crate::DartCompileOptions::default();
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let tsx = transpile_dart_str_to_tsx(SRC, Path::new("motion_screen.dart"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("transition: 'opacity 300ms cubic-bezier(0.4, 0, 0.2, 1)'"), "{tsx}");
        assert!(tsx.contains("transition: 'transform spring(bouncy)'"), "{tsx}");
        assert!(
            tsx.contains(
                "transition: 'background-color 250ms ease-in-out, width 250ms ease-in-out, \
                 height 250ms ease-in-out, transform 250ms ease-in-out, padding 250ms ease-in-out'"
            ),
            "{tsx}"
        );

        let bytes = compile_dart_str(SRC, Path::new("motion_screen.dart"), &opts, &mut sink)
            .expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        let card = screen.root().children().get(0).expect("card");
        let op = card.animation().tracks().get(0).expect("opacity");
        assert_eq!(op.property(), P::AnimatedPropertyOpacity);
        assert_eq!((op.duration_ms(), op.curve()), (300, "cubic-bezier(0.4, 0, 0.2, 1)".into()));
        let pop = screen.root().children().get(1).expect("pop");
        assert_eq!(
            pop.animation().tracks().get(0).expect("tx").spring().preset(),
            SpringPreset::Bouncy
        );
        let boxed = screen.root().children().get(2).expect("box");
        assert_eq!(boxed.layout_style().transition_duration_ms(), 250);
        let warnings: Vec<String> = sink
            .diagnostics()
            .iter()
            .filter(|d| d.code == "AE2002")
            .map(|d| d.message.clone())
            .collect();
        // Only the elastic curve (reported by both the transpile and the compile above).
        assert!(!warnings.is_empty(), "{warnings:?}");
        assert!(warnings.iter().all(|w| w.contains("Curves.elasticOut")), "{warnings:?}");
    }

    #[test]
    fn padding_and_align_animate_without_the_text_color() {
        let src = r#"
import 'package:flutter/material.dart';

class Pad extends StatefulWidget {
  const Pad({super.key});
  @override
  State<Pad> createState() => _PadState();
}

class _PadState extends State<Pad> {
  bool on = false;

  @override
  Widget build(BuildContext context) {
    return Column(
      children: [
        AnimatedPadding(
          padding: EdgeInsets.all(on ? 16 : 4),
          duration: const Duration(milliseconds: 200),
          child: const Text('Padded'),
        ),
        AnimatedPadding(
          padding: EdgeInsets.all(on ? 16 : 4),
          duration: const Duration(milliseconds: 400),
          curve: Curves.bounceOut,
          child: const Text('Bouncy'),
        ),
        ElevatedButton(
          onPressed: () => setState(() => on = !on),
          child: const Text('Toggle'),
        ),
      ],
    );
  }
}
"#;
        let opts = crate::DartCompileOptions::default();
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let tsx = transpile_dart_str_to_tsx(src, Path::new("pad.dart"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("transition: 'padding 200ms linear'"), "{tsx}");
        // A spring curve can't set the node-level duration: its duration with an overshoot.
        assert!(
            tsx.contains("transition: 'padding 400ms cubic-bezier(0.175, 0.885, 0.32, 1.275)'"),
            "{tsx}"
        );
        assert!(!tsx.contains("all "), "{tsx}");
        let bytes =
            compile_dart_str(src, Path::new("pad.dart"), &opts, &mut sink).expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        for i in 0..2 {
            let padded = screen.root().children().get(i).expect("padded");
            assert!(padded.layout_style().transition_duration_ms() > 0);
            assert!(
                padded
                    .animation()
                    .tracks()
                    .iter()
                    .all(|t| t.property() != P::AnimatedPropertyTextColor),
                "no text color track"
            );
        }
    }
}
