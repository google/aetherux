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
use layout_proto::{NodeType, UINode};

fn node(id: &str, ty: NodeType, children: Vec<UINode>) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(ty);
    for child in children {
        n.children_mut().push(child);
    }
    n
}

fn text(id: &str) -> UINode {
    let mut n = node(id, NodeType::Text, vec![]);
    n.set_text_value(id);
    n
}

fn sized(mut n: UINode, w: f32, h: f32) -> UINode {
    n.layout_style_mut().width_mut().set_dp(w);
    n.layout_style_mut().height_mut().set_dp(h);
    n
}

fn action(trigger: &str) -> layout_proto::Action {
    let mut a = layout_proto::Action::new();
    a.set_trigger(trigger);
    a
}

fn tree_of(root: UINode) -> UpbNodeTree {
    let mut screen = UIScreen::new();
    screen.set_screen_id("flat");
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

fn mode(tree: &UpbNodeTree, id: &str) -> u8 {
    tree.subtree_flat_mode(tree.find_by_id(id))
}

fn reasons(tree: &UpbNodeTree, id: &str) -> u32 {
    tree.subtree_flat_reasons(tree.find_by_id(id))
}

/// A card of the kinds of node a feed card is made of, with every trait that is *not* a
/// blocker: bindings, taps, navigation, a11y, an image URL, hover/active styles.
fn pure_card(id: &str) -> UINode {
    let mut image = sized(node(&format!("{id}_img"), NodeType::Image, vec![]), 64.0, 64.0);
    // `url` also sets `RENDER_FLAG_HAS_INTERNAL_LIFECYCLE`; it must not block.
    image.set_url("https://example.com/a.png");
    let mut title = text(&format!("{id}_title"));
    let mut binding = layout_proto::StateBinding::new();
    binding.set_key("value");
    title.state_bindings_mut().push(binding);
    title.set_a11y_label("Title");
    let mut button = node(&format!("{id}_btn"), NodeType::Button, vec![text(&format!("{id}_bt"))]);
    button.actions_mut().push(action("onTap"));
    let mut pressed = UINode::new();
    // A style variant with an animation must not leak into its owner.
    pressed.animation_mut().set_trigger_state_key("pressed");
    button.set_active_style(pressed);
    let svg = node(&format!("{id}_svg"), NodeType::Svg, vec![]);
    let mut progress = node(&format!("{id}_progress"), NodeType::Progress, vec![]);
    progress.set_progress_value(0.5);
    let body = node(
        &format!("{id}_body"),
        NodeType::Stack,
        vec![title, text(&format!("{id}_sub")), button, svg, progress],
    );
    let mut card = node(id, NodeType::Box, vec![image, body]);
    card.layout_style_mut().background_color_mut().set_argb(0xFFFFFFFF);
    card.actions_mut().push(action("onTap"));
    card
}

#[test]
fn pure_card_and_not_blockers_stay_pure() {
    let tree = tree_of(node("list", NodeType::Stack, vec![pure_card("c0")]));
    for id in ["list", "c0", "c0_body", "c0_img", "c0_title", "c0_btn", "c0_svg", "c0_progress"] {
        assert_eq!(mode(&tree, id), FLAT_PURE, "{id}");
        assert_eq!(reasons(&tree, id), 0, "{id}");
    }
    assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("c0")), 0);
    // The pressed style itself is animated, but it is not part of any subtree.
    let pressed = tree.active_style(tree.find_by_id("c0_btn"));
    assert_eq!(tree.subtree_flat_mode(pressed), FLAT_COMPOSE);

    // Class names are resolved by the stylesheet cascade, never by name in a renderer.
    let mut themed = text("themed");
    themed.class_selectors_mut().push("tutorial-title-large");
    let mut list_class = node("list_class", NodeType::Box, vec![]);
    list_class.class_selectors_mut().push("card li");
    let tree = tree_of(node("card", NodeType::Box, vec![themed, list_class]));
    assert_eq!(mode(&tree, "card"), FLAT_PURE);
    assert_eq!(reasons(&tree, "card"), 0);
}

