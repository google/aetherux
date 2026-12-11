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

import androidx.compose.foundation.shape.CornerSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.intl.LocaleList
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.parseColor

/**
 * Resolves a color `token_key` a style still carries: theme variables, then design tokens. The core
 * bakes theme-varying colors into every node style for the active theme (own styles included), so a
 * key that reaches a node's style accessors is one that does not vary by theme, or one the token
 * bundle does not define; [isDark] matters only to callers resolving host colors (SVG `var()`
 * paints).
 */
@Suppress("UNUSED_PARAMETER")
fun resolveTokenKeyToColor(
  tokenKey: String,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  isDark: Boolean = false,
): Color? {
  if (tokenKey.isEmpty()) return null
  val cleanVar = tokenKey.removePrefix("--")
  if (viewportState != null) {
    val resolved =
      viewportState.getThemeVariable(tokenKey)
        ?: viewportState.getThemeVariable("--$cleanVar")
        ?: viewportState.getThemeVariable(cleanVar)
    if (resolved != null) {
      return parseColor(resolved)
    }
  }
  val tokenResolved =
    TokenResolver.resolveColor(tokenKey, fallback = Color.Unspecified, isDark = isDark)
  if (tokenResolved != Color.Unspecified) {
    return tokenResolved
  }
  return null
}

/**
 * Uniform corner radius.
 *
 * The legacy `UINode.border_radius` scalar this used to read is `reserved` in layout.proto, and
 * unlike every other legacy fallback it was this function's ONLY source, so deleting it outright
 * would have silently squared off anything whose radius is applied uniformly - notably the button
 * builder (ComponentRegistry.kt), which reads this and never consults the per-corner accessors.
 * `border-radius: Npx` lowers to all four `LayoutStyle.radius_*` corners, so the typed equivalent
 * of "uniform" is "all four corners resolve and agree"; a genuinely non-uniform radius stays `null`
 * here and is served by [borderTopLeftRadiusDp] and friends.
 */
fun UpbNode.cornerRadiusDp(
  vp: Long,
  viewportState: AetherHostState? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): Dp? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_RADIUS) == 0L) {
    return null
  }
  if (
    borderTopStartRadiusDp(vp, viewportState) != null ||
      borderTopEndRadiusDp(vp, viewportState) != null ||
      borderBottomStartRadiusDp(vp, viewportState) != null ||
      borderBottomEndRadiusDp(vp, viewportState) != null
  ) {
    return null
  }
  val topLeft = borderTopLeftRadiusDp(vp, viewportState) ?: return null
  val topRight = borderTopRightRadiusDp(vp, viewportState) ?: return null
  val bottomLeft = borderBottomLeftRadiusDp(vp, viewportState) ?: return null
  val bottomRight = borderBottomRightRadiusDp(vp, viewportState) ?: return null
  return if (topLeft == topRight && topLeft == bottomLeft && topLeft == bottomRight) topLeft
  else null
}

fun UpbNode.borderTopLeftRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusTopLeftDp(vp) -> layoutStyleRadiusTopLeftDp(vp).dp
    hasLayoutStyleRadiusTopLeftTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusTopLeftTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderTopRightRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusTopRightDp(vp) -> layoutStyleRadiusTopRightDp(vp).dp
    hasLayoutStyleRadiusTopRightTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusTopRightTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderBottomLeftRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusBottomLeftDp(vp) -> layoutStyleRadiusBottomLeftDp(vp).dp
    hasLayoutStyleRadiusBottomLeftTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusBottomLeftTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderBottomRightRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusBottomRightDp(vp) -> layoutStyleRadiusBottomRightDp(vp).dp
    hasLayoutStyleRadiusBottomRightTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusBottomRightTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderTopStartRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusTopStartDp(vp) -> layoutStyleRadiusTopStartDp(vp).dp
    hasLayoutStyleRadiusTopStartTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusTopStartTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderTopEndRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusTopEndDp(vp) -> layoutStyleRadiusTopEndDp(vp).dp
    hasLayoutStyleRadiusTopEndTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusTopEndTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderBottomStartRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusBottomStartDp(vp) -> layoutStyleRadiusBottomStartDp(vp).dp
    hasLayoutStyleRadiusBottomStartTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusBottomStartTokenKey(vp), viewportState)
    else -> null
  }

fun UpbNode.borderBottomEndRadiusDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleRadiusBottomEndDp(vp) -> layoutStyleRadiusBottomEndDp(vp).dp
    hasLayoutStyleRadiusBottomEndTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleRadiusBottomEndTokenKey(vp), viewportState)
    else -> null
  }

/**
 * One corner radius as authored: a length in dp, or a percentage (`border-radius: 50%`) as a
 * fraction of the box's shorter side, which is how Compose's `CornerSize(percent)` resolves it (so
 * `50%` on a square is a circle). A dimension is one or the other, never both.
 */
data class CornerSpec(val dp: Dp = 0.dp, val fraction: Float = 0f) {
  val isRounded: Boolean
    get() = dp > 0.dp || fraction > 0f

  fun toCornerSize(): CornerSize =
    if (fraction > 0f) CornerSize((fraction * 100f).coerceIn(0f, 100f)) else CornerSize(dp)
}

private fun cornerSpecOf(dp: Dp?, hasFraction: Boolean, fraction: () -> Float): CornerSpec? =
  when {
    dp != null -> CornerSpec(dp = dp)
    hasFraction -> CornerSpec(fraction = fraction().takeIf { it.isFinite() } ?: 0f)
    else -> null
  }

fun UpbNode.borderTopLeftRadiusSpec(vp: Long, viewportState: AetherHostState? = null): CornerSpec? =
  cornerSpecOf(
    borderTopLeftRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusTopLeftPercentage(vp),
  ) {
    layoutStyleRadiusTopLeftPercentage(vp)
  }

fun UpbNode.borderTopRightRadiusSpec(
  vp: Long,
  viewportState: AetherHostState? = null,
): CornerSpec? =
  cornerSpecOf(
    borderTopRightRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusTopRightPercentage(vp),
  ) {
    layoutStyleRadiusTopRightPercentage(vp)
  }

fun UpbNode.borderBottomLeftRadiusSpec(
  vp: Long,
  viewportState: AetherHostState? = null,
): CornerSpec? =
  cornerSpecOf(
    borderBottomLeftRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusBottomLeftPercentage(vp),
  ) {
    layoutStyleRadiusBottomLeftPercentage(vp)
  }

fun UpbNode.borderBottomRightRadiusSpec(
  vp: Long,
  viewportState: AetherHostState? = null,
): CornerSpec? =
  cornerSpecOf(
    borderBottomRightRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusBottomRightPercentage(vp),
  ) {
    layoutStyleRadiusBottomRightPercentage(vp)
  }

fun UpbNode.borderTopStartRadiusSpec(
  vp: Long,
  viewportState: AetherHostState? = null,
): CornerSpec? =
  cornerSpecOf(
    borderTopStartRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusTopStartPercentage(vp),
  ) {
    layoutStyleRadiusTopStartPercentage(vp)
  }

fun UpbNode.borderTopEndRadiusSpec(vp: Long, viewportState: AetherHostState? = null): CornerSpec? =
  cornerSpecOf(
    borderTopEndRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusTopEndPercentage(vp),
  ) {
    layoutStyleRadiusTopEndPercentage(vp)
  }

fun UpbNode.borderBottomStartRadiusSpec(
  vp: Long,
  viewportState: AetherHostState? = null,
): CornerSpec? =
  cornerSpecOf(
    borderBottomStartRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusBottomStartPercentage(vp),
  ) {
    layoutStyleRadiusBottomStartPercentage(vp)
  }

fun UpbNode.borderBottomEndRadiusSpec(
  vp: Long,
  viewportState: AetherHostState? = null,
): CornerSpec? =
  cornerSpecOf(
    borderBottomEndRadiusDp(vp, viewportState),
    isValid && hasLayoutStyleRadiusBottomEndPercentage(vp),
  ) {
    layoutStyleRadiusBottomEndPercentage(vp)
  }

