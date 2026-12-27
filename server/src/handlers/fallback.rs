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

//! The unprefixed fallback route: presets, Markdown, static files and pages.

use super::*;

pub type MarkdownMetadata = DocMetadata;

pub(super) async fn handle_fallback_with_proxy(
    method: axum::http::Method,
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    State(state): State<ServerState>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    if let Some(proxied) =
        crate::backend_proxy::maybe_proxy_request(&method, &headers, &uri, &state, &body).await
    {
        return proxied;
    }
    let base_path = crate::config::get_base_path();
    let raw_path = uri.path();
    let sub_path = if !base_path.is_empty() {
        raw_path.strip_prefix(&base_path).filter(|s| s.starts_with('/')).unwrap_or(raw_path)
    } else {
        raw_path
    };
    if method == axum::http::Method::POST && sub_path == "/_aether/api/v1/push/register" {
        return super::push::handle_push_register(headers, State(state), body).await;
    }
    if method == axum::http::Method::POST && sub_path == "/_aether/api/v1/push/unregister" {
        return super::push::handle_push_unregister(headers, State(state), body).await;
    }
    if method == axum::http::Method::GET && sub_path == "/_aether/sw.js" {
        return super::push::handle_service_worker(State(state)).await;
    }
    if method == axum::http::Method::GET
        && (sub_path == crate::mcp_apps::RESOLVE_PATH || sub_path == crate::mcp_apps::CONTENT_PATH)
    {
        if let Ok(q) = axum::extract::Query::<Vec<(String, String)>>::try_from_uri(&uri) {
            return if sub_path == crate::mcp_apps::RESOLVE_PATH {
                super::mcp_app::handle_mcp_app_resolve(q).await
            } else {
                super::mcp_app::handle_mcp_app_content(q).await
            };
        }
    }
    if sub_path.starts_with("/_aether/push/") || sub_path.starts_with("/_aether/api/push/") {
        return (
            axum::http::StatusCode::NOT_FOUND,
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            r#"{"error":"Unversioned /_aether push endpoints are not supported; use /_aether/api/v1/push/register or /_aether/api/v1/push/unregister"}"#,
        )
            .into_response();
    }
    handle_fallback_preset_resolution(headers, uri, State(state)).await
}

/// Strips a locale URL prefix (`/es/docs` with `"url_strategy": "prefix"`)
/// before resolving the page, selecting the locale through `?lang=` (which
/// outranks the cookie and `Accept-Language`). The URL alone picks the
/// locale, so the response does not `Vary` on them.
pub(super) async fn handle_fallback_preset_resolution(
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    State(state): State<ServerState>,
) -> axum::response::Response {
    let app_cfg = crate::config::get_cached_app_config();
    let base_path = crate::config::get_base_path();
    let raw_path = uri.path();
    let (mounted_under_base, candidate_path) = if !base_path.is_empty() {
        if let Some(sub) = raw_path.strip_prefix(&base_path) {
            if sub.starts_with('/') {
                (true, sub)
            } else {
                (false, raw_path)
            }
        } else {
            (false, raw_path)
        }
    } else {
        (false, raw_path)
    };
    let Some((locale, rest)) =
        crate::locale_prefix::split_locale_prefix(candidate_path, &app_cfg.i18n)
    else {
        return handle_fallback_unprefixed(headers, uri, State(state)).await.into_response();
    };
    let query = crate::locale_prefix::query_with_lang(uri.query(), &locale);
    let mut response = if rest == "/" && !mounted_under_base {
        handle_root_request(headers, axum::extract::RawQuery(Some(query)), State(state))
            .await
            .into_response()
    } else {
        let stripped_path = if mounted_under_base {
            if rest == "/" {
                base_path
            } else {
                format!("{base_path}{rest}")
            }
        } else {
            rest.to_string()
        };
        match format!("{stripped_path}?{query}").parse::<axum::http::Uri>() {
            Ok(stripped) => {
                handle_fallback_unprefixed(headers, stripped, State(state)).await.into_response()
            }
            Err(_) => (axum::http::StatusCode::BAD_REQUEST, "Bad Request").into_response(),
        }
    };
    crate::locale_prefix::strip_locale_vary(response.headers_mut());
    response
}

