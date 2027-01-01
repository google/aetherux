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

extension ComponentRegistry {
  internal func registerLayoutComponents() {
    register(nodeType: .stack) { node, context in
      let vp = context.vp
      return AnyView(
        renderAetherStackNode(
          node: node, vp: vp, flags: node.renderFlags(vp: vp), context: context))
    }

    register(nodeType: .box) { node, context in
      AnyView(renderAetherBoxNode(node: node, vp: context.vp, context: context))
    }

    // `<meter>` (a BOX with SemanticTag METER, or the `meter` role JSX gives `<Gauge>`) and
    // `<details>` (a BOX with SemanticTag DETAILS, whose SUMMARY child is the disclosure label)
    // render through these builders; `semanticBoxBuilderKey` picks them.
    let gaugeBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let rawVal =
        node.progressVal(vp: vp) ?? node.textValueStr(vp: vp).flatMap { Double($0) } ?? 0.0
      let range = sanitizeNumericRange(
        min: node.minNumberVal(vp: vp), max: node.maxNumberVal(vp: vp), step: nil)
      let minVal = range.min
      let maxVal = range.max
      // `Gauge` traps on a value outside its range or on NaN, so clamp before handing it over.
      let val = rawVal.isFinite ? min(max(rawVal, minVal), maxVal) : minVal
      let low = node.meterLowVal(vp: vp)
      let high = node.meterHighVal(vp: vp)
      let optimum = node.meterOptimumVal(vp: vp)

      // The native `Gauge`, tinted with the theme's success / warning / error for the optimum /
      // suboptimum / even-less-good regions (web's `<meter>` colors).
      let colors = aetherThemeColors()
      var tintColor: Color = colors.success
      if let opt = optimum, let hi = high, let lo = low {
        if opt >= hi {
          tintColor = val >= hi ? colors.success : (val >= lo ? colors.warning : colors.error)
        } else if opt <= lo {
          tintColor = val <= lo ? colors.success : (val <= hi ? colors.warning : colors.error)
        } else {
          tintColor = (val >= lo && val <= hi) ? colors.success : colors.warning
        }
      }

      return AnyView(
        Gauge(value: val, in: minVal...maxVal) {
          EmptyView()
        }
        .tint(tintColor)
      )
    }
    register(type: semanticMeterBuilderKey, builder: gaugeBuilder)

    let detailsBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let kids = node.children(vp: vp)
      let summaryNode =
        kids.first { child in
          child.semanticTagValue(vp: vp) == .summary || child.nodeType(vp: vp) == .text
        } ?? kids.first
      let otherChildren: [UpbNode]
      if let summary = summaryNode {
        otherChildren = kids.filter { $0 != summary }
      } else {
        otherChildren = kids
      }
      let isOpenAttr = node.detailsOpenVal(vp: vp) ?? false
      return AnyView(
        DetailsView(
          node: node,
          context: context,
          summaryNode: summaryNode,
          otherChildren: otherChildren,
          isOpenAttr: isOpenAttr
        )
      )
    }
    register(type: semanticDetailsBuilderKey, builder: detailsBuilder)

  }
}

/// Stateful `<details>` container matching Android `detailsBuilder` (`LayoutComponents.kt`):
/// a vertical column whose `<summary>` child spans the full width and toggles `isOpen` when
/// tapped, and whose remaining children render when `isOpen` is true.
private struct DetailsView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  let summaryNode: UpbNode?
  let otherChildren: [UpbNode]
  let isOpenAttr: Bool
  @State private var isOpen: Bool

  init(
    node: UpbNode,
    context: SwiftUIComponentContext,
    summaryNode: UpbNode?,
    otherChildren: [UpbNode],
    isOpenAttr: Bool
  ) {
    self.node = node
    self.context = context
    self.summaryNode = summaryNode
    self.otherChildren = otherChildren
    self.isOpenAttr = isOpenAttr
    self._isOpen = State(initialValue: isOpenAttr)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      if let summary = summaryNode {
        RenderSwiftUINode(
          node: summary,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          parentType: .box,
          parentDirection: STACK_DIRECTION_UNSPECIFIED,
          parent: node,
          renderEnv: context.renderEnv
        )
        .contentShape(Rectangle())
        .onTapGesture {
          isOpen.toggle()
        }
      } else {
        Text("Details")
          .frame(maxWidth: .infinity, alignment: .leading)
          .contentShape(Rectangle())
          .onTapGesture {
            isOpen.toggle()
          }
      }
      if isOpen {
        ForEach(identifiedSiblings(otherChildren, vp: context.vp)) { sibling in
          RenderSwiftUINode(
            node: sibling.node,
            viewportState: context.viewportState,
            stateStore: context.stateStore,
            navigationListener: context.navigationListener,
            parentType: .box,
            parentDirection: STACK_DIRECTION_UNSPECIFIED,
            parent: node,
            renderEnv: context.renderEnv
          )
        }
      }
    }
    .onChange(of: isOpenAttr) { _, newValue in
      isOpen = newValue
    }
  }
}

/// Left-to-right flow layout for `flexWrap="wrap"` stacks: rows fill up to the proposed width and
/// wrap onto the next line, like CSS flex wrapping. A proper `Layout` replaces the alignment-guide
/// trick (`WrappingHStack`), which mutated captured state during layout and needed a GeometryReader
/// round trip to report its own height.
struct FlowLayout: Layout {
  var spacing: CGFloat = 0
  var lineSpacing: CGFloat? = nil

  struct Cache {
    var sizes: [CGSize] = []
  }

  func makeCache(subviews: Subviews) -> Cache {
    Cache(sizes: subviews.map { $0.sizeThatFits(.unspecified) })
  }

  func updateCache(_ cache: inout Cache, subviews: Subviews) {
    cache.sizes = subviews.map { $0.sizeThatFits(.unspecified) }
  }

  private func rows(fitting width: CGFloat, sizes: [CGSize]) -> [(
    range: Range<Int>, height: CGFloat
  )] {
    var result: [(range: Range<Int>, height: CGFloat)] = []
    var rowStart = 0
    var rowWidth: CGFloat = 0
    var rowHeight: CGFloat = 0
    for (i, size) in sizes.enumerated() {
      let needed = rowWidth == 0 ? size.width : rowWidth + spacing + size.width
      if needed > width && i > rowStart {
        result.append((rowStart..<i, rowHeight))
        rowStart = i
        rowWidth = size.width
        rowHeight = size.height
      } else {
        rowWidth = needed
        rowHeight = max(rowHeight, size.height)
      }
    }
    if rowStart < sizes.count {
      result.append((rowStart..<sizes.count, rowHeight))
    }
    return result
  }

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGSize {
    let width = proposal.width ?? .infinity
    let laidOut = rows(fitting: width, sizes: cache.sizes)
    let gap = lineSpacing ?? spacing
    let height =
      laidOut.reduce(CGFloat(0)) { $0 + $1.height } + gap * CGFloat(max(0, laidOut.count - 1))
    let maxRowWidth = laidOut.reduce(CGFloat(0)) { acc, row in
      let w =
        row.range.reduce(CGFloat(0)) { $0 + cache.sizes[$1].width }
        + spacing * CGFloat(max(0, row.range.count - 1))
      return max(acc, w)
    }
    let finalWidth = width.isFinite ? width : maxRowWidth
    return CGSize(width: finalWidth, height: height)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache
  ) {
    let laidOut = rows(fitting: bounds.width, sizes: cache.sizes)
    let gap = lineSpacing ?? spacing
    var y = bounds.minY
    for row in laidOut {
      var x = bounds.minX
      for i in row.range {
        let size = cache.sizes[i]
        subviews[i].place(
          at: CGPoint(x: x, y: y), anchor: .topLeading, proposal: ProposedViewSize(size))
        x += size.width + spacing
      }
      y += row.height + gap
    }
  }
}

