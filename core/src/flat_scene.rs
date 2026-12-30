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

//! Flat-canvas scene builder: lays out a list item subtree entirely in Rust
//! (`FlatLayoutHost`) and flattens it into a [`FlatSceneSnapshot`].
//!
//! # Layout
//!
//! [`FlatLayoutHost`] implements the solver's [`LayoutHost`] without any host
//! callback:
//!
//! - A container child (`Display::Flex` / `Display::Overlay`) is answered from the [`SolveCache`]
//!   (the same entries and bases the platform-driven path uses) or solved in place through
//!   `computed::container_solve` and `solve_container`, recursing on the Rust stack.
//! - A `TEXT` leaf is measured with FastText (`measure_fast_text_in_solver`,
//!   `baseline_fast_text_in_solver`). Text FastText cannot lay out makes the item fall back
//!   ([`FLAT_REASON_CLIENT_TEXT`]).
//! - `IMAGE` answers its known axes and the Compose placeholder size (100 dp) for unknown ones;
//!   such a solve is not stored in the shared cache, because on the platform path the loaded
//!   image's natural size replaces the placeholder without a tree edit (see
//!   `layout_ffi::tree_sized`). The scene is still cached: the flat host always draws the
//!   placeholder. `SVG` answers 0 for unknown axes (the Compose `Canvas` has no intrinsic size),
//!   determinate `PROGRESS` the Material 3 linear indicator's 240 x 4 dp. A `BUTTON` is the
//!   Material 3 button: its label (one `TEXT` child) measured with FastText inside the 24 x 8 dp
//!   content padding, at least 58 x 40 dp, the label centered; the button lays out at least 48 x 48
//!   dp (the touch target) with the container centered at its own size; any other label
//!   (`text_value`, several or non-text children) falls back.
//! - Hybrid leaves (`VIDEO`, `HTML`, `NATIVE_VIEW`, `CAMERA_VIEW`, `CANVAS`, opaque `CUSTOM`) have
//!   a definite size by classification; the builder records a [`FlatHybridMount`] for each.
//!
//! The solver's host trait is infallible, so a fallback is recorded on the
//! context and checked after `solve_container` returns, as
//! `layout_ffi::BridgeHost` does.
//!
//! # Flatten
//!
//! After layout, the item is walked in paint order (parent, then children in
//! record order). For every laid-out node the builder calls
//! `flat_paint::resolve_node_paint` and emits the node's paint before and after
//! its children; text nodes copy their FastText glyphs into the snapshot and
//! emit `OP_DRAW_GLYPH_RUN`. Hit regions, accessibility nodes and hybrid
//! mounts are collected on the way.
//!
//! # Threading
//!
//! FastText's shaping and per-node layout caches are thread-local (`Rc`), and
//! the glyphs a snapshot draws are read from the calling thread's cache. A
//! snapshot must therefore be built entirely on one thread: [`build_flat_scene`]
//! re-measures every text node at its final width on the calling thread and
//! copies the glyphs before returning. The finished [`FlatSceneSnapshot`] owns
//! all of its data and may be read from any thread. A prefetch thread should be
//! a single dedicated thread so its FastText caches stay warm.

use std::cell::Cell;
use std::sync::Arc;

use aether_layout_solver::host::FFI_MODE_LAYOUT;
use aether_layout_solver::record::{OutputHeader, FLAG_EXCLUDED};
use aether_layout_solver::style::{ComputedLayout, Display, LengthPercentage, TextDirection};
use aether_layout_solver::{
    measure_leaf, solve_container, AvailableSpace, ChildFrame, LayoutHost, LayoutInput, RunMode,
    Size, SizingMode,
};
use layout_rust_proto::NodeType;

use crate::computed::{computed_layout, inherited_for, AdapterEnv, DimensionTokens, SolveChild};
use crate::fast_text::{self, FastTextSolveContext, INTS_PER_POSITIONED_RUN};
use crate::flat_ops::{FlatOpWriter, RectPx};
use crate::flat_paint::{
    active_style_of, active_text_color, own_text_color, resolve_node_paint_headless,
    resolve_node_paint_pressed, ColorTokens, NodePaint, PaintDirection, PaintEnv,
};
use crate::layout_ffi::{
    content_box, item_wrapper_handle, solve_cache_disabled, solve_of, subtree_wrapper_handle,
    FlatSceneKey, LayoutEnv, SolveBase, SolveCache, SolveKey, SCREEN_WRAPPER_HANDLE,
};
use crate::upb_node_tree::{
    NodeHandle, UpbNodeTree, FLAT_COMPOSE, FLAT_FAST_TEXT_BLOCKER_FLAGS, FLAT_REASON_CLIENT_TEXT,
    FLAT_REASON_GESTURE, FLAT_REASON_HYBRID_UNSIZED, FLAT_REASON_TRANSFORM, INVALID_NODE_HANDLE,
    RENDER_FLAG_HAS_A11Y_PROPS, RENDER_FLAG_HAS_ACTIONS, RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE,
    RENDER_FLAG_HAS_LOGGING, RENDER_FLAG_HAS_TAP_OR_NAV,
};

// ---------------------------------------------------------------------------
// Fallback reasons
// ---------------------------------------------------------------------------

/// Scene-build fallback bits. They extend the classifier's `FLAT_REASON_*`
/// bits (0..=13, 31) and never overlap them; text FastText cannot lay out is
/// reported as [`FLAT_REASON_CLIENT_TEXT`].
///
/// The item's subtree is `FLAT_COMPOSE`; its `FLAT_REASON_*` bits are included.
pub const SCENE_FALLBACK_NOT_FLAT: u32 = 1 << 16;
/// The item or a node in it is not laid out by the flat host (a leaf with
/// children, an unknown leaf type, a solver error, bad arguments).
pub const SCENE_FALLBACK_LAYOUT: u32 = 1 << 17;
/// `flat_paint` cannot reproduce a node's paint.
pub const SCENE_FALLBACK_PAINT: u32 = 1 << 18;
/// The item handle or viewport no longer resolves.
pub const SCENE_FALLBACK_STALE: u32 = 1 << 19;
/// An `ICON`'s symbol frame is not registered yet (`flat_icon.rs`). Never recorded as a
/// downgrade: the platform renderer that draws the item meanwhile registers it, and the next
/// bind draws flat.
pub const SCENE_FALLBACK_ICON_METRICS: u32 = 1 << 20;

/// Why a scene could not be built: the OR of the fallback bits, plus the paint
/// resolver's detail when paint was the cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatSceneFallback {
    pub reasons: u32,
    pub detail: &'static str,
}

// ---------------------------------------------------------------------------
// Snapshot
// ---------------------------------------------------------------------------

/// [`FlatHitRegion::flags`]: the node has tap or navigation handlers.
pub const HIT_FLAG_TAP_OR_NAV: i32 = 1 << 0;
/// [`FlatHitRegion::flags`]: the node has `actions`.
pub const HIT_FLAG_ACTIONS: i32 = 1 << 1;
/// [`FlatHitRegion::flags`]: the node has a hover or active style (the host
/// requests an active-style scene on press).
pub const HIT_FLAG_HOVER_OR_ACTIVE: i32 = 1 << 2;
/// [`FlatHitRegion::flags`]: the node has an `onLongPress` action, which the
/// host dispatches on a long press.
pub const HIT_FLAG_LONG_PRESS: i32 = 1 << 3;
/// [`FlatHitRegion::flags`]: the content box of a TEXT node whose styled runs have
/// actions (a region of its own, above the node's). The host hit-tests the runs with
/// [`crate::fast_text::fast_text_hit_test`] at the point relative to the region's top-left
/// (the text origin) and, when no run is hit, continues with the regions below.
pub const HIT_FLAG_RUN_ACTIONS: i32 = 1 << 4;
/// [`FlatHitRegion::flags`]: the node has an `onDoubleTap` action. The host waits the platform
/// double-tap timeout before a single tap on such a region (as Compose's `detectTapGestures`
/// does with `onDoubleTap`) and dispatches `onDoubleTap` on a second tap within it.
pub const HIT_FLAG_DOUBLE_TAP: i32 = 1 << 5;

/// A rect of the item that reacts to touch, in item pixels. Regions are in
/// paint order, so the host scans them back to front.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatHitRegion {
    pub rect: RectPx,
    pub node_handle: NodeHandle,
    pub flags: i32,
}

pub const A11Y_ROLE_NONE: i32 = 0;
pub const A11Y_ROLE_TEXT: i32 = 1;
pub const A11Y_ROLE_BUTTON: i32 = 2;
pub const A11Y_ROLE_IMAGE: i32 = 3;
pub const A11Y_ROLE_HEADING: i32 = 4;
pub const A11Y_ROLE_LINK: i32 = 5;
pub const A11Y_ROLE_PROGRESS: i32 = 6;
pub const A11Y_ROLE_TAB: i32 = 7;
pub const A11Y_ROLE_CHECKBOX: i32 = 8;
pub const A11Y_ROLE_SWITCH: i32 = 9;
pub const A11Y_ROLE_SLIDER: i32 = 10;
pub const A11Y_ROLE_RADIO: i32 = 11;
pub const A11Y_ROLE_COMBOBOX: i32 = 12;

/// [`FlatA11yNode::flags`]: the node is clickable (has tap, navigation or
/// actions).
pub const A11Y_FLAG_CLICKABLE: i32 = 1 << 0;
pub const A11Y_FLAG_DISABLED: i32 = 1 << 1;
pub const A11Y_FLAG_SELECTED: i32 = 1 << 2;
pub const A11Y_FLAG_CHECKED: i32 = 1 << 3;
pub const A11Y_FLAG_EXPANDED: i32 = 1 << 4;
pub const A11Y_FLAG_COLLAPSED: i32 = 1 << 5;
pub const A11Y_FLAG_LIVE_POLITE: i32 = 1 << 6;
pub const A11Y_FLAG_LIVE_ASSERTIVE: i32 = 1 << 7;

