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

package com.google.aetherux.render

import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.text.style.TextDirection
import dalvik.annotation.optimization.CriticalNative
import dalvik.annotation.optimization.FastNative

/**
 * Tree navigation over the arena-backed render tree.
 *
 * Hand-written counterpart to the generated [UpbNodeBridge]. Field reads follow `layout.proto` and
 * are generated; navigation is an API of the Rust `UpbNodeTree` and has no proto field to generate
 * from.
 *
 * Both longs in the calling convention are generation-tagged handles into native side tables, not
 * addresses. The viewport handle stops resolving once the viewport is closed and the node handle
 * stops resolving once the tree it was minted from has been replaced, so a stale handle makes the
 * call a no-op that answers with the field default rather than a read of freed memory.
 */
internal object UpbTreeBridge {
  @CriticalNative @JvmStatic external fun nativeTreeRoot(viewportHandle: Long): Long

  @CriticalNative @JvmStatic external fun nativeTreeNodeCount(viewportHandle: Long): Int

  @CriticalNative @JvmStatic external fun nativeTreeGeneration(viewportHandle: Long): Int

  /**
   * Revision of the published tree: 0 for a freshly loaded generation, +1 per applied data update.
   * Handles survive a revision change; they do not survive a generation change.
   */
  @CriticalNative @JvmStatic external fun nativeTreeRevision(viewportHandle: Long): Long

  /**
   * Whether data updates have left enough dead weight in the tree that the host should call
   * [nativeTreeCompact] at its next idle point.
   */
  @CriticalNative @JvmStatic external fun nativeTreeNeedsCompaction(viewportHandle: Long): Boolean

  /**
   * Rebuilds the tree into one fresh arena under a **new generation**: every handle becomes stale,
   * exactly as on a layout load. Never call this from the update path; it belongs at idle or at a
   * navigation boundary.
   */
  @JvmStatic external fun nativeTreeCompact(viewportHandle: Long): Boolean

  @CriticalNative
  @JvmStatic
  external fun nativeTreeChildCount(viewportHandle: Long, handle: Long): Int

  @CriticalNative
  @JvmStatic
  external fun nativeTreeChild(viewportHandle: Long, handle: Long, index: Int): Long

  @CriticalNative @JvmStatic external fun nativeTreeParent(viewportHandle: Long, handle: Long): Long

  @CriticalNative
  @JvmStatic
  external fun nativeTreeIndexInParent(viewportHandle: Long, handle: Long): Int

  @CriticalNative
  @JvmStatic
  external fun nativeTreeLoggedParent(viewportHandle: Long, handle: Long): Long

  @CriticalNative
  @JvmStatic
  external fun nativeTreeLoggedSiblingIndex(viewportHandle: Long, handle: Long): Int

  @CriticalNative
  @JvmStatic
  external fun nativeTreeIsValid(viewportHandle: Long, handle: Long): Boolean

  @CriticalNative
  @JvmStatic
  external fun nativeTreeHoverStyle(viewportHandle: Long, handle: Long): Long

  @CriticalNative
  @JvmStatic
  external fun nativeTreeActiveStyle(viewportHandle: Long, handle: Long): Long

  /**
   * `UpbNodeTree::state_style`: the handle whose style is the node's with active mask [mask] (any
   * OR of [STYLE_STATE_FOCUS], [STYLE_STATE_FOCUS_VISIBLE], [STYLE_STATE_HOVER],
   * [STYLE_STATE_PRESSED]), cumulative (hovered-and-pressed reads the cascade's hover+pressed
   * combo). The node itself for a mask it styles no state of.
   */
  @CriticalNative
  @JvmStatic
  external fun nativeTreeStateStyle(viewportHandle: Long, handle: Long, mask: Int): Long

  /** `UpbNodeTree::interaction_states`: the `STYLE_STATE_*` bits the node styles (0 when stale). */
  @CriticalNative
  @JvmStatic
  external fun nativeTreeInteractionStates(viewportHandle: Long, handle: Long): Int

  /**
   * One facet id of `UpbNodeTree::style_ref` ([facet] 0 = layout, 1 = text, 2 = paint) with active
   * mask [mask]. Equal ids mean equal resolved facets while the style table is loaded, so host
   * objects derived from a facet can be cached by its id. 0 is "no facet"; -1 when the node is
   * styled by its own `layout_style` (nothing to key by) or the handle is stale.
   */
  @CriticalNative
  @JvmStatic
  external fun nativeTreeStyleRef(viewportHandle: Long, handle: Long, mask: Int, facet: Int): Int

  /**
   * `AetherHostState::take_dirty_phases`: fills [outPhases] with the [STYLE_PHASE_LAYOUT] /
   * [STYLE_PHASE_TEXT] / [STYLE_PHASE_PAINT] bits of each of [handles] (handles a data update just
   * reported changed; unknown ones read as [STYLE_PHASE_ALL]) and forgets them. Returns the count
   * written, 0 on failure. Plain native: it takes arrays.
   */
  @JvmStatic
  external fun nativeTakeDirtyPhases(
    viewportHandle: Long,
    handles: LongArray,
    outPhases: ByteArray,
  ): Int

  @CriticalNative
  @JvmStatic
  external fun nativeTreeRenderFlags(viewportHandle: Long, handle: Long): Long

  @CriticalNative @JvmStatic external fun nativeTreeTypoLo(viewportHandle: Long, handle: Long): Long

  @CriticalNative @JvmStatic external fun nativeTreeTypoHi(viewportHandle: Long, handle: Long): Long

  /** `UpbNodeTree::edge_kinds`: the `EDGE_KIND_*` of every padding and margin edge, packed. */
  @CriticalNative
  @JvmStatic
  external fun nativeTreeEdgeKinds(viewportHandle: Long, handle: Long): Long

  @CriticalNative
  @JvmStatic
  external fun nativeTreeStylePresenceMask(viewportHandle: Long, handle: Long): Int

  /**
   * `UpbNodeTree::subtree_flat_mode`: 0 = flat pure, 1 = flat hybrid, 2 = Compose, for the whole
   * subtree of [handle]. 2 when the handle or viewport is stale.
   */
  @CriticalNative
  @JvmStatic
  external fun nativeGetSubtreeFlatMode(viewportHandle: Long, handle: Long): Int

  /**
   * `UpbNodeTree::subtree_flat_reasons`: the `FLAT_REASON_*` bits of the whole subtree of [handle]
   * (`FLAT_REASON_DOWNGRADED` is the sign bit); 0 when stale.
   */
  @CriticalNative
  @JvmStatic
  external fun nativeGetSubtreeFlatReasons(viewportHandle: Long, handle: Long): Int

  /**
   * `UpbNodeTree::takes_text_color_from`: 1 when [handle] takes its text color from [ancestor] (so
   * the ancestor's hover / pressed color reaches it), else 0.
   */
  @CriticalNative
  @JvmStatic
  external fun nativeTakesTextColorFrom(viewportHandle: Long, handle: Long, ancestor: Long): Int

  /**
   * `UpbNodeTree::text_color_transition_source`: the node whose text-color transition animates
   * [handle]'s color ([handle] or an ancestor it inherits its color from), or -1 when none.
   */
  @CriticalNative
  @JvmStatic
  external fun nativeTextColorTransitionSource(viewportHandle: Long, handle: Long): Long

  // @FastNative: the viewport lookup and the render-tree load are both
  // lock-free, and find_by_id is a hash-bucket probe rather than a scan, so the
  // work is bounded by one bucket. Not @CriticalNative only because it takes a
  // String, and a critical native gets no JNIEnv to read one with.
  @FastNative @JvmStatic external fun nativeTreeFindById(viewportHandle: Long, id: String): Long

  // Plain native: serializes the node's own fields -- never its children, which
  // the slot table owns -- and allocates a byte[] to hold them.
  @JvmStatic external fun nativeNodeProtoBytes(viewportHandle: Long, handle: Long): ByteArray?

