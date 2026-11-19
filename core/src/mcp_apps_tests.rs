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

//! MCP App embeds in the core: the embed table survives the published tree, resolution checks,
//! and the SEP-1865 host bridge (contracts C3 / C4).

use super::*;
use crate::{AotEngine, StateWriteSource};

fn ident(name: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.ident_expr_mut().set_name(name);
    e
}

fn set_state_action(trigger: &str, key: &str) -> layout_proto::Action {
    let mut a = layout_proto::Action::new();
    a.set_trigger(trigger);
    let mut cmd = layout_proto::Command::new();
    cmd.set_type(layout_proto::CommandType::SetState);
    cmd.set_state_params_mut().set_key(key);
    cmd.set_state_params_mut().value_mut().set_string_value("x");
    a.commands_mut().push(cmd);
    a
}

fn embed(id: &str) -> layout_proto::McpAppEmbed {
    let mut e = layout_proto::McpAppEmbed::new();
    e.set_id(id);
    e.set_server("flights");
    e.set_resource_uri("ui://flights/seat-map");
    e.accepted_formats_mut().push(layout_proto::McpAppFormat::Html);
    e
}

/// A screen with a root `NODE_TYPE_HTML` slot per embed, serialized.
fn screen_bytes(title: &str, embeds: &[layout_proto::McpAppEmbed]) -> Vec<u8> {
    use protobuf::Serialize as _;
    let mut screen = crate::UIScreen::new();
    screen.set_title(title);
    let mut root = crate::ProtoUiNode::new();
    root.set_id("root");
    for e in embeds {
        let mut slot = crate::ProtoUiNode::new();
        slot.set_id(e.id().to_str().unwrap_or_default());
        slot.set_type(layout_proto::NodeType::Html);
        slot.mcp_app_slot_mut().set_embed_id(e.id().to_str().unwrap_or_default());
        slot.mcp_app_slot_mut().set_role(layout_proto::McpAppSlotRole::Sole);
        root.children_mut().push(slot);
    }
    screen.set_root(root);
    for e in embeds {
        screen.mcp_app_embeds_mut().push(e.clone());
    }
    (&*screen.serialize().unwrap_or_default()).to_vec()
}

fn applied(
    title: &str,
    embeds: &[layout_proto::McpAppEmbed],
) -> (AetherHostState, Arc<StateStore>) {
    let viewport = AetherHostState::new();
    let store = Arc::new(StateStore::new());
    crate::upb_parser::apply_serialized_layout(
        &screen_bytes(title, embeds),
        &viewport,
        store.clone(),
        None,
    )
    .expect("screen applies");
    (viewport, store)
}

/// Reads `i32 n, n x str` (the notifications buffer).
fn strings(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if bytes.is_empty() {
        return out;
    }
    let mut at = 0usize;
    let read_i32 = |at: &mut usize| -> i32 {
        let v = i32::from_le_bytes(bytes[*at..*at + 4].try_into().unwrap());
        *at += 4;
        v
    };
    let n = read_i32(&mut at);
    for _ in 0..n {
        let len = read_i32(&mut at) as usize;
        out.push(String::from_utf8(bytes[at..at + len].to_vec()).unwrap());
        at += len;
    }
    out
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s).expect("valid JSON")
}

/// Completes the handshake of `id`.
fn handshake(viewport: &AetherHostState, id: &str) {
    let init = viewport.mcp_app_handle_message(
        id,
        r#"{"jsonrpc":"2.0","id":1,"method":"ui/initialize","params":{}}"#,
        "light",
        "9.9",
    );
    assert!(!init.reply.is_empty());
    let ready = viewport.mcp_app_handle_message(
        id,
        r#"{"jsonrpc":"2.0","method":"ui/notifications/initialized"}"#,
        "light",
        "9.9",
    );
    assert!(ready.became_ready);
}

#[test]
fn embeds_survive_the_published_tree_and_the_archetype_cache() {
    let embeds = [embed("seat_map")];
    let (viewport, store) = applied("mcp_embeds_installed", &embeds);
    assert!(viewport.mcp_app_has_embeds());
    assert_eq!(store.get_state("mcp_apps.seat_map.status".into()).as_deref(), Some("loading"));
    assert_eq!(store.get_state("mcp_apps.seat_map.format".into()).as_deref(), Some("html"));
    let tree = viewport.render_tree.load_full().expect("tree");
    assert!(tree.screen().mcp_app_embeds().is_empty(), "the render tree carries no embed table");
    // The slot stays on the node the renderers read.
    let bytes = viewport.mcp_app_embeds();
    let mut expected = Vec::new();
    write_i32(&mut expected, 1);
    write_str(&mut expected, b"seat_map");
    write_str(&mut expected, b"flights");
    write_str(&mut expected, b"inline");
    assert_eq!(bytes, expected);

    // A second viewport from the cached archetype gets the same table.
    let (again, _) = applied("mcp_embeds_installed", &embeds);
    assert_eq!(again.mcp_app_embeds(), expected);
}

