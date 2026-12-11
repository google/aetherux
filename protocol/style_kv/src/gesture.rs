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

//! Gesture attributes (STATE_SEMANTICS.md §31) as authored in TSX: `dragBounds`,
//! `snapPointsX` / `snapPointsY`, `releaseSpring`, `minScale` / `maxScale`, `minRotation` /
//! `maxRotation`, `transformBehavior`, and the state keys `scaleKey`, `rotationKey`,
//! `snapIndexKey`. Object and array values arrive as JSON.

use crate::transition::{parse_timing, set_spring, SpringDecl, Timing};
use crate::StyleKvOutcome;
use layout_rust_proto::{BoundsBehavior, GestureConfigMut};

/// What `dragBounds` accepts, for diagnostics.
pub const DRAG_BOUNDS_ACCEPTS: &str = "an object of literal numbers `{ minX, maxX, minY, maxY }`, \
     optionally with `behavior: 'clamp' | 'rubberBand' | 'platform'` and `rubberBandCoefficient`";
/// What `snapPointsX` / `snapPointsY` accept.
pub const SNAP_POINTS_ACCEPTS: &str = "an array of literal numbers (dp), e.g. `[0, -300, -600]`, \
     or of percentages of the node's size, e.g. `['0%', '-50%', '-100%']` (not mixed)";
/// What `releaseSpring` accepts.
pub const RELEASE_SPRING_ACCEPTS: &str =
    "`spring`, `spring(snappy | bouncy | gentle)`, or `spring(stiffness, dampingRatio[, mass])`";
/// What `minScale` / `maxScale` accept.
pub const SCALE_ACCEPTS: &str = "a positive literal number";
/// What `minRotation` / `maxRotation` accept.
pub const ROTATION_ACCEPTS: &str = "a literal number of degrees";
/// What `transformBehavior` accepts.
pub const TRANSFORM_BEHAVIOR_ACCEPTS: &str = "`'clamp'`, `'rubberBand'`, or `'platform'`";

/// `dragBounds` as authored.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoundsDecl {
    pub min_x: Option<f32>,
    pub max_x: Option<f32>,
    pub min_y: Option<f32>,
    pub max_y: Option<f32>,
    /// `BoundsBehavior` wire number.
    pub behavior: i32,
    pub coefficient: Option<f32>,
}

/// A `BoundsBehavior` by name.
pub fn behavior_named(name: &str) -> Option<i32> {
    Some(match name.trim().to_ascii_lowercase().replace(['-', '_'], "").as_str() {
        "platform" | "platformdefault" | "auto" | "default" => 1,
        "clamp" => 2,
        "rubberband" => 3,
        _ => return None,
    })
}

fn finite(v: &serde_json::Value) -> Option<f32> {
    v.as_f64().filter(|f| f.is_finite()).map(|f| f as f32)
}

/// Parses `dragBounds`. Unknown keys and non-numeric limits are errors.
pub fn parse_drag_bounds(json: &str) -> Result<BoundsDecl, ()> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| ())?;
    let obj = v.as_object().ok_or(())?;
    let mut out = BoundsDecl::default();
    for (k, v) in obj {
        match k.as_str() {
            "minX" | "min_x" | "left" => out.min_x = Some(finite(v).ok_or(())?),
            "maxX" | "max_x" | "right" => out.max_x = Some(finite(v).ok_or(())?),
            "minY" | "min_y" | "top" => out.min_y = Some(finite(v).ok_or(())?),
            "maxY" | "max_y" | "bottom" => out.max_y = Some(finite(v).ok_or(())?),
            "behavior" => out.behavior = behavior_named(v.as_str().ok_or(())?).ok_or(())?,
            "rubberBandCoefficient" | "rubber_band_coefficient" => {
                out.coefficient = Some(finite(v).filter(|c| *c > 0.0).ok_or(())?)
            }
            _ => return Err(()),
        }
    }
    for (lo, hi) in [(out.min_x, out.max_x), (out.min_y, out.max_y)] {
        if let (Some(lo), Some(hi)) = (lo, hi) {
            if lo > hi {
                return Err(());
            }
        }
    }
    Ok(out)
}

/// Writes `b` as `GestureConfig.bounds`.
pub fn apply_drag_bounds(g: &mut GestureConfigMut<'_>, b: &BoundsDecl) {
    let mut m = g.bounds_mut();
    if let Some(v) = b.min_x {
        m.set_min_x(v);
    }
    if let Some(v) = b.max_x {
        m.set_max_x(v);
    }
    if let Some(v) = b.min_y {
        m.set_min_y(v);
    }
    if let Some(v) = b.max_y {
        m.set_max_y(v);
    }
    m.set_behavior(BoundsBehavior::from(b.behavior));
    if let Some(c) = b.coefficient {
        m.set_rubber_band_coefficient(c);
    }
}

