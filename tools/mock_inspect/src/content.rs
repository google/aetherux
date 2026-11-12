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

//! Content detection: backdrop map, image (photographic) regions, text lines with
//! typography metrics, and icons.

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::report::*;
use crate::surfaces::px_to_dp;
use crate::util::*;

/// Font metrics used to convert measured glyph heights into font sizes.
#[derive(Debug, Clone, Copy)]
pub struct FontMetrics {
    pub name: &'static str,
    /// Cap height / em.
    pub cap_ratio: f32,
    /// Ascender (`b`, `d`, `l`) height / em.
    pub asc_ratio: f32,
    /// x-height / em.
    pub x_ratio: f32,
}

/// Built-in metrics table (`--font-family`).
pub const FONT_METRICS: &[FontMetrics] = &[
    FontMetrics { name: "roboto", cap_ratio: 0.711, asc_ratio: 0.75, x_ratio: 0.528 },
    FontMetrics { name: "google-sans", cap_ratio: 0.716, asc_ratio: 0.765, x_ratio: 0.516 },
    FontMetrics { name: "inter", cap_ratio: 0.727, asc_ratio: 0.757, x_ratio: 0.546 },
    FontMetrics { name: "sf-pro", cap_ratio: 0.705, asc_ratio: 0.75, x_ratio: 0.519 },
];

pub fn font_metrics(name: &str) -> FontMetrics {
    let key = name.to_ascii_lowercase().replace([' ', '_'], "-");
    FONT_METRICS.iter().copied().find(|m| m.name == key).unwrap_or(FONT_METRICS[0])
}

/// A detected single line of text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextLine {
    pub bounds_dp: [f32; 4],
    pub font_size_dp: f32,
    /// `400`, `500`, or `700`.
    pub font_weight: u16,
    pub color_hex: String,
    pub backdrop_hex: String,
    pub baseline_dp: f32,
    pub cap_height_dp: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_height_dp: Option<f32>,
    pub glyph_count: usize,
    /// Median stem width / cap height (weight evidence).
    pub stroke_ratio: f32,
    /// Confidence of `font_weight` (low at small pixel sizes).
    pub weight_confidence: f32,
    /// Baseline-to-baseline distance when this line belongs to a multi-line block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height_dp: Option<f32>,
    /// Index of the multi-line block (shared by lines of one paragraph).
    pub block: usize,
    pub confidence: f32,
    #[serde(skip)]
    pub(crate) px: [u32; 4],
}

/// A detected icon (matched asset or unmatched glyph cluster).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IconElement {
    pub bounds_dp: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint_hex: Option<String>,
    #[serde(skip)]
    pub(crate) px: [u32; 4],
}

/// A detected photographic/image region (matched asset or textured area).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageElement {
    pub bounds_dp: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    pub radius_dp: f32,
    /// `cover` when the matched asset's aspect ratio differs from the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    #[serde(skip)]
    pub(crate) px: [u32; 4],
}

/// All content detected in one frame.
#[derive(Debug, Clone, Default)]
pub struct Content {
    pub text_lines: Vec<TextLine>,
    pub icons: Vec<IconElement>,
    pub images: Vec<ImageElement>,
}

fn dp_to_px(b: [f32; 4], density: f32) -> [u32; 4] {
    [
        (b[0] * density).round().max(0.0) as u32,
        (b[1] * density).round().max(0.0) as u32,
        ((b[0] + b[2]) * density).round().max(0.0) as u32,
        ((b[1] + b[3]) * density).round().max(0.0) as u32,
    ]
}

