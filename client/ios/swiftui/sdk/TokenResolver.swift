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

import SwiftUI
import aether_client_core_shared
import os

/// Native iOS/macOS token resolver that decodes DesignTokens messages and resolves token_key
/// references to SwiftUI colors and dimensions during viewport draw passes.
///
/// The tokens reach the core without this type: the app's bundled seed is loaded at init
/// (`LayoutCache.loadNativeSeed`) and a newer bundle arrives on a `LayoutResponse` only when the
/// hash this client reported is stale; the core activates and persists it.
///
/// Resolved values are memoised on the Swift side, keyed by token key (colours additionally by
/// appearance) and the core's native asset generation (`LfhCache.shared.nativeAssetsGeneration`).
/// The memo is dropped whenever `loadBundle` runs or that generation moves, so a new token bundle
/// is picked up on the next lookup; every drop bumps `cacheGeneration`, which `ThemeModifier` uses
/// to tell whether the theme it applied is still current.
///
/// Appearance and contrast: a colour resolves through the core's `TokenTheme` chain
/// (`aetherResolveColorForTheme`): light `<key>`; dark `<key>.dark` → base; light high contrast
/// `<key>.hc` → base; dark high contrast `<key>.hc.dark` → `<key>.hc` (only for a token without
/// `.dark`) → `<key>.dark` → base. `highContrast` defaults to the core's flag
/// (`upbHighContrastIsOn()`, set by `AetherHostState.applyContrast(high:)`).
///
/// This is for host-level colours (`ThemeModifier`'s scheme, SVG `var()` paints). Node styles
/// never need it: the core bakes the active theme into every style it hands out, a node's own
/// style included.
public final class TokenResolver: @unchecked Sendable {
  public static let shared = TokenResolver()

  private struct ColorCacheKey: Hashable {
    let key: String
    let isDark: Bool
    let highContrast: Bool
  }

  private struct ColorSchemeCacheKey: Hashable {
    let isDark: Bool
    let highContrast: Bool
  }

  private let lock = NSLock()
  /// Native asset generation the caches below were built against.
  private var cachedAssetsGeneration: UInt64 = 0
  /// Raw ARGB from the core per (key, appearance), or -1 when the key is unknown.
  private var colorCache: [ColorCacheKey: Int64] = [:]
  /// Raw dp from the core, negative when the key is unknown.
  private var dimensionCache: [String: Double] = [:]
  private var colorSchemeCache: [ColorSchemeCacheKey: AetherColorScheme] = [:]
  private var shapesCache: Shapes? = nil
  /// Colour keys already reported as unknown for the current caches, so each is logged once per
  /// token generation rather than once per draw pass.
  private var loggedUnknownColorKeys: Set<String> = []
  /// Incremented on every cache drop; see `cacheGeneration`.
  private var _cacheGeneration: UInt64 = 0

  private init() {}

  // MARK: - Loading

  /// Loads a serialized `DesignTokens` bundle into the core directly, for tooling and tests.
  /// Returns false, loading nothing, when `bytes` is not a `DesignTokens` message.
  @discardableResult
  public func loadBundle(_ bytes: Data) -> Bool {
    guard aetherDesignTokensHash(bytes: bytes) != nil else { return false }
    _ = aetherLoadTokensBytes(bytes: bytes)
    invalidateCache()
    return true
  }

  /// Drops all memoised lookups. Called automatically by `loadBundle`.
  public func invalidateCache() {
    lock.lock()
    defer { lock.unlock() }
    invalidateCacheLocked()
  }

  /// Monotonic counter of cache drops. Equal values mean every lookup since would have returned
  /// the same memoised results, which is what lets a theme applied earlier be reused as-is.
  public var cacheGeneration: UInt64 {
    lock.lock()
    defer { lock.unlock() }
    syncCacheGenerationLocked()
    return _cacheGeneration
  }

