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
use layout_proto::NodeType;

fn text(id: &str, value: &str) -> UINode {
    let mut node = UINode::new();
    node.set_id(id);
    node.set_type(NodeType::Text);
    node.set_text_value(value);
    node
}

fn stack(id: &str, children: Vec<UINode>) -> UINode {
    let mut node = UINode::new();
    node.set_id(id);
    node.set_type(NodeType::Stack);
    for child in children {
        node.children_mut().push(child);
    }
    node
}

#[test]
fn same_structure_shares_a_fingerprint_and_data_does_not_matter() {
    let a = stack("a", vec![text("a1", "hello"), text("a2", "world")]);
    let b = stack("b", vec![text("b1", "other"), text("b2", "copy entirely")]);
    let c = stack("c", vec![text("c1", "x")]);
    let d = stack("d", vec![stack("d1", vec![text("d2", "x")])]);
    let mut screen = UIScreen::new();
    screen.set_root(stack("root", vec![a, b, c, d]));
    let tree = UpbNodeTree::from_screen(screen);
    let [ta, tb, tc, td] = ["a", "b", "c", "d"].map(|id| tree.item_topology(tree.find_by_id(id)));
    assert_eq!(ta, tb);
    assert_eq!(ta.1, 3);
    assert_ne!(ta.0, tc.0, "a different child count is a different structure");
    assert_ne!(tc.0, td.0, "a different shape is a different structure");
    assert_eq!(td.1, 3);
    assert_eq!(tree.item_topology(INVALID_NODE_HANDLE), (0, 0));
}

#[test]
fn static_text_and_containers_of_it_are_guaranteed_nonempty() {
    let empty = stack("n_000105", vec![]);
    let mut each = UINode::new();
    each.set_id("n_000106");
    each.set_type(NodeType::Each);
    let mut screen = UIScreen::new();
    screen.set_root(stack(
        "root",
        vec![
            text("n_000101", ""),
            stack("n_000102", vec![stack("n_000103", vec![text("n_000104", "x")])]),
            empty,
            stack("n_000107", vec![each]),
        ],
    ));
    let tree = UpbNodeTree::from_screen(screen);
    let ok = |id: &str| tree.item_guaranteed_nonempty(tree.find_by_id(id));
    assert!(ok("n_000101"), "an empty Text is still one line tall");
    assert!(ok("n_000102"));
    assert!(!ok("n_000105"), "a childless stack may measure 0x0");
    assert!(!ok("n_000107"), "a repeater may expand to nothing");
    assert!(!tree.item_guaranteed_nonempty(INVALID_NODE_HANDLE));
}

#[test]
fn from_screen_populates_localized_validation_rule_messages() {
    let mut input = UINode::new();
    input.set_id("email");
    input.set_type(NodeType::Input);
    input.set_min_length(8);
    let mut req_rule = layout_proto::ValidationRule::new();
    req_rule.set_rule_type("required");
    input.validation_rules_mut().push(req_rule);

    let mut screen = UIScreen::new();
    screen.set_language_tag("es");
    screen.set_root(stack("root", vec![input]));

    let mut messages = std::collections::BTreeMap::new();
    messages.insert(
        "aether.validation.required".to_string(),
        aether_common::i18n_message::I18nMessage::literal("Este campo es obligatorio"),
    );
    messages.insert(
        "aether.validation.minlength".to_string(),
        aether_common::i18n_message::I18nMessage {
            tokens: vec![
                aether_common::i18n_message::I18nToken::Literal("Debe tener al menos ".to_string()),
                aether_common::i18n_message::I18nToken::Arg("min".to_string()),
                aether_common::i18n_message::I18nToken::Literal(" caracteres".to_string()),
            ],
        },
    );
    aether_literal_json::set_screen_messages(&mut screen, &messages);

    let tree = UpbNodeTree::from_screen(screen);
    let email_handle = tree.find_by_id("email");
    let email_view = tree.node(email_handle).expect("email view");
    assert_eq!(email_view.validation_rules().len(), 2);
    let r0 = email_view.validation_rules().get(0).unwrap();
    assert_eq!(r0.rule_type().to_str().unwrap(), "required");
    assert_eq!(r0.error_message().to_str().unwrap(), "Este campo es obligatorio");
    let r1 = email_view.validation_rules().get(1).unwrap();
    assert_eq!(r1.rule_type().to_str().unwrap(), "minlength");
    assert_eq!(r1.error_message().to_str().unwrap(), "Debe tener al menos 8 caracteres");
}

#[test]
fn dynamic_a11y_and_text_bindings_set_render_flags_and_typed_fields() {
    let mut btn = UINode::new();
    btn.set_id("close_btn");
    btn.set_type(NodeType::Button);
    let mut binding = layout_proto::StateBinding::new();
    binding.set_key("a11yLabel");
    btn.state_bindings_mut().push(binding);

    let mut screen = UIScreen::new();
    screen.set_root(stack("root", vec![btn]));
    let tree = UpbNodeTree::from_screen(screen);
    let handle = tree.find_by_id("close_btn");
    let flags = tree.render_flags(handle);
    assert_ne!(
        flags & RENDER_FLAG_HAS_A11Y_PROPS,
        0,
        "Dynamic a11yLabel state_binding must set RENDER_FLAG_HAS_A11Y_PROPS so native renderers attach accessibility modifiers"
    );

    let mut patched_btn = UINode::new();
    patched_btn.set_id("close_btn");
    patched_btn.set_type(NodeType::Button);
    let mut attrs = std::collections::HashMap::new();
    attrs.insert("a11yLabel".to_string(), "Fermer".to_string());
    attrs.insert("a11yHint".to_string(), "Ferme la boîte".to_string());
    attrs.insert("placeholder".to_string(), "Rechercher".to_string());
    attrs.insert("alt".to_string(), "Avatar".to_string());
    attrs.insert("title".to_string(), "Info".to_string());
    let empty = std::collections::HashMap::new();
    crate::apply_attributes_to_proto_node(patched_btn.as_mut(), &attrs, &empty, &empty, false);

    assert_eq!(patched_btn.a11y_label().to_str().unwrap(), "Fermer");
    assert_eq!(patched_btn.a11y_hint().to_str().unwrap(), "Ferme la boîte");
    assert_eq!(patched_btn.input_placeholder().to_str().unwrap(), "Rechercher");
    assert_eq!(patched_btn.image_alt().to_str().unwrap(), "Avatar");
    assert_eq!(patched_btn.node_title().to_str().unwrap(), "Info");
}

