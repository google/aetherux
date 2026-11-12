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

package com.google.aetherux.literal

import com.google.aetherux.protocol.LiteralList
import com.google.aetherux.protocol.LiteralStruct
import com.google.aetherux.protocol.LiteralValue

/**
 * The one place the Kotlin toolchain (compiler and DSL) turns values into `LiteralValue`s.
 *
 * Follows `conformance/STATE_SEMANTICS.md` §1: the value model is null, bool, int64, double,
 * string, list and object; lists and objects are always `list_value` / `struct_value`, never JSON
 * text in `string_value`; and a string is always a string, even when its text looks like a number
 * or JSON (`"007"`, `"[1]"`). `null` -- at the top level and nested inside lists and structs -- is
 * the unset `LiteralValue` (no field set).
 */
object AetherLiterals {

  /** `null`: a `LiteralValue` with no field set. */
  val NULL: LiteralValue = LiteralValue.getDefaultInstance()

  fun ofString(value: String): LiteralValue =
    LiteralValue.newBuilder().setStringValue(value).build()

  fun ofBool(value: Boolean): LiteralValue = LiteralValue.newBuilder().setBoolValue(value).build()

  fun ofInt(value: Long): LiteralValue = LiteralValue.newBuilder().setIntValue(value).build()

  fun ofDouble(value: Double): LiteralValue =
    LiteralValue.newBuilder().setDoubleValue(value).build()

  fun ofList(items: List<LiteralValue>): LiteralValue =
    LiteralValue.newBuilder().setListValue(LiteralList.newBuilder().addAllItems(items)).build()

  fun ofStruct(fields: Map<String, LiteralValue>): LiteralValue =
    LiteralValue.newBuilder()
      .setStructValue(LiteralStruct.newBuilder().putAllFields(fields))
      .build()

  /**
   * Converts a runtime Kotlin value by its type: `null` -> [NULL], [String] / [Char] -> string,
   * [Boolean] -> bool, integral numbers -> int, [Float] / [Double] -> double, [LiteralValue] as is,
   * lists, arrays, sets and other iterables -> list, and [Map] -> struct (keys via `toString()`).
   * Anything else is carried as its `toString()`. Strings are never re-parsed.
   */
  fun fromValue(value: Any?): LiteralValue =
    when (value) {
      null -> NULL
      is LiteralValue -> value
      is String -> ofString(value)
      is Char -> ofString(value.toString())
      is Boolean -> ofBool(value)
      is Byte -> ofInt(value.toLong())
      is Short -> ofInt(value.toLong())
      is Int -> ofInt(value.toLong())
      is Long -> ofInt(value)
      // `Float.toString()` is the shortest round-trip form, so 0.1f ships as 0.1 rather than
      // 0.10000000149011612.
      is Float -> ofDouble(value.toString().toDouble())
      is Double -> ofDouble(value)
      is Map<*, *> ->
        ofStruct(
          LinkedHashMap<String, LiteralValue>().apply {
            for ((k, v) in value) put(k.toString(), fromValue(v))
          }
        )
      is Array<*> -> ofList(value.map { fromValue(it) })
      is IntArray -> ofList(value.map { ofInt(it.toLong()) })
      is LongArray -> ofList(value.map { ofInt(it) })
      is DoubleArray -> ofList(value.map { ofDouble(it) })
      is BooleanArray -> ofList(value.map { ofBool(it) })
      is Iterable<*> -> ofList(value.map { fromValue(it) })
      else -> ofString(value.toString())
    }

  private val INT_LITERAL = Regex("[+-]?(0|[1-9][0-9_]*)[lL]?")
  private val HEX_LITERAL = Regex("([+-]?)0[xX]([0-9a-fA-F][0-9a-fA-F_]*)[lL]?")
  private val BIN_LITERAL = Regex("([+-]?)0[bB]([01][01_]*)[lL]?")
  private val DOUBLE_LITERAL =
    Regex(
      "[+-]?(" +
        "([0-9][0-9_]*)?\\.[0-9][0-9_]*([eE][+-]?[0-9]+)?[fFdD]?" +
        "|[0-9][0-9_]*[eE][+-]?[0-9]+[fFdD]?" +
        "|[0-9][0-9_]*[fF]" +
        ")"
    )

