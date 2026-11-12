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

//! Surface enrichment for Figma-style visuals: per-corner radii, borders, drop shadows,
//! linear gradients, and outlined (stroke-only) boxes.

use image::RgbaImage;

use crate::pixel::corner_radius_from_row_inset_px;
use crate::report::*;
use crate::util::*;

/// Estimates the radius (dp) of one corner (`0` = top-left, `1` = top-right,
/// `2` = bottom-right, `3` = bottom-left) of a surface with pixel bounds `[x0, y0, x1, y1)`.
pub fn estimate_corner_radius_dp(
    img: &RgbaImage,
    px: [u32; 4],
    fill_rgb: u32,
    inv_density: f32,
    corner: usize,
) -> f32 {
    let [x0, y0, x1, y1] = px;
    let bw = x1.saturating_sub(x0);
    let bh = y1.saturating_sub(y0);
    if bw < 6 || bh < 6 {
        return 0.0;
    }
    let (cx, cy, sx, sy): (i64, i64, i64, i64) = match corner {
        0 => (x0 as i64, y0 as i64, 1, 1),
        1 => (x1 as i64 - 1, y0 as i64, -1, 1),
        2 => (x1 as i64 - 1, y1 as i64 - 1, -1, -1),
        _ => (x0 as i64, y1 as i64 - 1, 1, -1),
    };
    let at = |dx: u32, dy: u32| -> u32 {
        pixel_rgb_at(img, (cx + sx * dx as i64) as u32, (cy + sy * dy as i64) as u32)
    };
    let outside_rgb = at(0, 0);
    if max_channel_delta_rgb(outside_rgb, fill_rgb) <= 6 {
        return 0.0;
    }
    let is_inside =
        |c: u32| max_channel_delta_rgb(c, fill_rgb) < max_channel_delta_rgb(c, outside_rgb);
    let max_r = bw.min(bh) / 2;
    let h_inset = (0..=max_r).find(|&d| is_inside(at(d, 0)));
    let v_inset = (0..=max_r).find(|&d| is_inside(at(0, d)));
    let inset = match (h_inset, v_inset) {
        (Some(a), Some(b)) => a.min(b),
        (Some(v), None) | (None, Some(v)) => v,
        (None, None) => max_r,
    };
    if inset == 0 {
        return 0.0;
    }
    let r_px = corner_radius_from_row_inset_px(inset as f32 + 0.5).min(bw.min(bh) as f32 * 0.5);
    round_dp(r_px * inv_density)
}

/// Fills per-corner radii, borders, and shadows for solid surfaces.
pub fn enrich_surfaces(img: &RgbaImage, regions: &mut [SurfaceRegion], inv_density: f32) {
    for r in regions.iter_mut() {
        if r.kind == "divider" || r.gradient.is_some() {
            continue;
        }
        let radii = [0, 1, 2, 3].map(|c| estimate_corner_radius_dp(img, r.px, r.fill_rgb, inv_density, c));
        let min = radii.iter().copied().fold(f32::MAX, f32::min);
        let max = radii.iter().copied().fold(f32::MIN, f32::max);
        if max - min > 1.0 {
            r.radii_dp = Some(radii);
            r.estimated_corner_radius_dp = max;
        }
        if r.border.is_none() {
            r.border = detect_border(img, r, inv_density);
        }
        r.shadow = detect_shadow(img, r, inv_density);
    }
}

/// Samples a 1px ring `offset` pixels outside `px` along the middle 60% of each side.
fn ring_samples(img: &RgbaImage, px: [u32; 4], offset: u32) -> Vec<u32> {
    let [x0, y0, x1, y1] = px;
    let (w, h) = (img.width(), img.height());
    if x0 < offset || y0 < offset || x1 + offset > w || y1 + offset > h {
        return Vec::new();
    }
    let mut out = Vec::new();
    let (bw, bh) = (x1 - x0, y1 - y0);
    for x in (x0 + bw / 5)..(x1 - bw / 5) {
        out.push(pixel_rgb_at(img, x, y0 - offset));
        out.push(pixel_rgb_at(img, x, y1 - 1 + offset));
    }
    for y in (y0 + bh / 5)..(y1 - bh / 5) {
        out.push(pixel_rgb_at(img, x0 - offset, y));
        out.push(pixel_rgb_at(img, x1 - 1 + offset, y));
    }
    out
}

