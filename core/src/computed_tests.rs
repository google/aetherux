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
use layout_rust_proto::{UINode, UIScreen};

const VIEWPORT: Size<f32> = Size::new(360.0, 640.0);

fn env(tokens: &dyn DimensionTokens) -> AdapterEnv<'_> {
    AdapterEnv {
        viewport: VIEWPORT,
        tokens,
        active_route: None,
        root_direction: TextDirection::Ltr,
        errored_boundaries: &[],
        pending_suspense: &[],
        memo: None,
        headless_disclosure: false,
        apple_metrics: false,
    }
}

fn node(id: &str, t: NodeType) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(t);
    n
}

fn style_of(n: &UINode, inherited: Inherited) -> ComputedLayout {
    computed_layout(n.as_view(), inherited, &env(&NoTokens))
}

const LTR_ROOT: Inherited = Inherited::root(TextDirection::Ltr);

/// `APP_BAR` / `DIALOG_ACTIONS` lay out as a `STACK`, and `AUDIO` / `ICON` /
/// `SEGMENTED_CONTROL` as a host-measured `CUSTOM` leaf.
#[test]
fn typed_builtins_lay_out_like_their_layout_kind() {
    let in_stack = Inherited {
        direction: TextDirection::Ltr,
        parent: Some(NodeType::Stack),
        no_shrink: false,
        block_flow: false,
        scroll_item: None,
        stack_axis: None,
    };
    let pairs = [
        (NodeType::AppBar, NodeType::Stack),
        (NodeType::DialogActions, NodeType::Stack),
        (NodeType::Audio, NodeType::Custom),
        (NodeType::Icon, NodeType::Custom),
        (NodeType::SegmentedControl, NodeType::Custom),
    ];
    for (typed, like) in pairs {
        let name = format!("{typed:?}");
        for horizontal in [false, true] {
            let make = |t: NodeType| {
                let mut n = node("n", t);
                n.layout_style_mut().gap_mut().set_dp(8.0);
                if horizontal {
                    n.layout_style_mut()
                        .set_direction(layout_rust_proto::StackDirection::Horizontal);
                }
                n
            };
            let (typed_node, named_node) = (make(typed), make(like));
            for inherited in [LTR_ROOT, in_stack] {
                assert_eq!(
                    style_of(&typed_node, inherited),
                    style_of(&named_node, inherited),
                    "{name} horizontal={horizontal}"
                );
                // Same inheritance apart from the parent type itself.
                assert_eq!(
                    Inherited::for_children_of(typed_node.as_view(), inherited),
                    Inherited {
                        parent: Some(typed),
                        ..Inherited::for_children_of(named_node.as_view(), inherited)
                    },
                    "{name}"
                );
            }
        }
    }
    let app_bar = style_of(&node("a", NodeType::AppBar), LTR_ROOT);
    assert_eq!((app_bar.display, app_bar.flex_direction), (Display::Flex, FlexAxis::Column));
}

#[test]
fn node_types_map_to_web_primitives() {
    let stack = style_of(&node("s", NodeType::Stack), LTR_ROOT);
    assert_eq!(stack.display, Display::Flex);
    assert_eq!(stack.flex_direction, FlexAxis::Column);
    assert_eq!(stack.position, Position::Relative);

    let mut row = node("r", NodeType::Stack);
    row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    row.layout_style_mut().set_flex_reverse(true);
    let row = style_of(&row, LTR_ROOT);
    assert_eq!(row.flex_direction, FlexAxis::Row);
    assert!(row.flex_reverse);

    let b = style_of(&node("b", NodeType::Box), LTR_ROOT);
    assert_eq!((b.display, b.position), (Display::Overlay, Position::Relative));
    let mut main = node("main", NodeType::Box);
    main.set_semantic_tag(SemanticTag::Main);
    let in_stack = Inherited {
        direction: TextDirection::Ltr,
        parent: Some(NodeType::Stack),
        no_shrink: false,
        block_flow: false,
        scroll_item: None,
        stack_axis: None,
    };
    // Below the root, `<main>` is `.ae-block`: a flex column.
    let block = style_of(&main, in_stack);
    assert_eq!((block.display, block.flex_direction), (Display::Flex, FlexAxis::Column));
    assert_eq!(block.position, Position::Relative);
    // The `<main>` root is the `.ae-screen` element on Web.
    let root = style_of(&main, LTR_ROOT);
    assert_eq!((root.display, root.flex_direction), (Display::Flex, FlexAxis::Column));
    assert_eq!(root.overflow, Size::new(Overflow::Clip, Overflow::Clip));

    let scroll = style_of(&node("sc", NodeType::ScrollView), LTR_ROOT);
    assert!(scroll.is_scroll_container);
    assert_eq!(scroll.size, Size::new(Dimension::Percent(1.0), Dimension::Percent(1.0)));
    assert_eq!(scroll.min_size, Size::new(Dimension::Length(0.0), Dimension::Length(0.0)));
    assert_eq!(scroll.overflow, Size::new(Overflow::Clip, Overflow::Clip));

    let route = style_of(&node("rt", NodeType::Route), LTR_ROOT);
    assert_eq!((route.display, route.position), (Display::Flex, Position::Static));
    let text = style_of(&node("t", NodeType::Text), LTR_ROOT);
    assert_eq!((text.display, text.position), (Display::Leaf, Position::Static));

    let mut hidden = node("h", NodeType::Stack);
    hidden.set_hidden(true);
    assert_eq!(style_of(&hidden, LTR_ROOT).display, Display::None);
    let mut none = node("n", NodeType::Box);
    none.layout_style_mut().set_display(layout_rust_proto::CssDisplay::None);
    assert_eq!(style_of(&none, LTR_ROOT).display, Display::None);
}

