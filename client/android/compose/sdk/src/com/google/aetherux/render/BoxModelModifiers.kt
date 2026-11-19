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
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.layout
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.invalidateMeasurement
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import kotlin.math.roundToInt

/**
 * `percentage` arms of `min_width` / `max_width` / `min_height` / `max_height` as 0..1 fractions of
 * the parent's bounded max constraint on that axis (CSS: resolved against the containing block).
 * Behaves like `sizeIn` otherwise: an unbounded axis leaves that bound untouched, and the result is
 * still constrained by the incoming constraints.
 */
fun Modifier.fractionalSizeConstraints(
  minWidthFraction: Float?,
  maxWidthFraction: Float?,
  minHeightFraction: Float?,
  maxHeightFraction: Float?,
): Modifier =
  this.layout { measurable, constraints ->
    var minW = constraints.minWidth
    var maxW = constraints.maxWidth
    var minH = constraints.minHeight
    var maxH = constraints.maxHeight
    if (constraints.hasBoundedWidth) {
      val ref = constraints.maxWidth
      maxWidthFraction?.let { maxW = minOf(maxW, (ref * it).roundToInt()) }
      minWidthFraction?.let { minW = maxOf(minW, (ref * it).roundToInt()) }
      minW = minOf(minW, maxW)
    }
    if (constraints.hasBoundedHeight) {
      val ref = constraints.maxHeight
      maxHeightFraction?.let { maxH = minOf(maxH, (ref * it).roundToInt()) }
      minHeightFraction?.let { minH = maxOf(minH, (ref * it).roundToInt()) }
      minH = minOf(minH, maxH)
    }
    val placeable = measurable.measure(Constraints(minW, maxW, minH, maxH))
    layout(
      constraints.constrainWidth(placeable.width),
      constraints.constrainHeight(placeable.height),
    ) {
      placeable.place(0, 0)
    }
  }

internal fun Density.resolveEdgePx(edge: TypedEdge?, referenceWidth: Int): Int =
  when {
    edge == null -> 0
    edge.fraction != null ->
      (referenceWidth * edge.fraction).roundToInt() + (edge.dp?.roundToPx() ?: 0)
    edge.dp != null -> edge.dp.roundToPx()
    else -> 0
  }

internal fun MeasureScope.computeBorderBoxConstraints(
  incoming: Constraints,
  isFullWidth: Boolean,
  widthDp: Dp?,
  widthFraction: Float?,
  heightDp: Dp?,
  heightFraction: Float?,
  minWidthDp: Dp?,
  maxWidthDp: Dp?,
  minHeightDp: Dp?,
  maxHeightDp: Dp?,
  minWidthFraction: Float?,
  maxWidthFraction: Float?,
  minHeightFraction: Float?,
  maxHeightFraction: Float?,
): Constraints {
  var boundMinW = incoming.minWidth
  var boundMaxW = incoming.maxWidth
  var boundMinH = incoming.minHeight
  var boundMaxH = incoming.maxHeight

  if (maxWidthDp != null) {
    boundMaxW =
      maxWidthDp.roundToPx().coerceAtLeast(0).coerceIn(incoming.minWidth, incoming.maxWidth)
  }
  if (maxWidthFraction != null && incoming.hasBoundedWidth) {
    boundMaxW =
      minOf(boundMaxW, (incoming.maxWidth * maxWidthFraction).roundToInt())
        .coerceIn(incoming.minWidth, incoming.maxWidth)
  }
  if (minWidthDp != null) {
    boundMinW =
      maxOf(boundMinW, minWidthDp.roundToPx().coerceAtLeast(0))
        .coerceIn(incoming.minWidth, incoming.maxWidth)
  }
  if (minWidthFraction != null && incoming.hasBoundedWidth) {
    boundMinW =
      maxOf(boundMinW, (incoming.maxWidth * minWidthFraction).roundToInt())
        .coerceIn(incoming.minWidth, incoming.maxWidth)
  }
  if (boundMinW > boundMaxW) {
    boundMaxW = boundMinW
  }

  if (maxHeightDp != null) {
    boundMaxH =
      maxHeightDp.roundToPx().coerceAtLeast(0).coerceIn(incoming.minHeight, incoming.maxHeight)
  }
  if (maxHeightFraction != null && incoming.hasBoundedHeight) {
    boundMaxH =
      minOf(boundMaxH, (incoming.maxHeight * maxHeightFraction).roundToInt())
        .coerceIn(incoming.minHeight, incoming.maxHeight)
  }
  if (minHeightDp != null) {
    boundMinH =
      maxOf(boundMinH, minHeightDp.roundToPx().coerceAtLeast(0))
        .coerceIn(incoming.minHeight, incoming.maxHeight)
  }
  if (minHeightFraction != null && incoming.hasBoundedHeight) {
    boundMinH =
      maxOf(boundMinH, (incoming.maxHeight * minHeightFraction).roundToInt())
        .coerceIn(incoming.minHeight, incoming.maxHeight)
  }
  if (boundMinH > boundMaxH) {
    boundMaxH = boundMinH
  }

  var minW = boundMinW
  var maxW = boundMaxW
  var minH = boundMinH
  var maxH = boundMaxH

  if (isFullWidth || (widthFraction != null && widthFraction >= 1.0f)) {
    if (incoming.hasBoundedWidth) {
      val w = incoming.maxWidth.coerceIn(boundMinW, boundMaxW)
      minW = w
      maxW = w
    }
  } else if (widthFraction != null) {
    if (incoming.hasBoundedWidth) {
      val w = (incoming.maxWidth * widthFraction).roundToInt().coerceIn(boundMinW, boundMaxW)
      minW = w
      maxW = w
    }
  } else if (widthDp != null) {
    val authoredMinW = minWidthDp?.roundToPx()?.coerceAtLeast(0) ?: 0
    val authoredMaxW = maxWidthDp?.roundToPx()?.coerceAtLeast(authoredMinW) ?: Int.MAX_VALUE
    val rawW = widthDp.roundToPx().coerceAtLeast(0).coerceIn(authoredMinW, authoredMaxW)
    val w =
      if (incoming.minWidth == incoming.maxWidth && incoming.hasBoundedWidth) {
        rawW.coerceIn(boundMinW, boundMaxW)
      } else {
        maxOf(rawW, incoming.minWidth)
      }
    minW = w
    maxW = w
  }

  if (heightFraction != null) {
    if (incoming.hasBoundedHeight) {
      val h =
        if (heightFraction >= 1.0f) incoming.maxHeight.coerceIn(boundMinH, boundMaxH)
        else (incoming.maxHeight * heightFraction).roundToInt().coerceIn(boundMinH, boundMaxH)
      minH = h
      maxH = h
    }
  } else if (heightDp != null) {
    val authoredMinH = minHeightDp?.roundToPx()?.coerceAtLeast(0) ?: 0
    val authoredMaxH = maxHeightDp?.roundToPx()?.coerceAtLeast(authoredMinH) ?: Int.MAX_VALUE
    val rawH = heightDp.roundToPx().coerceAtLeast(0).coerceIn(authoredMinH, authoredMaxH)
    val h =
      if (incoming.minHeight == incoming.maxHeight && incoming.hasBoundedHeight) {
        rawH.coerceIn(boundMinH, boundMaxH)
      } else {
        maxOf(rawH, incoming.minHeight)
      }
    minH = h
    maxH = h
  }

  return Constraints(minW, maxW, minH, maxH)
}