  @JvmStatic external fun nativeNodeActionsBuffer(viewportHandle: Long, handle: Long): ByteArray?

  // The actions of one styled run (a packed span's run_ref), in the nativeNodeActionsBuffer format.
  @JvmStatic
  external fun nativeRunActionsBuffer(viewportHandle: Long, handle: Long, runRef: Int): ByteArray?

  @JvmStatic
  external fun nativeNodeStateBindingsBuffer(viewportHandle: Long, handle: Long): ByteArray?

  @JvmStatic
  external fun nativeNodeValidationRulesBuffer(viewportHandle: Long, handle: Long): ByteArray?

  @JvmStatic external fun nativeNodeSvgElementBuffer(viewportHandle: Long, handle: Long): ByteArray?

  // @FastNative: returns a packed IntArray of 8 ints per styled text span
  // ([start_utf16, end_utf16, fg_argb, bg_argb, font_size_bits, font_weight, style_flags,
  // run_ref]),
  // or null if the node has no styled runs or coalesced inline children.
  @FastNative
  @JvmStatic
  external fun nativeTreeTextSpans(viewportHandle: Long, handle: Long): IntArray?

  // @FastNative: packed spans of the node's truncation_indicator.styled_runs (same 8-int layout,
  // run_ref = PACKED_TEXT_SPAN_RUN_REF_INDICATOR | i), or null when it has none.
  @FastNative
  @JvmStatic
  external fun nativeTreeIndicatorTextSpans(viewportHandle: Long, handle: Long): IntArray?

  // @FastNative: returns the precomputed coalesced text string when a TEXT node's
  // inline TEXT children were coalesced into packed text spans, or null otherwise.
  @FastNative
  @JvmStatic
  external fun nativeTreeCoalescedText(viewportHandle: Long, handle: Long): String?

  // @CriticalNative: stamp of the coalesced text above (0 when none), minted each time the native
  // side rebuilds the string. Lets the handle-keyed Kotlin cache detect a rebuild without the
  // parent having been reported as changed.
  @CriticalNative
  @JvmStatic
  external fun nativeTreeCoalescedTextRev(viewportHandle: Long, handle: Long): Long

  // @CriticalNative, diagnostic only (benchmark structure counts): whether the node is a Stack
  // kept unflattened solely by its own padding, margin, or flex.
  @CriticalNative
  @JvmStatic
  external fun nativeTreeFlattenBlockedByChildBoxModel(viewportHandle: Long, handle: Long): Boolean

  @JvmStatic external fun nativeSetTemplateArchetypesEnabled(enabled: Boolean)

  @JvmStatic external fun nativeClearTemplateArchetypeCache()

  @JvmStatic
  external fun nativeRegisterFastTextFont(
    path: String,
    ttcIndex: Int,
    familyCode: Int,
    weight: Int,
    italic: Boolean,
    isFallback: Boolean,
  ): Int

  /**
   * Mirrors [PerfFlags.fastTextFontFallback] and the default locale list (comma separated BCP 47
   * tags) into FastText. Returns whether per-cluster font fallback is now on (the flag is set and
   * the platform font matcher, API 29+, is available).
   */
  @JvmStatic
  external fun nativeSetFastTextFontFallback(enabled: Boolean, localeTags: String): Boolean

  /**
   * Sets how FastText advances glyphs to match the platform `Paint` measurement: 0 rounded linear
   * advances, 1 FreeType hinted (grid-fitted at the integer ppem, as on devices), 2 linear.
   */
  @JvmStatic external fun nativeSetFastTextGlyphAdvanceMode(mode: Int)

  /**
   * The font file of FastText face [fontId] as `"<ttc index>\t<weight>\t<italic 0|1>\t<path>"`, or
   * null for an unknown id.
   */
  @JvmStatic external fun nativeFastTextFontFile(fontId: Int): String?

  /**
   * FastText's bidi level of each UTF-16 unit of [text] in a layout of direction [rtl] (UAX #9,
   * before rule L1), for comparison with the platform's bidi in tests.
   */
  @JvmStatic external fun nativeFastTextBidiLevels(text: String, rtl: Boolean): ByteArray?

  @CriticalNative
  @JvmStatic
  external fun nativeMeasureFastText(
    viewportHandle: Long,
    handle: Long,
    typoLo: Long,
    typoHi: Long,
    maxLines: Int,
    letterSpacingSp: Float,
    minWidthPx: Int,
    maxWidthPx: Int,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
  ): Long

  @CriticalNative
  @JvmStatic
  external fun nativeSetFastTextSolveContext(
    viewportHandle: Long,
    density: Float,
    fontScale: Float,
    enabled: Boolean,
  )

  // The `styled_runs` index of the run with actions under (xPx, yPx) in the node's cached
  // FastText layout, or -1 (`fast_text_hit_test` in the core).
  @CriticalNative
  @JvmStatic
  external fun nativeFastTextHitTest(
    viewportHandle: Long,
    handle: Long,
    xPx: Float,
    yPx: Float,
  ): Int

  @FastNative
  @JvmStatic
  external fun nativeFetchFastTextGlyphs(
    viewportHandle: Long,
    handle: Long,
    outRuns: IntArray,
    outGlyphs: IntArray,
    outPositions: FloatArray,
  ): Int

  // Plain native (walks whole item subtrees): fills outHashes[i] / outCounts[i] with the
  // structural fingerprint and node count of handles[i] (`UpbNodeTree::item_topology`) and
  // returns the number of entries written, or 0 on failure. The arrays belong to the caller.
  @JvmStatic
  external fun nativeTreeItemTopologies(
    viewportHandle: Long,
    handles: LongArray,
    outHashes: LongArray,
    outCounts: IntArray,
  ): Int

  // Plain native (walks the ScrollView's item list): the shared lazy-scroll plan of scrollView,
  // packed as `plan_lazy_scroll_packed` in core/src/lazy_scroll_host.rs documents, or null for a
  // closed viewport. hostOverrides: 1 = STACK builder overridden, 2 = EACH builder overridden.
  @JvmStatic
  external fun nativePlanLazyScroll(
    viewportHandle: Long,
    scrollView: Long,
    isVirtualized: Boolean,
    hostOverrides: Int,
    viewportWidthDp: Float,
    viewportHeightDp: Float,
  ): LongArray?

  @FastNative
  @JvmStatic
  external fun nativeSvgAnimationInfo(viewportHandle: Long, handle: Long): Long

  @JvmStatic
  external fun nativeEvalSvgDisplayList(
    viewportHandle: Long,
    handle: Long,
    targetWidth: Float,
    targetHeight: Float,
    tSec: Double,
    dtSec: Double,
    pointerX: Double,
    pointerY: Double,
    pointerDown: Boolean,
    isTrusted: Boolean,
  ): ByteArray?

  @JvmStatic external fun nativeCanvas2DInfo(viewportHandle: Long, handle: Long): ByteArray?

  @JvmStatic
  external fun nativeEvalCanvasDisplayList(
    viewportHandle: Long,
    handle: Long,
    width: Double,
    height: Double,
    dpr: Double,
    tSec: Double,
    dtSec: Double,
    pointerX: Double,
    pointerY: Double,
    pointerDown: Boolean,
    isTrusted: Boolean,
  ): ByteArray?

  @FastNative @JvmStatic external fun nativeSetCanvasAnimating(animating: Boolean)

  @FastNative @JvmStatic external fun nativeSetScriptThreadBoost(level: Int)

  @JvmStatic external fun nativeTakeCanvasDrawDurationsUs(): ByteArray?
}