#[test]
fn units_resolve_tokens_and_viewport() {
    struct Tokens;
    impl DimensionTokens for Tokens {
        fn dimension(&self, key: &str) -> Option<f32> {
            (key == "space-4").then_some(16.0)
        }
    }
    let mut n = node("n", NodeType::Box);
    let mut ls = n.layout_style_mut();
    ls.width_mut().set_vw(0.5);
    ls.height_mut().set_token_key("space-4");
    ls.min_width_mut().set_token_key("missing");
    ls.max_height_mut().set_percentage(0.25);
    ls.margin_mut().left_mut().set_auto(true);
    let s = computed_layout(n.as_view(), LTR_ROOT, &env(&Tokens));
    assert_eq!(s.size, Size::new(Dimension::Length(180.0), Dimension::Length(16.0)));
    // An unloaded token leaves the field at its initial value.
    assert_eq!(s.min_size.width, Dimension::Auto);
    assert_eq!(s.max_size.height, Dimension::Percent(0.25));
    assert_eq!(s.margin.left, LengthPercentageAuto::Auto);
}

#[test]
fn logical_edges_follow_the_inherited_direction() {
    let mut n = node("n", NodeType::Stack);
    let mut ls = n.layout_style_mut();
    ls.padding_mut().left_mut().set_dp(1.0);
    ls.padding_mut().start_mut().set_dp(8.0);
    ls.border_mut().set_width(2.0);
    ls.border_mut().set_style(BorderStyle::Solid);
    ls.border_sides_mut().start_mut().width_dim_mut().set_dp(4.0);
    ls.border_sides_mut().start_mut().set_style(BorderStyle::Solid);
    // Style `none` emits no declaration: the side keeps `border`'s width.
    ls.border_sides_mut().top_mut().set_width(9.0);
    // A percentage border width is invalid CSS.
    ls.border_sides_mut().bottom_mut().width_dim_mut().set_percentage(0.5);
    ls.border_sides_mut().bottom_mut().set_style(BorderStyle::Solid);

    let rtl = style_of(&n, Inherited::root(TextDirection::Rtl));
    assert_eq!(rtl.direction, TextDirection::Rtl);
    assert_eq!(rtl.padding.right, LengthPercentage::Length(8.0));
    assert_eq!(rtl.padding.left, LengthPercentage::Length(1.0));
    assert_eq!(rtl.border, Rect { left: 2.0, right: 4.0, top: 2.0, bottom: 2.0 });

    let ltr = style_of(&n, LTR_ROOT);
    assert_eq!(ltr.padding.left, LengthPercentage::Length(8.0));
    assert_eq!(ltr.border.left, 4.0);

    // The node's own direction beats the inherited one.
    n.layout_style_mut().set_layout_direction(LayoutDirection::Ltr);
    assert_eq!(
        style_of(&n, Inherited::root(TextDirection::Rtl)).padding.left,
        LengthPercentage::Length(8.0)
    );
}

