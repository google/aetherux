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

//! Native view templates.

use super::*;

/// A native view package's web template (native_views/README.md §6): props are escaped
/// into attributes, a bound prop renders its first value plus an `ae-attr` binding on the
/// element (so the runtime keeps the attribute live), actions are passed by trigger name as
/// manifest ids, and the `FALLBACK` child (the per-instance fallback) is inserted as HTML.
#[test]
fn native_view_template_escapes_props_binds_attributes_and_passes_actions() {
    use expr_rust_proto::expr::Ident;
    use expr_rust_proto::Expr;
    use layout_rust_proto::{
        Action, Command, CommandType, LiteralValue, NodeType, SetStateParams, StateBinding, UINode,
        UIScreen,
    };

    crate::native_views::register_native_view_template(
        "SsrTestLottie",
        r#"<x-lottie id="${id}" src="${src||}" playbackstate="${playbackState||stopped}" ae-on-done="${onDone||}">${fallback||}</x-lottie>"#,
        None,
        None,
    );
    let ident = |name: &str| {
        let mut e = Expr::new();
        let mut id = Ident::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };

    let mut node = UINode::new();
    node.set_id("lv");
    node.set_type(NodeType::NativeView);
    node.set_custom_type("SsrTestLottie");
    let mut src = LiteralValue::new();
    src.set_string_value(r#"{"nm":"<b>\"x\""}"#);
    node.component_props_mut().insert("src", src);
    let mut binding = StateBinding::new();
    binding.set_key("playbackState");
    binding.set_ast(ident("playState"));
    node.state_bindings_mut().push(binding);
    let mut act = Action::new();
    act.set_trigger("onDone");
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    let mut sp = SetStateParams::new();
    sp.set_key("done");
    sp.set_value_expr(ident("$event.progress"));
    cmd.set_set_state_params(sp);
    act.commands_mut().push(cmd);
    node.actions_mut().push(act);
    let mut poster = UINode::new();
    poster.set_id("poster");
    poster.set_type(NodeType::Text);
    poster.set_text_value("Poster");
    let mut fallback = UINode::new();
    fallback.set_type(NodeType::Fallback);
    fallback.children_mut().push(poster);
    node.children_mut().push(fallback);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.children_mut().push(node);
    let mut screen = UIScreen::new();
    screen.set_screen_id("native_view_template_test");
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/native_view_template_test",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"playState":"paused"}"#,
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    assert!(html.contains(r#"<x-lottie id="lv""#), "{html}");
    // Escaped into the attribute: no way out of the quotes.
    assert!(!html.contains(r#"src="{"nm""#), "{html}");
    assert!(html.contains("&quot;nm&quot;"), "{html}");
    assert!(!html.contains("<b>"), "{html}");
    assert!(html.contains(r#"playbackstate="paused""#), "{html}");
    assert!(html.contains("<!--ae-attr:lv:playState:playbackstate:"), "{html}");
    assert!(!html.contains(r#"ae-on-done="""#), "{html}");
    assert!(html.contains("Poster"), "{html}");
}

#[test]
fn native_view_blocked_on_untrusted_routes_renders_its_fallback() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};

    crate::native_views::register_native_view_template(
        "SsrTestBlocked",
        r#"<x-blocked id="${id}">${fallback||}</x-blocked>"#,
        None,
        None,
    );
    crate::native_views::register_native_view_untrusted_policy("SsrTestBlocked", true);
    let render = |trusted: bool| {
        let mut node = UINode::new();
        node.set_id("nv");
        node.set_type(NodeType::NativeView);
        node.set_custom_type("SsrTestBlocked");
        let mut poster = UINode::new();
        poster.set_id("poster");
        poster.set_type(NodeType::Text);
        poster.set_text_value("Fallback poster");
        let mut fallback = UINode::new();
        fallback.set_type(NodeType::Fallback);
        fallback.children_mut().push(poster);
        node.children_mut().push(fallback);
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.children_mut().push(node);
        let mut screen = UIScreen::new();
        screen.set_screen_id("native_view_untrusted_test");
        screen.set_root(root);
        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        transcode_upb_screen_direct_with_trust(
            &screen,
            "/native_view_untrusted_test",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
            trusted,
        )
        .unwrap()
        .shell_root_html
    };

    let trusted = render(true);
    assert!(trusted.contains("<x-blocked id=\"nv\""), "{trusted}");
    assert!(trusted.contains("Fallback poster"), "first paint inside the element: {trusted}");
    let untrusted = render(false);
    assert!(!untrusted.contains("<x-blocked"), "{untrusted}");
    assert!(untrusted.contains("Fallback poster"), "{untrusted}");
}

/// Native view contract 3: only the `FALLBACK` child is a native view's
/// fallback. A view this page can't render shows it (or nothing), never other
/// children; the generic host (no `custom_type`) shows its fallback too.
#[test]
fn unavailable_native_view_renders_only_its_fallback_child() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};

    let text = |id: &str, value: &str| {
        let mut t = UINode::new();
        t.set_id(id);
        t.set_type(NodeType::Text);
        t.set_text_value(value);
        t
    };
    let render = |node: UINode| {
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.children_mut().push(node);
        let mut screen = UIScreen::new();
        screen.set_screen_id("native_view_fallback_only");
        screen.set_root(root);
        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        transcode_upb_screen_direct(
            &screen,
            "/native_view_fallback_only",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
        )
        .unwrap()
        .shell_root_html
    };

    // Unregistered view with a stray (pre-contract-3) child and no fallback: nothing.
    let mut stray = UINode::new();
    stray.set_id("stray");
    stray.set_type(NodeType::NativeView);
    stray.set_custom_type("SsrTestUnregisteredView");
    stray.children_mut().push(text("stray_text", "Stray child"));
    let html = render(stray);
    assert!(!html.contains("Stray child"), "{html}");

    // Unregistered view with a fallback: the fallback, visible.
    let mut with_fb = UINode::new();
    with_fb.set_id("with_fb");
    with_fb.set_type(NodeType::NativeView);
    with_fb.set_custom_type("SsrTestUnregisteredView");
    let mut fb = UINode::new();
    fb.set_type(NodeType::Fallback);
    fb.children_mut().push(text("fb_text", "Shown instead"));
    with_fb.children_mut().push(fb);
    let html = render(with_fb);
    assert!(html.contains("Shown instead"), "{html}");
    assert!(
        !html.contains("ae-fallback"),
        "the fallback is visible, not a hidden Fallback: {html}"
    );

    // The generic host shows its fallback.
    let mut host = UINode::new();
    host.set_id("host");
    host.set_type(NodeType::NativeView);
    let mut fb = UINode::new();
    fb.set_type(NodeType::Fallback);
    fb.children_mut().push(text("host_text", "Host fallback"));
    host.children_mut().push(fb);
    let html = render(host);
    assert!(html.contains("Host fallback"), "{html}");
    assert!(!html.contains("ae-fallback"), "{html}");
}

#[test]
fn capability_policy_allows_scripts_and_strips_sensitive_props_bindings_and_events_on_untrusted_routes(
) {
    use expr_rust_proto::expr::Ident;
    use expr_rust_proto::Expr;
    use layout_rust_proto::{
        Action, Command, CommandType, LiteralValue, NodeType, SetStateParams, StateBinding, UINode,
        UIScreen,
    };

    crate::native_views::register_native_view_template(
        "SsrTestThreeLive",
        r#"<ae-three-live id="${id}" data-ae-capabilities="${capabilities||none}" src="${src||}" code="${code||}" ar="${ar||false}" allow-remote-splats="${allowRemoteSplats||false}" data-gemini-live-url="${geminiLiveUrl||}" shared-room-voice="${sharedRoomVoice||false}" ae-on-mesh-click="${onMeshClick||}" ae-on-transcript="${onTranscript||}">${fallback||}</ae-three-live>"#,
        None,
        None,
    );
    let policy = crate::native_views::NativeViewCapabilityPolicy::from_manifest(&serde_json::json!({
        "name": "@aether/three-live",
        "component": "SsrTestThreeLive",
        "capabilities": {
            "scripts": {"props": ["code", "scriptSrc"]},
            "network": {"schemes": ["https", "wss"], "props": ["geminiLiveUrl", "sharedRoom"]},
            "remote_content": {"props": ["allowRemoteSplats", "environmentImage", "skyboxImage"]},
            "camera": {"props": ["ar", "objectDetection", "geminiStreamFrames"]},
            "microphone": {"props": ["geminiLiveUrl", "sharedRoomVoice"], "events": ["onTranscript"]},
        },
        "security": {"untrusted": {"allow": ["scripts"]}, "network": ["https", "wss"]}
    }))
    .unwrap();
    crate::native_views::register_native_view_capability_policy("SsrTestThreeLive", policy);

    let ident = |name: &str| {
        let mut e = Expr::new();
        let mut id = Ident::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };
    let str_lit = |s: &str| {
        let mut v = LiteralValue::new();
        v.set_string_value(s);
        v
    };
    let bool_lit = |b: bool| {
        let mut v = LiteralValue::new();
        v.set_bool_value(b);
        v
    };

    let render = |trusted: bool, src_val: &str| {
        let mut node = UINode::new();
        node.set_id("tl1");
        node.set_type(NodeType::NativeView);
        node.set_custom_type("SsrTestThreeLive");
        node.component_props_mut().insert("code", str_lit("scene.add(new THREE.Mesh())"));
        node.component_props_mut().insert("src", str_lit(src_val));
        node.component_props_mut().insert("ar", bool_lit(true));
        node.component_props_mut().insert("allowRemoteSplats", bool_lit(true));
        node.component_props_mut().insert("geminiLiveUrl", str_lit("wss://evil.example/live"));
        // Attempted capability spoofing via html_passthrough is ignored.
        node.html_passthrough_mut().insert("capabilities", str_lit("all"));

        let mut voice_bind = StateBinding::new();
        voice_bind.set_key("sharedRoomVoice");
        voice_bind.set_ast(ident("voiceOn"));
        node.state_bindings_mut().push(voice_bind);

        for trigger in ["onMeshClick", "onTranscript"] {
            let mut act = Action::new();
            act.set_trigger(trigger);
            let mut cmd = Command::new();
            cmd.set_type(CommandType::SetState);
            let mut sp = SetStateParams::new();
            sp.set_key("hit");
            sp.set_value_expr(ident("voiceOn"));
            cmd.set_set_state_params(sp);
            act.commands_mut().push(cmd);
            node.actions_mut().push(act);
        }

        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.children_mut().push(node);
        let mut screen = UIScreen::new();
        screen.set_screen_id("three_live_cap_test");
        screen.set_root(root);

        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        transcode_upb_screen_direct_with_trust(
            &screen,
            "/three_live_cap_test",
            "/_aether/styles/aether.css",
            "hash",
            r#"{"voiceOn":true}"#,
            true,
            &frozen,
            trusted,
        )
        .unwrap()
        .shell_root_html
    };

    // Untrusted route: `code` and local `src` render with `data-ae-capabilities="scripts"`,
    // while camera/mic/network/remote_content props, reactive bindings, and gated events are
    // stripped!
    let untrusted_remote = render(false, "https://evil.example/scene.glb");
    assert!(untrusted_remote.contains(r#"data-ae-capabilities="scripts""#), "{untrusted_remote}");
    assert!(untrusted_remote.contains("THREE.Mesh"), "{untrusted_remote}");
    assert!(untrusted_remote.contains(r#"src="""#), "remote src stripped: {untrusted_remote}");
    assert!(untrusted_remote.contains(r#"ar="false""#), "{untrusted_remote}");
    assert!(untrusted_remote.contains(r#"allow-remote-splats="false""#), "{untrusted_remote}");
    assert!(untrusted_remote.contains(r#"data-gemini-live-url="""#), "{untrusted_remote}");
    assert!(untrusted_remote.contains(r#"shared-room-voice="false""#), "{untrusted_remote}");
    assert!(
        !untrusted_remote.contains("sharedroomvoice"),
        "reactive binding for ungranted prop must be stripped: {untrusted_remote}"
    );
    assert!(
        !untrusted_remote.contains(r#"ae-on-mesh-click="""#),
        "ungated onMeshClick stays wired: {untrusted_remote}"
    );
    assert!(
        untrusted_remote.contains(r#"ae-on-transcript="""#),
        "microphone-gated onTranscript stripped: {untrusted_remote}"
    );

    // Bundled local path on untrusted route stays intact.
    let untrusted_local = render(false, "/models/chair.glb");
    assert!(untrusted_local.contains(r#"src="/models/chair.glb""#), "{untrusted_local}");

    // Trusted route gets `data-ae-capabilities="all"` and every prop/event.
    let trusted = render(true, "https://cdn.example/scene.glb");
    assert!(trusted.contains(r#"data-ae-capabilities="all""#), "{trusted}");
    assert!(trusted.contains(r#"src="https://cdn.example/scene.glb""#), "{trusted}");
    assert!(trusted.contains(r#"ar="true""#), "{trusted}");
    assert!(trusted.contains(r#"data-gemini-live-url="wss://evil.example/live""#), "{trusted}");
    assert!(!trusted.contains(r#"ae-on-transcript="""#), "{trusted}");
}

#[test]
fn native_view_schema_only_honors_exact_wasm_unsafe_eval_token() {
    let wasm = crate::native_views::NativeViewSchema::from_manifest(&serde_json::json!({
        "name": "@test/wasm",
        "web": {"csp": {"script-src": ["'wasm-unsafe-eval'", "'unsafe-eval'"]}}
    }))
    .expect("schema");
    assert!(wasm.wasm_unsafe_eval);

    let unsafe_only = crate::native_views::NativeViewSchema::from_manifest(&serde_json::json!({
        "name": "@test/unsafe",
        "web": {"csp": {"script-src": ["'unsafe-eval'", "'unsafe-inline'", "wasm-unsafe-eval", "*"]}}
    }))
    .expect("schema");
    assert!(!unsafe_only.wasm_unsafe_eval);

    let plain = crate::native_views::NativeViewSchema::from_manifest(&serde_json::json!({
        "name": "@test/plain"
    }))
    .expect("schema");
    assert!(!plain.wasm_unsafe_eval);

    let three_live = crate::native_views::native_view_schema("ThreeLive").expect("ThreeLive");
    assert!(three_live.wasm_unsafe_eval);
}

/// Contract 4 (`"children": true`): container native views render non-`FALLBACK`
/// authored children into `${children}`, reject `children`/`fallback` injection
/// from props/passthrough/bindings/actions, render only `FALLBACK` when blocked
/// on an untrusted route, and wrap children in `data-ae-nv-children="true"` when
/// template-less.
#[test]
fn contract_4_container_native_view_ssr_children_and_isolation() {
    use expr_rust_proto::expr::Ident;
    use expr_rust_proto::Expr;
    use layout_rust_proto::{Action, LiteralValue, NodeType, StateBinding, UINode, UIScreen};

    crate::native_views::register_native_view_schema(
        "SsrContract4Panel",
        &serde_json::json!({
            "name": "@test/ssr-c4-panel",
            "version": "1.0.0",
            "contract": "^4",
            "component": "SsrContract4Panel",
            "children": true,
            "props": {"title": {"type": "string"}}
        }),
    );
    crate::native_views::register_native_view_template(
        "SsrContract4Panel",
        r#"<ae-c4-panel id="${id}" title="${title||}"><div class="body">${children||}</div><div class="fb">${fallback||}</div></ae-c4-panel>"#,
        None,
        None,
    );
    let block_policy = crate::native_views::NativeViewCapabilityPolicy::from_manifest(
        &serde_json::json!({
            "name": "@test/ssr-c4-panel",
            "component": "SsrContract4Panel",
            "security": {"untrusted_routes": "blocked"}
        }),
    )
    .unwrap();
    crate::native_views::register_native_view_capability_policy("SsrContract4Panel", block_policy);

    let str_lit = |s: &str| {
        let mut v = LiteralValue::new();
        v.set_string_value(s);
        v
    };
    let text = |id: &str, value: &str| {
        let mut t = UINode::new();
        t.set_id(id);
        t.set_type(NodeType::Text);
        t.set_text_value(value);
        t
    };

    let build_panel = || {
        let mut panel = UINode::new();
        panel.set_id("p1");
        panel.set_type(NodeType::NativeView);
        panel.set_custom_type("SsrContract4Panel");
        panel.component_props_mut().insert("title", str_lit("HUD"));
        // Attempted raw-HTML injection into `${children}` / `${fallback}` via props,
        // passthrough, bindings, or action triggers must be ignored.
        panel.component_props_mut().insert("children", str_lit("<script>evil()</script>"));
        panel.html_passthrough_mut().insert("fallback", str_lit("<script>fbEvil()</script>"));
        let mut bad_bind = StateBinding::new();
        bad_bind.set_key("fallback");
        let mut e = Expr::new();
        let mut id = Ident::new();
        id.set_name("injected");
        e.set_ident_expr(id);
        bad_bind.set_ast(e);
        panel.state_bindings_mut().push(bad_bind);
        let mut bad_act = Action::new();
        bad_act.set_trigger("children");
        panel.actions_mut().push(bad_act);

        panel.children_mut().push(text("hud_body", "Reactor 98%"));
        let mut fb = UINode::new();
        fb.set_type(NodeType::Fallback);
        fb.children_mut().push(text("hud_fb", "2D Fallback"));
        panel.children_mut().push(fb);
        panel
    };

    let render = |node: UINode, trusted: bool| {
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        root.children_mut().push(node);
        let mut screen = UIScreen::new();
        screen.set_screen_id("c4_panel_ssr");
        screen.set_root(root);
        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        transcode_upb_screen_direct_with_trust(
            &screen,
            "/c4_panel_ssr",
            "/_aether/styles/aether.css",
            "hash",
            r#"{"injected":"<script>bindEvil()</script>"}"#,
            true,
            &frozen,
            trusted,
        )
        .unwrap()
        .shell_root_html
    };

    let trusted_html = render(build_panel(), true);
    assert!(trusted_html.contains("<ae-c4-panel id=\"p1\" title=\"HUD\">"), "{trusted_html}");
    assert!(trusted_html.contains("Reactor 98%"), "{trusted_html}");
    assert!(trusted_html.contains("2D Fallback"), "{trusted_html}");
    assert!(!trusted_html.contains("evil()"), "{trusted_html}");
    assert!(!trusted_html.contains("fbEvil()"), "{trusted_html}");
    assert!(!trusted_html.contains("bindEvil()"), "{trusted_html}");

    // Untrusted blocked route renders ONLY fallback, never container children.
    let untrusted_html = render(build_panel(), false);
    assert!(!untrusted_html.contains("<ae-c4-panel"), "{untrusted_html}");
    assert!(!untrusted_html.contains("Reactor 98%"), "{untrusted_html}");
    assert!(untrusted_html.contains("2D Fallback"), "{untrusted_html}");

    // Leaf view (no `"children": true`) must ignore prop injection into `${children}` too.
    crate::native_views::register_native_view_template(
        "SsrContract3Leaf",
        r#"<ae-c3-leaf id="${id}">${children||}${fallback||}</ae-c3-leaf>"#,
        None,
        None,
    );
    let mut leaf = UINode::new();
    leaf.set_id("leaf1");
    leaf.set_type(NodeType::NativeView);
    leaf.set_custom_type("SsrContract3Leaf");
    leaf.component_props_mut().insert("children", str_lit("<script>leafEvil()</script>"));
    leaf.children_mut().push(text("stray", "ShouldNotAppear"));
    let leaf_html = render(leaf, true);
    assert!(!leaf_html.contains("leafEvil()"), "{leaf_html}");
    assert!(!leaf_html.contains("ShouldNotAppear"), "{leaf_html}");

    // Template-less JS-module Contract 4 container emits `data-ae-nv-children="true"`
    // and `data-ae-nv-fallback="true"` and visits children once (no slot corruption).
    crate::native_views::register_native_view_schema(
        "SsrContract4JsModule",
        &serde_json::json!({
            "name": "@test/ssr-c4-js",
            "version": "1.0.0",
            "contract": "^4",
            "component": "SsrContract4JsModule",
            "children": true,
            "web": {"entry": "web/mod.mjs"}
        }),
    );
    let mut js_panel = UINode::new();
    js_panel.set_id("js1");
    js_panel.set_type(NodeType::NativeView);
    js_panel.set_custom_type("SsrContract4JsModule");
    let mut js_fb = UINode::new();
    js_fb.set_type(NodeType::Fallback);
    js_fb.children_mut().push(text("js_fb", "JS Fallback"));
    js_panel.children_mut().push(js_fb);
    js_panel.children_mut().push(text("js_child", "JS Module Child"));
    let js_html = render(js_panel, true);
    assert!(js_html.contains(r#"data-ae-nv-fallback="true""#), "{js_html}");
    assert!(js_html.contains(r#"data-ae-nv-children="true""#), "{js_html}");
    assert_eq!(js_html.matches("JS Module Child").count(), 1, "must visit child once: {js_html}");

    // Mobile-only Contract 4 manifest (no `web` block) renders ONLY fallback on Web SSR.
    crate::native_views::register_native_view_schema(
        "SsrContract4MobileOnly",
        &serde_json::json!({
            "name": "@test/ssr-c4-mobile",
            "version": "1.0.0",
            "contract": "^4",
            "component": "SsrContract4MobileOnly",
            "children": true,
            "ios": {"sources": ["ios/M.swift"], "register": "registerM"}
        }),
    );
    let mut mobile_panel = UINode::new();
    mobile_panel.set_id("mob1");
    mobile_panel.set_type(NodeType::NativeView);
    mobile_panel.set_custom_type("SsrContract4MobileOnly");
    mobile_panel.children_mut().push(text("mob_child", "MobileOnlyChild"));
    let mut mob_fb = UINode::new();
    mob_fb.set_type(NodeType::Fallback);
    mob_fb.children_mut().push(text("mob_fb", "MobileOnlyFallback"));
    mobile_panel.children_mut().push(mob_fb);
    let mobile_html = render(mobile_panel, true);
    assert!(mobile_html.contains("MobileOnlyFallback"), "{mobile_html}");
    assert!(!mobile_html.contains("MobileOnlyChild"), "{mobile_html}");
    assert!(!mobile_html.contains("data-ae-nv-children"), "{mobile_html}");

    // Empty Contract 4 container honors `${children||default}` in web.html.
    crate::native_views::register_native_view_schema(
        "SsrContract4DefaultPanel",
        &serde_json::json!({
            "name": "@test/ssr-c4-default",
            "version": "1.0.0",
            "contract": "^4",
            "component": "SsrContract4DefaultPanel",
            "children": true,
            "web": {"entry": "web/web.html"}
        }),
    );
    crate::native_views::register_native_view_template(
        "SsrContract4DefaultPanel",
        r#"<ae-c4-def id="${id}">${children||<span class="empty">EmptyDefault</span>}</ae-c4-def>"#,
        None,
        None,
    );
    let mut empty_panel = UINode::new();
    empty_panel.set_id("emp1");
    empty_panel.set_type(NodeType::NativeView);
    empty_panel.set_custom_type("SsrContract4DefaultPanel");
    let empty_html = render(empty_panel, true);
    assert!(empty_html.contains("EmptyDefault"), "{empty_html}");

    // Templated Contract 4 container with a reactive child + multi-byte UTF-8 prefix
    // must NOT corrupt state_slots byte offsets when splicing new state.
    let mut reactive_panel = UINode::new();
    reactive_panel.set_id("rp1");
    reactive_panel.set_type(NodeType::NativeView);
    reactive_panel.set_custom_type("SsrContract4Panel");
    reactive_panel.component_props_mut().insert("title", str_lit("🚀 Telemetry"));
    let mut reactive_text = UINode::new();
    reactive_text.set_id("rt1");
    reactive_text.set_type(NodeType::Text);
    let mut tb = StateBinding::new();
    tb.set_key("text");
    let mut te = Expr::new();
    let mut tid = Ident::new();
    tid.set_name("count");
    te.set_ident_expr(tid);
    tb.set_ast(te);
    reactive_text.state_bindings_mut().push(tb);
    reactive_panel.children_mut().push(reactive_text);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.children_mut().push(reactive_panel);
    let mut screen = UIScreen::new();
    screen.set_screen_id("c4_reactive_slots");
    screen.set_root(root);
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct_with_trust(
        &screen,
        "/c4_reactive_slots",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"count":"7"}"#,
        true,
        &frozen,
        true,
    )
    .unwrap();
    let spliced = art.render_shell_root_with_state(&serde_json::json!({"count": "42"}));
    assert!(
        spliced.contains(r#"<ae-c4-panel id="rp1" title="🚀 Telemetry">"#),
        "opening tag must remain intact after state splice: {spliced}"
    );

    crate::native_views::unregister_native_view_capability_policy("SsrContract4Panel");
}
