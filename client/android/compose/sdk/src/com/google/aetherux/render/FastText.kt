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

import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.text.TextRunShaper
import android.os.Build
import android.text.Layout as AndroidLayout
import android.text.SpannableString
import android.text.Spanned
import android.text.StaticLayout
import android.text.TextDirectionHeuristics
import android.text.TextPaint
import android.text.TextUtils
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.SubscriptSpan
import android.text.style.SuperscriptSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.SuspendingPointerInputModifierNode
import androidx.compose.ui.layout.AlignmentLine
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.IntrinsicMeasurable
import androidx.compose.ui.layout.IntrinsicMeasureScope
import androidx.compose.ui.layout.LastBaseline
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasurePolicy
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.DelegatingNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.SemanticsModifierNode
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.node.invalidateMeasurement
import androidx.compose.ui.node.invalidateSemantics
import androidx.compose.ui.node.requireDensity
import androidx.compose.ui.node.requireLayoutDirection
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.platform.LocalFontFamilyResolver
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.getTextLayoutResult
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans
import java.io.File

internal fun isDefaultAmbientTextStyle(
  baseStyle: androidx.compose.ui.text.TextStyle,
  contentColor: Color,
): Boolean {
  if (contentColor != Color.Black && contentColor != Color.Unspecified) return false
  if (baseStyle === androidx.compose.ui.text.TextStyle.Default) return true
  return baseStyle.color == Color.Unspecified &&
    baseStyle.fontSize == TextUnit.Unspecified &&
    baseStyle.fontWeight == null &&
    baseStyle.fontStyle == null &&
    (baseStyle.fontFamily == null || baseStyle.fontFamily == Fonts.snapshot.defaultSansFamily) &&
    baseStyle.letterSpacing == TextUnit.Unspecified &&
    (baseStyle.textDecoration == null || baseStyle.textDecoration == TextDecoration.None)
}

internal const val DEFAULT_PLAIN_STATIC_TYPO_LO: Long = 0L
internal const val DEFAULT_PLAIN_STATIC_TYPO_HI: Long = 0L

private const val INTS_PER_POSITIONED_RUN = 10
private const val DECORATION_UNDERLINE = 1 shl 0
private const val DECORATION_STRIKETHROUGH = 1 shl 1
private const val DECORATION_CODE_PILL = 1 shl 2
private const val DECORATION_MARK_PILL = 1 shl 3
// Line style (bits 4-6), fake bold (bit 7), and background radius in quarter px (bits 16-30);
// fast_text.rs.
private const val DECORATION_STYLE_SHIFT = 4
private const val DECORATION_STYLE_MASK = 0x7
internal const val DECORATION_FAKE_BOLD = 1 shl 7
private const val DECORATION_RADIUS_SHIFT = 16
private const val DECORATION_RADIUS_MASK = 0x7FFF
private const val UNBOUNDED_WIDTH_PX = 1_000_000

private const val PLAIN_ANNOTATED_CACHE_MASK = 1023
private const val FALLBACK_LAYOUT_CACHE_MASK = 255

/** `fast_text::GlyphAdvanceMode` values for [UpbTreeBridge.nativeSetFastTextGlyphAdvanceMode]. */
private const val GLYPH_ADVANCE_ROUNDED = 0
private const val GLYPH_ADVANCE_GRID_FIT = 1
private const val GLYPH_ADVANCE_LINEAR = 2

private class PlainAnnotatedCacheEntry(
  val rawLabel: String,
  val textTransformCode: Int,
  val annotated: AnnotatedString,
)

private val plainAnnotatedCache =
  arrayOfNulls<PlainAnnotatedCacheEntry>(PLAIN_ANNOTATED_CACHE_MASK + 1)

private class FallbackStaticLayoutEntry(
  val rawLabel: String,
  val spansHash: Int,
  val typoLo: Long,
  val typoHi: Long,
  val maxLines: Int,
  val letterSpacingBits: Int,
  val minWidthPx: Int,
  val maxWidthPx: Int,
  val densityBits: Int,
  val fontScaleBits: Int,
  val isRtl: Boolean,
  val staticLayout: StaticLayout,
  val packedMeasure: Long,
)

private val fallbackLayoutCache =
  arrayOfNulls<FallbackStaticLayoutEntry>(FALLBACK_LAYOUT_CACHE_MASK + 1)

/**
 * Discovers the system `.ttf`/`.ttc` font files via Android's [TextRunShaper] (API 31+) and
 * registers them with the native Rust `rustybuzz` shaper (`core/src/fast_text.rs`), retaining the
 * matching [android.graphics.fonts.Font] instances by `font_id` for direct `Canvas.drawGlyphs`
 * rendering.
 */
internal object FastTextFontRegistry {
  @Volatile private var initialized = false
  @Volatile private var fontsById = arrayOfNulls<Font>(32)
  /** Face ids [getFont] asked FastText about and could not build a [Font] for. */
  private val unresolvedFontIds = HashSet<Int>()

  /** Whether the native FastText font registry has completed one-time initialization. */
  val isInitialized: Boolean
    get() = initialized

  /** The [PerfFlags.fastTextFontFallback] value FastText was last told (its default: on). */
  @Volatile private var pushedFontFallback = true
  /** The default [java.util.Locale] FastText was last told the locale list under. */
  @Volatile private var pushedLocale: java.util.Locale? = null

  /**
   * The platform [Font] to draw face [fontId]'s glyphs with: the one registered at startup or, for
   * a primary style or fallback face FastText resolved lazily on demand, one built from the same
   * file, face index, and variation coordinates so `drawGlyphs` draws the glyph ids FastText
   * shaped.
   */
  fun getFont(fontId: Int): Font? {
    val arr = fontsById
    if (fontId in 0 until arr.size) {
      arr[fontId]?.let {
        return it
      }
    }
    return if (fontId >= 0) resolveFallbackFont(fontId) else null
  }

  /**
   * Pre-resolves the platform [Font] for every glyph run in [runs] (`[0, runsSize)` in strides of
   * [INTS_PER_POSITIONED_RUN]) so subsequent UI-thread `onDraw` calls hit the lock-free [fontsById]
   * array without opening font files on the UI thread.
   */
  fun prewarmSceneFonts(runs: IntArray, runsSize: Int) {
    var off = 0
    while (off + INTS_PER_POSITIONED_RUN <= runsSize) {
      val fontId = runs[off]
      if (fontId >= 0) {
        getFont(fontId)
      }
      off += INTS_PER_POSITIONED_RUN
    }
  }

  private fun resolveFallbackFont(fontId: Int): Font? {
    if (Build.VERSION.SDK_INT < 29) return null
    synchronized(this) {
      val arr = fontsById
      if (fontId < arr.size) {
        arr[fontId]?.let {
          return it
        }
      }
      if (fontId in unresolvedFontIds) return null
      val font = runCatching { buildFallbackFont(fontId) }.getOrNull()
      if (font != null) recordFont(fontId, font) else unresolvedFontIds.add(fontId)
      return font
    }
  }

  private fun buildFallbackFont(fontId: Int): Font? {
    if (Build.VERSION.SDK_INT < 29) return null
    val info = UpbTreeBridge.nativeFastTextFontFile(fontId) ?: return null
    val parts = info.split('\t', limit = 4)
    if (parts.size != 4) return null
    val ttcIndex = parts[0].toIntOrNull() ?: return null
    val weight = parts[1].toIntOrNull() ?: return null
    val italic = parts[2] == "1"
    // The coordinates FastText shaped with; axes the face does not have are ignored.
    return Font.Builder(File(parts[3]))
      .setTtcIndex(ttcIndex)
      .setWeight(weight)
      .setSlant(
        if (italic) android.graphics.fonts.FontStyle.FONT_SLANT_ITALIC
        else android.graphics.fonts.FontStyle.FONT_SLANT_UPRIGHT
      )
      .setFontVariationSettings("'wght' $weight, 'ital' ${if (italic) 1 else 0}")
      .build()
  }

  fun ensureInitialized() {
    if (initialized) {
      if (pushedNativeTextParity != PerfFlags.androidNativeTextParity) {
        syncGlyphAdvanceMode()
      }
      syncFontFallback()
      return
    }
    synchronized(this) {
      if (!initialized) {
        if (Build.VERSION.SDK_INT >= 31) {
          initApi31()
        }
        syncGlyphAdvanceMode()
        initialized = true
      }
    }
    syncFontFallback()
  }

  @Volatile private var pushedNativeTextParity: Boolean? = null

