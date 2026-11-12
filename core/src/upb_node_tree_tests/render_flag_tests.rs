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

//! Render flags: overlays, flattenable box and stack shapes, invalidation and absolute children.

use super::*;

#[test]
fn render_flags_reflect_node_traits_and_in_place_edits() {
    let tree = UpbNodeTree::parse(&sample_screen_bytes()).expect("parse");
    let root = tree.root();
    let hello = tree.find_by_id("hello");

    // `hello` is a plain static TEXT leaf with no text_style, semantic typography, or bindings.
    let hello_flags = tree.render_flags(hello);
    assert_ne!(hello_flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT, 0);
    assert_eq!(hello_flags & STYLE_MASK_TEXT_STYLE, 0);
    assert_eq!(hello_flags & RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE, 0);

    // Editing `hello` in place to add padding, a semantic h1 tag, and an opacity updates
    // `render_flags` on the same handle without bumping generation.
    let mut styled = copy_node_shallow(tree.node(hello).unwrap());
    styled.set_semantic_tag(layout_proto::SemanticTag::H1);
    styled.layout_style_mut().padding_mut().top_mut().set_dp(8.0);
    styled.layout_style_mut().set_opacity(0.5);
    let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode { handle: hello, node: styled }]);

    let updated_flags = next.render_flags(hello);
    assert_ne!(updated_flags & STYLE_MASK_PADDING, 0);
    assert_ne!(updated_flags & RENDER_FLAG_HAS_LAYOUT_STYLE, 0);
    assert_ne!(updated_flags & RENDER_FLAG_HAS_OPACITY, 0);
    assert_ne!(updated_flags & RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY, 0);
    assert_eq!(
        updated_flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT,
        0,
        "semantic heading is no longer plain static text"
    );
    assert_eq!(next.render_flags(INVALID_NODE_HANDLE), 0);
    assert_ne!(root, INVALID_NODE_HANDLE);
}

#[test]
fn subtree_overlay_flag_aggregates_bottom_up_and_tracks_edits() {
    const BIT: u64 = RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE;
    fn boxed(id: &str, children: Vec<UINode>) -> UINode {
        let mut node = UINode::new();
        node.set_id(id);
        node.set_type(NodeType::Box);
        for child in children {
            node.children_mut().push(child);
        }
        node
    }
    let mut dialog = boxed("dialog", vec![leaf("dialog_text", "Hi")]);
    dialog.set_type(NodeType::Dialog);
    let plain = boxed("plain", vec![leaf("plain_text", "Row")]);
    let list = boxed("list", vec![plain, boxed("holder", vec![dialog])]);
    let root = boxed("root", vec![list, leaf("footer", "Footer")]);
    let mut screen = UIScreen::new();
    screen.set_screen_id("overlay_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse overlay");

    let flag = |tree: &UpbNodeTree, id: &str| tree.render_flags(tree.find_by_id(id)) & BIT;
    for id in ["dialog", "holder", "list", "root"] {
        assert_ne!(flag(&tree, id), 0, "{id} is (or contains) a dialog");
    }
    for id in ["dialog_text", "plain", "plain_text", "footer"] {
        assert_eq!(flag(&tree, id), 0, "{id} has no overlay below it");
    }

    // Dropping the dialog clears the bit up the chain and reports the flipped ancestors.
    let holder = tree.find_by_id("holder");
    let (next, delta) = tree.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: holder,
        children: vec![leaf("replacement", "Plain")],
    }]);
    for id in ["holder", "list", "root"] {
        assert_eq!(flag(&next, id), 0, "{id} lost its only overlay");
    }
    for id in ["list", "root"] {
        assert!(delta.changed_handles.contains(&next.find_by_id(id)), "{id} reported");
    }

    // Giving a leaf an onAppear action sets the bit on it and every ancestor.
    let footer = next.find_by_id("footer");
    let mut appearing = copy_node_shallow(next.node(footer).unwrap());
    let mut action = layout_proto::Action::new();
    action.set_trigger("onAppear");
    appearing.actions_mut().push(action);
    let (last, delta) =
        next.with_edits(vec![TreeEdit::ReplaceNode { handle: footer, node: appearing }]);
    assert_ne!(flag(&last, "footer"), 0);
    assert_ne!(flag(&last, "root"), 0);
    assert_eq!(flag(&last, "list"), 0, "siblings are unaffected");
    assert!(delta.changed_handles.contains(&last.root()));
}

