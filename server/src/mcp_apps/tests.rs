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

//! End-to-end tests of the resolver against a fake in-process MCP server.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use base64::Engine as _;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;

const PAGE: &str = "<!doctype html><html><body><h1>Flights</h1><script>1</script></body></html>";

/// What the fake server saw in one POST.
#[derive(Clone, Debug, Default)]
struct Seen {
    method: String,
    cookie: Option<String>,
    authorization: Option<String>,
    session: Option<String>,
    protocol: Option<String>,
    accept: Option<String>,
    api_version: Option<String>,
}

/// A fake MCP server speaking Streamable HTTP.
#[derive(Default)]
struct Fake {
    /// `resources/read` results by URI.
    resources: Mutex<HashMap<String, Value>>,
    sse: AtomicBool,
    read_delay_ms: AtomicU64,
    reads: AtomicUsize,
    inflight: AtomicUsize,
    max_inflight: AtomicUsize,
    deletes: AtomicUsize,
    seen: Mutex<Vec<Seen>>,
}

impl Fake {
    fn with_page(uri: &str) -> Arc<Fake> {
        let fake = Arc::new(Fake::default());
        fake.add(uri, html_result(PAGE, standard_ui()));
        fake
    }

    fn add(&self, uri: &str, result: Value) {
        self.resources.lock().unwrap().insert(uri.to_string(), result);
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

fn standard_ui() -> Value {
    json!({
        "csp": {
            "connectDomains": ["https://api.flights.example"],
            "resourceDomains": ["https://cdn.flights.example", "'unsafe-eval'"],
        },
        "permissions": { "geolocation": {} },
        "prefersBorder": true,
    })
}

fn html_result(html: &str, ui: Value) -> Value {
    json!({
        "contents": [
            { "uri": "ui://flights/search", "mimeType": "text/plain", "text": "not this" },
            {
                "uri": "ui://flights/search",
                "mimeType": "text/html;profile=mcp-app",
                "text": html,
                "_meta": { "ui": ui },
            }
        ]
    })
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
}

fn rpc_response(fake: &Fake, value: Value, session: Option<&str>) -> Response {
    let mut res = if fake.sse.load(Ordering::SeqCst) {
        let body = format!(
            ": hello\n\nevent: message\ndata: {}\n\ndata: {}\n\n",
            json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": {} }),
            value
        );
        ([("content-type", "text/event-stream")], body).into_response()
    } else {
        ([("content-type", "application/json")], value.to_string()).into_response()
    };
    if let Some(session) = session {
        res.headers_mut().insert("mcp-session-id", session.parse().unwrap());
    }
    res
}

async fn fake_post(State(fake): State<Arc<Fake>>, headers: HeaderMap, body: String) -> Response {
    let msg: Value = serde_json::from_str(&body).expect("JSON-RPC body");
    let method = msg["method"].as_str().unwrap_or_default().to_string();
    let seen = Seen {
        method: method.clone(),
        cookie: header(&headers, "cookie"),
        authorization: header(&headers, "authorization"),
        session: header(&headers, "mcp-session-id"),
        protocol: header(&headers, "mcp-protocol-version"),
        accept: header(&headers, "accept"),
        api_version: header(&headers, "x-api-version"),
    };
    fake.seen.lock().unwrap().push(seen.clone());
    let now = fake.inflight.fetch_add(1, Ordering::SeqCst) + 1;
    fake.max_inflight.fetch_max(now, Ordering::SeqCst);
    let res = match method.as_str() {
        "initialize" => rpc_response(
            &fake,
            json!({
                "jsonrpc": "2.0",
                "id": msg["id"],
                "result": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": { "resources": {} },
                    "serverInfo": { "name": "fake", "version": "1" }
                }
            }),
            Some("sess-1"),
        ),
        "notifications/initialized" if seen.session.as_deref() == Some("sess-1") => {
            StatusCode::ACCEPTED.into_response()
        }
        "resources/read" if seen.session.as_deref() == Some("sess-1") => {
            fake.reads.fetch_add(1, Ordering::SeqCst);
            let delay = fake.read_delay_ms.load(Ordering::SeqCst);
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
            let uri = msg["params"]["uri"].as_str().unwrap_or_default();
            let found = fake.resources.lock().unwrap().get(uri).cloned();
            let value = match found {
                Some(result) => json!({ "jsonrpc": "2.0", "id": msg["id"], "result": result }),
                None => json!({
                    "jsonrpc": "2.0",
                    "id": msg["id"],
                    "error": { "code": -32002, "message": "Resource not found" }
                }),
            };
            rpc_response(&fake, value, None)
        }
        _ => (StatusCode::BAD_REQUEST, "bad session").into_response(),
    };
    fake.inflight.fetch_sub(1, Ordering::SeqCst);
    res
}

async fn fake_delete(State(fake): State<Arc<Fake>>) -> StatusCode {
    fake.deletes.fetch_add(1, Ordering::SeqCst);
    StatusCode::OK
}

/// Serves `fake` on a loopback port; returns the MCP endpoint URL.
async fn start(fake: Arc<Fake>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = Router::new()
        .route("/mcp", post(fake_post).delete(fake_delete))
        .route("/broken", post(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route("/notrpc", post(|| async { ([("content-type", "application/json")], "[1,2") }))
        .with_state(fake);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/mcp")
}

struct StaticCredentials(Option<&'static str>);

impl McpCredentialSource for StaticCredentials {
    fn bearer_token(&self, _provider: &str) -> Option<String> {
        self.0.map(str::to_string)
    }
}

fn test_service() -> McpAppService {
    McpAppService::new(Arc::new(StaticCredentials(Some("tok-123"))))
}

fn app_config_json(url: &str, embeds: Value) -> Value {
    json!({
        "mcp": {
            "servers": {
                "flights": {
                    "url": url,
                    "headers": { "X-Api-Version": "1" },
                    "auth": { "credential_provider": "flights" },
                    "uri_prefixes": ["ui://flights/"],
                    "formats": ["html"]
                },
                "other": { "url": url, "uri_prefixes": ["ui://other/"] }
            },
            "embeds": embeds
        },
        "sandbox": {
            "trusted_embeds": [ { "server": "flights", "uris": ["ui://flights/*"] } ]
        }
    })
}

fn mcp_config(url: &str, embeds: Value) -> McpConfig {
    McpConfig::from_app_config(&app_config_json(url, embeds)).expect("valid config")
}

fn pairs(query: &[(&str, &str)]) -> Vec<(String, String)> {
    query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

async fn body_json(res: Response) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("JSON: {bytes:?}"))
}

async fn body_text(res: Response) -> String {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn header_str<'a>(res: &'a Response, name: &str) -> &'a str {
    res.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("")
}

/// The decoded query of a proxy URL.
fn proxy_query(url: &str) -> Vec<(String, String)> {
    let query = url.strip_prefix("/_aether/api/v1/mcp_apps/resource?").expect("proxy URL");
    query
        .split('&')
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap();
            (
                k.to_string(),
                percent_encoding::percent_decode_str(v).decode_utf8().unwrap().to_string(),
            )
        })
        .collect()
}