// --- 2. Typed Colors, Borders, Shadows & Outlines --------------------------

data class TypedBorderInfo(val width: Dp, val styleCode: Int, val color: Color)

data class TypedBoxShadow(
  val offsetX: Dp,
  val offsetY: Dp,
  val blurRadius: Dp,
  val spreadRadius: Dp,
  /** Shadow colour; its alpha IS the shadow opacity (do not apply it a second time). */
  val color: Color,
  /** CSS `inset`: drawn inside the box, above the background (see `drawInsetShadows`). */
  val inset: Boolean = false,
) {
  val offsetXDp: Dp
    get() = offsetX

  val offsetYDp: Dp
    get() = offsetY

  val blurRadiusDp: Dp
    get() = blurRadius
}

data class TypedOutline(val width: Dp, val styleCode: Int, val color: Color, val offset: Dp)

fun UpbNode.backgroundColorVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
): Color? {
  if (!isValid) return null
  if (hasLayoutStyleBackgroundColorArgb(vp)) {
    return Color(layoutStyleBackgroundColorArgb(vp))
  }
  if (hasLayoutStyleBackgroundColorTokenKey(vp)) {
    resolveTokenKeyToColor(layoutStyleBackgroundColorTokenKey(vp), viewportState, fallbackColors)
      ?.let {
        return it
      }
  }
  // The legacy `UINode.background` string is `reserved` in layout.proto.
  return null
}

fun UpbNode.surfaceMaterialVal(vp: Long, viewportState: AetherHostState? = null): SurfaceMaterial {
  if (!isValid) {
    return SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
  }
  if (hasLayoutStyleSurfaceMaterialMaterial(vp)) {
    return SurfaceMaterial.forNumber(layoutStyleSurfaceMaterialMaterial(vp))
      ?: SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
  }
  if (hasLayoutStyleSurfaceMaterialTokenKey(vp)) {
    val key = layoutStyleSurfaceMaterialTokenKey(vp)
    val raw = DirectJniBridge.nativeResolveMaterialTokenKey(key)
    if (raw > 0) {
      SurfaceMaterial.forNumber(raw)?.let {
        return it
      }
    }
    if (viewportState != null) {
      val clean = key.removePrefix("--")
      val str =
        viewportState.getThemeVariable(key)
          ?: viewportState.getThemeVariable("--$clean")
          ?: viewportState.getThemeVariable(clean)
      if (str != null) {
        when (str.trim().lowercase()) {
          "none",
          "solid" -> return SurfaceMaterial.SURFACE_MATERIAL_NONE
          "ultra-thin",
          "ultrathin",
          "ultra_thin" -> return SurfaceMaterial.SURFACE_MATERIAL_ULTRA_THIN
          "thin" -> return SurfaceMaterial.SURFACE_MATERIAL_THIN
          "regular" -> return SurfaceMaterial.SURFACE_MATERIAL_REGULAR
          "thick" -> return SurfaceMaterial.SURFACE_MATERIAL_THICK
          "chrome" -> return SurfaceMaterial.SURFACE_MATERIAL_CHROME
          "liquid-glass",
          "liquidglass",
          "liquid_glass" -> return SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS
          "liquid-glass-clear",
          "liquidglassclear",
          "liquid_glass_clear" -> return SurfaceMaterial.SURFACE_MATERIAL_LIQUID_GLASS_CLEAR
          "tonal" -> return SurfaceMaterial.SURFACE_MATERIAL_TONAL
        }
      }
    }
  }
  return SurfaceMaterial.SURFACE_MATERIAL_UNSPECIFIED
}

fun UpbNode.backdropBlurDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleBackdropBlurDp(vp) -> layoutStyleBackdropBlurDp(vp).dp
    hasLayoutStyleBackdropBlurTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleBackdropBlurTokenKey(vp), viewportState)
    hasLayoutStyleBackdropBlurVw(vp) ->
      (layoutStyleBackdropBlurVw(vp) * effectiveViewportWidthDp(viewportState)).dp
    hasLayoutStyleBackdropBlurVh(vp) ->
      (layoutStyleBackdropBlurVh(vp) * effectiveViewportHeightDp(viewportState)).dp
    else -> null
  }

fun UpbNode.textColorVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
): Color? {
  if (!isValid) return null
  if (hasLayoutStyleTextStyleColorArgb(vp)) {
    return Color(layoutStyleTextStyleColorArgb(vp))
  }
  if (hasLayoutStyleTextStyleColorTokenKey(vp)) {
    resolveTokenKeyToColor(layoutStyleTextStyleColorTokenKey(vp), viewportState, fallbackColors)
      ?.let {
        return it
      }
  }
  // The legacy `UINode.text_color` string is `reserved` in layout.proto.
  return null
}

fun UpbNode.borderVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): TypedBorderInfo? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_BORDER) == 0L) {
    return null
  }
  val styleCode = layoutStyleBorderStyle(vp)
  if (styleCode > 0) {
    val w =
      when {
        hasLayoutStyleBorderWidthDimDp(vp) -> layoutStyleBorderWidthDimDp(vp).dp
        hasLayoutStyleBorderWidthDimTokenKey(vp) ->
          resolveTokenKeyToDp(layoutStyleBorderWidthDimTokenKey(vp), viewportState)
            ?: layoutStyleBorderWidth(vp).dp
        else -> layoutStyleBorderWidth(vp).dp
      }
    val c =
      when {
        hasLayoutStyleBorderColorArgb(vp) -> Color(layoutStyleBorderColorArgb(vp))
        hasLayoutStyleBorderColorTokenKey(vp) ->
          resolveTokenKeyToColor(layoutStyleBorderColorTokenKey(vp), viewportState, fallbackColors)
            ?: Color.Transparent
        else -> Color.Transparent
      }
    return TypedBorderInfo(w, styleCode, c)
  }
  // The legacy `UINode.border` shorthand string is `reserved` in layout.proto.
  return null
}

data class TypedBorderSides(
  val top: TypedBorderInfo? = null,
  val right: TypedBorderInfo? = null,
  val bottom: TypedBorderInfo? = null,
  val left: TypedBorderInfo? = null,
  val start: TypedBorderInfo? = null,
  val end: TypedBorderInfo? = null,
) {
  /**
   * Resolves the physical left border for [layoutDirection]. Logical `start` (in LTR) or `end` (in
   * RTL) takes precedence over physical `left` when both are set on the same node (R3.1).
   */
  fun effectiveLeft(layoutDirection: LayoutDirection): TypedBorderInfo? =
    (if (layoutDirection == LayoutDirection.Rtl) end else start) ?: left

  /**
   * Resolves the physical right border for [layoutDirection]. Logical `end` (in LTR) or `start` (in
   * RTL) takes precedence over physical `right` when both are set on the same node (R3.1).
   */
  fun effectiveRight(layoutDirection: LayoutDirection): TypedBorderInfo? =
    (if (layoutDirection == LayoutDirection.Rtl) start else end) ?: right
}

