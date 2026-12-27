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

//! Stylesheets, client versions, cache clearing and reload broadcasts.

use super::*;

#[derive(serde::Deserialize)]
pub(super) struct CssPathParams {
    pub(super) css_hash: String,
}

pub(super) async fn handle_static_css_request(
    Path(params): Path<CssPathParams>,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let clean_path = params.css_hash.trim_start_matches('/');
    let Some(clean_rel_buf) = super::sanitize_relative_path(clean_path) else {
        return (axum::http::StatusCode::NOT_FOUND, "CSS Not Found").into_response();
    };
    let is_dev = state.mode == "development";

    // 0. Studio embedded stylesheet fast path (dev_pill.css)
    if clean_path == "dev_pill.css"
        || clean_path == "styles/dev_pill.css"
        || clean_path == "studio/styles/dev_pill.css"
    {
        if !is_dev {
            return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
        }
        let disk_candidates = [
            state.project_root.join("server/studio/dist/styles/dev_pill.css"),
            state.project_root.join("server/studio/src/styles/dev_pill.css"),
            get_dist_dir(&state).join("styles/dev_pill.css"),
        ];
        let mut css_text = None;
        for path in &disk_candidates {
            if let Ok(c) = std::fs::read_to_string(path) {
                css_text = Some(c);
                break;
            }
        }
        let css_content = css_text.unwrap_or_else(|| {
            aether_studio_assets::get_embedded_studio_asset("styles/dev_pill.css")
                .map(|(c, _)| c.to_string())
                .unwrap_or_default()
        });
        if !css_content.is_empty() {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::header::HeaderValue::from_static("text/css; charset=utf-8"),
            );
            let etag_val = format!(
                "\"studio_asset_{:016x}\"",
                aether_web_ssr::fnv1a_hash_bytes(css_content.as_bytes())
            );
            if let Ok(hv) = axum::http::header::HeaderValue::from_str(&etag_val) {
                headers.insert(axum::http::header::ETAG, hv);
            }
            headers.insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::header::HeaderValue::from_static("no-cache, must-revalidate"),
            );
            return (axum::http::StatusCode::OK, headers, css_content.into_bytes()).into_response();
        }
    }

    // 1. In-memory fast path (zero disk I/O)
    let hash_key = if clean_path.starts_with("aether.") && clean_path.ends_with(".css") {
        clean_path
            .strip_prefix("aether.")
            .and_then(|s| s.strip_suffix(".css"))
            .unwrap_or(clean_path)
    } else if clean_path.ends_with(".css") {
        clean_path.strip_suffix(".css").unwrap_or(clean_path)
    } else {
        clean_path
    };

    if let Some(css_content) = crate::jit::get_or_load_css_by_hash(&state, hash_key)
        .or_else(|| crate::jit::get_or_load_css_by_hash(&state, clean_path))
    {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::header::HeaderValue::from_static("text/css; charset=utf-8"),
        );
        let etag_val =
            format!("\"{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(css_content.as_bytes()));
        if let Ok(hv) = axum::http::header::HeaderValue::from_str(&etag_val) {
            headers.insert(axum::http::header::ETAG, hv);
        }
        let cache_val = if is_dev {
            "no-cache, must-revalidate"
        } else {
            "public, max-age=31536000, immutable"
        };
        headers.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::header::HeaderValue::from_static(cache_val),
        );
        return (axum::http::StatusCode::OK, headers, css_content.into_bytes()).into_response();
    }

    // 2. Fall back to embedded web assets (e.g., aether.web.css, aether-camera.css,
    //    aether-lightbox.css)
    if let Some((css_content, _mime)) = aether_web_assets::get_embedded_web_asset(clean_path)
        .or_else(|| aether_web_assets::get_embedded_web_asset(&format!("styles/{}", clean_path)))
        .or_else(|| {
            aether_web_assets::get_embedded_web_asset(&format!("_aether/styles/{}", clean_path))
        })
    {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::header::HeaderValue::from_static("text/css; charset=utf-8"),
        );
        let etag_val = format!(
            "\"embedded_css_{:016x}\"",
            aether_web_ssr::fnv1a_hash_bytes(css_content.as_bytes())
        );
        if let Ok(hv) = axum::http::header::HeaderValue::from_str(&etag_val) {
            headers.insert(axum::http::header::ETAG, hv);
        }
        let cache_val = if is_dev {
            "no-cache, must-revalidate"
        } else {
            "public, max-age=31536000, immutable"
        };
        headers.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::header::HeaderValue::from_static(cache_val),
        );
        return (axum::http::StatusCode::OK, headers, css_content.as_bytes().to_vec())
            .into_response();
    }

    // 3. Fall back to disk files in dist or project directories
    let styles_dir = crate::jit::web::get_styles_dir_name();
    let clean_styles = styles_dir.trim_matches('/');
    let dist_dir = get_dist_dir(&state);
    let root_candidates = [
        dist_dir.clone(),
        dist_dir.join(clean_styles),
        dist_dir.join("styles"),
        dist_dir.join("_aether/styles"),
        state.project_root.join("client/web/runtime/src"),
    ];
    for root in &root_candidates {
        if let Some(cand) = super::resolve_confined_file(root, &clean_rel_buf) {
            if let Ok(bytes) = std::fs::read(&cand) {
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    if let Ok(mut guard) = crate::jit::IN_MEMORY_CSS_CACHE.write() {
                        if guard.is_none() {
                            *guard = Some(std::collections::HashMap::new());
                        }
                        if let Some(ref mut map) = *guard {
                            map.insert(clean_path.to_string(), text.to_string());
                            map.insert(hash_key.to_string(), text.to_string());
                        }
                    }
                }
                let mut headers = axum::http::HeaderMap::new();
                headers.insert(
                    axum::http::header::CONTENT_TYPE,
                    axum::http::header::HeaderValue::from_static("text/css; charset=utf-8"),
                );
                let etag_val =
                    format!("\"disk_css_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(&bytes));
                if let Ok(hv) = axum::http::header::HeaderValue::from_str(&etag_val) {
                    headers.insert(axum::http::header::ETAG, hv);
                }
                let cache_val = if is_dev {
                    "no-cache, must-revalidate"
                } else {
                    "public, max-age=31536000, immutable"
                };
                headers.insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::header::HeaderValue::from_static(cache_val),
                );
                return (axum::http::StatusCode::OK, headers, bytes).into_response();
            }
        }
    }

    // 4. Fallback for hashed global stylesheet requests (e.g. aether.<hash>.css ->
    //    aether.latest.css)
    // Matches the fallback behavior of handle_static_js_request for aether.<hash>.js
    if clean_path.starts_with("aether.") && clean_path.ends_with(".css") {
        if let Some(css_content) = crate::jit::get_or_load_css_by_hash(&state, "latest")
            .or_else(|| crate::jit::get_or_load_css_by_hash(&state, "aether.latest.css"))
            .or_else(|| {
                let fallback_file = get_dist_dir(&state).join("_aether/styles/aether.latest.css");
                std::fs::read_to_string(&fallback_file).ok()
            })
        {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::header::HeaderValue::from_static("text/css; charset=utf-8"),
            );
            headers.insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::header::HeaderValue::from_static("no-cache, must-revalidate"),
            );
            return (axum::http::StatusCode::OK, headers, css_content.into_bytes()).into_response();
        }
    }

    // Not found in in-memory stylesheet cache: return 404 with text/css to satisfy strict MIME
    // checks
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::header::HeaderValue::from_static("text/css; charset=utf-8"),
    );
    (axum::http::StatusCode::NOT_FOUND, headers, "/* Stylesheet not found */".as_bytes().to_vec())
        .into_response()
}

