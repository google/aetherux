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

import CoreGraphics
import CoreText
import Foundation
import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

internal let DEFAULT_PLAIN_STATIC_TYPO_LO: UInt64 = 0
internal let DEFAULT_PLAIN_STATIC_TYPO_HI: UInt64 = 0
internal let TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY: UInt64 = 1 << 62

internal let FAST_TEXT_INTS_PER_RUN: Int = 10
private let DECORATION_UNDERLINE: Int32 = 1 << 0
private let DECORATION_STRIKETHROUGH: Int32 = 1 << 1
private let DECORATION_CODE_PILL: Int32 = 1 << 2
private let DECORATION_MARK_PILL: Int32 = 1 << 3
private let DECORATION_STYLE_SHIFT: Int32 = 4
private let DECORATION_STYLE_MASK: Int32 = 0x7
internal let DECORATION_FAKE_BOLD: Int32 = 1 << 7
private let DECORATION_RADIUS_SHIFT: Int32 = 16
private let DECORATION_RADIUS_MASK: Int32 = 0x7FFF
internal let FAST_TEXT_UNBOUNDED_WIDTH_PX: Int32 = 1_000_000

private let FAST_TEXT_LINE_DOTTED: Int32 = 2
private let FAST_TEXT_LINE_DASHED: Int32 = 3
private let FAST_TEXT_LINE_DOUBLE: Int32 = 4
private let FAST_TEXT_LINE_WAVY: Int32 = 5

private let GLYPH_ADVANCE_ROUNDED: Int32 = 0
private let GLYPH_ADVANCE_GRID_FIT: Int32 = 1
private let GLYPH_ADVANCE_LINEAR: Int32 = 2

internal let FAST_TEXT_RUN_TAP_TRIGGERS: [String] = ["onTap", "onPress", "onClick"]
internal let FAST_TEXT_RUN_LONG_PRESS_TRIGGERS: [String] = ["onLongPress", "onContextMenu"]

/// Diagnostics for tests: counts kept by the FastText text path.
public enum FastTextDiagnostics {
  private static let lock = NSLock()
  nonisolated(unsafe) private static var _platformFallbacks: Int = 0

  /// FastText measurements that fell back to the platform text stack (TextKit).
  public static var platformFallbacks: Int {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _platformFallbacks
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _platformFallbacks = newValue
    }
  }

  internal static func recordFallback() {
    lock.lock()
    _platformFallbacks += 1
    lock.unlock()
  }
}

/// Discovers the system `.ttf`/`.ttc`/`.otf` font files via CoreText and registers them with the
/// native Rust `rustybuzz` shaper (`core/src/fast_text.rs`), retaining the matching `CTFont`
/// instances by `font_id` for direct `CTFontDrawGlyphs` rendering.
internal enum FastTextFontRegistry {
  private enum FontSource {
    case systemUI(weight: PlatformFont.Weight, italic: Bool)
    case systemEmojiUI
    case ctFont(CTFont, [NSNumber: NSNumber], Bool)
  }

  private struct SizedFontKey: Hashable {
    let fontId: Int32
    let sizeBits: UInt32
  }

  private static let lock = NSLock()
  nonisolated(unsafe) private static var initialized = false
  nonisolated(unsafe) private static var fontSourcesById: [Int32: FontSource] = [:]
  nonisolated(unsafe) private static var sizedFonts: [SizedFontKey: CTFont] = [:]
  nonisolated(unsafe) private static var unresolvedFontIds: Set<Int32> = []
  nonisolated(unsafe) private static var pushedFontFallback = true
  nonisolated(unsafe) private static var pushedLocaleTags = ""

  static var isInitialized: Bool {
    lock.lock()
    defer { lock.unlock() }
    return initialized
  }

  static func ensureInitialized() {
    lock.lock()
    let alreadyInit = initialized
    lock.unlock()
    if alreadyInit {
      syncFontFallback()
      Fonts.shared.syncIfNeeded()
      Fonts.shared.registerWithFastText()
      return
    }
    lock.lock()
    if !initialized {
      registerInitialSystemFontLocked()
      // CoreText advances glyphs with fractional (linear, unhinted) subpixel metrics.
      c_upb_set_fast_text_glyph_advance_mode(GLYPH_ADVANCE_LINEAR)
      // SwiftUI draws an icon at its SF Symbol's own frame, which the flat canvas reads from
      // the metrics `FlatIconSymbolMetrics` registers (until then, such a scene falls back).
      c_aether_set_icon_symbol_metrics_mode(1)
      initialized = true
    }
    lock.unlock()
    syncFontFallback()
    // The app's bundled default faces replace the system faces just registered.
    Fonts.shared.syncIfNeeded()
    Fonts.shared.registerWithFastText()
  }

  static func getFont(fontId: Int32, sizePt: CGFloat) -> CTFont? {
    guard fontId >= 0 else { return nil }
    let clampedSize = max(sizePt, 1.0)
    let sizeBits = Float(clampedSize).bitPattern
    let key = SizedFontKey(fontId: fontId, sizeBits: sizeBits)

    lock.lock()
    if let existing = sizedFonts[key] {
      lock.unlock()
      return existing
    }
    var source = fontSourcesById[fontId]
    let isUnresolved = unresolvedFontIds.contains(fontId)
    lock.unlock()

    if source == nil && !isUnresolved {
      source = buildFontSource(fontId: fontId)
      lock.lock()
      if let built = source {
        fontSourcesById[fontId] = built
      } else {
        unresolvedFontIds.insert(fontId)
      }
      lock.unlock()
    }
    guard let resolvedSource = source else { return nil }
    let sized: CTFont
    switch resolvedSource {
    case .systemUI(let uiWeight, let isItalic):
      let base = PlatformFont.systemFont(ofSize: clampedSize, weight: uiWeight) as CTFont
      if isItalic,
        let styled = CTFontCreateCopyWithSymbolicTraits(
          base, clampedSize, nil, .traitItalic, .traitItalic)
      {
        sized = styled
      } else {
        sized = base
      }
    case .systemEmojiUI:
      let base = PlatformFont.systemFont(ofSize: clampedSize, weight: .regular) as CTFont
      let probe = "\u{1F3E0}" as CFString
      sized = CTFontCreateForString(
        base, probe, CFRange(location: 0, length: CFStringGetLength(probe)))
    case .ctFont(let resolvedBase, let baseVariations, let hasOpsz):
      if !baseVariations.isEmpty {
        var variations = baseVariations
        if hasOpsz {
          let opszKey = NSNumber(value: UInt32(0x6F70_737A))
          variations[opszKey] = NSNumber(value: Double(min(max(clampedSize, 17.0), 96.0)))
        }
        let attrs: [CFString: Any] = [kCTFontVariationAttribute: variations]
        let varDesc = CTFontDescriptorCreateWithAttributes(attrs as CFDictionary)
        sized = CTFontCreateCopyWithAttributes(resolvedBase, clampedSize, nil, varDesc)
      } else {
        sized = CTFontCreateCopyWithAttributes(resolvedBase, clampedSize, nil, nil)
      }
    }
    lock.lock()
    if sizedFonts.count >= 512, sizedFonts[key] == nil {
      sizedFonts.removeAll(keepingCapacity: true)
    }
    sizedFonts[key] = sized
    lock.unlock()
    return sized
  }

