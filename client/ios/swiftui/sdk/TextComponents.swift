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

import AVFoundation
import AVKit
import SwiftUI
import WebKit
import aether_client_core_shared

/// Formats `n` as an uppercase Roman numeral, for `<ol type="I">` (and
/// lowercased by the caller for `type="i"`).
///
/// Values outside 1...3999 have no Roman representation, so they fall back to
/// the decimal form rather than rendering an empty or nonsensical marker.
/// Browsers do the same.
internal func romanNumeral(_ n: Int) -> String {
  guard n >= 1 && n <= 3999 else { return "\(n)" }
  let table: [(Int, String)] = [
    (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"),
    (100, "C"), (90, "XC"), (50, "L"), (40, "XL"),
    (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
  ]
  var remaining = n
  var out = ""
  for (value, glyph) in table {
    while remaining >= value {
      out += glyph
      remaining -= value
    }
  }
  return out
}

extension ComponentRegistry {
  internal func registerTextComponents() {
    register(nodeType: .text) { node, context in
      let vp = context.vp
      let flags = node.renderFlags(vp: vp)
      let layoutDirection = context.renderEnv?.layoutDirection ?? .leftToRight
      if (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) == 0
        && isRichText(
          node: node,
          vp: vp,
          onFastText: PerfFlags.fastText && PerfFlags.precomputedTreeAndAbi
        )
      {
        let richView = RichText(
          node: node, vp: vp, context: context, layoutDirection: layoutDirection)
        if (flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0 && node.userSelectableVal(vp: vp) == true {
          return AnyView(richView.textSelection(.enabled))
        }
        return AnyView(richView)
      }
      return AnyView(
        renderAetherTextNode(
          node: node,
          vp: vp,
          flags: flags,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          layoutDirection: layoutDirection,
          parent: context.parent,
          makeContext: { context }
        )
      )
    }
  }
}

/// Renders a `NODE_TYPE_TEXT` node directly as a concrete SwiftUI `View` without `AnyView`
/// type erasure.
/// Maps Aether `TypedTextAlign` to SwiftUI's logical `TextAlignment` (`.leading`, `.trailing`,
/// `.center`) under `layoutDirection`.
///
/// SwiftUI `TextAlignment.leading` and `.trailing` are logical: `.leading` aligns to the right edge
/// in RTL. Physical `TEXT_ALIGN_LEFT` (`3`) and `TEXT_ALIGN_RIGHT` (`4`) must therefore flip between
/// `.leading` and `.trailing` when `layoutDirection == .rightToLeft` so that `text-align: left`
/// stays physically left-aligned in RTL.
internal func resolveSwiftUITextAlignment(
  _ align: TypedTextAlign?,
  layoutDirection: LayoutDirection
) -> TextAlignment {
  switch align {
  case .center:
    return .center
  case .end:
    return .trailing
  case .left:
    return layoutDirection == .rightToLeft ? .trailing : .leading
  case .right:
    return layoutDirection == .rightToLeft ? .leading : .trailing
  case .start, .justify, .none:
    return .leading
  }
}

/// Maps packed typography `taCode` (`1 = start`, `2 = end`, `3 = left`, `4 = right`, `5 = center`,
/// `6 = justify`) to SwiftUI's logical `TextAlignment` under `layoutDirection`.
internal func resolveSwiftUITextAlignmentCode(
  _ taCode: UInt64,
  layoutDirection: LayoutDirection
) -> TextAlignment {
  switch taCode {
  case 2:
    return .trailing
  case 3:
    return layoutDirection == .rightToLeft ? .trailing : .leading
  case 4:
    return layoutDirection == .rightToLeft ? .leading : .trailing
  case 5:
    return .center
  default:
    return .leading
  }
}

///
/// Both the plain static fast path (`RENDER_FLAG_IS_PLAIN_STATIC_TEXT`) and the styled/bound
/// path converge on the same `Text` modifier tail, so the return type is a single concrete
/// view type with no `_ConditionalContent` branch.
internal func renderAetherTextNode(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutDirection: LayoutDirection = .leftToRight,
  parent: UpbNode? = nil,
  makeContext: (() -> SwiftUIComponentContext)? = nil
) -> some View {
  // `white-space: nowrap` / `pre` (a button label inherits it): one line at its own width, which
  // is then also its min-content width, overflowing a narrower box as on the web.
  CssWrappedTextWidthLayout {
    renderAetherTextNodeContent(
      node: node,
      vp: vp,
      flags: flags,
      viewportState: viewportState,
      stateStore: stateStore,
      layoutDirection: layoutDirection,
      parent: parent,
      makeContext: makeContext
    )
  }
  .fixedSize(horizontal: node.isNoWrapText(vp: vp), vertical: false)
}

/// Sizes wrapped text as CSS does: text that does not fit the width it is offered takes that whole
/// width (`min(max-content, available)`), not its widest line as SwiftUI's `Text` reports, so its
/// box (and a `text-align` within it) matches the web, Android and FastText
/// (`paragraph_box_width`). Text that fits keeps its own width.
internal struct CssWrappedTextWidthLayout: Layout {
  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    guard let text = subviews.first else { return .zero }
    let fitted = text.sizeThatFits(proposal)
    guard let width = proposal.width, width.isFinite, width > 0, fitted.width < width - 0.5 else {
      return fitted
    }
    let ideal = text.sizeThatFits(ProposedViewSize(width: nil, height: proposal.height))
    guard ideal.width > width + 0.5 else { return fitted }
    // Restore the wrapped measurement on stateful text layouts (`FastTextState`) after the
    // unbounded `width: nil` probe.
    _ = text.sizeThatFits(proposal)
    return CGSize(width: width, height: fitted.height)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    let targetW: CGFloat =
      if let pw = proposal.width, pw.isFinite, pw > bounds.width {
        pw
      } else {
        bounds.width
      }
    subviews.first?.place(
      at: bounds.origin, anchor: .topLeading,
      proposal: ProposedViewSize(width: targetW, height: bounds.height))
  }
}

extension UpbNode {
  /// Whether this text never wraps: its resolved `white-space` (own or inherited, e.g. from a
  /// button, whose label the web's stylesheet keeps on one line) is `nowrap` (2) or `pre` (3),
  /// and it is not truncated (`text-overflow: ellipsis` or `truncation`).
  internal func isNoWrapText(vp: Int64) -> Bool {
    guard isValid else { return false }
    let code = layoutStyleTextStyleWhiteSpace(vp: vp)
    return (code == 2 || code == 3)
      && layoutStyleTextStyleTextOverflow(vp: vp) != 2
      && layoutStyleTextStyleTruncation(vp: vp) == 0
  }
}

@ViewBuilder
private func renderAetherTextNodeContent(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutDirection: LayoutDirection,
  parent: UpbNode?,
  makeContext: (() -> SwiftUIComponentContext)?
) -> some View {
  // The text-color transition (§17.3) that animates this text, looked up once per render: it
  // decides the renderer (FastText and the GreedyTextKit canvas draw one color) and the
  // `.animation` the SwiftUI `Text` gets.
  let colorTiming = node.textColorTransitionTiming(vp: vp, flags: flags)
  if isContentEditableValue(node.contentEditable(vp: vp)) {
    // `contenteditable`: editable in place, like an input (FormComponents.swift; Android
    // `RenderContentEditableText`).
    ContentEditableText(
      node: node,
      vp: vp,
      stateStore: stateStore,
      viewportState: viewportState,
      layoutDirection: layoutDirection,
      context: makeContext?()
    )
  } else if colorTiming == nil
    && canRenderWithFastText(
      node: node,
      vp: vp,
      flags: flags,
      stateStore: stateStore,
      parent: parent
    )
  {
    renderFastTextNodeBranch(
      node: node,
      vp: vp,
      flags: flags,
      viewportState: viewportState,
      layoutDirection: layoutDirection,
      makeContext: makeContext
    )
  } else {
    let mayBeInvalidated = (flags & RENDER_FLAG_MAY_BE_INVALIDATED) != 0
    LegacySwiftUITextNode(
      node: node,
      vp: vp,
      flags: flags,
      revision: mayBeInvalidated ? c_upb_tree_revision(vp) : 0,
      viewportState: viewportState,
      stateStore: stateStore,
      layoutDirection: layoutDirection,
      parent: parent,
      colorTiming: colorTiming
    )
  }
}

/// `renderLegacySwiftUITextNode`, drawing any hovered / pressed text styling that reaches the node
/// (`resolvedAetherInteractionText`) in place of its own.
private struct LegacySwiftUITextNode: View {
  let node: UpbNode
  let vp: Int64
  let flags: UInt64
  let revision: Int64
  let viewportState: AetherHostState
  let stateStore: StateStore
  let layoutDirection: LayoutDirection
  var parent: UpbNode? = nil
  /// The text-color transition that animates the text (§17.3), or nil.
  var colorTiming: TransitionMath.Timing? = nil
  @Environment(\.aetherInteractionText) private var interaction
  @Environment(\.aetherSpeechLanguage) private var speechLanguage

  @ViewBuilder
  var body: some View {
    let _ = revision
    let text = renderLegacySwiftUITextNode(
      node: node,
      vp: vp,
      flags: flags,
      viewportState: viewportState,
      stateStore: stateStore,
      layoutDirection: layoutDirection,
      parent: parent,
      interaction: interaction,
      speechLanguage: speechLanguage,
      colorAnimated: colorTiming != nil
    )
    // A `color` transition track animates changes of the color the text draws (its own, or a
    // hovered / pressed one that reaches it), §17.3. Without a track no `.animation` is attached,
    // so an animated ancestor's transaction still reaches the text.
    if let timing = colorTiming {
      text.animation(
        TransitionMath.animation(timing),
        value: resolvedAetherInteractionText(
          interaction, for: node, vp: vp, viewportState: viewportState)?.color
          ?? node.textColorVal(vp: vp, viewportState: viewportState))
    } else {
      text
    }
  }
}

/// Whether the node's `font_family` names a family (`TYPO_FONT_FAMILY_NAMED`) the host's font
/// resolver (or an installed font) has: FastText only draws the generic faces.
private func hasResolvedNamedFontFamily(node: UpbNode, vp: Int64) -> Bool {
  let (_, typoHi) = node.packedTypography(vp: vp)
  guard (typoHi >> TYPO_HI_FONT_FAMILY_SHIFT) & TYPO_HI_FONT_FAMILY_MASK == TYPO_FONT_FAMILY_NAMED
  else { return false }
  return namedUIFontFromCss(
    node.layoutStyleTextStyleFontFamily(vp: vp), size: 17, weight: .regular, italic: false) != nil
}

/// The `PlatformFont` for a node whose `font_family` names a family the host's font resolver (or
/// an installed font) has, or nil (the caller keeps its system font).
private func namedFamilyUIFont(
  node: UpbNode,
  vp: Int64,
  size: CGFloat,
  weight: Font.Weight?,
  italic: Bool,
  cssOverride: String? = nil
) -> PlatformFont? {
  let css = cssOverride ?? node.layoutStyleTextStyleFontFamily(vp: vp)
  guard !css.isEmpty,
    let font = namedUIFontFromCss(css, size: size, weight: uiFontWeight(weight), italic: italic)
  else { return nil }
  return font
}

/// The SwiftUI font for a node whose `font_family` names a family the host's font resolver (or an
/// installed font) has, or nil (the caller keeps its system font).
private func namedFamilyFont(
  node: UpbNode,
  vp: Int64,
  size: CGFloat,
  weight: Font.Weight?,
  italic: Bool,
  cssOverride: String? = nil
) -> Font? {
  guard
    let font = namedFamilyUIFont(
      node: node, vp: vp, size: size, weight: weight, italic: italic, cssOverride: cssOverride)
  else { return nil }
  return Font(font)
}

private func canRenderWithFastText(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  stateStore: StateStore,
  parent: UpbNode? = nil
) -> Bool {
  guard PerfFlags.fastText && PerfFlags.precomputedTreeAndAbi else { return false }
  if let parent = parent,
    parent.isValid,
    (flags & RENDER_FLAG_TEXT_HAS_COLOR) == 0,
    ClientNodeType.fromProtoType(parent.type(vp: vp)) == .button
  {
    return false
  }
  if (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0 {
    return true
  }
  if (flags & RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0 && node.localeVal(vp: vp) != nil {
    return false
  }
  if (flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0
    && (node.userSelectableVal(vp: vp) == true
      || node.layoutStyleTextStyleTextShadowsCount(vp: vp) > 0)
  {
    return false
  }
  if isRichText(node: node, vp: vp, onFastText: true) {
    return false
  }
  if hasResolvedNamedFontFamily(node: node, vp: vp) {
    return false
  }
  if (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 {
    let (_, typoHi) = node.packedTypography(vp: vp)
    let hasSpansOrCoalesced = (typoHi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0
    let rawTextVal = node.textValueStr(vp: vp) ?? ""
    let defaultTextVal =
      hasSpansOrCoalesced ? (node.coalescedText(vp: vp) ?? rawTextVal) : rawTextVal
    if let boundVal = renderedBindingValue(
      firstOf: ["value", "text"], of: node, stateStore: stateStore, coreValueFallback: true),
      boundVal != defaultTextVal
    {
      return false
    }
  }
  return true
}

private func renderFastTextNodeBranch(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  viewportState: AetherHostState,
  layoutDirection: LayoutDirection,
  makeContext: (() -> SwiftUIComponentContext)?
) -> RenderFastTextNode {
  let mayBeInvalidated = (flags & RENDER_FLAG_MAY_BE_INVALIDATED) != 0
  let revision: Int64 = mayBeInvalidated ? c_upb_tree_revision(vp) : 0
  if (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0 {
    let isDark = upbColorSchemeIsDark()
    let plainLo: UInt64 =
      isDark
      ? (UInt64(0xFFFF_FFFF) << 32)
      : DEFAULT_PLAIN_STATIC_TYPO_LO
    let plainHi: UInt64 =
      isDark
      ? (1 << TYPO_HI_COLOR_KIND_SHIFT)
      : DEFAULT_PLAIN_STATIC_TYPO_HI
    return RenderFastTextNode(
      node: node,
      vp: vp,
      typoLo: plainLo,
      typoHi: plainHi,
      maxLines: Int32.max,
      letterSpacingSp: .nan,
      isHeadingOnly: false,
      layoutDirection: layoutDirection,
      viewportState: viewportState,
      mayBeInvalidated: mayBeInvalidated,
      revision: revision,
      runDispatch: nil
    )
  }
  let (rawLo, rawHi) = node.packedTypography(vp: vp)
  let (typoLo, typoHi) = resolveFastTextTypography(
    node: node,
    vp: vp,
    typoLo: rawLo,
    typoHi: rawHi,
    viewportState: viewportState
  )
  let isHeadingOnly = (rawHi & TYPO_FLAG_A11Y_HEADING_ONLY) != 0
  let hasMaxLinesOrLetterSpacing = (rawHi & TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) != 0
  let maxLines: Int32 =
    hasMaxLinesOrLetterSpacing
    ? (node.maxLinesVal(vp: vp).map { Int32(clamping: $0) } ?? Int32.max)
    : Int32.max
  let baseFontSize: CGFloat = {
    let fsKind = (typoHi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK
    let v = Float(bitPattern: UInt32(truncatingIfNeeded: typoLo))
    if fsKind == 1 && v > 0 && v.isFinite { return CGFloat(v) }
    if fsKind == 2 && v > 0 && v.isFinite { return CGFloat(v) * 14.0 }
    return 14.0
  }()
  let letterSpacingSp: Float =
    hasMaxLinesOrLetterSpacing
    ? (node.letterSpacingVal(vp: vp, viewportState: viewportState).map {
      Float($0.resolved(fontSize: baseFontSize))
    } ?? .nan)
    : .nan
  let hasSpansOrCoalesced = (rawHi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0
  let hasRunActions =
    (hasSpansOrCoalesced && packedSpansHaveActions(node.packedTextSpans(vp: vp)))
    || ((flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0 && indicatorHasActions(node: node, vp: vp))
  let runDispatch: ((UInt32, [String]) -> Bool)? =
    if hasRunActions, let ctx = makeContext?() {
      makeRunActionDispatch(node: node, vp: vp, context: ctx)
    } else {
      nil
    }
  return RenderFastTextNode(
    node: node,
    vp: vp,
    typoLo: typoLo,
    typoHi: typoHi,
    maxLines: maxLines,
    letterSpacingSp: letterSpacingSp,
    isHeadingOnly: isHeadingOnly,
    layoutDirection: layoutDirection,
    viewportState: viewportState,
    mayBeInvalidated: mayBeInvalidated,
    revision: revision,
    runDispatch: runDispatch
  )
}

internal func aetherTargetFirstBaseline(
  font: CTFont,
  targetLineHeight: CGFloat
) -> CGFloat {
  guard targetLineHeight > 0.0, targetLineHeight.isFinite else { return 0.0 }
  let size = CTFontGetSize(font)
  let rawAscent = min(CTFontGetAscent(font), size * (1900.0 / 2048.0))
  let rawDescent = min(CTFontGetDescent(font), size * (500.0 / 2048.0))
  var ascent = Int((-rawAscent).rounded())
  var descent = Int(rawDescent.rounded())
  let currentHeight = descent - ascent
  guard currentHeight > 0 else { return 0.0 }
  let ceilLh = Int(ceil(targetLineHeight))
  let diff = ceilLh - currentHeight
  let ascentRatio = Float(abs(ascent)) / Float(currentHeight)
  let descentDiff =
    if diff <= 0 {
      Int(ceil(Float(diff) * ascentRatio))
    } else {
      Int(ceil(Float(diff) * (1.0 - ascentRatio)))
    }
  descent += descentDiff
  ascent = descent - ceilLh
  return CGFloat(-ascent)
}

@ViewBuilder
internal func renderLegacySwiftUITextNode(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutDirection: LayoutDirection = .leftToRight,
  parent: UpbNode? = nil,
  colorOverride: Color? = nil,
  interaction: InteractionText? = nil,
  speechLanguage: String? = nil,
  colorAnimated: Bool = false
) -> some View {
  let userSelectable =
    (flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0 && node.userSelectableVal(vp: vp) == true
  let isParentButton =
    if let parent = parent,
      parent.isValid,
      (flags & RENDER_FLAG_TEXT_HAS_COLOR) == 0,
      ClientNodeType.fromProtoType(parent.type(vp: vp)) == .button
    {
      true
    } else {
      false
    }
  let hasLocale =
    (flags & RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0 && node.localeVal(vp: vp) != nil
  // GreedyTextKit1 draws into a `Canvas`, which `.animation` can't interpolate: a text-color
  // transition (§17.3) draws with SwiftUI's `Text`.
  if PerfFlags.precomputedTreeAndAbi
    && !colorAnimated
    && !isParentButton
    && !userSelectable
    && !hasLocale
    && !node.isNoWrapText(vp: vp)
  {
    let mayBeInvalidated = (flags & RENDER_FLAG_MAY_BE_INVALIDATED) != 0
    let revision: Int64 = mayBeInvalidated ? c_upb_tree_revision(vp) : 0
    GreedyTextKit1TextNode(
      node: node,
      vp: vp,
      flags: flags,
      revision: revision,
      viewportState: viewportState,
      stateStore: stateStore,
      layoutDirection: layoutDirection,
      colorOverride: colorOverride,
      interaction: interaction,
      speechLanguage: speechLanguage
    )
  } else {
    let resolvedInteraction = resolvedAetherInteractionText(
      interaction, for: node, vp: vp, viewportState: viewportState)
    let effectiveColorOverride = resolvedInteraction?.color ?? colorOverride
    let textShadows =
      resolvedInteraction?.textShadows
      ?? ((flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0
        ? node.textShadowsList(vp: vp, viewportState: viewportState) : [])
    renderSwiftUITextFallbackNode(
      node: node,
      vp: vp,
      flags: flags,
      viewportState: viewportState,
      stateStore: stateStore,
      layoutDirection: layoutDirection,
      resolvedInteraction: resolvedInteraction,
      effectiveColorOverride: effectiveColorOverride,
      userSelectable: userSelectable,
      textShadows: textShadows,
      speechLanguage: speechLanguage
    )
  }
}

private struct GreedyTextKit1TextNode: View {
  let node: UpbNode
  let vp: Int64
  let flags: UInt64
  let revision: Int64
  let viewportState: AetherHostState
  let stateStore: StateStore
  let layoutDirection: LayoutDirection
  let colorOverride: Color?
  let interaction: InteractionText?
  let speechLanguage: String?

  @ViewBuilder
  private func canvasBody(
    state: FastTextState,
    isHeadingOnly: Bool,
    spokenLabel: String
  ) -> some View {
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
      .accessibilityLabel(aetherSpokenText(spokenLabel, language: speechLanguage))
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
      .accessibilityLabel(aetherSpokenText(spokenLabel, language: speechLanguage))
    }
  }

  @ViewBuilder
  var body: some View {
    let resolvedInteraction = resolvedAetherInteractionText(
      interaction, for: node, vp: vp, viewportState: viewportState)
    let effectiveColorOverride = resolvedInteraction?.color ?? colorOverride
    let textShadows =
      resolvedInteraction?.textShadows
      ?? ((flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0
        ? node.textShadowsList(vp: vp, viewportState: viewportState) : [])
    let model = RichTextModel.build(
      node: node,
      vp: vp,
      viewportState: viewportState,
      layoutDirection: layoutDirection,
      colorOverride: effectiveColorOverride,
      interaction: interaction,
      stateStore: stateStore,
      flags: flags,
      isDark: upbColorSchemeIsDark(),
      stripSingleShadow: true
    )
    let maxLines: Int32 = model.maxLines > 0 ? Int32(clamping: model.maxLines) : Int32.max
    let isHeadingOnly =
      (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) == 0
      && (node.packedTypography(vp: vp).1 & TYPO_FLAG_A11Y_HEADING_ONLY) != 0
    let spokenLabel = model.text.string
    let state = FastTextState(
      vp: vp,
      handle: node.handle,
      revision: revision,
      typoLo: 0,
      typoHi: 0,
      maxLines: maxLines,
      letterSpacingSp: .nan,
      isRtl: layoutDirection == .rightToLeft,
      viewportState: viewportState,
      interaction: nil,
      prebuiltFallbackModel: model
    )
    if let shadow = textShadows.first {
      let main = canvasBody(state: state, isHeadingOnly: isHeadingOnly, spokenLabel: spokenLabel)
        .shadow(
          color: shadow.color,
          radius: shadow.swiftUIShadowRadius,
          x: shadow.offsetX,
          y: shadow.offsetY
        )
      if textShadows.count > 1 {
        main.background(alignment: .topLeading) {
          GeometryReader { proxy in
            ZStack(alignment: .topLeading) {
              ForEach(Array(textShadows.indices.dropFirst().reversed()), id: \.self) { i in
                let extra = textShadows[i]
                let pad = abs(extra.offsetX) + abs(extra.offsetY) + extra.blurRadius * 2 + 1
                let shift = proxy.size.width + pad * 2
                canvasBody(state: state, isHeadingOnly: isHeadingOnly, spokenLabel: spokenLabel)
                  .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
                  .offset(x: -shift)
                  .shadow(
                    color: extra.color,
                    radius: extra.swiftUIShadowRadius,
                    x: extra.offsetX + shift,
                    y: extra.offsetY
                  )
                  .clipShape(Rectangle().inset(by: -pad))
              }
            }
          }
          .allowsHitTesting(false)
          .accessibilityHidden(true)
        }
      } else {
        main
      }
    } else {
      canvasBody(state: state, isHeadingOnly: isHeadingOnly, spokenLabel: spokenLabel)
    }
  }
}

private func renderSwiftUITextFallbackNode(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutDirection: LayoutDirection,
  resolvedInteraction: InteractionText?,
  effectiveColorOverride: Color?,
  userSelectable: Bool,
  textShadows: [TypedBoxShadow],
  speechLanguage: String?
) -> some View {
  let textElement: Text
  let lineSpacingVal: CGFloat
  let targetLineHeight: CGFloat
  let naturalLineHeight: CGFloat
  let targetFirstBaseline: CGFloat
  let alignment: TextAlignment
  let maxLinesVal: Int?
  let isHeadingOnly: Bool
  let spokenLabel: String
  // `text-decoration-style` of the node's underline / line-through (`TextDecorationStyle` code).
  var decorationStyle: Int32 = 0

  if (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0 && resolvedInteraction?.hasNonColor != true {
    // 14pt, the body size FastText and Android use for text with no size of its own.
    let plainLabel = node.textValueStr(vp: vp) ?? ""
    let plainUIFont = aetherResolvedUIFont(size: 14.0)
    let plain = Text(verbatim: plainLabel).font(aetherSystemFont(size: 14.0))
    textElement = effectiveColorOverride.map { plain.foregroundColor($0) } ?? plain
    spokenLabel = plainLabel
    naturalLineHeight = plainUIFont.aetherLineHeight
    targetLineHeight = ceil(14.0 * 1.4)
    targetFirstBaseline = aetherTargetFirstBaseline(
      font: plainUIFont as CTFont, targetLineHeight: targetLineHeight)
    lineSpacingVal = max(targetLineHeight - naturalLineHeight, 0.0)
    alignment = .leading
    maxLinesVal = nil
    isHeadingOnly = false
  } else if PerfFlags.precomputedTreeAndAbi {
    let (rawLo, rawHi) = node.packedTypography(vp: vp)
    let (typoLo, typoHi, _) = applyAetherInteractionTypography(
      resolvedInteraction,
      node: node,
      vp: vp,
      typoLo: rawLo,
      typoHi: rawHi,
      defaultFontSize: 14.0,
      viewportState: viewportState
    )
    isHeadingOnly = (typoHi & TYPO_FLAG_A11Y_HEADING_ONLY) != 0
    let hasSpansOrCoalesced = (typoHi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0
    let hasMaxLinesOrLetterSpacing = (typoHi & TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) != 0

    let rawTextVal = node.textValueStr(vp: vp) ?? ""
    let defaultTextVal =
      hasSpansOrCoalesced
      ? (node.coalescedText(vp: vp) ?? rawTextVal)
      : rawTextVal
    let label =
      (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0
      ? (renderedBindingValue(
        firstOf: ["value", "text"], of: node, stateStore: stateStore,
        coreValueFallback: true) ?? defaultTextVal)
      : defaultTextVal
    let txCode = Int32((typoHi >> TYPO_HI_TEXT_TRANSFORM_SHIFT) & TYPO_HI_TEXT_TRANSFORM_MASK)
    let transformedLabel: String = {
      switch txCode {
      case 1: return label.uppercased()
      case 2: return label.lowercased()
      case 3: return capitalizeWords(label)
      default: return label
      }
    }()

    let tdCode = (typoHi >> TYPO_HI_TEXT_DECORATION_SHIFT) & TYPO_HI_TEXT_DECORATION_MASK
    let isUnderline = tdCode == 1
    let isLineThrough = tdCode == 2
    if isUnderline || isLineThrough {
      decorationStyle =
        resolvedInteraction?.decorationStyleCode
        ?? node.layoutStyleTextStyleDecorationStyle(vp: vp)
    }

    maxLinesVal = hasMaxLinesOrLetterSpacing ? node.maxLinesVal(vp: vp) : nil

    let fw = (typoHi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK
    let typedWeight: Font.Weight? = {
      guard fw > 0 else { return nil }
      switch fw {
      case 700...: return .bold
      case 600..<700: return .semibold
      case 500..<600: return .medium
      case ..<400: return .light
      default: return .regular
      }
    }()

    // 14pt, the body size FastText and Android use for text with no (resolved) size of its own.
    let inheritedFontSize: CGFloat = 14.0
    let fsKind = (typoHi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK
    let fsBits = UInt32(truncatingIfNeeded: typoLo)
    let typedSize: CGFloat? = {
      switch fsKind {
      case 1:
        return CGFloat(Float(bitPattern: fsBits))
      case 2:
        return CGFloat(Float(bitPattern: fsBits)) * inheritedFontSize
      case 3:
        return node.resolvedFontSizeVal(vp: vp, viewportState: viewportState)?.resolved(
          fontSize: inheritedFontSize)
      default:
        return nil
      }
    }()

    let ffCode = (typoHi >> TYPO_HI_FONT_FAMILY_SHIFT) & TYPO_HI_FONT_FAMILY_MASK
    let typedDesign: Font.Design? = {
      switch ffCode {
      case 1: return .default
      case 2: return .serif
      case 3: return .monospaced
      case 4: return .rounded
      default: return nil
      }
    }()

    let baseItalic = ((typoHi >> TYPO_HI_FONT_STYLE_SHIFT) & TYPO_HI_FONT_STYLE_MASK) == 2
    let fontSize: CGFloat = typedSize ?? inheritedFontSize
    let namedUIFont: PlatformFont? =
      ffCode == TYPO_FONT_FAMILY_NAMED
      ? namedFamilyUIFont(
        node: node, vp: vp, size: fontSize, weight: typedWeight, italic: baseItalic,
        cssOverride: resolvedInteraction?.fontFamilyCss)
      : nil
    let resolvedUIFont: PlatformFont =
      namedUIFont
      ?? aetherResolvedUIFont(
        size: fontSize, weight: typedWeight, design: typedDesign, italic: baseItalic)
    let font: Font =
      if let named = namedUIFont {
        Font(named as CTFont)
      } else {
        aetherSystemFont(
          size: fontSize, weight: typedWeight, design: typedDesign, italic: baseItalic)
      }
    let packedSpans = hasSpansOrCoalesced ? node.packedTextSpans(vp: vp) : []

    var element: Text
    if packedSpans.isEmpty || transformedLabel.isEmpty {
      element = Text(verbatim: transformedLabel)
    } else {
      element = Text(
        buildAetherAttributedString(
          text: transformedLabel,
          rawText: label,
          textTransformCode: txCode,
          spans: packedSpans,
          baseFontSize: fontSize,
          baseWeight: typedWeight ?? .regular,
          baseDesign: typedDesign ?? .default,
          baseItalic: baseItalic,
          cacheHandle: (flags & RENDER_FLAG_MAY_BE_INVALIDATED) == 0 ? node.handle : 0,
          cacheViewport: vp,
          cacheGeneration: c_upb_tree_generation(vp)
        )
      )
    }
    if isLineThrough {
      element = element.strikethrough(true, pattern: swiftUITextLinePattern(decorationStyle))
    }
    if isUnderline {
      element = element.underline(true, pattern: swiftUITextLinePattern(decorationStyle))
    }
    element = element.font(font)

    if let tracking = resolvedInteraction?.letterSpacing
      ?? (hasMaxLinesOrLetterSpacing
        ? node.letterSpacingVal(vp: vp, viewportState: viewportState) : nil)
    {
      element = element.tracking(tracking.resolved(fontSize: fontSize))
    }

    if baseItalic {
      element = element.italic()
    }

    let colorKind = (typoHi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK
    if let override = effectiveColorOverride {
      element = element.foregroundColor(override)
    } else if colorKind == 1 {
      element = element.foregroundColor(Color(argb: UInt32(truncatingIfNeeded: typoLo >> 32)))
    } else if colorKind == 2,
      let typedColor = node.textColorVal(vp: vp, viewportState: viewportState)
    {
      element = element.foregroundColor(typedColor)
    }
    textElement = element
    spokenLabel = transformedLabel

    let taCode = (typoHi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK
    alignment = resolveSwiftUITextAlignmentCode(taCode, layoutDirection: layoutDirection)

    let lhKind = (typoHi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK
    let lhBits = UInt32(truncatingIfNeeded: typoHi)
    let lineBoxHeight: CGFloat = {
      switch lhKind {
      case 1:
        return CGFloat(Float(bitPattern: lhBits))
      case 2:
        return CGFloat(Float(bitPattern: lhBits)) * fontSize
      case 3:
        return node.lineHeightVal(vp: vp, viewportState: viewportState)?.resolved(
          fontSize: fontSize) ?? (fontSize * 1.4)
      default:
        return fontSize * 1.4
      }
    }()
    naturalLineHeight = resolvedUIFont.aetherLineHeight
    targetLineHeight = ceil(lineBoxHeight)
    targetFirstBaseline = aetherTargetFirstBaseline(
      font: resolvedUIFont as CTFont, targetLineHeight: targetLineHeight)
    lineSpacingVal = max(targetLineHeight - naturalLineHeight, 0.0)
  } else {
    isHeadingOnly = false
    let hasTextStyle = (flags & STYLE_MASK_TEXT_STYLE) != 0
    let hasSemanticTypo = (flags & RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0
    let hasAnyTypo = hasTextStyle || hasSemanticTypo
    let hasExtrasFlag = (flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0
    let hasTextExtras = hasTextStyle || hasExtrasFlag
    let hasTextExtrasOrSemantic = hasTextExtras || hasSemanticTypo

    let rawTextVal = node.textValueStr(vp: vp) ?? ""
    let defaultTextVal =
      hasExtrasFlag
      ? (node.coalescedText(vp: vp) ?? rawTextVal)
      : rawTextVal
    // `value` is canonical, `text` the legacy spelling. Bare reads, constants and expressions
    // are all resolved (and memoised) by `renderedBindingValue`; an empty
    // result falls back to the authored text, as it always did.
    let label =
      (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0
      ? (renderedBindingValue(
        firstOf: ["value", "text"], of: node, stateStore: stateStore,
        coreValueFallback: true) ?? defaultTextVal)
      : defaultTextVal
    let txCode: Int32 =
      resolvedInteraction?.textTransformCode
      ?? (hasTextExtras ? node.textTransformCode(vp: vp) : 0)
    let transformedLabel: String = {
      guard txCode != 0 else { return label }
      switch TextTransform(rawValue: Int32(txCode)) {
      case .uppercase: return label.uppercased()
      case .lowercase: return label.lowercased()
      case .capitalize: return capitalizeWords(label)
      default: return label
      }
    }()

    let tdCode: Int32 =
      resolvedInteraction?.textDecorationCode
      ?? (hasTextExtrasOrSemantic ? node.resolvedTextDecorationCode(vp: vp) : 0)
    let textDecoration: TextDecoration? =
      tdCode != 0 ? TextDecoration(rawValue: tdCode) : nil
    let isUnderline = textDecoration == .underline
    let isLineThrough = textDecoration == .lineThrough
    if isUnderline || isLineThrough {
      decorationStyle =
        resolvedInteraction?.decorationStyleCode
        ?? node.layoutStyleTextStyleDecorationStyle(vp: vp)
    }

    maxLinesVal = hasTextExtras ? node.maxLinesVal(vp: vp) : nil

    let typedWeight: Font.Weight? = {
      if let fw = resolvedInteraction?.fontWeightCss {
        switch fw {
        case 700...: return .bold
        case 600..<700: return .semibold
        case 500..<600: return .medium
        case ..<400: return .light
        default: return .regular
        }
      }
      return hasAnyTypo ? node.resolvedFontWeight(vp: vp) : nil
    }()
    // 14pt, the body size FastText and Android use for text with no (resolved) size of its own.
    let inheritedFontSize: CGFloat = 14.0
    let typedSize =
      (resolvedInteraction?.fontSize
      ?? (hasAnyTypo
        ? node.resolvedFontSizeVal(vp: vp, viewportState: viewportState) : nil))?
      .resolved(
        fontSize: inheritedFontSize)
    let typedDesign: Font.Design? = {
      if let ff = resolvedInteraction?.fontFamilyCss, let d = fontFamilyFromCss(ff) {
        return d
      }
      return hasTextExtrasOrSemantic ? node.resolvedFontDesign(vp: vp) : nil
    }()

    let baseItalic: Bool = {
      if let fs = resolvedInteraction?.fontStyleCode {
        return fs == 2
      }
      return hasTextExtrasOrSemantic && node.resolvedIsItalic(vp: vp) == true
    }()
    let fontSize: CGFloat = typedSize ?? inheritedFontSize
    let namedUIFont: PlatformFont? =
      (hasTextExtrasOrSemantic || resolvedInteraction?.fontFamilyCss != nil)
      ? namedFamilyUIFont(
        node: node, vp: vp, size: fontSize, weight: typedWeight, italic: baseItalic,
        cssOverride: resolvedInteraction?.fontFamilyCss)
      : nil
    let resolvedUIFont: PlatformFont =
      namedUIFont
      ?? aetherResolvedUIFont(
        size: fontSize, weight: typedWeight, design: typedDesign, italic: baseItalic)
    let font: Font =
      if let named = namedUIFont {
        Font(named as CTFont)
      } else {
        aetherSystemFont(
          size: fontSize, weight: typedWeight, design: typedDesign, italic: baseItalic)
      }
    let packedSpans = hasExtrasFlag ? node.packedTextSpans(vp: vp) : []

    // `Text(verbatim:)`, not `Text(AttributedString(label))`: both render the string literally
    // (no markdown, no localization lookup), but the attributed path allocates and walks an
    // attribute run container per node per body evaluation -- about a quarter of the re-render
    // cost of a text-heavy screen in the render-cost ablation. We only construct an
    // `AttributedString` when the node actually carries character-range `packedSpans`.
    var element: Text
    if packedSpans.isEmpty || transformedLabel.isEmpty {
      element = Text(verbatim: transformedLabel)
    } else {
      element = Text(
        buildAetherAttributedString(
          text: transformedLabel,
          rawText: label,
          textTransformCode: txCode,
          spans: packedSpans,
          baseFontSize: fontSize,
          baseWeight: typedWeight ?? .regular,
          baseDesign: typedDesign ?? .default,
          baseItalic: baseItalic
        )
      )
    }
    if isLineThrough {
      element = element.strikethrough(true, pattern: swiftUITextLinePattern(decorationStyle))
    }
    if isUnderline {
      element = element.underline(true, pattern: swiftUITextLinePattern(decorationStyle))
    }
    element = element.font(font)

    if let tracking = resolvedInteraction?.letterSpacing
      ?? (hasTextExtras ? node.letterSpacingVal(vp: vp, viewportState: viewportState) : nil)
    {
      element = element.tracking(tracking.resolved(fontSize: fontSize))
    }

    if baseItalic {
      element = element.italic()
    }

    if let override = effectiveColorOverride {
      element = element.foregroundColor(override)
    } else if hasTextStyle,
      let typedColor = node.textColorVal(vp: vp, viewportState: viewportState)
    {
      element = element.foregroundColor(typedColor)
    }
    textElement = element
    spokenLabel = transformedLabel

    let effectiveAlign =
      resolvedInteraction?.textAlign ?? (hasTextStyle ? node.textAlignVal(vp: vp) : nil)
    alignment =
      effectiveAlign != nil
      ? resolveSwiftUITextAlignment(effectiveAlign, layoutDirection: layoutDirection)
      : .leading

    let lineBoxHeight =
      (resolvedInteraction?.lineHeight
      ?? (hasTextStyle ? node.lineHeightVal(vp: vp, viewportState: viewportState) : nil))?
      .resolved(fontSize: fontSize)
      ?? (fontSize * 1.4)
    naturalLineHeight = resolvedUIFont.aetherLineHeight
    targetLineHeight = ceil(lineBoxHeight)
    targetFirstBaseline = aetherTargetFirstBaseline(
      font: resolvedUIFont as CTFont, targetLineHeight: targetLineHeight)
    lineSpacingVal = max(targetLineHeight - naturalLineHeight, 0.0)
  }

  let userSelectable =
    (flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0 && node.userSelectableVal(vp: vp) == true
  // A hovered / pressed `text-shadow` that reaches the node replaces its own (`[]` for `none`).
  let textShadows =
    resolvedInteraction?.textShadows
    ?? ((flags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0
      ? node.textShadowsList(vp: vp, viewportState: viewportState) : [])
  return
    textElement
    .lineSpacing(lineSpacingVal)
    .modifier(
      TextLayoutModifier(
        alignment: alignment,
        maxLines: maxLinesVal,
        isHeadingOnly: isHeadingOnly,
        targetLineHeight: targetLineHeight,
        naturalLineHeight: naturalLineHeight,
        targetFirstBaseline: targetFirstBaseline,
        userSelectable: userSelectable,
        textShadows: textShadows
      )
    )
    .modifier(SpeechLanguageModifier(language: speechLanguage, label: spokenLabel))
}

/// The SwiftUI `Text` line pattern of `TextDecorationStyle` code `style` (2 dotted, 3 dashed),
/// as the FastText and rich text paths draw it. `double` (4) and `wavy` (5) have no
/// `Text.LineStyle.Pattern`, so they stay solid here: the nearest single line, keeping the
/// SwiftUI path (and its inherited button foreground) rather than the rich path.
private func swiftUITextLinePattern(_ style: Int32) -> Text.LineStyle.Pattern {
  switch style {
  case 2: return .dot
  case 3: return .dash
  default: return .solid
  }
}

extension TypedBoxShadow {
  /// CSS `text-shadow` blur is about 2σ. SwiftUI's `.shadow(radius:)` (like `CALayer.shadowRadius`)
  /// takes about σ, so it gets half; a Core Graphics shadow blur (`NSShadow.shadowBlurRadius`, the
  /// rich-text path) takes the CSS value as is. Every text path uses these so blurs match.
  var swiftUIShadowRadius: CGFloat { blurRadius / 2.0 }
  var coreGraphicsShadowBlur: CGFloat { blurRadius }
}

private struct SwiftUITextLineBoxLayout: Layout {
  let alignment: TextAlignment
  let targetLineHeight: CGFloat
  let naturalLineHeight: CGFloat
  var targetFirstBaseline: CGFloat = 0.0

  private func resolveBoxHeight(for childHeight: CGFloat) -> CGFloat {
    guard childHeight > 0.0, targetLineHeight > 0.0 else { return childHeight }
    if naturalLineHeight > 0.0 {
      let step = max(targetLineHeight, naturalLineHeight)
      let lineSpacing = max(targetLineHeight - naturalLineHeight, 0.0)
      let lineCount = max(
        1,
        Int(((childHeight + lineSpacing) / step).rounded())
      )
      return CGFloat(lineCount) * targetLineHeight
    }
    return max(targetLineHeight, ceil(childHeight))
  }

  private func resolveBaselineOffsetY(
    dims: ViewDimensions,
    boundsHeight: CGFloat
  ) -> CGFloat {
    let firstBaseline = dims[.firstTextBaseline]
    if targetFirstBaseline > 0.0, firstBaseline > 0.0, firstBaseline.isFinite {
      return targetFirstBaseline - firstBaseline
    }
    let extraH = max(0.0, boundsHeight - dims.height)
    return extraH - floor(extraH * 0.5)
  }

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    guard let child = subviews.first else { return .zero }
    let size = child.sizeThatFits(proposal)
    return CGSize(width: size.width, height: resolveBoxHeight(for: size.height))
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    guard let child = subviews.first else { return }
    let targetW: CGFloat =
      if let pw = proposal.width, pw.isFinite, pw > bounds.width {
        pw
      } else {
        bounds.width
      }
    let childProposal = ProposedViewSize(width: targetW, height: nil)
    let dims = child.dimensions(in: childProposal)
    let extraW = max(0.0, targetW - dims.width)
    let dx: CGFloat =
      switch alignment {
      case .center: extraW * 0.5
      case .trailing: extraW
      default: 0.0
      }
    let dy = resolveBaselineOffsetY(dims: dims, boundsHeight: bounds.height)
    child.place(
      at: CGPoint(x: bounds.minX + dx, y: bounds.minY + dy),
      anchor: .topLeading,
      proposal: childProposal
    )
  }

  func explicitAlignment(
    of guide: VerticalAlignment,
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGFloat? {
    guard guide == .firstTextBaseline || guide == .lastTextBaseline,
      let child = subviews.first
    else { return nil }
    let targetW: CGFloat =
      if let pw = proposal.width, pw.isFinite, pw > bounds.width {
        pw
      } else {
        bounds.width
      }
    let childProposal = ProposedViewSize(width: targetW, height: nil)
    let dims = child.dimensions(in: childProposal)
    guard dims.height > 0.0 else { return nil }
    let dy = resolveBaselineOffsetY(dims: dims, boundsHeight: bounds.height)
    return bounds.minY + dy + dims[guide]
  }
}

private struct TextLayoutModifier: ViewModifier {
  let alignment: TextAlignment
  let maxLines: Int?
  let isHeadingOnly: Bool
  var targetLineHeight: CGFloat = 0.0
  var naturalLineHeight: CGFloat = 0.0
  var targetFirstBaseline: CGFloat = 0.0
  var userSelectable: Bool = false
  var textShadows: [TypedBoxShadow] = []

  @ViewBuilder
  private func alignedContent(content: Content) -> some View {
    if PerfFlags.mergedModifiers && alignment == .leading && maxLines == nil {
      SwiftUITextLineBoxLayout(
        alignment: alignment,
        targetLineHeight: targetLineHeight,
        naturalLineHeight: naturalLineHeight,
        targetFirstBaseline: targetFirstBaseline
      ) {
        content
      }
    } else {
      SwiftUITextLineBoxLayout(
        alignment: alignment,
        targetLineHeight: targetLineHeight,
        naturalLineHeight: naturalLineHeight,
        targetFirstBaseline: targetFirstBaseline
      ) {
        content
          .multilineTextAlignment(alignment)
          .lineLimit(maxLines)
      }
    }
  }

  @ViewBuilder
  private func baseBody(content: Content) -> some View {
    if isHeadingOnly {
      alignedContent(content: content).accessibilityAddTraits(.isHeader)
    } else {
      alignedContent(content: content)
    }
  }

  @ViewBuilder
  private func shadowedBody(content: Content) -> some View {
    if let shadow = textShadows.first {
      let main = baseBody(content: content)
        .shadow(
          color: shadow.color,
          radius: shadow.swiftUIShadowRadius,
          x: shadow.offsetX,
          y: shadow.offsetY
        )
      if textShadows.count > 1 {
        main.background(alignment: .topLeading) { extraShadowLayers(content: content) }
      } else {
        main
      }
    } else {
      baseBody(content: content)
    }
  }

  /// CSS paints every `text-shadow` layer, the first on top; `.shadow` on the text carries the
  /// first. Layers 2..n are shadow-only copies behind it: each copy's glyphs are offset left past
  /// a clip around the text while its shadow offset compensates, so only the shadow lands in place.
  private func extraShadowLayers(content: Content) -> some View {
    GeometryReader { proxy in
      ZStack(alignment: .topLeading) {
        ForEach(Array(textShadows.indices.dropFirst().reversed()), id: \.self) { i in
          let shadow = textShadows[i]
          let pad = abs(shadow.offsetX) + abs(shadow.offsetY) + shadow.blurRadius * 2 + 1
          let shift = proxy.size.width + pad * 2
          baseBody(content: content)
            .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
            .offset(x: -shift)
            .shadow(
              color: shadow.color,
              radius: shadow.swiftUIShadowRadius,
              x: shadow.offsetX + shift,
              y: shadow.offsetY
            )
            .clipShape(Rectangle().inset(by: -pad))
        }
      }
    }
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    if userSelectable {
      shadowedBody(content: content).textSelection(.enabled)
    } else {
      shadowedBody(content: content)
    }
  }
}

private struct AttributedStringCacheEntry {
  let handle: Int64
  let viewport: Int64
  let generation: Int32
  let text: String
  let spans: [AetherPackedTextSpan]
  let textTransformCode: Int32
  let baseFontSize: CGFloat
  let baseWeight: Font.Weight
  let baseDesign: Font.Design
  let baseItalic: Bool
  let attributed: AttributedString
}

/// Direct-mapped slots in `attributedStringCache`; a power of two. Sized for a feed: a few
/// screens of cards with several styled texts each (64 thrashed as soon as a list scrolled).
private let attributedStringCacheSlots = 512

private let attributedStringCacheLock = NSLock()
nonisolated(unsafe) private var attributedStringCache = [AttributedStringCacheEntry?](
  repeating: nil, count: attributedStringCacheSlots)

private func attributedStringCacheSlot(_ handle: Int64) -> Int {
  Int((handle ^ (handle >> 7) ^ (handle >> 17)) & Int64(attributedStringCacheSlots - 1))
}

internal func remapTransformedUtf16Offset(
  rawText: String,
  rawUtf16: String.UTF16View,
  rawOffset: Int,
  textTransformCode: Int32,
  transformedTotalUtf16: Int
) -> Int {
  guard textTransformCode != 0, rawOffset > 0 else {
    return min(max(rawOffset, 0), transformedTotalUtf16)
  }
  let clampedRaw = min(max(rawOffset, 0), rawUtf16.count)
  if clampedRaw >= rawUtf16.count {
    return transformedTotalUtf16
  }
  let rawIdx = rawUtf16.index(rawUtf16.startIndex, offsetBy: clampedRaw)
  let strIdx =
    rawIdx.samePosition(in: rawText)
    ?? (rawIdx > rawUtf16.startIndex
      ? rawUtf16.index(before: rawIdx).samePosition(in: rawText) : nil)
  guard let strIdx else {
    return min(clampedRaw, transformedTotalUtf16)
  }
  let prefix = String(rawText[..<strIdx])
  let transformedPrefix: String
  switch textTransformCode {
  case 1: transformedPrefix = prefix.uppercased()
  case 2: transformedPrefix = prefix.lowercased()
  case 3: transformedPrefix = capitalizeWords(prefix)
  default: transformedPrefix = prefix
  }
  return min(transformedPrefix.utf16.count, transformedTotalUtf16)
}

/// Builds an `AttributedString` from a resolved text string and its precomputed UTF-16
/// `AetherPackedTextSpan` slices.
internal func buildAetherAttributedString(
  text: String,
  rawText: String? = nil,
  textTransformCode: Int32 = 0,
  spans: [AetherPackedTextSpan],
  baseFontSize: CGFloat,
  baseWeight: Font.Weight,
  baseDesign: Font.Design,
  baseItalic: Bool,
  cacheHandle: Int64 = 0,
  cacheViewport: Int64 = 0,
  cacheGeneration: Int32 = 0
) -> AttributedString {
  // A static node's text and transform never change, while its packed spans only change if a
  // color-scheme switch restyles a themed run (`fgArgb` / `bgArgb`), so (viewport, tree
  // generation, handle, transformed text, spans, base font) identifies the result. Handles are
  // slot indices, so they repeat across viewports and across tree generations: without both, a
  // rebuilt or second viewport whose node landed on the same slot with the same text but
  // different spans would read this entry.
  if cacheHandle != 0 {
    let slot = attributedStringCacheSlot(cacheHandle)
    attributedStringCacheLock.lock()
    if let entry = attributedStringCache[slot],
      entry.handle == cacheHandle,
      entry.viewport == cacheViewport,
      entry.generation == cacheGeneration,
      entry.textTransformCode == textTransformCode,
      entry.baseFontSize == baseFontSize,
      entry.baseWeight == baseWeight,
      entry.baseDesign == baseDesign,
      entry.baseItalic == baseItalic,
      entry.text == text,
      entry.spans == spans
    {
      attributedStringCacheLock.unlock()
      return entry.attributed
    }
    attributedStringCacheLock.unlock()
  }

  var attr = AttributedString(text)
  let utf16 = text.utf16
  let totalUtf16 = utf16.count
  guard totalUtf16 > 0 else { return attr }
  let sourceRawText = rawText ?? text
  let rawUtf16 = sourceRawText.utf16
  let needsRemap = textTransformCode != 0 && !sourceRawText.isEmpty

  for span in spans {
    let clampedStart =
      needsRemap
      ? remapTransformedUtf16Offset(
        rawText: sourceRawText,
        rawUtf16: rawUtf16,
        rawOffset: span.startUtf16,
        textTransformCode: textTransformCode,
        transformedTotalUtf16: totalUtf16
      )
      : min(max(span.startUtf16, 0), totalUtf16)
    let rawEnd =
      needsRemap
      ? remapTransformedUtf16Offset(
        rawText: sourceRawText,
        rawUtf16: rawUtf16,
        rawOffset: span.endUtf16,
        textTransformCode: textTransformCode,
        transformedTotalUtf16: totalUtf16
      )
      : span.endUtf16
    let clampedEnd = min(max(rawEnd, clampedStart), totalUtf16)
    guard clampedStart < clampedEnd else { continue }

    let startUtf16Idx = utf16.index(utf16.startIndex, offsetBy: clampedStart)
    let endUtf16Idx = utf16.index(startUtf16Idx, offsetBy: clampedEnd - clampedStart)
    let resolvedStartIdx =
      startUtf16Idx.samePosition(in: text)
      ?? (startUtf16Idx > utf16.startIndex
        ? utf16.index(before: startUtf16Idx).samePosition(in: text) : nil)
    let resolvedEndIdx =
      endUtf16Idx.samePosition(in: text)
      ?? (endUtf16Idx < utf16.endIndex
        ? utf16.index(after: endUtf16Idx).samePosition(in: text) : nil)
    guard
      let startIdx = resolvedStartIdx,
      let endIdx = resolvedEndIdx,
      let attrStart = AttributedString.Index(startIdx, within: attr),
      let attrEnd = AttributedString.Index(endIdx, within: attr),
      attrStart < attrEnd
    else {
      continue
    }
    let range = attrStart..<attrEnd
    let flags = span.styleFlags

    // A link with no color of its own inherits the text's, as web's reset (`a { color:
    // inherit }`) and Android: the stylesheet's `a` rule colors links that should stand out.
    if span.fgArgb != 0 {
      attr[range].foregroundColor = Color(argb: span.fgArgb)
    }

    if span.bgArgb != 0 {
      attr[range].backgroundColor = Color(argb: span.bgArgb)
    } else if (flags & PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0 {
      attr[range].backgroundColor = Color(argb: 0x1A64_748B)
    }

    let hasFontOverride =
      span.fontSizeValue > 0
      || span.fontWeight > 0
      || (flags
        & (PACKED_TEXT_SPAN_FLAG_BOLD | PACKED_TEXT_SPAN_FLAG_ITALIC
          | PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_SMALL
          | PACKED_TEXT_SPAN_FLAG_SUB | PACKED_TEXT_SPAN_FLAG_SUP
          | PACKED_TEXT_SPAN_FLAG_CODE_PILL))
        != 0

    if hasFontOverride {
      let spanSize: CGFloat
      if span.fontSizeValue > 0 {
        spanSize = CGFloat(span.fontSizeValue)
      } else if (flags & (PACKED_TEXT_SPAN_FLAG_SUB | PACKED_TEXT_SPAN_FLAG_SUP)) != 0 {
        spanSize = baseFontSize * 0.8
      } else if (flags & PACKED_TEXT_SPAN_FLAG_SMALL) != 0 {
        spanSize = baseFontSize * 0.85
      } else if (flags & PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0 {
        spanSize = baseFontSize * 0.88
      } else {
        spanSize = baseFontSize
      }

      let spanWeight: Font.Weight
      if span.fontWeight > 0 {
        switch span.fontWeight {
        case 700...: spanWeight = .bold
        case 600..<700: spanWeight = .semibold
        case 500..<600: spanWeight = .medium
        case ..<400: spanWeight = .light
        default: spanWeight = .regular
        }
      } else if (flags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 {
        spanWeight = .bold
      } else {
        spanWeight = baseWeight
      }

      let spanDesign: Font.Design =
        (flags & (PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_CODE_PILL)) != 0
        ? .monospaced
        : baseDesign

      attr[range].font = aetherSystemFont(
        size: spanSize,
        weight: spanWeight,
        design: spanDesign,
        italic: (flags & PACKED_TEXT_SPAN_FLAG_ITALIC) != 0 || baseItalic
      )
    }

    if (flags & PACKED_TEXT_SPAN_FLAG_UNDERLINE) != 0 {
      attr[range].underlineStyle = .single
    }
    if (flags & PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0 {
      attr[range].strikethroughStyle = .single
    }
    if (flags & PACKED_TEXT_SPAN_FLAG_SUP) != 0 {
      attr[range].baselineOffset = baseFontSize * 0.25
    } else if (flags & PACKED_TEXT_SPAN_FLAG_SUB) != 0 {
      attr[range].baselineOffset = -baseFontSize * 0.2
    }
  }

  if cacheHandle != 0 {
    let slot = attributedStringCacheSlot(cacheHandle)
    let entry = AttributedStringCacheEntry(
      handle: cacheHandle,
      viewport: cacheViewport,
      generation: cacheGeneration,
      text: text,
      spans: spans,
      textTransformCode: textTransformCode,
      baseFontSize: baseFontSize,
      baseWeight: baseWeight,
      baseDesign: baseDesign,
      baseItalic: baseItalic,
      attributed: attr
    )
    attributedStringCacheLock.lock()
    attributedStringCache[slot] = entry
    attributedStringCacheLock.unlock()
  }

  return attr
}
