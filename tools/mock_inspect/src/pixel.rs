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

//! Canvas, band, surface, and foreground-color detection.

use std::collections::HashMap;

use image::RgbaImage;

use crate::report::*;
use crate::util::*;

pub(crate) fn detect_layout_bands(
    img: &RgbaImage,
    canvas_bg_rgb: u32,
    inv_density: f32,
) -> Vec<LayoutBand> {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return Vec::new();
    }

    struct RowStat {
        active: bool,
        min_x: u32,
        max_x: u32,
        mode_rgb: u32,
    }

    let mut rows = Vec::with_capacity(h as usize);
    let mut row_buf = Vec::with_capacity(w as usize);
    for y in 0..h {
        row_buf.clear();
        let mut min_x = w;
        let mut max_x = 0u32;
        let mut non_bg_count = 0u32;
        for x in 0..w {
            let c = pixel_rgb_at(img, x, y);
            row_buf.push(c);
            if max_channel_delta_rgb(c, canvas_bg_rgb) > 10 {
                non_bg_count += 1;
                min_x = min_x.min(x);
                max_x = max_x.max(x + 1);
            }
        }
        let mode_rgb = dominant_mode_rgb(&row_buf).map(|(c, _)| c).unwrap_or(canvas_bg_rgb);
        rows.push(RowStat {
            active: non_bg_count >= 2,
            min_x: if non_bg_count >= 2 { min_x } else { 0 },
            max_x: if non_bg_count >= 2 { max_x } else { w },
            mode_rgb,
        });
    }

    let mut bands = Vec::new();
    let mut y = 0usize;
    while y < h as usize {
        if !rows[y].active {
            y += 1;
            continue;
        }
        let start_y = y;
        let mut end_y = y + 1;
        let mut min_x = rows[y].min_x;
        let mut max_x = rows[y].max_x;
        let mut mode_samples = vec![rows[y].mode_rgb];

        while end_y < h as usize {
            if rows[end_y].active {
                min_x = min_x.min(rows[end_y].min_x);
                max_x = max_x.max(rows[end_y].max_x);
                mode_samples.push(rows[end_y].mode_rgb);
                end_y += 1;
            } else {
                // Allow up to 2px of internal gap inside a single band (e.g. between 2 lines of
                // text).
                let mut gap = 0usize;
                while end_y + gap < h as usize && !rows[end_y + gap].active && gap < 3 {
                    gap += 1;
                }
                if gap < 3 && end_y + gap < h as usize && rows[end_y + gap].active {
                    end_y += gap;
                } else {
                    break;
                }
            }
        }

        let y0_dp = round_dp(start_y as f32 * inv_density);
        let y1_dp = round_dp(end_y as f32 * inv_density);
        let h_dp = round_dp((end_y - start_y) as f32 * inv_density);
        if h_dp >= 1.0 {
            let bg_rgb = dominant_mode_rgb(&mode_samples).map(|(c, _)| c).unwrap_or(canvas_bg_rgb);
            bands.push(LayoutBand {
                y_start_dp: y0_dp,
                y_end_dp: y1_dp,
                height_dp: h_dp,
                background_hex: format_hex_rgb(bg_rgb),
                content_x_range_dp: [
                    round_dp(min_x as f32 * inv_density),
                    round_dp(max_x as f32 * inv_density),
                ],
            });
        }
        y = end_y;
    }

    bands
}

