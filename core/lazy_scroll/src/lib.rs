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

//! Aether's shared lazy-scroll planner: decides whether a vertical ScrollView
//! renders lazily (only the rows near the viewport mounted) and, if so, which
//! nodes are its lazy items.
//!
//! This is a port of Android's `planLazyScrollItems` (`LazyScroll.kt`) and the
//! gating around it (`ComponentRegistry.rememberLazyScrollPlan` and the
//! nested-scroll guard), which is the reference implementation. A ScrollView
//! is only made lazy when a lazy list reproduces its eager layout exactly, so
//! the decision never changes what renders, only how much is mounted.
//!
//! The planner is a pure function over a [`LazyScrollHost`], which exposes
//! the node tree (render flags, children, a handful of typed style reads). It
//! knows nothing about `UpbNodeTree`, protos, JNI, Swift or the DOM, so it
//! builds and tests hermetically; the core owns the `UpbNodeTree` adapter.
//!
//! See `README.md` next to this crate for the rules and the platform status.

pub mod flags;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::fmt::Debug;

use flags::*;

/// The default minimum number of lazy items before a ScrollView that is not
/// author-virtualized goes lazy (`PerfFlags.lazyScrollMinItems`).
pub const DEFAULT_MIN_ITEMS: usize = 8;

/// Items at or below this mean node count prefetch one viewport ahead.
pub const PREFETCH_LIGHT_ITEM_NODES: f32 = 8.0;
/// Items at or above this mean node count prefetch [`PREFETCH_MAX_AHEAD`]
/// viewports ahead.
pub const PREFETCH_HEAVY_ITEM_NODES: f32 = 40.0;
pub const PREFETCH_MIN_AHEAD: f32 = 0.5;
pub const PREFETCH_MAX_AHEAD: f32 = 0.75;

/// How many viewports ahead a lazy ScrollView prefetches for items averaging
/// `mean_item_nodes` nodes: linear from [`PREFETCH_MIN_AHEAD`] (light items) to
/// [`PREFETCH_MAX_AHEAD`] (heavy items). Android's
/// `weightedPrefetchAheadFraction`.
pub fn weighted_prefetch_ahead_fraction(mean_item_nodes: f32) -> f32 {
    let t = ((mean_item_nodes - PREFETCH_LIGHT_ITEM_NODES)
        / (PREFETCH_HEAVY_ITEM_NODES - PREFETCH_LIGHT_ITEM_NODES))
        .clamp(0.0, 1.0);
    PREFETCH_MIN_AHEAD + t * (PREFETCH_MAX_AHEAD - PREFETCH_MIN_AHEAD)
}

/// A length the host has resolved as far as it can without a layout pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    /// Density-independent pixels. Hosts resolve dp, design tokens, `vw` and
    /// `vh` to this.
    Dp(f32),
    /// A percentage, as a `0..1` fraction of a size only known at layout time.
    Fraction(f32),
}

impl Length {
    /// The dp value, or `None` for a fraction.
    #[inline]
    pub fn dp(self) -> Option<f32> {
        match self {
            Length::Dp(v) => Some(v),
            Length::Fraction(_) => None,
        }
    }

    #[inline]
    pub fn is_fraction(self) -> bool {
        matches!(self, Length::Fraction(_))
    }
}

/// A node's `LayoutStyle.padding`, unset edges `None`. Logical `start` / `end`
/// win over physical `left` / `right` on the same edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: Option<Length>,
    pub bottom: Option<Length>,
    pub left: Option<Length>,
    pub right: Option<Length>,
    pub start: Option<Length>,
    pub end: Option<Length>,
}

impl Insets {
    /// Whether any edge is a percentage (resolved against the scroll
    /// container's width, which a lazy list's content padding cannot express).
    pub fn has_fraction(&self) -> bool {
        [self.top, self.bottom, self.left, self.right, self.start, self.end]
            .iter()
            .any(|e| e.is_some_and(Length::is_fraction))
    }

