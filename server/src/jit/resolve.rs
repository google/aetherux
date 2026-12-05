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

//! `resolve_layout_three_tier`: memory, disk and compile tiers.

use super::*;

/// Why [`resolve_layout_three_tier`] produced no layout. `diagnostics` is
/// what the compiler reported when the failure was a compile failure, so the
/// development error page shows the findings of the compile that failed
/// instead of running a second one; empty for every other failure, whose
/// whole story is `message`.
#[derive(Debug)]
pub struct LayoutError {
    pub message: String,
    pub diagnostics: Vec<aether_web_ssr::AetherDiagnostic>,
}

impl From<String> for LayoutError {
    fn from(message: String) -> Self {
        Self { message, diagnostics: Vec::new() }
    }
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Whether routes may be compiled on demand: always in development, in production only when
/// the app enables production JIT.
pub fn is_jit_allowed(state: &ServerState) -> bool {
    if state.mode == "development" {
        return true;
    }

    crate::config::get_app_compiler_config().enable_production_jit
}

/// What `resolve_layout_three_tier` returns: the response, its source type, tier (1 memory,
/// 2 disk, 3 compile), sub-tier label, compile and transcode microseconds, I/O microseconds and
/// the bytes LFH deduplication stripped.
pub type ResolvedLayout =
    (LayoutResponse, LayoutSourceType, u8, Option<String>, u64, u64, u64, usize);

pub fn resolve_layout_three_tier(
    state: &ServerState,
    route: &str,
    client_cached_lfh: Option<&str>,
    live_user_data_json: &str,
    active_studies: &[ActiveStudy],
    client_bundle_id: Option<&str>,
    target_bundle_id: Option<&str>,
    force_recompile: bool,
    profile_override: Option<CompilerProfile>,
) -> Result<ResolvedLayout, LayoutError> {
    resolve_layout_three_tier_with_request(
        state,
        route,
        client_cached_lfh,
        live_user_data_json,
        active_studies,
        client_bundle_id,
        target_bundle_id,
        force_recompile,
        profile_override,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_layout_three_tier_with_request(
    state: &ServerState,
    route: &str,
    client_cached_lfh: Option<&str>,
    live_user_data_json: &str,
    active_studies: &[ActiveStudy],
    client_bundle_id: Option<&str>,
    target_bundle_id: Option<&str>,
    force_recompile: bool,
    profile_override: Option<CompilerProfile>,
    request_parts: Option<&crate::RequestParts>,
) -> Result<ResolvedLayout, LayoutError> {
    let route = crate::config::strip_base_path(route);
    let raw_route = route.trim_start_matches('/');
    let mut raw_stem = raw_route;
    let mut changed = true;
    while changed {
        changed = false;
        let route_exts = aether_native_view_registry::route_extensions().iter().map(|(e, _)| *e);
        for ext in
            [".html", ".tsx", ".kt", ".swift", ".dart", ".md", ".kts", ".a2ui.json", ".a2ui.jsonl"]
                .into_iter()
                .chain(route_exts)
        {
            if let Some(stripped) = raw_stem.strip_suffix(ext) {
                raw_stem = stripped;
                changed = true;
            }
        }
    }
    let clean_route = if raw_stem.is_empty() {
        let def = crate::config::get_default_route();
        if def == "/" || def.is_empty() {
            "/index".to_string()
        } else {
            def
        }
    } else {
        format!("/{}", raw_stem)
    };
    if let Some(ref provider) = state.layout_provider {
        let default_req;
        let req_parts = match request_parts {
            Some(parts) => parts,
            None => {
                default_req =
                    crate::RequestParts { route: clean_route.clone(), ..Default::default() };
                &default_req
            }
        };
        if let Some(provided) = provider.layout(&clean_route, req_parts) {
            let lfh = if provided.cache_key.is_empty() {
                aether_common::lfh(&provided.screen_bytes)
            } else {
                format!(
                    "{}_{}",
                    aether_common::lfh(&provided.screen_bytes),
                    aether_common::hash62_64(provided.cache_key.as_bytes())
                )
            };
            let mut initial_state = serde_json::Map::new();
            let _ = aether_web_ssr::with_zero_copy_screen_view(&provided.screen_bytes, |screen| {
                for (k, v) in screen.initial_state() {
                    if let Ok(key) = k.to_str() {
                        initial_state.insert(
                            key.to_string(),
                            aether_literal_json::literal_value_to_json(&v),
                        );
                    }
                }
                Ok(())
            });
            let state_bytes = serde_json::to_vec(&serde_json::Value::Object(initial_state))
                .unwrap_or_else(|_| b"{}".to_vec());
            let (latest_hash_opt, _) = crate::jit::engine::resolve_styles_metadata();
            let mut resp = LayoutResponse::new();
            resp.set_lfh(lfh);
            resp.set_styles_hash(latest_hash_opt.unwrap_or_default());
            resp.set_dynamic_state(&state_bytes);
            resp.set_visual_tree(&provided.screen_bytes);
            let stripped_delta =
                apply_lfh_deduplication_and_indexing(&mut resp, route, client_cached_lfh, state);
            let app_cfg = crate::config::get_cached_app_config();
            let sub_tier_label = if provided.provenance
                == crate::script_provenance::ScriptProvenance::CheckedInSource
                && crate::script_provenance::can_execute_script_on_server(
                    &state.mode,
                    provided.provenance,
                    provided.source_path.as_deref(),
                    &app_cfg,
                )
                .is_ok()
            {
                "LayoutProviderCheckedIn"
            } else {
                "LayoutProvider"
            };
            return Ok((
                resp,
                LayoutSourceType::Tsx,
                1,
                Some(sub_tier_label.to_string()),
                0,
                0,
                0,
                stripped_delta,
            ));
        }
    }
    let rel_stem = clean_route.trim_start_matches('/');
    let app_cfg = crate::config::get_cached_app_config();
    let default_profile = app_cfg.get_compiler_profile();
    let requested_profile = profile_override.unwrap_or(default_profile);
    let explicit_force = force_recompile;
    if !explicit_force {
        if let Ok(guard) = SCREEN_CACHE.read() {
            if let Some(ref map) = *guard {
                if let Some(entry) =
                    map.get(rel_stem).or_else(|| map.get(route)).or_else(|| map.get(&clean_route))
                {
                    let profile_matches = match entry.compiled_profile {
                        Some(p) => p == requested_profile,
                        None => requested_profile == default_profile,
                    };
                    if profile_matches {
                        let mut stripped_layout_response = (*entry.layout_response).clone();
                        let stripped_delta = apply_lfh_deduplication_and_indexing(
                            &mut stripped_layout_response,
                            route,
                            client_cached_lfh,
                            state,
                        );
                        return Ok((
                            stripped_layout_response,
                            entry.source_type,
                            1,
                            None,
                            0,
                            0,
                            0,
                            stripped_delta,
                        ));
                    }
                }
            }
        }
        // In development, once a source has changed the bundle is retired
        // and routes compile from source instead.
        if requested_profile == default_profile && !is_bundle_retired() {
            match state.resolver.resolve_layout(
                route,
                client_cached_lfh,
                live_user_data_json,
                active_studies,
                client_bundle_id,
                target_bundle_id,
            ) {
                Ok(resp) => {
                    let source_type = if is_markdown_route(rel_stem)
                        || aether_common::route::is_markdown_mount_route(
                            rel_stem,
                            &app_cfg.markdown_mounts,
                            &app_cfg.base_path,
                        ) {
                        LayoutSourceType::Markdown
                    } else if route.ends_with(".kt") || route.contains("compose") {
                        LayoutSourceType::Kotlin
                    } else if route.ends_with(".swift")
                        || route.starts_with("/swiftui/")
                        || rel_stem.starts_with("swiftui/")
                    {
                        LayoutSourceType::Swift
                    } else if route.ends_with(".dart")
                        || route.starts_with("/flutter/")
                        || rel_stem.starts_with("flutter/")
                    {
                        LayoutSourceType::Dart
                    } else {
                        LayoutSourceType::Tsx
                    };
                    return Ok((resp, source_type, 1, None, 0, 0, 0, 0));
                }
                Err(_) => {}
            }
        }
    }
    let force_recompile = explicit_force || requested_profile != default_profile;

    let src_root = state.project_root.join(&state.config.routing.src_dir);
    let (target_file_path, resolved_extension, disk_check_io_ms) =
        resolve_target_route_file(state, &src_root, rel_stem, &clean_route);

    let resolved_rel_stem = target_file_path
        .strip_prefix(&src_root)
        .ok()
        .map(|rel| {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if aether_a2ui_compiler::is_a2ui_source(&rel) {
                aether_a2ui_compiler::strip_a2ui_extension(&rel).to_string()
            } else if super::aot_route::is_aot_route_path(std::path::Path::new(&rel)) {
                super::aot_route::strip_aot_route_extension(&rel).to_string()
            } else {
                std::path::Path::new(&rel).with_extension("").to_string_lossy().into_owned()
            }
        })
        .map(|s| s.trim_start_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| rel_stem.trim_start_matches('/').to_string());

    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    let cache_pb_path = dist_root.join(format!("{}.pb", resolved_rel_stem));
    let mut use_disk_cache = false;
    if !force_recompile && cache_pb_path.exists() {
        let source_mtime = target_file_path.metadata().and_then(|m| m.modified()).ok();
        let cache_mtime = cache_pb_path.metadata().and_then(|m| m.modified()).ok();
        let source_is_newer = matches!(
            (source_mtime, cache_mtime),
            (Some(src_t), Some(cache_t)) if src_t > cache_t
        );
        if !source_is_newer {
            use_disk_cache = true;
        }
    }

    if force_recompile {
        aether_log!("⚡ [Three-Tier Resolver] Force Recompile requested! Bypassing memory and disk caches for: {}", route);
    }

    if use_disk_cache {
        if let Some(resolved) = resolve_tier2_disk(
            state,
            route,
            &clean_route,
            rel_stem,
            client_cached_lfh,
            &cache_pb_path,
            &resolved_extension,
            requested_profile,
            disk_check_io_ms,
        ) {
            return resolved;
        }
    }

    if !is_jit_allowed(state) {
        return Err(format!(
            "JIT compilation is disabled in production mode. Precompiled layout not found in cache for route: '{}'",
            clean_route
        )
        .into());
    }

    aether_log!("🔨 [Three-Tier Resolver] Tier 3 Fallback (Live JIT Compile) for: {}", clean_route);

    let start_read = std::time::Instant::now();
    let source_code = state
        .file_cache
        .read()
        .ok()
        .and_then(|cache| cache.get(&target_file_path).map(|e| e.content.clone()))
        .or_else(|| {
            if let Ok(content) = std::fs::read_to_string(&target_file_path) {
                let mtime = target_file_path
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::now());
                if let Ok(mut fc) = state.file_cache.write() {
                    fc.insert(
                        target_file_path.clone(),
                        crate::state::FileCacheEntry { content: content.clone(), modified: mtime },
                    );
                }
                Some(content)
            } else {
                None
            }
        })
        .ok_or_else(|| format!("Route target not found: '{}'", clean_route))?;
    let initial_read_us = start_read.elapsed().as_micros() as u64;
    let source_hash = aether_common::fnv1a_64(source_code.as_bytes());

    let resolver = HybridFileResolver {
        layouts_root: src_root.clone(),
        active_file_path: target_file_path.clone(),
        active_file_content: source_code.clone(),
        io_time_us: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
        file_cache: state.file_cache.clone(),
    };

    if resolved_extension == "md" {
        return compile_markdown_route(
            state,
            route,
            &target_file_path,
            &source_code,
            disk_check_io_ms,
            initial_read_us,
        );
    }

    if resolved_extension == super::a2ui::A2UI_EXTENSION_TAG {
        return super::a2ui::compile_a2ui_route(
            &clean_route,
            &target_file_path,
            &source_code,
            disk_check_io_ms,
            initial_read_us,
        );
    }

    if resolved_extension == super::aot_route::AOT_ROUTE_TAG {
        return super::aot_route::compile_aot_route(
            state,
            route,
            &clean_route,
            rel_stem,
            &resolved_rel_stem,
            client_cached_lfh,
            live_user_data_json,
            &target_file_path,
            &src_root,
            &source_code,
            source_hash,
            requested_profile,
            disk_check_io_ms,
            initial_read_us,
        );
    }

    let is_kotlin = resolved_extension == "kt";
    if is_kotlin {
        return compile_kotlin_route(
            state,
            route,
            &clean_route,
            rel_stem,
            &resolved_rel_stem,
            client_cached_lfh,
            &target_file_path,
            &src_root,
            &source_code,
            source_hash,
            &cache_pb_path,
            requested_profile,
            force_recompile,
            disk_check_io_ms,
        );
    }

    let is_swift = resolved_extension == "swift";
    if is_swift {
        return compile_swift_route(
            state,
            route,
            &clean_route,
            rel_stem,
            &resolved_rel_stem,
            client_cached_lfh,
            &target_file_path,
            &src_root,
            &source_code,
            source_hash,
            &cache_pb_path,
            requested_profile,
            force_recompile,
            disk_check_io_ms,
        );
    }

    let is_dart = resolved_extension == "dart";
    if is_dart {
        return compile_dart_route(
            state,
            route,
            &clean_route,
            rel_stem,
            &resolved_rel_stem,
            client_cached_lfh,
            &target_file_path,
            &src_root,
            &source_code,
            source_hash,
            &cache_pb_path,
            requested_profile,
            force_recompile,
            disk_check_io_ms,
        );
    }

    let app_cfg = crate::config::get_cached_app_config();
    let (
        in_memory_screen,
        pb_bytes,
        screen_prepass,
        root_lfh,
        initial_state,
        diag_payload,
        compile_us,
    ) = {
        let t_compile = std::time::Instant::now();
        let profile = profile_override.unwrap_or_else(|| app_cfg.get_compiler_profile());
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let is_studio_dev = state.mode == "development"
            && aether_common::route::is_studio_framework_route(&clean_route);
        let opts = aether_compiler::CompileOptions {
            profile,
            scripting: app_cfg.is_scripting_enabled() || is_studio_dev,
            // The same trust the bundler compiles the route with, so the
            // JIT server and the AOT build agree on what the route may do.
            trust: if is_studio_dev || app_cfg.is_route_trusted(&clean_route) {
                aether_compiler::Trust::Trusted
            } else {
                aether_compiler::Trust::Untrusted
            },
            // The app's source root: relative imports resolve against the
            // route's own directory but may not leave this (AE1061).
            resolve_dir: Some(&src_root),
            // The layout is content only, the same bytes (and LFH) the bundler
            // builds: route mock data is dynamic state, merged per request by
            // the layout handler, never compiled into the screen.
            initial_state: None,
            component_libraries: &app_cfg.compiler.component_libraries,
        };
        let aether_compiler::CompiledScreen {
            screen: mut in_memory_screen,
            bytes: mut pb_bytes,
            initial_state,
            prepass: screen_prepass,
            span_table,
            ..
        } = aether_compiler::compile_screen(
            aether_compiler::Source::File { path: &target_file_path },
            &resolver,
            &opts,
            &mut sink,
        )
        .map_err(|e| {
            let primary_diag = sink
                .diagnostics()
                .iter()
                .filter(|d| profile.is_fatal_finding(d.severity))
                .max_by_key(|d| d.severity)
                .or_else(|| sink.diagnostics().iter().max_by_key(|d| d.severity))
                .or_else(|| sink.diagnostics().first());
            let message = match (primary_diag, &e) {
                (Some(d), _) => format!("[{}] {}: {}", d.code, d.title, d.message),
                (None, aether_compiler::CompileError::Io { .. }) => e.to_string(),
                (None, aether_compiler::CompileError::Aborted) => {
                    format!("TSX Compile Error in {}", target_file_path.display())
                }
            };
            LayoutError { message, diagnostics: sink.diagnostics().to_vec() }
        })?;
        let compile_us = t_compile.elapsed().as_micros() as u64;

        if !in_memory_screen.messages().is_empty() {
            let catalog_bundle = crate::config::get_cached_catalog_bundle();
            let (screen_changed, _) = crate::handlers::layout::localize_screen_messages(
                &mut in_memory_screen,
                &app_cfg.i18n.default_locale,
                &app_cfg.i18n,
                &catalog_bundle,
            );
            if screen_changed {
                if let Ok(serialized) = in_memory_screen.serialize() {
                    pb_bytes = serialized.to_vec();
                }
            }
        }

        if state.mode == "development"
            && app_cfg.is_audit_enabled()
            && !std::env::var("AETHER_NO_AUDIT")
                .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        {
            crate::jit::engine::ensure_headless_style_context(
                &state.project_root,
                &state.config.routing.dist_dir,
            );
            let mut audit_opts = aether_render_lib::AuditOptions::standard_matrix();
            if let Some(raw_vp) = app_cfg.get_audit_viewports() {
                if let Ok(vps) = aether_render_lib::AuditOptions::parse_viewport_specs(raw_vp) {
                    audit_opts.viewports = vps;
                }
            }
            audit_opts.assets_dir = Some(src_root.clone());
            let resolver_fn = |node_id: &str| span_table.resolve_by_node_id(node_id);
            let _ = aether_render_lib::audit_pb_bytes_into_sink(
                &pb_bytes,
                &audit_opts,
                Some(&resolver_fn),
                &mut sink,
            );
        }

        let root_lfh = aether_common::lfh(&pb_bytes);
        let diag_payload = if !sink.is_empty() {
            let source_file_rel = format!("src/{}.tsx", resolved_rel_stem);
            sink.to_studio_diagnostics(&source_file_rel)
        } else {
            Vec::new()
        };

        if state.mode == "development" {
            let diag_path = cache_pb_path.with_extension("diagnostics.json");
            if !sink.is_empty() {
                let source_file_rel = format!("src/{}.tsx", resolved_rel_stem);
                let summary = sink.to_summary_json(&source_file_rel, &clean_route);
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        if !is_path_writable(&diag_path) {
                            return;
                        }
                        if let Ok(json_str) = serde_json::to_string_pretty(&summary) {
                            if let Some(parent) = diag_path.parent() {
                                let _ = tokio::fs::create_dir_all(parent).await;
                            }
                            let _ = tokio::fs::write(&diag_path, json_str).await;
                        }
                    });
                } else {
                    std::thread::spawn(move || {
                        if !is_path_writable(&diag_path) {
                            return;
                        }
                        if let Ok(json_str) = serde_json::to_string_pretty(&summary) {
                            if let Some(parent) = diag_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            let _ = std::fs::write(&diag_path, json_str);
                        }
                    });
                }
            } else {
                let app_config = crate::config::get_cached_app_config();
                let dist_dirs = vec![
                    app_config.base_dir.join(&app_config.dist),
                    state.project_root.join(&state.config.routing.dist_dir),
                    state.project_root.join("dist"),
                    state.project_root.join("apps/aetherux/dist"),
                    state.project_root.join(".cache/upb"),
                ];
                let extra_paths = vec![
                    diag_path,
                    state
                        .project_root
                        .join(".cache/aether")
                        .join(format!("{}.diagnostics.json", rel_stem)),
                ];
                crate::diagnostics::cleanup_stale_diagnostics_async(
                    dist_dirs,
                    rel_stem.to_string(),
                    extra_paths,
                );
            }
        }

