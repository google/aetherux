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

//! Element lowering: HTML elements, embeds, links, lists, media, tables, widgets.

use super::*;

#[test]
fn test_extension_css_and_docs_detection() {
    let frozen = crate::css::FrozenAtomicRegistry::new(CompilationMode::Development);

    // 1. Plain Screen - No camera, no lightbox, no docs
    let mut plain_screen = layout_rust_proto::UIScreen::new();
    plain_screen.set_screen_id("plain");
    plain_screen.set_title("Plain Screen");
    let mut plain_root = layout_rust_proto::UINode::new();
    plain_root.set_id("root");
    plain_root.set_type(layout_rust_proto::NodeType::Box);
    let mut txt = layout_rust_proto::UINode::new();
    txt.set_id("txt");
    txt.set_type(layout_rust_proto::NodeType::Text);
    txt.set_text_value("Hello World");
    plain_root.children_mut().push(txt);
    plain_screen.set_root(plain_root);

    let plain_art = transcode_upb_screen_direct(
        &plain_screen,
        "/plain",
        "/_aether/styles/aether.12345678.css",
        "12345678",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert!(plain_art.inlined_css.is_empty());
    assert_eq!(plain_art.route_style_urls, Vec::<String>::new());

    // 2. Camera Screen - Action calling Aether.camera.scanQrCode()
    let mut camera_screen = layout_rust_proto::UIScreen::new();
    camera_screen.set_screen_id("camera_page");
    camera_screen.set_title("Camera Page");
    let mut camera_root = layout_rust_proto::UINode::new();
    camera_root.set_id("root");
    camera_root.set_type(layout_rust_proto::NodeType::Box);
    let mut btn = layout_rust_proto::UINode::new();
    btn.set_id("btn");
    btn.set_type(layout_rust_proto::NodeType::Button);
    btn.set_text_value("Scan QR");
    let mut act = layout_rust_proto::Action::new();
    act.set_trigger("onTap");
    act.set_script_payload("Aether.camera.scanQrCode((res) => { setState({ qr: res }); })");
    btn.actions_mut().push(act);
    camera_root.children_mut().push(btn);
    camera_screen.set_root(camera_root);

    let camera_art = transcode_upb_screen_direct(
        &camera_screen,
        "/camera",
        "/_aether/styles/aether.12345678.css",
        "12345678",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert!(camera_art.inlined_css.is_empty());
    assert_eq!(camera_art.route_style_urls, vec!["/_aether/styles/aether-camera.css".to_string()]);

    // 3. Lightbox Screen - Image with zoomable
    let mut lightbox_screen = layout_rust_proto::UIScreen::new();
    lightbox_screen.set_screen_id("lightbox_page");
    lightbox_screen.set_title("Lightbox Page");
    let mut lightbox_root = layout_rust_proto::UINode::new();
    lightbox_root.set_id("root");
    lightbox_root.set_type(layout_rust_proto::NodeType::Box);
    let mut img = layout_rust_proto::UINode::new();
    img.set_id("img");
    img.set_type(layout_rust_proto::NodeType::Image);
    img.set_url("thumb.jpg");
    img.set_image_zoomable(true);
    lightbox_root.children_mut().push(img);
    lightbox_screen.set_root(lightbox_root);

    let lightbox_art = transcode_upb_screen_direct(
        &lightbox_screen,
        "/gallery",
        "/_aether/styles/aether.12345678.css",
        "12345678",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert!(lightbox_art.inlined_css.is_empty());
    assert_eq!(
        lightbox_art.route_style_urls,
        vec!["/_aether/styles/aether-lightbox.css".to_string()]
    );
}

#[test]
fn test_lazy_view_lowering_with_style_and_no_min_height_attr() {
    let mut registry =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let cls_min_height = registry.register_rule("min-height", "140px", None, true);
    let frozen = registry.freeze();

    let mut lazy_screen = layout_rust_proto::UIScreen::new();
    lazy_screen.set_screen_id("feed_page");
    lazy_screen.set_title("Feed");
    let mut lazy_container = layout_rust_proto::UINode::new();
    lazy_container.set_id("lazy_container");
    lazy_container.set_type(layout_rust_proto::NodeType::LazyView);
    lazy_container.class_selectors_mut().push(&cls_min_height);
    lazy_container.set_url("lazy_feed_item");
    let mut placeholder_box = layout_rust_proto::UINode::new();
    placeholder_box.set_id("placeholder_box");
    placeholder_box.set_type(layout_rust_proto::NodeType::Box);
    lazy_container.children_mut().push(placeholder_box);
    lazy_screen.set_root(lazy_container);

    let art = transcode_upb_screen_direct(
        &lazy_screen,
        "/feed",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains(&format!("class=\"{} ", CLASS_LAZY_VIEW)),
        "Must contain {} class",
        CLASS_LAZY_VIEW
    );
    assert!(art.shell_root_html.contains(&cls_min_height), "Must contain atomic min-height class");
    assert!(
        art.shell_root_html.contains(&format!("{}=\"lazy_feed_item\"", ATTR_LAZY)),
        "Must contain {} target URL",
        ATTR_LAZY
    );
    assert!(
        !art.shell_root_html.contains("style=\"min-height: 140px"),
        "Must NOT inject hardcoded inline min-height"
    );
    // Lazy by default: no `loading` attribute.
    assert!(!art.shell_root_html.contains("loading=\""), "{}", art.shell_root_html);
}

#[test]
fn test_eager_lazy_view_is_marked_for_the_runtime() {
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("feed_page");
    let mut lazy = layout_rust_proto::UINode::new();
    lazy.set_id("eager_lazy");
    lazy.set_type(layout_rust_proto::NodeType::LazyView);
    lazy.set_url("lazy_feed_item");
    lazy.set_loading_strategy(layout_rust_proto::LoadingStrategy::Eager);
    screen.set_root(lazy);
    let art = transcode_upb_screen_direct(
        &screen,
        "/feed",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert!(
        art.shell_root_html
            .contains(&format!("{}=\"lazy_feed_item\" loading=\"eager\">", ATTR_LAZY)),
        "{}",
        art.shell_root_html
    );
}

#[test]
fn test_web_ssr_phase1_and_phase2_elements() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("semantic_page");
    screen.set_title("Semantic Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut h1 = layout_rust_proto::UINode::new();
    h1.set_id("h1");
    h1.set_type(layout_rust_proto::NodeType::Text);
    h1.set_text_value("Heading 1");
    h1.set_a11y_heading_level(1);
    root.children_mut().push(h1);

    let mut h3 = layout_rust_proto::UINode::new();
    h3.set_id("h3");
    h3.set_type(layout_rust_proto::NodeType::Text);
    h3.set_text_value("Heading 3");
    h3.set_a11y_heading_level(3);
    root.children_mut().push(h3);

    let mut p = layout_rust_proto::UINode::new();
    p.set_id("p");
    p.set_type(layout_rust_proto::NodeType::Text);
    p.set_text_value("Paragraph text");
    p.set_semantic_tag(layout_rust_proto::SemanticTag::P);
    root.children_mut().push(p);

    let mut code = layout_rust_proto::UINode::new();
    code.set_id("code");
    code.set_type(layout_rust_proto::NodeType::Text);
    code.set_text_value("const x = 1;");
    code.set_semantic_tag(layout_rust_proto::SemanticTag::Code);
    root.children_mut().push(code);

    let mut br = layout_rust_proto::UINode::new();
    br.set_id("br");
    br.set_type(layout_rust_proto::NodeType::Text);
    br.set_semantic_tag(layout_rust_proto::SemanticTag::Br);
    root.children_mut().push(br);

    let mut bq = layout_rust_proto::UINode::new();
    bq.set_id("bq");
    bq.set_type(layout_rust_proto::NodeType::Box);
    bq.set_semantic_tag(layout_rust_proto::SemanticTag::Blockquote);
    let mut bq_text = layout_rust_proto::UINode::new();
    bq_text.set_id("bq_text");
    bq_text.set_type(layout_rust_proto::NodeType::Text);
    bq_text.set_text_value("Quote");
    bq.children_mut().push(bq_text);
    root.children_mut().push(bq);

    let mut hr = layout_rust_proto::UINode::new();
    hr.set_id("hr");
    hr.set_type(layout_rust_proto::NodeType::Box);
    hr.set_semantic_tag(layout_rust_proto::SemanticTag::Hr);
    root.children_mut().push(hr);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/semantic",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains("<h1 id=\"h1\">Heading 1</h1>"),
        "HTML must contain semantic <h1>"
    );
    assert!(
        art.shell_root_html.contains("<h3 id=\"h3\">Heading 3</h3>"),
        "HTML must contain semantic <h3>"
    );
    assert!(
        art.shell_root_html.contains("<p id=\"p\">Paragraph text</p>"),
        "HTML must contain semantic <p>"
    );
    assert!(
        art.shell_root_html.contains("<code id=\"code\">const x = 1;</code>"),
        "HTML must contain semantic <code>"
    );
    assert!(
        art.shell_root_html.contains("<br id=\"br\" />"),
        "HTML must contain void element <br />"
    );
    assert!(
        art.shell_root_html.contains("<blockquote id=\"bq\""),
        "HTML must contain <blockquote> container"
    );
    assert!(
        art.shell_root_html.contains("<hr id=\"hr\" />"),
        "HTML must contain void element <hr />"
    );
}

#[test]
fn test_html_node_lowering_to_iframe() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("html_test_page");
    screen.set_title("HTML Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. Html node with srcdoc
    let mut html_node = layout_rust_proto::UINode::new();
    html_node.set_id("html_frame_1");
    html_node.set_type(layout_rust_proto::NodeType::Html);
    html_node.set_html_source("<div class=\"widget\"><h3>Hello</h3></div>");
    html_node.set_node_title("Widget Frame");
    root.children_mut().push(html_node);

    // 2. Html node with external URL
    let mut url_node = layout_rust_proto::UINode::new();
    url_node.set_id("html_frame_2");
    url_node.set_type(layout_rust_proto::NodeType::Html);
    url_node.set_url("https://example.com/embed");
    url_node.set_node_title("External Frame");
    root.children_mut().push(url_node);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/html_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(
            art.shell_root_html.contains("<iframe id=\"html_frame_1\" title=\"Widget Frame\" sandbox=\"allow-scripts allow-forms allow-popups\" srcdoc=\"&lt;div class=&quot;widget&quot;&gt;&lt;h3&gt;Hello&lt;/h3&gt;&lt;/div&gt;\"></iframe>"),
            "Must lower html node with srcdoc to untrusted sandboxed iframe"
        );
    assert!(
            art.shell_root_html.contains("<iframe id=\"html_frame_2\" title=\"External Frame\" sandbox=\"allow-scripts allow-forms allow-popups\" src=\"https://example.com/embed\"></iframe>"),
            "Must lower html node with url to untrusted sandboxed iframe"
        );

    // Trust is an input, not a property of the route string.
    let art_trusted = transcode_upb_screen_direct_with_trust(
        &screen,
        "/html_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
        true,
    )
    .unwrap();

    assert!(
            art_trusted.shell_root_html.contains("<iframe id=\"html_frame_1\" title=\"Widget Frame\" sandbox=\"allow-scripts allow-same-origin allow-forms allow-popups\" srcdoc=\"&lt;div class=&quot;widget&quot;&gt;&lt;h3&gt;Hello&lt;/h3&gt;&lt;/div&gt;\"></iframe>"),
            "Must lower html node with srcdoc to trusted sandboxed iframe"
        );
    assert!(
            art_trusted.shell_root_html.contains("<iframe id=\"html_frame_2\" title=\"External Frame\" sandbox=\"allow-scripts allow-same-origin allow-forms allow-popups\" src=\"https://example.com/embed\"></iframe>"),
            "Must lower html node with url to trusted sandboxed iframe"
        );

    // Nothing about the route's spelling or the layout's own screen_id
    // grants trust: every shape the renderer once promoted by prefix now
    // renders untrusted unless the caller decided otherwise.
    screen.set_screen_id("/studio");
    for route in ["/jsx/html_test", "/studio", "index", "/", "/_aether/x", "dev_menu", "/compose/x"]
    {
        let art = transcode_upb_screen_direct(
            &screen,
            route,
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
        )
        .unwrap();
        assert!(
            !art.is_trusted && !art.shell_root_html.contains("allow-same-origin"),
            "route {route:?} must render untrusted without an explicit trust decision: {}",
            art.shell_root_html
        );
    }
}

#[test]
fn test_html_node_params_and_on_message_and_plugins() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("html_interactive_page");
    screen.set_title("HTML Interactive");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // Html node with params and onMessage action
    let mut html_node = layout_rust_proto::UINode::new();
    html_node.set_id("editor_frame");
    html_node.set_type(layout_rust_proto::NodeType::Html);
    html_node.set_html_source("<div id=\"editor\"></div>");

    // Static params
    html_node.set_embed_params(r#"{"theme":"dark","diagnostics":[1,2]}"#);

    // onMessage action
    let mut action = layout_rust_proto::Action::new();
    action.set_trigger("message");
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::SetState);
    let mut sp = layout_rust_proto::SetStateParams::new();
    sp.set_key("received");
    let mut sv = layout_rust_proto::LiteralValue::new();
    sv.set_string_value("ok");
    sp.set_value(sv);
    cmd.set_set_state_params(sp);
    action.commands_mut().push(cmd);
    html_node.actions_mut().push(action);

    root.children_mut().push(html_node);
    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/jsx/editor",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    // 1. Verify iframe attribute ae-params
    assert!(
        art.shell_root_html.contains(
            r#"ae-params="{&quot;theme&quot;:&quot;dark&quot;,&quot;diagnostics&quot;:[1,2]}""#
        ),
        "Must serialize ae-params attribute with escaped JSON, got: {}",
        art.shell_root_html
    );

    // 2. Verify iframe attribute ae-message
    assert!(
        art.shell_root_html.contains(" ae-message=\""),
        "Must serialize ae-message attribute for onMessage action, got: {}",
        art.shell_root_html
    );

    // 3. Verify plugin harvesting
    assert!(
        art.required_plugins.contains("iframe"),
        "Must harvest 'iframe' plugin into required_plugins"
    );
    assert!(art.has_feature("iframe"), "has_feature('iframe') must return true");
}

#[test]
fn test_html_node_untrusted_custom_sandbox_strips_allow_same_origin() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("untrusted_page");
    screen.set_title("Untrusted Page");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // Html node with custom sandbox attempting to declare allow-same-origin
    // -- in the mixed case a browser accepts, which used to slip past the strip.
    let mut html_node = layout_rust_proto::UINode::new();
    html_node.set_id("untrusted_frame");
    html_node.set_type(layout_rust_proto::NodeType::Html);
    html_node.set_html_source("<h1>Untrusted</h1>");

    let mut sandbox_val = layout_rust_proto::LiteralValue::new();
    sandbox_val.set_string_value("allow-scripts Allow-Same-Origin allow-modals");
    html_node.html_passthrough_mut().insert("sandbox", sandbox_val);

    root.children_mut().push(html_node);
    screen.set_root(root);

    // Untrusted route: /guest/view
    let art = transcode_upb_screen_direct(
        &screen,
        "/guest/view",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert_eq!(art.is_trusted, false, "Route must be untrusted");
    assert!(
        art.shell_root_html.contains(r#"sandbox="allow-scripts allow-modals""#),
        "Must strip allow-same-origin on untrusted route, got: {}",
        art.shell_root_html
    );
    assert!(
        !art.shell_root_html.to_ascii_lowercase().contains("allow-same-origin"),
        "Untrusted sandbox MUST NOT contain allow-same-origin in any case"
    );
}

#[test]
fn test_html_node_untrusted_custom_sandbox_enforces_safe_allowlist() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let make_screen = |sandbox: &str| {
        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("sandbox_allowlist");
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        root.set_type(layout_rust_proto::NodeType::Box);

        let mut html_node = layout_rust_proto::UINode::new();
        html_node.set_id("frame");
        html_node.set_type(layout_rust_proto::NodeType::Html);
        html_node.set_html_source("<p>hi</p>");
        html_node.set_sandbox(sandbox);

        root.children_mut().push(html_node);
        screen.set_root(root);
        screen
    };

    // Mixed safe tokens + every dangerous escape / storage / future token:
    let screen = make_screen(
        "Allow-Scripts allow-top-navigation Allow-Top-Navigation-By-User-Activation \
         allow-top-navigation-to-custom-protocols allow-popups \
         allow-popups-to-escape-sandbox allow-same-origin \
         allow-storage-access-by-user-activation allow-future-cap \
         allow-forms allow-modals allow-downloads allow-orientation-lock \
         allow-pointer-lock allow-presentation",
    );
    let untrusted = transcode_upb_screen_direct(
        &screen,
        "/guest/view",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        false,
        &frozen,
    )
    .unwrap();
    assert!(
        untrusted.shell_root_html.contains(
            r#"sandbox="Allow-Scripts allow-popups allow-forms allow-modals allow-downloads allow-orientation-lock allow-pointer-lock allow-presentation""#
        ),
        "Untrusted route must retain only safe allowlisted tokens: {}",
        untrusted.shell_root_html
    );

    // Untrusted route with only dangerous/unknown tokens fails closed to empty sandbox="".
    let only_bad = make_screen(
        "allow-top-navigation allow-popups-to-escape-sandbox allow-same-origin allow-future-token",
    );
    let untrusted_bad = transcode_upb_screen_direct(
        &only_bad,
        "/guest/view",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        false,
        &frozen,
    )
    .unwrap();
    assert!(
        untrusted_bad.shell_root_html.contains(r#"sandbox="""#),
        "Untrusted route with no safe tokens must fail closed to sandbox=\"\": {}",
        untrusted_bad.shell_root_html
    );

    // Trusted route preserves explicit custom tokens.
    let trusted = transcode_upb_screen_direct_with_trust(
        &screen,
        "/trusted/view",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        false,
        &frozen,
        true,
    )
    .unwrap();
    assert!(
        trusted.shell_root_html.contains("allow-top-navigation"),
        "Trusted route preserves custom sandbox tokens: {}",
        trusted.shell_root_html
    );
}

#[test]
fn test_html_node_trusted_sandbox_none() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("studio_page");
    screen.set_title("Aether Studio");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut html_node = layout_rust_proto::UINode::new();
    html_node.set_id("simulator_viewport_iframe");
    html_node.set_type(layout_rust_proto::NodeType::Html);
    html_node.set_url("/index.tsx");

    let mut sandbox_val = layout_rust_proto::LiteralValue::new();
    sandbox_val.set_string_value("none");
    html_node.html_passthrough_mut().insert("sandbox", sandbox_val);

    root.children_mut().push(html_node);
    screen.set_root(root);

    // The caller (server, bundler) decided this route is trusted.
    let art = transcode_upb_screen_direct_with_trust(
        &screen,
        "/studio",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
        true,
    )
    .unwrap();

    assert_eq!(art.is_trusted, true, "trust decision must be carried into the artifacts");
    assert!(
            art.shell_root_html.contains(r#"<iframe id="simulator_viewport_iframe" title="HTML Viewport" src="/index.tsx"></iframe>"#),
            "sandbox='none' on a trusted route must omit the sandbox attribute, got: {}",
            art.shell_root_html
        );

    // The same layout on the same route, without the decision: `none` is
    // refused and the frame stays sandboxed.
    let art = transcode_upb_screen_direct(
        &screen,
        "/studio",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert_eq!(art.is_trusted, false);
    assert!(
            art.shell_root_html.contains(r#"<iframe id="simulator_viewport_iframe" title="HTML Viewport" sandbox=""#)
                && !art.shell_root_html.contains("allow-same-origin"),
            "sandbox='none' on an untrusted route must keep a sandbox without allow-same-origin, got: {}",
            art.shell_root_html
        );
}

#[test]
fn test_link_and_anchor_attributes_emission() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("links_test");
    screen.set_title("Links Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. Inline Text <a> element
    let mut text_link = layout_rust_proto::UINode::new();
    text_link.set_id("link_inline");
    text_link.set_type(layout_rust_proto::NodeType::Text);
    text_link.set_text_value("Inline Link");
    text_link.set_url("https://google.com");
    text_link.set_semantic_tag(layout_rust_proto::SemanticTag::A);

    text_link.set_target_context(layout_rust_proto::TargetContext::New);
    text_link.set_link_relations("noopener noreferrer");
    text_link.set_download_filename("doc.pdf");
    text_link.set_prefetch_strategy(layout_rust_proto::PrefetchStrategy::Viewport);
    text_link.set_replaces_history_entry(true);

    root.children_mut().push(text_link);

    // 2. Block Box <Link> element
    let mut box_link = layout_rust_proto::UINode::new();
    box_link.set_id("link_box");
    box_link.set_type(layout_rust_proto::NodeType::Box);
    box_link.set_url("/dashboard");
    box_link.set_semantic_tag(layout_rust_proto::SemanticTag::A);

    box_link.set_target_context(layout_rust_proto::TargetContext::Current);
    // An explicit `prefetch="hover"`. Note that a *bare* `prefetch` now
    // resolves to VIEWPORT, not HOVER -- HOVER is what you get by omitting
    // the attribute entirely.
    box_link.set_prefetch_strategy(layout_rust_proto::PrefetchStrategy::Hover);
    box_link.set_replaces_history_entry(true);

    let mut box_child = layout_rust_proto::UINode::new();
    box_child.set_id("box_child");
    box_child.set_type(layout_rust_proto::NodeType::Text);
    box_child.set_text_value("Inside Box Link");
    box_link.children_mut().push(box_child);

    root.children_mut().push(box_link);
    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/links_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(art.shell_root_html.contains("id=\"link_inline\""), "Must contain inline link node");
    assert!(art.shell_root_html.contains("href=\"https://google.com\""), "Must contain href");
    assert!(art.shell_root_html.contains("target=\"_blank\""), "Must contain target=\"_blank\"");
    assert!(
        art.shell_root_html.contains("rel=\"noopener noreferrer\""),
        "Must contain rel=\"noopener noreferrer\""
    );
    assert!(
        art.shell_root_html.contains("download=\"doc.pdf\""),
        "Must contain download=\"doc.pdf\""
    );
    assert!(
        art.shell_root_html.contains("ae-prefetch=\"viewport\""),
        "Must contain ae-prefetch=\"viewport\" -- `eager` is an authoring \
             alias and is normalized away before it reaches the runtime"
    );
    assert!(
        art.shell_root_html.contains("ae-replace=\"true\""),
        "Must contain ae-replace=\"true\""
    );

    assert!(
        art.shell_root_html.contains("<a id=\"link_box\""),
        "Box link with class 'a' or url must lower to <a tag"
    );
    assert!(
        art.shell_root_html.contains("href=\"/dashboard\""),
        "Box link must contain href=\"/dashboard\""
    );
    assert!(
        art.shell_root_html.contains("target=\"_self\""),
        "Box link must contain target=\"_self\""
    );
    assert!(
        art.shell_root_html.contains("ae-prefetch=\"hover\""),
        "Box link with boolean prefetch must emit ae-prefetch=\"hover\""
    );
}

#[test]
fn test_dynamic_anchor_href_emits_reactive_attr_comment() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let url_expr = || {
        let mut e = expr_rust_proto::Expr::new();
        e.ident_expr_mut().set_name("state.url");
        e
    };
    let bind_url = |n: &mut layout_rust_proto::UINode| {
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_field(layout_rust_proto::BindingField::Url);
        b.set_ast(url_expr());
        n.state_bindings_mut().push(b);
    };

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("dyn_links_test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut text_link = layout_rust_proto::UINode::new();
    text_link.set_id("dyn_text_a");
    text_link.set_type(layout_rust_proto::NodeType::Text);
    text_link.set_semantic_tag(layout_rust_proto::SemanticTag::A);
    text_link.set_text_value("Dynamic Text Link");
    bind_url(&mut text_link);
    root.children_mut().push(text_link);

    let mut stack_link = layout_rust_proto::UINode::new();
    stack_link.set_id("dyn_stack_a");
    stack_link.set_type(layout_rust_proto::NodeType::Stack);
    stack_link.set_semantic_tag(layout_rust_proto::SemanticTag::A);
    bind_url(&mut stack_link);
    root.children_mut().push(stack_link);

    let mut box_link = layout_rust_proto::UINode::new();
    box_link.set_id("dyn_box_a");
    box_link.set_type(layout_rust_proto::NodeType::Box);
    box_link.set_semantic_tag(layout_rust_proto::SemanticTag::A);
    bind_url(&mut box_link);
    root.children_mut().push(box_link);

    screen.set_root(root);

    // 1. State starts empty during SSR: omit initial `href` attribute, but
    //    still emit reactive `ae-attr` comments so client hydration populates it.
    let empty_art = transcode_upb_screen_direct(
        &screen,
        "/dyn_links",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"url":""}"#,
        true,
        &frozen,
    )
    .unwrap();
    let url_ast = url_expr();
    let expected_hash = crate::expr::compute_expression_hash(
        &crate::expr::proto_ast_to_expr_string(&url_ast.as_view()),
    );
    assert!(
        !empty_art.shell_root_html.contains(" href="),
        "empty initial state.url must not emit an empty href attribute:\n{}",
        empty_art.shell_root_html
    );
    for id in ["dyn_text_a", "dyn_stack_a", "dyn_box_a"] {
        let comment = format!("<!--ae-attr:{id}:url:href:{expected_hash}-->");
        assert!(
            empty_art.shell_root_html.contains(&comment),
            "missing reactive href comment {comment} in:\n{}",
            empty_art.shell_root_html
        );
    }
    assert!(
        empty_art.route_scripts.page_js.contains(&expected_hash),
        "route manifest script must include {expected_hash}:\n{}",
        empty_art.route_scripts.page_js
    );

    // 2. Non-empty initial state.url emits both initial `href` and reactive comment.
    let filled_art = transcode_upb_screen_direct(
        &screen,
        "/dyn_links",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"url":"https://example.com/item"}"#,
        true,
        &frozen,
    )
    .unwrap();
    assert!(
        filled_art.shell_root_html.contains("href=\"https://example.com/item\""),
        "non-empty initial state.url must render initial href:\n{}",
        filled_art.shell_root_html
    );
    assert!(
        filled_art
            .shell_root_html
            .contains(&format!("<!--ae-attr:dyn_stack_a:url:href:{expected_hash}-->")),
        "non-empty initial state.url must still emit reactive href comment:\n{}",
        filled_art.shell_root_html
    );
}

#[test]
fn test_phase3_structural_elements_emission() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("sectioning_test");
    screen.set_title("Sectioning Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    use layout_rust_proto::SemanticTag as S;
    let tags = [
        ("sec_1", "section", layout_rust_proto::NodeType::Box, S::Section),
        ("art_1", "article", layout_rust_proto::NodeType::Box, S::Article),
        ("hdr_1", "header", layout_rust_proto::NodeType::Stack, S::Header),
        ("ftr_1", "footer", layout_rust_proto::NodeType::Stack, S::Footer),
        ("nav_1", "nav", layout_rust_proto::NodeType::Stack, S::Nav),
        ("asd_1", "aside", layout_rust_proto::NodeType::Box, S::Aside),
        ("main_1", "main", layout_rust_proto::NodeType::Box, S::Main),
        ("addr_1", "address", layout_rust_proto::NodeType::Box, S::Address),
        ("hgrp_1", "hgroup", layout_rust_proto::NodeType::Box, S::Hgroup),
        ("srch_1", "search", layout_rust_proto::NodeType::Box, S::Search),
    ];

    for (id, tag, node_type, sem) in tags {
        let mut n = layout_rust_proto::UINode::new();
        n.set_id(id);
        n.set_type(node_type);
        n.set_semantic_tag(sem);
        n.class_selectors_mut().push("custom-class");

        let mut child = layout_rust_proto::UINode::new();
        child.set_id(&format!("{}_child", id));
        child.set_type(layout_rust_proto::NodeType::Text);
        child.set_text_value(&format!("Content in {}", tag));
        n.children_mut().push(child);

        root.children_mut().push(n);
    }

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/sectioning_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    for (id, tag, _, _) in tags {
        let open = format!("<{} id=\"{}\"", tag, id);
        let at = art.shell_root_html.find(&open).unwrap_or_else(|| {
            panic!("Must emit exact semantic HTML tag {open}> (found: {})", art.shell_root_html)
        });
        assert!(
            art.shell_root_html.contains(&format!("</{}>", tag)),
            "Must emit closing tag </{}>",
            tag
        );
        let element = &art.shell_root_html[at..at + art.shell_root_html[at..].find('>').unwrap()];
        assert!(
            element.contains("custom-class"),
            "<{tag}> must keep the author's class: {element}"
        );
    }
}

/// A ternary style binding depends on *every* state key it reads, not just
/// the first one. Emitting a single `ae-attr` comment leaves the element
/// stale whenever the dropped key is the one that changes.
#[test]
fn test_ternary_style_binding_emits_comment_per_dependency() {
    use expr_rust_proto::{
        expr::{Call as ProtoCall, Ident as ProtoIdent},
        Constant as ProtoConstant, Expr as ProtoExpr,
    };

    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    // state.isActive ? state.activeColor : 'transparent'
    let mut cond = ProtoExpr::new();
    let mut cond_ident = ProtoIdent::new();
    cond_ident.set_name("state.isActive");
    cond.set_ident_expr(cond_ident);

    let mut then_branch = ProtoExpr::new();
    let mut then_ident = ProtoIdent::new();
    then_ident.set_name("state.activeColor");
    then_branch.set_ident_expr(then_ident);

    let mut else_branch = ProtoExpr::new();
    let mut else_const = ProtoConstant::new();
    else_const.set_string_value("transparent");
    else_branch.set_const_expr(else_const);

    let mut ternary = ProtoCall::new();
    ternary.set_function("_?_:_");
    ternary.args_mut().push(cond);
    ternary.args_mut().push(then_branch);
    ternary.args_mut().push(else_branch);

    let mut ast = ProtoExpr::new();
    ast.set_call_expr(ternary);

    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("backgroundColor");
    binding.set_ast(ast);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("ternary_dep_test");
    screen.set_title("Ternary Dependency Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut tab = layout_rust_proto::UINode::new();
    tab.set_id("tab_1");
    tab.set_type(layout_rust_proto::NodeType::Box);
    tab.state_bindings_mut().push(binding);
    root.children_mut().push(tab);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/ternary_dep_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains("<!--ae-attr:tab_1:isActive:style.backgroundColor:"),
        "Ternary condition key must produce its own ae-attr comment (found: {})",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:tab_1:activeColor:style.backgroundColor:"),
        "Ternary branch key must produce its own ae-attr comment -- taking only \
             the first binding key silently drops this dependency (found: {})",
        art.shell_root_html
    );
}

/// A `StyleOverride` renders its first-frame value inline (a bare number for a length gains
/// `px`, as React adds it) and, when reactive, an `ae-attr` comment naming the CSSOM property
/// the runtime assigns.
#[test]
fn style_overrides_render_inline_and_bind_their_property() {
    use expr_rust_proto::{
        expr::Ident as ProtoIdent, Constant as ProtoConstant, Expr as ProtoExpr,
    };
    use layout_rust_proto::{StyleField, StyleOverride};

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let constant = |v: &str| {
        let mut c = ProtoConstant::new();
        c.set_string_value(v);
        let mut e = ProtoExpr::new();
        e.set_const_expr(c);
        e
    };
    let mut dim = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("state.dim");
    dim.set_ident_expr(ident);

    let mut tab = layout_rust_proto::UINode::new();
    tab.set_id("tab_1");
    tab.set_type(layout_rust_proto::NodeType::Box);
    for (field, value) in [
        (StyleField::Width, constant("12")),
        (StyleField::BorderRadius, constant("50%")),
        (StyleField::Background, constant("rgb(1, 2, 3)")),
        (StyleField::Opacity, dim),
    ] {
        let mut o = StyleOverride::new();
        o.set_field(field);
        o.set_value(value);
        tab.style_overrides_mut().push(o);
    }
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    root.children_mut().push(tab);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("override_test");
    screen.set_root(root);

    let html = transcode_upb_screen_direct(
        &screen,
        "/override_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;
    assert!(html.contains("width: 12px"), "a bare length gains px: {html}");
    assert!(html.contains("border-radius: 50%"), "{html}");
    assert!(html.contains("background-color: rgb(1, 2, 3)"), "{html}");
    assert!(html.contains("<!--ae-attr:tab_1:dim:style.opacity:"), "{html}");
    assert!(!html.contains(":style.width:"), "a constant override binds nothing: {html}");
}

/// A dynamic `className` has to be on the element at first byte, or the
/// page flashes unstyled until hydration. It also has to tell the runtime
/// *which* names SSR contributed: a name the expression shares with a
/// static selector was already on the element, and taking it back on the
/// next state change would be a regression the author never wrote.
#[test]
fn test_class_expression_is_painted_and_seeded() {
    use expr_rust_proto::{
        expr::{Call as ProtoCall, Ident as ProtoIdent},
        Constant as ProtoConstant, Expr as ProtoExpr,
    };

    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    // state.dark ? 'theme-dark card' : 'card'
    let mut cond = ProtoExpr::new();
    let mut cond_ident = ProtoIdent::new();
    cond_ident.set_name("state.dark");
    cond.set_ident_expr(cond_ident);

    let mut then_branch = ProtoExpr::new();
    let mut then_const = ProtoConstant::new();
    then_const.set_string_value("theme-dark card");
    then_branch.set_const_expr(then_const);

    let mut else_branch = ProtoExpr::new();
    let mut else_const = ProtoConstant::new();
    else_const.set_string_value("card");
    else_branch.set_const_expr(else_const);

    let mut ternary = ProtoCall::new();
    ternary.set_function("_?_:_");
    ternary.args_mut().push(cond);
    ternary.args_mut().push(then_branch);
    ternary.args_mut().push(else_branch);

    let mut ast = ProtoExpr::new();
    ast.set_call_expr(ternary);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("class_expr_test");
    screen.set_title("Class Expression Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut panel = layout_rust_proto::UINode::new();
    panel.set_id("panel_1");
    panel.set_type(layout_rust_proto::NodeType::Box);
    panel.class_selectors_mut().push("card");
    panel.set_class_expr(ast);
    root.children_mut().push(panel);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/class_expr_test",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"dark": true}"#,
        true,
        &frozen,
    )
    .unwrap();

    let html = &art.shell_root_html;
    assert!(
        html.contains("theme-dark"),
        "Dynamic className must be painted into the first frame (found: {})",
        html
    );

    let prefix = "<!--ae-attr:panel_1:dark:class:";
    let start = html.find(prefix).unwrap_or_else(|| {
        panic!("Dynamic className must register a class binding (found: {})", html)
    });
    let comment = &html[start..];
    let end = comment.find("-->").unwrap_or(comment.len());
    let comment = &comment[..end];
    assert!(
        comment.ends_with(":theme-dark"),
        "The seed must be only what SSR added -- 'card' was already a static \
             selector, so seeding it would let the runtime strip it later \
             (found: {})",
        comment
    );
    assert_eq!(
        html.matches("card").count(),
        1,
        "A name shared by the selector list and the expression must be \
             emitted once (found: {})",
        html
    );
}

/// The runtime only syncs a `<select>` on a state *delta*, so the initially
/// selected option has to come out of SSR already marked.
#[test]
fn test_bound_select_marks_literal_option_selected() {
    use expr_rust_proto::{expr::Ident as ProtoIdent, Expr as ProtoExpr};

    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut ast = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("state.compilerProfile");
    ast.set_ident_expr(ident);

    let mut binding = layout_rust_proto::StateBinding::new();
    binding.set_key("value");
    binding.set_ast(ast);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("select_test");
    screen.set_title("Select Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut select = layout_rust_proto::UINode::new();
    select.set_id("sel_1");
    select.set_type(layout_rust_proto::NodeType::Picker);
    select.state_bindings_mut().push(binding);

    for (id, value, label) in
        [("opt_parity", "parity", "Parity"), ("opt_strict", "strict", "Strict")]
    {
        let mut opt = layout_rust_proto::UINode::new();
        opt.set_id(id);
        opt.set_type(layout_rust_proto::NodeType::Text);
        opt.set_semantic_tag(layout_rust_proto::SemanticTag::Option);
        let mut lv = layout_rust_proto::LiteralValue::new();
        lv.set_string_value(value);
        opt.html_passthrough_mut().insert("value", lv);
        opt.set_text_value(label);
        select.children_mut().push(opt);
    }

    root.children_mut().push(select);
    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/select_test",
        "/_aether/styles/aether.css",
        "hash",
        "{\"compilerProfile\":\"parity\"}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains("value=\"parity\" selected"),
        "The option matching the bound select value must be marked selected (found: {})",
        art.shell_root_html
    );
    assert!(
        !art.shell_root_html.contains("value=\"strict\" selected"),
        "Non-matching options must not be marked selected (found: {})",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("ae-bind=\"value:compilerProfile\""),
        "ae-bind must carry the state key, not the binding name -- the runtime \
             matches on select[ae-bind$=\":<key>\"] (found: {})",
        art.shell_root_html
    );
}

#[test]
fn test_phase5_list_elements_emission() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("list_test");
    screen.set_title("List Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. Unordered List: <ul><li>Item 1</li><li>Item 2</li></ul>
    let mut ul = layout_rust_proto::UINode::new();
    ul.set_id("ul_1");
    ul.set_type(layout_rust_proto::NodeType::Stack);
    ul.set_semantic_tag(layout_rust_proto::SemanticTag::Ul);
    ul.class_selectors_mut().push("my-list");

    let mut li1 = layout_rust_proto::UINode::new();
    li1.set_id("li_1");
    li1.set_type(layout_rust_proto::NodeType::Box);
    li1.set_semantic_tag(layout_rust_proto::SemanticTag::Li);
    li1.set_text_value("Item 1");
    ul.children_mut().push(li1);

    let mut li2 = layout_rust_proto::UINode::new();
    li2.set_id("li_2");
    li2.set_type(layout_rust_proto::NodeType::Box);
    li2.set_semantic_tag(layout_rust_proto::SemanticTag::Li);
    li2.set_text_value("Item 2");
    ul.children_mut().push(li2);

    root.children_mut().push(ul);

    // 2. Ordered List: <ol start="5" reversed type="A"><li value="10">Item</li></ol>
    let mut ol = layout_rust_proto::UINode::new();
    ol.set_id("ol_1");
    ol.set_type(layout_rust_proto::NodeType::Stack);
    ol.set_semantic_tag(layout_rust_proto::SemanticTag::Ol);
    ol.list_marker_mut().set_start(5);
    ol.list_marker_mut().set_reversed(true);
    ol.list_marker_mut().set_style(layout_rust_proto::ListMarkerStyle::UpperAlpha);

    let mut li3 = layout_rust_proto::UINode::new();
    li3.set_id("li_3");
    li3.set_type(layout_rust_proto::NodeType::Box);
    li3.set_semantic_tag(layout_rust_proto::SemanticTag::Li);
    let mut val_lv = layout_rust_proto::LiteralValue::new();
    val_lv.set_string_value("10");
    li3.html_passthrough_mut().insert("value", val_lv);
    li3.set_text_value("Item A");
    ol.children_mut().push(li3);

    root.children_mut().push(ol);

    // 3. Definition List: <dl><dt>Term</dt><dd>Desc</dd></dl>
    let mut dl = layout_rust_proto::UINode::new();
    dl.set_id("dl_1");
    dl.set_type(layout_rust_proto::NodeType::Stack);
    dl.set_semantic_tag(layout_rust_proto::SemanticTag::Dl);

    let mut dt = layout_rust_proto::UINode::new();
    dt.set_id("dt_1");
    dt.set_type(layout_rust_proto::NodeType::Text);
    dt.set_semantic_tag(layout_rust_proto::SemanticTag::Dt);
    dt.set_text_value("Definition Term");
    dl.children_mut().push(dt);

    let mut dd = layout_rust_proto::UINode::new();
    dd.set_id("dd_1");
    dd.set_type(layout_rust_proto::NodeType::Text);
    dd.set_semantic_tag(layout_rust_proto::SemanticTag::Dd);
    dd.set_text_value("Definition Description");
    dl.children_mut().push(dd);

    root.children_mut().push(dl);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/list_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(
        art.shell_root_html.contains("<ul id=\"ul_1\""),
        "Must emit <ul> element (found: {})",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<li id=\"li_1\""),
        "Must emit <li> element (found: {})",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<ol id=\"ol_1\""),
        "Must emit <ol> element (found: {})",
        art.shell_root_html
    );
    assert!(art.shell_root_html.contains("start=\"5\""), "<ol> must retain start=\"5\"");
    assert!(art.shell_root_html.contains("reversed"), "<ol> must retain reversed attribute");
    assert!(art.shell_root_html.contains("type=\"A\""), "<ol> must retain type=\"A\"");
    assert!(art.shell_root_html.contains("value=\"10\""), "<li> must retain value=\"10\"");
    assert!(art.shell_root_html.contains("<dl id=\"dl_1\""), "Must emit <dl> element");
    assert!(art.shell_root_html.contains("<dt id=\"dt_1\""), "Must emit <dt> element");
    assert!(art.shell_root_html.contains("<dd id=\"dd_1\""), "Must emit <dd> element");
}