/// Dominant color of one side (`0` top, `1` right, `2` bottom, `3` left) of the ring
/// `offset` pixels outside `px`.
fn side_mode(img: &RgbaImage, px: [u32; 4], offset: u32, side: usize) -> Option<u32> {
    let [x0, y0, x1, y1] = px;
    let (w, h) = (img.width(), img.height());
    if x0 < offset || y0 < offset || x1 + offset > w || y1 + offset > h {
        return None;
    }
    let (bw, bh) = (x1 - x0, y1 - y0);
    let samples: Vec<u32> = match side {
        0 => ((x0 + bw / 5)..(x1 - bw / 5)).map(|x| pixel_rgb_at(img, x, y0 - offset)).collect(),
        2 => ((x0 + bw / 5)..(x1 - bw / 5)).map(|x| pixel_rgb_at(img, x, y1 - 1 + offset)).collect(),
        3 => ((y0 + bh / 5)..(y1 - bh / 5)).map(|y| pixel_rgb_at(img, x0 - offset, y)).collect(),
        _ => ((y0 + bh / 5)..(y1 - bh / 5)).map(|y| pixel_rgb_at(img, x1 - 1 + offset, y)).collect(),
    };
    dominant_mode_rgb(&samples).map(|(m, _)| m)
}

fn ring_mode(img: &RgbaImage, px: [u32; 4], offset: u32) -> Option<u32> {
    let samples = ring_samples(img, px, offset);
    if samples.len() < 16 {
        return None;
    }
    let (mode, _) = dominant_mode_rgb(&samples)?;
    let close = samples.iter().filter(|&&c| max_channel_delta_rgb(c, mode) <= 10).count();
    (close * 10 >= samples.len() * 8).then_some(mode)
}

/// Detects a uniform stroke immediately outside a filled surface.
fn detect_border(img: &RgbaImage, r: &mut SurfaceRegion, inv_density: f32) -> Option<Border> {
    let first = ring_mode(img, r.px, 1)?;
    if max_channel_delta_rgb(first, r.fill_rgb) <= 12 {
        return None;
    }
    let mut width = 1u32;
    while width < 3 {
        match ring_mode(img, r.px, width + 1) {
            Some(c) if max_channel_delta_rgb(c, first) <= 10 => width += 1,
            _ => break,
        }
    }
    // The stroke must differ from what lies just beyond it on every side (otherwise the "ring"
    // is just the gap between neighboring surfaces).
    for side in 0..4 {
        let beyond = side_mode(img, r.px, width + 1, side)?;
        let ring = side_mode(img, r.px, 1, side)?;
        if max_channel_delta_rgb(beyond, first) <= 12 || max_channel_delta_rgb(ring, first) > 10 {
            return None;
        }
    }
    // Expand bounds to include the stroke (CSS border-box sizing).
    let [x0, y0, x1, y1] = r.px;
    r.px = [x0 - width, y0 - width, x1 + width, y1 + width];
    r.bounds_dp = px_to_dp(r.px, inv_density);
    Some(Border { width_dp: round_dp(width as f32 * inv_density), hex: format_hex_rgb(first) })
}

fn luminance(rgb: u32) -> f32 {
    let [r, g, b] = unpack_rgb(rgb);
    0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32
}

/// Mean luminance darkening profile `backdrop - row` for rows outside one horizontal edge.
fn edge_profile(img: &RgbaImage, px: [u32; 4], below: bool, max_rows: u32) -> Option<Vec<f32>> {
    let [x0, y0, x1, y1] = px;
    let (bw, h) = (x1 - x0, img.height());
    let xs: Vec<u32> = ((x0 + bw / 4)..(x1 - bw / 4)).collect();
    if xs.len() < 4 {
        return None;
    }
    let row_lum = |y: u32| xs.iter().map(|&x| luminance(pixel_rgb_at(img, x, y))).sum::<f32>() / xs.len() as f32;
    let mut rows = Vec::new();
    for k in 0..=max_rows {
        let y = if below { y1 + k } else { y0.checked_sub(1 + k)? };
        if y >= h {
            return None;
        }
        rows.push(row_lum(y));
    }
    let backdrop = *rows.last()?;
    Some(rows.iter().map(|l| backdrop - l).collect())
}

/// Number of leading rows with a smoothly decaying darkening of at least 1 luminance level.
fn falloff_len(profile: &[f32]) -> u32 {
    let mut n = 0u32;
    let mut prev = f32::MAX;
    for &d in profile {
        if d < 1.0 || d > prev + 1.5 {
            break;
        }
        prev = d;
        n += 1;
    }
    n
}

