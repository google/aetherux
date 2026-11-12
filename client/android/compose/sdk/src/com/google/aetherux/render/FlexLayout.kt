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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")
@file:OptIn(
  androidx.compose.ui.ExperimentalComposeUiApi::class,
  androidx.compose.animation.ExperimentalSharedTransitionApi::class,
)

package com.google.aetherux.render

import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.AlignmentLine
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.Placeable
import androidx.compose.ui.layout.layout
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.ParentDataModifierNode
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import kotlin.math.roundToInt

/**
 * The width (px) of a flex item's containing block, which CSS resolves the item's percentage
 * padding and margin against. [FlexMeasurePolicy] records it before measuring the item and the
 * item's padding / margin modifiers read it; -1 (unset) falls back to their incoming max width.
 * Only allocated for items with a percentage edge, so it rarely defeats modifier equality.
 */
internal class ContainingBlock {
  @JvmField var widthPx: Int = -1
}

internal data class FlexItemData(
  val flexGrow: Float = 0f,
  val flexShrink: Float = 1f,
  val flexBasisDp: Dp? = null,
  val flexBasisFraction: Float? = null,
  val alignSelf: String? = null,
  val isFullWidth: Boolean = false,
  val widthDp: Dp? = null,
  val widthFraction: Float? = null,
  val heightDp: Dp? = null,
  val heightFraction: Float? = null,
  val minWidthDp: Dp? = null,
  val maxWidthDp: Dp? = null,
  val minHeightDp: Dp? = null,
  val maxHeightDp: Dp? = null,
  val minWidthFraction: Float? = null,
  val maxWidthFraction: Float? = null,
  val minHeightFraction: Float? = null,
  val maxHeightFraction: Float? = null,
  val margin: TypedEdgeInsets? = null,
  val aspectRatio: Float? = null,
  val hasExplicitWidth: Boolean = false,
  val hasExplicitHeight: Boolean = false,
  /**
   * Set for a `position: absolute`/`fixed` child, which is out of flow (see [FlexMeasurePolicy]).
   */
  val absolute: AbsoluteInsets? = null,
  /** Set when the item has a percentage padding or margin edge (see [ContainingBlock]). */
  val containingBlock: ContainingBlock? = null,
  /**
   * Whether the item is a scroll container or clips (`overflow` other than `visible`) on that axis.
   * Its automatic minimum size there is 0 rather than its content size (CSS Flexbox §4.5).
   */
  val clipsWidth: Boolean = false,
  val clipsHeight: Boolean = false,
  /**
   * The item's resolved padding + border insets, used to floor its border-box `minWidth`,
   * `minHeight`, `width`, `height`, and `flex-basis` (including `flex-basis: 0%` when `flexGrow >
   * 0`) at `padding + border` per CSS Box Sizing Level 3 §3.1 (`box-sizing: border-box`) and CSS
   * Flexbox §9.2.
   */
  val paddingAndBorder: TypedEdgeInsets? = null,
)

/**
 * Typed `LayoutStyle.inset` of an out-of-flow child. Unset (`auto`) edges are `null`. Logical
 * `start`/`end` win over physical `left`/`right`, as in [UpbNode.effectiveInsetLeftDp].
 */
internal data class AbsoluteInsets(
  val left: Dp? = null,
  val top: Dp? = null,
  val right: Dp? = null,
  val bottom: Dp? = null,
  val start: Dp? = null,
  val end: Dp? = null,
) {
  fun effectiveLeft(dir: LayoutDirection): Dp? =
    (if (dir == LayoutDirection.Rtl) end else start) ?: left

  fun effectiveRight(dir: LayoutDirection): Dp? =
    (if (dir == LayoutDirection.Rtl) start else end) ?: right
}

/**
 * The main-axis size of an eager `ScrollView`'s viewport, which the scroll modifier hides from its
 * content (see [FlexMeasurePolicy]). [captureModifier], placed before the scroll modifier, records
 * it each measure pass; the content reads it in the same pass.
 */
internal class ScrollViewportMain(private val horizontal: Boolean) {
  private var viewportPx: Int = -1

  /** Main-axis padding (dp) of the scroll, applied inside it, subtracted from the viewport. */
  @JvmField var paddingMainDp: Float = 0f

  /** The viewport's content-box main size (px), or -1 when the scroll itself is unbounded. */
  fun contentMainPx(density: Density): Int {
    val v = viewportPx
    if (v < 0) return -1
    return (v - with(density) { paddingMainDp.dp.roundToPx() }).coerceAtLeast(0)
  }

  val captureModifier: Modifier = Modifier.layout { measurable, constraints ->
    val max = if (horizontal) constraints.maxWidth else constraints.maxHeight
    viewportPx = if (max == Constraints.Infinity) -1 else max
    val placeable = measurable.measure(constraints)
    layout(placeable.width, placeable.height) { placeable.place(0, 0) }
  }
}

internal data class FlexItemElement(val data: FlexItemData) : ModifierNodeElement<FlexItemNode>() {
  override fun create(): FlexItemNode = FlexItemNode(data)

  override fun update(node: FlexItemNode) {
    node.data = data
  }
}

internal class FlexItemNode(var data: FlexItemData) : Modifier.Node(), ParentDataModifierNode {
  override fun Density.modifyParentData(parentData: Any?): Any = data
}

/**
 * Single-pass CSS Flexbox `MeasurePolicy` for `STACK` (`Row`, `Column`, `FlowRow`, `FlowColumn`),
 * matching Web SSR (`html.rs`) semantics:
 * - `flex_grow > 0` uses `flex-basis: 0%` (`0px`) and distributes free space proportionally.
 * - `flex_shrink` defaults to `1.0` and shrinks overflowing items weighted by `flex_shrink *
 *   flex_basis`.
 * - CSS Flexbox §9.7 freeze-and-redistribute loop clamps items to `[min, max]` main-axis bounds.
 * - Sibling percentage sizes (`widthFraction`, `heightFraction`) resolve against the container's
 *   content box rather than decaying remaining space.
 * - `align_items` and per-child `align_self` (`flex-start`, `center`, `flex-end`, `stretch`) and
 *   multi-line `flex_wrap` with cross-axis `gap` and `align-content` on bounded cross axis.
 * - `auto` margins (`DimensionValue.auto`, CSS Flexbox §8.1): 0 while items are sized; then a
 *   line's positive main-axis free space is split equally among its `auto` main-axis margins before
 *   `justify_content` (which is left with nothing to distribute), and an `auto` cross-axis margin
 *   takes the item's leftover cross space (both `auto` centers it), overriding `align_self` and
 *   suppressing `stretch`.
 * - `position: absolute`/`fixed` children ([FlexItemData.absolute]) are out of flow (CSS Flexbox
 *   §4.1): the in-flow items are laid out without them, then each is sized and placed against the
 *   container's box. A set inset pins its edge (opposing insets with no size stretch it); with both
 *   insets on an axis `auto` it takes its static position, placed as if it were the container's
 *   only item (`justify_content` on the main axis, `align_self`/`align_items` on the cross axis).
 *   The container is the containing block.
 */
