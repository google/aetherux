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

// Universal Aether Studio Visual Workbench HTTP handler (Developer Mode Only)

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
};

use crate::state::ServerState;

/// Aether Studio's web runtime: what `server/studio:studio_runtime` built from
/// Studio's own `aether_app_config.json` and the server embeds.
pub fn studio_runtime() -> &'static aether_runtime_plan::build::BuiltRuntime {
    static RUNTIME: std::sync::OnceLock<aether_runtime_plan::build::BuiltRuntime> =
        std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        let json = aether_studio_assets::studio_runtime_file("runtime.json")
            .expect("the server embeds Studio's runtime.json");
        aether_runtime_plan::build::BuiltRuntime::parse(json).unwrap_or_else(|e| panic!("{e}"))
    })
}

/// The head Studio's page renders with: Studio's plugins, loaded from
/// `/_aether/studio/scripts`, and none of the app's head settings.
pub fn studio_web_head(
    runtime: &aether_runtime_plan::build::BuiltRuntime,
) -> aether_web_ssr::web::WebHeadConfig {
    aether_web_ssr::web::WebHeadConfig {
        open_graph: false,
        twitter: false,
        canonical: false,
        favicons: false,
        plugins: runtime.head.clone(),
        scripts_base: runtime.scripts_base.clone(),
        ..Default::default()
    }
}

pub async fn serve_studio_root(
    uri: Uri,
    headers: HeaderMap,
    State(state): State<ServerState>,
) -> Response {
    serve_studio_inner(uri, headers, "", state).await
}

/// Serves static assets for Aether Studio (scripts, stylesheets, Codemirror vendor files)
/// and delegates Studio app routes/files (such as `components/editor.html` or `index`)
/// to the standard fallback route resolver.
/// Only available in development mode (returns HTTP 404 in production).
pub async fn serve_studio_asset(
    uri: Uri,
    headers: HeaderMap,
    Path(asset_path): Path<String>,
    State(state): State<ServerState>,
) -> Response {
    serve_studio_inner(uri, headers, &asset_path, state).await
}

async fn serve_studio_inner(
    uri: Uri,
    headers: HeaderMap,
    asset_path: &str,
    state: ServerState,
) -> Response {
    if state.mode != "development" {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }

    let clean_rel = asset_path.trim_start_matches('/');
    if super::sanitize_relative_path(clean_rel).is_none() {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    let stripped_studio = clean_rel.strip_prefix("studio/").unwrap_or(clean_rel);

    // 0. Studio entrypoint (`/`, `index`, `index.html`, `index.pb`): always Aether Studio's own UI
    //    (`server/studio/app`). An app's `src/studio/` is an ordinary part of the app.
    if stripped_studio.is_empty() || matches!(stripped_studio, "index" | "index.html" | "index.pb")
    {
        return serve_standalone_studio_entrypoint(&uri, &headers, stripped_studio, &state);
    }

    // Studio's own web runtime (`/_aether/studio/scripts/...`), never the app's.
    if let Some(rel) = stripped_studio.strip_prefix("scripts/") {
        if let Some(js) = aether_studio_assets::studio_runtime_file(rel).filter(|_| rel.ends_with(".js")) {
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
                    (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                ],
                js,
            )
                .into_response();
        }
    }

    let candidates = [
        stripped_studio.to_string(),
        format!("styles/{}", stripped_studio),
        format!("scripts/{}", stripped_studio),
        format!("images/{}", stripped_studio),
        clean_rel.to_string(),
    ];

    // 1. In development mode, prioritize live disk files in server/studio and dist/_aether/studio
    let dist_studio_dir = super::get_dist_dir(&state).join("_aether/studio");
    let studio_roots = [
        state.project_root.join("server/studio/dist"),
        state.project_root.join("server/studio/src"),
        state.project_root.join("server/studio/app"),
        dist_studio_dir,
    ];
    let mut candidate_paths = Vec::new();
    for cand in &candidates {
        if let Some(cand_buf) = super::sanitize_relative_path(cand) {
            for root in &studio_roots {
                if let Some(confined) = super::resolve_confined_file(root, &cand_buf) {
                    candidate_paths.push(confined);
                }
            }
        }
    }

    for asset_file in &candidate_paths {
        if let Some(cached) = crate::static_cache::get_cached_static_file(asset_file, true) {
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, cached.mime_type),
                    (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
                    (header::ETAG, cached.etag.as_str()),
                ],
                (*cached.bytes).clone(),
            )
                .into_response();
        }
    }

    // 2. Serve from authoritative compile-time embedded studio assets
    for cand in &candidates {
        if let Some((bytes, mime_type)) =
            aether_studio_assets::get_embedded_studio_asset_bytes(cand)
        {
            let etag = format!("\"studio_asset_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(bytes));
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime_type),
                    (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
                    (header::ETAG, &etag),
                ],
                bytes.to_vec(),
            )
                .into_response();
        }
        if let Some((content, mime_type)) = aether_studio_assets::get_embedded_studio_asset(cand) {
            let clean_content = if mime_type.contains("xml") || mime_type.contains("svg") {
                content.trim_start()
            } else {
                content
            };
            let etag = format!(
                "\"studio_asset_{:016x}\"",
                aether_web_ssr::fnv1a_hash_bytes(clean_content.as_bytes())
            );
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime_type),
                    (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
                    (header::ETAG, &etag),
                ],
                clean_content.to_string(),
            )
                .into_response();
        }
    }

    // 3. Delegate Studio application routes and static files (e.g. components/editor.html, index)
    // to the standard fallback route/file resolver.
    super::handle_fallback_preset_resolution(headers, uri, State(state)).await.into_response()
}

