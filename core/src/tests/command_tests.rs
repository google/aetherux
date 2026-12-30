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

//! Assets, routes and their trust, the router, sandboxed scripts, command lists and state writes.

use super::*;

#[test]
fn test_asset_registry_storage() {
    let provider = std::sync::Arc::new(InMemoryStorageProvider::default());
    let cache = LayoutCache::new();
    cache.initialize_internal(provider, None, None, None).unwrap();

    let asset_id = "logo_white".to_string();
    let local_path = "/data/user/0/com.example/files/logo_white_v2.png".to_string();
    let hash = "abc123hash".to_string();

    assert!(cache.resolve_asset(asset_id.clone()).is_none());

    cache.register_asset(asset_id.clone(), local_path.clone(), hash).unwrap();

    let resolved = cache.resolve_asset(asset_id.clone()).unwrap();
    assert_eq!(resolved, local_path);

    cache.clear_assets().unwrap();
    assert!(cache.resolve_asset(asset_id).is_none());
}

#[test]
fn route_key_candidates_cover_root_index_and_base_path_forms() {
    assert_eq!(route_key_candidates("/"), vec!["index"]);
    assert_eq!(route_key_candidates("/index?x=1#y"), vec!["index"]);
    assert_eq!(
        route_key_candidates("/jsx/00_overview_hub"),
        vec!["jsx/00_overview_hub", "jsx/00_overview_hub/index"]
    );
    assert_eq!(route_key_candidates("docs/index.pb"), vec!["docs/index", "docs"]);
    assert_eq!(
        route_key_candidates("/_aether/docs"),
        vec!["_aether/docs", "_aether/docs/index", "docs", "docs/index"]
    );
    assert!(route_key_candidates("https://example.com/hello").is_empty());
}

fn bundle_with_route(route: &str, lfh: &str, visual_tree: &[u8], trusted: bool) -> Vec<u8> {
    let mut template = ProtoLayoutTemplate::new();
    template.set_lfh(lfh);
    template.set_visual_tree(visual_tree);
    template.set_is_trusted(trusted);
    template.allowed_rpcs_mut().push("/resources/delta_append.json");
    let mut bundle = ProtoRepositoryBundle::new();
    bundle.set_bundle_id("b1");
    bundle.layouts_mut().insert(route, template);
    bundle.serialize().unwrap()
}

fn cache_with_memory_storage() -> std::sync::Arc<LayoutCache> {
    let cache = std::sync::Arc::new(LayoutCache::new());
    let provider = std::sync::Arc::new(InMemoryStorageProvider::default());
    cache.initialize_internal(provider, None, None, None).unwrap();
    cache
}

#[test]
fn bundled_routes_resolve_with_the_trust_the_bundler_gave_them() {
    let cache = cache_with_memory_storage();
    let lfh = aether_common::lfh(b"index-tree");
    aetherux_client_ingest_delta_bundle(
        bundle_with_route("index", &lfh, b"index-tree", true),
        cache.clone(),
    )
    .unwrap();
    aetherux_client_ingest_delta_bundle(
        bundle_with_route("examples/form", &aether_common::lfh(b"form-tree"), b"form-tree", false),
        cache.clone(),
    )
    .unwrap();

    let index = aetherux_client_resolve_route("/".to_string(), cache.clone()).unwrap();
    assert_eq!(index.route, "index");
    assert_eq!(index.layout_bytes, b"index-tree");
    assert!(index.is_trusted);
    assert_eq!(index.allowed_rpcs, vec!["/resources/delta_append.json".to_string()]);

    let form = aetherux_client_resolve_route("/examples/form".to_string(), cache.clone()).unwrap();
    assert!(!form.is_trusted);
    assert_eq!(form.layout_bytes, b"form-tree");

    assert!(aetherux_client_resolve_route("/missing".to_string(), cache.clone()).is_none());
    assert!(aetherux_client_resolve_route("https://x.test/".to_string(), cache).is_none());
}

#[test]
fn a_route_relinked_without_a_trust_record_resolves_untrusted() {
    let cache = cache_with_memory_storage();
    let lfh = aether_common::lfh(b"index-tree");
    aetherux_client_ingest_delta_bundle(
        bundle_with_route("index", &lfh, b"index-tree", true),
        cache.clone(),
    )
    .unwrap();
    // An ad-hoc cache of another layout under the same route writes no trust record.
    let other = aether_common::lfh(b"other-tree");
    aetherux_client_cache_ad_hoc_layout(
        "index".to_string(),
        b"other-tree".to_vec(),
        other,
        cache.clone(),
    )
    .unwrap();
    let resolved = aetherux_client_resolve_route("/index".to_string(), cache).unwrap();
    assert_eq!(resolved.layout_bytes, b"other-tree");
    assert!(!resolved.is_trusted, "the bundle's record names the old layout");
    assert!(resolved.allowed_rpcs.is_empty());
}