/// One virtual accessibility node, in traversal (pre-) order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatA11yNode {
    pub rect: RectPx,
    pub node_handle: NodeHandle,
    /// `A11Y_ROLE_*`.
    pub role: i32,
    /// Index into [`FlatSceneSnapshot::strings`], or -1: the shown text of a
    /// TEXT or BUTTON (a BUTTON's merged children), the alt text of an
    /// IMAGE, else `a11y_label`.
    pub label: i32,
    /// Index into [`FlatSceneSnapshot::strings`] of the test tag
    /// (`test_id`), or -1.
    pub test_tag: i32,
    /// `a11y_heading_level`, 0 when none.
    pub heading_level: i32,
    /// `A11Y_FLAG_*`.
    pub flags: i32,
    /// Index into [`FlatSceneSnapshot::strings`] of the contentDescription
    /// of a TEXT or BUTTON that has both a shown text and an `a11y_label`
    /// (the label), or -1.
    pub description: i32,
}

/// A natively mounted leaf of a `FLAT_HYBRID` item, in item pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatHybridMount {
    pub node_handle: NodeHandle,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A laid-out, visible node with visual-element telemetry
/// (`RENDER_FLAG_HAS_LOGGING`), in pre-order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatLoggedNode {
    pub node_handle: NodeHandle,
    /// Index into [`FlatSceneSnapshot::strings`] of `node.id()`, or -1.
    pub id: i32,
    /// Index into [`FlatSceneSnapshot::strings`] of `tracking_id` (falling
    /// back to `component_props["ve"]`), or -1.
    pub ve: i32,
    /// Index into [`FlatSceneSnapshot::strings`] of `tracking_type`, or -1.
    pub tracking_type: i32,
    /// Index into [`FlatSceneSnapshot::strings`] of `tracking_description`,
    /// or -1.
    pub tracking_description: i32,
}

/// Words per hit region in [`FlatSceneSnapshot::packed_hit_regions`]:
/// `l, t, r, b` (f32 bits), `handle_lo`, `handle_hi`, `flags`.
pub const INTS_PER_HIT_REGION: usize = 7;
/// Words per node in [`FlatSceneSnapshot::packed_a11y_nodes`]: `l, t, r, b`
/// (f32 bits), `handle_lo`, `handle_hi`, `role`, `label`, `test_tag`,
/// `heading_level`, `flags`, `description`.
pub const INTS_PER_A11Y_NODE: usize = 12;
/// Words per mount in [`FlatSceneSnapshot::packed_hybrid_mounts`]:
/// `handle_lo`, `handle_hi`, `x, y, w, h` (f32 bits).
pub const INTS_PER_HYBRID_MOUNT: usize = 6;
/// Words per node in [`FlatSceneSnapshot::packed_logged_nodes`]:
/// `handle_lo`, `handle_hi`, `id`, `ve`, `tracking_type`,
/// `tracking_description`.
pub const INTS_PER_LOGGED_NODE: usize = 6;
/// [`FlatVisibilityNode::mask`]: the node has an `onAppear` action.
pub const FLAT_VISIBILITY_APPEAR: i32 = 1 << 0;
/// [`FlatVisibilityNode::mask`]: the node has an `onDisappear` action.
pub const FLAT_VISIBILITY_DISAPPEAR: i32 = 1 << 1;
/// [`FlatVisibilityNode::mask`]: the node has a visibility trigger (`VISIBILITY_TRIGGERS`: the
/// ratio triggers and the visibility-group ones), so the host tracks its visible ratio.
pub const FLAT_VISIBILITY_RATIO: i32 = 1 << 2;

/// A laid-out, visible node with lifecycle or visibility triggers, in pre-order. The flattened
/// node has no platform node to run them, so the host runs them (STATE_SEMANTICS.md §11):
/// `onAppear` / `onDisappear` when the node enters or leaves the host's scenes, and the
/// visibility triggers from the node's visible ratio, which it measures from `rect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatVisibilityNode {
    pub node_handle: NodeHandle,
    /// The node's border box, in item pixels.
    pub rect: RectPx,
    /// Index into [`FlatSceneSnapshot::strings`] of `node.id()`, or -1. Hosts key a node's
    /// lifecycle by it, as the platform renderers do, so a rebind does not replay `onAppear`.
    pub id: i32,
    /// `FLAT_VISIBILITY_*`.
    pub mask: i32,
}

/// Words per node in [`FlatSceneSnapshot::packed_visibility_nodes`]: `handle_lo`, `handle_hi`,
/// `l, t, r, b` (f32 bits), `id`, `mask`.
pub const INTS_PER_VISIBILITY_NODE: usize = 8;

/// The `FLAT_VISIBILITY_*` bits of a node's triggers (0 for none).
pub(crate) fn visibility_mask(node: layout_rust_proto::UINodeView<'_>) -> i32 {
    let mut mask = 0;
    for a in node.actions() {
        match a.trigger().to_str().unwrap_or("") {
            "onAppear" => mask |= FLAT_VISIBILITY_APPEAR,
            "onDisappear" => mask |= FLAT_VISIBILITY_DISAPPEAR,
            t if aether_common::constants::VISIBILITY_TRIGGERS.contains(&t) => {
                mask |= FLAT_VISIBILITY_RATIO
            }
            _ => {}
        }
    }
    mask
}

/// `flags` without the tap bits a node has only because of lifecycle / visibility triggers.
/// The render-flag pass sets `RENDER_FLAG_HAS_ACTIONS | RENDER_FLAG_HAS_TAP_OR_NAV` for any
/// action, but Compose and SwiftUI install no tap handler (and no button semantics) for a node
/// whose actions are all `onAppear` / `onDisappear` / visibility triggers. Without this, such a
/// node's hit region would swallow taps meant for a clickable ancestor and announce a button.
pub(crate) fn tap_render_flags(node: layout_rust_proto::UINodeView<'_>, flags: u64) -> u64 {
    if flags & RENDER_FLAG_HAS_ACTIONS == 0 {
        return flags;
    }
    let passive = node.actions().into_iter().all(|a| {
        let t = a.trigger().to_str().unwrap_or("");
        t == "onAppear"
            || t == "onDisappear"
            || aether_common::constants::VISIBILITY_TRIGGERS.contains(&t)
    });
    if !passive {
        return flags;
    }
    let mut out = flags & !RENDER_FLAG_HAS_ACTIONS;
    // A link `url` keeps the tap bit (render flags set it for links only).
    if node.url().is_empty() {
        out &= !RENDER_FLAG_HAS_TAP_OR_NAV;
    }
    out
}

/// Words per node in [`FlatSceneSnapshot::packed_node_bounds`]: `handle_lo`,
/// `handle_hi`, `l, t, r, b` (f32 bits, the node's snapped border box in item
/// pixels).
pub const INTS_PER_NODE_BOUNDS: usize = 6;

pub const DIFF_PAINT_OPS: i32 = 1 << 0;
pub const DIFF_GLYPH_RUNS: i32 = 1 << 1;
pub const DIFF_GLYPH_IDS: i32 = 1 << 2;
pub const DIFF_GLYPH_POSITIONS: i32 = 1 << 3;
pub const DIFF_HIT_REGIONS: i32 = 1 << 4;
pub const DIFF_A11Y: i32 = 1 << 5;
pub const DIFF_HYBRID: i32 = 1 << 6;
pub const DIFF_STRINGS: i32 = 1 << 7;
pub const DIFF_LOGGED: i32 = 1 << 8;
pub const DIFF_VISIBILITY: i32 = 1 << 10;

/// Per-node display-list and glyph slice ranges recorded during [`Flattener`]
/// so [`try_patch_flat_scene_in_place`] can patch only changed nodes on copy-on-write edits.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatNodePaintSlot {
    pub handle: NodeHandle,
    pub node_type: NodeType,
    pub rtl: bool,
    pub end: u32,
    pub rect: [f32; 4],
    pub insets: [f32; 4],
    pub border_box: RectPx,
    pub content_box: RectPx,
    pub slot_ptrs: (usize, usize),
    pub coalesced_text_rev: u64,
    pub render_flags: u64,
    pub scope: crate::flat_paint::PaintScope,
    pub before_ops: std::ops::Range<u32>,
    pub text_ops: std::ops::Range<u32>,
    pub after_ops: std::ops::Range<u32>,
    pub glyph_runs: std::ops::Range<u32>,
    pub glyphs: std::ops::Range<u32>,
    pub typo_layout: (i64, i64, i32, u32),
    pub has_span_fg: bool,
    pub a11y_idx: Option<u32>,
    pub hit_idx: Option<u32>,
    /// Number of shaped text lines (`0` for non-text nodes).
    pub text_line_count: u16,
    /// True when FastText truncated the paragraph at `max_lines` or `text-overflow: ellipsis`.
    pub text_truncated: bool,
    /// Unclamped natural single/multi-line text width in pixels (`0` for non-text nodes).
    pub text_natural_width_px: i32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FlatScenePaintMeta {
    pub nodes: Vec<FlatNodePaintSlot>,
    pub has_buttons: bool,
    pub has_hybrids: bool,
    pub has_image_slots: bool,
    pub has_svg_or_image: bool,
}

#[inline]
pub(crate) fn rebind_handle(h: NodeHandle, new_gen: u32) -> NodeHandle {
    if h < 0 {
        h
    } else {
        ((new_gen as i64) << 32) | (h & 0xFFFF_FFFF)
    }
}

