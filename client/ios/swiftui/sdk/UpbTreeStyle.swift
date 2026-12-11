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

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Resolves a color `token_key` a style still carries: theme variables, then design tokens. The
/// core bakes theme-varying colors into every node style for the active theme (own styles
/// included), so a key that reaches a node's style accessors is one that does not vary by theme,
/// or one the token bundle does not define.
public func resolveTokenKeyToColor(
  _ tokenKey: String, viewportState: AetherHostState? = nil,
  isDark: Bool = upbColorSchemeIsDark()
) -> Color? {
  guard !tokenKey.isEmpty else { return nil }
  let cleanVar = tokenKey.hasPrefix("--") ? String(tokenKey.dropFirst(2)) : tokenKey
  if let viewportState = viewportState {
    if let resolved = viewportState.getThemeVariable(key: tokenKey)
      ?? viewportState.getThemeVariable(key: "--\(cleanVar)")
      ?? viewportState.getThemeVariable(key: cleanVar)
    {
      return parseColor(hex: resolved)
    }
  }
  let resolvedTokenColor = TokenResolver.shared.resolveColor(
    key: tokenKey, isDark: isDark, fallback: .clear)
  if resolvedTokenColor != .clear {
    return resolvedTokenColor
  }
  return nil
}

// MARK: - Priority 1 Strongly-Typed Arena Structs

public struct TypedBorderInfo {
  public let width: CGFloat
  public let styleCode: Int32
  public let color: Color
  public init(width: CGFloat, styleCode: Int32, color: Color) {
    self.width = width
    self.styleCode = styleCode
    self.color = color
  }
}

public typealias TypedBorderSide = UpbNode.TypedBorderSide
public typealias TypedBorderSides = UpbNode.TypedBorderSides

public struct TypedBoxShadow: Equatable {
  public let offsetX: CGFloat
  public let offsetY: CGFloat
  public let blurRadius: CGFloat
  public let spreadRadius: CGFloat
  /// Shadow colour. Its alpha **is** the shadow opacity (web
  /// `format_box_shadows` emits `ox oy blur spread rgba(...)`), so it must not
  /// be multiplied by a second opacity value.
  public let color: Color
  /// CSS `inset`: painted inside the box above the background (`InsetShadowsModifier`).
  public let inset: Bool
  public init(
    offsetX: CGFloat,
    offsetY: CGFloat,
    blurRadius: CGFloat,
    spreadRadius: CGFloat,
    color: Color,
    inset: Bool = false
  ) {
    self.inset = inset
    self.offsetX = offsetX
    self.offsetY = offsetY
    self.blurRadius = blurRadius
    self.spreadRadius = spreadRadius
    self.color = color
  }
}

public struct TypedOutline {
  public let width: CGFloat
  public let styleCode: Int32
  public let color: Color
  public let offset: CGFloat
  public init(width: CGFloat, styleCode: Int32, color: Color, offset: CGFloat) {
    self.width = width
    self.styleCode = styleCode
    self.color = color
    self.offset = offset
  }
}

/// A resolved stop of a CSS `linear-gradient(...)` or `radial-gradient(...)`.
public struct TypedGradientStop: Equatable, Sendable {
  public let color: Color
  public let offset: CGFloat
  public init(color: Color, offset: CGFloat) {
    self.color = color
    self.offset = offset
  }
}

/// A resolved `GradientInfo` message (`LayoutStyle.background_gradient`).
public struct TypedGradient: Equatable, Sendable {
  public let isRadial: Bool
  public let angleDeg: Double
  public let stops: [TypedGradientStop]
  /// The `background-size` tile it repeats in, or `nil` when it fills the box.
  public let tile: BackgroundTile?
  public init(
    isRadial: Bool, angleDeg: Double, stops: [TypedGradientStop], tile: BackgroundTile? = nil
  ) {
    self.isRadial = isRadial
    self.angleDeg = angleDeg
    self.stops = stops
    self.tile = tile
  }
}

/// One `background-size` length: a point length, a fraction of the box, or `auto`.
public enum BackgroundTileLength: Equatable, Sendable {
  case points(CGFloat)
  case fraction(CGFloat)
  case auto
}

/// CSS `background-size` as a tile a gradient repeats in (`background-repeat` defaults to
/// `repeat`). A gradient has no intrinsic size, so `auto` is the box's length on that axis (CSS
/// Backgrounds 3 §3.9).
public struct BackgroundTile: Equatable, Sendable {
  public let width: BackgroundTileLength
  public let height: BackgroundTileLength

  /// The tile's size in a box of `box`.
  public func resolve(in box: CGSize) -> CGSize {
    func axis(_ len: BackgroundTileLength, _ boxLength: CGFloat) -> CGFloat {
      switch len {
      case .points(let pt): return pt
      case .fraction(let f): return f * boxLength
      case .auto: return boxLength
      }
    }
    return CGSize(width: axis(width, box.width), height: axis(height, box.height))
  }
}

/// `background-size` (`LayoutStyle.background_size`, e.g. `"20px 10px"`, `"50%"`, `"cover"`) as the
/// tile a gradient repeats in, or `nil` when the gradient fills the box: unset, invalid, `auto` on
/// both axes, or `cover` / `contain` (which size an image without an intrinsic size or ratio, a
/// gradient, to the box). Only the first layer of a comma-separated list applies: a node has one
/// gradient. Mirrors Android `parseBackgroundTile` (UpbTreeStyle.kt).
public func parseBackgroundTile(_ raw: String) -> BackgroundTile? {
  let first =
    (raw.split(separator: ",", maxSplits: 1, omittingEmptySubsequences: false).first
    .map(String.init) ?? "")
    .trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  if first.isEmpty || first == "cover" || first == "contain" { return nil }
  let tokens = first.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
  guard !tokens.isEmpty, tokens.count <= 2 else { return nil }
  func length(_ token: String) -> BackgroundTileLength? {
    if token == "auto" { return .auto }
    if token.hasSuffix("%") {
      guard let v = Double(token.dropLast()), v.isFinite, v >= 0 else { return nil }
      return .fraction(CGFloat(v / 100))
    }
    if token.hasSuffix("px") {
      guard let v = Double(token.dropLast(2)), v.isFinite, v >= 0 else { return nil }
      return .points(CGFloat(v))
    }
    return token == "0" ? .points(0) : nil
  }
  guard let width = length(tokens[0]) else { return nil }
  let height: BackgroundTileLength
  if tokens.count == 2 {
    guard let h = length(tokens[1]) else { return nil }
    height = h
  } else {
    height = .auto
  }
  if width == .auto && height == .auto { return nil }
  return BackgroundTile(width: width, height: height)
}

/// A resolved CSS `transform`. Scales default to 1 (not 0) so an unset proto
/// field is the identity rather than a collapse.
public struct TypedTransformInfo: Equatable {
  public let translateX: CGFloat
  public let translateY: CGFloat
  public let scaleX: CGFloat
  public let scaleY: CGFloat
  public let rotateDeg: CGFloat
  public let skewXDeg: CGFloat
  public let skewYDeg: CGFloat
  /// A percentage `translate`, as a fraction of the node's own width (CSS `translateX(-50%)`).
  public let translateXFraction: CGFloat
  /// A percentage `translate`, as a fraction of the node's own height.
  public let translateYFraction: CGFloat
  public init(
    translateX: CGFloat = 0.0,
    translateY: CGFloat = 0.0,
    scaleX: CGFloat = 1.0,
    scaleY: CGFloat = 1.0,
    rotateDeg: CGFloat = 0.0,
    skewXDeg: CGFloat = 0.0,
    skewYDeg: CGFloat = 0.0,
    translateXFraction: CGFloat = 0.0,
    translateYFraction: CGFloat = 0.0
  ) {
    self.translateX = translateX
    self.translateY = translateY
    self.scaleX = scaleX
    self.scaleY = scaleY
    self.rotateDeg = rotateDeg
    self.skewXDeg = skewXDeg
    self.skewYDeg = skewYDeg
    self.translateXFraction = translateXFraction
    self.translateYFraction = translateYFraction
  }
}

public struct TypedKeyframeStop {
  public let offset: Float
  public let hasFloatValue: Bool
  public let floatValue: Float
  public let rawValue: String
  public let colorValue: Color?
  public init(
    offset: Float,
    hasFloatValue: Bool,
    floatValue: Float,
    rawValue: String,
    colorValue: Color? = nil
  ) {
    self.offset = offset
    self.hasFloatValue = hasFloatValue
    self.floatValue = floatValue
    self.rawValue = rawValue
    self.colorValue = colorValue
  }
}