  /**
   * Tells FastText how to advance glyphs, for its widths to match Compose text's.
   *
   * Compose text lays out as CSS does (`CssTextMotion`): fractional, unhinted advances, so FastText
   * uses linear advances too. With [PerfFlags.androidNativeTextParity] Compose text keeps the
   * platform's default paint, and FastText follows the platform: whole pixels on devices, where
   * Skia measures with FreeType hinted metrics (grid-fitted advances), fractional where the
   * platform uses linear metrics (the x86 emulators). Probed with a default `Paint`, as the
   * platform text stack measures with, at a fractional size.
   */
  private fun syncGlyphAdvanceMode() {
    val nativeParity = PerfFlags.androidNativeTextParity
    pushedNativeTextParity = nativeParity
    if (!nativeParity) {
      runCatching { UpbTreeBridge.nativeSetFastTextGlyphAdvanceMode(GLYPH_ADVANCE_LINEAR) }
      return
    }
    val mode =
      runCatching {
          val paint = Paint(Paint.ANTI_ALIAS_FLAG)
          paint.textSize = 28.5f
          // One character at a time: kerning would make whole-pixel advances fractional.
          val hinted =
            "aemoWi0"
              .all { c ->
                val w = paint.measureText(c.toString())
                w == Math.round(w).toFloat()
              }
          if (hinted) GLYPH_ADVANCE_GRID_FIT else GLYPH_ADVANCE_LINEAR
        }
        .getOrDefault(GLYPH_ADVANCE_ROUNDED)
    runCatching { UpbTreeBridge.nativeSetFastTextGlyphAdvanceMode(mode) }
  }

  /**
   * Tells FastText [PerfFlags.fastTextFontFallback] and, while it is on, the default locale list
   * (fallback faces follow it, e.g. the CJK face), when either changed since last told.
   */
  private fun syncFontFallback() {
    val enabled = PerfFlags.fastTextFontFallback
    val locale = if (enabled) java.util.Locale.getDefault() else pushedLocale
    if (enabled == pushedFontFallback && locale === pushedLocale) return
    synchronized(this) {
      if (enabled == pushedFontFallback && locale === pushedLocale) return
      val tags =
        if (enabled && Build.VERSION.SDK_INT >= 24)
          android.os.LocaleList.getDefault().toLanguageTags()
        else ""
      runCatching { UpbTreeBridge.nativeSetFastTextFontFallback(enabled, tags) }
      pushedFontFallback = enabled
      pushedLocale = locale
    }
  }

  private fun recordFont(fontId: Int, font: Font?) {
    if (fontId < 0) return
    synchronized(this) {
      var arr = fontsById
      if (fontId >= arr.size) {
        arr = arr.copyOf((fontId + 16).coerceAtLeast(arr.size * 2))
      }
      if (font != null) {
        arr[fontId] = font
      }
      fontsById = arr
    }
  }

