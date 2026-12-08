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

//! [`aether_lazy_scroll::LazyScrollHost`] over an [`UpbNodeTree`], so every
//! host that holds the core tree plans lazy ScrollViews with the same shared
//! planner (see `core/lazy_scroll/README.md`).
//!
//! Style reads resolve exactly what Android's `UpbTree.kt` accessors resolve:
//! design tokens through the global token resolver, `vw` / `vh` against the
//! viewport this host was built with, percentages as fractions.

use aether_style_kv::CssKeyword;
use std::borrow::Cow;

use aether_lazy_scroll::{Insets, LazyScrollHost, Length};

use crate::layout_rust_proto as layout_proto;
use crate::upb_node_tree::{NodeHandle, UpbNodeTree};

/// A lazy-scroll planning view of `tree` for a viewport of
/// `viewport_width_dp` x `viewport_height_dp`.
pub struct UpbLazyScrollHost<'t> {
    pub tree: &'t UpbNodeTree,
    pub viewport_width_dp: f32,
    pub viewport_height_dp: f32,
    /// Lowercased node kinds (`"stack"`, `"each"`) the app renders with a
    /// host override.
    pub host_overrides: Vec<String>,
}

impl<'t> UpbLazyScrollHost<'t> {
    pub fn new(tree: &'t UpbNodeTree, viewport_width_dp: f32, viewport_height_dp: f32) -> Self {
        Self { tree, viewport_width_dp, viewport_height_dp, host_overrides: Vec::new() }
    }

    fn layout_style(&self, node: NodeHandle) -> Option<layout_proto::LayoutStyleView<'_>> {
        self.tree.style(node)
    }

    fn resolve_token(key: &str) -> Option<f32> {
        if key.is_empty() {
            return None;
        }
        let dp = crate::token_resolver::aether_resolve_dimension_token_key(key.to_string());
        (dp >= 0.0).then_some(dp as f32)
    }

    /// A size or gap dimension: dp, token, `vw`, `vh` as dp; a percentage as
    /// a fraction.
    fn dimension(&self, val: layout_proto::DimensionValueView<'_>) -> Option<Length> {
        if val.has_dp() {
            Some(Length::Dp(val.dp()))
        } else if val.has_token_key() {
            Self::resolve_token(val.token_key().to_str().unwrap_or("")).map(Length::Dp)
        } else if val.has_percentage() {
            Some(Length::Fraction(val.percentage().clamp(0.0, 1.0)))
        } else if val.has_vw() {
            Some(Length::Dp(val.vw() * self.viewport_width_dp))
        } else if val.has_vh() {
            Some(Length::Dp(val.vh() * self.viewport_height_dp))
        } else {
            None
        }
    }

    /// A padding edge: dp, token or percentage (padding has no viewport
    /// units, matching `UpbNodeTree::edge_kinds`).
    fn edge(val: layout_proto::DimensionValueView<'_>) -> Option<Length> {
        if val.has_dp() {
            Some(Length::Dp(val.dp()))
        } else if val.has_token_key() {
            Self::resolve_token(val.token_key().to_str().unwrap_or("")).map(Length::Dp)
        } else if val.has_percentage() {
            Some(Length::Fraction(val.percentage()))
        } else {
            None
        }
    }
}

impl LazyScrollHost for UpbLazyScrollHost<'_> {
    type Node = NodeHandle;

    fn render_flags(&self, node: NodeHandle) -> u64 {
        self.tree.render_flags(node)
    }

    fn child_count(&self, node: NodeHandle) -> usize {
        self.tree.child_count(node) as usize
    }

    fn child(&self, node: NodeHandle, index: usize) -> NodeHandle {
        self.tree.child(node, index as u32)
    }

    fn is_hidden(&self, node: NodeHandle) -> bool {
        self.tree.node(node).is_some_and(|n| n.hidden())
    }

    fn justify_content(&self, node: NodeHandle) -> Cow<'_, str> {
        match self.layout_style(node) {
            Some(ls) => Cow::Owned(ls.justify_content().css().to_string()),
            None => Cow::Borrowed(""),
        }
    }

    fn align_items(&self, node: NodeHandle) -> Cow<'_, str> {
        match self.layout_style(node) {
            Some(ls) => Cow::Owned(ls.align_items().css().to_string()),
            None => Cow::Borrowed(""),
        }
    }

    fn gap(&self, node: NodeHandle) -> Option<Length> {
        let ls = self.layout_style(node)?;
        if !ls.has_gap() {
            return None;
        }
        self.dimension(ls.gap())
    }

    fn padding(&self, node: NodeHandle) -> Insets {
        let Some(ls) = self.layout_style(node) else { return Insets::default() };
        if !ls.has_padding() {
            return Insets::default();
        }
        let p = ls.padding();
        Insets {
            top: p.has_top().then(|| Self::edge(p.top())).flatten(),
            bottom: p.has_bottom().then(|| Self::edge(p.bottom())).flatten(),
            left: p.has_left().then(|| Self::edge(p.left())).flatten(),
            right: p.has_right().then(|| Self::edge(p.right())).flatten(),
            start: p.has_start().then(|| Self::edge(p.start())).flatten(),
            end: p.has_end().then(|| Self::edge(p.end())).flatten(),
        }
    }

    fn height(&self, node: NodeHandle) -> Option<Length> {
        let ls = self.layout_style(node)?;
        if !ls.has_height() {
            return None;
        }
        self.dimension(ls.height())
    }

    fn max_height(&self, node: NodeHandle) -> Option<Length> {
        let ls = self.layout_style(node)?;
        if !ls.has_max_height() {
            return None;
        }
        self.dimension(ls.max_height())
    }

    fn min_width(&self, node: NodeHandle) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_min_width().then(|| self.dimension(ls.min_width())).flatten()
    }

    fn max_width(&self, node: NodeHandle) -> Option<Length> {
        let ls = self.layout_style(node)?;
        ls.has_max_width().then(|| self.dimension(ls.max_width())).flatten()
    }

    fn align_self(&self, node: NodeHandle) -> Cow<'_, str> {
        match self.layout_style(node) {
            Some(ls) => Cow::Owned(ls.align_self().css().to_string()),
            None => Cow::Borrowed(""),
        }
    }

    fn is_content_box(&self, node: NodeHandle) -> bool {
        // BoxSizing: BOX_SIZING_CONTENT_BOX = 1
        self.layout_style(node).is_some_and(|ls| i32::from(ls.box_sizing()) == 1)
    }

    fn is_positioned(&self, node: NodeHandle) -> bool {
        // PositionType: POSITION_TYPE_ABSOLUTE = 2, POSITION_TYPE_FIXED = 3
        self.layout_style(node)
            .is_some_and(|ls| matches!(i32::from(ls.position()), 2 | 3) || ls.has_inset())
    }

    fn image_width(&self, node: NodeHandle) -> i32 {
        self.tree.node(node).map_or(0, |n| n.image_width())
    }

    fn image_height(&self, node: NodeHandle) -> i32 {
        self.tree.node(node).map_or(0, |n| n.image_height())
    }

    fn flex_grow(&self, node: NodeHandle) -> f32 {
        self.layout_style(node).map_or(0.0, |ls| ls.flex_grow())
    }

    fn flex_shrink(&self, node: NodeHandle) -> Option<f32> {
        let ls = self.layout_style(node)?;
        ls.has_flex_shrink().then(|| ls.flex_shrink().max(0.0))
    }

    fn aspect_ratio(&self, node: NodeHandle) -> f32 {
        self.layout_style(node).map_or(0.0, |ls| ls.aspect_ratio())
    }

    fn scroll_item_height(&self, node: NodeHandle) -> Option<f32> {
        let h = self.tree.node(node)?.scroll_item_height();
        (h > 0).then_some(h as f32)
    }

    fn virtualization_explicitly_off(&self, node: NodeHandle) -> bool {
        let Some(n) = self.tree.node(node) else { return false };
        n.has_scroll_virtualized() && !n.scroll_virtualized()
    }

    fn has_host_override(&self, kind: &str) -> bool {
        self.host_overrides.iter().any(|o| o.eq_ignore_ascii_case(kind))
    }

    fn item_weight(&self, node: NodeHandle) -> u32 {
        self.tree.item_topology(node).1
    }
}

