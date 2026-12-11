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

//! Bottom-sheet detents (STATE_SEMANTICS.md §32).
//!
//! Reference resolution, drag-release detent selection, drag-indicator defaults, and background
//! interaction rules mirrored by Android, iOS, Flutter, and Web and pinned by
//! `conformance/testdata/sheet_detent_vectors.json`.

use crate::gestures::fling_distance;
use crate::spring::PlatformFamily;

/// One authored detent specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DetentSpec {
    Fraction(f64),
    HeightDp(f64),
    FitContent,
}

/// Resolves authored `detents` into logical heights (dp) clamped to `[0, viewport_height]`.
/// Falls back to `peek_fraction` when `detents` is empty (`[peek * vp, vp]` if `0 < peek < 1`,
/// else `[vp]`).
pub fn resolve_detents(
    detents: &[DetentSpec],
    peek_fraction: Option<f64>,
    viewport_height: f64,
    content_height: f64,
) -> Vec<f64> {
    let vp = if viewport_height.is_finite() && viewport_height > 0.0 {
        viewport_height
    } else {
        return Vec::new();
    };
    let content = if content_height.is_finite() && content_height > 0.0 {
        content_height
    } else {
        vp
    };
    if detents.is_empty() {
        if let Some(p) = peek_fraction {
            if p.is_finite() && p > 0.0 && p < 1.0 {
                return vec![p * vp, vp];
            }
        }
        return vec![vp];
    }
    let mut out = Vec::with_capacity(detents.len());
    for d in detents {
        let h = match *d {
            DetentSpec::Fraction(f) if f.is_finite() && f > 0.0 => f.min(1.0) * vp,
            DetentSpec::HeightDp(h) if h.is_finite() && h > 0.0 => h.min(vp),
            DetentSpec::FitContent => content.min(vp),
            _ => continue,
        };
        if h > 0.0 {
            out.push(h);
        }
    }
    if out.is_empty() {
        vec![vp]
    } else {
        out
    }
}

/// Clamps an authored or state-driven detent index to `[0, count - 1]`.
pub fn clamp_detent_index(index: i32, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    if index <= 0 {
        0
    } else {
        (index as usize).min(count - 1)
    }
}

/// Chooses the settled detent index after a vertical drag release at `current_height` with
/// `velocity_y` (dp/s, positive downward). Returns `None` when the sheet should dismiss.
pub fn nearest_detent(
    heights: &[f64],
    current_height: f64,
    velocity_y: f64,
    family: PlatformFamily,
    dismissible: bool,
) -> Option<usize> {
    if heights.is_empty() || !current_height.is_finite() {
        return None;
    }
    // Positive velocity_y is downward, which reduces the sheet's height.
    let projected = current_height - fling_distance(velocity_y, family);
    let min_h = heights.iter().copied().fold(f64::INFINITY, f64::min);
    if dismissible && projected < min_h * 0.5 {
        return None;
    }
    let mut best_idx = 0usize;
    let mut best_dist = f64::INFINITY;
    for (i, &h) in heights.iter().enumerate() {
        let dist = (h - projected).abs();
        // Ties go to the larger detent (later index / taller height).
        if dist < best_dist - 1e-6
            || ((dist - best_dist).abs() <= 1e-6 && h > heights[best_idx])
        {
            best_dist = dist;
            best_idx = i;
        }
    }
    Some(best_idx)
}

/// Whether the drag handle (grabber) is shown (§32): explicit wins; unset shows on 2+ detents on
/// Apple and always on Material.
pub fn show_drag_indicator(explicit: Option<bool>, detent_count: usize, apple: bool) -> bool {
    explicit.unwrap_or(if apple { detent_count >= 2 } else { true })
}

/// Whether content behind the sheet remains interactive at `active_index` (§32).
pub fn allows_background_interaction(
    modal: bool,
    active_index: usize,
    up_to: Option<i32>,
) -> bool {
    if !modal {
        return true;
    }
    match up_to {
        Some(max_idx) if max_idx >= 0 => (active_index as i32) <= max_idx,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vectors() -> serde_json::Value {
        serde_json::from_str(include_str!(env!("SHEET_DETENT_VECTORS_JSON"))).unwrap()
    }

    #[test]
    fn resolve_vectors() {
        let v = vectors();
        for c in v["resolve"].as_array().unwrap() {
            let detents: Vec<DetentSpec> = c["detents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| {
                    if let Some(f) = d.get("fraction").and_then(serde_json::Value::as_f64) {
                        DetentSpec::Fraction(f)
                    } else if let Some(h) = d.get("height_dp").and_then(serde_json::Value::as_f64) {
                        DetentSpec::HeightDp(h)
                    } else {
                        DetentSpec::FitContent
                    }
                })
                .collect();
            let peek = c.get("peek_fraction").and_then(serde_json::Value::as_f64);
            let vp = c["viewport_height"].as_f64().unwrap();
            let content = c["content_height"].as_f64().unwrap();
            let got = resolve_detents(&detents, peek, vp, content);
            let expected: Vec<f64> =
                c["expected"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            assert_eq!(got.len(), expected.len(), "{c}");
            for (a, b) in got.iter().zip(expected.iter()) {
                assert!((a - b).abs() <= 1e-4, "{c}: got {got:?} expected {expected:?}");
            }
        }
    }

    #[test]
    fn nearest_vectors() {
        let v = vectors();
        for c in v["nearest"].as_array().unwrap() {
            let heights: Vec<f64> =
                c["heights"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let cur = c["current_height"].as_f64().unwrap();
            let vel = c["velocity_y"].as_f64().unwrap();
            let family = if c["family"] == "apple" {
                PlatformFamily::Apple
            } else {
                PlatformFamily::Material
            };
            let dismissible = c["dismissible"].as_bool().unwrap();
            let expected = c["expected"].as_u64().map(|x| x as usize);
            assert_eq!(nearest_detent(&heights, cur, vel, family, dismissible), expected, "{c}");
        }
    }

    #[test]
    fn indicator_and_background_vectors() {
        let v = vectors();
        for c in v["drag_indicator"].as_array().unwrap() {
            let explicit = c.get("explicit").and_then(serde_json::Value::as_bool);
            let count = c["detent_count"].as_u64().unwrap() as usize;
            let apple = c["family"] == "apple";
            assert_eq!(
                show_drag_indicator(explicit, count, apple),
                c["expected"].as_bool().unwrap(),
                "{c}"
            );
        }
        for c in v["background_interaction"].as_array().unwrap() {
            let modal = c["modal"].as_bool().unwrap();
            let idx = c["active_index"].as_u64().unwrap() as usize;
            let up_to = c.get("up_to").and_then(serde_json::Value::as_i64).map(|x| x as i32);
            assert_eq!(
                allows_background_interaction(modal, idx, up_to),
                c["expected"].as_bool().unwrap(),
                "{c}"
            );
        }
    }
}
