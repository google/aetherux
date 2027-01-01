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

import android.graphics.BitmapFactory
import android.view.ViewGroup
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.absoluteOffset
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.google.aetherux.adapter.DeviceHardware
import com.google.aetherux.adapter.PlatformAdapterRegistry
import com.google.aetherux.adapter.resolveContentScale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Resolves Aether icon names to the Material glyph Android draws, through the shared icon table
 * (`core/styles/icons.json`) in core: `sys.icon.*` token overrides first, then the table's semantic
 * names, aliases and glyph values, then its Material column. There is no Android copy of the table.
 *
 * Glyphs: every catalog icon draws its Material glyph from [CatalogIconPaths], generated from the
 * catalog and the Material Icons font (outline aliases such as `favorite_border` draw their outline
 * glyph, and `delete` / `settings` Material's outlined one); a name outside the catalog (a raw
 * `material:` name the compilers warn about, AE1093) draws as text. Until a variable icon font
 * lands:
 * - the app's icon family (`icon-style.family`, `DirectJniBridge.nativeResolveIconFamily`) is not
 *   read: the baseline paths have no corner-style variants;
 * - the node's font weight is not applied: a filled path has no stroke to thicken, and Aether does
 *   not fake one.
 */
object SemanticIcons {
  /**
   * An icon name resolved through core: the Material glyph it draws with ([material], empty for an
   * `sf:` name) and the table's `aether_common::icons` flags ([flags]).
   */
  class ResolvedIcon(val material: String, val flags: Int) {
    /** The table flips the Material glyph in right-to-left layouts. */
    val mirrorsInRtl: Boolean
      get() = flags and DirectJniBridge.ICON_FLAG_MIRROR_RTL != 0

    /** The name is an outline alias (`favorite_border`): an UNSPECIFIED fill draws the outline. */
    val impliesOutline: Boolean
      get() = flags and DirectJniBridge.ICON_FLAG_IMPLIES_OUTLINE != 0
  }

  /**
   * False once a core call has failed (JVM tests without the library): `DirectJniBridge`'s
   * `<clinit>` load failure is permanent, so later lookups skip the throw and use the fallback.
   */
  @Volatile private var coreAvailable = true

  /** Lookups for [cacheGeneration], keyed by the trimmed raw name. Cleared on a token reload. */
  private val cache = java.util.concurrent.ConcurrentHashMap<String, ResolvedIcon>()
  @Volatile private var cacheGeneration = Long.MIN_VALUE

  /** Bound for [cache]: icon names are a small set, but a bound name can be any string. */
  private const val MAX_CACHED_ICONS = 512

  private val EMPTY_ICON = ResolvedIcon("", 0)

  /**
   * [name] (a semantic name, alias, glyph name, `material:<name>`, `sf:<name>`, or a `sys.icon.*`
   * token reference) resolved through core, with `sys.icon.*` overrides applied. Cached per token
   * generation (`nativeTokensGeneration`), so an icon costs one primitive JNI call per composition
   * instead of two string round-trips. Without core, [unresolvedIconName] with no flags.
   */
  @JvmStatic
  fun resolve(name: String): ResolvedIcon {
    val trimmed = name.trim()
    if (trimmed.isEmpty()) return EMPTY_ICON
    if (coreAvailable) {
      try {
        val generation = DirectJniBridge.nativeTokensGeneration()
        if (generation != cacheGeneration) {
          cache.clear()
          cacheGeneration = generation
        }
        cache[trimmed]?.let {
          return it
        }
        val resolved =
          ResolvedIcon(
            DirectJniBridge.nativeResolveMaterialIcon(trimmed),
            DirectJniBridge.nativeIconFlags(trimmed),
          )
        if (cache.size < MAX_CACHED_ICONS) cache[trimmed] = resolved
        return resolved
      } catch (_: Throwable) {
        coreAvailable = false
      }
    }
    return ResolvedIcon(unresolvedIconName(trimmed), 0)
  }

  /**
   * The Material name [name] draws with ([resolve]'s [ResolvedIcon.material]); empty for an `sf:`
   * name, which has no Material glyph. An unknown name comes back as written. Without the core
   * library (JVM tests) the token spelling is stripped and the name passes through, so no second
   * alias table is kept here.
   */
  @JvmStatic fun resolveIconName(name: String): String = resolve(name).material

  /** [resolveIconName] without core: the bare name, `material:`/`sf:` honoured. */
  @JvmStatic
  fun unresolvedIconName(trimmed: String): String {
    val unwrapped =
      when {
        trimmed.startsWith("var(") && trimmed.endsWith(")") ->
          trimmed.substring(4, trimmed.length - 1).substringBefore(',').trim()
        trimmed.startsWith("$") -> trimmed.substring(1)
        else -> trimmed
      }
    val key =
      when {
        unwrapped.startsWith("--sys-icon-") -> unwrapped.removePrefix("--sys-icon-")
        unwrapped.startsWith("sys-icon-") -> unwrapped.removePrefix("sys-icon-")
        unwrapped.startsWith("sys.icon.") -> unwrapped.removePrefix("sys.icon.")
        else -> unwrapped
      }
    return when {
      key.startsWith("sf:") -> ""
      key.startsWith("material:") -> key.removePrefix("material:")
      else -> key
    }
  }

  /**
   * Whether the table flips [name]'s Material glyph in right-to-left layouts (false without core).
   */
  @JvmStatic fun mirrorsInRtl(name: String): Boolean = resolve(name).mirrorsInRtl

  /**
   * Material's outlined glyph, for the built-in names whose outline differs from the baseline: an
   * `OUTLINE` icon draws it, and `FILLED`/`UNSPECIFIED` the baseline (Material's filled) glyph.
   */
  @JvmStatic
  fun resolveOutlineSvgPath(iconName: String): String? =
    when (iconName) {
      "delete" ->
        "M16 9v10H8V9h8m-1.5-6h-5l-1 1H5v2h14V4h-3.5l-1-1zM18 7H6v12c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7z"
      "settings" ->
        "M19.43 12.98c.04-.32.07-.64.07-.98 0-.34-.03-.66-.07-.98l2.11-1.65c.19-.15.24-.42.12-.64l-2-3.46c-.09-.16-.26-.25-.44-.25-.06 0-.12.01-.17.03l-2.49 1c-.52-.4-1.08-.73-1.69-.98l-.38-2.65C14.46 2.18 14.25 2 14 2h-4c-.25 0-.46.18-.49.42l-.38 2.65c-.61.25-1.17.59-1.69.98l-2.49-1c-.06-.02-.12-.03-.18-.03-.17 0-.34.09-.43.25l-2 3.46c-.13.22-.07.49.12.64l2.11 1.65c-.04.32-.07.65-.07.98 0 .33.03.66.07.98l-2.11 1.65c-.19.15-.24.42-.12.64l2 3.46c.09.16.26.25.44.25.06 0 .12-.01.17-.03l2.49-1c.52.4 1.08.73 1.69.98l.38 2.65c.03.24.24.42.49.42h4c.25 0 .46-.18.49-.42l.38-2.65c.61-.25 1.17-.59 1.69-.98l2.49 1c.06.02.12.03.18.03.17 0 .34-.09.43-.25l2-3.46c.12-.22.07-.49-.12-.64l-2.11-1.65zm-1.98-1.71c.04.31.05.52.05.73 0 .21-.02.43-.05.73l-.14 1.13.89.7 1.08.84-.7 1.21-1.27-.51-1.04-.42-.9.68c-.43.32-.84.56-1.25.73l-1.06.43-.16 1.13-.2 1.35h-1.4l-.19-1.35-.16-1.13-1.06-.43c-.43-.18-.83-.41-1.23-.71l-.91-.7-1.06.43-1.27.51-.7-1.21 1.08-.84.89-.7-.14-1.13c-.03-.31-.05-.54-.05-.74s.02-.43.05-.73l.14-1.13-.89-.7-1.08-.84.7-1.21 1.27.51 1.04.42.9-.68c.43-.32.84-.56 1.25-.73l1.06-.43.16-1.13.2-1.35h1.39l.19 1.35.16 1.13 1.06.43c.43.18.83.41 1.23.71l.91.7 1.06-.43 1.27-.51.7 1.21-1.07.85-.89.7.14 1.13zM12 8c-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4-1.79-4-4-4zm0 6c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2z"
      else -> CatalogIconPaths.outline(iconName)
    }

  /**
   * The baseline (filled) Material path for catalog icon [iconName] (a Material name, as [resolve]
   * returns), from the generated [CatalogIconPaths]; null for a name outside the catalog.
   */
  @JvmStatic fun resolveSvgPath(iconName: String): String? = CatalogIconPaths.filled(iconName)

  /** One parsed vector path in a [BundleGlyph]. */
  class BundlePath(
    val d: String,
    val path: Path,
    val evenOdd: Boolean,
    val argb: Int,
    val opacity: Float,
  )

  /** Pre-parsed multi-path glyph resolved from `IconBundle`. */
  class BundleGlyph(
    val viewBoxMinX: Float,
    val viewBoxMinY: Float,
    val viewBoxW: Float,
    val viewBoxH: Float,
    val mirrorRtl: Boolean,
    val paths: List<BundlePath>,
  )

  private class RawIconPath(val d: String, val evenOdd: Boolean, val argb: Int, val opacity: Float)

  private class RawIconGlyph(
    val name: String,
    val fillNumber: Int,
    val weight: Int,
    val viewBox: String,
    val mirrorRtl: Boolean,
    val platforms: IntArray,
    val paths: List<RawIconPath>,
  )

  private val bundleCache = java.util.concurrent.ConcurrentHashMap<String, OptionalBundleGlyph>()
  @Volatile private var bundleCacheKeyGen = Long.MIN_VALUE
  @Volatile private var jvmFallbackGlyphs: List<RawIconGlyph>? = null
  @Volatile private var jvmFallbackGeneration = 0L

  private class OptionalBundleGlyph(val value: BundleGlyph?)

  private fun readPbVarint(b: ByteArray, start: Int, outNext: IntArray): Long {
    var result = 0L
    var shift = 0
    var i = start
    while (i < b.size) {
      val byte = b[i++].toInt() and 0xFF
      result = result or ((byte and 0x7F).toLong() shl shift)
      if ((byte and 0x80) == 0) {
        outNext[0] = i
        return result
      }
      shift += 7
    }
    outNext[0] = i
    return result
  }

  private fun decodeIconPathWire(b: ByteArray, offset: Int, end: Int): RawIconPath? {
    var d = ""
    var evenOdd = false
    var argb = 0
    var opacity = 1f
    val cursor = intArrayOf(offset)
    var i = offset
    while (i < end) {
      val tag = readPbVarint(b, i, cursor).toInt()
      i = cursor[0]
      val field = tag ushr 3
      when (tag and 0x7) {
        0 -> {
          val v = readPbVarint(b, i, cursor)
          i = cursor[0]
          when (field) {
            2 -> evenOdd = v != 0L
            3 -> argb = v.toInt()
          }
        }
        2 -> {
          val len = readPbVarint(b, i, cursor).toInt().coerceAtLeast(0)
          i = cursor[0]
          val subEnd = (i + len).coerceAtMost(end)
          if (field == 1) {
            d = String(b, i, subEnd - i, Charsets.UTF_8)
          }
          i = subEnd
        }
        5 -> {
          if (field == 4 && i + 4 <= end) {
            val bits =
              (b[i].toInt() and 0xFF) or
                ((b[i + 1].toInt() and 0xFF) shl 8) or
                ((b[i + 2].toInt() and 0xFF) shl 16) or
                ((b[i + 3].toInt() and 0xFF) shl 24)
            val f = Float.fromBits(bits)
            if (f > 0f) opacity = f.coerceIn(0f, 1f)
          }
          i += 4
        }
        1 -> i += 8
        else -> break
      }
    }
    return if (d.isEmpty()) null else RawIconPath(d, evenOdd, argb, opacity)
  }

  private fun decodeIconGlyphWire(b: ByteArray, offset: Int, end: Int): RawIconGlyph? {
    var name = ""
    var fillNumber = 0
    var weight = 0
    var viewBox = ""
    var mirrorRtl = false
    val platforms = ArrayList<Int>(4)
    val paths = ArrayList<RawIconPath>(4)
    val cursor = intArrayOf(offset)
    var i = offset
    while (i < end) {
      val tag = readPbVarint(b, i, cursor).toInt()
      i = cursor[0]
      val field = tag ushr 3
      when (tag and 0x7) {
        0 -> {
          val v = readPbVarint(b, i, cursor).toInt()
          i = cursor[0]
          when (field) {
            2 -> fillNumber = v
            3 -> weight = v
            6 -> mirrorRtl = v != 0
            7 -> platforms += v
          }
        }
        2 -> {
          val len = readPbVarint(b, i, cursor).toInt().coerceAtLeast(0)
          i = cursor[0]
          val subEnd = (i + len).coerceAtMost(end)
          when (field) {
            1 -> name = String(b, i, subEnd - i, Charsets.UTF_8)
            4 -> viewBox = String(b, i, subEnd - i, Charsets.UTF_8)
            5 -> decodeIconPathWire(b, i, subEnd)?.let { paths += it }
            7 -> {
              var p = i
              while (p < subEnd) {
                platforms += readPbVarint(b, p, cursor).toInt()
                p = cursor[0]
              }
            }
          }
          i = subEnd
        }
        5 -> i += 4
        1 -> i += 8
        else -> break
      }
    }
    if (paths.isEmpty()) return null
    return RawIconGlyph(name, fillNumber, weight, viewBox, mirrorRtl, platforms.toIntArray(), paths)
  }

  private fun decodeIconBundleWire(b: ByteArray): List<RawIconGlyph> {
    val glyphs = ArrayList<RawIconGlyph>()
    val cursor = intArrayOf(0)
    var i = 0
    while (i < b.size) {
      val tag = readPbVarint(b, i, cursor).toInt()
      i = cursor[0]
      val field = tag ushr 3
      when (tag and 0x7) {
        0 -> {
          readPbVarint(b, i, cursor)
          i = cursor[0]
        }
        2 -> {
          val len = readPbVarint(b, i, cursor).toInt().coerceAtLeast(0)
          i = cursor[0]
          val subEnd = (i + len).coerceAtMost(b.size)
          if (field == 2) {
            decodeIconGlyphWire(b, i, subEnd)?.let { glyphs += it }
          }
          i = subEnd
        }
        5 -> i += 4
        1 -> i += 8
        else -> break
      }
    }
    return glyphs
  }

  /** Loads serialized `IconBundle` bytes (native Core when loaded, JVM fallback in unit tests). */
  @JvmStatic
  fun loadIconBundleBytes(bytes: ByteArray): Boolean {
    if (bytes.isEmpty()) return false
    if (coreAvailable) {
      try {
        val ok = DirectJniBridge.nativeLoadIconBundleBytes(bytes)
        bundleCache.clear()
        return ok
      } catch (_: Throwable) {
        coreAvailable = false
      }
    }
    return try {
      val parsed = decodeIconBundleWire(bytes)
      jvmFallbackGlyphs = parsed
      jvmFallbackGeneration++
      bundleCache.clear()
      parsed.isNotEmpty()
    } catch (_: Exception) {
      false
    }
  }

  /** Clears any loaded `IconBundle` (for tests). */
  @JvmStatic
  fun clearIconBundle() {
    if (coreAvailable) {
      try {
        DirectJniBridge.nativeClearIconBundle()
      } catch (_: Throwable) {
        coreAvailable = false
      }
    }
    jvmFallbackGlyphs = null
    jvmFallbackGeneration++
    bundleCache.clear()
  }

  private fun snapWeight(w: Int): Int {
    if (w <= 0) return 0
    return (((w.coerceIn(100, 700) + 50) / 100) * 100).coerceIn(100, 700)
  }

  private fun parseViewBox(raw: String): FloatArray {
    if (raw.isBlank()) return floatArrayOf(0f, 0f, 24f, 24f)
    val parts = raw.trim().split(Regex("[\\s,]+"))
    if (parts.size != 4) return floatArrayOf(0f, 0f, 24f, 24f)
    val minX = parts[0].toFloatOrNull() ?: 0f
    val minY = parts[1].toFloatOrNull() ?: 0f
    val w = (parts[2].toFloatOrNull() ?: 24f).takeIf { it > 0f } ?: 24f
    val h = (parts[3].toFloatOrNull() ?: 24f).takeIf { it > 0f } ?: 24f
    return floatArrayOf(minX, minY, w, h)
  }

  private fun toBundleGlyph(rawGlyph: RawIconGlyph): BundleGlyph? {
    if (rawGlyph.paths.isEmpty()) return null
    val vb = parseViewBox(rawGlyph.viewBox)
    val parsedPaths = ArrayList<BundlePath>(rawGlyph.paths.size)
    for (p in rawGlyph.paths) {
      if (p.d.isEmpty()) continue
      parsedPaths +=
        BundlePath(
          d = p.d,
          path = getOrParseSvgPath(p.d, p.evenOdd),
          evenOdd = p.evenOdd,
          argb = p.argb,
          opacity = p.opacity,
        )
    }
    if (parsedPaths.isEmpty()) return null
    return BundleGlyph(vb[0], vb[1], vb[2], vb[3], rawGlyph.mirrorRtl, parsedPaths)
  }

  private fun resolveJvmFallbackGlyph(trimmed: String, fill: IconFill, weight: Int): RawIconGlyph? {
    val glyphs = jvmFallbackGlyphs ?: return null
    if (trimmed.startsWith("sf:")) return null
    val snapped = snapWeight(weight)
    val bare = trimmed.removePrefix("app:")
    val platformAndroid = 2 // Platform.PLATFORM_ANDROID
    val candidates = glyphs.filter { g ->
      val platformsOk = g.platforms.isEmpty() || g.platforms.contains(platformAndroid)
      platformsOk && (g.name == trimmed || g.name == bare)
    }
    if (candidates.isEmpty()) return null
    val overrides = candidates.filter { it.platforms.isNotEmpty() }
    if (overrides.isNotEmpty()) return overrides.first()
    val wantFill = if (fill == IconFill.ICON_FILL_OUTLINE) 1 else 2
    return candidates.firstOrNull { it.fillNumber == wantFill && it.weight == snapped }
      ?: candidates.firstOrNull { it.fillNumber == 0 && it.weight == snapped }
      ?: candidates.firstOrNull { it.fillNumber == wantFill && it.weight == 0 }
      ?: candidates.firstOrNull { it.fillNumber == 0 && it.weight == 0 }
      ?: candidates.first()
  }