/// Vertical column layout for block-containing `<li>` content beside the list marker.
///
/// Unlike SwiftUI's `VStack`, this layout:
/// 1. Reports `.infinity` width on unbounded (`width: .infinity`) flexibility probes when
///    `fillsWidth` is true, so the enclosing `HStack` allocates all remaining row width after the
///    bullet marker instead of clamping nested `<ul>`/`<p>` blocks to the inline prefix's natural
///    width.
/// 2. Always measures and places children with `height: nil`, preventing SwiftUI's `VStack`
///    `width: nil` single-line height cache from passing a finite height bound into nested
///    `FlexStackLayout` lists and triggering `flex-shrink` vertical overlap.
private struct ListItemColumnLayout: Layout {
  var spacing: CGFloat = 4
  var fillsWidth: Bool = true
  var layoutDirection: SwiftUI.LayoutDirection = .leftToRight

  func sizeThatFits(
    proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) -> CGSize {
    guard !subviews.isEmpty else { return .zero }
    let pw = proposal.width ?? .infinity
    let childWidth: CGFloat? = pw.isFinite ? pw : nil
    var totalHeight: CGFloat = 0
    var maxChildWidth: CGFloat = 0
    for (idx, subview) in subviews.enumerated() {
      let sz = subview.sizeThatFits(ProposedViewSize(width: childWidth, height: nil))
      if sz.width.isFinite {
        maxChildWidth = max(maxChildWidth, sz.width)
      }
      if sz.height.isFinite {
        totalHeight += sz.height
      }
      if idx > 0 {
        totalHeight += spacing
      }
    }
    let resolvedWidth: CGFloat
    if !pw.isFinite {
      resolvedWidth = fillsWidth ? .infinity : maxChildWidth
    } else if pw <= 0 {
      resolvedWidth = 0
    } else {
      resolvedWidth = fillsWidth ? pw : min(maxChildWidth, pw)
    }
    return CGSize(width: resolvedWidth, height: totalHeight)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    guard !subviews.isEmpty else { return }
    let availW: CGFloat? = bounds.width.isFinite && bounds.width > 0 ? bounds.width : nil
    let isRtl = layoutDirection == .rightToLeft
    let x = isRtl ? bounds.maxX : bounds.minX
    let anchor: UnitPoint = isRtl ? .topTrailing : .topLeading
    var y = bounds.minY
    for subview in subviews {
      let sz = subview.sizeThatFits(ProposedViewSize(width: availW, height: nil))
      let placeW: CGFloat?
      if let w = availW {
        placeW = fillsWidth ? w : min(sz.width, w)
      } else {
        placeW = sz.width.isFinite ? sz.width : nil
      }
      subview.place(
        at: CGPoint(x: x, y: y),
        anchor: anchor,
        proposal: ProposedViewSize(width: placeW, height: sz.height)
      )
      y += sz.height + spacing
    }
  }
}

/// Allowed flags on an inner pure-layout `STACK` when unwrapping `Stack -> Stack` chains.
/// Bit 40 (`RENDER_FLAG_MAY_BE_INVALIDATED`) must be clear so the inner stack has no authored id,
/// reactive bindings, or class selectors that could be targeted independently at runtime.
private let flattenableInnerStackAllowedFlags: UInt64 =
  RENDER_FLAG_HAS_LAYOUT_STYLE
  | RENDER_FLAG_HAS_CONTAINER_LAYOUT
  | STYLE_MASK_PADDING
  | RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE
  | RENDER_FLAG_FLATTENABLE

private struct UnwrappedStackChain {
  let effectiveNode: UpbNode
  let effectiveFlags: UInt64
  let accumulatedPadding: EdgeInsets
  let hasAccumulatedPadding: Bool
  let innerFillsWidth: Bool
}

@inline(__always)
private func unwrapPureLayoutStackChain(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  precomputed: Bool,
  context: SwiftUIComponentContext
) -> UnwrappedStackChain {
  var effectiveNode = node
  var effectiveFlags = flags
  var accumulatedPadding = EdgeInsets()
  var hasAccumulatedPadding = false
  var innerFillsWidth = false

  if PerfFlags.flattenBoxStack && !PerfFlags.captureLayoutBounds,
    precomputed,
    !ComponentRegistry.shared.hasHostOverride(for: .stack)
  {
    while effectiveNode.childCount(vp: vp) == 1 {
      let outerInvalid =
        (effectiveFlags
          & (RENDER_FLAG_IS_HORIZONTAL_STACK | RENDER_FLAG_HAS_FLEX_WRAP
            | RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS))
        != 0
        || effectiveNode.flexReverseVal(vp: vp)
        || effectiveNode.isScrollableStack(
          vp: vp, flags: effectiveFlags, nodeType: .stack, precomputed: precomputed)
      if outerInvalid { break }
      if (effectiveFlags & RENDER_FLAG_HAS_JUSTIFY_CONTENT) != 0 {
        let jc = effectiveNode.justifyContentStr(vp: vp) ?? ""
        if !jc.isEmpty && jc != "flex-start" && jc != "start" { break }
      }
      let child = effectiveNode.child(vp: vp, index: 0)
      let childFlags = child.renderFlags(vp: vp)
      // A plain STACK only: APP_BAR / DIALOG_ACTIONS render through their own builders.
      guard renderFlagsNodeType(childFlags, node: child, vp: vp) == .stack,
        (childFlags & RENDER_FLAG_FLATTENABLE) != 0,
        (childFlags & ((1 << 41) - 1) & ~flattenableInnerStackAllowedFlags) == 0,
        (childFlags & RENDER_FLAG_HAS_FLEX_WRAP) == 0,
        !child.flexReverseVal(vp: vp),
        !child.isScrollableStack(
          vp: vp, flags: childFlags, nodeType: .stack, precomputed: precomputed)
      else { break }
      if (childFlags & STYLE_MASK_PADDING) != 0 {
        if child.hasLayoutStylePaddingLeftPercentage(vp: vp)
          || child.hasLayoutStylePaddingTopPercentage(vp: vp)
          || child.hasLayoutStylePaddingRightPercentage(vp: vp)
          || child.hasLayoutStylePaddingBottomPercentage(vp: vp)
          || child.hasLayoutStylePaddingStartPercentage(vp: vp)
          || child.hasLayoutStylePaddingEndPercentage(vp: vp)
        {
          break
        }
        let childPad = resolveNodeInsets(
          node: child, vp: vp, viewportState: context.viewportState, parentSize: nil,
          isMargin: false,
          layoutDirection: context.renderEnv?.layoutDirection ?? .leftToRight)
        accumulatedPadding = EdgeInsets(
          top: accumulatedPadding.top + childPad.top,
          leading: accumulatedPadding.leading + childPad.leading,
          bottom: accumulatedPadding.bottom + childPad.bottom,
          trailing: accumulatedPadding.trailing + childPad.trailing
        )
        hasAccumulatedPadding = true
      }
      if stackFillsWidth(
        parent: effectiveNode, parentFlags: effectiveFlags, vp: vp,
        viewportState: context.viewportState)
      {
        innerFillsWidth = true
      }
      effectiveNode = child
      effectiveFlags = childFlags
    }
  }
  return UnwrappedStackChain(
    effectiveNode: effectiveNode,
    effectiveFlags: effectiveFlags,
    accumulatedPadding: accumulatedPadding,
    hasAccumulatedPadding: hasAccumulatedPadding,
    innerFillsWidth: innerFillsWidth
  )
}

// MARK: - Cited sources

/// The accessibility action that opens a quotation's or edit's `cite_url` source.
let citeSourceActionLabel = "Open source"

