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

// High-Performance In-Memory Static Asset Cache (immune to network filesystem latency)

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

#[derive(Clone)]
pub struct StaticFileCacheEntry {
    pub bytes: Arc<Vec<u8>>,
    pub gz_bytes: Option<Arc<Vec<u8>>>,
    pub br_bytes: Option<Arc<Vec<u8>>>,
    pub mime_type: &'static str,
    pub etag: String,
    pub modified: SystemTime,
    /// Content Security Policy for an HTML page (the one its SSR meta tag
    /// declares, else hashes of its inline scripts; no report-uri), computed
    /// once when the file is loaded so precompressed variants can be served
    /// with a policy without re-reading the page.
    pub csp_policy: Option<Arc<str>>,
}

#[derive(Clone, Debug)]
pub struct StaticManifestEntry {
    pub has_gz: bool,
    pub has_br: bool,
    pub size: u64,
}

static STATIC_FILE_CACHE: RwLock<Option<HashMap<PathBuf, Arc<StaticFileCacheEntry>>>> =
    RwLock::new(None);

static STATIC_MANIFEST: RwLock<Option<HashMap<PathBuf, StaticManifestEntry>>> = RwLock::new(None);

pub fn get_manifest_entry(path: &Path) -> Option<StaticManifestEntry> {
    if let Ok(guard) = STATIC_MANIFEST.read() {
        if let Some(ref manifest) = *guard {
            return manifest.get(path).cloned();
        }
    }
    None
}

pub fn is_layout_source_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("tsx" | "jsx" | "kt" | "kts" | "swift" | "dart")
    )
}

pub fn is_known_static_file(path: &Path) -> bool {
    if is_layout_source_file(path) {
        return false;
    }
    if let Ok(guard) = STATIC_MANIFEST.read() {
        if let Some(ref manifest) = *guard {
            return manifest.contains_key(path);
        }
    }
    // If manifest was never initialized (e.g. in standalone unit tests), check disk directly
    path.is_file()
}

pub fn init_static_manifest(dist_dirs: &[PathBuf]) {
    let mut map = HashMap::new();
    for dist_dir in dist_dirs {
        if !dist_dir.exists() {
            continue;
        }
        let manifest_file = dist_dir.join("static_manifest.json");
        let mut manifest_loaded = false;
        if manifest_file.is_file() {
            if let Ok(bytes) = std::fs::read(&manifest_file) {
                if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    if let Some(files_obj) = val.get("files").and_then(|f| f.as_object()) {
                        for (rel_path, file_info) in files_obj {
                            let has_gz =
                                file_info.get("has_gz").and_then(|v| v.as_bool()).unwrap_or(false);
                            let has_br =
                                file_info.get("has_br").and_then(|v| v.as_bool()).unwrap_or(false);
                            let size = file_info.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                            let full_path = dist_dir.join(rel_path);
                            map.insert(full_path, StaticManifestEntry { has_gz, has_br, size });
                        }
                        manifest_loaded = true;
                    }
                }
            }
        }
        if !manifest_loaded {
            populate_manifest_from_dir_scan(dist_dir, &mut map);
        }
    }

    if let Ok(mut guard) = STATIC_MANIFEST.write() {
        *guard = Some(map);
    }
}

fn populate_manifest_from_dir_scan(curr: &Path, map: &mut HashMap<PathBuf, StaticManifestEntry>) {
    if let Ok(entries) = std::fs::read_dir(curr) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(ft) = entry.file_type() {
                if ft.is_file() {
                    let s = p.to_string_lossy();
                    if !s.ends_with(".gz")
                        && !s.ends_with(".br")
                        && !s.ends_with(".tmp")
                        && !s.ends_with("static_manifest.json")
                        && !s.ends_with(".aether_build_cache.json")
                    {
                        if !map.contains_key(&p) {
                            let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                            let gz_exists = PathBuf::from(format!("{}.gz", s)).is_file();
                            let br_exists = PathBuf::from(format!("{}.br", s)).is_file();
                            map.insert(
                                p,
                                StaticManifestEntry {
                                    has_gz: gz_exists,
                                    has_br: br_exists,
                                    size: len,
                                },
                            );
                        }
                    }
                } else if ft.is_dir() && !ft.is_symlink() {
                    populate_manifest_from_dir_scan(&p, map);
                }
            }
        }
    }
}