    /// The physical left edge for the layout direction.
    pub fn effective_left(&self, rtl: bool) -> Option<Length> {
        (if rtl { self.end } else { self.start }).or(self.left)
    }

    /// The physical right edge for the layout direction.
    pub fn effective_right(&self, rtl: bool) -> Option<Length> {
        (if rtl { self.start } else { self.end }).or(self.right)
    }
}

/// Physical content padding in dp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgesDp {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// The node tree the planner reads. Every style read is of the node's own
/// authored style (after the cascade the host applies when it builds the
/// tree), never of a computed layout.
pub trait LazyScrollHost {
    /// A node handle.
    type Node: Copy + Eq + Debug;

    /// The node's `UpbNodeTree::render_flags` (see [`flags`]), including the
    /// node type bits and the aggregated
    /// [`RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE`].
    fn render_flags(&self, node: Self::Node) -> u64;
    fn child_count(&self, node: Self::Node) -> usize;
    fn child(&self, node: Self::Node, index: usize) -> Self::Node;

    /// `UINode.hidden`, or `display: none` on native. The web host answers `hidden` alone: which
    /// `@media` rules match is the browser's to say. Only read for nodes with
    /// [`RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY`].
    fn is_hidden(&self, node: Self::Node) -> bool;
    /// `LayoutStyle.justify_content` (empty when unset).
    fn justify_content(&self, node: Self::Node) -> Cow<'_, str>;
    /// `LayoutStyle.align_items` (empty when unset).
    fn align_items(&self, node: Self::Node) -> Cow<'_, str>;
    /// `LayoutStyle.gap`, `None` when unset or unresolvable.
    fn gap(&self, node: Self::Node) -> Option<Length>;
    /// `LayoutStyle.padding`. Only read for nodes with
    /// [`RENDER_FLAG_STYLE_PADDING`].
    fn padding(&self, node: Self::Node) -> Insets;
    /// `LayoutStyle.height`, without the image-attribute fallback.
    fn height(&self, node: Self::Node) -> Option<Length>;
    /// `LayoutStyle.max_height`.
    fn max_height(&self, node: Self::Node) -> Option<Length>;
    /// `LayoutStyle.min_width`.
    fn min_width(&self, node: Self::Node) -> Option<Length>;
    /// `LayoutStyle.max_width`.
    fn max_width(&self, node: Self::Node) -> Option<Length>;
    /// `LayoutStyle.align_self` (empty when unset).
    fn align_self(&self, node: Self::Node) -> Cow<'_, str>;
    /// Whether `LayoutStyle.box_sizing` is `content-box` (the default is
    /// `border-box`).
    fn is_content_box(&self, node: Self::Node) -> bool;
    /// Whether the node is taken out of flow or offset: an absolute or fixed
    /// `position`, or any `inset` edge.
    fn is_positioned(&self, node: Self::Node) -> bool;
    /// `UINode.image_width` (0 when unset).
    fn image_width(&self, node: Self::Node) -> i32;
    /// `UINode.image_height` (0 when unset).
    fn image_height(&self, node: Self::Node) -> i32;
    /// `LayoutStyle.flex_grow` (0 when unset).
    fn flex_grow(&self, node: Self::Node) -> f32;
    /// `LayoutStyle.flex_shrink`, `None` when unset.
    fn flex_shrink(&self, node: Self::Node) -> Option<f32>;
    /// `LayoutStyle.aspect_ratio` (0 when unset).
    fn aspect_ratio(&self, node: Self::Node) -> f32;
    /// `UINode.scroll_item_height` when positive.
    fn scroll_item_height(&self, node: Self::Node) -> Option<f32>;
    /// Whether the author turned virtualization off on this ScrollView
    /// (`virtualized` / `virtual` / `isVirtualized` component prop `"false"`).
    fn virtualization_explicitly_off(&self, node: Self::Node) -> bool;

    /// Whether the app registered a host override (a custom renderer) for
    /// node kind `kind` (`"stack"`, `"each"`), which the planner cannot see
    /// through.
    fn has_host_override(&self, _kind: &str) -> bool {
        false
    }