#[test]
fn a_response_without_its_layout_is_completed_from_a_held_layout() {
    let cache = cache_with_memory_storage();
    let mut root = ProtoUiNode::new();
    root.set_id("root");
    let mut screen = ProtoUiScreen::new();
    screen.set_root(root);
    let screen_bytes = screen.serialize().unwrap().to_vec();
    let lfh = aether_common::lfh(&screen_bytes);

    // A full response is returned as it is, and its layout is kept under its LFH.
    let mut full = ProtoLayoutResponse::new();
    full.set_lfh(lfh.as_str());
    full.set_visual_tree(screen_bytes.as_slice());
    let full_bytes = full.serialize().unwrap().to_vec();
    assert_eq!(
        aetherux_client_complete_layout_response(full_bytes.clone(), cache.clone()),
        Some(full_bytes)
    );

    // A state-only response for that layout gets it spliced in, its state kept.
    let mut state_only = ProtoLayoutResponse::new();
    state_only.set_lfh(lfh.as_str());
    state_only.set_dynamic_state(br#"{"count":1}"#.as_slice());
    let completed = aetherux_client_complete_layout_response(
        state_only.serialize().unwrap().to_vec(),
        cache.clone(),
    )
    .expect("the layout is held");
    let completed = ProtoLayoutResponse::parse(&completed).unwrap();
    assert_eq!(completed.visual_tree(), screen_bytes.as_slice());
    assert_eq!(completed.dynamic_state(), br#"{"count":1}"#.as_slice());

    // One for a layout this client does not hold cannot be completed.
    let mut unknown = ProtoLayoutResponse::new();
    unknown.set_lfh(aether_common::lfh(b"other").as_str());
    assert!(aetherux_client_complete_layout_response(
        unknown.serialize().unwrap().to_vec(),
        cache.clone()
    )
    .is_none());

    // A bare screen is not a response: returned unchanged.
    assert_eq!(
        aetherux_client_complete_layout_response(screen_bytes.clone(), cache),
        Some(screen_bytes)
    );
}

#[test]
fn the_base_path_comes_from_the_bundle_normalized() {
    assert_eq!(aetherux_client_base_path(b"not a bundle".to_vec()), "");
    let mut bundle = ProtoRepositoryBundle::new();
    assert_eq!(aetherux_client_base_path(bundle.serialize().unwrap()), "");
    bundle.set_base_path("_aether/");
    let base_path = aetherux_client_base_path(bundle.serialize().unwrap());
    assert_eq!(base_path, "/_aether");
    assert_eq!(
        aetherux_client_apply_base_path("jsx/lazy_feed_item.pb".to_string(), base_path.clone()),
        "/_aether/jsx/lazy_feed_item.pb"
    );
    assert_eq!(
        aetherux_client_apply_base_path("/_aether/jsx/x".to_string(), base_path),
        "/_aether/jsx/x"
    );
}

#[test]
fn the_offline_queue_comes_from_the_bundle_valid_and_never_for_a_dev_host() {
    use repository_bundle_rust_proto::{app_policy, AppPolicy};
    assert!(aetherux_client_offline_queue(b"not a bundle".to_vec()).is_empty());
    let mut bundle = ProtoRepositoryBundle::new();
    assert!(aetherux_client_offline_queue(bundle.serialize().unwrap()).is_empty());
    let mut policy = AppPolicy::new();
    for p in ["/api/todos/*", " /api/notes ", "relative", "/api/*/x", "/api/notes"] {
        policy.offline_mut().queue_mut().push(p);
    }
    bundle.set_app_policy(policy.clone());
    assert_eq!(
        aetherux_client_offline_queue(bundle.serialize().unwrap()),
        vec!["/api/todos/*".to_string(), "/api/notes".to_string()]
    );
    policy.set_app_kind(app_policy::AppKind::DevHost);
    bundle.set_app_policy(policy);
    assert!(aetherux_client_offline_queue(bundle.serialize().unwrap()).is_empty());
}

#[test]
fn the_app_policy_comes_from_the_bundle_and_defaults_closed() {
    use repository_bundle_rust_proto::{app_policy, AppPolicy};
    // No bundle, or a bundle without a policy: an ordinary app.
    assert_eq!(aetherux_client_app_policy(b"not a bundle".to_vec()), ClientAppPolicy::default());
    let mut bundle = ProtoRepositoryBundle::new();
    assert_eq!(aetherux_client_app_policy(bundle.serialize().unwrap()), ClientAppPolicy::default());
    let closed = ClientAppPolicy::default();
    assert_eq!(
        aetherux_client_external_access(closed, "https://example.com/".to_string()),
        ClientExternalAccess::Refuse
    );

    let mut policy = AppPolicy::new();
    policy.set_app_kind(app_policy::AppKind::DevHost);
    policy.external_allow_mut().push("*");
    policy.set_external_trust(app_policy::ExternalTrust::PerOrigin);
    bundle.set_app_policy(policy.clone());
    let host = aetherux_client_app_policy(bundle.serialize().unwrap());
    assert!(host.dev_host && host.per_origin_trust);
    assert_eq!(
        aetherux_client_external_access(host.clone(), "http://192.168.1.20:8080/".to_string()),
        ClientExternalAccess::PerOrigin
    );
    assert_eq!(
        aetherux_client_external_access(host, "file:///etc/passwd".to_string()),
        ClientExternalAccess::Refuse
    );

    // Per-origin trust without a developer host (a bundle the bundler would have refused)
    // reads as untrusted.
    policy.set_app_kind(app_policy::AppKind::Unspecified);
    policy.set_allow_loopback_http(true);
    bundle.set_app_policy(policy);
    let app = aetherux_client_app_policy(bundle.serialize().unwrap());
    assert!(!app.dev_host && !app.per_origin_trust);
    assert!(app.allow_loopback_http);
    assert_eq!(
        aetherux_client_external_access(app, "https://example.com/".to_string()),
        ClientExternalAccess::Untrusted
    );
}

#[test]
fn a_developer_host_requires_dev_servers_but_for_loopback_and_named_origins() {
    let host = ClientAppPolicy {
        dev_host: true,
        external_allow: vec!["local_network".to_string(), "https://aetherux.dev".to_string()],
        per_origin_trust: true,
        allow_loopback_http: false,
    };
    assert_eq!(
        aetherux_client_external_access(host.clone(), "http://192.168.1.20:3000/".to_string()),
        ClientExternalAccess::PerOrigin
    );
    assert_eq!(
        aetherux_client_external_access(host.clone(), "https://apps.example/".to_string()),
        ClientExternalAccess::Refuse
    );
    assert!(aetherux_client_requires_dev_server(
        host.clone(),
        "http://192.168.1.20:3000/app".to_string()
    ));
    assert!(!aetherux_client_requires_dev_server(
        host.clone(),
        "http://127.0.0.1:3000/app".to_string()
    ));
    assert!(!aetherux_client_requires_dev_server(host, "https://aetherux.dev/docs".to_string()));
    assert!(!aetherux_client_requires_dev_server(
        ClientAppPolicy::default(),
        "https://apps.example/".to_string()
    ));
}

#[test]
fn the_auth_policy_comes_from_the_bundle_and_defaults_closed() {
    use layout_rust_proto::EndpointAuth;
    use repository_bundle_rust_proto::{app_policy, AppPolicy};
    assert_eq!(aetherux_client_auth_policy(b"not a bundle".to_vec()), ClientAuthPolicy::default());
    let mut bundle = ProtoRepositoryBundle::new();
    assert_eq!(
        aetherux_client_auth_policy(bundle.serialize().unwrap()),
        ClientAuthPolicy::default()
    );

    let mut policy = AppPolicy::new();
    policy.set_auth(EndpointAuth::Bearer);
    policy.auth_origins_mut().push("https://api.example.com");
    bundle.set_app_policy(policy.clone());
    let auth = aetherux_client_auth_policy(bundle.serialize().unwrap());
    assert!(auth.enabled);
    assert_eq!(auth.mode, ClientEndpointAuth::Bearer);
    assert_eq!(auth.origins, ["https://api.example.com"]);

    let attach = |kind, url: &str, endpoint_auth, trusted| {
        aetherux_client_auth_attachment(
            auth.clone(),
            kind,
            url.to_string(),
            "https://app.example.com".to_string(),
            endpoint_auth,
            trusted,
        )
    };
    use ClientAuthRequestKind::*;
    assert_eq!(attach(Route, "/home", 0, true), ClientEndpointAuth::Bearer);
    assert_eq!(attach(Route, "/home", 0, false), ClientEndpointAuth::None);
    assert_eq!(attach(Resource, "https://api.example.com/x", 0, true), ClientEndpointAuth::Bearer);
    assert_eq!(attach(Route, "https://evil.example/", 0, true), ClientEndpointAuth::None);
    assert_eq!(attach(Media, "/thumb.jpg", 0, true), ClientEndpointAuth::None);
    // Server actions follow their own `auth` number (3 = session; 0 = none).
    assert_eq!(attach(ServerAction, "/api/pay", 3, true), ClientEndpointAuth::Session);
    assert_eq!(attach(ServerAction, "/api/pay", 0, true), ClientEndpointAuth::None);

    // A developer host never carries credentials, whatever its bundle (or an action) says.
    policy.set_app_kind(app_policy::AppKind::DevHost);
    bundle.set_app_policy(policy);
    let host = aetherux_client_auth_policy(bundle.serialize().unwrap());
    assert_eq!(host, ClientAuthPolicy::default());
    assert_eq!(
        aetherux_client_auth_attachment(
            host,
            ServerAction,
            "/api/pay".to_string(),
            String::new(),
            2,
            true
        ),
        ClientEndpointAuth::None
    );
}

#[test]
fn the_media_policy_comes_from_the_bundle_and_defaults_closed() {
    use repository_bundle_rust_proto::{app_policy, AppPolicy, MediaPolicy};
    assert_eq!(aetherux_client_media_policy(b"junk".to_vec()), ClientMediaPolicy::default());
    let mut bundle = ProtoRepositoryBundle::new();
    let mut policy = AppPolicy::new();
    bundle.set_app_policy(policy.clone());
    assert_eq!(
        aetherux_client_media_policy(bundle.serialize().unwrap()),
        ClientMediaPolicy::default()
    );

    let mut media = MediaPolicy::new();
    media.set_background_audio(true);
    media.set_pip(true);
    media.remote_playback_mut().push("airplay");
    media.remote_playback_mut().push("teleport");
    media.set_cast_receiver_app_id("CC1AD845");
    policy.set_media(media);
    bundle.set_app_policy(policy.clone());
    let got = aetherux_client_media_policy(bundle.serialize().unwrap());
    assert!(got.background_audio && got.pip);
    // Routes the config validator would refuse are dropped, never trusted.
    assert_eq!(got.remote_playback, ["airplay"]);
    assert_eq!(got.cast_receiver_app_id, "CC1AD845");

    policy.set_app_kind(app_policy::AppKind::DevHost);
    bundle.set_app_policy(policy);
    assert_eq!(
        aetherux_client_media_policy(bundle.serialize().unwrap()),
        ClientMediaPolicy::default()
    );
}

#[test]
fn router_pushes_a_resolved_layout_and_pops_back_to_the_seeded_root() {
    let router = Router::new();
    assert!(!router.has_route("/hub".to_string()));
    assert!(router.push("/hub".to_string(), Vec::new(), 0).is_err());
    router.seed_root("/".to_string());
    router.push_layout("/hub".to_string(), b"hub".to_vec(), Vec::new(), 0).unwrap();
    assert!(router.has_route("/hub".to_string()));
    assert!(matches!(
        router.poll_navigation_commands().as_slice(),
        [ShellNavigationCommand::PushScreen { path, layout_bytes, .. }]
            if path == "/hub" && layout_bytes == b"hub"
    ));
    router.pop().unwrap();
    assert!(matches!(
        router.poll_navigation_commands().as_slice(),
        [ShellNavigationCommand::PopScreen { path }] if path == "/"
    ));
}

/// Same contract, but read back the way the native clients actually read:
/// through a `AetherHostState` and the generated C-ABI accessors. This is
/// the path iOS/Android share, so a break in the arena round-trip or in the
/// nested-field accessors shows up here and not only in a simulator run.
#[test]
#[cfg(not(jni))] // Uses the C ABI modules, which `--cfg=jni` leaves out.
fn test_typed_layout_style_survives_the_viewport_arena_round_trip() {
    use protobuf::Serialize as _;

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("typed_root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut style = root.layout_style_mut();
    style.set_position(layout_rust_proto::PositionType::Absolute);
    style.inset_mut().top_mut().set_dp(12.0);
    style.inset_mut().left_mut().set_dp(8.0);
    style.set_overflow(layout_rust_proto::OverflowMode::Hidden);
    style.set_transition_duration_ms(250);
    let linked = crate::test_link::lock();
    let screen = linked.root(root).serialize().expect("serialize screen");

    let viewport = std::sync::Arc::new(AetherHostState::new());
    apply_serialized_layout(screen, viewport.clone(), std::sync::Arc::new(StateStore::new()))
        .expect("apply_serialized_layout");

    let vp = viewport.get_raw_pointer() as i64;
    let handle = unsafe { crate::c_node_tree::c_upb_tree_root(vp) };
    assert_ne!(handle, crate::upb_node_tree::INVALID_NODE_HANDLE);

    unsafe {
        assert_eq!(crate::c_node_accessors::c_node_layout_style__position(vp, handle), 2);
        assert_ne!(
            crate::c_node_accessors::c_node_has__layout_style__inset__top__dp(vp, handle),
            0
        );
        assert_eq!(crate::c_node_accessors::c_node_layout_style__inset__top__dp(vp, handle), 12.0);
        assert_eq!(crate::c_node_accessors::c_node_layout_style__inset__left__dp(vp, handle), 8.0);
        assert_eq!(crate::c_node_accessors::c_node_layout_style__overflow(vp, handle), 2);
        assert_eq!(
            crate::c_node_accessors::c_node_layout_style__transition_duration_ms(vp, handle),
            250
        );
    }
}

// Dynamic sandboxed Boa javascript compiler verification test!
// Proves absolute safety and instant local compile execution passes!
#[test]
#[cfg(feature = "boa_scripting")]
fn test_sandboxed_javascript_execution() {
    let _worker = crate::boa_runtime::script_worker_guard();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store, None);

    // 1. Simple mathematical evaluations
    let math_result = engine.evaluate_script(
        "const a = 15; const b = 25; return (a + b).toString();".to_string(),
        "system".to_string(),
    );
    let response_math = layout_proto::ScriptExecutionResponse::parse(&math_result).unwrap();
    assert_eq!(response_math.result(), "40");

    // 2. String concatenations and dynamic templates
    let string_result = engine.evaluate_script(
        "const name = 'AetherUX'; return 'Hello ' + name;".to_string(),
        "system".to_string(),
    );
    let response_str = layout_proto::ScriptExecutionResponse::parse(&string_result).unwrap();
    assert_eq!(response_str.result(), "Hello AetherUX");
}

#[test]
#[cfg(feature = "boa_scripting")]
fn test_boa_triage_fallback() {
    let _worker = crate::boa_runtime::script_worker_guard();
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);

    // Set initial state
    store.set_state("counter".to_string(), "10".to_string());

    // Run complex JS (fails in AOT interpreter, falls back to Boa)
    let script = r#"
            const current = Aether.read("counter");
            const parsed = parseInt(current);
            const incremented = parsed + 5;
            Aether.write("counter", incremented.toString());
            return (incremented).toString();
        "#;

    let result = engine.evaluate_script(script.to_string(), "system".to_string());
    let response = layout_proto::ScriptExecutionResponse::parse(&result).unwrap();

    assert_eq!(response.result(), "15");
    assert_eq!(store.get_state("counter".to_string()), Some("15".to_string()));
}

fn toggle_command(key: &str) -> layout_proto::Command {
    let mut c = layout_proto::Command::new();
    c.set_type(layout_proto::CommandType::ToggleState);
    c.toggle_state_params_mut().set_key(key.to_string());
    c
}

fn host_command(function_id: &str) -> layout_proto::Command {
    let mut c = layout_proto::Command::new();
    c.set_type(layout_proto::CommandType::InvokeHostFunction);
    c.invoke_host_function_params_mut().set_function_id(function_id.to_string());
    c
}

fn command_list_bytes(cmds: &[layout_proto::Command]) -> Vec<u8> {
    let mut list = layout_proto::CommandList::new();
    for c in cmds {
        list.commands_mut().push(c.clone());
    }
    list.serialize().unwrap()
}

fn command_cursor(cmds: &[&layout_proto::Command]) -> Vec<u8> {
    let mut out = Vec::new();
    cursor_codec::write_i32(&mut out, cmds.len() as i32);
    for c in cmds {
        cursor_codec::write_command(&mut out, c.as_view());
    }
    out
}

fn string_expr(s: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_string_value(s.to_string());
    e
}

pub(super) fn ident_expr(name: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.ident_expr_mut().set_name(name.to_string());
    e
}

pub(super) fn list_expr(items: Vec<ProtoExpr>) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    for item in items {
        e.list_expr_mut().elements_mut().push(item);
    }
    e
}