/// The source a node's `cite_url` (`<blockquote cite>`, `<q cite>`, `<del cite>`, `<ins cite>`)
/// may open, or nil: only an absolute http(s) URL, and on an untrusted route only one its
/// destination block list allows (`isDestinationAllowed`). Mirrors Android `citeSourceTarget`
/// (LayoutComponents.kt).
func citeSourceTarget(_ citeUrl: String, isTrusted: Bool) -> String? {
  let url = citeUrl.trimmingCharacters(in: .whitespacesAndNewlines)
  guard let schemeEnd = url.range(of: "://") else { return nil }
  let scheme = url[url.startIndex..<schemeEnd.lowerBound].lowercased()
  guard scheme == "http" || scheme == "https" else { return nil }
  guard isDestinationAllowed(target: url, isTrusted: isTrusted) else { return nil }
  return url
}

/// A container's `cite_url`, offered to accessibility services as the custom action "Open source"
/// (`citeSourceActionLabel`), which opens the source outside the app (`SystemBrowser`), the path
/// an untrusted route's external links take. Nothing when `target` is nil. Mirrors Android
/// `citeSourceModifier`.
struct CiteSourceActionModifier: ViewModifier {
  let target: String?

  func body(content: Content) -> some View {
    if let target {
      content.accessibilityAction(named: Text(citeSourceActionLabel)) {
        SystemBrowser.open(target)
      }
    } else {
      content
    }
  }
}

/// The `CiteSourceActionModifier` of `node` (`citeSourceTarget`). Precomputed slots read
/// `cite_url` only for nodes with accessibility props.
private func citeSourceModifier(
  node: UpbNode, vp: Int64, flags: UInt64, context: SwiftUIComponentContext
) -> CiteSourceActionModifier {
  if PerfFlags.precomputedTreeAndAbi && (flags & RENDER_FLAG_HAS_A11Y_PROPS) == 0 {
    return CiteSourceActionModifier(target: nil)
  }
  return CiteSourceActionModifier(
    target: citeSourceTarget(node.citeUrl(vp: vp), isTrusted: context.resolvedTrust.isTrusted))
}

/// Renders a `NODE_TYPE_STACK` node directly as a concrete SwiftUI `View` without `AnyView`
/// type erasure.
///
/// The built-ins that lay out as a STACK (APP_BAR, DIALOG_ACTIONS) pass `childrenOverride` (the
/// node's children in the order to lay out) and `trailing` (an extra last item); a node carrying
/// either is never unwrapped into a nested pure-layout stack. A node's `cite_url` becomes an
/// accessibility action (`CiteSourceActionModifier`) unless `appliesCite` is false (a BOX that
/// adds it itself).
internal func renderAetherStackNode(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  context: SwiftUIComponentContext,
  childrenOverride: [UpbNode]? = nil,
  trailing: AnyView? = nil,
  appliesCite: Bool = true
) -> some View {
  renderAetherStackNodeBody(
    node: node, vp: vp, flags: flags, context: context, childrenOverride: childrenOverride,
    trailing: trailing
  )
  .modifier(
    appliesCite
      ? citeSourceModifier(node: node, vp: vp, flags: flags, context: context)
      : CiteSourceActionModifier(target: nil))
}

private func stackChildIsContentsWrapper(
  _ child: UpbNode, vp: Int64, precomputed: Bool, flattenEach: Bool
) -> Bool {
  let ct =
    precomputed
    ? renderFlagsNodeType(child.renderFlags(vp: vp))
    : ClientNodeType.fromProtoType(child.type(vp: vp))
  return ct == .errorBoundary || ct == .suspense || (flattenEach && ct == .each)
}

private struct StackContentsWrapper: View {
  let node: UpbNode
  let vp: Int64
  let flags: UInt64
  let outerNode: UpbNode
  let outerFlags: UInt64
  let precomputed: Bool
  let context: SwiftUIComponentContext
  let childrenOverride: [UpbNode]?
  let trailing: StackTrailingItem?
  let flattenEach: Bool

  @Environment(\.nodeInvalidation) private var tracker
  @State private var windowGeneration = 0

  var body: some View {
    let _ = windowGeneration
    NodeDependencyScope(
      scopeId: "\(node.id(vp: vp)):eb_stack",
      observesInvalidation: true
    ) {
      renderAetherStackNodeCore(
        node: node,
        vp: vp,
        flags: flags,
        outerNode: outerNode,
        outerFlags: outerFlags,
        precomputed: precomputed,
        context: context,
        childrenOverride: childrenOverride,
        trailing: trailing,
        flattenEach: flattenEach,
        onMaterializeEach: { eachNodes in
          var mounted = false
          for eachNode in eachNodes {
            if await materializeWindowedRepeater(
              eachNode, more: -1, context: context, tracker: tracker)
            {
              mounted = true
            }
          }
          if mounted { windowGeneration &+= 1 }
        }
      )
    }
  }
}

@ViewBuilder
private func renderAetherStackNodeBody(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  context: SwiftUIComponentContext,
  childrenOverride: [UpbNode]?,
  trailing: AnyView?
) -> some View {
  let precomputed = PerfFlags.precomputedTreeAndAbi
  let trailingItem = trailing.map { StackTrailingItem(view: $0) }
  let unwrapped =
    (childrenOverride == nil && trailing == nil)
    ? unwrapPureLayoutStackChain(
      node: node, vp: vp, flags: flags, precomputed: precomputed, context: context)
    : UnwrappedStackChain(
      effectiveNode: node, effectiveFlags: flags, accumulatedPadding: EdgeInsets(),
      hasAccumulatedPadding: false, innerFillsWidth: false)
  let flattenEach = !ComponentRegistry.shared.hasHostOverride(for: .each)
  let rawBodyKids = childrenOverride ?? unwrapped.effectiveNode.children(vp: vp)
  // A stack that flattens an ERROR_BOUNDARY, SUSPENSE, or EACH reads their state keys to pick
  // their children, so it re-renders in a dependency scope of its own.
  let hasContentsWrapperChild = rawBodyKids.contains {
    stackChildIsContentsWrapper($0, vp: vp, precomputed: precomputed, flattenEach: flattenEach)
  }
  let stackCore = Group {
    if hasContentsWrapperChild {
      StackContentsWrapper(
        node: unwrapped.effectiveNode,
        vp: vp,
        flags: unwrapped.effectiveFlags,
        outerNode: node,
        outerFlags: flags,
        precomputed: precomputed,
        context: context,
        childrenOverride: childrenOverride,
        trailing: trailingItem,
        flattenEach: flattenEach
      )
    } else {
      renderAetherStackNodeCore(
        node: unwrapped.effectiveNode,
        vp: vp,
        flags: unwrapped.effectiveFlags,
        outerNode: node,
        outerFlags: flags,
        precomputed: precomputed,
        context: context,
        childrenOverride: childrenOverride,
        trailing: trailingItem,
        flattenEach: flattenEach
      )
    }
  }
  if unwrapped.hasAccumulatedPadding && unwrapped.innerFillsWidth {
    stackCore
      .padding(unwrapped.accumulatedPadding)
      .frame(maxWidth: .infinity, alignment: .topLeading)
  } else if unwrapped.hasAccumulatedPadding {
    stackCore
      .padding(unwrapped.accumulatedPadding)
  } else if unwrapped.innerFillsWidth {
    stackCore
      .frame(maxWidth: .infinity, alignment: .topLeading)
  } else {
    stackCore
  }
}

