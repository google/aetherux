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

//! The layout solver's core adapter (`core/layout_solver/README.md` §7).
//!
//! Turns a node of the rendered [`UpbNodeTree`] into the solver's
//! [`ComputedLayout`], and builds the child list of one container solve.
//!
//! Its input is the node *after* its linked style is materialized
//! ([`crate::token_resolver::CoreStyleTable::apply_style_to_node`]),
//! so class rules (`.card`, the framework's `.ae-center`, `.ae-hidden`, ...)
//! already sit in `layout_style`. What the cascade does not carry is what Web
//! SSR adds by node type -- `.ae-stack.ae-col`, `.ae-box`, `.ae-scroll`, the
//! `.ae-screen` wrapper -- plus the few rules SSR emits per node (growing
//! items, `.ae-self-center`) and `aether.web.css`'s scroll-child rule (P6).
//! Those are encoded here, below the authored style, exactly as the browser
//! applies them below an inline `style`.
//!
//! The conversion is a pure function of the node, its [`Inherited`] context
//! and an [`AdapterEnv`] (viewport and dimension tokens), so the hosts (Phase
//! 3) and the conformance test (`core/tests/layout_solver_conformance_test.rs`)
//! share it.

use crate::token_resolver::resolved_style;
use aether_layout_solver::style::{
    AlignItems, BoxSizing, ComputedLayout, Dimension, Display, FlexAxis, LengthPercentage,
    LengthPercentageAuto, Overflow, Position, TextDirection,
};
use aether_layout_solver::{Rect, Size};
use layout_rust_proto::{
    BorderSideView, BorderStyle, CssDisplay, DimensionValueView, EdgeInsetsView, LayoutDirection,
    LayoutStyleView, NodeType, OverflowMode, PositionType, SemanticTag, UINodeView,
};

use crate::token_resolver::CoreTokenResolver;
use crate::upb_node_tree::{NodeHandle, UpbNodeTree, RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE};

/// Resolves a dimension `token_key` to dp. Implemented by
/// [`CoreTokenResolver`]; tests can pass [`NoTokens`].
pub trait DimensionTokens {
    fn dimension(&self, key: &str) -> Option<f32>;
}

impl DimensionTokens for CoreTokenResolver {
    fn dimension(&self, key: &str) -> Option<f32> {
        self.resolve_dimension_by_key(key)
    }
}

/// No tokens loaded: every `token_key` length is unresolved.
pub struct NoTokens;

impl DimensionTokens for NoTokens {
    fn dimension(&self, _key: &str) -> Option<f32> {
        None
    }
}

/// What the conversion needs beyond the node itself.
pub struct AdapterEnv<'a> {
    /// The viewport in dp, for `vw`/`vh` lengths and the `.ae-screen` wrapper.
    pub viewport: Size<f32>,
    pub tokens: &'a dyn DimensionTokens,
    /// `sys.active_route`, when the host has published it. Until then each
    /// ROUTER shows its landing route (rule 12).
    pub active_route: Option<&'a str>,
    /// The document direction (`<html dir>` on Web, `sys.dir` in the store):
    /// what the screen inherits when its own `layout_direction` is `Auto`.
    pub root_direction: TextDirection,
    /// The ids of the `ERROR_BOUNDARY`s in their error state
    /// (`sys.error_boundaries`): each shows its FALLBACK in place of its other
    /// children (rule 4e).
    pub errored_boundaries: &'a [String],
    /// The ids of the `SUSPENSE`s whose content is pending (`sys.suspense_pending`): each shows
    /// its FALLBACK in place of its other children, which stay mounted but lay out no box
    /// (rule 4d).
    pub pending_suspense: &'a [String],
    /// Memoizes [`computed_layout`] across one layout pass; see [`ComputedLayoutMemo`].
    pub memo: Option<&'a ComputedLayoutMemo>,
    /// Lays out `<details>` and `<summary>` as block containers, as the browser does, instead
    /// of host-measured leaves. Set by headless scene builds, which have no native
    /// disclosure widget to measure and draw them.
    pub headless_disclosure: bool,
    /// Apple metrics for platform-drawn chrome (a collapsing header's expanded height, §13):
    /// `sys.platform` is `ios` / `macos`. Material metrics otherwise.
    pub apple_metrics: bool,
}