    /// The node count of `node`'s subtree, for prefetch sizing
    /// (`UpbNodeTree::item_topology`).
    fn item_weight(&self, _node: Self::Node) -> u32 {
        1
    }
}

/// One lazy item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LazyItem<N> {
    /// The node the item renders (for a placeholder, the empty EACH or STACK
    /// it stands for).
    pub node: N,
    /// The item's parent in the eager tree: the ScrollView, the hoisted
    /// wrapper, a spliced EACH or a flattened STACK.
    pub container: N,
    /// The gap above the item, which the eager column would leave between it
    /// and the previous item. Only applies when the item renders a non-empty
    /// box.
    pub top_gap_dp: f32,
    /// A spliced EACH with no visible instances, or a flattened STACK with no
    /// visible children: the eager column still lays it out as an empty child.
    pub placeholder: bool,
}

/// The flattened item list of a lazily rendered vertical ScrollView.
#[derive(Clone, Debug, PartialEq)]
pub struct LazyScrollPlan<N> {
    pub scroll_view: N,
    /// The ScrollView's sole child STACK when its children were hoisted into
    /// the list (its padding becomes content padding).
    pub wrapper: Option<N>,
    pub items: Vec<LazyItem<N>>,
    /// The ScrollView's own padding when it folds into the content padding
    /// (typed `SCROLL_VIEW` nodes only; a CUSTOM scroll view pads itself).
    pub scroll_view_padding: Insets,
    /// The hoisted wrapper's padding.
    pub wrapper_padding: Insets,
    /// When the hoisted wrapper is a centered column (`max-width` with
    /// `align-self: center`), the widest an item may be, in dp: its max width
    /// less its horizontal padding (for `border-box`). The host caps every
    /// item at this width and centers it between the content padding, which
    /// is where the eager column puts it.
    pub item_max_width_dp: Option<f32>,
    /// The EACH nodes whose instances were spliced into [`Self::items`], in
    /// order. A host mounting a repeater window grows these as it scrolls.
    pub spliced_repeaters: Vec<N>,
    /// Mean [`LazyScrollHost::item_weight`] over the non-placeholder items (0
    /// for an empty plan).
    pub mean_weight: f32,
}

impl<N> LazyScrollPlan<N> {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The list's physical content padding: the ScrollView's and the
    /// wrapper's padding summed per edge.
    pub fn content_padding(&self, rtl: bool) -> EdgesDp {
        fn dp(e: Option<Length>) -> f32 {
            e.and_then(Length::dp).unwrap_or(0.0)
        }
        let (s, w) = (&self.scroll_view_padding, &self.wrapper_padding);
        EdgesDp {
            top: dp(s.top) + dp(w.top),
            right: dp(s.effective_right(rtl)) + dp(w.effective_right(rtl)),
            bottom: dp(s.bottom) + dp(w.bottom),
            left: dp(s.effective_left(rtl)) + dp(w.effective_left(rtl)),
        }
    }

    /// [`weighted_prefetch_ahead_fraction`] of [`Self::mean_weight`].
    pub fn prefetch_ahead_fraction(&self) -> f32 {
        weighted_prefetch_ahead_fraction(self.mean_weight)
    }
}

/// Why a ScrollView stays eager.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LazyScrollKeepReason {
    /// Lazy-by-default is off.
    Disabled,
    /// Horizontal scrolls are out of scope.
    Horizontal,
    /// Inside an unbounded vertical scroll without a height bound of its own.
    NestedUnbounded,
    /// The author set `virtualized={false}`.
    OptedOut,
    /// The ScrollView's `align_items` would not stretch its children.
    ScrollAlignment,
    /// A percentage padding edge on the ScrollView or the wrapper.
    PercentagePadding,
    /// The sole child STACK decorates or sizes itself in a way a lazy list
    /// cannot reproduce.
    NotHoistableWrapper,
    /// The wrapper's gap is a percentage or its `justify_content` is not start.
    WrapperGap,
    /// An item's subtree holds an overlay or a lifecycle node.
    OverlayOrLifecycleInSubtree,
    /// An item would get a column `weight` (flex, or an unsized nested scroll).
    ChildNeedsWeight,
    /// Fewer items than the minimum, and the list was never lazy.
    BelowMinItems,
}

