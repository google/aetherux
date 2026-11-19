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
    let aw = actual_rgba.width();
    let ah = actual_rgba.height();
    let min_h = ah.min(gh);
    if gw == 0 || min_h == 0 || aw != gw {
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

    // Check total document/root height vs. golden height on unbounded-height (`390x0`) renders.
    let ah_dp = round_dp(ah as f32 * inv_density);
    let gh_dp = round_dp(gh as f32 * inv_density);
    let root_h_delta_dp = round_dp(gh_dp - ah_dp);
    if root_h_delta_dp.abs() >= 12.0 {
        let root_slot = &slots[0];
        let root_id = node_id_str(tree, root_slot.handle);
        let root_bounds_dp = slot_bounds_dp(root_slot, inv_density);
        let root_label = node_type_label(root_slot.node_type);
        let (dir_word, fix_msg) = if root_h_delta_dp > 0.0 {
            (
                "shorter",
                format!(
                    "Increase section bottom padding, vertical spacing, or missing element heights by {:.0}dp in total so the root `{root_label}` height matches `{:.0}dp`.",
                    root_h_delta_dp.abs(),
                    gh_dp
                ),
            )
        } else {
            (
                "taller",
                format!(
                    "Reduce vertical padding, item spacing, or card heights by {:.0}dp in total so the root `{root_label}` height matches `{:.0}dp`.",
                    root_h_delta_dp.abs(),
                    gh_dp
                ),
            )
        };
        pending.push(PendingFinding {
            code: DiagnosticCode::GoldenNodeBoundsMismatch,
            node_id: root_id.clone(),
            secondary_node_id: None,
            viewport_name: Some(profile.name.clone()),
            message: format!(
                "Root `{root_label}` (`{root_id}`) rendered height is `{ah_dp:.1}dp`, but golden image height is `{gh_dp:.1}dp` ({:.1}dp {dir_word} than golden).",
                root_h_delta_dp.abs()
            ),
            suggested_fix: fix_msg,
            geometry: Some(make_geometry_context(
                tree,
                root_slot.handle,
                profile,
                root_bounds_dp,
                None,
            )),
        });
    }

    // Track running layout shift `(dx_px, dy_px)` across top-to-bottom traversal and
    // per-slot inherited shifts so:
    // 1. `AE6304` reports each new vertical/horizontal drift change once (with both incremental and
    //    cumulative dp offsets) instead of repeating for every sibling.
    // 2. `AE6301`, `AE6302`, and `AE6303` sample the golden image at the shift-compensated
    //    coordinates `(x + dx_px, y + dy_px)` and verify glyph/region alignment rather than
    //    emitting false color mismatches against unrelated elements at unshifted `(x, y)`.
    let mut inherited_shift: Vec<(i32, i32)> = vec![(0, 0); slots.len()];
    let mut shifted_subtree_end: usize = 0;
    let mut running_dx_px: i32 = 0;
    let mut running_dy_px: i32 = 0;
    let mut last_reported_dy_px: i32 = 0;
    let mut last_reported_y_dp: Option<f32> = None;

    for (i, slot) in slots.iter().enumerate() {
        let Some(node) = tree.node(slot.handle) else {
            continue;
        };
        if node_is_intentionally_hidden(tree, slot.handle, node) {
            continue;
        }

        let [l_f, t_f, r_f, b_f] = slot.border_box;
        let x0 = (l_f.floor().max(0.0) as u32).min(gw);
        let y0 = (t_f.floor().max(0.0) as u32).min(min_h);
        let x1 = (r_f.ceil().max(0.0) as u32).min(gw);
        let y1 = (b_f.ceil().max(0.0) as u32).min(min_h);
        if x1 <= x0 + 2 || y1 <= y0 + 2 {
            continue;
        }

        let bounds_dp = slot_bounds_dp(slot, inv_density);
        let parent_bounds_dp = parent_slot_idx[i].map(|p| slot_bounds_dp(&slots[p], inv_density));
        let node_id = node_id_str(tree, slot.handle);

        let (parent_dx_px, parent_dy_px) = parent_slot_idx[i]
            .map(|p| inherited_shift[p])
            .unwrap_or((running_dx_px, running_dy_px));
        inherited_shift[i] = (parent_dx_px, parent_dy_px);

        // Quick regional similarity check at unshifted `(0, 0)`.
        let sim_0 = region_similarity(actual_rgba, golden_rgba, x0, y0, x1, y1, tol);
        if sim_0 >= 0.97 {
            if i >= shifted_subtree_end && bounds_dp[2] >= 48.0 && bounds_dp[3] >= 16.0 {
                running_dx_px = 0;
                running_dy_px = 0;
            }
            inherited_shift[i] = (0, 0);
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
        // 1. AE6304: Cumulative Vertical or Horizontal Drift (Shift-Aware Strip Correlation)
        // -------------------------------------------------------------------
        let mut eff_dx_px = parent_dx_px;
        let mut eff_dy_px = parent_dy_px;
        let has_structure = has_internal_visual_structure(actual_rgba, x0, y0, x1, y1);

        if i > 0 && bounds_dp[2] >= 24.0 && bounds_dp[3] >= 12.0 && has_structure {
            let effective_bg_for_shift = own_bg_rgb.unwrap_or(parent_backdrop_rgb);
            if let Some((dx_px, dy_px, best_sim)) = find_best_strip_offset(
                actual_rgba,
                golden_rgba,
                x0,
                y0,
                x1,
                y1,
                tol,
                sim_0,
                parent_dx_px,
                parent_dy_px,
                effective_bg_for_shift,
            ) {
                eff_dx_px = dx_px;
                eff_dy_px = dy_px;
                inherited_shift[i] = (dx_px, dy_px);
                running_dx_px = dx_px;
                running_dy_px = dy_px;

                let dx_dp = round_dp(dx_px as f32 * inv_density);
                let dy_dp = round_dp(dy_px as f32 * inv_density);
                let delta_dy_dp = round_dp((dy_px - last_reported_dy_px) as f32 * inv_density);
                let should_report_drift = i >= shifted_subtree_end
                    && ((dy_dp.abs() >= 2.0
                        && delta_dy_dp.abs() >= 2.5
                        && last_reported_y_dp.is_none_or(|prev_y| bounds_dp[1] >= prev_y + 8.0))
                        || (dx_dp.abs() >= 2.0 && dy_dp.abs() < 2.0));

                if should_report_drift {
                    let target_x_dp = round_dp(bounds_dp[0] + dx_dp);
                    let target_y_dp = round_dp(bounds_dp[1] + dy_dp);
                    let drift_desc = if dy_dp.abs() >= dx_dp.abs() {
                        let dir = if dy_dp < 0.0 { "down" } else { "up" };
                        let incr_note = if let Some(prev_y) = last_reported_y_dp {
                            if (delta_dy_dp - dy_dp).abs() >= 1.0 {
                                format!(
                                    "; {:+.1}dp incremental drift since `y={:.1}dp`",
                                    -delta_dy_dp, prev_y
                                )
                            } else {
                                String::new()
                            }
                        } else {
                            String::new()
                        };
                        format!(
                            "rendered at `y={:.1}dp`, but matches golden at `y={:.1}dp` (shifted {:.1}dp {dir}{incr_note}; match jumps {:.0}% -> {:.0}%)",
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
                    let step_dy_dp = if last_reported_y_dp.is_some() { delta_dy_dp } else { dy_dp };
                    let region_where = if let Some(prev_y) = last_reported_y_dp {
                        format!("between `y={:.1}dp` and `y={:.1}dp`", prev_y, bounds_dp[1])
                    } else {
                        format!(
                            "above `y={:.1}dp` (in the top header / preceding sibling)",
                            bounds_dp[1]
                        )
                    };
                    let fix_msg = if step_dy_dp < 0.0 {
                        format!(
                            "Reduce vertical height, padding, or gap {region_where} by {:.1}dp so this `{}` aligns at `y={:.1}dp`.",
                            step_dy_dp.abs(),
                            node_type_label(slot.node_type),
                            target_y_dp
                        )
                    } else if step_dy_dp > 0.0 {
                        let missing_hint = if step_dy_dp >= 32.0 {
                            " (check for a missing child element such as an Image/AsyncImage, media block, or card section)"
                        } else {
                            ""
                        };
                        format!(
                            "Increase vertical height, padding, or gap {region_where} by {:.1}dp{missing_hint} so this `{}` aligns at `y={:.1}dp`.",
                            step_dy_dp.abs(),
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
                    last_reported_dy_px = dy_px;
                    last_reported_y_dp = Some(bounds_dp[1]);
                    shifted_subtree_end = (slot.end as usize).min(slots.len());
                }
            }
        }

        // Verify whether the inherited `(eff_dx_px, eff_dy_px)` actually aligns this node better
        // than `(0, 0)`. If `(0, 0)` is better (or neither aligns), pick the higher-similarity one.
        let (eff_dx_px, eff_dy_px, eff_sim) = if eff_dx_px != 0 || eff_dy_px != 0 {
            if (x0 as i32 + eff_dx_px) >= 0
                && (x1 as i32 + eff_dx_px) <= gw as i32
                && (y0 as i32 + eff_dy_px) >= 0
                && (y1 as i32 + eff_dy_px) <= gh as i32
            {
                let s_shift = shifted_similarity_sampled(
                    actual_rgba,
                    golden_rgba,
                    x0,
                    y0,
                    x1,
                    y1,
                    eff_dx_px,
                    eff_dy_px,
                    tol,
                    own_bg_rgb.unwrap_or(parent_backdrop_rgb),
                );
                if s_shift >= sim_0 {
                    (eff_dx_px, eff_dy_px, s_shift)
                } else {
                    (0, 0, sim_0)
                }
            } else {
                (0, 0, sim_0)
            }
        } else {
            (0, 0, sim_0)
        };

        let gx0 = (x0 as i32 + eff_dx_px).clamp(0, gw as i32) as u32;
        let gy0 = (y0 as i32 + eff_dy_px).clamp(0, gh as i32) as u32;
        let gx1 = (x1 as i32 + eff_dx_px).clamp(0, gw as i32) as u32;
        let gy1 = (y1 as i32 + eff_dy_px).clamp(0, gh as i32) as u32;
        let shifted_bounds_dp = [
            round_dp(bounds_dp[0] + eff_dx_px as f32 * inv_density),
            round_dp(bounds_dp[1] + eff_dy_px as f32 * inv_density),
            bounds_dp[2],
            bounds_dp[3],
        ];

        // -------------------------------------------------------------------
        // 2. AE6301: Background Fill Color Mismatch vs. Golden (Shift-Compensated)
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
                    eff_dx_px,
                    eff_dy_px,
                    actual_bg,
                ) {
                    let delta = max_channel_delta_rgb(actual_bg, golden_bg);
                    // Avoid suggesting changing a colored card/control to the canvas backdrop
                    // (`#FFFFFF`) when the element is simply unaligned in the golden image.
                    let is_unaligned_backdrop_false_positive =
                        golden_bg == canvas_bg_rgb && actual_bg != canvas_bg_rgb && eff_sim < 0.65;
                    if delta > tol && agreement_pct >= 0.55 && !is_unaligned_backdrop_false_positive
                    {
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
                                shifted_bounds_dp[0],
                                shifted_bounds_dp[1],
                                shifted_bounds_dp[2],
                                shifted_bounds_dp[3],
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
        // 3. AE6302: Foreground / Text Color Mismatch vs. Golden (Shift-Compensated & Verified)
        // -------------------------------------------------------------------
        if slot.node_type == NodeType::Text
            && !slot.glyph_runs.is_empty()
            && gx1 > gx0 + 2
            && gy1 > gy0 + 2
        {
            let raw_text_cow = tree.coalesced_text(slot.handle);
            let raw_text = raw_text_cow
                .as_deref()
                .unwrap_or_else(|| node.text_value().to_str().unwrap_or(""))
                .trim();
            // Skip emoji-only or symbol-only strings (e.g. "🏠", "◀", "▶") where golden
            // may use a vector icon rather than text glyphs.
            let has_alphanumeric = raw_text.chars().any(|c| c.is_ascii_alphanumeric());
            let effective_bg = own_bg_rgb.unwrap_or(parent_backdrop_rgb);
            if has_alphanumeric {
                if let Some(actual_fg) =
                    extract_first_glyph_run_fg(scene, slot, own_alpha, effective_bg)
                {
                    if let Some(golden_fg) = sample_golden_extremum_foreground(
                        golden_rgba,
                        gx0,
                        gy0,
                        gx1,
                        gy1,
                        effective_bg,
                    ) {
                        let delta = max_channel_delta_rgb(actual_fg, golden_fg);
                        if delta > tol
                            && verify_text_glyph_overlap_in_golden(
                                actual_rgba,
                                golden_rgba,
                                x0,
                                y0,
                                x1,
                                y1,
                                eff_dx_px,
                                eff_dy_px,
                                effective_bg,
                                actual_fg,
                                golden_fg,
                            )
                        {
                            let preview = truncate_preview(raw_text, 24);
                            let actual_hex = format_hex_rgb(actual_fg);
                            let golden_hex = format_hex_rgb(golden_fg);
                            let align_note = if eff_dy_px != 0 || eff_dx_px != 0 {
                                format!(
                                    " (aligned at [{:.1}, {:.1}, {:.1}, {:.1}]dp)",
                                    shifted_bounds_dp[0],
                                    shifted_bounds_dp[1],
                                    shifted_bounds_dp[2],
                                    shifted_bounds_dp[3]
                                )
                            } else {
                                format!(
                                    " in [{:.1}, {:.1}, {:.1}, {:.1}]dp",
                                    bounds_dp[0], bounds_dp[1], bounds_dp[2], bounds_dp[3]
                                )
                            };
                            pending.push(PendingFinding {
                                code: DiagnosticCode::GoldenForegroundColorMismatch,
                                node_id: node_id.clone(),
                                secondary_node_id: None,
                                viewport_name: Some(profile.name.clone()),
                                message: format!(
                                    "Text \"{preview}\" (`{node_id}`) renders with foreground `{actual_hex}`, but golden text{align_note} has foreground `{golden_hex}` (max channel delta: {delta} > tolerance {tol}).",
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
        }

        // -------------------------------------------------------------------
        // 4. AE6303: Element Size / Edge Mismatch vs. Golden (`width` / `height`)
        // -------------------------------------------------------------------
        let is_sized_visual_box = slot.node_type == NodeType::Image
            || (own_bg_rgb.is_some_and(|bg| max_channel_delta_rgb(bg, parent_backdrop_rgb) > 12));
        if i > 0
            && is_sized_visual_box
            && bounds_dp[2] >= 12.0
            && bounds_dp[3] >= 12.0
            && gx1 > gx0 + 4
            && gy1 > gy0 + 4
        {
            if let Some((edge_msg, fix_msg)) = detect_node_edge_mismatch(
                actual_rgba,
                golden_rgba,
                x0,
                y0,
                x1,
                y1,
                gx0,
                gy0,
                gx1,
                gy1,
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
                // Suppress redundant AE6304 drift findings on children centered inside a
                // container whose size mismatch was already diagnosed by AE6303.
                shifted_subtree_end = shifted_subtree_end.max((slot.end as usize).min(slots.len()));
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
    hint_dx: i32,
    hint_dy: i32,
    backdrop_rgb: u32,
) -> Option<(i32, i32, f64)> {
    let gw = golden.width() as i32;
    let gh = golden.height() as i32;
    let mut best_sim = sim_0;
    let mut best_offset = (0i32, 0i32);

    // Search a vertical window around both `0` and `hint_dy` so cumulative drift
    // across deep scrollable pages (e.g. a 24dp header delta + 180dp missing image) is tracked
    // without jumping far backward onto an earlier repeated paragraph.
    let min_dy = (-96i32).min(hint_dy.saturating_sub(80)).max(-(y0 as i32));
    let max_dy = 240i32.max(hint_dy.saturating_add(240)).min(gh - y1 as i32);

    for dy in min_dy..=max_dy {
        if dy.abs() < 3 {
            continue;
        }
        if (y0 as i32 + dy) < 0 || (y1 as i32 + dy) > gh {
            continue;
        }
        let sim =
            shifted_similarity_sampled(actual, golden, x0, y0, x1, y1, 0, dy, tol, backdrop_rgb);
        let is_better = if (sim - best_sim).abs() <= 0.008 && best_offset != (0, 0) {
            // Tie-break toward `hint_dy` (if non-zero) or smaller magnitude `|dy|`.
            let target_dy = if hint_dy != 0 { hint_dy } else { 0 };
            (dy - target_dy).abs() < (best_offset.1 - target_dy).abs()
        } else {
            sim > best_sim
        };
        if is_better {
            best_sim = sim;
            best_offset = (0, dy);
        }
    }

    // Horizontal offset search (`dx` around `0` and `hint_dx`) if no strong vertical shift was
    // found.
    if best_sim - sim_0 < 0.16 {
        let min_dx = (-48i32).min(hint_dx.saturating_sub(48)).max(-(x0 as i32));
        let max_dx = 48i32.max(hint_dx.saturating_add(48)).min(gw - x1 as i32);
        for dx in min_dx..=max_dx {
            if dx.abs() < 3 {
                continue;
            }
            if (x0 as i32 + dx) < 0 || (x1 as i32 + dx) > gw {
                continue;
            }
            let sim = shifted_similarity_sampled(
                actual,
                golden,
                x0,
                y0,
                x1,
                y1,
                dx,
                0,
                tol,
                backdrop_rgb,
            );
            if sim > best_sim {
                best_sim = sim;
                best_offset = (dx, 0);
            }
        }
    }

    let err_0 = (1.0 - sim_0).max(1e-6);
    let err_best = 1.0 - best_sim;
    if (best_sim >= 0.82 && ((best_sim - sim_0) >= 0.14 || err_best <= 0.62 * err_0))
        || (best_sim >= 0.90 && (best_sim - sim_0) >= 0.08)
    {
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
    backdrop_rgb: u32,
) -> f64 {
    let mut matched = 0usize;
    let mut total = 0usize;
    let mut a_fg = 0usize;
    let mut g_fg = 0usize;
    for y in (y0..y1).step_by(2) {
        let gy = (y as i32 + dy) as u32;
        for x in (x0..x1).step_by(2) {
            let gx = (x as i32 + dx) as u32;
            total += 1;
            let ca = pixel_rgb_at(actual, x, y);
            let cg = pixel_rgb_at(golden, gx, gy);
            if max_channel_delta_rgb(ca, cg) <= tol {
                matched += 1;
            }
            if max_channel_delta_rgb(ca, backdrop_rgb) > 20 {
                a_fg += 1;
            }
            if max_channel_delta_rgb(cg, backdrop_rgb) > 20 {
                g_fg += 1;
            }
        }
    }
    if total == 0 {
        return 0.0;
    }
    // Never match a structured foreground node against a blank background gap in golden
    // (where `g_fg` is near 0 and only background-on-background pixels match).
    if a_fg >= 4 && (g_fg * 2 < a_fg || g_fg > a_fg * 2 + 4) {
        return 0.0;
    }
    matched as f64 / total as f64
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
    eff_dx: i32,
    eff_dy: i32,
    actual_bg_rgb: u32,
) -> Option<(u32, f64)> {
    let gw = golden.width() as i32;
    let gh = golden.height() as i32;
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
        let gy = y as i32 + eff_dy;
        if gy < 0 || gy >= gh {
            continue;
        }
        for x in (x0 + inset_x)..(x1 - inset_x) {
            let gx = x as i32 + eff_dx;
            if gx < 0 || gx >= gw {
                continue;
            }
            let xf = x as f32 + 0.5;
            let yf = y as f32 + 0.5;
            if child_boxes.iter().any(|&[cl, ct, cr, cb]| {
                xf >= cl - 1.0 && xf <= cr + 1.0 && yf >= ct - 1.0 && yf <= cb + 1.0
            }) {
                continue;
            }
            // Confirm `actual` painted its solid background color at `(x, y)`.
            if max_channel_delta_rgb(pixel_rgb_at(actual, x, y), actual_bg_rgb) <= 4 {
                golden_samples.push(pixel_rgb_at(golden, gx as u32, gy as u32));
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

fn estimate_region_backdrop_rgb(
    img: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) -> Option<u32> {
    let w = img.width();
    let h = img.height();
    let sx0 = x0.min(w.saturating_sub(1));
    let sy0 = y0.min(h.saturating_sub(1));
    let sx1 = x1.min(w);
    let sy1 = y1.min(h);
    if sx1 <= sx0 + 2 || sy1 <= sy0 + 2 {
        return None;
    }

    let mut samples = Vec::new();
    // Sample top/bottom perimeter rows and sparse interior grid where background dominates.
    for x in sx0..sx1 {
        samples.push(pixel_rgb_at(img, x, sy0));
        samples.push(pixel_rgb_at(img, x, sy1 - 1));
    }
    for y in (sy0..sy1).step_by(2) {
        for x in (sx0..sx1).step_by(2) {
            samples.push(pixel_rgb_at(img, x, y));
        }
    }
    let (mode_rgb, count) = dominant_mode_rgb(&samples)?;
    if (count as f64 / samples.len().max(1) as f64) >= 0.45 {
        Some(mode_rgb)
    } else {
        None
    }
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

    let golden_backdrop_rgb =
        estimate_region_backdrop_rgb(golden, x0, y0, x1, y1).unwrap_or(backdrop_rgb);

    let mut extrema = Vec::new();
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            let c = pixel_rgb_at(golden, x, y);
            let dist = max_channel_delta_rgb(c, golden_backdrop_rgb);
            // Require >= 42 channel contrast against backdrop so subtle 1dp borders
            // (e.g. `#E2E8F0` on `#FFFFFF`, delta 29) are never mistaken for text glyphs.
            if dist < 42 {
                continue;
            }
            let mut is_ext = true;
            for ny in (y - 1)..=(y + 1) {
                for nx in (x - 1)..=(x + 1) {
                    if nx == x && ny == y {
                        continue;
                    }
                    if max_channel_delta_rgb(pixel_rgb_at(golden, nx, ny), golden_backdrop_rgb)
                        > dist
                    {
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

/// Verifies that the golden region at `(x + eff_dx, y + eff_dy)` actually contains
/// overlapping text glyphs (rather than an unrelated solid block, border line, or shifted
/// sibling heading) and that those overlapping golden pixels are closer to `golden_fg`
/// than `actual_fg`.
fn verify_text_glyph_overlap_in_golden(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    eff_dx: i32,
    eff_dy: i32,
    backdrop_rgb: u32,
    actual_fg: u32,
    golden_fg: u32,
) -> bool {
    let gw = golden.width() as i32;
    let gh = golden.height() as i32;
    let gx0 = (x0 as i32 + eff_dx).clamp(0, gw) as u32;
    let gy0 = (y0 as i32 + eff_dy).clamp(0, gh) as u32;
    let gx1 = (x1 as i32 + eff_dx).clamp(0, gw) as u32;
    let gy1 = (y1 as i32 + eff_dy).clamp(0, gh) as u32;
    let golden_backdrop_rgb =
        estimate_region_backdrop_rgb(golden, gx0, gy0, gx1, gy1).unwrap_or(backdrop_rgb);
    let area = ((x1 - x0) * (y1 - y0)).max(1) as usize;

    let mut actual_ink = 0usize;
    let mut golden_ink = 0usize;
    let mut overlapped_actual_ink = 0usize;
    let mut prefer_golden_fg = 0usize;
    let mut prefer_actual_fg = 0usize;
    let mut a_min_x = u32::MAX;
    let mut a_max_x = 0u32;
    let mut g_min_x = u32::MAX;
    let mut g_max_x = 0u32;

    for y in y0..y1 {
        let gy = y as i32 + eff_dy;
        if gy < 0 || gy >= gh {
            continue;
        }
        for x in x0..x1 {
            let gx = x as i32 + eff_dx;
            if gx < 0 || gx >= gw {
                continue;
            }
            let a_rgb = pixel_rgb_at(actual, x, y);
            let g_rgb = pixel_rgb_at(golden, gx as u32, gy as u32);
            let a_is_ink = max_channel_delta_rgb(a_rgb, backdrop_rgb) >= 36;
            let g_is_ink = max_channel_delta_rgb(g_rgb, golden_backdrop_rgb) >= 36;
            if g_is_ink {
                golden_ink += 1;
                let rel_x = x - x0;
                g_min_x = g_min_x.min(rel_x);
                g_max_x = g_max_x.max(rel_x);
            }
            if a_is_ink {
                actual_ink += 1;
                let rel_x = x - x0;
                a_min_x = a_min_x.min(rel_x);
                a_max_x = a_max_x.max(rel_x);
                // Check within a tight ±1px neighborhood around `(gx, gy)` for a golden ink pixel.
                let mut best_g_ink: Option<u32> = None;
                let mut best_contrast = 0i32;
                for ny in (gy - 1).max(0)..=(gy + 1).min(gh - 1) {
                    for nx in (gx - 1).max(0)..=(gx + 1).min(gw - 1) {
                        let nc = pixel_rgb_at(golden, nx as u32, ny as u32);
                        let contrast = max_channel_delta_rgb(nc, golden_backdrop_rgb);
                        if contrast >= 36 && contrast > best_contrast {
                            best_contrast = contrast;
                            best_g_ink = Some(nc);
                        }
                    }
                }
                if let Some(gc) = best_g_ink {
                    overlapped_actual_ink += 1;
                    let d_golden = max_channel_delta_rgb(gc, golden_fg);
                    let d_actual = max_channel_delta_rgb(gc, actual_fg);
                    if d_golden + 6 < d_actual {
                        prefer_golden_fg += 1;
                    } else if d_actual <= d_golden {
                        prefer_actual_fg += 1;
                    }
                }
            }
        }
    }

    if actual_ink < 4 || golden_ink < 4 {
        return false;
    }
    // Reject if the golden region is a solid dark block/image (> 72% non-backdrop pixels)
    // while `actual` is sparse text glyphs.
    let golden_fill_ratio = golden_ink as f64 / area as f64;
    let actual_fill_ratio = actual_ink as f64 / area as f64;
    if golden_fill_ratio > 0.72 && actual_fill_ratio < 0.45 {
        return false;
    }
    // Horizontal glyph span must agree closely so a short heading is never matched against
    // a full-width paragraph line.
    let a_span = a_max_x.saturating_sub(a_min_x) as i32;
    let g_span = g_max_x.saturating_sub(g_min_x) as i32;
    if (a_span - g_span).abs() > 14 {
        return false;
    }
    // Require strong Dice similarity (`>= 0.60`) between actual glyph ink and golden glyph ink,
    // and that the overlapping golden ink strongly prefers `golden_fg`.
    let dice = (2.0 * overlapped_actual_ink as f64) / ((actual_ink + golden_ink).max(1) as f64);
    dice >= 0.60 && prefer_golden_fg > prefer_actual_fg * 2
}

fn detect_node_edge_mismatch(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    gx0: u32,
    _gy0: u32,
    gx1: u32,
    gy1: u32,
    parent_bg_rgb: u32,
    inv_density: f32,
    bounds_dp: [f32; 4],
    type_label: &str,
) -> Option<(String, String)> {
    let gw = golden.width();
    let gh = golden.height();
    let max_scan_px = (18.0 / inv_density).round().max(6.0) as i32;

    // Check bottom edge (`y1` in actual, `gy1` in golden): if top edge aligns,
    // scan `gy1 + dy` (`-max_scan_px..=max_scan_px`) for where the golden transitions
    // between non-background content and `parent_bg_rgb`.
    let mid_x0 = x0 + (x1 - x0) / 4;
    let mid_x1 = x1 - (x1 - x0) / 4;
    let g_mid_x0 = gx0 + (gx1 - gx0) / 4;
    let g_mid_x1 = gx1 - (gx1 - gx0) / 4;
    // Only trust a golden boundary when `actual` itself shows a clean node/backdrop
    // transition at `y1` (otherwise e.g. an abutting sibling hides the real edge).
    let actual_has_bottom_edge = mid_x1 > mid_x0 + 4
        && find_horizontal_boundary_y(
            actual,
            mid_x0,
            mid_x1,
            y1 as i32,
            2,
            actual.height() as i32,
            parent_bg_rgb,
        )
        .is_some();
    if actual_has_bottom_edge && g_mid_x1 > g_mid_x0 + 4 {
        if let Some(golden_y1) = find_horizontal_boundary_y(
            golden,
            g_mid_x0,
            g_mid_x1,
            gy1 as i32,
            max_scan_px,
            gh as i32,
            parent_bg_rgb,
        ) {
            let dy_px = golden_y1 - gy1 as i32;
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

    // Check right edge (`x1` in actual, `gx1` in golden) similarly.
    let mid_y0 = y0 + (y1 - y0) / 4;
    let mid_y1 = y1 - (y1 - y0) / 4;
    let g_mid_y0 = _gy0 + (gy1 - _gy0) / 4;
    let g_mid_y1 = gy1 - (gy1 - _gy0) / 4;
    let actual_has_right_edge = mid_y1 > mid_y0 + 4
        && find_vertical_boundary_x(actual, mid_y0, mid_y1, x1 as i32, 2, gw as i32, parent_bg_rgb)
            .is_some();
    if actual_has_right_edge && g_mid_y1 > g_mid_y0 + 4 {
        if let Some(golden_x1) = find_vertical_boundary_x(
            golden,
            g_mid_y0,
            g_mid_y1,
            gx1 as i32,
            max_scan_px,
            gw as i32,
            parent_bg_rgb,
        ) {
            let dx_px = golden_x1 - gx1 as i32;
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
