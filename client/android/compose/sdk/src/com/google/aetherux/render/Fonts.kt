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

import android.content.Context
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import java.io.File

/**
 * The fonts the app bundles: the `@font-face` rules of its stylesheets, which the build lists in
 * the design tokens (`DesignTokens.font_faces`) and ships under the `aether_fonts/` asset directory
 * (`<bundles>/aether_fonts/` in the build output).
 *
 * Text draws with a bundled family where its `font-family` names it, and everywhere the default
 * faces would draw when the `font.sans` (or `font.mono`) token names a bundled family first: the
 * app's own font replaces the system font, on the platform text stack (Compose, through
 * [defaultFamilyFor] and the ambient text style `Theme {}` provides) and in FastText alike. With no
 * bundled fonts the platform's own fonts draw, as before.
 *
 * The renderer syncs this from the loaded tokens ([sync], from `Theme {}`); apps only set
 * [fontFileResolver] when their font files do not live in the `aether_fonts/` assets.
 */
object Fonts {
  /**
   * Resolves a face's `src` (its path under the app's font root, e.g. `BrandSans-Regular.ttf`) to a
   * readable font file, or null when the app has none. Null (the default) reads the
   * `aether_fonts/<src>` asset, copied once per app install to no-backup storage (the native text
   * stacks need a file).
   */
  @JvmStatic @Volatile var fontFileResolver: ((src: String) -> File?)? = null

  /** One bundled face whose file resolved. */
  internal class Face(
    val family: String,
    val weight: Int,
    val maxWeight: Int,
    val italic: Boolean,
    val src: String,
    val file: File,
  )

  /** The bundled fonts at one tokens generation. */
  internal class Snapshot(
    val faces: List<Face>,
    val defaultSans: String?,
    val defaultMono: String?,
    /** Compose families by lower-cased family name. */
    val families: Map<String, FontFamily>,
  ) {
    val defaultSansFamily: FontFamily?
      get() = defaultSans?.let { families[it.lowercase()] }

    val defaultMonoFamily: FontFamily?
      get() = defaultMono?.let { families[it.lowercase()] }
  }

  private val EMPTY = Snapshot(emptyList(), null, null, emptyMap())

  @Volatile
  internal var snapshot: Snapshot = EMPTY
    private set

  private var syncedGeneration = Long.MIN_VALUE
  private var syncedResolver: ((String) -> File?)? = null

  /**
   * [family] with the app's default faces in place of the system ones: an unset, default or
   * sans-serif family is the bundled `font.sans` family, monospace the `font.mono` one, when the
   * app bundles them; any other family (and every family without bundled defaults) is unchanged.
   */
  @JvmStatic
  fun defaultFamilyFor(family: FontFamily?): FontFamily? {
    val snap = snapshot
    return when (family) {
      null,
      FontFamily.Default,
      FontFamily.SansSerif -> snap.defaultSansFamily ?: family
      FontFamily.Monospace -> snap.defaultMonoFamily ?: family
      else -> family
    }
  }

  /** The Compose family of bundled family [name] (any case), or null. */
  @JvmStatic fun family(name: String): FontFamily? = snapshot.families[name.trim().lowercase()]

  /**
   * Re-reads the bundled fonts from the core when they changed since the last sync: resolves each
   * face's file, hands it to FastText (`nativeRegisterAppFontFace`) and builds the Compose
   * families. [context] reads the default asset files; a face whose file does not resolve is
   * skipped (its text draws with the platform font), and retried on the next sync.
   */
  @JvmStatic
  @Synchronized
  fun sync(context: Context?): Unit {
    val generation =
      runCatching { DirectJniBridge.nativeAppFontsGeneration() }.getOrNull() ?: return
    val resolver = fontFileResolver
    if (generation == syncedGeneration && resolver === syncedResolver) return
    val encoded = runCatching { DirectJniBridge.nativeAppFontsEncoded() }.getOrDefault("")
    var defaultSans: String? = null
    var defaultMono: String? = null
    val faces = ArrayList<Face>()
    var unresolved = 0
    for (line in encoded.split('\n')) {
      val f = line.split('\t')
      when {
        f.size == 3 && f[0] == "D" && f[1] == "sans" -> defaultSans = f[2]
        f.size == 3 && f[0] == "D" && f[1] == "mono" -> defaultMono = f[2]
        f.size == 6 && f[0] == "F" -> {
          val file = resolveFile(f[5], resolver, context)
          if (file == null) {
            unresolved++
            Log.w("Fonts: no font file for '${f[1]}' (${f[5]}); it draws as the platform font")
            continue
          }
          faces +=
            Face(
              family = f[1],
              weight = f[2].toIntOrNull() ?: 400,
              maxWeight = f[3].toIntOrNull() ?: 0,
              italic = f[4] == "1",
              src = f[5],
              file = file,
            )
        }
      }
    }
    if (faces.isNotEmpty()) {
      // FastText registers the system faces first; the app's then replace a default family's.
      FastTextFontRegistry.ensureInitialized()
      for (face in faces) {
        runCatching {
          DirectJniBridge.nativeRegisterAppFontFace(
            face.file.absolutePath,
            face.family,
            face.weight,
            face.maxWeight,
            face.italic,
          )
        }
      }
    }
    snapshot = Snapshot(faces, defaultSans, defaultMono, buildFamilies(faces))
    // Cached text styles resolved the default families against the previous fonts.
    clearTextStyleCaches()
    // A face that did not resolve (no context yet) is retried on the next sync.
    if (unresolved == 0) {
      syncedGeneration = generation
      syncedResolver = resolver
    }
  }

