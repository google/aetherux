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

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.CornerBasedShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Design-system agnostic color scheme populated from Aether design tokens. */
@androidx.compose.runtime.Immutable
data class ColorScheme(
  val primary: Color = Color(0xFF0F172A),
  val onPrimary: Color = Color(0xFFFFFFFF),
  val primaryContainer: Color = Color(0xFFE2E8F0),
  val onPrimaryContainer: Color = Color(0xFF0F172A),
  val secondary: Color = Color(0xFF475569),
  val onSecondary: Color = Color(0xFFFFFFFF),
  val secondaryContainer: Color = Color(0xFFF1F5F9),
  val onSecondaryContainer: Color = Color(0xFF1E293B),
  val tertiary: Color = Color(0xFF64748B),
  val onTertiary: Color = Color(0xFFFFFFFF),
  val background: Color = Color(0xFFFFFFFF),
  val onBackground: Color = Color(0xFF0F172A),
  val surface: Color = Color(0xFFFFFFFF),
  val onSurface: Color = Color(0xFF0F172A),
  val surfaceVariant: Color = Color(0xFFF1F5F9),
  val onSurfaceVariant: Color = Color(0xFF64748B),
  val surfaceContainer: Color = Color(0xFFF8FAFC),
  val surfaceContainerLow: Color = Color(0xFFF1F5F9),
  val surfaceContainerHigh: Color = Color(0xFFE2E8F0),
  val outline: Color = Color(0xFFCBD5E1),
  val outlineVariant: Color = Color(0xFFE2E8F0),
  val error: Color = Color(0xFFDC2626),
  val onError: Color = Color(0xFFFFFFFF),
  val success: Color = Color(0xFF16A34A),
  val warning: Color = Color(0xFFD97706),
  val scrim: Color = Color(0xFF000000),
  /** `--color-text`: the label color of the secondary and ghost button roles. */
  val text: Color = Color(0xFF0F172A),
  /** `--color-border`: the stroke of the secondary and outline button roles. */
  val border: Color = Color(0xFFE2E8F0),
  /**
   * The button role tokens the app defines (`button.secondary.bg` in `tokens.json`, so
   * `--button-secondary-bg`), by `"<variant>-<slot>"` (`"secondary-bg"`). A role the app leaves
   * out falls back to the semantic color above, as the web's `var(--button-secondary-bg,
   * var(--color-surface-container))` does.
   */
  val buttonRoles: Map<String, Color> = emptyMap(),
) {
  /** The app's `--button-<variant>-<slot>` color, or null when it defines none. */
  fun buttonRole(variant: String?, slot: String): Color? =
    variant?.let { buttonRoles["$it-$slot"] }

  companion object {
    /** The button variants with role tokens, by their web class (`.ae-button-danger`). */
    val BUTTON_ROLE_VARIANTS = listOf("primary", "secondary", "outline", "ghost", "danger")
    /** The role slots a button variant reads. */
    val BUTTON_ROLE_SLOTS = listOf("bg", "fg", "border")
  }
}

/** Design-system agnostic shape corner definitions populated from Aether design tokens. */
@androidx.compose.runtime.Immutable
data class Shapes(
  val none: CornerBasedShape = RoundedCornerShape(0.dp),
  val extraSmall: CornerBasedShape = RoundedCornerShape(4.dp),
  val small: CornerBasedShape = RoundedCornerShape(8.dp),
  val medium: CornerBasedShape = RoundedCornerShape(12.dp),
  val large: CornerBasedShape = RoundedCornerShape(16.dp),
  val extraLarge: CornerBasedShape = RoundedCornerShape(24.dp),
  val full: CornerBasedShape = CircleShape,
)