internal const val TYPO_HI_FONT_WEIGHT_SHIFT = 32
internal const val TYPO_HI_FONT_WEIGHT_MASK = 0x3FFL
internal const val TYPO_HI_FONT_SIZE_KIND_SHIFT = 42
internal const val TYPO_HI_FONT_SIZE_KIND_MASK = 0x3L
internal const val TYPO_HI_LINE_HEIGHT_KIND_SHIFT = 44
internal const val TYPO_HI_LINE_HEIGHT_KIND_MASK = 0x3L
internal const val TYPO_HI_COLOR_KIND_SHIFT = 46
internal const val TYPO_HI_COLOR_KIND_MASK = 0x3L
internal const val TYPO_HI_FONT_STYLE_SHIFT = 48
internal const val TYPO_HI_FONT_STYLE_MASK = 0x3L
internal const val TYPO_HI_FONT_FAMILY_SHIFT = 50
internal const val TYPO_HI_FONT_FAMILY_MASK = 0x7L
/** `font_family` code of a list naming families but no generic one (`render_flags`). */
internal const val TYPO_FONT_FAMILY_NAMED = 5
internal const val TYPO_HI_TEXT_DECORATION_SHIFT = 53
internal const val TYPO_HI_TEXT_DECORATION_MASK = 0x3L
internal const val TYPO_HI_TEXT_ALIGN_SHIFT = 55
internal const val TYPO_HI_TEXT_ALIGN_MASK = 0x7L
internal const val TYPO_HI_TEXT_TRANSFORM_SHIFT = 58
internal const val TYPO_HI_TEXT_TRANSFORM_MASK = 0x3L
internal const val TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING = 1L shl 60
internal const val TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT = 1L shl 61
/** A TEXT node with a `class_expr`; mirrors `TYPO_FLAG_HAS_CLASS_EXPR` in render_flags. */
internal const val TYPO_FLAG_HAS_CLASS_EXPR = 1L shl 62
internal const val TYPO_FLAG_A11Y_HEADING_ONLY = 1L shl 63

/** Mirrors `PACKED_TEXT_SPAN_WORDS` in the core's `upb_node_tree.rs`. */
internal const val PACKED_TEXT_SPAN_INTS = 8
internal const val PACKED_TEXT_SPAN_FLAG_BOLD = 1 shl 0
internal const val PACKED_TEXT_SPAN_FLAG_ITALIC = 1 shl 1
internal const val PACKED_TEXT_SPAN_FLAG_UNDERLINE = 1 shl 2
internal const val PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH = 1 shl 3
internal const val PACKED_TEXT_SPAN_FLAG_MONOSPACE = 1 shl 4
internal const val PACKED_TEXT_SPAN_FLAG_SMALL = 1 shl 5
internal const val PACKED_TEXT_SPAN_FLAG_SUB = 1 shl 6
internal const val PACKED_TEXT_SPAN_FLAG_SUP = 1 shl 7
internal const val PACKED_TEXT_SPAN_FLAG_CODE_PILL = 1 shl 8
internal const val PACKED_TEXT_SPAN_FLAG_MARK_PILL = 1 shl 9
internal const val PACKED_TEXT_SPAN_FLAG_LINK = 1 shl 10
internal const val PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT = 11
internal const val PACKED_TEXT_SPAN_DECORATION_STYLE_MASK = 0x7
internal const val PACKED_TEXT_SPAN_FLAG_ATTACHMENT = 1 shl 14
internal const val PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS = 1 shl 15
internal const val PACKED_TEXT_SPAN_FLAG_ROUNDED_BG = 1 shl 16
internal const val PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS = 1 shl 17
/**
 * The run's axes go beyond `wght` / `ital` / `slnt` (which the core folds onto weight / italic).
 */
internal const val PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE = 1 shl 18
/** The run has a `letter_spacing` (read it by run ref). */
internal const val PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING = 1 shl 19
/** The run has a `font_family` (read it by run ref). */
internal const val PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY = 1 shl 30
internal const val PACKED_TEXT_SPAN_RADIUS_SHIFT = 20
internal const val PACKED_TEXT_SPAN_RADIUS_MASK = 0x3FF
/** Word 7 of a packed span: the index of its `styled_runs` entry, or this for a coalesced child. */
internal const val PACKED_TEXT_SPAN_RUN_REF_NONE = -1
/** Run-ref bit for an index into `truncation_indicator.styled_runs` (FastText hit tests only). */
internal const val PACKED_TEXT_SPAN_RUN_REF_INDICATOR = Int.MIN_VALUE

internal const val STYLE_MASK_LAYOUT_STYLE = 1 shl 0
internal const val STYLE_MASK_PADDING = 1 shl 1
internal const val STYLE_MASK_MARGIN = 1 shl 2
internal const val STYLE_MASK_BORDER = 1 shl 3
internal const val STYLE_MASK_RADIUS = 1 shl 4
internal const val STYLE_MASK_OUTLINE = 1 shl 5
internal const val STYLE_MASK_TEXT_STYLE = 1 shl 6
internal const val STYLE_MASK_INSET = 1 shl 7
internal const val STYLE_MASK_TRANSFORM = 1 shl 8
internal const val STYLE_MASK_BORDER_SIDES = 1 shl 9
internal const val STYLE_MASK_BACKGROUND_GRADIENT = 1 shl 10
internal const val STYLE_MASK_ANIMATION = 1 shl 11

// Precomputed 64-bit node trait and style-presence flags stored on `NodeSlot.render_flags` in Rust
// and fetched in a single `@CriticalNative` call via [UpbTreeBridge.nativeTreeRenderFlags].
internal const val RENDER_FLAG_STYLE_PADDING = 1L shl 0
internal const val RENDER_FLAG_STYLE_MARGIN = 1L shl 1
internal const val RENDER_FLAG_STYLE_RADIUS = 1L shl 2
internal const val RENDER_FLAG_STYLE_BORDER = 1L shl 3
internal const val RENDER_FLAG_STYLE_BORDER_SIDES = 1L shl 4
internal const val RENDER_FLAG_STYLE_OUTLINE = 1L shl 5
internal const val RENDER_FLAG_STYLE_BOX_SHADOWS = 1L shl 6
internal const val RENDER_FLAG_STYLE_TRANSFORM = 1L shl 7
internal const val RENDER_FLAG_STYLE_INSET = 1L shl 8
internal const val RENDER_FLAG_STYLE_TEXT_STYLE = 1L shl 9
internal const val RENDER_FLAG_STYLE_BACKGROUND_GRADIENT = 1L shl 10

internal const val RENDER_FLAG_HAS_SIZE_CONSTRAINTS = 1L shl 11
internal const val RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX = 1L shl 12
internal const val RENDER_FLAG_HAS_BACKGROUND_COLOR = 1L shl 13
internal const val RENDER_FLAG_HAS_OPACITY = 1L shl 14
internal const val RENDER_FLAG_HAS_Z_INDEX = 1L shl 15
internal const val RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT = 1L shl 16
internal const val RENDER_FLAG_IS_OVERFLOW_HIDDEN = 1L shl 17
internal const val RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION = 1L shl 18
internal const val RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE = 1L shl 19
internal const val RENDER_FLAG_HAS_TAP_OR_NAV = 1L shl 20
internal const val RENDER_FLAG_HAS_GESTURES_OR_DRAG = 1L shl 21
internal const val RENDER_FLAG_HAS_A11Y_PROPS = 1L shl 22
internal const val RENDER_FLAG_HAS_REACTIVE_BINDINGS = 1L shl 23
internal const val RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE = 1L shl 24
internal const val RENDER_FLAG_IS_PLAIN_STATIC_TEXT = 1L shl 25
internal const val RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY = 1L shl 26
internal const val RENDER_FLAG_HAS_CONTAINER_LAYOUT = 1L shl 27
internal const val RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY = 1L shl 28
internal const val RENDER_FLAG_MAY_READ_LOCAL_STORE = 1L shl 29
internal const val RENDER_FLAG_HAS_INTERNAL_LIFECYCLE = 1L shl 30
internal const val RENDER_FLAG_IS_VOID_ELEMENT = 1L shl 31
internal const val RENDER_FLAG_HAS_ACTIONS = 1L shl 32
internal const val RENDER_FLAG_HAS_SEMANTICS_EXTRAS = 1L shl 33
internal const val RENDER_FLAG_HAS_LAYOUT_STYLE = 1L shl 34
internal const val RENDER_FLAG_HAS_ANIMATION = 1L shl 35
internal const val RENDER_FLAG_HAS_CLASS_SELECTORS = 1L shl 36
internal const val RENDER_FLAG_HAS_LOGGING = 1L shl 37

