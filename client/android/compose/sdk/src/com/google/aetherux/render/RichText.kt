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

// The rich text path (milestone 2): a TEXT node whose runs carry inline attachments, rounded
// backgrounds, non-solid lines or font axes, or whose text style asks for a start / middle /
// word cut, a truncation indicator ("…more"), auto-size, axes or a non-solid line. The core
// declines FastText for every one of these (`text_node_needs_platform_text`), so they all render
// here, through BasicText. Run actions alone stay on FastText, which hit-tests them
// (`FastTextModifierNode`), unless the node takes the plain BasicText path:
//
//  - attachments are inline content (fixed dp, loaded like IMAGE nodes);
//  - run actions are hit-tested on the text layout, so a tap or long press on a run runs its
//    action and anywhere else falls through to the node's own gestures;
//  - rounded backgrounds and dotted / dashed / double / wavy lines are drawn from the layout's
//    line geometry, one shape per line fragment;
//  - cuts and auto-size are computed with a TextMeasurer against the incoming width, keeping the
//    kept text's spans and the indicator's (so "…more" stays tappable).
//
// Version-independent on purpose: the Gradle build is on Compose 1.6.8, which has no
// TextAutoSize, start / middle ellipsis or long-press link annotations.

import android.content.Context
import androidx.compose.foundation.Image
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.DeviceFontFamilyName
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.NavigationListener
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope

/** What a run action needs from the canvas (provided at the root, see AetherHost). */
internal class RunActionEnv(
  val stateStore: StateStore,
  val layoutCache: LayoutCache?,
  val navigationListener: NavigationListener?,
)

internal val LocalRunActionEnv = staticCompositionLocalOf<RunActionEnv?> { null }

/** BasicText's inline content annotation tag (`appendInlineContent`). */
private const val INLINE_CONTENT_TAG = "androidx.compose.foundation.text.inlineContent"

/** Annotation over a run with actions; the item is its packed `run_ref`. */
internal const val RUN_ANNOTATION_TAG = "aether:run"

/** Annotation over a drawn decoration; the item is its index in [RichContent.decorations]. */
private const val DECORATION_ANNOTATION_TAG = "aether:deco"

private const val ELLIPSIS = "\u2026"

// Proto enum values, named as in layout.proto.
internal const val TEXT_TRUNCATION_END = 1
internal const val TEXT_TRUNCATION_START = 2
internal const val TEXT_TRUNCATION_MIDDLE = 3
internal const val TEXT_TRUNCATION_END_AT_WORD = 4
internal const val TEXT_TRUNCATION_FADE = 5
private const val TEXT_DECORATION_STYLE_SOLID = 1
private const val TEXT_DECORATION_STYLE_DOTTED = 2
private const val TEXT_DECORATION_STYLE_DASHED = 3
private const val TEXT_DECORATION_STYLE_DOUBLE = 4
private const val TEXT_DECORATION_STYLE_WAVY = 5
private const val INLINE_ATTACHMENT_ALIGN_BOTTOM = 1
private const val INLINE_ATTACHMENT_ALIGN_BASELINE = 2
private const val INLINE_ATTACHMENT_ALIGN_CENTER = 3

private const val RICH_SPAN_FLAGS =
  PACKED_TEXT_SPAN_FLAG_ATTACHMENT or
    PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS or
    PACKED_TEXT_SPAN_FLAG_ROUNDED_BG or
    PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS or
    PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING or
    PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY

/**
 * Span flags FastText cannot draw (the core's `packed_span_needs_platform_text`): with
 * `onFastText`, everything else in [RICH_SPAN_FLAGS] and drawn line styles are FastText's.
 */
private const val FAST_TEXT_RICH_SPAN_FLAGS =
  PACKED_TEXT_SPAN_FLAG_ATTACHMENT or
    PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE or
    PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING or
    PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY

private const val SUB_SUP_SPAN_FLAGS = PACKED_TEXT_SPAN_FLAG_SUB or PACKED_TEXT_SPAN_FLAG_SUP

private fun spanDecorationStyle(flags: Int): Int =
  (flags ushr PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT) and PACKED_TEXT_SPAN_DECORATION_STYLE_MASK

/** Axes FastText folds into face selection (`wght`, `ital`, `slnt`). */
private fun isFastTextFaceAxis(tag: String): Boolean =
  tag == "wght" || tag == "ital" || tag == "slnt"

/**
 * Whether a TEXT node renders through [RenderRichTextNode]. [spans] are its packed spans (null when
 * none); [checkNodeStyle] gates the text-style reads (set when the slot's typography has
 * `TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING`, which the extended text params also set).
 * [onFastText]: the node otherwise draws through FastText, which handles run actions, rounded
 * backgrounds, line styles, `wght` / `ital` / `slnt` axes, `START` / `MIDDLE` / `END_AT_WORD`
 * truncation, custom `TruncationIndicator` and `TextAutoSize` itself, declining only inline
 * attachments, variable font axes beyond `wght` / `ital` / `slnt`, and per-run letter spacing and
 * font families.
 */
internal fun richTextNeeded(
  node: UpbNode,
  vp: Long,
  spans: IntArray?,
  checkNodeStyle: Boolean,
  onFastText: Boolean = false,
): Boolean {
  var fastTextDeclines = false
  if (onFastText && spans != null) {
    var i = 0
    while (i + PACKED_TEXT_SPAN_INTS <= spans.size) {
      if ((spans[i + 6] and SUB_SUP_SPAN_FLAGS) != 0) {
        fastTextDeclines = true
        break
      }
      i += PACKED_TEXT_SPAN_INTS
    }
  }
  if (onFastText && !fastTextDeclines && checkNodeStyle) {
    val taCode =
      ((node.typoHi(vp) ushr TYPO_HI_TEXT_ALIGN_SHIFT) and TYPO_HI_TEXT_ALIGN_MASK).toInt()
    if (taCode == 6) fastTextDeclines = true
  }
  val effectiveFastText = onFastText && !fastTextDeclines
  if (spans != null) {
    val richFlags = if (effectiveFastText) FAST_TEXT_RICH_SPAN_FLAGS else RICH_SPAN_FLAGS
    var o = 0
    while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
      val flags = spans[o + 6]
      if ((flags and richFlags) != 0) return true
      if (!effectiveFastText && isDrawnLineStyle(spanDecorationStyle(flags))) return true
      o += PACKED_TEXT_SPAN_INTS
    }
  }
  if (effectiveFastText) {
    val indRuns = node.truncationIndicatorStyledRunsCount(vp)
    for (i in 0 until indRuns) {
      if (
        node.truncationIndicatorStyledRunsAttachmentUrl(vp, i).isNotEmpty() ||
          indicatorRunAttachmentSizeDp(node, vp, i, null).let {
            it.widthDp > 0f || it.heightDp > 0f
          } ||
          runLetterSpacingSp(node.truncationIndicatorStyledRunsLetterSpacing(vp, i)) != null ||
          node.truncationIndicatorStyledRunsFontFamily(vp, i).isNotBlank()
      ) {
        return true
      }
      val axes = node.truncationIndicatorStyledRunsFontVariationsCount(vp, i)
      for (j in 0 until axes) {
        if (!isFastTextFaceAxis(node.truncationIndicatorStyledRunsFontVariationsTag(vp, i, j))) {
          return true
        }
      }
    }
    if (!checkNodeStyle) return false
    if (
      node.layoutStyleTextStyleTruncation(vp) == TEXT_TRUNCATION_FADE ||
        node.hasLayoutStyleTextStyleFadeWidthDp(vp) ||
        node.hasLayoutStyleTextStyleFadeWidthTokenKey(vp) ||
        node.hasLayoutStyleTextStyleFadeOffsetDp(vp) ||
        node.hasLayoutStyleTextStyleFadeOffsetTokenKey(vp)
    ) {
      return true
    }
    val nodeAxes = node.layoutStyleTextStyleFontVariationsCount(vp)
    for (i in 0 until nodeAxes) {
      if (!isFastTextFaceAxis(node.layoutStyleTextStyleFontVariationsTag(vp, i))) {
        return true
      }
    }
    return false
  }
  if (node.truncationIndicatorText(vp).isNotEmpty()) return true
  if (!checkNodeStyle) return false
  return node.layoutStyleTextStyleTruncation(vp) >= TEXT_TRUNCATION_START ||
    node.hasLayoutStyleTextStyleFadeWidthDp(vp) ||
    node.hasLayoutStyleTextStyleFadeWidthTokenKey(vp) ||
    node.hasLayoutStyleTextStyleFadeOffsetDp(vp) ||
    node.hasLayoutStyleTextStyleFadeOffsetTokenKey(vp) ||
    isDrawnLineStyle(node.layoutStyleTextStyleDecorationStyle(vp)) ||
    node.layoutStyleTextStyleFontVariationsCount(vp) > 0 ||
    hasAutoSize(node, vp)
}