async fn handle_fallback_unprefixed(
    headers: axum::http::HeaderMap,
    uri: axum::http::Uri,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let raw_path = uri.path();

    if raw_path == "/llms.txt"
        || raw_path == "/docs/llms.txt"
        || raw_path == "/_aether/docs/llms.txt"
    {
        let mut params = std::collections::HashMap::new();
        if let Some(q) = uri.query() {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    params.insert(url_decode(k), url_decode(v));
                }
            }
        }
        return handle_docs_llms_txt_request(headers, State(state), axum::extract::Query(params))
            .await
            .into_response();
    }

    // Guard against undefined client requests
    if raw_path == "/_aether/undefined" {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            r#"{"error":"Invalid request: /_aether/undefined"}"#,
        )
            .into_response();
    }

    // Security & Production Mode Check: Block only Studio workbench routes in production mode
    if raw_path.starts_with("/_aether/studio") && state.mode != "development" {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }

    let styles_dir = crate::jit::web::get_styles_dir_name();
    let clean_styles = styles_dir.trim_matches('/');
    let styles_prefix = format!("/{}/", clean_styles);
    if let Some(css_rel) = raw_path
        .strip_prefix(&styles_prefix)
        .or_else(|| raw_path.strip_prefix("/_aether/styles/"))
        .or_else(|| raw_path.strip_prefix("/_aether/").filter(|p| p.ends_with(".css")))
    {
        return handle_static_css_request(
            Path(CssPathParams { css_hash: css_rel.to_string() }),
            State(state),
        )
        .await
        .into_response();
    }

    if let Some(response) = serve_dev_pill_script(raw_path, &state) {
        return response;
    }

    // Route scripts (routes/<route>.<hash>[.sandbox].js): registry, then the
    // boot-indexed dist copy, else 404 -- never the HTML fallback.
    let base_path = crate::config::get_base_path();
    let route_script_rel =
        raw_path.strip_prefix(aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX).or_else(|| {
            if !base_path.is_empty() {
                raw_path
                    .strip_prefix(&base_path)
                    .and_then(|p| p.strip_prefix(aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX))
            } else {
                None
            }
        });
    if let Some(rel) = route_script_rel {
        let dist_file = get_dist_dir(&state)
            .join(aether_web_ssr::ROUTE_SCRIPTS_URL_PREFIX.trim_start_matches('/'))
            .join(rel);
        let is_dev = state.mode == "development";
        return crate::route_scripts::serve(rel, &headers, || {
            crate::static_cache::get_cached_static_file(&dist_file, is_dev).map(|e| e.bytes.clone())
        });
    }

    if let Some(response) = serve_runtime_script(raw_path, &state) {
        return response;
    }

    if let Some(response) = serve_compression_dictionary(raw_path, &headers, &state) {
        return response;
    }

    let dist_root = get_dist_dir(&state);
    let src_root = state.project_root.join(&state.config.routing.src_dir);
    let stripped_for_static = if !base_path.is_empty() {
        raw_path
            .strip_prefix(&format!("{}/", base_path))
            .unwrap_or_else(|| raw_path.trim_start_matches('/'))
    } else {
        raw_path.trim_start_matches('/')
    };
    let is_standalone_static_html = if raw_path.ends_with(".html") || raw_path.ends_with(".htm") {
        let stem = stripped_for_static.trim_end_matches(".html").trim_end_matches(".htm");
        let has_src_route = src_root.join(format!("{}.tsx", stem)).exists()
            || src_root.join(format!("{}.jsx", stem)).exists()
            || src_root.join(format!("{}.kt", stem)).exists()
            || src_root.join(format!("{}.kts", stem)).exists()
            || src_root.join(format!("{}.swift", stem)).exists()
            || src_root.join(format!("{}.dart", stem)).exists()
            || src_root.join(format!("{}.md", stem)).exists()
            || crate::jit::a2ui::find_a2ui_source(&src_root, stem).is_some();
        let has_dist_pb = dist_root.join(format!("{}.pb", stem)).exists()
            || dist_root.join(format!("{}/index.pb", stem)).exists();
        state.layout_provider.is_none() && !has_src_route && !has_dist_pb
    } else {
        false
    };

    let is_layout_route_extension = (raw_path.ends_with(".html") && !is_standalone_static_html)
        || raw_path.ends_with(".pb")
        || raw_path.ends_with(".md")
        || raw_path.ends_with(".tsx")
        || raw_path.ends_with(".jsx")
        || raw_path.ends_with(".kt")
        || raw_path.ends_with(".kts")
        || raw_path.ends_with(".swift")
        || raw_path.ends_with(".dart")
        || raw_path.ends_with(".a2ui.json")
        || raw_path.ends_with(".a2ui.jsonl")
        || raw_path.ends_with(".a2ui");

    let has_file_extension = raw_path.rsplit('/').next().map(|s| s.contains('.')).unwrap_or(false);
    let is_well_known_static =
        raw_path.starts_with("/.well-known/") || stripped_for_static.starts_with(".well-known/");

    if (has_file_extension || is_well_known_static) && !is_layout_route_extension {
        if let Some(response) = serve_static_file(
            raw_path,
            stripped_for_static,
            &dist_root,
            &src_root,
            &headers,
            &state,
        ) {
            return response;
        }
    }

    // A route is never served as JSON: its page is HTML (and protobuf for
    // native clients). A `.json` path that is not a file in dist -- served
    // just above -- is not found, never a route's page. (`.a2ui.json` is a
    // layout source extension, like `.tsx` or `.kt`.)
    if raw_path.ends_with(".json") && !raw_path.ends_with(".a2ui.json") {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }

    // 0. Check declarative app_config markdown mounts
    let app_cfg = crate::config::get_cached_app_config();
    let src_root = state.project_root.join(&state.config.routing.src_dir);
    if let Some((_path, _rel_path, canonical_route)) =
        resolve_markdown_mount_file(&app_cfg, &state.project_root, &src_root, &raw_path)
    {
        let mut query = layout::LayoutQuery::default();
        if let Some(raw_query) = uri.query() {
            let mut map = std::collections::HashMap::new();
            for pair in raw_query.split('&') {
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
        query.route = canonical_route;
        if layout::wants_protobuf(query.format.as_deref(), &raw_path, &headers) {
            query.format = Some("pb".to_string());
        } else if layout::wants_markdown(query.format.as_deref(), &headers) {
            query.format = Some("md".to_string());
        }
        return layout::handle_web_layout_request(headers, Query(query), State(state))
            .await
            .into_response();
    }

    // 1. Check declarative routing.routes mounts
    for (route_prefix, target_dir) in &state.config.routing.routes {
        let prefix_clean = route_prefix.trim_end_matches('/');
        let clean_raw_path = raw_path.trim_end_matches(".html").trim_end_matches(".md");
        if clean_raw_path == prefix_clean
            || clean_raw_path.starts_with(&format!("{}/", prefix_clean))
        {
            let rel_subpath = clean_raw_path[prefix_clean.len()..].trim_start_matches('/');
            let base_dir = state.project_root.join(target_dir);
            let clean_subpath = rel_subpath;
            let Some(sub_buf) = sanitize_relative_path(clean_subpath) else {
                continue;
            };

            let target_file = if sub_buf.as_os_str().is_empty()
                || clean_subpath == "index"
                || clean_subpath == "README"
            {
                resolve_confined_file(&base_dir, std::path::Path::new("index.md"))
                    .or_else(|| resolve_confined_file(&base_dir, std::path::Path::new("README.md")))
            } else {
                let mut md_buf = sub_buf.clone();
                if let Some(name) = sub_buf.file_name().map(|s| s.to_os_string()) {
                    let mut md_name = name;
                    md_name.push(".md");
                    md_buf.set_file_name(md_name);
                }
                resolve_confined_file(&base_dir, &sub_buf)
                    .or_else(|| resolve_confined_file(&base_dir, &md_buf))
            };

            if let Some(path) = target_file {
                if path.extension().and_then(|s| s.to_str()) == Some("md") {
                    let src_root = state.project_root.join(&state.config.routing.src_dir);
                    let rel_stem = path
                        .strip_prefix(&src_root)
                        .map(|p| p.to_string_lossy().trim_end_matches(".md").to_string())
                        .unwrap_or_else(|_| clean_subpath.to_string());

                    let mut query = layout::LayoutQuery::default();
                    if let Some(raw_query) = uri.query() {
                        let mut map = std::collections::HashMap::new();
                        for pair in raw_query.split('&') {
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
                    let app_cfg = crate::config::get_cached_app_config();
                    let clean_requested_route = aether_common::route::resolve_mount_route(
                        &clean_subpath,
                        &app_cfg.markdown_mounts,
                    );
                    query.route = clean_requested_route.trim_start_matches('/').to_string();
                    if layout::wants_protobuf(query.format.as_deref(), &raw_path, &headers) {
                        query.format = Some("pb".to_string());
                    } else if layout::wants_markdown(query.format.as_deref(), &headers) {
                        query.format = Some("md".to_string());
                    }
                    return layout::handle_web_layout_request(headers, Query(query), State(state))
                        .await
                        .into_response();
                } else if let Ok(bytes) = std::fs::read(&path) {
                    let mime = match path.extension().and_then(|s| s.to_str()) {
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
                        Some("pb") => "application/octet-stream",
                        _ => "application/octet-stream",
                    };
                    return (axum::http::StatusCode::OK, [("Content-Type", mime)], bytes)
                        .into_response();
                }
            }
        }
    }

    let raw_clean_rel = if !base_path.is_empty() {
        if raw_path == base_path || raw_path == format!("{}/", base_path) {
            "".to_string()
        } else if let Some(stripped) = raw_path.strip_prefix(&format!("{}/", base_path)) {
            stripped.to_string()
        } else {
            aether_log!(
                "⚠️  [Server Router] Request '{}' outside active base_path '{}'",
                raw_path,
                base_path
            );
            return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
        }
    } else {
        raw_path.trim_start_matches('/').to_string()
    };

    let clean_rel = raw_clean_rel;
    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    let mut clean_stem = clean_rel.clone();
    for ext in &[
        ".a2ui.jsonl",
        ".a2ui.json",
        ".a2ui",
        ".html",
        ".pb",
        ".tsx",
        ".jsx",
        ".kt",
        ".swift",
        ".dart",
        ".md",
        ".kts",
    ] {
        if let Some(stripped) = clean_stem.strip_suffix(ext) {
            clean_stem = stripped.to_string();
        }
    }

    let default_route = crate::config::get_default_route();
    if clean_stem.is_empty() {
        let def_trimmed = default_route.trim_start_matches('/');
        clean_stem =
            if def_trimmed.is_empty() { "index".to_string() } else { def_trimmed.to_string() };
    }

    // Security & Production Mode Check: Block Studio workbench routes (including when
    // resolved via default_route) in production mode.
    if (clean_stem == "studio" || clean_stem.starts_with("studio/")) && state.mode != "development"
    {
        return (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response();
    }

    let is_configured_route = {
        let app_cfg = crate::config::get_cached_app_config();
        let matches_markdown_mount = app_cfg.markdown_mounts.iter().any(|mount| {
            let m_route =
                mount.get("route").and_then(|r| r.as_str()).unwrap_or("").trim_end_matches('/');
            !m_route.is_empty()
                && (raw_path == m_route || raw_path.starts_with(&format!("{}/", m_route)))
        });
        let matches_app_route = app_cfg.routes.keys().any(|r| {
            let r_clean = r.trim_end_matches('/');
            !r_clean.is_empty()
                && (raw_path == r_clean || raw_path.starts_with(&format!("{}/", r_clean)))
        });
        let matches_server_route = state.config.routing.routes.keys().any(|r| {
            let r_clean = r.trim_end_matches('/');
            !r_clean.is_empty()
                && (raw_path == r_clean || raw_path.starts_with(&format!("{}/", r_clean)))
        });
        matches_markdown_mount || matches_app_route || matches_server_route
    };

    let is_static_asset = !is_configured_route
        && (raw_path.starts_with("/_aether/scripts/")
            || raw_path.starts_with("/_aether/styles/")
            || raw_path.starts_with("/_aether/bundles/")
            || raw_path.starts_with("/_aether/icons/")
            || raw_path.starts_with("/_aether/native_views/")
            || raw_path.starts_with("/native_views/")
            || raw_path.starts_with("/_aether/dict/")
            || raw_path.starts_with("/_aether_scripts/")
            || raw_path.starts_with("/images/")
            || (clean_rel.contains('.')
                && (!clean_rel.ends_with(".html") || is_standalone_static_html)
                && !clean_rel.ends_with(".pb")
                && !clean_rel.ends_with(".md")
                && !clean_rel.ends_with(".tsx")
                && !clean_rel.ends_with(".jsx")
                && !clean_rel.ends_with(".kt")
                && !clean_rel.ends_with(".kts")
                && !clean_rel.ends_with(".swift")
                && !clean_rel.ends_with(".dart")
                && !clean_rel.ends_with(".a2ui.json")
                && !clean_rel.ends_with(".a2ui.jsonl")
                && !clean_rel.ends_with(".a2ui")));

    if !is_static_asset && !clean_stem.is_empty() {
        let mut query = layout::LayoutQuery::default();
        if let Some(raw_query) = uri.query() {
            let mut map = std::collections::HashMap::new();
            for pair in raw_query.split('&') {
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
        query.route = clean_stem.clone();
        if layout::wants_protobuf(query.format.as_deref(), &clean_rel, &headers) {
            query.format = Some("pb".to_string());
        } else if layout::wants_markdown(query.format.as_deref(), &headers) {
            query.format = Some("md".to_string());
        }

        let resp = layout::handle_web_layout_request(
            headers.clone(),
            Query(query.clone()),
            State(state.clone()),
        )
        .await
        .into_response();
        if resp.status() != axum::http::StatusCode::NOT_FOUND {
            return resp;
        }
    }

    if let Some(response) = serve_cached_dist_file(
        raw_path,
        &uri,
        &clean_rel,
        &clean_stem,
        &dist_root,
        &headers,
        &state,
    ) {
        return response;
    }

    if let Some(response) = serve_embedded_asset(raw_path, &clean_rel, &state) {
        return response;
    }

    // Check for custom app-level 404 or error layout
    let cfg = crate::config::get_cached_app_config();
    let candidates: Vec<&str> = vec![
        cfg.errors.get("404").map(|s| s.as_str()).unwrap_or("/404"),
        cfg.errors.get("default").map(|s| s.as_str()).unwrap_or("/error"),
        "/404",
        "/error",
    ];

    for candidate in candidates {
        let clean_err = candidate.trim_start_matches('/');
        if dist_root.join(format!("{}.html", clean_err)).exists()
            || dist_root.join(format!("{}.pb", clean_err)).exists()
        {
            let mut err_query = layout::LayoutQuery::default();
            err_query.route = clean_err.to_string();
            let err_resp = layout::handle_web_layout_request(
                headers.clone(),
                Query(err_query),
                State(state.clone()),
            )
            .await
            .into_response();
            if err_resp.status() == axum::http::StatusCode::OK {
                return (axum::http::StatusCode::NOT_FOUND, err_resp).into_response();
            }
        }
    }

    (axum::http::StatusCode::NOT_FOUND, format!("Route not found: {}", raw_path)).into_response()
}

/// The development pill's controller script; not found outside development.
fn serve_dev_pill_script(raw_path: &str, state: &ServerState) -> Option<axum::response::Response> {
    // Dev pill controller script resolver (dev_pill.js)
    if raw_path == "/_aether/scripts/dev_pill.js" || raw_path == "/scripts/dev_pill.js" {
        if state.mode != "development" {
            return Some((axum::http::StatusCode::NOT_FOUND, "Not Found").into_response());
        }
        let disk_candidates = [
            state.project_root.join("server/studio/dist/scripts/dev_pill.js"),
            get_dist_dir(&state).join("scripts/dev_pill.js"),
        ];
        let mut js_bytes = None;
        for path in &disk_candidates {
            if let Ok(b) = std::fs::read(path) {
                js_bytes = Some(b);
                break;
            }
        }
        let bytes = js_bytes.unwrap_or_else(|| {
            aether_studio_assets::get_embedded_studio_asset("scripts/dev_pill.js")
                .map(|(c, _)| c.as_bytes().to_vec())
                .unwrap_or_default()
        });
        if !bytes.is_empty() {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::header::HeaderValue::from_static(
                    "application/javascript; charset=utf-8",
                ),
            );
            headers.insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::header::HeaderValue::from_static("no-cache, no-store, must-revalidate"),
            );
            return Some((axum::http::StatusCode::OK, headers, bytes).into_response());
        }
    }
    None
}

/// The web runtime (`aether.<hash>.js`, `aether.latest.js`): the dist copy, else the live build.
fn serve_runtime_script(raw_path: &str, state: &ServerState) -> Option<axum::response::Response> {
    // Runtime script resolver (aether.<hash>.js, aether.latest.js)
    if raw_path.starts_with("/_aether/scripts/aether.") && raw_path != "/_aether/scripts/aether.js"
    {
        let rel_buf = sanitize_relative_path(raw_path)?;
        let js_bytes = resolve_confined_file(&get_dist_dir(&state), &rel_buf)
            .and_then(|exact_file| std::fs::read(&exact_file).ok())
            .unwrap_or_else(|| {
                let (live_runtime_js, _live_runtime_hash) =
                    crate::jit::web::get_live_aetherux_runtime(
                        &state.project_root,
                        &state.config.routing.dist_dir,
                        &state.runtime_cache,
                    );
                live_runtime_js.into_bytes()
            });
        let cache_header = if state.mode == "development" {
            "no-cache, no-store, must-revalidate"
        } else {
            "public, max-age=31536000, immutable"
        };
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::header::HeaderValue::from_static("application/javascript; charset=utf-8"),
        );
        headers.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::header::HeaderValue::from_static(cache_header),
        );
        if state.mode == "development" {
            headers.insert(
                axum::http::header::PRAGMA,
                axum::http::header::HeaderValue::from_static("no-cache"),
            );
            headers.insert(
                axum::http::header::EXPIRES,
                axum::http::header::HeaderValue::from_static("0"),
            );
        }
        return Some((axum::http::StatusCode::OK, headers, js_bytes).into_response());
    }
    None
}

/// A page without its `<link rel="compression-dictionary">` tags (whatever
/// their `href`: a build under a `base_path` prefixes it), for native clients,
/// which do not fetch the dictionary.
pub(crate) fn strip_compression_dictionary_links(html: &str) -> String {
    const OPEN: &str = r#"<link rel="compression-dictionary""#;
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(OPEN) {
        let Some(end) = rest[at..].find('>') else { break };
        out.push_str(&rest[..at]);
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out
}

/// The shared Brotli dictionary, for browsers that advertise dictionary transport.
fn serve_compression_dictionary(
    raw_path: &str,
    headers: &axum::http::HeaderMap,
    state: &ServerState,
) -> Option<axum::response::Response> {
    if let Some(ref dict) = state.compression_dict {
        let is_dict_req = raw_path == dict.url_path
            || raw_path == "/_aether/dict/aether.latest.dict"
            || (raw_path.starts_with("/_aether/dict/")
                && (raw_path.ends_with(".dict") || raw_path.ends_with(&dict.name)));
        if is_dict_req {
            if is_mobile_native_client(&headers, None) {
                return Some(axum::http::StatusCode::NO_CONTENT.into_response());
            }
            let etag = format!("\"{}\"", dict.sha256_hex);
            if let Some(if_none_match) =
                headers.get(axum::http::header::IF_NONE_MATCH).and_then(|h| h.to_str().ok())
            {
                if if_none_match.trim() == etag || if_none_match.trim() == "*" {
                    return Some(axum::http::StatusCode::NOT_MODIFIED.into_response());
                }
            }

            let mut headers_map = axum::http::HeaderMap::new();
            headers_map.insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/octet-stream"),
            );
            headers_map.insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("public, max-age=31536000, immutable"),
            );
            let use_as_dict = format!("match=\"{}\", ttl={}", dict.match_pattern, dict.ttl_secs);
            if let Ok(v) = axum::http::HeaderValue::from_str(&use_as_dict) {
                headers_map.insert(axum::http::HeaderName::from_static("use-as-dictionary"), v);
            }
            headers_map.insert(
                axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
                axum::http::HeaderValue::from_static("*"),
            );
            if let Ok(etag_val) = axum::http::HeaderValue::from_str(&etag) {
                headers_map.insert(axum::http::header::ETAG, etag_val);
            }
            return Some(
                (
                    axum::http::StatusCode::OK,
                    headers_map,
                    axum::body::Bytes::copy_from_slice(&dict.bytes),
                )
                    .into_response(),
            );
        }
    } else if raw_path.starts_with("/_aether/dict/") && raw_path.ends_with(".dict") {
        let rel_buf = sanitize_relative_path(raw_path)?;
        if let Some(dist_dict) = resolve_confined_file(&get_dist_dir(&state), &rel_buf) {
            if is_mobile_native_client(&headers, None) {
                return Some(axum::http::StatusCode::NO_CONTENT.into_response());
            }
            if let Ok(dict_bytes) = std::fs::read(&dist_dict) {
                let mut headers_map = axum::http::HeaderMap::new();
                headers_map.insert(
                    axum::http::header::CONTENT_TYPE,
                    axum::http::HeaderValue::from_static("application/octet-stream"),
                );
                headers_map.insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("public, max-age=31536000, immutable"),
                );
                headers_map.insert(
                    axum::http::HeaderName::from_static("use-as-dictionary"),
                    axum::http::HeaderValue::from_static("match=\"/*\", ttl=31536000"),
                );
                headers_map.insert(
                    axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
                    axum::http::HeaderValue::from_static("*"),
                );
                let etag =
                    format!("\"dict_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(&dict_bytes));
                headers_map.insert(
                    axum::http::header::ETAG,
                    axum::http::HeaderValue::from_str(&etag).unwrap(),
                );
                return Some((axum::http::StatusCode::OK, headers_map, dict_bytes).into_response());
            }
        }
    }
    None
}

/// A path with a file extension that is not a route's: served from `dist/` or `src/`.
fn serve_static_file(
    raw_path: &str,
    stripped_for_static: &str,
    dist_root: &std::path::Path,
    src_root: &std::path::Path,
    headers: &axum::http::HeaderMap,
    state: &ServerState,
) -> Option<axum::response::Response> {
    let raw_rel = sanitize_relative_path(raw_path)?;
    let stripped_rel = sanitize_relative_path(stripped_for_static)?;
    let mut active_rel = &raw_rel;
    let mut dist_exact = resolve_confined_file(dist_root, active_rel);
    if dist_exact.is_none() && stripped_rel != raw_rel {
        active_rel = &stripped_rel;
        dist_exact = resolve_confined_file(dist_root, active_rel);
    }
    if state.mode == "development" && dist_exact.is_none() {
        let src_exact = resolve_confined_file(src_root, &raw_rel).or_else(|| {
            if stripped_rel != raw_rel {
                resolve_confined_file(src_root, &stripped_rel)
            } else {
                None
            }
        });
        if let Some(src_exact) = src_exact {
            let _ = std::fs::create_dir_all(dist_root);
            if is_confined_dest_for_write(dist_root, active_rel) {
                let target_dest = dist_root.join(active_rel);
                if let Some(parent) = target_dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::copy(&src_exact, &target_dest);
                dist_exact = resolve_confined_file(dist_root, active_rel);
            }
        }
    }
    let dist_exact = dist_exact?;
    if let Some(cached) =
        crate::static_cache::get_cached_static_file(&dist_exact, state.mode == "development")
    {
        let mime_type = cached.mime_type;
        let is_image = mime_type.starts_with("image/") || raw_path.starts_with("/images/");
        let is_hashed = is_content_hashed_path(raw_path);
        let is_immutable_asset = is_hashed;

        let cache_header = if is_hashed {
            "public, max-age=31536000, immutable"
        } else if is_image {
            "public, max-age=86400, stale-while-revalidate=604800"
        } else if state.mode == "development" {
            "no-cache, must-revalidate"
        } else {
            "public, max-age=86400"
        };
        let mut headers_map = axum::http::HeaderMap::new();
        headers_map.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::header::HeaderValue::from_str(mime_type).unwrap(),
        );
        headers_map.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::header::HeaderValue::from_static(cache_header),
        );

        if let Ok(etag_hdr) = axum::http::header::HeaderValue::from_str(&cached.etag) {
            headers_map.insert(axum::http::header::ETAG, etag_hdr);
        }

        if let Some(if_none_match) =
            headers.get(axum::http::header::IF_NONE_MATCH).and_then(|h| h.to_str().ok())
        {
            if if_none_match.trim() == cached.etag || if_none_match.trim() == "*" {
                return Some((axum::http::StatusCode::NOT_MODIFIED, headers_map).into_response());
            }
        }

        if !is_immutable_asset && !is_image && state.mode == "development" {
            headers_map.insert(
                axum::http::header::PRAGMA,
                axum::http::header::HeaderValue::from_static("no-cache"),
            );
        }

        if state.mode == "development"
            || raw_path.starts_with("/native_views/")
            || raw_path.starts_with("/_aether/native_views/")
        {
            headers_map.insert(
                axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
                axum::http::HeaderValue::from_static("*"),
            );
        }

        let accept_encoding = headers
            .get(axum::http::header::ACCEPT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let supports_br = accept_encoding.contains("br");
        let supports_gzip = accept_encoding.contains("gzip");

        let (body_bytes, encoding_hdr) = if supports_br && cached.br_bytes.is_some() {
            (cached.br_bytes.as_ref().unwrap().clone(), Some("br"))
        } else if supports_gzip && cached.gz_bytes.is_some() {
            (cached.gz_bytes.as_ref().unwrap().clone(), Some("gzip"))
        } else {
            (cached.bytes.clone(), None)
        };

        if let Some(enc) = encoding_hdr {
            headers_map.insert(
                axum::http::header::CONTENT_ENCODING,
                axum::http::HeaderValue::from_static(enc),
            );
        }
        headers_map.append(
            axum::http::header::VARY,
            axum::http::HeaderValue::from_static("Accept-Encoding"),
        );

        let mut res =
            (axum::http::StatusCode::OK, headers_map, (*body_bytes).clone()).into_response();
        if let Some(policy) = &cached.csp_policy {
            res.extensions_mut().insert(crate::security::PrecomputedCsp(policy.clone()));
        }
        return Some(res);
    }
    None
}

