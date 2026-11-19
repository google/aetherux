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

import android.graphics.Paint
import android.os.Build
import android.util.Log
import android.util.TypedValue
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.platform.io.PlatformTestStorageRegistry
import com.google.aetherux.protocol.LayoutStyle
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.FastTextDiagnostics
import com.google.aetherux.render.LocalViewportHandle
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.UpbTreeBridge
import com.google.aetherux.render.applySerializedLayout
import java.io.IOException
import kotlin.math.abs
import org.junit.Assert.fail
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * On-device FastText vs Compose `Text` parity for the strings font fallback and bidi are about.
 *
 * Each row is one Aether `TEXT` node (in a horizontal `STACK`, so it is laid out at its intrinsic
 * width), mounted through the production renderer. Its laid-out size with [PerfFlags.fastText] on
 * is compared with its size with [PerfFlags.fastText] off, where the same node renders as Compose
 * `BasicText` (Minikin, `StaticLayout`): the text stack FastText replaces. FastText runs with
 * [PerfFlags.fastTextFontFallback] off and on; [FastTextDiagnostics] tells whether FastText drew
 * the row or fell back to the platform text stack.
 *
 * A row marked `fastText = true` must be drawn by FastText with font fallback on and match Compose
 * within [TOLERANCE_PX] in width and height. Every row is reported in `fast_text_parity.json` (test
 * storage, i.e. the undeclared outputs) and on logcat under [TAG] as `FT_PARITY` lines.
 */
@RunWith(AndroidJUnit4::class)
class FastTextParityDeviceTest {

  @get:Rule val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private class Mounted(val viewportState: AetherHostState, val stateStore: StateStore) {
    val rootId: String = viewportState.getRootNodeId() ?: error("no root id")
  }

  private val active = mutableStateOf<Mounted?>(null)
  private var runId = 0

  /** One parity row: the text, its BCP 47 `language_tag` (or empty) and the expectation. */
  private data class Row(
    val label: String,
    val text: String,
    val languageTag: String = "",
    /** FastText draws it (does not fall back) with font fallback on. */
    val fastText: Boolean = true,
  )

  private data class Measurement(val fellBack: Boolean, val w: Int, val h: Int)

  @Test
  fun fastTextMatchesComposeText() {
    composeTestRule.setContent {
      Box {
        val mounted = active.value
        if (mounted != null) {
          key(runId) {
            CompositionLocalProvider(
              LocalViewportState provides mounted.viewportState,
              LocalViewportHandle provides mounted.viewportState.getRawHandleOrZero(),
            ) {
              Theme {
                RenderComposeNode(
                  nodeId = mounted.rootId,
                  viewportState = mounted.viewportState,
                  stateStore = mounted.stateStore,
                )
              }
            }
          }
        }
      }
    }
    composeTestRule.waitForIdle()

    val savedFastText = PerfFlags.fastText
    val savedFallback = PerfFlags.fastTextFontFallback
    val report = StringBuilder()
    val failures = mutableListOf<String>()
    report.append("{\"environment\":\"").append(environment()).append("\",\"rows\":[")
    try {
      PerfFlags.fastText = true
      ROWS.forEachIndexed { i, row ->
        PerfFlags.fastText = false
        val compose = measure(row)
        PerfFlags.fastText = true
        PerfFlags.fastTextFontFallback = false
        val off = measure(row)
        PerfFlags.fastTextFontFallback = true
        val on = measure(row)
        val dw = on.w - compose.w
        val dh = on.h - compose.h
        val (paintHinted, paintLinear, paintLinearRounded) = paintWidths(row.text)
        val line =
          "FT_PARITY row=${row.label} env=${environment()} fallback_off_fell_back=${off.fellBack} " +
            "fell_back=${on.fellBack} fast=${on.w}x${on.h} fast_fallback_off=${off.w}x${off.h} " +
            "compose=${compose.w}x${compose.h} dw=$dw dh=$dh " +
            "paint_hinted=${"%.2f".format(paintHinted)} paint_linear=${"%.2f".format(paintLinear)} " +
            "paint_linear_rounded=$paintLinearRounded"
        Log.i(TAG, line)
        val bidiMismatch = bidiMismatch(row.text)
        if (bidiMismatch != null)
          Log.i(TAG, "FT_PARITY row=${row.label} bidi_mismatch=$bidiMismatch")
        if (row.fastText) {
          if (on.fellBack)
            failures += "${row.label}: fell back to the platform with font fallback on"
          if (abs(dw) > TOLERANCE_PX || abs(dh) > TOLERANCE_PX) {
            failures +=
              "${row.label}: FastText ${on.w}x${on.h} vs Compose ${compose.w}x${compose.h}"
          }
          if (bidiMismatch != null) failures += "${row.label}: bidi levels differ: $bidiMismatch"
        }
        if (i > 0) report.append(',')
        report
          .append("{\"row\":\"")
          .append(row.label)
          .append("\",\"expectFastText\":")
          .append(row.fastText)
          .append(",\"fallbackOffFellBack\":")
          .append(off.fellBack)
          .append(",\"fellBack\":")
          .append(on.fellBack)
          .append(",\"fastW\":")
          .append(on.w)
          .append(",\"fastH\":")
          .append(on.h)
          .append(",\"fastFallbackOffW\":")
          .append(off.w)
          .append(",\"fastFallbackOffH\":")
          .append(off.h)
          .append(",\"composeW\":")
          .append(compose.w)
          .append(",\"composeH\":")
          .append(compose.h)
          .append(",\"paintHintedW\":")
          .append(paintHinted)
          .append(",\"paintLinearW\":")
          .append(paintLinear)
          .append(",\"paintLinearRoundedW\":")
          .append(paintLinearRounded)
          .append('}')
      }
    } finally {
      PerfFlags.fastText = savedFastText
      PerfFlags.fastTextFontFallback = savedFallback
    }
    report.append("],\"failures\":").append(failures.size).append('}')
    publish(report.toString())
    if (failures.isNotEmpty()) {
      fail("FastText vs Compose parity (${environment()}):\n" + failures.joinToString("\n"))
    }
  }

