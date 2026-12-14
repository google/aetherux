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

import Combine
import SwiftUI
import aether_client_core_shared

// MARK: - Lazy scroll by default
//
// Authored pages are almost always `SCROLL_VIEW > STACK(padding, gap) > sections`. The scroll
// view already renders its children in a `LazyVStack`, but that single wrapper STACK is its only
// child, so it becomes one lazy item and the whole page realises at mount. With
// `PerfFlags.lazyScrollByDefault` on, `planLazyScroll` recognises a wrapper that only lays
// its children out, and `LazyScrollContent` renders the wrapper's children as the lazy items
// instead, with any `EACH` among them expanded into one item per instance.
//
// Which scroll views unwrap is one predicate shared with the other clients (`planLazyScroll`),
// so that a page is lazy, or not, on every platform alike.
//
// The unwrapped rendering keeps the wrapper's layout inputs: its spacing moves onto the
// `LazyVStack`, its padding and fill-width frame onto the `LazyVStack`'s outside, and every child
// is rendered with exactly the inputs the wrapper's own child loop gave it (`parentType: .stack`,
// the wrapper as `parent`, its index), so the per-child treatments (`AlignSelfModifier`, a child
// STACK's fill-width rule, list markers) resolve identically.
//
// Where the output differs from the wrapped rendering, on purpose:
// - Horizontal position of a leading-aligned column. The wrapper `VStack` was as wide as its
//   widest child and was then centred by its fill-width frame, so when no child spanned the
//   width the whole left-aligned column sat in the middle of the screen. The `LazyVStack` spans
//   the scroll view's width, so the same children sit flush with the leading padding edge. That
//   is the CSS block-layout result (and Android's `Column`), and is the intended output.
// - `scroll_on_end_reached`. The wrapper was the scroll view's only child, so the end action
//   fired as soon as the page mounted. Unwrapped, it fires when the last item is realised (or,
//   for a virtualised scroll view, when an item at or past the threshold fraction of all items
//   is, which counts headers and footers as well as repeater instances).
// - `hidden` children and instances are left out of the item list, so they take no gap (CSS
//   `display: none`); the wrapper's `VStack` got an empty child for each.

/// Why `planLazyScroll` kept a scroll view's content as it was.
enum LazyScrollKeepReason: Equatable {
  /// The scroll view is inside another vertical scroll view rendered with the flag on, and its
  /// own height is not bounded. Kept conservatively, matching Android (where a `LazyColumn`
  /// inside an unbounded vertical scroll cannot be measured); not verified to be necessary on
  /// iOS.
  case nested
  /// `virtual` / `virtualized` / `isVirtualized` is `"false"` on the scroll view.
  case optedOut
  /// The scroll view does not have exactly one child, or that child is not a STACK.
  case notSingleStack
  /// A host app overrides the STACK or EACH builder, so their rendering is not ours to replicate.
  case hostOverride
  /// The scroll view's own `align-items` is set to something other than `stretch`.
  case scrollAlignment
  /// A percentage padding edge on the scroll view or the wrapper.
  case percentagePadding
  /// The sole child STACK decorates, sizes or aligns itself in a way a lazy list cannot reproduce.
  case notHoistableWrapper
  /// The wrapper's gap is a percentage or its `justify-content` is not start.
  case wrapperGap
  /// An item is or contains an overlay or a lifecycle that recreating it would replay or tear
  /// down (`RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE`).
  case overlayOrLifecycle
  /// An item has a `flex-grow` or `flex-shrink`, or is a vertical scroll view without a bounded
  /// height, which a lazy stack cannot distribute.
  case childNeedsWeight
  /// The wrapper has no visible children.
  case empty
  /// Fewer than `PerfFlags.lazyScrollMinItems` visible items, the author did not ask for
  /// virtualisation, and this scroll view has not been unwrapped before.
  case belowThreshold
}

/// One item of an unwrapped scroll view: a child of the wrapper STACK, or one instance of an
/// `EACH` that was among them.
struct LazyScrollItem: Identifiable {
  /// `.id()` target: the node's authored id, so `ScrollViewProxy` `scrollTo(id)` finds it
  /// realised or not. When the id is empty, a compiler auto-id (`node_<N>`), or a preceding item
  /// already used it, a structural key that does not move when a repeater before it grows or
  /// shrinks: `"\u{1}w<wrapper child index>"` for a wrapper child, `"\u{1}<EACH's child
  /// index>:<instance index>"` for an instance.
  let id: String
  /// `ForEach` diffing key: `"\(id):\(typeCode)"` so slot reuse across route swaps never reuses a
  /// view slot when the node type at that position or id changes.
  let slotIdentity: String
  /// Position in the flattened item list.
  let index: Int
  let node: UpbNode
  /// What the node was rendered with before unwrapping: the wrapper and `.stack` for a wrapper
  /// child, the `EACH` and nil for an instance (`RepeaterView`'s eager branch passes no type).
  let parent: UpbNode
  let parentType: ClientNodeType?
  let parentDirection: Int32
  /// The item's position under `parent`, as `renderedSiblingIndex` hands it on: the negative
  /// distance from the end under a reversed `<ol>`.
  let siblingIndex: Int
  /// Whether the item renders `siblingIndex` (`childrenRenderSiblingIndex` of `parent`). Only
  /// then is it handed to the item's `RenderSwiftUINode`, which compares it: otherwise a removal
  /// above a realised item would re-render it.
  let rendersSiblingIndex: Bool
  /// Top padding that turns the lazy stack's spacing (the wrapper's gap) into the repeater's own
  /// spacing between two consecutive instances of one `EACH`. Zero for every other item.
  let topAdjustment: CGFloat
  /// Whether this item is an empty repeater placeholder (`lazyScrollPackedPlaceholderBit`).
  var isPlaceholder: Bool = false
}

/// Lazily materialized SwiftUI metadata (`items`, `splicedRepeaterIds`, `watchIds`, `anchorIds`)
/// for a `LazyScrollPlan`. `FlatScrollView` operates directly on the plan's handle/float arrays
/// and never materializes per-item strings or `LazyScrollItem` structs unless an item falls back
/// to SwiftUI or a caller queries `items` / `watchIds` / `splicedRepeaterIds` / `anchorIds`.
private final class LazyScrollMaterialized {
  let vp: Int64
  let scroll: UpbNode
  let stack: UpbNode
  let itemHandles: [Int64]
  let containerHandles: [Int64]
  let topAdjustments: [CGFloat]
  let placeholders: [Bool]
  let rawObservedHandles: [Int64]

  private var computed = false
  private var _items: [LazyScrollItem] = []
  private var _splicedRepeaterIds: [String] = []
  private var _watchIds: [String] = []
  private var _anchorIds: [String] = []

  init(
    vp: Int64,
    scroll: UpbNode,
    stack: UpbNode,
    itemHandles: [Int64],
    containerHandles: [Int64],
    topAdjustments: [CGFloat],
    placeholders: [Bool],
    rawObservedHandles: [Int64]
  ) {
    self.vp = vp
    self.scroll = scroll
    self.stack = stack
    self.itemHandles = itemHandles
    self.containerHandles = containerHandles
    self.topAdjustments = topAdjustments
    self.placeholders = placeholders
    self.rawObservedHandles = rawObservedHandles
  }

