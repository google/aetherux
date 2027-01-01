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

import android.database.ContentObserver
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path as AndroidPath
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val AE2D_HEADER_BYTES = 12
// `AE2S` scene framing (`core/src/canvas2d_scene.rs`): "AE2S", u16 version, u16 count.
private const val AE2S_HEADER_BYTES = 8
/** `SECURITY_SVG_MAX_SCENE_CHUNKS` in `core/src/constants.rs`. */
private const val AE2S_MAX_CHUNKS = 64
/** `SECURITY_CANVAS_MAX_BYTES` in `core/src/constants.rs`. */
private const val AE2D_MAX_LIST_BYTES = 64 * 1024

private const val OP_SAVE = 0x01
private const val OP_RESTORE = 0x02
private const val OP_TRANSFORM = 0x03
private const val OP_TRANSLATE = 0x04
private const val OP_ROTATE = 0x05
private const val OP_SCALE = 0x06
private const val OP_SET_GLOBAL_ALPHA = 0x07
private const val OP_SET_BLEND_MODE = 0x08

private const val OP_SET_FILL_COLOR = 0x10
private const val OP_SET_STROKE_COLOR = 0x11
private const val OP_SET_FILL_LINEAR_GRADIENT = 0x12
private const val OP_SET_FILL_RADIAL_GRADIENT = 0x13
private const val OP_SET_LINE_STYLE = 0x14
private const val OP_SET_LINE_DASH = 0x15
private const val OP_SET_SHADOW = 0x16

private const val OP_BEGIN_PATH = 0x20
private const val OP_MOVE_TO = 0x21
private const val OP_LINE_TO = 0x22
private const val OP_QUAD_TO = 0x23
private const val OP_CUBIC_TO = 0x24
private const val OP_ARC = 0x25
private const val OP_CLOSE_PATH = 0x26
private const val OP_FILL = 0x27
private const val OP_STROKE = 0x28
private const val OP_CLIP = 0x29

private const val OP_CLEAR_RECT = 0x30
private const val OP_FILL_RECT = 0x31
private const val OP_STROKE_RECT = 0x32
private const val OP_FILL_ROUND_RECT = 0x33
private const val OP_FILL_TEXT = 0x34

private class Ae2dSavedPaintState(
  val globalAlpha: Float,
  val blendMode: Int,
  val fillColor: Int,
  val fillShader: Shader?,
  val strokeColor: Int,
  val lineWidth: Float,
  val lineCap: Paint.Cap,
  val lineJoin: Paint.Join,
  val miterLimit: Float,
  val pathEffect: DashPathEffect?,
  val shadowBlur: Float,
  val shadowDx: Float,
  val shadowDy: Float,
  val shadowColor: Int,
)

/**
 * Decodes and renders an `AE2D` 28-opcode binary display list directly onto an Android hardware
 * [android.graphics.Canvas].
 */