/**
 * Combined box-model `LayoutModifierNode` (`margin` + `width`/`height` + `min`/`max` +
 * `fractionalSizeConstraints` + `padding`), replacing up to 6 separate `LayoutModifierNode`s and
 * `LayoutModifierNodeCoordinator` wrappers per node with a single coordinator.
 */
internal data class BoxModelElement(
  val margin: TypedEdgeInsets? = null,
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
  val offsetX: Dp = 0.dp,
  val offsetY: Dp = 0.dp,
  val padding: TypedEdgeInsets? = null,
  val containingBlock: ContainingBlock? = null,
) : ModifierNodeElement<BoxModelNode>() {
  override fun create(): BoxModelNode =
    BoxModelNode(
      margin = margin,
      isFullWidth = isFullWidth,
      widthDp = widthDp,
      widthFraction = widthFraction,
      heightDp = heightDp,
      heightFraction = heightFraction,
      minWidthDp = minWidthDp,
      maxWidthDp = maxWidthDp,
      minHeightDp = minHeightDp,
      maxHeightDp = maxHeightDp,
      minWidthFraction = minWidthFraction,
      maxWidthFraction = maxWidthFraction,
      minHeightFraction = minHeightFraction,
      maxHeightFraction = maxHeightFraction,
      offsetX = offsetX,
      offsetY = offsetY,
      padding = padding,
      containingBlock = containingBlock,
    )

  override fun update(node: BoxModelNode) {
    node.update(
      margin = margin,
      isFullWidth = isFullWidth,
      widthDp = widthDp,
      widthFraction = widthFraction,
      heightDp = heightDp,
      heightFraction = heightFraction,
      minWidthDp = minWidthDp,
      maxWidthDp = maxWidthDp,
      minHeightDp = minHeightDp,
      maxHeightDp = maxHeightDp,
      minWidthFraction = minWidthFraction,
      maxWidthFraction = maxWidthFraction,
      minHeightFraction = minHeightFraction,
      maxHeightFraction = maxHeightFraction,
      offsetX = offsetX,
      offsetY = offsetY,
      padding = padding,
      containingBlock = containingBlock,
    )
  }
}

