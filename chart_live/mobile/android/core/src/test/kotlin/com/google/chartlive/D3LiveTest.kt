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

package com.google.chartlive

import com.google.chartlive.d3.D3AIEditor
import com.google.chartlive.d3.D3EditConstraints
import com.google.chartlive.d3.D3Renderer
import com.google.chartlive.d3.D3Theme
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.JUnit4

/** Standalone JVM/JNI test suite for D3-Live over `libd3_live_ffi.so`. */
@RunWith(JUnit4::class)
class D3LiveTest {
  @Test
  fun rendersBarAndDonutChartsWithPolygonHitTesting() {
    val barScript =
      """
      const x = d3.scaleBand().domain(data.map(d => d.k)).range([32, width - 16]).padding(0.2);
      const y = d3.scaleLinear().domain([0, 100]).range([height - 24, 16]);
      svg.selectAll("rect").data(data).join("rect")
        .attr("id", d => "bar-" + d.k)
        .attr("x", d => x(d.k))
        .attr("y", d => y(d.v))
        .attr("width", x.bandwidth())
        .attr("height", d => y(0) - y(d.v))
        .attr("fill", "#2563eb")
        .append("title").text(d => d.k + ": " + d.v);
      """
        .trimIndent()
    val res =
      D3Renderer.render(
        barScript,
        dataJson = """[{"k":"Q1","v":40},{"k":"Q2","v":85}]""",
        width = 360,
        height = 240,
        theme = D3Theme.LIGHT,
      )
    val scene = requireNotNull(res.scene)
    assertTrue(res.report.ok)
    assertTrue(res.report.drawn)
    assertEquals(2, scene.hits.size)
    val q2 = scene.hits.first { it.id == "bar-Q2" }
    assertEquals("Q2: 85", q2.tooltip)
    assertEquals("bar-Q2", scene.hitTest(q2.x + q2.width / 2f, q2.y + q2.height / 2f)?.id)
    assertNull(scene.hitTest(-50f, -50f))

    val donutScript =
      """
      const g = svg.append("g").attr("transform", "translate(" + (width / 2) + "," + (height / 2) + ")");
      const arcs = d3.pie().value(d => d.v)(data);
      const arcGen = d3.arc().innerRadius(40).outerRadius(85);
      g.selectAll("path").data(arcs).join("path")
        .attr("id", d => "wedge-" + d.data.k)
        .attr("d", arcGen)
        .attr("fill", (_, i) => d3.schemeTableau10[i]);
      """
        .trimIndent()
    val donut =
      D3Renderer.render(
        donutScript,
        dataJson = """[{"k":"A","v":60},{"k":"B","v":40}]""",
        width = 360,
        height = 240,
      )
    val donutScene = requireNotNull(donut.scene)
    assertNull("center hole misses donut wedges", donutScene.hitTest(180f, 120f))
    assertEquals("wedge-A", donutScene.hitTest(220f, 70f)?.id)
  }

  @Test
  fun reportsStructuredDlDiagnosticsWithoutCrashing() {
    val badSyntax = D3Renderer.render("const x = {{{;")
    assertNull(badSyntax.scene)
    assertFalse(badSyntax.report.ok)
    assertEquals("DL101", badSyntax.report.diagnostics.first().code)

    val blockedFetch = D3Renderer.validate("""d3.json("https://example.com/data.json");""")
    assertFalse(blockedFetch.ok)
    assertEquals("DL301", blockedFetch.diagnostics.first().code)
  }

  @Test
  fun aiEditorSelectsOfflineEditsWithSelectionAndUndoes() = runBlocking {
    val code =
      """
      svg.selectAll("rect").data(data, d => d.k).join("rect")
        .attr("id", d => "bar-" + d.k).attr("x", (d, i) => 20 + i * 60).attr("y", d => 100 - d.v)
        .attr("width", 40).attr("height", d => d.v).attr("fill", theme.accent);
      svg.append("text").attr("x", 10).attr("y", 120).attr("fill", theme.text).text("Revenue");
      """
        .trimIndent()
    val data = """[{"k":"Q1","v":40},{"k":"Q2","v":90},{"k":"Q3","v":65}]"""
    val replies =
      ArrayDeque(
        listOf(
          "```js\nbroken(\n```",
          "```js\n" + code.replace("theme.accent", "d => d.k === \"Q2\" ? theme.palette[1] : theme.accent") + "\n```\nHighlighted Q2.",
        )
      )
    val seen = mutableListOf<String>()
    val editor =
      D3AIEditor(
        provider = { messages ->
          seen += messages.last().content
          replies.removeFirst()
        },
        width = 300,
        height = 160,
      )
    val sel = editor.select(code, data, "the highest bar")
    assertEquals(listOf("bar-Q2"), sel.ids)
    val result =
      editor.edit(code, data, "make this orange", sel.ids, constraints = D3EditConstraints(preservePicks = sel.ids))
    assertTrue(result.violations.toString(), result.applied)
    assertEquals(2, result.attempts)
    assertEquals("Highlighted Q2.", result.summary)
    assertTrue(seen.first().contains("bar-Q2"))
    assertTrue(seen.last().contains("DL101"))
    assertEquals(code, editor.undo(current = result.code))
    assertEquals(result.code, editor.redo())
  }
}