object Ae2dCanvasPlayer {
  private val clearPaint =
    Paint().apply {
      style = Paint.Style.FILL
      xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR)
    }

  private fun xfermodeFor(mode: Int): PorterDuffXfermode? =
    when (mode) {
      1 -> PorterDuffXfermode(PorterDuff.Mode.MULTIPLY)
      2 -> PorterDuffXfermode(PorterDuff.Mode.SCREEN)
      3 -> PorterDuffXfermode(PorterDuff.Mode.OVERLAY)
      4 -> PorterDuffXfermode(PorterDuff.Mode.DARKEN)
      5 -> PorterDuffXfermode(PorterDuff.Mode.LIGHTEN)
      12 -> PorterDuffXfermode(PorterDuff.Mode.ADD)
      13 -> PorterDuffXfermode(PorterDuff.Mode.DST_OUT)
      14 -> PorterDuffXfermode(PorterDuff.Mode.SRC_ATOP)
      else -> null
    }

  private fun scaleArgbAlpha(argb: Int, alphaScale: Float): Int {
    if (alphaScale >= 0.999f) return argb
    val a = (argb ushr 24) and 0xFF
    val scaled = (a * alphaScale.coerceIn(0f, 1f)).roundToInt().coerceIn(0, 255)
    return (argb and 0x00FF_FFFF) or (scaled shl 24)
  }

  /**
   * Draws a plain `AE2D` list, or each list of an `AE2S` retained scene in order
   * (`core/src/canvas2d_scene.rs`).
   */
  fun render(bytes: ByteArray, canvas: android.graphics.Canvas) {
    if (
      bytes.size >= AE2S_HEADER_BYTES &&
        bytes[0] == 0x41.toByte() &&
        bytes[1] == 0x45.toByte() &&
        bytes[2] == 0x32.toByte() &&
        bytes[3] == 0x53.toByte()
    ) {
      val header = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
      val version = header.getShort(4).toInt() and 0xFFFF
      val count = header.getShort(6).toInt() and 0xFFFF
      if (version != 1 || count == 0 || count > AE2S_MAX_CHUNKS) return
      var at = AE2S_HEADER_BYTES
      repeat(count) {
        if (at + 4 > bytes.size) return
        val len = header.getInt(at)
        at += 4
        if (len < AE2D_HEADER_BYTES || len > AE2D_MAX_LIST_BYTES || len > bytes.size - at) return
        renderList(ByteBuffer.wrap(bytes, at, len).slice().order(ByteOrder.LITTLE_ENDIAN), canvas)
        at += len
      }
      return
    }
    renderList(ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN), canvas)
  }

  private fun renderList(buf: ByteBuffer, canvas: android.graphics.Canvas) {
    if (buf.remaining() < AE2D_HEADER_BYTES) return
    if (
      buf.get(0) != 0x41.toByte() ||
        buf.get(1) != 0x45.toByte() ||
        buf.get(2) != 0x32.toByte() ||
        buf.get(3) != 0x44.toByte()
    ) {
      return
    }
    buf.position(AE2D_HEADER_BYTES)

    val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    val currentPath = AndroidPath()
    val scratchMatrix = Matrix()
    val scratchRectF = RectF()

    var globalAlpha = 1.0f
    var blendMode = 0
    var fillColor = 0xFF00_0000.toInt()
    var fillShader: Shader? = null
    var strokeColor = 0xFF00_0000.toInt()
    var lineWidth = 1.0f
    var lineCap = Paint.Cap.BUTT
    var lineJoin = Paint.Join.MITER
    var miterLimit = 10.0f
    var dashEffect: DashPathEffect? = null
    var shadowBlur = 0.0f
    var shadowDx = 0.0f
    var shadowDy = 0.0f
    var shadowColor = 0

    val stateStack = ArrayDeque<Ae2dSavedPaintState>(8)
    val initialSaveCount = canvas.save()

    fun syncFillPaint() {
      fillPaint.shader = fillShader
      fillPaint.color =
        if (fillShader != null) {
          scaleArgbAlpha(0xFFFF_FFFF.toInt(), globalAlpha)
        } else {
          scaleArgbAlpha(fillColor, globalAlpha)
        }
      fillPaint.xfermode = xfermodeFor(blendMode)
      if ((shadowColor ushr 24) > 0 && (shadowBlur > 0f || shadowDx != 0f || shadowDy != 0f)) {
        fillPaint.setShadowLayer(shadowBlur.coerceAtLeast(0.1f), shadowDx, shadowDy, shadowColor)
      } else {
        fillPaint.clearShadowLayer()
      }
    }

    fun syncStrokePaint() {
      strokePaint.color = scaleArgbAlpha(strokeColor, globalAlpha)
      strokePaint.strokeWidth = lineWidth
      strokePaint.strokeCap = lineCap
      strokePaint.strokeJoin = lineJoin
      strokePaint.strokeMiter = miterLimit
      strokePaint.pathEffect = dashEffect
      strokePaint.xfermode = xfermodeFor(blendMode)
      if ((shadowColor ushr 24) > 0 && (shadowBlur > 0f || shadowDx != 0f || shadowDy != 0f)) {
        strokePaint.setShadowLayer(shadowBlur.coerceAtLeast(0.1f), shadowDx, shadowDy, shadowColor)
      } else {
        strokePaint.clearShadowLayer()
      }
    }

    try {
      while (buf.hasRemaining()) {
        val op = buf.get().toInt() and 0xFF
        when (op) {
          OP_SAVE -> {
            canvas.save()
            if (stateStack.size < 64) {
              stateStack.addLast(
                Ae2dSavedPaintState(
                  globalAlpha = globalAlpha,
                  blendMode = blendMode,
                  fillColor = fillColor,
                  fillShader = fillShader,
                  strokeColor = strokeColor,
                  lineWidth = lineWidth,
                  lineCap = lineCap,
                  lineJoin = lineJoin,
                  miterLimit = miterLimit,
                  pathEffect = dashEffect,
                  shadowBlur = shadowBlur,
                  shadowDx = shadowDx,
                  shadowDy = shadowDy,
                  shadowColor = shadowColor,
                )
              )
            }
          }

          OP_RESTORE -> {
            if (stateStack.isNotEmpty()) {
              canvas.restore()
              val s = stateStack.removeLast()
              globalAlpha = s.globalAlpha
              blendMode = s.blendMode
              fillColor = s.fillColor
              fillShader = s.fillShader
              strokeColor = s.strokeColor
              lineWidth = s.lineWidth
              lineCap = s.lineCap
              lineJoin = s.lineJoin
              miterLimit = s.miterLimit
              dashEffect = s.pathEffect
              shadowBlur = s.shadowBlur
              shadowDx = s.shadowDx
              shadowDy = s.shadowDy
              shadowColor = s.shadowColor
            }
          }

          OP_TRANSFORM -> {
            if (buf.remaining() < 24) return
            val a = buf.float
            val b = buf.float
            val c = buf.float
            val d = buf.float
            val e = buf.float
            val f = buf.float
            scratchMatrix.setValues(floatArrayOf(a, c, e, b, d, f, 0f, 0f, 1f))
            canvas.concat(scratchMatrix)
          }

          OP_TRANSLATE -> {
            if (buf.remaining() < 8) return
            val tx = buf.float
            val ty = buf.float
            canvas.translate(tx, ty)
          }

          OP_ROTATE -> {
            if (buf.remaining() < 4) return
            val rad = buf.float
            canvas.rotate(Math.toDegrees(rad.toDouble()).toFloat())
          }

          OP_SCALE -> {
            if (buf.remaining() < 8) return
            val sx = buf.float
            val sy = buf.float
            canvas.scale(sx, sy)
          }

          OP_SET_GLOBAL_ALPHA -> {
            if (buf.remaining() < 4) return
            globalAlpha = buf.float.coerceIn(0f, 1f)
          }

          OP_SET_BLEND_MODE -> {
            if (buf.remaining() < 1) return
            blendMode = buf.get().toInt() and 0xFF
          }

          OP_SET_FILL_COLOR -> {
            if (buf.remaining() < 4) return
            fillColor = buf.int
            fillShader = null
          }

          OP_SET_STROKE_COLOR -> {
            if (buf.remaining() < 4) return
            strokeColor = buf.int
          }

          OP_SET_FILL_LINEAR_GRADIENT -> {
            if (buf.remaining() < 17) return
            val x0 = buf.float
            val y0 = buf.float
            val x1 = buf.float
            val y1 = buf.float
            val count = buf.get().toInt() and 0xFF
            if (buf.remaining() < count * 8) return
            val positions = FloatArray(count)
            val colors = IntArray(count)
            for (i in 0 until count) {
              positions[i] = buf.float
              colors[i] = buf.int
            }
            if (count >= 2 && (x0 != x1 || y0 != y1)) {
              fillShader = LinearGradient(x0, y0, x1, y1, colors, positions, Shader.TileMode.CLAMP)
            } else if (count >= 1) {
              fillColor = colors[0]
              fillShader = null
            }
          }

          OP_SET_FILL_RADIAL_GRADIENT -> {
            if (buf.remaining() < 25) return
            buf.float // x0
            buf.float // y0
            buf.float // r0
            val x1 = buf.float
            val y1 = buf.float
            val r1 = buf.float
            val count = buf.get().toInt() and 0xFF
            if (buf.remaining() < count * 8) return
            val positions = FloatArray(count)
            val colors = IntArray(count)
            for (i in 0 until count) {
              positions[i] = buf.float
              colors[i] = buf.int
            }
            if (count >= 2 && r1 > 0f) {
              fillShader = RadialGradient(x1, y1, r1, colors, positions, Shader.TileMode.CLAMP)
            } else if (count >= 1) {
              fillColor = colors[0]
              fillShader = null
            }
          }

          OP_SET_LINE_STYLE -> {
            if (buf.remaining() < 10) return
            lineWidth = buf.float.coerceAtLeast(0f)
            val capCode = buf.get().toInt() and 0xFF
            val joinCode = buf.get().toInt() and 0xFF
            miterLimit = buf.float.coerceAtLeast(0f)
            lineCap =
              when (capCode) {
                1 -> Paint.Cap.ROUND
                2 -> Paint.Cap.SQUARE
                else -> Paint.Cap.BUTT
              }
            lineJoin =
              when (joinCode) {
                1 -> Paint.Join.ROUND
                2 -> Paint.Join.BEVEL
                else -> Paint.Join.MITER
              }
          }

          OP_SET_LINE_DASH -> {
            if (buf.remaining() < 5) return
            val phase = buf.float
            val count = buf.get().toInt() and 0xFF
            if (buf.remaining() < count * 4) return
            if (count == 0) {
              dashEffect = null
            } else {
              val raw = FloatArray(count) { buf.float.coerceAtLeast(0f) }
              val intervals = if (count % 2 == 0) raw else FloatArray(count * 2) { raw[it % count] }
              val sum = intervals.sum()
              dashEffect = if (sum > 0f) DashPathEffect(intervals, phase) else null
            }
          }

          OP_SET_SHADOW -> {
            if (buf.remaining() < 16) return
            shadowBlur = buf.float.coerceAtLeast(0f)
            shadowDx = buf.float
            shadowDy = buf.float
            shadowColor = buf.int
          }

          OP_BEGIN_PATH -> {
            currentPath.reset()
          }

          OP_MOVE_TO -> {
            if (buf.remaining() < 8) return
            currentPath.moveTo(buf.float, buf.float)
          }

          OP_LINE_TO -> {
            if (buf.remaining() < 8) return
            currentPath.lineTo(buf.float, buf.float)
          }

          OP_QUAD_TO -> {
            if (buf.remaining() < 16) return
            currentPath.quadTo(buf.float, buf.float, buf.float, buf.float)
          }

          OP_CUBIC_TO -> {
            if (buf.remaining() < 24) return
            currentPath.cubicTo(buf.float, buf.float, buf.float, buf.float, buf.float, buf.float)
          }

          OP_ARC -> {
            if (buf.remaining() < 21) return
            val cx = buf.float
            val cy = buf.float
            val r = buf.float
            val startAngle = buf.float
            val endAngle = buf.float
            val ccw = (buf.get().toInt() and 0xFF) != 0
            if (r > 0f) {
              val delta = abs(endAngle - startAngle)
              if (delta >= (Math.PI * 2.0 - 1e-4).toFloat()) {
                currentPath.addCircle(
                  cx,
                  cy,
                  r,
                  if (ccw) AndroidPath.Direction.CCW else AndroidPath.Direction.CW,
                )
              } else {
                scratchRectF.set(cx - r, cy - r, cx + r, cy + r)
                val startDeg = Math.toDegrees(startAngle.toDouble()).toFloat()
                var sweepRad = endAngle - startAngle
                if (!ccw && sweepRad < 0f) {
                  sweepRad += (Math.PI * 2.0).toFloat()
                } else if (ccw && sweepRad > 0f) {
                  sweepRad -= (Math.PI * 2.0).toFloat()
                }
                val sweepDeg = Math.toDegrees(sweepRad.toDouble()).toFloat()
                currentPath.arcTo(scratchRectF, startDeg, sweepDeg, false)
              }
            }
          }

          OP_CLOSE_PATH -> {
            currentPath.close()
          }

          OP_FILL -> {
            if (buf.remaining() < 1) return
            val evenodd = (buf.get().toInt() and 0xFF) != 0
            currentPath.fillType =
              if (evenodd) AndroidPath.FillType.EVEN_ODD else AndroidPath.FillType.WINDING
            syncFillPaint()
            canvas.drawPath(currentPath, fillPaint)
          }

          OP_STROKE -> {
            syncStrokePaint()
            canvas.drawPath(currentPath, strokePaint)
          }

          OP_CLIP -> {
            if (buf.remaining() < 1) return
            val evenodd = (buf.get().toInt() and 0xFF) != 0
            currentPath.fillType =
              if (evenodd) AndroidPath.FillType.EVEN_ODD else AndroidPath.FillType.WINDING
            canvas.clipPath(currentPath)
          }

          OP_CLEAR_RECT -> {
            if (buf.remaining() < 16) return
            val x = buf.float
            val y = buf.float
            val w = buf.float
            val h = buf.float
            canvas.drawRect(x, y, x + w, y + h, clearPaint)
          }

          OP_FILL_RECT -> {
            if (buf.remaining() < 16) return
            val x = buf.float
            val y = buf.float
            val w = buf.float
            val h = buf.float
            syncFillPaint()
            canvas.drawRect(x, y, x + w, y + h, fillPaint)
          }

          OP_STROKE_RECT -> {
            if (buf.remaining() < 16) return
            val x = buf.float
            val y = buf.float
            val w = buf.float
            val h = buf.float
            syncStrokePaint()
            canvas.drawRect(x, y, x + w, y + h, strokePaint)
          }

          OP_FILL_ROUND_RECT -> {
            if (buf.remaining() < 24) return
            val x = buf.float
            val y = buf.float
            val w = buf.float
            val h = buf.float
            val rx = buf.float
            val ry = buf.float
            syncFillPaint()
            canvas.drawRoundRect(x, y, x + w, y + h, rx, ry, fillPaint)
          }

          OP_FILL_TEXT -> {
            if (buf.remaining() < 17) return
            val x = buf.float
            val y = buf.float
            val fontSize = buf.float
            val weight = buf.short.toInt() and 0xFFFF
            val align = buf.get().toInt() and 0xFF
            val byteLen = buf.short.toInt() and 0xFFFF
            if (buf.remaining() < byteLen) return
            val strBytes = ByteArray(byteLen)
            buf.get(strBytes)
            val text = String(strBytes, Charsets.UTF_8)
            if (text.isNotEmpty()) {
              syncFillPaint()
              textPaint.color = fillPaint.color
              textPaint.shader = fillPaint.shader
              textPaint.textSize = fontSize.coerceAtLeast(1f)
              textPaint.isFakeBoldText = weight >= 600
              textPaint.textAlign =
                when (align) {
                  1 -> Paint.Align.CENTER
                  2 -> Paint.Align.RIGHT
                  else -> Paint.Align.LEFT
                }
              canvas.drawText(text, x, y, textPaint)
            }
          }

          else -> return
        }
      }
    } finally {
      canvas.restoreToCount(initialSaveCount)
    }
  }
}