#[test]
fn invalid_and_repeated_embeds_are_dropped() {
    let mut no_uri = layout_proto::McpAppEmbed::new();
    no_uri.set_id("empty");
    let bad = embed("bad id");
    let specs = specs_from_embeds(
        [embed("a"), no_uri, bad, embed("a")].iter().map(|e| e.as_view()).collect::<Vec<_>>(),
    );
    assert_eq!(specs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["a"]);
}

#[test]
fn uri_expression_is_evaluated_against_the_store() {
    let mut e = embed("dyn");
    e.set_resource_uri_expr(ident("uri"));
    let (viewport, store) = applied("mcp_uri_expr", &[e]);
    assert_eq!(viewport.mcp_app_uri("dyn".into(), store.clone()), "");
    store.set_state("uri".to_string(), "ui://flights/b".to_string());
    assert_eq!(viewport.mcp_app_uri("dyn".into(), store.clone()), "ui://flights/b");
    assert_eq!(viewport.mcp_app_uri("missing".into(), store), "");
}

#[test]
fn resolution_checks() {
    let base = "https://app.example/screens/home";
    let ok = check_resolution(
        r#"{"format":"html","url":"/_aether/api/v1/mcp_apps/resource?server=f&uri=x&v=1","meta":{"permissions":["camera","clipboardWrite","bogus"]},"trusted":true}"#,
        200,
        base,
        false,
    )
    .unwrap();
    assert_eq!(ok.url, "https://app.example/_aether/api/v1/mcp_apps/resource?server=f&uri=x&v=1");
    assert_eq!(ok.allow, "camera; clipboard-write");
    // A host function's answer is never trusted.
    let host = check_resolution(
        r#"{"format":"html","html":"<p>","meta":{"permissions":["camera"]},"trusted":true}"#,
        200,
        base,
        true,
    )
    .unwrap();
    assert_eq!((host.html.as_str(), host.allow.as_str(), host.trusted), ("<p>", "", false));
    let kind =
        |body: &str, status: i32| check_resolution(body, status, base, false).unwrap_err().kind;
    assert_eq!(kind(r#"{"error":"no route","kind":"resolve"}"#, 404), "resolve");
    assert_eq!(kind(r#"{"error":"denied","kind":"policy"}"#, 403), "policy");
    assert_eq!(kind(r#"{"error":"x","kind":"weird"}"#, 500), "resolve");
    assert_eq!(kind("not json", 502), "resolve");
    assert_eq!(kind(r#"{"format":"aether","url":"/x.pb"}"#, 200), "format");
    assert_eq!(kind(r#"{"format":"html","url":"javascript:alert(1)"}"#, 200), "policy");
    assert_eq!(kind(r#"{"format":"html","url":"file:///etc/passwd"}"#, 200), "policy");
    assert_eq!(kind(r#"{"format":"html"}"#, 200), "resolve");
}

#[test]
fn urls_resolve_only_to_http() {
    let base = "https://app.example/a/b";
    assert_eq!(http_url("/x", base).as_deref(), Some("https://app.example/x"));
    assert_eq!(http_url("x", base).as_deref(), Some("https://app.example/a/x"));
    assert_eq!(http_url("//cdn.example/x", base).as_deref(), Some("https://cdn.example/x"));
    assert_eq!(http_url("HTTP://e.example/", base).as_deref(), Some("HTTP://e.example/"));
    assert_eq!(http_url("data:text/html,x", base), None);
    assert_eq!(http_url("javascript:alert(1)", base), None);
    assert_eq!(http_url("/x", "file:///android_asset/"), None);
    assert_eq!(http_url("/x\ny", base), None);
    assert_eq!(
        resolve_request_url(base, "ui://flights/seat map", "flights").as_deref(),
        Some("https://app.example/_aether/api/v1/mcp_apps/resolve?uri=ui%3A%2F%2Fflights%2Fseat%20map&server=flights&accept=html")
    );
}

#[test]
fn lifecycle_actions_carry_their_event() {
    let mut e = embed("seat_map");
    e.actions_mut().push(set_state_action("onError", "failed"));
    let (viewport, _) = applied("mcp_lifecycle_actions", &[e]);
    let bytes = viewport.mcp_app_actions(
        "seat_map".into(),
        "onError".into(),
        r#"{"error":"boom","kind":"resolve"}"#.into(),
    );
    assert_eq!(&bytes[..4], &1i32.to_le_bytes());
    let none = viewport.mcp_app_actions("seat_map".into(), "onLoad".into(), "{}".into());
    assert_eq!(none, 0i32.to_le_bytes().to_vec());

    let spec = McpAppEmbedSpec::from_proto(embed("x").as_view()).unwrap();
    let base = set_state_action("onError", "failed");
    let bound = action_with_event(&base, &serde_json::json!({"error": "boom", "kind": "resolve"}));
    let event = bound.row_scope().fields().get("$event").expect("bound");
    assert_eq!(
        aether_literal_json::literal_value_to_json(&event),
        serde_json::json!({"error": "boom", "kind": "resolve"})
    );
    assert!(spec.action("onError").is_none());
}

#[test]
fn bridge_answers_initialize_and_gates_on_it() {
    let mut e = embed("seat_map");
    e.set_display_mode(layout_proto::McpAppDisplayMode::Pip);
    e.actions_mut().push(set_state_action("onToolCall", "called"));
    let (viewport, _) = applied("mcp_bridge_init", &[e]);
    let early = viewport.mcp_app_handle_message(
        "seat_map",
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"x"}}"#,
        "light",
        "9.9",
    );
    assert_eq!(json(&early.reply)["error"]["code"], -32600);
    assert!(early.actions.is_empty());
    // `initialized` before `ui/initialize` does not make the app ready.
    let premature = viewport.mcp_app_handle_message(
        "seat_map",
        r#"{"jsonrpc":"2.0","method":"ui/notifications/initialized"}"#,
        "light",
        "9.9",
    );
    assert!(!premature.became_ready);
    let init = viewport.mcp_app_handle_message(
        "seat_map",
        r#"{"jsonrpc":"2.0","id":"i","method":"ui/initialize","params":{}}"#,
        "dark",
        "9.9",
    );
    assert_eq!(
        json(&init.reply),
        serde_json::json!({"jsonrpc": "2.0", "id": "i", "result": {
            "protocolVersion": MCP_APP_PROTOCOL_VERSION,
            "hostInfo": {"name": "aetherux", "version": "9.9"},
            "hostCapabilities": {"openLinks": {}, "serverTools": {}, "logging": {}},
            "hostContext": {"theme": "dark", "displayMode": "pip", "availableDisplayModes": ["inline"],
                            "styles": {"variables": {}}},
        }})
    );
}

#[test]
fn bridge_routes_requests_to_actions() {
    let mut e = embed("seat_map");
    e.actions_mut().push(set_state_action("onToolCall", "called"));
    e.actions_mut().push(set_state_action("onMessage", "messaged"));
    let mut tr = ProtoExpr::new();
    tr.ident_expr_mut().set_name("$event.name");
    e.set_tool_call_result_expr(tr);
    let (viewport, store) = applied("mcp_bridge_routes", &[e]);
    handshake(&viewport, "seat_map");
    let msg = |m: &str| viewport.mcp_app_handle_message("seat_map", m, "light", "9.9");

    let call = msg(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"book","arguments":{"seat":"4A"}}}"#,
    );
    assert!(call.reply.is_empty(), "the reply waits for the action");
    assert_eq!(call.actions.len(), 1);
    assert_eq!(
        aether_literal_json::literal_value_to_json(
            &call.actions[0].row_scope().fields().get("$event").unwrap()
        ),
        serde_json::json!({"name": "book", "arguments": {"seat": "4A"}})
    );
    assert_eq!(call.tool_call_id, "7");
    let reply = viewport.mcp_app_complete_tool_call(
        "seat_map".into(),
        store.clone(),
        call.tool_call_id.clone(),
        call.event.clone(),
    );
    assert_eq!(json(&reply), serde_json::json!({"jsonrpc": "2.0", "id": 7, "result": "book"}));

    assert_eq!(
        json(&msg(r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{}}"#).reply)["error"]
            ["code"],
        -32602
    );
    let m = msg(
        r#"{"jsonrpc":"2.0","id":9,"method":"ui/message","params":{"role":"user","content":[]}}"#,
    );
    assert_eq!((m.actions.len(), json(&m.reply)["result"].clone()), (1, serde_json::json!({})));
    let ctx = msg(
        r#"{"jsonrpc":"2.0","id":10,"method":"ui/update-model-context","params":{"content":[]}}"#,
    );
    assert!(ctx.actions.is_empty(), "no onContextUpdate handler");
    assert_eq!(json(&ctx.reply)["result"], serde_json::json!({}));
    let link = msg(
        r#"{"jsonrpc":"2.0","id":11,"method":"ui/open-link","params":{"url":"https://a.example/x"}}"#,
    );
    assert_eq!(link.open_url, "https://a.example/x");
    let bad =
        msg(r#"{"jsonrpc":"2.0","id":12,"method":"ui/open-link","params":{"url":"intent://x"}}"#);
    assert_eq!(json(&bad.reply)["error"]["code"], -32602);
    assert!(bad.open_url.is_empty());
    let mode = msg(
        r#"{"jsonrpc":"2.0","id":13,"method":"ui/request-display-mode","params":{"mode":"fullscreen"}}"#,
    );
    assert_eq!(json(&mode.reply)["result"], serde_json::json!({"mode": "inline"}));
    let unknown = msg(r#"{"jsonrpc":"2.0","id":14,"method":"resources/read","params":{}}"#);
    assert_eq!(json(&unknown.reply)["error"]["code"], -32601);
    let size = msg(
        r#"{"jsonrpc":"2.0","method":"ui/notifications/size-changed","params":{"height":412.2}}"#,
    );
    assert_eq!(size.height, 413.0);
    let huge = msg(
        r#"{"jsonrpc":"2.0","method":"ui/notifications/size-changed","params":{"height":1e12}}"#,
    );
    assert_eq!(huge.height, MCP_APP_MAX_HEIGHT);
    assert_eq!(msg("not json").reply, rpc_error(&serde_json::Value::Null, -32700, "Parse error"));
    assert!(msg(r#"{"id":1,"method":"ui/initialize"}"#).is_noop(), "not JSON-RPC 2.0");
    assert!(
        viewport
            .mcp_app_handle_message(
                "other",
                r#"{"jsonrpc":"2.0","id":1,"method":"ui/initialize"}"#,
                "light",
                ""
            )
            .is_noop(),
        "unknown embed"
    );
}

#[test]
fn notifications_are_sent_once_ready_and_again_on_change() {
    let mut e = embed("seat_map");
    e.set_input_expr(ident("args"));
    e.set_result_expr(ident("res"));
    let (viewport, store) = applied("mcp_bridge_notifications", &[e]);
    store.set_state("args".to_string(), r#"{"flight":"LX1"}"#.to_string());
    assert!(
        viewport
            .mcp_app_pending_notifications("seat_map".into(), store.clone(), "light".into())
            .is_empty(),
        "not ready"
    );
    handshake(&viewport, "seat_map");
    let first = strings(&viewport.mcp_app_pending_notifications(
        "seat_map".into(),
        store.clone(),
        "light".into(),
    ));
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(json(&first[0])["method"], "ui/notifications/tool-input");
    assert!(strings(&viewport.mcp_app_pending_notifications(
        "seat_map".into(),
        store.clone(),
        "light".into()
    ))
    .is_empty());
    store.set_state("res".to_string(), r#"{"seat":"4A"}"#.to_string());
    let second = strings(&viewport.mcp_app_pending_notifications(
        "seat_map".into(),
        store.clone(),
        "dark".into(),
    ));
    let methods: Vec<_> =
        second.iter().map(|m| json(m)["method"].as_str().unwrap().to_string()).collect();
    assert_eq!(
        methods,
        vec!["ui/notifications/tool-result", "ui/notifications/host-context-changed"]
    );
    assert_eq!(json(&second[0])["params"]["structuredContent"], serde_json::json!({"seat": "4A"}));

    // A new document starts over; the old one is torn down first.
    let teardown = viewport.mcp_app_reset_session("seat_map".into());
    assert_eq!(json(&teardown)["method"], "ui/resource-teardown");
    assert!(viewport
        .mcp_app_pending_notifications("seat_map".into(), store.clone(), "light".into())
        .is_empty());
    assert_eq!(viewport.mcp_app_reset_session("seat_map".into()), "", "nothing live to tear down");
}

#[test]
fn tool_results_take_the_call_tool_result_shape() {
    assert_eq!(
        tool_result_params(&serde_json::json!({"content": [{"type": "text", "text": "x"}]})),
        serde_json::json!({"content": [{"type": "text", "text": "x"}]})
    );
    assert_eq!(
        tool_result_params(&serde_json::json!("done")),
        serde_json::json!({"content": [{"type": "text", "text": "done"}]})
    );
}

#[test]
fn validate_resolution_cursor() {
    let ok = mcp_app_validate_resolution(
        r#"{"format":"html","url":"https://x.example/"}"#.into(),
        200,
        "https://a.example/".into(),
        false,
    );
    assert_eq!(ok[0], 1);
    let err = mcp_app_validate_resolution(
        r#"{"error":"nope","kind":"policy"}"#.into(),
        403,
        "https://a.example/".into(),
        false,
    );
    assert_eq!(
        mcp_app_resolve_request_url("file:///x".into(), "ui://a/b".into(), String::new()),
        ""
    );
    assert_eq!(err[0], 0);
}

#[test]
fn accept_negotiation_and_aether_resolution_validation() {
    let mut only_pb = embed("pb_only");
    only_pb.accepted_formats_mut().clear();
    only_pb.accepted_formats_mut().push(layout_proto::McpAppFormat::AetherPb);

    let mut auto_both = embed("auto_both");
    auto_both.accepted_formats_mut().clear();
    auto_both.accepted_formats_mut().push(layout_proto::McpAppFormat::AetherPb);
    auto_both.accepted_formats_mut().push(layout_proto::McpAppFormat::Html);

    let (vp, store) = applied("mcp_accept_modes", &[only_pb, auto_both, embed("html_only")]);
    assert_eq!(vp.mcp_app_accept("pb_only".into()), "aether");
    assert_eq!(vp.mcp_app_accept("auto_both".into()), "aether,html");
    assert_eq!(vp.mcp_app_accept("html_only".into()), "html");
    assert_eq!(vp.mcp_app_accept("unknown".into()), "");
    assert_eq!(store.get_state("mcp_apps.pb_only.format".into()).as_deref(), Some("aether"));
    assert_eq!(store.get_state("mcp_apps.auto_both.format".into()).as_deref(), Some("aether"));
    assert_eq!(store.get_state("mcp_apps.html_only.format".into()).as_deref(), Some("html"));

    assert_eq!(
        mcp_app_resolve_request_url_with_accept(
            "https://app.example/home".into(),
            "ui://flights/seat-map".into(),
            "flights".into(),
            "aether,html".into(),
        ),
        "https://app.example/_aether/api/v1/mcp_apps/resolve?uri=ui%3A%2F%2Fflights%2Fseat-map&server=flights&accept=aether,html"
    );

    let base = "https://app.example/home";
    let pb_url = check_resolution_with_accept(
        r#"{"format":"aether","url":"/_aether/api/v1/mcp_apps/resource?server=f&uri=x&format=aether","trusted":true,"meta":{"prefersBorder":true,"csp":{"connectDomains":["https://api.example.com","*.cdn.example.com:8443","bad space","https://user@evil.example.com","https://q.example.com/path?x=1","https://api.example.com"]}}}"#,
        200,
        base,
        false,
        "aether,html",
    )
    .expect("valid aether url resolution");
    assert_eq!(pb_url.format, "aether");
    assert_eq!(
        pb_url.url,
        "https://app.example/_aether/api/v1/mcp_apps/resource?server=f&uri=x&format=aether"
    );
    assert!(pb_url.pb_bytes.is_empty());
    assert!(pb_url.trusted);
    assert!(pb_url.prefers_border);
    assert_eq!(
        pb_url.connect_domains,
        vec!["https://api.example.com".to_string(), "*.cdn.example.com:8443".to_string()]
    );

    // Host function overrides force `trusted = false` even when JSON says `trusted: true`,
    // while honoring top-level `prefersBorder` and `csp.connectDomains` shorthand.
    let inline_pb = check_resolution_with_accept(
        r#"{"format":"aether","blob":"CgRyb290","trusted":true,"prefersBorder":true,"csp":{"connectDomains":["https://api.example.com"]}}"#,
        200,
        base,
        true,
        "aether",
    )
    .expect("inline base64 blob");
    assert_eq!(inline_pb.format, "aether");
    assert!(!inline_pb.trusted);
    assert!(inline_pb.prefers_border);
    assert_eq!(inline_pb.connect_domains, vec!["https://api.example.com".to_string()]);
    assert_eq!(inline_pb.pb_bytes, b"\n\x04root");

    // `pb` alias also works; invalid base64 and format mismatches fail cleanly.
    let pb_alias = check_resolution_with_accept(
        r#"{"format":"aether","pb":"CgRyb290"}"#,
        200,
        base,
        true,
        "aether",
    )
    .expect("inline pb alias");
    assert_eq!(pb_alias.pb_bytes, b"\n\x04root");
    assert_eq!(
        check_resolution_with_accept(
            r#"{"format":"aether","blob":"%%%not-base64%%%"}"#,
            200,
            base,
            false,
            "aether"
        )
        .unwrap_err()
        .kind,
        "resolve"
    );
    assert_eq!(
        check_resolution_with_accept(
            r#"{"format":"html","html":"<p>hi</p>"}"#,
            200,
            base,
            false,
            "aether"
        )
        .unwrap_err()
        .kind,
        "format"
    );

    let cursor = mcp_app_validate_resolution_with_accept(
        r#"{"format":"aether","blob":"CgRyb290","trusted":true,"meta":{"prefersBorder":true,"csp":{"connectDomains":["https://api.example.com"]}}}"#.into(),
        200,
        base.into(),
        false,
        "aether,html".into(),
    );
    assert_eq!(cursor[0], 1);
}

#[test]
fn connect_domains_follow_w3c_csp3_host_source_matching() {
    // Empty allowlist denies all outbound connections for untrusted embeds.
    assert!(!check_connect_url("https://api.example.com/v1", &[]));

    let domains = vec![
        "https://api.example.com".to_string(),
        "*.sub.example.com".to_string(),
        "https://ports.example.com:*".to_string(),
        "https://scoped.example.com/v1/".to_string(),
        "https://exact.example.com/v1/search".to_string(),
    ];

    // Exact host + default HTTPS port (443) allowed; scheme downgrade to HTTP denied.
    assert!(check_connect_url("https://api.example.com/v1/flights", &domains));
    assert!(check_connect_url("https://API.EXAMPLE.COM:443/v1", &domains));
    assert!(!check_connect_url("http://api.example.com/v1/flights", &domains));
    assert!(!check_connect_url("https://api.example.com:8443/v1", &domains));

    // Wildcard subdomain matches arbitrary depth subdomains, never bare apex or suffix-spoof.
    assert!(check_connect_url("https://a.sub.example.com/x", &domains));
    assert!(check_connect_url("http://deep.a.sub.example.com/x", &domains));
    assert!(!check_connect_url("https://sub.example.com/x", &domains));
    assert!(!check_connect_url("https://evil-sub.example.com/x", &domains));

    // Wildcard port `:*` allows non-default ports on matching scheme.
    assert!(check_connect_url("https://ports.example.com:9443/ok", &domains));
    assert!(!check_connect_url("http://ports.example.com:9443/no", &domains));

    // Path prefix ending with `/` vs exact path without trailing `/`.
    assert!(check_connect_url("https://scoped.example.com/v1/items/42", &domains));
    assert!(!check_connect_url("https://scoped.example.com/v2/items", &domains));
    assert!(check_connect_url("https://exact.example.com/v1/search?q=1", &domains));
    assert!(!check_connect_url("https://exact.example.com/v1/search_evil", &domains));

    // Non-http(s), control chars, and userinfo credentials are rejected.
    assert!(!check_connect_url("wss://api.example.com/ws", &domains));
    assert!(!check_connect_url("file:///etc/passwd", &domains));
    assert!(!check_connect_url("https://user:pass@api.example.com/v1", &domains));
    assert!(!check_connect_url("https://api.example.com/v1\nHeader:1", &domains));
}

#[test]
fn guest_store_sync_cel_resolution_and_readonly_gates() {
    let mut e = embed("seat_map");
    e.accepted_formats_mut().clear();
    e.accepted_formats_mut().push(layout_proto::McpAppFormat::AetherPb);
    e.set_input_expr(ident("tool_args"));
    e.set_result_expr(ident("tool_res"));

    let (parent_vp, parent_store) = applied("mcp_guest_sync", &[e]);
    parent_store
        .set_state("tool_args".to_string(), r#"{"flight":"OA42","cabin":"business"}"#.to_string());

    let guest_store = Arc::new(StateStore::new());
    parent_vp.mcp_app_init_guest_store(
        "seat_map".into(),
        parent_store.clone(),
        guest_store.clone(),
        "inst1".into(),
        "light".into(),
        false,
        vec!["https://api.example.com".into(), "unsafe token".into()],
    );

    assert!(!guest_store.is_route_trusted());
    assert!(guest_store.mcp_app_is_connect_allowed("https://api.example.com/book".into()));
    assert!(!guest_store.mcp_app_is_connect_allowed("https://evil.example.com/book".into()));
    assert!(parent_store.mcp_app_is_connect_allowed("https://anywhere.example.com/".into()));

    // CEL expressions inside the guest resolve nested `mcp.*` paths directly.
    let engine = AotEngine::new(guest_store.clone(), None);
    let eval_ident = |path: &str| -> String {
        use protobuf::Serialize as _;
        let expr = ident(path);
        let bytes = expr.serialize().unwrap();
        engine.evaluate_ast(bytes, Vec::new())
    };
    assert_eq!(eval_ident("mcp.active"), "true");
    assert_eq!(eval_ident("mcp.hostContext.theme"), "light");
    assert_eq!(eval_ident("mcp.input.flight"), "OA42");
    assert_eq!(eval_ident("sys.theme"), "light");

    // Unchanged parent state returns `false` on sync; changing `tool_res` and `theme` updates
    // guest.
    assert!(!parent_vp.mcp_app_sync_guest_store(
        "seat_map".into(),
        parent_store.clone(),
        guest_store.clone(),
        "light".into(),
    ));
    parent_store.set_state("tool_res".to_string(), r#"{"seat":"2A"}"#.to_string());
    assert!(parent_vp.mcp_app_sync_guest_store(
        "seat_map".into(),
        parent_store.clone(),
        guest_store.clone(),
        "dark".into(),
    ));
    assert_eq!(eval_ident("mcp.result.structuredContent.seat"), "2A");
    assert_eq!(eval_ident("mcp.hostContext.theme"), "dark");
    assert_eq!(eval_ident("sys.theme"), "dark");

    // `mcp` and `mcp.*` are unconditionally read-only against external/action/script writes.
    guest_store.set_state("mcp.active".to_string(), "false".to_string());
    guest_store.set_evaluated_state(
        "mcp.input".to_string(),
        EvaluatedValue::String("tampered".to_string()),
    );
    guest_store.remove_state("mcp.input".to_string());
    assert_eq!(eval_ident("mcp.active"), "true");
    assert_eq!(eval_ident("mcp.input.flight"), "OA42");
    assert_eq!(
        crate::gated_state_key_str("mcp.input", true, StateWriteSource::LayoutCommand),
        None
    );
    assert_eq!(
        crate::gated_state_key_str(
            "mcp_apps.seat_map.status",
            true,
            StateWriteSource::LayoutCommand,
        ),
        None
    );
    assert_eq!(
        crate::gated_state_key_str("mcp.input", true, StateWriteSource::ServerResponse),
        None
    );

    // Host SDK (`McpAppHost`) can still update and clear `mcp_apps.<id>.*` via
    // `set_state`/`remove_state`.
    parent_store.set_state("mcp_apps.seat_map.error".to_string(), "boom".to_string());
    assert_eq!(parent_store.get_state("mcp_apps.seat_map.error".into()).as_deref(), Some("boom"));
    parent_store.remove_state("mcp_apps.seat_map.error".to_string());
    assert_eq!(parent_store.get_state("mcp_apps.seat_map.error".into()), None);
}

#[test]
fn bridge_routes_request_teardown_and_download_file() {
    let mut e = embed("seat_map");
    e.actions_mut().push(set_state_action("onRequestTeardown", "torn_down"));
    e.actions_mut().push(set_state_action("onDownloadFile", "downloaded"));
    let (viewport, _) = applied("mcp_teardown_download", &[e]);
    handshake(&viewport, "seat_map");

    let dl = viewport.mcp_app_handle_message(
        "seat_map",
        r#"{"jsonrpc":"2.0","id":21,"method":"ui/download-file","params":{"filename":"boarding.pdf","mimeType":"application/pdf","data":"JVBERi0="}}"#,
        "light",
        "1.0",
    );
    assert_eq!(dl.actions.len(), 1);
    assert_eq!(json(&dl.reply)["result"], serde_json::json!({}));
    assert_eq!(
        aether_literal_json::literal_value_to_json(
            &dl.actions[0].row_scope().fields().get("$event").unwrap()
        )["filename"],
        "boarding.pdf"
    );

    let td = viewport.mcp_app_handle_message(
        "seat_map",
        r#"{"jsonrpc":"2.0","method":"ui/notifications/request-teardown","params":{}}"#,
        "light",
        "1.0",
    );
    assert_eq!(td.actions.len(), 1);
    assert!(td.reply.is_empty());
}

#[cfg(feature = "boa_scripting")]
#[test]
fn boa_mcp_app_guest_bridge_isolation_and_csp_fetch() {
    use layout_rust_proto::ScriptExecutionResponse;
    use protobuf::Parse as _;

    let mut e = embed("seat_map");
    e.accepted_formats_mut().clear();
    e.accepted_formats_mut().push(layout_proto::McpAppFormat::AetherPb);
    e.set_input_expr(ident("tool_args"));
    e.actions_mut().push(set_state_action("onToolCall", "host_saw_tool_call"));
    e.actions_mut().push(set_state_action("onMessage", "host_saw_msg"));
    e.actions_mut().push(set_state_action("onRequestTeardown", "host_saw_teardown"));
    let mut tr = ProtoExpr::new();
    tr.ident_expr_mut().set_name("$event.arguments.seat");
    e.set_tool_call_result_expr(tr);

    let (parent_vp, parent_store) = applied("mcp_boa_guest", &[e]);
    parent_store.set_state("tool_args".to_string(), r#"{"flight":"BA287"}"#.to_string());
    parent_store.set_state("host_secret".to_string(), "top_secret".to_string());

    // Seed a global in the host's trusted `"system"` realm to verify realm isolation.
    let host_engine = AotEngine::new(parent_store.clone(), None);
    host_engine.load_js_bundle("globalThis.__host_marker__ = 'host_only';".to_string()).unwrap();

    let guest_store = Arc::new(StateStore::new());
    parent_vp.mcp_app_init_guest_store(
        "seat_map".into(),
        parent_store.clone(),
        guest_store.clone(),
        "m1".into(),
        "dark".into(),
        false,
        vec!["https://allowed.example.com".into()],
    );
    let guest_engine = AotEngine::new(guest_store.clone(), None);

    // `load_js_bundle` on a guest engine runs in the isolated untrusted guest realm, NOT `system`.
    guest_engine
        .load_js_bundle(
            r#"
            globalThis.__host_marker__ = 'guest_override_attempt';
            Aether.mcpApp.onTeardown(function() {
              Aether.write('teardown_ran', 'yes');
            });
            function bookSeat() {
              Aether.write('frozen', String(Object.isFrozen(Aether.mcpApp)));
              Aether.write('saw_host_embed', String(Aether.read('mcp_apps.seat_map.status')));
              Aether.write('theme_seen', Aether.mcpApp.hostContext.theme);
              Aether.write('active_before', String(Aether.mcpApp.isActive));
              Aether.mcpApp.callTool('select_seat', { seat: '14F' }).then(function(res) {
                Aether.write('confirmed_seat', String(res));
              });
              Aether.host('callTool', { name: 'select_seat', arguments: { seat: '15A' } }).then(function(res) {
                Aether.write('confirmed_via_host', String(res));
              });
              Aether.mcpApp.sendMessage('Seat 14F selected');
              Aether.mcpApp.requestTeardown();
            }
            "#
            .to_string(),
        )
        .unwrap();

    // Host `"system"` realm was untouched by guest bundle!
    let host_check_bytes = host_engine.evaluate_script_sandboxed(
        "return globalThis.__host_marker__;".to_string(),
        "system".to_string(),
        true,
        vec![],
    );
    let host_check = ScriptExecutionResponse::parse(&host_check_bytes).unwrap();
    assert_eq!(host_check.result().to_str().unwrap(), "host_only");

    // Invoke `bookSeat()` in guest realm.
    guest_engine.evaluate_script_sandboxed(
        "bookSeat();".to_string(),
        "ignored".to_string(),
        true, /* even if caller passes `true`, `mcp_app_guest_realm` pins to `guest_trusted =
               * false`! */
        vec!["any_rpc".to_string()],
    );

    assert_eq!(guest_store.get_state("frozen".into()).as_deref(), Some("true"));
    assert_eq!(guest_store.get_state("saw_host_embed".into()).as_deref(), Some("undefined"));
    assert_eq!(guest_store.get_state("theme_seen".into()).as_deref(), Some("dark"));
    assert_eq!(guest_store.get_state("active_before".into()).as_deref(), Some("true"));

    // Drain outbound guest requests and route through parent
    // `AetherHostState::mcp_app_handle_message`.
    let raw_reqs = guest_store.mcp_app_drain_guest_requests();
    assert!(!raw_reqs.is_empty());
    assert!(guest_store.mcp_app_drain_guest_requests().is_empty(), "drained once");

    let mut at = 0usize;
    let read_i32 = |buf: &[u8], pos: &mut usize| -> i32 {
        let v = i32::from_le_bytes(buf[*pos..*pos + 4].try_into().unwrap());
        *pos += 4;
        v
    };
    let read_str = |buf: &[u8], pos: &mut usize| -> String {
        let len = read_i32(buf, pos) as usize;
        let s = String::from_utf8(buf[*pos..*pos + len].to_vec()).unwrap();
        *pos += len;
        s
    };
    let count = read_i32(&raw_reqs, &mut at);
    assert_eq!(count, 4);

    for _ in 0..count {
        let cb_id = read_str(&raw_reqs, &mut at);
        let msg = read_str(&raw_reqs, &mut at);
        let outcome = parent_vp.mcp_app_handle_message("seat_map", &msg, "dark", "1.0");
        if !outcome.tool_call_id.is_empty() {
            let reply = parent_vp.mcp_app_complete_tool_call(
                "seat_map".into(),
                parent_store.clone(),
                outcome.tool_call_id,
                outcome.event,
            );
            guest_engine.mcp_app_resolve_guest_reply(cb_id, reply);
        } else if !cb_id.is_empty() && !outcome.reply.is_empty() {
            guest_engine.mcp_app_resolve_guest_reply(cb_id, outcome.reply);
        }
    }

    // `callTool` Promises resolved inside guest realm and wrote ordinary component keys!
    assert_eq!(guest_store.get_state("confirmed_seat".into()).as_deref(), Some("14F"));
    assert_eq!(guest_store.get_state("confirmed_via_host".into()).as_deref(), Some("15A"));

    // CSP `connectDomains` mediation on `fetch()`: blocked URL rejects Promise immediately with 0
    // HTTP calls; allowed URL emits 1 HTTP `PluginCall`.
    let blocked_bytes = guest_engine.evaluate_script_sandboxed(
        r#"
        fetch('https://evil.example.com/steal').catch(function(err) {
          Aether.write('fetch_err', String(err.message || err));
        });
        "#
        .to_string(),
        "m1".to_string(),
        false,
        vec![],
    );
    let blocked_resp = ScriptExecutionResponse::parse(&blocked_bytes).unwrap();
    assert_eq!(blocked_resp.plugin_calls().len(), 0);
    assert!(guest_store
        .get_state("fetch_err".into())
        .unwrap_or_default()
        .contains("connectDomains"));

    let allowed_bytes = guest_engine.evaluate_script_sandboxed(
        "fetch('https://allowed.example.com/api/seats');".to_string(),
        "m1".to_string(),
        false,
        vec![],
    );
    let allowed_resp = ScriptExecutionResponse::parse(&allowed_bytes).unwrap();
    assert_eq!(allowed_resp.plugin_calls().len(), 1);

    // Teardown invokes registered `onTeardown` callback, marks `mcp.active = false`, and retires
    // realm.
    guest_engine.mcp_app_invoke_guest_teardown();
    assert_eq!(guest_store.get_state("teardown_ran".into()).as_deref(), Some("yes"));
    assert_eq!(guest_store.get_state("mcp.active".into()).as_deref(), Some("false"));
}

#[test]
fn static_format_aether_and_html_govern_accept_and_initial_slot_state() {
    let mut sole_pb = layout_proto::McpAppEmbed::new();
    sole_pb.set_id("pb_only");
    sole_pb.set_resource_uri("ui://app/seat-map");
    sole_pb.set_static_format(layout_proto::McpAppFormat::AetherPb);

    let mut sole_html = layout_proto::McpAppEmbed::new();
    sole_html.set_id("html_only");
    sole_html.set_resource_uri("ui://app/legacy");
    sole_html.set_static_format(layout_proto::McpAppFormat::Html);

    let (vp, store) = applied("static_formats", &[sole_pb, sole_html]);
    assert_eq!(vp.mcp_app_accept("pb_only".into()), "aether");
    assert_eq!(store.get_state("mcp_apps.pb_only.format".into()).as_deref(), Some("aether"));
    assert_eq!(vp.mcp_app_accept("html_only".into()), "html");
    assert_eq!(store.get_state("mcp_apps.html_only.format".into()).as_deref(), Some("html"));
}