  /**
   * Resolves [name] from the active `IconBundle` for Android, returning null when no bundle is
   * loaded or [name] has no bundle entry (falling back to [CatalogIconPaths] or text).
   */
  @JvmStatic
  fun resolveBundleGlyph(name: String, fill: IconFill, weight: Int): BundleGlyph? {
    val trimmed = name.trim()
    if (trimmed.isEmpty() || trimmed.startsWith("sf:")) return null
    val snapped = snapWeight(weight)
    val gen =
      if (coreAvailable) {
        try {
          (DirectJniBridge.nativeTokensGeneration() * 31L) xor
            DirectJniBridge.nativeIconBundleGeneration()
        } catch (_: Throwable) {
          coreAvailable = false
          jvmFallbackGeneration
        }
      } else {
        jvmFallbackGeneration
      }
    if (gen != bundleCacheKeyGen) {
      bundleCache.clear()
      bundleCacheKeyGen = gen
    }
    val cacheKey = "$trimmed|${fill.number}|$snapped"
    bundleCache[cacheKey]?.let {
      return it.value
    }

    val rawGlyph: RawIconGlyph? =
      if (coreAvailable) {
        try {
          val raw =
            DirectJniBridge.nativeIconGlyph(
              trimmed,
              fill.number,
              snapped,
              2, // Platform.PLATFORM_ANDROID
            )
          if (raw != null && raw.isNotEmpty()) {
            decodeIconGlyphWire(raw, 0, raw.size)
          } else {
            null
          }
        } catch (_: Throwable) {
          coreAvailable = false
          resolveJvmFallbackGlyph(trimmed, fill, snapped)
        }
      } else {
        resolveJvmFallbackGlyph(trimmed, fill, snapped)
      }

    val parsed = rawGlyph?.let(::toBundleGlyph)
    if (bundleCache.size < MAX_CACHED_ICONS) {
      bundleCache[cacheKey] = OptionalBundleGlyph(parsed)
    }
    return parsed
  }
}

/** The dp a typed icon size draws at (XS…XL = 14/16/20/24/32), or null when unset. */
internal fun iconComponentSizeDp(size: ComponentSize): Dp? =
  when (size) {
    ComponentSize.COMPONENT_SIZE_XS -> 14.dp
    ComponentSize.COMPONENT_SIZE_SM -> 16.dp
    ComponentSize.COMPONENT_SIZE_MD -> 20.dp
    ComponentSize.COMPONENT_SIZE_LG -> 24.dp
    ComponentSize.COMPONENT_SIZE_XL -> 32.dp
    else -> null
  }

/**
 * Fill of an IMAGE with no loaded source, shared by the IMAGE builder and [FlatSceneReplayer]:
 * `0xFFE2E8F0` under Robolectric (stable test pixels), `Color.LightGray` on device.
 */
internal val imagePlaceholderArgb: Int =
  if (android.os.Build.FINGERPRINT == "robolectric") 0xFFE2E8F0.toInt() else 0xFFCCCCCC.toInt()

