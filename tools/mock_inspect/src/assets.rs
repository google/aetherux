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

//! Spec asset (`*.png`) template, alpha-mask, and photographic matching.

use std::path::Path;

use image::RgbaImage;

use crate::report::*;
use crate::util::*;

/// A decoded state frame (e.g. a pressed/selected variant) used to locate assets that only
/// appear after an interaction.
pub struct StateImage {
    pub name: String,
    pub file_name: String,
    pub rgba: RgbaImage,
}

/// Expands `--asset` inputs (files or directories) into a sorted, de-duplicated list of
/// asset image paths (`.png` and `.svg`).
pub fn expand_asset_paths(inputs: &[std::path::PathBuf]) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for p in inputs {
        if p.is_dir() {
            if let Ok(entries) = std::fs::read_dir(p) {
                for entry in entries.flatten() {
                    let ep = entry.path();
                    if is_asset_file(&ep) {
                        out.push(ep);
                    }
                }
            }
        } else if is_asset_file(p) {
            out.push(p.clone());
        }
    }
    out.sort();
    out.dedup();
    out
}

fn is_asset_file(p: &Path) -> bool {
    p.is_file()
        && p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("svg"))
}

pub(crate) fn match_spec_assets(
    golden: &RgbaImage,
    canvas_bg_rgb: u32,
    density: f32,
    assets: &[crate::io::AssetImage],
    step_goldens: &[StateImage],
) -> Vec<AssetMatch> {
    let inv_density = 1.0 / density;
    let mut matches = Vec::new();
    let mut state_candidates: Vec<(usize, AssetMatch)> = Vec::new();
    for asset in assets {
        let name = asset.name.clone();
        let base_ratio = asset.scale.map(|s| density / s).unwrap_or(1.0);
        let native = &asset.rgba;
        let (aw, ah) = (native.width(), native.height());
        if aw == 0 || ah == 0 {
            continue;
        }
        let scaled_at = |ratio: f32| -> Option<RgbaImage> {
            if (ratio - 1.0).abs() < 0.01 {
                return Some(native.clone());
            }
            let w = (aw as f32 * ratio).round() as u32;
            let h = (ah as f32 * ratio).round() as u32;
            if w < 8 || h < 8 || w > golden.width() || h > golden.height() {
                return None;
            }
            Some(image::imageops::resize(native, w, h, image::imageops::FilterType::Triangle))
        };

        // Expected export ratio; primary frame first, state frames as candidates.
        let mut located: Vec<AssetMatch> = Vec::new();
        if let Some(img) = scaled_at(base_ratio) {
            located = match_with_pyramid(golden, &img, &name, canvas_bg_rgb, density);
            if located.is_empty() {
                for (si, state) in step_goldens.iter().enumerate() {
                    let bg = detect_canvas_background_rgb(&state.rgba);
                    if let Some(mut first) =
                        match_with_pyramid(&state.rgba, &img, &name, bg, density).into_iter().next()
                    {
                        first.native_px = [aw, ah];
                        first.located_in_state = Some(state.file_name.clone());
                        state_candidates.push((si, first));
                    }
                }
                if state_candidates.iter().any(|(_, m)| m.asset_name == name) {
                    continue;
                }
            }
        }
        if located.is_empty() {
            matches.push(AssetMatch {
                asset_name: name,
                native_px: [aw, ah],
                rendered_bounds_dp: [
                    0.0,
                    0.0,
                    round_dp(aw as f32 * base_ratio * inv_density),
                    round_dp(ah as f32 * base_ratio * inv_density),
                ],
                estimated_corner_radius_dp: 0.0,
                tint_hex: None,
                located: false,
                located_in_state: None,
                role: String::new(),
                score: 0.0,
            });
        } else {
            for m in &mut located {
                m.native_px = [aw, ah];
            }
            matches.extend(located);
        }
    }
    // Different assets claiming the same pixels: keep the better match (e.g. mirrored filled
    // thumbs, checked vs. unchecked boxes).
    let primary: Vec<AssetMatch> =
        resolve_conflicts(matches.iter().filter(|m| m.located).cloned().collect());
    let mut out: Vec<AssetMatch> = matches.into_iter().filter(|m| !m.located).collect();
    out.extend(primary);
    let mut states_done: Vec<String> = Vec::new();
    let mut by_state: std::collections::BTreeMap<usize, Vec<AssetMatch>> =
        std::collections::BTreeMap::new();
    for (si, m) in state_candidates {
        by_state.entry(si).or_default().push(m);
    }
    let mut survivors: Vec<AssetMatch> = Vec::new();
    for (_, ms) in by_state {
        for m in resolve_conflicts(ms) {
            if !states_done.contains(&m.asset_name) {
                states_done.push(m.asset_name.clone());
                survivors.push(m);
            }
        }
    }
    let all_names: Vec<String> = assets.iter().map(|a| a.name.clone()).collect();
    for name in all_names {
        let has_any = out.iter().any(|m| m.asset_name == name)
            || survivors.iter().any(|m| m.asset_name == name);
        if !has_any {
            let a = assets.iter().find(|a| a.name == name).unwrap();
            let base_ratio = a.scale.map(|s| density / s).unwrap_or(1.0);
            out.push(AssetMatch {
                asset_name: name,
                native_px: [a.rgba.width(), a.rgba.height()],
                rendered_bounds_dp: [
                    0.0,
                    0.0,
                    round_dp(a.rgba.width() as f32 * base_ratio * inv_density),
                    round_dp(a.rgba.height() as f32 * base_ratio * inv_density),
                ],
                estimated_corner_radius_dp: 0.0,
                tint_hex: None,
                located: false,
                located_in_state: None,
                role: String::new(),
                score: 0.0,
            });
        }
    }
    out.extend(survivors);
    out.sort_by(|a, b| {
        a.asset_name.cmp(&b.asset_name).then_with(|| {
            let (pa, pb) = (a.rendered_bounds_dp, b.rendered_bounds_dp);
            pa[1].total_cmp(&pb[1]).then_with(|| pa[0].total_cmp(&pb[0]))
        })
    });
    out
}