/**
 * Checks whether a [ClientSvgElement] hierarchy uses features beyond the basic static shape subset
 * (`<defs>`, gradients, `<clipPath>`, `<text>`, `<g>`, `<animate>`, `<animateTransform>`,
 * transforms, opacity, dashes, or non-const/non-simple-state CEL expressions).
 */
internal fun svgElementNeedsAe2d(el: ClientSvgElement, isAnimated: Boolean): Boolean {
  if (isAnimated) return true
  if (el.hitRegions.isNotEmpty() && el.viewBox.isNotBlank()) return true

  fun walk(node: ClientSvgElement): Boolean {
    if (node.needsAe2dAttributes) return true
    when (node.type) {
      SvgElementType.SVG_ELEMENT_TYPE_DEFS,
      SvgElementType.SVG_ELEMENT_TYPE_LINEAR_GRADIENT,
      SvgElementType.SVG_ELEMENT_TYPE_RADIAL_GRADIENT,
      SvgElementType.SVG_ELEMENT_TYPE_STOP,
      SvgElementType.SVG_ELEMENT_TYPE_CLIP_PATH,
      SvgElementType.SVG_ELEMENT_TYPE_TEXT,
      SvgElementType.SVG_ELEMENT_TYPE_TSPAN,
      SvgElementType.SVG_ELEMENT_TYPE_ANIMATE,
      SvgElementType.SVG_ELEMENT_TYPE_ANIMATE_TRANSFORM,
      SvgElementType.SVG_ELEMENT_TYPE_G,
      SvgElementType.SVG_ELEMENT_TYPE_POLYLINE,
      SvgElementType.SVG_ELEMENT_TYPE_POLYGON -> return true
      else -> {}
    }
    if (node.hasFill() && node.fill.hasConstExpr() && node.fill.constExpr.hasStringValue()) {
      if (node.fill.constExpr.stringValue.contains("url(")) return true
    }
    for (child in node.childrenList) {
      if (walk(child)) return true
    }
    return false
  }

  return walk(el)
}

