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

//! Per-node render flags and packed scalar typography, shared by every renderer.
//!
//! [`compute_node_flags_and_typography`] is a pure function of one `UINode`: the core runs it
//! when it indexes a node into `UpbNodeTree` (so Android, iOS and macOS read the result as a
//! single 64-bit word), and the web SSR runs the same function over the same proto when it plans
//! lazy scrolling, so the two can never disagree about what a node is.
//!
//! Subtree-aggregated bits (`RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE` from descendants,
//! `RENDER_FLAG_FLATTENABLE`, `RENDER_FLAG_HAS_ABSOLUTE_CHILD`) are folded in by the tree that
//! owns the parent/child links; this crate only provides the node-local half.

use aether_style_kv::CssKeyword;
use layout_proto::{CssDisplay, CssTextAlign, LayoutStyleView, UINodeView};
use layout_rust_proto as layout_proto;

// --- LayoutStyle submessage presence masks (bits 0..10) ---
pub const STYLE_MASK_PADDING: u64 = 1 << 0;
pub const STYLE_MASK_MARGIN: u64 = 1 << 1;
pub const STYLE_MASK_RADIUS: u64 = 1 << 2;
pub const STYLE_MASK_BORDER: u64 = 1 << 3;
pub const STYLE_MASK_BORDER_SIDES: u64 = 1 << 4;
pub const STYLE_MASK_OUTLINE: u64 = 1 << 5;
pub const STYLE_MASK_BOX_SHADOWS: u64 = 1 << 6;
pub const STYLE_MASK_TRANSFORM: u64 = 1 << 7;
pub const STYLE_MASK_INSET: u64 = 1 << 8;
pub const STYLE_MASK_TEXT_STYLE: u64 = 1 << 9;
pub const STYLE_MASK_BACKGROUND_GRADIENT: u64 = 1 << 10;

// --- Scalar & node-level style / behavior flags (bits 11..37) ---
pub const RENDER_FLAG_HAS_SIZE_CONSTRAINTS: u64 = 1 << 11;
pub const RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX: u64 = 1 << 12;
pub const RENDER_FLAG_HAS_BACKGROUND_COLOR: u64 = 1 << 13;
pub const RENDER_FLAG_HAS_OPACITY: u64 = 1 << 14;
pub const RENDER_FLAG_HAS_Z_INDEX: u64 = 1 << 15;
pub const RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT: u64 = 1 << 16;
pub const RENDER_FLAG_IS_OVERFLOW_HIDDEN: u64 = 1 << 17;
pub const RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION: u64 = 1 << 18;
pub const RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE: u64 = 1 << 19;
pub const RENDER_FLAG_HAS_TAP_OR_NAV: u64 = 1 << 20;
pub const RENDER_FLAG_HAS_GESTURES_OR_DRAG: u64 = 1 << 21;
pub const RENDER_FLAG_HAS_A11Y_PROPS: u64 = 1 << 22;
pub const RENDER_FLAG_HAS_REACTIVE_BINDINGS: u64 = 1 << 23;
pub const RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE: u64 = 1 << 24;
pub const RENDER_FLAG_IS_PLAIN_STATIC_TEXT: u64 = 1 << 25;
pub const RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY: u64 = 1 << 26;
pub const RENDER_FLAG_HAS_CONTAINER_LAYOUT: u64 = 1 << 27;
/// Set for `hidden` and for `display: none`. The name predates the removal of the iOS card-local state scope.
pub const RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY: u64 = 1 << 28;
/// The node may read state at render time: reactive bindings, `hidden`, an input / dialog /
/// drawer state key, a canvas, or an SVG. The name predates the removal of the iOS card-local
/// state store.
pub const RENDER_FLAG_MAY_READ_LOCAL_STORE: u64 = 1 << 29;
pub const RENDER_FLAG_HAS_INTERNAL_LIFECYCLE: u64 = 1 << 30;
pub const RENDER_FLAG_IS_VOID_ELEMENT: u64 = 1 << 31;
pub const RENDER_FLAG_HAS_ACTIONS: u64 = 1 << 32;
pub const RENDER_FLAG_HAS_SEMANTICS_EXTRAS: u64 = 1 << 33;
pub const RENDER_FLAG_HAS_LAYOUT_STYLE: u64 = 1 << 34;
pub const RENDER_FLAG_HAS_ANIMATION: u64 = 1 << 35;
pub const RENDER_FLAG_HAS_CLASS_SELECTORS: u64 = 1 << 36;
pub const RENDER_FLAG_HAS_LOGGING: u64 = 1 << 37;

// --- Subtree-aggregated flags (bit 38) ---
/// Set on a node when it, or any node in its declared/spliced child run below it, is an
/// overlay or carries mount-lifecycle behaviour whose semantics change if the node is
/// composed lazily (i.e. disposed while scrolled off-screen and recreated later):
///
/// - `NODE_TYPE_DIALOG` (11) / `NODE_TYPE_DRAWER` (12) that is not state-key-gated
///   (`dialog_visible_key` and `drawer_visible_key` both empty) or is statically open
///   (`component_props["visible" | "open"] == "true"`);
/// - `position: fixed` (`POSITION_TYPE_FIXED` = 3), which escapes its scroll container;
/// - an `onAppear` / `onDisappear` action.
///
/// Inline media (`VIDEO`, `CAMERA_VIEW`), node animations, trigger-anchored popovers/tooltips,
/// and closed state-key-gated section dialogs/drawers (whose trigger is co-located in the
/// section card, e.g. `13_component_gallery`) intentionally do NOT set this bit so off-screen
/// media and sections remain eligible for lazy scrolling.
///
/// Style variants (`hover_style` / `active_style`) never contribute to their owner. The bit
/// is aggregated bottom-up on every index and re-aggregated up the ancestor chain of each
/// edited node in `with_edits`, so it stays exact under `ReplaceNode` / `ReplaceChildren`.
pub const RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE: u64 = 1 << 38;

/// Set on a `NODE_TYPE_STACK` (`1`) slot when it is the sole declared/spliced child of a
/// non-repeater, non-custom, non-list-item `NODE_TYPE_BOX` (`0`) whose own `align_items` and
/// `justify_content` are empty, and the `STACK` itself has no own visual/interactive/reactive/
/// lifecycle/a11y/semantic traits (only layout container properties: `direction`, `gap`,
/// `align_items`, `justify_content`).
///
/// Style variants (`hover_style` / `active_style`) are never flattenable. Maintained by
/// `aggregate_range` and `with_edits` so mobile renderers can fuse the `Box → Stack` pair into a
/// single layout container (`PerfFlags.flattenBoxStack`).
pub const RENDER_FLAG_FLATTENABLE: u64 = 1 << 39;

/// Set on a slot that may be targeted by a per-node reactive update, class re-cascade, or tree
/// patch (`RememberNodeVersion` on Android Compose):
/// - carries reactive bindings (`RENDER_FLAG_HAS_REACTIVE_BINDINGS`), class selectors
///   (`RENDER_FLAG_HAS_CLASS_SELECTORS`), `hidden` (`RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY`),
///   state reads (`RENDER_FLAG_MAY_READ_LOCAL_STORE`), or a dependency scope
///   (`RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE`);
/// - is an `EACH` repeater (`NODE_TYPE_EACH` = 7);
/// - is a flattenable `STACK` (`RENDER_FLAG_FLATTENABLE`) or its parent `BOX`;
/// - carries a non-empty human-authored `id` (i.e. not a compiler-generated `node_<digits>` ID).
///
/// Static nodes whose `id` is empty or compiler-generated `node_<digits>` have this bit clear, so
/// `RenderComposeNodeInternal` can skip `rememberNodeVersion` and `node.id` JNI reads when
/// `PerfFlags.leanComposeNode` is enabled.
pub const RENDER_FLAG_MAY_BE_INVALIDATED: u64 = 1 << 40;

