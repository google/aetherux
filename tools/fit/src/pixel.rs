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

fn within_shift(
    actual: &RgbaImage,
    expected: &RgbaImage,
    x: u32,
    y: u32,
    tol: i32,
    shift: i32,
) -> bool {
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
    let row_bytes = expected.width() as usize * 4;
    let rows =
        actual.as_raw().chunks_exact(row_bytes).zip(expected.as_raw().chunks_exact(row_bytes));
    for (y, (act_row, exp_row)) in rows.enumerate() {
        // Most rows of a close candidate are equal, and so are most pixels of the others.
        if act_row == exp_row {
            continue;
        }
        for (x, (a, e)) in
            act_row.as_chunks::<4>().0.iter().zip(exp_row.as_chunks::<4>().0).enumerate()
        {
            if a != e
                && a.iter().zip(e).any(|(&a, &e)| a.abs_diff(e) as i32 > CHANNEL_TOLERANCE)
                && !within_shift(
                    actual,
                    expected,
                    x as u32,
                    y as u32,
                    CHANNEL_TOLERANCE,
                    SHIFT_TOLERANCE_PX,
                )
            {
                diff += 1;
            }
        }
    }
    100.0 * (total - diff) as f64 / total as f64
}

/// Estimates the dominant canvas background RGB from the perimeter of `img`.
fn estimate_canvas_rgb(img: &RgbaImage) -> [i32; 3] {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return [255, 255, 255];
    }
    let mut samples: Vec<[u8; 3]> = Vec::with_capacity(64);
    let step_x = (w / 16).max(1);
    let step_y = (h / 16).max(1);
    for x in (0..w).step_by(step_x as usize) {
        let top = img.get_pixel(x, 0);
        let bot = img.get_pixel(x, h - 1);
        samples.push([top[0], top[1], top[2]]);
        samples.push([bot[0], bot[1], bot[2]]);
    }
    for y in (0..h).step_by(step_y as usize) {
        let left = img.get_pixel(0, y);
        let right = img.get_pixel(w - 1, y);
        samples.push([left[0], left[1], left[2]]);
        samples.push([right[0], right[1], right[2]]);
    }
    // Quantized mode (`>> 3`) picks the true solid card/screen canvas even if a border touches one
    // edge.
    let mut best_rgb = samples[0];
    let mut best_count = 0usize;
    for &cand in &samples {
        let count = samples
            .iter()
            .filter(|s| {
                (s[0] as i32 - cand[0] as i32).abs() <= 8
                    && (s[1] as i32 - cand[1] as i32).abs() <= 8
                    && (s[2] as i32 - cand[2] as i32).abs() <= 8
            })
            .count();
        if count > best_count {
            best_count = count;
            best_rgb = cand;
        }
    }
    [best_rgb[0] as i32, best_rgb[1] as i32, best_rgb[2] as i32]
}

fn normalized_cdf_emd(a: &[f64], b: &[f64], sum_a: f64, sum_b: f64) -> f64 {
    let n = a.len();
    if n == 0 {
        return 0.0;
    }
    if sum_a <= 1e-6 && sum_b <= 1e-6 {
        return 0.0;
    }
    if sum_a <= 1e-6 || sum_b <= 1e-6 {
        return 1.0;
    }
    let mut cdf_a = 0.0_f64;
    let mut cdf_b = 0.0_f64;
    let mut acc = 0.0_f64;
    for i in 0..n {
        cdf_a += a[i] / sum_a;
        cdf_b += b[i] / sum_b;
        acc += (cdf_a - cdf_b).abs();
    }
    acc / (n as f64)
}

/// [`similarity_pct`] and [`alignment_guidance_pct`] of the same pair, comparing the pixels once.
pub fn similarity_and_guidance_pct(actual: &RgbaImage, expected: &RgbaImage) -> (f64, f64) {
    let strict = similarity_pct(actual, expected);
    (strict, guidance_from_strict(actual, expected, strict))
}

