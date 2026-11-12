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

//! Docs manifest, `llms.txt`, search index, sitemap, robots and root handlers.

use super::*;

/// Reads a prebuilt docs artifact from `dist/`, if the bundler has produced one.
fn read_docs_dist_file(state: &ServerState, file_name: &str) -> Option<String> {
    let cfg = crate::config::get_cached_app_config();
    let mount_route = cfg
        .markdown_mounts
        .first()
        .and_then(|m| m.get("route").and_then(|r| r.as_str()))
        .unwrap_or("/docs");
    let dist_root = get_dist_dir(state);
    let mount_clean = mount_route.trim_start_matches('/');
    let path = if mount_clean.is_empty() {
        dist_root.join(file_name)
    } else {
        dist_root.join(mount_clean).join(file_name)
    };
    if path.is_file() {
        std::fs::read_to_string(&path).ok()
    } else {
        None
    }
}

/// Builds the docs manifest from source, for when no prebuilt artifact exists.
///
/// This shares its implementation with the bundler. The two used to be separate
/// and had drifted: the copy that lived here silently omitted unlisted
/// documents and several manifest header fields, so a dev server and a built
/// app disagreed about what was searchable.
fn build_docs_manifest_from_source() -> Option<aether_md_compiler::DocsManifest> {
    build_docs_manifest_from_source_for_locale(None)
}

/// [`build_docs_manifest_from_source`] with titles, headings and search rows
/// taken from `<mount>/<locale>/` translations where they exist (`P5`).
pub(crate) fn build_docs_manifest_from_source_for_locale(
    locale: Option<&str>,
) -> Option<aether_md_compiler::DocsManifest> {
    let cfg = crate::config::get_cached_app_config();
    let mount = cfg.markdown_mounts.first()?;
    let mount_dir = mount.get("dir").and_then(|d| d.as_str()).unwrap_or("docs");
    let src_rel = if cfg.src.is_empty() { "src" } else { cfg.src.trim_start_matches("./") };
    let src_cand = cfg.base_dir.join(src_rel).join(mount_dir);
    let resolved_dir = if src_cand.is_dir() { src_cand } else { cfg.base_dir.join(mount_dir) };
    // The mount's own labels (docs title and label, navigation categories) are
    // catalog messages in a requested locale; their configured text is the fallback.
    let bundle = locale.map(|_| crate::config::get_cached_catalog_bundle());
    let label = |key: &str| -> Option<String> {
        let (bundle, locale) = (bundle.as_deref()?, locale?);
        crate::docs_i18n::catalog_text(bundle, locale, key)
    };
    Some(aether_md_compiler::build_docs_manifest_localized(
        mount,
        &resolved_dir,
        &cfg.name,
        locale,
        &label,
    ))
}

/// Serves a JSON body under an ETag, answering conditional requests with 304.
///
/// The docs index is large and changes rarely, which is exactly the shape that
/// benefits from revalidation rather than a purely time-based client cache.
fn json_response_with_etag(
    headers: &axum::http::HeaderMap,
    etag_prefix: &str,
    body: String,
) -> axum::response::Response {
    let etag =
        format!("\"{}_{:016x}\"", etag_prefix, aether_web_ssr::fnv1a_hash_bytes(body.as_bytes()));

    let mut headers_map = axum::http::HeaderMap::new();
    headers_map.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/json; charset=utf-8"),
    );
    // Revalidate every time, but let the ETag make that nearly free.
    headers_map.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-cache, must-revalidate"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&etag) {
        headers_map.insert(axum::http::header::ETAG, v);
    }

    if let Some(if_none_match) =
        headers.get(axum::http::header::IF_NONE_MATCH).and_then(|h| h.to_str().ok())
    {
        if if_none_match.trim() == etag || if_none_match.trim() == "*" {
            return (axum::http::StatusCode::NOT_MODIFIED, headers_map).into_response();
        }
    }

    (axum::http::StatusCode::OK, headers_map, body).into_response()
}

pub(super) async fn handle_docs_manifest_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let body = read_docs_dist_file(&state, "manifest.json").unwrap_or_else(|| {
        build_docs_manifest_from_source()
            .and_then(|m| serde_json::to_string_pretty(&m).ok())
            .unwrap_or_else(|| "{}".to_string())
    });
    json_response_with_etag(&headers, "docs", body)
}

/// Serves a Markdown index of all documentation pages (`/llms.txt` / `/docs/llms.txt`)
/// pointing AI coding agents and crawlers to each page's `?format=md` endpoint.
pub(super) async fn handle_docs_llms_txt_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let lang = params.get("lang").map(String::as_str);
    let manifest_opt = if let Some(l) = lang {
        build_docs_manifest_from_source_for_locale(Some(l))
    } else {
        read_docs_dist_file(&state, "manifest.json")
            .and_then(|s| serde_json::from_str::<aether_md_compiler::DocsManifest>(&s).ok())
            .or_else(build_docs_manifest_from_source)
    };

    let out = if let Some(ref m) = manifest_opt {
        aether_md_compiler::format_llms_txt_for_locale(m, lang)
    } else {
        "# Documentation\n".to_string()
    };

    let etag = format!("\"llms_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(out.as_bytes()));
    let mut headers_map = axum::http::HeaderMap::new();
    headers_map.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/markdown; charset=utf-8"),
    );
    headers_map.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("public, max-age=60, stale-while-revalidate=3600"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&etag) {
        headers_map.insert(axum::http::header::ETAG, v);
    }
    if let Some(if_none_match) =
        headers.get(axum::http::header::IF_NONE_MATCH).and_then(|h| h.to_str().ok())
    {
        if if_none_match.trim() == etag || if_none_match.trim() == "*" {
            return (axum::http::StatusCode::NOT_MODIFIED, headers_map).into_response();
        }
    }
    (axum::http::StatusCode::OK, headers_map, out).into_response()
}

