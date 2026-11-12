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
/// manifest ids, and the children (the per-instance fallback) are inserted as HTML.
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
        r#"<x-lottie id="${id}" src="${src||}" playbackstate="${playbackState||stopped}" ae-on-done="${onDone||}">${children||}</x-lottie>"#,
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
    node.children_mut().push(poster);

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
fn native_view_blocked_on_untrusted_routes_renders_its_fallback_children() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};

    crate::native_views::register_native_view_template(
        "SsrTestBlocked",
        r#"<x-blocked id="${id}">${children||}</x-blocked>"#,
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
        node.children_mut().push(poster);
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
    let untrusted = render(false);
    assert!(!untrusted.contains("<x-blocked"), "{untrusted}");
    assert!(untrusted.contains("Fallback poster"), "{untrusted}");
}
