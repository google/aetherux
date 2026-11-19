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

import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.drawable.Drawable
import android.util.SparseArray
import androidx.compose.ui.graphics.asAndroidPath
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// Replays a FlatScene display list (`core/src/flat_ops.rs`) on an android.graphics.Canvas.
//
// Each op is executed the way the Compose renderer draws the same node (AetherModifiers.kt
// `drawAetherBeforeContent` / `drawAetherAfterContent`, the SVG Canvas in ComponentRegistry.kt and
// FastText's draw loop), so the flat path and the Compose path produce the same pixels:
// - Rounded rects use `drawRoundRect` when all four radii are equal and a `Path` with per-corner
//   radii otherwise. Paths are built once per scene and op and reused across frames.
// - Borders are stroked `w / 2` inside the box with positive radii reduced by `w / 2`; dashed is
//   `3w` on / `3w` off with butt caps, dotted `0.01` on / `2w` off with round caps
//   (AetherModifiers.kt `cssStroke`).
// - Box shadows fill the shape in the shadow color with `setShadowLayer(blur, dx, dy, color)`
//   (AetherModifiers.kt `obtainShadowPaints`), with the box clipped out.
// - SVG paths come from the shared parsed-path cache (`getOrParseSvgPath`) and are not clipped.
// - Glyph runs go through `drawFastTextRun`, the FastText draw loop.
//
// Drawing allocates nothing once a scene has been drawn once: paints, rects and dash effects are
// reused, and per-op paths and shaders are cached for the current scene.

/** `OP_*` and enum values of `core/src/flat_ops.rs`. */
internal object FlatOps {
  const val OP_DRAW_RECT = 1
  const val OP_DRAW_RRECT = 2
  const val OP_DRAW_BORDER = 3
  const val OP_DRAW_BOX_SHADOW = 4
  const val OP_DRAW_GLYPH_RUN = 5
  const val OP_DRAW_SVG_PATH = 6
  const val OP_DRAW_IMAGE_SLOT = 7
  const val OP_PUSH_CLIP_RRECT = 8
  const val OP_POP_CLIP = 9
  const val OP_PUSH_ALPHA = 10
  const val OP_POP_ALPHA = 11
  const val OP_DRAW_GRADIENT = 12
  const val OP_PUSH_TRANSLATE = 13
  const val OP_POP_TRANSLATE = 14
  const val OP_DRAW_ICON_SLOT = 15
  const val OP_PUSH_TEXT_SHADOW = 16
  const val OP_POP_TEXT_SHADOW = 17
  const val OP_PUSH_TRANSFORM_2D = 18
  const val OP_POP_TRANSFORM_2D = 19

  const val ICON_FLAG_DEFAULT_TINT = 1 shl 0
  const val ICON_FLAG_RTL = 1 shl 1
  const val ICON_FLAG_MIRROR_IN_RTL = 1 shl 2
  const val ICON_FLAG_FILL_FILLED = 1 shl 3
  const val ICON_FLAG_FILL_OUTLINE = 1 shl 4

  const val BORDER_SOLID = 0
  const val BORDER_DASHED = 1
  const val BORDER_DOTTED = 2

  const val GRADIENT_LINEAR = 0
  const val GRADIENT_RADIAL = 1

  const val SCALE_FILL = 0
  const val SCALE_CONTAIN = 1
  const val SCALE_COVER = 2
  const val SCALE_NONE = 3
  const val SCALE_SCALE_DOWN = 4

  /** `flat_paint.rs` `IMAGE_PLACEHOLDER`, the placeholder fill Rust writes into image slots. */
  const val RUST_IMAGE_PLACEHOLDER = 0xFFCCCCCC.toInt()

  fun opcode(header: Int): Int = header and 0xFFFF

  fun wordCount(header: Int): Int = header ushr 16
}

/** A decoded image for an `OP_DRAW_IMAGE_SLOT`: a bitmap or a drawable (resource). */
internal class FlatLoadedImage(val bitmap: Bitmap?, val drawable: Drawable?) {
  val width: Int
    get() = bitmap?.width ?: drawable?.intrinsicWidth ?: -1

  val height: Int
    get() = bitmap?.height ?: drawable?.intrinsicHeight ?: -1
}

/** Supplies the loaded image of an image slot, or null to draw the placeholder. */
internal fun interface FlatImageSource {
  fun image(url: String): FlatLoadedImage?
}