fn iou_dp(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let iy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if ix <= 0.0 || iy <= 0.0 {
        return 0.0;
    }
    ix * iy / (a[2] * a[3] + b[2] * b[3] - ix * iy).max(1e-3)
}

/// Drops placements of *different* assets that overlap (IoU > 0.3) a better-scoring one.
fn resolve_conflicts(mut ms: Vec<AssetMatch>) -> Vec<AssetMatch> {
    ms.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.asset_name.cmp(&b.asset_name)));
    let mut kept: Vec<AssetMatch> = Vec::new();
    for m in ms {
        let beaten = kept.iter().any(|k| {
            k.asset_name != m.asset_name && iou_dp(k.rendered_bounds_dp, m.rendered_bounds_dp) > 0.3
        });
        if !beaten {
            kept.push(m);
        }
    }
    kept
}

/// Pixel budget above which asset search runs on a downsampled pyramid level first.
const PYRAMID_MAX_PX: u64 = 1_200_000;

/// Runs [`match_single_asset_in_image`] directly for small frames, or on a downsampled
/// pyramid level followed by a full-resolution refinement inside each coarse window.
fn match_with_pyramid(
    frame: &RgbaImage,
    asset: &RgbaImage,
    name: &str,
    canvas_bg_rgb: u32,
    density: f32,
) -> Vec<AssetMatch> {
    let inv_density = 1.0 / density;
    let px = frame.width() as u64 * frame.height() as u64;
    if px <= PYRAMID_MAX_PX {
        return match_single_asset_in_image(
            frame,
            asset,
            name,
            canvas_bg_rgb,
            density,
            inv_density,
        );
    }
    let f = ((px as f64 / PYRAMID_MAX_PX as f64).sqrt().ceil() as u32).max(2);
    let small_frame = image::imageops::resize(
        frame,
        frame.width() / f,
        frame.height() / f,
        image::imageops::FilterType::Triangle,
    );
    let (saw, sah) = ((asset.width() / f).max(1), (asset.height() / f).max(1));
    if saw < 8 || sah < 8 {
        return match_single_asset_in_image(
            frame,
            asset,
            name,
            canvas_bg_rgb,
            density,
            inv_density,
        );
    }
    let small_asset =
        image::imageops::resize(asset, saw, sah, image::imageops::FilterType::Triangle);
    let coarse_density = density / f as f32;
    let coarse = match_single_asset_in_image(
        &small_frame,
        &small_asset,
        name,
        canvas_bg_rgb,
        coarse_density,
        1.0 / coarse_density,
    );
    let mut refined = Vec::new();
    for m in coarse {
        let [x, y, w, h] = m.rendered_bounds_dp;
        let margin = 3 * f;
        let cx0 = ((x * density) as u32).saturating_sub(margin);
        let cy0 = ((y * density) as u32).saturating_sub(margin);
        let cx1 = (((x + w) * density) as u32 + margin).min(frame.width());
        let cy1 = (((y + h) * density) as u32 + margin).min(frame.height());
        if cx1 <= cx0 || cy1 <= cy0 {
            continue;
        }
        let crop = image::imageops::crop_imm(frame, cx0, cy0, cx1 - cx0, cy1 - cy0).to_image();
        let fine =
            match_single_asset_in_image(&crop, asset, name, canvas_bg_rgb, density, inv_density);
        let chosen = fine.into_iter().next().map(|mut fm| {
            fm.rendered_bounds_dp[0] =
                round_dp(fm.rendered_bounds_dp[0] + cx0 as f32 * inv_density);
            fm.rendered_bounds_dp[1] =
                round_dp(fm.rendered_bounds_dp[1] + cy0 as f32 * inv_density);
            fm
        });
        refined.push(chosen.unwrap_or(m));
    }
    refined
}

