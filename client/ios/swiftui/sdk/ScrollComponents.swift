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

import os
import AVFoundation
import AVKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// --- Viewport Smooth Scrolling Registry ---
public final class ScrollProxyRegistry: @unchecked Sendable {
  public static let shared = ScrollProxyRegistry()
  private init() {}
  private var proxies: [String: ScrollViewProxy] = [:]
  #if canImport(UIKit)
    private var scrollViews: [String: Weak<UIScrollView>] = [:]
    private var flatScrollViews: [String: Weak<FlatScrollView>] = [:]
  #elseif canImport(AppKit)
    private var scrollViews: [String: Weak<NSScrollView>] = [:]
  #endif
  private var listeners: [String: [(String, UnitPoint?, Bool) -> Void]] = [:]
  /// Per registered proxy, what lets `scrollTo` reach a windowed-repeater row that is not
  /// mounted yet (`ScrollTargetResolver`). Guarded by `lock`.
  private var resolvers: [String: ScrollTargetResolver] = [:]
  /// Per node id, the token of the registration that holds it
  /// (`register(nodeId:proxy:resolver:)`). Guarded by `lock`.
  private var registrationTokens: [String: Int] = [:]
  private var nextRegistrationToken = 0
  private let lock = NSLock()

  public func register(nodeId: String, proxy: ScrollViewProxy) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    proxies[nodeId] = proxy
    resolvers.removeValue(forKey: nodeId)
    registrationTokens.removeValue(forKey: nodeId)
  }

  /// `register(nodeId:proxy:)` for a scroll view that can mount a row a `scrollTo` names
  /// before scrolling to it. Returns a token for `unregister(nodeId:token:)`.
  @discardableResult
  func register(nodeId: String, proxy: ScrollViewProxy, resolver: ScrollTargetResolver) -> Int {
    guard !nodeId.isEmpty else { return -1 }
    lock.lock()
    defer { lock.unlock() }
    proxies[nodeId] = proxy
    resolvers[nodeId] = resolver
    nextRegistrationToken &+= 1
    registrationTokens[nodeId] = nextRegistrationToken
    return nextRegistrationToken
  }

  /// Removes `nodeId`'s registration if it is still the one `token` names. SwiftUI may appear
  /// a scroll view's replacement (the next screen's, with the same id) before it disappears the
  /// old one, whose removal must not take the new registration with it.
  func unregister(nodeId: String, token: Int) {
    lock.lock()
    defer { lock.unlock() }
    guard registrationTokens[nodeId] == token else { return }
    registrationTokens.removeValue(forKey: nodeId)
    proxies.removeValue(forKey: nodeId)
    resolvers.removeValue(forKey: nodeId)
    #if canImport(UIKit) || canImport(AppKit)
      scrollViews.removeValue(forKey: nodeId)
    #endif
  }

  #if canImport(UIKit)
    public func register(nodeId: String, scrollView: UIScrollView) {
      guard !nodeId.isEmpty else { return }
      lock.lock()
      defer { lock.unlock() }
      scrollViews[nodeId] = Weak(scrollView)
    }

    internal func registerFlatScrollView(
      scrollKey: String, nodeId: String, scrollView: FlatScrollView
    ) {
      lock.lock()
      defer { lock.unlock() }
      if !scrollKey.isEmpty {
        flatScrollViews[scrollKey] = Weak(scrollView)
      }
      if !nodeId.isEmpty {
        scrollViews[nodeId] = Weak(scrollView)
      }
    }

    internal func unregisterFlatScrollView(
      scrollKey: String, nodeId: String, scrollView: FlatScrollView
    ) {
      lock.lock()
      defer { lock.unlock() }
      if !scrollKey.isEmpty, flatScrollViews[scrollKey]?.value === scrollView {
        flatScrollViews.removeValue(forKey: scrollKey)
      }
      if !nodeId.isEmpty, scrollViews[nodeId]?.value === scrollView {
        scrollViews.removeValue(forKey: nodeId)
      }
    }
  #elseif canImport(AppKit)
    public func register(nodeId: String, scrollView: NSScrollView) {
      guard !nodeId.isEmpty else { return }
      lock.lock()
      defer { lock.unlock() }
      scrollViews[nodeId] = Weak(scrollView)
    }
  #endif

  internal func scrollFlatViewsTo(
    _ targetNodeID: String, anchor: UnitPoint, animated: Bool
  ) {
    #if canImport(UIKit)
      lock.lock()
      let views = flatScrollViews.values.compactMap { $0.value }
      lock.unlock()
      guard !views.isEmpty else { return }
      if Thread.isMainThread {
        MainActor.assumeIsolated {
          for view in views {
            view.scrollToNodeId(targetNodeID, anchor: anchor, animated: animated)
          }
        }
      } else {
        DispatchQueue.main.async {
          for view in views {
            view.scrollToNodeId(targetNodeID, anchor: anchor, animated: animated)
          }
        }
      }
    #endif
  }

  public func unregister(nodeId: String) {
    lock.lock()
    defer { lock.unlock() }
    proxies.removeValue(forKey: nodeId)
    resolvers.removeValue(forKey: nodeId)
    registrationTokens.removeValue(forKey: nodeId)
    #if canImport(UIKit) || canImport(AppKit)
      scrollViews.removeValue(forKey: nodeId)
    #endif
  }

  public func proxy(for nodeId: String) -> ScrollViewProxy? {
    lock.lock()
    defer { lock.unlock() }
    return proxies[nodeId]
  }

  #if canImport(UIKit)
    public func scrollView(for nodeId: String) -> UIScrollView? {
      lock.lock()
      defer { lock.unlock() }
      return scrollViews[nodeId]?.value
    }

    internal func flatScrollView(for nodeId: String) -> FlatScrollView? {
      lock.lock()
      defer { lock.unlock() }
      if let flat = scrollViews[nodeId]?.value as? FlatScrollView {
        return flat
      }
      return flatScrollViews[nodeId]?.value
    }
  #elseif canImport(AppKit)
    public func scrollView(for nodeId: String) -> NSScrollView? {
      lock.lock()
      defer { lock.unlock() }
      return scrollViews[nodeId]?.value
    }
  #endif

  @MainActor
  @discardableResult
  public func scroll(
    for nodeId: String,
    to targetId: String,
    anchor: UnitPoint? = nil,
    animated: Bool = false
  ) -> Bool {
    #if canImport(UIKit)
      if let flat = flatScrollView(for: nodeId) {
        flat.scrollToNodeId(targetId, anchor: anchor, animated: animated)
        return true
      }
    #endif
    if let proxy = proxy(for: nodeId) {
      proxy.scrollTo(targetId, anchor: anchor)
      return true
    }
    return false
  }

  public func addScrollListener(
    targetNodeId: String,
    listener: @escaping (String, UnitPoint?, Bool) -> Void
  ) {
    lock.lock()
    defer { lock.unlock() }
    listeners[targetNodeId, default: []].append(listener)
  }

  public func removeScrollListeners(targetNodeId: String) {
    lock.lock()
    defer { lock.unlock() }
    listeners.removeValue(forKey: targetNodeId)
  }

  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    proxies.removeAll()
    resolvers.removeAll()
    registrationTokens.removeAll()
    #if canImport(UIKit)
      scrollViews.removeAll()
      flatScrollViews.removeAll()
    #elseif canImport(AppKit)
      scrollViews.removeAll()
    #endif
    listeners.removeAll()
  }

  public func resolveAnchor(_ alignBlock: String?) -> UnitPoint {
    switch alignBlock?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    // `start` / `end` are logical, so they hold on a horizontal scroll too (§13).
    case "start":
      return .topLeading
    case "top":
      return .top
    case "center", "middle":
      return .center
    case "end":
      return .bottomTrailing
    case "bottom":
      return .bottom
    default:
      return .top
    }
  }

  #if canImport(UIKit)
    @MainActor
    internal func discoverScrollView(targetNodeID: String) -> UIScrollView? {
      guard let windowScene = UIApplication.shared.connectedScenes.first as? UIWindowScene,
        let window = windowScene.windows.first(where: { $0.isKeyWindow })
          ?? windowScene.windows.first
      else {
        return nil
      }
      func findInView(_ view: UIView) -> UIScrollView? {
        if let sv = view as? UIScrollView, sv.accessibilityIdentifier == targetNodeID {
          return sv
        }
        for sub in view.subviews {
          if let found = findInView(sub) {
            return found
          }
        }
        return nil
      }
      return findInView(window)
    }
  #elseif canImport(AppKit)
    @MainActor
    internal func discoverScrollView(targetNodeID: String) -> NSScrollView? {
      let windows =
        [NSApp?.keyWindow, NSApp?.mainWindow].compactMap { $0 } + (NSApp?.windows ?? [])
      func findInView(_ view: NSView) -> NSScrollView? {
        if let sv = view as? NSScrollView, sv.accessibilityIdentifier() == targetNodeID {
          return sv
        }
        for sub in view.subviews {
          if let found = findInView(sub) {
            return found
          }
        }
        return nil
      }
      for window in windows {
        if let contentView = window.contentView, let found = findInView(contentView) {
          return found
        }
      }
      return nil
    }
  #endif

  public func scrollNode(
    targetNodeID: String,
    x: Double,
    y: Double,
    deltaX: Double,
    deltaY: Double,
    relative: Bool,
    animated: Bool,
    durationMs: Int32? = nil
  ) {
    guard !targetNodeID.isEmpty else { return }
    #if canImport(UIKit)
      lock.lock()
      let registeredSV = scrollViews[targetNodeID]?.value
      lock.unlock()

      let applyScroll: @MainActor () -> Bool = {
        if let scrollView = registeredSV ?? self.discoverScrollView(targetNodeID: targetNodeID) {
          let targetOffset =
            relative
            ? CGPoint(
              x: scrollView.contentOffset.x + CGFloat(deltaX),
              y: scrollView.contentOffset.y + CGFloat(deltaY)
            )
            : CGPoint(x: CGFloat(x), y: CGFloat(y))
          let shouldAnimate =
            animated && UIView.areAnimationsEnabled && !UIAccessibility.isReduceMotionEnabled
          if shouldAnimate, let dur = durationMs, dur > 0 {
            UIView.animate(withDuration: TimeInterval(dur) / 1000.0) {
              scrollView.contentOffset = targetOffset
            }
          } else {
            scrollView.setContentOffset(targetOffset, animated: shouldAnimate)
          }
          return true
        }
        return false
      }
    #elseif canImport(AppKit)
      lock.lock()
      let registeredSV = scrollViews[targetNodeID]?.value
      lock.unlock()

      let applyScroll: @MainActor () -> Bool = {
        if let scrollView = registeredSV ?? self.discoverScrollView(targetNodeID: targetNodeID) {
          let currentOrigin = scrollView.contentView.bounds.origin
          let rawTarget =
            relative
            ? CGPoint(
              x: currentOrigin.x + CGFloat(deltaX),
              y: currentOrigin.y + CGFloat(deltaY)
            )
            : CGPoint(x: CGFloat(x), y: CGFloat(y))
          let docSize = scrollView.documentView?.frame.size ?? .zero
          let clipSize = scrollView.contentView.bounds.size
          let maxX = max(0, docSize.width - clipSize.width)
          let maxY = max(0, docSize.height - clipSize.height)
          let targetOffset = CGPoint(
            x: min(max(0, rawTarget.x), maxX),
            y: min(max(0, rawTarget.y), maxY)
          )
          scrollView.contentView.scroll(to: targetOffset)
          scrollView.reflectScrolledClipView(scrollView.contentView)
          return true
        }
        return false
      }
    #else
      let applyScroll: @MainActor () -> Bool = { false }
    #endif

    onMainActor {
      if !applyScroll() {
        self.scrollTo(targetNodeID: targetNodeID, alignBlock: nil, animated: animated)
      }
    }
  }

  public func scrollTo(
    targetNodeID: String,
    alignBlock: String? = nil,
    animated: Bool = true
  ) {
    guard !targetNodeID.isEmpty else { return }
    let anchor = resolveAnchor(alignBlock)
    lock.lock()
    let targetListeners = (listeners[targetNodeID] ?? []) + (listeners["*"] ?? [])
    let allProxies = proxies.map { (proxy: $0.value, resolver: resolvers[$0.key]) }
    lock.unlock()

    for listener in targetListeners {
      listener(targetNodeID, anchor, animated)
    }

    onMainActor {
      // Every resolver first: the target may be a row the scroll view holding it has not
      // mounted, and which scroll view that is shows only once it is.
      var mounted = false
      for entry in allProxies {
        if entry.resolver?.reveal(targetNodeID) == true { mounted = true }
      }
      for entry in allProxies {
        var isRendered: (@MainActor (String) -> Bool)?
        var ids = [targetNodeID]
        if let resolver = entry.resolver {
          isRendered = { id in resolver.isRendered(id) }
          ids = resolver.path(targetNodeID)
        }
        scrollAlong(
          ids, proxy: entry.proxy, anchor: anchor, animated: animated, afterMount: mounted,
          isRendered: isRendered)
      }
      if allProxies.isEmpty {
        self.scrollFlatViewsTo(targetNodeID, anchor: anchor, animated: animated)
      }
    }
  }
}