/** Replays [FlatScene.paintOps]. One per flat item view; not thread-safe. */
internal class FlatSceneReplayer {
  /** The scene and revision the per-op caches below belong to. */
  private var cachedScene: FlatScene? = null
  private var cachedRevision: Long = -1L
  /** Rounded-rect paths with per-corner radii, keyed by op offset. */
  private var paths: SparseArray<Path>? = null
  /** Gradient shaders, keyed by op offset. */
  private var shaders: SparseArray<Shader>? = null

  /** Ops drawn by the last [draw], for tests. */
  internal var lastOpCount = 0
    private set

  /**
   * The system font scale, which the name-as-text fallback of an icon applies (its Compose `Text`
   * is sized in sp). Set by the host view from its configuration.
   */
  internal var iconFontScale = 1f

  private val clipBoundsStack = FloatArray(32)

  /** Glyph shadows (`OP_PUSH_TEXT_SHADOW`): the active layer, and its paint and blur filter. */
  private var textShadowActive = false
  private var textShadowDx = 0f
  private var textShadowDy = 0f
  private var textShadowBlur = 0f
  private var textShadowArgb = 0
  private val textShadowPaint = cssTextPaint()
  private var textShadowFilter: BlurMaskFilter? = null
  private var textShadowFilterRadius = -1f

  /** Scratch for `OP_PUSH_TRANSFORM_2D`. */
  private val transformMatrix = Matrix()
  private val transformValues = FloatArray(9)

