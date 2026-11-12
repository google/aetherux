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

//! Unit tests for [`super`] (the single-pass transcoder in `html.rs`).

use super::actions::manifest_action;
use super::commands::{command_uses_web_grpc, extract_single_command_js};
use super::entry::{
    compact_message_catalog, extract_upb_screen_initial_state_json,
    transcode_protobuf_direct_single_pass, transcode_upb_screen_direct,
    transcode_upb_screen_direct_with_options, transcode_upb_screen_direct_with_trust,
};
use super::manifest_js::{
    expr_body_references_event, generate_manifest_js_from_entries, has_top_level_semicolon,
    js_has_bare_identifier, shorten_reserved_params,
};
use super::proto_util::parse_upb_screen_from_bytes;
use super::route_scripts::{
    generate_route_scripts, generate_route_scripts_with_entity_bindings, route_script_stem,
    RouteScripts,
};
use super::row_template::ROW_TEMPLATE_HITS;
use super::text_attributed::attributed_html;
use super::text_runs::run_font_family_css;
use super::transitions::css_timing_function;
use super::values::{format_color_value, format_dimension_value};
use crate::constants::*;
use crate::css::{AtomicStyleRegistry, CompilationMode};
use protobuf::Serialize;

mod actions;
mod agent_tools;
mod attributed;
mod commands;
mod elements;
mod i18n;
mod manifest_js;
mod mcp_apps;
mod native_views;
mod parity;
mod route_scripts;
mod row_templates;
mod security;
mod svg_canvas;
mod text_runs;
mod transitions;

fn dialog_test_command(
    ty: layout_rust_proto::dialog_params::DialogType,
) -> layout_rust_proto::Command {
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::Dialog);
    cmd.dialog_params_mut().set_dialog_type(ty);
    cmd.dialog_params_mut().set_title("Unsaved");
    cmd.dialog_params_mut().set_message("Save?");
    cmd
}

fn set_state_test_command(key: &str, value: &str) -> layout_rust_proto::Command {
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::SetState);
    cmd.set_state_params_mut().set_key(key);
    cmd.set_state_params_mut().value_mut().set_string_value(value);
    cmd
}

fn grpc_server_action_cmd() -> layout_rust_proto::Command {
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::ServerAction);
    let mut p = cmd.server_action_params_mut();
    p.set_url("/api/notes/save");
    p.set_web_transport(layout_rust_proto::ActionTransport::Grpc);
    p.set_grpc_path("/notes.v1.NotesService/Save");
    p.set_endpoint_origin("https://api.example.com");
    p.set_timeout_ms(5000);
    p.set_error_state_key("saveError");
    cmd
}

