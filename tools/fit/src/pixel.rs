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

//! Pixel similarity between a render and a golden, as the eval harnesses
//! grade it: a pixel matches when every channel is within a tolerance, either
//! in place or (both ways) within a small shift, so anti-aliasing and
//! sub-pixel placement do not count as differences.

use image::{Rgba, RgbaImage};

/// Per-channel tolerance used by the eval harnesses.
pub const CHANNEL_TOLERANCE: i32 = 16;
/// Shift tolerance used by the eval harnesses, in pixels.
pub const SHIFT_TOLERANCE_PX: i32 = 2;

fn max_channel_delta(a: Rgba<u8>, e: Rgba<u8>) -> i32 {
    (0..4).map(|i| (a[i] as i32 - e[i] as i32).abs()).max().unwrap_or(0)
}

fn within_shift(actual: &RgbaImage, expected: &RgbaImage, x: u32, y: u32, tol: i32, shift: i32) -> bool {
    let (ac, ec) = (*actual.get_pixel(x, y), *expected.get_pixel(x, y));
    let (w, h) = (expected.width() as i32, expected.height() as i32);
    let (xi, yi) = (x as i32, y as i32);
    let (mut exp_in_act, mut act_in_exp) = (false, false);
    for ny in (yi - shift).max(0)..=(yi + shift).min(h - 1) {
        for nx in (xi - shift).max(0)..=(xi + shift).min(w - 1) {
            let (nx, ny) = (nx as u32, ny as u32);
            exp_in_act |= max_channel_delta(*actual.get_pixel(nx, ny), ec) <= tol;
            act_in_exp |= max_channel_delta(ac, *expected.get_pixel(nx, ny)) <= tol;
            if exp_in_act && act_in_exp {
                return true;
            }
        }
    }
    false
}

/// Percentage of `expected`'s pixels that `actual` matches. Sizes must agree;
/// a size mismatch scores 0.
pub fn similarity_pct(actual: &RgbaImage, expected: &RgbaImage) -> f64 {
    if actual.dimensions() != expected.dimensions() || expected.width() == 0 {
        return 0.0;
    }
    let total = (expected.width() as usize) * (expected.height() as usize);
    let mut diff = 0usize;
    for y in 0..expected.height() {
        for x in 0..expected.width() {
            let d = max_channel_delta(*actual.get_pixel(x, y), *expected.get_pixel(x, y));
            if d > CHANNEL_TOLERANCE
                && !within_shift(actual, expected, x, y, CHANNEL_TOLERANCE, SHIFT_TOLERANCE_PX)
            {
                diff += 1;
            }
        }
    }
    100.0 * (total - diff) as f64 / total as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    #[test]
    fn identical_images_match() {
        assert_eq!(similarity_pct(&canvas(10, 10), &canvas(10, 10)), 100.0);
    }

    #[test]
    fn small_shifts_are_tolerated_but_moves_are_not() {
        let mut golden = canvas(20, 20);
        golden.put_pixel(10, 10, Rgba([0, 0, 0, 255]));
        let mut near = canvas(20, 20);
        near.put_pixel(11, 10, Rgba([0, 0, 0, 255]));
        assert_eq!(similarity_pct(&near, &golden), 100.0);
        let mut far = canvas(20, 20);
        far.put_pixel(15, 10, Rgba([0, 0, 0, 255]));
        assert!((similarity_pct(&far, &golden) - 99.5).abs() < 1e-9);
    }

    #[test]
    fn size_mismatch_scores_zero() {
        assert_eq!(similarity_pct(&canvas(10, 10), &canvas(10, 11)), 0.0);
    }
}