  private func invalidateCacheLocked() {
    colorCache.removeAll(keepingCapacity: true)
    dimensionCache.removeAll(keepingCapacity: true)
    colorSchemeCache.removeAll()
    shapesCache = nil
    loggedUnknownColorKeys.removeAll()
    cachedAssetsGeneration = LfhCache.shared.nativeAssetsGeneration
    _cacheGeneration &+= 1
  }

  /// Must be called with `lock` held. Drops the caches if the core activated other tokens
  /// without going through `loadBundle`.
  private func syncCacheGenerationLocked() {
    if LfhCache.shared.nativeAssetsGeneration != cachedAssetsGeneration {
      invalidateCacheLocked()
    }
  }

  // MARK: - Colors

  /// Returns the raw ARGB for `key` in the given appearance and contrast, or -1 if unknown.
  /// Memoised per (key, appearance, contrast). Mode variants (`.dark`, `.hc`, `.hc.dark`) are
  /// consulted before the base value in the order described on the type, by the core
  /// (`aether_resolve_color_for_theme`).
  private func rawColor(key: String, isDark: Bool, highContrast: Bool) -> Int64 {
    let cacheKey = ColorCacheKey(key: key, isDark: isDark, highContrast: highContrast)
    lock.lock()
    syncCacheGenerationLocked()
    if let cached = colorCache[cacheKey] {
      lock.unlock()
      return cached
    }
    lock.unlock()

    // The core owns the theme fallback chain and every key spelling it indexes.
    let nativeArgb = aetherResolveColorForTheme(key: key, dark: isDark, highContrast: highContrast)

    lock.lock()
    colorCache[cacheKey] = nativeArgb
    lock.unlock()
    return nativeArgb
  }

  /// Logs an unknown colour key the first time it is seen for the current token generation.
  private func logUnknownColorKeyOnce(_ key: String) {
    lock.lock()
    let firstSighting = loggedUnknownColorKeys.insert(key).inserted
    lock.unlock()
    if firstSighting {
      RuntimeEnv.shared.logger.info(
        "TokenResolver: no colour token for key \(key, privacy: .public); using the fallback")
    }
  }

  /// Light-appearance lookup; see `resolveColor(key:isDark:highContrast:fallback:)`.
  public func resolveColor(key: String, fallback: Color = .clear) -> Color {
    return resolveColor(key: key, isDark: false, fallback: fallback)
  }

  /// The colour token `key` resolves to in the given appearance and contrast (default: the core's
  /// active contrast), or `fallback` when the bundle has no such key (logged once per key per
  /// token generation).
  public func resolveColor(
    key: String, isDark: Bool, highContrast: Bool = upbHighContrastIsOn(),
    fallback: Color = .clear
  ) -> Color {
    guard !key.isEmpty else { return fallback }
    let nativeArgb = rawColor(key: key, isDark: isDark, highContrast: highContrast)
    if nativeArgb != -1 {
      return Color(argb: UInt32(truncatingIfNeeded: nativeArgb))
    }
    logUnknownColorKeyOnce(key)
    return fallback
  }

  /// A typed `ColorValue`, given as its two oneof members. `ColorValue` carries either a literal
  /// `argb` or a token key, never both: an unknown key resolves to transparent, which is exactly
  /// what the Rust core's own `resolve_color` yields for the same message (its `argb` reads as 0),
  /// and the miss is logged once per key.
  public func resolveColor(argb: UInt32, tokenKey: String) -> Color {
    guard !tokenKey.isEmpty else { return Color(argb: argb) }
    return resolveColor(key: tokenKey, fallback: .clear)
  }

  // MARK: - Dimensions

  /// Returns the raw dp for `key`, negative if unknown. Memoised.
  private func rawDimension(key: String) -> Double {
    lock.lock()
    syncCacheGenerationLocked()
    if let cached = dimensionCache[key] {
      lock.unlock()
      return cached
    }
    lock.unlock()

    let nativeDp = aetherResolveDimensionTokenKey(key: key)

    lock.lock()
    dimensionCache[key] = nativeDp
    lock.unlock()
    return nativeDp
  }