async fn expect_error(
    service: &McpAppService,
    cfg: &McpConfig,
    query: &[(&str, &str)],
    status: StatusCode,
    kind: &str,
) -> String {
    let res = handle_resolve(service, &Ok(cfg.clone()), &pairs(query)).await;
    assert_eq!(res.status(), status, "{query:?}");
    assert_eq!(header_str(&res, "content-type"), "application/json");
    assert_eq!(header_str(&res, "cache-control"), "no-store");
    let body = body_json(res).await;
    assert_eq!(body["kind"], kind, "{query:?}: {body}");
    body["error"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn resolves_and_proxies_a_trusted_html_resource() {
    let fake = Fake::with_page("ui://flights/search");
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({ "cache_ttl_seconds": 60 }));
    let service = test_service();

    let res =
        handle_resolve(&service, &Ok(cfg.clone()), &pairs(&[("uri", "ui://flights/search")])).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_str(&res, "content-type"), "application/json");
    let body = body_json(res).await;
    assert_eq!(body["format"], "html");
    assert_eq!(body["trusted"], true);
    assert_eq!(
        body["meta"],
        json!({
            "csp": {
                "connectDomains": ["https://api.flights.example"],
                "resourceDomains": ["https://cdn.flights.example"],
                "frameDomains": [],
                "baseUriDomains": []
            },
            "permissions": ["geolocation"],
            "prefersBorder": true,
            "domain": null
        })
    );
    let proxy = body["url"].as_str().unwrap();
    assert!(
        proxy.starts_with(
            "/_aether/api/v1/mcp_apps/resource?server=flights&uri=ui%3A%2F%2Fflights%2Fsearch&v="
        ),
        "{proxy}"
    );

    // The MCP handshake, as the server saw it.
    let seen = fake.seen();
    let methods: Vec<&str> = seen.iter().map(|s| s.method.as_str()).collect();
    assert_eq!(methods, ["initialize", "notifications/initialized", "resources/read"]);
    assert_eq!(seen[0].session, None);
    assert_eq!(seen[0].protocol, None);
    for s in &seen {
        assert_eq!(s.accept.as_deref(), Some("application/json, text/event-stream"));
        assert_eq!(s.api_version.as_deref(), Some("1"));
        assert_eq!(s.authorization.as_deref(), Some("Bearer tok-123"));
        assert_eq!(s.cookie, None);
    }
    for s in &seen[1..] {
        assert_eq!(s.session.as_deref(), Some("sess-1"));
        assert_eq!(s.protocol.as_deref(), Some("2025-06-18"));
    }

    // The proxy serves the HTML under the resource's CSP, cacheable for the TTL.
    let query = proxy_query(proxy);
    let res = handle_content(&service, &Ok(cfg.clone()), &query).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_str(&res, "content-type"), "text/html;profile=mcp-app");
    assert_eq!(header_str(&res, "x-aether-trust"), "trusted");
    assert_eq!(header_str(&res, "x-content-type-options"), "nosniff");
    assert_eq!(header_str(&res, "cache-control"), "public, max-age=60, immutable");
    let csp = header_str(&res, "content-security-policy").to_string();
    assert!(csp.starts_with("default-src 'none'; "), "{csp}");
    assert!(csp.contains("connect-src https://api.flights.example"), "{csp}");
    assert!(csp.contains("script-src 'unsafe-inline' https://cdn.flights.example"), "{csp}");
    assert!(csp.contains("frame-src 'none'") && csp.contains("base-uri 'none'"), "{csp}");
    assert!(csp.contains("worker-src 'self' blob:"), "{csp}");
    assert!(csp.contains("frame-ancestors 'self'") && csp.contains("sandbox allow-scripts"));
    assert!(!csp.contains("unsafe-eval"), "{csp}");
    assert_eq!(body_text(res).await, PAGE);
    // Served from the cache: one upstream read in all.
    assert_eq!(fake.reads.load(Ordering::SeqCst), 1);

    // A stale or missing `v` still gets the current document, uncacheable.
    let mut stale = query.clone();
    stale.retain(|(k, _)| k != "v");
    stale.push(("v".to_string(), "0000000000000000".to_string()));
    let res = handle_content(&service, &Ok(cfg.clone()), &stale).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_str(&res, "cache-control"), "no-store");
    let mut unversioned = query.clone();
    unversioned.retain(|(k, _)| k != "v");
    let res = handle_content(&service, &Ok(cfg), &unversioned).await;
    assert_eq!(header_str(&res, "cache-control"), "no-store");

    // The session is ended (best effort, off-thread).
    for _ in 0..50 {
        if fake.deletes.load(Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(fake.deletes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn embeds_are_untrusted_without_a_matching_rule() {
    let fake = Fake::with_page("ui://other/widget");
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({}));
    let service = test_service();
    let resolved = service
        .resolve(&cfg, &McpAppQuery::from_pairs(&pairs(&[("uri", "ui://other/widget")])).unwrap())
        .await
        .unwrap();
    assert_eq!(resolved.server, "other");
    assert!(!resolved.trusted);
    let query = proxy_query(&resolved.proxy_url());
    let res = handle_content(&service, &Ok(cfg.clone()), &query).await;
    assert_eq!(header_str(&res, "x-aether-trust"), "untrusted");

    // The trusted rule covers `flights` only: the same URI named for
    // `flights` explicitly would be untrusted too, as it is outside the glob.
    fake.add("ui://other/widget2", html_result(PAGE, json!({})));
    let resolved = service
        .resolve(
            &cfg,
            &McpAppQuery::from_pairs(&pairs(&[
                ("uri", "ui://other/widget2"),
                ("server", "flights"),
            ]))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resolved.server, "flights");
    assert!(!resolved.trusted);
    // Trust is part of the version, so a trust change never reuses a cached
    // proxy response.
    let trusted = ResolvedEmbed { trusted: true, ..resolved.clone() };
    assert_ne!(trusted.version(), resolved.version());
}

#[tokio::test]
async fn reads_sse_responses_and_base64_blobs() {
    let fake = Arc::new(Fake::default());
    fake.sse.store(true, Ordering::SeqCst);
    fake.add(
        "ui://flights/blob",
        json!({
            "contents": [{
                "uri": "ui://flights/blob",
                "mimeType": "text/html; profile=\"mcp-app\"",
                "blob": base64::engine::general_purpose::STANDARD.encode(PAGE),
            }],
            "_meta": { "ui": { "csp": { "frameDomains": ["https://maps.example"] } } }
        }),
    );
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({}));
    let service = test_service();
    let resolved = service
        .resolve(&cfg, &McpAppQuery::from_pairs(&pairs(&[("uri", "ui://flights/blob")])).unwrap())
        .await
        .unwrap();
    assert_eq!(resolved.resource.html.as_deref(), Some(PAGE.as_bytes()));
    // `_meta.ui` falls back to the result's.
    assert_eq!(resolved.resource.meta.frame_domains, vec!["https://maps.example"]);
}

#[tokio::test]
async fn caches_per_key_for_the_ttl_and_shares_concurrent_reads() {
    let fake = Fake::with_page("ui://flights/search");
    fake.add("ui://flights/other", html_result("<p>other</p>", json!({})));
    fake.read_delay_ms.store(100, Ordering::SeqCst);
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({ "cache_ttl_seconds": 300 }));
    let service = test_service();
    let q = McpAppQuery::from_pairs(&pairs(&[("uri", "ui://flights/search")])).unwrap();

    // Three concurrent resolutions of one key make one upstream read.
    let (a, b, c) = tokio::join!(
        service.resolve(&cfg, &q),
        service.resolve(&cfg, &q),
        service.resolve(&cfg, &q)
    );
    assert_eq!(a.unwrap().resource, b.unwrap().resource);
    c.unwrap();
    assert_eq!(fake.reads.load(Ordering::SeqCst), 1);
    service.resolve(&cfg, &q).await.unwrap();
    assert_eq!(fake.reads.load(Ordering::SeqCst), 1);
    assert!(service.inflight.lock().unwrap().is_empty());

    // Another URI is another key.
    let q2 = McpAppQuery::from_pairs(&pairs(&[("uri", "ui://flights/other")])).unwrap();
    service.resolve(&cfg, &q2).await.unwrap();
    assert_eq!(fake.reads.load(Ordering::SeqCst), 2);

    // A TTL of 0 disables the cache, and makes versioned responses `no-cache`.
    let uncached = mcp_config(&url, json!({ "cache_ttl_seconds": 0 }));
    let resolved = service.resolve(&uncached, &q).await.unwrap();
    service.resolve(&uncached, &q).await.unwrap();
    assert_eq!(fake.reads.load(Ordering::SeqCst), 4);
    let res = handle_content(&service, &Ok(uncached), &proxy_query(&resolved.proxy_url())).await;
    assert_eq!(header_str(&res, "cache-control"), "no-cache");
}

