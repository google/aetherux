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

import CoreText
import Foundation
import SwiftUI

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// The fonts the app bundles: the `@font-face` rules of its stylesheets, which the build lists in
/// the design tokens (`DesignTokens.font_faces`) and ships in the `aether_fonts` folder of the
/// build output (`<bundles>/aether_fonts/`), which the app adds to its bundle resources.
///
/// Text draws with a bundled family where its `font-family` names it, and everywhere the system
/// font would draw when the `font.sans` (or `font.mono`) token names a bundled family first: the
/// app's own font replaces the system font, in SwiftUI / TextKit and in FastText alike. With no
/// bundled fonts the system fonts draw, as before. Mirrors Android's `Fonts`.
public final class Fonts: @unchecked Sendable {
  public static let shared = Fonts()

  /// Resolves a face's `src` (its path under the app's font root) to a font file URL, or nil when
  /// the app has none. Nil (the default) looks in the `aether_fonts` folder of the main bundle's
  /// resources.
  public var fontFileResolver: ((String) -> URL?)? {
    get { withLock { _fontFileResolver } }
    set {
      withLock {
        _fontFileResolver = newValue
        syncedGeneration = .max
      }
    }
  }

  /// One bundled face whose file resolved.
  internal struct Face {
    let family: String
    let weight: Int
    let maxWeight: Int
    let italic: Bool
    let src: String
    let url: URL
    let baseFont: CTFont
  }

  private let lock = NSLock()
  private var _fontFileResolver: ((String) -> URL?)?
  private var syncedGeneration: UInt64 = .max
  private var fastTextGeneration: UInt64 = .max
  private var faces: [Face] = []
  private var defaultSans: String?
  private var defaultMono: String?

  private init() {}

  private func withLock<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  /// The asset folder the build ships the font files in (`bundler_tokens.rs`).
  public static let assetDirectory = "aether_fonts"

  /// Re-reads the bundled fonts from the core when they changed: resolves and registers each
  /// face's file with CoreText (process scope). Cheap when nothing changed.
  public func syncIfNeeded() {
    let generation = c_aether_app_fonts_generation()
    lock.lock()
    if generation == syncedGeneration {
      lock.unlock()
      return
    }
    let resolver = _fontFileResolver
    lock.unlock()

    let encoded = Self.readEncoded()
    var sans: String?
    var mono: String?
    var resolved: [Face] = []
    for line in encoded.split(separator: "\n", omittingEmptySubsequences: true) {
      let f = line.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
      if f.count == 3, f[0] == "D" {
        if f[1] == "sans" { sans = f[2] }
        if f[1] == "mono" { mono = f[2] }
      } else if f.count == 6, f[0] == "F" {
        let src = f[5]
        guard let url = Self.fileURL(src: src, resolver: resolver) else {
          NSLog("Fonts: no font file for '%@' (%@); it draws as the system font", f[1], src)
          continue
        }
        // Process scope, so `UIFont(name:)` and installed-family lookups see it too.
        CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        let ext = url.pathExtension.lowercased()
        let isCollection = (ext == "ttc" || ext == "otc")
        let baseFont: CTFont? = {
          if !isCollection,
            let provider = CGDataProvider(url: url as CFURL),
            let cgFont = CGFont(provider)
          {
            return CTFontCreateWithGraphicsFont(cgFont, 17.0, nil, nil)
          }
          if let descriptors = CTFontManagerCreateFontDescriptorsFromURL(url as CFURL)
            as? [CTFontDescriptor],
            let descriptor = descriptors.first
          {
            return CTFontCreateWithFontDescriptor(descriptor, 17.0, nil)
          }
          return nil
        }()
        guard let resolvedBaseFont = baseFont else {
          NSLog("Fonts: could not decode font '%@' (%@); it draws as the system font", f[1], src)
          continue
        }
        resolved.append(
          Face(
            family: f[1], weight: Int(f[2]) ?? 400, maxWeight: Int(f[3]) ?? 0, italic: f[4] == "1",
            src: src, url: url, baseFont: resolvedBaseFont))
      }
    }
    lock.lock()
    faces = resolved
    defaultSans = sans
    defaultMono = mono
    syncedGeneration = generation
    lock.unlock()
    if FastTextFontRegistry.isInitialized {
      registerWithFastText()
    }
  }

