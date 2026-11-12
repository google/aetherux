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

import android.os.Process
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.render.LocalViewportHandle
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import java.util.Locale
import org.junit.Assert.assertNotNull
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * First-execution ("cold") Client Render timings: what a baseline profile is supposed to improve.
 *
 * [RenderBenchmarkHarness] deliberately hides cold costs (it prewarms three routes and discards
 * warmup iterations), so its medians say little about AOT vs JIT. This runner must start in a fresh
 * process (`BaselineProfileAbDriver` starts one `am instrument` per sample) and then, in
 * [RenderBenchmarkHarness.GOLDEN_ROUTES] order after an empty-screen mount, mounts every route
 * exactly [MOUNTS_PER_ROUTE] times: the first mount is the first execution of whatever code that
 * route needs beyond the routes before it, the second shows how much of that was one-off.
 *
 * The mount is the harness's: fresh `UiViewportState`/`StateStore`, `applySerializedLayout`
 * (`parseUs`), then publishing the route into an already-composed host and waiting for idle
 * (`composeUs`). The JSON uses the harness schema (one sample per stat, so p50 = p90 = mean) plus
 * per-route `firstUs`/`secondUs` (total of the first/second mount), so `tools/bench_compare.py` can
 * compare two cold runs directly. Written as [JSON_FILE_NAME] (or `aether_bench_out`) like
 * [ClientRenderDeviceBenchmark]; honours `aether_bench_note` and `aether_bench_save_profile`.
 *
 * Deliberately not part of the `aether_client_render_device_benchmark` target (that target's
 * process is warm by the time a second test class would run).
 */
@RunWith(AndroidJUnit4::class)
class ClientRenderColdMountBenchmark {

  @get:Rule val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private class Mount(val id: Int, val rootId: String, val vs: UiViewportState, val ss: StateStore)

  private class Sample(val parseUs: Long, val composeUs: Long) {
    val totalUs: Long
      get() = parseUs + composeUs
  }

  private val active = mutableStateOf<Mount?>(null)
  private var mountCounter = 0

  @Test
  fun coldFirstMountAcrossGoldenRoutes() {
    val instrumentation = InstrumentationRegistry.getInstrumentation()
    val assets = instrumentation.targetContext.assets
    val args = InstrumentationRegistry.getArguments()
    val note = args.getString("aether_bench_note") ?: ""
    val processStartMs = SystemClock.uptimeMillis() - Process.getStartUptimeMillis()

    // Host content only (no Aether code yet), like an app screen that is about to show a route.
    val hostStartNs = System.nanoTime()
    composeTestRule.setContent {
      Box(propagateMinConstraints = true) {
        val m = active.value
        if (m != null) {
          key(m.id) {
            CompositionLocalProvider(
              LocalViewportState provides m.vs,
              LocalViewportHandle provides m.vs.getRawHandleOrZero(),
            ) {
              Theme {
                RenderComposeNode(nodeId = m.rootId, viewportState = m.vs, stateStore = m.ss)
              }
            }
          }
        }
      }
    }
    composeTestRule.waitForIdle()
    val hostUs = (System.nanoTime() - hostStartNs) / 1_000L

    val routes =
      listOf("_empty_mount" to emptyScreenBytes()) +
        RenderBenchmarkHarness.GOLDEN_ROUTES.map { path ->
          val name = path.substringAfterLast('/')
          name.removeSuffix(".pb") to assets.open("routes/$name").use { it.readBytes() }
        }
    val results = routes.map { (name, bytes) ->
      Triple(name, bytes, List(MOUNTS_PER_ROUTE) { mountOnce(name, bytes) })
    }

    val json = renderJson(note, hostUs, processStartMs, results)
    ClientRenderDeviceBenchmark.publish(args.getString("aether_bench_out") ?: JSON_FILE_NAME, json)
    if (args.getString("aether_bench_save_profile") == "true") {
      Process.sendSignal(Process.myPid(), SIGUSR1)
      Thread.sleep(PROFILE_FLUSH_WAIT_MS)
    }
  }

  private fun mountOnce(name: String, bytes: ByteArray): Sample {
    val vs = UiViewportState()
    val ss = StateStore()
    try {
      val parseStartNs = System.nanoTime()
      applySerializedLayout(bytes, vs, ss)
      val parseEndNs = System.nanoTime()
      val rootId = vs.getRootNodeId()
      assertNotNull("Root ID for $name", rootId)
      mountCounter += 1
      val m = Mount(mountCounter, rootId!!, vs, ss)
      val composeStartNs = System.nanoTime()
      composeTestRule.runOnUiThread { active.value = m }
      composeTestRule.waitForIdle()
      val composeEndNs = System.nanoTime()
      composeTestRule.runOnUiThread { active.value = null }
      composeTestRule.waitForIdle()
      return Sample((parseEndNs - parseStartNs) / 1_000L, (composeEndNs - composeStartNs) / 1_000L)
    } finally {
      vs.close()
      ss.close()
    }
  }

