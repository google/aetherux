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

// The rich text path (milestone 2, decision D1): a TEXT node whose runs carry inline
// attachments, actions, rounded backgrounds, non-solid lines or font axes, or whose text style
// asks for a start / middle / word cut, a truncation indicator ("…more"), auto-size, axes or a
// non-solid line, renders through TextKit 1 in a small UIView instead of SwiftUI `Text`:
//
//  - attachments are `NSTextAttachment`s at a fixed point size, aligned bottom / baseline /
//    center, loaded through the image cache;
//  - run tap and long press are hit-tested on the glyphs; a touch elsewhere is left to the
//    node's own SwiftUI gestures. Each actionable run is an accessibility custom action;
//  - rounded backgrounds and wavy underlines are drawn by the layout manager, dotted / dashed /
//    double lines are `NSUnderlineStyle` patterns;
//  - cuts and auto-size are computed with the same layout manager against the proposed width
//    (shared step semantics), keeping the kept text's attributes and the indicator's.

import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

extension NSAttributedString.Key {
  /// A run with actions: its packed `runRef` (`UInt32` in an `NSNumber`).
  static let aetherRunRef = NSAttributedString.Key("aether.runRef")
  /// Corner radius of the run's `backgroundColor`, in points.
  static let aetherBackgroundRadius = NSAttributedString.Key("aether.backgroundRadius")
  /// Draw the run's underline as a wave.
  static let aetherWavy = NSAttributedString.Key("aether.wavy")
  /// URL of an inline `NSTextAttachment` run, resolved after truncation cuts.
  static let aetherAttachmentUrl = NSAttributedString.Key("aether.attachmentUrl")
}

// Proto enum values, named as in layout.proto.
private let TEXT_TRUNCATION_END: Int32 = 1
private let TEXT_TRUNCATION_START: Int32 = 2
private let TEXT_TRUNCATION_MIDDLE: Int32 = 3
private let TEXT_TRUNCATION_END_AT_WORD: Int32 = 4
private let TEXT_TRUNCATION_FADE: Int32 = 5
private let TEXT_DECORATION_STYLE_SOLID: Int32 = 1
private let TEXT_DECORATION_STYLE_DOTTED: Int32 = 2
private let TEXT_DECORATION_STYLE_DASHED: Int32 = 3
private let TEXT_DECORATION_STYLE_DOUBLE: Int32 = 4
private let TEXT_DECORATION_STYLE_WAVY: Int32 = 5
private let INLINE_ATTACHMENT_ALIGN_BOTTOM: Int32 = 1
private let INLINE_ATTACHMENT_ALIGN_BASELINE: Int32 = 2
private let INLINE_ATTACHMENT_ALIGN_CENTER: Int32 = 3

private let richSpanFlags: Int32 =
  PACKED_TEXT_SPAN_FLAG_ATTACHMENT | PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS
  | PACKED_TEXT_SPAN_FLAG_ROUNDED_BG | PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS
  | PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING | PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY

/// A run's `font_family` as a system design (``fontFamilyFromCss``); `fallback` when unset.
private func runDesign(
  _ family: String, fallback: PlatformFontDescriptor.SystemDesign?
) -> PlatformFontDescriptor.SystemDesign? {
  switch fontFamilyFromCss(family) {
  case .none: return fallback
  case .some(.serif): return .serif
  case .some(.monospaced): return .monospaced
  case .some(.rounded): return .rounded
  default: return nil
  }
}

/// A run's `letter_spacing` (points, as the node's) as `.kern`, or nil when unset or zero.
private func runKern(_ dp: Float) -> CGFloat? {
  dp.isFinite && dp != 0 ? CGFloat(dp) : nil
}

private let fastTextRichSpanFlags: Int32 =
  PACKED_TEXT_SPAN_FLAG_ATTACHMENT | PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE
  | PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING | PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY

private let subSupSpanFlags: Int32 = PACKED_TEXT_SPAN_FLAG_SUB | PACKED_TEXT_SPAN_FLAG_SUP

private func spanLineStyle(_ flags: Int32) -> Int32 {
  (flags >> PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT) & PACKED_TEXT_SPAN_DECORATION_STYLE_MASK
}

private func isDrawnLineStyle(_ style: Int32) -> Bool { style > TEXT_DECORATION_STYLE_SOLID }

/// Axes FastText folds into face selection (`wght`, `ital`, `slnt`).
private func isFastTextFaceAxis(_ tag: String) -> Bool {
  tag == "wght" || tag == "ital" || tag == "slnt"
}

/// Whether a TEXT node renders through ``RichText``.
///
/// When `onFastText` is true, the node otherwise draws through ``FastText``, which handles run
/// actions, rounded backgrounds, line styles, `wght` / `ital` / `slnt` axes, `START` / `MIDDLE` /
/// `END_AT_WORD` truncation, custom `TruncationIndicator` and `TextAutoSize` itself, declining only
/// inline attachments, variable font axes beyond `wght` / `ital` / `slnt`, and per-run letter
/// spacing and font families (plus subscript / superscript and justified alignment, which
/// ``FastText`` declines).
func isRichText(node: UpbNode, vp: Int64, onFastText: Bool = false) -> Bool {
  let (_, typoHi) = node.packedTypography(vp: vp)
  let checkNodeStyle = (typoHi & TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) != 0
  let spans: [AetherPackedTextSpan] =
    (typoHi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0 ? node.packedTextSpans(vp: vp) : []

  var fastTextDeclines = false
  if onFastText && !spans.isEmpty {
    for span in spans where (span.styleFlags & subSupSpanFlags) != 0 {
      fastTextDeclines = true
      break
    }
  }
  if onFastText && !fastTextDeclines && checkNodeStyle {
    let taCode = (typoHi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK
    if taCode == 6 {
      fastTextDeclines = true
    }
  }
  let effectiveFastText = onFastText && !fastTextDeclines
  // `text-overflow: clip` on a clamped text cuts it without an ellipsis, which SwiftUI `Text` and
  // FastText cannot draw (both ellipsize); the rich path's TextKit container clips.
  if checkNodeStyle && textOverflowClips(node: node, vp: vp) { return true }
  if !spans.isEmpty {
    let activeRichFlags = effectiveFastText ? fastTextRichSpanFlags : richSpanFlags
    for span in spans {
      if (span.styleFlags & activeRichFlags) != 0 {
        return true
      }
      if !effectiveFastText && isDrawnLineStyle(spanLineStyle(span.styleFlags)) {
        return true
      }
    }
  }
  if effectiveFastText {
    let indRuns = node.truncationIndicatorStyledRunsCount(vp: vp)
    for i in 0..<indRuns {
      let attSize = aetherIndicatorRunAttachmentSize(
        node: node, vp: vp, run: i, viewportState: nil)
      if !node.truncationIndicatorStyledRunsAttachmentUrl(vp: vp, i).isEmpty
        || attSize.width > 0 || attSize.height > 0
        || runKern(node.truncationIndicatorStyledRunsLetterSpacing(vp: vp, i)) != nil
        || !node.truncationIndicatorStyledRunsFontFamily(vp: vp, i).isEmpty
      {
        return true
      }
      let axes = node.truncationIndicatorStyledRunsFontVariationsCount(vp: vp, i)
      for j in 0..<axes {
        if !isFastTextFaceAxis(
          node.truncationIndicatorStyledRunsFontVariationsTag(vp: vp, i, j))
        {
          return true
        }
      }
    }
    guard checkNodeStyle else { return false }
    if node.layoutStyleTextStyleTruncation(vp: vp) == TEXT_TRUNCATION_FADE
      || node.hasLayoutStyleTextStyleFadeWidthDp(vp: vp)
      || node.hasLayoutStyleTextStyleFadeWidthTokenKey(vp: vp)
      || node.hasLayoutStyleTextStyleFadeOffsetDp(vp: vp)
      || node.hasLayoutStyleTextStyleFadeOffsetTokenKey(vp: vp)
    {
      return true
    }
    let nodeAxes = node.layoutStyleTextStyleFontVariationsCount(vp: vp)
    for i in 0..<nodeAxes {
      if !isFastTextFaceAxis(node.layoutStyleTextStyleFontVariationsTag(vp: vp, i)) {
        return true
      }
    }
    return false
  }
  if !node.truncationIndicatorText(vp: vp).isEmpty { return true }
  guard checkNodeStyle else { return false }
  return node.layoutStyleTextStyleTruncation(vp: vp) >= TEXT_TRUNCATION_START
    || node.hasLayoutStyleTextStyleFadeWidthDp(vp: vp)
    || node.hasLayoutStyleTextStyleFadeWidthTokenKey(vp: vp)
    || node.hasLayoutStyleTextStyleFadeOffsetDp(vp: vp)
    || node.hasLayoutStyleTextStyleFadeOffsetTokenKey(vp: vp)
    || isDrawnLineStyle(node.layoutStyleTextStyleDecorationStyle(vp: vp))
    || node.layoutStyleTextStyleFontVariationsCount(vp: vp) > 0
    || aetherAutoSizeCandidates(node: node, vp: vp) != nil
}

/// Whether `node` cuts its clamped text without an ellipsis: `text-overflow: clip` (1) with
/// `max_lines` set and no `truncation`, which follows `text_overflow` when unspecified. Mirrors
/// the core's `text_overflow_clips`.
func textOverflowClips(node: UpbNode, vp: Int64) -> Bool {
  node.layoutStyleTextStyleTextOverflow(vp: vp) == 1
    && (node.maxLinesVal(vp: vp) ?? 0) > 0
    && node.layoutStyleTextStyleTruncation(vp: vp) == 0
}

/// Whether any packed span has run actions.
func packedSpansHaveActions(_ spans: [AetherPackedTextSpan]) -> Bool {
  spans.contains { ($0.styleFlags & PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0 }
}

/// Whether any styled run on the node's truncation indicator has actions.
func indicatorHasActions(node: UpbNode, vp: Int64) -> Bool {
  let n = node.truncationIndicatorStyledRunsCount(vp: vp)
  for i in 0..<n {
    if node.truncationIndicatorStyledRunsActionsCount(vp: vp, i) > 0 { return true }
  }
  return false
}

/// Builds a run-action dispatcher closure for `node` (shared by ``RichText`` and ``FastText``).
func makeRunActionDispatch(
  node: UpbNode,
  vp: Int64,
  context: SwiftUIComponentContext
) -> (UInt32, [String]) -> Bool {
  return { runRef, triggers in
    let actions = node.runActions(vp: vp, runRef: runRef)
    guard let action = triggers.lazy.compactMap({ t in actions.first { $0.trigger == t } }).first
    else { return false }
    let runTelemetry = Telemetry.shared.createEvent(
      elementId: node.id(vp: vp),
      actionType: triggers.contains("onLongPress") ? "LONG_PRESS" : "CLICK",
      metadata: node.telemetryMetadata(vp: vp),
      payload: node.loggingPayload(vp: vp)
    )
    handleProtoAction(
      action,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      actionKey: "\(node.id(vp: vp)):run\(runRef):\(action.trigger)",
      scheduler: context.scheduler,
      telemetry: runTelemetry
    )
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
    return true
  }
}

/// The auto-size candidates in points, largest first (the step semantics web and Android use).
func aetherAutoSizeCandidates(node: UpbNode, vp: Int64) -> [CGFloat]? {
  let n = node.layoutStyleTextStyleAutoSizeCandidatesCount(vp: vp)
  if n > 0 {
    let sizes = (0..<n).map { CGFloat(node.layoutStyleTextStyleAutoSizeCandidatesDp(vp: vp, $0)) }
      .filter { $0 > 0 }.sorted(by: >)
    return sizes.isEmpty ? nil : sizes
  }
  let minSize = CGFloat(node.layoutStyleTextStyleAutoSizeMinFontSizeDp(vp: vp))
  let maxSize = CGFloat(node.layoutStyleTextStyleAutoSizeMaxFontSizeDp(vp: vp))
  guard minSize > 0, maxSize > 0 else { return nil }
  let stepDp = CGFloat(node.layoutStyleTextStyleAutoSizeStepDp(vp: vp))
  let step = stepDp > 0 ? stepDp : 1
  let lo = min(minSize, maxSize)
  var out: [CGFloat] = []
  var s = max(minSize, maxSize)
  while s >= lo - 0.001 && out.count < 256 {
    out.append((s * 1000).rounded() / 1000)
    s -= step
  }
  if let last = out.last, last > lo, out.count < 256 { out.append(lo) }
  return out
}

private func fourCharCode(_ tag: String) -> Int? {
  let scalars = Array(tag.unicodeScalars)
  guard scalars.count == 4, scalars.allSatisfy({ $0.value >= 0x20 && $0.value < 0x7f }) else {
    return nil
  }
  return scalars.reduce(0) { ($0 << 8) | Int($1.value) }
}

/// [font] with variable axes (`wght` also sets the weight trait, `ital` / `slnt` italic).
private func fontWithAxes(_ font: PlatformFont, _ axes: [(String, Float)])
  -> PlatformFont
{
  var variations: [Int: Float] = [:]
  for (tag, value) in axes where value.isFinite {
    if let code = fourCharCode(tag) { variations[code] = value }
  }
  guard !variations.isEmpty else { return font }
  var descriptor = font.fontDescriptor.addingAttributes([
    PlatformFontDescriptor.AttributeName(rawValue: kCTFontVariationAttribute as String):
      variations
  ])
  if axes.contains(where: { ($0.0 == "ital" && $0.1 >= 1) || ($0.0 == "slnt" && $0.1 != 0) }) {
    #if canImport(UIKit)
      if let italic = descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.traitItalic)) {
        descriptor = italic
      }
    #elseif canImport(AppKit)
      descriptor = descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.italic))
    #endif
  }
  #if canImport(UIKit)
    return UIFont(descriptor: descriptor, size: font.pointSize)
  #elseif canImport(AppKit)
    return NSFont(descriptor: descriptor, size: font.pointSize) ?? font
  #endif
}