#[tokio::test]
async fn limits_concurrent_upstream_reads() {
    let fake = Arc::new(Fake::default());
    for i in 0..4 {
        fake.add(&format!("ui://flights/{i}"), html_result(PAGE, json!({})));
    }
    fake.read_delay_ms.store(80, Ordering::SeqCst);
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({ "max_concurrent": 1, "cache_ttl_seconds": 0 }));
    let service = test_service();
    let queries: Vec<McpAppQuery> = (0..4)
        .map(|i| McpAppQuery::from_pairs(&pairs(&[("uri", &format!("ui://flights/{i}"))])).unwrap())
        .collect();
    let results = futures_join_all(&service, &cfg, &queries).await;
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(fake.reads.load(Ordering::SeqCst), 4);
    assert_eq!(fake.max_inflight.load(Ordering::SeqCst), 1);
}

async fn futures_join_all(
    service: &McpAppService,
    cfg: &McpConfig,
    queries: &[McpAppQuery],
) -> Vec<Result<ResolvedEmbed, McpAppError>> {
    let (a, b, c, d) = tokio::join!(
        service.resolve(cfg, &queries[0]),
        service.resolve(cfg, &queries[1]),
        service.resolve(cfg, &queries[2]),
        service.resolve(cfg, &queries[3]),
    );
    vec![a, b, c, d]
}