  /** Replays [scene] on [canvas], with images from [images] (placeholders when null). */
  fun draw(canvas: Canvas, scene: FlatScene, images: FlatImageSource? = null) {
    if (cachedScene !== scene || cachedRevision != scene.revision) {
      cachedScene = scene
      cachedRevision = scene.revision
      paths?.let { if (it.size() > 0) it.clear() }
      shaders?.let { if (it.size() > 0) it.clear() }
    }
    val ops = scene.paintOps
    val opsSize = scene.paintOpsSize
    var clipTop = Float.NEGATIVE_INFINITY
    var clipBottom = if (scene.heightPx > 0) scene.heightPx.toFloat() else Float.POSITIVE_INFINITY
    var clipDepth = 0
    val saveCount = canvas.saveCount
    var transformDepth = 0
    textShadowActive = false
    var i = 0
    var count = 0
    while (i < opsSize) {
      val header = ops[i]
      val words = FlatOps.wordCount(header)
      if (words <= 0 || i + words > opsSize) break
      val p = i + 1
      when (FlatOps.opcode(header)) {
        FlatOps.OP_DRAW_RECT -> {
          val top = f(ops, p + 1)
          val bottom = f(ops, p + 3)
          if (transformDepth > 0 || (top < clipBottom && bottom > clipTop)) {
            fill.color = ops[p + 4]
            canvas.drawRect(f(ops, p), top, f(ops, p + 2), bottom, fill)
          }
        }
        FlatOps.OP_DRAW_RRECT -> {
          val top = f(ops, p + 1)
          val bottom = f(ops, p + 3)
          if (transformDepth > 0 || (top < clipBottom && bottom > clipTop)) {
            fill.color = ops[p + 8]
            fillRRect(canvas, ops, p, i, fill)
          }
        }
        FlatOps.OP_DRAW_BORDER -> drawBorder(canvas, ops, p, i)
        FlatOps.OP_DRAW_BOX_SHADOW -> drawBoxShadow(canvas, ops, p, i)
        FlatOps.OP_DRAW_GLYPH_RUN -> {
          val dy = f(ops, p + 2)
          if (transformDepth > 0 || dy < clipBottom) {
            val dx = f(ops, p + 1)
            canvas.translate(dx, dy)
            if (textShadowActive) {
              drawGlyphRunShadow(canvas, scene, ops[p])
            } else
              drawFastTextRun(
                canvas,
                scene.glyphRuns,
                ops[p],
                scene.glyphIds,
                scene.glyphPositions,
                text,
              )
            canvas.translate(-dx, -dy)
          }
        }
        FlatOps.OP_DRAW_SVG_PATH -> drawSvgPath(canvas, scene, ops, p)
        FlatOps.OP_DRAW_IMAGE_SLOT -> drawImageSlot(canvas, scene, ops, p, i, images)
        FlatOps.OP_PUSH_CLIP_RRECT -> {
          canvas.save()
          readRect(ops, p)
          if (clipDepth * 2 + 1 < clipBoundsStack.size) {
            clipBoundsStack[clipDepth * 2] = clipTop
            clipBoundsStack[clipDepth * 2 + 1] = clipBottom
            if (transformDepth == 0) {
              if (rect.top > clipTop) clipTop = rect.top
              if (rect.bottom < clipBottom) clipBottom = rect.bottom
            }
          }
          clipDepth++
          if (uniformRadius(ops, p + 4) >= 0f && f(ops, p + 4) == 0f) {
            canvas.clipRect(rect)
          } else {
            canvas.clipPath(rrectPath(ops, p, i))
          }
        }
        FlatOps.OP_PUSH_ALPHA -> {
          val alpha = (f(ops, p + 4).coerceIn(0f, 1f) * 255f).roundToInt()
          canvas.saveLayerAlpha(f(ops, p), f(ops, p + 1), f(ops, p + 2), f(ops, p + 3), alpha)
        }
        FlatOps.OP_PUSH_TRANSLATE -> {
          canvas.save()
          canvas.translate(f(ops, p), f(ops, p + 1))
          transformDepth++
        }
        FlatOps.OP_POP_CLIP -> {
          if (clipDepth > 0) {
            clipDepth--
            if (clipDepth * 2 + 1 < clipBoundsStack.size) {
              clipTop = clipBoundsStack[clipDepth * 2]
              clipBottom = clipBoundsStack[clipDepth * 2 + 1]
            }
          }
          if (canvas.saveCount > saveCount) canvas.restore()
        }
        FlatOps.OP_POP_ALPHA -> if (canvas.saveCount > saveCount) canvas.restore()
        FlatOps.OP_POP_TRANSLATE -> {
          if (transformDepth > 0) transformDepth--
          if (canvas.saveCount > saveCount) canvas.restore()
        }
        FlatOps.OP_DRAW_GRADIENT -> drawGradient(canvas, ops, p, i)
        FlatOps.OP_DRAW_ICON_SLOT -> drawIconSlot(canvas, scene, ops, p)
        FlatOps.OP_PUSH_TEXT_SHADOW -> {
          textShadowActive = true
          textShadowDx = f(ops, p)
          textShadowDy = f(ops, p + 1)
          textShadowBlur = f(ops, p + 2)
          textShadowArgb = ops[p + 3]
        }
        FlatOps.OP_POP_TEXT_SHADOW -> textShadowActive = false
        FlatOps.OP_PUSH_TRANSFORM_2D -> {
          canvas.save()
          // `x' = a·x + c·y + e`, `y' = b·x + d·y + f`, as an Android row-major 3x3.
          val v = transformValues
          v[0] = f(ops, p)
          v[1] = f(ops, p + 2)
          v[2] = f(ops, p + 4)
          v[3] = f(ops, p + 1)
          v[4] = f(ops, p + 3)
          v[5] = f(ops, p + 5)
          v[6] = 0f
          v[7] = 0f
          v[8] = 1f
          transformMatrix.setValues(v)
          canvas.concat(transformMatrix)
          // Culling compares untransformed bounds: off while transformed, as for translations.
          transformDepth++
        }
        FlatOps.OP_POP_TRANSFORM_2D -> {
          if (transformDepth > 0) transformDepth--
          if (canvas.saveCount > saveCount) canvas.restore()
        }
        else -> {}
      }
      count++
      i += words
    }
    // Balanced lists leave nothing open; a truncated one must not leak saves to the caller.
    if (canvas.saveCount > saveCount) canvas.restoreToCount(saveCount)
    lastOpCount = count
  }

  private fun readRect(ops: IntArray, p: Int) {
    rect.set(f(ops, p), f(ops, p + 1), f(ops, p + 2), f(ops, p + 3))
  }

  /** The common radius of the four radii at [r], or -1 when they differ. */
  private fun uniformRadius(ops: IntArray, r: Int): Float {
    val tl = ops[r]
    return if (ops[r + 1] == tl && ops[r + 2] == tl && ops[r + 3] == tl) {
      java.lang.Float.intBitsToFloat(tl)
    } else {
      -1f
    }
  }

  /** Fills the rounded rect `l, t, r, b, tl, tr, br, bl` at [p] with [paint]. */
  private fun fillRRect(canvas: Canvas, ops: IntArray, p: Int, key: Int, paint: Paint) {
    readRect(ops, p)
    val r = uniformRadius(ops, p + 4)
    when {
      r == 0f -> canvas.drawRect(rect, paint)
      r > 0f -> canvas.drawRoundRect(rect, r, r, paint)
      else -> canvas.drawPath(rrectPath(ops, p, key), paint)
    }
  }