  private fun emptyScreenBytes(): ByteArray =
    UIScreen.newBuilder()
      .setScreenId("bench_empty")
      .setRoot(UINode.newBuilder().setId("bench_empty_root").setType(NodeType.NODE_TYPE_STACK))
      .build()
      .toByteArray()

  private fun stat(v: Long) = "{\"p50\":$v,\"p90\":$v,\"mean\":$v.0}"

  private fun aggregate(values: List<Long>): String {
    val sorted = values.sorted()
    val median = sorted[(sorted.size - 1) / 2]
    val mean = String.format(Locale.US, "%.1f", values.average())
    return "{\"median\":$median,\"mean\":$mean,\"sum\":${values.sum()},\"n\":${values.size}}"
  }

  private fun renderJson(
    note: String,
    hostUs: Long,
    processStartMs: Long,
    results: List<Triple<String, ByteArray, List<Sample>>>,
  ): String {
    val baseline = results.first().third.first()
    fun routeJson(r: Triple<String, ByteArray, List<Sample>>): String {
      val (name, bytes, samples) = r
      val first = samples[0]
      val second = samples[1]
      return "{\"route\":\"$name\",\"payloadBytes\":${bytes.size}," +
        "\"parseUs\":${stat(first.parseUs)},\"composeUs\":${stat(first.composeUs)}," +
        "\"composeMinusBaselineUs\":{\"p50\":${first.composeUs - baseline.composeUs}}," +
        "\"totalUs\":${stat(first.totalUs)},\"drawUs\":null,\"updateUs\":null," +
        "\"firstUs\":${stat(first.totalUs)},\"secondUs\":${stat(second.totalUs)}," +
        "\"secondParseUs\":${second.parseUs},\"secondComposeUs\":${second.composeUs}}"
    }
    val routes = results.drop(1)
    val firsts = routes.map { it.third[0] }
    val seconds = routes.map { it.third[1] }
    return buildString {
      append("{\n\"schemaVersion\":1,\n\"platform\":\"android\",\n")
      append("\"environment\":\"${ClientRenderDeviceBenchmark.environment()}\",\n")
      append("\"note\":\"${note.replace("\\", "\\\\").replace("\"", "'")}\",\n")
      append("\"timestampMs\":${System.currentTimeMillis()},\n")
      append("\"kind\":\"cold-first-mount\",\n")
      append("\"iterations\":{\"warmup\":0,\"measured\":1,\"mountsPerRoute\":$MOUNTS_PER_ROUTE},\n")
      append(
        "\"composeIncludes\":\"first mount in a fresh process: composition+measure+layout " +
          "until waitForIdle; routes run in GOLDEN_ROUTES order after an empty-screen mount\",\n"
      )
      append("\"hostSetContentUs\":$hostUs,\n")
      append("\"processAgeAtTestStartMs\":$processStartMs,\n")
      append("\"baseline\":${routeJson(results.first())},\n")
      append("\"routes\":[\n")
      append(routes.joinToString(",\n") { routeJson(it) })
      append("\n],\n\"suite\":{\"routes\":${routes.size},")
      append("\"parseUs\":${aggregate(firsts.map { it.parseUs })},")
      append("\"composeUs\":${aggregate(firsts.map { it.composeUs })},")
      append(
        "\"composeMinusBaselineUs\":" +
          "${aggregate(firsts.map { it.composeUs - baseline.composeUs })},"
      )
      append("\"totalUs\":${aggregate(firsts.map { it.totalUs })},")
      append("\"firstUs\":${aggregate(firsts.map { it.totalUs })},")
      append("\"secondUs\":${aggregate(seconds.map { it.totalUs })}")
      append("}\n}\n")
    }
  }

  companion object {
    const val JSON_FILE_NAME = "android_render_cold_mount.json"
    private const val MOUNTS_PER_ROUTE = 2
    private const val SIGUSR1 = 10
    private const val PROFILE_FLUSH_WAIT_MS = 5_000L

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
      ClientRenderDeviceBenchmark.loadStyleTable()
    }
  }
}