/// `has_host_override` bit for `"stack"` in [`plan_lazy_scroll_packed`].
pub const HOST_OVERRIDE_STACK: u32 = 1;
/// `has_host_override` bit for `"each"` in [`plan_lazy_scroll_packed`].
pub const HOST_OVERRIDE_EACH: u32 = 2;

/// Header slots of a packed plan: status, scroll view, wrapper, item count,
/// observed count.
pub const PACKED_HEADER_LEN: usize = 5;
/// Padding slots after the header: the ScrollView's `left, top, right,
/// bottom, start, end` then the wrapper's, as `f32` bits (NaN when unset).
pub const PACKED_PADDING_LEN: usize = 12;
/// Longs per item: node, container, `gap_f32_bits | placeholder << 32`.
pub const PACKED_ITEM_STRIDE: usize = 3;
/// Set in an item's third long when it is a placeholder.
pub const PACKED_PLACEHOLDER_BIT: i64 = 1 << 32;
/// Trailer slots after the observed handles: the item width cap of a centered
/// column wrapper (`LazyScrollPlan::item_max_width_dp`) as `f32` bits, `0.0`
/// when the items take the full width. Last, so a decoder that predates it
/// still reads the rest unchanged.
pub const PACKED_TRAILER_LEN: usize = 1;

/// The stable code of `reason` in a packed plan's status (`-(code + 1)`).
/// Declaration order of [`LazyScrollKeepReason`]; append only.
pub fn keep_reason_code(reason: aether_lazy_scroll::LazyScrollKeepReason) -> i64 {
    use aether_lazy_scroll::LazyScrollKeepReason as K;
    match reason {
        K::Disabled => 0,
        K::Horizontal => 1,
        K::NestedUnbounded => 2,
        K::OptedOut => 3,
        K::ScrollAlignment => 4,
        K::PercentagePadding => 5,
        K::NotHoistableWrapper => 6,
        K::WrapperGap => 7,
        K::OverlayOrLifecycleInSubtree => 8,
        K::ChildNeedsWeight => 9,
        K::BelowMinItems => 10,
    }
}

/// [`UpbLazyScrollHost`] that records the nodes whose state the plan depends
/// on, so a host that caches the plan (Compose, SwiftUI) can observe exactly
/// those nodes' versions: every container the planner walks (`child_count`),
/// every node it asks `is_hidden` of, and every EACH it sees. `item_weight`
/// is not computed (hosts that need weights compute item topologies anyway).
struct ObservingHost<'t> {
    inner: UpbLazyScrollHost<'t>,
    observed: std::cell::RefCell<Vec<NodeHandle>>,
}

