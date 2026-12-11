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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers", "DiscouragedApi")
@file:OptIn(
  androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
  androidx.compose.foundation.ExperimentalFoundationApi::class,
  androidx.compose.material3.ExperimentalMaterial3Api::class,
)

package com.google.aetherux.render

import androidx.compose.foundation.layout.size
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/**
 * Formats [n] as an uppercase Roman numeral, for `<ol type="I">` (and lowercased by the caller for
 * `type="i"`).
 *
 * Values outside 1..3999 have no Roman representation, so they fall back to the decimal form rather
 * than rendering an empty or nonsensical marker. Browsers do the same.
 */
internal fun romanNumeral(n: Int): String {
  if (n < 1 || n > 3999) return "$n"
  val table =
    listOf(
      1000 to "M",
      900 to "CM",
      500 to "D",
      400 to "CD",
      100 to "C",
      90 to "XC",
      50 to "L",
      40 to "XL",
      10 to "X",
      9 to "IX",
      5 to "V",
      4 to "IV",
      1 to "I",
    )
  var remaining = n
  val out = StringBuilder()
  for ((value, glyph) in table) {
    while (remaining >= value) {
      out.append(glyph)
      remaining -= value
    }
  }
  return out.toString()
}

/**
 * How CSS breaks lines: greedily, each line as full as it can be (the FastText shaper's
 * `break_lines` too). Compose's default paragraph breaking optimizes the whole paragraph, which can
 * wrap a word the web keeps on the line and add a line.
 */
internal val CssLineBreak: androidx.compose.ui.text.style.LineBreak =
  androidx.compose.ui.text.style.LineBreak.Simple

/**
 * How CSS positions glyphs: at their fractional advances. Compose's default `TextMotion.Static`
 * hints and rounds each advance to a whole pixel, which widens a line by up to half a pixel per
 * glyph, so a paragraph that fills three lines on web (and in FastText) wraps a word onto a fourth.
 */
internal val CssTextMotion: androidx.compose.ui.text.style.TextMotion =
  androidx.compose.ui.text.style.TextMotion.Animated

/** U+200B ZERO WIDTH SPACE: a line-break opportunity that draws nothing. */
private const val ZERO_WIDTH_SPACE = '\u200B'

/**
 * [text] as Compose should lay it out to break lines where CSS does: with a zero-width space after
 * each hard hyphen (`-`, U+2010) between two letters, as in "multi-tier". CSS (UAX #14) may break
 * after such a hyphen; Android's line breaker (Minikin) leaves hard hyphens to its hyphenator,
 * which only runs with hyphenation on, and turning that on would also hyphenate words CSS keeps
 * whole. Returns [text] itself when there is nothing to insert, and with
 * [PerfFlags.androidNativeTextParity] (platform line breaking).
 *
 * Only the laid-out string changes: [cssDisplayTextSemantics] keeps the accessibility text the
 * original, and selectable text is left alone so a copy is the author's string.
 */
internal fun cssDisplayText(text: String): String {
  if (PerfFlags.androidNativeTextParity) return text
  var i = text.indexOfAny(HARD_HYPHENS)
  if (i < 0) return text
  var sb: StringBuilder? = null
  var copied = 0
  while (i >= 0) {
    if (i > 0 && i + 1 < text.length && text[i - 1].isLetter() && text[i + 1].isLetter()) {
      val b = sb ?: StringBuilder(text.length + 4).also { sb = it }
      b.append(text, copied, i + 1).append(ZERO_WIDTH_SPACE)
      copied = i + 1
    }
    i = text.indexOfAny(HARD_HYPHENS, i + 1)
  }
  val b = sb ?: return text
  return b.append(text, copied, text.length).toString()
}

private val HARD_HYPHENS = charArrayOf('-', '\u2010')

/**
 * Keeps the semantics text of a text node laid out as [display] the author's [original] (no
 * zero-width spaces from [cssDisplayText]). Must come before the text in the modifier chain: the
 * text's own semantics apply first and this replaces them.
 */
internal fun Modifier.cssDisplayTextSemantics(original: String, display: String): Modifier =
  if (display === original) this
  else this.semantics { text = androidx.compose.ui.text.AnnotatedString(original) }

internal val CssDefaultLineHeightStyle =
  androidx.compose.ui.text.style.LineHeightStyle(
    alignment = androidx.compose.ui.text.style.LineHeightStyle.Alignment.Proportional,
    trim = androidx.compose.ui.text.style.LineHeightStyle.Trim.None,
  )

internal val DefaultPlainStaticTextStyle: androidx.compose.ui.text.TextStyle =
  androidx.compose.ui.text.TextStyle.Default.copy(
    color = Color.Black,
    fontWeight = FontWeight.Normal,
    fontStyle = androidx.compose.ui.text.font.FontStyle.Normal,
    textAlign = TextAlign.Start,
    lineHeight = 20.sp,
    textDecoration = androidx.compose.ui.text.style.TextDecoration.None,
    lineHeightStyle = CssDefaultLineHeightStyle,
    lineBreak = CssLineBreak,
    textMotion = CssTextMotion,
  )

internal val DefaultAndroidNativePlainStaticTextStyle: androidx.compose.ui.text.TextStyle =
  androidx.compose.ui.text.TextStyle.Default.copy(
    color = Color.Black,
    fontWeight = FontWeight.Normal,
    fontStyle = androidx.compose.ui.text.font.FontStyle.Normal,
    textAlign = TextAlign.Start,
    lineHeight = androidx.compose.ui.unit.TextUnit.Unspecified,
    textDecoration = androidx.compose.ui.text.style.TextDecoration.None,
    platformStyle = androidx.compose.ui.text.PlatformTextStyle(includeFontPadding = true),
  )

@Suppress("NOTHING_TO_INLINE")
internal inline fun effectivePlainStaticTextStyle(): androidx.compose.ui.text.TextStyle =
  if (PerfFlags.androidNativeTextParity) {
    DefaultAndroidNativePlainStaticTextStyle
  } else {
    DefaultPlainStaticTextStyle
  }

/** Aether's default text size (`14sp`), which FastText also resolves `em` sizes against. */
internal const val DEFAULT_TEXT_SIZE_SP = 14f

/**
 * An `em` font size as an `sp` one, against the inherited (ambient) size, else the 14sp default, as
 * CSS resolves `em` against the parent's font size and FastText against the default. Compose would
 * otherwise resolve a top-level `em` against the platform `Paint`'s 12px default.
 */
@androidx.compose.runtime.Composable
@androidx.compose.runtime.ReadOnlyComposable
internal fun androidx.compose.ui.unit.TextUnit.resolveEmFontSize():
  androidx.compose.ui.unit.TextUnit {
  if (!isEm) return this
  val ambient = androidx.compose.material3.LocalTextStyle.current.fontSize
  val base = if (ambient.isSp) ambient.value else DEFAULT_TEXT_SIZE_SP
  return (value * base).sp
}

/**
 * This style with the CSS paragraph direction: as in CSS, a paragraph's base direction is its
 * element's `direction` (the layout direction), not its first strong character, so English in a
 * `dir="rtl"` subtree is right-aligned by `text-align: start` (`TextAlign.Start`), as on web and
 * iOS. A style that already sets a direction keeps it: `dir="auto"` provides
 * `TextDirection.Content` (`LocalAetherTextDirection`), which detects it from the text.
 */
@androidx.compose.runtime.Composable
@androidx.compose.runtime.ReadOnlyComposable
internal fun androidx.compose.ui.text.TextStyle.withCssTextDirection():
  androidx.compose.ui.text.TextStyle {
  if (textDirection != androidx.compose.ui.text.style.TextDirection.Unspecified) return this
  val rtl =
    androidx.compose.ui.platform.LocalLayoutDirection.current ==
      androidx.compose.ui.unit.LayoutDirection.Rtl
  return if (rtl) CssRtlTextDirectionStyle.merge(this) else CssLtrTextDirectionStyle.merge(this)
}

/**
 * Rounds a CSS `line-height` up to a whole `sp` (1x CSS pixel), matching the 1x line-box rounding
 * in Web CSS and iOS `FastTextState.measure` (`ceil(target_line_height_px)` at `1.0` density), so a
 * `14sp` paragraph with `line-height: 1.4` (`19.6sp`) has a `20sp` (`20dp`) line box at any screen
 * density rather than `59px` (`19.67dp`) at `3x` (`xxhdpi`).
 */
internal fun resolveCssLineHeight(
  fontSize: androidx.compose.ui.unit.TextUnit,
  lineHeight: androidx.compose.ui.unit.TextUnit,
): androidx.compose.ui.unit.TextUnit {
  if (PerfFlags.androidNativeTextParity) return lineHeight
  val sizeSp =
    when {
      fontSize.isSp && fontSize.value > 0f -> fontSize.value
      fontSize.isEm && fontSize.value > 0f -> fontSize.value * DEFAULT_TEXT_SIZE_SP
      else -> DEFAULT_TEXT_SIZE_SP
    }
  val lineSp =
    when {
      lineHeight.isSp -> lineHeight.value
      lineHeight.isEm -> lineHeight.value * sizeSp
      else -> return lineHeight
    }
  return if (lineSp > 0f) kotlin.math.ceil(lineSp).sp else lineHeight
}

/**
 * The line box for a `line-height` below the font's own height (ascent + descent), as CSS lays it
 * out: each line exactly `line-height` tall, the glyphs free to overflow it, the first and last
 * lines included (a 12px `line-height: 1` label is 12px tall, not 14). Compose keeps the font's
 * extents on the first and last lines by default (it pads a shrunk line back, whatever the
 * `LineHeightStyle`), except with `Trim.Both` in `Mode.Tight`, which trims both to the line box.
 * `Trim.Both` would also drop the half-leading a `line-height` above the font height keeps, so this
 * applies only below it, and is null otherwise (the style keeps its own line box). Proportional, as
 * FastText distributes the difference (`fast_text_shaper.rs`). Null for the native-parity mode,
 * which keeps the platform's line box.
 *
 * The font height is the generic face's for [fontFamily] (a named or app family measures as the
 * default face), from its unrounded metrics.
 */