/// What the host knows about the ScrollView's context.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LazyScrollOptions {
    /// Lazy-by-default (`PerfFlags.lazyScrollByDefault`).
    pub enabled: bool,
    /// The ScrollView scrolls horizontally.
    pub horizontal: bool,
    /// The author virtualized the ScrollView (`virtualized`, `itemHeight`...).
    pub is_virtualized: bool,
    /// This ScrollView rendered lazily before, so a shrinking list stays lazy
    /// (swapping containers would reset its scroll position).
    pub was_lazy: bool,
    /// The ScrollView sits inside an unbounded vertical scroll (an eager
    /// scroll or a lazy item).
    pub in_unbounded_vertical_scroll: bool,
    /// [`DEFAULT_MIN_ITEMS`] unless overridden.
    pub min_items: usize,
}

impl Default for LazyScrollOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            horizontal: false,
            is_virtualized: false,
            was_lazy: false,
            in_unbounded_vertical_scroll: false,
            min_items: DEFAULT_MIN_ITEMS,
        }
    }
}

/// Decides whether `scroll_view` renders lazily, with the same gating as
/// Android's ScrollView renderer: lazy-by-default on, vertical, not nested in
/// an unbounded scroll without a height bound, not opted out, a plan exists
/// ([`plan_lazy_scroll_items`]), and enough items unless virtualized or
/// already lazy.
pub fn decide_lazy_scroll<H: LazyScrollHost>(
    host: &H,
    scroll_view: H::Node,
    options: &LazyScrollOptions,
) -> Result<LazyScrollPlan<H::Node>, LazyScrollKeepReason> {
    if !options.enabled {
        return Err(LazyScrollKeepReason::Disabled);
    }
    if options.horizontal {
        return Err(LazyScrollKeepReason::Horizontal);
    }
    if options.in_unbounded_vertical_scroll && !has_bounded_height(host, scroll_view) {
        return Err(LazyScrollKeepReason::NestedUnbounded);
    }
    if !options.is_virtualized && host.virtualization_explicitly_off(scroll_view) {
        return Err(LazyScrollKeepReason::OptedOut);
    }
    let plan = plan_lazy_scroll_items(host, scroll_view, options.is_virtualized)?;
    if !options.is_virtualized && !options.was_lazy && plan.len() < options.min_items {
        return Err(LazyScrollKeepReason::BelowMinItems);
    }
    Ok(plan)
}

/// Whether `node`'s height is bounded by its own style (a fixed or max
/// height), so it can host a lazy list even inside an unbounded vertical
/// scroll. Android's `hasBoundedHeight`.
pub fn has_bounded_height<H: LazyScrollHost>(host: &H, node: H::Node) -> bool {
    if host.render_flags(node) & RENDER_FLAG_HAS_SIZE_CONSTRAINTS == 0 {
        return false;
    }
    host.height(node).is_some_and(|h| !h.is_fraction())
        || host.image_height(node) > 0
        || host.max_height(node).is_some_and(|h| !h.is_fraction())
}

