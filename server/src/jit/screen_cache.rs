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

//! The screen cache, route file index, preloading and invalidation.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutSourceType {
    Dart,
    Kotlin,
    Markdown,
    Swift,
    Tsx,
}

#[derive(Clone)]
pub struct CachedScreenEntry {
    pub route: String,
    pub layout_response: Arc<LayoutResponse>,
    pub source_type: LayoutSourceType,
    pub precomputed_artifacts: Option<Arc<aether_web_ssr::CanonicalLayoutArtifacts>>,
    pub diagnostics: Arc<[serde_json::Value]>,
    pub compiled_profile: Option<CompilerProfile>,
    pub source_hash: u64,
    pub compiled_at: Option<std::time::Instant>,
}

pub(crate) fn is_path_writable(path: &Path) -> bool {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.permissions().readonly() {
            return false;
        }
    }
    let mut cur = path.parent();
    while let Some(p) = cur {
        if let Ok(meta) = std::fs::metadata(p) {
            return !meta.permissions().readonly();
        }
        cur = p.parent();
    }
    true
}

pub fn is_screen_cache_fresh_for_diagnostics(
    state: &ServerState,
    target: &str,
    requested_profile: CompilerProfile,
    is_force: bool,
) -> bool {
    let (clean_stem, canonical_route) = crate::diagnostics::normalize_route_and_stem(target);
    let entry_opt = SCREEN_CACHE.read().ok().and_then(|guard| {
        guard.as_ref().and_then(|map| {
            map.get(&clean_stem)
                .or_else(|| map.get(&canonical_route))
                .or_else(|| map.get(target))
                .cloned()
        })
    });
    let Some(entry) = entry_opt else {
        return false;
    };
    let app_cfg = crate::config::get_cached_app_config();
    let default_profile = app_cfg.get_compiler_profile();
    let profile_matches = match entry.compiled_profile {
        Some(p) => p == requested_profile,
        None => requested_profile == default_profile,
    };
    if !profile_matches {
        return false;
    }
    if entry.source_hash == 0 {
        return !is_force && !entry.diagnostics.is_empty();
    }
    if !is_force {
        return true;
    }
    let src_root = state.project_root.join(&state.config.routing.src_dir);
    let (target_file_path, _, _) =
        resolve_target_route_file(state, &src_root, &clean_stem, &canonical_route);
    let current_hash = std::fs::read(&target_file_path)
        .ok()
        .map(|bytes| aether_common::fnv1a_64(&bytes))
        .or_else(|| {
            state.file_cache.read().ok().and_then(|cache| {
                cache.get(&target_file_path).map(|e| aether_common::fnv1a_64(e.content.as_bytes()))
            })
        })
        .unwrap_or(0);
    current_hash != 0 && current_hash == entry.source_hash
}

pub static SCREEN_CACHE: std::sync::RwLock<Option<HashMap<String, Arc<CachedScreenEntry>>>> =
    std::sync::RwLock::new(None);
pub static IN_MEMORY_CSS_CACHE: std::sync::RwLock<Option<HashMap<String, String>>> =
    std::sync::RwLock::new(None);

#[derive(Clone, Debug)]
pub struct RouteFileMatch {
    pub target_file_path: PathBuf,
    pub resolved_extension: &'static str,
}

pub static ROUTE_FILE_INDEX: std::sync::RwLock<Option<HashMap<String, RouteFileMatch>>> =
    std::sync::RwLock::new(None);

