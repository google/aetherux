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

//! MCP App embeds (`<McpApp>`, `UIScreen.mcp_app_embeds`): the frame shell,
//! the embed table and the seeded slot state (`super::super::mcp_apps`).

use super::*;

fn slot_node(id: &str, role: layout_rust_proto::McpAppSlotRole) -> layout_rust_proto::UINode {
    let mut n = layout_rust_proto::UINode::new();
    n.set_id(id);
    n.set_type(layout_rust_proto::NodeType::Html);
    n.set_sandbox("allow-scripts");
    n.mcp_app_slot_mut().set_embed_id(id);
    n.mcp_app_slot_mut().set_role(role);
    n
}

fn screen_with(
    children: Vec<layout_rust_proto::UINode>,
    embeds: Vec<layout_rust_proto::McpAppEmbed>,
) -> layout_rust_proto::UIScreen {
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("mcp");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    for c in children {
        root.children_mut().push(c);
    }
    screen.set_root(root);
    for e in embeds {
        screen.mcp_app_embeds_mut().push(e);
    }
    screen
}

fn render(
    screen: &layout_rust_proto::UIScreen,
    trusted: bool,
) -> crate::web::CanonicalLayoutArtifacts {
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    transcode_upb_screen_direct_with_trust(
        screen,
        "/mcp",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
        trusted,
    )
    .unwrap()
}

fn static_embed(id: &str, uri: &str) -> layout_rust_proto::McpAppEmbed {
    let mut e = layout_rust_proto::McpAppEmbed::new();
    e.set_id(id);
    e.set_resource_uri(uri);
    e.accepted_formats_mut().push(layout_rust_proto::McpAppFormat::Html);
    e
}

/// The `<iframe>` start tag of the frame with `id`.
fn frame_tag<'h>(html: &'h str, id: &str) -> &'h str {
    let start = html.find(&format!("<iframe id=\"{id}\"")).expect("frame rendered");
    let end = html[start..].find('>').unwrap() + start;
    &html[start..=end]
}

/// A `SOLE` slot is an empty, lazily loaded, opaque-origin frame shell with a
/// fixed placeholder height, on a trusted route as on an untrusted one; it
/// marks the `iframe` plugin required. Fields the node may carry that would
/// load something (`url`, `html_source`, a `sandbox` passthrough) are ignored:
/// only the runtime's resolution decides what the frame loads.
#[test]
fn sole_slot_renders_a_sandboxed_frame_shell() {
    for trusted in [false, true] {
        let mut node = slot_node("seat_map", layout_rust_proto::McpAppSlotRole::Sole);
        node.set_url("https://evil.example/");
        node.set_html_source("<script>alert(1)</script>");
        node.set_node_title("Seat map");
        let screen =
            screen_with(vec![node], vec![static_embed("seat_map", "ui://flights/seat-map")]);
        let art = render(&screen, trusted);
        let tag = frame_tag(&art.shell_root_html, "seat_map");
        assert_eq!(
            tag,
            "<iframe id=\"seat_map\" sandbox=\"allow-scripts\" data-ae-mcp-app=\"seat_map\" loading=\"lazy\" height=\"150\" title=\"Seat map\">",
            "trusted={trusted}"
        );
        assert!(!art.shell_root_html.contains("allow-same-origin"));
        assert!(!art.shell_root_html.contains("evil.example"));
        assert!(!art.shell_root_html.contains("alert(1)"));
        assert!(art.required_plugins.contains("iframe"), "trusted={trusted}");
    }
}

/// The frame's own attributes precede anything the node carries, so a data
/// attribute or passthrough cannot shadow the sandbox or the embed id (a
/// browser keeps the first of two same-named attributes).
#[test]
fn node_attributes_cannot_shadow_the_frame_attributes() {
    let mut node = slot_node("seat_map", layout_rust_proto::McpAppSlotRole::Sole);
    node.data_attributes_mut().insert("ae-mcp-app", "other");
    let screen = screen_with(vec![node], vec![static_embed("seat_map", "ui://flights/seat-map")]);
    let art = render(&screen, true);
    let tag = frame_tag(&art.shell_root_html, "seat_map");
    let ours = tag.find("data-ae-mcp-app=\"seat_map\"").expect("embed id");
    let theirs = tag.find("data-ae-mcp-app=\"other\"").expect("node data attribute");
    assert!(ours < theirs, "{tag}");
    assert!(tag.find("sandbox=\"allow-scripts\"").unwrap() < theirs, "{tag}");
}

