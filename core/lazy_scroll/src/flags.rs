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

//! The `UpbNodeTree::render_flags` bits the planner reads.
//!
//! These mirror `RENDER_FLAG_*` in `core/src/upb_node_tree.rs` (and
//! `UpbTree.kt` / the Swift copy). This crate cannot depend on the core, so
//! the core's `lazy_scroll_host` tests assert that every value here equals the
//! core's.

pub const RENDER_FLAG_STYLE_PADDING: u64 = 1 << 0;
pub const RENDER_FLAG_HAS_SIZE_CONSTRAINTS: u64 = 1 << 11;
pub const RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX: u64 = 1 << 12;
pub const RENDER_FLAG_HAS_BACKGROUND_COLOR: u64 = 1 << 13;
pub const RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT: u64 = 1 << 16;
pub const RENDER_FLAG_HAS_REACTIVE_BINDINGS: u64 = 1 << 23;
pub const RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE: u64 = 1 << 24;
pub const RENDER_FLAG_IS_PLAIN_STATIC_TEXT: u64 = 1 << 25;
pub const RENDER_FLAG_HAS_CONTAINER_LAYOUT: u64 = 1 << 27;
pub const RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY: u64 = 1 << 28;
pub const RENDER_FLAG_MAY_READ_LOCAL_STORE: u64 = 1 << 29;
pub const RENDER_FLAG_HAS_LAYOUT_STYLE: u64 = 1 << 34;
pub const RENDER_FLAG_HAS_CLASS_SELECTORS: u64 = 1 << 36;
pub const RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE: u64 = 1 << 38;
pub const RENDER_FLAG_FLATTENABLE: u64 = 1 << 39;
pub const RENDER_FLAG_MAY_BE_INVALIDATED: u64 = 1 << 40;
pub const RENDER_FLAG_HAS_EXPLICIT_WIDTH: u64 = 1 << 41;
pub const RENDER_FLAG_HAS_EXPLICIT_HEIGHT: u64 = 1 << 42;
pub const RENDER_FLAG_HAS_MIN_MAX_WIDTH: u64 = 1 << 43;
pub const RENDER_FLAG_HAS_MIN_MAX_HEIGHT: u64 = 1 << 44;
pub const RENDER_FLAG_IS_HORIZONTAL_STACK: u64 = 1 << 45;
pub const RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS: u64 = 1 << 46;
pub const RENDER_FLAG_HAS_ALIGN_SELF: u64 = 1 << 47;
pub const RENDER_FLAG_HAS_JUSTIFY_CONTENT: u64 = 1 << 48;
pub const RENDER_FLAG_HAS_GAP: u64 = 1 << 49;
pub const RENDER_FLAG_HAS_FLEX_WRAP: u64 = 1 << 50;
pub const RENDER_FLAG_NODE_TYPE_SHIFT: u32 = 51;
pub const RENDER_FLAG_NODE_TYPE_MASK: u64 = 0x1F;
pub const RENDER_FLAG_IS_FULL_WIDTH: u64 = 1 << 61;
pub const RENDER_FLAG_HAS_ASPECT_RATIO: u64 = 1 << 62;

/// `layout.proto` `NodeType` ordinals the planner distinguishes.
pub const NODE_TYPE_STACK: u32 = 1;
pub const NODE_TYPE_SCROLL_VIEW: u32 = 6;
pub const NODE_TYPE_EACH: u32 = 7;
/// Also the packed code of every `NodeType` >= 33, which do not fit the 5-bit field. The planner
/// never needs their real type: only a plain `STACK` is hoisted or flattened (`APP_BAR` /
/// `DIALOG_ACTIONS` render through their own builders, so their children are never lazy items).
pub const NODE_TYPE_CUSTOM: u32 = 13;

/// The low 40 trait bits that the `*_FLAGS` allow-lists below are checked
/// against (the higher bits are per-axis detail of those traits).
pub const TRAIT_BITS_MASK: u64 = (1 << 40) - 1;