internal fun cssShortLineHeightStyle(
  fontSize: androidx.compose.ui.unit.TextUnit,
  lineHeight: androidx.compose.ui.unit.TextUnit,
  fontFamily: androidx.compose.ui.text.font.FontFamily?,
  fontWeight: FontWeight?,
): androidx.compose.ui.text.style.LineHeightStyle? {
  if (PerfFlags.androidNativeTextParity) return null
  val sizeSp = if (fontSize.isSp && fontSize.value > 0f) fontSize.value else DEFAULT_TEXT_SIZE_SP
  val lineSp =
    when {
      lineHeight.isSp -> lineHeight.value
      lineHeight.isEm -> lineHeight.value * sizeSp
      else -> return CssDefaultLineHeightStyle
    }
  if (!(lineSp > 0f)) return CssDefaultLineHeightStyle
  val fontHeightSp = sizeSp * naturalLineHeightRatio(fontFamily, fontWeight?.weight ?: 400)
  return if (lineSp < fontHeightSp) CssShortLineHeightStyle else CssDefaultLineHeightStyle
}

/**
 * This style with [cssShortLineHeightStyle]'s line box when [lineHeight] is below the font height;
 * unspecified [fontSize] / [lineHeight] / [fontFamily] / [fontWeight] read this style's own.
 */
internal fun androidx.compose.ui.text.TextStyle.withCssShortLineBox(
  fontSize: androidx.compose.ui.unit.TextUnit,
  lineHeight: androidx.compose.ui.unit.TextUnit,
  fontFamily: androidx.compose.ui.text.font.FontFamily?,
  fontWeight: FontWeight?,
): androidx.compose.ui.text.TextStyle {
  val effectiveLineHeight =
    if (lineHeight != androidx.compose.ui.unit.TextUnit.Unspecified) lineHeight else this.lineHeight
  val short =
    cssShortLineHeightStyle(
      if (fontSize != androidx.compose.ui.unit.TextUnit.Unspecified) fontSize else this.fontSize,
      effectiveLineHeight,
      fontFamily ?: this.fontFamily,
      fontWeight ?: this.fontWeight,
    ) ?: return this
  return copy(lineHeightStyle = short)
}

private val CssShortLineHeightStyle = run {
  val base =
    androidx.compose.ui.text.style.LineHeightStyle(
      alignment = androidx.compose.ui.text.style.LineHeightStyle.Alignment.Proportional,
      trim = androidx.compose.ui.text.style.LineHeightStyle.Trim.Both,
    )
  // Compose 1.8+ adds `LineHeightStyle.Mode.Tight`, which keeps compact CSS line heights
  // (`line-height < 1.15em`) from being inflated by font metrics. Resolve the 3-arg constructor
  // reflectively once so the SDK also compiles against Compose 1.7.x in standalone Gradle builds.
  runCatching {
      val cls = androidx.compose.ui.text.style.LineHeightStyle::class.java
      val modeClass = Class.forName("androidx.compose.ui.text.style.LineHeightStyle\$Mode")
      val companion =
        modeClass.getDeclaredField("Companion").apply { isAccessible = true }.get(null)
          ?: return@runCatching base
      val getTight =
        companion.javaClass.declaredMethods
          .firstOrNull { it.name.startsWith("getTight") }
          ?.apply { isAccessible = true }
      val tightMode = (getTight?.invoke(companion) as? Int) ?: 2
      val alignment = cls.getDeclaredField("alignment").apply { isAccessible = true }.getFloat(base)
      val trim = cls.getDeclaredField("trim").apply { isAccessible = true }.getInt(base)
      val ctor =
        cls.declaredConstructors
          .firstOrNull {
            it.parameterCount == 3 &&
              it.parameterTypes[0] == Float::class.javaPrimitiveType &&
              it.parameterTypes[1] == Int::class.javaPrimitiveType &&
              it.parameterTypes[2] == Int::class.javaPrimitiveType
          }
          ?.apply { isAccessible = true }
      (ctor?.newInstance(alignment, trim, tightMode)
        as? androidx.compose.ui.text.style.LineHeightStyle) ?: base
    }
    .getOrDefault(base)
}

private val naturalLineHeightRatios = java.util.concurrent.ConcurrentHashMap<Int, Float>()

/** (descent - ascent) / size of the generic face [fontFamily] maps to, at [weight]. */
internal fun naturalLineHeightRatio(
  fontFamily: androidx.compose.ui.text.font.FontFamily?,
  weight: Int,
): Float {
  val familyKey =
    when (fontFamily) {
      androidx.compose.ui.text.font.FontFamily.Serif -> 2
      androidx.compose.ui.text.font.FontFamily.Monospace -> 3
      androidx.compose.ui.text.font.FontFamily.Cursive -> 4
      else -> 1
    }
  val key = (familyKey shl 16) or weight.coerceIn(1, 1000)
  return naturalLineHeightRatios.getOrPut(key) {
    runCatching {
        val base =
          when (familyKey) {
            2 -> android.graphics.Typeface.SERIF
            3 -> android.graphics.Typeface.MONOSPACE
            4 -> android.graphics.Typeface.create("cursive", android.graphics.Typeface.NORMAL)
            else -> android.graphics.Typeface.SANS_SERIF
          }
        val paint = android.graphics.Paint()
        paint.typeface =
          if (android.os.Build.VERSION.SDK_INT >= 28) {
            android.graphics.Typeface.create(base, weight.coerceIn(1, 1000), false)
          } else {
            base
          }
        paint.textSize = 100f
        val fm = paint.fontMetrics
        ((fm.descent - fm.ascent) / 100f).takeIf { it > 0f } ?: DEFAULT_NATURAL_LINE_HEIGHT_RATIO
      }
      .getOrDefault(DEFAULT_NATURAL_LINE_HEIGHT_RATIO)
  }
}

/** Roboto's (ascender 1900 + descender 500) / 2048 units per em. */
private const val DEFAULT_NATURAL_LINE_HEIGHT_RATIO = 2400f / 2048f

/** This style with the app's bundled default family ([Fonts.defaultFamilyFor]) for its own. */
internal fun androidx.compose.ui.text.TextStyle.withAppDefaultFamily():
  androidx.compose.ui.text.TextStyle {
  val family = Fonts.defaultFamilyFor(fontFamily)
  return if (family == fontFamily) this else copy(fontFamily = family)
}

private val CssLtrTextDirectionStyle =
  androidx.compose.ui.text.TextStyle(
    textDirection = androidx.compose.ui.text.style.TextDirection.Ltr
  )
private val CssRtlTextDirectionStyle =
  androidx.compose.ui.text.TextStyle(
    textDirection = androidx.compose.ui.text.style.TextDirection.Rtl
  )