/// Remembers [`computed_layout`] results for one layout pass over a tree that does not change
/// during the pass (a flat scene build). Most nodes share their set's style with their siblings,
/// and a container's own layout is computed again for its solve after its parent's solve computed
/// it as a child, so the same inputs recur. Only what `computed_layout` reads is keyed: the node's
/// style (its set, or its own style's address, which the tree keeps alive for the pass), type,
/// semantic tag and `hidden`, what it inherited, and the viewport (`vw`/`vh` lengths). The pass
/// keeps one [`DimensionTokens`] for its lifetime, so tokens are not keyed.
#[derive(Default)]
pub struct ComputedLayoutMemo {
    map: std::cell::RefCell<std::collections::HashMap<ComputedLayoutKey, ComputedLayout>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ComputedStyleKey {
    None,
    Set(u32),
    Own(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ComputedLayoutKey {
    style: ComputedStyleKey,
    node_type: i32,
    semantic_tag: i32,
    hidden: bool,
    rtl: bool,
    root: bool,
    no_shrink: bool,
    block_flow: bool,
    scroll_item: Option<ScrollItemSize>,
    viewport: (u32, u32),
}

impl ComputedLayoutKey {
    fn new(node: UINodeView<'_>, inherited: Inherited, env: &AdapterEnv<'_>) -> Self {
        use protobuf::MessageViewInterop as _;
        let style = if node.has_layout_style() {
            ComputedStyleKey::Own(node.layout_style().__unstable_as_raw_message() as usize)
        } else if node.style() != 0 {
            ComputedStyleKey::Set(node.style())
        } else {
            ComputedStyleKey::None
        };
        Self {
            style,
            node_type: i32::from(node.r#type()),
            semantic_tag: i32::from(node.semantic_tag()),
            hidden: node.hidden(),
            rtl: inherited.direction == TextDirection::Rtl,
            root: inherited.parent.is_none(),
            no_shrink: inherited.no_shrink,
            block_flow: inherited.block_flow,
            scroll_item: inherited.scroll_item,
            viewport: (env.viewport.width.to_bits(), env.viewport.height.to_bits()),
        }
    }
}

/// A scroll's `scroll_item_height`: the size along the scroll axis Web gives
/// each of its rows (rule 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScrollItemSize {
    /// The scroll runs horizontally, so the size is a width.
    pub horizontal: bool,
    pub dp: i32,
}

/// What a node takes from its ancestors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inherited {
    /// The parent's resolved `layout_direction` (the screen's at the root).
    pub direction: TextDirection,
    /// The parent's node type; `None` for the screen root.
    pub parent: Option<NodeType>,
    /// The parent's children keep their size: Web's `.ae-scroll > *` and
    /// `.ae-block > *` rules, or block flow (rule 6).
    pub no_shrink: bool,
    /// The parent has an authored `display: block` / `flow-root`, so its
    /// direct children are in block flow rather than flex items.
    pub block_flow: bool,
    /// The parent is a scroll with a `scroll_item_height` (rule 13).
    pub scroll_item: Option<ScrollItemSize>,
    /// The main axis of a `.ae-stack` parent, in which a scroll flexes (rule 14).
    pub stack_axis: Option<FlexAxis>,
}

impl Inherited {
    /// The screen root, under the `.ae-screen` wrapper.
    pub const fn root(direction: TextDirection) -> Self {
        Self {
            direction,
            parent: None,
            no_shrink: false,
            block_flow: false,
            scroll_item: None,
            stack_axis: None,
        }
    }

    /// What the children of `node` inherit, given what `node` inherited.
    pub fn for_children_of(node: UINodeView<'_>, inherited: Inherited) -> Self {
        let resolved = resolved_style(node);
        let ls = resolved.view();
        let (no_shrink, block_flow, scroll_item, stack_axis) = if is_transparent(node) {
            // No element on Web: the children are the DOM children of
            // `node`'s parent, so its child rules apply to them.
            (
                inherited.no_shrink,
                inherited.block_flow,
                inherited.scroll_item,
                inherited.stack_axis,
            )
        } else {
            let (kind, ov) = kind_of_with(node, ls, inherited);
            let block_flow = ov == DisplayOverride::Block;
            let no_shrink = matches!(kind, Kind::Scroll | Kind::Block) || block_flow;
            let item = node.scroll_item_height();
            let scroll_item = (kind == Kind::Scroll && item > 0).then(|| {
                let axis = aether_style_kv::flex_axis(ls.direction());
                ScrollItemSize { horizontal: axis == Some(FlexAxis::Row), dp: item }
            });
            let stack_axis = (kind == Kind::Stack)
                .then(|| aether_style_kv::flex_axis(ls.direction()).unwrap_or(FlexAxis::Column));
            (no_shrink, block_flow, scroll_item, stack_axis)
        };
        Self {
            direction: resolve_direction(ls.layout_direction(), inherited.direction),
            parent: Some(node.r#type()),
            no_shrink,
            block_flow,
            scroll_item,
            stack_axis,
        }
    }
}

/// The primitive kind behind a node, as Web SSR lays it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// `.ae-stack.ae-col` / `.ae-stack.ae-row`.
    Stack,
    /// `.ae-box`: the 1×1 grid overlay.
    Box,
    /// A `BOX` with an authored `display: flex`: CSS's default row axis
    /// unless `direction` is authored (rule 4a).
    Flex,
    /// `.ae-block`: a block-layout semantic tag or `LAZY_VIEW`, or an authored
    /// `display: block`. A flex column whose children keep their size
    /// (rule 4b).
    Block,
    /// `.ae-scroll.ae-col` / `.ae-scroll.ae-row`.
    Scroll,
    /// `.ae-router`.
    Router,
    /// `.ae-route`.
    Route,
    /// A nested `SCREEN`, or the `<main>` root SSR merges into the
    /// `.ae-screen` element; laid out like the `.ae-screen` wrapper.
    Screen,
    /// `display: contents`: `EACH` rows, a `SUSPENSE`'s children and
    /// `ERROR_BOUNDARY` children lay out in the parent's solve (rule 4c).
    Contents,
    /// Host-measured: text, media, controls, lists, tables, and anything
    /// else whose Web layout is not flex or the overlay.
    Leaf,
}

/// Semantic `BOX` tags SSR lays out as `.ae-block`; mirrors
/// `aether_web_ssr::is_block_layout_tag`.
pub(super) fn is_block_layout_tag(tag: SemanticTag) -> bool {
    matches!(
        tag,
        SemanticTag::Main
            | SemanticTag::Header
            | SemanticTag::Footer
            | SemanticTag::Nav
            | SemanticTag::Section
            | SemanticTag::Article
            | SemanticTag::Aside
            | SemanticTag::Address
            | SemanticTag::Hgroup
            | SemanticTag::Search
            | SemanticTag::Form
            | SemanticTag::Blockquote
            | SemanticTag::Figure
            | SemanticTag::A
    )
}

/// Whether `node` is a `<details>` or `<summary>` `BOX`. On the platform path the host's
/// disclosure widget lays them out (they are leaves); a headless render lays them out as the
/// browser does, as block containers ([`AdapterEnv::headless_disclosure`]).
pub(super) fn is_disclosure_box(node: UINodeView<'_>) -> bool {
    node.r#type() == NodeType::Box
        && matches!(node.semantic_tag(), SemanticTag::Details | SemanticTag::Summary)
}

/// Wrappers with no element of their own on the settled page: `EACH` rows go
/// straight into the parent, and streaming replaces a `SUSPENSE`'s slot with
/// its content.
pub(super) fn is_transparent(node: UINodeView<'_>) -> bool {
    matches!(node.r#type(), NodeType::Each | NodeType::Suspense)
}

/// Whether `node` is an `ERROR_BOUNDARY` in its error state (rule 4e).
pub(super) fn is_errored_boundary(node: UINodeView<'_>, env: &AdapterEnv<'_>) -> bool {
    node.r#type() == NodeType::ErrorBoundary && {
        let id = node.id().to_str().unwrap_or("");
        !id.is_empty() && env.errored_boundaries.iter().any(|e| e == id)
    }
}

/// Whether `node` is a `SUSPENSE` whose content is still pending (rule 4d): a client-side
/// suspension source under it has not settled since it first mounted.
pub(super) fn is_pending_suspense(node: UINodeView<'_>, env: &AdapterEnv<'_>) -> bool {
    node.r#type() == NodeType::Suspense && {
        let id = node.id().to_str().unwrap_or("");
        !id.is_empty() && env.pending_suspense.iter().any(|e| e == id)
    }
}

/// Whether `node` shows its `FALLBACK` in place of its other children: an errored
/// `ERROR_BOUNDARY` (rule 4e) or a pending `SUSPENSE` (rule 4d).
pub(super) fn shows_fallback(node: UINodeView<'_>, env: &AdapterEnv<'_>) -> bool {
    is_errored_boundary(node, env) || is_pending_suspense(node, env)
}

/// The kind the node type gives, before `display` (rule 4).
pub(super) fn type_kind(node: UINodeView<'_>, inherited: Inherited) -> Kind {
    match node.r#type() {
        t if crate::upb_node_tree::is_stack_layout(t) => Kind::Stack,
        // A `<main>` screen root is merged into the `.ae-screen` element
        // itself (`web.rs`), so it lays out as the Screen.
        NodeType::Box => match node.semantic_tag() {
            SemanticTag::Main if inherited.parent.is_none() => Kind::Screen,
            SemanticTag::Unspecified | SemanticTag::Div => Kind::Box,
            tag if is_block_layout_tag(tag) => Kind::Block,
            _ => Kind::Leaf,
        },
        // Streaming replaces the `.ae-suspense-streamed` slot with the
        // content, so a settled SUSPENSE has no box (rule 4c).
        NodeType::Each | NodeType::Suspense | NodeType::ErrorBoundary => Kind::Contents,
        NodeType::LazyView => Kind::Block,
        // A shown FALLBACK is a plain `<div class="ae-fallback">` in block
        // flow (rule 4e); `children_of` hides every other one (rule 4d).
        NodeType::Fallback => Kind::Block,
        NodeType::ScrollView => Kind::Scroll,
        NodeType::Router => Kind::Router,
        NodeType::Route => Kind::Route,
        NodeType::Screen => Kind::Screen,
        _ => Kind::Leaf,
    }
}

