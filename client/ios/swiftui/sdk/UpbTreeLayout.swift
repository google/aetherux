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

public func resolveTokenKeyToCgFloat(
  _ tokenKey: String, viewportState: AetherHostState? = nil
) -> CGFloat? {
  guard !tokenKey.isEmpty else { return nil }
  let cleanToken = tokenKey.hasPrefix("--") ? String(tokenKey.dropFirst(2)) : tokenKey
  if let viewportState = viewportState {
    if let resolved = viewportState.getThemeVariable(key: tokenKey)
      ?? viewportState.getThemeVariable(key: "--\(cleanToken)")
      ?? viewportState.getThemeVariable(key: cleanToken)
    {
      return resolveThemeSize(resolved, viewportState: viewportState)
    }
  }
  let rawDp = aetherResolveDimensionTokenKey(key: tokenKey)
  if rawDp >= 0.0 {
    return CGFloat(rawDp)
  }
  let cleanDp = TokenResolver.shared.resolveSpacing(key: cleanToken, fallback: -1.0)
  if cleanDp >= 0.0 {
    return cleanDp
  }
  if cleanToken.hasPrefix("space-") {
    let numStr = cleanToken.dropFirst("space-".count)
    if let num = Double(numStr) { return CGFloat(num * 4.0) }
  }
  if cleanToken.hasPrefix("sys-spacing-") {
    let token = String(cleanToken.dropFirst("sys-spacing-".count))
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
  return nil
}

extension UpbNode {
  // MARK: - Zero-String Strongly-Typed UPB Arena Accessors
  // Reads primitives directly from the C/Rust UPB arena via C-ABI into native
  // Swift/SwiftUI types (CGFloat, Color, Double, Int, Bool, Font.Weight) with
  // zero intermediate string allocation or parsing.

  public func widthCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleWidthDp(vp: vp) { return CGFloat(layoutStyleWidthDp(vp: vp)) }
    if hasLayoutStyleWidthTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleWidthTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleWidthVw(vp: vp) {
      return CGFloat(layoutStyleWidthVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleWidthVh(vp: vp) {
      return CGFloat(layoutStyleWidthVh(vp: vp)) * aetherViewportBounds().height
    }
    if imageWidth(vp: vp) > 0 { return CGFloat(imageWidth(vp: vp)) }
    return nil
  }

  // `DimensionValue.percentage` is already a 0.0..1.0 fraction (`parse_dimension_value` divides
  // by 100, and the web SSR multiplies it back by 100 to emit `%`). Dividing again here made
  // `width: 70%` resolve to 0.7% of the parent.
  public func widthFraction(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleWidthPercentage(vp: vp) {
      return min(max(CGFloat(layoutStyleWidthPercentage(vp: vp)), 0.0), 1.0)
    }
    return nil
  }

  public func heightCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleHeightDp(vp: vp) { return CGFloat(layoutStyleHeightDp(vp: vp)) }
    if hasLayoutStyleHeightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleHeightTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleHeightVw(vp: vp) {
      return CGFloat(layoutStyleHeightVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleHeightVh(vp: vp) {
      return CGFloat(layoutStyleHeightVh(vp: vp)) * aetherViewportBounds().height
    }
    if imageHeight(vp: vp) > 0 { return CGFloat(imageHeight(vp: vp)) }
    return nil
  }

  public func heightFraction(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleHeightPercentage(vp: vp) {
      return min(max(CGFloat(layoutStyleHeightPercentage(vp: vp)), 0.0), 1.0)
    }
    return nil
  }

  public func minWidthCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMinWidthDp(vp: vp) { return CGFloat(layoutStyleMinWidthDp(vp: vp)) }
    if hasLayoutStyleMinWidthTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMinWidthTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMinWidthVw(vp: vp) {
      return CGFloat(layoutStyleMinWidthVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleMinWidthVh(vp: vp) {
      return CGFloat(layoutStyleMinWidthVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func maxWidthCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMaxWidthDp(vp: vp) { return CGFloat(layoutStyleMaxWidthDp(vp: vp)) }
    if hasLayoutStyleMaxWidthTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMaxWidthTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMaxWidthVw(vp: vp) {
      return CGFloat(layoutStyleMaxWidthVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleMaxWidthVh(vp: vp) {
      return CGFloat(layoutStyleMaxWidthVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func minHeightCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMinHeightDp(vp: vp) { return CGFloat(layoutStyleMinHeightDp(vp: vp)) }
    if hasLayoutStyleMinHeightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMinHeightTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMinHeightVw(vp: vp) {
      return CGFloat(layoutStyleMinHeightVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleMinHeightVh(vp: vp) {
      return CGFloat(layoutStyleMinHeightVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func maxHeightCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMaxHeightDp(vp: vp) { return CGFloat(layoutStyleMaxHeightDp(vp: vp)) }
    if hasLayoutStyleMaxHeightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMaxHeightTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMaxHeightVw(vp: vp) {
      return CGFloat(layoutStyleMaxHeightVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleMaxHeightVh(vp: vp) {
      return CGFloat(layoutStyleMaxHeightVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func labelStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let s = label(vp: vp)
    return s.isEmpty ? nil : s
  }

  public func sandboxStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    let s = sandbox(vp: vp)
    return s.isEmpty ? nil : s
  }

  public func zIndexVal(vp: Int64) -> Double? {
    guard isValid, hasLayoutStyleZIndex(vp: vp) else { return nil }
    return Double(layoutStyleZIndex(vp: vp))
  }

  /// CSS `z-index` as the SwiftUI `.zIndex` a parent applies to this child: siblings draw and
  /// hit-test in `(z-index, DOM order)` order (every non-zero `z-index` forms a stacking context,
  /// applied per parent as Flutter and Compose do). 0 when unset; gated on the render flag so the
  /// common case reads no style.
  public func stackingZIndex(vp: Int64) -> Double {
    guard isValid, (renderFlags(vp: vp) & RENDER_FLAG_HAS_Z_INDEX) != 0 else { return 0 }
    return zIndexVal(vp: vp) ?? 0
  }

  public func accentColorVal(vp: Int64, viewportState: AetherHostState? = nil) -> Color? {
    guard isValid else { return nil }
    if hasLayoutStyleAccentColorArgb(vp: vp) {
      return Color(argb: UInt32(bitPattern: layoutStyleAccentColorArgb(vp: vp)))
    }
    if hasLayoutStyleAccentColorTokenKey(vp: vp) {
      if let c = resolveTokenKeyToColor(
        layoutStyleAccentColorTokenKey(vp: vp), viewportState: viewportState)
      {
        return c
      }
    }
    return nil
  }

  public func imageTintVal(vp: Int64, viewportState: AetherHostState? = nil) -> Color? {
    guard isValid else { return nil }
    if hasLayoutStyleImageTintArgb(vp: vp) {
      return Color(argb: UInt32(bitPattern: layoutStyleImageTintArgb(vp: vp)))
    }
    if hasLayoutStyleImageTintTokenKey(vp: vp) {
      if let c = resolveTokenKeyToColor(
        layoutStyleImageTintTokenKey(vp: vp), viewportState: viewportState)
      {
        return c
      }
    }
    return nil
  }

  public struct TypedTouchFeedbackInfo: Equatable {
    public let enabled: Bool?
    public let color: Color?
    public let cornerRadius: CGFloat?
    public let radius: CGFloat?
    public let clipToView: Bool?
  }

  public func touchFeedbackVal(vp: Int64, viewportState: AetherHostState? = nil)
    -> TypedTouchFeedbackInfo?
  {
    guard isValid else { return nil }
    let enabled: Bool? =
      hasLayoutStyleTouchFeedbackEnabled(vp: vp)
      ? layoutStyleTouchFeedbackEnabled(vp: vp) : nil
    let color: Color? = {
      if hasLayoutStyleTouchFeedbackColorArgb(vp: vp) {
        return Color(argb: UInt32(bitPattern: layoutStyleTouchFeedbackColorArgb(vp: vp)))
      }
      if hasLayoutStyleTouchFeedbackColorTokenKey(vp: vp) {
        return resolveTokenKeyToColor(
          layoutStyleTouchFeedbackColorTokenKey(vp: vp), viewportState: viewportState)
      }
      return nil
    }()
    let cornerRadius: CGFloat? = {
      if hasLayoutStyleTouchFeedbackCornerRadiusDp(vp: vp) {
        return CGFloat(layoutStyleTouchFeedbackCornerRadiusDp(vp: vp))
      }
      if hasLayoutStyleTouchFeedbackCornerRadiusTokenKey(vp: vp) {
        return resolveTokenKeyToCgFloat(
          layoutStyleTouchFeedbackCornerRadiusTokenKey(vp: vp), viewportState: viewportState)
      }
      return nil
    }()
    let radius: CGFloat? = {
      if hasLayoutStyleTouchFeedbackRadiusDp(vp: vp) {
        return CGFloat(layoutStyleTouchFeedbackRadiusDp(vp: vp))
      }
      if hasLayoutStyleTouchFeedbackRadiusTokenKey(vp: vp) {
        return resolveTokenKeyToCgFloat(
          layoutStyleTouchFeedbackRadiusTokenKey(vp: vp), viewportState: viewportState)
      }
      return nil
    }()
    let clipToView: Bool? =
      hasLayoutStyleTouchFeedbackClipToView(vp: vp)
      ? layoutStyleTouchFeedbackClipToView(vp: vp) : nil
    if enabled == nil && color == nil && cornerRadius == nil && radius == nil && clipToView == nil {
      return nil
    }
    return TypedTouchFeedbackInfo(
      enabled: enabled,
      color: color,
      cornerRadius: cornerRadius,
      radius: radius,
      clipToView: clipToView
    )
  }

  private func resolveHitSlopEdge(
    hasDp: Bool,
    dp: () -> Float,
    hasToken: Bool,
    token: () -> String,
    viewportState: AetherHostState?
  ) -> CGFloat? {
    if hasDp { return max(0, CGFloat(dp())) }
    if hasToken {
      return resolveTokenKeyToCgFloat(token(), viewportState: viewportState).map { max(0, $0) }
    }
    return nil
  }

  public func hitSlopInsets(
    vp: Int64,
    viewportState: AetherHostState? = nil,
    layoutDirection: LayoutDirection = .leftToRight
  ) -> EdgeInsets? {
    guard isValid else { return nil }
    let top = resolveHitSlopEdge(
      hasDp: hasLayoutStyleHitSlopTopDp(vp: vp),
      dp: { layoutStyleHitSlopTopDp(vp: vp) },
      hasToken: hasLayoutStyleHitSlopTopTokenKey(vp: vp),
      token: { layoutStyleHitSlopTopTokenKey(vp: vp) },
      viewportState: viewportState
    )
    let bottom = resolveHitSlopEdge(
      hasDp: hasLayoutStyleHitSlopBottomDp(vp: vp),
      dp: { layoutStyleHitSlopBottomDp(vp: vp) },
      hasToken: hasLayoutStyleHitSlopBottomTokenKey(vp: vp),
      token: { layoutStyleHitSlopBottomTokenKey(vp: vp) },
      viewportState: viewportState
    )
    let left = resolveHitSlopEdge(
      hasDp: hasLayoutStyleHitSlopLeftDp(vp: vp),
      dp: { layoutStyleHitSlopLeftDp(vp: vp) },
      hasToken: hasLayoutStyleHitSlopLeftTokenKey(vp: vp),
      token: { layoutStyleHitSlopLeftTokenKey(vp: vp) },
      viewportState: viewportState
    )
    let right = resolveHitSlopEdge(
      hasDp: hasLayoutStyleHitSlopRightDp(vp: vp),
      dp: { layoutStyleHitSlopRightDp(vp: vp) },
      hasToken: hasLayoutStyleHitSlopRightTokenKey(vp: vp),
      token: { layoutStyleHitSlopRightTokenKey(vp: vp) },
      viewportState: viewportState
    )
    let start = resolveHitSlopEdge(
      hasDp: hasLayoutStyleHitSlopStartDp(vp: vp),
      dp: { layoutStyleHitSlopStartDp(vp: vp) },
      hasToken: hasLayoutStyleHitSlopStartTokenKey(vp: vp),
      token: { layoutStyleHitSlopStartTokenKey(vp: vp) },
      viewportState: viewportState
    )
    let end = resolveHitSlopEdge(
      hasDp: hasLayoutStyleHitSlopEndDp(vp: vp),
      dp: { layoutStyleHitSlopEndDp(vp: vp) },
      hasToken: hasLayoutStyleHitSlopEndTokenKey(vp: vp),
      token: { layoutStyleHitSlopEndTokenKey(vp: vp) },
      viewportState: viewportState
    )
    if top == nil && bottom == nil && left == nil && right == nil && start == nil && end == nil {
      return nil
    }
    let isRtl = layoutDirection == .rightToLeft
    let leading = start ?? (isRtl ? right : left) ?? 0
    let trailing = end ?? (isRtl ? left : right) ?? 0
    return EdgeInsets(
      top: top ?? 0,
      leading: leading,
      bottom: bottom ?? 0,
      trailing: trailing
    )
  }

  /// The fractional part of `transform-origin`; absolute lengths are in
  /// `transformOrigin(vp:)`'s `offset`.
  public func transformOriginUnitPoint(vp: Int64) -> UnitPoint? {
    transformOrigin(vp: vp)?.unit
  }

  /// CSS `transform-origin` (2D): one or two keyword / `%` / length components
  /// (a third, `z`, is ignored), keywords in either order. Each axis is a
  /// fraction of the box plus an absolute offset in points, so `0 0`, `12px`
  /// and `30%` all resolve. Unparseable input is the default centre, as an
  /// invalid declaration is in CSS.
  public func transformOrigin(vp: Int64) -> TransformOrigin? {
    guard isValid else { return nil }
    return TransformOrigin.parse(layoutStyleTransformOrigin(vp: vp))
  }

  // `percentage` arms of min/max width/height, previously dropped entirely so
  // `min-width: 50%` was silently ignored. Already a 0..1 fraction; CSS resolves
  // it against the containing block, which here is the incoming parent size.
  public func minWidthFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleMinWidthPercentage(vp: vp) else { return nil }
    return min(max(CGFloat(layoutStyleMinWidthPercentage(vp: vp)), 0.0), 1.0)
  }

  public func maxWidthFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleMaxWidthPercentage(vp: vp) else { return nil }
    return min(max(CGFloat(layoutStyleMaxWidthPercentage(vp: vp)), 0.0), 1.0)
  }

  public func minHeightFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleMinHeightPercentage(vp: vp) else { return nil }
    return min(max(CGFloat(layoutStyleMinHeightPercentage(vp: vp)), 0.0), 1.0)
  }

  public func maxHeightFraction(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleMaxHeightPercentage(vp: vp) else { return nil }
    return min(max(CGFloat(layoutStyleMaxHeightPercentage(vp: vp)), 0.0), 1.0)
  }

  public func paddingLeftCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStylePaddingLeftDp(vp: vp) { return CGFloat(layoutStylePaddingLeftDp(vp: vp)) }
    if hasLayoutStylePaddingLeftTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStylePaddingLeftTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStylePaddingLeftPercentage(vp: vp) {
      return CGFloat(layoutStylePaddingLeftPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func paddingTopCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStylePaddingTopDp(vp: vp) { return CGFloat(layoutStylePaddingTopDp(vp: vp)) }
    if hasLayoutStylePaddingTopTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStylePaddingTopTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStylePaddingTopPercentage(vp: vp) {
      return CGFloat(layoutStylePaddingTopPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func paddingRightCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStylePaddingRightDp(vp: vp) { return CGFloat(layoutStylePaddingRightDp(vp: vp)) }
    if hasLayoutStylePaddingRightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStylePaddingRightTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStylePaddingRightPercentage(vp: vp) {
      return CGFloat(layoutStylePaddingRightPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func paddingBottomCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStylePaddingBottomDp(vp: vp) { return CGFloat(layoutStylePaddingBottomDp(vp: vp)) }
    if hasLayoutStylePaddingBottomTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStylePaddingBottomTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStylePaddingBottomPercentage(vp: vp) {
      return CGFloat(layoutStylePaddingBottomPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func paddingStartCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStylePaddingStartDp(vp: vp) { return CGFloat(layoutStylePaddingStartDp(vp: vp)) }
    if hasLayoutStylePaddingStartTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStylePaddingStartTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStylePaddingStartPercentage(vp: vp) {
      return CGFloat(layoutStylePaddingStartPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func paddingEndCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStylePaddingEndDp(vp: vp) { return CGFloat(layoutStylePaddingEndDp(vp: vp)) }
    if hasLayoutStylePaddingEndTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStylePaddingEndTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStylePaddingEndPercentage(vp: vp) {
      return CGFloat(layoutStylePaddingEndPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  /// Which margin edges are the `auto` keyword (`DimensionValue.auto`), as leading/top/trailing/
  /// bottom. Like `resolveNodeInsets`, a set logical `start`/`end` wins over `left`/`right`. Their
  /// length reads as `nil` (0); `FlexStackLayout` hands them the free space (CSS Flexbox
  /// §8.1).
  public func marginAutoEdges(
    vp: Int64, layoutDirection: LayoutDirection = .leftToRight
  ) -> (left: Bool, top: Bool, right: Bool, bottom: Bool) {
    guard isValid else { return (false, false, false, false) }
    let isRtl = layoutDirection == .rightToLeft
    let startAuto = hasLayoutStyleMarginStartAuto(vp: vp)
    let endAuto = hasLayoutStyleMarginEndAuto(vp: vp)
    let leftAuto = hasLayoutStyleMarginLeftAuto(vp: vp)
    let rightAuto = hasLayoutStyleMarginRightAuto(vp: vp)
    let leading =
      startAuto || marginStartCgFloat(vp: vp) != nil
      ? startAuto : (isRtl ? rightAuto : leftAuto)
    let trailing =
      endAuto || marginEndCgFloat(vp: vp) != nil
      ? endAuto : (isRtl ? leftAuto : rightAuto)
    return (
      leading, hasLayoutStyleMarginTopAuto(vp: vp), trailing, hasLayoutStyleMarginBottomAuto(vp: vp)
    )
  }

  public func marginLeftCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMarginLeftDp(vp: vp) { return CGFloat(layoutStyleMarginLeftDp(vp: vp)) }
    if hasLayoutStyleMarginLeftTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMarginLeftTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMarginLeftPercentage(vp: vp) {
      return CGFloat(layoutStyleMarginLeftPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func marginTopCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMarginTopDp(vp: vp) { return CGFloat(layoutStyleMarginTopDp(vp: vp)) }
    if hasLayoutStyleMarginTopTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMarginTopTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMarginTopPercentage(vp: vp) {
      return CGFloat(layoutStyleMarginTopPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func marginRightCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMarginRightDp(vp: vp) { return CGFloat(layoutStyleMarginRightDp(vp: vp)) }
    if hasLayoutStyleMarginRightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMarginRightTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMarginRightPercentage(vp: vp) {
      return CGFloat(layoutStyleMarginRightPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func marginBottomCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMarginBottomDp(vp: vp) { return CGFloat(layoutStyleMarginBottomDp(vp: vp)) }
    if hasLayoutStyleMarginBottomTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMarginBottomTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMarginBottomPercentage(vp: vp) {
      return CGFloat(layoutStyleMarginBottomPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func marginStartCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMarginStartDp(vp: vp) { return CGFloat(layoutStyleMarginStartDp(vp: vp)) }
    if hasLayoutStyleMarginStartTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMarginStartTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMarginStartPercentage(vp: vp) {
      return CGFloat(layoutStyleMarginStartPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func marginEndCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleMarginEndDp(vp: vp) { return CGFloat(layoutStyleMarginEndDp(vp: vp)) }
    if hasLayoutStyleMarginEndTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleMarginEndTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleMarginEndPercentage(vp: vp) {
      return CGFloat(layoutStyleMarginEndPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    return nil
  }

  public func gapCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleGapDp(vp: vp) { return CGFloat(layoutStyleGapDp(vp: vp)) }
    if hasLayoutStyleGapTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(layoutStyleGapTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleGapPercentage(vp: vp) {
      return CGFloat(layoutStyleGapPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    if hasLayoutStyleGapVw(vp: vp) {
      return CGFloat(layoutStyleGapVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleGapVh(vp: vp) {
      return CGFloat(layoutStyleGapVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func rowGapCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleRowGapDp(vp: vp) { return CGFloat(layoutStyleRowGapDp(vp: vp)) }
    if hasLayoutStyleRowGapTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleRowGapTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleRowGapPercentage(vp: vp) {
      return CGFloat(layoutStyleRowGapPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().height)
    }
    if hasLayoutStyleRowGapVw(vp: vp) {
      return CGFloat(layoutStyleRowGapVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleRowGapVh(vp: vp) {
      return CGFloat(layoutStyleRowGapVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func columnGapCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, parentSize: CGFloat? = nil
  ) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleColumnGapDp(vp: vp) { return CGFloat(layoutStyleColumnGapDp(vp: vp)) }
    if hasLayoutStyleColumnGapTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleColumnGapTokenKey(vp: vp), viewportState: viewportState)
    }
    if hasLayoutStyleColumnGapPercentage(vp: vp) {
      return CGFloat(layoutStyleColumnGapPercentage(vp: vp))
        * (parentSize ?? aetherViewportBounds().width)
    }
    if hasLayoutStyleColumnGapVw(vp: vp) {
      return CGFloat(layoutStyleColumnGapVw(vp: vp)) * aetherViewportBounds().width
    }
    if hasLayoutStyleColumnGapVh(vp: vp) {
      return CGFloat(layoutStyleColumnGapVh(vp: vp)) * aetherViewportBounds().height
    }
    return nil
  }

  public func flexBasisCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleFlexBasisDp(vp: vp) {
      return max(0.0, CGFloat(layoutStyleFlexBasisDp(vp: vp)))
    }
    if hasLayoutStyleFlexBasisTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleFlexBasisTokenKey(vp: vp), viewportState: viewportState
      )
      .map { max(0.0, $0) }
    }
    if hasLayoutStyleFlexBasisVw(vp: vp) {
      return max(0.0, CGFloat(layoutStyleFlexBasisVw(vp: vp)) * aetherViewportBounds().width)
    }
    if hasLayoutStyleFlexBasisVh(vp: vp) {
      return max(0.0, CGFloat(layoutStyleFlexBasisVh(vp: vp)) * aetherViewportBounds().height)
    }
    return nil
  }

  public func flexBasisFraction(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleFlexBasisPercentage(vp: vp) {
      return max(0.0, CGFloat(layoutStyleFlexBasisPercentage(vp: vp)))
    }
    return nil
  }

  /// Typed `LayoutStyle.layout_direction`. Web emits `dir="ltr"` / `dir="rtl"` / `dir="auto"`
  /// on the element and the attribute inherits, so the canvas pushes it into
  /// `EnvironmentValues.layoutDirection` for the whole subtree.
  /// `LAYOUT_DIRECTION_UNSPECIFIED` returns `nil` (inherit).
  /// `LAYOUT_DIRECTION_AUTO` (3) resolves from the first strong directional character
  /// in the node's text or descendants (UAX #9 P2/P3), defaulting to `.leftToRight`.
  public func layoutDirectionVal(vp: Int64) -> LayoutDirection? {
    guard isValid else { return nil }
    switch layoutStyleLayoutDirection(vp: vp) {
    case 1: return .leftToRight
    case 2: return .rightToLeft
    case 3: return resolveAutoLayoutDirection(vp: vp)
    default: return nil
    }
  }

  /// True when `LayoutStyle.layout_direction` is `LAYOUT_DIRECTION_AUTO` (3) or preserved in
  /// `component_props["dir"] == "auto"` after Core resolves `AUTO` into `LTR`/`RTL`.
  public func isAutoLayoutDirectionVal(vp: Int64) -> Bool {
    guard isValid else { return false }
    return layoutStyleLayoutDirection(vp: vp) == 3
      || componentProp(vp: vp, key: "dir")?.lowercased() == "auto"
  }

  private func resolveAutoLayoutDirection(vp: Int64) -> LayoutDirection {
    return firstStrongDirectionInSubtree(vp: vp) ?? .leftToRight
  }

  private func firstStrongDirectionInSubtree(vp: Int64) -> LayoutDirection? {
    if let dir = Self.firstStrongLayoutDirection(textValue(vp: vp)) {
      return dir
    }
    let count = childCount(vp: vp)
    for idx in 0..<count {
      let c = child(vp: vp, index: idx)
      let childDir = c.layoutStyleLayoutDirection(vp: vp)
      // Skip descendants with an explicit LTR/RTL override (HTML5 dir="auto" rule).
      if (childDir == 1 || childDir == 2) && !c.isAutoLayoutDirectionVal(vp: vp) { continue }
      if let dir = c.firstStrongDirectionInSubtree(vp: vp) {
        return dir
      }
    }
    return nil
  }

  /// Scans `text` for the first strong directional Unicode scalar (UAX #9 P2/P3).
  public static func firstStrongLayoutDirection(_ text: String) -> LayoutDirection? {
    for scalar in text.unicodeScalars {
      if let dir = scalarStrongDirection(scalar.value) {
        return dir
      }
    }
    return nil
  }

  private static func scalarStrongDirection(_ cp: UInt32) -> LayoutDirection? {
    // Common ASCII letters fast path.
    if (cp >= 0x41 && cp <= 0x5A) || (cp >= 0x61 && cp <= 0x7A) {
      return .leftToRight
    }
    // Strong RTL scripts (Hebrew, Arabic, Syriac, Thaana, NKo, Samaritan, Mandaic,
    // Arabic Extended, RLM, ALM, Hebrew/Arabic presentation forms, Adlam, etc.).
    if (cp >= 0x0590 && cp <= 0x05FF)  // Hebrew
      || (cp >= 0x0600 && cp <= 0x06FF)  // Arabic
      || (cp >= 0x0700 && cp <= 0x08FF)  // Syriac, Thaana, NKo, Samaritan, Mandaic, Arabic Ext
      || cp == 0x200F  // RLM
      || (cp >= 0xFB1D && cp <= 0xFDFF)  // Hebrew & Arabic Presentation Forms-A
      || (cp >= 0xFE70 && cp <= 0xFEFF)  // Arabic Presentation Forms-B
      || (cp >= 0x10800 && cp <= 0x10FFF)  // Cypriot..Old Permic / RTL historic scripts
      || (cp >= 0x1E800 && cp <= 0x1EFFF)  // Mende Kikakui, Adlam, Indic Siyaq, Arabic Math
    {
      // Exclude Arabic-Indic digits (U+0660..U+0669) and Extended Arabic-Indic digits
      // (U+06F0..U+06F9), which have weak bidi class AN/EN rather than strong R/AL.
      if (cp >= 0x0660 && cp <= 0x0669) || (cp >= 0x06F0 && cp <= 0x06F9) {
        return nil
      }
      return .rightToLeft
    }
    // LRM
    if cp == 0x200E {
      return .leftToRight
    }
    // General Unicode letters (Latin-1 Supplement, Greek, Cyrillic, Indic, CJK, Hangul, etc.)
    // outside the RTL blocks above are strong L.
    if let scalar = Unicode.Scalar(cp),
      CharacterSet.letters.contains(scalar)
    {
      return .leftToRight
    }
    return nil
  }

  /// Typed `UINode.mirror_in_rtl` (`mirrorInRtl` in UPB bridge).
  public func mirrorInRtlVal(vp: Int64) -> Bool {
    guard isValid else { return false }
    return mirrorInRtl(vp: vp)
  }

  /// Typed `UINode.language_tag` (BCP 47; web emits `lang="..."`) as a
  /// `Locale`, which is what drives locale-specific glyphs and hyphenation.
  /// `nil` when unset.
  public func localeVal(vp: Int64) -> Locale? {
    guard isValid else { return nil }
    let tag = languageTag(vp: vp).trimmingCharacters(in: .whitespacesAndNewlines)
    return tag.isEmpty ? nil : Locale(identifier: tag)
  }

  /// Typed `UINode.shared_element_tag` (web: `view-transition-name`);
  /// `nil` when unset.
  public func sharedElementTagStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(sharedElementTag(vp: vp))
  }

  public func aspectRatioVal(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    let ar = layoutStyleAspectRatio(vp: vp)
    return ar > 0 ? CGFloat(ar) : nil
  }

  public func flexGrowVal(vp: Int64) -> CGFloat? {
    guard isValid else { return nil }
    let fg = layoutStyleFlexGrow(vp: vp)
    return fg > 0 ? CGFloat(fg) : nil
  }

  public func flexShrinkVal(vp: Int64) -> CGFloat? {
    guard isValid, hasLayoutStyleFlexShrink(vp: vp) else { return nil }
    return CGFloat(max(0, layoutStyleFlexShrink(vp: vp)))
  }

  public func flexWrapVal(vp: Int64) -> Bool {
    return isValid && layoutStyleFlexWrap(vp: vp)
  }

  public func flexReverseVal(vp: Int64) -> Bool {
    return isValid && layoutStyleFlexReverse(vp: vp)
  }

  public func flexWrapReverseVal(vp: Int64) -> Bool {
    return isValid && layoutStyleFlexWrapReverse(vp: vp)
  }

  public func displayStr(vp: Int64) -> String? {
    guard isValid else { return nil }
    return nonEmpty(CssKeywords.of(CssKeywords.cssDisplay, layoutStyleDisplay(vp: vp)))
  }

  /// Whether a block-layout container's children stack: several of them, or one repeater
  /// (`EACH`, whose rows lay out in the container). A single other child is placed the same by
  /// the overlay, except in a `<div>`, whose one child is a flex item like the core's
  /// (`is_plain_block_div`).
  public func hasBlockChildren(vp: Int64) -> Bool {
    let count = childCount(vp: vp)
    if count > 1 { return true }
    guard count == 1 else { return false }
    if semanticTagValue(vp: vp) == .div { return true }
    let only = child(vp: vp, index: 0)
    return only.isValid && only.type(vp: vp) == 7
  }

  public func isBlockSemanticTag(vp: Int64) -> Bool {
    guard isValid else { return false }
    switch semanticTagValue(vp: vp) {
    case .main, .header, .footer, .nav, .section, .article, .aside, .address, .hgroup,
      .search, .form, .blockquote, .figure, .a:
      return true
    // A plain `<div>` with no authored `display` or direction is a block too (core
    // `kind_of_with`); `<Box>` has no semantic tag and stays the overlay.
    case .div:
      return layoutStyleDisplay(vp: vp) == 0
        && layoutStyleDirection(vp: vp) == STACK_DIRECTION_UNSPECIFIED
    default:
      return false
    }
  }

  public func isBoxFlowContainer(vp: Int64) -> Bool {
    guard isValid, type(vp: vp) == 0 else { return false }
    let disp = CssKeywords.of(CssKeywords.cssDisplay, layoutStyleDisplay(vp: vp))
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    switch disp {
    case "flex", "inline-flex", "block", "flow-root":
      return true
    case "":
      return layoutStyleDirection(vp: vp) != STACK_DIRECTION_UNSPECIFIED
        || layoutStyleFlexReverse(vp: vp)
        || layoutStyleFlexWrap(vp: vp)
        || (isBlockSemanticTag(vp: vp) && hasBlockChildren(vp: vp))
    default:
      return false
    }
  }

  public func isBlockNoShrinkContainer(vp: Int64) -> Bool {
    guard isValid else { return false }
    let disp = CssKeywords.of(CssKeywords.cssDisplay, layoutStyleDisplay(vp: vp))
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    switch disp {
    case "block", "flow-root":
      return true
    case "":
      return type(vp: vp) == 0 && isBlockSemanticTag(vp: vp)
        && layoutStyleDirection(vp: vp) == STACK_DIRECTION_UNSPECIFIED
        && !layoutStyleFlexReverse(vp: vp)
        && !layoutStyleFlexWrap(vp: vp)
    default:
      return false
    }
  }

  // MARK: - Typed position / inset / overflow / transition
  //
  // These used to be scraped out of `custom_styles` (`positionTop`, `positionAbsolute`, ...).
  // `aether_style_kv` now lowers every one of those authoring spellings into the typed
  // `LayoutStyle.position` / `LayoutStyle.inset` / `LayoutStyle.overflow*` /
  // `LayoutStyle.transition_duration_ms` fields and deliberately stops writing `custom_styles`,
  // so reading the strings silently returned nil. Semantics mirror Android
  // (`AetherHost.kt:1572-1617`) exactly.

  /// Typed `LayoutStyle.position` (`PositionType`); 0 (`UNSPECIFIED`) when unset.
  public func positionVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return layoutStylePosition(vp: vp)
  }

  /// True for `POSITION_TYPE_ABSOLUTE` (2) and `POSITION_TYPE_FIXED` (3), matching Android.
  public func isPositionAbsolute(vp: Int64) -> Bool {
    let p = positionVal(vp: vp)
    return p == 2 || p == 3
  }

  /// True for `POSITION_TYPE_FIXED`: placed against the screen rather than the parent.
  func isPositionFixed(vp: Int64) -> Bool {
    return positionVal(vp: vp) == 3
  }

  /// The percentage insets of the node, as fractions; `nil` for an edge set any other way. Logical
  /// `start` / `end` win over physical `left` / `right`.
  func insetFractions(vp: Int64, layoutDirection: LayoutDirection) -> InsetFractions {
    var physicalLeft: CGFloat?
    var physicalRight: CGFloat?
    var result = InsetFractions()
    if hasLayoutStyleInsetTopPercentage(vp: vp) {
      result.top = CGFloat(layoutStyleInsetTopPercentage(vp: vp))
    }
    if hasLayoutStyleInsetBottomPercentage(vp: vp) {
      result.bottom = CGFloat(layoutStyleInsetBottomPercentage(vp: vp))
    }
    if hasLayoutStyleInsetLeftPercentage(vp: vp) {
      physicalLeft = CGFloat(layoutStyleInsetLeftPercentage(vp: vp))
    }
    if hasLayoutStyleInsetRightPercentage(vp: vp) {
      physicalRight = CGFloat(layoutStyleInsetRightPercentage(vp: vp))
    }
    let isRtl = layoutDirection == .rightToLeft
    result.leading = isRtl ? physicalRight : physicalLeft
    result.trailing = isRtl ? physicalLeft : physicalRight
    if hasLayoutStyleInsetStartPercentage(vp: vp) {
      result.leading = CGFloat(layoutStyleInsetStartPercentage(vp: vp))
    }
    if hasLayoutStyleInsetEndPercentage(vp: vp) {
      result.trailing = CGFloat(layoutStyleInsetEndPercentage(vp: vp))
    }
    return result
  }

  public func insetTopCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleInsetTopDp(vp: vp) { return CGFloat(layoutStyleInsetTopDp(vp: vp)) }
    if hasLayoutStyleInsetTopTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleInsetTopTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func insetLeftCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleInsetLeftDp(vp: vp) { return CGFloat(layoutStyleInsetLeftDp(vp: vp)) }
    if hasLayoutStyleInsetLeftTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleInsetLeftTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func insetBottomCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleInsetBottomDp(vp: vp) { return CGFloat(layoutStyleInsetBottomDp(vp: vp)) }
    if hasLayoutStyleInsetBottomTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleInsetBottomTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func insetRightCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleInsetRightDp(vp: vp) { return CGFloat(layoutStyleInsetRightDp(vp: vp)) }
    if hasLayoutStyleInsetRightTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleInsetRightTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func insetStartCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleInsetStartDp(vp: vp) { return CGFloat(layoutStyleInsetStartDp(vp: vp)) }
    if hasLayoutStyleInsetStartTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleInsetStartTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  public func insetEndCgFloat(vp: Int64, viewportState: AetherHostState? = nil) -> CGFloat? {
    guard isValid else { return nil }
    if hasLayoutStyleInsetEndDp(vp: vp) { return CGFloat(layoutStyleInsetEndDp(vp: vp)) }
    if hasLayoutStyleInsetEndTokenKey(vp: vp) {
      return resolveTokenKeyToCgFloat(
        layoutStyleInsetEndTokenKey(vp: vp), viewportState: viewportState)
    }
    return nil
  }

  /// Physical left inset (`start` in LTR, `end` in RTL, falling back to physical `left`).
  public func effectiveInsetLeftCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, layoutDirection: LayoutDirection
  ) -> CGFloat? {
    let logical =
      layoutDirection == .rightToLeft
      ? insetEndCgFloat(vp: vp, viewportState: viewportState)
      : insetStartCgFloat(vp: vp, viewportState: viewportState)
    return logical ?? insetLeftCgFloat(vp: vp, viewportState: viewportState)
  }

  /// Physical right inset (`end` in LTR, `start` in RTL, falling back to physical `right`).
  public func effectiveInsetRightCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, layoutDirection: LayoutDirection
  ) -> CGFloat? {
    let logical =
      layoutDirection == .rightToLeft
      ? insetStartCgFloat(vp: vp, viewportState: viewportState)
      : insetEndCgFloat(vp: vp, viewportState: viewportState)
    return logical ?? insetRightCgFloat(vp: vp, viewportState: viewportState)
  }

  /// Inline-start (leading) inset (`start`, falling back to physical `left` in LTR or `right` in RTL).
  public func effectiveInsetLeadingCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, layoutDirection: LayoutDirection
  ) -> CGFloat? {
    let physical =
      layoutDirection == .rightToLeft
      ? insetRightCgFloat(vp: vp, viewportState: viewportState)
      : insetLeftCgFloat(vp: vp, viewportState: viewportState)
    return insetStartCgFloat(vp: vp, viewportState: viewportState) ?? physical
  }

  /// Inline-end (trailing) inset (`end`, falling back to physical `right` in LTR or `left` in RTL).
  public func effectiveInsetTrailingCgFloat(
    vp: Int64, viewportState: AetherHostState? = nil, layoutDirection: LayoutDirection
  ) -> CGFloat? {
    let physical =
      layoutDirection == .rightToLeft
      ? insetLeftCgFloat(vp: vp, viewportState: viewportState)
      : insetRightCgFloat(vp: vp, viewportState: viewportState)
    return insetEndCgFloat(vp: vp, viewportState: viewportState) ?? physical
  }

  /// Typed `LayoutStyle.overflow` (`OverflowMode`); 0 (`UNSPECIFIED`) when unset.
  public func overflowVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return layoutStyleOverflow(vp: vp)
  }

  public func overflowXVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return layoutStyleOverflowX(vp: vp)
  }

  public func overflowYVal(vp: Int64) -> Int32 {
    guard isValid else { return 0 }
    return layoutStyleOverflowY(vp: vp)
  }

  /// True when any overflow axis is `OVERFLOW_MODE_HIDDEN` (2), matching Android.
  public func isOverflowHidden(vp: Int64) -> Bool {
    return overflowVal(vp: vp) == 2 || overflowXVal(vp: vp) == 2 || overflowYVal(vp: vp) == 2
  }

}

/// Percentage insets of an out-of-flow node (`UpbNode.insetFractions`), 0...1.
struct InsetFractions: Equatable {
  var leading: CGFloat? = nil
  var trailing: CGFloat? = nil
  var top: CGFloat? = nil
  var bottom: CGFloat? = nil

  var isEmpty: Bool { self == InsetFractions() }
}

/// A parsed CSS `transform-origin` (2D): on each axis a fraction of the box
/// (`unit`) plus an absolute offset in points (`offset`). SwiftUI anchors are
/// fractions only, so `applyAetherTransform` folds the offset in by shifting the
/// content before and after the anchored effects.
public struct TransformOrigin: Equatable, Sendable {
  public var unit: UnitPoint
  public var offset: CGSize

  public static let center = TransformOrigin(unit: .center, offset: .zero)

  public static func parse(_ raw: String) -> TransformOrigin? {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    guard !trimmed.isEmpty else { return nil }
    let parts = trimmed.split(whereSeparator: { $0.isWhitespace }).map(String.init)
    // (fraction, point offset), or nil when the token is not a valid component.
    func axis(_ tok: String) -> (CGFloat, CGFloat)? {
      switch tok {
      case "left", "top": return (0.0, 0.0)
      case "center": return (0.5, 0.0)
      case "right", "bottom": return (1.0, 0.0)
      default:
        if tok.hasSuffix("%") {
          return Double(tok.dropLast()).map { (CGFloat($0 / 100.0), 0.0) }
        }
        if tok.hasSuffix("px") || tok.hasSuffix("dp") {
          return Double(tok.dropLast(2)).map { (0.0, CGFloat($0)) }
        }
        return Double(tok).map { (0.0, CGFloat($0)) }
      }
    }
    let swap =
      parts[0] == "top" || parts[0] == "bottom"
      || (parts.count > 1 && (parts[1] == "left" || parts[1] == "right"))
    let xTok: String
    let yTok: String
    if parts.count == 1 {
      (xTok, yTok) = swap ? ("center", parts[0]) : (parts[0], "center")
    } else {
      (xTok, yTok) = swap ? (parts[1], parts[0]) : (parts[0], parts[1])
    }
    guard let x = axis(xTok), let y = axis(yTok) else { return .center }
    return TransformOrigin(
      unit: UnitPoint(x: x.0, y: y.0), offset: CGSize(width: x.1, height: y.1))
  }
}
