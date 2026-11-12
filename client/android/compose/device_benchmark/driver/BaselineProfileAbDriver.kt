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

import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.platform.io.PlatformTestStorageRegistry
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Baseline-profile A/B and profile generation for the ART benchmark, Macrobenchmark style.
 *
 * Compilation state is per package and only takes effect in a new process, so the measured code
 * can't switch it for itself. This driver is a separate package: through the shell (UiAutomation)
 * it sets the compilation state of the benchmark app(s) installed as `support_apps`, then starts
 * each measurement as its own `am instrument` (a fresh process) and reads the JSON back from the
 * app's external files dir. Everything happens on one emulator in one session, with variants
 * interleaved (rotated order per repetition) so drift hits all of them.
 *
 * Variants (instrumentation option `aether_ab_variants`, comma separated; default all three):
 * - `jit`: `cmd package compile --reset` (profiles cleared, dex verified, no AOT code): what a
 *   sideloaded or freshly installed app runs before any profile arrives.
 * - `bp_full`: reset, then `ProfileInstallReceiver` INSTALL_PROFILE (writes the APK's
 *   `assets/dexopt/baseline.prof`: AndroidX/Compose rules + the SDK's `baseline-prof.txt`), then
 *   `cmd package compile -f -m speed-profile`: what Play / profileinstaller give users.
 * - `bp_androidx`: the same on [NO_SDK_PROFILE_PACKAGE], an identical APK whose merged profile has
 *   all SDK rules (`com/google/aetherux/`, `com/google/api/expr/`, `com/google/protobuf/`) removed,
 *   i.e. the app before the SDK shipped a profile.
 *
 * Each (variant, repetition) runs `aether_ab_cold_runs` fresh-process cold runs
 * (`ClientRenderColdMountBenchmark`) and one warm run (`ClientRenderDeviceBenchmark`, the harness).
 * Output files (undeclared outputs): `cold_<variant>_r<rep>_<i>.json`,
 * `warm_<variant>_r<rep>.json`, `ab_driver_log.txt` (every shell command, its output and the
 * package's dexopt state after preparation).
 *
 * `aether_ab_mode=generate` instead records a JIT profile of one cold and one warm run of the main
 * app (both flush it with SIGUSR1) and dumps it with `pm dump-profiles --dump-classes-and-methods`
 * as `generated_profile_raw.txt`; feed that to `device_benchmark/make_baseline_profile.py` to
 * refresh `sdk/src/main/baseline-prof.txt`.
 */
@RunWith(AndroidJUnit4::class)
class BaselineProfileAbDriver {

  private val instrumentation = InstrumentationRegistry.getInstrumentation()
  private val args = InstrumentationRegistry.getArguments()
  private val log = StringBuilder()

  @Test
  fun run() {
    try {
      when (val mode = args.getString("aether_ab_mode") ?: "ab") {
        "ab" -> abRuns()
        "generate" -> generateProfile()
        else -> throw IllegalArgumentException("unknown aether_ab_mode=$mode")
      }
    } finally {
      publish("ab_driver_log.txt", log.toString())
    }
  }

  // --- Modes -------------------------------------------------------------------------------------

  private fun abRuns() {
    val variants =
      (args.getString("aether_ab_variants") ?: "jit,bp_full,bp_androidx")
        .split(',')
        .map { it.trim() }
        .filter { it.isNotEmpty() }
    val reps = args.getString("aether_ab_reps")?.toInt() ?: 3
    val coldRuns = args.getString("aether_ab_cold_runs")?.toInt() ?: 2
    val updates = args.getString("aether_bench_updates") ?: "false"
    val failures = mutableListOf<String>()
    for (rep in 1..reps) {
      val order = variants.indices.map { variants[(it + rep - 1) % variants.size] }
      note("=== repetition $rep order=$order")
      for (variant in order) {
        val pkg = if (variant == "bp_androidx") NO_SDK_PROFILE_PACKAGE else MAIN_PACKAGE
        if (!prepare(variant, pkg)) {
          failures += "prepare $variant r$rep"
          continue
        }
        for (i in 1..coldRuns) {
          val name = "cold_${variant}_r${rep}_${i}.json"
          if (!measure(pkg, COLD_CLASS, name, "$variant:r$rep:cold$i", emptyMap())) {
            failures += name
          }
        }
        val name = "warm_${variant}_r${rep}.json"
        val warmExtra = mapOf("aether_bench_updates" to updates)
        if (!measure(pkg, WARM_CLASS, name, "$variant:r$rep", warmExtra)) failures += name
      }
    }
    note("failures: $failures")
    assertTrue("A/B steps failed: $failures (see ab_driver_log.txt)", failures.isEmpty())
  }

  private fun generateProfile() {
    val pkg = MAIN_PACKAGE
    check(prepare("jit", pkg)) { "reset failed" }
    val save = mapOf("aether_bench_save_profile" to "true")
    check(measure(pkg, COLD_CLASS, "generate_cold.json", "generate:cold", save))
    check(measure(pkg, WARM_CLASS, "generate_warm.json", "generate:warm", save))
    sh("pm dump-profiles --dump-classes-and-methods $pkg")
    val profile = sh("cat /data/misc/profman/$pkg-primary.prof.txt", logOutput = false)
    note("dumped profile: ${profile.lines().size} lines")
    check(profile.lines().size > 100) { "profile dump looks empty" }
    publish("generated_profile_raw.txt", profile)
  }

  // --- Steps -------------------------------------------------------------------------------------

  /** Puts [pkg] into the compilation state of [variant]; false if that could not be verified. */
  private fun prepare(variant: String, pkg: String): Boolean {
    sh("am force-stop $pkg")
    val reset = sh("cmd package compile --reset $pkg")
    if (!reset.contains("Success")) return false
    when (variant) {
      "jit" -> {}
      "bp_full",
      "bp_androidx" -> {
        // FLAG_INCLUDE_STOPPED_PACKAGES (0x20): the app was just force-stopped.
        val install =
          sh(
            "am broadcast -f 32 -a androidx.profileinstaller.action.INSTALL_PROFILE " +
              "-n $pkg/androidx.profileinstaller.ProfileInstallReceiver"
          )
        // ProfileInstaller.RESULT_INSTALL_SUCCESS = 1.
        if (!install.contains("result=1")) return false
        val compile = sh("cmd package compile -f -m speed-profile $pkg")
        if (!compile.contains("Success")) return false
      }
      else -> throw IllegalArgumentException("unknown variant $variant")
    }
    sh("pm art dump $pkg")
    return true
  }

  /** Runs [testClass] of [pkg] in a fresh process and publishes its JSON as [outName]. */
  private fun measure(
    pkg: String,
    testClass: String,
    outName: String,
    benchNote: String,
    extra: Map<String, String>,
  ): Boolean {
    val options =
      (mapOf(
          "class" to testClass,
          "aether_bench_note" to benchNote,
          "aether_bench_out" to outName,
        ) + extra)
        .entries
        .joinToString(" ") { "-e ${it.key} ${it.value}" }
    val startMs = SystemClock.elapsedRealtime()
    val out = sh("am instrument -w $options $pkg/androidx.test.runner.AndroidJUnitRunner")
    note("  ${(SystemClock.elapsedRealtime() - startMs) / 1000}s for $outName")
    if (!out.contains("OK (1 test)")) return false
    val path = "/sdcard/Android/data/$pkg/files/$outName"
    val json = sh("cat $path", logOutput = false)
    sh("rm $path")
    if (!json.trimStart().startsWith("{")) {
      note("  unreadable $path: ${json.take(300)}")
      return false
    }
    publish(outName, json)
    return true
  }

  // --- Plumbing ----------------------------------------------------------------------------------

  /** Runs [command] as the shell user (no shell syntax: no pipes or redirects). */
  private fun sh(command: String, logOutput: Boolean = true): String {
    val pfd = instrumentation.uiAutomation.executeShellCommand(command)
    val out = ParcelFileDescriptor.AutoCloseInputStream(pfd).use { it.readBytes().decodeToString() }
    note("$ $command")
    if (logOutput) note(out.trimEnd().take(MAX_LOGGED_OUTPUT).prependIndent("    "))
    return out
  }

  private fun note(line: String) {
    Log.i(TAG, line)
    log.appendLine(line)
  }

  private fun publish(name: String, text: String) {
    PlatformTestStorageRegistry.getInstance().openOutputFile(name).use {
      it.write(text.toByteArray())
    }
  }

  private companion object {
    const val TAG = "AetherBpDriver"
    const val MAIN_PACKAGE = "com.google.aetherux.bench"
    const val NO_SDK_PROFILE_PACKAGE = "com.google.aetherux.bench.nosdkprofile"
    const val COLD_CLASS = "com.google.aetherux.ClientRenderColdMountBenchmark"
    const val WARM_CLASS = "com.google.aetherux.ClientRenderDeviceBenchmark"
    const val MAX_LOGGED_OUTPUT = 4000
  }
}