private func uiWeight(_ weight: Font.Weight?) -> PlatformFont.Weight {
  switch weight {
  case .some(.bold): return .bold
  case .some(.semibold): return .semibold
  case .some(.medium): return .medium
  case .some(.light): return .light
  case .some(.heavy): return .heavy
  case .some(.black): return .black
  case .some(.thin): return .thin
  case .some(.ultraLight): return .ultraLight
  default: return .regular
  }
}

private func cssWeight(_ w: Int32) -> PlatformFont.Weight {
  switch w {
  case 800...: return .heavy
  case 700..<800: return .bold
  case 600..<700: return .semibold
  case 500..<600: return .medium
  case ..<350: return .light
  default: return .regular
  }
}

private func makeFont(
  size: CGFloat, weight: PlatformFont.Weight,
  design: PlatformFontDescriptor.SystemDesign?, italic: Bool
) -> PlatformFont {
  let swiftUIDesign: Font.Design? =
    switch design {
    case .some(.serif): .serif
    case .some(.monospaced): .monospaced
    case .some(.rounded): .rounded
    default: .default
    }
  let cssW = cssFontWeight(weight)
  if let app = Fonts.shared.defaultFont(
    design: swiftUIDesign, size: size, weight: cssW, italic: italic)
  {
    return app
  }
  let fontWeight: Font.Weight =
    switch cssW {
    case 850...: .black
    case 750..<850: .heavy
    case 650..<750: .bold
    case 550..<650: .semibold
    case 450..<550: .medium
    case 250..<350: .light
    case 150..<250: .thin
    case ..<150: .ultraLight
    default: .regular
    }
  return aetherResolvedUIFont(
    size: size, weight: fontWeight, design: swiftUIDesign, italic: italic)
}

private func underlineStyle(_ style: Int32) -> NSUnderlineStyle {
  switch style {
  case TEXT_DECORATION_STYLE_DOTTED: return [.single, .patternDot]
  case TEXT_DECORATION_STYLE_DASHED: return [.single, .patternDash]
  case TEXT_DECORATION_STYLE_DOUBLE: return .double
  default: return .single
  }
}

private func argbColor(_ argb: UInt32) -> PlatformColor {
  PlatformColor(
    red: CGFloat((argb >> 16) & 0xFF) / 255, green: CGFloat((argb >> 8) & 0xFF) / 255,
    blue: CGFloat(argb & 0xFF) / 255, alpha: CGFloat((argb >> 24) & 0xFF) / 255)
}

/// What a rich text node renders: its attributed text, line limit, cut and auto-size spec.
final class RichTextModel: @unchecked Sendable {
  let text: NSAttributedString
  let indicator: NSAttributedString?
  let maxLines: Int
  /// `text-overflow: clip` on the clamped text (`textOverflowClips`): cut without an ellipsis.
  let clipsOverflow: Bool
  let truncation: Int32
  let fadeWidth: CGFloat?
  let fadeOffset: CGFloat?
  let sizes: [CGFloat]?
  let baseFontSize: CGFloat
  let targetLineHeight: CGFloat
  let naturalLineHeight: CGFloat
  let hasLargerFontSpan: Bool
  /// Attachment URLs by character offset (filled in as images load).
  let attachments: [(location: Int, url: String)]
  /// Every `text-shadow` layer when there are several (`draw` paints them; [text] then carries no
  /// `.shadow`). Empty for zero or one layer: a single layer rides on [text] as an `NSShadow`.
  let shadowLayers: [TypedBoxShadow]

  init(
    text: NSAttributedString, indicator: NSAttributedString?, maxLines: Int,
    clipsOverflow: Bool = false, truncation: Int32, fadeWidth: CGFloat?, fadeOffset: CGFloat?,
    sizes: [CGFloat]?, baseFontSize: CGFloat,
    targetLineHeight: CGFloat = 0, naturalLineHeight: CGFloat = 0,
    hasLargerFontSpan: Bool = false,
    attachments: [(location: Int, url: String)], shadowLayers: [TypedBoxShadow] = []
  ) {
    self.text = text
    self.indicator = indicator
    self.maxLines = maxLines
    self.clipsOverflow = clipsOverflow
    self.truncation = truncation
    self.fadeWidth = fadeWidth
    self.fadeOffset = fadeOffset
    self.sizes = sizes
    self.baseFontSize = baseFontSize
    self.targetLineHeight = targetLineHeight
    self.naturalLineHeight = naturalLineHeight
    self.hasLargerFontSpan = hasLargerFontSpan
    self.attachments = attachments
    self.shadowLayers = shadowLayers
  }