pub(crate) fn detect_surface_regions(
    img: &RgbaImage,
    canvas_bg_rgb: u32,
    inv_density: f32,
    matched_assets: &[AssetMatch],
) -> Vec<SurfaceRegion> {
    let w = img.width();
    let h = img.height();
    if w < 4 || h < 4 {
        return Vec::new();
    }

    // Collect pixels that are locally uniform (matching their horizontal neighbor within <= 2)
    // and distinct from `canvas_bg_rgb` (delta > 8).
    let mut color_buckets: HashMap<u32, Vec<(u32, u32, u32)>> = HashMap::new();
    for y in 0..h {
        for x in 0..(w - 1) {
            let c = pixel_rgb_at(img, x, y);
            if max_channel_delta_rgb(c, canvas_bg_rgb) <= 8 {
                continue;
            }
            let c_next = pixel_rgb_at(img, x + 1, y);
            if max_channel_delta_rgb(c, c_next) > 2 {
                continue;
            }
            let x_dp = x as f32 * inv_density;
            let y_dp = y as f32 * inv_density;
            // Skip matched assets (both photographic images and icons) so icons are not
            // misclassified as small surface cards.
            if matched_assets.iter().any(|a| {
                a.is_in_primary_frame() && is_inside_rect_dp(x_dp, y_dp, a.rendered_bounds_dp, 1.0)
            }) {
                continue;
            }
            let [r, g, b] = unpack_rgb(c);
            let key = (((r >> 2) as u32) << 16) | (((g >> 2) as u32) << 8) | ((b >> 2) as u32);
            color_buckets.entry(key).or_default().push((x, y, c));
        }
    }

    let mut regions = Vec::new();
    let cell_px = (3.0 / inv_density).round().max(3.0) as u32;

    for (_bucket, pts) in color_buckets {
        if pts.len() < 36 {
            continue;
        }
        let rgb_samples: Vec<u32> = pts.iter().map(|&(_, _, c)| c).collect();
        let Some((fill_rgb, _)) = dominant_mode_rgb(&rgb_samples) else {
            continue;
        };

        // Cluster `(x, y)` points of this color into bounding boxes using a fine `3dp` grid
        // with 4-connectivity so adjacent buttons/chips separated by `>= 4dp` gaps stay distinct,
        // while the continuous padding around interior text keeps each pill/button unified.
        let cell = cell_px;
        // The grid spans only the cells this color reaches.
        let gx0 = pts.iter().map(|p| p.0).min().unwrap_or(0) / cell;
        let gy0 = pts.iter().map(|p| p.1).min().unwrap_or(0) / cell;
        let gw = pts.iter().map(|p| p.0).max().unwrap_or(0) / cell - gx0 + 1;
        let gh = pts.iter().map(|p| p.1).max().unwrap_or(0) / cell - gy0 + 1;
        let cell_of = |x: u32, y: u32| ((y / cell - gy0) * gw + (x / cell - gx0)) as usize;
        let mut cell_counts = vec![0u16; (gw * gh) as usize];
        for &(x, y, c) in &pts {
            if max_channel_delta_rgb(c, fill_rgb) <= 6 {
                cell_counts[cell_of(x, y)] += 1;
            }
        }
        let grid: Vec<bool> = cell_counts.iter().map(|&cnt| cnt >= 2).collect();

        // Label each cell with its component (1-based), then hand out the points in one pass.
        let mut labels = vec![0u32; (gw * gh) as usize];
        let mut n_comps = 0u32;
        for gy in 0..gh {
            for gx in 0..gw {
                let idx = (gy * gw + gx) as usize;
                if !grid[idx] || labels[idx] != 0 {
                    continue;
                }
                n_comps += 1;
                let mut stack = vec![(gx, gy)];
                labels[idx] = n_comps;
                while let Some((cx, cy)) = stack.pop() {
                    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                        let nx = cx as i32 + dx;
                        let ny = cy as i32 + dy;
                        if nx >= 0 && nx < gw as i32 && ny >= 0 && ny < gh as i32 {
                            let n_idx = (ny as u32 * gw + nx as u32) as usize;
                            if grid[n_idx] && labels[n_idx] == 0 {
                                labels[n_idx] = n_comps;
                                stack.push((nx as u32, ny as u32));
                            }
                        }
                    }
                }
            }
        }
        let mut comps: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n_comps as usize];
        for &(x, y, c) in &pts {
            let label = labels[cell_of(x, y)];
            if label != 0 && max_channel_delta_rgb(c, fill_rgb) <= 6 {
                comps[label as usize - 1].push((x, y));
            }
        }
        for comp_pts in comps {
            // Grid cells can bridge narrow gaps between adjacent same-colored surfaces
            // (e.g. list rows 4dp apart); split on fully empty rows/columns.
            for part in split_on_empty_lines(img, comp_pts, 0) {
                let x0 = part.iter().map(|p| p.0).min().unwrap_or(w);
                let y0 = part.iter().map(|p| p.1).min().unwrap_or(h);
                let mut x1 = part.iter().map(|p| p.0 + 2).max().unwrap_or(0); // include `x + 1`
                let mut y1 = part.iter().map(|p| p.1 + 1).max().unwrap_or(0);
                let count = part.len();
                x1 = x1.min(w);
                y1 = y1.min(h);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let bw = x1 - x0;
                let bh = y1 - y0;
                let bw_dp = bw as f32 * inv_density;
                let bh_dp = bh as f32 * inv_density;
                let is_divider = (bh_dp <= 2.5 && bw_dp >= 40.0) || (bw_dp <= 2.5 && bh_dp >= 24.0);
                let is_surface_box = bw_dp >= 12.0 && bh_dp >= 10.0;
                if !is_divider && !is_surface_box {
                    continue;
                }
                let area = (bw as usize) * (bh as usize);
                // Require that either this is a thin divider or the surface fill covers at
                // least 50% of its bounding box (interior text/icon pixels
                // excluded); text glyphs alone never reach that coverage.
                if !is_divider && count * 100 < area * 50 {
                    continue;
                }

                let corner_radius_dp =
                    estimate_rect_corner_radius_dp(img, x0, y0, x1, y1, fill_rgb, inv_density);
                let bounds_dp = [
                    round_dp(x0 as f32 * inv_density),
                    round_dp(y0 as f32 * inv_density),
                    round_dp(bw as f32 * inv_density),
                    round_dp(bh as f32 * inv_density),
                ];
                let kind = if (bounds_dp[3] <= 2.5 && bounds_dp[2] >= 24.0)
                    || (bounds_dp[2] <= 2.5 && bounds_dp[3] >= 24.0)
                {
                    "divider"
                } else if (bounds_dp[2] - bounds_dp[3]).abs() <= 2.0
                    && (corner_radius_dp - bounds_dp[2] * 0.5).abs() <= 2.5
                {
                    "circle"
                } else if corner_radius_dp >= bounds_dp[3] * 0.35 && bounds_dp[3] <= 48.0 {
                    "pill"
                } else if bounds_dp[2] >= (w as f32 * inv_density) * 0.85 {
                    "row_band"
                } else {
                    "card"
                };

                regions.push(SurfaceRegion {
                    bounds_dp,
                    fill_hex: format_hex_rgb(fill_rgb),
                    estimated_corner_radius_dp: corner_radius_dp,
                    kind: kind.to_string(),
                    radii_dp: None,
                    gradient: None,
                    border: None,
                    shadow: None,
                    px: [x0, y0, x1, y1],
                    fill_rgb,
                });
            }
        }
    }

    // Sort deterministically (independent of `HashMap` bucket iteration order) and drop
    // exact duplicates produced when one fill straddles two coarse color buckets.
    regions.sort_by(|a, b| {
        a.bounds_dp[1]
            .total_cmp(&b.bounds_dp[1])
            .then_with(|| a.bounds_dp[0].total_cmp(&b.bounds_dp[0]))
            .then_with(|| a.bounds_dp[2].total_cmp(&b.bounds_dp[2]))
            .then_with(|| a.bounds_dp[3].total_cmp(&b.bounds_dp[3]))
            .then_with(|| a.fill_hex.cmp(&b.fill_hex))
    });
    regions.dedup_by(|a, b| a.bounds_dp == b.bounds_dp && a.fill_hex == b.fill_hex);
    regions
}