  /** The cached per-corner path of the rounded rect at [p], built on first use. */
  private fun rrectPath(ops: IntArray, p: Int, key: Int): Path {
    val pathMap = paths ?: SparseArray<Path>().also { paths = it }
    pathMap.get(key)?.let {
      return it
    }
    readRect(ops, p)
    for (c in 0 until 4) {
      val v = f(ops, p + 4 + c)
      radii[c * 2] = v
      radii[c * 2 + 1] = v
    }
    val path = Path().apply { addRoundRect(rect, radii, Path.Direction.CW) }
    pathMap.put(key, path)
    return path
  }

  /**
   * An outer box shadow, drawn only outside the box (the op's shape inset by its spread), as CSS
   * draws it: under a translucent background, the shadow fill must not show. A blur of 0 is the
   * shape offset and filled, as `setShadowLayer` with radius 0 draws no shadow at all.
   */
  /**
   * The shadow of glyph run [runIndex] for the active `OP_PUSH_TEXT_SHADOW` layer: its glyphs in
   * the shadow color, offset and blurred as Compose's `Shadow` paints text (`setShadowLayer`, whose
   * blur radius `BlurMaskFilter` converts to the same sigma). Glyphs only (API 31+, as
   * [drawFastTextRun]).
   */
  private fun drawGlyphRunShadow(canvas: Canvas, scene: FlatScene, runIndex: Int) {
    if (android.os.Build.VERSION.SDK_INT < 31) return
    val runs = scene.glyphRuns
    val base = runIndex * FAST_TEXT_INTS_PER_RUN
    if (base + FAST_TEXT_INTS_PER_RUN > runs.size) return
    val count = runs[base + 6]
    if (count <= 0) return
    val font = FastTextFontRegistry.getFont(runs[base]) ?: return
    val start = runs[base + 5]
    val paint = textShadowPaint
    paint.style = Paint.Style.FILL
    paint.color = textShadowArgb
    paint.textSize = Float.fromBits(runs[base + 1])
    paint.isFakeBoldText = (runs[base + 4] and DECORATION_FAKE_BOLD) != 0
    val blur = textShadowBlur
    paint.maskFilter =
      if (blur > 0f) {
        if (textShadowFilterRadius != blur) {
          textShadowFilter = BlurMaskFilter(blur, BlurMaskFilter.Blur.NORMAL)
          textShadowFilterRadius = blur
        }
        textShadowFilter
      } else null
    canvas.translate(textShadowDx, textShadowDy)
    canvas.drawGlyphs(scene.glyphIds, start, scene.glyphPositions, start * 2, count, font, paint)
    canvas.translate(-textShadowDx, -textShadowDy)
  }

  private fun drawBoxShadow(canvas: Canvas, ops: IntArray, p: Int, key: Int) {
    val argb = ops[p + 12]
    val dx = f(ops, p + 8)
    val dy = f(ops, p + 9)
    val blur = f(ops, p + 10)
    val spread = f(ops, p + 11)
    canvas.save()
    readRect(ops, p)
    box.set(rect.left + spread, rect.top + spread, rect.right - spread, rect.bottom - spread)
    if (box.width() > 0f && box.height() > 0f) {
      var rounded = false
      for (c in 0 until 4) {
        val v = (f(ops, p + 4 + c) - spread).coerceAtLeast(0f)
        rounded = rounded || v > 0f
        radii[c * 2] = v
        radii[c * 2 + 1] = v
      }
      if (rounded) {
        boxPath.reset()
        boxPath.addRoundRect(box, radii, Path.Direction.CW)
        canvas.clipOutPath(boxPath)
      } else {
        canvas.clipOutRect(box)
      }
    }
    if (blur > 0f) {
      shadow.color = argb
      shadow.setShadowLayer(blur, dx, dy, argb)
      fillRRect(canvas, ops, p, key, shadow)
    } else {
      fill.color = argb
      canvas.translate(dx, dy)
      fillRRect(canvas, ops, p, key, fill)
    }
    canvas.restore()
  }

