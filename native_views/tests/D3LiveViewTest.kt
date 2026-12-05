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

@file:Suppress("PackageName")

package com.google.aetherux.views.d3live

import android.content.Context
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import org.json.JSONObject
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/**
 * End-to-end Android verification for `@aether/d3-live`: executes D3 v7 chart scripts inside
 * Aether's single Boa JNI runtime (`libaether_client_core_shared.so`) + built-in `lowerScene`
 * (`AE2D`) without linking `libd3_live_jni` or a second JS engine.
 */
@RunWith(RobolectricTestRunner::class)
class D3LiveViewTest {
  companion object {
    @BeforeClass
    @JvmStatic
    fun loadNativeCore() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  private lateinit var appContext: Context

  @Before
  fun setUp() {
    appContext = RuntimeEnvironment.getApplication()
    registerD3Live()
  }

  @Test
  fun compilesD3BarChartToAe2dAndDispatchesInteractionsViaSingleBoa() {
    val script =
      """
      const x = d3.scaleBand().domain(data.map(d => d.label)).range([20, width - 20]).padding(0.2);
      const y = d3.scaleLinear().domain([0, d3.max(data, d => d.value)]).nice().range([height - 20, 20]);
      svg.selectAll("rect.bar")
        .data(data)
        .join("rect")
        .attr("class", "bar")
        .attr("id", d => "bar-" + d.label)
        .attr("x", d => x(d.label))
        .attr("y", d => y(d.value))
        .attr("width", x.bandwidth())
        .attr("height", d => (height - 20) - y(d.value))
        .attr("fill", "#2563eb")
        .on("click", (_ev, d) => {
          emit("barSelected", d.label);
        });
      """
        .trimIndent()

    val frame =
      D3LiveHostedEngine.compile(
        sceneId = "test_bar",
        code = script,
        dataRaw = """[{"label":"Q1","value":40},{"label":"Q2","value":80}]""",
        stateRaw = "{}",
        width = 320.0,
        height = 200.0,
        theme = "light",
        trusted = true,
        currentColorArgb = 0xFF18181B.toInt(),
        context = appContext,
      )

    assertThat(frame.ok).isTrue()
    assertThat(frame.ae2d.size).isGreaterThan(32)
    assertThat(frame.ae2d.sliceArray(0 until 4).decodeToString()).isEqualTo("AE2D")
    assertThat(frame.picks).hasSize(2)
    assertThat(frame.picks[0].id).isEqualTo("bar-Q1")
    assertThat(frame.picks[1].id).isEqualTo("bar-Q2")

    val q2 = frame.picks[1]
    val cx = q2.x + q2.width * 0.5f
    val cy = q2.y + q2.height * 0.5f
    val picked = hitTestD3Picks(frame.picks, cx, cy)
    assertThat(picked?.id).isEqualTo("bar-Q2")

    val clickEv =
      JSONObject().put("type", "click").put("x", cx.toDouble()).put("y", cy.toDouble()).toString()
    val patched = D3LiveHostedEngine.dispatch("test_bar", clickEv, appContext)
    assertThat(patched.ok).isTrue()
    assertThat(patched.emitted).hasSize(1)
    assertThat(patched.emitted[0].name).isEqualTo("barSelected")
    assertThat(patched.emitted[0].payloadJson).isEqualTo("\"Q2\"")

    D3LiveHostedEngine.drop("test_bar")
  }

  @Test
  fun blocksNetworkFetchWithDl301Diagnostic() {
    val bad =
      D3LiveHostedEngine.compile(
        sceneId = "bad_fetch",
        code = """d3.csv("https://evil.example/data.csv");""",
        dataRaw = null,
        stateRaw = null,
        width = 300.0,
        height = 200.0,
        theme = "light",
        trusted = false,
        currentColorArgb = 0xFF18181B.toInt(),
        context = appContext,
      )
    assertThat(bad.ok).isFalse()
    assertThat(bad.diagnostics).isNotEmpty()
    assertThat(bad.diagnostics[0].code).isEqualTo("DL301")
  }

  @Test
  fun linksCarryEndpointsAndSelectionHelpersBehave() {
    val script =
      """
      const n = [{id: "API", x: 30, y: 30}, {id: "DB", x: 250, y: 150}];
      svg.selectAll("line").data([{source: n[0], target: n[1]}]).join("line")
        .attr("x1", d => d.source.x).attr("y1", d => d.source.y)
        .attr("x2", d => d.target.x).attr("y2", d => d.target.y).attr("stroke", "#888");
      svg.selectAll("circle").data(n).join("circle").attr("id", d => d.id)
        .attr("cx", d => d.x).attr("cy", d => d.y).attr("r", 10);
      svg.append("g").call(d3.brush().extent([[0, 0], [width, height]]));
      """
        .trimIndent()
    val frame =
      D3LiveHostedEngine.compile(
        sceneId = "graph",
        code = script,
        dataRaw = null,
        stateRaw = null,
        width = 300.0,
        height = 200.0,
        theme = "light",
        trusted = true,
        currentColorArgb = 0xFF18181B.toInt(),
        context = appContext,
      )
    assertThat(frame.ok).isTrue()
    val edge = frame.picks.first { it.kind == "edge" }
    assertThat(edge.from).isEqualTo("API")
    assertThat(edge.to).isEqualTo("DB")
    assertThat(edge.nodeId).isNotEmpty()
    assertThat(frame.hasBrushBehavior).isTrue()
    assertThat(frame.brushAxis).isEqualTo("xy")
    assertThat(d3PickInteractive(edge, edgeHits = false)).isFalse()
    assertThat(d3PickInteractive(edge, edgeHits = true)).isTrue()
    D3LiveHostedEngine.drop("graph")

    assertThat(parseSelectedMarks("""["a","b"]""")).containsExactly("a", "b").inOrder()
    assertThat(parseSelectedMarks("a, b")).containsExactly("a", "b").inOrder()
    assertThat(parseSelectedMarks(null)).isEmpty()
    assertThat(d3SelectionAfter(listOf("a"), "b", multi = true, toggle = true)).containsExactly("a", "b")
    assertThat(d3SelectionAfter(listOf("a", "b"), "a", multi = true, toggle = true)).containsExactly("b")
    assertThat(d3SelectionAfter(listOf("a"), "b", multi = false, toggle = true)).containsExactly("b")
    assertThat(d3BrushSelection("x", 50f to 5f, 10f to 9f).toString()).isEqualTo("[10,50]")
    assertThat(d3BrushSelection("xy", 50f to 5f, 10f to 9f).toString()).isEqualTo("[[10,5],[50,9]]")
  }

  @Test
  fun lazyChunksLoadOnDemandAndAccelerateHeavyKernelsInSingleBoa() {
    com.google.aetherux.render.ScriptModules.unregister(D3_LIVE_MODULE_NAME)
    D3LiveHostedEngine.resetForTesting()

    // 1. Core bar chart keeps all 7 specialist chunks unloaded.
    val bar =
      D3LiveHostedEngine.compile(
        sceneId = "lazy_bar",
        code =
          """
          const x = d3.scaleBand().domain(["A", "B"]).range([10, 200]);
          const y = d3.scaleLinear().domain([0, 10]).range([150, 10]);
          svg.selectAll("rect").data([4, 9]).join("rect")
            .attr("x", (_, i) => x(["A", "B"][i])).attr("y", d => y(d))
            .attr("width", x.bandwidth()).attr("height", d => y(0) - y(d))
            .attr("fill", d3.schemeTableau10[0]);
          """
            .trimIndent(),
        dataRaw = null,
        stateRaw = null,
        width = 240.0,
        height = 180.0,
        theme = "light",
        trusted = true,
        currentColorArgb = 0xFF18181B.toInt(),
        context = appContext,
      )
    assertThat(bar.ok).isTrue()
    val afterBar =
      com.google.aetherux.render.ScriptModules.call(D3_LIVE_MODULE_NAME, "D3LiveHost.loadedChunks")
    assertThat(afterBar).isEqualTo(com.google.aetherux.render.ScriptModules.Value.Json("[]"))
    D3LiveHostedEngine.drop("lazy_bar")

    // 2. Geo projection + graticule loads ONLY `geo`.
    val geo =
      D3LiveHostedEngine.compile(
        sceneId = "lazy_geo",
        code =
          """
          const path = d3.geoPath(d3.geoNaturalEarth1().scale(70).translate([160, 100]));
          svg.append("path").attr("d", path(d3.geoGraticule10())).attr("fill", "none").attr("stroke", "#64748b");
          """
            .trimIndent(),
        dataRaw = null,
        stateRaw = null,
        width = 320.0,
        height = 200.0,
        theme = "light",
        trusted = true,
        currentColorArgb = 0xFF18181B.toInt(),
        context = appContext,
      )
    assertWithMessage("geo diags=${geo.diagnostics}").that(geo.ok).isTrue()
    assertThat(geo.ae2d.sliceArray(0 until 4).decodeToString()).isEqualTo("AE2D")
    val afterGeo =
      com.google.aetherux.render.ScriptModules.call(D3_LIVE_MODULE_NAME, "D3LiveHost.loadedChunks")
    assertThat(afterGeo).isEqualTo(com.google.aetherux.render.ScriptModules.Value.Json("""["geo"]"""))
    D3LiveHostedEngine.drop("lazy_geo")

    // The Boa-free `d3-live` kernel extension is bound in the module's realm.
    val kernels =
      com.google.aetherux.render.ScriptModules.call(D3_LIVE_MODULE_NAME, "D3LiveHost.nativeKernels")
    assertThat(kernels)
      .isEqualTo(com.google.aetherux.render.ScriptModules.Value.Json("""["contours","delaunay","force"]"""))

    // 3. Heavy 200-node x 300-tick forceSimulation loads `force` and completes inside the
    //    single-Boa ceiling via the native force kernel (pure Boa JS takes ~100 s).
    val force =
      D3LiveHostedEngine.compile(
        sceneId = "lazy_force",
        code =
          """
          const nodes = Array.from({length: 200}, (_, i) => ({id: i}));
          const links = Array.from({length: 300}, (_, i) => ({source: i % 200, target: (i * 7 + 3) % 200}));
          const sim = d3.forceSimulation(nodes)
            .force("charge", d3.forceManyBody().strength(-30))
            .force("link", d3.forceLink(links).distance(20))
            .force("center", d3.forceCenter(160, 100))
            .stop();
          sim.tick(300);
          emit("alpha", +sim.alpha().toFixed(4));
          svg.append("circle").attr("cx", nodes[0].x).attr("cy", nodes[0].y).attr("r", 4).attr("fill", "#2563eb");
          """
            .trimIndent(),
        dataRaw = null,
        stateRaw = null,
        width = 320.0,
        height = 200.0,
        theme = "light",
        trusted = true,
        currentColorArgb = 0xFF18181B.toInt(),
        context = appContext,
      )
    assertWithMessage("force diags=${force.diagnostics}").that(force.ok).isTrue()
    assertThat(force.emitted).hasSize(1)
    assertThat(force.emitted[0].payloadJson.toDouble()).isLessThan(0.01)
    D3LiveHostedEngine.drop("lazy_force")
  }
}