  /**
   * Converts the source text of a Kotlin scalar literal.
   *
   * A quoted string (`"..."`, `"""..."""`, or a `'c'` char) is always a string -- its escapes
   * decoded, its content never re-parsed, so `"007"`, `"true"` and `"[1]"` stay strings. Unquoted
   * text is `true` / `false` -> bool, `null` -> [NULL], a Kotlin integer literal (decimal, hex or
   * binary, optional `L`) -> int, a Kotlin floating-point literal (optional `f`) -> double, and
   * anything else -> the text as a string. Leading zeros (`007`) are not a Kotlin integer literal
   * and stay a string.
   */
  fun fromSourceText(text: String): LiteralValue {
    val t = text.trim()
    if (t.length >= 6 && t.startsWith("\"\"\"") && t.endsWith("\"\"\"")) {
      return ofString(t.substring(3, t.length - 3))
    }
    if (t.length >= 2 && t.startsWith("\"") && t.endsWith("\"")) {
      return ofString(unescapeKotlin(t.substring(1, t.length - 1)))
    }
    if (t.length >= 2 && t.startsWith("'") && t.endsWith("'")) {
      return ofString(unescapeKotlin(t.substring(1, t.length - 1)))
    }
    when (t) {
      "true" -> return ofBool(true)
      "false" -> return ofBool(false)
      "null" -> return NULL
    }
    parseIntLiteral(t)?.let {
      return ofInt(it)
    }
    parseDoubleLiteral(t)?.let {
      return ofDouble(it)
    }
    return ofString(t)
  }

  /** The value of a Kotlin integer literal's text, or null when [t] is not one. */
  fun parseIntLiteral(t: String): Long? {
    if (INT_LITERAL.matches(t)) {
      return t.replace("_", "").trimEnd('l', 'L').toLongOrNull()
    }
    HEX_LITERAL.matchEntire(t)?.let { m ->
      val digits = m.groupValues[2].replace("_", "")
      val magnitude = digits.toULongOrNull(16)?.toLong() ?: return null
      return if (m.groupValues[1] == "-") -magnitude else magnitude
    }
    BIN_LITERAL.matchEntire(t)?.let { m ->
      val digits = m.groupValues[2].replace("_", "")
      val magnitude = digits.toULongOrNull(2)?.toLong() ?: return null
      return if (m.groupValues[1] == "-") -magnitude else magnitude
    }
    return null
  }

  /** The value of a Kotlin floating-point literal's text, or null when [t] is not one. */
  fun parseDoubleLiteral(t: String): Double? {
    if (!DOUBLE_LITERAL.matches(t)) return null
    val isFloat = t.endsWith("f") || t.endsWith("F")
    val clean = t.replace("_", "").trimEnd('f', 'F', 'd', 'D')
    return if (isFloat) clean.toFloatOrNull()?.toString()?.toDouble() else clean.toDoubleOrNull()
  }

  /** Decodes Kotlin string escapes (`\n`, `\t`, `\"`, `\\`, `\$`, `\uXXXX`, ...). */
  fun unescapeKotlin(s: String): String {
    if (!s.contains('\\')) return s
    val sb = StringBuilder(s.length)
    var i = 0
    while (i < s.length) {
      val c = s[i]
      if (c != '\\' || i + 1 >= s.length) {
        sb.append(c)
        i++
        continue
      }
      when (val n = s[i + 1]) {
        'n' -> sb.append('\n')
        't' -> sb.append('\t')
        'r' -> sb.append('\r')
        'b' -> sb.append('\b')
        '0' -> sb.append('\u0000')
        'u' -> {
          val hex = s.substring(i + 2, minOf(i + 6, s.length))
          val code = if (hex.length == 4) hex.toIntOrNull(16) else null
          if (code != null) {
            sb.append(code.toChar())
            i += 6
            continue
          }
          sb.append('\\').append(n)
        }
        else -> sb.append(n)
      }
      i += 2
    }
    return sb.toString()
  }
}
