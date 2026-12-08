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

//! Planner tests over a mock tree whose render flags are derived from its
//! style fields the way `UpbNodeTree` derives them. The cases port
//! `LazyScrollTest.kt` (Android) and `LazyScrollTest.swift` (iOS).

use std::borrow::Cow;

use super::*;
use crate::LazyScrollKeepReason as Keep;

const TEXT: u32 = 2;

#[derive(Clone, Default)]
struct MockNode {
    node_type: u32,
    children: Vec<usize>,
    /// Extra trait bits, e.g. a background color.
    extra_flags: u64,
    hidden: bool,
    has_visibility_binding: bool,
    overlay: bool,
    justify: String,
    align: String,
    horizontal: bool,
    wrap: bool,
    gap: Option<Length>,
    padding: Insets,
    full_width: bool,
    height: Option<Length>,
    max_height: Option<Length>,
    min_width: Option<Length>,
    max_width: Option<Length>,
    align_self: String,
    content_box: bool,
    positioned: bool,
    has_class: bool,
    image_width: i32,
    image_height: i32,
    flex_grow: f32,
    flex_shrink: Option<f32>,
    aspect_ratio: f32,
    scroll_item_height: Option<f32>,
    virtualization_off: bool,
    weight: u32,
}

#[derive(Default)]
struct Tree {
    nodes: Vec<MockNode>,
    overrides: Vec<&'static str>,
}

impl Tree {
    fn add(&mut self, node_type: u32, children: Vec<usize>) -> usize {
        self.nodes.push(MockNode { node_type, children, weight: 1, ..Default::default() });
        self.nodes.len() - 1
    }
    fn text(&mut self) -> usize {
        self.add(TEXT, vec![])
    }
    fn texts(&mut self, n: usize) -> Vec<usize> {
        (0..n).map(|_| self.text()).collect()
    }
    fn stack(&mut self, children: Vec<usize>) -> usize {
        self.add(NODE_TYPE_STACK, children)
    }
    fn each(&mut self, children: Vec<usize>) -> usize {
        let e = self.add(NODE_TYPE_EACH, children);
        self.nodes[e].extra_flags =
            RENDER_FLAG_HAS_REACTIVE_BINDINGS | RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE;
        e
    }
    fn scroll(&mut self, children: Vec<usize>) -> usize {
        self.add(NODE_TYPE_SCROLL_VIEW, children)
    }
    fn m(&mut self, n: usize) -> &mut MockNode {
        &mut self.nodes[n]
    }