        aether_log!(
            "⏱️ [JIT Breakdown] Compile (Direct PB): {} µs | I/O: {} µs",
            compile_us,
            resolver.io_time_us.load(std::sync::atomic::Ordering::SeqCst)
        );

        (
            in_memory_screen,
            pb_bytes,
            screen_prepass,
            root_lfh,
            initial_state,
            diag_payload,
            compile_us,
        )
    };

    let server_lfh = root_lfh;
    let (discovered_hash, discovered_url) = crate::jit::engine::resolve_styles_metadata();
    let resolved_css_hash = discovered_hash.unwrap_or_default();
    let global_style_url = discovered_url.unwrap_or_default();

    let mut layout_response = LayoutResponse::new();
    layout_response.set_lfh(server_lfh);
    layout_response.set_visual_tree(pb_bytes.clone());

    if let Ok(state_json) = serde_json::to_vec(&initial_state) {
        layout_response.set_dynamic_state(state_json);
    }

    if !resolved_css_hash.is_empty() {
        layout_response.set_styles_hash(&resolved_css_hash);
    }

    let resolver_read_us = resolver.io_time_us.load(std::sync::atomic::Ordering::SeqCst);
    let pure_compile_us = compile_us.saturating_sub(resolver_read_us);

    let shared_layout_response = Arc::new(layout_response);
    let pb_path = cache_pb_path.clone();
    let response_for_disk = shared_layout_response.clone();
    let fallback_pb_bytes = pb_bytes;
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            if !is_path_writable(&pb_path) {
                return;
            }
            let raw_pb_bytes = response_for_disk.serialize().unwrap_or(fallback_pb_bytes);
            if let Some(parent) = pb_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            if tokio::fs::write(&pb_path, raw_pb_bytes).await.is_ok() {
                aether_log!(
                    "💾 [Three-Tier Resolver] Successfully compiled and cached layout on disk: {}",
                    pb_path.display()
                );
            }
        });
    } else {
        std::thread::spawn(move || {
            if !is_path_writable(&pb_path) {
                return;
            }
            let raw_pb_bytes = response_for_disk.serialize().unwrap_or(fallback_pb_bytes);
            if let Some(parent) = pb_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&pb_path, raw_pb_bytes).is_ok() {
                aether_log!(
                    "💾 [Three-Tier Resolver] Successfully compiled and cached layout on disk: {}",
                    pb_path.display()
                );
            }
        });
    }

    let t_transcode_start = std::time::Instant::now();
    let precomputed_artifacts = {
        let is_route_trusted = app_cfg.is_route_trusted(&clean_route);
        aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
            in_memory_screen.as_view(),
            Some(&screen_prepass),
            &clean_route,
            &global_style_url,
            &resolved_css_hash,
            Some(&initial_state),
            state.mode == "development",
            &*state.atomic_registry.read().unwrap(),
            is_route_trusted,
            &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
        )
        .ok()
        .map(|mut art| {
            crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
            crate::route_scripts::register(&art.route, &art.route_scripts);
            Arc::new(art)
        })
    };
    let transcode_us = t_transcode_start.elapsed().as_micros() as u64;

    let entry = Arc::new(CachedScreenEntry {
        route: clean_route.clone(),
        layout_response: shared_layout_response.clone(),
        source_type: LayoutSourceType::Tsx,
        precomputed_artifacts,
        diagnostics: if state.mode == "development" { diag_payload.into() } else { Arc::default() },
        compiled_profile: Some(requested_profile),
        source_hash,
        compiled_at: Some(std::time::Instant::now()),
    });
    if let Ok(mut guard) = SCREEN_CACHE.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(clean_route.clone(), entry.clone());
        map.insert(rel_stem.to_string(), entry.clone());
        map.insert(resolved_rel_stem.clone(), entry.clone());
        map.insert(format!("/{}", resolved_rel_stem), entry.clone());
        let clean_stem = resolved_rel_stem.trim_start_matches('/');
        if clean_stem == "index" {
            map.insert("".to_string(), entry.clone());
            map.insert("/".to_string(), entry.clone());
        } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
            map.insert(dir_stem.to_string(), entry.clone());
            map.insert(format!("/{}", dir_stem), entry);
        }
    }

    let mut final_response = (*shared_layout_response).clone();
    let stripped_delta =
        apply_lfh_deduplication_and_indexing(&mut final_response, route, client_cached_lfh, state);

    let resolver_read_us = resolver.io_time_us.load(std::sync::atomic::Ordering::SeqCst);
    let total_resolution_io_us =
        ((disk_check_io_ms * 1000.0) as u64) + initial_read_us + resolver_read_us;

    let tsx_sub_tier = "Live JIT";
    Ok((
        final_response,
        LayoutSourceType::Tsx,
        3,
        Some(tsx_sub_tier.to_string()),
        pure_compile_us,
        transcode_us,
        total_resolution_io_us,
        stripped_delta,
    ))
}