/// Estimates a drop shadow from the darkening falloff below and above a surface.
fn detect_shadow(img: &RgbaImage, r: &SurfaceRegion, inv_density: f32) -> Option<Shadow> {
    let max_rows = (24.0 / inv_density).round() as u32;
    let below = edge_profile(img, r.px, true, max_rows)?;
    let peak = below.first().copied().unwrap_or(0.0);
    let n_below = falloff_len(&below);
    if peak < 3.0 || n_below < 3 || (n_below as f32) * inv_density < 1.5 {
        return None;
    }
    let n_above = edge_profile(img, r.px, false, max_rows).map(|p| falloff_len(&p)).unwrap_or(0);
    let blur_px = (n_below + n_above) as f32 / 2.0;
    let y_px = (n_below as f32 - n_above as f32) / 2.0;
    let backdrop_lum = luminance(pixel_rgb_at(
        img,
        (r.px[0] + r.px[2]) / 2,
        (r.px[3] + max_rows).min(img.height() - 1),
    ))
    .max(1.0);
    // Shadows are not measurable on very dark backdrops, and a darkening stronger than ~40%
    // is an adjacent dark element rather than a soft shadow.
    if backdrop_lum < 40.0 {
        return None;
    }
    let alpha = peak / backdrop_lum;
    if alpha > 0.4 {
        return None;
    }
    let alpha = alpha.max(0.02);
    Some(Shadow {
        x_dp: 0.0,
        y_dp: round_dp(y_px * inv_density),
        blur_dp: round_dp(blur_px * inv_density),
        color: format!("rgba(0, 0, 0, {:.2})", alpha),
    })
}

/// Converts pixel bounds `[x0, y0, x1, y1)` to `[x, y, w, h]` dp.
pub fn px_to_dp(px: [u32; 4], inv_density: f32) -> [f32; 4] {
    [
        round_dp(px[0] as f32 * inv_density),
        round_dp(px[1] as f32 * inv_density),
        round_dp((px[2] - px[0]) as f32 * inv_density),
        round_dp((px[3] - px[1]) as f32 * inv_density),
    ]
}

/// Longest near-uniform run `[a, b)` along a line of samples.
fn longest_uniform_run(line: &[u32]) -> (usize, usize) {
    let (mut best_a, mut best_b) = (0, 0);
    let mut start = 0;
    for i in 1..=line.len() {
        if i == line.len() || max_channel_delta_rgb(line[i], line[start]) > 4 {
            if i - start > best_b - best_a {
                best_a = start;
                best_b = i;
            }
            start = i;
        }
    }
    (best_a, best_b)
}

/// Detects linear gradients (vertical or horizontal) made of uniform rows (or columns) whose
/// color changes smoothly and monotonically. Regions overlapping `exclude` (pixel bounds) are
/// skipped.
pub fn detect_gradients(img: &RgbaImage, inv_density: f32, exclude: &[[u32; 4]]) -> Vec<SurfaceRegion> {
    let mut out = Vec::new();
    for vertical in [true, false] {
        let (n_lines, line_len) =
            if vertical { (img.height(), img.width()) } else { (img.width(), img.height()) };
        let min_run = (24.0 / inv_density) as usize;
        let min_extent = (16.0 / inv_density) as u32;
        // (a, b, color) per line.
        let lines: Vec<Option<(usize, usize, u32)>> = (0..n_lines)
            .map(|i| {
                let samples: Vec<u32> = (0..line_len)
                    .map(|j| if vertical { pixel_rgb_at(img, j, i) } else { pixel_rgb_at(img, i, j) })
                    .collect();
                let (a, b) = longest_uniform_run(&samples);
                (b - a >= min_run).then(|| (a, b, samples[(a + b) / 2]))
            })
            .collect();
        let mut i = 0u32;
        while i < n_lines {
            let Some((mut a, mut b, c0)) = lines[i as usize] else {
                i += 1;
                continue;
            };
            let start = i;
            let mut colors = vec![c0];
            let mut j = i + 1;
            while j < n_lines {
                let Some((ja, jb, jc)) = lines[j as usize] else { break };
                let (na, nb) = (a.max(ja), b.min(jb));
                if nb <= na || (nb - na) * 10 < (b - a).min(jb - ja) * 8 {
                    break;
                }
                if max_channel_delta_rgb(jc, *colors.last().unwrap()) > 6 {
                    break;
                }
                a = na;
                b = nb;
                colors.push(jc);
                j += 1;
            }
            let extent = j - start;
            let first = colors[0];
            let last = *colors.last().unwrap();
            let total = max_channel_delta_rgb(first, last);
            let lums: Vec<f32> = colors.iter().map(|&c| luminance(c)).collect();
            let rising = lums.windows(2).filter(|w| w[1] >= w[0] - 0.5).count();
            let falling = lums.windows(2).filter(|w| w[1] <= w[0] + 0.5).count();
            let monotonic = rising.max(falling) * 10 >= lums.len().saturating_sub(1) * 9;
            if extent >= min_extent && total >= 16 && monotonic {
                let px = if vertical {
                    [a as u32, start, b as u32, j]
                } else {
                    [start, a as u32, j, b as u32]
                };
                let overlaps = exclude.iter().any(|e| {
                    px[0] < e[2] && e[0] < px[2] && px[1] < e[3] && e[1] < px[3]
                });
                if !overlaps {
                    let mid = colors[colors.len() / 2];
                    let mut stops = vec![GradientStop { offset: 0.0, hex: format_hex_rgb(first) }];
                    let lerp = |t: f32| -> u32 {
                        let (f, l) = (unpack_rgb(first), unpack_rgb(last));
                        let ch = |k: usize| (f[k] as f32 + (l[k] as f32 - f[k] as f32) * t).round() as u8;
                        pack_rgb(ch(0), ch(1), ch(2))
                    };
                    if max_channel_delta_rgb(mid, lerp(0.5)) > 6 {
                        stops.push(GradientStop { offset: 0.5, hex: format_hex_rgb(mid) });
                    }
                    stops.push(GradientStop { offset: 1.0, hex: format_hex_rgb(last) });
                    out.push(SurfaceRegion {
                        bounds_dp: px_to_dp(px, inv_density),
                        fill_hex: format_hex_rgb(first),
                        estimated_corner_radius_dp: 0.0,
                        kind: "gradient".to_string(),
                        radii_dp: None,
                        gradient: Some(Gradient {
                            angle_deg: if vertical { 180.0 } else { 90.0 },
                            stops,
                        }),
                        border: None,
                        shadow: None,
                        px,
                        fill_rgb: first,
                    });
                }
            }
            i = j.max(i + 1);
        }
    }
    out
}

