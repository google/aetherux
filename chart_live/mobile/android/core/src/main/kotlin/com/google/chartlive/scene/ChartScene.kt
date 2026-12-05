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

package com.google.chartlive.scene

import java.nio.ByteBuffer
import java.nio.ByteOrder

/** A color: `0xAARRGGBB`, with the theme token it came from (`mermaid-node-bg`), if any. */
data class Paint(val argb: Int, val token: String?)

/** One absolute path segment; arcs are already cubics. */
sealed interface Segment {
  data class MoveTo(val x: Float, val y: Float) : Segment

  data class LineTo(val x: Float, val y: Float) : Segment

  data class QuadTo(val x1: Float, val y1: Float, val x: Float, val y: Float) : Segment

  data class CubicTo(
    val x1: Float,
    val y1: Float,
    val x2: Float,
    val y2: Float,
    val x: Float,
    val y: Float,
  ) : Segment

  data object Close : Segment
}

/** Horizontal text alignment around the anchor point. */
enum class TextAnchor {
  START,
  MIDDLE,
  END,
}

/** A drawing primitive, in scene units. */
sealed interface SceneItem {
  val id: String

  data class Rect(
    override val id: String,
    val x: Float,
    val y: Float,
    val width: Float,
    val height: Float,
    val radius: Float,
    val fill: Paint?,
    val stroke: Paint?,
    val strokeWidth: Float,
  ) : SceneItem

  data class Line(
    override val id: String,
    val x1: Float,
    val y1: Float,
    val x2: Float,
    val y2: Float,
    val stroke: Paint?,
    val width: Float,
    val dash: FloatArray,
  ) : SceneItem

  data class Circle(
    override val id: String,
    val cx: Float,
    val cy: Float,
    val r: Float,
    val fill: Paint?,
    val stroke: Paint?,
    val strokeWidth: Float,
  ) : SceneItem

  data class Path(
    override val id: String,
    val fill: Paint?,
    val stroke: Paint?,
    val strokeWidth: Float,
    val dash: FloatArray,
    val roundCap: Boolean,
    val roundJoin: Boolean,
    val segments: List<Segment>,
  ) : SceneItem

  data class Text(
    override val id: String,
    val x: Float,
    val y: Float,
    val size: Float,
    val weight: Int,
    val anchor: TextAnchor,
    val italic: Boolean,
    val underline: Boolean,
    /** Degrees clockwise around `(x, y)`, or null. */
    val rotate: Float?,
    val fill: Paint?,
    val text: String,
    val family: String,
  ) : SceneItem
}

/**
 * A tappable region: what the author called it and where it is, in scene units.
 *
 * The bounds are always set (they are the accessibility frame). Non-rectangular targets (pie
 * slices, diamonds) also carry an exact outline, following `chart-scene/src/hit.rs`.
 */