/**
 * Subtree-aggregated: set when this node or any node in its child run below it is a non-key-gated
 * or statically open overlay (DIALOG / DRAWER, overlay-named custom type), uses `position: fixed`,
 * or has mount lifecycle (`onAppear` / `onDisappear`). Inline media (`VIDEO`, `CAMERA_VIEW`),
 * animations, and closed state-key-gated section dialogs/drawers do not set this bit. Style
 * variants do not contribute. Kept exact across edits by the core. Mirrors
 * `RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE` in `core/src/upb_node_tree.rs`.
 */
internal const val RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE = 1L shl 38

/**
 * Set on a `STACK` slot when it is the sole child of an eligible `BOX` and carries only layout
 * container properties (`direction`, `gap`, `align_items`, `justify_content`), so the `BOX` builder
 * can fuse the `Box -> Stack` pair into a single `Row` or `Column`. Mirrors
 * `RENDER_FLAG_FLATTENABLE` in `core/src/upb_node_tree.rs`.
 */
internal const val RENDER_FLAG_FLATTENABLE = 1L shl 39

/**
 * Set on a slot that may be targeted by a per-node reactive update, class re-cascade, or tree patch
 * (`rememberNodeVersion` on Android Compose). Static nodes whose `id` is empty or
 * compiler-generated `node_<digits>` leave this bit clear. Mirrors `RENDER_FLAG_MAY_BE_INVALIDATED`
 * in `core/src/upb_node_tree.rs`.
 */
internal const val RENDER_FLAG_MAY_BE_INVALIDATED = 1L shl 40
internal const val RENDER_FLAG_HAS_EXPLICIT_WIDTH = 1L shl 41
internal const val RENDER_FLAG_HAS_EXPLICIT_HEIGHT = 1L shl 42
internal const val RENDER_FLAG_HAS_MIN_MAX_WIDTH = 1L shl 43
internal const val RENDER_FLAG_HAS_MIN_MAX_HEIGHT = 1L shl 44
internal const val RENDER_FLAG_IS_HORIZONTAL_STACK = 1L shl 45
internal const val RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS = 1L shl 46
internal const val RENDER_FLAG_HAS_ALIGN_SELF = 1L shl 47
internal const val RENDER_FLAG_HAS_JUSTIFY_CONTENT = 1L shl 48
internal const val RENDER_FLAG_HAS_GAP = 1L shl 49
internal const val RENDER_FLAG_HAS_FLEX_WRAP = 1L shl 50
internal const val RENDER_FLAG_NODE_TYPE_SHIFT = 51
internal const val RENDER_FLAG_NODE_TYPE_MASK = 0x1FL
internal const val RENDER_FLAG_TEXT_HAS_FONT_SIZE = 1L shl 56
internal const val RENDER_FLAG_TEXT_HAS_COLOR = 1L shl 57
internal const val RENDER_FLAG_TEXT_HAS_FONT_WEIGHT = 1L shl 58
internal const val RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN = 1L shl 59
internal const val RENDER_FLAG_TEXT_HAS_EXTRAS = 1L shl 60
internal const val RENDER_FLAG_IS_FULL_WIDTH = 1L shl 61
internal const val RENDER_FLAG_HAS_ASPECT_RATIO = 1L shl 62
internal const val RENDER_FLAG_HAS_ABSOLUTE_CHILD = 1L shl 63

internal inline fun renderFlagsNodeType(renderFlags: Long): ClientNodeType {
  val code = ((renderFlags ushr RENDER_FLAG_NODE_TYPE_SHIFT) and RENDER_FLAG_NODE_TYPE_MASK).toInt()
  if (code == 29) return ClientNodeType.CANVAS
  return code.toClientNodeType()
}

/**
 * [node]'s type from its render flags, exact for every `NodeType`. The 5-bit packed field holds
 * `NODE_TYPE_CUSTOM` (13) both for CUSTOM nodes and for every type `>= 33` (AUDIO, ICON,
 * SEGMENTED_CONTROL, APP_BAR, DIALOG_ACTIONS; `core/render_flags`), so only a packed CUSTOM pays
 * the read of the node's own `type`.
 */
@Suppress("NOTHING_TO_INLINE")
internal inline fun renderFlagsNodeType(
  renderFlags: Long,
  node: UpbNode,
  vp: Long,
): ClientNodeType {
  val packed = renderFlagsNodeType(renderFlags)
  return if (packed == ClientNodeType.CUSTOM) node.nodeTypeVal(vp) else packed
}

/** Sentinel handle for an absent/invalid `UpbNode` without boxing `UpbNode?`. */
internal const val INVALID_NODE_HANDLE = -1L

/** Unboxed invalid `UpbNode` sentinel (`UpbNode(-1L)`). */
internal val INVALID_UPB_NODE = UpbNode(INVALID_NODE_HANDLE)

/**
 * Returns `true` when [id] is a compiler-generated `n_<6 base62 chars>` auto-ID (e.g. `"n_000000"`,
 * `"n_4F9aZ1"`, or repeater-expanded `"each_0:k1:n_4F9aZ1"`), matching `is_compiler_auto_id` in
 * `core/render_flags/src/lib.rs`.
 */
