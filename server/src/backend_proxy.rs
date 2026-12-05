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

//! Development backend proxy and child-process lifecycle (`server.backend`).
//!
//! When `server.backend.url` is configured in `aether_app_config.json`, the
//! Aether server forwards requests matching `dist/_aether/endpoints.json`
//! (same-origin HTTP `url`s and `grpc_path`s) or `server.backend.routes` to
//! the app's backend server. When `server.backend.command` is also set and the
//! server starts in `development` mode, Aether starts the backend process and
//! terminates it on shutdown.

use std::io::Read as _;
use std::path::Path;
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::config::{
    get_base_path, get_cached_app_config, strip_base_path_with, ServerBackendConfig,
};
use crate::handlers::get_dist_dir;
use crate::state::ServerState;

/// Default upstream request timeout (30 seconds) when an endpoint does not
/// specify a custom `timeout_ms`.
pub const DEFAULT_PROXY_TIMEOUT_MS: u32 = 30_000;

/// Schema of `dist/_aether/endpoints.json` written by the bundler.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct EndpointManifest {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub endpoints: Vec<EndpointManifestEntry>,
}

/// One resolved action endpoint entry in `dist/_aether/endpoints.json`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct EndpointManifestEntry {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub mobile: String,
    #[serde(default)]
    pub web: String,
    #[serde(default)]
    pub grpc_path: String,
    #[serde(default)]
    pub endpoint_origin: String,
    #[serde(default)]
    pub timeout_ms: u32,
    #[serde(default)]
    pub auth: String,
}

/// Loads `dist/_aether/endpoints.json` if present on disk, using the static
/// file cache so repeated requests do not re-read unchanged files.
pub fn load_endpoint_manifest(dist_dir: &Path, is_dev: bool) -> Option<EndpointManifest> {
    let manifest_path = dist_dir.join("_aether/endpoints.json");
    let entry = crate::static_cache::get_cached_static_file(&manifest_path, is_dev)?;
    serde_json::from_slice::<EndpointManifest>(&entry.bytes).ok()
}

fn effective_backend_config(state: &ServerState) -> ServerBackendConfig {
    if !state.config.server.backend.url.trim().is_empty()
        || !state.config.server.backend.routes.is_empty()
        || state.config.server.backend.command.is_some()
    {
        return state.config.server.backend.clone();
    }
    get_cached_app_config().server.backend.clone()
}

