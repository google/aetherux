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

//! Hostile strings in every sink, and CSS that must not be emitted.

use super::*;

#[test]
fn test_white_space_nowrap_and_flex_containers_do_not_emit_webkit_box_clamp() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    // 1. Inline-flex label container with whiteSpace: nowrap (which sets max_lines = 1 in
    //    style_kv)
    let mut label_node = UINode::new();
    label_node.set_id("label_autofit");
    label_node.set_type(NodeType::Text);
    label_node.layout_style_mut().set_display(layout_rust_proto::CssDisplay::InlineFlex);
    label_node
        .layout_style_mut()
        .text_style_mut()
        .set_white_space(layout_rust_proto::CssWhiteSpace::Nowrap);
    label_node.layout_style_mut().text_style_mut().set_max_lines(1);
    let mut child = UINode::new();
    child.set_id("chk");
    child.set_type(NodeType::Checkbox);
    label_node.children_mut().push(child);
    root.children_mut().push(label_node);

    // 2. Leaf text node with explicit max_lines = 2 (multi-line clamp)
    let mut clamp_node = UINode::new();
    clamp_node.set_id("clamp_two");
    clamp_node.set_type(NodeType::Text);
    clamp_node.layout_style_mut().text_style_mut().set_max_lines(2);
    root.children_mut().push(clamp_node);

    let mut screen = UIScreen::new();
    screen.set_root(root);
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let art = transcode_upb_screen_direct(
        &screen,
        "/test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    let opening_tag = |id: &str| -> String {
        let needle = format!("id=\"{}\"", id);
        let id_at =
            html.find(&needle).unwrap_or_else(|| panic!("missing element {}: {}", id, html));
        let start = html[..id_at].rfind('<').unwrap();
        let end = id_at + html[id_at..].find('>').unwrap();
        html[start..=end].to_string()
    };

    let label_tag = element_declarations(&opening_tag("label_autofit"), &art.inlined_css);
    assert!(
        label_tag.contains("display: inline-flex"),
        "label container must preserve display: inline-flex: {}",
        label_tag
    );
    assert!(
        label_tag.contains("white-space: nowrap"),
        "label container must preserve white-space: nowrap: {}",
        label_tag
    );
    assert!(
        !label_tag.contains("-webkit-box") && !label_tag.contains("-webkit-line-clamp"),
        "label container with white-space: nowrap must not emit -webkit-box clamp: {}",
        label_tag
    );

    let clamp_tag = element_declarations(&opening_tag("clamp_two"), &art.inlined_css);
    assert!(
        clamp_tag.contains("display: -webkit-box") && clamp_tag.contains("-webkit-line-clamp: 2"),
        "leaf text node with explicit max_lines=2 must emit -webkit-line-clamp: {}",
        clamp_tag
    );
}