@Composable
@NonRestartableComposable
internal fun RenderImageNode(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState?,
  layoutCache: LayoutCache?,
  env: LeanRenderEnv? = null,
  stateStore: StateStore? = null,
) {
  val resolvedStateStore = stateStore ?: env?.stateStore
  val blobOwner =
    if (resolvedStateStore != null) {
      BlobOwner(
        isTrusted = viewportState?.isTrusted ?: false,
        isMcpGuest = McpAppGuestRegistry.isGuest(resolvedStateStore),
        sessionOrigin = viewportState?.sessionOrigin,
      )
    } else null
  // The app this node belongs to ([ImageCache.source]), for as long as it is composed.
  val imageScope = remember { LayoutCache.activeSession.scope }
  val lean = PerfFlags.leanComposeNode
  // Bound `url`/`src` is resolved by the Rust core into `url`; no client-side evaluation.
  val isVideo =
    if (lean && renderFlags != UNKNOWN_RENDER_FLAGS) {
      renderFlagsNodeType(renderFlags) == ClientNodeType.VIDEO
    } else {
      node.nodeTypeVal(vp) == ClientNodeType.VIDEO
    }
  val rawUrl: String =
    if (isVideo) {
      node.mediaPosterStr(vp) ?: node.urlStr(vp) ?: ""
    } else {
      node.urlStr(vp) ?: node.mediaPosterStr(vp) ?: ""
    }
  val srcsetAttr = node.imageSrcsetStr(vp)
  val density =
    if (srcsetAttr != null) androidx.compose.ui.platform.LocalDensity.current.density else 1f
  val needsSlotWidth = srcsetHasWidthDescriptors(srcsetAttr)

  val altText =
    node.imageAltStr(vp)
      ?: (if (!lean || (renderFlags and RENDER_FLAG_HAS_A11Y_PROPS) != 0L) node.a11yLabelAttr()
      else null)
      ?: (if (
        !lean ||
          renderFlags == UNKNOWN_RENDER_FLAGS ||
          renderFlagsNodeType(renderFlags) == ClientNodeType.CUSTOM
      ) {
        node.componentProp(vp, "description")
      } else {
        null
      })
  val imageContentDescription = if (altText.isNullOrEmpty()) null else altText
  val contentMode = node.imageAspectScaleStr(vp)
  val fullResUrl = node.imageFullResUrlStr(vp)
  val galleryId = node.imageGalleryStr(vp)
  val fadeTransition = node.upb(vp).imageFadeTransitionVal(vp)
  val playbackPlaying = node.upb(vp).imagePlaybackPlayingVal(vp)
  val isZoomable =
    node.upb(vp).imageZoomableVal(vp) ||
      galleryId != null ||
      fullResUrl != null ||
      (fadeTransition && playbackPlaying == false)
  val colorFilterVal: ColorFilter? =
    node.upb(vp).imageTintVal(vp, viewportState, env?.colorScheme ?: Theme.colorScheme)?.let {
      ColorFilter.tint(it)
    }

  val postProcessor = PlatformAdapterRegistry.imagePostProcessor
  val postProcessProps: Map<String, String> =
    if (postProcessor != null) node.customComponentProps(vp) else emptyMap()
  val hasPostProcess = postProcessor != null && postProcessProps.isNotEmpty()

  if (!needsSlotWidth && !isZoomable && !hasPostProcess) {
    val fastUrl =
      if (srcsetAttr == null) rawUrl else resolveDensityVariant(rawUrl, srcsetAttr, density)
    if (fastUrl.isNotEmpty() && !fastUrl.startsWith(AetherBlobRegistry.URL_PREFIX)) {
      val cachedImageBitmap = bitmapCache.getImageBitmap(ImageCache.cacheKey(fastUrl, imageScope))
      if (cachedImageBitmap != null) {
        var fastModifier = layoutModifier
        if (!lean || env == null) {
          val widthAttr =
            if (!lean || (renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L)
              node.widthDp(vp, viewportState)?.value
            else null
          val heightAttr =
            if (!lean || (renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L)
              node.heightDp(vp, viewportState)?.value
            else null
          if (widthAttr != null && heightAttr != null && widthAttr > 0f && heightAttr > 0f) {
            fastModifier = fastModifier.aspectRatio(widthAttr / heightAttr)
          }
        }
        Image(
          bitmap = cachedImageBitmap,
          contentDescription = imageContentDescription,
          contentScale = resolveContentScale(contentMode),
          modifier = fastModifier,
          colorFilter = colorFilterVal,
        )
        return
      }
    }
  }

  val nodeId = node.id(vp)
  val sizesAttr = if (srcsetAttr != null) node.imageSizesStr(vp) else null
  // `w` descriptors need the rendered slot width (html `sizes` algorithm); `x` descriptors
  // only need the density, which `resolveDensityVariant` already handles.
  var measuredWidthPx by remember(node.handle) { mutableIntStateOf(0) }
  val url =
    if (needsSlotWidth) {
      val viewportWidthDp =
        androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp.toFloat()
      val slotCssPx = resolveSizesToCssPx(sizesAttr, measuredWidthPx / density, viewportWidthDp)
      pickSrcsetCandidateForWidth(srcsetAttr, slotCssPx, density) ?: rawUrl
    } else if (srcsetAttr == null) {
      rawUrl
    } else {
      resolveDensityVariant(rawUrl, srcsetAttr, density)
    }
  val androidCtx = env?.androidContext ?: LocalContext.current
  // How the download is made: priority, credentials and referrer (see [fetchImageBytes]).
  val fetchOptions =
    ImageFetchOptions(
      fetchPriority = node.fetchPriority(vp),
      crossOriginMode = node.crossOriginMode(vp),
      referrerPolicy = node.referrerPolicy(vp),
      route = viewportState?.currentRoute.orEmpty(),
      serverBaseUrl = viewportState?.serverBaseUrl.orEmpty(),
      trusted = viewportState?.isTrusted == true,
    )

  val widthAttr =
    if (!lean || (renderFlags and RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0L)
      node.widthDp(vp, viewportState)?.value
    else null
  val heightAttr =
    if (!lean || (renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L)
      node.heightDp(vp, viewportState)?.value
    else null
  var effectiveModifier = layoutModifier
  if (
    (!lean || env == null) &&
      widthAttr != null &&
      heightAttr != null &&
      widthAttr > 0f &&
      heightAttr > 0f
  ) {
    effectiveModifier = effectiveModifier.aspectRatio(widthAttr / heightAttr)
  }

  // --- Loading strategy (html.rs:3837-3843) + responsive width measurement ---
  val loadsLazily = !LocalInUnboundedVerticalScroll.current && node.imageLoadsLazilyVal(vp)
  var isNearViewport by remember(node.handle) { mutableStateOf(!loadsLazily) }
  if ((loadsLazily && !isNearViewport) || needsSlotWidth) {
    effectiveModifier = effectiveModifier.onGloballyPositioned { coords ->
      if (!coords.isAttached) return@onGloballyPositioned
      if (needsSlotWidth && coords.size.width > 0 && coords.size.width != measuredWidthPx) {
        measuredWidthPx = coords.size.width
      }
      if (loadsLazily && !isNearViewport) {
        // `loading="lazy"`: start when within about one viewport of the visible area.
        val windowH = coords.findRootCoordinates().size.height.toFloat()
        val bounds = coords.boundsInWindow()
        val top = coords.positionInWindow().y
        val bottom = top + coords.size.height
        val visible = bounds.width > 0f && bounds.height > 0f
        if (visible || (bottom > -windowH && top < windowH * 2f)) isNearViewport = true
      }
    }
  }
  val shouldLoad = isNearViewport && (!needsSlotWidth || measuredWidthPx > 0)

  // `image_placeholder`: a `data:image` URI is decoded inline as the blur stand-in
  // (html.rs:3871-3878); anything else keeps the skeleton until the real bytes arrive.
  val placeholderVal = node.imagePlaceholderVal(vp)
  val errorPlaceholderVal = node.imageErrorPlaceholderVal(vp)
  val placeholderBitmap =
    remember(placeholderVal) {
      if (placeholderVal != null && placeholderVal.startsWith("data:image"))
        decodeDataUriBitmap(placeholderVal)
      else null
    }

  // Lightbox triggers exactly as web (html.rs:3868): zoomable, or part of a gallery, or a
  // full-resolution source exists.
  var isZoomed by remember { mutableStateOf(false) }
  if (isZoomable) {
    effectiveModifier =
      effectiveModifier.clickable(
        role = androidx.compose.ui.semantics.Role.Button,
        onClickLabel = "Expand full resolution image",
      ) {
        isZoomed = true
      }
  }

  val isAssetScheme = url.startsWith("asset://")
  val isBlobUrl = url.startsWith(AetherBlobRegistry.URL_PREFIX)
  val isNetwork = url.startsWith("http://") || url.startsWith("https://") || url.startsWith("/")

  var bitmap by
    remember(url, hasPostProcess, resolvedStateStore, blobOwner) {
      mutableStateOf<android.graphics.Bitmap?>(
        if (hasPostProcess || isBlobUrl) null else bitmapCache[ImageCache.cacheKey(url, imageScope)]
      )
    }
  var svgContent by remember(url, resolvedStateStore, blobOwner) { mutableStateOf<String?>(null) }
  var resourceId by remember(url, resolvedStateStore, blobOwner) { mutableIntStateOf(0) }
  var loadFailed by remember(url, resolvedStateStore, blobOwner) { mutableStateOf(false) }

  // Deferred until `shouldLoad` (lazy strategy / slot width known); keyed on both so a
  // srcset re-selection after measurement reloads the right candidate.
  LaunchedEffect(
    url,
    shouldLoad,
    errorPlaceholderVal,
    postProcessor,
    postProcessProps,
    fetchOptions,
    resolvedStateStore,
    blobOwner,
  ) {
    if (!shouldLoad || bitmap != null) return@LaunchedEffect
    Log.v { "Loading image node=$nodeId url='$url' isAsset=$isAssetScheme isNetwork=$isNetwork" }
    if (url.isEmpty()) {
      if (!errorPlaceholderVal.isNullOrEmpty()) {
        val fallbackLoaded =
          loadImageSource(
            errorPlaceholderVal,
            nodeId,
            androidCtx,
            layoutCache,
            postProcessProps,
            fetchOptions,
            imageScope,
            resolvedStateStore,
            blobOwner,
          )
        if (!fallbackLoaded.skipped) {
          if (fallbackLoaded.svg != null) svgContent = fallbackLoaded.svg
          if (fallbackLoaded.bitmap != null) bitmap = fallbackLoaded.bitmap
          if (fallbackLoaded.resourceId != 0) resourceId = fallbackLoaded.resourceId
          loadFailed = fallbackLoaded.failed
        }
      } else {
        Log.v { "Image node $nodeId has an empty url; nothing to load" }
      }
      return@LaunchedEffect
    }
    loadFailed = false
    val loaded =
      loadImageSource(
        url,
        nodeId,
        androidCtx,
        layoutCache,
        postProcessProps,
        fetchOptions,
        imageScope,
        resolvedStateStore,
        blobOwner,
      )
    if (loaded.skipped) return@LaunchedEffect
    if (loaded.failed && !errorPlaceholderVal.isNullOrEmpty() && errorPlaceholderVal != url) {
      val fallbackLoaded =
        loadImageSource(
          errorPlaceholderVal,
          nodeId,
          androidCtx,
          layoutCache,
          postProcessProps,
          fetchOptions,
          imageScope,
          resolvedStateStore,
          blobOwner,
        )
      if (!fallbackLoaded.skipped) {
        if (fallbackLoaded.svg != null) svgContent = fallbackLoaded.svg
        if (fallbackLoaded.bitmap != null) bitmap = fallbackLoaded.bitmap
        if (fallbackLoaded.resourceId != 0) resourceId = fallbackLoaded.resourceId
        loadFailed = fallbackLoaded.failed
        return@LaunchedEffect
      }
    }
    if (loaded.svg != null) svgContent = loaded.svg
    if (loaded.bitmap != null) bitmap = loaded.bitmap
    if (loaded.resourceId != 0) resourceId = loaded.resourceId
    loadFailed = loaded.failed
  }

  // An SVG and a stand-in (loading, failed, or no source) still carry the alt text, as a browser
  // reads `alt` for an image it could not show; a bitmap gets it from `Image` itself.
  val altSemantics =
    if (imageContentDescription != null) {
      Modifier.clearAndSetSemantics {
        contentDescription = imageContentDescription
        role = androidx.compose.ui.semantics.Role.Image
      }
    } else {
      Modifier
    }
  if (svgContent != null) {
    RenderSimpleSvg(svgContent!!, effectiveModifier.then(altSemantics), colorFilterVal)
  } else if (resourceId != 0) {
    Image(
      painter = androidx.compose.ui.res.painterResource(id = resourceId),
      contentDescription = imageContentDescription,
      contentScale = resolveContentScale(contentMode),
      modifier = effectiveModifier,
      colorFilter = colorFilterVal,
    )
  } else if (bitmap != null) {
    Image(
      bitmap =
        if (hasPostProcess || isBlobUrl) bitmap!!.asImageBitmap()
        else (bitmapCache.getImageBitmap(ImageCache.cacheKey(url, imageScope))
            ?: bitmap!!.asImageBitmap()),
      contentDescription = imageContentDescription,
      contentScale = resolveContentScale(contentMode),
      modifier = effectiveModifier,
      colorFilter = colorFilterVal,
    )
  } else if (placeholderBitmap != null) {
    // `image_placeholder` (blur stand-in) until the real source lands.
    Image(
      bitmap = placeholderBitmap.asImageBitmap(),
      contentDescription = imageContentDescription,
      contentScale = resolveContentScale(contentMode),
      modifier = effectiveModifier,
      colorFilter = colorFilterVal,
    )
  } else {
    val isRobolectric = android.os.Build.FINGERPRINT == "robolectric"
    if (isRobolectric) {
      Box(modifier = effectiveModifier.background(Color(imagePlaceholderArgb)).then(altSemantics))
    } else {
      Box(
        modifier =
          effectiveModifier.size(100.dp).background(Color(imagePlaceholderArgb)).then(altSemantics),
        contentAlignment = androidx.compose.ui.Alignment.Center,
      ) {
        Text(
          text =
            if (url.isEmpty()) {
              "No Image"
            } else if (loadFailed) {
              "Image Not Found"
            } else {
              "Loading Image..."
            }
        )
      }
    }
  }

  if (isZoomed) {
    // Gallery members (document order) or just this image. Each page loads its own
    // `image_full_res_url` when present, falling back to the already-decoded thumbnail.
    val galleryMembers =
      remember(galleryId, vp) {
        if (galleryId != null) collectGalleryMembers(vp, galleryId) else emptyList()
      }
    val pages: List<GalleryMember> =
      if (galleryMembers.isNotEmpty()) galleryMembers
      else listOf(GalleryMember(nodeId, url, fullResUrl, imageContentDescription))
    val initialPage = pages.indexOfFirst { it.nodeId == nodeId }.coerceAtLeast(0)
    val pagerState = rememberPagerState(initialPage = initialPage) { pages.size }
    val zoomAspect =
      if (widthAttr != null && heightAttr != null && widthAttr > 0f && heightAttr > 0f)
        widthAttr / heightAttr
      else 1.0f
    Dialog(
      onDismissRequest = { isZoomed = false },
      properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
      CompositionLocalProvider(LocalInUnboundedVerticalScroll provides false) {
        Box(
          modifier =
            Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.85f)).clickable {
              isZoomed = false
            },
          contentAlignment = Alignment.Center,
        ) {
          HorizontalPager(state = pagerState, modifier = Modifier.fillMaxSize()) { pageIndex ->
            val page = pages[pageIndex]
            val pageSource = page.fullResUrl ?: page.url
            var pageBitmap by
              remember(pageSource, resolvedStateStore, blobOwner) {
                mutableStateOf<android.graphics.Bitmap?>(null)
              }
            var pageSvg by
              remember(pageSource, resolvedStateStore, blobOwner) { mutableStateOf<String?>(null) }
            LaunchedEffect(pageSource, resolvedStateStore, blobOwner) {
              val loaded =
                loadImageSource(
                  pageSource,
                  page.nodeId,
                  androidCtx,
                  layoutCache,
                  scope = imageScope,
                  stateStore = resolvedStateStore,
                  blobOwner = blobOwner,
                )
              if (loaded.bitmap != null) pageBitmap = loaded.bitmap
              if (loaded.svg != null) pageSvg = loaded.svg
            }
            // Until the full-res bytes arrive, show what we already have for this image.
            val shownBitmap =
              pageBitmap
                ?: if (page.nodeId == nodeId) bitmap
                else if (page.url.startsWith(AetherBlobRegistry.URL_PREFIX)) null
                else bitmapCache[ImageCache.cacheKey(page.url, imageScope)]
            val shownSvg = pageSvg ?: (if (page.nodeId == nodeId) svgContent else null)
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
              if (shownBitmap != null) {
                Image(
                  bitmap = shownBitmap.asImageBitmap(),
                  contentDescription = page.alt ?: imageContentDescription,
                  modifier = Modifier.fillMaxSize(0.92f).aspectRatio(zoomAspect),
                  contentScale = resolveContentScale(contentMode),
                )
              } else if (shownSvg != null) {
                RenderSimpleSvg(shownSvg, Modifier.fillMaxSize(0.92f), colorFilterVal)
              }
            }
          }
        }
      }
    }
  }
}

internal fun ComponentRegistry.registerMediaComponents() {
  val imageBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val renderFlags = if (PerfFlags.leanComposeNode) node.renderFlags(vp) else UNKNOWN_RENDER_FLAGS
    RenderImageNode(
      node = node,
      vp = vp,
      renderFlags = renderFlags,
      layoutModifier = layoutModifier,
      viewportState = context.viewportState,
      layoutCache = context.layoutCache,
      env = env,
      stateStore = context.stateStore,
    )
  }

  register("IMAGE", imageBuilder)

  val svgBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = context.leanEnv?.vp ?: LocalViewportHandle.current
    val animInfo = node.svgAnimationInfo(vp)
    val svgElem = node.typedSvgElement
    val renderContent: @Composable (Modifier) -> Unit = { innerModifier ->
      if (animInfo.isAnimated || (svgElem != null && svgElementNeedsAe2d(svgElem, false))) {
        AnimatedSvgCanvas(node = node, layoutModifier = innerModifier, context = context)
      } else {
        val stateStore = context.stateStore
        val viewportState = context.viewportState
        val colorScheme = context.leanEnv?.colorScheme ?: Theme.colorScheme
        val isDark = Theme.isDark
        val interaction = context.leanEnv?.interactionTextColor ?: LocalInteractionTextColor.current
        // `currentColor`: a hovered / pressed ancestor's color when the SVG takes its color from it
        // (CSS inheritance; the core wrote an inherited color into its style), else its color.
        val inheritedCurrentColor =
          interaction?.takeIf { node.takesTextColorFrom(it.ownerId, vp) }?.color
            ?: node.textColorVal(vp, viewportState, colorScheme)
            ?: interaction?.color
            ?: colorScheme.onBackground

        fun resolveDoubleExpr(expr: ClientExpr?, fallback: Double = 0.0): Double {
          if (expr == null) return fallback
          if (expr.hasConstExpr()) {
            val c = expr.constExpr
            if (c.hasDoubleValue()) return c.doubleValue
            if (c.hasInt64Value()) return c.int64Value.toDouble()
            if (c.hasStringValue()) return c.stringValue.toDoubleOrNull() ?: fallback
          }
          val key = expr.stateKey
          if (key != null) {
            return stateStore.observeState(key).value?.toDoubleOrNull() ?: fallback
          }
          return fallback
        }

        fun resolveStringExpr(expr: ClientExpr?, fallback: String = ""): String {
          if (expr == null) return fallback
          if (expr.hasConstExpr()) {
            val c = expr.constExpr
            if (c.hasStringValue()) return c.stringValue
            if (c.hasDoubleValue()) return c.doubleValue.toString()
            if (c.hasInt64Value()) return c.int64Value.toString()
          }
          val key = expr.stateKey
          if (key != null) {
            return stateStore.observeState(key).value ?: fallback
          }
          return fallback
        }

        fun parseColor(colorStr: String, fallback: Color = Color.Unspecified): Color {
          val clean = colorStr.trim()
          if (clean.isEmpty()) return fallback
          if (clean == "none") return Color.Transparent
          if (clean.equals("currentColor", ignoreCase = true)) return inheritedCurrentColor
          if (clean.startsWith("var(")) {
            val resolved = resolveThemeColor(clean, viewportState, colorScheme, isDark = isDark)
            return if (resolved != Color.Unspecified) resolved else fallback
          }
          return try {
            if (clean.startsWith("#")) {
              val hex = clean.removePrefix("#")
              val argb =
                when (hex.length) {
                  3 -> {
                    val r = hex[0].toString().repeat(2)
                    val g = hex[1].toString().repeat(2)
                    val b = hex[2].toString().repeat(2)
                    "FF$r$g$b".toLong(16)
                  }
                  6 -> "FF$hex".toLong(16)
                  8 -> hex.toLong(16)
                  else -> return fallback
                }
              Color(argb)
            } else {
              fallback
            }
          } catch (e: Exception) {
            fallback
          }
        }

        // `fill`, `stroke` and `stroke-width` are inherited, as on the web: what the root `<svg>`
        // sets reaches the shapes in it. (Anything with a `<g>` or another inherited attribute is
        // drawn through AE2D, which inherits the rest; see `svgElementNeedsAe2d`.)
        fun ownOrInherited(own: String, inherited: String): String =
          if (own.isBlank() || own.trim().equals("inherit", ignoreCase = true)) inherited else own

        fun DrawScope.renderSvg(
          element: ClientSvgElement,
          inheritedFill: String = "",
          inheritedStroke: String = "",
          inheritedStrokeWidth: Double = 1.0,
        ) {
          val fillStr =
            ownOrInherited(
              resolveStringExpr(if (element.hasFill()) element.fill else null, ""),
              inheritedFill,
            )
          val strokeStr =
            ownOrInherited(
              resolveStringExpr(if (element.hasStroke()) element.stroke else null, ""),
              inheritedStroke,
            )
          val strokeWidthD =
            resolveDoubleExpr(
              if (element.hasStrokeWidth()) element.strokeWidth else null,
              inheritedStrokeWidth,
            )
          val strokeWidth = strokeWidthD.toFloat()

          val fillColor = parseColor(fillStr, Color.Black)
          val strokeColor = parseColor(strokeStr, Color.Transparent)

          when (element.type) {
            SvgElementType.SVG_ELEMENT_TYPE_RECT -> {
              val x = resolveDoubleExpr(if (element.hasX()) element.x else null, 0.0).toFloat()
              val y = resolveDoubleExpr(if (element.hasY()) element.y else null, 0.0).toFloat()
              val w =
                resolveDoubleExpr(if (element.hasWidth()) element.width else null, 0.0).toFloat()
              val h =
                resolveDoubleExpr(if (element.hasHeight()) element.height else null, 0.0).toFloat()
              val rx = resolveDoubleExpr(if (element.hasRx()) element.rx else null, 0.0).toFloat()
              val ry =
                resolveDoubleExpr(if (element.hasRy()) element.ry else null, rx.toDouble())
                  .toFloat()

              if (fillColor != Color.Transparent && fillColor != Color.Unspecified) {
                if (rx > 0f || ry > 0f) {
                  drawRoundRect(
                    color = fillColor,
                    topLeft = Offset(x, y),
                    size = Size(w, h),
                    cornerRadius = CornerRadius(rx, ry),
                    style = Fill,
                  )
                } else {
                  drawRect(
                    color = fillColor,
                    topLeft = Offset(x, y),
                    size = Size(w, h),
                    style = Fill,
                  )
                }
              }
              if (strokeColor != Color.Transparent && strokeColor != Color.Unspecified) {
                if (rx > 0f || ry > 0f) {
                  drawRoundRect(
                    color = strokeColor,
                    topLeft = Offset(x, y),
                    size = Size(w, h),
                    cornerRadius = CornerRadius(rx, ry),
                    style = Stroke(width = strokeWidth),
                  )
                } else {
                  drawRect(
                    color = strokeColor,
                    topLeft = Offset(x, y),
                    size = Size(w, h),
                    style = Stroke(width = strokeWidth),
                  )
                }
              }
            }
            SvgElementType.SVG_ELEMENT_TYPE_CIRCLE -> {
              val cx = resolveDoubleExpr(if (element.hasCx()) element.cx else null, 0.0).toFloat()
              val cy = resolveDoubleExpr(if (element.hasCy()) element.cy else null, 0.0).toFloat()
              val r = resolveDoubleExpr(if (element.hasR()) element.r else null, 0.0).toFloat()

              if (fillColor != Color.Transparent && fillColor != Color.Unspecified) {
                drawCircle(color = fillColor, radius = r, center = Offset(cx, cy), style = Fill)
              }
              if (strokeColor != Color.Transparent && strokeColor != Color.Unspecified) {
                drawCircle(
                  color = strokeColor,
                  radius = r,
                  center = Offset(cx, cy),
                  style = Stroke(width = strokeWidth),
                )
              }
            }
            SvgElementType.SVG_ELEMENT_TYPE_ELLIPSE -> {
              val cx = resolveDoubleExpr(if (element.hasCx()) element.cx else null, 0.0).toFloat()
              val cy = resolveDoubleExpr(if (element.hasCy()) element.cy else null, 0.0).toFloat()
              val rx = resolveDoubleExpr(if (element.hasRx()) element.rx else null, 0.0).toFloat()
              val ry = resolveDoubleExpr(if (element.hasRy()) element.ry else null, 0.0).toFloat()

              if (fillColor != Color.Transparent && fillColor != Color.Unspecified) {
                drawOval(
                  color = fillColor,
                  topLeft = Offset(cx - rx, cy - ry),
                  size = Size(rx * 2, ry * 2),
                  style = Fill,
                )
              }
              if (strokeColor != Color.Transparent && strokeColor != Color.Unspecified) {
                drawOval(
                  color = strokeColor,
                  topLeft = Offset(cx - rx, cy - ry),
                  size = Size(rx * 2, ry * 2),
                  style = Stroke(width = strokeWidth),
                )
              }
            }
            SvgElementType.SVG_ELEMENT_TYPE_LINE -> {
              val x1 = resolveDoubleExpr(if (element.hasX1()) element.x1 else null, 0.0).toFloat()
              val y1 = resolveDoubleExpr(if (element.hasY1()) element.y1 else null, 0.0).toFloat()
              val x2 = resolveDoubleExpr(if (element.hasX2()) element.x2 else null, 0.0).toFloat()
              val y2 = resolveDoubleExpr(if (element.hasY2()) element.y2 else null, 0.0).toFloat()

              val lineColor =
                if (strokeColor != Color.Transparent && strokeColor != Color.Unspecified)
                  strokeColor
                else fillColor
              if (lineColor != Color.Transparent && lineColor != Color.Unspecified) {
                drawLine(
                  color = lineColor,
                  start = Offset(x1, y1),
                  end = Offset(x2, y2),
                  strokeWidth = strokeWidth,
                )
              }
            }
            SvgElementType.SVG_ELEMENT_TYPE_PATH -> {
              val d = resolveStringExpr(if (element.hasD()) element.d else null, "")
              if (d.isNotEmpty()) {
                try {
                  val path = getOrParseSvgPath(d)
                  if (fillColor != Color.Transparent && fillColor != Color.Unspecified) {
                    drawPath(path = path, color = fillColor, style = Fill)
                  }
                  if (strokeColor != Color.Transparent && strokeColor != Color.Unspecified) {
                    drawPath(path = path, color = strokeColor, style = Stroke(width = strokeWidth))
                  }
                } catch (e: Exception) {
                  // Ignore parse errors
                }
              }
            }
            else -> {
              for (child in element.childrenList) {
                renderSvg(child, fillStr, strokeStr, strokeWidthD)
              }
            }
          }
        }

        androidx.compose.foundation.Canvas(modifier = innerModifier) {
          if (svgElem != null) {
            drawWithSvgViewBox(svgElem.viewBox, svgElem.preserveAspectRatio) {
              renderSvg(svgElem)
            }
          }
        }
      }
    }

    if (svgElem != null && svgElem.hitRegions.isNotEmpty()) {
      SvgHitRegionsBox(
        node = node,
        vp = vp,
        svgElem = svgElem,
        layoutModifier = layoutModifier,
        context = context,
        content = renderContent,
      )
    } else {
      renderContent(layoutModifier)
    }
  }

  register("SVG", svgBuilder)

  val htmlBuilder: ComposeComponentBuilder = htmlBuilder@{ node, layoutModifier, context ->
    val vp = LocalViewportHandle.current
    // An MCP App embed's frame (`UINode.mcp_app_slot`) is hosted by [McpAppHtmlSlot]; its
    // `AETHER_CONTENT` branch renders nothing on this client.
    val mcpAppMode = mcpAppSlotMode(node, vp)
    if (mcpAppMode != McpAppSlotMode.ORDINARY) {
      if (mcpAppMode == McpAppSlotMode.FRAME) {
        McpAppHtmlSlot(node, layoutModifier, context, node.mcpAppSlotEmbedId(vp))
      }
      return@htmlBuilder
    }
    // Both `html_source` and `url` are typed. Web parity: inline `html_source` (srcdoc) wins
    // over `url` (src) when both are present.
    val html = node.htmlSourceStr(vp) ?: ""
    val srcUrl = node.urlStr(vp) ?: ""
    val sandbox = node.sandboxStr(vp)
    // `embed_params`, handed to the embedded document once it loads (see [EmbedParamsDelivery]).
    val paramsScript = embedParamsScript(node.embedParams(vp))
    val paramsDelivery = remember { EmbedParamsDelivery() }
    val scope = rememberCoroutineScope()
    val namespace = LocalActiveNamespace.current
    val androidContext = LocalContext.current
    val onStateChanged = LocalOnStateStoreChanged.current
    val htmlNodeId = node.id(vp)
    val hasImageLongPress =
      node.findProtoAction(vp, "onImageLongPress", viewportState = context.viewportState) != null
    val currentHtml by rememberUpdatedState(html)
    val currentHasImageLongPress by rememberUpdatedState(hasImageLongPress)
    val currentOnImageLongPress by
      rememberUpdatedState<(HtmlImageHit) -> Unit> { hit ->
        val liveVp = context.viewportState.getRawHandleOrZero()
        val liveNode =
          if (liveVp != 0L && htmlNodeId.isNotEmpty()) {
            upbFindById(liveVp, htmlNodeId).takeIf { it.isValid } ?: node
          } else {
            node
          }
        val action =
          liveNode.findProtoAction(
            liveVp.takeIf { it != 0L } ?: vp,
            "onImageLongPress",
            viewportState = context.viewportState,
          )
        if (action != null) {
          val event = InteractionEvent.of("src" to hit.src, "alt" to hit.alt)
          scope.launch {
            handleProtoAction(
              action = action,
              stateStore = context.stateStore,
              viewportState = context.viewportState,
              scope = scope,
              navigationListener = context.navigationListener,
              layoutCache = context.layoutCache,
              namespace = namespace,
              context = androidContext,
              onStateChanged = onStateChanged,
              actionKey = "$htmlNodeId:onImageLongPress",
              userInitiated = true,
              event = event,
            )
          }
        }
      }
    // Creating a WebView is expensive, so it waits a frame to keep it out of the frame that
    // first shows the screen; the empty box holds its space meanwhile.
    if (!rememberReadyAfterFirstFrame(node.id)) {
      Box(modifier = layoutModifier)
    } else {
      val wrappedHtml = if (html.isNotEmpty()) wrapSrcDocHtml(html) else ""
      AndroidView(
        factory = { androidCtx ->
          WebView(androidCtx).apply {
            layoutParams =
              ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
              )
            paramsDelivery.script = paramsScript
            webViewClient = paramsDelivery.client
            settings.javaScriptEnabled = sandbox == null || sandbox.contains("allow-scripts")
            settings.domStorageEnabled = sandbox == null || sandbox.contains("allow-same-origin")
            setOnLongClickListener { view ->
              if (!currentHasImageLongPress) return@setOnLongClickListener false
              val wv = view as? WebView ?: return@setOnLongClickListener false
              val hitResult = wv.hitTestResult
              val hit =
                resolveHtmlImageLongPressHit(
                  hitType = hitResult.type,
                  hitExtra = hitResult.extra,
                  htmlSource = currentHtml,
                ) ?: return@setOnLongClickListener false
              currentOnImageLongPress(hit)
              true
            }
            if (wrappedHtml.isNotEmpty()) {
              paramsDelivery.beginLoad()
              loadDataWithBaseURL(HTML_SRCDOC_BASE_URL, wrappedHtml, "text/html", "utf-8", null)
            } else if (srcUrl.isNotEmpty()) {
              paramsDelivery.beginLoad()
              loadUrl(srcUrl)
            }
          }
        },
        update = { webView ->
          paramsDelivery.script = paramsScript
          paramsDelivery.deliver(webView)
        },
        modifier = layoutModifier,
      )
    }
  }

  register("HTML", htmlBuilder)

  val iconBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val boundNameKey =
      node.typedStateBindings["value"]?.stateKey
        ?: node.typedStateBindings["name"]?.stateKey
        ?: node.typedStateBindings["text"]?.stateKey
    val boundNameVal =
      if (!boundNameKey.isNullOrEmpty()) context.observeControlState(boundNameKey).value ?: ""
      else ""
    val rawName = boundNameVal.ifEmpty {
      node.textValueStr(vp)
        ?: node.formFieldNameStr(vp).takeIf { it.isNotEmpty() }
        ?: node.componentProp(vp, "name")
        ?: ""
    }
    val resolvedIcon = SemanticIcons.resolve(rawName)
    val resolvedName = resolvedIcon.material
    // An outline alias (`favorite_border`) draws the outline unless the node sets a fill.
    val iconFill =
      node.iconFillVal(vp).let { fill ->
        if (fill == IconFill.ICON_FILL_UNSPECIFIED && resolvedIcon.impliesOutline) {
          IconFill.ICON_FILL_OUTLINE
        } else {
          fill
        }
      }
    // Explicit width, then the typed size, then the font size.
    val explicitSizeDp =
      node.widthDp(vp, context.viewportState)
        ?: iconComponentSizeDp(node.sizeVal(vp))
        ?: node.fontSizeSp(vp, context.viewportState)?.value?.dp
        ?: 20.dp
    // A hovered / pressed ancestor's color when the icon takes its color from it (CSS
    // inheritance), else its own or inherited color.
    val tintColor: Color =
      env?.interactionTextColor?.takeIf { node.takesTextColorFrom(it.ownerId, vp) }?.color
        ?: node.textColorVal(vp, context.viewportState)
        ?: env?.interactionTextColor?.color
        ?: MaterialTheme.colorScheme.onSurface
    val layoutDir = env?.layoutDirection ?: LocalLayoutDirection.current
    val cssWeight = node.fontWeightVal(vp)?.weight ?: 0
    val bundleGlyph = SemanticIcons.resolveBundleGlyph(rawName, iconFill, cssWeight)
    val shouldMirror =
      layoutDir == androidx.compose.ui.unit.LayoutDirection.Rtl &&
        (node.mirrorInRtlVal(vp) || (bundleGlyph?.mirrorRtl ?: resolvedIcon.mirrorsInRtl))
    val outlinePath =
      if (bundleGlyph == null && iconFill == IconFill.ICON_FILL_OUTLINE) {
        SemanticIcons.resolveOutlineSvgPath(resolvedName)
      } else {
        null
      }
    val svgPathData =
      if (bundleGlyph == null) outlinePath ?: SemanticIcons.resolveSvgPath(resolvedName) else null
    val isOutlineTag =
      outlinePath != null || (bundleGlyph != null && iconFill == IconFill.ICON_FILL_OUTLINE)
    val tagLabel = resolvedName.removePrefix("app:")
    val iconMod =
      layoutModifier
        .size(explicitSizeDp)
        .testTag(if (isOutlineTag) "aether_icon:$tagLabel:outline" else "aether_icon:$tagLabel")
        // The icon is announced by its label (never its name) or not at all: the generic a11y
        // layer already puts `a11y_label` / `a11y_hidden` on this node, and this keeps the
        // name-as-text fallback below out of the semantics tree.
        .clearAndSetSemantics {}
    if (resolvedName.isEmpty() && bundleGlyph == null) {
      // An `sf:` name has no Material glyph: the icon keeps its box and draws nothing.
      Box(modifier = iconMod)
    } else if (bundleGlyph != null) {
      Canvas(modifier = iconMod) {
        val scaleX = (size.width / bundleGlyph.viewBoxW) * (if (shouldMirror) -1f else 1f)
        val scaleY = size.height / bundleGlyph.viewBoxH
        withTransform({
          if (shouldMirror) {
            translate(left = size.width, top = 0f)
          }
          scale(scaleX, scaleY, pivot = androidx.compose.ui.geometry.Offset.Zero)
          if (bundleGlyph.viewBoxMinX != 0f || bundleGlyph.viewBoxMinY != 0f) {
            translate(left = -bundleGlyph.viewBoxMinX, top = -bundleGlyph.viewBoxMinY)
          }
        }) {
          for (bp in bundleGlyph.paths) {
            val baseColor = if (bp.argb != 0) Color(bp.argb.toLong() and 0xFFFFFFFFL) else tintColor
            val pathColor =
              if (bp.opacity < 1f) baseColor.copy(alpha = baseColor.alpha * bp.opacity)
              else baseColor
            drawPath(path = bp.path, color = pathColor)
          }
        }
      }
    } else if (svgPathData != null) {
      val vectorPath = remember(svgPathData) { getOrParseSvgPath(svgPathData) }
      Canvas(modifier = iconMod) {
        val scaleX = (size.width / 24f) * (if (shouldMirror) -1f else 1f)
        val scaleY = size.height / 24f
        withTransform({
          if (shouldMirror) {
            translate(left = size.width, top = 0f)
          }
          scale(scaleX, scaleY, pivot = androidx.compose.ui.geometry.Offset.Zero)
        }) {
          drawPath(path = vectorPath, color = tintColor)
        }
      }
    } else {
      // No path for this name: its Material name as text, inside the icon's box so the
      // semantics above (label or nothing) replace the text's own.
      Box(modifier = iconMod, contentAlignment = Alignment.Center) {
        Text(text = resolvedName, color = tintColor, fontSize = explicitSizeDp.value.sp)
      }
    }
  }
  register("ICON", iconBuilder)

  // NodeType.CAMERA_VIEW: a live viewfinder, matching the web `<video>` preview. The lens comes
  // from the typed `camera_facing` field, never from `component_props`. This used to be a black
  // box with an a11y label and a TODO. Children are overlay UI (a shutter, a hint, a reticle): a
  // column laid over the viewfinder, as web's `.ae-camera-content`; they used to be dropped.
  val cameraViewBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = LocalViewportHandle.current
    val isFront = node.cameraFacing(vp) == 2
    val module = DeviceHardware.viewfinderModule
    val scope = rememberCoroutineScope()
    val namespace = LocalActiveNamespace.current
    val androidContext = LocalContext.current
    val onStateChanged = LocalOnStateStoreChanged.current
    val lifecycleOwner = androidx.compose.ui.platform.LocalLifecycleOwner.current
    val scans = node.findProtoAction(vp, "onBarcodeScanned", viewportState = context.viewportState)
    val onBarcode: ((String, String) -> Unit)? =
      scans?.let {
        { payload, type ->
          val action =
            node.findProtoAction(vp, "onBarcodeScanned", viewportState = context.viewportState)
          if (action != null) {
            scope.launch {
              handleProtoAction(
                action = action,
                stateStore = context.stateStore,
                viewportState = context.viewportState,
                scope = scope,
                navigationListener = context.navigationListener,
                layoutCache = context.layoutCache,
                namespace = namespace,
                context = androidContext,
                onStateChanged = onStateChanged,
                actionKey = "${node.id}:onBarcodeScanned",
                userInitiated = false,
                event = InteractionEvent.of("data" to payload, "type" to type),
              )
            }
          }
        }
      }
    Box(
      modifier =
        layoutModifier.background(Color.Black).semantics {
          contentDescription = if (isFront) "Front camera viewfinder" else "Camera viewfinder"
        }
    ) {
      if (module != null) {
        key(isFront, onBarcode != null) {
          AndroidView(
            factory = { ctx -> module.createViewfinder(ctx, lifecycleOwner, isFront, onBarcode) },
            modifier =
              Modifier.matchParentSize()
                .aetherEmbeddedView(context.viewportState.backdropBlurScope),
            onRelease = { view -> module.releaseViewfinder(view) },
          )
        }
      }
      val overlay = node.children
      if (overlay.isNotEmpty()) {
        Column(modifier = Modifier.matchParentSize()) {
          for (child in overlay) {
            RenderComposeNode(
              node = child,
              viewportState = context.viewportState,
              stateStore = context.stateStore,
              modifier = Modifier,
              parent = node,
              layoutCache = context.layoutCache,
              navigationListener = context.navigationListener,
            )
          }
        }
      }
    }
  }
  register("CAMERA_VIEW", cameraViewBuilder)

  val videoBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = LocalViewportHandle.current
    // Bound `src`/`poster` are resolved by the Rust core into `url`/`media_poster`.
    // Web order: `media_src` first, then `url` (html.rs:5449-5453).
    val videoSrc = node.videoSourceStr(vp) ?: ""
    val videoPoster = node.mediaPosterStr(vp) ?: ""

    val widthAttr = node.widthDp(vp, context.viewportState)?.value
    val heightAttr = node.heightDp(vp, context.viewportState)?.value
    var effectiveModifier = layoutModifier
    if (widthAttr != null && heightAttr != null && widthAttr > 0f && heightAttr > 0f) {
      effectiveModifier = effectiveModifier.aspectRatio(widthAttr / heightAttr)
    }

    val isRobolectric = android.os.Build.FINGERPRINT == "robolectric"
    // Unset `media_controls_visible` means "show controls" (html.rs:5471-5475).
    val controls = node.upb(vp).mediaControlsVisibleVal(vp) ?: true
    val autoPlay = node.upb(vp).mediaAutoPlayVal(vp)
    val isLoop = node.upb(vp).mediaLoopVal(vp)
    val isMuted = node.upb(vp).mediaMutedVal(vp)
    val authoredRate = node.upb(vp).mediaPlaybackRateVal(vp)?.coerceIn(0.25f, 4.0f) ?: 1.0f
    // Until playback is requested the video is a facade (the poster, or the black box when
    // `media_preload` is NONE without one) and no VideoView exists. A VideoView costs a
    // noticeable slice of the first frame and starts buffering on `setVideoURI`, which
    // `preload="none"` (html.rs:5479) forbids until the user asks for playback; with a poster,
    // the facade is what a browser shows anyway. Autoplay creates the player straight away.
    val preload = node.mediaPreloadVal(vp)
    val showsPosterUntilPlay =
      videoShowsPosterUntilPlay(
        poster = videoPoster,
        autoPlay = autoPlay,
        preloadNone = preload == MediaPreload.MEDIA_PRELOAD_NONE,
      )
    var playRequested by remember(node.id) { mutableStateOf(!showsPosterUntilPlay) }
    // Set by a play command, so a player that is still being created or prepared when it
    // arrives starts once it is ready rather than dropping the command.
    var playCommanded by remember(node.id) { mutableStateOf(false) }
    var isPlaying by remember(node.id) { mutableStateOf(autoPlay) }
    var currentMuted by remember(node.id) { mutableStateOf(isMuted) }
    var currentRate by remember(node.id) { mutableStateOf(authoredRate) }
    var isFullscreen by remember(node.id) { mutableStateOf(false) }
    var lastLoadedSrc by remember(node.id) { mutableStateOf("") }
    var bufferedFraction by remember(node.id) { mutableStateOf(0.0) }
    // Entering or leaving fullscreen re-hosts the surface in a new VideoView, which starts
    // from zero: the position to restore once the new player is prepared.
    var resumePositionMs by remember(node.id) { mutableIntStateOf(0) }
    val surfaceReady = rememberReadyAfterFirstFrame(node.id)
    var videoViewRef by remember(node.id) { mutableStateOf<android.widget.VideoView?>(null) }
    var videoMediaPlayerRef by
      remember(node.id) { mutableStateOf<android.media.MediaPlayer?>(null) }
    val scope = rememberCoroutineScope()
    val namespace = LocalActiveNamespace.current
    val androidContext = LocalContext.current
    val onStateChanged = LocalOnStateStoreChanged.current
    // The media session (STATE_SEMANTICS.md §23): this node's fields clamped to the app's media
    // policy and the route's trust, its metadata, and whether the PiP window shows it.
    val (sessionCaps, clampedCaps) =
      node.mediaSessionCaps(vp, context.viewportState.isTrusted, video = true)
    val sessionInfo = node.mediaSessionInfo(vp) ?: MediaSessionInfo()
    val sharedTag = node.sharedElementTagStr(vp) ?: ""
    val pipSurfaceNow = MediaSessions.pipSurface.value
    val shownInPipWindow = pipSurfaceNow != null && MediaSessions.pipOwner() == node.id
    var videoAspect by remember(node.id) { mutableStateOf(0f) }

    fun fireMediaTrigger(trigger: String, vararg extraFields: Pair<String, Any?>) {
      when (trigger) {
        "onPlay" -> MediaSessions.onPlay(node.id, currentMuted)
        "onPause" -> MediaSessions.onPause(node.id)
        "onEnded" -> if (!isPlaying) MediaSessions.onPause(node.id)
        "onTimeUpdate" -> MediaSessions.onProgress(node.id)
      }
      val curSec =
        try {
          (videoViewRef?.currentPosition ?: 0).coerceAtLeast(0) / 1000.0
        } catch (_: Exception) {
          0.0
        }
      val durSec =
        try {
          (videoViewRef?.duration ?: 0).coerceAtLeast(0) / 1000.0
        } catch (_: Exception) {
          0.0
        }
      val bufSec = durSec * bufferedFraction
      if (node.id.isNotEmpty()) {
        context.stateStore.setState("media.${node.id}.currentTime", curSec.toString())
        context.stateStore.setState("media.${node.id}.time", curSec.toString())
        context.stateStore.setState("media.${node.id}.duration", durSec.toString())
        context.stateStore.setState("media.${node.id}.buffered", bufSec.toString())
        context.stateStore.setState(
          "media.${node.id}.playbackRate",
          currentRate.toDouble().toString(),
        )
        context.stateStore.setState("media.${node.id}.muted", currentMuted.toString())
        context.stateStore.setState("media.${node.id}.playing", isPlaying.toString())
        context.stateStore.setState("media.${node.id}.fullscreen", isFullscreen.toString())
      }
      val action = node.findProtoAction(vp, trigger, viewportState = context.viewportState)
      if (action != null) {
        val basePairs =
          mutableListOf<Pair<String, Any?>>(
            "currentTime" to curSec,
            "duration" to durSec,
            "buffered" to bufSec,
            "playbackRate" to currentRate.toDouble(),
            "muted" to currentMuted,
            "playing" to isPlaying,
            "fullscreen" to isFullscreen,
          )
        basePairs.addAll(extraFields)
        val event = InteractionEvent.of(*basePairs.toTypedArray())
        scope.launch {
          handleProtoAction(
            action = action,
            stateStore = context.stateStore,
            viewportState = context.viewportState,
            scope = scope,
            navigationListener = context.navigationListener,
            layoutCache = context.layoutCache,
            namespace = namespace,
            context = androidContext,
            onStateChanged = onStateChanged,
            actionKey = "${node.id}:$trigger",
            userInitiated = false,
            event = event,
          )
        }
      }
    }

    fun currentPositionMs(): Int =
      try {
        (videoViewRef?.currentPosition ?: 0).coerceAtLeast(0)
      } catch (_: Exception) {
        0
      }

    fun applyPlaybackRate(mp: android.media.MediaPlayer?, rate: Float, shouldKeepPaused: Boolean) {
      if (mp == null || android.os.Build.VERSION.SDK_INT < 23) return
      try {
        val clamped = rate.coerceIn(0.25f, 4.0f)
        mp.playbackParams = mp.playbackParams.setSpeed(clamped)
        // Android's MediaPlayer.setPlaybackParams starts playback automatically if paused;
        // pause immediately if the video was not supposed to be playing.
        if (shouldKeepPaused && mp.isPlaying) {
          mp.pause()
        }
      } catch (_: Exception) {}
    }

    // `media_object_fit` (html.rs:5486-5487): VideoView always letterboxes (`contain`).
    // `cover` is approximated by clipping the wrapper so the surface can overflow it.
    val objectFit = node.mediaObjectFitStr(vp)
    val coverFit = objectFit == "cover" || objectFit == "fill"
    val surfaceModifier =
      if (coverFit) Modifier.fillMaxSize().then(Modifier.clipToBounds()) else Modifier.fillMaxSize()

    LaunchedEffect(isMuted, isLoop, authoredRate) {
      currentMuted = isMuted
      currentRate = authoredRate
      MediaSessions.onMuted(node.id, isMuted)
      videoMediaPlayerRef?.let { mp ->
        try {
          mp.isLooping = isLoop
          val vol = if (isMuted) 0f else 1f
          mp.setVolume(vol, vol)
          // Also when a bound rate returns to 1.0, which must undo an earlier speed-up.
          applyPlaybackRate(mp, authoredRate, shouldKeepPaused = !isPlaying)
        } catch (_: Exception) {}
      }
    }

    LaunchedEffect(videoSrc) {
      val vv = videoViewRef
      if (vv != null && videoSrc.isNotEmpty() && videoSrc != lastLoadedSrc) {
        lastLoadedSrc = videoSrc
        try {
          vv.setVideoURI(android.net.Uri.parse(videoSrc))
          if (autoPlay || playCommanded || isPlaying) {
            vv.start()
          }
        } catch (_: Exception) {}
      }
    }

    LaunchedEffect(isPlaying) {
      while (isPlaying && videoViewRef != null) {
        try {
          val vv = videoViewRef
          if (vv != null && vv.isPlaying) {
            fireMediaTrigger("onTimeUpdate")
          }
        } catch (_: Exception) {}
        delay(250L)
      }
    }

    DisposableEffect(node.id) {
      MediaRegistry.register(
        node.id,
        MediaControllerHandle(
          onPlay = {
            playRequested = true
            playCommanded = true
            isPlaying = true
            try {
              videoViewRef?.start()
            } catch (_: Exception) {}
            fireMediaTrigger("onPlay")
          },
          onPause = {
            playCommanded = false
            isPlaying = false
            try {
              videoViewRef?.pause()
            } catch (_: Exception) {}
            fireMediaTrigger("onPause")
          },
          onStop = {
            playCommanded = false
            isPlaying = false
            try {
              videoViewRef?.pause()
              videoViewRef?.seekTo(0)
            } catch (_: Exception) {}
            fireMediaTrigger("onPause")
          },
          onSeekTo = { seconds ->
            try {
              videoViewRef?.seekTo((seconds.coerceAtLeast(0.0) * 1000.0).toInt())
            } catch (_: Exception) {}
            fireMediaTrigger("onTimeUpdate")
          },
          onSeekBy = { deltaSeconds ->
            try {
              val curMs = videoViewRef?.currentPosition ?: 0
              val videoDurationMs =
                (videoViewRef?.duration ?: Int.MAX_VALUE).let { if (it > 0) it else Int.MAX_VALUE }
              val targetMs = (curMs + (deltaSeconds * 1000.0).toInt()).coerceIn(0, videoDurationMs)
              videoViewRef?.seekTo(targetMs)
            } catch (_: Exception) {}
            fireMediaTrigger("onTimeUpdate")
          },
          onSetMuted = { mutedVal ->
            currentMuted = mutedVal
            try {
              val vol = if (mutedVal) 0f else 1f
              videoMediaPlayerRef?.setVolume(vol, vol)
            } catch (_: Exception) {}
            MediaSessions.onMuted(node.id, currentMuted)
          },
          onToggleMute = {
            val nextMuted = !currentMuted
            currentMuted = nextMuted
            try {
              val vol = if (nextMuted) 0f else 1f
              videoMediaPlayerRef?.setVolume(vol, vol)
            } catch (_: Exception) {}
            MediaSessions.onMuted(node.id, currentMuted)
          },
          onSetVolume = { vol ->
            try {
              val clamped = vol.coerceIn(0f, 1f)
              currentMuted = clamped == 0f
              videoMediaPlayerRef?.setVolume(clamped, clamped)
            } catch (_: Exception) {}
            MediaSessions.onMuted(node.id, currentMuted)
          },
          onSetPlaybackRate = { rate ->
            val clamped = rate.coerceIn(0.25f, 4.0f)
            currentRate = clamped
            applyPlaybackRate(videoMediaPlayerRef, clamped, shouldKeepPaused = !isPlaying)
          },
          onTogglePlay = {
            val currentlyPlaying =
              try {
                videoViewRef?.isPlaying == true || isPlaying
              } catch (_: Exception) {
                isPlaying
              }
            if (currentlyPlaying) {
              playCommanded = false
              isPlaying = false
              try {
                videoViewRef?.pause()
              } catch (_: Exception) {}
              fireMediaTrigger("onPause")
            } else {
              playRequested = true
              playCommanded = true
              isPlaying = true
              try {
                videoViewRef?.start()
              } catch (_: Exception) {}
              fireMediaTrigger("onPlay")
            }
          },
          onEnterFullscreen = {
            if (!isFullscreen) {
              resumePositionMs = currentPositionMs()
              isFullscreen = true
              fireMediaTrigger("onFullscreenChange", "fullscreen" to true)
            }
          },
          onExitFullscreen = {
            if (isFullscreen) {
              resumePositionMs = currentPositionMs()
              isFullscreen = false
              fireMediaTrigger("onFullscreenChange", "fullscreen" to false)
            }
          },
          onToggleFullscreen = {
            val next = !isFullscreen
            resumePositionMs = currentPositionMs()
            isFullscreen = next
            fireMediaTrigger("onFullscreenChange", "fullscreen" to next)
          },
          onEnterPip = { MediaSessions.requestEnterPip(node.id) },
          onExitPip = { MediaSessions.requestExitPip(node.id) },
          onRequestRemotePlayback = {
            RemotePlayback.request(
              androidContext,
              clampedCaps.remotePlayback,
              RemotePlaybackRequest(
                nodeId = node.id,
                src = videoSrc,
                info = sessionInfo,
                positionSeconds = currentPositionMs() / 1000.0,
                castReceiverAppId = MediaSessions.policy.castReceiverAppId,
              ),
            ) { connected, deviceName ->
              context.stateStore.setState("media.${node.id}.remote", connected.toString())
              onStateChanged?.invoke()
              fireMediaTrigger(
                "onRemotePlaybackChange",
                "remote" to connected,
                "deviceName" to deviceName,
              )
            }
          },
          sessionSnapshot = {
            MediaSessionSnapshot(
              positionSeconds = currentPositionMs() / 1000.0,
              durationSeconds =
                try {
                  (videoViewRef?.duration ?: 0).coerceAtLeast(0) / 1000.0
                } catch (_: Exception) {
                  0.0
                },
              playing = isPlaying,
              rate = currentRate,
            )
          },
          supports =
            buildSet {
              add(MediaCapability.PIP)
              if (RemotePlayback.adapterFor(MediaSessions.policy) != null) {
                add(MediaCapability.REMOTE)
              }
            },
        ),
        context.viewportState,
      )
      onDispose {
        MediaRegistry.unregister(node.id, context.viewportState)
        MediaSessions.unmount(node.id)
      }
    }

    @Composable
    fun RenderVideoSurface(boxModifier: Modifier) {
      val showsFacade = showsPosterUntilPlay && !playRequested
      Box(
        modifier =
          boxModifier
            .aetherEmbeddedView(context.viewportState.backdropBlurScope)
            .background(Color.Black)
            .then(
              if (showsFacade) Modifier.clickable(role = Role.Button) { playRequested = true }
              else Modifier
            ),
        contentAlignment = Alignment.Center,
      ) {
        if (!isRobolectric && videoSrc.isNotEmpty() && playRequested) {
          // Until the frame after first composition the Box's black background stands in for
          // the surface, keeping VideoView creation out of the screen's first frame.
          if (surfaceReady) {
            AndroidView(
              factory = { ctx ->
                android.widget.VideoView(ctx).apply {
                  videoViewRef = this
                  lastLoadedSrc = videoSrc
                  try {
                    setVideoURI(android.net.Uri.parse(videoSrc))
                    if (controls) {
                      val mediaController = android.widget.MediaController(ctx)
                      mediaController.setAnchorView(this)
                      setMediaController(mediaController)
                    }
                    setOnPreparedListener { mp ->
                      videoMediaPlayerRef = mp
                      if (mp.videoWidth > 0 && mp.videoHeight > 0) {
                        videoAspect = mp.videoWidth.toFloat() / mp.videoHeight
                      }
                      if (isLoop) mp.isLooping = true
                      if (currentMuted) mp.setVolume(0f, 0f)
                      mp.setOnBufferingUpdateListener { _, percent ->
                        bufferedFraction = (percent.coerceIn(0, 100)) / 100.0
                      }
                      mp.setOnInfoListener { _, what, _ ->
                        when (what) {
                          android.media.MediaPlayer.MEDIA_INFO_BUFFERING_START ->
                            fireMediaTrigger("onWaiting")
                          android.media.MediaPlayer.MEDIA_INFO_BUFFERING_END,
                          android.media.MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START ->
                            fireMediaTrigger("onPlaying")
                        }
                        false
                      }
                      val shouldStart =
                        autoPlay || showsPosterUntilPlay || playCommanded || isPlaying
                      if (currentRate != 1.0f) {
                        applyPlaybackRate(mp, currentRate, shouldKeepPaused = !shouldStart)
                      }
                      if (resumePositionMs > 0) {
                        try {
                          mp.seekTo(resumePositionMs)
                        } catch (_: Exception) {}
                        resumePositionMs = 0
                      }
                      fireMediaTrigger("onLoadedMetadata")
                      // Behind a facade the player only exists because playback was requested,
                      // so it starts; otherwise `autoplay` or a pending play command does.
                      if (shouldStart) {
                        mp.start()
                        isPlaying = true
                        fireMediaTrigger("onPlay")
                      }
                    }
                    setOnCompletionListener {
                      if (!isLoop) {
                        isPlaying = false
                      }
                      fireMediaTrigger("onEnded")
                    }
                  } catch (e: Exception) {
                    Log.e("VideoView playback error", e)
                  }
                }
              },
              modifier = surfaceModifier,
            )
          }
        } else {
          if (videoPoster.isNotEmpty()) {
            ComponentRegistry.get(ClientNodeType.IMAGE.registryKey)
              ?.invoke(node, Modifier.fillMaxSize(), context)
          }
          if (showsFacade && controls) {
            VideoPlayAffordance()
          }
        }

        // Overlay UI layer
        if (node.children.isNotEmpty()) {
          Box(modifier = Modifier.fillMaxSize()) {
            for (child in node.children) {
              RenderComposeNode(
                node = child,
                viewportState = context.viewportState,
                stateStore = context.stateStore,
                modifier = Modifier,
                parent = node,
                layoutCache = context.layoutCache,
                navigationListener = context.navigationListener,
              )
            }
          }
        }
      }
    }

    // Joins (or updates) the session whenever its capabilities or metadata change.
    LaunchedEffect(node.id, sessionCaps, sessionInfo, sharedTag) {
      MediaSessions.mount(
        androidContext,
        node.id,
        sessionCaps,
        sessionInfo,
        sharedTag,
        RegistryMediaSessionPlayer(
          nodeId = node.id,
          viewportState = context.viewportState,
          onTrigger = { trigger, fields -> fireMediaTrigger(trigger, *fields) },
          writeState = { key, value ->
            context.stateStore.setState(key, value)
            onStateChanged?.invoke()
          },
          pipSurface = { RenderVideoSurface(Modifier.fillMaxSize()) },
          aspect = { videoAspect },
          onPipChange = { active ->
            // The PiP window re-hosts the surface in a new VideoView, as fullscreen does.
            resumePositionMs = currentPositionMs()
            if (active) playCommanded = isPlaying
          },
          hasNextTrack =
            node.findProtoAction(vp, "onNextTrack", viewportState = context.viewportState) != null,
          hasPreviousTrack =
            node.findProtoAction(vp, "onPreviousTrack", viewportState = context.viewportState) !=
              null,
        ),
      )
    }

    if (shownInPipWindow) {
      // The PiP window draws this node's surface (`PipOverlay`); one VideoView at a time.
      Box(modifier = effectiveModifier.background(Color.Black))
    } else if (isFullscreen) {
      Dialog(
        onDismissRequest = {
          resumePositionMs = currentPositionMs()
          isFullscreen = false
          fireMediaTrigger("onFullscreenChange", "fullscreen" to false)
        },
        properties = DialogProperties(usePlatformDefaultWidth = false),
      ) {
        RenderVideoSurface(Modifier.fillMaxSize())
      }
    } else {
      RenderVideoSurface(effectiveModifier)
    }
  }

  register("VIDEO", videoBuilder)

  val audioBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val vp = LocalViewportHandle.current
    // Bound `src`/`url` is resolved by the Rust core into `url`.
    val audioSrc = node.urlStr(vp) ?: ""

    val autoPlay = node.upb(vp).mediaAutoPlayVal(vp)
    val isLoop = node.upb(vp).mediaLoopVal(vp)
    val isMuted = node.upb(vp).mediaMutedVal(vp)
    val isRobolectric = android.os.Build.FINGERPRINT == "robolectric"
    // The player's chrome in the theme's colors: a `surface-container` panel, the play button in
    // primary / onPrimary, the position bar in primary over `surface-container-high`, and the
    // time in `on-surface-variant`.
    val colors = context.leanEnv?.colorScheme ?: Theme.colorScheme

    var isPlaying by remember(audioSrc) { mutableStateOf(false) }
    var currentMuted by remember(audioSrc) { mutableStateOf(isMuted) }
    var currentPosition by remember(audioSrc) { mutableIntStateOf(0) }
    var totalDuration by remember(audioSrc) { mutableIntStateOf(0) }
    var mediaPlayer by remember(audioSrc) { mutableStateOf<android.media.MediaPlayer?>(null) }
    val audioScope = rememberCoroutineScope()
    val audioNamespace = LocalActiveNamespace.current
    val audioContext = LocalContext.current
    val audioOnStateChanged = LocalOnStateStoreChanged.current
    // The media session (STATE_SEMANTICS.md §23).
    val (audioSessionCaps, audioClampedCaps) =
      node.mediaSessionCaps(vp, context.viewportState.isTrusted, video = false)
    val audioSessionInfo = node.mediaSessionInfo(vp) ?: MediaSessionInfo()
    val audioSharedTag = node.sharedElementTagStr(vp) ?: ""

    fun fireAudioTrigger(trigger: String, vararg extraFields: Pair<String, Any?>) {
      val curSec = currentPosition / 1000.0
      val durSec = totalDuration / 1000.0
      context.stateStore.setState("media.${node.id}.currentTime", curSec.toString())
      context.stateStore.setState("media.${node.id}.time", curSec.toString())
      context.stateStore.setState("media.${node.id}.duration", durSec.toString())
      context.stateStore.setState("media.${node.id}.muted", currentMuted.toString())
      context.stateStore.setState("media.${node.id}.playing", isPlaying.toString())
      val action =
        node.findProtoAction(vp, trigger, viewportState = context.viewportState) ?: return
      val event =
        InteractionEvent.of(
          "currentTime" to curSec,
          "duration" to durSec,
          "muted" to currentMuted,
          "playing" to isPlaying,
          *extraFields,
        )
      audioScope.launch {
        handleProtoAction(
          action = action,
          stateStore = context.stateStore,
          viewportState = context.viewportState,
          scope = audioScope,
          navigationListener = context.navigationListener,
          layoutCache = context.layoutCache,
          namespace = audioNamespace,
          context = audioContext,
          onStateChanged = audioOnStateChanged,
          actionKey = "${node.id}:$trigger",
          userInitiated = false,
          event = event,
        )
      }
    }

    LaunchedEffect(node.id, isPlaying) {
      if (isPlaying) MediaSessions.onPlay(node.id, currentMuted) else MediaSessions.onPause(node.id)
    }
    LaunchedEffect(node.id, currentMuted) { MediaSessions.onMuted(node.id, currentMuted) }
    LaunchedEffect(node.id, audioSessionCaps, audioSessionInfo, audioSharedTag) {
      MediaSessions.mount(
        audioContext,
        node.id,
        audioSessionCaps,
        audioSessionInfo,
        audioSharedTag,
        RegistryMediaSessionPlayer(
          nodeId = node.id,
          viewportState = context.viewportState,
          onTrigger = { trigger, fields -> fireAudioTrigger(trigger, *fields) },
          writeState = { key, value ->
            context.stateStore.setState(key, value)
            audioOnStateChanged?.invoke()
          },
          hasNextTrack =
            node.findProtoAction(vp, "onNextTrack", viewportState = context.viewportState) != null,
          hasPreviousTrack =
            node.findProtoAction(vp, "onPreviousTrack", viewportState = context.viewportState) !=
              null,
        ),
      )
    }

    DisposableEffect(node.id) {
      MediaRegistry.register(
        node.id,
        MediaControllerHandle(
          onPlay = {
            isPlaying = true
            try {
              mediaPlayer?.start()
            } catch (_: Exception) {}
          },
          onPause = {
            isPlaying = false
            try {
              mediaPlayer?.pause()
            } catch (_: Exception) {}
          },
          onStop = {
            isPlaying = false
            currentPosition = 0
            try {
              mediaPlayer?.pause()
              mediaPlayer?.seekTo(0)
            } catch (_: Exception) {}
          },
          onSeekTo = { seconds ->
            val ms = (seconds.coerceAtLeast(0.0) * 1000.0).toInt()
            currentPosition = ms
            try {
              mediaPlayer?.seekTo(ms)
            } catch (_: Exception) {}
          },
          onSeekBy = { deltaSeconds ->
            val nextMs =
              (currentPosition + (deltaSeconds * 1000.0).toInt()).coerceIn(
                0,
                if (totalDuration > 0) totalDuration else Int.MAX_VALUE,
              )
            currentPosition = nextMs
            try {
              mediaPlayer?.seekTo(nextMs)
            } catch (_: Exception) {}
          },
          onSetMuted = { mutedVal ->
            currentMuted = mutedVal
            try {
              val vol = if (mutedVal) 0f else 1f
              mediaPlayer?.setVolume(vol, vol)
            } catch (_: Exception) {}
          },
          onToggleMute = {
            val nextMuted = !currentMuted
            currentMuted = nextMuted
            try {
              val vol = if (nextMuted) 0f else 1f
              mediaPlayer?.setVolume(vol, vol)
            } catch (_: Exception) {}
          },
          onSetVolume = { vol ->
            try {
              val clamped = vol.coerceIn(0f, 1f)
              currentMuted = clamped == 0f
              mediaPlayer?.setVolume(clamped, clamped)
            } catch (_: Exception) {}
          },
          onSetPlaybackRate = { rate ->
            if (android.os.Build.VERSION.SDK_INT >= 23) {
              try {
                val mp = mediaPlayer
                if (mp != null) {
                  val clamped = rate.coerceIn(0.25f, 4.0f)
                  mp.playbackParams = mp.playbackParams.setSpeed(clamped)
                  if (!isPlaying && mp.isPlaying) {
                    mp.pause()
                  }
                }
              } catch (_: Exception) {}
            }
          },
          onTogglePlay = {
            val nextPlaying = !isPlaying
            isPlaying = nextPlaying
            try {
              if (nextPlaying) mediaPlayer?.start() else mediaPlayer?.pause()
            } catch (_: Exception) {}
          },
          onRequestRemotePlayback = {
            RemotePlayback.request(
              audioContext,
              audioClampedCaps.remotePlayback,
              RemotePlaybackRequest(
                nodeId = node.id,
                src = audioSrc,
                info = audioSessionInfo,
                positionSeconds = currentPosition / 1000.0,
                castReceiverAppId = MediaSessions.policy.castReceiverAppId,
              ),
            ) { connected, deviceName ->
              context.stateStore.setState("media.${node.id}.remote", connected.toString())
              audioOnStateChanged?.invoke()
              fireAudioTrigger(
                "onRemotePlaybackChange",
                "remote" to connected,
                "deviceName" to deviceName,
              )
            }
          },
          sessionSnapshot = {
            MediaSessionSnapshot(
              positionSeconds = currentPosition / 1000.0,
              durationSeconds = totalDuration / 1000.0,
              playing = isPlaying,
            )
          },
        ),
        context.viewportState,
      )
      onDispose {
        MediaRegistry.unregister(node.id, context.viewportState)
        MediaSessions.unmount(node.id)
      }
    }

    if (!isRobolectric && audioSrc.isNotEmpty()) {
      val appCtx = LocalContext.current.applicationContext

      // Creating a MediaPlayer and setting its source bind mediaserver and can touch the
      // network, so both run on the IO pool while the controls below render straight away.
      // An IO thread has no Looper, so MediaPlayer posts its callbacks to the main looper and
      // the listeners may write Compose state directly.
      LaunchedEffect(audioSrc) {
        // Holds the player from the moment it exists, so a cancellation that lands while the
        // IO block is still running (withContext waits for the block before it throws) is
        // still followed by a release.
        var created: android.media.MediaPlayer? = null
        try {
          val mp =
            withContext(Dispatchers.IO) {
              val player = android.media.MediaPlayer()
              created = player
              try {
                if (audioSrc.startsWith("http://") || audioSrc.startsWith("https://")) {
                  player.setDataSource(audioSrc)
                } else {
                  player.setDataSource(appCtx, android.net.Uri.parse(audioSrc))
                }
                if (isLoop) player.isLooping = true
                if (isMuted) player.setVolume(0f, 0f)
                player.setOnPreparedListener { prepared ->
                  totalDuration = prepared.duration
                  MediaSessions.onProgress(node.id)
                  fireAudioTrigger("onLoadedMetadata")
                  if (autoPlay) {
                    prepared.start()
                    isPlaying = true
                    fireAudioTrigger("onPlay")
                  }
                }
                player.setOnCompletionListener {
                  if (!isLoop) {
                    isPlaying = false
                    fireAudioTrigger("onEnded")
                  }
                }
                player.prepareAsync()
              } catch (e: Exception) {
                Log.e("Audio player init failed", e)
              }
              player
            }
          mediaPlayer = mp
          awaitCancellation()
        } finally {
          mediaPlayer = null
          try {
            created?.release()
          } catch (_: Exception) {}
        }
      }

      LaunchedEffect(isPlaying) {
        while (isPlaying && mediaPlayer != null) {
          try {
            mediaPlayer?.let { player ->
              if (player.isPlaying) {
                currentPosition = player.currentPosition
                MediaSessions.onProgress(node.id)
                fireAudioTrigger("onTimeUpdate")
              }
            }
          } catch (_: Exception) {}
          kotlinx.coroutines.delay(250)
        }
      }

      Row(
        modifier =
          layoutModifier
            .fillMaxWidth()
            .background(colors.surfaceContainer, shape = RoundedCornerShape(8.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
      ) {
        Button(
          onClick = {
            mediaPlayer?.let { player ->
              try {
                if (player.isPlaying) {
                  player.pause()
                  isPlaying = false
                } else {
                  player.start()
                  isPlaying = true
                }
              } catch (_: Exception) {}
            }
          },
          colors =
            ButtonDefaults.buttonColors(
              containerColor = colors.primary,
              contentColor = colors.onPrimary,
            ),
        ) {
          Text(if (isPlaying) "⏸" else "▶", color = colors.onPrimary, fontSize = 12.sp)
        }

        val progress =
          if (totalDuration > 0)
            (currentPosition.toFloat() / totalDuration.toFloat()).coerceIn(0f, 1f)
          else 0f
        LinearProgressIndicator(
          progress = progress,
          modifier = Modifier.weight(1f).height(6.dp),
          color = colors.primary,
          trackColor = colors.surfaceContainerHigh,
        )

        val curSec = (currentPosition / 1000)
        val totSec = (totalDuration / 1000)
        Text(
          text =
            String.format(
              "%02d:%02d / %02d:%02d",
              curSec / 60,
              curSec % 60,
              totSec / 60,
              totSec % 60,
            ),
          color = colors.onSurfaceVariant,
          fontSize = 11.sp,
        )
      }
    } else {
      Row(
        modifier =
          layoutModifier
            .fillMaxWidth()
            .background(colors.surfaceContainer, shape = RoundedCornerShape(8.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
      ) {
        Button(
          onClick = {},
          colors =
            ButtonDefaults.buttonColors(
              containerColor = colors.primary,
              contentColor = colors.onPrimary,
            ),
        ) {
          Text("▶", color = colors.onPrimary, fontSize = 12.sp)
        }
        LinearProgressIndicator(
          progress = 0f,
          modifier = Modifier.weight(1f).height(6.dp),
          color = colors.primary,
          trackColor = colors.surfaceContainerHigh,
        )
        Text("00:00 / 00:00", color = colors.onSurfaceVariant, fontSize = 11.sp)
      }
    }
  }

  register("AUDIO", audioBuilder)

  val canvasBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val canvasCommandsB64 = node.componentPropOr("canvas_commands", "")
    if (canvasCommandsB64.isEmpty()) {
      Canvas2D(node = node, layoutModifier = layoutModifier, context = context)
    } else {
      Canvas(modifier = layoutModifier) {
        var activeStrokeColor = Color.Black
        var activeStrokeWidth = 1.0f
        var activeFillColor = Color.Transparent
        var currentPath = Path()

        try {
          val bytes = java.util.Base64.getDecoder().decode(canvasCommandsB64.trim())
          val cmdList =
            ClientProtocolDecoder.decodeCanvasCommandsBuffer(
              DirectJniBridge.nativeDecodeCanvasCommands(bytes)
            )
          for (cmd in cmdList) {
            when (cmd.opCase) {
              ClientCanvasCommand.OpCase.STROKE_STYLE -> {
                val ss = cmd.strokeStyle
                if (ss.color.isNotEmpty())
                  activeStrokeColor = resolveThemeColor(ss.color, context.viewportState)
                activeStrokeWidth = if (ss.width > 0f) ss.width else 1.0f
              }
              ClientCanvasCommand.OpCase.FILL_STYLE -> {
                val fs = cmd.fillStyle
                if (fs.color.isNotEmpty())
                  activeFillColor = resolveThemeColor(fs.color, context.viewportState)
              }
              ClientCanvasCommand.OpCase.BEGIN_PATH -> currentPath = Path()
              ClientCanvasCommand.OpCase.MOVE_TO -> currentPath.moveTo(cmd.moveTo.x, cmd.moveTo.y)
              ClientCanvasCommand.OpCase.LINE_TO -> currentPath.lineTo(cmd.lineTo.x, cmd.lineTo.y)
              ClientCanvasCommand.OpCase.DRAW_RECT -> {
                val r = cmd.drawRect
                drawRect(
                  color = activeFillColor,
                  topLeft = androidx.compose.ui.geometry.Offset(r.x, r.y),
                  size = androidx.compose.ui.geometry.Size(r.w, r.h),
                )
              }
              ClientCanvasCommand.OpCase.CUBIC_TO -> {
                val c = cmd.cubicTo
                currentPath.cubicTo(c.cp1X, c.cp1Y, c.cp2X, c.cp2Y, c.x, c.y)
              }
              ClientCanvasCommand.OpCase.STROKE ->
                drawPath(
                  path = currentPath,
                  color = activeStrokeColor,
                  style = Stroke(width = activeStrokeWidth),
                )
              ClientCanvasCommand.OpCase.FILL ->
                drawPath(path = currentPath, color = activeFillColor)
              ClientCanvasCommand.OpCase.OP_NOT_SET -> {}
            }
          }
        } catch (e: Exception) {
          // Ignore malformed canvas command payload
        }
      }
    }
  }

  register("CANVAS", canvasBuilder)
}

/**
 * False in the frame in which a node keyed by [key] first composes, true from the next frame on.
 *
 * Builders that host an expensive platform view (WebView, VideoView) render a same-size placeholder
 * while this is false, so creating the view does not lengthen the frame that first shows a screen.
 */
@Composable
internal fun rememberReadyAfterFirstFrame(key: Any): Boolean {
  var ready by remember(key) { mutableStateOf(false) }
  LaunchedEffect(key) {
    withFrameNanos {}
    ready = true
  }
  return ready
}

/**
 * Whether a video shows a facade -- its [poster], or a black box with [preloadNone] and no poster
 * -- instead of a player until playback is requested by a tap or a play command.
 *
 * Autoplay always gets a player straight away. Without a poster and without `preload="none"` there
 * is nothing to stand in for the first frame of the video, so the player is created immediately.
 */
internal fun videoShowsPosterUntilPlay(
  poster: String,
  autoPlay: Boolean,
  preloadNone: Boolean,
): Boolean = !autoPlay && (preloadNone || poster.isNotEmpty())

/** The centered play button drawn over a video facade when the video has controls. */
@Composable
private fun VideoPlayAffordance() {
  Box(
    modifier = Modifier.size(56.dp).background(Color.Black.copy(alpha = 0.55f), CircleShape),
    contentAlignment = Alignment.Center,
  ) {
    Text("▶", color = Color.White, fontSize = 24.sp)
  }
}

/** Result of [loadImageSource]; `skipped` means "no verdict" (e.g. network under Robolectric). */
/**
 * Extracts `<scheme>://<name>` when [url] is a CDN or relative `/_aether/assets/<scheme>/<name>`
 * path (stripping `.svg` or `.png`), else returns `null`.
 */
private fun parseHostAssetPath(url: String): String? {
  val marker = "/_aether/assets/"
  val idx = url.indexOf(marker)
  if (idx < 0) return null
  if (idx > 0 && !url.startsWith("http://") && !url.startsWith("https://")) return null
  val rest = url.substring(idx + marker.length).substringBefore('?').substringBefore('#')
  val slash = rest.indexOf('/')
  if (slash <= 0 || slash == rest.length - 1) return null
  val scheme = rest.substring(0, slash).lowercase()
  if (scheme.isEmpty() || !scheme.all { it.isLetterOrDigit() || it == '_' || it == '-' }) {
    return null
  }
  var name = rest.substring(slash + 1).trim()
  if (name.endsWith(".svg", ignoreCase = true)) {
    name = name.dropLast(4)
  } else if (name.endsWith(".png", ignoreCase = true)) {
    name = name.dropLast(4)
  }
  if (name.isEmpty() || name.contains("..")) return null
  return "$scheme://$name"
}

/**
 * Whether [url] names an image source the host resolves (a custom `<scheme>://<name>` URI or a
 * `/_aether/assets/<scheme>/<name>` path) rather than a plain network, asset or inline (`data:`)
 * image.
 */
internal fun isHostImageSource(url: String): Boolean {
  if (parseHostAssetPath(url) != null) return true
  val colon = url.indexOf("://")
  if (colon <= 0) return false
  return when (url.substring(0, colon).lowercase()) {
    "http",
    "https",
    "asset",
    "file",
    "content" -> false
    else -> true
  }
}

/**
 * Loads a host image source: the host's [com.google.aetherux.adapter.ImageSourceResolver] first,
 * then, for any custom `<scheme>://[<bundle>/]<name>` URI, the app drawable of that name.
 */
internal suspend fun loadHostImageSource(
  url: String,
  androidCtx: android.content.Context,
  scope: Long? = null,
): LoadedImageSource {
  val cacheKey = ImageCache.cacheKey(url, scope)
  val canonicalUrl = parseHostAssetPath(url) ?: url
  val resolver = com.google.aetherux.adapter.PlatformAdapterRegistry.imageSourceResolver
  if (resolver != null) {
    val bitmap =
      withContext(Dispatchers.IO) {
        try {
          resolver.load(canonicalUrl, androidCtx)
            ?: if (canonicalUrl != url) resolver.load(url, androidCtx) else null
        } catch (e: Exception) {
          Log.v { "Host image source failed for '$url': ${e.message}" }
          null
        }
      }
    if (bitmap != null) {
      bitmapCache[cacheKey] = bitmap
      return LoadedImageSource(bitmap = bitmap)
    }
  }
  val colonIdx = canonicalUrl.indexOf("://")
  if (colonIdx > 0) {
    val scheme = canonicalUrl.substring(0, colonIdx).lowercase()
    if (scheme !in setOf("http", "https", "asset", "file", "content")) {
      // `<scheme>://<bundle>/<name>` may name an iOS bundle; Android only uses the leaf name.
      val rawName = canonicalUrl.substring(colonIdx + 3).substringAfterLast('/').trim()
      if (rawName.isNotEmpty()) {
        for (candidate in listOf(rawName, rawName.lowercase())) {
          @Suppress("DiscouragedApi")
          val resId =
            androidCtx.applicationContext.resources.getIdentifier(
              candidate,
              "drawable",
              androidCtx.packageName,
            )
          if (resId != 0) return LoadedImageSource(resourceId = resId)
        }
      }
    }
  }
  return LoadedImageSource(failed = true)
}

internal data class LoadedImageSource(
  val bitmap: android.graphics.Bitmap? = null,
  val svg: String? = null,
  val resourceId: Int = 0,
  val failed: Boolean = false,
  val skipped: Boolean = false,
)

/**
 * The image loader shared by the main source, the `image_full_res_url` lightbox source, gallery
 * pages and URL placeholders. Order of resolution is unchanged from the original inline loader:
 * memory cache, `asset://` (layout-cache asset, OTA dir, drawable), network (disk cache with
 * expiry, then `java.net.URL`), else a drawable named after the URL. Successful bitmaps are put in
 * [bitmapCache]. A network download is made as [fetchOptions] ask (`fetch_priority`,
 * `cross_origin_mode`, `referrer_policy`; see [fetchImageBytes]). [scope] is the app the image
 * belongs to ([ImageCache.source]).
 */
internal suspend fun loadImageSource(
  url: String,
  nodeId: String,
  androidCtx: android.content.Context,
  layoutCache: LayoutCache?,
  postProcessProps: Map<String, String> = emptyMap(),
  fetchOptions: ImageFetchOptions = ImageFetchOptions.DEFAULT,
  scope: Long? = null,
  stateStore: StateStore? = null,
  blobOwner: BlobOwner? = null,
): LoadedImageSource {
  val rawLoaded =
    loadRawImageSource(url, nodeId, androidCtx, layoutCache, fetchOptions, scope, stateStore, blobOwner)
  val rawBitmap = rawLoaded.bitmap ?: return rawLoaded
  val postProcessor = PlatformAdapterRegistry.imagePostProcessor ?: return rawLoaded
  if (postProcessProps.isEmpty()) return rawLoaded
  val processed: android.graphics.Bitmap =
    withContext<android.graphics.Bitmap>(Dispatchers.Default) {
      postProcessor.process(rawBitmap, postProcessProps, androidCtx)
    }
  return if (processed !== rawBitmap) rawLoaded.copy(bitmap = processed) else rawLoaded
}

private suspend fun loadRawImageSource(
  url: String,
  nodeId: String,
  androidCtx: android.content.Context,
  layoutCache: LayoutCache?,
  fetchOptions: ImageFetchOptions,
  scope: Long?,
  stateStore: StateStore? = null,
  blobOwner: BlobOwner? = null,
): LoadedImageSource {
  if (url.isEmpty()) return LoadedImageSource(failed = true)
  if (url.startsWith(AetherBlobRegistry.URL_PREFIX)) {
    val blobId =
      AetherBlobRegistry.extractBlobIdFromUrl(url) ?: return LoadedImageSource(failed = true)
    val store = stateStore ?: return LoadedImageSource(failed = true)
    val owner = blobOwner ?: return LoadedImageSource(failed = true)
    if (!owner.isTrusted || owner.isMcpGuest) return LoadedImageSource(failed = true)
    val bmp =
      withContext(Dispatchers.IO) {
        val handle = AetherBlobRegistry.stat(store, blobId, owner) ?: return@withContext null
        if (!AetherBlobRegistry.isSafeImageMime(handle.mimeType)) return@withContext null
        val bytes = AetherBlobRegistry.read(store, blobId, owner) ?: return@withContext null
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
      }
    return if (bmp != null) LoadedImageSource(bitmap = bmp) else LoadedImageSource(failed = true)
  }
  if (url.startsWith("data:image")) {
    val bmp = decodeDataUriBitmap(url)
    return if (bmp != null) LoadedImageSource(bitmap = bmp) else LoadedImageSource(failed = true)
  }
  // Worked out now: a developer host's session may open or close before the load ends.
  val (cacheKey, networkUrl) = ImageCache.source(url, scope)
  val inSession = ImageCache.isSessionKey(cacheKey)
  bitmapCache[cacheKey]?.let {
    return LoadedImageSource(bitmap = it)
  }
  @Suppress("DiscouragedApi") val resources = androidCtx.applicationContext.resources
  val isAssetScheme = url.startsWith("asset://")
  val isNetwork = url.startsWith("http://") || url.startsWith("https://") || url.startsWith("/")

  if (!isAssetScheme && isHostImageSource(url)) {
    val hostLoaded = loadHostImageSource(url, androidCtx, scope)
    if (!hostLoaded.failed || !isNetwork) {
      return hostLoaded
    }
  }

  if (isAssetScheme) {
    val assetName = url.substring("asset://".length).trim()
    var decodedBitmap: android.graphics.Bitmap? = null
    var svgContent: String? = null

    val resolvedPath = layoutCache?.resolveAsset(assetName)
    val resolvedFile = if (resolvedPath != null) java.io.File(resolvedPath) else null
    if (resolvedFile != null && resolvedFile.exists()) {
      decodedBitmap =
        withContext(Dispatchers.IO) {
          try {
            val fileBytes = resolvedFile.readBytes()
            val str = String(fileBytes, Charsets.UTF_8)
            if (str.contains("<svg")) {
              svgContent = str
              null
            } else {
              BitmapFactory.decodeByteArray(fileBytes, 0, fileBytes.size)
            }
          } catch (e: Exception) {
            // `v`, not `w`: this runs once per image node per recomposition, and the asset
            // name is server-authored. The loader still falls through to the OTA directory
            // and then to a drawable, and reports `failed` only if neither produces one.
            Log.v { "Layout-cache asset read failed for '$assetName': ${e.message}" }
            null
          }
        }
    }

    if (decodedBitmap == null && svgContent == null) {
      val otaFile = java.io.File(androidCtx.filesDir, "aether_ota_assets/$assetName")
      if (otaFile.exists()) {
        decodedBitmap =
          withContext(Dispatchers.IO) {
            try {
              val fileBytes = otaFile.readBytes()
              val str = String(fileBytes, Charsets.UTF_8)
              if (str.contains("<svg")) {
                svgContent = str
                null
              } else {
                BitmapFactory.decodeByteArray(fileBytes, 0, fileBytes.size)
              }
            } catch (e: Exception) {
              // Same per-node path as the layout-cache read above, so also `v`. `e.message`
              // here comes from the local file layer, not from a server response.
              Log.v { "OTA asset read failed for '$assetName': ${e.message}" }
              null
            }
          }
      }
    }

    if (decodedBitmap == null && svgContent == null) {
      val apkAssetPath = assetName.removePrefix("/")
      if (apkAssetPath.isNotEmpty()) {
        decodedBitmap =
          withContext(Dispatchers.IO) {
            try {
              val fileBytes = androidCtx.assets.open(apkAssetPath).use { it.readBytes() }
              val str = String(fileBytes, Charsets.UTF_8)
              if (str.contains("<svg") || apkAssetPath.endsWith(".svg")) {
                svgContent = str
                null
              } else {
                BitmapFactory.decodeByteArray(fileBytes, 0, fileBytes.size)
              }
            } catch (e: Exception) {
              Log.v { "APK asset read failed for '$apkAssetPath': ${e.message}" }
              null
            }
          }
      }
    }

    if (decodedBitmap != null) {
      bitmapCache[cacheKey] = decodedBitmap
      return LoadedImageSource(bitmap = decodedBitmap)
    }
    if (svgContent != null) return LoadedImageSource(svg = svgContent)
    val resId = resources.getIdentifier(assetName, "drawable", androidCtx.packageName)
    return if (resId != 0) LoadedImageSource(resourceId = resId)
    else LoadedImageSource(failed = true)
  }

  if (isNetwork) {
    val isRobolectric = android.os.Build.FINGERPRINT == "robolectric"
    if (isRobolectric) return LoadedImageSource(skipped = true)

    if (!inSession && url.startsWith("/") && !url.startsWith("//")) {
      val apkAssetPath = url.removePrefix("/").substringBefore("?").substringBefore("#")
      if (apkAssetPath.isNotEmpty()) {
        val (localBitmap, localSvg) =
          withContext(Dispatchers.IO) {
            try {
              val resolvedCachePath = layoutCache?.resolveAsset(apkAssetPath)
              val bytes =
                if (resolvedCachePath != null && java.io.File(resolvedCachePath).exists()) {
                  java.io.File(resolvedCachePath).readBytes()
                } else {
                  androidCtx.assets.open(apkAssetPath).use { it.readBytes() }
                }
              val str = String(bytes, Charsets.UTF_8)
              if (str.contains("<svg") || apkAssetPath.endsWith(".svg")) {
                Pair<android.graphics.Bitmap?, String?>(null, str)
              } else {
                Pair<android.graphics.Bitmap?, String?>(
                  BitmapFactory.decodeByteArray(bytes, 0, bytes.size),
                  null,
                )
              }
            } catch (e: Exception) {
              Pair<android.graphics.Bitmap?, String?>(null, null)
            }
          }
        if (localSvg != null) return LoadedImageSource(svg = localSvg)
        if (localBitmap != null) {
          bitmapCache[cacheKey] = localBitmap
          return LoadedImageSource(bitmap = localBitmap)
        }
      }
    }

    val (decodedBitmap, downloadedSvg) =
      withContext(Dispatchers.IO) {
        var resolvedUrl = ""
        try {
          val urlHash = ImageCache.hashUrl(url)
          val cacheDir = java.io.File(androidCtx.cacheDir, "aether_image_cache")
          if (!cacheDir.exists()) cacheDir.mkdirs()

          val cacheFile = java.io.File(cacheDir, urlHash)
          val metaFile = java.io.File(cacheDir, "${urlHash}.meta")
          fun persist(bytes: ByteArray) {
            if (inSession) return
            cacheFile.writeBytes(bytes)
            val expiresAt =
              System.currentTimeMillis() + (ImageCache.cacheExpirationDays * 24L * 60 * 60 * 1000)
            metaFile.writeText(expiresAt.toString())
          }

          if (!inSession && cacheFile.exists() && metaFile.exists()) {
            val metaContent = metaFile.readText()
            val expiresAt = metaContent.toLongOrNull() ?: 0L
            if (System.currentTimeMillis() < expiresAt) {
              val fileBytes = cacheFile.readBytes()
              val str = String(fileBytes, Charsets.UTF_8)
              if (str.contains("<svg")) {
                return@withContext Pair<android.graphics.Bitmap?, String?>(null, str)
              } else {
                val decoded = BitmapFactory.decodeByteArray(fileBytes, 0, fileBytes.size)
                if (decoded != null) {
                  return@withContext Pair<android.graphics.Bitmap?, String?>(decoded, null)
                }
              }
            } else {
              cacheFile.delete()
              metaFile.delete()
            }
          }

          resolvedUrl =
            networkUrl
              ?: return@withContext Pair<android.graphics.Bitmap?, String?>(null, null)
          Log.v { "Fetching network image node=$nodeId from: $resolvedUrl" }
          val bytes =
            ImageFetchPriority.schedule(fetchOptions.fetchPriority) {
              fetchImageBytes(resolvedUrl, fetchOptions)
            }
          val str = String(bytes, Charsets.UTF_8)
          if (str.contains("<svg") || url.endsWith(".svg")) {
            persist(bytes)
            Pair<android.graphics.Bitmap?, String?>(null, str)
          } else {
            val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            if (decoded != null) {
              persist(bytes)
              Pair<android.graphics.Bitmap?, String?>(decoded, null)
            } else {
              Pair<android.graphics.Bitmap?, String?>(null, null)
            }
          }
        } catch (e: Exception) {
          // Per image node, and the throwable's message carries the resolved URL, so this
          // cannot be `e`: it would put a URL in logcat once per node per recomposition.
          Log.v { "Network image load failed for '$resolvedUrl': ${e.message}" }
          Pair<android.graphics.Bitmap?, String?>(null, null)
        }
      }

    if (downloadedSvg != null) {
      Log.v { "Loaded SVG content for node=$nodeId (len=${downloadedSvg.length})" }
      return LoadedImageSource(svg = downloadedSvg)
    }
    if (decodedBitmap != null) {
      Log.v { "Decoded bitmap for node=$nodeId (${decodedBitmap.width}x${decodedBitmap.height})" }
      bitmapCache[cacheKey] = decodedBitmap
      return LoadedImageSource(bitmap = decodedBitmap)
    }
    Log.v { "Network image produced nothing usable for node=$nodeId" }
    return LoadedImageSource(failed = true)
  }

  val resId = resources.getIdentifier(url, "drawable", androidCtx.packageName)
  return if (resId != 0) LoadedImageSource(resourceId = resId) else LoadedImageSource(failed = true)
}

/**
 * Decodes local `asset://` image [url] into [bitmapCache] on the calling (background) thread, with
 * the resolution order of [loadImageSource]'s `asset://` branch: the layout-cache asset, then the
 * OTA asset directory. Returns whether [url] is now in [bitmapCache].
 *
 * The flat cold boot runs this on the prefetch thread so `FlatImageLoader.bind` on the UI thread
 * finds the bitmaps cached and launches no load coroutine (whose first launch also loads the
 * kotlinx-coroutines classes on the UI thread). SVG documents, drawables, network and `data:`
 * images are left to the loader.
 */
internal fun prewarmLocalAssetImage(
  url: String,
  androidCtx: android.content.Context,
  layoutCache: LayoutCache?,
): Boolean {
  if (!url.startsWith("asset://")) return false
  if (bitmapCache[url] != null) return true
  val assetName = url.substring("asset://".length).trim()
  val layoutCachePath = layoutCache?.resolveAsset(assetName)
  val candidates =
    arrayOf(
      layoutCachePath?.let { java.io.File(it) },
      java.io.File(androidCtx.filesDir, "aether_ota_assets/$assetName"),
    )
  for (file in candidates) {
    if (file == null || !file.exists()) continue
    val bytes =
      try {
        file.readBytes()
      } catch (e: java.io.IOException) {
        Log.v { "Prewarm asset read failed for '$assetName': ${e.message}" }
        continue
      }
    // The loader keeps an SVG document on its own path and stops looking.
    if (String(bytes, Charsets.UTF_8).contains("<svg")) return false
    val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: continue
    bitmapCache[url] = decoded
    return true
  }
  return false
}

/** Decodes a `data:image/...;base64,...` URI to a bitmap; null for anything else or on failure. */
internal fun decodeDataUriBitmap(dataUri: String): android.graphics.Bitmap? {
  bitmapCache[dataUri]?.let {
    return it
  }
  val comma = dataUri.indexOf(',')
  if (comma < 0 || !dataUri.substring(0, comma).contains(";base64")) return null
  return try {
    val bytes =
      android.util.Base64.decode(dataUri.substring(comma + 1), android.util.Base64.DEFAULT)
    val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    if (decoded != null) {
      bitmapCache[dataUri] = decoded
    }
    decoded
  } catch (e: Exception) {
    // Per image node, and the URI itself is server-authored content, so `v`. The caller
    // renders its placeholder instead.
    Log.v { "Data URI image decode failed: ${e.message}" }
    null
  }
}

// --- Inline SVG Parser & Vector Composables ---
data class SvgPathInfo(val path: androidx.compose.ui.graphics.Path, val color: Color)

data class SvgImageData(
  val viewBoxWidth: Float,
  val viewBoxHeight: Float,
  val paths: List<SvgPathInfo>,
  val viewBoxMinX: Float = 0f,
  val viewBoxMinY: Float = 0f,
)

@Composable
fun RenderSimpleSvg(svgString: String, modifier: Modifier, colorFilter: ColorFilter?) {
  val svgData = remember(svgString) { parseSimpleSvg(svgString) }
  if (svgData != null) {
    androidx.compose.foundation.Canvas(modifier = modifier) {
      val scaleX = if (svgData.viewBoxWidth > 0f) size.width / svgData.viewBoxWidth else 1f
      val scaleY = if (svgData.viewBoxHeight > 0f) size.height / svgData.viewBoxHeight else 1f
      withTransform({
        translate(left = -svgData.viewBoxMinX * scaleX, top = -svgData.viewBoxMinY * scaleY)
        scale(scaleX, scaleY, pivot = androidx.compose.ui.geometry.Offset.Zero)
      }) {
        for (p in svgData.paths) {
          drawPath(path = p.path, color = p.color)
        }
      }
    }
  } else {
    Box(modifier = modifier.background(Color.LightGray))
  }
}

private val SVG_VIEWBOX_REGEX =
  Regex("""viewBox=["']\s*(-?[0-9.]+)[\s,]+(-?[0-9.]+)[\s,]+([0-9.]+)[\s,]+([0-9.]+)\s*["']""")
private val SVG_ROOT_TAG_REGEX = Regex("""<svg[^>]*>""")
private val SVG_STYLE_FILL_REGEX = Regex("""\.([a-zA-Z0-9_-]+)\s*\{[^}]*fill:\s*([^;}]+)""")
private val SVG_PATH_TAG_REGEX = Regex("""<path[^>]*d=["']([^"']+)["'][^>]*>""")
private val SVG_CLASS_ATTR_REGEX = Regex("""class=["']([^"']+)["']""")
private val SVG_FILL_ATTR_REGEX = Regex("""fill=["']([^"']+)["']""")

private class SvgPathCacheEntry(val d: String, val evenOdd: Boolean, val path: Path)

private const val SVG_PATH_CACHE_MASK = 255
private val svgPathCache = arrayOfNulls<SvgPathCacheEntry>(256)

internal fun getOrParseSvgPath(d: String, evenOdd: Boolean = false): Path {
  val h = d.hashCode() * 31 + (if (evenOdd) 1 else 0)
  val idx = (h xor (h ushr 16)) and SVG_PATH_CACHE_MASK
  val existing = svgPathCache[idx]
  if (existing != null && existing.d == d && existing.evenOdd == evenOdd) {
    return existing.path
  }
  val parsed = androidx.compose.ui.graphics.vector.PathParser().parsePathString(d).toPath()
  if (evenOdd) {
    parsed.fillType = androidx.compose.ui.graphics.PathFillType.EvenOdd
  }
  svgPathCache[idx] = SvgPathCacheEntry(d, evenOdd, parsed)
  return parsed
}

fun parseSimpleSvg(svgString: String): SvgImageData? {
  try {
    var viewBoxMinX = 0f
    var viewBoxMinY = 0f
    var viewBoxW = 100f
    var viewBoxH = 100f
    val viewBoxMatch = SVG_VIEWBOX_REGEX.find(svgString)
    if (viewBoxMatch != null) {
      viewBoxMinX = viewBoxMatch.groupValues[1].toFloatOrNull() ?: 0f
      viewBoxMinY = viewBoxMatch.groupValues[2].toFloatOrNull() ?: 0f
      viewBoxW = viewBoxMatch.groupValues[3].toFloatOrNull() ?: 100f
      viewBoxH = viewBoxMatch.groupValues[4].toFloatOrNull() ?: 100f
    }

    var defaultColor = Color.Black
    val rootMatch = SVG_ROOT_TAG_REGEX.find(svgString)
    if (rootMatch != null) {
      val rootFillMatch = SVG_FILL_ATTR_REGEX.find(rootMatch.value)
      if (rootFillMatch != null) {
        parseHexColor(rootFillMatch.groupValues[1])?.let { defaultColor = it }
      }
    }

    val styleFills = mutableMapOf<String, Color>()
    val styleMatches = SVG_STYLE_FILL_REGEX.findAll(svgString)
    for (m in styleMatches) {
      val cls = m.groupValues[1]
      val colorStr = m.groupValues[2].trim()
      val parsedColor = parseHexColor(colorStr)
      if (parsedColor != null) {
        styleFills[cls] = parsedColor
      }
    }

    val paths = mutableListOf<SvgPathInfo>()
    val pathMatches = SVG_PATH_TAG_REGEX.findAll(svgString)
    for (m in pathMatches) {
      val fullTag = m.value
      val dData = m.groupValues[1]
      var pathColor = defaultColor

      val classMatch = SVG_CLASS_ATTR_REGEX.find(fullTag)
      if (classMatch != null) {
        val cls = classMatch.groupValues[1]
        styleFills[cls]?.let { pathColor = it }
      }

      val fillMatch = SVG_FILL_ATTR_REGEX.find(fullTag)
      if (fillMatch != null) {
        val fStr = fillMatch.groupValues[1]
        parseHexColor(fStr)?.let { pathColor = it }
      }

      val composePath = getOrParseSvgPath(dData)
      paths.add(SvgPathInfo(composePath, pathColor))
    }

    if (paths.isNotEmpty()) {
      return SvgImageData(viewBoxW, viewBoxH, paths, viewBoxMinX, viewBoxMinY)
    }
  } catch (e: Exception) {
    // Only the exception type. `PathParser` quotes the offending path data
    // back in its message, and that data came from the server, so logging the
    // message would copy arbitrary response content into logcat on every
    // malformed SVG.
    Log.w("Inline SVG parse failed (${e.javaClass.simpleName}); rendering nothing")
  }
  return null
}

fun parseHexColor(str: String): Color? {
  val clean = str.trim().removePrefix("#")
  if (clean.length == 3) {
    val r = clean[0].toString().repeat(2).toInt(16)
    val g = clean[1].toString().repeat(2).toInt(16)
    val b = clean[2].toString().repeat(2).toInt(16)
    return Color(0xFF000000.toInt() or (r shl 16) or (g shl 8) or b)
  } else if (clean.length == 6) {
    val rgb = clean.toLong(16)
    return Color((0xFF000000 or rgb).toInt())
  } else if (clean.length == 8) {
    val argb = clean.toLong(16)
    return Color(argb.toInt())
  }
  return null
}

/**
 * Wraps bare HTML fragments (`<iframe srcdoc="...">` / `<HTML sourceHTML="...">`) in a standards-
 * mode document with zero body margin and full-height root sizing so percentage-height containers
 * fill the `WebView` viewport identically to Web `<iframe>` embeds.
 */
/**
 * The script that hands an embedded document its `embed_params` (a JSON value), as the web
 * runtime's iframe plugin does: it posts `{type: "aether:params", params}` to the document's
 * window, where the guest's `message` listener receives it. Null when [params] is empty or not
 * valid JSON (the web runtime then posts nothing either). The value is re-serialized from the
 * parsed JSON, so nothing but data reaches the page. Mirrors iOS `embedParamsScript`.
 */
internal fun embedParamsScript(params: String): String? {
  val trimmed = params.trim()
  if (trimmed.isEmpty()) return null
  val json = canonicalJson(trimmed) ?: return null
  // JSON allows U+2028 / U+2029 inside strings; older JavaScript engines end a line there.
  val safe = json.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
  return "window.postMessage({type:'aether:params',params:$safe},'*');"
}

/**
 * [text] re-serialized as canonical JSON (RFC 8259: exactly one value, insignificant whitespace
 * dropped, strings re-escaped), or null when it is not exactly one valid JSON value. The SDK ships
 * no JSON library (`testAndroidSdkContainsZeroOrgJsonUsage`), so this small strict parser validates
 * an embed's params before they reach a page. Mirrors iOS `JSONSerialization` there.
 */
internal fun canonicalJson(text: String): String? {
  val out = StringBuilder(text.length)
  var i = 0
  fun ws() {
    while (
      i < text.length && (text[i] == ' ' || text[i] == '\t' || text[i] == '\n' || text[i] == '\r')
    ) i++
  }
  fun string(): Boolean {
    if (i >= text.length || text[i] != '"') return false
    i++
    out.append('"')
    while (i < text.length) {
      val c = text[i++]
      when {
        c == '"' -> {
          out.append('"')
          return true
        }
        c == '\\' -> {
          if (i >= text.length) return false
          when (val e = text[i++]) {
            '"',
            '\\',
            '/',
            'b',
            'f',
            'n',
            'r',
            't' -> out.append('\\').append(e)
            'u' -> {
              if (i + 4 > text.length) return false
              val hex = text.substring(i, i + 4)
              if (!hex.all { it.isDigit() || it.lowercaseChar() in 'a'..'f' }) return false
              out.append("\\u").append(hex)
              i += 4
            }
            else -> return false
          }
        }
        c < ' ' -> return false
        else -> out.append(c)
      }
    }
    return false
  }
  fun value(depth: Int): Boolean {
    if (depth > 64) return false
    ws()
    if (i >= text.length) return false
    when (text[i]) {
      '"' -> return string()
      '{',
      '[' -> {
        val obj = text[i] == '{'
        val close = if (obj) '}' else ']'
        out.append(text[i++])
        ws()
        if (i < text.length && text[i] == close) {
          out.append(text[i++])
          return true
        }
        while (true) {
          if (obj) {
            ws()
            if (!string()) return false
            ws()
            if (i >= text.length || text[i] != ':') return false
            out.append(text[i++])
          }
          if (!value(depth + 1)) return false
          ws()
          if (i >= text.length) return false
          when (text[i]) {
            ',' -> out.append(text[i++])
            close -> {
              out.append(text[i++])
              return true
            }
            else -> return false
          }
        }
      }
      else -> {
        for (lit in arrayOf("true", "false", "null")) {
          if (text.startsWith(lit, i)) {
            out.append(lit)
            i += lit.length
            return true
          }
        }
        val m = JSON_NUMBER.find(text, i)?.takeIf { it.range.first == i } ?: return false
        out.append(m.value)
        i += m.value.length
        return true
      }
    }
  }
  if (!value(0)) return null
  ws()
  return if (i == text.length) out.toString() else null
}

private val JSON_NUMBER = Regex("-?(?:0|[1-9][0-9]*)(?:\\.[0-9]+)?(?:[eE][+-]?[0-9]+)?")

/**
 * Delivers an embed's `embed_params` script ([embedParamsScript]) to its [WebView] each time a page
 * finishes loading, and again when the params change while it is shown. Mirrors iOS
 * `SwiftUIWebView.Coordinator`'s params delivery.
 */
internal class EmbedParamsDelivery {
  /** The current params script; null for none. */
  var script: String? = null
  private var awaitingInitialLoad = false
  private var onInitialPage = false
  private var delivered: String? = null

  /** Marks the start of a host-initiated document load (`loadUrl` / `loadDataWithBaseURL`). */
  fun beginLoad() {
    awaitingInitialLoad = true
    onInitialPage = false
    delivered = null
  }

  val client =
    object : WebViewClient() {
      override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
        if (!awaitingInitialLoad) {
          // A subsequent in-page navigation left the initial document; stop delivering params.
          onInitialPage = false
        }
      }

      override fun onPageFinished(view: WebView, url: String?) {
        if (awaitingInitialLoad) {
          awaitingInitialLoad = false
          onInitialPage = true
        }
        deliver(view)
      }
    }

  /** Posts [script] into [view]'s initial document if it has loaded and has not received it yet. */
  fun deliver(view: WebView) {
    val s = script ?: return
    if (!onInitialPage || s == delivered) return
    delivered = s
    view.evaluateJavascript(s, null)
  }
}