  private fun initApi31() {
    if (Build.VERSION.SDK_INT < 31) return
    var registered = 0
    val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    paint.textSize = 42f

    fun probeTypeface(
      base: Typeface,
      familyCode: Int,
      weight: Int,
      italic: Boolean,
      sample: String,
      isFallback: Boolean,
    ) {
      runCatching {
        val tf = Typeface.create(base, weight, italic)
        paint.typeface = tf
        val glyphs =
          TextRunShaper.shapeTextRun(
            sample,
            0,
            sample.length,
            0,
            sample.length,
            0f,
            0f,
            false,
            paint,
          )
        var lastPath: String? = null
        var lastIndex = -1
        for (i in 0 until glyphs.glyphCount()) {
          val font = glyphs.getFont(i)
          val file = font.file ?: continue
          val path = file.absolutePath
          val ttc = font.ttcIndex
          if (path == lastPath && ttc == lastIndex) continue
          lastPath = path
          lastIndex = ttc
          val id =
            UpbTreeBridge.nativeRegisterFastTextFont(
              path = path,
              ttcIndex = ttc,
              familyCode = familyCode,
              weight = weight,
              italic = italic,
              isFallback = isFallback,
            )
          if (id >= 0) {
            recordFont(id, buildFallbackFont(id) ?: font)
            registered++
          }
          if (!isFallback) break
        }
      }
    }

    // Only probe and register the default sans-serif 400 upright face on cold start; additional
    // weights, italics, families (serif, monospace, cursive), and symbol/script fallback faces are
    // resolved and loaded lazily on first use in FastText.
    probeTypeface(Typeface.SANS_SERIF, 1, 400, false, "Aa", false)

    if (registered == 0) {
      val fallbackPaths =
        arrayOf(
          "/system/fonts/Roboto-Regular.ttf",
          "/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF/Roboto-Regular.ttf",
          "/usr/share/fonts/truetype/roboto/Roboto-Regular.ttf",
          "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        )
      for (path in fallbackPaths) {
        val f = File(path)
        if (!f.exists()) continue
        val id = UpbTreeBridge.nativeRegisterFastTextFont(path, 0, 1, 400, false, false)
        if (id >= 0) {
          val platformFont =
            buildFallbackFont(id)
              ?: runCatching {
                  Font.Builder(f)
                    .setWeight(400)
                    .setSlant(android.graphics.fonts.FontStyle.FONT_SLANT_UPRIGHT)
                    .build()
                }
                .getOrNull()
          recordFont(id, platformFont)
        }
        break
      }
    }
  }
}

/**
 * Forces every line to [lineHeightPx], distributing the difference by the line's ascent ratio as
 * the FastText shaper does (`apply_compose_line_height` in `fast_text_shaper.rs`), so the platform
 * fallback lays out a short `line-height` exactly as FastText and CSS do.
 */
private class CssLineHeightSpan(private val lineHeightPx: Int) : android.text.style.LineHeightSpan {
  override fun chooseHeight(
    text: CharSequence,
    start: Int,
    end: Int,
    spanstartv: Int,
    lineHeight: Int,
    fm: Paint.FontMetricsInt,
  ) {
    val current = fm.descent - fm.ascent
    if (current <= 0) return
    val diff = lineHeightPx - current
    val ascentRatio = kotlin.math.abs(fm.ascent).toFloat() / current
    val descentDiff =
      if (diff <= 0) kotlin.math.ceil(diff * ascentRatio).toInt()
      else kotlin.math.ceil(diff * (1f - ascentRatio)).toInt()
    fm.descent += descentDiff
    fm.ascent = fm.descent - lineHeightPx
    fm.top = fm.ascent
    fm.bottom = fm.descent
  }
}

/** Diagnostics for tests: counts kept by the FastText text path. */
internal object FastTextDiagnostics {
  /**
   * FastText measurements that fell back to the platform text stack (`StaticLayout`). Not
   * synchronized: read on the main thread after a frame, as the device parity test does.
   */
  @JvmField @Volatile var platformFallbacks: Int = 0
}

internal fun packResolvedTypoLo(color: Color, fontSize: TextUnit): Long {
  val colorArgb =
    if (color != Color.Unspecified) color.toArgb().toLong() and 0xFFFF_FFFFL else 0xFF00_0000L
  val fsBits =
    if (fontSize.isSp || fontSize.isEm) fontSize.value.toRawBits().toLong() and 0xFFFF_FFFFL else 0L
  return (colorArgb shl 32) or fsBits
}

internal fun packResolvedTypoHi(
  fontSize: TextUnit,
  fontWeight: FontWeight,
  fontStyle: FontStyle,
  fontFamily: FontFamily?,
  textDecoration: TextDecoration,
  textAlign: TextAlign,
  lineHeight: TextUnit,
  textTransformCode: Int,
  hasSpansOrCoalesced: Boolean,
): Long {
  val lhKind =
    when {
      lineHeight.isSp -> 1L
      lineHeight.isEm -> 2L
      else -> 0L
    }
  val lhBits = if (lhKind != 0L) lineHeight.value.toRawBits().toLong() and 0xFFFF_FFFFL else 0L
  val fsKind =
    when {
      fontSize.isSp -> 1L
      fontSize.isEm -> 2L
      else -> 0L
    }
  val fw = fontWeight.weight.coerceIn(100, 900).toLong()
  val fsCode = if (fontStyle == FontStyle.Italic) 2L else 1L
  val ffCode =
    when (fontFamily) {
      FontFamily.Serif -> 2L
      FontFamily.Monospace -> 3L
      FontFamily.Cursive -> 4L
      else -> 1L
    }
  val tdCode =
    when {
      textDecoration.contains(TextDecoration.Underline) &&
        textDecoration.contains(TextDecoration.LineThrough) -> 3L
      textDecoration.contains(TextDecoration.Underline) -> 1L
      textDecoration.contains(TextDecoration.LineThrough) -> 2L
      else -> 0L
    }
  val taCode =
    when (textAlign) {
      TextAlign.End -> 2L
      TextAlign.Left -> 3L
      TextAlign.Right -> 4L
      TextAlign.Center -> 5L
      TextAlign.Justify -> 6L
      else -> 1L
    }
  var hi =
    lhBits or
      ((fw and TYPO_HI_FONT_WEIGHT_MASK) shl TYPO_HI_FONT_WEIGHT_SHIFT) or
      ((fsKind and TYPO_HI_FONT_SIZE_KIND_MASK) shl TYPO_HI_FONT_SIZE_KIND_SHIFT) or
      ((lhKind and TYPO_HI_LINE_HEIGHT_KIND_MASK) shl TYPO_HI_LINE_HEIGHT_KIND_SHIFT) or
      (1L shl TYPO_HI_COLOR_KIND_SHIFT) or
      ((fsCode and TYPO_HI_FONT_STYLE_MASK) shl TYPO_HI_FONT_STYLE_SHIFT) or
      ((ffCode and TYPO_HI_FONT_FAMILY_MASK) shl TYPO_HI_FONT_FAMILY_SHIFT) or
      ((tdCode and TYPO_HI_TEXT_DECORATION_MASK) shl TYPO_HI_TEXT_DECORATION_SHIFT) or
      ((taCode and TYPO_HI_TEXT_ALIGN_MASK) shl TYPO_HI_TEXT_ALIGN_SHIFT) or
      ((textTransformCode.toLong() and TYPO_HI_TEXT_TRANSFORM_MASK) shl
        TYPO_HI_TEXT_TRANSFORM_SHIFT)
  if (hasSpansOrCoalesced) {
    hi = hi or TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT
  }
  return hi
}

internal const val TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY: Long = 1L shl 62

private val FastTextEmptyMeasurePolicy = MeasurePolicy { _, constraints ->
  layout(constraints.minWidth, constraints.minHeight) {}
}

/**
 * Emits a leaf [Layout] backed by [FastTextElement] without reading the text string or building an
 * [AnnotatedString] during Compose composition.
 */
@Composable
internal inline fun RenderFastTextNode(
  node: UpbNode,
  vp: Long,
  modifier: Modifier,
  typoLo: Long,
  typoHi: Long,
  maxLines: Int = Int.MAX_VALUE,
  letterSpacingSp: Float = Float.NaN,
  mayBeInvalidated: Boolean = true,
  noinline runDispatch: ((Int, Array<String>) -> Boolean)? = null,
) {
  FastTextFontRegistry.ensureInitialized()
  val revision =
    if (mayBeInvalidated) {
      UpbTreeBridge.nativeTreeRevision(vp)
    } else {
      LocalViewportState.current.paintEpoch.toLong()
    }
  val effectiveTypoHi =
    if (PerfFlags.androidNativeTextParity) {
      typoHi or TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY
    } else {
      typoHi and TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY.inv()
    }
  // Text no style colors ("color kind" 0) is painted black by the native shaper and the layout
  // caches. Outside the light scheme, bake the scheme's default text color in as an explicit
  // color, so it paints correctly and caches key on it.
  val defaultsToSchemeColor =
    ((effectiveTypoHi ushr TYPO_HI_COLOR_KIND_SHIFT) and TYPO_HI_COLOR_KIND_MASK) == 0L &&
      !DefaultTextColor.isBlack
  val paintTypoLo =
    if (defaultsToSchemeColor) {
      (typoLo and 0xFFFF_FFFFL) or ((DefaultTextColor.argb().toLong() and 0xFFFF_FFFFL) shl 32)
    } else {
      typoLo
    }
  val paintTypoHi =
    if (defaultsToSchemeColor) {
      (effectiveTypoHi and (TYPO_HI_COLOR_KIND_MASK shl TYPO_HI_COLOR_KIND_SHIFT).inv()) or
        (1L shl TYPO_HI_COLOR_KIND_SHIFT)
    } else {
      effectiveTypoHi
    }
  Layout(
    modifier =
      modifier.then(
        FastTextElement(
          vp = vp,
          handle = node.handle,
          revision = revision,
          typoLo = paintTypoLo,
          typoHi = paintTypoHi,
          maxLines = maxLines,
          letterSpacingSp = letterSpacingSp,
          runDispatch = runDispatch,
        )
      ),
    measurePolicy = FastTextEmptyMeasurePolicy,
  )
}

internal class FastTextElement(
  val vp: Long,
  val handle: Long,
  val revision: Long,
  val typoLo: Long,
  val typoHi: Long,
  val maxLines: Int,
  val letterSpacingSp: Float,
  // Runs the node's run actions; null when it has none. Compared by presence only: a new lambda
  // each composition must not invalidate the measured text.
  val runDispatch: ((Int, Array<String>) -> Boolean)? = null,
) : ModifierNodeElement<FastTextModifierNode>() {
  override fun create(): FastTextModifierNode =
    FastTextModifierNode(
        vp = vp,
        handle = handle,
        revision = revision,
        typoLo = typoLo,
        typoHi = typoHi,
        maxLines = maxLines,
        letterSpacingSp = letterSpacingSp,
      )
      .also { it.setRunDispatch(runDispatch) }

  override fun update(node: FastTextModifierNode) {
    node.setRunDispatch(runDispatch)
    node.update(
      vp = vp,
      handle = handle,
      revision = revision,
      typoLo = typoLo,
      typoHi = typoHi,
      maxLines = maxLines,
      letterSpacingSp = letterSpacingSp,
    )
  }

  override fun InspectorInfo.inspectableProperties() {
    name = "fastText"
    properties["handle"] = handle
  }

  override fun equals(other: Any?): Boolean {
    if (this === other) return true
    if (other !is FastTextElement) return false
    return vp == other.vp &&
      handle == other.handle &&
      revision == other.revision &&
      typoLo == other.typoLo &&
      typoHi == other.typoHi &&
      maxLines == other.maxLines &&
      letterSpacingSp.toRawBits() == other.letterSpacingSp.toRawBits() &&
      (runDispatch == null) == (other.runDispatch == null)
  }

  override fun hashCode(): Int {
    var result = vp.hashCode()
    result = 31 * result + handle.hashCode()
    result = 31 * result + revision.hashCode()
    result = 31 * result + typoLo.hashCode()
    result = 31 * result + typoHi.hashCode()
    result = 31 * result + maxLines
    result = 31 * result + letterSpacingSp.toRawBits()
    result = 31 * result + (if (runDispatch == null) 0 else 1)
    return result
  }
}

private class FastTextDrawBuffers {
  var runs = IntArray(64 * INTS_PER_POSITIONED_RUN)
  var glyphs = IntArray(512)
  var positions = FloatArray(1024)
  val paint = Paint(Paint.ANTI_ALIAS_FLAG)
  val fallbackTextPaint = cssTextPaint()
}

/**
 * A [TextPaint] that positions glyphs at their fractional advances, as CSS, the FastText shaper and
 * Compose text (`CssTextMotion`) do. The default paint hints and rounds each advance to a whole
 * pixel, so the StaticLayout fallback would measure lines wider and wrap where they do not.
 */
internal fun cssTextPaint(): TextPaint =
  TextPaint(Paint.ANTI_ALIAS_FLAG or Paint.LINEAR_TEXT_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
    hinting = Paint.HINTING_OFF
  }

private val tlDrawBuffers = ThreadLocal.withInitial { FastTextDrawBuffers() }

/** Ints per glyph run in [drawFastTextRun]'s `runs` array (FastText's `PositionedRun`). */
internal const val FAST_TEXT_INTS_PER_RUN = INTS_PER_POSITIONED_RUN

/**
 * Draws run [runIndex] of [runs] (FastText's 10-int `PositionedRun` encoding) on [canvas]: the code
 * or mark pill / background, the glyphs (`Canvas.drawGlyphs`, API 31+), then underline and
 * strikethrough. `startGlyph` indexes [glyphs] and, doubled, [positions]. Positions are relative to
 * the canvas origin. [paint] is scratch state; its style, color, text size and stroke width are
 * overwritten.
 *
 * Shared by [FastTextModifierNode] and the flat scene replayer, so both paths draw text alike.
 */
internal fun drawFastTextRun(
  canvas: android.graphics.Canvas,
  runs: IntArray,
  runIndex: Int,
  glyphs: IntArray,
  positions: FloatArray,
  paint: Paint,
) {
  val base = runIndex * INTS_PER_POSITIONED_RUN
  val fontId = runs[base]
  val sizePx = Float.fromBits(runs[base + 1])
  val fgArgb = runs[base + 2]
  val bgArgb = runs[base + 3]
  val decFlags = runs[base + 4]
  val startGlyph = runs[base + 5]
  val glyphCount = runs[base + 6]
  val startX = Float.fromBits(runs[base + 7])
  val endX = Float.fromBits(runs[base + 8])
  val baselineY = Float.fromBits(runs[base + 9])

  if (bgArgb != 0 || (decFlags and (DECORATION_CODE_PILL or DECORATION_MARK_PILL)) != 0) {
    paint.style = Paint.Style.FILL
    paint.color =
      if (bgArgb != 0) bgArgb
      else if ((decFlags and DECORATION_MARK_PILL) != 0) 0x59FFEB3B else 0x1A64748B
    val topY = baselineY - sizePx * 0.92f
    val botY = baselineY + sizePx * 0.26f
    // A styled run's `background_radius` (quarter px), else the default pill.
    val radiusQ = (decFlags ushr DECORATION_RADIUS_SHIFT) and DECORATION_RADIUS_MASK
    val radius = if (radiusQ != 0) radiusQ / 4f else sizePx * 0.25f
    canvas.drawRoundRect(startX, topY, endX, botY, radius, radius, paint)
  }

  if (Build.VERSION.SDK_INT >= 31 && glyphCount > 0) {
    val platformFont = FastTextFontRegistry.getFont(fontId)
    if (platformFont != null) {
      val fakeBold = (decFlags and DECORATION_FAKE_BOLD) != 0
      paint.style = Paint.Style.FILL
      paint.color = fgArgb
      paint.textSize = sizePx
      paint.isFakeBoldText = fakeBold
      // Rasterized as Compose text is (`CssTextMotion`: unhinted, subpixel-positioned), so a
      // glyph drawn here matches the same glyph in the standard tree; with
      // `androidNativeTextParity` both keep the platform's hinted default.
      val cssGlyphs = !PerfFlags.androidNativeTextParity
      paint.isLinearText = cssGlyphs
      paint.isSubpixelText = cssGlyphs
      paint.hinting = if (cssGlyphs) Paint.HINTING_OFF else Paint.HINTING_ON
      canvas.drawGlyphs(
        glyphs,
        startGlyph,
        positions,
        startGlyph * 2,
        glyphCount,
        platformFont,
        paint,
      )
      if (fakeBold) {
        paint.isFakeBoldText = false
      }
    }
  }

  val lineStyle = (decFlags ushr DECORATION_STYLE_SHIFT) and DECORATION_STYLE_MASK
  if ((decFlags and DECORATION_UNDERLINE) != 0) {
    drawFastTextLine(
      canvas,
      paint,
      startX,
      endX,
      baselineY + sizePx * 0.12f,
      sizePx,
      fgArgb,
      lineStyle,
    )
  }
  if ((decFlags and DECORATION_STRIKETHROUGH) != 0) {
    drawFastTextLine(
      canvas,
      paint,
      startX,
      endX,
      baselineY - sizePx * 0.30f,
      sizePx,
      fgArgb,
      lineStyle,
    )
  }
}

/**
 * A FastText underline or strikethrough at [y] in `TextDecorationStyle` [style], shaped like the
 * rich text path's (RichText.kt `drawStyledLine`): round dots, 3:2 dashes, two lines, or a wave.
 */
private fun drawFastTextLine(
  canvas: android.graphics.Canvas,
  paint: Paint,
  left: Float,
  right: Float,
  y: Float,
  sizePx: Float,
  color: Int,
  style: Int,
) {
  val thickness = (sizePx * 0.06f).coerceAtLeast(1f)
  paint.style = Paint.Style.STROKE
  paint.color = color
  paint.strokeWidth = thickness
  when (style) {
    FAST_TEXT_LINE_DOTTED,
    FAST_TEXT_LINE_DASHED -> {
      val dotted = style == FAST_TEXT_LINE_DOTTED
      paint.strokeCap = if (dotted) Paint.Cap.ROUND else Paint.Cap.BUTT
      paint.pathEffect =
        android.graphics.DashPathEffect(
          if (dotted) floatArrayOf(0.01f, thickness * 2f)
          else floatArrayOf(thickness * 3f, thickness * 2f),
          0f,
        )
      canvas.drawLine(left, y, right, y, paint)
      paint.pathEffect = null
      paint.strokeCap = Paint.Cap.BUTT
    }
    FAST_TEXT_LINE_DOUBLE -> {
      canvas.drawLine(left, y - thickness, right, y - thickness, paint)
      canvas.drawLine(left, y + thickness, right, y + thickness, paint)
    }
    FAST_TEXT_LINE_WAVY -> {
      val amp = thickness * 1.5f
      val half = thickness * 3f
      val path = android.graphics.Path()
      path.moveTo(left, y)
      var x = left
      var up = true
      while (x < right) {
        val nx = minOf(x + half, right)
        path.quadTo((x + nx) / 2f, if (up) y - amp else y + amp, nx, y)
        x = nx
        up = !up
      }
      canvas.drawPath(path, paint)
    }
    // Solid and unset.
    else -> canvas.drawLine(left, y, right, y, paint)
  }
}

// `TextDecorationStyle` values in the decoration word (fast_text.rs `DECORATION_STYLE_*`).
private const val FAST_TEXT_LINE_DOTTED = 2
private const val FAST_TEXT_LINE_DASHED = 3
private const val FAST_TEXT_LINE_DOUBLE = 4
private const val FAST_TEXT_LINE_WAVY = 5

internal class FastTextModifierNode(
  var vp: Long,
  var handle: Long,
  var revision: Long,
  var typoLo: Long,
  var typoHi: Long,
  var maxLines: Int,
  var letterSpacingSp: Float,
) :
  DelegatingNode(),
  LayoutModifierNode,
  DrawModifierNode,
  SemanticsModifierNode,
  CompositionLocalConsumerModifierNode,
  (MutableList<TextLayoutResult>) -> Boolean {

  private var lastMeasuredMaxWidthPx: Int = UNBOUNDED_WIDTH_PX
  private var usePlatformFallback: Boolean = false
  private var fallbackStaticLayout: StaticLayout? = null
  private var fallbackPackedResult: Long = 0L
  private var fallbackMinWidthPx: Int = -1
  private var fallbackMaxWidthPx: Int = -1
  private var fallbackTreeRev: Long = -1L

  private var cachedFirstBl: Int = Int.MIN_VALUE
  private var cachedLastBl: Int = Int.MIN_VALUE
  private var cachedAlignmentLines: Map<AlignmentLine, Int> = emptyMap()
  private var cachedSemanticsText: AnnotatedString? = null

  // Run actions (milestone 2): a pointer input node, delegated only while the node has a
  // dispatcher, so plain text pays nothing.
  private var runDispatch: ((Int, Array<String>) -> Boolean)? = null
  private var runGestureNode: SuspendingPointerInputModifierNode? = null

  fun setRunDispatch(dispatch: ((Int, Array<String>) -> Boolean)?) {
    val hadDispatch = runDispatch != null
    runDispatch = dispatch
    if (dispatch != null && runGestureNode == null) {
      runGestureNode =
        delegate(
          SuspendingPointerInputModifierNode {
            runActionGestures({ p -> runRefAt(p.x, p.y) }) { ref, triggers ->
              runDispatch?.invoke(ref, triggers) ?: false
            }
          }
        )
    } else if (dispatch == null && runGestureNode != null) {
      undelegate(runGestureNode!!)
      runGestureNode = null
    }
    if (hadDispatch != (dispatch != null) && isAttached) invalidateSemantics()
  }

  /**
   * The `run_ref` of the run with actions under ([x], [y]) (node pixels), or null: FastText's own
   * layout when it drew the text, else the platform fallback's `StaticLayout` mapped through the
   * packed spans.
   */
  private fun runRefAt(x: Float, y: Float): Int? {
    if (!usePlatformFallback) {
      // -1 is no run; indicator refs (high bit set) are negative.
      return UpbTreeBridge.nativeFastTextHitTest(vp, handle, x, y).takeIf { it != -1 }
    }
    val layout = fallbackStaticLayout ?: return null
    if (y < 0f || y > layout.height) return null
    val line = layout.getLineForVertical(y.toInt())
    if (x < layout.getLineLeft(line) || x > layout.getLineRight(line)) return null
    val offset = layout.getOffsetForHorizontal(line, x)
    val spans = UpbNode(handle).packedTextSpans(vp) ?: return null
    var o = 0
    while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
      if (
        (spans[o + 6] and PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0 &&
          offset >= spans[o] &&
          offset < spans[o + 1]
      ) {
        return spans[o + 7]
      }
      o += PACKED_TEXT_SPAN_INTS
    }
    return null
  }

  fun update(
    vp: Long,
    handle: Long,
    revision: Long,
    typoLo: Long,
    typoHi: Long,
    maxLines: Int,
    letterSpacingSp: Float,
  ) {
    if (
      this.vp == vp &&
        this.handle == handle &&
        this.revision == revision &&
        this.typoLo == typoLo &&
        this.typoHi == typoHi &&
        this.maxLines == maxLines &&
        this.letterSpacingSp.toRawBits() == letterSpacingSp.toRawBits()
    ) {
      return
    }
    this.vp = vp
    this.handle = handle
    this.revision = revision
    this.typoLo = typoLo
    this.typoHi = typoHi
    this.maxLines = maxLines
    this.letterSpacingSp = letterSpacingSp
    this.usePlatformFallback = false
    this.fallbackMaxWidthPx = -1
    this.cachedSemanticsText = null
    invalidateMeasurement()
    invalidateDraw()
    invalidateSemantics()
  }

  private fun alignmentLinesFor(firstBl: Int, lastBl: Int): Map<AlignmentLine, Int> {
    if (firstBl == cachedFirstBl && lastBl == cachedLastBl && cachedAlignmentLines.isNotEmpty()) {
      return cachedAlignmentLines
    }
    cachedFirstBl = firstBl
    cachedLastBl = lastBl
    val map: Map<AlignmentLine, Int> = mapOf(FirstBaseline to firstBl, LastBaseline to lastBl)
    cachedAlignmentLines = map
    return map
  }

  private fun measureFastOrFallback(
    minWidthPx: Int,
    maxWidthPx: Int,
    density: Density,
    layoutDirection: LayoutDirection,
  ): Long {
    lastMeasuredMaxWidthPx = maxWidthPx
    val isRtl = layoutDirection == LayoutDirection.Rtl
    val packed =
      UpbTreeBridge.nativeMeasureFastText(
        viewportHandle = vp,
        handle = handle,
        typoLo = typoLo,
        typoHi = typoHi,
        maxLines = maxLines,
        letterSpacingSp = letterSpacingSp,
        minWidthPx = minWidthPx,
        maxWidthPx = maxWidthPx,
        density = density.density,
        fontScale = density.fontScale,
        isRtl = isRtl,
      )
    if (packed >= 0L) {
      usePlatformFallback = false
      return packed
    }
    usePlatformFallback = true
    FastTextDiagnostics.platformFallbacks++
    return measureWithPlatformStaticLayout(minWidthPx, maxWidthPx, density, isRtl)
  }

  private fun measureWithPlatformStaticLayout(
    minWidthPx: Int,
    maxWidthPx: Int,
    density: Density,
    isRtl: Boolean,
  ): Long {
    val rev = revision
    if (
      fallbackStaticLayout != null &&
        fallbackMinWidthPx == minWidthPx &&
        fallbackMaxWidthPx == maxWidthPx &&
        fallbackTreeRev == rev
    ) {
      return fallbackPackedResult
    }

    val node = UpbNode(handle)
    val rawLabel = node.textValueStr(vp) ?: ""
    val hasSpansOrCoalesced = (typoHi and TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0L
    val baseStr = if (hasSpansOrCoalesced) node.coalescedText(vp) ?: rawLabel else rawLabel
    val spans = if (hasSpansOrCoalesced) node.packedTextSpans(vp) else null
    val spansHash = spans?.contentHashCode() ?: 0
    val lsBits = letterSpacingSp.toRawBits()
    val densityBits = density.density.toRawBits()
    val fontScaleBits = density.fontScale.toRawBits()

    var h = baseStr.hashCode()
    h = 31 * h + spansHash
    h = 31 * h + typoLo.hashCode()
    h = 31 * h + typoHi.hashCode()
    h = 31 * h + maxLines
    h = 31 * h + minWidthPx
    h = 31 * h + maxWidthPx
    val cacheSlot = (h xor (h ushr 16)) and FALLBACK_LAYOUT_CACHE_MASK
    val cached = fallbackLayoutCache[cacheSlot]
    if (
      cached != null &&
        cached.rawLabel == baseStr &&
        cached.spansHash == spansHash &&
        cached.typoLo == typoLo &&
        cached.typoHi == typoHi &&
        cached.maxLines == maxLines &&
        cached.letterSpacingBits == lsBits &&
        cached.minWidthPx == minWidthPx &&
        cached.maxWidthPx == maxWidthPx &&
        cached.densityBits == densityBits &&
        cached.fontScaleBits == fontScaleBits &&
        cached.isRtl == isRtl
    ) {
      fallbackStaticLayout = cached.staticLayout
      fallbackPackedResult = cached.packedMeasure
      fallbackMinWidthPx = minWidthPx
      fallbackMaxWidthPx = maxWidthPx
      fallbackTreeRev = rev
      return cached.packedMeasure
    }

    val textTransformCode =
      ((typoHi ushr TYPO_HI_TEXT_TRANSFORM_SHIFT) and TYPO_HI_TEXT_TRANSFORM_MASK).toInt()
    val transformed =
      when (textTransformCode) {
        1 -> baseStr.uppercase()
        2 -> baseStr.lowercase()
        3 -> capitalizeWords(baseStr)
        else -> baseStr
      }

    val scaleSp = density.density * density.fontScale
    val fsKind =
      ((typoHi ushr TYPO_HI_FONT_SIZE_KIND_SHIFT) and TYPO_HI_FONT_SIZE_KIND_MASK).toInt()
    val fsVal = Float.fromBits(typoLo.toInt())
    val baseSizePx =
      when (fsKind) {
        1 -> if (fsVal > 0f && fsVal.isFinite()) fsVal * scaleSp else 14f * scaleSp
        2 -> if (fsVal > 0f && fsVal.isFinite()) fsVal * 14f * scaleSp else 14f * scaleSp
        else -> 14f * scaleSp
      }

    val colorKind = ((typoHi ushr TYPO_HI_COLOR_KIND_SHIFT) and TYPO_HI_COLOR_KIND_MASK).toInt()
    val fgArgb = if (colorKind == 1) (typoLo ushr 32).toInt() else DefaultTextColor.argb()
    val fw = ((typoHi ushr TYPO_HI_FONT_WEIGHT_SHIFT) and TYPO_HI_FONT_WEIGHT_MASK).toInt()
    val weight = if (fw == 0) 400 else fw.coerceIn(100, 900)
    val italic = ((typoHi ushr TYPO_HI_FONT_STYLE_SHIFT) and TYPO_HI_FONT_STYLE_MASK).toInt() == 2
    val ffCode = ((typoHi ushr TYPO_HI_FONT_FAMILY_SHIFT) and TYPO_HI_FONT_FAMILY_MASK).toInt()
    val tdCode =
      ((typoHi ushr TYPO_HI_TEXT_DECORATION_SHIFT) and TYPO_HI_TEXT_DECORATION_MASK).toInt()
    val taCode = ((typoHi ushr TYPO_HI_TEXT_ALIGN_SHIFT) and TYPO_HI_TEXT_ALIGN_MASK).toInt()

    val tp = cssTextPaint()
    tp.textSize = baseSizePx
    tp.color = fgArgb
    val baseTf =
      when (ffCode) {
        2 -> Typeface.SERIF
        3 -> Typeface.MONOSPACE
        4 -> Typeface.create("cursive", Typeface.NORMAL)
        else -> Typeface.SANS_SERIF
      }
    // The app's bundled face replaces a default family's system face, as in FastText.
    val appTf = Fonts.typeface(ffCode, weight, italic)
    tp.typeface =
      if (appTf != null) {
        appTf
      } else if (Build.VERSION.SDK_INT >= 28) {
        Typeface.create(baseTf, weight, italic)
      } else {
        Typeface.create(
          baseTf,
          when {
            weight >= 600 && italic -> Typeface.BOLD_ITALIC
            weight >= 600 -> Typeface.BOLD
            italic -> Typeface.ITALIC
            else -> Typeface.NORMAL
          },
        )
      }
    val nodeDecStyle =
      if ((node.renderFlags(vp) and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L) {
        node.layoutStyleTextStyleDecorationStyle(vp)
      } else {
        0
      }
    tp.isUnderlineText = (tdCode == 1 || tdCode == 3) && nodeDecStyle < FAST_TEXT_LINE_DOTTED
    tp.isStrikeThruText = (tdCode == 2 || tdCode == 3) && nodeDecStyle < FAST_TEXT_LINE_DOTTED
    if (letterSpacingSp.isFinite() && baseSizePx > 0f) {
      tp.letterSpacing = (letterSpacingSp * scaleSp) / baseSizePx
    }

    val styledSeq: CharSequence =
      if (spans != null && spans.size >= PACKED_TEXT_SPAN_INTS) {
        buildSpannableFromPackedSpans(transformed, spans, scaleSp)
      } else {
        transformed
      }
    // An explicit `line-height` below the font's height: every line exactly that tall, as CSS and
    // the FastText shaper lay it out (`apply_compose_line_height`), fallback glyphs included.
    // StaticLayout alone keeps each line at least the font's (and fallback faces') height.
    val explicitLhKind =
      ((typoHi ushr TYPO_HI_LINE_HEIGHT_KIND_SHIFT) and TYPO_HI_LINE_HEIGHT_KIND_MASK).toInt()
    val explicitLhVal = Float.fromBits(typoHi.toInt())
    val explicitLinePx =
      when {
        explicitLhKind == 1 && explicitLhVal > 0f && explicitLhVal.isFinite() ->
          explicitLhVal * scaleSp
        explicitLhKind == 2 && explicitLhVal > 0f && explicitLhVal.isFinite() ->
          explicitLhVal * baseSizePx
        else -> 0f
      }
    val baseFm = tp.fontMetricsInt
    val charSeq: CharSequence =
      if (
        explicitLinePx > 0f && kotlin.math.ceil(explicitLinePx) < baseFm.descent - baseFm.ascent
      ) {
        android.text.SpannableString(styledSeq).apply {
          setSpan(
            CssLineHeightSpan(kotlin.math.ceil(explicitLinePx).toInt()),
            0,
            length,
            android.text.Spanned.SPAN_INCLUSIVE_INCLUSIVE,
          )
        }
      } else {
        styledSeq
      }

    val effectiveMaxW = if (minWidthPx == -1) 0 else maxWidthPx
    val boundedMaxW = effectiveMaxW.coerceIn(0, UNBOUNDED_WIDTH_PX)
    val desiredW = kotlin.math.ceil(StaticLayout.getDesiredWidth(charSeq, tp)).toInt()
    val layoutW = desiredW.coerceIn(minWidthPx.coerceAtLeast(0), boundedMaxW)
    val align =
      when (taCode) {
        2 -> AndroidLayout.Alignment.ALIGN_OPPOSITE
        3 ->
          if (isRtl) AndroidLayout.Alignment.ALIGN_OPPOSITE
          else AndroidLayout.Alignment.ALIGN_NORMAL
        4 ->
          if (isRtl) AndroidLayout.Alignment.ALIGN_NORMAL
          else AndroidLayout.Alignment.ALIGN_OPPOSITE
        5 -> AndroidLayout.Alignment.ALIGN_CENTER
        else -> AndroidLayout.Alignment.ALIGN_NORMAL
      }

    val truncMode =
      if (
        maxLines < Int.MAX_VALUE && (node.renderFlags(vp) and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L
      ) {
        node.layoutStyleTextStyleTruncation(vp)
      } else {
        0
      }
    val ellipsize =
      when {
        maxLines == Int.MAX_VALUE -> null
        maxLines == 1 && truncMode == TEXT_TRUNCATION_START -> TextUtils.TruncateAt.START
        maxLines == 1 && truncMode == TEXT_TRUNCATION_MIDDLE -> TextUtils.TruncateAt.MIDDLE
        else -> TextUtils.TruncateAt.END
      }
    val builder =
      StaticLayout.Builder.obtain(charSeq, 0, charSeq.length, tp, layoutW.coerceAtLeast(1))
        .setAlignment(align)
        // The layout direction is the paragraph direction, as in CSS and the FastText shaper
        // (`resolve_bidi`): English in an RTL layout aligns to the right.
        .setTextDirection(if (isRtl) TextDirectionHeuristics.RTL else TextDirectionHeuristics.LTR)
        .setIncludePad((typoHi and TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY) != 0L)
        .setMaxLines(maxLines.coerceAtLeast(1))
        .setEllipsize(ellipsize)
    if (taCode == 6 && Build.VERSION.SDK_INT >= 26) {
      builder.setJustificationMode(android.graphics.text.LineBreaker.JUSTIFICATION_MODE_INTER_WORD)
    }
    val sl = builder.build()
    var maxLineW = 0f
    for (i in 0 until sl.lineCount) {
      val lw = sl.getLineWidth(i)
      if (lw > maxLineW) maxLineW = lw
    }
    val maxAllowedW = if (minWidthPx == -1) UNBOUNDED_WIDTH_PX else boundedMaxW
    // Text that wrapped (or was cut) at the width it was offered takes that whole width, as in CSS
    // and the FastText shaper (`paragraph_box_width`); otherwise its widest line.
    val wrapped = minWidthPx != -1 && desiredW > layoutW
    val finalW =
      if (wrapped) layoutW.coerceIn(minWidthPx.coerceAtLeast(0), maxAllowedW)
      else kotlin.math.ceil(maxLineW).toInt().coerceIn(minWidthPx.coerceAtLeast(0), maxAllowedW)
    val lhKind =
      ((typoHi ushr TYPO_HI_LINE_HEIGHT_KIND_SHIFT) and TYPO_HI_LINE_HEIGHT_KIND_MASK).toInt()
    val lhVal = Float.fromBits(typoHi.toInt())
    val nativeParity = (typoHi and TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY) != 0L
    val targetLineH =
      when {
        lhKind == 1 && lhVal > 0f && lhVal.isFinite() -> lhVal * scaleSp
        lhKind == 2 && lhVal > 0f && lhVal.isFinite() -> lhVal * baseSizePx
        nativeParity -> 0f
        else -> 1.4f * baseSizePx
      }
    val minLineH = (targetLineH + 0.5f).toInt()
    val finalH = maxOf(sl.height, sl.lineCount * minLineH)
    val firstBl = sl.getLineBaseline(0)
    val lastBl = sl.getLineBaseline((sl.lineCount - 1).coerceAtLeast(0))
    val packed = packFallbackResult(finalW, finalH, firstBl, lastBl)

    fallbackLayoutCache[cacheSlot] =
      FallbackStaticLayoutEntry(
        rawLabel = baseStr,
        spansHash = spansHash,
        typoLo = typoLo,
        typoHi = typoHi,
        maxLines = maxLines,
        letterSpacingBits = lsBits,
        minWidthPx = minWidthPx,
        maxWidthPx = maxWidthPx,
        densityBits = densityBits,
        fontScaleBits = fontScaleBits,
        isRtl = isRtl,
        staticLayout = sl,
        packedMeasure = packed,
      )
    fallbackStaticLayout = sl
    fallbackPackedResult = packed
    fallbackMinWidthPx = minWidthPx
    fallbackMaxWidthPx = maxWidthPx
    fallbackTreeRev = rev

    return packed
  }

  private fun packFallbackResult(w: Int, h: Int, firstBl: Int, lastBl: Int): Long {
    val wc = (w.coerceIn(0, 0x7FFF)).toLong()
    val hc = (h.coerceIn(0, 0xFFFF)).toLong()
    val fb =
      (firstBl.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort().toInt() and
          0xFFFF)
        .toLong()
    val lb =
      (lastBl.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort().toInt() and
          0xFFFF)
        .toLong()
    return (wc shl 48) or (hc shl 32) or (fb shl 16) or lb
  }

  private fun buildSpannableFromPackedSpans(
    text: String,
    spans: IntArray,
    scaleSp: Float,
  ): SpannableString {
    val ss = SpannableString(text)
    val len = text.length
    val count = spans.size / PACKED_TEXT_SPAN_INTS
    for (i in 0 until count) {
      val base = i * PACKED_TEXT_SPAN_INTS
      val s = spans[base].coerceIn(0, len)
      val e = spans[base + 1].coerceIn(0, len)
      if (s >= e) continue
      val fg = spans[base + 2]
      val bg = spans[base + 3]
      val spanSp = Float.fromBits(spans[base + 4])
      val flags = spans[base + 6]
      val lineStyle =
        (flags ushr PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT) and
          PACKED_TEXT_SPAN_DECORATION_STYLE_MASK
      val roundedBg =
        (flags and
          (PACKED_TEXT_SPAN_FLAG_ROUNDED_BG or
            PACKED_TEXT_SPAN_FLAG_CODE_PILL or
            PACKED_TEXT_SPAN_FLAG_MARK_PILL)) != 0
      if (fg != 0) ss.setSpan(ForegroundColorSpan(fg), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      if (bg != 0 && !roundedBg) {
        ss.setSpan(BackgroundColorSpan(bg), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      val bold = (flags and PACKED_TEXT_SPAN_FLAG_BOLD) != 0
      val italic = (flags and PACKED_TEXT_SPAN_FLAG_ITALIC) != 0
      if (bold && italic) {
        ss.setSpan(StyleSpan(Typeface.BOLD_ITALIC), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      } else if (bold) {
        ss.setSpan(StyleSpan(Typeface.BOLD), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      } else if (italic) {
        ss.setSpan(StyleSpan(Typeface.ITALIC), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      if (
        (flags and PACKED_TEXT_SPAN_FLAG_MONOSPACE) != 0 ||
          (flags and PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0
      ) {
        ss.setSpan(TypefaceSpan("monospace"), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      if (spanSp > 0f && spanSp.isFinite()) {
        val px = (spanSp * scaleSp + 0.5f).toInt().coerceAtLeast(1)
        ss.setSpan(
          android.text.style.AbsoluteSizeSpan(px, false),
          s,
          e,
          Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
        )
      } else if ((flags and PACKED_TEXT_SPAN_FLAG_SMALL) != 0) {
        ss.setSpan(RelativeSizeSpan(0.85f), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      } else if ((flags and PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0) {
        ss.setSpan(RelativeSizeSpan(0.88f), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      if (
        ((flags and PACKED_TEXT_SPAN_FLAG_UNDERLINE) != 0 ||
          (flags and PACKED_TEXT_SPAN_FLAG_LINK) != 0) && lineStyle < FAST_TEXT_LINE_DOTTED
      ) {
        ss.setSpan(UnderlineSpan(), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      if (
        (flags and PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0 && lineStyle < FAST_TEXT_LINE_DOTTED
      ) {
        ss.setSpan(StrikethroughSpan(), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      if ((flags and PACKED_TEXT_SPAN_FLAG_SUB) != 0) {
        ss.setSpan(SubscriptSpan(), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        ss.setSpan(RelativeSizeSpan(0.8f), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
      if ((flags and PACKED_TEXT_SPAN_FLAG_SUP) != 0) {
        ss.setSpan(SuperscriptSpan(), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        ss.setSpan(RelativeSizeSpan(0.8f), s, e, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
      }
    }
    return ss
  }

  override fun MeasureScope.measure(
    measurable: Measurable,
    constraints: Constraints,
  ): MeasureResult {
    val maxW = if (constraints.hasBoundedWidth) constraints.maxWidth else UNBOUNDED_WIDTH_PX
    val packed = measureFastOrFallback(constraints.minWidth, maxW, this, layoutDirection)
    val w = ((packed ushr 48) and 0x7FFFL).toInt()
    val h = ((packed ushr 32) and 0xFFFFL).toInt()
    val firstBl = ((packed ushr 16) and 0xFFFFL).toShort().toInt()
    val lastBl = (packed and 0xFFFFL).toShort().toInt()
    val finalW = constraints.constrainWidth(w)
    val finalH = constraints.constrainHeight(h)
    val placeable = measurable.measure(Constraints.fixed(finalW, finalH))
    return layout(finalW, finalH, alignmentLinesFor(firstBl, lastBl)) {
      placeable.placeRelative(0, 0)
    }
  }

  override fun IntrinsicMeasureScope.minIntrinsicWidth(
    measurable: IntrinsicMeasurable,
    height: Int,
  ): Int {
    val packed = measureFastOrFallback(-1, UNBOUNDED_WIDTH_PX, this, layoutDirection)
    return ((packed ushr 48) and 0x7FFFL).toInt()
  }

  override fun IntrinsicMeasureScope.maxIntrinsicWidth(
    measurable: IntrinsicMeasurable,
    height: Int,
  ): Int {
    val packed = measureFastOrFallback(0, UNBOUNDED_WIDTH_PX, this, layoutDirection)
    return ((packed ushr 48) and 0x7FFFL).toInt()
  }

  override fun IntrinsicMeasureScope.minIntrinsicHeight(
    measurable: IntrinsicMeasurable,
    width: Int,
  ): Int {
    val maxW = if (width == Constraints.Infinity) UNBOUNDED_WIDTH_PX else width.coerceAtLeast(0)
    val packed = measureFastOrFallback(0, maxW, this, layoutDirection)
    return ((packed ushr 32) and 0xFFFFL).toInt()
  }

  override fun IntrinsicMeasureScope.maxIntrinsicHeight(
    measurable: IntrinsicMeasurable,
    width: Int,
  ): Int = minIntrinsicHeight(measurable, width)

  private fun fallbackSpanSegmentBounds(
    sl: StaticLayout,
    line: Int,
    spanStart: Int,
    spanEnd: Int,
  ): Pair<Float, Float>? {
    val lineStart = sl.getLineStart(line)
    val lineEnd = sl.getLineVisibleEnd(line)
    val segStart = maxOf(spanStart, lineStart)
    val segEnd = minOf(spanEnd, lineEnd)
    if (segStart >= segEnd) return null
    val rtlLine = sl.getParagraphDirection(line) < 0
    val x0 =
      if (segStart == lineStart) {
        if (rtlLine) sl.getLineRight(line) else sl.getLineLeft(line)
      } else {
        sl.getPrimaryHorizontal(segStart)
      }
    val x1 =
      if (segEnd == lineEnd) {
        if (rtlLine) sl.getLineLeft(line) else sl.getLineRight(line)
      } else {
        sl.getPrimaryHorizontal(segEnd)
      }
    val left = minOf(x0, x1)
    val right = maxOf(x0, x1)
    return if (right > left) Pair(left, right) else null
  }

  private fun drawFallbackStaticLayout(
    nativeCanvas: android.graphics.Canvas,
    density: Float,
    fontScale: Float,
  ) {
    val sl = fallbackStaticLayout ?: return
    val paint = (tlDrawBuffers.get() ?: FastTextDrawBuffers().also { tlDrawBuffers.set(it) }).paint
    val node = UpbNode(handle)
    val spans =
      if ((typoHi and TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0L) node.packedTextSpans(vp)
      else null
    val textLen = sl.text.length
    val baseSizePx = sl.paint.textSize

    if (spans != null && spans.size >= PACKED_TEXT_SPAN_INTS && textLen > 0) {
      var o = 0
      while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
        val flags = spans[o + 6]
        if (
          (flags and
            (PACKED_TEXT_SPAN_FLAG_ROUNDED_BG or
              PACKED_TEXT_SPAN_FLAG_CODE_PILL or
              PACKED_TEXT_SPAN_FLAG_MARK_PILL)) != 0
        ) {
          val s = spans[o].coerceIn(0, textLen)
          val e = spans[o + 1].coerceIn(s, textLen)
          if (s < e) {
            val bg = spans[o + 3]
            val color =
              if (bg != 0) bg
              else if ((flags and PACKED_TEXT_SPAN_FLAG_MARK_PILL) != 0) 0x59FFEB3B else 0x1A64748B
            val quarterDp =
              (flags ushr PACKED_TEXT_SPAN_RADIUS_SHIFT) and PACKED_TEXT_SPAN_RADIUS_MASK
            val radius = if (quarterDp > 0) (quarterDp * 0.25f) * density else baseSizePx * 0.25f
            paint.style = Paint.Style.FILL
            paint.color = color
            for (line in sl.getLineForOffset(s)..sl.getLineForOffset(e - 1)) {
              val (left, right) = fallbackSpanSegmentBounds(sl, line, s, e) ?: continue
              val baselineY = sl.getLineBaseline(line).toFloat()
              nativeCanvas.drawRoundRect(
                left,
                baselineY - baseSizePx * 0.92f,
                right,
                baselineY + baseSizePx * 0.26f,
                radius,
                radius,
                paint,
              )
            }
          }
        }
        o += PACKED_TEXT_SPAN_INTS
      }
    }

    sl.draw(nativeCanvas)

    val tdCode =
      ((typoHi ushr TYPO_HI_TEXT_DECORATION_SHIFT) and TYPO_HI_TEXT_DECORATION_MASK).toInt()
    val nodeDecStyle =
      if (tdCode != 0 && (node.renderFlags(vp) and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L) {
        node.layoutStyleTextStyleDecorationStyle(vp)
      } else {
        0
      }
    val defaultFg = sl.paint.color
    if (nodeDecStyle >= FAST_TEXT_LINE_DOTTED) {
      for (line in 0 until sl.lineCount) {
        val left = sl.getLineLeft(line)
        val right = sl.getLineRight(line)
        if (right <= left) continue
        val baselineY = sl.getLineBaseline(line).toFloat()
        if (tdCode == 1 || tdCode == 3) {
          drawFastTextLine(
            nativeCanvas,
            paint,
            left,
            right,
            baselineY + baseSizePx * 0.12f,
            baseSizePx,
            defaultFg,
            nodeDecStyle,
          )
        }
        if (tdCode == 2 || tdCode == 3) {
          drawFastTextLine(
            nativeCanvas,
            paint,
            left,
            right,
            baselineY - baseSizePx * 0.30f,
            baseSizePx,
            defaultFg,
            nodeDecStyle,
          )
        }
      }
    }

    if (spans != null && spans.size >= PACKED_TEXT_SPAN_INTS && textLen > 0) {
      val scaleSp = density * fontScale
      var o = 0
      while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
        val flags = spans[o + 6]
        val lineStyle =
          (flags ushr PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT) and
            PACKED_TEXT_SPAN_DECORATION_STYLE_MASK
        val hasU = (flags and (PACKED_TEXT_SPAN_FLAG_UNDERLINE or PACKED_TEXT_SPAN_FLAG_LINK)) != 0
        val hasS = (flags and PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0
        if (lineStyle >= FAST_TEXT_LINE_DOTTED && (hasU || hasS)) {
          val s = spans[o].coerceIn(0, textLen)
          val e = spans[o + 1].coerceIn(s, textLen)
          if (s < e) {
            val fg = if (spans[o + 2] != 0) spans[o + 2] else defaultFg
            val spanSp = Float.fromBits(spans[o + 4])
            val sizePx = if (spanSp > 0f && spanSp.isFinite()) spanSp * scaleSp else baseSizePx
            for (line in sl.getLineForOffset(s)..sl.getLineForOffset(e - 1)) {
              val (left, right) = fallbackSpanSegmentBounds(sl, line, s, e) ?: continue
              val baselineY = sl.getLineBaseline(line).toFloat()
              if (hasU) {
                drawFastTextLine(
                  nativeCanvas,
                  paint,
                  left,
                  right,
                  baselineY + sizePx * 0.12f,
                  sizePx,
                  fg,
                  lineStyle,
                )
              }
              if (hasS) {
                drawFastTextLine(
                  nativeCanvas,
                  paint,
                  left,
                  right,
                  baselineY - sizePx * 0.30f,
                  sizePx,
                  fg,
                  lineStyle,
                )
              }
            }
          }
        }
        o += PACKED_TEXT_SPAN_INTS
      }
    }
  }

  override fun ContentDrawScope.draw() {
    val nativeCanvas = drawContext.canvas.nativeCanvas
    if (usePlatformFallback) {
      drawFallbackStaticLayout(nativeCanvas, density, fontScale)
      drawContent()
      return
    }
    val buf = tlDrawBuffers.get() ?: FastTextDrawBuffers().also { tlDrawBuffers.set(it) }
    var counts =
      UpbTreeBridge.nativeFetchFastTextGlyphs(
        viewportHandle = vp,
        handle = handle,
        outRuns = buf.runs,
        outGlyphs = buf.glyphs,
        outPositions = buf.positions,
      )
    if (counts == -2) {
      buf.runs = IntArray(buf.runs.size * 2)
      buf.glyphs = IntArray(buf.glyphs.size * 2)
      buf.positions = FloatArray(buf.positions.size * 2)
      counts =
        UpbTreeBridge.nativeFetchFastTextGlyphs(
          viewportHandle = vp,
          handle = handle,
          outRuns = buf.runs,
          outGlyphs = buf.glyphs,
          outPositions = buf.positions,
        )
    }
    if (counts <= 0) {
      drawContent()
      return
    }
    val runCount = (counts ushr 16) and 0x7FFF
    for (r in 0 until runCount) {
      drawFastTextRun(nativeCanvas, buf.runs, r, buf.glyphs, buf.positions, buf.paint)
    }
    drawContent()
  }

  private fun buildSemanticsAnnotatedString(): AnnotatedString {
    val node = UpbNode(handle)
    val rawLabel = node.textValueStr(vp) ?: ""
    val hasSpansOrCoalesced = (typoHi and TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0L
    val textTransformCode =
      ((typoHi ushr TYPO_HI_TEXT_TRANSFORM_SHIFT) and TYPO_HI_TEXT_TRANSFORM_MASK).toInt()
    if (!hasSpansOrCoalesced) {
      val h = rawLabel.hashCode() * 31 + textTransformCode
      val slot = (h xor (h ushr 16)) and PLAIN_ANNOTATED_CACHE_MASK
      val cached = plainAnnotatedCache[slot]
      if (
        cached != null &&
          cached.textTransformCode == textTransformCode &&
          cached.rawLabel == rawLabel
      ) {
        return cached.annotated
      }
      val transformed =
        when (textTransformCode) {
          1 -> rawLabel.uppercase()
          2 -> rawLabel.lowercase()
          3 -> capitalizeWords(rawLabel)
          else -> rawLabel
        }
      val annotated = AnnotatedString(transformed)
      plainAnnotatedCache[slot] = PlainAnnotatedCacheEntry(rawLabel, textTransformCode, annotated)
      return annotated
    }

    val resolvedLabel = node.coalescedText(vp) ?: rawLabel
    val transformed =
      when (textTransformCode) {
        1 -> resolvedLabel.uppercase()
        2 -> resolvedLabel.lowercase()
        3 -> capitalizeWords(resolvedLabel)
        else -> resolvedLabel
      }
    val packedSpans = node.packedTextSpans(vp)
    if (packedSpans != null && packedSpans.size >= PACKED_TEXT_SPAN_INTS) {
      return buildAnnotatedStringFromPackedSpans(
        transformed,
        packedSpans,
        resolvedLabel,
        textTransformCode,
      )
    }
    return AnnotatedString(transformed)
  }

  override fun invoke(textLayoutResults: MutableList<TextLayoutResult>): Boolean {
    val annotated =
      cachedSemanticsText ?: buildSemanticsAnnotatedString().also { cachedSemanticsText = it }
    val baseScalarStyle = lookupOrCreateScalarTextStyle(typoLo, typoHi)
    val effectiveStyle =
      if (letterSpacingSp.isFinite()) {
        baseScalarStyle.copy(letterSpacing = letterSpacingSp.sp)
      } else {
        baseScalarStyle
      }
    val overflow = if (maxLines < Int.MAX_VALUE) TextOverflow.Ellipsis else TextOverflow.Clip
    val measurer =
      TextMeasurer(
        defaultFontFamilyResolver = currentValueOf(LocalFontFamilyResolver),
        defaultDensity = requireDensity(),
        defaultLayoutDirection = requireLayoutDirection(),
        cacheSize = 0,
      )
    val maxW = lastMeasuredMaxWidthPx.coerceIn(1, UNBOUNDED_WIDTH_PX)
    val result =
      measurer.measure(
        text = annotated,
        style = effectiveStyle,
        overflow = overflow,
        maxLines = maxLines,
        constraints = Constraints(maxWidth = maxW),
      )
    textLayoutResults.add(result)
    return true
  }

  override fun SemanticsPropertyReceiver.applySemantics() {
    val annotated =
      cachedSemanticsText ?: buildSemanticsAnnotatedString().also { cachedSemanticsText = it }
    this.text = annotated
    getTextLayoutResult(action = this@FastTextModifierNode)
    val dispatch = runDispatch ?: return
    // Each run with actions is an accessibility action named by its text.
    val actions =
      FlatNodeActions.runActionLabels(vp, handle, annotated.text).map { (ref, label) ->
        CustomAccessibilityAction(label) { dispatch(ref, RUN_TAP_TRIGGERS) }
      }
    if (actions.isNotEmpty()) customActions = actions
  }
}