// --- Fine-grained layout, node-type, and text traits (bits 41..62) ---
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
/// 5-bit `NodeType` code packed at bits `51..=55` ([`packed_node_type`]): the ordinal for
/// `0..=31` except `CANVAS` (32), which takes the unused 29. Every code is taken, so code 13 means
/// `NODE_TYPE_CUSTOM` *or* a type >= 33 (`AUDIO`, `ICON`, `SEGMENTED_CONTROL`, `APP_BAR`,
/// `DIALOG_ACTIONS`, ...): read `node.type()` when it is 13.
pub const RENDER_FLAG_NODE_TYPE_SHIFT: u32 = 51;
pub const RENDER_FLAG_NODE_TYPE_MASK: u64 = 0x1F;
/// The packed code of `NODE_TYPE_CUSTOM`, shared by every `NodeType` >= 33.
pub const PACKED_NODE_TYPE_CUSTOM: u64 = 13;
pub const RENDER_FLAG_TEXT_HAS_FONT_SIZE: u64 = 1 << 56;
pub const RENDER_FLAG_TEXT_HAS_COLOR: u64 = 1 << 57;
pub const RENDER_FLAG_TEXT_HAS_FONT_WEIGHT: u64 = 1 << 58;
pub const RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN: u64 = 1 << 59;
pub const RENDER_FLAG_TEXT_HAS_EXTRAS: u64 = 1 << 60;
pub const RENDER_FLAG_IS_FULL_WIDTH: u64 = 1 << 61;
pub const RENDER_FLAG_HAS_ASPECT_RATIO: u64 = 1 << 62;
/// Set on a parent slot when at least one direct child in its child run has
/// `layout_style.position == POSITION_TYPE_ABSOLUTE` (`2`). Maintained by `aggregate_range` and
/// `with_edits` so `renderAetherBoxNode` can check whether any child is absolutely positioned in
/// $O(1)$ without scanning `node.children` across the FFI boundary.
pub const RENDER_FLAG_HAS_ABSOLUTE_CHILD: u64 = 1 << 63;

/// Child-side flags that keep a sole-child Stack from being flattened today and that a padding /
/// margin / flex merge could in principle absorb (see
/// [`UpbNodeTree::flatten_blocked_by_child_box_model`]).
pub const FLATTEN_CHILD_BOX_MODEL_FLAGS: u64 =
    STYLE_MASK_PADDING | STYLE_MASK_MARGIN | RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX;

// --- Precomputed 128-bit scalar typography layout (`NodeSlot::typo_lo` / `NodeSlot::typo_hi`) ---
//
// `typo_lo`:
//   bits  0..32 : `font_size_bits` (`f32::to_bits(val)`, resolved from `TextStyle.font_size` or
//                 semantic-tag / `a11y_heading_level` `em` scale; `0` when unset or `token_key`)
//   bits 32..64 : `color_argb` (`TextStyle.color.argb as u32`; `0` when unset or `token_key`)
//
// `typo_hi`:
//   bits  0..32 : `line_height_bits` (`f32::to_bits(val)` from `TextStyle.line_height`; `0` when
//                 unset or `token_key`)
//   bits 32..42 : `font_weight` (`0..=1000`, resolved from `TextStyle.font_weight` or semantic-tag
//                 / `a11y_heading_level` bold default `700`; `0` when unset)
//   bits 42..44 : `font_size_kind` (`0 = unset`, `1 = sp/dp`, `2 = em/pct`, `3 = token_key`)
//   bits 44..46 : `line_height_kind` (`0 = unset`, `1 = sp/dp`, `2 = em/pct`, `3 = token_key`)
//   bits 46..48 : `color_kind` (`0 = unset`, `1 = argb`, `2 = token_key`)
//   bits 48..50 : `font_style` (`0 = unset`, `1 = normal`, `2 = italic`, resolved with semantic
//                 default)
//   bits 50..53 : `font_family` (`0 = unset`, `1 = default/sans`, `2 = serif`, `3 = monospace`,
//                 `4 = cursive/rounded`, `5 = named`: family names and no generic one, which the
//                 platform resolves through the host's font resolver and otherwise draws as `1`;
//                 resolved with semantic default)
//   bits 53..55 : `text_decoration` (`0 = none/unset`, `1 = underline`, `2 = line_through`,
//                 resolved with semantic default)
//   bits 55..58 : `text_align` (`0 = unset`, `1 = start`, `2 = end`, `3 = left`, `4 = right`,
//                 `5 = center`, `6 = justify`)
//   bits 58..60 : `text_transform` (`0 = none`, `1 = uppercase`, `2 = lowercase`, `3 = capitalize`)
//   bit  60     : `TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING` (also set by the extended text
//                 params: `truncation`, `auto_size`, `font_variations`, `decoration_style`)
//   bit  61     : `TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT`
//   bit  62     : `TYPO_FLAG_HAS_CLASS_EXPR`
//   bit  63     : `TYPO_FLAG_A11Y_HEADING_ONLY`
pub const TYPO_HI_FONT_WEIGHT_SHIFT: u32 = 32;
pub const TYPO_HI_FONT_WEIGHT_MASK: u64 = 0x3FF;
pub const TYPO_HI_FONT_SIZE_KIND_SHIFT: u32 = 42;
pub const TYPO_HI_FONT_SIZE_KIND_MASK: u64 = 0x3;
pub const TYPO_HI_LINE_HEIGHT_KIND_SHIFT: u32 = 44;
pub const TYPO_HI_LINE_HEIGHT_KIND_MASK: u64 = 0x3;
pub const TYPO_HI_COLOR_KIND_SHIFT: u32 = 46;
pub const TYPO_HI_COLOR_KIND_MASK: u64 = 0x3;
pub const TYPO_HI_FONT_STYLE_SHIFT: u32 = 48;
pub const TYPO_HI_FONT_STYLE_MASK: u64 = 0x3;
pub const TYPO_HI_FONT_FAMILY_SHIFT: u32 = 50;
pub const TYPO_HI_FONT_FAMILY_MASK: u64 = 0x7;
/// The `font_family` code of a named (non-generic) family; see `resolve_css_font_family_code`.
pub const TYPO_FONT_FAMILY_NAMED: u32 = 5;
pub const TYPO_HI_TEXT_DECORATION_SHIFT: u32 = 53;
pub const TYPO_HI_TEXT_DECORATION_MASK: u64 = 0x3;
pub const TYPO_HI_TEXT_ALIGN_SHIFT: u32 = 55;
pub const TYPO_HI_TEXT_ALIGN_MASK: u64 = 0x7;
pub const TYPO_HI_TEXT_TRANSFORM_SHIFT: u32 = 58;
pub const TYPO_HI_TEXT_TRANSFORM_MASK: u64 = 0x3;
pub const TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING: u64 = 1 << 60;
pub const TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT: u64 = 1 << 61;
/// A TEXT node with a `class_expr`: its typography may change when the expression re-evaluates,
/// so the packed typography words are not final.
pub const TYPO_FLAG_HAS_CLASS_EXPR: u64 = 1 << 62;
pub const TYPO_FLAG_A11Y_HEADING_ONLY: u64 = 1 << 63;

/// Whether a node of type `node_type` lays out as a `STACK`: `STACK` itself and the built-ins
/// that lay out as one (`APP_BAR`, `DIALOG_ACTIONS`). For sizing and flex layout only: those
/// built-ins render through their platform builders, so lazy-scroll planning, box/stack
/// flattening and the flat canvas treat only a plain `STACK` as a STACK.
#[inline]
pub fn is_stack_layout(node_type: layout_proto::NodeType) -> bool {
    matches!(
        node_type,
        layout_proto::NodeType::Stack
            | layout_proto::NodeType::AppBar
            | layout_proto::NodeType::DialogActions
    )
}

/// The 5-bit code of `node_type` in the render flags (see [`RENDER_FLAG_NODE_TYPE_SHIFT`]).
#[inline]
pub fn packed_node_type(node_type: i32) -> u64 {
    match node_type {
        0..=31 => node_type as u64,
        // NODE_TYPE_CANVAS = 32 takes the unused code 29.
        32 => 29,
        _ => PACKED_NODE_TYPE_CUSTOM,
    }
}

/// Whether `node_type` is a built-in the platforms render as a component (their own builder,
/// which may read state): `SCREEN` (8), `LAZY_VIEW` (15), `ERROR_BOUNDARY` (17) and
/// `AUDIO`..`DIALOG_ACTIONS` (33..=37). Like `CUSTOM` / `NATIVE_VIEW`, such a node needs a
/// dependency scope and never takes the plain-text attribute fast path.
#[inline]
pub fn is_builtin_component(node_type: i32) -> bool {
    matches!(node_type, 8 | 15 | 17 | 33..=37)
}

/// Returns `true` when `id_bytes` matches the compiler's auto-assigned `n_<6 base62 chars>`
/// pattern (e.g. `b"n_000000"`, `b"n_4F9aZ1"`, or repeater-expanded `b"each_0:k1:n_4F9aZ1"`).
#[inline]
pub fn is_compiler_auto_id(id_bytes: &[u8]) -> bool {
    let tail = match id_bytes.iter().rposition(|&b| b == b':') {
        Some(pos) => &id_bytes[pos + 1..],
        None => id_bytes,
    };
    tail.len() == 8
        && tail.starts_with(b"n_")
        && tail[2..].iter().all(|b| b.is_ascii_alphanumeric())
}

/// The font families the app bundles (`DesignTokens.font_faces`), lower-cased, and which of them
/// the `font.sans` / `font.mono` tokens name first (the app's default faces). Set by the core when
/// a token bundle loads ([`set_app_font_families`]); read by [`resolve_css_font_family_code`].
struct AppFontFamilies {
    names: Vec<String>,
    default_sans: Option<String>,
    default_mono: Option<String>,
}

