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

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin as ComposeTransformOrigin
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.resolveThemeSize

// ============================================================================
// ZERO-STRING DIRECT TYPED ACCESSORS (NO FALLBACKS TO CUSTOM PROPS/STYLES)
// Reads primitives directly from the UPB arena via @CriticalNative JNI into
// native Compose types (Dp, Color, Float, Int, Boolean, TextUnit, FontWeight).
// ============================================================================

fun resolveTokenKeyToDp(tokenKey: String, viewportState: AetherHostState? = null): Dp? {
  if (tokenKey.isEmpty()) return null
  val cleanToken = tokenKey.removePrefix("--")
  if (viewportState != null) {
    val resolved =
      viewportState.getThemeVariable(tokenKey)
        ?: viewportState.getThemeVariable("--$cleanToken")
        ?: viewportState.getThemeVariable(cleanToken)
    if (resolved != null) {
      return resolveThemeSize(resolved, viewportState)
    }
  }
  TokenResolver.resolveDimensionOrNull(tokenKey)?.let {
    return it
  }
  if (cleanToken.startsWith("space-")) {
    val num = cleanToken.substringAfter("space-").toIntOrNull()
    if (num != null) return (num * 4).dp
  }
  if (cleanToken.startsWith("sys-spacing-")) {
    return when (cleanToken.substringAfter("sys-spacing-")) {
      "xxs" -> 2.dp
      "xs" -> 4.dp
      "small" -> 8.dp
      "medium" -> 16.dp
      "large" -> 24.dp
      "xl" -> 32.dp
      "xxl" -> 48.dp
      else -> 0.dp
    }
  }
  return null
}

// --- 1. Typed Dimensions (Dp & Fractions) ----------------------------------

internal fun effectiveViewportWidthDp(viewportState: AetherHostState?): Float {
  val w = viewportState?.windowWidthDp ?: 0f
  if (w > 0f) return w
  return android.content.res.Resources.getSystem().displayMetrics.let {
    it.widthPixels / it.density
  }
}

internal fun effectiveViewportHeightDp(viewportState: AetherHostState?): Float {
  val h = viewportState?.windowHeightDp ?: 0f
  if (h > 0f) return h
  return android.content.res.Resources.getSystem().displayMetrics.let {
    it.heightPixels / it.density
  }
}

fun UpbNode.widthDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): Dp? {
  if (!isValid) return null
  return when (sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_WIDTH)) {
    EDGE_KIND_DP -> layoutStyleWidthDp(vp).dp
    EDGE_KIND_TOKEN ->
      resolveTokenKeyToDp(layoutStyleWidthTokenKey(vp), viewportState)
        ?: imageWidth(vp).let { if (it > 0) it.dp else null }
    EDGE_KIND_VW -> (layoutStyleWidthVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    EDGE_KIND_VH -> (layoutStyleWidthVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    EDGE_KIND_IMAGE_ATTR -> imageWidth(vp).let { if (it > 0) it.dp else null }
    else -> null
  }
}

fun UpbNode.widthFraction(vp: Long, edgeKinds: Long = UNKNOWN_EDGE_KINDS): Float? =
  if (
    isValid && sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_WIDTH) == EDGE_KIND_PERCENTAGE
  ) {
    layoutStyleWidthPercentage(vp).coerceIn(0f, 1f)
  } else {
    null
  }

fun UpbNode.heightDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): Dp? {
  if (!isValid) return null
  return when (sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_HEIGHT)) {
    EDGE_KIND_DP -> layoutStyleHeightDp(vp).dp
    EDGE_KIND_TOKEN ->
      resolveTokenKeyToDp(layoutStyleHeightTokenKey(vp), viewportState)
        ?: imageHeight(vp).let { if (it > 0) it.dp else null }
    EDGE_KIND_VW -> (layoutStyleHeightVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    EDGE_KIND_VH -> (layoutStyleHeightVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    EDGE_KIND_IMAGE_ATTR -> imageHeight(vp).let { if (it > 0) it.dp else null }
    else -> null
  }
}

fun UpbNode.heightFraction(vp: Long, edgeKinds: Long = UNKNOWN_EDGE_KINDS): Float? =
  if (
    isValid && sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_HEIGHT) == EDGE_KIND_PERCENTAGE
  ) {
    layoutStyleHeightPercentage(vp).coerceIn(0f, 1f)
  } else {
    null
  }

fun UpbNode.minWidthDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): Dp? {
  if (!isValid) return null
  return when (sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MIN_WIDTH)) {
    EDGE_KIND_DP -> layoutStyleMinWidthDp(vp).dp
    EDGE_KIND_TOKEN -> resolveTokenKeyToDp(layoutStyleMinWidthTokenKey(vp), viewportState)
    EDGE_KIND_VW -> (layoutStyleMinWidthVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    EDGE_KIND_VH -> (layoutStyleMinWidthVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }
}

fun UpbNode.maxWidthDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): Dp? {
  if (!isValid) return null
  return when (sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MAX_WIDTH)) {
    EDGE_KIND_DP -> layoutStyleMaxWidthDp(vp).dp
    EDGE_KIND_TOKEN -> resolveTokenKeyToDp(layoutStyleMaxWidthTokenKey(vp), viewportState)
    EDGE_KIND_VW -> (layoutStyleMaxWidthVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    EDGE_KIND_VH -> (layoutStyleMaxWidthVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }
}

fun UpbNode.minHeightDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): Dp? {
  if (!isValid) return null
  return when (sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MIN_HEIGHT)) {
    EDGE_KIND_DP -> layoutStyleMinHeightDp(vp).dp
    EDGE_KIND_TOKEN -> resolveTokenKeyToDp(layoutStyleMinHeightTokenKey(vp), viewportState)
    EDGE_KIND_VW -> (layoutStyleMinHeightVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    EDGE_KIND_VH -> (layoutStyleMinHeightVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }
}

fun UpbNode.maxHeightDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): Dp? {
  if (!isValid) return null
  return when (sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MAX_HEIGHT)) {
    EDGE_KIND_DP -> layoutStyleMaxHeightDp(vp).dp
    EDGE_KIND_TOKEN -> resolveTokenKeyToDp(layoutStyleMaxHeightTokenKey(vp), viewportState)
    EDGE_KIND_VW -> (layoutStyleMaxHeightVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    EDGE_KIND_VH -> (layoutStyleMaxHeightVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }
}

fun UpbNode.labelStr(vp: Long): String? =
  if (isValid) label(vp).takeIf { it.isNotEmpty() } else null

fun UpbNode.sandboxStr(vp: Long): String? =
  if (isValid) sandbox(vp).takeIf { it.isNotEmpty() } else null

fun UpbNode.zIndexVal(vp: Long): Int? =
  if (isValid && hasLayoutStyleZIndex(vp)) layoutStyleZIndex(vp) else null

fun UpbNode.accentColorVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
): Color? =
  when {
    !isValid -> null
    hasLayoutStyleAccentColorArgb(vp) ->
      Color(layoutStyleAccentColorArgb(vp).toLong() and 0xFFFFFFFFL)
    hasLayoutStyleAccentColorTokenKey(vp) ->
      resolveTokenKeyToColor(layoutStyleAccentColorTokenKey(vp), viewportState, fallbackColors)
    else -> null
  }

