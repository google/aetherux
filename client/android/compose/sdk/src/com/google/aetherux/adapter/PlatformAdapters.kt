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

package com.google.aetherux.adapter

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.Log
import com.google.aetherux.render.StateStore

/**
 * Platform-agnostic interface to decouple image loading, caching, and transcoding from the core
 * rendering loop.
 */
interface ImageLoader {
  @Composable
  fun RenderImage(
    url: String,
    contentDescription: String?,
    contentScale: ContentScale,
    modifier: Modifier,
  )
}

/**
 * Platform-agnostic interface to decouple text inputs, keyboard actions, and focus states from the
 * core rendering loop.
 */
interface InputRenderer {
  @Composable
  fun RenderInput(
    stateStore: StateStore,
    stateKey: String,
    placeholder: String,
    inputTypeNumber: Boolean,
    multiline: Boolean,
    syncTrigger: String,
    debounceMs: Int,
    modifier: Modifier,
  )
}

/**
 * Pluggable adapter interface for bridging host-native entity stores (pure binary Protobuf) and
 * bidirectional StateDelta synchronization into Aether's UPB EntityArena.
 */
interface EntityStoreAdapter {
  /**
   * Subscribes to binary Protobuf updates for a specific entity key (e.g. "media:101"). Emits raw
   * Protobuf wire bytes whenever the host entity changes.
   */
  fun observeEntityProto(entityKey: String): kotlinx.coroutines.flow.Flow<ByteArray?>

  /** Subscribes to host-originated StateDelta binary streams for bulk or incremental updates. */
  fun observeStateDeltas(): kotlinx.coroutines.flow.Flow<ByteArray>

  /** Subscribes to ordered entity key lists for a specific EntitySet ID (e.g. "shelf:featured"). */
  fun observeEntitySet(setId: String): kotlinx.coroutines.flow.Flow<List<String>>

  /**
   * Invoked when an Aether UI component triggers an optimistic or direct mutation on an entity.
   *
   * @param entityKey The globally unique entity identifier (e.g. "media:101").
   * @param stateDeltaBytes Serialized StateDelta protobuf containing the patch operations.
   * @param rollbackId Optional transaction ID if this is an optimistic UI update.
   */
  fun onEntityDeltaFromAether(entityKey: String, stateDeltaBytes: ByteArray, rollbackId: String?)

  /** Commits or rolls back a previously applied optimistic mutation in the host store. */
  fun onFinalizeOptimisticMutation(rollbackId: String, commit: Boolean)
}

/**
 * Resolves the font families a host bundles or registers (e.g. Custom Sans). Text with a
 * `font_family` naming a family (not a generic one such as `sans-serif`) asks it first; a family it
 * does not resolve falls back to a system font of that name, then to the default face.
 */
fun interface FontResolver {
  /**
   * A Compose family for [familyName] (one name of a CSS `font-family` list, unquoted, as the
   * server wrote it), or null when the host has none. The family should list the weights and styles
   * it has: Compose picks among them by the text's weight and italic.
   */
  fun resolveFontFamily(familyName: String): androidx.compose.ui.text.font.FontFamily?
}

/**
 * Loads host image sources Aether cannot load itself: a client resource
 * (`client_resource://<name>`, asked before the default drawable lookup) or any other non-network
 * scheme the host defines (`<scheme>://<name>`). Used for IMAGE nodes drawn by the default loader
 * and for inline text attachments.
 */
fun interface ImageSourceResolver {
  /** The bitmap for [url], or null when the host has none. Called off the main thread. */
  suspend fun load(url: String, context: android.content.Context): android.graphics.Bitmap?
}

/**
 * Post-processes a decoded image bitmap according to the node's `component_props` /
 * `data_attributes` (e.g. applying domain-specific gradient overlays, masks, gradual blurs, or
 * extracting color palettes into host state).
 */
fun interface ImagePostProcessor {
  /**
   * Returns a transformed [android.graphics.Bitmap] for [bitmap] given the node's [props], or
   * [bitmap] unchanged when no post-processing applies. Called off the main thread.
   */
  suspend fun process(
    bitmap: android.graphics.Bitmap,
    props: Map<String, String>,
    context: android.content.Context,
  ): android.graphics.Bitmap
}

/** Opaque push registration token returned by a [PushTransport] (`STATE_SEMANTICS.md` §25). */
data class PushToken(val platform: String, val token: String, val transport: String)

/**
 * Pluggable client push transport (`STATE_SEMANTICS.md` §25).
 *
 * Android's optional `aether_push_fcm` module installs an FCM implementation; apps on another push
 * transport plug in their own implementation on [PlatformAdapterRegistry.pushTransport].
 */
interface PushTransport {
  /** Transport identifier sent in registration payloads (e.g. `"fcm"`). */
  val transportName: String

  /** Fetches the current device push token, or `null` when unavailable. */
  suspend fun fetchToken(context: android.content.Context?): PushToken?

  /**
   * Subscribes [listener] to push token rotation events; returns a [java.io.Closeable] to
   * unsubscribe.
   */
  fun observeTokenRefresh(listener: (PushToken) -> Unit): java.io.Closeable = java.io.Closeable {}
}

/** Global Registry singleton for injecting custom rendering and entity store adapters. */
object PlatformAdapterRegistry {
  var imageLoader: ImageLoader? = null
  var inputRenderer: InputRenderer? = null
  var entityStoreAdapter: EntityStoreAdapter? = null
  @Volatile var fontResolver: FontResolver? = null
  @Volatile var imageSourceResolver: ImageSourceResolver? = null
  @Volatile var imagePostProcessor: ImagePostProcessor? = null
  @Volatile internal var onPushTransportChanged: ((PushTransport?) -> Unit)? = null
  @Volatile
  var pushTransport: PushTransport? = null
    set(value) {
      field = value
      onPushTransportChanged?.invoke(value)
    }
}

/** Shared interface to handle client navigation events triggered by UI components. */
@androidx.compose.runtime.Stable
interface NavigationListener {
  fun onNavigate(url: String, replace: Boolean)