internal const val HTML_SRCDOC_BASE_URL = "http://localhost:8080/"

internal data class HtmlImageHit(val src: String, val alt: String)

private val HTML_IMG_TAG_REGEX =
  Regex("""<img\b((?:"[^"]*"|'[^']*'|[^>"'])*)/?>""", RegexOption.IGNORE_CASE)
private val HTML_IMG_ATTR_REGEX =
  Regex("""([a-zA-Z_:][\w:.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))""")
private val HTML_IMG_SCHEME_REGEX = Regex("^([a-zA-Z][a-zA-Z0-9+.-]*):")

internal fun isSafeHtmlImageUrl(raw: String): Boolean {
  val trimmed = raw.trim()
  if (trimmed.isEmpty()) return false
  if (trimmed.any { it.code < 0x20 || it.code == 0x7f }) return false
  if (trimmed.startsWith("//") || trimmed.startsWith("/") || trimmed.startsWith("./") || trimmed.startsWith("../")) {
    return true
  }
  val scheme = HTML_IMG_SCHEME_REGEX.find(trimmed)?.groupValues?.get(1)?.lowercase() ?: return true
  return when (scheme) {
    "http", "https", "blob" -> true
    "data" -> trimmed.startsWith("data:image/", ignoreCase = true)
    else -> false
  }
}