#[tokio::test]
async fn upstream_timeouts_are_504() {
    let fake = Fake::with_page("ui://flights/search");
    fake.read_delay_ms.store(3_000, Ordering::SeqCst);
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({ "timeout_ms": 300 }));
    let service = test_service();
    let started = Instant::now();
    let message = expect_error(
        &service,
        &cfg,
        &[("uri", "ui://flights/search")],
        StatusCode::GATEWAY_TIMEOUT,
        "resolve",
    )
    .await;
    assert!(message.contains("in time"), "{message}");
    assert!(started.elapsed() < Duration::from_millis(2_000), "{:?}", started.elapsed());
}

#[tokio::test]
async fn request_and_resolution_errors_follow_the_contract() {
    let fake = Fake::with_page("ui://flights/search");
    fake.add(
        "ui://flights/text",
        json!({ "contents": [{ "uri": "ui://flights/text", "mimeType": "text/html", "text": "x" }] }),
    );
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({}));
    let service = test_service();
    use StatusCode as S;

    expect_error(&service, &cfg, &[], S::BAD_REQUEST, "resolve").await;
    expect_error(&service, &cfg, &[("uri", "https://evil.example/")], S::BAD_REQUEST, "resolve")
        .await;
    expect_error(&service, &cfg, &[("uri", "ui://flights/../x")], S::BAD_REQUEST, "resolve").await;
    expect_error(
        &service,
        &cfg,
        &[("uri", "ui://flights/a"), ("uri", "ui://other/b")],
        S::BAD_REQUEST,
        "resolve",
    )
    .await;
    let m = expect_error(&service, &cfg, &[("uri", "ui://cars/x")], S::NOT_FOUND, "resolve").await;
    assert!(m.contains("no MCP server routes"), "{m}");
    let m = expect_error(
        &service,
        &cfg,
        &[("uri", "ui://flights/search"), ("server", "cars")],
        S::NOT_FOUND,
        "resolve",
    )
    .await;
    assert!(m.contains("cars"), "{m}");
    expect_error(&service, &cfg, &[("uri", "ui://flights/missing")], S::NOT_FOUND, "resolve").await;
    expect_error(
        &service,
        &cfg,
        &[("uri", "ui://flights/search"), ("accept", "aether")],
        S::UNSUPPORTED_MEDIA_TYPE,
        "format",
    )
    .await;
    // Only a `profile=mcp-app` document is an MCP App.
    expect_error(
        &service,
        &cfg,
        &[("uri", "ui://flights/text")],
        S::UNSUPPORTED_MEDIA_TYPE,
        "format",
    )
    .await;
    // `accept` lists are negotiated in order; unknown entries are skipped.
    let res = handle_resolve(
        &service,
        &Ok(cfg.clone()),
        &pairs(&[("uri", "ui://flights/search"), ("accept", "aether,pdf"), ("accept", "html")]),
    )
    .await;
    assert_eq!(res.status(), S::OK);

    // The server or the app refusing HTML.
    let aether_only = McpConfig::from_app_config(&json!({
        "mcp": { "servers": { "s": { "url": url, "formats": ["aether"] } } }
    }))
    .unwrap();
    expect_error(
        &service,
        &aether_only,
        &[("uri", "ui://flights/search")],
        S::UNSUPPORTED_MEDIA_TYPE,
        "format",
    )
    .await;
    let app_aether_only = mcp_config(&url, json!({ "accepted_formats": ["aether"] }));
    expect_error(
        &service,
        &app_aether_only,
        &[("uri", "ui://flights/search")],
        S::UNSUPPORTED_MEDIA_TYPE,
        "format",
    )
    .await;

    // Host-only resolution.
    let host = mcp_config(&url, json!({ "resolver": "host" }));
    expect_error(&service, &host, &[("uri", "ui://flights/search")], S::NOT_FOUND, "policy").await;

    // Upstream failures.
    let base = url.trim_end_matches("/mcp");
    for upstream in
        [format!("{base}/broken"), format!("{base}/notrpc"), "http://127.0.0.1:1/mcp".to_string()]
    {
        let broken = mcp_config(&upstream, json!({}));
        expect_error(
            &service,
            &broken,
            &[("uri", "ui://flights/search")],
            S::BAD_GATEWAY,
            "resolve",
        )
        .await;
    }

    // A credential provider with no credential fails closed.
    let no_creds = McpAppService::new(Arc::new(StaticCredentials(None)));
    let m =
        expect_error(&no_creds, &cfg, &[("uri", "ui://flights/search")], S::BAD_GATEWAY, "resolve")
            .await;
    assert!(m.contains("credential provider"), "{m}");

    // A malformed config is a 500 that does not echo the config.
    let res = handle_resolve(
        &service,
        &Err("`mcp.servers.s.headers.X` secret detail".to_string()),
        &pairs(&[("uri", "ui://flights/search")]),
    )
    .await;
    assert_eq!(res.status(), S::INTERNAL_SERVER_ERROR);
    let body = body_json(res).await;
    assert!(!body["error"].as_str().unwrap().contains("secret"), "{body}");
}