/** Design-system agnostic typography definitions populated from Aether design tokens. */
@androidx.compose.runtime.Immutable
data class Typography(
  val displayLarge: TextStyle = TextStyle(fontSize = 57.sp, fontWeight = FontWeight.Normal),
  val displayMedium: TextStyle = TextStyle(fontSize = 45.sp, fontWeight = FontWeight.Normal),
  val displaySmall: TextStyle = TextStyle(fontSize = 36.sp, fontWeight = FontWeight.Normal),
  val headlineLarge: TextStyle = TextStyle(fontSize = 32.sp, fontWeight = FontWeight.Normal),
  val headlineMedium: TextStyle = TextStyle(fontSize = 28.sp, fontWeight = FontWeight.Normal),
  val headlineSmall: TextStyle = TextStyle(fontSize = 24.sp, fontWeight = FontWeight.Normal),
  val titleLarge: TextStyle = TextStyle(fontSize = 22.sp, fontWeight = FontWeight.Medium),
  val titleMedium: TextStyle = TextStyle(fontSize = 16.sp, fontWeight = FontWeight.Medium),
  val titleSmall: TextStyle = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.Medium),
  val bodyLarge: TextStyle = TextStyle(fontSize = 16.sp, fontWeight = FontWeight.Normal),
  val bodyMedium: TextStyle = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.Normal),
  val bodySmall: TextStyle = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.Normal),
  val labelLarge: TextStyle = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.Medium),
  val labelMedium: TextStyle = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.Medium),
  val labelSmall: TextStyle = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.Medium),
)

/** Design-system agnostic spacing scale. */
@androidx.compose.runtime.Immutable
data class Spacing(
  val none: Dp = 0.dp,
  val extraSmall: Dp = 4.dp,
  val small: Dp = 8.dp,
  val medium: Dp = 16.dp,
  val large: Dp = 24.dp,
  val extraLarge: Dp = 32.dp,
)

/** Composition locals for ambient theme propagation. */
val LocalColorScheme = staticCompositionLocalOf { ColorScheme() }
val LocalShapes = staticCompositionLocalOf { Shapes() }
val LocalTypography = staticCompositionLocalOf { Typography() }
val LocalSpacing = staticCompositionLocalOf { Spacing() }
val LocalIsDarkTheme = staticCompositionLocalOf { false }

/**
 * The color of text that no style colors: what CSS calls the inherited `color` of `<body>`. Black
 * in the light scheme (the renderer's historical default, which the text fast paths and goldens
 * assume), the scheme's `onBackground` in the dark one. [Theme] keeps it current; text that draws
 * outside composition (FastText, cached text styles) reads it here.
 */
internal object DefaultTextColor {
  @Volatile private var argb: Int = Color.Black.toArgb()

  val color: Color
    get() = Color(argb)

  /** Whether the default is plain black, so the original constant-style fast paths still apply. */
  val isBlack: Boolean
    get() = argb == BLACK_ARGB

  fun argb(): Int = argb

  internal fun set(isDark: Boolean, scheme: ColorScheme) {
    argb = if (isDark) scheme.onBackground.toArgb() else BLACK_ARGB
  }

  private val BLACK_ARGB = Color.Black.toArgb()
}

/**
 * Ergonomic accessor object for ambient theme values: `Theme.colorScheme.primary`
 * `Theme.shapes.medium` `Theme.typography.bodyMedium`
 */
object Theme {
  val colorScheme: ColorScheme
    @Composable @ReadOnlyComposable get() = LocalColorScheme.current

  val shapes: Shapes
    @Composable @ReadOnlyComposable get() = LocalShapes.current

  val typography: Typography
    @Composable @ReadOnlyComposable get() = LocalTypography.current

  val spacing: Spacing
    @Composable @ReadOnlyComposable get() = LocalSpacing.current

  val isDark: Boolean
    @Composable @ReadOnlyComposable get() = LocalIsDarkTheme.current
}

/**
 * Ambient theme wrapper for Android Jetpack Compose.
 *
 * Derives the color scheme, shapes, typography and spacing from the design tokens the native core
 * holds, and re-derives them whenever [TokenResolver.generation] advances.
 */