  private func ensureComputed() {
    guard !computed else { return }
    computed = true
    let precomputed = PerfFlags.precomputedTreeAndAbi
    let nItems = itemHandles.count

    var nonPlaceholderItemHandles = Set<Int64>()
    nonPlaceholderItemHandles.reserveCapacity(nItems)
    for i in 0..<nItems where !placeholders[i] {
      nonPlaceholderItemHandles.insert(itemHandles[i])
    }

    var watchIds: [String] = []
    for h in rawObservedHandles {
      guard h != scroll.handle && !nonPlaceholderItemHandles.contains(h) else { continue }
      let obsId = UpbNode(handle: h).id(vp: vp)
      if !obsId.isEmpty && !watchIds.contains(obsId) {
        watchIds.append(obsId)
      }
    }

    var nodes: [UpbNode] = []
    var parents: [UpbNode] = []
    var parentTypes: [ClientNodeType?] = []
    var siblingIndexes: [Int] = []
    var rendersSiblingIndexes: [Bool] = []
    var parentRendersIndex: [Int64: (renders: Bool, fromEndCount: Int?)] = [:]
    var fallbackKeys: [String] = []
    var spliced: [String] = []
    var seenSplicedHandles = Set<Int64>()

    nodes.reserveCapacity(nItems)
    parents.reserveCapacity(nItems)
    parentTypes.reserveCapacity(nItems)
    siblingIndexes.reserveCapacity(nItems)
    rendersSiblingIndexes.reserveCapacity(nItems)
    fallbackKeys.reserveCapacity(nItems)

    func stackPathPrefix(from stackContainer: UpbNode) -> String {
      var indices: [Int32] = []
      var cur = stackContainer
      var depth = 0
      while cur.isValid && cur.handle != stack.handle && cur.handle != scroll.handle && depth < 8 {
        indices.append(max(cur.indexInParent(vp: vp), 0))
        cur = cur.parent(vp: vp)
        depth += 1
      }
      if indices.isEmpty { return "" }
      return indices.reversed().map(String.init).joined(separator: "/") + "/"
    }

    for i in 0..<nItems {
      let nodeHandle = itemHandles[i]
      let containerHandle = containerHandles[i]
      let isPlaceholder = placeholders[i]
      let node = UpbNode(handle: nodeHandle)
      let container = UpbNode(handle: containerHandle)
      let containerFlags = container.renderFlags(vp: vp)
      let containerType =
        precomputed
        ? renderFlagsNodeType(containerFlags)
        : ClientNodeType.fromProtoType(container.type(vp: vp))
      let isSplicedInstance =
        !isPlaceholder && nodeHandle != containerHandle && containerType == .each

      let parent: UpbNode
      let parentType: ClientNodeType?
      let fallbackKey: String
      let siblingIndex = max(Int(node.indexInParent(vp: vp)), 0)

      if isSplicedInstance {
        parent = container
        parentType = nil
        if seenSplicedHandles.insert(containerHandle).inserted {
          let eachId = container.id(vp: vp)
          if !eachId.isEmpty {
            spliced.append(eachId)
          }
        }
        let eachParent = container.parent(vp: vp)
        let prefix = stackPathPrefix(from: eachParent)
        let eachIndex = max(Int(container.indexInParent(vp: vp)), 0)
        fallbackKey = "\u{1}\(prefix)\(eachIndex):\(siblingIndex)"
      } else {
        parent = (isPlaceholder && nodeHandle == containerHandle) ? node.parent(vp: vp) : container
        parentType = .stack
        let prefix = stackPathPrefix(from: parent)
        fallbackKey = "\u{1}w\(prefix)\(siblingIndex)"
      }

      nodes.append(node)
      parents.append(parent)
      parentTypes.append(parentType)
      let rendering: (renders: Bool, fromEndCount: Int?)
      if let known = parentRendersIndex[parent.handle] {
        rendering = known
      } else {
        let renders = childrenRenderSiblingIndex(parent, vp: vp)
        let fromEndCount =
          renders && parent.listMarkerReversedVal(vp: vp) ? Int(parent.childCount(vp: vp)) : nil
        rendering = (renders, fromEndCount)
        parentRendersIndex[parent.handle] = rendering
      }
      rendersSiblingIndexes.append(rendering.renders)
      siblingIndexes.append(
        renderedSiblingIndex(
          siblingIndex, count: rendering.fromEndCount ?? 0, fromEnd: rendering.fromEndCount != nil))
      fallbackKeys.append(fallbackKey)
    }

    var seen = Set<String>()
    var items: [LazyScrollItem] = []
    items.reserveCapacity(nodes.count)
    for (index, node) in nodes.enumerated() {
      let itemFlags = node.renderFlags(vp: vp)
      let typeCode = Int((itemFlags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK)
      let identity: String
      let isInstance = parentTypes[index] == nil
      if precomputed && !isInstance && (itemFlags & RENDER_FLAG_MAY_BE_INVALIDATED) == 0 {
        identity = fallbackKeys[index]
      } else {
        let nodeId = node.id(vp: vp)
        identity =
          (nodeId.isEmpty || (precomputed && isCompilerAutoId(nodeId))
            || !seen.insert(nodeId).inserted)
          ? fallbackKeys[index] : nodeId
      }
      items.append(
        LazyScrollItem(
          id: identity, slotIdentity: "\(identity):\(typeCode)", index: index, node: node,
          parent: parents[index], parentType: parentTypes[index],
          parentDirection: parentTypes[index] == .stack
            ? STACK_DIRECTION_VERTICAL : STACK_DIRECTION_UNSPECIFIED,
          siblingIndex: siblingIndexes[index], rendersSiblingIndex: rendersSiblingIndexes[index],
          topAdjustment: topAdjustments[index], isPlaceholder: placeholders[index]))
    }

    let wrapperId = stack.id(vp: vp)
    let scrollId = scroll.id(vp: vp)
    var anchorIds: [String] = []
    if !wrapperId.isEmpty && !seen.contains(wrapperId) {
      anchorIds.append(wrapperId)
    }
    if !scrollId.isEmpty && !seen.contains(scrollId) && !anchorIds.contains(scrollId) {
      anchorIds.append(scrollId)
    }

    self._items = items
    self._splicedRepeaterIds = spliced
    self._watchIds = watchIds
    self._anchorIds = anchorIds
  }

  var items: [LazyScrollItem] {
    ensureComputed()
    return _items
  }

  var splicedRepeaterIds: [String] {
    ensureComputed()
    return _splicedRepeaterIds
  }

  var watchIds: [String] {
    ensureComputed()
    return _watchIds
  }

  var anchorIds: [String] {
    ensureComputed()
    return _anchorIds
  }
}

/// How to render an unwrapped scroll view; see `planLazyScroll`.
struct LazyScrollPlan {
  let scrollViewHandle: Int64
  let wrapperHandle: Int64
  let stack: UpbNode
  let itemHandles: [Int64]
  let containerHandles: [Int64]
  let topAdjustments: [CGFloat]
  let placeholders: [Bool]
  let placeholderCount: Int
  let observedHandles: [Int64]
  let spacing: CGFloat
  let padding: EdgeInsets
  /// Whether the wrapper filled the scroll view's width (`stackFillsWidth`).
  let fillsWidth: Bool
  fileprivate let materialized: LazyScrollMaterialized
  /// When the wrapper is a centered column (`max-width` with `align-self: center`), the widest an
  /// item may be, in points (the planner's `item_max_width_dp`); nil when items take the full width.
  var itemMaxWidth: CGFloat? = nil

  /// Where items sit in a list `boundsWidth` wide at `density`: after the leading padding and, under
  /// `itemMaxWidth`, capped and centered in the width the padding leaves.
  func itemSpan(boundsWidth: CGFloat, density: CGFloat) -> (x: CGFloat, width: CGFloat) {
    let avail = max(0, boundsWidth - (padding.leading + padding.trailing) * density)
    guard let cap = itemMaxWidth, cap * density < avail else {
      return (padding.leading * density, avail)
    }
    let w = cap * density
    return (padding.leading * density + (avail - w) / 2, w)
  }

  var size: Int { itemHandles.count }
  var items: [LazyScrollItem] { materialized.items }
  /// Ids of the `EACH` nodes whose instances were spliced in.
  var splicedRepeaterIds: [String] { materialized.splicedRepeaterIds }
  /// The node ids whose engine patches must re-plan this scroll view now that the nodes have no
  /// `RenderSwiftUINode` of their own: the wrapper, every flattened section `STACK`, every
  /// spliceable `EACH` (spliced, or kept as one empty item until its first visible instance), and
  /// every `hidden` child or instance left out of the items.
  var watchIds: [String] { materialized.watchIds }
  /// Ids that scroll to the top of the unwrapped content, where the wrapper used to start: the
  /// wrapper's and the scroll view's own (Android maps both to item 0).
  var anchorIds: [String] { materialized.anchorIds }
}

enum LazyScrollOutcome {
  case unwrap(LazyScrollPlan)
  case keep(LazyScrollKeepReason)

  var plan: LazyScrollPlan? {
    if case .unwrap(let plan) = self { return plan }
    return nil
  }