/** A run's `letter_spacing` (dp, applied as sp like the node's), or null when unset or zero. */
private fun runLetterSpacingSp(dp: Float): TextUnit? =
  if (dp.isFinite() && dp != 0f) dp.sp else null

/** Whether any packed span has run actions. */
internal fun packedSpansHaveActions(spans: IntArray?): Boolean {
  if (spans == null) return false
  var o = 0
  while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
    if ((spans[o + 6] and PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0) return true
    o += PACKED_TEXT_SPAN_INTS
  }
  return false
}

/** Whether any styled run on the node's truncation indicator has actions. */
internal fun indicatorHasActions(node: UpbNode, vp: Long): Boolean {
  val n = node.truncationIndicatorStyledRunsCount(vp)
  for (i in 0 until n) {
    if (node.truncationIndicatorStyledRunsActionsCount(vp, i) > 0) return true
  }
  return false
}

private fun hasAutoSize(node: UpbNode, vp: Long): Boolean =
  node.layoutStyleTextStyleAutoSizeCandidatesCount(vp) > 0 ||
    (node.layoutStyleTextStyleAutoSizeMinFontSizeDp(vp) > 0f &&
      node.layoutStyleTextStyleAutoSizeMaxFontSizeDp(vp) > 0f)

/** The auto-size candidates in sp, largest first, or null (shared step semantics with web). */
internal fun autoSizeCandidates(node: UpbNode, vp: Long): FloatArray? {
  val n = node.layoutStyleTextStyleAutoSizeCandidatesCount(vp)
  if (n > 0) {
    val sizes = FloatArray(n) { node.layoutStyleTextStyleAutoSizeCandidatesDp(vp, it) }
    return sizes.filter { it > 0f }.sortedDescending().toFloatArray().takeIf { it.isNotEmpty() }
  }
  val min = node.layoutStyleTextStyleAutoSizeMinFontSizeDp(vp)
  val max = node.layoutStyleTextStyleAutoSizeMaxFontSizeDp(vp)
  if (min <= 0f || max <= 0f) return null
  val step = node.layoutStyleTextStyleAutoSizeStepDp(vp).takeIf { it > 0f } ?: 1f
  val lo = minOf(min, max)
  val out = ArrayList<Float>()
  var s = maxOf(min, max)
  while (s >= lo - 1e-3f && out.size < 256) {
    out.add(Math.round(s * 1000f) / 1000f)
    s -= step
  }
  if (out.last() > lo && out.size < 256) out.add(lo)
  return out.toFloatArray()
}

/** An inline attachment's placeholder data. */
internal class RichAttachment(
  val url: String,
  val widthDp: Float,
  val heightDp: Float,
  val align: Int,
  val alt: String,
) {
  constructor(
    url: String,
    size: AttachmentSizeDp,
    align: Int,
    alt: String,
  ) : this(url, size.widthDp, size.heightDp, align, alt)
}

/** An inline attachment's resolved `width` x `height` in dp (0 for an axis left unsized). */
internal data class AttachmentSizeDp(val widthDp: Float, val heightDp: Float)

/**
 * One axis of an inline attachment's size (`InlineAttachment.width` / `height`, a `DimensionValue`)
 * in dp, or `null` when it is unset or `auto` (sized from the other axis by [attachmentSizeDp]).
 * `dp` is used as is; a design token resolves like every other dimension token; `vw` / `vh` are
 * fractions of the viewport's width / height. A `percentage` (0..1) is a fraction of the containing
 * block, which a text's placeholders are built without (they size before the paragraph is laid
 * out), so it resolves against the outermost containing block, the viewport: its width for `width`,
 * its height for `height`. Mirrors iOS `aetherAttachmentAxis` (RichText.swift).
 */
internal fun attachmentAxisDp(
  isWidth: Boolean,
  dp: Float,
  hasPercentage: Boolean,
  percentage: Float,
  hasVw: Boolean,
  vw: Float,
  hasVh: Boolean,
  vh: Float,
  tokenKey: String,
  isAuto: Boolean,
  viewportWidthDp: Float,
  viewportHeightDp: Float,
  viewportState: AetherHostState?,
): Float? {
  val resolved =
    when {
      isAuto -> null
      tokenKey.isNotEmpty() -> resolveTokenKeyToDp(tokenKey, viewportState)?.value
      hasVw -> vw * viewportWidthDp
      hasVh -> vh * viewportHeightDp
      hasPercentage -> percentage * (if (isWidth) viewportWidthDp else viewportHeightDp)
      dp > 0f -> dp
      else -> null
    }
  return resolved?.takeIf { it.isFinite() && it > 0f }
}

/**
 * The attachment's size from its two resolved axes: an `auto` (or unset) axis takes the other's
 * length, the square an image of unknown aspect ratio is laid out as until it loads; both unsized
 * stays `0 x 0`, as before.
 */
internal fun attachmentSizeDp(widthDp: Float?, heightDp: Float?): AttachmentSizeDp =
  AttachmentSizeDp(widthDp ?: heightDp ?: 0f, heightDp ?: widthDp ?: 0f)

/** [attachmentSizeDp] of `styled_runs[runRef].attachment`. */
private fun styledRunAttachmentSizeDp(
  node: UpbNode,
  vp: Long,
  runRef: Int,
  viewportState: AetherHostState?,
): AttachmentSizeDp {
  val vwDp = effectiveViewportWidthDp(viewportState)
  val vhDp = effectiveViewportHeightDp(viewportState)
  return attachmentSizeDp(
    attachmentAxisDp(
      isWidth = true,
      dp = node.styledRunsAttachmentWidthDp(vp, runRef),
      hasPercentage = node.hasStyledRunsAttachmentWidthPercentage(vp, runRef),
      percentage = node.styledRunsAttachmentWidthPercentage(vp, runRef),
      hasVw = node.hasStyledRunsAttachmentWidthVw(vp, runRef),
      vw = node.styledRunsAttachmentWidthVw(vp, runRef),
      hasVh = node.hasStyledRunsAttachmentWidthVh(vp, runRef),
      vh = node.styledRunsAttachmentWidthVh(vp, runRef),
      tokenKey = node.styledRunsAttachmentWidthTokenKey(vp, runRef),
      isAuto = node.styledRunsAttachmentWidthAuto(vp, runRef),
      viewportWidthDp = vwDp,
      viewportHeightDp = vhDp,
      viewportState = viewportState,
    ),
    attachmentAxisDp(
      isWidth = false,
      dp = node.styledRunsAttachmentHeightDp(vp, runRef),
      hasPercentage = node.hasStyledRunsAttachmentHeightPercentage(vp, runRef),
      percentage = node.styledRunsAttachmentHeightPercentage(vp, runRef),
      hasVw = node.hasStyledRunsAttachmentHeightVw(vp, runRef),
      vw = node.styledRunsAttachmentHeightVw(vp, runRef),
      hasVh = node.hasStyledRunsAttachmentHeightVh(vp, runRef),
      vh = node.styledRunsAttachmentHeightVh(vp, runRef),
      tokenKey = node.styledRunsAttachmentHeightTokenKey(vp, runRef),
      isAuto = node.styledRunsAttachmentHeightAuto(vp, runRef),
      viewportWidthDp = vwDp,
      viewportHeightDp = vhDp,
      viewportState = viewportState,
    ),
  )
}

