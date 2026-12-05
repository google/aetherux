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

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import com.google.chartlive.d3.D3Diagnostic
import com.google.chartlive.d3.D3Render
import com.google.chartlive.d3.D3Renderer
import com.google.chartlive.d3.D3Report
import com.google.chartlive.d3.D3Theme
import com.google.chartlive.scene.HitTarget
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Standalone Compose view rendering D3 v7 scripts natively via [ChartSceneCanvas] without a WebView
 * or network access.
 *
 * Compiles off the main thread and atomically swaps scenes once ready so live streaming or prop
 * updates never flash blank frames.
 *
 * @param onMarkClick a mark (or a group) was tapped.
 * @param onEdgeClick a link was tapped: `kind == "edge"` with [HitTarget.from] and [HitTarget.to]
 *   (from `data-from`/`data-to` or the datum's `source`/`target`). Links are tap targets only when
 *   this is set; marks win where they overlap.
 * @param selectedIds hit ids drawn with an outline-following selection ring.
 * @param onSelectionChange enables tap-to-select: a tap replaces the selection with the tapped
 *   target, a tap on empty space clears it. Hoist the result into [selectedIds].
 */
@Composable
fun D3Live(
  code: String,
  modifier: Modifier = Modifier,
  dataJson: String = "[]",
  width: Int = 640,
  height: Int = 400,
  theme: D3Theme = D3Theme.AUTO,
  panZoom: Boolean = false,
  contentDescription: String? = null,
  onMarkClick: ((HitTarget) -> Unit)? = null,
  onEdgeClick: ((HitTarget) -> Unit)? = null,
  selectedIds: Set<String> = emptySet(),
  onSelectionChange: ((Set<String>) -> Unit)? = null,
  onError: ((List<D3Diagnostic>) -> Unit)? = null,
  onRender: ((D3Report) -> Unit)? = null,
  renderer: (String, String, Int, Int, D3Theme) -> D3Render = D3Renderer::render,
) {
  var shown by remember { mutableStateOf<D3Render?>(null) }
  val currentOnError by rememberUpdatedState(onError)
  val currentOnRender by rememberUpdatedState(onRender)
  val currentRenderer by rememberUpdatedState(renderer)

  LaunchedEffect(code, dataJson, width, height, theme) {
    val result =
      try {
        withContext(Dispatchers.Default) { currentRenderer(code, dataJson, width, height, theme) }
      } catch (e: CancellationException) {
        throw e
      } catch (e: RuntimeException) {
        currentOnError?.invoke(
          listOf(D3Diagnostic("DL100", D3Diagnostic.Severity.ERROR, e.message ?: "failed", null))
        )
        return@LaunchedEffect
      }
    if (result.scene != null) {
      shown = result
      currentOnRender?.invoke(result.report)
    }
    if (result.scene == null || result.report.errors.isNotEmpty()) {
      currentOnError?.invoke(result.report.diagnostics)
    }
  }

  val render = shown
  val scene = render?.scene
  if (scene == null) {
    Box(modifier)
    return
  }
  val ratio = if (scene.width > 0f && scene.height > 0f) scene.width / scene.height else 1f
  val report = render.report
  ChartSceneCanvas(
    scene = scene,
    modifier = modifier.aspectRatio(ratio),
    dark = theme == D3Theme.AUTO && isSystemInDarkTheme(),
    panZoom = panZoom,
    contentDescription =
      contentDescription ?: "D3 chart, ${report.itemCount} items, ${report.hits.size} marks",
    selectedIds = selectedIds,
    onHit = chartHitHandler(onMarkClick, onEdgeClick, onSelectionChange),
    onMiss = onSelectionChange?.let { cb -> { cb(emptySet()) } },
  )
}

/**
 * Routes a tap: edges go to [onEdge] (ignored without it), everything else to [onMark]; with
 * [onSelect], the tapped target also becomes the selection. Null when nothing listens.
 */
internal fun chartHitHandler(
  onMark: ((HitTarget) -> Unit)?,
  onEdge: ((HitTarget) -> Unit)?,
  onSelect: ((Set<String>) -> Unit)?,
): ((HitTarget) -> Unit)? {
  if (onMark == null && onEdge == null && onSelect == null) return null
  return { hit ->
    val edge = hit.kind == "edge"
    if (!edge || onEdge != null) {
      if (edge) onEdge?.invoke(hit) else onMark?.invoke(hit)
      onSelect?.invoke(setOf(hit.id))
    } else {
      onSelect?.invoke(emptySet())
    }
  }
}
