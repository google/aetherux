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

//! Generic 2D geometry and layout kernels:
//!
//! 1. [`point_in_path`] — exact winding / even-odd hit testing over 2D paths (backing both
//!    `ctx.isPointInPath` in `<canvas>` and package modules).
//! 2. [`delaunay`] — 2D Bowyer-Watson Delaunay triangulation + convex hull.
//! 3. [`contours`] — Marching-squares closed contour polygons (`d3-contour` shape) over a 2D scalar
//!    grid.
//! 4. [`force_step`] — Velocity-Verlet 2D force simulation step with Barnes-Hut quadtree repulsion,
//!    link springs, positioning, centering, and circle collision.

use std::collections::HashMap;

/// Maximum points accepted by [`delaunay`] or [`force_step`].
pub const MAX_KERNEL_POINTS: usize = 100_000;
/// Maximum scalar grid cells accepted by [`contours`].
pub const MAX_CONTOUR_CELLS: usize = 1_000_000;
/// Maximum simulation ticks in a single [`force_step`] call.
pub const MAX_FORCE_TICKS: u32 = 300;

// =============================================================================
// 1. Point-in-path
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

// =============================================================================
// 2. Delaunay triangulation + convex hull
// =============================================================================

/// Result of [`delaunay`]: CCW triangle index triples and CCW convex hull
/// vertex indices into the input `(x, y)` point array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelaunayResult {
    pub triangles: Vec<u32>,
    pub hull: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Tri {
    a: usize,
    b: usize,
    c: usize,
    cx: f64,
    cy: f64,
    r2: f64,
}

fn make_tri(pts: &[(f64, f64)], a: usize, b: usize, c: usize) -> Option<Tri> {
    let (ax, ay) = pts[a];
    let (bx, by) = pts[b];
    let (cx, cy) = pts[c];
    let orient = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    if orient.abs() < 1e-12 {
        return None;
    }
    // Ensure CCW orientation.
    let (b, c, bx, by, cx, cy) =
        if orient < 0.0 { (c, b, cx, cy, bx, by) } else { (b, c, bx, by, cx, cy) };
    let dx = bx - ax;
    let dy = by - ay;
    let ex = cx - ax;
    let ey = cy - ay;
    let bl = dx * dx + dy * dy;
    let cl = ex * ex + ey * ey;
    let d = 2.0 * (dx * ey - dy * ex);
    if d.abs() < 1e-18 {
        return None;
    }
    let ux = ax + (ey * bl - dy * cl) / d;
    let uy = ay + (dx * cl - ex * bl) / d;
    let r2 = (ux - ax).powi(2) + (uy - ay).powi(2);
    if !r2.is_finite() {
        return None;
    }
    Some(Tri { a, b, c, cx: ux, cy: uy, r2 })
}