/// Assembles stroke-only (outlined) boxes from four same-colored thin dividers that close a
/// rectangle, removing those dividers from `regions` and adding a bordered surface.
pub fn assemble_outlined_boxes(img: &RgbaImage, regions: &mut Vec<SurfaceRegion>, inv_density: f32) {
    let tol = (12.0 / inv_density) as i64;
    let thin: Vec<usize> = (0..regions.len()).filter(|&i| regions[i].kind == "divider").collect();
    let horiz: Vec<usize> = thin.iter().copied().filter(|&i| {
        let p = regions[i].px;
        p[2] - p[0] > p[3] - p[1]
    }).collect();
    let vert: Vec<usize> = thin.iter().copied().filter(|&i| !horiz.contains(&i)).collect();
    let mut used = vec![false; regions.len()];
    let mut boxes = Vec::new();
    for &t in &horiz {
        for &bt in &horiz {
            if t == bt || used[t] || used[bt] {
                continue;
            }
            let (tp, bp) = (regions[t].px, regions[bt].px);
            if regions[t].fill_rgb != regions[bt].fill_rgb || bp[1] <= tp[3] + 4 {
                continue;
            }
            if (tp[0] as i64 - bp[0] as i64).abs() > tol || (tp[2] as i64 - bp[2] as i64).abs() > tol {
                continue;
            }
            let near = |v: &SurfaceRegion, x: u32| {
                v.fill_rgb == regions[t].fill_rgb
                    && (v.px[0] as i64 - x as i64).abs() <= tol
                    && v.px[1] as i64 >= tp[1] as i64 - 2
                    && (v.px[3] as i64) <= bp[3] as i64 + 2
                    && (v.px[3] - v.px[1]) as i64 >= (bp[1] - tp[3]) as i64 / 2
            };
            let left = vert.iter().copied().find(|&v| !used[v] && near(&regions[v], tp[0].min(bp[0])));
            let right = vert.iter().copied().find(|&v| {
                !used[v] && near(&regions[v], tp[2].max(bp[2]).saturating_sub(regions[v].px[2] - regions[v].px[0]))
            });
            let (Some(l), Some(r)) = (left, right) else { continue };
            if l == r {
                continue;
            }
            used[t] = true;
            used[bt] = true;
            used[l] = true;
            used[r] = true;
            let px = [
                regions[l].px[0].min(tp[0]),
                tp[1],
                regions[r].px[2].max(tp[2]),
                bp[3],
            ];
            let stroke = (tp[3] - tp[1]).max(1);
            let inner = pixel_rgb_at(img, (px[0] + px[2]) / 2, (px[1] + px[3]) / 2);
            let radius_px = regions[l].px[1].saturating_sub(tp[1]) as f32;
            boxes.push(SurfaceRegion {
                bounds_dp: px_to_dp(px, inv_density),
                fill_hex: format_hex_rgb(inner),
                estimated_corner_radius_dp: round_dp(radius_px * inv_density),
                kind: "outlined".to_string(),
                radii_dp: None,
                gradient: None,
                border: Some(Border {
                    width_dp: round_dp(stroke as f32 * inv_density),
                    hex: regions[t].fill_hex.clone(),
                }),
                shadow: None,
                px,
                fill_rgb: inner,
            });
        }
    }
    let mut idx = 0;
    regions.retain(|_| {
        let keep = !used[idx];
        idx += 1;
        keep
    });
    regions.extend(boxes);
}
