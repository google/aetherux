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

//! Post-render scene-to-golden calibration pass (`AE6301`–`AE6304`).
//!
//! Cross-references a live `UpbNodeTree` and `FlatSceneSnapshot` against a
//! reference golden RGBA buffer to emit source-mapped `AE6301`–`AE6304`
//! diagnostics with exact `#HEX` and `dp` corrections per `UINode`. Shared
//! pixel helpers come from the format-neutral `aether_mock_inspect` crate.

use std::sync::Arc;

use aether_client_core_shared::fast_text::INTS_PER_POSITIONED_RUN;
use aether_client_core_shared::flat_scene::{FlatNodePaintSlot, FlatSceneSnapshot};
use aether_client_core_shared::upb_node_tree::UpbNodeTree;
use aether_common::diagnostic::DiagnosticCode;
use aether_mock_inspect::util::{
    detect_canvas_background_rgb, dominant_mode_rgb, max_channel_delta_rgb, pixel_rgb_at,
};
use image::RgbaImage;
use layout_rust_proto::NodeType;

use crate::render_audit::{
    composite_argb_over, extract_slot_visual_surface, format_hex_rgb, make_geometry_context,
    node_id_str, node_is_intentionally_hidden, node_type_label, round_dp, slot_bounds_dp,
    truncate_preview, AuditGoldenReference, AuditViewportProfile, PendingFinding,
};

// ---------------------------------------------------------------------------
// Pass 3: Post-Render Scene-to-Golden Calibration (`AE6301`–`AE6304`)
// ---------------------------------------------------------------------------