pub(super) async fn handle_static_icon_bundle_request(
    State(state): State<ServerState>,
    Path(icon_file): Path<String>,
) -> impl IntoResponse {
    let clean = icon_file.trim_matches('/');
    if clean.is_empty() || clean.contains("..") || clean.contains('/') || clean.contains('\\') {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    let is_dev = state.mode == "development";
    let icons_dir = get_dist_dir(&state).join(aether_common::native_assets::ICONS_DIR);
    let candidate = icons_dir.join(clean);
    let fallback = if !candidate.is_file() && clean.starts_with("icons.") {
        if clean.ends_with(".json") {
            Some(icons_dir.join("icons.latest.json"))
        } else if clean.ends_with(".pb") {
            Some(icons_dir.join("icons.latest.pb"))
        } else {
            None
        }
    } else {
        None
    };
    let (target, is_fallback) = if candidate.is_file() {
        (candidate, false)
    } else if let Some(fb) = fallback.filter(|p| p.is_file()) {
        (fb, true)
    } else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = std::fs::read(&target) else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    let content_type = if clean.ends_with(".json") {
        "application/json; charset=utf-8"
    } else {
        "application/x-protobuf"
    };
    let cache_val = if is_dev || is_fallback || clean.contains(".latest.") {
        "no-cache, must-revalidate"
    } else {
        "public, max-age=31536000, immutable"
    };
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::header::HeaderValue::from_static(content_type),
    );
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::header::HeaderValue::from_static(cache_val),
    );
    (axum::http::StatusCode::OK, headers, bytes).into_response()
}