/// Paints solid surface fills (largest first) and gradient rows into a per-pixel backdrop map.
pub fn backdrop_map(img: &RgbaImage, canvas_bg: u32, surfaces: &[SurfaceRegion]) -> Vec<u32> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut map = vec![canvas_bg; w * h];
    let mut order: Vec<&SurfaceRegion> = surfaces.iter().filter(|s| s.kind != "divider").collect();
    order.sort_by_key(|s| std::cmp::Reverse((s.px[2] - s.px[0]) as u64 * (s.px[3] - s.px[1]) as u64));
    for s in order {
        let [x0, y0, x1, y1] = s.px;
        let density = (s.px[2] - s.px[0]) as f32 / s.bounds_dp[2].max(0.01);
        let radii_px = s
            .radii_dp
            .unwrap_or([s.estimated_corner_radius_dp; 4])
            .map(|r| r * density);
        for y in y0..y1.min(h as u32) {
            for x in x0..x1.min(w as u32) {
                if !inside_rounded_rect(x, y, s.px, radii_px) {
                    continue;
                }
                let c = match &s.gradient {
                    Some(g) if g.angle_deg == 180.0 => pixel_rgb_at(img, x0, y),
                    Some(_) => pixel_rgb_at(img, x, y0),
                    None => s.fill_rgb,
                };
                map[y as usize * w + x as usize] = c;
            }
        }
    }
    map
}

/// Whether the pixel center `(x + 0.5, y + 0.5)` lies inside a rounded rect with per-corner
/// radii `[tl, tr, br, bl]` (pixels).
pub fn inside_rounded_rect(x: u32, y: u32, px: [u32; 4], radii: [f32; 4]) -> bool {
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let [x0, y0, x1, y1] = px.map(|v| v as f32);
    let corners = [
        (x0 + radii[0], y0 + radii[0], radii[0], fx < x0 + radii[0] && fy < y0 + radii[0]),
        (x1 - radii[1], y0 + radii[1], radii[1], fx > x1 - radii[1] && fy < y0 + radii[1]),
        (x1 - radii[2], y1 - radii[2], radii[2], fx > x1 - radii[2] && fy > y1 - radii[2]),
        (x0 + radii[3], y1 - radii[3], radii[3], fx < x0 + radii[3] && fy > y1 - radii[3]),
    ];
    for (cx, cy, r, in_corner) in corners {
        if r > 1.0 && in_corner && ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() > r {
            return false;
        }
    }
    true
}

/// Whether a component lies entirely within a rounded corner zone (anti-aliased arc pixels).
fn in_corner_zone(c: &Component, zones: &[[u32; 4]]) -> bool {
    zones.iter().any(|z| c.x0 >= z[0] && c.y0 >= z[1] && c.x1 <= z[2] && c.y1 <= z[3])
}

/// Finds textured (photographic) regions at least 24dp in both dimensions.
pub fn detect_image_regions(img: &RgbaImage, backdrop: &[u32], density: f32) -> Vec<[u32; 4]> {
    let (w, h) = (img.width(), img.height());
    let cell = 6u32;
    let (cw, ch) = (w.div_ceil(cell), h.div_ceil(cell));
    let mut textured = vec![false; (cw * ch) as usize];
    for cy in 0..ch {
        for cx in 0..cw {
            let (px0, py0) = (cx * cell, cy * cell);
            let (px1, py1) = ((px0 + cell).min(w), (py0 + cell).min(h));
            let mut non_bg = 0u32;
            let mut colors: Vec<u32> = Vec::with_capacity(36);
            for y in py0..py1 {
                for x in px0..px1 {
                    let c = pixel_rgb_at(img, x, y);
                    if max_channel_delta_rgb(c, backdrop[(y * w + x) as usize]) > 10 {
                        non_bg += 1;
                    }
                    let [r, g, b] = unpack_rgb(c);
                    let q = ((r as u32 >> 3) << 10) | ((g as u32 >> 3) << 5) | (b as u32 >> 3);
                    if !colors.contains(&q) {
                        colors.push(q);
                    }
                }
            }
            let area = (px1 - px0) * (py1 - py0);
            textured[(cy * cw + cx) as usize] = non_bg * 10 >= area * 9 && colors.len() >= 8;
        }
    }
    let min_px = (24.0 * density) as u32;
    let mut seen = vec![false; textured.len()];
    let mut out = Vec::new();
    for start in 0..textured.len() {
        if !textured[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        let mut cells = 0u32;
        while let Some(i) = stack.pop() {
            let (cx, cy) = (i as u32 % cw, i as u32 / cw);
            cells += 1;
            x0 = x0.min(cx);
            y0 = y0.min(cy);
            x1 = x1.max(cx + 1);
            y1 = y1.max(cy + 1);
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (cx as i32 + dx, cy as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as u32) < cw && (ny as u32) < ch {
                    let ni = (ny as u32 * cw + nx as u32) as usize;
                    if textured[ni] && !seen[ni] {
                        seen[ni] = true;
                        stack.push(ni);
                    }
                }
            }
        }
        let px = [x0 * cell, y0 * cell, (x1 * cell).min(w), (y1 * cell).min(h)];
        let fill = cells as f32 / ((x1 - x0) * (y1 - y0)) as f32;
        if px[2] - px[0] >= min_px && px[3] - px[1] >= min_px && fill >= 0.6 {
            out.push(px);
        }
    }
    out
}