/// Computes the 2D Delaunay triangulation and CCW convex hull of `coords`
/// (`[x0, y0, x1, y1, ...]`).
pub fn delaunay(coords: &[f64]) -> Result<DelaunayResult, String> {
    if coords.len() % 2 != 0 {
        return Err("delaunay: coordinate array length must be even".to_string());
    }
    let n = coords.len() / 2;
    if n > MAX_KERNEL_POINTS {
        return Err(format!("delaunay: {n} points exceeds limit {MAX_KERNEL_POINTS}"));
    }
    if coords.iter().any(|v| !v.is_finite()) {
        return Err("delaunay: coordinates must be finite".to_string());
    }
    if n == 0 {
        return Ok(DelaunayResult { triangles: Vec::new(), hull: Vec::new() });
    }
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(n + 3);
    for chunk in coords.chunks_exact(2) {
        pts.push((chunk[0], chunk[1]));
    }

    // Sort original indices by (x, y) and drop exact/near duplicates.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| {
        pts[i]
            .0
            .total_cmp(&pts[j].0)
            .then_with(|| pts[i].1.total_cmp(&pts[j].1))
            .then_with(|| i.cmp(&j))
    });
    let mut unique: Vec<usize> = Vec::with_capacity(n);
    for idx in order {
        if let Some(&prev) = unique.last() {
            if (pts[idx].0 - pts[prev].0).abs() <= 1e-12
                && (pts[idx].1 - pts[prev].1).abs() <= 1e-12
            {
                continue;
            }
        }
        unique.push(idx);
    }

    let hull = monotone_chain_hull(&pts[..n], &unique);
    if unique.len() < 3 || hull.len() < 3 {
        return Ok(DelaunayResult { triangles: Vec::new(), hull });
    }

    let (mut min_x, mut min_y) = pts[unique[0]];
    let (mut max_x, mut max_y) = (min_x, min_y);
    for &i in &unique[1..] {
        min_x = min_x.min(pts[i].0);
        min_y = min_y.min(pts[i].1);
        max_x = max_x.max(pts[i].0);
        max_y = max_y.max(pts[i].1);
    }
    let span = (max_x - min_x).max(max_y - min_y).max(1.0);
    let mid_x = 0.5 * (min_x + max_x);
    let mid_y = 0.5 * (min_y + max_y);
    let s0 = pts.len();
    pts.push((mid_x - 20.0 * span, mid_y - 20.0 * span));
    pts.push((mid_x + 20.0 * span, mid_y - 20.0 * span));
    pts.push((mid_x, mid_y + 20.0 * span));

    let mut tris: Vec<Tri> = Vec::with_capacity(unique.len() * 2 + 1);
    let mut completed: Vec<Tri> = Vec::new();
    if let Some(super_tri) = make_tri(&pts, s0, s0 + 1, s0 + 2) {
        tris.push(super_tri);
    }

    let mut edges: Vec<(usize, usize)> = Vec::new();
    for &p in &unique {
        let (px, py) = pts[p];
        edges.clear();
        let mut keep = Vec::with_capacity(tris.len());
        for t in tris.drain(..) {
            let dx = px - t.cx;
            // Because `unique` is sorted by increasing X, any triangle whose
            // circumcircle lies entirely to the left of `px` can never contain
            // any later point either!
            if dx > 0.0 && dx * dx > t.r2 * (1.0 + 1e-12) {
                if t.a < n && t.b < n && t.c < n {
                    completed.push(t);
                }
                continue;
            }
            let dy = py - t.cy;
            if dx * dx + dy * dy <= t.r2 * (1.0 + 1e-12) {
                edges.push((t.a, t.b));
                edges.push((t.b, t.c));
                edges.push((t.c, t.a));
            } else {
                keep.push(t);
            }
        }
        tris = keep;
        // Boundary of the cavity = edges whose reverse `(v, u)` is not in `edges`.
        for i in 0..edges.len() {
            let (u, v) = edges[i];
            let mut shared = false;
            for (j, &(u2, v2)) in edges.iter().enumerate() {
                if i != j && ((u == v2 && v == u2) || (u == u2 && v == v2)) {
                    shared = true;
                    break;
                }
            }
            if !shared {
                if let Some(nt) = make_tri(&pts, u, v, p) {
                    tris.push(nt);
                }
            }
        }
    }

    completed.extend(tris.into_iter().filter(|t| t.a < n && t.b < n && t.c < n));
    let mut out = Vec::with_capacity(completed.len() * 3);
    for t in completed {
        out.push(t.a as u32);
        out.push(t.b as u32);
        out.push(t.c as u32);
    }
    Ok(DelaunayResult { triangles: out, hull })
}