/// `#anchor` navigation: every SCROLL_VIEW in a viewport registers a callback that asks its
/// `ScrollViewProxy` to scroll to an id, and `NAVIGATE #anchor` fans the request out to all of
/// them. Keyed per (viewport, scroll view) rather than per viewport: a proxy silently ignores an
/// id it does not contain, so fan-out is correct, whereas one slot per viewport meant the last
/// scroll view to appear won and the first inner one to disappear broke anchors for the screen.
final class ScrollRegistry: @unchecked Sendable {
  static let shared = ScrollRegistry()
  private init() {}

  /// A callback that is only ever invoked on the main thread (see `scrollToAnchor`), which is
  /// what lets it cross the main-queue hop without being `@Sendable` itself: registering views
  /// capture a `ScrollViewProxy`, a main-thread object.
  private struct MainThreadCallback: @unchecked Sendable {
    let resolver: ScrollTargetResolver?
    /// Scrolls to the ids `resolver` resolved the anchor to (just the anchor without one), after
    /// the rows a resolver mounted render when the flag is set.
    let call: @MainActor ([String], Bool) -> Void
  }

  /// viewportId → (scrollKey → callback). Guarded by `lock`.
  private var callbacks: [String: [String: MainThreadCallback]] = [:]
  private let lock = NSLock()

