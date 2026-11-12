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

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.ImageShader
import androidx.compose.ui.graphics.LinearGradientShader
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.RadialGradientShader
import androidx.compose.ui.graphics.Shader
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.TileMode
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * A [ShaderBrush] that paints a [TypedGradient] with CSS geometry.
 *
 * Linear: the gradient line passes through the centre of the box at [TypedGradient.angleDeg] and is
 * exactly long enough for the 0% and 100% stops to touch the two corners the line points at (the
 * CSS `linear-gradient` "magic corners" length `|w·sinθ| + |h·cosθ|`). Radial: a circle centred in
 * the box whose radius reaches the farthest corner (CSS `farthest-corner`).
 *
 * With a [TypedGradient.tile] (`background-size`), the gradient is drawn into one tile of that size
 * and repeated across the box on both axes, as CSS repeats a background image by default.
 *
 * Data class equality lets `Modifier.background` skip re-creating the shader when the gradient is
 * unchanged between recompositions.
 */
data class GradientBrush(
  val gradient: TypedGradient,
  /** px per dp, for a tile sized in dp. */
  val density: Float = android.content.res.Resources.getSystem().displayMetrics.density,
) : ShaderBrush() {
  override fun createShader(size: Size): Shader {
    val tile = gradient.tile ?: return gradientShader(size)
    val (tw, th) = tile.resolve(size.width, size.height, density)
    if (!tw.isFinite() || !th.isFinite() || tw <= 0f || th <= 0f) return gradientShader(size)
    if (tw >= size.width && th >= size.height) return gradientShader(Size(tw, th))
    // One tile, at least 1px and at most the box (a smaller box shows one partial tile), then
    // repeated; a tile below 1px would cost a bitmap per pixel and draws as its average anyway.
    val w = tw.coerceIn(1f, maxOf(size.width, 1f)).roundToInt().coerceAtLeast(1)
    val h = th.coerceIn(1f, maxOf(size.height, 1f)).roundToInt().coerceAtLeast(1)
    val bitmap = ImageBitmap(w, h)
    val paint =
      Paint().apply { shader = gradientShader(Size(tw.coerceAtLeast(1f), th.coerceAtLeast(1f))) }
    Canvas(bitmap).drawRect(0f, 0f, w.toFloat(), h.toFloat(), paint)
    return ImageShader(bitmap, TileMode.Repeated, TileMode.Repeated)
  }

  private fun gradientShader(size: Size): Shader {
    val colors = gradient.stops.map { it.color }
    val offsets = gradient.stops.map { it.offset }
    val center = size.center
    if (gradient.isRadial) {
      return RadialGradientShader(
        center = center,
        radius = hypot(size.width, size.height) / 2f,
        colors = colors,
        colorStops = offsets,
      )
    }
    val radians = Math.toRadians(gradient.angleDeg.toDouble())
    val dx = sin(radians).toFloat()
    val dy = -cos(radians).toFloat()
    val halfLength = (abs(size.width * dx) + abs(size.height * dy)) / 2f
    return LinearGradientShader(
      from = Offset(center.x - dx * halfLength, center.y - dy * halfLength),
      to = Offset(center.x + dx * halfLength, center.y + dy * halfLength),
      colors = colors,
      colorStops = offsets,
    )
  }
}