  public func resolveDimension(key: String, fallback: CGFloat = 0) -> CGFloat {
    guard !key.isEmpty else { return fallback }
    let nativeDp = rawDimension(key: key)
    if nativeDp >= 0.0 {
      return CGFloat(nativeDp)
    }
    return fallback
  }

  public func resolveSpacing(key: String, fallback: CGFloat = 0) -> CGFloat {
    return resolveDimension(key: key, fallback: fallback)
  }

  /// A typed `DimensionValue`, given as its `dp` and `token_key`: the token when it resolves,
  /// otherwise `dp`.
  public func resolveDimension(dp: Float, tokenKey: String) -> CGFloat {
    if !tokenKey.isEmpty {
      return resolveDimension(key: tokenKey, fallback: CGFloat(dp))
    }
    return CGFloat(dp)
  }

  // MARK: - Color scheme

  /// Resolves the full semantic color scheme. Computed once per (tokens hash, isDark,
  /// highContrast) and cached, so `ThemeModifier` can call this from `body` without paying for 26
  /// FFI lookups.
  public func resolveColorScheme(
    isDark: Bool = false, highContrast: Bool = upbHighContrastIsOn()
  ) -> AetherColorScheme {
    let cacheKey = ColorSchemeCacheKey(isDark: isDark, highContrast: highContrast)
    lock.lock()
    syncCacheGenerationLocked()
    if let cached = colorSchemeCache[cacheKey] {
      lock.unlock()
      return cached
    }
    lock.unlock()

    let scheme = buildColorScheme(isDark: isDark, highContrast: highContrast)

    lock.lock()
    colorSchemeCache[cacheKey] = scheme
    lock.unlock()
    return scheme
  }