private fun decodeBasicHtmlEntities(value: String): String {
  if (!value.contains('&')) return value
  return value
    .replace("&quot;", "\"")
    .replace("&#39;", "'")
    .replace("&apos;", "'")
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&amp;", "&")
}

internal fun resolveHtmlImageLongPressHit(
  hitType: Int,
  hitExtra: String?,
  htmlSource: String,
  baseUrl: String = HTML_SRCDOC_BASE_URL,
): HtmlImageHit? {
  if (
    hitType != WebView.HitTestResult.IMAGE_TYPE &&
      hitType != WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE
  ) {
    return null
  }
  val rawExtra = hitExtra?.trim().orEmpty()
  if (!isSafeHtmlImageUrl(rawExtra)) return null

  val normalizedBase = if (baseUrl.endsWith("/")) baseUrl else "$baseUrl/"
  val relativeFromBase =
    if (rawExtra.startsWith(normalizedBase, ignoreCase = true)) {
      "/" + rawExtra.substring(normalizedBase.length)
    } else {
      null
    }

  if (htmlSource.isNotEmpty()) {
    for (match in HTML_IMG_TAG_REGEX.findAll(htmlSource)) {
      val attrBlock = match.groupValues[1]
      var tagSrc = ""
      var tagAlt = ""
      for (attr in HTML_IMG_ATTR_REGEX.findAll(attrBlock)) {
        val name = attr.groupValues[1].lowercase()
        val rawVal =
          attr.groupValues[2].ifEmpty {
            attr.groupValues[3].ifEmpty { attr.groupValues[4] }
          }
        val decoded = decodeBasicHtmlEntities(rawVal).trim()
        when (name) {
          "src" -> tagSrc = decoded
          "alt" -> tagAlt = decoded
        }
      }
      if (tagSrc.isEmpty()) continue
      if (tagSrc == rawExtra) {
        return HtmlImageHit(src = tagSrc, alt = tagAlt)
      }
      if (
        relativeFromBase != null &&
          (tagSrc == relativeFromBase ||
            tagSrc == relativeFromBase.removePrefix("/") ||
            tagSrc.removePrefix("./") == relativeFromBase.removePrefix("/"))
      ) {
        if (isSafeHtmlImageUrl(tagSrc)) {
          return HtmlImageHit(src = tagSrc, alt = tagAlt)
        }
      }
    }
  }
  return HtmlImageHit(src = rawExtra, alt = "")
}