/// What an authored `display` (after the cascade) does to the type's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DisplayOverride {
    /// Unset: the type decides.
    Default,
    None,
    Contents,
    /// `flex` / `inline-flex`.
    Flex,
    /// `block` / `flow-root`, approximated as `.ae-block`.
    Block,
    /// `grid` / `inline-grid`.
    Grid,
    /// Anything else (`inline`, `inline-block`, `table`, ...): not a
    /// solver container.
    Other,
}

pub(super) fn display_override_with(
    node: UINodeView<'_>,
    ls: LayoutStyleView<'_>,
) -> DisplayOverride {
    if node.hidden() || matches!(node.r#type(), NodeType::Dialog | NodeType::Drawer) {
        return DisplayOverride::None;
    }
    match ls.display() {
        CssDisplay::Unspecified => DisplayOverride::Default,
        CssDisplay::None => DisplayOverride::None,
        CssDisplay::Contents => DisplayOverride::Contents,
        CssDisplay::Flex | CssDisplay::InlineFlex => DisplayOverride::Flex,
        CssDisplay::Block | CssDisplay::FlowRoot => DisplayOverride::Block,
        CssDisplay::Grid | CssDisplay::InlineGrid => DisplayOverride::Grid,
        _ => DisplayOverride::Other,
    }
}