  /// Hands FastText the default families' face files (`c_aether_register_app_font_face`), once
  /// per fonts generation; called after FastText registered the system faces.
  internal func registerWithFastText() {
    lock.lock()
    let generation = syncedGeneration
    if generation == .max || generation == fastTextGeneration {
      lock.unlock()
      return
    }
    fastTextGeneration = generation
    let snapshot = faces
    lock.unlock()
    for face in snapshot {
      let path = Array(face.url.path.utf8)
      let family = Array(face.family.utf8)
      _ = path.withUnsafeBufferPointer { p in
        family.withUnsafeBufferPointer { fam in
          c_aether_register_app_font_face(
            p.baseAddress, p.count, fam.baseAddress, fam.count, Int32(face.weight),
            Int32(face.maxWeight), face.italic ? 1 : 0)
        }
      }
    }
  }

  private static func readEncoded() -> String {
    let needed = c_aether_app_fonts_encoded(nil, 0)
    guard needed > 0 else { return "" }
    var buffer = [UInt8](repeating: 0, count: needed)
    let written = buffer.withUnsafeMutableBufferPointer {
      c_aether_app_fonts_encoded($0.baseAddress, $0.count)
    }
    guard written == needed else { return "" }
    return String(decoding: buffer, as: UTF8.self)
  }

  private static func fileURL(src: String, resolver: ((String) -> URL?)?) -> URL? {
    if let resolver = resolver {
      guard let url = resolver(src), FileManager.default.fileExists(atPath: url.path) else {
        return nil
      }
      return url
    }
    let clean = src.trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
    guard !clean.isEmpty, !clean.split(separator: "/").contains("..") else { return nil }
    guard let root = Bundle.main.resourceURL else { return nil }
    let url = root.appendingPathComponent(assetDirectory).appendingPathComponent(clean)
    return FileManager.default.fileExists(atPath: url.path) ? url : nil
  }

  /// CSS font matching's preference order for weight `available` when `desired` is asked (lower
  /// first); mirrors FastText's `css_weight_match_rank`.
  internal static func cssWeightMatchRank(desired: Int, available: Int) -> Int {
    if available == desired { return 0 }
    if (400...500).contains(desired) {
      if available > desired && available <= 500 { return available - desired }
      if available < desired { return 1_000 + (desired - available) }
      return 2_000 + (available - desired)
    }
    if desired < 400 {
      return available < desired ? desired - available : 1_000 + (available - desired)
    }
    return available > desired ? available - desired : 1_000 + (desired - available)
  }

