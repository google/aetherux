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

//! Zero-third-party-dependency 2D geometry and layout kernels for standalone D3-Live hosts:
//!
//! 1. [`point_in_path`] / [`point_in_svg_path`] — exact nonzero / even-odd hit testing over 2D
//!    paths, plus [`flatten_svg_path`] for polygonal hit outlines.
//! 2. [`delaunay`] — 2D Bowyer-Watson Delaunay triangulation and CCW convex hull.
//! 3. [`contours`] — Marching-squares closed contour MultiPolygons over a 2D scalar grid.
//! 4. [`force`] — a bit-exact port of `d3-force` simulation ticks and the `d3-quadtree` operations
//!    they use.
//!
//! [`wire`] holds the byte-level entry points hosts bind as JS globals.

#![forbid(unsafe_code)]

pub mod force;
#[cfg(test)]
mod force_goldens;
pub mod wire;

use std::collections::HashMap;

use chart_live_scene::{parse_path, Segment};

/// Maximum points accepted by [`delaunay`].
pub const MAX_KERNEL_POINTS: usize = 100_000;
/// Maximum scalar grid cells accepted by [`contours`].
pub const MAX_CONTOUR_CELLS: usize = 1_000_000;

// =============================================================================
// 1. Point-in-path & SVG outline flattening
// =============================================================================

/// One absolute 2D path command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathSeg {
    MoveTo(f64, f64),
    LineTo(f64, f64),
    QuadTo(f64, f64, f64, f64),
    CubicTo(f64, f64, f64, f64, f64, f64),
    ClosePath,
}

impl From<Segment> for PathSeg {
    fn from(seg: Segment) -> Self {
        match seg {
            Segment::MoveTo(x, y) => Self::MoveTo(x, y),
            Segment::LineTo(x, y) => Self::LineTo(x, y),
            Segment::QuadTo(cx, cy, x, y) => Self::QuadTo(cx, cy, x, y),
            Segment::CubicTo(c1x, c1y, c2x, c2y, x, y) => Self::CubicTo(c1x, c1y, c2x, c2y, x, y),
            Segment::Close => Self::ClosePath,
        }
    }
}

const MAX_CURVE_SUBDIV_DEPTH: u8 = 6;
const FLATNESS_TOL_SQ: f64 = 0.0025; // (0.05 px)^2
const EDGE_EPS: f64 = 1e-7;