#[test]
fn flex_factors_and_scroll_children() {
    let in_scroll = Inherited {
        direction: TextDirection::Ltr,
        parent: Some(NodeType::ScrollView),
        no_shrink: true,
        block_flow: false,
        scroll_item: None,
        stack_axis: None,
    };
    let plain = node("p", NodeType::Box);
    assert_eq!(style_of(&plain, LTR_ROOT).flex_shrink, 1.0);
    assert_eq!(style_of(&plain, in_scroll).flex_shrink, 0.0);

    let mut authored = node("a", NodeType::Box);
    authored.layout_style_mut().set_flex_shrink(2.0);
    assert_eq!(style_of(&authored, in_scroll).flex_shrink, 2.0);
    authored.layout_style_mut().set_flex_shrink(-1.0);
    assert_eq!(style_of(&authored, LTR_ROOT).flex_shrink, 1.0);

    let mut grow = node("g", NodeType::Box);
    grow.layout_style_mut().set_flex_grow(1.0);
    grow.layout_style_mut().min_height_mut().set_dp(10.0);
    let g = style_of(&grow, LTR_ROOT);
    assert_eq!(g.flex_grow, 1.0);
    assert_eq!(g.min_size, Size::new(Dimension::Auto, Dimension::Length(10.0)));

    let mut ratio = node("r", NodeType::Box);
    ratio.layout_style_mut().set_aspect_ratio(-2.0);
    assert_eq!(style_of(&ratio, LTR_ROOT).aspect_ratio, None);

    let mut content = UINode::new();
    assert_eq!(style_of(&content, LTR_ROOT).box_sizing, BoxSizing::BorderBox);
    content.layout_style_mut().set_box_sizing(layout_rust_proto::BoxSizing::ContentBox);
    assert_eq!(style_of(&content, LTR_ROOT).box_sizing, BoxSizing::ContentBox);

    let mut wrap = node("w", NodeType::Stack);
    wrap.layout_style_mut().set_flex_wrap_reverse(true);
    assert!(!style_of(&wrap, LTR_ROOT).flex_wrap_reverse, "wrap-reverse needs wrap");
}

#[test]
fn alignment_position_and_overflow() {
    let mut n = node("n", NodeType::Box);
    let mut ls = n.layout_style_mut();
    ls.set_align_self(layout_rust_proto::CssAlign::Center);
    ls.set_justify_items(layout_rust_proto::CssAlign::End);
    ls.set_position(PositionType::Sticky);
    ls.set_overflow(OverflowMode::Hidden);
    ls.set_overflow_y(OverflowMode::Visible);
    ls.inset_mut().end_mut().set_dp(4.0);
    let s = style_of(&n, LTR_ROOT);
    assert_eq!(s.justify_self, Some(AlignItems::Center));
    assert_eq!(s.justify_items, Some(AlignItems::FlexEnd));
    assert_eq!(s.position, Position::Relative);
    assert_eq!(s.overflow, Size::new(Overflow::Clip, Overflow::Visible));
    assert_eq!(s.inset.right, LengthPercentageAuto::Length(4.0));
    assert_eq!(s.inset.left, LengthPercentageAuto::Auto);

    let mut leaf = node("t", NodeType::Text);
    leaf.layout_style_mut().set_position(PositionType::Unspecified);
    assert_eq!(style_of(&leaf, LTR_ROOT).position, Position::Static);
}

fn fixed(id: &str) -> UINode {
    let mut n = node(id, NodeType::Box);
    n.layout_style_mut().set_position(PositionType::Fixed);
    n
}

#[test]
fn fixed_children_are_hoisted_to_the_screen() {
    // root(Stack) > [card(Box) > [fab(fixed) > [inner(fixed)]], top(fixed),
    //                hidden(Box, hidden) > [lost(fixed)],
    //                nested(Screen) > [own(fixed)]]
    let mut root = node("root", NodeType::Stack);
    let mut card = node("card", NodeType::Box);
    let mut fab = fixed("fab");
    fab.children_mut().push(fixed("inner"));
    card.children_mut().push(fab);
    root.children_mut().push(card);
    root.children_mut().push(fixed("top"));
    let mut hidden = node("hidden", NodeType::Box);
    hidden.set_hidden(true);
    hidden.children_mut().push(fixed("lost"));
    root.children_mut().push(hidden);
    let mut nested = node("nested", NodeType::Screen);
    let mut deep = node("deep", NodeType::Stack);
    deep.children_mut().push(fixed("deep_fixed"));
    nested.children_mut().push(fixed("own"));
    nested.children_mut().push(deep);
    root.children_mut().push(nested);
    let mut screen = UIScreen::new();
    screen.set_root(root);
    let tree = UpbNodeTree::from_screen(screen);
    let env = env(&NoTokens);
    let id = |h: NodeHandle| tree.node(h).unwrap().id().to_str().unwrap().to_string();

    let wrapper = screen_solve(&tree, &env).unwrap();
    let ids: Vec<(String, bool)> =
        wrapper.children.iter().map(|c| (id(c.handle), c.hoisted)).collect();
    assert_eq!(
        ids,
        [("root", false), ("fab", true), ("inner", true), ("top", true)]
            .map(|(s, h)| (s.to_string(), h))
    );
    assert!(wrapper.children[1..].iter().all(|c| c.style.position == Position::Fixed));

    // In their parents' solves the fixed children are excluded.
    let root_solve = container_solve(&tree, tree.root(), &env).unwrap();
    let top = &root_solve.children[1];
    assert_eq!((id(top.handle).as_str(), top.style.display), ("top", Display::None));
    let card_solve = container_solve(&tree, tree.child(tree.root(), 0), &env).unwrap();
    assert_eq!(card_solve.children[0].style.display, Display::None);

    // A nested Screen keeps its direct fixed child and hoists deeper ones.
    let nested_h = tree.child(tree.root(), 3);
    let nested_solve = container_solve(&tree, nested_h, &env).unwrap();
    let ids: Vec<(String, bool, Display)> =
        nested_solve.children.iter().map(|c| (id(c.handle), c.hoisted, c.style.display)).collect();
    assert_eq!(
        ids,
        [
            ("own".to_string(), false, Display::Overlay),
            ("deep".to_string(), false, Display::Flex),
            ("deep_fixed".to_string(), true, Display::Overlay),
        ]
    );

    // Leaves are not containers.
    let mut leaf_screen = UIScreen::new();
    leaf_screen.set_root(node("t", NodeType::Text));
    let leaf_tree = UpbNodeTree::from_screen(leaf_screen);
    assert!(container_solve(&leaf_tree, leaf_tree.root(), &env).is_none());
}