  var keepReason: LazyScrollKeepReason? {
    if case .keep(let reason) = self { return reason }
    return nil
  }
}

/// Whether the author turned virtualisation off explicitly on `scroll` via
/// the typed `optional bool scroll_virtualized = false`.
func scrollOptsOutOfVirtualization(_ scroll: UpbNode, vp: Int64) -> Bool {
  return scroll.isValid && scroll.hasScrollVirtualized(vp: vp) && !scroll.scrollVirtualized(vp: vp)
}

private let lazyScrollPackedHeaderLen = 5
private let lazyScrollPackedPaddingLen = 12
private let lazyScrollPackedItemStride = 3
private let lazyScrollPackedPlaceholderBit: Int64 = 1 << 32
/// Trailing slots after the observed handles: the item width cap (`f32` dp bits, 0 for none).
private let lazyScrollPackedTrailerLen = 1
private let lazyScrollHostOverrideStack: UInt32 = 1 << 0
private let lazyScrollHostOverrideEach: UInt32 = 1 << 1

private func unpackLazyScrollEdge(_ bits: Int64) -> CGFloat? {
  let value = Float(bitPattern: UInt32(truncatingIfNeeded: bits))
  return value.isNaN ? nil : CGFloat(value)
}

private func unpackLazyScrollKeepReason(_ code: Int64) -> LazyScrollKeepReason {
  switch code {
  case 2: return .nested
  case 3: return .optedOut
  case 4: return .scrollAlignment
  case 5: return .percentagePadding
  case 6: return .notHoistableWrapper
  case 7: return .wrapperGap
  case 8: return .overlayOrLifecycle
  case 9: return .childNeedsWeight
  case 10: return .belowThreshold
  default: return .notHoistableWrapper
  }
}

/// Decides whether a vertical `scroll` view's single wrapper STACK can be unwrapped into lazy
/// items, and if so how to render them. Structural planning delegates to the shared Rust planner
/// (`upbPlanLazyScrollPacked` -> `aether_lazy_scroll::plan_lazy_scroll_items`).
func planLazyScroll(
  scroll: UpbNode,
  vp: Int64,
  viewportState: AetherHostState,
  stateStore: StateStore,
  isVirtualized: Bool,
  isNested: Bool,
  wasUnwrapped: Bool = false,
  allowOptedOut: Bool = false,
  layoutDirection: LayoutDirection = .leftToRight,
  observeStateStore: Bool = true
) -> LazyScrollOutcome {
  let precomputed = PerfFlags.precomputedTreeAndAbi
  if !allowOptedOut && scrollOptsOutOfVirtualization(scroll, vp: vp) { return .keep(.optedOut) }
  if isNested && !lazyScrollHasBoundedHeight(scroll, vp: vp, viewportState: viewportState) {
    return .keep(.nested)
  }
  let childCount = scroll.childCount(vp: vp)
  var onlyChildType: ClientNodeType? = nil
  if childCount == 1 {
    let onlyChild =
      precomputed
      ? scroll.child(vp: vp, index: 0) : (scroll.children(vp: vp).first ?? UpbNode(handle: -1))
    let onlyChildFlags = onlyChild.renderFlags(vp: vp)
    let resolvedType =
      precomputed
      ? renderFlagsNodeType(onlyChildFlags, node: onlyChild, vp: vp)
      : ClientNodeType.fromProtoType(onlyChild.type(vp: vp))
    onlyChildType = resolvedType
    // A plain STACK only: APP_BAR / DIALOG_ACTIONS render through their own builders, so their
    // children are never hoisted into lazy items.
    if !allowOptedOut && resolvedType != .stack && resolvedType != .each {
      return .keep(.notSingleStack)
    }
  } else if !allowOptedOut {
    return .keep(.notSingleStack)
  }
  if ComponentRegistry.shared.hasHostOverride(for: .stack)
    || ComponentRegistry.shared.hasHostOverride(for: .each)
  {
    return .keep(.hostOverride)
  }

  var hostOverrides: UInt32 = 0
  if ComponentRegistry.shared.hasHostOverride(for: .stack) {
    hostOverrides |= lazyScrollHostOverrideStack
  }
  if ComponentRegistry.shared.hasHostOverride(for: .each) {
    hostOverrides |= lazyScrollHostOverrideEach
  }
  let vpBounds = aetherViewportBounds()
  guard
    let packed = upbPlanLazyScrollPacked(
      vp: vp,
      scrollView: scroll.handle,
      isVirtualized: isVirtualized,
      hostOverrides: hostOverrides,
      viewportWidthDp: Float(vpBounds.width),
      viewportHeightDp: Float(vpBounds.height)
    ),
    packed.count >= lazyScrollPackedHeaderLen + lazyScrollPackedPaddingLen
  else {
    return .keep(.notHoistableWrapper)
  }
  let status = packed[0]
  if status < 0 {
    return .keep(unpackLazyScrollKeepReason(-status - 1))
  }
  let wrapperHandle = packed[2]
  if !allowOptedOut && onlyChildType == .stack && wrapperHandle <= 0 {
    return .keep(.notHoistableWrapper)
  }
  let stack = wrapperHandle > 0 ? UpbNode(handle: wrapperHandle) : scroll
  let rawStackFlags = stack.renderFlags(vp: vp)
  let nItems = Int(packed[3])
  let nObserved = Int(packed[4])
  let itemsStart = lazyScrollPackedHeaderLen + lazyScrollPackedPaddingLen
  let observedStart = itemsStart + nItems * lazyScrollPackedItemStride

  var rawObservedHandles: [Int64] = []
  var observedHandles: [Int64] = [scroll.handle]
  if observedStart + nObserved <= packed.count {
    rawObservedHandles.reserveCapacity(nObserved)
    observedHandles.reserveCapacity(1 + nObserved)
    for i in 0..<nObserved {
      let h = packed[observedStart + i]
      rawObservedHandles.append(h)
      if h != scroll.handle {
        observedHandles.append(h)
      }
    }
  }

  if observeStateStore && !rawObservedHandles.isEmpty {
    var nonPlaceholderItemHandles = Set<Int64>()
    nonPlaceholderItemHandles.reserveCapacity(nItems)
    for i in 0..<nItems {
      let o = itemsStart + i * lazyScrollPackedItemStride
      let isPlaceholder = (packed[o + 2] & lazyScrollPackedPlaceholderBit) != 0
      if !isPlaceholder {
        nonPlaceholderItemHandles.insert(packed[o])
      }
    }
    for h in rawObservedHandles {
      guard h != scroll.handle && !nonPlaceholderItemHandles.contains(h) else { continue }
      let obsNode = UpbNode(handle: h)
      let obsFlags = obsNode.renderFlags(vp: vp)
      let obsType =
        precomputed
        ? renderFlagsNodeType(obsFlags) : ClientNodeType.fromProtoType(obsNode.type(vp: vp))
      if obsType == .each {
        if let info = obsNode.repeaterInfoVal(vp: vp), !info.itemsStateKey.isEmpty {
          _ = stateStore.observedState(key: "\(info.itemsStateKey).length")
          if !info.filterQueryStateKey.isEmpty {
            _ = stateStore.observedState(key: info.filterQueryStateKey)
          }
        }
      }
    }
  }

  if nItems == 0 { return .keep(.empty) }

  let scrollFlags = scroll.renderFlags(vp: vp)
  let fillsWidth = stackFillsWidth(
    parent: scroll, parentFlags: scrollFlags, vp: vp, viewportState: viewportState)
  let currentDir = stack.layoutDirectionVal(vp: vp) ?? layoutDirection
  let isRtl = currentDir == .rightToLeft
  let wLeft = unpackLazyScrollEdge(packed[11])
  let wTop = unpackLazyScrollEdge(packed[12])
  let wRight = unpackLazyScrollEdge(packed[13])
  let wBottom = unpackLazyScrollEdge(packed[14])
  let wStart = unpackLazyScrollEdge(packed[15])
  let wEnd = unpackLazyScrollEdge(packed[16])
  let totalPadding = EdgeInsets(
    top: wTop ?? 0,
    leading: (wStart ?? (isRtl ? wRight : wLeft)) ?? 0,
    bottom: wBottom ?? 0,
    trailing: (wEnd ?? (isRtl ? wLeft : wRight)) ?? 0
  )

  let hasContainerLayout = (rawStackFlags & RENDER_FLAG_HAS_CONTAINER_LAYOUT) != 0
  let spacing =
    wrapperHandle > 0
      && (precomputed ? (rawStackFlags & RENDER_FLAG_HAS_GAP) != 0 : hasContainerLayout)
    ? (stack.gapCgFloat(vp: vp, viewportState: viewportState) ?? 0.0) : 0.0

  var itemHandles: [Int64] = []
  var containerHandles: [Int64] = []
  var adjustments: [CGFloat] = []
  var placeholders: [Bool] = []
  var placeholderCount = 0

  itemHandles.reserveCapacity(nItems)
  containerHandles.reserveCapacity(nItems)
  adjustments.reserveCapacity(nItems)
  placeholders.reserveCapacity(nItems)

  for i in 0..<nItems {
    let o = itemsStart + i * lazyScrollPackedItemStride
    let nodeHandle = packed[o]
    let containerHandle = packed[o + 1]
    let packedGap = packed[o + 2]
    let isPlaceholder = (packedGap & lazyScrollPackedPlaceholderBit) != 0
    let gapBits = UInt32(truncatingIfNeeded: packedGap & 0xFFFF_FFFF)
    let itemGap = CGFloat(Float(bitPattern: gapBits))
    if isPlaceholder {
      placeholderCount += 1
    }
    let adjustment = i == 0 ? 0.0 : (itemGap - spacing)
    itemHandles.append(nodeHandle)
    containerHandles.append(containerHandle)
    adjustments.append(adjustment)
    placeholders.append(isPlaceholder)
  }

  if !allowOptedOut && nItems - placeholderCount < PerfFlags.lazyScrollMinItems
    && !isVirtualized && !wasUnwrapped
  {
    return .keep(.belowThreshold)
  }

  let materialized = LazyScrollMaterialized(
    vp: vp,
    scroll: scroll,
    stack: stack,
    itemHandles: itemHandles,
    containerHandles: containerHandles,
    topAdjustments: adjustments,
    placeholders: placeholders,
    rawObservedHandles: rawObservedHandles
  )
  return .unwrap(
    LazyScrollPlan(
      scrollViewHandle: scroll.handle,
      wrapperHandle: wrapperHandle,
      stack: stack,
      itemHandles: itemHandles,
      containerHandles: containerHandles,
      topAdjustments: adjustments,
      placeholders: placeholders,
      placeholderCount: placeholderCount,
      observedHandles: observedHandles,
      spacing: spacing,
      padding: totalPadding,
      fillsWidth: fillsWidth,
      materialized: materialized,
      itemMaxWidth: lazyScrollPackedItemMaxWidth(
        packed, at: observedStart + nObserved)
    )
  )
}

/// The packed plan's item width cap at `index` (after the observed handles), nil when absent or 0.
func lazyScrollPackedItemMaxWidth(_ packed: [Int64], at index: Int) -> CGFloat? {
  guard index >= 0, index + lazyScrollPackedTrailerLen <= packed.count else { return nil }
  let cap = Float(bitPattern: UInt32(truncatingIfNeeded: packed[index] & 0xFFFF_FFFF))
  return cap > 0 ? CGFloat(cap) : nil
}

/// Caps a lazy stack at a centered column wrapper's item width and centers it (no-op without one).
struct LazyItemCapModifier: ViewModifier {
  let maxWidth: CGFloat?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let maxWidth {
      content.frame(maxWidth: maxWidth).frame(maxWidth: .infinity)
    } else {
      content
    }
  }
}

