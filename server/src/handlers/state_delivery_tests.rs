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

//! End-to-end checks that structured route state reaches protobuf (native)
//! clients as a typed `state_delta` and JSON (web) clients as JSON, for
//! layouts and for the mock resource endpoint.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use axum::http::{Request, StatusCode};
use protobuf::{Parse as _, Serialize as _};
use serde_json::json;
use tower::ServiceExt;

use crate::state::ServerState;

const MOBILE_ACCEPT: &str = "application/x-protobuf, application/json;q=0.9";

fn test_state() -> ServerState {
    let project_root = std::env::temp_dir();
    ServerState {
        resolver: Arc::new(aether_host_resolver::HostResolver::new()),
        hot_reload_tx: None,
        change_version: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        recent_changes: Arc::new(RwLock::new(Vec::new())),
        config: crate::config::ServerConfig::default(),
        atomic_registry: Arc::new(RwLock::new(aether_web_ssr::FrozenAtomicRegistry::new(
            aether_web_ssr::CompilationMode::Development,
        ))),
        file_cache: Arc::new(RwLock::new(HashMap::new())),
        jit_cache: Arc::new(RwLock::new(HashMap::new())),
        lfh_store: Arc::new(RwLock::new(HashMap::new())),
        // A stub runtime bundle, so the HTML path doesn't need built dist assets.
        runtime_cache: Arc::new(RwLock::new(Some(crate::state::RuntimeCacheEntry {
            content: "/* test runtime */".to_string(),
            hash: "abcdef12".to_string(),
        }))),
        mode: "development".to_string(),
        project_root: project_root.clone(),
        aether_root: project_root,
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
    }
}

/// Registers `value` as the mock data of `route` (dev-mode mock cache).
fn set_mock_data(route: &str, value: serde_json::Value) {
    let entry = crate::dynamic_state::MockDataEntry { raw_json: value.to_string(), value };
    let mut guard = crate::dynamic_state::MOCK_DATA_CACHE.write().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(route.to_string(), entry.clone());
    map.insert(format!("/{route}"), entry);
}

/// Caches a compiled screen for `route` whose `initial_state` is `initial`
/// and that declares the resources `(id, append_key, cursor_key)`.
fn cache_screen(
    route: &str,
    initial: &[(&str, serde_json::Value)],
    resources: &[(&str, &str, &str)],
) {
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    screen.set_root(root);
    for (k, v) in initial {
        screen.initial_state_mut().insert(*k, aether_literal_json::json_to_literal_value(v));
    }
    for (id, append_key, cursor_key) in resources {
        let mut r = layout_rust_proto::Resource::new();
        r.set_id(*id);
        r.set_append_key(*append_key);
        r.set_cursor_key(*cursor_key);
        screen.resources_mut().push(r);
    }
    let initial_json: serde_json::Map<String, serde_json::Value> =
        initial.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    let mut resp = layout_rust_proto::LayoutResponse::new();
    resp.set_lfh(format!("lfh_{route}"));
    resp.set_visual_tree(screen.serialize().unwrap().to_vec());
    resp.set_dynamic_state(serde_json::to_vec(&initial_json).unwrap());
    let entry = Arc::new(crate::jit::CachedScreenEntry {
        route: format!("/{route}"),
        layout_response: Arc::new(resp),
        source_type: crate::jit::LayoutSourceType::Tsx,
        precomputed_artifacts: None,
        diagnostics: Arc::default(),
        compiled_profile: None,
        source_hash: 0,
        compiled_at: None,
    });
    let mut guard = crate::jit::SCREEN_CACHE.write().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(route.to_string(), entry.clone());
    map.insert(format!("/{route}"), entry);
}

