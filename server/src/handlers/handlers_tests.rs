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

use super::*;
use axum::http::{HeaderMap, HeaderValue};

#[test]
fn test_is_mobile_native_client_detection() {
    // 1. Android Native (Jetpack Compose SDK) via X-Aether-Client header
    let mut h1 = HeaderMap::new();
    h1.insert("x-aether-client", HeaderValue::from_static("native"));
    assert!(is_mobile_native_client(&h1, None));

    // 2. Android Native via Protobuf Accept
    let mut h2 = HeaderMap::new();
    h2.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("application/x-protobuf, application/octet-stream"),
    );
    assert!(is_mobile_native_client(&h2, None));

    // 3. Android Native via Dalvik User-Agent
    let mut h3 = HeaderMap::new();
    h3.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Dalvik/2.1.0 (Linux; U; Android 14; Pixel 8 Build/UD1A.230803.041)",
        ),
    );
    assert!(is_mobile_native_client(&h3, None));

    // 4. iOS Native (SwiftUI SDK) via CFNetwork User-Agent
    let mut h4 = HeaderMap::new();
    h4.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static("AetherApp/1.0 CFNetwork/1496.0.7 Darwin/23.5.0"),
    );
    assert!(is_mobile_native_client(&h4, None));

    // 5. Mobile Web: Chrome on Android MUST NOT be classified as native
    let mut h_chrome_android = HeaderMap::new();
    h_chrome_android.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Mobile Safari/537.36",
        ),
    );
    h_chrome_android.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    );
    assert!(!is_mobile_native_client(&h_chrome_android, None));

    // 6. Mobile Web: Safari on iOS MUST NOT be classified as native
    let mut h_safari_ios = HeaderMap::new();
    h_safari_ios.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1",
        ),
    );
    h_safari_ios.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
    );
    assert!(!is_mobile_native_client(&h_safari_ios, None));

    // 7. Desktop Web: Chrome on macOS MUST NOT be classified as native
    let mut h_desktop = HeaderMap::new();
    h_desktop.insert(
        axum::http::header::USER_AGENT,
        HeaderValue::from_static(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36",
        ),
    );
    assert!(!is_mobile_native_client(&h_desktop, None));

    // 8. Explicit query overrides
    let empty = HeaderMap::new();
    assert!(is_mobile_native_client(&empty, Some("native")));
    assert!(!is_mobile_native_client(&empty, Some("web")));
}