    fn own_flags(&self, n: usize) -> u64 {
        let node = &self.nodes[n];
        let mut f = node.extra_flags;
        let has_container_layout = !node.justify.is_empty()
            || !node.align.is_empty()
            || node.gap.is_some()
            || node.horizontal
            || node.wrap;
        if has_container_layout {
            f |= RENDER_FLAG_HAS_CONTAINER_LAYOUT | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if !node.justify.is_empty() {
            f |= RENDER_FLAG_HAS_JUSTIFY_CONTENT;
        }
        if !matches!(node.align.as_str(), "" | "stretch") {
            f |= RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS;
        }
        if node.gap.is_some() {
            f |= RENDER_FLAG_HAS_GAP;
        }
        if node.horizontal {
            f |= RENDER_FLAG_IS_HORIZONTAL_STACK;
        }
        if node.wrap {
            f |= RENDER_FLAG_HAS_FLEX_WRAP;
        }
        if node.padding != Insets::default() {
            f |= RENDER_FLAG_STYLE_PADDING | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if node.full_width
            || node.height.is_some()
            || node.max_height.is_some()
            || node.image_width > 0
            || node.image_height > 0
        {
            f |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if node.full_width {
            f |= RENDER_FLAG_IS_FULL_WIDTH;
        }
        if node.height.is_some() || node.image_height > 0 {
            f |= RENDER_FLAG_HAS_EXPLICIT_HEIGHT;
        }
        if node.image_width > 0 {
            f |= RENDER_FLAG_HAS_EXPLICIT_WIDTH;
        }
        if node.max_height.is_some() {
            f |= RENDER_FLAG_HAS_MIN_MAX_HEIGHT;
        }
        if node.min_width.is_some() || node.max_width.is_some() {
            f |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS
                | RENDER_FLAG_HAS_MIN_MAX_WIDTH
                | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if !node.align_self.is_empty() {
            f |= RENDER_FLAG_HAS_ALIGN_SELF
                | RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT
                | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if node.positioned {
            f |= RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if node.has_class {
            f |= RENDER_FLAG_HAS_CLASS_SELECTORS;
        }
        if node.flex_grow > 0.0 || node.flex_shrink.is_some() || node.aspect_ratio > 0.0 {
            f |= RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX | RENDER_FLAG_HAS_LAYOUT_STYLE;
        }
        if node.aspect_ratio > 0.0 {
            f |= RENDER_FLAG_HAS_ASPECT_RATIO;
        }
        if node.hidden || node.has_visibility_binding {
            f |= RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY;
        }
        if node.overlay {
            f |= RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE;
        }
        with_node_type(f, node.node_type)
    }

    fn subtree_has_overlay(&self, n: usize) -> bool {
        self.nodes[n].overlay || self.nodes[n].children.iter().any(|&c| self.subtree_has_overlay(c))
    }
}

impl LazyScrollHost for Tree {
    type Node = usize;

    fn render_flags(&self, n: usize) -> u64 {
        let mut f = self.own_flags(n);
        if self.subtree_has_overlay(n) {
            f |= RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE;
        }
        f
    }
    fn child_count(&self, n: usize) -> usize {
        self.nodes[n].children.len()
    }
    fn child(&self, n: usize, i: usize) -> usize {
        self.nodes[n].children[i]
    }
    fn is_hidden(&self, n: usize) -> bool {
        self.nodes[n].hidden
    }
    fn justify_content(&self, n: usize) -> Cow<'_, str> {
        Cow::Borrowed(&self.nodes[n].justify)
    }
    fn align_items(&self, n: usize) -> Cow<'_, str> {
        Cow::Borrowed(&self.nodes[n].align)
    }
    fn gap(&self, n: usize) -> Option<Length> {
        self.nodes[n].gap
    }
    fn padding(&self, n: usize) -> Insets {
        self.nodes[n].padding
    }
    fn height(&self, n: usize) -> Option<Length> {
        self.nodes[n].height
    }
    fn max_height(&self, n: usize) -> Option<Length> {
        self.nodes[n].max_height
    }
    fn min_width(&self, n: usize) -> Option<Length> {
        self.nodes[n].min_width
    }
    fn max_width(&self, n: usize) -> Option<Length> {
        self.nodes[n].max_width
    }
    fn align_self(&self, n: usize) -> Cow<'_, str> {
        Cow::Borrowed(&self.nodes[n].align_self)
    }
    fn is_content_box(&self, n: usize) -> bool {
        self.nodes[n].content_box
    }
    fn is_positioned(&self, n: usize) -> bool {
        self.nodes[n].positioned
    }
    fn image_width(&self, n: usize) -> i32 {
        self.nodes[n].image_width
    }
    fn image_height(&self, n: usize) -> i32 {
        self.nodes[n].image_height
    }
    fn flex_grow(&self, n: usize) -> f32 {
        self.nodes[n].flex_grow
    }
    fn flex_shrink(&self, n: usize) -> Option<f32> {
        self.nodes[n].flex_shrink
    }
    fn aspect_ratio(&self, n: usize) -> f32 {
        self.nodes[n].aspect_ratio
    }
    fn scroll_item_height(&self, n: usize) -> Option<f32> {
        self.nodes[n].scroll_item_height
    }
    fn virtualization_explicitly_off(&self, n: usize) -> bool {
        self.nodes[n].virtualization_off
    }
    fn has_host_override(&self, kind: &str) -> bool {
        self.overrides.iter().any(|o| o.eq_ignore_ascii_case(kind))
    }
    fn item_weight(&self, n: usize) -> u32 {
        self.nodes[n].weight
    }
}

fn plan(tree: &Tree, sv: usize) -> Result<LazyScrollPlan<usize>, Keep> {
    plan_lazy_scroll_items(tree, sv, false)
}

fn decide(tree: &Tree, sv: usize) -> Result<LazyScrollPlan<usize>, Keep> {
    decide_lazy_scroll(tree, sv, &LazyScrollOptions::default())
}

fn nodes(plan: &LazyScrollPlan<usize>) -> Vec<usize> {
    plan.items.iter().map(|i| i.node).collect()
}

fn gaps(plan: &LazyScrollPlan<usize>) -> Vec<f32> {
    plan.items.iter().map(|i| i.top_gap_dp).collect()
}

/// `<ScrollView><Stack gap=12 padding=16>{rows}</Stack></ScrollView>`, the
/// common feed shape.
fn feed(tree: &mut Tree, rows: usize) -> (usize, usize, Vec<usize>) {
    let rows = tree.texts(rows);
    let wrapper = tree.stack(rows.clone());
    tree.m(wrapper).gap = Some(Length::Dp(12.0));
    tree.m(wrapper).padding = Insets {
        top: Some(Length::Dp(16.0)),
        bottom: Some(Length::Dp(16.0)),
        left: Some(Length::Dp(16.0)),
        right: Some(Length::Dp(16.0)),
        ..Default::default()
    };
    let sv = tree.scroll(vec![wrapper]);
    (sv, wrapper, rows)
}

#[test]
fn hoists_plain_wrapper_and_spaces_items_by_its_gap() {
    let mut t = Tree::default();
    let (sv, wrapper, rows) = feed(&mut t, 10);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.wrapper, Some(wrapper));
    assert_eq!(nodes(&p), rows);
    assert!(p.items.iter().all(|i| i.container == wrapper && !i.placeholder));
    let mut expected = vec![12.0; 10];
    expected[0] = 0.0;
    assert_eq!(gaps(&p), expected);
    assert_eq!(
        p.content_padding(false),
        EdgesDp { top: 16.0, right: 16.0, bottom: 16.0, left: 16.0 }
    );
}

#[test]
fn items_are_scroll_view_children_without_wrapper() {
    let mut t = Tree::default();
    let rows = t.texts(9);
    let sv = t.scroll(rows.clone());
    t.m(sv).gap = Some(Length::Dp(4.0));
    t.m(sv).padding = Insets { top: Some(Length::Dp(8.0)), ..Default::default() };
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.wrapper, None);
    assert_eq!(nodes(&p), rows);
    assert!(p.items.iter().all(|i| i.container == sv));
    assert_eq!(p.items[1].top_gap_dp, 4.0);
    assert_eq!(p.content_padding(false).top, 8.0);
}

#[test]
fn logical_padding_resolves_by_direction() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 9);
    t.m(wrapper).padding.start = Some(Length::Dp(30.0));
    t.m(sv).padding = Insets { end: Some(Length::Dp(5.0)), ..Default::default() };
    let p = decide(&t, sv).unwrap();
    let ltr = p.content_padding(false);
    assert_eq!((ltr.left, ltr.right), (30.0, 21.0));
    let rtl = p.content_padding(true);
    assert_eq!((rtl.left, rtl.right), (21.0, 30.0));
}

