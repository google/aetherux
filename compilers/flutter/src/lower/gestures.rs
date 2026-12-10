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

//! Gesture physics (STATE_SEMANTICS.md §31) authored in Flutter: a `GestureDetector`'s
//! `onScaleUpdate: (d) => setState(() => _scale = (_base * d.scale).clamp(0.5, 4.0))` names the
//! pinch scale key (the state assigned from `d.scale`), and `.clamp(lo, hi)` around it the limits.
//! The key starts each pinch from its current value already, so `onScaleStart` bookkeeping
//! (`_base = _scale`) has nothing to lower.

/// `(state, min, max)` of an `onScaleUpdate` callback, `None` when it assigns no state from the
/// gesture's scale.
pub fn scale_target(cb: &str) -> Option<(String, Option<f64>, Option<f64>)> {
    let t = cb.trim();
    let rest = t.strip_prefix('(')?;
    let close = rest.find(')')?;
    let param = rest[..close].trim();
    if param.is_empty() || !param.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let needle = format!("{param}.scale");
    let body = &rest[close + 1..];
    let at = body.find(&needle)?;
    // The assignment the read belongs to: the nearest single `=` before it.
    let before = &body[..at];
    let bytes = before.as_bytes();
    let mut eq = None;
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b'=' {
            let prev = if i > 0 { bytes[i - 1] } else { b' ' };
            let next = bytes.get(i + 1).copied().unwrap_or(b' ');
            if !matches!(prev, b'=' | b'!' | b'<' | b'>') && next != b'=' && next != b'>' {
                eq = Some(i);
                break;
            }
        }
    }
    let eq = eq?;
    let target = before[..eq].trim_end();
    let ident: String = target
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if ident.is_empty() || ident.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let after = &body[at + needle.len()..];
    let (lo, hi) = after
        .find(".clamp(")
        .and_then(|i| {
            let args = &after[i + ".clamp(".len()..];
            let end = args.find(')')?;
            let mut parts = args[..end].split(',').map(|p| p.trim().parse::<f64>().ok());
            Some((parts.next().flatten(), parts.next().flatten()))
        })
        .unwrap_or((None, None));
    Some((ident, lo, hi))
}

fn num(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// The TSX attributes of a `DragPhysics(...)` wrapper (`package:aether_flutter/gestures.dart`):
/// `dragBounds`, `snapPointsX` / `snapPointsY` and `snapIndexKey`. Values that are not literals
/// are dropped.
pub fn drag_physics_attrs(
    args: &std::collections::BTreeMap<String, crate::ast::DartCode>,
) -> Vec<(String, String)> {
    let lit = |k: &str| args.get(k).and_then(|v| v.to_string().trim().parse::<f64>().ok());
    let mut out = Vec::new();
    let mut parts = Vec::new();
    for key in ["minX", "maxX", "minY", "maxY"] {
        if let Some(v) = lit(key) {
            parts.push(format!("{key}: {}", num(v)));
        }
    }
    if let Some(b) = args.get("behavior").map(|v| v.to_string()) {
        let b = match b.trim().rsplit('.').next().unwrap_or("") {
            "clamp" => "clamp",
            "rubberBand" => "rubberBand",
            _ => "platform",
        };
        parts.push(format!("behavior: '{b}'"));
    }
    if let Some(c) = lit("rubberBandCoefficient") {
        parts.push(format!("rubberBandCoefficient: {}", num(c)));
    }
    if !parts.is_empty() {
        out.push(("dragBounds".to_string(), format!("{{{{ {} }}}}", parts.join(", "))));
    }
    for (key, attr) in [("snapPointsX", "snapPointsX"), ("snapPointsY", "snapPointsY")] {
        let Some(code) = args.get(key).map(|v| v.to_string()) else { continue };
        let inner = code.trim().trim_start_matches("const").trim();
        let Some(inner) = inner.strip_prefix('[').and_then(|r| r.strip_suffix(']')) else {
            continue;
        };
        let points: Option<Vec<f64>> = inner
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| p.parse::<f64>().ok())
            .collect();
        if let Some(points) = points.filter(|p| !p.is_empty()) {
            let list: Vec<String> = points.into_iter().map(num).collect();
            out.push((attr.to_string(), format!("{{[{}]}}", list.join(", "))));
        }
    }
    if let Some(k) = args.get("snapIndexKey").map(|v| v.to_string()) {
        let k = k.trim().trim_matches(|c| c == '\'' || c == '"');
        if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            out.push(("snapIndexKey".to_string(), format!("\"{k}\"")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::scale_target;

    #[test]
    fn reads_the_scaled_state_and_its_clamp() {
        assert_eq!(
            scale_target("(d) => setState(() => _scale = (_base * d.scale).clamp(0.5, 4.0))"),
            Some(("_scale".to_string(), Some(0.5), Some(4.0)))
        );
        assert_eq!(
            scale_target("(details) { setState(() { zoom = details.scale; }); }"),
            Some(("zoom".to_string(), None, None))
        );
        assert_eq!(scale_target("(d) => print(d.focalPoint)"), None);
    }

    const SRC: &str = r#"
import 'package:aether_flutter/gestures.dart';
import 'package:flutter/material.dart';

class PhotoScreen extends StatefulWidget {
  const PhotoScreen({super.key});
  @override
  State<PhotoScreen> createState() => _PhotoScreenState();
}

class _PhotoScreenState extends State<PhotoScreen> {
  double scale = 1.0;
  double offsetX = 0.0;
  int page = 0;

  @override
  Widget build(BuildContext context) {
    return DragPhysics(
      minX: -600,
      maxX: 0,
      behavior: BoundsBehavior.rubberBand,
      snapPointsX: const [0, -300, -600],
      snapIndexKey: 'page',
      child: GestureDetector(
        onPanUpdate: (d) => setState(() => offsetX += d.delta.dx),
        onScaleUpdate: (d) => setState(() => scale = d.scale.clamp(0.5, 4.0)),
        child: Text('Page $page'),
      ),
    );
  }
}
"#;

    #[test]
    fn drag_physics_and_scale_lower_to_gesture_config() {
        use layout_rust_proto::{BoundsBehavior, UINodeView, UIScreen};
        use protobuf::Parse;
        use std::path::Path;
        let opts = crate::DartCompileOptions::default();
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let tsx = crate::transpile_dart_str_to_tsx(SRC, Path::new("photo.dart"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("onPinch"), "{tsx}");
        assert!(tsx.contains("snapPointsX={[0, -300, -600]}"), "{tsx}");
        let bytes = crate::compile_dart_str(SRC, Path::new("photo.dart"), &opts, &mut sink)
            .expect("compiles");
        let screen = UIScreen::parse(&bytes).expect("parses");
        fn find(n: UINodeView<'_>) -> Option<UINodeView<'_>> {
            if n.has_gesture() && !n.gesture().scale_key().is_empty() {
                return Some(n);
            }
            n.children().iter().find_map(find)
        }
        let g = find(screen.root()).expect("a node with gestures").gesture();
        assert_eq!(g.scale_key(), "scale");
        assert_eq!(g.drag_x_key(), "offsetX");
        assert_eq!((g.min_scale(), g.max_scale()), (0.5, 4.0));
        assert_eq!(g.bounds().behavior(), BoundsBehavior::RubberBand);
        assert_eq!(g.snap_points_x().len(), 3);
        assert_eq!(g.snap_index_key(), "page");
    }
}