#[test]
fn edge_kinds_reports_the_dimension_arm_of_every_padding_and_margin_edge() {
    let mut node = text("boxed", "x");
    {
        let mut ls = node.layout_style_mut();
        let mut padding = ls.padding_mut();
        padding.left_mut().set_dp(4.0);
        padding.top_mut().set_token_key("space-2");
        padding.right_mut().set_percentage(0.1);
        padding.end_mut().set_vw(0.5);
    }
    {
        let mut ls = node.layout_style_mut();
        let mut margin = ls.margin_mut();
        margin.left_mut().set_auto(true);
        margin.bottom_mut().set_dp(0.0);
        margin.start_mut().set_dp(8.0);
    }
    let mut screen = UIScreen::new();
    screen.set_root(stack("root", vec![node, text("plain", "y")]));
    let tree = UpbNodeTree::from_screen(screen);

    let kind = |kinds: u64, edge: u32| (kinds >> (edge * EDGE_KIND_BITS)) & 0b111;
    let kinds = tree.edge_kinds(tree.find_by_id("boxed"));
    let padding = kinds & ((1 << EDGE_KINDS_MARGIN_SHIFT) - 1);
    let margin = kinds >> EDGE_KINDS_MARGIN_SHIFT;
    // left, top, right, bottom, start, end
    assert_eq!(
        (0..6).map(|e| kind(padding, e)).collect::<Vec<_>>(),
        vec![EDGE_KIND_DP, EDGE_KIND_TOKEN, EDGE_KIND_PERCENTAGE, 0, 0, EDGE_KIND_NONE]
    );
    assert_eq!(
        (0..6).map(|e| kind(margin, e)).collect::<Vec<_>>(),
        vec![EDGE_KIND_AUTO, 0, 0, EDGE_KIND_DP, EDGE_KIND_DP, 0],
        "an explicit 0dp is still a set dp edge"
    );
    assert_eq!(tree.edge_kinds(tree.find_by_id("plain")), 0);
    assert_eq!(tree.edge_kinds(INVALID_NODE_HANDLE), 0);
}

#[test]
fn native_layout_diagnostics_flags_unsupported_constructs_and_ignores_supported_trees() {
    let mut clean_screen = UIScreen::new();
    clean_screen.set_root(stack("clean_root", vec![text("a", "1"), text("b", "2")]));
    let clean_tree = UpbNodeTree::from_screen(clean_screen);
    assert!(clean_tree.native_layout_diagnostics().is_empty());

    let mut rev = stack("rev_stack", vec![text("c1", "1"), text("c2", "2")]);
    rev.layout_style_mut().set_flex_reverse(true);
    rev.layout_style_mut().set_flex_wrap(true);
    rev.layout_style_mut().set_flex_wrap_reverse(true);

    let mut flex_box = UINode::new();
    flex_box.set_id("flex_box");
    flex_box.set_type(NodeType::Box);
    flex_box.layout_style_mut().set_display(layout_rust_proto::CssDisplay::Flex);

    let mut section = UINode::new();
    section.set_id("sec");
    section.set_type(NodeType::Box);
    section.set_semantic_tag(layout_proto::SemanticTag::Section);
    section.children_mut().push(text("s1", "a"));
    section.children_mut().push(text("s2", "b"));

    let mut eb = UINode::new();
    eb.set_id("eb");
    eb.set_type(NodeType::ErrorBoundary);
    eb.children_mut().push(text("e1", "a"));
    eb.children_mut().push(text("e2", "b"));

    let mut half_grow = text("half", "h");
    half_grow.layout_style_mut().set_flex_grow(0.5);
    let mut half_shrink = text("half_s", "s");
    half_shrink.layout_style_mut().set_flex_shrink(0.25);
    let mut abs_child = text("abs_in_stack", "x");
    abs_child.layout_style_mut().set_position(layout_proto::PositionType::Absolute);
    let frac_stack = stack("frac_stack", vec![half_grow, abs_child]);
    let shrink_only_stack = stack("shrink_stack", vec![half_shrink]);

    let mut screen = UIScreen::new();
    screen.set_root(stack("root", vec![rev, flex_box, section, eb, frac_stack, shrink_only_stack]));
    let tree = UpbNodeTree::from_screen(screen);
    let diags = tree.native_layout_diagnostics();
    let codes: Vec<(&str, &str)> = diags.iter().map(|d| (d.node_id.as_str(), d.code)).collect();
    assert_eq!(
        codes,
        vec![
            ("rev_stack", "flex_reverse"),
            ("rev_stack", "wrap_reverse"),
            ("flex_box", "box_display_flex"),
            ("sec", "semantic_block_box"),
            ("eb", "error_boundary_contents"),
            ("frac_stack", "fractional_flex_grow"),
            ("shrink_stack", "fractional_flex_shrink"),
            ("abs_in_stack", "absolute_in_nested_stack"),
        ]
    );
}