/// Converts the horizontal inset `inset_px` (pixel-center offset from the bounding-box edge
/// to the first pixel classified as inside the shape on the outermost row) into a corner
/// radius in pixels.
///
/// For a rounded corner of radius `r`, the arc crosses the row centered at `y = 0.5` at
/// `x = r - sqrt(r^2 - (r - 0.5)^2) = r - sqrt(r - 0.25)`. Solving for `r` given that inset
/// yields `r = inset + 0.5 + sqrt(inset)`.
pub(crate) fn corner_radius_from_row_inset_px(inset_px: f32) -> f32 {
    if inset_px <= 0.0 {
        0.0
    } else {
        inset_px + 0.5 + inset_px.sqrt()
    }
}

/// Scans the top-left corner of a solid surface `[x0, y0, x1, y1)` and estimates its corner
/// radius in `dp`. A pixel is classified as inside the surface when it is closer to
/// `fill_rgb` than to the exterior color sampled at the corner pixel `(x0, y0)` (i.e. at
/// least ~50% anti-aliased coverage), so light fills on light backdrops (`#F2F2F2` on
/// `#FFFFFF`) are measured correctly.
pub(crate) fn estimate_rect_corner_radius_dp(
    img: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    fill_rgb: u32,
    inv_density: f32,
) -> f32 {
    let bw = x1.saturating_sub(x0);
    let bh = y1.saturating_sub(y0);
    if bw < 6 || bh < 6 {
        return 0.0;
    }
    let outside_rgb = pixel_rgb_at(img, x0, y0);
    if max_channel_delta_rgb(outside_rgb, fill_rgb) <= 6 {
        // The corner pixel itself is filled: square corner.
        return 0.0;
    }
    let is_inside =
        |c: u32| max_channel_delta_rgb(c, fill_rgb) < max_channel_delta_rgb(c, outside_rgb);
    let max_r = bw.min(bh) / 2;
    let top_inset = (0..=max_r).find(|&dx| is_inside(pixel_rgb_at(img, x0 + dx, y0)));
    let left_inset = (0..=max_r).find(|&dy| is_inside(pixel_rgb_at(img, x0, y0 + dy)));
    let inset = match (top_inset, left_inset) {
        (Some(t), Some(l)) => t.min(l),
        (Some(v), None) | (None, Some(v)) => v,
        (None, None) => max_r,
    };
    if inset == 0 {
        return 0.0;
    }
    let r_px = corner_radius_from_row_inset_px(inset as f32 + 0.5).min(bw.min(bh) as f32 * 0.5);
    round_dp(r_px * inv_density)
}