/// The embed table rides inside the root: the URI (literal or a manifest
/// expression), the input / result / tool-call-result expressions as manifest
/// ids, the display mode, the server, and one manifest action per trigger.
#[test]
fn embed_table_lists_expressions_and_actions_as_manifest_ids() {
    let node = slot_node("seat_map", layout_rust_proto::McpAppSlotRole::Sole);
    let mut embed = layout_rust_proto::McpAppEmbed::new();
    embed.set_id("seat_map");
    embed.set_server("flights");
    let uri = ident_expr("uri");
    let uri_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &uri.as_view(),
    ));
    embed.set_resource_uri_expr(uri);
    let input = ident_expr("args");
    let input_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &input.as_view(),
    ));
    embed.set_input_expr(input);
    let result = ident_expr("flight");
    let result_id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(
        &result.as_view(),
    ));
    embed.set_result_expr(result);
    embed.set_display_mode(layout_rust_proto::McpAppDisplayMode::Pip);
    let mut on_tool = layout_rust_proto::Action::new();
    on_tool.set_trigger("onToolCall");
    on_tool.commands_mut().push(set_state_test_command("picked", "1"));
    let tool_id = manifest_action(&on_tool.as_view(), true).unwrap().id;
    embed.actions_mut().push(on_tool);
    let mut duplicate = layout_rust_proto::Action::new();
    duplicate.set_trigger("onToolCall");
    duplicate.commands_mut().push(set_state_test_command("picked", "2"));
    embed.actions_mut().push(duplicate);
    let screen = screen_with(vec![node], vec![embed]);
    let art = render(&screen, true);

    let expected = serde_json::json!([{
        "i": "seat_map",
        "s": "flights",
        "u": null,
        "ue": uri_id,
        "in": input_id,
        "re": result_id,
        "tr": null,
        "dm": "pip",
        "a": {"onToolCall": tool_id},
    }]);
    let tag = format!(
        "<script type=\"application/json\" data-ae-mcp-apps>{}</script>",
        crate::js::json_in_script(&expected.to_string())
    );
    assert!(art.shell_root_html.contains(&tag), "{}", art.shell_root_html);
    let manifest = &art.route_scripts.page_js;
    for id in [&uri_id, &input_id, &result_id, &tool_id] {
        assert!(manifest.contains(&format!("{id:?}: ")), "{id} missing from:\n{manifest}");
    }
}

/// Embeds with an invalid id or no URI are not in the table; a screen without
/// a valid embed ships no table at all.
#[test]
fn invalid_embeds_are_left_out_of_the_table() {
    let mut no_uri = layout_rust_proto::McpAppEmbed::new();
    no_uri.set_id("empty");
    let bad_id = static_embed("bad id\"><script>", "ui://x/y");
    let screen = screen_with(vec![], vec![no_uri, bad_id]);
    let art = render(&screen, false);
    assert!(!art.shell_root_html.contains("data-ae-mcp-apps"), "{}", art.shell_root_html);
    assert!(!art.shell_root_html.contains("<script>"), "{}", art.shell_root_html);
}

/// The web renders every embed as HTML, so the slot state starts as
/// `status = "loading"`, `format = "html"`; a value the request already
/// carries is kept.
#[test]
fn slot_state_is_seeded_into_the_page_state() {
    let node = slot_node("seat_map", layout_rust_proto::McpAppSlotRole::Sole);
    let screen = screen_with(vec![node], vec![static_embed("seat_map", "ui://flights/seat-map")]);
    let art = render(&screen, false);
    assert_eq!(art.dynamic_state["mcp_apps.seat_map.status"], "loading");
    assert_eq!(art.dynamic_state["mcp_apps.seat_map.format"], "html");

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct_with_trust(
        &screen,
        "/mcp",
        "/_aether/styles/aether.css",
        "hash",
        "{\"mcp_apps.seat_map.status\":\"ready\"}",
        true,
        &frozen,
        false,
    )
    .unwrap();
    assert_eq!(art.dynamic_state["mcp_apps.seat_map.status"], "ready");
}