/// A file in `dist/` (or the reference app's), through the static file cache: Markdown is
/// rendered, everything else is served with its cache headers and precomputed CSP.
fn serve_cached_dist_file(
    raw_path: &str,
    uri: &axum::http::Uri,
    clean_rel: &str,
    clean_stem: &str,
    dist_root: &std::path::Path,
    headers: &axum::http::HeaderMap,
    state: &ServerState,
) -> Option<axum::response::Response> {
    if matches!(
        clean_rel,
        "dist/a2ui/catalog.json" | "_aether/a2ui/catalog.json" | "a2ui/catalog.json"
    ) {
        let cat_path = dist_root.join("a2ui/catalog.json");
        let cat_json = std::fs::read_to_string(&cat_path).ok().or_else(|| {
            if state.mode == "development" {
                Some(
                    aether_a2ui_compiler::discover_native_views_catalog(Some(
                        state.project_root.as_path(),
                    ))
                    .to_json(),
                )
            } else {
                None
            }
        });
        if let Some(json_body) = cat_json {
            let mut resp_headers = axum::http::HeaderMap::new();
            resp_headers.insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("application/json; charset=utf-8"),
            );
            resp_headers.insert(
                axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
                axum::http::HeaderValue::from_static("*"),
            );
            return Some((axum::http::StatusCode::OK, resp_headers, json_body).into_response());
        }
    }
    let clean_rel_buf = sanitize_relative_path(clean_rel)?;
    if sanitize_relative_path(raw_path).is_none() {
        return None;
    }
    let mut abs_path = dist_root.join(&clean_rel_buf);
    let mut cached_opt = resolve_confined_file(dist_root, &clean_rel_buf).and_then(|confined| {
        abs_path = confined.clone();
        crate::static_cache::get_cached_static_file(&confined, state.mode == "development")
    });
    if cached_opt.is_none() {
        let ref_dist = state.project_root.join("reference_app/dist");
        if let Some(ref_path) = resolve_confined_file(&ref_dist, &clean_rel_buf) {
            if let Some(cached) =
                crate::static_cache::get_cached_static_file(&ref_path, state.mode == "development")
            {
                abs_path = ref_path;
                cached_opt = Some(cached);
            }
        }
    }
    if cached_opt.is_none() {
        if let Some(sub) = clean_rel.strip_prefix("_aether_scripts/") {
            if let Some(sub_buf) = sanitize_relative_path(sub) {
                let scripts_root = dist_root.join("_aether/scripts");
                let ref_scripts_root = state.project_root.join("reference_app/dist/_aether_scripts");
                if let Some(alt_path) = resolve_confined_file(&scripts_root, &sub_buf) {
                    if let Some(cached) = crate::static_cache::get_cached_static_file(
                        &alt_path,
                        state.mode == "development",
                    ) {
                        abs_path = alt_path;
                        cached_opt = Some(cached);
                    }
                } else if let Some(ref_alt) = resolve_confined_file(&ref_scripts_root, &sub_buf) {
                    if let Some(cached) = crate::static_cache::get_cached_static_file(
                        &ref_alt,
                        state.mode == "development",
                    ) {
                        abs_path = ref_alt;
                        cached_opt = Some(cached);
                    }
                }
            }
        }
    }
    if let Some(cached) = cached_opt {
        aether_log!("📁 [Static Handler] Serving path: {}", abs_path.display());
        if abs_path.extension().and_then(|s| s.to_str()) == Some("md") {
            if let Ok(md_content) = std::str::from_utf8(&cached.bytes) {
                let fname = abs_path.file_name().and_then(|s| s.to_str());
                let cfg = crate::config::get_cached_app_config();
                let (screen_proto, title) = aether_md_compiler::build_markdown_screen_pure_pb(
                    md_content,
                    fname,
                    Some(raw_path),
                    None,
                    &cfg.name,
                    &cfg.markdown_mounts,
                );
                // The screen's LFH is a cache key the client and every server
                // replica must agree on, so it is Base62 FNV-1a over the
                // canonical wire form (protocol/wire: map entries sorted,
                // kernel-independent), like the compiler's own screens.
                // Canonicalization can only fail if the runtime cannot
                // re-serialize its own message; then the plain encoding is
                // served, at worst a cache miss.
                #[cfg(feature = "bazel")]
                let pb_bytes = screen_proto.serialize_canonical().unwrap_or_else(|e| {
                    aether_log!(
                        "⚠️  [Static Handler] {}: not in canonical wire form ({e})",
                        abs_path.display()
                    );
                    screen_proto.serialize().map(|b| b.to_vec()).unwrap_or_default()
                });
                #[cfg(not(feature = "bazel"))]
                let pb_bytes = screen_proto.serialize().unwrap_or_default();
                let lfh = aether_common::lfh(&pb_bytes);

                let (latest_hash_opt, latest_url_opt) =
                    crate::jit::engine::resolve_styles_metadata();
                let eff_style_hash = latest_hash_opt.unwrap_or_default();
                let eff_style_url = latest_url_opt.unwrap_or_default();

                if is_protobuf_request(&headers, None) {
                    let mut resp = LayoutResponse::new();
                    resp.set_lfh(lfh.clone());
                    resp.set_styles_hash(eff_style_hash.clone());
                    resp.set_dynamic_state(b"{}");
                    resp.set_visual_tree(&pb_bytes);
                    let query_lang = uri.query().and_then(|q| {
                        q.split('&').find_map(|pair| pair.strip_prefix("lang=")).map(url_decode)
                    });
                    let app_locale = layout::negotiate_request_locale(
                        &headers,
                        query_lang.as_deref(),
                        &cfg.i18n,
                    );
                    layout::stamp_locale_and_direction(
                        &mut resp,
                        &cfg.i18n,
                        &app_locale,
                        &layout::ScreenPins::from_screen(&screen_proto),
                    );
                    if is_mobile_native_client(&headers, None) {
                        let native_req =
                            native_assets::NativeAssetRequest::from_headers(&headers, None);
                        if native_req.epoch_mismatch() {
                            return Some(native_assets::epoch_mismatch_response(&native_req));
                        }
                        let dist_root = state.project_root.join(&state.config.routing.dist_dir);
                        native_assets::finalize_native_response(&mut resp, &native_req, &dist_root);
                    }
                    if let Ok(resp_bytes) = resp.serialize() {
                        let mut resp_headers = axum::http::HeaderMap::with_capacity(5);
                        resp_headers.insert(
                            axum::http::header::CONTENT_TYPE,
                            axum::http::HeaderValue::from_static("application/octet-stream"),
                        );
                        if let Ok(val) = axum::http::HeaderValue::from_str(&eff_style_hash) {
                            resp_headers.insert("X-Aether-Style-Hash", val);
                        }
                        resp_headers
                            .insert("X-Aether-Trust", axum::http::HeaderValue::from_static("1"));
                        resp_headers.insert(
                            axum::http::header::CACHE_CONTROL,
                            axum::http::HeaderValue::from_static("no-cache"),
                        );
                        layout::insert_locale_vary_header(&mut resp_headers, &cfg);
                        return Some(
                            (axum::http::StatusCode::OK, resp_headers, resp_bytes).into_response(),
                        );
                    }
                }

                let doc_route = raw_path.trim_end_matches(".html").trim_end_matches(".md");
                // Markdown screens never emit user scripts and are always trusted.
                let is_route_trusted = true;
                let trust_header_value = "1";
                let mut artifacts =
                    aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust(
                        &pb_bytes,
                        doc_route,
                        &eff_style_url,
                        &eff_style_hash,
                        "{}",
                        true,
                        &*state.atomic_registry.read().unwrap(),
                        is_route_trusted,
                    )
                    .unwrap_or_default();
                layout::apply_route_trust(&mut artifacts, is_route_trusted);

                let full_html = artifacts.shell_root_html;

                return Some(
                    (
                        axum::http::StatusCode::OK,
                        [
                            ("Content-Type", "text/html; charset=utf-8"),
                            ("Cache-Control", "no-cache"),
                            ("X-Aether-Trust", trust_header_value),
                        ],
                        full_html.into_bytes(),
                    )
                        .into_response(),
                );
            }
        }
        if abs_path.extension().and_then(|s| s.to_str()) == Some("html") {
            if let Ok(html_content) = std::str::from_utf8(&cached.bytes) {
                if is_protobuf_request(&headers, None) {
                    let title = clean_stem.to_string();
                    if let Ok(pb_bytes) = wrap_html_in_layout_response(&title, html_content) {
                        let (latest_hash_opt, _) = crate::jit::engine::resolve_styles_metadata();
                        let eff_style_hash = latest_hash_opt.unwrap_or_default();
                        return Some(
                            (
                                axum::http::StatusCode::OK,
                                [
                                    ("Content-Type", "application/octet-stream"),
                                    ("X-Aether-Style-Hash", eff_style_hash.as_str()),
                                    ("Cache-Control", "no-cache"),
                                ],
                                pb_bytes,
                            )
                                .into_response(),
                        );
                    }
                } else if is_mobile_native_client(&headers, None) {
                    let stripped = strip_compression_dictionary_links(&html_content);
                    return Some(
                        (
                            axum::http::StatusCode::OK,
                            [
                                ("Content-Type", "text/html; charset=utf-8"),
                                ("Cache-Control", "no-cache"),
                            ],
                            stripped.into_bytes(),
                        )
                            .into_response(),
                    );
                }
            }
        }

        let mime_type = cached.mime_type;
        let is_image = mime_type.starts_with("image/") || raw_path.starts_with("/images/");
        let is_hashed = is_content_hashed_path(raw_path);
        let is_immutable_asset = is_hashed;

        let cache_header = if is_hashed {
            "public, max-age=31536000, immutable"
        } else if is_image {
            "public, max-age=86400, stale-while-revalidate=604800"
        } else if state.mode == "development" {
            "no-cache, must-revalidate"
        } else {
            "public, max-age=86400"
        };
        let mut headers_map = axum::http::HeaderMap::new();
        headers_map.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::header::HeaderValue::from_str(mime_type).unwrap(),
        );
        headers_map.insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::header::HeaderValue::from_static(cache_header),
        );

        if let Ok(etag_hdr) = axum::http::header::HeaderValue::from_str(&cached.etag) {
            headers_map.insert(axum::http::header::ETAG, etag_hdr);
        }

        if let Some(if_none_match) =
            headers.get(axum::http::header::IF_NONE_MATCH).and_then(|h| h.to_str().ok())
        {
            if if_none_match.trim() == cached.etag || if_none_match.trim() == "*" {
                return Some((axum::http::StatusCode::NOT_MODIFIED, headers_map).into_response());
            }
        }

        if !is_immutable_asset && !is_image && state.mode == "development" {
            headers_map.insert(
                axum::http::header::PRAGMA,
                axum::http::header::HeaderValue::from_static("no-cache"),
            );
            headers_map.insert(
                axum::http::header::EXPIRES,
                axum::http::header::HeaderValue::from_static("0"),
            );
        }

        if state.mode == "development"
            || raw_path.starts_with("/native_views/")
            || raw_path.starts_with("/_aether/native_views/")
        {
            headers_map.insert(
                axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
                axum::http::HeaderValue::from_static("*"),
            );
        }

        if raw_path.contains("/_aether/dict/") || raw_path.ends_with(".dict") {
            if is_mobile_native_client(&headers, None) {
                return Some(axum::http::StatusCode::NO_CONTENT.into_response());
            }
            let match_pat =
                state.compression_dict.as_ref().map(|d| d.match_pattern.as_str()).unwrap_or("/*");
            let ttl = state.compression_dict.as_ref().map(|d| d.ttl_secs).unwrap_or(31536000);
            let val = format!("match=\"{}\", ttl={}", match_pat, ttl);
            if let Ok(v) = axum::http::HeaderValue::from_str(&val) {
                headers_map.insert(axum::http::HeaderName::from_static("use-as-dictionary"), v);
            }
            headers_map.insert(
                axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN,
                axum::http::HeaderValue::from_static("*"),
            );
        }

        let accept_encoding = headers
            .get(axum::http::header::ACCEPT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let supports_br = accept_encoding.contains("br");
        let supports_gzip = accept_encoding.contains("gzip");

        let (body_bytes, encoding_hdr) = if supports_br && cached.br_bytes.is_some() {
            (cached.br_bytes.as_ref().unwrap().clone(), Some("br"))
        } else if supports_gzip && cached.gz_bytes.is_some() {
            (cached.gz_bytes.as_ref().unwrap().clone(), Some("gzip"))
        } else {
            (cached.bytes.clone(), None)
        };

        if let Some(enc) = encoding_hdr {
            headers_map.insert(
                axum::http::header::CONTENT_ENCODING,
                axum::http::HeaderValue::from_static(enc),
            );
        }
        headers_map.append(
            axum::http::header::VARY,
            axum::http::HeaderValue::from_static("Accept-Encoding"),
        );

        let mut res =
            (axum::http::StatusCode::OK, headers_map, (*body_bytes).clone()).into_response();
        if let Some(policy) = &cached.csp_policy {
            res.extensions_mut().insert(crate::security::PrecomputedCsp(policy.clone()));
        }
        return Some(res);
    }
    None
}