/// Whether `node` has a bounded height: a `height` or `max-height` that resolves to points.
private func lazyScrollHasBoundedHeight(
  _ node: UpbNode, vp: Int64, viewportState: AetherHostState
) -> Bool {
  return (node.renderFlags(vp: vp) & RENDER_FLAG_HAS_SIZE_CONSTRAINTS) != 0
    && (node.heightCgFloat(vp: vp, viewportState: viewportState) != nil
      || node.maxHeightCgFloat(vp: vp, viewportState: viewportState) != nil)
}

/// The first item whose appearance fires `scroll_on_end_reached`: the last item, or, when
/// virtualised, the item at the `threshold` fraction of the list, clamped to the list. Every
/// item from there on fires it too (`LazyScrollContent`). Nil for an empty list.
func lazyScrollEndIndex(itemCount: Int, isVirtualized: Bool, threshold: Double) -> Int? {
  guard itemCount > 0 else { return nil }
  let last = itemCount - 1
  let position = Double(itemCount) * threshold
  guard isVirtualized, position.isFinite else { return last }
  return Int(min(max(position, 0), Double(last)))
}

/// The node ids whose engine patches could turn a kept `scroll` into an unwrapped one: its
/// wrapper candidate, every nested `STACK` or `EACH` inside that, and every `hidden` child of it
/// (which counts towards the threshold once shown). Empty ids are left out.
func lazyScrollWatchIds(scroll: UpbNode, vp: Int64) -> [String] {
  guard scroll.childCount(vp: vp) == 1, let stack = scroll.children(vp: vp).first else {
    return []
  }
  var ids: [String] = []
  let stackId = stack.id(vp: vp)
  if !stackId.isEmpty { ids.append(stackId) }
  let precomputed = PerfFlags.precomputedTreeAndAbi
  func collectWatchIds(in container: UpbNode, depth: Int) {
    container.forEachChild(vp: vp) { child in
      let childFlags = child.renderFlags(vp: vp)
      let childType =
        precomputed
        ? renderFlagsNodeType(childFlags, node: child, vp: vp)
        : ClientNodeType.fromProtoType(child.type(vp: vp))
      let isHidden =
        (childFlags & RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY) != 0 && child.hiddenVal(vp: vp)
      if childType == .each || isHidden {
        let childId = child.id(vp: vp)
        if !childId.isEmpty { ids.append(childId) }
      } else if childType == .stack && depth < 8 && (childFlags & STYLE_MASK_PADDING) == 0 {
        let childId = child.id(vp: vp)
        if !childId.isEmpty { ids.append(childId) }
        collectWatchIds(in: child, depth: depth + 1)
      }
    }
  }
  collectWatchIds(in: stack, depth: 0)
  return ids
}

private struct InsideVerticalScrollKey: EnvironmentKey {
  static let defaultValue = false
}

extension EnvironmentValues {
  /// True below the content of a vertical scroll view rendered with
  /// `PerfFlags.lazyScrollByDefault` on; a nested vertical scroll view keeps its content
  /// as it is (`LazyScrollKeepReason.nested`).
  var aetherInsideVerticalScroll: Bool {
    get { self[InsideVerticalScrollKey.self] }
    set { self[InsideVerticalScrollKey.self] = newValue }
  }
}

/// Whether a `LazyScrollContent` has unwrapped before. A reference, so that recording it while
/// the body is evaluated does not invalidate the view (Android keeps the same bit in a
/// `remember`ed array).
private final class LazyScrollStickiness {
  var wasUnwrapped = false
  var vp: Int64 = 0
  var treeGeneration: Int32 = -1
}

/// The content of a vertical `SCROLL_VIEW` whose single child is a STACK, rendered with
/// `PerfFlags.lazyScrollByDefault` on: the wrapper's children as lazy items when
/// `planLazyScroll` unwraps it, and exactly the scroll view's usual `LazyVStack` otherwise.
///
/// Unwrapping takes the wrapper's `RenderSwiftUINode` out of the tree, and with it the
/// invalidation subscription for the wrapper's id, which is how an engine patch to the wrapper
/// (a new child list, a class toggle that gives it a background) used to reach the screen. While
/// unwrapped, this view subscribes to `LazyScrollPlan.watchIds` in its place and re-plans when one
/// fires, while unchanged items keep their handles and skip body re-evaluation via
/// `RenderSwiftUINode.==`.
///
/// What re-plans a kept scroll view:
/// - the state reads the plan made, since it runs inside a dependency scope of its own (those
///   include each spliceable repeater's items and filter keys, so a list that grows past the
///   threshold unwraps at once);
/// - for `.belowThreshold` and `.empty`, an engine patch to the wrapper, an `EACH` in it or a
///   `hidden` child of it (a repeater without an items key grows only through such a patch);
/// - any re-render of the scroll view.
/// Not re-planned until then: a patch that removes whatever else kept the wrapper. The kept
/// rendering is correct either way, just not lazy.
///
/// Once unwrapped, the scroll view stays unwrapped while it stays eligible apart from the
/// threshold (`planLazyScroll`'s `wasUnwrapped`).
struct LazyScrollContent: View {
  @Environment(\.redrawTrigger) private var redrawTrigger
  @Environment(\.aetherInsideVerticalScroll) private var isNested
  @Environment(\.nodeInvalidation) private var tracker
  @State private var generation = 0
  @State private var stickiness = LazyScrollStickiness()

  let scroll: UpbNode
  /// The scroll view's children as `renderAetherScrollViewNode` identified them, for the kept
  /// rendering.
  let siblings: [SiblingIdentity]
  let context: SwiftUIComponentContext
  /// Unique within the viewport for this scroll view (`renderAetherScrollViewNode`'s scrollKey).
  let scrollKey: String
  let scrollSpacing: CGFloat
  let isVirtualized: Bool
  let endThreshold: Double
  /// The end-reached child for the kept rendering, as `renderAetherScrollViewNode` computed it.
  let keptThresholdChildIndex: Int?
  /// `scroll_on_end_reached`, `scroll_is_loading_key` and the scroll view's id, for
  /// `fireScrollEndReached`.
  let onEnd: String?
  let isLoadingKey: String?
  let scrollNodeId: String
  var showsIndicators: Bool = true
  /// `scroll_overscan_count`: rows prepared beyond the visible window (`LazyPrefetch`).
  var overscanRows: Int = 0

  /// Held back while a windowed repeater of the scroll view has items to mount (`ScrollEndGate`).
  private func triggerScrollEnd() {
    let context = self.context
    let onEnd = self.onEnd
    let isLoadingKey = self.isLoadingKey
    let scrollNodeId = self.scrollNodeId
    ScrollEndGate.shared.reachedEnd(
      scroll: scroll, vp: context.vp, viewportState: context.viewportState
    ) {
      fireScrollEndReached(
        scroll: scroll, onEnd: onEnd, isLoadingKey: isLoadingKey, nodeId: scrollNodeId,
        context: context)
    }
  }

  var body: some View {
    // Dependencies of this body, as `RenderSwiftUINode` records them for a node.
    let _ = redrawTrigger
    let _ = generation
    NodeDependencyScope(scopeId: lazyScopeId, observesInvalidation: true) {
      plannedContent
    }
    .environment(\.aetherInsideVerticalScroll, true)
    // The lazy items stay registered when the view disappears: if it comes back without a body
    // re-run (a tab or navigation round trip), its items are still realised. A new tree
    // generation prunes them (`NodeInvalidationTracker.noteTreeGeneration`).
    .onDisappear { [scope = lazyScopeId] in
      LazyPrefetch.shared.forget(scope: scope)
    }
  }

  /// This view's invalidation scope. The tracker invalidates it to redraw one realised item
  /// (`NodeInvalidationTracker.setLazyItems`, `lazyItemRedrawGeneration`).
  private var lazyScopeId: String { "\(scrollKey):lazy-scroll" }

  /// `context` with the subtree redraws asked of `watchIds` folded into its `renderEnv`: those
  /// nodes have no view of their own here, so this view hands their redraw to what it renders.
  private func redrawContext(_ watchIds: [String]) -> SwiftUIComponentContext {
    var context = self.context
    let generation = tracker.subtreeRedrawGeneration(for: watchIds)
    if generation != 0 {
      context.renderEnv = context.renderEnv?.withSubtreeRedraw(generation: generation)
    }
    return context
  }

  /// Plans this scroll view, and records when it unwraps (see `LazyScrollStickiness`).
  private func currentOutcome() -> LazyScrollOutcome {
    let treeGen = c_upb_tree_generation(context.vp)
    if stickiness.vp != context.vp || stickiness.treeGeneration != treeGen {
      stickiness.vp = context.vp
      stickiness.treeGeneration = treeGen
      stickiness.wasUnwrapped = false
    }
    let outcome = planLazyScroll(
      scroll: scroll, vp: context.vp, viewportState: context.viewportState,
      stateStore: context.stateStore, isVirtualized: isVirtualized, isNested: isNested,
      wasUnwrapped: stickiness.wasUnwrapped,
      layoutDirection: context.renderEnv?.layoutDirection ?? .leftToRight)
    if outcome.plan != nil { stickiness.wasUnwrapped = true }
    return outcome
  }