pub fn is_compressible_mime_type(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.contains("javascript")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.contains("svg")
        || mime.contains("wasm")
}

fn load_disk_variants(
    path: &Path,
    mime_type: &str,
) -> (Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>) {
    if !is_compressible_mime_type(mime_type) {
        return (None, None);
    }

    let p_str = path.to_string_lossy();
    let br_path = PathBuf::from(format!("{}.br", p_str));
    let gz_path = PathBuf::from(format!("{}.gz", p_str));

    // 1. Brotli: load pre-compressed bytes from disk if present
    let br_bytes =
        if br_path.is_file() { std::fs::read(&br_path).ok().map(Arc::new) } else { None };

    // 2. Gzip: load pre-compressed bytes from disk if present
    let gz_bytes =
        if gz_path.is_file() { std::fs::read(&gz_path).ok().map(Arc::new) } else { None };

    (br_bytes, gz_bytes)
}

pub fn get_mime_type_for_extension(ext: Option<&str>) -> &'static str {
    match ext {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("webmanifest") => "application/manifest+json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("gif") => "image/gif",
        Some("ico") => "image/x-icon",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("json") | Some("map") => "application/json",
        Some("xml") => "application/xml",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("glb") => "model/gltf-binary",
        Some("gltf") => "model/gltf+json",
        Some("usdz") => "model/vnd.usdz+zip",
        Some("pb") => "application/octet-stream",
        _ => "application/octet-stream",
    }
}

pub fn get_cached_static_file(path: &Path, is_dev: bool) -> Option<Arc<StaticFileCacheEntry>> {
    if is_layout_source_file(path) {
        return None;
    }
    let p_str = path.to_string_lossy();
    if p_str.ends_with(".br") || p_str.ends_with(".gz") {
        return None;
    }

    // 1. FAST PATH: Check RAM cache FIRST (< 15 ns)
    if let Ok(guard) = STATIC_FILE_CACHE.read() {
        if let Some(ref cache) = *guard {
            if let Some(hit) = cache.get(path) {
                if !is_dev {
                    return Some(hit.clone());
                }
                // In dev mode, verify file was not modified since cached
                if let Ok(meta) = std::fs::metadata(path) {
                    if let Ok(mtime) = meta.modified() {
                        if mtime <= hit.modified {
                            return Some(hit.clone());
                        }
                    }
                } else {
                    return None;
                }
            }
        }
    }

    // 2. MISS PATH: In-memory manifest lookup gates disk fallback!
    // If the file is NOT in the manifest, reject immediately with 0 disk syscalls.
    if !is_known_static_file(path) {
        return None;
    }

    // 3. Manifest confirmed file exists: read from disk and insert into RAM cache
    reload_static_file(path, is_dev)
}

pub fn reload_static_file(path: &Path, is_dev: bool) -> Option<Arc<StaticFileCacheEntry>> {
    if is_layout_source_file(path) {
        return None;
    }
    let p_str = path.to_string_lossy();
    if p_str.ends_with(".br") || p_str.ends_with(".gz") {
        let base_str = if p_str.ends_with(".br") {
            p_str.trim_end_matches(".br")
        } else {
            p_str.trim_end_matches(".gz")
        };
        let base_path = PathBuf::from(base_str);
        if base_path.is_file() {
            return reload_static_file(&base_path, is_dev);
        }
        return None;
    }

    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        invalidate_static_file(path);
        return None;
    }
    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let bytes = std::fs::read(path).ok()?;
    let ext = path.extension().and_then(|s| s.to_str());
    let file_name = path.file_name().and_then(|s| s.to_str());
    let mime_type = if ext.is_none() && file_name == Some("apple-app-site-association") {
        "application/json"
    } else {
        get_mime_type_for_extension(ext)
    };
    let etag = format!("\"{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(&bytes));
    let (br_bytes, gz_bytes) = load_disk_variants(path, mime_type);
    let csp_policy = mime_type.starts_with("text/html").then(|| {
        Arc::<str>::from(aether_web_ssr::csp::policy_for_page(
            &String::from_utf8_lossy(&bytes),
            None,
        ))
    });

    let entry = Arc::new(StaticFileCacheEntry {
        bytes: Arc::new(bytes),
        gz_bytes: gz_bytes.clone(),
        br_bytes: br_bytes.clone(),
        mime_type,
        etag,
        modified: mtime,
        csp_policy,
    });

    if let Ok(mut guard) = STATIC_FILE_CACHE.write() {
        if guard.is_none() {
            *guard = Some(HashMap::new());
        }
        if let Some(ref mut cache) = *guard {
            cache.insert(path.to_path_buf(), entry.clone());
        }
    }

    // Keep STATIC_MANIFEST synchronized
    if let Ok(mut mguard) = STATIC_MANIFEST.write() {
        if let Some(ref mut manifest) = *mguard {
            manifest.insert(
                path.to_path_buf(),
                StaticManifestEntry {
                    has_gz: gz_bytes.is_some(),
                    has_br: br_bytes.is_some(),
                    size: entry.bytes.len() as u64,
                },
            );
        }
    }

    Some(entry)
}

