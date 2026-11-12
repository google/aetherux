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

//! Render-vs-mock fidelity: how closely a rendered screen matches a reference mock.
//!
//! Two complementary measures, both independent of any authoring format:
//!
//! - [`content_similarity`]: pixel similarity restricted to *content* pixels (pixels where
//!   the mock or the render differ from the mock's canvas background), so flat background
//!   no longer inflates the score.
//! - [`structural_fidelity`]: runs the inspector's frame analysis on both images, matches
//!   the detected elements (surfaces, dividers, text lines, icons, images), and scores
//!   position, color, and typography per element, plus missing and extra elements.

use image::{Rgba, RgbaImage};

use crate::content::font_metrics;
use crate::diff::{flatten, FlatElem};
use crate::util::{detect_canvas_background_rgb, max_channel_delta_rgb, parse_hex_rgb, unpack_rgb};

/// Pixel similarity over content pixels only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContentSimilarity {
    /// `matched_px / content_px` in percent (100 when there are no content pixels).
    pub pct: f64,
    /// Pixels where the mock or the render differ from the mock's canvas background.
    pub content_px: usize,
    /// Content pixels that match (directly or within the shift tolerance).
    pub matched_px: usize,
}

#[inline]
fn delta(a: Rgba<u8>, e: Rgba<u8>) -> i32 {
    (0..4).map(|i| (a[i] as i32 - e[i] as i32).abs()).max().unwrap_or(0)
}

fn pixel_or(img: &RgbaImage, x: i32, y: i32, fallback: Rgba<u8>) -> Rgba<u8> {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        *img.get_pixel(x as u32, y as u32)
    } else {
        fallback
    }
}

/// Same matching rule as the eval render harnesses: a pixel matches if its max channel
/// delta is within `tolerance`, or if each image has the other's color within a
/// `shift_px` neighborhood.
fn pixel_matches(
    actual: &RgbaImage,
    golden: &RgbaImage,
    x: i32,
    y: i32,
    tolerance: i32,
    shift_px: i32,
    bg: Rgba<u8>,
) -> bool {
    let ac = pixel_or(actual, x, y, bg);
    let ec = *golden.get_pixel(x as u32, y as u32);
    if delta(ac, ec) <= tolerance {
        return true;
    }
    if shift_px <= 0 {
        return false;
    }
    let (mut exp_in_act, mut act_in_exp) = (false, false);
    for ny in (y - shift_px).max(0)..=(y + shift_px).min(golden.height() as i32 - 1) {
        for nx in (x - shift_px).max(0)..=(x + shift_px).min(golden.width() as i32 - 1) {
            if !exp_in_act && delta(pixel_or(actual, nx, ny, bg), ec) <= tolerance {
                exp_in_act = true;
            }
            if !act_in_exp && delta(ac, *golden.get_pixel(nx as u32, ny as u32)) <= tolerance {
                act_in_exp = true;
            }
            if exp_in_act && act_in_exp {
                return true;
            }
        }
    }
    false
}

/// Pixel similarity restricted to content pixels.
///
/// The content mask is every pixel where the golden *or* the render differs from the
/// golden's canvas background by more than `tolerance`. A wrong background therefore puts
/// the whole frame in the mask (and scores low). The render is compared over the golden's
/// dimensions; pixels outside the render count as background.
pub fn content_similarity(
    actual: &RgbaImage,
    golden: &RgbaImage,
    tolerance: i32,
    shift_px: i32,
) -> ContentSimilarity {
    let [r, g, b] = unpack_rgb(detect_canvas_background_rgb(golden));
    let bg = Rgba([r, g, b, 255]);
    let (mut content_px, mut matched_px) = (0usize, 0usize);
    for y in 0..golden.height() as i32 {
        for x in 0..golden.width() as i32 {
            let ec = *golden.get_pixel(x as u32, y as u32);
            let ac = pixel_or(actual, x, y, bg);
            if delta(ec, bg) <= tolerance && delta(ac, bg) <= tolerance {
                continue;
            }
            content_px += 1;
            if pixel_matches(actual, golden, x, y, tolerance, shift_px, bg) {
                matched_px += 1;
            }
        }
    }
    let pct = if content_px == 0 { 100.0 } else { 100.0 * matched_px as f64 / content_px as f64 };
    ContentSimilarity { pct, content_px, matched_px }
}

