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

import com.google.chartlive.mermaid.Json
import com.google.chartlive.scene.ChartScene
import com.google.chartlive.scene.HitTarget

/** One structured `DL*` diagnostic produced by D3-Live. */
data class D3Diagnostic(
  val code: String,
  val severity: Severity,
  val message: String,
  val hint: String?,
) {
  enum class Severity {
    ERROR,
    WARNING,
  }

  override fun toString(): String = "$code $message" + (hint?.let { " ($it)" } ?: "")
}

/** Structured report returned alongside a compiled D3-Live chart. */
data class D3Report(
  val ok: Boolean,
  val drawn: Boolean,
  val sceneId: String,
  val width: Float,
  val height: Float,
  val itemCount: Int,
  val isStaticEligible: Boolean,
  val diagnostics: List<D3Diagnostic>,
  val hits: List<HitTarget>,
) {
  val errors: List<D3Diagnostic>
    get() = diagnostics.filter { it.severity == D3Diagnostic.Severity.ERROR }

  companion object {
    /** Parses `d3-live`'s JSON report without third-party JSON dependencies. */
    fun parse(json: String): D3Report {
      @Suppress("UNCHECKED_CAST") val o = Json(json).value() as Map<String, Any?>
      fun num(m: Map<String, Any?>, k: String) = (m[k] as? Double ?: 0.0)
      @Suppress("UNCHECKED_CAST") fun list(k: String) = (o[k] as? List<Map<String, Any?>>).orEmpty()
      val ok = o["ok"] == true
      return D3Report(
        ok = ok,
        drawn = (o["drawn"] as? Boolean) ?: ok,
        sceneId = o["sceneId"] as? String ?: "default",
        width = num(o, "width").toFloat(),
        height = num(o, "height").toFloat(),
        itemCount = num(o, "itemCount").toInt(),
        isStaticEligible = o["isStaticEligible"] == true,
        diagnostics =
          list("diagnostics").map {
            D3Diagnostic(
              code = it["code"] as? String ?: "DL100",
              severity =
                if (it["severity"] == "warning") {
                  D3Diagnostic.Severity.WARNING
                } else {
                  D3Diagnostic.Severity.ERROR
                },
              message = it["message"] as? String ?: "",
              hint = it["hint"] as? String,
            )
          },
        hits =
          list("hits").map {
            HitTarget(
              kind = it["kind"] as? String ?: "mark",
              id = it["id"] as? String ?: "",
              label = it["label"] as? String ?: "",
              x = num(it, "x").toFloat(),
              y = num(it, "y").toFloat(),
              width = num(it, "width").toFloat(),
              height = num(it, "height").toFloat(),
              callback = null,
              tooltip = it["tooltip"] as? String,
              polygon =
                (it["polygon"] as? List<*>).orEmpty().map { v -> (v as? Double ?: 0.0).toFloat() },
              strokeSlop = num(it, "strokeSlop").toFloat(),
              from = it["from"] as? String,
              to = it["to"] as? String,
            )
          },
      )
    }
  }
}

/** Compiled D3-Live output pairing the decoded [ChartScene] (null on failure) with [D3Report]. */
class D3Render(val scene: ChartScene?, val report: D3Report)