public struct TypedAnimationTrack {
  public let propertyCode: Int32
  public let propertyName: String
  public let stops: [TypedKeyframeStop]
  // Per-track timing and declarative transition phases (STATE_SEMANTICS.md §17).
  public let durationMs: Int32
  public let delayMs: Int32
  public let curve: String
  public let transitionOnChange: Bool
  public let animateOnMount: Bool
  public let enterFrom: Float?
  public let animateOnUnmount: Bool
  public let exitTo: Float?
  /// `AnimationTrack.bounds_origin` (§17.7): 0 = parent content box, 1 = bounds root.
  public let boundsOrigin: Int32
  /// The track's own `SpringSpec` (§30), `nil` when it has none.
  public let spring: SpringFields?
  /// `enterFrom` / `exitTo` of a `TRANSLATION_X` / `TRANSLATION_Y` track as a fraction of the
  /// node's own size (§17.3).
  public let enterFromFraction: Bool
  public let exitToFraction: Bool

  public init(
    propertyCode: Int32, propertyName: String, stops: [TypedKeyframeStop],
    durationMs: Int32 = 0, delayMs: Int32 = 0, curve: String = "",
    transitionOnChange: Bool = false, animateOnMount: Bool = false, enterFrom: Float? = nil,
    animateOnUnmount: Bool = false, exitTo: Float? = nil, boundsOrigin: Int32 = 0,
    spring: SpringFields? = nil, enterFromFraction: Bool = false, exitToFraction: Bool = false
  ) {
    self.enterFromFraction = enterFromFraction
    self.exitToFraction = exitToFraction
    self.propertyCode = propertyCode
    self.propertyName = propertyName
    self.stops = stops
    self.durationMs = durationMs
    self.delayMs = delayMs
    self.curve = curve
    self.transitionOnChange = transitionOnChange
    self.animateOnMount = animateOnMount
    self.enterFrom = enterFrom
    self.animateOnUnmount = animateOnUnmount
    self.exitTo = exitTo
    self.boundsOrigin = boundsOrigin
    self.spring = spring
  }

  /// A transition track (§17): never played as a keyframe animation.
  public var isTransition: Bool { transitionOnChange || animateOnMount || animateOnUnmount }
}

/// A CSS `text-align` token, kept as its own type because SwiftUI's
/// `TextAlignment` only has leading / center / trailing and would otherwise
/// collapse `left`, `right`, `start`, `end` and `justify` into two arms. Web
/// emits `TextStyle.text_align` verbatim, so every token has to survive the
/// trip; the TEXT builder decides how to render each one.
public enum TypedTextAlign: Equatable {
  /// Direction-aware start edge.
  case start
  /// Direction-aware end edge.
  case end
  /// Physical left edge.
  case left
  /// Physical right edge.
  case right
  case center
  case justify

  public init?(cssToken: String) {
    switch cssToken {
    case "start": self = .start
    case "end": self = .end
    case "left": self = .left
    case "right": self = .right
    case "center": self = .center
    case "justify": self = .justify
    default: return nil
    }
  }
}

/// Typed `A11yLiveMode`, i.e. `aria-live`.
public enum TypedA11yLive: Equatable {
  case polite
  case assertive
}

/// Whether `lowerName` (lowercased, unquoted) is a generic CSS family `fontFamilyFromCss` maps.
private func isGenericFontFamily(_ lowerName: String) -> Bool {
  switch lowerName {
  case "sans-serif", "system-ui", "ui-sans-serif", "serif", "ui-serif", "monospace", "mono",
    "ui-monospace", "cursive":
    return true
  default:
    return false
  }
}

#if canImport(UIKit)
  private let installedFontFamilies: Set<String> = Set(UIFont.familyNames.map { $0.lowercased() })
#elseif canImport(AppKit)
  private let installedFontFamilies: Set<String> = Set(
    NSFontManager.shared.availableFontFamilies.map { $0.lowercased() })
#else
  private let installedFontFamilies: Set<String> = []
#endif

/// An installed font of family `family` (a font descriptor family lookup), or nil when none is installed or registered.
private func installedFont(
  family: String, size: CGFloat, weight: PlatformFont.Weight, italic: Bool
) -> PlatformFont? {
  guard installedFontFamilies.contains(family.lowercased()) else { return nil }
  #if canImport(UIKit)
    var descriptor = UIFontDescriptor(fontAttributes: [
      .family: family,
      .traits: [UIFontDescriptor.TraitKey.weight: weight],
    ])
    if italic, let d = descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.traitItalic))
    {
      descriptor = d
    }
    return UIFont(descriptor: descriptor, size: size)
  #elseif canImport(AppKit)
    var descriptor = NSFontDescriptor(fontAttributes: [
      .family: family,
      .traits: [NSFontDescriptor.TraitKey.weight: weight],
    ])
    if italic {
      descriptor = descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.italic))
    }
    return NSFont(descriptor: descriptor, size: size)
  #else
    return nil
  #endif
}

/// The font a non-generic family `name` resolves to: the host's `FontResolver`, else a family the
/// app bundles (`Fonts`), else an installed font of that family; nil when none has it.
public func resolveNamedUIFont(
  _ name: String, size: CGFloat, weight: PlatformFont.Weight, italic: Bool
) -> PlatformFont? {
  if let font = PlatformAdapters.shared.fontResolver?.font(
    familyName: name, size: size, weight: weight, italic: italic)
  {
    return font
  }
  if let font = Fonts.shared.font(
    family: name, size: size, weight: cssFontWeight(weight), italic: italic)
  {
    return font
  }
  return installedFont(family: name, size: size, weight: weight, italic: italic)
}

/// The font the first *named* entry of a CSS `font-family` list resolves to (see
/// `resolveNamedUIFont`), in list order as CSS does, or nil when a generic family comes first or
/// no name resolves (the caller then uses `fontFamilyFromCss`). A non-nil result is a face
/// FastText cannot draw.
public func namedUIFontFromCss(
  _ cssFamily: String, size: CGFloat, weight: PlatformFont.Weight, italic: Bool
) -> PlatformFont? {
  for raw in cssFamily.split(separator: ",", omittingEmptySubsequences: false) {
    let name = String(raw)
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
      .trimmingCharacters(in: .whitespacesAndNewlines)
    if name.isEmpty { continue }
    if isGenericFontFamily(name.lowercased()) { return nil }
    if let font = resolveNamedUIFont(name, size: size, weight: weight, italic: italic) {
      return font
    }
  }
  return nil
}

/// `Font.Weight` as the `PlatformFont.Weight` a resolved font is asked for.
public func uiFontWeight(_ weight: Font.Weight?) -> PlatformFont.Weight {
  switch weight {
  case .some(.ultraLight): return .ultraLight
  case .some(.thin): return .thin
  case .some(.light): return .light
  case .some(.medium): return .medium
  case .some(.semibold): return .semibold
  case .some(.bold): return .bold
  case .some(.heavy): return .heavy
  case .some(.black): return .black
  default: return .regular
  }
}

/// Maps a CSS `font-family` list (web emits `TextStyle.font_family` verbatim)
/// onto a SwiftUI `Font.Design` for the system font: the first entry naming a
/// generic family wins (`"Roboto Mono", monospace` -> `.monospaced`); a list of
/// only unknown names falls back to `.default`, and an empty string is `nil`
/// (inherit). A name the host's font resolver (or an installed font) has is
/// drawn with that font instead (`namedUIFontFromCss`, checked first). Mirrors
/// Android's `fontFamilyFromCss`.
public func fontFamilyFromCss(_ cssFamily: String) -> Font.Design? {
  if cssFamily.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return nil }
  for raw in cssFamily.split(separator: ",", omittingEmptySubsequences: false) {
    let name = String(raw)
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    switch name {
    case "":
      continue
    case "sans-serif", "system-ui", "ui-sans-serif":
      return .default
    case "serif", "ui-serif":
      return .serif
    case "monospace", "mono", "ui-monospace":
      return .monospaced
    case "cursive":
      // SwiftUI's `Font.Design` has no cursive arm (Android has
      // `FontFamily.Cursive`); `.rounded` is the nearest system face.
      return .rounded
    default:
      continue
    }
  }
  return .default
}

