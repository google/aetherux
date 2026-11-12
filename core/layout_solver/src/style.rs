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

//! The solver's input style: one [`ComputedLayout`] per node.
//!
//! This is the *computed* value (CSS Cascade §4.4), not the specified
//! `LayoutStyle` proto. The adapter in the core (`computed.rs`, Phase 2b)
//! builds it from the materialized style (`CoreStyleTable`, plan C19) and
//! has already:
//! - resolved `token_key` lengths through `CoreTokenResolver`, and `vw`/`vh` against the viewport,
//!   to [`Dimension::Length`];
//! - resolved logical `start`/`end` edges to physical `left`/`right`;
//! - parsed `direction` / `justify_content` / `align_items` / `align_self` with the shared
//!   `aether_style_kv::parse_*` helpers (plan P5);
//! - inherited `layout_direction` into [`ComputedLayout::direction`].
//!
//! Only percentages and `auto` survive to the solver, because they depend on
//! sizes the solver computes. `Default` is the CSS initial value of every
//! property, so `ComputedLayout::default()` is an unstyled flex item.

pub use aether_style_kv::{AlignContent, AlignItems, AlignSelf, FlexAxis, JustifyContent};

use crate::geometry::{Rect, Size};

/// `width`, `height`, `min-*`, `max-*`. For `max-*`, [`Dimension::Auto`]
/// means `none`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Dimension {
    #[default]
    Auto,
    /// Absolute length in dp.
    Length(f32),
    /// Fraction of the percentage basis, `0.0..=1.0` (proto `percentage`).
    Percent(f32),
}

/// `padding` and `gap`: no `auto`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthPercentage {
    Length(f32),
    Percent(f32),
}

impl Default for LengthPercentage {
    fn default() -> Self {
        Self::Length(0.0)
    }
}

/// `margin` and `inset`: `auto` is meaningful (plan P2, Flexbox §8.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthPercentageAuto {
    Length(f32),
    Percent(f32),
    Auto,
}

/// Margins default to `0`; insets default to `auto` (see
/// [`ComputedLayout::default`]).
impl Default for LengthPercentageAuto {
    fn default() -> Self {
        Self::Length(0.0)
    }
}

/// How a node participates in layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Display {
    /// Flex container: `STACK`, `ROUTER`, `SCREEN`, `SCROLL` content.
    #[default]
    Flex,
    /// 1×1 grid overlay (`.ae-box`: `grid-template: minmax(0,1fr) /
    /// minmax(0,1fr)`, every child in cell 1/1).
    Overlay,
    /// Host-measured opaque leaf (`TEXT`, `IMAGE`, `INPUT`, lazy scrolls,
    /// third-party views). Only valid for children.
    Leaf,
    /// `display: none` (`.ae-hidden`, `visibleKey`, `display: "none"`). The
    /// child is excluded from layout and gets a zero frame with
    /// [`crate::record::FLAG_EXCLUDED`].
    None,
}

/// `position`. `sticky` and `relative` are in flow and map to
/// [`Position::Relative`] (sticky offsets are a scroll-time host concern).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Position {
    /// `static` / unspecified. The node is not a containing block for
    /// absolute descendants. Every Aether layout primitive is `relative`
    /// (README.md §7 rule 9), so only leaves are `Static` in practice.
    #[default]
    Static,
    Relative,
    Absolute,
    /// Containing block is the viewport. The core adapter hoists these to
    /// the Screen's solve (README.md §7 rule 9a); within one container the
    /// solver places them like `Absolute`.
    Fixed,
}

impl Position {
    pub const fn is_out_of_flow(self) -> bool {
        matches!(self, Self::Absolute | Self::Fixed)
    }
}

/// Per-axis `overflow`. Only distinguishes what layout needs: whether the
/// automatic minimum size applies (Flexbox §4.5 applies it only to items that
/// are not scroll containers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overflow {
    #[default]
    Visible,
    /// `hidden`, `clip`, `scroll`, `auto`: automatic minimum size is 0.
    Clip,
}

/// `box-sizing`: which box `size` / `min_size` / `max_size` and
/// `aspect_ratio` measure. The framework base sheet sets `border-box` on every
/// element; an author may set `content-box`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoxSizing {
    #[default]
    BorderBox,
    ContentBox,
}

/// Inline base direction of the content (`LayoutStyle.layout_direction`,
/// inherited). Flips row main-start and overlay inline-start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDirection {
    #[default]
    Ltr,
    Rtl,
}