  /// `scrollKey` identifies one scroll view within the viewport (its node id, or any token that
  /// is stable for the life of that view); pass the same key to `clear(viewportId:scrollKey:)`.
  func registerScrollCallback(
    viewportId: String, scrollKey: String, callback: @escaping (String) -> Void
  ) {
    // Only ever called on the main thread (see `scrollToAnchor`), like every callback here.
    struct MainThreadOnly: @unchecked Sendable {
      let call: (String) -> Void
    }
    let target = MainThreadOnly(call: callback)
    lock.lock()
    defer { lock.unlock() }
    callbacks[viewportId, default: [:]][scrollKey] = MainThreadCallback(
      resolver: nil, call: { ids, _ in ids.last.map(target.call) })
  }

  /// `registerScrollCallback(viewportId:scrollKey:callback:)` for a scroll view that can mount a
  /// row an anchor names before scrolling to it: `callback` gets the ids to scroll to in turn
  /// (`ScrollTargetResolver.path`) and whether rows were mounted for them.
  func registerScrollCallback(
    viewportId: String, scrollKey: String, resolver: ScrollTargetResolver,
    callback: @escaping @MainActor ([String], Bool) -> Void
  ) {
    lock.lock()
    defer { lock.unlock() }
    callbacks[viewportId, default: [:]][scrollKey] = MainThreadCallback(
      resolver: resolver, call: callback)
  }

  func scrollToAnchor(viewportId: String, anchorId: String) {
    lock.lock()
    let targets = callbacks[viewportId].map { Array($0.values) } ?? []
    lock.unlock()

    if targets.isEmpty {
      RuntimeEnv.shared.logger.debug(
        "No scroll proxy registered for viewport \(viewportId, privacy: .private)")
      return
    }
    DispatchQueue.main.async {
      MainActor.assumeIsolated {
        var mounted = false
        for callback in targets {
          if callback.resolver?.reveal(anchorId) == true { mounted = true }
        }
        for callback in targets {
          callback.call(callback.resolver?.path(anchorId) ?? [anchorId], mounted)
        }
      }
    }
  }

  /// Removes one scroll view's callback; the viewport's other scroll views keep theirs.
  func clear(viewportId: String, scrollKey: String) {
    lock.lock()
    defer { lock.unlock() }
    callbacks[viewportId]?.removeValue(forKey: scrollKey)
    if callbacks[viewportId]?.isEmpty == true {
      callbacks.removeValue(forKey: viewportId)
    }
  }

  /// Removes every callback for the viewport (canvas teardown).
  func clear(viewportId: String) {
    lock.lock()
    defer { lock.unlock() }
    callbacks.removeValue(forKey: viewportId)
  }

  /// Number of scroll views currently registered for `viewportId`; for tests.
  func registeredCount(viewportId: String) -> Int {
    lock.lock()
    defer { lock.unlock() }
    return callbacks[viewportId]?.count ?? 0
  }
}