  /**
   * Where FastText's bidi levels ([UpbTreeBridge.nativeFastTextBidiLevels], `unicode_bidi`) differ
   * from the platform's (`java.text.Bidi`, ICU on Android) for [text] in an LTR layout, or null.
   * The paragraph is LTR, as the layout direction is in CSS, not detected from the text. Letters,
   * digits and brackets only: whitespace and controls differ by rules L1 and X9, which do not move
   * glyphs.
   */
  private fun bidiMismatch(text: String): String? {
    val fast = UpbTreeBridge.nativeFastTextBidiLevels(text, false) ?: return "no levels"
    val platform = java.text.Bidi(text, java.text.Bidi.DIRECTION_LEFT_TO_RIGHT)
    for (i in text.indices) {
      val c = text[i]
      if (!Character.isLetterOrDigit(c) && c !in "()[]") continue
      if (fast[i].toInt() != platform.getLevelAt(i)) {
        return "index $i '$c': FastText ${fast[i]} vs platform ${platform.getLevelAt(i)}"
      }
    }
    return null
  }

  /**
   * Platform `Paint` widths of [text] at the default 14 sp text size, reported for diagnosis: the
   * sum of its per-character advances with the platform's default (hinted) rendering, which
   * FastText's grid-fitted advances reproduce on devices, the sum with hinting off (linear,
   * unhinted advances), and the latter with each advance rounded.
   */
  private fun paintWidths(text: String): Triple<Float, Float, Int> {
    val metrics =
      InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics
    val size = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 14f, metrics)
    val hinted = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = size }
    val linear =
      Paint(Paint.ANTI_ALIAS_FLAG or Paint.LINEAR_TEXT_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
        textSize = size
        hinting = Paint.HINTING_OFF
      }
    val widths = FloatArray(text.length)
    hinted.getTextWidths(text, widths)
    val hintedSum = widths.sum()
    linear.getTextWidths(text, widths)
    return Triple(hintedSum, widths.sum(), widths.sumOf { Math.round(it) })
  }

  /** Mounts [row] under the current flags, returns its laid-out size, and unmounts it. */
  private fun measure(row: Row): Measurement {
    val text =
      UINode.newBuilder().setId(TEXT_ID).setType(NodeType.NODE_TYPE_TEXT).setTextValue(row.text)
    if (row.languageTag.isNotEmpty()) text.setLanguageTag(row.languageTag)
    val root =
      UINode.newBuilder()
        .setId("ft_parity_root")
        .setType(NodeType.NODE_TYPE_STACK)
        .setLayoutStyle(
          LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
        )
        .addChildren(text)
    val screen = UIScreen.newBuilder().setScreenId("ft_parity").setRoot(root).build()
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applySerializedLayout(screen.toByteArray(), viewportState, stateStore)
      val fallbacksBefore = FastTextDiagnostics.platformFallbacks
      composeTestRule.runOnUiThread {
        runId += 1
        active.value = Mounted(viewportState, stateStore)
      }
      composeTestRule.waitForIdle()
      val fellBack = FastTextDiagnostics.platformFallbacks != fallbacksBefore
      val node =
        composeTestRule
          .onNode(
            SemanticsMatcher("text == ${row.label}") { n ->
              n.config.getOrNull(SemanticsProperties.Text)?.any { it.text == row.text } == true
            },
            useUnmergedTree = true,
          )
          .fetchSemanticsNode("no TEXT node for ${row.label}")
      composeTestRule.runOnUiThread { active.value = null }
      composeTestRule.waitForIdle()
      return Measurement(fellBack = fellBack, w = node.size.width, h = node.size.height)
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  companion object {
    private const val TAG = "AetherFastTextParity"
    private const val TEXT_ID = "ft_parity_text"
    private const val TOLERANCE_PX = 1
    private const val JSON_FILE_NAME = "fast_text_parity.json"

    /**
     * The golden routes' non-ASCII strings (routes 15-17), emoji sequences, per-locale CJK and the
     * bidi rows of the parity zoo. Each row's bidi levels are also checked against the platform's.
     */
    private val ROWS =
      listOf(
        Row("ascii", "Hello world"),
        Row("golden_house", "🏠 Tutorial"),
        Row("golden_prev", "◀ Previous"),
        Row("golden_next", "Next ▶"),
        Row("golden_online", "🟢 Online"),
        Row("golden_offline", "🔴 Offline"),
        Row("golden_back_vs16", "⬅\uFE0F Back"),
        Row("golden_espanol", "Español"),
        Row("golden_nihongo", "日本語"),
        Row("golden_math", "2 − 1 → 1"),
        Row("golden_arabic", "العربية"),
        Row("emoji_rocket", "Rocket 🚀 launch"),
        Row("emoji_keycap", "1\uFE0F\u20E3"),
        Row("emoji_heart_vs16", "\u2764\uFE0F"),
        Row("emoji_family_zwj", "\uD83D\uDC68\u200D\uD83D\uDC69\u200D\uD83D\uDC67"),
        Row("emoji_flag_jp", "\uD83C\uDDEF\uD83C\uDDF5"),
        Row("emoji_thumbs_skin", "\uD83D\uDC4D\uD83C\uDFFD"),
        Row("cjk_ja", "日本語のテキスト", languageTag = "ja"),
        Row("cjk_zh_hans", "中文文本", languageTag = "zh-Hans"),
        Row("cjk_zh_hant", "中文文本", languageTag = "zh-Hant"),
        Row("cjk_ko", "한국어 텍스트", languageTag = "ko"),
        Row("bidi_mixed", "Order #42: שלום world (123) مرحبا!"),
        Row("bidi_hebrew", "שלום עולם"),
        Row("bidi_brackets", "abc (שלום) def"),
        Row("bidi_rli", "a\u2067b\u2069c"),
        // Longer RTL and bidi rows.
        Row("zoo_hebrew", "שלום עולם, זהו מבחן של טקסט"),
        Row("zoo_arabic", "مرحبا بالعالم، هذا اختبار"),
        Row("zoo_multi_paragraph_bidi", "abc \u05D0\u05D1\n\u05D0 ab\nhello"),
        Row("zoo_arabic_indic_digits", "١٢٣ مشاهدة • ٤٥٦ تعليق"),
        Row("zoo_bidi_brackets", "(abc) שלום [123]"),
      )

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }

    /** `art-<emulator|device>-<abi>-api<N>-<model>`. */
    private fun environment(): String {
      val emulator =
        Build.HARDWARE.contains("ranchu") ||
          Build.HARDWARE.contains("goldfish") ||
          Build.FINGERPRINT.contains("generic")
      val kind = if (emulator) "emulator" else "device"
      return "art-$kind-${Build.SUPPORTED_ABIS.firstOrNull() ?: "?"}-api${Build.VERSION.SDK_INT}" +
        "-${Build.MODEL.replace(' ', '_')}"
    }

    /** Writes the JSON report to test storage (a no-op outside the Bazel runner) and logcat. */
    private fun publish(json: String) {
      try {
        PlatformTestStorageRegistry.getInstance().openOutputFile(JSON_FILE_NAME).use {
          it.write(json.toByteArray())
        }
      } catch (e: IOException) {
        Log.w(TAG, "test storage unavailable", e)
      }
      val dir = InstrumentationRegistry.getInstrumentation().targetContext.getExternalFilesDir(null)
      dir?.resolve(JSON_FILE_NAME)?.writeText(json)
      json.chunked(3000).forEachIndexed { i, chunk -> Log.i(TAG, "$JSON_FILE_NAME[$i]: $chunk") }
    }
  }
}