/// Shift- and scale-aware guidance score in `[0, 100]` for coarse layout alignment.
///
/// Combines strict `±2px` pixel similarity with:
/// 1. A `4x` area-downsampled pyramid similarity (`±1` block = `±4..8px` basin),
/// 2. 1D row and column foreground-contrast Wasserstein (CDF L1) alignment so moving a misplaced
///    row from `20px` off to `12px` off produces a smooth positive gradient, and
/// 3. Foreground contrast mass conservation so shrinking unaligned text or thin bars is penalized
///    instead of rewarded for painting fewer foreground pixels over background.
pub fn alignment_guidance_pct(actual: &RgbaImage, expected: &RgbaImage) -> f64 {
    similarity_and_guidance_pct(actual, expected).1
}

/// Contrast of `px` against the canvas `bg`, or 0 when too faint to count as foreground.
fn foreground_contrast(px: &[u8], bg: [i32; 3]) -> u64 {
    let contrast = (px[0] as i32 - bg[0])
        .abs()
        .max((px[1] as i32 - bg[1]).abs())
        .max((px[2] as i32 - bg[2]).abs());
    if contrast > 12 {
        contrast as u64
    } else {
        0
    }
}

/// [`alignment_guidance_pct`], given the pair's [`similarity_pct`].
fn guidance_from_strict(actual: &RgbaImage, expected: &RgbaImage, strict: f64) -> f64 {
    if actual.dimensions() != expected.dimensions()
        || expected.width() == 0
        || expected.height() == 0
    {
        return 0.0;
    }
    let (w, h) = expected.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let bg = estimate_canvas_rgb(expected);

    // Contrast sums are whole numbers far below 2^53, so summing integers loses nothing.
    let mut row_act = vec![0u64; hu];
    let mut row_exp = vec![0u64; hu];
    let mut col_act = vec![0u64; wu];
    let mut col_exp = vec![0u64; wu];

    let bw = wu.div_ceil(4);
    let bh = hu.div_ceil(4);
    let mut blk_act = vec![[0u32; 4]; bw * bh]; // [r, g, b, count]
    let mut blk_exp = vec![[0u32; 4]; bw * bh];

    let sum_side =
        |img: &RgbaImage, row_sums: &mut [u64], col_sums: &mut [u64], blocks: &mut [[u32; 4]]| {
            for (y, row) in img.as_raw().chunks_exact(wu * 4).enumerate() {
                let blk_row = &mut blocks[y / 4 * bw..][..bw];
                let cols = col_sums.chunks_mut(4);
                for ((quad, cols), blk) in row.chunks(16).zip(cols).zip(blk_row) {
                    for (px, col) in quad.as_chunks::<4>().0.iter().zip(cols) {
                        let v = foreground_contrast(px, bg);
                        row_sums[y] += v;
                        *col += v;
                        blk[0] += px[0] as u32;
                        blk[1] += px[1] as u32;
                        blk[2] += px[2] as u32;
                        blk[3] += 1;
                    }
                }
            }
        };
    sum_side(actual, &mut row_act, &mut col_act, &mut blk_act);
    sum_side(expected, &mut row_exp, &mut col_exp, &mut blk_exp);
    let to_f64 = |sums: Vec<u64>| -> Vec<f64> { sums.into_iter().map(|v| v as f64).collect() };
    let (row_act, row_exp) = (to_f64(row_act), to_f64(row_exp));
    let (col_act, col_exp) = (to_f64(col_act), to_f64(col_exp));

    let mean_rgb = |b: &[u32; 4]| -> [f64; 3] {
        let c = b[3].max(1) as f64;
        [b[0] as f64 / c, b[1] as f64 / c, b[2] as f64 / c]
    };
    let mean_exp: Vec<[f64; 3]> = blk_exp.iter().map(mean_rgb).collect();
    let mut blk_err_sum = 0.0_f64;
    for by in 0..bh {
        for bx in 0..bw {
            let a_rgb = mean_rgb(&blk_act[by * bw + bx]);
            let mut best_l1 = f64::MAX;
            for ny in by.saturating_sub(1)..=(by + 1).min(bh - 1) {
                for nx in bx.saturating_sub(1)..=(bx + 1).min(bw - 1) {
                    let e_rgb = mean_exp[ny * bw + nx];
                    let l1 = ((a_rgb[0] - e_rgb[0]).abs()
                        + (a_rgb[1] - e_rgb[1]).abs()
                        + (a_rgb[2] - e_rgb[2]).abs())
                        / (3.0 * 255.0);
                    if l1 < best_l1 {
                        best_l1 = l1;
                    }
                }
            }
            blk_err_sum += best_l1;
        }
    }
    let coarse_pct = 100.0 * (1.0 - blk_err_sum / ((bw * bh).max(1) as f64)).clamp(0.0, 1.0);

    let mass_act: f64 = row_act.iter().sum();
    let mass_exp: f64 = row_exp.iter().sum();
    let emd_y = normalized_cdf_emd(&row_act, &row_exp, mass_act, mass_exp);
    let emd_x = normalized_cdf_emd(&col_act, &col_exp, mass_act, mass_exp);
    let proj_pct = 100.0 * (1.0 - 2.0 * (emd_y + emd_x)).clamp(0.0, 1.0);

    let mass_denom = mass_act.max(mass_exp).max(1.0);
    let mass_pct = 100.0 * (1.0 - (mass_act - mass_exp).abs() / mass_denom).clamp(0.0, 1.0);

    0.55 * strict + 0.20 * coarse_pct + 0.15 * proj_pct + 0.10 * mass_pct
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

    #[test]
    fn paired_scores_match_the_single_ones() {
        // Neither side is a multiple of the 4px guidance blocks.
        let mut golden = canvas(23, 18);
        let mut render = canvas(23, 18);
        for i in 0..12 {
            golden.put_pixel(4 + i, 3 + i, Rgba([200, 30, 30, 255]));
            render.put_pixel(10 + i, 2 + i, Rgba([190, 40, 30, 255]));
        }
        let (strict, guidance) = similarity_and_guidance_pct(&render, &golden);
        assert!(strict < 100.0 && guidance < 100.0);
        assert_eq!(strict, similarity_pct(&render, &golden));
        assert_eq!(guidance, alignment_guidance_pct(&render, &golden));
    }

    #[test]
    fn guidance_rewards_closing_large_shifts_and_penalizes_shrinking_bars() {
        let mut golden = RgbaImage::from_pixel(100, 100, Rgba([15, 23, 42, 255]));
        for y in 50..64 {
            for x in 10..90 {
                golden.put_pixel(x, y, Rgba([16, 185, 129, 255]));
            }
        }
        // Bar at y=24..32 (8px tall, 26px too high) vs y=34..42 (16px too high) vs shrunk 4px bar
        // at y=24..28.
        let mut far = RgbaImage::from_pixel(100, 100, Rgba([15, 23, 42, 255]));
        for y in 24..32 {
            for x in 10..90 {
                far.put_pixel(x, y, Rgba([16, 185, 129, 255]));
            }
        }
        let mut closer = RgbaImage::from_pixel(100, 100, Rgba([15, 23, 42, 255]));
        for y in 34..42 {
            for x in 10..90 {
                closer.put_pixel(x, y, Rgba([16, 185, 129, 255]));
            }
        }
        let mut shrunk = RgbaImage::from_pixel(100, 100, Rgba([15, 23, 42, 255]));
        for y in 24..28 {
            for x in 10..90 {
                shrunk.put_pixel(x, y, Rgba([16, 185, 129, 255]));
            }
        }
        // Strict similarity has zero signal between 26px off and 16px off, and wrongly prefers
        // `shrunk`!
        assert_eq!(similarity_pct(&far, &golden), similarity_pct(&closer, &golden));
        assert!(similarity_pct(&shrunk, &golden) > similarity_pct(&far, &golden));
        // Alignment guidance strictly prefers moving closer AND rejects destructive shrinkage!
        assert!(alignment_guidance_pct(&closer, &golden) > alignment_guidance_pct(&far, &golden));
        assert!(alignment_guidance_pct(&far, &golden) > alignment_guidance_pct(&shrunk, &golden));
    }
}