/** [attachmentSizeDp] of `truncation_indicator.styled_runs[i].attachment`. */
private fun indicatorRunAttachmentSizeDp(
  node: UpbNode,
  vp: Long,
  i: Int,
  viewportState: AetherHostState?,
): AttachmentSizeDp {
  val vwDp = effectiveViewportWidthDp(viewportState)
  val vhDp = effectiveViewportHeightDp(viewportState)
  return attachmentSizeDp(
    attachmentAxisDp(
      isWidth = true,
      dp = node.truncationIndicatorStyledRunsAttachmentWidthDp(vp, i),
      hasPercentage = node.hasTruncationIndicatorStyledRunsAttachmentWidthPercentage(vp, i),
      percentage = node.truncationIndicatorStyledRunsAttachmentWidthPercentage(vp, i),
      hasVw = node.hasTruncationIndicatorStyledRunsAttachmentWidthVw(vp, i),
      vw = node.truncationIndicatorStyledRunsAttachmentWidthVw(vp, i),
      hasVh = node.hasTruncationIndicatorStyledRunsAttachmentWidthVh(vp, i),
      vh = node.truncationIndicatorStyledRunsAttachmentWidthVh(vp, i),
      tokenKey = node.truncationIndicatorStyledRunsAttachmentWidthTokenKey(vp, i),
      isAuto = node.truncationIndicatorStyledRunsAttachmentWidthAuto(vp, i),
      viewportWidthDp = vwDp,
      viewportHeightDp = vhDp,
      viewportState = viewportState,
    ),
    attachmentAxisDp(
      isWidth = false,
      dp = node.truncationIndicatorStyledRunsAttachmentHeightDp(vp, i),
      hasPercentage = node.hasTruncationIndicatorStyledRunsAttachmentHeightPercentage(vp, i),
      percentage = node.truncationIndicatorStyledRunsAttachmentHeightPercentage(vp, i),
      hasVw = node.hasTruncationIndicatorStyledRunsAttachmentHeightVw(vp, i),
      vw = node.truncationIndicatorStyledRunsAttachmentHeightVw(vp, i),
      hasVh = node.hasTruncationIndicatorStyledRunsAttachmentHeightVh(vp, i),
      vh = node.truncationIndicatorStyledRunsAttachmentHeightVh(vp, i),
      tokenKey = node.truncationIndicatorStyledRunsAttachmentHeightTokenKey(vp, i),
      isAuto = node.truncationIndicatorStyledRunsAttachmentHeightAuto(vp, i),
      viewportWidthDp = vwDp,
      viewportHeightDp = vhDp,
      viewportState = viewportState,
    ),
  )
}

/** A rounded background or styled line to draw over `[start, end)`. */
internal class RichDecoration(
  val start: Int,
  val end: Int,
  val color: Color,
  /** 0 for a rounded background (dp). */
  val radiusDp: Float = 0f,
  /** `TextDecorationStyle` of a drawn line, 0 for a background. */
  val lineStyle: Int = 0,
  val underline: Boolean = false,
  val strike: Boolean = false,
)

internal class RichContent(
  val text: AnnotatedString,
  val attachments: Map<String, RichAttachment>,
  val decorations: List<RichDecoration>,
)

private val variationFamilies = ConcurrentHashMap<String, FontFamily>()

/** A device font with variable axes, cached by (family, weight, italic, settings). */
@OptIn(ExperimentalTextApi::class)
private fun variationFamily(
  familyName: String,
  weight: FontWeight,
  italic: Boolean,
  settings: List<Pair<String, Float>>,
): FontFamily {
  val key =
    "$familyName|${weight.weight}|$italic|" +
      settings.joinToString(",") { "${it.first}=${it.second}" }
  return variationFamilies.getOrPut(key) {
    FontFamily(
      Font(
        DeviceFontFamilyName(familyName),
        weight,
        if (italic) FontStyle.Italic else FontStyle.Normal,
        variationSettings =
          FontVariation.Settings(
            *settings.map { FontVariation.Setting(it.first, it.second) }.toTypedArray()
          ),
      )
    )
  }
}

private fun familyNameFor(style: TextStyle): String =
  when (style.fontFamily) {
    FontFamily.Serif -> "serif"
    FontFamily.Monospace -> "monospace"
    FontFamily.Cursive -> "cursive"
    else -> "sans-serif"
  }

/** A span style for font axes: `wght` also sets the weight, `ital` / `slnt` the style. */
private fun variationSpanStyle(
  base: TextStyle,
  axes: List<Pair<String, Float>>,
  weight: FontWeight?,
  italic: Boolean,
): SpanStyle? {
  val valid = axes.filter { it.first.length == 4 && it.second.isFinite() }
  if (valid.isEmpty()) return null
  val w =
    valid
      .firstOrNull { it.first == "wght" }
      ?.second
      ?.toInt()
      ?.coerceIn(1, 1000)
      ?.let { FontWeight(it) } ?: weight ?: base.fontWeight ?: FontWeight.Normal
  val it =
    italic ||
      valid.any {
        (it.first == "ital" && it.second >= 1f) || (it.first == "slnt" && it.second != 0f)
      }
  return SpanStyle(fontFamily = variationFamily(familyNameFor(base), w, it, valid), fontWeight = w)
}

/** Copies [text] with every span style mapped by [map], keeping string annotations. */
private fun AnnotatedString.mapSpans(map: (SpanStyle) -> SpanStyle): AnnotatedString {
  val b = AnnotatedString.Builder(text)
  for (s in spanStyles) b.addStyle(map(s.item), s.start, s.end)
  for (p in paragraphStyles) b.addStyle(p.item, p.start, p.end)
  for (a in getStringAnnotations(0, length)) b.addStringAnnotation(a.tag, a.item, a.start, a.end)
  return b.toAnnotatedString()
}

/**
 * The node's rich content: [text] (already text-transformed) with its packed [spans], plus
 * attachment placeholders, run action annotations, font axes and the decorations to draw.
 */