#[test]
fn sized_hybrid_leaves_make_a_hybrid_subtree() {
    let video = sized(node("video", NodeType::Video, vec![]), 320.0, 180.0);
    let mut native = node("native", NodeType::NativeView, vec![]);
    native.layout_style_mut().width_mut().set_dp(100.0);
    native.layout_style_mut().set_aspect_ratio(1.5);
    let tree = tree_of(node(
        "list",
        NodeType::Stack,
        vec![
            node("card", NodeType::Box, vec![pure_card("inner"), video]),
            node("card_native", NodeType::Box, vec![native]),
        ],
    ));
    assert_eq!(mode(&tree, "video"), FLAT_HYBRID);
    assert_eq!(mode(&tree, "native"), FLAT_HYBRID, "aspect ratio plus one dimension");
    assert_eq!(mode(&tree, "card"), FLAT_HYBRID);
    assert_eq!(mode(&tree, "card_native"), FLAT_HYBRID);
    assert_eq!(mode(&tree, "inner"), FLAT_PURE, "siblings are unaffected");
    assert_eq!(reasons(&tree, "card"), 0);
    assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("card")), 1);
    assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("card_native")), 1);

    // Stretched width in a vertical column: explicit height alone or
    // aspect ratio alone qualifies statically as FLAT_HYBRID.
    let mut h_only = node("h_only", NodeType::Video, vec![]);
    h_only.layout_style_mut().height_mut().set_dp(180.0);
    let mut ar_only = node("ar_only", NodeType::NativeView, vec![]);
    ar_only.layout_style_mut().set_aspect_ratio(16.0 / 9.0);
    let tree2 = tree_of(node(
        "list2",
        NodeType::Stack,
        vec![
            node("card_h", NodeType::Stack, vec![h_only]),
            node("card_ar", NodeType::Stack, vec![ar_only]),
        ],
    ));
    assert_eq!(mode(&tree2, "h_only"), FLAT_HYBRID);
    assert_eq!(mode(&tree2, "ar_only"), FLAT_HYBRID);
    assert_eq!(mode(&tree2, "card_h"), FLAT_HYBRID);
    assert_eq!(mode(&tree2, "card_ar"), FLAT_HYBRID);
    assert_eq!(reasons(&tree2, "card_h"), 0);
    assert_eq!(reasons(&tree2, "card_ar"), 0);
}

#[test]
fn unsized_hybrid_leaf_is_compose() {
    let mut video = node("video", NodeType::Video, vec![]);
    video.layout_style_mut().width_mut().set_dp(320.0);
    let custom = node("custom", NodeType::Custom, vec![]);
    let tree = tree_of(node(
        "list",
        NodeType::Stack,
        vec![
            node("card_video", NodeType::Box, vec![video]),
            node("card_custom", NodeType::Box, vec![custom]),
        ],
    ));
    assert_eq!(mode(&tree, "video"), FLAT_COMPOSE, "width alone is not a definite size");
    assert_eq!(mode(&tree, "custom"), FLAT_COMPOSE, "an opaque CUSTOM needs a size too");
    assert_eq!(mode(&tree, "card_video"), FLAT_COMPOSE);
    assert_eq!(mode(&tree, "card_custom"), FLAT_COMPOSE);
    assert_eq!(reasons(&tree, "card_video"), FLAT_REASON_HYBRID_UNSIZED | FLAT_REASON_DOWNGRADED);
    assert_eq!(reasons(&tree, "card_custom"), FLAT_REASON_HYBRID_UNSIZED | FLAT_REASON_DOWNGRADED);
}

/// `AUDIO` / `SEGMENTED_CONTROL` classify like an opaque `CUSTOM` leaf, sized or not,
/// in a sole-child slot or among siblings. `APP_BAR` / `DIALOG_ACTIONS` and meters render
/// through their platform builders, so they are never flat (and never an overlay).
#[test]
fn typed_builtins_classify_by_how_they_render() {
    for typed in [NodeType::Audio, NodeType::SegmentedControl] {
        for sized_leaf in [false, true] {
            for sole_child in [false, true] {
                let build = |t: NodeType| {
                    let mut b = node("b", t, vec![text("b_label")]);
                    if sized_leaf {
                        b = sized(b, 48.0, 48.0);
                    }
                    let mut card_children = vec![b];
                    if !sole_child {
                        card_children.push(text("sibling"));
                    }
                    tree_of(node(
                        "list",
                        NodeType::Stack,
                        vec![node("card", NodeType::Box, card_children)],
                    ))
                };
                let (typed_tree, like_tree) = (build(typed), build(NodeType::Custom));
                for id in ["list", "card", "b", "b_label"] {
                    let ctx = format!("{typed:?} sized={sized_leaf} sole={sole_child} {id}");
                    assert_eq!(mode(&typed_tree, id), mode(&like_tree, id), "{ctx}");
                    assert_eq!(reasons(&typed_tree, id), reasons(&like_tree, id), "{ctx}");
                    assert_eq!(
                        typed_tree.subtree_hybrid_leaf_count(typed_tree.find_by_id(id)),
                        like_tree.subtree_hybrid_leaf_count(like_tree.find_by_id(id)),
                        "{ctx}"
                    );
                }
            }
        }
    }

    let mut meter = sized(node("meter", NodeType::Box, vec![]), 120.0, 8.0);
    meter.set_semantic_tag(layout_proto::SemanticTag::Meter);
    let mut role_meter = sized(node("role_meter", NodeType::Box, vec![]), 120.0, 8.0);
    role_meter.set_a11y_role("meter");
    let tree = tree_of(node(
        "list",
        NodeType::Stack,
        vec![
            node("app_bar", NodeType::AppBar, vec![text("title")]),
            node("actions", NodeType::DialogActions, vec![text("ok")]),
            meter,
            role_meter,
            node("plain", NodeType::Stack, vec![text("p")]),
        ],
    ));
    for id in ["app_bar", "actions", "meter", "role_meter"] {
        assert_eq!(mode(&tree, id), FLAT_COMPOSE, "{id}");
        assert_eq!(reasons(&tree, id), FLAT_REASON_NODE_TYPE_STRUCTURAL, "{id}");
    }
    assert_eq!(mode(&tree, "plain"), FLAT_PURE);
    assert_eq!(mode(&tree, "title"), FLAT_PURE, "children are classified on their own");

    // Types sharing CUSTOM's packed code still have distinct topologies.
    let topo = |t: NodeType| {
        let tree = tree_of(node("list", NodeType::Stack, vec![node("b", t, vec![])]));
        tree.item_topology(tree.find_by_id("b"))
    };
    assert_ne!(topo(NodeType::Audio), topo(NodeType::Icon));
    assert_ne!(topo(NodeType::AppBar), topo(NodeType::DialogActions));
}