internal fun isCompilerAutoId(id: String): Boolean {
  val len = id.length
  val start = id.lastIndexOf(':') + 1
  if (len - start != 8 || id[start] != 'n' || id[start + 1] != '_') return false
  for (i in (start + 2) until len) {
    val ch = id[i]
    val isAlnum = (ch >= '0' && ch <= '9') || (ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z')
    if (!isAlnum) return false
  }
  return true
}

/**
 * Mask of every flag that can cause `RenderComposeNodeInternal` to attach a node-level modifier,
 * launch a lifecycle/animation effect, or provide a subtree `CompositionLocal` (`LocalInert` or
 * `LocalLayoutDirection`). When `(renderFlags and RENDER_FLAG_ANY_DECORATION_MASK) == 0L` and
 * `!LocalInert.current`, `RenderComposeNodeInternal` bypasses the modifier assembly pipeline and
 * dispatches directly to the component builder.
 */
internal const val RENDER_FLAG_ANY_DECORATION_MASK =
  RENDER_FLAG_STYLE_PADDING or
    RENDER_FLAG_STYLE_MARGIN or
    RENDER_FLAG_STYLE_RADIUS or
    RENDER_FLAG_STYLE_BORDER or
    RENDER_FLAG_STYLE_BORDER_SIDES or
    RENDER_FLAG_STYLE_OUTLINE or
    RENDER_FLAG_STYLE_BOX_SHADOWS or
    RENDER_FLAG_STYLE_TRANSFORM or
    RENDER_FLAG_STYLE_INSET or
    RENDER_FLAG_STYLE_BACKGROUND_GRADIENT or
    RENDER_FLAG_HAS_SIZE_CONSTRAINTS or
    RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX or
    RENDER_FLAG_HAS_BACKGROUND_COLOR or
    RENDER_FLAG_HAS_OPACITY or
    RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT or
    RENDER_FLAG_IS_OVERFLOW_HIDDEN or
    RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION or
    RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE or
    RENDER_FLAG_HAS_TAP_OR_NAV or
    RENDER_FLAG_HAS_GESTURES_OR_DRAG or
    RENDER_FLAG_HAS_A11Y_PROPS or
    RENDER_FLAG_HAS_INTERNAL_LIFECYCLE or
    RENDER_FLAG_IS_VOID_ELEMENT or
    RENDER_FLAG_HAS_ACTIONS or
    RENDER_FLAG_HAS_SEMANTICS_EXTRAS or
    RENDER_FLAG_HAS_ANIMATION or
    RENDER_FLAG_HAS_LOGGING

/**
 * Refined decoration mask for `RenderComposeNodeLean` (`PerfFlags.leanComposeNode`): excludes
 * parent-applied layout traits (`flex_grow`, `flex_shrink`, `align_self`, `z_index`) that set
 * [RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX] or [RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT] without adding
 * any node-own modifier in `RenderComposeNodeInternal`.
 */
internal const val RENDER_FLAG_LEAN_DECORATION_MASK =
  RENDER_FLAG_STYLE_PADDING or
    RENDER_FLAG_STYLE_MARGIN or
    RENDER_FLAG_STYLE_RADIUS or
    RENDER_FLAG_STYLE_BORDER or
    RENDER_FLAG_STYLE_BORDER_SIDES or
    RENDER_FLAG_STYLE_OUTLINE or
    RENDER_FLAG_STYLE_BOX_SHADOWS or
    RENDER_FLAG_STYLE_TRANSFORM or
    RENDER_FLAG_STYLE_INSET or
    RENDER_FLAG_STYLE_BACKGROUND_GRADIENT or
    RENDER_FLAG_HAS_SIZE_CONSTRAINTS or
    RENDER_FLAG_HAS_ASPECT_RATIO or
    RENDER_FLAG_HAS_BACKGROUND_COLOR or
    RENDER_FLAG_HAS_OPACITY or
    RENDER_FLAG_IS_OVERFLOW_HIDDEN or
    RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION or
    RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE or
    RENDER_FLAG_HAS_TAP_OR_NAV or
    RENDER_FLAG_HAS_GESTURES_OR_DRAG or
    RENDER_FLAG_HAS_A11Y_PROPS or
    RENDER_FLAG_HAS_INTERNAL_LIFECYCLE or
    RENDER_FLAG_IS_VOID_ELEMENT or
    RENDER_FLAG_HAS_ACTIONS or
    RENDER_FLAG_HAS_SEMANTICS_EXTRAS or
    RENDER_FLAG_HAS_ANIMATION or
    RENDER_FLAG_HAS_LOGGING

/**
 * Subset of [RENDER_FLAG_LEAN_DECORATION_MASK] that requires composable effects, interaction state,
 * gesture detectors, semantics, or void-element short-circuiting in
 * `RenderComposeNodeDecoratedBody`. Nodes whose decoration bits are outside this mask (pure
 * visual/box-model modifiers: padding, margin, size, background, gradient, border, border-sides,
 * radius, shadow, outline, overflow clip, static opacity/transform, aspect ratio, inset) build
 * their `Modifier` chain directly via `buildLeanVisualModifier` without entering a separate
 * `@Composable` scope or paying for unused Compose slot-table replace groups.
 */
internal const val RENDER_FLAG_LEAN_COMPLEX_DECORATION_MASK =
  RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION or
    RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE or
    RENDER_FLAG_HAS_TAP_OR_NAV or
    RENDER_FLAG_HAS_GESTURES_OR_DRAG or
    RENDER_FLAG_HAS_A11Y_PROPS or
    RENDER_FLAG_HAS_INTERNAL_LIFECYCLE or
    RENDER_FLAG_IS_VOID_ELEMENT or
    RENDER_FLAG_HAS_ACTIONS or
    RENDER_FLAG_HAS_SEMANTICS_EXTRAS or
    RENDER_FLAG_HAS_ANIMATION or
    RENDER_FLAG_HAS_LOGGING

internal object UpbBridge {
  @JvmStatic fun rootNode(vp: Long): UpbNode = UpbNode(UpbTreeBridge.nativeTreeRoot(vp))

  /**
   * Serialized `UINode` for one arena node, or null if either handle is stale.
   *
   * This used to be three layers deep. The native was declared above but missing from the Rust
   * registration table, so every call threw `UnsatisfiedLinkError` and a `catch (_: Throwable)` on
   * this hot path turned it into a fall-through -- to a lookup by authored id, and behind that to a
   * full Java-side mirror of the tree walked by replicated BFS ordering.
   *
   * All of it is gone. The native is registered, and `JNI_OnLoad` now returns `JNI_ERR` if any
   * native fails to register, so `System.loadLibrary` throws at load time and an unregistered
   * native cannot reach a device. There is nothing left to fall back to, and catching `Throwable`
   * here would only convert a real bug into a silently absent node.
   */
  @JvmStatic
  fun nativeNodeProtoBytes(vp: Long, handle: Long): ByteArray? {
    if (vp == 0L || handle == -1L) return null
    return UpbTreeBridge.nativeNodeProtoBytes(vp, handle)
  }
}

/**
 * The active viewport for the composition below this point.
 *
 * The `Long` is a generation-tagged viewport handle into a native side table, not an address. It
 * keeps the `...Ptr` name only because renaming it would have to touch every `@Composable` that
 * reads it in `AetherHost.kt`, `ComponentRegistry.kt` and `UpbSliceRenderer.kt`.
 */
val LocalViewportHandle = compositionLocalOf { 0L }

/**
 * Inherited BCP 47 locale list (`sys.locale`, `UIScreen.language_tag`, or ancestor
 * `UINode.language_tag`) for subtree text shaping and glyph selection when a descendant node does
 * not specify its own `language_tag`.
 */
val LocalAetherLocaleList = compositionLocalOf<LocaleList?> { null }

/**
 * Inherited text direction override (`TextDirection.Content` when an ancestor has
 * `LayoutDirection.LAYOUT_DIRECTION_AUTO` / `dir="auto"`).
 */
val LocalAetherTextDirection = compositionLocalOf<TextDirection?> { null }

/**
 * Maps a node handle's tree generation back to the viewport that owns it, so [resolveVp] works
 * outside `@Composable` scopes.
 *
 * A node handle carries the generation of the tree it was minted from in its high 32 bits, which is
 * enough to name the one viewport that can still read it. [activeViewportHandle] is the last
 * viewport registered, consulted only when the map has not seen that generation yet.
 *
 * Both hold viewport *handles*: table indices with a generation tag. They used to hold raw
 * addresses, which made them worse than merely unbounded -- the allocator reuses addresses, so a
 * viewport that happened to land where a closed one had been silently inherited the closed one's
 * entries. Both are now emptied for a viewport by [unregisterViewportHandle].
 */
@Volatile internal var activeViewportHandle: Long = 0L
@Volatile internal var activeViewportGeneration: Int = 0

internal val viewportHandleByTreeGeneration = java.util.concurrent.ConcurrentHashMap<Int, Long>()

/**
 * Records [handle] as the owner of the tree generation it currently holds.
 *
 * Call on create and after every layout load, since a load bumps the tree generation and every
 * handle minted after it carries the new one.
 */
fun registerViewportHandle(handle: Long) {
  if (handle == 0L) return
  val prevActive = activeViewportHandle
  val prevGen = activeViewportGeneration
  val gen = UpbTreeBridge.nativeTreeGeneration(handle)
  activeViewportHandle = handle
  activeViewportGeneration = gen
  if (gen == 0) return
  if ((prevActive == 0L || prevActive == handle) && viewportHandleByTreeGeneration.isEmpty()) {
    return
  }
  if (prevActive != 0L && prevActive != handle && prevGen != 0) {
    viewportHandleByTreeGeneration[prevGen] = prevActive
  }
  // Evict this viewport's superseded generations instead of accumulating one
  // entry per layout load for the life of the process. Nothing resolvable is
  // dropped: the arena already rejects node handles from a superseded
  // generation, so keeping the entry could only hand back a viewport that
  // would then refuse the read.
  val entries = viewportHandleByTreeGeneration.entries.iterator()
  while (entries.hasNext()) {
    val entry = entries.next()
    if (entry.value == handle && entry.key != gen) entries.remove()
  }
  viewportHandleByTreeGeneration[gen] = handle
}

/**
 * Records [handle] as the owner of the tree generation it holds without overwriting
 * [activeViewportHandle].
 *
 * Used when an outgoing screen snapshots its `UpbNodeTree` before the live `AetherHostState`
 * installs the incoming screen's tree: the incoming load calls [registerViewportHandle] on the live
 * viewport handle (whose eviction loop only removes entries where `entry.value == liveHandle`), so
 * `viewportHandleByTreeGeneration[oldGen]` remains mapped to [handle] until the outgoing screen's
 * transition completes and [unregisterViewportHandle] removes it.
 */
internal fun registerSnapshotViewportHandle(handle: Long) {
  if (handle == 0L) return
  val gen = UpbTreeBridge.nativeTreeGeneration(handle)
  if (gen == 0) return
  viewportHandleByTreeGeneration[gen] = handle
}

/**
 * Forgets every registration for [handle]. Call from `AetherHostState.close()` before the native
 * handle is released.
 *
 * Nothing used to clear these, so [activeViewportHandle] went on naming a closed viewport
 * indefinitely and [resolveVp] went on handing it out. A composable that outlived the close -- one
 * recomposition is enough -- read through it. While the value was a raw address, that was a
 * use-after-free reachable from ordinary recomposition; the native side fails closed on a stale
 * handle now, but leaving the entries would still let a node resolve to an unrelated live viewport
 * and read that tree's node at the same index.
 */
internal fun unregisterViewportHandle(handle: Long) {
  if (handle == 0L) return
  if (activeViewportHandle == handle) {
    activeViewportHandle = 0L
    activeViewportGeneration = 0
  }
  if (viewportHandleByTreeGeneration.isEmpty()) return
  val entries = viewportHandleByTreeGeneration.entries.iterator()
  while (entries.hasNext()) {
    if (entries.next().value == handle) entries.remove()
  }
}

/**
 * The viewport handle that can still read this node, or 0 if none can.
 *
 * 0 is an answer, not a failure: every native treats it as "no viewport" and returns the field
 * default. This used to end in an unconditional `return active` after the generation check had
 * already failed, so a node whose generation matched no live viewport was read against whatever
 * viewport was registered last. An arena index is just an index, so that read did not fail -- it
 * returned a different node's field.
 */
fun UpbNode.resolveVp(): Long {
  // An invalid node handle is rejected by every native whatever viewport it is
  // paired with, so which viewport comes back here cannot matter.
  val active = activeViewportHandle
  if (!isValid) return active
  val gen = (handle ushr 32).toInt()
  if (active != 0L && activeViewportGeneration == gen) {
    return active
  }
  if (!viewportHandleByTreeGeneration.isEmpty()) {
    viewportHandleByTreeGeneration[gen]?.let {
      return it
    }
  }
  if (active != 0L && UpbTreeBridge.nativeTreeGeneration(active) == gen) {
    activeViewportGeneration = gen
    return active
  }
  return 0L
}

/** Handle of the render tree's root, or an invalid node if there is no tree. */
fun upbRoot(vp: Long): UpbNode = UpbNode(UpbTreeBridge.nativeTreeRoot(vp))

/** Resolves an authored node id, or an invalid node if it is not present. */
fun upbFindById(vp: Long, id: String): UpbNode = UpbNode(UpbTreeBridge.nativeTreeFindById(vp, id))

/** Number of children. */
fun UpbNode.childCount(vp: Long): Int = UpbTreeBridge.nativeTreeChildCount(vp, handle)

/** The `index`th child, or an invalid node if out of range. */
fun UpbNode.child(vp: Long, index: Int): UpbNode =
  UpbNode(UpbTreeBridge.nativeTreeChild(vp, handle, index))

/** The parent, or an invalid node for the root. */
fun UpbNode.parent(vp: Long): UpbNode = UpbNode(UpbTreeBridge.nativeTreeParent(vp, handle))

/**
 * 0-based index of this node within its parent's contiguous child run, or `-1` if this node is the
 * root or invalid.
 */
fun UpbNode.indexInParent(vp: Long): Int = UpbTreeBridge.nativeTreeIndexInParent(vp, handle)

/** Nearest ancestor carrying `RENDER_FLAG_HAS_LOGGING`, or an invalid node if top-level. */
fun UpbNode.loggedParent(vp: Long): UpbNode =
  UpbNode(UpbTreeBridge.nativeTreeLoggedParent(vp, handle))

/** 0-based index of this node among direct logged children of [loggedParent], or `-1`. */
fun UpbNode.loggedSiblingIndex(vp: Long): Int =
  UpbTreeBridge.nativeTreeLoggedSiblingIndex(vp, handle)

/** Whether this handle still resolves against the viewport's current tree. */
fun UpbNode.resolves(vp: Long): Boolean = UpbTreeBridge.nativeTreeIsValid(vp, handle)

/** Children in order. Materialises handles only, not nodes. */
inline fun UpbNode.forEachChild(vp: Long, action: (UpbNode) -> Unit) {
  val n = childCount(vp)
  for (i in 0 until n) {
    action(child(vp, i))
  }
}

/** This node's hover style, or an invalid node if it declares none. */
fun UpbNode.hoverStyle(vp: Long): UpbNode = UpbNode(UpbTreeBridge.nativeTreeHoverStyle(vp, handle))

/** This node's active (pressed) style, or an invalid node if it declares none. */
fun UpbNode.activeStyle(vp: Long): UpbNode =
  UpbNode(UpbTreeBridge.nativeTreeActiveStyle(vp, handle))

/** `StyleSet.interaction_states` bits; an active mask is any OR of them. */
const val STYLE_STATE_FOCUS = 1
const val STYLE_STATE_FOCUS_VISIBLE = 2
const val STYLE_STATE_HOVER = 4
const val STYLE_STATE_PRESSED = 8

/** Dirty phases of a changed node ([UpbTreeBridge.nativeTakeDirtyPhases]). */
const val STYLE_PHASE_LAYOUT = 1
const val STYLE_PHASE_TEXT = 2
const val STYLE_PHASE_PAINT = 4
const val STYLE_PHASE_ALL = 7

/** Facet selectors of [UpbTreeBridge.nativeTreeStyleRef]. */
const val STYLE_FACET_LAYOUT = 0
const val STYLE_FACET_TEXT = 1
const val STYLE_FACET_PAINT = 2

/** The `STYLE_STATE_*` bits this node styles: the interaction states worth tracking for it. */
fun UpbNode.interactionStates(vp: Long): Int =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeInteractionStates(vp, handle) else 0

/**
 * The node whose style is this node's with active mask [mask], cumulative; this node itself when
 * [mask] is 0 or names no state it styles.
 */
fun UpbNode.stateStyle(vp: Long, mask: Int): UpbNode =
  if (mask == 0 || !isValid || vp == 0L) this
  else UpbNode(UpbTreeBridge.nativeTreeStateStyle(vp, handle, mask))

/**
 * Paint facet id of this node with active mask [mask]; 0 for none, -1 when its own style replaces
 * the paint facet (a paint style override or a resolved direction).
 */
fun UpbNode.paintFacetId(vp: Long, mask: Int = 0): Int =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeStyleRef(vp, handle, mask, STYLE_FACET_PAINT)
  else -1

/**
 * Layout facet id of this node with active mask [mask]; 0 for none, -1 when its own style replaces
 * the layout facet (a layout style override or a resolved direction).
 */
fun UpbNode.layoutFacetId(vp: Long, mask: Int = 0): Int =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeStyleRef(vp, handle, mask, STYLE_FACET_LAYOUT)
  else -1

/**
 * Precomputed 64-bit `RENDER_FLAG_*` bitmask for this node, read in a single `@CriticalNative` call
 * from `NodeSlot.render_flags` without traversing UPB submessages on the UI thread.
 */
fun UpbNode.renderFlags(vp: Long = resolveVp()): Long =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L

/** Low 64-bit word (`typo_lo`) of this node's precomputed scalar typography layout. */
fun UpbNode.typoLo(vp: Long = resolveVp()): Long =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeTypoLo(vp, handle) else 0L

/** High 64-bit word (`typo_hi`) of this node's precomputed scalar typography layout. */
fun UpbNode.typoHi(vp: Long = resolveVp()): Long =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeTypoHi(vp, handle) else 0L

/** `FLAT_REASON_*` bits from `core/src/upb_node_tree.rs`. */
const val FLAT_REASON_NODE_TYPE_INPUT_CONTROL = 1 shl 0
const val FLAT_REASON_NODE_TYPE_SCROLL = 1 shl 1
const val FLAT_REASON_OVERLAY = 1 shl 2
const val FLAT_REASON_LIFECYCLE = 1 shl 3
const val FLAT_REASON_ANIMATION = 1 shl 4
const val FLAT_REASON_GESTURE = 1 shl 5
const val FLAT_REASON_TRANSFORM = 1 shl 6
const val FLAT_REASON_LOGGING = 1 shl 7
const val FLAT_REASON_HYBRID_UNSIZED = 1 shl 8
const val FLAT_REASON_HYBRID_TOO_MANY = 1 shl 9
const val FLAT_REASON_UNKNOWN_TYPE = 1 shl 10
const val FLAT_REASON_CLIENT_TEXT = 1 shl 11
const val FLAT_REASON_NODE_TYPE_STRUCTURAL = 1 shl 12
const val FLAT_REASON_UNSOLVABLE_DISPLAY = 1 shl 13
const val FLAT_REASON_DOWNGRADED = 1 shl 31

/**
 * Precomputed subtree flat-canvas mode (`FLAT_MODE_PURE = 0`, `FLAT_MODE_HYBRID = 1`,
 * `FLAT_MODE_COMPOSE = 2`) for the subtree rooted at this node, or `FLAT_MODE_COMPOSE (2)` when
 * stale.
 */
fun UpbNode.subtreeFlatMode(vp: Long = resolveVp()): Int =
  if (isValid && vp != 0L) UpbTreeBridge.nativeGetSubtreeFlatMode(vp, handle) else FLAT_MODE_COMPOSE

/**
 * Precomputed `FLAT_REASON_*` bitmask for the subtree rooted at this node (`FLAT_REASON_DOWNGRADED`
 * is the sign bit `1 shl 31`), or `0` when `FLAT_PURE` or stale.
 */
fun UpbNode.subtreeFlatReasons(vp: Long = resolveVp()): Int =
  if (isValid && vp != 0L) UpbTreeBridge.nativeGetSubtreeFlatReasons(vp, handle) else 0

/**
 * Whether this `TEXT` node takes its color from the node with id [ancestorId]: its own color unset
 * and no node between them setting one, so the ancestor's hover / pressed color reaches it (CSS
 * inheritance).
 */
fun UpbNode.takesTextColorFrom(ancestorId: String, vp: Long = resolveVp()): Boolean {
  if (!isValid || vp == 0L) return false
  val ancestor = upbFindById(vp, ancestorId)
  return ancestor.isValid &&
    UpbTreeBridge.nativeTakesTextColorFrom(vp, handle, ancestor.handle) != 0
}

/**
 * The node whose `color` transition track (STATE_SEMANTICS.md §17.3) animates the color this node
 * draws: itself, or the ancestor it inherits its color from when that ancestor has the track (CSS
 * `color` inheritance). `null` when none.
 */
fun UpbNode.textColorTransitionSource(vp: Long = resolveVp()): UpbNode? {
  if (!isValid || vp == 0L) return null
  val source = UpbTreeBridge.nativeTextColorTransitionSource(vp, handle)
  return if (source < 0L) null else UpbNode(source)
}

/**
 * Precomputed UTF-16 character-range styled spans for this `TEXT` node (7 `Int`s per span:
 * `[start_utf16, end_utf16, fg_argb, bg_argb, font_size_bits, font_weight, style_flags]`), or
 * `null` when the node has no styled runs or coalesced inline children.
 */
fun UpbNode.packedTextSpans(vp: Long = resolveVp()): IntArray? =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeTextSpans(vp, handle) else null

/**
 * Packed spans of this node's `truncation_indicator.styled_runs` over the indicator text (same
 * layout as [packedTextSpans], `run_ref` = `PACKED_TEXT_SPAN_RUN_REF_INDICATOR or i`), folded by
 * the core exactly as FastText folds them (linked `style`, `semantic_tag`, `link_url`), or `null`.
 */
fun UpbNode.indicatorPackedTextSpans(vp: Long = resolveVp()): IntArray? =
  if (isValid && vp != 0L) UpbTreeBridge.nativeTreeIndicatorTextSpans(vp, handle) else null

/**
 * Coalesced paragraph text when this `TEXT` node has an empty `text_value` and its leaf `TEXT`
 * children were coalesced into [packedTextSpans] at tree build time, or `null` when not coalesced.
 */
fun UpbNode.coalescedText(vp: Long = resolveVp()): String? {
  if (!isValid || vp == 0L) return null
  val h = handle
  val idx = h.toInt() and TEXT_CACHE_MASK
  val rev = UpbTreeBridge.nativeTreeCoalescedTextRev(vp, h)
  if (rev == 0L) return null
  val cached = coalescedTextCache[idx]
  if (cached != null && cached.handle == h && cached.rev == rev) {
    return cached.text
  }
  val raw = UpbTreeBridge.nativeTreeCoalescedText(vp, h)
  val resolved = if (raw.isNullOrEmpty()) null else internShortString(raw)
  coalescedTextCache[idx] = TextCacheEntry(h, resolved, rev)
  return resolved
}

/** Identity resolution for [UpbNode] handles. */
val UpbNode.upbNode: UpbNode
  get() = this

fun UpbNode.upb(vp: Long): UpbNode = this

@Composable fun UpbNode.upb(): UpbNode = this

@Composable
inline fun <T> UpbNode.readTyped(read: (UpbNode, Long) -> T?): T? {
  val vp = LocalViewportHandle.current
  return if (isValid) read(this, vp) else null
}

inline fun <T> UpbNode.readTyped(vp: Long, read: (UpbNode, Long) -> T?): T? {
  return if (isValid) read(this, vp) else null
}

// ============================================================================
// CORE UPBNODE PROPERTIES & STRUCTURED ACCESSORS
// ============================================================================

val UpbNode.isPlaceholder: Boolean
  get() = false

val UpbNode.transientProps: Map<String, String>?
  get() = null

val UpbNode.id: String
  get() = if (isValid) id(resolveVp()) else ""

fun Int.toClientNodeType(): ClientNodeType =
  when (NodeType.forNumber(this)) {
    NodeType.NODE_TYPE_BOX -> ClientNodeType.BOX
    NodeType.NODE_TYPE_STACK -> ClientNodeType.STACK
    NodeType.NODE_TYPE_TEXT -> ClientNodeType.TEXT
    NodeType.NODE_TYPE_BUTTON -> ClientNodeType.BUTTON
    NodeType.NODE_TYPE_IMAGE -> ClientNodeType.IMAGE
    NodeType.NODE_TYPE_INPUT -> ClientNodeType.INPUT
    NodeType.NODE_TYPE_SCROLL_VIEW -> ClientNodeType.SCROLL_VIEW
    NodeType.NODE_TYPE_SVG -> ClientNodeType.SVG
    NodeType.NODE_TYPE_HTML -> ClientNodeType.HTML
    NodeType.NODE_TYPE_ROUTER -> ClientNodeType.ROUTER
    NodeType.NODE_TYPE_ROUTE -> ClientNodeType.ROUTE
    NodeType.NODE_TYPE_EACH -> ClientNodeType.EACH
    NodeType.NODE_TYPE_LAZY_VIEW -> ClientNodeType.LAZY_VIEW
    NodeType.NODE_TYPE_DIALOG -> ClientNodeType.DIALOG
    NodeType.NODE_TYPE_DRAWER -> ClientNodeType.DRAWER
    NodeType.NODE_TYPE_SUB_LAYOUT_REF -> ClientNodeType.SUB_LAYOUT_REF
    NodeType.NODE_TYPE_SCREEN -> ClientNodeType.SCREEN
    NodeType.NODE_TYPE_VIDEO -> ClientNodeType.VIDEO
    NodeType.NODE_TYPE_SUSPENSE -> ClientNodeType.SUSPENSE
    NodeType.NODE_TYPE_ERROR_BOUNDARY -> ClientNodeType.ERROR_BOUNDARY
    NodeType.NODE_TYPE_NATIVE_VIEW -> ClientNodeType.NATIVE_VIEW
    NodeType.NODE_TYPE_FALLBACK -> ClientNodeType.FALLBACK
    NodeType.NODE_TYPE_CHECKBOX -> ClientNodeType.CHECKBOX
    NodeType.NODE_TYPE_RADIO_BUTTON -> ClientNodeType.RADIO_BUTTON
    NodeType.NODE_TYPE_SLIDER -> ClientNodeType.SLIDER
    NodeType.NODE_TYPE_SWITCH -> ClientNodeType.SWITCH
    NodeType.NODE_TYPE_PICKER -> ClientNodeType.PICKER
    NodeType.NODE_TYPE_DATE_PICKER -> ClientNodeType.DATE_PICKER
    NodeType.NODE_TYPE_PROGRESS -> ClientNodeType.PROGRESS
    NodeType.NODE_TYPE_CAMERA_VIEW -> ClientNodeType.CAMERA_VIEW
    NodeType.NODE_TYPE_CANVAS -> ClientNodeType.CANVAS
    NodeType.NODE_TYPE_AUDIO -> ClientNodeType.AUDIO
    NodeType.NODE_TYPE_ICON -> ClientNodeType.ICON
    NodeType.NODE_TYPE_SEGMENTED_CONTROL -> ClientNodeType.SEGMENTED_CONTROL
    NodeType.NODE_TYPE_APP_BAR -> ClientNodeType.APP_BAR
    NodeType.NODE_TYPE_DIALOG_ACTIONS -> ClientNodeType.DIALOG_ACTIONS
    NodeType.NODE_TYPE_CUSTOM -> ClientNodeType.CUSTOM
    else -> ClientNodeType.CUSTOM
  }

fun UpbNode.nodeTypeVal(vp: Long): ClientNodeType =
  if (!isValid) ClientNodeType.BOX else type(vp).toClientNodeType()

val UpbNode.nodeType: ClientNodeType
  get() = nodeTypeVal(resolveVp())

fun UpbNode.semanticTagVal(vp: Long): SemanticTag {
  if (!isValid || vp == 0L) return SemanticTag.SEMANTIC_TAG_UNSPECIFIED
  return SemanticTag.forNumber(semanticTag(vp)) ?: SemanticTag.SEMANTIC_TAG_UNSPECIFIED
}

val UpbNode.semanticTag: SemanticTag
  get() = semanticTagVal(resolveVp())

val UpbNode.classSelectors: List<String>
  get() {
    if (!isValid) return emptyList()
    val vp = resolveVp()
    val count = classSelectorsCount(vp)
    if (count == 0) return emptyList()
    return (0 until count).map { classSelectors(vp, it) }
  }

val UpbNode.children: List<UpbNode>
  get() {
    if (!isValid) return emptyList()
    val vp = resolveVp()
    val count = childCount(vp)
    if (count == 0) return emptyList()
    return (0 until count).map { child(vp, it) }
  }

val UpbNode.draggable: Boolean
  get() = isValid && draggable(resolveVp())

val UpbNode.testId: String
  get() = if (isValid) testId(resolveVp()) else ""

data class SvgAnimationInfo(val isAnimated: Boolean, val targetFps: Int)

fun UpbNode.svgAnimationInfo(vp: Long): SvgAnimationInfo {
  if (!isValid || vp == 0L) return SvgAnimationInfo(false, 0)
  val packed = UpbTreeBridge.nativeSvgAnimationInfo(vp, handle)
  val isAnim = (packed and 1L) != 0L
  val fps = (packed ushr 32).toInt()
  return SvgAnimationInfo(isAnim, fps)
}

fun UpbNode.evalSvgDisplayList(
  vp: Long,
  targetWidth: Float,
  targetHeight: Float,
  tSec: Double = 0.0,
  dtSec: Double = 0.0,
  pointerX: Double = -1.0,
  pointerY: Double = -1.0,
  pointerDown: Boolean = false,
  isTrusted: Boolean = true,
): ByteArray? {
  if (!isValid || vp == 0L) return null
  return UpbTreeBridge.nativeEvalSvgDisplayList(
    vp,
    handle,
    targetWidth,
    targetHeight,
    tSec,
    dtSec,
    pointerX,
    pointerY,
    pointerDown,
    isTrusted,
  )
}

data class Canvas2DInfo(
  val width: Float,
  val height: Float,
  val animate: Boolean,
  val targetFps: Int,
)

fun UpbNode.canvas2DInfo(vp: Long): Canvas2DInfo {
  if (!isValid || vp == 0L) return Canvas2DInfo(300f, 150f, false, 0)
  val bytes =
    UpbTreeBridge.nativeCanvas2DInfo(vp, handle) ?: return Canvas2DInfo(300f, 150f, false, 0)
  if (bytes.size < 16) return Canvas2DInfo(300f, 150f, false, 0)
  val buf = java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN)
  val w = buf.getFloat(0)
  val h = buf.getFloat(4)
  val anim = buf.getInt(8) != 0
  val fps = buf.getInt(12)
  return Canvas2DInfo(w, h, anim, fps)
}