/// Checks whether `raw_path` should be proxied to `server.backend.url` and, if
/// so, returns the upstream `(backend_url, timeout_ms)`.
pub fn resolve_proxy_target(state: &ServerState, raw_path: &str) -> Option<(String, u32)> {
    let backend = effective_backend_config(state);
    let base_url = backend.url.trim().trim_end_matches('/').to_string();
    if base_url.is_empty() {
        return None;
    }

    let bp = get_base_path();
    let stripped = strip_base_path_with(raw_path, &bp);
    if raw_path == "/_aether"
        || raw_path.starts_with("/_aether/")
        || stripped == "/_aether"
        || stripped.starts_with("/_aether/")
    {
        return None;
    }

    // 1. Check `dist/_aether/endpoints.json` for same-origin action URLs and gRPC paths.
    let dist_dir = get_dist_dir(state);
    if let Some(manifest) = load_endpoint_manifest(&dist_dir, state.mode == "development") {
        for entry in &manifest.endpoints {
            if !entry.endpoint_origin.trim().is_empty() {
                continue;
            }
            let timeout =
                if entry.timeout_ms > 0 { entry.timeout_ms } else { DEFAULT_PROXY_TIMEOUT_MS };
            let url_pat = entry.url.trim();
            if !url_pat.is_empty()
                && (stripped == url_pat
                    || raw_path == url_pat
                    || aether_common::route::is_rpc_allowed(
                        stripped,
                        std::slice::from_ref(&entry.url),
                    )
                    || aether_common::route::is_rpc_allowed(
                        raw_path,
                        std::slice::from_ref(&entry.url),
                    ))
            {
                return Some((base_url, timeout));
            }
            let grpc_pat = entry.grpc_path.trim();
            if !grpc_pat.is_empty() && (stripped == grpc_pat || raw_path == grpc_pat) {
                return Some((base_url, timeout));
            }
        }
    }

    // 2. Check explicit `server.backend.routes` patterns.
    let app_cfg = get_cached_app_config();
    let endpoints_cfg = app_cfg
        .endpoints
        .as_ref()
        .and_then(|v| aether_common::endpoints::EndpointsConfig::from_json(v).ok());

    if !backend.routes.is_empty()
        && (aether_common::route::is_rpc_allowed(stripped, &backend.routes)
            || aether_common::route::is_rpc_allowed(raw_path, &backend.routes))
    {
        let timeout = endpoints_cfg
            .as_ref()
            .map(|ec| ec.resolve(stripped).timeout_ms)
            .filter(|&t| t > 0)
            .unwrap_or(DEFAULT_PROXY_TIMEOUT_MS);
        return Some((base_url, timeout));
    }

    // 3. If `endpoints` in `aether_app_config.json` maps a route to gRPC (and
    // `dist/_aether/endpoints.json` was not built yet), match its resolved `grpc_path`.
    if let Some(ref ec) = endpoints_cfg {
        for pat in backend.routes.iter().chain(app_cfg.sandbox.allowed_rpc.iter()) {
            let probe = pat.trim_end_matches('*');
            let resolved = ec.resolve(probe);
            if resolved.endpoint_origin.is_empty()
                && !resolved.grpc_path.is_empty()
                && (stripped == resolved.grpc_path || raw_path == resolved.grpc_path)
            {
                let timeout = if resolved.timeout_ms > 0 {
                    resolved.timeout_ms
                } else {
                    DEFAULT_PROXY_TIMEOUT_MS
                };
                return Some((base_url, timeout));
            }
        }
    }

    None
}

fn is_hop_by_hop_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "host"
            | "content-length"
    )
}

/// Proxies the request to `server.backend.url` if `uri.path()` matches a
/// configured backend route or an entry in `dist/_aether/endpoints.json`.
pub async fn maybe_proxy_request(
    method: &Method,
    headers: &HeaderMap,
    uri: &Uri,
    state: &ServerState,
    body: &[u8],
) -> Option<Response> {
    let (base_url, timeout_ms) = resolve_proxy_target(state, uri.path())?;
    let path_and_query = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or(uri.path());
    let target_url = format!("{base_url}{path_and_query}");
    let method_str = method.as_str().to_string();

    let mut forwarded_headers: Vec<(String, String)> = Vec::with_capacity(headers.len());
    for (name, value) in headers.iter() {
        if is_hop_by_hop_header(name.as_str()) {
            continue;
        }
        if let Ok(v) = value.to_str() {
            forwarded_headers.push((name.as_str().to_string(), v.to_string()));
        }
    }
    let body_vec = body.to_vec();

    let result = tokio::task::spawn_blocking(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_millis(u64::from(timeout_ms)))
            .redirects(0)
            .build();
        let mut req = agent.request(&method_str, &target_url);
        for (k, v) in &forwarded_headers {
            req = req.set(k, v);
        }
        let call_res =
            if !body_vec.is_empty() || matches!(method_str.as_str(), "POST" | "PUT" | "PATCH") {
                req.send_bytes(&body_vec)
            } else {
                req.call()
            };

        let resp = match call_res {
            Ok(r) => r,
            Err(ureq::Error::Status(_code, r)) => r,
            Err(ureq::Error::Transport(t)) => return Err(t.to_string()),
        };

        let status = resp.status();
        let mut resp_headers: Vec<(String, String)> = Vec::new();
        for name in resp.headers_names() {
            if is_hop_by_hop_header(&name) {
                continue;
            }
            for val in resp.all(&name) {
                resp_headers.push((name.clone(), val.to_string()));
            }
        }
        let mut resp_body = Vec::new();
        let _ = resp.into_reader().read_to_end(&mut resp_body);
        Ok((status, resp_headers, resp_body))
    })
    .await;

    match result {
        Ok(Ok((status, resp_headers, resp_body))) => {
            let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
            let mut builder = Response::builder().status(status_code);
            if let Some(hmap) = builder.headers_mut() {
                for (k, v) in resp_headers {
                    if let (Ok(hname), Ok(hval)) =
                        (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(&v))
                    {
                        hmap.append(hname, hval);
                    }
                }
            }
            Some(
                builder
                    .body(Body::from(resp_body))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            )
        }
        Ok(Err(err)) => Some(
            (
                StatusCode::BAD_GATEWAY,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                serde_json::json!({
                    "error": format!("backend proxy error: {err}")
                })
                .to_string(),
            )
                .into_response(),
        ),
        Err(join_err) => Some(
            (
                StatusCode::BAD_GATEWAY,
                [(axum::http::header::CONTENT_TYPE, "application/json")],
                serde_json::json!({
                    "error": format!("backend proxy task failed: {join_err}")
                })
                .to_string(),
            )
                .into_response(),
        ),
    }
}

