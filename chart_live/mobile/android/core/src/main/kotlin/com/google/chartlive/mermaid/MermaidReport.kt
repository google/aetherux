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
import com.google.chartlive.scene.HitTarget

/** One finding: a stable `ML` code, where it is (1-based) and, where obvious, a fix. */
data class Diagnostic(
  val code: String,
  val severity: Severity,
  val line: Int,
  val column: Int,
  val message: String,
  val suggestedFix: String?,
) {
  enum class Severity {
    ERROR,
    WARNING,
    INFO,
  }

  override fun toString(): String =
    "$line:$column $code $message" + (suggestedFix?.let { " ($it)" } ?: "")
}

/** What the compiler found: kind, size, counts, diagnostics and hit targets. */
data class MermaidReport(
  val kind: String,
  val drawn: Boolean,
  val width: Float,
  val height: Float,
  val nodeCount: Int,
  val edgeCount: Int,
  val diagnostics: List<Diagnostic>,
  val hits: List<HitTarget>,
) {
  val errors: List<Diagnostic>
    get() = diagnostics.filter { it.severity == Diagnostic.Severity.ERROR }

  companion object {
    /** Parses `mermaid-live`'s report JSON. */
    fun parse(json: String): MermaidReport {
      @Suppress("UNCHECKED_CAST") val o = Json(json).value() as Map<String, Any?>
      fun num(m: Map<String, Any?>, k: String) = (m[k] as? Double ?: 0.0)
      @Suppress("UNCHECKED_CAST") fun list(k: String) = (o[k] as? List<Map<String, Any?>>).orEmpty()
      return MermaidReport(
        kind = o["kind"] as? String ?: "unknown",
        drawn = o["drawn"] == true,
        width = num(o, "width").toFloat(),
        height = num(o, "height").toFloat(),
        nodeCount = num(o, "nodeCount").toInt(),
        edgeCount = num(o, "edgeCount").toInt(),
        diagnostics =
          list("diagnostics").map {
            Diagnostic(
              code = it["code"] as? String ?: "",
              severity =
                when (it["severity"]) {
                  "error" -> Diagnostic.Severity.ERROR
                  "warning" -> Diagnostic.Severity.WARNING
                  else -> Diagnostic.Severity.INFO
                },
              line = num(it, "line").toInt(),
              column = num(it, "column").toInt(),
              message = it["message"] as? String ?: "",
              suggestedFix = it["suggestedFix"] as? String,
            )
          },
        hits =
          list("hits").map {
            HitTarget(
              kind = it["kind"] as? String ?: "",
              id = it["id"] as? String ?: "",
              label = it["label"] as? String ?: "",
              x = num(it, "x").toFloat(),
              y = num(it, "y").toFloat(),
              width = num(it, "width").toFloat(),
              height = num(it, "height").toFloat(),
              callback = it["callback"] as? String,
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

/** A rendered diagram: the scene to draw (null when nothing was drawn) and the report. */
class MermaidRender(val scene: ChartScene?, val report: MermaidReport)

/** A minimal JSON reader for the report (no dependencies): objects, arrays, strings, numbers. */
internal class Json(private val s: String) {
  private var i = 0

  fun value(): Any? {
    ws()
    if (i >= s.length) throw IllegalArgumentException("unexpected end of JSON")
    return when (val c = s[i]) {
      '{' -> obj()
      '[' -> arr()
      '"' -> str()
      't' -> lit("true", true)
      'f' -> lit("false", false)
      'n' -> lit("null", null)
      else -> if (c == '-' || c.isDigit()) num() else error("unexpected '$c' at $i")
    }
  }

  private fun ws() {
    while (i < s.length && s[i].isWhitespace()) i++
  }

  private fun lit(word: String, v: Any?): Any? {
    if (!s.startsWith(word, i)) error("bad literal at $i")
    i += word.length
    return v
  }

  private fun num(): Double {
    val start = i
    while (i < s.length && (s[i].isDigit() || s[i] in "+-.eE")) i++
    return s.substring(start, i).toDouble()
  }

  private fun str(): String {
    i++ // opening quote
    val out = StringBuilder()
    while (i < s.length) {
      val c = s[i++]
      when (c) {
        '"' -> return out.toString()
        '\\' -> {
          when (val e = s[i++]) {
            'n' -> out.append('\n')
            't' -> out.append('\t')
            'r' -> out.append('\r')
            'b' -> out.append('\b')
            'f' -> out.append('\u000C')
            'u' -> {
              out.append(s.substring(i, i + 4).toInt(16).toChar())
              i += 4
            }
            else -> out.append(e)
          }
        }
        else -> out.append(c)
      }
    }
    error("unterminated string")
  }

  private fun arr(): List<Any?> {
    i++
    val out = mutableListOf<Any?>()
    ws()
    if (s[i] == ']') {
      i++
      return out
    }
    while (true) {
      out.add(value())
      ws()
      when (s[i++]) {
        ',' -> continue
        ']' -> return out
        else -> error("expected , or ] at ${i - 1}")
      }
    }
  }

  private fun obj(): Map<String, Any?> {
    i++
    val out = LinkedHashMap<String, Any?>()
    ws()
    if (s[i] == '}') {
      i++
      return out
    }
    while (true) {
      ws()
      val k = str()
      ws()
      if (s[i++] != ':') error("expected : at ${i - 1}")
      out[k] = value()
      ws()
      when (s[i++]) {
        ',' -> continue
        '}' -> return out
        else -> error("expected , or } at ${i - 1}")
      }
    }
  }
}
