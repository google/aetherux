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

import android.os.Build
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.AbsoluteRoundedCornerShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSimple
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Outline
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.layout.layout
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.GlobalPositionAwareModifierNode
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.TraversableNode
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.node.invalidateMeasurement
import androidx.compose.ui.node.requireLayoutCoordinates
import androidx.compose.ui.node.traverseAncestors
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset

internal object BackdropTraverseKey

/**
 * Coordinates real-time `RenderNode` backdrop blur within a viewport on Android 12+ (API 31+).
 *
 * When [hasSubscribers] is false (no mounted node uses `backdrop_blur` or `surface_material`),
 * [BackdropContributorNode] draws directly without allocating or recording a `RenderNode`.
 */
internal class BackdropBlurScope {
  val contributors = ArrayList<BackdropContributorNode>(8)
  val consumers = ArrayList<DrawModifierNode>(4)
  val embeddedViews = ArrayList<EmbeddedViewNode>(2)

  val hasSubscribers: Boolean
    get() = consumers.isNotEmpty()

  fun registerContributor(node: BackdropContributorNode) {
    if (!contributors.contains(node)) {
      contributors.add(node)
    }
  }

  fun unregisterContributor(node: BackdropContributorNode) {
    contributors.remove(node)
  }

  fun registerConsumer(node: DrawModifierNode) {
    if (!consumers.contains(node)) {
      val wasEmpty = consumers.isEmpty()
      consumers.add(node)
      if (wasEmpty) {
        for (i in 0 until contributors.size) {
          val c = contributors[i]
          if (c.node.isAttached) c.invalidateDraw()
        }
      }
    }
  }

  fun unregisterConsumer(node: DrawModifierNode) {
    consumers.remove(node)
  }

  /**
   * Adds to [out] the contributors that show a `SurfaceView`, which must not be drawn into a blur.
   *
   * A `SurfaceView`'s pixels are in a surface of their own, so a blur cannot show them anyway. And
   * Android moves that surface to wherever the view was last drawn: drawing it a second time inside
   * a blurred node shifts the picture on screen, away from where touches land.
   */
  fun collectSurfaceContributors(out: ArrayList<BackdropContributorNode>) {
    for (i in 0 until embeddedViews.size) {
      val view = embeddedViews[i]
      if (!view.showsSurface()) continue
      view.traverseAncestors(BackdropTraverseKey) { ancestor ->
        if (ancestor is BackdropContributorNode) out.add(ancestor)
        true
      }
    }
  }

  /**
   * Re-records every blurred surface: a source moved on screen without redrawing (a placement or
   * graphics-layer change), so the offsets the consumers baked into their blur are stale.
   */
  fun invalidateConsumers() {
    for (i in 0 until consumers.size) {
      val c = consumers[i]
      if (c.node.isAttached) c.invalidateDraw()
    }
  }
}

/** Marks a node that embeds an Android view, so [BackdropBlurScope] can find `SurfaceView`s. */
internal fun Modifier.aetherEmbeddedView(scope: BackdropBlurScope): Modifier {
  if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return this
  return this.then(EmbeddedViewElement(scope))
}

internal data class EmbeddedViewElement(val scope: BackdropBlurScope) :
  ModifierNodeElement<EmbeddedViewNode>() {
  override fun create(): EmbeddedViewNode = EmbeddedViewNode(scope)

  override fun update(node: EmbeddedViewNode) {
    if (node.scope === scope) return
    node.scope.embeddedViews.remove(node)
    node.scope = scope
    scope.embeddedViews.add(node)
  }
}

internal class EmbeddedViewNode(var scope: BackdropBlurScope) :
  Modifier.Node(), DrawModifierNode, CompositionLocalConsumerModifierNode {
  private var showedSurface = false

  override fun onAttach() {
    scope.embeddedViews.add(this)
  }

  override fun onDetach() {
    scope.embeddedViews.remove(this)
    showedSurface = false
  }

  /** The view may be created after the blur was recorded: record it again without the surface. */
  override fun ContentDrawScope.draw() {
    drawContent()
    val shows = scope.hasSubscribers && showsSurface()
    if (shows != showedSurface) {
      showedSurface = shows
      if (shows) currentValueOf(LocalView).post { scope.invalidateConsumers() }
    }
  }

  /** Whether a visible `SurfaceView` lies within this node. */
  fun showsSurface(): Boolean {
    if (!isAttached) return false
    val coords = requireLayoutCoordinates()
    if (!coords.isAttached) return false
    val origin = coords.localToWindow(Offset.Zero)
    val bounds = Rect(origin, Size(coords.size.width.toFloat(), coords.size.height.toFloat()))
    return containsSurface(currentValueOf(LocalView), bounds)
  }

  private fun containsSurface(view: android.view.View, bounds: Rect): Boolean {
    if (view.visibility != android.view.View.VISIBLE) return false
    if (view is android.view.SurfaceView) {
      val at = IntArray(2).also { view.getLocationInWindow(it) }
      val left = at[0].toFloat()
      val top = at[1].toFloat()
      return bounds.overlaps(Rect(left, top, left + view.width, top + view.height))
    }
    if (view !is android.view.ViewGroup) return false
    for (i in 0 until view.childCount) if (containsSurface(view.getChildAt(i), bounds)) return true
    return false
  }
}

internal fun Modifier.aetherBackdropContributor(
  scope: BackdropBlurScope,
  parentHandle: Long,
  childIndex: Int,
): Modifier {
  if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return this
  return this.then(
    BackdropContributorElement(scope = scope, parentHandle = parentHandle, childIndex = childIndex)
  )
}

internal data class BackdropContributorElement(
  val scope: BackdropBlurScope,
  val parentHandle: Long,
  val childIndex: Int,
) : ModifierNodeElement<BackdropContributorNode>() {
  override fun create(): BackdropContributorNode =
    BackdropContributorNode(scope = scope, parentHandle = parentHandle, childIndex = childIndex)

  override fun update(node: BackdropContributorNode) {
    node.scope = scope
    node.parentHandle = parentHandle
    node.childIndex = childIndex
  }
}

internal class BackdropContributorNode(
  var scope: BackdropBlurScope,
  var parentHandle: Long,
  var childIndex: Int,
) : Modifier.Node(), DrawModifierNode, TraversableNode, GlobalPositionAwareModifierNode {
  override val traverseKey: Any
    get() = BackdropTraverseKey

  var renderNode: android.graphics.RenderNode? = null
    private set

  var hasRecorded: Boolean = false
    private set

  var isRecording: Boolean = false
    private set

  var windowOffset: Offset = Offset.Zero
    private set

  override fun onAttach() {
    scope.registerContributor(this)
  }

  /**
   * A source that moves without redrawing (placement, scroll offset or graphics-layer change) keeps
   * its display list but not its position: refresh the offset and re-record the consumers' blur so
   * the backdrop tracks it. A no-op unless a blurred surface is mounted.
   */
  override fun onGloballyPositioned(coordinates: LayoutCoordinates) {
    if (!hasRecorded || !scope.hasSubscribers || !coordinates.isAttached) return
    val pos = coordinates.localToWindow(Offset.Zero)
    if (pos != windowOffset) {
      windowOffset = pos
      scope.invalidateConsumers()
    }
  }

  override fun onDetach() {
    scope.unregisterContributor(this)
    hasRecorded = false
    isRecording = false
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      renderNode?.discardDisplayList()
    }
    renderNode = null
  }

  override fun ContentDrawScope.draw() {
    if (
      Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
        !scope.hasSubscribers ||
        !drawContext.canvas.nativeCanvas.isHardwareAccelerated
    ) {
      hasRecorded = false
      drawContent()
      return
    }
    val w = size.width.toInt()
    val h = size.height.toInt()
    if (w <= 0 || h <= 0) {
      hasRecorded = false
      drawContent()
      return
    }
    if (isAttached) {
      val coords = requireLayoutCoordinates()
      if (coords.isAttached) {
        windowOffset = coords.localToWindow(Offset.Zero)
      }
    }
    val rn =
      renderNode
        ?: android.graphics.RenderNode("aether_backdrop_src").also {
          // Content may draw outside its box: an inset child is offset within it, and shadows spread.
          it.clipToBounds = false
          renderNode = it
        }
    rn.setPosition(0, 0, w, h)
    val recordingCanvas = rn.beginRecording(w, h)
    val prevCanvas = drawContext.canvas
    val prevSize = drawContext.size
    isRecording = true
    try {
      drawContext.canvas = Canvas(recordingCanvas)
      drawContext.size = size
      drawContent()
    } finally {
      drawContext.canvas = prevCanvas
      drawContext.size = prevSize
      rn.endRecording()
      isRecording = false
    }
    hasRecorded = true
    drawContext.canvas.nativeCanvas.drawRenderNode(rn)
  }
}

/**
 * Maps an animated (raw, author-space) background color onto a translucent surface at draw time.
 *
 * Background animations on a `surface_material` / `backdrop_blur` node run in the author's color
 * space; the paint node resolves each frame through [effective] (composited fallback, when no
 * real-time blur is drawn) or [blurred] (the tint over a real-time blur), so an animated surface
 * matches its resting color on both paths instead of painting the opaque fallback over the blur.
 */