fun UpbNode.borderSidesVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): TypedBorderSides? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_BORDER_SIDES) == 0L) {
    return null
  }
  val topStyle = layoutStyleBorderSidesTopStyle(vp)
  val top =
    if (topStyle > 0) {
      val w =
        when {
          hasLayoutStyleBorderSidesTopWidthDimDp(vp) -> layoutStyleBorderSidesTopWidthDimDp(vp).dp
          hasLayoutStyleBorderSidesTopWidthDimTokenKey(vp) ->
            resolveTokenKeyToDp(layoutStyleBorderSidesTopWidthDimTokenKey(vp), viewportState)
              ?: layoutStyleBorderSidesTopWidth(vp).dp
          else -> layoutStyleBorderSidesTopWidth(vp).dp
        }
      val c =
        when {
          hasLayoutStyleBorderSidesTopColorArgb(vp) -> Color(layoutStyleBorderSidesTopColorArgb(vp))
          hasLayoutStyleBorderSidesTopColorTokenKey(vp) ->
            resolveTokenKeyToColor(
              layoutStyleBorderSidesTopColorTokenKey(vp),
              viewportState,
              fallbackColors,
            ) ?: Color.Transparent
          else -> Color.Transparent
        }
      TypedBorderInfo(w, topStyle, c)
    } else null

  val rightStyle = layoutStyleBorderSidesRightStyle(vp)
  val right =
    if (rightStyle > 0) {
      val w =
        when {
          hasLayoutStyleBorderSidesRightWidthDimDp(vp) ->
            layoutStyleBorderSidesRightWidthDimDp(vp).dp
          hasLayoutStyleBorderSidesRightWidthDimTokenKey(vp) ->
            resolveTokenKeyToDp(layoutStyleBorderSidesRightWidthDimTokenKey(vp), viewportState)
              ?: layoutStyleBorderSidesRightWidth(vp).dp
          else -> layoutStyleBorderSidesRightWidth(vp).dp
        }
      val c =
        when {
          hasLayoutStyleBorderSidesRightColorArgb(vp) ->
            Color(layoutStyleBorderSidesRightColorArgb(vp))
          hasLayoutStyleBorderSidesRightColorTokenKey(vp) ->
            resolveTokenKeyToColor(
              layoutStyleBorderSidesRightColorTokenKey(vp),
              viewportState,
              fallbackColors,
            ) ?: Color.Transparent
          else -> Color.Transparent
        }
      TypedBorderInfo(w, rightStyle, c)
    } else null

  val bottomStyle = layoutStyleBorderSidesBottomStyle(vp)
  val bottom =
    if (bottomStyle > 0) {
      val w =
        when {
          hasLayoutStyleBorderSidesBottomWidthDimDp(vp) ->
            layoutStyleBorderSidesBottomWidthDimDp(vp).dp
          hasLayoutStyleBorderSidesBottomWidthDimTokenKey(vp) ->
            resolveTokenKeyToDp(layoutStyleBorderSidesBottomWidthDimTokenKey(vp), viewportState)
              ?: layoutStyleBorderSidesBottomWidth(vp).dp
          else -> layoutStyleBorderSidesBottomWidth(vp).dp
        }
      val c =
        when {
          hasLayoutStyleBorderSidesBottomColorArgb(vp) ->
            Color(layoutStyleBorderSidesBottomColorArgb(vp))
          hasLayoutStyleBorderSidesBottomColorTokenKey(vp) ->
            resolveTokenKeyToColor(
              layoutStyleBorderSidesBottomColorTokenKey(vp),
              viewportState,
              fallbackColors,
            ) ?: Color.Transparent
          else -> Color.Transparent
        }
      TypedBorderInfo(w, bottomStyle, c)
    } else null

  val leftStyle = layoutStyleBorderSidesLeftStyle(vp)
  val left =
    if (leftStyle > 0) {
      val w =
        when {
          hasLayoutStyleBorderSidesLeftWidthDimDp(vp) -> layoutStyleBorderSidesLeftWidthDimDp(vp).dp
          hasLayoutStyleBorderSidesLeftWidthDimTokenKey(vp) ->
            resolveTokenKeyToDp(layoutStyleBorderSidesLeftWidthDimTokenKey(vp), viewportState)
              ?: layoutStyleBorderSidesLeftWidth(vp).dp
          else -> layoutStyleBorderSidesLeftWidth(vp).dp
        }
      val c =
        when {
          hasLayoutStyleBorderSidesLeftColorArgb(vp) ->
            Color(layoutStyleBorderSidesLeftColorArgb(vp))
          hasLayoutStyleBorderSidesLeftColorTokenKey(vp) ->
            resolveTokenKeyToColor(
              layoutStyleBorderSidesLeftColorTokenKey(vp),
              viewportState,
              fallbackColors,
            ) ?: Color.Transparent
          else -> Color.Transparent
        }
      TypedBorderInfo(w, leftStyle, c)
    } else null

  val startStyle = layoutStyleBorderSidesStartStyle(vp)
  val start =
    if (startStyle > 0) {
      val w =
        when {
          hasLayoutStyleBorderSidesStartWidthDimDp(vp) ->
            layoutStyleBorderSidesStartWidthDimDp(vp).dp
          hasLayoutStyleBorderSidesStartWidthDimTokenKey(vp) ->
            resolveTokenKeyToDp(layoutStyleBorderSidesStartWidthDimTokenKey(vp), viewportState)
              ?: layoutStyleBorderSidesStartWidth(vp).dp
          else -> layoutStyleBorderSidesStartWidth(vp).dp
        }
      val c =
        when {
          hasLayoutStyleBorderSidesStartColorArgb(vp) ->
            Color(layoutStyleBorderSidesStartColorArgb(vp))
          hasLayoutStyleBorderSidesStartColorTokenKey(vp) ->
            resolveTokenKeyToColor(
              layoutStyleBorderSidesStartColorTokenKey(vp),
              viewportState,
              fallbackColors,
            ) ?: Color.Transparent
          else -> Color.Transparent
        }
      TypedBorderInfo(w, startStyle, c)
    } else null

  val endStyle = layoutStyleBorderSidesEndStyle(vp)
  val end =
    if (endStyle > 0) {
      val w =
        when {
          hasLayoutStyleBorderSidesEndWidthDimDp(vp) -> layoutStyleBorderSidesEndWidthDimDp(vp).dp
          hasLayoutStyleBorderSidesEndWidthDimTokenKey(vp) ->
            resolveTokenKeyToDp(layoutStyleBorderSidesEndWidthDimTokenKey(vp), viewportState)
              ?: layoutStyleBorderSidesEndWidth(vp).dp
          else -> layoutStyleBorderSidesEndWidth(vp).dp
        }
      val c =
        when {
          hasLayoutStyleBorderSidesEndColorArgb(vp) -> Color(layoutStyleBorderSidesEndColorArgb(vp))
          hasLayoutStyleBorderSidesEndColorTokenKey(vp) ->
            resolveTokenKeyToColor(
              layoutStyleBorderSidesEndColorTokenKey(vp),
              viewportState,
              fallbackColors,
            ) ?: Color.Transparent
          else -> Color.Transparent
        }
      TypedBorderInfo(w, endStyle, c)
    } else null

  if (
    top == null && right == null && bottom == null && left == null && start == null && end == null
  )
    return null
  return TypedBorderSides(top, right, bottom, left, start, end)
}

data class TypedTransformInfo(
  val translateXDp: Dp = 0.dp,
  val translateYDp: Dp = 0.dp,
  val scaleX: Float = 1f,
  val scaleY: Float = 1f,
  val rotateDeg: Float = 0f,
  val skewXDeg: Float = 0f,
  val skewYDeg: Float = 0f,
  /** A percentage `translate`, as a fraction of the node's own width (CSS `translateX(-50%)`). */
  val translateXFraction: Float = 0f,
  /** A percentage `translate`, as a fraction of the node's own height. */
  val translateYFraction: Float = 0f,
)