data class HitTarget(
  /** `node`, `subgraph`, `participant`, `message`, `state`, `class`, `entity`, `slice`, ... */
  val kind: String,
  /** The id the author wrote (`Client`). */
  val id: String,
  val label: String,
  val x: Float,
  val y: Float,
  val width: Float,
  val height: Float,
  /** From `click Id callback`. */
  val callback: String? = null,
  /** From `click Id "tooltip"`. */
  val tooltip: String? = null,
  /**
   * The exact outline as `[x0, y0, x1, y1, ...]`: a closed polygon (3+ vertices), or with a
   * positive [strokeSlop] an open polyline (2+ vertices). Empty when the bounds are the shape.
   */
  val polygon: List<Float> = emptyList(),
  /** When positive, [polygon] is an open polyline that hits within this distance. */
  val strokeSlop: Float = 0f,
  /** An edge's source node id (`[*]` for a state diagram's start or end); null otherwise. */
  val from: String? = null,
  /** An edge's target node id. */
  val to: String? = null,
) {
  private val isPolyline: Boolean
    get() = strokeSlop > 0f && polygon.size >= 4 && polygon.size % 2 == 0

  private val isPolygon: Boolean
    get() = !(strokeSlop > 0f) && polygon.size >= 6 && polygon.size % 2 == 0

  /** Whether `(px, py)` hits: inside the bounds, then inside the outline if there is one. */
  fun contains(px: Float, py: Float): Boolean {
    if (!(px >= x && px <= x + width && py >= y && py <= y + height)) return false
    return when {
      isPolyline -> nearPolyline(px, py)
      isPolygon -> inPolygon(px, py)
      else -> true
    }
  }

  /** Its size for choosing among overlapping targets: outline area, else `width * height`. */
  val area: Float
    get() {
      val a =
        when {
          isPolyline -> polylineLength() * 2f * strokeSlop
          isPolygon -> polygonArea()
          else -> 0f
        }
      return if (a > 0f) a else width * height
    }

  /** The even-odd rule, casting a ray toward +x. */
  private fun inPolygon(px: Float, py: Float): Boolean {
    val n = polygon.size / 2
    var inside = false
    var j = n - 1
    for (i in 0 until n) {
      val xi = polygon[2 * i]
      val yi = polygon[2 * i + 1]
      val xj = polygon[2 * j]
      val yj = polygon[2 * j + 1]
      if ((yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi) inside = !inside
      j = i
    }
    return inside
  }

  private fun nearPolyline(px: Float, py: Float): Boolean {
    val slop2 = strokeSlop * strokeSlop
    for (i in 0 until polygon.size / 2 - 1) {
      val x1 = polygon[2 * i]
      val y1 = polygon[2 * i + 1]
      val dx = polygon[2 * i + 2] - x1
      val dy = polygon[2 * i + 3] - y1
      val len2 = dx * dx + dy * dy
      val t = if (len2 > 0f) (((px - x1) * dx + (py - y1) * dy) / len2).coerceIn(0f, 1f) else 0f
      val qx = x1 + t * dx - px
      val qy = y1 + t * dy - py
      if (qx * qx + qy * qy <= slop2) return true
    }
    return false
  }

  private fun polygonArea(): Float {
    val n = polygon.size / 2
    var twice = 0f
    var j = n - 1
    for (i in 0 until n) {
      twice += polygon[2 * j] * polygon[2 * i + 1] - polygon[2 * i] * polygon[2 * j + 1]
      j = i
    }
    return kotlin.math.abs(twice / 2f)
  }

  private fun polylineLength(): Float {
    var len = 0f
    for (i in 0 until polygon.size / 2 - 1) {
      len +=
        kotlin.math.hypot(
          polygon[2 * i + 2] - polygon[2 * i],
          polygon[2 * i + 3] - polygon[2 * i + 1],
        )
    }
    return len
  }

  /** Whether it groups other targets (taps prefer what is inside). */
  val isGroup: Boolean
    get() = kind == "subgraph"

  /** Tap priority: nodes (and everything else) 0, edges 1, groups 2; lower wins. */
  val rank: Int
    get() =
      when (kind) {
        "edge" -> 1
        "subgraph" -> 2
        else -> 0
      }
}

/** A decoded `CL2D` scene: size, viewBox, primitives and hit index. */
class ChartScene(
  val width: Float,
  val height: Float,
  /** `[minX, minY, width, height]`. */
  val viewBox: FloatArray,
  val items: List<SceneItem>,
  val hits: List<HitTarget>,
) {
  /**
   * The target at scene point `(x, y)`: nodes beat edges beat groups, then the smallest (by outline
   * area), then the last (topmost in paint order).
   */
  fun hitTest(x: Float, y: Float): HitTarget? {
    var best: HitTarget? = null
    for (h in hits) {
      if (!h.contains(x, y)) continue
      val b = best
      val keep = b != null && (b.rank < h.rank || b.rank == h.rank && b.area < h.area)
      if (!keep) best = h
    }
    return best
  }

  companion object {
    private const val NONE = -1 // 0xFFFF_FFFF
    /** The `CL2D` version this decoder follows; it also reads versions 1 and 2. */
    const val VERSION = 3

    /** Decodes `CL2D` (see `chart-scene/src/cl2d.rs`); throws [Cl2dException] if malformed. */
    fun decode(bytes: ByteArray): ChartScene = Reader(bytes).scene()
  }
}

/** A `CL2D` buffer could not be read. */
class Cl2dException(message: String, cause: Throwable? = null) :
  IllegalArgumentException(message, cause)

private class Reader(bytes: ByteArray) {
  private val b: ByteBuffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
  private var strings: Array<String> = emptyArray()

  private fun need(n: Int) {
    if (n < 0 || b.remaining() < n) throw Cl2dException("CL2D buffer is truncated")
  }

  private fun u8(): Int {
    need(1)
    return b.get().toInt() and 0xFF
  }

  private fun u16(): Int {
    need(2)
    return b.short.toInt() and 0xFFFF
  }

  private fun i32(): Int {
    need(4)
    return b.int
  }

  private fun count(): Int {
    val n = i32()
    // Every counted thing takes at least one byte: a larger count is corrupt.
    if (n < 0 || n > b.remaining()) throw Cl2dException("CL2D buffer is truncated")
    return n
  }

  private fun f32(): Float {
    need(4)
    return b.float
  }

  private fun str(): String {
    val i = i32()
    if (i < 0 || i >= strings.size) throw Cl2dException("CL2D string index out of range")
    return strings[i]
  }

  private fun optStr(): String? {
    val i = i32()
    if (i == -1) return null
    if (i < 0 || i >= strings.size) throw Cl2dException("CL2D string index out of range")
    return strings[i]
  }

  private fun paint(): Paint? {
    if (u8() == 0) return null
    val argb = i32()
    return Paint(argb, optStr())
  }

  private fun dash(): FloatArray {
    val n = u8()
    return FloatArray(n) { f32() }
  }

  fun scene(): ChartScene {
    need(4)
    val magic = ByteArray(4).also { b.get(it) }
    if (String(magic, Charsets.US_ASCII) != "CL2D") throw Cl2dException("not a CL2D buffer")
    val version = u16()
    if (version !in 1..ChartScene.VERSION) {
      throw Cl2dException("CL2D version $version is not supported")
    }
    u16() // flags
    val width = f32()
    val height = f32()
    val viewBox = FloatArray(4) { f32() }
    strings =
      Array(count()) {
        val len = count()
        val bytes = ByteArray(len).also { b.get(it) }
        val decoder = Charsets.UTF_8.newDecoder()
        try {
          decoder.decode(ByteBuffer.wrap(bytes)).toString()
        } catch (e: java.nio.charset.CharacterCodingException) {
          throw Cl2dException("CL2D string is not UTF-8", e)
        }
      }
    val items = List(count()) { item() }
    val hits =
      List(count()) {
        val kind = str()
        val id = str()
        val label = str()
        var hit = HitTarget(kind, id, label, f32(), f32(), f32(), f32(), optStr(), optStr())
        if (version >= 2) {
          val slop = f32()
          val n = u16()
          // Each float takes four bytes: a larger count is corrupt.
          need(4 * n)
          hit = hit.copy(polygon = List(n) { f32() }, strokeSlop = slop)
        }
        if (version >= 3) {
          val from = optStr()
          hit = hit.copy(from = from, to = optStr())
        }
        hit
      }
    return ChartScene(width, height, viewBox, items, hits)
  }

  private fun item(): SceneItem {
    val tag = u8()
    val id = str()
    return when (tag) {
      1 -> SceneItem.Rect(id, f32(), f32(), f32(), f32(), f32(), paint(), paint(), f32())
      2 -> SceneItem.Line(id, f32(), f32(), f32(), f32(), paint(), f32(), dash())
      3 -> SceneItem.Circle(id, f32(), f32(), f32(), paint(), paint(), f32())
      4 -> {
        val fill = paint()
        val stroke = paint()
        val width = f32()
        val dash = dash()
        val caps = u8()
        val segments = List(count()) { segment() }
        SceneItem.Path(id, fill, stroke, width, dash, caps and 1 != 0, caps and 2 != 0, segments)
      }
      5 -> {
        val x = f32()
        val y = f32()
        val size = f32()
        val weight = u16()
        val anchor = TextAnchor.entries.getOrElse(u8()) { TextAnchor.START }
        val style = u8()
        val rotate = f32()
        val fill = paint()
        SceneItem.Text(
          id = id,
          x = x,
          y = y,
          size = size,
          weight = weight,
          anchor = anchor,
          italic = style and 1 != 0,
          underline = style and 2 != 0,
          rotate = if (style and 4 != 0) rotate else null,
          fill = fill,
          text = str(),
          family = str(),
        )
      }
      else -> throw Cl2dException("unknown CL2D item tag $tag")
    }
  }

  private fun segment(): Segment =
    when (val op = u8()) {
      1 -> Segment.MoveTo(f32(), f32())
      2 -> Segment.LineTo(f32(), f32())
      3 -> Segment.QuadTo(f32(), f32(), f32(), f32())
      4 -> Segment.CubicTo(f32(), f32(), f32(), f32(), f32(), f32())
      5 -> Segment.Close
      else -> throw Cl2dException("unknown CL2D path op $op")
    }
}

/**
 * Maps between a view and a scene drawn into it: fit-to-view (centered, never upscaled past
 * [maxFitScale]) times the user's zoom, plus the user's pan in view pixels.
 */
data class Viewport(
  val viewWidth: Float,
  val viewHeight: Float,
  val viewBox: FloatArray,
  val zoom: Float = 1f,
  val panX: Float = 0f,
  val panY: Float = 0f,
  val maxFitScale: Float = Float.MAX_VALUE,
) {
  /** View pixels per scene unit. */
  val scale: Float
    get() {
      val fit = minOf(viewWidth / viewBox[2], viewHeight / viewBox[3], maxFitScale)
      return if (fit.isFinite() && fit > 0f) fit * zoom else zoom
    }

  /** Where scene `(minX, minY)` lands in the view. */
  val originX: Float
    get() = (viewWidth - viewBox[2] * scale) / 2f + panX

  val originY: Float
    get() = (viewHeight - viewBox[3] * scale) / 2f + panY

  fun toScene(vx: Float, vy: Float): Pair<Float, Float> =
    Pair(viewBox[0] + (vx - originX) / scale, viewBox[1] + (vy - originY) / scale)

  fun toView(sx: Float, sy: Float): Pair<Float, Float> =
    Pair(originX + (sx - viewBox[0]) * scale, originY + (sy - viewBox[1]) * scale)

  /** Zooms by [factor] around view point `(fx, fy)`, which stays put; zoom stays in 1/2..8. */
  fun zoomedAround(factor: Float, fx: Float, fy: Float): Viewport {
    val newZoom = (zoom * factor).coerceIn(MIN_ZOOM, MAX_ZOOM)
    val (sx, sy) = toScene(fx, fy)
    val next = copy(zoom = newZoom)
    val (nx, ny) = next.toView(sx, sy)
    return next.copy(panX = panX + fx - nx, panY = panY + fy - ny)
  }

  override fun equals(other: Any?): Boolean =
    other is Viewport &&
      viewWidth == other.viewWidth &&
      viewHeight == other.viewHeight &&
      viewBox.contentEquals(other.viewBox) &&
      zoom == other.zoom &&
      panX == other.panX &&
      panY == other.panY &&
      maxFitScale == other.maxFitScale

  override fun hashCode(): Int =
    listOf(viewWidth, viewHeight, viewBox.contentHashCode(), zoom, panX, panY, maxFitScale)
      .hashCode()

  companion object {
    const val MIN_ZOOM = 0.5f
    const val MAX_ZOOM = 8f
  }
}

/** Dark values of the `mermaid-*` and `chart-*` tokens, for scenes rendered with CSS variables. */
object DarkTokens {
  val ARGB: Map<String, Int> =
    mapOf(
        "mermaid-card-bg" to 0xFF18181B,
        "mermaid-card-border" to 0xFF3F3F46,
        "mermaid-header-text" to 0xFFD8D8DB,
        "mermaid-subgraph-bg" to 0xFF232326,
        "mermaid-subgraph-border" to 0xFF454548,
        "mermaid-subgraph-text" to 0xFF9F9FA2,
        "mermaid-node-bg" to 0xFF1F1F22,
        "mermaid-node-border" to 0xFF454548,
        "mermaid-participant-border" to 0xFF52525B,
        "mermaid-lifeline" to 0xFF3F3F46,
        "mermaid-node-text" to 0xFFFAFAFA,
        "mermaid-edge-stroke" to 0xFF89898B,
        "mermaid-edge-label-text" to 0xFF9F9FA2,
        "mermaid-message-label-text" to 0xFF9F9FA2,
        "mermaid-fallback-text" to 0xFF9F9FA2,
        "mermaid-inner-stroke" to 0xFF333336,
        "mermaid-faint-text" to 0xFF515153,
        "mermaid-key-badge-bg" to 0xFF2E2E31,
        // D3-Live `theme` tokens (`theme="auto"` / `css-vars`; see `packages/d3-live/src/theme.ts`).
        "chart-bg" to 0xFF18181B,
        "chart-text" to 0xFFFAFAFA,
        "chart-muted" to 0xFFA1A1AA,
        "chart-grid" to 0xFF3F3F46,
        "chart-axis" to 0xFFA1A1AA,
        "chart-accent" to 0xFF60A5FA,
        "chart-palette-0" to 0xFF60A5FA,
        "chart-palette-1" to 0xFFFB923C,
        "chart-palette-2" to 0xFF4ADE80,
        "chart-palette-3" to 0xFFF87171,
        "chart-palette-4" to 0xFFC084FC,
        "chart-palette-5" to 0xFFFACC15,
        "chart-palette-6" to 0xFFF472B6,
        "chart-palette-7" to 0xFF9CA3AF,
        "chart-palette-8" to 0xFFA3E635,
        "chart-palette-9" to 0xFF22D3EE,
      )
      .mapValues { it.value.toInt() }

  /** [paint]'s color under a theme: its dark token value when [dark], else its own. */
  fun resolve(paint: Paint, dark: Boolean, overrides: Map<String, Int> = emptyMap()): Int {
    val token = paint.token ?: return paint.argb
    overrides[token]?.let {
      return it
    }
    return if (dark) ARGB[token] ?: paint.argb else paint.argb
  }
}