@androidx.compose.runtime.Immutable
internal data class SurfaceTint(
  val material: SurfaceMaterial,
  val backdropBlur: Dp?,
  val colorScheme: ColorScheme,
) {
  fun effective(raw: Color): Color =
    resolveEffectiveSurfaceBgColor(raw, material, backdropBlur, colorScheme)

  fun blurred(raw: Color): Color =
    resolveBlurredSurfaceTintColor(raw, material, backdropBlur, colorScheme)

  companion object {
    /** A [SurfaceTint] when the node is a translucent surface, else null (colors paint as-is). */
    fun forSurface(
      material: SurfaceMaterial,
      backdropBlur: Dp?,
      colorScheme: ColorScheme,
    ): SurfaceTint? {
      val isSurface =
        (material != SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED &&
          material != SurfaceMaterial.SURFACE_MATERIAL_NONE) ||
          (backdropBlur != null && backdropBlur > 0.dp)
      return if (isSurface) SurfaceTint(material, backdropBlur, colorScheme) else null
    }
  }
}

/**
 * Resolves the effective Gaussian blur radius for [surfaceMaterial] and explicit [backdropBlur],
 * matching Web SSR (`atomic.rs`) and iOS (`SurfaceMaterialModifier`).
 */
internal fun resolveSurfaceMaterialBlurRadiusDp(
  surfaceMaterial: SurfaceMaterial,
  backdropBlur: Dp?,
): Dp? {
  if (backdropBlur != null && backdropBlur > 0.dp) return backdropBlur
  return when (surfaceMaterial) {
    SurfaceMaterial.SURFACE_MATERIAL_ULTRA_THIN -> 8.dp
    SurfaceMaterial.SURFACE_MATERIAL_THIN,
    SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS_CLEAR -> 12.dp
    SurfaceMaterial.SURFACE_MATERIAL_REGULAR -> 16.dp
    SurfaceMaterial.SURFACE_MATERIAL_CHROME,
    SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS -> 20.dp
    SurfaceMaterial.SURFACE_MATERIAL_THICK -> 24.dp
    else -> null
  }
}

internal fun resolveMaterialFallbackColor(
  surfaceMaterial: SurfaceMaterial,
  backdropBlur: Dp?,
  colorScheme: ColorScheme,
): Color? =
  when (surfaceMaterial) {
    SurfaceMaterial.SURFACE_MATERIAL_TONAL -> colorScheme.surfaceContainer
    SurfaceMaterial.SURFACE_MATERIAL_ULTRA_THIN,
    SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS_CLEAR -> colorScheme.surface.copy(alpha = 0.72f)
    SurfaceMaterial.SURFACE_MATERIAL_THIN -> colorScheme.surface.copy(alpha = 0.80f)
    SurfaceMaterial.SURFACE_MATERIAL_REGULAR,
    SurfaceMaterial.SURFACE_MATERIAL_CHROME,
    SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS -> colorScheme.surface.copy(alpha = 0.88f)
    SurfaceMaterial.SURFACE_MATERIAL_THICK -> colorScheme.surface.copy(alpha = 0.94f)
    else ->
      if (backdropBlur != null && backdropBlur > 0.dp) {
        colorScheme.surface.copy(alpha = 0.85f)
      } else {
        null
      }
  }

/**
 * Resolves the effective surface fill color when real-time `RenderNode` blur is unavailable (API <
 * 31, software canvas, or no background layer behind the node). When the author provides a
 * translucent [baseBgColor] alongside `backdrop_blur` or `surface_material`, composites
 * [baseBgColor] over the material fallback so frosted-glass contrast is preserved on both lean and
 * decorated paths.
 */
internal fun resolveEffectiveSurfaceBgColor(
  baseBgColor: Color?,
  surfaceMaterial: SurfaceMaterial,
  backdropBlur: Dp?,
  colorScheme: ColorScheme,
): Color {
  val fallback = resolveMaterialFallbackColor(surfaceMaterial, backdropBlur, colorScheme)
  return when {
    baseBgColor != null && baseBgColor != Color.Transparent ->
      if (baseBgColor.alpha < 1f && fallback != null) {
        baseBgColor.compositeOver(fallback)
      } else {
        baseBgColor
      }
    fallback != null -> fallback
    else -> Color.Transparent
  }
}

/**
 * Resolves the translucent tint drawn over a real-time blurred `RenderNode` backdrop on Android 12+
 * (API 31+), preserving the author's translucent [baseBgColor] alpha when `surface_material` is
 * unspecified.
 */
internal fun resolveBlurredSurfaceTintColor(
  baseBgColor: Color?,
  surfaceMaterial: SurfaceMaterial,
  backdropBlur: Dp?,
  colorScheme: ColorScheme,
): Color {
  val hasExplicitBg = baseBgColor != null && baseBgColor != Color.Transparent
  return when (surfaceMaterial) {
    SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED,
    SurfaceMaterial.SURFACE_MATERIAL_NONE -> if (hasExplicitBg) baseBgColor!! else Color.Transparent
    SurfaceMaterial.SURFACE_MATERIAL_TONAL ->
      if (hasExplicitBg) baseBgColor!! else colorScheme.surfaceContainer
    SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS,
    SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS_CLEAR ->
      if (hasExplicitBg) {
        baseBgColor!!.copy(alpha = (baseBgColor.alpha * 0.22f).coerceIn(0.12f, 0.78f))
      } else {
        colorScheme.surface.copy(
          alpha =
            if (surfaceMaterial == SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS_CLEAR) 0.38f
            else 0.52f
        )
      }
    SurfaceMaterial.SURFACE_MATERIAL_ULTRA_THIN ->
      if (hasExplicitBg) baseBgColor!!.copy(alpha = baseBgColor.alpha.coerceAtMost(0.45f))
      else colorScheme.surface.copy(alpha = 0.42f)
    SurfaceMaterial.SURFACE_MATERIAL_THIN ->
      if (hasExplicitBg) baseBgColor!!.copy(alpha = baseBgColor.alpha.coerceAtMost(0.55f))
      else colorScheme.surface.copy(alpha = 0.54f)
    SurfaceMaterial.SURFACE_MATERIAL_REGULAR,
    SurfaceMaterial.SURFACE_MATERIAL_CHROME ->
      if (hasExplicitBg) baseBgColor!!.copy(alpha = baseBgColor.alpha.coerceAtMost(0.68f))
      else colorScheme.surface.copy(alpha = 0.65f)
    SurfaceMaterial.SURFACE_MATERIAL_THICK ->
      if (hasExplicitBg) baseBgColor!!.copy(alpha = baseBgColor.alpha.coerceAtMost(0.78f))
      else colorScheme.surface.copy(alpha = 0.76f)
    else -> if (hasExplicitBg) baseBgColor!! else Color.Transparent
  }
}

/**
 * Draws a CSS-style `box-shadow` (`offsetX offsetY blur spread color`) behind the node.
 *
 * [color] carries the shadow's alpha (typed `BoxShadowInfo.color`), it is NOT multiplied by a
 * separate opacity. [spreadRadius] grows (or, when negative, shrinks) the shadow outline on every
 * side before it is blurred, matching web `format_box_shadows`.
 */
fun Modifier.aetherShadow(
  color: Color,
  blurRadius: Float,
  offsetX: Float,
  offsetY: Float,
  spreadRadius: Float,
  shape: androidx.compose.ui.graphics.Shape,
): Modifier {
  if (PerfFlags.mergedModifiers) {
    return this.then(
      ShadowElement(
        color = color,
        blurRadius = blurRadius,
        offsetX = offsetX,
        offsetY = offsetY,
        spreadRadius = spreadRadius,
        shape = shape,
      )
    )
  }
  return this.drawBehind {
    val paint =
      Paint().apply {
        this.color = color
        @Suppress("DEPRECATION", "DEPRECATION_ERROR")
        asFrameworkPaint()
          .setShadowLayer(
            blurRadius.dp.toPx(),
            offsetX.dp.toPx(),
            offsetY.dp.toPx(),
            color.toArgb(),
          )
      }
    val spreadPx = spreadRadius.dp.toPx()
    val spreadSize =
      androidx.compose.ui.geometry.Size(
        (size.width + 2f * spreadPx).coerceAtLeast(0f),
        (size.height + 2f * spreadPx).coerceAtLeast(0f),
      )
    drawIntoCanvas { canvas ->
      val outline = shape.createOutline(spreadSize, layoutDirection, this)
      canvas.save()
      clipOutBox(canvas, shape.createOutline(size, layoutDirection, this), Path())
      // `setShadowLayer` with radius 0 draws no shadow, only the shape: offset it by hand.
      if (blurRadius == 0f) canvas.translate(offsetX.dp.toPx(), offsetY.dp.toPx())
      canvas.translate(-spreadPx, -spreadPx)
      when (outline) {
        is Outline.Rectangle -> canvas.drawRect(outline.rect, paint)
        is Outline.Rounded -> {
          val path = Path().apply { addRoundRect(outline.roundRect) }
          canvas.drawPath(path, paint)
        }
        is Outline.Generic -> canvas.drawPath(outline.path, paint)
      }
      canvas.restore()
    }
  }
}

private data class ShadowElement(
  val color: Color,
  val blurRadius: Float,
  val offsetX: Float,
  val offsetY: Float,
  val spreadRadius: Float,
  val shape: Shape,
) : ModifierNodeElement<ShadowNode>() {
  override fun create(): ShadowNode =
    ShadowNode(color, blurRadius, offsetX, offsetY, spreadRadius, shape)

  override fun update(node: ShadowNode) {
    node.update(color, blurRadius, offsetX, offsetY, spreadRadius, shape)
  }
}