/// `(op, state_path, value)` of every operation of `delta`.
fn ops(delta: &layout_rust_proto::StateDelta) -> Vec<(String, String, serde_json::Value)> {
    delta
        .operations()
        .iter()
        .map(|op| {
            let kind = match op.op() {
                layout_rust_proto::PatchOpType::PatchOpAdd => "add",
                layout_rust_proto::PatchOpType::PatchOpReplace => "replace",
                _ => "other",
            };
            (
                kind.to_string(),
                op.state_path().to_str().unwrap().to_string(),
                aether_literal_json::literal_value_to_json(&op.value()),
            )
        })
        .collect()
}

fn op(kind: &str, path: &str, v: serde_json::Value) -> (String, String, serde_json::Value) {
    (kind.to_string(), path.to_string(), v)
}

async fn get(
    app: &axum::Router,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder().uri(uri);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let resp = app.clone().oneshot(req.body(axum::body::Body::empty()).unwrap()).await.unwrap();
    let status = resp.status();
    let hdrs = resp.headers().clone();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec();
    (status, hdrs, body)
}

async fn layout(
    route: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    layout_with(test_state(), route, headers).await
}

async fn layout_with(
    state: ServerState,
    route: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    use axum::response::IntoResponse;
    let mut hdrs = axum::http::HeaderMap::new();
    for (k, v) in headers {
        hdrs.insert(
            axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            axum::http::HeaderValue::from_str(v).unwrap(),
        );
    }
    let query = super::layout::LayoutQuery { route: route.to_string(), ..Default::default() };
    let resp = super::layout::handle_web_layout_request(
        hdrs,
        super::Query(query),
        axum::extract::State(state),
    )
    .await
    .into_response();
    let status = resp.status();
    let out_headers = resp.headers().clone();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap().to_vec();
    (status, out_headers, body)
}

/// The JSON of the page's `<script id="__AE_STATE__">`.
fn page_state(html: &str) -> serde_json::Value {
    let marker = "id=\"__AE_STATE__\"";
    let at = html.find(marker).expect("page has an __AE_STATE__ script");
    let open_end = at + html[at..].find('>').unwrap() + 1;
    let close = open_end + html[open_end..].find("</script>").unwrap();
    serde_json::from_str(&html[open_end..close]).expect("__AE_STATE__ is JSON")
}

#[tokio::test]
async fn protobuf_layout_carries_route_state_as_typed_state_delta() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let route = "zz_state_delivery_pb";
    cache_screen(route, &[("title", json!("Hello"))], &[]);
    let news = json!([{"id": "a", "n": 1}, {"id": "b", "n": 2}]);
    set_mock_data(
        route,
        json!({"title": "Hello", "news_feed": news, "count": 2, "sys": {"theme": "light"}}),
    );

    let (status, headers, body) = layout(
        route,
        &[("accept", MOBILE_ACCEPT), ("x-aether-experiments", "[study_id=s1;arm=b;flags=flag:on]")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("content-type").unwrap(), "application/octet-stream");
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert!(resp.has_state_delta());
    // Sorted; `title` is already in the screen's initial_state with the same
    // value; `sys` is the web environment. The experiment flag rides under
    // `sys.experiments.<flag>`, where `useExperiment` reads it.
    assert_eq!(
        ops(&resp.state_delta().to_owned()),
        vec![
            op("replace", "_active_studies", json!("s1:b")),
            op("replace", "count", json!(2)),
            op("replace", "news_feed", news.clone()),
            op("replace", "sys.experiments.flag", json!("on")),
        ]
    );
    // The list is a native LiteralList, never JSON text.
    let delta = resp.state_delta().to_owned();
    let feed = delta
        .operations()
        .iter()
        .find(|o| o.state_path().to_str().unwrap() == "news_feed")
        .unwrap();
    assert!(feed.value().has_list_value());
    assert!(!feed.value().has_string_value());
}

