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

import Foundation
import SwiftUI
import aether_client_core_shared

/// Design-system agnostic color scheme populated from Aether design tokens.
///
/// `Equatable` so SwiftUI can compare the `\.colors` environment value: an unchanged scheme then
/// costs its readers nothing when the canvas re-evaluates. Named `AetherColorScheme` (not
/// `ColorScheme`) so it never shadows `SwiftUI.ColorScheme`, the light/dark appearance enum, in
/// hosts that import both modules.
public struct AetherColorScheme: Equatable, Sendable {
  public let primary: Color
  public let onPrimary: Color
  public let primaryContainer: Color
  public let onPrimaryContainer: Color
  public let secondary: Color
  public let onSecondary: Color
  public let secondaryContainer: Color
  public let onSecondaryContainer: Color
  public let tertiary: Color
  public let onTertiary: Color
  public let background: Color
  public let onBackground: Color
  public let surface: Color
  public let onSurface: Color
  public let surfaceVariant: Color
  public let onSurfaceVariant: Color
  public let surfaceContainer: Color
  public let surfaceContainerLow: Color
  public let surfaceContainerHigh: Color
  public let outline: Color
  public let outlineVariant: Color
  public let error: Color
  public let onError: Color
  public let success: Color
  public let warning: Color
  public let scrim: Color
  /// `--color-text`: the label color of the secondary and ghost button roles.
  public let text: Color
  /// `--color-border`: the stroke of the secondary and outline button roles.
  public let border: Color
  /// The button role tokens the app defines (`button.secondary.bg` in `tokens.json`, so
  /// `--button-secondary-bg`), by `"<variant>-<slot>"` (`"secondary-bg"`). A role the app leaves
  /// out falls back to the semantic color above, as the web's `var(--button-secondary-bg,
  /// var(--color-surface-container))` does.
  public let buttonRoles: [String: Color]

  /// The button variants with role tokens, by their web class (`.ae-button-danger`).
  public static let buttonRoleVariants = ["primary", "secondary", "outline", "ghost", "danger"]
  /// The role slots a button variant reads.
  public static let buttonRoleSlots = ["bg", "fg", "border"]

  /// The app's `--button-<variant>-<slot>` color, or nil when it defines none.
  public func buttonRole(_ variant: String, _ slot: String) -> Color? {
    buttonRoles["\(variant)-\(slot)"]
  }

  public init(
    primary: Color = Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
    onPrimary: Color = Color.white,
    primaryContainer: Color = Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255),
    onPrimaryContainer: Color = Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
    secondary: Color = Color(red: 71 / 255, green: 85 / 255, blue: 105 / 255),
    onSecondary: Color = Color.white,
    secondaryContainer: Color = Color(red: 241 / 255, green: 245 / 255, blue: 249 / 255),
    onSecondaryContainer: Color = Color(red: 30 / 255, green: 41 / 255, blue: 59 / 255),
    tertiary: Color = Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255),
    onTertiary: Color = Color.white,
    background: Color = Color.white,
    onBackground: Color = Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
    surface: Color = Color.white,
    onSurface: Color = Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
    surfaceVariant: Color = Color(red: 241 / 255, green: 245 / 255, blue: 249 / 255),
    onSurfaceVariant: Color = Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255),
    surfaceContainer: Color = Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255),
    surfaceContainerLow: Color = Color(red: 241 / 255, green: 245 / 255, blue: 249 / 255),
    surfaceContainerHigh: Color = Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255),
    outline: Color = Color(red: 203 / 255, green: 213 / 255, blue: 225 / 255),
    outlineVariant: Color = Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255),
    error: Color = Color(red: 220 / 255, green: 38 / 255, blue: 38 / 255),
    onError: Color = Color.white,
    success: Color = Color(red: 22 / 255, green: 163 / 255, blue: 74 / 255),
    warning: Color = Color(red: 217 / 255, green: 119 / 255, blue: 6 / 255),
    scrim: Color = Color.black,
    text: Color = Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255),
    border: Color = Color(red: 226 / 255, green: 232 / 255, blue: 240 / 255),
    buttonRoles: [String: Color] = [:]
  ) {
    self.primary = primary
    self.onPrimary = onPrimary
    self.primaryContainer = primaryContainer
    self.onPrimaryContainer = onPrimaryContainer
    self.secondary = secondary
    self.onSecondary = onSecondary
    self.secondaryContainer = secondaryContainer
    self.onSecondaryContainer = onSecondaryContainer
    self.tertiary = tertiary
    self.onTertiary = onTertiary
    self.background = background
    self.onBackground = onBackground
    self.surface = surface
    self.onSurface = onSurface
    self.surfaceVariant = surfaceVariant
    self.onSurfaceVariant = onSurfaceVariant
    self.surfaceContainer = surfaceContainer
    self.surfaceContainerLow = surfaceContainerLow
    self.surfaceContainerHigh = surfaceContainerHigh
    self.outline = outline
    self.outlineVariant = outlineVariant
    self.error = error
    self.onError = onError
    self.success = success
    self.warning = warning
    self.scrim = scrim
    self.text = text
    self.border = border
    self.buttonRoles = buttonRoles
  }
}

