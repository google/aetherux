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

//! Annotated "set-of-marks" overlays: ID-labelled boxes, a layout (padding/gap) variant,
//! zoomed icon crops, and an `ids.json` sidecar.

use std::path::{Path, PathBuf};

use image::{Rgba, RgbaImage};
use serde::Serialize;

use crate::ir::*;

/// Reserved annotation color (never expected in real designs).
const MARK: Rgba<u8> = Rgba([255, 0, 255, 255]);
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

/// 5x7 bitmap glyphs (rows top to bottom, low 5 bits, MSB = leftmost column).
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x11, 0x1F, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        '+' => [0, 0x04, 0x04, 0x1F, 0x04, 0x04, 0],
        '=' => [0, 0, 0x1F, 0, 0x1F, 0, 0],
        '/' => [0, 0x01, 0x02, 0x04, 0x08, 0x10, 0],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        _ => [0; 7],
    }
}

fn blend(img: &mut RgbaImage, x: u32, y: u32, c: Rgba<u8>, alpha: f32) {
    if x >= img.width() || y >= img.height() {
        return;
    }
    let p = img.get_pixel_mut(x, y);
    for k in 0..3 {
        p.0[k] = (p.0[k] as f32 * (1.0 - alpha) + c.0[k] as f32 * alpha).round() as u8;
    }
}

fn fill_rect(img: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, c: Rgba<u8>, alpha: f32) {
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            blend(img, x, y, c, alpha);
        }
    }
}

fn stroke_rect(img: &mut RgbaImage, r: [u32; 4], t: u32, dashed: bool) {
    let [x0, y0, x1, y1] = r;
    let on = |i: u32| !dashed || (i / (4 * t)) % 2 == 0;
    for x in x0..x1 {
        if on(x) {
            fill_rect(img, x, y0, x + 1, y0 + t, MARK, 1.0);
            fill_rect(img, x, y1.saturating_sub(t), x + 1, y1, MARK, 1.0);
        }
    }
    for y in y0..y1 {
        if on(y) {
            fill_rect(img, x0, y, x0 + t, y + 1, MARK, 1.0);
            fill_rect(img, x1.saturating_sub(t), y, x1, y + 1, MARK, 1.0);
        }
    }
}

/// Pixel size `(w, h)` of a label at glyph scale `k` (including 1-glyph-pixel padding).
fn label_size(text: &str, k: u32) -> (u32, u32) {
    ((text.chars().count() as u32 * 6 + 1) * k, 9 * k)
}

fn draw_label(img: &mut RgbaImage, x: u32, y: u32, text: &str, k: u32, bg: Rgba<u8>, fg: Rgba<u8>) {
    let (w, h) = label_size(text, k);
    fill_rect(img, x, y, x + w, y + h, bg, 1.0);
    for (i, ch) in text.chars().enumerate() {
        let rows = glyph(ch);
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if row & (0x10 >> rx) != 0 {
                    let px = x + (1 + i as u32 * 6 + rx) * k;
                    let py = y + (1 + ry as u32) * k;
                    fill_rect(img, px, py, px + k, py + k, fg, 1.0);
                }
            }
        }
    }
}

fn to_px(b: [f32; 4], s: f32) -> [u32; 4] {
    [
        (b[0] * s).round().max(0.0) as u32,
        (b[1] * s).round().max(0.0) as u32,
        ((b[0] + b[2]) * s).round().max(0.0) as u32,
        ((b[1] + b[3]) * s).round().max(0.0) as u32,
    ]
}