pub(crate) fn match_single_asset_in_image(
    golden: &RgbaImage,
    asset_img: &RgbaImage,
    name: &str,
    canvas_bg_rgb: u32,
    density: f32,
    inv_density: f32,
) -> Vec<AssetMatch> {
    let aw = asset_img.width();
    let ah = asset_img.height();
    let mut transparent_px = 0usize;
    for p in asset_img.pixels() {
        if p.0[3] < 128 {
            transparent_px += 1;
        }
    }
    let total_px = (aw * ah) as usize;
    let is_alpha_icon = transparent_px * 5 >= total_px;

    if is_alpha_icon {
        return match_alpha_icon_asset(golden, asset_img, name, density, inv_density);
    }

    let exact_matches =
        match_asset_native_template(golden, asset_img, name, canvas_bg_rgb, inv_density);
    if !exact_matches.is_empty() {
        return exact_matches;
    }

    match_photographic_asset(golden, asset_img, name, canvas_bg_rgb, inv_density)
        .into_iter()
        .map(|mut m| {
            m.role = "image".to_string();
            m
        })
        .collect()
}

pub(crate) fn match_asset_native_template(
    golden: &RgbaImage,
    asset: &RgbaImage,
    name: &str,
    canvas_bg_rgb: u32,
    inv_density: f32,
) -> Vec<AssetMatch> {
    let gw = golden.width();
    let gh = golden.height();
    let aw = asset.width();
    let ah = asset.height();
    if aw < 8 || ah < 8 || aw > gw || ah > gh {
        return Vec::new();
    }

    // Determine the asset's corner background color (for opaque cropped icons/avatars).
    let c_tl = pixel_rgb_at(asset, 0, 0);
    let c_tr = pixel_rgb_at(asset, aw - 1, 0);
    let c_bl = pixel_rgb_at(asset, 0, ah - 1);
    let c_br = pixel_rgb_at(asset, aw - 1, ah - 1);
    let asset_corner_bg =
        if max_channel_delta_rgb(c_tl, c_tr) <= 10 && max_channel_delta_rgb(c_tl, c_bl) <= 10 {
            c_tl
        } else {
            let _ = c_br;
            canvas_bg_rgb
        };

    // Sample across the asset to collect both foreground/detail points (`fg_anchors`, differing
    // from `asset_corner_bg` and `canvas_bg_rgb`) and background points (`bg_anchors`).
    // Requiring both to match prevents mostly-white assets (`banner.png`, `thread_curve.png`,
    // `ic_expand.png`) from matching blank background or random text lines.
    let stride_x = (aw / 10).max(1);
    let stride_y = (ah / 10).max(1);

    let mut fg_anchors: Vec<(u32, u32, u32)> = Vec::new();
    let mut bg_anchors: Vec<(u32, u32, u32)> = Vec::new();
    let mut fg_colors: Vec<u32> = Vec::new();
    for y in (1..(ah - 1)).step_by(stride_y as usize) {
        for x in (1..(aw - 1)).step_by(stride_x as usize) {
            let p = asset.get_pixel(x, y).0;
            if p[3] < 160 {
                continue;
            }
            let c = pack_rgb(p[0], p[1], p[2]);
            let d_corner = max_channel_delta_rgb(c, asset_corner_bg);
            let d_canvas = max_channel_delta_rgb(c, canvas_bg_rgb);
            if d_corner > 14 && d_canvas > 14 {
                fg_anchors.push((x, y, c));
                if d_corner > 36 {
                    fg_colors.push(c);
                }
            } else if d_corner <= 8 {
                bg_anchors.push((x, y, c));
            }
        }
    }

    if fg_anchors.len() < 3 {
        return Vec::new();
    }

    let min_fg_inliers = ((fg_anchors.len() * 72) / 100).max(3);
    let min_bg_inliers = (bg_anchors.len() * 75) / 100;
    let fg_mid = fg_anchors[fg_anchors.len() / 2];
    let fg_q1 = fg_anchors[fg_anchors.len() / 4];

    let mut candidates: Vec<(f32, u32, u32)> = Vec::new();
    for gy in 0..=(gh - ah) {
        for gx in 0..=(gw - aw) {
            // Fast 2-point foreground pre-check (tolerating one occluded point).
            let d_c =
                max_channel_delta_rgb(pixel_rgb_at(golden, gx + fg_mid.0, gy + fg_mid.1), fg_mid.2);
            let d_q =
                max_channel_delta_rgb(pixel_rgb_at(golden, gx + fg_q1.0, gy + fg_q1.1), fg_q1.2);
            if d_c > 18 && d_q > 18 {
                continue;
            }

            let mut fg_inliers = 0usize;
            let mut delta_sum = 0u32;
            for &(ax, ay, ac) in &fg_anchors {
                let d = max_channel_delta_rgb(pixel_rgb_at(golden, gx + ax, gy + ay), ac);
                if d <= 16 {
                    fg_inliers += 1;
                    delta_sum += d as u32;
                }
            }
            if fg_inliers < min_fg_inliers {
                continue;
            }

            if bg_anchors.len() >= 4 {
                let mut bg_inliers = 0usize;
                for &(bx, by, bc) in &bg_anchors {
                    let d = max_channel_delta_rgb(pixel_rgb_at(golden, gx + bx, gy + by), bc);
                    if d <= 14 {
                        bg_inliers += 1;
                    }
                }
                if bg_inliers < min_bg_inliers {
                    continue;
                }
            }

            let score = (delta_sum as f32 / fg_inliers as f32)
                + ((fg_anchors.len() - fg_inliers) as f32 * 0.5);
            candidates.push((score, gx, gy));
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let min_sep_x = (aw * 2 / 5).max(6);
    let min_sep_y = (ah * 2 / 5).max(6);
    let mut chosen: Vec<(u32, u32, f32)> = Vec::new();
    for &(score, gx, gy) in &candidates {
        if chosen
            .iter()
            .any(|&(cx, cy, _)| gx.abs_diff(cx) < min_sep_x && gy.abs_diff(cy) < min_sep_y)
        {
            continue;
        }
        // Normalize `mean channel delta + 0.5 * missed anchors` into a 0..1 quality.
        chosen.push((gx, gy, (1.0 - score / 24.0).clamp(0.0, 1.0)));
        if chosen.len() >= 8 {
            break;
        }
    }
    chosen.sort_by_key(|&(gx, gy, _)| (gy, gx));

    // Icon-like: small (<= 48dp) and essentially monochrome foreground.
    let max_icon_px = (48.0 / inv_density).round() as u32;
    // Share of foreground samples close to the dominant foreground color (anti-aliased edges
    // of a monochrome glyph stay within a moderate channel distance of its ink color).
    let fg_mode_share = dominant_mode_rgb(&fg_colors)
        .map(|(mode, _)| {
            fg_colors.iter().filter(|&&c| max_channel_delta_rgb(c, mode) <= 48).count() as f32
                / fg_colors.len().max(1) as f32
        })
        .unwrap_or(0.0);
    let is_icon_like = aw <= max_icon_px && ah <= max_icon_px && fg_mode_share >= 0.6;
    let tint_hex = if is_icon_like {
        dominant_mode_rgb(&fg_colors).map(|(c, _)| format_hex_rgb(c))
    } else {
        None
    };

    chosen
        .into_iter()
        .map(|(gx, gy, quality)| {
            let r_dp = if is_icon_like {
                0.0
            } else {
                estimate_asset_corner_radius_dp(
                    golden,
                    gx,
                    gy,
                    gx + aw,
                    gy + ah,
                    canvas_bg_rgb,
                    inv_density,
                )
            };
            AssetMatch {
                asset_name: name.to_string(),
                native_px: [aw, ah],
                rendered_bounds_dp: [
                    round_dp(gx as f32 * inv_density),
                    round_dp(gy as f32 * inv_density),
                    round_dp(aw as f32 * inv_density),
                    round_dp(ah as f32 * inv_density),
                ],
                estimated_corner_radius_dp: r_dp,
                tint_hex: tint_hex.clone(),
                located: true,
                located_in_state: None,
                role: if is_icon_like { "icon" } else { "image" }.to_string(),
                score: quality,
            }
        })
        .collect()
}

pub(crate) fn match_alpha_icon_asset(
    golden: &RgbaImage,
    asset: &RgbaImage,
    name: &str,
    density: f32,
    inv_density: f32,
) -> Vec<AssetMatch> {
    let gw = golden.width();
    let gh = golden.height();
    let aw = asset.width();
    let ah = asset.height();

    // Candidate icon sizes in dp (preferring the native 1.5x dp size when it matches strongly).
    let native_dp = round_dp(aw as f32 * inv_density);
    let mut candidate_dp_sizes: Vec<f32> = vec![native_dp];
    for &s in &[12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 32.0, 36.0] {
        if (s - native_dp).abs() > 0.5 {
            candidate_dp_sizes.push(s);
        }
    }
    // All candidate placements `(score, [gx, gy, tw, th], tint)` above the base threshold.
    let mut found: Vec<(f32, [u32; 4], u32)> = Vec::new();
    let step_xy = if gw * gh > 180_000 { 2usize } else { 1usize };

    for (size_idx, &dp_size) in candidate_dp_sizes.iter().enumerate() {
        // The native export size wins when it matches; other sizes are a fallback only.
        if size_idx == 1 && !found.is_empty() {
            break;
        }
        let tw = (dp_size * density).round() as u32;
        let th = ((dp_size * (ah as f32 / aw as f32)) * density).round() as u32;
        if tw < 8 || th < 8 || tw >= gw || th >= gh {
            continue;
        }
        let resized = image::imageops::resize(asset, tw, th, image::imageops::FilterType::Triangle);

        // Precompute binary mask of opaque vs transparent sample points.
        let sample_stride = if tw >= 24 { 2usize } else { 1usize };
        let mut opaque_pts = Vec::new();
        let mut trans_pts = Vec::new();
        for y in (0..th).step_by(sample_stride) {
            for x in (0..tw).step_by(sample_stride) {
                let a = resized.get_pixel(x, y).0[3];
                if a >= 96 {
                    opaque_pts.push((x, y));
                } else if a <= 24 {
                    trans_pts.push((x, y));
                }
            }
        }
        if opaque_pts.len() < 4 || trans_pts.len() < 4 {
            continue;
        }
        // Transparent points hugging the glyph: they must be clean backdrop, which rejects
        // sparse glyphs (e.g. three dots) "matching" inside running text.
        let near_pts: Vec<(u32, u32)> = trans_pts
            .iter()
            .copied()
            .filter(|&(tx, ty)| {
                let d = opaque_pts
                    .iter()
                    .map(|&(ox, oy)| tx.abs_diff(ox).max(ty.abs_diff(oy)))
                    .min()
                    .unwrap_or(u32::MAX);
                (3..=4).contains(&d)
            })
            .collect();

        for gy in (0..=(gh - th)).step_by(step_xy) {
            for gx in (0..=(gw - tw)).step_by(step_xy) {
                // Estimate local background from the 4 edge midpoints of `[gx, gy, tw, th]`
                // rather than `(gx, gy)` alone (which may sit outside a rounded pill corner).
                let e_top = pixel_rgb_at(golden, gx + tw / 2, gy);
                let e_bot = pixel_rgb_at(golden, gx + tw / 2, gy + th - 1);
                let e_left = pixel_rgb_at(golden, gx, gy + th / 2);
                let e_right = pixel_rgb_at(golden, gx + tw - 1, gy + th / 2);
                // The icon must sit on a locally uniform backdrop (rejects matches inside
                // photos): at least three of the four edge midpoints agree.
                let edges = [e_top, e_bot, e_left, e_right];
                let Some(bg_c) = edges.iter().copied().find(|&c| {
                    edges.iter().filter(|&&o| max_channel_delta_rgb(o, c) <= 12).count() >= 3
                }) else {
                    continue;
                };

                let mut trans_ok = 0usize;
                for &(tx, ty) in &trans_pts {
                    if max_channel_delta_rgb(pixel_rgb_at(golden, gx + tx, gy + ty), bg_c) <= 16 {
                        trans_ok += 1;
                    }
                }
                if trans_ok * 100 < trans_pts.len() * 85 {
                    continue;
                }
                let near_ok = near_pts
                    .iter()
                    .filter(|&&(tx, ty)| {
                        max_channel_delta_rgb(pixel_rgb_at(golden, gx + tx, gy + ty), bg_c) <= 32
                    })
                    .count();
                if near_ok * 100 < near_pts.len() * 88 {
                    continue;
                }
                let mut opaque_ok = 0usize;
                let mut fg_samples = Vec::new();
                for &(ox, oy) in &opaque_pts {
                    let c = pixel_rgb_at(golden, gx + ox, gy + oy);
                    if max_channel_delta_rgb(c, bg_c) >= 24 {
                        opaque_ok += 1;
                        if max_channel_delta_rgb(c, bg_c) >= 48 {
                            fg_samples.push(c);
                        }
                    }
                }
                if opaque_ok * 100 < opaque_pts.len() * 75 {
                    continue;
                }
                let score = (opaque_ok as f32 / opaque_pts.len() as f32) * 0.65
                    + (trans_ok as f32 / trans_pts.len() as f32) * 0.35;
                if score > 0.82 {
                    let tint = dominant_mode_rgb(&fg_samples).map(|(c, _)| c).unwrap_or(0);
                    found.push((score, [gx, gy, tw, th], tint));
                }
            }
        }
    }

    if found.is_empty() {
        return Vec::new();
    }
    // Highest score first (ties: top-left first) and non-maximum suppression. Extra instances
    // must score close to the best one so mirrored or similar glyphs do not double-match.
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| (a.1[1], a.1[0]).cmp(&(b.1[1], b.1[0]))));
    let best_score = found[0].0;
    // Repeated instances share the best match's size.
    let best_size = (found[0].1[2], found[0].1[3]);
    found.retain(|c| (c.1[2], c.1[3]) == best_size);
    let min_extra = (best_score - 0.04).max(0.88);
    let mut chosen: Vec<(f32, [u32; 4], u32)> = Vec::new();
    for cand in found {
        if !chosen.is_empty() && cand.0 < min_extra {
            break;
        }
        if chosen.iter().any(|c| rect_iou_px(c.1, cand.1) > 0.2) {
            continue;
        }
        chosen.push(cand);
        if chosen.len() >= 12 {
            break;
        }
    }
    chosen.sort_by_key(|c| (c.1[1], c.1[0]));
    chosen
        .into_iter()
        .map(|(sc, [gx, gy, tw, th], tint)| AssetMatch {
            asset_name: name.to_string(),
            native_px: [aw, ah],
            rendered_bounds_dp: [
                round_dp(gx as f32 * inv_density),
                round_dp(gy as f32 * inv_density),
                round_dp(tw as f32 * inv_density),
                round_dp(th as f32 * inv_density),
            ],
            estimated_corner_radius_dp: 0.0,
            tint_hex: (tint != 0).then(|| format_hex_rgb(tint)),
            located: true,
            located_in_state: None,
            role: "icon".to_string(),
            score: sc,
        })
        .collect()
}