/// Serves the standalone search index that the docs search modal fetches.
pub(super) async fn handle_docs_search_index_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    // `?lang=<tag>` (stamped by the localized docs shell) serves the index
    // built from that locale's translations.
    if let Some(lang) = params.get("lang") {
        let cfg = crate::config::get_cached_app_config();
        if let Some(index) = crate::docs_i18n::localized_search_index(&cfg, lang) {
            let body = serde_json::to_string(&index).unwrap_or_else(|_| "[]".to_string());
            return json_response_with_etag(&headers, "docsidx", body);
        }
    }
    let body = read_docs_dist_file(&state, "search_index.json").unwrap_or_else(|| {
        // No prebuilt index yet. Prefer one carried by a prebuilt manifest, and
        // only parse source as a last resort, so the dev server still serves a
        // working search before the bundler has ever run.
        let index = read_docs_dist_file(&state, "manifest.json")
            .and_then(|s| serde_json::from_str::<aether_md_compiler::DocsManifest>(&s).ok())
            .or_else(build_docs_manifest_from_source)
            .map(|m| m.search_index)
            .unwrap_or_default();
        serde_json::to_string(&index).unwrap_or_else(|_| "[]".to_string())
    });
    json_response_with_etag(&headers, "docsidx", body)
}

pub(super) async fn handle_sitemap_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("127.0.0.1:8080");
    let scheme = if headers
        .get("X-Forwarded-Proto")
        .and_then(|p| p.to_str().ok())
        .map(|p| p == "https")
        .unwrap_or(false)
    {
        "https"
    } else {
        "http"
    };
    let base_origin = format!("{}://{}", scheme, host);

    let dist_root = get_dist_dir(&state);
    let sitemap_path = dist_root.join("sitemap.xml");
    if sitemap_path.is_file() {
        if let Ok(content) = std::fs::read_to_string(&sitemap_path) {
            let updated = content.replace("<loc>/", &format!("<loc>{}/", base_origin));
            let app_cfg = crate::config::get_cached_app_config();
            let src_root = state.project_root.join(&state.config.routing.src_dir);
            let updated =
                crate::locale_prefix::localize_sitemap(&updated, &app_cfg.i18n, &|path| {
                    crate::docs_i18n::markdown_page_locales(
                        &app_cfg,
                        &state.project_root,
                        &src_root,
                        path,
                    )
                });
            return (
                axum::http::StatusCode::OK,
                [("Content-Type", "application/xml; charset=utf-8")],
                updated,
            )
                .into_response();
        }
    }
    (axum::http::StatusCode::NOT_FOUND, "sitemap.xml not found").into_response()
}

pub(super) async fn handle_robots_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("127.0.0.1:8080");
    let scheme = if headers
        .get("X-Forwarded-Proto")
        .and_then(|p| p.to_str().ok())
        .map(|p| p == "https")
        .unwrap_or(false)
    {
        "https"
    } else {
        "http"
    };
    let base_origin = format!("{}://{}", scheme, host);

    let dist_root = get_dist_dir(&state);
    let robots_path = dist_root.join("robots.txt");
    if robots_path.is_file() {
        if let Ok(content) = std::fs::read_to_string(&robots_path) {
            let updated = content.replace("Sitemap: /", &format!("Sitemap: {}/", base_origin));
            return (
                axum::http::StatusCode::OK,
                [("Content-Type", "text/plain; charset=utf-8")],
                updated,
            )
                .into_response();
        }
    }
    (
        axum::http::StatusCode::OK,
        [("Content-Type", "text/plain; charset=utf-8")],
        format!("User-agent: *\nAllow: /\n\nSitemap: {}/sitemap.xml\n", base_origin),
    )
        .into_response()
}

pub(super) async fn handle_root_request(
    headers: axum::http::HeaderMap,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let base_path = crate::config::get_base_path();
    if !base_path.is_empty() {
        let target = match raw_query.as_deref() {
            Some(q) if !q.is_empty() => format!("{}?{}", base_path, q),
            _ => base_path,
        };
        return axum::response::Redirect::temporary(&target).into_response();
    }

    let default_route = crate::config::get_default_route();
    let clean_landing = default_route.trim_start_matches('/');
    let mut query = layout::LayoutQuery::default();
    if let Some(raw) = raw_query {
        let mut map = std::collections::HashMap::new();
        for pair in raw.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                map.insert(url_decode(k), url_decode(v));
            }
        }
        if let Ok(val) = serde_json::from_value::<layout::LayoutQuery>(
            serde_json::to_value(map).unwrap_or_default(),
        ) {
            query = val;
        }
    }
    query.route = clean_landing.to_string();

    if layout::wants_protobuf(query.format.as_deref(), "", &headers) {
        query.format = Some("pb".to_string());
    } else if layout::wants_markdown(query.format.as_deref(), &headers) {
        query.format = Some("md".to_string());
    }

    layout::handle_web_layout_request(headers, Query(query), State(state)).await.into_response()
}
