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

@file:Suppress("PackageName")

package com.google.aetherux.render

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import kotlin.math.roundToInt

// CSS `position: absolute` and `position: fixed`, shared by every container that lays out children
// (`FlexMeasurePolicy` for stacks, `outOfFlow` for a Box). The sizing and placement rules are those
// of `layout_out_of_flow` in core/layout_solver/src/common.rs.

/**
 * The screen that `position: fixed` boxes are sized and placed against, whatever their parent
 * (core/layout_solver/README.md §7 rule 9a). The outermost rendered node carries [modifier].
 */
internal class FixedFrame {
  /** The space the screen was given; an unbounded axis is 0. */
  var size: IntSize by mutableStateOf(IntSize.Zero)
    private set

  private var coordinates: LayoutCoordinates? = null

  val modifier: Modifier =
    Modifier.onPlaced { coordinates = it }
      .layout { measurable, constraints ->
        size =
          IntSize(
            if (constraints.hasBoundedWidth) constraints.maxWidth else 0,
            if (constraints.hasBoundedHeight) constraints.maxHeight else 0,
          )
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
      }

  /** The screen's top left corner in [parent]'s coordinates. */
  fun originIn(parent: LayoutCoordinates): IntOffset {
    val screen = coordinates
    if (screen == null || !screen.isAttached || !parent.isAttached) return IntOffset.Zero
    val sameTree = screen.findRootCoordinates() === parent.findRootCoordinates()
    // A lazy list's item can be a ComposeView of its own, so go through the window there.
    val origin =
      if (sameTree) parent.localPositionOf(screen, Offset.Zero)
      else parent.windowToLocal(screen.localToWindow(Offset.Zero))
    return origin.round()
  }
}

/** The [FixedFrame] of the screen being rendered; `null` outside any. */
internal val LocalFixedFrame = staticCompositionLocalOf<FixedFrame?> { null }

/**
 * Renders [node] as the outermost node of a screen, so that the `position: fixed` nodes under it
 * have a [FixedFrame]. [content] gets the modifier to render it with.
 */
@Composable
internal fun WithFixedFrame(
  node: UpbNode,
  vp: Long,
  viewportState: AetherHostState,
  modifier: Modifier,
  content: @Composable (Modifier) -> Unit,
) {
  val outer = LocalFixedFrame.current
  // A lazily loaded view has its own viewport state, inside the same screen.
  val frame = outer ?: remember { FixedFrame() }
  viewportState.fixedFrame = frame
  if (outer != null) {
    content(modifier)
    return
  }
  var rootModifier = frame.modifier.then(modifier)
  val flags = node.renderFlags(vp)
  if (node.isOutOfFlow(vp, flags)) {
    // The screen itself is the containing block of an out-of-flow root.
    val item =
      buildFlexItemData(node, vp, flags, false, PerfFlags.leanComposeNode, viewportState)
    rootModifier = rootModifier.outOfFlow(item)
  }
  CompositionLocalProvider(LocalFixedFrame provides frame) { content(rootModifier) }
}

/**
 * Typed `LayoutStyle.inset` of an out-of-flow child. Unset (`auto`) edges are `null`. Logical
 * `start`/`end` win over physical `left`/`right`, as in [UpbNode.effectiveInsetLeftDp].
 */
internal data class AbsoluteInsets(
  val left: TypedEdge? = null,
  val top: TypedEdge? = null,
  val right: TypedEdge? = null,
  val bottom: TypedEdge? = null,
  val start: TypedEdge? = null,
  val end: TypedEdge? = null,
  /** `position: fixed`: the containing block is [screen] rather than the parent. */
  val fixed: Boolean = false,
  val screen: FixedFrame? = null,
  /** The child's own `direction`, when it sets one. */
  val direction: LayoutDirection? = null,
) {
  fun effectiveLeft(dir: LayoutDirection): TypedEdge? =
    (if (dir == LayoutDirection.Rtl) end else start) ?: left

  fun effectiveRight(dir: LayoutDirection): TypedEdge? =
    (if (dir == LayoutDirection.Rtl) start else end) ?: right
}

/** One measured out-of-flow child. Its position is in the parent's content box, or the screen. */
internal class OutOfFlowPlacement(
  private val placeable: Placeable,
  private val x: Int,
  private val y: Int,
  private val screenX: Boolean,
  private val screenY: Boolean,
  private val screen: FixedFrame?,
) {
  fun place(scope: Placeable.PlacementScope) {
    // Reading `coordinates` places the child again whenever its parent moves on the screen, so it
    // is only read for a fixed child.
    val parent = if (screenX || screenY) scope.coordinates else null
    val origin = if (parent != null) screen?.originIn(parent) else null
    with(scope) {
      placeable.place(
        x + (if (screenX) origin?.x ?: 0 else 0),
        y + (if (screenY) origin?.y ?: 0 else 0),
      )
    }
  }
}