#[test]
fn test_ssr_dict_suppression_for_native_client() {
    let artifacts = aether_web_ssr::CanonicalLayoutArtifacts {
        shell_root_html: r#"<div id="__ae_root__">Hello World</div>"#.to_string(),
        ..Default::default()
    };

    // Web client: compression_dictionary = true -> <link rel="compression-dictionary"> included
    let (web_html, _, _, _) = crate::jit::web::build_web_html_chunks_from_artifacts(
        &artifacts,
        "body { margin: 0; }",
        "test_hash",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        true, // advertise_dict = true
    );
    assert!(web_html
        .contains(r#"<link rel="compression-dictionary" href="/_aether/dict/aether_v1.dict">"#));

    // Mobile Native client: compression_dictionary = false -> <link
    // rel="compression-dictionary"> omitted
    let (native_html, _, _, _) = crate::jit::web::build_web_html_chunks_from_artifacts(
        &artifacts,
        "body { margin: 0; }",
        "test_hash",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        false, // advertise_dict = false
    );
    assert!(!native_html.contains("compression-dictionary"));
}

#[test]
fn test_static_html_dict_link_stripping_for_native_client() {
    let raw_html = r#"<!DOCTYPE html><html><head><link rel="stylesheet" href="/_aether/styles/aether.123.css"><link rel="compression-dictionary" href="/_aether/dict/aether_v1.dict"></head><body><h1>Doc</h1></body></html>"#;
    let mut native_headers = HeaderMap::new();
    native_headers.insert("x-aether-client", HeaderValue::from_static("native"));

    assert!(is_mobile_native_client(&native_headers, None));
    let stripped = strip_compression_dictionary_links(raw_html);
    assert!(!stripped.contains("compression-dictionary"));
    assert!(stripped.contains("aether.123.css"));
    assert!(stripped.contains("<h1>Doc</h1>"));
    // A build under a base path prefixes the dictionary's URL.
    let based = raw_html.replace("/_aether/dict/", "/apps/demo/_aether/dict/");
    assert_eq!(strip_compression_dictionary_links(&based), stripped);
}

#[test]
fn test_wants_markdown_and_doc_alternate_link() {
    let empty = HeaderMap::new();
    assert!(!layout::wants_markdown(None, &empty));
    assert!(layout::wants_markdown(Some("md"), &empty));
    assert!(layout::wants_markdown(Some("markdown"), &empty));

    let mut accept_md = HeaderMap::new();
    accept_md.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/markdown, text/html;q=0.8"),
    );
    assert!(layout::wants_markdown(None, &accept_md));

    let mut accept_html = HeaderMap::new();
    accept_html.insert(
        axum::http::header::ACCEPT,
        HeaderValue::from_static("text/html,application/xhtml+xml"),
    );
    assert!(!layout::wants_markdown(None, &accept_html));

    let doc_artifacts = aether_web_ssr::CanonicalLayoutArtifacts {
        route: "/docs/quickstart".to_string(),
        lfh: aether_common::lfh(b"doc"),
        shell_root_html: r#"<div id="__ae_root__">Doc</div>"#.to_string(),
        ..Default::default()
    };
    let (doc_html, _, _, _) = crate::jit::web::build_web_html_chunks_for_page(
        &doc_artifacts,
        "body { margin: 0; }",
        "test_hash",
        "{}",
        None,
        true,
        None,
        None,
        None,
        None,
        None,
        false,
        false,
        true,
        false,
        Some(vec!["en-US".to_string()]),
    );
    assert!(doc_html.contains(
        r#"<link rel="alternate" type="text/markdown" href="/docs/quickstart?format=md">"#
    ));
}

#[tokio::test]
async fn static_studio_fallback_and_compile_reject_path_traversal() {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tower::ServiceExt;

    let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
    let tmp = std::env::temp_dir().join(format!(
        "aether_aud0054_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let app_dir = tmp.join("app");
    let src_dir = app_dir.join("src");
    let dist_dir = app_dir.join("dist");
    let styles_dir = dist_dir.join("_aether/styles");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&styles_dir).unwrap();

    std::fs::write(tmp.join("secret.css"), "SECRET_CSS").unwrap();
    std::fs::write(tmp.join("secret.txt"), "SECRET_TXT").unwrap();
    std::fs::write(tmp.join("secret.dict"), "SECRET_DICT").unwrap();
    std::fs::write(tmp.join("secret.html"), "<html>SECRET_HTML</html>").unwrap();
    std::fs::write(styles_dir.join("ok.css"), "body{color:red}").unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(tmp.join("secret.html"), dist_dir.join("escaped.html")).unwrap();

    let mut cfg = crate::config::ServerConfig::default();
    cfg.routing.src_dir = "src".to_string();
    cfg.routing.dist_dir = "dist".to_string();
    let state = ServerState {
        resolver: Arc::new(aether_host_resolver::HostResolver::new()),
        hot_reload_tx: None,
        change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        recent_changes: Arc::new(RwLock::new(Vec::new())),
        config: cfg,
        atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        ))),
        file_cache: Arc::new(RwLock::new(HashMap::new())),
        jit_cache: Arc::new(RwLock::new(HashMap::new())),
        lfh_store: Arc::new(RwLock::new(HashMap::new())),
        runtime_cache: Arc::new(RwLock::new(Some(crate::state::RuntimeCacheEntry {
            content: "// stub".to_string(),
            hash: "0".to_string(),
        }))),
        mode: "development".to_string(),
        project_root: app_dir.clone(),
        aether_root: app_dir,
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
    let app = crate::handlers::build_router(state.clone());
    let mut prod_state = state.clone();
    prod_state.mode = "production".to_string();
    let prod_app = crate::handlers::build_router(prod_state);

    // 1. Traversal via percent-decoded %2F in /_aether/styles/* and /_aether/studio/*
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_aether/styles/..%2F..%2F..%2Fsecret.css")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_aether/studio/..%2F..%2F..%2Fsecret.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 2. Traversal via raw .. in fallback static/dict/runtime paths
    for uri in [
        "/../../secret.txt",
        "/_aether/dict/../../../secret.dict",
        "/_aether/scripts/aether.../../secret.js",
    ] {
        let res = app.clone().oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap()).await.unwrap();
        assert_ne!(res.status(), StatusCode::OK, "expected traversal rejection for {uri}");
    }

    // 3. Symlink escape in static_mode is blocked
    #[cfg(unix)]
    {
        let res = prod_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/escaped?serving_mode=static")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_ne!(res.status(), StatusCode::OK);
    }

    // 4. Dev compile rejects traversal filenames directly, and route helpers reject ..
    let compile_resp = super::layout::handle_compile_request(
        axum::extract::State(state),
        axum::Json(super::layout::CompileRequest {
            code: "export default () => null".to_string(),
            filename: "../../pwn.tsx".to_string(),
        }),
    )
    .await
    .into_response();
    assert_eq!(compile_resp.status(), StatusCode::BAD_REQUEST);
    assert!(super::resolve_route_to_source_file(&src_dir, "../../secret").is_none());
    assert!(crate::jit::a2ui::find_a2ui_source(&src_dir, "../../secret").is_none());

    // 5. Legitimate CSS asset still serves 200 OK
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/_aether/styles/ok.css").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), 1024).await.unwrap();
    assert_eq!(&body[..], b"body{color:red}");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[tokio::test]
