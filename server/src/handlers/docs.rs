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

fn is_valid_host_header(raw: &str) -> bool {
    if raw.is_empty() || raw.contains('@') || raw.contains("..") {
        return false;
    }
    let (host, port_opt) = if let Some(rest) = raw.strip_prefix('[') {
        let Some((inside, after)) = rest.split_once(']') else {
            return false;
        };
        if inside.is_empty()
            || !inside.contains(':')
            || !inside.bytes().all(|b| b.is_ascii_hexdigit() || b == b':')
        {
            return false;
        }
        let port = if let Some(p) = after.strip_prefix(':') {
            Some(p)
        } else if after.is_empty() {
            None
        } else {
            return false;
        };
        (inside, port)
    } else {
        if raw.contains('[') || raw.contains(']') {
            return false;
        }
        match raw.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (raw, None),
        }
    };
    if host.is_empty()
        || !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
        || (!raw.starts_with('[') && host.contains(':'))
        || host.starts_with('.')
        || host.ends_with('.')
        || host.starts_with('-')
        || host.ends_with('-')
    {
        return false;
    }
    if let Some(p) = port_opt {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) || p.parse::<u16>().is_err() {
            return false;
        }
    }
    true
}

fn safe_host_header(headers: &axum::http::HeaderMap) -> &str {
    let raw = headers
        .get(axum::http::header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(str::trim)
        .unwrap_or("127.0.0.1:8080");
    if is_valid_host_header(raw) {
        raw
    } else {
        "127.0.0.1:8080"
    }
}

fn base_origin_from_headers(headers: &axum::http::HeaderMap) -> String {
    let host = safe_host_header(headers);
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
    format!("{}://{}", scheme, host)
}

fn normalize_public_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let (scheme, authority) = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("https://")
    {
        ("https", &trimmed[8..])
    } else if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("http://") {
        ("http", &trimmed[7..])
    } else {
        return None;
    };
    if authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
        || authority.chars().any(char::is_whitespace)
        || !is_valid_host_header(authority)
    {
        return None;
    }
    Some(format!("{}://{}", scheme, authority))
}

fn base_origin_for_request(state: &ServerState, headers: &axum::http::HeaderMap) -> String {
    let app_cfg = crate::config::get_cached_app_config();
    let configured = state
        .config
        .server
        .public_origin
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            app_cfg.server.public_origin.as_deref().map(str::trim).filter(|s| !s.is_empty())
        });
    if let Some(raw) = configured {
        return normalize_public_origin(raw).unwrap_or_else(|| "http://127.0.0.1:8080".to_string());
    }
    base_origin_from_headers(headers)
}