/// Cross-references a solved `UpbNodeTree` and `FlatSceneSnapshot` against a
/// reference golden RGBA image and emits source-mapped `AE6301`–`AE6304`
/// diagnostics into `pending`.
pub(crate) fn audit_scene_against_golden(
    tree: &UpbNodeTree,
    scene: &FlatSceneSnapshot,
    profile: &AuditViewportProfile,
    golden_ref: &AuditGoldenReference,
    actual_rgba: &RgbaImage,
    pending: &mut Vec<PendingFinding>,
) {
    let golden_rgba: &Arc<RgbaImage> = &golden_ref.golden_rgba;
    let gw = golden_rgba.width();
    let gh = golden_rgba.height();
    if gw == 0 || gh == 0 || actual_rgba.width() != gw || actual_rgba.height() != gh {
        return;
    }

    let density = profile.density.max(0.01);
    let inv_density = 1.0 / density;
    let tol = golden_ref.channel_tolerance.max(4);
    let Some(paint_meta) = scene.paint_meta.as_deref() else {
        return;
    };
    let slots = &paint_meta.nodes;
    if slots.is_empty() {
        return;
    }

    // Build parent index map for `slots` using `slot.end` subtree ranges.
    let mut parent_slot_idx: Vec<Option<usize>> = vec![None; slots.len()];
    let mut anc_stack: Vec<usize> = Vec::new();
    for i in 0..slots.len() {
        while let Some(&top) = anc_stack.last() {
            if (slots[top].end as usize) <= i {
                anc_stack.pop();
            } else {
                break;
            }
        }
        parent_slot_idx[i] = anc_stack.last().copied();
        anc_stack.push(i);
    }

    let surfaces: Vec<_> = slots.iter().map(|s| extract_slot_visual_surface(scene, s)).collect();
    let canvas_bg_rgb = detect_canvas_background_rgb(golden_rgba);

    // Track `slot.end` of subtrees already flagged with `AE6304` (layout drift)
    // so we do not emit cascading color/edge warnings on shifted children.
    let mut shifted_subtree_end: usize = 0;

    for (i, slot) in slots.iter().enumerate() {
        if i < shifted_subtree_end {
            continue;
        }
        let Some(node) = tree.node(slot.handle) else {
            continue;
        };
        if node_is_intentionally_hidden(tree, slot.handle, node) {
            continue;
        }

        let [l_f, t_f, r_f, b_f] = slot.border_box;
        let x0 = (l_f.floor().max(0.0) as u32).min(gw);
        let y0 = (t_f.floor().max(0.0) as u32).min(gh);
        let x1 = (r_f.ceil().max(0.0) as u32).min(gw);
        let y1 = (b_f.ceil().max(0.0) as u32).min(gh);
        if x1 <= x0 + 2 || y1 <= y0 + 2 {
            continue;
        }

        let bounds_dp = slot_bounds_dp(slot, inv_density);
        let parent_bounds_dp = parent_slot_idx[i].map(|p| slot_bounds_dp(&slots[p], inv_density));
        let node_id = node_id_str(tree, slot.handle);

        // Quick regional similarity check: skip subtrees that already match >= 97%.
        let sim_0 = region_similarity(actual_rgba, golden_rgba, x0, y0, x1, y1, tol);
        if sim_0 >= 0.97 {
            continue;
        }

        // Compute effective backdrop RGB from ancestor chain.
        let mut chain = Vec::new();
        let mut cur = Some(i);
        while let Some(idx) = cur {
            chain.push(idx);
            cur = parent_slot_idx[idx];
        }
        chain.reverse();

        let mut parent_backdrop_rgb = canvas_bg_rgb;
        let mut cumulative_alpha = 1.0_f32;
        for &anc_idx in &chain[..chain.len().saturating_sub(1)] {
            let s = surfaces[anc_idx];
            cumulative_alpha *= s.alpha;
            if let Some(bg) = s.bg_argb {
                parent_backdrop_rgb =
                    composite_argb_over(bg, cumulative_alpha, parent_backdrop_rgb);
            }
        }
        let own_surface = surfaces[i];
        let own_alpha = cumulative_alpha * own_surface.alpha;
        let own_bg_rgb =
            own_surface.bg_argb.map(|bg| composite_argb_over(bg, own_alpha, parent_backdrop_rgb));

        // -------------------------------------------------------------------
        // 1. AE6304: Cumulative Vertical or Horizontal Drift (1D Strip Correlation)
        // -------------------------------------------------------------------
        if i > 0
            && bounds_dp[2] >= 24.0
            && bounds_dp[3] >= 12.0
            && sim_0 < 0.88
            && has_internal_visual_structure(actual_rgba, x0, y0, x1, y1)
        {
            if let Some((dx_px, dy_px, best_sim)) =
                find_best_strip_offset(actual_rgba, golden_rgba, x0, y0, x1, y1, tol, sim_0)
            {
                let dx_dp = round_dp(dx_px as f32 * inv_density);
                let dy_dp = round_dp(dy_px as f32 * inv_density);
                if dx_dp.abs() >= 2.0 || dy_dp.abs() >= 2.0 {
                    let target_x_dp = round_dp(bounds_dp[0] + dx_dp);
                    let target_y_dp = round_dp(bounds_dp[1] + dy_dp);
                    let drift_desc = if dy_dp.abs() >= dx_dp.abs() {
                        let dir = if dy_dp < 0.0 { "down" } else { "up" };
                        format!(
                            "rendered at `y={:.1}dp`, but matches golden at `y={:.1}dp` (shifted {:.1}dp {dir}; match jumps {:.0}% -> {:.0}%)",
                            bounds_dp[1],
                            target_y_dp,
                            dy_dp.abs(),
                            sim_0 * 100.0,
                            best_sim * 100.0
                        )
                    } else {
                        let dir = if dx_dp < 0.0 { "right" } else { "left" };
                        format!(
                            "rendered at `x={:.1}dp`, but matches golden at `x={:.1}dp` (shifted {:.1}dp {dir}; match jumps {:.0}% -> {:.0}%)",
                            bounds_dp[0],
                            target_x_dp,
                            dx_dp.abs(),
                            sim_0 * 100.0,
                            best_sim * 100.0
                        )
                    };
                    let fix_msg = if dy_dp < 0.0 {
                        format!(
                            "Reduce preceding vertical height, padding, or gap by {:.1}dp so this `{}` aligns at `y={:.1}dp`.",
                            dy_dp.abs(),
                            node_type_label(slot.node_type),
                            target_y_dp
                        )
                    } else if dy_dp > 0.0 {
                        format!(
                            "Increase preceding vertical height, padding, or gap by {:.1}dp so this `{}` aligns at `y={:.1}dp`.",
                            dy_dp.abs(),
                            node_type_label(slot.node_type),
                            target_y_dp
                        )
                    } else {
                        format!(
                            "Adjust horizontal offset/padding by {:+.1}dp so this `{}` aligns at `x={:.1}dp`.",
                            dx_dp,
                            node_type_label(slot.node_type),
                            target_x_dp
                        )
                    };

                    pending.push(PendingFinding {
                        code: DiagnosticCode::GoldenVerticalOrHorizontalDrift,
                        node_id: node_id.clone(),
                        secondary_node_id: None,
                        viewport_name: Some(profile.name.clone()),
                        message: format!(
                            "`{}` (`{node_id}`) is shifted vs. golden: {drift_desc}.",
                            node_type_label(slot.node_type)
                        ),
                        suggested_fix: fix_msg,
                        geometry: Some(make_geometry_context(
                            tree,
                            slot.handle,
                            profile,
                            bounds_dp,
                            parent_bounds_dp,
                        )),
                    });
                    shifted_subtree_end = (slot.end as usize).min(slots.len());
                    continue;
                }
            }
        }

        // -------------------------------------------------------------------
        // 2. AE6301: Background Fill Color Mismatch vs. Golden
        // -------------------------------------------------------------------
        if let Some(actual_bg) = own_bg_rgb {
            if max_channel_delta_rgb(actual_bg, parent_backdrop_rgb) > 4 {
                if let Some((golden_bg, agreement_pct)) = sample_uncovered_background_in_golden(
                    actual_rgba,
                    golden_rgba,
                    slots,
                    i,
                    x0,
                    y0,
                    x1,
                    y1,
                    actual_bg,
                ) {
                    let delta = max_channel_delta_rgb(actual_bg, golden_bg);
                    if delta > tol && agreement_pct >= 0.45 {
                        let actual_hex = format_hex_rgb(actual_bg);
                        let golden_hex = format_hex_rgb(golden_bg);
                        pending.push(PendingFinding {
                            code: DiagnosticCode::GoldenBackgroundColorMismatch,
                            node_id: node_id.clone(),
                            secondary_node_id: None,
                            viewport_name: Some(profile.name.clone()),
                            message: format!(
                                "`{}` (`{node_id}`) paints background `{actual_hex}`, but golden region [{:.1}, {:.1}, {:.1}, {:.1}]dp has solid fill `{golden_hex}` (max channel delta: {delta} > tolerance {tol}).",
                                node_type_label(slot.node_type),
                                bounds_dp[0],
                                bounds_dp[1],
                                bounds_dp[2],
                                bounds_dp[3],
                            ),
                            suggested_fix: format!(
                                "Change background color on `{}` from `{actual_hex}` to `{golden_hex}`.",
                                node_type_label(slot.node_type)
                            ),
                            geometry: Some(make_geometry_context(
                                tree,
                                slot.handle,
                                profile,
                                bounds_dp,
                                parent_bounds_dp,
                            )),
                        });
                    }
                }
            }
        }

        // -------------------------------------------------------------------
        // 3. AE6302: Foreground / Text Color Mismatch vs. Golden
        // -------------------------------------------------------------------
        if slot.node_type == NodeType::Text && !slot.glyph_runs.is_empty() {
            let effective_bg = own_bg_rgb.unwrap_or(parent_backdrop_rgb);
            if let Some(actual_fg) =
                extract_first_glyph_run_fg(scene, slot, own_alpha, effective_bg)
            {
                if let Some(golden_fg) =
                    sample_golden_extremum_foreground(golden_rgba, x0, y0, x1, y1, effective_bg)
                {
                    let delta = max_channel_delta_rgb(actual_fg, golden_fg);
                    if delta > tol {
                        let raw_text_cow = tree.coalesced_text(slot.handle);
                        let raw_text = raw_text_cow
                            .as_deref()
                            .unwrap_or_else(|| node.text_value().to_str().unwrap_or(""))
                            .trim();
                        let preview = truncate_preview(raw_text, 24);
                        let actual_hex = format_hex_rgb(actual_fg);
                        let golden_hex = format_hex_rgb(golden_fg);
                        pending.push(PendingFinding {
                            code: DiagnosticCode::GoldenForegroundColorMismatch,
                            node_id: node_id.clone(),
                            secondary_node_id: None,
                            viewport_name: Some(profile.name.clone()),
                            message: format!(
                                "Text \"{preview}\" (`{node_id}`) renders with foreground `{actual_hex}`, but golden text in [{:.1}, {:.1}, {:.1}, {:.1}]dp has foreground `{golden_hex}` (max channel delta: {delta} > tolerance {tol}).",
                                bounds_dp[0],
                                bounds_dp[1],
                                bounds_dp[2],
                                bounds_dp[3],
                            ),
                            suggested_fix: format!(
                                "Change text `color` on \"{preview}\" from `{actual_hex}` to `{golden_hex}`."
                            ),
                            geometry: Some(make_geometry_context(
                                tree,
                                slot.handle,
                                profile,
                                bounds_dp,
                                parent_bounds_dp,
                            )),
                        });
                    }
                }
            }
        }

        // -------------------------------------------------------------------
        // 4. AE6303: Element Size / Edge Mismatch vs. Golden (`width` / `height`)
        // -------------------------------------------------------------------
        let is_sized_visual_box = slot.node_type == NodeType::Image
            || (own_bg_rgb.is_some_and(|bg| max_channel_delta_rgb(bg, parent_backdrop_rgb) > 12));
        if i > 0 && is_sized_visual_box && bounds_dp[2] >= 12.0 && bounds_dp[3] >= 12.0 {
            if let Some((edge_msg, fix_msg)) = detect_node_edge_mismatch(
                actual_rgba,
                golden_rgba,
                x0,
                y0,
                x1,
                y1,
                parent_backdrop_rgb,
                inv_density,
                bounds_dp,
                node_type_label(slot.node_type),
            ) {
                pending.push(PendingFinding {
                    code: DiagnosticCode::GoldenNodeBoundsMismatch,
                    node_id: node_id.clone(),
                    secondary_node_id: None,
                    viewport_name: Some(profile.name.clone()),
                    message: format!(
                        "`{}` (`{node_id}`) size/edge mismatch vs. golden: {edge_msg}",
                        node_type_label(slot.node_type)
                    ),
                    suggested_fix: fix_msg,
                    geometry: Some(make_geometry_context(
                        tree,
                        slot.handle,
                        profile,
                        bounds_dp,
                        parent_bounds_dp,
                    )),
                });
            }
        }
    }
}