pub(crate) fn detect_foreground_colors(
    img: &RgbaImage,
    canvas_bg_rgb: u32,
    inv_density: f32,
    surfaces: &[SurfaceRegion],
    matched_assets: &[AssetMatch],
) -> Vec<ColorSample> {
    let w = img.width();
    let h = img.height();
    if w < 3 || h < 3 {
        return Vec::new();
    }

    // Parse surface fill hex back to u32 for fast local-backdrop lookup.
    let parsed_surfaces: Vec<([f32; 4], u32)> = surfaces
        .iter()
        .filter_map(|s| parse_hex_rgb(&s.fill_hex).map(|c| (s.bounds_dp, c)))
        .collect();

    let mut surface_colors: Vec<u32> = parsed_surfaces.iter().map(|s| s.1).collect();
    surface_colors.sort_unstable();
    surface_colors.dedup();
    // Whether a color is the canvas background or a surface's fill, for the last color seen:
    // neighboring pixels mostly share theirs.
    let is_fill = |c: u32| {
        max_channel_delta_rgb(c, canvas_bg_rgb) <= 10
            || surface_colors.iter().any(|&s_rgb| max_channel_delta_rgb(c, s_rgb) <= 10)
    };
    let mut last_color = (canvas_bg_rgb, true);

    // Map `(coarse_fg_key, backdrop_rgb) -> Vec<(x, y, exact_rgb)>`
    let mut fg_clusters: HashMap<(u32, u32), Vec<(u32, u32, u32)>> = HashMap::new();

    let mut row_surfaces: Vec<([f32; 4], u32)> = Vec::new();
    for y in 1..(h - 1) {
        let y_dp = y as f32 * inv_density;
        row_surfaces.clear();
        row_surfaces.extend(
            parsed_surfaces
                .iter()
                .filter(|(rect, _)| is_inside_span_dp(y_dp, rect[1], rect[3], -1.5)),
        );
        for x in 1..(w - 1) {
            let c = pixel_rgb_at(img, x, y);
            if c != last_color.0 {
                last_color = (c, is_fill(c));
            }
            if last_color.1 {
                continue;
            }
            let x_dp = x as f32 * inv_density;

            // Skip photographic assets.
            if matched_assets.iter().any(|a| {
                a.is_in_primary_frame()
                    && a.tint_hex.is_none()
                    && is_inside_rect_dp(x_dp, y_dp, a.rendered_bounds_dp, 1.0)
            }) {
                continue;
            }

            // Find innermost enclosing surface backdrop (or canvas background).
            let mut local_bg = canvas_bg_rgb;
            let mut best_area = f32::MAX;
            for &(rect, s_rgb) in &row_surfaces {
                let area = rect[2] * rect[3];
                if is_inside_span_dp(x_dp, rect[0], rect[2], -1.5) && area < best_area {
                    best_area = area;
                    local_bg = s_rgb;
                }
            }

            let dist = max_channel_delta_rgb(c, local_bg);
            if dist < 36 {
                continue;
            }

            // Require `(x, y)` to be a local contrast extremum in its `3x3` neighborhood so
            // anti-aliased glyph halo pixels are excluded and only glyph stem centers are sampled.
            let mut is_extremum = true;
            for ny in (y - 1)..=(y + 1) {
                for nx in (x - 1)..=(x + 1) {
                    if nx == x && ny == y {
                        continue;
                    }
                    let nc = pixel_rgb_at(img, nx, ny);
                    let ndist = max_channel_delta_rgb(nc, local_bg);
                    if ndist > dist {
                        is_extremum = false;
                        break;
                    }
                }
                if !is_extremum {
                    break;
                }
            }
            if !is_extremum {
                continue;
            }

            let [r, g, b] = unpack_rgb(c);
            let coarse_key =
                (((r >> 3) as u32) << 16) | (((g >> 3) as u32) << 8) | ((b >> 3) as u32);
            fg_clusters.entry((coarse_key, local_bg)).or_default().push((x, y, c));
        }
    }

    let mut samples = Vec::new();
    for ((_coarse, bg_rgb), pts) in fg_clusters {
        if pts.len() < 6 {
            continue;
        }
        let rgb_list: Vec<u32> = pts.iter().map(|&(_, _, c)| c).collect();
        let Some((mode_fg, _)) = dominant_mode_rgb(&rgb_list) else {
            continue;
        };
        let exact_count = rgb_list.iter().filter(|&&c| c == mode_fg).count();
        let mut x0 = w;
        let mut y0 = h;
        let mut x1 = 0u32;
        let mut y1 = 0u32;
        for &(x, y, _) in &pts {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
        samples.push(ColorSample {
            hex: format_hex_rgb(mode_fg),
            sample_bounds_dp: [
                round_dp(x0 as f32 * inv_density),
                round_dp(y0 as f32 * inv_density),
                round_dp((x1 - x0) as f32 * inv_density),
                round_dp((y1 - y0) as f32 * inv_density),
            ],
            pixel_count: pts.len(),
            backdrop_hex: format_hex_rgb(bg_rgb),
            exact_share: exact_count as f32 / pts.len() as f32,
        });
    }

    samples.sort_by(|a, b| {
        b.pixel_count
            .cmp(&a.pixel_count)
            .then_with(|| a.hex.cmp(&b.hex))
            .then_with(|| a.backdrop_hex.cmp(&b.backdrop_hex))
    });
    drop_antialiased_blend_samples(samples)
}

/// Removes foreground samples that are anti-aliasing blends of a more frequent foreground
/// color over the same backdrop (e.g. `#2E2E2E` halo pixels around `#0F0F0F` glyph stems on
/// `#FFFFFF`), keeping only the true text/icon colors.
///
/// A sample `s` lying on the `backdrop -> t` blend line of a dominant sample `t`
/// (`t.pixel_count >= 2 * s.pixel_count`) is dropped when its pixels are spread across many
/// shades (`exact_share < 0.5`) or when it is rare (`< 1/8` of `t`). Solid, frequent colors
/// that are clearly distinct from `t` (e.g. `#606060` secondary text next to `#0F0F0F`
/// primary text) are always kept.
pub(crate) fn drop_antialiased_blend_samples(samples: Vec<ColorSample>) -> Vec<ColorSample> {
    let parsed: Vec<Option<(u32, u32)>> = samples
        .iter()
        .map(|s| Some((parse_hex_rgb(&s.hex)?, parse_hex_rgb(&s.backdrop_hex)?)))
        .collect();
    let mut keep = vec![true; samples.len()];
    for i in 0..samples.len() {
        let Some((fg_i, bg_i)) = parsed[i] else {
            continue;
        };
        let s_i = &samples[i];
        // `samples` is sorted by descending `pixel_count`, so only earlier entries can
        // dominate entry `i`.
        for j in 0..i {
            let s_j = &samples[j];
            if !keep[j] || s_j.pixel_count < s_i.pixel_count * 2 {
                continue;
            }
            let Some((fg_j, bg_j)) = parsed[j] else {
                continue;
            };
            if bg_j != bg_i {
                continue;
            }
            let Some(alpha) = blend_coverage(fg_i, fg_j, bg_i) else {
                continue;
            };
            let solid_and_distinct =
                s_i.exact_share >= 0.9 && s_i.pixel_count >= 24 && alpha <= 0.9;
            let halo_like = s_i.exact_share < 0.5 || s_i.pixel_count * 8 < s_j.pixel_count;
            if halo_like && !solid_and_distinct {
                keep[i] = false;
                break;
            }
        }
    }
    samples.into_iter().zip(keep).filter_map(|(s, k)| k.then_some(s)).collect()
}

/// Returns the coverage `alpha` (`0.03..=0.98`) at which `c` lies on the segment between `bg`
/// (coverage 0) and `fg` (coverage 1) within an 8-level per-channel error, or `None`.
pub(crate) fn blend_coverage(c: u32, fg: u32, bg: u32) -> Option<f32> {
    let c = unpack_rgb(c);
    let f = unpack_rgb(fg);
    let b = unpack_rgb(bg);
    let (mut best_ch, mut best_span) = (0usize, 0i32);
    for ch in 0..3 {
        let span = (f[ch] as i32 - b[ch] as i32).abs();
        if span > best_span {
            best_span = span;
            best_ch = ch;
        }
    }
    if best_span < 24 {
        return None;
    }
    let alpha = (c[best_ch] as f32 - b[best_ch] as f32) / (f[best_ch] as f32 - b[best_ch] as f32);
    if !(0.03..=0.98).contains(&alpha) {
        return None;
    }
    (0..3)
        .all(|ch| {
            let expected = b[ch] as f32 + alpha * (f[ch] as f32 - b[ch] as f32);
            (c[ch] as f32 - expected).abs() <= 8.0
        })
        .then_some(alpha)
}

/// Recursively splits a point set on fully empty rows (then columns) inside its bounds, but
/// only where the empty band is a uniform backdrop (a gap between sibling surfaces) rather
/// than content such as an image.
fn split_on_empty_lines(
    img: &RgbaImage,
    points: Vec<(u32, u32)>,
    depth: usize,
) -> Vec<Vec<(u32, u32)>> {
    if points.len() < 2 || depth > 8 {
        return vec![points];
    }
    let (bx0, bx1) =
        (points.iter().map(|p| p.0).min().unwrap(), points.iter().map(|p| p.0).max().unwrap() + 1);
    let (by0, by1) =
        (points.iter().map(|p| p.1).min().unwrap(), points.iter().map(|p| p.1).max().unwrap() + 1);
    for vertical in [true, false] {
        let key = |p: &(u32, u32)| if vertical { p.1 } else { p.0 };
        let lo = points.iter().map(key).min().unwrap();
        let hi = points.iter().map(key).max().unwrap();
        let mut occupied = vec![false; (hi - lo + 1) as usize];
        for p in &points {
            occupied[(key(p) - lo) as usize] = true;
        }
        let Some(gap) = occupied.iter().position(|o| !o) else { continue };
        let gap_end = gap + occupied[gap..].iter().position(|o| *o).unwrap_or(0);
        let mut band = Vec::new();
        for g in (lo + gap as u32)..(lo + gap_end as u32) {
            if vertical {
                band.extend((bx0..bx1).map(|x| pixel_rgb_at(img, x, g)));
            } else {
                band.extend((by0..by1).map(|y| pixel_rgb_at(img, g, y)));
            }
        }
        let uniform = dominant_mode_rgb(&band).is_some_and(|(m, _)| {
            band.iter().filter(|&&c| max_channel_delta_rgb(c, m) <= 8).count() * 10
                >= band.len() * 9
        });
        if !uniform {
            continue;
        }
        let cut = lo + gap as u32;
        let (a, b): (Vec<_>, Vec<_>) = points.into_iter().partition(|p| key(p) < cut);
        let mut out = split_on_empty_lines(img, a, depth + 1);
        out.extend(split_on_empty_lines(img, b, depth + 1));
        return out;
    }
    vec![points]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_colored_surfaces_stay_separate() {
        let mut img = RgbaImage::from_pixel(200, 160, image::Rgba([255, 255, 255, 255]));
        let mut expected = Vec::new();
        for (row, y) in [10, 60, 110].into_iter().enumerate() {
            for x in [12, 110] {
                let (w, h) = (60 + row as u32 * 4, 30);
                for (px, py) in (y..y + h).flat_map(|py| (x..x + w).map(move |px| (px, py))) {
                    img.put_pixel(px, py, image::Rgba([30, 90, 200, 255]));
                }
                expected.push([x, y, x + w, y + h]);
            }
        }
        let regions = detect_surface_regions(&img, 0xFF_FFFF, 1.0, &[]);
        let mut found: Vec<[u32; 4]> = regions.iter().map(|r| r.px).collect();
        found.sort_by_key(|r| (r[1], r[0]));
        assert_eq!(found, expected);
    }
}