/// One list item drawn as a display list. Geometry is in device pixels
/// relative to the item's top-left corner.
#[derive(Debug, Clone, Default)]
pub struct FlatSceneSnapshot {
    pub width_px: i32,
    pub height_px: i32,
    pub tree_generation: u32,
    pub tree_revision: u64,
    /// Packed display list (`flat_ops`).
    pub paint_ops: Vec<i32>,
    /// Glyph runs in FastText's `INTS_PER_POSITIONED_RUN` encoding, with
    /// `start_glyph` indexing [`Self::glyph_ids`] and the base color applied.
    pub glyph_runs: Vec<i32>,
    pub glyph_ids: Vec<i32>,
    /// Interleaved `(x, y)` pixel positions relative to the run's text node;
    /// `OP_DRAW_GLYPH_RUN` carries the node's offset.
    pub glyph_positions: Vec<f32>,
    /// SVG path data, image URLs, accessibility labels, test tags.
    pub strings: Vec<Arc<str>>,
    pub hit_regions: Vec<FlatHitRegion>,
    pub a11y_nodes: Vec<FlatA11yNode>,
    pub hybrid_mounts: Vec<FlatHybridMount>,
    pub logged_nodes: Vec<FlatLoggedNode>,
    pub visibility_nodes: Vec<FlatVisibilityNode>,
    pub paint_meta: Option<Arc<FlatScenePaintMeta>>,
    pub patched_from_ptr: usize,
    pub patched_diff_mask: i32,
    pub patched_strings_mask: i64,
}

impl PartialEq for FlatSceneSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.width_px == other.width_px
            && self.height_px == other.height_px
            && self.tree_generation == other.tree_generation
            && self.tree_revision == other.tree_revision
            && self.paint_ops == other.paint_ops
            && self.glyph_runs == other.glyph_runs
            && self.glyph_ids == other.glyph_ids
            && self.glyph_positions == other.glyph_positions
            && self.strings == other.strings
            && self.hit_regions == other.hit_regions
            && self.a11y_nodes == other.a11y_nodes
            && self.hybrid_mounts == other.hybrid_mounts
            && self.logged_nodes == other.logged_nodes
            && self.visibility_nodes == other.visibility_nodes
    }
}

pub(crate) fn handle_words(h: NodeHandle) -> [i32; 2] {
    [h as i32, (h >> 32) as i32]
}

pub(crate) fn rect_words(r: RectPx) -> [i32; 4] {
    r.map(|v| v.to_bits() as i32)
}

/// Maximum distinct `OP_DRAW_IMAGE_SLOT` URLs collected per prefetch call.
pub(crate) const MAX_PREFETCH_IMAGE_URLS: usize = 64;

/// Returns whether `url` is eligible for lookahead image prefetch (skips empty strings, embedded
/// NULs, `data:` URIs, and scheme-relative `//...` URLs).
pub(crate) fn is_prefetchable_image_url(url: &str) -> bool {
    !url.is_empty()
        && !url.as_bytes().contains(&0)
        && (url.starts_with("https://")
            || url.starts_with("http://")
            || url.starts_with("asset://")
            || (url.starts_with('/') && !url.starts_with("//")))
}

/// Encodes `urls` as a single NUL-separated UTF-8 byte buffer, skipping empty entries and any URL
/// containing an embedded NUL byte.
pub(crate) fn encode_nul_urls(urls: &[Arc<str>]) -> Vec<u8> {
    let mut out = Vec::new();
    for url in urls {
        let bytes = url.as_bytes();
        if bytes.is_empty() || bytes.contains(&0) {
            continue;
        }
        if !out.is_empty() {
            out.push(0);
        }
        out.extend_from_slice(bytes);
    }
    out
}

impl FlatSceneSnapshot {
    /// Appends distinct, prefetchable `OP_DRAW_IMAGE_SLOT` URLs from `self` into `out` in paint
    /// order, stopping once `out.len()` reaches `max_urls`.
    pub fn collect_image_urls(&self, out: &mut Vec<Arc<str>>, max_urls: usize) {
        if out.len() >= max_urls || self.strings.is_empty() {
            return;
        }
        if self.paint_meta.as_ref().is_some_and(|m| !m.has_image_slots) {
            return;
        }
        let ops = &self.paint_ops;
        let mut i = 0;
        while i < ops.len() && out.len() < max_urls {
            let header = ops[i] as u32;
            let words = (header >> 16) as usize;
            if words == 0 || i + words > ops.len() {
                break;
            }
            if (header & 0xFFFF) as u16 == crate::flat_ops::OP_DRAW_IMAGE_SLOT && words > 9 {
                if let Ok(idx) = usize::try_from(ops[i + 9]) {
                    if let Some(url) = self.strings.get(idx) {
                        if is_prefetchable_image_url(url)
                            && !out.iter().any(|existing| &**existing == &**url)
                        {
                            out.push(Arc::clone(url));
                        }
                    }
                }
            }
            i += words;
        }
    }

    /// Clones this snapshot and rebinds its generation and all embedded
    /// [`NodeHandle`]s to `new_gen`.
    pub(crate) fn rebind_generation(&self, new_gen: u32) -> Self {
        if self.tree_generation == new_gen && self.patched_from_ptr == 0 {
            return self.clone();
        }
        let mut paint_ops = self.paint_ops.clone();
        if self.paint_meta.as_ref().is_some_and(|m| m.has_image_slots) {
            let mut pos = 0usize;
            while pos < paint_ops.len() {
                let header = paint_ops[pos] as u32;
                let opcode = (header & 0xFFFF) as u16;
                let words = (header >> 16) as usize;
                if words == 0 || pos + words > paint_ops.len() {
                    break;
                }
                if opcode == crate::flat_ops::OP_DRAW_IMAGE_SLOT && words >= 14 {
                    paint_ops[pos + 13] = new_gen as i32;
                }
                pos += words;
            }
        }
        let paint_meta = self.paint_meta.as_ref().map(|m| {
            let mut cloned = (**m).clone();
            for s in &mut cloned.nodes {
                s.handle = rebind_handle(s.handle, new_gen);
            }
            Arc::new(cloned)
        });
        Self {
            width_px: self.width_px,
            height_px: self.height_px,
            tree_generation: new_gen,
            tree_revision: self.tree_revision,
            paint_ops,
            glyph_runs: self.glyph_runs.clone(),
            glyph_ids: self.glyph_ids.clone(),
            glyph_positions: self.glyph_positions.clone(),
            strings: self.strings.clone(),
            hit_regions: self
                .hit_regions
                .iter()
                .map(|r| FlatHitRegion { node_handle: rebind_handle(r.node_handle, new_gen), ..*r })
                .collect(),
            a11y_nodes: self
                .a11y_nodes
                .iter()
                .map(|n| FlatA11yNode { node_handle: rebind_handle(n.node_handle, new_gen), ..*n })
                .collect(),
            hybrid_mounts: self
                .hybrid_mounts
                .iter()
                .map(|m| FlatHybridMount {
                    node_handle: rebind_handle(m.node_handle, new_gen),
                    ..*m
                })
                .collect(),
            logged_nodes: self
                .logged_nodes
                .iter()
                .map(|n| FlatLoggedNode {
                    node_handle: rebind_handle(n.node_handle, new_gen),
                    ..*n
                })
                .collect(),
            visibility_nodes: self
                .visibility_nodes
                .iter()
                .map(|n| FlatVisibilityNode {
                    node_handle: rebind_handle(n.node_handle, new_gen),
                    ..*n
                })
                .collect(),
            paint_meta,
            patched_from_ptr: 0,
            patched_diff_mask: 0,
            patched_strings_mask: 0,
        }
    }

    /// Number of glyph runs.
    pub fn glyph_run_count(&self) -> usize {
        self.glyph_runs.len() / INTS_PER_POSITIONED_RUN
    }

    /// [`Self::hit_regions`] as [`INTS_PER_HIT_REGION`] words each.
    pub fn packed_hit_regions(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.hit_regions.len() * INTS_PER_HIT_REGION);
        for r in &self.hit_regions {
            out.extend(rect_words(r.rect));
            out.extend(handle_words(r.node_handle));
            out.push(r.flags);
        }
        out
    }

    /// [`Self::a11y_nodes`] as [`INTS_PER_A11Y_NODE`] words each.
    pub fn packed_a11y_nodes(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.a11y_nodes.len() * INTS_PER_A11Y_NODE);
        for n in &self.a11y_nodes {
            out.extend(rect_words(n.rect));
            out.extend(handle_words(n.node_handle));
            out.extend([n.role, n.label, n.test_tag, n.heading_level, n.flags, n.description]);
        }
        out
    }

    /// [`Self::hybrid_mounts`] as [`INTS_PER_HYBRID_MOUNT`] words each.
    pub fn packed_hybrid_mounts(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.hybrid_mounts.len() * INTS_PER_HYBRID_MOUNT);
        for m in &self.hybrid_mounts {
            out.extend(handle_words(m.node_handle));
            out.extend(rect_words([m.x, m.y, m.w, m.h]));
        }
        out
    }

    /// [`Self::logged_nodes`] as [`INTS_PER_LOGGED_NODE`] words each.
    pub fn packed_logged_nodes(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.logged_nodes.len() * INTS_PER_LOGGED_NODE);
        for n in &self.logged_nodes {
            out.extend(handle_words(n.node_handle));
            out.extend([n.id, n.ve, n.tracking_type, n.tracking_description]);
        }
        out
    }

    /// [`Self::visibility_nodes`] as [`INTS_PER_VISIBILITY_NODE`] words each.
    pub fn packed_visibility_nodes(&self) -> Vec<i32> {
        let mut out = Vec::with_capacity(self.visibility_nodes.len() * INTS_PER_VISIBILITY_NODE);
        for n in &self.visibility_nodes {
            out.extend(handle_words(n.node_handle));
            out.extend(rect_words(n.rect));
            out.extend([n.id, n.mask]);
        }
        out
    }

    /// The border box of every node the scene laid out ([`FlatScenePaintMeta::nodes`], in
    /// pre-order) as [`INTS_PER_NODE_BOUNDS`] words each, or nothing without paint metadata.
    ///
    /// Not read on the render path: the layout-bounds conformance tests read it (through
    /// `FLAT_ARRAY_NODE_BOUNDS`) so the nodes a flat canvas draws, which have no native view of
    /// their own, still report their laid-out boxes.
    pub fn packed_node_bounds(&self) -> Vec<i32> {
        let Some(meta) = self.paint_meta.as_deref() else { return Vec::new() };
        let mut out = Vec::with_capacity(meta.nodes.len() * INTS_PER_NODE_BOUNDS);
        for n in &meta.nodes {
            out.extend(handle_words(n.handle));
            out.extend(rect_words(n.border_box));
        }
        out
    }

    /// One line per hit region, for golden tests: `[l,t,r,b] flags id`.
    pub fn describe_hit_regions(&self, tree: &UpbNodeTree) -> String {
        let mut out = String::new();
        for r in &self.hit_regions {
            out.push_str(&format!(
                "hit [{}] flags{} {}\n",
                describe_rect(r.rect),
                r.flags,
                node_id(tree, r.node_handle)
            ));
        }
        out
    }

    /// One line per accessibility node, for golden tests.
    pub fn describe_a11y_nodes(&self, tree: &UpbNodeTree) -> String {
        let s = |i: i32| {
            usize::try_from(i)
                .ok()
                .and_then(|i| self.strings.get(i))
                .map(|x| format!("{:?}", &**x))
                .unwrap_or_else(|| "-".to_string())
        };
        let mut out = String::new();
        for n in &self.a11y_nodes {
            out.push_str(&format!(
                "a11y [{}] role{} label={} desc={} tag={} h{} flags{} {}\n",
                describe_rect(n.rect),
                n.role,
                s(n.label),
                s(n.description),
                s(n.test_tag),
                n.heading_level,
                n.flags,
                node_id(tree, n.node_handle)
            ));
        }
        out
    }
}