#[test]
fn decorated_wrapper_keeps_eager() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).extra_flags |= RENDER_FLAG_HAS_BACKGROUND_COLOR;
    assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
}

#[test]
fn sized_wrapper_keeps_eager_but_full_width_hoists() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).full_width = true;
    assert!(decide(&t, sv).is_ok());
    t.m(wrapper).height = Some(Length::Dp(400.0));
    assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
}

#[test]
fn wrapper_with_aspect_ratio_or_horizontal_or_wrap_keeps_eager() {
    for edit in [
        (|n: &mut MockNode| n.aspect_ratio = 1.5) as fn(&mut MockNode),
        |n| n.horizontal = true,
        |n| n.wrap = true,
        |n| n.align = "center".into(),
    ] {
        let mut t = Tree::default();
        let (sv, wrapper, _) = feed(&mut t, 10);
        edit(t.m(wrapper));
        assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
    }
}

#[test]
fn wrapper_with_non_start_justify_keeps_eager() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).justify = "space-between".into();
    assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
    t.m(wrapper).justify = " Flex-Start ".into();
    assert!(decide(&t, sv).is_ok());
}

#[test]
fn stack_override_keeps_eager() {
    let mut t = Tree::default();
    let (sv, _, _) = feed(&mut t, 10);
    t.overrides.push("Stack");
    assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
}

/// `APP_BAR` / `DIALOG_ACTIONS` render through their own builders: only a plain STACK is hoisted
/// or flattened, so their children never become separate lazy items (they pack as `CUSTOM`).
#[test]
fn app_bar_and_dialog_actions_are_never_hoisted_or_flattened() {
    for node_type in [36, 37] {
        assert_eq!(node_type_of(with_node_type(0, node_type)), NODE_TYPE_CUSTOM);
        // The scroll view's only child: one item, not a hoisted wrapper.
        let mut t = Tree::default();
        let (sv, wrapper, _) = feed(&mut t, 10);
        t.m(wrapper).node_type = node_type;
        let p = plan(&t, sv).unwrap();
        assert_eq!((p.wrapper, nodes(&p)), (None, vec![wrapper]), "{node_type}");
        // A section in a hoisted column: one item, not flattened.
        let mut t = Tree::default();
        let rows = t.texts(9);
        let section = t.stack(rows);
        t.m(section).node_type = node_type;
        let wrapper = t.stack(vec![section]);
        let sv = t.scroll(vec![wrapper]);
        let p = plan(&t, sv).unwrap();
        assert_eq!((p.wrapper, nodes(&p)), (Some(wrapper), vec![section]), "{node_type}");
    }
    assert_eq!(node_type_of(with_node_type(0, 32)), 29);
}