  private fun drawBorder(canvas: Canvas, ops: IntArray, p: Int, key: Int) {
    val sw = f(ops, p + 8)
    if (sw <= 0f) return
    val l = f(ops, p)
    val t = f(ops, p + 1)
    val w = f(ops, p + 2) - l
    val h = f(ops, p + 3) - t
    if (w <= 0f || h <= 0f) return
    val half = sw / 2f
    rect.set(l + half, t + half, l + half + max(w - sw, 0f), t + half + max(h - sw, 0f))
    stroke.color = ops[p + 9]
    stroke.strokeWidth = sw
    when (ops[p + 10]) {
      FlatOps.BORDER_DASHED -> {
        stroke.strokeCap = Paint.Cap.BUTT
        stroke.pathEffect = dashed(sw)
      }
      FlatOps.BORDER_DOTTED -> {
        stroke.strokeCap = Paint.Cap.ROUND
        stroke.pathEffect = dotted(sw)
      }
      else -> {
        stroke.strokeCap = Paint.Cap.BUTT
        stroke.pathEffect = null
      }
    }
    val r = uniformRadius(ops, p + 4)
    when {
      r == 0f -> canvas.drawRect(rect, stroke)
      r > 0f -> {
        val adj = max(r - half, 0f)
        if (adj == 0f) canvas.drawRect(rect, stroke)
        else canvas.drawRoundRect(rect, adj, adj, stroke)
      }
      else -> {
        val pathMap = paths ?: SparseArray<Path>().also { paths = it }
        var path = pathMap.get(key)
        if (path == null) {
          for (c in 0 until 4) {
            val v = f(ops, p + 4 + c)
            val adj = if (v > 0f) max(v - half, 0f) else 0f
            radii[c * 2] = adj
            radii[c * 2 + 1] = adj
          }
          path = Path().apply { addRoundRect(rect, radii, Path.Direction.CW) }
          pathMap.put(key, path)
        }
        canvas.drawPath(path, stroke)
      }
    }
    stroke.pathEffect = null
  }

  private fun dashed(w: Float): DashPathEffect {
    val cached = dashEffect
    if (cached != null && dashWidth == w) return cached
    return DashPathEffect(floatArrayOf(3f * w, 3f * w), 0f).also {
      dashEffect = it
      dashWidth = w
    }
  }

  private fun dotted(w: Float): DashPathEffect {
    val cached = dotEffect
    if (cached != null && dotWidth == w) return cached
    return DashPathEffect(floatArrayOf(0.01f, 2f * w), 0f).also {
      dotEffect = it
      dotWidth = w
    }
  }

  private fun drawSvgPath(canvas: Canvas, scene: FlatScene, ops: IntArray, p: Int) {
    val d = scene.string(ops[p + 8]) ?: return
    val path =
      try {
        getOrParseSvgPath(d).asAndroidPath()
      } catch (_: Exception) {
        // Same as the Compose SVG renderer: an unparsable path draws nothing.
        return
      }
    val l = f(ops, p)
    val t = f(ops, p + 1)
    val w = f(ops, p + 2)
    val h = f(ops, p + 3)
    val vbx = f(ops, p + 4)
    val vby = f(ops, p + 5)
    val vbw = f(ops, p + 6)
    val vbh = f(ops, p + 7)
    val sx = if (vbw > 0f) w / vbw else 1f
    val sy = if (vbh > 0f) h / vbh else 1f
    val fillArgb = ops[p + 9]
    val strokeArgb = ops[p + 10]
    // No clip: the Compose Canvas draws SVG units unclipped (flat_paint.rs `emit_content`).
    canvas.save()
    canvas.translate(l - vbx * sx, t - vby * sy)
    if (sx != 1f || sy != 1f) canvas.scale(sx, sy)
    if ((fillArgb ushr 24) != 0) {
      fill.color = fillArgb
      canvas.drawPath(path, fill)
    }
    if ((strokeArgb ushr 24) != 0) {
      stroke.color = strokeArgb
      stroke.strokeWidth = f(ops, p + 11)
      stroke.strokeCap = Paint.Cap.BUTT
      stroke.pathEffect = null
      canvas.drawPath(path, stroke)
    }
    canvas.restore()
  }

