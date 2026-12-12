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

use super::*;
use layout_rust_proto::{NodeType, UINode, UIScreen};
use std::collections::BTreeSet;

fn base_padding_left(css: &str) -> f32 {
    let (layer, _css, _dropped) = parse_css_to_layer(Layer::App, "app", css);
    let a = layer
        .classes()
        .iter()
        .find(|c| c.class_name().to_str().unwrap() == "a")
        .expect("class a emitted");
    a.base_style().padding().left().dp()
}

#[test]
fn test_later_shorthand_overrides_earlier_longhand() {
    assert_eq!(base_padding_left(".a { padding-left: 4px; padding: 0; }"), 0.0);
    assert_eq!(base_padding_left(".a { padding: 0; padding-left: 4px; }"), 4.0);
}

#[test]
fn test_later_rule_shorthand_overrides_earlier_rule_longhand() {
    assert_eq!(base_padding_left(".a { padding-left: 4px; } .a { padding: 2px; }"), 2.0);
    assert_eq!(base_padding_left(".a { padding: 2px; } .a { padding-left: 4px; }"), 4.0);
}

#[test]
fn test_declaration_insertion_drops_covered_properties() {
    let props = parse_declarations_to_map(
        "border-top-color: red; margin-left: 1px; border: 1px solid blue; place-items: start; align-items: end",
    );
    assert!(!props.contains_key("border-top-color"));
    assert_eq!(props.get("margin-left").map(String::as_str), Some("1px"));
    assert_eq!(props.get("align-items").map(String::as_str), Some("end"));
    assert!(props.contains_key("place-items"));
}