/// Tier 2: the route's `.pb` in `dist/`, when it can serve this request; `None` falls through
/// to a live compile.
#[allow(clippy::too_many_arguments)]
fn resolve_tier2_disk(
    state: &ServerState,
    route: &str,
    clean_route: &str,
    rel_stem: &str,
    client_cached_lfh: Option<&str>,
    cache_pb_path: &std::path::Path,
    resolved_extension: &str,
    requested_profile: CompilerProfile,
    disk_check_io_ms: f64,
) -> Option<Result<ResolvedLayout, LayoutError>> {
    aether_log!("✨ [Three-Tier Resolver] Tier 2 Hit (Fresh Disk Cache) for: {}", route);
    let start_cache_read = std::time::Instant::now();
    if let Ok(pb_bytes) = std::fs::read(&cache_pb_path) {
        let cache_read_io_ms = start_cache_read.elapsed().as_secs_f64() * 1000.0;

        let mut is_valid_cache = true;
        let (mut full_layout_response, resolved_css_hash) = match LayoutResponse::parse(&pb_bytes) {
            Ok(mut layout_resp) => {
                let (discovered_hash, _) = crate::jit::engine::resolve_styles_metadata();
                let css_hash = if !layout_resp.styles_hash().is_empty() {
                    layout_resp.styles_hash().to_string()
                } else {
                    discovered_hash.unwrap_or_default()
                };
                layout_resp.set_styles_hash(&css_hash);

                // Static `<route>.pb` files written by `aether_bundler` have
                // `protocol_epoch > 0` and carry `native_wire_bytes` (with
                // `layout_style` and `class_selectors` stripped for native
                // clients), so they cannot be used to transcode web SSR HTML.
                if layout_resp.protocol_epoch() > 0
                    && (state.mode == "development"
                        || crate::config::get_app_compiler_config().enable_production_jit)
                {
                    is_valid_cache = false;
                    (LayoutResponse::new(), String::new())
                } else if layout_resp.visual_tree().is_empty() {
                    is_valid_cache = false;
                    (LayoutResponse::new(), String::new())
                } else {
                    if !layout_resp.dynamic_state().is_empty() {
                        if let Ok(mut ds_val) =
                            serde_json::from_slice::<serde_json::Value>(layout_resp.dynamic_state())
                        {
                            if ds_val
                                .as_object_mut()
                                .is_some_and(|obj| obj.remove("diagnostics").is_some())
                            {
                                if let Ok(clean_bytes) = serde_json::to_vec(&ds_val) {
                                    layout_resp.set_dynamic_state(clean_bytes);
                                }
                            }
                        }
                    }
                    (layout_resp, css_hash)
                }
            }
            Err(e) => {
                aether_log!(
                    "⚠️  [Three-Tier Resolver] Disk cache LayoutResponse decode error for {}: {}. Falling back to JIT...",
                    route,
                    e
                );
                is_valid_cache = false;
                (LayoutResponse::new(), String::new())
            }
        };

        if is_valid_cache {
            let app_cfg = crate::config::get_cached_app_config();
            let source_type = if resolved_extension == "md"
                || is_markdown_route(rel_stem)
                || aether_common::route::is_markdown_mount_route(
                    rel_stem,
                    &app_cfg.markdown_mounts,
                    &app_cfg.base_path,
                ) {
                LayoutSourceType::Markdown
            } else if resolved_extension == "kt" {
                LayoutSourceType::Kotlin
            } else if resolved_extension == "swift" {
                LayoutSourceType::Swift
            } else if resolved_extension == "dart" {
                LayoutSourceType::Dart
            } else {
                LayoutSourceType::Tsx
            };
            let global_style_url = if resolved_css_hash.is_empty() {
                "".to_string()
            } else {
                format!("/_aether/styles/aether.{}.css", resolved_css_hash)
            };
            let is_route_trusted = matches!(source_type, LayoutSourceType::Markdown)
                || crate::config::get_cached_app_config().is_route_trusted(&clean_route);
            {
                let app_cfg = crate::config::get_cached_app_config();
                let catalog_bundle = crate::config::get_cached_catalog_bundle();
                let (localized_vt, _) = crate::handlers::layout::localize_visual_tree_bytes(
                    full_layout_response.visual_tree(),
                    &app_cfg.i18n.default_locale,
                    &app_cfg.i18n,
                    &catalog_bundle,
                );
                if let Some(vt) = localized_vt {
                    full_layout_response.set_visual_tree(vt);
                }
            }
            let companion_diagnostics: Arc<[serde_json::Value]> = if state.mode == "development" {
                let diag_path = cache_pb_path.with_extension("diagnostics.json");
                if diag_path.exists() {
                    std::fs::read_to_string(&diag_path)
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .and_then(|mut v| {
                            if let Some(serde_json::Value::Array(arr)) =
                                v.get_mut("diagnostics").map(|d| std::mem::take(d))
                            {
                                Some(arr.into())
                            } else {
                                None
                            }
                        })
                        .unwrap_or_default()
                } else {
                    Arc::default()
                }
            } else {
                Arc::default()
            };
            let precomputed_artifacts = aether_web_ssr::with_zero_copy_screen_view(
                full_layout_response.visual_tree(),
                |screen_view| {
                    aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
                        screen_view,
                        None,
                        &clean_route,
                        &global_style_url,
                        &resolved_css_hash,
                        None,
                        state.mode == "development",
                        &*state.atomic_registry.read().unwrap(),
                        is_route_trusted,
                        &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
                    )
                },
            )
            .ok()
            .map(|mut art| {
                crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
                crate::route_scripts::register(&art.route, &art.route_scripts);
                Arc::new(art)
            });
            if precomputed_artifacts.is_none() {
                is_valid_cache = false;
            }
            if is_valid_cache {
                let entry = Arc::new(CachedScreenEntry {
                    route: clean_route.to_string(),
                    layout_response: Arc::new(full_layout_response.clone()),
                    source_type,
                    precomputed_artifacts,
                    diagnostics: companion_diagnostics,
                    compiled_profile: Some(requested_profile),
                    source_hash: 0,
                    compiled_at: None,
                });
                if let Ok(mut guard) = SCREEN_CACHE.write() {
                    let map = guard.get_or_insert_with(HashMap::new);
                    map.insert(route.to_string(), entry.clone());
                    map.insert(rel_stem.to_string(), entry.clone());
                    map.insert(clean_route.to_string(), entry.clone());
                    let clean_stem = clean_route.trim_start_matches('/');
                    if clean_stem == "index" {
                        map.insert("".to_string(), entry.clone());
                        map.insert("/".to_string(), entry.clone());
                    } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
                        map.insert(dir_stem.to_string(), entry.clone());
                        map.insert(format!("/{}", dir_stem), entry);
                    }
                }

                let mut stripped_layout_response = full_layout_response;
                let stripped_delta = apply_lfh_deduplication_and_indexing(
                    &mut stripped_layout_response,
                    route,
                    client_cached_lfh,
                    state,
                );
                let disk_io_us = ((disk_check_io_ms + cache_read_io_ms) * 1000.0) as u64;
                return Some(Ok((
                    stripped_layout_response,
                    source_type,
                    2,
                    None,
                    0,
                    0,
                    disk_io_us,
                    stripped_delta,
                )));
            }
        }
    }
    None
}

