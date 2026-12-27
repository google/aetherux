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

//! The `ae-gesture` attribute (STATE_SEMANTICS.md §31): a node's gesture physics as compact
//! JSON for the web runtime's gesture plugin. The release spring is resolved for both platform
//! families here, as for spring transitions (§30.4), so the runtime picks the page's family
//! without a preset table of its own.

use aether_common::spring::{self, PlatformFamily, SpringParams};
use layout_rust_proto::GestureConfigView;
use serde_json::{json, Map, Value};

fn spring_json(p: SpringParams) -> Value {
    json!([p.stiffness, p.damping_ratio, p.mass, p.rest_threshold])
}

/// Whether `g` sets anything beyond the plain drag keys.
pub(crate) fn has_physics(g: &GestureConfigView<'_>) -> bool {
    g.has_bounds()
        || !g.snap_points_x().is_empty()
        || !g.snap_points_y().is_empty()
        || !g.snap_fractions_x().is_empty()
        || !g.snap_fractions_y().is_empty()
        || !g.scale_key().is_empty()
        || !g.rotation_key().is_empty()
        || !g.snap_index_key().is_empty()
}

/// The `ae-gesture` JSON of `g`, `None` when it has neither physics nor an axis constraint.
/// Keys: `ax` (`"x"` / `"y"` drag axis), `sk` scale key, `rk` rotation key, `ik` snap-index key,
/// `bx` / `by` `[min, max]` (null = open), `bb` bounds behavior, `bc` rubber-band coefficient,
/// `sx` / `sy` snap points (dp), `fx` / `fy` snap points as fractions of the element's size,
/// `ms` `[min, max]` scale, `mr` `[min, max]` rotation, `tb` transform behavior,
/// `sp` `{material, apple}` release springs as `[k, ζ, m, rest]`.
pub(crate) fn gesture_json(g: &GestureConfigView<'_>) -> Option<String> {
    let physics = has_physics(g);
    let axis = match g.drag_axis() {
        layout_rust_proto::DragAxis::Horizontal => Some("x"),
        layout_rust_proto::DragAxis::Vertical => Some("y"),
        _ => None,
    };
    if !physics && axis.is_none() {
        return None;
    }
    let mut m = Map::new();
    if let Some(ax) = axis {
        m.insert("ax".into(), Value::String(ax.into()));
    }
    if !physics {
        return Some(Value::Object(m).to_string());
    }
    let text = |s: &protobuf::ProtoStr| s.to_str().unwrap_or("").to_string();
    if !g.scale_key().is_empty() {
        m.insert("sk".into(), Value::String(text(g.scale_key())));
    }
    if !g.rotation_key().is_empty() {
        m.insert("rk".into(), Value::String(text(g.rotation_key())));
    }
    if !g.snap_index_key().is_empty() {
        m.insert("ik".into(), Value::String(text(g.snap_index_key())));
    }
    let opt = |has: bool, v: f32| if has { json!(v) } else { Value::Null };
    if g.has_bounds() {
        let b = g.bounds();
        m.insert(
            "bx".into(),
            json!([opt(b.has_min_x(), b.min_x()), opt(b.has_max_x(), b.max_x())]),
        );
        m.insert(
            "by".into(),
            json!([opt(b.has_min_y(), b.min_y()), opt(b.has_max_y(), b.max_y())]),
        );
        m.insert("bb".into(), json!(i32::from(b.behavior())));
        if b.has_rubber_band_coefficient() {
            m.insert("bc".into(), json!(b.rubber_band_coefficient()));
        }
    }
    let points = |r: protobuf::RepeatedView<'_, f32>| Value::from(r.iter().collect::<Vec<f32>>());
    if !g.snap_points_x().is_empty() {
        m.insert("sx".into(), points(g.snap_points_x()));
    }
    if !g.snap_points_y().is_empty() {
        m.insert("sy".into(), points(g.snap_points_y()));
    }
    if !g.snap_fractions_x().is_empty() {
        m.insert("fx".into(), points(g.snap_fractions_x()));
    }
    if !g.snap_fractions_y().is_empty() {
        m.insert("fy".into(), points(g.snap_fractions_y()));
    }
    if g.has_min_scale() || g.has_max_scale() {
        m.insert(
            "ms".into(),
            json!([opt(g.has_min_scale(), g.min_scale()), opt(g.has_max_scale(), g.max_scale())]),
        );
    }
    if g.has_min_rotation() || g.has_max_rotation() {
        m.insert(
            "mr".into(),
            json!([
                opt(g.has_min_rotation(), g.min_rotation()),
                opt(g.has_max_rotation(), g.max_rotation())
            ]),
        );
    }
    let tb = i32::from(g.transform_behavior());
    if tb != 0 {
        m.insert("tb".into(), json!(tb));
    }
    let s = g.release_spring();
    let fopt = |has: bool, v: f32| has.then_some(f64::from(v));
    let mut preset = i32::from(s.preset());
    if !spring::is_active(
        preset,
        fopt(s.has_stiffness(), s.stiffness()),
        fopt(s.has_damping_ratio(), s.damping_ratio()),
    ) {
        preset = spring::preset::PLATFORM_DEFAULT;
    }
    let resolve = |family| {
        spring::resolve(
            preset,
            fopt(s.has_stiffness(), s.stiffness()),
            fopt(s.has_damping_ratio(), s.damping_ratio()),
            fopt(s.has_mass(), s.mass()),
            fopt(s.has_rest_threshold(), s.rest_threshold()),
            false,
            family,
        )
    };
    if let (Some(material), Some(apple)) =
        (resolve(PlatformFamily::Material), resolve(PlatformFamily::Apple))
    {
        m.insert(
            "sp".into(),
            json!({ "material": spring_json(material), "apple": spring_json(apple) }),
        );
    }
    Some(Value::Object(m).to_string())
}

