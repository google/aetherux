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

@file:Suppress("WildcardImport", "PackageName", "UNUSED_PARAMETER", "UNUSED_VARIABLE")

package com.google.aetherux.dsl

import com.google.aetherux.protocol.*

// Controllers and hooks, colors and themes, and the screen builder.

// =========================================================================
// CONTROLLERS & HOOKS
// =========================================================================

data class FocusRequesterHandle(val nodeId: String) {
  fun requestFocus(): AetherAction = focus(nodeId)

  fun freeFocus(): AetherAction = blur(nodeId)
}

data class ScrollStateHandle(val nodeId: String) {
  fun bringIntoView(animated: Boolean = true): AetherAction = scrollIntoView(nodeId, animated)
}

data class MediaControllerHandle(val nodeId: String) {
  fun play(): AetherAction = mediaPlay(nodeId)

  fun pause(): AetherAction = mediaPause(nodeId)

  fun togglePlay(): AetherAction = mediaTogglePlay(nodeId)

  fun stop(): AetherAction = mediaStop(nodeId)

  fun seek(seconds: Float): AetherAction = mediaSeek(nodeId, seconds)

  fun seekBy(deltaSeconds: Float): AetherAction = mediaSeekBy(nodeId, deltaSeconds)

  fun setMuted(muted: Boolean): AetherAction = mediaMuted(nodeId, muted)

  fun toggleMute(): AetherAction = mediaToggleMute(nodeId)

  fun setVolume(volume: Float): AetherAction = mediaVolume(nodeId, volume)

  fun setPlaybackRate(rate: Float): AetherAction = mediaPlaybackRate(nodeId, rate)

  fun enterFullscreen(): AetherAction = mediaEnterFullscreen(nodeId)

  fun requestFullscreen(): AetherAction = mediaEnterFullscreen(nodeId)

  fun exitFullscreen(): AetherAction = mediaExitFullscreen(nodeId)

  fun toggleFullscreen(): AetherAction = mediaToggleFullscreen(nodeId)

  fun enterPip(): AetherAction = mediaEnterPip(nodeId)

  fun exitPip(): AetherAction = mediaExitPip(nodeId)

  fun requestRemotePlayback(): AetherAction = mediaRequestRemotePlayback(nodeId)
}

data class DialogStateHandle(val nodeId: String) {
  fun open(): AetherAction = dialogOpen(nodeId)

  fun showModal(): AetherAction = dialogOpen(nodeId, modal = true)

  fun close(): AetherAction = dialogClose(nodeId)
}

data class RouterHandle(val dummy: Boolean = true) {
  fun navigate(screenId: String, replace: Boolean = false): AetherAction =
    com.google.aetherux.dsl.navigate(screenId, replace = replace)

  fun back(): AetherAction = com.google.aetherux.dsl.back()
}

fun rememberFocusRequester(nodeId: String): FocusRequesterHandle = FocusRequesterHandle(nodeId)

fun rememberScrollState(nodeId: String): ScrollStateHandle = ScrollStateHandle(nodeId)

fun rememberMediaController(nodeId: String): MediaControllerHandle = MediaControllerHandle(nodeId)

fun rememberDialogState(nodeId: String): DialogStateHandle = DialogStateHandle(nodeId)

fun rememberRouter(): RouterHandle = RouterHandle()

// =========================================================================
// COLOR & THEME SYSTEMS
// =========================================================================

enum class BorderStyle(val value: String) {
  Solid("solid"),
  Dashed("dashed"),
  Dotted("dotted"),
  None("none"),
}

open class Shape

open class CornerBasedShape : Shape()

class RoundedCornerShape(
  val topStart: DpValue = 0.dp,
  val topEnd: DpValue = 0.dp,
  val bottomEnd: DpValue = 0.dp,
  val bottomStart: DpValue = 0.dp,
) : CornerBasedShape() {
  constructor(size: DpValue) : this(size, size, size, size)

  constructor(size: Int) : this(size.dp, size.dp, size.dp, size.dp)
}

class AbsoluteRoundedCornerShape(
  val topLeft: DpValue = 0.dp,
  val topRight: DpValue = 0.dp,
  val bottomRight: DpValue = 0.dp,
  val bottomLeft: DpValue = 0.dp,
) : CornerBasedShape() {
  constructor(size: DpValue) : this(size, size, size, size)

  constructor(size: Int) : this(size.dp, size.dp, size.dp, size.dp)
}

val CircleShape = RoundedCornerShape(9999.dp)

data class Shapes(
  val none: RoundedCornerShape = RoundedCornerShape(0.dp),
  val extraSmall: RoundedCornerShape = RoundedCornerShape(4.dp),
  val small: RoundedCornerShape = RoundedCornerShape(8.dp),
  val medium: RoundedCornerShape = RoundedCornerShape(12.dp),
  val large: RoundedCornerShape = RoundedCornerShape(16.dp),
  val extraLarge: RoundedCornerShape = RoundedCornerShape(24.dp),
  val full: RoundedCornerShape = CircleShape,
)