#[derive(Debug, Clone)]
struct Component {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    pixels: Vec<(u32, u32)>,
}

impl Component {
    fn h(&self) -> u32 {
        self.y1 - self.y0
    }
    fn w(&self) -> u32 {
        self.x1 - self.x0
    }
}

fn inside_any(x: u32, y: u32, rects: &[[u32; 4]]) -> bool {
    rects.iter().any(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3])
}

/// 8-connected ink components (pixels contrasting with their backdrop by more than 40).
fn ink_components(img: &RgbaImage, backdrop: &[u32], exclude: &[[u32; 4]]) -> Vec<Component> {
    let (w, h) = (img.width(), img.height());
    let mut ink = vec![false; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if max_channel_delta_rgb(pixel_rgb_at(img, x, y), backdrop[i]) > 40 && !inside_any(x, y, exclude) {
                ink[i] = true;
            }
        }
    }
    let mut seen = vec![false; ink.len()];
    let mut comps = Vec::new();
    for start in 0..ink.len() {
        if !ink[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut c = Component { x0: u32::MAX, y0: u32::MAX, x1: 0, y1: 0, pixels: Vec::new() };
        while let Some(i) = stack.pop() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            c.x0 = c.x0.min(x);
            c.y0 = c.y0.min(y);
            c.x1 = c.x1.max(x + 1);
            c.y1 = c.y1.max(y + 1);
            c.pixels.push((x, y));
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h {
                        let ni = (ny as u32 * w + nx as u32) as usize;
                        if ink[ni] && !seen[ni] {
                            seen[ni] = true;
                            stack.push(ni);
                        }
                    }
                }
            }
        }
        comps.push(c);
    }
    comps
}

struct UnionFind(Vec<usize>);

impl UnionFind {
    fn find(&mut self, i: usize) -> usize {
        let mut r = i;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut j = i;
        while self.0[j] != r {
            let n = self.0[j];
            self.0[j] = r;
            j = n;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.0[ra.max(rb)] = ra.min(rb);
        }
    }
}

fn mode_u32(values: &[u32]) -> Option<u32> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mut best = (0usize, None);
    let mut i = 0;
    while i < sorted.len() {
        let mut j = i;
        while j < sorted.len() && sorted[j] == sorted[i] {
            j += 1;
        }
        if j - i > best.0 {
            best = (j - i, Some(sorted[i]));
        }
        i = j;
    }
    best.1
}

fn median_u32(values: &mut [u32]) -> Option<u32> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