/// Returns `true` if `route` resolves to a valid trust key backed by a `.md`
/// source file in [`ROUTE_FILE_INDEX`] or a cached [`LayoutSourceType::Markdown`]
/// entry in [`SCREEN_CACHE`].
pub fn is_markdown_route(route: &str) -> bool {
    let Some(key) = aether_common::route::route_trust_key(route) else {
        return false;
    };
    let clean_stem = key.trim_start_matches('/');
    let with_slash = format!("/{clean_stem}");
    if let Ok(guard) = ROUTE_FILE_INDEX.read() {
        if let Some(ref index) = *guard {
            if let Some(hit) = index.get(clean_stem).or_else(|| index.get(&with_slash)) {
                if hit.resolved_extension == "md" {
                    return true;
                }
            }
        }
    }
    if let Ok(guard) = SCREEN_CACHE.read() {
        if let Some(ref map) = *guard {
            if let Some(entry) = map.get(clean_stem).or_else(|| map.get(&with_slash)) {
                if matches!(entry.source_type, LayoutSourceType::Markdown) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn resolve_target_route_file(
    state: &ServerState,
    src_root: &Path,
    rel_stem: &str,
    clean_route: &str,
) -> (PathBuf, &'static str, f64) {
    let t0 = std::time::Instant::now();
    if crate::handlers::sanitize_relative_path(rel_stem).is_none()
        || crate::handlers::sanitize_relative_path(clean_route).is_none()
    {
        return (src_root.join("__invalid_route__"), "tsx", 0.0);
    }
    // 1. In-memory fast path from ROUTE_FILE_INDEX (zero disk/stat syscalls)
    if let Ok(guard) = ROUTE_FILE_INDEX.read() {
        if let Some(ref index) = *guard {
            if let Some(hit) = index.get(rel_stem).or_else(|| index.get(clean_route)) {
                return (hit.target_file_path.clone(), hit.resolved_extension, 0.0);
            }
        }
    }

    // 2. Deterministic route mapping (zero speculative disk probing)
    let app_cfg = crate::config::get_cached_app_config();
    let md_mount_match = crate::handlers::resolve_markdown_mount_file(
        &app_cfg,
        &state.project_root,
        src_root,
        rel_stem,
    );

    let (target_file_path, resolved_extension) = if let Some((abs_md_path, _, _)) = md_mount_match {
        (abs_md_path, "md")
    } else if clean_route.ends_with(".kt") || rel_stem.ends_with(".kt") {
        (src_root.join(format!("{}.kt", rel_stem.trim_end_matches(".kt"))), "kt")
    } else if clean_route.ends_with(".swift") || rel_stem.ends_with(".swift") {
        (src_root.join(format!("{}.swift", rel_stem.trim_end_matches(".swift"))), "swift")
    } else if clean_route.ends_with(".dart") || rel_stem.ends_with(".dart") {
        (src_root.join(format!("{}.dart", rel_stem.trim_end_matches(".dart"))), "dart")
    } else {
        let tsx_path = src_root.join(format!("{}.tsx", rel_stem.trim_end_matches(".tsx")));
        let md_path = src_root.join(format!("{}.md", rel_stem.trim_end_matches(".md")));
        let kt_path = src_root.join(format!("{}.kt", rel_stem.trim_end_matches(".kt")));
        let swift_path = src_root.join(format!("{}.swift", rel_stem.trim_end_matches(".swift")));
        let dart_path = src_root.join(format!("{}.dart", rel_stem.trim_end_matches(".dart")));
        if tsx_path.exists() {
            (tsx_path, "tsx")
        } else if md_path.exists() {
            (md_path, "md")
        } else if kt_path.exists() {
            (kt_path, "kt")
        } else if swift_path.exists() {
            (swift_path, "swift")
        } else if dart_path.exists() {
            (dart_path, "dart")
        } else if let Some(a2ui_path) = super::a2ui::find_a2ui_source(src_root, rel_stem) {
            (a2ui_path, super::a2ui::A2UI_EXTENSION_TAG)
        } else if let Some(path) = super::aot_route::find_aot_route_source(src_root, rel_stem) {
            (path, super::aot_route::AOT_ROUTE_TAG)
        } else {
            (tsx_path, "tsx")
        }
    };

    let disk_io_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let match_entry =
        RouteFileMatch { target_file_path: target_file_path.clone(), resolved_extension };
    if let Ok(mut guard) = ROUTE_FILE_INDEX.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(rel_stem.to_string(), match_entry.clone());
        map.insert(clean_route.to_string(), match_entry.clone());
        map.insert(format!("/{}", rel_stem.trim_start_matches('/')), match_entry);
    }

    (target_file_path, resolved_extension, disk_io_ms)
}

pub fn scan_and_index_src_routes(state: &ServerState) {
    let src_root = state.project_root.join(&state.config.routing.src_dir);
    if !src_root.exists() {
        return;
    }
    let mut index = HashMap::new();
    let mut files_map = HashMap::new();

    fn scan_dir_recursive(
        dir: &Path,
        src_root: &Path,
        index: &mut HashMap<String, RouteFileMatch>,
        files_map: &mut HashMap<PathBuf, crate::state::FileCacheEntry>,
    ) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    let dir_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if !dir_name.starts_with('.')
                        && dir_name != "node_modules"
                        && dir_name != "dist"
                    {
                        scan_dir_recursive(&p, src_root, index, files_map);
                    }
                } else if p.is_file() {
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                    let resolved_ext = match ext {
                        _ if super::a2ui::is_a2ui_path(&p) => super::a2ui::A2UI_EXTENSION_TAG,
                        _ if super::aot_route::is_aot_route_path(&p) => {
                            super::aot_route::AOT_ROUTE_TAG
                        }
                        "tsx" | "jsx" => "tsx",
                        "kt" | "kts" => "kt",
                        "swift" => "swift",
                        "dart" => "dart",
                        "md" => "md",
                        _ => {
                            if ext == "ts"
                                || ext == "js"
                                || ext == "json"
                                || ext == "css"
                                || ext == "html"
                            {
                                if let Ok(content) = std::fs::read_to_string(&p) {
                                    let mtime = p
                                        .metadata()
                                        .and_then(|m| m.modified())
                                        .unwrap_or(std::time::SystemTime::now());
                                    files_map.insert(
                                        p.clone(),
                                        crate::state::FileCacheEntry { content, modified: mtime },
                                    );
                                }
                            }
                            continue;
                        }
                    };
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        let mtime = p
                            .metadata()
                            .and_then(|m| m.modified())
                            .unwrap_or(std::time::SystemTime::now());
                        files_map.insert(
                            p.clone(),
                            crate::state::FileCacheEntry { content, modified: mtime },
                        );
                    }
                    if let Ok(rel) = p.strip_prefix(src_root) {
                        let rel_str = rel.to_string_lossy().replace('\\', "/");
                        let mut stem = super::aot_route::strip_aot_route_extension(
                            aether_a2ui_compiler::strip_a2ui_extension(&rel_str),
                        )
                        .to_string();
                        for e in &[".tsx", ".jsx", ".kt", ".kts", ".swift", ".dart", ".md"] {
                            if let Some(stripped) = stem.strip_suffix(e) {
                                stem = stripped.to_string();
                            }
                        }
                        let clean_stem = stem.trim_start_matches('/');
                        let match_entry = RouteFileMatch {
                            target_file_path: p.clone(),
                            resolved_extension: resolved_ext,
                        };
                        index.insert(clean_stem.to_string(), match_entry.clone());
                        index.insert(format!("/{}", clean_stem), match_entry.clone());
                        if clean_stem == "index" {
                            index.insert("".to_string(), match_entry.clone());
                            index.insert("/".to_string(), match_entry.clone());
                        } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
                            index.insert(dir_stem.to_string(), match_entry.clone());
                            index.insert(format!("/{}", dir_stem), match_entry.clone());
                        }
                    }
                }
            }
        }
    }

    scan_dir_recursive(&src_root, &src_root, &mut index, &mut files_map);

    if let Ok(mut fc) = state.file_cache.write() {
        fc.extend(files_map);
    }

    if let Ok(mut guard) = ROUTE_FILE_INDEX.write() {
        *guard = Some(index);
    }
    crate::jit::web::reload_web_head_config_cache();
}