#[test]
fn more_than_four_hybrid_leaves_is_compose() {
    let video = |id: &str| sized(node(id, NodeType::Video, vec![]), 100.0, 100.0);
    let tree = tree_of(node(
        "card",
        NodeType::Stack,
        vec![
            node("pair_a", NodeType::Stack, vec![video("v0"), video("v1")]),
            node("pair_b", NodeType::Stack, vec![video("v2"), video("v3")]),
            video("v4"),
        ],
    ));
    assert_eq!(mode(&tree, "pair_a"), FLAT_HYBRID);
    assert_eq!(mode(&tree, "pair_b"), FLAT_HYBRID);
    assert_eq!(mode(&tree, "card"), FLAT_COMPOSE);
    assert_eq!(reasons(&tree, "card"), FLAT_REASON_HYBRID_TOO_MANY | FLAT_REASON_DOWNGRADED);
    assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("card")), 5);
}

#[test]
fn controls_and_structural_types_are_compose() {
    let cases = [
        (NodeType::Input, FLAT_REASON_NODE_TYPE_INPUT_CONTROL),
        (NodeType::Picker, FLAT_REASON_NODE_TYPE_INPUT_CONTROL),
        (NodeType::Slider, FLAT_REASON_NODE_TYPE_INPUT_CONTROL),
        (NodeType::DatePicker, FLAT_REASON_NODE_TYPE_INPUT_CONTROL),
        (NodeType::ScrollView, FLAT_REASON_NODE_TYPE_SCROLL),
        (NodeType::Dialog, FLAT_REASON_OVERLAY),
        (NodeType::Drawer, FLAT_REASON_OVERLAY),
        (NodeType::LazyView, FLAT_REASON_NODE_TYPE_STRUCTURAL),
        (NodeType::SubLayoutRef, FLAT_REASON_NODE_TYPE_STRUCTURAL),
        (NodeType::Suspense, FLAT_REASON_NODE_TYPE_STRUCTURAL),
    ];
    for (ty, reason) in cases {
        let tree = tree_of(node(
            "card",
            NodeType::Box,
            vec![node("row", NodeType::Stack, vec![node("x", ty, vec![]), text("t")])],
        ));
        for id in ["x", "row", "card"] {
            assert_eq!(mode(&tree, id), FLAT_COMPOSE, "{ty:?} at {id}");
            assert_eq!(reasons(&tree, id), reason, "{ty:?} at {id}");
        }
        assert_eq!(mode(&tree, "t"), FLAT_PURE);
    }
    let mut indeterminate = node("p", NodeType::Progress, vec![]);
    let tree = tree_of(node("card", NodeType::Box, vec![indeterminate.clone()]));
    assert_eq!(reasons(&tree, "card"), FLAT_REASON_ANIMATION);
    indeterminate.set_progress_value(0.25);
    let tree = tree_of(node("card", NodeType::Box, vec![indeterminate]));
    assert_eq!(mode(&tree, "card"), FLAT_PURE);
}