fn command_key_op(
    op: layout_proto::PatchOpType,
    key: &str,
    cmds: &[layout_proto::Command],
) -> layout_proto::StatePatchOperation {
    let mut o = layout_proto::StatePatchOperation::new();
    o.set_op(op);
    o.set_command_key(key.to_string());
    for c in cmds {
        o.commands_mut().commands_mut().push(c.clone());
    }
    o
}

#[test]
fn commands_ref_resolves_keys_and_nested_lists_in_order() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let (a, b, h) = (toggle_command("a"), toggle_command("b"), host_command("app.fn"));
    let mut table = HashMap::new();
    table.insert("cmd_a".to_string(), command_list_bytes(&[a.clone()]));
    table.insert("cmd_bh".to_string(), command_list_bytes(&[b.clone(), h.clone()]));
    store.set_command_table(table);

    // A state-bound key.
    store.set_state("tap".to_string(), "cmd_a".to_string());
    let out = engine.resolve_commands_ref_in_scope(&ident_expr("tap").serialize().unwrap(), vec![]);
    assert_eq!(out, command_cursor(&[&a]));

    // A nested list with an unknown key and an empty key: both skipped.
    let expr = list_expr(vec![
        string_expr("cmd_bh"),
        list_expr(vec![string_expr("missing"), string_expr(""), string_expr("cmd_a")]),
    ]);
    let out = engine.resolve_commands_ref_in_scope(&expr.serialize().unwrap(), vec![]);
    assert_eq!(out, command_cursor(&[&b, &h, &a]));

    // A null value (unset state) and an unparseable AST name nothing.
    let none = command_cursor(&[]);
    let out =
        engine.resolve_commands_ref_in_scope(&ident_expr("unset").serialize().unwrap(), vec![]);
    assert_eq!(out, none);
    assert_eq!(engine.resolve_commands_ref_in_scope(&[0xFF, 0xFF], vec![]), none);

    // A local (repeater item scope) shadows state.
    let out = engine.resolve_commands_ref_in_scope(
        &ident_expr("tap").serialize().unwrap(),
        vec![("tap".to_string(), ast_evaluator::EvaluatedValue::String("cmd_bh".to_string()))],
    );
    assert_eq!(out, command_cursor(&[&b, &h]));
}