pub(crate) fn describe_rect(r: RectPx) -> String {
    r.iter()
        .map(|v| {
            let v = (v * 100.0).round() / 100.0;
            if v == v.trunc() {
                format!("{}", v as i64)
            } else {
                format!("{v}")
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn node_id(tree: &UpbNodeTree, h: NodeHandle) -> String {
    tree.node(h).map(|n| n.id().to_str().unwrap_or("").to_string()).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

/// Size Compose gives an `IMAGE` whose natural size is not known yet (the
/// loading placeholder, `ComponentRegistry.kt` `imageBuilder`).
pub(crate) const IMAGE_PLACEHOLDER_DP: f32 = 100.0;
/// Material 3 `LinearProgressIndicator` default size, used for a determinate
/// `PROGRESS` without an explicit size.
pub(crate) const PROGRESS_DEFAULT_DP: Size<f32> = Size::new(240.0, 4.0);
/// Material 3 `ButtonDefaults.MinWidth` / `MinHeight`.
pub(crate) const BUTTON_MIN_DP: Size<f32> = Size::new(58.0, 40.0);
/// Material 3 `ButtonDefaults.ContentPadding`: horizontal, vertical.
pub(crate) const BUTTON_PADDING_DP: (f32, f32) = (24.0, 8.0);
/// Material 3 minimum touch target. The `Surface` behind `Button` applies
/// `minimumInteractiveComponentSize()`: the button lays out at least 48 x 48 dp
/// and draws its container at the measured size, centered.
pub(crate) const BUTTON_TOUCH_TARGET_DP: f32 = 48.0;

/// How Compose boxes a button (`RenderButtonNode`, FormComponents.kt). The node's CSS padding
/// is the button's content padding, inside its container (Compose never pads the button from
/// outside), so a CSS-padded button adds no padding of its own; otherwise the M3 content padding
/// applies. A typed `size` has no geometry of its own: the theme's `.ae-button-<size>` sizes the
/// button through its style. A CSS-sized button (`height` / `min-height`) has no M3 minimum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ButtonBox {
    /// Padding added inside the container besides the node's own: horizontal, vertical.
    pub(crate) pad: (f32, f32),
    /// The container's minimum size.
    pub(crate) min: Size<f32>,
}

/// The box a button's CSS lays out: its border is the container's stroke (`Button(border =)`),
/// drawn over the container without taking up room, so only the padding insets the content.
pub(crate) fn button_box_style(style: &ComputedLayout) -> ComputedLayout {
    let mut s = style.clone();
    (s.border.left, s.border.top, s.border.right, s.border.bottom) = (0.0, 0.0, 0.0, 0.0);
    s
}

/// The M3 button's laid-out size for its container size `visual`.
pub(crate) fn button_layout_size(visual: Size<f32>) -> Size<f32> {
    Size::new(visual.width.max(BUTTON_TOUCH_TARGET_DP), visual.height.max(BUTTON_TOUCH_TARGET_DP))
}

/// Inset, on one axis, of the button container inside the laid-out box:
/// `(laid - visual) / 2` when the box is the touch-target size the flat
/// measure answered, else 0 (a definite or stretched size reaches the
/// container as exact constraints, so it fills the box). A box stretched to
/// exactly 48 dp cannot be told apart from the touch-target case and is drawn
/// at the container size.
pub(crate) fn touch_target_inset(laid: f32, visual: f32) -> f32 {
    if visual < BUTTON_TOUCH_TARGET_DP && (laid - BUTTON_TOUCH_TARGET_DP).abs() < 0.01 {
        (laid - visual) / 2.0
    } else {
        0.0
    }
}

/// Everything one flat layout reads, and the fallback it records.
pub(crate) struct FlatLayoutCtx<'a> {
    pub(crate) tree: &'a UpbNodeTree,
    pub(crate) env: &'a LayoutEnv,
    pub(crate) tokens: &'a dyn DimensionTokens,
    pub(crate) token_generation: u64,
    /// The cache, when it describes `tree` under `env` (see [`SolveCache::sync`]).
    pub(crate) cache: Option<&'a SolveCache>,
    pub(crate) fallback: Cell<u32>,
    pub(crate) headless: bool,
    pub(crate) image_size_dp: Option<&'a dyn Fn(&str) -> Option<Size<f32>>>,
    /// The tree is borrowed unchanged for the whole pass, so node layouts are memoized across it.
    pub(crate) layout_memo: crate::computed::ComputedLayoutMemo,
}

/// One container solve.
pub(crate) struct Solved {
    pub(crate) header: OutputHeader,
    pub(crate) frames: Vec<ChildFrame>,
    /// Whether every answer the solve (and every solve nested in it) read is
    /// a function of the tree, so it may be stored.
    pub(crate) cacheable: bool,
}

/// A laid-out node, in pre-order. Positions are absolute dp relative to the
/// laid-out root's origin.
#[derive(Debug, Clone)]
pub(crate) struct LaidOut {
    pub(crate) handle: NodeHandle,
    pub(crate) node_type: NodeType,
    /// `[x, y, width, height]` of the border box.
    pub(crate) rect: [f32; 4],
    /// Padding plus border, `[left, top, right, bottom]` dp.
    pub(crate) insets: [f32; 4],
    pub(crate) rtl: bool,
    /// Index one past this node's last descendant.
    pub(crate) end: usize,
}

/// An exact-size layout input, as a host lays out a child at its frame.
pub(crate) fn exact(size: Size<f32>, parent: Size<Option<f32>>) -> LayoutInput {
    let sane = |v: f32| if v.is_finite() && v >= 0.0 { v } else { 0.0 };
    let (w, h) = (sane(size.width), sane(size.height));
    let mut input = LayoutInput::from_ffi(w, w, h, h, FFI_MODE_LAYOUT, f32::NAN, f32::NAN)
        .unwrap_or(LayoutInput {
            run_mode: RunMode::PerformLayout,
            known_dimensions: Size::new(Some(w), Some(h)),
            available_space: Size::new(AvailableSpace::Definite(w), AvailableSpace::Definite(h)),
            parent_size: Size::NONE,
            min_size: Size::new(w, h),
            sizing_mode: SizingMode::InherentSize,
        });
    input.parent_size = parent;
    input
}

/// The input a list host lays an item out with: the list's width, an open
/// height (README.md section 6.3, `computed::item_solve`).
pub fn flat_item_input(width_dp: f32) -> LayoutInput {
    LayoutInput {
        run_mode: RunMode::PerformLayout,
        known_dimensions: Size::new(Some(width_dp), None),
        available_space: Size::new(AvailableSpace::Definite(width_dp), AvailableSpace::MaxContent),
        parent_size: Size::new(Some(width_dp), None),
        min_size: Size::ZERO,
        sizing_mode: SizingMode::InherentSize,
    }
}

/// Padding plus border of `style`, percentages against `cb_width`.
pub(crate) fn insets(style: &ComputedLayout, cb_width: Option<f32>) -> [f32; 4] {
    let lp = |v: LengthPercentage| match v {
        LengthPercentage::Length(v) => v,
        LengthPercentage::Percent(p) => cb_width.map_or(0.0, |w| w * p),
    };
    let (p, b) = (style.padding, style.border);
    [lp(p.left) + b.left, lp(p.top) + b.top, lp(p.right) + b.right, lp(p.bottom) + b.bottom]
}

impl<'a> FlatLayoutCtx<'a> {
    /// The adapter environment for `handle`, sharing this pass's layout memo.
    pub(crate) fn adapter(
        &self,
        handle: NodeHandle,
        input: Option<&LayoutInput>,
    ) -> AdapterEnv<'_> {
        AdapterEnv {
            memo: Some(&self.layout_memo),
            headless_disclosure: self.headless,
            ..self.env.adapter(self.tokens, handle, input)
        }
    }
    pub(crate) fn text_blockers(&self) -> u64 {
        if self.headless {
            0
        } else {
            FLAT_FAST_TEXT_BLOCKER_FLAGS
        }
    }

    pub(crate) fn fail(&self, reason: u32) {
        self.fallback.set(self.fallback.get() | reason);
    }

    pub(crate) fn failed(&self) -> bool {
        self.fallback.get() != 0
    }

    /// The recorded fallback bits, or [`SCENE_FALLBACK_LAYOUT`] when the
    /// solve failed without recording any.
    pub(crate) fn fallback_or_layout(&self) -> u32 {
        match self.fallback.get() {
            0 => SCENE_FALLBACK_LAYOUT,
            bits => bits,
        }
    }

    /// [`ButtonBox`] of button `handle`.
    pub(crate) fn button_box(&self, handle: NodeHandle) -> ButtonBox {
        let ls = self.tree.style(handle);
        let css_padded = ls.is_some_and(|l| l.has_padding());
        let css_sized = ls.is_some_and(|l| l.has_height() || l.has_min_height());
        let min = if css_sized || css_padded { Size::ZERO } else { BUTTON_MIN_DP };
        let pad = if css_padded { (0.0, 0.0) } else { BUTTON_PADDING_DP };
        ButtonBox { pad, min }
    }

    /// The labels of a `BUTTON` laid out flat. Compose puts the button's children in a
    /// centered `Row` inside the M3 content padding. On the platform path only a button whose
    /// only child is a `TEXT` is laid out flat. A headless render also lays out every `TEXT`
    /// child of a button with several (`<button><span>✓</span> Save</button>`) in that row;
    /// other kinds of children are not drawn.
    pub(crate) fn button_labels(&self, handle: NodeHandle) -> Vec<NodeHandle> {
        let count = self.tree.child_count(handle);
        let is_label = |h: NodeHandle| {
            self.tree.node(h).is_some_and(|n| match n.r#type() {
                NodeType::Text => true,
                NodeType::Icon => {
                    self.headless || !is_hybrid_node(self.tree, h, NodeType::Icon, false)
                }
                _ => false,
            })
        };
        if count == 1 || self.headless {
            (0..count).map(|i| self.tree.child(handle, i)).filter(|&h| is_label(h)).collect()
        } else {
            Vec::new()
        }
    }

    /// The space between a button's labels: its column `gap` when it lays its children out
    /// as flex items, else 0 (inline content has no gap).
    pub(crate) fn button_gap(&self, handle: NodeHandle) -> f32 {
        let Some(ls) = self.tree.style(handle) else {
            return 0.0;
        };
        if !matches!(
            ls.display(),
            layout_rust_proto::CssDisplay::Flex | layout_rust_proto::CssDisplay::InlineFlex
        ) {
            return 0.0;
        }
        let Some(node) = self.tree.node(handle) else {
            return 0.0;
        };
        let adapter = self.adapter(handle, None);
        let style = computed_layout(node, inherited_for(self.tree, handle, &adapter), &adapter);
        match style.gap.width {
            LengthPercentage::Length(v) if v.is_finite() && v > 0.0 => v,
            _ => 0.0,
        }
    }

    /// The size of a button's labels laid out in one row for `width`, and each label's
    /// border-box size and insets. `None` after recording a fallback.
    pub(crate) fn measure_button_labels(
        &self,
        labels: &[NodeHandle],
        gap: f32,
        width: AvailableSpace,
        rtl: bool,
    ) -> Option<(Size<f32>, Vec<(Size<f32>, [f32; 4])>)> {
        let mut total = Size::ZERO;
        let mut each = Vec::with_capacity(labels.len());
        for (i, &label) in labels.iter().enumerate() {
            let (size, insets) = self.measure_button_label(label, width, rtl)?;
            total.width += size.width + if i > 0 { gap } else { 0.0 };
            total.height = total.height.max(size.height);
            each.push((size, insets));
        }
        Some((total, each))
    }

    /// Border-box size and insets of button label `label` for `width` (the
    /// space inside the button's horizontal content padding). Like any flat
    /// TEXT leaf, the label's padding, border and size constraints are its
    /// box's and the text is shaped in the content box. `None` after
    /// recording a fallback.
    pub(crate) fn measure_button_label(
        &self,
        label: NodeHandle,
        width: AvailableSpace,
        rtl: bool,
    ) -> Option<(Size<f32>, [f32; 4])> {
        let Some(node) = self.tree.node(label) else {
            self.fail(SCENE_FALLBACK_STALE);
            return None;
        };
        let adapter = self.adapter(label, None);
        let style = computed_layout(node, inherited_for(self.tree, label, &adapter), &adapter);
        let input = LayoutInput {
            run_mode: RunMode::ComputeSize,
            known_dimensions: Size::NONE,
            available_space: Size::new(width, AvailableSpace::MaxContent),
            parent_size: Size::NONE,
            min_size: Size::ZERO,
            sizing_mode: SizingMode::InherentSize,
        };
        if node.r#type() == NodeType::Icon {
            let ls = self.tree.style(label);
            let token = |k: &str| self.tokens.dimension(k);
            let point = crate::flat_icon::icon_point_size_dp(node, ls, &token);
            let name = crate::flat_icon::icon_name(node);
            let weight = crate::flat_icon::icon_weight(ls);
            let icon_size = match crate::flat_icon::icon_content_size_dp(&name, weight, point) {
                Some((w, h)) => Size::new(w, h),
                None if self.headless => Size::new(point, point),
                None => {
                    self.fail(SCENE_FALLBACK_ICON_METRICS);
                    return None;
                }
            };
            let size = measure_leaf(&style, &input, |_| icon_size);
            return Some((size, insets(&style, None)));
        }
        let Some(ft) = self.env.fast_text_ctx else {
            if !self.headless {
                self.fail(FLAT_REASON_CLIENT_TEXT);
            }
            return None;
        };
        let mut ok = true;
        let blockers = self.text_blockers();
        let size = measure_leaf(&style, &input, |q| {
            let measured = fast_text::measure_fast_text_in_solver_with(
                ft,
                self.tree,
                self.tokens,
                label,
                q,
                rtl,
                blockers,
            );
            ok &= measured.is_some();
            measured.unwrap_or(Size::ZERO)
        });
        if !ok && !self.headless {
            self.fail(FLAT_REASON_CLIENT_TEXT);
            return None;
        }
        Some((size, insets(&style, None)))
    }

    /// Records the fallback for a laid-out leaf the flat path cannot draw.
    /// Checked at placement, because the solver does not measure a leaf whose
    /// size is definite.
    pub(crate) fn check_leaf(&self, handle: NodeHandle, node_type: NodeType) {
        if self.headless {
            return;
        }
        let has_children = self.tree.child_count(handle) > 0;
        match node_type {
            // Compose measures and draws a button's label (children or
            // `text_value`) inside it; the flat path paints neither.
            // Only a button whose label is one TEXT child is laid out flat
            // (`Self::button_label`).
            NodeType::Button => {
                let text_label = self
                    .tree
                    .node(handle)
                    .is_some_and(|n| !n.text_value().to_str().unwrap_or("").is_empty());
                if text_label || (has_children && self.button_labels(handle).is_empty()) {
                    self.fail(FLAT_REASON_CLIENT_TEXT);
                }
            }
            // A container the adapter lays out as a leaf (an inline semantic
            // tag): the platform would lay its children out.
            NodeType::Box | NodeType::Stack | NodeType::Each if has_children => {
                self.fail(SCENE_FALLBACK_LAYOUT);
            }
            _ => {}
        }
    }

    /// The cache for solves of `handle`: never for the screen wrapper, whose
    /// adapter reads the input.
    pub(crate) fn cache_for(&self, handle: NodeHandle) -> Option<&'a SolveCache> {
        self.cache.filter(|_| handle != SCREEN_WRAPPER_HANDLE)
    }

    pub(crate) fn base(&self, handle: NodeHandle, input: &LayoutInput) -> Option<Arc<SolveBase>> {
        let build = || solve_of(self.tree, handle, &self.adapter(handle, Some(input)));
        let base = match self.cache_for(handle) {
            Some(c) => c.base(self.tree, self.env, self.token_generation, handle, build),
            None => build().map(|s| Arc::new(SolveBase::new(s))),
        };
        match base {
            Ok(base) => Some(base),
            Err(_) => {
                self.fail(SCENE_FALLBACK_LAYOUT);
                None
            }
        }
    }
}