  /// Pre-resolves the platform `CTFont` for every glyph run in `runs` (`[0, runsSize)` in strides
  /// of `FAST_TEXT_INTS_PER_RUN`) so subsequent UI-thread draw calls hit the cached font dictionary.
  static func prewarmSceneFonts(runs: [Int32], runsSize: Int) {
    var off = 0
    while off + FAST_TEXT_INTS_PER_RUN <= runsSize {
      let fontId = runs[off]
      let sizePx = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[off + 1])))
      if fontId >= 0 && sizePx > 0 {
        _ = getFont(fontId: fontId, sizePt: sizePx)
      }
      off += FAST_TEXT_INTS_PER_RUN
    }
  }

  static func prewarmSceneFonts(runs: UnsafeBufferPointer<Int32>) {
    var off = 0
    while off + FAST_TEXT_INTS_PER_RUN <= runs.count {
      let fontId = runs[off]
      let sizePx = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[off + 1])))
      if fontId >= 0 && sizePx > 0 {
        _ = getFont(fontId: fontId, sizePt: sizePx)
      }
      off += FAST_TEXT_INTS_PER_RUN
    }
  }

  private static func syncFontFallback() {
    let enabled = PerfFlags.fastTextFontFallback
    let tags = enabled ? Locale.preferredLanguages.joined(separator: ",") : ""
    lock.lock()
    if enabled == pushedFontFallback && tags == pushedLocaleTags {
      lock.unlock()
      return
    }
    pushedFontFallback = enabled
    pushedLocaleTags = tags
    lock.unlock()

    let tagBytes = Array(tags.utf8)
    _ = tagBytes.withUnsafeBufferPointer { ptr in
      c_upb_set_fast_text_font_fallback(enabled ? 1 : 0, ptr.baseAddress, ptr.count)
    }
  }

  private static func registerInitialSystemFontLocked() {
    let uiFont = PlatformFont.systemFont(ofSize: 17.0, weight: .regular)
    let ctFont = uiFont as CTFont
    if let url = CTFontCopyAttribute(ctFont, kCTFontURLAttribute) as? URL {
      let path = url.path
      if !path.isEmpty {
        let psName = (CTFontCopyPostScriptName(ctFont) as String?) ?? ""
        let pathBytes = Array(path.utf8)
        let psBytes = Array(psName.utf8)
        let ttcIndex = pathBytes.withUnsafeBufferPointer { p in
          psBytes.withUnsafeBufferPointer { ps in
            c_upb_resolve_ttc_index(p.baseAddress, p.count, ps.baseAddress, ps.count)
          }
        }
        var id = pathBytes.withUnsafeBufferPointer { ptr in
          c_upb_register_fast_text_font(
            ptr.baseAddress,
            ptr.count,
            ttcIndex,
            1,  // Sans-serif
            400,
            0,
            0
          )
        }
        if id < 0 && ttcIndex != 0 {
          id = pathBytes.withUnsafeBufferPointer { ptr in
            c_upb_register_fast_text_font(
              ptr.baseAddress,
              ptr.count,
              0,
              1,  // Sans-serif
              400,
              0,
              0
            )
          }
        }
        if id >= 0 {
          fontSourcesById[id] =
            buildFontSource(fontId: id) ?? .systemUI(weight: .regular, italic: false)
          return
        }
      }
    }

    let fallbackPaths = [
      "/System/Library/Fonts/CoreUI/SFUI.ttc",
      "/System/Library/Fonts/Helvetica.ttc",
      "/System/Library/Fonts/HelveticaNeue.ttc",
    ]
    for path in fallbackPaths where FileManager.default.fileExists(atPath: path) {
      let pathBytes = Array(path.utf8)
      let id = pathBytes.withUnsafeBufferPointer { ptr in
        c_upb_register_fast_text_font(ptr.baseAddress, ptr.count, 0, 1, 400, 0, 0)
      }
      if id >= 0 {
        if let built = buildFontFromFile(path: path, ttcIndex: 0, weight: 400, italic: false) {
          fontSourcesById[id] = built
        }
        return
      }
    }
  }

  private static func buildFontSource(fontId: Int32) -> FontSource? {
    var buf = [UInt8](repeating: 0, count: 1024)
    let written = buf.withUnsafeMutableBufferPointer { ptr in
      c_upb_fast_text_font_file(fontId, ptr.baseAddress, Int32(ptr.count))
    }
    guard written > 0 else { return nil }
    let info = String(decoding: buf.prefix(Int(written)), as: UTF8.self)
    let parts = info.split(separator: "\t", maxSplits: 3, omittingEmptySubsequences: false)
    guard parts.count == 4,
      let ttcIndex = Int32(parts[0]),
      let weight = Int(parts[1])
    else {
      return nil
    }
    let italic = parts[2] == "1"
    let path = String(parts[3])
    return buildFontFromFile(path: path, ttcIndex: ttcIndex, weight: weight, italic: italic)
  }

  private static func buildFontFromFile(
    path: String,
    ttcIndex: Int32,
    weight: Int,
    italic: Bool
  ) -> FontSource? {
    let url = URL(fileURLWithPath: path)
    let stem = url.deletingPathExtension().lastPathComponent.lowercased()
    if (path.contains("/System/Library/Fonts/") || path.contains("/CoreUI/"))
      && (stem == "sfui" || stem == "sfuiitalic" || stem == "sfns" || stem == "sfnsitalic")
    {
      let uiWeight: PlatformFont.Weight =
        switch weight {
        case ..<150: .ultraLight
        case 150..<250: .thin
        case 250..<350: .light
        case 350..<450: .regular
        case 450..<550: .medium
        case 550..<650: .semibold
        case 650..<750: .bold
        case 750..<850: .heavy
        default: .black
        }
      let isItalic = italic || stem.hasSuffix("italic") || (path.hasSuffix(".ttc") && ttcIndex == 1)
      return .systemUI(weight: uiWeight, italic: isItalic)
    }

    let fileInfo = inspectFontFile(url: url, ttcIndex: ttcIndex)
    if fileInfo.postScriptName == ".AppleColorEmojiUI" {
      return .systemEmojiUI
    }
    if !fileInfo.isCollection, ttcIndex == 0,
      let provider = CGDataProvider(url: url as CFURL),
      let cgFont = CGFont(provider)
    {
      let baseFont = CTFontCreateWithGraphicsFont(cgFont, 17.0, nil, nil)
      return makeCTFontSource(baseFont: baseFont, weight: weight, italic: italic)
    }

    if let descriptors = CTFontManagerCreateFontDescriptorsFromURL(url as CFURL)
      as? [CTFontDescriptor],
      !descriptors.isEmpty
    {
      let matchedDesc: CTFontDescriptor? =
        if let psName = fileInfo.postScriptName {
          descriptors.first { desc in
            (CTFontDescriptorCopyAttribute(desc, kCTFontNameAttribute) as? String) == psName
          }
        } else {
          nil
        }
      let idx = Int(ttcIndex)
      let baseDesc =
        matchedDesc ?? ((idx >= 0 && idx < descriptors.count) ? descriptors[idx] : descriptors[0])
      let baseFont = CTFontCreateWithFontDescriptor(baseDesc, 17.0, nil)
      return makeCTFontSource(baseFont: baseFont, weight: weight, italic: italic)
    }

    guard let provider = CGDataProvider(url: url as CFURL),
      let cgFont = CGFont(provider)
    else {
      return nil
    }
    let baseFont = CTFontCreateWithGraphicsFont(cgFont, 17.0, nil, nil)
    return makeCTFontSource(baseFont: baseFont, weight: weight, italic: italic)
  }

  private static func inspectFontFile(
    url: URL,
    ttcIndex: Int32
  ) -> (isCollection: Bool, postScriptName: String?) {
    guard let data = try? Data(contentsOf: url, options: .mappedIfSafe) else {
      return (false, nil)
    }
    func u16(_ off: Int) -> Int? {
      guard off >= 0, off + 2 <= data.count else { return nil }
      return (Int(data[off]) << 8) | Int(data[off + 1])
    }
    func u32(_ off: Int) -> UInt32? {
      guard off >= 0, off + 4 <= data.count else { return nil }
      return (UInt32(data[off]) << 24) | (UInt32(data[off + 1]) << 16)
        | (UInt32(data[off + 2]) << 8) | UInt32(data[off + 3])
    }
    guard let magic = u32(0) else { return (false, nil) }
    let isCollection = (magic == 0x7474_6366)  // 'ttcf'
    let faceOffset: Int
    if isCollection {
      guard let numFonts = u32(8),
        ttcIndex >= 0,
        UInt32(ttcIndex) < numFonts,
        let off = u32(12 + Int(ttcIndex) * 4)
      else {
        return (true, nil)
      }
      faceOffset = Int(off)
    } else {
      faceOffset = 0
    }
    guard let numTables = u16(faceOffset + 4) else { return (isCollection, nil) }
    var nameTableOffset: Int?
    for i in 0..<numTables {
      let rec = faceOffset + 12 + i * 16
      guard let tag = u32(rec), let off = u32(rec + 8) else { break }
      if tag == 0x6E61_6D65 {  // 'name'
        nameTableOffset = Int(off)
        break
      }
    }
    guard let nameOff = nameTableOffset,
      let count = u16(nameOff + 2),
      let stringOffset = u16(nameOff + 4)
    else {
      return (isCollection, nil)
    }
    let storageBase = nameOff + stringOffset
    var fallbackName: String?
    for i in 0..<count {
      let rec = nameOff + 6 + i * 12
      guard let platformID = u16(rec),
        let encodingID = u16(rec + 2),
        let languageID = u16(rec + 4),
        let nameID = u16(rec + 6),
        let length = u16(rec + 8),
        let strOff = u16(rec + 10)
      else {
        break
      }
      guard nameID == 6, length > 0 else { continue }
      let start = storageBase + strOff
      let end = start + length
      guard start >= 0, end <= data.count else { continue }
      let slice = data[start..<end]
      if platformID == 3 || platformID == 0 {
        if let s = String(data: slice, encoding: .utf16BigEndian), !s.isEmpty {
          if languageID == 0x0409 || platformID == 0 {
            return (isCollection, s)
          }
          if fallbackName == nil { fallbackName = s }
        }
      } else if platformID == 1, encodingID == 0, fallbackName == nil {
        if let s = String(data: slice, encoding: .macOSRoman), !s.isEmpty {
          fallbackName = s
        }
      }
    }
    return (isCollection, fallbackName)
  }

  private static func makeCTFontSource(
    baseFont: CTFont,
    weight: Int,
    italic: Bool
  ) -> FontSource {
    guard let axes = CTFontCopyVariationAxes(baseFont) as? [[String: Any]], !axes.isEmpty else {
      return .ctFont(baseFont, [:], false)
    }
    let wghtTag: UInt32 = 0x7767_6874  // 'wght'
    let italTag: UInt32 = 0x6974_616C  // 'ital'
    let opszTag: UInt32 = 0x6F70_737A  // 'opsz'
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
    var variations = (CTFontCopyVariation(baseFont) as? [NSNumber: NSNumber]) ?? [:]
    if hasWght {
      variations[NSNumber(value: wghtTag)] = NSNumber(value: Double(weight))
    }
    if hasItal {
      variations[NSNumber(value: italTag)] = NSNumber(value: italic ? 1.0 : 0.0)
    }
    if hasOpsz {
      variations[NSNumber(value: opszTag)] = NSNumber(value: 17.0)
    }
    return .ctFont(baseFont, variations, hasOpsz)
  }
}