pub fn preload_static_directory(dir: &Path) {
    if !dir.exists() || !dir.is_dir() {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(file_type) = entry.file_type() {
                if file_type.is_file() {
                    let s = p.to_string_lossy();
                    if !s.ends_with(".br")
                        && !s.ends_with(".gz")
                        && !s.ends_with(".tmp")
                        && !s.ends_with("static_manifest.json")
                    {
                        let _ = reload_static_file(&p, false);
                    }
                } else if file_type.is_dir() && !file_type.is_symlink() {
                    preload_static_directory(&p);
                }
            }
        }
    }
}

pub fn preload_static_cache_async(dist_dirs: Vec<PathBuf>) {
    let _ =
        std::thread::Builder::new().name("static-cache-prewarmer".to_string()).spawn(move || {
            let start = std::time::Instant::now();
            for dist_dir in &dist_dirs {
                preload_static_directory(dist_dir);
            }
            let count = if let Ok(guard) = STATIC_FILE_CACHE.read() {
                guard.as_ref().map(|c| c.len()).unwrap_or(0)
            } else {
                0
            };
            crate::aether_log!(
                "⚡ [Static Cache] Background pre-warmed {} assets in {:.2} ms.",
                count,
                start.elapsed().as_secs_f64() * 1000.0
            );
        });
}

pub fn invalidate_static_file(path: &Path) {
    if let Ok(mut guard) = STATIC_FILE_CACHE.write() {
        if let Some(ref mut cache) = *guard {
            cache.remove(path);
        }
    }
    if let Ok(mut mguard) = STATIC_MANIFEST.write() {
        if let Some(ref mut manifest) = *mguard {
            manifest.remove(path);
        }
    }
}