  private fun drawImageSlot(
    canvas: Canvas,
    scene: FlatScene,
    ops: IntArray,
    p: Int,
    key: Int,
    images: FlatImageSource?,
  ) {
    val url = scene.string(ops[p + 8])
    val image = if (url != null && images != null) images.image(url) else null
    val iw = image?.width ?: -1
    val ih = image?.height ?: -1
    if (image == null || iw <= 0 || ih <= 0) {
      // Rust emits its default (LightGray); the IMAGE builder's own fill wins, so both paths match
      // in every environment.
      val ph = ops[p + 10]
      fill.color = if (ph == FlatOps.RUST_IMAGE_PLACEHOLDER) imagePlaceholderArgb else ph
      fillRRect(canvas, ops, p, key, fill)
      return
    }
    readRect(ops, p)
    val l = rect.left
    val t = rect.top
    val w = rect.width()
    val h = rect.height()
    if (w <= 0f || h <= 0f) return
    // Compose `Image` clips to its bounds and centers the content (Alignment.Center).
    canvas.save()
    val r = uniformRadius(ops, p + 4)
    if (r == 0f) canvas.clipRect(rect) else canvas.clipPath(rrectPath(ops, p, key))
    val fw = w / iw
    val fh = h / ih
    val sx: Float
    val sy: Float
    when (ops[p + 9]) {
      FlatOps.SCALE_CONTAIN -> {
        sx = min(fw, fh)
        sy = sx
      }
      FlatOps.SCALE_COVER -> {
        sx = max(fw, fh)
        sy = sx
      }
      FlatOps.SCALE_NONE -> {
        sx = 1f
        sy = 1f
      }
      FlatOps.SCALE_SCALE_DOWN -> {
        sx = min(1f, min(fw, fh))
        sy = sx
      }
      else -> {
        sx = fw
        sy = fh
      }
    }
    val dw = iw * sx
    val dh = ih * sy
    val dl = l + (w - dw) / 2f
    val dt = t + (h - dh) / 2f
    dstRect.set(dl, dt, dl + dw, dt + dh)
    val bitmap = image.bitmap
    if (bitmap != null) {
      srcRect.set(0, 0, iw, ih)
      canvas.drawBitmap(bitmap, srcRect, dstRect, bitmapPaint)
    } else {
      val drawable = image.drawable
      if (drawable != null) {
        drawable.setBounds(
          dstRect.left.roundToInt(),
          dstRect.top.roundToInt(),
          dstRect.right.roundToInt(),
          dstRect.bottom.roundToInt(),
        )
        drawable.draw(canvas)
      }
    }
    canvas.restore()
  }