  @ViewBuilder
  private var plannedContent: some View {
    let vp = context.vp
    switch currentOutcome() {
    case .unwrap(let plan):
      let handles = plan.itemHandles
      let _ = tracker.setLazyItems(handles, scope: lazyScopeId)
      let windowTails = windowedRepeaterTails(plan)
      let watchWindow = repeaterWindowingActive(vp: vp, viewportState: context.viewportState)
      #if canImport(UIKit)
        if flatCanvasQualifies(
          plan: plan, vp: vp, isVirtualized: isVirtualized,
          hasPendingRepeaters: !windowTails.isEmpty)
        {
          watching(
            plan.watchIds,
            FlatScrollViewRepresentable(
              plan: plan,
              scroll: scroll,
              context: redrawContext(plan.watchIds),
              scrollKey: scrollKey,
              showsIndicators: showsIndicators,
              isVirtualized: isVirtualized,
              endThreshold: endThreshold,
              triggerScrollEnd: triggerScrollEnd,
              onItemAppeared: { [overscanRows] index, itemHandles in
                LazyPrefetch.shared.itemAppeared(
                  scope: lazyScopeId, index: index, vp: vp, handles: itemHandles,
                  overscanRows: overscanRows)
                if watchWindow {
                  itemAppeared(index: index, windowTails: windowTails, handles: itemHandles)
                }
              }
            )
            .aetherBoundsRoot()
          )
        } else {
          ScrollView(.vertical, showsIndicators: showsIndicators) {
            watching(
              plan.watchIds,
              unwrapped(plan, handles: handles, context: redrawContext(plan.watchIds))
            )
            .aetherBoundsRoot()
          }
        }
      #else
        ScrollView(.vertical, showsIndicators: showsIndicators) {
          watching(
            plan.watchIds, unwrapped(plan, handles: handles, context: redrawContext(plan.watchIds))
          )
          .aetherBoundsRoot()
        }
      #endif
    case .keep(let reason):
      let _ = tracker.setLazyItems([], scope: lazyScopeId)
      let watchIds =
        reason == .belowThreshold || reason == .empty
        ? lazyScrollWatchIds(scroll: scroll, vp: vp) : []
      ScrollView(.vertical, showsIndicators: showsIndicators) {
        watching(
          watchIds,
          renderScrollChildrenVertically(
            scroll: scroll, siblings: siblings, vp: vp, context: redrawContext(watchIds),
            spacing: scrollSpacing, thresholdChildIndex: keptThresholdChildIndex,
            triggerScrollEnd: triggerScrollEnd)
        )
        .aetherBoundsRoot()
      }
    }
  }

  private func unwrapped(
    _ plan: LazyScrollPlan, handles: [Int64], context: SwiftUIComponentContext
  ) -> some View {
    let endIndex =
      (onEnd?.isEmpty ?? true)
      ? nil
      : lazyScrollEndIndex(
        itemCount: plan.items.count, isVirtualized: isVirtualized, threshold: endThreshold)
    let triggerScrollEnd = self.triggerScrollEnd
    let windowTails = windowedRepeaterTails(plan)
    let watchWindow = repeaterWindowingActive(vp: context.vp, viewportState: context.viewportState)
    let tracker = self.tracker
    let scope = lazyScopeId
    let vp = context.vp
    let overscanRows = self.overscanRows
    return LazyVStack(alignment: .leading, spacing: plan.spacing) {
      ForEach(plan.items, id: \.slotIdentity) { item in
        let handle = item.node.handle
        // Realised when the lazy stack builds the item, not on appear: an item that keeps its
        // identity across a new handle builds again without appearing again. Until then, a change
        // inside it needs no re-render (`NodeInvalidationTracker.invalidationTargets`).
        let _ = tracker.markLazyItemRealized(handle)
        RenderSwiftUINode(
          node: item.node,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          parentType: item.parentType,
          parentDirection: item.parentDirection,
          parent: item.parent,
          siblingIndex: item.rendersSiblingIndex ? item.siblingIndex : nil,
          renderEnv: context.renderEnv?.withSubtreeRedraw(
            generation: tracker.lazyItemRedrawGeneration(for: handle))
        )
        // Its appearance prefetches the images of the items after it (`LazyPrefetch`).
        .onAppear {
          LazyPrefetch.shared.itemAppeared(
            scope: scope, index: item.index, vp: vp, handles: handles, overscanRows: overscanRows)
        }
        // Unconditional, so an instance that becomes its repeater's first keeps its identity.
        .modifier(
          NodePaddingModifier(
            insets: EdgeInsets(top: item.topAdjustment, leading: 0, bottom: 0, trailing: 0))
        )
        .id(item.id)
        // At or past it: a jump (`scrollTo`, a fling) can realise later items without it.
        .scrollEndOnAppear(
          armed: endIndex != nil, fires: endIndex.map { item.index >= $0 } ?? false,
          trigger: triggerScrollEnd
        )
        .onAppearIf(watchWindow) {
          itemAppeared(index: item.index, windowTails: windowTails, handles: handles)
        }
      }
    }
    // A centered column wrapper: its items are capped and centered inside its padding.
    .modifier(LazyItemCapModifier(maxWidth: plan.itemMaxWidth))
    // The wrapper's `NodePaddingModifier`; the anchors mark the top of the padded box, where the
    // wrapper's own `.id` put `scrollTo(wrapper)` before. They sit outside the lazy stack, so
    // they exist however far the list has scrolled.
    .padding(plan.padding)
    .background(alignment: .top) {
      Color.clear.frame(width: 0, height: 0).id("__aether_scroll_top_sentinel__")
      ForEach(plan.anchorIds, id: \.self) { anchorId in
        Color.clear.frame(height: 0).id(anchorId)
      }
    }
    // The wrapper's `TypedFrameSizeModifier` (fill width, centred). A wrapper that did not fill
    // sat at the leading edge of the scroll view's `LazyVStack`.
    .frame(maxWidth: .infinity, alignment: plan.fillsWidth ? .center : .leading)
  }

  /// For every spliced repeater whose window leaves items unmounted, the repeater and the plan
  /// index of its last item (Android's `LoadWindowedRepeaters`).
  private func windowedRepeaterTails(_ plan: LazyScrollPlan) -> [(repeater: UpbNode, last: Int)] {
    let vp = context.vp
    let viewportState = context.viewportState
    guard repeaterWindowingActive(vp: vp, viewportState: viewportState) else { return [] }
    let precomputed = PerfFlags.precomputedTreeAndAbi
    var tails: [(repeater: UpbNode, last: Int)] = []
    var seen: [Int64: Int] = [:]
    for i in 0..<plan.size where !plan.placeholders[i] {
      let nodeHandle = plan.itemHandles[i]
      let containerHandle = plan.containerHandles[i]
      guard nodeHandle != containerHandle else { continue }
      if let slot = seen[containerHandle] {
        tails[slot].last = i
      } else {
        let container = UpbNode(handle: containerHandle)
        let containerType =
          precomputed
          ? renderFlagsNodeType(container.renderFlags(vp: vp))
          : ClientNodeType.fromProtoType(container.type(vp: vp))
        guard containerType == .each else { continue }
        seen[containerHandle] = tails.count
        tails.append((container, i))
      }
    }
    return tails.filter {
      repeaterPending($0.repeater.handle, vp: vp, viewportState: viewportState) > 0
    }
  }

  /// An item appeared: mounts the next chunk of every windowed repeater whose last item is
  /// within the lookahead of it (`LazyPrefetch.repeaterLookahead`: half a chunk, more for heavy
  /// items), then re-plans with the new instances.
  private func itemAppeared(
    index: Int, windowTails: [(repeater: UpbNode, last: Int)], handles: [Int64]
  ) {
    let lookahead = overscanLookahead(
      LazyPrefetch.shared.repeaterLookahead(scope: lazyScopeId, vp: context.vp, handles: handles),
      overscanRows: overscanRows)
    for tail in windowTails where index + lookahead >= tail.last {
      let repeater = tail.repeater
      let context = self.context
      let tracker = self.tracker
      Task {
        if await materializeWindowedRepeater(
          repeater, more: repeaterChunk, context: context, tracker: tracker)
        {
          generation &+= 1
        }
      }
    }
  }

  /// `view`, re-planned whenever the engine patches one of `ids`.
  private func watching<V: View>(_ ids: [String], _ view: V) -> some View {
    view.modifier(InvalidationWatchModifier(ids: ids, generation: $generation))
  }
}

/// Subscribes to `NodeInvalidationTracker` for `ids` on behalf of a view that renders those nodes
/// without their own `RenderSwiftUINode`, and bumps `generation` when one fires.
///
/// Also counts itself as a live instance of each id (`mount` / `release`), as `RenderSwiftUINode`
/// does, so the tracker keeps the channel while this view listens and reports the id unmounted
/// once it stops. The bookkeeping is per modifier instance: SwiftUI may appear a replacement
/// before it disappears the view it replaces, and per-id counts add up either way.
private struct InvalidationWatchModifier: ViewModifier {
  @Environment(\.nodeInvalidation) private var tracker
  /// The ids this instance has mounted, so each is released exactly once.
  @State private var mountedIds: [String] = []
  let ids: [String]
  @Binding var generation: Int

  func body(content: Content) -> some View {
    content
      .onReceive(Publishers.MergeMany(ids.map { tracker.publisher(for: $0) })) { _ in
        generation &+= 1
      }
      .onAppear { updateMountedIds(ids) }
      .onValueChange(of: ids) { updateMountedIds($0) }
      .onDisappear { updateMountedIds([]) }
  }

  private func updateMountedIds(_ ids: [String]) {
    let previous = Set(mountedIds)
    let next = Set(ids)
    for id in next.subtracting(previous) { tracker.mount(nodeId: id) }
    for id in previous.subtracting(next) { tracker.release(nodeId: id) }
    mountedIds = ids
  }
}