/// Every string the request controls, and every layout string that used to
/// be written raw, pushed through one render with a hostile value: the
/// output must contain no unescaped attribute quote, no handler attribute,
/// no executable URL scheme, no `<script`, and every comment must close
/// exactly where the renderer closed it. Table-driven rather than
/// property-based on purpose: no extra crate, and each vector documents
/// the sink it targets.
#[test]
fn hostile_strings_cannot_break_out_of_any_sink() {
    use expr_rust_proto::{expr::Ident as ProtoIdent, Expr as ProtoExpr};

    const BREAKOUT: &str = "\" onmouseover=\"alert(1)\" x=\"";
    const JS_URL: &str = "javascript:alert(1)";
    const STYLE_OBJ: &str =
            "{\"color: red; background\": \"url(x)\", \"color\": \"blue\\\" onmouseover=\\\"alert(1)\", \"x}\": \"1\"}";
    // Request state: what a client can put in `state_json`.
    let state_json = serde_json::json!({
        "h": BREAKOUT,
        "url": JS_URL,
        "img": "data:text/html,<script>alert(1)</script>",
        "styleobj": STYLE_OBJ,
        "srcdoc": "<script>alert(1)</script>",
    })
    .to_string();

    let ident = |name: &str| {
        let mut e = ProtoExpr::new();
        let mut id = ProtoIdent::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };
    let bind = |node: &mut layout_rust_proto::UINode, key: &str, name: &str| {
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key(key);
        b.set_ast(ident(name));
        node.state_bindings_mut().push(b);
    };
    let literal = |s: &str| {
        let mut lv = layout_rust_proto::LiteralValue::new();
        lv.set_string_value(s);
        lv
    };
    let node = |id: &str, ty: layout_rust_proto::NodeType| {
        let mut n = layout_rust_proto::UINode::new();
        n.set_id(id);
        n.set_type(ty);
        n
    };

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("hostile");
    let mut root = node("root", layout_rust_proto::NodeType::Box);

    // style sinks fed from state
    let mut styled = node("styled", layout_rust_proto::NodeType::Box);
    bind(&mut styled, "color", "state.h");
    bind(&mut styled, "backgroundColor", "state.h");
    bind(&mut styled, "width", "state.h");
    bind(&mut styled, "style", "state.styleobj");
    root.children_mut().push(styled);

    // text slot + text-node link from state
    let mut text = node("text", layout_rust_proto::NodeType::Text);
    bind(&mut text, "text", "state.h");
    root.children_mut().push(text);
    let mut text_link = node("text_link", layout_rust_proto::NodeType::Text);
    text_link.set_semantic_tag(layout_rust_proto::SemanticTag::A);
    text_link.set_text_value("link");
    bind(&mut text_link, "href", "state.url");
    root.children_mut().push(text_link);

    // container link from state, and one from a literal passthrough
    let mut box_link = node("box_link", layout_rust_proto::NodeType::Box);
    bind(&mut box_link, "href", "state.url");
    root.children_mut().push(box_link);
    let mut box_link2 = node("box_link2", layout_rust_proto::NodeType::Box);
    box_link2.html_passthrough_mut().insert("href", literal("JavaScript:alert(1)"));
    root.children_mut().push(box_link2);

    // image / video / audio / iframe sources
    let mut img = node("img", layout_rust_proto::NodeType::Image);
    bind(&mut img, "src", "state.img");
    bind(&mut img, "alt", "state.h");
    img.set_image_full_res_url(JS_URL);
    img.set_image_placeholder("data:text/html,<script>alert(1)</script>");
    root.children_mut().push(img);
    let mut video = node("video", layout_rust_proto::NodeType::Video);
    video.set_media_src(JS_URL);
    video.set_media_poster(JS_URL);
    video.set_media_object_fit("cover; background: url(x)");
    root.children_mut().push(video);
    let mut audio = node("audio", layout_rust_proto::NodeType::Audio);
    audio.set_url(JS_URL);
    root.children_mut().push(audio);
    let mut frame = node("frame", layout_rust_proto::NodeType::Html);
    bind(&mut frame, "src", "state.url");
    root.children_mut().push(frame);
    let mut frame2 = node("frame2", layout_rust_proto::NodeType::Html);
    bind(&mut frame2, "html_source", "state.srcdoc");
    root.children_mut().push(frame2);

    // navigation target and form targets
    let mut nav = node("nav", layout_rust_proto::NodeType::Button);
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::Navigate);
    cmd.navigate_params_mut().set_screen_id(JS_URL);
    act.commands_mut().push(cmd);
    nav.actions_mut().push(act);
    root.children_mut().push(nav);
    let mut form = node("form", layout_rust_proto::NodeType::Box);
    form.set_semantic_tag(layout_rust_proto::SemanticTag::Form);
    form.html_passthrough_mut().insert("action", literal(JS_URL));
    root.children_mut().push(form);
    let mut submit = node("submit", layout_rust_proto::NodeType::Button);
    submit.html_passthrough_mut().insert("formaction", literal(JS_URL));
    root.children_mut().push(submit);

    // layout strings that used to be written raw: ids, attribute names,
    // drawer direction, SVG attributes, comment payloads
    let mut odd_id = node("odd\" onload=\"alert(1)", layout_rust_proto::NodeType::Box);
    odd_id.data_attributes_mut().insert("x\" onload=\"alert(1)", "v");
    odd_id.data_attributes_mut().insert("ok", "v\" onload=\"alert(1)");
    odd_id.html_passthrough_mut().insert("data-y\" onload=\"alert(1)", literal("v"));
    odd_id.html_passthrough_mut().insert("ae-z onload=alert(1)", literal("v"));
    root.children_mut().push(odd_id);
    let mut drawer = node("drawer", layout_rust_proto::NodeType::Drawer);
    drawer.set_drawer_direction("left\" onmouseover=\"alert(1)");
    root.children_mut().push(drawer);
    let mut svg = node("svg", layout_rust_proto::NodeType::Svg);
    svg.svg_element_mut().set_type(layout_rust_proto::SvgElementType::Svg);
    svg.svg_element_mut().custom_attributes_mut().insert("onload", literal("alert(1)"));
    svg.svg_element_mut().custom_attributes_mut().insert("href", literal(JS_URL));
    svg.svg_element_mut().custom_attributes_mut().insert("xlink:href", literal(JS_URL));
    svg.svg_element_mut().custom_attributes_mut().insert("data-ok", literal(BREAKOUT));
    root.children_mut().push(svg);
    let mut commented = node("commented", layout_rust_proto::NodeType::Text);
    bind(&mut commented, "text", "state.a-->b");
    root.children_mut().push(commented);

    screen.set_root(root);
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/hostile",
        "/_aether/styles/aether.css",
        "hash",
        &state_json,
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    // 1. No attribute breakout: the hostile quote is always entity-encoded, so tokenising every
    //    start tag finds only names the renderer meant to write, and never an event handler.
    assert!(!html.contains("\" onmouseover="), "raw breakout survived:\n{html}");
    assert!(!html.contains("\" onload="), "raw breakout survived:\n{html}");
    let attrs = start_tag_attribute_names(html);
    assert!(attrs.len() > 40, "tokenizer saw too few attributes ({}):\n{html}", attrs.len());
    for (tag, name) in &attrs {
        assert!(
            crate::is_safe_attr_name(name),
            "attribute {name:?} on <{tag}> is not a safe name:\n{html}"
        );
    }
    for hostile in ["x}", "onload", "onmouseover", "onerror", "onclick", "alert(1)"] {
        assert!(
            !attrs.iter().any(|(_, n)| n == hostile),
            "hostile attribute {hostile:?} emitted:\n{html}"
        );
    }
    assert!(html.contains("id=\"odd&quot; onload=&quot;alert(1)\""), "id must be escaped:\n{html}");
    assert!(
        html.contains("color: &quot; onmouseover=&quot;alert(1)&quot; x=&quot;"),
        "style values must be escaped:\n{html}"
    );
    assert!(
        html.contains("&quot; onmouseover=&quot;alert(1)&quot; x=&quot;<!--/ae-s:text-->"),
        "text must be escaped:\n{html}"
    );

    // 2. No executable URL: every URL sink substitutes URL_INVALID.
    assert!(!html.contains("javascript:"), "javascript: URL survived:\n{html}");
    assert!(!html.contains("JavaScript:"), "JavaScript: URL survived:\n{html}");
    assert!(!html.contains("data:text/html"), "data:text/html URL survived:\n{html}");
    let substitutions = html.matches(crate::URL_INVALID).count();
    assert!(
        substitutions >= 14,
        "expected every URL sink to substitute (found {substitutions}):\n{html}"
    );
    assert!(
        html.contains(&format!(" {}=\"{}\"", ATTR_TO, crate::URL_INVALID)),
        "ae-to must be sanitised:\n{html}"
    );
    assert!(
        html.contains(&format!(" href=\"{}\"", crate::URL_INVALID)),
        "href must be sanitised:\n{html}"
    );
    assert!(
        html.contains(&format!(" src=\"{}\"", crate::URL_INVALID)),
        "src must be sanitised:\n{html}"
    );
    assert!(
        html.contains(&format!(" action=\"{}\"", crate::URL_INVALID)),
        "action must be sanitised:\n{html}"
    );
    assert!(
        html.contains(&format!(" formaction=\"{}\"", crate::URL_INVALID)),
        "formaction must be sanitised:\n{html}"
    );
    assert!(
        html.contains(&format!(" xlink:href=\"{}\"", crate::URL_INVALID)),
        "xlink:href must be sanitised:\n{html}"
    );

    // 3. Attribute names are syntax: hostile names are dropped, safe ones kept.
    assert!(
        html.contains(" data-ok=\"v&quot; onload=&quot;alert(1)\""),
        "safe data attribute must survive:\n{html}"
    );
    assert!(!html.contains("data-x\""), "hostile data attribute name must be dropped:\n{html}");
    assert!(!html.contains("data-y\""), "hostile passthrough name must be dropped:\n{html}");
    assert!(!html.contains("ae-z"), "hostile ae- name must be dropped:\n{html}");
    assert!(
        html.contains(" data-ok=\"&quot; onmouseover=&quot;alert(1)&quot; x=&quot;\""),
        "SVG value must be escaped:\n{html}"
    );

    // 4. Enumerated proto strings fall back to their defaults.
    assert!(html.contains("ae-drawer-left"), "drawer direction must fall back:\n{html}");
    assert!(
        !html.contains("ae-drawer-left&quot;"),
        "drawer direction must not be written raw:\n{html}"
    );
    let css = &art.inlined_css;
    assert!(css.contains("object-fit: cover;"), "object-fit must fall back:\n{css}");
    assert!(!html.contains("background: url(x)"), "object-fit injection survived:\n{html}");
    assert!(!css.contains("background: url(x)"), "object-fit injection survived:\n{css}");

    // 5. State style objects: hostile property names dropped, values escaped.
    assert!(!html.contains("color: red; background"), "hostile style key survived:\n{html}");
    assert!(!html.contains("x}: 1"), "hostile style key survived:\n{html}");
    assert!(
        html.contains("color: blue&quot; onmouseover=&quot;alert(1)"),
        "style object value must be escaped:\n{html}"
    );

    // 6. Comments close where the renderer closed them.
    assert_eq!(
        html.matches("<!--").count(),
        html.matches("-->").count(),
        "unbalanced comments:\n{html}"
    );
    assert!(!html.contains("--!>"), "alternate comment terminator emitted:\n{html}");
    assert!(
        html.contains("<!--ae-s:commented:a-_>b-->"),
        "comment payload must be neutralised:\n{html}"
    );

    // 7. Nothing executable anywhere in the shell.
    assert!(!html.contains("<script"), "script element in shell:\n{html}");
    // The iframe's document is attribute-escaped, never live markup.
    assert!(
        html.contains("srcdoc=\"&lt;script&gt;alert(1)&lt;/script&gt;\""),
        "srcdoc must be escaped:\n{html}"
    );
}