/// Whether `node`'s authored `display` makes it a flex or block container (see
/// `kind_of_with`), which overrides a semantic tag that would otherwise lay out as a leaf.
pub(crate) fn has_container_display(
    node: UINodeView<'_>,
    ls: Option<LayoutStyleView<'_>>,
) -> bool {
    ls.is_some_and(|ls| {
        matches!(display_override_with(node, ls), DisplayOverride::Flex | DisplayOverride::Block)
    })
}

pub(super) fn display_override(node: UINodeView<'_>) -> DisplayOverride {
    if node.hidden() {
        return DisplayOverride::None;
    }
    display_override_with(node, resolved_style(node).view())
}

/// Whether `node`, a `BOX` with no authored `display`, is a plain `<div>`, which lays out as a
/// block: its children stack, as in the browser's block flow. `<Box>` (no semantic tag) is
/// the overlay. Mirrored by `aether_web_ssr::is_plain_block_div` and the native
/// `isBlockSemanticTag`.
pub(super) fn is_plain_block_div(node: UINodeView<'_>) -> bool {
    node.semantic_tag() == SemanticTag::Div
}

pub(super) fn kind_of_with(
    node: UINodeView<'_>,
    ls: LayoutStyleView<'_>,
    inherited: Inherited,
) -> (Kind, DisplayOverride) {
    let kind = type_kind(node, inherited);
    let ov = display_override_with(node, ls);
    let k = match (kind, ov) {
        // `<label style={{display: 'flex'}}>`, `<span style={{display: 'block'}}>`: an
        // authored flex or block display makes an inline-level tagged BOX a container, as
        // CSS does for every element (block-level tags get the same rule below). Without
        // it a `<label>` wrapping a checkbox is a host-measured leaf and collapses to zero
        // size wherever no host lays out its children (headless renders, flat scenes).
        (Kind::Leaf, DisplayOverride::Flex) if node.r#type() == NodeType::Box => Kind::Flex,
        (Kind::Leaf, DisplayOverride::Block) if node.r#type() == NodeType::Box => Kind::Block,
        (Kind::Leaf | Kind::Contents, _) => kind,
        // A plain `<div>` with no authored `display` is a block (see `is_plain_block_div`).
        (Kind::Box, DisplayOverride::Default) if is_plain_block_div(node) => Kind::Block,
        (_, DisplayOverride::Default | DisplayOverride::None) => kind,
        (_, DisplayOverride::Contents) => Kind::Contents,
        (Kind::Box, DisplayOverride::Flex) => Kind::Flex,
        // `<header style={{display: 'flex'}}>`, `<nav>`, `<section>`, ...: an authored `flex`
        // makes a block-level semantic element a flex container, exactly as on a `<div>`.
        (Kind::Block, DisplayOverride::Flex) => Kind::Flex,
        (_, DisplayOverride::Flex) => kind,
        (Kind::Stack | Kind::Box | Kind::Flex, DisplayOverride::Block) => Kind::Block,
        (_, DisplayOverride::Block) => kind,
        (Kind::Box, DisplayOverride::Grid) => Kind::Box,
        (_, DisplayOverride::Grid | DisplayOverride::Other) => Kind::Leaf,
    };
    (k, ov)
}