data class TextStyle(
  val fontSize: SpValue? = null,
  val fontWeight: String? = null,
  val color: Color? = null,
  val letterSpacing: SpValue? = null,
  val lineHeight: SpValue? = null,
  val tokenKey: String? = null,
)

data class Typography(
  val displayLarge: TextStyle = TextStyle(fontSize = 57.sp, fontWeight = "normal"),
  val displayMedium: TextStyle = TextStyle(fontSize = 45.sp, fontWeight = "normal"),
  val displaySmall: TextStyle = TextStyle(fontSize = 36.sp, fontWeight = "normal"),
  val headlineLarge: TextStyle = TextStyle(fontSize = 32.sp, fontWeight = "normal"),
  val headlineMedium: TextStyle = TextStyle(fontSize = 28.sp, fontWeight = "normal"),
  val headlineSmall: TextStyle = TextStyle(fontSize = 24.sp, fontWeight = "normal"),
  val titleLarge: TextStyle = TextStyle(fontSize = 20.sp, fontWeight = "600", tokenKey = "text-xl"),
  val titleMedium: TextStyle =
    TextStyle(fontSize = 16.sp, fontWeight = "600", tokenKey = "text-base"),
  val titleSmall: TextStyle = TextStyle(fontSize = 14.sp, fontWeight = "600", tokenKey = "text-sm"),
  val bodyLarge: TextStyle =
    TextStyle(fontSize = 16.sp, fontWeight = "normal", tokenKey = "text-base"),
  val bodyMedium: TextStyle =
    TextStyle(fontSize = 14.sp, fontWeight = "normal", tokenKey = "text-sm"),
  val bodySmall: TextStyle =
    TextStyle(fontSize = 12.sp, fontWeight = "normal", tokenKey = "text-xs"),
  val labelLarge: TextStyle = TextStyle(fontSize = 14.sp, fontWeight = "600", tokenKey = "text-sm"),
  val labelMedium: TextStyle =
    TextStyle(fontSize = 12.sp, fontWeight = "600", tokenKey = "text-xs"),
  val labelSmall: TextStyle = TextStyle(fontSize = 11.sp, fontWeight = "600", tokenKey = "text-xs"),
)

class Color(val value: Long = 0L, val tokenKey: String? = null, val cssVar: String? = null) {
  constructor(argb: Int) : this(argb.toLong() and 0xFFFFFFFFL, null, null)

  constructor(cssVar: String, tokenKey: String) : this(0L, tokenKey, cssVar)

  constructor(
    tokenKey: String
  ) : this(
    0L,
    tokenKey,
    if (tokenKey.startsWith("var(") || tokenKey.startsWith("#") || tokenKey.startsWith("rgb")) {
      tokenKey
    } else {
      "var(--${tokenKey.replace('.', '-')})"
    },
  )

  constructor(
    red: Float,
    green: Float,
    blue: Float,
    alpha: Float = 1f,
  ) : this(
    "rgba(${(red * 255).toInt()},${(green * 255).toInt()},${(blue * 255).toInt()},$alpha)",
    "rgba(${(red * 255).toInt()},${(green * 255).toInt()},${(blue * 255).toInt()},$alpha)",
  )

  override fun toString(): String {
    if (cssVar != null) return cssVar
    if (tokenKey != null) {
      if (tokenKey.startsWith("var(") || tokenKey.startsWith("#") || tokenKey.startsWith("rgb")) {
        return tokenKey
      }
      return "var(--${tokenKey.replace('.', '-')})"
    }
    val alpha = (value shr 24) and 0xFFL
    val red = (value shr 16) and 0xFFL
    val green = (value shr 8) and 0xFFL
    val blue = value and 0xFFL
    return if (alpha == 0xFFL) {
      String.format("#%02X%02X%02X", red, green, blue)
    } else {
      String.format("#%02X%02X%02X%02X", red, green, blue, alpha)
    }
  }

  fun toProtoColor(): com.google.aetherux.protocol.ColorValue {
    val b = com.google.aetherux.protocol.ColorValue.newBuilder()
    if (tokenKey != null) {
      b.setTokenKey(tokenKey)
    } else if (value != 0L) {
      b.setArgb(value.toInt())
    }
    return b.build()
  }

  companion object {
    val Unspecified = Color(0L)
    val Transparent = Color("transparent", "transparent")
    val Black = Color("#000000", "#000000")
    val White = Color("#ffffff", "#ffffff")
    val Red = Color("#ef4444", "#ef4444")
    val Green = Color("#10b981", "#10b981")
    val Blue = Color("#3b82f6", "#3b82f6")
  }
}