/// Converts an ARGB `Int32` or `UInt32` word into a `CGColor`.
@inline(__always)
internal func cgColorFromArgb(_ argb: Int32) -> CGColor {
  let u = UInt32(bitPattern: argb)
  let a = CGFloat((u >> 24) & 0xFF) / 255.0
  let r = CGFloat((u >> 16) & 0xFF) / 255.0
  let g = CGFloat((u >> 8) & 0xFF) / 255.0
  let b = CGFloat(u & 0xFF) / 255.0
  return PlatformColor(red: r, green: g, blue: b, alpha: a).cgColor
}

/// Converts a SwiftUI `Color` into a packed 32-bit ARGB word.
internal func argbFromSwiftUIColor(_ color: Color) -> UInt32 {
  #if canImport(UIKit)
    let uiColor = UIColor(color)
    var r: CGFloat = 0
    var g: CGFloat = 0
    var b: CGFloat = 0
    var a: CGFloat = 0
    if uiColor.getRed(&r, green: &g, blue: &b, alpha: &a) {
      let ai = UInt32(clamping: Int((a * 255.0).rounded()))
      let ri = UInt32(clamping: Int((r * 255.0).rounded()))
      let gi = UInt32(clamping: Int((g * 255.0).rounded()))
      let bi = UInt32(clamping: Int((b * 255.0).rounded()))
      return (ai << 24) | (ri << 16) | (gi << 8) | bi
    }
  #elseif canImport(AppKit)
    if let srgb = NSColor(color).usingColorSpace(.sRGB) {
      var r: CGFloat = 0
      var g: CGFloat = 0
      var b: CGFloat = 0
      var a: CGFloat = 0
      srgb.getRed(&r, green: &g, blue: &b, alpha: &a)
      let ai = UInt32(clamping: Int((a * 255.0).rounded()))
      let ri = UInt32(clamping: Int((r * 255.0).rounded()))
      let gi = UInt32(clamping: Int((g * 255.0).rounded()))
      let bi = UInt32(clamping: Int((b * 255.0).rounded()))
      return (ai << 24) | (ri << 16) | (gi << 8) | bi
    }
  #endif
  return 0xFF00_0000
}

