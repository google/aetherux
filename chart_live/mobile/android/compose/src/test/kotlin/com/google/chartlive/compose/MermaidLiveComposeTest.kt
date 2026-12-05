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

import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.font.createFontFamilyResolver
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import com.google.chartlive.mermaid.Diagnostic
import com.google.chartlive.mermaid.MermaidRenderer
import com.google.chartlive.mermaid.MermaidReport
import com.google.chartlive.mermaid.MermaidTheme
import com.google.chartlive.scene.HitTarget
import com.google.chartlive.scene.Viewport
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** `MermaidLive` and `ChartSceneCanvas` under Robolectric with the real native library. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class MermaidLiveComposeTest {
  @get:Rule val compose = createComposeRule()

  @Test
  fun everyFamilyDrawsPixels() {
    val density = Density(1f)
    val measurer =
      TextMeasurer(
        createFontFamilyResolver(ApplicationProvider.getApplicationContext()),
        LocaleList("en"),
        density,
        LayoutDirection.Ltr,
      )
    for ((name, code) in FAMILIES) {
      val scene = MermaidRenderer.render(code, MermaidTheme.DARK).scene!!
      val bitmap = ImageBitmap(400, 300)
      CanvasDrawScope().draw(density, LayoutDirection.Ltr, Canvas(bitmap), Size(400f, 300f)) {
        drawChartScene(scene, Viewport(400f, 300f, scene.viewBox), measurer)
      }
      val pixels = bitmap.toPixelMap()
      var painted = 0
      for (x in 0 until 400 step 4) for (y in 0 until 300 step 4) {
        if (pixels[x, y].alpha > 0f) painted++
      }
      assertTrue("$name painted $painted samples", painted > 50)
    }
  }

  @Test
  fun tapsDispatchTheNodeUnderTheFinger() {
    val clicks = mutableListOf<HitTarget>()
    var report: MermaidReport? = null
    compose.setContent {
      MermaidLive(
        code = FAMILIES.getValue("flowchart"),
        modifier = Modifier.size(400.dp, 200.dp),
        theme = MermaidTheme.LIGHT,
        contentDescription = "diagram",
        onNodeClick = { clicks += it },
        onRender = { report = it },
      )
    }
    compose.waitUntil(5_000) { report != null }
    compose.waitForIdle()
    val node = compose.onNodeWithContentDescription("diagram")
    val bounds = node.fetchSemanticsNode().size
    val scene = MermaidRenderer.render(FAMILIES.getValue("flowchart"), MermaidTheme.LIGHT).scene!!
    val target = scene.hits.first { it.id == "C" }
    val viewport = Viewport(bounds.width.toFloat(), bounds.height.toFloat(), scene.viewBox)
    val (vx, vy) = viewport.toView(target.x + target.width / 2, target.y + target.height / 2)
    node.performTouchInput { click(Offset(vx, vy)) }
    compose.waitForIdle()
    assertEquals(listOf("C"), clicks.map { it.id })
  }

  @Test
  fun edgeTapsGoToOnEdgeClickOnlyWhenItIsSet() {
    val nodes = mutableListOf<HitTarget>()
    val edges = mutableListOf<HitTarget>()
    var report: MermaidReport? = null
    val code = "flowchart LR\n  A e1@--> B\n"
    compose.setContent {
      MermaidLive(
        code = code,
        modifier = Modifier.size(400.dp, 200.dp),
        theme = MermaidTheme.LIGHT,
        contentDescription = "diagram",
        onNodeClick = { nodes += it },
        onEdgeClick = { edges += it },
        onRender = { report = it },
      )
    }
    compose.waitUntil(5_000) { report != null }
    compose.waitForIdle()
    assertEquals(listOf("edge"), report!!.hits.filter { it.kind == "edge" }.map { it.kind })
    val node = compose.onNodeWithContentDescription("diagram")
    val bounds = node.fetchSemanticsNode().size
    val scene = MermaidRenderer.render(code, MermaidTheme.LIGHT, edgeHits = true).scene!!
    val edge = scene.hits.first { it.kind == "edge" }
    val viewport = Viewport(bounds.width.toFloat(), bounds.height.toFloat(), scene.viewBox)
    // The middle of the edge's first segment.
    val (vx, vy) =
      viewport.toView(
        (edge.polygon[0] + edge.polygon[2]) / 2,
        (edge.polygon[1] + edge.polygon[3]) / 2,
      )
    node.performTouchInput { click(Offset(vx, vy)) }
    compose.waitForIdle()
    assertEquals(listOf("e1"), edges.map { it.id })
    assertEquals(listOf("A" to "B"), edges.map { it.from to it.to })
    assertEquals(emptyList<HitTarget>(), nodes)
  }

  @Test
  fun aBrokenEditKeepsTheLastDiagramAndReportsErrors() {
    var code by mutableStateOf(FAMILIES.getValue("flowchart"))
    val errors = mutableListOf<List<Diagnostic>>()
    val renders = mutableListOf<MermaidReport>()
    compose.setContent {
      MermaidLive(
        code = code,
        modifier = Modifier.size(300.dp, 200.dp),
        contentDescription = "diagram",
        onError = { errors += it },
        onRender = { renders += it },
      )
    }
    compose.waitUntil(5_000) { renders.size == 1 }
    // Applied at once, so the composition sees it.
    Snapshot.withMutableSnapshot { code = "flowchrt LR\n  A --> B\n" }
    compose.waitUntil(5_000) { errors.isNotEmpty() }
    compose.onNodeWithContentDescription("diagram").assertExists()
    assertEquals("ML102", errors.single().first().code)
    assertEquals(1, renders.size)
  }

  @Test
  fun anInternalFailureIsReportedNotThrown() {
    val errors = mutableListOf<List<Diagnostic>>()
    compose.setContent {
      MermaidLive(
        code = "flowchart LR\n  A --> B\n",
        modifier = Modifier.size(100.dp),
        onError = { errors += it },
        renderer = { _, _, _, _ -> throw IllegalArgumentException("CL2D buffer is truncated") },
      )
    }
    compose.waitUntil(5_000) { errors.isNotEmpty() }
    assertEquals("ML000", errors.single().single().code)
  }

  companion object {
    val FAMILIES =
      mapOf(
        "flowchart" to "flowchart LR\n  A[Client] -->|gRPC| B{Auth}\n  B --> C[(DB)]\n",
        "sequence" to "sequenceDiagram\n  Alice->>Bob: hi\n  Bob-->>Alice: hello\n",
        "state" to "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Busy\n",
        "class" to "classDiagram\n  Animal <|-- Dog\n",
        "er" to "erDiagram\n  USER ||--o{ ORDER : places\n",
        "pie" to "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 2\n",
        "xychart" to "xychart-beta\n  x-axis [a, b]\n  bar [1, 2]\n",
      )
  }
}