fun UpbNode.imageTintVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
): Color? =
  when {
    !isValid -> null
    hasLayoutStyleImageTintArgb(vp) -> Color(layoutStyleImageTintArgb(vp).toLong() and 0xFFFFFFFFL)
    hasLayoutStyleImageTintTokenKey(vp) ->
      resolveTokenKeyToColor(layoutStyleImageTintTokenKey(vp), viewportState, fallbackColors)
    else -> null
  }

data class TypedTouchFeedbackInfo(
  val enabled: Boolean?,
  val color: Color?,
  val cornerRadius: Dp?,
  val radius: Dp?,
  val clipToView: Boolean?,
)

fun UpbNode.touchFeedbackVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
): TypedTouchFeedbackInfo? {
  if (!isValid) return null
  val enabled =
    if (hasLayoutStyleTouchFeedbackEnabled(vp)) layoutStyleTouchFeedbackEnabled(vp) else null
  val color =
    when {
      hasLayoutStyleTouchFeedbackColorArgb(vp) ->
        Color(layoutStyleTouchFeedbackColorArgb(vp).toLong() and 0xFFFFFFFFL)
      hasLayoutStyleTouchFeedbackColorTokenKey(vp) ->
        resolveTokenKeyToColor(
          layoutStyleTouchFeedbackColorTokenKey(vp),
          viewportState,
          fallbackColors,
        )
      else -> null
    }
  val cornerRadius =
    when {
      hasLayoutStyleTouchFeedbackCornerRadiusDp(vp) -> layoutStyleTouchFeedbackCornerRadiusDp(vp).dp
      hasLayoutStyleTouchFeedbackCornerRadiusTokenKey(vp) ->
        resolveTokenKeyToDp(layoutStyleTouchFeedbackCornerRadiusTokenKey(vp), viewportState)
      else -> null
    }
  val radius =
    when {
      hasLayoutStyleTouchFeedbackRadiusDp(vp) -> layoutStyleTouchFeedbackRadiusDp(vp).dp
      hasLayoutStyleTouchFeedbackRadiusTokenKey(vp) ->
        resolveTokenKeyToDp(layoutStyleTouchFeedbackRadiusTokenKey(vp), viewportState)
      else -> null
    }
  val clipToView =
    if (hasLayoutStyleTouchFeedbackClipToView(vp)) layoutStyleTouchFeedbackClipToView(vp) else null
  if (
    enabled == null && color == null && cornerRadius == null && radius == null && clipToView == null
  ) {
    return null
  }
  return TypedTouchFeedbackInfo(enabled, color, cornerRadius, radius, clipToView)
}

private fun resolveHitSlopEdge(
  hasDp: Boolean,
  dp: () -> Float,
  hasToken: Boolean,
  token: () -> String,
  viewportState: AetherHostState?,
): TypedEdge? =
  when {
    hasDp -> TypedEdge.ofDp(dp())
    hasToken -> resolveTokenKeyToDp(token(), viewportState)?.let { TypedEdge.ofDp(it.value) }
    else -> null
  }

fun UpbNode.hitSlopInsets(vp: Long, viewportState: AetherHostState? = null): TypedEdgeInsets? {
  if (!isValid) return null
  val insets =
    TypedEdgeInsets(
      left =
        resolveHitSlopEdge(
          hasLayoutStyleHitSlopLeftDp(vp),
          { layoutStyleHitSlopLeftDp(vp) },
          hasLayoutStyleHitSlopLeftTokenKey(vp),
          { layoutStyleHitSlopLeftTokenKey(vp) },
          viewportState,
        ),
      top =
        resolveHitSlopEdge(
          hasLayoutStyleHitSlopTopDp(vp),
          { layoutStyleHitSlopTopDp(vp) },
          hasLayoutStyleHitSlopTopTokenKey(vp),
          { layoutStyleHitSlopTopTokenKey(vp) },
          viewportState,
        ),
      right =
        resolveHitSlopEdge(
          hasLayoutStyleHitSlopRightDp(vp),
          { layoutStyleHitSlopRightDp(vp) },
          hasLayoutStyleHitSlopRightTokenKey(vp),
          { layoutStyleHitSlopRightTokenKey(vp) },
          viewportState,
        ),
      bottom =
        resolveHitSlopEdge(
          hasLayoutStyleHitSlopBottomDp(vp),
          { layoutStyleHitSlopBottomDp(vp) },
          hasLayoutStyleHitSlopBottomTokenKey(vp),
          { layoutStyleHitSlopBottomTokenKey(vp) },
          viewportState,
        ),
      start =
        resolveHitSlopEdge(
          hasLayoutStyleHitSlopStartDp(vp),
          { layoutStyleHitSlopStartDp(vp) },
          hasLayoutStyleHitSlopStartTokenKey(vp),
          { layoutStyleHitSlopStartTokenKey(vp) },
          viewportState,
        ),
      end =
        resolveHitSlopEdge(
          hasLayoutStyleHitSlopEndDp(vp),
          { layoutStyleHitSlopEndDp(vp) },
          hasLayoutStyleHitSlopEndTokenKey(vp),
          { layoutStyleHitSlopEndTokenKey(vp) },
          viewportState,
        ),
    )
  return if (
    insets.left == null &&
      insets.top == null &&
      insets.right == null &&
      insets.bottom == null &&
      insets.start == null &&
      insets.end == null
  ) {
    null
  } else {
    insets
  }
}

fun UpbNode.transformOriginStr(vp: Long): String? =
  if (isValid) layoutStyleTransformOrigin(vp).takeIf { it.isNotEmpty() } else null

/**
 * A CSS `transform-origin` (2D): on each axis a fraction of the box plus an absolute offset in dp,
 * so `left`, `30%`, `12px` and `0` all resolve once the box size is known ([resolve]).
 */