internal fun wrapSrcDocHtml(html: String): String {
  val trimmed = html.trimStart()
  if (
    trimmed.startsWith("<!doctype", ignoreCase = true) ||
      trimmed.startsWith("<html", ignoreCase = true)
  ) {
    return html
  }
  return "<!DOCTYPE html><html><head><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">" +
    "<style>html,body{margin:0;padding:0;width:100%;height:100%;}body>*:only-child{min-height:100%;height:auto!important;box-sizing:border-box;}</style>" +
    "</head><body>$html</body></html>"
}

internal data class SvgViewBoxTransform(
  val scaleX: Float,
  val scaleY: Float,
  val translateX: Float,
  val translateY: Float,
) {
  fun toSvgPoint(vx: Float, vy: Float): Pair<Float, Float>? {
    if (scaleX <= 0f || scaleY <= 0f) return null
    return ((vx - translateX) / scaleX) to ((vy - translateY) / scaleY)
  }

  fun toViewRect(x: Float, y: Float, w: Float, h: Float): FloatArray =
    floatArrayOf(translateX + x * scaleX, translateY + y * scaleY, w * scaleX, h * scaleY)
}

internal fun parseSvgViewBoxQuad(viewBox: String): FloatArray? {
  if (viewBox.isBlank()) return null
  val parts = viewBox.trim().split(Regex("[\\s,]+")).filter { it.isNotEmpty() }
  if (parts.size < 4) return null
  val minX = parts[0].toFloatOrNull() ?: return null
  val minY = parts[1].toFloatOrNull() ?: return null
  val vbW = parts[2].toFloatOrNull() ?: return null
  val vbH = parts[3].toFloatOrNull() ?: return null
  if (
    !minX.isFinite() ||
      !minY.isFinite() ||
      !vbW.isFinite() ||
      !vbH.isFinite() ||
      vbW <= 0f ||
      vbH <= 0f
  ) {
    return null
  }
  return floatArrayOf(minX, minY, vbW, vbH)
}