/// Design-system agnostic shape corner radii populated from Aether design tokens
/// (`TokenResolver.resolveShapes`). `Equatable` for the same reason as `AetherColorScheme`.
public struct Shapes: Equatable, Sendable {
  public let none: CGFloat
  public let extraSmall: CGFloat
  public let small: CGFloat
  public let medium: CGFloat
  public let large: CGFloat
  public let extraLarge: CGFloat

  public init(
    none: CGFloat = 0,
    extraSmall: CGFloat = 4,
    small: CGFloat = 8,
    medium: CGFloat = 12,
    large: CGFloat = 16,
    extraLarge: CGFloat = 24
  ) {
    self.none = none
    self.extraSmall = extraSmall
    self.small = small
    self.medium = medium
    self.large = large
    self.extraLarge = extraLarge
  }
}

/// Environment keys for ambient theme propagation in SwiftUI.
private struct AetherColorSchemeKey: EnvironmentKey {
  static let defaultValue = AetherColorScheme()
}

private struct ShapesKey: EnvironmentKey {
  static let defaultValue = Shapes()
}

extension EnvironmentValues {
  public var colors: AetherColorScheme {
    get { self[AetherColorSchemeKey.self] }
    set { self[AetherColorSchemeKey.self] = newValue }
  }

  public var shapes: Shapes {
    get { self[ShapesKey.self] }
    set { self[ShapesKey.self] = newValue }
  }
}

/// Ambient theme modifier applying resolved tokens to SwiftUI hierarchy.
///
/// `TokenResolver.resolveColorScheme` memoises the scheme per (tokens generation, appearance,
/// contrast), so
/// evaluating this modifier's body is a dictionary lookup rather than a sweep of FFI calls.
///
/// `Equatable` on the resolver's cache generation captured when the modifier is built: the canvas
/// re-creates the modifier on every one of its own body evaluations, and two modifiers compare
/// equal exactly when the resolver would hand back the same scheme and shapes. The system
/// appearance and contrast are `@Environment` dependencies SwiftUI tracks on its own, so they are
/// not part of the comparison.
public struct ThemeModifier: ViewModifier, Equatable {
  @Environment(\.colorScheme) private var systemColorScheme
  /// System "Increase Contrast"; selects the `<key>.hc` / `<key>.hc.dark` token values.
  @Environment(\.colorSchemeContrast) private var systemContrast
  /// `TokenResolver.cacheGeneration` at construction; bumps whenever a token bundle is (re)loaded.
  private let tokensGeneration: UInt64

  public init() {
    tokensGeneration = TokenResolver.shared.cacheGeneration
  }

  nonisolated public static func == (lhs: ThemeModifier, rhs: ThemeModifier) -> Bool {
    lhs.tokensGeneration == rhs.tokensGeneration
  }

  public func body(content: Content) -> some View {
    let isDark = systemColorScheme == .dark
    let resolvedColors = TokenResolver.shared.resolveColorScheme(
      isDark: isDark, highContrast: systemContrast == .increased)
    let resolvedShapes = TokenResolver.shared.resolveShapes()

    content
      .environment(\.colors, resolvedColors)
      .environment(\.shapes, resolvedShapes)
      .tint(resolvedColors.primary)
  }
}