#[test]
fn flattenable_box_stack_flag_and_edit_invalidation() {
    let linked = crate::test_link::lock();
    const BIT: u64 = RENDER_FLAG_FLATTENABLE;
    fn make_stack(id: &str, children: Vec<UINode>) -> UINode {
        let mut s = UINode::new();
        s.set_id(id);
        s.set_type(NodeType::Stack);
        s.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        s.layout_style_mut().gap_mut().set_dp(8.0);
        for c in children {
            s.children_mut().push(c);
        }
        s
    }
    fn make_box(id: &str, children: Vec<UINode>) -> UINode {
        let mut b = UINode::new();
        b.set_id(id);
        b.set_type(NodeType::Box);
        b.layout_style_mut().padding_mut().top_mut().set_dp(12.0);
        b.layout_style_mut().background_color_mut().set_argb(0xFF112233);
        for c in children {
            b.children_mut().push(c);
        }
        b
    }

    // 1. Eligible Box -> Stack pair.
    let eligible_box =
        make_box("eligible_box", vec![make_stack("eligible_stack", vec![leaf("t1", "A")])]);

    // 1b. Eligible: Box with align_items="stretch" and Stack with width=100%.
    let mut full_w_stack = make_stack("stretch_full_w_stack", vec![leaf("t1b", "A2")]);
    full_w_stack.layout_style_mut().width_mut().set_percentage(1.0);
    let mut stretch_box = make_box("stretch_box", vec![full_w_stack]);
    stretch_box.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Stretch);

    // 1c. Ineligible: Stack has fixed dp width.
    let mut fixed_w_stack = make_stack("fixed_w_stack", vec![leaf("t1c", "A3")]);
    fixed_w_stack.layout_style_mut().width_mut().set_dp(120.0);
    let fixed_w_box = make_box("fixed_w_box", vec![fixed_w_stack]);

    // 2. Ineligible: Box has non-stretch align_items set.
    let mut aligned_box =
        make_box("aligned_box", vec![make_stack("aligned_stack", vec![leaf("t2", "B")])]);
    aligned_box.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);

    // 3. Ineligible: Box has 2 children.
    let multi_box = make_box(
        "multi_box",
        vec![make_stack("multi_stack", vec![leaf("t3", "C")]), leaf("extra", "D")],
    );

    // 4. Ineligible: Stack has own padding.
    let mut padded_stack = make_stack("padded_stack", vec![leaf("t4", "E")]);
    padded_stack.layout_style_mut().padding_mut().left_mut().set_dp(4.0);
    let padded_stack_box = make_box("padded_stack_box", vec![padded_stack]);

    // 5. Ineligible: Stack has flex_wrap.
    let mut wrapped_stack = make_stack("wrapped_stack", vec![leaf("t5", "F")]);
    wrapped_stack.layout_style_mut().set_flex_wrap(true);
    let wrapped_stack_box = make_box("wrapped_stack_box", vec![wrapped_stack]);

    // 6. Ineligible: Box is a list item (SemanticTag::Li).
    let mut li_box = make_box("li_box", vec![make_stack("li_stack", vec![leaf("t6", "G")])]);
    li_box.set_semantic_tag(layout_proto::SemanticTag::Li);

    // 7. Ineligible: Box has hover_style that is a Stack (style slot must never be flattenable).
    let mut hover_box = make_box("hover_box", vec![leaf("t7", "H")]);
    let mut hover_variant = UINode::new();
    hover_variant.set_type(NodeType::Stack);
    hover_box.set_hover_style(hover_variant);

    let root = make_stack(
        "root",
        vec![
            eligible_box,
            stretch_box,
            fixed_w_box,
            aligned_box,
            multi_box,
            padded_stack_box,
            wrapped_stack_box,
            li_box,
            hover_box,
        ],
    );
    let mut screen = UIScreen::new();
    screen.set_screen_id("flatten_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&linked.bytes(&screen.serialize().expect("serialize")))
        .expect("parse flatten");

    let flag = |t: &UpbNodeTree, id: &str| t.render_flags(t.find_by_id(id)) & BIT;
    assert_ne!(flag(&tree, "eligible_stack"), 0, "pure layout Stack inside Box is flattenable");
    assert_ne!(
        flag(&tree, "stretch_full_w_stack"),
        0,
        "full-width Stack inside stretch Box is flattenable"
    );
    assert_eq!(flag(&tree, "eligible_box"), 0, "Box itself does not carry the bit");
    for id in [
        "fixed_w_stack",
        "aligned_stack",
        "multi_stack",
        "padded_stack",
        "wrapped_stack",
        "li_stack",
    ] {
        assert_eq!(flag(&tree, id), 0, "{id} should not be flattenable");
    }
    let hover_slot = tree.hover_style(tree.find_by_id("hover_box"));
    assert_eq!(tree.render_flags(hover_slot) & BIT, 0, "hover_style slot is not a child");

    // Editing `eligible_stack` in place (still flattenable) reports `eligible_box` in
    // changed_handles.
    let eligible_stack_h = tree.find_by_id("eligible_stack");
    let eligible_box_h = tree.find_by_id("eligible_box");
    let mut updated_stack = copy_node_shallow(tree.node(eligible_stack_h).unwrap());
    updated_stack.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    let (tree2, delta2) = tree
        .with_edits(vec![TreeEdit::ReplaceNode { handle: eligible_stack_h, node: updated_stack }]);
    assert_ne!(flag(&tree2, "eligible_stack"), 0);
    assert!(delta2.changed_handles.contains(&eligible_stack_h));
    assert!(
        delta2.changed_handles.contains(&eligible_box_h),
        "parent Box must be invalidated when flattened Stack is edited"
    );

    // Editing `eligible_stack` to add background_color clears the bit and invalidates
    // `eligible_box`.
    let mut decorated_stack = copy_node_shallow(tree2.node(eligible_stack_h).unwrap());
    decorated_stack.layout_style_mut().background_color_mut().set_argb(0xFFFF0000);
    let (tree3, delta3) = tree2.with_edits(vec![TreeEdit::ReplaceNode {
        handle: eligible_stack_h,
        node: decorated_stack,
    }]);
    assert_eq!(flag(&tree3, "eligible_stack"), 0, "decorated Stack loses flattenable bit");
    assert!(delta3.changed_handles.contains(&eligible_box_h));

    // Replacing `multi_box`'s children with a single pure Stack sets the bit on the new Stack.
    let multi_box_h = tree3.find_by_id("multi_box");
    let (tree4, _) = tree3.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: multi_box_h,
        children: vec![make_stack("single_now", vec![leaf("t8", "I")])],
    }]);
    assert_ne!(flag(&tree4, "single_now"), 0, "newly sole Stack child becomes flattenable");
}