#[test]
fn sized_vertical_scroll_view_is_an_opaque_hybrid_leaf() {
    let blocker = node("dlg", NodeType::Dialog, vec![]);
    let rows = node("row", NodeType::Stack, vec![text("t"), blocker]);
    let scroll = sized(node("sv", NodeType::ScrollView, vec![rows]), 288.0, 224.0);
    let tree = tree_of(node("card", NodeType::Stack, vec![text("title"), scroll]));
    assert_eq!(mode(&tree, "row"), FLAT_COMPOSE, "items keep their own classification");
    for id in ["sv", "card"] {
        assert_eq!(mode(&tree, id), FLAT_HYBRID, "{id}");
        assert_eq!(reasons(&tree, id), 0, "{id}: a COMPOSE row does not leak out");
        assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id(id)), 1, "{id}");
    }
}

/// A horizontal shelf with an explicit height (width explicit or the row's) is an opaque hybrid
/// leaf; an auto-height shelf and a vertical scroll without both sizes stay on the platform path.
#[test]
fn horizontal_shelf_with_a_height_is_an_opaque_hybrid_leaf() {
    let mut sized_shelf = sized(node("x", NodeType::ScrollView, vec![text("a")]), 288.0, 100.0);
    sized_shelf.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    let mut height_only = node("x", NodeType::ScrollView, vec![text("a")]);
    height_only.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    height_only.layout_style_mut().height_mut().set_dp(160.0);
    for shelf in [sized_shelf, height_only] {
        let tree = tree_of(node("card", NodeType::Box, vec![shelf]));
        assert_eq!(mode(&tree, "x"), FLAT_HYBRID);
        assert_eq!(reasons(&tree, "card"), 0);
    }
}

#[test]
fn horizontal_or_unsized_scroll_view_stays_compose() {
    let mut horizontal = node("x", NodeType::ScrollView, vec![text("a")]);
    horizontal.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    horizontal.layout_style_mut().width_mut().set_dp(288.0);
    let mut width_only = node("x", NodeType::ScrollView, vec![text("a")]);
    width_only.layout_style_mut().width_mut().set_dp(288.0);
    for scroll in [horizontal, width_only] {
        let tree = tree_of(node("card", NodeType::Box, vec![scroll]));
        assert_eq!(mode(&tree, "x"), FLAT_COMPOSE);
        assert_eq!(reasons(&tree, "card"), FLAT_REASON_NODE_TYPE_SCROLL);
    }
}

#[test]
fn sized_input_controls_are_hybrid_and_unsized_are_compose() {
    let control_types = [
        NodeType::Input,
        NodeType::Checkbox,
        NodeType::RadioButton,
        NodeType::Slider,
        NodeType::Switch,
        NodeType::Picker,
        NodeType::DatePicker,
    ];
    for ty in control_types {
        let sized_ctrl = sized(node("x", ty, vec![]), 48.0, 28.0);
        let tree = tree_of(node(
            "card",
            NodeType::Box,
            vec![node("row", NodeType::Stack, vec![sized_ctrl, text("t")])],
        ));
        for id in ["x", "row", "card"] {
            assert_eq!(mode(&tree, id), FLAT_HYBRID, "{ty:?} at {id}");
            assert_eq!(reasons(&tree, id), 0, "{ty:?} at {id}");
        }
        assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("card")), 1);
        assert_eq!(mode(&tree, "t"), FLAT_PURE);
    }

    // Bare M3 toggle controls (Checkbox, RadioButton, Switch) without an inline label use
    // their fixed M3 intrinsic 2D sizes (24x24 / 52x32 dp) and classify as FLAT_HYBRID even
    // without authored width or height.
    for ty in [NodeType::Checkbox, NodeType::RadioButton, NodeType::Switch] {
        let unsized_toggle = node("x", ty, vec![]);
        let tree = tree_of(node(
            "card",
            NodeType::Box,
            vec![node("row", NodeType::Stack, vec![unsized_toggle, text("t")])],
        ));
        for id in ["x", "row", "card"] {
            assert_eq!(mode(&tree, id), FLAT_HYBRID, "unsized {ty:?} at {id}");
            assert_eq!(reasons(&tree, id), 0, "unsized {ty:?} at {id}");
        }
        assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("card")), 1);
    }

    // Labeled Checkbox/Switch without an explicit size stay FLAT_COMPOSE because Compose
    // renders them as `Row { Control; Spacer(8.dp); Text(label) }`.
    for ty in [NodeType::Checkbox, NodeType::Switch] {
        let mut labeled = node("x", ty, vec![]);
        labeled.set_label("Agree");
        let tree = tree_of(node("card", NodeType::Box, vec![labeled]));
        assert_eq!(mode(&tree, "card"), FLAT_COMPOSE, "labeled {ty:?}");
        assert_eq!(reasons(&tree, "card"), FLAT_REASON_NODE_TYPE_INPUT_CONTROL);
    }

    // Width-only Slider, Input, Picker, and DatePicker use their fixed M3 intrinsic height
    // (44dp / 48dp) and classify as FLAT_HYBRID.
    for ty in [NodeType::Input, NodeType::Slider, NodeType::Picker, NodeType::DatePicker] {
        let mut width_only = node("x", ty, vec![]);
        width_only.layout_style_mut().width_mut().set_dp(160.0);
        let tree = tree_of(node("card", NodeType::Box, vec![width_only]));
        assert_eq!(mode(&tree, "card"), FLAT_HYBRID, "width-only {ty:?}");
        assert_eq!(reasons(&tree, "card"), 0);
    }

    // Up to FLAT_MAX_HYBRID_LEAVES (4) sized controls stay FLAT_HYBRID; 5 downgrades with
    // HYBRID_TOO_MANY.
    let sw = |id: &str| sized(node(id, NodeType::Switch, vec![]), 48.0, 28.0);
    let four = tree_of(node("card", NodeType::Stack, vec![sw("s0"), sw("s1"), sw("s2"), sw("s3")]));
    assert_eq!(mode(&four, "card"), FLAT_HYBRID);
    assert_eq!(reasons(&four, "card"), 0);
    let tree = tree_of(node(
        "card",
        NodeType::Stack,
        vec![sw("s0"), sw("s1"), sw("s2"), sw("s3"), sw("s4")],
    ));
    assert_eq!(mode(&tree, "card"), FLAT_COMPOSE);
    assert_eq!(reasons(&tree, "card"), FLAT_REASON_HYBRID_TOO_MANY | FLAT_REASON_DOWNGRADED);

    // A `<details>` disclosure stays COMPOSE even with an explicit size.
    let mut details = sized(node("d", NodeType::Input, vec![]), 100.0, 40.0);
    details.set_semantic_tag(layout_proto::SemanticTag::Details);
    let tree = tree_of(node("card", NodeType::Box, vec![details]));
    assert_eq!(mode(&tree, "card"), FLAT_COMPOSE);
    assert_eq!(reasons(&tree, "card"), FLAT_REASON_NODE_TYPE_INPUT_CONTROL);
}