static APP_FONT_FAMILIES: std::sync::RwLock<AppFontFamilies> =
    std::sync::RwLock::new(AppFontFamilies {
        names: Vec::new(),
        default_sans: None,
        default_mono: None,
    });
static HAS_APP_FONT_FAMILIES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Records the app's bundled font families (any case) and its default sans / mono family (one of
/// them, or `None`). Text packed afterwards resolves them (see [`resolve_css_font_family_code`]).
pub fn set_app_font_families(
    names: &[String],
    default_sans: Option<&str>,
    default_mono: Option<&str>,
) {
    let lower = |s: &str| s.trim().to_ascii_lowercase();
    if let Ok(mut slot) = APP_FONT_FAMILIES.write() {
        slot.names = names.iter().map(|n| lower(n)).filter(|n| !n.is_empty()).collect();
        slot.default_sans = default_sans.map(lower).filter(|n| !n.is_empty());
        slot.default_mono = default_mono.map(lower).filter(|n| !n.is_empty());
        HAS_APP_FONT_FAMILIES.store(!slot.names.is_empty(), std::sync::atomic::Ordering::Release);
    }
}

/// The code an app-bundled family `name` (lower-cased) packs as: `1` / `3` for the app's default
/// sans / mono family (FastText draws them as those generic faces, which the app's faces
/// replace), [`TYPO_FONT_FAMILY_NAMED`] for another bundled family, `None` for a family the app
/// does not bundle.
fn app_font_family_code(name_lower: &str) -> Option<u32> {
    if !HAS_APP_FONT_FAMILIES.load(std::sync::atomic::Ordering::Acquire) {
        return None;
    }
    let slot = APP_FONT_FAMILIES.read().ok()?;
    if slot.default_sans.as_deref() == Some(name_lower) {
        return Some(1);
    }
    if slot.default_mono.as_deref() == Some(name_lower) {
        return Some(3);
    }
    slot.names.iter().any(|n| n == name_lower).then_some(TYPO_FONT_FAMILY_NAMED)
}

/// Maps a CSS `font-family` list onto the 3-bit `font_family` code in `typo_hi`:
/// `0 = unset`, `1 = default/sans-serif`, `2 = serif`, `3 = monospace`, `4 = cursive/rounded`,
/// [`TYPO_FONT_FAMILY_NAMED`] when the list names families but no generic one (the platform
/// reads the name and asks the host's font resolver, and otherwise draws the default face). A
/// family the app bundles ([`set_app_font_families`]) resolves where it stands in the list. Mirrors
/// `fontFamilyFromCss` in `UpbTree.kt` and `UpbTree.swift`.
#[inline]
fn resolve_css_font_family_code(css_family: &[u8]) -> u32 {
    let trimmed = css_family.trim_ascii();
    if trimmed.is_empty() {
        return 0;
    }
    let mut has_name = false;
    for raw in trimmed.split(|&b| b == b',') {
        let mut name = raw.trim_ascii();
        while !name.is_empty() && (name[0] == b'"' || name[0] == b'\'') {
            name = &name[1..];
        }
        while !name.is_empty() && (name[name.len() - 1] == b'"' || name[name.len() - 1] == b'\'') {
            name = &name[..name.len() - 1];
        }
        name = name.trim_ascii();
        if name.is_empty() {
            continue;
        }
        if name.eq_ignore_ascii_case(b"sans-serif")
            || name.eq_ignore_ascii_case(b"system-ui")
            || name.eq_ignore_ascii_case(b"ui-sans-serif")
            || name.eq_ignore_ascii_case(b"sans-serif-regular")
            || name.eq_ignore_ascii_case(b"sans-serif-medium")
            || name.eq_ignore_ascii_case(b"sans-serif-light")
            || name.eq_ignore_ascii_case(b"sans-serif-thin")
            || name.eq_ignore_ascii_case(b"sans-serif-black")
            || name.eq_ignore_ascii_case(b"sans-serif-condensed")
        {
            return 1;
        }
        if name.eq_ignore_ascii_case(b"serif") || name.eq_ignore_ascii_case(b"ui-serif") {
            return 2;
        }
        if name.eq_ignore_ascii_case(b"monospace")
            || name.eq_ignore_ascii_case(b"mono")
            || name.eq_ignore_ascii_case(b"ui-monospace")
        {
            return 3;
        }
        if name.eq_ignore_ascii_case(b"cursive") {
            return 4;
        }
        // A family the app bundles is always available, as on the web: it wins over the generic
        // families later in the list.
        if let Some(code) = std::str::from_utf8(name)
            .ok()
            .and_then(|n| app_font_family_code(&n.to_ascii_lowercase()))
        {
            return code;
        }
        has_name = true;
    }
    // Only names: the fallback is the default face, so a platform that cannot resolve the name
    // draws exactly what `1` draws. A list with a generic family keeps its generic code.
    if has_name {
        TYPO_FONT_FAMILY_NAMED
    } else {
        1
    }
}

/// Maps `TextStyle.text_align` onto the 3-bit `text_align` code in `typo_hi`:
/// `0 = unset`, `1 = start`, `2 = end`, `3 = left`, `4 = right`, `5 = center`, `6 = justify`.
#[inline]
fn resolve_css_text_align_code(value: CssTextAlign) -> u32 {
    match value {
        CssTextAlign::Start => 1,
        CssTextAlign::End => 2,
        CssTextAlign::Left => 3,
        CssTextAlign::Right => 4,
        CssTextAlign::Center => 5,
        CssTextAlign::Justify => 6,
        _ => 0,
    }
}

/// UA-stylesheet typography defaults for `sem_tag` / `a11y_h`:
/// `(font_scale_em, font_weight, font_style_code, font_family_code, text_decoration_code)`.
/// Mirrors `semanticTypographyVal` in `UpbTree.kt` and `UpbTree.swift`.
#[inline]
fn semantic_typography_defaults(
    sem_tag: layout_proto::SemanticTag,
    a11y_h: i32,
) -> (Option<f32>, u32, u32, u32, u32) {
    use layout_proto::SemanticTag;
    let effective_tag = if sem_tag != SemanticTag::Unspecified {
        sem_tag
    } else {
        match a11y_h {
            1 => SemanticTag::H1,
            2 => SemanticTag::H2,
            3 => SemanticTag::H3,
            4 => SemanticTag::H4,
            5 => SemanticTag::H5,
            6 => SemanticTag::H6,
            _ => SemanticTag::Unspecified,
        }
    };
    match effective_tag {
        SemanticTag::H1 => (Some(2.0), 700, 0, 0, 0),
        SemanticTag::H2 => (Some(1.5), 700, 0, 0, 0),
        SemanticTag::H3 => (Some(1.17), 700, 0, 0, 0),
        SemanticTag::H4 => (Some(1.0), 700, 0, 0, 0),
        SemanticTag::H5 => (Some(0.83), 700, 0, 0, 0),
        SemanticTag::H6 => (Some(0.67), 700, 0, 0, 0),
        SemanticTag::Strong | SemanticTag::B => (None, 700, 0, 0, 0),
        SemanticTag::Em
        | SemanticTag::I
        | SemanticTag::Cite
        | SemanticTag::Dfn
        | SemanticTag::Var
        | SemanticTag::Address => (None, 0, 2, 0, 0),
        SemanticTag::Code | SemanticTag::Pre | SemanticTag::Kbd | SemanticTag::Samp => {
            (None, 0, 0, 3, 0)
        }
        SemanticTag::Small | SemanticTag::Sub | SemanticTag::Sup => (Some(0.83), 0, 0, 0, 0),
        SemanticTag::U | SemanticTag::Ins => (None, 0, 0, 0, 1),
        SemanticTag::S | SemanticTag::Del => (None, 0, 0, 0, 2),
        _ => (None, 0, 0, 0, 0),
    }
}

/// Computes the 64-bit `render_flags` bitmask and 128-bit `(typo_lo, typo_hi)` scalar typography
/// words for a single `UINodeView`.
///
/// Runs once when a slot is indexed (`push_slot`) or edited in place (`point_slot`), turning ~80
/// per-node renderer probes and 12–18 typography FFI/JNI calls into single 64-bit reads.
///
/// `style` is the node's resolved style and `has_state_styles` whether it has hover or pressed
/// variants. On mobile both come from the core's `StyleTable` (the node only carries a set
/// id); callers that read authored v1 fields directly use [`node_inline_style`].
/// The typography a node's style contributes to `typo_lo` / `typo_hi` (text nodes only).
#[derive(Clone, Copy, Default)]
struct Typo {
    font_size_bits: u32,
    font_size_kind: u32,
    color_argb: u32,
    color_kind: u32,
    line_height_bits: u32,
    line_height_kind: u32,
    font_weight: u32,
    font_style: u32,
    font_family: u32,
    text_decoration: u32,
    text_align: u32,
    text_transform: u32,
    typo_flags: u64,
}