  /**
   * An `ICON` drawn as the Compose `iconBuilder` (MediaComponents.kt) draws it: the Material
   * baseline path of its resolved name (the outline variant when the fill or an outline alias asks
   * for it) scaled from 24 units into the content box, tinted, and flipped in RTL when the node or
   * the icon table asks; the Material name as centered text when there is no path; nothing for a
   * name with no Material glyph (`sf:`).
   */
  private fun drawIconSlot(canvas: Canvas, scene: FlatScene, ops: IntArray, p: Int) {
    val name = scene.string(ops[p + 4]) ?: return
    val l = f(ops, p)
    val t = f(ops, p + 1)
    val w = f(ops, p + 2) - l
    val h = f(ops, p + 3) - t
    if (w <= 0f || h <= 0f) return
    val flags = ops[p + 6]
    val cssWeight = ops[p + 7]
    val resolved = SemanticIcons.resolve(name)
    val fillBits = flags and (FlatOps.ICON_FLAG_FILL_FILLED or FlatOps.ICON_FLAG_FILL_OUTLINE)
    val outline =
      (flags and FlatOps.ICON_FLAG_FILL_OUTLINE) != 0 || (fillBits == 0 && resolved.impliesOutline)
    val iconFill =
      when {
        outline -> IconFill.ICON_FILL_OUTLINE
        (flags and FlatOps.ICON_FLAG_FILL_FILLED) != 0 -> IconFill.ICON_FILL_FILLED
        else -> IconFill.ICON_FILL_UNSPECIFIED
      }
    val bundleGlyph = SemanticIcons.resolveBundleGlyph(name, iconFill, cssWeight)
    if (bundleGlyph != null) {
      val mirror =
        (flags and FlatOps.ICON_FLAG_RTL) != 0 &&
          ((flags and FlatOps.ICON_FLAG_MIRROR_IN_RTL) != 0 || bundleGlyph.mirrorRtl)
      val tintArgb = ops[p + 5]
      canvas.save()
      if (mirror) {
        canvas.translate(l + w, t)
        canvas.scale(-w / bundleGlyph.viewBoxW, h / bundleGlyph.viewBoxH)
      } else {
        canvas.translate(l, t)
        canvas.scale(w / bundleGlyph.viewBoxW, h / bundleGlyph.viewBoxH)
      }
      if (bundleGlyph.viewBoxMinX != 0f || bundleGlyph.viewBoxMinY != 0f) {
        canvas.translate(-bundleGlyph.viewBoxMinX, -bundleGlyph.viewBoxMinY)
      }
      for (bp in bundleGlyph.paths) {
        val androidPath =
          try {
            bp.path.asAndroidPath()
          } catch (_: Exception) {
            continue
          }
        var c = if (bp.argb != 0) bp.argb else tintArgb
        if (bp.opacity < 1f) {
          val a = (((c ushr 24) and 0xFF) * bp.opacity).toInt().coerceIn(0, 255)
          c = (a shl 24) or (c and 0x00FFFFFF)
        }
        fill.color = c
        canvas.drawPath(androidPath, fill)
      }
      canvas.restore()
      return
    }
    val material = resolved.material
    if (material.isEmpty()) return
    val outlinePath = if (outline) SemanticIcons.resolveOutlineSvgPath(material) else null
    val d = outlinePath ?: SemanticIcons.resolveSvgPath(material)
    fill.color = ops[p + 5]
    if (d == null) {
      // `Text(resolvedName, fontSize = size.sp)` centered in the box.
      iconText.color = ops[p + 5]
      iconText.textSize = f(ops, p + 8) * iconFontScale
      val fm = iconText.fontMetrics
      canvas.drawText(material, l + w / 2f, t + h / 2f - (fm.ascent + fm.descent) / 2f, iconText)
      return
    }
    val path =
      try {
        getOrParseSvgPath(d).asAndroidPath()
      } catch (_: Exception) {
        return
      }
    val mirror =
      (flags and FlatOps.ICON_FLAG_RTL) != 0 &&
        ((flags and FlatOps.ICON_FLAG_MIRROR_IN_RTL) != 0 || resolved.mirrorsInRtl)
    canvas.save()
    if (mirror) {
      canvas.translate(l + w, t)
      canvas.scale(-w / 24f, h / 24f)
    } else {
      canvas.translate(l, t)
      canvas.scale(w / 24f, h / 24f)
    }
    canvas.drawPath(path, fill)
    canvas.restore()
  }

  private fun drawGradient(canvas: Canvas, ops: IntArray, p: Int, key: Int) {
    val shaderMap = shaders ?: SparseArray<Shader>().also { shaders = it }
    var shader = shaderMap.get(key)
    if (shader == null) {
      val n = ops[p + 13].coerceAtLeast(0)
      if (n == 0) return
      val colors = IntArray(n) { ops[p + 15 + it * 2] }
      val offsets = FloatArray(n) { f(ops, p + 14 + it * 2) }
      val x0 = f(ops, p + 9)
      val y0 = f(ops, p + 10)
      val x1 = f(ops, p + 11)
      val y1 = f(ops, p + 12)
      shader =
        if (n == 1) {
          // A single stop paints a solid color, as a one-color Compose brush does.
          LinearGradient(x0, y0, x0 + 1f, y0, colors[0], colors[0], Shader.TileMode.CLAMP)
        } else if (ops[p + 8] == FlatOps.GRADIENT_RADIAL) {
          RadialGradient(x0, y0, max(x1, 0.001f), colors, offsets, Shader.TileMode.CLAMP)
        } else {
          LinearGradient(x0, y0, x1, y1, colors, offsets, Shader.TileMode.CLAMP)
        }
      shaderMap.put(key, shader)
    }
    gradient.shader = shader
    fillRRect(canvas, ops, p, key, gradient)
    gradient.shader = null
  }

  private companion object {
    val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    val shadow = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    val gradient = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    val text = Paint(Paint.ANTI_ALIAS_FLAG)
    /** The name-as-text fallback of an icon with no Material path. */
    val iconText = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }
    val bitmapPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    val rect = RectF()
    val box = RectF()
    val boxPath = Path()
    val srcRect = Rect()
    val dstRect = RectF()
    val radii = FloatArray(8)

    var dashWidth = Float.NaN
    var dashEffect: DashPathEffect? = null
    var dotWidth = Float.NaN
    var dotEffect: DashPathEffect? = null

    fun f(ops: IntArray, i: Int): Float = java.lang.Float.intBitsToFloat(ops[i])
  }
}