/// Element-level comparison of a render against a mock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StructuralFidelity {
    /// `100 * sum(quality of golden elements) / (golden + 0.5 * extra)`.
    pub score: f64,
    /// Matched golden elements / golden elements.
    pub recall: f64,
    /// Matched render elements / render elements.
    pub precision: f64,
    /// Mean position quality over matched elements (0..1).
    pub position: f64,
    /// Mean color quality over matched elements that carry a color (0..1).
    pub color: f64,
    /// Mean font-size quality over matched text elements (0..1).
    pub typography: f64,
    pub golden_elements: usize,
    pub actual_elements: usize,
    pub matched: usize,
    /// Human-readable findings, worst first (missing, then lowest quality, then extra).
    pub findings: Vec<String>,
}

/// Elements detected in one frame.
pub fn frame_elements(rgba: &RgbaImage, scale: f32) -> Vec<FlatElem> {
    let analysis = crate::analyze_frame(rgba, scale, &[], &[], font_metrics("roboto"));
    flatten(&analysis.root)
}

fn compatible(a: &str, b: &str) -> bool {
    a == b || (matches!(a, "surface" | "divider") && matches!(b, "surface" | "divider"))
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let iy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if ix <= 0.0 || iy <= 0.0 {
        return 0.0;
    }
    let inter = ix * iy;
    inter / (a[2] * a[3] + b[2] * b[3] - inter).max(1e-3)
}

fn center_distance(a: [f32; 4], b: [f32; 4]) -> f32 {
    let (ax, ay) = (a[0] + a[2] / 2.0, a[1] + a[3] / 2.0);
    let (bx, by) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    ((ax - bx).powi(2) + (ay - by).powi(2)).sqrt()
}

/// Match affinity in `(0, 1]`, or `None` when two elements are not plausibly the same.
fn affinity(g: &FlatElem, a: &FlatElem) -> Option<f32> {
    if !compatible(&g.kind, &a.kind) {
        return None;
    }
    let overlap = iou(g.bounds, a.bounds);
    if overlap >= 0.3 {
        return Some(0.3 + 0.7 * overlap);
    }
    let limit = (0.5 * g.bounds[2].min(g.bounds[3])).max(6.0);
    let d = center_distance(g.bounds, a.bounds);
    (d <= limit).then(|| 0.3 * (1.0 - d / limit).max(0.01))
}

fn ramp(value: f32, perfect: f32, zero: f32) -> f64 {
    if value <= perfect {
        1.0
    } else if value >= zero {
        0.0
    } else {
        f64::from(1.0 - (value - perfect) / (zero - perfect))
    }
}

fn edge_error(g: [f32; 4], a: [f32; 4]) -> f32 {
    let edges = |b: [f32; 4]| [b[0], b[1], b[0] + b[2], b[1] + b[3]];
    let (ge, ae) = (edges(g), edges(a));
    (0..4).map(|i| (ge[i] - ae[i]).abs()).sum::<f32>() / 4.0
}

fn color_quality(g: &Option<String>, a: &Option<String>) -> Option<f64> {
    match (g, a) {
        (None, None) => None,
        (Some(x), Some(y)) => match (parse_hex_rgb(x), parse_hex_rgb(y)) {
            (Some(p), Some(q)) => Some(ramp(max_channel_delta_rgb(p, q) as f32, 16.0, 80.0)),
            _ => Some(if x == y { 1.0 } else { 0.5 }),
        },
        _ => Some(0.5),
    }
}

fn fmt_bounds(b: [f32; 4]) -> String {
    format!("[{:.0}, {:.0}, {:.0}, {:.0}]dp", b[0], b[1], b[2], b[3])
}

/// Scores a render against a mock at the given export scale (px per dp).
pub fn structural_fidelity(actual: &RgbaImage, golden: &RgbaImage, scale: f32) -> StructuralFidelity {
    compare_elements(&frame_elements(golden, scale), &frame_elements(actual, scale))
}