/**
 * Whether the system asks for reduced motion: Settings > Accessibility > Remove animations, which
 * sets `ANIMATOR_DURATION_SCALE` to 0 (the Android counterpart of the web's
 * `prefers-reduced-motion: reduce`). Updates live when the setting changes.
 *
 * An animated canvas or SVG then draws one still frame at `t = 0`, as on the web, and runs no frame
 * loop -- which also lets Compose go idle (tests rely on that; see FlexLayoutBoundsTest).
 */
@Composable
internal fun rememberSystemReducedMotion(): Boolean {
  val resolver = LocalContext.current.contentResolver
  fun read(): Boolean =
    try {
      Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    } catch (_: RuntimeException) {
      false
    }
  var reduced by remember(resolver) { mutableStateOf(read()) }
  DisposableEffect(resolver) {
    val observer =
      object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) {
          reduced = read()
        }
      }
    val uri = Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE)
    try {
      resolver.registerContentObserver(uri, false, observer)
    } catch (_: RuntimeException) {}
    onDispose {
      try {
        resolver.unregisterContentObserver(observer)
      } catch (_: RuntimeException) {}
    }
  }
  return reduced
}

/**
 * Draws an `AE2D` display list into its own transparent surface, as a web `<canvas>` (or `<svg>`)
 * is: `clearRect` (PorterDuff CLEAR) and blend modes then composite against the canvas's own pixels
 * instead of punching through to the window behind it, which shows black.
 */