/// Intersection-over-union of two `[x, y, w, h]` pixel rects.
fn rect_iou_px(a: [u32; 4], b: [u32; 4]) -> f32 {
    let ix0 = a[0].max(b[0]);
    let iy0 = a[1].max(b[1]);
    let ix1 = (a[0] + a[2]).min(b[0] + b[2]);
    let iy1 = (a[1] + a[3]).min(b[1] + b[3]);
    if ix1 <= ix0 || iy1 <= iy0 {
        return 0.0;
    }
    let inter = ((ix1 - ix0) * (iy1 - iy0)) as f32;
    let union = (a[2] * a[3] + b[2] * b[3]) as f32 - inter;
    inter / union.max(1.0)
}

pub(crate) fn match_photographic_asset(
    golden: &RgbaImage,
    asset: &RgbaImage,
    name: &str,
    canvas_bg_rgb: u32,
    inv_density: f32,
) -> Option<AssetMatch> {
    let gw = golden.width();
    let gh = golden.height();
    let aw = asset.width();
    let ah = asset.height();

    // Sample the central 50% of the asset into a 12x12 RGB signature so both circular
    // avatars and `objectFit: cover` crops match reliably.
    let sig_n = 12u32;
    let mut asset_sig = [[0u8; 3]; 144];
    for sy in 0..sig_n {
        for sx in 0..sig_n {
            let ax = (aw as f32 * (0.25 + 0.5 * (sx as f32 + 0.5) / sig_n as f32)) as u32;
            let ay = (ah as f32 * (0.25 + 0.5 * (sy as f32 + 0.5) / sig_n as f32)) as u32;
            let p = asset.get_pixel(ax.min(aw - 1), ay.min(ah - 1)).0;
            asset_sig[(sy * sig_n + sx) as usize] = [p[0], p[1], p[2]];
        }
    }

    // Find candidate high-variance textured bounding boxes in `golden` by scanning
    // non-background connected components that have high local pixel gradient.
    let cell = 6u32;
    let cw = (gw + cell - 1) / cell;
    let ch = (gh + cell - 1) / cell;
    let mut textured = vec![false; (cw * ch) as usize];
    for cy in 0..ch {
        for cx in 0..cw {
            let px0 = cx * cell;
            let py0 = cy * cell;
            let px1 = (px0 + cell).min(gw);
            let py1 = (py0 + cell).min(gh);
            let mut non_bg = 0usize;
            for y in py0..py1 {
                for x in px0..px1 {
                    let c = pixel_rgb_at(golden, x, y);
                    if max_channel_delta_rgb(c, canvas_bg_rgb) > 14 {
                        non_bg += 1;
                    }
                }
            }
            if non_bg * 2 >= ((px1 - px0) * (py1 - py0)) as usize {
                textured[(cy * cw + cx) as usize] = true;
            }
        }
    }

    // Check connected textured boxes and also test direct central-patch correlation.
    let mut visited = vec![false; (cw * ch) as usize];
    let mut best_mae = 42.0_f32;
    let mut best_bounds_px: Option<[u32; 4]> = None;

    for cy in 0..ch {
        for cx in 0..cw {
            let idx = (cy * cw + cx) as usize;
            if !textured[idx] || visited[idx] {
                continue;
            }
            let mut stack = vec![(cx, cy)];
            visited[idx] = true;
            let mut min_cx = cx;
            let mut max_cx = cx;
            let mut min_cy = cy;
            let mut max_cy = cy;
            while let Some((ux, uy)) = stack.pop() {
                min_cx = min_cx.min(ux);
                max_cx = max_cx.max(ux);
                min_cy = min_cy.min(uy);
                max_cy = max_cy.max(uy);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let nx = ux as i32 + dx;
                        let ny = uy as i32 + dy;
                        if nx >= 0 && nx < cw as i32 && ny >= 0 && ny < ch as i32 {
                            let n_idx = (ny as u32 * cw + nx as u32) as usize;
                            if textured[n_idx] && !visited[n_idx] {
                                visited[n_idx] = true;
                                stack.push((nx as u32, ny as u32));
                            }
                        }
                    }
                }
            }

            // Refine exact pixel bounds `[x0, y0, x1, y1]` inside `[min_cx*cell ..
            // (max_cx+1)*cell]`.
            let rx0 = min_cx * cell;
            let ry0 = min_cy * cell;
            let rx1 = ((max_cx + 1) * cell).min(gw);
            let ry1 = ((max_cy + 1) * cell).min(gh);
            let Some([x0, y0, x1, y1]) =
                tighten_non_bg_bounds(golden, rx0, ry0, rx1, ry1, canvas_bg_rgb)
            else {
                continue;
            };
            let bw = x1 - x0;
            let bh = y1 - y0;
            if bw < 16 || bh < 16 {
                continue;
            }

            let mae = compute_central_signature_mae(golden, x0, y0, bw, bh, &asset_sig, sig_n);
            if mae < best_mae {
                best_mae = mae;
                best_bounds_px = Some([x0, y0, bw, bh]);
            }
        }
    }

    let [x0, y0, bw, bh] = best_bounds_px?;
    let r_dp = estimate_asset_corner_radius_dp(
        golden,
        x0,
        y0,
        x0 + bw,
        y0 + bh,
        canvas_bg_rgb,
        inv_density,
    );
    Some(AssetMatch {
        asset_name: name.to_string(),
        native_px: [aw, ah],
        rendered_bounds_dp: [
            round_dp(x0 as f32 * inv_density),
            round_dp(y0 as f32 * inv_density),
            round_dp(bw as f32 * inv_density),
            round_dp(bh as f32 * inv_density),
        ],
        estimated_corner_radius_dp: r_dp,
        tint_hex: None,
        located: true,
        located_in_state: None,
        role: String::new(),
        score: (1.0 - best_mae / 42.0).clamp(0.0, 1.0),
    })
}