private class ShadowNode(
  var color: Color,
  var blurRadius: Float,
  var offsetX: Float,
  var offsetY: Float,
  var spreadRadius: Float,
  var shape: Shape,
) : Modifier.Node(), DrawModifierNode {
  private var cachedPaint: Paint? = null
  private var cachedDensity: Float = Float.NaN
  private var scratchPath: Path? = null
  private var clipScratch: Path? = null

  fun update(
    color: Color,
    blurRadius: Float,
    offsetX: Float,
    offsetY: Float,
    spreadRadius: Float,
    shape: Shape,
  ) {
    if (
      this.color != color ||
        this.blurRadius != blurRadius ||
        this.offsetX != offsetX ||
        this.offsetY != offsetY
    ) {
      cachedPaint = null
    }
    this.color = color
    this.blurRadius = blurRadius
    this.offsetX = offsetX
    this.offsetY = offsetY
    this.spreadRadius = spreadRadius
    this.shape = shape
    invalidateDraw()
  }

  override fun ContentDrawScope.draw() {
    val paint =
      if (cachedPaint != null && cachedDensity == density) {
        cachedPaint!!
      } else {
        Paint()
          .apply {
            this.color = this@ShadowNode.color
            @Suppress("DEPRECATION", "DEPRECATION_ERROR")
            asFrameworkPaint()
              .setShadowLayer(
                blurRadius.dp.toPx(),
                offsetX.dp.toPx(),
                offsetY.dp.toPx(),
                this@ShadowNode.color.toArgb(),
              )
          }
          .also {
            cachedPaint = it
            cachedDensity = density
          }
      }
    val spreadPx = spreadRadius.dp.toPx()
    val spreadSize =
      Size(
        (size.width + 2f * spreadPx).coerceAtLeast(0f),
        (size.height + 2f * spreadPx).coerceAtLeast(0f),
      )
    drawIntoCanvas { canvas ->
      val outline = shape.createOutline(spreadSize, layoutDirection, this)
      canvas.save()
      clipOutBox(
        canvas,
        shape.createOutline(size, layoutDirection, this),
        clipScratch ?: Path().also { clipScratch = it },
      )
      // `setShadowLayer` with radius 0 draws no shadow, only the shape: offset it by hand.
      if (blurRadius == 0f) canvas.translate(offsetX.dp.toPx(), offsetY.dp.toPx())
      canvas.translate(-spreadPx, -spreadPx)
      when (outline) {
        is Outline.Rectangle -> canvas.drawRect(outline.rect, paint)
        is Outline.Rounded -> {
          val rr = outline.roundRect
          if (rr.isSimple) {
            val cr = rr.topLeftCornerRadius
            canvas.drawRoundRect(rr.left, rr.top, rr.right, rr.bottom, cr.x, cr.y, paint)
          } else {
            val path =
              (scratchPath ?: Path().also { scratchPath = it }).apply {
                reset()
                addRoundRect(rr)
              }
            canvas.drawPath(path, paint)
          }
        }
        is Outline.Generic -> canvas.drawPath(outline.path, paint)
      }
      canvas.restore()
    }
    drawContent()
  }
}

/**
 * Clips the box's own [outline] out of [canvas], so an outer shadow draws only outside the box, as
 * CSS `box-shadow` does. The shadow paint fills the shadow's shape, which would otherwise show
 * through (and darken) a translucent background. [scratch] holds a rounded outline's path.
 */
private fun clipOutBox(canvas: Canvas, outline: Outline, scratch: Path) {
  when (outline) {
    is Outline.Rectangle -> canvas.clipRect(outline.rect, ClipOp.Difference)
    is Outline.Rounded -> {
      scratch.reset()
      scratch.addRoundRect(outline.roundRect)
      canvas.clipPath(scratch, ClipOp.Difference)
    }
    is Outline.Generic -> canvas.clipPath(outline.path, ClipOp.Difference)
  }
}

/** `BorderStyle` wire numbers (layout.proto): NONE=0, SOLID=1, DASHED=2, DOTTED=3. */
private const val BORDER_STYLE_DASHED = 2
private const val BORDER_STYLE_DOTTED = 3

/**
 * Stroke for a CSS `border-style` / `outline-style`: solid, `dashed` (3w on / 3w off, butt caps) or
 * `dotted` (round dots of diameter w spaced w apart: zero-length dashes with round caps, whose caps
 * extend w/2 on each side, on a 2w period).
 */
private fun cssStroke(widthPx: Float, styleCode: Int): Stroke =
  when (styleCode) {
    BORDER_STYLE_DASHED ->
      Stroke(
        width = widthPx,
        cap = StrokeCap.Butt,
        pathEffect = PathEffect.dashPathEffect(floatArrayOf(3f * widthPx, 3f * widthPx), 0f),
      )
    BORDER_STYLE_DOTTED ->
      Stroke(
        width = widthPx,
        cap = StrokeCap.Round,
        pathEffect = PathEffect.dashPathEffect(floatArrayOf(0.01f, 2f * widthPx), 0f),
      )
    else -> Stroke(width = widthPx)
  }

/**
 * [rr] with every corner radius changed by [delta] (never below zero; square corners stay square).
 */
private fun RoundRect.adjustRadii(rect: Rect, delta: Float): RoundRect {
  fun adj(r: CornerRadius) =
    if (r.x <= 0f && r.y <= 0f) CornerRadius.Zero
    else CornerRadius((r.x + delta).coerceAtLeast(0f), (r.y + delta).coerceAtLeast(0f))
  return RoundRect(
    rect,
    topLeft = adj(topLeftCornerRadius),
    topRight = adj(topRightCornerRadius),
    bottomRight = adj(bottomRightCornerRadius),
    bottomLeft = adj(bottomLeftCornerRadius),
  )
}

/**
 * CSS `border: {width} {style} {color}` on [shape] (web html.rs L2401-2413). SOLID (and the legacy
 * string border, code 1) keeps `Modifier.border`; DASHED / DOTTED stroke the same inner path (inset
 * by w/2, corner radii reduced by w/2 so the stroke follows the rounded box) with a dash
 * `PathEffect`.
 */
fun Modifier.aetherBorder(width: Dp, color: Color, styleCode: Int, shape: Shape): Modifier {
  if (styleCode != BORDER_STYLE_DASHED && styleCode != BORDER_STYLE_DOTTED) {
    return this.then(Modifier.border(width, color, shape))
  }
  return this.drawBehind {
    val sw = width.toPx()
    if (sw <= 0f || size.width <= 0f || size.height <= 0f) return@drawBehind
    val stroke = cssStroke(sw, styleCode)
    val half = sw / 2f
    val inner =
      Rect(
        Offset(half, half),
        Size((size.width - sw).coerceAtLeast(0f), (size.height - sw).coerceAtLeast(0f)),
      )
    when (val outline = shape.createOutline(size, layoutDirection, this)) {
      is Outline.Rectangle ->
        drawRect(color, topLeft = inner.topLeft, size = inner.size, style = stroke)
      is Outline.Rounded -> {
        val path = Path().apply { addRoundRect(outline.roundRect.adjustRadii(inner, -half)) }
        drawPath(path, color, style = stroke)
      }
      is Outline.Generic -> drawPath(outline.path, color, style = stroke)
    }
  }
}

/**
 * Per-side borders (`border-top`, `border-right`, `border-bottom`, `border-left`) from typed
 * `LayoutStyle.border_sides`.
 */
fun Modifier.aetherBorderSides(sides: TypedBorderSides): Modifier =
  this.drawWithContent {
    drawContent()
    sides.top?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(0f, sw / 2f),
          end = Offset(size.width, sw / 2f),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
    sides.effectiveRight(layoutDirection)?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(size.width - sw / 2f, 0f),
          end = Offset(size.width - sw / 2f, size.height),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
    sides.bottom?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(0f, size.height - sw / 2f),
          end = Offset(size.width, size.height - sw / 2f),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
    sides.effectiveLeft(layoutDirection)?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(sw / 2f, 0f),
          end = Offset(sw / 2f, size.height),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
  }

/**
 * CSS `outline: {width} {style} {color}` + `outline-offset` (web html.rs L2437-2450). Unlike a
 * border, an outline takes no layout space: it is stroked OUTSIDE the box, `offset` further out (a
 * negative offset pulls it inwards), follows the corner radius (grown by offset + w/2), and is
 * painted after the element's own content. Must be applied outside any clip on the node.
 */
fun Modifier.aetherOutline(outline: TypedOutline, shape: Shape): Modifier =
  this.drawWithContent {
    drawContent()
    val sw = outline.width.toPx()
    if (sw <= 0f) return@drawWithContent
    val expand = outline.offset.toPx() + sw / 2f
    val outer =
      Rect(
        Offset(-expand, -expand),
        Size(
          (size.width + 2f * expand).coerceAtLeast(0f),
          (size.height + 2f * expand).coerceAtLeast(0f),
        ),
      )
    if (outer.isEmpty) return@drawWithContent
    val stroke = cssStroke(sw, outline.styleCode)
    when (val o = shape.createOutline(size, layoutDirection, this)) {
      is Outline.Rectangle ->
        drawRect(outline.color, topLeft = outer.topLeft, size = outer.size, style = stroke)
      is Outline.Rounded -> {
        val path = Path().apply { addRoundRect(o.roundRect.adjustRadii(outer, expand)) }
        drawPath(path, outline.color, style = stroke)
      }
      is Outline.Generic ->
        // Arbitrary shapes cannot be offset exactly; stroke the shape's own path centred on its
        // edge.
        drawPath(o.path, outline.color, style = stroke)
    }
  }

internal class PaintCache {
  private var shadowPaints: Array<Paint>? = null
  private var shadowDensity: Float = Float.NaN
  var scratchPath: Path? = null
    private set

  private var blurRenderNode: android.graphics.RenderNode? = null
  private var lastBlurRadiusPx: Float = Float.NaN
  private var ancestorContributors: ArrayList<BackdropContributorNode>? = null
  private var sourceContributors: ArrayList<BackdropContributorNode>? = null
  private var surfaceContributors: ArrayList<BackdropContributorNode>? = null

  fun invalidateShadows() {
    shadowPaints = null
  }