/// Detects text lines and icons. `assets` placements located in this frame become icon or
/// image elements and are excluded from glyph analysis.
pub fn detect_content(
    img: &RgbaImage,
    backdrop: &[u32],
    density: f32,
    assets: &[AssetMatch],
    surfaces: &[SurfaceRegion],
    metrics: FontMetrics,
) -> Content {
    let inv = 1.0 / density;
    let w = img.width();
    let mut content = Content::default();

    // 1. Matched assets.
    let mut exclude: Vec<[u32; 4]> = Vec::new();
    for a in assets.iter().filter(|a| a.is_in_primary_frame()) {
        let px = dp_to_px(a.rendered_bounds_dp, density);
        exclude.push(px);
        if a.role == "icon" {
            content.icons.push(IconElement {
                bounds_dp: a.rendered_bounds_dp,
                asset: Some(a.asset_name.clone()),
                tint_hex: a.tint_hex.clone(),
                px,
            });
        } else {
            let box_aspect = a.rendered_bounds_dp[2] / a.rendered_bounds_dp[3].max(0.01);
            let asset_aspect = a.native_px[0] as f32 / a.native_px[1].max(1) as f32;
            content.images.push(ImageElement {
                bounds_dp: a.rendered_bounds_dp,
                asset: Some(a.asset_name.clone()),
                radius_dp: a.estimated_corner_radius_dp,
                fit: ((box_aspect - asset_aspect).abs() > 0.03).then(|| "cover".to_string()),
                px,
            });
        }
    }

    // 2. Unmatched textured regions.
    for px in detect_image_regions(img, backdrop, density) {
        let overlaps_asset = exclude.iter().any(|e| {
            let ix = px[2].min(e[2]).saturating_sub(px[0].max(e[0]));
            let iy = px[3].min(e[3]).saturating_sub(px[1].max(e[1]));
            (ix * iy) as f32 >= 0.5 * ((px[2] - px[0]) * (px[3] - px[1])) as f32
        });
        if overlaps_asset {
            continue;
        }
        exclude.push(px);
        content.images.push(ImageElement {
            bounds_dp: px_to_dp(px, inv),
            asset: None,
            radius_dp: 0.0,
            fit: None,
            px,
        });
    }

    // 3. Glyph components (ignoring anti-aliased arc pixels at rounded surface corners).
    let mut corner_zones: Vec<[u32; 4]> = Vec::new();
    for sfc in surfaces.iter().filter(|s| s.kind != "divider") {
        let r = sfc.radii_dp.map(|r| r.iter().copied().fold(0.0_f32, f32::max)).unwrap_or(sfc.estimated_corner_radius_dp);
        let rp = (r * density).ceil() as u32 + 2;
        if r < 1.0 {
            continue;
        }
        let [x0, y0, x1, y1] = sfc.px;
        corner_zones.push([x0.saturating_sub(2), y0.saturating_sub(2), x0 + rp, y0 + rp]);
        corner_zones.push([x1.saturating_sub(rp), y0.saturating_sub(2), x1 + 2, y0 + rp]);
        corner_zones.push([x0.saturating_sub(2), y1.saturating_sub(rp), x0 + rp, y1 + 2]);
        corner_zones.push([x1.saturating_sub(rp), y1.saturating_sub(rp), x1 + 2, y1 + 2]);
    }
    let max_h = (64.0 * density) as u32;
    let comps: Vec<Component> = ink_components(img, backdrop, &exclude)
        .into_iter()
        .filter(|c| c.h() >= 2 && c.h() <= max_h && c.w() <= 6 * c.h().max(4) && c.pixels.len() >= 3)
        .filter(|c| !in_corner_zone(c, &corner_zones))
        .collect();
    let n = comps.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| (comps[i].x0, comps[i].y0));
    let mut uf = UnionFind((0..n).collect());
    for (oi, &i) in order.iter().enumerate() {
        let a = &comps[i];
        let gap_max = a.h().max(4);
        for &j in &order[oi + 1..] {
            let b = &comps[j];
            if b.x0 > a.x1 + gap_max {
                break;
            }
            let overlap = a.y1.min(b.y1).saturating_sub(a.y0.max(b.y0));
            let min_h = a.h().min(b.h());
            let similar = a.h().max(b.h()) <= 3 * min_h.max(2);
            if overlap * 2 >= min_h && similar && b.x0 + 1 >= a.x0 {
                uf.union(i, j);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..n {
        let r = uf.find(i);
        groups.entry(r).or_default().push(i);
    }

    // Attach diacritics / dots (small comps directly above a line's glyphs).
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut singles: Vec<usize> = Vec::new();
    for (_, g) in groups {
        if g.len() >= 2 {
            lines.push(g);
        } else {
            singles.push(g[0]);
        }
    }
    let mut leftover = Vec::new();
    for s in singles {
        let c = &comps[s];
        let host = lines.iter_mut().find(|g| {
            let (lx0, lx1) = (g.iter().map(|&i| comps[i].x0).min().unwrap(), g.iter().map(|&i| comps[i].x1).max().unwrap());
            let (ly0, ly1) = (g.iter().map(|&i| comps[i].y0).min().unwrap(), g.iter().map(|&i| comps[i].y1).max().unwrap());
            let lh = ly1 - ly0;
            // Diacritics/dots above glyphs, or punctuation (`.`, `,`) at either end of the line.
            c.h() * 3 <= lh && c.x0 + lh >= lx0 && c.x1 <= lx1 + lh && c.y1 <= ly1 + lh / 4 && c.y0 + lh / 2 >= ly0
        });
        match host {
            Some(g) => g.push(s),
            None => leftover.push(s),
        }
    }

    // 4. Leftover components: icon clusters (merge parts within 2dp) or single-glyph text.
    let gap = (2.0 * density) as u32;
    let mut icon_uf = UnionFind((0..leftover.len()).collect());
    for i in 0..leftover.len() {
        for j in i + 1..leftover.len() {
            let (a, b) = (&comps[leftover[i]], &comps[leftover[j]]);
            let dx = b.x0.saturating_sub(a.x1).max(a.x0.saturating_sub(b.x1));
            let dy = b.y0.saturating_sub(a.y1).max(a.y0.saturating_sub(b.y1));
            if dx <= gap && dy <= gap {
                icon_uf.union(i, j);
            }
        }
    }
    let mut clusters: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..leftover.len() {
        let r = icon_uf.find(i);
        clusters.entry(r).or_default().push(leftover[i]);
    }
    let min_icon = (10.0 * density) as u32;
    let max_icon = (48.0 * density) as u32;
    for (_, cl) in clusters {
        let x0 = cl.iter().map(|&i| comps[i].x0).min().unwrap();
        let y0 = cl.iter().map(|&i| comps[i].y0).min().unwrap();
        let x1 = cl.iter().map(|&i| comps[i].x1).max().unwrap();
        let y1 = cl.iter().map(|&i| comps[i].y1).max().unwrap();
        let (bw, bh) = (x1 - x0, y1 - y0);
        let ink: usize = cl.iter().map(|&i| comps[i].pixels.len()).sum();
        let density_ratio = ink as f32 / (bw * bh).max(1) as f32;
        let aspect = bw as f32 / bh.max(1) as f32;
        let is_icon = bw >= min_icon && bh >= min_icon && bw <= max_icon && bh <= max_icon
            && (0.5..=2.0).contains(&aspect) && (0.08..=0.85).contains(&density_ratio);
        if is_icon {
            let px = [x0, y0, x1, y1];
            let tint = glyph_color(img, backdrop, w, cl.iter().flat_map(|&i| comps[i].pixels.iter().copied()));
            content.icons.push(IconElement {
                bounds_dp: px_to_dp(px, inv),
                asset: None,
                tint_hex: tint.map(format_hex_rgb),
                px,
            });
        } else if cl.len() == 1 && bh as f32 * inv >= 5.0 && bh <= max_icon {
            lines.push(cl);
        }
    }

    // 5. Text line metrics.
    let mut text_lines: Vec<TextLine> = Vec::new();
    for g in lines {
        let cs: Vec<&Component> = g.iter().map(|&i| &comps[i]).collect();
        let x0 = cs.iter().map(|c| c.x0).min().unwrap();
        let y0 = cs.iter().map(|c| c.y0).min().unwrap();
        let x1 = cs.iter().map(|c| c.x1).max().unwrap();
        let y1 = cs.iter().map(|c| c.y1).max().unwrap();
        let line_h = y1 - y0;
        // Metrics use "solid" pixels (>= 50% of the line's peak contrast) so faint
        // anti-aliased rows above and below each glyph do not inflate heights.
        let delta_at = |x: u32, y: u32| max_channel_delta_rgb(pixel_rgb_at(img, x, y), backdrop[(y * w + x) as usize]);
        let peak = cs.iter().flat_map(|c| c.pixels.iter()).map(|&(x, y)| delta_at(x, y)).max().unwrap_or(255);
        let solid_min = (peak + 1) / 2;
        let solid: Vec<(u32, u32, Vec<(u32, u32)>)> = cs
            .iter()
            .map(|c| {
                let px: Vec<(u32, u32)> = c.pixels.iter().copied().filter(|&(x, y)| delta_at(x, y) >= solid_min).collect();
                let sy0 = px.iter().map(|p| p.1).min().unwrap_or(c.y0);
                let sy1 = px.iter().map(|p| p.1 + 1).max().unwrap_or(c.y1);
                (sy0, sy1, px)
            })
            .collect();
        let sh = |i: usize| solid[i].1 - solid[i].0;
        let main: Vec<usize> = (0..cs.len()).filter(|&i| sh(i) * 3 > line_h).collect();
        let baseline = mode_u32(&main.iter().map(|&i| solid[i].1).collect::<Vec<_>>()).unwrap_or(y1);
        let on_base: Vec<usize> = main.iter().copied().filter(|&i| solid[i].1.abs_diff(baseline) <= 1).collect();
        // Flat-bottomed glyphs sit on the true baseline; round ones overshoot below it.
        let baseline = on_base.iter().map(|&i| solid[i].1).min().unwrap_or(baseline);
        let tallest = on_base.iter().map(|&i| sh(i)).max().unwrap_or(line_h);
        // Cap height: the lowest top among clearly tall glyphs (>= 89.5% of the tallest) so `t`
        // is excluded and overshooting round tops (`O`, `0`) do not inflate it.
        let tall_tops: Vec<u32> = on_base.iter().copied().filter(|&i| sh(i) * 1000 >= tallest * 895).map(|i| solid[i].0).collect();
        let cap_top = tall_tops.iter().copied().max().unwrap_or(y0);
        let short: Vec<u32> = on_base.iter().copied().filter(|&i| sh(i) * 100 < tallest * 80).map(|i| solid[i].0).collect();
        let x_top = mode_u32(&short);
        let tall_px = baseline.saturating_sub(cap_top).max(1) as f32;
        let x_px = x_top.map(|t| baseline.saturating_sub(t) as f32);
        let n_short = short.len();
        // Tall glyphs are caps/digits or ascenders; the x-height ratio tells them apart.
        let tall_is_ascender = x_px.is_some_and(|x| n_short >= 2 && x / tall_px < (metrics.x_ratio / metrics.cap_ratio + metrics.x_ratio / metrics.asc_ratio) / 2.0);
        let cap_px = if tall_is_ascender { tall_px * metrics.cap_ratio / metrics.asc_ratio } else { tall_px };
        let font_tall = cap_px * inv / metrics.cap_ratio;
        let font_size = match x_px {
            Some(x) if n_short >= 3 => {
                let font_x = x * inv / metrics.x_ratio;
                if (font_tall - font_x).abs() / font_x > 0.06 { font_x } else { (font_tall + font_x) / 2.0 }
            }
            _ => font_tall,
        };
        let font_size_dp = (font_size * 2.0).round() / 2.0;
        // Punctuation-only runs (ellipses, separator dots) carry no usable typography.
        if tall_px * inv < 4.0 {
            continue;
        }
        // Hairline slivers (anti-aliased vertical edges of surfaces) are not glyphs.
        if cs.len() == 1 && ((x1 - x0) as f32) * inv < 2.0 {
            continue;
        }

        // Stroke width: median horizontal ink run inside the line's middle band.
        let band_top = x_top.unwrap_or(cap_top) + (baseline.saturating_sub(x_top.unwrap_or(cap_top))) / 4;
        let band_bot = baseline.saturating_sub((baseline.saturating_sub(x_top.unwrap_or(cap_top))) / 4);
        let mut runs: Vec<u32> = Vec::new();
        for (_, _, spx) in &solid {
            let mut rows: std::collections::BTreeMap<u32, Vec<u32>> = std::collections::BTreeMap::new();
            for &(x, y) in spx {
                if y >= band_top && y < band_bot.max(band_top + 1) {
                    rows.entry(y).or_default().push(x);
                }
            }
            for (_, mut xs) in rows {
                xs.sort_unstable();
                let mut run = 1u32;
                for k in 1..xs.len() {
                    if xs[k] == xs[k - 1] + 1 {
                        run += 1;
                    } else {
                        runs.push(run);
                        run = 1;
                    }
                }
                runs.push(run);
            }
        }
        // Vertical stems are the shortest horizontal runs; curves and crossbars are longer.
        runs.sort_unstable();
        let stroke = runs.get(runs.len() / 4).copied().unwrap_or(1) as f32;
        let ratio = stroke / cap_px.max(1.0);
        let font_weight = if ratio < 0.135 { 400 } else if ratio < 0.185 { 500 } else { 700 };
        // Stems narrower than ~2.5px cannot separate weights reliably.
        let weight_confidence = if stroke >= 2.5 || cap_px >= 20.0 { 0.8 } else { 0.4 };

        let color = glyph_color(img, backdrop, w, cs.iter().flat_map(|c| c.pixels.iter().copied()));
        let px = [x0, y0, x1, y1];
        let bd = backdrop[(((y0 + y1) / 2) * w + (x0 + x1) / 2) as usize];
        text_lines.push(TextLine {
            bounds_dp: px_to_dp(px, inv),
            font_size_dp,
            font_weight,
            color_hex: color.map(format_hex_rgb).unwrap_or_else(|| "#000000".into()),
            backdrop_hex: format_hex_rgb(bd),
            baseline_dp: round_dp(baseline as f32 * inv),
            cap_height_dp: round_dp(cap_px * inv),
            x_height_dp: x_px.map(|v| round_dp(v * inv)),
            glyph_count: cs.len(),
            stroke_ratio: round_dp(ratio),
            weight_confidence,
            line_height_dp: None,
            block: 0,
            confidence: if cs.len() >= 3 { 0.9 } else if cs.len() == 2 { 0.7 } else { 0.4 },
            px,
        });
    }
    text_lines.sort_by_key(|t| (t.px[1], t.px[0]));

    // 6. Blocks: consecutive lines sharing a left edge (or center), style, and tight spacing.
    let mut block = 0usize;
    for i in 0..text_lines.len() {
        if i == 0 {
            text_lines[i].block = 0;
            continue;
        }
        let (prev, cur) = (&text_lines[i - 1], &text_lines[i]);
        let same_left = (prev.bounds_dp[0] - cur.bounds_dp[0]).abs() <= 2.0;
        let same_center = ((prev.bounds_dp[0] + prev.bounds_dp[2] / 2.0) - (cur.bounds_dp[0] + cur.bounds_dp[2] / 2.0)).abs() <= 2.0;
        let pitch = cur.baseline_dp - prev.baseline_dp;
        let tight = pitch > 0.0 && pitch <= prev.font_size_dp.max(cur.font_size_dp) * 1.8;
        let same_style = (prev.font_size_dp - cur.font_size_dp).abs() <= 1.0 && prev.color_hex == cur.color_hex;
        if (same_left || same_center) && tight && same_style {
            let lh = round_dp(pitch);
            text_lines[i - 1].line_height_dp.get_or_insert(lh);
            text_lines[i].line_height_dp = Some(lh);
        } else {
            block += 1;
        }
        text_lines[i].block = block;
    }

    content.text_lines = text_lines;
    content.icons.sort_by_key(|i| (i.px[1], i.px[0]));
    content.images.sort_by_key(|i| (i.px[1], i.px[0]));
    content
}

/// Dominant color among the highest-contrast pixels of a glyph set.
fn glyph_color(
    img: &RgbaImage,
    backdrop: &[u32],
    w: u32,
    pixels: impl Iterator<Item = (u32, u32)>,
) -> Option<u32> {
    let samples: Vec<(u32, i32)> = pixels
        .map(|(x, y)| {
            let c = pixel_rgb_at(img, x, y);
            (c, max_channel_delta_rgb(c, backdrop[(y * w + x) as usize]))
        })
        .collect();
    let max_d = samples.iter().map(|s| s.1).max()?;
    let strong: Vec<u32> = samples.iter().filter(|s| s.1 * 100 >= max_d * 85).map(|s| s.0).collect();
    dominant_mode_rgb(&strong).map(|(c, _)| c)
}
