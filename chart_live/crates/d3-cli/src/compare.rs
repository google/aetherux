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

//! Reference comparison (`d3-live render --reference`, MCP `d3_render` `reference`): a 2×2
//! sheet `REFERENCE | RENDER / OVERLAY | DIFF` plus similarity metrics, for checking a chart
//! against a screenshot, sketch or design (and for the image-to-chart refinement loop).
//!
//! * `pixelSimilarity`: 1 - mean absolute RGB difference.
//! * `foregroundIou`: IoU of non-background pixels (layout and mark placement, color-blind).
//! * `edgeIou`: IoU of Sobel edges, dilated by one pixel (axes, bars, lines, text).

use resvg::tiny_skia::{Color, Pixmap};

use crate::encode_base64;
use crate::png::svg_to_pixmap;

/// Comparison output.
#[derive(Debug, Clone)]
pub struct Comparison {
    /// The 2×2 sheet as PNG.
    pub sheet_png: Vec<u8>,
    pub pixel_similarity: f64,
    pub foreground_iou: f64,
    pub edge_iou: f64,
}

impl Comparison {
    pub fn metrics_json(&self) -> serde_json::Value {
        let r = |v: f64| (v * 1000.0).round() / 1000.0;
        serde_json::json!({
            "pixelSimilarity": r(self.pixel_similarity),
            "foregroundIou": r(self.foreground_iou),
            "edgeIou": r(self.edge_iou),
        })
    }
}

/// Reads a reference image from a path or a `data:image/...;base64,` URI, as `(mime, bytes)`.
pub fn load_reference(src: &str) -> Result<(String, Vec<u8>), String> {
    if let Some(rest) = src.strip_prefix("data:") {
        let (meta, payload) = rest.split_once(',').ok_or("malformed data URI")?;
        let mime = meta.split(';').next().unwrap_or("image/png").to_string();
        if !meta.ends_with(";base64") {
            return Err("only base64 data URIs are supported".into());
        }
        return Ok((mime, decode_base64(payload).ok_or("invalid base64 in data URI")?));
    }
    let bytes = std::fs::read(src).map_err(|e| format!("cannot read {src}: {e}"))?;
    Ok((sniff_mime(&bytes).to_string(), bytes))
}

/// The image type from magic bytes.
pub fn sniff_mime(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG") {
        "image/png"
    } else if b.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else if b.starts_with(b"GIF8") {
        "image/gif"
    } else {
        "image/png"
    }
}

/// Standard base64 (padding optional, whitespace ignored).
pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        for i in 0..chunk.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

fn reference_svg(mime: &str, bytes: &[u8], w: u32, h: u32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><image width="{w}" height="{h}" preserveAspectRatio="xMidYMid meet" xlink:href="data:{mime};base64,{}"/></svg>"#,
        encode_base64(bytes)
    )
}

fn rgb(p: &Pixmap, i: usize) -> [f64; 3] {
    // White background, so premultiplied and straight alpha agree.
    let d = &p.data()[i * 4..i * 4 + 3];
    [f64::from(d[0]), f64::from(d[1]), f64::from(d[2])]
}

fn luma(c: [f64; 3]) -> f64 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// The most common of the four corner colors (the background).
fn background(p: &Pixmap) -> [f64; 3] {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let corners = [0, w - 1, (h - 1) * w, h * w - 1].map(|i| rgb(p, i));
    *corners
        .iter()
        .max_by_key(|c| corners.iter().filter(|o| dist(**c, **o) < 24.0).count())
        .unwrap_or(&corners[0])
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs())
}

fn foreground(p: &Pixmap) -> Vec<bool> {
    let bg = background(p);
    (0..(p.width() * p.height()) as usize).map(|i| dist(rgb(p, i), bg) > 24.0).collect()
}

fn edges(p: &Pixmap) -> Vec<bool> {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let l: Vec<f64> = (0..w * h).map(|i| luma(rgb(p, i))).collect();
    let mut e = vec![false; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let at = |dx: isize, dy: isize| l[(y as isize + dy) as usize * w + (x as isize + dx) as usize];
            let gx = at(1, -1) + 2.0 * at(1, 0) + at(1, 1) - at(-1, -1) - 2.0 * at(-1, 0) - at(-1, 1);
            let gy = at(-1, 1) + 2.0 * at(0, 1) + at(1, 1) - at(-1, -1) - 2.0 * at(0, -1) - at(1, -1);
            e[y * w + x] = gx.hypot(gy) > 96.0;
        }
    }
    // Dilate by one pixel so a 1 px offset still counts as a match.
    let mut d = e.clone();
    for y in 0..h {
        for x in 0..w {
            if e[y * w + x] {
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        d[ny as usize * w + nx as usize] = true;
                    }
                }
            }
        }
    }
    d
}

fn iou(a: &[bool], b: &[bool]) -> f64 {
    let (mut inter, mut union) = (0usize, 0usize);
    for (x, y) in a.iter().zip(b) {
        inter += usize::from(*x && *y);
        union += usize::from(*x || *y);
    }
    if union == 0 {
        1.0
    } else {
        inter as f64 / union as f64
    }
}