  fun obtainPath(): Path = scratchPath ?: Path().also { scratchPath = it }

  private var clipPath: Path? = null

  /** A path for [clipOutBox], apart from [obtainPath]'s, which the shadows draw with. */
  fun obtainClipPath(): Path = clipPath ?: Path().also { clipPath = it }

  @androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
  fun obtainBlurRenderNode(blurRadiusPx: Float): android.graphics.RenderNode {
    val node =
      blurRenderNode
        ?: android.graphics.RenderNode("aether_backdrop_blur").also { blurRenderNode = it }
    if (lastBlurRadiusPx != blurRadiusPx) {
      lastBlurRadiusPx = blurRadiusPx
      node.setRenderEffect(
        android.graphics.RenderEffect.createBlurEffect(
          blurRadiusPx,
          blurRadiusPx,
          android.graphics.Shader.TileMode.CLAMP,
        )
      )
    }
    return node
  }

  fun discardBlurRenderNode() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      blurRenderNode?.discardDisplayList()
    }
    blurRenderNode = null
    lastBlurRadiusPx = Float.NaN
  }

  fun obtainAncestorContributors(): ArrayList<BackdropContributorNode> =
    (ancestorContributors
        ?: ArrayList<BackdropContributorNode>(4).also { ancestorContributors = it })
      .apply { clear() }

  fun obtainSourceContributors(): ArrayList<BackdropContributorNode> =
    (sourceContributors ?: ArrayList<BackdropContributorNode>(4).also { sourceContributors = it })
      .apply { clear() }

  fun obtainSurfaceContributors(): ArrayList<BackdropContributorNode> =
    (surfaceContributors
        ?: ArrayList<BackdropContributorNode>(2).also { surfaceContributors = it })
      .apply { clear() }

  /** Reused by `drawInsetShadows`; allocated on the first inset shadow. */
  var insetClip: android.graphics.Path? = null
  var insetFrame: android.graphics.Path? = null
  var insetPaint: android.graphics.Paint? = null
  var insetRect: android.graphics.RectF? = null

  fun obtainShadowPaints(shadows: List<TypedBoxShadow>, density: Float): Array<Paint> {
    val existing = shadowPaints
    if (existing != null && existing.size == shadows.size && shadowDensity == density) {
      return existing
    }
    val built =
      Array(shadows.size) { idx ->
        val s = shadows[idx]
        Paint().apply {
          this.color = s.color
          @Suppress("DEPRECATION", "DEPRECATION_ERROR")
          asFrameworkPaint()
            .setShadowLayer(
              s.blurRadius.value * density,
              s.offsetX.value * density,
              s.offsetY.value * density,
              s.color.toArgb(),
            )
        }
      }
    shadowPaints = built
    shadowDensity = density
    return built
  }
}

@androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
private fun DrawScope.drawRealTimeBackdropBlur(
  boxSize: Size,
  boxOutline: Outline?,
  blurRadiusPx: Float,
  backdropScope: BackdropBlurScope,
  ownerNode: Modifier.Node,
  borderBoxOriginOffset: Offset,
  cache: PaintCache,
): Boolean {
  val w = boxSize.width.toInt()
  val h = boxSize.height.toInt()
  if (w <= 0 || h <= 0 || blurRadiusPx <= 0f || !ownerNode.isAttached) return false
  val ancestors = cache.obtainAncestorContributors()
  ownerNode.traverseAncestors(BackdropTraverseKey) { ancestor ->
    if (ancestor is BackdropContributorNode) {
      ancestors.add(ancestor)
    }
    true
  }
  if (ancestors.isEmpty()) return false
  val contributors = backdropScope.contributors
  if (contributors.isEmpty()) return false

  val surfaces = cache.obtainSurfaceContributors()
  backdropScope.collectSurfaceContributors(surfaces)
  var skippedSurface = false
  val sources = cache.obtainSourceContributors()
  for (aIdx in ancestors.lastIndex downTo 0) {
    val anc = ancestors[aIdx]
    if (anc.childIndex <= 0) continue
    val sliceStart = sources.size
    for (cIdx in 0 until contributors.size) {
      val c = contributors[cIdx]
      if (
        c.parentHandle == anc.parentHandle &&
          c.childIndex < anc.childIndex &&
          c.hasRecorded &&
          !c.isRecording &&
          c.renderNode != null &&
          !sources.contains(c)
      ) {
        if (surfaces.contains(c)) skippedSurface = true else sources.add(c)
      }
    }
    for (i in sliceStart + 1 until sources.size) {
      val cur = sources[i]
      var j = i - 1
      while (j >= sliceStart && sources[j].childIndex > cur.childIndex) {
        sources[j + 1] = sources[j]
        j--
      }
      sources[j + 1] = cur
    }
  }
  // Over a surface alone there is nothing to blur, but the translucent tint still applies.
  if (sources.isEmpty()) return skippedSurface

  val coords = ownerNode.requireLayoutCoordinates()
  if (!coords.isAttached) return false
  val myWindowOffset = coords.localToWindow(borderBoxOriginOffset)
  val blurNode = cache.obtainBlurRenderNode(blurRadiusPx)
  blurNode.setPosition(0, 0, w, h)
  val recordingCanvas = blurNode.beginRecording(w, h)
  try {
    for (i in 0 until sources.size) {
      val src = sources[i]
      val srcRn = src.renderNode ?: continue
      val dx = src.windowOffset.x - myWindowOffset.x
      val dy = src.windowOffset.y - myWindowOffset.y
      recordingCanvas.save()
      recordingCanvas.translate(dx, dy)
      recordingCanvas.drawRenderNode(srcRn)
      recordingCanvas.restore()
    }
  } finally {
    blurNode.endRecording()
  }

  drawIntoCanvas { canvas ->
    canvas.save()
    when (boxOutline) {
      null -> canvas.clipRect(0f, 0f, boxSize.width, boxSize.height)
      is Outline.Rectangle -> canvas.clipRect(boxOutline.rect)
      is Outline.Rounded -> {
        val path =
          cache.obtainPath().apply {
            reset()
            addRoundRect(boxOutline.roundRect)
          }
        canvas.clipPath(path)
      }
      is Outline.Generic -> canvas.clipPath(boxOutline.path)
    }
    canvas.nativeCanvas.drawRenderNode(blurNode)
    canvas.restore()
  }
  return true
}

private fun DrawScope.drawAetherBeforeContent(
  boxSize: Size,
  boxOutline: Outline?,
  shadows: List<TypedBoxShadow>,
  backgroundColor: Color,
  animatedBgColorState: State<Color>?,
  backgroundGradient: GradientBrush?,
  shape: Shape,
  cache: PaintCache,
  backdropBlurRadiusDp: Dp? = null,
  blurredTintColor: Color = Color.Transparent,
  backdropScope: BackdropBlurScope? = null,
  ownerNode: Modifier.Node? = null,
  borderBoxOriginOffset: Offset = Offset.Zero,
  surfaceTint: SurfaceTint? = null,
) {
  if (shadows.isNotEmpty()) {
    val paints = cache.obtainShadowPaints(shadows, density)
    val box = boxOutline ?: shape.createOutline(boxSize, layoutDirection, this)
    drawIntoCanvas { canvas ->
      canvas.save()
      clipOutBox(canvas, box, cache.obtainClipPath())
      for (i in shadows.indices) {
        val shadow = shadows[i]
        if (shadow.inset) continue
        val paint = paints[i]
        val spreadPx = shadow.spreadRadius.toPx()
        val spreadSize =
          Size(
            (boxSize.width + 2f * spreadPx).coerceAtLeast(0f),
            (boxSize.height + 2f * spreadPx).coerceAtLeast(0f),
          )
        val outline =
          if (spreadPx == 0f && boxOutline != null) boxOutline
          else shape.createOutline(spreadSize, layoutDirection, this)
        canvas.save()
        // `setShadowLayer` with radius 0 draws no shadow, only the shape: offset it by hand.
        if (shadow.blurRadius.value == 0f) {
          canvas.translate(shadow.offsetX.toPx(), shadow.offsetY.toPx())
        }
        if (spreadPx != 0f) canvas.translate(-spreadPx, -spreadPx)
        when (outline) {
          is Outline.Rectangle -> canvas.drawRect(outline.rect, paint)
          is Outline.Rounded -> {
            val rr = outline.roundRect
            if (rr.isSimple) {
              val cr = rr.topLeftCornerRadius
              canvas.drawRoundRect(rr.left, rr.top, rr.right, rr.bottom, cr.x, cr.y, paint)
            } else {
              val path =
                cache.obtainPath().apply {
                  reset()
                  addRoundRect(rr)
                }
              canvas.drawPath(path, paint)
            }
          }
          is Outline.Generic -> canvas.drawPath(outline.path, paint)
        }
        canvas.restore()
      }
      canvas.restore()
    }
  }

  val blurDp = backdropBlurRadiusDp
  val drewRealBlur =
    if (
      blurDp != null &&
        blurDp > 0.dp &&
        backdropScope != null &&
        ownerNode != null &&
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
        drawContext.canvas.nativeCanvas.isHardwareAccelerated
    ) {
      drawRealTimeBackdropBlur(
        boxSize = boxSize,
        boxOutline = boxOutline,
        blurRadiusPx = blurDp.toPx(),
        backdropScope = backdropScope,
        ownerNode = ownerNode,
        borderBoxOriginOffset = borderBoxOriginOffset,
        cache = cache,
      )
    } else {
      false
    }

  val animatedBg = animatedBgColorState?.value
  val bg =
    when {
      animatedBg != null && surfaceTint != null ->
        if (drewRealBlur) surfaceTint.blurred(animatedBg) else surfaceTint.effective(animatedBg)
      animatedBg != null -> animatedBg
      drewRealBlur -> blurredTintColor
      else -> backgroundColor
    }
  if (bg != Color.Transparent || backgroundGradient != null) {
    when (boxOutline) {
      null,
      is Outline.Rectangle -> {
        if (bg != Color.Transparent) {
          drawRect(color = bg, size = boxSize)
        }
        if (backgroundGradient != null) {
          drawRect(brush = backgroundGradient, size = boxSize)
        }
      }
      is Outline.Rounded -> {
        val rr = boxOutline.roundRect
        if (rr.isSimple) {
          val cr = rr.topLeftCornerRadius
          val topLeft = Offset(rr.left, rr.top)
          val rrSize = Size(rr.width, rr.height)
          if (bg != Color.Transparent) {
            drawRoundRect(color = bg, topLeft = topLeft, size = rrSize, cornerRadius = cr)
          }
          if (backgroundGradient != null) {
            drawRoundRect(
              brush = backgroundGradient,
              topLeft = topLeft,
              size = rrSize,
              cornerRadius = cr,
            )
          }
        } else {
          val path =
            cache.obtainPath().apply {
              reset()
              addRoundRect(rr)
            }
          if (bg != Color.Transparent) {
            drawPath(path, color = bg)
          }
          if (backgroundGradient != null) {
            drawPath(path, brush = backgroundGradient)
          }
        }
      }
      is Outline.Generic -> {
        if (bg != Color.Transparent) {
          drawPath(boxOutline.path, color = bg)
        }
        if (backgroundGradient != null) {
          drawPath(boxOutline.path, brush = backgroundGradient)
        }
      }
    }
  }
  if (shadows.isNotEmpty() && shadows.any { it.inset }) {
    drawInsetShadows(
      boxSize,
      boxOutline ?: shape.createOutline(boxSize, layoutDirection, this),
      shadows,
      cache,
    )
  }
}