impl LazyScrollHost for ObservingHost<'_> {
    type Node = NodeHandle;

    fn render_flags(&self, node: NodeHandle) -> u64 {
        let flags = self.inner.render_flags(node);
        if aether_lazy_scroll::flags::node_type_of(flags)
            == aether_lazy_scroll::flags::NODE_TYPE_EACH
        {
            self.observed.borrow_mut().push(node);
        }
        flags
    }

    fn child_count(&self, node: NodeHandle) -> usize {
        self.observed.borrow_mut().push(node);
        self.inner.child_count(node)
    }

    fn child(&self, node: NodeHandle, index: usize) -> NodeHandle {
        self.inner.child(node, index)
    }

    fn is_hidden(&self, node: NodeHandle) -> bool {
        self.observed.borrow_mut().push(node);
        self.inner.is_hidden(node)
    }

    fn justify_content(&self, node: NodeHandle) -> Cow<'_, str> {
        self.inner.justify_content(node)
    }

    fn align_items(&self, node: NodeHandle) -> Cow<'_, str> {
        self.inner.align_items(node)
    }

    fn gap(&self, node: NodeHandle) -> Option<Length> {
        self.inner.gap(node)
    }

    fn padding(&self, node: NodeHandle) -> Insets {
        self.inner.padding(node)
    }

    fn height(&self, node: NodeHandle) -> Option<Length> {
        self.inner.height(node)
    }

    fn max_height(&self, node: NodeHandle) -> Option<Length> {
        self.inner.max_height(node)
    }

    fn min_width(&self, node: NodeHandle) -> Option<Length> {
        self.inner.min_width(node)
    }

    fn max_width(&self, node: NodeHandle) -> Option<Length> {
        self.inner.max_width(node)
    }

    fn align_self(&self, node: NodeHandle) -> Cow<'_, str> {
        self.inner.align_self(node)
    }

    fn is_content_box(&self, node: NodeHandle) -> bool {
        self.inner.is_content_box(node)
    }

    fn is_positioned(&self, node: NodeHandle) -> bool {
        self.inner.is_positioned(node)
    }

    fn image_width(&self, node: NodeHandle) -> i32 {
        self.inner.image_width(node)
    }

    fn image_height(&self, node: NodeHandle) -> i32 {
        self.inner.image_height(node)
    }

    fn flex_grow(&self, node: NodeHandle) -> f32 {
        self.inner.flex_grow(node)
    }

    fn flex_shrink(&self, node: NodeHandle) -> Option<f32> {
        self.inner.flex_shrink(node)
    }

    fn aspect_ratio(&self, node: NodeHandle) -> f32 {
        self.inner.aspect_ratio(node)
    }

    fn scroll_item_height(&self, node: NodeHandle) -> Option<f32> {
        self.inner.scroll_item_height(node)
    }

    fn virtualization_explicitly_off(&self, node: NodeHandle) -> bool {
        self.inner.virtualization_explicitly_off(node)
    }

    fn has_host_override(&self, kind: &str) -> bool {
        self.inner.has_host_override(kind)
    }

    fn item_weight(&self, _node: NodeHandle) -> u32 {
        1
    }
}

fn pack_edge(e: Option<Length>) -> i64 {
    i64::from(e.and_then(Length::dp).unwrap_or(f32::NAN).to_bits())
}

fn pack_insets(out: &mut Vec<i64>, p: &Insets) {
    for e in [p.left, p.top, p.right, p.bottom, p.start, p.end] {
        out.push(pack_edge(e));
    }
}

/// Plans `scroll_view` with the shared planner
/// ([`aether_lazy_scroll::plan_lazy_scroll_items`]) and packs the result into
/// one buffer, so a mobile host gets the whole plan in a single bridge call.
///
/// Layout (all `i64`):
/// - header ([`PACKED_HEADER_LEN`]): `status` (the item count, or `-(`[`keep_reason_code`]` + 1)`
///   when the ScrollView stays eager), `scroll_view`, `wrapper` (0 if none), item count, observed
///   count;
/// - [`PACKED_PADDING_LEN`] padding slots (see the constant);
/// - [`PACKED_ITEM_STRIDE`] longs per item;
/// - the observed handles (deduplicated): the nodes whose version a caching host must observe to
///   re-plan when the plan could change. Present on the keep path too, for the nodes read before
///   the planner gave up.
///
/// Only the planner itself runs here; the gating around it (lazy-by-default,
/// the nested-scroll guard, the minimum item count, `was_lazy`) stays with the
/// host, which owns that state.
pub fn plan_lazy_scroll_packed(
    tree: &UpbNodeTree,
    scroll_view: NodeHandle,
    is_virtualized: bool,
    host_overrides: u32,
    viewport_width_dp: f32,
    viewport_height_dp: f32,
) -> Vec<i64> {
    let mut inner = UpbLazyScrollHost::new(tree, viewport_width_dp, viewport_height_dp);
    if host_overrides & HOST_OVERRIDE_STACK != 0 {
        inner.host_overrides.push("stack".to_string());
    }
    if host_overrides & HOST_OVERRIDE_EACH != 0 {
        inner.host_overrides.push("each".to_string());
    }
    let host = ObservingHost { inner, observed: std::cell::RefCell::new(Vec::new()) };
    let result = aether_lazy_scroll::plan_lazy_scroll_items(&host, scroll_view, is_virtualized);
    let mut observed = host.observed.into_inner();
    observed.sort_unstable();
    observed.dedup();

    let n_items = result.as_ref().map_or(0, |p| p.items.len());
    let mut out = Vec::with_capacity(
        PACKED_HEADER_LEN
            + PACKED_PADDING_LEN
            + n_items * PACKED_ITEM_STRIDE
            + observed.len()
            + PACKED_TRAILER_LEN,
    );
    match &result {
        Ok(plan) => {
            out.push(n_items as i64);
            out.push(scroll_view);
            out.push(plan.wrapper.unwrap_or(0));
        }
        Err(reason) => {
            out.push(-(keep_reason_code(*reason) + 1));
            out.push(scroll_view);
            out.push(0);
        }
    }
    out.push(n_items as i64);
    out.push(observed.len() as i64);
    match &result {
        Ok(plan) => {
            pack_insets(&mut out, &plan.scroll_view_padding);
            pack_insets(&mut out, &plan.wrapper_padding);
            for item in &plan.items {
                out.push(item.node);
                out.push(item.container);
                let placeholder = if item.placeholder { PACKED_PLACEHOLDER_BIT } else { 0 };
                out.push(i64::from(item.top_gap_dp.to_bits()) | placeholder);
            }
        }
        Err(_) => {
            out.extend(std::iter::repeat(pack_edge(None)).take(PACKED_PADDING_LEN));
        }
    }
    out.extend_from_slice(&observed);
    let cap = result.as_ref().ok().and_then(|p| p.item_max_width_dp).unwrap_or(0.0);
    out.push(i64::from(cap.to_bits()));
    out
}

#[cfg(test)]
mod packed_tests {
    use super::*;
    use aether_lazy_scroll::LazyScrollKeepReason;
    use layout_proto::{NodeType, UINode, UIScreen};

    fn node(id: &str, ty: NodeType, children: Vec<UINode>) -> UINode {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(ty);
        for c in children {
            n.children_mut().push(c);
        }
        n
    }

