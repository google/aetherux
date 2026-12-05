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

//! Generic 2D geometry kernels: [`point_in_path`], exact winding / even-odd hit
//! testing over 2D paths (backing both `ctx.isPointInPath` in `<canvas>` and
//! package modules).
//!
//! Library-specific kernels (for example d3-live's Delaunay and contours) are
//! not part of Aether: a package ships them as a native kernel extension
//! (`script_kernels.rs`).

/// Maximum points accepted by a coordinate-array [`point_in_path`] call.
pub const MAX_KERNEL_POINTS: usize = 100_000;

// =============================================================================
// Point-in-path
// =============================================================================

/// A recorded 2D path command in canvas backing-store / user coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSeg {
    MoveTo(f64, f64),
    LineTo(f64, f64),
    QuadTo(f64, f64, f64, f64),
    CubicTo(f64, f64, f64, f64, f64, f64),
    ClosePath,
}

const MAX_CURVE_SUBDIV_DEPTH: u8 = 6;
const FLATNESS_TOL_SQ: f64 = 0.0025; // (0.05 px)^2
const EDGE_EPS: f64 = 1e-7;

/// Tests whether `(px, py)` lies inside or on the boundary of `segs` under
/// either the `"evenodd"` (`evenodd = true`) or `"nonzero"` (`false`) rule.
///
/// Matches HTML Canvas `isPointInPath`: non-finite query coordinates return
/// `false`, curves are flattened adaptively, and open subpaths implicitly close
/// back to their starting point.
pub fn point_in_path(segs: &[PathSeg], px: f64, py: f64, evenodd: bool) -> bool {
    if !px.is_finite() || !py.is_finite() || segs.is_empty() {
        return false;
    }
    let mut winding: i32 = 0;
    let mut crossings: u32 = 0;
    let mut sub_start: Option<(f64, f64)> = None;
    let mut cur: Option<(f64, f64)> = None;
    let mut on_boundary = false;

    let mut add_edge = |x0: f64, y0: f64, x1: f64, y1: f64| {
        if on_boundary {
            return;
        }
        if point_on_segment(px, py, x0, y0, x1, y1) {
            on_boundary = true;
            return;
        }
        if (y0 <= py && y1 > py) || (y1 <= py && y0 > py) {
            let upward = y1 > y0;
            // Cross product of (p1 - p0) x (p - p0).
            let side = (x1 - x0) * (py - y0) - (px - x0) * (y1 - y0);
            if upward {
                if side > 0.0 {
                    winding += 1;
                }
            } else if side < 0.0 {
                winding -= 1;
            }
            // Ray to +X intersection check.
            let x_int = x0 + (py - y0) * (x1 - x0) / (y1 - y0);
            if x_int > px {
                crossings = crossings.wrapping_add(1);
            }
        }
    };

    for &seg in segs {
        match seg {
            PathSeg::MoveTo(x, y) => {
                if let (Some((sx, sy)), Some((cx, cy))) = (sub_start, cur) {
                    if (cx - sx).abs() > EDGE_EPS || (cy - sy).abs() > EDGE_EPS {
                        add_edge(cx, cy, sx, sy);
                    }
                }
                sub_start = Some((x, y));
                cur = Some((x, y));
            }
            PathSeg::LineTo(x, y) => {
                if let Some((cx, cy)) = cur {
                    add_edge(cx, cy, x, y);
                    cur = Some((x, y));
                } else {
                    sub_start = Some((x, y));
                    cur = Some((x, y));
                }
            }
            PathSeg::QuadTo(cpx, cpy, x, y) => {
                let (cx, cy) = cur.unwrap_or((cpx, cpy));
                if cur.is_none() {
                    sub_start = Some((cx, cy));
                }
                let mut prev = (cx, cy);
                flatten_quad(cx, cy, cpx, cpy, x, y, 0, &mut |nx, ny| {
                    add_edge(prev.0, prev.1, nx, ny);
                    prev = (nx, ny);
                });
                cur = Some((x, y));
            }
            PathSeg::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                let (cx, cy) = cur.unwrap_or((c1x, c1y));
                if cur.is_none() {
                    sub_start = Some((cx, cy));
                }
                let mut prev = (cx, cy);
                flatten_cubic(cx, cy, c1x, c1y, c2x, c2y, x, y, 0, &mut |nx, ny| {
                    add_edge(prev.0, prev.1, nx, ny);
                    prev = (nx, ny);
                });
                cur = Some((x, y));
            }
            PathSeg::ClosePath => {
                if let (Some((sx, sy)), Some((cx, cy))) = (sub_start, cur) {
                    add_edge(cx, cy, sx, sy);
                    cur = Some((sx, sy));
                }
            }
        }
    }
    if let (Some((sx, sy)), Some((cx, cy))) = (sub_start, cur) {
        if (cx - sx).abs() > EDGE_EPS || (cy - sy).abs() > EDGE_EPS {
            add_edge(cx, cy, sx, sy);
        }
    }
    if on_boundary {
        return true;
    }
    if evenodd {
        (crossings & 1) == 1
    } else {
        winding != 0
    }
}

/// Parses an SVG path string (`d`) and tests `(px, py)` against it.
pub fn point_in_svg_path(d: &str, px: f64, py: f64, evenodd: bool) -> bool {
    if !px.is_finite() || !py.is_finite() {
        return false;
    }
    let mut enc = crate::canvas2d::Canvas2DEncoder::new();
    enc.begin_path();
    enc.emit_svg_path(d);
    enc.is_point_in_path(px, py, evenodd)
}