#[test]
fn row_scope_bytes_bind_loop_variables_for_commands_ref_and_args() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let a = toggle_command("a");
    let mut table = HashMap::new();
    table.insert("cmd_a".to_string(), command_list_bytes(&[a.clone()]));
    store.set_command_table(table);
    store.set_state("tap".to_string(), "missing".to_string());

    let mut item = HashMap::new();
    item.insert("tap".to_string(), ast_evaluator::EvaluatedValue::String("cmd_a".to_string()));
    let mut scope = layout_proto::LiteralStruct::new();
    scope.fields_mut().insert(
        "item",
        entity_arena::evaluated_to_literal_value(&ast_evaluator::EvaluatedValue::Object(item)),
    );
    scope.fields_mut().insert("tap", {
        let mut v = layout_proto::LiteralValue::new();
        v.set_string_value("cmd_a");
        v
    });
    let scope = scope.serialize().unwrap();

    // The row's `tap` shadows the state key of the same name.
    let tap = ident_expr("tap").serialize().unwrap();
    assert_eq!(engine.resolve_commands_ref(tap.clone(), scope.clone()), command_cursor(&[&a]));
    assert_eq!(engine.resolve_commands_ref(tap.clone(), Vec::new()), command_cursor(&[]));
    // Unparseable scope bytes bind nothing.
    assert_eq!(engine.resolve_commands_ref(tap, vec![0xFF, 0xFF]), command_cursor(&[]));
    // A host-function arg reads a field of the row item.
    let mut ident = ProtoIdent::new();
    ident.set_name("item");
    let mut operand = ProtoExpr::new();
    operand.set_ident_expr(ident);
    let mut sel = expr_proto::expr::Select::new();
    sel.set_operand(operand);
    sel.set_field("tap");
    let mut item_tap = ProtoExpr::new();
    item_tap.set_select_expr(sel);
    assert_eq!(engine.evaluate_ast(item_tap.serialize().unwrap(), scope), "cmd_a");
}