/// The node's kind after `display` (rule 4). Host-measured leaves and
/// element-less wrappers ignore `display` other than `none`.
pub(super) fn kind_of(node: UINodeView<'_>, inherited: Inherited) -> Kind {
    kind_of_with(node, resolved_style(node).view(), inherited).0
}

pub(super) fn resolve_direction(own: LayoutDirection, inherited: TextDirection) -> TextDirection {
    match own {
        LayoutDirection::Rtl => TextDirection::Rtl,
        LayoutDirection::Ltr => TextDirection::Ltr,
        // `Auto` renders as the parent's direction on mobile (layout.proto).
        _ => inherited,
    }
}

/// A `DimensionValue` with `vw`/`vh` and tokens resolved to dp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Len {
    Px(f32),
    Pct(f32),
    Auto,
}

impl AdapterEnv<'_> {
    /// `None` when the value carries nothing usable: unset, or a token that
    /// is not loaded (Web would fall back to the declaration below it, so the
    /// field stays at its default).
    pub(super) fn len(&self, d: DimensionValueView<'_>) -> Option<Len> {
        let finite = |v: f32| v.is_finite().then_some(v);
        if d.has_auto() && d.auto() {
            return Some(Len::Auto);
        }
        let key = d.token_key().to_str().unwrap_or("");
        if !key.is_empty() {
            return self.tokens.dimension(key).and_then(finite).map(Len::Px);
        }
        if d.has_percentage() {
            finite(d.percentage()).map(Len::Pct)
        } else if d.has_vw() {
            finite(d.vw() * self.viewport.width).map(Len::Px)
        } else if d.has_vh() {
            finite(d.vh() * self.viewport.height).map(Len::Px)
        } else if d.has_dp() {
            finite(d.dp()).map(Len::Px)
        } else {
            None
        }
    }

    /// Physical edges with logical `start`/`end` mapped through `rtl`. The
    /// logical edges win on the same side (SSR emits them after the physical
    /// ones). Unset edges are `None`.
    pub(super) fn edges(&self, e: EdgeInsetsView<'_>, rtl: bool) -> Rect<Option<Len>> {
        let side = |has: bool, d: DimensionValueView<'_>| if has { self.len(d) } else { None };
        let mut r = Rect {
            left: side(e.has_left(), e.left()),
            right: side(e.has_right(), e.right()),
            top: side(e.has_top(), e.top()),
            bottom: side(e.has_bottom(), e.bottom()),
        };
        let (start, end) =
            if rtl { (&mut r.right, &mut r.left) } else { (&mut r.left, &mut r.right) };
        if let Some(v) = side(e.has_start(), e.start()) {
            *start = Some(v);
        }
        if let Some(v) = side(e.has_end(), e.end()) {
            *end = Some(v);
        }
        r
    }

    /// The width a `BorderSide` declares, or `None` when SSR emits no
    /// declaration for it (no width, zero width, style `none`), so the side
    /// keeps what was below it. A percentage is not a valid border width, so
    /// the browser drops it too.
    pub(super) fn border_width(&self, b: BorderSideView<'_>) -> Option<f32> {
        if b.style() == BorderStyle::None {
            return None;
        }
        let w = if b.has_width_dim() {
            match self.len(b.width_dim())? {
                Len::Px(v) => v,
                Len::Pct(_) | Len::Auto => return None,
            }
        } else {
            b.width()
        };
        (w.is_finite() && w > 0.0).then_some(w)
    }
}

fn dimension(l: Len) -> Dimension {
    match l {
        Len::Px(v) => Dimension::Length(v),
        Len::Pct(p) => Dimension::Percent(p),
        Len::Auto => Dimension::Auto,
    }
}