/// Plans the lazy items of vertical ScrollView `scroll_view`, or returns why a
/// lazy list could not reproduce the eager layout exactly.
///
/// The items are the children of the ScrollView's sole child when that child
/// is a hoistable wrapper STACK, else the ScrollView's own children. In both,
/// a direct EACH that can be spliced contributes its visible instances instead
/// of itself, and (under a hoisted wrapper) a plain vertical child STACK is
/// flattened into its children, up to [`MAX_NESTED_STACK_DEPTH`] levels. Any
/// item with [`RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE`] or that the
/// eager column would give a `weight` keeps the ScrollView eager.
pub fn plan_lazy_scroll_items<H: LazyScrollHost>(
    host: &H,
    scroll_view: H::Node,
    is_virtualized: bool,
) -> Result<LazyScrollPlan<H::Node>, LazyScrollKeepReason> {
    use LazyScrollKeepReason as Keep;

    let sv_flags = host.render_flags(scroll_view);
    if !parent_stretches_child(host, scroll_view, sv_flags) {
        return Err(Keep::ScrollAlignment);
    }
    // Only a typed SCROLL_VIEW folds its padding into the content padding.
    let sv_padding = if node_type_of(sv_flags) == NODE_TYPE_SCROLL_VIEW {
        padding_of(host, scroll_view, sv_flags)
    } else {
        Insets::default()
    };
    if sv_padding.has_fraction() {
        return Err(Keep::PercentagePadding);
    }

    let can_hoist_wrapper = !(is_virtualized && host.scroll_item_height(scroll_view).is_some());
    let mut wrapper = None;
    if host.child_count(scroll_view) == 1 && can_hoist_wrapper {
        let only = host.child(scroll_view, 0);
        if is_hoistable_wrapper(host, only, scroll_view) {
            wrapper = Some(only);
        } else if !is_virtualized && node_type_of(host.render_flags(only)) == NODE_TYPE_STACK {
            return Err(Keep::NotHoistableWrapper);
        }
    }
    let wrapper_padding = match wrapper {
        Some(w) => padding_of(host, w, host.render_flags(w)),
        None => Insets::default(),
    };
    if wrapper_padding.has_fraction() {
        return Err(Keep::PercentagePadding);
    }
    let item_max_width_dp = match wrapper {
        Some(w) => centered_column_item_max_width(host, w, &wrapper_padding),
        None => None,
    };

    // The ScrollView's own eager column spaces its children by its dp gap,
    // whatever its justify; a hoisted wrapper spaces them like its own column.
    let (top, top_gap) = match wrapper {
        Some(w) => (w, column_gap_dp(host, w).ok_or(Keep::WrapperGap)?),
        None => (scroll_view, host.gap(scroll_view).and_then(Length::dp).unwrap_or(0.0)),
    };

    let mut planner = Planner {
        host,
        items: Vec::with_capacity(host.child_count(top)),
        spliced_repeaters: Vec::new(),
    };
    planner.emit_container_children(top, top_gap, wrapper.is_some(), 0.0, 0)?;

    let (mut sum, mut n) = (0u64, 0u64);
    for item in planner.items.iter().filter(|i| !i.placeholder) {
        sum += u64::from(host.item_weight(item.node));
        n += 1;
    }
    let mean_weight = if n == 0 { 0.0 } else { sum as f32 / n as f32 };

    Ok(LazyScrollPlan {
        scroll_view,
        wrapper,
        items: planner.items,
        scroll_view_padding: sv_padding,
        wrapper_padding,
        item_max_width_dp,
        spliced_repeaters: planner.spliced_repeaters,
        mean_weight,
    })
}

struct Planner<'h, H: LazyScrollHost> {
    host: &'h H,
    items: Vec<LazyItem<H::Node>>,
    spliced_repeaters: Vec<H::Node>,
}