fun UpbNode.evalCanvasDisplayList(
  vp: Long,
  width: Double,
  height: Double,
  dpr: Double = 1.0,
  tSec: Double = 0.0,
  dtSec: Double = 0.0,
  pointerX: Double = -1.0,
  pointerY: Double = -1.0,
  pointerDown: Boolean = false,
  isTrusted: Boolean = false,
): ByteArray? {
  if (!isValid || vp == 0L) return null
  return UpbTreeBridge.nativeEvalCanvasDisplayList(
    vp,
    handle,
    width,
    height,
    dpr,
    tSec,
    dtSec,
    pointerX,
    pointerY,
    pointerDown,
    isTrusted,
  )
}

fun upbSetCanvasAnimating(animating: Boolean) {
  UpbTreeBridge.nativeSetCanvasAnimating(animating)
}

/** Script-thread boost levels for [upbSetScriptThreadBoost]. */
object ScriptThreadBoost {
  const val NONE = 0
  /** `THREAD_PRIORITY_DISPLAY` (nice -4) on the script thread. */
  const val PRIORITY = 1
  /**
   * [PRIORITY] plus an ADPF performance hint session fed each canvas tick (Android 13+). The
   * default: on a Pixel 8 it cuts canvas tick time 3-5x.
   */
  const val HINT = 2
}

/** Sets how hard the OS is asked to favor the script thread; see [ScriptThreadBoost]. */
fun upbSetScriptThreadBoost(level: Int) {
  UpbTreeBridge.nativeSetScriptThreadBoost(level)
}

/**
 * Drains the script-thread durations (µs) of recent canvas ticks, oldest first. Canvas ticks are
 * pipelined off the UI thread, so benchmarks read the draw cost here.
 */
fun upbTakeCanvasDrawDurationsUs(): IntArray {
  val bytes = UpbTreeBridge.nativeTakeCanvasDrawDurationsUs() ?: return IntArray(0)
  val buf = java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN)
  return IntArray(bytes.size / 4) { buf.getInt(it * 4) }
}