/// Scores pre-detected render elements against pre-detected golden elements.
pub fn compare_elements(golden: &[FlatElem], actual: &[FlatElem]) -> StructuralFidelity {
    let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
    for (gi, g) in golden.iter().enumerate() {
        for (ai, a) in actual.iter().enumerate() {
            if let Some(s) = affinity(g, a) {
                pairs.push((s, gi, ai));
            }
        }
    }
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
    let mut g_match = vec![None; golden.len()];
    let mut a_used = vec![false; actual.len()];
    for (_, gi, ai) in pairs {
        if g_match[gi].is_none() && !a_used[ai] {
            g_match[gi] = Some(ai);
            a_used[ai] = true;
        }
    }

    let (mut total_q, mut pos_sum, mut col_sum, mut typ_sum) = (0.0, 0.0, 0.0, 0.0);
    let (mut col_n, mut typ_n, mut matched) = (0usize, 0usize, 0usize);
    let mut missing = Vec::new();
    let mut weak: Vec<(f64, String)> = Vec::new();
    for (gi, g) in golden.iter().enumerate() {
        let Some(ai) = g_match[gi] else {
            missing.push(format!("missing {} {} at {}", g.kind, g.id, fmt_bounds(g.bounds)));
            continue;
        };
        matched += 1;
        let a = &actual[ai];
        let err = edge_error(g.bounds, a.bounds);
        let pos = ramp(err, 1.0, 8.0);
        let mut parts = vec![pos];
        pos_sum += pos;
        let mut notes = Vec::new();
        if pos < 1.0 {
            let (dx, dy) = (a.bounds[0] - g.bounds[0], a.bounds[1] - g.bounds[1]);
            let (dw, dh) = (a.bounds[2] - g.bounds[2], a.bounds[3] - g.bounds[3]);
            notes.push(format!("offset ({dx:+.1}, {dy:+.1})dp size ({dw:+.1}, {dh:+.1})dp"));
        }
        if let Some(c) = color_quality(&g.prop, &a.prop) {
            parts.push(c);
            col_sum += c;
            col_n += 1;
            if c < 1.0 {
                notes.push(format!(
                    "{} {} vs {}",
                    if g.kind == "text" { "color" } else { "fill" },
                    a.prop.as_deref().unwrap_or("none"),
                    g.prop.as_deref().unwrap_or("none")
                ));
            }
        }
        if let (Some(gs), Some(as_)) = (g.font_size_dp, a.font_size_dp) {
            let t = ramp((gs - as_).abs(), 0.5, 4.0);
            parts.push(t);
            typ_sum += t;
            typ_n += 1;
            if t < 1.0 {
                notes.push(format!("font {as_:.1}dp vs {gs:.1}dp"));
            }
        }
        let q = parts.iter().sum::<f64>() / parts.len() as f64;
        total_q += q;
        if !notes.is_empty() {
            weak.push((q, format!("{} {}: {}", g.kind, g.id, notes.join(", "))));
        }
    }
    let extra: Vec<&FlatElem> =
        actual.iter().enumerate().filter(|(i, _)| !a_used[*i]).map(|(_, a)| a).collect();
    let denom = golden.len() as f64 + 0.5 * extra.len() as f64;
    let score = if denom == 0.0 { 100.0 } else { 100.0 * total_q / denom };
    weak.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut findings = missing;
    findings.extend(weak.into_iter().map(|(_, s)| s));
    findings.extend(extra.iter().map(|a| format!("extra {} at {}", a.kind, fmt_bounds(a.bounds))));
    let mean = |s: f64, n: usize| if n == 0 { 1.0 } else { s / n as f64 };
    StructuralFidelity {
        score,
        recall: if golden.is_empty() { 1.0 } else { matched as f64 / golden.len() as f64 },
        precision: if actual.is_empty() { 1.0 } else { matched as f64 / actual.len() as f64 },
        position: mean(pos_sum, matched),
        color: mean(col_sum, col_n),
        typography: mean(typ_sum, typ_n),
        golden_elements: golden.len(),
        actual_elements: actual.len(),
        matched,
        findings,
    }
}