pub(crate) fn tighten_non_bg_bounds(
    img: &RgbaImage,
    rx0: u32,
    ry0: u32,
    rx1: u32,
    ry1: u32,
    bg_rgb: u32,
) -> Option<[u32; 4]> {
    let mut x0 = rx1;
    let mut y0 = ry1;
    let mut x1 = rx0;
    let mut y1 = ry0;
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if max_channel_delta_rgb(pixel_rgb_at(img, x, y), bg_rgb) > 14 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 > x0 && y1 > y0 {
        Some([x0, y0, x1, y1])
    } else {
        None
    }
}

pub(crate) fn compute_central_signature_mae(
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    bw: u32,
    bh: u32,
    asset_sig: &[[u8; 3]; 144],
    sig_n: u32,
) -> f32 {
    let mut total_err = 0u32;
    for sy in 0..sig_n {
        for sx in 0..sig_n {
            let gx = x0 + (bw as f32 * (0.25 + 0.5 * (sx as f32 + 0.5) / sig_n as f32)) as u32;
            let gy = y0 + (bh as f32 * (0.25 + 0.5 * (sy as f32 + 0.5) / sig_n as f32)) as u32;
            let p = golden.get_pixel(gx.min(golden.width() - 1), gy.min(golden.height() - 1)).0;
            let a = asset_sig[(sy * sig_n + sx) as usize];
            let err = (p[0] as i32 - a[0] as i32).unsigned_abs()
                + (p[1] as i32 - a[1] as i32).unsigned_abs()
                + (p[2] as i32 - a[2] as i32).unsigned_abs();
            total_err += err;
        }
    }
    total_err as f32 / (144.0 * 3.0)
}