extension ComponentRegistry {
  internal func registerScrollComponents() {
    register(nodeType: .scrollView) { node, context in
      AnyView(renderAetherScrollViewNode(node: node, vp: context.vp, context: context))
    }
  }
}

/// Renders a `NODE_TYPE_SCROLL_VIEW` node directly as a concrete SwiftUI `View` without `AnyView`
/// type erasure.
@ViewBuilder
internal func renderAetherScrollViewNode(
  node: UpbNode,
  vp: Int64,
  context: SwiftUIComponentContext
) -> some View {
  let kids = node.children(vp: vp)
  let isHorizontal = node.directionVal(vp: vp) == STACK_DIRECTION_HORIZONTAL
  let spacingVal = node.gapCgFloat(vp: vp, viewportState: context.viewportState) ?? 0.0

  let isVirtualized = node.scrollVirtualized(vp: vp)
  let onEnd = scrollEndHandler(node, vp: vp)
  let threshold = node.scrollEndReachedThresholdVal(vp: vp) ?? 0.8
  let isLoadingKey = node.scrollIsLoadingKeyStr(vp: vp)

  // `scroll_virtualized` selects which end-reached rule applies, mirroring Android's split
  // between its `LazyRow`/`LazyColumn` arm (last realised index vs the threshold) and its
  // plain-scroll arm. iOS keeps `LazyVStack`/`LazyHStack` for both, so a non-virtualised list
  // triggers when the *last* child is realised. When `LazyScrollContent` unwraps a wrapper STACK,
  // the same rule applies to the unwrapped items instead (`lazyScrollEndIndex`): the action then
  // fires at the real end of the page, where it used to fire at mount (the wrapper was the only,
  // and so the last, child), and a virtualised threshold counts every item, headers included.
  let thresholdChildIndex: Int? = {
    let totalItems = kids.count
    // No end action: no threshold, so no item carries an `onAppear` (see `ScrollEndOnAppear`).
    guard totalItems > 0, let onEnd, !onEnd.isEmpty else { return nil }
    if !isVirtualized {
      return totalItems - 1
    }
    let idx = Int(Double(totalItems) * threshold)
    return (idx >= 0 && idx < totalItems) ? idx : totalItems - 1
  }()

  let viewportId = String(describing: ObjectIdentifier(context.stateStore))
  // One `ScrollRegistry` slot per scroll view. An id-less scroll view keys on its handle,
  // which is stable for as long as this view instance is mounted.
  let nodeId = node.id(vp: vp)
  let scrollKey = nodeId.isEmpty ? "\u{1}handle:\(node.handle)" : nodeId
  let showsIndicators = node.scrollIndicatorVisibleVal(vp: vp)
  // `scroll_overscan_count`: rows a lazy list prepares beyond the visible window.
  let overscanRows = max(0, Int(node.scrollOverscanCount(vp: vp)))
  let fixedItemSize: CGFloat? = {
    guard let raw = node.scrollItemHeightVal(vp: vp), raw > 0 else { return nil }
    return CGFloat(raw)
  }()
  let ignoreSafeAreaScrollInsets =
    node.hasSafeAreaScrollInsets(vp: vp) && !node.safeAreaScrollInsetsVal(vp: vp)
  let siblings = identifiedSiblings(kids, vp: vp)
  let direction: Int32 = isHorizontal ? STACK_DIRECTION_HORIZONTAL : STACK_DIRECTION_VERTICAL
  let lazyByDefault =
    !isHorizontal && PerfFlags.lazyScrollByDefault && !PerfFlags.captureLayoutBounds

  // Held back while a windowed repeater of this scroll view has items to mount, so a feed does
  // not load its next page when the user reaches the end of the first window (`ScrollEndGate`).
  let triggerScrollEnd = {
    ScrollEndGate.shared.reachedEnd(scroll: node, vp: vp, viewportState: context.viewportState) {
      fireScrollEndReached(
        scroll: node, onEnd: onEnd, isLoadingKey: isLoadingKey, nodeId: nodeId, context: context)
    }
  }

  // Legacy layout: a non-virtualised scroll whose children need flexbox semantics lays them out
  // as a flex container against its viewport (`renderScrollFlexContent`).
  let flexViewport: ScrollViewportBox? =
    (!isVirtualized
      && scrollNeedsFlexLayout(scroll: node, kids: kids, vp: vp))
    ? ScrollViewportBox() : nil

  // Eager flex content is one view, so it reaches its end by offset, as Android's plain scroll
  // does (see `EagerScrollEndProbe`).
  let eagerEndArmed = flexViewport != nil && !(onEnd?.isEmpty ?? true)

  // Scroll primitives (STATE_SEMANTICS.md §13): snap, an active-item key or scroll triggers need
  // item geometry, which the logical row measures.
  let snapMode = node.scrollSnapMode(vp: vp)
  let activeKey = node.scrollActiveItemStateKey(vp: vp)
  let scrollTriggers = Set(
    ScrollPrimitives.triggers.filter { t in
      node.typedActions(vp: vp).contains { $0.trigger == t }
    })
  let fade = ScrollFadeModifier(
    start: CGFloat(node.scrollFadeStartDp(vp: vp)), end: CGFloat(node.scrollFadeEndDp(vp: vp)),
    horizontal: isHorizontal)
  let hasOnRefresh = !isHorizontal && node.hasAction(forTriggers: ["onRefresh"], vp: vp)
  let isRefreshing = hasOnRefresh && node.scrollRefreshing(vp: vp)
  let pullToRefresh = ScrollPullToRefreshModifier(
    scroll: node, nodeId: nodeId, isEnabled: hasOnRefresh, isRefreshing: isRefreshing,
    context: context)

  // Scroll-linked state (§13) is measured on the logical row too.
  if snapMode != ScrollPrimitives.snapNone || !activeKey.isEmpty || !scrollTriggers.isEmpty
    || node.scrollLinkKeys(vp: vp) != nil || node.isCollapsingHeaderScroll(vp: vp)
  {
    LogicalScrollRow(
      scroll: node, vp: vp, context: context, nodeId: nodeId, snapMode: snapMode,
      deceleration: node.scrollSnapDeceleration(vp: vp),
      activeKey: activeKey.isEmpty ? nil : activeKey, triggers: scrollTriggers,
      spacing: logicalRowSpacing(node, vp: vp, context: context, spacing: spacingVal),
      showsIndicators: showsIndicators, horizontal: isHorizontal
    )
    .modifier(pullToRefresh)
    .modifier(ScrollViewportPublisher())
    .modifier(fade)
  } else {
    ScrollViewReader { proxy in
      Group {
        if isHorizontal {
          ScrollView(.horizontal, showsIndicators: showsIndicators) {
            Group {
              if let flexViewport {
                renderScrollFlexContent(
                  scroll: node, siblings: siblings, vp: vp, context: context, isHorizontal: true,
                  spacing: spacingVal, viewport: flexViewport)
              } else if PerfFlags.captureLayoutBounds {
                HStack(alignment: .center, spacing: spacingVal) {
                  ForEach(siblings) { sibling in
                    RenderSwiftUINode(
                      node: sibling.node,
                      viewportState: context.viewportState,
                      stateStore: context.stateStore,
                      navigationListener: context.navigationListener,
                      parentType: .scrollView,
                      parentDirection: direction,
                      parent: node,
                      renderEnv: context.renderEnv
                    )
                    .frame(width: fixedItemSize)
                    .id(sibling.anchorId)
                  }
                }
              } else {
                LazyHStack(alignment: .center, spacing: spacingVal) {
                  ForEach(siblings) { sibling in
                    RenderSwiftUINode(
                      node: sibling.node,
                      viewportState: context.viewportState,
                      stateStore: context.stateStore,
                      navigationListener: context.navigationListener,
                      parentType: .scrollView,
                      parentDirection: direction,
                      parent: node,
                      renderEnv: context.renderEnv
                    )
                    .frame(width: fixedItemSize)
                    .id(sibling.anchorId)
                    .scrollEndOnAppear(
                      armed: thresholdChildIndex != nil,
                      fires: sibling.index == thresholdChildIndex, trigger: triggerScrollEnd)
                  }
                }
                .background(alignment: .leading) {
                  Color.clear.frame(width: 0, height: 0).id("__aether_scroll_top_sentinel__")
                }
              }
            }
            // The scrolled content is a bounds root (§17.7).
            .aetherBoundsRoot()
          }
          .eagerScrollEnd(
            armed: eagerEndArmed, horizontal: true, threshold: threshold, trigger: triggerScrollEnd
          )
          .modifier(ScrollViewportProbeModifier(box: flexViewport, horizontal: true))
        } else if flexViewport == nil
          && lazyByDefault
          && kids.count == 1
          && (PerfFlags.precomputedTreeAndAbi
            ? renderFlagsNodeType(kids[0].renderFlags(vp: vp), node: kids[0], vp: vp)
            : ClientNodeType.fromProtoType(kids[0].type(vp: vp))) == .stack
        {
          // A single STACK child may be a pure layout wrapper that `LazyScrollContent`
          // unwraps into lazy items (see `planLazyScroll`) or hosts in `FlatScrollView`
          // when `flatCanvasQualifies` is true.
          LazyScrollContent(
            scroll: node,
            siblings: siblings,
            context: context,
            scrollKey: scrollKey,
            scrollSpacing: spacingVal,
            isVirtualized: isVirtualized,
            endThreshold: threshold,
            keptThresholdChildIndex: thresholdChildIndex,
            onEnd: onEnd,
            isLoadingKey: isLoadingKey,
            scrollNodeId: nodeId,
            showsIndicators: showsIndicators,
            overscanRows: overscanRows
          )
        } else {
          ScrollView(.vertical, showsIndicators: showsIndicators) {
            Group {
              if let flexViewport {
                renderScrollFlexContent(
                  scroll: node, siblings: siblings, vp: vp, context: context, isHorizontal: false,
                  spacing: spacingVal, viewport: flexViewport
                )
                .environment(\.aetherInsideVerticalScroll, true)
              } else if lazyByDefault {
                renderScrollChildrenVertically(
                  scroll: node, siblings: siblings, vp: vp, context: context, spacing: spacingVal,
                  thresholdChildIndex: thresholdChildIndex, triggerScrollEnd: triggerScrollEnd,
                  fixedItemHeight: fixedItemSize, overscanRows: overscanRows
                )
                .environment(\.aetherInsideVerticalScroll, true)
              } else {
                renderScrollChildrenVertically(
                  scroll: node, siblings: siblings, vp: vp, context: context, spacing: spacingVal,
                  thresholdChildIndex: thresholdChildIndex, triggerScrollEnd: triggerScrollEnd,
                  fixedItemHeight: fixedItemSize, overscanRows: overscanRows)
              }
            }
            // The scrolled content is a bounds root (§17.7).
            .aetherBoundsRoot()
          }
          .eagerScrollEnd(
            armed: eagerEndArmed, horizontal: false, threshold: threshold, trigger: triggerScrollEnd
          )
          .modifier(ScrollViewportProbeModifier(box: flexViewport, horizontal: false))
        }
      }
      .ignoresSafeArea(
        .container,
        edges: ignoreSafeAreaScrollInsets ? (isHorizontal ? .horizontal : .vertical) : []
      )
      .onChange(of: "\(vp):\(context.viewportState.getRootNodeId() ?? "")") { _, _ in
        proxy.scrollTo("__aether_scroll_top_sentinel__", anchor: isHorizontal ? .leading : .top)
        if !isHorizontal {
          ScrollProxyRegistry.shared.scrollFlatViewsTo(
            "__aether_scroll_top_sentinel__", anchor: .top, animated: false)
        }
      }
      .background {
        ScrollTargetRegistration(
          proxy: .init(proxy: proxy), scroll: node, vp: vp, viewportState: context.viewportState,
          stateStore: context.stateStore, nodeId: nodeId, scrollKey: scrollKey,
          viewportId: viewportId)
      }
    }
    .modifier(pullToRefresh)
    .modifier(ScrollViewportPublisher())
    .modifier(fade)
  }
}

