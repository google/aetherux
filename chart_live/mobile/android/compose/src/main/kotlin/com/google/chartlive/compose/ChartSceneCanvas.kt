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

package com.google.chartlive.compose

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path as ComposePath
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.sp
import com.google.chartlive.scene.ChartScene
import com.google.chartlive.scene.DarkTokens
import com.google.chartlive.scene.HitTarget
import com.google.chartlive.scene.Paint
import com.google.chartlive.scene.SceneItem
import com.google.chartlive.scene.Segment
import com.google.chartlive.scene.TextAnchor
import com.google.chartlive.scene.Viewport

/**
 * Draws a `CL2D` [scene] on a Compose canvas, fitted and centered, with optional pinch-zoom and
 * pan, and reports taps on hit targets. Shared by Mermaid-Live and later D3-Live.
 *
 * @param dark resolves theme tokens to their dark values (scenes rendered with CSS variables).
 * @param tokenOverrides token colors to use instead (`"mermaid-node-bg" to 0xFF102030.toInt()`).
 */
@Composable
fun ChartSceneCanvas(
  scene: ChartScene,
  modifier: Modifier = Modifier,
  dark: Boolean = false,
  panZoom: Boolean = false,
  tokenOverrides: Map<String, Int> = emptyMap(),
  contentDescription: String? = null,
  onHit: ((HitTarget) -> Unit)? = null,
) {
  val measurer = rememberTextMeasurer()
  var zoom by remember(scene.viewBox.contentHashCode()) { mutableFloatStateOf(1f) }
  var pan by remember(scene.viewBox.contentHashCode()) { mutableStateOf(Offset.Zero) }
  var canvasSize by remember { mutableStateOf(Size.Zero) }
  val currentOnHit by rememberUpdatedState(onHit)
  val currentScene by rememberUpdatedState(scene)

  fun viewport() =
    Viewport(canvasSize.width, canvasSize.height, currentScene.viewBox, zoom, pan.x, pan.y)

  var gestures =
    modifier
      .onSizeChanged { canvasSize = Size(it.width.toFloat(), it.height.toFloat()) }
      .semantics { contentDescription?.let { this.contentDescription = it } }
  if (onHit != null) {
    gestures =
      gestures.pointerInput(Unit) {
        detectTapGestures { tap ->
          val (sx, sy) = viewport().toScene(tap.x, tap.y)
          currentScene.hitTest(sx, sy)?.let { hit -> currentOnHit?.invoke(hit) }
        }
      }
  }
  if (panZoom) {
    gestures =
      gestures.pointerInput(Unit) {
        detectTransformGestures { centroid, delta, gestureZoom, _ ->
          val zoomed = viewport().zoomedAround(gestureZoom, centroid.x, centroid.y)
          zoom = zoomed.zoom
          pan = Offset(zoomed.panX + delta.x, zoomed.panY + delta.y)
        }
      }
  }
  Canvas(gestures) {
    val viewport = Viewport(size.width, size.height, scene.viewBox, zoom, pan.x, pan.y)
    drawChartScene(scene, viewport, measurer, dark, tokenOverrides)
  }
}