pub(crate) fn has_percent_padding(style: &ComputedLayout) -> bool {
    matches!(style.padding.left, LengthPercentage::Percent(_))
        || matches!(style.padding.right, LengthPercentage::Percent(_))
        || matches!(style.padding.top, LengthPercentage::Percent(_))
        || matches!(style.padding.bottom, LengthPercentage::Percent(_))
}

pub(crate) fn has_percent_margin(style: &ComputedLayout) -> bool {
    use aether_layout_solver::style::LengthPercentageAuto;
    matches!(style.margin.left, LengthPercentageAuto::Percent(_))
        || matches!(style.margin.right, LengthPercentageAuto::Percent(_))
        || matches!(style.margin.top, LengthPercentageAuto::Percent(_))
        || matches!(style.margin.bottom, LengthPercentageAuto::Percent(_))
}

pub(crate) fn exact_parent(style: &ComputedLayout, parent: Size<Option<f32>>) -> Size<Option<f32>> {
    Size::new(if has_percent_padding(style) { parent.width } else { None }, None)
}

pub(crate) fn can_promote_to_exact(
    solve: &crate::computed::ContainerSolve,
    input: &LayoutInput,
) -> bool {
    use aether_layout_solver::style::{AlignItems, Dimension, FlexAxis, LengthPercentageAuto};
    if input.sizing_mode != SizingMode::InherentSize || input.min_size != Size::ZERO {
        return false;
    }
    let style = &solve.style;
    if style.aspect_ratio.is_some()
        && (input.known_dimensions.width.is_none() || input.known_dimensions.height.is_none())
    {
        return false;
    }
    let width_def = input.known_dimensions.width.is_some()
        || matches!(style.size.width, Dimension::Length(_))
        || (matches!(style.size.width, Dimension::Percent(_)) && input.parent_size.width.is_some());
    let height_def = input.known_dimensions.height.is_some()
        || matches!(style.size.height, Dimension::Length(_))
        || (matches!(style.size.height, Dimension::Percent(_))
            && input.parent_size.height.is_some());

    if solve
        .children
        .iter()
        .any(|c| c.style.display != Display::None && c.style.position.is_out_of_flow())
    {
        return false;
    }

    match style.display {
        Display::Overlay => width_def && height_def,
        Display::Flex => {
            if width_def && height_def {
                return true;
            }
            let row = style.flex_direction == FlexAxis::Row;
            let (main_def, cross_def) =
                if row { (width_def, height_def) } else { (height_def, width_def) };
            let is_pct = |d: Dimension| matches!(d, Dimension::Percent(_));
            let is_lpa_pct =
                |l: LengthPercentageAuto| matches!(l, LengthPercentageAuto::Percent(_));
            if !main_def {
                if row && input.available_space.width == AvailableSpace::MinContent {
                    return false;
                }
                let gap_main = if row { style.gap.width } else { style.gap.height };
                if matches!(gap_main, LengthPercentage::Percent(_)) {
                    return false;
                }
                for c in &solve.children {
                    let cs = &c.style;
                    if cs.display == Display::None {
                        continue;
                    }
                    if cs.flex_grow > 0.0 {
                        return false;
                    }
                    let (sz, mn, mx, ins_s, ins_e) = if row {
                        (
                            cs.size.width,
                            cs.min_size.width,
                            cs.max_size.width,
                            cs.inset.left,
                            cs.inset.right,
                        )
                    } else {
                        (
                            cs.size.height,
                            cs.min_size.height,
                            cs.max_size.height,
                            cs.inset.top,
                            cs.inset.bottom,
                        )
                    };
                    if is_pct(sz)
                        || is_pct(mn)
                        || is_pct(mx)
                        || is_lpa_pct(ins_s)
                        || is_lpa_pct(ins_e)
                    {
                        return false;
                    }
                    if row
                        && (!matches!(sz, Dimension::Length(_))
                            || has_percent_padding(cs)
                            || has_percent_margin(cs))
                    {
                        return false;
                    }
                }
            }
            if !cross_def {
                if style.flex_wrap {
                    return false;
                }
                let gap_cross = if row { style.gap.height } else { style.gap.width };
                if matches!(gap_cross, LengthPercentage::Percent(_)) {
                    return false;
                }
                for c in &solve.children {
                    let cs = &c.style;
                    if cs.display == Display::None {
                        continue;
                    }
                    if cs.aspect_ratio.is_some() {
                        return false;
                    }
                    let (sz, mn, mx, ins_s, ins_e) = if row {
                        (
                            cs.size.height,
                            cs.min_size.height,
                            cs.max_size.height,
                            cs.inset.top,
                            cs.inset.bottom,
                        )
                    } else {
                        (
                            cs.size.width,
                            cs.min_size.width,
                            cs.max_size.width,
                            cs.inset.left,
                            cs.inset.right,
                        )
                    };
                    if is_pct(sz)
                        || is_pct(mn)
                        || is_pct(mx)
                        || is_lpa_pct(ins_s)
                        || is_lpa_pct(ins_e)
                    {
                        return false;
                    }
                    let align = cs.align_self.or(style.align_items).unwrap_or(AlignItems::Stretch);
                    if row {
                        if !matches!(sz, Dimension::Length(_)) && align == AlignItems::Stretch {
                            return false;
                        }
                    } else if !matches!(sz, Dimension::Length(_))
                        || has_percent_padding(cs)
                        || has_percent_margin(cs)
                    {
                        return false;
                    }
                }
            }
            true
        }
        _ => false,
    }
}

