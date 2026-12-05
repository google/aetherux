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
import com.google.chartlive.mermaid.Diagnostic
import com.google.chartlive.mermaid.MermaidRender
import com.google.chartlive.mermaid.MermaidRenderer
import com.google.chartlive.mermaid.MermaidReport
import com.google.chartlive.mermaid.MermaidTheme
import com.google.chartlive.scene.HitTarget
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * A Mermaid diagram drawn natively: no WebView, no network. Compiles off the main thread; the last
 * drawn diagram stays on screen until new [code] draws (atomic swap), so streaming and editing
 * never flash an error.
 *
 * ```kotlin
 * MermaidLive(
 *   code = code,
 *   theme = MermaidTheme.AUTO,
 *   panZoom = true,
 *   onNodeClick = { hit -> showDetails(hit.id) },
 *   onEdgeClick = { edge -> showFlow(edge.from, edge.to) },
 *   onError = { diagnostics -> /* show, or send back to the model */ },
 * )
 * ```
 *
 * @param streaming [code] is a prefix still arriving (tokens from a model).
 * @param onNodeClick a node, subgraph, participant, message, state, class, entity, slice, bar or
 *   point was clicked (or activated by accessibility).
 * @param onEdgeClick an edge, transition or relationship was clicked: `kind == "edge"`, with
 *   [HitTarget.from] and [HitTarget.to]. Edges are tappable only when this is set; nodes win where
 *   they overlap.
 * @param selectedIds hit ids drawn with an outline-following selection ring.
 * @param onSelectionChange enables tap-to-select: a tap replaces the selection with the tapped
 *   target, a tap on empty space clears it. Hoist the result into [selectedIds].
 * @param renderer compiles the source; the default is the native library (tests pass fakes).
 */
@Composable
fun MermaidLive(
  code: String,
  modifier: Modifier = Modifier,
  theme: MermaidTheme = MermaidTheme.AUTO,
  streaming: Boolean = false,
  panZoom: Boolean = false,
  contentDescription: String? = null,
  onNodeClick: ((HitTarget) -> Unit)? = null,
  onEdgeClick: ((HitTarget) -> Unit)? = null,
  selectedIds: Set<String> = emptySet(),
  onSelectionChange: ((Set<String>) -> Unit)? = null,
  onError: ((List<Diagnostic>) -> Unit)? = null,
  onRender: ((MermaidReport) -> Unit)? = null,
  renderer: (String, MermaidTheme, Boolean, Boolean) -> MermaidRender = MermaidRenderer::render,
) {
  val edgeHits = onEdgeClick != null
  var shown by remember { mutableStateOf<MermaidRender?>(null) }
  val currentOnError by rememberUpdatedState(onError)
  val currentOnRender by rememberUpdatedState(onRender)
  val currentRenderer by rememberUpdatedState(renderer)

  LaunchedEffect(code, theme, streaming, edgeHits) {
    val result =
      try {
        withContext(Dispatchers.Default) { currentRenderer(code, theme, streaming, edgeHits) }
      } catch (e: CancellationException) {
        // Newer code replaced this render: not an error.
        throw e
      } catch (e: RuntimeException) {
        // An internal failure (native error, malformed output) is reported, never a crash.
        currentOnError?.invoke(
          listOf(Diagnostic("ML000", Diagnostic.Severity.ERROR, 1, 1, e.message ?: "failed", null))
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
    dark = theme == MermaidTheme.AUTO && isSystemInDarkTheme(),
    panZoom = panZoom,
    contentDescription =
      contentDescription
        ?: "${report.kind} diagram, ${report.nodeCount} nodes, ${report.edgeCount} edges",
    selectedIds = selectedIds,
    onHit = chartHitHandler(onNodeClick, onEdgeClick, onSelectionChange),
    onMiss = onSelectionChange?.let { cb -> { cb(emptySet()) } },
  )
}