  /// The font of bundled `family` (any case) at `size` points, `weight` (CSS 1...1000) and
  /// `italic`, chosen among its faces as CSS font matching does; nil when the app does not bundle
  /// the family.
  public func font(family: String, size: CGFloat, weight: Int, italic: Bool) -> PlatformFont? {
    syncIfNeeded()
    let candidates = withLock {
      faces.filter { $0.family.caseInsensitiveCompare(family) == .orderedSame }
    }
    guard
      let face = candidates.min(by: { a, b in
        Self.rank(a, weight: weight, italic: italic) < Self.rank(b, weight: weight, italic: italic)
      })
    else { return nil }
    let wghtTag: UInt32 = 0x7767_6874  // 'wght'
    let italTag: UInt32 = 0x6974_616C  // 'ital'
    let opszTag: UInt32 = 0x6F70_737A  // 'opsz'
    var sizedFont: CTFont
    if let axes = CTFontCopyVariationAxes(face.baseFont) as? [[String: Any]], !axes.isEmpty {
      var hasWght = false
      var hasItal = false
      var hasOpsz = false
      let idKey = kCTFontVariationAxisIdentifierKey as String
      for axis in axes {
        if let id = (axis[idKey] as? NSNumber)?.uint32Value {
          if id == wghtTag { hasWght = true }
          if id == italTag { hasItal = true }
          if id == opszTag { hasOpsz = true }
        }
      }
      var variations = (CTFontCopyVariation(face.baseFont) as? [NSNumber: NSNumber]) ?? [:]
      if hasWght {
        let targetWeight =
          face.maxWeight > face.weight ? min(max(weight, face.weight), face.maxWeight) : face.weight
        variations[NSNumber(value: wghtTag)] = NSNumber(value: Double(targetWeight))
      }
      if hasItal {
        variations[NSNumber(value: italTag)] = NSNumber(value: italic ? 1.0 : 0.0)
      }
      if hasOpsz {
        variations[NSNumber(value: opszTag)] = NSNumber(value: Double(size))
      }
      if !variations.isEmpty {
        let varDesc = CTFontDescriptorCreateWithAttributes(
          [kCTFontVariationAttribute as String: variations] as CFDictionary)
        sizedFont = CTFontCreateCopyWithAttributes(face.baseFont, size, nil, varDesc)
      } else {
        sizedFont = CTFontCreateCopyWithAttributes(face.baseFont, size, nil, nil)
      }
      if italic && !hasItal && !face.italic,
        let italicCopy = CTFontCreateCopyWithSymbolicTraits(
          sizedFont, size, nil, .traitItalic, .traitItalic)
      {
        sizedFont = italicCopy
      }
    } else {
      sizedFont = CTFontCreateCopyWithAttributes(face.baseFont, size, nil, nil)
      if italic && !face.italic,
        let italicCopy = CTFontCreateCopyWithSymbolicTraits(
          sizedFont, size, nil, .traitItalic, .traitItalic)
      {
        sizedFont = italicCopy
      }
    }
    return sizedFont as PlatformFont
  }

  private static func rank(_ face: Face, weight: Int, italic: Bool) -> (Int, Int) {
    let w =
      face.maxWeight > face.weight && (face.weight...face.maxWeight).contains(weight)
      ? 0 : cssWeightMatchRank(desired: weight, available: face.weight)
    return (face.italic == italic ? 0 : 1, w)
  }

  /// The bundled font the system font of `design` is replaced with: the `font.sans` family for the
  /// default design, the `font.mono` family for monospaced; nil when the app bundles no such
  /// default (the system font draws).
  public func defaultFont(
    design: Font.Design?, size: CGFloat, weight: Int, italic: Bool
  ) -> PlatformFont? {
    syncIfNeeded()
    let family: String? = withLock {
      switch design {
      case .none, .some(.default): return defaultSans
      case .some(.monospaced): return defaultMono
      default: return nil
      }
    }
    guard let family = family else { return nil }
    return font(family: family, size: size, weight: weight, italic: italic)
  }

  /// Whether the app bundles a default family for `design` (see `defaultFont`).
  public func hasDefaultFont(design: Font.Design?) -> Bool {
    syncIfNeeded()
    return withLock {
      switch design {
      case .none, .some(.default): return defaultSans != nil
      case .some(.monospaced): return defaultMono != nil
      default: return false
      }
    }
  }
}

/// The CSS weight (1...1000) of a SwiftUI font weight.
internal func cssFontWeight(_ weight: Font.Weight?) -> Int {
  switch weight {
  case .some(.ultraLight): return 100
  case .some(.thin): return 200
  case .some(.light): return 300
  case .some(.medium): return 500
  case .some(.semibold): return 600
  case .some(.bold): return 700
  case .some(.heavy): return 800
  case .some(.black): return 900
  default: return 400
  }
}