/// The opening tag `tag` followed by every atomic rule in `css` one of its classes selects:
/// what the element is styled with, inline or by class.
fn element_declarations(tag: &str, css: &str) -> String {
    let classes: Vec<&str> = tag
        .split(" class=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .map(|list| list.split_whitespace().collect())
        .unwrap_or_default();
    let mut out = tag.to_string();
    for line in css.lines() {
        let selector = line.trim_start().split(' ').next().unwrap_or("");
        let name = selector.trim_start_matches('.').split(':').next().unwrap_or("");
        if selector.starts_with('.') && classes.contains(&name) {
            out.push('\n');
            out.push_str(line.trim());
        }
    }
    out
}

/// `(tag, attribute name)` for every start tag in `html`, in document
/// order, tokenised the way a parser would: comments and end tags are
/// skipped, values are double-quoted (the renderer never writes any other
/// form). Panics on an unterminated tag or value, so a breakout that
/// desynchronises the tokenizer fails the test rather than hiding in it.
fn start_tag_attribute_names(html: &str) -> Vec<(String, String)> {
    let b = html.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if html[i..].starts_with("<!--") {
            let end = html[i + 4..].find("-->").expect("unterminated comment");
            i += 4 + end + 3;
            continue;
        }
        if html[i..].starts_with("</") {
            i += html[i..].find('>').expect("unterminated end tag") + 1;
            continue;
        }
        let name_start = i + 1;
        let mut j = name_start;
        while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' && b[j] != b'/' {
            j += 1;
        }
        let tag = html[name_start..j].to_string();
        assert!(!tag.is_empty(), "stray '<' at byte {i}");
        loop {
            while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b'/') {
                j += 1;
            }
            assert!(j < b.len(), "unterminated start tag <{tag}");
            if b[j] == b'>' {
                j += 1;
                break;
            }
            let attr_start = j;
            while j < b.len() && !b[j].is_ascii_whitespace() && !matches!(b[j], b'=' | b'>' | b'/')
            {
                j += 1;
            }
            let attr = html[attr_start..j].to_string();
            assert!(!attr.is_empty(), "empty attribute name in <{tag}> at byte {j}");
            out.push((tag.clone(), attr));
            if j < b.len() && b[j] == b'=' {
                j += 1;
                assert!(j < b.len() && b[j] == b'"', "unquoted attribute value in <{tag}>");
                j += 1;
                let close = html[j..]
                    .find('"')
                    .unwrap_or_else(|| panic!("unterminated attribute value in <{tag}>"));
                j += close + 1;
            }
        }
        i = j;
    }
    out
}

fn compact_route_js(entries: &[(&str, &str)], vars: &[&str], is_trusted: bool) -> String {
    let entries: std::collections::HashMap<String, String> =
        entries.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let vars: std::collections::HashSet<String> = vars.iter().map(|v| v.to_string()).collect();
    generate_route_scripts_with_entity_bindings(&entries, &vars, "", is_trusted, &[], false).page_js
}

