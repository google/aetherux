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

import android.os.Build
import android.os.Process
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.platform.io.PlatformTestStorageRegistry
import com.google.aetherux.render.LayoutCache
import java.io.File
import java.io.IOException
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * ART runner (emulator or device) for [RenderBenchmarkHarness]: the same measurement as the
 * Robolectric `ClientRenderBenchmarkTest`, but on ART with the real frame loop, so JNI annotations
 * (`@CriticalNative`/`@FastNative`) and ART's JIT/AOT behave as they do in production.
 *
 * Golden routes are packaged as APK assets under `routes/`. The JSON result is written to test
 * storage as [RenderBenchmarkHarness.JSON_FILE_NAME] (it lands in the test's undeclared outputs),
 * to the app's external files dir (so `BaselineProfileAbDriver` can read it back over the shell)
 * and logged under the [TAG] logcat tag.
 *
 * Instrumentation options (`--instrumentation_options=key=value,...` under Bazel, `-e key value`
 * under `am instrument`):
 * - `aether_bench_note`: free-form tag recorded in the JSON.
 * - `aether_bench_updates=false`: skips the update scenario.
 * - `aether_bench_out=<name>`: file name for the external-files copy (default
 *   [RenderBenchmarkHarness.JSON_FILE_NAME]).
 * - `aether_bench_save_profile=true`: after the run, asks ART to flush the in-memory JIT profile to
 *   disk (SIGUSR1 to this process) so `pm dump-profiles` sees the whole run. Used to regenerate the
 *   SDK baseline profile (see `device_benchmark/make_baseline_profile.py`).
 */
@RunWith(AndroidJUnit4::class)
class ClientRenderDeviceBenchmark {

  @get:Rule val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  @Test
  fun clientRenderBenchmarkAcrossGoldenRoutes() {
    val instrumentation = InstrumentationRegistry.getInstrumentation()
    val assets = instrumentation.targetContext.assets
    val args = InstrumentationRegistry.getArguments()
    val note = args.getString("aether_bench_note") ?: ""
    val json =
      RenderBenchmarkHarness(
          composeTestRule = composeTestRule,
          environment = environment(),
          loadRoute = { path ->
            try {
              assets.open("routes/" + path.substringAfterLast('/')).use { it.readBytes() }
            } catch (_: IOException) {
              null
            }
          },
          note = note,
          runUpdateScenario = args.getString("aether_bench_updates") != "false",
        )
        .run()

    publish(args.getString("aether_bench_out") ?: RenderBenchmarkHarness.JSON_FILE_NAME, json)
    if (args.getString("aether_bench_save_profile") == "true") saveJitProfile()
  }

  companion object {
    internal const val TAG = "AetherRenderBench"
    private const val LOG_CHUNK = 3000
    private const val SIGUSR1 = 10
    private const val PROFILE_FLUSH_WAIT_MS = 5_000L

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
      loadStyleTable()
    }

    /**
     * Loads the app's linked StyleTable (asset `style_table.pb`, from `route_goldens_native`). The
     * route assets are linked against it: their nodes name style sets in this table, as a shipped
     * client's do, so it must be loaded before the first mount.
     */
    internal fun loadStyleTable() {
      val assets = InstrumentationRegistry.getInstrumentation().targetContext.assets
      val bytes = assets.open(STYLE_TABLE_ASSET).use { it.readBytes() }
      check(LayoutCache.loadStyleTable(bytes)) { "LayoutCache rejected $STYLE_TABLE_ASSET" }
    }

    private const val STYLE_TABLE_ASSET = "style_table.pb"

    /** `art-<emulator|device>-<abi>-api<N>-<model>`. */
    internal fun environment(): String {
      val emulator =
        Build.HARDWARE.contains("ranchu") ||
          Build.HARDWARE.contains("goldfish") ||
          Build.FINGERPRINT.contains("generic")
      val kind = if (emulator) "emulator" else "device"
      return "art-$kind-${Build.SUPPORTED_ABIS.firstOrNull() ?: "?"}-api${Build.VERSION.SDK_INT}" +
        "-${Build.MODEL.replace(' ', '_')}"
    }

    /**
     * Writes [text] to test storage (undeclared outputs; a no-op when the run was not started by
     * the Bazel test runner), to `<external files dir>/<name>` and, chunked, to logcat.
     */
    internal fun publish(name: String, text: String) {
      try {
        PlatformTestStorageRegistry.getInstance().openOutputFile(name).use {
          it.write(text.toByteArray())
        }
      } catch (e: IOException) {
        Log.w(TAG, "test storage unavailable for $name", e)
      }
      val dir = InstrumentationRegistry.getInstrumentation().targetContext.getExternalFilesDir(null)
      if (dir != null) {
        File(dir, name).writeText(text)
        Log.i(TAG, "wrote ${File(dir, name).absolutePath}")
      }
      // Logcat truncates long lines; chunk so the text can also be recovered from the log.
      text.chunked(LOG_CHUNK).forEachIndexed { i, chunk -> Log.i(TAG, "$name[$i]: $chunk") }
    }

    /**
     * SIGUSR1 makes ART's signal catcher save the JIT profile of this process (what
     * `ProfileInstallReceiver`'s SAVE_PROFILE action does); the save is asynchronous, so wait.
     */
    private fun saveJitProfile() {
      Process.sendSignal(Process.myPid(), SIGUSR1)
      Thread.sleep(PROFILE_FLUSH_WAIT_MS)
    }
  }
}