/// Snap points as authored: dp, or fractions of the node's size along the axis.
#[derive(Clone, Debug, PartialEq)]
pub enum SnapPoints {
    /// `[0, -300]`: logical dp (`snap_points_x` / `snap_points_y`).
    Dp(Vec<f32>),
    /// `['0%', '-50%']`: fractions of the laid-out size (`snap_fractions_x` / `_y`).
    Fractions(Vec<f32>),
}

/// A `'50%'` / `'-12.5%'` string as a fraction (`0.5`, `-0.125`).
fn percent(v: &serde_json::Value) -> Option<f32> {
    let n: f64 = v.as_str()?.trim().strip_suffix('%')?.trim().parse().ok()?;
    n.is_finite().then(|| (n / 100.0) as f32)
}

/// Parses `snapPointsX` / `snapPointsY`: a non-empty array of finite numbers (dp), or of
/// percentage strings (fractions of the node's size). Mixing the two is rejected.
pub fn parse_snap_points(json: &str) -> Result<SnapPoints, ()> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| ())?;
    let arr = v.as_array().filter(|a| !a.is_empty()).ok_or(())?;
    if arr.iter().all(|v| v.is_string()) {
        let fractions = arr.iter().map(|v| percent(v).ok_or(())).collect::<Result<_, _>>();
        return fractions.map(SnapPoints::Fractions);
    }
    arr.iter().map(|v| finite(v).ok_or(())).collect::<Result<_, _>>().map(SnapPoints::Dp)
}

/// Parses `releaseSpring`: a spring timing (`spring(bouncy)`), or a bare preset name (`bouncy`).
pub fn parse_release_spring(value: &str) -> Result<SpringDecl, ()> {
    if let Some(Timing::Spring(d)) = parse_timing(value) {
        return Ok(d);
    }
    SpringDecl::preset_named(value).filter(|_| !value.trim().is_empty()).ok_or(())
}

/// Whether `name` is a gesture attribute [`apply_gesture_attr`] owns.
pub fn is_gesture_attr(name: &str) -> bool {
    matches!(
        name,
        "dragBounds"
            | "snapPointsX"
            | "snapPointsY"
            | "releaseSpring"
            | "minScale"
            | "maxScale"
            | "minRotation"
            | "maxRotation"
            | "transformBehavior"
            | "scaleKey"
            | "scale_key"
            | "rotationKey"
            | "rotation_key"
            | "snapIndexKey"
            | "snap_index_key"
    )
}