fn overlaps(a: [u32; 4], b: [u32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[derive(Serialize)]
struct IdEntry {
    id: String,
    kind: String,
    bounds_dp: [f32; 4],
}

/// Collects `(node, depth)` for nodes worth annotating (skips the frame and virtual groups).
fn marked_nodes(root: &Node, include_groups: bool) -> Vec<&Node> {
    let mut out = Vec::new();
    root.walk(&mut |n, _| {
        let keep = match n.kind.as_str() {
            "frame" => false,
            "stack" => include_groups,
            _ => true,
        };
        if keep {
            out.push(n);
        }
    });
    out
}

const LEGEND: &str = "S SURFACE  T TEXT  I ICON  M IMAGE  D DIVIDER  R REPEAT  G GROUP";

/// Draws an ID-labelled overlay of `root` onto a copy of `frame` with a legend strip below.
pub fn render_overlay(frame: &RgbaImage, root: &Node, scale: f32, layout_variant: bool) -> RgbaImage {
    let k = scale.round().max(1.0) as u32;
    let t = k.max(1);
    let (w, h) = (frame.width(), frame.height());
    let legend_text = if layout_variant { "PADDING CYAN  GAP YELLOW  DASHED GROUP" } else { LEGEND };
    let (lw, lh) = label_size(legend_text, k);
    let margin = lh + 4 * k;
    let mut img = RgbaImage::from_pixel(w.max(lw + 4 * k), h + margin, WHITE);
    image::imageops::overlay(&mut img, frame, 0, 0);
    let nodes = marked_nodes(root, layout_variant);
    let text_boxes: Vec<[u32; 4]> = nodes.iter().filter(|n| n.kind == "text").map(|n| to_px(n.bounds_dp, scale)).collect();

    if layout_variant {
        root.walk(&mut |n, _| {
            let Some(l) = &n.layout else { return };
            if n.children.is_empty() {
                return;
            }
            let r = to_px(n.bounds_dp, scale);
            let p = l.padding_dp.map(|v| (v * scale).round().max(0.0) as u32);
            let cyan = Rgba([0, 200, 220, 255]);
            fill_rect(&mut img, r[0], r[1], r[2], r[1] + p[0], cyan, 0.25);
            fill_rect(&mut img, r[0], r[3].saturating_sub(p[2]), r[2], r[3], cyan, 0.25);
            fill_rect(&mut img, r[0], r[1] + p[0], r[0] + p[3], r[3].saturating_sub(p[2]), cyan, 0.25);
            fill_rect(&mut img, r[2].saturating_sub(p[1]), r[1] + p[0], r[2], r[3].saturating_sub(p[2]), cyan, 0.25);
            let yellow = Rgba([255, 210, 0, 255]);
            for pair in n.children.windows(2) {
                let (a, b) = (to_px(pair[0].bounds_dp, scale), to_px(pair[1].bounds_dp, scale));
                match l.axis.as_str() {
                    "vertical" if b[1] > a[3] => fill_rect(&mut img, r[0] + p[3], a[3], r[2].saturating_sub(p[1]), b[1], yellow, 0.35),
                    "horizontal" if b[0] > a[2] => fill_rect(&mut img, a[2], r[1] + p[0], b[0], r[3].saturating_sub(p[2]), yellow, 0.35),
                    _ => {}
                }
            }
        });
    }

    let mut placed: Vec<[u32; 4]> = Vec::new();
    for n in &nodes {
        let r = to_px(n.bounds_dp, scale);
        if r[2] <= r[0] || r[3] <= r[1] {
            continue;
        }
        let is_group = n.kind == "stack";
        if !layout_variant || is_group || n.layout.is_some() {
            stroke_rect(&mut img, r, t, is_group);
        }
        let (lw, lh) = label_size(&n.id, k);
        let candidates = [
            (r[0], r[1].saturating_sub(lh)),
            (r[0], r[3]),
            (r[2], r[1]),
            (r[0].saturating_sub(lw), r[1]),
            (r[0] + t, r[1] + t),
        ];
        let fits = |(x, y): (u32, u32)| {
            let b = [x, y, x + lw, y + lh];
            x + lw <= img.width()
                && y + lh <= h
                && !text_boxes.iter().any(|tb| overlaps(*tb, b))
                && !placed.iter().any(|pb| overlaps(*pb, b))
        };
        let (x, y) = candidates.iter().copied().find(|c| fits(*c)).unwrap_or(candidates[candidates.len() - 1]);
        draw_label(&mut img, x, y, &n.id, k, MARK, WHITE);
        placed.push([x, y, x + lw, y + lh]);
    }
    draw_label(&mut img, 2 * k, h + 2 * k, legend_text, k, WHITE, MARK);
    img
}

/// Files written by [`write_overlays`].
#[derive(Debug, Clone, Default)]
pub struct OverlayFiles {
    pub files: Vec<PathBuf>,
}

fn save(img: &RgbaImage, path: &Path, out: &mut OverlayFiles) -> Result<(), String> {
    img.save(path).map_err(|e| format!("Failed to write '{}': {e}", path.display()))?;
    out.files.push(path.to_path_buf());
    Ok(())
}

/// Writes `<frame>.annotated.png`, `<frame>.annotated.layout.png`, `ids.json`,
/// `crops/<id>.png` for icons, and `<state>.annotated.png` for each state frame.
pub fn write_overlays(
    out_dir: &Path,
    frame_name: &str,
    frame: &RgbaImage,
    ir: &MockIr,
    states: &[(String, RgbaImage, Vec<(String, [f32; 4])>, Vec<ElementChange>)],
) -> Result<OverlayFiles, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("Failed to create '{}': {e}", out_dir.display()))?;
    let mut out = OverlayFiles::default();
    let s = ir.frame.scale;
    save(&render_overlay(frame, &ir.root, s, false), &out_dir.join(format!("{frame_name}.annotated.png")), &mut out)?;
    save(&render_overlay(frame, &ir.root, s, true), &out_dir.join(format!("{frame_name}.annotated.layout.png")), &mut out)?;

    let mut ids = Vec::new();
    ir.root.walk(&mut |n, _| {
        if n.kind != "frame" {
            ids.push(IdEntry { id: n.id.clone(), kind: n.kind.clone(), bounds_dp: n.bounds_dp });
        }
    });
    let ids_path = out_dir.join("ids.json");
    std::fs::write(&ids_path, serde_json::to_string_pretty(&ids).unwrap_or_default() + "\n")
        .map_err(|e| format!("Failed to write '{}': {e}", ids_path.display()))?;
    out.files.push(ids_path);

    // Zoomed crops of icons so vision models can identify small glyphs.
    let crops_dir = out_dir.join("crops");
    let mut wrote_crop = false;
    let mut icons: Vec<&Node> = Vec::new();
    ir.root.walk(&mut |n, _| {
        if n.kind == "icon" {
            icons.push(n);
        }
    });
    for n in icons {
        let pad = 2.0;
        let b = [n.bounds_dp[0] - pad, n.bounds_dp[1] - pad, n.bounds_dp[2] + 2.0 * pad, n.bounds_dp[3] + 2.0 * pad];
        let r = to_px(b, s);
        let (x0, y0) = (r[0].min(frame.width()), r[1].min(frame.height()));
        let (x1, y1) = (r[2].min(frame.width()), r[3].min(frame.height()));
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let crop = image::imageops::crop_imm(frame, x0, y0, x1 - x0, y1 - y0).to_image();
        let zoom = image::imageops::resize(&crop, (x1 - x0) * 4, (y1 - y0) * 4, image::imageops::FilterType::Nearest);
        if !wrote_crop {
            std::fs::create_dir_all(&crops_dir).map_err(|e| format!("Failed to create '{}': {e}", crops_dir.display()))?;
            wrote_crop = true;
        }
        save(&zoom, &crops_dir.join(format!("{}.png", n.id)), &mut out)?;
    }

    // State frames: primary IDs on matched elements, "NEW" on appeared ones.
    for (state_idx, (file_name, img, matched, changes)) in states.iter().enumerate() {
        let k = s.round().max(1.0) as u32;
        let mut canvas = img.clone();
        let changed_ids: Vec<&str> = changes.iter().filter_map(|c| c.id.as_deref()).collect();
        for (id, b) in matched {
            if !changed_ids.contains(&id.as_str()) {
                continue;
            }
            let r = to_px(*b, s);
            stroke_rect(&mut canvas, r, k, false);
            let (_, lh) = label_size(id, k);
            draw_label(&mut canvas, r[0], r[1].saturating_sub(lh), id, k, MARK, WHITE);
        }
        for c in changes.iter().filter(|c| c.change == "appeared") {
            let r = to_px(c.bounds_dp, s);
            stroke_rect(&mut canvas, r, k, true);
            let (_, lh) = label_size("NEW", k);
            draw_label(&mut canvas, r[0], r[1].saturating_sub(lh), "NEW", k, MARK, WHITE);
        }
        let stem = Path::new(file_name).file_stem().and_then(|s| s.to_str()).unwrap_or("state");
        let name = if stem == frame_name {
            format!("{stem}.state{}.annotated.png", state_idx + 1)
        } else {
            format!("{stem}.annotated.png")
        };
        save(&canvas, &out_dir.join(name), &mut out)?;
    }
    Ok(out)
}