  private func buildColorScheme(isDark: Bool, highContrast: Bool) -> AetherColorScheme {
    let defaultScheme: AetherColorScheme =
      isDark
      ? AetherColorScheme(
        primary: Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255),
        onPrimary: Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
        primaryContainer: Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255),
        onPrimaryContainer: Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255),
        secondary: Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255),
        onSecondary: Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
        secondaryContainer: Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255),
        onSecondaryContainer: Color(red: 241 / 255, green: 245 / 255, blue: 249 / 255),
        tertiary: Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255),
        onTertiary: Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
        background: Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
        onBackground: Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255),
        surface: Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255),
        onSurface: Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255),
        surfaceVariant: Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255),
        onSurfaceVariant: Color(red: 148 / 255, green: 163 / 255, blue: 184 / 255),
        surfaceContainer: Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255),
        surfaceContainerLow: Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
        surfaceContainerHigh: Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255),
        outline: Color(red: 71 / 255, green: 85 / 255, blue: 105 / 255),
        outlineVariant: Color(red: 51 / 255, green: 65 / 255, blue: 85 / 255),
        error: Color(red: 248 / 255, green: 113 / 255, blue: 113 / 255),
        onError: Color(red: 127 / 255, green: 29 / 255, blue: 29 / 255),
        success: Color(red: 74 / 255, green: 222 / 255, blue: 128 / 255),
        warning: Color(red: 251 / 255, green: 191 / 255, blue: 36 / 255),
        scrim: Color.black,
        text: Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255),
        border: Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255)
      ) : AetherColorScheme()

    // Semantic slots probe the bundle for every scheme, so a missing slot is the expected case
    // and goes straight to the appearance default without the unknown-key log.
    func color(_ key: String, _ fallback: Color) -> Color {
      let nativeArgb = rawColor(key: key, isDark: isDark, highContrast: highContrast)
      return nativeArgb != -1 ? Color(argb: UInt32(truncatingIfNeeded: nativeArgb)) : fallback
    }

    return AetherColorScheme(
      primary: color("color-primary", defaultScheme.primary),
      onPrimary: color("color-on-primary", defaultScheme.onPrimary),
      primaryContainer: color("color-primary-container", defaultScheme.primaryContainer),
      onPrimaryContainer: color("color-on-primary-container", defaultScheme.onPrimaryContainer),
      secondary: color("color-secondary", defaultScheme.secondary),
      onSecondary: color("color-on-secondary", defaultScheme.onSecondary),
      secondaryContainer: color("color-secondary-container", defaultScheme.secondaryContainer),
      onSecondaryContainer: color(
        "color-on-secondary-container", defaultScheme.onSecondaryContainer),
      tertiary: color("color-tertiary", defaultScheme.tertiary),
      onTertiary: color("color-on-tertiary", defaultScheme.onTertiary),
      background: color("color-background", defaultScheme.background),
      onBackground: color("color-on-background", defaultScheme.onBackground),
      surface: color("color-surface", defaultScheme.surface),
      onSurface: color("color-on-surface", defaultScheme.onSurface),
      surfaceVariant: color("color-surface-variant", defaultScheme.surfaceVariant),
      onSurfaceVariant: color("color-on-surface-variant", defaultScheme.onSurfaceVariant),
      surfaceContainer: color("color-surface-container", defaultScheme.surfaceContainer),
      surfaceContainerLow: color("color-surface-container-low", defaultScheme.surfaceContainerLow),
      surfaceContainerHigh: color(
        "color-surface-container-high", defaultScheme.surfaceContainerHigh),
      outline: color("color-outline", defaultScheme.outline),
      outlineVariant: color("color-outline-variant", defaultScheme.outlineVariant),
      error: color("color-error", defaultScheme.error),
      onError: color("color-on-error", defaultScheme.onError),
      success: color("color-success", defaultScheme.success),
      warning: color("color-warning", defaultScheme.warning),
      scrim: color("color-scrim", defaultScheme.scrim),
      text: color("color-text", defaultScheme.text),
      border: color("color-border", defaultScheme.border),
      buttonRoles: buttonRoles(isDark: isDark, highContrast: highContrast)
    )
  }

  /// The `--button-<variant>-<slot>` role tokens the app defines; a transparent role counts.
  private func buttonRoles(isDark: Bool, highContrast: Bool) -> [String: Color] {
    var roles: [String: Color] = [:]
    for variant in AetherColorScheme.buttonRoleVariants {
      for slot in AetherColorScheme.buttonRoleSlots {
        let argb = rawColor(
          key: "button-\(variant)-\(slot)", isDark: isDark, highContrast: highContrast)
        if argb != -1 {
          roles["\(variant)-\(slot)"] = Color(argb: UInt32(truncatingIfNeeded: argb))
        }
      }
    }
    return roles
  }

  // MARK: - Shapes

  /// Resolves the corner radii from the bundle's dimension tokens, keeping the `Shapes` default
  /// for any slot the bundle does not define. Computed once per tokens generation and cached, so
  /// `ThemeModifier` can call this from `body`.
  ///
  /// Each slot probes `shape-<slot>`, parallel to the `color-<slot>` scheme keys above.
  public func resolveShapes() -> Shapes {
    lock.lock()
    syncCacheGenerationLocked()
    if let cached = shapesCache {
      lock.unlock()
      return cached
    }
    lock.unlock()

    let defaults = Shapes()
    func radius(_ slot: String, _ fallback: CGFloat) -> CGFloat {
      let dp = rawDimension(key: "shape-\(slot)")
      if dp >= 0.0 { return CGFloat(dp) }
      return fallback
    }
    let shapes = Shapes(
      none: radius("none", defaults.none),
      extraSmall: radius("extra-small", defaults.extraSmall),
      small: radius("small", defaults.small),
      medium: radius("medium", defaults.medium),
      large: radius("large", defaults.large),
      extraLarge: radius("extra-large", defaults.extraLarge)
    )

    lock.lock()
    shapesCache = shapes
    lock.unlock()
    return shapes
  }
}