#[test]
fn percentage_padding_or_gap_keeps_eager() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).padding.top = Some(Length::Fraction(0.1));
    assert_eq!(decide(&t, sv), Err(Keep::PercentagePadding));

    let mut t = Tree::default();
    let (sv, _, _) = feed(&mut t, 10);
    t.m(sv).padding = Insets { left: Some(Length::Fraction(0.1)), ..Default::default() };
    assert_eq!(decide(&t, sv), Err(Keep::PercentagePadding));

    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).gap = Some(Length::Fraction(0.05));
    assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
}

#[test]
fn scroll_view_alignment_must_stretch() {
    let mut t = Tree::default();
    let rows = t.texts(10);
    let sv = t.scroll(rows);
    t.m(sv).align = "center".into();
    assert_eq!(decide(&t, sv), Err(Keep::ScrollAlignment));
    t.m(sv).align = "stretch".into();
    assert!(decide(&t, sv).is_ok());
}

#[test]
fn below_min_items_stays_eager_unless_virtualized_or_was_lazy() {
    let mut t = Tree::default();
    let (sv, _, _) = feed(&mut t, 7);
    assert_eq!(decide(&t, sv), Err(Keep::BelowMinItems));
    let virtualized = LazyScrollOptions { is_virtualized: true, ..Default::default() };
    assert_eq!(decide_lazy_scroll(&t, sv, &virtualized).unwrap().len(), 7);
    let was_lazy = LazyScrollOptions { was_lazy: true, ..Default::default() };
    assert_eq!(decide_lazy_scroll(&t, sv, &was_lazy).unwrap().len(), 7);
    let lower = LazyScrollOptions { min_items: 7, ..Default::default() };
    assert!(decide_lazy_scroll(&t, sv, &lower).is_ok());
}

#[test]
fn disabled_horizontal_and_opt_out() {
    let mut t = Tree::default();
    let (sv, _, _) = feed(&mut t, 10);
    let off = LazyScrollOptions { enabled: false, ..Default::default() };
    assert_eq!(decide_lazy_scroll(&t, sv, &off), Err(Keep::Disabled));
    let horizontal = LazyScrollOptions { horizontal: true, ..Default::default() };
    assert_eq!(decide_lazy_scroll(&t, sv, &horizontal), Err(Keep::Horizontal));
    t.m(sv).virtualization_off = true;
    assert_eq!(decide(&t, sv), Err(Keep::OptedOut));
    // `virtualized` itself wins over an explicit off (it cannot be both).
    let virtualized = LazyScrollOptions { is_virtualized: true, ..Default::default() };
    assert!(decide_lazy_scroll(&t, sv, &virtualized).is_ok());
}

#[test]
fn nested_in_unbounded_scroll_needs_own_height_bound() {
    let mut t = Tree::default();
    let (sv, _, _) = feed(&mut t, 10);
    let nested = LazyScrollOptions { in_unbounded_vertical_scroll: true, ..Default::default() };
    assert_eq!(decide_lazy_scroll(&t, sv, &nested), Err(Keep::NestedUnbounded));
    t.m(sv).height = Some(Length::Fraction(0.5));
    assert_eq!(decide_lazy_scroll(&t, sv, &nested), Err(Keep::NestedUnbounded));
    t.m(sv).height = None;
    t.m(sv).max_height = Some(Length::Dp(300.0));
    assert!(decide_lazy_scroll(&t, sv, &nested).is_ok());
    t.m(sv).max_height = None;
    t.m(sv).height = Some(Length::Dp(300.0));
    assert!(decide_lazy_scroll(&t, sv, &nested).is_ok());
}

#[test]
fn virtualized_does_not_require_hoistable_wrapper() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).extra_flags |= RENDER_FLAG_HAS_BACKGROUND_COLOR;
    let p = plan_lazy_scroll_items(&t, sv, true).unwrap();
    assert_eq!(p.wrapper, None);
    assert_eq!(nodes(&p), vec![wrapper]);
}

#[test]
fn virtualized_with_item_height_does_not_hoist() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(sv).scroll_item_height = Some(72.0);
    let p = plan_lazy_scroll_items(&t, sv, true).unwrap();
    assert_eq!(p.wrapper, None);
    assert_eq!(nodes(&p), vec![wrapper]);
    // Not virtualized, the item height is ignored.
    assert_eq!(plan(&t, sv).unwrap().wrapper, Some(wrapper));
}

