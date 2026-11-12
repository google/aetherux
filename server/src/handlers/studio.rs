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
    if state.mode != "development" {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }

    let clean_rel = asset_path.trim_start_matches('/');
    let stripped_studio = clean_rel.strip_prefix("studio/").unwrap_or(clean_rel);

    let candidates = [
        stripped_studio.to_string(),
        format!("styles/{}", stripped_studio),
        format!("scripts/{}", stripped_studio),
        format!("images/{}", stripped_studio),
        clean_rel.to_string(),
    ];

    // 1. In development mode, prioritize live disk files in server/studio for instant iteration
    if state.mode == "development" {
        let mut candidate_paths = Vec::new();
        for cand in &candidates {
            candidate_paths.push(state.project_root.join("server/studio/dist").join(cand));
            candidate_paths.push(state.project_root.join("server/studio/src").join(cand));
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