#[tokio::test]
async fn json_layout_gets_the_same_state_in_json_and_no_state_delta() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let route = "zz_state_delivery_web";
    cache_screen(route, &[("title", json!("Hello"))], &[]);
    let news = json!([{"id": "a", "n": 1}, {"id": "b", "n": 2}]);
    set_mock_data(route, json!({"title": "Hello", "news_feed": news, "count": 2}));

    // Web: no protobuf Accept -> the HTML page with its JSON state.
    let (status, headers, body) = layout(route, &[("accept", "text/html")]).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(headers.get("content-type").unwrap().to_str().unwrap().starts_with("text/html"));
    let state = page_state(&String::from_utf8(body).unwrap());
    assert_eq!(state["news_feed"], news);
    assert_eq!(state["count"], json!(2));
    assert_eq!(state["title"], json!("Hello"));

    // The protobuf response carries the identical values, typed.
    let (_, _, pb) = layout(route, &[("accept", MOBILE_ACCEPT)]).await;
    let resp = layout_rust_proto::LayoutResponse::parse(&pb).unwrap();
    let got: HashMap<String, serde_json::Value> =
        ops(&resp.state_delta().to_owned()).into_iter().map(|(_, k, v)| (k, v)).collect();
    assert_eq!(got.get("news_feed"), Some(&state["news_feed"]));
    assert_eq!(got.get("count"), Some(&state["count"]));
}