impl<H: LazyScrollHost> Planner<'_, H> {
    fn add(&mut self, node: H::Node, container: H::Node, top_gap_dp: f32, placeholder: bool) {
        self.items.push(LazyItem { node, container, top_gap_dp, placeholder });
    }

    /// Emits `container`'s children as items. Returns whether it emitted any.
    fn emit_container_children(
        &mut self,
        container: H::Node,
        container_gap: f32,
        container_is_column: bool,
        initial_gap_before: f32,
        depth: u32,
    ) -> Result<bool, LazyScrollKeepReason> {
        use LazyScrollKeepReason as Keep;
        let host = self.host;
        let mut emitted_in_container = false;
        for i in 0..host.child_count(container) {
            let child = host.child(container, i);
            let child_flags = host.render_flags(child);
            if is_hidden(host, child, child_flags) {
                continue;
            }
            let gap_before = if emitted_in_container { container_gap } else { initial_gap_before };
            let child_type = node_type_of(child_flags);
            if child_type == NODE_TYPE_EACH {
                // A repeater has no box of its own (`Kind::Contents`, CSS `display:
                // contents`): its rows are `container`'s children, so `container`'s gap
                // goes between them, as in the eager stack and on web.
                if each_is_spliceable(host, child, child_flags, container) {
                    self.spliced_repeaters.push(child);
                    let mut emitted_in_each = false;
                    for j in 0..host.child_count(child) {
                        let item = host.child(child, j);
                        let item_flags = host.render_flags(item);
                        if is_hidden(host, item, item_flags) {
                            continue;
                        }
                        if item_flags & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE != 0 {
                            return Err(Keep::OverlayOrLifecycleInSubtree);
                        }
                        if column_child_needs_weight(host, item, item_flags) {
                            return Err(Keep::ChildNeedsWeight);
                        }
                        let gap = if emitted_in_each { container_gap } else { gap_before };
                        self.add(item, child, gap, false);
                        emitted_in_each = true;
                    }
                    if !emitted_in_each {
                        self.add(child, child, gap_before, true);
                    }
                    emitted_in_container = true;
                    continue;
                }
            } else if container_is_column
                && child_type == NODE_TYPE_STACK
                && depth < MAX_NESTED_STACK_DEPTH
            {
                if let Some(stack_gap) =
                    flattenable_child_stack_gap(host, child, child_flags, container)
                {
                    let child_emitted = self.emit_container_children(
                        child,
                        stack_gap,
                        true,
                        gap_before,
                        depth + 1,
                    )?;
                    if !child_emitted {
                        self.add(child, container, gap_before, true);
                    }
                    emitted_in_container = true;
                    continue;
                }
            }
            if child_flags & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE != 0 {
                return Err(Keep::OverlayOrLifecycleInSubtree);
            }
            if container_is_column && column_child_needs_weight(host, child, child_flags) {
                return Err(Keep::ChildNeedsWeight);
            }
            self.add(child, container, gap_before, false);
            emitted_in_container = true;
        }
        Ok(emitted_in_container)
    }
}

/// `flags` without the node type, the per-axis detail bits and the aggregated
/// subtree bit, for checking against an allow-list.
#[inline]
fn trait_bits(flags: u64) -> u64 {
    flags & TRAIT_BITS_MASK & !RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE
}

fn padding_of<H: LazyScrollHost>(host: &H, node: H::Node, flags: u64) -> Insets {
    if flags & RENDER_FLAG_STYLE_PADDING == 0 {
        Insets::default()
    } else {
        host.padding(node)
    }
}

/// Hidden the way the renderers decide it.
fn is_hidden<H: LazyScrollHost>(host: &H, node: H::Node, flags: u64) -> bool {
    flags & RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY != 0 && host.is_hidden(node)
}

fn is_hoistable_wrapper<H: LazyScrollHost>(host: &H, node: H::Node, scroll_view: H::Node) -> bool {
    let flags = host.render_flags(node);
    if node_type_of(flags) != NODE_TYPE_STACK || host.has_host_override("stack") {
        return false;
    }
    if flags & RENDER_FLAG_HAS_ASPECT_RATIO != 0 || host.aspect_ratio(node) > 0.0 {
        return false;
    }
    let sized = if trait_bits(flags) & !HOISTABLE_WRAPPER_FLAGS == 0
        && is_full_width_only(host, node, flags)
    {
        true
    } else {
        trait_bits(flags) & !CENTERED_COLUMN_WRAPPER_FLAGS == 0
            && is_centered_column(host, node, flags)
    };
    sized
        && is_plain_vertical_column(flags)
        && has_start_justification(host, node, flags)
        && has_leading_alignment(host, node, flags)
        && (flags & RENDER_FLAG_HAS_GAP == 0 || !host.gap(node).is_some_and(Length::is_fraction))
        && parent_stretches_child(host, scroll_view, host.render_flags(scroll_view))
}