fn region_similarity(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    tol: i32,
) -> f64 {
    let mut matched = 0usize;
    let mut total = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            total += 1;
            let ca = pixel_rgb_at(actual, x, y);
            let cg = pixel_rgb_at(golden, x, y);
            if max_channel_delta_rgb(ca, cg) <= tol {
                matched += 1;
            }
        }
    }
    if total == 0 {
        1.0
    } else {
        matched as f64 / total as f64
    }
}

fn has_internal_visual_structure(img: &RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> bool {
    let first = pixel_rgb_at(img, x0, y0);
    let mut distinct = 0usize;
    let step_x = ((x1 - x0) / 16).max(1);
    let step_y = ((y1 - y0) / 8).max(1);
    for y in (y0..y1).step_by(step_y as usize) {
        for x in (x0..x1).step_by(step_x as usize) {
            if max_channel_delta_rgb(pixel_rgb_at(img, x, y), first) > 16 {
                distinct += 1;
                if distinct >= 4 {
                    return true;
                }
            }
        }
    }
    false
}

fn find_best_strip_offset(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    tol: i32,
    sim_0: f64,
) -> Option<(i32, i32, f64)> {
    let gw = golden.width() as i32;
    let gh = golden.height() as i32;
    let mut best_sim = sim_0;
    let mut best_offset = (0i32, 0i32);

    // 1. Vertical offset search (`dy` in -36..=36 px).
    for dy in -36i32..=36 {
        if dy.abs() < 3 {
            continue;
        }
        if (y0 as i32 + dy) < 0 || (y1 as i32 + dy) > gh {
            continue;
        }
        let sim = shifted_similarity_sampled(actual, golden, x0, y0, x1, y1, 0, dy, tol);
        if sim > best_sim {
            best_sim = sim;
            best_offset = (0, dy);
        }
    }

    // 2. Horizontal offset search (`dx` in -36..=36 px) if no strong vertical shift was found.
    if best_sim - sim_0 < 0.18 {
        for dx in -36i32..=36 {
            if dx.abs() < 3 {
                continue;
            }
            if (x0 as i32 + dx) < 0 || (x1 as i32 + dx) > gw {
                continue;
            }
            let sim = shifted_similarity_sampled(actual, golden, x0, y0, x1, y1, dx, 0, tol);
            if sim > best_sim {
                best_sim = sim;
                best_offset = (dx, 0);
            }
        }
    }

    if best_sim >= 0.82 && (best_sim - sim_0) >= 0.18 {
        Some((best_offset.0, best_offset.1, best_sim))
    } else {
        None
    }
}

fn shifted_similarity_sampled(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    dx: i32,
    dy: i32,
    tol: i32,
) -> f64 {
    let mut matched = 0usize;
    let mut total = 0usize;
    for y in (y0..y1).step_by(2) {
        let gy = (y as i32 + dy) as u32;
        for x in (x0..x1).step_by(2) {
            let gx = (x as i32 + dx) as u32;
            total += 1;
            if max_channel_delta_rgb(pixel_rgb_at(actual, x, y), pixel_rgb_at(golden, gx, gy))
                <= tol
            {
                matched += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        matched as f64 / total as f64
    }
}

fn sample_uncovered_background_in_golden(
    actual: &RgbaImage,
    golden: &RgbaImage,
    slots: &[FlatNodePaintSlot],
    slot_idx: usize,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    actual_bg_rgb: u32,
) -> Option<(u32, f64)> {
    let end = (slots[slot_idx].end as usize).min(slots.len());
    let child_boxes: Vec<[f32; 4]> =
        slots[(slot_idx + 1)..end].iter().map(|s| s.border_box).collect();

    let inset_x = ((x1 - x0) / 8).clamp(2, 12);
    let inset_y = ((y1 - y0) / 8).clamp(2, 12);
    if x1 <= x0 + inset_x * 2 || y1 <= y0 + inset_y * 2 {
        return None;
    }

    let mut golden_samples = Vec::new();
    for y in (y0 + inset_y)..(y1 - inset_y) {
        for x in (x0 + inset_x)..(x1 - inset_x) {
            let xf = x as f32 + 0.5;
            let yf = y as f32 + 0.5;
            if child_boxes.iter().any(|&[cl, ct, cr, cb]| {
                xf >= cl - 1.0 && xf <= cr + 1.0 && yf >= ct - 1.0 && yf <= cb + 1.0
            }) {
                continue;
            }
            // Confirm `actual` painted its solid background color at `(x, y)`.
            if max_channel_delta_rgb(pixel_rgb_at(actual, x, y), actual_bg_rgb) <= 4 {
                golden_samples.push(pixel_rgb_at(golden, x, y));
            }
        }
    }

    if golden_samples.len() < 12 {
        return None;
    }
    let (mode_rgb, cluster_count) = dominant_mode_rgb(&golden_samples)?;
    let agreement = cluster_count as f64 / golden_samples.len() as f64;
    Some((mode_rgb, agreement))
}

fn extract_first_glyph_run_fg(
    scene: &FlatSceneSnapshot,
    slot: &FlatNodePaintSlot,
    cumulative_alpha: f32,
    backdrop_rgb: u32,
) -> Option<u32> {
    let run_start = slot.glyph_runs.start as usize;
    let run_end = slot.glyph_runs.end as usize;
    for run_idx in run_start..run_end {
        let base = run_idx * INTS_PER_POSITIONED_RUN;
        if base + INTS_PER_POSITIONED_RUN > scene.glyph_runs.len() {
            break;
        }
        let r = &scene.glyph_runs[base..base + INTS_PER_POSITIONED_RUN];
        let glyph_count = r[6].max(0) as usize;
        let fg_argb = r[2] as u32;
        if glyph_count > 0 && (fg_argb >> 24) > 0 {
            return Some(composite_argb_over(fg_argb, cumulative_alpha, backdrop_rgb));
        }
    }
    None
}

fn sample_golden_extremum_foreground(
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    backdrop_rgb: u32,
) -> Option<u32> {
    let gw = golden.width();
    let gh = golden.height();
    let sx0 = x0.saturating_sub(2).max(1);
    let sy0 = y0.saturating_sub(2).max(1);
    let sx1 = (x1 + 2).min(gw.saturating_sub(1));
    let sy1 = (y1 + 2).min(gh.saturating_sub(1));
    if sx1 <= sx0 || sy1 <= sy0 {
        return None;
    }

    let mut extrema = Vec::new();
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let c = pixel_rgb_at(golden, x, y);
            let dist = max_channel_delta_rgb(c, backdrop_rgb);
            if dist < 28 {
                continue;
            }
            let mut is_ext = true;
            for ny in (y - 1)..=(y + 1) {
                for nx in (x - 1)..=(x + 1) {
                    if nx == x && ny == y {
                        continue;
                    }
                    if max_channel_delta_rgb(pixel_rgb_at(golden, nx, ny), backdrop_rgb) > dist {
                        is_ext = false;
                        break;
                    }
                }
                if !is_ext {
                    break;
                }
            }
            if is_ext {
                extrema.push(c);
            }
        }
    }

    if extrema.len() < 3 {
        return None;
    }
    dominant_mode_rgb(&extrema).map(|(c, _)| c)
}

fn detect_node_edge_mismatch(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    parent_bg_rgb: u32,
    inv_density: f32,
    bounds_dp: [f32; 4],
    type_label: &str,
) -> Option<(String, String)> {
    let gw = golden.width();
    let gh = golden.height();
    let max_scan_px = (18.0 / inv_density).round().max(6.0) as i32;

    // Check bottom edge (`y1`): if top edge (`y0`) aligns within 2px in golden,
    // scan `y1 + dy` (`-max_scan_px..=max_scan_px`) for where the golden transitions
    // between non-background content and `parent_bg_rgb`.
    let mid_x0 = x0 + (x1 - x0) / 4;
    let mid_x1 = x1 - (x1 - x0) / 4;
    // Only trust a golden boundary when `actual` itself shows a clean node/backdrop
    // transition at `y1` (otherwise e.g. an abutting sibling hides the real edge).
    let actual_has_bottom_edge = mid_x1 > mid_x0 + 4
        && find_horizontal_boundary_y(
            actual,
            mid_x0,
            mid_x1,
            y1 as i32,
            2,
            gh as i32,
            parent_bg_rgb,
        )
        .is_some();
    if actual_has_bottom_edge {
        if let Some(golden_y1) = find_horizontal_boundary_y(
            golden,
            mid_x0,
            mid_x1,
            y1 as i32,
            max_scan_px,
            gh as i32,
            parent_bg_rgb,
        ) {
            let dy_px = golden_y1 - y1 as i32;
            let dy_dp = round_dp(dy_px as f32 * inv_density);
            if dy_dp.abs() >= 2.0 {
                let target_h_dp = round_dp(bounds_dp[3] + dy_dp);
                if target_h_dp >= 4.0 {
                    let msg = format!(
                        "rendered height is `{:.1}dp` (bottom edge at `y={:.1}dp`), but golden visual boundary ends at `y={:.1}dp` (suggested height: `{:.1}dp`, delta: `{:+.1}dp`).",
                        bounds_dp[3],
                        bounds_dp[1] + bounds_dp[3],
                        round_dp(golden_y1 as f32 * inv_density),
                        target_h_dp,
                        dy_dp
                    );
                    let fix = format!(
                        "Change `height` on `{type_label}` from `{:.0}dp` to `{:.0}dp`.",
                        bounds_dp[3], target_h_dp
                    );
                    return Some((msg, fix));
                }
            }
        }
    }

    // Check right edge (`x1`) similarly.
    let mid_y0 = y0 + (y1 - y0) / 4;
    let mid_y1 = y1 - (y1 - y0) / 4;
    let actual_has_right_edge = mid_y1 > mid_y0 + 4
        && find_vertical_boundary_x(actual, mid_y0, mid_y1, x1 as i32, 2, gw as i32, parent_bg_rgb)
            .is_some();
    if actual_has_right_edge {
        if let Some(golden_x1) = find_vertical_boundary_x(
            golden,
            mid_y0,
            mid_y1,
            x1 as i32,
            max_scan_px,
            gw as i32,
            parent_bg_rgb,
        ) {
            let dx_px = golden_x1 - x1 as i32;
            let dx_dp = round_dp(dx_px as f32 * inv_density);
            if dx_dp.abs() >= 2.0 {
                let target_w_dp = round_dp(bounds_dp[2] + dx_dp);
                if target_w_dp >= 4.0 {
                    let msg = format!(
                        "rendered width is `{:.1}dp` (right edge at `x={:.1}dp`), but golden visual boundary ends at `x={:.1}dp` (suggested width: `{:.1}dp`, delta: `{:+.1}dp`).",
                        bounds_dp[2],
                        bounds_dp[0] + bounds_dp[2],
                        round_dp(golden_x1 as f32 * inv_density),
                        target_w_dp,
                        dx_dp
                    );
                    let fix = format!(
                        "Change `width` on `{type_label}` from `{:.0}dp` to `{:.0}dp`.",
                        bounds_dp[2], target_w_dp
                    );
                    return Some((msg, fix));
                }
            }
        }
    }

    None
}

/// Finds `y` near `ref_y` (`ref_y - max_scan ..= ref_y + max_scan`) where rows above `y`
/// are predominantly non-`bg_rgb` (`>= 75%`) and rows at/below `y` are predominantly `bg_rgb` (`>=
/// 85%`).
fn find_horizontal_boundary_y(
    img: &RgbaImage,
    x_start: u32,
    x_end: u32,
    ref_y: i32,
    max_scan: i32,
    img_h: i32,
    bg_rgb: u32,
) -> Option<i32> {
    let span = (x_end - x_start) as usize;
    if span == 0 {
        return None;
    }
    let is_row_bg = |y: i32| -> bool {
        if y < 0 || y >= img_h {
            return true;
        }
        let mut bg_cnt = 0usize;
        for x in x_start..x_end {
            if max_channel_delta_rgb(pixel_rgb_at(img, x, y as u32), bg_rgb) <= 12 {
                bg_cnt += 1;
            }
        }
        bg_cnt * 100 >= span * 85
    };
    let is_row_fg = |y: i32| -> bool {
        if y < 0 || y >= img_h {
            return false;
        }
        let mut fg_cnt = 0usize;
        for x in x_start..x_end {
            if max_channel_delta_rgb(pixel_rgb_at(img, x, y as u32), bg_rgb) > 14 {
                fg_cnt += 1;
            }
        }
        fg_cnt * 100 >= span * 70
    };

    let mut best_y = None;
    let mut best_dist = i32::MAX;
    for y in (ref_y - max_scan)..=(ref_y + max_scan) {
        if y <= 2 || y >= img_h - 2 {
            continue;
        }
        if is_row_fg(y - 1) && is_row_fg(y - 2) && is_row_bg(y) && is_row_bg(y + 1) {
            let d = (y - ref_y).abs();
            if d < best_dist {
                best_dist = d;
                best_y = Some(y);
            }
        }
    }
    best_y
}

fn find_vertical_boundary_x(
    img: &RgbaImage,
    y_start: u32,
    y_end: u32,
    ref_x: i32,
    max_scan: i32,
    img_w: i32,
    bg_rgb: u32,
) -> Option<i32> {
    let span = (y_end - y_start) as usize;
    if span == 0 {
        return None;
    }
    let is_col_bg = |x: i32| -> bool {
        if x < 0 || x >= img_w {
            return true;
        }
        let mut bg_cnt = 0usize;
        for y in y_start..y_end {
            if max_channel_delta_rgb(pixel_rgb_at(img, x as u32, y), bg_rgb) <= 12 {
                bg_cnt += 1;
            }
        }
        bg_cnt * 100 >= span * 85
    };
    let is_col_fg = |x: i32| -> bool {
        if x < 0 || x >= img_w {
            return false;
        }
        let mut fg_cnt = 0usize;
        for y in y_start..y_end {
            if max_channel_delta_rgb(pixel_rgb_at(img, x as u32, y), bg_rgb) > 14 {
                fg_cnt += 1;
            }
        }
        fg_cnt * 100 >= span * 70
    };

    let mut best_x = None;
    let mut best_dist = i32::MAX;
    for x in (ref_x - max_scan)..=(ref_x + max_scan) {
        if x <= 2 || x >= img_w - 2 {
            continue;
        }
        if is_col_fg(x - 1) && is_col_fg(x - 2) && is_col_bg(x) && is_col_bg(x + 1) {
            let d = (x - ref_x).abs();
            if d < best_dist {
                best_dist = d;
                best_x = Some(x);
            }
        }
    }
    best_x
}