@ViewBuilder
private func renderAetherStackNodeCore(
  node: UpbNode,
  vp: Int64,
  flags: UInt64,
  outerNode: UpbNode,
  outerFlags: UInt64,
  precomputed: Bool,
  context: SwiftUIComponentContext,
  childrenOverride: [UpbNode]?,
  trailing: StackTrailingItem?,
  flattenEach: Bool,
  onMaterializeEach: (@MainActor ([UpbNode]) async -> Void)? = nil
) -> some View {
  let rawKids = childrenOverride ?? node.children(vp: vp)
  // ERROR_BOUNDARY, SUSPENSE, and EACH are `display: contents` on Web (`Kind::Contents` in
  // core/src/computed.rs, matching Android `LayoutComponents.kt`), so their active children
  // participate directly in the parent flex container.
  let hasContentsWrapperChild = rawKids.contains {
    stackChildIsContentsWrapper($0, vp: vp, precomputed: precomputed, flattenEach: flattenEach)
  }
  // A pending SUSPENSE (README §7 rule 4d) shows its FALLBACK and keeps its content mounted but
  // hidden, so the loads under it continue; `suspenseHidden` holds, for every node flattened in
  // from a SUSPENSE's content, whether it is hidden (see `aetherSuspenseContent(hidden:)`).
  let (kids, suspenseHidden, flattenedEachNodes): ([UpbNode], [Int64: Bool], [UpbNode]) = {
    guard hasContentsWrapperChild else { return (rawKids, [:], []) }
    var ebRaw: String? = nil
    var ebLoaded = false
    var pendingRaw: String? = nil
    var pendingLoaded = false
    var out: [UpbNode] = []
    var hidden: [Int64: Bool] = [:]
    var eachNodes: [UpbNode] = []
    out.reserveCapacity(rawKids.count)
    func typeOf(_ n: UpbNode) -> ClientNodeType {
      precomputed
        ? renderFlagsNodeType(n.renderFlags(vp: vp)) : ClientNodeType.fromProtoType(n.type(vp: vp))
    }
    func flatten(_ child: UpbNode, hiddenAs: Bool?) {
      let ct = typeOf(child)
      if ct == .errorBoundary {
        if !ebLoaded {
          ebRaw = context.stateStore.observedState(key: aetherErrorBoundariesKey)
          ebLoaded = true
        }
        let errored = isErroredBoundary(ebRaw, id: child.id(vp: vp))
        for grand in child.children(vp: vp) where (typeOf(grand) == .fallback) == errored {
          flatten(grand, hiddenAs: hiddenAs)
        }
      } else if ct == .suspense {
        if !pendingLoaded {
          pendingRaw = context.stateStore.observedState(key: aetherSuspensePendingKey)
          pendingLoaded = true
        }
        let pending = isPendingSuspense(pendingRaw, id: child.id(vp: vp))
        for grand in child.children(vp: vp) {
          if typeOf(grand) == .fallback {
            if pending { flatten(grand, hiddenAs: hiddenAs) }
          } else {
            flatten(grand, hiddenAs: (hiddenAs ?? false) || pending)
          }
        }
      } else if ct == .each && flattenEach {
        for key in child.declaredStateDependencies(vp: vp) {
          StateDependencyRecorder.record(key)
        }
        let info = child.repeaterInfoVal(vp: vp)
        if let info {
          if !info.itemsStateKey.isEmpty {
            StateDependencyRecorder.record(info.itemsStateKey)
          }
          if !info.filterQueryStateKey.isEmpty {
            StateDependencyRecorder.record(info.filterQueryStateKey)
          }
        }
        if !child.hiddenVal(vp: vp) {
          eachNodes.append(child)
          for grand in child.children(vp: vp) {
            flatten(grand, hiddenAs: hiddenAs)
          }
        }
      } else {
        out.append(child)
        if let hiddenAs { hidden[child.handle] = hiddenAs }
      }
    }
    for child in rawKids { flatten(child, hiddenAs: nil) }
    return (out, hidden, eachNodes)
  }()
  let hasFlattenedEach = !flattenedEachNodes.isEmpty
  let hasContainerLayout = (flags & RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0
  let hasGapFlag = precomputed ? (flags & RENDER_FLAG_HAS_GAP) != 0 : hasContainerLayout
  let spacingVal =
    hasGapFlag
    ? (node.gapCgFloat(vp: vp, viewportState: context.viewportState) ?? 0.0) : 0.0
  let rowSpacingVal: CGFloat? =
    hasGapFlag ? node.rowGapCgFloat(vp: vp, viewportState: context.viewportState) : nil
  let columnSpacingVal: CGFloat? =
    hasGapFlag ? node.columnGapCgFloat(vp: vp, viewportState: context.viewportState) : nil
  let gapFraction: CGFloat? =
    (hasGapFlag && node.hasLayoutStyleGapPercentage(vp: vp))
    ? CGFloat(node.layoutStyleGapPercentage(vp: vp)) : nil
  let rowGapFraction: CGFloat? =
    (hasGapFlag && node.hasLayoutStyleRowGapPercentage(vp: vp))
    ? CGFloat(node.layoutStyleRowGapPercentage(vp: vp)) : nil
  let columnGapFraction: CGFloat? =
    (hasGapFlag && node.hasLayoutStyleColumnGapPercentage(vp: vp))
    ? CGFloat(node.layoutStyleColumnGapPercentage(vp: vp)) : nil
  let isHorizontal =
    precomputed
    ? (flags & RENDER_FLAG_IS_HORIZONTAL_STACK) != 0
    : (hasContainerLayout && node.directionVal(vp: vp) == STACK_DIRECTION_HORIZONTAL)
  let alignItemsAttr: String =
    ((precomputed ? (flags & RENDER_FLAG_HAS_NON_STRETCH_ALIGN_ITEMS) != 0 : hasContainerLayout)
    ? node.alignItemsStr(vp: vp) : nil)?
    .trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? "stretch"
  let alignContentAttr: String =
    (hasContainerLayout ? node.alignContentStr(vp: vp) : nil)?
    .trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? "stretch"
  let justifyContent =
    ((precomputed ? (flags & RENDER_FLAG_HAS_JUSTIFY_CONTENT) != 0 : hasContainerLayout)
    ? (node.justifyContentStr(vp: vp) ?? "flex-start") : "flex-start")
    .trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

  let isWrapped =
    precomputed
    ? (flags & RENDER_FLAG_HAS_FLEX_WRAP) != 0
    : (hasContainerLayout && node.flexWrapVal(vp: vp))
  let isReverse = hasContainerLayout && node.flexReverseVal(vp: vp)
  let isWrapReverse = isWrapped && node.flexWrapReverseVal(vp: vp)
  let isVerticallyScrollable = node.isVerticallyScrollableStack(
    vp: vp, flags: flags, nodeType: .stack, precomputed: precomputed)
  // A scrolling row's items flex against its visible width, and scroll what still does not fit.
  let rowViewport: ScrollViewportBox? =
    node.isHorizontallyScrollableStack(
      vp: vp, flags: flags, nodeType: .stack, precomputed: precomputed)
    ? ScrollViewportBox() : nil
  let siblings = identifiedSiblings(kids, vp: vp, byInstanceId: hasFlattenedEach)
  let pendingRepeaterItems =
    hasFlattenedEach
    ? flattenedEachNodes.reduce(0) {
      $0 + repeaterPending($1.handle, vp: vp, viewportState: context.viewportState)
    }
    : 0
  let windowingRepeaters =
    hasFlattenedEach
    && repeaterWindowingActive(vp: vp, viewportState: context.viewportState)

  let hasSizeBounds = (outerFlags & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
  let mayHaveWidth =
    precomputed ? (outerFlags & RENDER_FLAG_HAS_EXPLICIT_WIDTH) != 0 : hasSizeBounds
  let mayHaveHeight =
    precomputed ? (outerFlags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0 : hasSizeBounds
  // Absolute sizes only: a percentage (or full-width) size resolves against the parent, which is
  // cyclic for the parent's min-content probe, so CSS treats it as `auto` there
  // (`hasAuthoredMain`).
  let hasAbsoluteWidth =
    mayHaveWidth && outerNode.widthCgFloat(vp: vp, viewportState: context.viewportState) != nil
  let hasAbsoluteHeight =
    mayHaveHeight && outerNode.heightCgFloat(vp: vp, viewportState: context.viewportState) != nil
  let hasExplicitWidth =
    (outerFlags & RENDER_FLAG_IS_FULL_WIDTH) != 0
    || hasAbsoluteWidth || (mayHaveWidth && outerNode.widthFraction(vp: vp) != nil)
  let hasExplicitHeight =
    hasAbsoluteHeight || (mayHaveHeight && outerNode.heightFraction(vp: vp) != nil)
  let isVerticalListContainer: Bool = {
    guard !isHorizontal, !hasExplicitHeight else { return false }
    let tag = node.semanticTagValue(vp: vp)
    return tag == .ul || tag == .ol || tag == .dl
  }()
  let noShrinkChildren =
    isVerticallyScrollable || isVerticalListContainer || node.isBlockNoShrinkContainer(vp: vp)
  let hasAspectOrFlex = (outerFlags & RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0
  let flexGrow = hasAspectOrFlex ? (outerNode.flexGrowVal(vp: vp) ?? 0.0) : 0.0
  let hasAlignSelf =
    precomputed
    ? (outerFlags & RENDER_FLAG_HAS_ALIGN_SELF) != 0
    : (outerFlags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
  let alignSelf =
    hasAlignSelf
    ? outerNode.alignSelfStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    : nil
  let parentAlignItems: String = {
    guard let p = context.parent else { return "stretch" }
    let raw =
      p.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    return (raw == nil || raw!.isEmpty) ? "stretch" : raw!
  }()
  let effectiveCrossAlign =
    (alignSelf == nil || alignSelf!.isEmpty || alignSelf == "auto")
    ? parentAlignItems : alignSelf!

  let stackLayoutDir = context.renderEnv?.layoutDirection ?? .leftToRight
  let isPositionedOutOfFlow =
    (outerFlags & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0 && outerNode.isPositionAbsolute(vp: vp)
  let insetFractions =
    (isPositionedOutOfFlow && (outerFlags & STYLE_MASK_INSET) != 0)
    ? outerNode.insetFractions(vp: vp, layoutDirection: stackLayoutDir) : InsetFractions()
  let isStretchedHorizontallyByInsets: Bool = {
    guard isPositionedOutOfFlow, (outerFlags & STYLE_MASK_INSET) != 0 else { return false }
    let hasLeading =
      outerNode.effectiveInsetLeadingCgFloat(
        vp: vp, viewportState: context.viewportState, layoutDirection: stackLayoutDir) != nil
      || insetFractions.leading != nil
    let hasTrailing =
      outerNode.effectiveInsetTrailingCgFloat(
        vp: vp, viewportState: context.viewportState, layoutDirection: stackLayoutDir) != nil
      || insetFractions.trailing != nil
    return hasLeading && hasTrailing
  }()
  let isStretchedVerticallyByInsets: Bool = {
    guard isPositionedOutOfFlow, (outerFlags & STYLE_MASK_INSET) != 0 else { return false }
    let hasTop =
      outerNode.insetTopCgFloat(vp: vp, viewportState: context.viewportState) != nil
      || insetFractions.top != nil
    let hasBottom =
      outerNode.insetBottomCgFloat(vp: vp, viewportState: context.viewportState) != nil
      || insetFractions.bottom != nil
    return hasTop && hasBottom
  }()

  let hasDefiniteWidth: Bool = {
    if hasExplicitWidth || isStretchedHorizontallyByInsets { return true }
    if isStackLayout(context.parentType) {
      if context.parentDirection == STACK_DIRECTION_HORIZONTAL {
        return !isHorizontal || flexGrow > 0.0
      }
      return effectiveCrossAlign == "stretch"
    }
    if let alignSelf = alignSelf, !alignSelf.isEmpty, alignSelf != "stretch" {
      return false
    }
    return stackFillsWidth(
      parent: context.parent, vp: vp, viewportState: context.viewportState)
  }()

  let hasDefiniteHeight: Bool = {
    if hasExplicitHeight || isStretchedVerticallyByInsets { return true }
    if isStackLayout(context.parentType) {
      if context.parentDirection == STACK_DIRECTION_HORIZONTAL {
        return effectiveCrossAlign == "stretch"
      }
      return flexGrow > 0.0
    }
    if context.parentType == .box, let p = context.parent {
      let pFlags = p.renderFlags(vp: vp)
      if (pFlags & RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0 && effectiveCrossAlign == "stretch" {
        return true
      }
    }
    return false
  }()
  let memoViewportSize: CGSize? = PerfFlags.flexItemMemo ? aetherViewportBounds().size : nil
  let siblingsFromEnd = childrenCountFromEnd(node, vp: vp)
  let siblingCount = siblings.count
  let hasGlassSiblingCluster: Bool = {
    guard kids.count >= 2 else { return false }
    var glassCount = 0
    for child in kids {
      let mat = child.surfaceMaterialVal(vp: vp, viewportState: context.viewportState)
      if mat == .liquidGlass || mat == .liquidGlassClear {
        glassCount += 1
        if glassCount >= 2 { return true }
      }
    }
    return false
  }()
  let flexStack = FlexStackLayout(
    isRow: isHorizontal,
    isWrap: isWrapped,
    isReverse: isReverse,
    isWrapReverse: isWrapReverse,
    gap: spacingVal,
    rowGap: rowSpacingVal,
    columnGap: columnSpacingVal,
    gapFraction: gapFraction,
    rowGapFraction: rowGapFraction,
    columnGapFraction: columnGapFraction,
    justifyContent: justifyContent.isEmpty ? "flex-start" : justifyContent,
    alignItems: alignItemsAttr.isEmpty ? "stretch" : alignItemsAttr,
    alignContent: alignContentAttr.isEmpty ? "stretch" : alignContentAttr,
    hasDefiniteMain: isHorizontal
      ? hasDefiniteWidth : (isVerticallyScrollable ? false : hasDefiniteHeight),
    hasDefiniteCross: isHorizontal ? hasDefiniteHeight : hasDefiniteWidth,
    layoutDirection: stackLayoutDir,
    scrollViewport: rowViewport,
    hasAuthoredMain: isHorizontal
      ? hasAbsoluteWidth : (isVerticallyScrollable ? false : hasAbsoluteHeight)
  ) {
    ForEach(siblings) { sibling in
      RenderSwiftUINode(
        node: sibling.node,
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        parentType: .stack,
        parentDirection: isHorizontal ? STACK_DIRECTION_HORIZONTAL : STACK_DIRECTION_VERTICAL,
        parent: node,
        siblingIndex: renderedSiblingIndex(
          sibling.index, count: siblingCount, fromEnd: siblingsFromEnd),
        renderEnv: context.renderEnv
      )
      .id(sibling.anchorId)
      .layoutValue(
        key: FlexItemLayoutKey.self,
        value: buildStackChildFlexSpec(
          node: sibling.node,
          vp: vp,
          viewportState: context.viewportState,
          layoutDirection: stackLayoutDir,
          inScroll: noShrinkChildren,
          viewportSize: memoViewportSize,
          redrawTrigger: context.renderEnv?.redrawTrigger
        )
      )
      // CSS `z-index`: siblings draw and hit-test in (z-index, DOM order) order.
      .zIndex(sibling.node.stackingZIndex(vp: vp))
      .modifier(
        SuspenseContentModifier(
          isEnabled: !suspenseHidden.isEmpty,
          hidden: suspenseHidden[sibling.node.handle] ?? false))
    }
    if let trailing {
      trailing.view
    }
  }
  .modifier(
    GlassClusterModifier(
      isEnabled: hasGlassSiblingCluster && spacingVal <= 24.0, spacing: spacingVal))
  .materializingAllRepeaterItems(
    armed: windowingRepeaters || pendingRepeaterItems > 0,
    pending: pendingRepeaterItems
  ) {
    await onMaterializeEach?(flattenedEachNodes)
  }

  // The padding of a stack that scrolls, which scrolls with its content.
  let scrollContentPadding =
    ((isVerticallyScrollable || rowViewport != nil) && (flags & STYLE_MASK_PADDING) != 0)
    ? resolveNodeInsets(
      node: node,
      vp: vp,
      viewportState: context.viewportState,
      parentSize: node.hasPercentageEdge(vp: vp, isMargin: false)
        ? staticContainingBlockWidth(of: node, vp: vp, viewportState: context.viewportState)
        : nil,
      isMargin: false,
      layoutDirection: stackLayoutDir
    )
    : EdgeInsets()

  let shouldShrinkWrapVerticalScroll =
    isPositionedOutOfFlow
    ? (!hasExplicitHeight && !isStretchedVerticallyByInsets)
    : !hasDefiniteHeight

  if let rowViewport {
    let _ = (rowViewport.padding = scrollContentPadding.leading + scrollContentPadding.trailing)
    ScrollView(.horizontal, showsIndicators: false) {
      flexStack
        .padding(scrollContentPadding)
        .aetherBoundsRoot()
    }
    .modifier(ScrollViewportProbeModifier(box: rowViewport, horizontal: true))
  } else if isVerticallyScrollable {
    let nodeId = node.id(vp: vp)
    let scrollKey = nodeId.isEmpty ? "stack_scroll_\(node.handle)" : nodeId
    let viewportId = String(describing: ObjectIdentifier(context.stateStore))
    ScrollViewReader { proxy in
      ScrollView(.vertical, showsIndicators: true) {
        flexStack
          .padding(scrollContentPadding)
          .frame(maxWidth: .infinity, alignment: .topLeading)
          .background(alignment: .topLeading) {
            Color.clear.frame(width: 0, height: 0)
              .id("__aether_scroll_top_sentinel__")
          }
          .environment(\.aetherInsideVerticalScroll, true)
          .aetherBoundsRoot()
      }
      .modifier(AutoSizingVerticalScrollModifier(enabled: shouldShrinkWrapVerticalScroll))
      .background(
        ScrollableStackRegistration(
          proxy: .init(proxy: proxy),
          scroll: node,
          vp: vp,
          viewportState: context.viewportState,
          nodeId: nodeId,
          scrollKey: scrollKey,
          viewportId: viewportId
        )
      )
    }
  } else {
    flexStack
  }
}

private struct ScrollableStackRegistration: View {
  struct ProxyBox: @unchecked Sendable {
    let proxy: ScrollViewProxy
  }

  @Environment(\.nodeInvalidation) private var tracker
  @State private var registrationToken = -1
  let proxy: ProxyBox
  let scroll: UpbNode
  let vp: Int64
  let viewportState: AetherHostState
  let nodeId: String
  let scrollKey: String
  let viewportId: String

  var body: some View {
    Color.clear
      .frame(width: 0, height: 0)
      .id("\u{1}stack_reg:\(scrollKey)")
      .onAppear {
        let proxy = self.proxy.proxy
        let resolver = ScrollTargetResolver(
          scroll: scroll, vp: vp, viewportState: viewportState, tracker: tracker)
        registrationToken = ScrollProxyRegistry.shared.register(
          nodeId: nodeId, proxy: proxy, resolver: resolver)
        ScrollRegistry.shared.registerScrollCallback(
          viewportId: viewportId, scrollKey: scrollKey, resolver: resolver
        ) { ids, afterMount in
          scrollAlong(
            ids, proxy: proxy, anchor: .top, animated: true, afterMount: afterMount,
            isRendered: { resolver.isRendered($0) })
        }
      }
      .onDisappear {
        ScrollProxyRegistry.shared.unregister(nodeId: nodeId, token: registrationToken)
        ScrollRegistry.shared.clear(viewportId: viewportId, scrollKey: scrollKey)
      }
  }
}

/// An extra last item of a STACK-layout built-in (APP_BAR's primary-action pill). Built and
/// rendered on the main actor; boxed so the stack's dependency-scope content can capture it.
private struct StackTrailingItem: @unchecked Sendable {
  let view: AnyView
}

/// Groups adjacent Liquid Glass sibling elements into a shared compositing container when their
/// inter-item gap is within the droplet morphing threshold (`<= 24pt`).
private struct GlassClusterModifier: ViewModifier {
  let isEnabled: Bool
  let spacing: CGFloat

  @ViewBuilder
  func body(content: Content) -> some View {
    if isEnabled {
      content.compositingGroup()
    } else {
      content
    }
  }
}

/// Renders a standard `NODE_TYPE_BOX` node directly as a concrete SwiftUI `View` without `AnyView`
/// type erasure. Its `cite_url` becomes an accessibility action (`CiteSourceActionModifier`).
internal func renderAetherBoxNode(
  node: UpbNode,
  vp: Int64,
  flags: UInt64 = 0,
  context: SwiftUIComponentContext
) -> some View {
  let boxFlags = flags != 0 ? flags : node.renderFlags(vp: vp)
  return renderAetherBoxNodeBody(node: node, vp: vp, boxFlags: boxFlags, context: context)
    .modifier(citeSourceModifier(node: node, vp: vp, flags: boxFlags, context: context))
}

@ViewBuilder
private func renderAetherBoxNodeBody(
  node: UpbNode,
  vp: Int64,
  boxFlags: UInt64,
  context: SwiftUIComponentContext
) -> some View {
  // A collapsing header's container (STATE_SEMANTICS.md §13).
  if node.isCollapsingHeaderContainer(vp: vp) {
    CollapsingHeaderContainerView(node: node, vp: vp, context: context)
  } else {
    renderAetherPlainBoxNodeBody(node: node, vp: vp, boxFlags: boxFlags, context: context)
  }
}

@ViewBuilder
private func renderAetherPlainBoxNodeBody(
  node: UpbNode,
  vp: Int64,
  boxFlags: UInt64,
  context: SwiftUIComponentContext
) -> some View {
  let precomputed = PerfFlags.precomputedTreeAndAbi
  let parentFlags = context.parent?.renderFlags(vp: vp) ?? 0
  let parentHasListSemantics = (parentFlags & RENDER_FLAG_HAS_A11Y_PROPS) != 0
  let parentOl = parentHasListSemantics && context.parent?.semanticTagValue(vp: vp) == .ol
  let parentUl = parentHasListSemantics && context.parent?.semanticTagValue(vp: vp) == .ul
  let isListItem =
    (parentOl || parentUl)
    && (node.semanticTagValue(vp: vp) == .li || node.a11yRoleStr(vp: vp) == "listitem")

  let hasAbsoluteChildren =
    precomputed
    ? (boxFlags & RENDER_FLAG_HAS_ABSOLUTE_CHILD) != 0
    : node.children(vp: vp).contains {
      ($0.renderFlags(vp: vp) & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT) != 0
        && $0.isPositionAbsolute(vp: vp)
    }

  if !isListItem && node.isBoxFlowContainer(vp: vp) {
    renderAetherStackNode(
      node: node, vp: vp, flags: boxFlags, context: context, appliesCite: false)
  } else if isListItem && (parentOl || parentUl) && !hasAbsoluteChildren {
    let kids = node.children(vp: vp)
    let marker: String = {
      let ownStyle = node.listMarkerStyleVal(vp: vp)
      let style =
        ownStyle != .unspecified
        ? ownStyle : (context.parent?.listMarkerStyleVal(vp: vp) ?? .unspecified)
      let needsNumber =
        parentOl
        || style == .decimal || style == .lowerAlpha || style == .upperAlpha
        || style == .lowerRoman || style == .upperRoman
      let num: Int
      if needsNumber {
        let startVal = Int(context.parent?.listMarkerStartVal(vp: vp) ?? 1)
        let isReversed = context.parent?.listMarkerReversedVal(vp: vp) ?? false
        let explicitVal = Int(node.textValueStr(vp: vp) ?? "")
        let computed: Int
        if let fromEnd = context.siblingIndex, fromEnd < 0 {
          // A reversed list passes the distance from the end of the siblings it rendered
          // (`renderedSiblingIndex`, -1 for the last), which already counts the children of
          // flattened error boundaries and suspense wrappers: number from it directly, as
          // `start + count - 1 - index` (Android's formula).
          computed = startVal - 1 - fromEnd
        } else {
          let itemIndex: Int
          let totalItems: Int
          if precomputed {
            itemIndex = context.siblingIndex ?? max(Int(node.indexInParent(vp: vp)), 0)
            totalItems = max(Int(context.parent?.childCount(vp: vp) ?? 1), 1)
          } else {
            let parentKids = context.parent?.children(vp: vp) ?? []
            itemIndex = context.siblingIndex ?? parentKids.firstIndex(of: node) ?? 0
            totalItems = max(parentKids.count, 1)
          }
          computed = isReversed ? (startVal + totalItems - 1 - itemIndex) : (startVal + itemIndex)
        }
        let rawNum = explicitVal ?? computed
        // `start`, `value` and the item count all come from the server, so clamp to the
        // range the marker arithmetic below is defined for before touching it.
        num = min(max(rawNum, 1), Int(Int32.max))
      } else {
        num = 1
      }
      switch style {
      case .decimal:
        return "\(num)."
      case .lowerAlpha:
        return "\(Character(UnicodeScalar(UInt8(97 + (num - 1) % 26))))."
      case .upperAlpha:
        return "\(Character(UnicodeScalar(UInt8(65 + (num - 1) % 26))))."
      case .lowerRoman:
        return "\(romanNumeral(num).lowercased())."
      case .upperRoman:
        return "\(romanNumeral(num))."
      case .disc:
        return "•"
      case .circle:
        return "◦"
      case .square:
        return "▪"
      case .none:
        return ""
      case .unspecified:
        return parentOl ? "\(num)." : "•"
      }
    }()

    let hasBlockChild = kids.contains {
      $0.nodeType(vp: vp) != .text || $0.semanticTagValue(vp: vp) == .p
    }
    let hasCoalescedListText = (boxFlags & RENDER_FLAG_TEXT_HAS_EXTRAS) != 0 && !hasBlockChild
    let layoutDirection = context.renderEnv?.layoutDirection ?? .leftToRight
    let itemFillsWidth: Bool = {
      var cur = node
      var curFlags = boxFlags
      while cur.isValid {
        if (curFlags & (RENDER_FLAG_HAS_EXPLICIT_WIDTH | RENDER_FLAG_IS_FULL_WIDTH)) != 0 {
          return true
        }
        if !boxHasDefiniteOrStretchedWidth(
          box: cur, boxFlags: curFlags, vp: vp, viewportState: context.viewportState)
        {
          return false
        }
        cur = cur.parent(vp: vp)
        if cur.isValid {
          curFlags = cur.renderFlags(vp: vp)
        }
      }
      return true
    }()
    HStack(alignment: .top, spacing: 6) {
      if !marker.isEmpty {
        listMarkerText(marker, node: node, vp: vp, viewportState: context.viewportState)
      }
      if hasCoalescedListText {
        // `upb_node_tree_pack.rs` coalesces an `<li>` whose children are all inline `<Text>` runs
        // (`<strong>`, plain text, `<code>`, `<a href>`) into `node`'s own text extras so it flows
        // as a single paragraph rather than overlapping children in a `ZStack`. Mirrors Android
        // `LayoutComponents.kt`.
        if (boxFlags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) == 0
          && isRichText(
            node: node,
            vp: vp,
            onFastText: PerfFlags.fastText && PerfFlags.precomputedTreeAndAbi
          )
        {
          let richView = RichText(
            node: node, vp: vp, context: context, layoutDirection: layoutDirection)
          if node.userSelectableVal(vp: vp) == true {
            richView.textSelection(.enabled)
          } else {
            richView
          }
        } else {
          renderAetherTextNode(
            node: node,
            vp: vp,
            flags: boxFlags,
            viewportState: context.viewportState,
            stateStore: context.stateStore,
            layoutDirection: layoutDirection,
            parent: context.parent,
            makeContext: { context }
          )
        }
      } else if hasBlockChild && !kids.isEmpty {
        let rows = groupListItemRows(kids: kids, vp: vp)
        ListItemColumnLayout(
          spacing: 4, fillsWidth: itemFillsWidth, layoutDirection: layoutDirection
        ) {
          ForEach(rows) { row in
            switch row.kind {
            case .block(let blockSibling):
              RenderSwiftUINode(
                node: blockSibling.node,
                viewportState: context.viewportState,
                stateStore: context.stateStore,
                navigationListener: context.navigationListener,
                parentType: .stack,
                parentDirection: STACK_DIRECTION_VERTICAL,
                parent: node,
                renderEnv: context.renderEnv
              )
            case .inlineRun(let inlineSiblings):
              FlowLayout(spacing: 0, lineSpacing: 2) {
                ForEach(inlineSiblings) { sibling in
                  RenderSwiftUINode(
                    node: sibling.node,
                    viewportState: context.viewportState,
                    stateStore: context.stateStore,
                    navigationListener: context.navigationListener,
                    parentType: .stack,
                    parentDirection: STACK_DIRECTION_HORIZONTAL,
                    parent: node,
                    renderEnv: context.renderEnv
                  )
                }
              }
            }
          }
        }
      } else if !hasBlockChild && kids.count > 1 {
        FlowLayout(spacing: 0, lineSpacing: 2) {
          ForEach(identifiedSiblings(kids, vp: vp)) { sibling in
            RenderSwiftUINode(
              node: sibling.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .stack,
              parentDirection: STACK_DIRECTION_HORIZONTAL,
              parent: node,
              renderEnv: context.renderEnv
            )
          }
        }
        .frame(maxWidth: itemFillsWidth ? .infinity : nil, alignment: .topLeading)
      } else {
        ZStack(alignment: .topLeading) {
          ForEach(identifiedSiblings(kids, vp: vp)) { sibling in
            RenderSwiftUINode(
              node: sibling.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .box,
              parentDirection: STACK_DIRECTION_UNSPECIFIED,
              parent: node,
              renderEnv: context.renderEnv
            )
            .zIndex(sibling.node.stackingZIndex(vp: vp))
          }
        }
      }
    }
  } else if hasAbsoluteChildren {
    let siblings = identifiedSiblings(node.children(vp: vp), vp: vp)
    if boxTakesContentHeight(node: node, vp: vp, boxFlags: boxFlags, context: context) {
      // The in-flow children size the Box, and the others are placed against that size.
      let layers = splitOutOfFlowLayers(siblings, vp: vp)
      let alignment = resolveBoxZStackAlignment(
        alignItems: node.alignItemsStr(vp: vp), justifyItems: node.justifyItemsStr(vp: vp))
      let fillsWidth = boxHasDefiniteOrStretchedWidth(
        box: node, boxFlags: boxFlags, vp: vp, viewportState: context.viewportState)
      ZStack(alignment: alignment) {
        Color.clear.frame(width: 0, height: 0)
        ForEach(layers.inFlow) { sibling in
          renderBoxChild(sibling, of: node, vp: vp, size: nil, context: context)
        }
      }
      .frame(maxWidth: fillsWidth ? .infinity : nil, alignment: alignment)
      .background { boxLayer(layers.below, of: node, vp: vp, context: context) }
      .overlay { boxLayer(layers.above, of: node, vp: vp, context: context) }
    } else {
      boxLayer(siblings, of: node, vp: vp, context: context)
    }
  } else if PerfFlags.flattenBoxStack && !PerfFlags.captureLayoutBounds,
    !ComponentRegistry.shared.hasHostOverride(for: .box),
    !ComponentRegistry.shared.hasHostOverride(for: .stack),
    node.childCount(vp: vp) == 1,
    let stackChild = Optional(node.child(vp: vp, index: 0)),
    (stackChild.renderFlags(vp: vp) & RENDER_FLAG_FLATTENABLE) != 0,
    renderFlagsNodeType(stackChild.renderFlags(vp: vp), node: stackChild, vp: vp) == .stack
  {
    let stackFlags = stackChild.renderFlags(vp: vp)
    if (stackFlags & RENDER_FLAG_IS_FULL_WIDTH) != 0
      || stackFillsWidth(
        parent: node, parentFlags: boxFlags, vp: vp, viewportState: context.viewportState)
    {
      renderAetherStackNode(node: stackChild, vp: vp, flags: stackFlags, context: context)
        .frame(maxWidth: .infinity, alignment: .topLeading)
    } else {
      renderAetherStackNode(node: stackChild, vp: vp, flags: stackFlags, context: context)
    }
  } else {
    let childCount = node.childCount(vp: vp)
    if PerfFlags.flattenBoxStack && childCount == 0 {
      Color.clear.frame(width: 0, height: 0)
    } else if PerfFlags.flattenBoxStack,
      childCount == 1,
      let onlyChild = Optional(node.child(vp: vp, index: 0)),
      (onlyChild.renderFlags(vp: vp) & RENDER_FLAG_MAY_BE_INVALIDATED) == 0
    {
      RenderSwiftUINode(
        node: onlyChild,
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        parentType: .box,
        parentDirection: STACK_DIRECTION_UNSPECIFIED,
        parent: node,
        renderEnv: context.renderEnv
      )
    } else {
      let kids = node.children(vp: vp)
      ZStack(
        alignment: resolveBoxZStackAlignment(
          alignItems: node.alignItemsStr(vp: vp), justifyItems: node.justifyItemsStr(vp: vp))
      ) {
        ForEach(identifiedSiblings(kids, vp: vp)) { sibling in
          RenderSwiftUINode(
            node: sibling.node,
            viewportState: context.viewportState,
            stateStore: context.stateStore,
            navigationListener: context.navigationListener,
            parentType: .box,
            parentDirection: STACK_DIRECTION_UNSPECIFIED,
            parent: node,
            renderEnv: context.renderEnv
          )
        }
      }
    }
  }
}

/// Whether a Box with out-of-flow children is as tall as its in-flow ones: it has no height of its
/// own, and its parent (the screen, or a column it does not grow in) gives it none.
private func boxTakesContentHeight(
  node: UpbNode, vp: Int64, boxFlags: UInt64, context: SwiftUIComponentContext
) -> Bool {
  let sizing =
    RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT
    | RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX
  guard (boxFlags & sizing) == 0, !node.isPositionAbsolute(vp: vp) else { return false }
  return context.parent == nil
    || (isStackLayout(context.parentType) && context.parentDirection != STACK_DIRECTION_HORIZONTAL)
}

/// A Box's children as its in-flow ones and the out-of-flow ones that draw below and above them, in
/// (z-index, DOM order) order.
private func splitOutOfFlowLayers(
  _ siblings: [SiblingIdentity], vp: Int64
) -> (below: [SiblingIdentity], inFlow: [SiblingIdentity], above: [SiblingIdentity]) {
  let inFlow = siblings.filter { !$0.node.isPositionAbsolute(vp: vp) }
  let outOfFlow = siblings.filter { $0.node.isPositionAbsolute(vp: vp) }
  guard let first = inFlow.first else { return ([], [], outOfFlow) }
  let firstZ = first.node.stackingZIndex(vp: vp)
  let isBelow = { (sibling: SiblingIdentity) -> Bool in
    let z = sibling.node.stackingZIndex(vp: vp)
    return z < firstZ || (z == firstZ && sibling.index < first.index)
  }
  return (outOfFlow.filter(isBelow), inFlow, outOfFlow.filter { !isBelow($0) })
}

/// Children of a Box laid over the whole box they are given.
private func boxLayer(
  _ siblings: [SiblingIdentity], of node: UpbNode, vp: Int64, context: SwiftUIComponentContext
) -> some View {
  GeometryReader { geo in
    ZStack(
      alignment: resolveBoxZStackAlignment(
        alignItems: node.alignItemsStr(vp: vp), justifyItems: node.justifyItemsStr(vp: vp))
    ) {
      ForEach(siblings) { sibling in
        renderBoxChild(sibling, of: node, vp: vp, size: geo.size, context: context)
      }
    }
  }
}

private func renderBoxChild(
  _ sibling: SiblingIdentity, of node: UpbNode, vp: Int64, size: CGSize?,
  context: SwiftUIComponentContext
) -> some View {
  RenderSwiftUINode(
    node: sibling.node,
    viewportState: context.viewportState,
    stateStore: context.stateStore,
    navigationListener: context.navigationListener,
    parentType: .box,
    parentDirection: STACK_DIRECTION_UNSPECIFIED,
    parent: node,
    parentWidth: size?.width,
    parentHeight: size?.height,
    renderEnv: context.renderEnv
  )
  .zIndex(sibling.node.stackingZIndex(vp: vp))
}

/// Box (`.ae-box`, a 1x1 CSS grid overlay) child alignment, matching Web: `align-items` is the
/// vertical axis and `justify-items` the horizontal one (`start` is leading, so it mirrors in RTL).
internal func resolveBoxZStackAlignment(alignItems: String?, justifyItems: String?) -> Alignment {
  func position(_ value: String?) -> Int {
    switch value?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "center": return 0
    case "end", "flex-end", "self-end": return 1
    default: return -1
    }
  }
  let horizontal: HorizontalAlignment
  switch position(justifyItems) {
  case 0: horizontal = .center
  case 1: horizontal = .trailing
  default: horizontal = .leading
  }
  let vertical: VerticalAlignment
  switch position(alignItems) {
  case 0: vertical = .center
  case 1: vertical = .bottom
  default: vertical = .top
  }
  return Alignment(horizontal: horizontal, vertical: vertical)
}

/// A list item's marker (`::marker`), in the item's typography, which the core resolves (own or
/// inherited) into its style: color, font size, weight, style and family, and letter-spacing.
private func listMarkerText(
  _ marker: String, node: UpbNode, vp: Int64, viewportState: AetherHostState
) -> Text {
  let size = node.fontSizeVal(vp: vp, viewportState: viewportState)?.resolved(fontSize: 17.0)
  let weight = node.fontWeightVal(vp: vp)
  var text = Text(verbatim: marker)
  if let size {
    text = text.font(
      .system(
        size: size, weight: weight ?? .regular, design: node.resolvedFontDesign(vp: vp) ?? .default)
    )
  } else if let weight {
    text = text.fontWeight(weight)
  }
  if node.resolvedIsItalic(vp: vp) == true {
    text = text.italic()
  }
  if let tracking = node.letterSpacingVal(vp: vp, viewportState: viewportState)?
    .resolved(fontSize: size ?? 17.0)
  {
    text = text.tracking(tracking)
  }
  return text.foregroundColor(node.textColorVal(vp: vp, viewportState: viewportState) ?? .primary)
}

/// One logical row inside a mixed block+inline `<li>`: either a single block child (e.g. `<p>` or
/// nested `<ul>` / `<ol>`) or a run of consecutive inline `<Text>` children (`<strong>`, `:`,
/// `<code>`, `<a href>`) that flow together horizontally on the same line. Mirrors Android
/// `LayoutComponents.kt`.
private struct ListItemRow: Identifiable {
  enum Kind {
    case block(SiblingIdentity)
    case inlineRun([SiblingIdentity])
  }
  let id: String
  let kind: Kind
}

private func groupListItemRows(kids: [UpbNode], vp: Int64) -> [ListItemRow] {
  let siblings = identifiedSiblings(kids, vp: vp)
  var rows: [ListItemRow] = []
  var currentInline: [SiblingIdentity] = []
  func flushInline() {
    guard !currentInline.isEmpty else { return }
    let firstId = currentInline[0].id
    rows.append(ListItemRow(id: "inline_\(firstId)", kind: .inlineRun(currentInline)))
    currentInline.removeAll(keepingCapacity: true)
  }
  for sibling in siblings {
    let isBlock =
      sibling.node.nodeType(vp: vp) != .text || sibling.node.semanticTagValue(vp: vp) == .p
    if isBlock {
      flushInline()
      rows.append(ListItemRow(id: "block_\(sibling.id)", kind: .block(sibling)))
    } else {
      currentInline.append(sibling)
    }
  }
  flushInline()
  return rows
}