private val Ae2dSurfaceModifier =
  Modifier.graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)

/**
 * Frame pacing and redraw rules of a `<canvas>` (`Canvas2DConfig.animate` / `target_fps` /
 * `watch_keys`), as the web runtime applies them (`client/web/runtime/src/plugins/canvas2d.ts`).
 * Mirrors iOS `Canvas2DFramePacing` (Canvas2D.swift).
 */
internal object Canvas2DFramePacing {
  /**
   * The shortest interval, in nanoseconds, between two drawn frames of an animating canvas capped
   * at [targetFps]; 0 (draw on every vsync) when [targetFps] is 0, the platform default.
   *
   * A quarter-interval of slack: vsync timestamps jitter, so at targetFps = 120 on a 120 Hz panel
   * about half the frames arrive a hair under 8,333,333 ns apart. Without slack those were skipped
   * and the canvas ran at 60 fps (found by CanvasScreenJankBenchmark).
   */
  fun minFrameIntervalNanos(targetFps: Int): Long =
    if (targetFps > 0) (1_000_000_000L / targetFps) * 3 / 4 else 0L

  /**
   * Whether a vsync [elapsedNanos] after the last drawn frame draws a new one at [targetFps]. The
   * first frame always draws; every other vsync that comes too early is skipped.
   */
  fun isFrameDue(elapsedNanos: Long, targetFps: Int, isFirstFrame: Boolean): Boolean {
    val minInterval = minFrameIntervalNanos(targetFps)
    return isFirstFrame || minInterval == 0L || elapsedNanos >= minInterval
  }

  /** [key] without the `state.` / `props.` scope prefix an expression path may carry. */
  fun normalizeKey(key: String): String =
    when {
      key.startsWith("state.") -> key.substring("state.".length)
      key.startsWith("props.") -> key.substring("props.".length)
      else -> key
    }