/// Flags a wrapper STACK may carry and still be hoisted: padding,
/// gap/direction/alignment, a full-width size (checked separately) and plain
/// static text content. Everything else -- background, border, radius, shadow,
/// opacity, transform, margin, other sizes, flex, align-self, a11y, actions,
/// gestures, visibility, class selectors, reactive bindings, local scope, a
/// subtree overlay / lifecycle -- keeps the ScrollView eager.
/// `HOISTABLE_WRAPPER_FLAGS` in `LazyScroll.kt`.
pub const HOISTABLE_WRAPPER_FLAGS: u64 = RENDER_FLAG_STYLE_PADDING
    | RENDER_FLAG_HAS_CONTAINER_LAYOUT
    | RENDER_FLAG_HAS_LAYOUT_STYLE
    | RENDER_FLAG_HAS_SIZE_CONSTRAINTS
    | RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX
    | RENDER_FLAG_IS_PLAIN_STATIC_TEXT
    | RENDER_FLAG_MAY_BE_INVALIDATED
    | RENDER_FLAG_FLATTENABLE;

/// Flags a centered column wrapper may carry on top of
/// [`HOISTABLE_WRAPPER_FLAGS`]: its `align-self: center` (which the core
/// reports as position-or-alignment) and the classes it was styled with. The
/// planner checks separately that the alignment is `center` and nothing is
/// positioned (`is_centered_column`).
pub const CENTERED_COLUMN_WRAPPER_FLAGS: u64 =
    HOISTABLE_WRAPPER_FLAGS | RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT | RENDER_FLAG_HAS_CLASS_SELECTORS;

/// Flags an EACH may carry and still be spliced: layout, gap/direction/
/// alignment, a full-width size, plus what a repeater always has (its items
/// binding, dependency scope and visibility). No padding: the EACH is not a
/// lazy item, so there is nowhere to put it. `SPLICEABLE_EACH_FLAGS` in
/// `LazyScroll.kt`.
pub const SPLICEABLE_EACH_FLAGS: u64 = RENDER_FLAG_HAS_CONTAINER_LAYOUT
    | RENDER_FLAG_HAS_LAYOUT_STYLE
    | RENDER_FLAG_HAS_SIZE_CONSTRAINTS
    | RENDER_FLAG_HAS_REACTIVE_BINDINGS
    | RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE
    | RENDER_FLAG_MAY_READ_LOCAL_STORE
    | RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
    | RENDER_FLAG_MAY_BE_INVALIDATED;

/// Flags a nested child STACK inside a hoisted column may carry and still be
/// flattened into the parent's lazy items: [`HOISTABLE_WRAPPER_FLAGS`] without
/// padding or flex/aspect-ratio (wrapper padding applies to the whole
/// ScrollView as content padding, whereas padding on one inner section STACK
/// would only pad that section).
pub const FLATTENABLE_CHILD_STACK_FLAGS: u64 =
    HOISTABLE_WRAPPER_FLAGS & !RENDER_FLAG_STYLE_PADDING & !RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX;

/// Maximum nesting depth of plain vertical child STACKs flattened into lazy
/// items.
pub const MAX_NESTED_STACK_DEPTH: u32 = 8;

/// The `layout.proto` node type encoded in `flags`.
#[inline]
pub fn node_type_of(flags: u64) -> u32 {
    ((flags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK) as u32
}

/// `flags` with `node_type` encoded in the node type bits, packed like
/// `aether_render_flags::packed_node_type`: `CANVAS` (32) as 29, every type >= 33 as
/// [`NODE_TYPE_CUSTOM`].
#[inline]
pub fn with_node_type(flags: u64, node_type: u32) -> u64 {
    let packed = match node_type {
        0..=31 => node_type,
        32 => 29,
        _ => NODE_TYPE_CUSTOM,
    };
    (flags & !(RENDER_FLAG_NODE_TYPE_MASK << RENDER_FLAG_NODE_TYPE_SHIFT))
        | ((u64::from(packed) & RENDER_FLAG_NODE_TYPE_MASK) << RENDER_FLAG_NODE_TYPE_SHIFT)
}