extension View {
  public func theme() -> some View {
    modifier(ThemeModifier())
  }
}

/// Parses a **CSS** hex colour string: `#RGB`, `#RRGGBB` or `#RRGGBBAA`.
///
/// Alpha comes LAST, because that is what CSS specifies and every caller here
/// is handed a CSS string (theme tokens, gradient stops, `border-color`, SVG
/// `fill`/`stroke`).
///
/// This is deliberately NOT the same byte order as `Color(argb:)`, which
/// decodes a packed `uint32` proto colour field as AARRGGBB. The two
/// conventions belong to two different wire formats; do not "unify" them.
public func parseColor(hex: String) -> Color {
  let clean = hex.trimmingCharacters(in: .whitespacesAndNewlines)
  if clean.hasPrefix("var(") {
    var inner = String(clean.dropFirst(4))
    if inner.hasSuffix(")") {
      inner = String(inner.dropLast())
    }
    inner = inner.trimmingCharacters(in: .whitespacesAndNewlines)
    let varName: String
    let fallbackStr: String?
    if let commaIdx = inner.firstIndex(of: ",") {
      varName = String(inner[..<commaIdx]).trimmingCharacters(in: .whitespacesAndNewlines)
      let afterComma = String(inner[inner.index(after: commaIdx)...]).trimmingCharacters(
        in: .whitespacesAndNewlines)
      fallbackStr = afterComma.isEmpty ? nil : afterComma
    } else {
      varName = inner
      fallbackStr = nil
    }
    let resolved = TokenResolver.shared.resolveColor(key: varName, fallback: .clear)
    if resolved != .clear {
      return resolved
    }
    if let fallbackStr = fallbackStr {
      return parseColor(hex: fallbackStr)
    }
    return Color.clear
  }

  let r: Double
  let g: Double
  let b: Double
  let a: Double

  if clean.hasPrefix("#") {
    let start = clean.index(clean.startIndex, offsetBy: 1)
    let hexColor = String(clean[start...])

    if hexColor.count == 8 {
      let scanner = Scanner(string: hexColor)
      var hexNumber: UInt64 = 0

      if scanner.scanHexInt64(&hexNumber) {
        r = Double((hexNumber & 0xff00_0000) >> 24) / 255
        g = Double((hexNumber & 0x00ff_0000) >> 16) / 255
        b = Double((hexNumber & 0x0000_ff00) >> 8) / 255
        a = Double(hexNumber & 0x0000_00ff) / 255

        return Color(.sRGB, red: r, green: g, blue: b, opacity: a)
      }
    } else if hexColor.count == 6 {
      let scanner = Scanner(string: hexColor)
      var hexNumber: UInt64 = 0

      if scanner.scanHexInt64(&hexNumber) {
        r = Double((hexNumber & 0xff0000) >> 16) / 255
        g = Double((hexNumber & 0x00ff00) >> 8) / 255
        b = Double(hexNumber & 0x0000ff) / 255

        return Color(.sRGB, red: r, green: g, blue: b, opacity: 1.0)
      }
    } else if hexColor.count == 3 {
      let chars = Array(hexColor)
      let expanded = String([chars[0], chars[0], chars[1], chars[1], chars[2], chars[2]])
      let scanner = Scanner(string: expanded)
      var hexNumber: UInt64 = 0

      if scanner.scanHexInt64(&hexNumber) {
        r = Double((hexNumber & 0xff0000) >> 16) / 255
        g = Double((hexNumber & 0x00ff00) >> 8) / 255
        b = Double(hexNumber & 0x0000ff) / 255

        return Color(.sRGB, red: r, green: g, blue: b, opacity: 1.0)
      }
    }
  }
  return Color.clear
}

// MARK: - Parity Sizing & Layout Utility Helpers

