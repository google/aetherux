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

//! Styled runs, text fitting and logical box properties.

use super::*;

#[test]
fn styled_runs_render_semantic_and_styled_html_tags() {
    use layout_rust_proto::{NodeType, SemanticTag, StyledRun, UINode, UIScreen};

    let mut screen = UIScreen::new();
    screen.set_screen_id("styled_runs_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut p = UINode::new();
    p.set_id("p1");
    p.set_type(NodeType::Text);
    p.set_semantic_tag(SemanticTag::P);
    // "Hello 🚀 world & code"
    // UTF-16 indices:
    // "Hello " = 0..6
    // "🚀 " = 6..9 (🚀 is 2 UTF-16 units + space)
    // "world" = 9..14
    // " & " = 14..17
    // "code" = 17..21
    p.set_text_value("Hello \u{1f680} world & code");

    let mut run1 = StyledRun::new();
    run1.set_start_index(9);
    run1.set_length(5);
    run1.set_weight(700);
    run1.set_semantic_tag(SemanticTag::Strong);
    p.styled_runs_mut().push(run1);

    let mut run2 = StyledRun::new();
    run2.set_start_index(17);
    run2.set_length(4);
    run2.set_monospace(true);
    run2.set_semantic_tag(SemanticTag::Code);
    run2.set_font_color(0xFFFF0000u32 as i64);
    p.styled_runs_mut().push(run2);

    root.children_mut().push(p);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let html = transcode_upb_screen_direct(
        &screen,
        "/styled_runs_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;
    assert!(
            html.contains("Hello \u{1f680} <strong>world</strong> &amp; <code style=\"color: #ff0000\">code</code>"),
            "Unexpected SSR HTML for styled_runs: {html}"
        );
}

#[test]
fn styled_runs_render_attachments_actions_radius_line_styles_and_axes() {
    use layout_rust_proto::{
        Action, FontVariation, InlineAttachment, InlineAttachmentAlign, NodeType, StyledRun,
        TextDecorationStyle, UINode,
    };
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    // "Live \u{FFFC} tap hold" -- the attachment is UTF-16 5..6.
    p.set_text_value("Live \u{FFFC} tap hold");
    let mut att = StyledRun::new();
    att.set_start_index(5);
    att.set_length(1);
    let mut a = InlineAttachment::new();
    a.set_url("/badge.png");
    a.width_mut().set_dp(12.0);
    a.height_mut().set_dp(10.0);
    a.set_align(InlineAttachmentAlign::Center);
    a.set_alt("Live badge");
    att.set_attachment(a);
    p.styled_runs_mut().push(att);

    let mut tap = StyledRun::new();
    tap.set_start_index(7);
    tap.set_length(3);
    tap.set_background_color(0xFFFFEE00u32 as i64);
    tap.set_background_radius(4.0);
    tap.set_underline("solid");
    tap.set_decoration_style(TextDecorationStyle::Dotted);
    let mut v = FontVariation::new();
    v.set_tag("wdth");
    v.set_value(80.0);
    tap.font_variations_mut().push(v);
    let mut bad = FontVariation::new();
    bad.set_tag("x\"y)");
    bad.set_value(1.0);
    tap.font_variations_mut().push(bad);
    let mut on_tap = Action::new();
    on_tap.set_trigger("onTap");
    on_tap.set_script_payload("console.log('tap')");
    tap.actions_mut().push(on_tap);
    p.styled_runs_mut().push(tap);

    let mut hold = StyledRun::new();
    hold.set_start_index(11);
    hold.set_length(4);
    let mut on_hold = Action::new();
    on_hold.set_trigger("onLongPress");
    on_hold.set_script_payload("console.log('hold')");
    hold.actions_mut().push(on_hold);
    p.styled_runs_mut().push(hold);

    let art = render_text_node(p);
    let html = &art.shell_root_html;
    assert!(
        html.contains(
            "Live <span><img src=\"/badge.png\" width=\"12\" height=\"10\" \
                 alt=\"Live badge\" loading=\"lazy\" decoding=\"async\" \
                 style=\"width: 12px; height: 10px; vertical-align: middle\"></span>"
        ),
        "{html}"
    );
    assert!(
        html.contains(
            "style=\"text-decoration: underline; background-color: #ffee00; \
                 border-radius: 4px; -webkit-box-decoration-break: clone; \
                 box-decoration-break: clone; text-decoration-style: dotted; \
                 font-variation-settings: &quot;wdth&quot; 80\" ae-click=\""
        ),
        "{html}"
    );
    assert!(html.contains("role=\"button\" tabindex=\"0\">tap</span>"), "{html}");
    assert!(html.contains(" ae-press=\""), "{html}");
    assert!(!html.contains("x\\\"y"), "invalid axis tag dropped: {html}");
    assert!(art.has_feature("gestures"), "a long press needs the gestures chunk");
    assert!(!art.has_feature("text_fit"));
}

#[test]
fn a_run_gets_one_action_per_gesture_in_trigger_order() {
    use layout_rust_proto::{Action, NodeType, StyledRun, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    p.set_text_value("tap me");
    let mut run = StyledRun::new();
    run.set_start_index(0);
    run.set_length(3);
    for (trigger, body) in [
        ("onClick", "console.log('click')"),
        ("onTap", "console.log('tap')"),
        ("onContextMenu", "console.log('menu')"),
    ] {
        let mut a = Action::new();
        a.set_trigger(trigger);
        a.set_script_payload(body);
        run.actions_mut().push(a);
    }
    p.styled_runs_mut().push(run);
    let art = render_text_node(p);
    let html = &art.shell_root_html;
    // onTap beats onClick (as on Android and iOS); onContextMenu is a long press.
    assert_eq!(html.matches(" ae-click=\"").count(), 1, "{html}");
    assert_eq!(html.matches(" ae-press=\"").count(), 1, "{html}");
}

#[test]
fn text_fit_spec_and_indicator_template_for_static_text() {
    use layout_rust_proto::{Action, NodeType, StyledRun, TextTruncation, UINode};
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    p.set_text_value("A long description that will not fit");
    {
        let mut ls = p.layout_style_mut();
        let mut ts = ls.text_style_mut();
        ts.set_max_lines(2);
        ts.set_truncation(TextTruncation::EndAtWord);
        let mut auto = ts.auto_size_mut();
        auto.min_font_size_mut().set_dp(12.0);
        auto.max_font_size_mut().set_dp(16.0);
    }
    let mut indicator = p.truncation_indicator_mut();
    indicator.set_text("\u{2026}more");
    let mut more = StyledRun::new();
    more.set_start_index(1);
    more.set_length(4);
    let mut expand = Action::new();
    expand.set_trigger("onTap");
    expand.set_script_payload("console.log('more')");
    more.actions_mut().push(expand);
    indicator.styled_runs_mut().push(more);

    let art = render_text_node(p);
    let html = &art.shell_root_html;
    assert!(
            html.contains(" ae-fit=\"{&quot;t&quot;:&quot;word&quot;,&quot;l&quot;:2,&quot;a&quot;:[12.0,16.0,1.0]}\""),
            "{html}"
        );
    assert!(
        html.contains(
            "A long description that will not fit<template ae-fit-i>\u{2026}<span ae-click=\""
        ),
        "{html}"
    );
    assert!(html.contains(">more</span></template>"), "{html}");
    assert!(art.has_feature("text_fit"));

    // A plain end cut is CSS only: no spec, no chunk.
    let mut plain = UINode::new();
    plain.set_id("plain");
    plain.set_type(NodeType::Text);
    plain.set_text_value("Plain");
    plain.layout_style_mut().text_style_mut().set_max_lines(1);
    let art = render_text_node(plain);
    assert!(!art.shell_root_html.contains("ae-fit"), "{}", art.shell_root_html);
    assert!(!art.has_feature("text_fit"));
}

#[test]
fn logical_box_model_dir_auto_and_mirror_in_rtl_render_css_logical_properties() {
    use layout_rust_proto::{BorderStyle, LayoutDirection, NodeType, UINode, UIScreen};

    let mut screen = UIScreen::new();
    screen.set_screen_id("rtl_logical_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    // 1. Node with logical-only padding, margin, inset, border_sides, radius, and dir="auto".
    let mut n_logical = UINode::new();
    n_logical.set_id("logical_box");
    n_logical.set_type(NodeType::Box);
    let mut ls = n_logical.layout_style_mut();
    ls.set_layout_direction(LayoutDirection::Auto);
    ls.padding_mut().start_mut().set_dp(12.0);
    ls.padding_mut().end_mut().set_dp(20.0);
    ls.margin_mut().start_mut().set_dp(4.0);
    ls.margin_mut().end_mut().set_dp(8.0);
    ls.inset_mut().start_mut().set_dp(10.0);
    ls.inset_mut().end_mut().set_dp(16.0);
    ls.border_sides_mut().start_mut().width_dim_mut().set_dp(3.0);
    ls.border_sides_mut().start_mut().set_style(BorderStyle::Solid);
    ls.border_sides_mut().start_mut().color_mut().set_argb(0xFF112233u32);
    ls.border_sides_mut().end_mut().width_dim_mut().set_dp(1.0);
    ls.border_sides_mut().end_mut().set_style(BorderStyle::Dashed);
    ls.border_sides_mut().end_mut().color_mut().set_argb(0xFF445566u32);
    ls.radius_mut().top_start_mut().set_dp(6.0);
    ls.radius_mut().top_end_mut().set_dp(10.0);
    ls.radius_mut().bottom_start_mut().set_dp(14.0);
    ls.radius_mut().bottom_end_mut().set_dp(18.0);
    root.children_mut().push(n_logical);

    // 2. Node with both physical and logical padding/margin/radius/border/inset (R3.1 conflict
    //    precedence).
    let mut n_mixed = UINode::new();
    n_mixed.set_id("mixed_box");
    n_mixed.set_type(NodeType::Box);
    let mut mls = n_mixed.layout_style_mut();
    mls.padding_mut().left_mut().set_dp(8.0);
    mls.padding_mut().start_mut().set_dp(24.0);
    mls.margin_mut().right_mut().set_dp(4.0);
    mls.margin_mut().end_mut().set_dp(16.0);
    mls.radius_mut().top_left_mut().set_dp(4.0);
    mls.radius_mut().top_start_mut().set_dp(12.0);
    mls.border_sides_mut().left_mut().width_dim_mut().set_dp(1.0);
    mls.border_sides_mut().left_mut().set_style(BorderStyle::Solid);
    mls.border_sides_mut().left_mut().color_mut().set_argb(0xFF000000u32);
    mls.border_sides_mut().start_mut().width_dim_mut().set_dp(4.0);
    mls.border_sides_mut().start_mut().set_style(BorderStyle::Solid);
    mls.border_sides_mut().start_mut().color_mut().set_argb(0xFFFF0000u32);
    mls.inset_mut().left_mut().set_dp(2.0);
    mls.inset_mut().start_mut().set_dp(18.0);
    root.children_mut().push(n_mixed);

    // 3. Two nodes with mirror_in_rtl = true (Image and Svg).
    let mut img = UINode::new();
    img.set_id("rtl_chevron_img");
    img.set_type(NodeType::Image);
    img.set_url("/chevron.svg");
    img.set_mirror_in_rtl(true);
    root.children_mut().push(img);

    let mut svg = UINode::new();
    svg.set_id("rtl_chevron_svg");
    svg.set_type(NodeType::Svg);
    svg.set_mirror_in_rtl(true);
    root.children_mut().push(svg);

    screen.set_root(root);

    let mut reg = crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development);
    reg.extract_rules_from_upb_screen(&screen.as_view());
    // Logical-only padding/margin/radius must not register spurious 0px physical rules.
    let rules = reg.get_rules();
    assert!(
        !rules.iter().any(|r| r.property == "padding" && r.value == "0px"),
        "Unexpected 0px padding rule registered: {rules:?}"
    );
    assert!(
        !rules.iter().any(|r| r.property == "margin" && r.value == "0px"),
        "Unexpected 0px margin rule registered: {rules:?}"
    );
    assert!(
        !rules.iter().any(|r| r.property == "border-radius" && r.value == "0px"),
        "Unexpected 0px border-radius rule registered: {rules:?}"
    );

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/rtl_logical_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    // Static styles are atomic classes; their declarations are in the page's CSS.
    let css = &art.inlined_css;

    assert!(html.contains(r#"id="logical_box""#), "{html}");
    assert!(html.contains(r#"dir="auto""#), "{html}");
    for decl in [
        "padding-inline-start: 12px",
        "padding-inline-end: 20px",
        "margin-inline-start: 4px",
        "margin-inline-end: 8px",
        "inset-inline-start: 10px",
        "inset-inline-end: 16px",
        "border-inline-start: 3px solid #112233",
        "border-inline-end: 1px dashed #445566",
        "border-start-start-radius: 6px",
        "border-start-end-radius: 10px",
        "border-end-start-radius: 14px",
        "border-end-end-radius: 18px",
    ] {
        assert!(css.contains(decl), "missing {decl}: {css}");
    }

    // Conflict precedence (R3.1): logical properties are emitted after physical properties.
    let pos = |decl: &str| css.find(decl).unwrap_or_else(|| panic!("missing {decl}: {css}"));
    for (phys, log) in [
        ("padding-left: 8px", "padding-inline-start: 24px"),
        ("margin-right: 4px", "margin-inline-end: 16px"),
        ("border-top-left-radius: 4px", "border-start-start-radius: 12px"),
        ("border-left: 1px solid #000000", "border-inline-start: 4px solid #ff0000"),
        ("left: 2px", "inset-inline-start: 18px"),
    ] {
        assert!(pos(log) > pos(phys), "{log} must follow {phys}: {css}");
    }

    // mirror_in_rtl emits ae-mirror-rtl class and one page CSS rule.
    assert!(html.contains("ae-mirror-rtl"), "{html}");
    assert!(
        css.contains(".ae-mirror-rtl:dir(rtl) { transform: scaleX(-1); }\n"),
        "Unexpected inlined_css: {css}"
    );
}