  /**
   * Invoked when navigation is triggered, carrying the originating [telemetry] event (including VE
   * ID, `trackingDescription` / `ved`, `parentElementId`, `siblingIndex`, and binary `payload`)
   * when initiated by a UI element interaction.
   *
   * Defaults to delegating to [onNavigate](url, replace) for backward compatibility.
   */
  fun onNavigate(url: String, replace: Boolean, telemetry: TelemetryEvent?) {
    onNavigate(url, replace)
  }

  fun onTitleChanged(title: String) {}

  /**
   * Opens [url], an app from another origin, in a session of its own. Called only in a developer
   * host whose policy trusts each origin itself (`"app_kind": "dev_host"` with
   * `sandbox.external_routes.trust: "per_origin"`). Return true once the host has taken it (it may
   * still ask the user first). False, or a host that doesn't implement this, opens it in the system
   * browser: with no session to put it in, showing it in place would share this app's screen,
   * styles, history and caches.
   */
  fun onOpenOrigin(url: String): Boolean = false

  /**
   * True when this listener handles fetching and mounting navigated routes itself, so the internal
   * Compose router should not dispatch a parallel `RouteResolver` fetch.
   */
  fun handlesRouteNavigation(): Boolean = false
}

/**
 * Resolves a relative or root-relative URL against an active screen path using standard URI
 * semantics.
 */
fun resolveRelativeRouteUrl(targetUrl: String, activeScreenPath: String?): String {
  val target = targetUrl.trim()
  if (target.isEmpty() || target.startsWith("http://") || target.startsWith("https://")) {
    return target
  }
  val trimmedBase = activeScreenPath?.trim()?.takeIf { it.isNotEmpty() }
  if (
    trimmedBase != null &&
      (trimmedBase.startsWith("http://") || trimmedBase.startsWith("https://"))
  ) {
    return try {
      java.net.URI(trimmedBase).resolve(target).toString()
    } catch (_: Exception) {
      target
    }
  }
  if (target.startsWith("demo/") || target.startsWith("reference_app/")) {
    return "/$target"
  }
  val base = trimmedBase ?: "/demo/tsx/00_overview_hub"
  val baseUri = if (base.startsWith("/")) base else "/$base"
  return try {
    java.net.URI.create(baseUri).resolve(target).path
      ?: (if (target.startsWith("/")) target else "/$target")
  } catch (e: Exception) {
    if (target.startsWith("/")) target else "/$target"
  }
}

/** Shared layout representation of a component border stroke. */
data class BorderStrokeInfo(val width: Float, val colorStr: String)

/** Parses a CSS-style border property string (e.g. "1px solid #ffffff") into BorderStrokeInfo. */
fun parseBorder(borderStr: String): BorderStrokeInfo? {
  if (borderStr.isEmpty()) return null
  val parts = borderStr.trim().split("\\s+".toRegex())
  if (parts.size < 3) return null

  val widthVal = parts[0].trim().lowercase()
  val width =
    if (widthVal.endsWith("px")) {
      widthVal.substring(0, widthVal.length - 2).toFloatOrNull() ?: 1f
    } else if (widthVal.endsWith("dp")) {
      widthVal.substring(0, widthVal.length - 2).toFloatOrNull() ?: 1f
    } else {
      widthVal.toFloatOrNull() ?: 1f
    }

  return BorderStrokeInfo(width, parts[2])
}

// =============================================================================
// Shared Compose UI Styling & Telemetry Helpers (Migrated from AetherHost.kt)
// =============================================================================

fun resolveRowArrangement(
  justifyContent: String?,
  spacing: androidx.compose.ui.unit.Dp,
): Arrangement.Horizontal {
  return when (justifyContent?.trim()?.lowercase()) {
    "center" -> Arrangement.spacedBy(spacing, androidx.compose.ui.Alignment.CenterHorizontally)
    "flex-end",
    "end" -> Arrangement.spacedBy(spacing, androidx.compose.ui.Alignment.End)
    "space-between" -> Arrangement.SpaceBetween
    "space-around" -> Arrangement.SpaceAround
    "space-evenly" -> Arrangement.SpaceEvenly
    else -> Arrangement.spacedBy(spacing, androidx.compose.ui.Alignment.Start)
  }
}

fun resolveRowVerticalAlignment(alignItems: String?): androidx.compose.ui.Alignment.Vertical {
  return when (alignItems?.trim()?.lowercase()) {
    "flex-start",
    "start",
    "top" -> androidx.compose.ui.Alignment.Top
    "center",
    "middle" -> androidx.compose.ui.Alignment.CenterVertically
    "flex-end",
    "end",
    "bottom" -> androidx.compose.ui.Alignment.Bottom
    else -> androidx.compose.ui.Alignment.Top
  }
}

fun resolveColumnArrangement(
  justifyContent: String?,
  spacing: androidx.compose.ui.unit.Dp,
): Arrangement.Vertical {
  return when (justifyContent?.trim()?.lowercase()) {
    "center" -> Arrangement.spacedBy(spacing, androidx.compose.ui.Alignment.CenterVertically)
    "flex-end",
    "end" -> Arrangement.spacedBy(spacing, androidx.compose.ui.Alignment.Bottom)
    "space-between" -> Arrangement.SpaceBetween
    "space-around" -> Arrangement.SpaceAround
    "space-evenly" -> Arrangement.SpaceEvenly
    else -> Arrangement.spacedBy(spacing, androidx.compose.ui.Alignment.Top)
  }
}

fun resolveColumnHorizontalAlignment(
  alignItems: String?
): androidx.compose.ui.Alignment.Horizontal {
  return when (alignItems?.trim()?.lowercase()) {
    "flex-start",
    "start",
    "left" -> androidx.compose.ui.Alignment.Start
    "center" -> androidx.compose.ui.Alignment.CenterHorizontally
    "flex-end",
    "end",
    "right" -> androidx.compose.ui.Alignment.End
    else -> androidx.compose.ui.Alignment.Start
  }
}

private val FloorCenterAlignment =
  androidx.compose.ui.Alignment { size, space, _ ->
    androidx.compose.ui.unit.IntOffset(
      (space.width - size.width) / 2,
      (space.height - size.height) / 2,
    )
  }