// Must be `inline` so it shares `RenderComposeNodeInternal`'s `RecomposeScope` (`UpbNode` is a
// value class whose handle stays constant across in-place arena updates).
@Composable
internal inline fun RenderPlainStaticTextNode(
  node: UpbNode,
  vp: Long,
  modifier: Modifier,
  env: LeanRenderEnv? = null,
  preloadedLabel: String? = null,
  mayBeInvalidated: Boolean = true,
) {
  // `contenteditable`: editable in place, like an input (FormExtras.kt). Mirrors iOS
  // `renderAetherTextNodeContent`.
  if (isContentEditableValue(node.contentEditable(vp))) {
    RenderContentEditableText(node, vp, modifier, env?.viewportState, env)
    return
  }
  val nativeParity = PerfFlags.androidNativeTextParity
  val inheritedAlignCode = env?.inheritedTextAlignCode ?: 0
  val interactionColor =
    (if (env != null) env.interactionTextColor else LocalInteractionTextColor.current)?.color
  val useBasicText =
    if (env != null) {
      env.useDefaultPlainStaticText
    } else {
      nativeParity ||
        isDefaultAmbientTextStyle(
          androidx.compose.material3.LocalTextStyle.current,
          androidx.compose.material3.LocalContentColor.current,
        )
    }
  if (useBasicText) {
    val basePlain = effectivePlainStaticTextStyle()
    val style =
      if (env != null) {
        env.plainStaticTextStyle
      } else {
        val loc = LocalAetherLocaleList.current
        val dir = LocalAetherTextDirection.current
        if (loc != null || dir != null) {
          basePlain.copy(
            localeList = loc,
            textDirection = dir ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
          )
        } else {
          basePlain
        }
      }
    if (
      PerfFlags.fastText &&
        (style === DefaultPlainStaticTextStyle ||
          style === DefaultAndroidNativePlainStaticTextStyle)
    ) {
      val fastTypoLo =
        if (interactionColor != null) {
          (DEFAULT_PLAIN_STATIC_TYPO_LO and 0xFFFF_FFFFL) or
            ((interactionColor.toArgb().toLong() and 0xFFFF_FFFFL) shl 32)
        } else {
          DEFAULT_PLAIN_STATIC_TYPO_LO
        }
      val baseFastTypoHi =
        if (inheritedAlignCode != 0) {
          DEFAULT_PLAIN_STATIC_TYPO_HI or
            ((inheritedAlignCode.toLong() and TYPO_HI_TEXT_ALIGN_MASK) shl TYPO_HI_TEXT_ALIGN_SHIFT)
        } else {
          DEFAULT_PLAIN_STATIC_TYPO_HI
        }
      val fastTypoHi =
        if (interactionColor != null) {
          (baseFastTypoHi and (TYPO_HI_COLOR_KIND_MASK shl TYPO_HI_COLOR_KIND_SHIFT).inv()) or
            (1L shl TYPO_HI_COLOR_KIND_SHIFT)
        } else {
          baseFastTypoHi
        }
      RenderFastTextNode(
        node = node,
        vp = vp,
        modifier = modifier,
        typoLo = fastTypoLo,
        typoHi = fastTypoHi,
        mayBeInvalidated = mayBeInvalidated,
      )
      return
    }
    val label = preloadedLabel ?: node.textValueStr(vp) ?: ""
    val alignedStyle =
      if (inheritedAlignCode != 0) {
        style.copy(textAlign = textAlignFromTypoCode(inheritedAlignCode))
      } else {
        style
      }
    val effectiveStyle =
      when {
        interactionColor != null -> alignedStyle.copy(color = interactionColor)
        DefaultTextColor.isBlack -> alignedStyle
        else -> alignedStyle.copy(color = DefaultTextColor.color)
      }
    val displayLabel = cssDisplayText(label)
    androidx.compose.foundation.text.BasicText(
      text = displayLabel,
      modifier = modifier.cssDisplayTextSemantics(label, displayLabel),
      style = effectiveStyle.withAppDefaultFamily().withCssTextDirection(),
    )
  } else {
    val label = preloadedLabel ?: node.textValueStr(vp) ?: ""
    val loc = env?.aetherLocaleList ?: LocalAetherLocaleList.current
    val dir = env?.aetherTextDirection ?: LocalAetherTextDirection.current
    val baseStyle =
      if (nativeParity) DefaultAndroidNativePlainStaticTextStyle
      else androidx.compose.material3.LocalTextStyle.current
    val effectiveStyle =
      if (loc != null || dir != null) {
        baseStyle.merge(
          androidx.compose.ui.text.TextStyle(
            localeList = loc,
            textDirection = dir ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
          )
        )
      } else {
        baseStyle
      }
    val displayLabel = cssDisplayText(label)
    Text(
      text = displayLabel,
      modifier = modifier.cssDisplayTextSemantics(label, displayLabel),
      color =
        interactionColor
          ?: if (DefaultTextColor.isBlack) Color.Unspecified else DefaultTextColor.color,
      fontWeight = FontWeight.Normal,
      fontStyle = androidx.compose.ui.text.font.FontStyle.Normal,
      textAlign = textAlignFromTypoCode(inheritedAlignCode),
      lineHeight =
        if (nativeParity) androidx.compose.ui.unit.TextUnit.Unspecified
        else resolveCssLineHeight(effectiveStyle.fontSize, 1.4f.em),
      textDecoration = androidx.compose.ui.text.style.TextDecoration.None,
      style = effectiveStyle.withAppDefaultFamily().withCssTextDirection(),
    )
  }
}

internal fun ComponentRegistry.registerTextComponents() {
  register("TEXT") { node, layoutModifier, context ->
    val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
    RenderTextNode(
      node = node,
      vp = vp,
      renderFlags = node.renderFlags(vp),
      layoutModifier = layoutModifier,
      viewportState = context.viewportState,
      env = context.leanEnv,
    )
  }
}

/**
 * CSS `text-transform: capitalize`: upper-cases the first letter of every word. A word starts at
 * any letter/digit that follows a non-alphanumeric character (or the start of the string);
 * everything else, including whitespace runs, is preserved verbatim.
 */
internal fun capitalizeWords(text: String): String {
  if (text.isEmpty()) return text
  val sb = StringBuilder(text.length)
  var atWordStart = true
  for (ch in text) {
    if (ch.isLetterOrDigit()) {
      sb.append(if (atWordStart && ch.isLowerCase()) ch.titlecase() else ch.toString())
      atWordStart = false
    } else {
      sb.append(ch)
      // Browsers keep apostrophes word-internal ("don't" -> "Don't").
      atWordStart = ch != '\'' && ch != '\u2019'
    }
  }
  return sb.toString()
}

private val TYPOGRAPHY_NUM_REGEX = Regex("([0-9]+(?:\\.[0-9]+)?)")

private fun parseTypographyFontSize(sizeStr: String): androidx.compose.ui.unit.TextUnit? {
  val s = sizeStr.trim().lowercase()
  if (s.isEmpty()) return null
  if (s.endsWith("rem")) {
    val v = s.removeSuffix("rem").trim().toFloatOrNull()
    if (v != null) return (v * 16f).sp
  }
  if (s.endsWith("em")) {
    val v = s.removeSuffix("em").trim().toFloatOrNull()
    if (v != null) return (v * 16f).sp
  }
  val numStr = TYPOGRAPHY_NUM_REGEX.find(s)?.groupValues?.get(1)
  val numVal = numStr?.toFloatOrNull() ?: return null
  return numVal.sp
}

private fun parseTypographyFontWeight(weightStr: String): FontWeight {
  val s = weightStr.trim().lowercase()
  val num = s.toIntOrNull()
  if (num != null) {
    return when {
      num >= 700 -> FontWeight.Bold
      num >= 600 -> FontWeight.SemiBold
      num >= 500 -> FontWeight.Medium
      num >= 400 -> FontWeight.Normal
      else -> FontWeight.Light
    }
  }
  return when (s) {
    "bold",
    "heavy",
    "black" -> FontWeight.Bold
    "semibold",
    "demi-bold" -> FontWeight.SemiBold
    "medium" -> FontWeight.Medium
    "light",
    "thin" -> FontWeight.Light
    "normal",
    "regular" -> FontWeight.Normal
    else -> FontWeight.Normal
  }
}

