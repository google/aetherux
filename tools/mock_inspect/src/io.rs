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

//! Frame and asset loading: PNG decoding, transparency handling, `pHYs` DPI, and
//! `@Nx` export-scale filename suffixes.

use std::path::Path;

use image::RgbaImage;

/// Rasterizes SVG bytes at `scale` px per SVG user unit (intrinsic size × `scale`).
///
/// The core crate has no SVG renderer of its own; callers (such as the `aether inspect`
/// binary) inject one.
pub type SvgRasterizer = dyn Fn(&[u8], f32) -> Option<RgbaImage> + Send + Sync;

/// A decoded frame (primary mock, state, or responsive variant).
#[derive(Debug, Clone)]
pub struct Frame {
    /// File stem without any `@Nx` suffix (e.g. `home` for `home@3x.png`).
    pub name: String,
    pub file_name: String,
    /// Opaque RGBA (transparent pixels composited over white).
    pub rgba: RgbaImage,
    /// Whether the export had a meaningful transparent area.
    pub transparent: bool,
    pub suffix_scale: Option<f32>,
    pub phys_scale: Option<f32>,
}

/// A decoded asset image.
#[derive(Debug, Clone)]
pub struct AssetImage {
    pub name: String,
    pub rgba: RgbaImage,
    /// Export scale of the asset bitmap (`@Nx` suffix, or the frame scale for SVG).
    pub scale: Option<f32>,
    pub is_svg: bool,
}

/// Parses an `@2x` / `@1.5x` / `@3X` export-scale suffix from a file stem.
pub fn suffix_scale(stem: &str) -> Option<f32> {
    let at = stem.rfind('@')?;
    let tail = &stem[at + 1..];
    let num = tail.strip_suffix('x').or_else(|| tail.strip_suffix('X'))?;
    let v: f32 = num.parse().ok()?;
    (v.is_finite() && v > 0.0 && v <= 8.0).then_some(v)
}

/// Strips an `@Nx` suffix from a file stem.
pub fn strip_scale_suffix(stem: &str) -> &str {
    if suffix_scale(stem).is_some() {
        &stem[..stem.rfind('@').unwrap_or(stem.len())]
    } else {
        stem
    }
}

/// Reads the PNG `pHYs` chunk and converts it to an export scale relative to 72 DPI.
///
/// Returns `None` when the chunk is missing, not in meters, or equals 72 DPI (which many
/// tools write regardless of the actual export scale and therefore carries no signal).
pub fn png_phys_scale(bytes: &[u8]) -> Option<f32> {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 8 || &bytes[..8] != SIG {
        return None;
    }
    let mut pos = 8usize;
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        let typ = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end + 4 > bytes.len() {
            return None;
        }
        if typ == b"pHYs" && len >= 9 {
            let ppu_x = u32::from_be_bytes(bytes[data_start..data_start + 4].try_into().ok()?);
            let unit = bytes[data_start + 8];
            if unit != 1 || ppu_x == 0 {
                return None;
            }
            let dpi = ppu_x as f32 * 0.0254;
            let scale = dpi / 72.0;
            let snapped = [1.5_f32, 2.0, 2.625, 3.0, 3.5, 4.0]
                .into_iter()
                .find(|s| (s - scale).abs() <= 0.05)?;
            return Some(snapped);
        }
        if typ == b"IDAT" {
            return None; // `pHYs` must precede image data.
        }
        pos = data_end + 4;
    }
    None
}

/// Composites `img` over white and reports whether it had a meaningful transparent area
/// (more than 0.5% of pixels with alpha below 250).
pub fn composite_over_white(mut img: RgbaImage) -> (RgbaImage, bool) {
    let total = (img.width() as u64 * img.height() as u64).max(1);
    let mut translucent = 0u64;
    for p in img.pixels_mut() {
        let a = p.0[3];
        if a < 250 {
            translucent += 1;
        }
        if a < 255 {
            let af = a as f32 / 255.0;
            for c in 0..3 {
                p.0[c] = (p.0[c] as f32 * af + 255.0 * (1.0 - af)).round() as u8;
            }
            p.0[3] = 255;
        }
    }
    (img, translucent * 200 > total)
}

/// Loads a frame PNG (or any `image`-supported raster).
pub fn load_frame(path: &Path) -> Result<Frame, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("Failed to decode '{}': {e}", path.display()))?
        .to_rgba8();
    let (rgba, transparent) = composite_over_white(img);
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    Ok(Frame {
        name: strip_scale_suffix(stem).to_string(),
        file_name,
        rgba,
        transparent,
        suffix_scale: suffix_scale(stem),
        phys_scale: png_phys_scale(&bytes),
    })
}

/// Loads asset files (PNG or SVG). SVGs are rasterized at `frame_scale` with `svg`; they are
/// skipped (with a warning) when no rasterizer is available.
pub fn load_assets(
    paths: &[std::path::PathBuf],
    frame_scale: f32,
    svg: Option<&SvgRasterizer>,
    warnings: &mut Vec<String>,
) -> Vec<AssetImage> {
    let mut out = Vec::new();
    for path in paths {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let is_svg =
            path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        let Ok(bytes) = std::fs::read(path) else {
            warnings.push(format!("asset '{name}' could not be read"));
            continue;
        };
        if is_svg {
            let Some(raster) = svg else {
                warnings.push(format!("asset '{name}' skipped: no SVG rasterizer available"));
                continue;
            };
            match raster(&bytes, frame_scale) {
                Some(rgba) => {
                    out.push(AssetImage { name, rgba, scale: Some(frame_scale), is_svg: true })
                }
                None => warnings.push(format!("asset '{name}' skipped: SVG could not be rasterized")),
            }
            continue;
        }
        match image::load_from_memory(&bytes) {
            Ok(img) => out.push(AssetImage {
                name,
                rgba: img.to_rgba8(),
                scale: suffix_scale(stem),
                is_svg: false,
            }),
            Err(e) => warnings.push(format!("asset '{name}' could not be decoded: {e}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scale_suffixes() {
        assert_eq!(suffix_scale("Frame 12@2x"), Some(2.0));
        assert_eq!(suffix_scale("icon@1.5x"), Some(1.5));
        assert_eq!(suffix_scale("icon@3X"), Some(3.0));
        assert_eq!(suffix_scale("user@example"), None);
        assert_eq!(suffix_scale("plain"), None);
        assert_eq!(strip_scale_suffix("home@3x"), "home");
        assert_eq!(strip_scale_suffix("home"), "home");
    }

    #[test]
    fn reads_png_phys_scale() {
        let mut img = RgbaImage::new(2, 2);
        img.put_pixel(0, 0, image::Rgba([1, 2, 3, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(png_phys_scale(&png), None);
        // Insert a 144 DPI (5669 px/m) pHYs chunk right after IHDR.
        let ihdr_end = 8 + 8 + 13 + 4;
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&9u32.to_be_bytes());
        chunk.extend_from_slice(b"pHYs");
        chunk.extend_from_slice(&5669u32.to_be_bytes());
        chunk.extend_from_slice(&5669u32.to_be_bytes());
        chunk.push(1);
        chunk.extend_from_slice(&0u32.to_be_bytes()); // CRC is not validated by the reader.
        let mut with = png[..ihdr_end].to_vec();
        with.extend_from_slice(&chunk);
        with.extend_from_slice(&png[ihdr_end..]);
        assert_eq!(png_phys_scale(&with), Some(2.0));
    }
}