/// Worst-frame aggregation of [`content_similarity`] and [`structural_fidelity`] across the
/// frames of an interaction sequence (initial mount plus each captured state). Golden
/// element detection is cached by key, so re-observing a golden is cheap. Clone a tracker
/// to start a second sequence (e.g. holdout steps) from the same initial frame.
#[derive(Debug, Clone)]
pub struct FidelityTracker {
    scale: f32,
    tolerance: i32,
    shift_px: i32,
    /// Lowest content similarity seen (percent).
    pub content_pct: f64,
    /// Frame with the lowest content similarity.
    pub content_frame: String,
    /// Lowest-scoring structural comparison seen.
    pub structure: StructuralFidelity,
    /// Frame with the lowest structural score.
    pub structure_frame: String,
    structure_sum: f64,
    frames: usize,
    golden_cache: std::collections::HashMap<String, Vec<FlatElem>>,
}

impl FidelityTracker {
    /// Creates an empty tracker for frames exported at `scale` px per dp.
    pub fn new(scale: f32, tolerance: i32, shift_px: i32) -> Self {
        Self {
            scale,
            tolerance,
            shift_px,
            content_pct: 100.0,
            content_frame: String::new(),
            structure: StructuralFidelity { score: 100.0, ..Default::default() },
            structure_frame: String::new(),
            structure_sum: 0.0,
            frames: 0,
            golden_cache: std::collections::HashMap::new(),
        }
    }

    /// Scores one frame. `penalty` (0..=1) scales content similarity the same way the
    /// caller scales raw pixel similarity (e.g. for a failed interaction transition).
    pub fn observe(
        &mut self,
        frame: &str,
        golden_key: &str,
        actual: &RgbaImage,
        golden: &RgbaImage,
        penalty: f64,
    ) {
        let content = content_similarity(actual, golden, self.tolerance, self.shift_px).pct
            * penalty.clamp(0.0, 1.0);
        if self.frames == 0 || content < self.content_pct {
            self.content_pct = content;
            self.content_frame = frame.to_string();
        }
        let scale = self.scale;
        let golden_elems = self
            .golden_cache
            .entry(golden_key.to_string())
            .or_insert_with(|| frame_elements(golden, scale))
            .clone();
        let s = compare_elements(&golden_elems, &frame_elements(actual, scale));
        self.structure_sum += s.score;
        if self.frames == 0 || s.score < self.structure.score {
            self.structure = s;
            self.structure_frame = frame.to_string();
        }
        self.frames += 1;
    }