/// The render flags `ls` contributes to a node of type `node_type`, writing the typography of a
/// node that draws text (`packs_typo`: a text node, or a list item drawing its coalesced runs and
/// marker) into `t`. `sem_style` is the node's semantic font style default.
fn style_flags(
    ls: LayoutStyleView<'_>,
    node_type: i32,
    packs_typo: bool,
    sem_style: u32,
    t: &mut Typo,
) -> u64 {
    let is_text_node = packs_typo;
    let mut flags: u64 = RENDER_FLAG_HAS_LAYOUT_STYLE;
    if ls.has_padding() {
        flags |= STYLE_MASK_PADDING;
    }
    if ls.has_margin() {
        flags |= STYLE_MASK_MARGIN;
    }
    if ls.has_radius() {
        flags |= STYLE_MASK_RADIUS;
    }
    if ls.has_border() {
        flags |= STYLE_MASK_BORDER;
    }
    if ls.has_border_sides() {
        flags |= STYLE_MASK_BORDER_SIDES;
    }
    if ls.has_outline() {
        flags |= STYLE_MASK_OUTLINE;
    }
    if !ls.box_shadows().is_empty() {
        flags |= STYLE_MASK_BOX_SHADOWS;
    }
    if ls.has_transform() {
        flags |= STYLE_MASK_TRANSFORM;
    }
    if ls.has_inset() {
        flags |= STYLE_MASK_INSET;
    }
    if ls.has_text_style() {
        flags |= STYLE_MASK_TEXT_STYLE;
        let ts = ls.text_style();
        if ts.has_font_size() {
            flags |= RENDER_FLAG_TEXT_HAS_FONT_SIZE;
            if is_text_node {
                let fs = ts.font_size();
                if fs.has_token_key() && !fs.token_key().is_empty() {
                    t.font_size_kind = 3;
                    t.font_size_bits = 0;
                } else if fs.has_percentage() {
                    t.font_size_kind = 2;
                    t.font_size_bits = fs.percentage().to_bits();
                } else if fs.has_dp() {
                    t.font_size_kind = 1;
                    t.font_size_bits = fs.dp().to_bits();
                }
            }
        }
        if ts.has_color() {
            flags |= RENDER_FLAG_TEXT_HAS_COLOR;
            if is_text_node {
                let c = ts.color();
                if c.has_argb() {
                    t.color_kind = 1;
                    t.color_argb = c.argb() as u32;
                } else if c.has_token_key() && !c.token_key().is_empty() {
                    t.color_kind = 2;
                    t.color_argb = 0;
                }
            }
        }
        if ts.font_weight() > 0 {
            flags |= RENDER_FLAG_TEXT_HAS_FONT_WEIGHT;
            if is_text_node {
                t.font_weight = ts.font_weight().min(1000);
            }
        }
        if ts.has_line_height() || !ts.text_align().is_unset() {
            flags |= RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN;
            if is_text_node {
                if ts.has_line_height() {
                    let lh = ts.line_height();
                    if lh.has_token_key() && !lh.token_key().is_empty() {
                        t.line_height_kind = 3;
                        t.line_height_bits = 0;
                    } else if lh.has_percentage() {
                        t.line_height_kind = 2;
                        t.line_height_bits = lh.percentage().to_bits();
                    } else if lh.has_dp() {
                        t.line_height_kind = 1;
                        t.line_height_bits = lh.dp().to_bits();
                    }
                }
                t.text_align = resolve_css_text_align_code(ts.text_align());
            }
        }
        let max_lines = ts.max_lines();
        let has_letter_spacing = ts.has_letter_spacing();
        let tt = i32::from(ts.text_transform());
        let fs_code = i32::from(ts.font_style());
        let ff_bytes = ts.font_family().as_bytes();
        let td_code = i32::from(ts.text_decoration());
        if is_text_node {
            // Also the extended text params (milestone 2): `typo_hi` has no free bits.
            if max_lines > 0
                || has_letter_spacing
                || i32::from(ts.truncation()) != 0
                || ts.has_auto_size()
                || !ts.font_variations().is_empty()
                || i32::from(ts.decoration_style()) != 0
                || ts.has_fade_width()
                || ts.has_fade_offset()
                || !ts.text_shadows().is_empty()
            {
                t.typo_flags |= TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING;
            }
            if matches!(tt, 1..=3) {
                t.text_transform = tt as u32;
            }
            if matches!(fs_code, 1 | 2) {
                t.font_style = fs_code as u32;
            }
            for v in ts.font_variations().iter() {
                let value = v.value();
                match v.tag().to_str().unwrap_or("") {
                    "wght" if value.is_finite() && value > 0.0 => {
                        t.font_weight = (value as i32).clamp(1, 1000) as u32;
                        flags |= RENDER_FLAG_TEXT_HAS_FONT_WEIGHT;
                    }
                    "ital" if value.is_finite() && value >= 1.0 => {
                        t.font_style = 2;
                    }
                    "slnt" if value.is_finite() && value != 0.0 => {
                        t.font_style = 2;
                    }
                    _ => {}
                }
            }
            if !ff_bytes.is_empty() {
                let ff_code = resolve_css_font_family_code(ff_bytes);
                if ff_code != 0 {
                    t.font_family = ff_code;
                }
            }
            if matches!(td_code, 1 | 2) {
                t.text_decoration = td_code as u32;
            }
        }
        if max_lines > 0
            || tt != 0
            || has_letter_spacing
            || fs_code != 0
            || t.font_style != sem_style
            || !ff_bytes.is_empty()
            || td_code != 0
            || i32::from(ts.truncation()) != 0
            || ts.has_auto_size()
            || !ts.font_variations().is_empty()
            || i32::from(ts.decoration_style()) != 0
            || ts.has_user_selectable()
            || ts.has_fade_width()
            || ts.has_fade_offset()
            || !ts.text_shadows().is_empty()
        {
            flags |= RENDER_FLAG_TEXT_HAS_EXTRAS;
        }
    }
    if ls.has_background_gradient() {
        flags |= STYLE_MASK_BACKGROUND_GRADIENT;
    }
    if ls.has_width() && !ls.width().has_auto() {
        flags |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_EXPLICIT_WIDTH;
        if ls.width().has_percentage() && ls.width().percentage() >= 1.0 {
            flags |= RENDER_FLAG_IS_FULL_WIDTH;
        }
    }
    if ls.has_height() && !ls.height().has_auto() {
        flags |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_EXPLICIT_HEIGHT;
    }
    if ls.has_min_width() || ls.has_max_width() {
        flags |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_MIN_MAX_WIDTH;
    }
    if ls.has_min_height() || ls.has_max_height() {
        flags |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_MIN_MAX_HEIGHT;
    }
    if ls.aspect_ratio() > 0.0 {
        flags |= RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX | RENDER_FLAG_HAS_ASPECT_RATIO;
    } else if ls.flex_grow() > 0.0 || ls.has_flex_shrink() || ls.has_flex_basis() {
        flags |= RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX;
    }
    if ls.has_background_color() || ls.has_surface_material() || ls.has_backdrop_blur() {
        flags |= RENDER_FLAG_HAS_BACKGROUND_COLOR;
    }
    if ls.has_touch_feedback() {
        flags |= RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE;
    }
    if ls.has_opacity() {
        flags |= RENDER_FLAG_HAS_OPACITY;
    }
    if ls.has_z_index() && ls.z_index() != 0 {
        flags |= RENDER_FLAG_HAS_Z_INDEX;
    }
    // `justify_self` is the inline-axis half of a Box child's alignment.
    let has_align_self = !ls.align_self().is_unset() || !ls.justify_self().is_unset();
    if has_align_self {
        flags |= RENDER_FLAG_HAS_ALIGN_SELF;
    }
    // PositionType: POSITION_TYPE_ABSOLUTE = 2, POSITION_TYPE_FIXED = 3
    if matches!(i32::from(ls.position()), 2 | 3)
        || has_align_self
        || ls.has_inset()
        || (ls.has_z_index() && ls.z_index() != 0)
    {
        flags |= RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT;
    }
    // OverflowMode: OVERFLOW_MODE_HIDDEN = 2
    if i32::from(ls.overflow()) == 2
        || i32::from(ls.overflow_x()) == 2
        || i32::from(ls.overflow_y()) == 2
    {
        flags |= RENDER_FLAG_IS_OVERFLOW_HIDDEN;
    }
    if ls.transition_duration_ms() > 0 {
        flags |= RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION;
    }
    if !ls.cursor().is_unset() || i32::from(ls.pointer_events()) == 2 {
        flags |= RENDER_FLAG_HAS_TAP_OR_NAV;
    }
    let has_gap = ls.has_gap() || ls.has_row_gap() || ls.has_column_gap();
    let has_flex_wrap = ls.flex_wrap();
    let has_flex_reverse = ls.flex_reverse();
    let has_justify = !ls.justify_content().is_unset();
    let align_items = ls.align_items();
    let has_align_items = !align_items.is_unset();
    let has_align_content = !ls.align_content().is_unset();
    let direction = ls.direction();
    let has_direction = !direction.is_unset();
    let display = ls.display();
    let has_display = !display.is_unset();
    if is_display_none(ls) {
        flags |= RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY;
    }
    let is_display_flex =
        node_type == 0 && matches!(display, CssDisplay::Flex | CssDisplay::InlineFlex);
    if has_gap {
        flags |= RENDER_FLAG_HAS_GAP;
    }
    if has_flex_wrap {
        flags |= RENDER_FLAG_HAS_FLEX_WRAP;
    }
    if has_justify {
        flags |= RENDER_FLAG_HAS_JUSTIFY_CONTENT;
    }
    if has_align_items
        && aether_style_kv::align_items_of(align_items)
            != Some(aether_style_kv::AlignItems::Stretch)
    {
        flags |= RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS;
    }
    if aether_style_kv::flex_axis(direction) == Some(aether_style_kv::FlexAxis::Row)
        || (is_display_flex && !has_direction && !has_flex_reverse)
    {
        flags |= RENDER_FLAG_IS_HORIZONTAL_STACK;
    }
    let has_justify_items = !ls.justify_items().is_unset();
    if has_gap
        || has_flex_wrap
        || has_flex_reverse
        || has_justify
        || has_align_items
        || has_align_content
        || has_direction
        || has_display
        || has_justify_items
    {
        flags |= RENDER_FLAG_HAS_CONTAINER_LAYOUT;
    }
    if i32::from(ls.layout_direction()) != 0 {
        flags |= RENDER_FLAG_HAS_SEMANTICS_EXTRAS;
    }
    flags
}