pub(super) async fn handle_sitemap_request(
    headers: axum::http::HeaderMap,
    State(state): State<ServerState>,
) -> impl IntoResponse {
    let base_origin = base_origin_for_request(&state, &headers);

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
    let base_origin = base_origin_for_request(&state, &headers);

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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{header, HeaderMap, HeaderValue};

    #[test]
    fn host_header_sanitizes_xml_and_control_injection() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("app.example.com:8443"));
        h.insert("X-Forwarded-Proto", HeaderValue::from_static("https"));
        assert_eq!(base_origin_from_headers(&h), "https://app.example.com:8443");

        let mut h_ipv6 = HeaderMap::new();
        h_ipv6.insert(header::HOST, HeaderValue::from_static("[::1]:8080"));
        assert_eq!(base_origin_from_headers(&h_ipv6), "http://[::1]:8080");

        for malicious in [
            "evil.com</loc><script>alert(1)</script>",
            "evil.com\" onmouseover=\"alert(1)",
            "user@evil.com",
            "evil.com/path",
            "::1",
            "example.com:8080:9090",
            "[::1",
            "foo]",
            "a[b]c",
            "example.com:abc",
            "example.com:",
            ".",
            "-",
            ":",
            "",
        ] {
            let mut bad = HeaderMap::new();
            bad.insert(header::HOST, HeaderValue::from_static(malicious));
            assert_eq!(
                base_origin_from_headers(&bad),
                "http://127.0.0.1:8080",
                "expected fallback for invalid host {malicious:?}"
            );
        }
    }

    #[tokio::test]
    async fn sitemap_and_robots_reject_injected_host_header() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use std::collections::HashMap;
        use std::sync::{Arc, RwLock};
        use tower::ServiceExt;

        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let tmp = std::env::temp_dir().join(format!(
            "aether_aud0056_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let dist_dir = tmp.join("dist");
        std::fs::create_dir_all(&dist_dir).unwrap();
        std::fs::write(
            dist_dir.join("sitemap.xml"),
            r#"<?xml version="1.0"?><urlset><url><loc>/docs</loc></url></urlset>"#,
        )
        .unwrap();

        let mut cfg = crate::config::ServerConfig::default();
        cfg.routing.dist_dir = "dist".to_string();
        let state = ServerState {
            resolver: Arc::new(aether_host_resolver::HostResolver::new()),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: cfg,
            atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
                aether_web_ssr::CompilationMode::Production,
            ))),
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "production".to_string(),
            project_root: tmp.clone(),
            aether_root: tmp.clone(),
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };
        let app = crate::handlers::build_router(state);

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/sitemap.xml")
                    .header(header::HOST, "evil.com</loc><pwn/>")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body =
            String::from_utf8(axum::body::to_bytes(res.into_body(), 4096).await.unwrap().to_vec())
                .unwrap();
        assert!(!body.contains("<pwn/>"), "unexpected XML injection: {body}");
        assert!(body.contains("<loc>http://127.0.0.1:8080/docs</loc>"), "{body}");

        let robots_res = app
            .oneshot(
                Request::builder()
                    .uri("/robots.txt")
                    .header(header::HOST, "evil.com</loc><pwn/>")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(robots_res.status(), StatusCode::OK);
        let robots_body = String::from_utf8(
            axum::body::to_bytes(robots_res.into_body(), 4096).await.unwrap().to_vec(),
        )
        .unwrap();
        assert!(
            robots_body.contains("Sitemap: http://127.0.0.1:8080/sitemap.xml"),
            "{robots_body}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn sitemap_and_robots_prefer_configured_public_origin_over_host_header() {
        use axum::{
            body::Body,
            http::{header, Request, StatusCode},
        };
        use std::collections::HashMap;
        use std::sync::{Arc, RwLock};
        use tower::ServiceExt;

        let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
        let tmp = std::env::temp_dir().join(format!(
            "aether_public_origin_{}_{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let dist = tmp.join("dist");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(
            dist.join("sitemap.xml"),
            "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\"><url><loc>/docs</loc></url></urlset>",
        )
        .unwrap();

        let mut cfg = crate::config::ServerConfig::default();
        cfg.routing.dist_dir = "dist".to_string();
        cfg.server.public_origin = Some("https://app.example.com/".to_string());
        let state = ServerState {
            resolver: Arc::new(aether_host_resolver::HostResolver::new()),
            hot_reload_tx: None,
            change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            recent_changes: Arc::new(RwLock::new(Vec::new())),
            config: cfg,
            atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
                aether_web_ssr::CompilationMode::Production,
            ))),
            file_cache: Arc::new(RwLock::new(HashMap::new())),
            jit_cache: Arc::new(RwLock::new(HashMap::new())),
            lfh_store: Arc::new(RwLock::new(HashMap::new())),
            runtime_cache: Arc::new(RwLock::new(None)),
            mode: "production".to_string(),
            project_root: tmp.clone(),
            aether_root: tmp.clone(),
            is_ready: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            active_sse_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            connected_clients: Arc::new(RwLock::new(HashMap::new())),
            next_sse_counter: Arc::new(std::sync::atomic::AtomicU64::new(1)),
            compression_dict: None,
            log_buffer: Arc::new(crate::runtime_logs::LogBuffer::new(100, None)),
            authenticator: None,
            layout_provider: None,
            push_token_store: Arc::new(crate::push::InMemoryPushTokenStore::new()),
            sse_subscribe_tokens: Arc::new(crate::state::SseSubscribeTokenStore::new()),
        };
        let app = crate::handlers::build_router(state);

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/sitemap.xml")
                    .header(header::HOST, "attacker.example")
                    .header("X-Forwarded-Proto", "http")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body =
            String::from_utf8(axum::body::to_bytes(res.into_body(), 4096).await.unwrap().to_vec())
                .unwrap();
        assert!(body.contains("<loc>https://app.example.com/docs</loc>"), "{body}");
        assert!(!body.contains("attacker.example"), "{body}");

        let robots_res = app
            .oneshot(
                Request::builder()
                    .uri("/robots.txt")
                    .header(header::HOST, "attacker.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(robots_res.status(), StatusCode::OK);
        let robots_body = String::from_utf8(
            axum::body::to_bytes(robots_res.into_body(), 4096).await.unwrap().to_vec(),
        )
        .unwrap();
        assert!(
            robots_body.contains("Sitemap: https://app.example.com/sitemap.xml"),
            "{robots_body}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