#[test]
fn behavior_flags_are_compose_with_their_own_reason() {
    let mut animated = text("t");
    animated.animation_mut().set_trigger_state_key("k");
    let mut transition = text("t");
    transition.layout_style_mut().set_transition_duration_ms(200);
    let mut transformed = text("t");
    // A skew keeps the platform path (a plain rotation draws on the canvas).
    transformed.layout_style_mut().transform_mut().set_skew_x_deg(10.0);
    let mut dragged = text("t");
    dragged.gesture_mut().set_drag_x_key("dx");
    let mut fixed = text("t");
    fixed.layout_style_mut().set_position(layout_proto::PositionType::Fixed);
    let mut table = node("t", NodeType::Box, vec![]);
    table.layout_style_mut().set_display(layout_rust_proto::CssDisplay::Table);
    let cases = [
        (animated, FLAT_REASON_ANIMATION),
        (transition, FLAT_REASON_ANIMATION),
        (transformed, FLAT_REASON_TRANSFORM),
        (dragged, FLAT_REASON_GESTURE),
        (fixed, FLAT_REASON_OVERLAY),
        (table, FLAT_REASON_UNSOLVABLE_DISPLAY),
    ];
    for (index, (leaf, reason)) in cases.into_iter().enumerate() {
        let tree = tree_of(node("card", NodeType::Box, vec![leaf, text("sibling")]));
        assert_eq!(mode(&tree, "card"), FLAT_COMPOSE, "case {index}");
        assert_eq!(reasons(&tree, "card"), reason, "case {index}");
        assert_eq!(mode(&tree, "sibling"), FLAT_PURE, "case {index}");
    }
    // Visual element logging (`tracking_id` / `ve`) is handled by the flat
    // host (`FlatSceneSnapshot::logged_nodes`), even though `render_flags`
    // also sets `RENDER_FLAG_HAS_GESTURES_OR_DRAG`.
    let mut logged = text("t");
    logged.set_tracking_id("ve:123");
    let tree = tree_of(node("card", NodeType::Box, vec![logged, text("sibling")]));
    assert_eq!(mode(&tree, "card"), FLAT_PURE);
    assert_eq!(reasons(&tree, "card"), 0);
}