fun UpbNode.transformVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): TypedTransformInfo? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_TRANSFORM) == 0L) {
    return null
  }
  val tx =
    when {
      hasLayoutStyleTransformTranslateXDp(vp) -> layoutStyleTransformTranslateXDp(vp).dp
      hasLayoutStyleTransformTranslateXTokenKey(vp) ->
        resolveTokenKeyToDp(layoutStyleTransformTranslateXTokenKey(vp), viewportState) ?: 0.dp
      else -> 0.dp
    }
  val ty =
    when {
      hasLayoutStyleTransformTranslateYDp(vp) -> layoutStyleTransformTranslateYDp(vp).dp
      hasLayoutStyleTransformTranslateYTokenKey(vp) ->
        resolveTokenKeyToDp(layoutStyleTransformTranslateYTokenKey(vp), viewportState) ?: 0.dp
      else -> 0.dp
    }
  val sx = layoutStyleTransformScaleX(vp).let { if (it == 0f) 1f else it }
  val sy = layoutStyleTransformScaleY(vp).let { if (it == 0f) 1f else it }
  val rot = layoutStyleTransformRotateDeg(vp)
  val skewX = layoutStyleTransformSkewXDeg(vp)
  val skewY = layoutStyleTransformSkewYDeg(vp)
  val fx =
    if (hasLayoutStyleTransformTranslateXPercentage(vp)) {
      layoutStyleTransformTranslateXPercentage(vp).takeIf { it.isFinite() } ?: 0f
    } else 0f
  val fy =
    if (hasLayoutStyleTransformTranslateYPercentage(vp)) {
      layoutStyleTransformTranslateYPercentage(vp).takeIf { it.isFinite() } ?: 0f
    } else 0f
  if (
    tx == 0.dp &&
      ty == 0.dp &&
      fx == 0f &&
      fy == 0f &&
      sx == 1f &&
      sy == 1f &&
      rot == 0f &&
      skewX == 0f &&
      skewY == 0f
  ) {
    return null
  }
  return TypedTransformInfo(tx, ty, sx, sy, rot, skewX, skewY, fx, fy)
}

fun UpbNode.transitionDurationMsVal(vp: Long): Int =
  if (isValid) layoutStyleTransitionDurationMs(vp) else 0

fun UpbNode.boxShadowsList(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): List<TypedBoxShadow> {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_BOX_SHADOWS) == 0L) {
    return emptyList()
  }
  val count = layoutStyleBoxShadowsCount(vp)
  if (count == 0) return emptyList()
  val list = ArrayList<TypedBoxShadow>(count)
  for (i in 0 until count) {
    val c =
      when {
        hasLayoutStyleBoxShadowsColorArgb(vp, i) -> Color(layoutStyleBoxShadowsColorArgb(vp, i))
        // A token the core could not resolve (a `shadow` token it expands is never left here):
        // no shadow, as CSS draws none for an unknown `var()`. Solid black under the box would
        // show through a translucent background.
        hasLayoutStyleBoxShadowsColorTokenKey(vp, i) ->
          resolveTokenKeyToColor(
            layoutStyleBoxShadowsColorTokenKey(vp, i),
            viewportState,
            fallbackColors,
          ) ?: continue
        else -> Color.Black
      }
    val oxDp = layoutStyleBoxShadowsOffsetXDp(vp, i)
    val ox =
      if (oxDp != 0f) {
        oxDp.dp
      } else if (hasLayoutStyleBoxShadowsOffsetXTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleBoxShadowsOffsetXTokenKey(vp, i), viewportState) ?: 0.dp
      } else {
        0.dp
      }
    val oyDp = layoutStyleBoxShadowsOffsetYDp(vp, i)
    val oy =
      if (oyDp != 0f) {
        oyDp.dp
      } else if (hasLayoutStyleBoxShadowsOffsetYTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleBoxShadowsOffsetYTokenKey(vp, i), viewportState) ?: 0.dp
      } else {
        0.dp
      }
    val blurDp = layoutStyleBoxShadowsBlurRadiusDp(vp, i)
    val blur =
      if (blurDp != 0f) {
        blurDp.dp
      } else if (hasLayoutStyleBoxShadowsBlurRadiusTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleBoxShadowsBlurRadiusTokenKey(vp, i), viewportState) ?: 0.dp
      } else {
        0.dp
      }
    val spreadDp = layoutStyleBoxShadowsSpreadRadiusDp(vp, i)
    val spread =
      if (spreadDp != 0f) {
        spreadDp.dp
      } else if (hasLayoutStyleBoxShadowsSpreadRadiusTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleBoxShadowsSpreadRadiusTokenKey(vp, i), viewportState) ?: 0.dp
      } else {
        0.dp
      }
    list.add(
      TypedBoxShadow(
        offsetX = ox,
        offsetY = oy,
        blurRadius = blur,
        spreadRadius = spread,
        color = c,
        inset = layoutStyleBoxShadowsInset(vp, i),
      )
    )
  }
  return list
}

fun UpbNode.boxShadowsVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): List<TypedBoxShadow> = boxShadowsList(vp, viewportState, fallbackColors, renderFlags)

fun UpbNode.textShadowsList(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
): List<TypedBoxShadow> {
  if (!isValid) return emptyList()
  val count = layoutStyleTextStyleTextShadowsCount(vp)
  if (count == 0) return emptyList()
  val list = ArrayList<TypedBoxShadow>(count)
  for (i in 0 until count) {
    val c =
      when {
        hasLayoutStyleTextStyleTextShadowsColorArgb(vp, i) ->
          Color(layoutStyleTextStyleTextShadowsColorArgb(vp, i))
        hasLayoutStyleTextStyleTextShadowsColorTokenKey(vp, i) ->
          resolveTokenKeyToColor(
            layoutStyleTextStyleTextShadowsColorTokenKey(vp, i),
            viewportState,
            fallbackColors,
          ) ?: continue
        else -> Color.Black
      }
    val oxDp = layoutStyleTextStyleTextShadowsOffsetXDp(vp, i)
    val ox =
      if (oxDp != 0f) {
        oxDp.dp
      } else if (hasLayoutStyleTextStyleTextShadowsOffsetXTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleTextStyleTextShadowsOffsetXTokenKey(vp, i), viewportState)
          ?: 0.dp
      } else {
        0.dp
      }
    val oyDp = layoutStyleTextStyleTextShadowsOffsetYDp(vp, i)
    val oy =
      if (oyDp != 0f) {
        oyDp.dp
      } else if (hasLayoutStyleTextStyleTextShadowsOffsetYTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleTextStyleTextShadowsOffsetYTokenKey(vp, i), viewportState)
          ?: 0.dp
      } else {
        0.dp
      }
    val blurDp = layoutStyleTextStyleTextShadowsBlurRadiusDp(vp, i)
    val blur =
      if (blurDp != 0f) {
        blurDp.dp
      } else if (hasLayoutStyleTextStyleTextShadowsBlurRadiusTokenKey(vp, i)) {
        resolveTokenKeyToDp(layoutStyleTextStyleTextShadowsBlurRadiusTokenKey(vp, i), viewportState)
          ?: 0.dp
      } else {
        0.dp
      }
    list.add(
      TypedBoxShadow(offsetX = ox, offsetY = oy, blurRadius = blur, spreadRadius = 0.dp, color = c)
    )
  }
  return list
}

/** One gradient colour stop; [offset] is the 0..1 position along the gradient line. */
data class TypedGradientStop(val color: Color, val offset: Float)

/**
 * A typed `background_gradient` with CSS semantics: [angleDeg] follows `linear-gradient` (0 =
 * bottom→top, 90 = left→right, 180 = top→bottom); a radial gradient is centred.
 */
data class TypedGradient(
  val isRadial: Boolean,
  val angleDeg: Float,
  val stops: List<TypedGradientStop>,
  /** The `background-size` tile it repeats in, or null when it fills the box. */
  val tile: BackgroundTile? = null,
)

/** One `background-size` length: a dp length, a fraction of the box, or `auto`. */
sealed interface BackgroundTileLength {
  data class Dp(val dp: Float) : BackgroundTileLength

  data class Fraction(val fraction: Float) : BackgroundTileLength

  object Auto : BackgroundTileLength
}

/**
 * CSS `background-size` as a tile a gradient repeats in (`background-repeat` defaults to `repeat`).
 * A gradient has no intrinsic size, so `auto` is the box's length on that axis (CSS Backgrounds 3
 * §3.9).
 */
data class BackgroundTile(val width: BackgroundTileLength, val height: BackgroundTileLength) {
  /** The tile's size in px in a box of [boxWidth] x [boxHeight] px at [density] px per dp. */
  fun resolve(boxWidth: Float, boxHeight: Float, density: Float): Pair<Float, Float> {
    fun axis(len: BackgroundTileLength, box: Float): Float =
      when (len) {
        is BackgroundTileLength.Dp -> len.dp * density
        is BackgroundTileLength.Fraction -> len.fraction * box
        BackgroundTileLength.Auto -> box
      }
    return axis(width, boxWidth) to axis(height, boxHeight)
  }
}

