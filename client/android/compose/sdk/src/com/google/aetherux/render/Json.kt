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

package com.google.aetherux.render

/**
 * A JSON number kept as its source text, so re-serializing a parsed document never changes a
 * number's digits (no `Double` round trip).
 */
@JvmInline internal value class JsonNumber(val raw: String)

/**
 * The SDK's minimal strict JSON (RFC 8259) reader and writer. The SDK ships no JSON library (gate
 * G4, `testAndroidSdkContainsZeroOrgJsonUsage`); this covers the few host-boundary payloads that
 * arrive as JSON text (push notification intents, the signed-in account record, notification
 * params) without pulling the platform's JSON classes into the SDK.
 *
 * Parsed values are: `null`, [Boolean], [String], [JsonNumber], `List<Any?>`, and `Map<String,
 * Any?>` (insertion ordered; a later duplicate key replaces an earlier one).
 */
internal object Json {
  private const val MAX_DEPTH = 64

  /** [text] parsed as exactly one JSON value; a failure when it is not exactly one valid value. */
  fun parse(text: String): Result<Any?> {
    val p = Parser(text)
    return runCatching {
      val v = p.value(0)
      p.ws()
      if (p.i != text.length) throw IllegalArgumentException("trailing content at ${p.i}")
      v
    }
  }

  /** [text] parsed as one JSON object, or null when it is not valid JSON or not an object. */
  @Suppress("UNCHECKED_CAST")
  fun parseObject(text: String): Map<String, Any?>? = parse(text).getOrNull() as? Map<String, Any?>

  /**
   * [value] serialized as compact JSON. Accepts the parsed value types plus Kotlin [Number]s
   * (non-finite doubles become `null`, as JSON has no representation for them); other values are
   * written as JSON strings of their `toString()`.
   */
  fun stringify(value: Any?): String = buildString { write(this, value) }

  /**
   * The display string of a parsed value: strings as-is, numbers by their source text, booleans as
   * `true`/`false`, `null` as null, and arrays/objects as compact JSON.
   */
  fun displayString(value: Any?): String? =
    when (value) {
      null -> null
      is String -> value
      is JsonNumber -> value.raw
      is Boolean -> value.toString()
      else -> stringify(value)
    }

  private fun write(out: StringBuilder, value: Any?) {
    when (value) {
      null -> out.append("null")
      is String -> writeString(out, value)
      is Boolean -> out.append(value)
      is JsonNumber -> out.append(value.raw)
      is Double -> writeDouble(out, value)
      is Float -> writeDouble(out, value.toDouble())
      is Number -> out.append(value.toLong())
      is Map<*, *> -> {
        out.append('{')
        var first = true
        for ((k, v) in value) {
          if (!first) out.append(',')
          first = false
          writeString(out, k.toString())
          out.append(':')
          write(out, v)
        }
        out.append('}')
      }
      is Iterable<*> -> {
        out.append('[')
        var first = true
        for (v in value) {
          if (!first) out.append(',')
          first = false
          write(out, v)
        }
        out.append(']')
      }
      else -> writeString(out, value.toString())
    }
  }

  private fun writeDouble(out: StringBuilder, d: Double) {
    when {
      d.isNaN() || d.isInfinite() -> out.append("null")
      d == Math.rint(d) && Math.abs(d) < 1e15 -> out.append(d.toLong())
      else -> out.append(d.toString())
    }
  }

  private fun writeString(out: StringBuilder, s: String) {
    out.append('"')
    for (ch in s) {
      when (ch) {
        '"' -> out.append("\\\"")
        '\\' -> out.append("\\\\")
        '\b' -> out.append("\\b")
        '\u000C' -> out.append("\\f")
        '\n' -> out.append("\\n")
        '\r' -> out.append("\\r")
        '\t' -> out.append("\\t")
        else ->
          if (ch.code < 0x20) {
            out.append("\\u").append(Integer.toHexString(ch.code).padStart(4, '0'))
          } else {
            out.append(ch)
          }
      }
    }
    out.append('"')
  }