/// Whether `node` is a centered reading column: `max-width` in dp with
/// `align-self: center`, otherwise sized like a full-width wrapper (`width:
/// 100%` or no width, no height, min width or max height), not positioned,
/// and with the same padding on its left and right in either direction (so
/// centering its items between the content padding puts them where the eager
/// column does).
fn is_centered_column<H: LazyScrollHost>(host: &H, node: H::Node, flags: u64) -> bool {
    if flags & RENDER_FLAG_HAS_MIN_MAX_WIDTH == 0
        || flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0
    {
        return false;
    }
    if flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH != 0 && flags & RENDER_FLAG_IS_FULL_WIDTH == 0 {
        return false;
    }
    if host.image_width(node) != 0 || host.min_width(node).is_some() || host.is_positioned(node) {
        return false;
    }
    if !host.max_width(node).and_then(Length::dp).is_some_and(|w| w > 0.0) {
        return false;
    }
    if normalized(&host.align_self(node)) != "center" {
        return false;
    }
    let pad = padding_of(host, node, flags);
    let dp = |e: Option<Length>| e.and_then(Length::dp).unwrap_or(0.0);
    [false, true].iter().all(|&rtl| dp(pad.effective_left(rtl)) == dp(pad.effective_right(rtl)))
}

/// The item width cap of a hoisted centered column wrapper (see
/// [`LazyScrollPlan::item_max_width_dp`]), `None` for a full-width wrapper.
fn centered_column_item_max_width<H: LazyScrollHost>(
    host: &H,
    wrapper: H::Node,
    padding: &Insets,
) -> Option<f32> {
    let flags = host.render_flags(wrapper);
    if flags & RENDER_FLAG_HAS_MIN_MAX_WIDTH == 0 {
        return None;
    }
    let max = host.max_width(wrapper).and_then(Length::dp)?;
    let inner = if host.is_content_box(wrapper) {
        max
    } else {
        let dp = |e: Option<Length>| e.and_then(Length::dp).unwrap_or(0.0);
        max - dp(padding.effective_left(false)) - dp(padding.effective_right(false))
    };
    Some(inner.max(0.0))
}

/// The gap between `stack`'s children if `stack` is a plain vertical unpadded
/// child STACK that can be flattened into `container`'s items.
fn flattenable_child_stack_gap<H: LazyScrollHost>(
    host: &H,
    stack: H::Node,
    stack_flags: u64,
    container: H::Node,
) -> Option<f32> {
    if host.has_host_override("stack") {
        return None;
    }
    if trait_bits(stack_flags) & !FLATTENABLE_CHILD_STACK_FLAGS != 0 {
        return None;
    }
    if !is_full_width_only(host, stack, stack_flags)
        || !is_plain_vertical_column(stack_flags)
        || !has_leading_alignment(host, stack, stack_flags)
        || !parent_stretches_child(host, container, host.render_flags(container))
    {
        return None;
    }
    column_gap_dp(host, stack)
}

/// Whether `each`'s instances can be spliced into `container`'s items:
/// `container` has leading alignment, and `each` is vertical, non-wrapping,
/// full-width only, stretches its instances and decorates nothing. Its own
/// gap plays no part: a repeater has no box, so `container`'s gap spaces its
/// instances.
fn each_is_spliceable<H: LazyScrollHost>(
    host: &H,
    each: H::Node,
    each_flags: u64,
    container: H::Node,
) -> bool {
    !host.has_host_override("each")
        && trait_bits(each_flags) & !SPLICEABLE_EACH_FLAGS == 0
        && is_full_width_only(host, each, each_flags)
        && is_plain_vertical_column(each_flags)
        && has_leading_alignment(host, container, host.render_flags(container))
        && parent_stretches_child(host, each, each_flags)
}