/**
 * `background-size` (`LayoutStyle.background_size`, e.g. `"20px 10px"`, `"50%"`, `"cover"`) as the
 * tile a gradient repeats in, or null when the gradient fills the box: unset, invalid, `auto` on
 * both axes, or `cover` / `contain` (which size an image without an intrinsic size or ratio, a
 * gradient, to the box). Only the first layer of a comma-separated list applies: a node has one
 * gradient. Mirrors iOS `parseBackgroundTile` (UpbTreeStyle.swift).
 */
fun parseBackgroundTile(raw: String): BackgroundTile? {
  val first = raw.substringBefore(',').trim().lowercase()
  if (first.isEmpty() || first == "cover" || first == "contain") return null
  val tokens = first.split(' ', '\t').filter { it.isNotEmpty() }
  if (tokens.isEmpty() || tokens.size > 2) return null
  fun length(token: String): BackgroundTileLength? =
    when {
      token == "auto" -> BackgroundTileLength.Auto
      token.endsWith("%") ->
        token
          .dropLast(1)
          .toFloatOrNull()
          ?.takeIf { it.isFinite() && it >= 0f }
          ?.let { BackgroundTileLength.Fraction(it / 100f) }
      token.endsWith("px") ->
        token
          .dropLast(2)
          .toFloatOrNull()
          ?.takeIf { it.isFinite() && it >= 0f }
          ?.let { BackgroundTileLength.Dp(it) }
      token == "0" -> BackgroundTileLength.Dp(0f)
      else -> null
    }
  val width = length(tokens[0]) ?: return null
  val height = if (tokens.size == 2) length(tokens[1]) ?: return null else BackgroundTileLength.Auto
  if (width == BackgroundTileLength.Auto && height == BackgroundTileLength.Auto) return null
  return BackgroundTile(width, height)
}

/** `layout_style.background_gradient`, or null when it has fewer than two stops. */
fun UpbNode.backgroundGradientVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): TypedGradient? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_BACKGROUND_GRADIENT) == 0L) {
    return null
  }
  val count = layoutStyleBackgroundGradientStopsCount(vp)
  if (count < 2) return null
  val stops = ArrayList<TypedGradientStop>(count)
  for (i in 0 until count) {
    val color =
      when {
        hasLayoutStyleBackgroundGradientStopsColorArgb(vp, i) ->
          Color(layoutStyleBackgroundGradientStopsColorArgb(vp, i))
        hasLayoutStyleBackgroundGradientStopsColorTokenKey(vp, i) ->
          resolveTokenKeyToColor(
            layoutStyleBackgroundGradientStopsColorTokenKey(vp, i),
            viewportState,
            fallbackColors,
          ) ?: Color.Transparent
        else -> Color.Transparent
      }
    stops.add(TypedGradientStop(color, layoutStyleBackgroundGradientStopsOffset(vp, i)))
  }
  return TypedGradient(
    isRadial = layoutStyleBackgroundGradientKind(vp) == GradientKind.GRADIENT_KIND_RADIAL_VALUE,
    angleDeg = layoutStyleBackgroundGradientAngleDeg(vp),
    stops = stops,
    tile = parseBackgroundTile(layoutStyleBackgroundSize(vp)),
  )
}

fun UpbNode.outlineVal(
  vp: Long,
  viewportState: AetherHostState? = null,
  fallbackColors: ColorScheme? = null,
  renderFlags: Long =
    if (isValid && vp != 0L) UpbTreeBridge.nativeTreeRenderFlags(vp, handle) else 0L,
): TypedOutline? {
  if (!isValid || (renderFlags and RENDER_FLAG_STYLE_OUTLINE) == 0L) {
    return null
  }
  // Web `outline: {w} {style} {color}` (html.rs L2437-2450): width and offset go through
  // `format_dimension_value`, so the `token_key` arm resolves like any other dimension.
  val w: Dp =
    when {
      hasLayoutStyleOutlineWidthDp(vp) -> layoutStyleOutlineWidthDp(vp).dp
      hasLayoutStyleOutlineWidthTokenKey(vp) ->
        resolveTokenKeyToDp(layoutStyleOutlineWidthTokenKey(vp), viewportState) ?: return null
      else -> return null
    }
  if (w <= 0.dp) return null
  // `BorderStyle::None` -> web emits `outline: {w} none {color}` (html.rs L2444), i.e. nothing is
  // painted; the compiler writes NONE + 0 width for `outline: none` and SOLID otherwise.
  val styleCode = layoutStyleOutlineStyle(vp)
  if (styleCode == 0) return null
  val c =
    when {
      hasLayoutStyleOutlineColorArgb(vp) -> Color(layoutStyleOutlineColorArgb(vp))
      hasLayoutStyleOutlineColorTokenKey(vp) ->
        resolveTokenKeyToColor(layoutStyleOutlineColorTokenKey(vp), viewportState, fallbackColors)
          ?: Color.Transparent
      else -> Color.Transparent
    }
  val offset: Dp =
    when {
      hasLayoutStyleOutlineOffsetDp(vp) -> layoutStyleOutlineOffsetDp(vp).dp
      hasLayoutStyleOutlineOffsetTokenKey(vp) ->
        resolveTokenKeyToDp(layoutStyleOutlineOffsetTokenKey(vp), viewportState) ?: 0.dp
      else -> 0.dp
    }
  return TypedOutline(width = w, styleCode = styleCode, color = c, offset = offset)
}

// --- 3. Typed Typography ---------------------------------------------------

// Precedence mirrors web html.rs L3159-3185: the typed `TextStyle.font_size` (any arm, resolved
// by `format_dimension_value`: token_key -> percentage -> dp). The legacy `UINode.font_size` int
// it used to fall back to is `reserved` in layout.proto. The percentage arm is `{p*100}%` on web,
// i.e. relative to the inherited font size -> `em` here.
fun UpbNode.fontSizeSp(vp: Long, viewportState: AetherHostState? = null): TextUnit? =
  when {
    !isValid -> null
    hasLayoutStyleTextStyleFontSizeTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleTextStyleFontSizeTokenKey(vp), viewportState)?.value?.sp
    hasLayoutStyleTextStyleFontSizePercentage(vp) -> layoutStyleTextStyleFontSizePercentage(vp).em
    hasLayoutStyleTextStyleFontSizeDp(vp) -> layoutStyleTextStyleFontSizeDp(vp).sp
    else -> null
  }

fun UpbNode.fontWeightVal(vp: Long): FontWeight? {
  if (!isValid) return null
  var weight = layoutStyleTextStyleFontWeight(vp)
  for (i in 0 until layoutStyleTextStyleFontVariationsCount(vp)) {
    if (layoutStyleTextStyleFontVariationsTag(vp, i) == "wght") {
      val v = layoutStyleTextStyleFontVariationsValue(vp, i)
      if (v > 0f && v.isFinite()) {
        weight = (v + 0.5f).toInt().coerceIn(1, 1000)
      }
    }
  }
  if (weight > 0) return FontWeight(weight.coerceIn(1, 1000))
  // The legacy `UINode.font_weight_bold` bool is `reserved` in layout.proto; `bold` lowers to
  // `TextStyle.font_weight = 700`.
  return null
}

// Mirrors web `format_dimension_value` for `TextStyle.line_height`: token_key -> percentage -> dp.
fun UpbNode.lineHeightEm(vp: Long, viewportState: AetherHostState? = null): TextUnit? =
  when {
    !isValid -> null
    hasLayoutStyleTextStyleLineHeightTokenKey(vp) -> {
      val key = layoutStyleTextStyleLineHeightTokenKey(vp)
      resolveTokenKeyToDp(key, viewportState)?.value?.let { lineHeightFromToken(key, it) }
    }
    hasLayoutStyleTextStyleLineHeightPercentage(vp) ->
      layoutStyleTextStyleLineHeightPercentage(vp).em
    hasLayoutStyleTextStyleLineHeightDp(vp) -> layoutStyleTextStyleLineHeightDp(vp).sp
    else -> null
  }