/** [edge] in px: a percentage is of [basis], and `auto` or unset is 0. */
private fun Density.edgePx(edge: TypedEdge?, basis: Int): Int =
  (edge?.dp?.roundToPx() ?: 0) + (edge?.fraction?.let { (it * basis).roundToInt() } ?: 0)

/**
 * Sizes one out-of-flow child of a container whose content box is [contentSize] and whose padding
 * is [padding]. [staticPosition] gives the place (in the content box) that a child of a given size
 * takes on an axis with no inset.
 */
internal fun MeasureScope.measureOutOfFlow(
  measurable: Measurable,
  item: FlexItemData,
  contentSize: IntSize,
  padding: TypedEdgeInsets?,
  staticPosition: (IntSize) -> IntOffset,
): OutOfFlowPlacement {
  val insets = item.absolute!!
  val screenSize = insets.screen?.size ?: IntSize.Zero
  val fixed = insets.fixed && screenSize.width > 0 && screenSize.height > 0

  // The containing block: the screen, or the parent's padding box.
  val padLeft = edgePx(padding?.effectiveLeft(layoutDirection), 0)
  val padTop = edgePx(padding?.top, 0)
  val blockW =
    if (fixed) screenSize.width
    else contentSize.width + padLeft + edgePx(padding?.effectiveRight(layoutDirection), 0)
  val blockH =
    if (fixed) screenSize.height
    else contentSize.height + padTop + edgePx(padding?.bottom, 0)
  item.containingBlock?.widthPx = blockW

  val dir = insets.direction ?: layoutDirection
  val leftEdge = insets.effectiveLeft(dir)
  val rightEdge = insets.effectiveRight(dir)
  val l = leftEdge?.let { edgePx(it, blockW) }
  val r = rightEdge?.let { edgePx(it, blockW) }
  val t = insets.top?.let { edgePx(it, blockH) }
  val b = insets.bottom?.let { edgePx(it, blockH) }

  val margin = item.margin
  val marginLeft = margin?.effectiveLeft(dir)
  val marginRight = margin?.effectiveRight(dir)
  val marginW = edgePx(marginLeft, blockW) + edgePx(marginRight, blockW)
  val marginH = edgePx(margin?.top, blockW) + edgePx(margin?.bottom, blockW)

  val minW = minPx(item.minWidthDp?.roundToPx(), item.minWidthFraction, blockW) + marginW
  val minH = minPx(item.minHeightDp?.roundToPx(), item.minHeightFraction, blockH) + marginH
  val maxW = maxPx(item.maxWidthDp?.roundToPx(), item.maxWidthFraction, blockW, marginW)
  val maxH = maxPx(item.maxHeightDp?.roundToPx(), item.maxHeightFraction, blockH, marginH)
  val hasW = item.isFullWidth || item.widthDp != null || item.widthFraction != null
  val hasH = item.heightDp != null || item.heightFraction != null
  val freeW = (blockW - (l ?: 0) - (r ?: 0)).coerceAtLeast(0)
  val freeH = (blockH - (t ?: 0) - (b ?: 0)).coerceAtLeast(0)

  // Opposing insets with no size fix the (margin-box) size.
  val stretchW = if (!hasW && l != null && r != null) maxOf(minOf(freeW, maxW), minW) else null
  val stretchH = if (!hasH && t != null && b != null) maxOf(minOf(freeH, maxH), minH) else null
  // Any other size is the child's own. Its modifiers resolve percentages against the incoming
  // maximum, so a child with one gets the whole containing block.
  val availableW =
    when {
      item.widthDp != null -> maxOf(blockW, item.widthDp.roundToPx() + marginW)
      hasW || item.minWidthFraction != null || item.maxWidthFraction != null -> blockW
      else -> {
        // Shrink to fit (CSS2 §10.3.7): its max-content width, in the space between the insets that
        // are set, but no narrower than its min-content width.
        val natural = measurable.intrinsicWidthOrNull { maxIntrinsicWidth(Constraints.Infinity) }
        val narrowest = measurable.intrinsicWidthOrNull { minIntrinsicWidth(Constraints.Infinity) }
        val fit = maxOf(minOf(natural ?: freeW, freeW), minOf(narrowest ?: 0, natural ?: 0))
        maxOf(fit, minW)
      }
    }
  val availableH =
    when {
      item.heightDp != null -> maxOf(blockH, item.heightDp.roundToPx() + marginH)
      hasH || item.minHeightFraction != null || item.maxHeightFraction != null -> blockH
      // As tall as its content, which may overflow the containing block. Bounded by the screen,
      // since a lazy list cannot be measured without a maximum.
      else -> maxOf(freeH, screenSize.height, minH)
    }
  val placeable =
    measurable.measure(
      Constraints(
        minWidth = stretchW ?: 0,
        maxWidth = stretchW ?: availableW,
        minHeight = stretchH ?: 0,
        maxHeight = stretchH ?: availableH,
      )
    )

  val static =
    if ((l == null && r == null) || (t == null && b == null)) {
      staticPosition(IntSize(placeable.width, placeable.height))
    } else {
      IntOffset.Zero
    }
  val anchorX =
    insetPosition(l, r, blockW, placeable.width, marginLeft?.isAuto, marginRight?.isAuto)
  val anchorY =
    insetPosition(t, b, blockH, placeable.height, margin?.top?.isAuto, margin?.bottom?.isAuto)
  val x = if (anchorX == null) static.x else if (fixed) anchorX else anchorX - padLeft
  val y = if (anchorY == null) static.y else if (fixed) anchorY else anchorY - padTop

  // The child's own modifier chain already offsets it by its dp insets (`absoluteOffset` in
  // `NodeStyleModifiers`), so take those off.
  val leftDp = leftEdge?.dp
  val topDp = insets.top?.dp
  val selfX = if (leftDp != null && leftDp != 0.dp) leftDp else -(rightEdge?.dp ?: 0.dp)
  val selfY = if (topDp != null && topDp != 0.dp) topDp else -(insets.bottom?.dp ?: 0.dp)
  return OutOfFlowPlacement(
    placeable = placeable,
    x = x - selfX.roundToPx(),
    y = y - selfY.roundToPx(),
    screenX = fixed && anchorX != null,
    screenY = fixed && anchorY != null,
    screen = insets.screen,
  )
}