/// The UA-stylesheet typography a browser applies to the HTML element web picks
/// for a `SemanticTag`. Every field is a *default*: consumers apply it only
/// when the matching typed `TextStyle` field is unset.
///
/// `fontScaleEm` is relative to the inherited size (h1 = 2em, small = .83em...).
public struct SemanticTypography: Equatable, Sendable {
  public let fontScaleEm: CGFloat?
  public let fontWeight: Font.Weight?
  /// `true` italic, `false` upright, `nil` inherit.
  public let isItalic: Bool?
  public let fontDesign: Font.Design?
  /// `TextDecoration` wire number: 1 underline, 2 line-through, `nil` inherit.
  public let textDecorationCode: Int32?

  public init(
    fontScaleEm: CGFloat? = nil,
    fontWeight: Font.Weight? = nil,
    isItalic: Bool? = nil,
    fontDesign: Font.Design? = nil,
    textDecorationCode: Int32? = nil
  ) {
    self.fontScaleEm = fontScaleEm
    self.fontWeight = fontWeight
    self.isItalic = isItalic
    self.fontDesign = fontDesign
    self.textDecorationCode = textDecorationCode
  }

  public var isEmpty: Bool {
    return fontScaleEm == nil && fontWeight == nil && isItalic == nil && fontDesign == nil
      && textDecorationCode == nil
  }

  public static let none = SemanticTypography()
}

/// The UA-stylesheet defaults for `tag`. Mirrors Android's `semanticTypography`
/// one-to-one, including the size multipliers and which tags share an entry.
///
/// TABLE / TR / TH / TD / CAPTION and `svg_element` are deliberately absent:
/// they are deferred, not forgotten. MARK and BLOCKQUOTE have no entry on
/// Android either (their UA styling is a background colour and an inline
/// margin, neither of which is typography), so they inherit here too.
public func semanticTypography(_ tag: SemanticTag) -> SemanticTypography {
  switch tag {
  case .h1: return SemanticTypography(fontScaleEm: 2.0, fontWeight: .bold)
  case .h2: return SemanticTypography(fontScaleEm: 1.5, fontWeight: .bold)
  case .h3: return SemanticTypography(fontScaleEm: 1.17, fontWeight: .bold)
  case .h4: return SemanticTypography(fontScaleEm: 1.0, fontWeight: .bold)
  case .h5: return SemanticTypography(fontScaleEm: 0.83, fontWeight: .bold)
  case .h6: return SemanticTypography(fontScaleEm: 0.67, fontWeight: .bold)
  case .strong, .b: return SemanticTypography(fontWeight: .bold)
  case .em, .i, .cite, .dfn, .`var`, .address: return SemanticTypography(isItalic: true)
  case .code, .pre, .kbd, .samp: return SemanticTypography(fontDesign: .monospaced)
  case .small: return SemanticTypography(fontScaleEm: 0.83)
  case .sub, .sup: return SemanticTypography(fontScaleEm: 0.83)
  case .u, .ins: return SemanticTypography(textDecorationCode: 1)
  case .s, .del: return SemanticTypography(textDecorationCode: 2)
  default: return .none
  }
}