  /// Builds the model from the arena (same typography the SwiftUI text path resolves).
  @MainActor
  static func build(
    node: UpbNode, vp: Int64, viewportState: AetherHostState, layoutDirection: LayoutDirection,
    colorOverride: Color? = nil, interaction: InteractionText? = nil,
    stateStore: StateStore? = nil, flags: UInt64? = nil,
    isDark: Bool = upbColorSchemeIsDark(), stripSingleShadow: Bool = false
  ) -> RichTextModel {
    let resolvedFlags = flags ?? node.renderFlags(vp: vp)
    let resolvedInteraction = resolvedAetherInteractionText(
      interaction, for: node, vp: vp, viewportState: viewportState)
    let (_, typoHi) = node.packedTypography(vp: vp)
    let hasSpansOrCoalesced = (typoHi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0
    let rawTextVal = node.textValueStr(vp: vp) ?? ""
    let defaultTextVal =
      hasSpansOrCoalesced ? (node.coalescedText(vp: vp) ?? rawTextVal) : rawTextVal
    let boundVal: String? =
      if let stateStore, (resolvedFlags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 {
        renderedBindingValue(
          firstOf: ["value", "text"], of: node, stateStore: stateStore, coreValueFallback: true)
      } else {
        nil
      }
    let usesBoundOverride = boundVal != nil && boundVal != defaultTextVal
    let raw = boundVal ?? defaultTextVal
    let transform = resolvedInteraction?.textTransformCode ?? node.textTransformCode(vp: vp)
    let text: String = {
      switch transform {
      case 1: return raw.uppercased()
      case 2: return raw.lowercased()
      case 3: return capitalizeWords(raw)
      default: return raw
      }
    }()
    // An unset (or unresolved `em`) size is 14pt, the body size FastText and Android use.
    let size =
      (resolvedInteraction?.fontSize
      ?? node.resolvedFontSizeVal(vp: vp, viewportState: viewportState))?.resolved(fontSize: 14.0)
      ?? 14.0
    let effectiveFontDesign: Font.Design? = {
      if let ff = resolvedInteraction?.fontFamilyCss, let d = fontFamilyFromCss(ff) {
        return d
      }
      return node.resolvedFontDesign(vp: vp)
    }()
    let design: PlatformFontDescriptor.SystemDesign? = {
      switch effectiveFontDesign {
      case .some(.serif): return .serif
      case .some(.monospaced): return .monospaced
      case .some(.rounded): return .rounded
      default: return nil
      }
    }()
    let italic: Bool = {
      if let fs = resolvedInteraction?.fontStyleCode {
        return fs == 2
      }
      return node.resolvedIsItalic(vp: vp) == true
    }()
    let weight: PlatformFont.Weight = {
      if let fw = resolvedInteraction?.fontWeightCss {
        return cssWeight(fw)
      }
      return uiWeight(node.resolvedFontWeight(vp: vp))
    }()
    // A named family the host's font resolver (or an installed font) has, for the node and for
    // every run that names none of its own.
    let nodeFamilyCss =
      resolvedInteraction?.fontFamilyCss ?? node.layoutStyleTextStyleFontFamily(vp: vp)
    var baseFont =
      namedUIFontFromCss(nodeFamilyCss, size: size, weight: weight, italic: italic)
      ?? makeFont(size: size, weight: weight, design: design, italic: italic)
    let nodeAxes = (0..<node.layoutStyleTextStyleFontVariationsCount(vp: vp)).map {
      (
        node.layoutStyleTextStyleFontVariationsTag(vp: vp, $0),
        node.layoutStyleTextStyleFontVariationsValue(vp: vp, $0)
      )
    }
    if !nodeAxes.isEmpty { baseFont = fontWithAxes(baseFont, nodeAxes) }
    // A hovered / pressed color that reaches the node replaces its own (runs keep theirs).
    let defaultLabelColor: PlatformColor = {
      #if canImport(UIKit)
        return UIColor.label.resolvedColor(
          with: UITraitCollection(userInterfaceStyle: isDark ? .dark : .light))
      #elseif canImport(AppKit)
        return isDark ? NSColor.white : NSColor.black
      #endif
    }()
    let color =
      (resolvedInteraction?.color ?? colorOverride
      ?? node.textColorVal(vp: vp, viewportState: viewportState)).map {
        PlatformColor($0)
      } ?? defaultLabelColor
    let paragraph = NSMutableParagraphStyle()
    let effectiveAlign = resolvedInteraction?.textAlign ?? node.textAlignVal(vp: vp)
    switch resolveSwiftUITextAlignment(effectiveAlign, layoutDirection: layoutDirection) {
    case .center: paragraph.alignment = .center
    case .trailing: paragraph.alignment = layoutDirection == .rightToLeft ? .left : .right
    default: paragraph.alignment = layoutDirection == .rightToLeft ? .right : .left
    }
    let lineBox =
      (resolvedInteraction?.lineHeight
      ?? node.lineHeightVal(vp: vp, viewportState: viewportState))?.resolved(fontSize: size)
      ?? size * 1.4
    let targetLineHeight = ceil(lineBox)
    paragraph.lineBreakStrategy = []
    paragraph.lineSpacing = max(targetLineHeight - baseFont.aetherLineHeight, 0)
    var base: [NSAttributedString.Key: Any] = [
      .font: baseFont, .foregroundColor: color, .paragraphStyle: paragraph,
    ]
    if let tracking = resolvedInteraction?.letterSpacing
      ?? node.letterSpacingVal(vp: vp, viewportState: viewportState)
    {
      base[.kern] = tracking.resolved(fontSize: size)
    }
    let decoration =
      resolvedInteraction?.textDecorationCode ?? node.resolvedTextDecorationCode(vp: vp)
    let nodeLine =
      resolvedInteraction?.decorationStyleCode ?? node.layoutStyleTextStyleDecorationStyle(vp: vp)
    if decoration == 1 {
      base[.underlineStyle] = underlineStyle(nodeLine).rawValue
      if nodeLine == TEXT_DECORATION_STYLE_WAVY { base[.aetherWavy] = true }
    } else if decoration == 2 {
      base[.strikethroughStyle] = underlineStyle(nodeLine).rawValue
    }
    let textShadows =
      resolvedInteraction?.textShadows
      ?? node.textShadowsList(vp: vp, viewportState: viewportState)
    if !stripSingleShadow, textShadows.count == 1, let shadow = textShadows.first {
      let nsShadow = NSShadow()
      nsShadow.shadowColor = PlatformColor(shadow.color)
      nsShadow.shadowOffset = CGSize(width: shadow.offsetX, height: shadow.offsetY)
      nsShadow.shadowBlurRadius = shadow.coreGraphicsShadowBlur
      base[.shadow] = nsShadow
    }
    let attributed = NSMutableAttributedString(string: text, attributes: base)
    var attachments: [(location: Int, url: String)] = []
    let nsText = text as NSString
    let length = nsText.length
    let rawUtf16 = raw.utf16
    let needsRemap = transform != 0 && !raw.isEmpty
    let spans =
      hasSpansOrCoalesced && !usesBoundOverride
      ? node.packedTextSpans(vp: vp) : []
    var hasLargerFontSpan = false
    for span in spans {
      let rawStart =
        needsRemap
        ? remapTransformedUtf16Offset(
          rawText: raw,
          rawUtf16: rawUtf16,
          rawOffset: span.startUtf16,
          textTransformCode: transform,
          transformedTotalUtf16: length
        )
        : min(max(span.startUtf16, 0), length)
      let rawEnd =
        needsRemap
        ? remapTransformedUtf16Offset(
          rawText: raw,
          rawUtf16: rawUtf16,
          rawOffset: span.endUtf16,
          textTransformCode: transform,
          transformedTotalUtf16: length
        )
        : span.endUtf16
      var start = min(max(rawStart, 0), length)
      var end = min(max(rawEnd, start), length)
      if start > 0 && start < length && (0xDC00...0xDFFF).contains(nsText.character(at: start)) {
        start -= 1
      }
      if end > start && end < length && (0xDC00...0xDFFF).contains(nsText.character(at: end)) {
        end += 1
      }
      guard start < end else { continue }
      let range = NSRange(location: start, length: end - start)
      let flags = span.styleFlags
      let ownRun = span.runRef != PACKED_TEXT_SPAN_RUN_REF_NONE
      let runRef = Int32(bitPattern: span.runRef)
      var runWeight = span.fontWeight > 0 ? cssWeight(span.fontWeight) : weight
      if (flags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 { runWeight = .bold }
      let mono =
        (flags & (PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_CODE_PILL)) != 0
      let runFamilyCss: String? =
        ownRun && (flags & PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY) != 0
        ? node.styledRunsFontFamily(vp: vp, runRef) : nil
      let family = runFamilyCss.map { runDesign($0, fallback: design) } ?? design
      let runFontSize: CGFloat = {
        if span.fontSizeValue > 0 {
          return CGFloat(span.fontSizeValue)
        } else if (flags & (PACKED_TEXT_SPAN_FLAG_SUB | PACKED_TEXT_SPAN_FLAG_SUP)) != 0 {
          return size * 0.8
        } else if (flags & PACKED_TEXT_SPAN_FLAG_SMALL) != 0 {
          return size * 0.85
        } else if (flags & PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0 {
          return size * 0.88
        } else {
          return size
        }
      }()
      if runFontSize > size + 0.05 {
        hasLargerFontSpan = true
      }
      let runItalic = italic || (flags & PACKED_TEXT_SPAN_FLAG_ITALIC) != 0
      var runFont =
        (mono
          ? nil
          : namedUIFontFromCss(
            runFamilyCss ?? nodeFamilyCss, size: runFontSize, weight: runWeight,
            italic: runItalic))
        ?? makeFont(
          size: runFontSize, weight: runWeight, design: mono ? .monospaced : family,
          italic: runItalic)
      if ownRun && (flags & PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING) != 0,
        let kern = runKern(node.styledRunsLetterSpacing(vp: vp, runRef))
      {
        attributed.addAttribute(.kern, value: kern, range: range)
      }
      if ownRun && (flags & PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS) != 0 {
        let axes = (0..<node.styledRunsFontVariationsCount(vp: vp, runRef)).map {
          (
            node.styledRunsFontVariationsTag(vp: vp, runRef, $0),
            node.styledRunsFontVariationsValue(vp: vp, runRef, $0)
          )
        }
        runFont = fontWithAxes(runFont, axes)
      }
      attributed.addAttribute(.font, value: runFont, range: range)
      if (flags & PACKED_TEXT_SPAN_FLAG_SUP) != 0 {
        attributed.addAttribute(.baselineOffset, value: size * 0.25, range: range)
      } else if (flags & PACKED_TEXT_SPAN_FLAG_SUB) != 0 {
        attributed.addAttribute(.baselineOffset, value: -size * 0.2, range: range)
      }
      let link = (flags & PACKED_TEXT_SPAN_FLAG_LINK) != 0
      // A link with no color of its own inherits the text's (web's reset `a { color: inherit }`).
      if span.fgArgb != 0 {
        attributed.addAttribute(.foregroundColor, value: argbColor(span.fgArgb), range: range)
      }
      if span.bgArgb != 0 {
        attributed.addAttribute(.backgroundColor, value: argbColor(span.bgArgb), range: range)
      } else if (flags & PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0 {
        attributed.addAttribute(
          .backgroundColor, value: argbColor(0x1A64_748B), range: range)
      }
      if ownRun && (flags & PACKED_TEXT_SPAN_FLAG_ROUNDED_BG) != 0 {
        attributed.addAttribute(
          .aetherBackgroundRadius, value: CGFloat(node.styledRunsBackgroundRadius(vp: vp, runRef)),
          range: range)
      }
      let line = spanLineStyle(flags)
      if (flags & PACKED_TEXT_SPAN_FLAG_UNDERLINE) != 0 || link {
        attributed.addAttribute(.underlineStyle, value: underlineStyle(line).rawValue, range: range)
        if line == TEXT_DECORATION_STYLE_WAVY {
          attributed.addAttribute(.aetherWavy, value: true, range: range)
        }
      }
      if (flags & PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0 {
        attributed.addAttribute(
          .strikethroughStyle, value: underlineStyle(line).rawValue, range: range)
      }
      if ownRun && (flags & PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0 {
        attributed.addAttribute(.aetherRunRef, value: NSNumber(value: span.runRef), range: range)
      }
      if ownRun && (flags & PACKED_TEXT_SPAN_FLAG_ATTACHMENT) != 0 {
        let attachment = NSTextAttachment()
        let attSize = aetherStyledRunAttachmentSize(
          node: node, vp: vp, run: runRef, viewportState: viewportState)
        let w = attSize.width
        let h = attSize.height
        let y: CGFloat = {
          switch node.styledRunsAttachmentAlign(vp: vp, runRef) {
          case INLINE_ATTACHMENT_ALIGN_BASELINE: return 0
          case INLINE_ATTACHMENT_ALIGN_CENTER: return (runFont.xHeight - h) / 2
          case INLINE_ATTACHMENT_ALIGN_BOTTOM: return runFont.descender
          default: return runFont.descender
          }
        }()
        attachment.bounds = CGRect(x: 0, y: y, width: w, height: h)
        #if canImport(UIKit)
          attachment.accessibilityLabel = node.styledRunsAttachmentAlt(vp: vp, runRef)
        #endif
        attachment.image = PlatformImage()
        let attUrl = node.styledRunsAttachmentUrl(vp: vp, runRef)
        let attRange = NSRange(location: start, length: 1)
        attributed.addAttribute(.attachment, value: attachment, range: attRange)
        if !attUrl.isEmpty {
          attributed.addAttribute(.aetherAttachmentUrl, value: attUrl, range: attRange)
        }
        attachments.append((start, attUrl))
      }
    }
    if targetLineHeight > 0 && targetLineHeight < baseFont.aetherLineHeight && !hasLargerFontSpan
      && length > 0
    {
      let tightParagraph = (paragraph.mutableCopy() as? NSMutableParagraphStyle) ?? paragraph
      tightParagraph.minimumLineHeight = targetLineHeight
      tightParagraph.maximumLineHeight = targetLineHeight
      tightParagraph.lineSpacing = 0
      attributed.addAttribute(
        .paragraphStyle, value: tightParagraph, range: NSRange(location: 0, length: length))
    }
    let indicator = buildIndicator(
      node: node, vp: vp, base: base, size: size, design: design, nodeFamilyCss: nodeFamilyCss,
      viewportState: viewportState, attachments: &attachments)
    return RichTextModel(
      text: attributed,
      indicator: indicator,
      maxLines: node.maxLinesVal(vp: vp) ?? 0,
      clipsOverflow: textOverflowClips(node: node, vp: vp),
      truncation: node.layoutStyleTextStyleTruncation(vp: vp),
      fadeWidth: node.fadeWidthVal(vp: vp, viewportState: viewportState),
      fadeOffset: node.fadeOffsetVal(vp: vp, viewportState: viewportState),
      sizes: aetherAutoSizeCandidates(node: node, vp: vp),
      baseFontSize: size,
      targetLineHeight: ceil(lineBox),
      naturalLineHeight: baseFont.aetherLineHeight,
      hasLargerFontSpan: hasLargerFontSpan,
      attachments: attachments,
      shadowLayers: textShadows.count > 1 ? textShadows : [])
  }

  private static func buildIndicator(
    node: UpbNode, vp: Int64, base: [NSAttributedString.Key: Any], size: CGFloat,
    design: PlatformFontDescriptor.SystemDesign?, nodeFamilyCss: String,
    viewportState: AetherHostState?,
    attachments: inout [(location: Int, url: String)]
  ) -> NSAttributedString? {
    let text = node.truncationIndicatorText(vp: vp)
    guard !text.isEmpty else { return nil }
    let out = NSMutableAttributedString(string: text, attributes: base)
    let length = (text as NSString).length
    // The core's packed indicator spans (as FastText draws them): each run's linked `style`,
    // `semantic_tag` (bold / italic / code / mark / small / sub / sup) and `link_url`, with the
    // run's own fields already folded in. A run's own field still wins where it is set.
    var packedByRun: [Int: AetherPackedTextSpan] = [:]
    for span in node.indicatorPackedTextSpans(vp: vp) {
      packedByRun[Int(span.runRef & ~PACKED_TEXT_SPAN_RUN_REF_INDICATOR)] = span
    }
    for i in 0..<node.truncationIndicatorStyledRunsCount(vp: vp) {
      let start = Int(
        min(max(node.truncationIndicatorStyledRunsStartIndex(vp: vp, i), 0), Int32(length)))
      let runLength = Int(node.truncationIndicatorStyledRunsLength(vp: vp, i))
      let end = min(runLength > 0 ? start + runLength : length, length)
      guard start < end else { continue }
      let range = NSRange(location: start, length: end - start)
      let packed = packedByRun[Int(i)]
      let packedFlags = packed?.styleFlags ?? 0
      let fontSize = node.truncationIndicatorStyledRunsFontSize(vp: vp, i)
      let weight = node.truncationIndicatorStyledRunsWeight(vp: vp, i)
      let mono =
        node.truncationIndicatorStyledRunsMonospace(vp: vp, i)
        || (packedFlags & (PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_CODE_PILL)) != 0
      let runFamilyCss = node.truncationIndicatorStyledRunsFontFamily(vp: vp, i)
      let packedSize = CGFloat(packed?.fontSizeValue ?? 0)
      let codePill = (packedFlags & PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0
      let runSize =
        fontSize > 0
        ? CGFloat(fontSize) : packedSize > 0 ? packedSize : codePill ? size * 0.88 : size
      let packedWeight = packed?.fontWeight ?? 0
      let runWeight: PlatformFont.Weight =
        weight > 0
        ? cssWeight(weight)
        : packedWeight > 0
          ? cssWeight(packedWeight)
          : (packedFlags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 ? .bold : .regular
      let runItalic =
        node.truncationIndicatorStyledRunsItalic(vp: vp, i)
        || (packedFlags & PACKED_TEXT_SPAN_FLAG_ITALIC) != 0
      var runFont =
        (mono
          ? nil
          : namedUIFontFromCss(
            runFamilyCss.isEmpty ? nodeFamilyCss : runFamilyCss, size: runSize,
            weight: runWeight, italic: runItalic))
        ?? makeFont(
          size: runSize, weight: runWeight,
          design: mono ? .monospaced : runDesign(runFamilyCss, fallback: design),
          italic: runItalic)
      if let kern = runKern(node.truncationIndicatorStyledRunsLetterSpacing(vp: vp, i)) {
        out.addAttribute(.kern, value: kern, range: range)
      }
      let axisCount = node.truncationIndicatorStyledRunsFontVariationsCount(vp: vp, i)
      if axisCount > 0 {
        runFont = fontWithAxes(
          runFont,
          (0..<axisCount).map {
            (
              node.truncationIndicatorStyledRunsFontVariationsTag(vp: vp, i, $0),
              node.truncationIndicatorStyledRunsFontVariationsValue(vp: vp, i, $0)
            )
          })
      }
      out.addAttribute(.font, value: runFont, range: range)
      let color = node.truncationIndicatorStyledRunsFontColor(vp: vp, i)
      if color != 0 && color != -1 {
        out.addAttribute(
          .foregroundColor, value: argbColor(UInt32(truncatingIfNeeded: color)), range: range)
      } else if let fg = packed?.fgArgb, fg != 0 {
        out.addAttribute(.foregroundColor, value: argbColor(fg), range: range)
      }
      let bg = node.truncationIndicatorStyledRunsBackgroundColor(vp: vp, i)
      let packedBg: UInt32 =
        packed.map { $0.bgArgb != 0 ? $0.bgArgb : codePill ? 0x1A64_748B : 0 } ?? 0
      if (bg != 0 && bg != -1) || packedBg != 0 {
        out.addAttribute(
          .backgroundColor,
          value: argbColor(bg != 0 && bg != -1 ? UInt32(truncatingIfNeeded: bg) : packedBg),
          range: range)
        let radius = node.truncationIndicatorStyledRunsBackgroundRadius(vp: vp, i)
        if radius > 0 {
          out.addAttribute(.aetherBackgroundRadius, value: CGFloat(radius), range: range)
        }
      }
      let line = Int32(node.truncationIndicatorStyledRunsDecorationStyle(vp: vp, i))
      if !node.truncationIndicatorStyledRunsUnderline(vp: vp, i).isEmpty
        || (packedFlags & (PACKED_TEXT_SPAN_FLAG_UNDERLINE | PACKED_TEXT_SPAN_FLAG_LINK)) != 0
      {
        out.addAttribute(.underlineStyle, value: underlineStyle(line).rawValue, range: range)
        if line == TEXT_DECORATION_STYLE_WAVY {
          out.addAttribute(.aetherWavy, value: true, range: range)
        }
      }
      if node.truncationIndicatorStyledRunsStrikethrough(vp: vp, i)
        || (packedFlags & PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0
      {
        out.addAttribute(.strikethroughStyle, value: underlineStyle(line).rawValue, range: range)
      }
      if node.truncationIndicatorStyledRunsActionsCount(vp: vp, i) > 0 {
        out.addAttribute(
          .aetherRunRef, value: NSNumber(value: PACKED_TEXT_SPAN_RUN_REF_INDICATOR | UInt32(i)),
          range: range)
      }
      let attUrl = node.truncationIndicatorStyledRunsAttachmentUrl(vp: vp, i)
      let attSize = aetherIndicatorRunAttachmentSize(
        node: node, vp: vp, run: i, viewportState: viewportState)
      let attW = attSize.width
      let attH = attSize.height
      if !attUrl.isEmpty || attW > 0 || attH > 0 {
        let attachment = NSTextAttachment()
        let y: CGFloat = {
          switch node.truncationIndicatorStyledRunsAttachmentAlign(vp: vp, i) {
          case INLINE_ATTACHMENT_ALIGN_BASELINE: return 0
          case INLINE_ATTACHMENT_ALIGN_CENTER: return (runFont.xHeight - attH) / 2
          case INLINE_ATTACHMENT_ALIGN_BOTTOM: return runFont.descender
          default: return runFont.descender
          }
        }()
        attachment.bounds = CGRect(x: 0, y: y, width: attW, height: attH)
        #if canImport(UIKit)
          attachment.accessibilityLabel = node.truncationIndicatorStyledRunsAttachmentAlt(vp: vp, i)
        #endif
        attachment.image = PlatformImage()
        let attRange = NSRange(location: start, length: 1)
        out.addAttribute(.attachment, value: attachment, range: attRange)
        if !attUrl.isEmpty {
          out.addAttribute(.aetherAttachmentUrl, value: attUrl, range: attRange)
        }
        attachments.append((start, attUrl))
      }
    }
    return out
  }
}

/// TextKit 1 layout manager drawing rounded run backgrounds and wavy underlines.
final class RichLayoutManager: NSLayoutManager {
  override func fillBackgroundRectArray(
    _ rectArray: UnsafePointer<CGRect>, count rectCount: Int, forCharacterRange charRange: NSRange,
    color: PlatformColor
  ) {
    let radius =
      (textStorage?.attribute(.aetherBackgroundRadius, at: charRange.location, effectiveRange: nil)
        as? CGFloat) ?? 0
    guard radius > 0 else {
      super.fillBackgroundRectArray(
        rectArray, count: rectCount, forCharacterRange: charRange, color: color)
      return
    }
    guard let ctx = Self.currentCGContext() else { return }
    ctx.saveGState()
    ctx.setFillColor(color.cgColor)
    for i in 0..<rectCount {
      let r = rectArray[i]
      let cr = min(radius, min(r.width, r.height) / 2)
      let path = CGPath(roundedRect: r, cornerWidth: cr, cornerHeight: cr, transform: nil)
      ctx.addPath(path)
      ctx.fillPath()
    }
    ctx.restoreGState()
  }

  override func drawUnderline(
    forGlyphRange glyphRange: NSRange, underlineType: NSUnderlineStyle, baselineOffset: CGFloat,
    lineFragmentRect lineRect: CGRect, lineFragmentGlyphRange lineGlyphRange: NSRange,
    containerOrigin: CGPoint
  ) {
    let charIndex = characterIndexForGlyph(at: glyphRange.location)
    guard let storage = textStorage, charIndex < storage.length,
      storage.attribute(.aetherWavy, at: charIndex, effectiveRange: nil) != nil,
      let container = textContainer(forGlyphAt: glyphRange.location, effectiveRange: nil)
    else {
      super.drawUnderline(
        forGlyphRange: glyphRange, underlineType: underlineType, baselineOffset: baselineOffset,
        lineFragmentRect: lineRect, lineFragmentGlyphRange: lineGlyphRange,
        containerOrigin: containerOrigin)
      return
    }
    guard let ctx = Self.currentCGContext() else { return }
    let rect = boundingRect(forGlyphRange: glyphRange, in: container)
    let font = storage.attribute(.font, at: charIndex, effectiveRange: nil) as? PlatformFont
    let thickness = max(1, (font?.pointSize ?? 17) / 18)
    let y = lineRect.minY + baselineOffset + containerOrigin.y + thickness * 2
    let color =
      (storage.attribute(.underlineColor, at: charIndex, effectiveRange: nil)
        as? PlatformColor)
      ?? (storage.attribute(.foregroundColor, at: charIndex, effectiveRange: nil)
        as? PlatformColor)
      ?? .aetherLabel
    let left = rect.minX + containerOrigin.x
    let right = rect.maxX + containerOrigin.x
    let amp = thickness * 1.5
    let half = thickness * 3
    let path = CGMutablePath()
    path.move(to: CGPoint(x: left, y: y))
    var x = left
    var up = true
    while x < right {
      let nx = min(x + half, right)
      path.addQuadCurve(
        to: CGPoint(x: nx, y: y), control: CGPoint(x: (x + nx) / 2, y: up ? y - amp : y + amp))
      x = nx
      up.toggle()
    }
    ctx.saveGState()
    ctx.setStrokeColor(color.cgColor)
    ctx.setLineWidth(thickness)
    ctx.addPath(path)
    ctx.strokePath()
    ctx.restoreGState()
  }

  private static func currentCGContext() -> CGContext? {
    #if canImport(UIKit)
      return UIGraphicsGetCurrentContext()
    #elseif canImport(AppKit)
      return NSGraphicsContext.current?.cgContext
    #endif
  }
}

#if canImport(UIKit)
  /// Draws a rich text model with TextKit, fits it to its width and hit-tests its runs.
  final class RichTextUIView: UIView {
    let storage = NSTextStorage()
    let layoutManager = RichLayoutManager()
    let container = NSTextContainer(size: .zero)
    var model: RichTextModel?
    /// Dispatches a run's action for the first trigger it has; returns whether one ran.
    var dispatch: ((UInt32, [String]) -> Bool)?
    private var fittedWidth: CGFloat = -1
    private var drawOffsetY: CGFloat = 0
    private var images: [String: UIImage] = [:]
    /// The app this view belongs to (`ImageCache.source(for:scope:)`).
    private let imageScope = NativeAssetSessions.activeScope

    override init(frame: CGRect) {
      super.init(frame: frame)
      container.lineFragmentPadding = 0
      layoutManager.addTextContainer(container)
      storage.addLayoutManager(layoutManager)
      isOpaque = false
      backgroundColor = .clear
      contentMode = .redraw
      isAccessibilityElement = true
      accessibilityTraits = .staticText
      // `gestureRecognizerShouldBegin` lets these begin only over a run with actions, so any other
      // touch reaches the node's own SwiftUI gestures.
      addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(onTap(_:))))
      addGestureRecognizer(
        UILongPressGestureRecognizer(target: self, action: #selector(onLongPress(_:))))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func setModel(_ model: RichTextModel) {
      self.model = model
      fittedWidth = -1
      loadAttachments()
      setNeedsLayout()
      setNeedsDisplay()
    }

    /// The model's text as [width] lays it out: auto-sized, then cut.
    @discardableResult
    func fit(width: CGFloat, height: CGFloat = .greatestFiniteMagnitude) -> CGSize {
      guard let model = model else { return .zero }
      let lines = model.maxLines
      container.size = CGSize(width: width, height: .greatestFiniteMagnitude)
      func lineCount(_ text: NSAttributedString) -> Int {
        storage.setAttributedString(text)
        container.maximumNumberOfLines = 0
        container.lineBreakMode = .byWordWrapping
        layoutManager.ensureLayout(for: container)
        var count = 0
        layoutManager.enumerateLineFragments(
          forGlyphRange: layoutManager.glyphRange(for: container)
        ) { _, _, _, _, _ in count += 1 }
        return count
      }
      func fits(_ text: NSAttributedString) -> Bool {
        if lines > 0 { return lineCount(text) <= lines }
        _ = lineCount(text)
        return layoutManager.usedRect(for: container).height <= height + 0.5
      }
      var current = withImages(model.text)
      if let sizes = model.sizes, !sizes.isEmpty {
        func scaled(_ i: Int) -> NSAttributedString {
          let ratio = sizes[i] / model.baseFontSize
          let out = NSMutableAttributedString(attributedString: withImages(model.text))
          out.enumerateAttribute(.font, in: NSRange(location: 0, length: out.length)) { v, r, _ in
            if let f = v as? UIFont {
              out.addAttribute(.font, value: f.withSize(f.pointSize * ratio), range: r)
            }
          }
          return out
        }
        var lo = 0
        var hi = sizes.count - 1
        if fits(scaled(hi)) {
          while lo < hi {
            let mid = (lo + hi) / 2
            if fits(scaled(mid)) { hi = mid } else { lo = mid + 1 }
          }
        } else {
          lo = hi
        }
        current = scaled(lo)
      }
      let single = lines == 1
      let isFade =
        model.truncation == TEXT_TRUNCATION_FADE || model.fadeWidth != nil
        || model.fadeOffset != nil
      let nativeMode: NSLineBreakMode? = {
        guard model.indicator == nil, lines > 0 else { return nil }
        if isFade { return .byClipping }
        if model.clipsOverflow { return .byClipping }
        switch model.truncation {
        case TEXT_TRUNCATION_START where single: return .byTruncatingHead
        case TEXT_TRUNCATION_MIDDLE where single: return .byTruncatingMiddle
        case TEXT_TRUNCATION_END_AT_WORD: return nil
        default: return .byTruncatingTail
        }
      }()
      if lines > 0, nativeMode == nil, !fits(current) {
        current = cut(current, lines: lines, fits: fits)
      }
      storage.setAttributedString(current)
      container.maximumNumberOfLines = lines
      container.lineBreakMode = nativeMode ?? (isFade ? .byClipping : .byWordWrapping)
      layoutManager.ensureLayout(for: container)
      let used = layoutManager.usedRect(for: container)
      var fragments = 0
      layoutManager.enumerateLineFragments(
        forGlyphRange: layoutManager.glyphRange(for: container)
      ) { _, _, _, _, _ in fragments += 1 }
      let hardLines = max(current.string.components(separatedBy: "\n").count, 1)
      let wrapped = width < 99_999 && fragments > hardLines
      let finalW = wrapped ? width : ceil(used.width)
      let rawH = used.height
      let targetLh = model.targetLineHeight
      let resolvedH: CGFloat = {
        guard rawH > 0, targetLh > 0 else { return ceil(rawH) }
        let lineBoxTotal = CGFloat(max(fragments, 1)) * targetLh
        return max(lineBoxTotal, ceil(rawH))
      }()
      let extraH = max(0, resolvedH - rawH)
      drawOffsetY = extraH - floor(extraH * 0.5)
      fittedWidth = width
      updateFadeMask(width: width, height: max(resolvedH, bounds.height))
      accessibilityLabel = storage.string
      updateAccessibilityActions()
      return CGSize(width: finalW, height: resolvedH)
    }

    private func updateFadeMask(width: CGFloat, height: CGFloat) {
      guard let model = model,
        model.truncation == TEXT_TRUNCATION_FADE || model.fadeWidth != nil
          || model.fadeOffset != nil,
        width > 0, height > 0
      else {
        layer.mask = nil
        return
      }
      let fadeW = max(model.fadeWidth ?? 24.0, 1.0)
      let fadeOff = max(model.fadeOffset ?? 0.0, 0.0)
      let endFrac = min(max((width - fadeOff) / width, 0.0), 1.0)
      let startFrac = min(max((width - fadeOff - fadeW) / width, 0.0), endFrac)
      let maskLayer = (layer.mask as? CAGradientLayer) ?? CAGradientLayer()
      maskLayer.frame = CGRect(x: 0, y: 0, width: width, height: height)
      maskLayer.colors = [UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
      maskLayer.locations = [
        0.0, NSNumber(value: Double(startFrac)), NSNumber(value: Double(endFrac)),
      ]
      maskLayer.startPoint = CGPoint(x: 0.0, y: 0.5)
      maskLayer.endPoint = CGPoint(x: 1.0, y: 0.5)
      layer.mask = maskLayer
    }

    /// The longest cut of [text] (at the end, start, middle or a word) that fits with the
    /// indicator.
    private func cut(
      _ text: NSAttributedString, lines: Int, fits: (NSAttributedString) -> Bool
    ) -> NSAttributedString {
      guard let model = model else { return text }
      let indicator =
        model.indicator.map { withImages($0) }
        ?? NSAttributedString(
          string: "\u{2026}",
          attributes: text.length > 0
            ? text.attributes(at: max(text.length - 1, 0), effectiveRange: nil) : [:])
      let total = text.length
      let ns = text.string as NSString
      let mode: Int32 = {
        switch model.truncation {
        case TEXT_TRUNCATION_START where lines == 1: return TEXT_TRUNCATION_START
        case TEXT_TRUNCATION_MIDDLE where lines == 1: return TEXT_TRUNCATION_MIDDLE
        case TEXT_TRUNCATION_END_AT_WORD: return TEXT_TRUNCATION_END_AT_WORD
        default: return TEXT_TRUNCATION_END
        }
      }()
      func isLow(_ i: Int) -> Bool {
        i > 0 && i < total && (0xDC00...0xDFFF).contains(ns.character(at: i))
      }
      /// `text[start..<end]` without split surrogate pairs and without the whitespace next to
      /// the indicator.
      func sub(_ start: Int, _ end: Int, trimEnd: Bool) -> NSAttributedString {
        var s = min(max(start, 0), total)
        var e = min(max(end, s), total)
        if isLow(s) { s += 1 }
        if isLow(e) { e -= 1 }
        guard e > s else { return NSAttributedString() }
        let piece = text.attributedSubstring(from: NSRange(location: s, length: e - s))
        let str = piece.string as NSString
        let ws = CharacterSet.whitespacesAndNewlines
        var a = 0
        var b = str.length
        if trimEnd {
          while b > 0, let u = Unicode.Scalar(str.character(at: b - 1)), ws.contains(u) { b -= 1 }
        } else {
          while a < b, let u = Unicode.Scalar(str.character(at: a)), ws.contains(u) { a += 1 }
        }
        return piece.attributedSubstring(from: NSRange(location: a, length: b - a))
      }
      func candidate(_ n: Int) -> NSAttributedString {
        let out = NSMutableAttributedString()
        switch mode {
        case TEXT_TRUNCATION_START:
          out.append(indicator)
          out.append(sub(total - n, total, trimEnd: false))
        case TEXT_TRUNCATION_MIDDLE:
          let head = (n + 1) / 2
          out.append(sub(0, head, trimEnd: true))
          out.append(indicator)
          out.append(sub(total - (n - head), total, trimEnd: false))
        default:
          out.append(sub(0, n, trimEnd: true))
          out.append(indicator)
        }
        return out
      }
      var lo = 0
      var hi = total
      while lo < hi {
        let mid = (lo + hi + 1) / 2
        if fits(candidate(mid)) { lo = mid } else { hi = mid - 1 }
      }
      var keep = lo
      if mode == TEXT_TRUNCATION_END_AT_WORD, keep < total {
        let head = ns.substring(to: min(keep + 1, total)) as NSString
        let brk = head.rangeOfCharacter(from: .whitespacesAndNewlines, options: .backwards)
        if brk.location != NSNotFound, brk.location > 0 { keep = brk.location }
      }
      return candidate(keep)
    }

    private func withImages(_ text: NSAttributedString) -> NSAttributedString {
      guard let model = model, !model.attachments.isEmpty, !images.isEmpty, text.length > 0 else {
        return text
      }
      let out = NSMutableAttributedString(attributedString: text)
      let fullRange = NSRange(location: 0, length: out.length)
      out.enumerateAttribute(.attachment, in: fullRange, options: []) { value, range, _ in
        guard let old = value as? NSTextAttachment,
          let url = out.attribute(.aetherAttachmentUrl, at: range.location, effectiveRange: nil)
            as? String,
          let image = images[url]
        else { return }
        let attachment = NSTextAttachment()
        attachment.bounds = old.bounds
        attachment.accessibilityLabel = old.accessibilityLabel
        attachment.image = image
        out.addAttribute(.attachment, value: attachment, range: range)
      }
      return out
    }

    private func loadAttachments() {
      guard let model = model else { return }
      let scope = imageScope
      for (_, url) in model.attachments where images[url] == nil && !url.isEmpty {
        let key = ImageCache.cacheKey(for: url, scope: imageScope)
        if let cached = ImageCache.memoryCache.object(forKey: key as NSString) {
          images[url] = cached
          continue
        }
        if url.hasPrefix("asset://") {
          if let image = ImageCache.loadAsset(named: String(url.dropFirst("asset://".count))) {
            images[url] = image
          }
          continue
        }
        if ImageCache.isHostSource(url) {
          Task { [weak self] in
            if let image = await ImageCache.loadHostSource(url, scope: scope) {
              await MainActor.run {
                guard let self = self else { return }
                self.images[url] = image
                self.fittedWidth = -1
                self.setNeedsLayout()
                self.setNeedsDisplay()
                self.invalidateIntrinsicContentSize()
              }
              return
            }
            guard let remote = URL(string: url),
              remote.scheme == "https" || remote.scheme == "http",
              let (data, _) = try? await ImageCache.session.data(from: remote),
              let image = ImageCache.decodeImage(from: data)
            else { return }
            ImageCache.memoryCache.setObject(image, forKey: key as NSString)
            await MainActor.run {
              guard let self = self else { return }
              self.images[url] = image
              self.fittedWidth = -1
              self.setNeedsLayout()
              self.setNeedsDisplay()
              self.invalidateIntrinsicContentSize()
            }
          }
          continue
        }
        guard let remote = URL(string: url), remote.scheme == "https" || remote.scheme == "http"
        else { continue }
        Task { [weak self] in
          guard let (data, _) = try? await ImageCache.session.data(from: remote),
            let image = ImageCache.decodeImage(from: data)
          else { return }
          ImageCache.memoryCache.setObject(image, forKey: key as NSString)
          await MainActor.run {
            guard let self = self else { return }
            self.images[url] = image
            self.fittedWidth = -1
            self.setNeedsLayout()
            self.setNeedsDisplay()
            self.invalidateIntrinsicContentSize()
          }
        }
      }
    }

    override func layoutSubviews() {
      super.layoutSubviews()
      if bounds.width > 0, abs(bounds.width - fittedWidth) > 0.5 {
        fit(width: bounds.width, height: bounds.height)
        setNeedsDisplay()
      }
    }

    override func draw(_ rect: CGRect) {
      let range = layoutManager.glyphRange(for: container)
      let origin = CGPoint(x: 0, y: drawOffsetY)
      layoutManager.drawBackground(forGlyphRange: range, at: origin)
      if let layers = model?.shadowLayers, !layers.isEmpty,
        let ctx = UIGraphicsGetCurrentContext()
      {
        // Several `text-shadow` layers (one `NSShadow` can't hold them), last lowest as in CSS.
        // Each pass draws the glyphs shifted left past the view's bounds (which clip them) with a
        // shadow offset that compensates, so only the shadow lands in place. A shadow's offset is in
        // base space, unaffected by the translation.
        for shadow in layers.reversed() {
          let pad = abs(shadow.offsetX) + abs(shadow.offsetY) + shadow.blurRadius * 2 + 1
          let shift = bounds.width + pad * 2
          ctx.saveGState()
          ctx.setShadow(
            offset: CGSize(width: shadow.offsetX + shift, height: shadow.offsetY),
            blur: shadow.coreGraphicsShadowBlur,
            color: UIColor(shadow.color).cgColor)
          ctx.translateBy(x: -shift, y: 0)
          layoutManager.drawGlyphs(forGlyphRange: range, at: origin)
          ctx.restoreGState()
        }
      }
      layoutManager.drawGlyphs(forGlyphRange: range, at: origin)
    }

    /// The run under [point], or nil.
    func runRef(at point: CGPoint) -> UInt32? {
      guard storage.length > 0 else { return nil }
      let adjusted = CGPoint(x: point.x, y: point.y - drawOffsetY)
      let glyph = layoutManager.glyphIndex(for: adjusted, in: container)
      let rect = layoutManager.boundingRect(
        forGlyphRange: NSRange(location: glyph, length: 1), in: container)
      guard rect.insetBy(dx: -2, dy: -2).contains(adjusted) else { return nil }
      let index = layoutManager.characterIndexForGlyph(at: glyph)
      guard index < storage.length else { return nil }
      return (storage.attribute(.aetherRunRef, at: index, effectiveRange: nil) as? NSNumber)?
        .uint32Value
    }

    override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
      runRef(at: recognizer.location(in: self)) != nil
    }

    @objc private func onTap(_ recognizer: UITapGestureRecognizer) {
      guard let ref = runRef(at: recognizer.location(in: self)) else { return }
      _ = dispatch?(ref, ["onTap", "onPress", "onClick"])
    }

    @objc private func onLongPress(_ recognizer: UILongPressGestureRecognizer) {
      guard recognizer.state == .began, let ref = runRef(at: recognizer.location(in: self)) else {
        return
      }
      if dispatch?(ref, ["onLongPress", "onContextMenu"]) != true {
        _ = dispatch?(ref, ["onTap", "onPress", "onClick"])
      }
    }

    private func updateAccessibilityActions() {
      var actions: [UIAccessibilityCustomAction] = []
      var seen = Set<UInt32>()
      storage.enumerateAttribute(.aetherRunRef, in: NSRange(location: 0, length: storage.length)) {
        value, range, _ in
        guard let ref = (value as? NSNumber)?.uint32Value, seen.insert(ref).inserted else { return }
        let label = (storage.string as NSString).substring(with: range)
        actions.append(
          UIAccessibilityCustomAction(name: label) { [weak self] _ in
            self?.dispatch?(ref, ["onTap", "onPress", "onClick"]) ?? false
          })
      }
      accessibilityCustomActions = actions.isEmpty ? nil : actions
    }
  }

  /// SwiftUI wrapper of ``RichTextUIView``.
  struct RichTextRepresentable: UIViewRepresentable {
    let model: RichTextModel
    let dispatch: (UInt32, [String]) -> Bool
    /// The language VoiceOver speaks the text in (`\.aetherSpeechLanguage`), or nil for the default.
    var speechLanguage: String? = nil

    func makeUIView(context: Context) -> RichTextUIView {
      let view = RichTextUIView(frame: .zero)
      view.setContentHuggingPriority(.required, for: .vertical)
      return view
    }

    func updateUIView(_ view: RichTextUIView, context: Context) {
      view.dispatch = dispatch
      view.accessibilityLanguage = speechLanguage
      if view.model !== model { view.setModel(model) }
    }

    func sizeThatFits(
      _ proposal: ProposedViewSize, uiView: RichTextUIView, context: Context
    ) -> CGSize? {
      let width = proposal.width ?? .greatestFiniteMagnitude
      let height = proposal.height ?? .greatestFiniteMagnitude
      let size = uiView.fit(
        width: width.isFinite ? width : 100_000,
        height: height.isFinite ? height : .greatestFiniteMagnitude)
      return CGSize(
        width: width.isFinite ? min(size.width, width) : size.width, height: size.height)
    }
  }
#elseif canImport(AppKit)
  final class RichTextNSView: NSView {
    let storage = NSTextStorage()
    let layoutManager = RichLayoutManager()
    let container = NSTextContainer(size: .zero)
    var model: RichTextModel?
    var dispatch: ((UInt32, [String]) -> Bool)?
    private var fittedWidth: CGFloat = -1
    private var drawOffsetY: CGFloat = 0
    private var images: [String: NSImage] = [:]
    /// The app this view belongs to (`ImageCache.source(for:scope:)`).
    private let imageScope = NativeAssetSessions.activeScope

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
      super.init(frame: frameRect)
      container.lineFragmentPadding = 0
      layoutManager.addTextContainer(container)
      storage.addLayoutManager(layoutManager)
      wantsLayer = true
      layer?.backgroundColor = NSColor.clear.cgColor
      setAccessibilityElement(true)
      setAccessibilityRole(.staticText)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    func setModel(_ model: RichTextModel) {
      self.model = model
      fittedWidth = -1
      loadAttachments()
      needsLayout = true
      needsDisplay = true
    }

    @discardableResult
    func fit(width: CGFloat, height: CGFloat = .greatestFiniteMagnitude) -> CGSize {
      guard let model = model else { return .zero }
      let lines = model.maxLines
      container.size = CGSize(width: width, height: .greatestFiniteMagnitude)
      func lineCount(_ text: NSAttributedString) -> Int {
        storage.setAttributedString(text)
        container.maximumNumberOfLines = 0
        container.lineBreakMode = .byWordWrapping
        layoutManager.ensureLayout(for: container)
        var count = 0
        layoutManager.enumerateLineFragments(
          forGlyphRange: layoutManager.glyphRange(for: container)
        ) { _, _, _, _, _ in count += 1 }
        return count
      }
      func fits(_ text: NSAttributedString) -> Bool {
        if lines > 0 { return lineCount(text) <= lines }
        _ = lineCount(text)
        return layoutManager.usedRect(for: container).height <= height + 0.5
      }
      var current = withImages(model.text)
      if let sizes = model.sizes, !sizes.isEmpty {
        func scaled(_ i: Int) -> NSAttributedString {
          let ratio = sizes[i] / model.baseFontSize
          let out = NSMutableAttributedString(attributedString: withImages(model.text))
          out.enumerateAttribute(.font, in: NSRange(location: 0, length: out.length)) { v, r, _ in
            if let f = v as? NSFont {
              out.addAttribute(.font, value: f.withSize(f.pointSize * ratio), range: r)
            }
          }
          return out
        }
        var lo = 0
        var hi = sizes.count - 1
        if fits(scaled(hi)) {
          while lo < hi {
            let mid = (lo + hi) / 2
            if fits(scaled(mid)) { hi = mid } else { lo = mid + 1 }
          }
        } else {
          lo = hi
        }
        current = scaled(lo)
      }
      let single = lines == 1
      let isFade =
        model.truncation == TEXT_TRUNCATION_FADE || model.fadeWidth != nil
        || model.fadeOffset != nil
      let nativeMode: NSLineBreakMode? = {
        guard model.indicator == nil, lines > 0 else { return nil }
        if isFade { return .byClipping }
        if model.clipsOverflow { return .byClipping }
        switch model.truncation {
        case TEXT_TRUNCATION_START where single: return .byTruncatingHead
        case TEXT_TRUNCATION_MIDDLE where single: return .byTruncatingMiddle
        case TEXT_TRUNCATION_END_AT_WORD: return nil
        default: return .byTruncatingTail
        }
      }()
      if lines > 0, nativeMode == nil, !fits(current) {
        current = cut(current, lines: lines, fits: fits)
      }
      storage.setAttributedString(current)
      container.maximumNumberOfLines = lines
      container.lineBreakMode = nativeMode ?? (isFade ? .byClipping : .byWordWrapping)
      layoutManager.ensureLayout(for: container)
      let used = layoutManager.usedRect(for: container)
      var fragments = 0
      layoutManager.enumerateLineFragments(
        forGlyphRange: layoutManager.glyphRange(for: container)
      ) { _, _, _, _, _ in fragments += 1 }
      let hardLines = max(current.string.components(separatedBy: "\n").count, 1)
      let wrapped = width < 99_999 && fragments > hardLines
      let finalW = wrapped ? width : ceil(used.width)
      let rawH = used.height
      let targetLh = model.targetLineHeight
      let resolvedH: CGFloat = {
        guard rawH > 0, targetLh > 0 else { return ceil(rawH) }
        let lineBoxTotal = CGFloat(max(fragments, 1)) * targetLh
        return max(lineBoxTotal, ceil(rawH))
      }()
      let extraH = max(0, resolvedH - rawH)
      drawOffsetY = extraH - floor(extraH * 0.5)
      fittedWidth = width
      updateFadeMask(width: width, height: max(resolvedH, bounds.height))
      setAccessibilityLabel(storage.string)
      updateAccessibilityActions()
      return CGSize(width: finalW, height: resolvedH)
    }

    private func updateFadeMask(width: CGFloat, height: CGFloat) {
      guard let model = model,
        model.truncation == TEXT_TRUNCATION_FADE || model.fadeWidth != nil
          || model.fadeOffset != nil,
        width > 0, height > 0
      else {
        layer?.mask = nil
        return
      }
      let fadeW = max(model.fadeWidth ?? 24.0, 1.0)
      let fadeOff = max(model.fadeOffset ?? 0.0, 0.0)
      let endFrac = min(max((width - fadeOff) / width, 0.0), 1.0)
      let startFrac = min(max((width - fadeOff - fadeW) / width, 0.0), endFrac)
      let maskLayer = (layer?.mask as? CAGradientLayer) ?? CAGradientLayer()
      maskLayer.frame = CGRect(x: 0, y: 0, width: width, height: height)
      maskLayer.colors = [NSColor.black.cgColor, NSColor.black.cgColor, NSColor.clear.cgColor]
      maskLayer.locations = [
        0.0, NSNumber(value: Double(startFrac)), NSNumber(value: Double(endFrac)),
      ]
      maskLayer.startPoint = CGPoint(x: 0.0, y: 0.5)
      maskLayer.endPoint = CGPoint(x: 1.0, y: 0.5)
      layer?.mask = maskLayer
    }

    private func cut(
      _ text: NSAttributedString, lines: Int, fits: (NSAttributedString) -> Bool
    ) -> NSAttributedString {
      guard let model = model else { return text }
      let indicator =
        model.indicator.map { withImages($0) }
        ?? NSAttributedString(
          string: "\u{2026}",
          attributes: text.length > 0
            ? text.attributes(at: max(text.length - 1, 0), effectiveRange: nil) : [:])
      let total = text.length
      let ns = text.string as NSString
      let mode: Int32 = {
        switch model.truncation {
        case TEXT_TRUNCATION_START where lines == 1: return TEXT_TRUNCATION_START
        case TEXT_TRUNCATION_MIDDLE where lines == 1: return TEXT_TRUNCATION_MIDDLE
        case TEXT_TRUNCATION_END_AT_WORD: return TEXT_TRUNCATION_END_AT_WORD
        default: return TEXT_TRUNCATION_END
        }
      }()
      func isLow(_ i: Int) -> Bool {
        i > 0 && i < total && (0xDC00...0xDFFF).contains(ns.character(at: i))
      }
      func sub(_ start: Int, _ end: Int, trimEnd: Bool) -> NSAttributedString {
        var s = min(max(start, 0), total)
        var e = min(max(end, s), total)
        if isLow(s) { s += 1 }
        if isLow(e) { e -= 1 }
        guard e > s else { return NSAttributedString() }
        let piece = text.attributedSubstring(from: NSRange(location: s, length: e - s))
        let str = piece.string as NSString
        let ws = CharacterSet.whitespacesAndNewlines
        var a = 0
        var b = str.length
        if trimEnd {
          while b > 0, let u = Unicode.Scalar(str.character(at: b - 1)), ws.contains(u) { b -= 1 }
        } else {
          while a < b, let u = Unicode.Scalar(str.character(at: a)), ws.contains(u) { a += 1 }
        }
        return piece.attributedSubstring(from: NSRange(location: a, length: b - a))
      }
      func candidate(_ n: Int) -> NSAttributedString {
        let out = NSMutableAttributedString()
        switch mode {
        case TEXT_TRUNCATION_START:
          out.append(indicator)
          out.append(sub(total - n, total, trimEnd: false))
        case TEXT_TRUNCATION_MIDDLE:
          let head = (n + 1) / 2
          out.append(sub(0, head, trimEnd: true))
          out.append(indicator)
          out.append(sub(total - (n - head), total, trimEnd: false))
        default:
          out.append(sub(0, n, trimEnd: true))
          out.append(indicator)
        }
        return out
      }
      var lo = 0
      var hi = total
      while lo < hi {
        let mid = (lo + hi + 1) / 2
        if fits(candidate(mid)) { lo = mid } else { hi = mid - 1 }
      }
      var keep = lo
      if mode == TEXT_TRUNCATION_END_AT_WORD, keep < total {
        let head = ns.substring(to: min(keep + 1, total)) as NSString
        let brk = head.rangeOfCharacter(from: .whitespacesAndNewlines, options: .backwards)
        if brk.location != NSNotFound, brk.location > 0 { keep = brk.location }
      }
      return candidate(keep)
    }

    private func withImages(_ text: NSAttributedString) -> NSAttributedString {
      guard let model = model, !model.attachments.isEmpty, !images.isEmpty, text.length > 0 else {
        return text
      }
      let out = NSMutableAttributedString(attributedString: text)
      let fullRange = NSRange(location: 0, length: out.length)
      out.enumerateAttribute(.attachment, in: fullRange, options: []) { value, range, _ in
        guard let old = value as? NSTextAttachment,
          let url = out.attribute(.aetherAttachmentUrl, at: range.location, effectiveRange: nil)
            as? String,
          let image = images[url]
        else { return }
        let attachment = NSTextAttachment()
        attachment.bounds = old.bounds
        attachment.image = image
        out.addAttribute(.attachment, value: attachment, range: range)
      }
      return out
    }

    private func loadAttachments() {
      guard let model = model else { return }
      let scope = imageScope
      for (_, url) in model.attachments where images[url] == nil && !url.isEmpty {
        let key = ImageCache.cacheKey(for: url, scope: imageScope)
        if let cached = ImageCache.memoryCache.object(forKey: key as NSString) {
          images[url] = cached
          continue
        }
        if url.hasPrefix("asset://") {
          if let image = ImageCache.loadAsset(named: String(url.dropFirst("asset://".count))) {
            images[url] = image
          }
          continue
        }
        if ImageCache.isHostSource(url) {
          Task { [weak self] in
            if let image = await ImageCache.loadHostSource(url, scope: scope) {
              await MainActor.run {
                guard let self = self else { return }
                self.images[url] = image
                self.fittedWidth = -1
                self.needsLayout = true
                self.needsDisplay = true
                self.invalidateIntrinsicContentSize()
              }
              return
            }
            guard let remote = URL(string: url),
              remote.scheme == "https" || remote.scheme == "http",
              let (data, _) = try? await ImageCache.session.data(from: remote),
              let image = ImageCache.decodeImage(from: data)
            else { return }
            ImageCache.memoryCache.setObject(image, forKey: key as NSString)
            await MainActor.run {
              guard let self = self else { return }
              self.images[url] = image
              self.fittedWidth = -1
              self.needsLayout = true
              self.needsDisplay = true
              self.invalidateIntrinsicContentSize()
            }
          }
          continue
        }
        guard let remote = URL(string: url), remote.scheme == "https" || remote.scheme == "http"
        else { continue }
        Task { [weak self] in
          guard let (data, _) = try? await ImageCache.session.data(from: remote),
            let image = ImageCache.decodeImage(from: data)
          else { return }
          ImageCache.memoryCache.setObject(image, forKey: key as NSString)
          await MainActor.run {
            guard let self = self else { return }
            self.images[url] = image
            self.fittedWidth = -1
            self.needsLayout = true
            self.needsDisplay = true
            self.invalidateIntrinsicContentSize()
          }
        }
      }
    }

    override func layout() {
      super.layout()
      if bounds.width > 0, abs(bounds.width - fittedWidth) > 0.5 {
        fit(width: bounds.width, height: bounds.height)
        needsDisplay = true
      }
    }

    override func draw(_ dirtyRect: NSRect) {
      let range = layoutManager.glyphRange(for: container)
      let origin = CGPoint(x: 0, y: drawOffsetY)
      layoutManager.drawBackground(forGlyphRange: range, at: origin)
      if let layers = model?.shadowLayers, !layers.isEmpty,
        let ctx = NSGraphicsContext.current?.cgContext
      {
        for shadow in layers.reversed() {
          let pad = abs(shadow.offsetX) + abs(shadow.offsetY) + shadow.blurRadius * 2 + 1
          let shift = bounds.width + pad * 2
          ctx.saveGState()
          ctx.setShadow(
            offset: CGSize(width: shadow.offsetX + shift, height: shadow.offsetY),
            blur: shadow.coreGraphicsShadowBlur,
            color: NSColor(shadow.color).cgColor)
          ctx.translateBy(x: -shift, y: 0)
          layoutManager.drawGlyphs(forGlyphRange: range, at: origin)
          ctx.restoreGState()
        }
      }
      layoutManager.drawGlyphs(forGlyphRange: range, at: origin)
    }

    private func updateAccessibilityActions() {
      var actions: [NSAccessibilityCustomAction] = []
      var seen = Set<UInt32>()
      storage.enumerateAttribute(.aetherRunRef, in: NSRange(location: 0, length: storage.length)) {
        value, range, _ in
        guard let ref = (value as? NSNumber)?.uint32Value, seen.insert(ref).inserted else { return }
        let label = (storage.string as NSString).substring(with: range)
        actions.append(
          NSAccessibilityCustomAction(name: label) { [weak self] in
            self?.dispatch?(ref, ["onTap", "onPress", "onClick"]) ?? false
          })
      }
      setAccessibilityCustomActions(actions.isEmpty ? nil : actions)
    }

    func runRef(at point: CGPoint) -> UInt32? {
      guard storage.length > 0 else { return nil }
      let adjusted = CGPoint(x: point.x, y: point.y - drawOffsetY)
      let glyph = layoutManager.glyphIndex(for: adjusted, in: container)
      let rect = layoutManager.boundingRect(
        forGlyphRange: NSRange(location: glyph, length: 1), in: container)
      guard rect.insetBy(dx: -2, dy: -2).contains(adjusted) else { return nil }
      let index = layoutManager.characterIndexForGlyph(at: glyph)
      guard index < storage.length else { return nil }
      return (storage.attribute(.aetherRunRef, at: index, effectiveRange: nil) as? NSNumber)?
        .uint32Value
    }

    override func mouseDown(with event: NSEvent) {
      let pt = convert(event.locationInWindow, from: nil)
      if let ref = runRef(at: pt) {
        _ = dispatch?(ref, ["onTap", "onPress", "onClick"])
      } else {
        super.mouseDown(with: event)
      }
    }

    override func rightMouseDown(with event: NSEvent) {
      let pt = convert(event.locationInWindow, from: nil)
      if let ref = runRef(at: pt) {
        if dispatch?(ref, ["onLongPress", "onContextMenu"]) != true {
          _ = dispatch?(ref, ["onTap", "onPress", "onClick"])
        }
      } else {
        super.rightMouseDown(with: event)
      }
    }
  }

  struct RichTextRepresentable: NSViewRepresentable {
    let model: RichTextModel
    let dispatch: (UInt32, [String]) -> Bool
    var speechLanguage: String? = nil

    func makeNSView(context: Context) -> RichTextNSView {
      let view = RichTextNSView(frame: .zero)
      view.setContentHuggingPriority(.required, for: .vertical)
      return view
    }

    func updateNSView(_ view: RichTextNSView, context: Context) {
      view.dispatch = dispatch
      if view.model !== model { view.setModel(model) }
    }

    func sizeThatFits(
      _ proposal: ProposedViewSize, nsView: RichTextNSView, context: Context
    ) -> CGSize? {
      let width = proposal.width ?? .greatestFiniteMagnitude
      let height = proposal.height ?? .greatestFiniteMagnitude
      let size = nsView.fit(
        width: width.isFinite ? width : 100_000,
        height: height.isFinite ? height : .greatestFiniteMagnitude)
      return CGSize(
        width: width.isFinite ? min(size.width, width) : size.width, height: size.height)
    }
  }
#endif

/// The rich TEXT node view (see the file comment).
struct RichText: View {
  let node: UpbNode
  let vp: Int64
  let context: SwiftUIComponentContext
  let layoutDirection: LayoutDirection
  @Environment(\.aetherInteractionText) private var interaction
  @Environment(\.aetherSpeechLanguage) private var speechLanguage

  var body: some View {
    let model = RichTextModel.build(
      node: node, vp: vp, viewportState: context.viewportState, layoutDirection: layoutDirection,
      interaction: interaction, stateStore: context.stateStore)
    // `white-space: nowrap` / `pre`, as on the plain text path (`renderAetherTextNode`): one line
    // at its own width (an unproposed width lays out unbounded in `sizeThatFits`).
    RichTextRepresentable(
      model: model,
      dispatch: makeRunActionDispatch(node: node, vp: vp, context: context),
      speechLanguage: speechLanguage
    )
    .fixedSize(horizontal: node.isNoWrapText(vp: vp), vertical: false)
  }
}

// MARK: - Inline attachment sizing

/// One axis of an inline attachment's size (`InlineAttachment.width` / `height`, a
/// `DimensionValue`) in points, or `nil` when it is unset or `auto` (sized from the other axis by
/// `aetherAttachmentSize`). `dp` is used as is; a design token resolves like every other dimension
/// token; `vw` / `vh` are fractions of the viewport's width / height. A `percentage` (0...1) is a
/// fraction of the containing block, which a text's attachments are sized without (before the
/// paragraph is laid out), so it resolves against the outermost containing block, the viewport:
/// its width for `width`, its height for `height`. Mirrors Android `attachmentAxisDp`
/// (RichText.kt).
internal func aetherAttachmentAxis(
  isWidth: Bool, dp: Float, percentage: Float?, vw: Float?, vh: Float?, tokenKey: String,
  isAuto: Bool, viewport: CGSize, viewportState: AetherHostState?
) -> CGFloat? {
  let resolved: CGFloat?
  if isAuto {
    resolved = nil
  } else if !tokenKey.isEmpty {
    resolved = resolveTokenKeyToCgFloat(tokenKey, viewportState: viewportState)
  } else if let vw = vw {
    resolved = CGFloat(vw) * viewport.width
  } else if let vh = vh {
    resolved = CGFloat(vh) * viewport.height
  } else if let percentage = percentage {
    resolved = CGFloat(percentage) * (isWidth ? viewport.width : viewport.height)
  } else {
    resolved = dp > 0 ? CGFloat(dp) : nil
  }
  guard let value = resolved, value.isFinite, value > 0 else { return nil }
  return value
}

/// The attachment's size from its two resolved axes: an `auto` (or unset) axis takes the other's
/// length, the square an image of unknown aspect ratio is laid out as until it loads; both
/// unsized stays `0 x 0`, as before.
internal func aetherAttachmentSize(width: CGFloat?, height: CGFloat?) -> CGSize {
  CGSize(width: width ?? height ?? 0, height: height ?? width ?? 0)
}

/// `aetherAttachmentSize` of `styled_runs[run].attachment`.
private func aetherStyledRunAttachmentSize(
  node: UpbNode, vp: Int64, run: Int32, viewportState: AetherHostState?
) -> CGSize {
  let viewport = aetherViewportBounds().size
  return aetherAttachmentSize(
    width: aetherAttachmentAxis(
      isWidth: true,
      dp: node.styledRunsAttachmentWidthDp(vp: vp, run),
      percentage: node.hasStyledRunsAttachmentWidthPercentage(vp: vp, run)
        ? node.styledRunsAttachmentWidthPercentage(vp: vp, run) : nil,
      vw: node.hasStyledRunsAttachmentWidthVw(vp: vp, run)
        ? node.styledRunsAttachmentWidthVw(vp: vp, run) : nil,
      vh: node.hasStyledRunsAttachmentWidthVh(vp: vp, run)
        ? node.styledRunsAttachmentWidthVh(vp: vp, run) : nil,
      tokenKey: node.styledRunsAttachmentWidthTokenKey(vp: vp, run),
      isAuto: node.styledRunsAttachmentWidthAuto(vp: vp, run),
      viewport: viewport, viewportState: viewportState),
    height: aetherAttachmentAxis(
      isWidth: false,
      dp: node.styledRunsAttachmentHeightDp(vp: vp, run),
      percentage: node.hasStyledRunsAttachmentHeightPercentage(vp: vp, run)
        ? node.styledRunsAttachmentHeightPercentage(vp: vp, run) : nil,
      vw: node.hasStyledRunsAttachmentHeightVw(vp: vp, run)
        ? node.styledRunsAttachmentHeightVw(vp: vp, run) : nil,
      vh: node.hasStyledRunsAttachmentHeightVh(vp: vp, run)
        ? node.styledRunsAttachmentHeightVh(vp: vp, run) : nil,
      tokenKey: node.styledRunsAttachmentHeightTokenKey(vp: vp, run),
      isAuto: node.styledRunsAttachmentHeightAuto(vp: vp, run),
      viewport: viewport, viewportState: viewportState))
}

/// `aetherAttachmentSize` of `truncation_indicator.styled_runs[run].attachment`.
private func aetherIndicatorRunAttachmentSize(
  node: UpbNode, vp: Int64, run: Int32, viewportState: AetherHostState?
) -> CGSize {
  let viewport = aetherViewportBounds().size
  return aetherAttachmentSize(
    width: aetherAttachmentAxis(
      isWidth: true,
      dp: node.truncationIndicatorStyledRunsAttachmentWidthDp(vp: vp, run),
      percentage: node.hasTruncationIndicatorStyledRunsAttachmentWidthPercentage(vp: vp, run)
        ? node.truncationIndicatorStyledRunsAttachmentWidthPercentage(vp: vp, run) : nil,
      vw: node.hasTruncationIndicatorStyledRunsAttachmentWidthVw(vp: vp, run)
        ? node.truncationIndicatorStyledRunsAttachmentWidthVw(vp: vp, run) : nil,
      vh: node.hasTruncationIndicatorStyledRunsAttachmentWidthVh(vp: vp, run)
        ? node.truncationIndicatorStyledRunsAttachmentWidthVh(vp: vp, run) : nil,
      tokenKey: node.truncationIndicatorStyledRunsAttachmentWidthTokenKey(vp: vp, run),
      isAuto: node.truncationIndicatorStyledRunsAttachmentWidthAuto(vp: vp, run),
      viewport: viewport, viewportState: viewportState),
    height: aetherAttachmentAxis(
      isWidth: false,
      dp: node.truncationIndicatorStyledRunsAttachmentHeightDp(vp: vp, run),
      percentage: node.hasTruncationIndicatorStyledRunsAttachmentHeightPercentage(vp: vp, run)
        ? node.truncationIndicatorStyledRunsAttachmentHeightPercentage(vp: vp, run) : nil,
      vw: node.hasTruncationIndicatorStyledRunsAttachmentHeightVw(vp: vp, run)
        ? node.truncationIndicatorStyledRunsAttachmentHeightVw(vp: vp, run) : nil,
      vh: node.hasTruncationIndicatorStyledRunsAttachmentHeightVh(vp: vp, run)
        ? node.truncationIndicatorStyledRunsAttachmentHeightVh(vp: vp, run) : nil,
      tokenKey: node.truncationIndicatorStyledRunsAttachmentHeightTokenKey(vp: vp, run),
      isAuto: node.truncationIndicatorStyledRunsAttachmentHeightAuto(vp: vp, run),
      viewport: viewport, viewportState: viewportState))
}