data class TransformOrigin(
  val fractionX: Float,
  val offsetXDp: Float,
  val fractionY: Float,
  val offsetYDp: Float,
) {
  /** The pivot in px within a box of [width] x [height] px. */
  fun pivotX(width: Float, density: Float): Float = width * fractionX + offsetXDp * density

  fun pivotY(height: Float, density: Float): Float = height * fractionY + offsetYDp * density

  /** As a Compose [ComposeTransformOrigin] (fractions of the layer size). */
  fun resolve(width: Float, height: Float, density: Float): ComposeTransformOrigin =
    if (offsetXDp == 0f && offsetYDp == 0f) {
      ComposeTransformOrigin(fractionX, fractionY)
    } else {
      ComposeTransformOrigin(
        if (width > 0f) pivotX(width, density) / width else fractionX,
        if (height > 0f) pivotY(height, density) / height else fractionY,
      )
    }

  companion object {
    val Center = TransformOrigin(0.5f, 0f, 0.5f, 0f)
  }
}

/**
 * Parses a CSS `transform-origin`: one or two keyword / `%` / length components (a third, `z`, is
 * ignored). Keywords may come in either order (`top left`). Unparseable input is the default
 * centre, as an invalid declaration is in CSS.
 */
fun parseTransformOrigin(raw: String?): TransformOrigin {
  val trimmed = raw?.trim()?.lowercase() ?: return TransformOrigin.Center
  if (trimmed.isEmpty()) return TransformOrigin.Center
  val parts = trimmed.split(Regex("\\s+"))
  // (fraction, dp offset), or null when the token is not a valid component.
  fun axis(tok: String): Pair<Float, Float>? =
    when (tok) {
      "left",
      "top" -> 0f to 0f
      "center" -> 0.5f to 0f
      "right",
      "bottom" -> 1f to 0f
      else ->
        when {
          tok.endsWith("%") -> tok.dropLast(1).toFloatOrNull()?.let { it / 100f to 0f }
          tok.endsWith("px") || tok.endsWith("dp") ->
            tok.dropLast(2).toFloatOrNull()?.let { 0f to it }
          else -> tok.toFloatOrNull()?.let { 0f to it }
        }
    }
  val swap =
    parts[0] == "top" ||
      parts[0] == "bottom" ||
      (parts.size > 1 && (parts[1] == "left" || parts[1] == "right"))
  val (xTok, yTok) =
    when {
      parts.size == 1 && swap -> "center" to parts[0]
      parts.size == 1 -> parts[0] to "center"
      swap -> parts[1] to parts[0]
      else -> parts[0] to parts[1]
    }
  val x = axis(xTok) ?: return TransformOrigin.Center
  val y = axis(yTok) ?: return TransformOrigin.Center
  return TransformOrigin(x.first, x.second, y.first, y.second)
}

// `percentage` arms of min/max width/height. Like `widthFraction`, the value is already a 0..1
// fraction (web `format_dimension_value` emits `{p*100}%`, html.rs L820-822); CSS resolves it
// against the containing block, which on Android is the incoming max constraint on that axis.
fun UpbNode.minWidthFraction(vp: Long, edgeKinds: Long = UNKNOWN_EDGE_KINDS): Float? =
  if (
    isValid &&
      sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MIN_WIDTH) == EDGE_KIND_PERCENTAGE
  ) {
    layoutStyleMinWidthPercentage(vp).coerceIn(0f, 1f)
  } else {
    null
  }

fun UpbNode.maxWidthFraction(vp: Long, edgeKinds: Long = UNKNOWN_EDGE_KINDS): Float? =
  if (
    isValid &&
      sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MAX_WIDTH) == EDGE_KIND_PERCENTAGE
  ) {
    layoutStyleMaxWidthPercentage(vp).coerceIn(0f, 1f)
  } else {
    null
  }

fun UpbNode.minHeightFraction(vp: Long, edgeKinds: Long = UNKNOWN_EDGE_KINDS): Float? =
  if (
    isValid &&
      sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MIN_HEIGHT) == EDGE_KIND_PERCENTAGE
  ) {
    layoutStyleMinHeightPercentage(vp).coerceIn(0f, 1f)
  } else {
    null
  }

fun UpbNode.maxHeightFraction(vp: Long, edgeKinds: Long = UNKNOWN_EDGE_KINDS): Float? =
  if (
    isValid &&
      sizeKind(resolvedEdgeKinds(vp, edgeKinds), SIZE_SLOT_MAX_HEIGHT) == EDGE_KIND_PERCENTAGE
  ) {
    layoutStyleMaxHeightPercentage(vp).coerceIn(0f, 1f)
  } else {
    null
  }

/**
 * One edge of a [TypedEdgeInsets]: an absolute [dp] (from `dp` or a resolved `token_key`) or a
 * [fraction] in 0..1 of the parent's width (from `percentage`, CSS semantics: percentage
 * padding/margin on every side is relative to the containing block's *width*), or, for a margin,
 * [isAuto] (`DimensionValue.auto`): 0 wherever it is measured, with the free space it absorbs
 * resolved by [FlexMeasurePolicy] (CSS Flexbox §8.1). A padding edge widened by a border
 * ([paddingWithBorder]) may set both: it resolves to [dp] plus [fraction] of the width.
 */
data class TypedEdge(val dp: Dp? = null, val fraction: Float? = null, val isAuto: Boolean = false) {
  companion object {
    /** The `auto` margin edge; immutable, so every node shares it. */
    @JvmField val AUTO = TypedEdge(isAuto = true)

    private const val DP_CACHE_BITS = 6
    private val dpCache = arrayOfNulls<TypedEdge>(1 shl DP_CACHE_BITS)

    /**
     * A [dp] edge of [value], interned: padding and margin reuse a handful of values (4, 8, 16,
     * ...) across a screen, so this skips the edge and its boxed [Dp] for most edges.
     *
     * The cache is a racy direct-mapped table. That is safe because a hit is verified against the
     * cached edge's own (final) fields, so a torn or stale slot can only cause a miss.
     */
    fun ofDp(value: Float): TypedEdge {
      val bits = value.toRawBits()
      val slot = (bits * -0x61c88647) ushr (32 - DP_CACHE_BITS)
      val cached = dpCache[slot]
      val cachedDp = cached?.dp
      if (cachedDp != null && cachedDp.value.toRawBits() == bits) return cached
      return TypedEdge(dp = value.dp).also { dpCache[slot] = it }
    }
  }
}