#[test]
fn long_press_action_stays_flat() {
    // onLongPress is dispatched by the flat host from HIT_FLAG_LONG_PRESS.
    let mut long_press = text("t");
    long_press.actions_mut().push(action("onLongPress"));
    let tree = tree_of(node("card", NodeType::Box, vec![long_press, text("sibling")]));
    assert_eq!(mode(&tree, "card"), FLAT_PURE);
    assert_eq!(reasons(&tree, "card"), 0);
}

/// A `BOX` whose semantic tag makes it a host leaf (`computed::type_kind`)
/// cannot be laid out flat once it has children; block tags and `DIV`
/// stay containers, and a childless tagged box is an empty leaf.
#[test]
fn semantic_tag_leaf_box_with_children_is_compose() {
    let tagged = |tag: layout_proto::SemanticTag, kids: Vec<UINode>| {
        let mut b = node("tagged", NodeType::Box, kids);
        b.set_semantic_tag(tag);
        b
    };
    use layout_proto::SemanticTag;
    for tag in [SemanticTag::Span, SemanticTag::Li] {
        let tree = tree_of(node("card", NodeType::Box, vec![tagged(tag, vec![text("t")])]));
        assert_eq!(mode(&tree, "card"), FLAT_COMPOSE, "{tag:?}");
        assert_eq!(reasons(&tree, "card"), FLAT_REASON_UNSOLVABLE_DISPLAY, "{tag:?}");
        let tree = tree_of(node("card", NodeType::Box, vec![tagged(tag, vec![])]));
        assert_eq!(mode(&tree, "card"), FLAT_PURE, "{tag:?} without children");
    }
    for tag in [SemanticTag::Div, SemanticTag::Section, SemanticTag::Article] {
        let tree = tree_of(node("card", NodeType::Box, vec![tagged(tag, vec![text("t")])]));
        assert_eq!(mode(&tree, "card"), FLAT_PURE, "{tag:?}");
    }
}

#[test]
fn reasons_and_mode_aggregate_up_every_ancestor() {
    let mut pinned = text("pinned");
    pinned.layout_style_mut().set_position(layout_proto::PositionType::Fixed);
    let deep = node(
        "a",
        NodeType::Box,
        vec![node(
            "b",
            NodeType::Stack,
            vec![node("c", NodeType::Stack, vec![node("input", NodeType::Input, vec![])])],
        )],
    );
    let tree = tree_of(node(
        "root",
        NodeType::Stack,
        vec![deep, node("other", NodeType::Box, vec![pinned]), pure_card("pure")],
    ));
    for id in ["input", "c", "b", "a"] {
        assert_eq!(reasons(&tree, id), FLAT_REASON_NODE_TYPE_INPUT_CONTROL, "{id}");
    }
    assert_eq!(reasons(&tree, "other"), FLAT_REASON_OVERLAY);
    assert_eq!(reasons(&tree, "root"), FLAT_REASON_NODE_TYPE_INPUT_CONTROL | FLAT_REASON_OVERLAY);
    assert_eq!(mode(&tree, "pure"), FLAT_PURE);
    assert_eq!(tree.subtree_flat_mode(INVALID_NODE_HANDLE), FLAT_COMPOSE, "fails closed");
    assert_eq!(tree.subtree_flat_reasons(INVALID_NODE_HANDLE), 0);
}