fn with_prop(mut n: UINode, key: &str, value: &str) -> UINode {
    let mut lit = layout_rust_proto::LiteralValue::new();
    lit.set_string_value(value);
    n.component_props_mut().insert(key, lit);
    n
}

fn tree_of(root: UINode) -> UpbNodeTree {
    let mut screen = UIScreen::new();
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

fn ids(tree: &UpbNodeTree, handles: impl IntoIterator<Item = NodeHandle>) -> Vec<String> {
    handles.into_iter().map(|h| tree.node(h).unwrap().id().to_str().unwrap().to_string()).collect()
}

#[test]
fn display_selects_the_kind() {
    let with_display = |t: NodeType, d: &str| {
        use aether_style_kv::CssKeyword;
        let mut n = node("n", t);
        n.layout_style_mut().set_display(CssDisplay::from_css(d).unwrap());
        n
    };
    // `display: flex` on a Box: CSS's row axis unless `direction` is authored.
    let flex = style_of(&with_display(NodeType::Box, "flex"), LTR_ROOT);
    assert_eq!((flex.display, flex.flex_direction), (Display::Flex, FlexAxis::Row));
    let mut col = with_display(NodeType::Box, "inline-flex");
    col.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    assert_eq!(style_of(&col, LTR_ROOT).flex_direction, FlexAxis::Column);
    // A bare reversal is emitted as `column-reverse`.
    let mut rev = with_display(NodeType::Box, "flex");
    rev.layout_style_mut().set_flex_reverse(true);
    let rev = style_of(&rev, LTR_ROOT);
    assert_eq!((rev.flex_direction, rev.flex_reverse), (FlexAxis::Column, true));

    // `display: block` is approximated as `.ae-block`, with no axis.
    let mut block = with_display(NodeType::Stack, "block");
    block.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    let block = style_of(&block, LTR_ROOT);
    assert_eq!((block.display, block.flex_direction), (Display::Flex, FlexAxis::Column));

    assert_eq!(style_of(&with_display(NodeType::Box, "grid"), LTR_ROOT).display, Display::Overlay);
    assert_eq!(style_of(&with_display(NodeType::Stack, "grid"), LTR_ROOT).display, Display::Leaf);
    assert_eq!(
        style_of(&with_display(NodeType::Box, "inline-block"), LTR_ROOT).display,
        Display::Leaf
    );
    // Host-measured nodes keep their measure.
    assert_eq!(style_of(&with_display(NodeType::Text, "flex"), LTR_ROOT).display, Display::Leaf);
    // `display: contents` is never a solver child.
    assert_eq!(
        style_of(&with_display(NodeType::Stack, "contents"), LTR_ROOT).display,
        Display::None
    );
}

#[test]
fn semantic_boxes_are_blocks_whose_children_keep_their_size() {
    let tagged = |id: &str, tag: SemanticTag| {
        let mut n = node(id, NodeType::Box);
        n.set_semantic_tag(tag);
        n
    };
    let mut section = tagged("section", SemanticTag::Section);
    section.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    section.children_mut().push(node("child", NodeType::Box));
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(section);
    root.children_mut().push(tagged("table", SemanticTag::Table));
    root.children_mut().push(node("lazy", NodeType::LazyView));
    let tree = tree_of(root);
    let env = env(&NoTokens);

    let root_solve = container_solve(&tree, tree.root(), &env).unwrap();
    let kinds: Vec<(Display, FlexAxis)> =
        root_solve.children.iter().map(|c| (c.style.display, c.style.flex_direction)).collect();
    assert_eq!(
        kinds,
        [
            // An authored `direction` is emitted inline for `.ae-block`.
            (Display::Flex, FlexAxis::Row),
            (Display::Leaf, FlexAxis::Row),
            (Display::Flex, FlexAxis::Column),
        ]
    );
    // The Stack's children shrink; the `.ae-block`'s do not.
    assert_eq!(root_solve.children[0].style.flex_shrink, 1.0);
    let section_solve = container_solve(&tree, tree.child(tree.root(), 0), &env).unwrap();
    assert_eq!(section_solve.children[0].style.flex_shrink, 0.0);
}

#[test]
fn contents_wrappers_are_flattened() {
    // scroll(ScrollView) > [a, each(Each) > [r1, r2], boundary(ErrorBoundary) > [b],
    //                       gone(Each, hidden) > [x]]
    let mut each = node("each", NodeType::Each);
    each.children_mut().push(node("r1", NodeType::Box));
    each.children_mut().push(node("r2", NodeType::Box));
    let mut boundary = node("boundary", NodeType::ErrorBoundary);
    boundary.children_mut().push(node("b", NodeType::Box));
    let mut gone = node("gone", NodeType::Each);
    gone.set_hidden(true);
    gone.children_mut().push(node("x", NodeType::Box));
    let mut scroll = node("scroll", NodeType::ScrollView);
    scroll.children_mut().push(node("a", NodeType::Box));
    scroll.children_mut().push(each);
    scroll.children_mut().push(boundary);
    scroll.children_mut().push(gone);
    let tree = tree_of(scroll);
    let env = env(&NoTokens);

    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    assert_eq!(ids(&tree, solve.children.iter().map(|c| c.handle)), ["a", "r1", "r2", "b"]);
    assert_eq!(ids(&tree, solve.flattened.iter().copied()), ["each", "boundary"]);
    // EACH has no element, so its rows are the scroll's DOM children and
    // keep their size; an ERROR_BOUNDARY element's children are not.
    let shrink: Vec<f32> = solve.children.iter().map(|c| c.style.flex_shrink).collect();
    assert_eq!(shrink, [0.0, 0.0, 0.0, 1.0]);
    // A wrapper is not a container of its own.
    assert!(container_solve(&tree, tree.child(tree.root(), 1), &env).is_none());
}

#[test]
fn suspense_shows_its_fallback_only_while_pending_and_boundaries_only_when_errored() {
    // scroll(ScrollView) > [suspense(Suspense) > [fallback(Fallback) > [spinner], real],
    //                       boundary(ErrorBoundary) > [ok, fallback2(Fallback) > [oops]]]
    let mut fallback = node("fallback", NodeType::Fallback);
    fallback.children_mut().push(node("spinner", NodeType::Box));
    let mut suspense = node("suspense", NodeType::Suspense);
    suspense.children_mut().push(fallback);
    suspense.children_mut().push(node("real", NodeType::Box));
    let mut fallback2 = node("fallback2", NodeType::Fallback);
    fallback2.children_mut().push(node("oops", NodeType::Box));
    let mut boundary = node("boundary", NodeType::ErrorBoundary);
    boundary.children_mut().push(node("ok", NodeType::Box));
    boundary.children_mut().push(fallback2);
    let mut root = node("scroll", NodeType::ScrollView);
    root.children_mut().push(suspense);
    root.children_mut().push(boundary);
    let tree = tree_of(root);
    let env = env(&NoTokens);

    // Streaming replaces the Suspense slot with its content: no box, and
    // its children are the scroll's DOM children, which keep their size.
    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    let shown = |solve: &ContainerSolve| -> Vec<(String, Display)> {
        solve
            .children
            .iter()
            .map(|c| (ids(&tree, [c.handle])[0].clone(), c.style.display))
            .collect()
    };
    assert_eq!(
        shown(&solve),
        [
            ("fallback".to_string(), Display::None),
            ("real".to_string(), Display::Overlay),
            ("ok".to_string(), Display::Overlay),
            ("fallback2".to_string(), Display::None),
        ]
    );
    assert_eq!(ids(&tree, solve.flattened.iter().copied()), ["suspense", "boundary"]);
    assert_eq!(solve.children[1].style.flex_shrink, 0.0);
    assert!(container_solve(&tree, tree.child(tree.root(), 0), &env).is_none());

    // Rule 4e: an errored boundary shows its FALLBACK, a block, instead.
    let errored = ["boundary".to_string()];
    let env = AdapterEnv { errored_boundaries: &errored, ..env };
    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    assert_eq!(
        shown(&solve)[2..],
        [("ok".to_string(), Display::None), ("fallback2".to_string(), Display::Flex)]
    );
    let fallback2 = &solve.children[3].style;
    assert_eq!(fallback2.flex_direction, FlexAxis::Column);
    let fallback2_solve = container_solve(&tree, solve.children[3].handle, &env).unwrap();
    assert_eq!(ids(&tree, fallback2_solve.children.iter().map(|c| c.handle)), ["oops"]);
    // The Suspense's FALLBACK stays hidden: the boundary's error is its own.
    assert_eq!(solve.children[0].style.display, Display::None);

    // Rule 4d: a pending Suspense lays out its FALLBACK, a block, and no box for
    // its content (which hosts keep mounted, hidden); the boundary is unaffected.
    let pending = ["suspense".to_string()];
    let env = AdapterEnv { errored_boundaries: &[], pending_suspense: &pending, ..env };
    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    assert_eq!(
        shown(&solve),
        [
            ("fallback".to_string(), Display::Flex),
            ("real".to_string(), Display::None),
            ("ok".to_string(), Display::Overlay),
            ("fallback2".to_string(), Display::None),
        ]
    );
    assert_eq!(solve.children[0].style.flex_direction, FlexAxis::Column);
    let fallback_solve = container_solve(&tree, solve.children[0].handle, &env).unwrap();
    assert_eq!(ids(&tree, fallback_solve.children.iter().map(|c| c.handle)), ["spinner"]);
    // A pending list item has no record of its own either.
    assert!(item_solve(&tree, solve.children[1].handle, &env).is_none());

    // An id that names no Suspense (or an ERROR_BOUNDARY) changes nothing.
    let other = ["boundary".to_string(), "nope".to_string()];
    let env = AdapterEnv { pending_suspense: &other, ..env };
    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    assert_eq!(solve.children[0].style.display, Display::None);
    assert_eq!(solve.children[1].style.display, Display::Overlay);
    assert_eq!(solve.children[2].style.display, Display::Overlay);
}

#[test]
fn a_scroll_item_height_sizes_each_row() {
    // scroll(ScrollView, itemHeight 56) > [a, each(Each) > [r1], tall(height 80),
    //                                      boundary(ErrorBoundary) > [b]]
    let mut each = node("each", NodeType::Each);
    each.children_mut().push(node("r1", NodeType::Box));
    let mut tall = node("tall", NodeType::Box);
    tall.layout_style_mut().height_mut().set_dp(80.0);
    let mut boundary = node("boundary", NodeType::ErrorBoundary);
    boundary.children_mut().push(node("b", NodeType::Box));
    let mut scroll = node("scroll", NodeType::ScrollView);
    scroll.set_scroll_item_height(56);
    scroll.children_mut().push(node("a", NodeType::Box));
    scroll.children_mut().push(each);
    scroll.children_mut().push(tall);
    scroll.children_mut().push(boundary);
    let tree = tree_of(scroll);
    let env = env(&NoTokens);
    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    let heights: Vec<Dimension> = solve.children.iter().map(|c| c.style.size.height).collect();
    // An EACH row is a DOM child of the scroll; an ERROR_BOUNDARY's is not.
    assert_eq!(
        heights,
        [
            Dimension::Length(56.0),
            Dimension::Length(56.0),
            Dimension::Length(80.0),
            Dimension::Auto,
        ]
    );

    // A horizontal scroll sizes widths.
    let mut row = node("row", NodeType::ScrollView);
    row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    row.set_scroll_item_height(120);
    row.children_mut().push(node("c", NodeType::Box));
    let tree = tree_of(row);
    let solve = container_solve(&tree, tree.root(), &env).unwrap();
    let c = &solve.children[0].style;
    assert_eq!((c.size.width, c.size.height), (Dimension::Length(120.0), Dimension::Auto));
}

#[test]
fn a_fixed_layer_lays_out_a_subtree_fixed_nodes_against_the_viewport() {
    // root(Stack) > [card(Box) > [fab(fixed)]]
    let mut card = node("card", NodeType::Box);
    card.children_mut().push(fixed("fab"));
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(card);
    let tree = tree_of(root);
    let env = env(&NoTokens);
    let card_h = tree.child(tree.root(), 0);

    let layer = fixed_layer_solve(&tree, card_h, &env).unwrap();
    assert_eq!(ids(&tree, layer.children.iter().map(|c| c.handle)), ["fab"]);
    assert!(layer.children[0].hoisted);
    assert_eq!(
        layer.style.size,
        Size::new(Dimension::Length(VIEWPORT.width), Dimension::Length(VIEWPORT.height))
    );
    // The subtree wrapper still lists the fab, flagged hoisted.
    let wrapper = subtree_solve(&tree, card_h, &env).unwrap();
    assert_eq!(ids(&tree, wrapper.children.iter().map(|c| c.handle)), ["card", "fab"]);
}

#[test]
fn an_item_solve_keeps_one_record_and_drops_the_padding() {
    // scroll(ScrollView, padding 8, align center) > [each(Each) > [r1, r2], fab(fixed)]
    let mut each = node("each", NodeType::Each);
    each.children_mut().push(node("r1", NodeType::Box));
    each.children_mut().push(node("r2", NodeType::Box));
    let mut fab = node("fab", NodeType::Box);
    fab.layout_style_mut().set_position(PositionType::Fixed);
    let mut scroll = node("scroll", NodeType::ScrollView);
    scroll.layout_style_mut().padding_mut().top_mut().set_dp(8.0);
    scroll.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Center);
    scroll.children_mut().push(each);
    scroll.children_mut().push(fab);
    let tree = tree_of(scroll);
    let env = env(&NoTokens);
    let each_h = tree.child(tree.root(), 0);

    let solve = item_solve(&tree, tree.child(each_h, 1), &env).unwrap();
    assert_eq!(ids(&tree, solve.children.iter().map(|c| c.handle)), ["r2"]);
    assert_eq!(solve.style.padding, Rect::default());
    assert_eq!(solve.style.size, Size::new(Dimension::Auto, Dimension::Auto));
    assert!(!solve.style.is_scroll_container);
    assert_eq!(solve.style.align_items, Some(AlignItems::Center));
    // A percentage height resolves against the scroll's content box.
    let mut pct = solve.clone();
    pct.children[0].style.size.height = Dimension::Percent(0.5);
    pct.children[0].style.max_size.height = Dimension::Percent(1.0);
    resolve_item_percent_heights(&mut pct, 400.0);
    assert_eq!(pct.children[0].style.size.height, Dimension::Length(200.0));
    assert_eq!(pct.children[0].style.max_size.height, Dimension::Length(400.0));
    // No in-flow record: a fixed child, a flattened wrapper, the root.
    assert!(item_solve(&tree, tree.child(tree.root(), 1), &env).is_none());
    assert!(item_solve(&tree, each_h, &env).is_none());
    assert!(item_solve(&tree, tree.root(), &env).is_none());
}