#[tokio::test]
async fn hostile_metadata_cannot_inject_headers() {
    let fake = Arc::new(Fake::default());
    fake.add(
        "ui://flights/evil",
        html_result(
            PAGE,
            json!({
                "csp": {
                    "connectDomains": ["https://ok.example", "https://x.example\r\nSet-Cookie: a=b"],
                    "resourceDomains": ["* 'unsafe-eval'", "https://x.example; script-src *"],
                    "baseUriDomains": ["'self'"],
                },
                "permissions": ["camera", "usb"],
                "domain": "evil\r\n.example",
            }),
        ),
    );
    let url = start(fake).await;
    let cfg = mcp_config(&url, json!({}));
    let service = test_service();
    let resolved = service
        .resolve(&cfg, &McpAppQuery::from_pairs(&pairs(&[("uri", "ui://flights/evil")])).unwrap())
        .await
        .unwrap();
    assert_eq!(resolved.resource.meta.connect_domains, vec!["https://ok.example"]);
    assert!(resolved.resource.meta.resource_domains.is_empty());
    assert!(resolved.resource.meta.base_uri_domains.is_empty());
    assert_eq!(resolved.resource.meta.permissions, vec!["camera"]);
    assert_eq!(resolved.resource.meta.domain, None);
    let res = handle_content(&service, &Ok(cfg), &proxy_query(&resolved.proxy_url())).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().get("set-cookie").is_none());
    let csp = header_str(&res, "content-security-policy");
    assert!(!csp.contains("unsafe-eval") && !csp.contains('*'), "{csp}");
    assert!(csp.contains("base-uri 'none'"), "{csp}");
}