/// Tracks completion of an async script `onRefresh` payload so `performRefresh` awaits
/// `StateChangeDrain` after script execution rather than guessing a fixed delay.
@MainActor
private final class AsyncRefreshCompletionSignal {
  var done = false
}

/// Dispatches a vertical `<ScrollView onRefresh={...}>` action without triggering a full host
/// route reload (`onRefreshRequired`). Returns `true` when dispatched via a script payload
/// (which executes asynchronously).
@MainActor
@discardableResult
internal func fireScrollRefresh(
  scroll: UpbNode,
  nodeId: String,
  context: SwiftUIComponentContext,
  onScriptComplete: (@MainActor @Sendable () -> Void)? = nil
) -> Bool {
  let currentVp = context.viewportState.getRawPointerOrZero()
  let vp = currentVp != 0 ? currentVp : context.vp
  guard vp != 0 else { return false }
  let liveScroll = (!nodeId.isEmpty ? context.viewportState.findNodeById(nodeId) : nil) ?? scroll
  guard !liveScroll.scrollRefreshing(vp: vp) else { return false }
  if let action = liveScroll.protoAction(forTrigger: "onRefresh", vp: vp) {
    let usedAsyncScript =
      action.commands.isEmpty && !action.hasCommandsRef && !action.scriptPayload.isEmpty
    handleProtoAction(
      action,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      actionKey: "\(nodeId):onRefresh",
      scheduler: context.scheduler,
      onScriptComplete: usedAsyncScript ? onScriptComplete : nil
    )
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
    return usedAsyncScript
  } else if let script = liveScroll.actionScriptPayload(forTrigger: "onRefresh", vp: vp),
    !script.isEmpty
  {
    runScriptPayload(
      script,
      actionKey: "\(nodeId):onRefresh",
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      scheduler: context.scheduler,
      onComplete: onScriptComplete
    )
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
    return true
  }
  return false
}