#[test]
fn headless_disclosure_lays_out_details_as_blocks() {
    let disclosure = |id: &str, tag: SemanticTag| {
        let mut n = node(id, NodeType::Box);
        n.set_semantic_tag(tag);
        n
    };
    let details = |id: &str, open: bool| {
        let mut d = disclosure(id, SemanticTag::Details);
        d.set_details_open(open);
        d.children_mut().push(disclosure(&format!("{id}_summary"), SemanticTag::Summary));
        d.children_mut().push(node(&format!("{id}_body"), NodeType::Text));
        d
    };
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(details("open", true));
    root.children_mut().push(details("closed", false));
    let tree = tree_of(root);
    let open_h = tree.child(tree.root(), 0);
    let closed_h = tree.child(tree.root(), 1);

    // The platform path: the host's disclosure widget measures and draws both.
    let platform = env(&NoTokens);
    let root_solve = container_solve(&tree, tree.root(), &platform).unwrap();
    assert_eq!(root_solve.children[0].style.display, Display::Leaf);
    assert!(container_solve(&tree, open_h, &platform).is_none());

    // Headless: block containers, and a closed one shows only its summary.
    let headless = AdapterEnv { headless_disclosure: true, ..env(&NoTokens) };
    let root_solve = container_solve(&tree, tree.root(), &headless).unwrap();
    assert_eq!(root_solve.children[0].style.display, Display::Flex);
    assert_eq!(root_solve.children[0].style.flex_direction, FlexAxis::Column);
    let shown = |h| {
        container_solve(&tree, h, &headless)
            .unwrap()
            .children
            .iter()
            .map(|c| c.style.display)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(open_h), vec![Display::Flex, Display::Leaf]);
    assert_eq!(shown(closed_h), vec![Display::Flex, Display::None]);
}