#[tokio::test]
async fn endpoints_never_forward_the_users_cookies() {
    let fake = Fake::with_page("ui://flights/search");
    let url = start(fake.clone()).await;
    let mut raw = app_config_json(&url, json!({}));
    // The process-wide service reads credentials from the environment; this
    // server needs none.
    raw["mcp"]["servers"]["flights"].as_object_mut().unwrap().remove("auth");
    let app = crate::config::AppConfig {
        mcp: raw.get("mcp").cloned(),
        sandbox: crate::config::AppSandboxConfig {
            trusted_embeds: raw.pointer("/sandbox/trusted_embeds").cloned(),
            ..Default::default()
        },
        ..Default::default()
    };
    let _guard = crate::config::override_app_config_for_test(app);
    let router: Router = Router::new()
        .route(RESOLVE_PATH, get(crate::handlers::mcp_app::handle_mcp_app_resolve))
        .route(CONTENT_PATH, get(crate::handlers::mcp_app::handle_mcp_app_content));

    let req = Request::builder()
        .uri("/_aether/api/v1/mcp_apps/resolve?uri=ui%3A%2F%2Fflights%2Fsearch&accept=html")
        .header("cookie", "session=secret-user-cookie")
        .header("authorization", "Bearer user-token")
        .body(Body::empty())
        .unwrap();
    let res = router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["trusted"], true);

    let req = Request::builder()
        .uri(body["url"].as_str().unwrap())
        .header("cookie", "session=secret-user-cookie")
        .body(Body::empty())
        .unwrap();
    let res = router.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(header_str(&res, "cache-control"), "public, max-age=300, immutable");

    for s in fake.seen() {
        assert_eq!(s.cookie, None, "{s:?}");
        assert_eq!(s.authorization, None, "{s:?}");
    }
}

#[tokio::test]
async fn cancelled_resolutions_release_their_slot_and_permit() {
    let fake = Fake::with_page("ui://flights/search");
    fake.read_delay_ms.store(400, Ordering::SeqCst);
    let url = start(fake.clone()).await;
    let cfg = mcp_config(&url, json!({ "max_concurrent": 1, "cache_ttl_seconds": 0 }));
    let service = test_service();
    let q = McpAppQuery::from_pairs(&pairs(&[("uri", "ui://flights/search")])).unwrap();
    // The client goes away mid-read.
    let cancelled =
        tokio::time::timeout(Duration::from_millis(100), service.resolve(&cfg, &q)).await;
    assert!(cancelled.is_err());
    assert!(service.inflight.lock().unwrap().is_empty());
    // The abandoned read keeps its permit until it finishes; the next
    // resolution waits for it rather than exceeding `max_concurrent`.
    fake.read_delay_ms.store(0, Ordering::SeqCst);
    service.resolve(&cfg, &q).await.unwrap();
    assert_eq!(fake.max_inflight.load(Ordering::SeqCst), 1);
}