/// A scroll item's end-reached hook: `onAppear` runs `trigger` when this item `fires`. Unarmed (the
/// scroll view has no `scroll_on_end_reached`), no `onAppear` is attached at all, so a plain feed
/// registers no appearance callback per realised item. `armed` is the same for every item of a
/// scroll view, so an item never switches branches (and so never loses its state) while scrolling.
extension View {
  @ViewBuilder
  nonisolated func scrollEndOnAppear(
    armed: Bool, fires: Bool, trigger: @escaping () -> Void
  ) -> some View {
    if armed {
      self.onAppear {
        if fires { trigger() }
      }
    } else {
      self
    }
  }
}

// MARK: - Weighted prefetch
//
// `PerfFlags.weightedPrefetch`, the iOS side of Android's WS3 (`WeightedCacheWindow`): a
// lazy list of heavy items works further ahead of the viewport, off the frame that scrolls an
// item in. `LazyVStack` has no prefetch window to size, so iOS spends the weight on the two
// lookaheads it controls: how early a windowed repeater mounts its next chunk, and how many items
// past the one that just appeared get their images fetched (`ImageCache.prefetch`). Android's
// behind fraction has no iOS counterpart: `LazyVStack` keeps realised items on its own.

/// Items at or below this mean node count prefetch the minimum (`prefetchMinAhead`).
let prefetchLightItemNodes: Double = 8
/// Items at or above this mean node count prefetch the maximum (`prefetchMaxAhead`).
let prefetchHeavyItemNodes: Double = 40
let prefetchMinAhead: Double = 0.5
let prefetchMaxAhead: Double = 0.75
/// How many items a list's lookahead covers at a fraction of 1: about a phone screen of feed
/// rows, so the image prefetch covers the next half to three quarters of a screen.
let prefetchItemsPerScreen: Double = 8
/// Most items sampled for a list's mean weight.
private let prefetchWeightSampleLimit = 64
/// Most nodes of one item searched for images.
private let prefetchImageScanLimit = 96

/// How far ahead a lazy list works for items averaging `meanItemNodes` nodes: linear from
/// `prefetchMinAhead` (light items) to `prefetchMaxAhead` (heavy items). Android's
/// `weightedPrefetchAheadFraction` (`LazyScroll.kt`), same constants.
func weightedPrefetchAheadFraction(_ meanItemNodes: Double) -> Double {
  let span = prefetchHeavyItemNodes - prefetchLightItemNodes
  let t = min(max((meanItemNodes - prefetchLightItemNodes) / span, 0), 1)
  return prefetchMinAhead + t * (prefetchMaxAhead - prefetchMinAhead)
}

/// `lookahead` items, widened to `scroll_overscan_count` `overscanRows`: a windowed repeater mounts
/// its next chunk once an item within that many rows of its last mounted one appears.
func overscanLookahead(_ lookahead: Int, overscanRows: Int) -> Int {
  max(lookahead, overscanRows)
}

/// The items whose images an item appearing at `index` of `itemCount` prefetches: the `ahead`
/// items after it, widened by `scroll_overscan_count` to `overscanRows` rows on each side. iOS's
/// `LazyVStack` has no realisation window to widen, so overscan rows are prepared this way (their
/// images fetched, their repeater chunks mounted, `overscanLookahead`) where Android composes them
/// (`overscanWindowPx`, LazyScroll.kt). The item itself is excluded; empty when nothing qualifies.
func lazyPrefetchIndices(index: Int, ahead: Int, overscanRows: Int, itemCount: Int) -> [Int] {
  guard index >= 0, index < itemCount else { return [] }
  let overscan = max(0, overscanRows)
  let lower = max(0, index - overscan)
  let upper = min(itemCount, index + 1 + max(ahead, overscan))
  return (lower..<upper).filter { $0 != index }
}

/// The mean subtree node count of `handles` (`c_upb_tree_item_topologies`), sampled evenly over
/// at most `prefetchWeightSampleLimit` items; 0 for none.
func lazyItemsMeanWeight(vp: Int64, handles: [Int64]) -> Double {
  guard vp != 0, !handles.isEmpty else { return 0 }
  let sample: [Int64]
  if handles.count <= prefetchWeightSampleLimit {
    sample = handles
  } else {
    let stride = Double(handles.count) / Double(prefetchWeightSampleLimit)
    sample = (0..<prefetchWeightSampleLimit).map { handles[Int(Double($0) * stride)] }
  }
  var counts = [UInt32](repeating: 0, count: sample.count)
  let written = sample.withUnsafeBufferPointer { input in
    counts.withUnsafeMutableBufferPointer { out in
      c_upb_tree_item_topologies(vp, input.baseAddress, input.count, nil, out.baseAddress)
    }
  }
  guard written == sample.count else { return 0 }
  return Double(counts.reduce(0) { $0 + Int($1) }) / Double(sample.count)
}

/// `weightedPrefetch` state of every lazy list, keyed by the list's invalidation scope
/// (`LazyScrollContent`'s, or a `RepeaterView`'s): its ahead fraction, recomputed when its item
/// list changes shape, and the image URLs found in each item. Main actor only. State is kept per
/// viewport, so two canvases never evict each other's: a viewport's fractions are dropped when
/// its tree generation changes, and its image URLs also when its tree revision changes (an
/// in-place update may rebind an image's `url` without touching the item's handle).
@MainActor
final class LazyPrefetch {
  static let shared = LazyPrefetch()

  private struct Shape: Equatable {
    let count: Int
    let first: Int64
    let last: Int64
  }

  private struct ViewportCaches {
    var generation: Int32
    var revision: Int64
    var fractions: [String: (shape: Shape, ahead: Double)] = [:]
    var imageUrlsByHandle: [Int64: [String]] = [:]
  }

  private var caches: [Int64: ViewportCaches] = [:]
  /// The viewport each scope was last seen in, so `forget(scope:)` finds its fraction.
  private var scopeViewports: [String: Int64] = [:]

  /// `vp`'s caches, reset as its tree generation and revision require.
  private func refreshedCaches(vp: Int64) -> ViewportCaches {
    let generation = c_upb_tree_generation(vp)
    let revision = c_upb_tree_revision(vp)
    guard var entry = caches[vp], entry.generation == generation else {
      if caches.count >= 16 { caches.removeAll(keepingCapacity: true) }
      return ViewportCaches(generation: generation, revision: revision)
    }
    if entry.revision != revision || entry.imageUrlsByHandle.count > 2048 {
      entry.revision = revision
      entry.imageUrlsByHandle.removeAll(keepingCapacity: true)
    }
    if entry.fractions.count > 256 { entry.fractions.removeAll(keepingCapacity: true) }
    return entry
  }

  /// The ahead fraction of the list `scope` with items `handles`.
  func aheadFraction(scope: String, vp: Int64, handles: [Int64]) -> Double {
    guard vp != 0, let first = handles.first, let last = handles.last else {
      return prefetchMinAhead
    }
    var entry = refreshedCaches(vp: vp)
    let shape = Shape(count: handles.count, first: first, last: last)
    if let cached = entry.fractions[scope], cached.shape == shape {
      caches[vp] = entry
      return cached.ahead
    }
    let ahead = weightedPrefetchAheadFraction(lazyItemsMeanWeight(vp: vp, handles: handles))
    entry.fractions[scope] = (shape, ahead)
    caches[vp] = entry
    if scopeViewports.count > 512 { scopeViewports.removeAll(keepingCapacity: true) }
    scopeViewports[scope] = vp
    return ahead
  }

  /// How many items before a windowed repeater's last mounted one its next chunk is mounted:
  /// half a chunk for light items (the unweighted lookahead), up to three quarters for heavy ones.
  func repeaterLookahead(scope: String, vp: Int64, handles: [Int64]) -> Int {
    guard PerfFlags.weightedPrefetch else { return repeaterChunk / 2 }
    let ahead = aheadFraction(scope: scope, vp: vp, handles: handles)
    return max(repeaterChunk / 2, Int((Double(repeaterChunk) * ahead).rounded(.up)))
  }

  /// The item at `index` of the list `scope` appeared: fetches the images of the next
  /// `prefetchItemsPerScreen x aheadFraction` items into `ImageCache`, so they paint from memory
  /// when they scroll in, widened to `overscanRows` rows on each side (`scroll_overscan_count`,
  /// `lazyPrefetchIndices`). Nothing when the flag is off and there is no overscan, or a host
  /// renders images itself.
  func itemAppeared(
    scope: String, index: Int, vp: Int64, handles: [Int64], overscanRows: Int = 0
  ) {
    guard PerfFlags.weightedPrefetch || overscanRows > 0, vp != 0,
      PlatformAdapters.shared.imageLoader == nil
    else { return }
    let ahead: Int
    if PerfFlags.weightedPrefetch {
      let fraction = aheadFraction(scope: scope, vp: vp, handles: handles)
      ahead = max(1, Int((prefetchItemsPerScreen * fraction).rounded(.up)))
    } else {
      ahead = 0
    }
    var urls: [String] = []
    for i in lazyPrefetchIndices(
      index: index, ahead: ahead, overscanRows: overscanRows, itemCount: handles.count)
    {
      urls.append(contentsOf: imageUrls(of: handles[i], vp: vp))
    }
    if !urls.isEmpty { ImageCache.prefetch(urls: urls) }
  }