fn png_data_uri(p: &Pixmap) -> Result<String, String> {
    Ok(format!("data:image/png;base64,{}", encode_base64(&p.encode_png().map_err(|e| e.to_string())?)))
}

/// Compares `chart_svg` with the reference image at `reference` (path or data URI), both fitted
/// into `w`×`h`.
pub fn compare(chart_svg: &str, reference: &str, w: u32, h: u32) -> Result<Comparison, String> {
    let (mime, bytes) = load_reference(reference)?;
    let ref_px = svg_to_pixmap(&reference_svg(&mime, &bytes, w, h), w, h, Some(0xFF_FFFF))?;
    let out_px = svg_to_pixmap(chart_svg, w, h, Some(0xFF_FFFF))?;

    let n = (w * h) as usize;
    let mut diff = Pixmap::new(w, h).ok_or("cannot allocate diff image")?;
    diff.fill(Color::WHITE);
    let mut total = 0.0;
    {
        let data = diff.data_mut();
        for i in 0..n {
            let (a, b) = (rgb(&ref_px, i), rgb(&out_px, i));
            let d = ((a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()) / 3.0;
            total += d;
            // Amplified heat: white (same) to red (different).
            let v = (255.0 - (d * 3.0).min(255.0)) as u8;
            data[i * 4..i * 4 + 4].copy_from_slice(&[255, v, v, 255]);
        }
    }
    let pixel_similarity = 1.0 - total / (n as f64 * 255.0);
    let foreground_iou = iou(&foreground(&ref_px), &foreground(&out_px));
    let edge_iou = iou(&edges(&ref_px), &edges(&out_px));

    const G: u32 = 16;
    const L: u32 = 22;
    let (sw, sh) = (2 * w + 3 * G, 2 * (h + L) + 3 * G);
    let (r_uri, o_uri, d_uri) = (png_data_uri(&ref_px)?, png_data_uri(&out_px)?, png_data_uri(&diff)?);
    let cell = |col: u32, row: u32| (G + col * (w + G), G + row * (h + L + G));
    let mut sheet = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{sw}" height="{sh}" viewBox="0 0 {sw} {sh}"><rect width="{sw}" height="{sh}" fill="#e4e4e7"/>"##
    );
    for (col, row, label, images) in [
        (0, 0, "REFERENCE".to_string(), vec![(&r_uri, 1.0)]),
        (1, 0, "RENDER".to_string(), vec![(&o_uri, 1.0)]),
        (0, 1, "OVERLAY".to_string(), vec![(&r_uri, 1.0), (&o_uri, 0.5)]),
        (
            1,
            1,
            format!("DIFF  px {:.2}  fg {:.2}  edge {:.2}", pixel_similarity, foreground_iou, edge_iou),
            vec![(&d_uri, 1.0)],
        ),
    ] {
        let (x, y) = cell(col, row);
        sheet.push_str(&format!(
            r##"<text x="{x}" y="{}" font-family="sans-serif" font-size="13" font-weight="700" fill="#18181b">{label}</text>"##,
            y + 14
        ));
        for (uri, opacity) in images {
            sheet.push_str(&format!(
                r#"<image x="{x}" y="{}" width="{w}" height="{h}" opacity="{opacity}" xlink:href="{uri}"/>"#,
                y + L
            ));
        }
    }
    sheet.push_str("</svg>");
    let sheet_png = svg_to_pixmap(&sheet, sw, sh, None)?.encode_png().map_err(|e| e.to_string())?;
    Ok(Comparison { sheet_png, pixel_similarity, foreground_iou, edge_iou })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BARS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100"><rect x="20" y="20" width="40" height="70" fill="#2563eb"/><rect x="100" y="50" width="40" height="40" fill="#2563eb"/></svg>"##;

    #[test]
    fn identical_images_score_one_and_shifted_ones_less() {
        let png = crate::png::svg_to_png(BARS, 1.0).unwrap();
        let uri = format!("data:image/png;base64,{}", encode_base64(&png));
        let same = compare(BARS, &uri, 200, 100).unwrap();
        assert!(same.pixel_similarity > 0.99, "{same:?}");
        assert!(same.foreground_iou > 0.95 && same.edge_iou > 0.9, "{:?}", same.metrics_json());
        assert!(same.sheet_png.starts_with(b"\x89PNG"));

        let moved = BARS.replace("x=\"100\"", "x=\"150\"");
        let diff = compare(&moved, &uri, 200, 100).unwrap();
        assert!(diff.foreground_iou < 0.8, "{:?}", diff.metrics_json());
        assert!(diff.pixel_similarity < same.pixel_similarity);
    }

    #[test]
    fn decodes_base64_and_sniffs_types() {
        assert_eq!(decode_base64("Zm9vYg==").unwrap(), b"foob");
        assert_eq!(decode_base64(&encode_base64(b"\x00\xff\x10")).unwrap(), b"\x00\xff\x10");
        assert_eq!(sniff_mime(b"\xFF\xD8\xFF"), "image/jpeg");
        assert!(load_reference("data:image/png,abc").is_err());
    }
}