/**
 * CSS inset box shadows, above the background and below the content and border: inside the box,
 * everything outside the "hole" (the box offset by the shadow offset and shrunk by its spread) is
 * shadow colour, its edge blurred. Each layer is the shadow of an even-odd frame path drawn far off
 * to the side, so only the blurred shadow lands inside the clipped box.
 */
private fun DrawScope.drawInsetShadows(
  boxSize: Size,
  box: Outline,
  shadows: List<TypedBoxShadow>,
  cache: PaintCache,
) {
  val w = boxSize.width
  val h = boxSize.height
  if (w <= 0f || h <= 0f) return
  // Per-corner radii (x), clockwise from top-left.
  var rtl = 0f
  var rtr = 0f
  var rbr = 0f
  var rbl = 0f
  if (box is Outline.Rounded) {
    rtl = box.roundRect.topLeftCornerRadius.x
    rtr = box.roundRect.topRightCornerRadius.x
    rbr = box.roundRect.bottomRightCornerRadius.x
    rbl = box.roundRect.bottomLeftCornerRadius.x
  }
  val rect = cache.insetRect ?: android.graphics.RectF().also { cache.insetRect = it }
  val clip = cache.insetClip ?: android.graphics.Path().also { cache.insetClip = it }
  val frame = cache.insetFrame ?: android.graphics.Path().also { cache.insetFrame = it }
  val paint =
    cache.insetPaint
      ?: android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).also {
        cache.insetPaint = it
      }
  clip.reset()
  when (box) {
    is Outline.Rectangle -> clip.addRect(0f, 0f, w, h, android.graphics.Path.Direction.CW)
    is Outline.Rounded -> {
      rect.set(0f, 0f, w, h)
      clip.addRoundRect(
        rect,
        floatArrayOf(rtl, rtl, rtr, rtr, rbr, rbr, rbl, rbl),
        android.graphics.Path.Direction.CW,
      )
    }
    is Outline.Generic -> clip.addPath(box.path.asAndroidPath())
  }
  drawIntoCanvas { canvas ->
    val nc = canvas.nativeCanvas
    for (s in shadows) {
      if (!s.inset || s.color.alpha == 0f) continue
      val ox = s.offsetX.toPx()
      val oy = s.offsetY.toPx()
      val blur = s.blurRadius.toPx()
      val spread = s.spreadRadius.toPx()
      // Far enough out that the blur of the frame's outer edge never reaches the box.
      val e = 3f * blur + kotlin.math.abs(ox) + kotlin.math.abs(oy) + kotlin.math.abs(spread) + 2f
      frame.reset()
      frame.fillType = android.graphics.Path.FillType.EVEN_ODD
      frame.addRect(-e, -e, w + e, h + e, android.graphics.Path.Direction.CW)
      val hw = w - 2f * spread
      val hh = h - 2f * spread
      if (hw > 0f && hh > 0f) {
        val maxR = kotlin.math.min(hw, hh) / 2f
        val a = (rtl - spread).coerceIn(0f, maxR)
        val b = (rtr - spread).coerceIn(0f, maxR)
        val c = (rbr - spread).coerceIn(0f, maxR)
        val d = (rbl - spread).coerceIn(0f, maxR)
        rect.set(spread + ox, spread + oy, spread + ox + hw, spread + oy + hh)
        frame.addRoundRect(
          rect,
          floatArrayOf(a, a, b, b, c, c, d, d),
          android.graphics.Path.Direction.CW,
        )
      }
      val argb = s.color.toArgb()
      paint.color = argb
      nc.save()
      nc.clipPath(clip)
      if (blur > 0f) {
        // Drawn far to the right; its shadow, cast back by the same distance, lands in the box.
        val away = (w + 2f * e) * 4f + 1000f
        paint.setShadowLayer(blur, -away, 0f, argb)
        nc.translate(away, 0f)
      } else {
        paint.clearShadowLayer()
      }
      nc.drawPath(frame, paint)
      nc.restore()
    }
  }
}

private fun DrawScope.drawAetherAfterContent(
  boxSize: Size,
  boxOutline: Outline?,
  border: TypedBorderInfo?,
  borderSides: TypedBorderSides?,
  outline: TypedOutline?,
  cache: PaintCache,
) {
  if (border != null) {
    val sw = border.width.toPx()
    if (sw > 0f && boxSize.width > 0f && boxSize.height > 0f) {
      val stroke = cssStroke(sw, border.styleCode)
      val half = sw / 2f
      val inner =
        Rect(
          Offset(half, half),
          Size((boxSize.width - sw).coerceAtLeast(0f), (boxSize.height - sw).coerceAtLeast(0f)),
        )
      when (boxOutline) {
        null,
        is Outline.Rectangle ->
          drawRect(border.color, topLeft = inner.topLeft, size = inner.size, style = stroke)
        is Outline.Rounded -> {
          val adjRr = boxOutline.roundRect.adjustRadii(inner, -half)
          if (adjRr.isSimple) {
            drawRoundRect(
              color = border.color,
              topLeft = inner.topLeft,
              size = inner.size,
              cornerRadius = adjRr.topLeftCornerRadius,
              style = stroke,
            )
          } else {
            val path =
              cache.obtainPath().apply {
                reset()
                addRoundRect(adjRr)
              }
            drawPath(path, border.color, style = stroke)
          }
        }
        is Outline.Generic -> drawPath(boxOutline.path, border.color, style = stroke)
      }
    }
  }

  if (borderSides != null) {
    borderSides.top?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(0f, sw / 2f),
          end = Offset(boxSize.width, sw / 2f),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
    borderSides.effectiveRight(layoutDirection)?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(boxSize.width - sw / 2f, 0f),
          end = Offset(boxSize.width - sw / 2f, boxSize.height),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
    borderSides.bottom?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(0f, boxSize.height - sw / 2f),
          end = Offset(boxSize.width, boxSize.height - sw / 2f),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
    borderSides.effectiveLeft(layoutDirection)?.let { s ->
      val sw = s.width.toPx()
      if (sw > 0f) {
        val stroke = cssStroke(sw, s.styleCode)
        drawLine(
          color = s.color,
          start = Offset(sw / 2f, 0f),
          end = Offset(sw / 2f, boxSize.height),
          strokeWidth = sw,
          pathEffect = stroke.pathEffect,
        )
      }
    }
  }

  if (outline != null) {
    val sw = outline.width.toPx()
    if (sw > 0f) {
      val expand = outline.offset.toPx() + sw / 2f
      val outer =
        Rect(
          Offset(-expand, -expand),
          Size(
            (boxSize.width + 2f * expand).coerceAtLeast(0f),
            (boxSize.height + 2f * expand).coerceAtLeast(0f),
          ),
        )
      if (!outer.isEmpty) {
        val stroke = cssStroke(sw, outline.styleCode)
        when (boxOutline) {
          null,
          is Outline.Rectangle ->
            drawRect(outline.color, topLeft = outer.topLeft, size = outer.size, style = stroke)
          is Outline.Rounded -> {
            val adjRr = boxOutline.roundRect.adjustRadii(outer, expand)
            if (adjRr.isSimple) {
              drawRoundRect(
                color = outline.color,
                topLeft = outer.topLeft,
                size = outer.size,
                cornerRadius = adjRr.topLeftCornerRadius,
                style = stroke,
              )
            } else {
              val path =
                cache.obtainPath().apply {
                  reset()
                  addRoundRect(adjRr)
                }
              drawPath(path, outline.color, style = stroke)
            }
          }
          is Outline.Generic -> drawPath(boxOutline.path, outline.color, style = stroke)
        }
      }
    }
  }
}

/**
 * Combined `DrawModifierNode` for `shadows`, `outline`, `backgroundColor`, `animatedBgColorState`,
 * `backgroundGradient`, `border`, and `borderSides` on [shape]. Computes [shape]'s `Outline` once
 * per draw pass and caches shadow `Paint`s and a reusable `Path`.
 */