/// Forward compatibility with Aether `.pb` embeds (plan §1.2): a `HOST` box
/// with an `HTML_CONTENT` and an `AETHER_CONTENT` child renders the box and
/// the HTML frame only; the `.pb` branch is never rendered on the web.
#[test]
fn host_layout_renders_only_the_html_branch() {
    let mut host = layout_rust_proto::UINode::new();
    host.set_id("seat_map");
    host.set_type(layout_rust_proto::NodeType::Box);
    host.mcp_app_slot_mut().set_embed_id("seat_map");
    host.mcp_app_slot_mut().set_role(layout_rust_proto::McpAppSlotRole::Host);
    let mut html = slot_node("seat_map", layout_rust_proto::McpAppSlotRole::HtmlContent);
    html.set_id("seat_map_html");
    let mut pb = layout_rust_proto::UINode::new();
    pb.set_id("seat_map_pb");
    pb.set_type(layout_rust_proto::NodeType::LazyView);
    pb.set_url("ui://flights/seat-map");
    pb.mcp_app_slot_mut().set_embed_id("seat_map");
    pb.mcp_app_slot_mut().set_role(layout_rust_proto::McpAppSlotRole::AetherContent);
    host.children_mut().push(html);
    host.children_mut().push(pb);
    let mut embed = static_embed("seat_map", "ui://flights/seat-map");
    embed.accepted_formats_mut().clear();
    embed.accepted_formats_mut().push(layout_rust_proto::McpAppFormat::AetherPb);
    embed.accepted_formats_mut().push(layout_rust_proto::McpAppFormat::Html);
    let screen = screen_with(vec![host], vec![embed]);
    let art = render(&screen, false);
    let tag = frame_tag(&art.shell_root_html, "seat_map_html");
    assert!(tag.contains("data-ae-mcp-app=\"seat_map\""), "{tag}");
    assert!(art.shell_root_html.contains("id=\"seat_map\""), "{}", art.shell_root_html);
    assert!(!art.shell_root_html.contains("seat_map_pb"), "{}", art.shell_root_html);
    assert!(!art.shell_root_html.contains(&format!("{ATTR_LAZY}=")), "{}", art.shell_root_html);
    assert_eq!(art.dynamic_state["mcp_apps.seat_map.format"], "html");
}

/// A `SOLE` `LAZY_VIEW` slot (`format="aether"` or a promoted same-app embed)
/// renders on the web as the same sandboxed `<iframe>` shell as an `HTML` slot,
/// since the web resolves every embed as HTML (transcoding `.pb` on the server).
#[test]
fn sole_lazy_view_slot_renders_as_sandboxed_mcp_app_frame_on_web() {
    let mut pb_sole = layout_rust_proto::UINode::new();
    pb_sole.set_id("seat_map");
    pb_sole.set_type(layout_rust_proto::NodeType::LazyView);
    pb_sole.mcp_app_slot_mut().set_embed_id("seat_map");
    pb_sole.mcp_app_slot_mut().set_role(layout_rust_proto::McpAppSlotRole::Sole);
    let mut embed = layout_rust_proto::McpAppEmbed::new();
    embed.set_id("seat_map");
    embed.set_resource_uri("ui://flights/seat-map");
    embed.set_static_format(layout_rust_proto::McpAppFormat::AetherPb);
    let screen = screen_with(vec![pb_sole], vec![embed]);
    let art = render(&screen, false);
    let tag = frame_tag(&art.shell_root_html, "seat_map");
    assert!(tag.contains("data-ae-mcp-app=\"seat_map\""), "{tag}");
    assert!(tag.contains("sandbox=\"allow-scripts\""), "{tag}");
    assert!(!art.shell_root_html.contains(&format!("{ATTR_LAZY}=")), "{}", art.shell_root_html);
    assert!(art.required_plugins.contains(&"iframe".to_string()), "{:?}", art.required_plugins);
    assert_eq!(art.dynamic_state["mcp_apps.seat_map.format"], "html");
}

/// A `HOST` box itself, and a slot without a valid id, render like any node.
#[test]
fn non_frame_slots_render_as_plain_nodes() {
    let mut odd = slot_node("x", layout_rust_proto::McpAppSlotRole::Sole);
    odd.mcp_app_slot_mut().set_embed_id("not valid");
    let screen = screen_with(vec![odd], vec![]);
    let art = render(&screen, false);
    let tag = frame_tag(&art.shell_root_html, "x");
    assert!(!tag.contains("data-ae-mcp-app"), "{tag}");
    assert!(tag.contains("sandbox=\"allow-scripts\""), "{tag}");
}