fn build_sample_pb_bytes(uri: &str) -> Vec<u8> {
    use protobuf::Serialize as _;
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_title("Seat Map");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("seat_root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut label = layout_rust_proto::UINode::new();
    label.set_id("seat_label");
    label.set_type(layout_rust_proto::NodeType::Text);
    label.set_text_value("Choose seat 12A");
    root.children_mut().push(label);
    screen.set_root(root);

    let mut meta = layout_rust_proto::McpAppMeta::new();
    meta.set_resource_uri(uri);
    meta.csp_connect_domains_mut().push("https://api.seats.example");
    meta.csp_resource_domains_mut().push("https://cdn.seats.example");
    meta.csp_base_uri_domains_mut().push("https://seats.example");
    meta.permissions_mut().push("clipboardWrite");
    meta.permissions_mut().push("unknownPerm");
    meta.set_prefers_border(false);
    screen.set_mcp_app_meta(meta);

    let mut resp = layout_rust_proto::LayoutResponse::new();
    resp.set_visual_tree(screen.serialize().expect("serialize UIScreen"));
    resp.serialize().expect("serialize LayoutResponse")
}

async fn body_bytes(res: Response) -> Vec<u8> {
    axum::body::to_bytes(res.into_body(), MAX_RESOURCE_BYTES + 1024).await.unwrap().to_vec()
}

#[tokio::test]
async fn resolves_and_proxies_native_pb_and_transcodes_html_fallback() {
    let pb_bytes = build_sample_pb_bytes("ui://other/seat-pb");
    let fake = Arc::new(Fake::default());
    // `.pb`-only resource with NO `_meta.ui` in JSON: falls back to `UIScreen.mcp_app_meta`.
    fake.add(
        "ui://other/seat-pb",
        json!({
            "contents": [{
                "uri": "ui://other/seat-pb",
                "mimeType": "application/x-aether-pb; profile=\"mcp-app\"",
                "blob": base64::engine::general_purpose::STANDARD.encode(&pb_bytes),
            }]
        }),
    );
    fake.add(
        "ui://flights/seat-pb-html-only-server",
        json!({
            "contents": [{
                "uri": "ui://flights/seat-pb-html-only-server",
                "mimeType": "application/x-aether-pb; profile=\"mcp-app\"",
                "blob": base64::engine::general_purpose::STANDARD.encode(&pb_bytes),
            }]
        }),
    );
    let url = start(fake).await;
    let cfg = mcp_config(&url, json!({}));
    let service = test_service();

    // 1. Native client (`accept=aether,html`) negotiates `"aether"` on an unrestricted server
    // (`other`) and fetches `.pb` bytes, while an HTML-pinned server (`flights`) transcodes to
    // HTML.
    let q_restricted = McpAppQuery::from_pairs(&pairs(&[
        ("uri", "ui://flights/seat-pb-html-only-server"),
        ("accept", "aether,html"),
    ]))
    .unwrap();
    assert_eq!(service.resolve(&cfg, &q_restricted).await.unwrap().format, McpAppFormat::Html);

    let q_aether = McpAppQuery::from_pairs(&pairs(&[
        ("uri", "ui://other/seat-pb"),
        ("accept", "aether,html"),
    ]))
    .unwrap();
    let resolved_pb = service.resolve(&cfg, &q_aether).await.unwrap();
    assert_eq!(resolved_pb.format, McpAppFormat::Aether);
    assert!(resolved_pb.proxy_url().ends_with("&format=aether"), "{}", resolved_pb.proxy_url());
    assert_eq!(resolved_pb.resource.meta.connect_domains, vec!["https://api.seats.example"]);
    assert_eq!(resolved_pb.resource.meta.resource_domains, vec!["https://cdn.seats.example"]);
    assert_eq!(resolved_pb.resource.meta.base_uri_domains, vec!["https://seats.example"]);
    assert_eq!(resolved_pb.resource.meta.permissions, vec!["clipboardWrite"]);
    assert_eq!(resolved_pb.resource.meta.prefers_border, Some(false));

    let res_pb =
        handle_content(&service, &Ok(cfg.clone()), &proxy_query(&resolved_pb.proxy_url())).await;
    assert_eq!(res_pb.status(), StatusCode::OK);
    assert_eq!(header_str(&res_pb, "content-type"), MCP_APP_AETHER_PB_MIME_TYPE);
    assert_eq!(header_str(&res_pb, "content-security-policy"), "default-src 'none'; sandbox");
    assert_eq!(header_str(&res_pb, "cache-control"), "public, max-age=300, immutable");
    assert_eq!(body_bytes(res_pb).await, pb_bytes);

    // 2. Web / HTML-only client (`accept=html`) negotiates `"html"` and receives a
    // self-contained transcoded HTML document with valid script hashes and guest plugin.
    let q_html =
        McpAppQuery::from_pairs(&pairs(&[("uri", "ui://other/seat-pb"), ("accept", "html")]))
            .unwrap();
    let resolved_html = service.resolve(&cfg, &q_html).await.unwrap();
    assert_eq!(resolved_html.format, McpAppFormat::Html);
    assert!(!resolved_html.proxy_url().contains("format=aether"));
    assert_ne!(resolved_html.version(), resolved_pb.version());

    let res_html =
        handle_content(&service, &Ok(cfg.clone()), &proxy_query(&resolved_html.proxy_url())).await;
    assert_eq!(res_html.status(), StatusCode::OK);
    assert_eq!(header_str(&res_html, "content-type"), MCP_APP_HTML_MIME_TYPE);
    let html_doc = String::from_utf8(body_bytes(res_html).await).unwrap();
    assert!(html_doc.contains("Choose seat 12A"), "{html_doc}");
    assert!(html_doc.contains("window.__AE_MCP_APP__=true;"));
    assert!(html_doc.contains("ae-mcp-plugin=\"mcp_app_guest\""));
    assert!(html_doc.contains("id=\"__AE_BOOT__\""));
    let meta_csp = aether_web_ssr::csp::policy_from_meta(&html_doc).expect("meta CSP");
    assert!(meta_csp.contains("https://cdn.seats.example"), "{meta_csp}");
    assert!(meta_csp.contains("base-uri https://seats.example"), "{meta_csp}");
    for h in aether_web_ssr::csp::script_hash_sources(&html_doc) {
        assert!(meta_csp.contains(&h), "missing script hash {h} in {meta_csp}");
    }
}

#[tokio::test]
async fn negotiates_companion_pb_variants_via_inline_blob_and_secondary_uri() {
    let pb_bytes = build_sample_pb_bytes("ui://other/dual");
    let fake = Arc::new(Fake::default());
    fake.add(
        "ui://other/dual-blob",
        json!({
            "contents": [{
                "uri": "ui://other/dual-blob",
                "mimeType": "text/html;profile=mcp-app",
                "text": PAGE,
                "_meta": {
                    "ui": standard_ui(),
                    "com.google.aetherux/variants": [{
                        "mimeType": "application/x-aether-pb;profile=mcp-app",
                        "blob": base64::engine::general_purpose::STANDARD.encode(&pb_bytes),
                    }]
                }
            }]
        }),
    );
    fake.add(
        "ui://other/dual-uri",
        json!({
            "contents": [{
                "uri": "ui://other/dual-uri",
                "mimeType": "text/html;profile=mcp-app",
                "text": PAGE,
                "_meta": {
                    "ui": standard_ui(),
                    "com.google.aetherux/variants": [{
                        "mimeType": "application/x-aether-pb;profile=mcp-app",
                        "uri": "ui://other/dual-uri.pb",
                    }]
                }
            }]
        }),
    );
    fake.add(
        "ui://other/dual-uri.pb",
        json!({
            "contents": [{
                "uri": "ui://other/dual-uri.pb",
                "mimeType": "application/x-aether-pb;profile=mcp-app",
                "blob": base64::engine::general_purpose::STANDARD.encode(&pb_bytes),
            }]
        }),
    );
    fake.add(
        "ui://other/bad-pb",
        json!({
            "contents": [{
                "uri": "ui://other/bad-pb",
                "mimeType": "application/x-aether-pb;profile=mcp-app",
                "blob": base64::engine::general_purpose::STANDARD.encode(b"not-a-valid-proto-root"),
            }]
        }),
    );

    let url = start(fake).await;
    let cfg = mcp_config(&url, json!({}));
    let service = test_service();

    for uri in ["ui://other/dual-blob", "ui://other/dual-uri"] {
        // Even if the first caller asks for `html`, a subsequent `aether,html` caller gets `.pb`.
        let r_html = service
            .resolve(
                &cfg,
                &McpAppQuery::from_pairs(&pairs(&[("uri", uri), ("accept", "html")])).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r_html.format, McpAppFormat::Html);

        let r_pb = service
            .resolve(
                &cfg,
                &McpAppQuery::from_pairs(&pairs(&[("uri", uri), ("accept", "aether,html")]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r_pb.format, McpAppFormat::Aether);
        assert_eq!(r_pb.resource.pb.as_deref(), Some(pb_bytes.as_slice()));
    }

    // Malformed `.pb` fails closed with 502, and invalid `format` query fails with 400.
    expect_error(
        &service,
        &cfg,
        &[("uri", "ui://other/bad-pb")],
        StatusCode::BAD_GATEWAY,
        "format",
    )
    .await;
    let bad_fmt = handle_content(
        &service,
        &Ok(cfg),
        &pairs(&[("uri", "ui://other/dual-blob"), ("format", "xml")]),
    )
    .await;
    assert_eq!(bad_fmt.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn resolves_same_app_local_bundle_and_confines_paths() {
    let pb_bytes = build_sample_pb_bytes("ui://local/seat-map");
    let tmp = std::env::temp_dir().join(format!(
        "aether_mcp_local_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mcp_dir = tmp.join("_aether").join("mcp_apps");
    std::fs::create_dir_all(mcp_dir.join("flights")).unwrap();
    std::fs::write(mcp_dir.join("flights/seat_map.mcp_app.html"), PAGE).unwrap();
    std::fs::write(mcp_dir.join("flights/seat_map.pb"), &pb_bytes).unwrap();
    std::fs::write(tmp.join("secret.txt"), "outside-mcp-apps").unwrap();

    let manifest = json!([
        {
            "uri": "ui://local/seat-map",
            "mimeType": "text/html;profile=mcp-app",
            "path": "flights/seat_map.mcp_app.html",
            "route": "/flights/seat_map",
            "_meta": {
                "ui": standard_ui(),
                "com.google.aetherux/variants": [{
                    "mimeType": "application/x-aether-pb;profile=mcp-app",
                    "path": "flights/seat_map.pb",
                }]
            }
        },
        {
            "uri": "ui://local/escape",
            "mimeType": "text/html;profile=mcp-app",
            "path": "../../secret.txt",
            "route": "/escape",
            "_meta": { "ui": {} }
        }
    ]);
    std::fs::write(mcp_dir.join("manifest.json"), serde_json::to_string(&manifest).unwrap())
        .unwrap();

    let app = crate::config::AppConfig {
        dist: tmp.to_string_lossy().into_owned(),
        sandbox: crate::config::AppSandboxConfig {
            trusted_routes: vec!["/flights/*".to_string()],
            ..Default::default()
        },
        ..Default::default()
    };
    let empty_cfg = McpConfig::default();
    let service = test_service();

    let q_pb = McpAppQuery::from_pairs(&pairs(&[
        ("uri", "ui://local/seat-map"),
        ("accept", "aether,html"),
    ]))
    .unwrap();
    let resolved = service.resolve_with_app(&empty_cfg, Some(&app), &q_pb).await.unwrap();
    assert_eq!(resolved.server, LOCAL_BUNDLE_SERVER);
    assert_eq!(resolved.format, McpAppFormat::Aether);
    assert!(resolved.trusted);

    let res_content = handle_content_with_app(
        &service,
        &Ok(empty_cfg.clone()),
        Some(&app),
        &proxy_query(&resolved.proxy_url()),
    )
    .await;
    assert_eq!(res_content.status(), StatusCode::OK);
    assert_eq!(header_str(&res_content, "content-type"), MCP_APP_AETHER_PB_MIME_TYPE);
    assert_eq!(header_str(&res_content, TRUST_HEADER), "trusted");
    assert_eq!(body_bytes(res_content).await, pb_bytes);

    // Path escaping `_aether/mcp_apps` is refused with 502 `policy`.
    let q_escape = McpAppQuery::from_pairs(&pairs(&[("uri", "ui://local/escape")])).unwrap();
    let err = service.resolve_with_app(&empty_cfg, Some(&app), &q_escape).await.unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_GATEWAY);
    assert_eq!(err.kind, "policy");

    let _ = std::fs::remove_dir_all(&tmp);
}
