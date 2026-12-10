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
    member_target(cb, "scale").map(|(state, lo, hi, _)| (state, lo, hi))
}

/// The state an `onScaleUpdate` callback assigns from the gesture's rotation (§31.4): `(state,
/// min, max, radians)`, the limits in degrees. Flutter's `details.rotation` is radians; the
/// rotation key holds degrees, so a state assigned the radians (`_angle = d.rotation`) is backed by
/// a degrees key it is derived from, while one assigned degrees (`d.rotation * 180 / pi`) is the
/// key itself.
pub fn rotation_target(cb: &str) -> Option<(String, Option<f64>, Option<f64>, bool)> {
    let (state, lo, hi, tail) = member_target(cb, "rotation")?;
    let assigned = tail.split([';', ')', '}']).next().unwrap_or("");
    let radians = !assigned.contains("180");
    let deg = |v: f64| if radians { v.to_degrees() } else { v };
    Some((state, lo.map(deg), hi.map(deg), radians))
}

/// The degrees state key a radians rotation state `name` derives from.
pub fn degrees_key(name: &str) -> String {
    format!("{name}Deg")
}

/// The setter of [`degrees_key`].
pub fn degrees_setter(key: &str) -> String {
    let mut c = key.chars();
    match c.next() {
        Some(f) => format!("set{}{}", f.to_uppercase(), c.as_str()),
        None => "set".to_string(),
    }
}

/// Every `onScaleUpdate:` callback in `source` (a `build` body).
pub fn scale_update_callbacks(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = source[from..].find("onScaleUpdate:") {
        let start = from + i + "onScaleUpdate:".len();
        let mut depth = 0i32;
        let mut end = source.len();
        for (j, c) in source[start..].char_indices() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => {
                    end = start + j;
                    break;
                }
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    end = start + j;
                    break;
                }
                _ => {}
            }
        }
        out.push(source[start..end].trim().to_string());
        from = end;
    }
    out
}

/// `(state, min, max, text after the read)` of the state a callback assigns from its parameter's
/// `member` (`d.scale`, `d.rotation`).
fn member_target(cb: &str, member: &str) -> Option<(String, Option<f64>, Option<f64>, String)> {
    let t = cb.trim();
    let rest = t.strip_prefix('(')?;
    let close = rest.find(')')?;
    let param = rest[..close].trim();
    if param.is_empty() || !param.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let needle = format!("{param}.{member}");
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
    Some((ident, lo, hi, after.to_string()))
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
    for key in ["minRotation", "maxRotation"] {
        if let Some(v) = lit(key) {
            out.push((key.to_string(), format!("{{{}}}", num(v))));
        }
    }
    if let Some(b) = args.get("transformBehavior").map(|v| v.to_string()) {
        let b = match b.trim().rsplit('.').next().unwrap_or("") {
            "clamp" => "clamp",
            "rubberBand" => "rubberBand",
            _ => "platform",
        };
        out.push(("transformBehavior".to_string(), format!("\"{b}\"")));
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
    use super::{rotation_target, scale_target, scale_update_callbacks};

    #[test]
    fn reads_the_rotated_state_in_radians_or_degrees() {
        assert_eq!(
            rotation_target("(d) => setState(() => _angle = d.rotation)"),
            Some(("_angle".to_string(), None, None, true))
        );
        assert_eq!(
            rotation_target("(d) => setState(() => deg = d.rotation * 180 / pi)"),
            Some(("deg".to_string(), None, None, false))
        );
        let (_, lo, hi, radians) =
            rotation_target("(d) => setState(() => _a = d.rotation.clamp(-0.5, 0.5))").unwrap();
        assert!(radians);
        assert!((lo.unwrap() + 28.6479).abs() < 1e-3 && (hi.unwrap() - 28.6479).abs() < 1e-3);
        assert_eq!(
            scale_update_callbacks("GestureDetector(onScaleUpdate: (d) => f(d, 1), child: x)"),
            vec!["(d) => f(d, 1)".to_string()]
        );
    }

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

    /// A rotation screen whose `extra` is spliced into the state class.
    fn rotation_src(extra: &str) -> String {
        format!(
            r#"
import 'package:flutter/material.dart';

class Dial extends StatefulWidget {{
  const Dial({{super.key}});
  @override
  State<Dial> createState() => _DialState();
}}

class _DialState extends State<Dial> {{
  double _angle = 0.0;
{extra}
  @override
  Widget build(BuildContext context) {{
    return GestureDetector(
      onScaleUpdate: (d) => setState(() => _angle = d.rotation),
      child: Transform.rotate(angle: _angle, child: const Text('Dial')),
    );
  }}
}}
"#
        )
    }

    fn ae1107(src: &str) -> Vec<String> {
        let opts = crate::DartCompileOptions::default();
        let mut sink = crate::diag::DartDiagnosticSink::new();
        let _ = crate::compile_dart_str(src, std::path::Path::new("dial.dart"), &opts, &mut sink);
        sink.diagnostics()
            .iter()
            .filter(|d| d.code == "AE1107")
            .map(|d| d.message.clone())
            .collect()
    }

    #[test]
    fn a_radians_rotation_written_elsewhere_is_ae1107() {
        for extra in [
            "  void reset() => setState(() => _angle = 0);",
            "  void spin() { setState(() { _angle += 0.5; }); }",
            "  void nudge() => setState(() => this._angle -= 0.1);",
            "  @override\n  void initState() { super.initState(); _angle = 1.0; }",
        ] {
            let got = ae1107(&rotation_src(extra));
            assert_eq!(got.len(), 1, "{extra}: {got:?}");
            assert!(got[0].contains("'_angle'"), "{}", got[0]);
        }
    }

    #[test]
    fn reading_a_radians_rotation_or_writing_degrees_is_not_ae1107() {
        for extra in [
            "",
            "  bool get tilted => _angle == 0 || _angle >= 1;",
            "  double _angleBase = 0;\n  void keep() => setState(() => _angleBase = _angle);",
        ] {
            assert!(ae1107(&rotation_src(extra)).is_empty(), "{extra}");
        }
        // A degrees rotation (`* 180 / pi`) is the key itself: any write is fine.
        let degrees = rotation_src("  void reset() => setState(() => _angle = 0);")
            .replace("_angle = d.rotation", "_angle = d.rotation * 180 / pi");
        assert!(ae1107(&degrees).is_empty());
    }
}