pub fn clear_static_cache() {
    if let Ok(mut guard) = STATIC_FILE_CACHE.write() {
        if let Some(ref mut cache) = *guard {
            cache.clear();
        }
    }
    if let Ok(mut mguard) = STATIC_MANIFEST.write() {
        *mguard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_app_assets_have_their_own_content_types() {
        for (ext, mime, compressed) in [
            ("glb", "model/gltf-binary", false),
            ("gltf", "model/gltf+json", true),
            ("usdz", "model/vnd.usdz+zip", false),
            ("wasm", "application/wasm", true),
            ("json", "application/json", true),
            ("js", "application/javascript; charset=utf-8", true),
        ] {
            assert_eq!(get_mime_type_for_extension(Some(ext)), mime);
            assert_eq!(is_compressible_mime_type(mime), compressed, "{ext}");
        }
    }

    #[test]
    fn test_static_cache_variants_and_reload() {
        let temp_dir = std::env::temp_dir().join(format!(
            "aether_static_test_{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let js_file = temp_dir.join("app.js");
        let raw_content = b"function init() { console.log(\"Aether UX\"); }".repeat(20);
        std::fs::write(&js_file, &raw_content).unwrap();

        // 1. Initial load without disk variants: server must do ZERO CPU compression
        let entry = reload_static_file(&js_file, false).expect("failed to load static file");
        assert_eq!(&*entry.bytes, &raw_content[..]);
        assert_eq!(entry.mime_type, "application/javascript; charset=utf-8");
        assert!(entry.gz_bytes.is_none(), "gz_bytes must NOT be computed by server");
        assert!(entry.br_bytes.is_none(), "br_bytes must NOT be computed by server");

        // 2. Add disk variants (simulating build tool or file watcher pre-compression)
        let gz_file = temp_dir.join("app.js.gz");
        let br_file = temp_dir.join("app.js.br");
        std::fs::write(&gz_file, b"fake_gz_bytes").unwrap();
        std::fs::write(&br_file, b"fake_br_bytes").unwrap();

        let entry_with_disk =
            reload_static_file(&js_file, false).expect("failed to reload static file");
        assert!(entry_with_disk.gz_bytes.is_some(), "gz_bytes must be loaded from disk");
        assert!(entry_with_disk.br_bytes.is_some(), "br_bytes must be loaded from disk");
        assert_eq!(&**entry_with_disk.gz_bytes.as_ref().unwrap(), b"fake_gz_bytes");
        assert_eq!(&**entry_with_disk.br_bytes.as_ref().unwrap(), b"fake_br_bytes");

        // 3. Cache hit
        let cached = get_cached_static_file(&js_file, false).expect("cache hit expected");
        assert_eq!(cached.etag, entry_with_disk.etag);

        // 4. Invalidate
        invalidate_static_file(&js_file);
        if let Ok(guard) = STATIC_FILE_CACHE.read() {
            if let Some(ref cache) = *guard {
                assert!(!cache.contains_key(&js_file));
            }
        }

        // 5. Preload directory
        preload_static_directory(&temp_dir);
        let preloaded =
            get_cached_static_file(&js_file, false).expect("preloaded cache hit expected");
        assert_eq!(&*preloaded.bytes, &raw_content[..]);
        assert!(preloaded.br_bytes.is_some());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_manifest_gating_and_cache_first_lookup() {
        let temp_dir = std::env::temp_dir().join(format!(
            "aether_manifest_test_{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let css_file = temp_dir.join("main.css");
        let css_content = b"body { margin: 0; background: #fafafa; }".repeat(10);
        std::fs::write(&css_file, &css_content).unwrap();

        // 1. Write static_manifest.json
        let manifest_content = serde_json::json!({
            "version": "1.0",
            "files": {
                "main.css": {
                    "size": css_content.len(),
                    "mtime": 1789000000,
                    "has_gz": false,
                    "has_br": false
                }
            }
        });
        std::fs::write(
            temp_dir.join("static_manifest.json"),
            serde_json::to_vec(&manifest_content).unwrap(),
        )
        .unwrap();

        // 2. Initialize manifest
        clear_static_cache();
        init_static_manifest(&[temp_dir.clone()]);
        assert!(is_known_static_file(&css_file), "main.css should be known from manifest");

        // 3. Non-existent or unmanifested file must be rejected with 0 disk reads
        let fake_file = temp_dir.join("malicious_bot_probe.php");
        assert!(!is_known_static_file(&fake_file), "unmanifested file should not be known");
        assert!(
            get_cached_static_file(&fake_file, false).is_none(),
            "unmanifested file should return None immediately"
        );

        // 4. Initial request for main.css (misses RAM cache -> gates through manifest -> reads and
        //    caches)
        let loaded = get_cached_static_file(&css_file, false)
            .expect("main.css should be loaded via manifest");
        assert_eq!(&*loaded.bytes, &css_content[..]);
        assert_eq!(loaded.mime_type, "text/css; charset=utf-8");

        // 5. Subsequent request (hits RAM cache FIRST)
        let ram_hit =
            get_cached_static_file(&css_file, false).expect("main.css should hit RAM cache");
        assert_eq!(ram_hit.etag, loaded.etag);

        // 6. Layout source files (.tsx, .jsx, .kt, .kts, .swift, .dart) must never be treated as
        // static files, even after clear_static_cache() when STATIC_MANIFEST is None.
        clear_static_cache();
        for ext in ["tsx", "jsx", "kt", "kts", "swift", "dart"] {
            let src_file = temp_dir.join(format!("index.{ext}"));
            std::fs::write(&src_file, b"export default function App() { return null; }").unwrap();
            assert!(!is_known_static_file(&src_file));
            assert!(get_cached_static_file(&src_file, true).is_none());
            assert!(reload_static_file(&src_file, true).is_none());
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