/// Spawns `server.backend.command` as a child process when configured in
/// development mode. Setting `kill_on_drop(true)` ensures the child process is
/// terminated when the returned handle is dropped on server shutdown.
pub fn spawn_backend_process(
    backend: &ServerBackendConfig,
    project_root: &Path,
) -> Option<tokio::process::Child> {
    let command_str = backend.command.as_deref()?.trim();
    if command_str.is_empty() {
        return None;
    }
    if std::env::var_os("AETHER_BACKEND_SPAWNED").is_some() {
        return None;
    }

    println!("🔌 [Backend] Starting development backend: {command_str}");
    #[cfg(unix)]
    let mut cmd = {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(command_str);
        c
    };
    #[cfg(not(unix))]
    let mut cmd = {
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(command_str);
        c
    };

    cmd.current_dir(project_root)
        .env("AETHER_ROOT", project_root)
        .env("AETHER_BACKEND_SPAWNED", "1")
        .kill_on_drop(true);

    match cmd.spawn() {
        Ok(child) => Some(child),
        Err(err) => {
            eprintln!("⚠️  [Backend] Failed to spawn '{}': {}", command_str, err);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mode, Server};
    use axum::routing::{get, post};
    use axum::Router;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

    fn temp_app_dir() -> std::path::PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "aether_backend_proxy_test_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).expect("create src");
        std::fs::create_dir_all(dir.join("dist/_aether")).expect("create dist/_aether");
        dir
    }

    #[tokio::test]
    async fn proxies_endpoints_json_and_backend_routes_while_keeping_pages_local() {
        let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind upstream");
        let upstream_addr = listener.local_addr().expect("local_addr");
        let upstream_router = Router::new()
            .route(
                "/api/a2ui",
                post(|headers: HeaderMap, body: String| async move {
                    let custom = headers
                        .get("x-test-header")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("missing")
                        .to_string();
                    (
                        StatusCode::OK,
                        [
                            ("content-type", "application/json".to_string()),
                            ("x-upstream-echo", custom),
                        ],
                        format!(r#"{{"proxied":true,"body":{body}}}"#),
                    )
                }),
            )
            .route(
                "/aetherux.protocol.AetherActionService/SubmitAction",
                post(|body: axum::body::Bytes| async move {
                    (
                        StatusCode::OK,
                        [("content-type", "application/grpc+proto"), ("grpc-status", "0")],
                        body,
                    )
                }),
            )
            .route("/custom/hook", get(|| async { (StatusCode::CREATED, "hook-ok") }));
        let upstream_task = tokio::spawn(async move {
            let _ = axum::serve(listener, upstream_router).await;
        });

        let app_dir = temp_app_dir();
        std::fs::write(
            app_dir.join("aether_app_config.json"),
            format!(
                r#"{{
  "name": "ProxyTest",
  "sandbox": {{
    "trusted_routes": ["index.tsx"],
    "allowed_rpc": ["/api/a2ui"]
  }},
  "server": {{
    "backend": {{
      "url": "http://{upstream_addr}",
      "routes": ["/custom/*"]
    }}
  }}
}}"#
            ),
        )
        .expect("write config");
        std::fs::write(
            app_dir.join("src/index.tsx"),
            "export default function Index() { return <Text>Local Index Page</Text>; }\n",
        )
        .expect("write index.tsx");
        std::fs::write(
            app_dir.join("dist/_aether/endpoints.json"),
            r#"{
  "version": 1,
  "endpoints": [
    {
      "url": "/api/a2ui",
      "mobile": "grpc",
      "web": "http",
      "grpc_path": "/aetherux.protocol.AetherActionService/SubmitAction",
      "endpoint_origin": "",
      "timeout_ms": 5000,
      "auth": "none"
    },
    {
      "url": "/external/only",
      "mobile": "http",
      "web": "http",
      "grpc_path": "",
      "endpoint_origin": "https://api.example.com",
      "timeout_ms": 5000,
      "auth": "none"
    }
  ]
}"#,
        )
        .expect("write endpoints.json");

        let server =
            Server::builder(&app_dir).mode(Mode::Development).build().expect("build server");

        // 1. `/api/a2ui` from `endpoints.json` is proxied with headers and body.
        let resp = server
            .handle(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/api/a2ui")
                    .header("content-type", "application/json")
                    .header("x-test-header", "hello-proxy")
                    .body(Body::from(r#"{"event":"book"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers().get("x-upstream-echo").and_then(|v| v.to_str().ok()),
            Some("hello-proxy")
        );
        let body_bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let body_str = String::from_utf8_lossy(&body_bytes);
        assert!(body_str.contains(r#""proxied":true"#), "got: {body_str}");
        assert!(body_str.contains(r#""event":"book""#), "got: {body_str}");

        // 2. `grpc_path` from `endpoints.json` is also proxied.
        let grpc_resp = server
            .handle(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/aetherux.protocol.AetherActionService/SubmitAction")
                    .header("content-type", "application/grpc+proto")
                    .body(Body::from(vec![0, 0, 0, 0, 2, 8, 1]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(grpc_resp.status(), StatusCode::OK);
        assert_eq!(grpc_resp.headers().get("grpc-status").and_then(|v| v.to_str().ok()), Some("0"));

        // 3. `/custom/hook` from `server.backend.routes` is proxied.
        let hook_resp = server
            .handle(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/custom/hook")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hook_resp.status(), StatusCode::CREATED);

        // 4. External-origin entry in `endpoints.json` is NOT proxied locally.
        assert!(resolve_proxy_target(server.state(), "/external/only").is_none());

        // 5. Local page route `/index` is NOT proxied and is served by Aether.
        let page_resp = server
            .handle(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/index")
                    .header("accept", "text/html")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(page_resp.status(), StatusCode::OK);
        let page_html = String::from_utf8_lossy(
            &axum::body::to_bytes(page_resp.into_body(), 1024 * 1024).await.unwrap(),
        )
        .into_owned();
        assert!(page_html.contains("Local Index Page"), "got: {page_html}");

        upstream_task.abort();
        let _ = std::fs::remove_dir_all(&app_dir);
    }

    #[tokio::test]
    async fn spawn_backend_process_starts_and_stops_command() {
        let app_dir = temp_app_dir();
        let marker = app_dir.join("started.txt");
        let cfg = ServerBackendConfig {
            url: "http://127.0.0.1:9999".to_string(),
            command: Some(format!("echo ready > {} && sleep 30", marker.display())),
            routes: Vec::new(),
        };
        let mut child = spawn_backend_process(&cfg, &app_dir).expect("spawn child");
        for _ in 0..40 {
            if marker.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(marker.exists(), "backend command should have created marker file");
        let _ = child.kill().await;
        let _ = std::fs::remove_dir_all(&app_dir);
    }
}