internal fun computeSvgViewBoxTransform(
  viewBox: String,
  preserveAspectRatio: String,
  viewW: Float,
  viewH: Float,
): SvgViewBoxTransform {
  if (!viewW.isFinite() || !viewH.isFinite() || viewW <= 0f || viewH <= 0f) {
    return SvgViewBoxTransform(1f, 1f, 0f, 0f)
  }
  val quad = parseSvgViewBoxQuad(viewBox) ?: return SvgViewBoxTransform(1f, 1f, 0f, 0f)
  val vbX = quad[0]
  val vbY = quad[1]
  val vbW = quad[2]
  val vbH = quad[3]
  val sx = viewW / vbW
  val sy = viewH / vbH
  val words =
    preserveAspectRatio.trim().lowercase().split(Regex("\\s+")).filter {
      it.isNotEmpty() && it != "defer"
    }
  val align = words.firstOrNull() ?: "xmidymid"
  val isSlice = words.getOrNull(1) == "slice"
  if (align == "none") {
    return SvgViewBoxTransform(sx, sy, -vbX * sx, -vbY * sy)
  }
  val ax =
    when {
      align.contains("xmin") -> 0f
      align.contains("xmax") -> 1f
      else -> 0.5f
    }
  val ay =
    when {
      align.contains("ymin") -> 0f
      align.contains("ymax") -> 1f
      else -> 0.5f
    }
  val scale = if (isSlice) kotlin.math.max(sx, sy) else kotlin.math.min(sx, sy)
  return SvgViewBoxTransform(
    scaleX = scale,
    scaleY = scale,
    translateX = (viewW - vbW * scale) * ax - vbX * scale,
    translateY = (viewH - vbH * scale) * ay - vbY * scale,
  )
}