/**
 * Resolved `LayoutStyle.padding` / `LayoutStyle.margin`. Unset edges are `null` (web emits `0px`).
 */
data class TypedEdgeInsets(
  val left: TypedEdge?,
  val top: TypedEdge?,
  val right: TypedEdge?,
  val bottom: TypedEdge?,
  val start: TypedEdge? = null,
  val end: TypedEdge? = null,
) {
  val isEmpty: Boolean
    get() =
      left == null && top == null && right == null && bottom == null && start == null && end == null

  val hasFraction: Boolean
    get() =
      left?.fraction != null ||
        top?.fraction != null ||
        right?.fraction != null ||
        bottom?.fraction != null ||
        start?.fraction != null ||
        end?.fraction != null

  val hasAuto: Boolean
    get() =
      left?.isAuto == true ||
        top?.isAuto == true ||
        right?.isAuto == true ||
        bottom?.isAuto == true ||
        start?.isAuto == true ||
        end?.isAuto == true

  /**
   * Resolves the physical left edge for [layoutDirection]. Logical `start` (in LTR) or `end` (in
   * RTL) takes precedence over physical `left` when both are set on the same node (R3.1).
   */
  fun effectiveLeft(layoutDirection: LayoutDirection): TypedEdge? =
    (if (layoutDirection == LayoutDirection.Rtl) end else start) ?: left

  /**
   * Resolves the physical right edge for [layoutDirection]. Logical `end` (in LTR) or `start` (in
   * RTL) takes precedence over physical `right` when both are set on the same node (R3.1).
   */
  fun effectiveRight(layoutDirection: LayoutDirection): TypedEdge? =
    (if (layoutDirection == LayoutDirection.Rtl) start else end) ?: right
}

// `UpbNodeTree::edge_kinds` layout (core/src/upb_node_tree.rs): 3 bits per slot:
// - bits 0..18: padding edges (`left, top, right, bottom, start, end`)
// - bits 18..36: margin edges (`left, top, right, bottom, start, end`)
// - bits 36..54: size constraints (`width, height, min_width, max_width, min_height, max_height`)
internal const val UNKNOWN_EDGE_KINDS = -1L
private const val EDGE_KIND_BITS = 3
private const val EDGE_KINDS_MARGIN_SHIFT = 6 * EDGE_KIND_BITS
private const val EDGE_KINDS_SIZE_SHIFT = 12 * EDGE_KIND_BITS
private const val EDGE_KINDS_SIDE_MASK = (1L shl EDGE_KINDS_MARGIN_SHIFT) - 1
private const val EDGE_KIND_DP = 1
private const val EDGE_KIND_TOKEN = 2
private const val EDGE_KIND_PERCENTAGE = 3
private const val EDGE_KIND_AUTO = 4
private const val EDGE_KIND_VW = 5
private const val EDGE_KIND_VH = 6
private const val EDGE_KIND_IMAGE_ATTR = 7

private const val SIZE_SLOT_WIDTH = 0
private const val SIZE_SLOT_HEIGHT = 1
private const val SIZE_SLOT_MIN_WIDTH = 2
private const val SIZE_SLOT_MAX_WIDTH = 3
private const val SIZE_SLOT_MIN_HEIGHT = 4
private const val SIZE_SLOT_MAX_HEIGHT = 5

private fun edgeKind(sideKinds: Long, edge: Int): Int =
  ((sideKinds ushr (edge * EDGE_KIND_BITS)) and 0b111L).toInt()

private fun sizeKind(edgeKinds: Long, slot: Int): Int =
  ((edgeKinds ushr (EDGE_KINDS_SIZE_SHIFT + slot * EDGE_KIND_BITS)) and 0b111L).toInt()

/**
 * One edge from its `DimensionValue` arm [kind]; only the accessor of that arm is called. `vw` /
 * `vh` (and `auto` on padding, [allowAuto] false) resolve to unset, as they always have here.
 */
private inline fun typedEdge(
  kind: Int,
  dp: () -> Float,
  token: () -> String,
  pct: () -> Float,
  viewportState: AetherHostState?,
  allowAuto: Boolean,
): TypedEdge? =
  when (kind) {
    EDGE_KIND_DP -> TypedEdge.ofDp(dp())
    EDGE_KIND_TOKEN -> resolveTokenKeyToDp(token(), viewportState)?.let { TypedEdge.ofDp(it.value) }
    EDGE_KIND_PERCENTAGE -> TypedEdge(fraction = pct())
    EDGE_KIND_AUTO -> if (allowAuto) TypedEdge.AUTO else null
    else -> null
  }

internal fun UpbNode.edgeKinds(vp: Long): Long = UpbTreeBridge.nativeTreeEdgeKinds(vp, handle)

@Suppress("NOTHING_TO_INLINE")
private inline fun UpbNode.resolvedEdgeKinds(vp: Long, edgeKinds: Long): Long =
  if (edgeKinds != UNKNOWN_EDGE_KINDS) edgeKinds else edgeKinds(vp)

/** Whether any `LayoutStyle.padding` / `margin` edge is a percentage (one [edgeKinds] read). */
internal fun UpbNode.hasPercentageEdge(vp: Long): Boolean {
  if (!isValid) return false
  var k = edgeKinds(vp)
  while (k != 0L) {
    if ((k and 0b111L).toInt() == EDGE_KIND_PERCENTAGE) return true
    k = k ushr EDGE_KIND_BITS
  }
  return false
}

/**
 * The [ContainingBlock] a parent [FlexMeasurePolicy] records for this item, found on the
 * parent-supplied [modifier]; `null` when the node has no percentage padding / margin edge.
 */
internal fun UpbNode.flexContainingBlock(
  vp: Long,
  renderFlags: Long,
  modifier: Modifier,
): ContainingBlock? {
  if ((renderFlags and (RENDER_FLAG_STYLE_PADDING or RENDER_FLAG_STYLE_MARGIN)) == 0L) return null
  if (modifier === Modifier || !hasPercentageEdge(vp)) return null
  return modifier.foldIn<ContainingBlock?>(null) { acc, element ->
    acc
      ?: (element as? FlexItemElement)?.data?.containingBlock
      ?: (element as? OutOfFlowElement)?.data?.containingBlock
  }
}

/**
 * Typed `LayoutStyle.padding`. Unset edges are `null`; `null` when no edge resolves. One
 * [UpbTreeBridge.nativeTreeEdgeKinds] read picks the single field accessor each set edge needs.
 */