fn point_on_segment(px: f64, py: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
    let min_x = x0.min(x1) - EDGE_EPS;
    let max_x = x0.max(x1) + EDGE_EPS;
    let min_y = y0.min(y1) - EDGE_EPS;
    let max_y = y0.max(y1) + EDGE_EPS;
    if px < min_x || px > max_x || py < min_y || py > max_y {
        return false;
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= EDGE_EPS * EDGE_EPS {
        return (px - x0).hypot(py - y0) <= EDGE_EPS;
    }
    let cross = (px - x0) * dy - (py - y0) * dx;
    (cross * cross) <= (EDGE_EPS * EDGE_EPS) * len_sq
}

fn flatten_quad(
    x0: f64,
    y0: f64,
    cx: f64,
    cy: f64,
    x1: f64,
    y1: f64,
    depth: u8,
    emit: &mut impl FnMut(f64, f64),
) {
    if depth < MAX_CURVE_SUBDIV_DEPTH {
        let mx = 0.5 * (x0 + x1);
        let my = 0.5 * (y0 + y1);
        let dx = cx - mx;
        let dy = cy - my;
        if dx * dx + dy * dy > FLATNESS_TOL_SQ {
            let q0x = 0.5 * (x0 + cx);
            let q0y = 0.5 * (y0 + cy);
            let q1x = 0.5 * (cx + x1);
            let q1y = 0.5 * (cy + y1);
            let midx = 0.5 * (q0x + q1x);
            let midy = 0.5 * (q0y + q1y);
            flatten_quad(x0, y0, q0x, q0y, midx, midy, depth + 1, emit);
            flatten_quad(midx, midy, q1x, q1y, x1, y1, depth + 1, emit);
            return;
        }
    }
    emit(x1, y1);
}

#[allow(clippy::too_many_arguments)]
fn flatten_cubic(
    x0: f64,
    y0: f64,
    c1x: f64,
    c1y: f64,
    c2x: f64,
    c2y: f64,
    x1: f64,
    y1: f64,
    depth: u8,
    emit: &mut impl FnMut(f64, f64),
) {
    if depth < MAX_CURVE_SUBDIV_DEPTH {
        let ux = 3.0 * c1x - 2.0 * x0 - x1;
        let uy = 3.0 * c1y - 2.0 * y0 - y1;
        let vx = 3.0 * c2x - 2.0 * x1 - x0;
        let vy = 3.0 * c2y - 2.0 * y1 - y0;
        if ux.max(vx).powi(2) + uy.max(vy).powi(2) > 16.0 * FLATNESS_TOL_SQ {
            let x01 = 0.5 * (x0 + c1x);
            let y01 = 0.5 * (y0 + c1y);
            let x12 = 0.5 * (c1x + c2x);
            let y12 = 0.5 * (c1y + c2y);
            let x23 = 0.5 * (c2x + x1);
            let y23 = 0.5 * (c2y + y1);
            let x012 = 0.5 * (x01 + x12);
            let y012 = 0.5 * (y01 + y12);
            let x123 = 0.5 * (x12 + x23);
            let y123 = 0.5 * (y12 + y23);
            let midx = 0.5 * (x012 + x123);
            let midy = 0.5 * (y012 + y123);
            flatten_cubic(x0, y0, x01, y01, x012, y012, midx, midy, depth + 1, emit);
            flatten_cubic(midx, midy, x123, y123, x23, y23, x1, y1, depth + 1, emit);
            return;
        }
    }
    emit(x1, y1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_in_path_handles_winding_evenodd_curves_and_boundaries() {
        // Concentric squares with identical CW winding: center is inside under
        // nonzero (winding = 2) and outside under evenodd (crossings = 2).
        let same_winding = [
            PathSeg::MoveTo(0.0, 0.0),
            PathSeg::LineTo(20.0, 0.0),
            PathSeg::LineTo(20.0, 20.0),
            PathSeg::LineTo(0.0, 20.0),
            PathSeg::ClosePath,
            PathSeg::MoveTo(5.0, 5.0),
            PathSeg::LineTo(15.0, 5.0),
            PathSeg::LineTo(15.0, 15.0),
            PathSeg::LineTo(5.0, 15.0),
            PathSeg::ClosePath,
        ];
        assert!(point_in_path(&same_winding, 10.0, 10.0, false), "nonzero winding = 2");
        assert!(!point_in_path(&same_winding, 10.0, 10.0, true), "evenodd hole");
        assert!(point_in_path(&same_winding, 2.0, 10.0, true), "outer ring");
        assert!(point_in_path(&same_winding, 0.0, 10.0, false), "boundary is inside");
        assert!(!point_in_path(&same_winding, f64::NAN, 10.0, false));
        assert!(!point_in_path(&same_winding, -1.0, 10.0, false));

        // SVG circle path via cubics/arcs.
        assert!(point_in_svg_path(
            "M 50 10 A 40 40 0 1 0 50 90 A 40 40 0 1 0 50 10 Z",
            50.0,
            50.0,
            false
        ));
        assert!(!point_in_svg_path(
            "M 50 10 A 40 40 0 1 0 50 90 A 40 40 0 1 0 50 10 Z",
            12.0,
            12.0,
            false
        ));
    }
}
