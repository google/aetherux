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
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import com.google.chartlive.d3.D3Renderer
import com.google.chartlive.d3.D3Report
import com.google.chartlive.d3.D3Theme
import com.google.chartlive.scene.HitTarget
import com.google.chartlive.scene.Viewport
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** Robolectric Compose integration test for standalone `D3Live` over `libd3_live_ffi.so`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class D3LiveComposeTest {
  @get:Rule val compose = createComposeRule()

  @Test
  fun rendersD3ChartAndDispatchesMarkTaps() {
    val script =
      """
      const x = d3.scaleBand().domain(["Alpha", "Beta"]).range([30, width - 30]).padding(0.2);
      const y = d3.scaleLinear().domain([0, 100]).range([height - 24, 20]);
      svg.selectAll("rect").data(data).join("rect")
        .attr("id", d => d.name)
        .attr("x", d => x(d.name))
        .attr("y", d => y(d.val))
        .attr("width", x.bandwidth())
        .attr("height", d => y(0) - y(d.val))
        .attr("fill", "#2563eb");
      """
        .trimIndent()
    val dataJson = """[{"name":"Alpha","val":45},{"name":"Beta","val":85}]"""
    val clicks = mutableListOf<HitTarget>()
    var renderedReport: D3Report? = null

    compose.setContent {
      D3Live(
        code = script,
        dataJson = dataJson,
        width = 360,
        height = 220,
        modifier = Modifier.size(360.dp, 220.dp),
        theme = D3Theme.LIGHT,
        contentDescription = "d3-bar-chart",
        onMarkClick = { clicks += it },
        onRender = { renderedReport = it },
      )
    }

    compose.waitUntil(5_000) { renderedReport != null }
    compose.waitForIdle()

    val node = compose.onNodeWithContentDescription("d3-bar-chart")
    val bounds = node.fetchSemanticsNode().size
    val scene =
      D3Renderer.render(
          script,
          dataJson = dataJson,
          width = 360,
          height = 220,
          theme = D3Theme.LIGHT,
        )
        .scene!!
    val beta = scene.hits.first { it.id == "Beta" }
    val viewport = Viewport(bounds.width.toFloat(), bounds.height.toFloat(), scene.viewBox)
    val (vx, vy) = viewport.toView(beta.x + beta.width / 2f, beta.y + beta.height / 2f)
    node.performTouchInput { click(Offset(vx, vy)) }
    compose.waitForIdle()

    assertEquals(listOf("Beta"), clicks.map { it.id })
  }

  @Test
  fun linksReportEndpointsAndTapsDriveSelection() {
    val script =
      """
      const nodes = [{id: "API", x: 40, y: 110}, {id: "DB", x: 320, y: 110}];
      svg.selectAll("line").data([{source: nodes[0], target: nodes[1]}]).join("line")
        .attr("x1", d => d.source.x).attr("y1", d => d.source.y)
        .attr("x2", d => d.target.x).attr("y2", d => d.target.y)
        .attr("stroke", "#888").attr("stroke-width", 3);
      svg.selectAll("circle").data(nodes).join("circle")
        .attr("id", d => d.id).attr("cx", d => d.x).attr("cy", d => d.y).attr("r", 14).attr("fill", "#2563eb");
      """
        .trimIndent()
    val edges = mutableListOf<HitTarget>()
    var selection by mutableStateOf(emptySet<String>())
    var renderedReport: D3Report? = null

    compose.setContent {
      D3Live(
        code = script,
        width = 360,
        height = 220,
        modifier = Modifier.size(360.dp, 220.dp),
        theme = D3Theme.LIGHT,
        contentDescription = "d3-graph",
        onEdgeClick = { edges += it },
        selectedIds = selection,
        onSelectionChange = { selection = it },
        onRender = { renderedReport = it },
      )
    }
    compose.waitUntil(5_000) { renderedReport != null }
    compose.waitForIdle()

    val node = compose.onNodeWithContentDescription("d3-graph")
    val bounds = node.fetchSemanticsNode().size
    val scene = D3Renderer.render(script, width = 360, height = 220, theme = D3Theme.LIGHT).scene!!
    val viewport = Viewport(bounds.width.toFloat(), bounds.height.toFloat(), scene.viewBox)

    val (ex, ey) = viewport.toView(180f, 110f)
    node.performTouchInput { click(Offset(ex, ey)) }
    compose.waitForIdle()
    assertEquals(listOf("API" to "DB"), edges.map { it.from to it.to })
    assertEquals(setOf("API->DB"), selection)

    val (nx, ny) = viewport.toView(320f, 110f)
    node.performTouchInput { click(Offset(nx, ny)) }
    compose.waitForIdle()
    assertEquals(setOf("DB"), selection)

    val (mx, my) = viewport.toView(180f, 30f)
    node.performTouchInput { click(Offset(mx, my)) }
    compose.waitForIdle()
    assertEquals(emptySet<String>(), selection)
  }
}