  private class Parser(val text: String) {
    var i = 0

    fun fail(what: String): Nothing = throw IllegalArgumentException("$what at $i")

    fun ws() {
      while (i < text.length) {
        val c = text[i]
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') i++ else break
      }
    }

    fun value(depth: Int): Any? {
      if (depth > MAX_DEPTH) fail("too deep")
      ws()
      if (i >= text.length) fail("expected value")
      return when (val c = text[i]) {
        '{' -> obj(depth)
        '[' -> arr(depth)
        '"' -> string()
        't' -> literal("true", true)
        'f' -> literal("false", false)
        'n' -> literal("null", null)
        else -> if (c == '-' || c in '0'..'9') number() else fail("unexpected '$c'")
      }
    }

    fun literal(word: String, v: Any?): Any? {
      if (!text.startsWith(word, i)) fail("expected $word")
      i += word.length
      return v
    }

    fun obj(depth: Int): Map<String, Any?> {
      i++ // '{'
      val out = LinkedHashMap<String, Any?>()
      ws()
      if (i < text.length && text[i] == '}') {
        i++
        return out
      }
      while (true) {
        ws()
        if (i >= text.length || text[i] != '"') fail("expected key")
        val key = string()
        ws()
        if (i >= text.length || text[i] != ':') fail("expected ':'")
        i++
        out[key] = value(depth + 1)
        ws()
        if (i >= text.length) fail("unterminated object")
        when (text[i++]) {
          ',' -> continue
          '}' -> return out
          else -> fail("expected ',' or '}'")
        }
      }
    }

    fun arr(depth: Int): List<Any?> {
      i++ // '['
      val out = ArrayList<Any?>()
      ws()
      if (i < text.length && text[i] == ']') {
        i++
        return out
      }
      while (true) {
        out.add(value(depth + 1))
        ws()
        if (i >= text.length) fail("unterminated array")
        when (text[i++]) {
          ',' -> continue
          ']' -> return out
          else -> fail("expected ',' or ']'")
        }
      }
    }

    fun string(): String {
      i++ // opening quote
      val sb = StringBuilder()
      while (i < text.length) {
        val c = text[i++]
        when {
          c == '"' -> return sb.toString()
          c == '\\' -> {
            if (i >= text.length) fail("unterminated escape")
            when (val e = text[i++]) {
              '"' -> sb.append('"')
              '\\' -> sb.append('\\')
              '/' -> sb.append('/')
              'b' -> sb.append('\b')
              'f' -> sb.append('\u000C')
              'n' -> sb.append('\n')
              'r' -> sb.append('\r')
              't' -> sb.append('\t')
              'u' -> {
                if (i + 4 > text.length) fail("short \\u escape")
                val hex = text.substring(i, i + 4)
                if (!hex.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) {
                  fail("bad \\u escape")
                }
                sb.append(hex.toInt(16).toChar())
                i += 4
              }
              else -> fail("bad escape '\\$e'")
            }
          }
          c < ' ' -> fail("control character in string")
          else -> sb.append(c)
        }
      }
      fail("unterminated string")
    }

    fun number(): JsonNumber {
      val start = i
      if (text[i] == '-') i++
      if (i >= text.length) fail("bad number")
      if (text[i] == '0') {
        i++
      } else if (text[i] in '1'..'9') {
        while (i < text.length && text[i] in '0'..'9') i++
      } else {
        fail("bad number")
      }
      if (i < text.length && text[i] == '.') {
        i++
        val fracStart = i
        while (i < text.length && text[i] in '0'..'9') i++
        if (i == fracStart) fail("bad fraction")
      }
      if (i < text.length && (text[i] == 'e' || text[i] == 'E')) {
        i++
        if (i < text.length && (text[i] == '+' || text[i] == '-')) i++
        val expStart = i
        while (i < text.length && text[i] in '0'..'9') i++
        if (i == expStart) fail("bad exponent")
      }
      return JsonNumber(text.substring(start, i))
    }
  }
}
