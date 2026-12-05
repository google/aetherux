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

import com.google.chartlive.mermaid.AIChatMessage
import com.google.chartlive.mermaid.Json
import com.google.chartlive.mermaid.MermaidModelProvider

/** The outcome of a [D3AIEditor] edit. */
data class D3EditResult(
  /** The code to show: the edit when it passed, else the original. */
  val code: String,
  val applied: Boolean,
  val attempts: Int,
  /** The last candidate's `DL*` diagnostics. */
  val diagnostics: List<D3Diagnostic>,
  /** Unmet constraints, if any. */
  val violations: List<String>,
  /** The model's one-line description of the change. */
  val summary: String,
)

/** A talk-to-select result: ids to apply with [mode] (`replace`, `add`, `remove`, `toggle`, `clear`). */
data class D3Selection(
  val ids: List<String>,
  val mode: String,
  val confidence: Double,
  val candidates: List<String>,
)

/** Checks an edit must pass besides compiling (see `chart_live_ai::edit::Constraints`). */
data class D3EditConstraints(
  val preserveDataBinding: Boolean = false,
  val preserveAxes: Boolean = false,
  val noLintRegressions: Boolean = false,
  val preservePicks: List<String> = emptyList(),
) {
  internal fun toMap(): Map<String, Any?> =
    mapOf(
      "preserveDataBinding" to preserveDataBinding,
      "preserveAxes" to preserveAxes,
      "noLintRegressions" to noLintRegressions,
      "preservePicks" to preservePicks,
    )
}

/**
 * Edits D3-Live charts with any model, aware of what the user selected, and keeps an undo stack.
 * Prompts, code extraction, talk-to-select and constraint checks run in the shared Rust core
 * (`chart-live-ai`, through [D3LiveNative.aiCall]), so they match the CLI, MCP and web exactly; the
 * model call is yours ([provider]), and the library makes no network calls.
 *
 * ```kotlin
 * val editor = D3AIEditor(provider = { messages -> myModel.chat(messages) })
 * val sel = editor.select(code, dataJson, "the top 3 bars")       // no model call
 * val result = editor.edit(code, dataJson, "make these orange", selectedIds = sel.ids)
 * if (result.applied) code = result.code
 * editor.undo(current = code)?.let { code = it }
 * ```
 */