class ColorScheme(val values: Map<String, Color> = emptyMap()) {
  val surface: Color = Color("var(--color-surface)", "color.surface")
  val surfaceSubtle: Color = Color("var(--color-surface-subtle)", "color.surface-subtle")
  val surfaceContainer: Color = Color("var(--color-surface-container)", "color.surface-container")
  val surfaceElevated: Color = Color("var(--color-surface-elevated)", "color.surface-elevated")
  val surfaceOverlay: Color = Color("var(--color-surface-overlay)", "color.surface-overlay")
  val text: Color = Color("var(--color-text)", "color.text")
  val textSecondary: Color = Color("var(--color-text-secondary)", "color.text-secondary")
  val textMuted: Color = Color("var(--color-text-muted)", "color.text-muted")
  val textSubtle: Color = Color("var(--color-text-subtle)", "color.text-subtle")
  val textDisabled: Color = Color("var(--color-text-disabled)", "color.text-disabled")
  val textInverse: Color = Color("var(--color-text-inverse)", "color.text-inverse")
  val primary: Color = Color("var(--color-primary)", "color.primary")
  val primaryHover: Color = Color("var(--color-primary-hover)", "color.primary-hover")
  val primaryActive: Color = Color("var(--color-primary-active)", "color.primary-active")
  val primarySubtle: Color = Color("var(--color-primary-subtle)", "color.primary-subtle")
  val onPrimary: Color = Color("var(--color-on-primary)", "color.on-primary")
  val accent: Color = Color("var(--color-accent)", "color.accent")
  val accentSubtle: Color = Color("var(--color-accent-subtle)", "color.accent-subtle")
  val onAccent: Color = Color("var(--color-on-accent)", "color.on-accent")
  val focusRing: Color = Color("var(--color-focus-ring)", "color.focus-ring")
  val border: Color = Color("var(--color-border)", "color.border")
  val borderSubtle: Color = Color("var(--color-border-subtle)", "color.border-subtle")
  val borderHover: Color = Color("var(--color-border-hover)", "color.border-hover")
  val borderFocus: Color = Color("var(--color-border-focus)", "color.border-focus")
  val error: Color = Color("var(--color-error)", "color.error")
  val errorSubtle: Color = Color("var(--color-error-subtle)", "color.error-subtle")
  val onError: Color = Color("var(--color-on-error)", "color.on-error")
  val success: Color = Color("var(--color-success)", "color.success")
  val successSubtle: Color = Color("var(--color-success-subtle)", "color.success-subtle")
  val onSuccess: Color = Color("var(--color-on-success)", "color.on-success")
  val warning: Color = Color("var(--color-warning)", "color.warning")
  val warningSubtle: Color = Color("var(--color-warning-subtle)", "color.warning-subtle")
  val onWarning: Color = Color("var(--color-on-warning)", "color.on-warning")
  val info: Color = Color("var(--color-info)", "color.info")
  val infoSubtle: Color = Color("var(--color-info-subtle)", "color.info-subtle")
  val onInfo: Color = Color("var(--color-on-info)", "color.on-info")

  // Material 3 aliases
  val onSurface: Color
    get() = text

  val onSurfaceVariant: Color
    get() = textMuted

  val outline: Color
    get() = border

  val outlineVariant: Color
    get() = borderSubtle

  val primaryContainer: Color
    get() = primarySubtle

  val onPrimaryContainer: Color
    get() = primary

  val secondary: Color
    get() = accent

  val onSecondary: Color
    get() = onAccent

  val secondaryContainer: Color
    get() = accentSubtle

  val onSecondaryContainer: Color
    get() = accent

  val background: Color
    get() = surface

  val onBackground: Color
    get() = text

  val surfaceVariant: Color
    get() = surfaceSubtle

  val surfaceContainerLow: Color
    get() = surfaceSubtle

  val surfaceContainerLowest: Color
    get() = surface

  val surfaceContainerHigh: Color
    get() = surfaceContainer

  val surfaceContainerHighest: Color
    get() = surfaceContainer
}

object AetherTheme {
  val colors = ColorScheme()
  val colorScheme = colors
  val typography = Typography()
  val shapes = Shapes()
}

typealias Theme = AetherTheme

object MaterialTheme {
  val colorScheme = AetherTheme.colors
  val typography = AetherTheme.typography
  val shapes = AetherTheme.shapes
}

@Composable
fun MaterialTheme(
  colorScheme: ColorScheme = MaterialTheme.colorScheme,
  typography: Typography = MaterialTheme.typography,
  shapes: Shapes = MaterialTheme.shapes,
  content: () -> Unit = {},
) {
  content()
}

enum class TextAlign {
  Start,
  Center,
  End,
  Left,
  Right,
  Justify,
}

