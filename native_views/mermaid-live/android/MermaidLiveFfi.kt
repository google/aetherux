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

package com.google.chartlive.mermaid

/**
 * Minimal JNI binding for `mermaid-live-ffi`
 * (`Java_com_google_chartlive_mermaid_MermaidLiveFfi_render`).
 *
 * Distinct from `MermaidLiveNative` so apps that also include `mermaid-live-android` never hit a
 * duplicate-class conflict during DEX merging.
 */
object MermaidLiveFfi {
  const val THEME_LIGHT = 0
  const val THEME_DARK = 1
  const val THEME_CSS_VARS = 2
  const val FLAG_STREAMING = 1 shl 4
  /** Also report edges, transitions and relationships as `edge` hit targets. */
  const val FLAG_EDGE_HITS = 1 shl 5

  const val OUTPUT_SVG = 0
  const val OUTPUT_CL2D = 1
  const val OUTPUT_AE2D = 2
  const val OUTPUT_REPORT_JSON = 3

  val isAvailable: Boolean =
    runCatching { System.loadLibrary("mermaid_live_ffi") }.isSuccess ||
      runCatching { System.loadLibrary("mermaid_live_jni") }.isSuccess

  @JvmStatic external fun render(code: String, flags: Int, output: Int): ByteArray?
}