    fn feed(
        rows: usize,
        hidden: Option<usize>,
        edit_wrapper: impl FnOnce(&mut UINode),
    ) -> UpbNodeTree {
        let list = (0..rows)
            .map(|i| {
                let mut n = node(&format!("r{i}"), NodeType::Text, vec![]);
                n.set_text_value("row");
                n.set_hidden(hidden == Some(i));
                n
            })
            .collect();
        let mut wrapper = node("wrapper", NodeType::Stack, list);
        wrapper.layout_style_mut().gap_mut().set_dp(12.0);
        wrapper.layout_style_mut().padding_mut().top_mut().set_dp(16.0);
        wrapper.layout_style_mut().padding_mut().start_mut().set_dp(8.0);
        edit_wrapper(&mut wrapper);
        let sv = node("sv", NodeType::ScrollView, vec![wrapper]);
        let mut screen = UIScreen::new();
        screen.set_root(node("root", NodeType::Stack, vec![sv]));
        UpbNodeTree::from_screen(screen)
    }

    fn f(bits: i64) -> f32 {
        f32::from_bits(bits as u32)
    }

    #[test]
    fn packs_the_same_plan_the_planner_returns() {
        let tree = feed(10, Some(3), |_| {});
        let sv = tree.find_by_id("sv");
        let packed = plan_lazy_scroll_packed(&tree, sv, false, 0, 400.0, 800.0);
        let plan = aether_lazy_scroll::plan_lazy_scroll_items(
            &UpbLazyScrollHost::new(&tree, 400.0, 800.0),
            sv,
            false,
        )
        .unwrap();
        let n = plan.items.len();
        assert_eq!(n, 9);
        assert_eq!(&packed[..4], &[n as i64, sv, tree.find_by_id("wrapper"), n as i64]);
        let pad = &packed[PACKED_HEADER_LEN..PACKED_HEADER_LEN + PACKED_PADDING_LEN];
        assert!(pad[..6].iter().all(|b| f(*b).is_nan()));
        assert_eq!((f(pad[7]), f(pad[10])), (16.0, 8.0));
        assert!(f(pad[6]).is_nan());
        let items = &packed[PACKED_HEADER_LEN + PACKED_PADDING_LEN..];
        for (i, item) in plan.items.iter().enumerate() {
            let s = &items[i * PACKED_ITEM_STRIDE..];
            assert_eq!((s[0], s[1]), (item.node, item.container));
            assert_eq!(f(s[2] & 0xffff_ffff), item.top_gap_dp);
            assert_eq!(s[2] & PACKED_PLACEHOLDER_BIT != 0, item.placeholder);
        }
        let observed = &items[n * PACKED_ITEM_STRIDE..items.len() - PACKED_TRAILER_LEN];
        assert_eq!(observed.len() as i64, packed[4]);
        // A full-width wrapper: no item cap.
        assert_eq!(f(*packed.last().unwrap()), 0.0);
        // The ScrollView, the wrapper (walked) and the hidden row (asked).
        for id in ["sv", "wrapper", "r3"] {
            assert!(observed.contains(&tree.find_by_id(id)), "{id} observed");
        }
        assert!(!observed.contains(&tree.find_by_id("r4")));
    }

    #[test]
    fn packs_keep_reasons_and_host_overrides() {
        let tree = feed(10, None, |w| {
            w.layout_style_mut().set_justify_content(layout_rust_proto::CssJustifyContent::Center)
        });
        let packed = plan_lazy_scroll_packed(&tree, tree.find_by_id("sv"), false, 0, 400.0, 800.0);
        let code = keep_reason_code(LazyScrollKeepReason::NotHoistableWrapper);
        assert_eq!(packed[0], -(code + 1));
        assert_eq!(packed[3], 0);
        assert_eq!(
            packed.len() as i64,
            (PACKED_HEADER_LEN + PACKED_PADDING_LEN + PACKED_TRAILER_LEN) as i64 + packed[4]
        );

        // A stack override keeps the wrapper from hoisting.
        let tree = feed(10, None, |_| {});
        let sv = tree.find_by_id("sv");
        let packed = plan_lazy_scroll_packed(&tree, sv, false, HOST_OVERRIDE_STACK, 400.0, 800.0);
        assert_eq!(packed[0], -(code + 1));
        let packed = plan_lazy_scroll_packed(&tree, sv, false, HOST_OVERRIDE_EACH, 400.0, 800.0);
        assert_eq!(packed[0], 10);
    }