internal class FlexMeasurePolicy(
  private val isHorizontal: Boolean,
  private val isWrapped: Boolean,
  private val spacing: Dp,
  private val gapFraction: Float?,
  private val justifyContent: String?,
  private val alignItems: String?,
  /**
   * Set for the content of an eager `ScrollView`, which is measured with an unbounded main axis:
   * items still flex against the scroll viewport's size, as CSS flexes the items of an `overflow:
   * auto` flex container, and the content is at least the viewport long.
   */
  private val scrollViewport: ScrollViewportMain? = null,
  private val isReverse: Boolean = false,
  private val isWrapReverse: Boolean = false,
  private val rowSpacing: Dp? = null,
  private val columnSpacing: Dp? = null,
  private val rowGapFraction: Float? = null,
  private val columnGapFraction: Float? = null,
  private val alignContent: String? = null,
) : MeasurePolicy {

  // A pending SUSPENSE's content stays composed but is neither measured nor placed (README §7
  // rule 4d): it lays out no box and draws nothing until the suspense settles.
  override fun MeasureScope.measure(
    measurables: List<Measurable>,
    constraints: Constraints,
  ): MeasureResult = measureVisible(withoutSuspenseHidden(measurables), constraints)

  private fun MeasureScope.measureVisible(
    measurables: List<Measurable>,
    constraints: Constraints,
  ): MeasureResult {
    if (measurables.none { (it.parentData as? FlexItemData)?.absolute != null }) {
      return measureInFlow(measurables, constraints)
    }
    val inFlow = measurables.filter { (it.parentData as? FlexItemData)?.absolute == null }
    val outOfFlow = measurables.filter { (it.parentData as? FlexItemData)?.absolute != null }
    val flow = measureInFlow(inFlow, constraints)
    val w = flow.width
    val h = flow.height
    for (m in outOfFlow) (m.parentData as FlexItemData).containingBlock?.widthPx = w
    val placed = outOfFlow.map { measureAbsolute(it, w, h) }
    // Positioned boxes paint above in-flow ones in CSS, so they are placed last.
    return layout(w, h, flow.alignmentLines) {
      flow.placeChildren()
      for (a in placed) a.placeable.place(a.x, a.y)
    }
  }

  private class AbsolutePlacement(val placeable: Placeable, val x: Int, val y: Int)

  /** Sizes and places one out-of-flow child in a [containerW] x [containerH] containing block. */
  private fun MeasureScope.measureAbsolute(
    measurable: Measurable,
    containerW: Int,
    containerH: Int,
  ): AbsolutePlacement {
    val s = measurable.parentData as FlexItemData
    val a = s.absolute!!
    val leftDp = a.effectiveLeft(layoutDirection)
    val rightDp = a.effectiveRight(layoutDirection)
    val l = leftDp?.roundToPx()
    val r = rightDp?.roundToPx()
    val t = a.top?.roundToPx()
    val b = a.bottom?.roundToPx()
    val hasW = s.isFullWidth || s.widthDp != null || s.widthFraction != null
    val hasH = s.heightDp != null || s.heightFraction != null
    // Opposing insets with no size fix the (margin-box) size; otherwise it shrinks to fit.
    val stretchW =
      if (!hasW && l != null && r != null) (containerW - l - r).coerceAtLeast(0) else null
    val stretchH =
      if (!hasH && t != null && b != null) (containerH - t - b).coerceAtLeast(0) else null
    val p =
      measurable.measure(
        Constraints(
          minWidth = stretchW ?: 0,
          maxWidth = stretchW ?: containerW,
          minHeight = stretchH ?: 0,
          maxHeight = stretchH ?: containerH,
        )
      )

    // Static position: placed as if it were the container's only item.
    val align = (s.alignSelf ?: alignItems)?.trim()?.lowercase()
    val isRtl = layoutDirection == LayoutDirection.Rtl
    val staticX: Int
    val staticY: Int
    if (isHorizontal) {
      val main =
        computeMainPositions(intArrayOf(p.width), containerW, 0, justifyContent, isRtl, isReverse)[
          0]
      val relMain = if (isReverse) containerW - p.width - main else main
      staticX = if (isRtl) containerW - p.width - relMain else relMain
      val cOff = resolveCrossAlignOffset(align, containerH - p.height, isRtl)
      staticY = if (isWrapReverse) containerH - p.height - cOff else cOff
    } else {
      val cOff = resolveCrossAlignOffset(align, containerW - p.width, isRtl)
      val relCross = if (isWrapReverse) containerW - p.width - cOff else cOff
      staticX = if (isRtl) containerW - p.width - relCross else relCross
      val main =
        computeMainPositions(intArrayOf(p.height), containerH, 0, justifyContent, isRtl, isReverse)[
          0]
      staticY = if (isReverse) containerH - p.height - main else main
    }
    val x = l ?: r?.let { containerW - it - p.width } ?: staticX
    val y = t ?: b?.let { containerH - it - p.height } ?: staticY

    // The child's own modifier chain already offsets it by its insets (`absoluteOffset` in
    // `UiViewportCanvas`, anchor + offset, as `Box` parents use it), so place the anchor.
    val selfOffX =
      (if (leftDp != null && leftDp != 0.dp) leftDp else -(rightDp ?: 0.dp)).roundToPx()
    val selfOffY = (if (a.top != null && a.top != 0.dp) a.top else -(a.bottom ?: 0.dp)).roundToPx()
    return AbsolutePlacement(p, x - selfOffX, y - selfOffY)
  }

  private fun MeasureScope.measureInFlow(
    measurables: List<Measurable>,
    constraints: Constraints,
  ): MeasureResult {
    val n = measurables.size
    if (n == 0) {
      return layout(constraints.minWidth, constraints.minHeight) {}
    }

    val mainMin = if (isHorizontal) constraints.minWidth else constraints.minHeight
    val mainMax = if (isHorizontal) constraints.maxWidth else constraints.maxHeight
    val crossMin = if (isHorizontal) constraints.minHeight else constraints.minWidth
    val crossMax = if (isHorizontal) constraints.maxHeight else constraints.maxWidth
    val hasBoundedMain = mainMax != Constraints.Infinity
    val hasBoundedCross = crossMax != Constraints.Infinity

    val mainSpacing = (if (isHorizontal) columnSpacing else rowSpacing) ?: spacing
    val crossSpacing = (if (isHorizontal) rowSpacing else columnSpacing) ?: spacing
    val mainGapFrac = (if (isHorizontal) columnGapFraction else rowGapFraction) ?: gapFraction
    val crossGapFrac = (if (isHorizontal) rowGapFraction else columnGapFraction) ?: gapFraction

    val gapPx =
      if (mainGapFrac != null && hasBoundedMain) {
        (mainMax * mainGapFrac).roundToInt().coerceAtLeast(0)
      } else {
        mainSpacing.roundToPx().coerceAtLeast(0)
      }
    val crossGapPx =
      if (crossGapFrac != null && hasBoundedCross) {
        (crossMax * crossGapFrac).roundToInt().coerceAtLeast(0)
      } else {
        crossSpacing.roundToPx().coerceAtLeast(0)
      }

    val parentAlignNorm = alignItems?.trim()?.lowercase()
    val parentIsStretch = parentAlignNorm == null || parentAlignNorm == "stretch"

    val refW = if (constraints.hasBoundedWidth) constraints.maxWidth else Constraints.Infinity
    val refH = if (constraints.hasBoundedHeight) constraints.maxHeight else Constraints.Infinity
    val mRefW = if (constraints.hasBoundedWidth) constraints.maxWidth else 0

    val specs = Array(n) { (measurables[it].parentData as? FlexItemData) ?: FlexItemData() }
    for (s in specs) s.containingBlock?.widthPx = mRefW
    val mMain = IntArray(n)
    val mCross = IntArray(n)
    val mBottomArr = IntArray(n)
    val minMainBound = IntArray(n)
    val maxMainBound = IntArray(n)
    val minCrossBound = IntArray(n)
    val maxCrossBound = IntArray(n)
    val padBorderMain = IntArray(n)
    val explicitMain = arrayOfNulls<Int>(n)
    val specifiedMain = arrayOfNulls<Int>(n)
    val explicitCross = arrayOfNulls<Int>(n)
    val childStretchCross = BooleanArray(n)
    // `auto` margin edges by axis. `placeRelative` mirrors x in RTL, so there the physical right
    // edge is the start of the horizontal axis.
    val isRtl = layoutDirection == LayoutDirection.Rtl
    val autoMainStart = BooleanArray(n)
    val autoMainEnd = BooleanArray(n)
    val autoCrossStart = BooleanArray(n)
    val autoCrossEnd = BooleanArray(n)

    for (i in 0 until n) {
      val s = specs[i]
      val m = s.margin
      if (m != null && m.hasAuto) {
        // Logical `start`/`end` win over physical `left`/`right` (see `effectiveLeft`).
        val l = m.effectiveLeft(layoutDirection)?.isAuto == true
        val t = m.top?.isAuto == true
        val r = m.effectiveRight(layoutDirection)?.isAuto == true
        val b = m.bottom?.isAuto == true
        val inlineStart = if (isRtl) r else l
        val inlineEnd = if (isRtl) l else r
        val rawMainStart = if (isHorizontal) inlineStart else t
        val rawMainEnd = if (isHorizontal) inlineEnd else b
        val rawCrossStart = if (isHorizontal) t else inlineStart
        val rawCrossEnd = if (isHorizontal) b else inlineEnd
        autoMainStart[i] = if (isReverse) rawMainEnd else rawMainStart
        autoMainEnd[i] = if (isReverse) rawMainStart else rawMainEnd
        autoCrossStart[i] = if (isWrapReverse) rawCrossEnd else rawCrossStart
        autoCrossEnd[i] = if (isWrapReverse) rawCrossStart else rawCrossEnd
      }
      val b = resolveItemBounds(s, refW, refH, mRefW)
      mBottomArr[i] = b.mBottom
      mMain[i] = b.mMain
      mCross[i] = b.mCross
      minMainBound[i] = b.minMain
      maxMainBound[i] = b.maxMain
      minCrossBound[i] = b.minCross
      maxCrossBound[i] = b.maxCross
      padBorderMain[i] = b.padBorderMain
      val basisPx: Int? =
        when {
          s.flexBasisFraction != null && hasBoundedMain ->
            (mainMax * s.flexBasisFraction).roundToInt().coerceAtLeast(b.padBorderMain)
          s.flexBasisDp != null -> s.flexBasisDp.roundToPx().coerceAtLeast(b.padBorderMain)
          else -> null
        }
      specifiedMain[i] = b.specifiedMain
      explicitMain[i] = basisPx ?: specifiedMain[i]
      explicitCross[i] = b.expCross

      val selfNorm = s.alignSelf?.trim()?.lowercase()
      val wantsStretch = if (selfNorm != null) selfNorm == "stretch" else parentIsStretch
      val hasExpCross =
        if (isHorizontal) (b.expBH != null || s.hasExplicitHeight)
        else (b.expBW != null || s.hasExplicitWidth)
      // An `auto` cross-axis margin wins over `stretch` (CSS Flexbox §9.4 step 11).
      childStretchCross[i] = wantsStretch && !hasExpCross && !autoCrossStart[i] && !autoCrossEnd[i]
    }

    val placeables = arrayOfNulls<Placeable>(n)

    if (isWrapped) {
      val wBaseMain = IntArray(n)
      val wHypMain = IntArray(n)
      for (i in 0 until n) {
        val s = specs[i]
        if (s.flexGrow > 0f && hasBoundedMain) {
          // A growing item's basis is 0% unless one is authored, as the web projects `flex_grow`
          // (`flex-grow: N; flex-basis: 0%`, client/web/ssr atomic.rs). CSS `min-width` /
          // `min-height: auto` (Flexbox 4.5) still keeps it at least its min-content size, as
          // `applyAutoMinMain` does on a single line, so a line without free space never
          // squeezes it below its content.
          val authoredMin =
            if (isHorizontal) s.minWidthDp != null || s.minWidthFraction != null
            else s.minHeightDp != null || s.minHeightFraction != null
          val clipsMain = if (isHorizontal) s.clipsWidth else s.clipsHeight
          if (!authoredMin && !clipsMain) {
            val expC = explicitCross[i]
            val crossPx =
              if (expC != null) (expC + mCross[i]).coerceAtMost(crossMax) else Constraints.Infinity
            val outer =
              try {
                if (isHorizontal) measurables[i].minIntrinsicWidth(crossPx)
                else measurables[i].minIntrinsicHeight(crossPx)
              } catch (e: IllegalStateException) {
                -1
              }
            if (outer >= 0) {
              var content = (outer - mMain[i]).coerceAtLeast(0)
              specifiedMain[i]?.let { content = minOf(content, it) }
              content = minOf(content, maxMainBound[i])
              if (content > minMainBound[i]) minMainBound[i] = content
            }
          }
          val base = explicitMain[i] ?: padBorderMain[i]
          wBaseMain[i] = base
          wHypMain[i] = base.coerceIn(minMainBound[i], maxMainBound[i])
        } else {
          val expM = explicitMain[i]?.coerceIn(minMainBound[i], maxMainBound[i])
          val cMinM = if (expM != null) (expM + mMain[i]).coerceAtMost(mainMax) else 0
          val cMaxM = if (expM != null) cMinM else mainMax

          val expC = explicitCross[i]
          val cMinC = if (expC != null) (expC + mCross[i]).coerceAtMost(crossMax) else 0
          val cMaxC = if (expC != null) cMinC else crossMax

          val childConstraints =
            if (isHorizontal) Constraints(cMinM, cMaxM, cMinC, cMaxC)
            else Constraints(cMinC, cMaxC, cMinM, cMaxM)
          val p = measurables[i].measure(childConstraints)
          placeables[i] = p
          val innerM = ((if (isHorizontal) p.width else p.height) - mMain[i]).coerceAtLeast(0)
          wBaseMain[i] = innerM
          wHypMain[i] = innerM
        }
      }

      val lines = mutableListOf<IntArray>()
      var currentLine = IntArray(n)
      var currentCount = 0
      var currentMain = 0
      for (i in 0 until n) {
        val p = placeables[i]
        val itemMain =
          if (p != null) (if (isHorizontal) p.width else p.height)
          else (wHypMain[i] + mMain[i]).coerceAtMost(mainMax)
        val needed = if (currentCount == 0) itemMain else currentMain + gapPx + itemMain
        if (currentCount > 0 && hasBoundedMain && needed > mainMax) {
          lines.add(currentLine.copyOf(currentCount))
          currentLine = IntArray(n)
          currentLine[0] = i
          currentCount = 1
          currentMain = itemMain
        } else {
          currentLine[currentCount++] = i
          currentMain = needed
        }
      }
      if (currentCount > 0) {
        lines.add(currentLine.copyOf(currentCount))
      }

      val numLines = lines.size
      val lineNaturalCross = IntArray(numLines)
      var maxLineMain = 0
      for (l in 0 until numLines) {
        val line = lines[l]
        if (hasBoundedMain && line.any { placeables[it] == null }) {
          val lineCount = line.size
          val lineGaps = gapPx * (lineCount - 1).coerceAtLeast(0)
          val lineMargins = line.sumOf { mMain[it] }
          val availableInner = (mainMax - lineGaps - lineMargins).coerceAtLeast(0)
          val sumHypInner = line.sumOf { wHypMain[it] }
          val isGrowing = availableInner >= sumHypInner
          val resolvedInner = IntArray(lineCount) { pos -> wHypMain[line[pos]] }
          val frozen =
            BooleanArray(lineCount) { pos ->
              val idx = line[pos]
              !isGrowing || specs[idx].flexGrow <= 0f || wBaseMain[idx] > wHypMain[idx]
            }
          for (pass in 0..lineCount) {
            if (frozen.all { it }) break
            var usedFrozen = 0
            var unfrozenBase = 0
            var totalGrow = 0f
            for (pos in 0 until lineCount) {
              val idx = line[pos]
              if (frozen[pos]) {
                usedFrozen += resolvedInner[pos]
              } else {
                unfrozenBase += wBaseMain[idx]
                totalGrow += specs[idx].flexGrow
              }
            }
            val freeSpace = availableInner - usedFrozen - unfrozenBase
            if (freeSpace <= 0 || totalGrow <= 0f) {
              for (pos in 0 until lineCount) {
                if (!frozen[pos]) {
                  val idx = line[pos]
                  resolvedInner[pos] = wHypMain[idx].coerceIn(minMainBound[idx], maxMainBound[idx])
                  frozen[pos] = true
                }
              }
              break
            }
            val tentative = IntArray(lineCount)
            val rawRounded = IntArray(lineCount)
            var totalViolation = 0
            val growDenom = maxOf(totalGrow, 1f)
            for (pos in 0 until lineCount) {
              if (!frozen[pos]) {
                val idx = line[pos]
                val rawTarget =
                  wBaseMain[idx].toFloat() + freeSpace.toFloat() * (specs[idx].flexGrow / growDenom)
                val rounded = rawTarget.roundToInt()
                val clamped = rounded.coerceIn(minMainBound[idx], maxMainBound[idx])
                rawRounded[pos] = rounded
                tentative[pos] = clamped
                totalViolation += clamped - rounded
              }
            }
            if (totalViolation == 0) {
              var distributed = 0
              var accWeight = 0f
              for (pos in 0 until lineCount) {
                if (!frozen[pos]) {
                  val idx = line[pos]
                  accWeight += specs[idx].flexGrow
                  val cumShare = (freeSpace.toFloat() * (accWeight / growDenom)).roundToInt()
                  val itemShare = cumShare - distributed
                  distributed = cumShare
                  resolvedInner[pos] =
                    (wBaseMain[idx] + itemShare).coerceIn(minMainBound[idx], maxMainBound[idx])
                  frozen[pos] = true
                }
              }
              break
            }
            for (pos in 0 until lineCount) {
              if (!frozen[pos]) {
                val violation = tentative[pos] - rawRounded[pos]
                if (if (totalViolation > 0) violation > 0 else violation < 0) {
                  resolvedInner[pos] = tentative[pos]
                  frozen[pos] = true
                }
              }
            }
          }
          for (pos in 0 until lineCount) {
            val idx = line[pos]
            if (
              placeables[idx] == null && (!childStretchCross[idx] || explicitCross[idx] != null)
            ) {
              val cM = (resolvedInner[pos] + mMain[idx]).coerceAtMost(mainMax)
              val expC = explicitCross[idx]
              val cMinC = if (expC != null) (expC + mCross[idx]).coerceAtMost(crossMax) else 0
              val cMaxC = if (expC != null) cMinC else crossMax
              val childConstraints =
                if (isHorizontal) Constraints(cM, cM, cMinC, cMaxC)
                else Constraints(cMinC, cMaxC, cM, cM)
              placeables[idx] = measurables[idx].measure(childConstraints)
            }
          }
          var lineMaxCross =
            if (numLines == 1 && crossMin == crossMax && hasBoundedCross) crossMax else 0
          for (pos in 0 until lineCount) {
            val p = placeables[line[pos]] ?: continue
            val c = (if (isHorizontal) p.height else p.width).coerceAtMost(crossMax)
            if (c > lineMaxCross) lineMaxCross = c
          }
          val natCross = IntArray(lineCount)
          var tallestPos = -1
          var maxUnmeasuredNatCross = -1
          var natCrossKnown = true
          for (pos in 0 until lineCount) {
            val idx = line[pos]
            if (placeables[idx] != null) continue
            val cM = (resolvedInner[pos] + mMain[idx]).coerceAtMost(mainMax)
            val rawOuterC =
              try {
                if (isHorizontal) measurables[idx].maxIntrinsicHeight(cM)
                else measurables[idx].maxIntrinsicWidth(cM)
              } catch (e: IllegalStateException) {
                natCrossKnown = false
                0
              }
            val borderC =
              (rawOuterC - mCross[idx])
                .coerceAtLeast(0)
                .coerceIn(minCrossBound[idx], maxCrossBound[idx])
            val outerC = (borderC + mCross[idx]).coerceAtMost(crossMax)
            natCross[pos] = outerC
            if (outerC > maxUnmeasuredNatCross) {
              maxUnmeasuredNatCross = outerC
              tallestPos = pos
            }
          }
          if (tallestPos >= 0 && maxUnmeasuredNatCross > lineMaxCross) {
            val idx = line[tallestPos]
            val cM = (resolvedInner[tallestPos] + mMain[idx]).coerceAtMost(mainMax)
            val minC =
              if (lineMaxCross > 0) {
                val sb =
                  (lineMaxCross - mCross[idx])
                    .coerceAtLeast(0)
                    .coerceIn(minCrossBound[idx], maxCrossBound[idx])
                (sb + mCross[idx]).coerceAtMost(crossMax)
              } else {
                (minCrossBound[idx] + mCross[idx]).coerceAtMost(crossMax)
              }
            val maxC =
              (maxCrossBound[idx] + mCross[idx])
                .coerceAtMost(crossMax)
                .let {
                  if (natCrossKnown && maxUnmeasuredNatCross > 0) minOf(it, maxUnmeasuredNatCross)
                  else it
                }
                .coerceAtLeast(minC)
            val childConstraints =
              if (isHorizontal) Constraints(cM, cM, minC, maxC) else Constraints(minC, maxC, cM, cM)
            val p = measurables[idx].measure(childConstraints)
            placeables[idx] = p
            val measuredC = (if (isHorizontal) p.height else p.width).coerceAtMost(crossMax)
            if (measuredC > lineMaxCross) lineMaxCross = measuredC
          }
          for (pos in 0 until lineCount) {
            val idx = line[pos]
            if (placeables[idx] != null) continue
            val cM = (resolvedInner[pos] + mMain[idx]).coerceAtMost(mainMax)
            val (cMinC, cMaxC) =
              if (lineMaxCross > 0) {
                val sb =
                  (lineMaxCross - mCross[idx])
                    .coerceAtLeast(0)
                    .coerceIn(minCrossBound[idx], maxCrossBound[idx])
                val c = (sb + mCross[idx]).coerceAtMost(crossMax)
                val maxC =
                  if (natCross[pos] > lineMaxCross) {
                    (maxCrossBound[idx] + mCross[idx]).coerceAtMost(crossMax).coerceAtLeast(c)
                  } else {
                    c
                  }
                c to maxC
              } else {
                val minC = (minCrossBound[idx] + mCross[idx]).coerceAtMost(crossMax)
                val maxC =
                  (maxCrossBound[idx] + mCross[idx]).coerceAtMost(crossMax).coerceAtLeast(minC)
                minC to maxC
              }
            val childConstraints =
              if (isHorizontal) Constraints(cM, cM, cMinC, cMaxC)
              else Constraints(cMinC, cMaxC, cM, cM)
            val p = measurables[idx].measure(childConstraints)
            placeables[idx] = p
            val measuredC = (if (isHorizontal) p.height else p.width).coerceAtMost(crossMax)
            if (measuredC > lineMaxCross) lineMaxCross = measuredC
          }
        }
        var lMain = 0
        var lCross = 0
        for (k in line.indices) {
          val p = placeables[line[k]]!!
          val m = if (isHorizontal) p.width else p.height
          val c = if (isHorizontal) p.height else p.width
          lMain += if (k == 0) m else gapPx + m
          if (c > lCross) lCross = c
        }
        lineNaturalCross[l] = lCross
        if (lMain > maxLineMain) maxLineMain = lMain
      }

      val totalNaturalCross = lineNaturalCross.sum() + crossGapPx * (numLines - 1).coerceAtLeast(0)
      val containerMain =
        if (mainMin == mainMax && hasBoundedMain) mainMax
        else maxLineMain.coerceIn(mainMin, mainMax)
      val containerCross =
        if (crossMin == crossMax && hasBoundedCross) crossMax
        else totalNaturalCross.coerceIn(crossMin, crossMax)

      val alignContentNorm = alignContent?.trim()?.lowercase()
      val isAlignContentStretch =
        alignContentNorm == null || alignContentNorm == "stretch" || alignContentNorm == "normal"
      val freeCrossTotal = (containerCross - totalNaturalCross).coerceAtLeast(0)
      val stretchLines =
        isAlignContentStretch &&
          crossMin == crossMax &&
          hasBoundedCross &&
          containerCross > totalNaturalCross &&
          numLines > 0
      val extraCrossTotal = if (stretchLines) freeCrossTotal else 0
      val (initialCrossCursor, extraLineGap) =
        if (!stretchLines && hasBoundedCross && freeCrossTotal > 0 && numLines > 0) {
          when (alignContentNorm) {
            "flex-end",
            "end" -> freeCrossTotal to 0
            "center" -> (freeCrossTotal / 2) to 0
            "space-between" -> if (numLines > 1) 0 to (freeCrossTotal / (numLines - 1)) else 0 to 0
            "space-around" -> (freeCrossTotal / (2 * numLines)) to (freeCrossTotal / numLines)
            "space-evenly" -> (freeCrossTotal / (numLines + 1)) to (freeCrossTotal / (numLines + 1))
            else -> 0 to 0
          }
        } else {
          0 to 0
        }

      val itemMainPos = IntArray(n)
      val itemCrossPos = IntArray(n)
      var crossCursor = initialCrossCursor
      var extraDistributed = 0

      for (l in 0 until numLines) {
        val line = lines[l]
        val cumExtra =
          if (stretchLines) ((extraCrossTotal.toFloat() * (l + 1)) / numLines).roundToInt() else 0
        val lineExtra = cumExtra - extraDistributed
        extraDistributed = cumExtra
        val lineCrossSize = lineNaturalCross[l] + lineExtra
        val lineCrossOrigin =
          if (isWrapReverse) containerCross - crossCursor - lineCrossSize else crossCursor

        val lineSizes =
          IntArray(line.size) { idx ->
            val p = placeables[line[idx]]!!
            if (isHorizontal) p.width else p.height
          }
        val lineMainPositions =
          autoMarginMainPositions(
            lineSizes,
            containerMain,
            gapPx,
            BooleanArray(line.size) { autoMainStart[line[it]] },
            BooleanArray(line.size) { autoMainEnd[line[it]] },
          )
            ?: computeMainPositions(
              lineSizes,
              containerMain,
              gapPx,
              justifyContent,
              isRtl,
              isReverse,
            )
        for (k in line.indices) {
          val childIdx = line[k]
          val p = placeables[childIdx]!!
          val itemMain = lineSizes[k]
          val itemCross = if (isHorizontal) p.height else p.width
          val effAlign = (specs[childIdx].alignSelf ?: alignItems)?.trim()?.lowercase() ?: "stretch"
          val cOffset =
            autoMarginCrossOffset(
              lineCrossSize,
              itemCross,
              autoCrossStart[childIdx],
              autoCrossEnd[childIdx],
            ) ?: resolveCrossAlignOffset(effAlign, lineCrossSize - itemCross, isRtl)
          val mStartPos = lineMainPositions[k]
          itemMainPos[childIdx] = if (isReverse) containerMain - mStartPos - itemMain else mStartPos
          itemCrossPos[childIdx] =
            if (isWrapReverse) lineCrossOrigin + (lineCrossSize - itemCross - cOffset)
            else lineCrossOrigin + cOffset
        }
        crossCursor += lineCrossSize + crossGapPx + extraLineGap
      }

      val layoutW = if (isHorizontal) containerMain else containerCross
      val layoutH = if (isHorizontal) containerCross else containerMain
      return layout(layoutW, layoutH) {
        for (i in 0 until n) {
          val p = placeables[i]!!
          if (isHorizontal) {
            p.placeRelative(itemMainPos[i], itemCrossPos[i])
          } else {
            p.placeRelative(itemCrossPos[i], itemMainPos[i])
          }
        }
      }
    }

    // Single-line (!isWrapped) Flexbox algorithm:
    val exactCross = crossMin == crossMax && hasBoundedCross
    val maxExplicitOuterCross =
      (0 until n).maxOfOrNull { idx ->
        ((explicitCross[idx] ?: 0) + mCross[idx]).coerceAtMost(crossMax)
      } ?: 0
    val initialStretchCross = if (exactCross) crossMax else maxOf(crossMin, maxExplicitOuterCross)

    val baseMain = IntArray(n)
    val hypMain = IntArray(n)
    val mainExact = hasBoundedMain && mainMin == mainMax
    // A column whose height is not fixed by its parent (CSS: indefinite main size, e.g. an
    // auto-height column measured for its content, or one inside a `Box`) sizes to its content:
    // a `flex_grow` item's 0% basis resolves as `content` and there is no free space to grow
    // into. Rows keep filling the available width, as a block-level flex row does in CSS. An
    // unbounded column keeps the 0 basis so a scrolling grow item is never measured with an
    // infinite height.
    val contentSizedGrow = !isHorizontal && hasBoundedMain && !mainExact && mainMin == 0
    val totalGaps = if (n > 1) gapPx * (n - 1) else 0
    val totalMargins = mMain.sum()

    // CSS `min-width` / `min-height: auto` on a flex item (Flexbox §4.5): unless authored, or the
    // item clips on the main axis, its minimum main size is its min-content size (capped by an
    // explicit size and the max). Raised into `minMainBound`, so a growing item with a 0 basis is
    // never squeezed below its content, as on web. A child whose layout cannot answer intrinsic
    // queries (a lazy list, `SubcomposeLayout`) keeps a 0 minimum.
    fun applyAutoMinMain(i: Int) {
      val s = specs[i]
      val authored =
        if (isHorizontal) s.minWidthDp != null || s.minWidthFraction != null
        else s.minHeightDp != null || s.minHeightFraction != null
      val clips = if (isHorizontal) s.clipsWidth else s.clipsHeight
      if (authored || clips) return
      val expC = explicitCross[i]
      val crossPx =
        when {
          expC != null -> (expC + mCross[i]).coerceAtMost(crossMax)
          childStretchCross[i] && initialStretchCross > 0 -> initialStretchCross
          else -> Constraints.Infinity
        }
      val outer =
        try {
          if (isHorizontal) measurables[i].minIntrinsicWidth(crossPx)
          else measurables[i].minIntrinsicHeight(crossPx)
        } catch (e: IllegalStateException) {
          return
        }
      var content = (outer - mMain[i]).coerceAtLeast(0)
      specifiedMain[i]?.let { content = minOf(content, it) }
      content = minOf(content, maxMainBound[i])
      if (content > minMainBound[i]) minMainBound[i] = content
    }

    // Pass 1: Resolve non-growing, auto-main-size children's flexBasis.
    // Compose measures each child at most once per pass. When a child's single `measure()` call
    // must wait for a later pass — either Pass 2 after flex shrinking in a multi-item bounded row,
    // or Pass 3 once an indefinite line cross size is established for cross-stretched items — its
    // main basis (CSS `max-content`) is resolved via `maxIntrinsicWidth`/`maxIntrinsicHeight`.
    fun measureAutoMain(i: Int, cMaxM: Int) {
      val expC = explicitCross[i]
      val deferForStretch = !exactCross && n > 1 && childStretchCross[i] && expC == null
      val deferForShrink = isHorizontal && hasBoundedMain && n > 1 && specs[i].flexShrink > 0f
      if (deferForStretch || deferForShrink) {
        val crossPx =
          when {
            expC != null -> (expC + mCross[i]).coerceAtMost(crossMax)
            childStretchCross[i] && initialStretchCross > 0 -> initialStretchCross
            else -> crossMax
          }
        val outer =
          try {
            if (isHorizontal) measurables[i].maxIntrinsicWidth(crossPx)
            else measurables[i].maxIntrinsicHeight(crossPx)
          } catch (e: IllegalStateException) {
            -1
          }
        if (outer >= 0) {
          val clampedOuter = outer.coerceAtMost(cMaxM)
          val b = (clampedOuter - mMain[i]).coerceAtLeast(0)
          baseMain[i] = b
          hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
          return
        }
      }
      val cMinM = 0
      val (cMinC, cMaxC) =
        if (expC != null) {
          val c = expC + mCross[i]
          c to c
        } else if (childStretchCross[i] && initialStretchCross > 0) {
          val sb =
            (initialStretchCross - mCross[i])
              .coerceAtLeast(0)
              .coerceIn(minCrossBound[i], maxCrossBound[i])
          val c = (sb + mCross[i]).coerceAtMost(crossMax)
          c to c
        } else if (childStretchCross[i] && !exactCross) {
          // A stretched item of a line whose cross size is indefinite (a lone item, measured here
          // rather than in Pass 3): the line's cross size is the item's own max-content size (CSS
          // Flexbox §9.4), not all the space on offer, which a stretched block-level child's
          // `fillMaxWidth()` would otherwise fill.
          val natOuterC =
            try {
              if (isHorizontal) measurables[i].maxIntrinsicHeight(cMaxM)
              else measurables[i].maxIntrinsicWidth(cMaxM)
            } catch (e: IllegalStateException) {
              0
            }
          0 to (if (natOuterC > 0) minOf(crossMax, natOuterC) else crossMax)
        } else {
          0 to crossMax
        }
      val childConstraints =
        if (isHorizontal) Constraints(cMinM, cMaxM, cMinC, cMaxC)
        else Constraints(cMinC, cMaxC, cMinM, cMaxM)
      val p = measurables[i].measure(childConstraints)
      placeables[i] = p
      val measuredOuterM = if (isHorizontal) p.width else p.height
      val b = (measuredOuterM - mMain[i]).coerceAtLeast(0)
      baseMain[i] = b
      hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
    }

    for (i in 0 until n) {
      val s = specs[i]
      val hasExplicitBasis =
        s.flexBasisDp != null || (s.flexBasisFraction != null && hasBoundedMain)
      if (hasExplicitBasis && explicitMain[i] != null) {
        val b = explicitMain[i]!!
        baseMain[i] = b
        val specM = specifiedMain[i]
        if (specM == null || b < specM) {
          applyAutoMinMain(i)
        }
        hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
      } else if (s.flexGrow > 0f && !(contentSizedGrow && explicitMain[i] == null)) {
        val b = padBorderMain[i]
        baseMain[i] = b
        applyAutoMinMain(i)
        hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
      } else if (explicitMain[i] != null) {
        val b = explicitMain[i]!!
        baseMain[i] = b
        hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
      } else {
        measureAutoMain(i, mainMax)
      }
    }

    val sumHypMain = hypMain.sum()
    val targetBorderMain = IntArray(n)
    val scrollMain = if (!hasBoundedMain) scrollViewport?.contentMainPx(this) ?: -1 else -1
    // A column with an indefinite height takes its content size clamped by its min/max height
    // (CSS Flexbox §9.2 step 4 / §9.3), so `min-height` gives `flex_grow` items room to grow.
    val contentLineBorderMain =
      if (scrollMain >= 0) {
        (scrollMain - totalGaps - totalMargins).coerceAtLeast(0)
      } else if (!isHorizontal && !mainExact) {
        val content = sumHypMain.toLong() + totalGaps + totalMargins
        val clamped = content.coerceIn(mainMin.toLong(), mainMax.toLong()).toInt()
        (clamped - totalGaps - totalMargins).coerceAtLeast(0)
      } else {
        null
      }

    if (!hasBoundedMain && contentLineBorderMain == null) {
      for (i in 0 until n) {
        targetBorderMain[i] = hypMain[i]
      }
    } else {
      val availBorderMain =
        contentLineBorderMain ?: (mainMax - totalGaps - totalMargins).coerceAtLeast(0)
      if (sumHypMain > availBorderMain) {
        for (i in 0 until n) {
          // An auto-main item whose basis came from an intrinsic query (`measureAutoMain`'s
          // deferred path) was never measured, so it has no min-content floor yet.
          // Only those: an item with an explicit main size has no auto-main measurement to stand
          // in for, and its intrinsic size reports that explicit size, which would stop it
          // shrinking at all (an empty `width: 150px` box has a 0 content minimum in CSS).
          if (
            placeables[i] == null &&
              explicitMain[i] == null &&
              specs[i].flexGrow <= 0f &&
              specs[i].flexShrink > 0f
          ) {
            applyAutoMinMain(i)
            hypMain[i] = baseMain[i].coerceIn(minMainBound[i], maxMainBound[i])
          }
        }
      }
      solveFlexLineMainSizes(
        specs = specs,
        baseMain = baseMain,
        hypMain = hypMain,
        minMainBound = minMainBound,
        maxMainBound = maxMainBound,
        availBorderMain = availBorderMain,
        sumHypMain = sumHypMain,
        targetBorderMain = targetBorderMain,
      )
    }

    // Pass 2: Measure unmeasured children that do NOT stretch on the cross axis (or have
    // explicitCross).
    for (i in 0 until n) {
      if (placeables[i] != null) continue
      if (childStretchCross[i] && explicitCross[i] == null) continue
      // Not clamped to the container: a rigid item overflows it, as in CSS.
      val solvedOuterM = targetBorderMain[i] + mMain[i]
      val expC = explicitCross[i]
      val (cMinC, cMaxC) =
        if (expC != null) {
          val c = expC + mCross[i]
          c to c
        } else {
          0 to crossMax
        }
      val childConstraints =
        if (isHorizontal) Constraints(solvedOuterM, solvedOuterM, cMinC, cMaxC)
        else Constraints(cMinC, cMaxC, solvedOuterM, solvedOuterM)
      placeables[i] = measurables[i].measure(childConstraints)
    }

    // Pass 3: Measure remaining cross-stretched children using the known line cross size.
    var maxMeasuredCross = initialStretchCross
    for (i in 0 until n) {
      val p = placeables[i] ?: continue
      val c = (if (isHorizontal) p.height else p.width).coerceAtMost(crossMax)
      if (c > maxMeasuredCross) maxMeasuredCross = c
    }

    if (exactCross) {
      val stretchLineCross = crossMax
      for (i in 0 until n) {
        if (placeables[i] != null) continue
        // Not clamped to the container: a rigid item overflows it, as in CSS.
        val solvedOuterM = targetBorderMain[i] + mMain[i]
        val sb =
          (stretchLineCross - mCross[i])
            .coerceAtLeast(0)
            .coerceIn(minCrossBound[i], maxCrossBound[i])
        val c = (sb + mCross[i]).coerceAtMost(crossMax)
        val childConstraints =
          if (isHorizontal) Constraints(solvedOuterM, solvedOuterM, c, c)
          else Constraints(c, c, solvedOuterM, solvedOuterM)
        placeables[i] = measurables[i].measure(childConstraints)
      }
    } else {
      var unmeasuredCount = 0
      var lastUnmeasuredIdx = -1
      for (i in 0 until n) {
        if (placeables[i] == null) {
          unmeasuredCount++
          lastUnmeasuredIdx = i
        }
      }
      if (unmeasuredCount == 1 && maxMeasuredCross == 0) {
        val i = lastUnmeasuredIdx
        val solvedOuterM = targetBorderMain[i] + mMain[i]
        val minC = (minCrossBound[i] + mCross[i]).coerceAtMost(crossMax)
        // As for several items below: the line's cross size is the item's own max-content size
        // (CSS Flexbox §9.4 with an indefinite container cross size), not all the space on offer,
        // which a stretched block-level child's `fillMaxWidth()` would otherwise fill.
        val natOuterC =
          try {
            if (isHorizontal) measurables[i].maxIntrinsicHeight(solvedOuterM)
            else measurables[i].maxIntrinsicWidth(solvedOuterM)
          } catch (e: IllegalStateException) {
            0
          }
        val maxC =
          (maxCrossBound[i] + mCross[i])
            .coerceAtMost(crossMax)
            .let { if (natOuterC > 0) minOf(it, natOuterC) else it }
            .coerceAtLeast(minC)
        val childConstraints =
          if (isHorizontal) Constraints(solvedOuterM, solvedOuterM, minC, maxC)
          else Constraints(minC, maxC, solvedOuterM, solvedOuterM)
        placeables[i] = measurables[i].measure(childConstraints)
      } else if (unmeasuredCount > 0) {
        val natCross = IntArray(n)
        var tallestUnmeasuredIdx = -1
        var maxUnmeasuredNatCross = -1
        var natCrossKnown = true
        for (i in 0 until n) {
          if (placeables[i] != null) continue
          val solvedOuterM = targetBorderMain[i] + mMain[i]
          val rawOuterC =
            try {
              if (isHorizontal) measurables[i].maxIntrinsicHeight(solvedOuterM)
              else measurables[i].maxIntrinsicWidth(solvedOuterM)
            } catch (e: IllegalStateException) {
              natCrossKnown = false
              0
            }
          val borderC =
            (rawOuterC - mCross[i]).coerceAtLeast(0).coerceIn(minCrossBound[i], maxCrossBound[i])
          val outerC = (borderC + mCross[i]).coerceAtMost(crossMax)
          natCross[i] = outerC
          if (outerC > maxUnmeasuredNatCross) {
            maxUnmeasuredNatCross = outerC
            tallestUnmeasuredIdx = i
          }
        }
        if (tallestUnmeasuredIdx >= 0 && maxUnmeasuredNatCross > maxMeasuredCross) {
          val i = tallestUnmeasuredIdx
          val solvedOuterM = targetBorderMain[i] + mMain[i]
          val minC =
            if (maxMeasuredCross > 0) {
              val sb =
                (maxMeasuredCross - mCross[i])
                  .coerceAtLeast(0)
                  .coerceIn(minCrossBound[i], maxCrossBound[i])
              (sb + mCross[i]).coerceAtMost(crossMax)
            } else {
              (minCrossBound[i] + mCross[i]).coerceAtMost(crossMax)
            }
          val maxC =
            (maxCrossBound[i] + mCross[i])
              .coerceAtMost(crossMax)
              // The line's cross size is the largest max-content size of its items (CSS Flexbox
              // §9.4 with an indefinite container cross size), not all the space on offer: a
              // stretched block-level child carries `fillMaxWidth()` and would otherwise fill the
              // whole bound, widening the line and every item stretched to it.
              .let {
                if (natCrossKnown && maxUnmeasuredNatCross > 0) {
                  minOf(it, maxUnmeasuredNatCross)
                } else {
                  it
                }
              }
              .coerceAtLeast(minC)
          val childConstraints =
            if (isHorizontal) Constraints(solvedOuterM, solvedOuterM, minC, maxC)
            else Constraints(minC, maxC, solvedOuterM, solvedOuterM)
          val p = measurables[i].measure(childConstraints)
          placeables[i] = p
          val measuredC = if (isHorizontal) p.height else p.width
          if (measuredC > maxMeasuredCross) maxMeasuredCross = measuredC
        }
        for (i in 0 until n) {
          if (placeables[i] != null) continue
          // Not clamped to the container: a rigid item overflows it, as in CSS.
          val solvedOuterM = targetBorderMain[i] + mMain[i]
          val (cMinC, cMaxC) =
            if (maxMeasuredCross > 0) {
              val sb =
                (maxMeasuredCross - mCross[i])
                  .coerceAtLeast(0)
                  .coerceIn(minCrossBound[i], maxCrossBound[i])
              val c = (sb + mCross[i]).coerceAtMost(crossMax)
              val maxC =
                if (natCross[i] > maxMeasuredCross) {
                  (maxCrossBound[i] + mCross[i]).coerceAtMost(crossMax).coerceAtLeast(c)
                } else {
                  c
                }
              c to maxC
            } else {
              val minC = (minCrossBound[i] + mCross[i]).coerceAtMost(crossMax)
              val maxC = (maxCrossBound[i] + mCross[i]).coerceAtMost(crossMax).coerceAtLeast(minC)
              minC to maxC
            }
          val childConstraints =
            if (isHorizontal) Constraints(solvedOuterM, solvedOuterM, cMinC, cMaxC)
            else Constraints(cMinC, cMaxC, solvedOuterM, solvedOuterM)
          val p = measurables[i].measure(childConstraints)
          placeables[i] = p
          val measuredC = if (isHorizontal) p.height else p.width
          if (measuredC > maxMeasuredCross) maxMeasuredCross = measuredC
        }
      }
    }

    val itemOuterMain =
      IntArray(n) { idx ->
        val p = placeables[idx]!!
        if (isHorizontal) p.width else p.height
      }
    val itemOuterCross =
      IntArray(n) { idx ->
        val p = placeables[idx]!!
        if (isHorizontal) p.height else p.width
      }
    val itemEffAlign =
      Array(n) { idx -> (specs[idx].alignSelf ?: alignItems)?.trim()?.lowercase() ?: "stretch" }
    val hasBaselineItem =
      isHorizontal &&
        !isWrapReverse &&
        (0 until n).any {
          itemEffAlign[it] == "baseline" && !autoCrossStart[it] && !autoCrossEnd[it]
        }
    val itemBaselines =
      if (hasBaselineItem) {
        IntArray(n) { idx ->
          if (itemEffAlign[idx] == "baseline" && !autoCrossStart[idx] && !autoCrossEnd[idx]) {
            val p = placeables[idx]!!
            val rawBl = p[FirstBaseline]
            if (rawBl != AlignmentLine.Unspecified) rawBl else itemOuterCross[idx] - mBottomArr[idx]
          } else {
            0
          }
        }
      } else {
        null
      }
    var maxBaseline = 0
    if (itemBaselines != null) {
      for (i in 0 until n) {
        if (itemEffAlign[i] == "baseline" && !autoCrossStart[i] && !autoCrossEnd[i]) {
          if (itemBaselines[i] > maxBaseline) maxBaseline = itemBaselines[i]
        }
      }
    }

    val totalUsedMain = itemOuterMain.sum() + totalGaps
    val anyFlexGrow = (0 until n).any { specs[it].flexGrow > 0f }
    val containerMain =
      if (mainExact) {
        mainMax
      } else if (scrollMain >= 0) {
        maxOf(scrollMain, totalUsedMain).coerceIn(mainMin, mainMax)
      } else if (anyFlexGrow && hasBoundedMain && isHorizontal) {
        mainMax
      } else {
        totalUsedMain.coerceIn(mainMin, mainMax)
      }
    var maxChildCross = 0
    for (i in 0 until n) {
      val ext =
        if (
          itemBaselines != null &&
            itemEffAlign[i] == "baseline" &&
            !autoCrossStart[i] &&
            !autoCrossEnd[i]
        ) {
          (maxBaseline - itemBaselines[i]) + itemOuterCross[i]
        } else {
          itemOuterCross[i]
        }
      if (ext > maxChildCross) maxChildCross = ext
    }
    val containerCross = maxChildCross.coerceIn(crossMin, crossMax)

    val startMainPositions =
      autoMarginMainPositions(itemOuterMain, containerMain, gapPx, autoMainStart, autoMainEnd)
        ?: computeMainPositions(
          itemOuterMain,
          containerMain,
          gapPx,
          justifyContent,
          isRtl,
          isReverse,
        )
    val mainPositions =
      if (isReverse) {
        IntArray(n) { idx -> containerMain - startMainPositions[idx] - itemOuterMain[idx] }
      } else {
        startMainPositions
      }
    val crossPositions =
      IntArray(n) { idx ->
        val effAlign = itemEffAlign[idx]
        val itemCross = itemOuterCross[idx]
        val cOff =
          autoMarginCrossOffset(containerCross, itemCross, autoCrossStart[idx], autoCrossEnd[idx])
            ?: if (itemBaselines != null && effAlign == "baseline") {
              maxBaseline - itemBaselines[idx]
            } else {
              resolveCrossAlignOffset(effAlign, containerCross - itemCross, isRtl)
            }
        if (isWrapReverse) containerCross - itemCross - cOff else cOff
      }

    val layoutW = if (isHorizontal) containerMain else containerCross
    val layoutH = if (isHorizontal) containerCross else containerMain
    return layout(layoutW, layoutH) {
      for (i in 0 until n) {
        val p = placeables[i]!!
        if (isHorizontal) {
          p.placeRelative(mainPositions[i], crossPositions[i])
        } else {
          p.placeRelative(crossPositions[i], mainPositions[i])
        }
      }
    }
  }

  override fun IntrinsicMeasureScope.minIntrinsicWidth(
    measurables: List<IntrinsicMeasurable>,
    height: Int,
  ): Int {
    val visible = withoutSuspenseHidden(measurables)
    return if (isHorizontal) intrinsicMainSize(visible, height, isMin = true)
    else intrinsicCrossSize(visible, height, isMin = true)
  }

  override fun IntrinsicMeasureScope.maxIntrinsicWidth(
    measurables: List<IntrinsicMeasurable>,
    height: Int,
  ): Int {
    val visible = withoutSuspenseHidden(measurables)
    return if (isHorizontal) intrinsicMainSize(visible, height, isMin = false)
    else intrinsicCrossSize(visible, height, isMin = false)
  }

  override fun IntrinsicMeasureScope.minIntrinsicHeight(
    measurables: List<IntrinsicMeasurable>,
    width: Int,
  ): Int {
    val visible = withoutSuspenseHidden(measurables)
    return if (isHorizontal) intrinsicCrossSize(visible, width, isMin = true)
    else intrinsicMainSize(visible, width, isMin = true)
  }

  override fun IntrinsicMeasureScope.maxIntrinsicHeight(
    measurables: List<IntrinsicMeasurable>,
    width: Int,
  ): Int {
    val visible = withoutSuspenseHidden(measurables)
    return if (isHorizontal) intrinsicCrossSize(visible, width, isMin = false)
    else intrinsicMainSize(visible, width, isMin = false)
  }

  private fun IntrinsicMeasureScope.intrinsicMainSize(
    measurables: List<IntrinsicMeasurable>,
    crossBound: Int,
    isMin: Boolean,
  ): Int {
    val inFlow =
      if (measurables.none { (it.parentData as? FlexItemData)?.absolute != null }) {
        measurables
      } else {
        measurables.filter { (it.parentData as? FlexItemData)?.absolute == null }
      }
    val n = inFlow.size
    if (n == 0) return 0

    val hasBoundedCross = crossBound != Constraints.Infinity
    val gapPx = spacing.roundToPx().coerceAtLeast(0)
    val refW = if (!isHorizontal && hasBoundedCross) crossBound else Constraints.Infinity
    val refH = if (isHorizontal && hasBoundedCross) crossBound else Constraints.Infinity
    val mRefW = if (refW != Constraints.Infinity) refW else 0

    var totalMain = 0
    var maxItemMain = 0
    for (i in 0 until n) {
      val s = (inFlow[i].parentData as? FlexItemData) ?: FlexItemData()
      s.containingBlock?.widthPx = mRefW
      val b = resolveItemBounds(s, refW, refH, mRefW)
      val mMain = b.mMain
      val mCross = b.mCross
      val minM = b.minMain
      val maxM = b.maxMain
      val expM = b.specifiedMain
      val expC = b.expCross
      val clipsM = if (isHorizontal) s.clipsWidth else s.clipsHeight

      val borderM =
        when {
          expM != null -> expM
          s.flexGrow > 0f && clipsM -> 0.coerceIn(minM, maxM)
          else -> {
            val childCross =
              if (expC != null) (expC + mCross).coerceAtMost(crossBound) else crossBound
            val rawOuter =
              try {
                if (isHorizontal) {
                  if (isMin) inFlow[i].minIntrinsicWidth(childCross)
                  else inFlow[i].maxIntrinsicWidth(childCross)
                } else {
                  if (isMin) inFlow[i].minIntrinsicHeight(childCross)
                  else inFlow[i].maxIntrinsicHeight(childCross)
                }
              } catch (e: IllegalStateException) {
                0
              }
            (rawOuter - mMain).coerceAtLeast(0).coerceIn(minM, maxM)
          }
        }
      val outerM = borderM + mMain
      if (isWrapped && isMin) {
        if (outerM > maxItemMain) maxItemMain = outerM
      } else {
        totalMain += outerM
      }
    }
    return if (isWrapped && isMin) {
      maxItemMain
    } else {
      totalMain + (if (n > 1) gapPx * (n - 1) else 0)
    }
  }

  private fun IntrinsicMeasureScope.intrinsicCrossSize(
    measurables: List<IntrinsicMeasurable>,
    mainBound: Int,
    isMin: Boolean,
  ): Int {
    val inFlow =
      if (measurables.none { (it.parentData as? FlexItemData)?.absolute != null }) {
        measurables
      } else {
        measurables.filter { (it.parentData as? FlexItemData)?.absolute == null }
      }
    val n = inFlow.size
    if (n == 0) return 0

    val hasBoundedMain = mainBound != Constraints.Infinity
    val gapPx =
      if (gapFraction != null && hasBoundedMain) {
        (mainBound * gapFraction).roundToInt().coerceAtLeast(0)
      } else {
        spacing.roundToPx().coerceAtLeast(0)
      }
    val crossGapPx = spacing.roundToPx().coerceAtLeast(0)
    val refW = if (isHorizontal && hasBoundedMain) mainBound else Constraints.Infinity
    val refH = if (!isHorizontal && hasBoundedMain) mainBound else Constraints.Infinity
    val mRefW = if (refW != Constraints.Infinity) refW else 0

    if (!isHorizontal && !isWrapped) {
      var maxCross = 0
      for (i in 0 until n) {
        val s = (inFlow[i].parentData as? FlexItemData) ?: FlexItemData()
        s.containingBlock?.widthPx = mRefW
        val b = resolveItemBounds(s, refW, refH, mRefW)
        val borderW =
          if (b.expBW != null) {
            b.expBW
          } else {
            val childMain =
              if (b.expBH != null) (b.expBH + b.mMain).coerceAtMost(mainBound) else mainBound
            val rawOuterW =
              try {
                if (isMin) inFlow[i].minIntrinsicWidth(childMain)
                else inFlow[i].maxIntrinsicWidth(childMain)
              } catch (e: IllegalStateException) {
                0
              }
            (rawOuterW - b.mCross).coerceAtLeast(0).coerceIn(b.minCross, b.maxCross)
          }
        val outerW = borderW + b.mCross
        if (outerW > maxCross) maxCross = outerW
      }
      return maxCross
    }

    val specs = Array(n) { (inFlow[it].parentData as? FlexItemData) ?: FlexItemData() }
    for (s in specs) s.containingBlock?.widthPx = mRefW
    val mMain = IntArray(n)
    val mCross = IntArray(n)
    val minMainBound = IntArray(n)
    val maxMainBound = IntArray(n)
    val minCrossBound = IntArray(n)
    val maxCrossBound = IntArray(n)
    val padBorderMain = IntArray(n)
    val explicitMain = arrayOfNulls<Int>(n)
    val explicitCross = arrayOfNulls<Int>(n)

    for (i in 0 until n) {
      val b = resolveItemBounds(specs[i], refW, refH, mRefW)
      mMain[i] = b.mMain
      mCross[i] = b.mCross
      minMainBound[i] = b.minMain
      maxMainBound[i] = b.maxMain
      minCrossBound[i] = b.minCross
      maxCrossBound[i] = b.maxCross
      padBorderMain[i] = b.padBorderMain
      explicitMain[i] = b.specifiedMain
      explicitCross[i] = b.expCross
    }

    val baseMain = IntArray(n)
    val hypMain = IntArray(n)
    val totalGaps = if (n > 1) gapPx * (n - 1) else 0
    val totalMargins = mMain.sum()

    fun applyIntrinsicAutoMinMain(i: Int) {
      val s = specs[i]
      val authored =
        if (isHorizontal) s.minWidthDp != null || s.minWidthFraction != null
        else s.minHeightDp != null || s.minHeightFraction != null
      val clips = if (isHorizontal) s.clipsWidth else s.clipsHeight
      if (authored || clips) return
      val expC = explicitCross[i]
      val crossPx = if (expC != null) expC + mCross[i] else Constraints.Infinity
      val outer =
        try {
          if (isHorizontal) inFlow[i].minIntrinsicWidth(crossPx)
          else inFlow[i].minIntrinsicHeight(crossPx)
        } catch (e: IllegalStateException) {
          return
        }
      var content = (outer - mMain[i]).coerceAtLeast(0)
      explicitMain[i]?.let { content = minOf(content, it) }
      content = minOf(content, maxMainBound[i])
      if (content > minMainBound[i]) minMainBound[i] = content
    }

    fun measureIntrinsicAutoMain(i: Int, cMaxM: Int) {
      val expC = explicitCross[i]
      val crossPx = if (expC != null) expC + mCross[i] else Constraints.Infinity
      val outer =
        try {
          if (isHorizontal) inFlow[i].maxIntrinsicWidth(crossPx)
          else inFlow[i].maxIntrinsicHeight(crossPx)
        } catch (e: IllegalStateException) {
          0
        }
      val b = (outer.coerceAtMost(cMaxM) - mMain[i]).coerceAtLeast(0)
      baseMain[i] = b
      hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
    }

    if (isWrapped) {
      var maxLineCross = 0
      var totalWrappedCross = 0
      var currentMain = 0
      var currentCross = 0
      var currentCount = 0
      var numLines = 0
      for (i in 0 until n) {
        val expM = explicitMain[i]
        val outerM =
          if (expM != null) {
            (expM + mMain[i]).coerceAtMost(mainBound)
          } else {
            measureIntrinsicAutoMain(i, mainBound)
            hypMain[i] + mMain[i]
          }
        val expC = explicitCross[i]
        val outerC =
          if (expC != null) {
            expC + mCross[i]
          } else {
            val rawC =
              try {
                if (isHorizontal) {
                  if (isMin) inFlow[i].minIntrinsicHeight(outerM)
                  else inFlow[i].maxIntrinsicHeight(outerM)
                } else {
                  if (isMin) inFlow[i].minIntrinsicWidth(outerM)
                  else inFlow[i].maxIntrinsicWidth(outerM)
                }
              } catch (e: IllegalStateException) {
                0
              }
            (rawC - mCross[i]).coerceAtLeast(0).coerceIn(minCrossBound[i], maxCrossBound[i]) +
              mCross[i]
          }
        val needed = if (currentCount == 0) outerM else currentMain + gapPx + outerM
        if (currentCount > 0 && hasBoundedMain && needed > mainBound) {
          totalWrappedCross += currentCross
          numLines++
          currentMain = outerM
          currentCross = outerC
          currentCount = 1
        } else {
          currentCount++
          currentMain = needed
          if (outerC > currentCross) currentCross = outerC
        }
        if (outerC > maxLineCross) maxLineCross = outerC
      }
      if (currentCount > 0) {
        totalWrappedCross += currentCross
        numLines++
      }
      return totalWrappedCross + crossGapPx * (numLines - 1).coerceAtLeast(0)
    }

    for (i in 0 until n) {
      val s = specs[i]
      if (s.flexGrow > 0f && isHorizontal) {
        val b = padBorderMain[i]
        baseMain[i] = b
        applyIntrinsicAutoMinMain(i)
        hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
      } else if (explicitMain[i] != null) {
        val b = explicitMain[i]!!
        baseMain[i] = b
        hypMain[i] = b.coerceIn(minMainBound[i], maxMainBound[i])
      } else {
        measureIntrinsicAutoMain(i, mainBound)
      }
    }

    val sumHypMain = hypMain.sum()
    val targetBorderMain = IntArray(n)
    if (!hasBoundedMain) {
      for (i in 0 until n) targetBorderMain[i] = hypMain[i]
    } else {
      val availBorderMain = (mainBound - totalGaps - totalMargins).coerceAtLeast(0)
      if (sumHypMain > availBorderMain) {
        for (i in 0 until n) {
          if (explicitMain[i] == null && specs[i].flexGrow <= 0f && specs[i].flexShrink > 0f) {
            applyIntrinsicAutoMinMain(i)
            hypMain[i] = baseMain[i].coerceIn(minMainBound[i], maxMainBound[i])
          }
        }
      }
      solveFlexLineMainSizes(
        specs = specs,
        baseMain = baseMain,
        hypMain = hypMain,
        minMainBound = minMainBound,
        maxMainBound = maxMainBound,
        availBorderMain = availBorderMain,
        sumHypMain = sumHypMain,
        targetBorderMain = targetBorderMain,
      )
    }

    var maxCross = 0
    for (i in 0 until n) {
      val solvedOuterM = targetBorderMain[i] + mMain[i]
      val expC = explicitCross[i]
      val borderC =
        if (expC != null) {
          expC
        } else {
          val rawOuterC =
            try {
              if (isHorizontal) {
                if (isMin) inFlow[i].minIntrinsicHeight(solvedOuterM)
                else inFlow[i].maxIntrinsicHeight(solvedOuterM)
              } else {
                if (isMin) inFlow[i].minIntrinsicWidth(solvedOuterM)
                else inFlow[i].maxIntrinsicWidth(solvedOuterM)
              }
            } catch (e: IllegalStateException) {
              0
            }
          (rawOuterC - mCross[i]).coerceAtLeast(0).coerceIn(minCrossBound[i], maxCrossBound[i])
        }
      val outerC = borderC + mCross[i]
      if (outerC > maxCross) maxCross = outerC
    }
    return maxCross
  }

  private fun IntrinsicMeasureScope.resolveItemBounds(
    s: FlexItemData,
    refW: Int,
    refH: Int,
    mRefW: Int,
  ): ResolvedItemBounds {
    val m = s.margin
    val mLeft = if (m != null) resolveEdgePx(m.effectiveLeft(layoutDirection), mRefW) else 0
    val mTop = if (m != null) resolveEdgePx(m.top, mRefW) else 0
    val mRight = if (m != null) resolveEdgePx(m.effectiveRight(layoutDirection), mRefW) else 0
    val mBottom = if (m != null) resolveEdgePx(m.bottom, mRefW) else 0
    val mW = mLeft + mRight
    val mH = mTop + mBottom
    val availMaxW =
      if (refW != Constraints.Infinity) (refW - mW).coerceAtLeast(0) else Constraints.Infinity
    val p = s.paddingAndBorder
    val pW =
      if (p != null) {
        resolveEdgePx(p.effectiveLeft(layoutDirection), mRefW) +
          resolveEdgePx(p.effectiveRight(layoutDirection), mRefW)
      } else {
        0
      }
    val pH =
      if (p != null) {
        resolveEdgePx(p.top, mRefW) + resolveEdgePx(p.bottom, mRefW)
      } else {
        0
      }

    var minBW = pW
    var maxBW = Constraints.Infinity
    if (s.maxWidthDp != null) maxBW = minOf(maxBW, s.maxWidthDp.roundToPx().coerceAtLeast(pW))
    if (s.maxWidthFraction != null && refW != Constraints.Infinity) {
      maxBW = minOf(maxBW, (refW * s.maxWidthFraction).roundToInt().coerceAtLeast(pW))
    }
    if (s.minWidthDp != null) minBW = maxOf(minBW, s.minWidthDp.roundToPx().coerceAtLeast(pW))
    if (s.minWidthFraction != null && refW != Constraints.Infinity) {
      minBW = maxOf(minBW, (refW * s.minWidthFraction).roundToInt().coerceAtLeast(pW))
    }
    if (minBW > maxBW) maxBW = minBW

    var minBH = pH
    var maxBH = Constraints.Infinity
    if (s.maxHeightDp != null) maxBH = minOf(maxBH, s.maxHeightDp.roundToPx().coerceAtLeast(pH))
    if (s.maxHeightFraction != null && refH != Constraints.Infinity) {
      maxBH = minOf(maxBH, (refH * s.maxHeightFraction).roundToInt().coerceAtLeast(pH))
    }
    if (s.minHeightDp != null) minBH = maxOf(minBH, s.minHeightDp.roundToPx().coerceAtLeast(pH))
    if (s.minHeightFraction != null && refH != Constraints.Infinity) {
      minBH = maxOf(minBH, (refH * s.minHeightFraction).roundToInt().coerceAtLeast(pH))
    }
    if (minBH > maxBH) maxBH = minBH

    var expBW: Int? =
      when {
        s.widthFraction != null && refW != Constraints.Infinity ->
          (refW * s.widthFraction).roundToInt().coerceIn(minBW, maxBW)
        s.widthDp != null -> s.widthDp.roundToPx().coerceAtLeast(0).coerceIn(minBW, maxBW)
        s.isFullWidth && isHorizontal && availMaxW != Constraints.Infinity ->
          availMaxW.coerceIn(minBW, maxBW)
        else -> null
      }
    var expBH: Int? =
      when {
        s.heightFraction != null && refH != Constraints.Infinity ->
          (refH * s.heightFraction).roundToInt().coerceIn(minBH, maxBH)
        s.heightDp != null -> s.heightDp.roundToPx().coerceAtLeast(0).coerceIn(minBH, maxBH)
        else -> null
      }
    val ar = s.aspectRatio
    if (ar != null && ar > 0f) {
      if (expBW != null && expBH == null) {
        expBH = (expBW / ar).roundToInt().coerceIn(minBH, maxBH)
      } else if (expBH != null && expBW == null) {
        expBW = (expBH * ar).roundToInt().coerceIn(minBW, maxBW)
      } else if (
        expBW == null &&
          expBH == null &&
          !isHorizontal &&
          s.isFullWidth &&
          availMaxW != Constraints.Infinity
      ) {
        val stretchedW = availMaxW.coerceIn(minBW, maxBW)
        expBW = stretchedW
        expBH = (stretchedW / ar).roundToInt().coerceIn(minBH, maxBH)
      }
    }
    return ResolvedItemBounds(
      mBottom = mBottom,
      mMain = if (isHorizontal) mW else mH,
      mCross = if (isHorizontal) mH else mW,
      minMain = if (isHorizontal) minBW else minBH,
      maxMain = if (isHorizontal) maxBW else maxBH,
      minCross = if (isHorizontal) minBH else minBW,
      maxCross = if (isHorizontal) maxBH else maxBW,
      expBW = expBW,
      expBH = expBH,
      specifiedMain = if (isHorizontal) expBW else expBH,
      expCross = if (isHorizontal) expBH else expBW,
      padBorderMain = if (isHorizontal) pW else pH,
    )
  }

  private fun solveFlexLineMainSizes(
    specs: Array<FlexItemData>,
    baseMain: IntArray,
    hypMain: IntArray,
    minMainBound: IntArray,
    maxMainBound: IntArray,
    availBorderMain: Int,
    sumHypMain: Int,
    targetBorderMain: IntArray,
  ) {
    val n = specs.size
    val frozen = BooleanArray(n)
    val tentative = IntArray(n)
    val rawRounded = IntArray(n)
    if (sumHypMain <= availBorderMain) {
      // Underflow: distribute free space via flex_grow with CSS §9.7 freeze-and-redistribute
      for (i in 0 until n) {
        if (specs[i].flexGrow <= 0f || baseMain[i] > hypMain[i]) {
          frozen[i] = true
          targetBorderMain[i] = hypMain[i]
        } else {
          targetBorderMain[i] = baseMain[i]
        }
      }
      for (iter in 0 until n) {
        var totalGrow = 0f
        var usedFrozen = 0
        for (i in 0 until n) {
          if (frozen[i]) {
            usedFrozen += targetBorderMain[i]
          } else {
            totalGrow += specs[i].flexGrow
            usedFrozen += baseMain[i]
          }
        }
        val remFree = availBorderMain - usedFrozen
        if (totalGrow <= 0f || remFree <= 0) {
          for (i in 0 until n) {
            if (!frozen[i]) {
              targetBorderMain[i] = hypMain[i]
              frozen[i] = true
            }
          }
          break
        }
        val growDenom = maxOf(totalGrow, 1f)
        var totalViolation = 0
        for (i in 0 until n) {
          if (frozen[i]) continue
          val raw = baseMain[i] + remFree.toFloat() * (specs[i].flexGrow / growDenom)
          val rounded = raw.roundToInt()
          val clamped = rounded.coerceIn(minMainBound[i], maxMainBound[i])
          rawRounded[i] = rounded
          tentative[i] = clamped
          totalViolation += clamped - rounded
        }
        if (totalViolation == 0) {
          var distributed = 0
          var accWeight = 0f
          for (i in 0 until n) {
            if (frozen[i]) continue
            accWeight += specs[i].flexGrow
            val cumShare = (remFree.toFloat() * (accWeight / growDenom)).roundToInt()
            val itemShare = cumShare - distributed
            distributed = cumShare
            targetBorderMain[i] =
              (baseMain[i] + itemShare).coerceIn(minMainBound[i], maxMainBound[i])
            frozen[i] = true
          }
          break
        }
        for (i in 0 until n) {
          if (frozen[i]) continue
          val violation = tentative[i] - rawRounded[i]
          val freeze = if (totalViolation > 0) violation > 0 else violation < 0
          if (freeze) {
            targetBorderMain[i] = tentative[i]
            frozen[i] = true
          }
        }
      }
    } else {
      // Overflow: shrink items via flex_shrink * baseMain with CSS §9.7 freeze-and-redistribute
      for (i in 0 until n) {
        targetBorderMain[i] = hypMain[i]
        if (specs[i].flexShrink <= 0f || baseMain[i] < hypMain[i] || baseMain[i] == 0) {
          frozen[i] = true
        }
      }
      for (iter in 0 until n) {
        var totalScaledShrink = 0f
        var totalShrinkFactor = 0f
        var currentTotal = 0
        for (i in 0 until n) {
          if (frozen[i]) {
            currentTotal += targetBorderMain[i]
          } else {
            totalShrinkFactor += specs[i].flexShrink
            totalScaledShrink += specs[i].flexShrink * baseMain[i]
            currentTotal += baseMain[i]
          }
        }
        val rawOverflow = currentTotal - availBorderMain
        val overflow =
          if (totalShrinkFactor < 1f) (rawOverflow.toFloat() * totalShrinkFactor).roundToInt()
          else rawOverflow
        if (totalScaledShrink <= 0f || overflow <= 0) {
          for (i in 0 until n) {
            if (!frozen[i]) {
              targetBorderMain[i] = hypMain[i]
              frozen[i] = true
            }
          }
          break
        }
        var totalViolation = 0
        for (i in 0 until n) {
          if (frozen[i]) continue
          val scaled = specs[i].flexShrink * baseMain[i]
          val shrinkAmt = overflow.toFloat() * (scaled / totalScaledShrink)
          val rounded = (baseMain[i] - shrinkAmt).roundToInt().coerceAtLeast(0)
          val clamped = rounded.coerceIn(minMainBound[i], maxMainBound[i])
          rawRounded[i] = rounded
          tentative[i] = clamped
          totalViolation += clamped - rounded
        }
        if (totalViolation == 0) {
          var shrunkSoFar = 0
          var accScaled = 0f
          for (i in 0 until n) {
            if (frozen[i]) continue
            accScaled += specs[i].flexShrink * baseMain[i]
            val cumShrink = (overflow.toFloat() * (accScaled / totalScaledShrink)).roundToInt()
            val itemShrink = cumShrink - shrunkSoFar
            shrunkSoFar = cumShrink
            targetBorderMain[i] =
              (baseMain[i] - itemShrink).coerceAtLeast(0).coerceIn(minMainBound[i], maxMainBound[i])
            frozen[i] = true
          }
          break
        }
        for (i in 0 until n) {
          if (frozen[i]) continue
          val violation = tentative[i] - rawRounded[i]
          val freeze = if (totalViolation > 0) violation > 0 else violation < 0
          if (freeze) {
            targetBorderMain[i] = tentative[i]
            frozen[i] = true
          }
        }
      }
    }
  }

  private fun resolveCrossAlignOffset(effAlign: String?, free: Int, isRtl: Boolean): Int =
    when (effAlign) {
      "center",
      "middle" -> (free / 2f).roundToInt()
      "end",
      "flex-end",
      "bottom" -> free
      "right" -> if (!isHorizontal && isRtl) 0 else free
      "left" -> if (!isHorizontal && isRtl) free else 0
      else -> 0
    }

  /**
   * Main-axis positions when the line has `auto` margins and positive free space: the free space is
   * split equally among them (CSS Flexbox §8.1, before `justify-content`). Returns `null` when
   * there is nothing to absorb, in which case the `auto` margins are 0 and `justify-content`
   * applies.
   */
  private fun autoMarginMainPositions(
    itemSizes: IntArray,
    containerMain: Int,
    gapPx: Int,
    autoStart: BooleanArray,
    autoEnd: BooleanArray,
  ): IntArray? {
    val count = itemSizes.size
    var autoCount = 0
    for (k in 0 until count) {
      if (autoStart[k]) autoCount++
      if (autoEnd[k]) autoCount++
    }
    if (autoCount == 0) return null
    val free = containerMain - itemSizes.sum() - (if (count > 1) gapPx * (count - 1) else 0)
    if (free <= 0) return null
    val positions = IntArray(count)
    var cursor = 0
    var seen = 0
    var given = 0
    // Cumulative rounding so the shares sum to exactly `free`.
    fun nextShare(): Int {
      seen++
      val cumulative = (free.toFloat() * seen / autoCount).roundToInt()
      val share = cumulative - given
      given = cumulative
      return share
    }
    for (k in 0 until count) {
      if (autoStart[k]) cursor += nextShare()
      positions[k] = cursor
      cursor += itemSizes[k]
      if (autoEnd[k]) cursor += nextShare()
      cursor += gapPx
    }
    return positions
  }

  /**
   * Cross-axis offset from `auto` cross margins (CSS Flexbox §9.6 step 13), or `null` when the item
   * has none and `align-self` decides.
   */
  private fun autoMarginCrossOffset(
    lineCross: Int,
    itemCross: Int,
    autoStart: Boolean,
    autoEnd: Boolean,
  ): Int? {
    if (!autoStart && !autoEnd) return null
    val free = (lineCross - itemCross).coerceAtLeast(0)
    return when {
      autoStart && autoEnd -> (free / 2f).roundToInt()
      autoStart -> free
      else -> 0
    }
  }

  private fun computeMainPositions(
    itemSizes: IntArray,
    containerMain: Int,
    gapPx: Int,
    justifyContent: String?,
    isRtl: Boolean = false,
    isReverse: Boolean = false,
  ): IntArray {
    val count = itemSizes.size
    val positions = IntArray(count)
    if (count == 0) return positions

    val totalItems = itemSizes.sum()
    val totalGaps = if (count > 1) gapPx * (count - 1) else 0
    val totalUsed = totalItems + totalGaps
    val freeSpace = containerMain - totalUsed
    val posFree = freeSpace.coerceAtLeast(0)

    when (justifyContent?.trim()?.lowercase()) {
      "center" -> {
        var cursor = (freeSpace / 2f).roundToInt()
        for (i in 0 until count) {
          positions[i] = cursor
          cursor += itemSizes[i] + gapPx
        }
      }
      "end",
      "flex-end",
      "bottom" -> {
        var cursor = freeSpace
        for (i in 0 until count) {
          positions[i] = cursor
          cursor += itemSizes[i] + gapPx
        }
      }
      "right" -> {
        var cursor = if (isHorizontal && (isRtl != isReverse)) 0 else freeSpace
        for (i in 0 until count) {
          positions[i] = cursor
          cursor += itemSizes[i] + gapPx
        }
      }
      "left" -> {
        var cursor = if (isHorizontal && (isRtl != isReverse)) freeSpace else 0
        for (i in 0 until count) {
          positions[i] = cursor
          cursor += itemSizes[i] + gapPx
        }
      }
      "space-between",
      "space_between" -> {
        if (count > 1 && posFree > 0) {
          val extraStep = posFree.toFloat() / (count - 1)
          var cursor = 0f
          for (i in 0 until count) {
            positions[i] = cursor.roundToInt()
            cursor += itemSizes[i] + gapPx + extraStep
          }
        } else {
          var cursor = 0
          for (i in 0 until count) {
            positions[i] = cursor
            cursor += itemSizes[i] + gapPx
          }
        }
      }
      // With negative free space `space-around`/`space-evenly` fall back to `safe` alignment
      // (CSS Box Alignment §5.3 / §4.4), i.e. items start at the line's start edge.
      "space-around",
      "space_around" -> {
        if (posFree > 0) {
          val itemSlot = posFree.toFloat() / count
          var cursor = itemSlot / 2f
          for (i in 0 until count) {
            positions[i] = cursor.roundToInt()
            cursor += itemSizes[i] + gapPx + itemSlot
          }
        } else {
          var cursor = 0
          for (i in 0 until count) {
            positions[i] = cursor
            cursor += itemSizes[i] + gapPx
          }
        }
      }
      "space-evenly",
      "space_evenly" -> {
        if (posFree > 0) {
          val slot = posFree.toFloat() / (count + 1)
          var cursor = slot
          for (i in 0 until count) {
            positions[i] = cursor.roundToInt()
            cursor += itemSizes[i] + gapPx + slot
          }
        } else {
          var cursor = 0
          for (i in 0 until count) {
            positions[i] = cursor
            cursor += itemSizes[i] + gapPx
          }
        }
      }
      else -> {
        var cursor = 0
        for (i in 0 until count) {
          positions[i] = cursor
          cursor += itemSizes[i] + gapPx
        }
      }
    }
    return positions
  }
}