/// Resolves any non-scalar token or theme typography fields (`fsKind == 3`, `colorKind == 2`,
/// `lhKind == 3`) into scalar `typoLo` / `typoHi` words understood by `c_upb_measure_fast_text`.
internal func resolveFastTextTypography(
  node: UpbNode,
  vp: Int64,
  typoLo: UInt64,
  typoHi: UInt64,
  viewportState: AetherHostState
) -> (UInt64, UInt64) {
  let fsKind = (typoHi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK
  let colorKind = (typoHi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK
  let lhKind = (typoHi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK

  var lo = typoLo
  var hi = typoHi

  let baseFontSize: CGFloat = {
    switch fsKind {
    case 1:
      let v = Float(bitPattern: UInt32(truncatingIfNeeded: typoLo))
      return (v > 0 && v.isFinite) ? CGFloat(v) : 14.0
    case 2:
      let v = Float(bitPattern: UInt32(truncatingIfNeeded: typoLo))
      return (v > 0 && v.isFinite) ? CGFloat(v) * 14.0 : 14.0
    case 3:
      if let resolved = node.resolvedFontSizeVal(vp: vp, viewportState: viewportState)?.resolved(
        fontSize: 14.0),
        resolved > 0
      {
        return resolved
      }
      return 14.0
    default:
      return 14.0
    }
  }()

  if fsKind == 3 {
    let fsBits = UInt64(Float(baseFontSize).bitPattern)
    lo = (lo & 0xFFFF_FFFF_0000_0000) | fsBits
    hi =
      (hi & ~(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT))
      | (1 << TYPO_HI_FONT_SIZE_KIND_SHIFT)
  }

  let isDark = upbColorSchemeIsDark()
  if colorKind == 2 {
    let argb =
      node.textColorVal(vp: vp, viewportState: viewportState).map { argbFromSwiftUIColor($0) }
      ?? (isDark ? 0xFFFF_FFFF : 0xFF00_0000)
    lo = (lo & 0x0000_0000_FFFF_FFFF) | (UInt64(argb) << 32)
    hi =
      (hi & ~(TYPO_HI_COLOR_KIND_MASK << TYPO_HI_COLOR_KIND_SHIFT))
      | (1 << TYPO_HI_COLOR_KIND_SHIFT)
  } else if colorKind == 0 && isDark {
    lo = (lo & 0x0000_0000_FFFF_FFFF) | (UInt64(0xFFFF_FFFF) << 32)
    hi =
      (hi & ~(TYPO_HI_COLOR_KIND_MASK << TYPO_HI_COLOR_KIND_SHIFT))
      | (1 << TYPO_HI_COLOR_KIND_SHIFT)
  }

  if lhKind == 3 {
    if let lh = node.lineHeightVal(vp: vp, viewportState: viewportState)?.resolved(
      fontSize: baseFontSize),
      lh > 0
    {
      let lhBits = UInt64(Float(lh).bitPattern)
      hi =
        (hi & 0xFFFF_FFFF_0000_0000) | lhBits
      hi =
        (hi & ~(TYPO_HI_LINE_HEIGHT_KIND_MASK << TYPO_HI_LINE_HEIGHT_KIND_SHIFT))
        | (1 << TYPO_HI_LINE_HEIGHT_KIND_SHIFT)
    } else {
      hi = hi & ~(TYPO_HI_LINE_HEIGHT_KIND_MASK << TYPO_HI_LINE_HEIGHT_KIND_SHIFT)
    }
  }

  return (lo, hi)
}

/// Draws run `runIndex` of `runs` (FastText's 10-int `PositionedRun` encoding) into `cgContext`:
/// the code or mark pill / background, the glyphs (`CTFontDrawGlyphs`), then underline and
/// strikethrough. `startGlyph` indexes `glyphs` and, doubled, `positions`. Positions are relative
/// to the current `cgContext` origin in logical points.
///
/// Shared by ``FastTextState`` and ``FlatSceneReplayer``, so both paths draw text identically.
internal func drawFastTextRun(
  cgContext: CGContext,
  runs: UnsafeBufferPointer<Int32>,
  runIndex: Int,
  glyphs: UnsafeBufferPointer<Int32>,
  positions: UnsafeBufferPointer<Float>
) {
  let base = runIndex * FAST_TEXT_INTS_PER_RUN
  guard base + FAST_TEXT_INTS_PER_RUN <= runs.count else { return }

  let fontId = runs[base]
  let sizePx = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[base + 1])))
  let fgArgb = runs[base + 2]
  let bgArgb = runs[base + 3]
  let decFlags = runs[base + 4]
  let startGlyph = Int(runs[base + 5])
  let glyphCount = Int(runs[base + 6])
  let startX = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[base + 7])))
  let endX = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[base + 8])))
  let baselineY = CGFloat(Float(bitPattern: UInt32(bitPattern: runs[base + 9])))

  if bgArgb != 0 || (decFlags & (DECORATION_CODE_PILL | DECORATION_MARK_PILL)) != 0 {
    let pillArgb: Int32 =
      bgArgb != 0
      ? bgArgb
      : ((decFlags & DECORATION_MARK_PILL) != 0 ? 0x59FF_EB3B : 0x1A64_748B)
    let topY = baselineY - sizePx * 0.92
    let botY = baselineY + sizePx * 0.26
    let radiusQ = (decFlags >> DECORATION_RADIUS_SHIFT) & DECORATION_RADIUS_MASK
    let radius = radiusQ != 0 ? CGFloat(radiusQ) / 4.0 : sizePx * 0.25
    let rect = CGRect(
      x: min(startX, endX),
      y: topY,
      width: abs(endX - startX),
      height: max(0, botY - topY)
    )
    if rect.width > 0 && rect.height > 0 {
      cgContext.saveGState()
      cgContext.setFillColor(cgColorFromArgb(pillArgb))
      let path = CGPath(
        roundedRect: rect,
        cornerWidth: min(radius, rect.width / 2),
        cornerHeight: min(radius, rect.height / 2),
        transform: nil
      )
      cgContext.addPath(path)
      cgContext.fillPath()
      cgContext.restoreGState()
    }
  }

  if glyphCount > 0,
    startGlyph >= 0,
    startGlyph + glyphCount <= glyphs.count,
    (startGlyph + glyphCount) * 2 <= positions.count,
    let ctFont = FastTextFontRegistry.getFont(fontId: fontId, sizePt: sizePx)
  {
    cgContext.saveGState()
    let fgColor = cgColorFromArgb(fgArgb)
    cgContext.setFillColor(fgColor)
    if (decFlags & DECORATION_FAKE_BOLD) != 0 {
      cgContext.setStrokeColor(fgColor)
      cgContext.setLineWidth(max(sizePx * 0.035, 0.5))
      cgContext.setTextDrawingMode(.fillStroke)
    }
    cgContext.textMatrix = .identity
    // UIKit / SwiftUI `CGContext` has +y downward; `CTFontDrawGlyphs` draws in font space (+y up).
    cgContext.scaleBy(x: 1.0, y: -1.0)

    withUnsafeTemporaryAllocation(of: CGGlyph.self, capacity: glyphCount) { cgGlyphs in
      withUnsafeTemporaryAllocation(of: CGPoint.self, capacity: glyphCount) { cgPoints in
        for i in 0..<glyphCount {
          cgGlyphs[i] = CGGlyph(truncatingIfNeeded: glyphs[startGlyph + i])
          let posIdx = (startGlyph + i) * 2
          cgPoints[i] = CGPoint(
            x: CGFloat(positions[posIdx]),
            y: CGFloat(-positions[posIdx + 1])
          )
        }
        CTFontDrawGlyphs(
          ctFont,
          cgGlyphs.baseAddress!,
          cgPoints.baseAddress!,
          glyphCount,
          cgContext
        )
      }
    }
    cgContext.restoreGState()
  }

  let lineStyle = (decFlags >> DECORATION_STYLE_SHIFT) & DECORATION_STYLE_MASK
  if (decFlags & DECORATION_UNDERLINE) != 0 {
    drawFastTextLine(
      cgContext: cgContext,
      left: min(startX, endX),
      right: max(startX, endX),
      y: baselineY + sizePx * 0.12,
      sizePx: sizePx,
      colorArgb: fgArgb,
      style: lineStyle
    )
  }
  if (decFlags & DECORATION_STRIKETHROUGH) != 0 {
    drawFastTextLine(
      cgContext: cgContext,
      left: min(startX, endX),
      right: max(startX, endX),
      y: baselineY - sizePx * 0.30,
      sizePx: sizePx,
      colorArgb: fgArgb,
      style: lineStyle
    )
  }
}

/// Draws a FastText underline or strikethrough at `y` in `TextDecorationStyle` `style`:
/// round dots, 3:2 dashes, two lines, or a wave.
internal func drawFastTextLine(
  cgContext: CGContext,
  left: CGFloat,
  right: CGFloat,
  y: CGFloat,
  sizePx: CGFloat,
  colorArgb: Int32,
  style: Int32
) {
  guard right > left else { return }
  let thickness = max(sizePx * 0.06, 1.0)
  cgContext.saveGState()
  cgContext.setStrokeColor(cgColorFromArgb(colorArgb))
  cgContext.setLineWidth(thickness)

  switch style {
  case FAST_TEXT_LINE_DOTTED, FAST_TEXT_LINE_DASHED:
    let dotted = style == FAST_TEXT_LINE_DOTTED
    cgContext.setLineCap(dotted ? .round : .butt)
    let lengths: [CGFloat] =
      dotted ? [0.01, thickness * 2.0] : [thickness * 3.0, thickness * 2.0]
    cgContext.setLineDash(phase: 0, lengths: lengths)
    cgContext.move(to: CGPoint(x: left, y: y))
    cgContext.addLine(to: CGPoint(x: right, y: y))
    cgContext.strokePath()
  case FAST_TEXT_LINE_DOUBLE:
    cgContext.move(to: CGPoint(x: left, y: y - thickness))
    cgContext.addLine(to: CGPoint(x: right, y: y - thickness))
    cgContext.move(to: CGPoint(x: left, y: y + thickness))
    cgContext.addLine(to: CGPoint(x: right, y: y + thickness))
    cgContext.strokePath()
  case FAST_TEXT_LINE_WAVY:
    let amp = thickness * 1.5
    let half = thickness * 3.0
    cgContext.move(to: CGPoint(x: left, y: y))
    var x = left
    var up = true
    while x < right {
      let nx = min(x + half, right)
      let cx = (x + nx) / 2.0
      let cy = up ? (y - amp) : (y + amp)
      cgContext.addQuadCurve(to: CGPoint(x: nx, y: y), control: CGPoint(x: cx, y: cy))
      x = nx
      up.toggle()
    }
    cgContext.strokePath()
  default:
    cgContext.move(to: CGPoint(x: left, y: y))
    cgContext.addLine(to: CGPoint(x: right, y: y))
    cgContext.strokePath()
  }
  cgContext.restoreGState()
}