    #[test]
    fn packs_the_item_cap_of_a_centered_column() {
        let tree = feed(10, None, |w| {
            let mut ls = w.layout_style_mut();
            ls.width_mut().set_percentage(1.0);
            ls.max_width_mut().set_dp(760.0);
            ls.set_align_self(layout_rust_proto::CssAlign::Center);
            ls.padding_mut().clear_start();
            ls.padding_mut().left_mut().set_dp(16.0);
            ls.padding_mut().right_mut().set_dp(16.0);
        });
        let packed = plan_lazy_scroll_packed(&tree, tree.find_by_id("sv"), false, 0, 400.0, 800.0);
        assert_eq!(packed[0], 10);
        assert_eq!(packed[2], tree.find_by_id("wrapper"));
        assert_eq!(f(*packed.last().unwrap()), 728.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upb_node_tree as tree_flags;
    use aether_lazy_scroll::flags as lazy_flags;
    use aether_lazy_scroll::{decide_lazy_scroll, LazyScrollKeepReason, LazyScrollOptions};
    use layout_proto::{NodeType, UINode, UIScreen};

    /// The planner crate cannot depend on the core, so it keeps its own copy
    /// of the render flags it reads; this pins the copy to the core's.
    #[test]
    fn planner_flag_constants_match_the_core() {
        let pairs: &[(u64, u64, &str)] = &[
            (lazy_flags::RENDER_FLAG_STYLE_PADDING, tree_flags::STYLE_MASK_PADDING, "PADDING"),
            (
                lazy_flags::RENDER_FLAG_HAS_SIZE_CONSTRAINTS,
                tree_flags::RENDER_FLAG_HAS_SIZE_CONSTRAINTS,
                "SIZE_CONSTRAINTS",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX,
                tree_flags::RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX,
                "ASPECT_RATIO_OR_FLEX",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_BACKGROUND_COLOR,
                tree_flags::RENDER_FLAG_HAS_BACKGROUND_COLOR,
                "BACKGROUND_COLOR",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT,
                tree_flags::RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT,
                "POSITION_OR_ALIGNMENT",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_CLASS_SELECTORS,
                tree_flags::RENDER_FLAG_HAS_CLASS_SELECTORS,
                "CLASS_SELECTORS",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_ALIGN_SELF,
                tree_flags::RENDER_FLAG_HAS_ALIGN_SELF,
                "ALIGN_SELF",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_REACTIVE_BINDINGS,
                tree_flags::RENDER_FLAG_HAS_REACTIVE_BINDINGS,
                "REACTIVE_BINDINGS",
            ),
            (
                lazy_flags::RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE,
                tree_flags::RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE,
                "DEPENDENCY_SCOPE",
            ),
            (
                lazy_flags::RENDER_FLAG_IS_PLAIN_STATIC_TEXT,
                tree_flags::RENDER_FLAG_IS_PLAIN_STATIC_TEXT,
                "PLAIN_STATIC_TEXT",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_CONTAINER_LAYOUT,
                tree_flags::RENDER_FLAG_HAS_CONTAINER_LAYOUT,
                "CONTAINER_LAYOUT",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY,
                tree_flags::RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY,
                "LOCAL_SCOPE_OR_VISIBILITY",
            ),
            (
                lazy_flags::RENDER_FLAG_MAY_READ_LOCAL_STORE,
                tree_flags::RENDER_FLAG_MAY_READ_LOCAL_STORE,
                "MAY_READ_LOCAL_STORE",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_LAYOUT_STYLE,
                tree_flags::RENDER_FLAG_HAS_LAYOUT_STYLE,
                "LAYOUT_STYLE",
            ),
            (
                lazy_flags::RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE,
                tree_flags::RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE,
                "SUBTREE_OVERLAY",
            ),
            (
                lazy_flags::RENDER_FLAG_FLATTENABLE,
                tree_flags::RENDER_FLAG_FLATTENABLE,
                "FLATTENABLE",
            ),
            (
                lazy_flags::RENDER_FLAG_MAY_BE_INVALIDATED,
                tree_flags::RENDER_FLAG_MAY_BE_INVALIDATED,
                "MAY_BE_INVALIDATED",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_EXPLICIT_WIDTH,
                tree_flags::RENDER_FLAG_HAS_EXPLICIT_WIDTH,
                "EXPLICIT_WIDTH",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_EXPLICIT_HEIGHT,
                tree_flags::RENDER_FLAG_HAS_EXPLICIT_HEIGHT,
                "EXPLICIT_HEIGHT",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_MIN_MAX_WIDTH,
                tree_flags::RENDER_FLAG_HAS_MIN_MAX_WIDTH,
                "MIN_MAX_WIDTH",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_MIN_MAX_HEIGHT,
                tree_flags::RENDER_FLAG_HAS_MIN_MAX_HEIGHT,
                "MIN_MAX_HEIGHT",
            ),
            (
                lazy_flags::RENDER_FLAG_IS_HORIZONTAL_STACK,
                tree_flags::RENDER_FLAG_IS_HORIZONTAL_STACK,
                "HORIZONTAL_STACK",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS,
                tree_flags::RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS,
                "NON_STRETCH_ALIGN_ITEMS",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_JUSTIFY_CONTENT,
                tree_flags::RENDER_FLAG_HAS_JUSTIFY_CONTENT,
                "JUSTIFY_CONTENT",
            ),
            (lazy_flags::RENDER_FLAG_HAS_GAP, tree_flags::RENDER_FLAG_HAS_GAP, "GAP"),
            (
                lazy_flags::RENDER_FLAG_HAS_FLEX_WRAP,
                tree_flags::RENDER_FLAG_HAS_FLEX_WRAP,
                "FLEX_WRAP",
            ),
            (
                lazy_flags::RENDER_FLAG_NODE_TYPE_MASK,
                tree_flags::RENDER_FLAG_NODE_TYPE_MASK,
                "NODE_TYPE_MASK",
            ),
            (
                lazy_flags::RENDER_FLAG_IS_FULL_WIDTH,
                tree_flags::RENDER_FLAG_IS_FULL_WIDTH,
                "FULL_WIDTH",
            ),
            (
                lazy_flags::RENDER_FLAG_HAS_ASPECT_RATIO,
                tree_flags::RENDER_FLAG_HAS_ASPECT_RATIO,
                "ASPECT_RATIO",
            ),
        ];
        for &(planner, core, name) in pairs {
            assert_eq!(planner, core, "RENDER_FLAG_{name} drifted from upb_node_tree.rs");
        }
        assert_eq!(
            lazy_flags::RENDER_FLAG_NODE_TYPE_SHIFT,
            tree_flags::RENDER_FLAG_NODE_TYPE_SHIFT
        );
        assert_eq!(lazy_flags::NODE_TYPE_STACK, i32::from(NodeType::Stack) as u32);
        assert_eq!(lazy_flags::NODE_TYPE_SCROLL_VIEW, i32::from(NodeType::ScrollView) as u32);
        assert_eq!(lazy_flags::NODE_TYPE_EACH, i32::from(NodeType::Each) as u32);
        assert_eq!(lazy_flags::NODE_TYPE_CUSTOM, i32::from(NodeType::Custom) as u32);
    }

    fn node(id: &str, node_type: NodeType, children: Vec<UINode>) -> UINode {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(node_type);
        for child in children {
            n.children_mut().push(child);
        }
        n
    }

    fn text(id: &str) -> UINode {
        let mut n = node(id, NodeType::Text, vec![]);
        n.set_text_value("row");
        n
    }

    fn rows(prefix: &str, count: usize) -> Vec<UINode> {
        (0..count).map(|i| text(&format!("{prefix}{i}"))).collect()
    }

    fn feed(rows: Vec<UINode>, edit_wrapper: impl FnOnce(&mut UINode)) -> UpbNodeTree {
        let mut wrapper = node("wrapper", NodeType::Stack, rows);
        wrapper.layout_style_mut().gap_mut().set_dp(12.0);
        wrapper.layout_style_mut().padding_mut().top_mut().set_dp(16.0);
        wrapper.layout_style_mut().padding_mut().start_mut().set_dp(8.0);
        edit_wrapper(&mut wrapper);
        let sv = node("sv", NodeType::ScrollView, vec![wrapper]);
        let mut screen = UIScreen::new();
        screen.set_root(node("root", NodeType::Stack, vec![sv]));
        UpbNodeTree::from_screen(screen)
    }

    fn decide(
        tree: &UpbNodeTree,
    ) -> Result<aether_lazy_scroll::LazyScrollPlan<NodeHandle>, LazyScrollKeepReason> {
        let host = UpbLazyScrollHost::new(tree, 400.0, 800.0);
        decide_lazy_scroll(&host, tree.find_by_id("sv"), &LazyScrollOptions::default())
    }

    #[test]
    fn hoists_a_plain_feed_wrapper_from_a_real_tree() {
        let tree = feed(rows("r", 10), |_| {});
        let plan = decide(&tree).expect("plain feed goes lazy");
        assert_eq!(plan.wrapper, Some(tree.find_by_id("wrapper")));
        let ids: Vec<String> = plan
            .items
            .iter()
            .map(|i| tree.node(i.node).unwrap().id().to_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, (0..10).map(|i| format!("r{i}")).collect::<Vec<_>>());
        assert_eq!(plan.items[0].top_gap_dp, 0.0);
        assert_eq!(plan.items[1].top_gap_dp, 12.0);
        let pad = plan.content_padding(false);
        assert_eq!((pad.top, pad.left), (16.0, 8.0));
        assert_eq!(plan.content_padding(true).right, 8.0);
        assert!(plan.mean_weight >= 1.0);
    }

    #[test]
    fn real_tree_keeps_short_or_decorated_or_opted_out_lists_eager() {
        assert_eq!(decide(&feed(rows("r", 5), |_| {})), Err(LazyScrollKeepReason::BelowMinItems));
        let decorated = feed(rows("r", 10), |w| {
            w.layout_style_mut().set_justify_content(layout_rust_proto::CssJustifyContent::Center);
        });
        assert_eq!(decide(&decorated), Err(LazyScrollKeepReason::NotHoistableWrapper));
        let percent = feed(rows("r", 10), |w| {
            w.layout_style_mut().gap_mut().set_percentage(0.1);
        });
        assert_eq!(decide(&percent), Err(LazyScrollKeepReason::NotHoistableWrapper));

        let mut wrapper = node("wrapper", NodeType::Stack, rows("r", 10));
        wrapper.layout_style_mut().gap_mut().set_dp(4.0);
        let mut sv = node("sv", NodeType::ScrollView, vec![wrapper]);
        sv.set_scroll_virtualized(false);
        let mut screen = UIScreen::new();
        screen.set_root(sv);
        let tree = UpbNodeTree::from_screen(screen);
        assert_eq!(decide(&tree), Err(LazyScrollKeepReason::OptedOut));
    }

    #[test]
    fn real_tree_hidden_rows_are_skipped_and_vw_gaps_resolve() {
        let mut list = rows("r", 10);
        list[0].set_hidden(true);
        let tree = feed(list, |w| {
            w.layout_style_mut().gap_mut().set_vw(0.05);
        });
        let plan = decide(&tree).expect("lazy");
        assert_eq!(plan.len(), 9);
        assert_eq!(plan.items[1].top_gap_dp, 20.0);
    }
}

/// The lazy-scroll decision of every ScrollView in every golden route, as
/// mounted by the real parse path (repeaters expanded against initial state),
/// pinned in `conformance/testdata/lazy_scroll_plans.json`. This is the Rust
/// side of the cross-platform contract: the Kotlin and Swift planners are
/// checked against the same file when they move onto the shared planner.
///
/// To regenerate after an intended change, run the core test with
/// `--test_env=AETHER_UPDATE_GOLDENS=1` and copy
/// `test.outputs/lazy_scroll_plans.json` into `conformance/testdata/`.
#[cfg(test)]
mod golden {
    use std::path::{Path, PathBuf};

    use super::*;
    use aether_lazy_scroll::flags::{node_type_of, NODE_TYPE_SCROLL_VIEW};
    use aether_lazy_scroll::{decide_lazy_scroll, LazyScrollOptions};
    use serde_json::{json, Value};

    const GOLDEN: &str = "conformance/testdata/lazy_scroll_plans.json";
    /// The compiled route goldens, which the web SSR renders.
    const ROUTES: &str = "compilers/jsx/testdata/golden/aetherux/jsx";
    /// The same routes as the mobile core receives them (`compilers/jsx:route_goldens_native`):
    /// linked into `NATIVE/style_table.pb`.
    const NATIVE: &str = "compilers/jsx/native";
    const VIEWPORT_W_DP: f32 = 412.0;
    const VIEWPORT_H_DP: f32 = 915.0;

    fn runfile(rel: &str) -> Option<PathBuf> {
        let mut candidates = vec![PathBuf::from(rel)];
        if let (Ok(srcdir), Ok(ws)) =
            (std::env::var("TEST_SRCDIR"), std::env::var("TEST_WORKSPACE"))
        {
            candidates.push(Path::new(&srcdir).join(ws).join(rel));
        }
        candidates
            .into_iter()
            .find(|c| c.exists())
            .or_else(|| runfile_by_suffix(rel).filter(|p| p.exists()))
    }

    /// The runfile for the project-relative `suffix`, wherever the project sits in the workspace:
    /// under the project's runfiles directory, else the runfiles manifest entry whose path is `suffix`
    /// or ends in `/{suffix}` (in the runfiles tree when that exists, else the entry's target). A
    /// directory `suffix` resolves through any manifest entry under it.
    fn runfile_by_suffix(suffix: &str) -> Option<PathBuf> {
        let srcdir = std::env::var_os("TEST_SRCDIR").map(PathBuf::from);
        // `file!()` is this source's path from the workspace root; less its project-relative path, it
        // locates the project in the runfiles tree.
        let project = file!().strip_suffix("core/src/lazy_scroll_host.rs").unwrap_or_default();
        if let (Some(dir), Ok(ws)) = (&srcdir, std::env::var("TEST_WORKSPACE")) {
            let path = dir.join(ws).join(project).join(suffix);
            if path.exists() {
                return Some(path);
            }
        }
        let manifest = [
            std::env::var_os("RUNFILES_DIR").map(|d| PathBuf::from(d).join("MANIFEST")),
            srcdir.as_ref().map(|d| d.join("MANIFEST")),
            std::env::current_exe()
                .ok()
                .map(|exe| PathBuf::from(format!("{}.runfiles/MANIFEST", exe.display()))),
        ]
        .into_iter()
        .flatten()
        .find_map(|p| std::fs::read_to_string(p).ok())?;
        let resolve = |key: &str| srcdir.as_ref().map(|d| d.join(key));
        let (file_suffix, dir_infix) = (format!("/{suffix}"), format!("/{suffix}/"));
        manifest.lines().find_map(|line| {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            if key == suffix || key.ends_with(&file_suffix) {
                let target = (!value.is_empty()).then(|| PathBuf::from(value));
                return resolve(key).filter(|p| p.exists()).or(target);
            }
            let (dir_key, rest) = key.split_at(format!("/{key}").find(&dir_infix)? + suffix.len());
            resolve(dir_key)
                .filter(|d| d.is_dir())
                .or_else(|| value.strip_suffix(rest).filter(|v| !v.is_empty()).map(PathBuf::from))
        })
    }

    fn id_of(tree: &UpbNodeTree, h: NodeHandle) -> String {
        tree.node(h).map(|n| n.id().to_str().unwrap_or("").to_string()).unwrap_or_default()
    }

    fn is_vertical_scroll(host: &UpbLazyScrollHost<'_>, h: NodeHandle) -> Option<bool> {
        let flags = host.tree.render_flags(h);
        if node_type_of(flags) != NODE_TYPE_SCROLL_VIEW {
            return None;
        }
        let horizontal = host
            .layout_style(h)
            .is_some_and(|ls| ls.direction().css().eq_ignore_ascii_case("horizontal"));
        Some(!horizontal)
    }

    fn visit(
        host: &UpbLazyScrollHost<'_>,
        h: NodeHandle,
        in_unbounded: bool,
        out: &mut Vec<Value>,
    ) {
        let tree = host.tree;
        let mut child_unbounded = in_unbounded;
        if let Some(vertical) = is_vertical_scroll(host, h) {
            let options = LazyScrollOptions {
                horizontal: !vertical,
                in_unbounded_vertical_scroll: in_unbounded,
                ..LazyScrollOptions::default()
            };
            let entry = match decide_lazy_scroll(host, h, &options) {
                Ok(plan) => {
                    let mut entry = json!({
                        "scroll_view": id_of(tree, h),
                        "lazy": true,
                        "items": plan.len(),
                        "placeholders": plan.items.iter().filter(|i| i.placeholder).count(),
                        "wrapper": plan.wrapper.map(|w| id_of(tree, w)),
                        "spliced_repeaters": plan
                            .spliced_repeaters
                            .iter()
                            .map(|&e| id_of(tree, e))
                            .collect::<Vec<_>>(),
                    });
                    if let Some(w) = plan.item_max_width_dp {
                        entry["item_max_width"] = json!(w);
                    }
                    entry
                }
                Err(reason) => json!({
                    "scroll_view": id_of(tree, h),
                    "lazy": false,
                    "reason": format!("{reason:?}"),
                }),
            };
            out.push(entry);
            child_unbounded |= vertical;
        }
        for i in 0..tree.child_count(h) {
            visit(host, tree.child(h, i), child_unbounded, out);
        }
    }

    /// Every golden route (and the search dashboard): its name, the compiled screen and the
    /// linked one, sorted by name with the dashboard last.
    fn golden_routes() -> Vec<(String, PathBuf, PathBuf)> {
        let routes_dir = runfile(ROUTES).expect("route goldens in runfiles");
        let mut names: Vec<String> = std::fs::read_dir(&routes_dir)
            .expect("read route goldens")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "pb"))
            .map(|p| p.file_stem().unwrap().to_string_lossy().to_string())
            .collect();
        names.sort();
        let mut routes: Vec<(String, PathBuf, PathBuf)> = names
            .into_iter()
            .map(|name| {
                let native = runfile(&format!("{NATIVE}/aetherux/jsx/{name}.pb"))
                    .unwrap_or_else(|| panic!("no linked twin of {name}"));
                (name.clone(), routes_dir.join(format!("{name}.pb")), native)
            })
            .collect();
        routes.push((
            "search_dashboard".to_string(),
            runfile("core/test/search_dashboard.pb").expect("search_dashboard.pb"),
            runfile(&format!("{NATIVE}/search_dashboard.pb")).expect("linked search_dashboard.pb"),
        ));
        routes
    }