#[test]
fn only_the_active_route_is_laid_out() {
    let route = |id: &str, path: &str| with_prop(node(id, NodeType::Route), "path", path);
    let mut router = with_prop(node("router", NodeType::Router), "initialPath", "/b");
    router.children_mut().push(route("a", "/a"));
    // Leading slashes are ignored, and routes may sit below a wrapper.
    let mut wrapper = node("wrapper", NodeType::Stack);
    wrapper.children_mut().push(route("b", "b"));
    router.children_mut().push(wrapper);
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(router);
    root.children_mut().push(route("loose", "/x"));
    let tree = tree_of(root);
    let router_h = tree.child(tree.root(), 0);
    let wrapper_h = tree.child(router_h, 1);
    let displays = |env: &AdapterEnv<'_>| {
        let a = container_solve(&tree, router_h, env).unwrap().children[0].style.display;
        let b = container_solve(&tree, wrapper_h, env).unwrap().children[0].style.display;
        (a, b)
    };

    // The landing route until the host publishes `sys.active_route`.
    assert_eq!(displays(&env(&NoTokens)), (Display::None, Display::Flex));
    let at = |route: &'static str| AdapterEnv {
        viewport: VIEWPORT,
        tokens: &NoTokens,
        active_route: Some(route),
        root_direction: TextDirection::Ltr,
        errored_boundaries: &[],
        pending_suspense: &[],
        memo: None,
        headless_disclosure: false,
        apple_metrics: false,
    };
    assert_eq!(displays(&at("a")), (Display::Flex, Display::None));
    // No match: the first route.
    assert_eq!(displays(&at("/missing")), (Display::Flex, Display::None));
    // A ROUTE outside any ROUTER always shows.
    let root_solve = container_solve(&tree, tree.root(), &env(&NoTokens)).unwrap();
    assert_eq!(root_solve.children[1].style.display, Display::Flex);
}