private val FloorCenterStartAlignment =
  androidx.compose.ui.Alignment { size, space, layoutDirection ->
    val x =
      if (layoutDirection == androidx.compose.ui.unit.LayoutDirection.Ltr) 0
      else space.width - size.width
    androidx.compose.ui.unit.IntOffset(x, (space.height - size.height) / 2)
  }

/**
 * Box (`.ae-box`, a 1x1 CSS grid overlay) alignment for one child, matching Web: [alignItems]
 * (`align-items` / `align-self`) is the block (vertical) axis and [justifyItems] (`justify-items` /
 * `justify-self`) is the inline (horizontal) axis. `start` is the inline-start edge, so
 * `Alignment.Start` mirrors in RTL as `justify-self: start` does.
 */
fun resolveBoxContentAlignment(
  alignItems: String?,
  justifyItems: String?,
): androidx.compose.ui.Alignment {
  if (alignItems == "floor-center") {
    return if (justifyItems == "center" || justifyItems == "floor-center") {
      FloorCenterAlignment
    } else {
      FloorCenterStartAlignment
    }
  }
  // `Alignment.Center`, `TopStart`, ... are `BiasAlignment`s, so equal values compare equal.
  return androidx.compose.ui.BiasAlignment(
    horizontalBias = boxAxisBias(justifyItems),
    verticalBias = boxAxisBias(alignItems),
  )
}

/** -1 = start (and `normal` / `stretch`), 0 = center, 1 = end. */
private fun boxAxisBias(value: String?): Float =
  when (value?.trim()?.lowercase()) {
    "center",
    "floor-center" -> 0f
    "end",
    "flex-end",
    "self-end" -> 1f
    else -> -1f
  }

fun parseColor(hex: String): Color {
  val clean = hex.trim()
  if (clean.startsWith("var(")) {
    val inner = clean.removePrefix("var(").removeSuffix(")").trim()
    val commaIdx = inner.indexOf(',')
    val varName = if (commaIdx >= 0) inner.substring(0, commaIdx).trim() else inner
    val fallbackStr =
      if (commaIdx >= 0) inner.substring(commaIdx + 1).trim().takeIf { it.isNotEmpty() } else null
    val resolved =
      com.google.aetherux.render.TokenResolver.resolveColor(varName, fallback = Color.Unspecified)
    if (resolved != Color.Unspecified) {
      return resolved
    }
    if (fallbackStr != null) {
      return parseColor(fallbackStr)
    }
    return Color.Transparent
  }
  if (!clean.startsWith("#")) return Color.Transparent
  return try {
    val hexStr = clean.substring(1)
    if (hexStr.length == 3) {
      val r = hexStr[0]
      val g = hexStr[1]
      val b = hexStr[2]
      val expanded = "$r$r$g$g$b$b"
      val parsed = expanded.toLong(16)
      val alpha = 0xFF000000L
      Color((parsed or alpha).toInt())
    } else {
      val parsed = hexStr.toLong(16)
      if (hexStr.length == 6) {
        val alpha = 0xFF000000L
        Color((parsed or alpha).toInt())
      } else if (hexStr.length == 8) {
        Color(parsed.toInt())
      } else {
        Color.Transparent
      }
    }
  } catch (_: Exception) {
    Color.Transparent
  }
}

/**
 * Builds an [AnnotatedString] directly from the precomputed 8-int-per-span array returned by
 * `UpbTreeBridge.nativeTreeTextSpans` (`[start_utf16, end_utf16, fg_argb, bg_argb, font_size_bits,
 * font_weight, style_flags, run_ref]`).
 */
internal fun remapTransformedUtf16Offset(
  rawText: String,
  rawOffset: Int,
  textTransformCode: Int,
  transformedLen: Int,
): Int {
  if (textTransformCode == 0 || rawOffset <= 0) {
    return rawOffset.coerceIn(0, transformedLen)
  }
  var clampedRaw = rawOffset.coerceIn(0, rawText.length)
  if (clampedRaw >= rawText.length) {
    return transformedLen
  }
  if (
    clampedRaw > 0 &&
      rawText[clampedRaw].isLowSurrogate() &&
      rawText[clampedRaw - 1].isHighSurrogate()
  ) {
    clampedRaw -= 1
  }
  val prefix = rawText.substring(0, clampedRaw)
  val transformedPrefix =
    when (textTransformCode) {
      1 -> prefix.uppercase()
      2 -> prefix.lowercase()
      3 -> com.google.aetherux.render.capitalizeWords(prefix)
      else -> prefix
    }
  return transformedPrefix.length.coerceIn(0, transformedLen)
}

internal fun snapSurrogateStartOutward(text: String, offset: Int): Int {
  val clamped = offset.coerceIn(0, text.length)
  return if (
    clamped > 0 &&
      clamped < text.length &&
      text[clamped].isLowSurrogate() &&
      text[clamped - 1].isHighSurrogate()
  ) {
    clamped - 1
  } else {
    clamped
  }
}

internal fun snapSurrogateEndOutward(text: String, offset: Int): Int {
  val clamped = offset.coerceIn(0, text.length)
  return if (
    clamped > 0 &&
      clamped < text.length &&
      text[clamped].isLowSurrogate() &&
      text[clamped - 1].isHighSurrogate()
  ) {
    clamped + 1
  } else {
    clamped
  }
}