  /// The resolved image URLs in the subtree of `handle` (at most `prefetchImageScanLimit` nodes),
  /// as the image builder picks them (`resolveDensityVariant`).
  func imageUrls(of handle: Int64, vp: Int64) -> [String] {
    var entry = refreshedCaches(vp: vp)
    if let cached = entry.imageUrlsByHandle[handle] {
      caches[vp] = entry
      return cached
    }
    var urls: [String] = []
    var stack = [UpbNode(handle: handle)]
    var visited = 0
    let scale = PlatformShim.displayScale
    while let node = stack.popLast(), visited < prefetchImageScanLimit {
      visited += 1
      guard node.isValid else { continue }
      let type =
        PerfFlags.precomputedTreeAndAbi
        ? renderFlagsNodeType(node.renderFlags(vp: vp))
        : ClientNodeType.fromProtoType(node.type(vp: vp))
      if type == .image {
        let url = resolveDensityVariant(
          rawUrl: node.urlStr(vp: vp) ?? "", srcset: node.imageSrcsetStr(vp: vp), scale: scale)
        if !url.isEmpty { urls.append(url) }
        continue
      }
      stack.append(contentsOf: node.children(vp: vp).reversed())
    }
    entry.imageUrlsByHandle[handle] = urls
    caches[vp] = entry
    return urls
  }

  /// Forgets the list `scope` (it disappeared).
  func forget(scope: String) {
    guard let vp = scopeViewports.removeValue(forKey: scope) else { return }
    caches[vp]?.fractions.removeValue(forKey: scope)
  }
}

// MARK: - Windowed repeaters
//
// With a repeater window (`PerfFlags.repeaterWindow`, handed to the core by
// `AetherHostState.syncRepeaterWindow()`), an `EACH` that is a child of a vertical `SCROLL_VIEW`,
// or of the `STACK` that is its only child, mounts only its first items in the core; a 1,000-row
// feed then inflates a screenful of subtrees, not 1,000. Every path that renders such a repeater
// must make all of it reachable:
// - the lazy ones mount more, `repeaterChunk` at a time, as rows near the end of what is mounted
//   appear: `RepeaterView`'s `LazyVStack` branch (`SCROLL_VIEW > EACH`) and `LazyScrollContent`'s
//   unwrapped items (`SCROLL_VIEW > STACK > EACH`);
// - every other one mounts the rest at once (`RepeaterView`'s other branches, which covers a kept
//   wrapper, `captureLayoutBounds`, and an `EACH` an unwrapped scroll view leaves as one item).
// `scroll_on_end_reached` waits until every windowed repeater of the scroll view is mounted
// (`ScrollEndGate`), so a feed does not load its next page at row 48 of the first.
//
// A scroll to a row the window has not mounted yet (`ScrollProxyRegistry.scrollTo`, `#anchor`,
// `SCROLL_INTO_VIEW`) mounts up to that row plus a chunk first (`ScrollTargetResolver`); row ids
// are deterministic, so the core finds the row without mounting the rest of the list.
//
// Known limitation, shared with Android:
// - The core windows only the two shapes above (a repeater deeper in the scroll's content, or
//   behind a wrapper that is not the scroll's only child, mounts every item), so the renderer
//   needs nothing for other shapes.

/// The fewest items a windowed repeater mounts at a time.
private let minRepeaterChunk = 16

/// How many more items a lazy path mounts at a time; it does so once a row within half of this
/// of the last mounted one appears.
var repeaterChunk: Int { max(PerfFlags.repeaterWindow, minRepeaterChunk) }

/// Whether a lazy path should watch its rows for the end of a repeater window: a window is
/// configured and `vp` is the live viewport tree (an outgoing screen's snapshot is not the tree
/// the core windows). Stable for as long as the flags are, so a row's modifiers never switch
/// branches, and lose their state, as items mount.
func repeaterWindowingActive(vp: Int64, viewportState: AetherHostState) -> Bool {
  return AetherHostState.effectiveRepeaterWindow > 0 && vp != 0
    && vp == viewportState.getRawPointerOrZero()
}

/// Items of the repeater at `handle` its window leaves unmounted; 0 when `vp` is not the live
/// viewport tree.
func repeaterPending(_ handle: Int64, vp: Int64, viewportState: AetherHostState) -> Int {
  guard vp != 0, vp == viewportState.getRawPointerOrZero() else { return 0 }
  return viewportState.repeaterPending(handle)
}

private func windowNodeType(_ node: UpbNode, vp: Int64) -> ClientNodeType {
  return PerfFlags.precomputedTreeAndAbi
    ? renderFlagsNodeType(node.renderFlags(vp: vp), node: node, vp: vp)
    : ClientNodeType.fromProtoType(node.type(vp: vp))
}

/// Whether a repeater the core may window under `scroll` -- one of its children, or of its sole
/// `STACK` child, as Android's `pendingRepeaters` scans -- still has items to mount.
func scrollHasPendingRepeaters(_ scroll: UpbNode, vp: Int64, viewportState: AetherHostState)
  -> Bool
{
  guard vp != 0, vp == viewportState.getRawPointerOrZero() else { return false }
  func scan(_ container: UpbNode) -> Bool {
    let count = container.childCount(vp: vp)
    for index in 0..<count {
      let child = container.child(vp: vp, index: index)
      if windowNodeType(child, vp: vp) == .each && viewportState.repeaterPending(child.handle) > 0 {
        return true
      }
    }
    return false
  }
  if scan(scroll) { return true }
  if scroll.childCount(vp: vp) == 1 {
    let only = scroll.child(vp: vp, index: 0)
    if windowNodeType(only, vp: vp) == .stack { return scan(only) }
  }
  return false
}

/// Returns the handles of repeaters the core may window under `scroll` (its direct children or
/// those of its sole `STACK` child) that still have unmounted items.
func scrollPendingRepeaters(_ scroll: UpbNode, vp: Int64, viewportState: AetherHostState)
  -> [Int64]
{
  guard vp != 0, vp == viewportState.getRawPointerOrZero() else { return [] }
  var pending: [Int64] = []
  func scan(_ container: UpbNode) {
    let count = container.childCount(vp: vp)
    for index in 0..<count {
      let child = container.child(vp: vp, index: index)
      if windowNodeType(child, vp: vp) == .each && viewportState.repeaterPending(child.handle) > 0 {
        pending.append(child.handle)
      }
    }
  }
  scan(scroll)
  if scroll.childCount(vp: vp) == 1 {
    let only = scroll.child(vp: vp, index: 0)
    if windowNodeType(only, vp: vp) == .stack { scan(only) }
  }
  return pending
}

/// The scroll view whose content the core windows `repeater` under: its parent, or its
/// grandparent when the parent is that scroll view's only child and a `STACK`.
private func windowingScroll(of repeater: UpbNode, vp: Int64) -> UpbNode? {
  let parent = repeater.parent(vp: vp)
  guard parent.isValid else { return nil }
  switch windowNodeType(parent, vp: vp) {
  case .scrollView:
    return parent
  case .stack:
    let grandparent = parent.parent(vp: vp)
    guard grandparent.isValid, windowNodeType(grandparent, vp: vp) == .scrollView,
      grandparent.childCount(vp: vp) == 1
    else { return nil }
    return grandparent
  default:
    return nil
  }
}

/// Holds back a scroll view's `scroll_on_end_reached` while one of its windowed repeaters still
/// has items to mount, and runs it once they are.
///
/// The check runs when the end item appears, not when the scroll view's body is evaluated: a
/// repeater mounting more re-renders the repeater, not the scroll view. An end item that appears
/// while items are pending is remembered, and runs when the repeater finishes mounting on a path
/// where no later row appears to run it: a repeater mounted all at once, or a whole repeater that
/// is the scroll view's end item (`RepeaterView` reports its last row). On an unwrapped scroll
/// view the new last item runs it as usual.
final class ScrollEndGate: @unchecked Sendable {
  static let shared = ScrollEndGate()

  private struct Key: Hashable {
    let vp: Int64
    let scroll: Int64
  }

  private let lock = NSLock()
  private var heldBack: [Key: () -> Void] = [:]

  /// Runs `fire` now, unless a windowed repeater of `scroll` is pending; then keeps it for
  /// `repeaterFinished(_:vp:viewportState:)`.
  func reachedEnd(
    scroll: UpbNode, vp: Int64, viewportState: AetherHostState, fire: @escaping () -> Void
  ) {
    let key = Key(vp: vp, scroll: scroll.handle)
    if scrollHasPendingRepeaters(scroll, vp: vp, viewportState: viewportState) {
      lock.lock()
      heldBack[key] = fire
      lock.unlock()
      return
    }
    lock.lock()
    heldBack.removeValue(forKey: key)
    lock.unlock()
    fire()
  }

  /// Runs the end action `repeater`'s scroll view held back, if any, now that none of its
  /// windowed repeaters is pending.
  func repeaterFinished(_ repeater: UpbNode, vp: Int64, viewportState: AetherHostState) {
    guard let scroll = windowingScroll(of: repeater, vp: vp) else { return }
    let key = Key(vp: vp, scroll: scroll.handle)
    lock.lock()
    let fire = heldBack[key]
    lock.unlock()
    guard let fire, !scrollHasPendingRepeaters(scroll, vp: vp, viewportState: viewportState)
    else { return }
    lock.lock()
    heldBack.removeValue(forKey: key)
    lock.unlock()
    fire()
  }

  /// Forgets `scroll`'s held-back end action, when its view goes away.
  func clear(scroll: UpbNode, vp: Int64) {
    lock.lock()
    heldBack.removeValue(forKey: Key(vp: vp, scroll: scroll.handle))
    lock.unlock()
  }
}