    fn plans_for(bytes: &[u8]) -> Vec<Value> {
        let vp = crate::AetherHostState::new();
        let store = std::sync::Arc::new(crate::StateStore::new());
        crate::upb_parser::apply_serialized_layout(bytes, &vp, store, None)
            .expect("golden route should parse");
        let tree = vp.render_tree.load_full().expect("render_tree should be published");
        let host = UpbLazyScrollHost::new(&tree, VIEWPORT_W_DP, VIEWPORT_H_DP);
        let mut out = Vec::new();
        visit(&host, tree.root(), false, &mut out);
        out
    }

    #[test]
    fn golden_route_lazy_scroll_plans() {
        let routes = golden_routes();
        assert!(routes.len() >= 18, "expected the golden routes, found {}", routes.len());
        let linked = crate::test_link::lock();
        linked.load_table_file(&runfile(&format!("{NATIVE}/style_table.pb")).expect("table"));

        let mut actual = serde_json::Map::new();
        for (name, _, native) in &routes {
            let bytes = std::fs::read(native).expect("read route");
            actual.insert(name.clone(), Value::Array(plans_for(&bytes)));
        }
        let actual = Value::Object(actual);
        let rendered = serde_json::to_string_pretty(&actual).unwrap() + "\n";

        let update =
            std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0");
        if update {
            let dir = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."));
            let out = dir.join("lazy_scroll_plans.json");
            std::fs::write(&out, &rendered).expect("write golden");
            panic!(
                "AETHER_UPDATE_GOLDENS is set: wrote {}. Copy it to {GOLDEN}, unset the \
                 variable, and rerun.",
                out.display()
            );
        }
        let golden_path = runfile(GOLDEN).unwrap_or_else(|| {
            panic!("no {GOLDEN}; generate it with AETHER_UPDATE_GOLDENS=1 (see the module comment)")
        });
        let expected: Value =
            serde_json::from_str(&std::fs::read_to_string(golden_path).unwrap()).unwrap();
        if expected != actual {
            let (e, a) = (expected.as_object().unwrap(), actual.as_object().unwrap());
            let mut diffs = Vec::new();
            for (route, plans) in a {
                if e.get(route) != Some(plans) {
                    diffs.push(format!(
                        "{route}:\n  expected {}\n  actual   {}",
                        e.get(route).map_or("<missing>".into(), |v| v.to_string()),
                        plans
                    ));
                }
            }
            for route in e.keys().filter(|r| !a.contains_key(*r)) {
                diffs.push(format!("{route}: in the golden but no longer a route"));
            }
            panic!(
                "lazy-scroll plans changed; if intended, regenerate {GOLDEN} with \
                 AETHER_UPDATE_GOLDENS=1.\n{}",
                diffs.join("\n")
            );
        }
    }

