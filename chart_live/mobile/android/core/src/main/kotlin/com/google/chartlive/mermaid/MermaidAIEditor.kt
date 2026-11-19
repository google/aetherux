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

/** One chat turn sent to a model. */
data class AIChatMessage(val role: String, val content: String)

/**
 * The model behind [MermaidAIEditor]: any provider (Gemini, an on-device model, a test fake). The
 * library makes no network calls of its own.
 */
fun interface MermaidModelProvider {
  suspend fun complete(messages: List<AIChatMessage>): String
}

/** The outcome of an edit: the new source (or the old one, unchanged) and why. */
data class MermaidEditResult(
  /** The source to show: the edit when it compiled, else the original. */
  val code: String,
  /** Whether [code] is new. */
  val applied: Boolean,
  /** How many model calls it took (1, or 2 with a repair). */
  val attempts: Int,
  /** The last candidate's diagnostics. */
  val diagnostics: List<Diagnostic>,
)

/**
 * Edits or writes a diagram with a model: sends the source plus the instruction, validates the
 * reply with the compiler, makes one repair attempt with the diagnostics, and returns the new
 * source only if it compiles.
 *
 * ```kotlin
 * val editor = MermaidAIEditor(provider = { messages -> myModel.chat(messages) })
 * val result = editor.edit(code, "add a cache between API and DB")
 * if (result.applied) code = result.code
 * ```
 */
class MermaidAIEditor(
  private val provider: MermaidModelProvider,
  private val validate: (String) -> MermaidReport = { MermaidRenderer.validate(it) },
  private val maxRepairs: Int = 1,
) {
  /** Applies [instruction] to [code] (empty [code] writes a new diagram). */
  suspend fun edit(code: String, instruction: String): MermaidEditResult {
    val messages =
      mutableListOf(
        AIChatMessage("system", SYSTEM_PROMPT),
        AIChatMessage(
          "user",
          if (code.isBlank()) {
            "Write a diagram: $instruction"
          } else {
            "Diagram:\n```mermaid\n${code.trimEnd()}\n```\n\nChange: $instruction"
          },
        ),
      )
    var attempts = 0
    var diagnostics: List<Diagnostic> = emptyList()
    while (attempts <= maxRepairs) {
      attempts++
      val reply = provider.complete(messages.toList())
      val candidate = extractMermaid(reply)
      val report = validate(candidate)
      diagnostics = report.diagnostics
      if (report.drawn && report.errors.isEmpty()) {
        return MermaidEditResult(candidate, applied = true, attempts, diagnostics)
      }
      messages += AIChatMessage("assistant", reply)
      messages +=
        AIChatMessage(
          "user",
          "That diagram does not compile:\n" +
            diagnostics.joinToString("\n") { "- $it" } +
            "\nReply with the corrected diagram only.",
        )
    }
    return MermaidEditResult(code, applied = false, attempts, diagnostics)
  }

  companion object {
    /** What the model is told: Mermaid-Live's dialect and the reply format. */
    const val SYSTEM_PROMPT: String =
      "You write Mermaid diagrams for Mermaid-Live. Supported: flowchart/graph, " +
        "sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie, xychart-beta. " +
        "At most 500 nodes and 1000 edges. Links (click ... href) are dropped; " +
        "`click Id callback` and `click Id \"tooltip\"` work. Quote labels with " +
        "punctuation: A[\"Load (cached)\"]. Reply with one ```mermaid block and nothing else."

    /** The first fenced block in [reply] (```mermaid or bare ```), or the whole reply. */
    fun extractMermaid(reply: String): String {
      val fence =
        Regex("```[ \\t]*(?:mermaid)?[ \\t]*\\r?\\n([\\s\\S]*?)```", RegexOption.IGNORE_CASE)
      val body = fence.find(reply)?.groupValues?.get(1) ?: reply
      return body.trim('\n', '\r', ' ', '\t') + "\n"
    }
  }
}