/** Weight for an `a11y_heading_level` heading without an authored weight. */
internal fun resolveHeadingFontWeight(
  node: UpbNode,
  vp: Long,
  renderFlags: Long = node.renderFlags(vp),
): FontWeight {
  val levelInt =
    if ((renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L) node.a11yHeadingLevelVal(vp) else null
  if (levelInt != null) {
    return when (levelInt) {
      1 -> FontWeight.Bold
      2,
      3 -> FontWeight.SemiBold
      else -> FontWeight.Normal
    }
  }
  return FontWeight.Normal
}

fun resolveDensityVariant(rawUrl: String, srcset: String?, density: Float): String {
  if (srcset.isNullOrEmpty()) return rawUrl
  val entries = srcset.split(",").map { it.trim() }
  var bestUrl = rawUrl
  var bestDiff = Float.MAX_VALUE
  for (entry in entries) {
    val parts = entry.split("\\s+".toRegex())
    if (parts.size == 2) {
      val candidateUrl = parts[0]
      val descriptor = parts[1]
      if (descriptor.endsWith("x")) {
        val candidateDensity = descriptor.removeSuffix("x").toFloatOrNull() ?: 1.0f
        val diff = kotlin.math.abs(candidateDensity - density)
        if (diff < bestDiff) {
          bestDiff = diff
          bestUrl = candidateUrl
        }
      }
    }
  }
  return bestUrl
}

internal fun formatListItemMarker(
  parentOl: Boolean,
  num: Int,
  styleCode: Int?,
  listType: String = "1",
): String {
  when (styleCode) {
    1 -> return "$num." // DECIMAL
    2 -> return "${('a'.code + (num - 1).coerceAtLeast(0) % 26).toChar()}." // LOWER_ALPHA
    3 -> return "${('A'.code + (num - 1).coerceAtLeast(0) % 26).toChar()}." // UPPER_ALPHA
    4 -> return "${toRomanNumeral(num).lowercase()}." // LOWER_ROMAN
    5 -> return "${toRomanNumeral(num).uppercase()}." // UPPER_ROMAN
    6 -> return "•" // DISC
    7 -> return "◦" // CIRCLE
    8 -> return "▪" // SQUARE
    9 -> return "" // NONE
  }
  return if (parentOl) {
    when (listType) {
      "a" -> "${('a'.code + (num - 1).coerceAtLeast(0) % 26).toChar()}."
      "A" -> "${('A'.code + (num - 1).coerceAtLeast(0) % 26).toChar()}."
      "i" -> "${toRomanNumeral(num).lowercase()}."
      "I" -> "${toRomanNumeral(num).uppercase()}."
      else -> "$num."
    }
  } else {
    "•"
  }
}

private fun toRomanNumeral(n: Int): String {
  if (n <= 0) return n.toString()
  val values = intArrayOf(1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1)
  val symbols = arrayOf("M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I")
  var remaining = n
  val sb = StringBuilder()
  for (i in values.indices) {
    while (remaining >= values[i]) {
      sb.append(symbols[i])
      remaining -= values[i]
    }
  }
  return sb.toString()
}

@Composable
internal fun resolveComposeTextShadow(
  shadows: List<TypedBoxShadow>
): androidx.compose.ui.graphics.Shadow? {
  val first = shadows.firstOrNull() ?: return null
  val density = androidx.compose.ui.platform.LocalDensity.current
  return with(density) {
    androidx.compose.ui.graphics.Shadow(
      color = first.color,
      offset = androidx.compose.ui.geometry.Offset(first.offsetX.toPx(), first.offsetY.toPx()),
      blurRadius = first.blurRadius.toPx(),
    )
  }
}

/**
 * CSS paints every `text-shadow` layer (the first on top), but a Compose `TextStyle` holds one
 * shadow. The first layer rides on the text's own style ([resolveComposeTextShadow]); this returns
 * layers 2..n, which [drawExtraTextShadowLayers] paints behind the text. Empty for 0 or 1 shadows.
 */
@Composable
internal fun resolveExtraComposeTextShadows(
  shadows: List<TypedBoxShadow>
): List<androidx.compose.ui.graphics.Shadow> {
  if (shadows.size < 2) return emptyList()
  val density = androidx.compose.ui.platform.LocalDensity.current
  return with(density) {
    shadows.subList(1, shadows.size).map {
      androidx.compose.ui.graphics.Shadow(
        color = it.color,
        offset = androidx.compose.ui.geometry.Offset(it.offsetX.toPx(), it.offsetY.toPx()),
        blurRadius = it.blurRadius.toPx(),
      )
    }
  }
}

/**
 * Paints shadow-only copies of [layout] for the extra `text-shadow` layers [shadows] (layers 2..n,
 * see [resolveExtraComposeTextShadows]), last layer lowest as in CSS. Call before the text itself
 * draws so they land under its glyphs and its own (first-layer) shadow.
 *
 * Each copy's glyphs are translated off to the left, outside a clip around the text, while its
 * shadow offset compensates by the same amount, so only the shadow lands in place. The glyphs are
 * opaque because Android takes an opaque shadow color's alpha from the paint.
 */
internal fun androidx.compose.ui.graphics.drawscope.DrawScope.drawExtraTextShadowLayers(
  layout: androidx.compose.ui.text.TextLayoutResult,
  shadows: List<androidx.compose.ui.graphics.Shadow>,
) {
  val w = maxOf(size.width, layout.size.width.toFloat())
  val h = maxOf(size.height, layout.size.height.toFloat())
  for (i in shadows.indices.reversed()) {
    val s = shadows[i]
    // Room for the shadow's offset and blur; the shifted glyphs end at -2 * pad, outside the clip.
    val pad = kotlin.math.abs(s.offset.x) + kotlin.math.abs(s.offset.y) + 2f * s.blurRadius + 1f
    val shift = w + 2f * pad
    clipRect(-pad, -pad, w + pad, h + pad) {
      translate(left = -shift) {
        drawText(
          layout,
          color = Color.Black,
          shadow =
            s.copy(offset = androidx.compose.ui.geometry.Offset(s.offset.x + shift, s.offset.y)),
        )
      }
    }
  }
}

/**
 * Draws [shadows] behind the text whose latest layout [layout] holds (see
 * [drawExtraTextShadowLayers]).
 */
internal fun Modifier.extraTextShadowLayers(
  shadows: List<androidx.compose.ui.graphics.Shadow>,
  layout: androidx.compose.runtime.State<androidx.compose.ui.text.TextLayoutResult?>,
): Modifier =
  if (shadows.isEmpty()) this
  else this.drawBehind { layout.value?.let { drawExtraTextShadowLayers(it, shadows) } }

/** Holds a text's latest [androidx.compose.ui.text.TextLayoutResult] for draw-phase readers. */
internal class TextLayoutSink {
  val layout =
    androidx.compose.runtime.mutableStateOf<androidx.compose.ui.text.TextLayoutResult?>(null)
  val onTextLayout: (androidx.compose.ui.text.TextLayoutResult) -> Unit = { layout.value = it }
}

// Must be `inline` so it shares its caller's `RecomposeScope` (`UpbNode` is a value class whose
// handle stays constant across in-place arena updates).
@Composable
internal inline fun RenderTextNode(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState,
  env: LeanRenderEnv? = null,
) {
  val lean = PerfFlags.leanComposeNode
  // `white-space: nowrap` / `pre` (a button label inherits it): one line, overflowing its box.
  val textModifier =
    if (node.isNoWrapText(vp)) layoutModifier.then(NoWrapTextElement) else layoutModifier
  val interactionText =
    if (env != null) env.interactionTextColor else LocalInteractionTextColor.current
  val hasAnyTextStyleTrait =
    (renderFlags and
      (RENDER_FLAG_STYLE_TEXT_STYLE or
        RENDER_FLAG_TEXT_HAS_EXTRAS or
        RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY or
        RENDER_FLAG_HAS_CLASS_SELECTORS or
        RENDER_FLAG_HAS_SEMANTICS_EXTRAS or
        RENDER_FLAG_HAS_A11Y_PROPS)) != 0L
  val mayBeInvalidated = !lean || (renderFlags and RENDER_FLAG_MAY_BE_INVALIDATED) != 0L
  if (!hasAnyTextStyleTrait) {
    RenderPlainStaticTextNode(
      node = node,
      vp = vp,
      modifier = textModifier,
      env = env,
      mayBeInvalidated = mayBeInvalidated,
    )
    return
  }
  // `contenteditable` (FormExtras.kt); the plain path above checks it itself.
  if (isContentEditableValue(node.contentEditable(vp))) {
    RenderContentEditableText(node, vp, textModifier, viewportState, env)
    return
  }

  val typoLo = if (lean) node.typoLo(vp) else 0L
  val rawTypoHi = if (lean) node.typoHi(vp) else 0L
  val inheritedAlignCode = env?.inheritedTextAlignCode ?: 0
  val typoHi =
    if (
      lean &&
        inheritedAlignCode != 0 &&
        ((rawTypoHi ushr TYPO_HI_TEXT_ALIGN_SHIFT) and TYPO_HI_TEXT_ALIGN_MASK) == 0L
    ) {
      rawTypoHi or
        ((inheritedAlignCode.toLong() and TYPO_HI_TEXT_ALIGN_MASK) shl TYPO_HI_TEXT_ALIGN_SHIFT)
    } else {
      rawTypoHi
    }
  val hasTextStyle = (renderFlags and RENDER_FLAG_STYLE_TEXT_STYLE) != 0L
  val hasExtrasFlag = (renderFlags and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L
  val hasExtras = !lean || hasExtrasFlag
  val userSelectable = hasExtras && hasTextStyle && node.userSelectableVal(vp) == true
  val hasLineOrAlign = !lean || (renderFlags and RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN) != 0L
  val hasSpansOrCoalesced =
    if (lean) {
      (typoHi and TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0L
    } else {
      hasExtrasFlag
    }

  val textTransformCode =
    if (lean) {
      ((typoHi ushr TYPO_HI_TEXT_TRANSFORM_SHIFT) and TYPO_HI_TEXT_TRANSFORM_MASK).toInt()
    } else if (hasTextStyle && hasExtras) {
      node.textTransformCode(vp)
    } else {
      0
    }

  val hasSemanticsExtras = (renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L
  val explicitLocaleList = if (hasSemanticsExtras) node.localeListVal(vp) else null
  val effectiveLocaleList =
    explicitLocaleList ?: (if (env != null) env.aetherLocaleList else LocalAetherLocaleList.current)
  val effectiveTextDirection =
    when {
      hasSemanticsExtras && node.isAutoLayoutDirectionVal(vp) ->
        androidx.compose.ui.text.style.TextDirection.Content
      hasSemanticsExtras && node.layoutDirectionVal(vp) != null -> null
      env != null -> env.aetherTextDirection
      else -> LocalAetherTextDirection.current
    }

  val nativeParity = PerfFlags.androidNativeTextParity
  // A family the host's font resolver (or the system) has: drawn by the platform, never by the
  // basic or FastText paths, which only know the generic faces.
  val namedFamilyCode =
    lean &&
      ((typoHi ushr TYPO_HI_FONT_FAMILY_SHIFT) and TYPO_HI_FONT_FAMILY_MASK).toInt() ==
        TYPO_FONT_FAMILY_NAMED
  val resolvedNamedFamily =
    if (namedFamilyCode) namedFontFamilyFromCss(node.layoutStyleTextStyleFontFamily(vp)) else null
  val useBasicText =
    !userSelectable &&
      resolvedNamedFamily == null &&
      lean &&
      explicitLocaleList == null &&
      effectiveTextDirection == null &&
      (if (env != null) {
        env.useDefaultPlainStaticText
      } else {
        nativeParity ||
          isDefaultAmbientTextStyle(
            androidx.compose.material3.LocalTextStyle.current,
            androidx.compose.material3.LocalContentColor.current,
          )
      })

  // Milestone 2 rich text (RichText.kt): attachments, drawn decorations, custom cuts, auto-size
  // and font axes, plus run actions, rounded run backgrounds, run line styles and run `wght` /
  // `ital` / `slnt` axes unless FastText draws the node (both RenderFastTextNode calls below; it
  // hit-tests and draws those). It skips the FastText and plain BasicText paths below.
  val richSpans = if (hasSpansOrCoalesced) node.packedTextSpans(vp) else null
  // A `color` transition track (§17.3) -- the text's own, or that of the ancestor it inherits its
  // color from -- animates the color the text draws, so the text skips both FastText paths (they
  // pack the color into the typography key, which would re-shape per frame) and draws with
  // BasicText below.
  val textColorSource = node.textColorTransitionSource(vp)
  val textColorAnimated = textColorSource != null
  val fastTextDraws =
    !textColorAnimated && useBasicText && PerfFlags.fastText && effectiveLocaleList == null
  val isRichText =
    richTextNeeded(
      node,
      vp,
      richSpans,
      checkNodeStyle = !lean || (typoHi and TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) != 0L,
      onFastText = fastTextDraws,
    )
  val hasRunActions =
    packedSpansHaveActions(richSpans) ||
      ((renderFlags and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L && indicatorHasActions(node, vp))
  val runDispatch =
    if (!isRichText && fastTextDraws && hasRunActions) {
      runActionDispatch(node, vp, viewportState, env)
    } else {
      null
    }

  // Fast path: pure scalar / semantic typography with BasicText.
  if (!isRichText && !textColorAnimated && useBasicText && isPureScalarTypo(typoHi, renderFlags)) {
    val scalarInteractionColor = resolveScalarInteractionColor(node, vp, typoHi, interactionText)
    val effectiveTypoLo =
      if (scalarInteractionColor != null) {
        (typoLo and 0xFFFF_FFFFL) or
          ((scalarInteractionColor.toArgb().toLong() and 0xFFFF_FFFFL) shl 32)
      } else {
        typoLo
      }
    val effectiveTypoHi =
      if (scalarInteractionColor != null) {
        (typoHi and (TYPO_HI_COLOR_KIND_MASK shl TYPO_HI_COLOR_KIND_SHIFT).inv()) or
          (1L shl TYPO_HI_COLOR_KIND_SHIFT)
      } else {
        typoHi
      }
    if (PerfFlags.fastText && effectiveLocaleList == null) {
      RenderFastTextNode(
        node = node,
        vp = vp,
        modifier = textModifier,
        typoLo = effectiveTypoLo,
        typoHi = effectiveTypoHi,
        mayBeInvalidated = mayBeInvalidated,
        runDispatch = runDispatch,
      )
      return
    }
    val label = node.textValueStr(vp) ?: ""
    val transformedLabel: String
    val annotatedLabel: androidx.compose.ui.text.AnnotatedString?
    if (hasSpansOrCoalesced) {
      val cachedEntry =
        if (PerfFlags.optimizedUpdates) {
          viewportState.getCachedAnnotatedText(node.handle, textTransformCode, label)
        } else {
          null
        }
      if (cachedEntry != null) {
        transformedLabel = cachedEntry.transformedLabel
        annotatedLabel = cachedEntry.annotated
      } else {
        val resolvedLabel = node.coalescedText(vp) ?: label
        val computedTransformed =
          when (textTransformCode) {
            1 -> resolvedLabel.uppercase()
            2 -> resolvedLabel.lowercase()
            3 -> capitalizeWords(resolvedLabel)
            else -> resolvedLabel
          }
        val packedSpans = node.packedTextSpans(vp)
        val computedAnnotated =
          if (packedSpans != null && packedSpans.size >= PACKED_TEXT_SPAN_INTS) {
            com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans(
              computedTransformed,
              packedSpans,
              resolvedLabel,
              textTransformCode,
            )
          } else {
            null
          }
        if (PerfFlags.optimizedUpdates) {
          viewportState.putCachedAnnotatedText(
            handle = node.handle,
            textTransformCode = textTransformCode,
            rawLabel = label,
            transformedLabel = computedTransformed,
            annotated = computedAnnotated,
          )
        }
        transformedLabel = computedTransformed
        annotatedLabel = computedAnnotated
      }
    } else {
      transformedLabel =
        when (textTransformCode) {
          1 -> label.uppercase()
          2 -> label.lowercase()
          3 -> capitalizeWords(label)
          else -> label
        }
      annotatedLabel = null
    }
    val baseScalarStyle = lookupOrCreateScalarTextStyle(effectiveTypoLo, effectiveTypoHi)
    val resolvedTextStyle =
      if (effectiveLocaleList != null) {
        baseScalarStyle.copy(localeList = effectiveLocaleList)
      } else {
        baseScalarStyle
      }
    if (annotatedLabel != null) {
      androidx.compose.foundation.text.BasicText(
        text = annotatedLabel,
        modifier = textModifier,
        style = resolvedTextStyle.withCssTextDirection(),
        overflow = androidx.compose.ui.text.style.TextOverflow.Clip,
        maxLines = Int.MAX_VALUE,
      )
    } else {
      val displayLabel = cssDisplayText(transformedLabel)
      androidx.compose.foundation.text.BasicText(
        text = displayLabel,
        modifier = textModifier.cssDisplayTextSemantics(transformedLabel, displayLabel),
        style = resolvedTextStyle.withCssTextDirection(),
        overflow = androidx.compose.ui.text.style.TextOverflow.Clip,
        maxLines = Int.MAX_VALUE,
      )
    }
    return
  }

  val hasMaxLinesOrLetterSpacing =
    if (lean) {
      (typoHi and TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) != 0L
    } else {
      hasTextStyle && hasExtras
    }

  val maxLinesVal =
    if (hasMaxLinesOrLetterSpacing) node.maxLinesVal(vp) ?: Int.MAX_VALUE else Int.MAX_VALUE

  val letterSpacingVal =
    if (hasMaxLinesOrLetterSpacing) {
      node.letterSpacingSp(vp, viewportState) ?: androidx.compose.ui.unit.TextUnit.Unspecified
    } else {
      androidx.compose.ui.unit.TextUnit.Unspecified
    }

  val semTypo =
    if (!lean && (renderFlags and RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0L) {
      node.semanticTypographyVal(vp)
    } else {
      SemanticTypography.NONE
    }
  val fontSizeVal =
    (if (lean) {
        when (
          ((typoHi ushr TYPO_HI_FONT_SIZE_KIND_SHIFT) and TYPO_HI_FONT_SIZE_KIND_MASK).toInt()
        ) {
          1 -> Float.fromBits(typoLo.toInt()).sp
          2 -> Float.fromBits(typoLo.toInt()).em
          3 ->
            node.fontSizeSp(vp, viewportState)
              ?: (if ((renderFlags and RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0L) {
                node.semanticTypographyVal(vp).fontScaleEm?.em
              } else {
                null
              })
              ?: androidx.compose.ui.unit.TextUnit.Unspecified
          else -> androidx.compose.ui.unit.TextUnit.Unspecified
        }
      } else {
        (if (hasTextStyle) node.fontSizeSp(vp, viewportState) else null)
          ?: semTypo.fontScaleEm?.em
          ?: androidx.compose.ui.unit.TextUnit.Unspecified
      })
      .resolveEmFontSize()

  val nodeId = if (interactionText != null) node.id(vp) else ""
  val ownInteractionColor = interactionText?.takeIf { it.ownerId == nodeId }?.color
  val inheritedInteractionColor = interactionText?.takeIf { it.ownerId != nodeId }?.color
  val colorScheme = env?.colorScheme ?: Theme.colorScheme
  // A hovered / pressed ancestor's color reaches this text the way CSS inheritance does: in place
  // of a color the text inherits from that ancestor (the core's cascade wrote it into the text's
  // style), never in place of its own or a nearer ancestor's.
  val ancestorInteractionColor =
    interactionText
      ?.takeIf { it.ownerId != nodeId && node.takesTextColorFrom(it.ownerId, vp) }
      ?.color
  val colorValRaw =
    ownInteractionColor
      ?: ancestorInteractionColor
      ?: (if (lean) {
        when (((typoHi ushr TYPO_HI_COLOR_KIND_SHIFT) and TYPO_HI_COLOR_KIND_MASK).toInt()) {
          1 -> Color((typoLo ushr 32).toInt())
          2 -> node.textColorVal(vp, viewportState, colorScheme)
          else -> null
        }
      } else if (hasTextStyle) {
        node.textColorVal(vp, viewportState, colorScheme)
      } else {
        null
      })
      ?: inheritedInteractionColor
      ?: Color.Unspecified
  // A `color` transition track (the text's, or an ancestor's it inherits from) animates it (§17.3).
  val colorVal =
    if (textColorSource != null) animatedTextColor(node, textColorSource, vp, colorValRaw)
    else colorValRaw

  val fontWeightVal =
    if (lean) {
      val fw = ((typoHi ushr TYPO_HI_FONT_WEIGHT_SHIFT) and TYPO_HI_FONT_WEIGHT_MASK).toInt()
      if (fw > 0) {
        fontWeightFromTypoCode(fw)
      } else if (
        (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L &&
          (renderFlags and RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0L
      ) {
        resolveHeadingFontWeight(node, vp, renderFlags)
      } else {
        FontWeight.Normal
      }
    } else {
      (if (hasTextStyle) node.fontWeightVal(vp) else null)
        ?: semTypo.fontWeight
        ?: resolveHeadingFontWeight(node, vp, renderFlags)
    }

  val fontStyleVal =
    if (lean) {
      if (((typoHi ushr TYPO_HI_FONT_STYLE_SHIFT) and TYPO_HI_FONT_STYLE_MASK).toInt() == 2) {
        androidx.compose.ui.text.font.FontStyle.Italic
      } else {
        androidx.compose.ui.text.font.FontStyle.Normal
      }
    } else {
      (if (hasTextStyle && hasExtras) node.fontStyleVal(vp) else null)
        ?: semTypo.fontStyle
        ?: androidx.compose.ui.text.font.FontStyle.Normal
    }

  val fontFamilyVal =
    if (resolvedNamedFamily != null) {
      resolvedNamedFamily
    } else if (lean) {
      fontFamilyFromTypoCode(
        ((typoHi ushr TYPO_HI_FONT_FAMILY_SHIFT) and TYPO_HI_FONT_FAMILY_MASK).toInt()
      )
    } else {
      Fonts.defaultFamilyFor(
        (if (hasTextStyle && hasExtras) node.fontFamilyVal(vp) else null) ?: semTypo.fontFamily
      )
    }

  val textAlignVal =
    if (lean) {
      textAlignFromTypoCode(
        ((typoHi ushr TYPO_HI_TEXT_ALIGN_SHIFT) and TYPO_HI_TEXT_ALIGN_MASK).toInt()
      )
    } else if (hasTextStyle && hasLineOrAlign) {
      node.textAlignVal(vp) ?: textAlignFromTypoCode(inheritedAlignCode)
    } else {
      textAlignFromTypoCode(inheritedAlignCode)
    }

  val defaultLineHeight =
    if (nativeParity) androidx.compose.ui.unit.TextUnit.Unspecified else 1.4f.em
  val lineHeightVal =
    resolveCssLineHeight(
      fontSizeVal,
      if (lean) {
        when (
          ((typoHi ushr TYPO_HI_LINE_HEIGHT_KIND_SHIFT) and TYPO_HI_LINE_HEIGHT_KIND_MASK).toInt()
        ) {
          1 -> Float.fromBits(typoHi.toInt()).sp
          2 -> Float.fromBits(typoHi.toInt()).em
          3 -> node.lineHeightEm(vp, viewportState) ?: defaultLineHeight
          else -> defaultLineHeight
        }
      } else if (hasTextStyle && hasLineOrAlign) {
        node.lineHeightEm(vp, viewportState) ?: defaultLineHeight
      } else {
        defaultLineHeight
      },
    )

  val textDecorationVal =
    if (lean) {
      textDecorationFromTypoCode(
        ((typoHi ushr TYPO_HI_TEXT_DECORATION_SHIFT) and TYPO_HI_TEXT_DECORATION_MASK).toInt()
      )
    } else {
      (if (hasTextStyle && hasExtras) node.textDecorationVal(vp) else null)
        ?: semTypo.textDecoration
        ?: androidx.compose.ui.text.style.TextDecoration.None
    }

  val overflowVal =
    textOverflowFor(
      node.textOverflowCode(vp),
      maxLinesVal,
      if (hasTextStyle) node.layoutStyleTextStyleTruncation(vp) else 0,
    )

  val textShadows =
    if (hasMaxLinesOrLetterSpacing) {
      node.textShadowsList(vp, viewportState, colorScheme)
    } else {
      emptyList()
    }
  val textShadowVal = resolveComposeTextShadow(textShadows)
  val extraTextShadows = resolveExtraComposeTextShadows(textShadows)

  if (isRichText) {
    val effectiveColor = if (colorVal != Color.Unspecified) colorVal else DefaultTextColor.color
    val richStyle =
      lookupOrCreateResolvedTextStyle(
        color = effectiveColor,
        fontSize = fontSizeVal,
        fontWeight = fontWeightVal,
        fontStyle = fontStyleVal,
        fontFamily = fontFamilyVal,
        letterSpacing = letterSpacingVal,
        textDecoration = textDecorationVal,
        textAlign = textAlignVal,
        lineHeight = lineHeightVal,
      )
    val resolvedRichStyle =
      if (effectiveLocaleList != null || effectiveTextDirection != null || textShadowVal != null) {
        richStyle.copy(
          localeList = effectiveLocaleList,
          textDirection =
            effectiveTextDirection ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
          shadow = textShadowVal,
        )
      } else {
        richStyle
      }
    if (userSelectable) {
      androidx.compose.foundation.text.selection.SelectionContainer {
        RenderRichTextNode(
          node = node,
          vp = vp,
          viewportState = viewportState,
          env = env,
          modifier = textModifier,
          style = resolvedRichStyle.withCssTextDirection(),
          maxLines = maxLinesVal,
          textTransformCode = textTransformCode,
          spans = richSpans,
          extraShadows = extraTextShadows,
        )
      }
    } else {
      RenderRichTextNode(
        node = node,
        vp = vp,
        viewportState = viewportState,
        env = env,
        modifier = textModifier,
        style = resolvedRichStyle.withCssTextDirection(),
        maxLines = maxLinesVal,
        textTransformCode = textTransformCode,
        spans = richSpans,
        extraShadows = extraTextShadows,
      )
    }
    return
  }

  if (
    !textColorAnimated &&
      useBasicText &&
      PerfFlags.fastText &&
      effectiveLocaleList == null &&
      textShadowVal == null
  ) {
    val effectiveColor = if (colorVal != Color.Unspecified) colorVal else DefaultTextColor.color
    val resolvedLo = packResolvedTypoLo(effectiveColor, fontSizeVal)
    val resolvedHi =
      packResolvedTypoHi(
        fontSize = fontSizeVal,
        fontWeight = fontWeightVal,
        fontStyle = fontStyleVal,
        fontFamily = fontFamilyVal,
        textDecoration = textDecorationVal,
        textAlign = textAlignVal,
        lineHeight = lineHeightVal,
        textTransformCode = textTransformCode,
        hasSpansOrCoalesced = hasSpansOrCoalesced,
      )
    // `em` letter-spacing resolves against the size FastText lays the text out at (an em font size
    // is relative to the 14sp default there), as the core's solver and iOS resolve it.
    val lsSp =
      when {
        letterSpacingVal.isSp -> letterSpacingVal.value
        letterSpacingVal.isEm ->
          letterSpacingVal.value *
            when {
              fontSizeVal.isSp && fontSizeVal.value > 0f -> fontSizeVal.value
              fontSizeVal.isEm && fontSizeVal.value > 0f -> fontSizeVal.value * 14f
              else -> 14f
            }
        else -> Float.NaN
      }
    RenderFastTextNode(
      node = node,
      vp = vp,
      modifier = textModifier,
      typoLo = resolvedLo,
      typoHi = resolvedHi,
      maxLines = maxLinesVal,
      letterSpacingSp = lsSp,
      mayBeInvalidated = mayBeInvalidated,
      runDispatch = runDispatch,
    )
    return
  }

  val label = node.textValueStr(vp) ?: ""
  val transformedLabel: String
  val annotatedLabel: androidx.compose.ui.text.AnnotatedString?
  if (hasSpansOrCoalesced) {
    val cachedEntry =
      if (PerfFlags.optimizedUpdates) {
        viewportState.getCachedAnnotatedText(node.handle, textTransformCode, label)
      } else {
        null
      }
    if (cachedEntry != null) {
      transformedLabel = cachedEntry.transformedLabel
      annotatedLabel = cachedEntry.annotated
    } else {
      val resolvedLabel = node.coalescedText(vp) ?: label
      val computedTransformed =
        when (textTransformCode) {
          1 -> resolvedLabel.uppercase()
          2 -> resolvedLabel.lowercase()
          3 -> capitalizeWords(resolvedLabel)
          else -> resolvedLabel
        }
      val packedSpans = node.packedTextSpans(vp)
      val computedAnnotated =
        if (packedSpans != null && packedSpans.size >= PACKED_TEXT_SPAN_INTS) {
          com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans(
            computedTransformed,
            packedSpans,
            resolvedLabel,
            textTransformCode,
          )
        } else {
          null
        }
      if (PerfFlags.optimizedUpdates) {
        viewportState.putCachedAnnotatedText(
          handle = node.handle,
          textTransformCode = textTransformCode,
          rawLabel = label,
          transformedLabel = computedTransformed,
          annotated = computedAnnotated,
        )
      }
      transformedLabel = computedTransformed
      annotatedLabel = computedAnnotated
    }
  } else {
    transformedLabel =
      when (textTransformCode) {
        1 -> label.uppercase()
        2 -> label.lowercase()
        3 -> capitalizeWords(label)
        else -> label
      }
    annotatedLabel = null
  }

  // Extra `text-shadow` layers (2..n) draw behind the text from its latest layout.
  val extraShadowSink =
    if (extraTextShadows.isEmpty()) null else androidx.compose.runtime.remember { TextLayoutSink() }
  val plainTextModifier =
    if (extraShadowSink == null) textModifier
    else textModifier.extraTextShadowLayers(extraTextShadows, extraShadowSink.layout)
  val onPlainTextLayout = extraShadowSink?.onTextLayout

  if (useBasicText) {
    val effectiveColor = if (colorVal != Color.Unspecified) colorVal else DefaultTextColor.color
    val baseResolvedStyle =
      lookupOrCreateResolvedTextStyle(
        color = effectiveColor,
        fontSize = fontSizeVal,
        fontWeight = fontWeightVal,
        fontStyle = fontStyleVal,
        fontFamily = fontFamilyVal,
        letterSpacing = letterSpacingVal,
        textDecoration = textDecorationVal,
        textAlign = textAlignVal,
        lineHeight = lineHeightVal,
      )
    val resolvedTextStyle =
      if (effectiveLocaleList != null || effectiveTextDirection != null || textShadowVal != null) {
        baseResolvedStyle.copy(
          localeList = effectiveLocaleList,
          textDirection =
            effectiveTextDirection ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
          shadow = textShadowVal,
        )
      } else {
        baseResolvedStyle
      }
    if (annotatedLabel != null) {
      androidx.compose.foundation.text.BasicText(
        text = annotatedLabel,
        modifier = plainTextModifier,
        onTextLayout = onPlainTextLayout,
        style = resolvedTextStyle.withCssTextDirection(),
        overflow = overflowVal,
        maxLines = maxLinesVal,
      )
    } else {
      val displayLabel = cssDisplayText(transformedLabel)
      androidx.compose.foundation.text.BasicText(
        text = displayLabel,
        modifier = plainTextModifier.cssDisplayTextSemantics(transformedLabel, displayLabel),
        onTextLayout = onPlainTextLayout,
        style = resolvedTextStyle.withCssTextDirection(),
        overflow = overflowVal,
        maxLines = maxLinesVal,
      )
    }
  } else {
    val ambientTextStyle =
      if (nativeParity) DefaultAndroidNativePlainStaticTextStyle
      else androidx.compose.material3.LocalTextStyle.current
    val baseTextStyle =
      ambientTextStyle.withCssShortLineBox(fontSizeVal, lineHeightVal, fontFamilyVal, fontWeightVal)
    val effectiveTextStyle =
      if (effectiveLocaleList != null || effectiveTextDirection != null || textShadowVal != null) {
        baseTextStyle.merge(
          androidx.compose.ui.text.TextStyle(
            localeList = effectiveLocaleList,
            textDirection =
              effectiveTextDirection ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
            shadow = textShadowVal,
          )
        )
      } else {
        baseTextStyle
      }
    if (userSelectable) {
      androidx.compose.foundation.text.selection.SelectionContainer {
        if (annotatedLabel != null) {
          Text(
            text = annotatedLabel,
            modifier = plainTextModifier,
            onTextLayout = onPlainTextLayout ?: {},
            color = colorVal,
            fontSize = fontSizeVal,
            fontWeight = fontWeightVal,
            fontStyle = fontStyleVal,
            fontFamily = fontFamilyVal,
            textAlign = textAlignVal,
            lineHeight = lineHeightVal,
            maxLines = maxLinesVal,
            textDecoration = textDecorationVal,
            letterSpacing = letterSpacingVal,
            overflow = overflowVal,
            style = effectiveTextStyle.withCssTextDirection(),
          )
        } else {
          Text(
            text = transformedLabel,
            modifier = plainTextModifier,
            onTextLayout = onPlainTextLayout,
            color = colorVal,
            fontSize = fontSizeVal,
            fontWeight = fontWeightVal,
            fontStyle = fontStyleVal,
            fontFamily = fontFamilyVal,
            textAlign = textAlignVal,
            lineHeight = lineHeightVal,
            maxLines = maxLinesVal,
            textDecoration = textDecorationVal,
            letterSpacing = letterSpacingVal,
            overflow = overflowVal,
            style = effectiveTextStyle.withCssTextDirection(),
          )
        }
      }
    } else if (annotatedLabel != null) {
      Text(
        text = annotatedLabel,
        modifier = plainTextModifier,
        onTextLayout = onPlainTextLayout ?: {},
        color = colorVal,
        fontSize = fontSizeVal,
        fontWeight = fontWeightVal,
        fontStyle = fontStyleVal,
        fontFamily = fontFamilyVal,
        textAlign = textAlignVal,
        lineHeight = lineHeightVal,
        maxLines = maxLinesVal,
        textDecoration = textDecorationVal,
        letterSpacing = letterSpacingVal,
        overflow = overflowVal,
        style = effectiveTextStyle.withCssTextDirection(),
      )
    } else {
      val displayLabel = cssDisplayText(transformedLabel)
      Text(
        text = displayLabel,
        modifier = plainTextModifier.cssDisplayTextSemantics(transformedLabel, displayLabel),
        onTextLayout = onPlainTextLayout,
        color = colorVal,
        fontSize = fontSizeVal,
        fontWeight = fontWeightVal,
        fontStyle = fontStyleVal,
        fontFamily = fontFamilyVal,
        textAlign = textAlignVal,
        lineHeight = lineHeightVal,
        maxLines = maxLinesVal,
        textDecoration = textDecorationVal,
        letterSpacing = letterSpacingVal,
        overflow = overflowVal,
        style = effectiveTextStyle.withCssTextDirection(),
      )
    }
  }
}

/** CSS `text-overflow` (`TextStyle.text_overflow`): 1 `clip`, 2 `ellipsis`, 0 unset. */
internal fun UpbNode.textOverflowCode(vp: Long): Int =
  if (isValid) layoutStyleTextStyleTextOverflow(vp) else 0

/**
 * How a text clamped to [maxLines] ends: CSS `text-overflow` (`TEXT_TRUNCATION_UNSPECIFIED` follows
 * it), `clip` cutting without an ellipsis and `ellipsis` (the default for a clamped text, as
 * `-webkit-line-clamp` draws) with one. An unclamped text is never cut.
 */
internal fun textOverflowFor(
  code: Int,
  maxLines: Int,
  truncation: Int = 0,
): androidx.compose.ui.text.style.TextOverflow =
  when {
    maxLines == Int.MAX_VALUE -> androidx.compose.ui.text.style.TextOverflow.Clip
    code == TEXT_OVERFLOW_CLIP && truncation == 0 ->
      androidx.compose.ui.text.style.TextOverflow.Clip
    code == TEXT_OVERFLOW_ELLIPSIS -> androidx.compose.ui.text.style.TextOverflow.Ellipsis
    else -> androidx.compose.ui.text.style.TextOverflow.Ellipsis
  }

private const val TEXT_OVERFLOW_CLIP = 1
private const val TEXT_OVERFLOW_ELLIPSIS = 2

/**
 * Whether this text never wraps: its resolved `white-space` (own or inherited, e.g. from a button,
 * whose label the web's stylesheet keeps on one line) is `nowrap` or `pre`, and it is not truncated
 * (`text-overflow: ellipsis` or `truncation`).
 */
internal fun UpbNode.isNoWrapText(vp: Long): Boolean =
  isValid &&
    layoutStyleTextStyleWhiteSpace(vp).let { it == WHITE_SPACE_NOWRAP || it == WHITE_SPACE_PRE } &&
    layoutStyleTextStyleTextOverflow(vp) != TEXT_OVERFLOW_ELLIPSIS &&
    layoutStyleTextStyleTruncation(vp) == 0

private const val WHITE_SPACE_NOWRAP = 2
private const val WHITE_SPACE_PRE = 3

/**
 * Lays a text that does not wrap out on one line at its own width: measured without a width bound,
 * reported within its constraints (overflowing them, as CSS `overflow: visible` text does), and
 * with a min-content width equal to its max-content width, so a flex row never shrinks it.
 */
internal object NoWrapTextElement : ModifierNodeElement<NoWrapTextNode>() {
  override fun create() = NoWrapTextNode()

  override fun update(node: NoWrapTextNode) {}

  override fun hashCode(): Int = javaClass.hashCode()

  override fun equals(other: Any?): Boolean = other === this
}

internal class NoWrapTextNode : Modifier.Node(), LayoutModifierNode {
  override fun MeasureScope.measure(
    measurable: Measurable,
    constraints: Constraints,
  ): MeasureResult {
    // The minimum stays: a stretched text keeps its box's width, so its alignment still applies.
    val placeable = measurable.measure(constraints.copy(maxWidth = Constraints.Infinity))
    val width = constraints.constrainWidth(placeable.width)
    val height = constraints.constrainHeight(placeable.height)
    return layout(width, height) { placeable.placeRelative(0, 0) }
  }

  override fun IntrinsicMeasureScope.minIntrinsicWidth(
    measurable: IntrinsicMeasurable,
    height: Int,
  ): Int = measurable.maxIntrinsicWidth(height)

  override fun IntrinsicMeasureScope.maxIntrinsicWidth(
    measurable: IntrinsicMeasurable,
    height: Int,
  ): Int = measurable.maxIntrinsicWidth(height)

  override fun IntrinsicMeasureScope.minIntrinsicHeight(
    measurable: IntrinsicMeasurable,
    width: Int,
  ): Int = measurable.minIntrinsicHeight(Constraints.Infinity)

  override fun IntrinsicMeasureScope.maxIntrinsicHeight(
    measurable: IntrinsicMeasurable,
    width: Int,
  ): Int = measurable.maxIntrinsicHeight(Constraints.Infinity)
}

private class ScalarTextStyleEntry(
  val lo: Long,
  val hi: Long,
  val style: androidx.compose.ui.text.TextStyle,
)

private class ResolvedTextStyleEntry(
  val colorBits: ULong,
  val fontSize: androidx.compose.ui.unit.TextUnit,
  val fontWeight: FontWeight,
  val fontStyle: androidx.compose.ui.text.font.FontStyle,
  val fontFamily: androidx.compose.ui.text.font.FontFamily?,
  val letterSpacing: androidx.compose.ui.unit.TextUnit,
  val textDecoration: androidx.compose.ui.text.style.TextDecoration,
  val textAlign: TextAlign,
  val lineHeight: androidx.compose.ui.unit.TextUnit,
  val nativeParity: Boolean,
  val style: androidx.compose.ui.text.TextStyle,
)

private const val TEXT_STYLE_CACHE_MASK = 255
private val scalarTextStyleCache = arrayOfNulls<ScalarTextStyleEntry>(256)
private val resolvedTextStyleCache = arrayOfNulls<ResolvedTextStyleEntry>(256)

/** Drops the cached text styles: their default families resolved against other bundled fonts. */
internal fun clearTextStyleCaches() {
  scalarTextStyleCache.fill(null)
  resolvedTextStyleCache.fill(null)
}

private val AndroidNativePlatformTextStyle =
  androidx.compose.ui.text.PlatformTextStyle(includeFontPadding = true)

internal fun resolveScalarInteractionColor(
  node: UpbNode,
  vp: Long,
  typoHi: Long,
  interactionText: InteractionTextColor?,
): Color? {
  if (interactionText == null) return null
  val nodeId = node.id(vp)
  if (interactionText.ownerId == nodeId) return interactionText.color
  val colorKind = ((typoHi ushr TYPO_HI_COLOR_KIND_SHIFT) and TYPO_HI_COLOR_KIND_MASK).toInt()
  if (colorKind == 0 || node.takesTextColorFrom(interactionText.ownerId, vp)) {
    return interactionText.color
  }
  return null
}

internal fun isPureScalarTypo(typoHi: Long, renderFlags: Long): Boolean {
  if (
    (typoHi and
      (TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING or
        TYPO_FLAG_HAS_CLASS_EXPR or
        (2L shl TYPO_HI_COLOR_KIND_SHIFT))) != 0L
  ) {
    return false
  }
  val fsKind = ((typoHi ushr TYPO_HI_FONT_SIZE_KIND_SHIFT) and TYPO_HI_FONT_SIZE_KIND_MASK).toInt()
  val lhKind =
    ((typoHi ushr TYPO_HI_LINE_HEIGHT_KIND_SHIFT) and TYPO_HI_LINE_HEIGHT_KIND_MASK).toInt()
  if (fsKind == 3 || lhKind == 3) return false
  val fw = ((typoHi ushr TYPO_HI_FONT_WEIGHT_SHIFT) and TYPO_HI_FONT_WEIGHT_MASK).toInt()
  if (
    fw == 0 &&
      (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L &&
      (renderFlags and RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0L
  ) {
    return false
  }
  return true
}

internal fun fontWeightFromTypoCode(fw: Int): FontWeight =
  when (fw) {
    0,
    400 -> FontWeight.Normal
    300 -> FontWeight.Light
    500 -> FontWeight.Medium
    600 -> FontWeight.SemiBold
    700 -> FontWeight.Bold
    else -> FontWeight(fw)
  }

/**
 * The family of typography code [code]; the default families are the app's bundled ones, if any.
 */
internal fun fontFamilyFromTypoCode(code: Int): androidx.compose.ui.text.font.FontFamily? =
  when (code) {
    1 -> Fonts.defaultFamilyFor(androidx.compose.ui.text.font.FontFamily.Default)
    2 -> androidx.compose.ui.text.font.FontFamily.Serif
    3 -> Fonts.defaultFamilyFor(androidx.compose.ui.text.font.FontFamily.Monospace)
    4 -> androidx.compose.ui.text.font.FontFamily.Cursive
    // A named family read without its node: the face it falls back to.
    TYPO_FONT_FAMILY_NAMED ->
      Fonts.defaultFamilyFor(androidx.compose.ui.text.font.FontFamily.Default)
    // Unset: the app's default family where it bundles one (these styles are not merged with an
    // ambient one), else the platform default.
    else -> Fonts.defaultFamilyFor(null)
  }

internal fun textDecorationFromTypoCode(code: Int): androidx.compose.ui.text.style.TextDecoration =
  when (code) {
    1 -> androidx.compose.ui.text.style.TextDecoration.Underline
    2 -> androidx.compose.ui.text.style.TextDecoration.LineThrough
    3 ->
      androidx.compose.ui.text.style.TextDecoration.combine(
        listOf(
          androidx.compose.ui.text.style.TextDecoration.Underline,
          androidx.compose.ui.text.style.TextDecoration.LineThrough,
        )
      )
    else -> androidx.compose.ui.text.style.TextDecoration.None
  }

internal fun textAlignFromTypoCode(code: Int): TextAlign =
  when (code) {
    2 -> TextAlign.End
    3 -> TextAlign.Left
    4 -> TextAlign.Right
    5 -> TextAlign.Center
    6 -> TextAlign.Justify
    else -> TextAlign.Start
  }

internal fun lookupOrCreateScalarTextStyle(
  typoLo: Long,
  typoHi: Long,
): androidx.compose.ui.text.TextStyle {
  val nativeParity = PerfFlags.androidNativeTextParity
  val styleHi = (typoHi and ((1L shl 58) - 1L)) or (if (nativeParity) (1L shl 62) else 0L)
  val hash = ((typoLo xor (typoLo ushr 32)) xor (styleHi * -0x61c8864680b583ebL)).toInt()
  val idx = (hash xor (hash ushr 16)) and TEXT_STYLE_CACHE_MASK
  val colorKind = ((styleHi ushr TYPO_HI_COLOR_KIND_SHIFT) and TYPO_HI_COLOR_KIND_MASK).toInt()
  val color = if (colorKind == 1) Color((typoLo ushr 32).toInt()) else DefaultTextColor.color
  val existing = scalarTextStyleCache[idx]
  if (
    existing != null &&
      existing.lo == typoLo &&
      existing.hi == styleHi &&
      existing.style.color == color
  ) {
    return existing.style
  }
  val fsKind = ((styleHi ushr TYPO_HI_FONT_SIZE_KIND_SHIFT) and TYPO_HI_FONT_SIZE_KIND_MASK).toInt()
  val fsBits = typoLo.toInt()
  val fontSize =
    when (fsKind) {
      1 -> Float.fromBits(fsBits).sp
      // An `em` size against the 14sp default, as FastText does (`fast_text_font_size_sp`): this
      // style is not merged with an ambient one, and a bare `em` would resolve against the
      // platform `Paint`'s 12px default.
      2 -> (Float.fromBits(fsBits) * DEFAULT_TEXT_SIZE_SP).sp
      else -> androidx.compose.ui.unit.TextUnit.Unspecified
    }
  val fw = ((styleHi ushr TYPO_HI_FONT_WEIGHT_SHIFT) and TYPO_HI_FONT_WEIGHT_MASK).toInt()
  val fontWeight = fontWeightFromTypoCode(fw)
  val fs = ((styleHi ushr TYPO_HI_FONT_STYLE_SHIFT) and TYPO_HI_FONT_STYLE_MASK).toInt()
  val fontStyle =
    if (fs == 2) {
      androidx.compose.ui.text.font.FontStyle.Italic
    } else {
      androidx.compose.ui.text.font.FontStyle.Normal
    }
  val ff = ((styleHi ushr TYPO_HI_FONT_FAMILY_SHIFT) and TYPO_HI_FONT_FAMILY_MASK).toInt()
  val fontFamily = fontFamilyFromTypoCode(ff)
  val td = ((styleHi ushr TYPO_HI_TEXT_DECORATION_SHIFT) and TYPO_HI_TEXT_DECORATION_MASK).toInt()
  val textDecoration = textDecorationFromTypoCode(td)
  val ta = ((styleHi ushr TYPO_HI_TEXT_ALIGN_SHIFT) and TYPO_HI_TEXT_ALIGN_MASK).toInt()
  val textAlign = textAlignFromTypoCode(ta)
  val lhKind =
    ((styleHi ushr TYPO_HI_LINE_HEIGHT_KIND_SHIFT) and TYPO_HI_LINE_HEIGHT_KIND_MASK).toInt()
  val lhBits = styleHi.toInt()
  val lineHeight =
    resolveCssLineHeight(
      fontSize,
      when (lhKind) {
        1 -> Float.fromBits(lhBits).sp
        2 -> Float.fromBits(lhBits).em
        else -> if (nativeParity) androidx.compose.ui.unit.TextUnit.Unspecified else 1.4f.em
      },
    )
  val created =
    androidx.compose.ui.text.TextStyle(
      color = color,
      fontSize = fontSize,
      fontWeight = fontWeight,
      fontStyle = fontStyle,
      fontFamily = fontFamily,
      letterSpacing = androidx.compose.ui.unit.TextUnit.Unspecified,
      textDecoration = textDecoration,
      textAlign = textAlign,
      lineHeight = lineHeight,
      platformStyle = if (nativeParity) AndroidNativePlatformTextStyle else null,
      lineHeightStyle = cssShortLineHeightStyle(fontSize, lineHeight, fontFamily, fontWeight),
      lineBreak =
        if (nativeParity) androidx.compose.ui.text.style.LineBreak.Unspecified else CssLineBreak,
      textMotion = if (nativeParity) null else CssTextMotion,
    )
  scalarTextStyleCache[idx] = ScalarTextStyleEntry(typoLo, styleHi, created)
  return created
}

internal fun lookupOrCreateResolvedTextStyle(
  color: Color,
  fontSize: androidx.compose.ui.unit.TextUnit,
  fontWeight: FontWeight,
  fontStyle: androidx.compose.ui.text.font.FontStyle,
  fontFamily: androidx.compose.ui.text.font.FontFamily?,
  letterSpacing: androidx.compose.ui.unit.TextUnit,
  textDecoration: androidx.compose.ui.text.style.TextDecoration,
  textAlign: TextAlign,
  lineHeight: androidx.compose.ui.unit.TextUnit,
): androidx.compose.ui.text.TextStyle {
  val nativeParity = PerfFlags.androidNativeTextParity
  val colorBits = color.value
  var h = (colorBits xor (colorBits shr 32)).toInt()
  h = h * 31 + fontSize.hashCode()
  h = h * 31 + fontWeight.weight
  h = h * 31 + fontStyle.hashCode()
  h = h * 31 + (fontFamily?.hashCode() ?: 0)
  h = h * 31 + letterSpacing.hashCode()
  h = h * 31 + textDecoration.hashCode()
  h = h * 31 + textAlign.hashCode()
  h = h * 31 + lineHeight.hashCode()
  h = h * 31 + (if (nativeParity) 1 else 0)
  val idx = (h xor (h ushr 16)) and TEXT_STYLE_CACHE_MASK
  val existing = resolvedTextStyleCache[idx]
  if (
    existing != null &&
      existing.colorBits == colorBits &&
      existing.fontSize == fontSize &&
      existing.fontWeight == fontWeight &&
      existing.fontStyle == fontStyle &&
      existing.fontFamily == fontFamily &&
      existing.letterSpacing == letterSpacing &&
      existing.textDecoration == textDecoration &&
      existing.textAlign == textAlign &&
      existing.lineHeight == lineHeight &&
      existing.nativeParity == nativeParity
  ) {
    return existing.style
  }
  val created =
    androidx.compose.ui.text.TextStyle(
      color = color,
      fontSize = fontSize,
      fontWeight = fontWeight,
      fontStyle = fontStyle,
      fontFamily = Fonts.defaultFamilyFor(fontFamily),
      letterSpacing = letterSpacing,
      textDecoration = textDecoration,
      textAlign = textAlign,
      lineHeight = lineHeight,
      platformStyle = if (nativeParity) AndroidNativePlatformTextStyle else null,
      lineHeightStyle = cssShortLineHeightStyle(fontSize, lineHeight, fontFamily, fontWeight),
      lineBreak =
        if (nativeParity) androidx.compose.ui.text.style.LineBreak.Unspecified else CssLineBreak,
      textMotion = if (nativeParity) null else CssTextMotion,
    )
  resolvedTextStyleCache[idx] =
    ResolvedTextStyleEntry(
      colorBits = colorBits,
      fontSize = fontSize,
      fontWeight = fontWeight,
      fontStyle = fontStyle,
      fontFamily = fontFamily,
      letterSpacing = letterSpacing,
      textDecoration = textDecoration,
      textAlign = textAlign,
      lineHeight = lineHeight,
      nativeParity = nativeParity,
      style = created,
    )
  return created
}
