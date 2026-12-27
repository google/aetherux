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
import Foundation
import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Subtree flat-canvas classification codes (`core/src/flat_scene.rs`).
internal let FLAT_MODE_PURE: Int32 = 0
internal let FLAT_MODE_HYBRID: Int32 = 1
internal let FLAT_MODE_COMPOSE: Int32 = 2
internal let FLAT_REASON_NODE_TYPE_SCROLL: Int32 = 1 << 1

/// Lists at or above this item count always use the flat canvas host when eligible (`LazyScroll.kt`).
internal let FLAT_ALWAYS_ELIGIBLE_ITEMS: Int = 32

/// Returns `true` when `plan` qualifies for flat-canvas rendering (`FlatScrollView` instead of
/// SwiftUI `ScrollView` + `LazyVStack`).
///
/// Mirrors `flatCanvasQualifies` and `LazyScrollPlan.isFlatCanvasEligible` in `FlatCanvasHost.kt`
/// / `LazyScroll.kt`:
/// - Requires `PerfFlags.flatCanvasLists` and `PerfFlags.fastText` to be enabled, and
///   `!PerfFlags.captureLayoutBounds`.
/// - Declines when any built-in primitive builder (`box`, `stack`, `each`, `text`, `Button`,
///   `scrollview`) has a host override in `ComponentRegistry`.
/// - Short static non-virtualized pages with 2+ statically classified `FLAT_MODE_COMPOSE` items
///   stay on SwiftUI `LazyVStack` so cold mount does not instantiate a separate
///   `UIHostingController` root per `FLAT_MODE_COMPOSE` section.
/// - Requires at least one item in `plan.items` to be flat-eligible (`FLAT_PURE` or `FLAT_HYBRID`).
internal func flatCanvasQualifies(
  plan: LazyScrollPlan?,
  vp: Int64,
  isVirtualized: Bool = false,
  hasPendingRepeaters: Bool = false
) -> Bool {
  #if !canImport(UIKit)
    return false
  #else
    guard PerfFlags.flatCanvasLists, PerfFlags.fastText else { return false }
    guard !PerfFlags.captureLayoutBounds else { return false }
    guard let plan, vp != 0, plan.size > 0 else { return false }
    guard !ComponentRegistry.shared.hasAnyBuiltInOverride() else { return false }
    var hasRealItems = false
    for i in 0..<plan.size where !plan.placeholders[i] && plan.itemHandles[i] > 0 {
      hasRealItems = true
      let node = UpbNode(handle: plan.itemHandles[i])
      if (node.renderFlags(vp: vp) & RENDER_FLAG_HAS_ANIMATION) != 0
        && node.hasRootBoundsMoveTrack(vp: vp)
      {
        return false
      }
    }
    guard hasRealItems else { return false }
    if isVirtualized || hasPendingRepeaters || plan.size >= FLAT_ALWAYS_ELIGIBLE_ITEMS {
      return true
    }
    var composeItems = 0
    for i in 0..<plan.size where !plan.placeholders[i] && plan.itemHandles[i] > 0 {
      if c_upb_tree_subtree_flat_mode(vp, plan.itemHandles[i]) == FLAT_MODE_COMPOSE {
        composeItems += 1
        if composeItems >= 2 {
          return false
        }
      }
    }
    return true
  #endif
}

/// Diagnostic counters for flat canvas item scene builds and fallbacks (`FlatCanvasHost.kt`).
internal final class FlatCanvasCounters {
  var sceneBuilds: Int = 0
  var memoHits: Int = 0
  var flatBinds: Int = 0
  var composeBinds: Int = 0
  var dataUpdateRebinds: Int = 0
  var downgradedSkips: Int = 0
  var staticComposeSkips: Int = 0
  var noWidth: Int = 0
  var noHybridContent: Int = 0
  var fallbackReasonCounts: [Int32: Int] = [:]

  func recordFallback(_ reasons: Int32) {
    guard reasons != 0 else { return }
    var bit: Int32 = 1
    while bit != 0 {
      if (reasons & bit) != 0 {
        fallbackReasonCounts[bit, default: 0] += 1
      }
      bit &<<= 1
    }
  }

  func reset() {
    sceneBuilds = 0
    memoHits = 0
    flatBinds = 0
    composeBinds = 0
    dataUpdateRebinds = 0
    downgradedSkips = 0
    staticComposeSkips = 0
    noWidth = 0
    noHybridContent = 0
    fallbackReasonCounts.removeAll()
  }
}

/// Counts of fine-grained list diff updates dispatched by `dispatchFlatItemDiff`.
internal final class FlatListUpdateCounts {
  var inserted: Int = 0
  var removed: Int = 0
  var moved: Int = 0
  var changed: Int = 0
  var unchangedSubmits: Int = 0

  func reset() {
    inserted = 0
    removed = 0
    moved = 0
    changed = 0
    unchangedSubmits = 0
  }
}

/// Snapshot of a `LazyScrollPlan`'s item keys, handles, parents, top adjustments, and placeholder
/// flags for fine-grained diffing (`dispatchFlatItemDiff`).
internal struct FlatItems {
  let vp: Int64
  let _keys: [String]?
  let handles: [Int64]
  let containers: [Int64]
  let gaps: [Float]
  let placeholders: [Bool]

  var keys: [String] {
    if let _keys { return _keys }
    return handles.map(String.init)
  }

  var size: Int { handles.count }

  init(
    vp: Int64,
    keys: [String],
    handles: [Int64],
    containers: [Int64],
    gaps: [Float],
    placeholders: [Bool]
  ) {
    self.vp = vp
    self._keys = keys
    self.handles = handles
    self.containers = containers
    self.gaps = gaps
    self.placeholders = placeholders
  }

  private init(
    vp: Int64,
    handles: [Int64],
    containers: [Int64],
    gaps: [Float],
    placeholders: [Bool]
  ) {
    self.vp = vp
    self._keys = nil
    self.handles = handles
    self.containers = containers
    self.gaps = gaps
    self.placeholders = placeholders
  }

  func sameContent(_ i: Int, other: FlatItems, _ j: Int) -> Bool {
    handles[i] == other.handles[j]
      && containers[i] == other.containers[j]
      && gaps[i] == other.gaps[j]
      && placeholders[i] == other.placeholders[j]
  }

  static let empty = FlatItems(
    vp: 0,
    handles: [],
    containers: [],
    gaps: [],
    placeholders: []
  )

  static func of(plan: LazyScrollPlan, vp: Int64) -> FlatItems {
    let count = plan.size
    var gaps = [Float]()
    gaps.reserveCapacity(count)
    for adj in plan.topAdjustments {
      gaps.append(Float(adj))
    }
    return FlatItems(
      vp: vp,
      handles: plan.itemHandles,
      containers: plan.containerHandles,
      gaps: gaps,
      placeholders: plan.placeholders
    )
  }
}

/// Receives fine-grained item-level diff notifications from `dispatchFlatItemDiff`.
internal protocol FlatItemUpdates: AnyObject {
  func inserted(position: Int, count: Int)
  func removed(position: Int, count: Int)
  func moved(from: Int, to: Int)
  func changed(position: Int, count: Int)
  func unchanged()
}

/// Computes fine-grained item insertions, removals, moves, and changes between `old` and `new`.
internal func dispatchFlatItemDiff(old: FlatItems, new: FlatItems, out: FlatItemUpdates) {
  if old.size == 0 {
    if new.size > 0 {
      out.inserted(position: 0, count: new.size)
    } else {
      out.unchanged()
    }
    return
  }
  if new.size == 0 {
    out.removed(position: 0, count: old.size)
    return
  }

  // Fast handle-based diff when both snapshots come from `FlatItems.of(plan:vp:)` on the same
  // viewport (`_keys == nil`). Avoids String key materialization and O(N*D) Myers diffing.
  if old._keys == nil && new._keys == nil && old.vp == new.vp {
    let oldCount = old.size
    let newCount = new.size
    var prefix = 0
    let minCount = min(oldCount, newCount)
    while prefix < minCount && old.sameContent(prefix, other: new, prefix) {
      prefix += 1
    }
    if prefix == oldCount && prefix == newCount {
      out.unchanged()
      return
    }
    var suffix = 0
    while suffix < (minCount - prefix)
      && old.sameContent(oldCount - 1 - suffix, other: new, newCount - 1 - suffix)
    {
      suffix += 1
    }
    let oldMidEnd = oldCount - suffix
    let newMidEnd = newCount - suffix
    if prefix == oldMidEnd && newMidEnd > prefix {
      // Single contiguous insertion (e.g. `appendRows` or insert in middle).
      out.inserted(position: prefix, count: newMidEnd - prefix)
      return
    }
    if prefix == newMidEnd && oldMidEnd > prefix {
      // Single contiguous removal (e.g. `removeRow`).
      out.removed(position: prefix, count: oldMidEnd - prefix)
      return
    }
    if oldCount == newCount {
      var diffIndices: [Int] = []
      for i in prefix..<oldMidEnd where !old.sameContent(i, other: new, i) {
        diffIndices.append(i)
        if diffIndices.count > 2 { break }
      }
      if diffIndices.count == 2 {
        let a = diffIndices[0]
        let b = diffIndices[1]
        if old.handles[a] == new.handles[b] && old.handles[b] == new.handles[a] {
          out.moved(from: a, to: b)
          out.moved(from: b, to: a)
          return
        }
      }
      // Check if handles at prefix..<oldMidEnd are completely replaced (e.g. `replaceAll`).
      if old.handles[prefix] != new.handles[prefix]
        && old.handles[oldMidEnd - 1] != new.handles[newMidEnd - 1]
      {
        out.removed(position: prefix, count: oldMidEnd - prefix)
        out.inserted(position: prefix, count: newMidEnd - prefix)
        return
      }
    }
  }

  let oldKeys = old.keys
  let newKeys = new.keys
  if old.size == new.size {
    var same = true
    for i in 0..<old.size {
      if oldKeys[i] != newKeys[i] || !old.sameContent(i, other: new, i) {
        same = false
        break
      }
    }
    if same {
      if old.vp != new.vp {
        out.changed(position: 0, count: new.size)
      } else {
        out.unchanged()
      }
      return
    }
    // Same-length list with localized edits or single-item replacements: emit per-run changes if
    // keys match positionally.
    if oldKeys == newKeys {
      var i = 0
      var reported = 0
      while i < old.size {
        if !old.sameContent(i, other: new, i) {
          let start = i
          i += 1
          while i < old.size && !old.sameContent(i, other: new, i) {
            i += 1
          }
          out.changed(position: start, count: i - start)
          reported += 1
        } else {
          i += 1
        }
      }
      if reported == 0 && old.vp != new.vp {
        out.changed(position: 0, count: new.size)
      }
      return
    }
  }

  let diff = newKeys.difference(from: oldKeys).inferringMoves()
  var reported = 0
  for change in diff {
    switch change {
    case .remove(let offset, _, let associatedWith):
      if associatedWith == nil {
        out.removed(position: offset, count: 1)
        reported += 1
      }
    case .insert(let offset, _, let associatedWith):
      if let from = associatedWith {
        out.moved(from: from, to: offset)
        reported += 1
      } else {
        out.inserted(position: offset, count: 1)
        reported += 1
      }
    }
  }
  // Check matched keys for content changes.
  var oldIndexByKey: [String: Int] = [:]
  oldIndexByKey.reserveCapacity(old.size)
  for i in 0..<old.size where oldIndexByKey[oldKeys[i]] == nil {
    oldIndexByKey[oldKeys[i]] = i
  }
  for newIdx in 0..<new.size {
    if let oldIdx = oldIndexByKey[newKeys[newIdx]],
      !old.sameContent(oldIdx, other: new, newIdx)
    {
      out.changed(position: newIdx, count: 1)
      reported += 1
    }
  }
  if reported == 0 && old.vp != new.vp {
    out.changed(position: 0, count: new.size)
  }
}

/// Scroll position and diagnostic state for a `FlatScrollView` (`FlatCanvasHost.kt` `FlatListState`).
@MainActor
internal final class FlatListState {
  var firstVisibleItemIndex: Int = 0
  var firstVisibleItemScrollOffset: Int = 0
  var lastVisibleItemIndex: Int = -1
  var totalItemsCount: Int = 0
  var layoutViewportHeight: Int = 0
  var canScrollForward: Bool = false
  var canScrollBackward: Bool = false

  /// Mode distribution (`[FLAT_MODE_PURE, FLAT_MODE_HYBRID, FLAT_MODE_COMPOSE, unknown]`).
  var modeCounts: [Int] = [0, 0, 0, 0]
  let flat = FlatCanvasCounters()
  let updates = FlatListUpdateCounts()

  #if canImport(UIKit)
    weak var view: FlatScrollView?

    func scrollToItem(index: Int, scrollOffset: Int = 0, animated: Bool = false) {
      view?.scrollToItem(index: index, scrollOffset: CGFloat(scrollOffset), animated: animated)
    }

    func scrollBy(dy: CGFloat, animated: Bool = false) {
      guard let v = view else { return }
      let maxY = max(0, v.contentSize.height - v.bounds.height)
      let targetY = min(max(0, v.contentOffset.y + dy), maxY)
      let shouldAnimate =
        animated && UIView.areAnimationsEnabled && !UIAccessibility.isReduceMotionEnabled
      v.setContentOffset(CGPoint(x: v.contentOffset.x, y: targetY), animated: shouldAnimate)
      v.layoutIfNeeded()
    }
  #else
    func scrollToItem(index: Int, scrollOffset: Int = 0, animated: Bool = false) {}
    func scrollBy(dy: CGFloat, animated: Bool = false) {}
  #endif
}

/// Cached scene decision for one item handle at a given tree revision and `FlatSceneParams`.
internal final class FlatSceneMemo: @unchecked Sendable {
  let params: FlatSceneParams
  let revision: Int64
  let scene: FlatScene?

  init(params: FlatSceneParams, revision: Int64, scene: FlatScene?) {
    self.params = params
    self.revision = revision
    self.scene = scene
  }
}