private class ResolvedItemBounds(
  val mBottom: Int,
  val mMain: Int,
  val mCross: Int,
  val minMain: Int,
  val maxMain: Int,
  val minCross: Int,
  val maxCross: Int,
  val expBW: Int?,
  val expBH: Int?,
  val specifiedMain: Int?,
  val expCross: Int?,
  val padBorderMain: Int,
)

private val DefaultFlexItemElement =
  FlexItemElement(
    FlexItemData(
      flexGrow = 0f,
      flexShrink = 1f,
      alignSelf = null,
      isFullWidth = false,
      widthDp = null,
      widthFraction = null,
      heightDp = null,
      heightFraction = null,
      minWidthDp = null,
      maxWidthDp = null,
      minHeightDp = null,
      maxHeightDp = null,
      minWidthFraction = null,
      maxWidthFraction = null,
      minHeightFraction = null,
      maxHeightFraction = null,
      margin = null,
      aspectRatio = null,
      hasExplicitWidth = false,
      hasExplicitHeight = false,
      absolute = null,
    )
  )

private val DefaultScrollFlexItemElement =
  FlexItemElement(
    FlexItemData(
      flexGrow = 1f,
      flexShrink = 1f,
      alignSelf = null,
      isFullWidth = false,
      widthDp = null,
      widthFraction = null,
      heightDp = null,
      heightFraction = null,
      minWidthDp = null,
      maxWidthDp = null,
      minHeightDp = null,
      maxHeightDp = null,
      minWidthFraction = null,
      maxWidthFraction = null,
      minHeightFraction = null,
      maxHeightFraction = null,
      margin = null,
      aspectRatio = null,
      hasExplicitWidth = false,
      hasExplicitHeight = false,
      absolute = null,
    )
  )