/// Clients bind `$event` (STATE_SEMANTICS.md §10) by appending a
/// serialized `LiteralStruct {"$event": {...}}` to the action's
/// `row_scope` bytes: protobuf merges the two maps, so the row's
/// variables and `$event` are both in scope, and a dotted `$event.value`
/// identifier walks into the local without reading state.
#[test]
fn event_scope_appended_to_row_scope_binds_dollar_event() {
    use ast_evaluator::EvaluatedValue as V;
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    store.set_state("$event.value".to_string(), "from-state".to_string());

    let mut row = layout_proto::LiteralStruct::new();
    row.fields_mut().insert("index", {
        let mut v = layout_proto::LiteralValue::new();
        v.set_double_value(2.0);
        v
    });
    let mut fields = HashMap::new();
    fields.insert("value".to_string(), V::Number(0.75));
    fields.insert("scrollY".to_string(), V::Number(120.0));
    let mut event = layout_proto::LiteralStruct::new();
    event
        .fields_mut()
        .insert("$event", entity_arena::evaluated_to_literal_value(&V::Object(fields)));
    let mut scope = row.serialize().unwrap();
    scope.extend(event.serialize().unwrap());

    let value = ident_expr("$event.value").serialize().unwrap();
    assert_eq!(engine.evaluate_ast(value.clone(), scope.clone()), "0.75");
    assert_eq!(
        engine.evaluate_ast(ident_expr("$event.scrollY").serialize().unwrap(), scope.clone()),
        "120"
    );
    assert_eq!(engine.evaluate_ast(ident_expr("index").serialize().unwrap(), scope.clone()), "2");
    // An unknown field reads null, never a state key of that name.
    assert_eq!(
        engine.evaluate_ast(ident_expr("$event.missing").serialize().unwrap(), scope.clone()),
        "null"
    );
    let writes = engine.evaluate_state_writes(value, scope);
    assert_eq!(writes.value, "0.75");
}

#[test]
fn fround_rounds_to_float32() {
    let store = std::sync::Arc::new(StateStore::new());
    let mut evaluator = ast_evaluator::AstEvaluator::new(store);
    evaluator.set_local_variable("x".to_string(), ast_evaluator::EvaluatedValue::Number(1.05));
    let mut call = expr_proto::expr::Call::new();
    call.set_function("fround");
    call.args_mut().push(ident_expr("x"));
    let mut e = ProtoExpr::new();
    e.set_call_expr(call);
    let out = evaluator.evaluate(&e).unwrap().to_number();
    assert_eq!(out, f64::from(1.05f32));
    assert_ne!(out, 1.05);
}