    /// The web SSR's plans (`aether_web_ssr::lazy_scroll`, the proto adapter
    /// with EACH expansion from state) for every ScrollView of `bytes`, in the
    /// same shape and order as [`plans_for`].
    fn ssr_plans_for(bytes: &[u8]) -> Vec<Value> {
        use ::aether_web_ssr::layout_rust_proto::{NodeType, UINodeView};
        use ::aether_web_ssr::lazy_scroll::{plan_scroll_view_with_rules, SsrRenderOptions};

        fn visit(
            node: UINodeView<'_>,
            in_unbounded: bool,
            state: &Value,
            rules: &aether_styles::RuleIndex,
            out: &mut Vec<Value>,
        ) {
            let is_scroll = node.r#type() == NodeType::ScrollView;
            let mut child_unbounded = in_unbounded;
            if is_scroll {
                let (host, plan) = plan_scroll_view_with_rules(
                    node,
                    Some(state),
                    &SsrRenderOptions::default(),
                    in_unbounded,
                    Some(rules),
                );
                let id = |n: u32| host.view(n).id().to_str().unwrap_or("").to_string();
                out.push(match plan {
                    Ok(plan) => {
                        let mut entry = json!({
                            "scroll_view": id(0),
                            "lazy": true,
                            "items": plan.len(),
                            "placeholders": plan.items.iter().filter(|i| i.placeholder).count(),
                            "wrapper": plan.wrapper.map(id),
                            "spliced_repeaters":
                                plan.spliced_repeaters.iter().map(|&e| id(e)).collect::<Vec<_>>(),
                        });
                        if let Some(w) = plan.item_max_width_dp {
                            entry["item_max_width"] = json!(w);
                        }
                        entry
                    }
                    Err(reason) => json!({
                        "scroll_view": id(0),
                        "lazy": false,
                        "reason": format!("{reason:?}"),
                    }),
                });
                let horizontal = node.has_layout_style()
                    && node.layout_style().direction() == layout_proto::StackDirection::Horizontal;
                child_unbounded |= !horizontal;
            }
            for child in node.children().iter() {
                visit(child, child_unbounded, state, rules, out);
            }
        }

        let screen = ::aether_web_ssr::parse_upb_screen_from_bytes(bytes).expect("route parses");
        let rules = app_class_rules();
        let mut out = Vec::new();
        visit(screen.root(), false, &json!({}), &rules, &mut out);
        out
    }