#[test]
fn overlay_in_an_item_subtree_keeps_eager() {
    let mut t = Tree::default();
    let (sv, _, rows) = feed(&mut t, 10);
    let dialog = t.text();
    t.m(dialog).overlay = true;
    t.m(rows[3]).children.push(dialog);
    // Row 3 is a TEXT with a child here, standing in for any subtree.
    assert_eq!(decide(&t, sv), Err(Keep::OverlayOrLifecycleInSubtree));
}

#[test]
fn flex_child_in_column_keeps_eager() {
    let mut t = Tree::default();
    let (sv, _, rows) = feed(&mut t, 10);
    t.m(rows[2]).flex_grow = 1.0;
    assert_eq!(decide(&t, sv), Err(Keep::ChildNeedsWeight));

    let mut t = Tree::default();
    let (sv, _, rows) = feed(&mut t, 10);
    t.m(rows[2]).flex_shrink = Some(1.0);
    assert_eq!(decide(&t, sv), Err(Keep::ChildNeedsWeight));

    // `flex-shrink: 0` gives no weight.
    let mut t = Tree::default();
    let (sv, _, rows) = feed(&mut t, 10);
    t.m(rows[2]).flex_shrink = Some(0.0);
    assert!(decide(&t, sv).is_ok());
}

#[test]
fn flex_child_without_wrapper_is_not_a_column_child() {
    // The ScrollView's own children are not weighed (its eager column has an
    // unbounded height, so a weight would not apply there either).
    let mut t = Tree::default();
    let rows = t.texts(10);
    t.m(rows[2]).flex_grow = 1.0;
    let sv = t.scroll(rows);
    assert!(decide(&t, sv).is_ok());
}

#[test]
fn nested_scroll_view_needs_explicit_height() {
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    let inner_rows = t.texts(3);
    let inner = t.scroll(inner_rows);
    t.m(wrapper).children.push(inner);
    assert_eq!(decide(&t, sv), Err(Keep::ChildNeedsWeight));
    t.m(inner).height = Some(Length::Dp(200.0));
    assert_eq!(decide(&t, sv).unwrap().len(), 11);
}

#[test]
fn splices_each_instances_with_the_containers_gap() {
    let mut t = Tree::default();
    let header = t.text();
    let cards = t.texts(10);
    let each = t.each(cards.clone());
    t.m(each).gap = Some(Length::Dp(8.0));
    let wrapper = t.stack(vec![header, each]);
    t.m(wrapper).gap = Some(Length::Dp(12.0));
    let sv = t.scroll(vec![wrapper]);
    let p = decide(&t, sv).unwrap();
    let mut expected_nodes = vec![header];
    expected_nodes.extend(&cards);
    assert_eq!(nodes(&p), expected_nodes);
    assert_eq!(p.items[1].container, each);
    // The repeater has no box (CSS `display: contents`): the wrapper's gap
    // spaces its instances, and its own gap plays no part.
    let mut expected_gaps = vec![0.0, 12.0];
    expected_gaps.extend([12.0; 9]);
    assert_eq!(gaps(&p), expected_gaps);
    assert_eq!(p.spliced_repeaters, vec![each]);
}

#[test]
fn splices_each_directly_under_scroll_view() {
    let mut t = Tree::default();
    let cards = t.texts(12);
    let each = t.each(cards.clone());
    let sv = t.scroll(vec![each]);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.wrapper, None);
    assert_eq!(nodes(&p), cards);
}

#[test]
fn empty_each_becomes_a_placeholder() {
    let mut t = Tree::default();
    let rows = t.texts(9);
    let each = t.each(vec![]);
    let mut children = rows.clone();
    children.insert(4, each);
    let wrapper = t.stack(children);
    t.m(wrapper).gap = Some(Length::Dp(10.0));
    let sv = t.scroll(vec![wrapper]);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.len(), 10);
    let placeholder = p.items[4];
    assert!(placeholder.placeholder);
    assert_eq!((placeholder.node, placeholder.container), (each, each));
    assert_eq!(placeholder.top_gap_dp, 10.0);
    assert_eq!(p.items[5].top_gap_dp, 10.0);
}

