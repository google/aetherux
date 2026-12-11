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

//! Scroll transitions (STATE_SEMANTICS.md §13): `scrollTransition={{ opacity: 0.3, scale: 0.75 }}`
//! applies the effect at both edges of the enclosing scroll view's viewport;
//! `{{ leading: {...}, trailing: {...} }}` sets each edge (top-level properties apply to both
//! and an edge's own win). Properties: `opacity` [0, 1], `scale` (>= 0), `offsetX` / `offsetY`
//! (dp) and `rotation` (degrees). Anything else is `AE1109`.

use super::*;

/// One edge's effect: opacity, scale, offset x, offset y, rotation.
pub(crate) type TransitionEdge = [Option<f32>; 5];

const PROPS: [&str; 5] = ["opacity", "scale", "offsetX", "offsetY", "rotation"];

/// Reads one property object into `edge`, or the problem.
fn read_props(
    obj: &serde_json::Map<String, serde_json::Value>,
    edge: &mut TransitionEdge,
    allow_edges: bool,
) -> Result<(), String> {
    for (k, v) in obj {
        if allow_edges && (k == "leading" || k == "trailing") {
            continue;
        }
        let Some(i) = PROPS.iter().position(|p| p == k) else {
            return Err(format!("`{k}` is not a scroll transition property"));
        };
        let n = match v {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
        .filter(|n| n.is_finite())
        .ok_or_else(|| format!("`{k}` must be a number"))?;
        let n = n as f32;
        if k == "opacity" && !(0.0..=1.0).contains(&n) {
            return Err(format!("`opacity` must be in [0, 1], not {n}"));
        }
        if k == "scale" && n < 0.0 {
            return Err(format!("`scale` must not be negative, not {n}"));
        }
        edge[i] = Some(n);
    }
    Ok(())
}

/// The `(leading, trailing)` effects a `scrollTransition` value (as JSON) describes.
pub(crate) fn parse_scroll_transition(
    v: &serde_json::Value,
) -> Result<(TransitionEdge, TransitionEdge), String> {
    let serde_json::Value::Object(obj) = v else {
        return Err("it must be an object literal".to_string());
    };
    let mut both: TransitionEdge = [None; 5];
    read_props(obj, &mut both, true)?;
    let (mut leading, mut trailing) = (both, both);
    for (name, edge) in [("leading", &mut leading), ("trailing", &mut trailing)] {
        match obj.get(name) {
            None => {}
            Some(serde_json::Value::Object(o)) => read_props(o, edge, false)?,
            Some(_) => return Err(format!("`{name}` must be an object of properties")),
        }
    }
    if leading.iter().chain(trailing.iter()).all(Option::is_none) {
        return Err("it sets no property".to_string());
    }
    Ok((leading, trailing))
}

/// Writes `(leading, trailing)` into `node.scroll_transition`.
pub(crate) fn write_scroll_transition(
    node: &mut UINodeMut<'_>,
    leading: &TransitionEdge,
    trailing: &TransitionEdge,
) {
    fn put(mut out: layout_rust_proto::ScrollTransitionEffectMut<'_>, edge: &TransitionEdge) {
        if let Some(v) = edge[0] {
            out.set_opacity(v);
        }
        if let Some(v) = edge[1] {
            out.set_scale(v);
        }
        if let Some(v) = edge[2] {
            out.set_offset_x(v);
        }
        if let Some(v) = edge[3] {
            out.set_offset_y(v);
        }
        if let Some(v) = edge[4] {
            out.set_rotation_deg(v);
        }
    }
    let mut st = node.scroll_transition_mut();
    put(st.leading_mut(), leading);
    put(st.trailing_mut(), trailing);
}

impl<'a> Lowerer<'a> {
    /// `scrollTransition={{...}}` as `node.scroll_transition`, or `AE1109`.
    pub(super) fn apply_scroll_transition_attr(
        &mut self,
        node: &mut UINodeMut<'_>,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
        span_start: u32,
    ) {
        let json = match val_opt {
            Some(JSXAttributeValue::ExpressionContainer(c)) => c
                .expression
                .as_expression()
                .and_then(|e| self.extract_static_expr_value(e))
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()),
            _ => None,
        };
        let parsed = json
            .ok_or_else(|| "it must be a literal object of numbers".to_string())
            .and_then(|v| parse_scroll_transition(&v));
        match parsed {
            Ok((leading, trailing)) => write_scroll_transition(node, &leading, &trailing),
            Err(problem) => {
                let file = self.walk.file_path.display().to_string();
                let source = self.resolve_source_span(span_start as usize, 0);
                self.sink.push(
                    AetherDiagnostic::error_code(
                        DiagnosticCode::ScrollTransitionInvalid,
                        &format!("This `scrollTransition` is dropped: {problem}."),
                        &*file,
                    )
                    .with_span(source)
                    .with_explanation(
                        "A scroll transition is a paint-only effect at the edges of the enclosing scroll view's viewport (STATE_SEMANTICS.md §13): opacity, scale, offsetX, offsetY (dp) and rotation (degrees), for both edges or per `leading` / `trailing` edge.",
                    )
                    .with_suggested_fix(
                        "Write `scrollTransition={{ opacity: 0.3, scale: 0.75 }}` or `scrollTransition={{ leading: { offsetY: -20 }, trailing: { offsetY: 20 } }}`.",
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_scroll_transition;

    #[test]
    fn parses_both_edges_and_per_edge_overrides() {
        let v = serde_json::json!({ "opacity": 0.3, "trailing": { "offsetY": 20 } });
        let (l, t) = parse_scroll_transition(&v).unwrap();
        assert_eq!(l, [Some(0.3), None, None, None, None]);
        assert_eq!(t, [Some(0.3), None, None, Some(20.0), None]);
    }

    #[test]
    fn rejects_unknown_properties_and_bad_values() {
        for bad in [
            serde_json::json!({ "blur": 3 }),
            serde_json::json!({ "opacity": 2 }),
            serde_json::json!({ "scale": -1 }),
            serde_json::json!({ "leading": 3 }),
            serde_json::json!({ "opacity": "half" }),
            serde_json::json!({}),
            serde_json::json!(0.5),
        ] {
            assert!(parse_scroll_transition(&bad).is_err(), "{bad}");
        }
    }
}