internal fun buildRichContent(
  node: UpbNode,
  vp: Long,
  text: String,
  rawText: String,
  textTransformCode: Int,
  spans: IntArray?,
  baseStyle: TextStyle,
  viewportState: AetherHostState? = null,
): RichContent {
  val base =
    if (spans != null && spans.size >= PACKED_TEXT_SPAN_INTS) {
      com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans(
        text,
        spans,
        rawText,
        textTransformCode,
      )
    } else {
      AnnotatedString(text)
    }
  val b = AnnotatedString.Builder(base)
  val attachments = HashMap<String, RichAttachment>()
  val decorations = ArrayList<RichDecoration>()
  val len = text.length
  val needsRemap = textTransformCode != 0 && rawText.isNotEmpty()
  if (spans != null) {
    var o = 0
    while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
      val rawStart =
        if (needsRemap) {
          com.google.aetherux.adapter.remapTransformedUtf16Offset(
            rawText,
            spans[o],
            textTransformCode,
            len,
          )
        } else {
          spans[o].coerceIn(0, len)
        }
      val rawEnd =
        if (needsRemap) {
          com.google.aetherux.adapter.remapTransformedUtf16Offset(
            rawText,
            spans[o + 1],
            textTransformCode,
            len,
          )
        } else {
          spans[o + 1]
        }
      val start = com.google.aetherux.adapter.snapSurrogateStartOutward(text, rawStart)
      val end =
        com.google.aetherux.adapter
          .snapSurrogateEndOutward(text, rawEnd.coerceIn(start, len))
          .coerceAtLeast(start)
      val fg = spans[o + 2]
      val bg = spans[o + 3]
      val weight = spans[o + 5]
      val flags = spans[o + 6]
      val runRef = spans[o + 7]
      o += PACKED_TEXT_SPAN_INTS
      if (start >= end) continue
      val ownRun = runRef != PACKED_TEXT_SPAN_RUN_REF_NONE && runRef >= 0
      if (ownRun && (flags and PACKED_TEXT_SPAN_FLAG_ATTACHMENT) != 0) {
        val id = "att:$runRef"
        b.addStringAnnotation(INLINE_CONTENT_TAG, id, start, end)
        attachments[id] =
          RichAttachment(
            url = node.styledRunsAttachmentUrl(vp, runRef),
            size = styledRunAttachmentSizeDp(node, vp, runRef, viewportState),
            align = node.styledRunsAttachmentAlign(vp, runRef),
            alt = node.styledRunsAttachmentAlt(vp, runRef),
          )
      }
      if (ownRun && (flags and PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0) {
        b.addStringAnnotation(RUN_ANNOTATION_TAG, runRef.toString(), start, end)
      }
      if ((flags and PACKED_TEXT_SPAN_FLAG_ROUNDED_BG) != 0 && ownRun) {
        val color =
          if (bg != 0) Color(bg)
          else if ((flags and PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0) Color(0x1F80868B)
          else Color.Unspecified
        if (color != Color.Unspecified) {
          decorations.add(
            RichDecoration(
              start,
              end,
              color,
              radiusDp = node.styledRunsBackgroundRadius(vp, runRef),
            )
          )
        }
      }
      val lineStyle = spanDecorationStyle(flags)
      if (isDrawnLineStyle(lineStyle)) {
        val link = (flags and PACKED_TEXT_SPAN_FLAG_LINK) != 0
        decorations.add(
          RichDecoration(
            start,
            end,
            if (fg != 0) Color(fg) else if (link) Color(0xFF1A73E8) else Color.Unspecified,
            lineStyle = lineStyle,
            underline = (flags and PACKED_TEXT_SPAN_FLAG_UNDERLINE) != 0 || link,
            strike = (flags and PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0,
          )
        )
      }
      if (ownRun && (flags and PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING) != 0) {
        runLetterSpacingSp(node.styledRunsLetterSpacing(vp, runRef))?.let {
          b.addStyle(SpanStyle(letterSpacing = it), start, end)
        }
      }
      if (ownRun && (flags and PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY) != 0) {
        fontFamilyFromCss(node.styledRunsFontFamily(vp, runRef))?.let {
          b.addStyle(SpanStyle(fontFamily = it), start, end)
        }
      }
      if (ownRun && (flags and PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS) != 0) {
        val n = node.styledRunsFontVariationsCount(vp, runRef)
        val axes =
          List(n) {
            node.styledRunsFontVariationsTag(vp, runRef, it) to
              node.styledRunsFontVariationsValue(vp, runRef, it)
          }
        variationSpanStyle(
            baseStyle,
            axes,
            if (weight > 0) FontWeight(weight.coerceIn(1, 1000)) else null,
            (flags and PACKED_TEXT_SPAN_FLAG_ITALIC) != 0,
          )
          ?.let { b.addStyle(it, start, end) }
      }
    }
  }
  // A node-level non-solid line covers the whole text (its base style drops the line).
  val nodeLine = node.layoutStyleTextStyleDecorationStyle(vp)
  val baseDecoration = baseStyle.textDecoration
  if (
    isDrawnLineStyle(nodeLine) &&
      baseDecoration != null &&
      baseDecoration != TextDecoration.None &&
      len > 0
  ) {
    decorations.add(
      RichDecoration(
        0,
        len,
        Color.Unspecified,
        lineStyle = nodeLine,
        underline = baseDecoration.contains(TextDecoration.Underline),
        strike = baseDecoration.contains(TextDecoration.LineThrough),
      )
    )
  }
  // Annotations, not offsets, so a cut text keeps the decorations of the text it keeps.
  for ((i, d) in decorations.withIndex()) {
    b.addStringAnnotation(DECORATION_ANNOTATION_TAG, i.toString(), d.start, d.end)
  }
  return RichContent(b.toAnnotatedString(), attachments, decorations)
}

/** The truncation indicator with its runs (styles and action annotations), or null. */
internal fun buildIndicator(
  node: UpbNode,
  vp: Long,
  baseStyle: TextStyle,
  attachments: MutableMap<String, RichAttachment>? = null,
  viewportState: AetherHostState? = null,
): AnnotatedString? {
  val text = node.truncationIndicatorText(vp)
  if (text.isEmpty()) return null
  // The core's packed indicator spans first (as FastText draws them): each run's linked `style`,
  // `semantic_tag` (bold / italic / code / mark / small / sub / sup) and `link_url`. The run's own
  // fields below are already folded into them; they add what the pack does not carry.
  val packed = node.indicatorPackedTextSpans(vp)
  val b =
    AnnotatedString.Builder(
      if (packed != null) {
        com.google.aetherux.adapter.buildAnnotatedStringFromPackedSpans(text, packed)
      } else {
        AnnotatedString(text)
      }
    )
  for (i in 0 until node.truncationIndicatorStyledRunsCount(vp)) {
    val start = node.truncationIndicatorStyledRunsStartIndex(vp, i).coerceIn(0, text.length)
    val length = node.truncationIndicatorStyledRunsLength(vp, i)
    val end = (if (length > 0) start + length else text.length).coerceIn(start, text.length)
    if (start >= end) continue
    val color = node.truncationIndicatorStyledRunsFontColor(vp, i)
    val bg = node.truncationIndicatorStyledRunsBackgroundColor(vp, i)
    val size = node.truncationIndicatorStyledRunsFontSize(vp, i)
    val weight = node.truncationIndicatorStyledRunsWeight(vp, i)
    val italic = node.truncationIndicatorStyledRunsItalic(vp, i)
    val underline = node.truncationIndicatorStyledRunsUnderline(vp, i).isNotEmpty()
    val strike = node.truncationIndicatorStyledRunsStrikethrough(vp, i)
    val radius = node.truncationIndicatorStyledRunsBackgroundRadius(vp, i).toFloat()
    val lineStyle = node.truncationIndicatorStyledRunsDecorationStyle(vp, i)
    val hasBg = bg != 0L && bg != -1L
    // A rounded background and a dotted / dashed / double / wavy line are drawn (see
    // INDICATOR_DECORATION_TAG), not left to the span.
    val drawnBg = hasBg && radius > 0f
    val drawnLine = isDrawnLineStyle(lineStyle) && (underline || strike)
    b.addStyle(
      SpanStyle(
        color = if (color != 0L && color != -1L) Color(color.toInt()) else Color.Unspecified,
        background = if (hasBg && !drawnBg) Color(bg.toInt()) else Color.Unspecified,
        fontSize =
          if (size > 0.0) size.toFloat().sp else androidx.compose.ui.unit.TextUnit.Unspecified,
        fontWeight = if (weight > 0) FontWeight(weight.coerceIn(1, 1000)) else null,
        fontStyle = if (italic) FontStyle.Italic else null,
        fontFamily =
          if (node.truncationIndicatorStyledRunsMonospace(vp, i)) FontFamily.Monospace
          else fontFamilyFromCss(node.truncationIndicatorStyledRunsFontFamily(vp, i)),
        letterSpacing =
          runLetterSpacingSp(node.truncationIndicatorStyledRunsLetterSpacing(vp, i))
            ?: androidx.compose.ui.unit.TextUnit.Unspecified,
        textDecoration =
          when {
            drawnLine -> null
            underline && strike ->
              TextDecoration.combine(listOf(TextDecoration.Underline, TextDecoration.LineThrough))
            underline -> TextDecoration.Underline
            strike -> TextDecoration.LineThrough
            else -> null
          },
      ),
      start,
      end,
    )
    val axisCount = node.truncationIndicatorStyledRunsFontVariationsCount(vp, i)
    if (axisCount > 0) {
      val axes =
        List(axisCount) {
          node.truncationIndicatorStyledRunsFontVariationsTag(vp, i, it) to
            node.truncationIndicatorStyledRunsFontVariationsValue(vp, i, it)
        }
      variationSpanStyle(
          baseStyle,
          axes,
          if (weight > 0) FontWeight(weight.coerceIn(1, 1000)) else null,
          italic,
        )
        ?.let { b.addStyle(it, start, end) }
    }
    if (drawnBg) {
      b.addStringAnnotation(
        INDICATOR_DECORATION_TAG,
        encodeIndicatorDecoration(RichDecoration(start, end, Color(bg.toInt()), radiusDp = radius)),
        start,
        end,
      )
    }
    if (drawnLine) {
      b.addStringAnnotation(
        INDICATOR_DECORATION_TAG,
        encodeIndicatorDecoration(
          RichDecoration(
            start,
            end,
            if (color != 0L && color != -1L) Color(color.toInt()) else Color.Unspecified,
            lineStyle = lineStyle,
            underline = underline,
            strike = strike,
          )
        ),
        start,
        end,
      )
    }
    if (node.truncationIndicatorStyledRunsActionsCount(vp, i) > 0) {
      b.addStringAnnotation(
        RUN_ANNOTATION_TAG,
        (PACKED_TEXT_SPAN_RUN_REF_INDICATOR or i).toString(),
        start,
        end,
      )
    }
    val attUrl = node.truncationIndicatorStyledRunsAttachmentUrl(vp, i)
    val attSize = indicatorRunAttachmentSizeDp(node, vp, i, viewportState)
    if (attUrl.isNotEmpty() || attSize.widthDp > 0f || attSize.heightDp > 0f) {
      val id = "iatt:$i"
      b.addStringAnnotation(INLINE_CONTENT_TAG, id, start, end)
      attachments?.put(
        id,
        RichAttachment(
          url = attUrl,
          size = attSize,
          align = node.truncationIndicatorStyledRunsAttachmentAlign(vp, i),
          alt = node.truncationIndicatorStyledRunsAttachmentAlt(vp, i),
        ),
      )
    }
  }
  return b.toAnnotatedString()
}

/**
 * Annotation over an indicator decoration; the item encodes it whole ([encodeIndicatorDecoration]),
 * since the indicator is built apart from [RichContent.decorations].
 */
private const val INDICATOR_DECORATION_TAG = "aether:ideco"

private fun encodeIndicatorDecoration(d: RichDecoration): String =
  "${d.radiusDp};${d.color.value};${d.lineStyle};${d.underline};${d.strike}"

private fun decodeIndicatorDecoration(item: String, start: Int, end: Int): RichDecoration? {
  val p = item.split(';')
  if (p.size != 5) return null
  return RichDecoration(
    start,
    end,
    Color(p[1].toULongOrNull() ?: return null),
    radiusDp = p[0].toFloatOrNull() ?: 0f,
    lineStyle = p[2].toIntOrNull() ?: 0,
    underline = p[3] == "true",
    strike = p[4] == "true",
  )
}

/** How [fitRichText] cuts and sizes. */
internal class RichFitSpec(
  /** `TextTruncation`; START / MIDDLE apply on one line only, else they cut at the end. */
  val truncation: Int,
  /** The indicator, or null for "…" (and no cut at all for a plain end cut). */
  val indicator: AnnotatedString?,
  /** Auto-size candidates in sp, largest first. */
  val sizes: FloatArray?,
)

internal class RichFit(val text: AnnotatedString, val style: TextStyle, val cut: Boolean)

private val isLowSurrogate = { c: Char -> c in '\uDC00'..'\uDFFF' }

private fun AnnotatedString.safeSub(start: Int, end: Int): AnnotatedString {
  var s = start.coerceIn(0, length)
  var e = end.coerceIn(s, length)
  if (s in 1 until length && isLowSurrogate(this[s])) s++
  if (e in 1 until length && isLowSurrogate(this[e])) e--
  return if (e <= s) AnnotatedString("") else subSequence(s, e)
}

private fun AnnotatedString.trimEdge(end: Boolean): AnnotatedString {
  val t = text
  return if (end) safeSub(0, t.trimEnd().length)
  else safeSub(t.length - t.trimStart().length, t.length)
}

/**
 * The text and style that fit [constraints]: the largest auto-size candidate whose layout does not
 * overflow [maxLines] (the smallest when none does), then -- for an indicator or a start / middle /
 * word cut -- the longest cut that fits. [placeholders] maps a text to its inline placeholders at a
 * font scale.
 */
internal fun fitRichText(
  measurer: TextMeasurer,
  text: AnnotatedString,
  style: TextStyle,
  maxLines: Int,
  constraints: Constraints,
  spec: RichFitSpec,
  placeholders: (AnnotatedString) -> List<AnnotatedString.Range<Placeholder>>,
): RichFit {
  val bounded = maxLines in 1 until Int.MAX_VALUE
  val measureConstraints =
    Constraints(
      maxWidth = constraints.maxWidth,
      maxHeight = if (bounded) Constraints.Infinity else constraints.maxHeight,
    )
  fun fits(t: AnnotatedString, s: TextStyle): Boolean =
    !measurer
      .measure(
        t,
        s,
        overflow = TextOverflow.Clip,
        maxLines = maxLines,
        placeholders = placeholders(t),
        constraints = measureConstraints,
      )
      .hasVisualOverflow

  var current = text
  var currentStyle = style
  val sizes = spec.sizes
  if (sizes != null && sizes.isNotEmpty()) {
    val baseSize = style.fontSize.takeIf { it.isSp }?.value ?: 14f
    fun at(i: Int): Pair<AnnotatedString, TextStyle> {
      val size = sizes[i]
      val ratio = size / baseSize
      val scaled = text.mapSpans { s ->
        if (s.fontSize.isSp) s.copy(fontSize = (s.fontSize.value * ratio).sp) else s
      }
      return scaled to style.copy(fontSize = size.sp)
    }
    var lo = 0
    var hi = sizes.size - 1
    val smallest = at(hi)
    if (fits(smallest.first, smallest.second)) {
      while (lo < hi) {
        val mid = (lo + hi) ushr 1
        val (t, s) = at(mid)
        if (fits(t, s)) hi = mid else lo = mid + 1
      }
    } else {
      lo = hi
    }
    val chosen = at(lo)
    current = chosen.first
    currentStyle = chosen.second
  }

  val wantsCut =
    bounded &&
      (spec.indicator != null ||
        spec.truncation == TEXT_TRUNCATION_START ||
        spec.truncation == TEXT_TRUNCATION_MIDDLE ||
        spec.truncation == TEXT_TRUNCATION_END_AT_WORD)
  if (!wantsCut || fits(current, currentStyle)) return RichFit(current, currentStyle, cut = false)

  val indicator = spec.indicator ?: AnnotatedString(ELLIPSIS)
  val singleLine = maxLines == 1
  val mode =
    when {
      spec.truncation == TEXT_TRUNCATION_START && singleLine -> TEXT_TRUNCATION_START
      spec.truncation == TEXT_TRUNCATION_MIDDLE && singleLine -> TEXT_TRUNCATION_MIDDLE
      spec.truncation == TEXT_TRUNCATION_END_AT_WORD -> TEXT_TRUNCATION_END_AT_WORD
      else -> TEXT_TRUNCATION_END
    }
  val full = current
  val total = full.length
  fun cutAt(n: Int): AnnotatedString =
    when (mode) {
      TEXT_TRUNCATION_START -> indicator + full.safeSub(total - n, total).trimEdge(end = false)
      TEXT_TRUNCATION_MIDDLE -> {
        val head = (n + 1) / 2
        full.safeSub(0, head).trimEdge(end = true) +
          indicator +
          full.safeSub(total - (n - head), total).trimEdge(end = false)
      }
      else -> full.safeSub(0, n).trimEdge(end = true) + indicator
    }
  var lo = 0
  var hi = total
  while (lo < hi) {
    val mid = (lo + hi + 1) ushr 1
    if (fits(cutAt(mid), currentStyle)) lo = mid else hi = mid - 1
  }
  var keep = lo
  if (mode == TEXT_TRUNCATION_END_AT_WORD && keep < total) {
    val head = full.text.substring(0, minOf(keep + 1, total))
    val brk = head.indexOfLast { it.isWhitespace() }
    if (brk > 0) keep = brk
  }
  return RichFit(cutAt(keep), currentStyle, cut = true)
}

private fun placeholderAlign(align: Int): PlaceholderVerticalAlign =
  when (align) {
    INLINE_ATTACHMENT_ALIGN_BASELINE -> PlaceholderVerticalAlign.AboveBaseline
    INLINE_ATTACHMENT_ALIGN_CENTER -> PlaceholderVerticalAlign.TextCenter
    INLINE_ATTACHMENT_ALIGN_BOTTOM -> PlaceholderVerticalAlign.TextBottom
    else -> PlaceholderVerticalAlign.TextBottom
  }

/** Draws [deco] over every line fragment of `[rangeStart, rangeEnd)` of the laid-out text. */
private fun DrawScope.drawRichDecoration(
  layout: TextLayoutResult,
  deco: RichDecoration,
  rangeStart: Int,
  rangeEnd: Int,
  textColor: Color,
  fontSizePx: Float,
  padHPx: Float = 0f,
  padVPx: Float = 0f,
) {
  val len = layout.layoutInput.text.length
  val start = rangeStart.coerceIn(0, len)
  val end = rangeEnd.coerceIn(start, len)
  if (start >= end) return
  val firstLine = layout.getLineForOffset(start)
  val lastLine = layout.getLineForOffset(end - 1)
  val color = if (deco.color != Color.Unspecified) deco.color else textColor
  val thickness = maxOf(1.dp.toPx(), fontSizePx / 18f)
  for (line in firstLine..lastLine) {
    val ls = maxOf(start, layout.getLineStart(line))
    val le = minOf(end, layout.getLineEnd(line, visibleEnd = true))
    if (ls >= le) continue
    val xa = layout.getHorizontalPosition(ls, usePrimaryDirection = true)
    val xb = layout.getHorizontalPosition(le, usePrimaryDirection = true)
    val left = minOf(xa, xb)
    val right = maxOf(xa, xb)
    val top = layout.getLineTop(line)
    val bottom = layout.getLineBottom(line)
    if (deco.radiusDp > 0f) {
      val r = deco.radiusDp.dp.toPx()
      drawRoundRect(
        color,
        Offset(left - padHPx, top - padVPx),
        Size((right - left) + 2f * padHPx, (bottom - top) + 2f * padVPx),
        CornerRadius(r, r),
      )
      continue
    }
    val height = bottom - top
    val ys = ArrayList<Float>(2)
    if (deco.underline) ys.add(bottom - height * 0.18f)
    if (deco.strike) ys.add(top + height * 0.55f)
    for (y in ys) drawStyledLine(left, right, y, thickness, color, deco.lineStyle)
  }
}

private fun DrawScope.drawStyledLine(
  left: Float,
  right: Float,
  y: Float,
  thickness: Float,
  color: Color,
  style: Int,
) {
  when (style) {
    TEXT_DECORATION_STYLE_DOTTED ->
      drawLine(
        color,
        Offset(left, y),
        Offset(right, y),
        strokeWidth = thickness,
        cap = StrokeCap.Round,
        pathEffect = PathEffect.dashPathEffect(floatArrayOf(0.01f, thickness * 2f)),
      )
    TEXT_DECORATION_STYLE_DASHED ->
      drawLine(
        color,
        Offset(left, y),
        Offset(right, y),
        strokeWidth = thickness,
        pathEffect = PathEffect.dashPathEffect(floatArrayOf(thickness * 3f, thickness * 2f)),
      )
    TEXT_DECORATION_STYLE_DOUBLE -> {
      drawLine(color, Offset(left, y - thickness), Offset(right, y - thickness), thickness)
      drawLine(color, Offset(left, y + thickness), Offset(right, y + thickness), thickness)
    }
    TEXT_DECORATION_STYLE_WAVY -> {
      val amp = thickness * 1.5f
      val wave = thickness * 6f
      val path = Path()
      path.moveTo(left, y)
      var x = left
      var up = true
      while (x < right) {
        val nx = minOf(x + wave / 2f, right)
        path.quadraticBezierTo((x + nx) / 2f, if (up) y - amp else y + amp, nx, y)
        x = nx
        up = !up
      }
      drawPath(path, color, style = Stroke(width = thickness))
    }
    // TEXT_DECORATION_STYLE_SOLID and unset.
    else -> drawLine(color, Offset(left, y), Offset(right, y), thickness)
  }
}

/** Whether [style] (a `TextDecorationStyle`) is drawn rather than left to the span. */
private fun isDrawnLineStyle(style: Int): Boolean = style > TEXT_DECORATION_STYLE_SOLID

/** Loads an attachment image the way IMAGE nodes do; empty until it arrives. */
@Composable
private fun AttachmentImage(att: RichAttachment, layoutCache: LayoutCache?) {
  val ctx = LocalContext.current
  val imageScope = remember { LayoutCache.activeSession.scope }
  var bitmap by
    remember(att.url) { mutableStateOf(bitmapCache[ImageCache.cacheKey(att.url, imageScope)]) }
  var resourceId by remember(att.url) { mutableIntStateOf(0) }
  LaunchedEffect(att.url) {
    if (bitmap != null || att.url.isEmpty()) return@LaunchedEffect
    val loaded = loadImageSource(att.url, "attachment", ctx, layoutCache, scope = imageScope)
    if (loaded.bitmap != null) bitmap = loaded.bitmap
    if (loaded.resourceId != 0) resourceId = loaded.resourceId
  }
  val description = att.alt.ifEmpty { null }
  val b = bitmap
  if (b != null) {
    Image(b.asImageBitmap(), description, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
  } else if (resourceId != 0) {
    Image(
      androidx.compose.ui.res.painterResource(resourceId),
      description,
      Modifier.fillMaxSize(),
      contentScale = ContentScale.Fit,
    )
  }
}

/** The run_ref under [position] in [layout], or null. */
internal fun runRefAt(layout: TextLayoutResult, position: Offset): Int? {
  val text = layout.layoutInput.text
  if (text.isEmpty()) return null
  val offset = layout.getOffsetForPosition(position).coerceIn(0, text.length - 1)
  val box = layout.getBoundingBox(offset)
  // getOffsetForPosition clamps: only a point over the character (or its line gap) counts.
  if (position.x < box.left - 1f || position.x > box.right + 1f) return null
  val line = layout.getLineForOffset(offset)
  if (position.y < layout.getLineTop(line) || position.y > layout.getLineBottom(line)) return null
  return text
    .getStringAnnotations(RUN_ANNOTATION_TAG, offset, offset + 1)
    .lastOrNull()
    ?.item
    ?.toIntOrNull()
}

/** The dispatcher of a TEXT node's run actions: `run_ref` and the triggers tried in order. */
@Composable
internal fun runActionDispatch(
  node: UpbNode,
  vp: Long,
  viewportState: AetherHostState,
  env: LeanRenderEnv?,
): (Int, Array<String>) -> Boolean {
  val actionEnv = LocalRunActionEnv.current
  val scope = env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val context = env?.androidContext ?: LocalContext.current
  val namespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val activePath = env?.activePath ?: LocalActivePath.current
  val engine = env?.engine ?: LocalEngine.current
  val onStateChanged = env?.onStateChanged ?: LocalOnStateStoreChanged.current
  val stateStore = env?.stateStore ?: actionEnv?.stateStore
  return { runRef, triggers ->
    dispatchRunAction(
      vp = vp,
      node = node,
      runRef = runRef,
      triggers = triggers,
      stateStore = stateStore,
      scope = scope,
      navigationListener = env?.navigationListener ?: actionEnv?.navigationListener,
      layoutCache = env?.layoutCache ?: actionEnv?.layoutCache,
      namespace = namespace,
      context = context,
      onStateChanged = onStateChanged,
      engine = engine,
      viewportState = viewportState,
      currentPath = activePath,
    )
  }
}

/**
 * Runs the first action of styled run [runRef] of [node] whose trigger is in [triggers] (tried in
 * order). Returns whether one ran. Shared by the Compose text paths and the flat host.
 */
internal fun dispatchRunAction(
  vp: Long,
  node: UpbNode,
  runRef: Int,
  triggers: Array<String>,
  stateStore: StateStore?,
  scope: CoroutineScope,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  context: Context,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  viewportState: AetherHostState,
  currentPath: String,
): Boolean {
  // `run_ref` -1 is "no run"; indicator refs (`PACKED_TEXT_SPAN_RUN_REF_INDICATOR`) are negative.
  if (stateStore == null || runRef == -1) return false
  val actions =
    ClientProtocolDecoder.decodeActionsBuffer(
      UpbTreeBridge.nativeRunActionsBuffer(vp, node.handle, runRef)
    )
  val action =
    triggers.firstNotNullOfOrNull { t -> actions.firstOrNull { it.trigger == t } } ?: return false
  val runTelemetry =
    com.google.aetherux.adapter.Telemetry.createEvent(
      elementId = node.id(vp),
      actionType = if ("onLongPress" in triggers) "LONG_PRESS" else "CLICK",
      metadata = node.telemetryMetadata(vp),
      payload = node.loggingPayload(vp),
    )
  handleProtoAction(
    action = action,
    stateStore = stateStore,
    scope = scope,
    navigationListener = navigationListener,
    layoutCache = layoutCache,
    namespace = namespace,
    context = context,
    onStateChanged = onStateChanged,
    engine = engine,
    viewportState = viewportState,
    currentPath = currentPath,
    actionKey = "${node.id(vp)}:run$runRef:${action.trigger}",
    telemetry = runTelemetry,
  )
  return true
}

/** Run action triggers, in the order a gesture tries them. */
internal val RUN_TAP_TRIGGERS = arrayOf("onTap", "onPress", "onClick")
internal val RUN_LONG_PRESS_TRIGGERS = arrayOf("onLongPress", "onContextMenu")

/**
 * A tap or long press on a run with actions ([runRefAt] is non-null under the pointer) runs it and
 * consumes the gesture; elsewhere the gesture reaches the node's own handlers. A long press runs
 * the long-press action, else the tap action on release. Shared by the rich text path and FastText.
 */
internal suspend fun PointerInputScope.runActionGestures(
  runRefAt: (Offset) -> Int?,
  dispatch: (Int, Array<String>) -> Boolean,
) {
  awaitEachGesture {
    val down = awaitFirstDown(requireUnconsumed = false)
    val runRef = runRefAt(down.position) ?: return@awaitEachGesture
    down.consume()
    var timedOut = true
    val up =
      withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
        waitForUpOrCancellation().also { timedOut = false }
      }
    if (timedOut) {
      if (!dispatch(runRef, RUN_LONG_PRESS_TRIGGERS)) {
        waitForUpOrCancellation()?.let { dispatch(runRef, RUN_TAP_TRIGGERS) }
      } else {
        waitForUpOrCancellation()?.consume()
      }
    } else if (up != null) {
      // A cancelled press (e.g. a scroll took the pointer) runs nothing.
      up.consume()
      dispatch(runRef, RUN_TAP_TRIGGERS)
    }
  }
}

/**
 * Renders a rich TEXT node (see the file comment). [style] is the node's resolved text style;
 * [maxLines] its line limit; [extraShadows] its `text-shadow` layers after the first (which rides
 * on [style]), drawn behind the text.
 */
@Composable
internal fun RenderRichTextNode(
  node: UpbNode,
  vp: Long,
  viewportState: AetherHostState,
  env: LeanRenderEnv?,
  modifier: Modifier,
  style: TextStyle,
  maxLines: Int,
  textTransformCode: Int,
  spans: IntArray?,
  extraShadows: List<androidx.compose.ui.graphics.Shadow> = emptyList(),
) {
  val label = node.textValueStr(vp) ?: ""
  val raw = node.coalescedText(vp) ?: label
  val text =
    when (textTransformCode) {
      1 -> raw.uppercase()
      2 -> raw.lowercase()
      3 -> capitalizeWords(raw)
      else -> raw
    }
  val nodeLine = node.layoutStyleTextStyleDecorationStyle(vp)
  val nodeAxes =
    List(node.layoutStyleTextStyleFontVariationsCount(vp)) {
      node.layoutStyleTextStyleFontVariationsTag(vp, it) to
        node.layoutStyleTextStyleFontVariationsValue(vp, it)
    }
  val baseStyle =
    remember(style, nodeLine, nodeAxes) {
      var s = style
      if (nodeAxes.isNotEmpty()) {
        variationSpanStyle(s, nodeAxes, s.fontWeight, s.fontStyle == FontStyle.Italic)?.let {
          s = s.copy(fontFamily = it.fontFamily, fontWeight = it.fontWeight)
        }
      }
      s
    }
  val vwDp = effectiveViewportWidthDp(viewportState)
  val vhDp = effectiveViewportHeightDp(viewportState)
  val content =
    remember(text, spans?.contentToString(), baseStyle, vwDp, vhDp) {
      buildRichContent(node, vp, text, raw, textTransformCode, spans, baseStyle, viewportState)
    }
  // The drawn line replaces the style's: keep the style's line only when it is solid.
  val drawStyle =
    if (isDrawnLineStyle(nodeLine)) baseStyle.copy(textDecoration = TextDecoration.None)
    else baseStyle
  val truncation = node.layoutStyleTextStyleTruncation(vp)
  val fadeWidthDp = node.fadeWidthDp(vp, viewportState)
  val fadeOffsetDp = node.fadeOffsetDp(vp, viewportState)
  val isFade = truncation == TEXT_TRUNCATION_FADE || fadeWidthDp != null || fadeOffsetDp != null
  // Read each composition: the node's handle survives in-place edits, so it can't key these.
  val indicatorAttachments = HashMap<String, RichAttachment>()
  val indicator = buildIndicator(node, vp, baseStyle, indicatorAttachments, viewportState)
  val sizes = autoSizeCandidates(node, vp)
  val spec = RichFitSpec(truncation, indicator, sizes)
  val needsFit =
    sizes != null ||
      (maxLines in 1 until Int.MAX_VALUE &&
        (indicator != null ||
          (truncation >= TEXT_TRUNCATION_START && truncation != TEXT_TRUNCATION_FADE)))

  val density = LocalDensity.current
  val inlineContent =
    remember(content, indicator, density.fontScale) {
      val allAttachments =
        if (indicatorAttachments.isEmpty()) content.attachments
        else content.attachments + indicatorAttachments
      allAttachments.mapValues { (_, att) ->
        InlineTextContent(
          Placeholder(
            (att.widthDp / density.fontScale).sp,
            (att.heightDp / density.fontScale).sp,
            placeholderAlign(att.align),
          )
        ) {
          AttachmentImage(att, (env?.layoutCache) ?: LocalRunActionEnv.current?.layoutCache)
        }
      }
    }
  val placeholdersFor: (AnnotatedString) -> List<AnnotatedString.Range<Placeholder>> = { t ->
    t.getStringAnnotations(INLINE_CONTENT_TAG, 0, t.length).mapNotNull { a ->
      inlineContent[a.item]?.let { AnnotatedString.Range(it.placeholder, a.start, a.end) }
    }
  }

  val layoutHolder = remember { arrayOfNulls<TextLayoutResult>(1) }
  val dispatch = runActionDispatch(node, vp, viewportState, env)
  val linkActiveColorArgb = node.linkActiveColorVal(vp)
  val highlightPadHDp = node.highlightPaddingHorizontalVal(vp) ?: 0f
  val highlightPadVDp = node.highlightPaddingVerticalVal(vp) ?: 0f
  val highlightPadHPx = with(density) { highlightPadHDp.dp.toPx() }
  val highlightPadVPx = with(density) { highlightPadVDp.dp.toPx() }
  val hasRunActions =
    remember(content, indicator, linkActiveColorArgb) {
      content.text.hasStringAnnotations(RUN_ANNOTATION_TAG, 0, content.text.length) ||
        (indicator?.hasStringAnnotations(RUN_ANNOTATION_TAG, 0, indicator.length) == true)
    }
  val textColor = drawStyle.color.takeIf { it != Color.Unspecified } ?: DefaultTextColor.color
  val fontSizePx = with(density) { (drawStyle.fontSize.takeIf { it.isSp } ?: 14.sp).toPx() }

  @Composable
  fun Body(fit: RichFit) {
    var gestureModifier: Modifier = Modifier
    if (hasRunActions) {
      gestureModifier =
        Modifier.pointerInput(fit.text) {
          runActionGestures({ p -> layoutHolder[0]?.let { runRefAt(it, p) } }, dispatch)
        }
      val runs =
        fit.text.getStringAnnotations(RUN_ANNOTATION_TAG, 0, fit.text.length).distinctBy { it.item }
      gestureModifier = gestureModifier.semantics {
        customActions = runs.map { a ->
          CustomAccessibilityAction(fit.text.text.substring(a.start, a.end)) {
            dispatch(a.item.toInt(), RUN_TAP_TRIGGERS)
          }
        }
      }
    }
    val decorations = content.decorations
    val hasIndicatorDecorations =
      indicator?.hasStringAnnotations(INDICATOR_DECORATION_TAG, 0, indicator.length) == true
    val fadeWidthPx = with(density) { (fadeWidthDp ?: 24.dp).toPx().coerceAtLeast(1f) }
    val fadeOffsetPx = with(density) { (fadeOffsetDp ?: 0.dp).toPx().coerceAtLeast(0f) }
    val fadeLayerMod =
      if (isFade) {
        Modifier.graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
      } else {
        Modifier
      }
    BasicText(
      text = fit.text,
      modifier =
        modifier.then(gestureModifier).then(fadeLayerMod).drawWithContent {
          val layout = layoutHolder[0]
          if (layout != null && extraShadows.isNotEmpty()) {
            drawExtraTextShadowLayers(layout, extraShadows)
          }
          if (layout == null || (decorations.isEmpty() && !hasIndicatorDecorations)) {
            drawContent()
          } else {
            val laid = layout.layoutInput.text
            val ranges =
              laid.getStringAnnotations(DECORATION_ANNOTATION_TAG, 0, laid.length).mapNotNull { a ->
                decorations.getOrNull(a.item.toInt())?.let { Triple(it, a.start, a.end) }
              } +
                laid.getStringAnnotations(INDICATOR_DECORATION_TAG, 0, laid.length).mapNotNull { a
                  ->
                  decodeIndicatorDecoration(a.item, a.start, a.end)?.let {
                    Triple(it, a.start, a.end)
                  }
                }
            // Backgrounds under the glyphs, lines over them.
            for ((d, s, e) in ranges) {
              if (d.radiusDp > 0f) {
                drawRichDecoration(
                  layout,
                  d,
                  s,
                  e,
                  textColor,
                  fontSizePx,
                  highlightPadHPx,
                  highlightPadVPx,
                )
              }
            }
            drawContent()
            for ((d, s, e) in ranges) {
              if (d.radiusDp <= 0f) drawRichDecoration(layout, d, s, e, textColor, fontSizePx)
            }
          }
          if (isFade && size.width > 0f && size.height > 0f) {
            val endX = (size.width - fadeOffsetPx).coerceAtLeast(1f)
            val startX = (endX - fadeWidthPx).coerceAtLeast(0f)
            drawRect(
              brush =
                Brush.horizontalGradient(
                  colors = listOf(Color.Black, Color.Transparent),
                  startX = startX,
                  endX = endX,
                ),
              blendMode = BlendMode.DstIn,
            )
          }
        },
      style = fit.style.withCssTextDirection(),
      onTextLayout = { layoutHolder[0] = it },
      overflow =
        if (fit.cut || isFade) TextOverflow.Clip
        else textOverflowFor(node.textOverflowCode(vp), maxLines, truncation),
      maxLines = maxLines,
      inlineContent = inlineContent,
    )
  }

  if (!needsFit) {
    Body(RichFit(content.text, drawStyle, cut = false))
    return
  }
  val measurer = rememberTextMeasurer()
  BoxWithConstraints {
    val fit =
      remember(
        content,
        drawStyle,
        maxLines,
        constraints.maxWidth,
        constraints.maxHeight,
        truncation,
        indicator,
        sizes?.contentToString(),
      ) {
        fitRichText(measurer, content.text, drawStyle, maxLines, constraints, spec, placeholdersFor)
      }
    Body(fit)
  }
}