/// The CSS weight (1...1000) of a platform font weight (nearest of the named weights).
internal func cssFontWeight(_ weight: PlatformFont.Weight) -> Int {
  let named: [(PlatformFont.Weight, Int)] = [
    (.ultraLight, 100), (.thin, 200), (.light, 300), (.regular, 400), (.medium, 500),
    (.semibold, 600), (.bold, 700), (.heavy, 800), (.black, 900),
  ]
  return named.min(by: {
    abs($0.0.rawValue - weight.rawValue) < abs($1.0.rawValue - weight.rawValue)
  })?.1
    ?? 400
}

/// `Font.system(size:weight:design:)`, or the app's bundled default font for `design` when it
/// bundles one (`Fonts.defaultFont`). For `.serif`, `.monospaced`, and `.rounded`, uses the same
/// platform font (`TimesNewRomanPSMT`, `Menlo-Regular`, `SnellRoundhand`) that `FastText` and
/// `RichText` resolve.
internal func aetherSystemFont(
  size: CGFloat, weight: Font.Weight? = nil, design: Font.Design? = nil, italic: Bool = false
) -> Font {
  if let ui = Fonts.shared.defaultFont(
    design: design, size: size, weight: cssFontWeight(weight), italic: italic)
  {
    return Font(ui as CTFont)
  }
  switch design {
  case .some(.serif), .some(.monospaced), .some(.rounded):
    return Font(
      aetherResolvedUIFont(size: size, weight: weight, design: design, italic: italic) as CTFont
    )
  default:
    let base: Font = .system(size: size, weight: weight ?? .regular, design: .default)
    return italic ? base.italic() : base
  }
}

/// `PlatformFont.systemFont(ofSize:weight:)`, or the app's bundled default sans font.
internal func aetherSystemUIFont(
  ofSize size: CGFloat, weight: PlatformFont.Weight = .regular
) -> PlatformFont {
  Fonts.shared.defaultFont(
    design: .default, size: size, weight: cssFontWeight(weight), italic: false)
    ?? PlatformFont.systemFont(ofSize: size, weight: weight)
}

private func aetherDesignCTFont(
  postScriptName: String,
  size: CGFloat,
  weight: Int,
  italic: Bool
) -> CTFont {
  let base = CTFontCreateWithName(postScriptName as CFString, size, nil)
  var traits: CTFontSymbolicTraits = []
  if italic { traits.insert(.traitItalic) }
  if weight >= 600 { traits.insert(.traitBold) }
  if !traits.isEmpty,
    let styled = CTFontCreateCopyWithSymbolicTraits(base, size, nil, traits, traits)
  {
    return styled
  }
  return base
}

/// Resolves the `PlatformFont` matching `aetherSystemFont(size:weight:design:italic:)` so callers
/// can read its natural line height (`aetherLineHeight`) or pass it to TextKit / CoreText.
internal func aetherResolvedUIFont(
  size: CGFloat, weight: Font.Weight? = nil, design: Font.Design? = nil, italic: Bool = false
) -> PlatformFont {
  let cssW = cssFontWeight(weight)
  if let ui = Fonts.shared.defaultFont(
    design: design, size: size, weight: cssW, italic: italic)
  {
    return ui
  }
  switch design {
  case .some(.serif):
    return aetherDesignCTFont(
      postScriptName: "TimesNewRomanPSMT", size: size, weight: cssW, italic: italic
    ) as PlatformFont
  case .some(.monospaced):
    return aetherDesignCTFont(
      postScriptName: "Menlo-Regular", size: size, weight: cssW, italic: italic
    ) as PlatformFont
  case .some(.rounded):
    return aetherDesignCTFont(
      postScriptName: "SnellRoundhand", size: size, weight: cssW, italic: italic
    ) as PlatformFont
  default:
    let base = PlatformFont.systemFont(ofSize: size, weight: uiFontWeight(weight))
    guard italic else { return base }
    let ct = base as CTFont
    if let styled = CTFontCreateCopyWithSymbolicTraits(
      ct, size, nil, .traitItalic, .traitItalic)
    {
      return styled as PlatformFont
    }
    return base
  }
}
