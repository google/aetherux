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
import CoreGraphics
import Foundation
import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Per-`AetherHostState` runtime state for flat-canvas screen sinks and node-change listeners.
private final class FlatViewportRuntimeBox {
  let lock = NSLock()
  var flatScreenUpdateSink: (([Int64]) -> Void)?
  var backgroundPrepareHook: ((Int64, [Int64]) -> Void)?
  var deferNativeInit: Bool = false
  var nodeChangeListeners: [UUID: ([Int64]) -> Void] = [:]
  var batchingDepth: Int = 0
  var batchedHandles: [Int64] = []
  let treePatchesSubject = PassthroughSubject<(handles: [Int64], generationChanged: Bool), Never>()
}

nonisolated(unsafe) private var flatViewportRuntimeAssociationKey: UInt8 = 0

extension AetherHostState {
  private var flatRuntimeBox: FlatViewportRuntimeBox {
    if let existing =
      objc_getAssociatedObject(self, &flatViewportRuntimeAssociationKey) as? FlatViewportRuntimeBox
    {
      return existing
    }
    let created = FlatViewportRuntimeBox()
    objc_setAssociatedObject(
      self,
      &flatViewportRuntimeAssociationKey,
      created,
      .OBJC_ASSOCIATION_RETAIN_NONATOMIC
    )
    return created
  }

  /// Callback invoked synchronously after a state update reconciles against this viewport when a
  /// `FlatScreenView` is actively displaying a flat scene.
  internal var flatScreenUpdateSink: (([Int64]) -> Void)? {
    get {
      let box = flatRuntimeBox
      box.lock.lock()
      defer { box.lock.unlock() }
      return box.flatScreenUpdateSink
    }
    set {
      let box = flatRuntimeBox
      box.lock.lock()
      box.flatScreenUpdateSink = newValue
      box.lock.unlock()
    }
  }

  /// Hook invoked on a background thread during `notifyNodesChanged` before main-thread listeners
  /// are notified, allowing `FlatScreenView` and mounted `FlatScrollView`s to pre-solve scenes and
  /// scroll plans off the main thread.
  internal var backgroundPrepareHook: ((Int64, [Int64]) -> Void)? {
    get {
      let box = flatRuntimeBox
      box.lock.lock()
      defer { box.lock.unlock() }
      return box.backgroundPrepareHook
    }
    set {
      let box = flatRuntimeBox
      box.lock.lock()
      box.backgroundPrepareHook = newValue
      box.lock.unlock()
    }
  }

  /// Mirrors Android's `AetherHostState.deferNativeInit` for cold-boot background initialization.
  public var deferNativeInit: Bool {
    get {
      let box = flatRuntimeBox
      box.lock.lock()
      defer { box.lock.unlock() }
      return box.deferNativeInit
    }
    set {
      let box = flatRuntimeBox
      box.lock.lock()
      box.deferNativeInit = newValue
      box.lock.unlock()
    }
  }

  @discardableResult
  internal func addNodeChangeListener(_ listener: @escaping ([Int64]) -> Void) -> UUID {
    let id = UUID()
    let box = flatRuntimeBox
    box.lock.lock()
    box.nodeChangeListeners[id] = listener
    box.lock.unlock()
    return id
  }

  internal func removeNodeChangeListener(_ id: UUID) {
    let box = flatRuntimeBox
    box.lock.lock()
    box.nodeChangeListeners.removeValue(forKey: id)
    box.lock.unlock()
  }

  internal func beginUpdateBatch() {
    let box = flatRuntimeBox
    box.lock.lock()
    box.batchingDepth += 1
    box.lock.unlock()
  }

  @discardableResult
  internal func takeUpdateBatchHandles(merging extra: [Int64] = []) -> [Int64] {
    let box = flatRuntimeBox
    box.lock.lock()
    if box.batchingDepth > 0 {
      box.batchingDepth -= 1
    }
    if box.batchingDepth > 0 {
      if !extra.isEmpty {
        box.batchedHandles.append(contentsOf: extra)
      }
      box.lock.unlock()
      return []
    }
    var accumulated = box.batchedHandles
    box.batchedHandles.removeAll(keepingCapacity: true)
    box.lock.unlock()
    if !extra.isEmpty {
      accumulated.append(contentsOf: extra)
    }
    guard !accumulated.isEmpty else { return [] }
    var deduped: [Int64] = []
    deduped.reserveCapacity(accumulated.count)
    var seen = Set<Int64>()
    for h in accumulated where seen.insert(h).inserted {
      deduped.append(h)
    }
    return deduped
  }

  @discardableResult
  internal func endUpdateBatch(merging extra: [Int64] = []) -> [Int64] {
    let deduped = takeUpdateBatchHandles(merging: extra)
    guard !deduped.isEmpty else { return [] }
    notifyNodesChanged(deduped)
    return deduped
  }

  internal func deliverNodesChanged(_ handles: [Int64]) {
    guard !handles.isEmpty else { return }
    let box = flatRuntimeBox
    box.lock.lock()
    let listeners = Array(box.nodeChangeListeners.values)
    let sink = box.flatScreenUpdateSink
    box.lock.unlock()
    for listener in listeners {
      listener(handles)
    }
    sink?(handles)
  }

  internal func notifyNodesChanged(_ handles: [Int64]) {
    guard !handles.isEmpty else { return }
    let box = flatRuntimeBox
    box.lock.lock()
    if box.batchingDepth > 0 {
      box.batchedHandles.append(contentsOf: handles)
      box.lock.unlock()
      return
    }
    let prepareHook = box.backgroundPrepareHook
    let listeners = Array(box.nodeChangeListeners.values)
    let sink = box.flatScreenUpdateSink
    box.lock.unlock()
    if !Thread.isMainThread, let prepareHook {
      let vp = getRawPointerOrZero()
      if vp != 0 {
        prepareHook(vp, handles)
      }
    }
    for listener in listeners {
      listener(handles)
    }
    sink?(handles)
  }

  internal var treePatchesEvents: AnyPublisher<(handles: [Int64], generationChanged: Bool), Never> {
    flatRuntimeBox.treePatchesSubject.eraseToAnyPublisher()
  }

  internal func notifyTreePatchesApplied(_ handles: [Int64], generationChanged: Bool) {
    let box = flatRuntimeBox
    box.lock.lock()
    nonisolated(unsafe) let subject = box.treePatchesSubject
    nonisolated(unsafe) let sink =
      generationChanged && handles.isEmpty ? box.flatScreenUpdateSink : nil
    box.lock.unlock()
    if Thread.isMainThread {
      subject.send((handles: handles, generationChanged: generationChanged))
      sink?([])
    } else {
      DispatchQueue.main.async {
        subject.send((handles: handles, generationChanged: generationChanged))
        sink?([])
      }
    }
  }

  /// Writes a string state key to `stateStore` (if provided) and reconciles it through
  /// `applyChangedKeysFast`, notifying flat listeners and `FlatScreenView` in place.
  @discardableResult
  public func applyStateString(
    key: String,
    value: String,
    stateStore: StateStore? = nil
  ) -> [Int64] {
    stateStore?.setState(key: key, value: value)
    return applyChangedKeysFast([key])
  }

  /// Writes an integer state key to `stateStore` (if provided) and reconciles it through
  /// `applyChangedKeysFast`.
  @discardableResult
  public func applyStateLong(
    key: String,
    value: Int64,
    stateStore: StateStore? = nil
  ) -> [Int64] {
    stateStore?.setState(key: key, value: String(value))
    return applyChangedKeysFast([key])
  }

  /// Writes a floating-point state key to `stateStore` (if provided) and reconciles it through
  /// `applyChangedKeysFast`.
  @discardableResult
  public func applyStateDouble(
    key: String,
    value: Double,
    stateStore: StateStore? = nil
  ) -> [Int64] {
    stateStore?.setState(key: key, value: String(value))
    return applyChangedKeysFast([key])
  }

  /// Writes a boolean state key to `stateStore` (if provided) and reconciles it through
  /// `applyChangedKeysFast`.
  @discardableResult
  public func applyStateBool(
    key: String,
    value: Bool,
    stateStore: StateStore? = nil
  ) -> [Int64] {
    stateStore?.setState(key: key, value: value ? "true" : "false")
    return applyChangedKeysFast([key])
  }
}

/// Result of `FlatScreenView.prebuildLayout(...)` holding the pre-reconciled `AetherHostState` and
/// pre-built `FlatScene` (plus any pre-built `FlatScrollView` mounts) for zero-wait attachment on
/// the main thread.
public final class PrebuiltScreenLayout: @unchecked Sendable {
  public let viewportState: AetherHostState
  internal let flatScene: FlatScene?
  internal let params: FlatSceneParams?
  internal let rootScrollMount: Bool
  internal let scrollMounts: [Int64: PrebuiltFlatScrollMount]
  public let route: String
  internal var consumed: Bool = false

  internal init(
    viewportState: AetherHostState,
    flatScene: FlatScene?,
    params: FlatSceneParams?,
    route: String,
    rootScrollMount: Bool = false,
    scrollMounts: [Int64: PrebuiltFlatScrollMount] = [:]
  ) {
    self.viewportState = viewportState
    self.flatScene = flatScene
    self.params = params
    self.rootScrollMount = rootScrollMount
    self.scrollMounts = scrollMounts
    self.route = route
  }

  deinit {
    guard !consumed else { return }
    flatScene?.releaseNative()
    for (_, m) in scrollMounts {
      m.releaseIfUnconsumed()
    }
  }
}