#[test]
fn test_picture_sources_render_before_the_img() {
    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let mut source = layout_rust_proto::ImageSource::new();
    source.set_media("(min-width: 900px)");
    source.set_srcset("/wide.webp 1x, /wide@2x.webp 2x");
    source.set_type("image/webp");
    let mut img = layout_rust_proto::UINode::new();
    img.set_id("hero");
    img.set_type(layout_rust_proto::NodeType::Image);
    img.set_url("/narrow.jpg");
    img.image_sources_mut().push(source);
    let mut pic = layout_rust_proto::UINode::new();
    pic.set_id("pic");
    pic.set_type(layout_rust_proto::NodeType::Box);
    pic.set_semantic_tag(layout_rust_proto::SemanticTag::Picture);
    pic.children_mut().push(img);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("picture_test");
    screen.set_root(pic);

    let art = transcode_upb_screen_direct(
        &screen,
        "/picture_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let source_at = html
            .find(r#"<source media="(min-width: 900px)" type="image/webp" srcset="/wide.webp 1x, /wide@2x.webp 2x" />"#)
            .unwrap_or_else(|| panic!("{html}"));
    let picture_at = html.find("<picture").unwrap_or_else(|| panic!("{html}"));
    let img_at = html.find("<img id=\"hero\"").unwrap_or_else(|| panic!("{html}"));
    assert!(picture_at < source_at && source_at < img_at, "{html}");
}

#[test]
fn test_phase8_media_elements_emission() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("media_test");
    screen.set_title("Media Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. Image
    let mut img = layout_rust_proto::UINode::new();
    img.set_id("img_1");
    img.set_type(layout_rust_proto::NodeType::Image);
    img.set_url("https://example.com/pic.jpg");
    img.set_image_alt("Photo");
    img.set_image_srcset("https://example.com/pic-2x.jpg 2x");
    img.set_loading_strategy(layout_rust_proto::LoadingStrategy::Lazy);
    root.children_mut().push(img);

    // 2. Video
    let mut video = layout_rust_proto::UINode::new();
    video.set_id("video_1");
    video.set_type(layout_rust_proto::NodeType::Video);
    video.set_media_src("https://example.com/movie.mp4");
    video.set_media_poster("https://example.com/thumb.jpg");
    video.set_media_auto_play(true);
    video.set_media_loop(true);
    video.set_media_muted(true);
    video.set_media_controls_visible(true);
    video.set_plays_inline(true);
    root.children_mut().push(video);

    // 3. Audio
    let mut audio = layout_rust_proto::UINode::new();
    audio.set_id("audio_1");
    audio.set_type(layout_rust_proto::NodeType::Audio);
    audio.set_url("https://example.com/song.mp3");
    audio.set_media_controls_visible(true);
    root.children_mut().push(audio);

    // 4. HTML / iframe
    let mut iframe = layout_rust_proto::UINode::new();
    iframe.set_id("iframe_1");
    iframe.set_type(layout_rust_proto::NodeType::Html);
    iframe.set_url("https://example.com/embed");
    iframe.set_node_title("External Content");
    root.children_mut().push(iframe);

    // 5. Canvas
    let mut canvas = layout_rust_proto::UINode::new();
    canvas.set_id("canvas_1");
    canvas.set_type(layout_rust_proto::NodeType::Canvas);
    let mut w_lv = layout_rust_proto::LiteralValue::new();
    w_lv.set_string_value("300");
    canvas.html_passthrough_mut().insert("width", w_lv);
    let mut h_lv = layout_rust_proto::LiteralValue::new();
    h_lv.set_string_value("150");
    canvas.html_passthrough_mut().insert("height", h_lv);
    root.children_mut().push(canvas);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/media_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(art.shell_root_html.contains("<img id=\"img_1\""));
    assert!(art.shell_root_html.contains("src=\"https://example.com/pic.jpg\""));
    assert!(art.shell_root_html.contains("srcset=\"https://example.com/pic-2x.jpg 2x\""));
    assert!(!art.shell_root_html.contains("ae-image"));

    assert!(art.shell_root_html.contains("<video id=\"video_1\""));
    assert!(art.shell_root_html.contains("src=\"https://example.com/movie.mp4\""));
    assert!(!art.shell_root_html.contains("ae-src="));
    assert!(art.shell_root_html.contains("poster=\"https://example.com/thumb.jpg\""));
    assert!(!art.shell_root_html.contains("ae-poster="));
    assert!(art.shell_root_html.contains("autoplay"));
    assert!(art.shell_root_html.contains("loop"));
    assert!(art.shell_root_html.contains("muted"));
    assert!(art.shell_root_html.contains("controls"));
    assert!(art.shell_root_html.contains("playsinline"));
    assert!(!art.shell_root_html.contains("ae-video-src"));
    assert!(!art.shell_root_html.contains("ae-video-poster"));
    assert!(!art.shell_root_html.contains("ae-video-container"));

    assert!(art.shell_root_html.contains("<audio id=\"audio_1\""));
    assert!(art.shell_root_html.contains("src=\"https://example.com/song.mp3\""));
    assert!(art.shell_root_html.contains("controls"));

    assert!(art.shell_root_html.contains("<iframe id=\"iframe_1\""));
    assert!(art.shell_root_html.contains("src=\"https://example.com/embed\""));

    assert!(art.shell_root_html.contains("<canvas id=\"canvas_1\""));
    assert!(art.shell_root_html.contains("width=\"300\""));
    assert!(art.shell_root_html.contains("height=\"150\""));
}

#[test]
fn test_phase9_tabular_data_emission() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("table_test");
    screen.set_title("Table Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. Table
    let mut table = layout_rust_proto::UINode::new();
    table.set_id("table_1");
    table.set_type(layout_rust_proto::NodeType::Stack);
    table.set_semantic_tag(layout_rust_proto::SemanticTag::Table);
    let mut border_lv = layout_rust_proto::LiteralValue::new();
    border_lv.set_string_value("1");
    table.html_passthrough_mut().insert("border", border_lv);
    let mut cs_lv = layout_rust_proto::LiteralValue::new();
    cs_lv.set_string_value("0");
    table.html_passthrough_mut().insert("cellspacing", cs_lv);

    // 2. Caption
    let mut caption = layout_rust_proto::UINode::new();
    caption.set_id("cap_1");
    caption.set_type(layout_rust_proto::NodeType::Text);
    caption.set_semantic_tag(layout_rust_proto::SemanticTag::Caption);
    caption.set_text_value("Quarterly Revenue");
    table.children_mut().push(caption);

    // 3. ColGroup & Col
    let mut colgroup = layout_rust_proto::UINode::new();
    colgroup.set_id("cg_1");
    colgroup.set_type(layout_rust_proto::NodeType::Stack);
    colgroup.set_semantic_tag(layout_rust_proto::SemanticTag::Colgroup);

    let mut col1 = layout_rust_proto::UINode::new();
    col1.set_id("col_1");
    col1.set_type(layout_rust_proto::NodeType::Box);
    col1.set_semantic_tag(layout_rust_proto::SemanticTag::Col);
    let mut span_lv = layout_rust_proto::LiteralValue::new();
    span_lv.set_string_value("2");
    col1.html_passthrough_mut().insert("span", span_lv);
    colgroup.children_mut().push(col1);
    table.children_mut().push(colgroup);

    // 4. Thead & Tr & Th
    let mut thead = layout_rust_proto::UINode::new();
    thead.set_id("th_head");
    thead.set_type(layout_rust_proto::NodeType::Stack);
    thead.set_semantic_tag(layout_rust_proto::SemanticTag::Thead);

    let mut tr_head = layout_rust_proto::UINode::new();
    tr_head.set_id("tr_h1");
    tr_head.set_type(layout_rust_proto::NodeType::Stack);
    tr_head.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    tr_head.set_semantic_tag(layout_rust_proto::SemanticTag::Tr);

    let mut th1 = layout_rust_proto::UINode::new();
    th1.set_id("th_1");
    th1.set_type(layout_rust_proto::NodeType::Text);
    th1.set_semantic_tag(layout_rust_proto::SemanticTag::Th);
    th1.set_text_value("Quarter");
    th1.table_cell_mut().set_scope(layout_rust_proto::TableHeaderScope::Col);
    tr_head.children_mut().push(th1);

    let mut th2 = layout_rust_proto::UINode::new();
    th2.set_id("th_2");
    th2.set_type(layout_rust_proto::NodeType::Text);
    th2.set_semantic_tag(layout_rust_proto::SemanticTag::Th);
    th2.set_text_value("Revenue");
    th2.table_cell_mut().set_column_span(2);
    tr_head.children_mut().push(th2);

    thead.children_mut().push(tr_head);
    table.children_mut().push(thead);

    // 5. Tbody & Tr & Td
    let mut tbody = layout_rust_proto::UINode::new();
    tbody.set_id("tb_1");
    tbody.set_type(layout_rust_proto::NodeType::Stack);
    tbody.set_semantic_tag(layout_rust_proto::SemanticTag::Tbody);

    let mut tr_body = layout_rust_proto::UINode::new();
    tr_body.set_id("tr_b1");
    tr_body.set_type(layout_rust_proto::NodeType::Stack);
    tr_body.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    tr_body.set_semantic_tag(layout_rust_proto::SemanticTag::Tr);

    let mut td1 = layout_rust_proto::UINode::new();
    td1.set_id("td_1");
    td1.set_type(layout_rust_proto::NodeType::Text);
    td1.set_semantic_tag(layout_rust_proto::SemanticTag::Td);
    td1.set_text_value("Q1");
    tr_body.children_mut().push(td1);

    let mut td2 = layout_rust_proto::UINode::new();
    td2.set_id("td_2");
    td2.set_type(layout_rust_proto::NodeType::Text);
    td2.set_semantic_tag(layout_rust_proto::SemanticTag::Td);
    td2.set_text_value("$10,000");
    td2.table_cell_mut().set_row_span(2);
    tr_body.children_mut().push(td2);

    tbody.children_mut().push(tr_body);
    table.children_mut().push(tbody);

    // 6. Tfoot
    let mut tfoot = layout_rust_proto::UINode::new();
    tfoot.set_id("tf_1");
    tfoot.set_type(layout_rust_proto::NodeType::Stack);
    tfoot.set_semantic_tag(layout_rust_proto::SemanticTag::Tfoot);

    let mut tr_foot = layout_rust_proto::UINode::new();
    tr_foot.set_id("tr_f1");
    tr_foot.set_type(layout_rust_proto::NodeType::Stack);
    tr_foot.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    tr_foot.set_semantic_tag(layout_rust_proto::SemanticTag::Tr);

    let mut td_f = layout_rust_proto::UINode::new();
    td_f.set_id("td_f");
    td_f.set_type(layout_rust_proto::NodeType::Text);
    td_f.set_semantic_tag(layout_rust_proto::SemanticTag::Td);
    td_f.set_text_value("Total: $10,000");
    tr_foot.children_mut().push(td_f);

    tfoot.children_mut().push(tr_foot);
    table.children_mut().push(tfoot);

    root.children_mut().push(table);
    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/table_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(art.shell_root_html.contains("<table id=\"table_1\""));
    assert!(art.shell_root_html.contains("border=\"1\""));
    assert!(art.shell_root_html.contains("cellspacing=\"0\""));

    assert!(art.shell_root_html.contains("<caption id=\"cap_1\""));
    assert!(art.shell_root_html.contains("Quarterly Revenue"));

    assert!(art.shell_root_html.contains("<colgroup id=\"cg_1\""));
    assert!(art.shell_root_html.contains("<col id=\"col_1\" span=\"2\" />"));

    assert!(art.shell_root_html.contains("<thead id=\"th_head\""));
    assert!(art.shell_root_html.contains("<tr id=\"tr_h1\""));
    assert!(art.shell_root_html.contains("<th id=\"th_1\" scope=\"col\""));
    assert!(art.shell_root_html.contains("Quarter"));
    assert!(art.shell_root_html.contains("<th id=\"th_2\" colspan=\"2\""));
    assert!(art.shell_root_html.contains("Revenue"));

    assert!(art.shell_root_html.contains("<tbody id=\"tb_1\""));
    assert!(art.shell_root_html.contains("<tr id=\"tr_b1\""));
    assert!(art.shell_root_html.contains("<td id=\"td_1\""));
    assert!(art.shell_root_html.contains("Q1"));
    assert!(art.shell_root_html.contains("<td id=\"td_2\" rowspan=\"2\""));
    assert!(art.shell_root_html.contains("$10,000"));

    assert!(art.shell_root_html.contains("<tfoot id=\"tf_1\""));
    assert!(art.shell_root_html.contains("<tr id=\"tr_f1\""));
    assert!(art.shell_root_html.contains("<td id=\"td_f\""));
}

#[test]
fn test_phase10_interactive_widgets_emission() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("interactive_test");
    screen.set_title("Interactive Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    // 1. Details & Summary
    let mut details = layout_rust_proto::UINode::new();
    details.set_id("details_1");
    details.set_type(layout_rust_proto::NodeType::Stack);
    details.set_semantic_tag(layout_rust_proto::SemanticTag::Details);
    details.class_selectors_mut().push("ae-details-card");
    details.set_details_open(true);

    let mut summary = layout_rust_proto::UINode::new();
    summary.set_id("summary_1");
    summary.set_type(layout_rust_proto::NodeType::Text);
    summary.set_semantic_tag(layout_rust_proto::SemanticTag::Summary);
    summary.set_text_value("Expandable Section");
    details.children_mut().push(summary);

    let mut details_content = layout_rust_proto::UINode::new();
    details_content.set_id("details_body");
    details_content.set_type(layout_rust_proto::NodeType::Text);
    details_content.set_text_value("Hidden details content.");
    details.children_mut().push(details_content);
    root.children_mut().push(details);

    // 2. Dialog
    let mut dialog = layout_rust_proto::UINode::new();
    dialog.set_id("dialog_1");
    dialog.set_type(layout_rust_proto::NodeType::Dialog);
    dialog.set_semantic_tag(layout_rust_proto::SemanticTag::Dialog);
    dialog.class_selectors_mut().push("ae-dialog-card");
    dialog.set_dialog_modal(true);
    dialog.set_dialog_backdrop_blur(20);
    dialog.set_dialog_dismissible(true);
    dialog.set_dialog_visible_key("is_open");
    {
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onClose");
        let mut c = layout_rust_proto::Command::new();
        c.set_type(layout_rust_proto::CommandType::SetState);
        c.set_state_params_mut().set_key("closed");
        let mut v = layout_rust_proto::LiteralValue::new();
        v.set_string_value("true");
        c.set_state_params_mut().set_value(v);
        a.commands_mut().push(c);
        dialog.actions_mut().push(a);
    }
    {
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onOpenChange");
        let mut c = layout_rust_proto::Command::new();
        c.set_type(layout_rust_proto::CommandType::SetState);
        c.set_state_params_mut().set_key("is_open");
        let mut v = layout_rust_proto::LiteralValue::new();
        v.set_string_value("false");
        c.set_state_params_mut().set_value(v);
        a.commands_mut().push(c);
        dialog.actions_mut().push(a);
    }
    {
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onClose");
        let mut c = layout_rust_proto::Command::new();
        c.set_type(layout_rust_proto::CommandType::SetState);
        c.set_state_params_mut().set_key("closed");
        let mut v = layout_rust_proto::LiteralValue::new();
        v.set_string_value("true");
        c.set_state_params_mut().set_value(v);
        a.commands_mut().push(c);
        dialog.actions_mut().push(a);
    }
    {
        let mut a = layout_rust_proto::Action::new();
        a.set_trigger("onOpenChange");
        let mut c = layout_rust_proto::Command::new();
        c.set_type(layout_rust_proto::CommandType::SetState);
        c.set_state_params_mut().set_key("is_open");
        let mut v = layout_rust_proto::LiteralValue::new();
        v.set_string_value("false");
        c.set_state_params_mut().set_value(v);
        a.commands_mut().push(c);
        dialog.actions_mut().push(a);
    }
    let mut dialog_content = layout_rust_proto::UINode::new();
    dialog_content.set_id("dialog_body");
    dialog_content.set_type(layout_rust_proto::NodeType::Text);
    dialog_content.set_text_value("Dialog body text");
    dialog.children_mut().push(dialog_content);
    root.children_mut().push(dialog);

    // 3. Progress
    let mut progress = layout_rust_proto::UINode::new();
    progress.set_id("progress_1");
    progress.set_type(layout_rust_proto::NodeType::Progress);
    progress.set_semantic_tag(layout_rust_proto::SemanticTag::Progress);
    progress.set_progress_value(45.0);
    let mut prog_max = layout_rust_proto::ValueBound::new();
    prog_max.set_number(100.0);
    progress.set_max_value(prog_max);
    root.children_mut().push(progress);

    // 4. Meter
    let mut meter = layout_rust_proto::UINode::new();
    meter.set_id("meter_1");
    meter.set_type(layout_rust_proto::NodeType::Box);
    meter.set_semantic_tag(layout_rust_proto::SemanticTag::Meter);
    meter.set_progress_value(75.5);
    let mut m_min = layout_rust_proto::ValueBound::new();
    m_min.set_number(0.0);
    meter.set_min_value(m_min);
    let mut m_max = layout_rust_proto::ValueBound::new();
    m_max.set_number(100.0);
    meter.set_max_value(m_max);
    meter.meter_thresholds_mut().set_low(20.0);
    meter.meter_thresholds_mut().set_high(80.0);
    meter.meter_thresholds_mut().set_optimum(90.0);
    root.children_mut().push(meter);

    // 5. Drawer
    let mut drawer = layout_rust_proto::UINode::new();
    drawer.set_id("drawer_1");
    drawer.set_type(layout_rust_proto::NodeType::Drawer);
    drawer.class_selectors_mut().push("ae-doc-drawer");
    drawer.set_drawer_visible_key("sys.drawer_open");
    drawer.set_drawer_direction("left");
    drawer.set_drawer_modal(true);
    let mut drawer_content = layout_rust_proto::UINode::new();
    drawer_content.set_id("drawer_body");
    drawer_content.set_type(layout_rust_proto::NodeType::Text);
    drawer_content.set_text_value("Drawer body text");
    drawer.children_mut().push(drawer_content);
    root.children_mut().push(drawer);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/interactive_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();

    assert!(art.shell_root_html.contains("<details id=\"details_1\""));
    assert!(art.shell_root_html.contains("open"));
    assert!(art.shell_root_html.contains("class=\"ae-details-card"));
    // The semantic tag does not leak into the class list.
    assert!(!art.shell_root_html.contains("class=\"details"));

    assert!(art.shell_root_html.contains("<summary id=\"summary_1\""));
    assert!(art.shell_root_html.contains("Expandable Section"));

    assert!(art.shell_root_html.contains("<dialog id=\"dialog_1\""));
    assert!(art.shell_root_html.contains("ae-modal=\"true\""));
    assert!(art.shell_root_html.contains("--aether-backdrop-blur: 20px"));
    assert!(art.shell_root_html.contains("ae-dismiss=\"true\""));
    assert!(art.shell_root_html.contains("ae-show=\"is_open\""));
    assert!(art.shell_root_html.contains("ae-on-close=\""));
    assert!(art.shell_root_html.contains("ae-on-open-change=\""));
    assert!(art.shell_root_html.contains("ae-on-close=\""));
    assert!(art.shell_root_html.contains("ae-on-open-change=\""));
    assert!(art.shell_root_html.contains("Dialog body text"));

    assert!(art.shell_root_html.contains("<!--ae-attr:drawer_1:sys.drawer_open:visibleKey-->"));
    assert!(art.shell_root_html.contains("<div id=\"drawer_1\""));
    assert!(art.shell_root_html.contains("ae-drawer=\"true\""));
    assert!(art.shell_root_html.contains("class=\"ae-doc-drawer ae-drawer ae-drawer-left\""));
    assert!(art.shell_root_html.contains("ae-show=\"sys.drawer_open\""));
    assert!(art.shell_root_html.contains("ae-modal=\"true\""));
    assert!(art.shell_root_html.contains("style=\"display: none\""));
    assert!(art.shell_root_html.contains("Drawer body text"));

    assert!(art.shell_root_html.contains("<progress id=\"progress_1\""));
    assert!(art.shell_root_html.contains("value=\"45\""));
    assert!(art.shell_root_html.contains("max=\"100\""));

    assert!(art.shell_root_html.contains("<meter id=\"meter_1\""));
    assert!(art.shell_root_html.contains("value=\"75.5\""));
    assert!(art.shell_root_html.contains("min=\"0\""));
    assert!(art.shell_root_html.contains("max=\"100\""));
    assert!(art.shell_root_html.contains("low=\"20\""));
    assert!(art.shell_root_html.contains("high=\"80\""));
    assert!(art.shell_root_html.contains("optimum=\"90\""));
}

/// Every Tier 12 attribute must be emitted exactly ONCE.
///
/// The emitter builds a tag from several independent attribute strings
/// (`action_attr`, `widget_attrs`, `elem_box_attrs`, `input_extra_attrs`, …)
/// that are all concatenated onto the same element. Each string dedupes
/// against itself, but nothing dedupes across them, so writing a typed
/// field from both the shared bucket and a per-widget bucket silently
/// produces `<details open open>`.
///
/// Every other assertion in this file uses `contains`, which cannot see the
/// difference. This test counts.
#[test]
fn test_tier12_attributes_are_emitted_exactly_once() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("dup_test");
    screen.set_title("Duplicate Attribute Test");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    let mut details = layout_rust_proto::UINode::new();
    details.set_id("d1");
    details.set_type(layout_rust_proto::NodeType::Stack);
    details.set_semantic_tag(layout_rust_proto::SemanticTag::Details);
    details.set_details_open(true);
    root.children_mut().push(details);

    let mut meter = layout_rust_proto::UINode::new();
    meter.set_id("m1");
    meter.set_type(layout_rust_proto::NodeType::Stack);
    meter.set_semantic_tag(layout_rust_proto::SemanticTag::Meter);
    meter.meter_thresholds_mut().set_low(20.0);
    meter.meter_thresholds_mut().set_high(80.0);
    meter.meter_thresholds_mut().set_optimum(90.0);
    root.children_mut().push(meter);

    let mut input = layout_rust_proto::UINode::new();
    input.set_id("i1");
    input.set_type(layout_rust_proto::NodeType::Input);
    input.set_form_field_name("email_field");
    input.set_form_id("signup_form");
    root.children_mut().push(input);

    let mut fieldset = layout_rust_proto::UINode::new();
    fieldset.set_id("f1");
    fieldset.set_type(layout_rust_proto::NodeType::Stack);
    fieldset.set_semantic_tag(layout_rust_proto::SemanticTag::Fieldset);
    fieldset.set_form_field_name("billing");
    root.children_mut().push(fieldset);

    let mut ol = layout_rust_proto::UINode::new();
    ol.set_id("o1");
    ol.set_type(layout_rust_proto::NodeType::Stack);
    ol.set_semantic_tag(layout_rust_proto::SemanticTag::Ol);
    ol.list_marker_mut().set_start(5);
    ol.list_marker_mut().set_reversed(true);
    ol.list_marker_mut().set_style(layout_rust_proto::ListMarkerStyle::UpperAlpha);
    root.children_mut().push(ol);

    let mut hidden_box = layout_rust_proto::UINode::new();
    hidden_box.set_id("h1");
    hidden_box.set_type(layout_rust_proto::NodeType::Box);
    hidden_box.set_hidden(true);
    hidden_box.set_inert(true);
    root.children_mut().push(hidden_box);

    screen.set_root(root);

    let art = transcode_upb_screen_direct(
        &screen,
        "/dup_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;

    // Each element is rendered as one tag, so counting across the whole
    // document is the same as counting within the tag that owns it.
    for (needle, owner) in [
        (" open", "<details>"),
        (" low=\"20\"", "<meter>"),
        (" high=\"80\"", "<meter>"),
        (" optimum=\"90\"", "<meter>"),
        (" name=\"email_field\"", "<input>"),
        (" form=\"signup_form\"", "<input>"),
        (" name=\"billing\"", "<fieldset>"),
        (" start=\"5\"", "<ol>"),
        (" reversed", "<ol>"),
        (" type=\"A\"", "<ol>"),
        (" hidden", "hidden box"),
        (" inert", "hidden box"),
    ] {
        let n = html.matches(needle).count();
        assert_eq!(
            n,
            1,
            "'{}' on {} must be emitted exactly once, found {} time(s) in: {}",
            needle.trim(),
            owner,
            n,
            html
        );
    }
}

/// A collapsing header (STATE_SEMANTICS.md §13): the container's header renders
/// once, inside the scroll view that follows it, as the sticky app bar (title as
/// a heading in the large region, a toolbar-size copy in the bar, actions at the
/// bar's trailing end), and the scroll view carries the runtime config.
#[test]
fn test_collapsing_header_renders_the_first_child_as_an_app_bar() {
    use layout_rust_proto::{CollapseBehavior, CollapsingHeaderVariant, NodeType, UINode};
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();
    let text = |id: &str, value: &str| {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(NodeType::Text);
        n.set_text_value(value);
        n
    };
    let render =
        |variant: CollapsingHeaderVariant, behavior: CollapseBehavior, snap: Option<bool>| {
            let mut container = UINode::new();
            container.set_id("screen");
            container.set_type(NodeType::Box);
            let mut cfg = container.collapsing_header_mut();
            cfg.set_variant(variant);
            cfg.set_behavior(behavior);
            cfg.set_collapsed_fraction_key("inboxCollapsed");
            if let Some(s) = snap {
                cfg.set_snap(s);
            }
            let mut bar = UINode::new();
            bar.set_id("bar");
            bar.set_type(NodeType::AppBar);
            bar.children_mut().push(text("title", "Inbox"));
            let mut search = UINode::new();
            search.set_id("search");
            search.set_type(NodeType::Button);
            search.set_text_value("Search");
            bar.children_mut().push(search);
            let mut scroll = UINode::new();
            scroll.set_id("inbox");
            scroll.set_type(NodeType::ScrollView);
            scroll.children_mut().push(text("row_1", "First message"));
            container.children_mut().push(bar);
            container.children_mut().push(scroll);
            let mut screen = layout_rust_proto::UIScreen::new();
            screen.set_screen_id("inbox");
            screen.set_root(container);
            transcode_upb_screen_direct(
                &screen,
                "/inbox",
                "/_aether/styles/aether.css",
                "hash",
                "{}",
                true,
                &frozen,
            )
            .unwrap()
            .shell_root_html
        };

    let html = render(CollapsingHeaderVariant::Unspecified, CollapseBehavior::Unspecified, None);
    assert!(
        html.contains(
            "ae-collapsing-header=\"{&quot;b&quot;:1,&quot;k&quot;:&quot;inboxCollapsed&quot;,&quot;s&quot;:true}\""
        ),
        "{html}"
    );
    let scroll = html.find("id=\"inbox\"").expect(&html);
    let header =
        html.find("<header id=\"bar\" class=\"ae-ch ae-ch-large ae-ch-exit\">").expect(&html);
    assert!(scroll < header, "the header is inside the scroll view: {html}");
    assert_eq!(html.matches("Search").count(), 1, "the header renders once: {html}");
    let bar = html.find("<div class=\"ae-ch-bar\"><span class=\"ae-ch-inline\" aria-hidden=\"true\">Inbox</span>").expect(&html);
    let actions = html.find("<div class=\"ae-ch-actions\">").expect(&html);
    let search = html.find("Search").expect(&html);
    let title =
        html.find("<div class=\"ae-ch-title\" role=\"heading\" aria-level=\"1\">").expect(&html);
    let end = html.find("</header>").expect(&html);
    let row = html.find("First message").expect(&html);
    assert!(header < bar && bar < actions && actions < search && search < title, "{html}");
    assert!(title < end && end < row, "{html}");

    let small = render(CollapsingHeaderVariant::Small, CollapseBehavior::EnterAlways, Some(false));
    assert!(small.contains("class=\"ae-ch ae-ch-small ae-ch-enter\""), "{small}");
    assert!(small.contains("&quot;b&quot;:2"), "{small}");

    // Leading slot: first child renders in `.ae-ch-leading`, second is the title, third is an action.
    let mut lead_container = UINode::new();
    lead_container.set_id("screen_lead");
    lead_container.set_type(NodeType::Box);
    lead_container.collapsing_header_mut().set_leading(true);
    let mut lead_bar = UINode::new();
    lead_bar.set_id("bar_lead");
    lead_bar.set_type(NodeType::AppBar);
    let mut back = UINode::new();
    back.set_id("back");
    back.set_type(NodeType::Button);
    back.set_text_value("Back");
    lead_bar.children_mut().push(back);
    lead_bar.children_mut().push(text("title", "Inbox"));
    let mut more = UINode::new();
    more.set_id("more");
    more.set_type(NodeType::Button);
    more.set_text_value("More");
    lead_bar.children_mut().push(more);
    let mut lead_scroll = UINode::new();
    lead_scroll.set_id("inbox_lead");
    lead_scroll.set_type(NodeType::ScrollView);
    lead_scroll.children_mut().push(text("row_1", "Row"));
    lead_container.children_mut().push(lead_bar);
    lead_container.children_mut().push(lead_scroll);
    let mut lead_screen = layout_rust_proto::UIScreen::new();
    lead_screen.set_screen_id("inbox_lead");
    lead_screen.set_root(lead_container);
    let lead_html = transcode_upb_screen_direct(
        &lead_screen,
        "/inbox",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;
    let lead_pos = lead_html.find("<div class=\"ae-ch-leading\">").expect(&lead_html);
    let back_pos = lead_html.find("Back").expect(&lead_html);
    let inline_pos = lead_html
        .find("<span class=\"ae-ch-inline\" aria-hidden=\"true\">Inbox</span>")
        .expect(&lead_html);
    let actions_pos = lead_html.find("<div class=\"ae-ch-actions\">").expect(&lead_html);
    let more_pos = lead_html.find("More").expect(&lead_html);
    assert!(
        lead_pos < back_pos
            && back_pos < inline_pos
            && inline_pos < actions_pos
            && actions_pos < more_pos,
        "{lead_html}"
    );
    assert!(small.contains("&quot;s&quot;:false"), "{small}");
    // A small header keeps its title in the bar and has no copy.
    assert!(!small.contains("ae-ch-inline"), "{small}");
    assert!(
        small.contains("<div class=\"ae-ch-bar\"><div class=\"ae-ch-title\" role=\"heading\""),
        "{small}"
    );
    let pinned = render(CollapsingHeaderVariant::Medium, CollapseBehavior::Pinned, None);
    assert!(pinned.contains("class=\"ae-ch ae-ch-medium ae-ch-pinned\""), "{pinned}");
}

#[test]
fn expression_driven_dialog_and_drawer_emit_open_attr_comments() {
    let registry = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    let frozen = registry.freeze();
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("expr_overlay_ssr");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);

    fn make_and_expr() -> expr_rust_proto::Expr {
        let mut a = expr_rust_proto::Expr::new();
        a.ident_expr_mut().set_name("a");
        let mut b = expr_rust_proto::Expr::new();
        b.ident_expr_mut().set_name("b");
        let mut call = expr_rust_proto::Expr::new();
        call.call_expr_mut().set_function("_&&_");
        call.call_expr_mut().args_mut().push(a);
        call.call_expr_mut().args_mut().push(b);
        call
    }

    let mut dlg = layout_rust_proto::UINode::new();
    dlg.set_id("expr_dlg");
    dlg.set_type(layout_rust_proto::NodeType::Dialog);
    let mut dlg_bind = layout_rust_proto::StateBinding::new();
    dlg_bind.set_field(layout_rust_proto::BindingField::DetailsOpen);
    dlg_bind.set_ast(make_and_expr());
    dlg.state_bindings_mut().push(dlg_bind);
    root.children_mut().push(dlg);

    let mut drw = layout_rust_proto::UINode::new();
    drw.set_id("expr_drw");
    drw.set_type(layout_rust_proto::NodeType::Drawer);
    let mut drw_bind = layout_rust_proto::StateBinding::new();
    drw_bind.set_field(layout_rust_proto::BindingField::DetailsOpen);
    drw_bind.set_ast(make_and_expr());
    drw.state_bindings_mut().push(drw_bind);
    root.children_mut().push(drw);

    screen.set_root(root);
    let art = transcode_upb_screen_direct(
        &screen,
        "/expr_overlay_ssr",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    assert!(
        art.shell_root_html.contains("<!--ae-attr:expr_dlg:a:visibleKey:"),
        "{}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:expr_dlg:b:visibleKey:"),
        "{}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:expr_drw:a:visibleKey:"),
        "{}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("<!--ae-attr:expr_drw:b:visibleKey:"),
        "{}",
        art.shell_root_html
    );
    assert!(
        art.shell_root_html.contains("id=\"expr_drw\"")
            && art.shell_root_html.contains("style=\"display: none\""),
        "{}",
        art.shell_root_html
    );
}