  private fun resolveFile(src: String, resolver: ((String) -> File?)?, context: Context?): File? {
    if (resolver != null) return runCatching { resolver(src) }.getOrNull()?.takeIf { it.isFile }
    val ctx = context?.applicationContext ?: context ?: return null
    return assetFontFile(ctx, src)
  }

  /** The `aether_fonts/<src>` asset as a file, copied once per app install. */
  private fun assetFontFile(context: Context, src: String): File? {
    val clean = src.trim().trimStart('/')
    if (clean.isEmpty() || clean.split('/').any { it == ".." }) return null
    val stamp =
      runCatching {
          @Suppress("DEPRECATION")
          context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime
        }
        .getOrDefault(0L)
    val dest = File(File(context.noBackupFilesDir, "aether_fonts/$stamp"), clean)
    if (dest.isFile && dest.length() > 0L) return dest
    return runCatching {
        dest.parentFile?.mkdirs()
        val tmp = File(dest.path + ".tmp")
        context.assets.open("$ASSET_DIR/$clean").use { input ->
          tmp.outputStream().use { out -> input.copyTo(out) }
        }
        if (!tmp.renameTo(dest)) tmp.delete()
        dest.takeIf { it.isFile }
      }
      .getOrNull()
  }

  @OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
  private fun buildFamilies(faces: List<Face>): Map<String, FontFamily> {
    val byFamily = LinkedHashMap<String, MutableList<Font>>()
    for (face in faces) {
      val style = if (face.italic) FontStyle.Italic else FontStyle.Normal
      val fonts = byFamily.getOrPut(face.family.lowercase()) { ArrayList() }
      if (face.maxWeight > face.weight) {
        // A variable face: one instance per hundred of its range, each at that `wght`.
        for (w in variableWeights(face.weight, face.maxWeight)) {
          fonts +=
            Font(face.file, FontWeight(w), style, FontVariation.Settings(FontVariation.weight(w)))
        }
      } else {
        fonts += Font(face.file, FontWeight(face.weight.coerceIn(1, 1000)), style)
      }
    }
    return byFamily.mapValues { (_, fonts) -> FontFamily(fonts) }
  }

  /**
   * The platform typeface of the bundled face a generic family draws [weight] / [italic] with: `0`
   * / `1` the default sans family, `3` the default mono family (CSS font matching among its faces,
   * as FastText's `css_weight_match_rank`); null when the app bundles no such default. For the
   * platform fallback FastText lays text out with (`StaticLayout`).
   */
  internal fun typeface(familyCode: Int, weight: Int, italic: Boolean): android.graphics.Typeface? {
    val snap = snapshot
    val family =
      when (familyCode) {
        0,
        1 -> snap.defaultSans
        3 -> snap.defaultMono
        else -> null
      } ?: return null
    val face =
      snap.faces
        .filter { it.family.equals(family, ignoreCase = true) }
        .minByOrNull { face ->
          val weightRank =
            if (face.maxWeight > face.weight && weight in face.weight..face.maxWeight) 0
            else cssWeightMatchRank(weight, face.weight)
          (if (face.italic == italic) 0 else 1_000_000) + weightRank
        } ?: return null
    if (android.os.Build.VERSION.SDK_INT < 26) {
      return runCatching { android.graphics.Typeface.createFromFile(face.file) }.getOrNull()
    }
    val w =
      if (face.maxWeight > face.weight) weight.coerceIn(face.weight, face.maxWeight)
      else face.weight
    return runCatching {
        android.graphics.Typeface.Builder(face.file)
          .setWeight(w.coerceIn(1, 1000))
          .setItalic(face.italic)
          .apply { if (face.maxWeight > face.weight) setFontVariationSettings("'wght' $w") }
          .build()
      }
      .getOrNull()
  }

  /** CSS font matching's preference order for weight [available] when [desired] is asked. */
  internal fun cssWeightMatchRank(desired: Int, available: Int): Int =
    when {
      available == desired -> 0
      desired in 400..500 ->
        when {
          available in (desired + 1)..500 -> available - desired
          available < desired -> 1_000 + (desired - available)
          else -> 2_000 + (available - desired)
        }
      desired < 400 ->
        if (available < desired) desired - available else 1_000 + (available - desired)
      else -> if (available > desired) available - desired else 1_000 + (desired - available)
    }

  /** The weights a variable face of range [min]..[max] is instantiated at. */
  internal fun variableWeights(min: Int, max: Int): List<Int> {
    val out = arrayListOf(min.coerceIn(1, 1000))
    var w = (min / 100 + 1) * 100
    while (w <= max.coerceAtMost(1000)) {
      out += w
      w += 100
    }
    return out
  }

  /** The asset directory the build ships the font files under (`bundler_tokens.rs`). */
  const val ASSET_DIR = "aether_fonts"
}