/// True when `node`'s only size constraint is `width: 100%`, which renders
/// exactly like the fill-width a hoisted wrapper / spliced EACH gets anyway.
fn is_full_width_only<H: LazyScrollHost>(host: &H, node: H::Node, flags: u64) -> bool {
    if flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS == 0 {
        return true;
    }
    if flags
        & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT
            | RENDER_FLAG_HAS_MIN_MAX_WIDTH
            | RENDER_FLAG_HAS_MIN_MAX_HEIGHT)
        != 0
    {
        return false;
    }
    flags & RENDER_FLAG_IS_FULL_WIDTH != 0 && host.image_width(node) == 0
}

/// The gap an eager column of `container` leaves between two children when
/// it justifies to the start. `None` when the gap is a percentage (resolved
/// against a height an unbounded scroll does not have) or `justify_content`
/// is anything else.
fn column_gap_dp<H: LazyScrollHost>(host: &H, container: H::Node) -> Option<f32> {
    let flags = host.render_flags(container);
    if flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT == 0 {
        return Some(0.0);
    }
    if !has_start_justification(host, container, flags) {
        return None;
    }
    if flags & RENDER_FLAG_HAS_GAP == 0 {
        return Some(0.0);
    }
    match host.gap(container) {
        Some(Length::Fraction(_)) => None,
        Some(Length::Dp(v)) => Some(v),
        None => Some(0.0),
    }
}

fn is_plain_vertical_column(flags: u64) -> bool {
    flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT == 0
        || flags & (RENDER_FLAG_IS_HORIZONTAL_STACK | RENDER_FLAG_HAS_FLEX_WRAP) == 0
}

fn normalized(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// `justify_content` values that place a container's children at its top
/// with its declared gap.
pub fn has_start_justification<H: LazyScrollHost>(host: &H, node: H::Node, flags: u64) -> bool {
    if flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT == 0 || flags & RENDER_FLAG_HAS_JUSTIFY_CONTENT == 0
    {
        return true;
    }
    matches!(normalized(&host.justify_content(node)).as_str(), "" | "start" | "flex-start")
}

/// `align_items` values that keep a container's children leading-aligned.
fn has_leading_alignment<H: LazyScrollHost>(host: &H, node: H::Node, flags: u64) -> bool {
    if flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT == 0
        || flags & RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS == 0
    {
        return true;
    }
    matches!(normalized(&host.align_items(node)).as_str(), "" | "stretch" | "start" | "flex-start")
}

/// Whether `parent` stretches a child with no align-self / flex / size other
/// than `width: 100%` to its full width: only `align_items` matters.
fn parent_stretches_child<H: LazyScrollHost>(host: &H, parent: H::Node, flags: u64) -> bool {
    if flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT == 0
        || flags & RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS == 0
    {
        return true;
    }
    matches!(normalized(&host.align_items(parent)).as_str(), "" | "stretch")
}

/// Whether the eager column would give `child` a `weight` (flex-grow /
/// flex-shrink, or the implicit weight of a nested scroll view without an
/// explicit height), which a lazy list cannot reproduce.
fn column_child_needs_weight<H: LazyScrollHost>(host: &H, child: H::Node, flags: u64) -> bool {
    let has_layout = flags & RENDER_FLAG_HAS_LAYOUT_STYLE != 0;
    let has_flex = flags & RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX != 0;
    if has_flex && has_layout {
        if host.flex_shrink(child).is_some_and(|s| s > 0.0) {
            return true;
        }
        if host.flex_grow(child) > 0.0 {
            return true;
        }
    }
    node_type_of(flags) == NODE_TYPE_SCROLL_VIEW
        && !column_child_has_explicit_height(host, child, flags)
}

fn column_child_has_explicit_height<H: LazyScrollHost>(
    host: &H,
    child: H::Node,
    flags: u64,
) -> bool {
    if flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT == 0 || flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS == 0
    {
        return false;
    }
    (flags & RENDER_FLAG_HAS_LAYOUT_STYLE != 0 && host.height(child).is_some())
        || host.image_height(child) > 0
}