/** Draws [scene] through [viewport]; usable from any [DrawScope] (also off-screen, in tests). */
fun DrawScope.drawChartScene(
  scene: ChartScene,
  viewport: Viewport,
  measurer: TextMeasurer,
  dark: Boolean = false,
  tokenOverrides: Map<String, Int> = emptyMap(),
) {
  fun color(p: Paint?): Color? = p?.let { Color(DarkTokens.resolve(it, dark, tokenOverrides)) }
  val vb = scene.viewBox
  withTransform({
    translate(viewport.originX, viewport.originY)
    scale(viewport.scale, viewport.scale, pivot = Offset.Zero)
    translate(-vb[0], -vb[1])
  }) {
    for (item in scene.items) {
      when (item) {
        is SceneItem.Rect -> {
          val tl = Offset(item.x, item.y)
          val sz = Size(item.width, item.height)
          val r = CornerRadius(item.radius, item.radius)
          color(item.fill)?.let { drawRoundRect(it, tl, sz, r, Fill) }
          if (item.strokeWidth > 0f) {
            color(item.stroke)?.let { drawRoundRect(it, tl, sz, r, Stroke(item.strokeWidth)) }
          }
        }
        is SceneItem.Line ->
          color(item.stroke)?.let {
            drawLine(
              it,
              Offset(item.x1, item.y1),
              Offset(item.x2, item.y2),
              item.width,
              pathEffect = dashEffect(item.dash),
            )
          }
        is SceneItem.Circle -> {
          val c = Offset(item.cx, item.cy)
          color(item.fill)?.let { drawCircle(it, item.r, c, style = Fill) }
          if (item.strokeWidth > 0f) {
            color(item.stroke)?.let { drawCircle(it, item.r, c, style = Stroke(item.strokeWidth)) }
          }
        }
        is SceneItem.Path -> {
          val path = item.segments.toComposePath()
          color(item.fill)?.let { drawPath(path, it, style = Fill) }
          if (item.strokeWidth > 0f) {
            color(item.stroke)?.let {
              drawPath(
                path,
                it,
                style =
                  Stroke(
                    width = item.strokeWidth,
                    cap = if (item.roundCap) StrokeCap.Round else StrokeCap.Butt,
                    join = if (item.roundJoin) StrokeJoin.Round else StrokeJoin.Miter,
                    pathEffect = dashEffect(item.dash),
                  ),
              )
            }
          }
        }
        is SceneItem.Text -> drawSceneText(item, color(item.fill) ?: Color.Black, measurer)
      }
    }
  }
}

private fun DrawScope.drawSceneText(item: SceneItem.Text, color: Color, measurer: TextMeasurer) {
  if (item.text.isEmpty()) return
  val style =
    TextStyle(
      color = color,
      // Scene units are pixels before the viewport's scale.
      fontSize = (item.size / (density * fontScale)).sp,
      fontWeight = FontWeight(item.weight.coerceIn(1, 1000)),
      fontStyle = if (item.italic) FontStyle.Italic else FontStyle.Normal,
      textDecoration = if (item.underline) TextDecoration.Underline else null,
      fontFamily =
        if (item.family.contains("mono", ignoreCase = true)) {
          FontFamily.Monospace
        } else {
          FontFamily.SansSerif
        },
    )
  val layout = measurer.measure(item.text, style, softWrap = false, maxLines = 1)
  val w = layout.size.width.toFloat()
  val dx =
    when (item.anchor) {
      TextAnchor.START -> 0f
      TextAnchor.MIDDLE -> -w / 2f
      TextAnchor.END -> -w
    }
  // `y` is the text's vertical middle (SVG `dominant-baseline="middle"`).
  val topLeft = Offset(item.x + dx, item.y - layout.size.height / 2f)
  val rotation = item.rotate
  if (rotation != null) {
    rotate(rotation, pivot = Offset(item.x, item.y)) { drawText(layout, topLeft = topLeft) }
  } else {
    drawText(layout, topLeft = topLeft)
  }
}

private fun dashEffect(dash: FloatArray): PathEffect? =
  when {
    dash.isEmpty() -> null
    // Android needs an even count; SVG repeats an odd list twice.
    dash.size % 2 == 1 -> PathEffect.dashPathEffect(dash + dash)
    else -> PathEffect.dashPathEffect(dash)
  }

private fun List<Segment>.toComposePath(): ComposePath {
  val p = ComposePath()
  for (s in this) {
    when (s) {
      is Segment.MoveTo -> p.moveTo(s.x, s.y)
      is Segment.LineTo -> p.lineTo(s.x, s.y)
      is Segment.QuadTo -> p.quadraticTo(s.x1, s.y1, s.x, s.y)
      is Segment.CubicTo -> p.cubicTo(s.x1, s.y1, s.x2, s.y2, s.x, s.y)
      Segment.Close -> p.close()
    }
  }
  return p
}
