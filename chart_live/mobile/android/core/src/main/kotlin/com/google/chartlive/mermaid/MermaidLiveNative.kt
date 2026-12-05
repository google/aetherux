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

package com.google.chartlive.mermaid

import com.google.chartlive.scene.ChartScene
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** How a diagram is colored. */
enum class MermaidTheme {
  LIGHT,
  DARK,
  /** Follows the system: drawn with theme tokens, resolved light or dark at draw time. */
  AUTO,
}

/**
 * The JNI entry points of `libmermaid_live_ffi.so` (the `mermaid-live-ffi` crate, feature `jni`).
 */
object MermaidLiveNative {
  const val THEME_LIGHT = 0
  const val THEME_DARK = 1
  const val THEME_CSS_VARS = 2
  const val STREAMING = 1 shl 4
  /** Also report edges, transitions and relationships as `edge` hit targets. */
  const val EDGE_HITS = 1 shl 5

  const val OUTPUT_SVG = 0
  const val OUTPUT_CL2D = 1
  const val OUTPUT_AE2D = 2
  const val OUTPUT_REPORT_JSON = 3

  init {
    System.loadLibrary("mermaid_live_ffi")
  }

  /** One output (`OUTPUT_*`) for `code`; null on an internal error. */
  @JvmStatic external fun render(code: String, flags: Int, output: Int): ByteArray?

  /** `[CL2D length: u32 LE][CL2D][report JSON]`; null on an internal error. */
  @JvmStatic external fun renderBundle(code: String, flags: Int): ByteArray?
}

/** Renders Mermaid source with the native compiler. Thread-safe; call it off the main thread. */
object MermaidRenderer {
  /** The compiler flags for [theme], [streaming] and [edgeHits]. */
  fun flags(theme: MermaidTheme, streaming: Boolean, edgeHits: Boolean = false): Int {
    val t =
      when (theme) {
        MermaidTheme.LIGHT -> MermaidLiveNative.THEME_LIGHT
        MermaidTheme.DARK -> MermaidLiveNative.THEME_DARK
        MermaidTheme.AUTO -> MermaidLiveNative.THEME_CSS_VARS
      }
    return t or
      (if (streaming) MermaidLiveNative.STREAMING else 0) or
      (if (edgeHits) MermaidLiveNative.EDGE_HITS else 0)
  }

  /**
   * Renders [code] to a scene and report (about 50 µs for a typical diagram). With [edgeHits],
   * edges are hit targets too (`kind == "edge"`).
   */
  fun render(
    code: String,
    theme: MermaidTheme = MermaidTheme.AUTO,
    streaming: Boolean = false,
    edgeHits: Boolean = false,
  ): MermaidRender {
    val bundle =
      MermaidLiveNative.renderBundle(code, flags(theme, streaming, edgeHits))
        ?: throw IllegalStateException("Mermaid-Live failed to render")
    return decodeBundle(bundle)
  }

  /** Checks [code] without keeping a drawing. */
  fun validate(code: String, streaming: Boolean = false): MermaidReport {
    val json =
      MermaidLiveNative.render(
        code,
        flags(MermaidTheme.LIGHT, streaming),
        MermaidLiveNative.OUTPUT_REPORT_JSON,
      ) ?: throw IllegalStateException("Mermaid-Live failed to validate")
    return MermaidReport.parse(String(json, Charsets.UTF_8))
  }

  /** Splits `renderBundle`'s output. The scene is null when nothing was drawn. */
  fun decodeBundle(bundle: ByteArray): MermaidRender {
    require(bundle.size >= 4) { "Mermaid-Live bundle is truncated" }
    val n = ByteBuffer.wrap(bundle, 0, 4).order(ByteOrder.LITTLE_ENDIAN).int
    require(n >= 0 && n <= bundle.size - 4) { "Mermaid-Live bundle is truncated" }
    val report = MermaidReport.parse(String(bundle, 4 + n, bundle.size - 4 - n, Charsets.UTF_8))
    val scene = if (report.drawn) ChartScene.decode(bundle.copyOfRange(4, 4 + n)) else null
    return MermaidRender(scene, report)
  }
}