    /// The app's class rules as the web SSR resolves them (`WebStyles::index`): the App
    /// layer of `global.css`.
    fn app_class_rules() -> aether_styles::RuleIndex {
        use ::aether_web_ssr::layout_rust_proto::Layer;
        let css = std::fs::read_to_string(
            runfile("apps/aetherux/src/styles/global.css").expect("global.css in runfiles"),
        )
        .expect("read global.css");
        let mut sink = ::aether_web_ssr::DiagnosticSink::new();
        let (layer, _, _) = ::aether_web_ssr::css::parse_css_to_layer_with_sink(
            Layer::App,
            "app",
            &css,
            ::aether_web_ssr::CompilerProfile::Permissive,
            "global.css",
            &mut sink,
        );
        let mut rules = aether_styles::RuleIndex::new();
        rules.add_layer(layer.as_view(), "app");
        rules
    }

    /// The web decides lazy scrolling exactly like the mobile core: the same
    /// planner over the same render flags, so every golden route's
    /// ScrollViews get the same decision, items and spliced repeaters.
    #[test]
    fn web_ssr_plans_match_the_core() {
        let linked = crate::test_link::lock();
        linked.load_table_file(&runfile(&format!("{NATIVE}/style_table.pb")).expect("table"));
        let mut diffs = Vec::new();
        for (name, compiled, native) in &golden_routes() {
            let core = plans_for(&std::fs::read(native).expect("read linked route"));
            let web = ssr_plans_for(&std::fs::read(compiled).expect("read route"));
            if core != web {
                diffs.push(format!(
                    "{name}:\n  core {}\n  web  {}",
                    Value::Array(core),
                    Value::Array(web)
                ));
            }
        }
        assert!(diffs.is_empty(), "web SSR lazy-scroll plans differ:\n{}", diffs.join("\n"));
    }
}