/// Tier 3 for a Markdown route: builds its screen with the Markdown compiler.
#[allow(clippy::too_many_arguments)]
fn compile_markdown_route(
    state: &ServerState,
    route: &str,
    target_file_path: &std::path::Path,
    source_code: &str,
    disk_check_io_ms: f64,
    initial_read_us: u64,
) -> Result<ResolvedLayout, LayoutError> {
    let start_compile = std::time::Instant::now();
    let app_cfg = crate::config::get_cached_app_config();
    let fname = target_file_path.file_name().and_then(|s| s.to_str());
    let docs_manifest = get_cached_docs_manifest(state);
    let (screen, _) = aether_md_compiler::build_markdown_screen_pure_pb(
        &source_code,
        fname,
        Some(route),
        docs_manifest.as_deref(),
        &app_cfg.name,
        &app_cfg.markdown_mounts,
    );
    let pb_bytes = screen.serialize().unwrap_or_default();
    let lfh = aether_common::lfh(&pb_bytes);

    let (latest_hash_opt, _) = crate::jit::engine::resolve_styles_metadata();
    let mut resp = LayoutResponse::new();
    resp.set_lfh(lfh);
    resp.set_styles_hash(latest_hash_opt.unwrap_or_default());
    resp.set_dynamic_state(b"{}");
    resp.set_visual_tree(&pb_bytes);

    let compile_us = start_compile.elapsed().as_micros() as u64;
    let total_io_us = ((disk_check_io_ms * 1000.0) as u64) + initial_read_us;
    return Ok((
        resp,
        LayoutSourceType::Markdown,
        3,
        Some("doc".to_string()),
        compile_us,
        0,
        total_io_us,
        0,
    ));
}