/// Estimates the corner radius (in `dp`) of a photographic asset placed at `[x0, y0, x1, y1)`
/// over `bg_rgb`. Any visible coverage (`> 16` channel delta) on the outermost row/column is
/// treated as inside the shape, which corresponds to the arc crossing the bottom edge of the
/// first row (`y = 1`): `x = r - sqrt(2r - 1)`, i.e. `r = inset + 1 + sqrt(2 * inset)`.
pub(crate) fn estimate_asset_corner_radius_dp(
    img: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    bg_rgb: u32,
    inv_density: f32,
) -> f32 {
    let bw = x1.saturating_sub(x0);
    let bh = y1.saturating_sub(y0);
    if bw < 8 || bh < 8 {
        return 0.0;
    }
    let max_r = bw.min(bh) / 2;
    let is_covered = |c: u32| max_channel_delta_rgb(c, bg_rgb) > 16;
    let top_inset = (0..=max_r).find(|&dx| is_covered(pixel_rgb_at(img, x0 + dx, y0)));
    let left_inset = (0..=max_r).find(|&dy| is_covered(pixel_rgb_at(img, x0, y0 + dy)));
    let inset = match (top_inset, left_inset) {
        (Some(t), Some(l)) => t.min(l),
        (Some(v), None) | (None, Some(v)) => v,
        (None, None) => 0,
    };
    if inset == 0 {
        return 0.0;
    }
    let inset_f = inset as f32 + 0.5;
    let r_px = (inset_f + 1.0 + (2.0 * inset_f).sqrt()).min(bw.min(bh) as f32 * 0.5);
    round_dp(r_px * inv_density)
}