/// Native pull-to-refresh modifier for vertical `ScrollView`s wired to `onRefresh` and
/// `scroll_refreshing`.
internal struct ScrollPullToRefreshModifier: ViewModifier, Sendable {
  let scroll: UpbNode
  let nodeId: String
  let isEnabled: Bool
  let isRefreshing: Bool
  let context: SwiftUIComponentContext

  @ViewBuilder
  func body(content: Content) -> some View {
    if isEnabled {
      content
        .refreshable {
          await Self.performRefresh(scroll: scroll, nodeId: nodeId, context: context)
        }
        .accessibilityValue(isRefreshing ? "refreshing" : "")
    } else {
      content
    }
  }

  @MainActor
  static func performRefresh(
    scroll: UpbNode, nodeId: String, context: SwiftUIComponentContext
  ) async {
    let signal = AsyncRefreshCompletionSignal()
    let usedAsyncScript = fireScrollRefresh(scroll: scroll, nodeId: nodeId, context: context) {
      @MainActor in
      signal.done = true
    }
    if usedAsyncScript {
      // Wait for async script completion + `StateChangeDrain` (bounded) before checking
      // `scrollRefreshing` so loaded devices never drop the indicator mid-dispatch.
      let scriptDeadline = Date().addingTimeInterval(2.0)
      while !signal.done && !Task.isCancelled && Date() < scriptDeadline {
        try? await Task.sleep(nanoseconds: 10_000_000)
      }
    }
    // Keep SwiftUI's native refresh indicator active while the app's `refreshing` binding
    // stays true (bounded so an un-cleared flag never hangs indefinitely).
    let deadline = Date().addingTimeInterval(30.0)
    while !Task.isCancelled && Date() < deadline {
      let curVp = context.viewportState.getRawPointerOrZero()
      guard curVp != 0 else { break }
      let live = (!nodeId.isEmpty ? context.viewportState.findNodeById(nodeId) : nil) ?? scroll
      guard live.scrollRefreshing(vp: curVp) else { break }
      try? await Task.sleep(nanoseconds: 50_000_000)
    }
  }
}

/// The logical row's spacing: the scroll's gap, else an unwrapped wrapper STACK's, else a spliced
/// repeater's (as Android's `RenderLogicalLazyRow`).
private func logicalRowSpacing(
  _ scroll: UpbNode, vp: Int64, context: SwiftUIComponentContext, spacing: CGFloat
) -> CGFloat {
  if spacing != 0 { return spacing }
  let kids = scroll.children(vp: vp)
  guard kids.count == 1 else { return 0 }
  let type = ClientNodeType.fromProtoType(kids[0].type(vp: vp))
  if type == .stack || type == .each {
    return kids[0].gapCgFloat(vp: vp, viewportState: context.viewportState) ?? 0
  }
  return 0
}

/// A scroll view's registrations with `ScrollProxyRegistry` and `ScrollRegistry`, so `scrollTo`
/// and `#anchor` reach it. A view of its own to read the invalidation tracker: a scroll to a
/// windowed-repeater row that is not mounted yet mounts it, and re-renders the repeater through
/// the tracker (`revealScrollTarget`).
private struct ScrollTargetRegistration: View {
  /// A `ScrollViewProxy` is a main-thread object that is not `Sendable`; boxed so the view can be
  /// built in `renderAetherScrollViewNode`, which is nonisolated. Only `body` uses it.
  struct ProxyBox: @unchecked Sendable {
    let proxy: ScrollViewProxy
  }

