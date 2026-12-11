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

//! Flat-canvas subtree classification, upward bit folding, and layout diagnostics.

use super::*;

// --- Flat-canvas subtree classification ---
//
// Every slot carries a flat mode for its whole subtree (the node, its declared/spliced child
// run, and everything below it; style variants never contribute to their owner). A host that
// virtualizes a list asks for the mode of each item's handle and draws `FLAT_PURE` items as one
// display list, `FLAT_HYBRID` items as a display list plus at most `FLAT_MAX_HYBRID_LEAVES`
// natively mounted leaves, and falls back to Compose / SwiftUI for `FLAT_COMPOSE` items.
//
// Modes are ordered: the subtree mode is the maximum of the node-local mode and every child's
// subtree mode, after which more than `FLAT_MAX_HYBRID_LEAVES` hybrid leaves in one subtree
// force `FLAT_COMPOSE`. Reasons are the OR of the node-local reasons and every child's subtree
// reasons, so a host can log why an item fell back without walking it.
//
// Stored next to the slot table (`UpbNodeTree::slot_flat`) rather than in `NodeSlot`: every
// `render_flags`, `typo_lo` and `typo_hi` bit is already assigned, and growing `NodeSlot` past
// 56 bytes would make every `with_edits` slot-table copy larger.

/// Drawn entirely from a Rust-built display list.
pub const FLAT_PURE: u8 = 0;
/// Display list plus 1..=`FLAT_MAX_HYBRID_LEAVES` native leaves of definite size.
pub const FLAT_HYBRID: u8 = 1;
/// Rendered by the Compose / SwiftUI node renderer.
pub const FLAT_COMPOSE: u8 = 2;
/// Most hybrid leaves a `FLAT_HYBRID` subtree may contain.
pub const FLAT_MAX_HYBRID_LEAVES: u8 = 4;

/// Unsized `INPUT`, `CHECKBOX`, `RADIO_BUTTON`, `SLIDER`, `SWITCH`, `PICKER`, `DATE_PICKER`, or a
/// `details` disclosure (`SEMANTIC_TAG_DETAILS`): controls with focus or local interaction state
/// that cannot mount as a definite-size `FLAT_HYBRID` leaf.
pub const FLAT_REASON_NODE_TYPE_INPUT_CONTROL: u32 = 1 << 0;
/// A nested `SCROLL_VIEW` that is horizontal or lacks an explicit width or height. Such a
/// scroll view is never flat; its items are classified on their own handles. A sized vertical
/// one is an opaque hybrid leaf instead ([`flat_scroll_view_is_sized_leaf`]).
pub const FLAT_REASON_NODE_TYPE_SCROLL: u32 = 1 << 1;
/// `DIALOG` / `DRAWER`, a dialog / drawer visibility key, or `position: fixed`.
pub const FLAT_REASON_OVERLAY: u32 = 1 << 2;
/// Retired: `onAppear` / `onDisappear` and the visibility triggers run on the flat path
/// (`FlatSceneSnapshot::visibility_nodes`). Kept so the bit is never reused.
pub const FLAT_REASON_LIFECYCLE: u32 = 1 << 3;
/// `RENDER_FLAG_HAS_ANIMATION` or `RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION` (keyframe animation,
/// `transition_duration_ms`, shared-element tag), an indeterminate `PROGRESS`, or an animated
/// `SVG` (`SvgElement.animate`).
pub const FLAT_REASON_ANIMATION: u32 = 1 << 4;
/// A `gesture`, `draggable`, `inert`, `image_zoomable`, or an `onDoubleTap` action. An
/// `onLongPress` action is not a blocker (the flat host dispatches it from the hit region).
/// Logging also sets `RENDER_FLAG_HAS_GESTURES_OR_DRAG`, but is reported only as
/// `FLAT_REASON_LOGGING`.
pub const FLAT_REASON_GESTURE: u32 = 1 << 5;
/// `STYLE_MASK_TRANSFORM`.
pub const FLAT_REASON_TRANSFORM: u32 = 1 << 6;
/// `RENDER_FLAG_HAS_LOGGING` (tracking id or logging props), until flat items log impressions.
pub const FLAT_REASON_LOGGING: u32 = 1 << 7;
/// A hybrid leaf without a definite size (explicit width and height, or an aspect ratio with
/// one explicit dimension).
pub const FLAT_REASON_HYBRID_UNSIZED: u32 = 1 << 8;
/// More than `FLAT_MAX_HYBRID_LEAVES` hybrid leaves in one subtree.
pub const FLAT_REASON_HYBRID_TOO_MANY: u32 = 1 << 9;
/// A `NodeType` value this classifier does not know.
pub const FLAT_REASON_UNKNOWN_TYPE: u32 = 1 << 10;
/// Text the flat shaper cannot draw. The core sets it on a `TEXT` leaf that fails
/// [`fast_text_statically_eligible`] with [`FLAT_FAST_TEXT_BLOCKER_FLAGS`]; clients and the
/// flat builder also report it when FastText returns no layout at measure time (for example a
/// missing font or token), or on Android below API 31.
pub const FLAT_REASON_CLIENT_TEXT: u32 = 1 << 11;
/// `SCREEN`, `ROUTER`, `ROUTE`, `LAZY_VIEW`, an unspliced `SUB_LAYOUT_REF`, `SUSPENSE`,
/// `ERROR_BOUNDARY`, or `FALLBACK`; or a built-in that renders through its platform builder:
/// `APP_BAR`, `DIALOG_ACTIONS`, a meter (`SEMANTIC_TAG_METER` or role "meter").
pub const FLAT_REASON_NODE_TYPE_STRUCTURAL: u32 = 1 << 12;
/// A `BOX` / `STACK` / `EACH` whose authored `display` does not solve as `Display::Flex` or
/// `Display::Overlay` (for example `inline`, `table`, or `grid` on a non-`BOX`), or a `BOX` with
/// children whose semantic tag lays it out as a host leaf (for example `SPAN` or `LI`).
pub const FLAT_REASON_UNSOLVABLE_DISPLAY: u32 = 1 << 13;
/// Set in the value returned by [`UpbNodeTree::subtree_flat_reasons`] (never stored as a
/// node-local reason) when the subtree would have been `FLAT_HYBRID` but was downgraded to
/// `FLAT_COMPOSE` by the hybrid rule (`FLAT_REASON_HYBRID_UNSIZED` or
/// `FLAT_REASON_HYBRID_TOO_MANY`).
pub const FLAT_REASON_DOWNGRADED: u32 = 1 << 31;

/// Mode bits of [`SlotFlatClass::local`] and [`SlotFlatClass::subtree`].
pub(crate) const FLAT_MODE_MASK: u8 = 0b11;
/// "Downgraded from hybrid" bit of [`SlotFlatClass::local`] and [`SlotFlatClass::subtree`].
pub(crate) const FLAT_DOWNGRADED_BIT: u8 = 1 << 2;
/// "Is a hybrid leaf" bit of [`SlotFlatClass::local`].
pub(crate) const FLAT_HYBRID_LEAF_BIT: u8 = 1 << 3;
/// "Children are not folded" bit of [`SlotFlatClass::local`]: an opaque hybrid leaf (a sized
/// vertical `SCROLL_VIEW`) whose children the host renders through their own flat or Compose
/// decision, so they neither block nor count toward the leaf's subtree.
pub(crate) const FLAT_OPAQUE_LEAF_BIT: u8 = 1 << 4;