fun UpbNode.paddingInsets(
  vp: Long,
  viewportState: AetherHostState? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): TypedEdgeInsets? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_PADDING) == 0L) {
    return null
  }
  val k = resolvedEdgeKinds(vp, edgeKinds) and EDGE_KINDS_SIDE_MASK
  if (k == 0L) return null
  val insets =
    TypedEdgeInsets(
      left =
        typedEdge(
          edgeKind(k, 0),
          { layoutStylePaddingLeftDp(vp) },
          { layoutStylePaddingLeftTokenKey(vp) },
          { layoutStylePaddingLeftPercentage(vp) },
          viewportState,
          allowAuto = false,
        ),
      top =
        typedEdge(
          edgeKind(k, 1),
          { layoutStylePaddingTopDp(vp) },
          { layoutStylePaddingTopTokenKey(vp) },
          { layoutStylePaddingTopPercentage(vp) },
          viewportState,
          allowAuto = false,
        ),
      right =
        typedEdge(
          edgeKind(k, 2),
          { layoutStylePaddingRightDp(vp) },
          { layoutStylePaddingRightTokenKey(vp) },
          { layoutStylePaddingRightPercentage(vp) },
          viewportState,
          allowAuto = false,
        ),
      bottom =
        typedEdge(
          edgeKind(k, 3),
          { layoutStylePaddingBottomDp(vp) },
          { layoutStylePaddingBottomTokenKey(vp) },
          { layoutStylePaddingBottomPercentage(vp) },
          viewportState,
          allowAuto = false,
        ),
      start =
        typedEdge(
          edgeKind(k, 4),
          { layoutStylePaddingStartDp(vp) },
          { layoutStylePaddingStartTokenKey(vp) },
          { layoutStylePaddingStartPercentage(vp) },
          viewportState,
          allowAuto = false,
        ),
      end =
        typedEdge(
          edgeKind(k, 5),
          { layoutStylePaddingEndDp(vp) },
          { layoutStylePaddingEndTokenKey(vp) },
          { layoutStylePaddingEndPercentage(vp) },
          viewportState,
          allowAuto = false,
        ),
    )
  if (!insets.isEmpty) return insets
  // The uniform `UINode.padding` scalar is `reserved` in layout.proto; `LayoutStyle.padding_*`
  // is now the only source.
  return null
}

/** Typed `LayoutStyle.margin`; same rules as [paddingInsets], plus `auto` edges. */
fun UpbNode.marginInsets(
  vp: Long,
  viewportState: AetherHostState? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
  edgeKinds: Long = UNKNOWN_EDGE_KINDS,
): TypedEdgeInsets? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_MARGIN) == 0L) {
    return null
  }
  val k = (resolvedEdgeKinds(vp, edgeKinds) ushr EDGE_KINDS_MARGIN_SHIFT) and EDGE_KINDS_SIDE_MASK
  if (k == 0L) return null
  val insets =
    TypedEdgeInsets(
      left =
        typedEdge(
          edgeKind(k, 0),
          { layoutStyleMarginLeftDp(vp) },
          { layoutStyleMarginLeftTokenKey(vp) },
          { layoutStyleMarginLeftPercentage(vp) },
          viewportState,
          allowAuto = true,
        ),
      top =
        typedEdge(
          edgeKind(k, 1),
          { layoutStyleMarginTopDp(vp) },
          { layoutStyleMarginTopTokenKey(vp) },
          { layoutStyleMarginTopPercentage(vp) },
          viewportState,
          allowAuto = true,
        ),
      right =
        typedEdge(
          edgeKind(k, 2),
          { layoutStyleMarginRightDp(vp) },
          { layoutStyleMarginRightTokenKey(vp) },
          { layoutStyleMarginRightPercentage(vp) },
          viewportState,
          allowAuto = true,
        ),
      bottom =
        typedEdge(
          edgeKind(k, 3),
          { layoutStyleMarginBottomDp(vp) },
          { layoutStyleMarginBottomTokenKey(vp) },
          { layoutStyleMarginBottomPercentage(vp) },
          viewportState,
          allowAuto = true,
        ),
      start =
        typedEdge(
          edgeKind(k, 4),
          { layoutStyleMarginStartDp(vp) },
          { layoutStyleMarginStartTokenKey(vp) },
          { layoutStyleMarginStartPercentage(vp) },
          viewportState,
          allowAuto = true,
        ),
      end =
        typedEdge(
          edgeKind(k, 5),
          { layoutStyleMarginEndDp(vp) },
          { layoutStyleMarginEndTokenKey(vp) },
          { layoutStyleMarginEndPercentage(vp) },
          viewportState,
          allowAuto = true,
        ),
    )
  if (!insets.isEmpty) return insets
  // The uniform `UINode.margin` scalar is `reserved` in layout.proto; `LayoutStyle.margin_*`
  // is now the only source.
  return null
}

/**
 * [padding] widened by the node's border widths. CSS (`box-sizing: border-box`) lays content out
 * inside the border, while the Compose border painters only draw over the box, so the legacy
 * renderer insets the content by the border as extra padding. Returns [padding] unchanged when the
 * node has no border.
 *
 * `border_sides` override the uniform `border` per side, and a logical side wins over a physical
 * one, as in the painters. Logical edges are resolved for [layoutDirection] here, so the result has
 * only physical edges.
 */
fun UpbNode.paddingWithBorder(
  vp: Long,
  viewportState: AetherHostState?,
  renderFlags: Long,
  padding: TypedEdgeInsets?,
  layoutDirection: LayoutDirection,
): TypedEdgeInsets? {
  if ((renderFlags and (RENDER_FLAG_STYLE_BORDER or RENDER_FLAG_STYLE_BORDER_SIDES)) == 0L) {
    return padding
  }
  val uniform =
    if ((renderFlags and RENDER_FLAG_STYLE_BORDER) != 0L) {
      borderVal(vp, viewportState, renderFlags = renderFlags)?.width?.value ?: 0f
    } else {
      0f
    }
  val sides =
    if ((renderFlags and RENDER_FLAG_STYLE_BORDER_SIDES) != 0L) {
      borderSidesVal(vp, viewportState, renderFlags = renderFlags)
    } else {
      null
    }
  fun side(info: TypedBorderInfo?): Float = info?.width?.value ?: uniform
  val bLeft = side(sides?.effectiveLeft(layoutDirection))
  val bTop = side(sides?.top)
  val bRight = side(sides?.effectiveRight(layoutDirection))
  val bBottom = side(sides?.bottom)
  if (bLeft <= 0f && bTop <= 0f && bRight <= 0f && bBottom <= 0f) return padding
  fun widen(edge: TypedEdge?, border: Float): TypedEdge? =
    when {
      border <= 0f -> edge
      edge == null -> TypedEdge.ofDp(border)
      edge.fraction != null ->
        TypedEdge(dp = ((edge.dp?.value ?: 0f) + border).dp, fraction = edge.fraction)
      else -> TypedEdge.ofDp((edge.dp?.value ?: 0f) + border)
    }
  return TypedEdgeInsets(
    left = widen(padding?.effectiveLeft(layoutDirection), bLeft),
    top = widen(padding?.top, bTop),
    right = widen(padding?.effectiveRight(layoutDirection), bRight),
    bottom = widen(padding?.bottom, bBottom),
  )
}