@Composable
fun Theme(isDark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
  val tokensGeneration = TokenResolver.generation
  // Keyed on the contrast too: `applyContrastFromBackground` flips it without a new generation.
  val highContrast = TokenResolver.highContrastState
  val colorScheme =
    remember(isDark, highContrast, tokensGeneration) {
      TokenResolver.resolveColorScheme(isDark, highContrast)
    }
  val shapes = remember(tokensGeneration) { TokenResolver.resolveShapes() }
  val typography = remember(tokensGeneration) { Typography() }
  val spacing = remember(tokensGeneration) { Spacing() }
  // Before the content composes, so every text node in this pass reads the scheme's default.
  remember(isDark, colorScheme) {
    DefaultTextColor.set(isDark, colorScheme)
    true
  }

  // Material 3 controls (Switch, Checkbox, Slider, ripples, ...) read `MaterialTheme.colorScheme`,
  // not ours: give them the same Aether colors, or they draw M3's baseline purple. Only the colors:
  // `MaterialTheme` also provides its `bodyLarge` as `LocalTextStyle`, which the text renderers
  // read to decide whether the ambient style is the default one, so the outer text style and
  // content color are provided again inside it.
  val materialColorScheme =
    remember(isDark, colorScheme) { colorScheme.toMaterialColorScheme(isDark) }
  val outerTextStyle = androidx.compose.material3.LocalTextStyle.current
  val outerContentColor = androidx.compose.material3.LocalContentColor.current
  // The app's bundled fonts (`Fonts`): synced with the tokens, before the content measures
  // text.
  val androidContext = androidx.compose.ui.platform.LocalContext.current
  val appFonts =
    remember(tokensGeneration) {
      Fonts.sync(androidContext)
      Fonts.snapshot
    }
  // Material text that sets no family of its own draws with the bundled `font.sans` family, and
  // breaks lines and positions glyphs as CSS does (`CssLineBreak`, `CssTextMotion`).
  val contentTextStyle =
    remember(outerTextStyle, appFonts) {
      val sans = appFonts.defaultSansFamily
      val family =
        if (sans == null || outerTextStyle.fontFamily != null) outerTextStyle.fontFamily else sans
      if (PerfFlags.androidNativeTextParity) {
        if (family == outerTextStyle.fontFamily) outerTextStyle
        else outerTextStyle.copy(fontFamily = family)
      } else {
        outerTextStyle.copy(
          fontFamily = family,
          lineHeightStyle = CssDefaultLineHeightStyle,
          lineBreak = CssLineBreak,
          textMotion = CssTextMotion,
        )
      }
    }

  CompositionLocalProvider(
    LocalColorScheme provides colorScheme,
    LocalShapes provides shapes,
    LocalTypography provides typography,
    LocalSpacing provides spacing,
    LocalIsDarkTheme provides isDark,
  ) {
    androidx.compose.material3.MaterialTheme(colorScheme = materialColorScheme) {
      CompositionLocalProvider(
        androidx.compose.material3.LocalTextStyle provides contentTextStyle,
        androidx.compose.material3.LocalContentColor provides outerContentColor,
        content = content,
      )
    }
  }
}

/** This scheme as a Material 3 one, for the M3 components the renderer draws. */
internal fun ColorScheme.toMaterialColorScheme(
  isDark: Boolean
): androidx.compose.material3.ColorScheme {
  val base =
    if (isDark) androidx.compose.material3.darkColorScheme()
    else androidx.compose.material3.lightColorScheme()
  return base.copy(
    primary = primary,
    onPrimary = onPrimary,
    primaryContainer = primaryContainer,
    onPrimaryContainer = onPrimaryContainer,
    inversePrimary = primaryContainer,
    secondary = secondary,
    onSecondary = onSecondary,
    secondaryContainer = secondaryContainer,
    onSecondaryContainer = onSecondaryContainer,
    tertiary = tertiary,
    onTertiary = onTertiary,
    background = background,
    onBackground = onBackground,
    surface = surface,
    onSurface = onSurface,
    surfaceVariant = surfaceVariant,
    onSurfaceVariant = onSurfaceVariant,
    surfaceTint = primary,
    surfaceContainer = surfaceContainer,
    surfaceContainerLow = surfaceContainerLow,
    surfaceContainerLowest = surface,
    surfaceContainerHigh = surfaceContainerHigh,
    surfaceContainerHighest = surfaceContainerHigh,
    outline = outline,
    outlineVariant = outlineVariant,
    error = error,
    onError = onError,
    scrim = scrim,
  )
}