fn cross2(o: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn monotone_chain_hull(pts: &[(f64, f64)], sorted_unique: &[usize]) -> Vec<u32> {
    if sorted_unique.len() <= 1 {
        return sorted_unique.iter().map(|&i| i as u32).collect();
    }
    let mut lower: Vec<usize> = Vec::new();
    for &idx in sorted_unique {
        while lower.len() >= 2
            && cross2(pts[lower[lower.len() - 2]], pts[lower[lower.len() - 1]], pts[idx]) <= 1e-12
        {
            lower.pop();
        }
        lower.push(idx);
    }
    let mut upper: Vec<usize> = Vec::new();
    for &idx in sorted_unique.iter().rev() {
        while upper.len() >= 2
            && cross2(pts[upper[upper.len() - 2]], pts[upper[upper.len() - 1]], pts[idx]) <= 1e-12
        {
            upper.pop();
        }
        upper.push(idx);
    }
    // Check if all points were collinear (lower == [first, last], upper == [last, first]).
    if lower.len() == 2 && upper.len() == 2 && lower[0] == upper[1] && lower[1] == upper[0] {
        return vec![lower[0] as u32, lower[1] as u32];
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower.into_iter().map(|i| i as u32).collect()
}

// =============================================================================
// 3. Contours (Marching Squares)
// =============================================================================

/// One threshold's contour geometry, matching `d3-contour`'s GeoJSON
/// `MultiPolygon` (`coordinates[polygon][ring][[x, y]]`).
#[derive(Debug, Clone, PartialEq)]
pub struct ContourBand {
    pub value: f64,
    pub coordinates: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Computes closed marching-squares contour polygons over a `width × height`
/// scalar grid for each threshold in `thresholds`.
///
/// Outside-of-grid cells are treated as `−∞` so regions touching the grid
/// boundary close cleanly along `[0..width] × [0..height]`, matching
/// `d3.contours()`.
pub fn contours(
    values: &[f64],
    width: usize,
    height: usize,
    thresholds: &[f64],
) -> Result<Vec<ContourBand>, String> {
    if width == 0 || height == 0 {
        return Ok(Vec::new());
    }
    let cells = width.checked_mul(height).ok_or("contours: grid size overflow")?;
    if cells > MAX_CONTOUR_CELLS {
        return Err(format!("contours: {cells} cells exceeds limit {MAX_CONTOUR_CELLS}"));
    }
    if values.len() < cells {
        return Err(format!(
            "contours: expected at least {cells} values for {width}x{height} grid; got {}",
            values.len()
        ));
    }
    if thresholds.len() > 1024 {
        return Err("contours: too many thresholds".to_string());
    }
    let mut out = Vec::with_capacity(thresholds.len());
    for &thresh in thresholds {
        if !thresh.is_finite() {
            continue;
        }
        out.push(ContourBand {
            value: thresh,
            coordinates: contour_for_threshold(values, width, height, thresh),
        });
    }
    Ok(out)
}

/// Quantized edge key so shared grid-cell edges stitch identically.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct EdgeKey(i64, i64);

fn quant_key(p: [f64; 2]) -> EdgeKey {
    EdgeKey((p[0] * 1_000_000.0).round() as i64, (p[1] * 1_000_000.0).round() as i64)
}

fn contour_for_threshold(
    values: &[f64],
    width: usize,
    height: usize,
    t: f64,
) -> Vec<Vec<Vec<[f64; 2]>>> {
    let w = width as isize;
    let h = height as isize;
    // Sample at cell corner `(gx, gy)` where valid samples live at `0..w, 0..h`
    // placed at cell centers `(gx + 0.5, gy + 0.5)`. Padded by 1 cell around
    // the border (`gx in -1..w`, `gy in -1..h`).
    let sample = |gx: isize, gy: isize| -> f64 {
        if gx < 0 || gy < 0 || gx >= w || gy >= h {
            f64::NEG_INFINITY
        } else {
            let v = values[(gy as usize) * width + (gx as usize)];
            if v.is_finite() {
                v
            } else {
                f64::NEG_INFINITY
            }
        }
    };
    let interp = |a: f64, b: f64| -> f64 {
        if !a.is_finite() {
            1.0
        } else if !b.is_finite() {
            0.0
        } else {
            let denom = b - a;
            if denom.abs() < 1e-12 {
                0.5
            } else {
                ((t - a) / denom).clamp(0.0, 1.0)
            }
        }
    };
    let clamp_pt =
        |x: f64, y: f64| -> [f64; 2] { [x.clamp(0.0, width as f64), y.clamp(0.0, height as f64)] };

    // Directed segments keeping high (`>= t`) values on the interior.
    let mut segments: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for gy in -1..h {
        for gx in -1..w {
            let v0 = sample(gx, gy); // top-left
            let v1 = sample(gx + 1, gy); // top-right
            let v2 = sample(gx + 1, gy + 1); // bottom-right
            let v3 = sample(gx, gy + 1); // bottom-left
            let b0 = u8::from(v0 >= t);
            let b1 = u8::from(v1 >= t);
            let b2 = u8::from(v2 >= t);
            let b3 = u8::from(v3 >= t);
            let mask = b0 | (b1 << 1) | (b2 << 2) | (b3 << 3);
            if mask == 0 || mask == 15 {
                continue;
            }
            let x0 = gx as f64 + 0.5;
            let y0 = gy as f64 + 0.5;
            let top = || clamp_pt(x0 + interp(v0, v1), y0);
            let right = || clamp_pt(x0 + 1.0, y0 + interp(v1, v2));
            let bottom = || clamp_pt(x0 + interp(v3, v2), y0 + 1.0);
            let left = || clamp_pt(x0, y0 + interp(v0, v3));

            match mask {
                1 => segments.push((left(), top())),
                2 => segments.push((top(), right())),
                3 => segments.push((left(), right())),
                4 => segments.push((right(), bottom())),
                5 => {
                    let center_high = v0.is_finite()
                        && v1.is_finite()
                        && v2.is_finite()
                        && v3.is_finite()
                        && 0.25 * (v0 + v1 + v2 + v3) >= t;
                    if center_high {
                        segments.push((left(), bottom()));
                        segments.push((right(), top()));
                    } else {
                        segments.push((left(), top()));
                        segments.push((right(), bottom()));
                    }
                }
                6 => segments.push((top(), bottom())),
                7 => segments.push((left(), bottom())),
                8 => segments.push((bottom(), left())),
                9 => segments.push((bottom(), top())),
                10 => {
                    let center_high = v0.is_finite()
                        && v1.is_finite()
                        && v2.is_finite()
                        && v3.is_finite()
                        && 0.25 * (v0 + v1 + v2 + v3) >= t;
                    if center_high {
                        segments.push((top(), left()));
                        segments.push((bottom(), right()));
                    } else {
                        segments.push((top(), right()));
                        segments.push((bottom(), left()));
                    }
                }
                11 => segments.push((bottom(), right())),
                12 => segments.push((right(), left())),
                13 => segments.push((right(), top())),
                14 => segments.push((top(), left())),
                _ => {}
            }
        }
    }

    if segments.is_empty() {
        return Vec::new();
    }

    // Stitch directed segments into closed rings.
    let mut adj: HashMap<EdgeKey, Vec<usize>> = HashMap::with_capacity(segments.len());
    for (idx, (start, _)) in segments.iter().enumerate() {
        adj.entry(quant_key(*start)).or_default().push(idx);
    }
    let mut used = vec![false; segments.len()];
    let mut outer_rings: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut hole_rings: Vec<Vec<[f64; 2]>> = Vec::new();

    for i in 0..segments.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut ring = vec![segments[i].0, segments[i].1];
        let start_key = quant_key(segments[i].0);
        let mut cur_key = quant_key(segments[i].1);
        while cur_key != start_key {
            let next_idx =
                adj.get(&cur_key).and_then(|list| list.iter().copied().find(|&j| !used[j]));
            let Some(j) = next_idx else { break };
            used[j] = true;
            ring.push(segments[j].1);
            cur_key = quant_key(segments[j].1);
        }
        if ring.len() >= 4 {
            // Ensure exact ring closure.
            if let Some(&first) = ring.first() {
                if let Some(last) = ring.last_mut() {
                    *last = first;
                }
            }
            let area = signed_ring_area(&ring);
            if area.abs() > 1e-9 {
                // Segments wind CCW on screen (+Y down), giving `area < 0` for
                // outer rings and `area > 0` for holes; reversing normalizes to
                // d3-contour / GeoJSON winding (`area > 0` outer, `< 0` hole).
                ring.reverse();
                if area < 0.0 {
                    outer_rings.push(ring);
                } else {
                    hole_rings.push(ring);
                }
            }
        }
    }

    let mut polygons: Vec<Vec<Vec<[f64; 2]>>> = outer_rings.into_iter().map(|r| vec![r]).collect();
    // Attach each hole to the smallest outer ring containing its first vertex.
    for hole in hole_rings {
        let probe = hole[0];
        let mut best: Option<(usize, f64)> = None;
        for (pi, poly) in polygons.iter().enumerate() {
            if ring_contains(&poly[0], probe) {
                let a = signed_ring_area(&poly[0]).abs();
                if best.is_none_or(|(_, ba)| a < ba) {
                    best = Some((pi, a));
                }
            }
        }
        if let Some((pi, _)) = best {
            polygons[pi].push(hole);
        }
    }
    polygons
}

fn signed_ring_area(ring: &[[f64; 2]]) -> f64 {
    let mut area = 0.0;
    for pair in ring.windows(2) {
        area += pair[0][0] * pair[1][1] - pair[1][0] * pair[0][1];
    }
    0.5 * area
}

fn ring_contains(ring: &[[f64; 2]], pt: [f64; 2]) -> bool {
    let mut inside = false;
    for pair in ring.windows(2) {
        let (x0, y0) = (pair[0][0], pair[0][1]);
        let (x1, y1) = (pair[1][0], pair[1][1]);
        if ((y0 > pt[1]) != (y1 > pt[1])) && (pt[0] < (x1 - x0) * (pt[1] - y0) / (y1 - y0) + x0) {
            inside = !inside;
        }
    }
    inside
}

// =============================================================================
// 4. Force simulation step (Barnes-Hut + Springs + Center/Position + Collide)
// =============================================================================

/// Stride of each node in [`force_step`]'s flat `nodes` slice:
/// `[x, y, vx, vy, fx, fy]` (`NaN` for `fx`/`fy` means unpinned).
pub const FORCE_NODE_STRIDE: usize = 6;
/// Stride of each link in [`force_step`]'s flat `links` slice:
/// `[source_index, target_index, distance, strength]`.
pub const FORCE_LINK_STRIDE: usize = 4;

/// Configuration for [`force_step`]. Defaults match `d3-force`.
#[derive(Debug, Clone)]
pub struct ForceOptions {
    pub alpha: f64,
    pub alpha_min: f64,
    pub alpha_decay: f64,
    pub alpha_target: f64,
    /// Velocity multiplier per tick (`1.0 - d3.velocityDecay()`, default `0.6`).
    pub velocity_decay: f64,
    /// Many-body strength (`< 0` repels, `0.0` disables; default `-30.0`).
    pub charge_strength: f64,
    /// Barnes-Hut opening angle (`theta`, default `0.9`).
    pub theta: f64,
    pub distance_min: f64,
    pub distance_max: f64,
    pub center: Option<(f64, f64)>,
    pub pos_x: Option<(f64, f64)>, // (target_x, strength)
    pub pos_y: Option<(f64, f64)>, // (target_y, strength)
    pub collide_radius: f64,
    pub collide_strength: f64,
    pub ticks: u32,
}

impl Default for ForceOptions {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            alpha_min: 0.001,
            alpha_decay: 1.0 - 0.001_f64.powf(1.0 / 300.0),
            alpha_target: 0.0,
            velocity_decay: 0.6,
            charge_strength: -30.0,
            theta: 0.9,
            distance_min: 1.0,
            distance_max: f64::INFINITY,
            center: None,
            pos_x: None,
            pos_y: None,
            collide_radius: 0.0,
            collide_strength: 1.0,
            ticks: 1,
        }
    }
}