private struct RepeaterMaterializeKey: Hashable {
  let vp: Int64
  let handle: Int64
}

/// Repeaters with a `materializeWindowedRepeater` in flight: several rows near the end appear in
/// one frame, and each asks.
@MainActor private var repeatersMaterializing = Set<RepeaterMaterializeKey>()

/// Mounts `more` further items of the windowed repeater at `repeater` (every remaining one when
/// `more` is negative) off the main actor, then re-renders the nodes that changed. Returns
/// whether anything was mounted; false as well when a call for the repeater is in flight, when
/// nothing is pending, or when the tree generation moved on meanwhile.
///
/// The changed nodes that have a mounted view are invalidated through `NodeInvalidationTracker`;
/// the new instances have none yet, and appear through the repeater's (or the lazy scroll's)
/// re-render, which the caller also bumps on a `true` result.
@MainActor
@discardableResult
func materializeWindowedRepeater(
  _ repeater: UpbNode, more: Int, context: SwiftUIComponentContext,
  tracker: NodeInvalidationTracker
) async -> Bool {
  let viewportState = context.viewportState
  let vp = context.vp
  guard vp != 0, vp == viewportState.getRawPointerOrZero() else { return false }
  let handle = repeater.handle
  let key = RepeaterMaterializeKey(vp: vp, handle: handle)
  guard repeatersMaterializing.insert(key).inserted else { return false }
  defer { repeatersMaterializing.remove(key) }
  let generation = c_upb_tree_generation(vp)
  let changed = await Task.detached(priority: .userInitiated) { () -> [Int64] in
    // A new layout replaced the tree; its repeaters are other nodes.
    guard c_upb_tree_generation(vp) == generation else { return [] }
    return viewportState.materializeRepeater(handle, more: more)
  }.value
  guard !changed.isEmpty, vp == viewportState.getRawPointerOrZero(),
    c_upb_tree_generation(vp) == generation
  else { return false }
  let ids = viewportState.nodeIds(forHandles: changed, isMounted: { tracker.isMounted($0) })
    .filter { tracker.isMounted($0) }
  if !ids.isEmpty {
    _ = tracker.invalidate(nodeIds: ids)
  }
  // A repeater mounted all at once has no later row to run a held-back end action.
  if more < 0 {
    ScrollEndGate.shared.repeaterFinished(repeater, vp: vp, viewportState: viewportState)
  }
  return true
}

// MARK: - Scrolling to a row past the window

/// How a scroll view takes part in a scroll to an id (`ScrollProxyRegistry.scrollTo`,
/// `ScrollRegistry.scrollToAnchor`): mount the windowed-repeater rows the id needs, then work
/// out what to scroll to so the lazy stack can find it.
///
/// Both run on the main actor, `reveal` for every scroll view before any scrolls: which scroll
/// view holds a row shows only once it is mounted.
struct ScrollTargetResolver {
  let scroll: UpbNode
  let vp: Int64
  let viewportState: AetherHostState
  let tracker: NodeInvalidationTracker

  /// Mounts the rows `targetId` needs (`revealScrollTarget`); whether it mounted any.
  @MainActor
  func reveal(_ targetId: String) -> Bool {
    return revealScrollTarget(targetId, vp: vp, viewportState: viewportState, tracker: tracker)
  }

  /// The ids to scroll this scroll view to in turn (`scrollTargetPath`).
  @MainActor
  func path(_ targetId: String) -> [String] {
    return scrollTargetPath(targetId, scroll: scroll, vp: vp, viewportState: viewportState)
  }

  /// Whether the node `id` names has a realised view (`scrollAlong`).
  @MainActor
  func isRendered(_ id: String) -> Bool {
    return tracker.isMounted(id)
  }
}

/// Mounts the windowed-repeater rows a scroll to `targetId` needs. When `targetId` names a row
/// past the mounted window, or a node inside one, the core mounts up to that row plus a chunk
/// (`AetherHostState.revealId`), and the mounted nodes that changed (the repeater among them)
/// re-render through `tracker`. Returns whether anything was mounted; the new rows render on a
/// later turn, which `scrollAlong` waits for.
///
/// Synchronous, unlike `materializeWindowedRepeater`: the scroll cannot start without the rows,
/// and it mounts at most up to the target.
@MainActor
func revealScrollTarget(
  _ targetId: String, vp: Int64, viewportState: AetherHostState, tracker: NodeInvalidationTracker
) -> Bool {
  guard !targetId.isEmpty, repeaterWindowingActive(vp: vp, viewportState: viewportState),
    viewportState.findNodeById(targetId) == nil
  else { return false }
  let changed = viewportState.revealId(targetId, lookahead: repeaterChunk)
  guard !changed.isEmpty else { return false }
  let nodeIds = viewportState.nodeIds(forHandles: changed, isMounted: { tracker.isMounted($0) })
  // `RepeaterView` re-reads its instances under a scope of its own (`<id>:repeater`); the node's
  // re-render alone hands it unchanged inputs, so SwiftUI may skip its body.
  let ids = nodeIds.union(nodeIds.map { "\($0):repeater" }).filter { tracker.isMounted($0) }
  if !ids.isEmpty {
    _ = tracker.invalidate(nodeIds: ids)
  }
  return true
}

/// The ids to scroll `scroll` to in turn to bring `targetId` into view. A lazy stack's
/// `ScrollViewProxy` finds an item it has not realised only by the item's own `.id()`, never a
/// node inside it, so a target inside a repeater row goes to the row first (the outermost
/// repeater instance between the target and `scroll`), then, once it is realised, to the
/// target. Just `[targetId]` when the target is such a row itself, sits under no repeater, or is
/// not under `scroll`.
@MainActor
func scrollTargetPath(
  _ targetId: String, scroll: UpbNode, vp: Int64, viewportState: AetherHostState
) -> [String] {
  guard vp != 0, vp == viewportState.getRawPointerOrZero(),
    let target = viewportState.findNodeById(targetId)
  else { return [targetId] }
  var rowId: String?
  var node = target
  while node.handle != scroll.handle {
    let parent = node.parent(vp: vp)
    guard parent.isValid else { return [targetId] }
    if windowNodeType(parent, vp: vp) == .each {
      let id = node.id(vp: vp)
      if !id.isEmpty && !isCompilerAutoId(id) { rowId = id }
    }
    node = parent
  }
  guard let rowId, rowId != targetId else { return [targetId] }
  return [rowId, targetId]
}

/// How long a multi-step scroll waits before it checks a step landed: about a frame, so the run
/// loop goes idle and SwiftUI renders the rows just mounted and lays out the lazy stack.
private let scrollStepDelay: DispatchTimeInterval = .milliseconds(16)

/// How many times a step is retried before the scroll moves on regardless: a node the tracker
/// does not follow never reports itself rendered.
private let scrollStepMaxTries = 12

private struct MainActorStep: @unchecked Sendable {
  let run: @MainActor () -> Void
}

/// Scrolls `proxy` to each of `ids` in turn (`scrollTargetPath`). A plain scroll, one id and
/// nothing mounted (`afterMount`), runs at once, as it always has, and animates if asked.
///
/// Otherwise the ids may not be in the lazy stack yet: rows just mounted render on a later turn,
/// and a node inside a row exists only once the row is realised. Each step jumps to its id, then
/// a frame later checks it rendered (`isRendered`, the invalidation tracker's view of realised
/// nodes) and jumps again until it has, up to `scrollStepMaxTries`, before the next step. Jumps,
/// not animations: an animated scroll across rows that are not laid out yet lands short.
@MainActor
func scrollAlong(
  _ ids: [String], proxy: ScrollViewProxy, anchor: UnitPoint, animated: Bool, afterMount: Bool,
  isRendered: (@MainActor (String) -> Bool)? = nil
) {
  #if canImport(UIKit)
    let shouldAnimate =
      animated && UIView.areAnimationsEnabled && !UIAccessibility.isReduceMotionEnabled
  #else
    let shouldAnimate = animated
  #endif
  if !afterMount && ids.count == 1 {
    if shouldAnimate {
      withAnimation { proxy.scrollTo(ids[0], anchor: anchor) }
    } else {
      proxy.scrollTo(ids[0], anchor: anchor)
    }
    ScrollProxyRegistry.shared.scrollFlatViewsTo(ids[0], anchor: anchor, animated: shouldAnimate)
    return
  }
  func later(_ body: @escaping @MainActor () -> Void) {
    let next = MainActorStep(run: body)
    DispatchQueue.main.asyncAfter(deadline: .now() + scrollStepDelay) {
      MainActor.assumeIsolated { next.run() }
    }
  }
  func step(_ index: Int, tries: Int) {
    guard index < ids.count else { return }
    let id = ids[index]
    proxy.scrollTo(id, anchor: anchor)
    ScrollProxyRegistry.shared.scrollFlatViewsTo(id, anchor: anchor, animated: false)
    later {
      if isRendered?(id) == true || tries + 1 >= scrollStepMaxTries {
        // Once more where it settled, so a row realised by the last jump is aligned.
        proxy.scrollTo(id, anchor: anchor)
        ScrollProxyRegistry.shared.scrollFlatViewsTo(id, anchor: anchor, animated: false)
        step(index + 1, tries: 0)
      } else {
        step(index, tries: tries + 1)
      }
    }
  }
  if afterMount {
    later { step(0, tries: 0) }
  } else {
    step(0, tries: 0)
  }
}
