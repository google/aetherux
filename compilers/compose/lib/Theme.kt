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

// Aether design tokens (`AetherTheme.colors.*`, `AetherTheme.radius.*`) and the CSS color string
// form of `Color`. Each token lowers to its CSS variable (`var(--color-primary)`), so it follows
// the app's `tokens.json` and dark mode; the values here are the default light theme.

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The color tokens of `core/styles/tokens.json` (light mode values). */
class AetherColors internal constructor() {
  /** `var(--color-surface)`. */
  val surface: Color = Color(0xFFFFFFFF)
  /** `var(--color-surface-subtle)`. */
  val surfaceSubtle: Color = Color(0xFFF8FAFC)
  /** `var(--color-surface-container)`. */
  val surfaceContainer: Color = Color(0xFFF1F5F9)
  /** `var(--color-surface-elevated)`. */
  val surfaceElevated: Color = Color(0xFFFFFFFF)
  /** `var(--color-surface-overlay)`. */
  val surfaceOverlay: Color = Color(0x730F172A)
  /** `var(--color-text)`. */
  val text: Color = Color(0xFF0F172A)
  /** `var(--color-text-muted)`. */
  val textMuted: Color = Color(0xFF475569)
  /** `var(--color-text-subtle)`. */
  val textSubtle: Color = Color(0xFF64748B)
  /** `var(--color-text-disabled)`. */
  val textDisabled: Color = Color(0xFF94A3B8)
  /** `var(--color-text-inverse)`. */
  val textInverse: Color = Color(0xFFFFFFFF)
  /** `var(--color-primary)`. */
  val primary: Color = Color(0xFF2563EB)
  /** `var(--color-primary-hover)`. */
  val primaryHover: Color = Color(0xFF1D4ED8)
  /** `var(--color-primary-active)`. */
  val primaryActive: Color = Color(0xFF1E40AF)
  /** `var(--color-primary-subtle)`. */
  val primarySubtle: Color = Color(0xFFEFF6FF)
  /** `var(--color-on-primary)`. */
  val onPrimary: Color = Color(0xFFFFFFFF)
  /** `var(--color-accent)`. */
  val accent: Color = Color(0xFF0284C7)
  /** `var(--color-accent-subtle)`. */
  val accentSubtle: Color = Color(0xFFF0F9FF)
  /** `var(--color-on-accent)`. */
  val onAccent: Color = Color(0xFFFFFFFF)
  /** `var(--color-focus-ring)`. */
  val focusRing: Color = Color(0xFF2563EB)
  /** `var(--color-success)`. */
  val success: Color = Color(0xFF16A34A)
  /** `var(--color-success-subtle)`. */
  val successSubtle: Color = Color(0xFFF0FDF4)
  /** `var(--color-on-success)`. */
  val onSuccess: Color = Color(0xFFFFFFFF)
  /** `var(--color-on-success-subtle)`. */
  val onSuccessSubtle: Color = Color(0xFF14532D)
  /** `var(--color-warning)`. */
  val warning: Color = Color(0xFFD97706)
  /** `var(--color-warning-subtle)`. */
  val warningSubtle: Color = Color(0xFFFFFBEB)
  /** `var(--color-on-warning)`. */
  val onWarning: Color = Color(0xFFFFFFFF)
  /** `var(--color-on-warning-subtle)`. */
  val onWarningSubtle: Color = Color(0xFF78350F)
  /** `var(--color-error)`. */
  val error: Color = Color(0xFFDC2626)
  /** `var(--color-error-hover)`. */
  val errorHover: Color = Color(0xFFB91C1C)
  /** `var(--color-error-subtle)`. */
  val errorSubtle: Color = Color(0xFFFEF2F2)
  /** `var(--color-on-error)`. */
  val onError: Color = Color(0xFFFFFFFF)
  /** `var(--color-on-error-subtle)`. */
  val onErrorSubtle: Color = Color(0xFF7F1D1D)
  /** `var(--color-info)`. */
  val info: Color = Color(0xFF0284C7)
  /** `var(--color-info-subtle)`. */
  val infoSubtle: Color = Color(0xFFF0F9FF)
  /** `var(--color-on-info)`. */
  val onInfo: Color = Color(0xFFFFFFFF)
  /** `var(--color-on-info-subtle)`. */
  val onInfoSubtle: Color = Color(0xFF0C4A6E)
  /** `var(--color-border)`. */
  val border: Color = Color(0xFFE2E8F0)
  /** `var(--color-border-subtle)`. */
  val borderSubtle: Color = Color(0xFFF1F5F9)
  /** `var(--color-border-hover)`. */
  val borderHover: Color = Color(0xFFCBD5E1)
  /** `var(--color-border-focus)`. */
  val borderFocus: Color = Color(0xFF2563EB)
}

/** The corner radius tokens of `core/styles/tokens.json`. */
class AetherRadius internal constructor() {
  val none: Dp = 0.dp
  val xs: Dp = 2.dp
  val sm: Dp = 4.dp
  val md: Dp = 8.dp
  val lg: Dp = 12.dp
  val xl: Dp = 16.dp
  val full: Dp = 9999.dp
}

/** The Aether design tokens. Stock `MaterialTheme.colorScheme` / `.typography` also work. */
object AetherTheme {
  val colors: AetherColors = AetherColors()
  val radius: AetherRadius = AetherRadius()

  /** The Material 3 type scale; a `Text` styled with a heading role is a heading. */
  val typography: Typography = Typography()
}

/** Scopes `content` to the app's Aether theme (the default; the wrapper is optional). */
@Composable
fun AetherTheme(content: @Composable () -> Unit) {
  content()
}

/**
 * A color from a CSS color string: `"#2563eb"`, `"#fff"`, `"rgba(15, 23, 42, 0.45)"`,
 * `"transparent"` or `"var(--color-primary)"`. Prefer `Color(0xFF2563EB)` or a token.
 */
fun Color(css: String): Color = Color.Unspecified