#[test]
fn edits_reaggregate_ancestors_both_ways() {
    let tree = tree_of(node(
        "root",
        NodeType::Stack,
        vec![node(
            "card",
            NodeType::Box,
            vec![node("row", NodeType::Stack, vec![text("leaf"), text("keep")])],
        )],
    ));
    assert_eq!(mode(&tree, "root"), FLAT_PURE);

    // PURE leaf -> INPUT: every ancestor becomes COMPOSE and is reported.
    let leaf = tree.find_by_id("leaf");
    let input = node("leaf", NodeType::Input, vec![]);
    let (next, delta) = tree.with_edits(vec![TreeEdit::ReplaceNode { handle: leaf, node: input }]);
    for id in ["leaf", "row", "card", "root"] {
        assert_eq!(mode(&next, id), FLAT_COMPOSE, "{id}");
        assert_eq!(reasons(&next, id), FLAT_REASON_NODE_TYPE_INPUT_CONTROL, "{id}");
    }
    assert_eq!(mode(&next, "keep"), FLAT_PURE);
    for id in ["row", "card", "root"] {
        assert!(delta.changed_handles.contains(&next.find_by_id(id)), "{id} reported");
    }
    assert_eq!(mode(&tree, "root"), FLAT_PURE, "the parent snapshot is untouched");

    // ...and back.
    let (back, delta) = next.with_edits(vec![TreeEdit::ReplaceNode {
        handle: next.find_by_id("leaf"),
        node: text("leaf"),
    }]);
    for id in ["leaf", "row", "card", "root"] {
        assert_eq!(mode(&back, id), FLAT_PURE, "{id}");
        assert_eq!(reasons(&back, id), 0, "{id}");
    }
    assert!(delta.changed_handles.contains(&back.root()));

    // ReplaceChildren with one sized video (FLAT_HYBRID), then add a second: TOO_MANY on the
    // row and up.
    let video = |id: &str| sized(node(id, NodeType::Video, vec![]), 10.0, 10.0);
    let (videos, _) = back.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: back.find_by_id("row"),
        children: vec![video("v0"), video("v1"), video("v2"), video("v3")],
    }]);
    assert_eq!(mode(&videos, "root"), FLAT_HYBRID);
    assert_eq!(videos.subtree_hybrid_leaf_count(videos.root()), 4);
    let (five, _) = videos.with_edits(vec![TreeEdit::ReconcileChildren {
        handle: videos.find_by_id("row"),
        children: vec![
            ChildSpec::Keep(videos.find_by_id("v0")),
            ChildSpec::Keep(videos.find_by_id("v1")),
            ChildSpec::Keep(videos.find_by_id("v2")),
            ChildSpec::Keep(videos.find_by_id("v3")),
            ChildSpec::Insert(video("v4")),
        ],
    }]);
    assert_eq!(mode(&five, "row"), FLAT_COMPOSE);
    assert_eq!(reasons(&five, "root"), FLAT_REASON_HYBRID_TOO_MANY | FLAT_REASON_DOWNGRADED);
    let (four, _) = five.with_edits(vec![TreeEdit::ReconcileChildren {
        handle: five.find_by_id("row"),
        children: vec![
            ChildSpec::Keep(five.find_by_id("v1")),
            ChildSpec::Keep(five.find_by_id("v2")),
            ChildSpec::Keep(five.find_by_id("v3")),
            ChildSpec::Keep(five.find_by_id("v4")),
        ],
    }]);
    assert_eq!(mode(&four, "root"), FLAT_HYBRID, "removing a leaf re-aggregates");
    assert_eq!(four.subtree_hybrid_leaf_count(four.root()), 4);

    // Compaction and forking keep the classification.
    assert_eq!(mode(&four.compacted(), "root"), FLAT_HYBRID);
    assert_eq!(mode(&four.fork_generation(), "root"), FLAT_HYBRID);
}

#[test]
fn slot_layout_is_unchanged() {
    assert_eq!(std::mem::size_of::<NodeSlot>(), 56);
    assert_eq!(std::mem::size_of::<SlotFlatClass>(), 12);
}

/// `ICON` draws on the flat canvas (`OP_DRAW_ICON_SLOT`): pure, sized or not, without using a
/// hybrid slot, so a card with five icons stays flat. An icon whose name is bound to state, or
/// whose font size is a percentage, keeps the hybrid leaf (and its definite-size rule).
#[test]
fn icons_are_pure_unless_bound_or_percent_sized() {
    let icon = |id: &str| {
        let mut n = node(id, NodeType::Icon, vec![]);
        n.set_text_value("favorite");
        n
    };
    let five: Vec<UINode> = (0..5).map(|k| icon(&format!("i{k}"))).collect();
    let mut bound = icon("bound");
    let mut b = layout_proto::StateBinding::new();
    b.set_key("value");
    bound.state_bindings_mut().push(b);
    let mut pct = icon("pct");
    pct.layout_style_mut().text_style_mut().font_size_mut().set_percentage(1.2);
    let tree = tree_of(node(
        "list",
        NodeType::Stack,
        vec![
            node("card_five", NodeType::Stack, five),
            node("card_bound", NodeType::Box, vec![bound]),
            node("card_pct", NodeType::Box, vec![pct]),
        ],
    ));
    assert_eq!(mode(&tree, "i0"), FLAT_PURE);
    assert_eq!(mode(&tree, "card_five"), FLAT_PURE);
    assert_eq!(reasons(&tree, "card_five"), 0);
    assert_eq!(tree.subtree_hybrid_leaf_count(tree.find_by_id("card_five")), 0);
    for id in ["card_bound", "card_pct"] {
        assert_eq!(mode(&tree, id), FLAT_COMPOSE, "{id}: unsized hybrid leaf");
        assert_eq!(reasons(&tree, id), FLAT_REASON_HYBRID_UNSIZED | FLAT_REASON_DOWNGRADED, "{id}");
    }
}