/// Renders `p` (inside a root BOX) and returns the artifacts.
fn render_text_node(p: layout_rust_proto::UINode) -> crate::web::CanonicalLayoutArtifacts {
    use layout_rust_proto::{NodeType, UINode, UIScreen};
    let mut screen = UIScreen::new();
    screen.set_screen_id("rich_text_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.children_mut().push(p);
    screen.set_root(root);
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    transcode_upb_screen_direct(
        &screen,
        "/rich_text_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
}

fn ident_expr(name: &str) -> expr_rust_proto::Expr {
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name(name);
    let mut expr = expr_rust_proto::Expr::new();
    expr.set_ident_expr(ident);
    expr
}

fn bind(node: &mut layout_rust_proto::UINode, key: &str, expr: expr_rust_proto::Expr) {
    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key(key);
    binding.set_ast(expr);
    node.state_bindings_mut().push(binding);
}

fn render_with_state(
    node: layout_rust_proto::UINode,
    state: &str,
) -> crate::web::CanonicalLayoutArtifacts {
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("run_bindings");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.children_mut().push(node);
    screen.set_root(root);
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    transcode_upb_screen_direct(
        &screen,
        "/run-bindings",
        "/_aether/styles/aether.css",
        "hash",
        state,
        true,
        &frozen,
    )
    .unwrap()
}

/// Every place in `code` that dispatches on a name: a `custom_type` (or a value read from one)
/// or a type name compared with a string, or an author's class read or stripped as an HTML
/// element. Comment lines are skipped.
fn string_dispatch_findings(code: &str) -> Vec<String> {
    let code: String =
        code.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    const ELEMENTS: &str = "a|abbr|address|article|aside|b|bdi|bdo|blockquote|br|caption|cite|\
        code|col|colgroup|data|datalist|del|details|dfn|dialog|div|em|fieldset|footer|form|h[1-6]|\
        header|hgroup|hr|i|ins|kbd|label|legend|main|mark|meter|nav|optgroup|option|output|p|pre|\
        progress|q|rp|rt|ruby|s|samp|search|section|small|span|strong|sub|summary|sup|table|tbody|\
        td|textarea|tfoot|th|thead|time|tr|u|var|wbr";
    let checks = vec![
        (
            "a custom_type compared with a name".to_string(),
            r#"custom_type\(\)[^;{]*?(==|!=|eq_ignore_ascii_case\()\s*"[^"]*""#.to_string(),
        ),
        (
            "a type name compared as a string".into(),
            r#"\btype_name\s*(==|!=|\.eq_ignore_ascii_case)"#.into(),
        ),
        ("a match on a type-name string".into(), r#"\bmatch\s+type_name\b"#.into()),
        (
            "an author class read as an element".into(),
            format!(r#"\|\s*c\s*\|\s*\*?c(\.as_ref\(\))?\s*==\s*"({ELEMENTS})""#),
        ),
        ("an author class stripped as an element".into(), format!(r#"\*c\s*!=\s*"({ELEMENTS})""#)),
        (
            "an author class matched as an element".into(),
            format!(r#"matches!\(\s*c(\.as_ref\(\))?,\s*"({ELEMENTS})""#),
        ),
    ];
    // A value read from a `custom_type` (`let name = node.custom_type()...`, `let Ok(name) = ...`)
    // must not be compared or matched against a string in the lines that use it.
    let bound =
        regex::Regex::new(r"let\s+(?:Ok\(|Some\()?(\w+)\)?\s*(?::[^=]*)?=\s*[^;]*?custom_type\(\)")
            .unwrap();
    let mut found = Vec::new();
    for c in bound.captures_iter(&code) {
        let start = c.get(0).unwrap().start();
        let scope: String = code[start..].lines().take(12).collect::<Vec<_>>().join("\n");
        let n = regex::escape(&c[1]);
        let compare = regex::Regex::new(&format!(
            r#"\bmatch\s+{n}\b[^{{]*\{{\s*"|\b{n}\s*(==|!=)\s*"|"[^"]*"\s*(==|!=)\s*{n}\b|if\s+let\s+"[^"]*"\s*=\s*{n}\b|\b{n}\s*\.\s*(eq_ignore_ascii_case|starts_with|ends_with|contains)\(\s*""#
        ))
        .unwrap();
        if let Some(m) = compare.find(&scope) {
            let line = code[..start].matches('\n').count() + 1;
            found.push(format!(
                "`{}` (read from custom_type at code line {line}) compared with a name: {}",
                &c[1],
                m.as_str()
            ));
        }
    }
    for (what, pattern) in &checks {
        let re = regex::Regex::new(pattern).unwrap();
        for m in re.find_iter(&code) {
            let line = code[..m.start()].matches('\n').count() + 1;
            found.push(format!("{what} (code line {line}): {}", m.as_str()));
        }
    }
    found
}

/// A built-in is found by its typed `Kind` (from `UINode.type`) and an element by the node's
/// `semantic_tag`. Nothing in the web SSR compares a `custom_type` or an author's class
/// against a component or element name: those strings are data.
#[test]
fn dispatch_and_element_semantics_never_compare_names() {
    // Every source file of the crate (`src/*.rs`; tests live in `src/html/tests.rs`).
    const SOURCES: &[(&str, &str)] = &[
        ("atomic.rs", include_str!("../atomic.rs")),
        ("base62.rs", include_str!("../base62.rs")),
        ("build_version.rs", include_str!("../build_version.rs")),
        ("constants.rs", include_str!("../constants.rs")),
        ("csp.rs", include_str!("../csp.rs")),
        ("css.rs", include_str!("../css.rs")),
        ("diagnostic.rs", include_str!("../diagnostic.rs")),
        ("dictionary.rs", include_str!("../dictionary.rs")),
        ("expr.rs", include_str!("../expr.rs")),
        ("html.rs", include_str!("../html.rs")),
        ("html/actions.rs", include_str!("actions.rs")),
        ("html/attrs.rs", include_str!("attrs.rs")),
        ("html/commands.rs", include_str!("commands.rs")),
        ("html/entry.rs", include_str!("entry.rs")),
        ("html/icon.rs", include_str!("icon.rs")),
        ("html/lfh.rs", include_str!("lfh.rs")),
        ("html/manifest_js.rs", include_str!("manifest_js.rs")),
        ("html/node_style.rs", include_str!("node_style.rs")),
        ("html/prepass.rs", include_str!("prepass.rs")),
        ("html/proto_util.rs", include_str!("proto_util.rs")),
        ("html/repeater_probe.rs", include_str!("repeater_probe.rs")),
        ("html/route_scripts.rs", include_str!("route_scripts.rs")),
        ("html/row_template.rs", include_str!("row_template.rs")),
        ("html/svg.rs", include_str!("svg.rs")),
        ("html/tags.rs", include_str!("tags.rs")),
        ("html/text_attributed.rs", include_str!("text_attributed.rs")),
        ("html/text_rich.rs", include_str!("text_rich.rs")),
        ("html/text_runs.rs", include_str!("text_runs.rs")),
        ("html/transitions.rs", include_str!("transitions.rs")),
        ("html/values.rs", include_str!("values.rs")),
        ("html/visitor.rs", include_str!("visitor.rs")),
        ("html/visitor/components.rs", include_str!("visitor/components.rs")),
        ("html/visitor/components/controls.rs", include_str!("visitor/components/controls.rs")),
        ("html/visitor/components/embed.rs", include_str!("visitor/components/embed.rs")),
        ("html/visitor/components/image.rs", include_str!("visitor/components/image.rs")),
        ("html/visitor/components/input.rs", include_str!("visitor/components/input.rs")),
        ("html/visitor/components/layout.rs", include_str!("visitor/components/layout.rs")),
        ("html/visitor/components/media.rs", include_str!("visitor/components/media.rs")),
        ("html/visitor/components/misc.rs", include_str!("visitor/components/misc.rs")),
        ("html/visitor/components/overlay.rs", include_str!("visitor/components/overlay.rs")),
        ("html/visitor/components/routing.rs", include_str!("visitor/components/routing.rs")),
        ("html/visitor/components/svg.rs", include_str!("visitor/components/svg.rs")),
        ("html/visitor/components/text.rs", include_str!("visitor/components/text.rs")),
        ("html/visitor/containers.rs", include_str!("visitor/containers.rs")),
        ("html/visitor/frame.rs", include_str!("visitor/frame.rs")),
        ("html/visitor/harvest.rs", include_str!("visitor/harvest.rs")),
        ("html/visitor/helpers.rs", include_str!("visitor/helpers.rs")),
        ("html/visitor/repeater.rs", include_str!("visitor/repeater.rs")),
        ("image_metadata.rs", include_str!("../image_metadata.rs")),
        ("js.rs", include_str!("../js.rs")),
        ("lazy_scroll.rs", include_str!("../lazy_scroll.rs")),
        ("lib.rs", include_str!("../lib.rs")),
        ("main.rs", include_str!("../main.rs")),
        ("manifest_lift.rs", include_str!("../manifest_lift.rs")),
        ("native_views.rs", include_str!("../native_views.rs")),
        ("route.rs", include_str!("../route.rs")),
        ("web.rs", include_str!("../web.rs")),
    ];
    let mut found = Vec::new();
    for (file, src) in SOURCES {
        // Production code only: a file's in-line test module is left out.
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        found.extend(string_dispatch_findings(prod).into_iter().map(|f| format!("{file}: {f}")));
    }
    assert!(found.is_empty(), "string dispatch in the web SSR:\n{}", found.join("\n"));
}

/// The guard above catches the shapes this crate used to dispatch with.
#[test]
fn string_dispatch_guard_catches_the_retired_shapes() {
    for snippet in [
        r#"if node.custom_type() == "Screen" { }"#,
        r#"let Ok(name) = node.custom_type().to_str() else { return Kind::Box; };
           return match name { "Screen" => Kind::Screen, _ => Kind::Named(name) };"#,
        r#"let ct = child.custom_type().to_str().unwrap_or("");
           if ct.eq_ignore_ascii_case("ScrollView") { }"#,
        r#"let type_name = x; if type_name == "Each" { }"#,
        r#"let is_th = classes.iter().any(|c| c == "th");"#,
    ] {
        assert!(!string_dispatch_findings(snippet).is_empty(), "not caught:\n{snippet}");
    }
    for allowed in [
        r#"let name = node.custom_type().to_str().unwrap_or(""); registry.get(name);"#,
        r#"if !node.custom_type().is_empty() { }"#,
        r#"node.set_custom_type("Lottie");"#,
    ] {
        assert!(string_dispatch_findings(allowed).is_empty(), "false positive:\n{allowed}");
    }
}

/// An author's class is only a class: it neither picks the element nor is removed from the
/// output, on any kind of node. The element comes from `semantic_tag`.
#[test]
fn author_classes_named_like_elements_stay_classes() {
    use layout_rust_proto::{NodeType, SemanticTag, UINode};
    let render = |node: UINode| render_text_node(node).shell_root_html;

    for (ty, plain_tag) in
        [(NodeType::Text, "span"), (NodeType::Box, "div"), (NodeType::Stack, "div")]
    {
        for class in ["table", "td", "label", "form", "p", "strong", "main", "details", "dialog"] {
            let mut n = UINode::new();
            n.set_id("author_node");
            n.set_type(ty);
            n.class_selectors_mut().push(class);
            n.set_text_value("x");
            let html = render(n);
            let at = html.find("id=\"author_node\"").expect("the node renders its id");
            let tag_start = html[..at].rfind('<').unwrap();
            let element = &html[tag_start..tag_start + html[tag_start..].find('>').unwrap()];
            assert!(
                element.starts_with(&format!("<{plain_tag} ")),
                "{ty:?} with class `{class}` must stay a <{plain_tag}>:\n{html}"
            );
            let classes = element
                .split("class=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or("");
            assert!(
                classes.split_whitespace().any(|c| c == class),
                "{ty:?} must keep the author's class `{class}`:\n{element}"
            );
        }
    }

    // The semantic tag still picks the element.
    let mut cell = UINode::new();
    cell.set_id("author_node");
    cell.set_type(NodeType::Text);
    cell.set_semantic_tag(SemanticTag::Td);
    cell.set_text_value("x");
    assert!(render(cell).contains("<td "));
}

/// Each built-in renders from its typed `NodeType` alone, with no `custom_type`.
#[test]
fn typed_built_ins_render_without_a_name() {
    use layout_rust_proto::{NodeType, UINode};
    let cases = [
        (NodeType::Audio, "<audio"),
        (NodeType::Icon, "ae-icon"),
        (NodeType::SegmentedControl, CLASS_SEGMENT),
        (NodeType::AppBar, "<div id=\"built_in_node\""),
        (NodeType::DialogActions, "<div id=\"built_in_node\""),
        (NodeType::LazyView, CLASS_LAZY_VIEW),
        (NodeType::ErrorBoundary, CLASS_ERROR_BOUNDARY),
        (NodeType::Screen, "built_in_child"),
    ];
    for (ty, marker) in cases {
        let mut n = UINode::new();
        n.set_id("built_in_node");
        n.set_type(ty);
        n.set_url("https://example.com/media.mp3");
        let mut child = UINode::new();
        child.set_id("built_in_child");
        child.set_type(NodeType::Text);
        child.set_text_value("child");
        n.children_mut().push(child);
        let html = render_text_node(n).shell_root_html;
        assert!(html.contains(marker), "{ty:?} must render `{marker}`:\n{html}");
    }
}

/// The transcoder is single-pass: rendering a page without repeaters (whose
/// row templates render a row twice) visits every node exactly once.
#[test]
fn render_visits_each_node_once() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};
    let leaf = |id: &str, ty: NodeType| {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n.set_text_value("x");
        n
    };
    let mut inner = leaf("box", NodeType::Box);
    inner.children_mut().push(leaf("btn", NodeType::Button));
    inner.children_mut().push(leaf("txt", NodeType::Text));
    let mut root = leaf("root", NodeType::Stack);
    root.children_mut().push(leaf("title", NodeType::Text));
    root.children_mut().push(inner);
    root.children_mut().push(leaf("img", NodeType::Image));
    let mut screen = UIScreen::new();
    screen.set_root(root);
    let pb_bytes = screen.serialize().unwrap();
    let frozen = AtomicStyleRegistry::new(CompilationMode::Production).freeze();
    super::visitor::VISITS.with(|v| v.set(0));
    transcode_protobuf_direct_single_pass(&pb_bytes, "/visits", "/s.css", "h", "{}", true, &frozen)
        .unwrap();
    let visits = super::visitor::VISITS.with(|v| v.get());
    let (nodes, _) = super::prepass::compute_upb_screen_node_metrics(&screen.as_view());
    assert_eq!(visits, nodes as usize);
}
#[test]
fn screen_channels_emit_resolved_and_templated_attributes_and_sse_plugin() {
    use layout_rust_proto::{LiteralValue, NodeType, UINode, UIScreen};
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    let mut txt = UINode::new();
    txt.set_id("txt");
    txt.set_type(NodeType::Text);
    txt.set_text_value("hello");
    root.children_mut().push(txt);

    let mut screen = UIScreen::new();
    screen.set_root(root);
    screen.channels_mut().push("a2ui/${sessionId}");
    screen.channels_mut().push("global");
    let mut sv = LiteralValue::new();
    sv.set_string_value("sess-42");
    screen.initial_state_mut().insert("sessionId", sv);

    let pb_bytes = screen.serialize().unwrap();
    let frozen = AtomicStyleRegistry::new(CompilationMode::Production).freeze();
    let initial_state = extract_upb_screen_initial_state_json(&screen);
    let rendered = transcode_protobuf_direct_single_pass(
        &pb_bytes,
        "/channels",
        "/s.css",
        "h",
        &initial_state,
        true,
        &frozen,
    )
    .unwrap();
    assert!(
        rendered.shell_root_html.contains("ae-channels=\"a2ui/sess-42,global\""),
        "expected interpolated ae-channels in root html:\n{}",
        rendered.shell_root_html
    );
    assert!(
        rendered.shell_root_html.contains("data-ae-channels=\"a2ui/${sessionId},global\""),
        "expected raw template data-ae-channels in root html:\n{}",
        rendered.shell_root_html
    );
    assert!(
        rendered.required_plugins.contains("sse"),
        "expected sse plugin to be required when screen has channels"
    );
}

#[test]
fn transcode_tree_patches_renders_insert_update_remove_and_manifest() {
    use layout_rust_proto::{
        Action, BindingField, Command, CommandType, InsertNode, NodeType, RemoveNode,
        SetStateParams, StateBinding, TreePatch, TreePatches, UINode, UpdateNode,
    };

    let mut patches = TreePatches::new();

    // 1. Insert a button with an action and a child Text node with reactive binding
    let mut btn = UINode::new();
    btn.set_id("patched_btn");
    btn.set_type(NodeType::Button);
    let mut btn_label = UINode::new();
    btn_label.set_id("patched_btn_label");
    btn_label.set_type(NodeType::Text);
    let mut bind = StateBinding::new();
    bind.set_field(BindingField::Value);
    let mut expr = expr_rust_proto::Expr::new();
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name("label");
    expr.set_ident_expr(ident);
    bind.set_ast(expr);
    btn_label.state_bindings_mut().push(bind);
    btn.children_mut().push(btn_label);

    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    let mut ss = SetStateParams::new();
    ss.set_key("clicked");
    let mut val = expr_rust_proto::Expr::new();
    let mut c = expr_rust_proto::Constant::new();
    c.set_bool_value(true);
    val.set_const_expr(c);
    ss.set_value_expr(val);
    cmd.set_set_state_params(ss);
    let mut act = Action::new();
    act.set_trigger("onClick");
    act.commands_mut().push(cmd);
    btn.actions_mut().push(act);

    let mut ins = InsertNode::new();
    ins.set_parent_id("cards_stack");
    ins.set_index(1);
    ins.set_node(btn);
    let mut p_insert = TreePatch::new();
    p_insert.set_insert(ins);
    patches.patches_mut().push(p_insert);

    // 2. Update a container with replace_children = false (children in proto must be stripped)
    let mut box_node = UINode::new();
    box_node.set_id("card_1");
    box_node.set_type(NodeType::Box);
    let mut ignored_child = UINode::new();
    ignored_child.set_id("ignored_child");
    ignored_child.set_type(NodeType::Text);
    ignored_child.set_text_value("MUST_NOT_APPEAR");
    box_node.children_mut().push(ignored_child);

    let mut upd = UpdateNode::new();
    upd.set_node_id("card_1");
    upd.set_node(box_node);
    upd.set_replace_children(false);
    let mut p_update = TreePatch::new();
    p_update.set_update(upd);
    patches.patches_mut().push(p_update);

    // 3. Remove a node
    let mut rem = RemoveNode::new();
    rem.set_node_id("old_banner");
    let mut p_remove = TreePatch::new();
    p_remove.set_remove(rem);
    patches.patches_mut().push(p_remove);

    let frozen = AtomicStyleRegistry::new(CompilationMode::Development).freeze();
    let bundle = super::entry::transcode_tree_patches(
        &patches,
        "/restaurants",
        r#"{"label":"Book Table"}"#,
        true,
        &frozen,
        false,
    )
    .expect("transcode_tree_patches should succeed");

    assert_eq!(bundle.patches.len(), 3);
    assert_eq!(bundle.patches[0].op, "insert");
    assert_eq!(bundle.patches[0].target_id, "cards_stack");
    assert_eq!(bundle.patches[0].index, Some(1));
    let ins_html = bundle.patches[0].html.as_deref().unwrap();
    assert!(ins_html.contains("id=\"patched_btn\""), "expected button id: {ins_html}");
    assert!(ins_html.contains("Book Table"), "expected evaluated label: {ins_html}");
    assert!(
        ins_html.contains("<!--ae-s:patched_btn_label:label-->"),
        "expected state slot comment: {ins_html}"
    );

    assert_eq!(bundle.patches[1].op, "update");
    assert_eq!(bundle.patches[1].target_id, "card_1");
    assert!(!bundle.patches[1].replace_children);
    let upd_html = bundle.patches[1].html.as_deref().unwrap();
    assert!(upd_html.contains("id=\"card_1\""), "expected card_1 id: {upd_html}");
    assert!(
        !upd_html.contains("MUST_NOT_APPEAR"),
        "replace_children=false must not render node.children: {upd_html}"
    );

    assert_eq!(bundle.patches[2].op, "remove");
    assert_eq!(bundle.patches[2].target_id, "old_banner");
    assert!(bundle.patches[2].html.is_none());

    let script_url = bundle.script_url.as_deref().expect("expected route script URL");
    assert!(
        script_url.starts_with("/_aether/scripts/routes/_patches/restaurants.")
            && script_url.endsWith_or_contains_js(),
        "unexpected script_url: {script_url}"
    );
    assert!(
        bundle.route_scripts.page_js.contains("Object.assign(window.__ae_expr_manifest"),
        "expected manifest merge in page_js: {}",
        bundle.route_scripts.page_js
    );
}

trait StrTestExt {
    fn endsWith_or_contains_js(&self) -> bool;
}

impl StrTestExt for str {
    fn endsWith_or_contains_js(&self) -> bool {
        self.ends_with(".js")
    }
}
