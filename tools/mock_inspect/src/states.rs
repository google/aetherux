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

//! Interaction-state golden deltas.

use image::RgbaImage;

use crate::report::*;
use crate::util::*;

pub(crate) fn analyze_step_deltas(
    initial_golden: &RgbaImage,
    states: &[crate::assets::StateImage],
    inv_density: f32,
) -> Vec<StateDelta> {
    let mut prev = initial_golden.clone();
    let mut summaries = Vec::new();
    for (i, state) in states.iter().enumerate() {
        let step_idx = i + 1;
        let cmd = state.name.clone();
        let g_file = state.file_name.clone();
        let curr = state.rgba.clone();
        let cw = curr.width();
        let ch = curr.height();
        let viewport_dp = [round_dp(cw as f32 * inv_density), round_dp(ch as f32 * inv_density)];

        let mut changed_bbox_dp = None;
        let mut color_samples = Vec::new();
        if cw == prev.width() && ch == prev.height() {
            let mut x0 = cw;
            let mut y0 = ch;
            let mut x1 = 0u32;
            let mut y1 = 0u32;
            for y in 0..ch {
                for x in 0..cw {
                    let c_curr = pixel_rgb_at(&curr, x, y);
                    let c_prev = pixel_rgb_at(&prev, x, y);
                    if max_channel_delta_rgb(c_curr, c_prev) > 16 {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x + 1);
                        y1 = y1.max(y + 1);
                        color_samples.push(c_curr);
                    }
                }
            }
            if x1 > x0 && y1 > y0 {
                changed_bbox_dp = Some([
                    round_dp(x0 as f32 * inv_density),
                    round_dp(y0 as f32 * inv_density),
                    round_dp((x1 - x0) as f32 * inv_density),
                    round_dp((y1 - y0) as f32 * inv_density),
                ]);
            }
        } else {
            changed_bbox_dp = Some([0.0, 0.0, viewport_dp[0], viewport_dp[1]]);
        }

        let mut top_colors = Vec::new();
        let mut remaining = color_samples;
        for _ in 0..3 {
            if remaining.len() < 16 {
                break;
            }
            let Some((mode_c, _)) = dominant_mode_rgb(&remaining) else {
                break;
            };
            top_colors.push(format_hex_rgb(mode_c));
            remaining.retain(|&c| max_channel_delta_rgb(c, mode_c) > 18);
        }

        summaries.push(StateDelta {
            step_index: step_idx,
            command: cmd,
            golden_file: g_file,
            viewport_dp,
            changed_bbox_dp,
            dominant_colors_hex: top_colors,
        });
        prev = curr;
    }

    summaries
}