/// Applies the gesture attribute `name` = `value` to `g`. `None` when `name` is not one of the
/// attributes this module owns.
pub fn apply_gesture_attr(
    g: &mut GestureConfigMut<'_>,
    name: &str,
    value: &str,
) -> Option<StyleKvOutcome> {
    let rejected = |accepts: &'static str| StyleKvOutcome::Rejected { accepts };
    Some(match name {
        "dragBounds" => match parse_drag_bounds(value) {
            Ok(b) => {
                apply_drag_bounds(g, &b);
                StyleKvOutcome::Typed
            }
            Err(()) => rejected(DRAG_BOUNDS_ACCEPTS),
        },
        "snapPointsX" | "snapPointsY" => match parse_snap_points(value) {
            Ok(points) => {
                let x = name == "snapPointsX";
                // The other list is cleared so a re-applied attribute replaces, never merges.
                let (values, fractions) = match points {
                    SnapPoints::Dp(v) => (v, false),
                    SnapPoints::Fractions(v) => (v, true),
                };
                for clear_fractions in [false, true] {
                    let mut list = match (x, clear_fractions) {
                        (true, false) => g.snap_points_x_mut(),
                        (true, true) => g.snap_fractions_x_mut(),
                        (false, false) => g.snap_points_y_mut(),
                        (false, true) => g.snap_fractions_y_mut(),
                    };
                    list.clear();
                    if clear_fractions == fractions {
                        for p in &values {
                            list.push(*p);
                        }
                    }
                }
                StyleKvOutcome::Typed
            }
            Err(()) => rejected(SNAP_POINTS_ACCEPTS),
        },
        "releaseSpring" => match parse_release_spring(value) {
            Ok(d) => {
                set_spring(g.release_spring_mut(), &d);
                StyleKvOutcome::Typed
            }
            Err(()) => rejected(RELEASE_SPRING_ACCEPTS),
        },
        "minScale" | "maxScale" => match value.trim().parse::<f32>() {
            Ok(s) if s.is_finite() && s > 0.0 => {
                if name == "minScale" {
                    g.set_min_scale(s);
                } else {
                    g.set_max_scale(s);
                }
                StyleKvOutcome::Typed
            }
            _ => rejected(SCALE_ACCEPTS),
        },
        "minRotation" | "maxRotation" => match value.trim().parse::<f32>() {
            Ok(d) if d.is_finite() => {
                if name == "minRotation" {
                    g.set_min_rotation(d);
                } else {
                    g.set_max_rotation(d);
                }
                StyleKvOutcome::Typed
            }
            _ => rejected(ROTATION_ACCEPTS),
        },
        "transformBehavior" => match behavior_named(value) {
            Some(code) => {
                g.set_transform_behavior(BoundsBehavior::from(code));
                StyleKvOutcome::Typed
            }
            None => rejected(TRANSFORM_BEHAVIOR_ACCEPTS),
        },
        "scaleKey" | "scale_key" => {
            g.set_scale_key(value);
            StyleKvOutcome::Typed
        }
        "rotationKey" | "rotation_key" => {
            g.set_rotation_key(value);
            StyleKvOutcome::Typed
        }
        "snapIndexKey" | "snap_index_key" => {
            g.set_snap_index_key(value);
            StyleKvOutcome::Typed
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_rust_proto::{GestureConfig, SpringPreset};

    #[test]
    fn bounds_parse_and_apply() {
        let b =
            parse_drag_bounds(r#"{"minX": -600, "maxX": 0, "behavior": "rubberBand"}"#).unwrap();
        assert_eq!(b.min_x, Some(-600.0));
        assert_eq!(b.behavior, 3);
        let mut g = GestureConfig::new();
        apply_drag_bounds(&mut g.as_mut(), &b);
        assert!(g.bounds().has_min_x() && !g.bounds().has_min_y());
        assert_eq!(g.bounds().behavior(), BoundsBehavior::RubberBand);
        assert!(parse_drag_bounds(r#"{"minX": 10, "maxX": 0}"#).is_err());
        assert!(parse_drag_bounds(r#"{"width": 10}"#).is_err());
        assert!(parse_drag_bounds(r#"{"behavior": "bouncy"}"#).is_err());
    }

    #[test]
    fn attrs_apply() {
        let mut g = GestureConfig::new();
        let mut m = g.as_mut();
        assert_eq!(
            apply_gesture_attr(&mut m, "snapPointsX", "[0, -300, -600]"),
            Some(StyleKvOutcome::Typed)
        );
        assert_eq!(
            apply_gesture_attr(&mut m, "releaseSpring", "spring(bouncy)"),
            Some(StyleKvOutcome::Typed)
        );
        assert_eq!(apply_gesture_attr(&mut m, "maxScale", "4"), Some(StyleKvOutcome::Typed));
        assert_eq!(apply_gesture_attr(&mut m, "maxRotation", "45"), Some(StyleKvOutcome::Typed));
        assert_eq!(
            apply_gesture_attr(&mut m, "transformBehavior", "clamp"),
            Some(StyleKvOutcome::Typed)
        );
        assert!(matches!(
            apply_gesture_attr(&mut m, "transformBehavior", "wobbly"),
            Some(StyleKvOutcome::Rejected { .. })
        ));
        assert!(matches!(
            apply_gesture_attr(&mut m, "snapPointsY", "[]"),
            Some(StyleKvOutcome::Rejected { .. })
        ));
        assert!(matches!(
            apply_gesture_attr(&mut m, "releaseSpring", "ease-out"),
            Some(StyleKvOutcome::Rejected { .. })
        ));
        assert_eq!(
            apply_gesture_attr(&mut m, "snapPointsY", "[\"0%\", \"-50%\", \"-100%\"]"),
            Some(StyleKvOutcome::Typed)
        );
        assert!(matches!(
            apply_gesture_attr(&mut m, "snapPointsY", "[0, \"50%\"]"),
            Some(StyleKvOutcome::Rejected { .. })
        ));
        assert!(matches!(
            apply_gesture_attr(&mut m, "snapPointsY", "[\"half\"]"),
            Some(StyleKvOutcome::Rejected { .. })
        ));
        // dp -> percent -> dp on one axis replaces each time.
        assert_eq!(apply_gesture_attr(&mut m, "snapPointsX", "[\"0%\", \"100%\"]"), Some(StyleKvOutcome::Typed));
        assert_eq!(apply_gesture_attr(&mut m, "snapPointsX", "[0, -300, -600]"), Some(StyleKvOutcome::Typed));
        assert_eq!(apply_gesture_attr(&mut m, "onTap", "x"), None);
        assert_eq!(g.snap_points_x().len(), 3);
        assert!(g.snap_fractions_x().is_empty());
        assert!(g.snap_points_y().is_empty());
        assert_eq!(g.snap_fractions_y().iter().collect::<Vec<_>>(), vec![0.0, -0.5, -1.0]);
        assert_eq!(g.release_spring().preset(), SpringPreset::Bouncy);
        assert_eq!(g.max_scale(), 4.0);
        assert_eq!(parse_release_spring("snappy").unwrap().preset, 2);
    }
}