class D3AIEditor(
  private val provider: MermaidModelProvider,
  private val maxRepairs: Int = 2,
  private val width: Int = 640,
  private val height: Int = 400,
  private val aiCall: (String) -> String = D3LiveNative::aiCall,
  /** The chart's report JSON (`ok`, `diagnostics`, `hits` with `datum`, `from`, `to`). */
  private val report: (String, String) -> String = { code, data ->
    D3LiveNative.render(code, data, width, height, D3LiveNative.THEME_LIGHT, D3LiveNative.OUTPUT_REPORT_JSON)
      ?.decodeToString()
      ?: """{"ok":false,"diagnostics":[{"code":"DL100","severity":"error","message":"render failed"}]}"""
  },
) {
  private val undoStack = ArrayDeque<String>()
  private val redoStack = ArrayDeque<String>()

  val canUndo: Boolean
    get() = undoStack.isNotEmpty()

  val canRedo: Boolean
    get() = redoStack.isNotEmpty()

  /** Resolves a selection query against the chart's hit targets, offline. */
  fun select(code: String, dataJson: String, query: String): D3Selection {
    val r = call(mapOf("op" to "select", "picks" to hits(report(code, dataJson)), "query" to query))
    return D3Selection(
      ids = r.strings("ids"),
      mode = r["mode"] as? String ?: "replace",
      confidence = r["confidence"] as? Double ?: 0.0,
      candidates = r.strings("candidates"),
    )
  }

  /**
   * Applies [instruction] to [code]; [selectedIds] are what "this" and "these" refer to. The
   * returned code replaces the chart only when it validates and meets [constraints].
   */
  suspend fun edit(
    code: String,
    dataJson: String,
    instruction: String,
    selectedIds: List<String> = emptyList(),
    stateJson: String = "{}",
    constraints: D3EditConstraints = D3EditConstraints(),
  ): D3EditResult {
    val beforeReport = parse(report(code, dataJson))
    val selection = hits(beforeReport).filter { (it as? Map<*, *>)?.get("id") in selectedIds }
    val request =
      mapOf(
        "op" to "edit_messages",
        "dialect" to "d3",
        "code" to code,
        "instruction" to instruction,
        "data" to Json(dataJson.ifBlank { "null" }).value(),
        "state" to Json(stateJson.ifBlank { "{}" }).value(),
        "selection" to selection,
        "constraints" to constraints.toMap(),
      )
    val messages = chat(call(request)["messages"]).toMutableList()
    val before = validation(beforeReport)
    var diagnostics: List<D3Diagnostic> = emptyList()
    var violations: List<String> = emptyList()
    var attempts = 0
    while (attempts <= maxRepairs) {
      attempts++
      val reply = provider.complete(messages.toList())
      val candidate = call(mapOf("op" to "extract_code", "reply" to reply))["code"] as? String ?: ""
      val raw = report(candidate, dataJson)
      val parsed = parse(raw)
      val ok = parsed["ok"] == true && D3Report.parse(raw).errors.isEmpty()
      diagnostics = D3Report.parse(raw).diagnostics
      val after = validation(parsed) + ("ok" to ok)
      violations =
        if (ok) {
          call(
              mapOf(
                "op" to "check_constraints",
                "constraints" to constraints.toMap(),
                "before" to before,
                "after" to after,
              )
            )
            .strings("violations")
        } else {
          emptyList()
        }
      if (ok && violations.isEmpty()) {
        undoStack.addLast(code)
        redoStack.clear()
        val summary = reply.substringAfterLast("```").trim().lineSequence().firstOrNull().orEmpty()
        return D3EditResult(candidate, true, attempts, diagnostics, emptyList(), summary)
      }
      messages += AIChatMessage("assistant", reply)
      val repair =
        call(
          mapOf(
            "op" to "repair_message",
            "dialect" to "d3",
            "diagnostics" to after["diagnostics"],
            "violations" to violations,
          )
        )["message"]
      messages += chat(listOf(repair))
    }
    return D3EditResult(code, false, attempts, diagnostics, violations, "")
  }

  /** The code before the last applied edit (pass the current code to make redo possible). */
  fun undo(current: String? = null): String? {
    val prev = undoStack.removeLastOrNull() ?: return null
    current?.let { redoStack.addLast(it) }
    return prev
  }

  /** Re-applies an undone edit (pass the current code to make undo possible again). */
  fun redo(current: String? = null): String? {
    val next = redoStack.removeLastOrNull() ?: return null
    current?.let { undoStack.addLast(it) }
    return next
  }

  private fun call(request: Map<String, Any?>): Map<String, Any?> {
    val reply = parse(aiCall(encodeJson(request)))
    (reply["error"] as? String)?.let { throw IllegalArgumentException(it) }
    return reply
  }

  private fun validation(report: Map<String, Any?>): Map<String, Any?> =
    mapOf(
      "ok" to (report["ok"] == true),
      "diagnostics" to (report["diagnostics"] as? List<*>).orEmpty(),
      "pickIds" to hits(report).mapNotNull { (it as? Map<*, *>)?.get("id") },
    )

  private fun hits(raw: String): List<Any?> = hits(parse(raw))

  private fun hits(report: Map<String, Any?>): List<Any?> = (report["hits"] as? List<*>).orEmpty()
}

@Suppress("UNCHECKED_CAST")
private fun parse(json: String): Map<String, Any?> =
  (runCatching { Json(json).value() }.getOrNull() as? Map<String, Any?>).orEmpty()

private fun Map<String, Any?>.strings(key: String): List<String> =
  (this[key] as? List<*>).orEmpty().mapNotNull { it as? String }

private fun chat(messages: Any?): List<AIChatMessage> =
  (messages as? List<*>).orEmpty().mapNotNull { m ->
    val o = m as? Map<*, *> ?: return@mapNotNull null
    val parts = o["parts"] as? List<*>
    val text = parts?.joinToString("\n") { ((it as? Map<*, *>)?.get("text") as? String).orEmpty() } ?: (o["content"] as? String).orEmpty()
    AIChatMessage(o["role"] as? String ?: "user", text)
  }

/** Encodes maps, lists, strings, numbers, booleans and null as JSON. */
internal fun encodeJson(v: Any?): String =
  when (v) {
    null -> "null"
    is String -> buildString {
      append('"')
      for (c in v) {
        when {
          c == '"' -> append("\\\"")
          c == '\\' -> append("\\\\")
          c == '\n' -> append("\\n")
          c == '\r' -> append("\\r")
          c == '\t' -> append("\\t")
          c < ' ' -> append("\\u%04x".format(c.code))
          else -> append(c)
        }
      }
      append('"')
    }
    is Boolean -> v.toString()
    is Double -> if (v.isFinite()) (if (v == Math.floor(v) && kotlin.math.abs(v) < 1e15) v.toLong().toString() else v.toString()) else "null"
    is Float -> encodeJson(v.toDouble())
    is Number -> v.toString()
    is Map<*, *> -> v.entries.joinToString(",", "{", "}") { (k, x) -> encodeJson(k.toString()) + ":" + encodeJson(x) }
    is Iterable<*> -> v.joinToString(",", "[", "]") { encodeJson(it) }
    is Array<*> -> v.joinToString(",", "[", "]") { encodeJson(it) }
    else -> encodeJson(v.toString())
  }