#[tokio::test]
async fn json_resource_pages_to_the_last_page_without_next_cursor() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let route = "zz_state_delivery_res_json";
    let items: Vec<_> = (0..5).map(|i| json!({"id": i})).collect();
    set_mock_data(route, json!({"feed": items}));
    let app = super::build_router(test_state());

    let mut cursor: Option<String> = None;
    let mut seen = Vec::new();
    for _ in 0..10 {
        let uri = match &cursor {
            None => format!("/_aether/api/v1/resources/feed?route={route}&pageSize=2"),
            Some(c) => {
                format!("/_aether/api/v1/resources/feed?route={route}&pageSize=2&cursor={c}")
            }
        };
        let (status, headers, body) = get(&app, &uri, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("application/json"));
        let page: serde_json::Value = serde_json::from_slice(&body).unwrap();
        seen.extend(page["items"].as_array().unwrap().iter().cloned());
        match page.get("nextCursor") {
            Some(c) => cursor = Some(c.as_str().unwrap().to_string()),
            None => {
                cursor = None;
                break;
            }
        }
    }
    assert!(cursor.is_none(), "reached the last page");
    assert_eq!(seen, items);

    // Default page size, unknown lists, bad parameters.
    let (status, _, body) =
        get(&app, &format!("/_aether/api/v1/resources/feed?route={route}"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    let page: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(page, json!({"items": items}));
    let (status, _, _) =
        get(&app, &format!("/_aether/api/v1/resources/nope?route={route}"), &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) =
        get(&app, &format!("/_aether/api/v1/resources/feed?route={route}&cursor=x"), &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn resource_etag_round_trips_to_304() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let route = "zz_state_delivery_res_etag";
    set_mock_data(route, json!({"feed": [1, 2, 3]}));
    let app = super::build_router(test_state());
    let uri = format!("/_aether/api/v1/resources/feed?route={route}&pageSize=2");

    for accept in ["application/json", MOBILE_ACCEPT] {
        let (status, headers, body) = get(&app, &uri, &[("accept", accept)]).await;
        assert_eq!(status, StatusCode::OK);
        let etag = headers.get("etag").unwrap().to_str().unwrap().to_string();
        assert!(etag.starts_with('"') && !etag.starts_with("W/"), "strong ETag: {etag}");
        assert_eq!(headers.get("vary").unwrap(), "Accept");
        assert!(!body.is_empty());

        let (status, headers, body) =
            get(&app, &uri, &[("accept", accept), ("if-none-match", &etag)]).await;
        assert_eq!(status, StatusCode::NOT_MODIFIED);
        assert_eq!(headers.get("etag").unwrap().to_str().unwrap(), etag);
        assert!(body.is_empty());

        let (status, _, _) =
            get(&app, &uri, &[("accept", accept), ("if-none-match", "\"stale\"")]).await;
        assert_eq!(status, StatusCode::OK);
    }
}

#[tokio::test]
async fn protobuf_resource_body_decodes_to_the_expected_ops() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let route = "zz_state_delivery_res_pb";
    let items = json!([{"id": "a"}, {"id": "b"}, {"id": "c"}]);
    set_mock_data(route, json!({"feed": items}));
    let app = super::build_router(test_state());

    // Keys from the query.
    let uri = format!(
        "/_aether/api/v1/resources/feed?route={route}&pageSize=2&appendKey=feed.items&cursorKey=feed.cursor"
    );
    let (status, headers, body) = get(&app, &uri, &[("accept", MOBILE_ACCEPT)]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("content-type").unwrap(), "application/x-protobuf");
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(
        ops(&resp.state_delta().to_owned()),
        vec![
            op("add", "feed.items", json!([{"id": "a"}, {"id": "b"}])),
            op("replace", "feed.cursor", json!("2")),
        ]
    );
    assert!(resp.state_delta().operations().get(0).unwrap().value().has_list_value());

    // Last page: no cursor op (the JSON body has no nextCursor).
    let (_, _, body) = get(&app, &format!("{uri}&cursor=2"), &[("accept", MOBILE_ACCEPT)]).await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(
        ops(&resp.state_delta().to_owned()),
        vec![op("add", "feed.items", json!([{"id": "c"}]))]
    );

    // Keys from the route's compiled Resource when the query names none.
    cache_screen(route, &[], &[("feed", "list", "next")]);
    let (_, _, body) = get(
        &app,
        &format!("/_aether/api/v1/resources/feed?route={route}&pageSize=1"),
        &[("accept", MOBILE_ACCEPT)],
    )
    .await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(
        ops(&resp.state_delta().to_owned()),
        vec![op("add", "list", json!([{"id": "a"}])), op("replace", "next", json!("1"))]
    );

    // No append key anywhere: the whole page replaces the resource id.
    let other = "zz_state_delivery_res_pb_plain";
    set_mock_data(other, json!({"feed": [1, 2, 3]}));
    let (_, _, body) = get(
        &app,
        &format!("/_aether/api/v1/resources/feed?route={other}&pageSize=2"),
        &[("accept", MOBILE_ACCEPT)],
    )
    .await;
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert_eq!(
        ops(&resp.state_delta().to_owned()),
        vec![op("replace", "feed", json!({"items": [1, 2], "nextCursor": "2"}))]
    );
}

/// Native cores drop inline styles, so every protobuf layout a native client gets must be
/// linked: a JIT-compiled (unlinked) screen is linked against the app's style rules on the way
/// out, and ships with no inline styles.
#[tokio::test]
async fn protobuf_layouts_reach_native_clients_linked() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let route = "zz_state_delivery_linked";
    let mut state = test_state();
    state.project_root =
        std::env::temp_dir().join(format!("aether_native_linked_{}", std::process::id()));
    let dist_root = state.project_root.join(&state.config.routing.dist_dir);
    let rules_file = super::native_assets::style_rules_path(&dist_root);
    std::fs::create_dir_all(rules_file.parent().unwrap()).unwrap();
    let mut rules = layout_rust_proto::StyleSheet::new();
    let mut card = layout_rust_proto::StyleClass::new();
    card.set_class_name("card");
    card.base_style_mut().set_opacity(0.5);
    rules.classes_mut().push(card);
    std::fs::write(&rules_file, &*rules.serialize().unwrap()).unwrap();

    // An unlinked screen, as the JIT compiles it: a class and an inline style.
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.class_selectors_mut().push("card");
    root.layout_style_mut().set_flex_grow(1.0);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_root(root);
    let mut resp = layout_rust_proto::LayoutResponse::new();
    resp.set_lfh(format!("lfh_{route}"));
    resp.set_visual_tree(screen.serialize().unwrap().to_vec());
    let entry = Arc::new(crate::jit::CachedScreenEntry {
        route: format!("/{route}"),
        layout_response: Arc::new(resp),
        source_type: crate::jit::LayoutSourceType::Tsx,
        precomputed_artifacts: None,
        diagnostics: Arc::default(),
        compiled_profile: None,
        source_hash: 0,
        compiled_at: None,
    });
    {
        let mut guard = crate::jit::SCREEN_CACHE.write().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(route.to_string(), entry.clone());
        map.insert(format!("/{route}"), entry);
    }
    set_mock_data(route, json!({}));

    let (status, _, body) = layout_with(state, route, &[("accept", MOBILE_ACCEPT)]).await;
    let _ = std::fs::remove_dir_all(&dist_root);
    assert_eq!(status, StatusCode::OK);
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert!(super::native_assets::screen_is_linked(resp.visual_tree()));
    let shipped = layout_rust_proto::UIScreen::parse(resp.visual_tree()).unwrap();
    assert!(!shipped.style_table_hash().is_empty(), "the screen names a style table");
    assert_ne!(shipped.root().style(), 0, "the root names a linked set");
    assert!(!shipped.root().has_layout_style(), "native screens carry no inline styles");
}

