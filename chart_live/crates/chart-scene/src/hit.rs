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

//! Hit-target geometry: bounds plus an optional exact outline.
//!
//! The Kotlin and Swift decoders (`mobile/`) and the npm package (`packages/mermaid-live`)
//! repeat these rules exactly, so every host picks the same target for the same point:
//!
//! 1. The point must be inside the bounds (`x <= px <= x + width`, same for y).
//! 2. With `stroke_slop > 0` and at least 2 vertices, `outline` is an open polyline: the point hits
//!    within `stroke_slop` of any segment.
//! 3. Otherwise, with at least 3 vertices, `outline` is a closed polygon (the last vertex joins the
//!    first): the even-odd rule decides.
//! 4. Otherwise the bounds are the shape.
//!
//! Among the targets a point hits, the lowest [`kind_rank`] wins (nodes and the like, then
//! edges, then groups), then the smallest [`area`], then the later target (topmost in paint
//! order).

/// The tap priority of a target `kind`: 0 for nodes, states, slices and everything else, 1
/// for `"edge"`, 2 for `"subgraph"` (a group). Lower wins.
pub fn kind_rank(kind: &str) -> u8 {
    match kind {
        "edge" => 1,
        "subgraph" => 2,
        _ => 0,
    }
}

/// Whether `outline` is an open polyline that hits within `stroke_slop`.
fn is_polyline(outline: &[f64], stroke_slop: f64) -> bool {
    stroke_slop > 0.0 && outline.len() >= 4 && outline.len() & 1 == 0
}

/// Whether `outline` is a closed polygon.
fn is_polygon(outline: &[f64], stroke_slop: f64) -> bool {
    (stroke_slop.is_nan() || stroke_slop <= 0.0) && outline.len() >= 6 && outline.len() & 1 == 0
}

/// Whether `(px, py)` hits the target with bounds `(x, y, width, height)` and `outline`
/// (`[x0, y0, x1, y1, ...]`), following the module rules.
#[allow(clippy::too_many_arguments)]
pub fn contains(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    outline: &[f64],
    stroke_slop: f64,
    px: f64,
    py: f64,
) -> bool {
    if !(px >= x && px <= x + width && py >= y && py <= y + height) {
        return false;
    }
    if is_polyline(outline, stroke_slop) {
        near_polyline(outline, stroke_slop, px, py)
    } else if is_polygon(outline, stroke_slop) {
        in_polygon(outline, px, py)
    } else {
        true
    }
}

/// The target's size for picking the smallest of overlapping targets: the polygon's area,
/// the polyline's length times `2 * stroke_slop`, or `width * height` for plain bounds
/// (and for a degenerate outline).
pub fn area(width: f64, height: f64, outline: &[f64], stroke_slop: f64) -> f64 {
    let a = if is_polyline(outline, stroke_slop) {
        polyline_length(outline) * 2.0 * stroke_slop
    } else if is_polygon(outline, stroke_slop) {
        polygon_area(outline)
    } else {
        0.0
    };
    if a > 0.0 {
        a
    } else {
        width * height
    }
}

/// The even-odd rule, casting a ray toward +x.
fn in_polygon(v: &[f64], px: f64, py: f64) -> bool {
    let n = v.len() / 2;
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi, xj, yj) = (v[2 * i], v[2 * i + 1], v[2 * j], v[2 * j + 1]);
        // `yi != yj` whenever the edge straddles `py`, so the division is safe.
        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Whether `(px, py)` is within `slop` of a segment of the open polyline `v`.