#[test]
fn flattenable_stack_stack_and_scroll_view_stack() {
    let linked = crate::test_link::lock();
    const BIT: u64 = RENDER_FLAG_FLATTENABLE;
    pub(super) fn stack(id: &str, children: Vec<UINode>) -> UINode {
        let mut s = UINode::new();
        s.set_id(id);
        s.set_type(NodeType::Stack);
        s.layout_style_mut().gap_mut().set_dp(4.0);
        for c in children {
            s.children_mut().push(c);
        }
        s
    }
    fn scroll(id: &str, horizontal: bool, child: UINode) -> UINode {
        let mut s = UINode::new();
        s.set_id(id);
        s.set_type(NodeType::ScrollView);
        if horizontal {
            s.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        }
        s.children_mut().push(child);
        s
    }

    // Eligible chain: outer -> mid -> inner (each sole child, parents vertical/unaligned).
    let chain = stack("outer", vec![stack("mid", vec![stack("inner", vec![leaf("a", "A")])])]);
    // Parent with explicit height or flex-grow keeps its child unflattened.
    let mut tall = stack("tall", vec![stack("tall_child", vec![leaf("b", "B")])]);
    tall.layout_style_mut().height_mut().set_dp(200.0);
    let mut grow = stack("grow", vec![stack("grow_child", vec![leaf("c", "C")])]);
    grow.layout_style_mut().set_flex_grow(1.0);
    // Parent that is a horizontal row or centers its child is not fused.
    let mut row = stack("row", vec![stack("row_child", vec![leaf("d", "D")])]);
    row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    let mut centered = stack("centered", vec![stack("centered_child", vec![leaf("e", "E")])]);
    centered.layout_style_mut().set_justify_content(layout_rust_proto::CssJustifyContent::Center);
    // ScrollView parents: vertical fuses, horizontal does not.
    let v_scroll = scroll("v_scroll", false, stack("v_scroll_child", vec![leaf("f", "F")]));
    let h_scroll = scroll("h_scroll", true, stack("h_scroll_child", vec![leaf("g", "G")]));
    // Box parents follow the same definite-height rule as Stack parents.
    fn boxed(id: &str, child: UINode) -> UINode {
        let mut b = UINode::new();
        b.set_id(id);
        b.set_type(NodeType::Box);
        b.children_mut().push(child);
        b
    }
    let plain_box = boxed("plain_box", stack("plain_box_child", vec![leaf("h", "H")]));
    let mut tall_box = boxed("tall_box", stack("tall_box_child", vec![leaf("i", "I")]));
    tall_box.layout_style_mut().height_mut().set_dp(120.0);
    let mut grow_box = boxed("grow_box", stack("grow_box_child", vec![leaf("j", "J")]));
    grow_box.layout_style_mut().set_flex_grow(1.0);

    // A padded child is blocked only by its own box model (the WS1 measurement population).
    let mut padded_child = stack("padded_child", vec![leaf("k", "K")]);
    padded_child.layout_style_mut().padding_mut().top_mut().set_dp(8.0);
    let padded = stack("padded", vec![padded_child]);

    let root = stack(
        "root",
        vec![
            chain, tall, grow, row, centered, v_scroll, h_scroll, plain_box, tall_box, grow_box,
            padded,
        ],
    );
    let mut screen = UIScreen::new();
    screen.set_screen_id("flatten_stack_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&linked.bytes(&screen.serialize().expect("serialize")))
        .expect("parse flatten");
    let flag = |t: &UpbNodeTree, id: &str| t.render_flags(t.find_by_id(id)) & BIT;

    for id in ["mid", "inner", "v_scroll_child", "plain_box_child"] {
        assert_ne!(flag(&tree, id), 0, "{id} should be flattenable");
    }
    for id in [
        "tall_child",
        "grow_child",
        "row_child",
        "centered_child",
        "h_scroll_child",
        "tall_box_child",
        "grow_box_child",
        "padded_child",
    ] {
        assert_eq!(flag(&tree, id), 0, "{id} should not be flattenable");
    }
    let blocked = |id: &str| tree.flatten_blocked_by_child_box_model(tree.find_by_id(id));
    assert!(blocked("padded_child"), "only its own padding blocks padded_child");
    for id in ["mid", "tall_child", "centered_child", "root"] {
        assert!(!blocked(id), "{id} is flattened or blocked by something else");
    }

    // Editing the innermost fused Stack invalidates every fused ancestor up to the first
    // non-flattened one, since they all render as a single Compose layout.
    let inner_h = tree.find_by_id("inner");
    let mut edited = copy_node_shallow(tree.node(inner_h).unwrap());
    edited.layout_style_mut().gap_mut().set_dp(12.0);
    let (_, delta) = tree.with_edits(vec![TreeEdit::ReplaceNode { handle: inner_h, node: edited }]);
    for id in ["mid", "outer"] {
        assert!(
            delta.changed_handles.contains(&tree.find_by_id(id)),
            "{id} must be invalidated when the fused chain changes"
        );
    }
}

#[test]
fn may_be_invalidated_flag_skips_static_auto_id_nodes() {
    assert!(is_compiler_auto_id(b"n_000000"));
    assert!(is_compiler_auto_id(b"n_4F9aZ1"));
    assert!(!is_compiler_auto_id(b""));
    assert!(!is_compiler_auto_id(b"n_"));
    assert!(!is_compiler_auto_id(b"n_1a"));
    assert!(!is_compiler_auto_id(b"node_0"));
    assert!(!is_compiler_auto_id(b"hero_title"));

    let mut auto_static = leaf("n_000042", "Static compiler node");
    auto_static.set_id("n_000042");

    let anon_static = leaf("", "Anonymous static node");

    let authored_static = leaf("custom_target", "Human-authored ID");

    let mut auto_bound = leaf("n_000099", "Bound text");
    let mut binding = layout_proto::StateBinding::new();
    binding.set_key("value");
    auto_bound.state_bindings_mut().push(binding);

    let mut auto_classed = leaf("n_000100", "Classed text");
    auto_classed.class_selectors_mut().push("card");

    // Flattenable Box -> Stack where both have compiler auto-IDs: both still get
    // RENDER_FLAG_MAY_BE_INVALIDATED because flattening ties their invalidation together.
    let mut flat_stack = UINode::new();
    flat_stack.set_id("n_000201");
    flat_stack.set_type(NodeType::Stack);
    flat_stack.children_mut().push(leaf("n_000202", "Inside flat stack"));
    let mut flat_box = UINode::new();
    flat_box.set_id("n_000200");
    flat_box.set_type(NodeType::Box);
    flat_box.children_mut().push(flat_stack);

    let mut root = UINode::new();
    root.set_id("n_000000");
    root.set_type(NodeType::Stack);
    for c in [auto_static, anon_static, authored_static, auto_bound, auto_classed, flat_box] {
        root.children_mut().push(c);
    }
    let mut screen = UIScreen::new();
    screen.set_screen_id("inv_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse");

    let root_h = tree.root();
    assert_eq!(tree.render_flags(root_h) & RENDER_FLAG_MAY_BE_INVALIDATED, 0);
    assert_eq!(
        tree.render_flags(tree.find_by_id("n_000042")) & RENDER_FLAG_MAY_BE_INVALIDATED,
        0,
        "static n_<6 base62> must not set RENDER_FLAG_MAY_BE_INVALIDATED"
    );
    let anon_h = tree.child(root_h, 1);
    assert_eq!(tree.render_flags(anon_h) & RENDER_FLAG_MAY_BE_INVALIDATED, 0);
    assert_ne!(
        tree.render_flags(tree.find_by_id("custom_target")) & RENDER_FLAG_MAY_BE_INVALIDATED,
        0,
        "human-authored id must set RENDER_FLAG_MAY_BE_INVALIDATED"
    );
    assert_ne!(
        tree.render_flags(tree.find_by_id("n_000099")) & RENDER_FLAG_MAY_BE_INVALIDATED,
        0,
        "reactive binding must set RENDER_FLAG_MAY_BE_INVALIDATED even with n_<6 base62> id"
    );
    assert_ne!(
        tree.render_flags(tree.find_by_id("n_000100")) & RENDER_FLAG_MAY_BE_INVALIDATED,
        0,
        "class selector must set RENDER_FLAG_MAY_BE_INVALIDATED even with n_<6 base62> id"
    );
    assert_ne!(
        tree.render_flags(tree.find_by_id("n_000200")) & RENDER_FLAG_MAY_BE_INVALIDATED,
        0,
        "parent Box of flattenable Stack must set RENDER_FLAG_MAY_BE_INVALIDATED"
    );
    assert_ne!(
        tree.render_flags(tree.find_by_id("n_000201")) & RENDER_FLAG_MAY_BE_INVALIDATED,
        0,
        "flattenable Stack must set RENDER_FLAG_MAY_BE_INVALIDATED"
    );
}

#[test]
fn has_absolute_child_flag_and_index_in_parent() {
    let linked = crate::test_link::lock();
    use layout_proto::{LayoutStyle, PositionType};

    let mut c0 = leaf("c0", "First");
    let mut hover = UINode::new();
    hover.set_id("c0_hover");
    c0.set_hover_style(hover);
    let c1 = leaf("c1", "Second");
    let mut c2 = leaf("c2", "Third");
    let mut abs_style = LayoutStyle::new();
    abs_style.set_position(PositionType::Absolute);
    c2.set_layout_style(abs_style);

    let mut plain_box = UINode::new();
    plain_box.set_id("plain_box");
    plain_box.set_type(NodeType::Box);
    plain_box.children_mut().push(leaf("plain_child", "Inside"));

    let mut abs_box = UINode::new();
    abs_box.set_id("abs_box");
    abs_box.set_type(NodeType::Box);
    for c in [c0, c1, c2] {
        abs_box.children_mut().push(c);
    }

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(plain_box);
    root.children_mut().push(abs_box);

    let mut screen = UIScreen::new();
    screen.set_screen_id("abs_screen");
    screen.set_root(root);
    let tree =
        UpbNodeTree::parse(&linked.bytes(&screen.serialize().expect("serialize"))).expect("parse");

    let root_h = tree.root();
    let plain_box_h = tree.find_by_id("plain_box");
    let abs_box_h = tree.find_by_id("abs_box");
    let c0_h = tree.find_by_id("c0");
    let c1_h = tree.find_by_id("c1");
    let c2_h = tree.find_by_id("c2");
    let hover_h = tree.hover_style(c0_h);

    assert_eq!(tree.index_in_parent(root_h), -1);
    assert_eq!(tree.index_in_parent(INVALID_NODE_HANDLE), -1);
    assert_eq!(tree.index_in_parent(hover_h), -1, "style variant is not a child");
    assert_eq!(tree.index_in_parent(plain_box_h), 0);
    assert_eq!(tree.index_in_parent(abs_box_h), 1);
    assert_eq!(tree.index_in_parent(c0_h), 0);
    assert_eq!(tree.index_in_parent(c1_h), 1);
    assert_eq!(tree.index_in_parent(c2_h), 2);

    assert_eq!(tree.render_flags(plain_box_h) & RENDER_FLAG_HAS_ABSOLUTE_CHILD, 0);
    assert_ne!(tree.render_flags(abs_box_h) & RENDER_FLAG_HAS_ABSOLUTE_CHILD, 0);

    // Replacing c2 with a relative node clears RENDER_FLAG_HAS_ABSOLUTE_CHILD on abs_box
    // and reports abs_box in changed_handles.
    let (tree2, delta) = tree
        .with_edits(vec![TreeEdit::ReplaceNode { handle: c2_h, node: leaf("c2", "Now relative") }]);
    assert_eq!(tree2.render_flags(abs_box_h) & RENDER_FLAG_HAS_ABSOLUTE_CHILD, 0);
    assert!(delta.changed_handles.contains(&abs_box_h));
    assert_eq!(tree2.index_in_parent(c2_h), 2);
}

#[test]
fn logging_flag_payload_and_hierarchy_navigation() {
    let linked = crate::test_link::lock();

    // Child 0: logged via tracking_id + binary logging_payload (including NUL and 0xFF bytes).
    let payload_bytes: &[u8] = &[0x08, 0x2A, 0x00, 0xFF, 0x12, 0x04, b't', b'e', b's', b't'];
    let mut logged_btn_0 = leaf("btn_0", "First Result");
    logged_btn_0.set_tracking_id("90101");
    logged_btn_0.set_tracking_type("BUTTON");
    logged_btn_0.set_tracking_description("0ahUKEwi_0");
    logged_btn_0.set_logging_payload(payload_bytes);

    // Unlogged intermediate sibling between logged_btn_0 and logged_btn_1.
    let unlogged_spacer = leaf("spacer", "unlogged");

    // Child 1: logged via tracking_id and tracking_description.
    let mut logged_btn_1 = leaf("btn_1", "Second Result");
    logged_btn_1.set_tracking_id("90102");
    logged_btn_1.set_tracking_description("0ahUKEwi_1");

    // Child 2: logged purely via opaque binary logging_payload (no tracking_id or data_attributes).
    let mut logged_btn_2 = leaf("btn_2", "Payload-Only Result");
    logged_btn_2.set_logging_payload(&[0xDE, 0xAD, 0xBE, 0xEF][..]);

    // Place all children inside an unlogged intermediate layout container (`unlogged_row`),
    // which itself is inside a logged container (`result_card`).
    let mut unlogged_row = UINode::new();
    unlogged_row.set_id("unlogged_row");
    unlogged_row.set_type(NodeType::Stack);
    unlogged_row.children_mut().push(logged_btn_0);
    unlogged_row.children_mut().push(unlogged_spacer);
    unlogged_row.children_mut().push(logged_btn_1);
    unlogged_row.children_mut().push(logged_btn_2);

    let mut result_card = UINode::new();
    result_card.set_id("result_card");
    result_card.set_type(NodeType::Box);
    result_card.set_tracking_id("90000");
    result_card.set_tracking_type("CARD");
    result_card.children_mut().push(unlogged_row);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(result_card);

    let mut screen = UIScreen::new();
    screen.set_screen_id("ve_screen");
    screen.set_root(root);

    let tree =
        UpbNodeTree::parse(&linked.bytes(&screen.serialize().expect("serialize"))).expect("parse");

    let card_h = tree.find_by_id("result_card");
    let row_h = tree.find_by_id("unlogged_row");
    let spacer_h = tree.find_by_id("spacer");
    let btn0_h = tree.find_by_id("btn_0");
    let btn1_h = tree.find_by_id("btn_1");
    let btn2_h = tree.find_by_id("btn_2");

    // Render flag verification:
    assert_ne!(tree.render_flags(card_h) & RENDER_FLAG_HAS_LOGGING, 0);
    assert_eq!(tree.render_flags(row_h) & RENDER_FLAG_HAS_LOGGING, 0);
    assert_eq!(tree.render_flags(spacer_h) & RENDER_FLAG_HAS_LOGGING, 0);
    assert_ne!(tree.render_flags(btn0_h) & RENDER_FLAG_HAS_LOGGING, 0);
    assert_ne!(
        tree.render_flags(btn1_h) & RENDER_FLAG_HAS_LOGGING,
        0,
        "data-ve/data-ved must set RENDER_FLAG_HAS_LOGGING"
    );
    assert_ne!(
        tree.render_flags(btn2_h) & RENDER_FLAG_HAS_LOGGING,
        0,
        "logging_payload alone must set RENDER_FLAG_HAS_LOGGING"
    );

    // Opaque binary payload round-trip:
    let btn0_node = tree.node(btn0_h).expect("btn_0 node");
    let actual_payload: &[u8] = btn0_node.logging_payload().into();
    assert_eq!(actual_payload, payload_bytes);

    // Hierarchy navigation skips `unlogged_row` and `spacer`:
    assert_eq!(tree.logged_parent(card_h), INVALID_NODE_HANDLE);
    assert_eq!(tree.logged_sibling_index(card_h), 0);

    assert_eq!(tree.logged_parent(btn0_h), card_h);
    assert_eq!(tree.logged_sibling_index(btn0_h), 0);

    assert_eq!(tree.logged_parent(btn1_h), card_h);
    assert_eq!(tree.logged_sibling_index(btn1_h), 1);

    assert_eq!(tree.logged_parent(btn2_h), card_h);
    assert_eq!(tree.logged_sibling_index(btn2_h), 2);

    // Shallow copy and incremental ReconcileChildren preserve logging_payload and update sibling
    // indices:
    let mut appended_btn = copy_node_shallow(btn0_node);
    appended_btn.set_id("btn_3");
    let (tree2, _) = tree.with_edits(vec![TreeEdit::ReconcileChildren {
        handle: row_h,
        children: vec![
            ChildSpec::Keep(btn0_h),
            ChildSpec::Keep(spacer_h),
            ChildSpec::Keep(btn1_h),
            ChildSpec::Keep(btn2_h),
            ChildSpec::Insert(appended_btn),
        ],
    }]);
    let btn3_h = tree2.find_by_id("btn_3");
    assert_ne!(btn3_h, INVALID_NODE_HANDLE);
    assert_eq!(tree2.logged_parent(btn3_h), card_h);
    assert_eq!(tree2.logged_sibling_index(btn3_h), 3);
    let btn3_payload: &[u8] = tree2.node(btn3_h).unwrap().logging_payload().into();
    assert_eq!(btn3_payload, payload_bytes);
}