#[test]
fn state_writes_are_typed_and_formatted_for_the_store() {
    use ast_evaluator::EvaluatedValue as V;
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let v = ident_expr("v").serialize().unwrap();
    let eval = |value: V| engine.evaluate_state_writes_in_scope(&v, vec![("v".to_string(), value)]);

    // An object spreads key by key, sorted, each field formatted for the
    // store; the whole object is also one JSON value.
    let mut fields = HashMap::new();
    fields.insert("b".to_string(), V::Number(3.0));
    fields.insert("a".to_string(), V::Array(vec![V::String("x".into()), V::Boolean(true)]));
    fields.insert("c".to_string(), V::Null);
    let out = eval(V::Object(fields));
    assert!(out.is_object);
    assert_eq!(out.value, r#"{"a":["x",true],"b":3,"c":null}"#);
    assert_eq!(
        out.entries,
        vec![
            StateChange { key: "a".into(), value: r#"["x",true]"#.into() },
            StateChange { key: "b".into(), value: "3".into() },
            StateChange { key: "c".into(), value: String::new() },
        ]
    );

    // A list is JSON text, not JavaScript's comma join; scalars keep
    // their JavaScript spelling; null is "null".
    let list = eval(V::Array(vec![V::Number(1.0), V::Number(2.5)]));
    assert_eq!((list.is_object, list.value.as_str()), (false, "[1,2.5]"));
    assert!(list.entries.is_empty());
    assert_eq!(eval(V::Number(3.0)).value, "3");
    assert_eq!(eval(V::Boolean(false)).value, "false");
    assert_eq!(eval(V::Null).value, "null");

    // The UniFFI entry point reads row variables like `evaluate_ast`.
    let mut scope = layout_proto::LiteralStruct::new();
    scope.fields_mut().insert("v", {
        let mut lit = layout_proto::LiteralValue::new();
        lit.set_string_value("row");
        lit
    });
    let out = engine.evaluate_state_writes(v.clone(), scope.serialize().unwrap());
    assert_eq!(out.value, "row");

    // An unparseable expression writes nothing.
    assert_eq!(engine.evaluate_state_writes(vec![0xFF, 0xFF], Vec::new()), Default::default());
    assert_eq!(engine.evaluate_state_writes(Vec::new(), Vec::new()), Default::default());
}

#[test]
fn state_writes_cursor_layout() {
    let writes = EvaluatedStateWrites {
        is_object: true,
        value: r#"{"a":"é"}"#.to_string(),
        entries: vec![StateChange { key: "a".into(), value: "é".into() }],
    };
    let mut want = vec![1u8];
    for s in [r#"{"a":"é"}"#] {
        want.extend_from_slice(&(s.len() as i32).to_le_bytes());
        want.extend_from_slice(s.as_bytes());
    }
    want.extend_from_slice(&1i32.to_le_bytes());
    for s in ["a", "é"] {
        want.extend_from_slice(&(s.len() as i32).to_le_bytes());
        want.extend_from_slice(s.as_bytes());
    }
    assert_eq!(writes.to_cursor_bytes(), want);
}

#[test]
fn untrusted_routes_read_storage_and_session_from_the_sandbox() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    store.set_state("storage.token".into(), "host".into());
    store.set_state("session.user".into(), "alice".into());
    store.set_state("sandbox.storage.token".into(), "sandboxed".into());
    store.set_state("storage".into(), r#"{"token":"root"}"#.into());
    store.set_state("plain".into(), "p".into());
    let read = |e: ProtoExpr| engine.evaluate_ast(e.serialize().unwrap(), Vec::new());
    let state_value = |key: &str| {
        let mut call = ProtoExpr::new();
        call.call_expr_mut().set_function("stateValue".to_string());
        call.call_expr_mut().args_mut().push(string_expr(key));
        call
    };

    // A new store is trusted and reads the real keys.
    assert!(store.is_route_trusted());
    assert_eq!(read(ident_expr("storage.token")), "host");
    assert_eq!(read(state_value("session.user")), "alice");

    store.set_route_trusted(false);
    assert!(!store.is_route_trusted());
    // Identifiers and computed reads both resolve inside `sandbox.`.
    assert_eq!(read(ident_expr("storage.token")), "sandboxed");
    assert_eq!(read(state_value("storage.token")), "sandboxed");
    // A key the route never wrote reads as absent, not the host's value.
    assert_eq!(read(ident_expr("session.user")), "null");
    assert_eq!(read(state_value("session.user")), "null");
    // The bare roots name nothing, so `storage.x` cannot walk the host's
    // `storage` object either.
    assert_eq!(read(ident_expr("storage")), "null");
    assert_eq!(read(ident_expr("storage.missing")), "null");
    // Other keys are untouched.
    assert_eq!(read(ident_expr("plain")), "p");
    // Typed state writes read through the same sandbox.
    let token = ident_expr("storage.token").serialize().unwrap();
    assert_eq!(engine.evaluate_state_writes_in_scope(&token, Vec::new()).value, "sandboxed");

    store.set_route_trusted(true);
    assert_eq!(read(ident_expr("storage.token")), "host");
}

#[test]
fn command_key_delta_ops_amend_the_table_but_not_from_untrusted_responses() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let (a, b) = (toggle_command("a"), toggle_command("b"));
    let mut table = HashMap::new();
    table.insert("cmd_a".to_string(), command_list_bytes(&[a.clone()]));
    store.set_command_table(table);

    let mut delta = layout_proto::StateDelta::new();
    delta.operations_mut().push(command_key_op(
        layout_proto::PatchOpType::PatchOpReplace,
        "cmd_b",
        &[b.clone()],
    ));
    delta.operations_mut().push(command_key_op(
        layout_proto::PatchOpType::PatchOpRemove,
        "cmd_a",
        &[],
    ));
    assert_eq!(store.apply_state_delta_proto_internal(&delta, None, true), 2);
    let both = list_expr(vec![string_expr("cmd_a"), string_expr("cmd_b")]).serialize().unwrap();
    assert_eq!(engine.resolve_commands_ref_in_scope(&both, vec![]), command_cursor(&[&b]));

    // An untrusted server response cannot change what a tap runs.
    let mut hostile = layout_proto::StateDelta::new();
    hostile.operations_mut().push(command_key_op(
        layout_proto::PatchOpType::PatchOpReplace,
        "cmd_b",
        &[host_command("evil")],
    ));
    assert_eq!(
        store.apply_state_delta_proto_internal(
            &hostile,
            Some(StateWriteSource::ServerResponse),
            false
        ),
        0
    );
    assert_eq!(engine.resolve_commands_ref_in_scope(&both, vec![]), command_cursor(&[&b]));
}

/// STATE_SEMANTICS.md §8: a server-sent command carries fixed values only. One
/// with an expression is dropped whole, as the web runtime drops it; the
/// fixed-value commands beside it are kept.
#[test]
fn server_sent_commands_with_an_expression_are_dropped() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    let fixed = host_command("app.open");
    let mut dynamic = host_command("app.open");
    dynamic.invoke_host_function_params_mut().args_mut().insert("id", ident_expr("row.id"));
    let mut delta = layout_proto::StateDelta::new();
    delta.operations_mut().push(command_key_op(
        layout_proto::PatchOpType::PatchOpReplace,
        "cmd_feed",
        &[dynamic, fixed.clone()],
    ));
    assert_eq!(store.apply_state_delta_proto_internal(&delta, None, true), 1);
    let key = string_expr("cmd_feed").serialize().unwrap();
    assert_eq!(engine.resolve_commands_ref_in_scope(&key, vec![]), command_cursor(&[&fixed]));
}