/// Computed layout properties for one node. See the module docs for what the
/// adapter has already resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedLayout {
    pub display: Display,
    pub position: Position,
    /// `top`/`right`/`bottom`/`left` offsets for positioned nodes.
    pub inset: Rect<LengthPercentageAuto>,

    /// Preferred size, of the box `box_sizing` names.
    pub size: Size<Dimension>,
    pub min_size: Size<Dimension>,
    /// `Auto` means `none`.
    pub max_size: Size<Dimension>,
    /// `width / height`. `None` when unset or `<= 0`.
    pub aspect_ratio: Option<f32>,
    pub box_sizing: BoxSizing,

    pub margin: Rect<LengthPercentageAuto>,
    pub padding: Rect<LengthPercentage>,
    /// Resolved border widths in dp (`border` / `border_sides`).
    pub border: Rect<f32>,

    // Container properties (ignored on leaves).
    pub flex_direction: FlexAxis,
    /// `row-reverse` / `column-reverse`: the main-start and main-end edges of
    /// `flex_direction` are swapped (Flexbox §5.1).
    pub flex_reverse: bool,
    pub flex_wrap: bool,
    /// `wrap-reverse` (only meaningful with `flex_wrap`): cross-start and
    /// cross-end are swapped, so lines stack from the cross-end (§5.2).
    pub flex_wrap_reverse: bool,
    /// `None` is `normal`, which behaves as `flex-start` in flex layout and as
    /// `start` in overlay layout.
    pub justify_content: Option<JustifyContent>,
    /// `None` is `normal`, which behaves as `stretch`.
    pub align_items: Option<AlignItems>,
    /// Multi-line flex cross-axis line distribution (`align-content`). `None`
    /// is `normal`, which behaves as `stretch`.
    pub align_content: Option<AlignContent>,
    /// Overlay only: grid `justify-items` (inline axis). `None` is `normal`
    /// (`stretch`). From `LayoutStyle.justify_items` (P7).
    pub justify_items: Option<AlignItems>,
    /// `width` = `column-gap` (between items on a row line), `height` =
    /// `row-gap`. `gap` sets both; `row_gap` and `column_gap` override their
    /// respective axis.
    pub gap: Size<LengthPercentage>,

    // Item properties.
    pub flex_grow: f32,
    /// Defaults to `1.0` (Flexbox §7.2, plan C5).
    pub flex_shrink: f32,
    /// Initial main size of a flex item (`flex-basis`). `Auto` defers to
    /// `size` (or `0%` when `flex_grow > 0`).
    pub flex_basis: Dimension,
    /// `None` is `auto` (use the container's `align_items`).
    pub align_self: Option<AlignSelf>,
    /// Overlay only: grid `justify-self`. `None` is `auto`. From
    /// `LayoutStyle.justify_self` (P7).
    pub justify_self: Option<AlignSelf>,

    pub overflow: Size<Overflow>,
    pub direction: TextDirection,
    /// `SCROLL` nodes and lazy/subcompose children. Their content contribution
    /// is 0 (`.ae-scroll` sets `min-*: 0`), so the solver never asks the host
    /// for their intrinsics (plan §4.4 rule 3, C15).
    pub is_scroll_container: bool,
}

impl Default for ComputedLayout {
    fn default() -> Self {
        Self {
            display: Display::Flex,
            position: Position::Static,
            inset: Rect::all(LengthPercentageAuto::Auto),
            size: Size::new(Dimension::Auto, Dimension::Auto),
            min_size: Size::new(Dimension::Auto, Dimension::Auto),
            max_size: Size::new(Dimension::Auto, Dimension::Auto),
            aspect_ratio: None,
            box_sizing: BoxSizing::BorderBox,
            margin: Rect::all(LengthPercentageAuto::Length(0.0)),
            padding: Rect::all(LengthPercentage::Length(0.0)),
            border: Rect::ZERO,
            flex_direction: FlexAxis::Row,
            flex_reverse: false,
            flex_wrap: false,
            flex_wrap_reverse: false,
            justify_content: None,
            align_items: None,
            align_content: None,
            justify_items: None,
            gap: Size::new(LengthPercentage::Length(0.0), LengthPercentage::Length(0.0)),
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Dimension::Auto,
            align_self: None,
            justify_self: None,
            overflow: Size::new(Overflow::Visible, Overflow::Visible),
            direction: TextDirection::Ltr,
            is_scroll_container: false,
        }
    }
}

impl ComputedLayout {
    /// Whether the node is laid out by its parent's flex/overlay algorithm
    /// (not `display: none`, not absolutely or fixed positioned).
    pub fn is_in_flow(&self) -> bool {
        self.display != Display::None && !self.position.is_out_of_flow()
    }

    /// Whether the node is a containing block for absolutely positioned
    /// children (CSS2 §10.1): any `position` other than `static`.
    pub fn is_positioned(&self) -> bool {
        self.position != Position::Static
    }
}