  /**
   * Whether a write to state [changedKey] redraws a canvas that does not animate and watches
   * [watchKeys]: a watched key, a path into one, or a key containing one. A canvas with no watch
   * keys redraws on every write, as on the web.
   */
  fun watchesKey(watchKeys: List<String>, changedKey: String): Boolean {
    if (watchKeys.isEmpty()) return true
    val key = normalizeKey(changedKey)
    return watchKeys.any { raw ->
      val watched = normalizeKey(raw)
      watched == key || key.startsWith("$watched.") || watched.startsWith("$key.")
    }
  }
}

/**
 * 120Hz Choreographer-driven Compose `<canvas>` component backed by the Rust `Canvas2DEncoder` and
 * [Ae2dCanvasPlayer].
 *
 * `canvas_2d.draw_fn` names the script function the core runs for each frame; a canvas without one
 * draws nothing and runs no frame loop. With `animate` the canvas redraws on every vsync, skipping
 * frames to stay at or under `target_fps` ([Canvas2DFramePacing.isFrameDue]); without it, it
 * redraws only when a state key in `watch_keys` changes ([Canvas2DFramePacing.watchesKey]) or the
 * pointer moves. Mirrors iOS `Canvas2DView`.
 */
@Composable
internal fun Canvas2D(node: UpbNode, layoutModifier: Modifier, context: ComposeComponentContext) {
  val vp = LocalViewportHandle.current
  val density = LocalDensity.current.density
  val nodeVersion = context.viewportState.versionOf(node.handle).intValue
  val info = remember(vp, node.handle, nodeVersion) { node.canvas2DInfo(vp) }
  val intrinsicW = if (info.width > 0f) info.width else 300f
  val intrinsicH = if (info.height > 0f) info.height else 150f
  val reducedMotion = rememberSystemReducedMotion()
  val isTrusted = context.viewportState.isTrusted
  val drawFn = remember(vp, node.handle, nodeVersion) { node.canvas2dDrawFn(vp) }
  val hasDrawFn = drawFn.isNotEmpty()
  val animate = remember(vp, node.handle, nodeVersion) { node.canvas2dAnimate(vp) }
  // Under reduced motion an animated canvas is drawn once, still, at t = 0.
  val isAnimated = hasDrawFn && animate && !reducedMotion
  val targetFps = remember(vp, node.handle, nodeVersion) { node.canvas2dTargetFps(vp) }
  // The store keys the draw function reads, as this route's trust maps them.
  val watchKeys =
    remember(vp, node.handle, nodeVersion, isTrusted) {
      val keys = ArrayList<String>()
      node.forEachCanvas2dWatchKeys(vp) { i ->
        val raw = node.canvas2dWatchKeys(vp, i)
        if (raw.isNotEmpty()) keys.add(StateStore.controlReadKey(raw, isTrusted))
      }
      keys
    }

  var frameTick by remember { mutableLongStateOf(0L) }
  var tSec by remember { mutableDoubleStateOf(0.0) }
  var dtSec by remember { mutableDoubleStateOf(0.0) }
  var pointerX by remember { mutableDoubleStateOf(-1.0) }
  var pointerY by remember { mutableDoubleStateOf(-1.0) }
  var pointerDown by remember { mutableStateOf(false) }

  if (reducedMotion) {
    LaunchedEffect(node.handle) {
      tSec = 0.0
      dtSec = 0.0
      frameTick++
    }
  }
  if (isAnimated) {
    DisposableEffect(node.handle) {
      upbSetCanvasAnimating(true)
      onDispose { upbSetCanvasAnimating(false) }
    }
    // Keyed on the draw function too: switching it restarts the canvas clock at t = 0.
    LaunchedEffect(node.handle, targetFps, drawFn) {
      var startNanos = 0L
      var lastNanos = 0L
      var drewFirstFrame = false
      while (true) {
        withFrameNanos { nowNanos ->
          if (startNanos == 0L) {
            startNanos = nowNanos
            lastNanos = nowNanos
          }
          val elapsed = nowNanos - lastNanos
          if (Canvas2DFramePacing.isFrameDue(elapsed, targetFps, !drewFirstFrame)) {
            drewFirstFrame = true
            tSec = (nowNanos - startNanos).toDouble() / 1_000_000_000.0
            dtSec = if (elapsed > 0L) elapsed.toDouble() / 1_000_000_000.0 else 1.0 / 120.0
            lastNanos = nowNanos
            frameTick++
          }
        }
        if (targetFps in 1..59) {
          delay((1000L / targetFps).coerceAtLeast(1L))
        }
      }
    }
  } else if (hasDrawFn) {
    // A still canvas redraws when a state key it watches changes. Writes may land on any thread
    // and in bursts, so they are coalesced into one redraw on the main thread.
    val stateStore = context.stateStore
    DisposableEffect(stateStore, watchKeys) {
      val mainHandler = Handler(Looper.getMainLooper())
      val redrawPending = java.util.concurrent.atomic.AtomicBoolean(false)
      val listener =
        object : StateStore.StateChangeListener {
          override fun onStateChanged(key: String, value: String) {
            if (!Canvas2DFramePacing.watchesKey(watchKeys, key)) return
            if (redrawPending.compareAndSet(false, true)) {
              mainHandler.post {
                redrawPending.set(false)
                frameTick++
              }
            }
          }
        }
      stateStore.registerListener(listener)
      onDispose { stateStore.removeListener(listener) }
    }
  }

  val pointerEventsNone = node.isPointerEventsNone(vp)
  val pointerModifier =
    if (pointerEventsNone) {
      Modifier
    } else {
      Modifier.pointerInput(node.handle) {
        awaitPointerEventScope {
          while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val change = event.changes.firstOrNull()
            if (change != null) {
              pointerX = change.position.x.toDouble() / density.toDouble()
              pointerY = change.position.y.toDouble() / density.toDouble()
              pointerDown = change.pressed
              if (!isAnimated) {
                frameTick++
              }
            }
          }
        }
      }
    }

  Canvas(
    modifier =
      layoutModifier
        .defaultMinSize(minWidth = intrinsicW.dp, minHeight = intrinsicH.dp)
        .then(Ae2dSurfaceModifier)
        .then(pointerModifier)
  ) {
    // Read frameTick so Compose invalidates only this DrawScope on each 120Hz tick. Without a
    // draw function there is no frame to ask the core for.
    val currentTick = frameTick
    if (currentTick >= 0L && vp != 0L && hasDrawFn) {
      val logicalW =
        if (size.width > 0f) (size.width / density).toDouble() else intrinsicW.toDouble()
      val logicalH =
        if (size.height > 0f) (size.height / density).toDouble() else intrinsicH.toDouble()
      val ae2dBytes =
        node.evalCanvasDisplayList(
          vp = vp,
          width = logicalW,
          height = logicalH,
          dpr = density.toDouble(),
          tSec = tSec,
          dtSec = dtSec,
          pointerX = pointerX,
          pointerY = pointerY,
          pointerDown = pointerDown,
          isTrusted = isTrusted,
        )
      if (ae2dBytes != null && ae2dBytes.size >= AE2D_HEADER_BYTES) {
        val native = drawContext.canvas.nativeCanvas
        val saveCount = native.save()
        try {
          native.scale(density, density)
          Ae2dCanvasPlayer.render(ae2dBytes, native)
        } finally {
          native.restoreToCount(saveCount)
        }
      }
    }
  }
}