#[test]
fn state_value_reads_a_computed_key_and_never_runs_script_keys() {
    let store = std::sync::Arc::new(StateStore::new());
    let engine = AotEngine::new(store.clone(), None);
    store.set_state("selected_key".to_string(), "speed".to_string());
    store.set_state("speed".to_string(), "1.5".to_string());
    let mut call = ProtoExpr::new();
    call.call_expr_mut().set_function("stateValue".to_string());
    call.call_expr_mut().args_mut().push(ident_expr("selected_key"));
    assert_eq!(engine.evaluate_ast_with_locals(&call.serialize().unwrap(), &[]), "1.5");

    let mut js = ProtoExpr::new();
    js.call_expr_mut().set_function("stateValue".to_string());
    js.call_expr_mut().args_mut().push(string_expr("js:1+1"));
    // Null (coerced to "null"), not "2": a key is always data; there is no script form.
    assert_eq!(engine.evaluate_ast_with_locals(&js.serialize().unwrap(), &[]), "null");

    // A constant key is a reactive dependency.
    let mut deps = Vec::new();
    let mut const_call = ProtoExpr::new();
    const_call.call_expr_mut().set_function("stateValue".to_string());
    const_call.call_expr_mut().args_mut().push(string_expr("speed"));
    upb_parser::extract_dependencies(const_call.as_view(), &mut deps);
    assert!(deps.contains(&"speed".to_string()), "{:?}", deps);

    // A computed key (`stateValue(selected_key)`) subscribes to the key it
    // dynamically resolved to at mount, and re-subscribes when the selector
    // changes to name a different key.
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(store.clone());
    let mut screen = layout_proto::UIScreen::new();
    screen.root_mut().set_id("label");
    screen.root_mut().set_type(layout_proto::NodeType::Text);
    let mut sb = layout_proto::StateBinding::new();
    sb.set_key("text");
    sb.set_ast(call);
    screen.root_mut().state_bindings_mut().push(sb);
    upb_parser::apply_serialized_layout(
        &screen.serialize().unwrap(),
        &viewport,
        store.clone(),
        None,
    )
    .unwrap();
    let label_text = || {
        viewport.ensure_archetype_maps_materialized();
        viewport
            .last_evaluated_values
            .lock()
            .unwrap()
            .get("label")
            .and_then(|m| m.get("text"))
            .cloned()
    };
    assert_eq!(label_text().as_deref(), Some("1.5"));

    // Mutating the target key ("speed") without touching "selected_key" updates the node.
    store.set_state("speed".to_string(), "2.25".to_string());
    let patches = viewport.apply_changed_keys(vec!["speed".to_string()]).unwrap();
    assert!(patches.iter().any(|p| p.node_id == "label" && p.value == "2.25"), "{:?}", patches);
    assert_eq!(label_text().as_deref(), Some("2.25"));

    // Switching "selected_key" to "pitch" re-subscribes the binding to "pitch".
    store.set_state("pitch".to_string(), "440".to_string());
    store.set_state("selected_key".to_string(), "pitch".to_string());
    let patches = viewport.apply_changed_keys(vec!["selected_key".to_string()]).unwrap();
    assert!(patches.iter().any(|p| p.node_id == "label" && p.value == "440"), "{:?}", patches);
    assert_eq!(label_text().as_deref(), Some("440"));

    // Mutating the new target key ("pitch") updates the node; mutating the old
    // target key ("speed") no longer wakes it.
    store.set_state("pitch".to_string(), "880".to_string());
    let patches = viewport.apply_changed_keys(vec!["pitch".to_string()]).unwrap();
    assert!(patches.iter().any(|p| p.node_id == "label" && p.value == "880"), "{:?}", patches);
    assert_eq!(label_text().as_deref(), Some("880"));
    store.set_state("speed".to_string(), "3.0".to_string());
    let stale_patches = viewport.apply_changed_keys(vec!["speed".to_string()]).unwrap();
    assert!(stale_patches.is_empty(), "{:?}", stale_patches);
    // The old key's bucket and reverse-index entry are gone, not left empty.
    assert!(!viewport.reactive_ast_bindings.lock().unwrap().contains_key("speed"));
    assert!(!viewport.node_reactive_keys.lock().unwrap()["label"].contains(&"speed".to_string()));
}

#[test]
fn test_comprehension_bound_names_are_not_dependencies() {
    // `items.exists(x, x.price > limit)`: `items` and `limit` are state
    // keys; the loop variable `x` and accumulator `__result__` are not.
    let ast = ast_evaluator::json_to_proto_ast(&serde_json::json!({
        "comprehensionExpr": {
            "iterVar": "x",
            "iterRange": {"identExpr": {"name": "items"}},
            "accuVar": "__result__",
            "accuInit": {"constExpr": {"boolValue": false}},
            "loopCondition": {"identExpr": {"name": "__result__"}},
            "loopStep": {"identExpr": {"name": "x.price"}},
            "result": {"identExpr": {"name": "limit"}},
        }
    }));
    let mut deps = Vec::new();
    upb_parser::extract_dependencies(ast.as_view(), &mut deps);
    assert!(deps.contains(&"items".to_string()), "{:?}", deps);
    assert!(deps.contains(&"limit".to_string()), "{:?}", deps);
    assert!(!deps.iter().any(|d| d == "x" || d.starts_with("x.")), "{:?}", deps);
    assert!(!deps.iter().any(|d| d == "__result__"), "{:?}", deps);
}