/**
 * Applies [computeSvgViewBoxTransform] in canvas pixels when [viewBox] is non-blank, clipping to
 * the canvas bounds before transforming so `slice` and out-of-range shapes do not overflow.
 */
internal fun DrawScope.drawWithSvgViewBox(
  viewBox: String,
  preserveAspectRatio: String,
  block: DrawScope.() -> Unit,
) {
  if (!size.width.isFinite() || !size.height.isFinite() || size.width <= 0f || size.height <= 0f) {
    return
  }
  if (viewBox.isBlank()) {
    block()
    return
  }
  val xf = computeSvgViewBoxTransform(viewBox, preserveAspectRatio, size.width, size.height)
  withTransform({
    clipRect()
    translate(left = xf.translateX, top = xf.translateY)
    scale(scaleX = xf.scaleX, scaleY = xf.scaleY, pivot = Offset.Zero)
  }) {
    block()
  }
}

/**
 * The area of a hit region when `(sx, sy)` hits it, or -1 (`STATE_SEMANTICS.md` §16.1): inside the
 * positive-area bounds, then inside the closed polygon (even-odd) or within `strokeSlop` of the
 * open polyline when the region has an outline. The area is the outline's (shoelace, or length
 * times `2 * strokeSlop`), else `width * height`.
 */
internal fun svgHitRegionAreaAt(region: ClientSvgHitRegion, sx: Float, sy: Float): Float {
  val rw = region.width
  val rh = region.height
  if (
    !(rw > 0f &&
      rh > 0f &&
      sx >= region.x &&
      sx <= region.x + rw &&
      sy >= region.y &&
      sy <= region.y + rh)
  ) {
    return -1f
  }
  val v = region.polygon
  val n = v.size
  val slop = region.strokeSlop
  var area = 0f
  if (slop > 0f && n >= 4 && n % 2 == 0) {
    var near = false
    var i = 0
    while (i + 3 < n) {
      val dx = v[i + 2] - v[i]
      val dy = v[i + 3] - v[i + 1]
      val len2 = dx * dx + dy * dy
      area += kotlin.math.sqrt(len2) * 2f * slop
      val t =
        if (len2 > 0f) (((sx - v[i]) * dx + (sy - v[i + 1]) * dy) / len2).coerceIn(0f, 1f) else 0f
      val qx = v[i] + t * dx - sx
      val qy = v[i + 1] + t * dy - sy
      if (qx * qx + qy * qy <= slop * slop) near = true
      i += 2
    }
    if (!near) return -1f
  } else if (!(slop > 0f) && n >= 6 && n % 2 == 0) {
    var inside = false
    var twice = 0f
    var j = n - 2
    var i = 0
    while (i < n) {
      val xi = v[i]
      val yi = v[i + 1]
      val xj = v[j]
      val yj = v[j + 1]
      if ((yi > sy) != (yj > sy) && sx < (xj - xi) * (sy - yi) / (yj - yi) + xi) inside = !inside
      twice += xj * yi - xi * yj
      j = i
      i += 2
    }
    if (!inside) return -1f
    area = kotlin.math.abs(twice / 2f)
  }
  return if (area > 0f) area else rw * rh
}

/** A hit region's tap rank (§16.1): nodes and the like 0, `edge` 1, `subgraph` 2; lower wins. */
internal fun svgHitRegionRank(kind: String): Int {
  val k = kind.trim()
  return when {
    k.equals("edge", ignoreCase = true) -> 1
    k.equals("subgraph", ignoreCase = true) -> 2
    else -> 0
  }
}

internal fun hitTestSvgRegions(
  regions: List<ClientSvgHitRegion>,
  viewBox: String,
  preserveAspectRatio: String,
  viewW: Float,
  viewH: Float,
  vx: Float,
  vy: Float,
): ClientSvgHitRegion? {
  if (regions.isEmpty()) return null
  val xf = computeSvgViewBoxTransform(viewBox, preserveAspectRatio, viewW, viewH)
  val (sx, sy) = xf.toSvgPoint(vx, vy) ?: return null
  var best: ClientSvgHitRegion? = null
  var bestRank = Int.MAX_VALUE
  var bestArea = Float.POSITIVE_INFINITY
  for (region in regions) {
    val area = svgHitRegionAreaAt(region, sx, sy)
    if (area < 0f) continue
    val rank = svgHitRegionRank(region.kind)
    val wins = best == null || rank < bestRank || (rank == bestRank && area <= bestArea)
    if (wins) {
      best = region
      bestRank = rank
      bestArea = area
    }
  }
  return best
}

@Composable
private fun SvgHitRegionsBox(
  node: UpbNode,
  vp: Long,
  svgElem: ClientSvgElement,
  layoutModifier: Modifier,
  context: ComposeComponentContext,
  content: @Composable (Modifier) -> Unit,
) {
  val env = context.leanEnv
  val density = LocalDensity.current.density.coerceAtLeast(0.001f)
  val coroutineScope = env?.coroutineScope ?: rememberCoroutineScope()
  val namespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val currentPath = env?.activePath ?: LocalActivePath.current
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val androidContext = env?.androidContext ?: LocalContext.current
  val engine = env?.engine ?: LocalEngine.current
  val tapNodeId = node.id(vp)
  val renderFlags = node.renderFlags(vp)
  val hasActions = (renderFlags and RENDER_FLAG_HAS_ACTIONS) != 0L
  val hasTapAction =
    hasActions &&
      (node.scanCanvasActionTriggers(vp, context.viewportState) and CANVAS_ACTION_ON_TAP) != 0
  val linkNav =
    if ((renderFlags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L) node.linkNavigationVal(vp) else null

  fun dispatchRegion(hit: ClientSvgHitRegion, tapXDp: Float, tapYDp: Float) {
    if (!hasTapAction && linkNav == null) return
    performNodeTap(
      node = node,
      vp = vp,
      tapNodeId = tapNodeId,
      hasTapAction = hasTapAction,
      eagerTapAction = null,
      linkNav = linkNav,
      stateStore = context.stateStore,
      viewportState = context.viewportState,
      scope = coroutineScope,
      navigationListener = context.navigationListener,
      layoutCache = context.layoutCache,
      namespace = namespace,
      context = androidContext,
      onStateChanged = onStateChanged,
      engine = engine,
      currentPath = currentPath,
      event =
        InteractionEvent.of(
          "id" to hit.id,
          "kind" to hit.kind,
          "label" to hit.label,
          "callback" to hit.callback,
          "tooltip" to hit.tooltip,
          "from" to hit.fromId,
          "to" to hit.toId,
          "x" to tapXDp.toDouble(),
          "y" to tapYDp.toDouble(),
        ),
    )
  }

  var measuredSizePx by remember(node.handle) { mutableStateOf(IntSize.Zero) }
  val tapModifier =
    Modifier.onSizeChanged { measuredSizePx = it }
      .pointerInput(
        node.handle,
        vp,
        svgElem.viewBox,
        svgElem.preserveAspectRatio,
        svgElem.hitRegions,
      ) {
        detectTapGestures { offset ->
          val viewWDp = size.width.toFloat() / density
          val viewHDp = size.height.toFloat() / density
          val xDp = offset.x / density
          val yDp = offset.y / density
          val hit =
            hitTestSvgRegions(
              regions = svgElem.hitRegions,
              viewBox = svgElem.viewBox,
              preserveAspectRatio = svgElem.preserveAspectRatio,
              viewW = viewWDp,
              viewH = viewHDp,
              vx = xDp,
              vy = yDp,
            )
          if (hit != null) {
            dispatchRegion(hit, xDp, yDp)
          }
        }
      }

  val vbQuad = parseSvgViewBoxQuad(svgElem.viewBox)
  BoxWithConstraints(
    modifier = layoutModifier.then(tapModifier),
    contentAlignment = AbsoluteAlignment.TopLeft,
  ) {
    content(Modifier.fillMaxSize())
    val fallbackWDp =
      if (maxWidth != Dp.Infinity && maxWidth.value > 0f) maxWidth.value else (vbQuad?.get(2) ?: 0f)
    val fallbackHDp =
      if (maxHeight != Dp.Infinity && maxHeight.value > 0f) maxHeight.value
      else (vbQuad?.get(3) ?: 0f)
    val viewWDp = if (measuredSizePx.width > 0) measuredSizePx.width / density else fallbackWDp
    val viewHDp = if (measuredSizePx.height > 0) measuredSizePx.height / density else fallbackHDp
    val xf =
      computeSvgViewBoxTransform(svgElem.viewBox, svgElem.preserveAspectRatio, viewWDp, viewHDp)
    for (hit in svgElem.hitRegions) {
      if (hit.width <= 0f || hit.height <= 0f) continue
      val rect = xf.toViewRect(hit.x, hit.y, hit.width, hit.height)
      val vx = rect[0]
      val vy = rect[1]
      val vw = rect[2].coerceAtLeast(1f)
      val vh = rect[3].coerceAtLeast(1f)
      val a11yName = hit.a11yName
      Box(
        modifier =
          Modifier.absoluteOffset(x = vx.dp, y = vy.dp)
            .size(width = vw.dp, height = vh.dp)
            .semantics {
              role = Role.Button
              contentDescription = a11yName
              if (hit.tooltip.isNotEmpty()) {
                stateDescription = hit.tooltip
              }
              if (hasTapAction || linkNav != null) {
                onClick {
                  dispatchRegion(hit, vx + vw * 0.5f, vy + vh * 0.5f)
                  true
                }
              }
            }
      )
    }
  }
}