fun UpbNode.gapDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleGapDp(vp) -> layoutStyleGapDp(vp).dp
    hasLayoutStyleGapTokenKey(vp) -> resolveTokenKeyToDp(layoutStyleGapTokenKey(vp), viewportState)
    hasLayoutStyleGapVw(vp) -> (layoutStyleGapVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    hasLayoutStyleGapVh(vp) -> (layoutStyleGapVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }

/**
 * `LayoutStyle.gap` percentage arm as a 0..1 fraction (web `gap: {p*100}%`, html.rs L820-822). CSS
 * resolves a percentage gap against the container's main-axis size, which is only known at arrange
 * time, so consumers use [fractionalSpacedBy] rather than `Arrangement.spacedBy`.
 */
fun UpbNode.gapFraction(vp: Long): Float? =
  if (isValid && hasLayoutStyleGapPercentage(vp)) layoutStyleGapPercentage(vp).coerceIn(0f, 1f)
  else null

fun UpbNode.rowGapDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRowGapDp(vp) -> layoutStyleRowGapDp(vp).dp
    hasLayoutStyleRowGapTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRowGapTokenKey(vp), viewportState)
    hasLayoutStyleRowGapVw(vp) ->
      (layoutStyleRowGapVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    hasLayoutStyleRowGapVh(vp) ->
      (layoutStyleRowGapVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }

fun UpbNode.columnGapDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleColumnGapDp(vp) -> layoutStyleColumnGapDp(vp).dp
    hasLayoutStyleColumnGapTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleColumnGapTokenKey(vp), viewportState)
    hasLayoutStyleColumnGapVw(vp) ->
      (layoutStyleColumnGapVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    hasLayoutStyleColumnGapVh(vp) ->
      (layoutStyleColumnGapVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }

fun UpbNode.rowGapFraction(vp: Long): Float? =
  if (isValid && hasLayoutStyleRowGapPercentage(vp))
    layoutStyleRowGapPercentage(vp).coerceIn(0f, 1f)
  else null

fun UpbNode.columnGapFraction(vp: Long): Float? =
  if (isValid && hasLayoutStyleColumnGapPercentage(vp))
    layoutStyleColumnGapPercentage(vp).coerceIn(0f, 1f)
  else null

fun UpbNode.flexBasisDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid || layoutStyleFlexBasisAuto(vp) -> null
    hasLayoutStyleFlexBasisDp(vp) -> layoutStyleFlexBasisDp(vp).dp
    hasLayoutStyleFlexBasisTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleFlexBasisTokenKey(vp), viewportState)
    hasLayoutStyleFlexBasisVw(vp) ->
      (layoutStyleFlexBasisVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    hasLayoutStyleFlexBasisVh(vp) ->
      (layoutStyleFlexBasisVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }

fun UpbNode.flexBasisFraction(vp: Long): Float? =
  if (isValid && !layoutStyleFlexBasisAuto(vp) && hasLayoutStyleFlexBasisPercentage(vp))
    layoutStyleFlexBasisPercentage(vp).coerceIn(0f, 1f)
  else null

/**
 * `Arrangement.spacedBy` whose spacing is [fraction] of the container's main-axis size, for the
 * `gap` percentage arm. Items are packed from the start (matching `spacedBy`).
 */
fun fractionalSpacedBy(fraction: Float): Arrangement.HorizontalOrVertical =
  object : Arrangement.HorizontalOrVertical {
    override val spacing: Dp = 0.dp

    private fun place(totalSize: Int, sizes: IntArray, outPositions: IntArray, reverse: Boolean) {
      val gap = (totalSize * fraction).toInt()
      var current = 0
      if (!reverse) {
        sizes.forEachIndexed { i, s ->
          outPositions[i] = current
          current += s + gap
        }
      } else {
        for (i in sizes.indices.reversed()) {
          outPositions[i] = current
          current += sizes[i] + gap
        }
      }
    }

    override fun Density.arrange(totalSize: Int, sizes: IntArray, outPositions: IntArray) =
      place(totalSize, sizes, outPositions, reverse = false)

    override fun Density.arrange(
      totalSize: Int,
      sizes: IntArray,
      layoutDirection: LayoutDirection,
      outPositions: IntArray,
    ) = place(totalSize, sizes, outPositions, reverse = layoutDirection == LayoutDirection.Rtl)

    override fun toString() = "FractionalArrangement#spacedBy($fraction)"
  }

/**
 * Typed `LayoutStyle.layout_direction`. Web emits `dir="ltr"` / `dir="rtl"` / `dir="auto"` on the
 * element and the attribute inherits, so the canvas provides it as `LocalLayoutDirection` for the
 * whole subtree. `UNSPECIFIED` returns `null` (inherit). `LAYOUT_DIRECTION_AUTO` (3) resolves using
 * the UAX #9 first-strong directional character heuristic over the node's text content or
 * descendants, defaulting to `LayoutDirection.Ltr` when no strong directional character is found.
 */
fun UpbNode.layoutDirectionVal(vp: Long): LayoutDirection? =
  if (!isValid) null
  else
    when (layoutStyleLayoutDirection(vp)) {
      1 -> LayoutDirection.Ltr
      2 -> LayoutDirection.Rtl
      3 -> resolveAutoLayoutDirection(vp)
      else -> null
    }

/**
 * Returns `true` when this node declared `LayoutDirection.LAYOUT_DIRECTION_AUTO` (either directly
 * on `layout_style.layout_direction` or preserved in `component_props["dir"] == "auto"` after Core
 * resolves `AUTO` into `LTR`/`RTL` at mount/eval time).
 */
fun UpbNode.isAutoLayoutDirectionVal(vp: Long): Boolean =
  isValid &&
    (layoutStyleLayoutDirection(vp) == 3 ||
      componentProp(vp, "dir")?.equals("auto", ignoreCase = true) == true)

private fun UpbNode.resolveAutoLayoutDirection(vp: Long): LayoutDirection {
  findFirstStrongDirection(vp)?.let {
    return it
  }
  return LayoutDirection.Ltr
}

private fun UpbNode.findFirstStrongDirection(vp: Long): LayoutDirection? {
  if (!isValid) return null
  val text = textValue(vp)
  if (text.isNotEmpty()) {
    var i = 0
    while (i < text.length) {
      val cp = Character.codePointAt(text, i)
      i += Character.charCount(cp)
      when (Character.getDirectionality(cp)) {
        Character.DIRECTIONALITY_LEFT_TO_RIGHT -> return LayoutDirection.Ltr
        Character.DIRECTIONALITY_RIGHT_TO_LEFT,
        Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC -> return LayoutDirection.Rtl
      }
    }
  }
  val count = childCount(vp)
  for (idx in 0 until count) {
    val child = child(vp, idx)
    if (!child.isValid) continue
    // Stop descending into subtrees that explicitly set their own non-AUTO direction.
    val childDir = child.layoutStyleLayoutDirection(vp)
    if ((childDir == 1 || childDir == 2) && !child.isAutoLayoutDirectionVal(vp)) continue
    child.findFirstStrongDirection(vp)?.let {
      return it
    }
  }
  return null
}

/** Typed `UINode.mirror_in_rtl`; returns `true` when the node should flip horizontally in RTL. */
fun UpbNode.mirrorInRtlVal(vp: Long): Boolean = isValid && mirrorInRtl(vp)

fun UpbNode.overflowVal(vp: Long): Int = if (isValid) layoutStyleOverflow(vp) else 0

fun UpbNode.overflowXVal(vp: Long): Int = if (isValid) layoutStyleOverflowX(vp) else 0

fun UpbNode.overflowYVal(vp: Long): Int = if (isValid) layoutStyleOverflowY(vp) else 0

fun UpbNode.positionVal(vp: Long): Int = if (isValid) layoutStylePosition(vp) else 0

fun UpbNode.insetTopDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  if (!isValid) null
  else if (hasLayoutStyleInsetTopDp(vp)) layoutStyleInsetTopDp(vp).dp
  else if (hasLayoutStyleInsetTopTokenKey(vp))
    resolveTokenKeyToDp(layoutStyleInsetTopTokenKey(vp), viewportState)
  else null

fun UpbNode.insetRightDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  if (!isValid) null
  else if (hasLayoutStyleInsetRightDp(vp)) layoutStyleInsetRightDp(vp).dp
  else if (hasLayoutStyleInsetRightTokenKey(vp))
    resolveTokenKeyToDp(layoutStyleInsetRightTokenKey(vp), viewportState)
  else null

fun UpbNode.insetBottomDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  if (!isValid) null
  else if (hasLayoutStyleInsetBottomDp(vp)) layoutStyleInsetBottomDp(vp).dp
  else if (hasLayoutStyleInsetBottomTokenKey(vp))
    resolveTokenKeyToDp(layoutStyleInsetBottomTokenKey(vp), viewportState)
  else null

fun UpbNode.insetLeftDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  if (!isValid) null
  else if (hasLayoutStyleInsetLeftDp(vp)) layoutStyleInsetLeftDp(vp).dp
  else if (hasLayoutStyleInsetLeftTokenKey(vp))
    resolveTokenKeyToDp(layoutStyleInsetLeftTokenKey(vp), viewportState)
  else null

fun UpbNode.insetStartDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  if (!isValid) null
  else if (hasLayoutStyleInsetStartDp(vp)) layoutStyleInsetStartDp(vp).dp
  else if (hasLayoutStyleInsetStartTokenKey(vp))
    resolveTokenKeyToDp(layoutStyleInsetStartTokenKey(vp), viewportState)
  else null

fun UpbNode.insetEndDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  if (!isValid) null
  else if (hasLayoutStyleInsetEndDp(vp)) layoutStyleInsetEndDp(vp).dp
  else if (hasLayoutStyleInsetEndTokenKey(vp))
    resolveTokenKeyToDp(layoutStyleInsetEndTokenKey(vp), viewportState)
  else null

/** Whether the node is `position: absolute` or `fixed`. */
internal fun UpbNode.isOutOfFlow(vp: Long, renderFlags: Long): Boolean =
  (renderFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L &&
    positionVal(vp).let { it == 2 || it == 3 }

/** The insets of a `position: absolute` / `fixed` node, percentages included. */
internal fun UpbNode.absoluteInsets(
  vp: Long,
  viewportState: AetherHostState,
  renderFlags: Long,
  fixed: Boolean,
): AbsoluteInsets {
  val direction =
    if ((renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L) layoutDirectionVal(vp) else null
  val screen = viewportState.fixedFrame
  if ((renderFlags and RENDER_FLAG_STYLE_INSET) == 0L) {
    return AbsoluteInsets(fixed = fixed, screen = screen, direction = direction)
  }
  fun edge(dp: Dp?, hasPercentage: Boolean, percentage: () -> Float): TypedEdge? =
    when {
      dp != null -> TypedEdge.ofDp(dp.value)
      hasPercentage -> TypedEdge(fraction = percentage())
      else -> null
    }
  return AbsoluteInsets(
    left =
      edge(insetLeftDp(vp, viewportState), hasLayoutStyleInsetLeftPercentage(vp)) {
        layoutStyleInsetLeftPercentage(vp)
      },
    top =
      edge(insetTopDp(vp, viewportState), hasLayoutStyleInsetTopPercentage(vp)) {
        layoutStyleInsetTopPercentage(vp)
      },
    right =
      edge(insetRightDp(vp, viewportState), hasLayoutStyleInsetRightPercentage(vp)) {
        layoutStyleInsetRightPercentage(vp)
      },
    bottom =
      edge(insetBottomDp(vp, viewportState), hasLayoutStyleInsetBottomPercentage(vp)) {
        layoutStyleInsetBottomPercentage(vp)
      },
    start =
      edge(insetStartDp(vp, viewportState), hasLayoutStyleInsetStartPercentage(vp)) {
        layoutStyleInsetStartPercentage(vp)
      },
    end =
      edge(insetEndDp(vp, viewportState), hasLayoutStyleInsetEndPercentage(vp)) {
        layoutStyleInsetEndPercentage(vp)
      },
    fixed = fixed,
    screen = screen,
    direction = direction,
  )
}

/**
 * Resolves the physical left inset for [layoutDirection]. Logical `inset_start` (in LTR) or
 * `inset_end` (in RTL) takes precedence over physical `inset_left` (R3.1).
 */
fun UpbNode.effectiveInsetLeftDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  layoutDirection: LayoutDirection = LayoutDirection.Ltr,
): Dp? =
  (if (layoutDirection == LayoutDirection.Rtl) insetEndDp(vp, viewportState)
  else insetStartDp(vp, viewportState)) ?: insetLeftDp(vp, viewportState)

/**
 * Resolves the physical right inset for [layoutDirection]. Logical `inset_end` (in LTR) or
 * `inset_start` (in RTL) takes precedence over physical `inset_right` (R3.1).
 */
fun UpbNode.effectiveInsetRightDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  layoutDirection: LayoutDirection = LayoutDirection.Ltr,
): Dp? =
  (if (layoutDirection == LayoutDirection.Rtl) insetStartDp(vp, viewportState)
  else insetEndDp(vp, viewportState)) ?: insetRightDp(vp, viewportState)

fun UpbNode.aspectRatioVal(vp: Long): Float? =
  if (isValid) layoutStyleAspectRatio(vp).takeIf { it > 0f } else null

fun UpbNode.flexGrowVal(vp: Long): Float? =
  if (isValid) layoutStyleFlexGrow(vp).takeIf { it > 0f } else null

fun UpbNode.flexShrinkVal(vp: Long): Float? =
  if (isValid && hasLayoutStyleFlexShrink(vp)) layoutStyleFlexShrink(vp).coerceAtLeast(0f) else null

fun UpbNode.flexWrapVal(vp: Long): Boolean = isValid && layoutStyleFlexWrap(vp)

fun UpbNode.flexReverseVal(vp: Long): Boolean = isValid && layoutStyleFlexReverse(vp)

fun UpbNode.flexWrapReverseVal(vp: Long): Boolean =
  isValid && layoutStyleFlexWrap(vp) && layoutStyleFlexWrapReverse(vp)

fun UpbNode.displayStr(vp: Long): String? =
  if (isValid) CssKeywords.of(CssKeywords.CSS_DISPLAY, layoutStyleDisplay(vp)).ifEmpty { null }
  else null

/**
 * Whether a block-layout container's children stack: several of them, or one repeater (`EACH`,
 * whose rows lay out in the container). A single other child is placed the same by the overlay,
 * except in a `<div>`, whose one child is a flex item like the core's (`is_plain_block_div`).
 */
fun UpbNode.hasBlockChildren(vp: Long): Boolean {
  val count = childCount(vp)
  return count > 1 ||
    (count == 1 &&
      (semanticTag(vp) == SemanticTag.SEMANTIC_TAG_DIV_VALUE ||
        child(vp, 0).let { it.isValid && it.type(vp) == 7 }))
}

fun UpbNode.isBlockSemanticTag(vp: Long): Boolean {
  if (!isValid) return false
  return when (semanticTag(vp)) {
    SemanticTag.SEMANTIC_TAG_MAIN_VALUE,
    SemanticTag.SEMANTIC_TAG_HEADER_VALUE,
    SemanticTag.SEMANTIC_TAG_FOOTER_VALUE,
    SemanticTag.SEMANTIC_TAG_NAV_VALUE,
    SemanticTag.SEMANTIC_TAG_SECTION_VALUE,
    SemanticTag.SEMANTIC_TAG_ARTICLE_VALUE,
    SemanticTag.SEMANTIC_TAG_ASIDE_VALUE,
    SemanticTag.SEMANTIC_TAG_HGROUP_VALUE,
    SemanticTag.SEMANTIC_TAG_ADDRESS_VALUE,
    SemanticTag.SEMANTIC_TAG_SEARCH_VALUE,
    SemanticTag.SEMANTIC_TAG_FIGURE_VALUE,
    SemanticTag.SEMANTIC_TAG_BLOCKQUOTE_VALUE,
    SemanticTag.SEMANTIC_TAG_A_VALUE,
    SemanticTag.SEMANTIC_TAG_FORM_VALUE,
    SemanticTag.SEMANTIC_TAG_DL_VALUE -> true
    // A plain `<div>` with no authored `display` or direction is a block too (core
    // `kind_of_with`); `<Box>` has no semantic tag and stays the overlay.
    SemanticTag.SEMANTIC_TAG_DIV_VALUE ->
      layoutStyleDisplay(vp) == 0 &&
        CssKeywords.of(CssKeywords.STACK_DIRECTION, layoutStyleDirection(vp)).isEmpty()
    else -> false
  }
}

fun UpbNode.isBoxFlowContainer(vp: Long, renderFlags: Long = UNKNOWN_RENDER_FLAGS): Boolean {
  if (!isValid) return false
  if (renderFlags != UNKNOWN_RENDER_FLAGS) {
    if (renderFlagsNodeType(renderFlags) != ClientNodeType.BOX) return false
    if ((renderFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) == 0L) {
      return isBlockSemanticTag(vp) && hasBlockChildren(vp)
    }
  } else if (type(vp) != 0) {
    return false
  }
  return when (CssKeywords.of(CssKeywords.CSS_DISPLAY, layoutStyleDisplay(vp)).trim().lowercase()) {
    "flex",
    "inline-flex",
    "block",
    "flow-root" -> true
    "" ->
      !CssKeywords.of(CssKeywords.STACK_DIRECTION, layoutStyleDirection(vp)).isEmpty() ||
        layoutStyleFlexReverse(vp) ||
        layoutStyleFlexWrap(vp) ||
        (isBlockSemanticTag(vp) && hasBlockChildren(vp))
    else -> false
  }
}

fun UpbNode.isBlockNoShrinkContainer(vp: Long, renderFlags: Long = UNKNOWN_RENDER_FLAGS): Boolean {
  if (!isValid) return false
  if (
    renderFlags == UNKNOWN_RENDER_FLAGS || (renderFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0L
  ) {
    val disp = CssKeywords.of(CssKeywords.CSS_DISPLAY, layoutStyleDisplay(vp)).trim().lowercase()
    if (disp == "block" || disp == "flow-root") return true
  }
  if (renderFlags != UNKNOWN_RENDER_FLAGS) {
    return renderFlagsNodeType(renderFlags) == ClientNodeType.BOX && isBlockSemanticTag(vp)
  }
  return type(vp) == 0 && isBlockSemanticTag(vp)
}
