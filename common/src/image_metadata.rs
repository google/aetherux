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

//! image_metadata.rs
//! High-performance, zero-allocation image header probing, in-memory metadata caching,
//! and low-quality image placeholder (LQIP) generation for AetherUX.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::SystemTime;

/// Recognized image formats for Aether telemetry and asset handling.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Svg,
    Unknown,
}

impl ImageFormat {
    pub fn as_mime_type(&self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Svg => "image/svg+xml",
            Self::Unknown => "application/octet-stream",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Svg => "svg",
            Self::Unknown => "bin",
        }
    }
}

/// Extracted intrinsic image geometry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
}

/// Complete metadata record for an image asset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImageMetadataEntry {
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: f32,
    pub format: ImageFormat,
    pub placeholder: String,
    pub srcset: String,
    pub file_size: u64,
    pub modified_secs: u64,
}

/// Persistent manifest format for $O(1)$ server boot.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImageMetadataManifest {
    pub version: u32,
    pub images: HashMap<String, ImageMetadataEntry>,
}

static IMAGE_METADATA_CACHE: LazyLock<RwLock<HashMap<String, Arc<ImageMetadataEntry>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// The project roots (`None`: the working directory alone) whose manifest
/// locations `ensure_image_metadata_cache_loaded` has already probed, hit
/// or miss. A compile asks once per image node, and a miss is the common
/// case -- the CLI, the bench and a server that loaded its manifest
/// explicitly have none at the probed paths -- so without this memo every
/// image of every compile cost four `stat`s (~200 µs on a network
/// filesystem, the whole of one route's outlier in the refactor plan's
/// Stage 1 I7 table). `clear_image_metadata_cache` forgets it too.
static PROBED_MANIFEST_ROOTS: LazyLock<Mutex<HashSet<Option<PathBuf>>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

// =========================================================================
// Magic-Byte Fast Probing (< 20 Microseconds, Zero Heap Allocations)
// =========================================================================

/// Probes the first 24 bytes of a buffer for PNG magic numbers and IHDR chunk dimensions.
pub fn probe_png(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 24 {
        return None;
    }
    if &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    if &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some(ImageDimensions { width, height, format: ImageFormat::Png })
}

/// Probes the first 10 bytes of a buffer for GIF magic numbers and dimensions.
pub fn probe_gif(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 10 {
        return None;
    }
    if &bytes[0..6] != b"GIF87a" && &bytes[0..6] != b"GIF89a" {
        return None;
    }
    let width = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    let height = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
    Some(ImageDimensions { width, height, format: ImageFormat::Gif })
}

/// Probes the first 30 bytes of a buffer for WebP VP8, VP8L, or VP8X dimensions.
pub fn probe_webp(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 16 {
        return None;
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let chunk_type = &bytes[12..16];
    match chunk_type {
        b"VP8 " => {
            if bytes.len() < 30 {
                return None;
            }
            if bytes[23] != 0x9D || bytes[24] != 0x01 || bytes[25] != 0x2A {
                return None;
            }
            let width = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let height = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            Some(ImageDimensions { width, height, format: ImageFormat::Webp })
        }
        b"VP8L" => {
            if bytes.len() < 25 {
                return None;
            }
            if bytes[20] != 0x2F {
                return None;
            }
            let b0 = bytes[21] as u32;
            let b1 = bytes[22] as u32;
            let b2 = bytes[23] as u32;
            let b3 = bytes[24] as u32;
            let width = 1 + (b0 | ((b1 & 0x3F) << 8));
            let height = 1 + ((b1 >> 6) | (b2 << 2) | ((b3 & 0x0F) << 10));
            Some(ImageDimensions { width, height, format: ImageFormat::Webp })
        }
        b"VP8X" => {
            if bytes.len() < 30 {
                return None;
            }
            let width =
                1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
            let height =
                1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
            Some(ImageDimensions { width, height, format: ImageFormat::Webp })
        }
        _ => None,
    }
}

/// Probes a JPEG buffer for Start of Frame (SOF) marker dimensions.
pub fn probe_jpeg(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 1 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;

        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            continue;
        }
        if marker == 0xD9 || marker == 0xDA {
            break;
        }

        if i + 2 > bytes.len() {
            break;
        }
        let length = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if length < 2 {
            break;
        }

        let is_sof = matches!(
            marker,
            0xC0 | 0xC1
                | 0xC2
                | 0xC3
                | 0xC5
                | 0xC6
                | 0xC7
                | 0xC9
                | 0xCA
                | 0xCB
                | 0xCD
                | 0xCE
                | 0xCF
        );

        if is_sof && i + 7 <= bytes.len() {
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return Some(ImageDimensions { width, height, format: ImageFormat::Jpeg });
        }

        i += length;
    }
    None
}