#[test]
fn test_style_class_carries_typed_base_and_state_styles() {
    let css = r#"
            .card { padding: 8px 16px; background-color: #ffffff; border-radius: 12px; line-height: 1.5; transition: all 0.2s; }
            .card:hover { background-color: #eeeeee; }
            .card:active { opacity: 0.8; }
            .card:focus { outline: 2px solid #0000ff; }
            .web-only { cursor: pointer; user-select: none; }
        "#;
    let (layer, _css, _dropped) = parse_css_to_layer(Layer::App, "app", css);
    let card = layer
        .classes()
        .iter()
        .find(|c| c.class_name().to_str().unwrap() == "card")
        .expect("card class emitted");

    assert!(card.has_base_style(), "base_style must be populated from the declaration block");
    let base = card.base_style();
    assert_eq!(base.padding().top().dp(), 8.0);
    assert_eq!(base.padding().left().dp(), 16.0);
    assert_eq!(base.background_color().argb(), 0xFFFFFFFF);
    assert_eq!(base.radius().top_left().dp(), 12.0);
    assert_eq!(base.text_style().line_height().percentage(), 1.5);
    // `transition` is web-only and is not lowered.
    assert!(base.css_passthrough().is_empty());

    assert!(card.has_hover_style());
    assert_eq!(card.hover_style().background_color().argb(), 0xFFEEEEEE);
    assert!(card.has_active_style());
    assert_eq!(card.active_style().opacity(), 0.8);
    assert!(card.has_focus_style());
    assert_eq!(card.focus_style().outline().width().dp(), 2.0);
    assert_eq!(card.focus_style().outline().color().argb(), 0xFF0000FF);

    // A class with only web-only declarations still has a typed `cursor`
    // (it is a real field); the untyped `user-select` is kept as a web
    // passthrough so the linker can emit it on web.
    let web_only = layer
        .classes()
        .iter()
        .find(|c| c.class_name().to_str().unwrap() == "web-only")
        .expect("web-only class emitted");
    assert!(web_only.has_base_style());
    assert_eq!(web_only.base_style().cursor().css(), "pointer");
    assert_eq!(
        web_only.base_style().css_passthrough().get("user-select").map(|v| v.to_string()),
        Some("none".to_string())
    );
}

#[test]
fn test_atomic_layer_carries_typed_styles() {
    let mut registry = AtomicStyleRegistry::new(CompilationMode::Production);
    let base_cls = registry.register_rule("padding", "16px", None, false);
    let hover_cls = registry.register_rule("background-color", "#ff0000", Some("hover"), false);
    let (layer, _css) = registry.to_style_layer();
    let find = |name: &str| {
        layer
            .classes()
            .iter()
            .find(|c| c.class_name().to_str().unwrap() == name)
            .expect("atomic class emitted")
    };
    assert_eq!(find(&base_cls).base_style().padding().top().dp(), 16.0);
    assert!(!find(&base_cls).has_hover_style());
    assert_eq!(find(&hover_cls).hover_style().background_color().argb(), 0xFFFF0000);
    assert!(!find(&hover_cls).has_base_style());
}

#[test]
fn test_atomic_registry_and_extraction() {
    let mut registry = AtomicStyleRegistry::new(CompilationMode::Production);

    let mut screen = UIScreen::new();
    screen.set_screen_id("test_screen");

    let mut root = UINode::new();
    root.set_type(NodeType::Box);
    let mut root_padding = layout_rust_proto::EdgeInsets::new();
    root_padding.top_mut().set_dp(16.0);
    root_padding.right_mut().set_dp(16.0);
    root_padding.bottom_mut().set_dp(16.0);
    root_padding.left_mut().set_dp(16.0);
    root.layout_style_mut().set_padding(root_padding);
    let mut root_bg = layout_rust_proto::ColorValue::new();
    root_bg.set_argb(0xFFFFFFFFu32);
    root.layout_style_mut().set_background_color(root_bg);
    let mut root_radius = layout_rust_proto::BorderRadiusInfo::new();
    root_radius.top_left_mut().set_dp(8.0);
    root_radius.top_right_mut().set_dp(8.0);
    root_radius.bottom_right_mut().set_dp(8.0);
    root_radius.bottom_left_mut().set_dp(8.0);
    root.layout_style_mut().set_radius(root_radius);

    let mut text_child = UINode::new();
    text_child.set_type(NodeType::Text);
    let mut child_color = layout_rust_proto::ColorValue::new();
    child_color.set_argb(0xFF333333u32);
    text_child.layout_style_mut().text_style_mut().set_color(child_color);
    text_child.layout_style_mut().text_style_mut().set_font_weight(700);
    root.children_mut().push(text_child);

    screen.set_root(root);

    // Extract atomic rules directly from UPB screen
    registry.extract_rules_from_upb_screen(&screen.as_view());

    // Emit global CSS
    let (css_out, css_hash) = registry.emit_global_css(":root { --color-surface: #fff; }");
    assert!(css_out.contains("@layer reset, tokens, components, theme, app, atomic, web, inline;"));
    assert!(css_out.contains("@layer atomic {"));
    assert!(css_out.contains(".ae_"));
    assert!(!css_hash.is_empty());
    // Every declaration the fixture sets must survive extraction. `background`
    // and `border-radius` used to be written via the flat tags that nothing
    // read, so these two assertions were previously vacuous.
    assert!(css_out.contains("padding: 16px;"));
    assert!(css_out.contains("background: #ffffff;"));
    assert!(css_out.contains("border-radius: 8px;"));
    assert!(css_out.contains("color: #333333;"));
    assert!(css_out.contains("font-weight: 700;"));
}

#[test]
fn test_frozen_registry_lookup() {
    let mut builder = AtomicStyleRegistry::new(CompilationMode::Production);
    builder.register_rule("padding", "16px", None, false);
    let frozen = builder.freeze();

    // Lookup registered rule
    assert!(frozen.lookup_class("padding", "16px").is_some());
    // Unknown rule
    assert!(frozen.lookup_class("margin", "47px").is_none());
}

#[test]
fn test_classify_unsupported_selectors() {
    assert_eq!(classify_unsupported_selector(".card > h2"), Some("Child combinator"));
    assert_eq!(classify_unsupported_selector("input + label"), Some("Adjacent sibling combinator"));
    assert_eq!(classify_unsupported_selector("h1 ~ p"), Some("General sibling combinator"));
    assert_eq!(classify_unsupported_selector(".badge::after"), Some("Pseudo-element"));
    assert_eq!(classify_unsupported_selector(".badge:before"), Some("Pseudo-element"));
    assert_eq!(
        classify_unsupported_selector(".list-item:nth-child(2n)"),
        Some("Structural/dynamic pseudo-class")
    );
    assert_eq!(
        classify_unsupported_selector(".item:first-child"),
        Some("Structural/dynamic pseudo-class")
    );
    assert_eq!(classify_unsupported_selector("div .title"), Some("Descendant combinator"));
    assert_eq!(classify_unsupported_selector("marquee"), Some("Tag selector"));
    // Supported flat, compound, states, and allowlisted tags
    assert_eq!(classify_unsupported_selector(".card"), None);
    assert_eq!(classify_unsupported_selector(".btn-primary"), None);
    assert_eq!(classify_unsupported_selector(".btn.primary"), None);
    assert_eq!(classify_unsupported_selector(".card:hover"), None);
    assert_eq!(classify_unsupported_selector("button:active"), None);
    assert_eq!(classify_unsupported_selector("h1"), None);
    assert_eq!(classify_unsupported_selector("p"), None);
    assert_eq!(classify_unsupported_selector("button"), None);
    assert_eq!(classify_unsupported_selector("form"), None);
    assert_eq!(classify_unsupported_selector("table"), None);
    assert_eq!(classify_unsupported_selector("tr"), None);
    assert_eq!(classify_unsupported_selector("th"), None);
    assert_eq!(classify_unsupported_selector("td"), None);
}

#[test]
fn test_parse_selector_targets() {
    assert_eq!(parse_selector_target(".card"), Some(("card".to_string(), None)));
    assert_eq!(parse_selector_target(".card:hover"), Some(("card".to_string(), Some("hover"))));
    assert_eq!(parse_selector_target(".card:active"), Some(("card".to_string(), Some("active"))));
    assert_eq!(parse_selector_target(".card:focus"), Some(("card".to_string(), Some("focus"))));
    assert_eq!(
        parse_selector_target(".btn.primary"),
        Some(("ae_compound_btn_primary".to_string(), None))
    );
    assert_eq!(
        parse_selector_target(".primary.btn"),
        Some(("ae_compound_btn_primary".to_string(), None))
    );
    assert_eq!(
        parse_selector_target(".btn.primary:hover"),
        Some(("ae_compound_btn_primary".to_string(), Some("hover")))
    );
    assert_eq!(parse_selector_target("h1"), Some(("h1".to_string(), None)));
    assert_eq!(parse_selector_target("h3:hover"), Some(("h3".to_string(), Some("hover"))));
    assert_eq!(parse_selector_target("p"), Some(("p".to_string(), None)));
    assert_eq!(parse_selector_target("code"), Some(("code".to_string(), None)));
    assert_eq!(parse_selector_target("pre"), Some(("pre".to_string(), None)));
    assert_eq!(parse_selector_target("strong"), Some(("strong".to_string(), None)));
    assert_eq!(parse_selector_target("blockquote"), Some(("blockquote".to_string(), None)));
    assert_eq!(parse_selector_target("hr"), Some(("hr".to_string(), None)));
    assert_eq!(parse_selector_target("button"), Some(("button".to_string(), None)));
    assert_eq!(
        parse_selector_target("button:active"),
        Some(("button".to_string(), Some("active")))
    );
    assert_eq!(parse_selector_target("form"), Some(("form".to_string(), None)));
    assert_eq!(parse_selector_target("table"), Some(("table".to_string(), None)));
    assert_eq!(parse_selector_target("tr"), Some(("tr".to_string(), None)));
    assert_eq!(parse_selector_target("th"), Some(("th".to_string(), None)));
    assert_eq!(parse_selector_target("td"), Some(("td".to_string(), None)));
    assert_eq!(parse_selector_target("marquee"), None);
    assert_eq!(parse_selector_target(".card > h3"), None);
}

#[test]
fn test_generate_suggestion_hints() {
    let hint_input = generate_suggestion_hint("input[type=\"text\"]", false).unwrap();
    assert!(hint_input.contains(".text-input"));

    let hint_comb = generate_suggestion_hint(".card > .title", false).unwrap();
    assert!(hint_comb.contains(".card-title"));

    let hint_pseudo = generate_suggestion_hint(".badge::after", false).unwrap();
    assert!(hint_pseudo.contains("Pseudo-elements are not rendered on mobile"));
}

#[test]
fn test_compound_and_state_transcoding() {
    let raw_css = r#"
            .btn.primary {
                background: #1a73e8;
            }
            .card:hover {
                background: #f1f3f4;
            }
            .btn.primary:active {
                background: #1557b0;
            }
        "#;
    let result =
        parse_and_transcode_css_with_profile(raw_css, "test_hash", CompilerProfile::Parity);
    assert_eq!(result.dropped_rules.len(), 0);
    assert!(result.canonical_css.contains(".btn.primary"));
    assert!(result.canonical_css.contains(".card:hover"));
    assert!(result.canonical_css.contains(".btn.primary:active"));

    let class_names: Vec<String> =
        result.proto_stylesheet.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(class_names.contains(&"ae_compound_btn_primary".to_string()));
    assert!(class_names.contains(&"card".to_string()));
}

#[test]
fn test_allowed_headings_clean_compilation() {
    let raw_css = r#"
            h1 {
                font-size: 32px;
                color: #202124;
            }
            p {
                font-size: 16px;
            }
        "#;
    let result_warn =
        parse_and_transcode_css_with_profile(raw_css, "test_hash", CompilerProfile::Parity);
    assert_eq!(result_warn.dropped_rules.len(), 0);
    assert!(result_warn.canonical_css.contains("h1"));
    assert!(result_warn.canonical_css.contains("p"));

    let class_names: Vec<String> =
        result_warn.proto_stylesheet.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(class_names.contains(&"h1".to_string()));
    assert!(class_names.contains(&"p".to_string()));

    let result_error =
        parse_and_transcode_css_with_profile(raw_css, "test_hash", CompilerProfile::Strict);
    assert_eq!(result_error.dropped_rules.len(), 0);
}

#[test]
fn test_linear_gradient_parsing() {
    let css = ".shimmer { background: linear-gradient(90deg, var(--color-surface-container) 25%, var(--color-surface-subtle) 50%, var(--color-surface-container) 75%); }";
    let rules = parse_css(css);
    let shimmer = rules.get(".shimmer").unwrap();
    let bg = shimmer.get("background").unwrap();
    assert!(bg.ends_with(')'), "Parsed background should end with ')': {}", bg);
}

#[test]
fn test_parse_and_transcode_dropped_css() {
    let raw_css = r#"
            .valid-class {
                color: #1a73e8;
            }
            .card > h3 {
                font-size: 20px;
            }
            .badge::after {
                content: "•";
            }
        "#;
    let result =
        parse_and_transcode_css_with_profile(raw_css, "test_hash", CompilerProfile::Parity);
    assert_eq!(result.dropped_rules.len(), 2);
    assert!(result.dropped_css_content.contains("Aether CSS Transcoder: Dropped Selectors Report"));
    assert!(result.dropped_css_content.contains(".card > h3"));
    assert!(result.dropped_css_content.contains(".badge::after"));
    assert!(result.dropped_css_content.contains("Suggestion:"));
}

#[test]
fn test_atomic_registry_accumulation_and_emit_global_css() {
    let mut reg1 = AtomicStyleRegistry::new(CompilationMode::Production);
    let mut reg2 = AtomicStyleRegistry::new(CompilationMode::Production);

    let mut node1 = UINode::new();
    node1.set_type(NodeType::Box);
    let mut node1_padding = layout_rust_proto::EdgeInsets::new();
    node1_padding.top_mut().set_dp(24.0);
    node1_padding.right_mut().set_dp(24.0);
    node1_padding.bottom_mut().set_dp(24.0);
    node1_padding.left_mut().set_dp(24.0);
    node1.layout_style_mut().set_padding(node1_padding);
    let mut bg = layout_rust_proto::ColorValue::new();
    bg.set_argb(0xFF1A73E8u32);
    node1.layout_style_mut().set_background_color(bg);

    let mut node2 = UINode::new();
    node2.set_type(NodeType::Text);
    node2.layout_style_mut().text_style_mut().font_size_mut().set_dp(32.0);
    let mut node2_color = layout_rust_proto::ColorValue::new();
    node2_color.set_argb(0xFF202124u32);
    node2.layout_style_mut().text_style_mut().set_color(node2_color);

    reg1.extract_rules_from_upb_node(&node1.as_view(), None);
    reg2.extract_rules_from_upb_node(&node2.as_view(), None);

    // Merge reg2 into reg1
    reg1.merge(&reg2);
    assert_eq!(reg1.rules.len(), 4);

    let (emitted_css, hash) = reg1.emit_global_css("/* base app css */");
    assert!(!hash.is_empty());
    assert!(
        emitted_css.contains("@layer reset, tokens, components, theme, app, atomic, web, inline;")
    );
    assert!(emitted_css.contains("@layer atomic {"));
    assert!(emitted_css.contains("padding: 24px;"));
    assert!(emitted_css.contains("background: #1a73e8;"));
    assert!(emitted_css.contains("font-size: 32px;"));
    assert!(emitted_css.contains("color: #202124;"));
}

#[test]
fn test_frozen_registry_warm_recompile_hit_and_miss() {
    let mut builder = AtomicStyleRegistry::new(CompilationMode::Production);
    builder.register_rule("padding", "16px", None, false);
    builder.register_rule("display", "flex", None, false);
    let frozen = builder.freeze();

    assert!(frozen.lookup_class("padding", "16px").is_some());
    assert!(frozen.lookup_class("display", "flex").is_some());
    assert!(frozen.lookup_class("margin", "47px").is_none());
}

#[test]
fn test_layer_unwrapping_and_at_rule_dropping() {
    let css_input = r#"
            @layer reset, tokens, components, app, atomic;

            @layer core {
                * {
                    box-sizing: border-box;
                }
            }

            @layer app {
                .tutorial-btn {
                    display: inline-flex;
                    padding: 10px 16px;
                }
                .tutorial-card-interactive {
                    padding: 16px;
                    border-radius: 8px;
                }
                .tutorial-card-interactive:hover {
                    box-shadow: 0 4px 6px rgba(0,0,0,0.1);
                }
            }

            @media (max-width: 768px) {
                .tutorial-btn {
                    padding: 6px 10px;
                }
            }
        "#;

    let res =
        parse_and_transcode_css_with_profile(css_input, "layer_hash_1", CompilerProfile::Parity);

    // Assert classes from @layer app were successfully parsed and preserved
    assert!(res.canonical_css.contains(".tutorial-btn {"));
    assert!(res.canonical_css.contains("display: inline-flex;"));
    assert!(res.canonical_css.contains(".tutorial-card-interactive {"));
    assert!(res.canonical_css.contains(".tutorial-card-interactive:hover {"));

    let class_names: Vec<String> =
        res.proto_stylesheet.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(class_names.contains(&"tutorial-btn".to_string()));
    assert!(class_names.contains(&"tutorial-card-interactive".to_string()));

    // The @media rule is kept, tagged with its query; the universal selector is dropped
    // with a recommendation.
    let media: Vec<(String, String)> = res
        .proto_stylesheet
        .classes()
        .iter()
        .filter(|c| !c.media().is_empty())
        .map(|c| (c.class_name().to_string(), c.media().to_string()))
        .collect();
    assert!(media.contains(&("tutorial-btn".to_string(), "(max-width:768px)".to_string())));
    let dropped_selectors: Vec<String> =
        res.dropped_rules.iter().map(|r| r.selector.clone()).collect();
    assert!(!dropped_selectors.iter().any(|s| s.starts_with("@media")));
    assert!(dropped_selectors.contains(&"*".to_string()));
    assert!(res.canonical_css.contains("@media (max-width:768px) {"));
}

#[test]
fn test_write_style_assets_to_disk_with_layer_app() {
    let temp_dir = std::env::temp_dir().join(format!(
        "aether_styles_test_{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let css_content = r#"
            @layer reset, tokens, components, app, atomic;

            @layer app {
                .tutorial-btn {
                    display: inline-flex;
                    padding: 10px 16px;
                }
            }
        "#;
    let css_hash = "abcdef12";

    write_style_assets_to_disk(&temp_dir, css_content, css_hash).unwrap();

    let hash_css = temp_dir.join("aether.abcdef12.css");
    let latest_css = temp_dir.join("aether.latest.css");
    let hash_pb = temp_dir.join("styles.abcdef12.pb");
    let latest_pb = temp_dir.join("styles.latest.pb");

    assert!(hash_css.exists());
    assert!(latest_css.exists());
    // Native style tables are produced by the bundler's style linker,
    // not by the web CSS writer.
    assert!(!hash_pb.exists());
    assert!(!latest_pb.exists());

    let css_read = std::fs::read_to_string(&hash_css).unwrap();
    assert!(css_read.contains("@layer app {"));
    assert!(css_read.contains(".tutorial-btn {"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_distinct_layers_in_proto_stylesheet() {
    let mut registry = AtomicStyleRegistry::new(CompilationMode::Production);
    registry.register_rule("padding", "24px", None, false);
    registry.register_rule("margin", "12px", None, false);

    let temp_dir = std::env::temp_dir().join(format!(
        "aether_bundle_test_{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let app_theme_file = temp_dir.join("theme.css");
    std::fs::write(
        &app_theme_file,
        r#"
            .tutorial-btn {
                display: inline-flex;
                padding: 10px 16px;
            }
            .tutorial-card {
                padding: 24px;
                border-radius: 8px;
            }
        "#,
    )
    .unwrap();

    let bundle = build_global_style_bundle(
        &["theme.css".to_string()],
        Some(&temp_dir),
        Some(":root { --primary: #4f46e5; }"),
        &registry,
        CompilerProfile::Parity,
    );

    // 1. Verify Web Stylesheet contains all 5 cascade layers
    assert!(bundle
        .global_css_content
        .contains("@layer reset, tokens, components, theme, app, atomic, web, inline;"));
    assert!(bundle.global_css_content.contains("@layer reset {"));
    assert!(bundle.global_css_content.contains("@layer tokens {"));
    assert!(bundle.global_css_content.contains("@layer components {"));
    assert!(bundle.global_css_content.contains("@layer app {"));
    assert!(bundle.global_css_content.contains("@layer atomic {"));
    // App class rules reach the web as atomic classes resolved at SSR.
    assert!(!bundle.global_css_content.contains(".tutorial-btn {"));

    // 2. Verify in-memory Protobuf StyleSheet contains distinct layers
    let layers = bundle.proto_stylesheet.layers();
    // The documentation shell's look is in the theme layer (the app has no `theme.css`).
    assert_eq!(layers.len(), 3);
    assert_eq!(layers.get(0).unwrap().layer(), Layer::Components);
    assert_eq!(layers.get(0).unwrap().layer_name(), "components");
    assert_eq!(layers.get(1).unwrap().layer(), Layer::Theme);
    assert_eq!(layers.get(1).unwrap().layer_name(), "theme");
    assert_eq!(layers.get(2).unwrap().layer(), Layer::App);
    assert_eq!(layers.get(2).unwrap().layer_name(), "app");

    let atomic_layers = bundle.atomic_proto_stylesheet.layers();
    assert_eq!(atomic_layers.len(), 1);
    assert_eq!(atomic_layers.get(0).unwrap().layer(), Layer::Atomic);
    assert_eq!(atomic_layers.get(0).unwrap().layer_name(), "atomic");

    // Verify class origin layer tags
    for cls in layers.get(2).unwrap().classes() {
        assert_eq!(cls.layer(), Layer::App);
    }
    for cls in atomic_layers.get(0).unwrap().classes() {
        assert_eq!(cls.layer(), Layer::Atomic);
    }

    // Verify zero browser/HTML reset tags in Protobuf
    let class_names: Vec<String> =
        bundle.proto_stylesheet.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(!class_names.contains(&"body".to_string()));
    assert!(!class_names.contains(&"html".to_string()));
    assert!(!class_names.contains(&"*".to_string()));

    // 3. Test disk serialization
    write_style_bundle_to_disk(&temp_dir, &bundle).unwrap();
    let hash_css = temp_dir.join(format!("aether.{}.css", bundle.global_css_hash));
    let hash_atomic_pb = temp_dir.join(format!("aether.atomic.{}.pb", bundle.global_css_hash));
    // The native `StyleTable` is the bundler's (it links routes against the rules).
    let hash_styles_pb = temp_dir.join(format!("styles.{}.pb", bundle.global_css_hash));
    assert!(hash_css.exists());
    assert!(hash_atomic_pb.exists());
    assert!(!hash_styles_pb.exists());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_compound_class_selectors_web_and_mobile() {
    let raw_css = r#"
            .ae-scroll.ae-col {
                display: block;
                overflow-x: hidden;
                overflow-y: auto;
            }
            .ae-box.ae-center {
                display: flex;
                align-items: center;
                justify-content: center;
            }
        "#;
    let (layer, canonical_css, drops) = parse_css_to_layer_with_profile(
        Layer::Components,
        "components",
        raw_css,
        CompilerProfile::Parity,
    );
    assert!(drops.is_empty());

    // Web canonical CSS must preserve the real multi-class compound selector
    assert!(canonical_css.contains(".ae-scroll.ae-col {"));
    assert!(canonical_css.contains("overflow-y: auto;"));
    assert!(canonical_css.contains(".ae-box.ae-center {"));
    assert!(!canonical_css.contains(".ae_compound_"));

    // Mobile Protobuf StyleLayer must contain the flattened identifier
    let class_names: Vec<String> =
        layer.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(class_names.contains(&"ae_compound_ae-col_ae-scroll".to_string()));
    assert!(class_names.contains(&"ae_compound_ae-box_ae-center".to_string()));
}

#[test]
fn test_atomic_registry_from_tokens_json() {
    let tokens_json = r##"{
            "color": {
                "surface": { "$value": "#ffffff" },
                "primary": { "$value": "#4f46e5" }
            },
            "space": {
                "sm": { "$value": "8px" },
                "md": { "$value": "16px" }
            },
            "shadow": {
                "1": { "$value": "0 1px 3px rgba(0,0,0,0.1)" }
            }
        }"##;

    let mut registry = AtomicStyleRegistry::new(CompilationMode::Production);
    registry.from_tokens_json(tokens_json);
    let frozen = registry.freeze();

    assert!(frozen.lookup_class("background-color", "var(--color-primary)").is_some());
    assert!(frozen.lookup_class("color", "var(--color-surface)").is_some());
    assert!(frozen.lookup_class("padding", "var(--space-sm)").is_some());
    assert!(frozen.lookup_class("padding", "8px").is_some());
    assert!(frozen.lookup_class("box-shadow", "var(--shadow-1)").is_some());
    assert!(frozen.lookup_class("box-shadow", "0 1px 3px rgba(0,0,0,0.1)").is_some());
}

#[test]
fn test_atomic_registry_from_css_content() {
    let css_content = r#"
            @layer atomic {
                .ae_padding_16px { padding: 16px; }
                .ae_box_shadow_sh1 { box-shadow: var(--shadow-1); }
            }
        "#;
    let frozen = FrozenAtomicRegistry::from_css_content(css_content, CompilationMode::Production);
    assert!(frozen.lookup_class("padding", "16px").is_some());
    assert!(frozen.lookup_class("box-shadow", "var(--shadow-1)").is_some());
}

#[test]
fn test_phase3_and_phase4_tag_selectors() {
    let tag_selectors = [
        "div", "section", "article", "header", "footer", "main", "nav", "aside", "address",
        "hgroup", "search", "a",
    ];
    for tag in tag_selectors {
        assert_eq!(map_allowed_tag_selector(tag), Some(tag));
        let (target, pseudo) = parse_selector_target(tag).expect("should parse target");
        assert_eq!(target, tag);
        assert_eq!(pseudo, None);
    }

    let css = r#"
            section {
                padding: 16px;
            }
            main {
                display: flex;
            }
            a {
                color: #4f46e5;
                text-decoration: none;
            }
        "#;
    let (layer, canonical_css, drops) = parse_css_to_layer_with_profile(
        Layer::Components,
        "components",
        css,
        CompilerProfile::Parity,
    );
    assert!(drops.is_empty());
    assert!(canonical_css.contains("section {"));
    assert!(canonical_css.contains("main {"));
    assert!(canonical_css.contains("a {"));

    let class_names: Vec<String> =
        layer.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(class_names.contains(&"section".to_string()));
    assert!(class_names.contains(&"main".to_string()));
    assert!(class_names.contains(&"a".to_string()));
}

#[test]
fn test_keyframes_and_animation_compilation() {
    let css = r#"
            @keyframes custom-pulse {
                0%, 100% {
                    opacity: 1;
                }
                50% {
                    opacity: 0.4;
                }
            }

            .my-shimmer {
                animation: custom-pulse 1.5s ease-in-out infinite alternate;
            }

            .animate-spin {
                animation: ae-spin 1s linear infinite;
            }
        "#;

    let (layer, canonical_css, drops) =
        parse_css_to_layer_with_profile(Layer::App, "app", css, CompilerProfile::Parity);
    assert!(drops.is_empty());
    assert!(canonical_css.contains(".my-shimmer"));
    assert!(canonical_css.contains("@keyframes custom-pulse"));

    let shimmer_cls =
        layer.classes().iter().find(|c| c.class_name() == "my-shimmer").expect("my-shimmer found");
    assert!(shimmer_cls.has_animation());
    let anim = shimmer_cls.animation();
    assert_eq!(anim.name(), "custom-pulse");
    assert_eq!(anim.duration_ms(), 1500);
    assert_eq!(anim.curve(), "ease-in-out");
    assert_eq!(anim.repeat_mode(), AnimationRepeatMode::Infinite);
    assert_eq!(anim.direction(), AnimationDirection::Alternate);
    assert_eq!(anim.tracks().len(), 1);
    let track0 = anim.tracks().get(0).unwrap();
    assert_eq!(track0.property(), AnimatedPropertyType::AnimatedPropertyOpacity);
    assert_eq!(track0.stops().len(), 3);
    assert_eq!(track0.stops().get(0).unwrap().float_value(), 1.0);
    assert_eq!(track0.stops().get(1).unwrap().float_value(), 0.4);
    assert_eq!(track0.stops().get(2).unwrap().float_value(), 1.0);

    let spin_cls = layer
        .classes()
        .iter()
        .find(|c| c.class_name() == "animate-spin")
        .expect("animate-spin found");
    assert!(spin_cls.has_animation());
    let spin_anim = spin_cls.animation();
    assert_eq!(spin_anim.name(), "ae-spin");
    assert_eq!(spin_anim.duration_ms(), 1000);
    assert_eq!(spin_anim.tracks().len(), 1);
    assert_eq!(
        spin_anim.tracks().get(0).unwrap().property(),
        AnimatedPropertyType::AnimatedPropertyRotationDeg
    );
}

#[test]
fn test_interactive_widgets_tag_selectors() {
    let css = r#"
            details {
                display: block;
            }
            summary {
                display: flex;
            }
            dialog {
                border-radius: 12px;
            }
            progress {
                height: 8px;
            }
            meter {
                height: 8px;
            }
        "#;
    let (layer, _canonical_css, drops) =
        parse_css_to_layer_with_profile(Layer::App, "app", css, CompilerProfile::Strict);
    assert!(drops.is_empty());
    let class_names: Vec<String> =
        layer.classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(class_names.contains(&"details".to_string()));
    assert!(class_names.contains(&"summary".to_string()));
    assert!(class_names.contains(&"dialog".to_string()));
    assert!(class_names.contains(&"progress".to_string()));
    assert!(class_names.contains(&"meter".to_string()));
}

#[test]
fn framework_findings_are_not_the_apps() {
    // Under `strict` an app build fails on any of its own findings, so the
    // framework layer's findings must never be in the app's list.
    let registry = AtomicStyleRegistry::new(CompilationMode::Development);
    let temp_dir =
        std::env::temp_dir().join(format!("aether_framework_findings_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(temp_dir.join("theme.css"), ".ok { padding: 8px; }\n").unwrap();

    let bundle = build_global_style_bundle_with_config(
        &["theme.css".to_string()],
        Some(&temp_dir),
        None,
        &registry,
        CompilerProfile::Strict,
        &FrameworkStylesConfig::default(),
    );
    let _ = std::fs::remove_dir_all(&temp_dir);

    assert!(
        bundle.diagnostics.is_empty(),
        "the app's clean stylesheet has findings: {:?}",
        bundle.diagnostics.iter().map(|d| (&d.code, &d.file_path, &d.message)).collect::<Vec<_>>()
    );
    // The framework's own findings stay in their own list, which its
    // stylesheets keep empty (`framework_stylesheets_are_strict_clean`).
    assert!(
        bundle.framework_diagnostics.is_empty(),
        "{:?}",
        bundle
            .framework_diagnostics
            .iter()
            .map(|d| (&d.code, &d.file_path, d.span.line, &d.message))
            .collect::<Vec<_>>()
    );
    assert!(bundle.global_css_content.contains("@layer components {"));
    // App class rules reach the web as atomic classes resolved at SSR, not as
    // authored rules in the global sheet.
    assert!(!bundle.global_css_content.contains(".ok {"));
    assert!(bundle
        .proto_stylesheet
        .layers()
        .iter()
        .any(|l| l.classes().iter().any(|c| c.class_name().to_str() == Ok("ok"))));
}

/// Every rule in the framework's cross-platform stylesheets reaches Android and iOS:
/// none is dropped for an unsupported selector, and no declaration draws a finding,
/// under the `Strict` profile. A web-only rule belongs in `*.web.css`.
#[test]
fn framework_stylesheets_are_strict_clean() {
    for (path, css) in [
        (AETHER_BASE_CSS_SOURCE, crate::get_aether_base_css()),
        (AETHER_COMPONENTS_CSS_SOURCE, crate::get_aether_components_css()),
        (AETHER_DOCS_CSS_SOURCE, crate::get_aether_docs_css()),
        (AETHER_DOCS_THEME_CSS_SOURCE, crate::get_aether_docs_theme_css()),
    ] {
        let mut sink = DiagnosticSink::new();
        let (_, _, drops) = parse_css_to_layer_with_sink(
            Layer::Components,
            "components",
            css,
            CompilerProfile::Strict,
            path,
            &mut sink,
        );
        let findings: Vec<String> = sink
            .diagnostics
            .iter()
            .map(|d| format!("{path}:{}: [{}] {}", d.span.line, d.code, d.message))
            .chain(drops.iter().map(|r| format!("{path}: dropped '{}' ({})", r.selector, r.reason)))
            .collect();
        assert!(findings.is_empty(), "{} finding(s):\n{}", findings.len(), findings.join("\n"));
    }
}

/// `build_global_style_bundle_with_config` parses the framework files one at a time
/// and concatenates their layers, which equals parsing one sheet only while no
/// selector is defined in both.
#[test]
fn framework_stylesheets_define_disjoint_selectors() {
    let names = |css: &str| -> BTreeSet<String> {
        let (layer, _, _) = parse_css_to_layer_with_sink(
            Layer::Components,
            "components",
            css,
            CompilerProfile::Permissive,
            "",
            &mut DiagnosticSink::new(),
        );
        layer
            .classes()
            .iter()
            .map(|c| {
                format!(
                    "{}@{}",
                    c.class_name().to_str().unwrap_or_default(),
                    c.media().to_str().unwrap_or_default()
                )
            })
            .collect()
    };
    let base = names(crate::get_aether_base_css());
    let components = names(crate::get_aether_components_css());
    let docs = names(crate::get_aether_docs_css());
    for (a_name, a, b_name, b) in [
        ("aether-base.css", &base, "aether-components.css", &components),
        ("aether-base.css", &base, "aether-docs.css", &docs),
        ("aether-components.css", &components, "aether-docs.css", &docs),
    ] {
        let shared: Vec<&String> = a.intersection(b).collect();
        assert!(shared.is_empty(), "defined in both {a_name} and {b_name}: {shared:?}");
    }
}

/// All colors in the cross-platform framework stylesheets reference design tokens
/// (`var(--color-*)`) rather than hardcoded `#hex` or `rgb()`/`rgba()` literals.
#[test]
fn framework_stylesheets_use_design_tokens_not_raw_colors() {
    for (path, css) in [
        (AETHER_BASE_CSS_SOURCE, crate::get_aether_base_css()),
        (AETHER_COMPONENTS_CSS_SOURCE, crate::get_aether_components_css()),
        (AETHER_DOCS_CSS_SOURCE, crate::get_aether_docs_css()),
        (AETHER_DOCS_THEME_CSS_SOURCE, crate::get_aether_docs_theme_css()),
    ] {
        let rules = parse_css(css);
        for (sel, props) in &rules {
            for (prop, val) in props {
                assert!(
                    !val.contains('#') && !val.contains("rgb(") && !val.contains("rgba("),
                    "{path}: `{sel} {{ {prop}: {val} }}` uses a raw color literal instead of a `var(--color-*)` token"
                );
            }
        }
    }
}

#[test]
fn test_framework_styles_layer_filtering() {
    let registry = AtomicStyleRegistry::new(CompilationMode::Development);

    // 1. Default config: all layers present
    let res_default = build_global_style_bundle_with_config(
        &[],
        None,
        Some(":root { --ae-color-primary: #1a73e8; }"),
        &registry,
        CompilerProfile::Parity,
        &FrameworkStylesConfig::default(),
    );
    assert!(res_default.global_css_content.contains("@layer reset"));
    assert!(res_default.global_css_content.contains("@layer tokens"));
    assert!(res_default.global_css_content.contains("@layer components"));
    assert!(res_default.global_css_content.contains(".ae-stack"));
    assert!(res_default.global_css_content.contains(".ae-button"));

    // 2. Google Search minimal: reset: false, tokens: false, components: false, base: true
    let mut minimal_cfg = FrameworkStylesConfig::default();
    minimal_cfg.reset = false;
    minimal_cfg.tokens = false;
    minimal_cfg.components = false;
    minimal_cfg.base = true;

    let res_min = build_global_style_bundle_with_config(
        &[],
        None,
        Some(":root { --ae-color-primary: #1a73e8; }"),
        &registry,
        CompilerProfile::Parity,
        &minimal_cfg,
    );
    assert!(!res_min.global_css_content.contains("@layer reset {"));
    assert!(!res_min.global_css_content.contains("@layer tokens {"));
    assert!(res_min.global_css_content.contains(".ae-stack"));
    assert!(!res_min.global_css_content.contains(".ae-button-primary"));
    assert!(!res_min.global_css_content.contains(".ae-dialog-card"));
    assert!(!res_min.global_css_content.contains("dialog[open]"));

    // 3. Omit both base and components
    let mut no_comp_cfg = FrameworkStylesConfig::default();
    no_comp_cfg.base = false;
    no_comp_cfg.components = false;
    let res_no_comp = build_global_style_bundle_with_config(
        &[],
        None,
        None,
        &registry,
        CompilerProfile::Parity,
        &no_comp_cfg,
    );
    assert!(!res_no_comp.global_css_content.contains(".ae-stack"));
    assert!(!res_no_comp.global_css_content.contains(".ae-button"));

    // 4. The documentation shell's styles: kept unless `docs` is off, and the page root reserves
    //    its scrollbar gutter either way.
    assert!(res_default.global_css_content.contains("header.ae-doc-nav-bar"));
    assert!(res_default.global_css_content.contains(".ae-doc-body"));
    assert!(res_default.global_css_content.contains("scrollbar-gutter: stable"));
    let mut no_docs_cfg = FrameworkStylesConfig::default();
    no_docs_cfg.docs = Some(false);
    let res_no_docs = build_global_style_bundle_with_config(
        &[],
        None,
        None,
        &registry,
        CompilerProfile::Parity,
        &no_docs_cfg,
    );
    assert!(!res_no_docs.global_css_content.contains("ae-doc-nav-bar"));
    assert!(!res_no_docs.global_css_content.contains(".ae-doc-body"));
    assert!(!res_no_docs.global_css_content.contains(".markdown-body"));
    assert!(res_no_docs.global_css_content.contains("scrollbar-gutter: stable"));
}

#[test]
fn test_parse_css_to_layer_preserves_root_selector() {
    let css = r#"
            :root {
                --color-primary: #4f46e5;
                --color-focus-ring: #818cf8;
            }
            .btn {
                background: var(--color-primary);
            }
        "#;
    let (_layer, canonical_css, drops) =
        parse_css_to_layer_with_profile(Layer::App, "app", css, CompilerProfile::Parity);
    assert!(drops.is_empty());
    assert!(canonical_css.contains(":root {"));
    assert!(!canonical_css.contains("\n. {"));
    assert!(canonical_css.contains("--color-primary: #4f46e5;"));
    assert!(canonical_css.contains(".btn {"));
}

#[test]
fn test_css_root_selector_emits_diagnostic_with_exact_line() {
    let css = r#"/* Header comment */
@layer app {
    /* Token override block */
    :root {
        --color-primary: #4f46e5;
        --color-focus-ring: #818cf8;
    }
    .btn {
        background: var(--color-primary);
    }
}
"#;
    let mut sink = DiagnosticSink::new();
    let (_layer, canonical_css, drops) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Parity,
        "global.css",
        &mut sink,
    );

    // Web parity: rules are preserved in CSS
    assert!(canonical_css.contains(":root {"));
    assert!(drops.is_empty());

    // Diagnostic sink captures AE5001 warning with exact line number!
    assert_eq!(sink.warning_count(), 1);
    let diag = &sink.diagnostics()[0];
    assert_eq!(diag.code, "AE5001");
    assert_eq!(diag.severity, DiagnosticSeverity::Warning);
    assert_eq!(diag.span.line, 4); // Line 4 in the css snippet!
    assert!(diag.span.snippet.contains(":root"));
    assert!(diag.suggested_fix.as_ref().unwrap().contains("tokens.json"));
}

#[test]
fn test_css_unsupported_combinator_emits_ae5002_with_exact_line() {
    let css = r#".card {
    padding: 16px;
}

.card > h2 {
    font-size: 20px;
}
"#;
    let mut sink = DiagnosticSink::new();
    let (_layer, _canonical_css, drops) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Parity,
        "app.css",
        &mut sink,
    );

    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].selector, ".card > h2");
    assert_eq!(sink.warning_count(), 1);
    let diag = &sink.diagnostics()[0];
    assert_eq!(diag.code, "AE5002");
    assert_eq!(diag.span.line, 5); // Line 5 in the css snippet!
    assert!(diag.span.snippet.contains(".card > h2"));
}

#[test]
fn test_css_unsupported_at_rule_emits_ae5004_with_exact_line() {
    let css = r#"/* Global styles */

@supports (display: grid) {
    .sidebar {
        display: block;
    }
}
"#;
    let mut sink = DiagnosticSink::new();
    let (_layer, _canonical_css, drops) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Parity,
        "layout.css",
        &mut sink,
    );

    assert_eq!(drops.len(), 1);
    assert_eq!(sink.warning_count(), 1);
    let diag = &sink.diagnostics()[0];
    assert_eq!(diag.code, "AE5004");
    assert_eq!(diag.span.line, 3); // Line 3 in the css snippet!
    assert!(diag.span.snippet.contains("@supports"));
}

#[test]
fn test_media_rules_are_tagged_with_their_query() {
    let css = r#".card { padding: 8px; }
@media (min-width: 600px) {
    .card { padding: 16px; }
    .card:hover { opacity: 0.9; }
    @media (orientation: landscape) {
        .card { margin: 4px; }
    }
}
@media screen {
    .title { color: #111111; }
}
@media (hover: hover) {
    .card { padding-top: 2px; }
}
@media print {
    .card { width: 10em; }
}
@media (min-width: 40em) {
    .card { padding: 3px; }
}
"#;
    let mut sink = DiagnosticSink::new();
    let (layer, canonical_css, drops) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Parity,
        "layout.css",
        &mut sink,
    );
    assert!(drops.is_empty(), "{drops:?}");
    let classes: Vec<(String, String, bool)> = layer
        .classes()
        .iter()
        .map(|c| (c.class_name().to_string(), c.media().to_string(), c.has_hover_style()))
        .collect();
    assert_eq!(
        classes,
        vec![
            ("card".to_string(), String::new(), false),
            ("card".to_string(), "(min-width:600px)".to_string(), true),
            (
                "card".to_string(),
                "(min-width:600px) and (orientation:landscape)".to_string(),
                false
            ),
            ("title".to_string(), String::new(), false),
            ("card".to_string(), "(hover:hover)".to_string(), false),
            ("card".to_string(), "print".to_string(), false),
            ("card".to_string(), "(min-width:40em)".to_string(), false),
        ]
    );
    let media = layer.classes().get(1).unwrap();
    assert_eq!(media.base_style().padding().top().dp(), 16.0);
    // Lowerable queries are silent; the others say what mobile does with them, at their line.
    let codes: Vec<(String, usize)> =
        sink.diagnostics().iter().map(|d| (d.code.to_string(), d.span.line)).collect();
    assert_eq!(
        codes,
        vec![("AE1054".to_string(), 12), ("AE5004".to_string(), 15), ("AE1055".to_string(), 18)]
    );
    assert!(canonical_css.contains("@media (min-width:600px) {"));
    assert!(canonical_css.contains("@media print {"));
    // The app layer's web CSS keeps no class rules, inside @media or not.
    let stripped = strip_class_rules(&canonical_css);
    assert!(!stripped.contains(".card"), "{stripped}");
}

#[test]
fn test_css_strict_profile_escalates_to_errors() {
    let css = r#":root {
    --brand-color: #ff0000;
}
.card > .title {
    color: var(--brand-color);
}
"#;
    let mut sink = DiagnosticSink::new();
    let (_layer, _canonical_css, drops) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Strict,
        "strict.css",
        &mut sink,
    );

    assert_eq!(drops.len(), 1); // .card > .title dropped
    assert_eq!(sink.error_count(), 2); // :root + combinator both errors!
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE5001" && d.severity == DiagnosticSeverity::Error));
    assert!(sink
        .diagnostics()
        .iter()
        .any(|d| d.code == "AE5002" && d.severity == DiagnosticSeverity::Error));
}

#[test]
fn unknown_design_token_without_fallback_emits_ae5008() {
    let css = r#".card {
    background-color: var(--color-primari);
    color: var(--color-primary);
    border-color: var(--brand-custom, #123456);
    outline-color: var(--brand-a, var(--brand-b, #654321));
}
"#;
    let mut sink = DiagnosticSink::new();
    let (_layer, _canonical_css, drops) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Parity,
        "theme.css",
        &mut sink,
    );
    assert!(drops.is_empty());
    assert_eq!(sink.warning_count(), 1, "{:?}", sink.diagnostics());
    let diag = &sink.diagnostics()[0];
    assert_eq!(diag.code, "AE5008");
    assert_eq!(diag.severity, DiagnosticSeverity::Warning);
    assert!(diag.message.contains("--color-primari"), "{}", diag.message);
    assert!(
        diag.message.contains("Did you mean '--color-primary'?"),
        "expected fuzzy suggestion in: {}",
        diag.message
    );

    let mut strict_sink = DiagnosticSink::new();
    let _ = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        css,
        CompilerProfile::Strict,
        "theme.css",
        &mut strict_sink,
    );
    assert_eq!(strict_sink.error_count(), 1);
    assert_eq!(strict_sink.diagnostics()[0].code, "AE5008");
    assert_eq!(strict_sink.diagnostics()[0].severity, DiagnosticSeverity::Error);
}

#[test]
fn framework_tokens_disabled_flags_unfallback_system_tokens() {
    let registry = AtomicStyleRegistry::new(CompilationMode::Development);
    let temp_dir =
        std::env::temp_dir().join(format!("aether_no_framework_tokens_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(
        temp_dir.join("theme.css"),
        ".btn { background-color: var(--color-primary); color: var(--app-ink, #111111); }\n",
    )
    .unwrap();

    let mut cfg = FrameworkStylesConfig::default();
    cfg.tokens = false;

    let bundle = build_global_style_bundle_with_config(
        &["theme.css".to_string()],
        Some(&temp_dir),
        None,
        &registry,
        CompilerProfile::Parity,
        &cfg,
    );
    let _ = std::fs::remove_dir_all(&temp_dir);

    let ae5008: Vec<_> = bundle.diagnostics.iter().filter(|d| d.code == "AE5008").collect();
    assert_eq!(ae5008.len(), 1, "{:?}", bundle.diagnostics);
    assert!(ae5008[0].message.contains("--color-primary"));
}

/// `styles/theme.css` (next to `styles/global.css`) compiles into the theme layer: between the
/// framework's components and the app's rules, in the native `StyleSheet` and as real CSS in the
/// web's `@layer theme`, together with its `theme.web.css` companion.
#[test]
fn theme_stylesheet_compiles_into_the_theme_layer() {
    let registry = AtomicStyleRegistry::new(CompilationMode::Development);
    let temp_dir = std::env::temp_dir().join(format!("aether_theme_layer_{}", std::process::id()));
    let styles = temp_dir.join("styles");
    std::fs::create_dir_all(&styles).unwrap();
    std::fs::write(styles.join("global.css"), ".card { padding: 4px; }\n").unwrap();
    std::fs::write(
        styles.join("theme.css"),
        ".ae-button-sm { height: 30px; }\n.ae-chip.ae-chip-sm { padding: 2px; }\n",
    )
    .unwrap();
    std::fs::write(styles.join("theme.web.css"), "button:focus-visible { outline: none; }\n")
        .unwrap();

    // No documentation shell, whose look follows the theme's in the same layer.
    let mut cfg = FrameworkStylesConfig::default();
    cfg.docs = Some(false);
    let build = || {
        build_global_style_bundle_with_config(
            &["styles/global.css".to_string()],
            Some(&temp_dir),
            None,
            &registry,
            CompilerProfile::Strict,
            &cfg,
        )
    };
    let bundle = build();
    let without_theme = {
        std::fs::remove_file(styles.join("theme.css")).unwrap();
        build()
    };
    let _ = std::fs::remove_dir_all(&temp_dir);

    assert!(bundle.diagnostics.is_empty(), "{:?}", bundle.diagnostics);
    let layers: Vec<Layer> = bundle.proto_stylesheet.layers().iter().map(|l| l.layer()).collect();
    assert_eq!(layers, vec![Layer::Components, Layer::Theme, Layer::App]);
    let theme = bundle.proto_stylesheet.layers().iter().find(|l| l.layer() == Layer::Theme);
    let names: Vec<String> =
        theme.unwrap().classes().iter().map(|c| c.class_name().to_string()).collect();
    assert!(names.contains(&"ae-button-sm".to_string()), "{names:?}");

    let css = &bundle.global_css_content;
    let at = |needle: &str| css.find(needle).unwrap_or_else(|| panic!("no {needle} in {css}"));
    assert!(at("@layer components {") < at("@layer theme {"));
    assert!(at("@layer theme {") < at("@layer app {"));
    // The theme's rules stay real CSS: their classes stay on the DOM.
    assert!(at("height: 30px") > at("@layer theme {"));
    assert!(at("button:focus-visible") > at("@layer theme {"));
    // App class rules still render as atomic classes.
    assert!(!css.contains(".card {"));

    // No `theme.css`: no theme, the framework ships structure only.
    assert!(!without_theme.global_css_content.contains("@layer theme {"));
    assert!(without_theme.proto_stylesheet.layers().iter().all(|l| l.layer() != Layer::Theme));
}

/// AE5009: an app stylesheet that colors a button variant class restyles web only (Android, iOS
/// and Flutter draw a variant from its role tokens), so the finding names the role token. A rule
/// that reads the role token itself, or sets a non-color property, draws none.
#[test]
fn variant_color_in_app_stylesheets_points_to_its_token_role() {
    let registry = AtomicStyleRegistry::new(CompilationMode::Development);
    let temp_dir =
        std::env::temp_dir().join(format!("aether_variant_role_lint_{}", std::process::id()));
    let styles = temp_dir.join("styles");
    std::fs::create_dir_all(&styles).unwrap();
    std::fs::write(
        styles.join("theme.css"),
        ".ae-button-secondary { background-color: #ff0000; padding: 4px; }\n\
         .ae-button-primary { color: var(--button-primary-fg, #fff); }\n\
         .ae-button-primary-like { color: #00ff00; }\n",
    )
    .unwrap();
    std::fs::write(styles.join("global.css"), ".ae-button-text:hover { color: #0000ff; }\n")
        .unwrap();
    let mut cfg = FrameworkStylesConfig::default();
    cfg.docs = Some(false);
    let bundle = build_global_style_bundle_with_config(
        &["styles/global.css".to_string()],
        Some(&temp_dir),
        None,
        &registry,
        CompilerProfile::Parity,
        &cfg,
    );
    let _ = std::fs::remove_dir_all(&temp_dir);

    let found: Vec<&str> = bundle
        .diagnostics
        .iter()
        .filter(|d| d.code == "AE5009")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|m| m.contains("'button.secondary.bg'")), "{found:?}");
    // `.ae-button-text` is the ghost role; a hover color is its `hover-fg`.
    assert!(found.iter().any(|m| m.contains("'button.ghost.hover-fg'")), "{found:?}");
}

/// The framework's own stylesheets carry no theme: the button size scale and press feedback are
/// in `aether-theme.css`, which apps copy to `styles/theme.css`.
#[test]
fn framework_stylesheets_carry_no_button_size_scale() {
    for size in ["xs", "sm", "md", "lg", "xl"] {
        let selector = format!(".ae-button-{size} {{ height");
        assert!(!crate::get_aether_components_css().contains(&selector), "{selector}");
    }
    assert!(!crate::get_aether_components_css().contains("scale(0.98)"));
}

/// The documentation shell's structure (layout, scrolling, what shows at each width) is in the
/// components layer; its look (colors, spacing, the size of its own controls) is in the theme
/// layer, after the app's theme, so a theme's `.ae-button-sm` does not resize a sidebar link.
#[test]
fn docs_shell_structure_is_in_components_and_its_look_follows_the_theme() {
    let registry = AtomicStyleRegistry::new(CompilationMode::Development);
    let temp_dir =
        std::env::temp_dir().join(format!("aether_docs_over_theme_{}", std::process::id()));
    let styles = temp_dir.join("styles");
    std::fs::create_dir_all(&styles).unwrap();
    std::fs::write(styles.join("global.css"), ".card { padding: 4px; }\n").unwrap();
    std::fs::write(styles.join("theme.css"), ".ae-button-sm { height: 32px; }\n").unwrap();
    let mut cfg = FrameworkStylesConfig::default();
    cfg.docs = Some(true);
    let bundle = build_global_style_bundle_with_config(
        &["styles/global.css".to_string()],
        Some(&temp_dir),
        None,
        &registry,
        CompilerProfile::Parity,
        &cfg,
    );
    let _ = std::fs::remove_dir_all(&temp_dir);
    let layer = |l: Layer| {
        bundle.proto_stylesheet.layers().iter().find(|x| x.layer() == l).expect("layer")
    };
    let position = |l: Layer, name: &str| {
        layer(l).classes().iter().position(|c| c.class_name().to_str() == Ok(name))
    };

    // Structure: in the components layer, and not in the theme layer.
    let comp = layer(Layer::Components);
    let comp_link = comp
        .classes()
        .get(position(Layer::Components, "ae-doc-sidebar-link").expect("structure"))
        .unwrap()
        .base_style();
    assert_eq!(comp_link.text_style().white_space(), layout_rust_proto::CssWhiteSpace::Normal);
    assert!(!comp_link.min_height().has_dp(), "the link's size is the shell's look");
    assert!(position(Layer::Components, "ae-doc-layout").is_some());
    assert!(position(Layer::Theme, "ae-doc-layout").is_none());

    // Look: in the theme layer, after the app theme's `.ae-button-sm`.
    let sm_idx = position(Layer::Theme, "ae-button-sm").expect(".ae-button-sm in theme layer");
    let link_idx =
        position(Layer::Theme, "ae-doc-sidebar-link").expect(".ae-doc-sidebar-link look");
    assert!(link_idx > sm_idx, "the shell's look must follow the app's theme");
    let link_style = layer(Layer::Theme).classes().get(link_idx).unwrap().base_style();
    assert!(link_style.height().has_auto(), "expected height: auto on .ae-doc-sidebar-link");
    assert!(!link_style.height().has_dp(), "expected no fixed height dp on .ae-doc-sidebar-link");
    assert_eq!(link_style.min_height().dp(), 32.0);
    assert_eq!(link_style.padding().top().dp(), 7.0);
    assert_eq!(link_style.padding().left().dp(), 12.0);

    // On web: structure in `@layer components`, look in `@layer theme` after the app's theme.
    let css = &bundle.global_css_content;
    let at = |needle: &str| css.find(needle).unwrap_or_else(|| panic!("no {needle} in {css}"));
    assert!(at("@layer components {") < at("position: sticky"));
    assert!(at("position: sticky") < at("@layer theme {"));
    assert!(at("Layer 3b: App Theme ---") < at("Layer 3b: Documentation Shell Theme ---"));
    assert!(at("@layer theme {") < at("ae-drawer-slide-in 0.25s"));
}

#[test]
fn material_type_scale_classes_size_headings_and_yield_to_app_stylesheet_rules() {
    use aether_styles::{resolve, LinkOptions, RuleIndex, StyleIntent};
    use layout_rust_proto::{NodeType, SemanticTag, UINode};
    use protobuf::AsView as _;

    let registry = AtomicStyleRegistry::new(CompilationMode::Development);
    let default_bundle =
        build_global_style_bundle(&[], None, None, &registry, CompilerProfile::Parity);

    let h1_intent = |classes: &[&str]| {
        let mut n = UINode::new();
        n.set_id("t");
        n.set_type(NodeType::Text);
        n.set_semantic_tag(SemanticTag::H1);
        for c in classes {
            n.class_selectors_mut().push((*c).to_string());
        }
        StyleIntent::from_ui_node(n.as_view())
    };

    let mut default_rules = RuleIndex::new();
    default_rules.add_sheet(default_bundle.proto_stylesheet.as_view(), "default");
    for (cls, expected_dp) in [
        ("ae-display-lg", 57.0),
        ("ae-display-md", 45.0),
        ("ae-display-sm", 36.0),
        ("ae-headline-lg", 32.0),
        ("ae-text-headline-lg", 30.0),
        ("ae-text-title-lg", 18.0),
    ] {
        let r = resolve(&h1_intent(&[cls]), &default_rules, &LinkOptions::CSS);
        assert_eq!(r.base.text_style().font_size().dp(), expected_dp, "{cls}");
    }
    let swift_h1 = resolve(&h1_intent(&["ae-font-headline"]), &default_rules, &LinkOptions::CSS);
    assert_eq!(swift_h1.base.text_style().font_size().token_key(), "text-lg");

    // Any rule in `@layer app` — even a bare `h1` tag selector — overrides `.ae-*` in `@layer
    // components`.
    let (app_layer, _, _) = parse_css_to_layer_with_sink(
        Layer::App,
        "app",
        "h1 { font-size: 40px; } .hero { font-size: 42px; }",
        CompilerProfile::Parity,
        "app.css",
        &mut DiagnosticSink::new(),
    );
    let mut app_rules = default_rules;
    app_rules.add_layer(app_layer.as_view(), "app.css");
    for cls in ["ae-display-md", "ae-font-headline", "ae-text-headline-lg"] {
        let bare_h1 = resolve(&h1_intent(&[cls]), &app_rules, &LinkOptions::CSS);
        assert_eq!(bare_h1.base.text_style().font_size().dp(), 40.0, "{cls}");
        let class_h1 = resolve(&h1_intent(&[cls, "hero"]), &app_rules, &LinkOptions::CSS);
        assert_eq!(class_h1.base.text_style().font_size().dp(), 42.0, "{cls}");
    }
}

/// A class `transition` writes per-property transition tracks for mobile (§17.3), the same ones
/// an inline `transition` writes, and keeps the node-level duration; one naming only untracked
/// properties writes none.
#[test]
fn class_transitions_lower_to_per_property_tracks() {
    use layout_rust_proto::AnimatedPropertyType as P;
    let css = r#"
            .card { transition: background-color 200ms ease-out, color 150ms linear; }
            .lift { transition: box-shadow 150ms; }
            .fade { transition: all 300ms ease; }
            @keyframes pulse { from { opacity: 1; } to { opacity: 0.5; } }
            .pulse { animation: pulse 1s infinite; transition: opacity 200ms, transform 200ms; }
        "#;
    let (layer, _, drops) =
        parse_css_to_layer_with_profile(Layer::App, "app", css, CompilerProfile::Parity);
    assert!(drops.is_empty());
    let class = |name: &str| layer.classes().iter().find(|c| c.class_name() == name).unwrap();
    let card = class("card");
    assert!(card.has_animation());
    // The class's tracks, then the declaration marker the style linker drops.
    let tracks: Vec<_> = card
        .animation()
        .tracks()
        .iter()
        .filter(|t| t.property() != P::AnimatedPropertyUnspecified)
        .map(|t| (t.property(), t.duration_ms()))
        .collect();
    assert_eq!(tracks, [(P::AnimatedPropertyBackgroundColor, 200), (P::AnimatedPropertyTextColor, 150)]);
    assert!(card.animation().tracks().iter().all(|t| t.transition_on_change()));
    // Only the declaration marker: no track, but it overrides a lower class's transition.
    let lift = class("lift").animation();
    assert_eq!(lift.tracks().len(), 1);
    assert_eq!(
        lift.tracks().get(0).unwrap().property_name(),
        aether_style_kv::transition::TRANSITION_DECLARED_MARKER
    );
    assert_eq!(class("lift").base_style().transition_duration_ms(), 150);
    let fade = class("fade");
    assert_eq!(fade.base_style().transition_duration_ms(), 300);
    assert_eq!(fade.animation().tracks().get(0).unwrap().property(), P::AnimatedPropertyTextColor);
    // A property-specific transition leaves no node-level duration (as inline).
    assert_eq!(card.base_style().transition_duration_ms(), 0);
    // The keyframe animation keeps the property it animates; the transition takes the rest.
    let pulse = class("pulse").animation();
    assert_eq!(pulse.name(), "pulse");
    let opacity: Vec<_> = pulse
        .tracks()
        .iter()
        .filter(|t| t.property() == P::AnimatedPropertyOpacity)
        .map(|t| t.transition_on_change())
        .collect();
    assert_eq!(opacity, [false]);
    assert!(pulse
        .tracks()
        .iter()
        .any(|t| t.property() == P::AnimatedPropertyScale && t.transition_on_change()));
}