/**
 * A resolved `TextStyle.line_height` token: an `em` multiple for a `leading*` key with a value of
 * at most 4 (a unitless CSS `line-height`), else an `sp` length. The same rule as the Rust core's
 * `line_height_token_is_em` (`token_resolver.rs`), which packs mount-time slot typography and
 * FastText's lazily resolved line heights.
 */
fun lineHeightFromToken(key: String, value: Float): TextUnit =
  if (key.contains("leading") && value <= 4f) value.em else value.sp

fun UpbNode.lineHeightSp(vp: Long, viewportState: AetherHostState? = null): TextUnit? =
  lineHeightEm(vp, viewportState)

// `TextStyle.letter_spacing` (web `letter-spacing: {dim}`, html.rs L2469-2471): token_key ->
// percentage (relative to the font size -> `em`) -> dp (`px` on web -> `sp` here).
fun UpbNode.letterSpacingSp(vp: Long, viewportState: AetherHostState? = null): TextUnit? =
  when {
    !isValid -> null
    hasLayoutStyleTextStyleLetterSpacingTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleTextStyleLetterSpacingTokenKey(vp), viewportState)?.value?.sp
    hasLayoutStyleTextStyleLetterSpacingPercentage(vp) ->
      layoutStyleTextStyleLetterSpacingPercentage(vp).em
    hasLayoutStyleTextStyleLetterSpacingDp(vp) -> layoutStyleTextStyleLetterSpacingDp(vp).sp
    else -> null
  }

// `TextStyle.user_selectable`.
fun UpbNode.userSelectableVal(vp: Long): Boolean? =
  if (isValid && hasLayoutStyleTextStyleUserSelectable(vp)) {
    layoutStyleTextStyleUserSelectable(vp)
  } else {
    null
  }

// `TextStyle.fade_width`.
fun UpbNode.fadeWidthDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleTextStyleFadeWidthTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleTextStyleFadeWidthTokenKey(vp), viewportState)
    hasLayoutStyleTextStyleFadeWidthDp(vp) -> layoutStyleTextStyleFadeWidthDp(vp).dp
    else -> null
  }

// `TextStyle.fade_offset`.
fun UpbNode.fadeOffsetDp(vp: Long, viewportState: AetherHostState? = null): Dp? =
  when {
    !isValid -> null
    hasLayoutStyleTextStyleFadeOffsetTokenKey(vp) ->
      resolveTokenKeyToDp(layoutStyleTextStyleFadeOffsetTokenKey(vp), viewportState)
    hasLayoutStyleTextStyleFadeOffsetDp(vp) -> layoutStyleTextStyleFadeOffsetDp(vp).dp
    else -> null
  }

/** A generic CSS family's Compose family, or null for a family name. */
private fun genericFontFamily(lowerName: String): FontFamily? =
  when (lowerName) {
    "sans-serif",
    "system-ui",
    "ui-sans-serif" -> Fonts.defaultFamilyFor(FontFamily.Default)
    "serif",
    "ui-serif" -> FontFamily.Serif
    "monospace",
    "mono",
    "ui-monospace" -> Fonts.defaultFamilyFor(FontFamily.Monospace)
    "cursive" -> FontFamily.Cursive
    else -> null
  }

private val systemFontFamilies = java.util.concurrent.ConcurrentHashMap<String, Any>()
private val NO_SYSTEM_FAMILY = Any()

/**
 * A system font family named [name] (`Typeface.create(name)`, the fallback after the host's
 * provider), with each weight and style resolved by the system rather than synthesized; null when
 * the system has no such family (it would hand back the default face).
 */
@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
private fun systemFontFamily(name: String): FontFamily? {
  // Robolectric's typefaces never fall back to the default one, so every name would match.
  if (android.os.Build.FINGERPRINT == "robolectric") return null
  val key = name.lowercase()
  val cached =
    systemFontFamilies.getOrPut(key) {
      val typeface = android.graphics.Typeface.create(key, android.graphics.Typeface.NORMAL)
      if (typeface === android.graphics.Typeface.DEFAULT) {
        NO_SYSTEM_FAMILY
      } else {
        val fonts =
          (100..900 step 100).flatMap { weight ->
            listOf(FontStyle.Normal, FontStyle.Italic).map { style ->
              androidx.compose.ui.text.font.Font(
                androidx.compose.ui.text.font.DeviceFontFamilyName(key),
                FontWeight(weight),
                style,
              )
            }
          }
        FontFamily(fonts)
      }
    }
  return cached as? FontFamily
}

/**
 * The family a non-generic [name] resolves to: the host's
 * [com.google.aetherux.adapter.FontResolver], else a family the app bundles ([Fonts]), else a
 * system family of that name; null when none has it.
 */
fun resolveNamedFontFamily(name: String): FontFamily? =
  com.google.aetherux.adapter.PlatformAdapterRegistry.fontResolver?.resolveFontFamily(name)
    ?: Fonts.family(name)
    ?: systemFontFamily(name)

/**
 * The family the first *named* entry of a CSS `font-family` list resolves to (see
 * [resolveNamedFontFamily]), or null when the list has a generic family or no resolvable name. A
 * non-null result is a face FastText cannot draw.
 */
fun namedFontFamilyFromCss(cssFamily: String): FontFamily? {
  for (raw in cssFamily.split(',')) {
    val name = raw.trim().trim('"', '\'').trim()
    if (name.isEmpty()) continue
    if (genericFontFamily(name.lowercase()) != null) return null
    resolveNamedFontFamily(name)?.let {
      return it
    }
  }
  return null
}

/**
 * Maps a CSS `font-family` list (web emits `TextStyle.font_family` verbatim, html.rs L2454-2456)
 * onto a Compose [FontFamily], in list order as CSS does: a generic family maps to its Compose
 * family, a name to what the host's font resolver (or the system) has for it, and a name nobody has
 * is skipped (`"Roboto Mono", monospace` -> Monospace unless the host has Roboto Mono). A list of
 * only unknown names falls back to [FontFamily.Default], and an empty string is `null` (inherit).
 */
fun fontFamilyFromCss(cssFamily: String): FontFamily? {
  if (cssFamily.isBlank()) return null
  for (raw in cssFamily.split(',')) {
    val name = raw.trim().trim('"', '\'').trim()
    if (name.isEmpty()) continue
    genericFontFamily(name.lowercase())?.let {
      return it
    }
    resolveNamedFontFamily(name)?.let {
      return it
    }
  }
  return FontFamily.Default
}

/** Typed `TextStyle.font_family`; `null` when unset. See [fontFamilyFromCss]. */
fun UpbNode.fontFamilyVal(vp: Long): FontFamily? =
  if (isValid) fontFamilyFromCss(layoutStyleTextStyleFontFamily(vp)) else null

/**
 * Typed `TextStyle.text_align` (web emits the token verbatim as `text-align:`, html.rs L2483)
 * mapped 1:1 onto Compose: `start`/`end` are direction-aware, `left`/`right` are physical,
 * `justify` justifies. Unknown / empty -> `null`.
 */
fun UpbNode.textAlignVal(vp: Long): TextAlign? =
  when (textAlignStr(vp)?.trim()?.lowercase()) {
    "start" -> TextAlign.Start
    "end" -> TextAlign.End
    "left" -> TextAlign.Left
    "right" -> TextAlign.Right
    "center" -> TextAlign.Center
    "justify" -> TextAlign.Justify
    else -> null
  }

/**
 * 3-bit `typo_hi` `text_align` code (`0 = unset`, `1 = start`, `2 = end`, `3 = left`, `4 = right`,
 * `5 = center`, `6 = justify`), used to propagate CSS `text-align` inheritance from container nodes
 * to descendant `TEXT` nodes.
 */