/// Tests whether `(px, py)` lies inside or on the boundary of `segs` under either `"evenodd"`
/// (`evenodd = true`) or `"nonzero"` (`false`) fill rules.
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
            let side = (x1 - x0) * (py - y0) - (px - x0) * (y1 - y0);
            if upward {
                if side > 0.0 {
                    winding += 1;
                }
            } else if side < 0.0 {
                winding -= 1;
            }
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
                flatten_quad(cx, cy, cpx, cpy, x, y, 0, FLATNESS_TOL_SQ, &mut |nx, ny| {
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
                flatten_cubic(
                    cx,
                    cy,
                    c1x,
                    c1y,
                    c2x,
                    c2y,
                    x,
                    y,
                    0,
                    FLATNESS_TOL_SQ,
                    &mut |nx, ny| {
                        add_edge(prev.0, prev.1, nx, ny);
                        prev = (nx, ny);
                    },
                );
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
    if !px.is_finite() || !py.is_finite() || d.is_empty() {
        return false;
    }
    let segs: Vec<PathSeg> = parse_path(d).into_iter().map(PathSeg::from).collect();
    point_in_path(&segs, px, py, evenodd)
}

/// Flattens the primary subpath of an SVG path string (`d`) into `[x0, y0, x1, y1, ...]` with a
/// hit-testing flatness tolerance (`tol_px`, e.g. `0.75`), returning `(coords, closed)`.
pub fn flatten_svg_path(d: &str, tol_px: f64) -> (Vec<f64>, bool) {
    let parsed = parse_path(d);
    if parsed.is_empty() {
        return (Vec::new(), false);
    }
    let tol_sq = tol_px.max(0.05).powi(2);
    let mut coords = Vec::new();
    let mut closed = false;
    let mut cur: Option<(f64, f64)> = None;
    let mut sub_start: Option<(f64, f64)> = None;
    let mut started = false;

    for seg in parsed {
        match seg {
            Segment::MoveTo(x, y) => {
                if started {
                    // Keep the primary subpath for single-outline hit polygons; multi-subpath
                    // shapes (donuts/holes) can still use `point_in_svg_path` directly when needed.
                    break;
                }
                started = true;
                sub_start = Some((x, y));
                cur = Some((x, y));
                coords.push(x);
                coords.push(y);
            }
            Segment::LineTo(x, y) => {
                if !started {
                    started = true;
                    sub_start = Some((x, y));
                }
                cur = Some((x, y));
                coords.push(x);
                coords.push(y);
            }
            Segment::QuadTo(cpx, cpy, x, y) => {
                let (cx, cy) = cur.unwrap_or((cpx, cpy));
                if !started {
                    started = true;
                    sub_start = Some((cx, cy));
                    coords.push(cx);
                    coords.push(cy);
                }
                flatten_quad(cx, cy, cpx, cpy, x, y, 0, tol_sq, &mut |nx, ny| {
                    coords.push(nx);
                    coords.push(ny);
                });
                cur = Some((x, y));
            }
            Segment::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                let (cx, cy) = cur.unwrap_or((c1x, c1y));
                if !started {
                    started = true;
                    sub_start = Some((cx, cy));
                    coords.push(cx);
                    coords.push(cy);
                }
                flatten_cubic(cx, cy, c1x, c1y, c2x, c2y, x, y, 0, tol_sq, &mut |nx, ny| {
                    coords.push(nx);
                    coords.push(ny);
                });
                cur = Some((x, y));
            }
            Segment::Close => {
                closed = true;
                if let Some((sx, sy)) = sub_start {
                    cur = Some((sx, sy));
                }
            }
        }
    }
    if !closed {
        if let (Some((sx, sy)), Some((cx, cy))) = (sub_start, cur) {
            if coords.len() >= 6 && (cx - sx).hypot(cy - sy) <= 1e-3 {
                closed = true;
            }
        }
    }
    // Drop duplicate closing vertex if identical to start (`chart_scene::hit` closes implicitly).
    if closed && coords.len() >= 6 {
        let n = coords.len();
        if (coords[n - 2] - coords[0]).hypot(coords[n - 1] - coords[1]) <= 1e-4 {
            coords.truncate(n - 2);
        }
    }
    (coords, closed)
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

#[allow(clippy::too_many_arguments)]
fn flatten_quad(
    x0: f64,
    y0: f64,
    cx: f64,
    cy: f64,
    x1: f64,
    y1: f64,
    depth: u8,
    tol_sq: f64,
    emit: &mut impl FnMut(f64, f64),
) {
    if depth < MAX_CURVE_SUBDIV_DEPTH {
        let mx = 0.5 * (x0 + x1);
        let my = 0.5 * (y0 + y1);
        let dx = cx - mx;
        let dy = cy - my;
        if dx * dx + dy * dy > tol_sq {
            let q0x = 0.5 * (x0 + cx);
            let q0y = 0.5 * (y0 + cy);
            let q1x = 0.5 * (cx + x1);
            let q1y = 0.5 * (cy + y1);
            let midx = 0.5 * (q0x + q1x);
            let midy = 0.5 * (q0y + q1y);
            flatten_quad(x0, y0, q0x, q0y, midx, midy, depth + 1, tol_sq, emit);
            flatten_quad(midx, midy, q1x, q1y, x1, y1, depth + 1, tol_sq, emit);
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
    tol_sq: f64,
    emit: &mut impl FnMut(f64, f64),
) {
    if depth < MAX_CURVE_SUBDIV_DEPTH {
        let ux = 3.0 * c1x - 2.0 * x0 - x1;
        let uy = 3.0 * c1y - 2.0 * y0 - y1;
        let vx = 3.0 * c2x - 2.0 * x1 - x0;
        let vy = 3.0 * c2y - 2.0 * y1 - y0;
        if ux.max(vx).powi(2) + uy.max(vy).powi(2) > 16.0 * tol_sq {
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
            flatten_cubic(x0, y0, x01, y01, x012, y012, midx, midy, depth + 1, tol_sq, emit);
            flatten_cubic(midx, midy, x123, y123, x23, y23, x1, y1, depth + 1, tol_sq, emit);
            return;
        }
    }
    emit(x1, y1);
}

// =============================================================================
// 2. Delaunay triangulation + convex hull
// =============================================================================

/// Result of [`delaunay`]: CCW triangle index triples and CCW convex hull vertex indices into the
/// input `(x, y)` point array.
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

/// Computes the 2D Delaunay triangulation and CCW convex hull of `coords` (`[x0, y0, x1, y1,
/// ...]`).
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

/// One threshold's contour geometry, matching `d3-contour`'s GeoJSON `MultiPolygon`
/// (`coordinates[polygon][ring][[x, y]]`).
#[derive(Debug, Clone, PartialEq)]
pub struct ContourBand {
    pub value: f64,
    pub coordinates: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Computes closed marching-squares contour polygons over a `width × height` scalar grid for each
/// threshold in `thresholds`.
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

/// Lattice id of a marching-squares edge midpoint in doubled grid coordinates,
/// so rings stitch on topology (like d3-contour), never on smoothed positions.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct EdgeKey(i64, i64);

type ContourPoint = (EdgeKey, [f64; 2]);

fn contour_for_threshold(
    values: &[f64],
    width: usize,
    height: usize,
    t: f64,
) -> Vec<Vec<Vec<[f64; 2]>>> {
    let w = width as isize;
    let h = height as isize;
    // Samples live at cell centers `(gx + 0.5, gy + 0.5)`; the grid is padded by
    // one `-inf` cell on every side. `NaN` reads as `-inf` and `±inf` is kept
    // (d3-contour's `valid` / `above`).
    let sample = |gx: isize, gy: isize| -> f64 {
        if gx < 0 || gy < 0 || gx >= w || gy >= h {
            f64::NEG_INFINITY
        } else {
            let v = values[(gy as usize) * width + (gx as usize)];
            if v.is_nan() {
                f64::NEG_INFINITY
            } else {
                v
            }
        }
    };
    // d3-contour's `smooth1`: offset of the crossing from sample `a` toward `b`.
    let offset = |a: f64, b: f64| -> f64 {
        let num = t - a;
        let den = b - a;
        let d = if num.is_finite() || den.is_finite() {
            num / den
        } else {
            num.signum() / den.signum()
        };
        if d.is_nan() {
            0.5
        } else {
            d
        }
    };
    let clamp_pt =
        |x: f64, y: f64| -> [f64; 2] { [x.clamp(0.0, width as f64), y.clamp(0.0, height as f64)] };

    // Directed segments keeping high (`>= t`) values on a fixed side.
    let mut segments: Vec<(ContourPoint, ContourPoint)> = Vec::new();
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
            // Crossings on the grid boundary stay at the unsmoothed midpoint (`0`
            // or `width` / `height`), like d3-contour.
            let x_edge = gx < 0 || gx + 1 >= w;
            let y_edge = gy < 0 || gy + 1 >= h;
            let (ix, iy) = (2 * gx as i64, 2 * gy as i64);
            let top = || -> ContourPoint {
                let dx = if x_edge { 0.5 } else { offset(v0, v1) };
                (EdgeKey(ix + 2, iy + 1), clamp_pt(x0 + dx, y0))
            };
            let right = || -> ContourPoint {
                let dy = if y_edge { 0.5 } else { offset(v1, v2) };
                (EdgeKey(ix + 3, iy + 2), clamp_pt(x0 + 1.0, y0 + dy))
            };
            let bottom = || -> ContourPoint {
                let dx = if x_edge { 0.5 } else { offset(v3, v2) };
                (EdgeKey(ix + 2, iy + 3), clamp_pt(x0 + dx, y0 + 1.0))
            };
            let left = || -> ContourPoint {
                let dy = if y_edge { 0.5 } else { offset(v0, v3) };
                (EdgeKey(ix + 1, iy + 2), clamp_pt(x0, y0 + dy))
            };

            // Saddles (5, 10) always separate the two high corners, matching
            // d3-contour's fixed case table.
            match mask {
                1 => segments.push((left(), top())),
                2 => segments.push((top(), right())),
                3 => segments.push((left(), right())),
                4 => segments.push((right(), bottom())),
                5 => {
                    segments.push((left(), top()));
                    segments.push((right(), bottom()));
                }
                6 => segments.push((top(), bottom())),
                7 => segments.push((left(), bottom())),
                8 => segments.push((bottom(), left())),
                9 => segments.push((bottom(), top())),
                10 => {
                    segments.push((top(), right()));
                    segments.push((bottom(), left()));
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

    // Every lattice edge starts exactly one segment, so stitching is exact.
    let mut adj: HashMap<EdgeKey, usize> = HashMap::with_capacity(segments.len());
    for (idx, (start, _)) in segments.iter().enumerate() {
        adj.insert(start.0, idx);
    }
    let mut used = vec![false; segments.len()];
    let mut outer_rings: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut hole_rings: Vec<Vec<[f64; 2]>> = Vec::new();

    for i in 0..segments.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut ring = vec![segments[i].0 .1, segments[i].1 .1];
        let start_key = segments[i].0 .0;
        let mut cur_key = segments[i].1 .0;
        let mut closed = cur_key == start_key;
        while !closed {
            let Some(&j) = adj.get(&cur_key) else { break };
            if used[j] {
                break;
            }
            used[j] = true;
            ring.push(segments[j].1 .1);
            cur_key = segments[j].1 .0;
            closed = cur_key == start_key;
        }
        if !closed || ring.len() < 4 {
            continue;
        }
        if let Some(&first) = ring.first() {
            if let Some(last) = ring.last_mut() {
                *last = first;
            }
        }
        // Standard shoelace area: outer rings come out negative (clockwise in
        // math axes, positive `d3.polygonArea`) and holes positive, exactly as
        // d3-contour emits them.
        let area = signed_ring_area(&ring);
        if area < 0.0 {
            outer_rings.push(ring);
        } else if area > 0.0 {
            hole_rings.push(ring);
        }
    }

    let mut polygons: Vec<Vec<Vec<[f64; 2]>>> = outer_rings.into_iter().map(|r| vec![r]).collect();
    // Attach each hole to the smallest outer ring that contains it (d3-contour's
    // `contains`: the first hole vertex not on the ring decides).
    for hole in hole_rings {
        let mut best: Option<(usize, f64)> = None;
        for (pi, poly) in polygons.iter().enumerate() {
            if ring_contains_ring(&poly[0], &hole) {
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

/// d3-contour's `ringContains`: `1` inside, `-1` outside, `0` on the boundary.
fn ring_contains_point(ring: &[[f64; 2]], pt: [f64; 2]) -> i8 {
    let (x, y) = (pt[0], pt[1]);
    let n = ring.len();
    let mut contains: i8 = -1;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (xi, yi) = (ring[i][0], ring[i][1]);
        let (xj, yj) = (ring[j][0], ring[j][1]);
        let collinear = (xj - xi) * (y - yi) == (x - xi) * (yj - yi);
        let within = |p: f64, q: f64, r: f64| (p <= q && q <= r) || (r <= q && q <= p);
        let on_segment =
            collinear && if xi == xj { within(yi, y, yj) } else { within(xi, x, xj) };
        if on_segment {
            return 0;
        }
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            contains = -contains;
        }
        j = i;
    }
    contains
}

fn ring_contains_ring(ring: &[[f64; 2]], hole: &[[f64; 2]]) -> bool {
    for &p in hole {
        match ring_contains_point(ring, p) {
            0 => continue,
            c => return c == 1,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_in_path_and_flatten_svg_path_handle_winding_curves_and_arcs() {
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
        assert!(point_in_path(&same_winding, 10.0, 10.0, false));
        assert!(!point_in_path(&same_winding, 10.0, 10.0, true));
        assert!(point_in_path(&same_winding, 2.0, 10.0, true));
        assert!(point_in_path(&same_winding, 0.0, 10.0, false));

        let circle_d = "M 50 10 A 40 40 0 1 0 50 90 A 40 40 0 1 0 50 10 Z";
        assert!(point_in_svg_path(circle_d, 50.0, 50.0, false));
        assert!(!point_in_svg_path(circle_d, 12.0, 12.0, false));

        let (poly, closed) = flatten_svg_path(circle_d, 0.75);
        assert!(closed);
        assert!(poly.len() >= 16);
        assert!(chart_live_scene::hit::contains(10.0, 10.0, 80.0, 80.0, &poly, 0.0, 50.0, 50.0));
        assert!(!chart_live_scene::hit::contains(10.0, 10.0, 80.0, 80.0, &poly, 0.0, 12.0, 12.0));
    }

    /// Rings as point cycles starting at their smallest point (closing point dropped), with
    /// polygons sorted, so output compares independently of traversal start and polygon order.
    fn canonical_bands(polys: &[Vec<Vec<[f64; 2]>>]) -> Vec<Vec<Vec<[f64; 2]>>> {
        let mut out: Vec<Vec<Vec<[f64; 2]>>> = polys
            .iter()
            .map(|poly| {
                poly.iter()
                    .map(|ring| {
                        let pts = &ring[..ring.len() - 1];
                        let start = (0..pts.len())
                            .min_by(|&a, &b| {
                                pts[a][0].total_cmp(&pts[b][0]).then(pts[a][1].total_cmp(&pts[b][1]))
                            })
                            .unwrap();
                        pts[start..].iter().chain(&pts[..start]).copied().collect()
                    })
                    .collect()
            })
            .collect();
        out.sort_by(|a, b| {
            a[0][0][0].total_cmp(&b[0][0][0]).then(a[0][0][1].total_cmp(&b[0][0][1]))
        });
        out
    }

    fn assert_rings_match(actual: &[Vec<Vec<[f64; 2]>>], expected: &[&[[f64; 2]]]) {
        let got = canonical_bands(actual);
        let want = canonical_bands(
            &expected.iter().map(|ring| vec![ring.to_vec()]).collect::<Vec<_>>(),
        );
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (g, w) in got.iter().zip(&want) {
            assert_eq!(g.len(), w.len(), "{got:?}");
            for (gr, wr) in g.iter().zip(w) {
                assert_eq!(gr.len(), wr.len(), "{got:?} vs {want:?}");
                for (gp, wp) in gr.iter().zip(wr) {
                    assert!(
                        (gp[0] - wp[0]).abs() < 1e-12 && (gp[1] - wp[1]).abs() < 1e-12,
                        "{got:?} vs {want:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn contours_match_d3_contour_coordinates_orientation_and_saddles() {
        // Expected rings are real `d3.contours()` output (d3-contour v4).
        #[rustfmt::skip]
        let island = [
            0.0, 0.0, 0.0, 0.0,
            0.0, 5.0, 5.0, 0.0,
            0.0, 5.0, 5.0, 0.0,
            0.0, 0.0, 0.0, 0.0,
        ];
        let bands = contours(&island, 4, 4, &[2.5]).unwrap();
        assert_rings_match(
            &bands[0].coordinates,
            &[&[
                [3.0, 2.5], [3.0, 1.5], [2.5, 1.0], [1.5, 1.0], [1.0, 1.5], [1.0, 2.5],
                [1.5, 3.0], [2.5, 3.0], [3.0, 2.5],
            ]],
        );
        // Outer rings wind like d3-contour: negative shoelace area (positive `d3.polygonArea`).
        assert!(signed_ring_area(&bands[0].coordinates[0][0]) < 0.0);

        // A plateau touching every edge keeps its boundary crossings unsmoothed at 0 / size.
        let plateau = contours(&[9.0; 9], 3, 3, &[5.0]).unwrap();
        assert_rings_match(
            &plateau[0].coordinates,
            &[&[
                [3.0, 2.5], [3.0, 1.5], [3.0, 0.5], [2.5, 0.0], [1.5, 0.0], [0.5, 0.0],
                [0.0, 0.5], [0.0, 1.5], [0.0, 2.5], [0.5, 3.0], [1.5, 3.0], [2.5, 3.0],
                [3.0, 2.5],
            ]],
        );

        // Checkerboard saddles separate the high corners, exactly like d3-contour's case table.
        let saddles = contours(&[9.0, 0.0, 9.0, 0.0, 9.0, 0.0], 3, 2, &[5.0]).unwrap();
        let a = 0.944_444_444_444_444_4;
        let b = 2.055_555_555_555_555_4;
        let c = 1.944_444_444_444_444_6;
        let d = 1.055_555_555_555_555_6;
        assert_rings_match(
            &saddles[0].coordinates,
            &[
                &[[a, 0.5], [0.5, 0.0], [0.0, 0.5], [0.5, a], [a, 0.5]],
                &[[3.0, 0.5], [2.5, 0.0], [b, 0.5], [2.5, a], [3.0, 0.5]],
                &[[c, 1.5], [1.5, d], [d, 1.5], [1.5, 2.0], [c, 1.5]],
            ],
        );
    }

    #[test]
    fn delaunay_and_contours_match_reference_invariants() {
        let coords = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0, 5.0, 5.0];
        let del = delaunay(&coords).unwrap();
        assert_eq!(del.triangles.len(), 12);
        assert_eq!(del.hull, vec![0, 1, 2, 3]);

        #[rustfmt::skip]
        let donut = [
            0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 8.0, 8.0, 8.0, 0.0,
            0.0, 8.0, 1.0, 8.0, 0.0,
            0.0, 8.0, 8.0, 8.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let bands = contours(&donut, 5, 5, &[4.0]).unwrap();
        assert_eq!(bands[0].coordinates.len(), 1);
        assert_eq!(bands[0].coordinates[0].len(), 2);
    }
}