/// `onAppear` / `onDisappear` and the visibility triggers no longer block the flat canvas: the
/// scene records the node (`FlatSceneSnapshot::visibility_nodes`) and the host runs them.
#[test]
fn lifecycle_and_visibility_triggers_stay_pure() {
    for trigger in ["onAppear", "onDisappear", "onVisible", "onHidden", "onVisibilityChange"] {
        let mut leaf = text("t");
        leaf.actions_mut().push(action(trigger));
        let tree = tree_of(node("card", NodeType::Box, vec![leaf, text("sibling")]));
        assert_eq!(mode(&tree, "card"), FLAT_PURE, "{trigger}");
        assert_eq!(reasons(&tree, "card"), 0, "{trigger}");
    }
}

/// Workstream A4: `onDoubleTap`, `inert`, a static rotation / scale / translation and a sized
/// indeterminate PROGRESS no longer leave the flat canvas; an unsized spinner, a skew, a custom
/// transform origin and a transformed hybrid leaf still do.
#[test]
fn a4_gestures_transforms_and_spinners() {
    let mut double_tap = text("t");
    double_tap.actions_mut().push(action("onDoubleTap"));
    let mut inert = node("t", NodeType::Box, vec![text("inner")]);
    inert.set_inert(true);
    let mut rotated = text("t");
    rotated.layout_style_mut().transform_mut().set_rotate_deg(90.0);
    rotated.layout_style_mut().transform_mut().set_scale_x(1.5);
    let mut spinner = node("t", NodeType::Progress, vec![]);
    spinner.layout_style_mut().width_mut().set_dp(24.0);
    spinner.layout_style_mut().height_mut().set_dp(24.0);
    for (index, (leaf, want_mode)) in
        [(double_tap, FLAT_PURE), (inert, FLAT_PURE), (rotated, FLAT_PURE), (spinner, FLAT_HYBRID)]
            .into_iter()
            .enumerate()
    {
        let tree = tree_of(node("card", NodeType::Box, vec![leaf, text("sibling")]));
        assert_eq!(reasons(&tree, "card"), 0, "case {index}");
        assert_eq!(mode(&tree, "card"), want_mode, "case {index}");
    }

    let unsized_spinner = node("t", NodeType::Progress, vec![]);
    let mut origin = text("t");
    origin.layout_style_mut().transform_mut().set_rotate_deg(90.0);
    origin.layout_style_mut().set_transform_origin("top left");
    let mut turned_spinner = node("t", NodeType::Progress, vec![]);
    turned_spinner.layout_style_mut().width_mut().set_dp(24.0);
    turned_spinner.layout_style_mut().height_mut().set_dp(24.0);
    turned_spinner.layout_style_mut().transform_mut().set_rotate_deg(45.0);
    for (index, (leaf, reason)) in [
        (unsized_spinner, FLAT_REASON_ANIMATION),
        (origin, FLAT_REASON_TRANSFORM),
        (turned_spinner, FLAT_REASON_TRANSFORM),
    ]
    .into_iter()
    .enumerate()
    {
        let tree = tree_of(node("card", NodeType::Box, vec![leaf, text("sibling")]));
        assert_eq!(mode(&tree, "card"), FLAT_COMPOSE, "case {index}");
        assert_eq!(reasons(&tree, "card"), reason, "case {index}");
    }
}

/// A list item whose text takes its color from an ancestor's `TEXT_COLOR` transition (§17.3)
/// is `FLAT_COMPOSE`: the flat canvas would draw the text at one color and the transition snap.
#[test]
fn an_item_inheriting_a_color_transition_is_compose() {
    let track = || {
        let mut anim = layout_proto::AnimationConfig::new();
        let mut t = layout_proto::AnimationTrack::new();
        t.set_property(layout_proto::AnimatedPropertyType::AnimatedPropertyTextColor);
        t.set_transition_on_change(true);
        t.set_duration_ms(200);
        anim.tracks_mut().push(t);
        anim
    };
    let colored = |mut n: UINode, argb: u32| {
        n.layout_style_mut().text_style_mut().color_mut().set_argb(argb);
        n
    };
    let mut screen = colored(
        node(
            "screen",
            NodeType::Box,
            vec![pure_card("inherits"), colored(pure_card("own"), 0xFF00_00FF)],
        ),
        0xFFFF_0000,
    );
    screen.set_animation(track());
    let tree = tree_of(screen);
    assert_eq!(mode(&tree, "inherits"), FLAT_COMPOSE);
    assert_ne!(reasons(&tree, "inherits") & FLAT_REASON_ANIMATION, 0);
    // An item that sets its own color draws it without the ancestor's transition.
    assert_ne!(mode(&tree, "own"), FLAT_COMPOSE);

    // Without the track the same item stays flat.
    let plain =
        tree_of(colored(node("screen", NodeType::Box, vec![pure_card("inherits")]), 0xFFFF_0000));
    assert_ne!(mode(&plain, "inherits"), FLAT_COMPOSE);
}