/** [measurables] without hidden pending-suspense content ([isSuspenseHidden]). */
internal fun <M : IntrinsicMeasurable> withoutSuspenseHidden(measurables: List<M>): List<M> =
  if (measurables.none { isSuspenseHidden(it.parentData) }) measurables
  else measurables.filter { !isSuspenseHidden(it.parentData) }

/**
 * Subscribes the caller (the parent emitting [child] with its flex item data) to [child]'s edits
 * when the child may be patched and has non-default flex item data: the parent builds that data
 * from the child's sizes, so a state-bound size (`style_overrides` on `width` / `height` / ...)
 * must rebuild it, or the parent keeps laying the child out at its old size. The child's own
 * recomposition alone does not re-run the parent.
 */
@Composable
@Suppress("NOTHING_TO_INLINE")
internal inline fun observeFlexItemChanges(
  child: UpbNode,
  childFlags: Long,
  viewportState: UiViewportState,
) {
  if (
    (childFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L &&
      (childFlags and FLEX_ITEM_NON_DEFAULT_MASK) != 0L
  ) {
    rememberNodeVersion(viewportState, child).intValue
  }
}

internal const val FLEX_ITEM_NON_DEFAULT_MASK: Long =
  RENDER_FLAG_HAS_ALIGN_SELF or
    RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX or
    RENDER_FLAG_HAS_SIZE_CONSTRAINTS or
    RENDER_FLAG_STYLE_MARGIN or
    RENDER_FLAG_STYLE_PADDING or
    RENDER_FLAG_STYLE_BORDER or
    RENDER_FLAG_STYLE_BORDER_SIDES or
    RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT or
    RENDER_FLAG_HAS_ANIMATION

/**
 * The flex policy of an eager `ScrollView`'s content: its items flex against the viewport
 * ([ScrollViewportMain]) with the scroll's `gap`, `justify_content` and `align_items`, as Web lays
 * out the scroll's children as flex items of the `overflow: auto` container.
 */
@Composable
internal fun rememberScrollFlexPolicy(
  node: UpbNode,
  vp: Long,
  horizontal: Boolean,
  spacing: Dp,
  viewportMain: ScrollViewportMain,
): FlexMeasurePolicy {
  val justifyContent = node.justifyContentStr(vp)
  val alignItems = node.alignItemsStr(vp)
  return remember(horizontal, spacing, justifyContent, alignItems, viewportMain) {
    FlexMeasurePolicy(
      isHorizontal = horizontal,
      isWrapped = false,
      spacing = spacing,
      gapFraction = null,
      justifyContent = justifyContent,
      alignItems = alignItems,
      scrollViewport = viewportMain,
    )
  }
}

/** A scroll item's flex data (default `flex-shrink: 0`) followed by [itemSizeModifier]. */
internal fun scrollItemModifier(
  child: UpbNode,
  vp: Long,
  horizontal: Boolean,
  viewportState: UiViewportState,
  itemSizeModifier: Modifier,
): Modifier {
  val flex =
    buildStackChildFlexModifier(
      child = child,
      vp = vp,
      childFlags = child.renderFlags(vp),
      isHorizontal = horizontal,
      lean = PerfFlags.leanComposeNode,
      viewportState = viewportState,
      inScroll = true,
    )
  return if (itemSizeModifier === Modifier) flex else flex.then(itemSizeModifier)
}

/** Main-axis padding (dp) of a scroll, which it applies inside the scrolled content. */
internal fun scrollPaddingMainDp(
  node: UpbNode,
  vp: Long,
  viewportState: UiViewportState,
  horizontal: Boolean,
): Float {
  val p = node.paddingInsets(vp, viewportState) ?: return 0f
  fun dp(e: TypedEdge?): Float = e?.dp?.value ?: 0f
  return if (horizontal) dp(p.start ?: p.left) + dp(p.end ?: p.right) else dp(p.top) + dp(p.bottom)
}

internal fun buildStackChildFlexModifier(
  child: UpbNode,
  vp: Long,
  childFlags: Long,
  isHorizontal: Boolean,
  lean: Boolean,
  viewportState: UiViewportState,
  inScroll: Boolean = false,
): Modifier {
  if (inScroll) {
    // Scroll items default to `flex-shrink: 0`, so neither the shared defaults nor the slot
    // cache (keyed without the parent kind) apply.
    return buildStackChildFlexModifierUncached(
      child = child,
      vp = vp,
      childFlags = childFlags,
      isHorizontal = isHorizontal,
      lean = lean,
      viewportState = viewportState,
      inScroll = true,
    )
  }
  if (lean) {
    if ((childFlags and FLEX_ITEM_NON_DEFAULT_MASK) == 0L) {
      val childNodeType = renderFlagsNodeType(childFlags)
      if (childNodeType != ClientNodeType.ROUTER && childNodeType != ClientNodeType.ROUTE) {
        if (isHorizontal) {
          return DefaultFlexItemElement
        }
        return if (childNodeType == ClientNodeType.SCROLL_VIEW) {
          DefaultScrollFlexItemElement
        } else {
          DefaultFlexItemElement
        }
      }
    }
    val handle = child.handle
    val slotIdx = handle.toInt() and 4095
    val layoutVer = viewportState.layoutVersion.intValue
    // The layout stamp, not the edit stamp: a paint-only edit (a class swap that only recolors
    // the child) keeps the flex item element, so the parent's measurement is not invalidated.
    val editStamp =
      if ((childFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L) {
        viewportState.nodeLayoutStamp(handle)
      } else {
        0
      }
    val cached = viewportState.flexItemModifierSlots[slotIdx]
    if (
      cached != null &&
        cached.nodeHandle == handle &&
        cached.vp == vp &&
        cached.childFlags == childFlags &&
        cached.isHorizontal == isHorizontal &&
        cached.layoutVersion == layoutVer &&
        cached.nodeLayoutStamp == editStamp
    ) {
      return cached.element
    }
    val built =
      buildStackChildFlexModifierUncached(
        child = child,
        vp = vp,
        childFlags = childFlags,
        isHorizontal = isHorizontal,
        lean = true,
        viewportState = viewportState,
      )
    viewportState.flexItemModifierSlots[slotIdx] =
      UiViewportState.FlexItemModifierCacheEntry(
        nodeHandle = handle,
        vp = vp,
        childFlags = childFlags,
        isHorizontal = isHorizontal,
        layoutVersion = layoutVer,
        nodeLayoutStamp = editStamp,
        element = built,
      )
    return built
  }
  return buildStackChildFlexModifierUncached(
    child = child,
    vp = vp,
    childFlags = childFlags,
    isHorizontal = isHorizontal,
    lean = false,
    viewportState = viewportState,
  )
}

private fun buildStackChildFlexModifierUncached(
  child: UpbNode,
  vp: Long,
  childFlags: Long,
  isHorizontal: Boolean,
  lean: Boolean,
  viewportState: UiViewportState,
  inScroll: Boolean = false,
): Modifier {
  val childHasLayout = (childFlags and RENDER_FLAG_HAS_LAYOUT_STYLE) != 0L
  val alignSelf =
    if (
      if (lean) (childFlags and RENDER_FLAG_HAS_ALIGN_SELF) != 0L
      else (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
    ) {
      child.alignSelfStr(vp)?.trim()?.lowercase()
    } else {
      null
    }

  val childHasFlex = (childFlags and RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0L
  val rawFlexGrow = if (childHasFlex && childHasLayout) child.flexGrowVal(vp) else null
  val rawFlexShrink = if (childHasFlex && childHasLayout) child.flexShrinkVal(vp) else null
  val flexBasisFraction = if (childHasFlex && childHasLayout) child.flexBasisFraction(vp) else null
  val flexBasisDp =
    if (childHasFlex && childHasLayout && flexBasisFraction == null) {
      child.flexBasisDp(vp, viewportState)
    } else {
      null
    }

  val childHasSize = !lean || (childFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L
  val isFullWidth = (childFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L
  val hasMargin = !lean || (childFlags and RENDER_FLAG_STYLE_MARGIN) != 0L
  val childNodeType = if (lean) renderFlagsNodeType(childFlags) else child.nodeTypeVal(vp)
  val childIsScrollView = childNodeType == ClientNodeType.SCROLL_VIEW
  val isButtonNode =
    childNodeType == ClientNodeType.BUTTON ||
      childNodeType == ClientNodeType.PICKER ||
      childNodeType == ClientNodeType.DATE_PICKER
  val isScrollContainer =
    childIsScrollView ||
      child.isVerticallyScrollableStack(vp, childFlags, childNodeType, lean = lean)
  val hasPadding =
    (!lean || (childFlags and RENDER_FLAG_STYLE_PADDING) != 0L) &&
      !isScrollContainer &&
      !isButtonNode
  val hasBorder =
    (!lean ||
      (childFlags and (RENDER_FLAG_STYLE_BORDER or RENDER_FLAG_STYLE_BORDER_SIDES)) != 0L) &&
      !isScrollContainer &&
      !isButtonNode
  val needEdgeKinds =
    lean &&
      childHasLayout &&
      (hasMargin ||
        hasPadding ||
        (childHasSize &&
          (!isFullWidth ||
            (childFlags and
              (RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
                RENDER_FLAG_HAS_MIN_MAX_WIDTH or
                RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0L)))
  val kinds = if (needEdgeKinds) child.edgeKinds(vp) else UNKNOWN_EDGE_KINDS
  val isRouterOrRoute =
    childNodeType == ClientNodeType.ROUTER || childNodeType == ClientNodeType.ROUTE

  var widthFraction =
    if (childHasSize && childHasLayout && (!lean || !isFullWidth)) {
      child.widthFraction(vp, kinds)
    } else {
      null
    }
  val widthDp =
    if (childHasSize && childHasLayout && widthFraction == null && (!lean || !isFullWidth)) {
      child.widthDp(vp, viewportState, kinds) ?: child.imageWidth(vp).takeIf { it > 0 }?.dp
    } else if (childHasSize && !childHasLayout) {
      child.imageWidth(vp).takeIf { it > 0 }?.dp
    } else {
      null
    }
  if (isRouterOrRoute && widthFraction == null && widthDp == null) {
    widthFraction = 1f
  }
  val hasExplicitHeightFlag = !lean || (childFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L
  var heightFraction =
    if (childHasSize && childHasLayout && hasExplicitHeightFlag) {
      child.heightFraction(vp, kinds)
    } else {
      null
    }
  val heightDp =
    if (childHasSize && childHasLayout && hasExplicitHeightFlag && heightFraction == null) {
      child.heightDp(vp, viewportState, kinds) ?: child.imageHeight(vp).takeIf { it > 0 }?.dp
    } else if (childHasSize && !childHasLayout) {
      child.imageHeight(vp).takeIf { it > 0 }?.dp
    } else {
      null
    }
  if (isRouterOrRoute && heightFraction == null && heightDp == null) {
    heightFraction = 1f
  }

  val hasExplicitWidth =
    isRouterOrRoute ||
      if (lean) (childFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L
      else isFullWidth || widthFraction != null || widthDp != null
  val hasExplicitHeight =
    isRouterOrRoute ||
      if (lean) (childFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L
      else heightFraction != null || heightDp != null

  val flexGrow =
    if (isHorizontal) {
      val colSpan =
        if (childHasFlex) child.tableCellColSpanVal(vp).takeIf { it > 1 }?.toFloat() else null
      (rawFlexGrow ?: colSpan ?: 0f).coerceAtLeast(0f)
    } else {
      val fallbackScrollGrow = if (childIsScrollView && !hasExplicitHeight && !inScroll) 1f else 0f
      (rawFlexGrow ?: fallbackScrollGrow).coerceAtLeast(0f)
    }
  // A scroll's items default to `flex-shrink: 0` (they overflow and scroll); an authored value
  // still applies.
  val flexShrink = (rawFlexShrink ?: if (inScroll) 0f else 1f).coerceAtLeast(0f)

  val hasMinMaxW = !lean || (childFlags and RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0L
  val minWidthDp =
    if (childHasSize && childHasLayout && hasMinMaxW) {
      child.minWidthDp(vp, viewportState, kinds)
    } else {
      null
    }
  val maxWidthDp =
    if (childHasSize && childHasLayout && hasMinMaxW) {
      child.maxWidthDp(vp, viewportState, kinds)
    } else {
      null
    }
  val minWidthFraction =
    if (childHasSize && childHasLayout && hasMinMaxW) {
      child.minWidthFraction(vp, kinds)
    } else {
      null
    }
  val maxWidthFraction =
    if (childHasSize && childHasLayout && hasMinMaxW) {
      child.maxWidthFraction(vp, kinds)
    } else {
      null
    }

  val hasMinMaxH = !lean || (childFlags and RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0L
  val minHeightDp =
    if (childHasSize && childHasLayout && hasMinMaxH) {
      child.minHeightDp(vp, viewportState, kinds)
    } else {
      null
    }
  val maxHeightDp =
    if (childHasSize && childHasLayout && hasMinMaxH) {
      child.maxHeightDp(vp, viewportState, kinds)
    } else {
      null
    }
  val minHeightFraction =
    if (childHasSize && childHasLayout && hasMinMaxH) {
      child.minHeightFraction(vp, kinds)
    } else {
      null
    }
  val maxHeightFraction =
    if (childHasSize && childHasLayout && hasMinMaxH) {
      child.maxHeightFraction(vp, kinds)
    } else {
      null
    }

  val margin =
    if (childHasLayout && hasMargin) {
      child.marginInsets(vp, viewportState, childFlags, kinds)
    } else {
      null
    }
  val rawPadding =
    if (childHasLayout && hasPadding) {
      child.paddingInsets(vp, viewportState, childFlags, kinds)
    } else {
      null
    }
  val paddingAndBorder =
    if (childHasLayout && hasBorder) {
      child.paddingWithBorder(vp, viewportState, childFlags, rawPadding, LayoutDirection.Ltr)
    } else {
      rawPadding
    }
  val hasAspectRatio = !lean || (childFlags and RENDER_FLAG_HAS_ASPECT_RATIO) != 0L
  val aspectRatio =
    if (childHasFlex && childHasLayout && hasAspectRatio) {
      child.aspectRatioVal(vp)?.takeIf { it > 0f }
    } else {
      null
    }

  val hasPosOrAlign = (childFlags and RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0L
  val posCode = if (childHasLayout && hasPosOrAlign) child.positionVal(vp) else 0
  val isAbsolute = posCode == 2 || posCode == 3
  val hasInset = !lean || (childFlags and RENDER_FLAG_STYLE_INSET) != 0L
  val absolute =
    if (isAbsolute) {
      if (childHasLayout && hasInset) {
        AbsoluteInsets(
          left = child.insetLeftDp(vp, viewportState),
          top = child.insetTopDp(vp, viewportState),
          right = child.insetRightDp(vp, viewportState),
          bottom = child.insetBottomDp(vp, viewportState),
          start = child.insetStartDp(vp, viewportState),
          end = child.insetEndDp(vp, viewportState),
        )
      } else {
        AbsoluteInsets()
      }
    } else {
      null
    }

  // Growing and shrinking items resolve their automatic minimum (see `FlexMeasurePolicy`).
  // `overflow-x` / `overflow-y` win over `overflow`; anything but `visible` (1) clips.
  var clipsWidth = childIsScrollView
  var clipsHeight = isScrollContainer
  if ((flexGrow > 0f || flexShrink > 0f) && childHasLayout && !childIsScrollView) {
    val overflow = child.overflowVal(vp)
    val ox = child.overflowXVal(vp).takeIf { it != 0 } ?: overflow
    val oy = child.overflowYVal(vp).takeIf { it != 0 } ?: overflow
    clipsWidth = clipsWidth || ox > 1
    clipsHeight = clipsHeight || oy > 1
  }

  var hasBoundsWTransition = false
  var hasBoundsHTransition = false
  if ((childFlags and RENDER_FLAG_HAS_ANIMATION) != 0L) {
    for (t in child.animationTracksList(vp)) {
      if (!t.isTransition) continue
      if (t.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_WIDTH) {
        hasBoundsWTransition = true
      } else if (t.property == AnimatedPropertyType.ANIMATED_PROPERTY_BOUNDS_HEIGHT) {
        hasBoundsHTransition = true
      }
    }
  }

  val element =
    FlexItemElement(
      FlexItemData(
        flexGrow = flexGrow,
        flexShrink = flexShrink,
        flexBasisDp = flexBasisDp,
        flexBasisFraction = flexBasisFraction,
        alignSelf = alignSelf,
        isFullWidth = if (hasBoundsWTransition) false else isFullWidth,
        widthDp = if (hasBoundsWTransition) null else widthDp,
        widthFraction = if (hasBoundsWTransition) null else widthFraction,
        heightDp = if (hasBoundsHTransition) null else heightDp,
        heightFraction = if (hasBoundsHTransition) null else heightFraction,
        minWidthDp = minWidthDp,
        maxWidthDp = maxWidthDp,
        minHeightDp = minHeightDp,
        maxHeightDp = maxHeightDp,
        minWidthFraction = minWidthFraction,
        maxWidthFraction = maxWidthFraction,
        minHeightFraction = minHeightFraction,
        maxHeightFraction = maxHeightFraction,
        margin = margin,
        aspectRatio = aspectRatio,
        hasExplicitWidth = hasExplicitWidth || hasBoundsWTransition,
        hasExplicitHeight = hasExplicitHeight || hasBoundsHTransition,
        absolute = absolute,
        containingBlock =
          if (
            childHasLayout &&
              (childFlags and (RENDER_FLAG_STYLE_PADDING or RENDER_FLAG_STYLE_MARGIN)) != 0L &&
              child.hasPercentageEdge(vp)
          ) {
            ContainingBlock()
          } else {
            null
          },
        clipsWidth = clipsWidth,
        clipsHeight = clipsHeight,
        paddingAndBorder = paddingAndBorder,
      )
    )
  return withStackingOrder(element, child, vp, childFlags)
}

/**
 * Prepends CSS `z-index` as a Compose `Modifier.zIndex` on a parent-built child modifier: siblings
 * of one layout parent draw and hit-test in `(z-index, DOM order)` order, as every element with a
 * non-zero `z-index` forms its own stacking context (CSS 2.1 Appendix E, applied per parent, as
 * Flutter's `AetherRenderFlex` does). `z-index` is a parent-applied trait (see
 * [RENDER_FLAG_LEAN_DECORATION_MASK]), so it never adds a node-own modifier.
 */
internal fun withStackingOrder(
  modifier: Modifier,
  child: UpbNode,
  vp: Long,
  childFlags: Long,
): Modifier {
  if ((childFlags and RENDER_FLAG_HAS_Z_INDEX) == 0L) return modifier
  val z = child.zIndexVal(vp) ?: return modifier
  if (z == 0) return modifier
  return Modifier.zIndex(z.toFloat()).then(modifier)
}