#[test]
fn direction_is_inherited_through_the_tree() {
    let mut root = node("root", NodeType::Stack);
    let mut rtl = node("rtl", NodeType::Stack);
    rtl.layout_style_mut().set_layout_direction(LayoutDirection::Rtl);
    let mut auto = node("auto", NodeType::Box);
    auto.layout_style_mut().set_layout_direction(LayoutDirection::Auto);
    rtl.children_mut().push(auto);
    root.children_mut().push(rtl);
    let mut screen = UIScreen::new();
    screen.set_root(root);
    let tree = UpbNodeTree::from_screen(screen);
    let auto_h = tree.child(tree.child(tree.root(), 0), 0);
    let inherited = inherited_for(&tree, auto_h, &env(&NoTokens));
    assert_eq!(inherited.direction, TextDirection::Rtl);
    assert_eq!(inherited.parent, Some(NodeType::Stack));
    let solve = container_solve(&tree, auto_h, &env(&NoTokens)).unwrap();
    assert_eq!(solve.style.direction, TextDirection::Rtl);
}

#[test]
fn dialog_and_drawer_are_excluded_from_parent_flex_flow() {
    let mut stack = node("stack", NodeType::Stack);
    stack.layout_style_mut().gap_mut().set_dp(12.0);
    stack.children_mut().push(node("child_a", NodeType::Text));
    stack.children_mut().push(node("dialog", NodeType::Dialog));
    stack.children_mut().push(node("drawer", NodeType::Drawer));
    let tree = tree_of(stack);
    let solve = container_solve(&tree, tree.root(), &env(&NoTokens)).unwrap();
    assert_eq!(solve.children[0].style.display, Display::Leaf);
    assert_eq!(solve.children[1].style.display, Display::None);
    assert_eq!(solve.children[2].style.display, Display::None);
}