/// Tier 3 for a Kotlin route: compiles it in-process with `aether_compose_compiler`,
/// caches the screen and transcodes it.
#[allow(clippy::too_many_arguments)]
fn compile_kotlin_route(
    state: &ServerState,
    route: &str,
    clean_route: &str,
    rel_stem: &str,
    resolved_rel_stem: &str,
    client_cached_lfh: Option<&str>,
    target_file_path: &std::path::Path,
    src_root: &std::path::Path,
    source_code: &str,
    source_hash: u64,
    cache_pb_path: &std::path::Path,
    requested_profile: CompilerProfile,
    _force_recompile: bool,
    disk_check_io_ms: f64,
) -> Result<ResolvedLayout, LayoutError> {
    let app_cfg = crate::config::get_cached_app_config();
    if !app_cfg.kotlin_compiler.enabled {
        return Err("Kotlin compiler is disabled for this project. To compile Kotlin layouts (.kt), set \"kotlin_compiler\": { \"enabled\": true } in aether_app_config.json.".to_string().into());
    }

    if !is_jit_allowed(state) {
        return Err("Kotlin JIT compilation is disabled in production. All Kotlin templates (.kt) must be compiled Ahead-Of-Time (AOT) at build time.".to_string().into());
    }

    aether_log!("⚡ [Three-Tier Resolver] Compiling Kotlin layout in-process for: {}", route);
    let mut cleaned_code = String::new();
    for line in source_code.lines() {
        if !line.trim().starts_with("@file:Import(") {
            cleaned_code.push_str(line);
            cleaned_code.push('\n');
        }
    }

    let (pb_bytes, compute_latency_us) = crate::jit::kotlin::compile_kotlin_in_process(
        &cleaned_code,
        target_file_path,
        Some(src_root),
        requested_profile,
        app_cfg.is_scripting_enabled(),
    )
    .map_err(LayoutError::from)?;

    let compile_ms = (compute_latency_us as f64) / 1000.0;
    aether_log!(
        "✨ [Three-Tier Resolver] Compiled Kotlin layout in {:.2}ms compute time! (I/O: {:.2}ms)",
        compile_ms,
        disk_check_io_ms
    );

    let server_lfh = aether_common::lfh(&pb_bytes);
    let (discovered_hash, discovered_url) = crate::jit::engine::resolve_styles_metadata();
    let resolved_css_hash = discovered_hash.unwrap_or_default();
    let global_style_url = discovered_url.unwrap_or_default();

    let t_transcode_start = std::time::Instant::now();
    let is_route_trusted = crate::config::get_cached_app_config().is_route_trusted(&clean_route);
    let precomputed_artifacts =
        aether_web_ssr::with_zero_copy_screen_view(&pb_bytes, |screen_view| {
            aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
                screen_view,
                None,
                &clean_route,
                &global_style_url,
                &resolved_css_hash,
                None,
                state.mode == "development",
                &*state.atomic_registry.read().unwrap(),
                is_route_trusted,
                &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
            )
        })
        .ok()
        .map(|mut art| {
            crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
            crate::route_scripts::register(&art.route, &art.route_scripts);
            Arc::new(art)
        });
    let transcode_us = t_transcode_start.elapsed().as_micros() as u64;

    let mut layout_response = LayoutResponse::new();
    layout_response.set_lfh(server_lfh);

    if let Some(ref art) = precomputed_artifacts {
        if let Ok(state_json) = serde_json::to_vec(&art.dynamic_state) {
            layout_response.set_dynamic_state(state_json);
        }
    }

    layout_response.set_visual_tree(pb_bytes.clone());
    layout_response.set_styles_hash(&resolved_css_hash);

    let shared_layout_response = Arc::new(layout_response);
    let entry = Arc::new(CachedScreenEntry {
        route: clean_route.to_string(),
        layout_response: shared_layout_response.clone(),
        source_type: LayoutSourceType::Kotlin,
        precomputed_artifacts,
        diagnostics: Arc::default(),
        compiled_profile: Some(requested_profile),
        source_hash,
        compiled_at: Some(std::time::Instant::now()),
    });
    if let Ok(mut guard) = SCREEN_CACHE.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(clean_route.to_string(), entry.clone());
        map.insert(rel_stem.to_string(), entry.clone());
        map.insert(resolved_rel_stem.to_string(), entry.clone());
        map.insert(format!("/{}", resolved_rel_stem), entry.clone());
        let clean_stem = resolved_rel_stem.trim_start_matches('/');
        if clean_stem == "index" {
            map.insert("".to_string(), entry.clone());
            map.insert("/".to_string(), entry);
        } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
            map.insert(dir_stem.to_string(), entry.clone());
            map.insert(format!("/{}", dir_stem), entry);
        }
    }

    let pb_path = cache_pb_path.to_path_buf();
    let response_for_disk = shared_layout_response.clone();
    let fallback_pb_bytes = pb_bytes;
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            if !is_path_writable(&pb_path) {
                return;
            }
            let raw_pb_bytes = response_for_disk.serialize().unwrap_or(fallback_pb_bytes);
            if let Some(parent) = pb_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            if tokio::fs::write(&pb_path, raw_pb_bytes).await.is_ok() {
                aether_log!(
                    "💾 [Three-Tier Resolver] Successfully cached JIT-compiled Kotlin layout on disk: {}",
                    pb_path.display()
                );
            }
        });
    } else {
        std::thread::spawn(move || {
            if !is_path_writable(&pb_path) {
                return;
            }
            let raw_pb_bytes = response_for_disk.serialize().unwrap_or(fallback_pb_bytes);
            if let Some(parent) = pb_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&pb_path, raw_pb_bytes).is_ok() {
                aether_log!(
                    "💾 [Three-Tier Resolver] Successfully cached JIT-compiled Kotlin layout on disk: {}",
                    pb_path.display()
                );
            }
        });
    }

    let mut final_response = (*shared_layout_response).clone();
    if let Some(client_lfh) = client_cached_lfh {
        if client_lfh == final_response.lfh() {
            aether_log!("   ⚡ [Three-Tier Resolver] Layout hash matches client cached version. Stripping visual tree!");
            final_response.set_visual_tree(Vec::new());
        }
    }

    let total_io_us = (disk_check_io_ms * 1000.0) as u64;
    let kt_sub_tier = "Live JIT";
    Ok((
        final_response,
        LayoutSourceType::Kotlin,
        3,
        Some(kt_sub_tier.to_string()),
        compute_latency_us,
        transcode_us,
        total_io_us,
        0,
    ))
}