pub fn preload_all_layouts(state: &ServerState) {
    scan_and_index_src_routes(state);
    let start_time = std::time::Instant::now();
    let mut screen_cache = HashMap::new();
    let mut css_map = HashMap::new();

    let paths = crate::config::server_paths();
    let mut dist_dirs = Vec::new();
    let pub_path = std::path::PathBuf::from(&state.config.routing.dist_dir);
    let canonical_pub =
        if pub_path.is_absolute() { pub_path } else { state.project_root.join(&pub_path) };
    if canonical_pub.exists() {
        dist_dirs.push(canonical_pub);
    } else if paths.dist_dir.exists() {
        dist_dirs.push(paths.dist_dir.clone());
    }

    // 1. Register compiled repository bundles in HostResolver and find primary web/latest bundle
    let mut primary_bundle: Option<repository_bundle_rust_proto::ProtoRepositoryBundle> = None;
    let mut primary_bundle_path: Option<PathBuf> = None;
    for dist_dir in &dist_dirs {
        let bundles_dir = dist_dir.join("_aether/bundles");
        if bundles_dir.exists() && bundles_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&bundles_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() && path.extension().map_or(false, |ext| ext == "pb") {
                        if let Ok(bytes) = std::fs::read(&path) {
                            if let Ok(bundle) =
                                repository_bundle_rust_proto::ProtoRepositoryBundle::parse(&bytes)
                            {
                                let fname = path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_string();
                                if !fname.starts_with("bundle.android.")
                                    && !fname.starts_with("bundle.ios.")
                                    && !fname.starts_with("bundle.macos.")
                                    && !fname.starts_with("bundle.flutter.")
                                {
                                    state.resolver.register_bundle(bundle.clone());
                                    aether_log!(
                                        "   📦 [HostResolver] Registered bundle '{}' from disk.",
                                        fname
                                    );
                                }
                                if fname == "bundle.global.latest.pb" {
                                    primary_bundle = Some(bundle);
                                    primary_bundle_path = Some(path.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Preload the latest aether.<hash>.css and web runtime bundle into RAM
    let (latest_hash_opt, _) = crate::jit::engine::resolve_styles_metadata();
    if let Some(ref latest_hash) = latest_hash_opt {
        if let Some(css_content) = get_or_load_css_by_hash(state, latest_hash) {
            css_map.insert(latest_hash.clone(), css_content.clone());
            css_map.insert("latest".to_string(), css_content.clone());
            css_map.insert(format!("aether.{}.css", latest_hash), css_content.clone());
            css_map.insert("aether.latest.css".to_string(), css_content);
            aether_log!(
                "   🎨 [Layout Preloader] Preloaded global stylesheet 'aether.{}.css' into RAM.",
                latest_hash
            );
        }
    }

    let (live_runtime_js, live_runtime_hash) = crate::jit::web::get_live_aetherux_runtime(
        &state.project_root,
        &state.config.routing.dist_dir,
        &state.runtime_cache,
    );
    aether_log!(
        "   ⚡ [Layout Preloader] Pre-warmed web client runtime bundle (hash: {}, size: {} bytes).",
        live_runtime_hash,
        live_runtime_js.len()
    );

    // 3. Unpack layouts directly from primary bundle into SCREEN_CACHE (zero disk traversal)
    if let Some(bundle) = primary_bundle {
        let has_web_layouts = !bundle.web_layouts().is_empty();
        let app_cfg = crate::config::get_cached_app_config();
        let default_profile = app_cfg.get_compiler_profile();
        for (screen_id, template) in bundle.layouts() {
            let screen_id_str = screen_id.to_string();
            let clean_stem = screen_id_str.trim_start_matches('/');
            let is_md = is_markdown_route(clean_stem)
                || aether_common::route::is_markdown_mount_route(
                    clean_stem,
                    &app_cfg.markdown_mounts,
                    &app_cfg.base_path,
                );
            let source_type = if is_md {
                LayoutSourceType::Markdown
            } else if clean_stem.contains("compose") || clean_stem.ends_with(".kt") {
                LayoutSourceType::Kotlin
            } else if clean_stem.starts_with("swiftui/") || clean_stem.ends_with(".swift") {
                LayoutSourceType::Swift
            } else if clean_stem.starts_with("flutter/") || clean_stem.ends_with(".dart") {
                LayoutSourceType::Dart
            } else {
                LayoutSourceType::Tsx
            };

            let mut resp = LayoutResponse::new();
            resp.set_lfh(template.lfh().to_string());
            resp.set_visual_tree(template.visual_tree().to_vec());
            let style_h = if !template.style_hash().is_empty() {
                template.style_hash().to_string()
            } else {
                latest_hash_opt.clone().unwrap_or_default()
            };
            resp.set_styles_hash(&style_h);

            let companion_diagnostics: Arc<[serde_json::Value]> = if state.mode == "development" {
                crate::diagnostics::read_companion_diagnostics_from_dist(&dist_dirs, clean_stem)
                    .unwrap_or_default()
            } else {
                Arc::default()
            };

            let is_route_trusted = is_md || app_cfg.is_route_trusted(clean_stem);
            let precomputed_artifacts = if has_web_layouts {
                if let Some(web_tmpl) = bundle
                    .web_layouts()
                    .get(screen_id_str.as_str())
                    .or_else(|| bundle.web_layouts().get(clean_stem))
                {
                    let mut art =
                        aether_web_ssr::CanonicalLayoutArtifacts::from_proto_web_template_view(
                            web_tmpl,
                            Some(&format!("/{}", clean_stem)),
                        );
                    crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
                    crate::route_scripts::register(&art.route, &art.route_scripts);
                    Some(Arc::new(art))
                } else {
                    None
                }
            } else if !template.visual_tree().is_empty() {
                let global_style_url = if style_h.is_empty() {
                    "".to_string()
                } else {
                    format!("/_aether/styles/aether.{}.css", style_h)
                };
                if let Ok(mut art) =
                    aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
                        template.visual_tree(),
                        &format!("/{}", clean_stem),
                        &global_style_url,
                        &style_h,
                        "{}",
                        state.mode == "development",
                        &*state.atomic_registry.read().unwrap(),
                        is_route_trusted,
                    )
                {
                    crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
                    crate::route_scripts::register(&art.route, &art.route_scripts);
                    Some(Arc::new(art))
                } else {
                    None
                }
            } else {
                None
            };

            let entry = Arc::new(CachedScreenEntry {
                route: format!("/{}", clean_stem),
                layout_response: Arc::new(resp),
                source_type,
                precomputed_artifacts,
                diagnostics: companion_diagnostics,
                compiled_profile: Some(default_profile),
                source_hash: 0,
                compiled_at: None,
            });

            screen_cache.insert(clean_stem.to_string(), entry.clone());
            screen_cache.insert(format!("/{}", clean_stem), entry.clone());

            if clean_stem == "index" {
                screen_cache.insert("".to_string(), entry.clone());
                screen_cache.insert("/".to_string(), entry.clone());
            } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
                screen_cache.insert(dir_stem.to_string(), entry.clone());
                screen_cache.insert(format!("/{}", dir_stem), entry.clone());
            }
        }

        for (screen_id, web_tmpl) in bundle.web_layouts() {
            let screen_id_str = screen_id.to_string();
            let clean_stem = screen_id_str.trim_start_matches('/');
            if !screen_cache.contains_key(clean_stem) {
                let is_md = is_markdown_route(clean_stem)
                    || aether_common::route::is_markdown_mount_route(
                        clean_stem,
                        &app_cfg.markdown_mounts,
                        &app_cfg.base_path,
                    );
                let companion_diagnostics: Arc<[serde_json::Value]> = if state.mode == "development"
                {
                    crate::diagnostics::read_companion_diagnostics_from_dist(&dist_dirs, clean_stem)
                        .unwrap_or_default()
                } else {
                    Arc::default()
                };
                let is_route_trusted = is_md || app_cfg.is_route_trusted(clean_stem);
                let mut art =
                    aether_web_ssr::CanonicalLayoutArtifacts::from_proto_web_template_view(
                        web_tmpl,
                        Some(&format!("/{}", clean_stem)),
                    );
                crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
                crate::route_scripts::register(&art.route, &art.route_scripts);
                let artifacts = Arc::new(art);
                let mut resp = LayoutResponse::new();
                resp.set_lfh(web_tmpl.lfh().to_string());
                resp.set_styles_hash(web_tmpl.style_hash().to_string());

                let entry = Arc::new(CachedScreenEntry {
                    route: format!("/{}", clean_stem),
                    layout_response: Arc::new(resp),
                    source_type: if is_md {
                        LayoutSourceType::Markdown
                    } else {
                        LayoutSourceType::Tsx
                    },
                    precomputed_artifacts: Some(artifacts),
                    diagnostics: companion_diagnostics,
                    compiled_profile: Some(default_profile),
                    source_hash: 0,
                    compiled_at: None,
                });

                screen_cache.insert(clean_stem.to_string(), entry.clone());
                screen_cache.insert(format!("/{}", clean_stem), entry.clone());

                if clean_stem == "index" {
                    screen_cache.insert("".to_string(), entry.clone());
                    screen_cache.insert("/".to_string(), entry.clone());
                } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
                    screen_cache.insert(dir_stem.to_string(), entry.clone());
                    screen_cache.insert(format!("/{}", dir_stem), entry.clone());
                }
            }
        }
    }

    let count = screen_cache.len();
    if let Ok(mut guard) = SCREEN_CACHE.write() {
        *guard = Some(screen_cache);
    }
    if let Ok(mut guard) = IN_MEMORY_CSS_CACHE.write() {
        if let Some(ref mut existing) = *guard {
            for (k, v) in css_map {
                existing.insert(k, v);
            }
        } else {
            *guard = Some(css_map);
        }
    }

    // Synchronously initialize static manifest for instant O(1) file presence gating (< 0.5 ms)
    let mut all_static_dirs = dist_dirs.clone();
    let studio_dist = state.project_root.join("server/studio/dist");
    if studio_dist.exists() && !all_static_dirs.contains(&studio_dist) {
        all_static_dirs.push(studio_dist);
    }
    let studio_root = state.project_root.join("server/studio");
    if studio_root.exists() && !all_static_dirs.contains(&studio_root) {
        all_static_dirs.push(studio_root);
    }
    crate::static_cache::init_static_manifest(&all_static_dirs);
    crate::jit::web::warm_web_metadata_caches();
    let _ = crate::jit::engine::resolve_offline_bundle_url();

    // Asynchronously pre-warm static assets into memory cache in the background (non-blocking
    // server boot)
    crate::static_cache::preload_static_cache_async(all_static_dirs);

    aether_log!("🚀 [Layout Preloader] Preloaded {} layout routes into SCREEN_CACHE in memory in {:.2} ms (static cache warming async).", count, start_time.elapsed().as_secs_f64() * 1000.0);

    // A source edited since the bundle was built (say, while the server was
    // down) would otherwise be shadowed by the bundle's stale copy.
    if state.mode == "development" {
        let src_root = state.project_root.join(&state.config.routing.src_dir);
        let bundle_mtime =
            primary_bundle_path.and_then(|p| p.metadata().and_then(|m| m.modified()).ok());
        if sources_newer_than(newest_source_mtime(&src_root), bundle_mtime) {
            retire_bundle("sources are newer than the prebuilt bundle");
        }
    }
}

/// Development only: set once the app's sources differ from its prebuilt
/// bundle (an edit under `src/`, or sources newer than the bundle at
/// startup). From then on the bundle is not consulted, and every route
/// compiles from source (and is cached), so an edit to any file a route uses,
/// including components and styles, shows on the next request. The bundle
/// only warms the server until the first edit. Never set in production.
static BUNDLE_RETIRED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the prebuilt bundle has been retired (see [`BUNDLE_RETIRED`]).
pub fn is_bundle_retired() -> bool {
    BUNDLE_RETIRED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Retires the prebuilt bundle for the rest of this development session and
/// drops the layouts it seeded. Idempotent.
pub fn retire_bundle(reason: &str) {
    if !BUNDLE_RETIRED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        clear_screen_cache();
        aether_log!(
            "🔁 [Dev] Prebuilt bundle retired ({}): routes now compile from source.",
            reason
        );
    }
}

/// Whether sources last modified at `newest_source` postdate a bundle built
/// at `bundle`. Unknown times count as not newer.
pub(crate) fn sources_newer_than(
    newest_source: Option<std::time::SystemTime>,
    bundle: Option<std::time::SystemTime>,
) -> bool {
    matches!((newest_source, bundle), (Some(src), Some(built)) if src > built)
}

/// The newest modification time of any file under `src_root`, skipping the
/// directories the route index skips.
pub(crate) fn newest_source_mtime(src_root: &Path) -> Option<std::time::SystemTime> {
    let mut newest = None;
    let mut stack = vec![src_root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with('.') && name != "node_modules" && name != "dist" {
                    stack.push(path);
                }
            } else if let Ok(modified) = meta.modified() {
                newest = newest.max(Some(modified));
            }
        }
    }
    newest
}

/// The route stem (cache key) of a source path relative to `src/`: `swiftui/home.swift` ->
/// `swiftui/home`. Every route source extension must be stripped here, or editing that
/// kind of file leaves its compiled screen in `SCREEN_CACHE` (stale hot reload).
pub(crate) fn route_stem_for_source(rel_src: &str) -> String {
    let mut stem = super::aot_route::strip_aot_route_extension(
        aether_a2ui_compiler::strip_a2ui_extension(rel_src),
    )
    .to_string();
    for ext in &[
        ".tsx", ".ts", ".jsx", ".js", ".kt", ".kts", ".swift", ".dart", ".pb", ".json", ".html",
        ".md",
    ] {
        if let Some(stripped) = stem.strip_suffix(ext) {
            stem = stripped.to_string();
        }
    }
    stem.trim_start_matches('/').to_string()
}

pub fn invalidate_layout_cache_for_path(path: &Path, project_root: &Path, src_dir: &str) {
    if path.is_file() {
        crate::static_cache::reload_static_file(path, true);
    } else {
        crate::static_cache::invalidate_static_file(path);
    }
    let src_base = project_root.join(src_dir);
    // The watcher (development only) calls this for every change. A source
    // edit means the prebuilt bundle no longer matches `src/`.
    if path.starts_with(&src_base) {
        retire_bundle("source edited");
    }
    let rel = path.strip_prefix(&src_base).unwrap_or(path);
    let stem = route_stem_for_source(&rel.to_string_lossy());
    let clean_stem = stem.as_str();
    let mut route_keys = vec![clean_stem.to_string(), format!("/{}", clean_stem)];

    if clean_stem == "index" {
        route_keys.push("".to_string());
        route_keys.push("/".to_string());
    } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
        route_keys.push(dir_stem.to_string());
        route_keys.push(format!("/{}", dir_stem));
    }

    let app_cfg = crate::config::get_cached_app_config();
    if !app_cfg.markdown_mounts.is_empty() {
        let public_md_route =
            aether_common::route::resolve_mount_route(clean_stem, &app_cfg.markdown_mounts);
        let clean_pub = public_md_route.trim_start_matches('/');
        if !clean_pub.is_empty() && clean_pub != clean_stem {
            route_keys.push(clean_pub.to_string());
            route_keys.push(format!("/{}", clean_pub));
        }
    }

    if let Ok(mut guard) = SCREEN_CACHE.write() {
        if let Some(ref mut map) = *guard {
            for k in &route_keys {
                if map.remove(k).is_some() {
                    aether_log!(
                        "⚡ [Cache Invalidation] Evicted layout route '{}' from SCREEN_CACHE.",
                        k
                    );
                }
            }
        }
    }

    let dist_dirs = vec![
        app_cfg.base_dir.join(&app_cfg.dist),
        project_root.join("dist"),
        project_root.join("apps/aetherux/dist"),
        project_root.join(".cache/upb"),
    ];
    let extra_paths =
        vec![project_root.join(".cache/aether").join(format!("{}.diagnostics.json", clean_stem))];
    crate::diagnostics::cleanup_stale_diagnostics_async(
        dist_dirs,
        clean_stem.to_string(),
        extra_paths,
    );

    if let Ok(mut guard) = ROUTE_FILE_INDEX.write() {
        if let Some(ref mut map) = *guard {
            for k in &route_keys {
                map.remove(k);
            }
            if path.exists() && path.is_file() {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                let resolved_ext = match ext {
                    _ if super::a2ui::is_a2ui_path(path) => super::a2ui::A2UI_EXTENSION_TAG,
                    _ if super::aot_route::is_aot_route_path(path) => {
                        super::aot_route::AOT_ROUTE_TAG
                    }
                    "tsx" | "jsx" => "tsx",
                    "kt" | "kts" => "kt",
                    "swift" => "swift",
                    "dart" => "dart",
                    "html" => "html",
                    "md" => "md",
                    _ => "",
                };
                if !resolved_ext.is_empty() {
                    let match_entry = RouteFileMatch {
                        target_file_path: path.to_path_buf(),
                        resolved_extension: resolved_ext,
                    };
                    for k in &route_keys {
                        map.insert(k.clone(), match_entry.clone());
                    }
                }
            }
        }
    }
}