/// Whether a `SCROLL_VIEW` with `render_flags` mounts as an opaque `FLAT_HYBRID` leaf, which its
/// parent lays out as a fixed box without measuring its content: a vertical one with an explicit
/// width and height, or a horizontal shelf with an explicit height (its width is the row's, or
/// explicit). A shelf without an explicit height keeps `FLAT_REASON_NODE_TYPE_SCROLL`: its height
/// is its tallest item's, which needs an unshrunk row measurement the flat solver does not do.
#[inline]
pub fn flat_scroll_view_is_sized_leaf(render_flags: u64) -> bool {
    const SIZED: u64 = RENDER_FLAG_HAS_EXPLICIT_WIDTH | RENDER_FLAG_HAS_EXPLICIT_HEIGHT;
    if render_flags & RENDER_FLAG_IS_HORIZONTAL_STACK != 0 {
        return render_flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT != 0;
    }
    render_flags & SIZED == SIZED
}

/// Flat-canvas classification of one slot, parallel to `UpbNodeTree::slots`. 12 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SlotFlatClass {
    /// Node-local `FLAT_REASON_*` bits.
    pub(crate) local_reasons: u32,
    /// OR of `local_reasons` and every live child's `subtree_reasons`.
    pub(crate) subtree_reasons: u32,
    /// Node-local mode (`FLAT_MODE_MASK`), `FLAT_DOWNGRADED_BIT`, `FLAT_HYBRID_LEAF_BIT`.
    pub(crate) local: u8,
    /// Subtree mode (`FLAT_MODE_MASK`) and `FLAT_DOWNGRADED_BIT`.
    pub(crate) subtree: u8,
    /// Hybrid leaves in the subtree, saturating at `u8::MAX`.
    pub(crate) hybrid_leaves: u8,
}

impl SlotFlatClass {
    /// A subtree consisting of just this node.
    pub(crate) fn leaf(local_reasons: u32, local: u8) -> Self {
        SlotFlatClass {
            local_reasons,
            subtree_reasons: local_reasons,
            local,
            subtree: local & (FLAT_MODE_MASK | FLAT_DOWNGRADED_BIT),
            hybrid_leaves: u8::from(local & FLAT_HYBRID_LEAF_BIT != 0),
        }
    }
}

/// Whether `custom_type` has a registered flat painter.
///
/// Hook for the flat painter registry: until it exists every `CUSTOM` is an opaque hybrid leaf.
#[inline]
pub(crate) fn custom_type_has_flat_painter(_custom_type: &str) -> bool {
    false
}

/// Whether `node`'s authored `display` keeps a `BOX` / `STACK` / `EACH` a solver container
/// (`Display::Flex` or `Display::Overlay`); mirrors `display_override` / `kind_of` in
/// `computed.rs`. `none` and `contents` are fine: the solver excludes or flattens the node.
pub(crate) fn flat_container_display_solvable(
    node: UINodeView<'_>,
    style: Option<layout_proto::LayoutStyleView<'_>>,
    node_type: i32,
) -> bool {
    let Some(ls) = style.filter(|_| !node.hidden()) else {
        return true;
    };
    use layout_proto::CssDisplay as D;
    match ls.display() {
        D::Unspecified
        | D::None
        | D::Contents
        | D::Flex
        | D::InlineFlex
        | D::Block
        | D::FlowRoot => true,
        // NODE_TYPE_BOX = 0: `grid` keeps the 1x1 overlay grid.
        D::Grid | D::InlineGrid => node_type == 0,
        _ => false,
    }
}

/// Render flags that keep a `TEXT` leaf off FastText when the Rust solver measures it for the
/// Compose path: Compose wraps such a node in box-model modifiers (padding, border, explicit
/// size constraints), an aspect ratio, visibility checks, hover/active styles, or locale and
/// direction overrides, and the in-solver answer must equal the host's.
pub const SOLVER_FAST_TEXT_BLOCKER_FLAGS: u64 = STYLE_MASK_PADDING
    | STYLE_MASK_BORDER
    | STYLE_MASK_BORDER_SIDES
    | RENDER_FLAG_HAS_SIZE_CONSTRAINTS
    | RENDER_FLAG_HAS_ASPECT_RATIO
    | RENDER_FLAG_HAS_SEMANTICS_EXTRAS
    | RENDER_FLAG_IS_VOID_ELEMENT
    | RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
    | RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE;

/// [`SOLVER_FAST_TEXT_BLOCKER_FLAGS`] for the flat builder, which shapes the text in its content
/// box and answers the solver with the border box itself: padding, border and size constraints
/// are box concerns there, not text ones. Hover and active styles only change paint on Compose
/// (background, opacity, border, radius, text color; AetherHost.kt `activeBgColor` and
/// the `interaction*` values), which the flat host draws from its pressed re-snapshot; hover is
/// not tracked by the flat host.
pub const FLAT_FAST_TEXT_BLOCKER_FLAGS: u64 = SOLVER_FAST_TEXT_BLOCKER_FLAGS
    & !(STYLE_MASK_PADDING
        | STYLE_MASK_BORDER
        | STYLE_MASK_BORDER_SIDES
        | RENDER_FLAG_HAS_SIZE_CONSTRAINTS
        | RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
        | RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE);