internal data class PaintElement(
  val shadows: List<TypedBoxShadow> = emptyList(),
  val outline: TypedOutline? = null,
  val backgroundColor: Color = Color.Transparent,
  val animatedBgColorState: State<Color>? = null,
  val backgroundGradient: GradientBrush? = null,
  val border: TypedBorderInfo? = null,
  val borderSides: TypedBorderSides? = null,
  val shape: Shape = RectangleShape,
  val backdropBlurRadiusDp: Dp? = null,
  val blurredTintColor: Color = Color.Transparent,
  val backdropScope: BackdropBlurScope? = null,
  val surfaceTint: SurfaceTint? = null,
) : ModifierNodeElement<PaintNode>() {
  override fun create(): PaintNode =
    PaintNode(
      shadows = shadows,
      outline = outline,
      backgroundColor = backgroundColor,
      animatedBgColorState = animatedBgColorState,
      backgroundGradient = backgroundGradient,
      border = border,
      borderSides = borderSides,
      shape = shape,
      backdropBlurRadiusDp = backdropBlurRadiusDp,
      blurredTintColor = blurredTintColor,
      backdropScope = backdropScope,
      surfaceTint = surfaceTint,
    )

  override fun update(node: PaintNode) {
    node.update(
      shadows = shadows,
      outline = outline,
      backgroundColor = backgroundColor,
      animatedBgColorState = animatedBgColorState,
      backgroundGradient = backgroundGradient,
      border = border,
      borderSides = borderSides,
      shape = shape,
      backdropBlurRadiusDp = backdropBlurRadiusDp,
      blurredTintColor = blurredTintColor,
      backdropScope = backdropScope,
      surfaceTint = surfaceTint,
    )
  }
}

internal class PaintNode(
  var shadows: List<TypedBoxShadow>,
  var outline: TypedOutline?,
  var backgroundColor: Color,
  var animatedBgColorState: State<Color>?,
  var backgroundGradient: GradientBrush?,
  var border: TypedBorderInfo?,
  var borderSides: TypedBorderSides?,
  var shape: Shape,
  var backdropBlurRadiusDp: Dp?,
  var blurredTintColor: Color,
  var backdropScope: BackdropBlurScope?,
  var surfaceTint: SurfaceTint?,
) : Modifier.Node(), DrawModifierNode, GlobalPositionAwareModifierNode {
  private val cache = PaintCache()

  private var hasBlurWindowPos = false
  private var lastBlurWindowPos = Offset.Zero

  /**
   * A placement-only move (offset animation, sliding sheet, drag) does not redraw this node, yet
   * its real-time blur baked in the sources' offsets: re-record it when the surface moves.
   */
  override fun onGloballyPositioned(coordinates: LayoutCoordinates) {
    val blur = backdropBlurRadiusDp
    if (blur == null || blur <= 0.dp || !coordinates.isAttached) {
      hasBlurWindowPos = false
      return
    }
    val pos = coordinates.localToWindow(Offset.Zero)
    if (!hasBlurWindowPos || pos != lastBlurWindowPos) {
      val moved = hasBlurWindowPos
      hasBlurWindowPos = true
      lastBlurWindowPos = pos
      if (moved) invalidateDraw()
    }
  }

  private fun syncBackdropSubscription() {
    val active = backdropBlurRadiusDp != null && backdropBlurRadiusDp!! > 0.dp
    if (isAttached && active) {
      backdropScope?.registerConsumer(this)
    } else {
      backdropScope?.unregisterConsumer(this)
    }
  }

  override fun onAttach() {
    syncBackdropSubscription()
  }

  override fun onDetach() {
    backdropScope?.unregisterConsumer(this)
    cache.discardBlurRenderNode()
  }

  fun update(
    shadows: List<TypedBoxShadow>,
    outline: TypedOutline?,
    backgroundColor: Color,
    animatedBgColorState: State<Color>?,
    backgroundGradient: GradientBrush?,
    border: TypedBorderInfo?,
    borderSides: TypedBorderSides?,
    shape: Shape,
    backdropBlurRadiusDp: Dp?,
    blurredTintColor: Color,
    backdropScope: BackdropBlurScope?,
    surfaceTint: SurfaceTint?,
  ) {
    if (this.shadows != shadows) {
      cache.invalidateShadows()
    }
    if (this.backdropScope !== backdropScope) {
      this.backdropScope?.unregisterConsumer(this)
    }
    this.shadows = shadows
    this.outline = outline
    this.backgroundColor = backgroundColor
    this.animatedBgColorState = animatedBgColorState
    this.backgroundGradient = backgroundGradient
    this.border = border
    this.borderSides = borderSides
    this.shape = shape
    this.backdropBlurRadiusDp = backdropBlurRadiusDp
    this.blurredTintColor = blurredTintColor
    this.backdropScope = backdropScope
    this.surfaceTint = surfaceTint
    syncBackdropSubscription()
    invalidateDraw()
  }

  override fun ContentDrawScope.draw() {
    val boxOutline =
      if (shape === RectangleShape) null else shape.createOutline(size, layoutDirection, this)
    drawAetherBeforeContent(
      boxSize = size,
      boxOutline = boxOutline,
      shadows = shadows,
      backgroundColor = backgroundColor,
      animatedBgColorState = animatedBgColorState,
      backgroundGradient = backgroundGradient,
      shape = shape,
      cache = cache,
      backdropBlurRadiusDp = backdropBlurRadiusDp,
      blurredTintColor = blurredTintColor,
      backdropScope = backdropScope,
      surfaceTint = surfaceTint,
      ownerNode = this@PaintNode,
    )
    drawContent()
    drawAetherAfterContent(
      boxSize = size,
      boxOutline = boxOutline,
      border = border,
      borderSides = borderSides,
      outline = outline,
      cache = cache,
    )
  }
}

/**
 * Fused box-model + paint `Modifier.Node` implementing both [LayoutModifierNode] and
 * [DrawModifierNode]. Handles `margin`, `width`/`height`, `min`/`max`, `padding`, `shadows`,
 * `outline`, `backgroundColor`, `backgroundGradient`, `border`, and `borderSides` in a single
 * `Modifier.Node` and a single `LayoutModifierNodeCoordinator`.
 */
internal data class BoxStyleElement(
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
  val shadows: List<TypedBoxShadow> = emptyList(),
  val outline: TypedOutline? = null,
  val backgroundColor: Color = Color.Transparent,
  val animatedBgColorState: State<Color>? = null,
  val backgroundGradient: GradientBrush? = null,
  val border: TypedBorderInfo? = null,
  val borderSides: TypedBorderSides? = null,
  val shape: Shape = RectangleShape,
  val backdropBlurRadiusDp: Dp? = null,
  val blurredTintColor: Color = Color.Transparent,
  val backdropScope: BackdropBlurScope? = null,
  val surfaceTint: SurfaceTint? = null,
) : ModifierNodeElement<BoxStyleNode>() {
  override fun create(): BoxStyleNode =
    BoxStyleNode(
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
      shadows = shadows,
      outline = outline,
      backgroundColor = backgroundColor,
      animatedBgColorState = animatedBgColorState,
      backgroundGradient = backgroundGradient,
      border = border,
      borderSides = borderSides,
      shape = shape,
      backdropBlurRadiusDp = backdropBlurRadiusDp,
      blurredTintColor = blurredTintColor,
      backdropScope = backdropScope,
      surfaceTint = surfaceTint,
    )

  override fun update(node: BoxStyleNode) {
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
      shadows = shadows,
      outline = outline,
      backgroundColor = backgroundColor,
      animatedBgColorState = animatedBgColorState,
      backgroundGradient = backgroundGradient,
      border = border,
      borderSides = borderSides,
      shape = shape,
      backdropBlurRadiusDp = backdropBlurRadiusDp,
      blurredTintColor = blurredTintColor,
      backdropScope = backdropScope,
      surfaceTint = surfaceTint,
    )
  }
}