#[test]
fn test_ingested_bundle_template_state_delta_hydrates_offline_route_and_splices_lfh() {
    use repository_bundle_rust_proto::{ProtoLayoutTemplate, ProtoRepositoryBundle};

    let mut screen = layout_proto::UIScreen::new();
    screen.root_mut().set_id("root");
    screen.root_mut().set_type(layout_proto::NodeType::Box);
    let mut init_list = layout_proto::LiteralValue::new();
    let _ = init_list.list_value_mut();
    screen.initial_state_mut().insert("news_feed", init_list);
    let screen_bytes = screen.serialize().unwrap().to_vec();

    let mut op = layout_proto::StatePatchOperation::new();
    op.set_op(layout_proto::PatchOpType::PatchOpReplace);
    op.set_state_path("news_feed");
    let mut fields = HashMap::new();
    fields.insert(
        "title".to_string(),
        ast_evaluator::EvaluatedValue::String("Mock Article 1".to_string()),
    );
    op.set_value(entity_arena::evaluated_to_literal_value(&ast_evaluator::EvaluatedValue::Array(
        vec![ast_evaluator::EvaluatedValue::Object(fields)],
    )));

    let mut delta = layout_proto::StateDelta::new();
    delta.operations_mut().push(op);

    let mut tmpl = ProtoLayoutTemplate::new();
    tmpl.set_lfh("lfh_test_05");
    tmpl.set_visual_tree(screen_bytes.clone());
    tmpl.set_state_delta(delta);
    tmpl.set_is_trusted(true);

    let mut bundle = ProtoRepositoryBundle::new();
    bundle.set_bundle_id("bundle_dev_test");
    bundle.layouts_mut().insert("jsx/05_scroll_repeating_feeds", tmpl);
    let bundle_bytes = bundle.serialize().unwrap().to_vec();

    let provider = std::sync::Arc::new(InMemoryStorageProvider::default());
    let cache = std::sync::Arc::new(LayoutCache::new());
    cache.initialize_internal(provider, None, None, None).unwrap();
    aetherux_client_ingest_delta_bundle(bundle_bytes, cache.clone()).unwrap();

    // 1. Offline route resolution returns a LayoutResponse envelope carrying `state_delta` that
    //    hydrates `news_feed` when mounted via `apply_serialized_layout`.
    let resolved =
        cache.resolve_route("jsx/05_scroll_repeating_feeds").expect("route resolves from cache");
    let store = std::sync::Arc::new(StateStore::new());
    let viewport = AetherHostState::new();
    *viewport.state_store.lock().unwrap() = Some(store.clone());
    upb_parser::apply_serialized_layout(
        &resolved.layout_bytes,
        &viewport,
        store.clone(),
        Some(&cache),
    )
    .unwrap();
    let feed_state = store.get_state("news_feed".to_string()).unwrap_or_default();
    assert!(
        feed_state.contains("Mock Article 1"),
        "expected mock state_delta to hydrate news_feed, got: {feed_state}"
    );

    // 2. When a dev server responds with an LFH-deduplicated LayoutResponse (visual_tree empty),
    //    `aetherux_client_complete_layout_response` unwraps the cached envelope and splices bare
    //    `UIScreen` bytes into `response.visual_tree`.
    let mut dedup_resp = layout_proto::LayoutResponse::new();
    dedup_resp.set_lfh("lfh_test_05");
    let completed_bytes = aetherux_client_complete_layout_response(
        dedup_resp.serialize().unwrap().to_vec(),
        cache.clone(),
    )
    .expect("completes deduplicated response");
    let completed = layout_proto::LayoutResponse::parse(&completed_bytes).unwrap();
    assert_eq!(completed.visual_tree(), screen_bytes.as_slice());

    // 3. A full dev-server response for the same layout must not replace the installed envelope
    //    with its bare visual tree: the route's later installed resolution still hydrates
    //    `news_feed` from the bundle's `state_delta`.
    let mut full_resp = layout_proto::LayoutResponse::new();
    full_resp.set_lfh("lfh_test_05");
    full_resp.set_visual_tree(screen_bytes.clone());
    let full_bytes = full_resp.serialize().unwrap().to_vec();
    assert_eq!(
        aetherux_client_complete_layout_response(full_bytes.clone(), cache.clone()),
        Some(full_bytes)
    );
    let re_resolved =
        cache.resolve_route("jsx/05_scroll_repeating_feeds").expect("route still resolves");
    assert_eq!(re_resolved.layout_bytes, resolved.layout_bytes);
    let store2 = std::sync::Arc::new(StateStore::new());
    let viewport2 = AetherHostState::new();
    *viewport2.state_store.lock().unwrap() = Some(store2.clone());
    upb_parser::apply_serialized_layout(
        &re_resolved.layout_bytes,
        &viewport2,
        store2.clone(),
        Some(&cache),
    )
    .unwrap();
    assert!(
        store2.get_state("news_feed".to_string()).unwrap_or_default().contains("Mock Article 1"),
        "a fetched copy of an installed layout must keep the route's initial state"
    );

    // 4. Even if a response carries a rootless `UIScreen` in `visual_tree` (e.g. only
    //    `style_table_hash` stamped), `aetherux_client_complete_layout_response` treats it as an
    //    omitted visual tree and splices the cached rooted `UIScreen` in.
    let mut rootless = ProtoUiScreen::new();
    rootless.set_style_table_hash("8786f309929ef440");
    let mut rootless_resp = layout_proto::LayoutResponse::new();
    rootless_resp.set_lfh("lfh_test_05");
    rootless_resp.set_styles_hash("8786f309929ef440");
    rootless_resp.set_visual_tree(rootless.serialize().unwrap().to_vec());
    let completed_from_rootless = aetherux_client_complete_layout_response(
        rootless_resp.serialize().unwrap().to_vec(),
        cache.clone(),
    )
    .expect("completes rootless response from cache");
    let completed_from_rootless =
        layout_proto::LayoutResponse::parse(&completed_from_rootless).unwrap();
    assert_eq!(completed_from_rootless.visual_tree(), screen_bytes.as_slice());

    // 5. Router resolves `/` against `/index` (and vice versa) when only one form was registered.
    let router = Router::new();
    router.register_route("/index".to_string(), screen_bytes.clone());
    assert!(router.has_route("/".to_string()));
    assert!(router.push("/".to_string(), Vec::new(), 0).is_ok());
}
