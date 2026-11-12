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

package com.google.aetherux

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import com.google.aetherux.adapter.RenderTelemetry
import com.google.aetherux.adapter.Telemetry
import com.google.aetherux.adapter.TelemetryAdapter
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportCanvas
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.common.truth.Truth.assertThat
import java.io.File
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Robolectric (`GraphicsMode.Mode.NATIVE`, HotSpot) runner for [RenderBenchmarkHarness].
 *
 * Absolute numbers are *not* device numbers -- HotSpot ignores `@CriticalNative`/`@FastNative` and
 * the frame loop is simulated -- so use them for A/B deltas between CLs. The JSON goes to
 * `$TEST_UNDECLARED_OUTPUTS_DIR/android_render_benchmark.json`; tag a run with
 * `--test_env=AETHER_BENCH_NOTE=...`.
 *
 * A/B mode: `--test_env=AETHER_BENCH_AB=<flag>[,<flag>...]` (names from [PerfFlags.names]) runs
 * [RenderBenchmarkHarness.runAb] per flag instead and writes `android_ab_<flag>_off.json` and
 * `android_ab_<flag>_on.json`. `--test_env=AETHER_BENCH_LAZY_MIN_ITEMS=<n>` overrides
 * [PerfFlags.lazyScrollMinItems] for the run.
 *
 * The window is pinned to the Pixel 8 screen size of 411x914 dp (1080x2400 px @ 420 dpi) so lazy
 * containers see the same viewport as on-device Pixel 8 benchmarks.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h914dp-420dpi")
class ClientRenderBenchmarkTest {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private fun writeOutput(fileName: String, json: String) {
    val outDir = System.getenv("TEST_UNDECLARED_OUTPUTS_DIR")
    if (outDir != null) {
      val out = File(outDir, fileName)
      out.writeText(json)
      println("Wrote ${out.absolutePath}")
    } else {
      println(json)
    }
  }

  @Test
  fun clientRenderBenchmarkAcrossGoldenRoutes() {
    val originalMinItems = PerfFlags.lazyScrollMinItems
    val originalRepeaterWindow = PerfFlags.repeaterWindow
    System.getenv("AETHER_BENCH_LAZY_MIN_ITEMS")?.toIntOrNull()?.let {
      PerfFlags.lazyScrollMinItems = it
    }
    // 0 mounts every repeater item up front (the behavior before windowing).
    System.getenv("AETHER_BENCH_REPEATER_WINDOW")?.toIntOrNull()?.let {
      PerfFlags.repeaterWindow = it
    }
    try {
      val baseNote = System.getenv("AETHER_BENCH_NOTE") ?: ""
      val minItemsNote =
        if (PerfFlags.lazyScrollMinItems != originalMinItems) {
          "lazyScrollMinItems=${PerfFlags.lazyScrollMinItems}"
        } else {
          ""
        }
      val windowNote =
        if (PerfFlags.repeaterWindow != originalRepeaterWindow) {
          "repeaterWindow=${PerfFlags.repeaterWindow}"
        } else {
          ""
        }
      val harness =
        RenderBenchmarkHarness(
          composeTestRule = composeTestRule,
          environment = "robolectric-native-hotspot",
          loadRoute = { path -> TestLinker.goldenRoute(path) },
          note =
            listOf(baseNote, minItemsNote, windowNote).filter { it.isNotEmpty() }.joinToString(" "),
        )
      val abFlags =
        System.getenv("AETHER_BENCH_AB")
          ?.split(',')
          ?.map { it.trim() }
          ?.filter { it.isNotEmpty() }
          .orEmpty()
      if (abFlags.isEmpty()) {
        writeOutput(RenderBenchmarkHarness.JSON_FILE_NAME, harness.run())
      } else {
        for (flag in abFlags) {
          val (off, on) = harness.runAb(flag)
          writeOutput("android_ab_${flag}_off.json", off)
          writeOutput("android_ab_${flag}_on.json", on)
        }
      }
    } finally {
      PerfFlags.lazyScrollMinItems = originalMinItems
      PerfFlags.repeaterWindow = originalRepeaterWindow
    }
  }

  @Test
  fun renderTelemetryCapturesEndToEndClientRenderLatency() {
    RenderTelemetry.reset()
    var startedSurface: String? = null
    var completedSurface: String? = null
    var completedDurationMs: Long = -1L
    var completedSuccess = false

    val adapter =
      object : TelemetryAdapter {
        override fun onElementImpression(elementId: String, metadata: Map<String, String>) {}

        override fun onElementClick(elementId: String, metadata: Map<String, String>) {}

        override fun onRenderStart(surfaceId: String) {
          startedSurface = surfaceId
        }

        override fun onRenderComplete(surfaceId: String, durationMs: Long, success: Boolean) {
          completedSurface = surfaceId
          completedDurationMs = durationMs
          completedSuccess = success
        }
      }
    Telemetry.register(adapter)

    val stateStore = StateStore()
    val viewportState = UiViewportState()
    applySerializedLayout(
      TestLinker.goldenRoute("core/test/search_dashboard.pb"),
      viewportState,
      stateStore,
    )

    composeTestRule.setContent {
      UiViewportCanvas(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()

    assertThat(startedSurface).isEqualTo("dashboard_root")
    assertThat(completedSurface).isEqualTo("dashboard_root")
    assertThat(completedSuccess).isTrue()
    assertThat(completedDurationMs).isAtLeast(1L)
    val durationUs = RenderTelemetry.lastDurationUs("dashboard_root")
    assertThat(durationUs).isNotNull()
    assertThat(durationUs!!).isGreaterThan(0L)
  }

  companion object {
    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }
}