internal class BoxStyleNode(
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
  var shadows: List<TypedBoxShadow>,
  var outline: TypedOutline?,
  var backgroundColor: Color,
  var animatedBgColorState: State<Color>?,
  var backgroundGradient: GradientBrush?,
  var border: TypedBorderInfo?,
  var borderSides: TypedBorderSides?,
  var shape: Shape,
  var backdropBlurRadiusDp: Dp?,
  var blurredTintColor: Color,
  var backdropScope: BackdropBlurScope?,
  var surfaceTint: SurfaceTint?,
) : Modifier.Node(), LayoutModifierNode, DrawModifierNode, GlobalPositionAwareModifierNode {
  private val cache = PaintCache()
  private var lastPaddingLeftPx: Int = 0
  private var lastPaddingTopPx: Int = 0
  private var lastBorderBoxW: Int = -1
  private var lastBorderBoxH: Int = -1

  private var hasBlurWindowPos = false
  private var lastBlurWindowPos = Offset.Zero

  /**
   * A placement-only move (offset animation, sliding sheet, drag) does not redraw this node, yet
   * its real-time blur baked in the sources' offsets: re-record it when the surface moves.
   */
  override fun onGloballyPositioned(coordinates: LayoutCoordinates) {
    val blur = backdropBlurRadiusDp
    if (blur == null || blur <= 0.dp || !coordinates.isAttached) {
      hasBlurWindowPos = false
      return
    }
    val pos = coordinates.localToWindow(Offset.Zero)
    if (!hasBlurWindowPos || pos != lastBlurWindowPos) {
      val moved = hasBlurWindowPos
      hasBlurWindowPos = true
      lastBlurWindowPos = pos
      if (moved) invalidateDraw()
    }
  }

  private fun syncBackdropSubscription() {
    val active = backdropBlurRadiusDp != null && backdropBlurRadiusDp!! > 0.dp
    if (isAttached && active) {
      backdropScope?.registerConsumer(this)
    } else {
      backdropScope?.unregisterConsumer(this)
    }
  }

  override fun onAttach() {
    syncBackdropSubscription()
  }

  override fun onDetach() {
    backdropScope?.unregisterConsumer(this)
    cache.discardBlurRenderNode()
  }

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
    shadows: List<TypedBoxShadow>,
    outline: TypedOutline?,
    backgroundColor: Color,
    animatedBgColorState: State<Color>?,
    backgroundGradient: GradientBrush?,
    border: TypedBorderInfo?,
    borderSides: TypedBorderSides?,
    shape: Shape,
    backdropBlurRadiusDp: Dp?,
    blurredTintColor: Color,
    backdropScope: BackdropBlurScope?,
    surfaceTint: SurfaceTint?,
  ) {
    val layoutChanged =
      this.margin != margin ||
        this.isFullWidth != isFullWidth ||
        this.widthDp != widthDp ||
        this.widthFraction != widthFraction ||
        this.heightDp != heightDp ||
        this.heightFraction != heightFraction ||
        this.minWidthDp != minWidthDp ||
        this.maxWidthDp != maxWidthDp ||
        this.minHeightDp != minHeightDp ||
        this.maxHeightDp != maxHeightDp ||
        this.minWidthFraction != minWidthFraction ||
        this.maxWidthFraction != maxWidthFraction ||
        this.minHeightFraction != minHeightFraction ||
        this.maxHeightFraction != maxHeightFraction ||
        this.offsetX != offsetX ||
        this.offsetY != offsetY ||
        this.padding != padding ||
        this.containingBlock !== containingBlock
    if (this.shadows != shadows) {
      cache.invalidateShadows()
    }
    if (this.backdropScope !== backdropScope) {
      this.backdropScope?.unregisterConsumer(this)
    }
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
    this.shadows = shadows
    this.outline = outline
    this.backgroundColor = backgroundColor
    this.animatedBgColorState = animatedBgColorState
    this.backgroundGradient = backgroundGradient
    this.border = border
    this.borderSides = borderSides
    this.shape = shape
    this.backdropBlurRadiusDp = backdropBlurRadiusDp
    this.blurredTintColor = blurredTintColor
    this.backdropScope = backdropScope
    this.surfaceTint = surfaceTint
    syncBackdropSubscription()
    if (layoutChanged) invalidateMeasurement()
    invalidateDraw()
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
    val offXPx = if (offsetX != 0.dp) offsetX.roundToPx() else 0
    val offYPx = if (offsetY != 0.dp) offsetY.roundToPx() else 0
    lastPaddingLeftPx = pLeft
    lastPaddingTopPx = pTop
    lastBorderBoxW = borderBoxW
    lastBorderBoxH = borderBoxH
    val outerW = constraints.constrainWidth(borderBoxW + mH)
    val outerH = constraints.constrainHeight(borderBoxH + mV)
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

  override fun ContentDrawScope.draw() {
    val hasBorderBoxOffset =
      lastBorderBoxW >= 0 &&
        (lastPaddingLeftPx != 0 ||
          lastPaddingTopPx != 0 ||
          lastBorderBoxW != size.width.toInt() ||
          lastBorderBoxH != size.height.toInt())
    if (!hasBorderBoxOffset) {
      val boxOutline =
        if (shape === RectangleShape) null else shape.createOutline(size, layoutDirection, this)
      drawAetherBeforeContent(
        boxSize = size,
        boxOutline = boxOutline,
        shadows = shadows,
        backgroundColor = backgroundColor,
        animatedBgColorState = animatedBgColorState,
        backgroundGradient = backgroundGradient,
        shape = shape,
        cache = cache,
        backdropBlurRadiusDp = backdropBlurRadiusDp,
        blurredTintColor = blurredTintColor,
        backdropScope = backdropScope,
        surfaceTint = surfaceTint,
        ownerNode = this@BoxStyleNode,
      )
      drawContent()
      drawAetherAfterContent(
        boxSize = size,
        boxOutline = boxOutline,
        border = border,
        borderSides = borderSides,
        outline = outline,
        cache = cache,
      )
    } else {
      val pLeftF = lastPaddingLeftPx.toFloat()
      val pTopF = lastPaddingTopPx.toFloat()
      val boxSize = Size(lastBorderBoxW.toFloat(), lastBorderBoxH.toFloat())
      val boxOutline =
        if (shape === RectangleShape) null else shape.createOutline(boxSize, layoutDirection, this)
      drawContext.transform.translate(-pLeftF, -pTopF)
      drawAetherBeforeContent(
        boxSize = boxSize,
        boxOutline = boxOutline,
        shadows = shadows,
        backgroundColor = backgroundColor,
        animatedBgColorState = animatedBgColorState,
        backgroundGradient = backgroundGradient,
        shape = shape,
        cache = cache,
        backdropBlurRadiusDp = backdropBlurRadiusDp,
        blurredTintColor = blurredTintColor,
        backdropScope = backdropScope,
        surfaceTint = surfaceTint,
        ownerNode = this@BoxStyleNode,
        borderBoxOriginOffset = Offset(-pLeftF, -pTopF),
      )
      drawContext.transform.translate(pLeftF, pTopF)
      drawContent()
      if (border != null || borderSides != null || outline != null) {
        drawContext.transform.translate(-pLeftF, -pTopF)
        drawAetherAfterContent(
          boxSize = boxSize,
          boxOutline = boxOutline,
          border = border,
          borderSides = borderSides,
          outline = outline,
          cache = cache,
        )
        drawContext.transform.translate(pLeftF, pTopF)
      }
    }
  }
}

/**
 * Applies a 2D shear (`skewX`, `skewY` in degrees) pivoted around [origin] (default box center).
 */
internal fun Modifier.aetherSkew(
  skewXDeg: Float,
  skewYDeg: Float,
  origin: TransformOrigin = TransformOrigin.Center,
): Modifier {
  if (skewXDeg == 0f && skewYDeg == 0f) return this
  val tanX = kotlin.math.tan(Math.toRadians(skewXDeg.toDouble())).toFloat()
  val tanY = kotlin.math.tan(Math.toRadians(skewYDeg.toDouble())).toFloat()
  return this.drawWithContent {
    val cx = origin.pivotX(size.width, density)
    val cy = origin.pivotY(size.height, density)
    drawContext.canvas.save()
    drawContext.canvas.translate(cx, cy)
    drawContext.canvas.skew(tanX, tanY)
    drawContext.canvas.translate(-cx, -cy)
    drawContent()
    drawContext.canvas.restore()
  }
}

fun resolveNodeCornerShape(
  node: UpbNode,
  styleVp: Long,
  viewportState: AetherHostState?,
  hasRadius: Boolean,
  interactionCornerRadius: Dp?,
  effectiveLayoutDirection: androidx.compose.ui.unit.LayoutDirection,
): Pair<androidx.compose.ui.graphics.Shape, Boolean> {
  if (!hasRadius && interactionCornerRadius == null) {
    return androidx.compose.ui.graphics.RectangleShape to false
  }
  // Each corner is a length or a percentage (`border-radius: 50%`, Compose `CornerSize(percent)`).
  val crTopLeft = if (hasRadius) node.borderTopLeftRadiusSpec(styleVp, viewportState) else null
  val crTopRight = if (hasRadius) node.borderTopRightRadiusSpec(styleVp, viewportState) else null
  val crBottomLeft =
    if (hasRadius) node.borderBottomLeftRadiusSpec(styleVp, viewportState) else null
  val crBottomRight =
    if (hasRadius) node.borderBottomRightRadiusSpec(styleVp, viewportState) else null
  val crTopStart = if (hasRadius) node.borderTopStartRadiusSpec(styleVp, viewportState) else null
  val crTopEnd = if (hasRadius) node.borderTopEndRadiusSpec(styleVp, viewportState) else null
  val crBottomStart =
    if (hasRadius) node.borderBottomStartRadiusSpec(styleVp, viewportState) else null
  val crBottomEnd = if (hasRadius) node.borderBottomEndRadiusSpec(styleVp, viewportState) else null

  val hasLogical =
    crTopStart != null || crTopEnd != null || crBottomStart != null || crBottomEnd != null
  val hasPhysical =
    crTopLeft != null || crTopRight != null || crBottomLeft != null || crBottomRight != null

  if (interactionCornerRadius != null) {
    return if (interactionCornerRadius > 0.dp) {
      RoundedCornerShape(interactionCornerRadius) to true
    } else {
      androidx.compose.ui.graphics.RectangleShape to false
    }
  }

  if (!hasLogical && !hasPhysical) {
    return androidx.compose.ui.graphics.RectangleShape to false
  }

  val square = CornerSpec()
  if (!hasLogical) {
    if (
      crTopLeft != null &&
        crTopLeft == crTopRight &&
        crTopLeft == crBottomLeft &&
        crTopLeft == crBottomRight
    ) {
      return if (crTopLeft.isRounded) {
        RoundedCornerShape(crTopLeft.toCornerSize()) to true
      } else {
        androidx.compose.ui.graphics.RectangleShape to false
      }
    }
    return absoluteCornerShape(
      crTopLeft ?: square,
      crTopRight ?: square,
      crBottomRight ?: square,
      crBottomLeft ?: square,
    )
  }

  if (!hasPhysical) {
    if (
      crTopStart != null &&
        crTopStart == crTopEnd &&
        crTopStart == crBottomStart &&
        crTopStart == crBottomEnd
    ) {
      return if (crTopStart.isRounded) {
        RoundedCornerShape(crTopStart.toCornerSize()) to true
      } else {
        androidx.compose.ui.graphics.RectangleShape to false
      }
    }
    val ts = crTopStart ?: square
    val te = crTopEnd ?: square
    val be = crBottomEnd ?: square
    val bs = crBottomStart ?: square
    return if (ts.isRounded || te.isRounded || be.isRounded || bs.isRounded) {
      RoundedCornerShape(
        topStart = ts.toCornerSize(),
        topEnd = te.toCornerSize(),
        bottomEnd = be.toCornerSize(),
        bottomStart = bs.toCornerSize(),
      ) to true
    } else {
      androidx.compose.ui.graphics.RectangleShape to false
    }
  }

  val isRtl = effectiveLayoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl
  return absoluteCornerShape(
    (if (isRtl) crTopEnd else crTopStart) ?: crTopLeft ?: square,
    (if (isRtl) crTopStart else crTopEnd) ?: crTopRight ?: square,
    (if (isRtl) crBottomStart else crBottomEnd) ?: crBottomRight ?: square,
    (if (isRtl) crBottomEnd else crBottomStart) ?: crBottomLeft ?: square,
  )
}