#if canImport(UIKit)
  /// Top-level `UIView` host for an Aether screen that renders flat-eligible screens directly through
  /// a single `FlatHostView` (`c_upb_build_flat_scene` / `c_upb_build_and_diff_flat_scene`),
  /// mounting bounded-height vertical `SCROLL_VIEW` leaves as native `FlatScrollView` subviews and
  /// falling back to `AetherHost` only when the screen root declines flat rendering.
  ///
  /// Mirrors Android's `FlatScreenView.kt`.
  @MainActor
  public final class FlatScreenView: UIView, FlatNativeMounts {
    nonisolated private static let maxRememberedWidths = 256
    nonisolated private static let lazyColdBootPrewarmItems = 16
    nonisolated private static let measuredWidthsLock = NSLock()
    nonisolated(unsafe) private static var lastMeasuredWidths: [String: Int32] = [:]

    nonisolated internal static func rememberedMeasuredWidth(forKey key: String) -> Int32? {
      guard !key.isEmpty else { return nil }
      measuredWidthsLock.lock()
      defer { measuredWidthsLock.unlock() }
      return lastMeasuredWidths[key]
    }

    nonisolated internal static func rememberMeasuredWidth(_ widthPx: Int32, forKey key: String) {
      guard !key.isEmpty, widthPx > 0 else { return }
      measuredWidthsLock.lock()
      defer { measuredWidthsLock.unlock() }
      if lastMeasuredWidths[key] == widthPx { return }
      if lastMeasuredWidths.count >= maxRememberedWidths {
        lastMeasuredWidths.removeAll(keepingCapacity: true)
      }
      lastMeasuredWidths[key] = widthPx
    }

    nonisolated internal static func clearRememberedMeasuredWidthsForTest() {
      measuredWidthsLock.lock()
      lastMeasuredWidths.removeAll()
      measuredWidthsLock.unlock()
    }

    nonisolated private static func resolveMeasuredWidthKey(vp: Int64, route: String?) -> String {
      if vp != 0 {
        let root = c_upb_tree_root(vp)
        if root != -1 {
          let rootId = UpbNode(handle: root).id(vp: vp)
          if !rootId.isEmpty {
            return rootId
          }
        }
      }
      if let route, !route.isEmpty, route != "default_static" {
        return route
      }
      return route ?? ""
    }

    public private(set) var viewportState: AetherHostState
    public let stateStore: StateStore
    public let layoutCache: LayoutCache
    public weak var navigationListener: NavigationListener?
    public var scriptModule: String?
    public var trust: RouteTrust
    /// The host-driven history this screen's NAVIGATE commands record into (`RouterRegistry`).
    public let router: Router
    /// The core native asset scope of the viewports this screen parses into: 0 for the host, or a
    /// developer host's origin session's id (`NativeAssetSessions.begin()`), so styles and tokens a
    /// session's layout carries land in the session's scope and are refused once it has closed.
    public let nativeAssetScope: UInt64
    public var density: Float = 1.0

    private var seededEnvironment = false
    private var appliedRoute: String?
    private var loadedScriptModule: String?
    private var lastLayoutWidth: Int32 = -1
    private var lastLayoutHeight: Int32 = -1
    private var lastRootHandle: Int64 = -1
    private var suppressStateUpdateSink = false
    private var fallbackLogged = false

    private var prebuiltPtr: Int64 = 0
    private var prebuiltSceneBox: FlatScene?
    private var prebuiltRootScroll: Bool = false
    private var prebuiltScrollMounts: [Int64: PrebuiltFlatScrollMount] = [:]
    private var prebuiltWidthPx: Int32 = -1
    private var prebuiltDensity: Float = 1.0
    private var prebuiltDark: Bool = false
    private var prebuiltFontScale: Float = -1
    private var prebuiltIsRtl: Bool = false
    private var prebuiltVp: Int64 = 0
    private var prebuiltRoot: Int64 = -1

    /// Retained native scene for in-place diff updates (`c_upb_build_and_diff_flat_scene`).
    private var retainedScene: FlatScene?
    private var diffMeta = [Int64](repeating: 0, count: 4)
    private var hostGeneration: Int32 = -1
    private var hostRevision: Int64 = -1
    private var hostParams: FlatSceneParams?
    private var scrollMounts: [ObjectIdentifier: (view: FlatScrollView, handle: Int64)] = [:]

    /// Direct `FlatScrollView` mount when the screen root itself is a sized vertical `SCROLL_VIEW`.
    private var rootMount: FlatScrollView?
    private var rootMountHandle: Int64 = -1
    private var rootMountVp: Int64 = 0
    private var rootMountRefusedHandle: Int64 = -1

    private final class ScreenBackgroundPrepareState: @unchecked Sendable {
      let lock = NSLock()
      weak var viewportState: AetherHostState? = nil
      weak var stateStore: StateStore? = nil
      var canDrainDirectly: Bool = false
      var params: FlatSceneParams? = nil
      var scrollViews: [FlatScrollView] = []
      var scrollMountHandles: [Int64] = []
      var isRootScroll: Bool = false
    }

    private let bgPrepareState = ScreenBackgroundPrepareState()
    nonisolated private static let stateUpdateQueue = DispatchQueue(
      label: "com.google.aether.flat.state_update",
      qos: .userInitiated
    )

    private var flatHost: FlatHostView?
    private var fallbackController: UIHostingController<AetherHost>?
    private var hybridPool: FlatHybridViewPool?
    private var drainCancellable: AnyCancellable?
    private var patchTriggerCancellable: AnyCancellable?

    /// `true` when the current screen is rendered by `FlatHostView` or a direct `rootMount`
    /// (`FlatScrollView`) rather than the `AetherHost` fallback.
    public private(set) var showingFlat: Bool = false

    /// Fallback reason bitmask (`FLAT_REASON_*` | `SCENE_FALLBACK_*`) from the latest `tryBindFlat`,
    /// or `0` when `showingFlat` is `true`.
    public private(set) var lastFallbackReasons: Int32 = 0

    /// Optional override for dark mode in tests; when `nil`, reads `traitCollection.userInterfaceStyle`
    /// or `stateStore.getState(key: "sys.theme")`.
    internal var darkOverride: Bool?

    /// Exposed for unit tests to inspect the underlying `FlatHostView`.
    internal var flatHostForTest: FlatHostView? { flatHost }

    /// Exposed for unit tests to inspect the direct root `FlatScrollView` mount when the screen root
    /// is itself a vertical `SCROLL_VIEW`.
    internal var rootScrollMountForTest: FlatScrollView? { rootMount }

    /// Currently bound `FlatScene` when `showingFlat` is `true`.
    internal var flatScene: FlatScene? { flatHost?.scene ?? retainedScene }

    /// Underlying `UIHostingController<AetherHost>` when the screen fell back to SwiftUI.
    internal var hostingFallbackController: UIHostingController<AetherHost>? {
      fallbackController
    }

    public init(
      frame: CGRect = .zero,
      viewportState: AetherHostState = AetherHostState(),
      stateStore: StateStore = StateStore(),
      layoutCache: LayoutCache = LayoutCache(),
      trust: RouteTrust = .hostOwned,
      navigationListener: NavigationListener? = nil,
      scriptModule: String? = nil,
      router: Router = .shared,
      nativeAssetScope: UInt64 = 0
    ) {
      self.viewportState = viewportState
      self.stateStore = stateStore
      self.layoutCache = layoutCache
      self.trust = trust
      self.navigationListener = navigationListener
      self.scriptModule = scriptModule
      self.router = router
      self.nativeAssetScope = nativeAssetScope
      super.init(frame: frame)
      MemoryPressure.installIfNeeded()
      // The same per-session inputs `AetherHost` takes, so a session drawn on the flat path is
      // isolated exactly as on the canvas path.
      viewportState.setNativeAssetScope(scope: nativeAssetScope)
      RouterRegistry.shared.register(router, for: stateStore)
      RouteTrustRegistry.shared.register(trust, for: stateStore)
      ViewportRegistry.shared.register(viewportState, for: stateStore)
      installStateObservers()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    deinit {
      if prebuiltPtr != 0 {
        NativeReaper.releaseFlatScene(prebuiltPtr)
        prebuiltPtr = 0
      }
      prebuiltSceneBox?.releaseNative()
      for (_, m) in prebuiltScrollMounts {
        m.releaseIfUnconsumed()
      }
      retainedScene?.releaseNative()
    }

    /// Runs the shown screen's lifecycle scope passes (STATE_SEMANTICS.md §11.1) with this screen's
    /// trust and the shared engine deriving, and returns the keys their actions wrote (empty when no
    /// scope moved) for the caller to apply with the batch.
    private func settleLifecycleScopes() -> [String] {
      let moved = LifecycleScopes.settle(
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: activeDerivationRoute,
        trust: trust,
        scheduler: nil
      )
      return moved ? stateStore.pollStateChanges().map(\.key) : []
    }

    /// The shown screen is leaving: its live lifecycle scopes' teardowns run now.
    private func leaveLifecycleScopes() {
      LifecycleScopes.leave(
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: activeDerivationRoute,
        trust: trust,
        scheduler: nil
      )
    }

    /// Releases all retained scenes, pooled views, and state observers.
    public func release() {
      leaveLifecycleScopes()
      drainCancellable?.cancel()
      drainCancellable = nil
      patchTriggerCancellable?.cancel()
      patchTriggerCancellable = nil
      viewportState.flatScreenUpdateSink = nil
      viewportState.backgroundPrepareHook = nil
      releasePrebuilt()
      releaseRetainedScene()
      releaseRootMount()
      rootMountRefusedHandle = -1
      scrollMounts.removeAll()
      syncBackgroundPrepareState()
      flatHost?.unbind()
      flatHost?.releaseHybridPool()
      flatHost?.removeFromSuperview()
      flatHost = nil
      hybridPool?.releaseAll()
      hybridPool = nil
      fallbackController?.view.removeFromSuperview()
      fallbackController = nil
      fallbackLogged = false
      showingFlat = false
    }

    private var hasMountedSwiftUIContent: Bool {
      if fallbackController != nil { return true }
      if flatHost?.hasSwiftUIHybridMounts == true { return true }
      if rootMount?.hasMountedSwiftUICells == true { return true }
      for (_, entry) in scrollMounts where entry.view.hasMountedSwiftUICells {
        return true
      }
      return false
    }

    /// Convenience state update helper that writes `key = value` to `stateStore` and reconciles
    /// `viewportState` in place.
    @discardableResult
    public func applyStateString(key: String, value: String) -> [Int64] {
      let changed = viewportState.applyStateString(key: key, value: value, stateStore: stateStore)
      if showingFlat, !viewportState.hasStateDerivation, !hasMountedSwiftUIContent {
        _ = stateStore.pollStateChanges()
      }
      return changed
    }

    @discardableResult
    public func applyStateLong(key: String, value: Int64) -> [Int64] {
      let changed = viewportState.applyStateLong(key: key, value: value, stateStore: stateStore)
      if showingFlat, !viewportState.hasStateDerivation, !hasMountedSwiftUIContent {
        _ = stateStore.pollStateChanges()
      }
      return changed
    }

    @discardableResult
    public func applyStateDouble(key: String, value: Double) -> [Int64] {
      let changed = viewportState.applyStateDouble(key: key, value: value, stateStore: stateStore)
      if showingFlat, !viewportState.hasStateDerivation, !hasMountedSwiftUIContent {
        _ = stateStore.pollStateChanges()
      }
      return changed
    }

    @discardableResult
    public func applyStateBool(key: String, value: Bool) -> [Int64] {
      let changed = viewportState.applyStateBool(key: key, value: value, stateStore: stateStore)
      if showingFlat, !viewportState.hasStateDerivation, !hasMountedSwiftUIContent {
        _ = stateStore.pollStateChanges()
      }
      return changed
    }

    /// Executes `mutation` (e.g. `KeyedEntityListSync.diff` + `StateStore.applyStateDelta` +
    /// `AetherHostState.applyChangedKeysFast`) and pre-solves any affected `FlatScene` and mounted
    /// `FlatScrollView` updates off the main thread, returning the deduplicated list of changed node
    /// handles to pass to `applyPreparedStateUpdate(_:)` on the main thread.
    nonisolated public func prepareStateUpdateOnBackground(
      _ mutation: (AetherHostState, StateStore) -> [Int64]
    ) -> [Int64] {
      bgPrepareState.lock.lock()
      let vs = bgPrepareState.viewportState
      let store = bgPrepareState.stateStore
      let canDrainDirectly = bgPrepareState.canDrainDirectly
      bgPrepareState.lock.unlock()
      guard let vs, let store else { return [] }
      vs.beginUpdateBatch()
      let returned = mutation(vs, store)
      if canDrainDirectly {
        _ = store.pollStateChanges()
      }
      let changed = vs.takeUpdateBatchHandles(merging: returned)
      guard !changed.isEmpty else { return [] }
      let vp = vs.getRawPointerOrZero()
      if vp != 0 {
        Self.prepareScenesForUpdateOnBackground(bgState: bgPrepareState, vp: vp, changed: changed)
      }
      return changed
    }

    /// Applies a state update previously prepared by `prepareStateUpdateOnBackground(_:)` on the main
    /// thread.
    public func applyPreparedStateUpdate(_ changed: [Int64]) {
      guard !changed.isEmpty else { return }
      viewportState.deliverNodesChanged(changed)
    }

    /// Queues a composite state mutation (such as `StateStore.applyStateDelta` or
    /// `KeyedEntityListSync.sync` followed by `AetherHostState.applyChangedKeysFast`) to run on the
    /// background state-update queue immediately before pre-solving the updated `FlatScene` and any
    /// mounted `FlatScrollView` updates, leaving only the $O(1)$ apply step on the main thread.
    ///
    /// When `PerfFlags.backgroundSceneBuild` is `false` or this screen is not currently
    /// rendering through the flat path, `mutation` runs synchronously on the main thread.
    public func submitStateUpdate(
      expectLargeBuild: Bool = false,
      mutation: @escaping @Sendable (AetherHostState, StateStore) -> [Int64],
      completion: (@MainActor () -> Void)? = nil
    ) {
      let _ = expectLargeBuild
      let vs = viewportState
      let store = stateStore
      let canDrainDirectly =
        showingFlat && !vs.hasStateDerivation && !hasMountedSwiftUIContent
      guard PerfFlags.backgroundSceneBuild, showingFlat else {
        vs.beginUpdateBatch()
        let returned = mutation(vs, store)
        if canDrainDirectly {
          _ = store.pollStateChanges()
        }
        _ = vs.endUpdateBatch(merging: returned)
        completion?()
        return
      }
      syncBackgroundPrepareState()
      Self.stateUpdateQueue.async { [weak self] in
        guard let self else { return }
        let changed = self.prepareStateUpdateOnBackground(mutation)
        DispatchQueue.main.async { [weak self] in
          self?.applyPreparedStateUpdate(changed)
          completion?()
        }
      }
    }

    private func syncBackgroundPrepareState() {
      var views: [FlatScrollView] = []
      var handles: [Int64] = []
      views.reserveCapacity(scrollMounts.count + (rootMount != nil ? 1 : 0))
      handles.reserveCapacity(scrollMounts.count + (rootMount != nil ? 1 : 0))
      if let rm = rootMount, !views.contains(where: { $0 === rm }) {
        views.append(rm)
        if rootMountHandle > 0 {
          handles.append(rootMountHandle)
        }
      }
      for (_, entry) in scrollMounts {
        if !views.contains(where: { $0 === entry.view }) {
          views.append(entry.view)
        }
        if entry.handle > 0 && !handles.contains(entry.handle) {
          handles.append(entry.handle)
        }
      }
      let canDrain =
        showingFlat && !viewportState.hasStateDerivation && !hasMountedSwiftUIContent
      bgPrepareState.lock.lock()
      bgPrepareState.viewportState = viewportState
      bgPrepareState.stateStore = stateStore
      bgPrepareState.canDrainDirectly = canDrain
      bgPrepareState.params = hostParams
      bgPrepareState.scrollViews = views
      bgPrepareState.scrollMountHandles = handles
      bgPrepareState.isRootScroll = rootMount != nil
      bgPrepareState.lock.unlock()
    }

    nonisolated private static func prepareScenesForUpdateOnBackground(
      bgState: ScreenBackgroundPrepareState,
      vp: Int64,
      changed: [Int64]
    ) {
      guard vp != 0, !changed.isEmpty else { return }
      bgState.lock.lock()
      let params = bgState.params
      let scrollViews = bgState.scrollViews
      let mountHandles = bgState.scrollMountHandles
      let isRootScroll = bgState.isRootScroll
      bgState.lock.unlock()

      FastTextFontRegistry.ensureInitialized()
      if !isRootScroll,
        let p = params,
        p.vp == vp,
        Self.affectsSceneStatic(vp: vp, changed: changed, mountHandles: mountHandles)
      {
        var rootItem = p.item
        _ = withUnsafePointer(to: &rootItem) { ptr in
          c_upb_prefetch_flat_scenes(
            vp,
            ptr,
            1,
            p.widthPx,
            p.density,
            p.fontScale,
            p.isRtl ? 1 : 0,
            p.dark ? 1 : 0,
            PerfFlags.androidNativeTextParity ? 1 : 0
          )
        }
      }
      for sv in scrollViews {
        sv.prepareUpdateOnBackground(vp: vp, changed: changed)
      }
    }

    private func installStateObservers() {
      viewportState.backgroundPrepareHook = { [weak bgState = self.bgPrepareState] vp, changed in
        guard let bgState else { return }
        Self.prepareScenesForUpdateOnBackground(bgState: bgState, vp: vp, changed: changed)
      }
      viewportState.flatScreenUpdateSink = { [weak self] changed in
        guard let self else { return }
        if Thread.isMainThread {
          MainActor.assumeIsolated {
            self.onStateUpdated(changed)
          }
        } else {
          DispatchQueue.main.async {
            self.onStateUpdated(changed)
          }
        }
      }
      drainCancellable = StateChangeDrain.drain(for: stateStore).events.sink { [weak self] event in
        guard let self else { return }
        if Thread.isMainThread {
          MainActor.assumeIsolated {
            self.handleDrainedStateEvent(event)
          }
        } else {
          DispatchQueue.main.async {
            self.handleDrainedStateEvent(event)
          }
        }
      }
      patchTriggerCancellable = NotificationCenter.default.publisher(
        for: RuntimeEnv.stateStorePatchTrigger
      ).sink { [weak self] _ in
        guard let self else { return }
        if Thread.isMainThread {
          MainActor.assumeIsolated {
            self.drainPendingStoreChanges()
          }
        } else {
          DispatchQueue.main.async {
            self.drainPendingStoreChanges()
          }
        }
      }
    }

    private func runDerivation(engine: AotEngine, route: String) {
      let ns = route.isEmpty ? "default_static" : route
      let bytes = engine.runStateDerivationAndFlushInNamespace(
        viewportState: viewportState, namespaceId: ns)
      dispatchScriptExecutionPluginCalls(
        responseBytes: bytes, engine: engine, trust: trust, stateStore: stateStore,
        navigationListener: navigationListener, layoutCache: layoutCache, namespace: ns)
    }

    private func evalScriptModule(_ script: String, engine: AotEngine, route: String) {
      let ns = route.isEmpty ? "default_static" : route
      let bytes = engine.evaluateScriptModule(
        script: script, namespaceId: ns, isTrusted: trust.isTrusted)
      dispatchScriptExecutionPluginCalls(
        responseBytes: bytes, engine: engine, trust: trust, stateStore: stateStore,
        navigationListener: navigationListener, layoutCache: layoutCache, namespace: ns)
    }

    private var activeDerivationRoute: String {
      (appliedRoute?.isEmpty == false ? appliedRoute! : nil)
        ?? (!trust.currentRoute.isEmpty ? trust.currentRoute : "default_static")
    }

    private func handleDrainedStateEvent(_ event: StateChangeDrain.Event) {
      guard showingFlat else { return }
      let eventKeys = event.changes.map(\.key)
      let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
      if viewportState.hasStateDerivation && !event.isDerived {
        runDerivation(engine: engine, route: activeDerivationRoute)
        let derived = stateStore.pollStateChanges()
        let allKeys = Array(Set(eventKeys + derived.map(\.key) + settleLifecycleScopes()))
        if !allKeys.isEmpty {
          _ = viewportState.applyChangedKeysFast(allKeys)
        }
      } else {
        let allKeys = Array(Set(eventKeys + settleLifecycleScopes()))
        if !allKeys.isEmpty {
          _ = viewportState.applyChangedKeysFast(allKeys)
        }
      }
    }

    /// Explicitly drains any pending `StateStore` changes into `viewportState` and refreshes the
    /// flat screen scene if needed.
    public func drainPendingStoreChanges() {
      guard showingFlat else { return }
      let changes = stateStore.pollStateChanges()
      guard !changes.isEmpty else { return }
      let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
      if viewportState.hasStateDerivation {
        runDerivation(engine: engine, route: activeDerivationRoute)
      }
      let derived = stateStore.pollStateChanges()
      let keys = Array(Set((changes + derived).map(\.key) + settleLifecycleScopes()))
      if !keys.isEmpty {
        _ = viewportState.applyChangedKeysFast(keys)
      }
    }

    private func onStateUpdated(_ changed: [Int64] = []) {
      guard showingFlat, !suppressStateUpdateSink else { return }
      let w = Int32(bounds.width.rounded(.down))
      let h = Int32(bounds.height.rounded(.down))
      guard w > 0 && h > 0 else { return }
      if !changed.isEmpty {
        let vp = viewportState.getRawPointerOrZero()
        if vp != 0 && !affectsScene(vp: vp, changed: changed) {
          return
        }
      }
      if !tryBindFlat(widthPx: w, heightPx: h) {
        showFallback()
      }
    }

    /// Returns `true` when at least one handle in `changed` lies outside any mounted
    /// `FlatScrollView` leaf (and therefore affects the root screen scene). Any descendant handle
    /// inside a mounted `FlatScrollView` was already handled in place by that scroll view's
    /// `nodeChangeListeners` callback.
    private func affectsScene(vp: Int64, changed: [Int64]) -> Bool {
      guard !scrollMounts.isEmpty else { return true }
      let mountHandles = scrollMounts.values.map(\.handle)
      return Self.affectsSceneStatic(vp: vp, changed: changed, mountHandles: mountHandles)
    }

    nonisolated private static func affectsSceneStatic(
      vp: Int64,
      changed: [Int64],
      mountHandles: [Int64]
    ) -> Bool {
      guard !mountHandles.isEmpty else { return true }
      let maxWalk = 256
      outer: for h in changed {
        var cur = h
        var depth = 0
        while cur != -1 && cur != 0 && depth < maxWalk {
          if cur != h && mountHandles.contains(cur) {
            continue outer
          }
          cur = c_upb_tree_parent(vp, cur)
          depth += 1
        }
        return true
      }
      return false
    }

    /// Applies `layoutBytes` for `route`, runs initial state derivation, and (if `prebuildWidthPx > 0`,
    /// this view already has bounds, or a previous measured width is remembered for this screen)
    /// builds and binds the flat screen scene immediately.
    public func setLayout(
      route: String = "default_static", layoutBytes: Data, prebuildWidthPx: Int32 = 0
    ) {
      releasePrebuilt()
      releaseRootMount()
      rootMountRefusedHandle = -1
      suppressStateUpdateSink = true
      seedEnvironment()
      applyRouteLayout(route: route, layoutBytes: layoutBytes)
      let w = Int32(bounds.width.rounded(.down))
      let h = Int32(bounds.height.rounded(.down))
      if w > 0 && h > 0 {
        seedViewportSize(widthPx: w, heightPx: h)
        suppressStateUpdateSink = false
        rebindForCurrentSize(widthPx: w, heightPx: h)
      } else {
        suppressStateUpdateSink = false
        let effectiveWidthPx: Int32
        if prebuildWidthPx > 0 {
          effectiveWidthPx = prebuildWidthPx
        } else {
          let vp = viewportState.getRawPointerOrZero()
          let key = Self.resolveMeasuredWidthKey(vp: vp, route: route)
          effectiveWidthPx =
            Self.rememberedMeasuredWidth(forKey: key)
            ?? Self.rememberedMeasuredWidth(forKey: route)
            ?? 0
        }
        if effectiveWidthPx > 0 {
          _ = tryBindFlat(widthPx: effectiveWidthPx, heightPx: 0)
        }
      }
    }

    /// Convenience overload matching `setLayout(payload:route:)`.
    public func setLayout(payload: Data, route: String = "default_static") {
      setLayout(route: route, layoutBytes: payload)
    }

    nonisolated internal static func isRootScrollMount(vp: Int64, root: Int64) -> Bool {
      let node = UpbNode(handle: root)
      return node.isValid
        && ClientNodeType.fromProtoType(node.type(vp: vp)) == .scrollView
        && c_upb_tree_subtree_flat_mode(vp, root) != FLAT_MODE_COMPOSE
        && c_upb_get_flat_downgraded(vp, root) == 0
    }

    nonisolated internal static func scrollNodeQualifiesForNativeMount(
      _ node: UpbNode,
      vp: Int64
    ) -> Bool {
      guard node.isValid, ClientNodeType.fromProtoType(node.type(vp: vp)) == .scrollView else {
        return false
      }
      guard c_upb_tree_subtree_flat_mode(vp, node.handle) != FLAT_MODE_COMPOSE,
        c_upb_get_flat_downgraded(vp, node.handle) == 0
      else {
        return false
      }
      guard node.directionVal(vp: vp) != STACK_DIRECTION_HORIZONTAL else { return false }
      // Scroll primitives (snap, active-item state key, scroll triggers, fade) stay on SwiftUI.
      if node.scrollSnapMode(vp: vp) != ScrollPrimitives.snapNone
        || !node.scrollActiveItemStateKey(vp: vp).isEmpty
        || node.scrollLinkKeys(vp: vp) != nil
        || node.isCollapsingHeaderScroll(vp: vp)
        || node.scrollFadeStartDp(vp: vp) > 0
        || node.scrollFadeEndDp(vp: vp) > 0
      {
        return false
      }
      let hasScrollTriggers = ScrollPrimitives.triggers.contains { t in
        node.typedActions(vp: vp).contains { $0.trigger == t }
      }
      return !hasScrollTriggers
    }

    nonisolated private static func prewarmSceneAssets(
      scene: FlatScene,
      layoutCache: LayoutCache
    ) {
      FastTextFontRegistry.prewarmSceneFonts(
        runs: scene.glyphRuns,
        runsSize: scene.glyphRunsSize
      )
      for i in 0..<scene.stringsSize {
        _ = scene.string(Int32(i))
      }
      _ = FlatImageLoader.prewarmSceneImages(scene: scene, layoutCache: layoutCache)
    }

    nonisolated internal static func planHasPendingRepeaters(
      _ plan: LazyScrollPlan,
      vp: Int64,
      viewportState: AetherHostState
    ) -> Bool {
      guard repeaterWindowingActive(vp: vp, viewportState: viewportState) else { return false }
      let precomputed = PerfFlags.precomputedTreeAndAbi
      for h in plan.observedHandles where h != plan.scrollViewHandle && h != plan.wrapperHandle {
        let node = UpbNode(handle: h)
        let type =
          precomputed
          ? renderFlagsNodeType(node.renderFlags(vp: vp))
          : ClientNodeType.fromProtoType(node.type(vp: vp))
        if type == .each && repeaterPending(h, vp: vp, viewportState: viewportState) > 0 {
          return true
        }
      }
      return false
    }

    nonisolated internal static func eagerPlanQualifies(
      _ plan: LazyScrollPlan,
      vp: Int64
    ) -> Bool {
      guard PerfFlags.flatCanvasLists,
        PerfFlags.fastText,
        !PerfFlags.captureLayoutBounds,
        !ComponentRegistry.shared.hasAnyBuiltInOverride()
      else {
        return false
      }
      for k in 0..<plan.size where !plan.placeholders[k] {
        let itemHandle = plan.itemHandles[k]
        if itemHandle > 0 {
          let node = UpbNode(handle: itemHandle)
          if ((node.renderFlags(vp: vp) & RENDER_FLAG_HAS_ANIMATION) != 0
            && node.hasRootBoundsMoveTrack(vp: vp))
            || c_upb_tree_subtree_flat_mode(vp, itemHandle) != FLAT_MODE_PURE
            || c_upb_get_flat_downgraded(vp, itemHandle) != 0
          {
            return false
          }
        }
      }
      return true
    }

    nonisolated private static func prebuildScrollMount(
      mountHandle: Int64,
      mountWidthPx: Int32,
      vp: Int64,
      viewportState: AetherHostState,
      stateStore: StateStore,
      layoutCache: LayoutCache,
      density: Float,
      fontScale: Float,
      isRtl: Bool,
      dark: Bool
    ) -> PrebuiltFlatScrollMount? {
      let mountNode = UpbNode(handle: mountHandle)
      guard scrollNodeQualifiesForNativeMount(mountNode, vp: vp), mountWidthPx > 0 else {
        return nil
      }
      let isVirtualized = mountNode.scrollVirtualized(vp: vp)
      let explicitlyEager =
        scrollOptsOutOfVirtualization(mountNode, vp: vp)
        || (!PerfFlags.lazyScrollByDefault && !isVirtualized)
      if explicitlyEager {
        for r in scrollPendingRepeaters(mountNode, vp: vp, viewportState: viewportState) {
          viewportState.materializeRepeaterSync(r, more: -1)
        }
      }
      let outcome = planLazyScroll(
        scroll: mountNode,
        vp: vp,
        viewportState: viewportState,
        stateStore: stateStore,
        isVirtualized: isVirtualized,
        isNested: false,
        wasUnwrapped: false,
        allowOptedOut: explicitlyEager,
        layoutDirection: isRtl ? .rightToLeft : .leftToRight,
        observeStateStore: false
      )
      guard let plan = outcome.plan else { return nil }
      let qualifies =
        explicitlyEager
        ? eagerPlanQualifies(plan, vp: vp)
        : flatCanvasQualifies(
          plan: plan,
          vp: vp,
          isVirtualized: isVirtualized,
          hasPendingRepeaters: planHasPendingRepeaters(plan, vp: vp, viewportState: viewportState)
        )
      guard qualifies else { return nil }

      let items = FlatItems.of(plan: plan, vp: vp)
      let rawContentW =
        plan.itemSpan(boundsWidth: CGFloat(mountWidthPx), density: CGFloat(density)).width
      let contentWidthPx = Int32(max(0, rawContentW.rounded(.down)))
      let rev = c_upb_tree_revision(vp)
      var measuredHeightsPx: [Int32]? = nil
      if explicitlyEager && contentWidthPx > 0 {
        var rowHandles: [Int64] = []
        rowHandles.reserveCapacity(plan.size)
        for k in 0..<plan.size where !plan.placeholders[k] && plan.itemHandles[k] > 0 {
          rowHandles.append(plan.itemHandles[k])
        }
        if !rowHandles.isEmpty {
          var outHeights = [Int32](repeating: 0, count: rowHandles.count)
          let ok = rowHandles.withUnsafeBufferPointer { hBuf in
            outHeights.withUnsafeMutableBufferPointer { outBuf in
              c_upb_measure_eager_row_heights(
                vp,
                hBuf.baseAddress,
                Int32(rowHandles.count),
                contentWidthPx,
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
            measuredHeightsPx = outHeights
          }
        } else {
          measuredHeightsPx = []
        }
      }

      let prewarmLimit = min(plan.size, lazyColdBootPrewarmItems)
      var memos: [FlatSceneMemo] = []
      if contentWidthPx > 0 && rev >= 0 {
        memos.reserveCapacity(prewarmLimit)
        var rowMeta = [Int64](repeating: 0, count: 4)
        for k in 0..<prewarmLimit {
          if plan.placeholders[k] { continue }
          let itemHandle = plan.itemHandles[k]
          guard itemHandle > 0,
            c_upb_tree_subtree_flat_mode(vp, itemHandle) != FLAT_MODE_COMPOSE,
            c_upb_get_flat_downgraded(vp, itemHandle) == 0
          else {
            continue
          }
          let itemParams = FlatSceneParams(
            vp: vp,
            item: itemHandle,
            widthPx: contentWidthPx,
            density: density,
            fontScale: fontScale,
            isRtl: isRtl,
            dark: dark
          )
          let rowPtr = rowMeta.withUnsafeMutableBufferPointer { metaBuf in
            c_upb_build_and_diff_flat_scene(
              vp,
              itemHandle,
              contentWidthPx,
              density,
              fontScale,
              isRtl ? 1 : 0,
              dark ? 1 : 0,
              PerfFlags.androidNativeTextParity ? 1 : 0,
              0,
              0,
              metaBuf.baseAddress
            )
          }
          if rowPtr != 0 {
            let built = FlatScene.createRetainedFromMeta(ptr: rowPtr, meta: rowMeta)
            prewarmSceneAssets(scene: built, layoutCache: layoutCache)
            memos.append(FlatSceneMemo(params: itemParams, revision: rev, scene: built))
          }
        }
      }
      return PrebuiltFlatScrollMount(
        node: mountNode,
        plan: plan,
        items: items,
        memos: memos,
        measuredHeightsPx: measuredHeightsPx
      )
    }

    /// Static cold-boot helper that creates and populates a `AetherHostState` and builds its initial
    /// `FlatScene` (and any `FlatScrollView` mounts) off the main thread when eligible.
    nonisolated public static func prebuildLayout(
      payload: Data,
      stateStore: StateStore,
      widthPx: Int32,
      density: Float = 1.0,
      fontScale: Float = 1.0,
      isRtl: Bool = false,
      dark: Bool = false,
      route: String = "default_static",
      scriptModule: String? = nil,
      layoutCache: LayoutCache = LayoutCache(),
      nativeAssetScope: UInt64 = 0,
      trust: RouteTrust? = nil
    ) -> PrebuiltScreenLayout? {
      guard !payload.isEmpty else { return nil }
      let effectiveTrust = (trust ?? RouteTrustRegistry.shared.trust(for: stateStore)).withRoute(
        route)
      stateStore.setRouteTrusted(trusted: effectiveTrust.isTrusted)
      RouteTrustRegistry.shared.register(effectiveTrust, for: stateStore)
      FastTextFontRegistry.ensureInitialized()
      ensureFoundationLocaleFormatter(in: stateStore)
      ensureDeviceAndFallbackLocale(in: stateStore)
      let deviceLocale = resolveDeviceLocaleTag()
      stateStore.beginBatch()
      stateStore.setState(key: "sys.platform", value: "ios")
      stateStore.setState(key: "sys.theme", value: dark ? "dark" : "light")
      stateStore.setState(key: "sys.is_dark", value: dark ? "true" : "false")
      stateStore.setState(key: "sys.dir", value: isRtl ? "rtl" : "ltr")
      stateStore.setState(key: "sys.contrast", value: "normal")
      stateStore.setState(key: "sys.deviceLocale", value: deviceLocale)
      if (stateStore.getState(key: "sys.locale") ?? "").isEmpty {
        stateStore.setState(key: "sys.locale", value: deviceLocale)
      }
      stateStore.setState(key: "sys.font_scale", value: String(format: "%.2f", fontScale))
      stateStore.setState(key: "sys.fontScale", value: String(format: "%.2f", fontScale))
      if widthPx > 0 {
        stateStore.setState(key: "sys.viewport_width", value: "\(widthPx)")
        stateStore.setState(key: "sys.viewport.width", value: "\(widthPx)")
      }
      stateStore.setState(key: "sys.safe_area.top", value: "0")
      stateStore.setState(key: "sys.safe_area.bottom", value: "0")
      stateStore.setState(key: "sys.safe_area.left", value: "0")
      stateStore.setState(key: "sys.safe_area.right", value: "0")
      stateStore.commitBatch()
      _ = stateStore.pollStateChanges()

      let viewport = AetherHostState()
      // Before the parse, which is where a layout's styles and tokens are ingested.
      viewport.setNativeAssetScope(scope: nativeAssetScope)
      viewport.syncRepeaterWindow()
      _ = try? applyAetherLayout(
        bytes: payload,
        viewportState: viewport,
        stateStore: stateStore
      )
      LfhCache.shared.syncNativeAssets()
      let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
      let ns = route.isEmpty ? "default_static" : route
      if let script = scriptModule, !script.isEmpty {
        let modBytes = engine.evaluateScriptModule(
          script: script, namespaceId: ns, isTrusted: effectiveTrust.isTrusted)
        dispatchScriptExecutionPluginCalls(
          responseBytes: modBytes,
          engine: engine,
          trust: effectiveTrust,
          stateStore: stateStore,
          navigationListener: nil,
          layoutCache: layoutCache,
          namespace: ns)
      }
      let derivBytes = engine.runStateDerivationAndFlushInNamespace(
        viewportState: viewport, namespaceId: ns)
      dispatchScriptExecutionPluginCalls(
        responseBytes: derivBytes,
        engine: engine,
        trust: effectiveTrust,
        stateStore: stateStore,
        navigationListener: nil,
        layoutCache: layoutCache,
        namespace: ns)
      let derived = stateStore.pollStateChanges()
      if !derived.isEmpty {
        _ = viewport.applyChangedKeysFast(derived.map(\.key))
      }

      let vp = viewport.getRawPointerOrZero()
      let key = resolveMeasuredWidthKey(vp: vp, route: route)
      let buildWidthPx =
        widthPx > 0
        ? widthPx
        : (rememberedMeasuredWidth(forKey: key) ?? rememberedMeasuredWidth(forKey: route) ?? 0)
      guard vp != 0, buildWidthPx > 0, PerfFlags.flatCanvasLists, PerfFlags.fastText
      else {
        return PrebuiltScreenLayout(
          viewportState: viewport, flatScene: nil, params: nil, route: route)
      }
      let root = c_upb_tree_root(vp)
      guard root != -1,
        c_upb_tree_subtree_flat_mode(vp, root) != FLAT_MODE_COMPOSE,
        c_upb_get_flat_downgraded(vp, root) == 0
      else {
        return PrebuiltScreenLayout(
          viewportState: viewport, flatScene: nil, params: nil, route: route)
      }
      let params = FlatSceneParams(
        vp: vp,
        item: root,
        widthPx: buildWidthPx,
        density: density,
        fontScale: fontScale,
        isRtl: isRtl,
        dark: dark
      )
      var scrollMounts: [Int64: PrebuiltFlatScrollMount] = [:]
      if isRootScrollMount(vp: vp, root: root) {
        if let mount = prebuildScrollMount(
          mountHandle: root,
          mountWidthPx: buildWidthPx,
          vp: vp,
          viewportState: viewport,
          stateStore: stateStore,
          layoutCache: layoutCache,
          density: density,
          fontScale: fontScale,
          isRtl: isRtl,
          dark: dark
        ) {
          scrollMounts[root] = mount
        }
        return PrebuiltScreenLayout(
          viewportState: viewport,
          flatScene: nil,
          params: params,
          route: route,
          rootScrollMount: true,
          scrollMounts: scrollMounts
        )
      }

      var meta = [Int64](repeating: 0, count: 4)
      let ptr = meta.withUnsafeMutableBufferPointer { metaBuf in
        c_upb_build_and_diff_flat_scene(
          vp,
          root,
          buildWidthPx,
          density,
          fontScale,
          isRtl ? 1 : 0,
          dark ? 1 : 0,
          PerfFlags.androidNativeTextParity ? 1 : 0,
          0,
          0,
          metaBuf.baseAddress
        )
      }
      guard ptr != 0 else {
        return PrebuiltScreenLayout(
          viewportState: viewport, flatScene: nil, params: nil, route: route)
      }
      let scene = FlatScene.createRetainedFromMeta(ptr: ptr, meta: meta)
      prewarmSceneAssets(scene: scene, layoutCache: layoutCache)
      if scene.hybridMountCount > 0 {
        for mIdx in 0..<scene.hybridMountCount {
          let mountHandle = scene.mountHandle(mIdx)
          let mountWidthPx = Int32(max(0, Int(scene.mountWidth(mIdx).rounded())))
          if let mount = prebuildScrollMount(
            mountHandle: mountHandle,
            mountWidthPx: mountWidthPx,
            vp: vp,
            viewportState: viewport,
            stateStore: stateStore,
            layoutCache: layoutCache,
            density: density,
            fontScale: fontScale,
            isRtl: isRtl,
            dark: dark
          ) {
            scrollMounts[mountHandle] = mount
          }
        }
      }
      return PrebuiltScreenLayout(
        viewportState: viewport,
        flatScene: scene,
        params: params,
        route: route,
        rootScrollMount: false,
        scrollMounts: scrollMounts
      )
    }

    /// Cold-boot pre-build entry point on an existing `FlatScreenView` instance.
    public func prebuildLayout(
      route: String,
      layoutBytes: Data,
      widthPx: Int32,
      dark: Bool,
      fontScale: Float = 1.0,
      isRtl: Bool = false,
      scriptModule: String? = nil
    ) {
      FastTextFontRegistry.ensureInitialized()
      ensureFoundationLocaleFormatter(in: stateStore)
      ensureDeviceAndFallbackLocale(in: stateStore)
      let deviceLocale = resolveDeviceLocaleTag()
      stateStore.beginBatch()
      stateStore.setState(key: "sys.platform", value: "ios")
      stateStore.setState(key: "sys.theme", value: dark ? "dark" : "light")
      stateStore.setState(key: "sys.is_dark", value: dark ? "true" : "false")
      stateStore.setState(key: "sys.dir", value: isRtl ? "rtl" : "ltr")
      stateStore.setState(key: "sys.contrast", value: "normal")
      stateStore.setState(key: "sys.deviceLocale", value: deviceLocale)
      if (stateStore.getState(key: "sys.locale") ?? "").isEmpty {
        stateStore.setState(key: "sys.locale", value: deviceLocale)
      }
      stateStore.setState(key: "sys.font_scale", value: String(format: "%.2f", fontScale))
      stateStore.setState(key: "sys.fontScale", value: String(format: "%.2f", fontScale))
      if widthPx > 0 {
        stateStore.setState(key: "sys.viewport_width", value: "\(widthPx)")
        stateStore.setState(key: "sys.viewport.width", value: "\(widthPx)")
      }
      stateStore.setState(key: "sys.safe_area.top", value: "0")
      stateStore.setState(key: "sys.safe_area.bottom", value: "0")
      stateStore.setState(key: "sys.safe_area.left", value: "0")
      stateStore.setState(key: "sys.safe_area.right", value: "0")
      stateStore.commitBatch()
      _ = stateStore.pollStateChanges()

      viewportState.syncRepeaterWindow()
      leaveLifecycleScopes()
      appliedRoute = route
      trust = trust.withRoute(route)
      RouteTrustRegistry.shared.register(trust, for: stateStore)
      do {
        try applyAetherLayout(
          bytes: layoutBytes,
          viewportState: viewportState,
          stateStore: stateStore
        )
      } catch {
        RouteTrustRegistry.shared.register(
          .untrusted(route: route, allowedRpc: []), for: stateStore)
        return
      }
      LfhCache.shared.syncNativeAssets()
      let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
      if let script = scriptModule, !script.isEmpty {
        evalScriptModule(script, engine: engine, route: route)
      }
      runDerivation(engine: engine, route: route)
      // The screen's lifecycle scopes mount before its first scene is built (§11.1).
      let derivedKeys = stateStore.pollStateChanges().map(\.key) + settleLifecycleScopes()
      if !derivedKeys.isEmpty {
        _ = viewportState.applyChangedKeysFast(derivedKeys)
      }

      let vp = viewportState.getRawPointerOrZero()
      let key = Self.resolveMeasuredWidthKey(vp: vp, route: route)
      let buildWidthPx =
        widthPx > 0
        ? widthPx
        : (Self.rememberedMeasuredWidth(forKey: key)
          ?? Self.rememberedMeasuredWidth(forKey: route) ?? 0)
      guard buildWidthPx > 0, PerfFlags.flatCanvasLists, PerfFlags.fastText else {
        return
      }
      guard vp != 0 else { return }
      let root = c_upb_tree_root(vp)
      guard root != -1,
        c_upb_tree_subtree_flat_mode(vp, root) != FLAT_MODE_COMPOSE,
        c_upb_get_flat_downgraded(vp, root) == 0
      else { return }

      let buildDensity = self.density
      var builtScene: FlatScene? = nil
      var builtRootScroll = false
      var builtScrollMounts: [Int64: PrebuiltFlatScrollMount] = [:]
      if Self.isRootScrollMount(vp: vp, root: root) {
        builtRootScroll = true
        if let mount = Self.prebuildScrollMount(
          mountHandle: root,
          mountWidthPx: buildWidthPx,
          vp: vp,
          viewportState: viewportState,
          stateStore: stateStore,
          layoutCache: layoutCache,
          density: buildDensity,
          fontScale: fontScale,
          isRtl: isRtl,
          dark: dark
        ) {
          builtScrollMounts[root] = mount
        }
      } else {
        var meta = [Int64](repeating: 0, count: 4)
        let ptr = meta.withUnsafeMutableBufferPointer { metaBuf in
          c_upb_build_and_diff_flat_scene(
            vp,
            root,
            buildWidthPx,
            buildDensity,
            fontScale,
            isRtl ? 1 : 0,
            dark ? 1 : 0,
            PerfFlags.androidNativeTextParity ? 1 : 0,
            0,
            0,
            metaBuf.baseAddress
          )
        }
        if ptr != 0 {
          let scene = FlatScene.createRetainedFromMeta(ptr: ptr, meta: meta)
          Self.prewarmSceneAssets(scene: scene, layoutCache: layoutCache)
          if scene.hybridMountCount > 0 {
            for mIdx in 0..<scene.hybridMountCount {
              let mountHandle = scene.mountHandle(mIdx)
              let mountWidthPx = Int32(max(0, Int(scene.mountWidth(mIdx).rounded())))
              if let mount = Self.prebuildScrollMount(
                mountHandle: mountHandle,
                mountWidthPx: mountWidthPx,
                vp: vp,
                viewportState: viewportState,
                stateStore: stateStore,
                layoutCache: layoutCache,
                density: buildDensity,
                fontScale: fontScale,
                isRtl: isRtl,
                dark: dark
              ) {
                builtScrollMounts[mountHandle] = mount
              }
            }
          }
          builtScene = scene
        }
      }

      MainActor.assumeIsolated {
        self.seededEnvironment = true
        self.appliedRoute = route
        self.loadedScriptModule = scriptModule ?? self.scriptModule
        self.releasePrebuilt()
        if builtScene != nil || builtRootScroll {
          self.prebuiltSceneBox = builtScene
          self.prebuiltRootScroll = builtRootScroll
          self.prebuiltScrollMounts = builtScrollMounts
          self.prebuiltWidthPx = buildWidthPx
          self.prebuiltDensity = buildDensity
          self.prebuiltDark = dark
          self.prebuiltFontScale = fontScale
          self.prebuiltIsRtl = isRtl
          self.prebuiltVp = vp
          self.prebuiltRoot = root
        } else {
          for (_, m) in builtScrollMounts {
            m.releaseIfUnconsumed()
          }
        }
      }
    }

    /// Consumes a `PrebuiltScreenLayout` produced by `FlatScreenView.prebuildLayout(...)`.
    public func consumePrebuiltLayout(
      _ prebuilt: PrebuiltScreenLayout,
      payload: Data? = nil,
      route: String? = nil
    ) {
      prebuilt.consumed = true
      releasePrebuilt()
      releaseRetainedScene()
      releaseRootMount()
      rootMountRefusedHandle = -1
      viewportState.flatScreenUpdateSink = nil
      viewportState = prebuilt.viewportState
      viewportState.setNativeAssetScope(scope: nativeAssetScope)
      ViewportRegistry.shared.register(viewportState, for: stateStore)
      installStateObservers()
      seededEnvironment = true
      let resolvedRoute = route ?? prebuilt.route
      appliedRoute = resolvedRoute
      trust = trust.withRoute(resolvedRoute)
      RouteTrustRegistry.shared.register(trust, for: stateStore)

      prebuiltScrollMounts = prebuilt.scrollMounts
      prebuiltRootScroll = prebuilt.rootScrollMount
      if let params = prebuilt.params {
        prebuiltSceneBox = prebuilt.flatScene
        prebuiltWidthPx = params.widthPx
        prebuiltDensity = params.density
        density = params.density
        prebuiltDark = params.dark
        prebuiltFontScale = params.fontScale
        prebuiltIsRtl = params.isRtl
        prebuiltVp = params.vp
        prebuiltRoot = params.item
      }
      consumePrebuiltLayout()
    }

    /// Consumes a scene built by `prebuildLayout` on the main thread.
    public func consumePrebuiltLayout() {
      if !seededEnvironment { seedEnvironment() }
      let w = Int32(bounds.width.rounded(.down))
      let h = Int32(bounds.height.rounded(.down))
      if w > 0 && h > 0 {
        seedViewportSize(widthPx: w, heightPx: h)
        rebindForCurrentSize(widthPx: w, heightPx: h)
      } else if prebuiltWidthPx > 0 {
        _ = tryBindFlat(widthPx: prebuiltWidthPx, heightPx: 0)
      }
    }

    private func releasePrebuiltScrollMounts() {
      guard !prebuiltScrollMounts.isEmpty else { return }
      for (_, m) in prebuiltScrollMounts {
        m.releaseIfUnconsumed()
      }
      prebuiltScrollMounts.removeAll()
    }

    private func releasePrebuilt(keepScrollMounts: Bool = false) {
      let ptr = prebuiltPtr
      if ptr != 0 {
        prebuiltPtr = 0
        NativeReaper.releaseFlatScene(ptr)
      }
      prebuiltSceneBox?.releaseNative()
      prebuiltSceneBox = nil
      prebuiltRootScroll = false
      if !keepScrollMounts {
        releasePrebuiltScrollMounts()
        prebuiltVp = 0
      }
      prebuiltWidthPx = -1
      prebuiltRoot = -1
    }

    private func releaseRetainedScene() {
      retainedScene?.releaseNative()
      retainedScene = nil
      hostRevision = -1
      hostParams = nil
    }

    private func currentDark() -> Bool {
      if let override = darkOverride { return override }
      if let sysTheme = stateStore.getState(key: "sys.theme"), !sysTheme.isEmpty {
        return sysTheme == "dark"
      }
      return traitCollection.userInterfaceStyle == .dark
    }

    private func currentFontScale() -> Float {
      if let s = stateStore.getState(key: "sys.font_scale"), let v = Float(s), v > 0 {
        return v
      }
      return 1.0
    }

    private func currentIsRtl() -> Bool {
      if let dir = stateStore.getState(key: "sys.dir"), !dir.isEmpty {
        return dir == "rtl"
      }
      return effectiveUserInterfaceLayoutDirection == .rightToLeft
    }

    private func seedEnvironment() {
      guard !seededEnvironment else { return }
      seededEnvironment = true
      let dark = currentDark()
      let fontScale = currentFontScale()
      let deviceLocale = resolveDeviceLocaleTag()
      ensureFoundationLocaleFormatter(in: stateStore)
      ensureDeviceAndFallbackLocale(in: stateStore)

      stateStore.beginBatch()
      stateStore.setState(key: "sys.platform", value: "ios")
      stateStore.setState(key: "sys.theme", value: dark ? "dark" : "light")
      stateStore.setState(key: "sys.is_dark", value: dark ? "true" : "false")
      stateStore.setState(key: "sys.contrast", value: "normal")
      stateStore.setState(key: "sys.os_version", value: UIDevice.current.systemVersion)
      stateStore.setState(key: "sys.deviceLocale", value: deviceLocale)
      if (stateStore.getState(key: "sys.locale") ?? "").isEmpty {
        stateStore.setState(key: "sys.locale", value: deviceLocale)
      }
      stateStore.setState(key: "sys.font_scale", value: String(format: "%.2f", fontScale))
      stateStore.setState(key: "sys.fontScale", value: String(format: "%.2f", fontScale))
      stateStore.commitBatch()
      let envChanges = stateStore.pollStateChanges()
      if !envChanges.isEmpty {
        _ = viewportState.applyChangedKeysFast(envChanges.map(\.key))
      }
    }

    private func seedViewportSize(widthPx: Int32, heightPx: Int32) {
      guard widthPx != lastLayoutWidth || heightPx != lastLayoutHeight else { return }
      lastLayoutWidth = widthPx
      lastLayoutHeight = heightPx
      let d = max(density, 0.01)
      let widthDp = Int32((Float(widthPx) / d).rounded())
      let heightDp = Int32((Float(heightPx) / d).rounded())
      CanvasViewport.size = CGSize(width: CGFloat(widthDp), height: CGFloat(heightDp))
      stateStore.beginBatch()
      stateStore.setState(key: "sys.viewport_width", value: "\(widthDp)")
      stateStore.setState(key: "sys.viewport_height", value: "\(heightDp)")
      stateStore.setState(key: "sys.viewport.width", value: "\(widthDp)")
      stateStore.setState(key: "sys.viewport.height", value: "\(heightDp)")
      stateStore.setState(key: "sys.safe_area.top", value: "0")
      stateStore.setState(key: "sys.safe_area.bottom", value: "0")
      stateStore.setState(key: "sys.safe_area.left", value: "0")
      stateStore.setState(key: "sys.safe_area.right", value: "0")
      stateStore.commitBatch()
      let sizeChanges = stateStore.pollStateChanges()
      if !sizeChanges.isEmpty {
        _ = viewportState.applyChangedKeysFast(sizeChanges.map(\.key))
      }
    }

    private func applyRouteLayout(route: String, layoutBytes: Data) {
      let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
      guard !layoutBytes.isEmpty else { return }
      viewportState.syncRepeaterWindow()
      leaveLifecycleScopes()
      appliedRoute = route
      trust = trust.withRoute(route)
      RouteTrustRegistry.shared.register(trust, for: stateStore)
      do {
        try applyAetherLayout(
          bytes: layoutBytes,
          viewportState: viewportState,
          stateStore: stateStore
        )
      } catch {
        RouteTrustRegistry.shared.register(
          .untrusted(route: route, allowedRpc: []), for: stateStore)
        return
      }
      LfhCache.shared.syncNativeAssets()
      ensureDeviceAndFallbackLocale(in: stateStore)
      MediaPrewarm.shared.prewarmIfNeeded(vp: viewportState.getRawPointerOrZero())
      if let script = scriptModule, !script.isEmpty, script != loadedScriptModule {
        evalScriptModule(script, engine: engine, route: route)
        loadedScriptModule = script
      }
      runDerivation(engine: engine, route: route)
      // The screen's lifecycle scopes mount before its first scene is built (§11.1).
      let derivedKeys = stateStore.pollStateChanges().map(\.key) + settleLifecycleScopes()
      if !derivedKeys.isEmpty {
        _ = viewportState.applyChangedKeysFast(derivedKeys)
      }
    }

    private func rebindForCurrentSize(widthPx: Int32, heightPx: Int32) {
      let vp = viewportState.getRawPointerOrZero()
      lastRootHandle = vp != 0 ? c_upb_tree_root(vp) : -1
      if tryBindFlat(widthPx: widthPx, heightPx: heightPx) {
        let key = Self.resolveMeasuredWidthKey(vp: vp, route: appliedRoute)
        Self.rememberMeasuredWidth(widthPx, forKey: key)
        if let route = appliedRoute, !route.isEmpty, route != key {
          Self.rememberMeasuredWidth(widthPx, forKey: route)
        }
        return
      }
      showFallback()
    }

    private func updateRootScrollMount(vp: Int64, root: Int64) -> Bool {
      if let existing = rootMount, rootMountHandle == root, rootMountVp == vp {
        existing.applyScrollBackgroundColor(
          node: UpbNode(handle: root),
          vp: vp,
          viewportState: viewportState
        )
        showRootMount(existing)
        return true
      }
      let rev = c_upb_tree_revision(vp)
      if rootMountRefusedHandle == root && rootMountVp == vp && rev == hostRevision {
        return showingFlat
      }
      hostRevision = rev
      releaseRootMount()
      guard let view = create(handle: root, vp: vp) as? FlatScrollView else {
        releasePrebuilt()
        rootMountRefusedHandle = root
        rootMountVp = vp
        lastFallbackReasons = FlatScene.SCENE_FALLBACK_NOT_FLAT | FLAT_REASON_NODE_TYPE_SCROLL
        return false
      }
      releasePrebuilt()
      rootMountRefusedHandle = -1
      rootMount = view
      rootMountHandle = root
      rootMountVp = vp
      lastFallbackReasons = 0
      addSubview(view)
      showRootMount(view)
      return true
    }

    private func showRootMount(_ view: FlatScrollView) {
      if let host = flatHost {
        if host.scene != nil { host.unbind() }
        host.isHidden = true
      }
      releaseRetainedScene()
      fallbackController?.view.isHidden = true
      fallbackLogged = false
      view.isHidden = false
      showingFlat = true
      syncBackgroundPrepareState()
      setNeedsLayout()
    }

    private func releaseRootMount() {
      guard let view = rootMount else { return }
      rootMount = nil
      rootMountHandle = -1
      rootMountVp = 0
      view.removeFromSuperview()
      release(view)
      syncBackgroundPrepareState()
    }

    @discardableResult
    private func tryBindFlat(widthPx: Int32, heightPx: Int32) -> Bool {
      guard widthPx > 0 else { return false }
      guard PerfFlags.flatCanvasLists,
        PerfFlags.fastText,
        !PerfFlags.captureLayoutBounds,
        !ComponentRegistry.shared.hasAnyBuiltInOverride()
      else {
        lastFallbackReasons = FlatScene.SCENE_FALLBACK_NOT_FLAT
        releasePrebuilt()
        releaseRetainedScene()
        releaseRootMount()
        return false
      }
      let vp = viewportState.getRawPointerOrZero()
      guard vp != 0 else { return false }
      let gen = c_upb_tree_generation(vp)
      if hostGeneration != -1 && gen != hostGeneration {
        releaseRetainedScene()
        releaseRootMount()
        rootMountRefusedHandle = -1
      }
      hostGeneration = gen
      let root = c_upb_tree_root(vp)
      guard root != -1 else {
        releasePrebuilt()
        releaseRetainedScene()
        releaseRootMount()
        return false
      }
      if Self.isRootScrollMount(vp: vp, root: root) {
        return updateRootScrollMount(vp: vp, root: root)
      }
      releaseRootMount()
      if c_upb_tree_subtree_flat_mode(vp, root) == FLAT_MODE_COMPOSE
        || c_upb_get_flat_downgraded(vp, root) != 0
      {
        lastFallbackReasons =
          Int32(bitPattern: c_upb_tree_subtree_flat_reasons(vp, root))
          | FlatScene.SCENE_FALLBACK_NOT_FLAT
        releasePrebuilt()
        releaseRetainedScene()
        return false
      }

      let dark = currentDark()
      let fontScale = currentFontScale()
      let isRtl = currentIsRtl()
      let curDensity = density
      let params = FlatSceneParams(
        vp: vp,
        item: root,
        widthPx: widthPx,
        density: curDensity,
        fontScale: fontScale,
        isRtl: isRtl,
        dark: dark
      )

      if showingFlat,
        prebuiltSceneBox == nil,
        prebuiltPtr == 0,
        let prevParams = hostParams,
        prevParams == params,
        let existing = retainedScene,
        existing.nativePtr != 0
      {
        let rev = c_upb_tree_revision(vp)
        if rev >= 0 && rev == hostRevision {
          return true
        }
        hostRevision = rev
      }

      let scene: FlatScene
      if let prebuiltScene = prebuiltSceneBox,
        prebuiltVp == vp,
        prebuiltRoot == root,
        prebuiltWidthPx == widthPx,
        prebuiltDensity == curDensity,
        prebuiltDark == dark,
        prebuiltFontScale == fontScale,
        prebuiltIsRtl == isRtl
      {
        prebuiltSceneBox = nil
        releasePrebuilt(keepScrollMounts: true)
        releaseRetainedScene()
        scene = prebuiltScene
        retainedScene = scene
        hostRevision = c_upb_tree_revision(vp)
      } else if prebuiltPtr != 0
        && prebuiltVp == vp
        && prebuiltRoot == root
        && prebuiltWidthPx == widthPx
        && prebuiltDensity == curDensity
        && prebuiltDark == dark
        && prebuiltFontScale == fontScale
        && prebuiltIsRtl == isRtl
      {
        let ptr = prebuiltPtr
        prebuiltPtr = 0
        releasePrebuilt(keepScrollMounts: true)
        releaseRetainedScene()
        scene = FlatScene.createRetained(ptr: ptr)
        retainedScene = scene
        hostRevision = c_upb_tree_revision(vp)
      } else {
        releasePrebuilt()
        FastTextFontRegistry.ensureInitialized()
        let existing = retainedScene
        if let existing, existing.nativePtr != 0 {
          let newPtr = diffMeta.withUnsafeMutableBufferPointer { metaBuf in
            c_upb_build_and_diff_flat_scene(
              vp,
              root,
              widthPx,
              curDensity,
              fontScale,
              isRtl ? 1 : 0,
              dark ? 1 : 0,
              PerfFlags.androidNativeTextParity ? 1 : 0,
              0,
              existing.nativePtr,
              metaBuf.baseAddress
            )
          }
          if newPtr == 0 {
            existing.nativePtr = 0
            retainedScene = nil
            hostRevision = -1
            hostParams = nil
            lastFallbackReasons = Int32(truncatingIfNeeded: diffMeta[1])
            return false
          }
          _ = existing.updateFromPreDiffedNative(newPtr, meta: diffMeta)
          hostRevision = Int64(UInt64(bitPattern: diffMeta[3]) >> 32)
          scene = existing
        } else {
          let newPtr = diffMeta.withUnsafeMutableBufferPointer { metaBuf in
            c_upb_build_and_diff_flat_scene(
              vp,
              root,
              widthPx,
              curDensity,
              fontScale,
              isRtl ? 1 : 0,
              dark ? 1 : 0,
              PerfFlags.androidNativeTextParity ? 1 : 0,
              0,
              0,
              metaBuf.baseAddress
            )
          }
          if newPtr == 0 {
            hostRevision = -1
            hostParams = nil
            lastFallbackReasons = Int32(truncatingIfNeeded: diffMeta[1])
            return false
          }
          scene = FlatScene.createRetainedFromMeta(ptr: newPtr, meta: diffMeta)
          retainedScene = scene
          hostRevision = Int64(UInt64(bitPattern: diffMeta[3]) >> 32)
        }
      }

      hostParams = params
      lastFallbackReasons = 0
      fallbackLogged = false
      let host = obtainFlatHost()
      host.bind(scene: scene, params: params, layoutCache: layoutCache)
      releasePrebuiltScrollMounts()
      host.isHidden = false
      fallbackController?.view.isHidden = true
      showingFlat = true
      syncBackgroundPrepareState()
      setNeedsLayout()
      return true
    }

    private func obtainFlatHost() -> FlatHostView {
      if let existing = flatHost { return existing }
      let env = FlatActionEnv(
        viewportState: viewportState,
        stateStore: stateStore,
        layoutCache: layoutCache,
        navigationListener: navigationListener,
        activeNamespace: activeDerivationRoute,
        routeTrust: trust
      )
      let vs = self.viewportState
      let store = self.stateStore
      let nav = self.navigationListener
      let host = FlatHostView(
        env: env,
        hybridPool: nil,
        useDirectHybridRender: true,
        hybridContent: {
          return { handle, parentHandle, _ in
            AnyView(
              RenderSwiftUINode(
                node: UpbNode(handle: handle),
                viewportState: vs,
                stateStore: store,
                navigationListener: nav,
                parent: parentHandle != 0 && parentHandle != -1
                  ? UpbNode(handle: parentHandle) : nil
              )
            )
          }
        }
      )
      host.nativeMounts = self
      addSubview(host)
      flatHost = host
      return host
    }

    // MARK: - FlatNativeMounts

    func create(handle: Int64, vp: Int64) -> UIView? {
      let node = UpbNode(handle: handle)
      guard Self.scrollNodeQualifiesForNativeMount(node, vp: vp) else {
        return nil
      }
      let prebuiltMount = prebuiltScrollMounts.removeValue(forKey: handle)
      let validPrebuiltMount = (prebuiltMount?.items.vp == vp) ? prebuiltMount : nil
      let plan: LazyScrollPlan
      if let validPrebuiltMount {
        plan = validPrebuiltMount.plan
      } else {
        prebuiltMount?.releaseIfUnconsumed()
        let isVirtualized = node.scrollVirtualized(vp: vp)
        let explicitlyEager =
          scrollOptsOutOfVirtualization(node, vp: vp)
          || (!PerfFlags.lazyScrollByDefault && !isVirtualized)
        if explicitlyEager {
          for r in scrollPendingRepeaters(node, vp: vp, viewportState: viewportState) {
            viewportState.materializeRepeaterSync(r, more: -1)
          }
        }
        let outcome = planLazyScroll(
          scroll: node,
          vp: vp,
          viewportState: viewportState,
          stateStore: stateStore,
          isVirtualized: isVirtualized,
          isNested: false,
          wasUnwrapped: false,
          allowOptedOut: explicitlyEager,
          layoutDirection: currentIsRtl() ? .rightToLeft : .leftToRight,
          observeStateStore: false
        )
        guard let computedPlan = outcome.plan else { return nil }
        let qualifies =
          explicitlyEager
          ? Self.eagerPlanQualifies(computedPlan, vp: vp)
          : flatCanvasQualifies(
            plan: computedPlan,
            vp: vp,
            isVirtualized: isVirtualized,
            hasPendingRepeaters: Self.planHasPendingRepeaters(
              computedPlan, vp: vp, viewportState: viewportState)
          )
        guard qualifies else {
          return nil
        }
        plan = computedPlan
      }
      let rv = FlatScrollView()
      scrollMounts[ObjectIdentifier(rv)] = (view: rv, handle: handle)
      rv.bindDirect(
        node: node,
        vp: vp,
        plan: plan,
        viewportState: viewportState,
        stateStore: stateStore,
        layoutCache: layoutCache,
        navigationListener: navigationListener,
        density: density,
        fontScale: currentFontScale(),
        isRtl: currentIsRtl(),
        dark: currentDark(),
        nodeId: node.id(vp: vp),
        routeTrust: trust,
        prebuilt: validPrebuiltMount
      )
      syncBackgroundPrepareState()
      return rv
    }

    func release(_ view: UIView) {
      scrollMounts.removeValue(forKey: ObjectIdentifier(view))
      (view as? FlatScrollView)?.release()
      syncBackgroundPrepareState()
    }

    private func showFallback() {
      showingFlat = false
      flatHost?.unbind()
      flatHost?.isHidden = true
      releaseRetainedScene()
      releaseRootMount()
      if !fallbackLogged {
        fallbackLogged = true
        let reasonsHex = String(UInt32(bitPattern: lastFallbackReasons), radix: 16)
        NSLog(
          "FlatScreenView: rendering through the SwiftUI fallback, not the flat path (reasons=0x%@)",
          reasonsHex
        )
      }
      let controller =
        fallbackController
        ?? {
          let canvas = AetherHost(
            viewportState: viewportState,
            stateStore: stateStore,
            trust: trust,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            scriptModule: scriptModule,
            router: router
          )
          let hc = UIHostingController(rootView: canvas)
          hc.view.backgroundColor = .clear
          addSubview(hc.view)
          fallbackController = hc
          return hc
        }()
      controller.view.isHidden = false
      setNeedsLayout()
    }

    public override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
      super.traitCollectionDidChange(previousTraitCollection)
      if previousTraitCollection?.userInterfaceStyle != traitCollection.userInterfaceStyle
        || previousTraitCollection?.layoutDirection != traitCollection.layoutDirection
      {
        onStateUpdated()
      }
    }

    public override func layoutSubviews() {
      super.layoutSubviews()
      let w = Int32(bounds.width.rounded(.down))
      let h = Int32(bounds.height.rounded(.down))
      if w > 0 && h > 0 {
        suppressStateUpdateSink = true
        seedEnvironment()
        let vp = viewportState.getRawPointerOrZero()
        let root = vp != 0 ? c_upb_tree_root(vp) : -1
        let sizeChanged = (w != lastLayoutWidth) || (h != lastLayoutHeight)
        let rootChanged = root != lastRootHandle
        if sizeChanged {
          seedViewportSize(widthPx: w, heightPx: h)
        }
        suppressStateUpdateSink = false
        if sizeChanged || rootChanged || (!showingFlat && fallbackController == nil) {
          rebindForCurrentSize(widthPx: w, heightPx: h)
        }
      }
      if showingFlat, let rm = rootMount, !rm.isHidden {
        rm.frame = bounds
        rm.layoutIfNeeded()
      } else if showingFlat, let host = flatHost {
        host.frame = bounds
        host.layoutIfNeeded()
      } else if let hc = fallbackController {
        hc.view.frame = bounds
        hc.view.layoutIfNeeded()
      }
    }
  }
#endif