/// Tier 3 for a SwiftUI route: compiles it in-process with `aether_swift_compiler`,
/// caches the screen and transcodes it.
#[allow(clippy::too_many_arguments)]
fn compile_swift_route(
    state: &ServerState,
    route: &str,
    clean_route: &str,
    rel_stem: &str,
    resolved_rel_stem: &str,
    client_cached_lfh: Option<&str>,
    target_file_path: &std::path::Path,
    src_root: &std::path::Path,
    source_code: &str,
    source_hash: u64,
    cache_pb_path: &std::path::Path,
    requested_profile: CompilerProfile,
    _force_recompile: bool,
    disk_check_io_ms: f64,
) -> Result<ResolvedLayout, LayoutError> {
    if !is_jit_allowed(state) {
        return Err("SwiftUI JIT compilation is disabled in production. All SwiftUI templates (.swift) must be compiled Ahead-Of-Time (AOT) at build time.".to_string().into());
    }

    aether_log!("⚡ [Three-Tier Resolver] Compiling SwiftUI layout in-process for: {}", route);
    let app_cfg = crate::config::get_cached_app_config();
    let (pb_bytes, compute_latency_us) = crate::jit::swift::compile_swift_in_process(
        source_code,
        target_file_path,
        Some(src_root),
        requested_profile,
        app_cfg.is_scripting_enabled(),
    )
    .map_err(LayoutError::from)?;

    let compile_ms = (compute_latency_us as f64) / 1000.0;
    aether_log!(
        "✨ [Three-Tier Resolver] Compiled SwiftUI layout in {:.2}ms compute time! (I/O: {:.2}ms)",
        compile_ms,
        disk_check_io_ms
    );

    let server_lfh = aether_common::lfh(&pb_bytes);
    let (discovered_hash, discovered_url) = crate::jit::engine::resolve_styles_metadata();
    let resolved_css_hash = discovered_hash.unwrap_or_default();
    let global_style_url = discovered_url.unwrap_or_default();

    let t_transcode_start = std::time::Instant::now();
    let is_route_trusted = app_cfg.is_route_trusted(clean_route);
    let precomputed_artifacts =
        aether_web_ssr::with_zero_copy_screen_view(&pb_bytes, |screen_view| {
            aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
                screen_view,
                None,
                clean_route,
                &global_style_url,
                &resolved_css_hash,
                None,
                state.mode == "development",
                &*state.atomic_registry.read().unwrap(),
                is_route_trusted,
                &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
            )
        })
        .ok()
        .map(|mut art| {
            crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
            crate::route_scripts::register(&art.route, &art.route_scripts);
            Arc::new(art)
        });
    let transcode_us = t_transcode_start.elapsed().as_micros() as u64;

    let mut layout_response = LayoutResponse::new();
    layout_response.set_lfh(server_lfh);

    if let Some(ref art) = precomputed_artifacts {
        if let Ok(state_json) = serde_json::to_vec(&art.dynamic_state) {
            layout_response.set_dynamic_state(state_json);
        }
    }

    layout_response.set_visual_tree(pb_bytes.clone());
    layout_response.set_styles_hash(&resolved_css_hash);

    let shared_layout_response = Arc::new(layout_response);
    let entry = Arc::new(CachedScreenEntry {
        route: clean_route.to_string(),
        layout_response: shared_layout_response.clone(),
        source_type: LayoutSourceType::Swift,
        precomputed_artifacts,
        diagnostics: Arc::default(),
        compiled_profile: Some(requested_profile),
        source_hash,
        compiled_at: Some(std::time::Instant::now()),
    });
    if let Ok(mut guard) = SCREEN_CACHE.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(clean_route.to_string(), entry.clone());
        map.insert(rel_stem.to_string(), entry.clone());
        map.insert(resolved_rel_stem.to_string(), entry.clone());
        map.insert(format!("/{}", resolved_rel_stem), entry.clone());
        let clean_stem = resolved_rel_stem.trim_start_matches('/');
        if clean_stem == "index" {
            map.insert("".to_string(), entry.clone());
            map.insert("/".to_string(), entry);
        } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
            map.insert(dir_stem.to_string(), entry.clone());
            map.insert(format!("/{}", dir_stem), entry);
        }
    }

    let mut cache_write_io_us = 0u64;
    if is_path_writable(cache_pb_path) {
        let t_write = std::time::Instant::now();
        if let Some(parent) = cache_pb_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(cache_pb_path, &pb_bytes);
        cache_write_io_us = t_write.elapsed().as_micros() as u64;
    }

    let mut stripped_layout_response = (*shared_layout_response).clone();
    let stripped_delta = apply_lfh_deduplication_and_indexing(
        &mut stripped_layout_response,
        route,
        client_cached_lfh,
        state,
    );
    let total_io_us = ((disk_check_io_ms * 1000.0) as u64) + cache_write_io_us;
    Ok((
        stripped_layout_response,
        LayoutSourceType::Swift,
        3,
        Some("swift".to_string()),
        compute_latency_us,
        transcode_us,
        total_io_us,
        stripped_delta,
    ))
}