internal class BoxModelNode(
  var margin: TypedEdgeInsets?,
  var isFullWidth: Boolean,
  var widthDp: Dp?,
  var widthFraction: Float?,
  var heightDp: Dp?,
  var heightFraction: Float?,
  var minWidthDp: Dp?,
  var maxWidthDp: Dp?,
  var minHeightDp: Dp?,
  var maxHeightDp: Dp?,
  var minWidthFraction: Float?,
  var maxWidthFraction: Float?,
  var minHeightFraction: Float?,
  var maxHeightFraction: Float?,
  var offsetX: Dp,
  var offsetY: Dp,
  var padding: TypedEdgeInsets?,
  var containingBlock: ContainingBlock?,
) : Modifier.Node(), LayoutModifierNode {
  fun update(
    margin: TypedEdgeInsets?,
    isFullWidth: Boolean,
    widthDp: Dp?,
    widthFraction: Float?,
    heightDp: Dp?,
    heightFraction: Float?,
    minWidthDp: Dp?,
    maxWidthDp: Dp?,
    minHeightDp: Dp?,
    maxHeightDp: Dp?,
    minWidthFraction: Float?,
    maxWidthFraction: Float?,
    minHeightFraction: Float?,
    maxHeightFraction: Float?,
    offsetX: Dp,
    offsetY: Dp,
    padding: TypedEdgeInsets?,
    containingBlock: ContainingBlock?,
  ) {
    this.margin = margin
    this.isFullWidth = isFullWidth
    this.widthDp = widthDp
    this.widthFraction = widthFraction
    this.heightDp = heightDp
    this.heightFraction = heightFraction
    this.minWidthDp = minWidthDp
    this.maxWidthDp = maxWidthDp
    this.minHeightDp = minHeightDp
    this.maxHeightDp = maxHeightDp
    this.minWidthFraction = minWidthFraction
    this.maxWidthFraction = maxWidthFraction
    this.minHeightFraction = minHeightFraction
    this.maxHeightFraction = maxHeightFraction
    this.offsetX = offsetX
    this.offsetY = offsetY
    this.padding = padding
    this.containingBlock = containingBlock
    invalidateMeasurement()
  }

  override fun MeasureScope.measure(
    measurable: Measurable,
    constraints: Constraints,
  ): MeasureResult {
    val m = margin
    val cbW = containingBlock?.widthPx ?: -1
    val mRefW = if (cbW >= 0) cbW else if (constraints.hasBoundedWidth) constraints.maxWidth else 0
    val mLeft = if (m != null) resolveEdgePx(m.effectiveLeft(layoutDirection), mRefW) else 0
    val mTop = if (m != null) resolveEdgePx(m.top, mRefW) else 0
    val mRight = if (m != null) resolveEdgePx(m.effectiveRight(layoutDirection), mRefW) else 0
    val mBottom = if (m != null) resolveEdgePx(m.bottom, mRefW) else 0
    val mH = mLeft + mRight
    val mV = mTop + mBottom

    val afterMargin = if (mH != 0 || mV != 0) constraints.offset(-mH, -mV) else constraints
    val borderBoxConstraints =
      computeBorderBoxConstraints(
        incoming = afterMargin,
        isFullWidth = isFullWidth,
        widthDp = widthDp,
        widthFraction = widthFraction,
        heightDp = heightDp,
        heightFraction = heightFraction,
        minWidthDp = minWidthDp,
        maxWidthDp = maxWidthDp,
        minHeightDp = minHeightDp,
        maxHeightDp = maxHeightDp,
        minWidthFraction = minWidthFraction,
        maxWidthFraction = maxWidthFraction,
        minHeightFraction = minHeightFraction,
        maxHeightFraction = maxHeightFraction,
      )

    val p = padding
    val pRefW =
      if (cbW >= 0) cbW
      else if (borderBoxConstraints.hasBoundedWidth) borderBoxConstraints.maxWidth else 0
    val pLeft = if (p != null) resolveEdgePx(p.effectiveLeft(layoutDirection), pRefW) else 0
    val pTop = if (p != null) resolveEdgePx(p.top, pRefW) else 0
    val pRight = if (p != null) resolveEdgePx(p.effectiveRight(layoutDirection), pRefW) else 0
    val pBottom = if (p != null) resolveEdgePx(p.bottom, pRefW) else 0
    val pH = pLeft + pRight
    val pV = pTop + pBottom

    val contentConstraints =
      if (pH != 0 || pV != 0) borderBoxConstraints.offset(-pH, -pV) else borderBoxConstraints
    val placeable = measurable.measure(contentConstraints)
    val borderBoxW = borderBoxConstraints.constrainWidth(placeable.width + pH)
    val borderBoxH = borderBoxConstraints.constrainHeight(placeable.height + pV)
    val outerW = constraints.constrainWidth(borderBoxW + mH)
    val outerH = constraints.constrainHeight(borderBoxH + mV)
    val offXPx = if (offsetX != 0.dp) offsetX.roundToPx() else 0
    val offYPx = if (offsetY != 0.dp) offsetY.roundToPx() else 0
    val effectiveMLeft =
      if (layoutDirection == LayoutDirection.Rtl && outerW < borderBoxW + mH) {
        outerW - mRight - borderBoxW
      } else {
        mLeft
      }
    val placeX = effectiveMLeft + offXPx + pLeft
    val placeY = mTop + offYPx + pTop
    return layout(outerW, outerH) { placeable.place(placeX, placeY) }
  }
}