/**
 * Per-SVG playback bookkeeping across frames: whether `onAnimationComplete` already fired for the
 * current completion edge, and whether the core last reported `"stopped"` (so the next play
 * restarts the playback clock from 0).
 */
private class SvgPlaybackTracker(
  var fired: Boolean = false,
  var stopped: Boolean = false,
  /** The header's loop counter at the last frame; -1 before the first one. */
  var loops: Int = -1,
)

/**
 * 120Hz Choreographer-driven / enhanced `<svg>` component backed by the Rust `compile_svg_to_ae2d`
 * compiler and [Ae2dCanvasPlayer].
 */
@Composable
internal fun AnimatedSvgCanvas(
  node: UpbNode,
  layoutModifier: Modifier,
  context: ComposeComponentContext? = null,
) {
  val env = context?.leanEnv
  val vp = env?.vp ?: LocalViewportHandle.current
  val density = LocalDensity.current.density
  val nodeVersion = context?.viewportState?.versionOf(node.handle)?.intValue ?: 0
  val animInfo = remember(vp, node.handle, nodeVersion) { node.svgAnimationInfo(vp) }
  val reducedMotion = rememberSystemReducedMotion()
  // Under reduced motion an animated SVG is drawn once, still, at t = 0.
  val isAnimated = animInfo.isAnimated && !reducedMotion
  val targetFps = animInfo.targetFps
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val coroutineScope = env?.coroutineScope ?: androidx.compose.runtime.rememberCoroutineScope()
  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val androidContext = LocalContext.current
  val playback = remember(node.handle) { SvgPlaybackTracker() }

  var frameTick by remember { mutableLongStateOf(0L) }
  var tSec by remember { mutableDoubleStateOf(0.0) }
  var dtSec by remember { mutableDoubleStateOf(0.0) }
  var pointerX by remember { mutableDoubleStateOf(-1.0) }
  var pointerY by remember { mutableDoubleStateOf(-1.0) }
  var pointerDown by remember { mutableStateOf(false) }

  if (reducedMotion) {
    LaunchedEffect(node.handle) {
      tSec = 0.0
      dtSec = 0.0
      frameTick++
    }
  }
  if (isAnimated) {
    LaunchedEffect(node.handle, targetFps) {
      var startNanos = 0L
      var lastNanos = 0L
      // The playback resumes where it froze (pause / offscreen), or from 0 after "stopped"
      // (STATE_SEMANTICS.md §16).
      val baseSec = if (playback.stopped) 0.0 else tSec
      playback.stopped = false
      // A quarter-interval of slack: vsync timestamps jitter, so at targetFps = 120 on a 120 Hz
      // panel about half the frames arrive a hair under 8,333,333 ns apart. Without slack those
      // were skipped and the canvas ran at 60 fps (found by CanvasScreenJankBenchmark).
      val minFrameNanos = if (targetFps > 0) (1_000_000_000L / targetFps) * 3 / 4 else 0L
      while (true) {
        withFrameNanos { nowNanos ->
          if (startNanos == 0L) {
            startNanos = nowNanos
            lastNanos = nowNanos
          }
          val elapsed = nowNanos - lastNanos
          if (minFrameNanos == 0L || elapsed >= minFrameNanos || frameTick == 0L) {
            tSec = baseSec + (nowNanos - startNanos).toDouble() / 1_000_000_000.0
            dtSec = if (elapsed > 0L) elapsed.toDouble() / 1_000_000_000.0 else 1.0 / 120.0
            lastNanos = nowNanos
            frameTick++
          }
        }
        if (targetFps in 1..59) {
          delay((1000L / targetFps).coerceAtLeast(1L))
        }
      }
    }
  }

  val pointerEventsNone = node.isPointerEventsNone(vp)
  val pointerModifier =
    if (pointerEventsNone) {
      Modifier
    } else {
      Modifier.pointerInput(node.handle) {
        awaitPointerEventScope {
          while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val change = event.changes.firstOrNull()
            if (change != null) {
              pointerX = change.position.x.toDouble() / density.toDouble()
              pointerY = change.position.y.toDouble() / density.toDouble()
              pointerDown = change.pressed
              if (!isAnimated) {
                frameTick++
              }
            }
          }
        }
      }
    }

  Canvas(modifier = layoutModifier.then(Ae2dSurfaceModifier).then(pointerModifier)) {
    val currentTick = frameTick
    val currentVersion = context?.viewportState?.versionOf(node.handle)?.intValue ?: 0
    if (currentTick >= 0L && currentVersion >= 0 && vp != 0L) {
      val logicalW = if (size.width > 0f) (size.width / density) else 100f
      val logicalH = if (size.height > 0f) (size.height / density) else 100f
      val isTrusted = context?.viewportState?.isTrusted ?: true
      val ae2dBytes =
        node.evalSvgDisplayList(
          vp = vp,
          targetWidth = logicalW,
          targetHeight = logicalH,
          tSec = tSec,
          dtSec = dtSec,
          pointerX = pointerX,
          pointerY = pointerY,
          pointerDown = pointerDown,
          isTrusted = isTrusted,
        )
      if (ae2dBytes != null && ae2dBytes.size >= AE2D_HEADER_BYTES) {
        val native = drawContext.canvas.nativeCanvas
        val saveCount = native.save()
        try {
          native.scale(density, density)
          Ae2dCanvasPlayer.render(ae2dBytes, native)
        } finally {
          native.restoreToCount(saveCount)
        }
        // In an `AE2S` multi-chunk scene, chunk 0's `AE2D` header starts at byte 12 (8B AE2S
        // header + 4B chunk0 length).
        val flagsBase =
          if (
            ae2dBytes[0] == 0x41.toByte() &&
              ae2dBytes[1] == 0x45.toByte() &&
              ae2dBytes[2] == 0x32.toByte() &&
              ae2dBytes[3] == 0x53.toByte()
          ) {
            12 + 6
          } else {
            6
          }
        if (flagsBase + 1 < ae2dBytes.size) {
          val flagsLo = ae2dBytes[flagsBase].toInt() and 0xFF
          val flagsHi = ae2dBytes[flagsBase + 1].toInt() and 0xFF
          val completed = (flagsLo and 0x02) != 0
          val playing = (flagsLo and 0x04) != 0
          if ((flagsLo and 0x08) != 0) playback.stopped = true
          // A finished pass of a looping animation bumps the header's loop counter (bits 4..7);
          // a finite one raises COMPLETED once (STATE_SEMANTICS.md §16).
          val loops = (flagsLo shr 4) and 0x0F
          val loopEnded = playback.loops >= 0 && loops != playback.loops && (flagsLo and 0x08) == 0
          playback.loops = loops
          val completedEdge = completed && !playback.fired
          if (!completed) playback.fired = false
          if (completedEdge || loopEnded) {
            if (completed) playback.fired = true
            if (context != null) {
              val completeAction =
                node.findProtoAction(
                  vp,
                  "onAnimationComplete",
                  viewportState = context.viewportState,
                )
              if (completeAction != null) {
                val progress = (flagsHi.toDouble() / 200.0).coerceIn(0.0, 1.0)
                val nodeId = node.id(vp)
                coroutineScope.launch {
                  handleProtoAction(
                    action = completeAction,
                    stateStore = context.stateStore,
                    viewportState = context.viewportState,
                    scope = coroutineScope,
                    navigationListener = context.navigationListener,
                    layoutCache = context.layoutCache,
                    namespace = activeNamespace,
                    context = androidContext,
                    onStateChanged = onStateChanged,
                    actionKey = "$nodeId:onAnimationComplete",
                    userInitiated = false,
                    event = InteractionEvent.of("progress" to progress, "playing" to playing),
                  )
                }
              }
            }
          }
        }
      }
    }
  }
}