/// Whether style `ls` is `display: none`, which hides the node and its subtree as `hidden` does.
pub fn is_display_none(ls: LayoutStyleView<'_>) -> bool {
    ls.display() == CssDisplay::None
}

/// The render flags style `ls` contributes to a non-text node of type `node_type`: what
/// [`compute_node_flags_and_typography`] derives from the style alone. They depend only on the
/// style and the node type, so a caller indexing many nodes that share one style can compute them
/// once and pass them to [`compute_node_flags_and_typography_with_style_flags`]. `None` for a text
/// node, whose style also feeds its typography.
pub fn style_render_flags(
    ls: LayoutStyleView<'_>,
    node_type: layout_proto::NodeType,
) -> Option<u64> {
    let node_type = i32::from(node_type);
    (node_type != 2).then(|| style_flags(ls, node_type, false, 0, &mut Typo::default()))
}

/// Whether `tag` maps to accessibility semantics the native renderers
/// attach (`semanticTagA11yRole` in Android `NodeAccessibility.kt` and iOS
/// `NodeAccessibility.swift`), so the node needs [`RENDER_FLAG_HAS_A11Y_PROPS`] for them to run.
/// Tags with no semantics of their own (`div`, `span`, `body`, ...) stay off it, keeping their
/// nodes on the lean render paths.
pub fn semantic_tag_has_a11y_semantics(tag: layout_proto::SemanticTag) -> bool {
    use layout_proto::SemanticTag as T;
    matches!(
        tag,
        T::Fieldset
            | T::Mark
            | T::Time
            | T::Dialog
            | T::Progress
            | T::Output
            | T::Optgroup
            | T::Select
            | T::Table
            | T::Thead
            | T::Tbody
            | T::Tfoot
            | T::Tr
            | T::Th
            | T::Td
            | T::Img
            | T::Video
            | T::Audio
            | T::Iframe
            | T::Canvas
            | T::Menu
            | T::Picture
            | T::Math
            | T::Button
            | T::Map
            | T::Area
            | T::Embed
            | T::Object
    )
}

pub fn compute_node_flags_and_typography(
    node: UINodeView<'_>,
    style: Option<LayoutStyleView<'_>>,
    has_state_styles: bool,
) -> (u64, u64, u64) {
    compute_node_flags_and_typography_with_style_flags(node, style, has_state_styles, None)
}