pub(super) fn length_percentage(l: Len) -> LengthPercentage {
    match l {
        Len::Px(v) => LengthPercentage::Length(v),
        Len::Pct(p) => LengthPercentage::Percent(p),
        // `auto` is not valid for padding or gap.
        Len::Auto => LengthPercentage::Length(0.0),
    }
}

pub(super) fn length_percentage_auto(l: Len) -> LengthPercentageAuto {
    match l {
        Len::Px(v) => LengthPercentageAuto::Length(v),
        Len::Pct(p) => LengthPercentageAuto::Percent(p),
        Len::Auto => LengthPercentageAuto::Auto,
    }
}

pub(super) fn overflow(m: OverflowMode) -> Option<Overflow> {
    match m {
        OverflowMode::Unspecified => None,
        OverflowMode::Visible => Some(Overflow::Visible),
        _ => Some(Overflow::Clip),
    }
}

/// The `.ae-screen` wrapper SSR puts around the screen root: a viewport-sized
/// flex column, `position: relative`, `overflow: hidden`.
pub fn screen_wrapper_layout(env: &AdapterEnv<'_>, direction: TextDirection) -> ComputedLayout {
    ComputedLayout {
        display: Display::Flex,
        flex_direction: FlexAxis::Column,
        position: Position::Relative,
        size: Size::new(
            Dimension::Length(env.viewport.width),
            Dimension::Length(env.viewport.height),
        ),
        overflow: Size::new(Overflow::Clip, Overflow::Clip),
        direction,
        ..Default::default()
    }
}

/// The computed layout of one node (README.md §7 rules 1–12). A
/// `display: contents` node comes back as [`Display::None`]: it is never a
/// solver child, because [`container_solve`] lays its children out in its
/// place.
pub fn computed_layout(
    node: UINodeView<'_>,
    inherited: Inherited,
    env: &AdapterEnv<'_>,
) -> ComputedLayout {
    let Some(memo) = env.memo else {
        return computed_layout_uncached(node, inherited, env);
    };
    let key = ComputedLayoutKey::new(node, inherited, env);
    if let Some(hit) = memo.map.borrow().get(&key) {
        return hit.clone();
    }
    let s = computed_layout_uncached(node, inherited, env);
    memo.map.borrow_mut().insert(key, s.clone());
    s
}

