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

package com.google.aetherux

import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * A built-in is identified by its `NodeType` alone: `custom_type` is data (a native-view registry
 * key on NATIVE_VIEW, a host component's name on CUSTOM), never compared against a built-in's name.
 * This scans the SDK's production sources and fails on any comparison of `custom_type` /
 * `customType` / `customTypeStr(...)` with a string literal.
 */
@RunWith(RobolectricTestRunner::class)
class CustomTypeLintTest {

  companion object {
    /** File name -> reason. Keep empty: a built-in name never needs a `custom_type` compare. */
    private val ALLOW_LIST: Map<String, String> = emptyMap()

    private const val SDK_MARKER =
      "client/android/compose/sdk/src/com/google/aetherux/render/ComponentRegistry.kt"

    /** A `custom_type` read, or a local [aliases] name holding one. */
    private fun customTypeExpr(aliases: Collection<String>): String {
      val names = (listOf("""\w*[Cc]ustom_?[Tt]ype\w*""") + aliases.map { Regex.escape(it) })
      // An optional receiver chain (`node.`, `child?.`) before the read.
      return """(?:\b\w+\s*\??\.\s*)*\b(?:""" +
        names.joinToString("|") +
        """)(?:\([^()]*\))?(?:\s*\?:\s*""\s*\)?)?""" +
        """(?:\s*\??\.\s*(?:lowercase|uppercase|trim|lowercase\(\)\.trim)\([^()]*\))*"""
    }

    private fun violationPatterns(aliases: Collection<String>): List<Regex> {
      val expr = customTypeExpr(aliases)
      val q = "\""
      return listOf(
        // customType == "X", customType != "X"
        Regex(expr + """\s*[!=]==?\s*""" + q),
        // customType.equals("X"), .contains("X"), .startsWith / .endsWith / .matches
        Regex(
          expr +
            """\s*\??\.\s*(?:equals|contains|startsWith|endsWith|matches|equalsIgnoreCase)\(\s*""" +
            q
        ),
        // "X" == customType
        Regex(q + """[^"\n]*"\s*[!=]==?\s*""" + expr),
        // customType in setOf("X", ...)
        Regex(expr + """\s+!?in\s+(?:setOf|listOf|arrayOf|hashSetOf)\(\s*""" + q),
        // "X".equals(customType)
        Regex(q + """[^"\n]*"\s*\.\s*(?:equals|equalsIgnoreCase|contentEquals)\(\s*""" + expr),
        // setOf("X", ...).contains(customType)
        Regex(
          """\b(?:setOf|listOf|arrayOf|hashSetOf|mutableSetOf)\(\s*""" +
            q +
            """[^)]*\)\s*\.\s*contains\(\s*""" +
            expr
        ),
        // customType?.let { it == "X" } (also run / takeIf / takeUnless / also)
        Regex(
          expr +
            """\s*\??\.\s*(?:let|run|also|takeIf|takeUnless)\s*\{[^}]*?\bit\b\s*""" +
            """(?:[!=]==?\s*"|\??\.\s*(?:equals|contains|startsWith|endsWith)\(\s*")"""
        ),
      )
    }

    /** `when (customType) {`: a violation when any branch of the block is a string literal. */
    private fun whenHead(aliases: Collection<String>): Regex =
      Regex("""\bwhen\s*\(\s*""" + customTypeExpr(aliases) + """\s*\)\s*\{""")

    /** A branch condition that is a string literal: `"X" ->` or `"X", "Y" ->`. */
    private val LITERAL_BRANCH = Regex("""(?:^|[\n;{])\s*"[^"\n]*"\s*(?:,|->)""")

    /** The `{ ... }` block of [code] opening at [open] (the index of its `{`). */
    private fun block(code: String, open: Int): String {
      var depth = 0
      for (i in open until code.length) {
        when (code[i]) {
          '{' -> depth++
          '}' -> if (--depth == 0) return code.substring(open, i + 1)
        }
      }
      return code.substring(open)
    }

    /** Locals initialised from a `custom_type` read (`val custom = n.customTypeStr(vp)`). */
    private val ALIAS =
      Regex("""\b(?:val|var)\s+(\w+)\s*(?::\s*String\??\s*)?=\s*[^\n]*[Cc]ustom_?[Tt]ype""")

    /** [source] with comments blanked out, string literals kept. */
    internal fun stripComments(source: String): String {
      val out = StringBuilder(source.length)
      var i = 0
      var inString = false
      var inRaw = false
      while (i < source.length) {
        val c = source[i]
        val rest = source.length - i
        when {
          inRaw -> {
            if (rest >= 3 && source.startsWith("\"\"\"", i)) {
              out.append("\"\"\"")
              i += 3
              inRaw = false
            } else {
              out.append(c)
              i++
            }
          }
          inString -> {
            out.append(c)
            if (c == '\\' && rest > 1) {
              out.append(source[i + 1])
              i += 2
              continue
            }
            if (c == '"' || c == '\n') inString = false
            i++
          }
          rest >= 3 && source.startsWith("\"\"\"", i) -> {
            out.append("\"\"\"")
            i += 3
            inRaw = true
          }
          c == '"' -> {
            out.append(c)
            inString = true
            i++
          }
          c == '\'' -> {
            // A char literal ('"', '\'', '\n'): copied whole so its quote opens no string.
            val end = if (rest > 2 && source[i + 1] == '\\') i + 3 else i + 2
            val close = source.indexOf('\'', end).let { if (it < 0) source.length - 1 else it }
            out.append(source, i, close + 1)
            i = close + 1
          }
          rest >= 2 && source.startsWith("//", i) -> {
            while (i < source.length && source[i] != '\n') {
              out.append(' ')
              i++
            }
          }
          rest >= 2 && source.startsWith("/*", i) -> {
            val end = source.indexOf("*/", i + 2).let { if (it < 0) source.length else it + 2 }
            while (i < end) {
              out.append(if (source[i] == '\n') '\n' else ' ')
              i++
            }
          }
          else -> {
            out.append(c)
            i++
          }
        }
      }
      return out.toString()
    }

    /** `line: text` of every compare of `custom_type` with a string literal in [source]. */
    internal fun violations(source: String): List<String> {
      val code = stripComments(source)
      val aliases = ALIAS.findAll(code).map { it.groupValues[1] }.toSet()
      val found = sortedMapOf<Int, String>()
      fun record(index: Int) {
        val line = code.substring(0, index).count { it == '\n' } + 1
        found[line] = source.lines()[line - 1].trim()
      }
      for (pattern in violationPatterns(aliases)) {
        for (match in pattern.findAll(code)) record(match.range.first)
      }
      for (match in whenHead(aliases).findAll(code)) {
        if (LITERAL_BRANCH.containsMatchIn(block(code, match.range.last))) record(match.range.first)
      }
      return found.map { (line, text) -> "$line: $text" }
    }
  }

  /**
   * The runfile whose runfiles path is [rel] or ends with `/[rel]`, looked up in the runfiles
   * manifest.
   */
  private fun manifestRunfile(rel: String): File? {
    val srcDir = System.getenv("TEST_SRCDIR")
    val manifest =
      listOfNotNull(System.getenv("RUNFILES_DIR"), srcDir)
        .map { File(it, "MANIFEST") }
        .firstOrNull { it.isFile } ?: return null
    manifest.useLines { lines ->
      for (line in lines) {
        val fields = line.split(' ', limit = 2)
        if (fields[0] == rel || fields[0].endsWith("/$rel")) {
          val linked = srcDir?.let { File(it, fields[0]) }
          return linked?.takeIf { it.exists() } ?: fields.getOrNull(1)?.let(::File) ?: linked
        }
      }
    }
    return null
  }

  private fun sdkSourceRoot(): File {
    for (prefix in listOf("", "../", "../../", "../../../")) {
      val f = File(prefix + SDK_MARKER)
      if (f.exists()) return f.absoluteFile.parentFile!!.parentFile!!.parentFile!!
    }
    manifestRunfile(SDK_MARKER)?.let {
      if (it.exists()) return it.absoluteFile.parentFile!!.parentFile!!.parentFile!!
    }
    val srcDir = checkNotNull(System.getenv("TEST_SRCDIR"))
    val marker =
      File(srcDir).walkTopDown().first {
        it.isFile && it.path.replace('\\', '/').endsWith(SDK_MARKER)
      }
    // .../sdk/src/com/google/aetherux/render/ComponentRegistry.kt -> .../sdk/src/dev
    return marker.absoluteFile.parentFile!!.parentFile!!.parentFile!!
  }

  @Test
  fun productionSourcesNeverCompareCustomTypeWithALiteral() {
    val sources =
      sdkSourceRoot().walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
    assertThat(sources.map { it.name }).contains("ComponentRegistry.kt")
    val report =
      sources
        .filter { it.name !in ALLOW_LIST }
        .flatMap { file -> violations(file.readText()).map { "${file.name}:$it" } }
    assertWithMessage(
        "custom_type compared with a string literal; dispatch built-ins by NodeType instead"
      )
      .that(report)
      .isEmpty()
  }

  /** The shapes the SDK used before built-ins got their own NodeType values must be caught. */
  @Test
  fun lintCatchesTheRetiredNameCompares() {
    val retired =
      listOf(
        """if (!customType.isNullOrEmpty() && customType != "NativeView") {}""",
        """val isRoute = customType.equals("Route", ignoreCase = true)""",
        """(child.customTypeStr(vp) ?: "").contains("summary", ignoreCase = true)""",
        """return if (childCustomType == "SCROLL_VIEW" || childCustomType == "SCROLLVIEW") a else b""",
        """val custom = n.customTypeStr(vp)\n  if (custom.equals("video", ignoreCase = true)) {}""",
        """if (node.customTypeStr(vp) == "AppBar") {}""",
        """if ("Screen" == customType) {}""",
        """if (customType in setOf("Icon", "icon")) {}""",
        """when (customType) { "Audio" -> 1 else -> 2 }""",
        """if (node.custom_type().lowercase() == "dialog") {}""",
        """if (customType.lowercase(Locale.ROOT) == "screen") {}""",
        """if (customType?.uppercase(java.util.Locale.ROOT) == "ICON") {}""",
        """if ("Screen".equals(customType)) {}""",
        """if (setOf("Icon", "icon").contains(node.customTypeStr(vp))) {}""",
        """when (customType) {\n    null -> 0\n    "Audio" -> 1\n    else -> 2\n  }""",
        """val isBar = customType?.let { it == "AppBar" } ?: false""",
        """val isBar = customType?.takeIf { it.equals("AppBar", ignoreCase = true) }""",
      )
    for (line in retired) {
      // A `\n` in a sample is a line break.
      val code = "fun f() {\n  " + line.replace("\\n", "\n") + "\n}\n"
      assertWithMessage(line).that(violations(code)).isNotEmpty()
    }
    // Reads that are data, and compares only in comments, are fine.
    val clean =
      """
      fun f() {
        // customType == "Screen" used to route here.
        val key = node.customTypeStr(vp) ?: ""
        val builder = registry[key]
        val label = "custom=${'$'}{node.customTypeStr(vp)}"
        val kind = when (customType) { null -> 0 else -> 1 }
        val isEmpty = customType?.let { it.isEmpty() } ?: true
      }
      """
        .trimIndent()
    assertThat(violations(clean)).isEmpty()
  }
}