#[tokio::test]
async fn a_client_holding_the_layout_gets_304_only_when_the_request_carries_no_dynamic_state() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    // No mock data and no experiments: the client keeps what it holds.
    let plain = "zz_state_delivery_held_plain";
    cache_screen(plain, &[("title", json!("Hello"))], &[]);
    let (status, headers, body) =
        layout(plain, &[("accept", MOBILE_ACCEPT), ("x-aether-lfhs", &format!("lfh_{plain}"))])
            .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
    let vary: Vec<_> = headers.get_all("vary").iter().map(|v| v.to_str().unwrap()).collect();
    assert!(vary.iter().any(|v| v.contains("X-Aether-LFHs")), "{vary:?}");

    // Mock data is dynamic state: a 200 with the state and without the layout it holds.
    let mocked = "zz_state_delivery_held_mocked";
    cache_screen(mocked, &[("title", json!("Hello"))], &[]);
    set_mock_data(mocked, json!({"count": 7}));
    let (status, headers, body) =
        layout(mocked, &[("accept", MOBILE_ACCEPT), ("x-aether-lfhs", &format!("lfh_{mocked}"))])
            .await;
    assert_eq!(status, StatusCode::OK);
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert!(resp.visual_tree().is_empty(), "the client holds the layout");
    assert_eq!(resp.lfh().to_str().unwrap(), format!("lfh_{mocked}"));
    assert!(ops(&resp.state_delta().to_owned()).contains(&op("replace", "count", json!(7))));
    let vary: Vec<_> = headers.get_all("vary").iter().map(|v| v.to_str().unwrap()).collect();
    assert!(vary.iter().any(|v| v.contains("X-Aether-LFHs")), "{vary:?}");

    // So are experiment flags.
    let (status, _, body) = layout(
        plain,
        &[
            ("accept", MOBILE_ACCEPT),
            ("x-aether-lfhs", &format!("lfh_{plain}")),
            ("x-aether-experiments", "[study_id=s1;arm=b;flags=beta:on]"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let resp = layout_rust_proto::LayoutResponse::parse(&body).unwrap();
    assert!(resp.visual_tree().is_empty());
    assert!(ops(&resp.state_delta().to_owned()).contains(&op(
        "replace",
        "sys.experiments.beta",
        json!("on")
    )));
}

fn cache_auth_screen(route: &str) {
    let mut screen = layout_rust_proto::UIScreen::new();
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut status_txt = layout_rust_proto::UINode::new();
    status_txt.set_id("auth_status_txt");
    status_txt.set_type(layout_rust_proto::NodeType::Text);
    let mut b_status = layout_rust_proto::StateBinding::new();
    b_status.set_key("text");
    b_status.ast_mut().ident_expr_mut().set_name("sys.auth.status");
    status_txt.state_bindings_mut().push(b_status);

    let mut name_txt = layout_rust_proto::UINode::new();
    name_txt.set_id("auth_name_txt");
    name_txt.set_type(layout_rust_proto::NodeType::Text);
    let mut b_name = layout_rust_proto::StateBinding::new();
    b_name.set_key("text");
    {
        let mut ast = b_name.ast_mut();
        let mut sel = ast.select_expr_mut();
        sel.set_field("displayName");
        sel.operand_mut().ident_expr_mut().set_name("sys.auth.account");
    }
    name_txt.state_bindings_mut().push(b_name);

    root.children_mut().push(status_txt);
    root.children_mut().push(name_txt);
    screen.set_root(root);

    let mut resp = layout_rust_proto::LayoutResponse::new();
    resp.set_lfh(format!("lfh_{route}"));
    resp.set_visual_tree(screen.serialize().unwrap().to_vec());
    resp.set_dynamic_state(b"{}".to_vec());

    let entry = Arc::new(crate::jit::CachedScreenEntry {
        route: format!("/{route}"),
        layout_response: Arc::new(resp),
        source_type: crate::jit::LayoutSourceType::Tsx,
        precomputed_artifacts: None,
        diagnostics: Arc::default(),
        compiled_profile: None,
        source_hash: 0,
        compiled_at: None,
    });
    let mut guard = crate::jit::SCREEN_CACHE.write().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(route.to_string(), entry.clone());
    map.insert(format!("/{route}"), entry);
}

#[tokio::test]
async fn ssr_authenticator_seeds_signed_in_and_signed_out_state_without_leaking_tokens() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    use crate::auth::{Principal, StaticCredentialsAuthenticator};

    let protected_route = "zz_auth_ssr_protected";
    let public_route = "zz_auth_ssr_public";
    cache_auth_screen(protected_route);
    cache_auth_screen(public_route);
    set_mock_data(protected_route, json!({}));
    set_mock_data(public_route, json!({}));

    let alice_secret = "test_oauth_ALICE_SUPER_SECRET_BEARER_TOKEN_777";
    let alice_refresh = "1//0gALICE_REFRESH_SECRET_777";
    let bob_cookie_secret = "sid_BOB_SUPER_SECRET_COOKIE_888";

    let alice = Principal::new("u_alice", "Alice Vance")
        .with_email("alice@example.com")
        .with_avatar_url("https://example.com/alice.png")
        .with_claim("refresh_token", json!(alice_refresh));
    let bob = Principal::new("u_bob", "Bob Smith").with_email("bob@example.com");

    let auth = StaticCredentialsAuthenticator::new()
        .with_bearer_token(alice_secret, alice)
        .with_cookie("ae_session", bob_cookie_secret, bob)
        .with_require_auth_by_default(true)
        .with_public_route(public_route);

    let mut state = test_state();
    state.authenticator = Some(Arc::new(auth));

    // 1. Unauthenticated request to protected route -> 401 ProblemDetails.
    let (status, hdrs, body) = layout_with(state.clone(), protected_route, &[]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(hdrs.get("www-authenticate").and_then(|v| v.to_str().ok()), Some("Bearer"));
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["status"], 401);
    assert_eq!(problem["code"], "ERR_SDUI_UNAUTHENTICATED");

    // 2. Invalid bearer token -> 401 ProblemDetails.
    let (status, _, _) = layout_with(
        state.clone(),
        protected_route,
        &[("authorization", "Bearer invalid_token_value")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 3. Valid bearer token -> 200 OK with SSR signed-in state for Alice.
    let auth_header_val = format!("Bearer {alice_secret}");
    let (status, alice_hdrs, alice_body) =
        layout_with(state.clone(), protected_route, &[("authorization", auth_header_val.as_str())])
            .await;
    assert_eq!(status, StatusCode::OK);
    let alice_html = std::str::from_utf8(&alice_body).unwrap();
    assert!(alice_html.contains("signed_in"), "SSR HTML should render signed_in status");
    assert!(alice_html.contains("Alice Vance"), "SSR HTML should render Alice's displayName");
    assert!(!alice_html.contains(alice_secret), "Bearer token must never leak into SSR HTML");
    assert!(!alice_html.contains(alice_refresh), "Server claims must never leak into SSR HTML");

    let alice_state = page_state(alice_html);
    assert_eq!(alice_state["sys.auth.status"], json!("signed_in"));
    assert_eq!(
        alice_state["sys.auth.account"],
        json!({
            "id": "u_alice",
            "displayName": "Alice Vance",
            "email": "alice@example.com",
            "avatarUrl": "https://example.com/alice.png",
        })
    );
    assert_eq!(alice_state["sys.auth.accounts"].as_array().unwrap().len(), 1);
    let alice_etag = alice_hdrs.get("etag").unwrap().to_str().unwrap().to_string();

    // 4. Valid session cookie -> 200 OK with SSR signed-in state for Bob.
    let cookie_hdr = format!("ae_session={bob_cookie_secret}");
    let (status, bob_hdrs, bob_body) = layout_with(
        state.clone(),
        protected_route,
        &[("cookie", cookie_hdr.as_str()), ("if-none-match", alice_etag.as_str())],
    )
    .await;
    // Alice's ETag must NOT produce a 304 for Bob!
    assert_eq!(status, StatusCode::OK);
    let bob_html = std::str::from_utf8(&bob_body).unwrap();
    assert!(bob_html.contains("Bob Smith"), "SSR HTML should render Bob's displayName");
    assert!(!bob_html.contains("Alice Vance"));
    assert!(
        !bob_html.contains(bob_cookie_secret),
        "Session cookie value must never leak into SSR HTML"
    );
    let bob_state = page_state(bob_html);
    assert_eq!(bob_state["sys.auth.account"]["id"], json!("u_bob"));
    let bob_etag = bob_hdrs.get("etag").unwrap().to_str().unwrap().to_string();
    assert_ne!(alice_etag, bob_etag);

    // Bob sending Bob's own ETag gets 304 Not Modified.
    let (status_304, _, _) = layout_with(
        state.clone(),
        protected_route,
        &[("cookie", cookie_hdr.as_str()), ("if-none-match", bob_etag.as_str())],
    )
    .await;
    assert_eq!(status_304, StatusCode::NOT_MODIFIED);

    // 5. Public route without credentials -> 200 OK with signed_out state.
    let (status_pub, _, pub_body) = layout_with(state, public_route, &[]).await;
    assert_eq!(status_pub, StatusCode::OK);
    let pub_html = std::str::from_utf8(&pub_body).unwrap();
    assert!(pub_html.contains("signed_out"), "Public route SSR should render signed_out");
    let pub_state = page_state(pub_html);
    assert_eq!(pub_state["sys.auth.status"], json!("signed_out"));
    assert_eq!(pub_state["sys.auth.account"], serde_json::Value::Null);
    assert_eq!(pub_state["sys.auth.accounts"], json!([]));
}

#[tokio::test]
async fn authenticator_enforces_403_and_resource_endpoint_auth() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    use crate::auth::{AuthError, Principal, StaticCredentialsAuthenticator};

    let route = "zz_auth_res_route";
    cache_screen(route, &[], &[("items", "items", "cursor")]);
    set_mock_data(route, json!({"items": [{"id": 1}, {"id": 2}]}));

    let auth = StaticCredentialsAuthenticator::new()
        .with_bearer_token("valid_res_token", Principal::new("u_1", "User One"))
        .with_require_auth_by_default(true);

    let mut state = test_state();
    state.authenticator = Some(Arc::new(auth));
    let app = super::build_router(state);

    let uri = format!("/_aether/api/v1/resources/items?route={route}&pageSize=1");

    // 1. Unauthenticated resource request -> 401.
    let (status_unauth, _, _) = get(&app, &uri, &[("accept", "application/json")]).await;
    assert_eq!(status_unauth, StatusCode::UNAUTHORIZED);

    // 2. Authenticated resource request -> 200 OK.
    let (status_ok, hdrs_ok, body_ok) = get(
        &app,
        &uri,
        &[("accept", "application/json"), ("authorization", "Bearer valid_res_token")],
    )
    .await;
    assert_eq!(status_ok, StatusCode::OK);
    let parsed: serde_json::Value = serde_json::from_slice(&body_ok).unwrap();
    assert_eq!(parsed["items"], json!([{"id": 1}]));
    let vary_all: String = hdrs_ok
        .get_all("vary")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(", ");
    assert!(
        vary_all.contains("Authorization"),
        "Vary header must include Authorization: {vary_all}"
    );

    // 3. Forbidden authenticator -> 403.
    let mut forbidden_state = test_state();
    forbidden_state.authenticator = Some(Arc::new(
        |_headers: &axum::http::HeaderMap| -> Result<Option<Principal>, AuthError> {
            Err(AuthError::forbidden("tenant suspended"))
        },
    ));
    let (status_403, _, body_403) = layout_with(forbidden_state, route, &[]).await;
    assert_eq!(status_403, StatusCode::FORBIDDEN);
    let problem: serde_json::Value = serde_json::from_slice(&body_403).unwrap();
    assert_eq!(problem["status"], 403);
    assert_eq!(problem["code"], "ERR_SDUI_FORBIDDEN");
}

/// `server.auth` in the app config (no `ServerState.authenticator`): the
/// static dev verifier signs requests in, a protected route renders the login
/// route with status 401, the login route itself stays public, and signed-in
/// pages are `Cache-Control: private`.
#[tokio::test]
async fn config_driven_authenticator_protects_routes_and_falls_back_to_login() {
    let _globals = crate::SERVER_GLOBALS_TEST_LOCK.lock().await;
    let protected = "zz_cfg_auth_account";
    let login = "zz_cfg_auth_login";
    cache_auth_screen(protected);
    cache_auth_screen(login);
    set_mock_data(protected, json!({}));
    set_mock_data(login, json!({}));

    let dir = std::env::temp_dir().join(format!("aether_cfg_auth_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("auth.dev.json"),
        r#"{"principals":[{"id":"u_ada","display_name":"Ada Dev","bearer":"dev-ada-token"}]}"#,
    )
    .unwrap();
    let mut cfg = crate::config::AppConfig::default();
    cfg.base_dir = dir.clone();
    cfg.auth = Some(json!({ "mode": "bearer", "login_route": format!("/{login}") }));
    cfg.server.auth = Some(json!({
        "verifier": { "type": "static" },
        "protected_routes": [format!("/{protected}")]
    }));
    crate::config::set_test_app_config_override(Some(cfg));

    let state = test_state();
    assert!(state.authenticator.is_none());

    // Anonymous on the protected route: the login screen, status 401.
    let (status, hdrs, body) = layout_with(state.clone(), protected, &[]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(hdrs.get("cache-control").and_then(|v| v.to_str().ok()), Some("no-store"));
    let html = std::str::from_utf8(&body).unwrap();
    assert_eq!(page_state(html)["sys.auth.status"], json!("signed_out"));

    // The login route is public.
    let (status, _, _) = layout_with(state.clone(), login, &[]).await;
    assert_eq!(status, StatusCode::OK);

    // Signed in through the configured verifier: the page, private.
    let (status, hdrs, body) =
        layout_with(state.clone(), protected, &[("authorization", "Bearer dev-ada-token")]).await;
    assert_eq!(status, StatusCode::OK);
    let cc = hdrs.get("cache-control").and_then(|v| v.to_str().ok()).unwrap_or("");
    assert!(cc.starts_with("private"), "{cc}");
    let html = std::str::from_utf8(&body).unwrap();
    assert!(html.contains("Ada Dev"));
    assert!(!html.contains("dev-ada-token"));

    // A production server refuses the static verifier: non-exempt routes 503.
    let mut prod = test_state();
    prod.mode = "production".to_string();
    let (status, _, _) =
        layout_with(prod, protected, &[("authorization", "Bearer dev-ada-token")]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    crate::config::set_test_app_config_override(None);
    let _ = std::fs::remove_dir_all(dir);
}