/// Probes an SVG buffer for viewBox or width/height dimensions.
pub fn probe_svg(bytes: &[u8]) -> Option<ImageDimensions> {
    let s = std::str::from_utf8(bytes).ok()?;
    if !s.contains("<svg") {
        return None;
    }
    // Check viewBox="min-x min-y width height"
    if let Some(pos) = s.find("viewBox=") {
        let rem = &s[pos + 8..];
        if let Some(quote) = rem.chars().next() {
            if quote == '"' || quote == '\'' {
                let val = &rem[1..];
                if let Some(end_quote) = val.find(quote) {
                    let parts: Vec<&str> = val[..end_quote]
                        .split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|p| !p.is_empty())
                        .collect();
                    if parts.len() == 4 {
                        if let (Ok(w), Ok(h)) = (parts[2].parse::<f32>(), parts[3].parse::<f32>()) {
                            if w > 0.0 && h > 0.0 {
                                return Some(ImageDimensions {
                                    width: w.round() as u32,
                                    height: h.round() as u32,
                                    format: ImageFormat::Svg,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    // Fallback: parse width="..." and height="..."
    let parse_attr = |attr_name: &str| -> Option<u32> {
        let pattern1 = format!("{}=\"", attr_name);
        let pattern2 = format!("{}='", attr_name);
        let (pos, quote) = if let Some(p) = s.find(&pattern1) {
            (p + pattern1.len(), '"')
        } else if let Some(p) = s.find(&pattern2) {
            (p + pattern2.len(), '\'')
        } else {
            return None;
        };
        let val = &s[pos..];
        let end = val.find(quote)?;
        let clean = val[..end].trim().trim_end_matches("px");
        clean.parse::<f32>().ok().map(|f| f.round() as u32)
    };
    if let (Some(w), Some(h)) = (parse_attr("width"), parse_attr("height")) {
        if w > 0 && h > 0 {
            return Some(ImageDimensions { width: w, height: h, format: ImageFormat::Svg });
        }
    }
    None
}

/// Probes a byte slice for image dimensions across all supported formats.
pub fn probe_image_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if let Some(dim) = probe_png(bytes) {
        return Some(dim);
    }
    if let Some(dim) = probe_jpeg(bytes) {
        return Some(dim);
    }
    if let Some(dim) = probe_webp(bytes) {
        return Some(dim);
    }
    if let Some(dim) = probe_gif(bytes) {
        return Some(dim);
    }
    if let Some(dim) = probe_svg(bytes) {
        return Some(dim);
    }
    None
}

/// Probes an image file on disk by reading only up to the first 4096 bytes.
pub fn probe_image_file(path: &Path) -> Option<ImageDimensions> {
    let mut file = File::open(path).ok()?;
    let mut buffer = [0u8; 4096];
    let n = file.read(&mut buffer).ok()?;
    if n == 0 {
        return None;
    }
    probe_image_dimensions(&buffer[..n])
}

/// Generates a lightweight, zero-dependency SVG Gaussian blur placeholder (LQIP).
pub fn generate_lqip_placeholder(width: u32, height: u32, hex_color: Option<&str>) -> String {
    let color = hex_color.unwrap_or("#e2e8f0");
    let w = if width > 0 { width } else { 100 };
    let h = if height > 0 { height } else { 100 };
    format!(
        "data:image/svg+xml;charset=utf-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {} {}'%3E%3Cfilter id='b' color-interpolation-filters='sRGB'%3E%3CfeGaussianBlur stdDeviation='20'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23b)' fill='{}'/%3E%3C/svg%3E",
        w,
        h,
        color.replace('#', "%23")
    )
}

// =========================================================================
// In-Memory Cache & Manifest Synchronization (Zero Disk Lookups at Compile Time)
// =========================================================================

/// Derives the canonical route from an on-disk relative or absolute path.
/// Source assets live in `src/`, which is an internal build artifact and never a public route.
/// E.g. "src/images/hero.png" -> "/images/hero.png"
/// E.g. "src/avatar.png" -> "/avatar.png"
/// E.g. "/workspace/app/src/icons/logo.png" -> "/icons/logo.png"
/// E.g. "/images/hero.png" -> "/images/hero.png"
pub fn path_to_canonical_route(path: &Path, project_root: Option<&Path>) -> String {
    let clean_path =
        if let Some(root) = project_root { path.strip_prefix(root).unwrap_or(path) } else { path };
    let s = clean_path.to_string_lossy().replace('\\', "/");
    let without_dots = s.trim_start_matches("./");
    let after_src = if let Some(idx) = without_dots.find("/src/") {
        &without_dots[idx + 5..]
    } else if without_dots.starts_with("src/") {
        &without_dots[4..]
    } else {
        without_dots
    };
    format!("/{}", after_src.trim_start_matches('/'))
}

/// Pure in-memory path normalization (resolves `.` and `..` without any disk I/O).
pub fn normalize_path_in_memory(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut components = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if let Some(Component::Normal(_)) = components.last() {
                    components.pop();
                } else {
                    components.push(c);
                }
            }
            _ => components.push(c),
        }
    }
    components.into_iter().collect()
}

/// Looks up an image's metadata in the in-memory RAM cache by its exact canonical key
/// with zero heap allocations and zero filesystem probes.
#[inline]
pub fn get_cached_image_metadata_exact(canonical_key: &str) -> Option<Arc<ImageMetadataEntry>> {
    if canonical_key.is_empty()
        || canonical_key.starts_with("http://")
        || canonical_key.starts_with("https://")
        || canonical_key.starts_with("data:")
    {
        return None;
    }
    let clean = canonical_key
        .split('?')
        .next()
        .unwrap_or(canonical_key)
        .split('#')
        .next()
        .unwrap_or(canonical_key);
    let guard = IMAGE_METADATA_CACHE.read().ok()?;
    guard.get(clean).cloned()
}

/// Looks up an image's metadata directly from the in-memory RAM cache by route or path.
pub fn get_cached_image_metadata<P: AsRef<Path>>(path: P) -> Option<Arc<ImageMetadataEntry>> {
    let p = path.as_ref();
    let s = p.to_string_lossy();
    let clean = s.split('?').next().unwrap_or(&s).split('#').next().unwrap_or(&s);

    if let Ok(guard) = IMAGE_METADATA_CACHE.read() {
        if let Some(hit) = guard.get(clean) {
            return Some(hit.clone());
        }
        let canonical = if clean.starts_with('/') && !clean.contains("/src/") {
            clean.to_string()
        } else {
            path_to_canonical_route(Path::new(clean), None)
        };
        if let Some(hit) = guard.get(&canonical) {
            return Some(hit.clone());
        }
    }
    None
}

/// Inserts or updates an entry in the in-memory image metadata cache under its canonical route.
pub fn update_image_metadata_cache<P: AsRef<Path>>(path: P, entry: ImageMetadataEntry) {
    let p = path.as_ref();
    let s = p.to_string_lossy();
    let key = if s.starts_with('/') && !s.contains("/src/") {
        s.to_string()
    } else {
        path_to_canonical_route(p, None)
    };
    if let Ok(mut guard) = IMAGE_METADATA_CACHE.write() {
        guard.insert(key, Arc::new(entry));
    }
}

pub fn update_image_metadata_cache_with_root(
    path: &Path,
    entry: ImageMetadataEntry,
    project_root: Option<&Path>,
) {
    let route = path_to_canonical_route(path, project_root);
    update_image_metadata_cache(&route, entry);
}

/// Removes an entry from the in-memory cache.
pub fn remove_cached_image_metadata<P: AsRef<Path>>(path: P, project_root: Option<&Path>) {
    let p = path.as_ref();
    let route = path_to_canonical_route(p, project_root);
    if let Ok(mut guard) = IMAGE_METADATA_CACHE.write() {
        guard.remove(&route);
    }
}

/// Loads a pre-built manifest into the in-memory cache for $O(1)$ startup.
pub fn load_image_metadata_manifest(manifest_path: &Path) -> Result<usize, std::io::Error> {
    if !manifest_path.exists() {
        return Ok(0);
    }
    let data = std::fs::read(manifest_path)?;
    let manifest: ImageMetadataManifest = serde_json::from_slice(&data)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    let count = manifest.images.len();
    if let Ok(mut guard) = IMAGE_METADATA_CACHE.write() {
        for (route, entry) in manifest.images {
            let key = if route.starts_with('/') && !route.contains("/src/") {
                route
            } else {
                path_to_canonical_route(Path::new(&route), None)
            };
            guard.insert(key, Arc::new(entry));
        }
    }
    Ok(count)
}

pub fn load_image_metadata_manifest_with_root(
    manifest_path: &Path,
    _project_root: Option<&Path>,
) -> Result<usize, std::io::Error> {
    load_image_metadata_manifest(manifest_path)
}

/// Serializes the current in-memory image cache to a manifest file on disk.
pub fn save_image_metadata_manifest(manifest_path: &Path) -> Result<(), std::io::Error> {
    if let Some(parent) = manifest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut manifest = ImageMetadataManifest { version: 1, images: HashMap::new() };
    if let Ok(guard) = IMAGE_METADATA_CACHE.read() {
        for (k, v) in guard.iter() {
            manifest.images.insert(k.clone(), (**v).clone());
        }
    }
    let json_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(manifest_path, json_bytes)
}

/// Clears all entries from the in-memory image metadata cache, and the
/// memory of which roots have been probed for a manifest, so the next
/// lookup probes again.
pub fn clear_image_metadata_cache() {
    if let Ok(mut guard) = IMAGE_METADATA_CACHE.write() {
        guard.clear();
    }
    if let Ok(mut probed) = PROBED_MANIFEST_ROOTS.lock() {
        probed.clear();
    }
}

/// Ensures the in-memory cache is populated from `image_metadata.json` if it
/// has not yet been loaded. The manifest locations for a root are probed once
/// per process, whatever the outcome: a manifest that appears later is picked
/// up by the explicit loaders (`load_image_metadata_manifest*`, which the
/// server calls at start-up and from its file watcher), not by a compile.
pub fn ensure_image_metadata_cache_loaded(project_root: Option<&Path>) {
    if let Ok(guard) = IMAGE_METADATA_CACHE.read() {
        if !guard.is_empty() {
            return;
        }
    }
    {
        let Ok(mut probed) = PROBED_MANIFEST_ROOTS.lock() else { return };
        if !probed.insert(project_root.map(Path::to_path_buf)) {
            return;
        }
    }
    let mut candidates = Vec::new();
    if let Some(root) = project_root {
        candidates.push(root.join("dist").join("image_metadata.json"));
        candidates.push(root.join("image_metadata.json"));
    }
    candidates.push(PathBuf::from("dist/image_metadata.json"));
    candidates.push(PathBuf::from("image_metadata.json"));

    for cand in candidates {
        if cand.exists() {
            let _ = load_image_metadata_manifest(&cand);
            break;
        }
    }
}

/// Pure in-memory lookup of image metadata with ZERO disk lookups at compile time.
/// Resolves the specifier against the screen's canonical route using `route::resolve_canonical_url`
/// and queries `IMAGE_METADATA_CACHE` in RAM (taking < 100ns).
pub fn lookup_cached_image_metadata(
    specifier: &str,
    current_route: &str,
    project_root: Option<&Path>,
) -> Option<Arc<ImageMetadataEntry>> {
    if specifier.is_empty()
        || specifier.starts_with("http://")
        || specifier.starts_with("https://")
        || specifier.starts_with("data:")
    {
        return None;
    }

    ensure_image_metadata_cache_loaded(project_root);

    // 1. Resolve canonical URL via framework's single source of truth
    let canonical = crate::route::resolve_canonical_url(specifier, current_route);
    let clean =
        canonical.split('?').next().unwrap_or(&canonical).split('#').next().unwrap_or(&canonical);

    if let Some(hit) = get_cached_image_metadata(clean) {
        return Some(hit);
    }

    // Direct fallback if specifier is an exact key
    get_cached_image_metadata(specifier)
}

/// Fallback helper to probe an image on disk outside the compile hot path (e.g. CLI or background
/// watcher).
pub fn get_or_probe_image_metadata(path: &Path) -> Option<Arc<ImageMetadataEntry>> {
    let canonical = path_to_canonical_route(path, None);
    get_or_probe_image_metadata_with_route(path, &canonical)
}

pub fn get_or_probe_image_metadata_with_route(
    path: &Path,
    canonical_route: &str,
) -> Option<Arc<ImageMetadataEntry>> {
    if let Some(cached) = get_cached_image_metadata(canonical_route) {
        return Some(cached);
    }

    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let dim = probe_image_file(path)?;
    let modified_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let aspect_ratio = if dim.height > 0 { (dim.width as f32) / (dim.height as f32) } else { 1.0 };
    let placeholder = generate_lqip_placeholder(dim.width, dim.height, None);

    let entry = Arc::new(ImageMetadataEntry {
        width: dim.width,
        height: dim.height,
        aspect_ratio,
        format: dim.format,
        placeholder,
        srcset: String::new(),
        file_size: meta.len(),
        modified_secs,
    });

    let key = if canonical_route.starts_with('/') && !canonical_route.contains("/src/") {
        canonical_route.to_string()
    } else {
        path_to_canonical_route(Path::new(canonical_route), None)
    };

    if let Ok(mut guard) = IMAGE_METADATA_CACHE.write() {
        guard.insert(key, entry.clone());
    }

    Some(entry)
}

/// In-memory path resolver for local image specifiers (zero disk lookups).
pub fn resolve_local_image_path(specifier: &str, current_route: &str) -> Option<String> {
    if specifier.is_empty()
        || specifier.starts_with("http://")
        || specifier.starts_with("https://")
        || specifier.starts_with("data:")
    {
        return None;
    }

    Some(crate::route::resolve_canonical_url(specifier, current_route))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_probe_png() {
        let mut png_bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png_bytes.extend_from_slice(&[0, 0, 0, 13]); // Chunk length
        png_bytes.extend_from_slice(b"IHDR");
        png_bytes.extend_from_slice(&1920u32.to_be_bytes()); // width = 1920
        png_bytes.extend_from_slice(&1080u32.to_be_bytes()); // height = 1080
        png_bytes.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth, color type, etc.

        let dim = probe_png(&png_bytes).expect("Should probe PNG");
        assert_eq!(dim.width, 1920);
        assert_eq!(dim.height, 1080);
        assert_eq!(dim.format, ImageFormat::Png);
    }

    #[test]
    fn test_probe_gif() {
        let mut gif_bytes = Vec::from(&b"GIF89a"[..]);
        gif_bytes.extend_from_slice(&640u16.to_le_bytes()); // width = 640
        gif_bytes.extend_from_slice(&480u16.to_le_bytes()); // height = 480

        let dim = probe_gif(&gif_bytes).expect("Should probe GIF");
        assert_eq!(dim.width, 640);
        assert_eq!(dim.height, 480);
        assert_eq!(dim.format, ImageFormat::Gif);
    }

    #[test]
    fn test_probe_webp_vp8x() {
        let mut webp_bytes = Vec::from(&b"RIFF"[..]);
        webp_bytes.extend_from_slice(&100u32.to_le_bytes());
        webp_bytes.extend_from_slice(b"WEBPVP8X");
        webp_bytes.extend_from_slice(&10u32.to_le_bytes()); // chunk size
        webp_bytes.extend_from_slice(&[0, 0, 0, 0]); // flags
        let w_minus_1: u32 = 1199;
        webp_bytes.extend_from_slice(&[
            (w_minus_1 & 0xFF) as u8,
            ((w_minus_1 >> 8) & 0xFF) as u8,
            ((w_minus_1 >> 16) & 0xFF) as u8,
        ]);
        let h_minus_1: u32 = 799;
        webp_bytes.extend_from_slice(&[
            (h_minus_1 & 0xFF) as u8,
            ((h_minus_1 >> 8) & 0xFF) as u8,
            ((h_minus_1 >> 16) & 0xFF) as u8,
        ]);

        let dim = probe_webp(&webp_bytes).expect("Should probe WebP VP8X");
        assert_eq!(dim.width, 1200);
        assert_eq!(dim.height, 800);
        assert_eq!(dim.format, ImageFormat::Webp);
    }

    #[test]
    fn test_probe_jpeg() {
        let mut jpeg_bytes = vec![0xFF, 0xD8]; // SOI
        jpeg_bytes.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
        jpeg_bytes.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        jpeg_bytes.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11]); // length 17
        jpeg_bytes.push(8); // precision
        jpeg_bytes.extend_from_slice(&600u16.to_be_bytes()); // height = 600
        jpeg_bytes.extend_from_slice(&800u16.to_be_bytes()); // width = 800
        jpeg_bytes.push(3); // components
        jpeg_bytes.extend_from_slice(&[1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);

        let dim = probe_jpeg(&jpeg_bytes).expect("Should probe JPEG");
        assert_eq!(dim.width, 800);
        assert_eq!(dim.height, 600);
        assert_eq!(dim.format, ImageFormat::Jpeg);
    }

    #[test]
    fn test_probe_svg() {
        let svg_viewbox = br#"<svg viewBox="0 0 1024 768" xmlns="http://www.w3.org/2000/svg"><circle r="50"/></svg>"#;
        let dim1 = probe_svg(svg_viewbox).expect("Should probe SVG viewBox");
        assert_eq!(dim1.width, 1024);
        assert_eq!(dim1.height, 768);
        assert_eq!(dim1.format, ImageFormat::Svg);

        let svg_wh =
            br#"<svg width="400px" height="300px" xmlns="http://www.w3.org/2000/svg"></svg>"#;
        let dim2 = probe_svg(svg_wh).expect("Should probe SVG width/height");
        assert_eq!(dim2.width, 400);
        assert_eq!(dim2.height, 300);
        assert_eq!(dim2.format, ImageFormat::Svg);
    }

    #[test]
    fn test_generate_lqip_placeholder() {
        let ph = generate_lqip_placeholder(800, 600, Some("#10b981"));
        assert!(ph.starts_with("data:image/svg+xml;charset=utf-8,"));
        assert!(ph.contains("viewBox='0 0 800 600'"));
        assert!(ph.contains("feGaussianBlur"));
        assert!(ph.contains("%2310b981"));
    }

    /// The cache is process-global; the tests that clear and fill it take
    /// this lock so they cannot interleave.
    static CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_cache_and_manifest_roundtrip() {
        let _serial = CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_image_metadata_cache();

        let entry = ImageMetadataEntry {
            width: 1920,
            height: 1080,
            aspect_ratio: 1.7777778,
            format: ImageFormat::Png,
            placeholder: "data:image/svg+xml;test".to_string(),
            srcset: "/img-800.webp 800w, /img-1920.webp 1920w".to_string(),
            file_size: 45678,
            modified_secs: 1700000000,
        };

        let route = "/assets/hero.png";
        update_image_metadata_cache(route, entry.clone());

        let cached = get_cached_image_metadata(route).expect("Should find in cache");
        assert_eq!(cached.width, 1920);
        assert_eq!(cached.height, 1080);
        assert_eq!(cached.format, ImageFormat::Png);

        // Verify zero-disk compile-time lookups using framework's canonical route resolution
        let from_root = lookup_cached_image_metadata("./assets/hero.png", "/index", None)
            .expect("Should resolve ./assets/hero.png on /index");
        assert_eq!(from_root.width, 1920);

        let from_nested =
            lookup_cached_image_metadata("../assets/hero.png", "/shop/products", None)
                .expect("Should resolve ../assets/hero.png on /shop/products");
        assert_eq!(from_nested.width, 1920);

        let resolved = resolve_local_image_path("./assets/hero.png", "/index");
        assert_eq!(resolved, Some("/assets/hero.png".to_string()));

        let temp_manifest = std::env::temp_dir().join("test_aether_image_manifest.json");
        save_image_metadata_manifest(&temp_manifest).expect("Save manifest should succeed");

        clear_image_metadata_cache();
        assert!(get_cached_image_metadata(route).is_none());

        let loaded_count =
            load_image_metadata_manifest(&temp_manifest).expect("Load manifest should succeed");
        assert_eq!(loaded_count, 1);

        let reloaded = get_cached_image_metadata(route).expect("Should find in reloaded cache");
        assert_eq!(reloaded.width, 1920);
        assert_eq!(reloaded.height, 1080);

        let _ = std::fs::remove_file(temp_manifest);
    }

    /// A missing manifest is looked for once per root per process, not once
    /// per image per compile; clearing the cache asks again.
    #[test]
    fn a_missing_manifest_is_probed_once_per_root() {
        let _serial = CACHE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_image_metadata_cache();
        let root = std::env::temp_dir().join("aether_no_manifest_here");
        let _ = std::fs::remove_dir_all(&root);

        ensure_image_metadata_cache_loaded(Some(&root));
        let probed_after_first =
            PROBED_MANIFEST_ROOTS.lock().unwrap().contains(&Some(root.clone()));
        assert!(probed_after_first, "the root is remembered after the first probe");

        // A manifest written after the first probe is not seen by a compile...
        std::fs::create_dir_all(root.join("dist")).unwrap();
        let manifest = ImageMetadataManifest {
            version: 1,
            images: HashMap::from([(
                "/late.png".to_string(),
                ImageMetadataEntry {
                    width: 10,
                    height: 20,
                    aspect_ratio: 0.5,
                    format: ImageFormat::Png,
                    placeholder: String::new(),
                    srcset: String::new(),
                    file_size: 0,
                    modified_secs: 0,
                },
            )]),
        };
        std::fs::write(
            root.join("dist").join("image_metadata.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        assert!(lookup_cached_image_metadata("/late.png", "/index", Some(&root)).is_none());

        // ...until the cache is cleared, which forgets the probe as well.
        clear_image_metadata_cache();
        let late = lookup_cached_image_metadata("/late.png", "/index", Some(&root))
            .expect("probed again after clear");
        assert_eq!((late.width, late.height), (10, 20));

        clear_image_metadata_cache();
        let _ = std::fs::remove_dir_all(&root);
    }
}