internal fun buildDecoratedPaintAndPositionModifier(
  node: UpbNode,
  styleVp: Long,
  viewportState: AetherHostState,
  renderFlags: Long,
  lean: Boolean,
  merged: Boolean,
  nodeType: ClientNodeType,
  effectiveLayoutDirection: androidx.compose.ui.unit.LayoutDirection,
  colorScheme: ColorScheme,
  shape: androidx.compose.ui.graphics.Shape,
  hasRoundedCorners: Boolean,
  activeBgColor: Color,
  animBgColorState: State<Color>?,
  backgroundGradient: TypedGradient?,
  typedBorder: TypedBorderInfo?,
  interactionModifier: Modifier,
  resolvedPadding: TypedEdgeInsets?,
  hasPointerInputBetweenBoxAndPadding: Boolean,
  containingBlock: ContainingBlock? = null,
  backdropBlurRadiusDp: Dp? = null,
  blurredTintColor: Color = Color.Transparent,
  surfaceTint: SurfaceTint? = null,
): Modifier {
  var isFullWidth = false
  var widthFraction: Float? = null
  var widthDp: Dp? = null
  var heightFraction: Float? = null
  var heightDp: Dp? = null
  var minWidthDp: Dp? = null
  var maxWidthDp: Dp? = null
  var minHeightDp: Dp? = null
  var maxHeightDp: Dp? = null
  var minWidthFraction: Float? = null
  var maxWidthFraction: Float? = null
  var minHeightFraction: Float? = null
  var maxHeightFraction: Float? = null
  var sizeModifier: Modifier = Modifier

  if ((renderFlags and RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0L) {
    if (merged) {
      if (lean) {
        val needSizes =
          (renderFlags and RENDER_FLAG_IS_FULL_WIDTH) == 0L ||
            (renderFlags and
              (RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
                RENDER_FLAG_HAS_MIN_MAX_WIDTH or
                RENDER_FLAG_HAS_MIN_MAX_HEIGHT)) != 0L
        val kinds = if (needSizes) node.edgeKinds(styleVp) else UNKNOWN_EDGE_KINDS
        if ((renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L) {
          isFullWidth = true
        } else if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L) {
          widthFraction = node.widthFraction(styleVp, kinds)
          if (widthFraction == null) {
            widthDp = node.widthDp(styleVp, viewportState, kinds)
          }
        }
        if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L) {
          heightFraction = node.heightFraction(styleVp, kinds)
          if (heightFraction == null) {
            heightDp = node.heightDp(styleVp, viewportState, kinds)
          }
        }
        if ((renderFlags and RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0L) {
          minWidthDp = node.minWidthDp(styleVp, viewportState, kinds)
          maxWidthDp = node.maxWidthDp(styleVp, viewportState, kinds)
          minWidthFraction = node.minWidthFraction(styleVp, kinds)
          maxWidthFraction = node.maxWidthFraction(styleVp, kinds)
        }
        if ((renderFlags and RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0L) {
          minHeightDp = node.minHeightDp(styleVp, viewportState, kinds)
          maxHeightDp = node.maxHeightDp(styleVp, viewportState, kinds)
          minHeightFraction = node.minHeightFraction(styleVp, kinds)
          maxHeightFraction = node.maxHeightFraction(styleVp, kinds)
        }
      } else {
        widthFraction = node.widthFraction(styleVp)
        if (widthFraction == null) {
          widthDp = node.widthDp(styleVp, viewportState)
        }
        heightFraction = node.heightFraction(styleVp)
        if (heightFraction == null) {
          heightDp = node.heightDp(styleVp, viewportState)
        }
        minWidthDp = node.minWidthDp(styleVp, viewportState)
        maxWidthDp = node.maxWidthDp(styleVp, viewportState)
        minHeightDp = node.minHeightDp(styleVp, viewportState)
        maxHeightDp = node.maxHeightDp(styleVp, viewportState)
        minWidthFraction = node.minWidthFraction(styleVp)
        maxWidthFraction = node.maxWidthFraction(styleVp)
        minHeightFraction = node.minHeightFraction(styleVp)
        maxHeightFraction = node.maxHeightFraction(styleVp)
      }
    } else if (lean) {
      if ((renderFlags and RENDER_FLAG_IS_FULL_WIDTH) != 0L) {
        sizeModifier = sizeModifier.fillMaxWidth()
      } else if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L) {
        val wf = node.widthFraction(styleVp)
        if (wf != null) {
          sizeModifier =
            if (wf >= 1.0f) sizeModifier.fillMaxWidth() else sizeModifier.fillMaxWidth(wf)
        } else {
          node.widthDp(styleVp, viewportState)?.let { sizeModifier = sizeModifier.width(it) }
        }
      }
      if ((renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L) {
        val hf = node.heightFraction(styleVp)
        if (hf != null) {
          sizeModifier =
            if (hf >= 1.0f) sizeModifier.fillMaxHeight() else sizeModifier.fillMaxHeight(hf)
        } else {
          node.heightDp(styleVp, viewportState)?.let { sizeModifier = sizeModifier.height(it) }
        }
      }
      val hasMinMaxW = (renderFlags and RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0L
      val hasMinMaxH = (renderFlags and RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0L
      if (hasMinMaxW) {
        val minW = node.minWidthDp(styleVp, viewportState)
        val maxW = node.maxWidthDp(styleVp, viewportState)
        if (minW != null || maxW != null) {
          sizeModifier =
            sizeModifier.widthIn(min = minW ?: Dp.Unspecified, max = maxW ?: Dp.Unspecified)
        }
      }
      if (hasMinMaxH) {
        val minH = node.minHeightDp(styleVp, viewportState)
        val maxH = node.maxHeightDp(styleVp, viewportState)
        if (minH != null || maxH != null) {
          sizeModifier =
            sizeModifier.heightIn(min = minH ?: Dp.Unspecified, max = maxH ?: Dp.Unspecified)
        }
      }
      if (hasMinMaxW || hasMinMaxH) {
        val minWFrac = if (hasMinMaxW) node.minWidthFraction(styleVp) else null
        val maxWFrac = if (hasMinMaxW) node.maxWidthFraction(styleVp) else null
        val minHFrac = if (hasMinMaxH) node.minHeightFraction(styleVp) else null
        val maxHFrac = if (hasMinMaxH) node.maxHeightFraction(styleVp) else null
        if (minWFrac != null || maxWFrac != null || minHFrac != null || maxHFrac != null) {
          sizeModifier =
            sizeModifier.fractionalSizeConstraints(minWFrac, maxWFrac, minHFrac, maxHFrac)
        }
      }
    } else {
      val wf = node.widthFraction(styleVp)
      if (wf != null) {
        sizeModifier =
          if (wf >= 1.0f) sizeModifier.fillMaxWidth() else sizeModifier.fillMaxWidth(wf)
      } else {
        node.widthDp(styleVp, viewportState)?.let { sizeModifier = sizeModifier.width(it) }
      }

      val hf = node.heightFraction(styleVp)
      if (hf != null) {
        sizeModifier =
          if (hf >= 1.0f) sizeModifier.fillMaxHeight() else sizeModifier.fillMaxHeight(hf)
      } else {
        node.heightDp(styleVp, viewportState)?.let { sizeModifier = sizeModifier.height(it) }
      }

      val minW = node.minWidthDp(styleVp, viewportState)
      val maxW = node.maxWidthDp(styleVp, viewportState)
      val minH = node.minHeightDp(styleVp, viewportState)
      val maxH = node.maxHeightDp(styleVp, viewportState)

      if (minW != null || maxW != null) {
        sizeModifier =
          sizeModifier.widthIn(min = minW ?: Dp.Unspecified, max = maxW ?: Dp.Unspecified)
      }
      if (minH != null || maxH != null) {
        sizeModifier =
          sizeModifier.heightIn(min = minH ?: Dp.Unspecified, max = maxH ?: Dp.Unspecified)
      }

      val minWFrac = node.minWidthFraction(styleVp)
      val maxWFrac = node.maxWidthFraction(styleVp)
      val minHFrac = node.minHeightFraction(styleVp)
      val maxHFrac = node.maxHeightFraction(styleVp)
      if (minWFrac != null || maxWFrac != null || minHFrac != null || maxHFrac != null) {
        sizeModifier =
          sizeModifier.fractionalSizeConstraints(minWFrac, maxWFrac, minHFrac, maxHFrac)
      }
    }
  }

  val posCode =
    if ((renderFlags and RENDER_FLAG_STYLE_INSET) != 0L) node.positionVal(styleVp) else 0
  var offX = 0.dp
  var offY = 0.dp
  if (posCode == 1 || posCode == 2 || posCode == 3) {
    val insetLeft =
      node.effectiveInsetLeftDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
    val insetRight =
      node.effectiveInsetRightDp(styleVp, viewportState, effectiveLayoutDirection) ?: 0.dp
    val insetTop = node.insetTopDp(styleVp, viewportState) ?: 0.dp
    val insetBottom = node.insetBottomDp(styleVp, viewportState) ?: 0.dp
    offX = if (insetLeft != 0.dp) insetLeft else -insetRight
    offY = if (insetTop != 0.dp) insetTop else -insetBottom
  }
  val hasOffset = offX != 0.dp || offY != 0.dp

  val ratio =
    if (
      if (lean) (renderFlags and RENDER_FLAG_HAS_ASPECT_RATIO) != 0L
      else (renderFlags and RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0L
    ) {
      node.aspectRatioVal(styleVp)?.takeIf { it > 0f }
    } else {
      null
    }

  val boxShadows =
    if ((renderFlags and RENDER_FLAG_STYLE_BOX_SHADOWS) != 0L) {
      if (merged) node.boxShadowsList(styleVp, viewportState, colorScheme, renderFlags)
      else node.boxShadowsList(styleVp, viewportState, colorScheme)
    } else {
      emptyList()
    }
  val typedOutline =
    if ((renderFlags and RENDER_FLAG_STYLE_OUTLINE) != 0L) {
      (if (merged) node.outlineVal(styleVp, viewportState, colorScheme, renderFlags)
        else node.outlineVal(styleVp, viewportState, colorScheme))
        ?.takeIf { it.width > 0.dp }
    } else {
      null
    }
  val borderSides =
    if ((renderFlags and RENDER_FLAG_STYLE_BORDER_SIDES) != 0L) {
      if (merged) node.borderSidesVal(styleVp, viewportState, colorScheme, renderFlags)
      else node.borderSidesVal(styleVp, viewportState, colorScheme)
    } else {
      null
    }

  var layoutModifier: Modifier
  if (merged) {
    val margin =
      if ((renderFlags and RENDER_FLAG_STYLE_MARGIN) != 0L) {
        node.marginInsets(styleVp, viewportState, renderFlags)
      } else {
        null
      }
    val hasSize =
      isFullWidth ||
        widthFraction != null ||
        widthDp != null ||
        heightFraction != null ||
        heightDp != null ||
        minWidthDp != null ||
        maxWidthDp != null ||
        minHeightDp != null ||
        maxHeightDp != null ||
        minWidthFraction != null ||
        maxWidthFraction != null ||
        minHeightFraction != null ||
        maxHeightFraction != null
    val isButtonNode =
      nodeType == ClientNodeType.BUTTON ||
        nodeType == ClientNodeType.PICKER ||
        nodeType == ClientNodeType.DATE_PICKER
    val isScrollContainer =
      nodeType == ClientNodeType.SCROLL_VIEW ||
        node.isVerticallyScrollableStack(styleVp, renderFlags, nodeType, lean)
    val effectiveBgColor = if (isButtonNode) Color.Transparent else activeBgColor
    val effectiveBackdropBlurDp = if (isButtonNode) null else backdropBlurRadiusDp
    val effectiveBlurredTintColor = if (isButtonNode) Color.Transparent else blurredTintColor
    val backdropScope = viewportState.backdropBlurScope
    val effectiveSurfaceTint = if (isButtonNode) null else surfaceTint
    val effectiveAnimBgColorState = if (isButtonNode) null else animBgColorState
    val effectiveTypedBorder = if (isButtonNode) null else typedBorder
    val fusedPadding =
      if (!hasPointerInputBetweenBoxAndPadding && !isScrollContainer && !isButtonNode) {
        resolvedPadding
      } else {
        null
      }
    val isOverflowHidden = (renderFlags and RENDER_FLAG_IS_OVERFLOW_HIDDEN) != 0L
    val needsClip =
      isOverflowHidden ||
        (hasRoundedCorners &&
          (nodeType == ClientNodeType.IMAGE || nodeType == ClientNodeType.VIDEO))
    val bgGradBrush = backgroundGradient?.let { GradientBrush(it) }
    val hasPaint =
      boxShadows.isNotEmpty() ||
        typedOutline != null ||
        effectiveAnimBgColorState != null ||
        effectiveBgColor != Color.Transparent ||
        effectiveBackdropBlurDp != null ||
        bgGradBrush != null ||
        effectiveTypedBorder != null ||
        borderSides != null
    val hasBoxModel = margin != null || hasSize || fusedPadding != null || hasOffset

    if (ratio == null && !needsClip) {
      layoutModifier =
        when {
          hasBoxModel && hasPaint ->
            BoxStyleElement(
                margin = margin,
                isFullWidth = isFullWidth,
                widthDp = widthDp,
                widthFraction = widthFraction,
                heightDp = heightDp,
                heightFraction = heightFraction,
                minWidthDp = minWidthDp,
                maxWidthDp = maxWidthDp,
                minHeightDp = minHeightDp,
                maxHeightDp = maxHeightDp,
                minWidthFraction = minWidthFraction,
                maxWidthFraction = maxWidthFraction,
                minHeightFraction = minHeightFraction,
                maxHeightFraction = maxHeightFraction,
                offsetX = offX,
                offsetY = offY,
                padding = fusedPadding,
                containingBlock = containingBlock,
                shadows = boxShadows,
                outline = typedOutline,
                backgroundColor = effectiveBgColor,
                animatedBgColorState = effectiveAnimBgColorState,
                backgroundGradient = bgGradBrush,
                border = effectiveTypedBorder,
                borderSides = borderSides,
                shape = shape,
                backdropBlurRadiusDp = effectiveBackdropBlurDp,
                blurredTintColor = effectiveBlurredTintColor,
                backdropScope = backdropScope,
                surfaceTint = effectiveSurfaceTint,
              )
              .then(interactionModifier)
          hasBoxModel ->
            BoxModelElement(
                margin = margin,
                isFullWidth = isFullWidth,
                widthDp = widthDp,
                widthFraction = widthFraction,
                heightDp = heightDp,
                heightFraction = heightFraction,
                minWidthDp = minWidthDp,
                maxWidthDp = maxWidthDp,
                minHeightDp = minHeightDp,
                maxHeightDp = maxHeightDp,
                minWidthFraction = minWidthFraction,
                maxWidthFraction = maxWidthFraction,
                minHeightFraction = minHeightFraction,
                maxHeightFraction = maxHeightFraction,
                offsetX = offX,
                offsetY = offY,
                padding = fusedPadding,
                containingBlock = containingBlock,
              )
              .then(interactionModifier)
          hasPaint ->
            interactionModifier.then(
              PaintElement(
                shadows = boxShadows,
                outline = typedOutline,
                backgroundColor = effectiveBgColor,
                animatedBgColorState = effectiveAnimBgColorState,
                backgroundGradient = bgGradBrush,
                border = effectiveTypedBorder,
                borderSides = borderSides,
                shape = shape,
                backdropBlurRadiusDp = effectiveBackdropBlurDp,
                blurredTintColor = effectiveBlurredTintColor,
                backdropScope = backdropScope,
                surfaceTint = effectiveSurfaceTint,
              )
            )
          else -> interactionModifier
        }
    } else {
      layoutModifier =
        (if (margin != null || hasSize || hasOffset)
            BoxModelElement(
              margin = margin,
              isFullWidth = isFullWidth,
              widthDp = widthDp,
              widthFraction = widthFraction,
              heightDp = heightDp,
              heightFraction = heightFraction,
              minWidthDp = minWidthDp,
              maxWidthDp = maxWidthDp,
              minHeightDp = minHeightDp,
              maxHeightDp = maxHeightDp,
              minWidthFraction = minWidthFraction,
              maxWidthFraction = maxWidthFraction,
              minHeightFraction = minHeightFraction,
              maxHeightFraction = maxHeightFraction,
              offsetX = offX,
              offsetY = offY,
              padding = null,
              containingBlock = containingBlock,
            )
          else Modifier)
          .then(interactionModifier)
      if (ratio != null) {
        layoutModifier = layoutModifier.then(Modifier.aspectRatio(ratio))
      }
      if (needsClip) {
        if (boxShadows.isNotEmpty() || typedOutline != null) {
          layoutModifier =
            layoutModifier.then(
              PaintElement(shadows = boxShadows, outline = typedOutline, shape = shape)
            )
        }
        layoutModifier =
          if (hasRoundedCorners) layoutModifier.then(Modifier.clip(shape))
          else layoutModifier.then(Modifier.clipToBounds())
        if (
          effectiveAnimBgColorState != null ||
            effectiveBgColor != Color.Transparent ||
            effectiveBackdropBlurDp != null ||
            bgGradBrush != null ||
            effectiveTypedBorder != null ||
            borderSides != null
        ) {
          layoutModifier =
            layoutModifier.then(
              PaintElement(
                backgroundColor = effectiveBgColor,
                animatedBgColorState = effectiveAnimBgColorState,
                backgroundGradient = bgGradBrush,
                border = effectiveTypedBorder,
                borderSides = borderSides,
                shape = shape,
                backdropBlurRadiusDp = effectiveBackdropBlurDp,
                blurredTintColor = effectiveBlurredTintColor,
                backdropScope = backdropScope,
                surfaceTint = effectiveSurfaceTint,
              )
            )
        }
      } else if (hasPaint) {
        layoutModifier =
          layoutModifier.then(
            PaintElement(
              shadows = boxShadows,
              outline = typedOutline,
              backgroundColor = effectiveBgColor,
              animatedBgColorState = effectiveAnimBgColorState,
              backgroundGradient = bgGradBrush,
              border = effectiveTypedBorder,
              borderSides = borderSides,
              shape = shape,
              backdropBlurRadiusDp = effectiveBackdropBlurDp,
              blurredTintColor = effectiveBlurredTintColor,
              backdropScope = backdropScope,
              surfaceTint = effectiveSurfaceTint,
            )
          )
      }
      if (fusedPadding != null) {
        layoutModifier = layoutModifier.applyResolvedEdgeInsets(fusedPadding, containingBlock)
      }
    }
  } else {
    layoutModifier =
      (if ((renderFlags and RENDER_FLAG_STYLE_MARGIN) != 0L)
          (if (lean) node.marginInsets(styleVp, viewportState, renderFlags)
            else node.marginInsets(styleVp, viewportState))
            ?.let { Modifier.applyResolvedEdgeInsets(it, containingBlock) } ?: Modifier
        else Modifier)
        .then(sizeModifier)
        .then(interactionModifier)
    if (hasOffset) {
      layoutModifier = layoutModifier.then(Modifier.absoluteOffset(x = offX, y = offY))
    }
    if (ratio != null) {
      layoutModifier = layoutModifier.then(Modifier.aspectRatio(ratio))
    }
    for (shadow in boxShadows) {
      layoutModifier =
        layoutModifier.aetherShadow(
          color = shadow.color,
          blurRadius = shadow.blurRadius.value,
          offsetX = shadow.offsetX.value,
          offsetY = shadow.offsetY.value,
          spreadRadius = shadow.spreadRadius.value,
          shape = shape,
        )
    }

    if (typedOutline != null) {
      layoutModifier = layoutModifier.aetherOutline(typedOutline, shape)
    }

    if (hasRoundedCorners) {
      layoutModifier = layoutModifier.then(Modifier.clip(shape))
    } else if ((renderFlags and RENDER_FLAG_IS_OVERFLOW_HIDDEN) != 0L) {
      layoutModifier = layoutModifier.then(Modifier.clipToBounds())
    }

    if (animBgColorState != null) {
      layoutModifier =
        layoutModifier.then(
          Modifier.drawBehind {
            val rawBg = animBgColorState.value
            val bg = surfaceTint?.effective(rawBg) ?: rawBg
            if (bg != Color.Transparent) {
              drawRect(bg)
            }
          }
        )
    } else if (activeBgColor != Color.Transparent) {
      layoutModifier = layoutModifier.then(Modifier.background(activeBgColor))
    }
    if (backgroundGradient != null) {
      layoutModifier = layoutModifier.then(Modifier.background(GradientBrush(backgroundGradient)))
    }

    if (typedBorder != null) {
      layoutModifier =
        layoutModifier.aetherBorder(
          typedBorder.width,
          typedBorder.color,
          typedBorder.styleCode,
          shape,
        )
    }

    if (borderSides != null) {
      layoutModifier = layoutModifier.aetherBorderSides(borderSides)
    }
  }
  return layoutModifier
}

fun parseAspectRatio(ratioStr: String): Float? {
  val clean = ratioStr.trim()
  if (clean.isEmpty()) return null

  return if (clean.contains(":")) {
    val parts = clean.split(":")
    if (parts.size == 2) {
      val width = parts[0].toFloatOrNull()
      val height = parts[1].toFloatOrNull()
      if (width != null && height != null && height != 0f) {
        width / height
      } else {
        null
      }
    } else {
      null
    }
  } else {
    clean.toFloatOrNull()
  }
}

fun resolveHorizontalAlignment(alignStr: String?): androidx.compose.ui.Alignment.Horizontal? {
  return when (alignStr?.trim()?.lowercase()) {
    "start",
    "flex-start",
    "left" -> androidx.compose.ui.Alignment.Start
    "center" -> androidx.compose.ui.Alignment.CenterHorizontally
    "end",
    "flex-end",
    "right" -> androidx.compose.ui.Alignment.End
    else -> null
  }
}

fun resolveVerticalAlignment(alignStr: String?): androidx.compose.ui.Alignment.Vertical? {
  return when (alignStr?.trim()?.lowercase()) {
    "top",
    "start",
    "flex-start" -> androidx.compose.ui.Alignment.Top
    "center",
    "middle" -> androidx.compose.ui.Alignment.CenterVertically
    "bottom",
    "end",
    "flex-end" -> androidx.compose.ui.Alignment.Bottom
    else -> null
  }
}

fun resolveBoxAlignment(alignStr: String?): androidx.compose.ui.Alignment? {
  return when (alignStr?.trim()?.lowercase()) {
    "top-start",
    "top-left" -> androidx.compose.ui.Alignment.TopStart
    "top-center" -> androidx.compose.ui.Alignment.TopCenter
    "top-end",
    "top-right" -> androidx.compose.ui.Alignment.TopEnd
    "center-start",
    "center-left" -> androidx.compose.ui.Alignment.CenterStart
    "center" -> androidx.compose.ui.Alignment.Center
    "center-end",
    "center-right" -> androidx.compose.ui.Alignment.CenterEnd
    "bottom-start",
    "bottom-left" -> androidx.compose.ui.Alignment.BottomStart
    "bottom-center" -> androidx.compose.ui.Alignment.BottomCenter
    "bottom-end",
    "bottom-right" -> androidx.compose.ui.Alignment.BottomEnd
    "start",
    "left" -> androidx.compose.ui.Alignment.CenterStart
    "end",
    "right" -> androidx.compose.ui.Alignment.CenterEnd
    "top" -> androidx.compose.ui.Alignment.TopCenter
    "bottom" -> androidx.compose.ui.Alignment.BottomCenter
    else -> null
  }
}

/**
 * Applies typed `LayoutStyle.padding` (or `margin` when [isMargin]) as physical or logical insets.
 *
 * Physical edges (`left`/`right`) use `absolutePadding`; logical edges (`start`/`end`) use
 * direction-aware `padding`; when both physical and logical horizontal edges are present on the
 * same node, logical wins on the resolved physical edge (R3.1).
 */
@Composable
fun Modifier.resolvePaddingModifier(node: UpbNode, isMargin: Boolean): Modifier {
  val vp = LocalViewportHandle.current
  val vs = LocalViewportState.current
  val insets =
    (if (isMargin) node.marginInsets(vp, vs) else node.paddingInsets(vp, vs)) ?: return this
  return applyResolvedEdgeInsets(insets)
}

internal fun Modifier.resolvePaddingModifier(
  node: UpbNode,
  vp: Long,
  vs: AetherHostState?,
  renderFlags: Long,
  isMargin: Boolean,
): Modifier {
  val insets =
    (if (isMargin) node.marginInsets(vp, vs, renderFlags)
    else node.paddingInsets(vp, vs, renderFlags)) ?: return this
  return applyResolvedEdgeInsets(insets)
}

internal const val PADDING_OR_BORDER_FLAGS =
  RENDER_FLAG_STYLE_PADDING or RENDER_FLAG_STYLE_BORDER or RENDER_FLAG_STYLE_BORDER_SIDES

/**
 * Applies [insets] as padding. A percentage edge resolves against [containingBlock]'s width when
 * the parent flex container recorded one (CSS: the containing block's width), else against the
 * incoming max width.
 */
internal fun Modifier.applyResolvedEdgeInsets(
  insets: TypedEdgeInsets,
  containingBlock: ContainingBlock? = null,
): Modifier {
  if (!insets.hasFraction) {
    val hasLogical = insets.start != null || insets.end != null
    val hasPhysical = insets.left != null || insets.right != null
    if (!hasLogical) {
      return this.absolutePadding(
        left = insets.left?.dp ?: 0.dp,
        top = insets.top?.dp ?: 0.dp,
        right = insets.right?.dp ?: 0.dp,
        bottom = insets.bottom?.dp ?: 0.dp,
      )
    }
    if (!hasPhysical) {
      return this.padding(
        start = insets.start?.dp ?: 0.dp,
        top = insets.top?.dp ?: 0.dp,
        end = insets.end?.dp ?: 0.dp,
        bottom = insets.bottom?.dp ?: 0.dp,
      )
    }
  }

  return this.layout { measurable, constraints ->
    val cbWidth = containingBlock?.widthPx ?: -1
    val referenceWidth =
      if (cbWidth >= 0) cbWidth else if (constraints.hasBoundedWidth) constraints.maxWidth else 0
    val left = resolveEdgePx(insets.effectiveLeft(layoutDirection), referenceWidth)
    val top = resolveEdgePx(insets.top, referenceWidth)
    val right = resolveEdgePx(insets.effectiveRight(layoutDirection), referenceWidth)
    val bottom = resolveEdgePx(insets.bottom, referenceWidth)
    val horizontal = left + right
    val vertical = top + bottom
    val placeable = measurable.measure(constraints.offset(-horizontal, -vertical))
    val width = constraints.constrainWidth(placeable.width + horizontal)
    val height = constraints.constrainHeight(placeable.height + vertical)
    val placeX =
      if (layoutDirection == LayoutDirection.Rtl && width < placeable.width + horizontal) {
        width - right - placeable.width
      } else {
        left
      }
    layout(width, height) { placeable.place(placeX, top) }
  }
}