#[test]
fn untrusted_screen_drops_companion_script_urls() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    let mut screen = UIScreen::new();
    screen.set_root(root);
    screen.script_urls_mut().push("/_aether/scripts/routes/trusted.js");
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);

    let untrusted = transcode_upb_screen_direct_with_trust(
        &screen,
        "/guest/view",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        false,
        &frozen,
        false,
    )
    .unwrap();
    assert!(untrusted.script_urls.is_none(), "{:?}", untrusted.script_urls);

    let trusted = transcode_upb_screen_direct_with_trust(
        &screen,
        "/admin/view",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        false,
        &frozen,
        true,
    )
    .unwrap();
    assert_eq!(
        trusted.script_urls.as_deref(),
        Some(&["/_aether/scripts/routes/trusted.js".to_string()][..])
    );
}

#[test]
fn css_passthrough_escapes_style_breakout() {
    use layout_rust_proto::{NodeType, UINode, UIScreen};
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    let mut screen = UIScreen::new();
    screen.set_root(root);
    screen.set_css_passthrough(
        ".a{color:red}</style><script src=\"/_aether/scripts/routes/trusted.js\"></script></STYLE>",
    );
    let frozen = crate::FrozenAtomicRegistry::new(crate::css::CompilationMode::Development);
    let art = transcode_upb_screen_direct(
        &screen,
        "/guest/pwn",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        false,
        &frozen,
    )
    .unwrap();
    assert!(!art.inlined_css.contains("</style>"), "{}", art.inlined_css);
    assert!(!art.inlined_css.contains("</STYLE>"), "{}", art.inlined_css);
    assert!(art.inlined_css.contains(r"<\/style><script"), "{}", art.inlined_css);
}