  @Environment(\.nodeInvalidation) private var tracker
  /// This view's `ScrollProxyRegistry` registration, so its `onDisappear` removes only its own.
  @State private var registrationToken = -1
  /// Index scroll by item node id (STATE_SEMANTICS.md §13) for scroll views without a logical row.
  @State private var itemController: ScrollItemController?
  let proxy: ProxyBox
  let scroll: UpbNode
  let vp: Int64
  let viewportState: AetherHostState
  let stateStore: StateStore
  let nodeId: String
  let scrollKey: String
  let viewportId: String

  var body: some View {
    Color.clear
      .frame(width: 0, height: 0)
      .id("\u{1}reg:\(scrollKey)")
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
        if !nodeId.isEmpty {
          let scroll = self.scroll
          let vp = self.vp
          let c = ScrollItemController(
            snapMode: scroll.scrollSnapMode(vp: vp),
            count: { aetherScrollLogicalItems(scroll, vp: vp).count },
            scrollTo: { index, align, animated in
              let items = aetherScrollLogicalItems(scroll, vp: vp)
              guard index >= 0, index < items.count else { return }
              let id = items[index].node.id(vp: vp)
              guard !id.isEmpty else { return }
              ScrollProxyRegistry.shared.scrollTo(
                targetNodeID: id, alignBlock: align == "nearest" ? "start" : align,
                animated: animated)
            })
          itemController = c
          ScrollItemControllers.shared.register(c, stateStore: stateStore, nodeId: nodeId)
          let initX = scroll.initialScrollXVal(vp: vp) ?? 0
          let initY = scroll.initialScrollYVal(vp: vp) ?? 0
          if initX > 0 || initY > 0 {
            let targetId = nodeId
            let x = Double(initX)
            let y = Double(initY)
            DispatchQueue.main.async {
              ScrollProxyRegistry.shared.scrollNode(
                targetNodeID: targetId, x: x, y: y, deltaX: 0, deltaY: 0,
                relative: false, animated: false)
            }
          }
        }
      }
      .onDisappear {
        if let c = itemController {
          ScrollItemControllers.shared.unregister(c, stateStore: stateStore, nodeId: nodeId)
        }
        ScrollProxyRegistry.shared.unregister(nodeId: nodeId, token: registrationToken)
        ScrollRegistry.shared.clear(viewportId: viewportId, scrollKey: scrollKey)
        ScrollEndGate.shared.clear(scroll: scroll, vp: vp)
      }
  }
}

/// What `scrollEndHandler` returns for a typed `onEndReached` action.
let scrollEndActionMarker = "\u{1}onEndReached"

/// Non-nil when the scroll view has an end-reached handler: `scrollEndActionMarker` for the
/// typed `onEndReached` action the compilers emit (as Android and Flutter read it), else the
/// deprecated `scroll_on_end_reached` script.
func scrollEndHandler(_ node: UpbNode, vp: Int64) -> String? {
  if node.protoAction(forTrigger: "onEndReached", vp: vp) != nil { return scrollEndActionMarker }
  return node.scrollOnEndReachedStr(vp: vp)
}

/// Runs a scroll view's end-reached handler unless it has none or its `scroll_is_loading_key`
/// state reads `"true"`: the typed `onEndReached` action through `handleProtoAction` (its row
/// scope, debounce and `once` apply), or the deprecated `scroll_on_end_reached` script.
internal func fireScrollEndReached(
  scroll: UpbNode, onEnd: String?, isLoadingKey: String?, nodeId: String,
  context: SwiftUIComponentContext
) {
  guard let onEndAction = onEnd, !onEndAction.isEmpty else { return }
  let isLoading =
    isLoadingKey.flatMap { context.stateStore.getState(key: $0) == "true" } ?? false
  if !isLoading {
    if let action = scroll.protoAction(forTrigger: "onEndReached", vp: context.vp) {
      handleProtoAction(
        action,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        actionKey: "\(nodeId):onEndReached",
        scheduler: context.scheduler
      )
      return
    }
    guard onEndAction != scrollEndActionMarker else { return }
    RuntimeEnv.shared.logger.debug(
      "Scroll threshold reached; triggering end action \(onEndAction, privacy: .private)")
    runScriptPayload(
      onEndAction,
      actionKey: "\(nodeId):scrollOnEndReached",
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      scheduler: context.scheduler
    )
  }
}

/// A vertical scroll view's direct children as one `LazyVStack` item each: what a vertical
/// `SCROLL_VIEW` renders inside its `ScrollView`, and what `LazyScrollContent` falls back to when
/// it does not unwrap the scroll view's wrapper STACK.
@ViewBuilder
internal func renderScrollChildrenVertically(
  scroll: UpbNode,
  siblings: [SiblingIdentity],
  vp: Int64,
  context: SwiftUIComponentContext,
  spacing: CGFloat,
  thresholdChildIndex: Int?,
  triggerScrollEnd: @escaping () -> Void,
  fixedItemHeight: CGFloat? = nil,
  overscanRows: Int = 0
) -> some View {
  // With `scroll_overscan_count`, an appearing row prepares the rows around it (`LazyPrefetch`).
  let overscanHandles = overscanRows > 0 ? siblings.map { $0.node.handle } : []
  let overscanScope = "\(scroll.handle):scroll-children"
  if PerfFlags.captureLayoutBounds || siblings.count < PerfFlags.lazyScrollMinItems {
    VStack(alignment: .leading, spacing: spacing) {
      ForEach(siblings) { sibling in
        RenderSwiftUINode(
          node: sibling.node,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          parentType: .scrollView,
          parentDirection: STACK_DIRECTION_VERTICAL,
          parent: scroll,
          renderEnv: context.renderEnv
        )
        .frame(height: fixedItemHeight)
        .id(sibling.anchorId)
        .scrollEndOnAppear(
          armed: !PerfFlags.captureLayoutBounds && thresholdChildIndex != nil,
          fires: sibling.index == thresholdChildIndex, trigger: triggerScrollEnd
        )
        .overscanPrefetchOnAppear(!PerfFlags.captureLayoutBounds && overscanRows > 0) {
          LazyPrefetch.shared.itemAppeared(
            scope: overscanScope, index: sibling.index, vp: vp, handles: overscanHandles,
            overscanRows: overscanRows)
        }
      }
    }
    .frame(maxWidth: .infinity, alignment: .topLeading)
    .background(alignment: .top) {
      Color.clear.frame(width: 0, height: 0).id("__aether_scroll_top_sentinel__")
    }
  } else {
    LazyVStack(alignment: .leading, spacing: spacing) {
      ForEach(siblings) { sibling in
        RenderSwiftUINode(
          node: sibling.node,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          parentType: .scrollView,
          parentDirection: STACK_DIRECTION_VERTICAL,
          parent: scroll,
          renderEnv: context.renderEnv
        )
        .frame(height: fixedItemHeight)
        .id(sibling.anchorId)
        .scrollEndOnAppear(
          armed: thresholdChildIndex != nil,
          fires: sibling.index == thresholdChildIndex, trigger: triggerScrollEnd
        )
        .overscanPrefetchOnAppear(overscanRows > 0) {
          LazyPrefetch.shared.itemAppeared(
            scope: overscanScope, index: sibling.index, vp: vp, handles: overscanHandles,
            overscanRows: overscanRows)
        }
      }
    }
    .background(alignment: .top) {
      Color.clear.frame(width: 0, height: 0).id("__aether_scroll_top_sentinel__")
    }
  }
}