public func parseSize(_ sizeStr: String?) -> CGFloat? {
  guard let sizeStr = sizeStr?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
    !sizeStr.isEmpty
  else {
    return nil
  }

  if sizeStr.hasSuffix("rem") {
    let multiplier =
      Double(sizeStr.dropLast(3).trimmingCharacters(in: .whitespacesAndNewlines)) ?? 1.0
    return CGFloat(16.0 * multiplier)
  }

  if sizeStr.hasSuffix("px") {
    return CGFloat(Double(sizeStr.dropLast(2)) ?? 0.0)
  } else if sizeStr.hasSuffix("dp") {
    return CGFloat(Double(sizeStr.dropLast(2)) ?? 0.0)
  } else {
    return CGFloat(Double(sizeStr) ?? 0.0)
  }
}

public func resolveThemeSize(_ sizeStr: String?, viewportState: AetherHostState? = nil) -> CGFloat?
{
  guard let sizeStr = sizeStr?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
    !sizeStr.isEmpty
  else {
    return nil
  }

  if sizeStr.hasPrefix("var(") {
    let varName = sizeStr.replacingOccurrences(of: "var(", with: "").replacingOccurrences(
      of: ")", with: "")
    if let resolved = viewportState?.getThemeVariable(key: varName) {
      return parseSize(resolved)
    }

    if varName.hasPrefix("--sys-spacing-") {
      let token = varName.replacingOccurrences(of: "--sys-spacing-", with: "")
      switch token {
      case "xxs": return 2.0
      case "xs": return 4.0
      case "small": return 8.0
      case "medium": return 16.0
      case "large": return 24.0
      case "xl": return 32.0
      case "xxl": return 48.0
      default: return 0.0
      }
    }
  }
  return parseSize(sizeStr)
}

public func resolveThemeColor(
  _ colorStr: String?, viewportState: AetherHostState? = nil,
  isDark: Bool = upbColorSchemeIsDark()
) -> Color {
  guard let colorStr = colorStr?.trimmingCharacters(in: .whitespacesAndNewlines),
    !colorStr.isEmpty
  else {
    return Color.clear
  }

  if colorStr.hasPrefix("var(") {
    var inner = String(colorStr.dropFirst(4))
    if inner.hasSuffix(")") {
      inner = String(inner.dropLast())
    }
    inner = inner.trimmingCharacters(in: .whitespacesAndNewlines)
    let varName: String
    let fallbackStr: String?
    if let commaIdx = inner.firstIndex(of: ",") {
      varName = String(inner[..<commaIdx]).trimmingCharacters(in: .whitespacesAndNewlines)
      let afterComma = String(inner[inner.index(after: commaIdx)...]).trimmingCharacters(
        in: .whitespacesAndNewlines)
      fallbackStr = afterComma.isEmpty ? nil : afterComma
    } else {
      varName = inner
      fallbackStr = nil
    }

    if let resolved = resolveTokenKeyToColor(varName, viewportState: viewportState, isDark: isDark)
    {
      return resolved
    }
    if let fallbackStr = fallbackStr {
      return resolveThemeColor(fallbackStr, viewportState: viewportState, isDark: isDark)
    }
    return Color.clear
  }
  return parseColor(hex: colorStr)
}

public func resolveContentMode(_ modeStr: String?) -> ContentMode {
  guard let modeStr = modeStr?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
    !modeStr.isEmpty
  else {
    return .fit
  }
  switch modeStr {
  case "cover", "crop", "aspect-fill", "center-crop":
    return .fill
  case "contain", "scale-down", "fit", "aspect-fit", "center-inside":
    return .fit
  default:
    return .fit
  }
}

func parseGradientColorStrings(bg: String) -> [String]? {
  guard bg.hasPrefix("linear-gradient") else { return nil }
  let startIdx = bg.range(of: "(")?.upperBound
  let endIdx = bg.range(of: ")", options: .backwards)?.lowerBound
  if let start = startIdx, let end = endIdx {
    let inner = String(bg[start..<end]).trimmingCharacters(in: .whitespacesAndNewlines)
    let parts = inner.split(separator: ",")
    var colors = [String]()
    for part in parts {
      let clean = part.trimmingCharacters(in: .whitespacesAndNewlines)
      if clean.hasPrefix("#") || clean.hasPrefix("var(") {
        colors.append(clean)
      }
    }
    if colors.count >= 2 { return colors }
  }
  return nil
}