#[test]
fn decorated_or_horizontal_each_stays_one_item() {
    let mut t = Tree::default();
    let rows = t.texts(9);
    let cards = t.texts(5);
    let each = t.each(cards);
    t.m(each).padding = Insets { top: Some(Length::Dp(4.0)), ..Default::default() };
    let mut children = rows;
    children.push(each);
    let wrapper = t.stack(children);
    let sv = t.scroll(vec![wrapper]);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.len(), 10);
    assert_eq!(p.items[9].node, each);
    assert!(p.spliced_repeaters.is_empty());

    t.m(each).padding = Insets::default();
    t.m(each).horizontal = true;
    assert_eq!(decide(&t, sv).unwrap().items[9].node, each);
    t.m(each).horizontal = false;
    t.overrides.push("each");
    assert_eq!(decide(&t, sv).unwrap().items[9].node, each);
}

#[test]
fn each_splices_into_start_aligned_wrapper() {
    let mut t = Tree::default();
    let cards = t.texts(10);
    let each = t.each(cards);
    let wrapper = t.stack(vec![each]);
    t.m(wrapper).align = "start".into();
    let sv = t.scroll(vec![wrapper]);
    assert_eq!(decide(&t, sv).unwrap().len(), 10);
    // `center` is not leading alignment, so the wrapper is not hoistable.
    t.m(wrapper).align = "center".into();
    assert_eq!(decide(&t, sv), Err(Keep::NotHoistableWrapper));
}

#[test]
fn hidden_children_and_instances_are_skipped() {
    let mut t = Tree::default();
    let (sv, wrapper, rows) = feed(&mut t, 10);
    t.m(rows[0]).hidden = true;
    t.m(rows[5]).hidden = true;
    t.m(rows[6]).has_visibility_binding = true;
    let cards = t.texts(2);
    t.m(cards[1]).hidden = true;
    let each = t.each(cards.clone());
    t.m(wrapper).children.push(each);
    let p = decide(&t, sv).unwrap();
    let mut expected: Vec<usize> =
        rows.iter().copied().filter(|&r| r != rows[0] && r != rows[5]).collect();
    expected.push(cards[0]);
    assert_eq!(nodes(&p), expected);
    // The first visible item takes no gap.
    assert_eq!(p.items[0].top_gap_dp, 0.0);
}

#[test]
fn hidden_without_visibility_flag_is_not_read() {
    let mut t = Tree::default();
    let (sv, _, rows) = feed(&mut t, 10);
    t.m(rows[1]).hidden = true;
    // The flag is what the renderers gate on; the mock sets it with `hidden`,
    // so clear it via a host whose flags drop the bit.
    struct NoVisibility<'a>(&'a Tree);
    impl LazyScrollHost for NoVisibility<'_> {
        type Node = usize;
        fn render_flags(&self, n: usize) -> u64 {
            self.0.render_flags(n) & !RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
        }
        fn child_count(&self, n: usize) -> usize {
            self.0.child_count(n)
        }
        fn child(&self, n: usize, i: usize) -> usize {
            self.0.child(n, i)
        }
        fn is_hidden(&self, n: usize) -> bool {
            self.0.is_hidden(n)
        }
        fn justify_content(&self, n: usize) -> Cow<'_, str> {
            self.0.justify_content(n)
        }
        fn align_items(&self, n: usize) -> Cow<'_, str> {
            self.0.align_items(n)
        }
        fn gap(&self, n: usize) -> Option<Length> {
            self.0.gap(n)
        }
        fn padding(&self, n: usize) -> Insets {
            self.0.padding(n)
        }
        fn height(&self, n: usize) -> Option<Length> {
            self.0.height(n)
        }
        fn max_height(&self, n: usize) -> Option<Length> {
            self.0.max_height(n)
        }
        fn min_width(&self, n: usize) -> Option<Length> {
            self.0.min_width(n)
        }
        fn max_width(&self, n: usize) -> Option<Length> {
            self.0.max_width(n)
        }
        fn align_self(&self, n: usize) -> Cow<'_, str> {
            self.0.align_self(n)
        }
        fn is_content_box(&self, n: usize) -> bool {
            self.0.is_content_box(n)
        }
        fn is_positioned(&self, n: usize) -> bool {
            self.0.is_positioned(n)
        }
        fn image_width(&self, n: usize) -> i32 {
            self.0.image_width(n)
        }
        fn image_height(&self, n: usize) -> i32 {
            self.0.image_height(n)
        }
        fn flex_grow(&self, n: usize) -> f32 {
            self.0.flex_grow(n)
        }
        fn flex_shrink(&self, n: usize) -> Option<f32> {
            self.0.flex_shrink(n)
        }
        fn aspect_ratio(&self, n: usize) -> f32 {
            self.0.aspect_ratio(n)
        }
        fn scroll_item_height(&self, n: usize) -> Option<f32> {
            self.0.scroll_item_height(n)
        }
        fn virtualization_explicitly_off(&self, n: usize) -> bool {
            self.0.virtualization_explicitly_off(n)
        }
    }
    assert_eq!(decide_lazy_scroll(&NoVisibility(&t), sv, &Default::default()).unwrap().len(), 10);
}