/// Whether a non-virtualised scroll's children need flexbox semantics that its stack content
/// (`LazyVStack` / `LazyHStack`, or their eager twins) cannot give: on web the scroll's content
/// is a flex container (`.ae-scroll.ae-col` / `.ae-row`), so a growing child fills the viewport,
/// an authored `flex-shrink` shrinks a child, an `auto` margin takes the free space, and the
/// scroll's own `align-items` / `justify-content` place its children. Everything else keeps the
/// lazy content, which renders the same.
internal func scrollNeedsFlexLayout(scroll: UpbNode, kids: [UpbNode], vp: Int64) -> Bool {
  let align =
    scroll.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    ?? ""
  if !align.isEmpty && align != "stretch" { return true }
  let justify =
    scroll.justifyContentStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines)
    .lowercased() ?? ""
  if !justify.isEmpty && justify != "flex-start" && justify != "start" { return true }
  for kid in kids {
    let flags = kid.renderFlags(vp: vp)
    if (flags & RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX) != 0 {
      if (kid.flexGrowVal(vp: vp) ?? 0.0) > 0.0 || kid.flexShrinkVal(vp: vp) != nil {
        return true
      }
    }
    if (flags & STYLE_MASK_MARGIN) != 0 {
      let auto = kid.marginAutoEdges(vp: vp)
      if auto.left || auto.top || auto.right || auto.bottom { return true }
    }
  }
  return false
}

/// A scroll's children as the items of an `FlexStackLayout`, sized against the viewport
/// `viewport` records (`ScrollViewportProbe`). Children are flex items (`parentType:
/// .stack`) that default to `flex-shrink: 0`.
@ViewBuilder
internal func renderScrollFlexContent(
  scroll: UpbNode,
  siblings: [SiblingIdentity],
  vp: Int64,
  context: SwiftUIComponentContext,
  isHorizontal: Bool,
  spacing: CGFloat,
  viewport: ScrollViewportBox
) -> some View {
  let layoutDirection = context.renderEnv?.layoutDirection ?? .leftToRight
  let align =
    scroll.alignItemsStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    ?? ""
  let justify =
    scroll.justifyContentStr(vp: vp)?.trimmingCharacters(in: .whitespacesAndNewlines)
    .lowercased() ?? ""
  let direction: Int32 = isHorizontal ? STACK_DIRECTION_HORIZONTAL : STACK_DIRECTION_VERTICAL
  let memoViewportSize: CGSize? = PerfFlags.flexItemMemo ? aetherViewportBounds().size : nil
  FlexStackLayout(
    isRow: isHorizontal,
    isWrap: false,
    gap: spacing,
    gapFraction: nil,
    justifyContent: justify.isEmpty ? "flex-start" : justify,
    alignItems: align.isEmpty ? "stretch" : align,
    hasDefiniteMain: true,
    hasDefiniteCross: true,
    layoutDirection: layoutDirection,
    scrollViewport: viewport
  ) {
    ForEach(siblings) { sibling in
      RenderSwiftUINode(
        node: sibling.node,
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        parentType: .stack,
        parentDirection: direction,
        parent: scroll,
        siblingIndex: sibling.index,
        renderEnv: context.renderEnv
      )
      .id(sibling.anchorId)
      .layoutValue(
        key: FlexItemLayoutKey.self,
        value: buildStackChildFlexSpec(
          node: sibling.node,
          vp: vp,
          viewportState: context.viewportState,
          layoutDirection: layoutDirection,
          inScroll: true,
          viewportSize: memoViewportSize,
          redrawTrigger: context.renderEnv?.redrawTrigger
        )
      )
      .zIndex(sibling.node.stackingZIndex(vp: vp))
    }
  }
  .background(EagerScrollContentReporter())
  .background(alignment: .topLeading) {
    Color.clear.frame(width: 0, height: 0).id("__aether_scroll_top_sentinel__")
  }
}

extension View {
  /// Runs `prepare` when the row appears, and attaches no `onAppear` at all unless `armed` (a
  /// scroll view with `scroll_overscan_count`), so a plain list registers no appearance callback.
  /// `armed` is the same for every row of a scroll view, so a row never switches branches.
  @ViewBuilder
  nonisolated func overscanPrefetchOnAppear(
    _ armed: Bool, prepare: @escaping @MainActor () -> Void
  ) -> some View {
    if armed {
      self.onAppear {
        // `onAppear` runs on the main thread.
        MainActor.assumeIsolated { prepare() }
      }
    } else {
      self
    }
  }
}