/// Whether a node with `render_flags` and `typo_hi` passes FastText's static checks: a `TEXT`
/// leaf with none of `blockers`, no class-expression typography, no justified alignment
/// (FastText hands `TextAlign.Justify` to the platform) and no named font family (one the host's
/// font resolver may draw; FastText only has the generic faces). Font, token and content checks
/// happen at measure time and are not covered.
pub fn fast_text_statically_eligible(render_flags: u64, typo_hi: u64, blockers: u64) -> bool {
    let node_type = (render_flags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK;
    let align = (typo_hi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK;
    let family = (typo_hi >> TYPO_HI_FONT_FAMILY_SHIFT) & TYPO_HI_FONT_FAMILY_MASK;
    render_flags != 0
        && node_type == 2
        && render_flags & blockers == 0
        && typo_hi & TYPO_FLAG_HAS_CLASS_EXPR == 0
        && align != 6
        && family != u64::from(aether_render_flags::TYPO_FONT_FAMILY_NAMED)
}

/// Whether the packed span flags ask for something FastText does not draw yet: an inline
/// attachment or a variable font axis it cannot map onto its face. Rounded backgrounds,
/// non-solid lines and `wght` / `ital` / `slnt` axes are FastText's (milestone 2, M2-F).
#[inline]
pub fn packed_span_needs_platform_text(style_flags: u32) -> bool {
    style_flags
        & (PACKED_TEXT_SPAN_FLAG_ATTACHMENT
            | PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE
            | PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING
            | PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY)
        != 0
}

/// Whether `variations` include an axis FastText cannot map onto its face (anything but
/// `wght`, `ital` and `slnt`; see [`PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE`]).
pub(crate) fn variations_beyond_face<'a>(
    mut variations: impl Iterator<Item = layout_proto::FontVariationView<'a>>,
) -> bool {
    variations.any(|v| !matches!(v.tag().to_str().unwrap_or(""), "wght" | "ital" | "slnt"))
}

/// Whether `run` sets a non-zero finite `letter_spacing` (zero tracking is the default).
pub(crate) fn run_has_letter_spacing(run: layout_proto::StyledRunView<'_>) -> bool {
    run.has_letter_spacing() && run.letter_spacing().is_finite() && run.letter_spacing() != 0.0
}

/// Whether a truncation-indicator run needs the platform text path. FastText reads a node run's
/// `letter_spacing` by run ref ([`node_run_needs_platform_text`]), not an indicator run's.
pub(crate) fn run_needs_platform_text(run: layout_proto::StyledRunView<'_>) -> bool {
    run_has_letter_spacing(run) || node_run_needs_platform_text(run)
}

/// Whether one of the node's own `styled_runs` needs the platform text path: an inline
/// attachment, a variable axis beyond the face, or a named font family. Its `letter_spacing` is
/// FastText's (`span_letter_spacings_sp`).
pub(crate) fn node_run_needs_platform_text(run: layout_proto::StyledRunView<'_>) -> bool {
    if run.has_attachment()
        || variations_beyond_face(run.font_variations().iter())
        || !run.font_family().is_empty()
    {
        return true;
    }
    if run.style() != 0 {
        if let Ok(table) = crate::token_resolver::GLOBAL_STYLE_TABLE.read() {
            if let Some(ls) = table.materialize(run.style(), 0) {
                let ls_view = ls.as_view();
                if ls_view.has_text_style()
                    && variations_beyond_face(ls_view.text_style().font_variations().iter())
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether a `TEXT` node uses rich-text features (milestone 2) that FastText does not shape or
/// draw: an inline attachment or a variable font axis beyond `wght` / `ital` / `slnt` on the
/// node, on `styled_runs`, or on `truncation_indicator.styled_runs` (where a run's
/// `letter_spacing` also does; a node run's is FastText's). Truncation modes, custom
/// truncation indicators, auto-size, decoration styles, rounded run backgrounds, run actions and
/// `wght` / `ital` / `slnt` axes are shaped and drawn by FastText.
pub fn text_node_needs_platform_text(
    node: UINodeView<'_>,
    style: Option<layout_proto::LayoutStyleView<'_>>,
) -> bool {
    if let Some(ts) = style.filter(|ls| ls.has_text_style()).map(|ls| ls.text_style()) {
        if variations_beyond_face(ts.font_variations().iter())
            || i32::from(ts.truncation()) == 5
            || ts.has_fade_width()
            || ts.has_fade_offset()
        {
            return true;
        }
    }
    if node.styled_runs().iter().any(node_run_needs_platform_text) {
        return true;
    }
    node.has_truncation_indicator()
        && node.truncation_indicator().styled_runs().iter().any(run_needs_platform_text)
}

/// Whether `ts` cuts a line-clamped text without an ellipsis: `text-overflow: clip` with
/// `max_lines` set and no `truncation` (`TEXT_TRUNCATION_UNSPECIFIED` follows `text_overflow`).
/// FastText cuts such a text at its last wrapped line (`TRUNCATION_CLIP`), as the platforms do.
pub fn text_overflow_clips(ts: layout_proto::TextStyleView<'_>) -> bool {
    ts.text_overflow() == layout_proto::CssTextOverflow::Clip
        && ts.max_lines() > 0
        && i32::from(ts.truncation()) == 0
}

/// Whether `style`'s `transform` needs the platform renderers: a skew or a `transform-origin`
/// other than the box centre (the flat canvas draws scale, rotation and translation about it).
fn transform_needs_platform(style: Option<layout_proto::LayoutStyleView<'_>>) -> bool {
    let Some(ls) = style.filter(|ls| ls.has_transform()) else {
        return false;
    };
    let t = ls.transform();
    t.skew_x_deg() != 0.0
        || t.skew_y_deg() != 0.0
        || !crate::flat_paint::transform_origin_is_center(
            ls.transform_origin().to_str().unwrap_or(""),
        )
}

/// Node-local flat classification of one live node.
///
/// `render_flags` and `typo_hi` are the slot's precomputed words; `spliced` is whether a
/// sub-layout is attached under this node. Several render flags are deliberately decomposed
/// rather than used as-is, because they mix causes that block flat drawing with causes that do
/// not: `RENDER_FLAG_HAS_INTERNAL_LIFECYCLE` is also set by `url` / `media_src` (an image
/// loaded through the host image loader is flat), and `RENDER_FLAG_HAS_GESTURES_OR_DRAG` is also
/// set by logging.
pub(crate) fn classify_flat_local(
    node: UINodeView<'_>,
    style: Option<layout_proto::LayoutStyleView<'_>>,
    render_flags: u64,
    typo_hi: u64,
    spliced: bool,
) -> SlotFlatClass {
    let node_type = i32::from(node.r#type());
    let mut reasons = 0u32;
    let mut hybrid = false;
    // A hybrid leaf whose children the host renders itself: they are not
    // folded into this node's subtree classification.
    let mut opaque = false;
    let intrinsic_hybrid_size = match node_type {
        // Bare M3 Checkbox (24x24), RadioButton (24x24), and Switch (52x32) have fixed
        // 2D intrinsic dimensions even without authored width/height. When Checkbox or
        // Switch carries an inline `label`, Compose wraps it in a Row with a Text child,
        // which requires an explicit size unless measured on the host.
        24 => true,
        23 | 26 => node.label().is_empty(),
        // Unstyled single-line Input (`env.platform`: 56dp Android / 34pt iOS / 48dp fallback),
        // Slider (height 44dp), and Picker/DatePicker (height 48dp) have a fixed intrinsic
        // height once given an explicit width. Labeled, multiline, or CSS box-decorated inputs
        // without an explicit height are measured on the host.
        5 => {
            const OWN_INPUT_BOX_FLAGS: u64 = RENDER_FLAG_HAS_BACKGROUND_COLOR
                | STYLE_MASK_BORDER
                | STYLE_MASK_BORDER_SIDES
                | STYLE_MASK_PADDING;
            (render_flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0
                && node.label().is_empty()
                && !node.input_multiline()
                && node.semantic_tag() != layout_proto::SemanticTag::Textarea
                && (render_flags & OWN_INPUT_BOX_FLAGS) == 0
        }
        25 | 27 | 28 => (render_flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0,
        _ => false,
    };
    let definite_hybrid_size = intrinsic_hybrid_size
        || (render_flags & (RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_ASPECT_RATIO) != 0);
    // A scroll transition (STATE_SEMANTICS.md §13) repaints the node every scrolled frame from
    // its position in the scroll view's viewport.
    if node.has_scroll_transition() {
        reasons |= FLAT_REASON_ANIMATION;
    }
    match node_type {
        // BOX, STACK, EACH.
        0 | 1 | 7 => {
            if !flat_container_display_solvable(node, style, node_type)
                || (node_type == 0
                    && box_tag_lays_out_as_leaf(node.semantic_tag())
                    && !crate::computed::has_container_display(node, style)
                    && !node.children().is_empty())
            {
                reasons |= FLAT_REASON_UNSOLVABLE_DISPLAY;
            }
            // A collapsing header's container (STATE_SEMANTICS.md §13) draws a platform app bar
            // that changes height with its scroll view's scroll.
            if node.has_collapsing_header() {
                reasons |= FLAT_REASON_ANIMATION;
            }
        }
        // TEXT: the flat builder shapes it with FastText. Run actions are flat: the scene gets a
        // `HIT_FLAG_RUN_ACTIONS` region and the host hit-tests the runs (`fast_text_hit_test`).
        2 => {
            if !fast_text_statically_eligible(render_flags, typo_hi, FLAT_FAST_TEXT_BLOCKER_FLAGS)
                || text_node_needs_platform_text(node, style)
            {
                reasons |= FLAT_REASON_CLIENT_TEXT;
            }
        }
        // BUTTON, IMAGE.
        3 | 4 => {}
        // SVG: a declarative `<animate>` makes it time-varying.
        20 => {
            if node.has_svg_element() && node.svg_element().animate() {
                reasons |= FLAT_REASON_ANIMATION;
            }
        }
        // PROGRESS: `progress_value` is absent when indeterminate. An indeterminate one with a
        // definite size mounts the native spinner as a hybrid leaf; unsized, it animates its own
        // layout and stays on the platform path.
        30 => {
            if !node.has_progress_value() {
                if definite_hybrid_size {
                    hybrid = true;
                } else {
                    reasons |= FLAT_REASON_ANIMATION;
                }
            }
        }
        // CUSTOM.
        13 => {
            if !custom_type_has_flat_painter(node.custom_type().to_str().unwrap_or("")) {
                hybrid = true;
            }
        }
        // ICON: drawn on the flat canvas (`OP_DRAW_ICON_SLOT`, `flat_icon.rs`) unless its name is
        // bound to state or its font size is a percentage, which keep the hybrid leaf.
        34 => hybrid = crate::flat_icon::icon_stays_hybrid(node, style),
        // AUDIO, SEGMENTED_CONTROL: host-rendered leaves, like CUSTOM.
        33 | 35 => hybrid = true,
        // VIDEO, HTML, NATIVE_VIEW, CAMERA_VIEW, CANVAS.
        19 | 21 | 22 | 31 | 32 => hybrid = true,
        // INPUT, CHECKBOX, RADIO_BUTTON, SLIDER, SWITCH, PICKER, DATE_PICKER:
        // when given a definite size (explicit height, aspect ratio, or M3 intrinsic
        // size), mount as a native `FLAT_HYBRID` leaf; otherwise fall back to `FLAT_COMPOSE`.
        5 | 23..=28 => {
            if definite_hybrid_size && node.semantic_tag() != layout_proto::SemanticTag::Details {
                hybrid = true;
            } else {
                reasons |= FLAT_REASON_NODE_TYPE_INPUT_CONTROL;
            }
        }
        // SCROLL_VIEW: a vertical one with an explicit width and height is an
        // opaque hybrid leaf (the host mounts a native list at its rect, whose
        // items are classified on their own handles); any other stays
        // `FLAT_COMPOSE`.
        6 => {
            if flat_scroll_view_is_sized_leaf(render_flags) {
                hybrid = true;
                opaque = true;
            } else {
                reasons |= FLAT_REASON_NODE_TYPE_SCROLL;
            }
        }
        // DIALOG, DRAWER.
        11 | 12 => reasons |= FLAT_REASON_OVERLAY,
        // SUB_LAYOUT_REF: once spliced it is an ordinary container of the spliced root.
        14 => {
            if !spliced {
                reasons |= FLAT_REASON_NODE_TYPE_STRUCTURAL;
            }
        }
        // SCREEN, ROUTER, ROUTE, LAZY_VIEW, SUSPENSE, ERROR_BOUNDARY, FALLBACK, and APP_BAR /
        // DIALOG_ACTIONS, which render through their platform builders (primary-action slot,
        // primary-last button order), never as a flat STACK.
        8 | 9 | 10 | 15 | 16 | 17 | 18 | 36 | 37 => reasons |= FLAT_REASON_NODE_TYPE_STRUCTURAL,
        _ => reasons |= FLAT_REASON_UNKNOWN_TYPE,
    }

    // SEMANTIC_TAG_DETAILS: a disclosure widget with its own open state.
    if node.semantic_tag() == layout_proto::SemanticTag::Details {
        reasons |= FLAT_REASON_NODE_TYPE_INPUT_CONTROL;
    }
    // A meter (`<meter>` or role "meter") draws through the platforms' gauge builder.
    if node.semantic_tag() == layout_proto::SemanticTag::Meter
        || node.a11y_role().to_str().is_ok_and(|r| r.eq_ignore_ascii_case("meter"))
    {
        reasons |= FLAT_REASON_NODE_TYPE_STRUCTURAL;
    }

    // Overlays: POSITION_TYPE_FIXED = 3, visibility keys (DIALOG / DRAWER are typed above). Unlike
    // `node_has_own_overlay_or_lifecycle`, a closed state-key-gated overlay still blocks: it
    // can open inside the item.
    if style.is_some_and(|ls| i32::from(ls.position()) == 3) {
        reasons |= FLAT_REASON_OVERLAY;
    }
    let dialog_key = node.dialog_visible_key();
    let drawer_key = node.drawer_visible_key();
    if !dialog_key.is_empty() || !drawer_key.is_empty() {
        reasons |= FLAT_REASON_OVERLAY;
    }

    for action in node.actions() {
        match action.trigger().to_str().unwrap_or("") {
            // `onAppear` / `onDisappear` and the visibility triggers are not blockers: the scene
            // records the node (`FlatSceneSnapshot::visibility_nodes`) and the host runs them.
            // `onLongPress` is not a blocker: the flat host posts it from the
            // scene's `HIT_FLAG_LONG_PRESS` hit region.
            // `onDoubleTap` is not a blocker either: the scene flags the node's hit region
            // `HIT_FLAG_DOUBLE_TAP` and the host recognizes the second tap.
            "onDragStart" | "onDragEnd" | "onSwipe" | "onDrop" | "onDragEnter" | "onDragOver"
            | "onDragLeave" => reasons |= FLAT_REASON_GESTURE,
            // A transition's completion (§17.5) is observed on the client's own animated
            // node, which a flattened row does not have.
            aether_common::constants::TRIGGER_TRANSITION_COMPLETE
            | aether_common::constants::TRIGGER_TRANSITION_END => reasons |= FLAT_REASON_ANIMATION,
            _ => {}
        }
    }

    if render_flags & (RENDER_FLAG_HAS_ANIMATION | RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION) != 0 {
        reasons |= FLAT_REASON_ANIMATION;
    }
    // `inert` is not a blocker: the flat scene gives an inert subtree no hit regions and no
    // accessibility nodes (a hybrid leaf inside one falls back at build time).
    if node.has_gesture() || node.draggable() || node.image_zoomable() {
        reasons |= FLAT_REASON_GESTURE;
    }
    // A static scale / rotation / translation draws on the canvas (`OP_PUSH_TRANSFORM_2D`); a
    // skew, a custom origin, or a transformed hybrid leaf (whose native view would not turn)
    // keeps the platform path. An interactive transformed subtree falls back at build time.
    if render_flags & STYLE_MASK_TRANSFORM != 0 && (hybrid || transform_needs_platform(style)) {
        reasons |= FLAT_REASON_TRANSFORM;
    }
    // `RENDER_FLAG_HAS_LOGGING` is handled by the flat host via
    // `FlatSceneSnapshot::logged_nodes`, not a COMPOSE blocker.

    let mut local = 0u8;
    if hybrid {
        local |= FLAT_HYBRID_LEAF_BIT;
        if opaque {
            local |= FLAT_OPAQUE_LEAF_BIT;
        }
        // In a vertical list item (definite width, indefinite height), a
        // hybrid leaf gets a definite size when it has an explicit height
        // (with explicit or stretched width) or an aspect ratio (with explicit
        // or stretched width/height). `FlatLayoutCtx::place` checks that the
        // solved frame has positive width and height (`f.width > 0 && f.height > 0`).
        if !definite_hybrid_size {
            reasons |= FLAT_REASON_HYBRID_UNSIZED;
            local |= FLAT_DOWNGRADED_BIT;
        }
    }
    local |= if reasons != 0 {
        FLAT_COMPOSE
    } else if hybrid {
        FLAT_HYBRID
    } else {
        FLAT_PURE
    };
    SlotFlatClass::leaf(reasons, local)
}

impl UpbNodeTree {
    /// Folds `RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE` and the flat-canvas subtree
    /// classification (`slot_flat`) bottom-up and computes `RENDER_FLAG_FLATTENABLE` and
    /// `SlotTextExtras` over `slots[start..]`.
    ///
    /// Every slot is appended after its parent (breadth-first in `index_from`, and edits
    /// append whole blocks after the node they hang off), so a child's index is always
    /// greater than its parent's and one reverse sweep sees every child's final bit before
    /// its parent. Only the child run is folded: style variants do not contribute to their
    /// owner. Parents *outside* the range are the caller's job (`refresh_ancestors`).
    pub(crate) fn aggregate_range(&mut self, start: usize) {
        for index in (start..self.slots.len()).rev() {
            self.fold_subtree_bits(index);
        }
        for index in start..self.slots.len() {
            self.mark_flattenable_or_text(index);
        }
    }

    /// The bottom-up half of [`Self::aggregate_range`] for one slot, whose children are final.
    pub(crate) fn fold_subtree_bits(&mut self, index: usize) {
        let slot = self.slots[index];
        if slot.raw.is_null() || self.children_len(index) == 0 {
            return;
        }
        self.refold_flat(index);
        if self.child_run_has_subtree_bit(index) {
            self.slots[index].render_flags |=
                RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE | RENDER_FLAG_MAY_BE_INVALIDATED;
        }
        if self.child_run_has_absolute_child(index) {
            self.slots[index].render_flags |= RENDER_FLAG_HAS_ABSOLUTE_CHILD;
        }
    }

    /// The top-down half of [`Self::aggregate_range`] for one slot.
    pub(crate) fn mark_flattenable_or_text(&mut self, index: usize) {
        let flags = self.slots[index].render_flags;
        let node_type = (flags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK;
        if node_type == 1 && self.compute_flattenable_bit(index) != 0 {
            self.slots[index].render_flags |=
                RENDER_FLAG_FLATTENABLE | RENDER_FLAG_MAY_BE_INVALIDATED;
            let mut parent = self.slots[index].parent;
            while parent >= 0 {
                let p_idx = parent as usize;
                self.slots[p_idx].render_flags |= RENDER_FLAG_MAY_BE_INVALIDATED;
                if (self.slots[p_idx].render_flags & RENDER_FLAG_FLATTENABLE) == 0 {
                    break;
                }
                parent = self.slots[p_idx].parent;
            }
        } else if node_type == 2 || (node_type == 0 && (flags & RENDER_FLAG_HAS_A11Y_PROPS) != 0) {
            self.refresh_slot_text_extras(index);
        }
    }

    /// Whether `slots[index]` is a pure-layout `NODE_TYPE_STACK` (`1`) that can be flattened into
    /// its parent `NODE_TYPE_BOX` (`0`), `NODE_TYPE_STACK` (`1`), or `NODE_TYPE_SCROLL_VIEW` (`5`)
    /// (`RENDER_FLAG_FLATTENABLE`).
    pub(crate) fn compute_flattenable_bit(&self, index: usize) -> u64 {
        self.flattenable_bit_ignoring(index, 0)
    }

    /// [`Self::compute_flattenable_bit`] as if the child Stack's `ignored_child_flags` were unset.
    /// Only used to measure what relaxing the child-side rules would buy; the renderer never sees
    /// a bit computed with a non-zero mask.
    pub(crate) fn flattenable_bit_ignoring(&self, index: usize, ignored_child_flags: u64) -> u64 {
        let mut slot = self.slots[index];
        if slot.raw.is_null() || slot.parent < 0 {
            return 0;
        }
        slot.render_flags &= !ignored_child_flags;
        const ALLOWED_STACK_FLAGS: u64 = RENDER_FLAG_HAS_LAYOUT_STYLE
            | RENDER_FLAG_HAS_CONTAINER_LAYOUT
            | RENDER_FLAG_HAS_SIZE_CONSTRAINTS
            | RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE
            | RENDER_FLAG_FLATTENABLE
            | RENDER_FLAG_MAY_BE_INVALIDATED;
        const LEGACY_FLAGS_MASK: u64 = (1u64 << 40) - 1;
        if ((slot.render_flags & LEGACY_FLAGS_MASK) & !ALLOWED_STACK_FLAGS) != 0 {
            return 0;
        }
        const NON_FULL_WIDTH_SIZE_FLAGS: u64 = RENDER_FLAG_HAS_EXPLICIT_HEIGHT
            | RENDER_FLAG_HAS_MIN_MAX_WIDTH
            | RENDER_FLAG_HAS_MIN_MAX_HEIGHT
            | RENDER_FLAG_HAS_ASPECT_RATIO;
        if (slot.render_flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
            && ((slot.render_flags & RENDER_FLAG_IS_FULL_WIDTH) == 0
                || (slot.render_flags & NON_FULL_WIDTH_SIZE_FLAGS) != 0)
        {
            return 0;
        }
        let parent_slot = self.slots[slot.parent as usize];
        if parent_slot.raw.is_null()
            || self.children_len(slot.parent as usize) != 1
            || self.nth_child_index(slot.parent as usize, 0) != Some(index)
        {
            return 0;
        }
        // SAFETY: both `slot` and `parent_slot` are live slots backed by arenas held by `self`.
        let child = unsafe { node_view(slot.raw) };
        if child.r#type() != layout_proto::NodeType::Stack
            || child.has_repeater()
            || !child.shared_element_tag().is_empty()
            || !child.node_title().is_empty()
            || !child.language_tag().is_empty()
            || child.image_width() != 0
        {
            return 0;
        }
        if let Some(ls) = self.style_at(index) {
            if ls.flex_wrap() || ls.flex_reverse() || i32::from(ls.layout_direction()) != 0 {
                return 0;
            }
        }
        let parent = unsafe { node_view(parent_slot.raw) };
        let parent_style = self.style_at(slot.parent as usize);
        if parent.has_repeater()
            || parent.semantic_tag() == layout_proto::SemanticTag::Li
            || parent.a11y_role().to_str().unwrap_or("") == "listitem"
        {
            return 0;
        }
        // A Box/Stack parent with a definite main-axis size would hand the fused child free space
        // that the auto-height child never has in CSS (child `justify_content`, a row's
        // cross-axis stretch, or grandchild `flex-grow` would then lay out differently).
        // ScrollView parents are unbounded on the main axis, so this never applies to them.
        if matches!(parent.r#type(), layout_proto::NodeType::Box | layout_proto::NodeType::Stack) {
            const DEFINITE_HEIGHT_FLAGS: u64 = RENDER_FLAG_HAS_EXPLICIT_HEIGHT
                | RENDER_FLAG_HAS_MIN_MAX_HEIGHT
                | RENDER_FLAG_HAS_ASPECT_RATIO;
            if (parent_slot.render_flags & DEFINITE_HEIGHT_FLAGS) != 0
                || parent_style.is_some_and(|pls| pls.flex_grow() > 0.0)
            {
                return 0;
            }
        }
        match parent.r#type() {
            layout_proto::NodeType::Box => {
                if let Some(pls) = parent_style {
                    let align = pls.align_items().css();
                    let justify_items = pls.justify_items().css();
                    if (!align.is_empty() && !align.eq_ignore_ascii_case("stretch"))
                        || (!justify_items.is_empty()
                            && !justify_items.eq_ignore_ascii_case("stretch"))
                        || !pls.justify_content().is_unset()
                        || !pls.display().is_unset()
                    {
                        return 0;
                    }
                }
            }
            layout_proto::NodeType::Stack => {
                if let Some(pls) = parent_style {
                    let dir = pls.direction().css();
                    let align = pls.align_items().css();
                    let justify = pls.justify_content().css();
                    if pls.flex_wrap()
                        || pls.flex_reverse()
                        || i32::from(pls.layout_direction()) != 0
                        || (!dir.is_empty()
                            && !dir.eq_ignore_ascii_case("vertical")
                            && !dir.eq_ignore_ascii_case("column"))
                        || (!align.is_empty() && !align.eq_ignore_ascii_case("stretch"))
                        || (!justify.is_empty()
                            && !justify.eq_ignore_ascii_case("flex-start")
                            && !justify.eq_ignore_ascii_case("start"))
                    {
                        return 0;
                    }
                }
            }
            layout_proto::NodeType::ScrollView => {
                let p_horiz = parent_style
                    .is_some_and(|pls| pls.direction().css().eq_ignore_ascii_case("horizontal"));
                if p_horiz
                    || (slot.render_flags
                        & (RENDER_FLAG_IS_HORIZONTAL_STACK | RENDER_FLAG_HAS_FLEX_WRAP))
                        != 0
                {
                    return 0;
                }
            }
            _ => return 0,
        }
        RENDER_FLAG_FLATTENABLE
    }

    /// Whether `handle` is a Stack that is *not* flattened only because it carries its own
    /// padding, margin, or flex (never aspect ratio): the population a "merge the child's box
    /// model into the parent" extension of flattening would additionally fuse. Diagnostic only
    /// (benchmark structure counts); O(1), no allocation.
    pub fn flatten_blocked_by_child_box_model(&self, handle: NodeHandle) -> bool {
        let Some(index) = self.index_of(handle) else {
            return false;
        };
        let flags = self.slots[index].render_flags;
        (flags & (RENDER_FLAG_FLATTENABLE | RENDER_FLAG_HAS_ASPECT_RATIO)) == 0
            && (flags & FLATTEN_CHILD_BOX_MODEL_FLAGS) != 0
            && self.flattenable_bit_ignoring(index, FLATTEN_CHILD_BOX_MODEL_FLAGS) != 0
    }

    /// Recomputes `RENDER_FLAG_FLATTENABLE` on `index` (and on `index`'s sole child, if any).
    /// Returns `true` if `index` itself had or now has `RENDER_FLAG_FLATTENABLE`.
    pub(crate) fn refresh_flattenable(&mut self, index: usize, was_flattenable: bool) -> bool {
        let bit = self.compute_flattenable_bit(index);
        self.slots[index].render_flags =
            (self.slots[index].render_flags & !RENDER_FLAG_FLATTENABLE) | bit;
        if bit != 0 {
            self.slots[index].render_flags |= RENDER_FLAG_MAY_BE_INVALIDATED;
            let mut parent = self.slots[index].parent;
            while parent >= 0 {
                let p_idx = parent as usize;
                self.slots[p_idx].render_flags |= RENDER_FLAG_MAY_BE_INVALIDATED;
                if (self.slots[p_idx].render_flags & RENDER_FLAG_FLATTENABLE) == 0 {
                    break;
                }
                parent = self.slots[p_idx].parent;
            }
        }
        if let Some(child_idx) =
            (self.children_len(index) == 1).then(|| self.nth_child_index(index, 0)).flatten()
        {
            let child_bit = self.compute_flattenable_bit(child_idx);
            self.slots[child_idx].render_flags =
                (self.slots[child_idx].render_flags & !RENDER_FLAG_FLATTENABLE) | child_bit;
            if child_bit != 0 {
                self.slots[child_idx].render_flags |= RENDER_FLAG_MAY_BE_INVALIDATED;
                let mut parent = index as i32;
                while parent >= 0 {
                    let p_idx = parent as usize;
                    self.slots[p_idx].render_flags |= RENDER_FLAG_MAY_BE_INVALIDATED;
                    if (self.slots[p_idx].render_flags & RENDER_FLAG_FLATTENABLE) == 0 {
                        break;
                    }
                    parent = self.slots[p_idx].parent;
                }
            }
        }
        was_flattenable || bit != 0
    }

    /// Whether any live slot in `slot`'s child run carries the subtree bit.
    pub(crate) fn child_run_has_subtree_bit(&self, index: usize) -> bool {
        self.child_slots(index).any(|c| {
            let child = self.slots[c];
            !child.raw.is_null()
                && child.render_flags & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE != 0
        })
    }

    /// Whether any live slot in `slot`'s child run has `layout_style.position` set to
    /// `POSITION_TYPE_ABSOLUTE` (`2`) or `POSITION_TYPE_FIXED` (`3`).
    pub(crate) fn child_run_has_absolute_child(&self, index: usize) -> bool {
        self.child_slots(index).any(|c| {
            let child = self.slots[c];
            if child.raw.is_null()
                || (child.render_flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) == 0
            {
                return false;
            }
            self.style_at(c).is_some_and(|ls| matches!(i32::from(ls.position()), 2 | 3))
        })
    }

    /// Recomputes `RENDER_FLAG_HAS_ABSOLUTE_CHILD` on `index` (from its current child run) and on
    /// `index`'s parent (in case `index`'s own `position` changed under `ReplaceNode`), pushing the
    /// parent onto `flipped` if its bit changed.
    pub(crate) fn refresh_has_absolute_child(&mut self, index: usize, flipped: &mut Vec<usize>) {
        let slot = self.slots[index];
        if !slot.raw.is_null() {
            let own_bit =
                if self.children_len(index) > 0 && self.child_run_has_absolute_child(index) {
                    RENDER_FLAG_HAS_ABSOLUTE_CHILD
                } else {
                    0
                };
            self.slots[index].render_flags =
                (slot.render_flags & !RENDER_FLAG_HAS_ABSOLUTE_CHILD) | own_bit;
        }
        let parent = slot.parent;
        if parent >= 0 {
            let p_idx = parent as usize;
            let p_slot = self.slots[p_idx];
            if !p_slot.raw.is_null() {
                let p_bit =
                    if self.children_len(p_idx) > 0 && self.child_run_has_absolute_child(p_idx) {
                        RENDER_FLAG_HAS_ABSOLUTE_CHILD
                    } else {
                        0
                    };
                let updated = (p_slot.render_flags & !RENDER_FLAG_HAS_ABSOLUTE_CHILD) | p_bit;
                if updated != p_slot.render_flags {
                    self.slots[p_idx].render_flags = updated | RENDER_FLAG_MAY_BE_INVALIDATED;
                    flipped.push(p_idx);
                }
            }
        }
    }

    /// Recomputes the subtree bit of `index` from its own traits and its current child run,
    /// then walks up the parent chain doing the same until a node's bit does not change.
    ///
    /// Called after every edit so the bit stays exact (not merely conservative) when a
    /// subtree gains or loses an overlay. `index` itself is always rewritten and its parent
    /// always visited, because `point_slot` has already overwritten `index`'s previous value.
    /// A style-variant slot's owner is visited too, but is unaffected because
    /// `child_run_has_subtree_bit` only looks at the child run.
    ///
    /// Pushes onto `flipped` every *ancestor* of `index` whose bit changed, so `with_edits`
    /// can report it in `TreeDelta::changed_handles`: a host that planned an ancestor from
    /// the bit (e.g. lazy ScrollView eligibility) must be told to re-read it.
    pub(crate) fn refresh_ancestors(&mut self, index: usize, flipped: &mut Vec<usize>) {
        let mut current = index as i32;
        while current >= 0 {
            let at = current as usize;
            let slot = self.slots[at];
            if slot.raw.is_null() {
                return;
            }
            // SAFETY: the slot is live, so its pointer is backed by an arena this tree holds.
            let node = unsafe { node_view(slot.raw) };
            let own = node_has_own_overlay_or_lifecycle(
                node,
                self.style_at(at),
                i32::from(node.r#type()),
            );
            let bit = if own || self.child_run_has_subtree_bit(at) {
                RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE
            } else {
                0
            };
            let mut updated =
                (slot.render_flags & !RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE) | bit;
            if at != index {
                if updated == slot.render_flags {
                    return;
                }
                updated |= RENDER_FLAG_MAY_BE_INVALIDATED;
                flipped.push(at);
            }
            self.slots[at].render_flags = updated;
            current = slot.parent;
        }
    }

    /// Recomputes the subtree half of `slot_flat[index]` from its node-local half and its live
    /// child run. Returns `(changed, visible)`: `changed` if the subtree mode, reasons, or
    /// hybrid-leaf count changed (ancestors must re-fold); `visible` if the mode or reasons a
    /// host reads changed. A count change alone (for example an append under a subtree that is
    /// already HYBRID_TOO_MANY) is not visible and must not invalidate the node.
    pub(crate) fn refold_flat(&mut self, index: usize) -> (bool, bool) {
        let previous = self.slot_flat[index];
        let mut mode = previous.local & FLAT_MODE_MASK;
        let mut downgraded = previous.local & FLAT_DOWNGRADED_BIT;
        let mut reasons = previous.local_reasons;
        let mut hybrid_leaves = u8::from(previous.local & FLAT_HYBRID_LEAF_BIT != 0);
        // An opaque leaf's children are rendered by the host's own per-item
        // decision, so they are not folded in.
        let opaque = previous.local & FLAT_OPAQUE_LEAF_BIT != 0;
        for child in self.child_slots(index).filter(|_| !opaque) {
            if self.slots[child].raw.is_null() {
                continue;
            }
            let c = self.slot_flat[child];
            mode = mode.max(c.subtree & FLAT_MODE_MASK);
            downgraded |= c.subtree & FLAT_DOWNGRADED_BIT;
            reasons |= c.subtree_reasons;
            hybrid_leaves = hybrid_leaves.saturating_add(c.hybrid_leaves);
        }
        if hybrid_leaves > FLAT_MAX_HYBRID_LEAVES {
            mode = FLAT_COMPOSE;
            downgraded = FLAT_DOWNGRADED_BIT;
            reasons |= FLAT_REASON_HYBRID_TOO_MANY;
        }
        let next = SlotFlatClass {
            subtree_reasons: reasons,
            subtree: mode | downgraded,
            hybrid_leaves,
            ..previous
        };
        self.slot_flat[index] = next;
        let visible =
            next.subtree != previous.subtree || next.subtree_reasons != previous.subtree_reasons;
        (next != previous, visible)
    }

    /// Re-folds the flat classification of `index` (whose node-local half `point_slot` may have
    /// rewritten, or whose child run an edit replaced) and then of each ancestor, until an
    /// ancestor's subtree classification does not change.
    ///
    /// Pushes onto `flipped` every *ancestor* whose mode or reasons changed, so `with_edits`
    /// reports it in `TreeDelta::changed_handles`: a host that chose flat or Compose rendering
    /// for a list item from this value must re-read it. Ancestors whose only change is the
    /// hybrid-leaf count are re-folded but not reported.
    pub(crate) fn refresh_flat_ancestors(&mut self, index: usize, flipped: &mut Vec<usize>) {
        if self.slots[index].raw.is_null() {
            return;
        }
        self.refold_flat(index);
        let mut current = self.slots[index].parent;
        while current >= 0 {
            let at = current as usize;
            if self.slots[at].raw.is_null() {
                return;
            }
            let (changed, visible) = self.refold_flat(at);
            if !changed {
                return;
            }
            if visible {
                flipped.push(at);
            }
            current = self.slots[at].parent;
        }
    }
}

/// A layout construct on a post-cascade [`UpbNodeTree`] node whose behavior on
/// the native Compose and SwiftUI renderers differs from Web SSR and the Rust
/// flex solver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeLayoutDiagnostic {
    /// Authored node `id` (or `"<slot N>"` when unauthored).
    pub node_id: String,
    /// Machine-readable category tag.
    pub code: &'static str,
    /// Human-readable explanation suitable for dev-mode logs.
    pub message: &'static str,
}

pub(crate) fn is_block_semantic_tag(tag: layout_proto::SemanticTag) -> bool {
    use layout_proto::SemanticTag;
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

/// Whether a `BOX` with semantic tag `tag` lays out as a host-measured leaf
/// rather than a solver container; mirrors `type_kind` in `computed.rs`
/// (`DIV` / unspecified are the overlay box, block tags and `MAIN` are
/// containers, every other tag is a leaf whose children the platform lays out).
pub(crate) fn box_tag_lays_out_as_leaf(tag: layout_proto::SemanticTag) -> bool {
    use layout_proto::SemanticTag;
    !matches!(tag, SemanticTag::Unspecified | SemanticTag::Div) && !is_block_semantic_tag(tag)
}

impl UpbNodeTree {
    /// Inspects the post-cascade rendered tree for layout constructs that are
    /// not implemented identically by the native Android/iOS renderers.
    ///
    /// Intended for development-mode diagnostics and conformance checks; runs
    /// in a single pass over live rendered slots (excluding `hover_style` and
    /// `active_style` slots).
    pub fn native_layout_diagnostics(&self) -> Vec<NativeLayoutDiagnostic> {
        use layout_proto::{NodeType, PositionType, SemanticTag};
        let mut out = Vec::new();
        if self.slots.first().is_none_or(|s| s.raw.is_null()) {
            return out;
        }
        let mut queue = std::collections::VecDeque::with_capacity(self.slots.len());
        queue.push_back(0usize);
        while let Some(index) = queue.pop_front() {
            let slot = self.slots[index];
            if slot.raw.is_null() {
                continue;
            }
            // SAFETY: live slot backed by an arena owned by `self`.
            let node = unsafe { node_view(slot.raw) };
            let ls = self.style_at(index).unwrap_or_default();
            let node_type = node.r#type();
            let id_str = || {
                let raw_id = node.id().to_str().unwrap_or("");
                if raw_id.is_empty() {
                    format!("<slot {index}>")
                } else {
                    raw_id.to_string()
                }
            };

            if ls.flex_reverse() {
                out.push(NativeLayoutDiagnostic {
                    node_id: id_str(),
                    code: "flex_reverse",
                    message: "flex_reverse (row-reverse / column-reverse) renders in forward \
                              order on legacy native layout",
                });
            }
            if ls.flex_wrap() && ls.flex_wrap_reverse() {
                out.push(NativeLayoutDiagnostic {
                    node_id: id_str(),
                    code: "wrap_reverse",
                    message: "flex-wrap: wrap-reverse is not supported on legacy native layout",
                });
            }

            let display = ls.display().css().trim();
            if node_type == NodeType::Box
                && (display.eq_ignore_ascii_case("flex")
                    || display.eq_ignore_ascii_case("inline-flex"))
            {
                out.push(NativeLayoutDiagnostic {
                    node_id: id_str(),
                    code: "box_display_flex",
                    message: "Box with display: flex renders as an overlay on legacy native \
                              layout instead of a flex container; use Stack",
                });
            } else if node_type == NodeType::Box && is_block_semantic_tag(node.semantic_tag()) {
                let child_len = self.children_len(index);
                let root_main_padded =
                    index == 0 && node.semantic_tag() == SemanticTag::Main && ls.has_padding();
                if (root_main_padded && child_len > 0)
                    || child_len > 1
                    || !ls.direction().is_unset()
                {
                    out.push(NativeLayoutDiagnostic {
                        node_id: id_str(),
                        code: "semantic_block_box",
                        message: "semantic block Box (<main>/<section>/<article>/...) renders \
                                  as an overlay on legacy native layout instead of block/flex \
                                  flow; use Stack",
                    });
                }
            }

            if node_type == NodeType::ErrorBoundary && slot.parent >= 0 {
                let mut non_fallback = 0u32;
                for c in self.child_slots(index) {
                    if !self.slots[c].raw.is_null() {
                        let cn = unsafe { node_view(self.slots[c].raw) };
                        if cn.r#type() != NodeType::Fallback {
                            non_fallback += 1;
                        }
                    }
                }
                if non_fallback > 1 {
                    out.push(NativeLayoutDiagnostic {
                        node_id: id_str(),
                        code: "error_boundary_contents",
                        message: "ErrorBoundary with multiple children is not flattened as \
                                  display: contents on legacy native layout",
                    });
                }
            }

            if is_stack_layout(node_type) || node_type == NodeType::ScrollView {
                let mut sum_grow = 0.0f32;
                let mut sum_shrink = 0.0f32;
                let mut any_authored_shrink = false;
                let mut has_container_child = false;
                let default_shrink = if node_type == NodeType::ScrollView { 0.0 } else { 1.0 };
                for c in self.child_slots(index) {
                    if self.slots[c].raw.is_null() {
                        continue;
                    }
                    let cn = unsafe { node_view(self.slots[c].raw) };
                    let cls = self.style_at(c).unwrap_or_default();
                    if matches!(cls.position(), PositionType::Absolute | PositionType::Fixed) {
                        continue;
                    }
                    let g = cls.flex_grow();
                    if g.is_finite() && g > 0.0 {
                        sum_grow += g;
                    }
                    if cls.has_flex_shrink() {
                        any_authored_shrink = true;
                        let s = cls.flex_shrink();
                        if s.is_finite() && s >= 0.0 {
                            sum_shrink += s;
                        }
                    } else {
                        sum_shrink += default_shrink;
                    }
                    if (cn.r#type() == NodeType::Box || is_stack_layout(cn.r#type()))
                        && self.children_len(c) > 0
                    {
                        has_container_child = true;
                    }
                }
                if sum_grow > 0.0 && sum_grow < 0.9999 {
                    out.push(NativeLayoutDiagnostic {
                        node_id: id_str(),
                        code: "fractional_flex_grow",
                        message: "in-flow children have fractional flex_grow sum < 1.0, which \
                                  legacy native layout normalizes to full free space",
                    });
                }
                if any_authored_shrink && sum_shrink > 0.0 && sum_shrink < 0.9999 {
                    out.push(NativeLayoutDiagnostic {
                        node_id: id_str(),
                        code: "fractional_flex_shrink",
                        message: "in-flow children have fractional flex_shrink sum < 1.0, which \
                                  legacy native layout normalizes to full overflow",
                    });
                }
                let align_items = ls.align_items().css().trim();
                if align_items.eq_ignore_ascii_case("baseline")
                    && (has_container_child || (ls.flex_wrap() && ls.flex_wrap_reverse()))
                {
                    out.push(NativeLayoutDiagnostic {
                        node_id: id_str(),
                        code: "baseline_alignment",
                        message: "align-items: baseline with nested container children or \
                                  wrap-reverse differs on legacy native layout",
                    });
                }
            }

            if ls.position() == PositionType::Absolute && slot.parent > 0 {
                let p_raw = self.slots[slot.parent as usize].raw;
                if !p_raw.is_null() {
                    let pn = unsafe { node_view(p_raw) };
                    if is_stack_layout(pn.r#type()) {
                        out.push(NativeLayoutDiagnostic {
                            node_id: id_str(),
                            code: "absolute_in_nested_stack",
                            message: "position: absolute inside a nested Stack may be \
                                      mis-anchored on legacy native layout; prefer a Box \
                                      positioning root",
                        });
                    }
                }
            }

            for c in self.child_slots(index) {
                queue.push_back(c);
            }
        }
        out
    }
}