enum class TextDecoration {
  None,
  Underline,
  LineThrough,
}

enum class TextOverflow {
  Clip,
  Ellipsis,
  Visible,
}

class AnnotatedString(val text: String = "") : CharSequence by text {
  override fun toString(): String = text
}

class AnnotatedStringBuilder {
  private val sb = StringBuilder()

  fun append(text: String) {
    sb.append(text)
  }

  fun append(text: AnnotatedString) {
    sb.append(text.text)
  }

  inline fun <T> withStyle(style: SpanStyle, block: AnnotatedStringBuilder.() -> T): T = block()

  inline fun <T> withLink(link: LinkAnnotation, block: AnnotatedStringBuilder.() -> T): T = block()

  fun toAnnotatedString(): AnnotatedString = AnnotatedString(sb.toString())
}

inline fun buildAnnotatedString(builder: AnnotatedStringBuilder.() -> Unit): AnnotatedString {
  val b = AnnotatedStringBuilder()
  b.builder()
  return b.toAnnotatedString()
}

class FocusRequester {
  fun requestFocus() {}

  fun freeFocus() {}
}

enum class HapticFeedbackType {
  LongPress,
  TextHandleMove,
  Confirm,
  Reject,
  SegmentTick,
  SegmentFrequentTick,
}

interface HapticFeedback {
  fun performHapticFeedback(hapticFeedbackType: HapticFeedbackType)
}

interface ClipboardManager {
  fun setText(annotatedString: AnnotatedString)

  fun setText(text: String) {}

  fun getText(): AnnotatedString? = null
}

interface FocusManager {
  fun clearFocus(force: Boolean = false)

  fun moveFocus(focusDirection: Any): Boolean = true
}

interface UriHandler {
  fun openUri(uri: String)
}

val LocalClipboardManager =
  ProvidableCompositionLocal<ClipboardManager>(
    object : ClipboardManager {
      override fun setText(annotatedString: AnnotatedString) {}
    }
  )

val LocalHapticFeedback =
  ProvidableCompositionLocal<HapticFeedback>(
    object : HapticFeedback {
      override fun performHapticFeedback(hapticFeedbackType: HapticFeedbackType) {}
    }
  )

val LocalFocusManager =
  ProvidableCompositionLocal<FocusManager>(
    object : FocusManager {
      override fun clearFocus(force: Boolean) {}
    }
  )

val LocalUriHandler =
  ProvidableCompositionLocal<UriHandler>(
    object : UriHandler {
      override fun openUri(uri: String) {}
    }
  )

class NavHostController {
  fun navigate(route: String, replace: Boolean = false) {}

  fun popBackStack(): Boolean = true

  fun navigateUp(): Boolean = true
}

fun rememberNavController(): NavHostController = NavHostController()

fun colorScheme(
  primary: Color,
  background: Color,
  surface: Color,
  onSurface: Color,
  onPrimary: Color,
  outline: Color,
  outlineVariant: Color,
  primaryContainer: Color,
  onPrimaryContainer: Color,
  secondary: Color,
  onSecondary: Color,
  error: Color,
  onError: Color,
  onSurfaceVariant: Color,
  surfaceContainerLowest: Color,
  surfaceContainerLow: Color,
  surfaceContainer: Color,
  surfaceContainerHigh: Color,
  surfaceContainerHighest: Color,
  secondaryContainer: Color? = null,
  onSecondaryContainer: Color? = null,
  custom: Map<String, Color> = emptyMap(),
): ColorScheme {
  val map = mutableMapOf<String, Color>()
  map["color-primary"] = primary
  map["color-background"] = background
  map["color-surface"] = surface
  map["color-on-surface"] = onSurface
  map["color-on-primary"] = onPrimary
  map["color-outline"] = outline
  map["color-outline-variant"] = outlineVariant
  map["color-primary-container"] = primaryContainer
  map["color-on-primary-container"] = onPrimaryContainer
  map["color-secondary"] = secondary
  map["color-on-secondary"] = onSecondary
  if (secondaryContainer != null) map["color-secondary-container"] = secondaryContainer
  if (onSecondaryContainer != null) map["color-on-secondary-container"] = onSecondaryContainer
  map["color-error"] = error
  map["color-on-error"] = onError
  map["color-on-surface-variant"] = onSurfaceVariant
  map["color-surface-container-lowest"] = surfaceContainerLowest
  map["color-surface-container-low"] = surfaceContainerLow
  map["color-surface-container"] = surfaceContainer
  map["color-surface-container-high"] = surfaceContainerHigh
  map["color-surface-container-highest"] = surfaceContainerHighest
  for ((k, v) in custom) map[k] = v
  return ColorScheme(map)
}

// =========================================================================
// SCREEN BUILDER ENTRYPOINT
// =========================================================================