/// Deterministic LCG jiggle matching `d3-force` when two nodes coincide.
struct Lcg(u64);
impl Lcg {
    fn next_jiggle(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) & 0xFFFF_FFFF;
        ((self.0 as f64 / 4_294_967_296.0) - 0.5) * 1e-6
    }
}

const MAX_QUAD_DEPTH: usize = 16;

struct QuadNode {
    cx: f64,
    cy: f64,
    value: f64, // summed charge
    children: Option<[usize; 4]>,
    leaf_indices: Vec<usize>,
}

struct QuadTree {
    arena: Vec<QuadNode>,
    x0: f64,
    y0: f64,
    size: f64,
}

impl QuadTree {
    fn build(nodes: &[f64], count: usize, strength: f64) -> Self {
        let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
        let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for i in 0..count {
            let x = nodes[i * FORCE_NODE_STRIDE];
            let y = nodes[i * FORCE_NODE_STRIDE + 1];
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
        if !min_x.is_finite() {
            min_x = 0.0;
            min_y = 0.0;
            max_x = 1.0;
            max_y = 1.0;
        }
        let size = (max_x - min_x).max(max_y - min_y).max(1.0);
        let mut qt = Self { arena: Vec::with_capacity(count * 2), x0: min_x, y0: min_y, size };
        qt.arena.push(QuadNode {
            cx: 0.0,
            cy: 0.0,
            value: 0.0,
            children: None,
            leaf_indices: Vec::new(),
        });
        for i in 0..count {
            let x = nodes[i * FORCE_NODE_STRIDE];
            let y = nodes[i * FORCE_NODE_STRIDE + 1];
            if x.is_finite() && y.is_finite() {
                qt.insert(0, qt.x0, qt.y0, qt.size, i, x, y, nodes, 0);
            }
        }
        qt.accumulate(0, nodes, strength);
        qt
    }

    #[allow(clippy::too_many_arguments)]
    fn insert(
        &mut self,
        node_idx: usize,
        x0: f64,
        y0: f64,
        size: f64,
        pt_idx: usize,
        px: f64,
        py: f64,
        nodes: &[f64],
        depth: usize,
    ) {
        if let Some(children) = self.arena[node_idx].children {
            let half = 0.5 * size;
            let qx = usize::from(px >= x0 + half);
            let qy = usize::from(py >= y0 + half);
            let child = children[qy * 2 + qx];
            self.insert(
                child,
                x0 + (qx as f64) * half,
                y0 + (qy as f64) * half,
                half,
                pt_idx,
                px,
                py,
                nodes,
                depth + 1,
            );
            return;
        }
        if self.arena[node_idx].leaf_indices.is_empty() || depth >= MAX_QUAD_DEPTH {
            self.arena[node_idx].leaf_indices.push(pt_idx);
            return;
        }
        let existing = self.arena[node_idx].leaf_indices[0];
        let ex = nodes[existing * FORCE_NODE_STRIDE];
        let ey = nodes[existing * FORCE_NODE_STRIDE + 1];
        if (ex - px).abs() <= 1e-9 && (ey - py).abs() <= 1e-9 {
            self.arena[node_idx].leaf_indices.push(pt_idx);
            return;
        }
        let prev = std::mem::take(&mut self.arena[node_idx].leaf_indices);
        let base = self.arena.len();
        for _ in 0..4 {
            self.arena.push(QuadNode {
                cx: 0.0,
                cy: 0.0,
                value: 0.0,
                children: None,
                leaf_indices: Vec::new(),
            });
        }
        let children = [base, base + 1, base + 2, base + 3];
        self.arena[node_idx].children = Some(children);
        for old in prev {
            let ox = nodes[old * FORCE_NODE_STRIDE];
            let oy = nodes[old * FORCE_NODE_STRIDE + 1];
            self.insert(node_idx, x0, y0, size, old, ox, oy, nodes, depth);
        }
        self.insert(node_idx, x0, y0, size, pt_idx, px, py, nodes, depth);
    }

    fn accumulate(&mut self, node_idx: usize, nodes: &[f64], strength: f64) {
        if let Some(children) = self.arena[node_idx].children {
            let mut weight = 0.0;
            let mut wx = 0.0;
            let mut wy = 0.0;
            let mut total_val = 0.0;
            for c in children {
                self.accumulate(c, nodes, strength);
                let cn = &self.arena[c];
                let w = cn.value.abs();
                if w > 0.0 {
                    weight += w;
                    wx += w * cn.cx;
                    wy += w * cn.cy;
                    total_val += cn.value;
                }
            }
            let n = &mut self.arena[node_idx];
            n.value = total_val;
            if weight > 0.0 {
                n.cx = wx / weight;
                n.cy = wy / weight;
            }
        } else if !self.arena[node_idx].leaf_indices.is_empty() {
            let count = self.arena[node_idx].leaf_indices.len() as f64;
            let first = self.arena[node_idx].leaf_indices[0];
            let n = &mut self.arena[node_idx];
            n.cx = nodes[first * FORCE_NODE_STRIDE];
            n.cy = nodes[first * FORCE_NODE_STRIDE + 1];
            n.value = strength * count;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply(
        &self,
        node_idx: usize,
        size: f64,
        pt_idx: usize,
        px: f64,
        py: f64,
        alpha: f64,
        theta2: f64,
        dist_min2: f64,
        dist_max2: f64,
        lcg: &mut Lcg,
        dvx: &mut f64,
        dvy: &mut f64,
    ) {
        let q = &self.arena[node_idx];
        if q.value == 0.0 {
            return;
        }
        let mut dx = q.cx - px;
        let mut dy = q.cy - py;
        let mut l2 = dx * dx + dy * dy;

        if let Some(children) = q.children {
            if size * size < theta2 * l2 {
                if l2 < dist_max2 {
                    if dx == 0.0 {
                        dx = lcg.next_jiggle();
                        l2 += dx * dx;
                    }
                    if dy == 0.0 {
                        dy = lcg.next_jiggle();
                        l2 += dy * dy;
                    }
                    let eff = l2.max(dist_min2);
                    let k = q.value * alpha / eff;
                    *dvx += dx * k;
                    *dvy += dy * k;
                }
                return;
            }
            let half = 0.5 * size;
            for c in children {
                self.apply(
                    c, half, pt_idx, px, py, alpha, theta2, dist_min2, dist_max2, lcg, dvx, dvy,
                );
            }
            return;
        }

        // Leaf node: exclude `pt_idx` itself.
        let others = q.leaf_indices.iter().filter(|&&i| i != pt_idx).count();
        if others == 0 || l2 >= dist_max2 {
            return;
        }
        if dx == 0.0 {
            dx = lcg.next_jiggle();
            l2 += dx * dx;
        }
        if dy == 0.0 {
            dy = lcg.next_jiggle();
            l2 += dy * dy;
        }
        let eff = l2.max(dist_min2);
        let single_val = q.value / (q.leaf_indices.len() as f64);
        let k = single_val * (others as f64) * alpha / eff;
        *dvx += dx * k;
        *dvy += dy * k;
    }
}

/// Runs `opts.ticks` steps of a 2D velocity-Verlet force layout in-place on
/// `nodes` (`[x, y, vx, vy, fx, fy, ...]`), returning the updated `alpha`.
pub fn force_step(nodes: &mut [f64], links: &[f64], opts: &ForceOptions) -> Result<f64, String> {
    if nodes.len() % FORCE_NODE_STRIDE != 0 {
        return Err(format!(
            "forceStep: nodes length {} is not a multiple of {FORCE_NODE_STRIDE}",
            nodes.len()
        ));
    }
    if links.len() % FORCE_LINK_STRIDE != 0 {
        return Err(format!(
            "forceStep: links length {} is not a multiple of {FORCE_LINK_STRIDE}",
            links.len()
        ));
    }
    let count = nodes.len() / FORCE_NODE_STRIDE;
    if count > MAX_KERNEL_POINTS {
        return Err(format!("forceStep: {count} nodes exceeds limit {MAX_KERNEL_POINTS}"));
    }
    let link_count = links.len() / FORCE_LINK_STRIDE;
    if link_count > MAX_KERNEL_POINTS * 4 {
        return Err("forceStep: too many links".to_string());
    }
    if count == 0 {
        return Ok(opts.alpha);
    }

    // Precompute node degree bias for link springs (matching d3.forceLink).
    let mut degree = vec![0u32; count];
    for l in links.chunks_exact(FORCE_LINK_STRIDE) {
        let s = l[0] as usize;
        let t = l[1] as usize;
        if s < count && t < count {
            degree[s] += 1;
            degree[t] += 1;
        }
    }

    let ticks = opts.ticks.clamp(1, MAX_FORCE_TICKS);
    let mut alpha = opts.alpha;
    let theta2 = opts.theta * opts.theta;
    let dist_min2 = opts.distance_min.max(1e-6).powi(2);
    let dist_max2 =
        if opts.distance_max.is_finite() { opts.distance_max.powi(2) } else { f64::INFINITY };
    let mut lcg = Lcg(1);

    for _ in 0..ticks {
        alpha += (opts.alpha_target - alpha) * opts.alpha_decay;
        if alpha < opts.alpha_min {
            break;
        }

        // Pin positions before forces evaluate.
        for i in 0..count {
            let b = i * FORCE_NODE_STRIDE;
            if nodes[b + 4].is_finite() {
                nodes[b] = nodes[b + 4];
                nodes[b + 2] = 0.0;
            }
            if nodes[b + 5].is_finite() {
                nodes[b + 1] = nodes[b + 5];
                nodes[b + 3] = 0.0;
            }
        }

        // 1. Many-body Barnes-Hut force.
        if opts.charge_strength != 0.0 && opts.charge_strength.is_finite() {
            let qt = QuadTree::build(nodes, count, opts.charge_strength);
            for i in 0..count {
                let b = i * FORCE_NODE_STRIDE;
                let (mut dvx, mut dvy) = (0.0, 0.0);
                qt.apply(
                    0,
                    qt.size,
                    i,
                    nodes[b],
                    nodes[b + 1],
                    alpha,
                    theta2,
                    dist_min2,
                    dist_max2,
                    &mut lcg,
                    &mut dvx,
                    &mut dvy,
                );
                nodes[b + 2] += dvx;
                nodes[b + 3] += dvy;
            }
        }

        // 2. Link springs.
        for l in links.chunks_exact(FORCE_LINK_STRIDE) {
            let s = l[0] as usize;
            let t = l[1] as usize;
            if s >= count || t >= count || s == t {
                continue;
            }
            let dist = if l[2].is_finite() { l[2] } else { 30.0 };
            let strength = if l[3].is_finite() {
                l[3]
            } else {
                1.0 / (degree[s].min(degree[t]).max(1) as f64)
            };
            let sb = s * FORCE_NODE_STRIDE;
            let tb = t * FORCE_NODE_STRIDE;
            let mut dx = (nodes[tb] + nodes[tb + 2]) - (nodes[sb] + nodes[sb + 2]);
            let mut dy = (nodes[tb + 1] + nodes[tb + 3]) - (nodes[sb + 1] + nodes[sb + 3]);
            if dx == 0.0 {
                dx = lcg.next_jiggle();
            }
            if dy == 0.0 {
                dy = lcg.next_jiggle();
            }
            let len = dx.hypot(dy).max(1e-9);
            let k = ((len - dist) / len) * alpha * strength;
            let bias = (degree[s] as f64) / ((degree[s] + degree[t]).max(1) as f64);
            nodes[tb + 2] -= dx * k * bias;
            nodes[tb + 3] -= dy * k * bias;
            nodes[sb + 2] += dx * k * (1.0 - bias);
            nodes[sb + 3] += dy * k * (1.0 - bias);
        }

        // 3. Positioning forces (`forceX` / `forceY`).
        if let Some((tx, sx)) = opts.pos_x {
            if tx.is_finite() && sx.is_finite() {
                for i in 0..count {
                    let b = i * FORCE_NODE_STRIDE;
                    nodes[b + 2] += (tx - nodes[b]) * sx * alpha;
                }
            }
        }
        if let Some((ty, sy)) = opts.pos_y {
            if ty.is_finite() && sy.is_finite() {
                for i in 0..count {
                    let b = i * FORCE_NODE_STRIDE;
                    nodes[b + 3] += (ty - nodes[b + 1]) * sy * alpha;
                }
            }
        }

        // 4. Circle collision (`forceCollide`) via spatial hash grid.
        if opts.collide_radius > 0.0 && opts.collide_radius.is_finite() {
            apply_collision(nodes, count, opts.collide_radius, opts.collide_strength, &mut lcg);
        }

        // 5. Integrate velocity & apply decay + pins.
        for i in 0..count {
            let b = i * FORCE_NODE_STRIDE;
            if nodes[b + 4].is_finite() {
                nodes[b] = nodes[b + 4];
                nodes[b + 2] = 0.0;
            } else {
                nodes[b + 2] *= opts.velocity_decay;
                nodes[b] += nodes[b + 2];
            }
            if nodes[b + 5].is_finite() {
                nodes[b + 1] = nodes[b + 5];
                nodes[b + 3] = 0.0;
            } else {
                nodes[b + 3] *= opts.velocity_decay;
                nodes[b + 1] += nodes[b + 3];
            }
        }

        // 6. Centering (`forceCenter` shifts mean position without changing velocity).
        if let Some((cx, cy)) = opts.center {
            if cx.is_finite() && cy.is_finite() {
                let (mut sx, mut sy) = (0.0, 0.0);
                for i in 0..count {
                    sx += nodes[i * FORCE_NODE_STRIDE];
                    sy += nodes[i * FORCE_NODE_STRIDE + 1];
                }
                let ox = sx / (count as f64) - cx;
                let oy = sy / (count as f64) - cy;
                for i in 0..count {
                    let b = i * FORCE_NODE_STRIDE;
                    if !nodes[b + 4].is_finite() {
                        nodes[b] -= ox;
                    }
                    if !nodes[b + 5].is_finite() {
                        nodes[b + 1] -= oy;
                    }
                }
            }
        }
    }
    Ok(alpha)
}

fn apply_collision(nodes: &mut [f64], count: usize, radius: f64, strength: f64, lcg: &mut Lcg) {
    let cell = (2.0 * radius).max(1e-6);
    let min_dist = 2.0 * radius;
    let min_dist2 = min_dist * min_dist;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::with_capacity(count);
    for i in 0..count {
        let b = i * FORCE_NODE_STRIDE;
        let gx = ((nodes[b] + nodes[b + 2]) / cell).floor() as i64;
        let gy = ((nodes[b + 1] + nodes[b + 3]) / cell).floor() as i64;
        grid.entry((gx, gy)).or_default().push(i);
    }
    for i in 0..count {
        let ib = i * FORCE_NODE_STRIDE;
        let ix = nodes[ib] + nodes[ib + 2];
        let iy = nodes[ib + 1] + nodes[ib + 3];
        let gx = (ix / cell).floor() as i64;
        let gy = (iy / cell).floor() as i64;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let Some(bucket) = grid.get(&(gx + dx, gy + dy)) else { continue };
                for &j in bucket {
                    if j <= i {
                        continue;
                    }
                    let jb = j * FORCE_NODE_STRIDE;
                    let mut rx = ix - (nodes[jb] + nodes[jb + 2]);
                    let mut ry = iy - (nodes[jb + 1] + nodes[jb + 3]);
                    let mut l2 = rx * rx + ry * ry;
                    if l2 < min_dist2 {
                        if rx == 0.0 {
                            rx = lcg.next_jiggle();
                            l2 += rx * rx;
                        }
                        if ry == 0.0 {
                            ry = lcg.next_jiggle();
                            l2 += ry * ry;
                        }
                        let l = l2.sqrt();
                        let push = 0.5 * ((min_dist - l) / l) * strength;
                        nodes[ib + 2] += rx * push;
                        nodes[ib + 3] += ry * push;
                        nodes[jb + 2] -= rx * push;
                        nodes[jb + 3] -= ry * push;
                    }
                }
            }
        }
    }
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

    #[test]
    fn delaunay_triangulates_square_with_center_and_handles_degenerates() {
        let coords = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 5.0, 5.0];
        let res = delaunay(&coords).unwrap();
        assert_eq!(res.triangles.len(), 4 * 3, "4 triangles around center point");
        assert_eq!(res.hull, vec![0, 1, 2, 3]);

        // Collinear points: no triangles, endpoints as hull.
        let line = delaunay(&[0.0, 0.0, 5.0, 5.0, 10.0, 10.0]).unwrap();
        assert!(line.triangles.is_empty());
        assert_eq!(line.hull, vec![0, 2]);
    }

