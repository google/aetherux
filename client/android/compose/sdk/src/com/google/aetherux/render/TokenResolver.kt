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

import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Resolves design-token references to Compose colors and dimensions.
 *
 * The tokens themselves live in the native core, which ingests `LayoutResponse.tokens` when a
 * layout is applied. This object holds no copy of them; it only mirrors the core's token generation
 * as snapshot state so theme derivations recompute when a new bundle lands.
 */
object TokenResolver {
  private val _generation = mutableLongStateOf(0L)

  /** Advances whenever the native resolver loads or clears tokens. Key theme derivations on it. */
  val generation: Long
    get() = _generation.longValue

  /** Loads serialized `DesignTokens` protobuf [bundleBytes] into the native resolver. */
  fun loadBundle(bundleBytes: ByteArray) {
    DirectJniBridge.nativeLoadTokensBytes(bundleBytes)
    syncGeneration()
    // The bundle's fonts, where their files resolve without a context (a host
    // [Fonts.fontFileResolver]); `Theme {}` syncs again with one.
    Fonts.sync(null)
  }

  /** Re-reads the native generation; called after anything that may have loaded tokens natively. */
  internal fun syncGeneration() {
    val native = DirectJniBridge.nativeTokensGeneration()
    if (native >= 0L && native != _generation.longValue) {
      _generation.longValue = native
    }
  }

  /**
   * Mirror of the core's process-wide high-contrast flag (`token_resolver::high_contrast_is_on`),
   * set by [AetherHostState.applyContrastFromBackground]. A plain volatile so [resolveColor]'s
   * default reads it on the draw path without registering a snapshot read per lookup.
   */
  @Volatile
  var highContrast: Boolean = false
    private set

  private val _highContrastState = mutableStateOf(false)

  /**
   * [highContrast] as snapshot state, for derivations that must recompute on a contrast switch
   * (`Theme {}`'s color scheme). Node paint does not read this: the restyle invalidates exactly the
   * nodes that changed.
   */
  val highContrastState: Boolean
    get() = _highContrastState.value

  /** Updates [highContrast] and [highContrastState]; safe from any thread. */
  internal fun setHighContrast(on: Boolean) {
    highContrast = on
    if (_highContrastState.value != on) {
      _highContrastState.value = on
    }
  }

  /**
   * The color [tokenKey] resolves to for the given scheme and contrast, or [fallback] when the
   * bundle has none. One lookup in the core, which owns the `TokenTheme` fallback chain: light
   * `<key>`; dark `<key>.dark` → `<key>`; light high contrast `<key>.hc` → `<key>`; dark high
   * contrast `<key>.hc.dark` → `<key>.hc` (only when the token has no `.dark`) → `<key>.dark` →
   * `<key>`.
   *
   * For host-level colors (the `Theme {}` scheme, SVG `var()` paints). Node styles never need it:
   * the core bakes the active theme into every style it hands out, own styles included.
   */
  fun resolveColor(
    tokenKey: String,
    fallback: Color = Color.Unspecified,
    isDark: Boolean = false,
    highContrast: Boolean = this.highContrast,
  ): Color {
    if (tokenKey.isEmpty()) return fallback
    val argb = DirectJniBridge.nativeResolveColorForTheme(tokenKey, isDark, highContrast)
    return if (argb != -1L) Color(argb) else fallback
  }

  /**
   * Resolves a dimension token under its authored spelling and the `--`/`.`/`-` variants the token
   * pipeline produces (pre-indexed by `CoreTokenResolver`), or `null` when the native resolver
   * knows none of them.
   */
  fun resolveDimensionOrNull(key: String): Dp? {
    if (key.isEmpty()) return null
    val resolved = DirectJniBridge.resolveDimensionToken(key)
    return if (resolved >= 0f) resolved.dp else null
  }

  fun resolveSpacing(key: String, fallback: Dp = 0.dp): Dp {
    if (key.isEmpty()) return fallback
    val resolved = DirectJniBridge.resolveDimensionToken(key)
    return if (resolved >= 0f) resolved.dp else fallback
  }

  fun resolveDimension(tokenKey: String, fallback: Dp = 0.dp): Dp {
    if (tokenKey.isEmpty()) return fallback
    return resolveDimensionOrNull(tokenKey) ?: fallback
  }