/// Tier 3 for a Dart / Flutter route: compiles it in-process with `aether_flutter_compiler`,
/// caches the screen and transcodes it.
#[allow(clippy::too_many_arguments)]
fn compile_dart_route(
    state: &ServerState,
    route: &str,
    clean_route: &str,
    rel_stem: &str,
    resolved_rel_stem: &str,
    client_cached_lfh: Option<&str>,
    target_file_path: &std::path::Path,
    src_root: &std::path::Path,
    source_code: &str,
    source_hash: u64,
    cache_pb_path: &std::path::Path,
    requested_profile: CompilerProfile,
    _force_recompile: bool,
    disk_check_io_ms: f64,
) -> Result<ResolvedLayout, LayoutError> {
    if !is_jit_allowed(state) {
        return Err("Dart JIT compilation is disabled in production. All Dart templates (.dart) must be compiled Ahead-Of-Time (AOT) at build time.".to_string().into());
    }

    aether_log!("⚡ [Three-Tier Resolver] Compiling Dart layout in-process for: {}", route);
    let app_cfg = crate::config::get_cached_app_config();
    let (pb_bytes, compute_latency_us) = crate::jit::dart::compile_dart_in_process(
        source_code,
        target_file_path,
        Some(src_root),
        requested_profile,
        app_cfg.is_scripting_enabled(),
    )
    .map_err(LayoutError::from)?;

    let compile_ms = (compute_latency_us as f64) / 1000.0;
    aether_log!(
        "✨ [Three-Tier Resolver] Compiled Dart layout in {:.2}ms compute time! (I/O: {:.2}ms)",
        compile_ms,
        disk_check_io_ms
    );

    let server_lfh = aether_common::lfh(&pb_bytes);
    let (discovered_hash, discovered_url) = crate::jit::engine::resolve_styles_metadata();
    let resolved_css_hash = discovered_hash.unwrap_or_default();
    let global_style_url = discovered_url.unwrap_or_default();

    let t_transcode_start = std::time::Instant::now();
    let is_route_trusted = app_cfg.is_route_trusted(clean_route);
    let precomputed_artifacts =
        aether_web_ssr::with_zero_copy_screen_view(&pb_bytes, |screen_view| {
            aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
                screen_view,
                None,
                clean_route,
                &global_style_url,
                &resolved_css_hash,
                None,
                state.mode == "development",
                &*state.atomic_registry.read().unwrap(),
                is_route_trusted,
                &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
            )
        })
        .ok()
        .map(|mut art| {
            crate::handlers::layout::apply_route_trust(&mut art, is_route_trusted);
            crate::route_scripts::register(&art.route, &art.route_scripts);
            Arc::new(art)
        });
    let transcode_us = t_transcode_start.elapsed().as_micros() as u64;

    let mut layout_response = LayoutResponse::new();
    layout_response.set_lfh(server_lfh);

    if let Some(ref art) = precomputed_artifacts {
        if let Ok(state_json) = serde_json::to_vec(&art.dynamic_state) {
            layout_response.set_dynamic_state(state_json);
        }
    }

    layout_response.set_visual_tree(pb_bytes.clone());
    layout_response.set_styles_hash(&resolved_css_hash);

    let shared_layout_response = Arc::new(layout_response);
    let entry = Arc::new(CachedScreenEntry {
        route: clean_route.to_string(),
        layout_response: shared_layout_response.clone(),
        source_type: LayoutSourceType::Dart,
        precomputed_artifacts,
        diagnostics: Arc::default(),
        compiled_profile: Some(requested_profile),
        source_hash,
        compiled_at: Some(std::time::Instant::now()),
    });
    if let Ok(mut guard) = SCREEN_CACHE.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(clean_route.to_string(), entry.clone());
        map.insert(rel_stem.to_string(), entry.clone());
        map.insert(resolved_rel_stem.to_string(), entry.clone());
        map.insert(format!("/{}", resolved_rel_stem), entry.clone());
        let clean_stem = resolved_rel_stem.trim_start_matches('/');
        if clean_stem == "index" {
            map.insert("".to_string(), entry.clone());
            map.insert("/".to_string(), entry);
        } else if let Some(dir_stem) = clean_stem.strip_suffix("/index") {
            map.insert(dir_stem.to_string(), entry.clone());
            map.insert(format!("/{}", dir_stem), entry);
        }
    }

    let pb_path = cache_pb_path.to_path_buf();
    let response_for_disk = shared_layout_response.clone();
    let fallback_pb_bytes = pb_bytes;
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            if !is_path_writable(&pb_path) {
                return;
            }
            let raw_pb_bytes = response_for_disk.serialize().unwrap_or(fallback_pb_bytes);
            if let Some(parent) = pb_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            if tokio::fs::write(&pb_path, raw_pb_bytes).await.is_ok() {
                aether_log!(
                    "💾 [Three-Tier Resolver] Successfully cached JIT-compiled Dart layout on disk: {}",
                    pb_path.display()
                );
            }
        });
    } else {
        std::thread::spawn(move || {
            if !is_path_writable(&pb_path) {
                return;
            }
            let raw_pb_bytes = response_for_disk.serialize().unwrap_or(fallback_pb_bytes);
            if let Some(parent) = pb_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&pb_path, raw_pb_bytes).is_ok() {
                aether_log!(
                    "💾 [Three-Tier Resolver] Successfully cached JIT-compiled Dart layout on disk: {}",
                    pb_path.display()
                );
            }
        });
    }

    let mut final_response = (*shared_layout_response).clone();
    if let Some(client_lfh) = client_cached_lfh {
        if client_lfh == final_response.lfh() {
            aether_log!("   ⚡ [Three-Tier Resolver] Layout hash matches client cached version. Stripping visual tree!");
            final_response.set_visual_tree(Vec::new());
        }
    }

    let total_io_us = (disk_check_io_ms * 1000.0) as u64;
    let dart_sub_tier = "Live JIT";
    Ok((
        final_response,
        LayoutSourceType::Dart,
        3,
        Some(dart_sub_tier.to_string()),
        compute_latency_us,
        transcode_us,
        total_io_us,
        0,
    ))
}