#[test]
fn flattens_nested_section_stacks() {
    let mut t = Tree::default();
    let a = t.texts(4);
    let b = t.texts(4);
    let section_a = t.stack(a.clone());
    t.m(section_a).gap = Some(Length::Dp(6.0));
    let section_b = t.stack(b.clone());
    let wrapper = t.stack(vec![section_a, section_b]);
    t.m(wrapper).gap = Some(Length::Dp(20.0));
    let sv = t.scroll(vec![wrapper]);
    let p = decide(&t, sv).unwrap();
    let mut expected = a.clone();
    expected.extend(&b);
    assert_eq!(nodes(&p), expected);
    assert_eq!(gaps(&p), vec![0.0, 6.0, 6.0, 6.0, 20.0, 0.0, 0.0, 0.0]);
    assert_eq!(p.items[0].container, section_a);
    assert_eq!(p.items[4].container, section_b);
}

#[test]
fn padded_section_stack_stays_one_item() {
    let mut t = Tree::default();
    let rows = t.texts(8);
    let section_rows = t.texts(3);
    let section = t.stack(section_rows);
    t.m(section).padding = Insets { top: Some(Length::Dp(4.0)), ..Default::default() };
    let mut children = rows;
    children.push(section);
    let wrapper = t.stack(children);
    let sv = t.scroll(vec![wrapper]);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.len(), 9);
    assert_eq!(p.items[8].node, section);
}

#[test]
fn empty_section_stack_becomes_a_placeholder() {
    let mut t = Tree::default();
    let rows = t.texts(8);
    let empty = t.stack(vec![]);
    let mut children = rows;
    children.insert(0, empty);
    let wrapper = t.stack(children);
    let sv = t.scroll(vec![wrapper]);
    let p = decide(&t, sv).unwrap();
    assert!(p.items[0].placeholder);
    assert_eq!((p.items[0].node, p.items[0].container), (empty, wrapper));
}

#[test]
fn stacks_flatten_up_to_max_depth() {
    fn nested(t: &mut Tree, depth: u32) -> (usize, Vec<usize>) {
        let leaves = t.texts(8);
        let mut inner = t.stack(leaves.clone());
        for _ in 1..depth {
            inner = t.stack(vec![inner]);
        }
        (inner, leaves)
    }
    // MAX_NESTED_STACK_DEPTH levels flatten all the way down.
    let mut t = Tree::default();
    let (top, leaves) = nested(&mut t, MAX_NESTED_STACK_DEPTH);
    let wrapper = t.stack(vec![top]);
    let sv = t.scroll(vec![wrapper]);
    assert_eq!(nodes(&decide(&t, sv).unwrap()), leaves);

    // One more level leaves the deepest STACK as a single item.
    let mut t = Tree::default();
    let (top, leaves) = nested(&mut t, MAX_NESTED_STACK_DEPTH + 1);
    let wrapper = t.stack(vec![top]);
    let sv = t.scroll(vec![wrapper]);
    let p = plan(&t, sv).unwrap();
    assert_eq!(p.len(), 1);
    assert_eq!(t.nodes[p.items[0].node].children, leaves);
}

#[test]
fn stacks_do_not_flatten_without_a_wrapper() {
    let mut t = Tree::default();
    let leaves = t.texts(3);
    let section = t.stack(leaves);
    let rows = t.texts(8);
    let mut children = rows;
    children.push(section);
    let sv = t.scroll(children);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.len(), 9);
    assert_eq!(p.items[8].node, section);
}

#[test]
fn image_with_width_is_not_full_width_only() {
    let mut t = Tree::default();
    let cards = t.texts(10);
    let each = t.each(cards);
    t.m(each).full_width = true;
    let wrapper = t.stack(vec![each]);
    let sv = t.scroll(vec![wrapper]);
    assert_eq!(decide(&t, sv).unwrap().len(), 10);
    t.m(each).image_width = 100;
    assert_eq!(plan(&t, sv).unwrap().len(), 1);
}

#[test]
fn mean_weight_skips_placeholders_and_drives_prefetch() {
    let mut t = Tree::default();
    let rows = t.texts(8);
    for (i, &r) in rows.iter().enumerate() {
        t.m(r).weight = if i % 2 == 0 { 20 } else { 60 };
    }
    let empty = t.each(vec![]);
    let mut children = rows;
    children.push(empty);
    let sv = t.scroll(children);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.mean_weight, 40.0);
    assert_eq!(p.prefetch_ahead_fraction(), PREFETCH_MAX_AHEAD);
}