fn near_polyline(v: &[f64], slop: f64, px: f64, py: f64) -> bool {
    let slop2 = slop * slop;
    v.windows(4).step_by(2).any(|s| {
        let (x1, y1, x2, y2) = (s[0], s[1], s[2], s[3]);
        let (dx, dy) = (x2 - x1, y2 - y1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((px - x1) * dx + (py - y1) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (qx, qy) = (x1 + t * dx - px, y1 + t * dy - py);
        qx * qx + qy * qy <= slop2
    })
}

/// The shoelace area of the closed polygon `v`.
fn polygon_area(v: &[f64]) -> f64 {
    let n = v.len() / 2;
    let mut twice = 0.0;
    let mut j = n - 1;
    for i in 0..n {
        twice += v[2 * j] * v[2 * i + 1] - v[2 * i] * v[2 * j + 1];
        j = i;
    }
    (twice / 2.0).abs()
}

fn polyline_length(v: &[f64]) -> f64 {
    v.windows(4)
        .step_by(2)
        .map(|s| {
            let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
            (dx * dx + dy * dy).sqrt()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIAMOND: [f64; 8] = [5.0, 0.0, 10.0, 5.0, 5.0, 10.0, 0.0, 5.0];

    #[test]
    fn plain_bounds_are_the_shape() {
        assert!(contains(0.0, 0.0, 10.0, 10.0, &[], 0.0, 0.0, 0.0));
        assert!(contains(0.0, 0.0, 10.0, 10.0, &[], 0.0, 10.0, 10.0));
        assert!(!contains(0.0, 0.0, 10.0, 10.0, &[], 0.0, 10.1, 5.0));
        assert_eq!(area(4.0, 5.0, &[], 0.0), 20.0);
    }

    #[test]
    fn polygons_refine_the_bounds_with_the_even_odd_rule() {
        let hit = |px, py| contains(0.0, 0.0, 10.0, 10.0, &DIAMOND, 0.0, px, py);
        assert!(hit(5.0, 5.0));
        assert!(hit(5.0, 1.0));
        assert!(!hit(1.0, 1.0), "corner of the box, outside the diamond");
        assert!(!hit(9.0, 9.0));
        assert!(!hit(11.0, 5.0), "outside the box");
        assert_eq!(area(10.0, 10.0, &DIAMOND, 0.0), 50.0);
        // Winding does not matter.
        let mut rev = DIAMOND;
        for (i, p) in DIAMOND.chunks(2).rev().enumerate() {
            rev[2 * i] = p[0];
            rev[2 * i + 1] = p[1];
        }
        assert!(contains(0.0, 0.0, 10.0, 10.0, &rev, 0.0, 5.0, 5.0));
        assert!(!contains(0.0, 0.0, 10.0, 10.0, &rev, 0.0, 1.0, 1.0));
        assert_eq!(area(10.0, 10.0, &rev, 0.0), 50.0);
    }

    #[test]
    fn concave_polygons_and_horizontal_edges() {
        // A U shape: the notch between the arms is outside.
        let u =
            [0.0, 0.0, 3.0, 0.0, 3.0, 7.0, 7.0, 7.0, 7.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0];
        let hit = |px, py| contains(0.0, 0.0, 10.0, 10.0, &u, 0.0, px, py);
        assert!(hit(1.5, 5.0) && hit(8.5, 5.0) && hit(5.0, 8.5));
        assert!(!hit(5.0, 3.0), "inside the notch");
        // A ray along a horizontal edge or through a vertex counts the crossing once.
        assert!(hit(1.5, 7.0) && hit(5.0, 7.5));
        assert_eq!(area(10.0, 10.0, &u, 0.0), 100.0 - 4.0 * 7.0);
    }

    #[test]
    fn polylines_hit_within_the_slop() {
        let line = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0];
        let hit = |px, py| contains(-2.0, -2.0, 14.0, 14.0, &line, 2.0, px, py);
        assert!(hit(5.0, 1.9) && hit(5.0, -2.0) && hit(11.5, 5.0));
        assert!(!hit(5.0, 5.0), "inside the bend, far from both segments");
        assert!(!hit(0.0, 10.0), "the polyline is open: no closing segment");
        assert_eq!(area(14.0, 14.0, &line, 2.0), 20.0 * 4.0);
        // A zero-length segment is a point.
        assert!(contains(-2.0, -2.0, 4.0, 4.0, &[0.0, 0.0, 0.0, 0.0], 1.0, 0.5, 0.5));
    }

    #[test]
    fn malformed_outlines_fall_back_to_the_bounds() {
        for (outline, slop) in [
            (&[1.0, 1.0, 2.0, 2.0][..], 0.0),
            (&[1.0, 1.0, 2.0, 2.0, 3.0][..], 0.0),
            (&[1.0, 1.0, 2.0, 2.0, 3.0][..], 2.0),
            (&[1.0][..], 2.0),
        ] {
            assert!(contains(0.0, 0.0, 10.0, 10.0, outline, slop, 0.5, 0.5), "{outline:?}");
            assert_eq!(area(10.0, 10.0, outline, slop), 100.0, "{outline:?}");
        }
        // A NaN or negative slop is not positive: the diamond is a polygon.
        assert!(!contains(0.0, 0.0, 10.0, 10.0, &DIAMOND, f64::NAN, 0.5, 0.5));
        assert!(!contains(0.0, 0.0, 10.0, 10.0, &DIAMOND, -1.0, 0.5, 0.5));
        // A zero-area polygon falls back to the box area.
        assert_eq!(area(10.0, 10.0, &[0.0, 0.0, 5.0, 5.0, 10.0, 10.0], 0.0), 100.0);
    }
}