internal fun UpbNode.textAlignTypoCode(vp: Long): Int =
  when (textAlignStr(vp)?.trim()?.lowercase()) {
    "start" -> 1
    "end" -> 2
    "left" -> 3
    "right" -> 4
    "center" -> 5
    "justify" -> 6
    else -> 0
  }

/**
 * Typed `UINode.language_tag` (BCP 47; web emits `lang="..."`, html.rs L2859-2864) as the
 * [LocaleList] for a TEXT node's `TextStyle.localeList`. `null` when unset.
 */
fun UpbNode.localeListVal(vp: Long): LocaleList? =
  if (isValid) languageTag(vp).trim().ifEmpty { null }?.let { LocaleList(it) } else null

/** Typed `UINode.shared_element_tag` (web: `view-transition-name`); `null` when unset. */
fun UpbNode.sharedElementTagStr(vp: Long): String? =
  if (isValid) sharedElementTag(vp).ifEmpty { null } else null

/**
 * UA-stylesheet typography a browser applies to the HTML element web picks for a `SemanticTag`
 * (html.rs L40-133 `semantic_tag_to_html`). Every field is a *default*: consumers apply it only
 * when the matching typed `TextStyle` field is unset.
 *
 * [fontScaleEm] is relative to the inherited size (h1 = 2em, small = .83em ...).
 */
data class SemanticTypography(
  val fontScaleEm: Float? = null,
  val fontWeight: FontWeight? = null,
  val fontStyle: FontStyle? = null,
  val fontFamily: FontFamily? = null,
  val textDecoration: TextDecoration? = null,
) {
  val isEmpty: Boolean
    get() =
      fontScaleEm == null &&
        fontWeight == null &&
        fontStyle == null &&
        fontFamily == null &&
        textDecoration == null

  companion object {
    val NONE = SemanticTypography()
  }
}