impl<'a> FlatLayoutCtx<'a> {
    /// Solves container (or wrapper) `handle` for `input`, from the cache
    /// when it holds the answer. `None` after recording a fallback.
    pub(crate) fn solve(
        &self,
        handle: NodeHandle,
        input: &LayoutInput,
    ) -> Option<(Arc<SolveBase>, Solved)> {
        if self.failed() {
            return None;
        }
        let base = self.base(handle, input)?;
        let layout = input.run_mode == RunMode::PerformLayout;
        let promote = !layout && can_promote_to_exact(&base.solve, input);
        let run_layout = layout || promote;
        let records = if run_layout { base.solve.children.len() } else { 0 };
        let cache = self.cache_for(handle);
        let key = SolveKey::new(handle, &input.to_wire());
        let exact_norm_key = if layout && input.sizing_mode == SizingMode::InherentSize {
            if let (Some(w), Some(h)) =
                (input.known_dimensions.width, input.known_dimensions.height)
            {
                let norm =
                    exact(Size::new(w, h), exact_parent(&base.solve.style, input.parent_size));
                Some(SolveKey::new(handle, &norm.to_wire()))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(c) = cache {
            if let Some((header, frames)) =
                c.cached_solve(self.tree, self.env, self.token_generation, &key)
            {
                if !layout || frames.len() == base.solve.children.len() {
                    let header = OutputHeader { revision: self.tree.revision(), ..header };
                    return Some((base, Solved { header, frames, cacheable: true }));
                }
            }
            if let Some(norm_key) = exact_norm_key {
                if norm_key != key {
                    if let Some((header, frames)) =
                        c.cached_solve(self.tree, self.env, self.token_generation, &norm_key)
                    {
                        if frames.len() == base.solve.children.len() {
                            let header = OutputHeader { revision: self.tree.revision(), ..header };
                            return Some((base, Solved { header, frames, cacheable: true }));
                        }
                    }
                }
            }
        }
        let mut frames = vec![ChildFrame::default(); records];
        let mut host =
            FlatLayoutHost { ctx: self, children: &base.solve.children, cacheable: true };
        let run_input = if promote {
            LayoutInput { run_mode: RunMode::PerformLayout, ..*input }
        } else {
            *input
        };
        let result =
            solve_container(&base.solve.style, &base.styles, &run_input, &mut host, &mut frames);
        let cacheable = host.cacheable;
        if self.failed() {
            return None;
        }
        let Ok(output) = result else {
            self.fail(SCENE_FALLBACK_LAYOUT);
            return None;
        };
        let header = OutputHeader {
            size: output.size,
            revision: self.tree.revision(),
            content_size: content_box(&base.solve.style, output.size, input.parent_size.width),
            first_baseline: output.first_baseline,
        };
        if cacheable {
            if let Some(c) = cache {
                c.store_solve(
                    self.tree,
                    self.env,
                    self.token_generation,
                    key,
                    header,
                    frames.clone(),
                );
                if let Some(norm_key) = exact_norm_key {
                    if norm_key != key {
                        c.store_solve(
                            self.tree,
                            self.env,
                            self.token_generation,
                            norm_key,
                            header,
                            frames.clone(),
                        );
                    }
                } else if promote {
                    let norm =
                        exact(output.size, exact_parent(&base.solve.style, input.parent_size));
                    let norm_key = SolveKey::new(handle, &norm.to_wire());
                    c.store_solve(
                        self.tree,
                        self.env,
                        self.token_generation,
                        norm_key,
                        header,
                        frames.clone(),
                    );
                }
            }
        }
        Some((base, Solved { header, frames, cacheable }))
    }

    pub(crate) fn child_baseline(
        &self,
        c: &SolveChild,
        size: Size<f32>,
        cacheable: &mut bool,
    ) -> Option<f32> {
        if matches!(c.style.display, Display::Flex | Display::Overlay)
            && !(!self.headless
                && self.tree.node(c.handle).is_some_and(|n| is_opaque_leaf(n.r#type())))
        {
            if self.tree.child_count(c.handle) == 0 {
                return None;
            }
            let input = exact(size, Size::NONE);
            let (base, solved) = self.solve(c.handle, &input)?;
            *cacheable &= solved.cacheable;
            if let Some(b) = solved.header.first_baseline {
                return Some(b);
            }
            let (idx, f) =
                solved.frames.iter().enumerate().find(|(_, f)| {
                    f.flags & aether_layout_solver::record::FLAG_BASELINE_SOURCE != 0
                })?;
            let sub = base.solve.children.get(idx)?;
            let b = self
                .child_baseline(sub, Size::new(f.width, f.height), cacheable)
                .unwrap_or(f.height);
            return Some(f.y + b).filter(|v| v.is_finite());
        }
        if self.tree.node(c.handle).map(|n| n.r#type()) != Some(NodeType::Text) {
            return None;
        }
        let ft = self.env.fast_text_ctx?;
        let rtl = c.style.direction == TextDirection::Rtl;
        // `size` is the border box; the text sits in the content box.
        let [l, t, r, b] = insets(&c.style, None);
        let content = Size::new((size.width - l - r).max(0.0), (size.height - t - b).max(0.0));
        fast_text::baseline_fast_text_in_solver_with(
            ft,
            self.tree,
            self.tokens,
            c.handle,
            content,
            rtl,
            self.text_blockers(),
        )
        .map(|baseline| baseline + t)
        .filter(|b| b.is_finite())
    }

    /// Lays out the inside of button `button` at border box `rect`: returns
    /// the touch-target insets of its container (added to the button's
    /// insets, so the container is painted on the content box) and appends
    /// its label, if any, centered in the container's padded box (M3 `Button`
    /// content: a centered `Row`).
    pub(crate) fn place_button(
        &self,
        button: NodeHandle,
        rect: [f32; 4],
        css_insets: [f32; 4],
        rtl: bool,
        out: &mut Vec<LaidOut>,
    ) -> Option<[f32; 4]> {
        let bx = self.button_box(button);
        let (pad_h, pad_v) = bx.pad;
        let [x, y, w, h] = rect;
        let [cl, ct, cr, cb] = css_insets;
        let labels = self.button_labels(button);
        let gap = self.button_gap(button);
        let cw = (w - cl - cr - 2.0 * pad_h).max(0.0);
        let (size, each) =
            self.measure_button_labels(&labels, gap, AvailableSpace::Definite(cw), rtl)?;
        // A row that does not wrap keeps its width and overflows a narrower button both ways,
        // centered as in the web's `inline-flex` button.
        let nowrap = !labels.is_empty()
            && labels.iter().all(|&l| {
                self.tree.node(l).is_some_and(|n| n.r#type() == NodeType::Text)
                    && fast_text::text_is_nowrap(self.tree, l)
            });
        let (lw, lh) = (if nowrap { size.width } else { size.width.min(cw) }, size.height);
        let visual_w = (lw.min(cw) + cl + cr + 2.0 * pad_h).max(bx.min.width);
        let visual_h = (lh + ct + cb + 2.0 * pad_v).max(bx.min.height);
        // The touch-target margin only pads a container the minimum interactive size enlarged.
        // A size the author gave the button (`height: 48`) is the container's own, as
        // `Modifier.height` sizes Compose's `Surface`.
        let ls = self.tree.style(button);
        let css_padded = ls.is_some_and(|l| l.has_padding());
        let author_w = css_padded || ls.is_some_and(|l| l.has_width() || l.has_min_width());
        let author_h = css_padded || ls.is_some_and(|l| l.has_height() || l.has_min_height());
        let dx = if author_w { 0.0 } else { touch_target_inset(w, visual_w) };
        let dy = if author_h { 0.0 } else { touch_target_inset(h, visual_h) };
        // Centered in the container's content area: inside the touch-target margin, the node's
        // padding and border, and the button's own content padding. Each label is centered
        // vertically in the row, as Compose's `Row` centers its children.
        let ch = (h - 2.0 * dy - ct - cb - 2.0 * pad_v).max(0.0);
        let row_start = x + cl + pad_h + (cw - lw) / 2.0;
        let row_end = row_start + lw;
        let mut offset = 0.0;
        for (&label, (label_size, label_insets)) in labels.iter().zip(each) {
            let child_type = self.tree.node(label).map(|n| n.r#type()).unwrap_or(NodeType::Text);
            // A single label narrower than its text is clipped to the row, as before.
            let label_w = if labels.len() == 1 { lw } else { label_size.width };
            let label_x = if rtl { row_end - offset - label_w } else { row_start + offset };
            out.push(LaidOut {
                handle: label,
                node_type: child_type,
                rect: [
                    label_x,
                    y + dy + ct + pad_v + (ch - label_size.height) / 2.0,
                    label_w,
                    label_size.height,
                ],
                insets: label_insets,
                rtl,
                end: out.len() + 1,
            });
            offset += label_w + gap;
        }
        Some([dx, dy, dx, dy])
    }

    /// Lays out `handle` for `input` at `origin` and appends every descendant
    /// to `out` in pre-order. Returns the root solve, `cacheable` covering
    /// every nested solve.
    pub(crate) fn place(
        &self,
        handle: NodeHandle,
        input: &LayoutInput,
        origin: (f32, f32),
        out: &mut Vec<LaidOut>,
    ) -> Option<Solved> {
        let (base, mut solved) = self.solve(handle, input)?;
        let content = solved.header.content_size;
        let parent = Size::new(Some(content.width), Some(content.height));
        for (c, f) in base.solve.children.iter().zip(&solved.frames) {
            if f.flags & FLAG_EXCLUDED != 0 || c.style.display == Display::None {
                continue;
            }
            let Some(node) = self.tree.node(c.handle) else {
                self.fail(SCENE_FALLBACK_STALE);
                return None;
            };
            let (x, y) = (origin.0 + f.x, origin.1 + f.y);
            let index = out.len();
            out.push(LaidOut {
                handle: c.handle,
                node_type: node.r#type(),
                rect: [x, y, f.width, f.height],
                insets: insets(&c.style, Some(content.width)),
                rtl: c.style.direction == TextDirection::Rtl,
                end: 0,
            });
            if matches!(c.style.display, Display::Flex | Display::Overlay)
                && !(!self.headless && is_opaque_leaf(node.r#type()))
                && self.tree.child_count(c.handle) > 0
            {
                let child_input = exact(Size::new(f.width, f.height), parent);
                let child = self.place(c.handle, &child_input, (x, y), out)?;
                solved.cacheable &= child.cacheable;
            } else {
                if !self.headless {
                    self.check_leaf(c.handle, node.r#type());
                    if is_hybrid_node(self.tree, c.handle, node.r#type(), false)
                        && !(f.width > 0.0 && f.height > 0.0)
                    {
                        self.fail(FLAT_REASON_HYBRID_UNSIZED | SCENE_FALLBACK_LAYOUT);
                    }
                    if self.failed() {
                        return None;
                    }
                }
                if node.r#type() == NodeType::Button {
                    let rtl = c.style.direction == TextDirection::Rtl;
                    // The node's padding and border are inside the button's container (Compose
                    // pads the button's content, never the button), so the box the container
                    // is painted on is the border box less only the touch-target margin.
                    let css = insets(&button_box_style(&c.style), Some(content.width));
                    let touch =
                        self.place_button(c.handle, [x, y, f.width, f.height], css, rtl, out)?;
                    out[index].insets = touch;
                }
            }
            out[index].end = out.len();
        }
        Some(solved)
    }
}

/// The solver's [`LayoutHost`] for the flat path: every answer comes from
/// Rust (nested solves, FastText, style), never from a platform callback.
pub struct FlatLayoutHost<'c, 'a> {
    pub(crate) ctx: &'c FlatLayoutCtx<'a>,
    pub(crate) children: &'c [SolveChild],
    pub(crate) cacheable: bool,
}

impl FlatLayoutHost<'_, '_> {
    /// Content size of leaf `c`.
    pub(crate) fn leaf(&mut self, c: &SolveChild, input: &LayoutInput) -> Size<f32> {
        let ctx = self.ctx;
        let Some(node) = ctx.tree.node(c.handle) else {
            ctx.fail(SCENE_FALLBACK_STALE);
            return Size::ZERO;
        };
        let known = input.known_dimensions;
        let both_known = known.width.is_some() && known.height.is_some();
        match node.r#type() {
            NodeType::Text => {
                let Some(ft) = ctx.env.fast_text_ctx else {
                    if !ctx.headless {
                        ctx.fail(FLAT_REASON_CLIENT_TEXT);
                    }
                    return Size::ZERO;
                };
                let rtl = c.style.direction == TextDirection::Rtl;
                // The text is shaped in the content box; padding, border and
                // size constraints are the box's, as for a container.
                let mut ok = true;
                let blockers = ctx.text_blockers();
                let size = measure_leaf(&c.style, input, |q| {
                    let measured = fast_text::measure_fast_text_in_solver_with(
                        ft, ctx.tree, ctx.tokens, c.handle, q, rtl, blockers,
                    );
                    ok &= measured.is_some();
                    measured.unwrap_or(Size::ZERO)
                });
                if !ok && !ctx.headless {
                    ctx.fail(FLAT_REASON_CLIENT_TEXT);
                    return Size::ZERO;
                }
                size
            }
            NodeType::Image => {
                if !both_known {
                    // The natural size replaces the placeholder when the image
                    // loads, without a tree edit.
                    self.cacheable = false;
                }
                if let Some(lookup) = ctx.image_size_dp {
                    let url = node.url().to_str().unwrap_or("");
                    let url = if url.is_empty() {
                        node.media_poster().to_str().unwrap_or("")
                    } else {
                        url
                    };
                    if let Some(nat) = lookup(url).filter(|s| s.width > 0.0 && s.height > 0.0) {
                        let ar = nat.width / nat.height;
                        return match (known.width, known.height) {
                            (Some(w), None) => Size::new(w, w / ar),
                            (None, Some(h)) => Size::new(h * ar, h),
                            _ => nat,
                        };
                    }
                }
                Size::new(IMAGE_PLACEHOLDER_DP, IMAGE_PLACEHOLDER_DP)
            }
            NodeType::Svg => {
                if ctx.headless {
                    Size::new(24.0, 24.0)
                } else {
                    Size::ZERO
                }
            }
            NodeType::Progress => {
                if node.progress_style() == layout_rust_proto::ProgressStyle::Circular {
                    let d = match node.size() {
                        layout_rust_proto::ComponentSize::Xs => 16.0,
                        layout_rust_proto::ComponentSize::Sm => 20.0,
                        layout_rust_proto::ComponentSize::Lg => 36.0,
                        layout_rust_proto::ComponentSize::Xl => 48.0,
                        _ => 28.0,
                    };
                    Size::new(d, d)
                } else {
                    PROGRESS_DEFAULT_DP
                }
            }
            NodeType::Button => {
                // `RenderButtonNode`: the label plus the content padding inside the node's own
                // box (padding, border, CSS size), at least the container's minimum, laid out at
                // least at the touch-target size.
                if !ctx.headless {
                    ctx.check_leaf(c.handle, NodeType::Button);
                    if ctx.failed() {
                        return Size::ZERO;
                    }
                }
                let bx = ctx.button_box(c.handle);
                let (pad_h, pad_v) = bx.pad;
                let rtl = c.style.direction == TextDirection::Rtl;
                let labels = ctx.button_labels(c.handle);
                let gap = ctx.button_gap(c.handle);
                let mut ok = true;
                let size = measure_leaf(&button_box_style(&c.style), input, |q| {
                    let width = match q.known_dimensions.width {
                        Some(w) => AvailableSpace::Definite((w - 2.0 * pad_h).max(0.0)),
                        None => match q.available_space.width {
                            AvailableSpace::Definite(w) => {
                                AvailableSpace::Definite((w - 2.0 * pad_h).max(0.0))
                            }
                            other => other,
                        },
                    };
                    let label = match ctx.measure_button_labels(&labels, gap, width, rtl) {
                        Some((size, _)) => size,
                        None => {
                            ok = false;
                            Size::ZERO
                        }
                    };
                    Size::new(label.width + 2.0 * pad_h, label.height + 2.0 * pad_v)
                });
                if !ok {
                    return Size::ZERO;
                }
                let visual =
                    Size::new(size.width.max(bx.min.width), size.height.max(bx.min.height));
                // A definite size is the container's exact size; only an intrinsic axis grows to
                // the touch target. A CSS-padded button uses its authored padding box directly.
                let css_padded = ctx.tree.style(c.handle).is_some_and(|l| l.has_padding());
                let laid = if css_padded { visual } else { button_layout_size(visual) };
                Size::new(known.width.unwrap_or(laid.width), known.height.unwrap_or(laid.height))
            }
            NodeType::Icon
                if ctx.headless || !is_hybrid_node(ctx.tree, c.handle, NodeType::Icon, false) =>
            {
                // `iconBuilder` / `IconNodeView`: a square of the icon's size, or its SF
                // Symbol's frame (`flat_icon.rs`). Host-sized on the platform path
                // (`layout_ffi::tree_sized`), so an intrinsic answer is not stored either.
                if !both_known {
                    self.cacheable = false;
                }
                let style = ctx.tree.style(c.handle);
                let token = |k: &str| ctx.tokens.dimension(k);
                let point = crate::flat_icon::icon_point_size_dp(node, style, &token);
                let name = crate::flat_icon::icon_name(node);
                let weight = crate::flat_icon::icon_weight(style);
                match crate::flat_icon::icon_content_size_dp(&name, weight, point) {
                    Some((w, h)) => Size::new(w, h),
                    None if ctx.headless => Size::new(point, point),
                    None => {
                        // The symbol's frame is not registered yet: this bind renders through
                        // the platform renderer, which registers it.
                        ctx.fail(SCENE_FALLBACK_ICON_METRICS);
                        Size::ZERO
                    }
                }
            }
            t if is_hybrid(t) || t == NodeType::Icon => {
                // Platform controls with deterministic intrinsic dimensions:
                // bare Checkbox/RadioButton (24x24 dp), bare Switch (52x32 dp), Slider (44 dp
                // height when given a definite width), Picker/DatePicker (48 dp height when
                // given an explicit width), and unstyled single-line Input (`env.platform`:
                // 56 dp on Android/Flutter, 34 pt on iOS, 48 dp fallback). Toggle controls and
                // Slider are `tree_sized` in `layout_ffi.rs`, so their solve remains cacheable.
                let input_h = ctx.env.platform.unstyled_input_height_dp();
                let m3_intrinsic = match t {
                    NodeType::RadioButton => Some((Size::new(24.0, 24.0), true)),
                    NodeType::Checkbox if node.label().is_empty() => {
                        Some((Size::new(24.0, 24.0), true))
                    }
                    NodeType::Switch if node.label().is_empty() => {
                        Some((Size::new(52.0, 32.0), true))
                    }
                    NodeType::Slider => known
                        .width
                        .or(match input.available_space.width {
                            AvailableSpace::Definite(w) => Some(w),
                            _ => None,
                        })
                        .filter(|&w| w > 0.0)
                        .map(|w| (Size::new(w, 44.0), true)),
                    NodeType::Input => {
                        known.width.filter(|&w| w > 0.0).map(|w| (Size::new(w, input_h), false))
                    }
                    NodeType::Picker | NodeType::DatePicker => {
                        known.width.filter(|&w| w > 0.0).map(|w| (Size::new(w, 48.0), false))
                    }
                    _ => None,
                };
                if let Some((size, tree_cacheable)) = m3_intrinsic {
                    if !both_known && !tree_cacheable {
                        self.cacheable = false;
                    }
                    return size;
                }
                if !both_known {
                    self.cacheable = false;
                }
                if ctx.headless {
                    let avail_w = match input.available_space.width {
                        AvailableSpace::Definite(w) => w,
                        _ => 200.0,
                    };
                    match t {
                        NodeType::Checkbox | NodeType::RadioButton => {
                            let label_len =
                                node.label().to_str().unwrap_or("").chars().count() as f32;
                            if label_len > 0.0 {
                                Size::new((24.0 + 8.0 + label_len * 7.5).min(avail_w), 28.0)
                            } else {
                                Size::new(24.0, 24.0)
                            }
                        }
                        NodeType::Switch => {
                            let label_len =
                                node.label().to_str().unwrap_or("").chars().count() as f32;
                            if label_len > 0.0 {
                                Size::new((52.0 + 8.0 + label_len * 7.5).min(avail_w), 32.0)
                            } else {
                                Size::new(52.0, 32.0)
                            }
                        }
                        NodeType::Slider => Size::new(avail_w, 44.0),
                        NodeType::Input => {
                            let lines = node.visible_line_count().max(1) as f32;
                            let h = if node.input_multiline()
                                || node.semantic_tag() == layout_rust_proto::SemanticTag::Textarea
                            {
                                (lines * 20.0 + 16.0).max(input_h)
                            } else {
                                input_h
                            };
                            measure_leaf(&c.style, input, |_| Size::new(avail_w, h))
                        }
                        NodeType::Picker | NodeType::DatePicker => {
                            let label_len = node
                                .text_value()
                                .to_str()
                                .ok()
                                .filter(|s| !s.is_empty())
                                .or_else(|| {
                                    node.input_placeholder().to_str().ok().filter(|s| !s.is_empty())
                                })
                                .map(|s| s.chars().count())
                                .unwrap_or(10) as f32;
                            let intrinsic_w =
                                (label_len * 8.5 + 48.0).clamp(132.0, avail_w.max(132.0));
                            Size::new(intrinsic_w, 40.0)
                        }
                        NodeType::SegmentedControl => Size::new(avail_w, 40.0),
                        NodeType::Canvas => Size::new(300.0, 150.0),
                        _ => Size::ZERO,
                    }
                } else {
                    Size::ZERO
                }
            }
            NodeType::Box | NodeType::Stack | NodeType::Each => {
                if !ctx.headless {
                    ctx.check_leaf(c.handle, node.r#type());
                    if ctx.failed() {
                        return Size::ZERO;
                    }
                }
                let [l, t, r, b] = insets(&c.style, input.parent_size.width);
                if ctx.headless
                    && (node.semantic_tag() == layout_rust_proto::SemanticTag::Meter
                        || node
                            .a11y_role()
                            .to_str()
                            .is_ok_and(|role| role.eq_ignore_ascii_case("meter")))
                {
                    return Size::new(PROGRESS_DEFAULT_DP.width + l + r, 8.0 + t + b);
                }
                Size::new(l + r, t + b)
            }
            _ => {
                if !ctx.headless {
                    ctx.fail(SCENE_FALLBACK_LAYOUT);
                }
                Size::ZERO
            }
        }
    }
}

impl LayoutHost for FlatLayoutHost<'_, '_> {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        let known = input.known_dimensions;
        let echo = |size: Size<f32>| {
            let sane = |v: f32| if v.is_finite() && v >= 0.0 { v } else { 0.0 };
            Size::new(
                known.width.unwrap_or(sane(size.width)),
                known.height.unwrap_or(sane(size.height)),
            )
        };
        if self.ctx.failed() {
            return echo(Size::ZERO);
        }
        let Some(c) = self.children.get(child) else {
            self.ctx.fail(SCENE_FALLBACK_LAYOUT);
            return echo(Size::ZERO);
        };
        // The host lays out a scroll's items, so a scroll is measured as an empty box. One with no
        // height of its own is as tall as those items, so they have to be measured here.
        let has_height = known.height.is_some()
            || c.style.size.height != aether_layout_solver::style::Dimension::Auto;
        if matches!(c.style.display, Display::Flex | Display::Overlay)
            && !(!self.ctx.headless
                && has_height
                && self.ctx.tree.node(c.handle).is_some_and(|n| is_opaque_leaf(n.r#type())))
        {
            if self.ctx.tree.child_count(c.handle) == 0 {
                let size_input =
                    LayoutInput { run_mode: RunMode::ComputeSize, min_size: Size::ZERO, ..*input };
                return echo(measure_leaf(&c.style, &size_input, |_| Size::ZERO));
            }
            // Exactly the query a platform host answers by re-entering the
            // child's solve (`MeasureBridge::measure`).
            let size_input =
                LayoutInput { run_mode: RunMode::ComputeSize, min_size: Size::ZERO, ..*input };
            return match self.ctx.solve(c.handle, &size_input) {
                Some((_, solved)) => {
                    self.cacheable &= solved.cacheable;
                    echo(solved.header.size)
                }
                None => echo(Size::ZERO),
            };
        }
        let size = self.leaf(c, input);
        echo(size)
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        if self.ctx.failed() {
            return None;
        }
        let c = self.children.get(child)?;
        self.ctx.child_baseline(c, size, &mut self.cacheable)
    }

    fn defers_first_baseline(&self) -> bool {
        true
    }
}

/// One node of a [`FlatLayout`]: its border box in dp, relative to the
/// laid-out root's origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedNode {
    pub handle: NodeHandle,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The result of [`flat_layout`].
#[derive(Debug, Clone, PartialEq)]
pub struct FlatLayout {
    /// The root's border-box size.
    pub size: Size<f32>,
    /// Every laid-out descendant of the root, in pre-order.
    pub nodes: Vec<PlacedNode>,
    /// Whether every solve was a function of the tree.
    pub cacheable: bool,
}

/// Lays out `root` (a container handle or a `layout_ffi` wrapper handle) for
/// `input` with [`FlatLayoutHost`], without any host callback. Text is
/// measured with `env.fast_text_ctx`; without one, text falls back. Returns
/// the fallback bits when the subtree cannot be laid out flat.
pub fn flat_layout(
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    token_generation: u64,
    cache: Option<&SolveCache>,
    root: NodeHandle,
    input: &LayoutInput,
) -> Result<FlatLayout, u32> {
    let cache =
        cache.filter(|_| !solve_cache_disabled()).filter(|c| c.sync(tree, env, token_generation));
    let ctx = FlatLayoutCtx {
        tree,
        env,
        tokens,
        token_generation,
        cache,
        fallback: Cell::new(0),
        headless: false,
        image_size_dp: None,
        layout_memo: Default::default(),
    };
    let mut laid = Vec::new();
    let solved = ctx.place(root, input, (0.0, 0.0), &mut laid);
    match solved {
        Some(solved) if !ctx.failed() => Ok(FlatLayout {
            size: solved.header.size,
            nodes: laid
                .iter()
                .map(|n| PlacedNode {
                    handle: n.handle,
                    x: n.rect[0],
                    y: n.rect[1],
                    width: n.rect[2],
                    height: n.rect[3],
                })
                .collect(),
            cacheable: solved.cacheable,
        }),
        _ => Err(ctx.fallback_or_layout()),
    }
}

#[path = "flat_scene_builder.rs"]
mod flat_scene_builder;
#[path = "flat_scene_flattener.rs"]
mod flat_scene_flattener;
#[cfg(test)]
#[path = "flat_scene_tests.rs"]
mod flat_scene_tests;

pub use flat_scene_builder::*;
pub use flat_scene_flattener::*;