#[test]
fn authored_display_block_ignores_child_flex_factors() {
    let mut parent = node("block_parent", NodeType::Box);
    parent.set_semantic_tag(SemanticTag::Main);
    parent.layout_style_mut().set_display(CssDisplay::Block);
    let mut child = node("child", NodeType::Box);
    child.layout_style_mut().set_flex_grow(1.0);
    child.layout_style_mut().set_flex_shrink(1.0);
    child.layout_style_mut().flex_basis_mut().set_percentage(0.0);
    parent.children_mut().push(child);
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(parent);
    let tree = tree_of(root);
    let block_h = tree.child(tree.root(), 0);
    let solve = container_solve(&tree, block_h, &env(&NoTokens)).unwrap();
    let child_style = &solve.children[0].style;
    assert_eq!(child_style.flex_grow, 0.0);
    assert_eq!(child_style.flex_shrink, 0.0);
    assert_eq!(child_style.flex_basis, Dimension::Auto);
}

/// A collapsing header's container lays out as the clients draw it at rest (§13): the header
/// spans the width at the expanded height over the scroll view, whose content is inset by it.
#[test]
fn collapsing_header_overlays_the_header_on_the_inset_scroll_view() {
    let mut root = node("inbox", NodeType::Box);
    root.collapsing_header_mut().set_variant(layout_rust_proto::CollapsingHeaderVariant::Large);
    root.children_mut().push(node("bar", NodeType::Box));
    root.children_mut().push(node("list", NodeType::ScrollView));
    let tree = tree_of(root);
    for (apple, expanded) in [(false, 152.0), (true, 96.0)] {
        let env = AdapterEnv { apple_metrics: apple, ..env(&NoTokens) };
        let solve = container_solve(&tree, tree.root(), &env).unwrap();
        assert_eq!(solve.style.display, Display::Overlay);
        let header = &solve.children[0].style;
        assert_eq!(header.size.height, Dimension::Length(expanded));
        assert_eq!(header.size.width, Dimension::Percent(1.0));
        let scroll = &solve.children[1].style;
        assert_eq!(scroll.padding.top, LengthPercentage::Length(expanded));
        assert_eq!(scroll.size.height, Dimension::Percent(1.0));
    }
    // Without the shape, a plain box.
    let mut plain = node("plain", NodeType::Box);
    plain.collapsing_header_mut().set_snap(true);
    plain.children_mut().push(node("only", NodeType::Box));
    let tree = tree_of(plain);
    let solve = container_solve(&tree, tree.root(), &env(&NoTokens)).unwrap();
    assert_eq!(solve.children[0].style.size.height, Dimension::Auto);
}