pub(super) fn computed_layout_uncached(
    node: UINodeView<'_>,
    inherited: Inherited,
    env: &AdapterEnv<'_>,
) -> ComputedLayout {
    let resolved = resolved_style(node);
    let ls = resolved.view();
    let (kind, ov) = kind_of_with(node, ls, inherited);
    let kind = if kind == Kind::Leaf && env.headless_disclosure && is_disclosure_box(node) {
        if ov == DisplayOverride::Flex {
            Kind::Flex
        } else {
            Kind::Block
        }
    } else {
        kind
    };
    let direction = resolve_direction(ls.layout_direction(), inherited.direction);
    let rtl = direction == TextDirection::Rtl;
    let authored_axis = aether_style_kv::flex_axis(ls.direction());
    let axis = match authored_axis {
        Some(FlexAxis::Row) => FlexAxis::Row,
        _ => FlexAxis::Column,
    };
    // Rule 4a: a `BOX` flex container has no `.ae-row` / `.ae-col` class, so
    // SSR emits an authored `direction` inline (and a bare reversal as
    // `column-reverse`). Block flow has no axis.
    let box_axis = |default: FlexAxis| {
        if node.r#type() != NodeType::Box || ov == DisplayOverride::Block {
            default
        } else if let Some(a) = authored_axis {
            a
        } else if ls.flex_reverse() {
            FlexAxis::Column
        } else {
            default
        }
    };

    // Rules 4, 9: what the node type contributes (SSR's framework classes).
    let fill = Size::new(Dimension::Percent(1.0), Dimension::Percent(1.0));
    let mut s = ComputedLayout { direction, ..Default::default() };
    match kind {
        Kind::Stack => {
            s.display = Display::Flex;
            s.position = Position::Relative;
            s.flex_direction = axis;
        }
        Kind::Box => {
            s.display = Display::Overlay;
            s.position = Position::Relative;
        }
        Kind::Flex | Kind::Block => {
            s.display = Display::Flex;
            s.position = Position::Relative;
            s.flex_direction =
                box_axis(if kind == Kind::Flex { FlexAxis::Row } else { FlexAxis::Column });
        }
        Kind::Scroll => {
            // `.ae-scroll`: 100% × 100%, `min-*: 0`, scrolls on its axis.
            s.display = Display::Flex;
            s.position = Position::Relative;
            s.flex_direction = axis;
            s.size = fill;
            s.min_size = Size::new(Dimension::Length(0.0), Dimension::Length(0.0));
            s.overflow = Size::new(Overflow::Clip, Overflow::Clip);
            s.is_scroll_container = true;
        }
        Kind::Router | Kind::Screen => {
            s.display = Display::Flex;
            s.position = Position::Relative;
            s.flex_direction = box_axis(FlexAxis::Column);
            s.size = fill;
            if kind == Kind::Screen {
                s.overflow = Size::new(Overflow::Clip, Overflow::Clip);
            }
        }
        Kind::Route => {
            // `.ae-route` is not positioned.
            s.display = Display::Flex;
            s.flex_direction = FlexAxis::Column;
            s.size = fill;
        }
        Kind::Leaf => s.display = Display::Leaf,
        Kind::Contents => s.display = Display::None,
    }
    if ov == DisplayOverride::None {
        s.display = Display::None;
    }
    // Rule 14: a scroll fills what its stack has left (`flex: 1 1 0%`), and in a stack with no size
    // of its own on that axis it is as long as its content.
    let flexes_in_stack = if kind == Kind::Scroll { inherited.stack_axis } else { None };
    match flexes_in_stack {
        Some(FlexAxis::Row) => s.size.width = Dimension::Auto,
        Some(FlexAxis::Column) => s.size.height = Dimension::Auto,
        None => {}
    }

    // Rule 1: sizes.
    let dim =
        |has: bool, d: DimensionValueView<'_>| if has { env.len(d).map(dimension) } else { None };
    if let Some(d) = dim(ls.has_width(), ls.width()) {
        s.size.width = d;
    }
    if let Some(d) = dim(ls.has_height(), ls.height()) {
        s.size.height = d;
    }
    if let Some(d) = dim(ls.has_min_width(), ls.min_width()) {
        s.min_size.width = d;
    }
    if let Some(d) = dim(ls.has_min_height(), ls.min_height()) {
        s.min_size.height = d;
    }
    if let Some(d) = dim(ls.has_max_width(), ls.max_width()) {
        s.max_size.width = d;
    }
    if let Some(d) = dim(ls.has_max_height(), ls.max_height()) {
        s.max_size.height = d;
    }
    // Rule 13: `:where(.ae-scroll[ae-row-height]) > *` sizes each row along
    // the scroll axis; an authored size wins, as any rule above it does.
    if let Some(item) = inherited.scroll_item {
        let row = Dimension::Length(item.dp as f32);
        if item.horizontal {
            if !ls.has_width() {
                s.size.width = row;
            }
        } else if !ls.has_height() {
            s.size.height = row;
        }
    }
    // Rule 11.
    let ratio = ls.aspect_ratio();
    s.aspect_ratio = (ratio.is_finite() && ratio > 0.0).then_some(ratio);
    // The framework base sheet makes every element `border-box`; the linker
    // folds an author's `box-sizing: content-box` into the style.
    if ls.box_sizing() == layout_rust_proto::BoxSizing::ContentBox {
        s.box_sizing = BoxSizing::ContentBox;
    }

    // Rule 11: flex factors. A negative factor is invalid CSS, so the
    // declaration is dropped and the default stands. Direct children of an
    // authored `display: block` container are in block flow, not flex items.
    let default_grow = if flexes_in_stack.is_some() { 1.0 } else { 0.0 };
    let grow = if ls.flex_grow() == 0.0 { default_grow } else { ls.flex_grow() };
    s.flex_grow = if !inherited.block_flow && grow.is_finite() && grow > 0.0 { grow } else { 0.0 };
    // Rule 7: SSR emits `flex-basis: 0%` on a growing item (the solver's basis for
    // `flex_grow > 0`). Its minimum stays CSS `auto`: the content-based minimum (Flexbox
    // §4.5), as web now emits no synthetic `min-*: 0`.
    let shrink = ls.flex_shrink();
    s.flex_shrink = if inherited.block_flow {
        0.0
    } else if ls.has_flex_shrink() && shrink.is_finite() && shrink >= 0.0 {
        shrink
    } else if inherited.no_shrink {
        // Rule 6 (P6): `:where(.ae-scroll.ae-col, .ae-scroll.ae-row) > *`
        // and `:where(.ae-block) > *` set `flex-shrink: 0` in
        // `aether.web.css`, outside the mobile cascade.
        0.0
    } else {
        1.0
    };
    s.flex_wrap = ls.flex_wrap();
    // Rule 9b.
    s.flex_reverse = ls.flex_reverse();
    s.flex_wrap_reverse = ls.flex_wrap() && ls.flex_wrap_reverse();

    // Rule 2: box edges.
    if ls.has_padding() {
        let p = env.edges(ls.padding(), rtl);
        let lp = |l: Option<Len>| l.map_or(LengthPercentage::Length(0.0), length_percentage);
        s.padding =
            Rect { left: lp(p.left), right: lp(p.right), top: lp(p.top), bottom: lp(p.bottom) };
    }
    if ls.has_margin() {
        let m = env.edges(ls.margin(), rtl);
        let lpa =
            |l: Option<Len>| l.map_or(LengthPercentageAuto::Length(0.0), length_percentage_auto);
        s.margin =
            Rect { left: lpa(m.left), right: lpa(m.right), top: lpa(m.top), bottom: lpa(m.bottom) };
    }
    // Rule 3: `border` on every side, then `border_sides`, logical last.
    if ls.has_border() {
        if let Some(w) = env.border_width(ls.border()) {
            s.border = Rect::all(w);
        }
    }
    if ls.has_border_sides() {
        let b = ls.border_sides();
        let set = |has: bool, side: BorderSideView<'_>, edge: &mut f32| {
            if has {
                if let Some(w) = env.border_width(side) {
                    *edge = w;
                }
            }
        };
        set(b.has_top(), b.top(), &mut s.border.top);
        set(b.has_bottom(), b.bottom(), &mut s.border.bottom);
        set(b.has_left(), b.left(), &mut s.border.left);
        set(b.has_right(), b.right(), &mut s.border.right);
        let (start, end) = if rtl {
            (&mut s.border.right, &mut s.border.left)
        } else {
            (&mut s.border.left, &mut s.border.right)
        };
        set(b.has_start(), b.start(), start);
        set(b.has_end(), b.end(), end);
    }
    if ls.has_gap() {
        if let Some(g) = env.len(ls.gap()) {
            let g = length_percentage(g);
            s.gap = Size::new(g, g);
        }
    }
    if ls.has_column_gap() {
        if let Some(g) = env.len(ls.column_gap()) {
            s.gap.width = length_percentage(g);
        }
    }
    if ls.has_row_gap() {
        if let Some(g) = env.len(ls.row_gap()) {
            s.gap.height = length_percentage(g);
        }
    }
    if !inherited.block_flow {
        if let Some(d) = dim(ls.has_flex_basis(), ls.flex_basis()) {
            s.flex_basis = if s.flex_grow > 0.0 && d == Dimension::Length(0.0) {
                Dimension::Percent(0.0)
            } else {
                d
            };
        }
    }

    // Rules 5, 8: alignment, through the shared parsers (P5).
    s.justify_content = aether_style_kv::justify_content_of(ls.justify_content());
    s.align_items = aether_style_kv::align_items_of(ls.align_items());
    s.align_content = aether_style_kv::align_content_of(ls.align_content());
    s.align_self = aether_style_kv::align_self_of(ls.align_self());
    s.justify_items = aether_style_kv::align_items_of(ls.justify_items());
    s.justify_self = aether_style_kv::align_self_of(ls.justify_self());
    // Rule 7: SSR renders `align_self: center` as `.ae-self-center`, which also sets
    // `justify-self: center`.
    if s.align_self == Some(AlignItems::Center) && s.justify_self.is_none() {
        s.justify_self = Some(AlignItems::Center);
    }

    // Rule 10: the authored `overflow` beats the type's.
    if let Some(o) = overflow(ls.overflow()) {
        s.overflow = Size::new(o, o);
    }
    if let Some(o) = overflow(ls.overflow_x()) {
        s.overflow.width = o;
    }
    if let Some(o) = overflow(ls.overflow_y()) {
        s.overflow.height = o;
    }

    // Rule 9: positioning. Unspecified keeps the type's default.
    match ls.position() {
        PositionType::Relative | PositionType::Sticky => s.position = Position::Relative,
        PositionType::Absolute => s.position = Position::Absolute,
        PositionType::Fixed => s.position = Position::Fixed,
        _ => {}
    }
    if ls.has_inset() {
        let i = env.edges(ls.inset(), rtl);
        let lpa = |l: Option<Len>| l.map_or(LengthPercentageAuto::Auto, length_percentage_auto);
        s.inset =
            Rect { left: lpa(i.left), right: lpa(i.right), top: lpa(i.top), bottom: lpa(i.bottom) };
    }
    s
}

#[path = "computed_solve.rs"]
mod computed_solve;
#[cfg(test)]
#[path = "computed_tests.rs"]
mod tests;

pub use computed_solve::*;