/** Physical corners as an [AbsoluteRoundedCornerShape], or a rectangle when none is rounded. */
private fun absoluteCornerShape(
  tl: CornerSpec,
  tr: CornerSpec,
  br: CornerSpec,
  bl: CornerSpec,
): Pair<androidx.compose.ui.graphics.Shape, Boolean> =
  if (tl.isRounded || tr.isRounded || br.isRounded || bl.isRounded) {
    AbsoluteRoundedCornerShape(
      topLeft = tl.toCornerSize(),
      topRight = tr.toCornerSize(),
      bottomRight = br.toCornerSize(),
      bottomLeft = bl.toCornerSize(),
    ) to true
  } else {
    androidx.compose.ui.graphics.RectangleShape to false
  }

/** The render-flag bits [leanPaintEntry]'s values depend on (each gates one paint reader). */
private const val LEAN_PAINT_FLAG_MASK =
  RENDER_FLAG_STYLE_RADIUS or
    RENDER_FLAG_STYLE_BOX_SHADOWS or
    RENDER_FLAG_STYLE_OUTLINE or
    RENDER_FLAG_HAS_BACKGROUND_COLOR or
    RENDER_FLAG_STYLE_BACKGROUND_GRADIENT

/**
 * The paint-facet values [buildLeanVisualModifier] reads, resolved once per paint facet id and
 * shared by every node whose style links that facet: corner shape, shadows, outline, background
 * color and gradient. Border is not here: its width and style are layout and only its color is
 * paint, so it is cached per (layout id, paint id) in [leanBorderEntry].
 */
internal class LeanPaintEntry(
  val paintId: Int,
  val styleVp: Long,
  val layoutVersion: Int,
  val paintEpoch: Int,
  val colorScheme: ColorScheme,
  val layoutDirection: androidx.compose.ui.unit.LayoutDirection,
  val paintFlags: Long,
  val shape: androidx.compose.ui.graphics.Shape,
  val hasRoundedCorners: Boolean,
  val shadows: List<TypedBoxShadow>,
  val outline: TypedOutline?,
  val bgColor: Color,
  val bgGradient: GradientBrush?,
  val backdropBlurRadiusDp: Dp?,
  val blurredTintColor: Color,
)

/**
 * [node]'s paint values from [AetherHostState.leanPaintSlots], keyed by its paint facet id
 * ([paintFacetId]); built from the node on a miss. Null for a node whose paint has no facet id (its
 * own `layout_style`, no style, a stale handle): the caller reads the node directly. A facet id
 * names the same resolved paint for every node until the layout generation, the color scheme
 * ([AetherHostState.paintEpoch]) or the layout direction changes, all of which are in the key.
 */
internal fun leanPaintEntry(
  node: UpbNode,
  styleVp: Long,
  renderFlags: Long,
  env: LeanRenderEnv,
  layoutDirection: androidx.compose.ui.unit.LayoutDirection,
): LeanPaintEntry? {
  val paintId = node.paintFacetId(styleVp)
  if (paintId <= 0) return null
  val viewportState = env.viewportState
  val colorScheme = env.colorScheme
  val flags = renderFlags and LEAN_PAINT_FLAG_MASK
  val epoch = viewportState.paintEpoch
  val slots = viewportState.leanPaintSlots
  val idx = paintId and (slots.size - 1)
  val cached = slots[idx]
  if (
    cached != null &&
      cached.paintId == paintId &&
      cached.styleVp == styleVp &&
      cached.layoutVersion == env.layoutVersion &&
      cached.paintEpoch == epoch &&
      cached.colorScheme == colorScheme &&
      cached.layoutDirection == layoutDirection &&
      cached.paintFlags == flags
  ) {
    return cached
  }
  val (shape, hasRoundedCorners) =
    resolveNodeCornerShape(
      node = node,
      styleVp = styleVp,
      viewportState = viewportState,
      hasRadius = (flags and RENDER_FLAG_STYLE_RADIUS) != 0L,
      interactionCornerRadius = null,
      effectiveLayoutDirection = layoutDirection,
    )
  val hasBg = (flags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L
  val rawBgColor = if (hasBg) node.backgroundColorVal(styleVp, viewportState, colorScheme) else null
  val surfaceMaterial =
    if (hasBg) node.surfaceMaterialVal(styleVp, viewportState)
    else SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
  val backdropBlur = if (hasBg) node.backdropBlurDp(styleVp, viewportState) else null
  val entry =
    LeanPaintEntry(
      paintId = paintId,
      styleVp = styleVp,
      layoutVersion = env.layoutVersion,
      paintEpoch = epoch,
      colorScheme = colorScheme,
      layoutDirection = layoutDirection,
      paintFlags = flags,
      shape = shape,
      hasRoundedCorners = hasRoundedCorners,
      shadows =
        if ((flags and RENDER_FLAG_STYLE_BOX_SHADOWS) != 0L) {
          node.boxShadowsList(styleVp, viewportState, colorScheme, renderFlags)
        } else {
          emptyList()
        },
      outline =
        if ((flags and RENDER_FLAG_STYLE_OUTLINE) != 0L) {
          node.outlineVal(styleVp, viewportState, colorScheme, renderFlags)?.takeIf {
            it.width > 0.dp
          }
        } else {
          null
        },
      bgColor =
        resolveEffectiveSurfaceBgColor(rawBgColor, surfaceMaterial, backdropBlur, colorScheme),
      bgGradient =
        if ((flags and RENDER_FLAG_STYLE_BACKGROUND_GRADIENT) != 0L) {
          node.backgroundGradientVal(styleVp, viewportState, colorScheme, renderFlags)?.let {
            GradientBrush(it)
          }
        } else {
          null
        },
      backdropBlurRadiusDp = resolveSurfaceMaterialBlurRadiusDp(surfaceMaterial, backdropBlur),
      blurredTintColor =
        resolveBlurredSurfaceTintColor(rawBgColor, surfaceMaterial, backdropBlur, colorScheme),
    )
  slots[idx] = entry
  return entry
}

/** The render-flag bits [leanBorderEntry]'s values depend on. */
private const val LEAN_BORDER_FLAG_MASK = RENDER_FLAG_STYLE_BORDER or RENDER_FLAG_STYLE_BORDER_SIDES

/** A node's resolved border and border sides, shared per (layout facet id, paint facet id). */
internal class LeanBorderEntry(
  val layoutId: Int,
  val paintId: Int,
  val styleVp: Long,
  val layoutVersion: Int,
  val paintEpoch: Int,
  val colorScheme: ColorScheme,
  val borderFlags: Long,
  val border: TypedBorderInfo?,
  val borderSides: TypedBorderSides?,
)

/**
 * [node]'s border from [AetherHostState.leanBorderSlots]. A border's width and style live in the
 * layout facet and its color in the paint facet, so the pair of ids names one resolved border. Null
 * when there is nothing to share (no border, own `layout_style`, no layout facet): the caller reads
 * the node directly.
 */
internal fun leanBorderEntry(
  node: UpbNode,
  styleVp: Long,
  renderFlags: Long,
  env: LeanRenderEnv,
): LeanBorderEntry? {
  val flags = renderFlags and LEAN_BORDER_FLAG_MASK
  if (flags == 0L) return null
  val layoutId = node.layoutFacetId(styleVp)
  if (layoutId <= 0) return null
  val paintId = node.paintFacetId(styleVp)
  if (paintId < 0) return null
  val viewportState = env.viewportState
  val colorScheme = env.colorScheme
  val epoch = viewportState.paintEpoch
  val slots = viewportState.leanBorderSlots
  val idx = (layoutId * 31 + paintId) and (slots.size - 1)
  val cached = slots[idx]
  if (
    cached != null &&
      cached.layoutId == layoutId &&
      cached.paintId == paintId &&
      cached.styleVp == styleVp &&
      cached.layoutVersion == env.layoutVersion &&
      cached.paintEpoch == epoch &&
      cached.colorScheme == colorScheme &&
      cached.borderFlags == flags
  ) {
    return cached
  }
  val entry =
    LeanBorderEntry(
      layoutId = layoutId,
      paintId = paintId,
      styleVp = styleVp,
      layoutVersion = env.layoutVersion,
      paintEpoch = epoch,
      colorScheme = colorScheme,
      borderFlags = flags,
      border = node.borderVal(styleVp, viewportState, colorScheme, renderFlags),
      borderSides = node.borderSidesVal(styleVp, viewportState, colorScheme, renderFlags),
    )
  slots[idx] = entry
  return entry
}