extension UpbNode {
  /// Uniform corner radius.
  ///
  /// The legacy `UINode.border_radius` scalar this used to read is `reserved` in layout.proto,
  /// and unlike every other legacy fallback it was this function's ONLY source, so deleting it
  /// outright would have silently squared off anything whose radius is applied uniformly -
  /// notably the button builder (ComponentRegistry.swift), which reads this and never consults
  /// the per-corner accessors. `border-radius: Npx` lowers to all four `LayoutStyle.radius_*`
  /// corners, so the typed equivalent of "uniform" is "all four corners resolve and agree"; a
  /// genuinely non-uniform radius stays `nil` here and is served by
  /// `borderTopLeftRadiusCgFloat` and friends. Mirrors Android's `cornerRadiusDp`.
  public func cornerRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid, (renderFlags(vp: vp) & STYLE_MASK_RADIUS) != 0,
      let topLeft = borderTopLeftRadiusCgFloat(vp: vp, viewportState: viewportState),
      let topRight = borderTopRightRadiusCgFloat(vp: vp, viewportState: viewportState),
      let bottomLeft = borderBottomLeftRadiusCgFloat(vp: vp, viewportState: viewportState),
      let bottomRight = borderBottomRightRadiusCgFloat(vp: vp, viewportState: viewportState)
    else { return nil }
    guard topLeft == topRight, topLeft == bottomLeft, topLeft == bottomRight else { return nil }
    let topStart = borderTopStartRadiusCgFloat(vp: vp, viewportState: viewportState)
    let topEnd = borderTopEndRadiusCgFloat(vp: vp, viewportState: viewportState)
    let bottomStart = borderBottomStartRadiusCgFloat(vp: vp, viewportState: viewportState)
    let bottomEnd = borderBottomEndRadiusCgFloat(vp: vp, viewportState: viewportState)
    if let topStart = topStart, topStart != topLeft { return nil }
    if let topEnd = topEnd, topEnd != topLeft { return nil }
    if let bottomStart = bottomStart, bottomStart != topLeft { return nil }
    if let bottomEnd = bottomEnd, bottomEnd != topLeft { return nil }
    return topLeft
  }

  public func borderTopLeftRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusTopLeftDp(vp: vp) { return CGFloat(layoutStyleRadiusTopLeftDp(vp: vp)) }
    if hasLayoutStyleRadiusTopLeftTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusTopLeftTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderTopRightRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusTopRightDp(vp: vp) {
      return CGFloat(layoutStyleRadiusTopRightDp(vp: vp))
    }
    if hasLayoutStyleRadiusTopRightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusTopRightTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderBottomLeftRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusBottomLeftDp(vp: vp) {
      return CGFloat(layoutStyleRadiusBottomLeftDp(vp: vp))
    }
    if hasLayoutStyleRadiusBottomLeftTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusBottomLeftTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderBottomRightRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusBottomRightDp(vp: vp) {
      return CGFloat(layoutStyleRadiusBottomRightDp(vp: vp))
    }
    if hasLayoutStyleRadiusBottomRightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusBottomRightTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderTopStartRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusTopStartDp(vp: vp) {
      return CGFloat(layoutStyleRadiusTopStartDp(vp: vp))
    }
    if hasLayoutStyleRadiusTopStartTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusTopStartTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderTopEndRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusTopEndDp(vp: vp) { return CGFloat(layoutStyleRadiusTopEndDp(vp: vp)) }
    if hasLayoutStyleRadiusTopEndTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusTopEndTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderBottomStartRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusBottomStartDp(vp: vp) {
      return CGFloat(layoutStyleRadiusBottomStartDp(vp: vp))
    }
    if hasLayoutStyleRadiusBottomStartTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusBottomStartTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func borderBottomEndRadiusCgFloat(vp: Int64, viewportState: AetherHostState? = nil)
    -> CGFloat?
  {
    guard isValid else { return nil }
    if hasLayoutStyleRadiusBottomEndDp(vp: vp) {
      return CGFloat(layoutStyleRadiusBottomEndDp(vp: vp))
    }
    if hasLayoutStyleRadiusBottomEndTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRadiusBottomEndTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  /// A percentage dimension's fraction (`50%` is `0.5`), or 0 when unset or not finite.
  static func finiteFraction(_ has: Bool, _ read: () -> Float) -> CGFloat {
    guard has else { return 0.0 }
    let v = read()
    return v.isFinite ? CGFloat(v) : 0.0
  }

  /// Percentage corner radii (`border-radius: 50%`) as fractions of the box's shorter side, the
  /// way Compose's `CornerSize(percent)` resolves them, so `50%` on a square is a circle. `nil`
  /// when the corner is unset or a length (see `borderTopLeftRadiusCgFloat` and friends).
  public func borderTopLeftRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusTopLeftPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusTopLeftPercentage(vp: vp) })
  }

  public func borderTopRightRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusTopRightPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusTopRightPercentage(vp: vp) })
  }

  public func borderBottomLeftRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusBottomLeftPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusBottomLeftPercentage(vp: vp) })
  }

  public func borderBottomRightRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusBottomRightPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusBottomRightPercentage(vp: vp) })
  }

  public func borderTopStartRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusTopStartPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusTopStartPercentage(vp: vp) })
  }

  public func borderTopEndRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusTopEndPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusTopEndPercentage(vp: vp) })
  }

  public func borderBottomStartRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusBottomStartPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusBottomStartPercentage(vp: vp) })
  }

  public func borderBottomEndRadiusFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleRadiusBottomEndPercentage(vp: vp) else { return nil }
    return Self.finiteFraction(true, { layoutStyleRadiusBottomEndPercentage(vp: vp) })
  }

  public func backgroundColorVal(vp: Int64, viewportState: AetherHostState? = nil) -> Color? {
    guard isValid else { return nil }
    if hasLayoutStyleBackgroundColorArgb(vp: vp) {
      return Color(argb: UInt32(bitPattern: layoutStyleBackgroundColorArgb(vp: vp)))
    }
    if hasLayoutStyleBackgroundColorTokenKey(vp: vp) {
      if let c = resolveTokenKeyToColor(
        layoutStyleBackgroundColorTokenKey(vp: vp), viewportState: viewportState)
      {
        return c
      }
    }
    return nil
  }

  public func surfaceMaterialVal(
    vp: Int64, viewportState: AetherHostState? = nil
  ) -> SurfaceMaterial {
    guard isValid else { return .unspecified }
    if hasLayoutStyleSurfaceMaterialMaterial(vp: vp) {
      return SurfaceMaterial(rawValue: layoutStyleSurfaceMaterialMaterial(vp: vp))
        ?? .unspecified
    }
    if hasLayoutStyleSurfaceMaterialTokenKey(vp: vp) {
      let key = layoutStyleSurfaceMaterialTokenKey(vp: vp)
      let raw = aetherResolveMaterialTokenKey(key: key)
      if raw > 0, let m = SurfaceMaterial(rawValue: raw) {
        return m
      }
      if let viewportState = viewportState {
        let clean = key.hasPrefix("--") ? String(key.dropFirst(2)) : key
        if let str = viewportState.getThemeVariable(key: key)
          ?? viewportState.getThemeVariable(key: "--\(clean)")
          ?? viewportState.getThemeVariable(key: clean)
        {
          switch str.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
          case "none", "solid": return .none
          case "ultra-thin", "ultrathin", "ultra_thin": return .ultraThin
          case "thin": return .thin
          case "regular": return .regular
          case "thick": return .thick
          case "chrome": return .chrome
          case "liquid-glass", "liquidglass", "liquid_glass": return .liquidGlass
          case "liquid-glass-clear", "liquidglassclear", "liquid_glass_clear":
            return .liquidGlassClear
          case "tonal": return .tonal
          default: break
          }
        }
      }
    }
    return .unspecified
  }

  public func backdropBlurCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleBackdropBlurDp(vp: vp) {
      return CGFloat(layoutStyleBackdropBlurDp(vp: vp))
    }
    if hasLayoutStyleBackdropBlurTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleBackdropBlurTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleBackdropBlurVw(vp: vp) {
      return CGFloat(layoutStyleBackdropBlurVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleBackdropBlurVh(vp: vp) {
      return CGFloat(layoutStyleBackdropBlurVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  /// Resolves `layout_style.background_gradient` (`GradientInfo`) when it carries at least two
  /// stops whose colors all resolve. Mirrors Android's `UpbNode.backgroundGradientVal`.
  public func backgroundGradientVal(vp: Int64, viewportState: AetherHostState? = nil)
    -> TypedGradient?
  {
    guard isValid else { return nil }
    let n = layoutStyleBackgroundGradientStopsCount(vp: vp)
    guard n >= 2 else { return nil }
    var stops: [TypedGradientStop] = []
    stops.reserveCapacity(Int(n))
    for i in 0..<n {
      let color: Color = {
        if hasLayoutStyleBackgroundGradientStopsColorArgb(vp: vp, i) {
          return Color(
            argb: UInt32(bitPattern: layoutStyleBackgroundGradientStopsColorArgb(vp: vp, i)))
        }
        if hasLayoutStyleBackgroundGradientStopsColorTokenKey(vp: vp, i),
          let c = resolveTokenKeyToColor(
            layoutStyleBackgroundGradientStopsColorTokenKey(vp: vp, i),
            viewportState: viewportState)
        {
          return c
        }
        return Color(argb: 0)
      }()
      let rawOffset = CGFloat(layoutStyleBackgroundGradientStopsOffset(vp: vp, i))
      let clampedOffset = min(max(rawOffset, 0.0), 1.0)
      stops.append(TypedGradientStop(color: color, offset: clampedOffset))
    }
    // GRADIENT_KIND_RADIAL == 2 in layout.proto; anything else (LINEAR = 1 or UNSPECIFIED = 0)
    // renders as a linear gradient at `angle_deg`.
    let isRadial = layoutStyleBackgroundGradientKind(vp: vp) == 2
    let angleDeg = Double(layoutStyleBackgroundGradientAngleDeg(vp: vp))
    return TypedGradient(
      isRadial: isRadial, angleDeg: angleDeg, stops: stops,
      tile: parseBackgroundTile(layoutStyleBackgroundSize(vp: vp)))
  }

  public func textColorVal(vp: Int64, viewportState: AetherHostState? = nil) -> Color? {
    guard isValid else { return nil }
    if hasLayoutStyleTextStyleColorArgb(vp: vp) {
      return Color(argb: UInt32(bitPattern: layoutStyleTextStyleColorArgb(vp: vp)))
    }
    if hasLayoutStyleTextStyleColorTokenKey(vp: vp) {
      if let c = resolveTokenKeyToColor(
        layoutStyleTextStyleColorTokenKey(vp: vp), viewportState: viewportState)
      {
        return c
      }
    }
    return nil
  }

  public func borderWidthCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat {
    guard isValid else { return 0.0 }
    let dimDp = layoutStyleBorderWidthDimDp(vp: vp)
    if dimDp > 0 { return CGFloat(dimDp) }
    let tokenKey = layoutStyleBorderWidthDimTokenKey(vp: vp)
    if !tokenKey.isEmpty,
      let resolved = resolveTokenKeyToCgFloat(tokenKey, viewportState: viewportState)
    {
      return resolved
    }
    return CGFloat(layoutStyleBorderWidth(vp: vp))
  }

  public func borderVal(vp: Int64, viewportState: AetherHostState? = nil) -> (
    width: CGFloat, styleCode: Int32, color: Color
  )? {
    guard isValid, (renderFlags(vp: vp) & STYLE_MASK_BORDER) != 0 else { return nil }
    let styleCode = layoutStyleBorderStyle(vp: vp)
    guard styleCode > 0 else { return nil }
    let w = borderWidthCgFloat(vp: vp, viewportState: viewportState)
    let c: Color
    if hasLayoutStyleBorderColorArgb(vp: vp) {
      c = Color(argb: UInt32(bitPattern: layoutStyleBorderColorArgb(vp: vp)))
    } else if hasLayoutStyleBorderColorTokenKey(vp: vp),
      let resolved = resolveTokenKeyToColor(
        layoutStyleBorderColorTokenKey(vp: vp), viewportState: viewportState)
    {
      c = resolved
    } else {
      c = .clear
    }
    return (width: w, styleCode: styleCode, color: c)
  }

  public struct TypedBorderSide: Equatable {
    public let width: CGFloat
    public let styleCode: Int32
    public let color: Color
  }

  public struct TypedBorderSides: Equatable {
    public let top: TypedBorderSide?
    public let bottom: TypedBorderSide?
    public let left: TypedBorderSide?
    public let right: TypedBorderSide?
    public let start: TypedBorderSide?
    public let end: TypedBorderSide?

    public init(
      top: TypedBorderSide? = nil,
      bottom: TypedBorderSide? = nil,
      left: TypedBorderSide? = nil,
      right: TypedBorderSide? = nil,
      start: TypedBorderSide? = nil,
      end: TypedBorderSide? = nil
    ) {
      self.top = top
      self.bottom = bottom
      self.left = left
      self.right = right
      self.start = start
      self.end = end
    }

    /// Physical left border after resolving logical `start`/`end` against `layoutDirection`.
    /// Logical (`start` in LTR, `end` in RTL) wins over physical `left` when both are set.
    public func effectiveLeft(layoutDirection: LayoutDirection) -> TypedBorderSide? {
      return (layoutDirection == .rightToLeft ? end : start) ?? left
    }

    /// Physical right border after resolving logical `start`/`end` against `layoutDirection`.
    /// Logical (`end` in LTR, `start` in RTL) wins over physical `right` when both are set.
    public func effectiveRight(layoutDirection: LayoutDirection) -> TypedBorderSide? {
      return (layoutDirection == .rightToLeft ? start : end) ?? right
    }
  }

  public func borderSidesVal(vp: Int64, viewportState: AetherHostState? = nil) -> TypedBorderSides?
  {
    guard isValid, (renderFlags(vp: vp) & STYLE_MASK_BORDER_SIDES) != 0 else { return nil }
    func resolveSide(
      styleCode: Int32,
      dimDp: @autoclosure () -> Float,
      tokenKey: @autoclosure () -> String,
      width: @autoclosure () -> Float,
      argb: @autoclosure () -> Int32,
      colorTokenKey: @autoclosure () -> String
    ) -> TypedBorderSide? {
      guard styleCode > 0 else { return nil }
      let w: CGFloat
      let dp = dimDp()
      if dp > 0 {
        w = CGFloat(dp)
      } else {
        let tk = tokenKey()
        if !tk.isEmpty,
          let resolved = resolveTokenKeyToCgFloat(tk, viewportState: viewportState)
        {
          w = resolved
        } else {
          w = CGFloat(width())
        }
      }
      guard w > 0 else { return nil }
      let c: Color
      let colorArgb = argb()
      if colorArgb != 0 {
        c = Color(argb: UInt32(bitPattern: colorArgb))
      } else {
        let ctk = colorTokenKey()
        if !ctk.isEmpty,
          let resolvedC = resolveTokenKeyToColor(ctk, viewportState: viewportState)
        {
          c = resolvedC
        } else {
          c = .clear
        }
      }
      return TypedBorderSide(width: w, styleCode: styleCode, color: c)
    }

    let top = resolveSide(
      styleCode: layoutStyleBorderSidesTopStyle(vp: vp),
      dimDp: layoutStyleBorderSidesTopWidthDimDp(vp: vp),
      tokenKey: layoutStyleBorderSidesTopWidthDimTokenKey(vp: vp),
      width: layoutStyleBorderSidesTopWidth(vp: vp),
      argb: layoutStyleBorderSidesTopColorArgb(vp: vp),
      colorTokenKey: layoutStyleBorderSidesTopColorTokenKey(vp: vp)
    )
    let bottom = resolveSide(
      styleCode: layoutStyleBorderSidesBottomStyle(vp: vp),
      dimDp: layoutStyleBorderSidesBottomWidthDimDp(vp: vp),
      tokenKey: layoutStyleBorderSidesBottomWidthDimTokenKey(vp: vp),
      width: layoutStyleBorderSidesBottomWidth(vp: vp),
      argb: layoutStyleBorderSidesBottomColorArgb(vp: vp),
      colorTokenKey: layoutStyleBorderSidesBottomColorTokenKey(vp: vp)
    )
    let left = resolveSide(
      styleCode: layoutStyleBorderSidesLeftStyle(vp: vp),
      dimDp: layoutStyleBorderSidesLeftWidthDimDp(vp: vp),
      tokenKey: layoutStyleBorderSidesLeftWidthDimTokenKey(vp: vp),
      width: layoutStyleBorderSidesLeftWidth(vp: vp),
      argb: layoutStyleBorderSidesLeftColorArgb(vp: vp),
      colorTokenKey: layoutStyleBorderSidesLeftColorTokenKey(vp: vp)
    )
    let right = resolveSide(
      styleCode: layoutStyleBorderSidesRightStyle(vp: vp),
      dimDp: layoutStyleBorderSidesRightWidthDimDp(vp: vp),
      tokenKey: layoutStyleBorderSidesRightWidthDimTokenKey(vp: vp),
      width: layoutStyleBorderSidesRightWidth(vp: vp),
      argb: layoutStyleBorderSidesRightColorArgb(vp: vp),
      colorTokenKey: layoutStyleBorderSidesRightColorTokenKey(vp: vp)
    )
    let start = resolveSide(
      styleCode: layoutStyleBorderSidesStartStyle(vp: vp),
      dimDp: layoutStyleBorderSidesStartWidthDimDp(vp: vp),
      tokenKey: layoutStyleBorderSidesStartWidthDimTokenKey(vp: vp),
      width: layoutStyleBorderSidesStartWidth(vp: vp),
      argb: layoutStyleBorderSidesStartColorArgb(vp: vp),
      colorTokenKey: layoutStyleBorderSidesStartColorTokenKey(vp: vp)
    )
    let end = resolveSide(
      styleCode: layoutStyleBorderSidesEndStyle(vp: vp),
      dimDp: layoutStyleBorderSidesEndWidthDimDp(vp: vp),
      tokenKey: layoutStyleBorderSidesEndWidthDimTokenKey(vp: vp),
      width: layoutStyleBorderSidesEndWidth(vp: vp),
      argb: layoutStyleBorderSidesEndColorArgb(vp: vp),
      colorTokenKey: layoutStyleBorderSidesEndColorTokenKey(vp: vp)
    )
    if top == nil && bottom == nil && left == nil && right == nil && start == nil && end == nil {
      return nil
    }
    return TypedBorderSides(
      top: top, bottom: bottom, left: left, right: right, start: start, end: end)
  }

  public func boxShadowsVal(vp: Int64, viewportState: AetherHostState? = nil) -> [TypedBoxShadow] {
    return boxShadowsList(vp: vp, viewportState: viewportState)
  }

  public func boxShadowsList(vp: Int64, viewportState: AetherHostState? = nil) -> [TypedBoxShadow] {
    guard isValid, (renderFlags(vp: vp) & STYLE_MASK_BOX_SHADOWS) != 0 else { return [] }
    let count = layoutStyleBoxShadowsCount(vp: vp)
    guard count > 0 else { return [] }
    var list: [TypedBoxShadow] = []
    list.reserveCapacity(Int(count))
    for i in 0..<count {
      // The colour's own alpha is the shadow opacity; it used to be pulled out
      // and multiplied back in at draw time, squaring it.
      let c: Color
      if hasLayoutStyleBoxShadowsColorArgb(vp: vp, i) {
        c = Color(argb: UInt32(bitPattern: layoutStyleBoxShadowsColorArgb(vp: vp, i)))
      } else if hasLayoutStyleBoxShadowsColorTokenKey(vp: vp, i) {
        // A token the core could not resolve (a `shadow` token it expands is never left here):
        // no shadow, as CSS draws none for an unknown `var()`. Solid black under the box would
        // show through a translucent background.
        guard
          let resolved = resolveTokenKeyToColor(
            layoutStyleBoxShadowsColorTokenKey(vp: vp, i), viewportState: viewportState)
        else { continue }
        c = resolved
      } else {
        c = .black
      }
      let oxDp = layoutStyleBoxShadowsOffsetXDp(vp: vp, i)
      let offsetX =
        oxDp != 0
        ? CGFloat(oxDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleBoxShadowsOffsetXTokenKey(vp: vp, i), viewportState: viewportState) ?? 0.0)
      let oyDp = layoutStyleBoxShadowsOffsetYDp(vp: vp, i)
      let offsetY =
        oyDp != 0
        ? CGFloat(oyDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleBoxShadowsOffsetYTokenKey(vp: vp, i), viewportState: viewportState) ?? 0.0)
      let blurDp = layoutStyleBoxShadowsBlurRadiusDp(vp: vp, i)
      let blurRadius =
        blurDp != 0
        ? CGFloat(blurDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleBoxShadowsBlurRadiusTokenKey(vp: vp, i), viewportState: viewportState) ?? 0.0)
      let spreadDp = layoutStyleBoxShadowsSpreadRadiusDp(vp: vp, i)
      let spreadRadius =
        spreadDp != 0
        ? CGFloat(spreadDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleBoxShadowsSpreadRadiusTokenKey(vp: vp, i), viewportState: viewportState) ?? 0.0)
      list.append(
        TypedBoxShadow(
          offsetX: offsetX,
          offsetY: offsetY,
          blurRadius: blurRadius,
          spreadRadius: spreadRadius,
          color: c,
          inset: layoutStyleBoxShadowsInset(vp: vp, i)
        )
      )
    }
    return list
  }

  /// Typed `TextStyle.text_shadows` layers (`<offset-x> <offset-y> [blur-radius] [color]`).
  public func textShadowsList(vp: Int64, viewportState: AetherHostState? = nil) -> [TypedBoxShadow]
  {
    guard isValid else { return [] }
    let count = layoutStyleTextStyleTextShadowsCount(vp: vp)
    guard count > 0 else { return [] }
    var list: [TypedBoxShadow] = []
    list.reserveCapacity(Int(count))
    for i in 0..<count {
      let c: Color
      if hasLayoutStyleTextStyleTextShadowsColorArgb(vp: vp, i) {
        c = Color(argb: UInt32(bitPattern: layoutStyleTextStyleTextShadowsColorArgb(vp: vp, i)))
      } else if hasLayoutStyleTextStyleTextShadowsColorTokenKey(vp: vp, i) {
        guard
          let resolved = resolveTokenKeyToColor(
            layoutStyleTextStyleTextShadowsColorTokenKey(vp: vp, i), viewportState: viewportState)
        else { continue }
        c = resolved
      } else {
        c = .black
      }
      let oxDp = layoutStyleTextStyleTextShadowsOffsetXDp(vp: vp, i)
      let offsetX =
        oxDp != 0
        ? CGFloat(oxDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleTextStyleTextShadowsOffsetXTokenKey(vp: vp, i), viewportState: viewportState)
          ?? 0.0)
      let oyDp = layoutStyleTextStyleTextShadowsOffsetYDp(vp: vp, i)
      let offsetY =
        oyDp != 0
        ? CGFloat(oyDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleTextStyleTextShadowsOffsetYTokenKey(vp: vp, i), viewportState: viewportState)
          ?? 0.0)
      let blurDp = layoutStyleTextStyleTextShadowsBlurRadiusDp(vp: vp, i)
      let blurRadius =
        blurDp != 0
        ? CGFloat(blurDp)
        : (resolveTokenKeyToCgFloat(
          layoutStyleTextStyleTextShadowsBlurRadiusTokenKey(vp: vp, i),
          viewportState: viewportState) ?? 0.0)
      list.append(
        TypedBoxShadow(
          offsetX: offsetX,
          offsetY: offsetY,
          blurRadius: blurRadius,
          spreadRadius: 0.0,
          color: c
        )
      )
    }
    return list
  }

  /// Typed `LayoutStyle.outline` (web `outline: {w} {style} {color}` +
  /// `outline-offset`). Mirrors Android's `outlineVal`.
  ///
  /// Two arms used to be missing: the `token_key` arms of `width` and `offset`
  /// (a themed outline width therefore vanished entirely), and the
  /// `BORDER_STYLE_NONE` check -- web emits `outline: {w} none {color}` for
  /// `outline: none` and paints nothing, whereas iOS happily stroked a solid
  /// line of that width.
  public func outlineVal(vp: Int64, viewportState: AetherHostState? = nil) -> TypedOutline? {
    guard isValid, (renderFlags(vp: vp) & STYLE_MASK_OUTLINE) != 0 else { return nil }
    let w: CGFloat
    if hasLayoutStyleOutlineWidthDp(vp: vp) {
      w = CGFloat(layoutStyleOutlineWidthDp(vp: vp))
    } else if hasLayoutStyleOutlineWidthTokenKey(vp: vp),
      let resolved = resolveTokenKeyToCgFloat(
        layoutStyleOutlineWidthTokenKey(vp: vp), viewportState: viewportState)
    {
      w = resolved
    } else {
      return nil
    }
    guard w > 0 else { return nil }
    let styleCode = layoutStyleOutlineStyle(vp: vp)
    guard styleCode != 0 else { return nil }
    let c: Color
    if hasLayoutStyleOutlineColorArgb(vp: vp) {
      c = Color(argb: UInt32(bitPattern: layoutStyleOutlineColorArgb(vp: vp)))
    } else if hasLayoutStyleOutlineColorTokenKey(vp: vp),
      let resolved = resolveTokenKeyToColor(
        layoutStyleOutlineColorTokenKey(vp: vp), viewportState: viewportState)
    {
      c = resolved
    } else {
      c = .clear
    }
    let offset: CGFloat
    if hasLayoutStyleOutlineOffsetDp(vp: vp) {
      offset = CGFloat(layoutStyleOutlineOffsetDp(vp: vp))
    } else if hasLayoutStyleOutlineOffsetTokenKey(vp: vp) {
      offset =
        resolveTokenKeyToCgFloat(
          layoutStyleOutlineOffsetTokenKey(vp: vp), viewportState: viewportState) ?? 0.0
    } else {
      offset = 0.0
    }
    return TypedOutline(width: w, styleCode: styleCode, color: c, offset: offset)
  }

  /// True when the node has an `AnimationConfig` with `animate_on_unmount` or any transition
  /// track with `animate_on_unmount` (STATE_SEMANTICS.md §17.4).
  public func hasUnmountTransition(vp: Int64) -> Bool {
    guard isValid else { return false }
    if animationAnimateOnUnmount(vp: vp) { return true }
    let count = animationTracksCount(vp: vp)
    for i in 0..<count where animationTracksAnimateOnUnmount(vp: vp, i) {
      return true
    }
    return false
  }

  public func animationTracksList(vp: Int64) -> [TypedAnimationTrack] {
    guard isValid else { return [] }
    let count = animationTracksCount(vp: vp)
    guard count > 0 else { return [] }
    var list: [TypedAnimationTrack] = []
    list.reserveCapacity(Int(count))
    for i in 0..<count {
      let stopsCount = animationTracksStopsCount(vp: vp, i)
      var stops: [TypedKeyframeStop] = []
      stops.reserveCapacity(Int(stopsCount))
      for j in 0..<stopsCount {
        var stopColor: Color? = nil
        if hasAnimationTracksStopsColorValueTokenKey(vp: vp, i, j) {
          let tk = animationTracksStopsColorValueTokenKey(vp: vp, i, j)
          if !tk.isEmpty {
            stopColor = resolveTokenKeyToColor(tk, viewportState: nil)
          }
        } else if hasAnimationTracksStopsColorValueArgb(vp: vp, i, j) {
          let argb = animationTracksStopsColorValueArgb(vp: vp, i, j)
          stopColor = Color(argb: UInt32(bitPattern: argb))
        }
        stops.append(
          TypedKeyframeStop(
            offset: animationTracksStopsOffset(vp: vp, i, j),
            hasFloatValue: hasAnimationTracksStopsFloatValue(vp: vp, i, j),
            floatValue: animationTracksStopsFloatValue(vp: vp, i, j),
            rawValue: animationTracksStopsRawValue(vp: vp, i, j),
            colorValue: stopColor
          )
        )
      }
      list.append(
        TypedAnimationTrack(
          propertyCode: animationTracksProperty(vp: vp, i),
          propertyName: animationTracksPropertyName(vp: vp, i),
          stops: stops,
          durationMs: animationTracksDurationMs(vp: vp, i),
          delayMs: animationTracksDelayMs(vp: vp, i),
          curve: animationTracksCurve(vp: vp, i),
          transitionOnChange: animationTracksTransitionOnChange(vp: vp, i),
          animateOnMount: animationTracksAnimateOnMount(vp: vp, i),
          enterFrom: hasAnimationTracksEnterFrom(vp: vp, i)
            ? animationTracksEnterFrom(vp: vp, i) : nil,
          animateOnUnmount: animationTracksAnimateOnUnmount(vp: vp, i),
          exitTo: hasAnimationTracksExitTo(vp: vp, i) ? animationTracksExitTo(vp: vp, i) : nil,
          boundsOrigin: Int32(truncatingIfNeeded: animationTracksBoundsOrigin(vp: vp, i)),
          spring: SpringFields(
            preset: animationTracksSpringPreset(vp: vp, i),
            stiffness: hasAnimationTracksSpringStiffness(vp: vp, i)
              ? animationTracksSpringStiffness(vp: vp, i) : nil,
            dampingRatio: hasAnimationTracksSpringDampingRatio(vp: vp, i)
              ? animationTracksSpringDampingRatio(vp: vp, i) : nil,
            mass: hasAnimationTracksSpringMass(vp: vp, i)
              ? animationTracksSpringMass(vp: vp, i) : nil,
            restThreshold: hasAnimationTracksSpringRestThreshold(vp: vp, i)
              ? animationTracksSpringRestThreshold(vp: vp, i) : nil),
          enterFromFraction: animationTracksEnterFromFraction(vp: vp, i),
          exitToFraction: animationTracksExitToFraction(vp: vp, i)
        )
      )
    }
    return list
  }

  /// Whether this node has a `BOUNDS_X` / `BOUNDS_Y` transition track measured in its parent's
  /// content box (`BOUNDS_ORIGIN_PARENT`, §17.7).
  public func hasParentBoundsPositionTrack(vp: Int64) -> Bool {
    guard isValid else { return false }
    let count = animationTracksCount(vp: vp)
    for i in 0..<count {
      let p = animationTracksProperty(vp: vp, i)
      guard p == 9 || p == 10, animationTracksBoundsOrigin(vp: vp, i) == 0 else { continue }
      if animationTracksTransitionOnChange(vp: vp, i) || animationTracksAnimateOnMount(vp: vp, i)
        || animationTracksAnimateOnUnmount(vp: vp, i)
      {
        return true
      }
    }
    return false
  }

  /// Whether this node has a root-relative `BOUNDS_X` / `BOUNDS_Y` change track (`BOUNDS_ORIGIN_ROOT`
  /// without keyframe stops). A virtualized flat list (`FlatScrollView`) does not track cross-item
  /// root-coordinate deltas across re-layouts, so a list containing such an item stays on the
  /// SwiftUI `LazyVStack` path.
  public func hasRootBoundsMoveTrack(vp: Int64) -> Bool {
    guard isValid else { return false }
    let count = animationTracksCount(vp: vp)
    for i in 0..<count {
      let p = animationTracksProperty(vp: vp, i)
      guard p == 9 || p == 10, animationTracksBoundsOrigin(vp: vp, i) == 1 else { continue }
      if animationTracksTransitionOnChange(vp: vp, i) && animationTracksStopsCount(vp: vp, i) == 0 {
        return true
      }
    }
    return false
  }

  /// Whether a child of this node has a parent-relative `BOUNDS_X` / `BOUNDS_Y` transition track,
  /// so this node declares the parent content-box coordinate space (§17.7). Reads each child's
  /// render flags; only animated children read their tracks.
  public func childrenHaveParentBoundsPositionTrack(vp: Int64) -> Bool {
    let n = childCount(vp: vp)
    var i: Int32 = 0
    while i < n {
      let c = child(vp: vp, index: i)
      if (c.renderFlags(vp: vp) & RENDER_FLAG_HAS_ANIMATION) != 0,
        c.hasParentBoundsPositionTrack(vp: vp)
      {
        return true
      }
      i += 1
    }
    return false
  }

  // Web's `format_dimension_value` gives every typography length three arms:
  // `token_key` (a theme dimension, absolute), `percentage` (emitted as
  // `{p*100}%`, i.e. relative to the inherited font size) and `dp` (absolute
  // `px`). Collapsing them loses the distinction -- a `line-height: 24px`
  // used to be consumed as a 24x multiplier -- so they are kept apart here and
  // resolved at the point of use.
  public enum TypedTextLength: Equatable {
    /// An absolute length in points.
    case points(CGFloat)
    /// A multiple of the inherited font size.
    case em(CGFloat)

    public func resolved(fontSize: CGFloat) -> CGFloat {
      switch self {
      case .points(let p): return p
      case .em(let multiple): return fontSize * multiple
      }
    }
  }

  /// Typed `TextStyle.font_size`, in web precedence order: token -> percentage
  /// -> dp. The legacy `UINode.font_size` int this used to fall back to is
  /// `reserved` in layout.proto.
  public func fontSizeVal(vp: Int64, viewportState: AetherHostState? = nil) -> TypedTextLength? {
    guard isValid else { return nil }
    if hasLayoutStyleTextStyleFontSizeTokenKey(vp: vp) {
      if let resolved = resolveTokenKeyToCgFloat(
        layoutStyleTextStyleFontSizeTokenKey(vp: vp), viewportState: viewportState)
      {
        return .points(resolved)
      }
      return nil
    }
    if hasLayoutStyleTextStyleFontSizePercentage(vp: vp) {
      return .em(CGFloat(layoutStyleTextStyleFontSizePercentage(vp: vp)))
    }
    if hasLayoutStyleTextStyleFontSizeDp(vp: vp) {
      return .points(CGFloat(layoutStyleTextStyleFontSizeDp(vp: vp)))
    }
    return nil
  }

  /// `fontSizeVal` resolved to points. `inheritedFontSize` is what an `em`
  /// font size is measured against; SwiftUI has no ambient font-size query, so
  /// callers pass the size in effect at that point in the tree.
  public func fontSizeCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, inheritedFontSize: CGFloat = 17.0
  ) -> CGFloat? {
    return fontSizeVal(vp: vp, viewportState: viewportState)?.resolved(fontSize: inheritedFontSize)
  }

  public func fontWeightVal(vp: Int64) -> Font.Weight? {
    guard isValid else { return nil }
    // The legacy `UINode.font_weight_bold` bool is `reserved` in layout.proto;
    // `bold` lowers to `TextStyle.font_weight = 700`.
    let fw = layoutStyleTextStyleFontWeight(vp: vp)
    guard fw > 0 else { return nil }
    switch fw {
    case 700...: return .bold
    case 600..<700: return .semibold
    case 500..<600: return .medium
    case ..<400: return .light
    default: return .regular
    }
  }

  /// Typed `TextStyle.font_style` as a tri-state: `nil` for
  /// `FONT_STYLE_UNSPECIFIED` (0), i.e. "inherit"; `false` for
  /// `FONT_STYLE_NORMAL` (1); `true` for `FONT_STYLE_ITALIC` (2).
  ///
  /// Mirrors Android's `fontStyleVal`, which needs the same three states so an
  /// explicit `font-style: normal` can cancel the italic a semantic `<em>`
  /// would otherwise contribute.
  public func fontStyleVal(vp: Int64) -> Bool? {
    guard isValid else { return nil }
    switch layoutStyleTextStyleFontStyle(vp: vp) {
    case 1: return false
    case 2: return true
    default: return nil
    }
  }

  /// Typed `TextStyle.font_style` == `FONT_STYLE_ITALIC`.
  ///
  /// This used to compare against 1, which is `FONT_STYLE_NORMAL`, not
  /// `FONT_STYLE_ITALIC` (2): every `font-style: normal` node rendered italic
  /// and every `font-style: italic` node rendered upright.
  public func isItalic(vp: Int64) -> Bool {
    return fontStyleVal(vp: vp) == true
  }

  /// Typed `TextStyle.line_height`. The token arm is resolved via CoreTokenResolver;
  /// percentage is a multiple of the font size; dp is an absolute height.
  public func lineHeightVal(vp: Int64, viewportState: AetherHostState? = nil) -> TypedTextLength? {
    guard isValid else { return nil }
    if hasLayoutStyleTextStyleLineHeightTokenKey(vp: vp) {
      let key = layoutStyleTextStyleLineHeightTokenKey(vp: vp)
      if let resolved = resolveTokenKeyToCgFloat(key, viewportState: viewportState) {
        return (key.contains("leading") && resolved <= 4.0) ? .em(resolved) : .points(resolved)
      }
    }
    if hasLayoutStyleTextStyleLineHeightPercentage(vp: vp) {
      return .em(CGFloat(layoutStyleTextStyleLineHeightPercentage(vp: vp)))
    }
    if hasLayoutStyleTextStyleLineHeightDp(vp: vp) {
      return .points(CGFloat(layoutStyleTextStyleLineHeightDp(vp: vp)))
    }
    return nil
  }

  public func lineHeightCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, inheritedFontSize: CGFloat = 17.0
  ) -> CGFloat? {
    return lineHeightVal(vp: vp, viewportState: viewportState)?.resolved(
      fontSize: inheritedFontSize)
  }

  /// Typed `TextStyle.letter_spacing`: token -> percentage (of the font size)
  /// -> dp.
  public func letterSpacingVal(vp: Int64, viewportState: AetherHostState? = nil)
    -> TypedTextLength?
  {
    guard isValid else { return nil }
    if hasLayoutStyleTextStyleLetterSpacingTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleTextStyleLetterSpacingTokenKey(vp: vp), viewportState: viewportState
      ).map { .points($0) }
    }
    if hasLayoutStyleTextStyleLetterSpacingPercentage(vp: vp) {
      return .em(CGFloat(layoutStyleTextStyleLetterSpacingPercentage(vp: vp)))
    }
    if hasLayoutStyleTextStyleLetterSpacingDp(vp: vp) {
      return .points(CGFloat(layoutStyleTextStyleLetterSpacingDp(vp: vp)))
    }
    return nil
  }

  /// Typed `TextStyle.user_selectable`.
  public func userSelectableVal(vp: Int64) -> Bool? {
    guard isValid && hasLayoutStyleTextStyleUserSelectable(vp: vp) else { return nil }
    return layoutStyleTextStyleUserSelectable(vp: vp)
  }

  /// Typed `TextStyle.fade_width`.
  public func fadeWidthVal(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleTextStyleFadeWidthTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleTextStyleFadeWidthTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleTextStyleFadeWidthDp(vp: vp) {
      return CGFloat(layoutStyleTextStyleFadeWidthDp(vp: vp))
    }
    return nil
  }

  /// Typed `TextStyle.fade_offset`.
  public func fadeOffsetVal(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleTextStyleFadeOffsetTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleTextStyleFadeOffsetTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleTextStyleFadeOffsetDp(vp: vp) {
      return CGFloat(layoutStyleTextStyleFadeOffsetDp(vp: vp))
    }
    return nil
  }

  /// Typed `TextStyle.font_family`; `nil` when unset (inherit).
  /// See `fontFamilyFromCss`.
  public func fontFamilyVal(vp: Int64) -> Font.Design? {
    guard isValid else { return nil }
    return fontFamilyFromCss(layoutStyleTextStyleFontFamily(vp: vp))
  }

  /// Typed `TextStyle.text_align`, mapped one-to-one onto `TypedTextAlign`.
  /// Unknown / empty -> `nil` (inherit).
  public func textAlignVal(vp: Int64) -> TypedTextAlign? {
    guard let raw = textAlignStr(vp: vp) else { return nil }
    return TypedTextAlign(
      cssToken: raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
  }

  /// Typed `a11y_live` (`A11yLiveMode`). Web emits `aria-live="polite"` /
  /// `"assertive"` and nothing for `NONE`; `nil` here means "no live region".
  public func a11yLiveVal(vp: Int64) -> TypedA11yLive? {
    guard isValid else { return nil }
    switch a11yLive(vp: vp) {
    case 1: return .polite
    case 2: return .assertive
    default: return nil
    }
  }

  // MARK: - Semantic (UA stylesheet) typography
  //
  // Typed field first, semantic-tag UA default second. These are what TEXT /
  // BUTTON feed into `Text(...)`; `nil` means "inherit".

  /// `semanticTypography` for this node. When `semantic_tag` is unset, web
  /// still emits `<h1>`..`<h6>` from `a11y_heading_level`, so the heading
  /// defaults apply in that case too.
  public func semanticTypographyVal(vp: Int64) -> SemanticTypography {
    guard isValid else { return .none }
    let tag = SemanticTag(rawValue: Int32(semanticTag(vp: vp))) ?? .unspecified
    if tag != .unspecified { return semanticTypography(tag) }
    switch a11yHeadingLevel(vp: vp) {
    case 1: return semanticTypography(.h1)
    case 2: return semanticTypography(.h2)
    case 3: return semanticTypography(.h3)
    case 4: return semanticTypography(.h4)
    case 5: return semanticTypography(.h5)
    case 6: return semanticTypography(.h6)
    default: return .none
    }
  }

  /// `fontSizeVal` (typed or legacy) else the semantic default as an `em`
  /// multiple of the inherited size.
  public func resolvedFontSizeVal(vp: Int64, viewportState: AetherHostState? = nil)
    -> TypedTextLength?
  {
    if let typed = fontSizeVal(vp: vp, viewportState: viewportState) { return typed }
    guard let scale = semanticTypographyVal(vp: vp).fontScaleEm else { return nil }
    return .em(scale)
  }

  public func resolvedFontWeight(vp: Int64) -> Font.Weight? {
    return fontWeightVal(vp: vp) ?? semanticTypographyVal(vp: vp).fontWeight
  }

  /// `nil` when neither the typed field nor the semantic tag says anything.
  public func resolvedIsItalic(vp: Int64) -> Bool? {
    return fontStyleVal(vp: vp) ?? semanticTypographyVal(vp: vp).isItalic
  }

  public func resolvedFontDesign(vp: Int64) -> Font.Design? {
    return fontFamilyVal(vp: vp) ?? semanticTypographyVal(vp: vp).fontDesign
  }

  /// `TextDecoration` wire number (1 underline, 2 line-through), 0 for none.
  public func resolvedTextDecorationCode(vp: Int64) -> Int32 {
    let typed = textDecorationCode(vp: vp)
    if typed != 0 { return typed }
    return semanticTypographyVal(vp: vp).textDecorationCode ?? 0
  }

  public func textDecorationCode(vp: Int64) -> Int32 {
    return isValid ? layoutStyleTextStyleTextDecoration(vp: vp) : 0
  }

  public func textTransformCode(vp: Int64) -> Int32 {
    return isValid ? layoutStyleTextStyleTextTransform(vp: vp) : 0
  }

  public func maxLinesVal(vp: Int64) -> Int? {
    guard isValid else { return nil }
    let ml = layoutStyleTextStyleMaxLines(vp: vp)
    return ml > 0 ? Int(ml) : nil
  }

  /// Typed `LayoutStyle.opacity`. Driven by presence, not by `> 0`: `opacity: 0`
  /// is a legitimate value meaning fully transparent, and testing `> 0` made it
  /// indistinguishable from unset and therefore fully opaque.
  public func opacityVal(vp: Int64) -> Double? {
    guard isValid, hasLayoutStyleOpacity(vp: vp) else { return nil }
    return Double(layoutStyleOpacity(vp: vp))
  }

  /// Typed `AnimationConfig.trigger_state_key`.
  public func animationTriggerStateKeyStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let k = animationTriggerStateKey(vp: vp)
    return k.isEmpty ? nil : k
  }

  /// Typed `LayoutStyle.transition_duration_ms`; 0 when unset.
  public func transitionDurationMsVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return layoutStyleTransitionDurationMs(vp: vp)
  }

  /// Typed `LayoutStyle.transform`, or nil when it is the identity. Mirrors
  /// Android's `transformVal`: an unset (0) scale means 1, not a collapse.
  public func transformVal(vp: Int64, viewportState: AetherHostState? = nil) -> TypedTransformInfo?
  {
    guard isValid, (renderFlags(vp: vp) & STYLE_MASK_TRANSFORM) != 0 else { return nil }
    let tx: CGFloat = {
      if hasLayoutStyleTransformTranslateXDp(vp: vp) {
        return CGFloat(layoutStyleTransformTranslateXDp(vp: vp))
      }
      if hasLayoutStyleTransformTranslateXTokenKey(vp: vp) {
        return resolveTokenKeyToCgFloat(
          layoutStyleTransformTranslateXTokenKey(vp: vp), viewportState: viewportState) ?? 0.0
      }
      return 0.0
    }()
    let ty: CGFloat = {
      if hasLayoutStyleTransformTranslateYDp(vp: vp) {
        return CGFloat(layoutStyleTransformTranslateYDp(vp: vp))
      }
      if hasLayoutStyleTransformTranslateYTokenKey(vp: vp) {
        return resolveTokenKeyToCgFloat(
          layoutStyleTransformTranslateYTokenKey(vp: vp), viewportState: viewportState) ?? 0.0
      }
      return 0.0
    }()
    let rawSx = CGFloat(layoutStyleTransformScaleX(vp: vp))
    let rawSy = CGFloat(layoutStyleTransformScaleY(vp: vp))
    let sx = rawSx == 0.0 ? 1.0 : rawSx
    let sy = rawSy == 0.0 ? 1.0 : rawSy
    let rot = CGFloat(layoutStyleTransformRotateDeg(vp: vp))
    let skewX = CGFloat(layoutStyleTransformSkewXDeg(vp: vp))
    let skewY = CGFloat(layoutStyleTransformSkewYDeg(vp: vp))
    let fx = Self.finiteFraction(
      hasLayoutStyleTransformTranslateXPercentage(vp: vp),
      { layoutStyleTransformTranslateXPercentage(vp: vp) })
    let fy = Self.finiteFraction(
      hasLayoutStyleTransformTranslateYPercentage(vp: vp),
      { layoutStyleTransformTranslateYPercentage(vp: vp) })
    if tx == 0.0 && ty == 0.0 && fx == 0.0 && fy == 0.0 && sx == 1.0 && sy == 1.0 && rot == 0.0
      && skewX == 0.0 && skewY == 0.0
    {
      return nil
    }
    return TypedTransformInfo(
      translateX: tx, translateY: ty, scaleX: sx, scaleY: sy, rotateDeg: rot, skewXDeg: skewX,
      skewYDeg: skewY, translateXFraction: fx, translateYFraction: fy)
  }

}
