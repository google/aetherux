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

package com.google.chartlive.d3

import com.google.chartlive.scene.ChartScene
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Theme palette exposed to D3-Live scripts (`theme` binding). */
enum class D3Theme {
  LIGHT,
  DARK,
  AUTO,
}

/**
 * JNI bindings to `libd3_live_ffi.so` for standalone (non-Aether) Android hosts.
 *
 * Aether clients load `d3-live` inside Aether's single Boa runtime via `script_modules` and do not
 * link this library.
 */
object D3LiveNative {
  const val THEME_LIGHT = 0
  const val THEME_DARK = 1
  const val THEME_AUTO = 2

  const val OUTPUT_SVG = 0
  const val OUTPUT_CL2D = 1
  const val OUTPUT_AE2D = 2
  const val OUTPUT_REPORT_JSON = 3

  init {
    System.loadLibrary("d3_live_ffi")
  }

  /** Renders one output (`OUTPUT_*`) for [code] and [dataJson]; null on internal error. */
  @JvmStatic
  external fun render(
    code: String,
    dataJson: String,
    width: Int,
    height: Int,
    flags: Int,
    output: Int,
  ): ByteArray?

  /** Returns `[CL2D length: u32 LE][CL2D][report JSON]`; null on internal error. */
  @JvmStatic
  external fun renderBundle(
    code: String,
    dataJson: String,
    width: Int,
    height: Int,
    flags: Int,
  ): ByteArray?

  /** Dispatches [eventJson] against [sceneId] on the calling worker thread's warm engine. */
  @JvmStatic external fun dispatchBundle(sceneId: String, eventJson: String): ByteArray?

  /**
   * Runs a chart-live AI helper (`chart_live_ai::ffi_call`): JSON in, JSON out, no network.
   * Ops: `select`, `edit_messages`, `repair_message`, `extract_code`, `check_constraints`,
   * `build_request`, `parse_response`, `voice_setup`, `tool_action`.
   */
  @JvmStatic external fun aiCall(requestJson: String): String
}

/** Thread-safe standalone D3 v7 chart renderer; invoke off the UI thread. */
object D3Renderer {
  fun flags(theme: D3Theme): Int =
    when (theme) {
      D3Theme.LIGHT -> D3LiveNative.THEME_LIGHT
      D3Theme.DARK -> D3LiveNative.THEME_DARK
      D3Theme.AUTO -> D3LiveNative.THEME_AUTO
    }

  /** Renders [code] with optional JSON [dataJson] into a [ChartScene] and [D3Report]. */
  fun render(
    code: String,
    dataJson: String = "[]",
    width: Int = 640,
    height: Int = 400,
    theme: D3Theme = D3Theme.AUTO,
  ): D3Render {
    val bundle =
      D3LiveNative.renderBundle(code, dataJson, width, height, flags(theme))
        ?: throw IllegalStateException("D3-Live failed to render")
    return decodeBundle(bundle)
  }

  /** Validates [code] and returns structured `DL*` diagnostics and hit metadata. */
  fun validate(
    code: String,
    dataJson: String = "[]",
    width: Int = 640,
    height: Int = 400,
  ): D3Report {
    val jsonBytes =
      D3LiveNative.render(
        code,
        dataJson,
        width,
        height,
        D3LiveNative.THEME_LIGHT,
        D3LiveNative.OUTPUT_REPORT_JSON,
      ) ?: throw IllegalStateException("D3-Live failed to validate")
    return D3Report.parse(String(jsonBytes, Charsets.UTF_8))
  }

  /** Decodes `[CL2D length: u32 LE][CL2D][report JSON]`. */
  fun decodeBundle(bundle: ByteArray): D3Render {
    require(bundle.size >= 4) { "D3-Live bundle is truncated" }
    val n = ByteBuffer.wrap(bundle, 0, 4).order(ByteOrder.LITTLE_ENDIAN).int
    require(n >= 0 && n <= bundle.size - 4) { "D3-Live bundle is truncated" }
    val report = D3Report.parse(String(bundle, 4 + n, bundle.size - 4 - n, Charsets.UTF_8))
    val scene = if (report.drawn && n > 0) ChartScene.decode(bundle.copyOfRange(4, 4 + n)) else null
    return D3Render(scene, report)
  }
}
