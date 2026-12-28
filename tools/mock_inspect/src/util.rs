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

//! Shared pixel and color helpers.

use std::collections::HashMap;

use image::RgbaImage;

/// Formats a packed `0xAARRGGBB` / `0xFFRRGGBB` color as `#RRGGBB`.
pub fn format_hex_rgb(rgb: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", (rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF)
}

/// Rounds a `dp` value to 2 decimal places.
pub fn round_dp(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

#[inline]
pub fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn unpack_rgb(rgb: u32) -> [u8; 3] {
    [((rgb >> 16) & 0xFF) as u8, ((rgb >> 8) & 0xFF) as u8, (rgb & 0xFF) as u8]
}

#[inline]
pub fn max_channel_delta_rgb(a: u32, b: u32) -> i32 {
    let [ar, ag, ab] = unpack_rgb(a);
    let [br, bg, bb] = unpack_rgb(b);
    (ar as i32 - br as i32)
        .abs()
        .max((ag as i32 - bg as i32).abs())
        .max((ab as i32 - bb as i32).abs())
}

#[inline]
pub fn pixel_rgb_at(img: &RgbaImage, x: u32, y: u32) -> u32 {
    let p = img.get_pixel(x, y).0;
    pack_rgb(p[0], p[1], p[2])
}

/// Finds the dominant mode RGB color from a slice of packed `0xFFRRGGBB` samples.
/// First clusters by 6-bit per channel buckets (`>> 2`), then returns the exact
/// most-frequent RGB value within the winning bucket.
pub fn dominant_mode_rgb(samples: &[u32]) -> Option<(u32, usize)> {
    if samples.is_empty() {
        return None;
    }
    let mut coarse_counts: HashMap<u32, usize> = HashMap::new();
    for &c in samples {
        let [r, g, b] = unpack_rgb(c);
        let key = (((r >> 2) as u32) << 16) | (((g >> 2) as u32) << 8) | ((b >> 2) as u32);
        *coarse_counts.entry(key).or_insert(0) += 1;
    }
    let (&best_coarse, _) = coarse_counts.iter().max_by(cmp_count_then_lowest_key)?;
    let cr = ((best_coarse >> 16) & 0xFF) as i32 * 4;
    let cg = ((best_coarse >> 8) & 0xFF) as i32 * 4;
    let cb = (best_coarse & 0xFF) as i32 * 4;

    let mut exact_counts: HashMap<u32, usize> = HashMap::new();
    let mut cluster_total = 0usize;
    for &c in samples {
        let [r, g, b] = unpack_rgb(c);
        if (r as i32 - cr).abs() <= 6 && (g as i32 - cg).abs() <= 6 && (b as i32 - cb).abs() <= 6 {
            *exact_counts.entry(c).or_insert(0) += 1;
            cluster_total += 1;
        }
    }
    let (&best_exact, _) = exact_counts.iter().max_by(cmp_count_then_lowest_key)?;
    Some((best_exact, cluster_total))
}

/// Deterministic `max_by` comparator for `(key, count)` histogram entries: prefers the
/// highest count and breaks ties toward the lowest key, so results never depend on
/// `HashMap` iteration order.
pub fn cmp_count_then_lowest_key(a: &(&u32, &usize), b: &(&u32, &usize)) -> std::cmp::Ordering {
    a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))
}

pub fn detect_canvas_background_rgb(img: &RgbaImage) -> u32 {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return 0xFFFF_FFFF;
    }
    let mut border_samples = Vec::with_capacity(((w + h) * 2) as usize);
    for x in 0..w {
        border_samples.push(pixel_rgb_at(img, x, 0));
        border_samples.push(pixel_rgb_at(img, x, h - 1));
    }
    for y in 0..h {
        border_samples.push(pixel_rgb_at(img, 0, y));
        border_samples.push(pixel_rgb_at(img, w - 1, y));
    }
    if let Some((mode_rgb, count)) = dominant_mode_rgb(&border_samples) {
        if count * 4 >= border_samples.len() {
            return mode_rgb;
        }
    }
    // Fallback: sample a coarse grid across the entire image.
    let mut grid_samples = Vec::new();
    let step_x = (w / 32).max(1);
    let step_y = (h / 32).max(1);
    for y in (0..h).step_by(step_y as usize) {
        for x in (0..w).step_by(step_x as usize) {
            grid_samples.push(pixel_rgb_at(img, x, y));
        }
    }
    dominant_mode_rgb(&grid_samples).map(|(c, _)| c).unwrap_or(0xFFFF_FFFF)
}

pub fn is_inside_rect_dp(x_dp: f32, y_dp: f32, rect: [f32; 4], margin_dp: f32) -> bool {
    is_inside_span_dp(x_dp, rect[0], rect[2], margin_dp)
        && is_inside_span_dp(y_dp, rect[1], rect[3], margin_dp)
}

/// Whether `v` lies between `start` and `start + len`, widened by `margin_dp` on both sides.
#[inline]
pub fn is_inside_span_dp(v: f32, start: f32, len: f32, margin_dp: f32) -> bool {
    v >= start - margin_dp && v <= start + len + margin_dp
}

pub fn parse_hex_rgb(hex: &str) -> Option<u32> {
    let s = hex.trim().strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(0xFF00_0000 | v)
}
