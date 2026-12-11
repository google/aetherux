/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package com.google.aetherux.render

import kotlin.math.round

/**
 * Dual-thumb range slider math (STATE_SEMANTICS.md §33), mirroring `common/src/range_slider.rs`
 * and replayed against `conformance/testdata/range_slider_vectors.json` (`AetherHostCommandTest`).
 */
internal object RangeSliderMath {
  private fun quantize(v: Double, min: Double, max: Double, step: Double): Double {
    val clamped = if (v.isFinite()) v.coerceIn(min, max) else min
    return if (step.isFinite() && step > 0.0) {
      (min + round((clamped - min) / step) * step).coerceIn(min, max)
    } else {
      clamped
    }
  }

  fun clampRange(
    start: Double,
    end: Double,
    min: Double,
    max: Double,
    step: Double,
    minDistance: Double,
    movedStart: Boolean,
  ): Pair<Double, Double> {
    if (!min.isFinite() || !max.isFinite() || max <= min) return min to min
    val span = max - min
    val dist = if (minDistance.isFinite() && minDistance > 0.0) minOf(minDistance, span) else 0.0
    var s = quantize(start, min, max, step)
    var e = quantize(end, min, max, step)
    if (e - s < dist) {
      if (movedStart) {
        s = quantize(e - dist, min, max, step)
        if (e - s < dist) s = maxOf(e - dist, min)
      } else {
        e = quantize(s + dist, min, max, step)
        if (e - s < dist) e = minOf(s + dist, max)
      }
    }
    if (e < s) {
      if (movedStart) s = e else e = s
    }
    return s to e
  }

  fun stepRange(
    start: Double,
    end: Double,
    min: Double,
    max: Double,
    step: Double,
    minDistance: Double,
    thumbStart: Boolean,
    deltaSteps: Int,
  ): Pair<Double, Double> {
    if (!min.isFinite() || !max.isFinite() || max <= min) return min to min
    val inc = if (step.isFinite() && step > 0.0) step else (max - min) / 10.0
    val delta = inc * deltaSteps
    return if (thumbStart) {
      clampRange(start + delta, end, min, max, step, minDistance, movedStart = true)
    } else {
      clampRange(start, end + delta, min, max, step, minDistance, movedStart = false)
    }
  }
}