/// Pre-planned and pre-built initial state for a `FlatScrollView` produced off the main thread
/// during `FlatScreenView.prebuildLayout`.
internal final class PrebuiltFlatScrollMount: @unchecked Sendable {
  let node: UpbNode
  let plan: LazyScrollPlan
  let items: FlatItems
  let memos: [FlatSceneMemo]
  let measuredHeightsPx: [Int32]?
  var consumed: Bool = false

  init(
    node: UpbNode,
    plan: LazyScrollPlan,
    items: FlatItems,
    memos: [FlatSceneMemo],
    measuredHeightsPx: [Int32]? = nil
  ) {
    self.node = node
    self.plan = plan
    self.items = items
    self.memos = memos
    self.measuredHeightsPx = measuredHeightsPx
  }

  func releaseIfUnconsumed() {
    guard !consumed else { return }
    consumed = true
    var ptrs: [Int64] = []
    ptrs.reserveCapacity(memos.count)
    for m in memos {
      if let s = m.scene, s.nativePtr != 0 {
        ptrs.append(s.nativePtr)
        s.nativePtr = 0
      }
    }
    NativeReaper.releaseFlatScenes(ptrs)
  }
}

#if canImport(UIKit)
  /// Pooled SwiftUI fallback cell for items in a `FlatScrollView` that fall back to SwiftUI
  /// (`FLAT_MODE_COMPOSE` or dynamic fallback).
  @MainActor
  private final class FlatFallbackCell {
    struct Binding: Equatable {
      let handle: Int64
      let parentType: ClientNodeType?
      let parentDirection: Int32
      let parentHandle: Int64
      let siblingIndex: Int?
      let vp: Int64
      let redrawGeneration: UInt64
      let revision: Int64
      let item: LazyScrollItem

      static func == (lhs: Binding, rhs: Binding) -> Bool {
        lhs.handle == rhs.handle
          && lhs.parentType == rhs.parentType
          && lhs.parentDirection == rhs.parentDirection
          && lhs.parentHandle == rhs.parentHandle
          && lhs.siblingIndex == rhs.siblingIndex
          && lhs.vp == rhs.vp
          && lhs.redrawGeneration == rhs.redrawGeneration
          && lhs.revision == rhs.revision
      }
    }

    final class Model: ObservableObject {
      @Published var binding: Binding? = nil
      @Published var customContent: AnyView? = nil
      var actionEnv: FlatActionEnv? = nil
      weak var tracker: NodeInvalidationTracker? = nil
    }

    struct RootView: View {
      @ObservedObject var model: Model
      @ViewBuilder
      var body: some View {
        Group {
          if let custom = model.customContent {
            custom
          } else if let b = model.binding, let env = model.actionEnv {
            let combinedGen = b.redrawGeneration &+ UInt64(bitPattern: b.revision)
            let effectiveRenderEnv =
              model.tracker != nil
              ? env.renderEnv?.withSubtreeRedraw(generation: combinedGen)
              : env.renderEnv
            RenderSwiftUINode(
              node: b.item.node,
              viewportState: env.viewportState,
              stateStore: env.stateStore,
              navigationListener: env.navigationListener,
              parentType: b.parentType,
              parentDirection: b.parentDirection,
              parent: b.item.parent,
              siblingIndex: b.siblingIndex,
              renderEnv: effectiveRenderEnv
            )
            .environment(
              \.nodeInvalidation,
              model.tracker ?? env.renderEnv?.nodeInvalidation
                ?? FlatHybridBindingModel.defaultTracker
            )
            .environment(\.routeTrust, env.resolvedTrust)
          } else {
            Color.clear
          }
        }
        .ignoresSafeArea()
      }
    }

    let model = Model()
    let controller: UIHostingController<RootView>
    var view: UIView { controller.view }
    var boundHandle: Int64 = 0
    var a11yElements: [FlatAccessibilityElement] = []

    init() {
      let controller = UIHostingController(rootView: RootView(model: model))
      controller.safeAreaRegions = []
      controller.view.backgroundColor = .clear
      controller.view.isOpaque = false
      controller.view.clipsToBounds = false
      self.controller = controller
    }

    /// Hides the cell while keeping `view` attached to the scroll view and `model.binding` warm for
    /// the next rebind.
    func onRecycled() {
      boundHandle = 0
      a11yElements.removeAll()
      view.isHidden = true
    }

    func unbind() {
      model.binding = nil
      model.customContent = nil
      model.actionEnv = nil
      model.tracker = nil
      boundHandle = 0
      a11yElements.removeAll()
      view.removeFromSuperview()
    }
  }

  /// Virtualized `UIScrollView` that hosts a `LazyScrollPlan` using pooled `FlatHostView` cells for
  /// flat-eligible items and pooled `UIHostingController` fallback cells for non-flat items.
  ///
  /// Serves both:
  /// - SwiftUI's `LazyScrollContent` via `FlatScrollViewRepresentable` when `flatCanvasQualifies` is
  ///   `true`.
  /// - `FlatScreenView`'s native hybrid mount (`bindDirect`) when a screen root embeds a sized
  ///   vertical `SCROLL_VIEW`.
  @MainActor
  internal final class FlatScrollView: UIScrollView, UIScrollViewDelegate {
    private static let maxCellPoolSize = 16
    private static let memoLimit = 512
    nonisolated private static let maxAncestorWalk = 256
    private static let defaultEstimatedRowHeight: CGFloat = 72.0
    private static let overscanPoints: CGFloat = 0.0

    let listState: FlatListState

    private(set) var plan: LazyScrollPlan?
    private(set) var vp: Int64 = 0
    private var flatItems = FlatItems.empty

    var forceCompose: Bool = false {
      didSet {
        if oldValue != forceCompose {
          refreshFlatItems(force: true)
        }
      }
    }

    private var actionEnv: FlatActionEnv?
    private var hybridContent: FlatHybridContent?
    private var itemFallbackBuilder: ((LazyScrollItem, Int64) -> AnyView)?
    private var useDirectHybridRender: Bool = false
    private var useDirectFallbackRender: Bool = false
    private var layoutCache: LayoutCache?
    private weak var viewportState: AetherHostState?
    private var nodeListenerToken: UUID?

    private var density: Float = 1.0
    private var fontScale: Float = 1.0
    private var isRtl: Bool = false
    private var dark: Bool = false

    private var memo: [Int64: FlatSceneMemo] = [:]
    private var recycledScenes: [FlatScene] = []
    private var diffMeta = [Int64](repeating: 0, count: 4)
    let hybridPool = FlatHybridViewPool()
    private var prefetcher: FlatScenePrefetcher?

    private(set) var flatCellPool: [FlatHostView] = []
    private var fallbackCellPool: [FlatFallbackCell] = []

    /// Currently mounted `FlatHostView` cells keyed by item index (`0..<plan.size`).
    private(set) var boundFlatViews: [Int: FlatHostView] = [:]
    /// Currently mounted `FlatHostView` cells keyed by item node handle.
    private var boundFlatByHandle: [Int64: (index: Int, view: FlatHostView)] = [:]
    /// Currently mounted SwiftUI fallback cells keyed by item index.
    private var boundFallbackCells: [Int: FlatFallbackCell] = [:]
    /// Currently mounted SwiftUI fallback cells keyed by item node handle.
    private var boundFallbackByHandle: [Int64: (index: Int, cell: FlatFallbackCell)] = [:]

    var boundFallbackViews: [Int: UIView] {
      boundFallbackCells.mapValues { $0.view }
    }

    /// `true` when any currently bound cell uses SwiftUI (`FlatFallbackCell` or a `FlatHostView`
    /// with SwiftUI hybrid mounts).
    var hasMountedSwiftUICells: Bool {
      if !boundFallbackCells.isEmpty { return true }
      for (_, view) in boundFlatViews where view.hasSwiftUIHybridMounts {
        return true
      }
      return false
    }

    var prefetcherForTest: FlatScenePrefetcher? { prefetcher }
    private var scrollNodeHandle: Int64 = 0
    private var onRefreshAction: (@MainActor (@escaping @MainActor @Sendable () -> Void) -> Bool)?

    @objc internal func handlePullToRefresh() {
      // If `onRefresh` completed synchronously or has no `refreshing` binding keeping
      // `scroll_refreshing == true`, end UIKit's spinner so it never hangs. When an async
      // script handler was dispatched, wait until the script finishes and drains state before
      // checking `scrollRefreshing`.
      let usedAsyncScript =
        onRefreshAction?({ @MainActor [weak self] in
          self?.endRefreshControlIfIdle()
        }) ?? false
      if !usedAsyncScript {
        endRefreshControlIfIdle()
      }
    }

    private func endRefreshControlIfIdle() {
      if let rc = self.refreshControl, rc.isRefreshing {
        let curVp = self.viewportState?.getRawPointerOrZero() ?? self.vp
        let liveNode: UpbNode? =
          !self.registeredNodeId.isEmpty
          ? self.viewportState?.findNodeById(self.registeredNodeId)
          : (self.scrollNodeHandle != 0 ? UpbNode(handle: self.scrollNodeHandle) : nil)
        let stillRefreshing = curVp != 0 && (liveNode?.scrollRefreshing(vp: curVp) ?? false)
        if !stillRefreshing {
          rc.endRefreshing()
        }
      }
    }

    /// Configures native `UIRefreshControl` pull-to-refresh for a vertical `FlatScrollView`
    /// carrying an `onRefresh` action. Captures only `[weak self]` to avoid retaining
    /// `viewportState`.
    func configurePullToRefresh(node: UpbNode, vp: Int64, nodeId: String) {
      self.scrollNodeHandle = node.handle
      let hasOnRefresh = node.hasAction(forTriggers: ["onRefresh"], vp: vp)
      if hasOnRefresh {
        self.onRefreshAction = { [weak self] onScriptComplete in
          guard let self, let env = self.actionEnv else { return false }
          let curVp = self.viewportState?.getRawPointerOrZero() ?? self.vp
          guard curVp != 0 else { return false }
          let liveNode =
            (!nodeId.isEmpty ? self.viewportState?.findNodeById(nodeId) : nil)
            ?? UpbNode(handle: self.scrollNodeHandle)
          let ctx = env.makeComponentContext(vp: curVp)
          return fireScrollRefresh(
            scroll: liveNode, nodeId: nodeId, context: ctx, onScriptComplete: onScriptComplete)
        }
        let rc: UIRefreshControl
        if let existing = self.refreshControl {
          rc = existing
        } else {
          rc = UIRefreshControl()
          rc.addTarget(self, action: #selector(handlePullToRefresh), for: .valueChanged)
          self.refreshControl = rc
        }
        let isRefreshing = node.scrollRefreshing(vp: vp)
        if isRefreshing {
          if !rc.isRefreshing { rc.beginRefreshing() }
        } else if rc.isRefreshing {
          rc.endRefreshing()
        }
      } else {
        self.onRefreshAction = nil
        if let rc = self.refreshControl {
          rc.endRefreshing()
          self.refreshControl = nil
        }
      }
    }

    private var itemHeights: [CGFloat] = []
    private var itemYOffsets: [CGFloat] = []
    private var itemMeasured: [Bool] = []
    private var measuredHeightByHandle: [Int64: CGFloat] = [:]
    private var lastMeasuredRowHeight: CGFloat = FlatScrollView.defaultEstimatedRowHeight
    private var lastLayoutWidth: CGFloat = 0
    private var lastLayoutHeight: CGFloat = 0
    private var needsVisibleCellUpdate = true
    private var isPerformingLayoutPass = false
    private var hasPendingRepeaters = false

    /// Optional invalidation tracker so mounted flat cells report their realised item handles and
    /// subtree node IDs to `NodeInvalidationTracker`.
    weak var tracker: NodeInvalidationTracker? {
      didSet {
        guard tracker !== oldValue else { return }
        if let token = trackerInvalidationToken, let oldTracker = oldValue {
          oldTracker.removeFlatInvalidationHandler(token)
          trackerInvalidationToken = nil
        }
        if let newTracker = tracker {
          trackerInvalidationToken = newTracker.addFlatInvalidationHandler { [weak self] in
            if Thread.isMainThread {
              MainActor.assumeIsolated {
                self?.onFlatTrackerInvalidate()
              }
            } else {
              DispatchQueue.main.async {
                self?.onFlatTrackerInvalidate()
              }
            }
          }
        }
      }
    }
    private var trackerInvalidationToken: UUID?
    private var trackedIdsByIndex: [Int: [String]] = [:]

    private var scrollDirection: Int = 1
    private var hasScrolled: Bool = false
    private var lastScrollOffsetY: CGFloat = 0
    private var lastScrollDy: CGFloat = 0
    private var imagePrefetchDeferred: Bool = false
    private var lastPrefetchFirst: Int = -1
    private var lastPrefetchLast: Int = -1
    private var lastPrefetchDir: Int = 0
    private var lastPrefetchWidth: Int32 = 0

    /// Scroll end-reached and windowed-repeater callbacks.
    var isVirtualized: Bool = false
    var isEagerNonVirtualized: Bool = false
    var endThreshold: Double = 0.8
    var onEndReached: (() -> Void)?
    var onItemAppearedForWindow: ((Int, [Int64]) -> Void)?
    var replan: (() -> LazyScrollPlan?)?
    private var lastEndTriggeredCount: Int = -1

    private struct PreparedScrollUpdate {
      let vp: Int64
      let revision: Int64
      let plan: LazyScrollPlan?
      let items: FlatItems?
      let eagerMeasuredHeights: [Int64: CGFloat]?
    }

    private struct BackgroundStateSnapshot {
      var vp: Int64 = 0
      var scrollHandle: Int64 = 0
      var nodeId: String = ""
      var isVirtualized: Bool = false
      var isEagerNonVirtualized: Bool = false
      var density: Float = 1.0
      var fontScale: Float = 1.0
      var isRtl: Bool = false
      var dark: Bool = false
      var boundsWidth: CGFloat = 0
      var contentWidthPx: Int32 = 0
      var firstVisible: Int = 0
      var lastVisible: Int = 12
      var plan: LazyScrollPlan? = nil
      var flatItems: FlatItems = .empty
      var measuredHeights: [Int64: CGFloat] = [:]
      var mountedFlatByHandle: [Int64: (index: Int, view: FlatHostView)] = [:]
      weak var viewportState: AetherHostState? = nil
      weak var stateStore: StateStore? = nil
    }

    private let preparedLock = NSLock()
    nonisolated(unsafe) private var preparedUpdate: PreparedScrollUpdate?
    nonisolated(unsafe) private var bgSnapshot = BackgroundStateSnapshot()

    /// Scroll registrations (`ScrollProxyRegistry`, `ScrollRegistry`, `ScrollItemControllers`).
    private var registeredNodeId: String = ""
    private var registeredScrollKey: String = ""
    private var registeredViewportId: String = ""
    private var registeredStateStore: StateStore?
    private var itemController: ScrollItemController?

    init(frame: CGRect = .zero, listState: FlatListState? = nil) {
      let resolvedState = listState ?? FlatListState()
      self.listState = resolvedState
      super.init(frame: frame)
      resolvedState.view = self
      self.delegate = self
      self.alwaysBounceVertical = true
      self.clipsToBounds = true
      self.backgroundColor = .clear
      self.contentInsetAdjustmentBehavior = .never
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    func applyScrollBackgroundColor(
      node: UpbNode,
      vp: Int64,
      viewportState: AetherHostState? = nil
    ) {
      if node.hasLayoutStyleBackgroundColorArgb(vp: vp) {
        let argb = UInt32(bitPattern: node.layoutStyleBackgroundColorArgb(vp: vp))
        let a = CGFloat((argb >> 24) & 0xFF) / 255.0
        let r = CGFloat((argb >> 16) & 0xFF) / 255.0
        let g = CGFloat((argb >> 8) & 0xFF) / 255.0
        let b = CGFloat(argb & 0xFF) / 255.0
        self.backgroundColor = UIColor(red: r, green: g, blue: b, alpha: a)
      } else if let bg = node.backgroundColorVal(vp: vp, viewportState: viewportState) {
        self.backgroundColor = UIColor(bg)
      } else {
        self.backgroundColor = .clear
      }
    }

    /// Configures and binds this `FlatScrollView` directly from a `SCROLL_VIEW` node (used by
    /// `FlatScreenView` when mounting a bounded-height vertical scroll view as a native hybrid leaf
    /// or root scroll mount).
    func bindDirect(
      node: UpbNode,
      vp: Int64,
      plan: LazyScrollPlan,
      viewportState: AetherHostState,
      stateStore: StateStore,
      layoutCache: LayoutCache?,
      navigationListener: NavigationListener?,
      density: Float,
      fontScale: Float,
      isRtl: Bool,
      dark: Bool,
      nodeId: String = "",
      routeTrust: RouteTrust? = nil,
      actionScheduler: ActionScheduler? = nil,
      renderEnv: RenderEnv? = nil,
      prebuilt: PrebuiltFlatScrollMount? = nil
    ) {
      let resolvedNodeId = !nodeId.isEmpty ? nodeId : node.id(vp: vp)
      let scrollHandle = node.handle
      let scrollKey = resolvedNodeId.isEmpty ? "\u{1}handle:\(scrollHandle)" : resolvedNodeId
      let viewportId = String(describing: ObjectIdentifier(stateStore))
      applyScrollBackgroundColor(node: node, vp: vp, viewportState: viewportState)
      self.showsVerticalScrollIndicator = node.scrollIndicatorVisibleVal(vp: vp)
      self.isVirtualized = node.scrollVirtualized(vp: vp)
      let explicitlyEager =
        scrollOptsOutOfVirtualization(node, vp: vp)
        || (!PerfFlags.lazyScrollByDefault && !self.isVirtualized)
      self.isEagerNonVirtualized = explicitlyEager
      self.endThreshold = node.scrollEndReachedThresholdVal(vp: vp) ?? 0.8
      let onEnd = scrollEndHandler(node, vp: vp)
      let isLoadingKey = node.scrollIsLoadingKeyStr(vp: vp)

      let env = FlatActionEnv(
        viewportState: viewportState,
        stateStore: stateStore,
        layoutCache: layoutCache,
        navigationListener: navigationListener,
        activeNamespace: renderEnv?.activeNamespace ?? "global",
        routeTrust: routeTrust,
        actionScheduler: actionScheduler,
        parentInert: false,
        renderEnv: renderEnv
      )
      if let envTracker = renderEnv?.nodeInvalidation {
        self.tracker = envTracker
      }
      let ctx = env.makeComponentContext(vp: vp)
      self.onEndReached =
        (onEnd?.isEmpty == false)
        ? { [weak viewportState] in
          guard let viewportState else { return }
          ScrollEndGate.shared.reachedEnd(
            scroll: node, vp: vp, viewportState: viewportState
          ) {
            fireScrollEndReached(
              scroll: node, onEnd: onEnd, isLoadingKey: isLoadingKey, nodeId: resolvedNodeId,
              context: ctx)
          }
        } : nil

      self.configurePullToRefresh(node: node, vp: vp, nodeId: resolvedNodeId)

      self.hasPendingRepeaters = FlatScreenView.planHasPendingRepeaters(
        plan, vp: vp, viewportState: viewportState)
      if !explicitlyEager {
        self.onItemAppearedForWindow = { [weak self, weak viewportState] maxIdx, handles in
          guard let self, self.hasPendingRepeaters, let viewportState, let currentPlan = self.plan
          else { return }
          let curVp = self.vp
          guard curVp != 0 else { return }
          guard repeaterWindowingActive(vp: curVp, viewportState: viewportState) else { return }
          let curNode: UpbNode =
            !resolvedNodeId.isEmpty
            ? upbFindById(vp: curVp, id: resolvedNodeId)
            : UpbNode(handle: scrollHandle)
          let pending = scrollPendingRepeaters(curNode, vp: curVp, viewportState: viewportState)
          if pending.isEmpty {
            self.hasPendingRepeaters = false
            return
          }
          let chunk = repeaterChunk
          let lookahead = LazyPrefetch.shared.repeaterLookahead(
            scope: scrollKey, vp: curVp, handles: handles)
          for repHandle in pending {
            var lastIdx = -1
            for i in 0..<currentPlan.size where currentPlan.containerHandles[i] == repHandle {
              lastIdx = i
            }
            if lastIdx < 0 || maxIdx + lookahead >= lastIdx {
              let more = lastIdx < 0 ? -1 : chunk
              DispatchQueue.global(qos: .userInitiated).async {
                _ = viewportState.materializeRepeater(repHandle, more: more)
                ScrollEndGate.shared.repeaterFinished(
                  UpbNode(handle: repHandle), vp: curVp, viewportState: viewportState)
              }
            }
          }
        }
      } else {
        self.onItemAppearedForWindow = nil
      }

      let hybrid: FlatHybridContent = { handle, parentHandle, itemVp in
        AnyView(
          RenderSwiftUINode(
            node: UpbNode(handle: handle),
            viewportState: viewportState,
            stateStore: stateStore,
            navigationListener: navigationListener,
            parent: parentHandle != 0 && parentHandle != -1 ? UpbNode(handle: parentHandle) : nil,
            renderEnv: renderEnv
          )
        )
      }
      let fallback: (LazyScrollItem, Int64) -> AnyView = { item, _ in
        AnyView(
          RenderSwiftUINode(
            node: item.node,
            viewportState: viewportState,
            stateStore: stateStore,
            navigationListener: navigationListener,
            parentType: item.parentType,
            parentDirection: item.parentDirection,
            parent: item.parent,
            siblingIndex: item.rendersSiblingIndex ? item.siblingIndex : nil,
            renderEnv: renderEnv
          )
        )
      }
      let isVirtualizedFlag = self.isVirtualized
      self.replan = { [weak viewportState, weak stateStore] in
        guard let viewportState, let stateStore else { return nil }
        let curVp = viewportState.getRawPointerOrZero()
        guard curVp != 0 else { return nil }
        let curNode: UpbNode =
          !resolvedNodeId.isEmpty
          ? upbFindById(vp: curVp, id: resolvedNodeId)
          : UpbNode(handle: scrollHandle)
        guard curNode.isValid else { return nil }
        if explicitlyEager {
          for r in scrollPendingRepeaters(curNode, vp: curVp, viewportState: viewportState) {
            viewportState.materializeRepeaterSync(r, more: -1)
          }
        }
        let outcome = planLazyScroll(
          scroll: curNode,
          vp: curVp,
          viewportState: viewportState,
          stateStore: stateStore,
          isVirtualized: isVirtualizedFlag,
          isNested: false,
          wasUnwrapped: true,
          allowOptedOut: explicitlyEager,
          layoutDirection: isRtl ? .rightToLeft : .leftToRight,
          observeStateStore: false
        )
        return outcome.plan
      }

      registerScrollTargets(
        nodeId: resolvedNodeId,
        scrollKey: scrollKey,
        viewportId: viewportId,
        stateStore: stateStore,
        scrollNode: node,
        vp: vp
      )
      setEnvironment(
        viewportState: viewportState,
        density: density,
        fontScale: fontScale,
        isRtl: isRtl,
        dark: dark,
        actionEnv: env,
        hybridContent: hybrid,
        itemFallbackBuilder: fallback,
        layoutCache: layoutCache,
        useDirectHybridRender: true,
        useDirectFallbackRender: true
      )
      var prebuiltItems: FlatItems? = nil
      if let prebuilt, !prebuilt.consumed {
        prebuilt.consumed = true
        prebuiltItems = prebuilt.items
        let currentRev = c_upb_tree_revision(vp)
        for m in prebuilt.memos {
          let effectiveMemo =
            (currentRev >= 0 && m.revision != currentRev)
            ? FlatSceneMemo(params: m.params, revision: currentRev, scene: m.scene)
            : m
          memo[m.params.item] = effectiveMemo
          if let s = m.scene {
            let h = CGFloat(s.heightPx)
            measuredHeightByHandle[m.params.item] = h
            if h > 0 {
              lastMeasuredRowHeight = h
            }
          }
        }
        if let heights = prebuilt.measuredHeightsPx {
          var rIdx = 0
          for k in 0..<prebuilt.plan.size where !prebuilt.plan.placeholders[k] {
            if rIdx < heights.count {
              let h = CGFloat(heights[rIdx])
              let itemHandle = prebuilt.plan.itemHandles[k]
              if measuredHeightByHandle[itemHandle] == nil {
                measuredHeightByHandle[itemHandle] = h
              }
              if h > 0 {
                lastMeasuredRowHeight = h
              }
              rIdx += 1
            }
          }
        }
      }
      submit(plan: plan, vp: vp, prebuiltItems: prebuiltItems)
    }

    func registerScrollTargets(
      nodeId: String,
      scrollKey: String,
      viewportId: String,
      stateStore: StateStore,
      scrollNode: UpbNode,
      vp: Int64
    ) {
      if registeredNodeId == nodeId
        && registeredScrollKey == scrollKey
        && registeredViewportId == viewportId
      {
        return
      }
      unregisterScrollTargets()
      registeredNodeId = nodeId
      registeredScrollKey = scrollKey
      registeredViewportId = viewportId
      registeredStateStore = stateStore
      accessibilityIdentifier = nodeId.isEmpty ? nil : nodeId

      ScrollProxyRegistry.shared.registerFlatScrollView(
        scrollKey: scrollKey, nodeId: nodeId, scrollView: self)

      if !nodeId.isEmpty {
        ScrollProxyRegistry.shared.addScrollListener(targetNodeId: nodeId) {
          [weak self] targetId, anchor, animated in
          onMainActor {
            self?.scrollToNodeId(targetId, anchor: anchor, animated: animated)
          }
        }
        let controller = ScrollItemController(
          snapMode: scrollNode.scrollSnapMode(vp: vp),
          count: { [weak self] in self?.plan?.size ?? 0 },
          scrollTo: { [weak self] index, align, animated in
            guard let self else { return }
            let anchor = ScrollProxyRegistry.shared.resolveAnchor(align)
            self.scrollToItem(index: index, anchor: anchor, animated: animated)
          }
        )
        itemController = controller
        ScrollItemControllers.shared.register(
          controller, stateStore: stateStore, nodeId: nodeId)
      }
      if tracker == nil {
        ScrollRegistry.shared.registerScrollCallback(
          viewportId: viewportId,
          scrollKey: scrollKey
        ) { [weak self] targetId in
          MainActor.assumeIsolated {
            self?.scrollToNodeId(targetId, anchor: .top, animated: true)
          }
        }
      }
    }

    private func unregisterScrollTargets() {
      if let controller = itemController, let store = registeredStateStore,
        !registeredNodeId.isEmpty
      {
        ScrollItemControllers.shared.unregister(
          controller, stateStore: store, nodeId: registeredNodeId)
      }
      itemController = nil
      ScrollProxyRegistry.shared.unregisterFlatScrollView(
        scrollKey: registeredScrollKey, nodeId: registeredNodeId, scrollView: self)
      if !registeredNodeId.isEmpty {
        ScrollProxyRegistry.shared.removeScrollListeners(targetNodeId: registeredNodeId)
      }
      if tracker == nil, !registeredViewportId.isEmpty, !registeredScrollKey.isEmpty {
        ScrollRegistry.shared.clear(
          viewportId: registeredViewportId, scrollKey: registeredScrollKey)
      }
      registeredNodeId = ""
      registeredScrollKey = ""
      registeredViewportId = ""
      registeredStateStore = nil
    }

    func setEnvironment(
      viewportState: AetherHostState?,
      density: Float,
      fontScale: Float,
      isRtl: Bool,
      dark: Bool,
      actionEnv: FlatActionEnv?,
      hybridContent: FlatHybridContent?,
      itemFallbackBuilder: ((LazyScrollItem, Int64) -> AnyView)?,
      layoutCache: LayoutCache?,
      useDirectHybridRender: Bool = false,
      useDirectFallbackRender: Bool = false
    ) {
      let resolvedVs = viewportState ?? actionEnv?.viewportState
      if self.viewportState !== resolvedVs {
        if let token = nodeListenerToken, let oldVs = self.viewportState {
          oldVs.removeNodeChangeListener(token)
        }
        nodeListenerToken = resolvedVs?.addNodeChangeListener { [weak self] changed in
          if Thread.isMainThread {
            MainActor.assumeIsolated {
              self?.onNodesChanged(changed)
            }
          } else {
            DispatchQueue.main.async {
              self?.onNodesChanged(changed)
            }
          }
        }
        self.viewportState = resolvedVs
      }

      let changed =
        self.density != density
        || self.fontScale != fontScale
        || self.isRtl != isRtl
        || self.dark != dark
        || (self.actionEnv == nil) != (actionEnv == nil)
        || (self.hybridContent == nil) != (hybridContent == nil)
      self.density = density
      self.fontScale = fontScale
      self.isRtl = isRtl
      self.dark = dark
      self.actionEnv = actionEnv
      self.hybridContent = hybridContent
      self.itemFallbackBuilder = itemFallbackBuilder
      self.useDirectHybridRender = useDirectHybridRender
      self.useDirectFallbackRender = useDirectFallbackRender
      self.layoutCache = layoutCache ?? actionEnv?.resolvedLayoutCache
      if changed || bgSnapshot.vp != vp || bgSnapshot.viewportState !== resolvedVs {
        syncBackgroundSnapshot()
      }
      if changed {
        refreshFlatItems(force: actionEnv != nil)
      }
    }

    private func syncBackgroundSnapshot() {
      let snap = BackgroundStateSnapshot(
        vp: vp,
        scrollHandle: plan?.scrollViewHandle ?? 0,
        nodeId: registeredNodeId,
        isVirtualized: isVirtualized,
        isEagerNonVirtualized: isEagerNonVirtualized,
        density: density,
        fontScale: fontScale,
        isRtl: isRtl,
        dark: dark,
        boundsWidth: bounds.width,
        contentWidthPx: contentWidth(),
        firstVisible: max(0, listState.firstVisibleItemIndex),
        lastVisible: max(12, listState.lastVisibleItemIndex),
        plan: plan,
        flatItems: flatItems,
        measuredHeights: measuredHeightByHandle,
        mountedFlatByHandle: boundFlatByHandle,
        viewportState: viewportState,
        stateStore: registeredStateStore ?? actionEnv?.stateStore
      )
      preparedLock.lock()
      bgSnapshot = snap
      preparedLock.unlock()
    }

    private func clearPreparedUpdate() {
      preparedLock.lock()
      preparedUpdate = nil
      preparedLock.unlock()
    }

    private func takePreparedUpdate(vp: Int64, revision: Int64) -> PreparedScrollUpdate? {
      preparedLock.lock()
      defer { preparedLock.unlock() }
      guard let p = preparedUpdate else { return nil }
      preparedUpdate = nil
      guard p.vp == vp, revision < 0 || p.revision == revision else { return nil }
      return p
    }

    /// Resolves any non-observed node handles in `changed` up to their owning top-level item handle
    /// inside `plan`.
    nonisolated private static func resolveDirtyRowHandles(
      vp: Int64,
      changed: [Int64],
      stopScroll: Int64,
      stopWrapper: Int64,
      observedSet: Set<Int64>
    ) -> [Int64] {
      var dirtyRowHandles: [Int64] = []
      var seenDirty = Set<Int64>()
      for h in changed {
        if h == stopScroll || h == stopWrapper || observedSet.contains(h) { continue }
        var cur = h
        var depth = 0
        while cur != -1 && cur != 0 && cur != stopScroll && cur != stopWrapper
          && !observedSet.contains(cur) && depth < maxAncestorWalk
        {
          let parent = c_upb_tree_parent(vp, cur)
          if parent == stopScroll || parent == stopWrapper || observedSet.contains(parent) {
            if seenDirty.insert(cur).inserted {
              dirtyRowHandles.append(cur)
            }
            break
          }
          cur = parent
          depth += 1
        }
      }
      return dirtyRowHandles
    }

    /// Prepares structural replanning (`LazyScrollPlan` + `FlatItems`), eager row height
    /// measurements, and visible/dirtied row scene solves on a background thread before
    /// `onNodesChanged` runs on the main thread.
    nonisolated func prepareUpdateOnBackground(vp: Int64, changed: [Int64]) {
      guard vp != 0, !changed.isEmpty else { return }
      preparedLock.lock()
      let snap = bgSnapshot
      preparedLock.unlock()
      guard snap.vp == vp,
        let currentPlan = snap.plan,
        let vs = snap.viewportState,
        let store = snap.stateStore
      else {
        return
      }
      FastTextFontRegistry.ensureInitialized()
      let observed = currentPlan.observedHandles
      let observedSet = Set(observed)
      var structuralChanged = false
      for h in changed where observedSet.contains(h) {
        structuralChanged = true
        break
      }

      if structuralChanged {
        let curNode: UpbNode =
          !snap.nodeId.isEmpty
          ? upbFindById(vp: vp, id: snap.nodeId)
          : UpbNode(handle: snap.scrollHandle)
        guard curNode.isValid else { return }
        if snap.isEagerNonVirtualized {
          for r in scrollPendingRepeaters(curNode, vp: vp, viewportState: vs) {
            vs.materializeRepeaterSync(r, more: -1)
          }
        }
        let outcome = planLazyScroll(
          scroll: curNode,
          vp: vp,
          viewportState: vs,
          stateStore: store,
          isVirtualized: snap.isVirtualized,
          isNested: false,
          wasUnwrapped: true,
          allowOptedOut: snap.isEagerNonVirtualized,
          layoutDirection: snap.isRtl ? .rightToLeft : .leftToRight,
          observeStateStore: false
        )
        guard let newPlan = outcome.plan else { return }
        let newItems = FlatItems.of(plan: newPlan, vp: vp)
        let snapDensity = CGFloat(snap.density)
        let rawW = newPlan.itemSpan(boundsWidth: snap.boundsWidth, density: snapDensity).width
        let widthPx = Int32(max(0, rawW.rounded(.down)))
        var eagerHeights: [Int64: CGFloat]? = nil
        if widthPx > 0 {
          // Identify any surviving rows whose descendants were also edited in the same batch.
          var dirtySurvivingRows = Set<Int64>()
          if changed.count > 1 {
            for h in changed {
              if h == newPlan.scrollViewHandle || h == newPlan.wrapperHandle
                || observedSet.contains(h)
              {
                continue
              }
              // Newly created row roots are not in `snap.measuredHeights` or `snap.mountedFlatByHandle`.
              if snap.measuredHeights[h] == nil && snap.mountedFlatByHandle[h] == nil {
                let parent = c_upb_tree_parent(vp, h)
                if parent == newPlan.scrollViewHandle || parent == newPlan.wrapperHandle
                  || observedSet.contains(parent)
                {
                  continue
                }
              }
              var cur = h
              var depth = 0
              while cur != -1 && cur != 0 && cur != newPlan.scrollViewHandle
                && cur != newPlan.wrapperHandle && !observedSet.contains(cur)
                && depth < Self.maxAncestorWalk
              {
                let parent = c_upb_tree_parent(vp, cur)
                if parent == newPlan.scrollViewHandle || parent == newPlan.wrapperHandle
                  || observedSet.contains(parent)
                {
                  dirtySurvivingRows.insert(cur)
                  break
                }
                cur = parent
                depth += 1
              }
            }
          }

          if snap.isEagerNonVirtualized {
            var rowHandles: [Int64] = []
            for k in 0..<newPlan.size where !newPlan.placeholders[k] && newPlan.itemHandles[k] > 0 {
              let itemHandle = newPlan.itemHandles[k]
              if snap.measuredHeights[itemHandle] == nil || dirtySurvivingRows.contains(itemHandle)
              {
                rowHandles.append(itemHandle)
              }
            }
            if !rowHandles.isEmpty {
              var outHeights = [Int32](repeating: 0, count: rowHandles.count)
              let ok = rowHandles.withUnsafeBufferPointer { hBuf in
                outHeights.withUnsafeMutableBufferPointer { outBuf in
                  c_upb_measure_eager_row_heights(
                    vp,
                    hBuf.baseAddress,
                    Int32(rowHandles.count),
                    widthPx,
                    snap.density,
                    snap.fontScale,
                    snap.isRtl ? 1 : 0,
                    snap.dark ? 1 : 0,
                    PerfFlags.androidNativeTextParity ? 1 : 0,
                    outBuf.baseAddress
                  )
                }
              }
              if ok != 0 {
                var map: [Int64: CGFloat] = [:]
                map.reserveCapacity(rowHandles.count)
                for (k, h) in rowHandles.enumerated() {
                  map[h] = CGFloat(outHeights[k])
                }
                eagerHeights = map
              }
            }
          }
          let startIdx = max(0, snap.firstVisible - 2)
          let endIdx = min(newPlan.size, max(snap.lastVisible + 1, snap.firstVisible + 12) + 4)
          if startIdx < endIdx {
            var prefetchHandles: [Int64] = []
            prefetchHandles.reserveCapacity(endIdx - startIdx)
            for idx in startIdx..<endIdx
            where !newPlan.placeholders[idx] && newPlan.itemHandles[idx] > 0 {
              let itemHandle = newPlan.itemHandles[idx]
              if snap.mountedFlatByHandle[itemHandle] == nil
                || dirtySurvivingRows.contains(itemHandle)
              {
                prefetchHandles.append(itemHandle)
              }
            }
            if !prefetchHandles.isEmpty {
              prefetchHandles.withUnsafeBufferPointer { buf in
                _ = c_upb_prefetch_flat_scenes(
                  vp,
                  buf.baseAddress,
                  Int32(prefetchHandles.count),
                  widthPx,
                  snap.density,
                  snap.fontScale,
                  snap.isRtl ? 1 : 0,
                  snap.dark ? 1 : 0,
                  PerfFlags.androidNativeTextParity ? 1 : 0
                )
              }
            }
          }
        }
        let rev = c_upb_tree_revision(vp)
        let update = PreparedScrollUpdate(
          vp: vp,
          revision: rev,
          plan: newPlan,
          items: newItems,
          eagerMeasuredHeights: eagerHeights
        )
        preparedLock.lock()
        preparedUpdate = update
        preparedLock.unlock()
        return
      }

      let widthPx = snap.contentWidthPx
      guard widthPx > 0 else { return }
      let dirtyRowHandles = Self.resolveDirtyRowHandles(
        vp: vp,
        changed: changed,
        stopScroll: currentPlan.scrollViewHandle,
        stopWrapper: currentPlan.wrapperHandle,
        observedSet: observedSet
      )
      guard !dirtyRowHandles.isEmpty else { return }

      let startIdx = max(0, snap.firstVisible - 2)
      let endIdx = min(currentPlan.size, max(snap.lastVisible + 1, snap.firstVisible + 12) + 4)
      var visibleWindowSet = Set<Int64>()
      if startIdx < endIdx {
        visibleWindowSet.reserveCapacity(endIdx - startIdx)
        for idx in startIdx..<endIdx
        where !currentPlan.placeholders[idx] && currentPlan.itemHandles[idx] > 0 {
          visibleWindowSet.insert(currentPlan.itemHandles[idx])
        }
      }

      var visibleDirtyHandles: [Int64] = []
      var offscreenEagerDirtyHandles: [Int64] = []
      for rowHandle in dirtyRowHandles {
        if snap.mountedFlatByHandle[rowHandle] != nil || visibleWindowSet.contains(rowHandle) {
          visibleDirtyHandles.append(rowHandle)
        } else if snap.isEagerNonVirtualized {
          offscreenEagerDirtyHandles.append(rowHandle)
        }
      }

      if !visibleDirtyHandles.isEmpty {
        visibleDirtyHandles.withUnsafeBufferPointer { buf in
          _ = c_upb_prefetch_flat_scenes(
            vp,
            buf.baseAddress,
            Int32(visibleDirtyHandles.count),
            widthPx,
            snap.density,
            snap.fontScale,
            snap.isRtl ? 1 : 0,
            snap.dark ? 1 : 0,
            PerfFlags.androidNativeTextParity ? 1 : 0
          )
        }
      }

      if !offscreenEagerDirtyHandles.isEmpty {
        var outHeights = [Int32](repeating: 0, count: offscreenEagerDirtyHandles.count)
        let ok = offscreenEagerDirtyHandles.withUnsafeBufferPointer { hBuf in
          outHeights.withUnsafeMutableBufferPointer { outBuf in
            c_upb_measure_eager_row_heights(
              vp,
              hBuf.baseAddress,
              Int32(offscreenEagerDirtyHandles.count),
              widthPx,
              snap.density,
              snap.fontScale,
              snap.isRtl ? 1 : 0,
              snap.dark ? 1 : 0,
              PerfFlags.androidNativeTextParity ? 1 : 0,
              outBuf.baseAddress
            )
          }
        }
        if ok != 0 {
          var map: [Int64: CGFloat] = [:]
          map.reserveCapacity(offscreenEagerDirtyHandles.count)
          for (k, h) in offscreenEagerDirtyHandles.enumerated() where outHeights[k] >= 0 {
            map[h] = CGFloat(outHeights[k])
          }
          let rev = c_upb_tree_revision(vp)
          let update = PreparedScrollUpdate(
            vp: vp,
            revision: rev,
            plan: nil,
            items: nil,
            eagerMeasuredHeights: map
          )
          preparedLock.lock()
          preparedUpdate = update
          preparedLock.unlock()
        }
      }
    }

    func submit(
      plan newPlan: LazyScrollPlan,
      vp newVp: Int64,
      prebuiltItems: FlatItems? = nil
    ) {
      let oldItems = flatItems
      if oldItems.vp != 0 && oldItems.vp != newVp {
        var ptrs: [Int64] = []
        ptrs.reserveCapacity(memo.count)
        for (_, m) in memo {
          if let s = m.scene, s.nativePtr != 0 {
            ptrs.append(s.nativePtr)
            s.nativePtr = 0
          }
        }
        memo.removeAll(keepingCapacity: true)
        NativeReaper.releaseFlatScenes(ptrs)
        measuredHeightByHandle.removeAll(keepingCapacity: true)
      }
      let newItems = prebuiltItems ?? FlatItems.of(plan: newPlan, vp: newVp)
      self.plan = newPlan
      self.vp = newVp
      self.flatItems = newItems
      if !isEagerNonVirtualized, let vs = viewportState {
        self.hasPendingRepeaters = FlatScreenView.planHasPendingRepeaters(
          newPlan, vp: newVp, viewportState: vs)
      }
      if newPlan.scrollViewHandle != 0 {
        self.scrollNodeHandle = newPlan.scrollViewHandle
      }
      if let rc = self.refreshControl, newVp != 0, scrollNodeHandle != 0 {
        let isRefreshing = UpbNode(handle: scrollNodeHandle).scrollRefreshing(vp: newVp)
        if isRefreshing {
          if !rc.isRefreshing { rc.beginRefreshing() }
        } else if rc.isRefreshing {
          rc.endRefreshing()
        }
      }

      let recorder = PlanDiffAdapter(counts: listState.updates)
      dispatchFlatItemDiff(old: oldItems, new: newItems, out: recorder)
      for (position, count) in recorder.changedRanges {
        let end = min(newPlan.size, position + count)
        for idx in max(0, position)..<end {
          let h = newPlan.itemHandles[idx]
          memo.removeValue(forKey: h)
          if boundFlatViews[idx] != nil || boundFallbackCells[idx] != nil {
            rebindVisibleItem(at: idx)
          }
        }
      }
      if let tracker = self.tracker {
        for (idx, cell) in boundFallbackCells {
          guard idx >= 0 && idx < newPlan.size else { continue }
          let itemHandle = newPlan.itemHandles[idx]
          let latestGen = tracker.lazyItemRedrawGeneration(for: itemHandle)
          if cell.model.binding?.redrawGeneration != latestGen {
            rebindVisibleItem(at: idx)
          }
        }
      }
      if recorder.didMutate {
        lastEndTriggeredCount = -1
        rebuildGeometryAndVisibleCells(preserveExistingMeasurements: oldItems.vp == newVp)
      }
      syncBackgroundSnapshot()
    }

    private final class PlanDiffAdapter: FlatItemUpdates {
      let counts: FlatListUpdateCounts
      var didMutate = false
      var changedRanges: [(Int, Int)] = []

      init(counts: FlatListUpdateCounts) {
        self.counts = counts
      }

      func inserted(position: Int, count: Int) {
        counts.inserted += count
        didMutate = true
      }

      func removed(position: Int, count: Int) {
        counts.removed += count
        didMutate = true
      }

      func moved(from: Int, to: Int) {
        counts.moved += 1
        didMutate = true
      }

      func changed(position: Int, count: Int) {
        counts.changed += count
        didMutate = true
        changedRanges.append((position, count))
      }

      func unchanged() {
        counts.unchangedSubmits += 1
      }
    }

    func refreshFlatItems(force: Bool = false) {
      invalidatePrefetchWindow()
      if memo.isEmpty && boundFlatViews.isEmpty && !force { return }
      memo.removeAll(keepingCapacity: true)
      for s in recycledScenes { s.releaseNative() }
      recycledScenes.removeAll(keepingCapacity: true)
      measuredHeightByHandle.removeAll(keepingCapacity: true)
      prefetcher?.clear()
      unmountAllTrackedIds()
      for (_, view) in boundFlatViews {
        recycleFlatView(view)
      }
      boundFlatViews.removeAll()
      boundFlatByHandle.removeAll()
      for (_, cell) in boundFallbackCells {
        recycleFallbackCell(cell)
      }
      boundFallbackCells.removeAll()
      boundFallbackByHandle.removeAll()
      rebuildGeometryAndVisibleCells(preserveExistingMeasurements: false)
      syncBackgroundSnapshot()
    }

    private func collectSubtreeNodeIds(rootHandle: Int64) -> [String] {
      guard vp != 0, rootHandle > 0 else { return [] }
      var ids: [String] = []
      var stack: [Int64] = [rootHandle]
      while let h = stack.popLast() {
        let node = UpbNode(handle: h)
        let id = node.id(vp: vp)
        if !id.isEmpty {
          ids.append(id)
        }
        let count = node.childCount(vp: vp)
        if count > 0 {
          for idx in stride(from: count - 1, through: 0, by: -1) {
            let child = node.child(vp: vp, index: idx)
            if child.isValid {
              stack.append(child.handle)
            }
          }
        }
      }
      return ids
    }

    private func mountTrackedIds(for index: Int, handle: Int64) {
      guard let tracker else { return }
      unmountTrackedIds(for: index)
      let ids = collectSubtreeNodeIds(rootHandle: handle)
      if !ids.isEmpty {
        trackedIdsByIndex[index] = ids
        for id in ids {
          tracker.mountFlat(nodeId: id)
        }
      }
    }

    private func unmountTrackedIds(for index: Int) {
      guard let tracker else {
        trackedIdsByIndex.removeValue(forKey: index)
        return
      }
      if let ids = trackedIdsByIndex.removeValue(forKey: index) {
        for id in ids {
          tracker.releaseFlat(nodeId: id)
        }
      }
    }

    private func unmountAllTrackedIds() {
      if let tracker {
        for (_, ids) in trackedIdsByIndex {
          for id in ids {
            tracker.releaseFlat(nodeId: id)
          }
        }
      }
      trackedIdsByIndex.removeAll()
    }

    private func onFlatTrackerInvalidate() {
      guard !boundFlatViews.isEmpty, let p = plan else { return }
      for idx in boundFlatViews.keys.sorted() where idx < p.size {
        memo.removeValue(forKey: p.itemHandles[idx])
        rebindVisibleItem(at: idx)
      }
    }

    func onNodesChanged(_ changed: [Int64]) {
      guard !changed.isEmpty else { return }
      invalidatePrefetchWindow()
      prefetcher?.invalidate(handles: changed, vp: vp)

      let rev = vp != 0 ? c_upb_tree_revision(vp) : -1
      let prepared = vp != 0 ? takePreparedUpdate(vp: vp, revision: rev) : nil
      let preparedEagerHeights = prepared?.eagerMeasuredHeights
      var preSubmitHandles: Set<Int64>? = nil

      if let p = plan, vp != 0 {
        let observed = p.observedHandles
        var structuralChanged = false
        for h in changed where observed.contains(h) {
          structuralChanged = true
          break
        }
        if structuralChanged {
          preSubmitHandles = Set(p.itemHandles)
          if let eagerHeights = preparedEagerHeights {
            for (h, height) in eagerHeights {
              measuredHeightByHandle[h] = height
              if height > 0 {
                lastMeasuredRowHeight = height
              }
            }
          }
          if let prepPlan = prepared?.plan {
            submit(plan: prepPlan, vp: vp, prebuiltItems: prepared?.items)
          } else if let replanFn = replan, let updatedPlan = replanFn() {
            submit(plan: updatedPlan, vp: vp)
          }
        }
      }

      guard vp != 0 else { return }
      guard
        !memo.isEmpty || !measuredHeightByHandle.isEmpty || !boundFlatByHandle.isEmpty
          || !boundFallbackByHandle.isEmpty
      else { return }
      let stopScroll = plan?.scrollViewHandle ?? 0
      let stopWrapper = plan?.wrapperHandle ?? 0
      let observed = plan?.observedHandles ?? []
      let observedSet = Set(observed)
      var reboundIndices = Set<Int>()
      var offscreenEagerHandles: [Int64] = []
      var seenOffscreenEager = Set<Int64>()
      var anyPreparedOffscreenHeightChanged = false

      for h in changed {
        if h == stopScroll || h == stopWrapper || observedSet.contains(h) {
          continue
        }
        var cur = h
        var depth = 0
        while cur != -1 && cur != 0 && cur != stopScroll && cur != stopWrapper
          && !observedSet.contains(cur) && depth < Self.maxAncestorWalk
        {
          if let entry = boundFlatByHandle[cur] {
            // If this row was newly inserted by `submit()` above, `submit()` already mounted it at
            // the current tree revision.
            if let preSubmitHandles, !preSubmitHandles.contains(cur) {
              break
            }
            memo.removeValue(forKey: cur)
            if !isEagerNonVirtualized {
              measuredHeightByHandle.removeValue(forKey: cur)
            }
            if reboundIndices.insert(entry.index).inserted {
              listState.flat.dataUpdateRebinds += 1
              rebindVisibleItem(at: entry.index)
            }
            break
          }
          if let entry = boundFallbackByHandle[cur] {
            if let preSubmitHandles, !preSubmitHandles.contains(cur) {
              break
            }
            memo.removeValue(forKey: cur)
            if !isEagerNonVirtualized {
              measuredHeightByHandle.removeValue(forKey: cur)
            }
            if reboundIndices.insert(entry.index).inserted {
              rebindVisibleItem(at: entry.index)
            }
            break
          }
          let parent = c_upb_tree_parent(vp, cur)
          if parent == stopScroll || parent == stopWrapper || observedSet.contains(parent) {
            if let preSubmitHandles, !preSubmitHandles.contains(cur) {
              break
            }
            memo.removeValue(forKey: cur)
            if isEagerNonVirtualized {
              if let preHeight = preparedEagerHeights?[cur] {
                let oldH = measuredHeightByHandle[cur]
                measuredHeightByHandle[cur] = preHeight
                if preHeight > 0 {
                  lastMeasuredRowHeight = preHeight
                }
                if oldH == nil || abs((oldH ?? 0) - preHeight) > 0.5 {
                  anyPreparedOffscreenHeightChanged = true
                }
              } else if seenOffscreenEager.insert(cur).inserted {
                offscreenEagerHandles.append(cur)
              }
            } else {
              measuredHeightByHandle.removeValue(forKey: cur)
            }
            break
          }
          cur = parent
          depth += 1
        }
      }

      var anyHeightChanged = anyPreparedOffscreenHeightChanged
      if !offscreenEagerHandles.isEmpty {
        let width = contentWidth()
        if width > 0 {
          FastTextFontRegistry.ensureInitialized()
          var outHeights = [Int32](repeating: 0, count: offscreenEagerHandles.count)
          let ok = offscreenEagerHandles.withUnsafeBufferPointer { hBuf in
            outHeights.withUnsafeMutableBufferPointer { outBuf in
              c_upb_measure_eager_row_heights(
                vp,
                hBuf.baseAddress,
                Int32(offscreenEagerHandles.count),
                width,
                density,
                fontScale,
                isRtl ? 1 : 0,
                dark ? 1 : 0,
                PerfFlags.androidNativeTextParity ? 1 : 0,
                outBuf.baseAddress
              )
            }
          }
          if ok != 0 {
            for (k, rowHandle) in offscreenEagerHandles.enumerated() {
              guard outHeights[k] >= 0 else { continue }
              let newH = CGFloat(outHeights[k])
              let oldH = measuredHeightByHandle[rowHandle]
              measuredHeightByHandle[rowHandle] = newH
              if newH > 0 {
                lastMeasuredRowHeight = newH
              }
              if oldH == nil || abs((oldH ?? 0) - newH) > 0.5 {
                anyHeightChanged = true
              }
            }
          }
        }
      }
      if anyHeightChanged, let p = plan {
        let count = p.size
        for idx in 0..<count where idx < itemHeights.count {
          let h = p.itemHandles[idx]
          if h > 0 && !p.placeholders[idx], let cachedH = measuredHeightByHandle[h] {
            itemHeights[idx] = cachedH
            itemMeasured[idx] = true
          }
        }
        recomputeOffsetsAndContentSize()
        updateMountedFrames()
      }
      if !reboundIndices.isEmpty || !offscreenEagerHandles.isEmpty
        || anyPreparedOffscreenHeightChanged
      {
        syncBackgroundSnapshot()
      }
    }

    private func rebindVisibleItem(at index: Int) {
      guard let p = plan, index >= 0, index < p.size else { return }
      let itemHandle = p.itemHandles[index]
      if let existingHost = boundFlatViews[index] {
        if let m = flatSceneMemoAt(plan: p, index: index, reusingScene: existingHost.scene),
          let scene = m.scene
        {
          let prevHeight = itemHeights[index]
          existingHost.bind(scene: scene, params: m.params, layoutCache: layoutCache)
          let newHeight = CGFloat(scene.heightPx)
          itemMeasured[index] = true
          measuredHeightByHandle[itemHandle] = newHeight
          if newHeight > 0 {
            lastMeasuredRowHeight = newHeight
          }
          if abs(newHeight - prevHeight) > 0.5 {
            itemHeights[index] = newHeight
            recomputeOffsetsAndContentSize()
            updateMountedFrames()
          }
          return
        }
        // Item downgraded from flat to SwiftUI fallback.
        unmountTrackedIds(for: index)
        boundFlatViews.removeValue(forKey: index)
        boundFlatByHandle.removeValue(forKey: itemHandle)
        recycleFlatView(existingHost)
      } else if let existingCell = boundFallbackCells[index] {
        let item = p.items[index]
        let prevHeight = itemHeights[index]
        bindFallbackCell(existingCell, item: item)
        let d = CGFloat(density)
        let itemWidth = p.itemSpan(boundsWidth: bounds.width, density: d).width
        let measuredSize = existingCell.controller.sizeThatFits(
          in: CGSize(width: itemWidth, height: .greatestFiniteMagnitude))
        let newHeight = max(0, measuredSize.height.rounded())
        itemMeasured[index] = true
        measuredHeightByHandle[itemHandle] = newHeight
        if abs(newHeight - prevHeight) > 0.5 {
          itemHeights[index] = newHeight
          recomputeOffsetsAndContentSize()
          updateMountedFrames()
        }
        return
      }
      needsVisibleCellUpdate = true
      setNeedsLayout()
    }

    private func contentWidth() -> Int32 {
      guard let p = plan else { return 0 }
      let d = CGFloat(density)
      let w = p.itemSpan(boundsWidth: bounds.width, density: d).width
      return Int32(max(0, w.rounded(.down)))
    }

    private func treeRevision() -> Int64 {
      guard vp != 0 else { return -1 }
      return c_upb_tree_revision(vp)
    }

    private func paramsAt(plan: LazyScrollPlan, index: Int, width: Int32) -> FlatSceneParams {
      FlatSceneParams(
        vp: vp,
        item: plan.itemHandles[index],
        widthPx: width,
        density: density,
        fontScale: fontScale,
        isRtl: isRtl,
        dark: dark
      )
    }

    private func isDowngraded(_ itemHandle: Int64) -> Bool {
      guard vp != 0 else { return false }
      return c_upb_get_flat_downgraded(vp, itemHandle) != 0
    }

    private func isStaticCompose(_ itemHandle: Int64) -> Bool {
      guard vp != 0 else { return false }
      return c_upb_tree_subtree_flat_mode(vp, itemHandle) == FLAT_MODE_COMPOSE
    }

    private func flatSceneMemoAt(
      plan: LazyScrollPlan,
      index: Int,
      reusingScene: FlatScene? = nil
    ) -> FlatSceneMemo? {
      let itemHandle = plan.itemHandles[index]
      guard !forceCompose, actionEnv != nil, itemHandle > 0, !plan.placeholders[index] else {
        return nil
      }
      let width = contentWidth()
      guard width > 0 else {
        listState.flat.noWidth += 1
        return nil
      }
      let params = paramsAt(plan: plan, index: index, width: width)
      let revision = treeRevision()
      guard revision >= 0 else { return nil }
      if let cached = memo[params.item],
        cached.params == params && cached.revision == revision
      {
        listState.flat.memoHits += 1
        return cached
      }
      var scene: FlatScene?
      if isStaticCompose(params.item) {
        listState.flat.staticComposeSkips += 1
        let reasons =
          Int32(bitPattern: c_upb_tree_subtree_flat_reasons(vp, params.item))
          | FlatScene.SCENE_FALLBACK_NOT_FLAT
        listState.flat.recordFallback(reasons)
      } else if isDowngraded(params.item) {
        listState.flat.downgradedSkips += 1
      } else {
        FastTextFontRegistry.ensureInitialized()
        var candidate: FlatScene? = reusingScene
        if candidate == nil || candidate?.nativePtr == 0 {
          candidate = recycledScenes.popLast()
        }
        let prevPtr = candidate?.nativePtr ?? 0
        let newPtr = diffMeta.withUnsafeMutableBufferPointer { metaBuf in
          c_upb_build_and_diff_flat_scene(
            vp,
            params.item,
            width,
            density,
            fontScale,
            isRtl ? 1 : 0,
            dark ? 1 : 0,
            PerfFlags.androidNativeTextParity ? 1 : 0,
            0,
            prevPtr,
            metaBuf.baseAddress
          )
        }
        listState.flat.sceneBuilds += 1
        if newPtr == 0 {
          candidate?.releaseNative()
          listState.flat.recordFallback(c_upb_flat_scene_last_fallback())
          scene = nil
        } else if let existing = candidate, prevPtr != 0 {
          _ = existing.updateFromPreDiffedNative(newPtr, meta: diffMeta)
          scene = existing
        } else {
          scene = FlatScene.createRetainedFromMeta(ptr: newPtr, meta: diffMeta)
        }
      }
      if let s = scene, s.hybridMountCount > 0 && hybridContent == nil {
        listState.flat.noHybridContent += 1
        s.releaseNative()
        scene = nil
      }
      if memo.count >= Self.memoLimit {
        memo.removeAll(keepingCapacity: true)
      }
      let built = FlatSceneMemo(params: params, revision: revision, scene: scene)
      memo[params.item] = built
      return built
    }

    /// Finds the index of `handle` in `handles` (`!placeholders[idx]`), probing `hint`, `hint - 1`,
    /// `hint + 1` in $O(1)$ before scanning.
    @inline(__always)
    private static func findItemIndex(
      handle: Int64,
      hint: Int,
      in handles: [Int64],
      placeholders: [Bool]
    ) -> Int? {
      guard handle > 0 else { return nil }
      let count = handles.count
      if hint >= 0 && hint < count && handles[hint] == handle && !placeholders[hint] {
        return hint
      }
      if hint > 0 && (hint - 1) < count && handles[hint - 1] == handle && !placeholders[hint - 1] {
        return hint - 1
      }
      if (hint + 1) >= 0 && (hint + 1) < count && handles[hint + 1] == handle
        && !placeholders[hint + 1]
      {
        return hint + 1
      }
      for i in 0..<count where handles[i] == handle && !placeholders[i] {
        return i
      }
      return nil
    }

    private func rebuildGeometryAndVisibleCells(preserveExistingMeasurements: Bool) {
      guard let p = plan else {
        unmountAllTrackedIds()
        for (_, v) in boundFlatViews { recycleFlatView(v) }
        boundFlatViews.removeAll()
        boundFlatByHandle.removeAll()
        for (_, c) in boundFallbackCells { recycleFallbackCell(c) }
        boundFallbackCells.removeAll()
        boundFallbackByHandle.removeAll()
        itemHeights = []
        itemYOffsets = []
        itemMeasured = []
        contentSize = .zero
        return
      }

      let count = p.size
      let handles = p.itemHandles
      let placeholders = p.placeholders
      let estimatedH = lastMeasuredRowHeight

      if !preserveExistingMeasurements {
        unmountAllTrackedIds()
        for (_, v) in boundFlatViews { recycleFlatView(v) }
        boundFlatViews.removeAll()
        boundFlatByHandle.removeAll()
        for (_, c) in boundFallbackCells { recycleFallbackCell(c) }
        boundFallbackCells.removeAll()
        boundFallbackByHandle.removeAll()
        itemHeights = [CGFloat](repeating: estimatedH, count: count)
        itemYOffsets = [CGFloat](repeating: 0, count: count)
        itemMeasured = [Bool](repeating: false, count: count)
        let hasCachedHeights = !measuredHeightByHandle.isEmpty
        for idx in 0..<count {
          let h = handles[idx]
          if h <= 0 || placeholders[idx] {
            itemHeights[idx] = 0
            itemMeasured[idx] = true
          } else if hasCachedHeights, let cachedH = measuredHeightByHandle[h] {
            itemHeights[idx] = cachedH
            itemMeasured[idx] = true
          }
        }
      } else {
        var newBoundFlatViews: [Int: FlatHostView] = [:]
        var newBoundFlatByHandle: [Int64: (index: Int, view: FlatHostView)] = [:]
        var newBoundFallbackCells: [Int: FlatFallbackCell] = [:]
        var newBoundFallbackByHandle: [Int64: (index: Int, cell: FlatFallbackCell)] = [:]
        var newTrackedIdsByIndex: [Int: [String]] = [:]

        newBoundFlatViews.reserveCapacity(boundFlatViews.count)
        newBoundFlatByHandle.reserveCapacity(boundFlatViews.count)

        for (oldIdx, view) in boundFlatViews {
          let h = view.params?.item ?? 0
          if let newIdx = Self.findItemIndex(
            handle: h, hint: oldIdx, in: handles, placeholders: placeholders),
            newBoundFlatViews[newIdx] == nil
          {
            newBoundFlatViews[newIdx] = view
            newBoundFlatByHandle[h] = (newIdx, view)
            if !trackedIdsByIndex.isEmpty, let ids = trackedIdsByIndex.removeValue(forKey: oldIdx) {
              newTrackedIdsByIndex[newIdx] = ids
            }
          } else {
            unmountTrackedIds(for: oldIdx)
            if h != 0 {
              memo.removeValue(forKey: h)
              measuredHeightByHandle.removeValue(forKey: h)
            }
            recycleFlatView(view)
          }
        }

        if !boundFallbackCells.isEmpty {
          for (oldIdx, cell) in boundFallbackCells {
            let h = cell.boundHandle
            if let newIdx = Self.findItemIndex(
              handle: h, hint: oldIdx, in: handles, placeholders: placeholders),
              newBoundFlatViews[newIdx] == nil && newBoundFallbackCells[newIdx] == nil
            {
              newBoundFallbackCells[newIdx] = cell
              newBoundFallbackByHandle[h] = (newIdx, cell)
              if !trackedIdsByIndex.isEmpty, let ids = trackedIdsByIndex.removeValue(forKey: oldIdx)
              {
                newTrackedIdsByIndex[newIdx] = ids
              }
            } else {
              unmountTrackedIds(for: oldIdx)
              recycleFallbackCell(cell)
            }
          }
        }

        if !trackedIdsByIndex.isEmpty {
          for (leftoverIdx, _) in Array(trackedIdsByIndex) {
            unmountTrackedIds(for: leftoverIdx)
          }
        }

        boundFlatViews = newBoundFlatViews
        boundFlatByHandle = newBoundFlatByHandle
        boundFallbackCells = newBoundFallbackCells
        boundFallbackByHandle = newBoundFallbackByHandle
        trackedIdsByIndex = newTrackedIdsByIndex

        itemHeights = [CGFloat](repeating: estimatedH, count: count)
        itemYOffsets = [CGFloat](repeating: 0, count: count)
        itemMeasured = [Bool](repeating: false, count: count)
        if measuredHeightByHandle.count > max(count * 2, Self.memoLimit) {
          var trimmed: [Int64: CGFloat] = [:]
          trimmed.reserveCapacity(count)
          for h in handles where h > 0 {
            if let cachedH = measuredHeightByHandle[h] {
              trimmed[h] = cachedH
            }
          }
          measuredHeightByHandle = trimmed
        }
        let hasCachedHeights = !measuredHeightByHandle.isEmpty
        for idx in 0..<count {
          let h = handles[idx]
          if h <= 0 || placeholders[idx] {
            itemHeights[idx] = 0
            itemMeasured[idx] = true
          } else if hasCachedHeights, let cachedH = measuredHeightByHandle[h] {
            itemHeights[idx] = cachedH
            itemMeasured[idx] = true
          }
        }
      }
      _ = measureEagerHeightsIfNeeded(plan: p)
      recomputeOffsetsAndContentSize()
      updateMountedFrames()
      if bounds.width > 0 && !isPerformingLayoutPass {
        updateVisibleCells()
      } else {
        needsVisibleCellUpdate = true
        setNeedsLayout()
      }
    }

    /// When `isEagerNonVirtualized` is `true`, measures all unmeasured non-placeholder row heights
    /// in a single native batch call (`c_upb_measure_eager_row_heights`) so `contentSize` and all
    /// `itemYOffsets` are exact without building 1,000 `FlatScene` objects.
    @discardableResult
    private func measureEagerHeightsIfNeeded(plan p: LazyScrollPlan) -> Bool {
      guard isEagerNonVirtualized, vp != 0 else { return false }
      let width = contentWidth()
      guard width > 0 else { return false }
      let count = min(p.size, itemMeasured.count)
      guard count > 0 else { return false }
      var unmeasuredIndices: [Int] = []
      var unmeasuredHandles: [Int64] = []
      for idx in 0..<count
      where !itemMeasured[idx] && p.itemHandles[idx] > 0 && !p.placeholders[idx] {
        unmeasuredIndices.append(idx)
        unmeasuredHandles.append(p.itemHandles[idx])
      }
      guard !unmeasuredHandles.isEmpty else { return false }
      FastTextFontRegistry.ensureInitialized()
      var outHeights = [Int32](repeating: 0, count: unmeasuredHandles.count)
      let ok = unmeasuredHandles.withUnsafeBufferPointer { hBuf in
        outHeights.withUnsafeMutableBufferPointer { outBuf in
          c_upb_measure_eager_row_heights(
            vp,
            hBuf.baseAddress,
            Int32(unmeasuredHandles.count),
            width,
            density,
            fontScale,
            isRtl ? 1 : 0,
            dark ? 1 : 0,
            PerfFlags.androidNativeTextParity ? 1 : 0,
            outBuf.baseAddress
          )
        }
      }
      guard ok != 0 else { return false }
      for (k, idx) in unmeasuredIndices.enumerated() {
        guard outHeights[k] >= 0 else { continue }
        let h = CGFloat(outHeights[k])
        let handle = unmeasuredHandles[k]
        itemHeights[idx] = h
        itemMeasured[idx] = true
        measuredHeightByHandle[handle] = h
        if h > 0 {
          lastMeasuredRowHeight = h
        }
      }
      return true
    }

    private func recomputeOffsetsAndContentSize() {
      guard let p = plan else {
        contentSize = .zero
        return
      }
      let d = CGFloat(density)
      var y = p.padding.top * d
      let spacing = p.spacing * d
      let count = p.size
      let adjustments = p.topAdjustments
      var hasPreviousNonEmptyItem = false
      for i in 0..<count {
        let topAdjustment = adjustments[i] * d
        let h = itemHeights[i]
        if h > 0 {
          if hasPreviousNonEmptyItem {
            y += max(0, spacing + topAdjustment)
          } else if topAdjustment > 0 {
            y += topAdjustment
          }
          itemYOffsets[i] = y
          y += h
          hasPreviousNonEmptyItem = true
        } else {
          itemYOffsets[i] = y
        }
      }
      y += p.padding.bottom * d
      let totalHeight = max(0, y)
      if abs(contentSize.width - bounds.width) > 0.5 || abs(contentSize.height - totalHeight) > 0.5
      {
        contentSize = CGSize(width: bounds.width, height: totalHeight)
      }
    }

    private func updateMountedFrames() {
      guard let p = plan else { return }
      let d = CGFloat(density)
      let (x, w) = p.itemSpan(boundsWidth: bounds.width, density: d)
      for (idx, view) in boundFlatViews where idx < itemYOffsets.count {
        view.frame = CGRect(x: x, y: itemYOffsets[idx], width: w, height: itemHeights[idx])
      }
      for (idx, cell) in boundFallbackCells where idx < itemYOffsets.count {
        cell.view.frame = CGRect(x: x, y: itemYOffsets[idx], width: w, height: itemHeights[idx])
      }
    }

    override func layoutSubviews() {
      super.layoutSubviews()
      guard !isPerformingLayoutPass else { return }
      let w = bounds.width
      let h = bounds.height
      guard w > 0 else { return }
      if lastLayoutWidth != 0 && abs(lastLayoutWidth - w) > 0.5 {
        lastLayoutWidth = w
        lastLayoutHeight = h
        syncBackgroundSnapshot()
        refreshFlatItems(force: true)
        return
      }
      let widthInitialized = (lastLayoutWidth == 0)
      lastLayoutWidth = w
      if abs(lastLayoutHeight - h) > 0.5 {
        lastLayoutHeight = h
        needsVisibleCellUpdate = true
      }
      if widthInitialized {
        syncBackgroundSnapshot()
      }
      if itemHeights.count != (plan?.size ?? 0) {
        rebuildGeometryAndVisibleCells(preserveExistingMeasurements: true)
        return
      }
      let measuredEager = plan.map { measureEagerHeightsIfNeeded(plan: $0) } ?? false
      if measuredEager || abs(contentSize.width - w) > 0.5 {
        recomputeOffsetsAndContentSize()
        if measuredEager {
          updateMountedFrames()
          syncBackgroundSnapshot()
        }
        needsVisibleCellUpdate = true
      }
      if needsVisibleCellUpdate
        || (boundFlatViews.isEmpty && boundFallbackCells.isEmpty && (plan?.size ?? 0) > 0)
      {
        updateVisibleCells()
      }
    }

    private func updateVisibleCells() {
      needsVisibleCellUpdate = false
      guard let p = plan else { return }
      let count = p.size
      guard count > 0, bounds.width > 0 else {
        syncListState(firstVisible: 0, lastVisible: -1)
        return
      }
      isPerformingLayoutPass = true
      defer { isPerformingLayoutPass = false }

      let viewTop = contentOffset.y
      let viewBottom = viewTop + max(bounds.height, 1)
      let mountTop = viewTop - Self.overscanPoints
      let mountBottom = viewBottom + Self.overscanPoints
      var didChangeMounts = false

      // Recycle any currently mounted cells that are now outside `[mountTop, mountBottom)`.
      for (idx, view) in Array(boundFlatViews) {
        if idx >= count
          || itemYOffsets[idx] + itemHeights[idx] <= mountTop
          || itemYOffsets[idx] >= mountBottom
        {
          unmountTrackedIds(for: idx)
          boundFlatViews.removeValue(forKey: idx)
          boundFlatByHandle.removeValue(forKey: view.params?.item ?? 0)
          recycleFlatView(view)
          didChangeMounts = true
        }
      }
      if !boundFallbackCells.isEmpty {
        for (idx, cell) in Array(boundFallbackCells) {
          if idx >= count
            || itemYOffsets[idx] + itemHeights[idx] <= mountTop
            || itemYOffsets[idx] >= mountBottom
          {
            unmountTrackedIds(for: idx)
            boundFallbackCells.removeValue(forKey: idx)
            boundFallbackByHandle.removeValue(forKey: cell.boundHandle)
            recycleFallbackCell(cell)
            didChangeMounts = true
          }
        }
      }

      let d = CGFloat(density)
      let (itemX, itemWidth) = p.itemSpan(boundsWidth: bounds.width, density: d)
      let handles = p.itemHandles
      let placeholders = p.placeholders
      let adjustments = p.topAdjustments
      let spacing = p.spacing * d
      var heightsChanged = false
      var newlyMountedIndices: [Int] = []

      var runningY = p.padding.top * d
      var hasPrevNonEmpty = false
      var i = 0
      while i < count {
        let topAdjustment = adjustments[i] * d
        var y = runningY
        if itemHeights[i] > 0 {
          if hasPrevNonEmpty {
            y += max(0, spacing + topAdjustment)
          } else if topAdjustment > 0 {
            y += topAdjustment
          }
        }
        itemYOffsets[i] = y
        if y >= mountBottom {
          // Beyond the mount window; stop realizing new items until scroll advances.
          break
        }
        let handle = handles[i]
        if handle <= 0 || placeholders[i] {
          if !itemMeasured[i] {
            itemHeights[i] = 0
            itemMeasured[i] = true
            heightsChanged = true
          }
          i += 1
          continue
        }

        // If this item is not mounted yet and intersects `[mountTop, mountBottom)`, mount it now.
        if boundFlatViews[i] == nil && boundFallbackCells[i] == nil {
          let currentBottom = y + itemHeights[i]
          if currentBottom > mountTop && y < mountBottom {
            let prevH = itemHeights[i]
            mountCell(at: i, plan: p, itemX: itemX, itemWidth: itemWidth)
            newlyMountedIndices.append(i)
            didChangeMounts = true
            if abs(itemHeights[i] - prevH) > 0.5 {
              heightsChanged = true
            }
          }
        }
        let finalH = itemHeights[i]
        if finalH > 0 {
          runningY = y + finalH
          hasPrevNonEmpty = true
        } else {
          runningY = y
        }
        i += 1
      }

      if heightsChanged {
        // Update any remaining unmeasured items with the newly discovered row height estimate.
        let estH = lastMeasuredRowHeight
        for j in i..<count where !itemMeasured[j] && handles[j] > 0 && !placeholders[j] {
          itemHeights[j] = estH
        }
        recomputeOffsetsAndContentSize()
        updateMountedFrames()
      }

      // Compute visible range `[firstVisible, lastVisible]` against `[viewTop, viewBottom]`.
      var firstVisible = -1
      var lastVisible = -1
      for idx in 0..<count {
        let top = itemYOffsets[idx]
        let bottom = top + itemHeights[idx]
        if bottom > viewTop && top < viewBottom {
          if firstVisible == -1 { firstVisible = idx }
          lastVisible = idx
        } else if firstVisible != -1 && top >= viewBottom {
          break
        }
      }
      syncListState(
        firstVisible: max(0, firstVisible),
        lastVisible: lastVisible,
        didChangeMounts: didChangeMounts
      )
      schedulePrefetch(firstVisible: firstVisible, lastVisible: lastVisible)

      if !newlyMountedIndices.isEmpty, hasPendingRepeaters || tracker != nil,
        let onItemAppearedForWindow
      {
        let maxIdx = newlyMountedIndices.max() ?? 0
        onItemAppearedForWindow(maxIdx, handles)
      }
      if lastVisible >= 0,
        let endIdx = lazyScrollEndIndex(
          itemCount: count, isVirtualized: isVirtualized, threshold: endThreshold),
        lastVisible >= endIdx,
        lastEndTriggeredCount != count
      {
        lastEndTriggeredCount = count
        onEndReached?()
      }
    }

    private func mountCell(
      at index: Int,
      plan: LazyScrollPlan,
      itemX: CGFloat,
      itemWidth: CGFloat
    ) {
      let itemHandle = plan.itemHandles[index]
      if let m = flatSceneMemoAt(plan: plan, index: index), let scene = m.scene, let env = actionEnv
      {
        let host = acquireFlatView(env: env)
        host.tracker = tracker
        host.useDirectHybridRender = useDirectHybridRender
        host.bind(scene: scene, params: m.params, layoutCache: layoutCache)
        let h = CGFloat(scene.heightPx)
        itemHeights[index] = h
        itemMeasured[index] = true
        measuredHeightByHandle[itemHandle] = h
        if h > 0 {
          lastMeasuredRowHeight = h
        }
        host.frame = CGRect(x: itemX, y: itemYOffsets[index], width: itemWidth, height: h)
        host.isHidden = false
        if host.superview !== self {
          addSubview(host)
        }
        boundFlatViews[index] = host
        boundFlatByHandle[m.params.item] = (index, host)
        mountTrackedIds(for: index, handle: itemHandle)
        listState.flat.flatBinds += 1
        let mode = scene.hybridMountCount > 0 ? Int(FLAT_MODE_HYBRID) : Int(FLAT_MODE_PURE)
        listState.modeCounts[mode] += 1
        return
      }

      // Fallback to pooled SwiftUI hosting cell.
      let item = plan.items[index]
      let cell = acquireFallbackCell()
      bindFallbackCell(cell, item: item)
      if cell.view.superview !== self {
        addSubview(cell.view)
      }
      let measuredSize = cell.controller.sizeThatFits(
        in: CGSize(width: itemWidth, height: .greatestFiniteMagnitude))
      let h = max(0, measuredSize.height.rounded())
      itemHeights[index] = h
      itemMeasured[index] = true
      measuredHeightByHandle[itemHandle] = h
      cell.view.frame = CGRect(x: itemX, y: itemYOffsets[index], width: itemWidth, height: h)
      cell.view.isHidden = false
      boundFallbackCells[index] = cell
      boundFallbackByHandle[itemHandle] = (index, cell)
      listState.flat.composeBinds += 1
      let rawMode = Int(c_upb_tree_subtree_flat_mode(vp, itemHandle))
      let bucket = (rawMode >= 0 && rawMode <= 2) ? rawMode : 3
      listState.modeCounts[bucket] += 1
    }

    private func bindFallbackCell(_ cell: FlatFallbackCell, item: LazyScrollItem) {
      let itemHandle = item.node.handle
      cell.boundHandle = itemHandle
      if !useDirectFallbackRender, let builder = itemFallbackBuilder {
        cell.model.customContent = builder(item, vp)
        cell.model.binding = nil
      } else if let env = actionEnv {
        tracker?.markLazyItemRealized(itemHandle)
        let redrawGen = tracker?.lazyItemRedrawGeneration(for: itemHandle) ?? 0
        cell.model.actionEnv = env
        cell.model.tracker = tracker
        cell.model.customContent = nil
        let nextBinding = FlatFallbackCell.Binding(
          handle: itemHandle,
          parentType: item.parentType,
          parentDirection: item.parentDirection,
          parentHandle: item.parent.handle,
          siblingIndex: item.rendersSiblingIndex ? item.siblingIndex : nil,
          vp: vp,
          redrawGeneration: redrawGen,
          revision: treeRevision(),
          item: item
        )
        if cell.model.binding != nextBinding {
          cell.model.binding = nextBinding
        }
      } else {
        cell.model.customContent = itemFallbackBuilder?(item, vp)
        cell.model.binding = nil
      }
    }

    private func acquireFlatView(env: FlatActionEnv) -> FlatHostView {
      if let view = flatCellPool.popLast() {
        return view
      }
      return FlatHostView(
        env: env,
        hybridPool: hybridPool,
        useDirectHybridRender: useDirectHybridRender
      ) { [weak self] in
        self?.hybridContent
      }
    }

    private func recycleFlatView(_ view: FlatHostView) {
      let oldItem = view.params?.item ?? 0
      let oldScene = view.scene
      if flatCellPool.count < Self.maxCellPoolSize {
        view.onRecycled()
        view.isHidden = true
        flatCellPool.append(view)
      } else {
        view.unbind()
        view.isHidden = true
        view.removeFromSuperview()
      }
      if let s = oldScene,
        s.nativePtr != 0,
        memo[oldItem]?.scene !== s,
        recycledScenes.count < Self.maxCellPoolSize
      {
        recycledScenes.append(s)
      }
    }

    private func acquireFallbackCell() -> FlatFallbackCell {
      if let cell = fallbackCellPool.popLast() {
        return cell
      }
      return FlatFallbackCell()
    }

    private func recycleFallbackCell(_ cell: FlatFallbackCell) {
      if fallbackCellPool.count < Self.maxCellPoolSize {
        cell.onRecycled()
        fallbackCellPool.append(cell)
      } else {
        cell.unbind()
      }
    }

    private func syncListState(
      firstVisible: Int,
      lastVisible: Int,
      didChangeMounts: Bool = false
    ) {
      let count = plan?.size ?? 0
      listState.totalItemsCount = count
      listState.layoutViewportHeight = Int(bounds.height.rounded())
      listState.firstVisibleItemIndex = firstVisible
      listState.lastVisibleItemIndex = lastVisible
      if firstVisible >= 0 && firstVisible < itemYOffsets.count {
        listState.firstVisibleItemScrollOffset = Int(
          max(0, contentOffset.y - itemYOffsets[firstVisible]).rounded())
      } else {
        listState.firstVisibleItemScrollOffset = 0
      }
      let maxY = max(0, contentSize.height - bounds.height)
      listState.canScrollBackward = contentOffset.y > 0.5
      listState.canScrollForward = contentOffset.y < maxY - 0.5
      let clampedFirst = max(0, firstVisible)
      let clampedLast = max(12, lastVisible)
      if didChangeMounts || bgSnapshot.firstVisible != clampedFirst
        || bgSnapshot.lastVisible != clampedLast
      {
        preparedLock.lock()
        bgSnapshot.firstVisible = clampedFirst
        bgSnapshot.lastVisible = clampedLast
        if didChangeMounts {
          bgSnapshot.measuredHeights = measuredHeightByHandle
          bgSnapshot.mountedFlatByHandle = boundFlatByHandle
        }
        preparedLock.unlock()
      }
    }

    private func invalidatePrefetchWindow() {
      lastPrefetchFirst = -1
      lastPrefetchLast = -1
    }

    private func schedulePrefetch(firstVisible: Int, lastVisible: Int) {
      guard FlatScenePrefetcher.enabled, actionEnv != nil, let p = plan else { return }
      let width = contentWidth()
      guard width > 0, p.size > 0, firstVisible >= 0, lastVisible >= 0 else { return }
      if firstVisible == lastPrefetchFirst
        && lastVisible == lastPrefetchLast
        && scrollDirection == lastPrefetchDir
        && width == lastPrefetchWidth
      {
        return
      }
      lastPrefetchFirst = firstVisible
      lastPrefetchLast = lastVisible
      lastPrefetchDir = scrollDirection
      lastPrefetchWidth = width
      let revision = treeRevision()
      guard revision >= 0 else { return }

      let isFastFling = isDecelerating && bounds.height > 0 && abs(lastScrollDy) > bounds.height
      let shouldPrefetchImages = FlatScenePrefetcher.imagePrefetchEnabled && !isFastFling
      imagePrefetchDeferred = isFastFling && FlatScenePrefetcher.imagePrefetchEnabled

      let ahead = hasScrolled ? FlatScenePrefetcher.AHEAD : FlatScenePrefetcher.INITIAL_AHEAD
      var work: [FlatSceneParams] = []
      var memoUrls: [String] = []
      var i = scrollDirection >= 0 ? (lastVisible + 1) : (firstVisible - 1)
      var inspected = 0
      while inspected < ahead && i >= 0 && i < p.size {
        if p.itemHandles[i] > 0 && !p.placeholders[i] {
          inspected += 1
          let params = paramsAt(plan: p, index: i, width: width)
          let m = memo[params.item]
          let needsPrefetch =
            (m == nil || m?.params != params || m?.revision != revision)
            && !isStaticCompose(params.item)
            && !isDowngraded(params.item)
          if needsPrefetch {
            work.append(params)
          } else if shouldPrefetchImages,
            let m,
            m.params == params,
            m.revision == revision,
            let scene = m.scene,
            scene.stringsSize > 0
          {
            FlatImageLoader.collectSceneImageUrls(
              scene: scene,
              into: &memoUrls,
              limit: FlatScenePrefetcher.maxUrlsPerWindow
            )
          }
        }
        i += (scrollDirection >= 0) ? 1 : -1
      }
      guard !work.isEmpty || (shouldPrefetchImages && !memoUrls.isEmpty) else {
        if !shouldPrefetchImages {
          prefetcher?.clearPending()
        }
        return
      }
      let pf =
        prefetcher
        ?? {
          let created = FlatScenePrefetcher()
          prefetcher = created
          return created
        }()
      pf.request(work, prefetchImages: shouldPrefetchImages, seedImageUrls: memoUrls)
    }

    // MARK: - UIScrollViewDelegate & Programmatic Scrolling

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
      let dy = scrollView.contentOffset.y - lastScrollOffsetY
      lastScrollOffsetY = scrollView.contentOffset.y
      lastScrollDy = dy
      if abs(dy) > 0.5 {
        let newDir = dy > 0 ? 1 : -1
        if newDir != scrollDirection {
          scrollDirection = newDir
        }
        if !hasScrolled {
          hasScrolled = true
          invalidatePrefetchWindow()
        }
      }
      updateVisibleCells()
    }

    func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
      resumeDeferredImagePrefetch()
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
      if !decelerate {
        resumeDeferredImagePrefetch()
      }
    }

    private func resumeDeferredImagePrefetch() {
      lastScrollDy = 0
      guard imagePrefetchDeferred else { return }
      imagePrefetchDeferred = false
      invalidatePrefetchWindow()
      updateVisibleCells()
    }

    func scrollToItem(
      index: Int,
      scrollOffset: CGFloat = 0,
      anchor: UnitPoint? = nil,
      animated: Bool = false
    ) {
      guard let p = plan, index >= 0, index < p.size else { return }
      // Ensure items up to `index` have accurate heights when jumping forward.
      let width = contentWidth()
      if width > 0 {
        var changed = false
        for i in 0...index where !itemMeasured[i] && p.itemHandles[i] > 0 && !p.placeholders[i] {
          if let m = flatSceneMemoAt(plan: p, index: i), let scene = m.scene {
            let h = CGFloat(scene.heightPx)
            itemHeights[i] = h
            itemMeasured[i] = true
            measuredHeightByHandle[p.itemHandles[i]] = h
            if h > 0 {
              lastMeasuredRowHeight = h
            }
            changed = true
          }
        }
        if changed {
          recomputeOffsetsAndContentSize()
        }
      }
      let itemTop = itemYOffsets[index]
      let itemH = itemHeights[index]
      let rawTargetY: CGFloat
      if let anchor {
        if anchor.y >= 0.9 {
          rawTargetY = itemTop + itemH - bounds.height + scrollOffset
        } else if anchor.y >= 0.4 {
          rawTargetY = itemTop + (itemH - bounds.height) * 0.5 + scrollOffset
        } else {
          rawTargetY = itemTop + scrollOffset
        }
      } else {
        rawTargetY = itemTop + scrollOffset
      }
      let maxY = max(0, contentSize.height - bounds.height)
      let targetY = min(max(0, rawTargetY), maxY)
      let shouldAnimate =
        animated && UIView.areAnimationsEnabled && !UIAccessibility.isReduceMotionEnabled
      setContentOffset(CGPoint(x: 0, y: targetY), animated: shouldAnimate)
      updateVisibleCells()
    }

    func scrollToNodeId(_ targetId: String, anchor: UnitPoint? = nil, animated: Bool = false) {
      guard let p = plan, !targetId.isEmpty else { return }
      let shouldAnimate =
        animated && UIView.areAnimationsEnabled && !UIAccessibility.isReduceMotionEnabled
      if targetId == "__aether_scroll_top_sentinel__" || p.anchorIds.contains(targetId) {
        setContentOffset(.zero, animated: shouldAnimate)
        updateVisibleCells()
        return
      }
      if let idx = p.items.firstIndex(where: { $0.id == targetId || $0.node.id(vp: vp) == targetId }
      ) {
        scrollToItem(index: idx, anchor: anchor, animated: animated)
        return
      }
      // Check if `targetId` is a descendant of one of `p.itemHandles`.
      let targetNode = upbFindById(vp: vp, id: targetId)
      guard targetNode.isValid else { return }
      var handleToIndex: [Int64: Int] = [:]
      handleToIndex.reserveCapacity(p.size)
      for (idx, h) in p.itemHandles.enumerated() {
        handleToIndex[h] = idx
      }
      var cur = targetNode.handle
      var depth = 0
      while cur != -1 && cur != 0 && depth < Self.maxAncestorWalk {
        if let idx = handleToIndex[cur] {
          scrollToItem(index: idx, anchor: anchor, animated: animated)
          return
        }
        cur = c_upb_tree_parent(vp, cur)
        depth += 1
      }
    }

    /// Releases all pooled resources, node listeners, and scroll registrations.
    func release() {
      clearPreparedUpdate()
      unmountAllTrackedIds()
      if let token = trackerInvalidationToken, let t = tracker {
        t.removeFlatInvalidationHandler(token)
      }
      trackerInvalidationToken = nil
      tracker = nil
      unregisterScrollTargets()
      onRefreshAction = nil
      scrollNodeHandle = 0
      if let rc = refreshControl {
        rc.endRefreshing()
        refreshControl = nil
      }
      lastScrollDy = 0
      imagePrefetchDeferred = false
      invalidatePrefetchWindow()
      prefetcher?.release()
      prefetcher = nil
      if let token = nodeListenerToken, let vs = viewportState {
        vs.removeNodeChangeListener(token)
      }
      nodeListenerToken = nil
      viewportState = nil
      for (_, view) in boundFlatViews {
        view.unbind()
        view.removeFromSuperview()
      }
      boundFlatViews.removeAll()
      boundFlatByHandle.removeAll()
      for view in flatCellPool {
        view.unbind()
        view.removeFromSuperview()
      }
      flatCellPool.removeAll()
      for (_, cell) in boundFallbackCells {
        cell.unbind()
      }
      boundFallbackCells.removeAll()
      boundFallbackByHandle.removeAll()
      for cell in fallbackCellPool {
        cell.unbind()
      }
      fallbackCellPool.removeAll()
      var batchPtrs: [Int64] = []
      batchPtrs.reserveCapacity(memo.count + recycledScenes.count)
      for (_, m) in memo {
        if let s = m.scene, s.nativePtr != 0 {
          batchPtrs.append(s.nativePtr)
          s.nativePtr = 0
        }
      }
      memo.removeAll()
      for s in recycledScenes {
        if s.nativePtr != 0 {
          batchPtrs.append(s.nativePtr)
          s.nativePtr = 0
        }
      }
      recycledScenes.removeAll()
      NativeReaper.releaseFlatScenes(batchPtrs)
      measuredHeightByHandle.removeAll()
      hybridPool.releaseAll()
      if listState.view === self {
        listState.view = nil
      }
    }

    override var accessibilityElements: [Any]? {
      get {
        guard let count = plan?.size, count > 0 else { return nil }
        var list: [Any] = []
        for i in 0..<count {
          if let flatView = boundFlatViews[i], !flatView.isHidden {
            list.append(flatView)
          } else if let cell = boundFallbackCells[i], !cell.view.isHidden {
            if let env = actionEnv, cell.boundHandle != 0 {
              cell.a11yElements = FlatNodeActions.subtreeAccessibilityElements(
                vp: vp,
                rootHandle: cell.boundHandle,
                env: env,
                hostView: cell.view
              )
              list.append(contentsOf: cell.a11yElements)
            }
            list.append(cell.view)
          }
        }
        return list
      }
      set {}
    }
  }

  /// SwiftUI `UIViewRepresentable` wrapper that mounts a `FlatScrollView` inside `LazyScrollContent`
  /// when `flatCanvasQualifies(plan:vp:)` is `true`.
  internal struct FlatScrollViewRepresentable: UIViewRepresentable {
    let plan: LazyScrollPlan
    let scroll: UpbNode
    let context: SwiftUIComponentContext
    let scrollKey: String
    let showsIndicators: Bool
    let isVirtualized: Bool
    let endThreshold: Double
    let triggerScrollEnd: () -> Void
    let onItemAppeared: (Int, [Int64]) -> Void

    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @Environment(\.layoutDirection) private var layoutDirection
    @Environment(\.nodeInvalidation) private var tracker

    func makeUIView(context uiContext: Context) -> FlatScrollView {
      let view = FlatScrollView()
      configure(view)
      return view
    }

    func updateUIView(_ uiView: FlatScrollView, context uiContext: Context) {
      configure(uiView)
    }

    static func dismantleUIView(_ uiView: FlatScrollView, coordinator: ()) {
      uiView.release()
    }

    private static func dynamicTypeSizeScale(_ size: DynamicTypeSize) -> CGFloat {
      switch size {
      case .xSmall: return 0.85
      case .small: return 0.90
      case .medium: return 0.95
      case .large: return 1.00
      case .xLarge: return 1.10
      case .xxLarge: return 1.20
      case .xxxLarge: return 1.35
      case .accessibility1: return 1.60
      case .accessibility2: return 1.90
      case .accessibility3: return 2.35
      case .accessibility4: return 2.75
      case .accessibility5: return 3.10
      @unknown default: return 1.00
      }
    }

    private func configure(_ uiView: FlatScrollView) {
      let vp = context.vp
      let nodeId = scroll.id(vp: vp)
      let viewportId = String(describing: ObjectIdentifier(context.stateStore))
      let isDark =
        (colorScheme == .dark)
        || (context.stateStore.getState(key: "sys.theme") == "dark")
      let isRtl =
        (layoutDirection == .rightToLeft)
        || (context.stateStore.getState(key: "sys.dir") == "rtl")
      let fontScale = Float(Self.dynamicTypeSizeScale(dynamicTypeSize))

      uiView.tracker = tracker
      uiView.showsVerticalScrollIndicator = showsIndicators
      let disableNested = scroll.disableNestedScrollVal(vp: vp)
      let overscrollMode = scroll.scrollOverscrollModeVal(vp: vp)
      switch overscrollMode {
      case 1:
        uiView.bounces = false
      case 2:
        uiView.bounces = true
        uiView.alwaysBounceVertical = false
      case 3:
        uiView.bounces = true
        uiView.alwaysBounceVertical = true
      default:
        uiView.bounces = !disableNested
      }
      if scroll.hasSafeAreaScrollInsets(vp: vp) {
        uiView.contentInsetAdjustmentBehavior =
          scroll.safeAreaScrollInsetsVal(vp: vp) ? .always : .never
      }
      let initX = CGFloat(scroll.initialScrollXVal(vp: vp) ?? 0)
      let initY = CGFloat(scroll.initialScrollYVal(vp: vp) ?? 0)
      if (initX > 0 || initY > 0) && uiView.contentOffset == .zero {
        uiView.contentOffset = CGPoint(x: initX, y: initY)
      }
      uiView.isVirtualized = isVirtualized
      uiView.endThreshold = endThreshold
      uiView.onEndReached = triggerScrollEnd
      uiView.onItemAppearedForWindow = onItemAppeared

      let actionEnv = FlatActionEnv(
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        layoutCache: context.layoutCache,
        navigationListener: context.navigationListener,
        activeNamespace: context.activeNamespace,
        routeTrust: context.resolvedTrust,
        actionScheduler: context.scheduler,
        parentInert: scroll.inertVal(vp: vp),
        renderEnv: context.renderEnv
      )
      let ctx = self.context
      let tracker = self.tracker
      let hybrid: FlatHybridContent = { handle, parentHandle, _ in
        AnyView(
          RenderSwiftUINode(
            node: UpbNode(handle: handle),
            viewportState: ctx.viewportState,
            stateStore: ctx.stateStore,
            navigationListener: ctx.navigationListener,
            parent: parentHandle != 0 && parentHandle != -1 ? UpbNode(handle: parentHandle) : nil,
            renderEnv: ctx.renderEnv
          )
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, ctx.resolvedTrust)
        )
      }
      let fallback: (LazyScrollItem, Int64) -> AnyView = { item, _ in
        let handle = item.node.handle
        tracker.markLazyItemRealized(handle)
        return AnyView(
          RenderSwiftUINode(
            node: item.node,
            viewportState: ctx.viewportState,
            stateStore: ctx.stateStore,
            navigationListener: ctx.navigationListener,
            parentType: item.parentType,
            parentDirection: item.parentDirection,
            parent: item.parent,
            siblingIndex: item.rendersSiblingIndex ? item.siblingIndex : nil,
            renderEnv: ctx.renderEnv?.withSubtreeRedraw(
              generation: tracker.lazyItemRedrawGeneration(for: handle))
          )
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, ctx.resolvedTrust)
        )
      }

      uiView.registerScrollTargets(
        nodeId: nodeId,
        scrollKey: scrollKey,
        viewportId: viewportId,
        stateStore: context.stateStore,
        scrollNode: scroll,
        vp: vp
      )
      uiView.setEnvironment(
        viewportState: context.viewportState,
        density: 1.0,
        fontScale: fontScale,
        isRtl: isRtl,
        dark: isDark,
        actionEnv: actionEnv,
        hybridContent: hybrid,
        itemFallbackBuilder: fallback,
        layoutCache: context.layoutCache,
        useDirectHybridRender: true,
        useDirectFallbackRender: true
      )
      uiView.configurePullToRefresh(node: scroll, vp: vp, nodeId: nodeId)
      uiView.submit(plan: plan, vp: vp)
    }
  }
#endif