#[test]
fn prefetch_fraction_is_linear_between_light_and_heavy() {
    assert_eq!(weighted_prefetch_ahead_fraction(0.0), 0.5);
    assert_eq!(weighted_prefetch_ahead_fraction(8.0), 0.5);
    assert_eq!(weighted_prefetch_ahead_fraction(24.0), 0.625);
    assert_eq!(weighted_prefetch_ahead_fraction(40.0), 0.75);
    assert_eq!(weighted_prefetch_ahead_fraction(400.0), 0.75);
}

#[test]
fn allow_lists_match_android() {
    fn bits(list: &[u32]) -> u64 {
        list.iter().fold(0, |acc, b| acc | (1u64 << b))
    }
    assert_eq!(HOISTABLE_WRAPPER_FLAGS, bits(&[0, 11, 12, 25, 27, 34, 39, 40]));
    assert_eq!(FLATTENABLE_CHILD_STACK_FLAGS, bits(&[11, 25, 27, 34, 39, 40]));
    assert_eq!(SPLICEABLE_EACH_FLAGS, bits(&[11, 23, 24, 27, 28, 29, 34, 40]));
    assert_eq!(CENTERED_COLUMN_WRAPPER_FLAGS, bits(&[0, 11, 12, 16, 25, 27, 34, 36, 39, 40]));
    assert_eq!(node_type_of(with_node_type(u64::MAX, NODE_TYPE_EACH)), NODE_TYPE_EACH);
}

/// `feed` whose wrapper is a centered reading column: `width: 100%; max-width:
/// 760; align-self: center`, with the class it was styled by.
fn centered_feed(tree: &mut Tree, rows: usize) -> (usize, usize, Vec<usize>) {
    let (sv, wrapper, rows) = feed(tree, rows);
    let w = tree.m(wrapper);
    w.full_width = true;
    w.max_width = Some(Length::Dp(760.0));
    w.align_self = "center".to_string();
    w.has_class = true;
    (sv, wrapper, rows)
}

#[test]
fn centered_column_wrapper_is_hoisted_with_an_item_cap() {
    let mut t = Tree::default();
    let (sv, wrapper, rows) = centered_feed(&mut t, 10);
    let p = decide(&t, sv).unwrap();
    assert_eq!(p.wrapper, Some(wrapper));
    assert_eq!(nodes(&p), rows);
    // `border-box`: the 760 dp column less its 16 dp side padding.
    assert_eq!(p.item_max_width_dp, Some(728.0));
    assert_eq!(p.content_padding(false).left, 16.0);

    t.m(wrapper).content_box = true;
    assert_eq!(decide(&t, sv).unwrap().item_max_width_dp, Some(760.0));
}

#[test]
fn full_width_wrapper_has_no_item_cap() {
    let mut t = Tree::default();
    let (sv, _, _) = feed(&mut t, 10);
    assert_eq!(decide(&t, sv).unwrap().item_max_width_dp, None);
}

#[test]
fn centered_column_needs_center_alignment_and_a_dp_max_width() {
    for edit in [
        (|m: &mut MockNode| m.align_self = "flex-start".to_string()) as fn(&mut MockNode),
        |m| m.align_self.clear(),
        |m| m.max_width = Some(Length::Fraction(0.8)),
        |m| m.min_width = Some(Length::Dp(200.0)),
        |m| m.positioned = true,
        |m| m.height = Some(Length::Dp(400.0)),
        |m| m.max_height = Some(Length::Dp(400.0)),
        |m| m.padding.right = Some(Length::Dp(24.0)),
        |m| m.extra_flags |= RENDER_FLAG_HAS_BACKGROUND_COLOR,
    ] {
        let mut t = Tree::default();
        let (sv, wrapper, _) = centered_feed(&mut t, 10);
        edit(t.m(wrapper));
        assert_eq!(decide(&t, sv).map(|p| p.len()), Err(Keep::NotHoistableWrapper));
    }
}

#[test]
fn align_self_alone_does_not_make_a_wrapper_hoistable() {
    // Without a max width, a centered wrapper is as wide as its content, which
    // a lazy list cannot reproduce.
    let mut t = Tree::default();
    let (sv, wrapper, _) = feed(&mut t, 10);
    t.m(wrapper).align_self = "center".to_string();
    assert_eq!(decide(&t, sv).map(|p| p.len()), Err(Keep::NotHoistableWrapper));
}