internal fun buildAnnotatedStringFromPackedSpans(
  text: String,
  packedSpans: IntArray,
  rawText: String = text,
  textTransformCode: Int = 0,
): AnnotatedString {
  val totalInts = packedSpans.size
  if (totalInts < com.google.aetherux.render.PACKED_TEXT_SPAN_INTS || text.isEmpty()) {
    return AnnotatedString(text)
  }
  val textLen = text.length
  val needsRemap = textTransformCode != 0 && rawText.isNotEmpty()
  return buildAnnotatedString {
    append(text)
    var offset = 0
    while (offset + com.google.aetherux.render.PACKED_TEXT_SPAN_INTS <= totalInts) {
      val rawStart =
        if (needsRemap) {
          remapTransformedUtf16Offset(rawText, packedSpans[offset], textTransformCode, textLen)
        } else {
          packedSpans[offset].coerceIn(0, textLen)
        }
      val rawEnd =
        if (needsRemap) {
          remapTransformedUtf16Offset(rawText, packedSpans[offset + 1], textTransformCode, textLen)
        } else {
          packedSpans[offset + 1]
        }
      val startIndex = snapSurrogateStartOutward(text, rawStart)
      val endIndex =
        snapSurrogateEndOutward(text, rawEnd.coerceIn(startIndex, textLen))
          .coerceAtLeast(startIndex)
      val fgArgb = packedSpans[offset + 2]
      val bgArgb = packedSpans[offset + 3]
      val fontSizeBits = packedSpans[offset + 4]
      val weight = packedSpans[offset + 5]
      val flags = packedSpans[offset + 6]
      offset += com.google.aetherux.render.PACKED_TEXT_SPAN_INTS

      if (startIndex >= endIndex) continue

      val fgColor =
        if (fgArgb != 0) {
          Color(fgArgb)
        } else if ((flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_LINK) != 0) {
          Color(0xFF1A73E8)
        } else {
          Color.Unspecified
        }
      // A rounded background and a dotted / dashed / double / wavy line are drawn by the rich
      // text path (RichText.kt) from the layout's line geometry, not by the span.
      val decorationStyle =
        (flags ushr com.google.aetherux.render.PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT) and
          com.google.aetherux.render.PACKED_TEXT_SPAN_DECORATION_STYLE_MASK
      val roundedBg = (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_ROUNDED_BG) != 0
      val bgColor =
        if (roundedBg) {
          Color.Unspecified
        } else if (bgArgb != 0) {
          Color(bgArgb)
        } else if ((flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0) {
          Color(0x1F80868B)
        } else {
          Color.Unspecified
        }
      val fontSize =
        when {
          fontSizeBits != 0 -> Float.fromBits(fontSizeBits).sp
          (flags and
            (com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_SUB or
              com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_SUP)) != 0 ->
            androidx.compose.ui.unit.TextUnit(0.8f, androidx.compose.ui.unit.TextUnitType.Em)
          (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_SMALL) != 0 ->
            androidx.compose.ui.unit.TextUnit(0.85f, androidx.compose.ui.unit.TextUnitType.Em)
          (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0 ->
            androidx.compose.ui.unit.TextUnit(0.88f, androidx.compose.ui.unit.TextUnitType.Em)
          else -> androidx.compose.ui.unit.TextUnit.Unspecified
        }
      val fontWeight =
        when {
          weight > 0 -> FontWeight(weight)
          (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_BOLD) != 0 -> FontWeight.Bold
          else -> null
        }
      val fontStyle =
        if ((flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_ITALIC) != 0) {
          FontStyle.Italic
        } else {
          null
        }
      val fontFamily =
        if (
          (flags and
            (com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_MONOSPACE or
              com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_CODE_PILL)) != 0
        ) {
          androidx.compose.ui.text.font.FontFamily.Monospace
        } else {
          null
        }
      val hasUnderline = (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_UNDERLINE) != 0
      val hasStrike =
        (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0
      val textDecoration =
        when {
          decorationStyle > 1 -> null
          hasUnderline && hasStrike ->
            TextDecoration.combine(listOf(TextDecoration.Underline, TextDecoration.LineThrough))
          hasUnderline -> TextDecoration.Underline
          hasStrike -> TextDecoration.LineThrough
          else -> null
        }
      val baselineShift =
        when {
          (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_SUP) != 0 ->
            androidx.compose.ui.text.style.BaselineShift.Superscript
          (flags and com.google.aetherux.render.PACKED_TEXT_SPAN_FLAG_SUB) != 0 ->
            androidx.compose.ui.text.style.BaselineShift.Subscript
          else -> null
        }

      addStyle(
        SpanStyle(
          color = fgColor,
          background = bgColor,
          fontSize = fontSize,
          fontWeight = fontWeight,
          fontStyle = fontStyle,
          fontFamily = fontFamily,
          textDecoration = textDecoration,
          baselineShift = baselineShift,
        ),
        startIndex,
        endIndex,
      )
    }
  }
}

fun resolveContentScale(contentMode: String?): androidx.compose.ui.layout.ContentScale {
  return when (contentMode?.trim()?.lowercase()?.replace("-", "")?.replace("_", "")) {
    "cover",
    "crop",
    "aspectfill",
    "centercrop" -> androidx.compose.ui.layout.ContentScale.Crop
    "contain",
    "fit",
    "aspectfit",
    "centerinside" -> androidx.compose.ui.layout.ContentScale.Fit
    "fill",
    "scaletofill" -> androidx.compose.ui.layout.ContentScale.FillBounds
    "inside" -> androidx.compose.ui.layout.ContentScale.Inside
    "none" -> androidx.compose.ui.layout.ContentScale.None
    else -> androidx.compose.ui.layout.ContentScale.Fit // Default
  }
}

fun resolveThemeSize(
  sizeStr: String?,
  viewportState: AetherHostState,
): androidx.compose.ui.unit.Dp? {
  if (sizeStr == null) return null
  val clean = sizeStr.trim()
  if (clean.startsWith("var(")) {
    val varName = clean.substringAfter("var(").substringBefore(")")
    val resolved = viewportState.getThemeVariable(varName)
    if (resolved != null) {
      val cleanResolved = resolved.trim()
      val numStr =
        if (cleanResolved.endsWith("px") || cleanResolved.endsWith("dp")) {
          cleanResolved.substring(0, cleanResolved.length - 2).trim()
        } else {
          cleanResolved
        }
      return numStr.toFloatOrNull()?.dp
    }

    // Fallback to standard spacing if not customized
    if (varName.startsWith("--space-")) {
      val num = varName.substringAfter("--space-").toIntOrNull()
      if (num != null) return (num * 4).dp
    }
    if (varName.startsWith("--sys-spacing-")) {
      val token = varName.substringAfter("--sys-spacing-")
      return when (token) {
        "xxs" -> 2.dp
        "xs" -> 4.dp
        "small" -> 8.dp
        "medium" -> 16.dp
        "large" -> 24.dp
        "xl" -> 32.dp
        "xxl" -> 48.dp
        else -> 0.dp
      }
    }
  }
  return parseSize(clean)
}

@Composable
fun resolveThemeSize(sizeStr: String?): androidx.compose.ui.unit.Dp? {
  return resolveThemeSize(sizeStr, LocalViewportState.current)
}

object Telemetry {
  @Volatile private var activeAdapter: TelemetryAdapter? = null

  /**
   * Whether `logImpression` and `logClick` dispatch to [activeAdapter] asynchronously on a
   * single-thread background daemon executor (`aether-telemetry`) rather than synchronously on the
   * UI thread. Ordering of impressions and clicks is preserved by the single-thread FIFO queue.
   */
  @Volatile var asyncDispatch: Boolean = true

  private val executor =
    java.util.concurrent.Executors.newSingleThreadExecutor { runnable ->
      Thread(runnable, "aether-telemetry").apply { isDaemon = true }
    }

  fun register(adapter: TelemetryAdapter) {
    activeAdapter = adapter
  }

  fun getAdapter(): TelemetryAdapter? = activeAdapter

  internal fun clearForTest() {
    activeAdapter = null
  }

  /** Blocks until all queued async telemetry callbacks have completed. */
  fun flushForTest() {
    try {
      executor.submit {}.get(5, java.util.concurrent.TimeUnit.SECONDS)
    } catch (_: Exception) {}
  }

  fun logImpression(
    elementId: String,
    metadata: Map<String, String>,
    payload: ByteArray? = null,
  ): TelemetryEvent =
    dispatch(
      elementId = elementId,
      actionType = "IMPRESSION",
      metadata = metadata,
      payload = payload,
    )

  fun logClick(
    elementId: String,
    metadata: Map<String, String>,
    payload: ByteArray? = null,
  ): TelemetryEvent =
    dispatch(
      elementId = elementId,
      actionType = metadata["actionType"] ?: "CLICK",
      metadata = metadata,
      payload = payload,
    )

  fun logInteraction(
    elementId: String,
    actionType: String,
    metadata: Map<String, String>,
    payload: ByteArray? = null,
  ): TelemetryEvent {
    val enriched =
      if (metadata["actionType"] == actionType) metadata
      else metadata + ("actionType" to actionType)
    return dispatch(
      elementId = elementId,
      actionType = actionType,
      metadata = enriched,
      payload = payload,
    )
  }

  /**
   * Constructs a canonical [TelemetryEvent] from [elementId], [actionType], [metadata], and
   * [payload] without dispatching to [activeAdapter].
   */
  fun createEvent(
    elementId: String,
    actionType: String,
    metadata: Map<String, String>,
    payload: ByteArray? = null,
  ): TelemetryEvent =
    TelemetryEvent(
      elementId = elementId,
      parentElementId = metadata["parentElementId"]?.takeIf { it.isNotEmpty() },
      siblingIndex = metadata["siblingIndex"]?.toIntOrNull() ?: -1,
      actionType = actionType,
      metadata = metadata,
      payload = payload,
    )

  private fun dispatch(
    elementId: String,
    actionType: String,
    metadata: Map<String, String>,
    payload: ByteArray?,
  ): TelemetryEvent {
    val event =
      createEvent(
        elementId = elementId,
        actionType = actionType,
        metadata = metadata,
        payload = payload,
      )
    val adapter = activeAdapter ?: return event
    if (asyncDispatch) {
      executor.execute { adapter.onTelemetryEvent(event) }
    } else {
      adapter.onTelemetryEvent(event)
    }
    return event
  }

  internal fun logRenderStart(surfaceId: String) {
    activeAdapter?.onRenderStart(surfaceId)
  }

  internal fun logRenderComplete(surfaceId: String, durationMs: Long, success: Boolean) {
    activeAdapter?.onRenderComplete(surfaceId, durationMs, success)
  }

  fun logExperimentExposure(studyId: String, arm: String, layoutFingerprint: String? = null) {
    activeAdapter?.onExperimentExposure(studyId, arm, layoutFingerprint)
  }
}

/**
 * Measures render latency from the start of layout application (`applySerializedLayout` or canvas
 * composition) through initial frame completion, reporting through [Telemetry].
 */
object RenderTelemetry {
  private val pendingStartNs = java.util.concurrent.ConcurrentHashMap<String, Long>()
  private val completedDurationUs = java.util.concurrent.ConcurrentHashMap<String, Long>()

  /**
   * Opens a render timing window for [surfaceId] at [startNanoTime] (defaults to
   * [System.nanoTime]). When [overwrite] is `false`, an existing open window for [surfaceId] is
   * preserved.
   */
  fun begin(surfaceId: String, startNanoTime: Long = System.nanoTime(), overwrite: Boolean = true) {
    val started =
      if (overwrite) {
        pendingStartNs[surfaceId] = startNanoTime
        true
      } else {
        pendingStartNs.putIfAbsent(surfaceId, startNanoTime) == null
      }
    if (started) {
      Telemetry.logRenderStart(surfaceId)
    }
  }

  /**
   * Closes the render timing window for [surfaceId], stores the microsecond duration, and reports
   * rounded milliseconds (`>= 1` when elapsed > 0) to [Telemetry].
   */
  fun complete(surfaceId: String, success: Boolean = true): Long? {
    val endNs = System.nanoTime()
    val startNs = pendingStartNs.remove(surfaceId) ?: return null
    val elapsedNs = (endNs - startNs).coerceAtLeast(0L)
    val durationUs = elapsedNs / 1_000L
    completedDurationUs[surfaceId] = durationUs
    val durationMs =
      if (elapsedNs > 0L) ((elapsedNs + 500_000L) / 1_000_000L).coerceAtLeast(1L) else 0L
    Telemetry.logRenderComplete(surfaceId, durationMs = durationMs, success = success)
    return durationUs
  }

  /** Most recently completed render duration in microseconds for [surfaceId]. */
  fun lastDurationUs(surfaceId: String): Long? = completedDurationUs[surfaceId]

  /** Clears pending and completed measurements. */
  fun reset() {
    pendingStartNs.clear()
    completedDurationUs.clear()
  }
}

fun parseSize(sizeStr: String?): androidx.compose.ui.unit.Dp? {
  if (sizeStr == null) return null
  val clean = sizeStr.trim().lowercase()
  if (clean.isEmpty()) return null

  if (clean.endsWith("rem")) {
    val multiplier = clean.removeSuffix("rem").trim().toFloatOrNull() ?: 1f
    return (16f * multiplier).dp
  }

  val numStr =
    if (clean.endsWith("px") || clean.endsWith("dp")) {
      clean.substring(0, clean.length - 2).trim()
    } else {
      clean
    }
  return numStr.toFloatOrNull()?.dp
}

/**
 * Structured UI telemetry event carrying hierarchical node context, string metadata, and optional
 * opaque binary [payload] (`UINode.logging_payload`).
 */
data class TelemetryEvent(
  val elementId: String,
  /** Element ID of the nearest logged ancestor in the UINode tree, or null if top-level. */
  val parentElementId: String? = null,
  /** 0-based index of this node among logged children of [parentElementId] (-1 if unknown). */
  val siblingIndex: Int = -1,
  /**
   * Event category: "IMPRESSION", "CLICK", "LONG_PRESS", "DOUBLE_TAP", "VISIBILITY_ENTER",
   * "VISIBILITY_EXIT".
   */
  val actionType: String = "IMPRESSION",
  /**
   * Author-supplied string metadata (`ve`, `trackingType`, `trackingDescription`, `data-*`,
   * `component_props`).
   */
  val metadata: Map<String, String> = emptyMap(),
  /** Opaque binary payload from `UINode.logging_payload`, or null when unset. */
  val payload: ByteArray? = null,
) {
  override fun equals(other: Any?): Boolean {
    if (this === other) return true
    if (other !is TelemetryEvent) return false
    return elementId == other.elementId &&
      parentElementId == other.parentElementId &&
      siblingIndex == other.siblingIndex &&
      actionType == other.actionType &&
      metadata == other.metadata &&
      (payload contentEquals other.payload)
  }

  override fun hashCode(): Int {
    var result = elementId.hashCode()
    result = 31 * result + (parentElementId?.hashCode() ?: 0)
    result = 31 * result + siblingIndex
    result = 31 * result + actionType.hashCode()
    result = 31 * result + metadata.hashCode()
    result = 31 * result + (payload?.contentHashCode() ?: 0)
    return result
  }
}

/**
 * Optional decoder that transforms raw `UINode.logging_payload` bytes into a host-specific typed
 * model [T] (e.g., Search's `SearchLoggingData` / `RenderedTemplateLog`, or OpenTelemetry
 * attributes).
 */
fun interface TelemetryPayloadCodec<T> {
  fun decode(bytes: ByteArray): T?
}

/**
 * Shared telemetry adapter interface that the host app implements to capture AetherUX UI events.
 */
interface TelemetryAdapter {
  fun onElementImpression(elementId: String, metadata: Map<String, String>)

  fun onElementClick(elementId: String, metadata: Map<String, String>)

  /**
   * Rich telemetry callback receiving the full [TelemetryEvent] including [TelemetryEvent.payload],
   * [TelemetryEvent.parentElementId], and [TelemetryEvent.siblingIndex].
   *
   * Default implementation delegates to [onElementImpression] / [onElementClick] for backward
   * compatibility with simple string-map adapters.
   */
  fun onTelemetryEvent(event: TelemetryEvent) {
    if (event.actionType == "IMPRESSION" || event.actionType == "VISIBILITY_ENTER") {
      onElementImpression(event.elementId, event.metadata)
    } else {
      onElementClick(event.elementId, event.metadata)
    }
  }

  fun onRenderStart(surfaceId: String)

  fun onRenderComplete(surfaceId: String, durationMs: Long, success: Boolean)

  fun onExperimentExposure(studyId: String, arm: String, layoutFingerprint: String? = null) {}
}

/**
 * Base [TelemetryAdapter] that automatically decodes [TelemetryEvent.payload] using [codec] on the
 * telemetry dispatch thread before invoking [onTypedTelemetryEvent].
 */
abstract class TypedTelemetryAdapter<T>(private val codec: TelemetryPayloadCodec<T>) :
  TelemetryAdapter {
  abstract fun onTypedTelemetryEvent(event: TelemetryEvent, decodedPayload: T?)

  override fun onTelemetryEvent(event: TelemetryEvent) {
    val decoded = event.payload?.takeIf { it.isNotEmpty() }?.let { codec.decode(it) }
    onTypedTelemetryEvent(event, decoded)
  }

  override fun onElementImpression(elementId: String, metadata: Map<String, String>) {}

  override fun onElementClick(elementId: String, metadata: Map<String, String>) {}

  override fun onRenderStart(surfaceId: String) {}

  override fun onRenderComplete(surfaceId: String, durationMs: Long, success: Boolean) {}
}

/** Shared interface for hardware camera capture and QR code scanning. */
data class CameraOptions(
  val facing: String = "default",
  val quality: Float = 0.85f,
  val allowEditing: Boolean = true,
)

/**
 * The outcome of a camera request (STATE_SEMANTICS.md §19): the value, or a failure whose
 * [Failure.message] is [CameraResult.CANCELLED] when the user dismissed the camera and anything
 * else (no camera, permission denied, unsupported) otherwise.
 */
sealed class CameraResult {
  data class Success(val value: String) : CameraResult()

  data class Failure(val message: String) : CameraResult()

  companion object {
    /** The message of a user dismissal, the same on every platform. */
    const val CANCELLED = "Cancelled"
    /** No camera adapter is installed. */
    const val UNAVAILABLE = "CameraUnavailable"
    /** `REQUEST_PERMISSION` was denied. */
    const val PERMISSION_DENIED = "PermissionDenied"

    /** A result of the `(String?)` callbacks: `null` or empty is a dismissal. */
    fun of(value: String?): CameraResult =
      if (value.isNullOrEmpty()) Failure(CANCELLED) else Success(value)
  }
}

interface CameraAdapter {
  fun scanQrCode(options: CameraOptions, onResult: (String?) -> Unit)

  fun capturePhoto(options: CameraOptions, onResult: (String?) -> Unit)

  fun pickImage(options: CameraOptions, onResult: (String?) -> Unit) {
    onResult(null)
  }

  fun requestPermission(onResult: (Boolean) -> Unit) {
    onResult(false)
  }

  /**
   * [scanQrCode] with the failure's message. An adapter that can tell a dismissal from an error
   * overrides this; the default reports every `null` as a dismissal.
   */
  fun scanQrCodeResult(options: CameraOptions, onResult: (CameraResult) -> Unit) {
    scanQrCode(options) { onResult(CameraResult.of(it)) }
  }

  /** [capturePhoto] with the failure's message; see [scanQrCodeResult]. */
  fun capturePhotoResult(options: CameraOptions, onResult: (CameraResult) -> Unit) {
    capturePhoto(options) { onResult(CameraResult.of(it)) }
  }

  /** [pickImage] with the failure's message; see [scanQrCodeResult]. */
  fun pickImageResult(options: CameraOptions, onResult: (CameraResult) -> Unit) {
    pickImage(options) { onResult(CameraResult.of(it)) }
  }
}

/**
 * The system camera module: the system QR scanner behind `scan_qr`. Its implementation
 * (`sdk/scanner/`, built by Gradle with Google's code scanner) is loaded by class name, so the SDK
 * also builds without Play services; without it a scan reports [CameraResult.UNAVAILABLE].
 */
interface SystemCameraModule {
  /** The adapter [DeviceHardware] uses when the host installs none. */
  fun cameraAdapter(context: android.content.Context): CameraAdapter

  companion object {
    /** The implementation class `DeviceHardware` loads. */
    const val IMPLEMENTATION = "com.google.aetherux.scanner.AetherScannerModule"
  }
}

/**
 * The optional viewfinder module (`viewfinder/`, CameraX and ML Kit): live `CAMERA_VIEW` previews
 * that read barcodes, and the full-screen scanner one-shot scans fall back to where Google's code
 * scanner cannot run. The scaffolder stages it only into apps that read barcodes from a viewfinder
 * (or ask for it); without it `CAMERA_VIEW` draws a black box.
 */
interface ViewfinderModule {
  /**
   * A live preview bound to [lifecycleOwner], asking for the camera permission if needed.
   * [onBarcode] gets `(payload, type)` on the main thread for each code it recognizes, the same
   * payload again only after a pause.
   */
  fun createViewfinder(
    context: android.content.Context,
    lifecycleOwner: androidx.lifecycle.LifecycleOwner,
    front: Boolean,
    onBarcode: ((String, String) -> Unit)?,
  ): android.view.View

  /** Stops the camera behind a view [createViewfinder] returned. */
  fun releaseViewfinder(view: android.view.View)

  /** A full-screen one-shot QR scan. */
  fun scan(context: android.content.Context, front: Boolean, onResult: (CameraResult) -> Unit)

  companion object {
    /** The implementation class `DeviceHardware` loads. */
    const val IMPLEMENTATION = "com.google.aetherux.viewfinder.AetherViewfinderModule"
  }
}

object DeviceHardware {
  /**
   * The host's camera adapter. Without one, the system camera module's adapter (the system QR
   * scanner) answers once [installSystemCamera] has run.
   */
  var cameraAdapter: CameraAdapter? = null
    get() = field ?: systemCameraAdapter

  @Volatile private var systemCameraAdapter: CameraAdapter? = null

  /** The system camera module, or `null` when the build does not include it. */
  val systemCameraModule: SystemCameraModule? by lazy {
    loadModule<SystemCameraModule>(SystemCameraModule.IMPLEMENTATION)
  }

  /** The viewfinder module, or `null` when the app does not link it. */
  val viewfinderModule: ViewfinderModule? by lazy {
    loadModule<ViewfinderModule>(ViewfinderModule.IMPLEMENTATION)
  }

  private inline fun <reified T> loadModule(className: String): T? =
    try {
      Class.forName(className).getDeclaredConstructor().newInstance() as? T
    } catch (e: ReflectiveOperationException) {
      null
    } catch (e: LinkageError) {
      Log.w("$className unavailable: ${e.message}")
      null
    }

  /** Makes the system camera module's adapter the fallback; `AetherHost` calls it. Idempotent. */
  fun installSystemCamera(context: android.content.Context) {
    if (systemCameraAdapter != null) return
    systemCameraAdapter = systemCameraModule?.cameraAdapter(context.applicationContext)
  }

  fun scanQrCode(options: CameraOptions, onResult: (String?) -> Unit) {
    val adapter = cameraAdapter
    if (adapter != null) {
      adapter.scanQrCode(options, onResult)
    } else {
      onResult(null)
    }
  }

  fun scanQrCode(onResult: (String?) -> Unit) {
    scanQrCode(CameraOptions(), onResult)
  }

  fun capturePhoto(options: CameraOptions, onResult: (String?) -> Unit) {
    val adapter = cameraAdapter
    if (adapter != null) {
      adapter.capturePhoto(options, onResult)
    } else {
      onResult(null)
    }
  }

  fun capturePhoto(onResult: (String?) -> Unit) {
    capturePhoto(CameraOptions(), onResult)
  }

  fun pickImage(options: CameraOptions = CameraOptions(), onResult: (String?) -> Unit) {
    val adapter = cameraAdapter
    if (adapter != null) {
      adapter.pickImage(options, onResult)
    } else {
      onResult(null)
    }
  }

  fun requestPermission(onResult: (Boolean) -> Unit) {
    val adapter = cameraAdapter
    if (adapter != null) {
      adapter.requestPermission(onResult)
    } else {
      onResult(false)
    }
  }

  /**
   * Runs one camera request (`scan_qr`, `capture_photo` or `pick_image`) and reports its
   * [CameraResult]. Without an installed adapter the result is a [CameraResult.UNAVAILABLE]
   * failure, which is not a dismissal.
   */
  fun cameraRequest(action: String, options: CameraOptions, onResult: (CameraResult) -> Unit) {
    val adapter = cameraAdapter
    if (adapter == null) {
      onResult(CameraResult.Failure(CameraResult.UNAVAILABLE))
      return
    }
    when (action) {
      "capture_photo" -> adapter.capturePhotoResult(options, onResult)
      "pick_image" -> adapter.pickImageResult(options, onResult)
      else -> adapter.scanQrCodeResult(options, onResult)
    }
  }

  /**
   * Host-supplied file picker. `null` means the host never installed one, which is reported to the
   * script as an error rather than as an empty selection -- "no picker exists" and "the user picked
   * nothing" are different outcomes and scripts branch on them differently.
   */
  var filePickerAdapter: FilePickerAdapter? = null

  /**
   * Presents the host's file picker.
   *
   * Passes `null` to [onResult] when no adapter is installed, mirroring how the camera forwarders
   * degrade, and an empty list when the user cancelled.
   */
  fun showFilePicker(
    options: FilePickerOptions = FilePickerOptions(),
    onResult: (List<PickedFile>?) -> Unit,
  ) {
    val adapter = filePickerAdapter
    if (adapter != null) {
      adapter.showFilePicker(options, onResult)
    } else {
      onResult(null)
    }
  }
}

// ---------------------------------------------------------------------------
// File picking
// ---------------------------------------------------------------------------

/**
 * One file chosen by the user.
 *
 * [uri] is a string rather than an `android.net.Uri` so it crosses into the JS runtime unchanged;
 * [name] is the display name a script would put in a list row.
 */
data class PickedFile(val uri: String, val name: String)

/**
 * Options forwarded from `aether.device.showFilePicker(options)`.
 *
 * Field names track `client/web/runtime/aether.d.ts` (`FilePickerOptions`), which is the contract
 * script authors actually see.
 */
data class FilePickerOptions(
  /** MIME types to restrict the picker to. Empty means "any file". */
  val mimeTypes: List<String> = emptyList(),
  val multiple: Boolean = false,
)

/**
 * Host-supplied document picker.
 *
 * Deliberately takes no `Context`, `Activity` or launcher: like [CameraAdapter], the host owns
 * presentation. That is what keeps the SDK side unit-testable with no Activity, and it is why the
 * SDK ships [ActivityResultFilePickerAdapter] as a *separate, opt-in* implementation rather than
 * wiring the activity-result APIs directly into the plugin dispatcher.
 *
 * [onResult] distinguishes three outcomes, and callers rely on all three:
 * - `null` -- the picker could not be presented at all.
 * - empty list -- the user cancelled. Not an error.
 * - non-empty -- the user's selection.
 */
interface FilePickerAdapter {
  fun showFilePicker(options: FilePickerOptions, onResult: (List<PickedFile>?) -> Unit)
}

/**
 * Production [FilePickerAdapter] backed by `ActivityResultContracts.OpenDocument`.
 *
 * Install from the host activity's `onCreate`:
 * ```kotlin
 * class MainActivity : ComponentActivity() {
 *   override fun onCreate(savedInstanceState: Bundle?) {
 *     super.onCreate(savedInstanceState)
 *     DeviceHardware.filePickerAdapter = ActivityResultFilePickerAdapter(this)
 *     ...
 *   }
 * }
 * ```
 *
 * **Construct it in `onCreate`, not lazily.** `registerForActivityResult` throws once the activity
 * is STARTED, because the result callback has to be re-registrable across a process death that
 * happens while the picker is in the foreground. Building this adapter on first use -- the obvious
 * lazy approach -- crashes exactly when a user first taps the button. A host that genuinely cannot
 * register during `onCreate` should call `activity.activityResultRegistry.register(key, contract,
 * callback)` directly, which carries no lifecycle restriction, and unregister it itself.
 *
 * Uses `OpenDocument`, not `GetContent`: `OpenDocument` returns a persistable URI backed by the
 * storage access framework, whereas `GetContent` can hand back a URI that expires as soon as the
 * providing app is killed, which a script holding it would have no way to detect.
 */
class ActivityResultFilePickerAdapter(activity: androidx.activity.ComponentActivity) :
  FilePickerAdapter {

  /**
   * The in-flight request's callback. The activity-result API gives exactly one answer per launch,
   * and this is nulled before invoking so a callback can never fire twice -- which on the JS side
   * would mean settling an already settled promise.
   */
  private var pending: ((List<PickedFile>?) -> Unit)? = null
  private val resolver = activity.contentResolver

  private val singleLauncher =
    activity.registerForActivityResult(
      androidx.activity.result.contract.ActivityResultContracts.OpenDocument()
    ) { uri ->
      finish(if (uri == null) emptyList() else listOf(toPickedFile(uri)))
    }

  private val multipleLauncher =
    activity.registerForActivityResult(
      androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments()
    ) { uris ->
      finish(uris.orEmpty().map { toPickedFile(it) })
    }

  override fun showFilePicker(options: FilePickerOptions, onResult: (List<PickedFile>?) -> Unit) {
    if (pending != null) {
      // A second picker cannot be launched over the first, and silently dropping this request
      // would leave its promise pending forever.
      Log.w("A file picker is already open; rejecting the new call.")
      onResult(null)
      return
    }
    // An empty filter array shows nothing at all, so absent/empty means "any file".
    val mimeTypes = options.mimeTypes.ifEmpty { listOf("*/*") }.toTypedArray()
    pending = onResult
    try {
      if (options.multiple) {
        multipleLauncher.launch(mimeTypes)
      } else {
        singleLauncher.launch(mimeTypes)
      }
    } catch (e: Exception) {
      // No activity can handle the intent, e.g. a stripped-down device image.
      Log.w("Failed to launch the file picker: ${e.message}")
      finish(null)
    }
  }

  private fun finish(files: List<PickedFile>?) {
    val callback = pending
    pending = null
    callback?.invoke(files)
  }

  /**
   * Resolves a content URI to a display name.
   *
   * The URI's last path segment is a provider-internal document id such as `msf:1000000042`, not
   * something to show a user, so the display name is queried and only then falls back.
   */
  private fun toPickedFile(uri: android.net.Uri): PickedFile {
    var name = uri.lastPathSegment ?: "file"
    try {
      resolver
        .query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { cursor ->
          if (cursor.moveToFirst() && cursor.columnCount > 0) {
            cursor.getString(0)?.let { name = it }
          }
        }
    } catch (e: Exception) {
      Log.w("Could not resolve the picked file's display name: ${e.message}")
    }
    return PickedFile(uri = uri.toString(), name = name)
  }
}