async fn preload_all_layouts_serves_static_and_studio_on_symlinked_root() {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tower::ServiceExt;

    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
    crate::static_cache::clear_static_cache();
    let prev_screen_cache = crate::jit::SCREEN_CACHE.read().ok().and_then(|g| g.clone());
    let prev_route_index = crate::jit::ROUTE_FILE_INDEX.read().ok().and_then(|g| g.clone());

    let tmp = std::env::temp_dir().join(format!(
        "aether_aud0054_sym_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let real_app = tmp.join("real_app");
    std::fs::create_dir_all(real_app.join("src")).unwrap();
    std::fs::create_dir_all(real_app.join("dist/images")).unwrap();
    std::fs::create_dir_all(real_app.join("server/studio/dist/assets")).unwrap();

    std::fs::write(real_app.join("dist/images/logo.png"), b"PNGDATA").unwrap();
    std::fs::write(real_app.join("dist/hello.txt"), b"HELLO_DIST").unwrap();
    std::fs::write(
        real_app.join("server/studio/dist/assets/live.js"),
        b"console.log('live_studio');",
    )
    .unwrap();

    let outside_secret = tmp.join("outside.png");
    std::fs::write(&outside_secret, b"OUTSIDE_SECRET").unwrap();
    std::os::unix::fs::symlink(&outside_secret, real_app.join("dist/images/escape.png")).unwrap();

    let link_app = tmp.join("link_app");
    std::os::unix::fs::symlink(&real_app, &link_app).unwrap();
    // Non-canonical root path (symlinked directory + `.` segment), matching macOS `/tmp`/`/var` or `./`.
    let noncanon_root = link_app.join(".");

    let mut cfg = crate::config::ServerConfig::default();
    cfg.routing.src_dir = "src".to_string();
    cfg.routing.dist_dir = "dist".to_string();
    let state = ServerState {
        resolver: Arc::new(aether_host_resolver::HostResolver::new()),
        hot_reload_tx: None,
        change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        recent_changes: Arc::new(RwLock::new(Vec::new())),
        config: cfg,
        atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        ))),
        file_cache: Arc::new(RwLock::new(HashMap::new())),
        jit_cache: Arc::new(RwLock::new(HashMap::new())),
        lfh_store: Arc::new(RwLock::new(HashMap::new())),
        runtime_cache: Arc::new(RwLock::new(Some(crate::state::RuntimeCacheEntry {
            content: "// stub".to_string(),
            hash: "0".to_string(),
        }))),
        mode: "development".to_string(),
        project_root: noncanon_root.clone(),
        aether_root: noncanon_root,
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

    crate::jit::preload_all_layouts(&state);
    let app = crate::handlers::build_router(state);

    // 1. Static asset inside preloaded non-canonical dist/ resolves through STATIC_MANIFEST.
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/images/logo.png").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(&axum::body::to_bytes(res.into_body(), 1024).await.unwrap()[..], b"PNGDATA");

    let res = app
        .clone()
        .oneshot(Request::builder().uri("/hello.txt").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(&axum::body::to_bytes(res.into_body(), 1024).await.unwrap()[..], b"HELLO_DIST");

    // 2. Live-disk Studio override inside non-canonical project_root serves from disk.
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/_aether/studio/assets/live.js").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        &axum::body::to_bytes(res.into_body(), 1024).await.unwrap()[..],
        b"console.log('live_studio');"
    );

    // 3. Symlink inside dist/ escaping outside root stays blocked even after preload_all_layouts.
    let res = app
        .oneshot(Request::builder().uri("/images/escape.png").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    crate::static_cache::clear_static_cache();
    if let Ok(mut g) = crate::jit::SCREEN_CACHE.write() {
        *g = prev_screen_cache;
    }
    if let Ok(mut g) = crate::jit::ROUTE_FILE_INDEX.write() {
        *g = prev_route_index;
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn dev_workspace_and_reload_endpoints_return_404_in_production() {
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use std::collections::HashMap;
    use std::sync::{Arc, RwLock};
    use tower::ServiceExt;

    let _cfg = crate::config::override_app_config_for_test(crate::config::AppConfig::default());
    let tmp = std::env::temp_dir().join(format!(
        "aether_aud0055_{}_{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let src_dir = tmp.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(src_dir.join("index.tsx"), "export default () => null;").unwrap();

    let mut cfg = crate::config::ServerConfig::default();
    cfg.routing.src_dir = "src".to_string();
    cfg.routing.dist_dir = "dist".to_string();
    let mut state = ServerState {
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
    state.log_buffer.ingest(
        crate::runtime_logs::IngestLogPayload {
            message: Some("keep in production".to_string()),
            ..Default::default()
        },
        0,
    );
    let prod_app = crate::handlers::build_router(state.clone());

    for (method, uri, body) in [
        ("GET", "/_aether/api/dev/workspace/metadata", None),
        ("GET", "/_aether/api/dev/workspace/changes", None),
        ("GET", "/_aether/api/dev/workspace/diagnostics?path=index.tsx", None),
        ("GET", "/_aether/api/dev/workspace/files?path=index.tsx", None),
        (
            "POST",
            "/_aether/api/dev/workspace/files",
            Some(r#"{"path":"index.tsx","content":"tampered"}"#),
        ),
        ("POST", "/_aether/api/dev/cache/clear", None),
        ("POST", "/_aether/api/dev/reload", None),
        ("POST", "/_aether/api/v1/reload", None),
        ("POST", "/_aether/api/dev/logs/clear", None),
    ] {
        let mut builder = Request::builder().method(method).uri(uri);
        let req = if let Some(json) = body {
            builder = builder.header("content-type", "application/json");
            builder.body(Body::from(json)).unwrap()
        } else {
            builder.body(Body::empty()).unwrap()
        };
        let res = prod_app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "expected 404 for {method} {uri}");
    }
    assert_eq!(state.log_buffer.query(None, None, None, None, None, 10).len(), 1);
    assert_eq!(
        std::fs::read_to_string(src_dir.join("index.tsx")).unwrap(),
        "export default () => null;"
    );

    // Development mode continues to allow workspace metadata and logs/clear.
    state.mode = "development".to_string();
    let dev_app = crate::handlers::build_router(state.clone());
    let res = dev_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_aether/api/dev/workspace/metadata")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let clear_res = dev_app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/_aether/api/dev/logs/clear")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(clear_res.status(), StatusCode::OK);
    assert!(state.log_buffer.query(None, None, None, None, None, 10).is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}