    #[test]
    fn contours_closes_interior_and_boundary_regions() {
        #[rustfmt::skip]
        let grid = [
            0.0, 0.0, 0.0, 0.0,
            0.0, 5.0, 5.0, 0.0,
            0.0, 5.0, 5.0, 0.0,
            0.0, 0.0, 0.0, 0.0,
        ];
        let bands = contours(&grid, 4, 4, &[2.5, 10.0]).unwrap();
        assert_eq!(bands.len(), 2);
        assert_eq!(bands[0].coordinates.len(), 1, "one closed island at 2.5");
        assert_eq!(bands[0].coordinates[0].len(), 1, "outer ring only");
        assert!(bands[0].coordinates[0][0].len() >= 5);
        assert!(bands[1].coordinates.is_empty(), "nothing >= 10");

        // Boundary-touching plateau still closes cleanly.
        let full = [9.0; 9];
        let full_bands = contours(&full, 3, 3, &[5.0]).unwrap();
        assert_eq!(full_bands[0].coordinates.len(), 1);

        // Donut (high ring surrounding a low center) produces 1 polygon with 2 rings (outer +
        // hole).
        #[rustfmt::skip]
        let donut = [
            0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 8.0, 8.0, 8.0, 0.0,
            0.0, 8.0, 1.0, 8.0, 0.0,
            0.0, 8.0, 8.0, 8.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let donut_bands = contours(&donut, 5, 5, &[4.0]).unwrap();
        assert_eq!(donut_bands[0].coordinates.len(), 1, "one donut polygon");
        assert_eq!(donut_bands[0].coordinates[0].len(), 2, "outer ring + interior hole");
    }

    #[test]
    fn force_step_separates_coincident_nodes_and_respects_pins() {
        // Two unpinned coincident nodes + one pinned node at (100, 50).
        let mut nodes = vec![
            0.0,
            0.0,
            0.0,
            0.0,
            f64::NAN,
            f64::NAN,
            0.0,
            0.0,
            0.0,
            0.0,
            f64::NAN,
            f64::NAN,
            999.0,
            999.0,
            5.0,
            5.0,
            100.0,
            50.0,
        ];
        let links = [0.0, 1.0, 20.0, 0.5];
        let mut opts = ForceOptions::default();
        opts.ticks = 30;
        let alpha = force_step(&mut nodes, &links, &opts).unwrap();
        assert!(alpha < 1.0);
        let dist = (nodes[0] - nodes[6]).hypot(nodes[1] - nodes[7]);
        assert!(dist > 5.0, "repulsion + spring separated coincident nodes: dist={dist}");
        assert_eq!((nodes[12], nodes[13]), (100.0, 50.0), "pinned node stayed fixed");
    }
}