#[cfg(test)]
mod tests {
    use super::gesture_json;
    use layout_rust_proto::{BoundsBehavior, GestureConfig, SpringPreset};

    #[test]
    fn plain_drag_keys_emit_nothing() {
        let mut g = GestureConfig::new();
        g.set_drag_x_key("x");
        assert_eq!(gesture_json(&g.as_view()), None);
    }

    #[test]
    fn drag_axis_only_emits_compact_axis_json_without_spring_bloat() {
        let mut g = GestureConfig::new();
        g.set_drag_axis(layout_rust_proto::DragAxis::Horizontal);
        let json = gesture_json(&g.as_view()).expect("axis");
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert_eq!(v, serde_json::json!({ "ax": "x" }));

        let mut gv = GestureConfig::new();
        gv.set_drag_axis(layout_rust_proto::DragAxis::Vertical);
        let vjson = gesture_json(&gv.as_view()).expect("vaxis");
        let vv: serde_json::Value = serde_json::from_str(&vjson).expect("json");
        assert_eq!(vv, serde_json::json!({ "ax": "y" }));
    }

    #[test]
    fn physics_lowers_to_compact_json_with_both_spring_families() {
        let mut g = GestureConfig::new();
        g.set_drag_x_key("x");
        g.set_snap_index_key("page");
        g.set_scale_key("s");
        g.set_max_scale(4.0);
        g.snap_points_x_mut().push(0.0);
        g.snap_points_x_mut().push(-300.0);
        g.bounds_mut().set_min_x(-300.0);
        g.bounds_mut().set_max_x(0.0);
        g.bounds_mut().set_behavior(BoundsBehavior::RubberBand);
        g.release_spring_mut().set_preset(SpringPreset::Snappy);
        g.set_max_rotation(45.0);
        g.set_transform_behavior(BoundsBehavior::Clamp);
        let json = gesture_json(&g.as_view()).expect("physics");
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert_eq!(v["ik"], "page");
        assert_eq!(v["sk"], "s");
        assert_eq!(v["bx"], serde_json::json!([-300.0, 0.0]));
        assert_eq!(v["by"], serde_json::json!([null, null]));
        assert_eq!(v["bb"], 3);
        assert_eq!(v["sx"], serde_json::json!([0.0, -300.0]));
        assert_eq!(v["ms"], serde_json::json!([null, 4.0]));
        assert_eq!(v["mr"], serde_json::json!([null, 45.0]));
        assert_eq!(v["tb"], 2);
        // Snappy: Material k 1400, Apple `.snappy` ζ 0.85.
        assert_eq!(v["sp"]["material"][0], 1400.0);
        assert_eq!(v["sp"]["apple"][1], 0.85);
    }

    #[test]
    fn snap_fractions_alone_are_physics() {
        let mut g = GestureConfig::new();
        g.set_drag_y_key("y");
        g.snap_fractions_y_mut().push(0.0);
        g.snap_fractions_y_mut().push(-0.5);
        let json = gesture_json(&g.as_view()).expect("physics");
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        assert_eq!(v["fy"], serde_json::json!([0.0, -0.5]));
        assert!(v.get("fx").is_none() && v.get("sy").is_none());
    }
}
