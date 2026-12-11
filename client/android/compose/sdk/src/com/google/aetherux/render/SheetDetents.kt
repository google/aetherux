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

import kotlin.math.abs

/** One authored resting height of a bottom sheet (STATE_SEMANTICS.md §32). */
internal sealed class SheetDetentSpec {
  data class Fraction(val value: Double) : SheetDetentSpec()

  data class HeightDp(val dp: Double) : SheetDetentSpec()

  data object FitContent : SheetDetentSpec()
}

/**
 * Bottom-sheet detent math (STATE_SEMANTICS.md §32), mirroring `common/src/sheet_detents.rs` and
 * replayed against `conformance/testdata/sheet_detent_vectors.json` (`AetherHostCommandTest`).
 */
internal object SheetDetentMath {
  fun resolveDetents(
    detents: List<SheetDetentSpec>,
    peekFraction: Double?,
    viewportHeight: Double,
    contentHeight: Double,
  ): List<Double> {
    if (!viewportHeight.isFinite() || viewportHeight <= 0.0) return emptyList()
    val content = if (contentHeight.isFinite() && contentHeight > 0.0) contentHeight else viewportHeight
    if (detents.isEmpty()) {
      if (peekFraction != null && peekFraction.isFinite() && peekFraction > 0.0 && peekFraction < 1.0) {
        return listOf(peekFraction * viewportHeight, viewportHeight)
      }
      return listOf(viewportHeight)
    }
    val out = ArrayList<Double>(detents.size)
    for (d in detents) {
      val h =
        when (d) {
          is SheetDetentSpec.Fraction ->
            if (d.value.isFinite() && d.value > 0.0) minOf(d.value, 1.0) * viewportHeight else 0.0
          is SheetDetentSpec.HeightDp ->
            if (d.dp.isFinite() && d.dp > 0.0) minOf(d.dp, viewportHeight) else 0.0
          SheetDetentSpec.FitContent -> minOf(content, viewportHeight)
        }
      if (h > 0.0) out.add(h)
    }
    return if (out.isEmpty()) listOf(viewportHeight) else out
  }

  fun clampDetentIndex(index: Int, count: Int): Int {
    if (count <= 0 || index <= 0) return 0
    return minOf(index, count - 1)
  }

  fun nearestDetent(
    heights: List<Double>,
    currentHeight: Double,
    velocityY: Double,
    apple: Boolean,
    dismissible: Boolean,
  ): Int? {
    if (heights.isEmpty() || !currentHeight.isFinite()) return null
    val projected = currentHeight - GesturePhysics.flingDistance(velocityY, apple = apple)
    val minH = heights.min()
    if (dismissible && projected < minH * 0.5) return null
    var bestIdx = 0
    var bestDist = Double.POSITIVE_INFINITY
    for (i in heights.indices) {
      val h = heights[i]
      val dist = abs(h - projected)
      if (dist < bestDist - 1e-6 || (abs(dist - bestDist) <= 1e-6 && h > heights[bestIdx])) {
        bestDist = dist
        bestIdx = i
      }
    }
    return bestIdx
  }

  fun showDragIndicator(explicit: Boolean?, detentCount: Int, apple: Boolean): Boolean =
    explicit ?: if (apple) detentCount >= 2 else true

  fun allowsBackgroundInteraction(modal: Boolean, activeIndex: Int, upTo: Int?): Boolean {
    if (!modal) return true
    return upTo != null && upTo >= 0 && activeIndex <= upTo
  }
}

internal fun UpbNode.dialogSheetDetentsVal(vp: Long): List<SheetDetentSpec> {
  if (!isValid) return emptyList()
  val n = dialogSheetDetentsCount(vp)
  if (n <= 0) return emptyList()
  val out = ArrayList<SheetDetentSpec>(n)
  for (i in 0 until n) {
    when {
      hasDialogSheetDetentsFraction(vp, i) ->
        out.add(SheetDetentSpec.Fraction(dialogSheetDetentsFraction(vp, i).toDouble()))
      hasDialogSheetDetentsHeightDp(vp, i) ->
        out.add(SheetDetentSpec.HeightDp(dialogSheetDetentsHeightDp(vp, i).toDouble()))
      hasDialogSheetDetentsFitContent(vp, i) && dialogSheetDetentsFitContent(vp, i) ->
        out.add(SheetDetentSpec.FitContent)
    }
  }
  return out
}

internal fun UpbNode.dialogSheetDetentKeyVal(vp: Long): String? =
  if (isValid) dialogSheetDetentKey(vp).ifEmpty { null } else null

internal fun UpbNode.dialogSheetDragIndicatorVal(vp: Long): Boolean? =
  if (isValid && hasDialogSheetDragIndicator(vp)) dialogSheetDragIndicator(vp) else null

internal fun UpbNode.dialogSheetBackgroundInteractionUpToVal(vp: Long): Int? =
  if (isValid && hasDialogSheetBackgroundInteractionUpTo(vp)) {
    dialogSheetBackgroundInteractionUpTo(vp)
  } else {
    null
  }