/// The styled runs with actions of TEXT node `handle` as `(run_ref, text)` pairs, once per run,
/// for accessibility custom actions named by their text.
internal func fastTextRunActionLabels(
  vp: Int64,
  handle: Int64,
  text: String
) -> [(UInt32, String)] {
  let node = UpbNode(handle: handle)
  guard vp != 0, node.isValid else { return [] }
  var out: [(UInt32, String)] = []
  let nsText = text as NSString
  let textLen = nsText.length
  let spans = node.packedTextSpans(vp: vp)
  if !spans.isEmpty {
    var seen = Set<UInt32>()
    for span in spans {
      if (span.styleFlags & PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0,
        span.runRef != PACKED_TEXT_SPAN_RUN_REF_NONE,
        seen.insert(span.runRef).inserted
      {
        let start = min(max(span.startUtf16, 0), textLen)
        let end = min(max(span.endUtf16, start), textLen)
        out.append(
          (span.runRef, nsText.substring(with: NSRange(location: start, length: end - start))))
      }
    }
  }
  let indCount = node.truncationIndicatorStyledRunsCount(vp: vp)
  if indCount > 0 {
    let indText = node.truncationIndicatorText(vp: vp) as NSString
    let indLen = indText.length
    for i in 0..<indCount where node.truncationIndicatorStyledRunsActionsCount(vp: vp, i) > 0 {
      let start = min(max(Int(node.truncationIndicatorStyledRunsStartIndex(vp: vp, i)), 0), indLen)
      let len = max(Int(node.truncationIndicatorStyledRunsLength(vp: vp, i)), 0)
      let end = min(max(start + len, start), indLen)
      let ref = PACKED_TEXT_SPAN_RUN_REF_INDICATOR | UInt32(i)
      out.append((ref, indText.substring(with: NSRange(location: start, length: end - start))))
    }
  }
  return out
}

/// Reusable scratch buffers for `c_upb_fetch_fast_text_glyphs` on the main thread.
private final class FastTextDrawBuffers {
  var runs = [Int32](repeating: 0, count: 64 * FAST_TEXT_INTS_PER_RUN)
  var glyphs = [Int32](repeating: 0, count: 512)
  var positions = [Float](repeating: 0, count: 1024)
}

nonisolated(unsafe) private let sharedDrawBuffers = FastTextDrawBuffers()

/// Per-node measurement and drawing state for ``RenderFastTextNode``.
internal final class FastTextState: @unchecked Sendable {
  let vp: Int64
  let handle: Int64
  let revision: Int64
  let typoLo: UInt64
  let typoHi: UInt64
  let maxLines: Int32
  let letterSpacingSp: Float
  let isRtl: Bool
  let viewportState: AetherHostState
  let interaction: InteractionText?
  let prebuiltFallbackModel: RichTextModel?

  private(set) var usePlatformFallback = false
  private var lastMeasuredMinWidthPx: Int32 = -999
  private var lastMeasuredMaxWidthPx: Int32 = -999
  private var lastPackedMeasure: Int64 = 0

  private(set) var fallbackStorage: NSTextStorage?
  private var fallbackLayoutManager: RichLayoutManager?
  private var fallbackContainer: NSTextContainer?
  private var fallbackDrawOffsetY: CGFloat = 0.0

  init(
    vp: Int64,
    handle: Int64,
    revision: Int64,
    typoLo: UInt64,
    typoHi: UInt64,
    maxLines: Int32,
    letterSpacingSp: Float,
    isRtl: Bool,
    viewportState: AetherHostState,
    interaction: InteractionText? = nil,
    prebuiltFallbackModel: RichTextModel? = nil
  ) {
    self.vp = vp
    self.handle = handle
    self.revision = revision
    self.typoLo = typoLo
    self.typoHi = typoHi
    self.maxLines = maxLines
    self.letterSpacingSp = letterSpacingSp
    self.isRtl = isRtl
    self.viewportState = viewportState
    self.interaction = interaction
    self.prebuiltFallbackModel = prebuiltFallbackModel
  }

  func measure(minWidthPx: Int32, maxWidthPx: Int32) -> Int64 {
    if minWidthPx == lastMeasuredMinWidthPx && maxWidthPx == lastMeasuredMaxWidthPx {
      return lastPackedMeasure
    }
    if prebuiltFallbackModel != nil {
      usePlatformFallback = true
      let fallbackPacked = measureWithPlatformTextKit(
        minWidthPx: minWidthPx, maxWidthPx: maxWidthPx)
      lastMeasuredMinWidthPx = minWidthPx
      lastMeasuredMaxWidthPx = maxWidthPx
      lastPackedMeasure = fallbackPacked
      return fallbackPacked
    }
    let hasInteractionNamedFont: Bool = {
      guard
        let ff = resolvedAetherInteractionText(
          interaction, for: UpbNode(handle: handle), vp: vp, viewportState: viewportState)?
          .fontFamilyCss
      else { return false }
      return namedUIFontFromCss(ff, size: 17, weight: .regular, italic: false) != nil
    }()
    let packed: Int64 =
      hasInteractionNamedFont
      ? -1
      : c_upb_measure_fast_text(
        vp,
        handle,
        Int64(bitPattern: typoLo),
        Int64(bitPattern: typoHi),
        maxLines,
        letterSpacingSp,
        minWidthPx,
        maxWidthPx,
        1.0,
        1.0,
        isRtl ? 1 : 0
      )
    if packed >= 0 {
      usePlatformFallback = false
      lastMeasuredMinWidthPx = minWidthPx
      lastMeasuredMaxWidthPx = maxWidthPx
      lastPackedMeasure = packed
      return packed
    }
    usePlatformFallback = true
    FastTextDiagnostics.recordFallback()
    let fallbackPacked = measureWithPlatformTextKit(minWidthPx: minWidthPx, maxWidthPx: maxWidthPx)
    lastMeasuredMinWidthPx = minWidthPx
    lastMeasuredMaxWidthPx = maxWidthPx
    lastPackedMeasure = fallbackPacked
    return fallbackPacked
  }

  private static func minContentWidth(of attr: NSAttributedString) -> Int32 {
    let ns = attr.string as NSString
    let len = ns.length
    guard len > 0 else { return 0 }
    let ws = CharacterSet.whitespacesAndNewlines
    var maxW: CGFloat = 0.0
    var tokenStart = -1
    var idx = 0
    while idx < len {
      let ch = ns.character(at: idx)
      let isWs = Unicode.Scalar(ch).map { ws.contains($0) } ?? false
      if isWs {
        if tokenStart >= 0 {
          let range = NSRange(location: tokenStart, length: idx - tokenStart)
          let w = attr.attributedSubstring(from: range).size().width
          if w > maxW { maxW = w }
          tokenStart = -1
        }
      } else if tokenStart < 0 {
        tokenStart = idx
      }
      idx += 1
      if ch == 0x2D, tokenStart >= 0, idx < len {
        let nextCh = ns.character(at: idx)
        let nextWs = Unicode.Scalar(nextCh).map { ws.contains($0) } ?? false
        if !nextWs {
          let range = NSRange(location: tokenStart, length: idx - tokenStart)
          let w = attr.attributedSubstring(from: range).size().width
          if w > maxW { maxW = w }
          tokenStart = -1
        }
      }
    }
    if tokenStart >= 0 {
      let range = NSRange(location: tokenStart, length: len - tokenStart)
      let w = attr.attributedSubstring(from: range).size().width
      if w > maxW { maxW = w }
    }
    return Int32(ceil(maxW))
  }

  private func measureWithPlatformTextKit(minWidthPx: Int32, maxWidthPx: Int32) -> Int64 {
    MainActor.assumeIsolated {
      let node = UpbNode(handle: handle)
      let model: RichTextModel
      if let prebuilt = prebuiltFallbackModel {
        model = prebuilt
      } else {
        let colorKind = (typoHi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK
        let packedColor: Color? =
          colorKind == 1 ? Color(argb: UInt32(truncatingIfNeeded: typoLo >> 32)) : nil
        model = RichTextModel.build(
          node: node,
          vp: vp,
          viewportState: viewportState,
          layoutDirection: isRtl ? .rightToLeft : .leftToRight,
          colorOverride: packedColor,
          // `RenderFastTextNode` draws a reaching hovered / pressed shadow around the whole node.
          interaction: interaction?.withoutTextShadows()
        )
      }
      let storage = fallbackStorage ?? NSTextStorage()
      let layoutManager = fallbackLayoutManager ?? RichLayoutManager()
      let container = fallbackContainer ?? NSTextContainer(size: .zero)
      if fallbackStorage == nil {
        container.lineFragmentPadding = 0
        layoutManager.addTextContainer(container)
        storage.addLayoutManager(layoutManager)
        fallbackStorage = storage
        fallbackLayoutManager = layoutManager
        fallbackContainer = container
      }

      let boundedMaxW = CGFloat(min(max(maxWidthPx, 0), FAST_TEXT_UNBOUNDED_WIDTH_PX))
      storage.setAttributedString(model.text)
      container.size = CGSize(width: max(boundedMaxW, 1.0), height: .greatestFiniteMagnitude)
      container.maximumNumberOfLines = maxLines == Int32.max ? 0 : max(Int(maxLines), 1)
      container.lineBreakMode =
        container.maximumNumberOfLines > 0
        ? (model.clipsOverflow ? .byClipping : .byTruncatingTail)
        : .byWordWrapping
      layoutManager.ensureLayout(for: container)
      let used = layoutManager.usedRect(for: container)

      let minW = max(minWidthPx, 0)
      // Text that wrapped (or was cut) at the offered width takes all of it, as in CSS and the
      // FastText shaper (`paragraph_box_width`): more line fragments than hard lines.
      let glyphRange = layoutManager.glyphRange(for: container)
      var fragments = 0
      var didTruncate = glyphRange.upperBound < layoutManager.numberOfGlyphs
      layoutManager.enumerateLineFragments(forGlyphRange: glyphRange) {
        _, _, _, lineGlyphRange, _ in
        if layoutManager.truncatedGlyphRange(inLineFragmentForGlyphAt: lineGlyphRange.location)
          .location != NSNotFound
        {
          didTruncate = true
        }
        fragments += 1
      }
      let hardLines = max(model.text.string.components(separatedBy: "\n").count, 1)
      let wrapped =
        maxWidthPx < FAST_TEXT_UNBOUNDED_WIDTH_PX && (fragments > hardLines || didTruncate)
      let finalW: Int32 =
        if minWidthPx < 0 {
          Self.minContentWidth(of: model.text)
        } else if wrapped {
          max(maxWidthPx, minW)
        } else {
          min(max(Int32(ceil(used.width)), minW), max(maxWidthPx, minW))
        }
      let font =
        (storage.length > 0
          ? (storage.attribute(.font, at: 0, effectiveRange: nil) as? PlatformFont)
          : nil) ?? aetherSystemUIFont(ofSize: model.baseFontSize)
      let targetLineHeight = model.targetLineHeight
      let rawH = used.height
      let resolvedH: CGFloat = {
        guard targetLineHeight > 0.0 else { return ceil(rawH) }
        if rawH <= 0.0 {
          return targetLineHeight
        }
        let lineBoxTotal = CGFloat(max(fragments, 1)) * targetLineHeight
        if !model.hasLargerFontSpan {
          return lineBoxTotal
        }
        return max(lineBoxTotal, ceil(rawH))
      }()
      let finalH = Int32(resolvedH)
      let firstBl: Int32
      let lastBl: Int32
      if !model.hasLargerFontSpan, storage.length > 0, layoutManager.numberOfGlyphs > 0,
        targetLineHeight > 0.0
      {
        let targetFirstBl = aetherTargetFirstBaseline(
          font: font as CTFont, targetLineHeight: targetLineHeight)
        let firstLineRect = layoutManager.lineFragmentRect(forGlyphAt: 0, effectiveRange: nil)
        let firstGlyphLoc = layoutManager.location(forGlyphAt: 0)
        let naturalFirstBl = firstLineRect.minY + firstGlyphLoc.y
        fallbackDrawOffsetY = targetFirstBl - naturalFirstBl
        firstBl = Int32(targetFirstBl.rounded())
        lastBl = firstBl + Int32(max(fragments - 1, 0)) * Int32(targetLineHeight)
      } else {
        let extraH = max(0.0, resolvedH - rawH)
        fallbackDrawOffsetY = extraH - floor(extraH * 0.5)
        let dyInt = Int32(fallbackDrawOffsetY.rounded())
        firstBl = Int32(font.ascender.rounded()) + dyInt
        lastBl = max(
          firstBl, finalH + Int32(font.descender.rounded()) - Int32(floor(extraH * 0.5)))
      }
      return Self.packMeasureResult(w: finalW, h: finalH, firstBl: firstBl, lastBl: lastBl)
    }
  }

  private static func packMeasureResult(
    w: Int32,
    h: Int32,
    firstBl: Int32,
    lastBl: Int32
  ) -> Int64 {
    let wc = Int64(min(max(w, 0), 0x7FFF))
    let hc = Int64(min(max(h, 0), 0xFFFF))
    let fb = Int64(UInt16(bitPattern: Int16(clamping: firstBl)))
    let lb = Int64(UInt16(bitPattern: Int16(clamping: lastBl)))
    return (wc << 48) | (hc << 32) | (fb << 16) | lb
  }

  func draw(in cgContext: CGContext) {
    if lastMeasuredMaxWidthPx == -999 {
      _ = measure(minWidthPx: 0, maxWidthPx: FAST_TEXT_UNBOUNDED_WIDTH_PX)
    }
    if usePlatformFallback {
      guard let layoutManager = fallbackLayoutManager,
        let container = fallbackContainer
      else { return }
      let origin = CGPoint(x: 0.0, y: fallbackDrawOffsetY)
      #if canImport(UIKit)
        UIGraphicsPushContext(cgContext)
        let range = layoutManager.glyphRange(for: container)
        layoutManager.drawBackground(forGlyphRange: range, at: origin)
        layoutManager.drawGlyphs(forGlyphRange: range, at: origin)
        UIGraphicsPopContext()
      #elseif canImport(AppKit)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: cgContext, flipped: true)
        let range = layoutManager.glyphRange(for: container)
        layoutManager.drawBackground(forGlyphRange: range, at: origin)
        layoutManager.drawGlyphs(forGlyphRange: range, at: origin)
        NSGraphicsContext.restoreGraphicsState()
      #endif
      return
    }

    let buf = sharedDrawBuffers
    var counts = fetchGlyphs(into: buf)
    if counts == -2 {
      buf.runs = [Int32](repeating: 0, count: buf.runs.count * 2)
      buf.glyphs = [Int32](repeating: 0, count: buf.glyphs.count * 2)
      buf.positions = [Float](repeating: 0, count: buf.positions.count * 2)
      counts = fetchGlyphs(into: buf)
    }
    guard counts > 0 else { return }
    let runCount = Int((UInt32(bitPattern: counts) >> 16) & 0x7FFF)
    buf.runs.withUnsafeBufferPointer { runsPtr in
      buf.glyphs.withUnsafeBufferPointer { glyphsPtr in
        buf.positions.withUnsafeBufferPointer { posPtr in
          for r in 0..<runCount {
            drawFastTextRun(
              cgContext: cgContext,
              runs: runsPtr,
              runIndex: r,
              glyphs: glyphsPtr,
              positions: posPtr
            )
          }
        }
      }
    }
  }

  private func fetchGlyphs(into buf: FastTextDrawBuffers) -> Int32 {
    let runCap = Int32(buf.runs.count / FAST_TEXT_INTS_PER_RUN)
    let glyphCap = Int32(buf.glyphs.count)
    let posCap = Int32(buf.positions.count)
    return buf.runs.withUnsafeMutableBufferPointer { runsPtr in
      buf.glyphs.withUnsafeMutableBufferPointer { glyphsPtr in
        buf.positions.withUnsafeMutableBufferPointer { posPtr in
          c_upb_fetch_fast_text_glyphs(
            vp,
            handle,
            runsPtr.baseAddress,
            runCap,
            glyphsPtr.baseAddress,
            glyphCap,
            posPtr.baseAddress,
            posCap
          )
        }
      }
    }
  }

  func runRef(at point: CGPoint) -> UInt32? {
    if !usePlatformFallback {
      let raw = c_upb_fast_text_hit_test(vp, handle, Float(point.x), Float(point.y))
      return raw != -1 ? UInt32(bitPattern: raw) : nil
    }
    guard let storage = fallbackStorage,
      let layoutManager = fallbackLayoutManager,
      let container = fallbackContainer,
      storage.length > 0
    else { return nil }
    let adjustedPoint = CGPoint(x: point.x, y: point.y - fallbackDrawOffsetY)
    let glyph = layoutManager.glyphIndex(for: adjustedPoint, in: container)
    let rect = layoutManager.boundingRect(
      forGlyphRange: NSRange(location: glyph, length: 1),
      in: container
    )
    guard rect.insetBy(dx: -2, dy: -2).contains(adjustedPoint) else { return nil }
    let index = layoutManager.characterIndexForGlyph(at: glyph)
    guard index < storage.length else { return nil }
    return (storage.attribute(.aetherRunRef, at: index, effectiveRange: nil) as? NSNumber)?
      .uint32Value
  }

  func semanticsText() -> String {
    let node = UpbNode(handle: handle)
    let rawLabel = node.textValueStr(vp: vp) ?? ""
    let hasSpansOrCoalesced = (typoHi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0
    let baseStr = hasSpansOrCoalesced ? (node.coalescedText(vp: vp) ?? rawLabel) : rawLabel
    let txCode = Int32((typoHi >> TYPO_HI_TEXT_TRANSFORM_SHIFT) & TYPO_HI_TEXT_TRANSFORM_MASK)
    switch txCode {
    case 1: return baseStr.uppercased()
    case 2: return baseStr.lowercased()
    case 3: return capitalizeWords(baseStr)
    default: return baseStr
    }
  }
}

/// Custom SwiftUI `Layout` that sizes a `FastText` leaf directly from `c_upb_measure_fast_text`
/// and reports `.firstTextBaseline` / `.lastTextBaseline` alignment guides.
internal struct FastTextLayout: Layout {
  let state: FastTextState

  func sizeThatFits(
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGSize {
    if let w = proposal.width, w <= 0 {
      let packed = state.measure(minWidthPx: -1, maxWidthPx: FAST_TEXT_UNBOUNDED_WIDTH_PX)
      let minW = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
      let h = Int((UInt64(bitPattern: packed) >> 32) & 0xFFFF)
      return CGSize(width: CGFloat(minW), height: CGFloat(h))
    }
    let maxW: Int32 =
      proposal.width.flatMap {
        $0.isFinite ? Int32(clamping: Int(max(0, $0.rounded(.down)))) : nil
      } ?? FAST_TEXT_UNBOUNDED_WIDTH_PX
    let packed = state.measure(minWidthPx: 0, maxWidthPx: maxW)
    let w = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
    let h = Int((UInt64(bitPattern: packed) >> 32) & 0xFFFF)
    return CGSize(width: CGFloat(w), height: CGFloat(h))
  }

  func explicitAlignment(
    of guide: VerticalAlignment,
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGFloat? {
    guard guide == .firstTextBaseline || guide == .lastTextBaseline else { return nil }
    let maxW: Int32 =
      proposal.width.flatMap {
        $0.isFinite && $0 > 0 ? Int32(clamping: Int($0.rounded(.down))) : nil
      } ?? Int32(clamping: Int(max(0, bounds.width.rounded())))
    let packed = state.measure(minWidthPx: 0, maxWidthPx: maxW)
    let firstBl = Int16(bitPattern: UInt16((UInt64(bitPattern: packed) >> 16) & 0xFFFF))
    let lastBl = Int16(bitPattern: UInt16(UInt64(bitPattern: packed) & 0xFFFF))
    let offset = guide == .firstTextBaseline ? CGFloat(firstBl) : CGFloat(lastBl)
    return bounds.minY + offset
  }

  func placeSubviews(
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) {
    let maxW: Int32 =
      proposal.width.flatMap {
        $0.isFinite && $0 > 0 ? Int32(clamping: Int($0.rounded(.down))) : nil
      } ?? Int32(clamping: Int(max(0, bounds.width.rounded())))
    _ = state.measure(minWidthPx: maxW, maxWidthPx: maxW)
    if state.prebuiltFallbackModel == nil {
      FastTextRenderProbe.recordPlacedWidth(
        node: UpbNode(handle: state.handle), vp: state.vp, widthPx: maxW)
    }
    let childProposal = ProposedViewSize(
      width: max(bounds.width, CGFloat(maxW)),
      height: bounds.height
    )
    for subview in subviews {
      subview.place(at: bounds.origin, anchor: .topLeading, proposal: childProposal)
    }
  }
}

#if canImport(UIKit)
  /// UIKit host view used only when a `FastText` node has actionable styled runs (`runDispatch != nil`),
  /// so touches on non-actionable runs pass through (`gestureRecognizerShouldBegin`) to the node's own
  /// SwiftUI gestures.
  internal final class FastTextActionUIView: UIView {
    var state: FastTextState?
    var dispatch: ((UInt32, [String]) -> Bool)?

    override init(frame: CGRect) {
      super.init(frame: frame)
      isOpaque = false
      backgroundColor = .clear
      contentMode = .redraw
      isAccessibilityElement = true
      accessibilityTraits = .staticText
      addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(onTap(_:))))
      addGestureRecognizer(
        UILongPressGestureRecognizer(target: self, action: #selector(onLongPress(_:))))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func configure(
      state: FastTextState, isHeadingOnly: Bool, dispatch: @escaping (UInt32, [String]) -> Bool,
      speechLanguage: String? = nil
    ) {
      self.state = state
      self.dispatch = dispatch
      accessibilityLanguage = speechLanguage
      var traits: UIAccessibilityTraits = .staticText
      if isHeadingOnly {
        traits.insert(.header)
      }
      accessibilityTraits = traits
      let label = state.semanticsText()
      accessibilityLabel = label
      let runLabels = fastTextRunActionLabels(vp: state.vp, handle: state.handle, text: label)
      accessibilityCustomActions =
        runLabels.isEmpty
        ? nil
        : runLabels.map { ref, actionLabel in
          UIAccessibilityCustomAction(name: actionLabel) { [weak self] _ in
            self?.dispatch?(ref, FAST_TEXT_RUN_TAP_TRIGGERS) ?? false
          }
        }
      setNeedsDisplay()
    }

    override func draw(_ rect: CGRect) {
      guard let cgContext = UIGraphicsGetCurrentContext(), let state = state else { return }
      state.draw(in: cgContext)
    }

    override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
      state?.runRef(at: recognizer.location(in: self)) != nil
    }

    @objc private func onTap(_ recognizer: UITapGestureRecognizer) {
      guard let ref = state?.runRef(at: recognizer.location(in: self)) else { return }
      _ = dispatch?(ref, FAST_TEXT_RUN_TAP_TRIGGERS)
    }

    @objc private func onLongPress(_ recognizer: UILongPressGestureRecognizer) {
      guard recognizer.state == .began,
        let ref = state?.runRef(at: recognizer.location(in: self))
      else { return }
      if dispatch?(ref, FAST_TEXT_RUN_LONG_PRESS_TRIGGERS) != true {
        _ = dispatch?(ref, FAST_TEXT_RUN_TAP_TRIGGERS)
      }
    }
  }

  internal struct FastTextActionRepresentable: UIViewRepresentable {
    let state: FastTextState
    let isHeadingOnly: Bool
    let dispatch: (UInt32, [String]) -> Bool
    /// The language VoiceOver speaks the text in (`\.aetherSpeechLanguage`), or nil for the default.
    var speechLanguage: String? = nil

    func makeUIView(context: Context) -> FastTextActionUIView {
      FastTextActionUIView(frame: .zero)
    }

    func updateUIView(_ uiView: FastTextActionUIView, context: Context) {
      uiView.configure(
        state: state, isHeadingOnly: isHeadingOnly, dispatch: dispatch,
        speechLanguage: speechLanguage)
    }
  }
#elseif canImport(AppKit)
  internal final class FastTextActionNSView: NSView {
    var state: FastTextState?
    var dispatch: ((UInt32, [String]) -> Bool)?

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
      super.init(frame: frameRect)
      wantsLayer = true
      layer?.backgroundColor = NSColor.clear.cgColor
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func configure(
      state: FastTextState, isHeadingOnly: Bool, dispatch: @escaping (UInt32, [String]) -> Bool,
      speechLanguage: String? = nil
    ) {
      self.state = state
      self.dispatch = dispatch
      setAccessibilityElement(true)
      setAccessibilityRole(isHeadingOnly ? .staticText : .staticText)
      let label = state.semanticsText()
      setAccessibilityLabel(label)
      let runLabels = fastTextRunActionLabels(vp: state.vp, handle: state.handle, text: label)
      setAccessibilityCustomActions(
        runLabels.isEmpty
          ? nil
          : runLabels.map { ref, actionLabel in
            NSAccessibilityCustomAction(name: actionLabel) { [weak self] in
              self?.dispatch?(ref, FAST_TEXT_RUN_TAP_TRIGGERS) ?? false
            }
          }
      )
      needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
      guard let cgContext = NSGraphicsContext.current?.cgContext, let state = state else { return }
      state.draw(in: cgContext)
    }

    override func mouseDown(with event: NSEvent) {
      let pt = convert(event.locationInWindow, from: nil)
      if let ref = state?.runRef(at: pt) {
        _ = dispatch?(ref, FAST_TEXT_RUN_TAP_TRIGGERS)
      } else {
        super.mouseDown(with: event)
      }
    }

    override func rightMouseDown(with event: NSEvent) {
      let pt = convert(event.locationInWindow, from: nil)
      if let ref = state?.runRef(at: pt) {
        if dispatch?(ref, FAST_TEXT_RUN_LONG_PRESS_TRIGGERS) != true {
          _ = dispatch?(ref, FAST_TEXT_RUN_TAP_TRIGGERS)
        }
      } else {
        super.rightMouseDown(with: event)
      }
    }
  }

  internal struct FastTextActionRepresentable: NSViewRepresentable {
    let state: FastTextState
    let isHeadingOnly: Bool
    let dispatch: (UInt32, [String]) -> Bool
    var speechLanguage: String? = nil

    func makeNSView(context: Context) -> FastTextActionNSView {
      FastTextActionNSView(frame: .zero)
    }

    func updateNSView(_ nsView: FastTextActionNSView, context: Context) {
      nsView.configure(
        state: state, isHeadingOnly: isHeadingOnly, dispatch: dispatch,
        speechLanguage: speechLanguage)
    }
  }
#endif

/// Emits a leaf ``FastTextLayout`` backed by ``FastTextState`` (`rustybuzz` shaping +
/// `CTFontDrawGlyphs`).
internal struct RenderFastTextNode: View {
  let node: UpbNode
  let vp: Int64
  let typoLo: UInt64
  let typoHi: UInt64
  let maxLines: Int32
  let letterSpacingSp: Float
  let isHeadingOnly: Bool
  let layoutDirection: LayoutDirection
  let viewportState: AetherHostState
  let mayBeInvalidated: Bool
  let revision: Int64
  let runDispatch: ((UInt32, [String]) -> Bool)?
  @Environment(\.aetherInteractionText) private var interaction
  @Environment(\.aetherSpeechLanguage) private var speechLanguage

  var body: some View {
    let _ = FastTextFontRegistry.ensureInitialized()
    // Any hovered / pressed typography that reaches the node is drawn in place of its base style.
    let (drawTypoLo, drawTypoHi, drawLetterSpacingSp) = applyAetherInteractionTypography(
      interaction,
      node: node,
      vp: vp,
      typoLo: typoLo,
      typoHi: typoHi,
      letterSpacingSp: letterSpacingSp,
      defaultFontSize: 14.0,
      viewportState: viewportState
    )
    // A hovered / pressed `text-shadow` that reaches the node: FastText only takes unshadowed
    // nodes, so its first layer is drawn here with `.shadow`, as on the SwiftUI text path.
    let interactionShadow: TypedBoxShadow? =
      interaction == nil
      ? nil
      : resolvedAetherInteractionText(
        interaction, for: node, vp: vp, viewportState: viewportState)?.textShadows?.first
    let effectiveTypoHi =
      PerfFlags.androidNativeTextParity
      ? (drawTypoHi | TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY)
      : (drawTypoHi & ~TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY)
    let state = FastTextState(
      vp: vp,
      handle: node.handle,
      revision: revision,
      typoLo: drawTypoLo,
      typoHi: effectiveTypoHi,
      maxLines: maxLines,
      letterSpacingSp: drawLetterSpacingSp,
      isRtl: layoutDirection == .rightToLeft,
      viewportState: viewportState,
      interaction: interaction
    )
    let label = state.semanticsText()
    let _ = FastTextRenderProbe.record(node: node, vp: vp, text: label)
    Group {
      if let dispatch = runDispatch {
        FastTextLayout(state: state) {
          FastTextActionRepresentable(
            state: state,
            isHeadingOnly: isHeadingOnly,
            dispatch: dispatch,
            speechLanguage: speechLanguage
          )
        }
      } else {
        if isHeadingOnly {
          FastTextLayout(state: state) {
            Canvas { ctx, _ in
              let _ = revision
              ctx.withCGContext { cgContext in
                state.draw(in: cgContext)
              }
            }
            .id(revision)
          }
          .accessibilityElement(children: .ignore)
          .accessibilityLabel(aetherSpokenText(label, language: speechLanguage))
          .accessibilityAddTraits(.isHeader)
        } else {
          FastTextLayout(state: state) {
            Canvas { ctx, _ in
              let _ = revision
              ctx.withCGContext { cgContext in
                state.draw(in: cgContext)
              }
            }
            .id(revision)
          }
          .accessibilityElement(children: .ignore)
          .accessibilityLabel(aetherSpokenText(label, language: speechLanguage))
        }
      }
    }
    .modifier(FastTextInteractionShadowModifier(shadow: interactionShadow))
  }
}

/// Test probe recording the latest string rendered by each leaf `RenderFastTextNode` body pass.
enum FastTextRenderProbe {
  private static let lock = NSLock()
  nonisolated(unsafe) private static var renderedById: [String: String] = [:]
  nonisolated(unsafe) private static var placedWidthById: [String: Int32] = [:]

  @inline(__always)
  static func record(node: UpbNode, vp: Int64, text: String) {
    let id = node.id(vp: vp)
    let key = id.isEmpty ? "handle:\(node.handle)" : id
    lock.lock()
    renderedById[key] = text
    lock.unlock()
  }

  static func allRenderedTexts() -> [String] {
    lock.lock()
    defer { lock.unlock() }
    return Array(renderedById.values)
  }

  @inline(__always)
  static func recordPlacedWidth(node: UpbNode, vp: Int64, widthPx: Int32) {
    let id = node.id(vp: vp)
    guard !id.isEmpty else { return }
    lock.lock()
    placedWidthById[id] = widthPx
    lock.unlock()
  }

  static func renderedText(for id: String) -> String? {
    lock.lock()
    defer { lock.unlock() }
    return renderedById[id]
  }

  static func placedWidth(for id: String) -> Int32? {
    lock.lock()
    defer { lock.unlock() }
    return placedWidthById[id]
  }

  static func reset() {
    lock.lock()
    renderedById.removeAll()
    placedWidthById.removeAll()
    lock.unlock()
  }
}

/// Draws `shadow` (a hovered / pressed `text-shadow`) under a FastText node; none when nil.
private struct FastTextInteractionShadowModifier: ViewModifier {
  let shadow: TypedBoxShadow?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let shadow {
      content.shadow(
        color: shadow.color,
        radius: shadow.swiftUIShadowRadius,
        x: shadow.offsetX,
        y: shadow.offsetY
      )
    } else {
      content
    }
  }
}