fun semanticTypography(tag: SemanticTag): SemanticTypography {
  val bold = FontWeight.Bold
  return when (tag) {
    SemanticTag.SEMANTIC_TAG_H1 -> SemanticTypography(fontScaleEm = 2f, fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_H2 -> SemanticTypography(fontScaleEm = 1.5f, fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_H3 -> SemanticTypography(fontScaleEm = 1.17f, fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_H4 -> SemanticTypography(fontScaleEm = 1f, fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_H5 -> SemanticTypography(fontScaleEm = 0.83f, fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_H6 -> SemanticTypography(fontScaleEm = 0.67f, fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_STRONG,
    SemanticTag.SEMANTIC_TAG_B -> SemanticTypography(fontWeight = bold)
    SemanticTag.SEMANTIC_TAG_EM,
    SemanticTag.SEMANTIC_TAG_I,
    SemanticTag.SEMANTIC_TAG_CITE,
    SemanticTag.SEMANTIC_TAG_DFN,
    SemanticTag.SEMANTIC_TAG_VAR,
    SemanticTag.SEMANTIC_TAG_ADDRESS -> SemanticTypography(fontStyle = FontStyle.Italic)
    SemanticTag.SEMANTIC_TAG_CODE,
    SemanticTag.SEMANTIC_TAG_PRE,
    SemanticTag.SEMANTIC_TAG_KBD,
    SemanticTag.SEMANTIC_TAG_SAMP -> SemanticTypography(fontFamily = FontFamily.Monospace)
    SemanticTag.SEMANTIC_TAG_SMALL -> SemanticTypography(fontScaleEm = 0.83f)
    SemanticTag.SEMANTIC_TAG_SUB,
    SemanticTag.SEMANTIC_TAG_SUP -> SemanticTypography(fontScaleEm = 0.83f)
    SemanticTag.SEMANTIC_TAG_U,
    SemanticTag.SEMANTIC_TAG_INS -> SemanticTypography(textDecoration = TextDecoration.Underline)
    SemanticTag.SEMANTIC_TAG_S,
    SemanticTag.SEMANTIC_TAG_DEL -> SemanticTypography(textDecoration = TextDecoration.LineThrough)
    else -> SemanticTypography.NONE
  }
}

/**
 * [semanticTypography] for this node. When `semantic_tag` is unset, web still emits `<h1>`..`<h6>`
 * from `a11y_heading_level` (html.rs L3194-3246), so the heading defaults apply in that case too.
 */
fun UpbNode.semanticTypographyVal(vp: Long): SemanticTypography {
  if (!isValid) return SemanticTypography.NONE
  val tag = SemanticTag.forNumber(semanticTag(vp)) ?: SemanticTag.SEMANTIC_TAG_UNSPECIFIED
  if (tag != SemanticTag.SEMANTIC_TAG_UNSPECIFIED) return semanticTypography(tag)
  return when (a11yHeadingLevel(vp)) {
    1 -> semanticTypography(SemanticTag.SEMANTIC_TAG_H1)
    2 -> semanticTypography(SemanticTag.SEMANTIC_TAG_H2)
    3 -> semanticTypography(SemanticTag.SEMANTIC_TAG_H3)
    4 -> semanticTypography(SemanticTag.SEMANTIC_TAG_H4)
    5 -> semanticTypography(SemanticTag.SEMANTIC_TAG_H5)
    6 -> semanticTypography(SemanticTag.SEMANTIC_TAG_H6)
    else -> SemanticTypography.NONE
  }
}

// Typed field first, semantic-tag UA default second. These are what TEXT / BUTTON should feed
// into `Text(...)`; `null` means "inherit from LocalTextStyle".

/** The typed `fontSizeSp`, else the semantic default as an `em` multiple. */
fun UpbNode.resolvedFontSizeSp(vp: Long, viewportState: AetherHostState? = null): TextUnit? =
  fontSizeSp(vp, viewportState) ?: semanticTypographyVal(vp).fontScaleEm?.em

fun UpbNode.resolvedFontWeight(vp: Long): FontWeight? =
  fontWeightVal(vp) ?: semanticTypographyVal(vp).fontWeight

fun UpbNode.fontStyleVal(vp: Long): FontStyle? {
  if (!isValid) return null
  for (i in 0 until layoutStyleTextStyleFontVariationsCount(vp)) {
    val tag = layoutStyleTextStyleFontVariationsTag(vp, i)
    val v = layoutStyleTextStyleFontVariationsValue(vp, i)
    if (
      (tag == "ital" && v >= 1.0f && v.isFinite()) || (tag == "slnt" && v != 0f && v.isFinite())
    ) {
      return FontStyle.Italic
    }
  }
  when (layoutStyleTextStyleFontStyle(vp)) {
    1 -> return FontStyle.Normal
    2 -> return FontStyle.Italic
  }
  return null
}

fun UpbNode.resolvedFontStyle(vp: Long): FontStyle? =
  fontStyleVal(vp) ?: semanticTypographyVal(vp).fontStyle

fun UpbNode.resolvedFontFamily(vp: Long): FontFamily? =
  fontFamilyVal(vp) ?: semanticTypographyVal(vp).fontFamily

fun UpbNode.resolvedTextDecoration(vp: Long): TextDecoration? =
  textDecorationVal(vp) ?: semanticTypographyVal(vp).textDecoration

fun UpbNode.textDecorationVal(vp: Long): TextDecoration? =
  if (!isValid) null
  else
    when (layoutStyleTextStyleTextDecoration(vp)) {
      1 -> TextDecoration.Underline
      2 -> TextDecoration.LineThrough
      else -> null
    }

fun UpbNode.textTransformCode(vp: Long): Int =
  if (isValid) layoutStyleTextStyleTextTransform(vp) else 0

fun UpbNode.maxLinesVal(vp: Long): Int? =
  if (isValid) layoutStyleTextStyleMaxLines(vp).takeIf { it > 0 } else null

@Composable fun UpbNode.maxLinesAttr(): Int? = maxLinesVal(LocalViewportHandle.current)

// --- 4. Typed Numbers & Booleans -------------------------------------------

/**
 * Typed `LayoutStyle.opacity`. Driven by presence, not by `> 0`: `opacity: 0` is a legitimate value
 * meaning fully transparent, and testing `> 0` made it indistinguishable from unset and therefore
 * fully opaque.
 */
fun UpbNode.opacityVal(vp: Long): Float? =
  if (isValid && hasLayoutStyleOpacity(vp)) layoutStyleOpacity(vp) else null

/** Typed `AnimationConfig.trigger_state_key`. */
fun UpbNode.animationTriggerStateKeyStr(vp: Long): String? =
  if (isValid) animationTriggerStateKey(vp).ifEmpty { null } else null

data class TypedKeyframeStop(
  val offset: Float,
  val hasFloatValue: Boolean,
  val floatValue: Float,
  val rawValue: String,
  val hasColorValueArgb: Boolean = false,
  val colorValueArgb: Int = 0,
  val hasColorValueTokenKey: Boolean = false,
  val colorValueTokenKey: String = "",
) {
  fun hasFloatValue(): Boolean = hasFloatValue

  fun hasColorValueArgb(): Boolean = hasColorValueArgb

  fun hasColorValueTokenKey(): Boolean = hasColorValueTokenKey

  /** Typed float if present, else a numeric parse of `raw_value` (px/%/deg suffixes stripped). */
  fun floatOr(default: Float): Float =
    if (hasFloatValue) floatValue
    else
      rawValue.removeSuffix("px").removeSuffix("%").removeSuffix("deg").trim().toFloatOrNull()
        ?: default
}

data class TypedAnimationTrack(
  val propertyCode: Int,
  val propertyName: String,
  val stops: List<TypedKeyframeStop>,
  // Per-track timing and declarative transition phases (STATE_SEMANTICS.md §17).
  val durationMs: Int = 0,
  val delayMs: Int = 0,
  val curve: String = "",
  val transitionOnChange: Boolean = false,
  val animateOnMount: Boolean = false,
  val enterFrom: Float? = null,
  val animateOnUnmount: Boolean = false,
  val exitTo: Float? = null,
  /**
   * The `BoundsOrigin` wire number of a `BOUNDS_X` / `BOUNDS_Y` track (§17.7): `PARENT` (0) or
   * `ROOT` (1). Ignored by other properties.
   */
  val boundsOrigin: Int = 0,
  /** The track's own `SpringSpec` (§30), `null` when it has none. */
  val spring: SpringFields? = null,
  /**
   * `enterFrom` / `exitTo` of a `TRANSLATION_X` / `TRANSLATION_Y` track as a fraction of the node's
   * own size (§17.3).
   */
  val enterFromFraction: Boolean = false,
  val exitToFraction: Boolean = false,
) {
  /** A transition track (§17): never played as a keyframe animation. */
  val isTransition: Boolean
    get() = transitionOnChange || animateOnMount || animateOnUnmount

  /** The proto enum for [propertyCode]; unknown numbers decode as UNSPECIFIED. */
  val property: AnimatedPropertyType
    get() = propertyCode.toAnimatedPropertyType()

  val stopsList: List<TypedKeyframeStop>
    get() = stops

  val stopsCount: Int
    get() = stops.size

  /** Whether this `BOUNDS_X` / `BOUNDS_Y` track measures root-relative positions (§17.7). */
  val isRootOrigin: Boolean
    get() = boundsOrigin == BoundsOrigin.BOUNDS_ORIGIN_ROOT.number
}

/**
 * Decodes an `AnimatedPropertyType` wire number. Every consumer must go through this (or the proto
 * enum directly) rather than hard-coding numbers: 7 is SCALE_Y and 8 is ROTATION_DEG.
 */
fun Int.toAnimatedPropertyType(): AnimatedPropertyType =
  AnimatedPropertyType.forNumber(this) ?: AnimatedPropertyType.ANIMATED_PROPERTY_UNSPECIFIED

/**
 * Whether [this] node has any declarative unmount transition (§17.4). Checks the node-level
 * `animation.animate_on_unmount` flag first (O(1)) and falls back to scanning track flags.
 */
fun UpbNode.hasUnmountTransition(vp: Long): Boolean {
  if (!isValid) return false
  if (animationAnimateOnUnmount(vp)) return true
  val count = animationTracksCount(vp)
  for (i in 0 until count) {
    if (animationTracksAnimateOnUnmount(vp, i)) return true
  }
  return false
}

/** The `AnimationConfig.spring` of [this] node (§30): the spring its tracks fall back to. */
fun UpbNode.animationSpringFields(vp: Long): SpringFields? {
  if (!isValid) return null
  return SpringFields(
    preset = animationSpringPreset(vp),
    stiffness = if (hasAnimationSpringStiffness(vp)) animationSpringStiffness(vp) else null,
    dampingRatio = if (hasAnimationSpringDampingRatio(vp)) animationSpringDampingRatio(vp) else null,
    mass = if (hasAnimationSpringMass(vp)) animationSpringMass(vp) else null,
    restThreshold =
      if (hasAnimationSpringRestThreshold(vp)) animationSpringRestThreshold(vp) else null,
  )
}

fun UpbNode.animationTracksList(vp: Long): List<TypedAnimationTrack> {
  if (!isValid) return emptyList()
  val count = animationTracksCount(vp)
  if (count == 0) return emptyList()
  val list = ArrayList<TypedAnimationTrack>(count)
  for (i in 0 until count) {
    val stopsCount = animationTracksStopsCount(vp, i)
    val stops = ArrayList<TypedKeyframeStop>(stopsCount)
    for (j in 0 until stopsCount) {
      stops.add(
        TypedKeyframeStop(
          offset = animationTracksStopsOffset(vp, i, j),
          hasFloatValue = hasAnimationTracksStopsFloatValue(vp, i, j),
          floatValue = animationTracksStopsFloatValue(vp, i, j),
          rawValue = animationTracksStopsRawValue(vp, i, j),
          hasColorValueArgb = hasAnimationTracksStopsColorValueArgb(vp, i, j),
          colorValueArgb = animationTracksStopsColorValueArgb(vp, i, j),
          hasColorValueTokenKey = hasAnimationTracksStopsColorValueTokenKey(vp, i, j),
          colorValueTokenKey = animationTracksStopsColorValueTokenKey(vp, i, j),
        )
      )
    }
    list.add(
      TypedAnimationTrack(
        propertyCode = animationTracksProperty(vp, i),
        propertyName = animationTracksPropertyName(vp, i),
        stops = stops,
        durationMs = animationTracksDurationMs(vp, i),
        delayMs = animationTracksDelayMs(vp, i),
        curve = animationTracksCurve(vp, i),
        transitionOnChange = animationTracksTransitionOnChange(vp, i),
        animateOnMount = animationTracksAnimateOnMount(vp, i),
        enterFrom =
          if (hasAnimationTracksEnterFrom(vp, i)) animationTracksEnterFrom(vp, i) else null,
        animateOnUnmount = animationTracksAnimateOnUnmount(vp, i),
        exitTo = if (hasAnimationTracksExitTo(vp, i)) animationTracksExitTo(vp, i) else null,
        enterFromFraction = animationTracksEnterFromFraction(vp, i),
        exitToFraction = animationTracksExitToFraction(vp, i),
        boundsOrigin = animationTracksBoundsOrigin(vp, i),
        spring =
          SpringFields(
            preset = animationTracksSpringPreset(vp, i),
            stiffness =
              if (hasAnimationTracksSpringStiffness(vp, i)) animationTracksSpringStiffness(vp, i)
              else null,
            dampingRatio =
              if (hasAnimationTracksSpringDampingRatio(vp, i)) {
                animationTracksSpringDampingRatio(vp, i)
              } else null,
            mass = if (hasAnimationTracksSpringMass(vp, i)) animationTracksSpringMass(vp, i) else null,
            restThreshold =
              if (hasAnimationTracksSpringRestThreshold(vp, i)) {
                animationTracksSpringRestThreshold(vp, i)
              } else null,
          ),
      )
    )
  }
  return list
}