pub(super) async fn handle_client_versions_request(
    State(_state): State<ServerState>,
) -> impl IntoResponse {
    let mut profiles = Vec::new();
    let mut raw_json: serde_json::Value =
        serde_json::from_str(&crate::jit::web::get_cached_client_versions_json())
            .unwrap_or(serde_json::json!({}));

    if raw_json.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        crate::jit::web::reload_client_versions_cache();
        raw_json = serde_json::from_str(&crate::jit::web::get_cached_client_versions_json())
            .unwrap_or(serde_json::json!({}));
    }

    if let Some(platforms_obj) = raw_json.as_object() {
        for (platform_key, platform_val) in platforms_obj {
            let default_version = platform_val.get("default").and_then(|d| d.as_str());
            if let Some(versions_obj) = platform_val.get("versions").and_then(|v| v.as_object()) {
                for (version_id, version_val) in versions_obj {
                    let name =
                        version_val.get("name").and_then(|n| n.as_str()).unwrap_or(version_id);
                    let desc =
                        version_val.get("description").and_then(|d| d.as_str()).unwrap_or("");
                    let is_default = default_version == Some(version_id.as_str());
                    let id = format!("{}/{}", platform_key, version_id);

                    profiles.push(serde_json::json!({
                        "id": id,
                        "platform": platform_key,
                        "version": version_id,
                        "display_name": name,
                        "short_description": desc,
                        "is_default": is_default,
                    }));
                }
            }
        }
    }

    axum::Json(serde_json::json!({
        "platforms": raw_json,
        "profiles": profiles
    }))
    .into_response()
}

pub(super) async fn handle_clear_cache(State(state): State<ServerState>) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    if let Ok(mut cache) = state.file_cache.write() {
        cache.clear();
    }
    if let Ok(mut cache) = state.jit_cache.write() {
        cache.clear();
    }
    if let Ok(mut guard) = state.runtime_cache.write() {
        *guard = None;
    }
    crate::jit::clear_screen_cache();
    crate::static_cache::clear_static_cache();
    crate::jit::engine::invalidate_and_reload_styles_cache(
        &state.project_root,
        &state.config.routing.dist_dir,
    );
    crate::jit::scan_and_index_src_routes(&state);
    println!("🧹 [Server Cache Busted] Cleared file_cache, jit_cache, runtime_cache & static_file_cache memory stores.");
    axum::Json(serde_json::json!({ "status": "success", "message": "Cache cleared" }))
        .into_response()
}

pub(super) async fn handle_reload_broadcast(State(state): State<ServerState>) -> impl IntoResponse {
    if state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    if let Ok(mut cache) = state.file_cache.write() {
        cache.clear();
    }
    if let Ok(mut cache) = state.jit_cache.write() {
        cache.clear();
    }
    if let Ok(mut guard) = state.runtime_cache.write() {
        *guard = None;
    }
    crate::jit::clear_screen_cache();
    crate::static_cache::clear_static_cache();
    crate::jit::engine::invalidate_and_reload_styles_cache(
        &state.project_root,
        &state.config.routing.dist_dir,
    );
    crate::jit::scan_and_index_src_routes(&state);

    if let Some(ref tx) = state.hot_reload_tx {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let payload = serde_json::json!({
            "event": "layout_update",
            "reload": true,
            "reason": "manual_reload",
            "timestamp": now_ms,
        });
        let _ = tx.send(payload.to_string());
    }
    state.change_version.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    println!("🔄 [Manual Reload] Cleared caches and broadcast SSE/Polling reload to all connected clients.");
    axum::Json(serde_json::json!({ "status": "success", "message": "Reload triggered" }))
        .into_response()
}