/** An intrinsic width, or `null` from a lazy list, which has none. */
private inline fun Measurable.intrinsicWidthOrNull(query: Measurable.() -> Int): Int? =
  try {
    query().takeIf { it > 0 }
  } catch (e: IllegalStateException) {
    null
  }

private fun minPx(px: Int?, fraction: Float?, basis: Int): Int =
  maxOf(px ?: 0, fraction?.let { (it * basis).roundToInt() } ?: 0)

private fun maxPx(px: Int?, fraction: Float?, basis: Int, margin: Int): Int {
  val max =
    minOf(px ?: Constraints.Infinity, fraction?.let { (it * basis).roundToInt() } ?: Int.MAX_VALUE)
  return if (max == Constraints.Infinity) max else max + margin
}

/**
 * Where a margin box of [size] starts on one axis of a [block]-long containing block, or `null`
 * when neither inset is set. The start inset wins; between two insets, `auto` margins take the free
 * space (CSS2 §10.3.7).
 */
private fun insetPosition(
  start: Int?,
  end: Int?,
  block: Int,
  size: Int,
  autoStart: Boolean?,
  autoEnd: Boolean?,
): Int? {
  if (start == null) return end?.let { block - it - size }
  if (end == null || autoStart != true) return start
  val free = block - start - end - size
  return start + if (autoEnd == true) free.coerceAtLeast(0) / 2 else free
}

/**
 * Lays out an out-of-flow child of a Box. The parent measures it at its own content size
 * (`matchParentSize`), and the child is sized by [data] and placed within or outside that.
 */
internal fun Modifier.outOfFlow(
  data: FlexItemData,
  parentPadding: TypedEdgeInsets? = null,
  staticAlignment: Alignment = Alignment.TopStart,
): Modifier = this.then(OutOfFlowElement(data, parentPadding, staticAlignment))

internal data class OutOfFlowElement(
  val data: FlexItemData,
  val parentPadding: TypedEdgeInsets?,
  val staticAlignment: Alignment,
) : ModifierNodeElement<OutOfFlowNode>() {
  override fun create() = OutOfFlowNode(data, parentPadding, staticAlignment)

  override fun update(node: OutOfFlowNode) {
    node.data = data
    node.parentPadding = parentPadding
    node.staticAlignment = staticAlignment
  }
}

internal class OutOfFlowNode(
  var data: FlexItemData,
  var parentPadding: TypedEdgeInsets?,
  var staticAlignment: Alignment,
) : Modifier.Node(), LayoutModifierNode {
  override fun MeasureScope.measure(
    measurable: Measurable,
    constraints: Constraints,
  ): MeasureResult {
    val parent =
      IntSize(
        if (constraints.hasBoundedWidth) constraints.maxWidth else constraints.minWidth,
        if (constraints.hasBoundedHeight) constraints.maxHeight else constraints.minHeight,
      )
    val child =
      measureOutOfFlow(measurable, data, parent, parentPadding) { size ->
        staticAlignment.align(size, parent, layoutDirection)
      }
    return layout(parent.width, parent.height) { child.place(this) }
  }

  // Out of flow, so it adds nothing to the parent's own content size.
  override fun IntrinsicMeasureScope.minIntrinsicWidth(
    measurable: IntrinsicMeasurable,
    height: Int,
  ) = 0

  override fun IntrinsicMeasureScope.maxIntrinsicWidth(
    measurable: IntrinsicMeasurable,
    height: Int,
  ) = 0

  override fun IntrinsicMeasureScope.minIntrinsicHeight(
    measurable: IntrinsicMeasurable,
    width: Int,
  ) = 0

  override fun IntrinsicMeasureScope.maxIntrinsicHeight(
    measurable: IntrinsicMeasurable,
    width: Int,
  ) = 0
}
