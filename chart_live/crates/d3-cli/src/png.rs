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

//! Pure-Rust SVG-to-PNG rasterizer (`resvg`) with embedded or system font resolution.

use std::sync::{Arc, OnceLock};

use resvg::tiny_skia;
use resvg::usvg;

#[cfg(feature = "embedded-font")]
const EMBEDDED_FONT: &[u8] = include_bytes!(env!("D3_LIVE_FONT"));

pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;

const PREFERRED: &[&str] = &[
    "Inter",
    "Roboto",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Helvetica",
    "Arial",
    "Segoe UI",
];

fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            #[cfg(feature = "embedded-font")]
            db.load_font_data(EMBEDDED_FONT.to_vec());
            if db.is_empty() {
                db.load_system_fonts();
            }
            let names: Vec<String> = db
                .faces()
                .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
                .collect();
            let family = PREFERRED
                .iter()
                .find(|p| names.iter().any(|n| n == *p))
                .map(|p| (*p).to_string())
                .or_else(|| names.first().cloned())
                .unwrap_or_else(|| "sans-serif".to_string());
            db.set_sans_serif_family(family.clone());
            db.set_serif_family(family.clone());
            db.set_monospace_family(family);
            Arc::new(db)
        })
        .clone()
}

fn parse_tree(svg: &str) -> Result<usvg::Tree, String> {
    let fontdb = fonts();
    let family = fontdb.family_name(&usvg::fontdb::Family::SansSerif).to_string();
    let opt = usvg::Options { font_family: family, fontdb, ..usvg::Options::default() };
    usvg::Tree::from_str(svg, &opt).map_err(|e| format!("invalid SVG: {e}"))
}

/// Rasterizes `svg` into exactly `width`×`height` pixels (scaled to fit, centered), over
/// `background` (`0xRRGGBB`) when given.
pub fn svg_to_pixmap(
    svg: &str,
    width: u32,
    height: u32,
    background: Option<u32>,
) -> Result<tiny_skia::Pixmap, String> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(format!("a {width}x{height} image is too large"));
    }
    let tree = parse_tree(svg)?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| format!("cannot allocate a {width}x{height} image"))?;
    if let Some(rgb) = background {
        pixmap.fill(tiny_skia::Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255));
    }
    let size = tree.size();
    let s = (width as f32 / size.width()).min(height as f32 / size.height());
    let (dx, dy) = ((width as f32 - size.width() * s) / 2.0, (height as f32 - size.height() * s) / 2.0);
    resvg::render(&tree, tiny_skia::Transform::from_row(s, 0.0, 0.0, s, dx, dy), &mut pixmap.as_mut());
    Ok(pixmap)
}

/// Rasterizes `svg` to PNG bytes at `scale` (`1.0` = 1px per chart unit).
pub fn svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    if !(scale.is_finite() && scale > 0.0 && scale <= 16.0) {
        return Err(format!("--scale must be between 0 and 16, not {scale}"));
    }
    let tree = parse_tree(svg)?;
    let size = tree.size();
    let (w, h) = ((size.width() * scale).ceil(), (size.height() * scale).ceil());
    if w < 1.0 || h < 1.0 || (w as u64) * (h as u64) > MAX_PIXELS {
        return Err(format!("a {w}x{h} image is too large; lower --scale"));
    }
    let mut pixmap = tiny_skia::Pixmap::new(w as u32, h as u32)
        .ok_or_else(|| format!("cannot allocate a {w}x{h} image"))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.encode_png().map_err(|e| format!("PNG encoding failed: {e}"))
}
