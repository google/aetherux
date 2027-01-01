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

// Box-model layout, paint/border facet caches, style modifiers, and accessibility modifiers.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#endif

internal struct FlexItemSpec: Equatable {
  var flexGrow: CGFloat = 0.0
  var flexShrink: CGFloat = 1.0
  var flexBasisCg: CGFloat? = nil
  var flexBasisFraction: CGFloat? = nil
  var alignSelf: String? = nil
  var widthCg: CGFloat? = nil
  var widthFraction: CGFloat? = nil
  var minWidthCg: CGFloat? = nil
  var minWidthFraction: CGFloat? = nil
  var maxWidthCg: CGFloat? = nil
  var maxWidthFraction: CGFloat? = nil
  var heightCg: CGFloat? = nil
  var heightFraction: CGFloat? = nil
  var minHeightCg: CGFloat? = nil
  var minHeightFraction: CGFloat? = nil
  var maxHeightCg: CGFloat? = nil
  var maxHeightFraction: CGFloat? = nil
  var aspectRatio: CGFloat? = nil
  var marginH: CGFloat = 0.0
  var marginV: CGFloat = 0.0
  /// `auto` margin edges (`DimensionValue.auto`, CSS Flexbox §8.1). They count as 0 in
  /// `marginH`/`marginV`; `FlexStackLayout` gives them the line's free space.
  var marginAutoLeading: Bool = false
  var marginAutoTrailing: Bool = false
  var marginAutoTop: Bool = false
  var marginAutoBottom: Bool = false
  /// `position: absolute`/`fixed`: out of flow (CSS Flexbox §4.1). The node positions itself
  /// inside the box it is given (`AbsolutePositioningModifier`), so `FlexStackLayout` hands
  /// it the container's box, shifted to its static position on an axis with no inset.
  var isAbsolute: Bool = false
  /// Whether a horizontal (`left`/`right`/`start`/`end`) or vertical (`top`/`bottom`) inset is set.
  var absoluteHasInsetH: Bool = false
  var absoluteHasInsetV: Bool = false
  /// The node reads its containing block (`AbsoluteLayout.readsContainingBlock`), so it fills the
  /// box it is given and has no size of its own to find a static position with.
  var absoluteFillsContainer: Bool = false
  /// Whether the item is a scroll container or clips (`overflow` other than `visible`) on that
  /// axis. Its automatic minimum size there is 0 rather than its content size (CSS Flexbox
  /// §4.5); see `FlexStackLayout`.
  var clipsWidth: Bool = false
  var clipsHeight: Bool = false
  /// Sum of horizontal / vertical padding and border widths (CSS Box Sizing §3.1: under
  /// `box-sizing: border-box`, the border box is never smaller than `padding + border`).
  var paddingAndBorderH: CGFloat = 0.0
  var paddingAndBorderV: CGFloat = 0.0
}

internal struct FlexItemLayoutKey: LayoutValueKey {
  static let defaultValue = FlexItemSpec()
}

/// Flags of a flex child whose spec takes more than a few C calls to build: sizes, margins,
/// padding/border, flex/aspect ratio, alignment or position, insets. A child with none of them is
/// cheaper to build than to look up, so `buildStackChildFlexSpec` does not memoise it.
private let flexItemMemoWorthyMask: UInt64 =
  RENDER_FLAG_HAS_SIZE_CONSTRAINTS | STYLE_MASK_MARGIN | STYLE_MASK_PADDING
  | STYLE_MASK_BORDER | STYLE_MASK_BORDER_SIDES | RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX
  | RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT | STYLE_MASK_INSET

/// `buildStackChildFlexSpec`'s memo (`PerfFlags.flexItemMemo`): one spec per flex child,
/// keyed by everything the spec reads.
/// - the node: its generation-tagged handle and copy-on-write edit stamp
///   (`c_upb_tree_node_edit_stamp`), which changes when an update re-merges the node in place;
/// - the parent's inputs: layout direction and whether the parent is a scroll (`inScroll`);
/// - the environment: the viewport size (`vw` / `vh`) and the canvas `redrawTrigger`, which
///   changes with every applied layout, so design tokens and theme variables loaded with it are
///   re-read. A host that changes a theme variable at runtime redraws the canvas for the change to
///   show at all, which also refreshes this memo. Without a `redrawTrigger` (no render
///   environment) nothing would refresh it, so such a spec is built rather than memoised;
/// - `PerfFlags.precomputedTreeAndAbi`, which selects how size and alignment flags are read.
/// A node with a percentage margin is not memoised: it resolves against its ancestors' widths
/// (`staticContainingBlockWidth`). Process-wide and lock-protected; cleared wholesale when full.
final class FlexItemSpecMemo: @unchecked Sendable {
  static let shared = FlexItemSpecMemo()

  struct Key: Hashable {
    let vp: Int64
    let generation: Int32
    let handle: Int64
    let editStamp: UInt64
    let isRightToLeft: Bool
    let inScroll: Bool
    let viewportWidth: CGFloat
    let viewportHeight: CGFloat
    let redrawTrigger: UUID
    let precomputed: Bool
  }

  static let capacity = 4096
  private let lock = NSLock()
  private var specs: [Key: FlexItemSpec] = [:]
  private(set) var hits = 0
  private(set) var misses = 0

  func spec(for key: Key, build: () -> FlexItemSpec) -> FlexItemSpec {
    lock.lock()
    if let cached = specs[key] {
      hits &+= 1
      lock.unlock()
      return cached
    }
    misses &+= 1
    lock.unlock()
    let built = build()
    lock.lock()
    if specs.count >= Self.capacity { specs.removeAll(keepingCapacity: true) }
    specs[key] = built
    lock.unlock()
    return built
  }

  /// Drops every entry and resets the counters (tests, memory pressure).
  func removeAll() {
    lock.lock()
    specs.removeAll()
    hits = 0
    misses = 0
    lock.unlock()
  }

  var count: Int {
    lock.lock()
    defer { lock.unlock() }
    return specs.count
  }
}

/// The flex-item spec of the stack child `node`. With `PerfFlags.flexItemMemo` and a child
/// worth it (`flexItemMemoWorthyMask`) it comes from `FlexItemSpecMemo`; `viewportSize` (the
/// parent reads `aetherViewportBounds()` once for all its children) and `redrawTrigger` complete
/// the key. Without a `viewportSize` or a `redrawTrigger` the spec is always built.
internal func buildStackChildFlexSpec(
  node: UpbNode,
  vp: Int64,
  viewportState: AetherHostState,
  layoutDirection: LayoutDirection = .leftToRight,
  inScroll: Bool = false,
  viewportSize: CGSize? = nil,
  redrawTrigger: UUID? = nil
) -> FlexItemSpec {
  let flags = node.renderFlags(vp: vp)
  if let viewportSize, let redrawTrigger, vp != 0, PerfFlags.flexItemMemo,
    (flags & flexItemMemoWorthyMask) != 0,
    (flags & STYLE_MASK_MARGIN) == 0 || !node.hasPercentageEdge(vp: vp, isMargin: true),
    (flags & STYLE_MASK_PADDING) == 0 || !node.hasPercentageEdge(vp: vp, isMargin: false)
  {
    let key = FlexItemSpecMemo.Key(
      vp: vp, generation: c_upb_tree_generation(vp), handle: node.handle,
      editStamp: node.editStamp(vp: vp),
      isRightToLeft: layoutDirection == .rightToLeft, inScroll: inScroll,
      viewportWidth: viewportSize.width, viewportHeight: viewportSize.height,
      redrawTrigger: redrawTrigger, precomputed: PerfFlags.precomputedTreeAndAbi)
    return FlexItemSpecMemo.shared.spec(for: key) {
      computeStackChildFlexSpec(
        node: node, flags: flags, vp: vp, viewportState: viewportState,
        layoutDirection: layoutDirection, inScroll: inScroll)
    }
  }
  return computeStackChildFlexSpec(
    node: node, flags: flags, vp: vp, viewportState: viewportState,
    layoutDirection: layoutDirection, inScroll: inScroll)
}