  fun resolveColorScheme(
    isDark: Boolean = false,
    highContrast: Boolean = this.highContrast,
  ): ColorScheme {
    val defaultScheme =
      if (isDark) {
        ColorScheme(
          primary = Color(0xFFF8FAFC),
          onPrimary = Color(0xFF0F172A),
          primaryContainer = Color(0xFF1E293B),
          onPrimaryContainer = Color(0xFFF8FAFC),
          secondary = Color(0xFF94A3B8),
          onSecondary = Color(0xFF0F172A),
          secondaryContainer = Color(0xFF334155),
          onSecondaryContainer = Color(0xFFF1F5F9),
          tertiary = Color(0xFFCBD5E1),
          onTertiary = Color(0xFF0F172A),
          background = Color(0xFF0F172A),
          onBackground = Color(0xFFF8FAFC),
          surface = Color(0xFF1E293B),
          onSurface = Color(0xFFF8FAFC),
          surfaceVariant = Color(0xFF334155),
          onSurfaceVariant = Color(0xFF94A3B8),
          surfaceContainer = Color(0xFF1E293B),
          surfaceContainerLow = Color(0xFF0F172A),
          surfaceContainerHigh = Color(0xFF334155),
          outline = Color(0xFF475569),
          outlineVariant = Color(0xFF334155),
          error = Color(0xFFF87171),
          onError = Color(0xFF7F1D1D),
          success = Color(0xFF4ADE80),
          warning = Color(0xFFFBBF24),
          scrim = Color(0xFF000000),
          text = Color(0xFFF8FAFC),
          border = Color(0xFF1E293B),
        )
      } else {
        ColorScheme()
      }

    fun color(key: String, fallback: Color): Color {
      val resolved = resolveColor(key, fallback, isDark = isDark, highContrast = highContrast)
      return if (resolved != Color.Unspecified && resolved != Color.Transparent) resolved
      else fallback
    }

    return defaultScheme.copy(
      primary = color("color-primary", defaultScheme.primary),
      onPrimary = color("color-on-primary", defaultScheme.onPrimary),
      primaryContainer = color("color-primary-container", defaultScheme.primaryContainer),
      onPrimaryContainer = color("color-on-primary-container", defaultScheme.onPrimaryContainer),
      secondary = color("color-secondary", defaultScheme.secondary),
      onSecondary = color("color-on-secondary", defaultScheme.onSecondary),
      secondaryContainer = color("color-secondary-container", defaultScheme.secondaryContainer),
      onSecondaryContainer =
        color("color-on-secondary-container", defaultScheme.onSecondaryContainer),
      tertiary = color("color-tertiary", defaultScheme.tertiary),
      onTertiary = color("color-on-tertiary", defaultScheme.onTertiary),
      background = color("color-background", defaultScheme.background),
      onBackground = color("color-on-background", defaultScheme.onBackground),
      surface = color("color-surface", defaultScheme.surface),
      onSurface = color("color-on-surface", defaultScheme.onSurface),
      surfaceVariant = color("color-surface-variant", defaultScheme.surfaceVariant),
      onSurfaceVariant = color("color-on-surface-variant", defaultScheme.onSurfaceVariant),
      surfaceContainer = color("color-surface-container", defaultScheme.surfaceContainer),
      surfaceContainerLow = color("color-surface-container-low", defaultScheme.surfaceContainerLow),
      surfaceContainerHigh =
        color("color-surface-container-high", defaultScheme.surfaceContainerHigh),
      outline = color("color-outline", defaultScheme.outline),
      outlineVariant = color("color-outline-variant", defaultScheme.outlineVariant),
      error = color("color-error", defaultScheme.error),
      onError = color("color-on-error", defaultScheme.onError),
      success = color("color-success", defaultScheme.success),
      warning = color("color-warning", defaultScheme.warning),
      scrim = color("color-scrim", defaultScheme.scrim),
      text = color("color-text", defaultScheme.text),
      border = color("color-border", defaultScheme.border),
      buttonRoles = resolveButtonRoles(isDark, highContrast),
    )
  }

  /** The `--button-<variant>-<slot>` role tokens the app defines; a transparent role counts. */
  private fun resolveButtonRoles(isDark: Boolean, highContrast: Boolean): Map<String, Color> {
    val roles = mutableMapOf<String, Color>()
    for (variant in ColorScheme.BUTTON_ROLE_VARIANTS) {
      for (slot in ColorScheme.BUTTON_ROLE_SLOTS) {
        val resolved =
          resolveColor("button-$variant-$slot", isDark = isDark, highContrast = highContrast)
        if (resolved != Color.Unspecified) roles["$variant-$slot"] = resolved
      }
    }
    return roles
  }

  fun resolveShapes(): Shapes {
    return Shapes()
  }

  /** Forgets every design token. For tests. */
  fun clear() {
    DirectJniBridge.nativeClearTokens()
    syncGeneration()
  }
}