/// [`compute_node_flags_and_typography`] with the style's contribution already known:
/// `style_flags` is [`style_render_flags`] of `style` and the node's type (or `None` to derive
/// it here). It is ignored for a text node.
pub fn compute_node_flags_and_typography_with_style_flags(
    node: UINodeView<'_>,
    style: Option<LayoutStyleView<'_>>,
    has_state_styles: bool,
    style_flags_hint: Option<u64>,
) -> (u64, u64, u64) {
    let mut flags: u64 = 0;
    let node_type = i32::from(node.r#type());
    let is_text_node = node_type == 2;
    let sem_tag_enum = node.semantic_tag();
    let sem_tag = i32::from(sem_tag_enum);
    let a11y_h = node.a11y_heading_level();
    let (sem_scale_em, sem_weight, sem_style, sem_family, sem_decoration) =
        if is_text_node && (sem_tag != 0 || (1..=6).contains(&a11y_h)) {
            semantic_typography_defaults(sem_tag_enum, a11y_h)
        } else {
            (None, 0, 0, 0, 0)
        };

    let mut t = Typo {
        font_size_bits: 0,
        font_size_kind: 0,
        font_weight: sem_weight,
        font_style: sem_style,
        font_family: sem_family,
        text_decoration: sem_decoration,
        ..Typo::default()
    };
    if let Some(scale_em) = sem_scale_em {
        t.font_size_bits = scale_em.to_bits();
        t.font_size_kind = 2;
    }

    // A list item draws text too: its marker, and its inline runs when the core coalesces them
    // (`refresh_slot_text_extras`), both in its own (inherited) typography.
    let packs_typo = is_text_node
        || (node_type == 0
            && (sem_tag_enum == layout_proto::SemanticTag::Li
                || node.a11y_role().to_str().ok() == Some("listitem")));
    if let Some(ls) = style {
        flags |= match style_flags_hint {
            Some(f) if !packs_typo => f,
            _ => style_flags(ls, node_type, packs_typo, sem_style, &mut t),
        };
    }
    let Typo {
        font_size_bits,
        font_size_kind,
        color_argb,
        color_kind,
        line_height_bits,
        line_height_kind,
        font_weight,
        font_style,
        font_family,
        text_decoration,
        text_align,
        text_transform,
        mut typo_flags,
    } = t;

    if node.image_width() > 0 {
        flags |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_EXPLICIT_WIDTH;
    }
    if node.image_height() > 0 {
        flags |= RENDER_FLAG_HAS_SIZE_CONSTRAINTS | RENDER_FLAG_HAS_EXPLICIT_HEIGHT;
    }
    if node.has_table_cell() && node.table_cell().column_span() > 0 {
        flags |= RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX;
    }
    if has_state_styles {
        flags |= RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE;
    }
    if node.has_animation() {
        flags |= RENDER_FLAG_HAS_ANIMATION
            | RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION
            | RENDER_FLAG_HAS_INTERNAL_LIFECYCLE;
    }
    if !node.shared_element_tag().is_empty() {
        flags |= RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION | RENDER_FLAG_HAS_SEMANTICS_EXTRAS;
    }
    // A collapsing header's container (STATE_SEMANTICS.md §13): the clients read the config
    // only when this bit is set, so ordinary boxes make no extra accessor call.
    if node.has_collapsing_header() {
        flags |= RENDER_FLAG_HAS_SEMANTICS_EXTRAS;
    }
    // A scroll transition (STATE_SEMANTICS.md §13) is a per-frame paint layer: the decorated path.
    if node.has_scroll_transition() {
        flags |= RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION;
    }
    if !node.language_tag().is_empty() || node.mirror_in_rtl() {
        flags |= RENDER_FLAG_HAS_SEMANTICS_EXTRAS;
    }
    if !node.class_selectors().is_empty() {
        flags |= RENDER_FLAG_HAS_CLASS_SELECTORS;
    }

    let has_actions = !node.actions().is_empty();
    if has_actions {
        flags |= RENDER_FLAG_HAS_ACTIONS | RENDER_FLAG_HAS_TAP_OR_NAV;
        for action in node.actions() {
            match action.trigger().to_str().unwrap_or("") {
                // Visibility triggers (STATE_SEMANTICS.md §11) need the same per-node
                // lifecycle hook, where the clients attach their visibility tracking.
                "onAppear" | "onDisappear" | "onVisible" | "onHidden" | "onVisibilityChange"
                | "onDwellCancel" | "onActive" | "onInactive" => {
                    flags |= RENDER_FLAG_HAS_INTERNAL_LIFECYCLE;
                }
                "onDoubleTap" | "onLongPress" | "onDragStart" | "onDragEnd" | "onSwipe"
                | "onSwipeLeft" | "onSwipeRight" | "onSwipeUp" | "onSwipeDown" | "onDrop"
                | "onDragEnter" | "onDragOver" | "onDragLeave" => {
                    flags |= RENDER_FLAG_HAS_GESTURES_OR_DRAG;
                }
                _ => {}
            }
        }
    }
    if !node.url().is_empty() || !node.media_src().is_empty() {
        flags |= RENDER_FLAG_HAS_INTERNAL_LIFECYCLE;
        // A link's `url` is where a tap goes; an image's or a video's is its source, which makes
        // nothing tappable (the clients' `urlIsLink`).
        if !node.url().is_empty() && url_is_link(node) {
            flags |= RENDER_FLAG_HAS_TAP_OR_NAV;
        }
    }

    let props = node.component_props();
    let data_attrs = node.data_attributes();
    let has_logging = !node.tracking_id().is_empty()
        || !node.tracking_type().is_empty()
        || !node.tracking_description().is_empty()
        || !node.logging_payload().is_empty()
        || props.get("ve").is_some();
    if has_logging {
        flags |= RENDER_FLAG_HAS_LOGGING;
    }
    let has_gesture_exclusion = data_attrs.get("android-gesture-exclusion").is_some();
    if node.has_gesture()
        || node.draggable()
        || node.inert()
        || has_logging
        || has_gesture_exclusion
    {
        flags |= RENDER_FLAG_HAS_GESTURES_OR_DRAG;
    }

    if node.hidden() {
        flags |= RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY;
    }

    // SemanticTag: SEMANTIC_TAG_BR = 53, SEMANTIC_TAG_HR = 54
    if matches!(sem_tag, 53 | 54) {
        flags |= RENDER_FLAG_IS_VOID_ELEMENT;
    }
    // SemanticTag: SEMANTIC_TAG_UL = 55, SEMANTIC_TAG_OL = 56, SEMANTIC_TAG_LI = 57,
    // SEMANTIC_TAG_DL = 58, SEMANTIC_TAG_DETAILS = 62, SEMANTIC_TAG_METER = 65
    let is_list_tag = matches!(sem_tag, 55 | 56 | 57 | 58 | 62 | 65);

    let has_other_a11y_props = !node.a11y_label().is_empty()
        || !node.a11y_hint().is_empty()
        || !node.a11y_role().is_empty()
        || !node.node_title().is_empty()
        || !node.test_id().is_empty()
        || node.a11y_hidden()
        || (node.has_a11y_is_container() && node.a11y_is_container())
        || i32::from(node.a11y_live()) != 0
        || node.has_a11y_expanded()
        || node.has_a11y_selected()
        || node.has_a11y_checked()
        || node.has_a11y_disabled()
        || node.has_a11y_activation_point_x()
        || node.has_a11y_activation_point_y()
        || node.inert()
        || !node.a11y_value_text().is_empty()
        || !node.a11y_current().is_empty()
        || !node.a11y_controls().is_empty()
        || !node.a11y_labelled_by().is_empty()
        || !node.labels_node_id().is_empty()
        || !node.cite_url().is_empty()
        || node.has_table_cell()
        || is_list_tag
        || semantic_tag_has_a11y_semantics(sem_tag_enum);
    if has_other_a11y_props || a11y_h > 0 {
        flags |= RENDER_FLAG_HAS_A11Y_PROPS;
    }

    if !node.state_bindings().is_empty() {
        flags |= RENDER_FLAG_HAS_REACTIVE_BINDINGS;
        for binding in node.state_bindings() {
            // A bound background is a `StyleOverride` (below), never a string-keyed binding.
            match aether_style_kv::effective_binding_field(binding) {
                Some(layout_proto::BindingField::Lang | layout_proto::BindingField::Dir) => {
                    flags |= RENDER_FLAG_HAS_SEMANTICS_EXTRAS;
                }
                Some(
                    layout_proto::BindingField::A11YLabel
                    | layout_proto::BindingField::A11YHint
                    | layout_proto::BindingField::NodeTitle
                    | layout_proto::BindingField::A11YRole
                    | layout_proto::BindingField::A11YLive
                    | layout_proto::BindingField::A11YActivationPointX
                    | layout_proto::BindingField::A11YActivationPointY,
                ) => {
                    flags |= RENDER_FLAG_HAS_A11Y_PROPS;
                }
                _ => {}
            }
        }
    }
    if !node.style_overrides().is_empty() {
        // Bound style properties: the core rewrites the node's style as they change.
        flags |= RENDER_FLAG_HAS_REACTIVE_BINDINGS;
        if node.style_overrides().iter().any(|o| {
            matches!(
                o.field(),
                layout_proto::StyleField::Background
                    | layout_proto::StyleField::SurfaceMaterial
                    | layout_proto::StyleField::BackdropBlur
            )
        }) {
            flags |= RENDER_FLAG_HAS_BACKGROUND_COLOR;
        }
        if node.style_overrides().iter().any(|o| {
            matches!(
                o.field(),
                layout_proto::StyleField::TouchFeedbackEnabled
                    | layout_proto::StyleField::TouchFeedbackColor
                    | layout_proto::StyleField::TouchFeedbackCornerRadius
                    | layout_proto::StyleField::TouchFeedbackRadius
                    | layout_proto::StyleField::TouchFeedbackClipToView
            )
        }) {
            flags |= RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE;
        }
        if node.style_overrides().iter().any(|o| {
            matches!(
                o.field(),
                layout_proto::StyleField::UserSelectable
                    | layout_proto::StyleField::TextFadeWidth
                    | layout_proto::StyleField::TextFadeOffset
                    | layout_proto::StyleField::MaxLines
            )
        }) {
            flags |= STYLE_MASK_TEXT_STYLE | RENDER_FLAG_TEXT_HAS_EXTRAS;
            if is_text_node {
                typo_flags |= TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING;
            }
        }
    }
    if node.has_class_expr() {
        flags |= RENDER_FLAG_HAS_REACTIVE_BINDINGS;
        if is_text_node {
            typo_flags |= TYPO_FLAG_HAS_CLASS_EXPR;
        }
    }
    if (1..=6).contains(&a11y_h)
        && !has_other_a11y_props
        && (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) == 0
    {
        typo_flags |= TYPO_FLAG_A11Y_HEADING_ONLY;
    }

    if (flags & (RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY | RENDER_FLAG_HAS_REACTIVE_BINDINGS))
        != 0
        || !node.input_state_key().is_empty()
        || !node.dialog_visible_key().is_empty()
        || !node.drawer_visible_key().is_empty()
        || node.has_canvas_2d()
        || node.has_svg_element()
    {
        flags |= RENDER_FLAG_MAY_READ_LOCAL_STORE;
    }

    let packed_node_type = packed_node_type(node_type);
    flags |= packed_node_type << RENDER_FLAG_NODE_TYPE_SHIFT;
    let is_state_reading_control = matches!(
        node_type,
        5 | 6 | 7 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 20 | 23..=28 | 30 | 32
    ) || sem_tag == 62 // SEMANTIC_TAG_DETAILS = 62
        || node_type == 22 // NODE_TYPE_NATIVE_VIEW
        || is_builtin_component(node_type);
    let has_anim_trigger = node.has_animation() && !node.animation().trigger_state_key().is_empty();
    // Drag, pinch and rotation keys (STATE_SEMANTICS.md §31) all read their start value from state.
    let has_drag_keys = node.has_gesture()
        && (!node.gesture().drag_x_key().is_empty()
            || !node.gesture().drag_y_key().is_empty()
            || !node.gesture().scale_key().is_empty()
            || !node.gesture().rotation_key().is_empty());

    if (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0
        || is_state_reading_control
        || has_anim_trigger
        || has_drag_keys
    {
        flags |= RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE;
    }

    // Semantic tags with UA typography defaults (`semanticTypography` in UpbTree.swift /
    // UpbTree.kt): ADDRESS (9), PRE..SMALL (18..=34), KBD..VAR (36..=38), CITE..DFN (40..=41),
    // SUB..SUP (44..=45), plus `a11y_heading_level` 1..=6 when `semantic_tag` is unset.
    let has_semantic_typo = matches!(sem_tag, 9 | 18..=34 | 36..=38 | 40 | 41 | 44 | 45)
        || (sem_tag == 0 && (1..=6).contains(&a11y_h));
    if has_semantic_typo {
        flags |= RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY;
    }

    if !node.styled_runs().is_empty() || node.has_truncation_indicator() {
        flags |= RENDER_FLAG_TEXT_HAS_EXTRAS;
    }
    if is_text_node && node.has_truncation_indicator() {
        typo_flags |= TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING;
    }

    // NODE_TYPE_TEXT = 2
    if is_text_node
        && (flags
            & (STYLE_MASK_TEXT_STYLE
                | RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY
                | RENDER_FLAG_HAS_REACTIVE_BINDINGS
                | RENDER_FLAG_TEXT_HAS_EXTRAS
                | RENDER_FLAG_HAS_SEMANTICS_EXTRAS))
            == 0
    {
        flags |= RENDER_FLAG_IS_PLAIN_STATIC_TEXT;
    }

    if node_has_own_overlay_or_lifecycle(node, style, node_type) {
        flags |= RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE;
    }

    let id_bytes = node.id().as_bytes();
    let has_authored_id = !id_bytes.is_empty() && !is_compiler_auto_id(id_bytes);
    // NODE_TYPE_EACH = 7
    if has_authored_id
        || node_type == 7
        || (flags
            & (RENDER_FLAG_HAS_REACTIVE_BINDINGS
                | RENDER_FLAG_HAS_CLASS_SELECTORS
                | RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
                | RENDER_FLAG_MAY_READ_LOCAL_STORE
                | RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE))
            != 0
    {
        flags |= RENDER_FLAG_MAY_BE_INVALIDATED;
    }

    let (typo_lo, typo_hi) = if packs_typo {
        let lo = (font_size_bits as u64) | ((color_argb as u64) << 32);
        let hi = (line_height_bits as u64)
            | (((font_weight as u64) & TYPO_HI_FONT_WEIGHT_MASK) << TYPO_HI_FONT_WEIGHT_SHIFT)
            | (((font_size_kind as u64) & TYPO_HI_FONT_SIZE_KIND_MASK)
                << TYPO_HI_FONT_SIZE_KIND_SHIFT)
            | (((line_height_kind as u64) & TYPO_HI_LINE_HEIGHT_KIND_MASK)
                << TYPO_HI_LINE_HEIGHT_KIND_SHIFT)
            | (((color_kind as u64) & TYPO_HI_COLOR_KIND_MASK) << TYPO_HI_COLOR_KIND_SHIFT)
            | (((font_style as u64) & TYPO_HI_FONT_STYLE_MASK) << TYPO_HI_FONT_STYLE_SHIFT)
            | (((font_family as u64) & TYPO_HI_FONT_FAMILY_MASK) << TYPO_HI_FONT_FAMILY_SHIFT)
            | (((text_decoration as u64) & TYPO_HI_TEXT_DECORATION_MASK)
                << TYPO_HI_TEXT_DECORATION_SHIFT)
            | (((text_align as u64) & TYPO_HI_TEXT_ALIGN_MASK) << TYPO_HI_TEXT_ALIGN_SHIFT)
            | (((text_transform as u64) & TYPO_HI_TEXT_TRANSFORM_MASK)
                << TYPO_HI_TEXT_TRANSFORM_SHIFT)
            | typo_flags;
        (lo, hi)
    } else {
        (0, typo_flags)
    };

    (flags, typo_lo, typo_hi)
}

/// The node-local half of `RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE`; see that constant
/// for the exact trait list. Descendants are folded in by `UpbNodeTree::aggregate_range`.
pub fn node_has_own_overlay_or_lifecycle(
    node: UINodeView<'_>,
    style: Option<LayoutStyleView<'_>>,
    node_type: i32,
) -> bool {
    let has_visible_key =
        !node.dialog_visible_key().is_empty() || !node.drawer_visible_key().is_empty();
    let props = node.component_props();
    let statically_open = props.get("visible").or_else(|| props.get("open")).is_some_and(|v| {
        v.bool_value() || v.string_value().to_str().is_ok_and(|s| s.eq_ignore_ascii_case("true"))
    });

    // NODE_TYPE_DIALOG = 11, NODE_TYPE_DRAWER = 12
    if matches!(node_type, 11 | 12) && (!has_visible_key || statically_open) {
        return true;
    }
    // PositionType: POSITION_TYPE_FIXED = 3
    if style.is_some_and(|ls| i32::from(ls.position()) == 3) {
        return true;
    }
    node.actions()
        .iter()
        .any(|action| matches!(action.trigger().to_str().unwrap_or(""), "onAppear" | "onDisappear"))
}

/// The style inputs of [`compute_node_flags_and_typography`] read from a node's own inline
/// `layout_style` / `hover_style` / `active_style` fields, for callers without a `StyleTable`
/// (web SSR reads the authored v1 fields).
pub fn node_inline_style(node: UINodeView<'_>) -> (Option<LayoutStyleView<'_>>, bool) {
    (
        node.has_layout_style().then(|| node.layout_style()),
        node.has_hover_style() || node.has_active_style(),
    )
}

/// `NodeType`s (layout.proto) whose `url` is the content they show, not a link: images, video,
/// SVG, lazy views, sub-layouts, embedded HTML, native views, the camera and canvases. The same
/// list as the Android and iOS `urlIsLink`.
const SOURCE_URL_NODE_TYPES: [i32; 9] = [4, 14, 15, 19, 20, 21, 22, 31, 32];

/// `SemanticTag`s (layout.proto) whose `url` is a source, as web renders it (`src`, not `href`):
/// img, video, audio, iframe, picture, source, track, embed and object.
const SOURCE_URL_SEMANTIC_TAGS: [i32; 9] = [84, 85, 86, 87, 92, 93, 104, 107, 108];

/// Whether `node`'s `url` is a link target rather than the source of what it shows.
fn url_is_link(node: UINodeView<'_>) -> bool {
    !SOURCE_URL_NODE_TYPES.contains(&i32::from(node.r#type()))
        && !SOURCE_URL_SEMANTIC_TAGS.contains(&i32::from(node.semantic_tag()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_proto::{CssAlign, LayoutStyle, NodeType, PositionType, StackDirection, UINode};
    use protobuf::AsView as _;

    /// A collapsing header's container flags the node, so clients read the config only where
    /// the bit is set; a plain box stays clear.
    #[test]
    fn collapsing_headers_set_the_semantics_extras_flag() {
        let flags = |n: &UINode| compute_node_flags_and_typography(n.as_view(), None, false).0;
        let plain = UINode::new();
        assert_eq!(flags(&plain) & RENDER_FLAG_HAS_SEMANTICS_EXTRAS, 0);
        let mut header = UINode::new();
        header.collapsing_header_mut().set_snap(true);
        assert_ne!(flags(&header) & RENDER_FLAG_HAS_SEMANTICS_EXTRAS, 0);
    }

    /// `display: none` sets the bit clients check before they ask whether a node is hidden, on
    /// text and container nodes alike.
    #[test]
    fn display_none_sets_the_visibility_flag() {
        for ty in [NodeType::Box, NodeType::Stack, NodeType::Text] {
            let mut n = UINode::new();
            n.set_type(ty);
            for (display, hides) in [(CssDisplay::None, true), (CssDisplay::Flex, false)] {
                let mut ls = LayoutStyle::new();
                ls.set_display(display);
                let flags =
                    compute_node_flags_and_typography(n.as_view(), Some(ls.as_view()), false).0;
                assert_eq!(
                    flags & RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY != 0,
                    hides,
                    "{ty:?} {display:?}"
                );
            }
        }
    }

    /// Tags with an implicit accessibility role, and the ARIA attributes the native renderers
    /// announce, put the node on the accessibility path; generic tags keep it lean.
    #[test]
    fn implicit_roles_and_aria_attributes_set_the_a11y_flag() {
        let flags = |n: &UINode| compute_node_flags_and_typography(n.as_view(), None, false).0;
        let has_a11y = |n: &UINode| flags(n) & RENDER_FLAG_HAS_A11Y_PROPS != 0;
        for tag in [
            layout_proto::SemanticTag::Button,
            layout_proto::SemanticTag::Table,
            layout_proto::SemanticTag::Td,
            layout_proto::SemanticTag::Dialog,
            layout_proto::SemanticTag::Mark,
        ] {
            let mut n = UINode::new();
            n.set_semantic_tag(tag);
            assert!(has_a11y(&n), "{tag:?}");
        }
        for tag in [layout_proto::SemanticTag::Div, layout_proto::SemanticTag::Span] {
            let mut n = UINode::new();
            n.set_semantic_tag(tag);
            assert!(!has_a11y(&n), "{tag:?}");
        }
        let mut n = UINode::new();
        n.set_a11y_value_text("3 of 5");
        assert!(has_a11y(&n));
        let mut n = UINode::new();
        n.set_labels_node_id("email");
        assert!(has_a11y(&n));
        let mut n = UINode::new();
        n.table_cell_mut().set_row_span(2);
        assert!(has_a11y(&n));
    }

    #[test]
    fn css_font_family_code_marks_lists_of_only_names() {
        assert_eq!(resolve_css_font_family_code(b""), 0);
        assert_eq!(resolve_css_font_family_code(b"serif"), 2);
        // A generic family anywhere keeps its code: a platform without the name falls back to it.
        assert_eq!(resolve_css_font_family_code(b"'Roboto Mono', monospace"), 3);
        assert_eq!(resolve_css_font_family_code(b"Arial, sans-serif"), 1);
        // Only names: the host's font resolver may have one, else the default face.
        assert_eq!(resolve_css_font_family_code(b"CustomSans-Bold"), TYPO_FONT_FAMILY_NAMED);
        assert_eq!(
            resolve_css_font_family_code(b"\"Custom Sans\", Roboto"),
            TYPO_FONT_FAMILY_NAMED
        );
        assert_eq!(resolve_css_font_family_code(b" , "), 1);
        assert!(TYPO_FONT_FAMILY_NAMED as u64 <= TYPO_HI_FONT_FAMILY_MASK);
    }

    #[test]
    fn css_font_family_code_resolves_app_bundled_families_in_list_order() {
        // The registry is process-global: this is the only test that sets it, and it restores it.
        set_app_font_families(
            &["Brand Sans".to_string(), "Brand Mono".to_string(), "Brand Display".to_string()],
            Some("Brand Sans"),
            Some("brand mono"),
        );
        // The default families draw as the generic faces the app's faces replace.
        assert_eq!(resolve_css_font_family_code(b"'Brand Sans', system-ui, sans-serif"), 1);
        assert_eq!(resolve_css_font_family_code(b"\"BRAND MONO\", monospace"), 3);
        // Another bundled family wins over a later generic family: the platform resolves it.
        assert_eq!(resolve_css_font_family_code(b"Brand Display, serif"), TYPO_FONT_FAMILY_NAMED);
        // A generic family before it still wins, as in CSS.
        assert_eq!(resolve_css_font_family_code(b"serif, Brand Display"), 2);
        // Families the app does not bundle are unaffected.
        assert_eq!(resolve_css_font_family_code(b"Arial, sans-serif"), 1);
        set_app_font_families(&[], None, None);
        assert_eq!(resolve_css_font_family_code(b"Brand Display, serif"), 2);
    }

    fn styles() -> Vec<LayoutStyle> {
        let mut out = vec![LayoutStyle::new()];
        let mut s = LayoutStyle::new();
        s.width_mut().set_dp(12.0);
        s.height_mut().set_percentage(1.0);
        s.padding_mut().top_mut().set_dp(2.0);
        s.background_color_mut().set_argb(0xFF1E293B);
        s.radius_mut().top_left_mut().set_dp(2.0);
        out.push(s);
        let mut s = LayoutStyle::new();
        s.set_direction(StackDirection::Horizontal);
        s.set_align_items(CssAlign::Center);
        s.set_display(CssDisplay::Flex);
        s.set_position(PositionType::Absolute);
        s.set_flex_grow(1.0);
        s.text_style_mut().font_size_mut().set_dp(14.0);
        s.text_style_mut().set_font_weight(700);
        s.text_style_mut().color_mut().set_argb(0xFFFFFFFF);
        s.text_style_mut().set_max_lines(2);
        out.push(s);
        out
    }

    /// The style's contribution computed once ([`style_render_flags`]) and passed in gives the
    /// same flags and typography as deriving it per node.
    #[test]
    fn precomputed_style_flags_match_per_node_flags() {
        for style in styles() {
            for node_type in [NodeType::Box, NodeType::Stack, NodeType::Text, NodeType::Image] {
                for has_state_styles in [false, true] {
                    let mut node = UINode::new();
                    node.set_id("n");
                    node.set_type(node_type);
                    let ls = Some(style.as_view());
                    let expected =
                        compute_node_flags_and_typography(node.as_view(), ls, has_state_styles);
                    let hint = style_render_flags(style.as_view(), node_type);
                    assert_eq!(hint.is_none(), node_type == NodeType::Text);
                    let got = compute_node_flags_and_typography_with_style_flags(
                        node.as_view(),
                        ls,
                        has_state_styles,
                        hint,
                    );
                    assert_eq!(got, expected, "{node_type:?}");
                }
            }
        }
    }

    /// A link's `url` makes its node tappable; an image's `url` is its source and does not.
    #[test]
    fn only_a_link_url_makes_a_node_tappable() {
        let flags = |node_type: NodeType, tag: Option<layout_proto::SemanticTag>| {
            let mut node = UINode::new();
            node.set_id("n");
            node.set_type(node_type);
            node.set_url("/somewhere");
            if let Some(tag) = tag {
                node.set_semantic_tag(tag);
            }
            compute_node_flags_and_typography(node.as_view(), None, false).0
        };
        assert_ne!(flags(NodeType::Box, None) & RENDER_FLAG_HAS_TAP_OR_NAV, 0);
        assert_eq!(flags(NodeType::Image, None) & RENDER_FLAG_HAS_TAP_OR_NAV, 0);
        assert_eq!(flags(NodeType::Video, None) & RENDER_FLAG_HAS_TAP_OR_NAV, 0);
        let audio = flags(NodeType::Custom, Some(layout_proto::SemanticTag::Audio));
        assert_eq!(audio & RENDER_FLAG_HAS_TAP_OR_NAV, 0);
        // Its media still gets the lifecycle hook that loads it.
        assert_ne!(flags(NodeType::Image, None) & RENDER_FLAG_HAS_INTERNAL_LIFECYCLE, 0);
    }

    /// Types >= 33 do not fit the 5-bit field: they pack as CUSTOM (13) instead of wrapping onto
    /// another type (AUDIO = 33 used to read back as STACK).
    #[test]
    fn node_types_past_31_pack_as_custom() {
        let packed = |t: NodeType| {
            let mut node = UINode::new();
            node.set_type(t);
            let flags = compute_node_flags_and_typography(node.as_view(), None, false).0;
            (flags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK
        };
        assert_eq!(packed(NodeType::Stack), 1);
        assert_eq!(packed(NodeType::Custom), 13);
        assert_eq!(packed(NodeType::CameraView), 31);
        assert_eq!(packed(NodeType::Canvas), 29);
        for t in [
            NodeType::Audio,
            NodeType::Icon,
            NodeType::SegmentedControl,
            NodeType::AppBar,
            NodeType::DialogActions,
        ] {
            assert_eq!(packed(t), PACKED_NODE_TYPE_CUSTOM, "{t:?}");
            assert_eq!(packed_node_type(i32::from(t)), PACKED_NODE_TYPE_CUSTOM, "{t:?}");
        }
    }

    #[test]
    fn stack_layout_types() {
        for t in [NodeType::Stack, NodeType::AppBar, NodeType::DialogActions] {
            assert!(is_stack_layout(t), "{t:?}");
        }
        for t in [NodeType::Box, NodeType::Custom, NodeType::ScrollView, NodeType::Audio] {
            assert!(!is_stack_layout(t), "{t:?}");
        }
    }

    /// The typed built-ins are components: they read state (dependency scope) like `CUSTOM` /
    /// `NATIVE_VIEW`. None of them is an overlay: `DIALOG_ACTIONS` is a row inside a dialog
    /// and lays out (and lazy-scrolls) like a STACK; only typed `DIALOG` / `DRAWER` are.
    #[test]
    fn typed_builtins_are_components_and_not_overlays() {
        let flags = |t: NodeType| {
            let mut node = UINode::new();
            node.set_id("n_000000");
            node.set_type(t);
            compute_node_flags_and_typography(node.as_view(), None, false).0
        };
        for t in [
            NodeType::Audio,
            NodeType::Icon,
            NodeType::SegmentedControl,
            NodeType::AppBar,
            NodeType::DialogActions,
            NodeType::LazyView,
            NodeType::ErrorBoundary,
            NodeType::Screen,
            NodeType::Custom,
            NodeType::NativeView,
        ] {
            let f = flags(t);
            assert_ne!(f & RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE, 0, "{t:?}");
            assert_ne!(f & RENDER_FLAG_MAY_BE_INVALIDATED, 0, "{t:?}");
            assert_eq!(f & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE, 0, "{t:?}");
        }
        assert_eq!(flags(NodeType::Stack) & RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE, 0);
        assert_ne!(flags(NodeType::Dialog) & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE, 0);
        assert_ne!(flags(NodeType::Drawer) & RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE, 0);
        // A component's name is data: an overlay-sounding host component is not an overlay.
        let mut sheet = UINode::new();
        sheet.set_type(NodeType::Custom);
        sheet.set_custom_type("BottomSheet");
        assert!(!node_has_own_overlay_or_lifecycle(sheet.as_view(), None, 13));
    }
}