private func computeStackChildFlexSpec(
  node: UpbNode,
  flags: UInt64,
  vp: Int64,
  viewportState: AetherHostState,
  layoutDirection: LayoutDirection,
  inScroll: Bool
) -> FlexItemSpec {
  let precomputed = PerfFlags.precomputedTreeAndAbi
  let nodeType =
    precomputed
    ? renderFlagsNodeType(flags)
    : ClientNodeType.fromProtoType(node.type(vp: vp))
  let isRouterOrRoute = nodeType == .router || nodeType == .route
  let hasAspectOrFlex = (flags & RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0
  // Scroll children do not shrink unless they say so (web `:where(.ae-scroll) > *`).
  let defaultShrink: CGFloat = inScroll ? 0.0 : 1.0
  let flexShrink =
    hasAspectOrFlex
    ? (node.flexShrinkVal(vp: vp).map { CGFloat($0) } ?? defaultShrink)
    : defaultShrink
  let flexBasisFrac = hasAspectOrFlex ? node.flexBasisFraction(vp: vp) : nil
  let flexBasisCg =
    (hasAspectOrFlex && flexBasisFrac == nil)
    ? node.flexBasisCgFloat(vp: vp, viewportState: viewportState) : nil
  let hasAspectRatio =
    precomputed ? (flags & RENDER_FLAG_HAS_ASPECT_RATIO) != 0 : hasAspectOrFlex
  let aspectRatio = hasAspectRatio ? node.upb(vp: vp).aspectRatioVal(vp: vp) : nil

  let hasAlignSelf =
    precomputed
    ? (flags & RENDER_FLAG_HAS_ALIGN_SELF) != 0
    : (flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
  let alignSelf =
    hasAlignSelf
    ? node.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    : nil

  let hasSizeBounds = (flags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
  let hasExplicitW =
    precomputed ? (flags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0 : hasSizeBounds
  let hasExplicitH =
    precomputed ? (flags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0 : hasSizeBounds
  let hasMinMaxW =
    precomputed ? (flags & RENDER_FLAG_HAS_MIN_MAX_WIDTH) != 0 : hasSizeBounds
  let hasMinMaxH =
    precomputed ? (flags & RENDER_FLAG_HAS_MIN_MAX_HEIGHT) != 0 : hasSizeBounds
  let isFullW = precomputed && (flags & RENDER_FLAG_IS_FULL_WIDTH) != 0

  var widthCg =
    (hasExplicitW && !isFullW) ? node.widthCgFloat(vp: vp, viewportState: viewportState) : nil
  var widthFrac: CGFloat? =
    isFullW ? 1.0 : (hasExplicitW ? node.widthFraction(vp: vp) : nil)
  var heightCg =
    hasExplicitH ? node.heightCgFloat(vp: vp, viewportState: viewportState) : nil
  var heightFrac = hasExplicitH ? node.heightFraction(vp: vp) : nil
  if isRouterOrRoute {
    if widthCg == nil && widthFrac == nil { widthFrac = 1.0 }
    if heightCg == nil && heightFrac == nil { heightFrac = 1.0 }
  }

  if let ar = aspectRatio, ar > 0.0 {
    if let w = widthCg, heightCg == nil, heightFrac == nil {
      heightCg = w / ar
    } else if let h = heightCg, widthCg == nil, widthFrac == nil {
      widthCg = h * ar
    }
  }

  let flexGrow = hasAspectOrFlex ? CGFloat(node.flexGrowVal(vp: vp) ?? 0.0) : 0.0

  let minWCg = hasMinMaxW ? node.minWidthCgFloat(vp: vp, viewportState: viewportState) : nil
  let minWFrac = hasMinMaxW ? node.minWidthFraction(vp: vp) : nil
  let maxWCg = hasMinMaxW ? node.maxWidthCgFloat(vp: vp, viewportState: viewportState) : nil
  let maxWFrac = hasMinMaxW ? node.maxWidthFraction(vp: vp) : nil
  let minHCg = hasMinMaxH ? node.minHeightCgFloat(vp: vp, viewportState: viewportState) : nil
  let minHFrac = hasMinMaxH ? node.minHeightFraction(vp: vp) : nil
  let maxHCg = hasMinMaxH ? node.maxHeightCgFloat(vp: vp, viewportState: viewportState) : nil
  let maxHFrac = hasMinMaxH ? node.maxHeightFraction(vp: vp) : nil

  let hasMargin = (flags & STYLE_MASK_MARGIN) != 0
  let margin =
    hasMargin
    ? resolveNodeInsets(
      node: node,
      vp: vp,
      viewportState: viewportState,
      parentSize: node.hasPercentageEdge(vp: vp, isMargin: true)
        ? staticContainingBlockWidth(of: node, vp: vp, viewportState: viewportState) : nil,
      isMargin: true,
      layoutDirection: layoutDirection
    )
    : EdgeInsets()
  let autoEdges =
    hasMargin
    ? node.marginAutoEdges(vp: vp, layoutDirection: layoutDirection)
    : (left: false, top: false, right: false, bottom: false)

  let isAbsolute =
    nodeType == .dialog || nodeType == .drawer
    || ((flags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0 && node.isPositionAbsolute(vp: vp))
  let hasInset = isAbsolute && (flags & STYLE_MASK_INSET) != 0
  let insetFractions =
    hasInset
    ? node.insetFractions(vp: vp, layoutDirection: layoutDirection) : InsetFractions()
  let absoluteHasInsetH =
    hasInset
    && (insetFractions.leading != nil || insetFractions.trailing != nil
      || node.insetLeftCgFloat(vp: vp, viewportState: viewportState) != nil
      || node.insetRightCgFloat(vp: vp, viewportState: viewportState) != nil
      || node.insetStartCgFloat(vp: vp, viewportState: viewportState) != nil
      || node.insetEndCgFloat(vp: vp, viewportState: viewportState) != nil)
  let absoluteHasInsetV =
    hasInset
    && (insetFractions.top != nil || insetFractions.bottom != nil
      || node.insetTopCgFloat(vp: vp, viewportState: viewportState) != nil
      || node.insetBottomCgFloat(vp: vp, viewportState: viewportState) != nil)

  // Growing and shrinking items resolve their automatic minimum. `overflow-x` / `overflow-y` win
  // over `overflow`; anything but `visible` (1) clips, as does a scroll view or scrollable stack.
  let isScrollView = nodeType == .scrollView
  let isScrollContainer =
    isScrollView
    || node.isScrollableStack(
      vp: vp, flags: flags, nodeType: nodeType, precomputed: precomputed)
  var clipsWidth = isScrollView
  var clipsHeight = isScrollContainer
  if (flexGrow > 0.0 || flexShrink > 0.0) && !isScrollView {
    let overflow = node.overflowVal(vp: vp)
    let ox = node.overflowXVal(vp: vp)
    let oy = node.overflowYVal(vp: vp)
    clipsWidth = clipsWidth || (ox != 0 ? ox : overflow) > 1
    clipsHeight = clipsHeight || (oy != 0 ? oy : overflow) > 1
  }

  let hasPadding = (flags & STYLE_MASK_PADDING) != 0
  let pad =
    hasPadding
    ? resolveNodeInsets(
      node: node,
      vp: vp,
      viewportState: viewportState,
      parentSize: node.hasPercentageEdge(vp: vp, isMargin: false)
        ? staticContainingBlockWidth(of: node, vp: vp, viewportState: viewportState) : nil,
      isMargin: false,
      layoutDirection: layoutDirection
    )
    : EdgeInsets()
  var borderH: CGFloat = 0.0
  var borderV: CGFloat = 0.0
  if !isScrollView && (flags & (STYLE_MASK_BORDER | STYLE_MASK_BORDER_SIDES)) != 0 {
    let uniform =
      (flags & STYLE_MASK_BORDER) != 0
      ? (node.borderVal(vp: vp, viewportState: viewportState)?.width ?? 0.0) : 0.0
    let borderSides =
      (flags & STYLE_MASK_BORDER_SIDES) != 0
      ? node.borderSidesVal(vp: vp, viewportState: viewportState) : nil
    let bTop = max(0.0, borderSides?.top?.width ?? uniform)
    let bBottom = max(0.0, borderSides?.bottom?.width ?? uniform)
    let bLeft = max(
      0.0, borderSides?.effectiveLeft(layoutDirection: layoutDirection)?.width ?? uniform)
    let bRight = max(
      0.0, borderSides?.effectiveRight(layoutDirection: layoutDirection)?.width ?? uniform)
    borderH = bLeft + bRight
    borderV = bTop + bBottom
  }
  let paddingAndBorderH = max(0.0, pad.leading) + max(0.0, pad.trailing) + borderH
  let paddingAndBorderV = max(0.0, pad.top) + max(0.0, pad.bottom) + borderV

  return FlexItemSpec(
    flexGrow: flexGrow,
    flexShrink: flexShrink,
    flexBasisCg: flexBasisCg,
    flexBasisFraction: flexBasisFrac,
    alignSelf: alignSelf,
    widthCg: widthCg,
    widthFraction: widthFrac,
    minWidthCg: minWCg,
    minWidthFraction: minWFrac,
    maxWidthCg: maxWCg,
    maxWidthFraction: maxWFrac,
    heightCg: heightCg,
    heightFraction: heightFrac,
    minHeightCg: minHCg,
    minHeightFraction: minHFrac,
    maxHeightCg: maxHCg,
    maxHeightFraction: maxHFrac,
    aspectRatio: aspectRatio,
    marginH: margin.leading + margin.trailing,
    marginV: margin.top + margin.bottom,
    marginAutoLeading: autoEdges.left,
    marginAutoTrailing: autoEdges.right,
    marginAutoTop: autoEdges.top,
    marginAutoBottom: autoEdges.bottom,
    isAbsolute: isAbsolute,
    absoluteHasInsetH: absoluteHasInsetH,
    absoluteHasInsetV: absoluteHasInsetV,
    absoluteFillsContainer: isAbsolute
      && (node.isPositionFixed(vp: vp) || !insetFractions.isEmpty),
    clipsWidth: clipsWidth,
    clipsHeight: clipsHeight,
    paddingAndBorderH: paddingAndBorderH,
    paddingAndBorderV: paddingAndBorderV
  )
}

// MARK: - End reached on eager flex scroll content

/// Named coordinate space of an eager scroll's `ScrollView`, which its content reports its frame
/// in.
let eagerScrollEndSpace = "\u{1}aether_eager_scroll"

/// Tracks an eager scroll's offset against its scrollable extent and runs `trigger` each
/// time the offset reaches `threshold` of the maximum scroll, as Android's plain scroll does
/// (`scrollState.value >= maxValue * threshold`, with some overflow). The eager content is one
/// view, so the item-appearance rule of the lazy stacks cannot apply. Written on the main thread
/// only, by `EagerScrollEndModifier` and `EagerScrollContentReporter`.
final class EagerScrollEndProbe: @unchecked Sendable {
  var horizontal = false
  var threshold = 0.8
  var trigger: (() -> Void)?
  var viewport: CGSize = .zero
  var content: CGRect = .zero
  private var reached = false

  func update() {
    let offset = horizontal ? -content.minX : -content.minY
    let maxValue =
      horizontal ? content.width - viewport.width : content.height - viewport.height
    let now = maxValue > 0 && offset >= (maxValue * threshold).rounded(.down)
    if now && !reached { trigger?() }
    reached = now
  }
}

private struct EagerScrollEndProbeKey: EnvironmentKey {
  static let defaultValue: EagerScrollEndProbe? = nil
}

extension EnvironmentValues {
  /// The end-reached probe of the enclosing eager scroll, if it has an end action.
  var eagerScrollEndProbe: EagerScrollEndProbe? {
    get { self[EagerScrollEndProbeKey.self] }
    set { self[EagerScrollEndProbeKey.self] = newValue }
  }
}

/// On an eager scroll's `ScrollView`: measures the viewport and hands the probe to the content.
struct EagerScrollEndModifier: ViewModifier {
  /// The end action, boxed so the nonisolated scroll builder can hand it over; it only runs on
  /// the main thread (from geometry callbacks).
  struct Trigger: @unchecked Sendable {
    let run: () -> Void
  }

  let horizontal: Bool
  let threshold: Double
  let trigger: Trigger
  @State private var probe = EagerScrollEndProbe()

  func body(content: Content) -> some View {
    let probe = self.probe
    let _ = {
      probe.horizontal = horizontal
      probe.threshold = threshold
      probe.trigger = trigger.run
    }()
    content
      .coordinateSpace(name: eagerScrollEndSpace)
      .environment(\.eagerScrollEndProbe, probe)
      .background {
        GeometryReader { geometry in
          Color.clear
            .onAppear {
              probe.viewport = geometry.size
              probe.update()
            }
            .onValueChange(of: geometry.size) {
              probe.viewport = $0
              probe.update()
            }
        }
      }
  }
}

extension View {
  /// `EagerScrollEndModifier` on a scroll's `ScrollView` when `armed` (eager flex content with an
  /// end action); nothing otherwise, so other scrolls are unchanged.
  @ViewBuilder
  nonisolated func eagerScrollEnd(
    armed: Bool, horizontal: Bool, threshold: Double, trigger: @escaping () -> Void
  ) -> some View {
    if armed {
      self.modifier(
        EagerScrollEndModifier(
          horizontal: horizontal, threshold: threshold,
          trigger: EagerScrollEndModifier.Trigger(run: trigger)))
    } else {
      self
    }
  }
}

/// In an eager scroll's content background: reports the content's frame (its offset and
/// scrollable extent) to the scroll's `EagerScrollEndProbe`.
struct EagerScrollContentReporter: View {
  @Environment(\.eagerScrollEndProbe) private var probe

  var body: some View {
    if let probe {
      GeometryReader { geometry in
        let frame = geometry.frame(in: .named(eagerScrollEndSpace))
        Color.clear
          .onAppear {
            probe.content = frame
            probe.update()
          }
          .onValueChange(of: frame) {
            probe.content = $0
            probe.update()
          }
      }
    }
  }
}

/// The main-axis size of a scroll view's viewport. `ScrollViewportProbe`, the scroll view's
/// parent layout, writes it before the scroll measures its content, and the content's
/// `FlexStackLayout` reads it: a scroll proposes no main size to its content, but on web
/// that content is a flex container whose items grow and shrink against the viewport (Android
/// `ScrollViewportMain`).
final class ScrollViewportBox: @unchecked Sendable {
  var main: CGFloat? = nil
  /// Main-axis padding inside the scroll, which the content does not flex into.
  var padding: CGFloat = 0.0
}

/// Passes its one subview (a `ScrollView`) through unchanged, recording the viewport's main size
/// in `box` on the way.
internal struct ScrollViewportProbe: SwiftUI.Layout {
  let box: ScrollViewportBox
  let horizontal: Bool

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    guard let sub = subviews.first else { return .zero }
    if let m = horizontal ? proposal.width : proposal.height, m.isFinite { box.main = m }
    return sub.sizeThatFits(proposal)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    box.main = horizontal ? bounds.width : bounds.height
    subviews.first?.place(
      at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(bounds.size))
  }
}

/// `ScrollViewportProbe` around a scroll view when `box` is set; nothing otherwise.
internal struct ScrollViewportProbeModifier: ViewModifier {
  let box: ScrollViewportBox?
  let horizontal: Bool

  @ViewBuilder
  func body(content: Content) -> some View {
    if let box {
      ScrollViewportProbe(box: box, horizontal: horizontal) { content }
    } else {
      content
    }
  }
}

/// Measures a vertically scrollable `ScrollView` at its ideal height (`height: nil`) and clamps to
/// the proposed height, so `height: auto; max-height: ...; overflow-y: auto` shrink-wraps like CSS
/// and Compose instead of expanding to the full proposal.
internal struct AutoSizingVerticalScrollLayout: SwiftUI.Layout {
  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    guard let sub = subviews.first else { return .zero }
    let ideal = sub.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil))
    let height: CGFloat
    if let ph = proposal.height, ph.isFinite {
      height = min(ph, ideal.height)
    } else {
      height = ideal.height
    }
    return CGSize(width: ideal.width, height: height)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    subviews.first?.place(
      at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(bounds.size))
  }
}

/// Applies `AutoSizingVerticalScrollLayout` when `enabled` is true; no-op otherwise.
internal struct AutoSizingVerticalScrollModifier: ViewModifier {
  let enabled: Bool

  nonisolated init(enabled: Bool) {
    self.enabled = enabled
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    if enabled {
      AutoSizingVerticalScrollLayout { content }
    } else {
      content
    }
  }
}

internal struct FlexStackLayout: SwiftUI.Layout {
  let isRow: Bool
  let isWrap: Bool
  var isReverse: Bool = false
  var isWrapReverse: Bool = false
  let gap: CGFloat
  var rowGap: CGFloat? = nil
  var columnGap: CGFloat? = nil
  let gapFraction: CGFloat?
  var rowGapFraction: CGFloat? = nil
  var columnGapFraction: CGFloat? = nil
  let justifyContent: String
  let alignItems: String
  var alignContent: String = "stretch"
  let hasDefiniteMain: Bool
  let hasDefiniteCross: Bool
  var layoutDirection: LayoutDirection = .leftToRight
  /// Set for a scroll's content: when no main size is proposed, items flex against the
  /// viewport's, and the content is at least the viewport (CSS: the scroller's flex container).
  var scrollViewport: ScrollViewportBox? = nil
  /// Whether the main size is authored (`width`/`height`), as opposed to definite only because the
  /// parent flexes or stretches this container. Only an unauthored main size reads a `0` proposal
  /// as a min-content query; see `solve`.
  var hasAuthoredMain: Bool = true

  private struct LineLayout {
    let indices: [Int]
    let outerMainSizes: [CGFloat]
    var outerCrossSizes: [CGFloat]
    let effectiveAligns: [String]
    let lineMainUsed: CGFloat
    var lineCross: CGFloat
    let maxBaseline: CGFloat
    let itemBaselines: [CGFloat]
  }

  private struct SolvedLayout {
    let size: CGSize
    /// Subview indices of the in-flow items; `LineLayout.indices` index into this.
    let flow: [Int]
    let lines: [LineLayout]
    let mainGap: CGFloat
    let crossGap: CGFloat
  }

  /// `spec`'s `auto` margin edges by axis: (main start, main end, cross start, cross end).
  @inline(__always)
  private func autoMargins(_ spec: FlexItemSpec) -> (Bool, Bool, Bool, Bool) {
    let (rawMainStart, rawMainEnd, rawCrossStart, rawCrossEnd) =
      isRow
      ? (spec.marginAutoLeading, spec.marginAutoTrailing, spec.marginAutoTop, spec.marginAutoBottom)
      : (spec.marginAutoTop, spec.marginAutoBottom, spec.marginAutoLeading, spec.marginAutoTrailing)
    let (mainStart, mainEnd) = isReverse ? (rawMainEnd, rawMainStart) : (rawMainStart, rawMainEnd)
    let (crossStart, crossEnd) =
      isWrapReverse ? (rawCrossEnd, rawCrossStart) : (rawCrossStart, rawCrossEnd)
    return (mainStart, mainEnd, crossStart, crossEnd)
  }

  @inline(__always)
  private static func resolveBounds(
    minCg: CGFloat?,
    minFrac: CGFloat?,
    maxCg: CGFloat?,
    maxFrac: CGFloat?,
    containerSize: CGFloat?
  ) -> (minVal: CGFloat, maxVal: CGFloat) {
    let rawMin: CGFloat = {
      if let d = minCg { return max(0.0, d) }
      if let f = minFrac, let c = containerSize, c.isFinite { return max(0.0, c * f) }
      return 0.0
    }()
    let rawMax: CGFloat = {
      if let d = maxCg { return max(0.0, d) }
      if let f = maxFrac, let c = containerSize, c.isFinite { return max(0.0, c * f) }
      return .infinity
    }()
    return (rawMin, max(rawMin, rawMax))
  }

  @inline(__always)
  private static func clamp(_ v: CGFloat, min minVal: CGFloat, max maxVal: CGFloat) -> CGFloat {
    let hi = max(minVal, maxVal)
    if v < minVal { return minVal }
    if hi.isFinite && v > hi { return hi }
    return v
  }

  private func solve(proposal: ProposedViewSize, subviews: Subviews) -> SolvedLayout {
    // Out-of-flow (`position: absolute`) children take no part in the flex algorithm, nor does a
    // pending SUSPENSE's hidden content (README §7 rule 4d).
    let flow = subviews.indices.filter {
      !subviews[$0][FlexItemLayoutKey.self].isAbsolute
        && !subviews[$0][SuspenseHiddenLayoutKey.self]
    }
    let count = flow.count
    let proposedW = proposal.width
    let proposedH = proposal.height
    let definiteW: CGFloat? =
      (isRow ? hasDefiniteMain : hasDefiniteCross)
      ? proposedW.flatMap({ $0.isFinite && (isRow || $0 > 0) ? $0 : nil }) : nil
    let definiteH: CGFloat? =
      (isRow ? hasDefiniteCross : hasDefiniteMain)
      ? proposedH.flatMap({ $0.isFinite && (!isRow || $0 > 0) ? $0 : nil }) : nil

    if count == 0 {
      return SolvedLayout(
        size: CGSize(width: definiteW ?? 0.0, height: definiteH ?? 0.0),
        flow: flow,
        lines: [],
        mainGap: max(0.0, (isRow ? columnGap : rowGap) ?? gap),
        crossGap: max(0.0, (isRow ? rowGap : columnGap) ?? gap)
      )
    }

    let specs = flow.map { subviews[$0][FlexItemLayoutKey.self] }
    let scrollMain: CGFloat? = {
      guard let box = scrollViewport, let viewport = box.main, viewport.isFinite else { return nil }
      let m = viewport - box.padding
      guard m > 0 else { return nil }
      if let pm = isRow ? proposedW : proposedH, pm.isFinite { return nil }
      return m
    }()
    let definiteMain = (isRow ? definiteW : definiteH) ?? scrollMain
    let containerCross = isRow ? definiteH : definiteW
    // A `0` main proposal to a container whose main size is not authored is SwiftUI's min-content
    // query (what a parent's automatic minimum asks for, see below) -- including a growing item,
    // whose main size is definite only once its parent has flexed it. CSS sizes a flex container
    // intrinsically from its items' min-content contributions, without flexing (CSS Flexbox
    // §9.9.1): an explicitly sized item contributes its size rather than shrinking to fit the zero.
    let isMinContentQuery =
      (isRow ? proposedW : proposedH) == 0 && (definiteMain == nil || !hasAuthoredMain)
    let containerMain = isMinContentQuery ? nil : definiteMain
    let maxMainBound: CGFloat = {
      if let cm = containerMain { return cm }
      if let pm = (isRow ? proposedW : proposedH), pm.isFinite { return pm }
      return .infinity
    }()

    let effMainGapFrac = (isRow ? columnGapFraction : rowGapFraction) ?? gapFraction
    let effMainGap = (isRow ? columnGap : rowGap) ?? gap
    let mainGap: CGFloat = {
      if let gf = effMainGapFrac, maxMainBound.isFinite {
        return max(0.0, maxMainBound * gf)
      }
      return max(0.0, effMainGap)
    }()
    let effCrossGapFrac = (isRow ? rowGapFraction : columnGapFraction) ?? gapFraction
    let effCrossGap = (isRow ? rowGap : columnGap) ?? gap
    let crossGap: CGFloat = {
      if let gf = effCrossGapFrac, let cc = containerCross, cc.isFinite {
        return max(0.0, cc * gf)
      }
      return max(0.0, effCrossGap)
    }()

    var minMains = [CGFloat](repeating: 0.0, count: count)
    var maxMains = [CGFloat](repeating: .infinity, count: count)
    var minCrosses = [CGFloat](repeating: 0.0, count: count)
    var maxCrosses = [CGFloat](repeating: .infinity, count: count)
    var explicitInnerMains = [CGFloat?](repeating: nil, count: count)
    var explicitInnerCrosses = [CGFloat?](repeating: nil, count: count)
    var mainMargins = [CGFloat](repeating: 0.0, count: count)
    var crossMargins = [CGFloat](repeating: 0.0, count: count)
    var effectiveAligns = [String](repeating: "stretch", count: count)
    var innerBaseMains = [CGFloat](repeating: 0.0, count: count)
    // Flex base sizes (CSS Flexbox §9.2 step 3) that growth is distributed from (§9.7, clamped
    // item by item). `innerBaseMains` holds the hypothetical main sizes (clamped), which decide
    // line breaks and whether the line grows. The two differ only for a growing item, whose base
    // is its 0 basis while its (automatic) minimum may raise the hypothetical size; every other
    // item stores its clamped size in both, which is all a growing line reads for it.
    var flexBaseMains = [CGFloat](repeating: 0.0, count: count)
    var preMeasuredSizes = [CGSize?](repeating: nil, count: count)

    func applyAutoMinMain(_ i: Int) {
      // CSS `min-width` / `min-height: auto` (Flexbox §4.5): unless authored, or the item
      // clips on the main axis, a flexing item's minimum main size is its min-content size
      // (the `.zero`-proposal size on that axis), capped by an explicit size and the max.
      let spec = specs[i]
      let authoredMin =
        isRow
        ? (spec.minWidthCg != nil || spec.minWidthFraction != nil)
        : (spec.minHeightCg != nil || spec.minHeightFraction != nil)
      let clips = isRow ? spec.clipsWidth : spec.clipsHeight
      if !authoredMin && !clips {
        let crossProposal: CGFloat? = {
          if let ec = explicitInnerCrosses[i] {
            return Self.clamp(ec, min: minCrosses[i], max: maxCrosses[i]) + crossMargins[i]
          }
          if effectiveAligns[i] == "stretch", let cc = containerCross {
            return cc
          }
          return nil
        }()
        let minProposal =
          isRow
          ? ProposedViewSize(width: 0, height: crossProposal)
          : ProposedViewSize(width: crossProposal, height: 0)
        let sz = subviews[flow[i]].sizeThatFits(minProposal)
        var content = max(0.0, (isRow ? sz.width : sz.height) - mainMargins[i])
        if let em = explicitInnerMains[i] { content = min(content, em) }
        if maxMains[i].isFinite { content = min(content, maxMains[i]) }
        minMains[i] = max(minMains[i], content)
      }
    }

    for i in 0..<count {
      let spec = specs[i]
      let (rawMinW, rawMaxW) = Self.resolveBounds(
        minCg: spec.minWidthCg, minFrac: spec.minWidthFraction,
        maxCg: spec.maxWidthCg, maxFrac: spec.maxWidthFraction,
        containerSize: definiteW ?? proposedW
      )
      let (rawMinH, rawMaxH) = Self.resolveBounds(
        minCg: spec.minHeightCg, minFrac: spec.minHeightFraction,
        maxCg: spec.maxHeightCg, maxFrac: spec.maxHeightFraction,
        containerSize: definiteH
      )
      // Under CSS `box-sizing: border-box` (CSS Box Sizing §3.1), the border-box size on each axis
      // is floored at `padding + border` because the content box cannot be negative.
      let minW = max(rawMinW, spec.paddingAndBorderH)
      let maxW = max(minW, rawMaxW)
      let minH = max(rawMinH, spec.paddingAndBorderV)
      let maxH = max(minH, rawMaxH)
      minMains[i] = isRow ? minW : minH
      maxMains[i] = isRow ? maxW : maxH
      minCrosses[i] = isRow ? minH : minW
      maxCrosses[i] = isRow ? maxH : maxW
      mainMargins[i] = isRow ? spec.marginH : spec.marginV
      crossMargins[i] = isRow ? spec.marginV : spec.marginH

      let rawSelf = spec.alignSelf ?? ""
      effectiveAligns[i] =
        (rawSelf.isEmpty || rawSelf == "auto")
        ? (alignItems.isEmpty ? "stretch" : alignItems)
        : rawSelf
      // An `auto` cross-axis margin wins over `stretch` (CSS Flexbox §9.4 step 11); placement
      // positions the item from its `auto` margins instead of `align-self`.
      let (_, _, autoCrossStart, autoCrossEnd) = autoMargins(spec)
      if autoCrossStart || autoCrossEnd {
        effectiveAligns[i] = "flex-start"
      }

      let expW: CGFloat? = {
        if let d = spec.widthCg { return max(spec.paddingAndBorderH, d) }
        if let f = spec.widthFraction, let cw = definiteW ?? proposedW, cw.isFinite {
          return max(spec.paddingAndBorderH, cw * f)
        }
        return nil
      }()
      let expH: CGFloat? = {
        if let d = spec.heightCg { return max(spec.paddingAndBorderV, d) }
        if let f = spec.heightFraction, let ch = definiteH, ch.isFinite {
          return max(spec.paddingAndBorderV, ch * f)
        }
        return nil
      }()
      explicitInnerMains[i] = isRow ? expW : expH
      explicitInnerCrosses[i] = isRow ? expH : expW

      let padBorderMain = isRow ? spec.paddingAndBorderH : spec.paddingAndBorderV
      let explicitBasis: CGFloat? = {
        if let d = spec.flexBasisCg { return max(padBorderMain, d) }
        if let f = spec.flexBasisFraction,
          let cm = containerMain ?? (isRow ? proposedW : proposedH), cm.isFinite
        {
          return max(padBorderMain, cm * f)
        }
        return nil
      }()

      if spec.flexGrow > 0.0 && containerMain != nil && explicitBasis == nil {
        applyAutoMinMain(i)
        flexBaseMains[i] = padBorderMain
        innerBaseMains[i] = Self.clamp(padBorderMain, min: minMains[i], max: maxMains[i])
      } else if let eb = explicitBasis {
        if explicitInnerMains[i].map({ eb < $0 }) ?? true {
          applyAutoMinMain(i)
        }
        flexBaseMains[i] = eb
        innerBaseMains[i] = Self.clamp(eb, min: minMains[i], max: maxMains[i])
      } else if let em = explicitInnerMains[i] {
        flexBaseMains[i] = em
        innerBaseMains[i] = Self.clamp(em, min: minMains[i], max: maxMains[i])
      } else {
        let crossProposalForMeasure: CGFloat? = {
          if let ec = explicitInnerCrosses[i] {
            return Self.clamp(ec, min: minCrosses[i], max: maxCrosses[i]) + crossMargins[i]
          }
          if effectiveAligns[i] == "stretch", let cc = containerCross {
            return Self.clamp(
              max(0.0, cc - crossMargins[i]), min: minCrosses[i], max: maxCrosses[i])
              + crossMargins[i]
          }
          if !isRow, let pw = proposedW, pw.isFinite {
            return pw
          }
          return nil
        }()
        let measureMain: CGFloat? = isMinContentQuery ? 0 : nil
        let mProposal =
          isRow
          ? ProposedViewSize(width: measureMain, height: crossProposalForMeasure)
          : ProposedViewSize(width: crossProposalForMeasure, height: measureMain)
        let sz = subviews[flow[i]].sizeThatFits(mProposal)
        preMeasuredSizes[i] = sz
        let rawInnerMain = max(0.0, (isRow ? sz.width : sz.height) - mainMargins[i])
        flexBaseMains[i] = rawInnerMain
        innerBaseMains[i] = Self.clamp(rawInnerMain, min: minMains[i], max: maxMains[i])
      }
    }

    // Partition into flex lines.
    var lineIndicesList: [[Int]] = []
    if !isWrap || !maxMainBound.isFinite {
      lineIndicesList.append(Array(0..<count))
    } else {
      var currentLine: [Int] = []
      var currentMain: CGFloat = 0.0
      for i in 0..<count {
        let itemOuterBase = innerBaseMains[i] + mainMargins[i]
        let neededGap = currentLine.isEmpty ? 0.0 : mainGap
        if !currentLine.isEmpty && currentMain + neededGap + itemOuterBase > maxMainBound + 0.01 {
          lineIndicesList.append(currentLine)
          currentLine = [i]
          currentMain = itemOuterBase
        } else {
          currentLine.append(i)
          currentMain += neededGap + itemOuterBase
        }
      }
      if !currentLine.isEmpty {
        lineIndicesList.append(currentLine)
      }
    }

    var solvedLines: [LineLayout] = []
    solvedLines.reserveCapacity(lineIndicesList.count)

    for lineIdxs in lineIndicesList {
      let lineCount = lineIdxs.count
      let lineGaps = mainGap * CGFloat(max(0, lineCount - 1))
      let lineMargins = lineIdxs.reduce(CGFloat(0.0)) { $0 + mainMargins[$1] }

      var innerMains = [CGFloat](repeating: 0.0, count: lineCount)
      var frozen = [Bool](repeating: false, count: lineCount)
      var sumBaseInner = lineIdxs.reduce(CGFloat(0.0)) { $0 + innerBaseMains[$1] }
      let canFlex =
        !isMinContentQuery
        && (containerMain != nil || (sumBaseInner + lineMargins + lineGaps > maxMainBound))
      let targetOuterMain = containerMain ?? maxMainBound
      let availableInnerMain =
        targetOuterMain.isFinite ? max(0.0, targetOuterMain - lineGaps - lineMargins) : sumBaseInner
      if !isWrap && isRow && lineCount > 1 && canFlex && targetOuterMain.isFinite
        && availableInnerMain < sumBaseInner
      {
        for idx in lineIdxs {
          if explicitInnerMains[idx] == nil
            && specs[idx].flexBasisCg == nil
            && specs[idx].flexBasisFraction == nil
            && specs[idx].flexGrow <= 0.0
            && specs[idx].flexShrink > 0.0
          {
            applyAutoMinMain(idx)
            innerBaseMains[idx] = Self.clamp(
              flexBaseMains[idx], min: minMains[idx], max: maxMains[idx])
          }
        }
        sumBaseInner = lineIdxs.reduce(CGFloat(0.0)) { $0 + innerBaseMains[$1] }
      }
      let isGrowing = availableInnerMain >= sumBaseInner

      for (pos, idx) in lineIdxs.enumerated() {
        innerMains[pos] = innerBaseMains[idx]
        let factor = isGrowing ? specs[idx].flexGrow : specs[idx].flexShrink
        let violatesClamp =
          isGrowing
          ? (flexBaseMains[idx] > innerBaseMains[idx])
          : (flexBaseMains[idx] < innerBaseMains[idx])
        if !canFlex || factor <= 0.0 || violatesClamp {
          innerMains[pos] = Self.clamp(innerBaseMains[idx], min: minMains[idx], max: maxMains[idx])
          frozen[pos] = true
        }
      }

      if canFlex && targetOuterMain.isFinite {
        for _ in 0..<(lineCount + 1) {
          if frozen.allSatisfy({ $0 }) { break }
          var usedFrozen: CGFloat = 0.0
          var unfrozenBase: CGFloat = 0.0
          var totalGrow: CGFloat = 0.0
          var totalShrinkFactor: CGFloat = 0.0
          var totalScaledShrink: CGFloat = 0.0
          for (pos, idx) in lineIdxs.enumerated() {
            if frozen[pos] {
              usedFrozen += innerMains[pos]
            } else {
              let base = flexBaseMains[idx]
              unfrozenBase += base
              if isGrowing {
                totalGrow += specs[idx].flexGrow
              } else {
                let effectiveBasis = max(base, 1.0)
                totalShrinkFactor += specs[idx].flexShrink
                totalScaledShrink += specs[idx].flexShrink * effectiveBasis
              }
            }
          }
          let freeSpace = availableInnerMain - usedFrozen - unfrozenBase
          if (isGrowing && (freeSpace <= 0.0 || totalGrow <= 0.0))
            || (!isGrowing && (freeSpace >= 0.0 || totalScaledShrink <= 0.0))
          {
            for (pos, idx) in lineIdxs.enumerated() where !frozen[pos] {
              innerMains[pos] = Self.clamp(
                innerBaseMains[idx], min: minMains[idx], max: maxMains[idx])
              frozen[pos] = true
            }
            break
          }

          // CSS Flexbox §9.7 steps 4c-e: clamp every tentative size, then freeze by the sign of
          // the total violation -- only the min violators when it is positive, only the max
          // violators when it is negative, everyone when it is zero -- and redistribute.
          var tentative = [CGFloat](repeating: 0.0, count: lineCount)
          var raw = [CGFloat](repeating: 0.0, count: lineCount)
          var totalViolation: CGFloat = 0.0
          for (pos, idx) in lineIdxs.enumerated() where !frozen[pos] {
            let base = flexBaseMains[idx]
            let rawTarget: CGFloat
            if isGrowing {
              let growDenom = max(totalGrow, 1.0)
              rawTarget = base + freeSpace * (specs[idx].flexGrow / growDenom)
            } else {
              let effectiveBasis = max(base, 1.0)
              let scaled = specs[idx].flexShrink * effectiveBasis
              let effectiveFree =
                totalShrinkFactor < 1.0 ? freeSpace * totalShrinkFactor : freeSpace
              rawTarget = max(0.0, base + effectiveFree * (scaled / totalScaledShrink))
            }
            let clamped = Self.clamp(rawTarget, min: minMains[idx], max: maxMains[idx])
            tentative[pos] = clamped
            raw[pos] = rawTarget
            totalViolation += clamped - rawTarget
          }
          if abs(totalViolation) <= 0.01 {
            for pos in 0..<lineCount where !frozen[pos] {
              innerMains[pos] = tentative[pos]
              frozen[pos] = true
            }
            break
          }
          for pos in 0..<lineCount where !frozen[pos] {
            let violation = tentative[pos] - raw[pos]
            // Strict signs: a nonzero total always has a violator of its sign, so every pass
            // freezes at least one item and the loop bound is never what ends it.
            let freeze = totalViolation > 0 ? violation > 0 : violation < 0
            if freeze {
              innerMains[pos] = tentative[pos]
              frozen[pos] = true
            }
          }
        }
      }

      var outerMains = [CGFloat](repeating: 0.0, count: lineCount)
      var outerCrosses = [CGFloat](repeating: 0.0, count: lineCount)
      var lineAligns = [String](repeating: "stretch", count: lineCount)
      var itemBaselines = [CGFloat](repeating: 0.0, count: lineCount)
      var maxCrossOnLine: CGFloat = 0.0
      var maxAscent: CGFloat = 0.0
      var maxDescent: CGFloat = 0.0
      var hasBaselineItem = false

      for (pos, idx) in lineIdxs.enumerated() {
        let outerMain = innerMains[pos] + mainMargins[idx]
        outerMains[pos] = outerMain
        lineAligns[pos] = effectiveAligns[idx]

        let innerCross: CGFloat = {
          if let ec = explicitInnerCrosses[idx] {
            return Self.clamp(ec, min: minCrosses[idx], max: maxCrosses[idx])
          }
          if isRow, let ar = specs[idx].aspectRatio, ar > 0.0, innerMains[pos] > 0.0 {
            return Self.clamp(innerMains[pos] / ar, min: minCrosses[idx], max: maxCrosses[idx])
          }
          if !isRow, let ar = specs[idx].aspectRatio, ar > 0.0, innerMains[pos] > 0.0 {
            return Self.clamp(innerMains[pos] * ar, min: minCrosses[idx], max: maxCrosses[idx])
          }
          if !isRow && effectiveAligns[idx] == "stretch", let cc = containerCross {
            return Self.clamp(
              max(0.0, cc - crossMargins[idx]), min: minCrosses[idx], max: maxCrosses[idx])
          }
          let measured: CGSize
          if let pre = preMeasuredSizes[idx],
            abs((isRow ? pre.width : pre.height) - outerMain) <= 0.5
          {
            measured = pre
          } else {
            let prop =
              isRow
              ? ProposedViewSize(width: outerMain, height: nil)
              : ProposedViewSize(width: nil, height: outerMain)
            measured = subviews[flow[idx]].sizeThatFits(prop)
          }
          let rawInnerCross = max(
            0.0, (isRow ? measured.height : measured.width) - crossMargins[idx])
          return Self.clamp(rawInnerCross, min: minCrosses[idx], max: maxCrosses[idx])
        }()

        let outerCross = innerCross + crossMargins[idx]
        outerCrosses[pos] = outerCross
        if outerCross > maxCrossOnLine {
          maxCrossOnLine = outerCross
        }
        if isRow && !isWrapReverse && lineAligns[pos] == "baseline" {
          hasBaselineItem = true
          let prop = ProposedViewSize(width: outerMain, height: outerCross)
          let rawBl = subviews[flow[idx]].dimensions(in: prop)[.firstTextBaseline]
          let itemBl = rawBl.isFinite ? min(max(0.0, rawBl), outerCross) : outerCross
          itemBaselines[pos] = itemBl
          if itemBl > maxAscent { maxAscent = itemBl }
          let descent = outerCross - itemBl
          if descent > maxDescent { maxDescent = descent }
        }
      }

      if hasBaselineItem && maxAscent + maxDescent > maxCrossOnLine {
        maxCrossOnLine = maxAscent + maxDescent
      }

      let lineCross: CGFloat = {
        if lineIndicesList.count == 1, let cc = containerCross {
          return cc
        }
        return maxCrossOnLine
      }()

      for (pos, idx) in lineIdxs.enumerated() {
        if lineAligns[pos] == "stretch" && explicitInnerCrosses[idx] == nil {
          let stretchedInner = Self.clamp(
            max(0.0, lineCross - crossMargins[idx]),
            min: minCrosses[idx],
            max: maxCrosses[idx]
          )
          outerCrosses[pos] = stretchedInner + crossMargins[idx]
        }
      }

      let lineMainUsed = outerMains.reduce(0.0, +) + lineGaps
      solvedLines.append(
        LineLayout(
          indices: lineIdxs,
          outerMainSizes: outerMains,
          outerCrossSizes: outerCrosses,
          effectiveAligns: lineAligns,
          lineMainUsed: lineMainUsed,
          lineCross: lineCross,
          maxBaseline: maxAscent,
          itemBaselines: itemBaselines
        )
      )
    }

    // CSS align-content: stretch (default) for multi-line flex containers with a definite cross size.
    if solvedLines.count > 1, let cc = containerCross,
      alignContent.isEmpty || alignContent == "stretch" || alignContent == "normal"
    {
      let crossGaps = crossGap * CGFloat(max(0, solvedLines.count - 1))
      let usedCross = solvedLines.reduce(CGFloat(0.0)) { $0 + $1.lineCross } + crossGaps
      if cc > usedCross {
        let extraPerLine = (cc - usedCross) / CGFloat(solvedLines.count)
        for lineIdx in 0..<solvedLines.count {
          let newLineCross = solvedLines[lineIdx].lineCross + extraPerLine
          solvedLines[lineIdx].lineCross = newLineCross
          for (pos, idx) in solvedLines[lineIdx].indices.enumerated() {
            if solvedLines[lineIdx].effectiveAligns[pos] == "stretch"
              && explicitInnerCrosses[idx] == nil
            {
              let stretchedInner = Self.clamp(
                max(0.0, newLineCross - crossMargins[idx]),
                min: minCrosses[idx],
                max: maxCrosses[idx]
              )
              solvedLines[lineIdx].outerCrossSizes[pos] = stretchedInner + crossMargins[idx]
            }
          }
        }
      }
    }

    // If a single-line vertical stack had an indefinite cross axis (`containerCross == nil`),
    // stretch any `stretch`-aligned children to the widest child (`lineCross`).
    let maxMainAcrossLines = solvedLines.map(\.lineMainUsed).max() ?? 0.0
    let totalCrossUsed =
      solvedLines.reduce(CGFloat(0.0)) { $0 + $1.lineCross }
      + crossGap * CGFloat(max(0, solvedLines.count - 1))

    let finalMain =
      scrollMain.map { max($0, maxMainAcrossLines) } ?? containerMain ?? maxMainAcrossLines
    let finalCross = containerCross ?? totalCrossUsed
    let finalSize =
      isRow
      ? CGSize(width: finalMain, height: finalCross)
      : CGSize(width: finalCross, height: finalMain)

    return SolvedLayout(
      size: finalSize,
      flow: flow,
      lines: solvedLines,
      mainGap: mainGap,
      crossGap: crossGap
    )
  }

  func sizeThatFits(
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGSize {
    solve(proposal: proposal, subviews: subviews).size
  }

  func placeSubviews(
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) {
    let placeProposal = ProposedViewSize(
      width: bounds.width,
      height: bounds.height
    )
    let solved = solve(proposal: placeProposal, subviews: subviews)
    let containerMain = isRow ? bounds.width : bounds.height
    let containerCross = isRow ? bounds.height : bounds.width
    let specs = solved.flow.map { subviews[$0][FlexItemLayoutKey.self] }

    var crossCursor: CGFloat = 0.0
    var effectiveCrossGap: CGFloat = solved.crossGap
    if solved.lines.count > 1 {
      let linesOnlyCross = solved.lines.reduce(CGFloat(0.0)) { $0 + $1.lineCross }
      let freeCrossWithGaps =
        containerCross - (linesOnlyCross + solved.crossGap * CGFloat(solved.lines.count - 1))
      let freeCrossWithoutGaps = containerCross - linesOnlyCross
      switch alignContent {
      case "flex-end", "end", "bottom":
        crossCursor = max(0.0, freeCrossWithGaps)
      case "center", "middle":
        crossCursor = max(0.0, freeCrossWithGaps) * 0.5
      case "space-between":
        if freeCrossWithoutGaps > 0.0 {
          effectiveCrossGap = max(
            solved.crossGap, freeCrossWithoutGaps / CGFloat(solved.lines.count - 1))
        }
      case "space-around":
        if freeCrossWithoutGaps > 0.0 {
          let step = freeCrossWithoutGaps / CGFloat(solved.lines.count)
          crossCursor = step * 0.5
          effectiveCrossGap = step
        }
      case "space-evenly":
        if freeCrossWithoutGaps > 0.0 {
          let step = freeCrossWithoutGaps / CGFloat(solved.lines.count + 1)
          crossCursor = step
          effectiveCrossGap = step
        }
      default:
        break
      }
    }
    for line in solved.lines {
      let lineCount = line.indices.count
      let itemsOnlyMain = line.outerMainSizes.reduce(0.0, +)
      let freeWithGaps = containerMain - line.lineMainUsed
      let freeWithoutGaps = containerMain - itemsOnlyMain
      let lineCrossStart =
        isWrapReverse ? (containerCross - crossCursor - line.lineCross) : crossCursor

      var mainCursor: CGFloat = 0.0
      var effectiveGap: CGFloat = solved.mainGap

      // CSS Flexbox §8.1: positive free space goes to the line's `auto` main-axis margins, in equal
      // shares, before `justify-content`, which then has nothing left to distribute.
      var autoMainCount = 0
      for idx in line.indices {
        let (start, end, _, _) = autoMargins(specs[idx])
        if start { autoMainCount += 1 }
        if end { autoMainCount += 1 }
      }
      let autoMainShare: CGFloat =
        (autoMainCount > 0 && freeWithGaps > 0.0) ? freeWithGaps / CGFloat(autoMainCount) : 0.0

      switch autoMainShare > 0.0 ? "" : justifyContent {
      case "flex-end", "end":
        mainCursor = freeWithGaps
      case "right":
        let isPhysRightAtStart = isRow && ((layoutDirection == .rightToLeft) != isReverse)
        mainCursor = isPhysRightAtStart ? 0.0 : freeWithGaps
      case "left":
        let isPhysLeftAtStart = isRow && ((layoutDirection == .leftToRight) != isReverse)
        mainCursor = isPhysLeftAtStart ? 0.0 : freeWithGaps
      case "center":
        mainCursor = freeWithGaps * 0.5
      case "space-between":
        if lineCount > 1 && freeWithoutGaps > 0.0 {
          effectiveGap = max(solved.mainGap, freeWithoutGaps / CGFloat(lineCount - 1))
        }
      case "space-around":
        if lineCount > 0 && freeWithoutGaps > 0.0 {
          let step = freeWithoutGaps / CGFloat(lineCount)
          mainCursor = step * 0.5
          effectiveGap = step
        }
      case "space-evenly":
        if lineCount > 0 && freeWithoutGaps > 0.0 {
          let step = freeWithoutGaps / CGFloat(lineCount + 1)
          mainCursor = step
          effectiveGap = step
        }
      default:
        break
      }

      for pos in 0..<lineCount {
        let idx = line.indices[pos]
        let outerMain = line.outerMainSizes[pos]
        let outerCross = line.outerCrossSizes[pos]
        let align = line.effectiveAligns[pos]
        let (autoMainStart, autoMainEnd, autoCrossStart, autoCrossEnd) = autoMargins(specs[idx])
        if autoMainStart { mainCursor += autoMainShare }

        let crossOffset: CGFloat = {
          if autoCrossStart || autoCrossEnd {
            let freeCross = max(0.0, line.lineCross - outerCross)
            if autoCrossStart && autoCrossEnd { return freeCross * 0.5 }
            return autoCrossStart ? freeCross : 0.0
          }
          switch align {
          case "baseline":
            if isRow {
              return isWrapReverse
                ? (line.lineCross - outerCross)
                : max(0.0, line.maxBaseline - line.itemBaselines[pos])
            }
            return isWrapReverse ? (line.lineCross - outerCross) : 0.0
          case "center", "middle":
            return (line.lineCross - outerCross) * 0.5
          case "flex-end", "end", "bottom":
            return isWrapReverse ? 0.0 : (line.lineCross - outerCross)
          case "flex-start", "start", "top":
            return isWrapReverse ? (line.lineCross - outerCross) : 0.0
          case "right":
            let atZero = !isRow && ((layoutDirection == .rightToLeft) != isWrapReverse)
            return atZero ? 0.0 : (line.lineCross - outerCross)
          case "left":
            let atZero = !isRow && ((layoutDirection == .leftToRight) != isWrapReverse)
            return atZero ? 0.0 : (line.lineCross - outerCross)
          default:
            return isWrapReverse ? (line.lineCross - outerCross) : 0.0
          }
        }()

        let placedMain = isReverse ? (containerMain - mainCursor - outerMain) : mainCursor
        let itemX = bounds.minX + (isRow ? placedMain : (lineCrossStart + crossOffset))
        let itemY = bounds.minY + (isRow ? (lineCrossStart + crossOffset) : placedMain)
        let itemW = isRow ? outerMain : outerCross
        let itemH = isRow ? outerCross : outerMain

        subviews[solved.flow[idx]].place(
          at: CGPoint(x: itemX, y: itemY),
          anchor: .topLeading,
          proposal: ProposedViewSize(width: itemW, height: itemH)
        )

        mainCursor += outerMain + effectiveGap
        if autoMainEnd { mainCursor += autoMainShare }
      }

      crossCursor += line.lineCross + effectiveCrossGap
    }

    if solved.flow.count < subviews.count {
      placeAbsoluteSubviews(in: bounds, subviews: subviews)
    }
  }

  func explicitAlignment(
    of guide: VerticalAlignment,
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGFloat? {
    guard guide == .firstTextBaseline else { return nil }
    let placeProposal = ProposedViewSize(width: bounds.width, height: bounds.height)
    let solved = solve(proposal: placeProposal, subviews: subviews)
    guard let firstLine = solved.lines.first, !firstLine.indices.isEmpty else { return nil }
    if isRow && !isWrapReverse && firstLine.maxBaseline > 0.0 {
      return bounds.minY + firstLine.maxBaseline
    }
    let firstPos = 0
    let firstIdx = firstLine.indices[firstPos]
    let outerMain = firstLine.outerMainSizes[firstPos]
    let outerCross = firstLine.outerCrossSizes[firstPos]
    let itemW = isRow ? outerMain : outerCross
    let itemH = isRow ? outerCross : outerMain
    let childBl =
      subviews[solved.flow[firstIdx]].dimensions(
        in: ProposedViewSize(width: itemW, height: itemH))[guide]
    guard childBl.isFinite else { return nil }
    return bounds.minY + childBl
  }

  /// Places `position: absolute` children. Each fills the container's box and positions itself in
  /// it by its insets (`AbsolutePositioningModifier`: alignment + offset). On an axis with no inset
  /// CSS uses the static position, where it would sit as the container's only item
  /// (`justify-content` on the main axis, `align-self`/`align-items` on the cross axis), so the box
  /// is shifted to put the content there from where its alignment would.
  private func placeAbsoluteSubviews(in bounds: CGRect, subviews: Subviews) {
    for sub in subviews {
      if sub[SuspenseHiddenLayoutKey.self] {
        // Hidden pending-suspense content: mounted, but given no box.
        sub.place(at: bounds.origin, anchor: .topLeading, proposal: .zero)
        continue
      }
      let spec = sub[FlexItemLayoutKey.self]
      guard spec.isAbsolute else { continue }
      var dx: CGFloat = 0.0
      var dy: CGFloat = 0.0
      if !spec.absoluteFillsContainer, !spec.absoluteHasInsetH || !spec.absoluteHasInsetV {
        let content = sub.sizeThatFits(.unspecified)
        let rawSelf = spec.alignSelf ?? ""
        let align =
          (rawSelf.isEmpty || rawSelf == "auto")
          ? (alignItems.isEmpty ? "stretch" : alignItems) : rawSelf
        func crossStatic(_ free: CGFloat) -> CGFloat {
          switch align {
          case "center", "middle": return free * 0.5
          case "flex-end", "end", "bottom": return free
          case "right": return (!isRow && layoutDirection == .rightToLeft) ? 0.0 : free
          case "left": return (!isRow && layoutDirection == .rightToLeft) ? free : 0.0
          default: return 0.0
          }
        }
        func mainStatic(_ free: CGFloat) -> CGFloat {
          switch justifyContent {
          case "flex-end", "end": return free
          case "right": return (isRow && layoutDirection == .rightToLeft) ? 0.0 : free
          case "left": return (isRow && layoutDirection == .rightToLeft) ? free : 0.0
          case "center", "space-around", "space-evenly": return free * 0.5
          default: return 0.0
          }
        }
        let freeW = bounds.width - content.width
        let freeH = bounds.height - content.height
        // Where the node's alignment puts the content on an inset-free axis: centred when the other
        // axis has an inset (`.leading`/`.trailing`/`.top`/`.bottom`), else top-leading.
        if !spec.absoluteHasInsetH {
          let target = isRow ? mainStatic(freeW) : crossStatic(freeW)
          let aligned = spec.absoluteHasInsetV ? freeW * 0.5 : 0.0
          dx = target - aligned
        }
        if !spec.absoluteHasInsetV {
          let target = isRow ? crossStatic(freeH) : mainStatic(freeH)
          let aligned = spec.absoluteHasInsetH ? freeH * 0.5 : 0.0
          dy = target - aligned
        }
      }
      sub.place(
        at: CGPoint(x: bounds.minX + dx, y: bounds.minY + dy),
        anchor: .topLeading,
        proposal: ProposedViewSize(width: bounds.width, height: bounds.height)
      )
    }
  }
}
