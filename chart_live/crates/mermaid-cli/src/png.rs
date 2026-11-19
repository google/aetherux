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

//! PNG output: the diagram's SVG rasterized in pure Rust (`resvg`), no browser.
//!
//! Text needs a font. Builds with the `embedded-font` feature carry one (the path in
//! `MERMAID_LIVE_FONT` at build time); others use the system's fonts. The diagram's
//! `sans-serif` resolves to whichever is found, so labels always render.

use std::sync::{Arc, OnceLock};

use resvg::tiny_skia;
use resvg::usvg;

#[cfg(feature = "embedded-font")]
const EMBEDDED_FONT: &[u8] = include_bytes!(env!("MERMAID_LIVE_FONT"));

/// The most pixels a PNG may have (64 megapixels): larger scales are refused.
pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;

/// Families tried first for the diagram's `sans-serif`.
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
            // A common sans-serif if there is one, else whatever was loaded first (the
            // embedded font), stands in for every generic family the diagram names.
            let names: Vec<String> = db
                .faces()
                .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
                .collect();
            let family = PREFERRED
                .iter()
                .find(|p| names.iter().any(|n| n == *p))
                .map(|p| p.to_string())
                .or_else(|| names.first().cloned())
                .unwrap_or_else(|| "sans-serif".to_string());
            db.set_sans_serif_family(family.clone());
            db.set_serif_family(family.clone());
            db.set_monospace_family(family);
            Arc::new(db)
        })
        .clone()
}

/// Rasterizes `svg` at `scale` (1 = one pixel per diagram unit).
pub fn svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    if !(scale.is_finite() && scale > 0.0 && scale <= 16.0) {
        return Err(format!("--scale must be between 0 and 16, not {scale}"));
    }
    let fontdb = fonts();
    let family = fontdb.family_name(&usvg::fontdb::Family::SansSerif).to_string();
    let opt = usvg::Options { font_family: family, fontdb, ..usvg::Options::default() };
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| format!("invalid SVG: {e}"))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use mermaid_live::{render, Options};

    #[test]
    fn renders_a_png_with_the_diagrams_size() {
        let out = render("flowchart LR\n  A[Client] --> B[Server]\n", &Options::default());
        let png = svg_to_png(&out.svg(), 2.0).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        assert_eq!(
            (w, h),
            ((out.scene.width * 2.0).ceil() as u32, (out.scene.height * 2.0).ceil() as u32)
        );
    }

    #[test]
    fn rejects_bad_scales_and_bad_svg() {
        assert!(svg_to_png("<svg/>", 0.0).is_err());
        assert!(svg_to_png("<svg/>", 100.0).is_err());
        assert!(svg_to_png("not svg", 1.0).is_err());
        let huge = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="100000"/>"#;
        assert!(svg_to_png(huge, 1.0).is_err());
    }
}
