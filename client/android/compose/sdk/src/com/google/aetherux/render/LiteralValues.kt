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

package com.google.aetherux.render

/**
 * The one place a [ClientLiteralValue] becomes the string this system stores in state or puts on
 * the wire.
 *
 * It exists because there was no such place. `SET_STATE` and `SERVER_ACTION` each had their own
 * hand-written `when` block over the same four fields, written at different times, and they had
 * drifted: the same `3.0` became `"3"` down one path and `"3.0"` down the other, and `1e21` became
 * `"9223372036854775807"` down one and `"1.0E21"` down the other. Two independently-written `when`
 * blocks is the mechanism of that drift, so the fix is to have one, not to correct two in parallel.
 */
object LiteralValues {
  /**
   * Formats a literal the canonical way: the same text the Rust core, the SSR renderer and
   * JavaScript itself would produce for that value.
   *
   * Returns the literal's text as written. A literal is never evaluated: `"state.x"` is the string
   * `state.x` (iOS and web agree); bindings arrive as compiled expressions, not as strings. Lists
   * and structs become the store's JSON text, as on iOS and in the core.
   *
   * Doubles go through [DirectJniBridge.nativeJsNumberToString] rather than `Double.toString()`.
   * That is not a formatting nicety: `Double.toString()` disagrees with every other producer in the
   * system (`"3.0"`, `"1.0E21"`, `"1.0E-7"` against the canonical `"3"`, `"1e+21"`, `"1e-7"`), and
   * the `if (d % 1.0 == 0.0) d.toLong().toString()` shortcut it replaces produced a wrong *value*,
   * not a wrong format -- `1e21 % 1.0 == 0.0` is true and `Double.toLong()` saturates to
   * `Long.MAX_VALUE`.
   *
   * An unset literal is the empty string, which is what both call sites did before.
   */
  @JvmStatic
  fun literalValueToStateString(v: ClientLiteralValue): String =
    when {
      v.hasListValue() -> literalValueToJsonElement(v)
      v.hasStructValue() -> literalValueToJsonElement(v)
      v.hasBoolValue() -> v.boolValue.toString()
      v.hasIntValue() -> v.intValue.toString()
      v.hasDoubleValue() -> DirectJniBridge.nativeJsNumberToString(v.doubleValue)
      v.hasStringValue() -> v.stringValue
      else -> ""
    }

  private fun literalValueToJsonElement(v: ClientLiteralValue): String =
    when {
      v.hasListValue() ->
        v.listValue.itemsList.joinToString(separator = ",", prefix = "[", postfix = "]") {
          literalValueToJsonElement(it)
        }
      v.hasStructValue() ->
        v.structValue.fieldsMap.entries
          .sortedBy { it.key }
          .joinToString(separator = ",", prefix = "{", postfix = "}") { (k, child) ->
            "${escapeJsonString(k)}:${literalValueToJsonElement(child)}"
          }
      v.hasBoolValue() -> v.boolValue.toString()
      v.hasIntValue() -> v.intValue.toString()
      v.hasDoubleValue() -> {
        val s = DirectJniBridge.nativeJsNumberToString(v.doubleValue)
        if (s == "NaN" || s == "Infinity" || s == "-Infinity") "null" else s
      }
      v.hasStringValue() -> escapeJsonString(v.stringValue)
      else -> "null"
    }

  private fun escapeJsonString(s: String): String {
    val sb = StringBuilder(s.length + 2)
    sb.append('"')
    for (ch in s) {
      when (ch) {
        '"' -> sb.append("\\\"")
        '\\' -> sb.append("\\\\")
        '\b' -> sb.append("\\b")
        '\u000C' -> sb.append("\\f")
        '\n' -> sb.append("\\n")
        '\r' -> sb.append("\\r")
        '\t' -> sb.append("\\t")
        else ->
          if (ch.code < 0x20) {
            sb.append(String.format("\\u%04x", ch.code))
          } else {
            sb.append(ch)
          }
      }
    }
    sb.append('"')
    return sb.toString()
  }
}