    /// Mean structural score over observed frames (100 when nothing was observed).
    pub fn structure_mean(&self) -> f64 {
        if self.frames == 0 {
            100.0
        } else {
            self.structure_sum / self.frames as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]))
    }

    fn rect(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, c: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                img.put_pixel(xx, yy, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }

    fn elem(id: &str, kind: &str, b: [f32; 4], prop: &str, font: Option<f32>) -> FlatElem {
        FlatElem { id: id.into(), kind: kind.into(), bounds: b, prop: Some(prop.into()), font_size_dp: font }
    }

    #[test]
    fn content_similarity_ignores_background() {
        let mut golden = canvas(200, 100);
        rect(&mut golden, 10, 10, 20, 20, [0, 0, 0]);
        let blank = canvas(200, 100);
        let full = content_similarity(&golden, &golden, 16, 2);
        assert_eq!(full.pct, 100.0);
        assert_eq!(full.content_px, 400);
        // A blank render scores 98% on raw pixels but 0% on content.
        let empty = content_similarity(&blank, &golden, 16, 2);
        assert_eq!(empty.pct, 0.0);
        // Both blank: no content, perfect.
        assert_eq!(content_similarity(&blank, &blank, 16, 2).pct, 100.0);
    }

    #[test]
    fn content_similarity_counts_extra_render_pixels_and_wrong_background() {
        let golden = canvas(100, 50);
        let mut actual = canvas(100, 50);
        rect(&mut actual, 0, 0, 10, 10, [0, 0, 0]);
        let s = content_similarity(&actual, &golden, 16, 2);
        assert_eq!(s.content_px, 100);
        assert!(s.pct < 5.0, "{s:?}");
        let gray = RgbaImage::from_pixel(100, 50, Rgba([200, 200, 200, 255]));
        assert_eq!(content_similarity(&gray, &golden, 16, 2).pct, 0.0);
    }

    #[test]
    fn content_similarity_tolerates_small_shifts() {
        let mut golden = canvas(100, 50);
        rect(&mut golden, 20, 20, 30, 10, [0, 0, 0]);
        let mut actual = canvas(100, 50);
        rect(&mut actual, 21, 20, 30, 10, [0, 0, 0]);
        assert_eq!(content_similarity(&actual, &golden, 16, 2).pct, 100.0);
    }

    #[test]
    fn compare_elements_scores_identical_layouts_perfectly() {
        let g = vec![
            elem("S1", "surface", [0.0, 0.0, 100.0, 40.0], "#F2F2F2", None),
            elem("T1", "text", [8.0, 10.0, 40.0, 14.0], "#0F0F0F", Some(14.0)),
        ];
        let s = compare_elements(&g, &g);
        assert_eq!(s.score, 100.0);
        assert_eq!((s.recall, s.precision, s.matched), (1.0, 1.0, 2));
        assert!(s.findings.is_empty());
    }

    #[test]
    fn compare_elements_penalizes_missing_extra_and_wrong_properties() {
        let g = vec![
            elem("S1", "surface", [0.0, 0.0, 100.0, 40.0], "#F2F2F2", None),
            elem("T1", "text", [8.0, 10.0, 40.0, 14.0], "#0F0F0F", Some(14.0)),
            elem("I1", "icon", [80.0, 10.0, 16.0, 16.0], "#606060", None),
        ];
        let a = vec![
            elem("S1", "surface", [0.0, 0.0, 100.0, 40.0], "#C0C0C0", None),
            elem("T1", "text", [8.0, 13.0, 40.0, 14.0], "#0F0F0F", Some(16.0)),
            elem("X", "image", [0.0, 50.0, 30.0, 30.0], "", None),
        ];
        let s = compare_elements(&g, &a);
        assert_eq!(s.matched, 2);
        assert!((s.recall - 2.0 / 3.0).abs() < 1e-9);
        assert!(s.score < 60.0, "{s:?}");
        assert!(s.findings[0].starts_with("missing icon I1"), "{:?}", s.findings);
        assert!(s.findings.iter().any(|f| f.contains("fill #C0C0C0 vs #F2F2F2")));
        assert!(s.findings.iter().any(|f| f.contains("font 16.0dp vs 14.0dp")));
        assert!(s.findings.last().unwrap().starts_with("extra image"));
    }

    #[test]
    fn tracker_keeps_worst_frame_and_mean() {
        let mut golden = canvas(300, 150);
        rect(&mut golden, 30, 30, 120, 60, [230, 230, 230]);
        let blank = canvas(300, 150);
        let mut t = FidelityTracker::new(1.5, 16, 2);
        t.observe("initial", "golden.png", &golden, &golden, 1.0);
        assert_eq!((t.content_pct, t.structure.score), (100.0, 100.0));
        let holdout = t.clone();
        t.observe("step_1", "golden.png", &blank, &golden, 1.0);
        assert_eq!(t.content_pct, 0.0);
        assert_eq!(t.content_frame, "step_1");
        assert_eq!(t.structure_frame, "step_1");
        assert_eq!(t.structure.recall, 0.0);
        assert!((t.structure_mean() - 50.0).abs() < 1e-9, "{}", t.structure_mean());
        // The clone taken before step_1 is unaffected.
        assert_eq!(holdout.content_pct, 100.0);
        // A penalty scales content similarity.
        let mut p = FidelityTracker::new(1.5, 16, 2);
        p.observe("s", "g", &golden, &golden, 0.5);
        assert_eq!(p.content_pct, 50.0);
    }

    #[test]
    fn structural_fidelity_detects_moved_surface() {
        let mut golden = canvas(300, 150);
        rect(&mut golden, 30, 30, 120, 60, [230, 230, 230]);
        let mut actual = canvas(300, 150);
        rect(&mut actual, 45, 30, 120, 60, [230, 230, 230]);
        let same = structural_fidelity(&golden, &golden, 1.5);
        assert_eq!(same.score, 100.0, "{same:?}");
        let moved = structural_fidelity(&actual, &golden, 1.5);
        assert!(moved.score < same.score, "{moved:?}");
        assert_eq!(moved.recall, 1.0, "{moved:?}");
    }
}