pub fn clear_screen_cache() {
    if let Ok(mut guard) = SCREEN_CACHE.write() {
        *guard = None;
        aether_log!("⚡ [Cache Invalidation] Cleared entire SCREEN_CACHE in memory.");
    }
}

static DOCS_MANIFEST_CACHE: std::sync::RwLock<
    Option<std::sync::Arc<aether_md_compiler::DocsManifest>>,
> = std::sync::RwLock::new(None);

pub fn get_cached_docs_manifest(
    state: &ServerState,
) -> Option<std::sync::Arc<aether_md_compiler::DocsManifest>> {
    if let Ok(guard) = DOCS_MANIFEST_CACHE.read() {
        if let Some(ref m) = *guard {
            return Some(m.clone());
        }
    }

    let dist_dir = crate::handlers::get_dist_dir(state);
    let app_cfg = crate::config::get_cached_app_config();
    let mount_clean = app_cfg
        .markdown_mounts
        .first()
        .and_then(|m| m.get("route").and_then(|r| r.as_str()))
        .unwrap_or("/docs")
        .trim_matches('/');
    let primary_path = if mount_clean.is_empty() {
        dist_dir.join("manifest.json")
    } else {
        dist_dir.join(mount_clean).join("manifest.json")
    };
    let manifest_path = if primary_path.exists() {
        primary_path
    } else {
        dist_dir.join("_aether/docs/manifest.json")
    };
    if manifest_path.exists() {
        if let Ok(content) = std::fs::read_to_string(&manifest_path) {
            if let Ok(manifest) = serde_json::from_str::<aether_md_compiler::DocsManifest>(&content)
            {
                let arc = std::sync::Arc::new(manifest);
                if let Ok(mut guard) = DOCS_MANIFEST_CACHE.write() {
                    *guard = Some(arc.clone());
                }
                return Some(arc);
            }
        }
    }
    None
}

pub fn invalidate_docs_manifest_cache() {
    if let Ok(mut guard) = DOCS_MANIFEST_CACHE.write() {
        *guard = None;
    }
}

pub fn get_or_load_css_by_hash(_state: &ServerState, css_hash: &str) -> Option<String> {
    if css_hash.is_empty() {
        return None;
    }
    if let Ok(guard) = IN_MEMORY_CSS_CACHE.read() {
        if let Some(ref map) = *guard {
            if let Some(content) = map.get(css_hash) {
                return Some(content.clone());
            }
        }
    }
    None
}

#[cfg(test)]
mod route_stem_tests {
    use super::route_stem_for_source;

    #[test]
    fn strips_every_route_source_extension() {
        for (src, want) in [
            ("index.tsx", "index"),
            ("compose/home.kt", "compose/home"),
            ("compose/home.kts", "compose/home"),
            ("swiftui/home.swift", "swiftui/home"),
            ("flutter/home.dart", "flutter/home"),
            ("docs/intro.md", "docs/intro"),
            ("/a2ui/card.a2ui.json", "a2ui/card"),
            ("a2ui/feed.a2ui.jsonl", "a2ui/feed"),
        ] {
            assert_eq!(route_stem_for_source(src), want, "{src}");
        }
    }
}