fn serve_standalone_studio_entrypoint(
    uri: &Uri,
    headers: &HeaderMap,
    stripped_studio: &str,
    state: &ServerState,
) -> Response {
    let wants_pb = stripped_studio == "index.pb"
        || uri.query().is_some_and(|q| q.split('&').any(|p| p == "format=pb"))
        || super::is_protobuf_request(headers, None);

    let dist_studio_dir = super::get_dist_dir(state).join("_aether/studio");
    if !wants_pb {
        let dist_html = dist_studio_dir.join("index.html");
        if let Some(cached) = crate::static_cache::get_cached_static_file(&dist_html, true) {
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                    (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
                    (header::ETAG, cached.etag.as_str()),
                    (header::HeaderName::from_static("x-aether-trust"), "1"),
                ],
                (*cached.bytes).clone(),
            )
                .into_response();
        }
    } else {
        let dist_pb = dist_studio_dir.join("index.pb");
        if let Some(cached) = crate::static_cache::get_cached_static_file(&dist_pb, true) {
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/octet-stream"),
                    (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
                    (header::ETAG, cached.etag.as_str()),
                    (header::HeaderName::from_static("x-aether-trust"), "1"),
                ],
                (*cached.bytes).clone(),
            )
                .into_response();
        }
    }

    // Fallback: compile embedded Studio UI in-process (e.g. `bin/aether dev` before `build`).
    let mut files = std::collections::HashMap::new();
    for &(rel, content) in aether_studio_assets::EMBEDDED_STUDIO_SOURCES {
        files.insert(std::path::PathBuf::from(format!("/studio/{rel}")), content.to_string());
    }
    if !files.contains_key(std::path::Path::new("/studio/index.tsx")) {
        return (StatusCode::NOT_FOUND, "Studio UI sources not embedded").into_response();
    }

    let resolver = aether_compiler::MemoryFileResolver::new(files);
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let compiled = match aether_compiler::compile_screen(
        aether_compiler::Source::File { path: std::path::Path::new("/studio/index.tsx") },
        &resolver,
        &aether_compiler::CompileOptions {
            profile: aether_web_ssr::CompilerProfile::Parity,
            scripting: true,
            trust: aether_compiler::Trust::Trusted,
            resolve_dir: Some(std::path::Path::new("/studio")),
            initial_state: None,
            component_libraries: &[],
        },
        &mut sink,
    ) {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to compile Studio UI: {e}"),
            )
                .into_response();
        }
    };

    let (discovered_hash, discovered_url) = crate::jit::engine::resolve_styles_metadata();
    let global_css_hash = discovered_hash.unwrap_or_default();
    let global_style_url = discovered_url.unwrap_or_default();

    let Ok(upb_screen) = aether_web_ssr::parse_upb_screen_from_bytes(&compiled.bytes) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to parse Studio UI screen")
            .into_response();
    };

    let mut initial_state_map = serde_json::Map::new();
    for (k, v) in upb_screen.as_view().initial_state() {
        if let Ok(key) = k.to_str() {
            initial_state_map
                .insert(key.to_string(), aether_literal_json::literal_value_to_json(&v));
        }
    }
    let initial_state_json = serde_json::to_string(&serde_json::Value::Object(initial_state_map))
        .unwrap_or_else(|_| "{}".to_string());

    if wants_pb {
        let mut resp = layout_rust_proto::LayoutResponse::new();
        resp.set_lfh(aether_common::lfh(&compiled.bytes));
        resp.set_styles_hash(&global_css_hash);
        resp.set_dynamic_state(initial_state_json.as_bytes());
        resp.set_visual_tree(compiled.bytes);
        resp.set_is_trusted(true);
        let bytes = protobuf::Serialize::serialize(&resp).unwrap_or_default();
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/octet-stream"),
                (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
                (header::HeaderName::from_static("x-aether-trust"), "1"),
            ],
            bytes,
        )
            .into_response();
    }

    let Ok(mut artifacts) = aether_web_ssr::transcode_upb_screen_view_direct_with_prepass(
        upb_screen.as_view(),
        None,
        "/_aether/studio/index",
        &global_style_url,
        &global_css_hash,
        None,
        true,
        &*state.atomic_registry.read().unwrap(),
        true,
        &aether_web_ssr::lazy_scroll::SsrRenderOptions::default(),
    ) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to transcode Studio UI")
            .into_response();
    };

    super::layout::apply_route_trust(&mut artifacts, true);
    crate::route_scripts::register(&artifacts.route, &artifacts.route_scripts);

    let app_cfg = crate::config::get_cached_app_config();
    let runtime = studio_runtime();
    let studio_web_head = studio_web_head(runtime);

    let css_to_embed = if global_css_hash.is_empty() {
        String::new()
    } else {
        crate::jit::get_or_load_css_by_hash(state, &global_css_hash).unwrap_or_default()
    };
    let runtime_js = aether_studio_assets::studio_runtime_file(&runtime.runtime.file)
        .expect("the embedded Studio runtime has its main file");
    let mut full_html = aether_web_ssr::web::build_aether_full_html_with_runtime(
        &artifacts,
        &css_to_embed,
        &global_css_hash,
        &initial_state_json,
        Some("dark"),
        None,
        Some(&app_cfg.framework_styles),
        Some(&app_cfg.framework_scripts),
        Some(&studio_web_head),
        app_cfg.server.compression_dictionary && state.compression_dict.is_some(),
        Some((runtime_js, runtime.runtime.hash.as_str())),
    );
    let studio_css_link = r#"<link rel="stylesheet" href="/_aether/studio/styles/studio.css">"#;
    if !full_html.contains("/_aether/studio/styles/studio.css") {
        if let Some(head_end) = full_html.find("</head>") {
            full_html.insert_str(head_end, studio_css_link);
        }
    }

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache, no-store, must-revalidate"),
            (header::HeaderName::from_static("x-aether-trust"), "1"),
        ],
        full_html,
    )
        .into_response()
}