/// Assets compiled into the server: the web runtime's, then (development only) Studio's.
fn serve_embedded_asset(
    raw_path: &str,
    clean_rel: &str,
    state: &ServerState,
) -> Option<axum::response::Response> {
    if let Some((content, mime_type)) = aether_web_assets::get_embedded_web_asset(&raw_path)
        .or_else(|| aether_web_assets::get_embedded_web_asset(&clean_rel))
    {
        let is_hashed = is_content_hashed_path(raw_path);
        let cache_control = if is_hashed {
            "public, max-age=31536000, immutable"
        } else if state.mode == "development" {
            "no-cache, must-revalidate"
        } else {
            "public, max-age=86400"
        };
        let etag =
            format!("\"web_asset_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(content.as_bytes()));
        return Some(
            (
                axum::http::StatusCode::OK,
                [
                    (axum::http::header::CONTENT_TYPE, mime_type),
                    (axum::http::header::CACHE_CONTROL, cache_control),
                    (axum::http::header::ETAG, &etag),
                ],
                content.to_string(),
            )
                .into_response(),
        );
    }

    if state.mode == "development" {
        let studio_subpath = raw_path
            .strip_prefix("/_aether/studio/")
            .or_else(|| raw_path.strip_prefix("/_aether/"))
            .unwrap_or(&clean_rel);

        let candidates = [
            studio_subpath.to_string(),
            format!("styles/{}", studio_subpath),
            format!("scripts/{}", studio_subpath),
            format!("images/{}", studio_subpath),
            clean_rel.to_string(),
        ];

        for cand in &candidates {
            if let Some((bytes, mime_type)) =
                aether_studio_assets::get_embedded_studio_asset_bytes(cand)
            {
                let etag =
                    format!("\"studio_asset_{:016x}\"", aether_web_ssr::fnv1a_hash_bytes(bytes));
                return Some(
                    (
                        axum::http::StatusCode::OK,
                        [
                            (axum::http::header::CONTENT_TYPE, mime_type),
                            (axum::http::header::CACHE_CONTROL, "no-cache, must-revalidate"),
                            (axum::http::header::ETAG, &etag),
                        ],
                        bytes.to_vec(),
                    )
                        .into_response(),
                );
            }
            if let Some((content, mime_type)) =
                aether_studio_assets::get_embedded_studio_asset(cand)
            {
                let etag = format!(
                    "\"studio_asset_{:016x}\"",
                    aether_web_ssr::fnv1a_hash_bytes(content.as_bytes())
                );
                return Some(
                    (
                        axum::http::StatusCode::OK,
                        [
                            (axum::http::header::CONTENT_TYPE, mime_type),
                            (axum::http::header::CACHE_CONTROL, "no-cache, must-revalidate"),
                            (axum::http::header::ETAG, &etag),
                        ],
                        content.to_string(),
                    )
                        .into_response(),
                );
            }
        }
    }
    None
}
