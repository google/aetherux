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
import os

extension UpbNode {
  /// The first typed `Action` whose trigger appears in `triggers`, honouring their order as a
  /// priority list. Served from the memoised `typedActions(vp:)`, so accepting several trigger
  /// spellings costs one dictionary hit rather than one decode per spelling.
  func firstProtoAction(forTriggers triggers: [String], vp: Int64) -> ClientAction? {
    let actions = typedActions(vp: vp)
    guard !actions.isEmpty else { return nil }
    for trigger in triggers {
      if let action = actions.first(where: { $0.trigger == trigger }) {
        return action
      }
    }
    return nil
  }
}

/// State-store key listing the ids of the `ERROR_BOUNDARY`s showing their `FALLBACK`, separated by
/// whitespace (README §7 rule 4e). `ErrorBoundaryView` reads it.
let aetherErrorBoundariesKey = "sys.error_boundaries"

/// Whether the `aetherErrorBoundariesKey` value `errored` lists boundary `id`.
func isErroredBoundary(_ errored: String?, id: String?) -> Bool {
  guard let errored, let id, !id.isEmpty else { return false }
  return errored.split(whereSeparator: { $0.isWhitespace }).contains { $0 == id }
}

/// An `ERROR_BOUNDARY`: its primary children, or only its `FALLBACK` while the
/// `sys.error_boundaries` state lists its id (README §7 rule 4e), as Android and web render it.
/// It used to ignore the key and always render the primary children. A view of its own so the
/// key read is a dependency of this scope, and a change re-renders it.
struct ErrorBoundaryView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext

  var body: some View {
    NodeDependencyScope(scopeId: "\(node.id):errorboundary", observesInvalidation: true) {
      boundaryContent
    }
  }

  /// Evaluated inside the scope's recorder frame, so the state read here is attributed to it.
  private var boundaryContent: AnyView {
    let vp = context.vp
    let errored = isErroredBoundary(
      context.stateStore.observedState(key: aetherErrorBoundariesKey), id: node.id(vp: vp))
    return renderChildren(
      of: node, context: context,
      children: node.children(vp: vp).filter { ($0.nodeType(vp: vp) == .fallback) == errored })
  }
}

// MARK: - LAZY_VIEW

/// Fetches a lazy view's layout. `fetch` replaces the network while non-nil; tests only.
enum LazyViewHttp {
  nonisolated(unsafe) static var fetch:
    (@Sendable (URLRequest) async throws -> (Data, URLResponse))?

  static func load(_ request: URLRequest) async throws -> (Data, URLResponse) {
    if let fetch { return try await fetch(request) }
    // A streamed layout's shell, its rest following once the shell is applied (§27 rule 6).
    return try await LayoutStream.load(request)
  }
}

/// Resolves a relative or root-relative `targetUrl` against `activeScreenPath` with URI
/// semantics; absolute `http(s)` URLs come back as they are. Android's `resolveRelativeRouteUrl`.
func resolveRelativeRouteUrl(
  _ targetUrl: String, activeScreenPath: String?, preserveQueryAndFragment: Bool = false
) -> String {
  let target = targetUrl.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !target.isEmpty, case .relative = RouteTrust.classifyScheme(of: target) else {
    return target
  }
  let trimmedBase = activeScreenPath?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
  let lowerBase = trimmedBase.lowercased()
  if (lowerBase.hasPrefix("http://") || lowerBase.hasPrefix("https://")),
    let baseURL = URL(string: trimmedBase),
    let resolved = URL(string: target, relativeTo: baseURL)
  {
    return resolved.absoluteString
  }
  if target.hasPrefix("demo/") || target.hasPrefix("reference_app/") { return "/" + target }
  let base = trimmedBase.isEmpty ? "/demo/tsx/00_overview_hub" : trimmedBase
  let fallback = target.hasPrefix("/") ? target : "/" + target
  guard let baseURL = URL(string: "aether://route" + (base.hasPrefix("/") ? base : "/" + base)),
    let resolved = URL(string: target, relativeTo: baseURL)
  else { return fallback }
  let path = resolved.path
  if path.isEmpty { return fallback }
  guard preserveQueryAndFragment else { return path }
  let query = resolved.query.map { "?\($0)" } ?? ""
  let fragment = resolved.fragment.map { "#\($0)" } ?? ""
  return path + query + fragment
}

/// The id of `node`'s nearest `ERROR_BOUNDARY` ancestor, or nil when it has none (or the boundary
/// has no id, so it cannot be marked).
func nearestErrorBoundaryId(vp: Int64, node: UpbNode) -> String? {
  var parent = node.parent(vp: vp)
  var depth = 0
  while parent.isValid && depth < 256 {
    depth += 1
    if parent.nodeType(vp: vp) == .errorBoundary {
      let id = parent.id(vp: vp)
      return id.isEmpty ? nil : id
    }
    parent = parent.parent(vp: vp)
  }
  return nil
}

/// Adds (`errored`) or removes boundary `id` in `aetherErrorBoundariesKey`.
@MainActor
func markErrorBoundary(_ stateStore: StateStore, id: String, errored: Bool) {
  let current = (stateStore.getState(key: aetherErrorBoundariesKey) ?? "")
    .split(whereSeparator: { $0.isWhitespace }).map(String.init)
  var next = current.filter { $0 != id }
  if errored { next.append(id) }
  if next != current {
    stateStore.setState(key: aetherErrorBoundariesKey, value: next.joined(separator: " "))
  }
}

/// A `LAZY_VIEW`: fetches the layout at its `url` (resolved against the active route, `.pb`
/// appended) into a viewport of its own, and renders that viewport's root in its place; until
/// then, and when the load fails, its own children. A failed load shows the nearest
/// `ERROR_BOUNDARY`'s `FALLBACK` (`sys.error_boundaries`), as web's `lazy_views.ts` triggers its
/// boundary, and a later successful load clears the mark. Android's `lazyViewBuilder`.
///
/// The `url` may be bound (a dynamic `src`): a change cancels the load in flight and loads the
/// new target, keeping the previous layout on screen until the new one is published (no flash,
/// as on the web). The loaded subtree's identity is the `url` it was loaded for, so the swap
/// discards the old subtree's views and state rather than reusing them.
struct LazyView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext

  /// A loaded layout and the `url` it was loaded for.
  private struct Loaded {
    let url: String
    let viewport: AetherHostState
  }

  private struct LoadKey: Equatable {
    let url: String
    let route: String?
    let shouldLoad: Bool
  }

  /// The minimum height of the legacy placeholder, as Android's, when the node sets none.
  static let placeholderMinHeight: CGFloat = 140

  @State private var loaded: Loaded?
  /// Set once the first load starts; a lazy view then loads a new `url` at once. Cleared by an
  /// unload (no `url`), after which it waits to come near again, as on the web.
  @State private var started = false
  /// Whether its own box is within a viewport of the screen (`NearViewportProbe`).
  @State private var selfNear = false
  /// Bumped when the node changes (the core writes a bound `url` into it), so this view reads the
  /// new `url` even when its parent's re-render hands it the same inputs.
  @State private var nodeTick = 0
  @Environment(\.nodeInvalidation) private var nodeInvalidation
  @ObservedObject private var fallbackNear = SuspenseFallbackNear.shared

  var body: some View {
    let _ = nodeTick
    let nodeId = node.id(vp: context.vp)
    let scope = NodeDependencyScope(scopeId: "\(nodeId):lazyview", observesInvalidation: true) {
      content
    }
    if nodeId.isEmpty {
      scope
    } else {
      scope.onReceive(nodeInvalidation.publisher(for: nodeId)) { _ in nodeTick &+= 1 }
    }
  }

  /// Evaluated inside the scope's recorder frame, so the route reads are its dependencies.
  @ViewBuilder
  private var content: some View {
    let vp = context.vp
    let url = node.urlStr(vp: vp) ?? ""
    let store = context.stateStore
    let contextRoute = context.resolvedTrust.currentRoute
    let registryRoute = RouteTrustRegistry.shared.trust(for: store).currentRoute
    let trustRoute = !contextRoute.isEmpty ? contextRoute : registryRoute
    let activeRoute =
      (!trustRoute.isEmpty ? trustRoute : nil)
      ?? store.observedState(key: "_aether_active_route")
      ?? store.observedState(key: "sys.active_route")
      ?? store.observedState(key: "sys.initial_route")
    // The previous target's layout stays up while a new `url` loads.
    let current = loaded
    let subVp = current?.viewport.getRawPointerOrZero() ?? 0
    let root: UpbNode? = subVp != 0 ? upbRoot(vp: subVp) : nil
    // Lazy (the default) waits for the view to come within a viewport of the screen; `eager`
    // loads at mount (STATE_SEMANTICS.md "Lazy view loading"). In a pending SUSPENSE's hidden
    // content the view has no box of its own: the FALLBACK on screen in its place decides.
    let waitsForViewport = lazyViewWaitsForViewport(node.loadingStrategyVal(vp: vp))
    let hidingCandidates =
      waitsForViewport && !started ? hidingSuspenseCandidates(vp: vp, node: node) : []
    let hiddenBy =
      hidingCandidates.isEmpty
      ? nil
      : hidingSuspenseId(
        store.observedState(key: aetherSuspensePendingKey), candidates: hidingCandidates)
    let near =
      hiddenBy.map {
        fallbackNear.near[SuspenseFallbackNear.key(vp: vp, suspenseId: $0)] == true
      } ?? selfNear
    let shouldLoad = !waitsForViewport || started || near
    Group {
      if let current, let root, root.isValid {
        let _ = current.viewport.inheritTextFrom(
          parent: context.viewportState, nodeHandle: node.handle)
        let revision = UInt64(bitPattern: c_upb_tree_revision(subVp))
        subtreeRoot(current.viewport, root: root, revision: revision)
          .id(current.url)
          .onAppear { attachSubViewport(current.viewport) }
      } else {
        renderChildren(of: node, context: context)
          .frame(
            minHeight: node.minHeightCgFloat(vp: vp, viewportState: context.viewportState)
              ?? Self.placeholderMinHeight,
            alignment: .topLeading)
      }
    }
    // Watches its own box until it comes near (its global frame, scroll offsets included).
    .modifier(
      NearViewportProbe(isEnabled: !shouldLoad && hiddenBy == nil) { isNear in
        if selfNear != isNear { selfNear = isNear }
      }
    )
    .task(id: LoadKey(url: url, route: activeRoute, shouldLoad: shouldLoad)) {
      await load(url: url, activeRoute: activeRoute, shouldLoad: shouldLoad)
    }
    // A disposed lazy view's load can no longer hold its suspense pending.
    .onDisappear {
      settleSuspenseSource()
      detachSubViewport(loaded?.viewport)
    }
  }

  private func attachSubViewport(_ viewport: AetherHostState) {
    let stateStore = context.stateStore
    let navigationListener = context.navigationListener
    let layoutCache = context.layoutCache
    let namespace = context.activeNamespace
    let trust = context.resolvedTrust
    let scheduler = context.scheduler
    Intents.lazyViewShows(
      viewportState: viewport, stateStore: stateStore,
      dispatch: { action, key in
        LifecycleScopes.dispatchAction(
          action, key: key, stateStore: stateStore,
          navigationListener: navigationListener, layoutCache: layoutCache,
          namespace: namespace, trust: trust, scheduler: scheduler)
      })
  }

  private func detachSubViewport(_ viewport: AetherHostState?) {
    if let viewport {
      Intents.lazyViewLeaves(viewportState: viewport)
    }
  }

  /// This lazy view as a suspension source: its first load holds the nearest `SUSPENSE` pending
  /// (README §7 rule 4d). A later url change keeps the old layout up and suspends nothing.
  private var suspenseSourceId: String { "lv:\(context.vp):\(node.handle)" }

  private func settleSuspenseSource() {
    settleSuspense(context.stateStore, sourceId: suspenseSourceId)
  }

  private func subtreeRoot(
    _ viewport: AetherHostState, root: UpbNode, revision: UInt64
  ) -> RenderSwiftUINode {
    RenderSwiftUINode(
      node: root, viewportState: viewport, stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      renderEnv: context.renderEnv,
      inheritedSubtreeEpoch: revision)
  }

  /// Fetches and mounts the layout for `url`. Cancelled (by `.task`) when the view goes away or
  /// the url, route or `shouldLoad` changes; a cancelled load publishes nothing and marks nothing.
  /// Until `shouldLoad` it only registers the view's first load with its suspense.
  private func load(url: String, activeRoute: String?, shouldLoad: Bool) async {
    guard !url.isEmpty else {
      // No route to show: unload, and wait for the next one to come near again.
      detachSubViewport(loaded?.viewport)
      loaded = nil
      started = false
      settleSuspenseSource()
      return
    }
    let store = context.stateStore
    let boundary = nearestErrorBoundaryId(vp: context.vp, node: node)
    // Registered at mount, before a lazy view comes near: the FALLBACK holds until the view has
    // loaded, however long it waits.
    if loaded == nil, let suspense = nearestSuspenseId(vp: context.vp, node: node) {
      suspendSuspense(store, suspenseId: suspense, sourceId: suspenseSourceId)
    }
    guard shouldLoad else { return }
    started = true
    // Settled on every path the load completes by; a cancelled load (a url change, or the view
    // going away) leaves it to the next load or to `onDisappear`.
    defer {
      if !Task.isCancelled { settleSuspenseSource() }
    }
    var route = resolveRelativeRouteUrl(url, activeScreenPath: activeRoute)
    while route.hasPrefix("/") { route.removeFirst() }
    let clean = route.hasSuffix(".pb") ? route : route + ".pb"
    guard let fetchURL = RuntimeEnv.shared.resolveRoute(clean) else { return }
    let logger = RuntimeEnv.shared.logger
    // Advertise the layouts this client holds only when it can splice one back in.
    let heldLayouts = context.layoutCache
    do {
      var fetched = try await Self.fetchLayout(
        fetchURL, heldLayouts: heldLayouts, advertiseLfhs: heldLayouts != nil)
      if case .again = fetched {
        // A 304, or a response without a layout this client does not hold: ask again for the
        // whole layout.
        fetched = try await Self.fetchLayout(
          fetchURL, heldLayouts: heldLayouts, advertiseLfhs: false)
      }
      try Task.checkCancellation()
      guard case .layout(let data) = fetched else {
        let status: Int
        if case .failed(let code) = fetched { status = code } else { status = 304 }
        logger.warning("Lazy view fetch returned HTTP \(status, privacy: .public)")
        dropStaleLayout(failedUrl: url)
        if let boundary { markErrorBoundary(store, id: boundary, errored: true) }
        return
      }
      if let lfh = LayoutResponseHeader(layoutBytes: data)?.lfh, !lfh.isEmpty {
        LfhCache.shared.addLfh(lfh)
      }
      await NativeAssetFetcher.fetchMissing(for: data) { try await LazyViewHttp.load($0) }
      try Task.checkCancellation()
      // A viewport frees its arena when its last reference goes, so one this load never
      // publishes (a parse failure, or a cancellation meanwhile) needs no explicit close.
      let viewport = AetherHostState()
      viewport.syncRepeaterWindow()
      // Its text inherits from the lazy view, as on the web.
      _ = viewport.inheritTextFrom(parent: context.viewportState, nodeHandle: node.handle)
      try await Task.detached(priority: .userInitiated) {
        try applyAetherLayout(bytes: data, viewportState: viewport, stateStore: store)
      }.value
      try Task.checkCancellation()
      let subVp = viewport.getRawPointerOrZero()
      let children = upbRoot(vp: subVp).childCount(vp: subVp)
      logger.debug("Lazy view parsed subcomponent root (\(children, privacy: .public) children)")
      if let previous = loaded, previous.viewport !== viewport {
        detachSubViewport(previous.viewport)
      }
      loaded = Loaded(url: url, viewport: viewport)
      attachSubViewport(viewport)
      if let boundary { markErrorBoundary(store, id: boundary, errored: false) }
    } catch {
      // The view went away or the url changed: not a fetch failure.
      if error is CancellationError || (error as? URLError)?.code == .cancelled
        || Task.isCancelled
      {
        return
      }
      // The URL layer puts the whole URL in its message, so the detail stays private.
      logger.debug(
        "Lazy view fetch of \(url, privacy: .private) failed: \(error.localizedDescription, privacy: .private)"
      )
      logger.warning("Failed to fetch a lazy view layout")
      dropStaleLayout(failedUrl: url)
      if let boundary { markErrorBoundary(store, id: boundary, errored: true) }
    }
  }

  /// After a failed load of `failedUrl`: a layout shown for an earlier url is not this target's
  /// content, so it goes. A layout of the same url (a reload for a new active route) stays.
  private func dropStaleLayout(failedUrl: String) {
    if let shown = loaded, shown.url != failedUrl {
      detachSubViewport(shown.viewport)
      loaded = nil
    }
  }

  /// The outcome of one lazy-view layout request (`fetchLayout`).
  enum Fetched {
    /// A whole layout response, ready to apply.
    case layout(Data)
    /// The server answered for a layout this client advertised but cannot produce (a 304, or a
    /// response without its layout the held layouts cannot complete): ask again without
    /// advertising.
    case again
    case failed(Int)
  }

  /// Requests the lazy view layout at `url`. With `advertiseLfhs`, the layouts this client recently
  /// rendered go out as `X-Aether-LFHs`, so the server may omit one the client holds;
  /// `heldLayouts` then splices it back in (`aetheruxClientCompleteLayoutResponse`).
  static func fetchLayout(
    _ url: URL, heldLayouts: LayoutCache?, advertiseLfhs: Bool
  ) async throws -> Fetched {
    var request = URLRequest(url: url, timeoutInterval: 3)
    request.httpMethod = "GET"
    request.setValue(
      "application/x-protobuf, application/octet-stream", forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    request.setValue("native", forHTTPHeaderField: "X-Aether-Client")
    for (name, value) in aetherNativeAssetHeaders() {
      request.setValue(value, forHTTPHeaderField: name)
    }
    if advertiseLfhs {
      let lfhHeader = LfhCache.shared.getLfhHeaderValue()
      if !lfhHeader.isEmpty { request.setValue(lfhHeader, forHTTPHeaderField: "X-Aether-LFHs") }
    }
    // The user's credentials when the URL is the app's own (or an auth origin), with one refresh
    // and retry on a 401 (STATE_SEMANTICS.md §22). Only a developer host opens other origins'
    // sessions, and its policy never carries credentials.
    let (data, response) = try await Auth.shared.data(
      for: request, kind: .lazyView, trust: .hostOwned, send: LazyViewHttp.load)
    let status = (response as? HTTPURLResponse)?.statusCode ?? -1
    switch status {
    case 200:
      guard let heldLayouts else { return .layout(data) }
      guard
        let whole = aetheruxClientCompleteLayoutResponse(
          responseBytes: data, layoutCache: heldLayouts)
      else { return .again }
      return .layout(whole)
    case 304:
      return advertiseLfhs ? .again : .failed(status)
    default:
      return .failed(status)
    }
  }
}

public struct SwiftUIComponentContext: @unchecked Sendable {
  public let stateStore: StateStore
  public let navigationListener: NavigationListener?
  public let layoutCache: LayoutCache?
  public let activeNamespace: String
  public let viewportState: AetherHostState
  /// `viewportState`'s pointer for the typed arena accessors, resolved once by the canvas.
  /// Builders read it from here rather than through `viewportState.getRawPointerOrZero()`.
  public let vp: Int64
  public let parent: UpbNode?
  public var parentType: ClientNodeType? = nil
  public var parentDirection: Int32 = STACK_DIRECTION_UNSPECIFIED
  /// Position of `node` within `parent.children`, when the caller already knows it. Builders
  /// that need it (the `<ol>` marker) fall back to scanning `parent.children` when this is nil.
  public var siblingIndex: Int? = nil
  /// Trust level of the route being rendered, injected from `\.routeTrust` by the canvas. When
  /// nil (legacy construction sites), `resolvedTrust` consults `RouteTrustRegistry`, which fails
  /// closed to untrusted for an unknown store.
  public var trust: RouteTrust? = nil
  /// Scheduler for throttled/debounced/timed actions, injected from `\.actionScheduler`. Nil
  /// falls back to `ActionScheduler.shared` inside the action dispatchers.
  public var scheduler: ActionScheduler? = nil
  /// Hoisted canvas environment bundle (`PerfFlags.leanComposeNode`), avoiding per-node
  /// `@Environment` reads across the view hierarchy.
  public var renderEnv: RenderEnv? = nil
  /// Focus-state binding forwarded from `InteractiveSwiftUINode` so built-in controls that own
  /// their own `@FocusState` (such as `NativeTextField`) can drive `:focus` / `:focus-visible`
  /// styles without attaching a second competing `.focused(_:)` modifier.
  public var isFocusedBinding: Binding<Bool> = .constant(false)
  /// Monotonically increasing per-node invalidation generation from `NodeRenderer` so
  /// component views (`DialogView`, `DrawerView`, etc.) participate in SwiftUI diffing
  /// when their node's state dependencies fire.
  public var localGeneration: Int = 0

  public init(
    stateStore: StateStore,
    navigationListener: NavigationListener?,
    layoutCache: LayoutCache?,
    activeNamespace: String,
    viewportState: AetherHostState,
    vp: Int64? = nil,
    parent: UpbNode?,
    parentType: ClientNodeType? = nil,
    parentDirection: Int32 = STACK_DIRECTION_UNSPECIFIED,
    siblingIndex: Int? = nil,
    trust: RouteTrust? = nil,
    scheduler: ActionScheduler? = nil,
    renderEnv: RenderEnv? = nil,
    isFocusedBinding: Binding<Bool> = .constant(false),
    localGeneration: Int = 0
  ) {
    self.stateStore = stateStore
    self.navigationListener = navigationListener
    self.layoutCache = layoutCache
    self.activeNamespace = activeNamespace
    self.viewportState = viewportState
    self.vp = vp ?? viewportState.getRawPointerOrZero()
    self.parent = parent
    self.parentType = parentType
    self.parentDirection = parentDirection
    self.siblingIndex = siblingIndex
    self.trust = trust
    self.scheduler = scheduler
    self.renderEnv = renderEnv
    self.isFocusedBinding = isFocusedBinding
    self.localGeneration = localGeneration
  }

  /// The trust every action dispatched from this context runs under.
  public var resolvedTrust: RouteTrust {
    trust ?? RouteTrustRegistry.shared.trust(for: stateStore)
  }
}

public typealias SwiftUIComponentBuilder = (
  _ node: UpbNode,
  _ context: SwiftUIComponentContext
) -> AnyView

/// One child of a container, paired with the identity `ForEach` should diff it by.
///
/// The identity is the authored node id, which survives arena re-generations and sibling
/// insertions. A `handle` changes on every tree rebuild and an index shifts every sibling after
/// an insertion; both re-identify rows, which re-runs `onAppear` impressions and drops per-row
/// `@State` such as text drafts. Nodes without an authored id (empty or a sequential compiler
/// auto-id `node_<N>`), or whose id a *preceding* sibling already used, fall back to their
/// position (with a control-character prefix no authored id carries) so `ForEach` never sees a
/// duplicate and route swaps reuse container slots in place instead of tearing down views whose
/// sequential `node_<N>` number shifted.
internal struct SiblingIdentity: Identifiable {
  let id: String
  let anchorId: String
  let node: UpbNode
  let index: Int
}

///
/// `byInstanceId` is for an `EACH`'s instances: their ids (`<each>:<i>`, `<each>:k<key>`) come
/// from the item key or index, so they identify a row by id even when it renders on the lean path
/// (no `RENDER_FLAG_MAY_BE_INVALIDATED`). Keyed by position instead, removing or moving a row
/// re-identifies every row after it, and each of them re-renders (Android's TableBench).
internal func identifiedSiblings(
  _ kids: [UpbNode], vp: Int64, byInstanceId: Bool = false
) -> [SiblingIdentity] {
  let precomputed = PerfFlags.precomputedTreeAndAbi && vp != 0
  var seen = Set<String>()
  var result: [SiblingIdentity] = []
  result.reserveCapacity(kids.count)
  for (index, kid) in kids.enumerated() {
    let kidFlags = kid.renderFlags(vp: vp)
    let typeCode = Int((kidFlags >> RENDER_FLAG_NODE_TYPE_SHIFT) & RENDER_FLAG_NODE_TYPE_MASK)
    if precomputed && !byInstanceId && (kidFlags & RENDER_FLAG_MAY_BE_INVALIDATED) == 0 {
      let slotId = "\u{1}\(index):\(typeCode)"
      result.append(SiblingIdentity(id: slotId, anchorId: slotId, node: kid, index: index))
      continue
    }
    let nodeId = kid.id(vp: vp)
    if nodeId.isEmpty || (precomputed && isCompilerAutoId(nodeId)) || !seen.insert(nodeId).inserted
    {
      let slotId = "\u{1}\(index):\(typeCode)"
      result.append(SiblingIdentity(id: slotId, anchorId: slotId, node: kid, index: index))
    } else {
      result.append(SiblingIdentity(id: nodeId, anchorId: nodeId, node: kid, index: index))
    }
  }
  return result
}

/// Whether the children of `parent` render their own position: an `<ol>` item's marker counts
/// its predecessors (`renderAetherBoxNode`). Only then must a child's `RenderSwiftUINode` carry
/// `siblingIndex`, which it compares: passed for every row of a list, a removal above a row
/// re-renders it although nothing it shows changed.
internal func childrenRenderSiblingIndex(_ parent: UpbNode, vp: Int64) -> Bool {
  return (parent.renderFlags(vp: vp) & RENDER_FLAG_HAS_A11Y_PROPS) != 0
    && parent.semanticTagValue(vp: vp) == .ol
}

/// Whether the children of `parent` number themselves from the end: a reversed `<ol>`.
internal func childrenCountFromEnd(_ parent: UpbNode, vp: Int64) -> Bool {
  return childrenRenderSiblingIndex(parent, vp: vp) && parent.listMarkerReversedVal(vp: vp)
}

/// The `siblingIndex` handed to the child at `index` of `count` siblings. A reversed `<ol>`
/// numbers its items from the end, so there it is the negative distance from the end
/// (`index - count`, -1 for the last item): an insertion or removal then changes the input of
/// exactly the items whose marker changes, which `RenderSwiftUINode.==` compares. With the plain
/// index, the items before a removal kept their inputs and their stale numbers.
@inline(__always)
internal func renderedSiblingIndex(_ index: Int, count: Int, fromEnd: Bool) -> Int {
  return fromEnd ? index - count : index
}

/// `identifiedSiblings(_:vp:)` for callers without the viewport pointer; each id is then
/// resolved through the handle registry.
internal func identifiedSiblings(_ kids: [UpbNode]) -> [SiblingIdentity] {
  guard let first = kids.first else { return [] }
  return identifiedSiblings(kids, vp: resolveViewportPtr(handle: first.handle))
}

/// Renders a node's subtree in document order.
///
/// The iOS equivalent of Android's `for (child in node.children)
/// RenderComposeNode(...)` loop, used by every structural container
/// (SCREEN, SUB_LAYOUT_REF, LAZY_VIEW, SUSPENSE, ERROR_BOUNDARY, FALLBACK).
internal func renderChildren(
  of node: UpbNode,
  context: SwiftUIComponentContext,
  children: [UpbNode]? = nil
) -> AnyView {
  let vp = context.vp
  let siblings = identifiedSiblings(children ?? node.children(vp: vp), vp: vp)
  return AnyView(
    VStack(spacing: 0) {
      ForEach(siblings) { sibling in
        RenderSwiftUINode(
          node: sibling.node,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          parent: node,
          renderEnv: context.renderEnv
        )
      }
    }
  )
}

/// Registry keys of the builders a BOX renders through because of the element it stands for.
internal let semanticMeterBuilderKey = "meter"
internal let semanticDetailsBuilderKey = "details"

/// The registry key of the builder a BOX renders through because of the element it stands for:
/// `<meter>` (SemanticTag METER, or role `meter`, which JSX gives `<Gauge>`) or `<details>`
/// (SemanticTag DETAILS). Nil for every other BOX. The compilers give both an `a11y_role`, so
/// the semantic tag is only read when `RENDER_FLAG_HAS_A11Y_PROPS` is set.
@inline(__always)
internal func semanticBoxBuilderKey(node: UpbNode, vp: Int64, flags: UInt64) -> String? {
  guard (flags & RENDER_FLAG_HAS_A11Y_PROPS) != 0 else { return nil }
  let semanticTag = node.semanticTagValue(vp: vp)
  if semanticTag == .meter { return semanticMeterBuilderKey }
  if semanticTag == .details { return semanticDetailsBuilderKey }
  return node.a11yRoleStr(vp: vp) == "meter" ? semanticMeterBuilderKey : nil
}

/// Renders `node`'s FALLBACK child when it has one, else all of its children: what a CUSTOM or
/// NATIVE_VIEW node without a registered renderer, or a SEGMENTED_CONTROL, shows.
internal func renderFallbackOrChildren(
  of node: UpbNode, context: SwiftUIComponentContext
) -> AnyView {
  let vp = context.vp
  let children = node.children(vp: vp)
  if let fallbackChild = children.first(where: { $0.nodeType(vp: vp) == .fallback }) {
    return renderChildren(of: fallbackChild, context: context)
  }
  return renderChildren(of: node, context: context)
}

/// The host's renderer for the component `name` (a CUSTOM node's `custom_type`, or a NATIVE_VIEW
/// node's registry key): a `ComponentRegistry` host registration, else a
/// `LegacyComponentRegistry` one. Nil when the host registered neither.
internal func renderHostComponent(
  named name: String, node: UpbNode, context: SwiftUIComponentContext
) -> AnyView? {
  guard !name.isEmpty, !ComponentRegistry.isBuiltInKey(name) else { return nil }
  if let builder = ComponentRegistry.shared.hostBuilder(for: name) {
    return builder(node, context)
  }
  if let legacyRenderer = LegacyComponentRegistry.get(type: name) {
    let vp = context.vp
    let renderingCtx = RenderingContext(
      viewportState: context.viewportState,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener
    )
    return legacyRenderer(node.customComponentProps(vp: vp), node.children(vp: vp), renderingCtx)
  }
  return nil
}

/// Writes a value control's bound state key through the layout-command trust gate.
///
/// A control's `input_state_key` / `value` binding is authored in the layout, so it is gated
/// exactly as a typed `SET_STATE` to the same key (`gatedStateKey`): an untrusted route cannot bind
/// a toggle to `sys.` bookkeeping, and its `storage.` / `session.` keys land in the sandbox.
/// Returns the key actually written, or nil when the key was empty or the gate dropped the write.
@discardableResult
internal func writeControlState(
  key: String, value: String, context: SwiftUIComponentContext
) -> String? {
  guard !key.isEmpty else { return nil }
  return writeGatedState(
    key: key, value: value, source: .layoutCommand, stateStore: context.stateStore,
    trust: context.resolvedTrust)
}

/// The key a value control reads its bound state back from under `trust`.
///
/// It is the key `writeControlState` writes (`gatedStateKey` with `.layoutCommand`), so a control
/// on an untrusted route bound to `storage.` / `session.` reads back its own sandboxed write
/// instead of the never-written original. A key the gate drops (an untrusted route's `sys.` /
/// `_aether` binding) is read as is: the control can never write it, so it only displays it.
/// Form collection reads members through the same mapping, as Android does.
internal func controlReadKey(_ key: String, trust: RouteTrust) -> String {
  aetherControlReadKey(rawKey: key, isTrusted: trust.isTrusted)
}

extension SwiftUIComponentContext {
  /// The observed value of a value control's bound `key`, read through `controlReadKey`.
  func observedControlState(_ key: String) -> String? {
    stateStore.observedState(key: controlReadKey(key, trust: resolvedTrust))
  }
}

public class ComponentRegistry: @unchecked Sendable {
  public static let shared = ComponentRegistry()

  private let lock = NSLock()
  private var registry: [String: SwiftUIComponentBuilder] = [:]
  private var isRegisteringDefaults = false
  private var overriddenTypes: Set<String> = []
  private nonisolated(unsafe) var hasBuiltInFastPathOverride: Bool = false

  private init() {
    isRegisteringDefaults = true
    defer { isRegisteringDefaults = false }

    // --- 1. CORE PRIMITIVE COMPONENT BUILDERS ---

    // EACH: the Rust core already expanded the repeater at layout-apply time (`upb_parser.rs`,
    // `NODE_TYPE_EACH` + `RepeaterBinding`): `node.children` are the per-item instances, in index
    // order, with ids `"<nodeId>:<i>"`, and every template binding (`item.title`) is already
    // resolved into arena fields. iOS only narrows that list by `FilterInfo` against the same
    // flat projection the core expanded from (`<items>.<i>.<field>`); see `RepeaterView`.
    let repeaterBuilder: SwiftUIComponentBuilder = { node, context in
      AnyView(RepeaterView(node: node, context: context))
    }

    register(nodeType: .each, builder: repeaterBuilder)

    // NODE_TYPE_CUSTOM: a host-rendered component named by `custom_type`. Only the host's own
    // registrations are consulted (`hostBuilder(for:)`, then `LegacyComponentRegistry`), so a
    // `custom_type` that happens to spell a built-in's name never reaches the built-in.
    register(nodeType: .custom) { node, context in
      let vp = context.vp
      let customType = node.customTypeStr(vp: vp) ?? ""
      if let rendered = renderHostComponent(named: customType, node: node, context: context) {
        return rendered
      }
      // No renderer registered for this custom type: render whatever children the compiler
      // emitted (often a fallback subtree) rather than a debug box. Logged once per render so
      // a missing host registration is discoverable without leaking node ids into the UI.
      RuntimeEnv.shared.logger.debug(
        "No renderer registered for custom component type \(customType, privacy: .private)")
      return renderFallbackOrChildren(of: node, context: context)
    }

    // --- 2. CUSTOM NATIVE OVERRIDES AND ESCAPE HATCHES ---

    // `NativeView` is the escape hatch a host overrides via `NativeViews.register` /
    // `registerCustomComponent`. When unregistered, it renders only its `FALLBACK` child
    // (Contracts 3..4) — never authored container children — matching Android, Flutter, and Web.
    register(nodeType: .nativeView) { node, context in
      let viewType = node.customTypeStr(vp: context.vp) ?? ""
      if let rendered = renderHostComponent(named: viewType, node: node, context: context) {
        return rendered
      }
      let vp = context.vp
      if let fallbackChild = node.children(vp: vp).first(where: { $0.nodeType(vp: vp) == .fallback }) {
        return renderChildren(of: fallbackChild, context: context)
      }
      return AnyView(EmptyView())
    }

    // --- 2b. STRUCTURAL NODE TYPES ---
    //
    // SCREEN, SUB_LAYOUT_REF, SUSPENSE, ERROR_BOUNDARY and FALLBACK
    // are containers: the tree the core hands us already has the resolved
    // children in place, so each one renders its subtree. Before this they had
    // no builder at all and rendered the grey "Unresolved Component" box.

    let passthroughBuilder: SwiftUIComponentBuilder = { node, context in
      renderChildren(of: node, context: context)
    }
    register(nodeType: .subLayoutRef, builder: passthroughBuilder)
    // A pending SUSPENSE's FALLBACK stands where its content will: the lazy views that content
    // hides load once it is near the viewport (STATE_SEMANTICS.md "Lazy view loading").
    register(nodeType: .fallback) { node, context in
      let vp = context.vp
      let parent = node.parent(vp: vp)
      let suspenseId =
        parent.isValid && parent.nodeType(vp: vp) == .suspense ? parent.id(vp: vp) : ""
      guard !suspenseId.isEmpty else { return renderChildren(of: node, context: context) }
      return AnyView(
        renderChildren(of: node, context: context)
          .modifier(
            SuspenseFallbackProbe(
              key: SuspenseFallbackNear.key(vp: vp, suspenseId: suspenseId))))
    }

    // LAZY_VIEW loads its layout (`LazyView`); the canvas renders it directly, so this is
    // the entry a `get(type:)` lookup finds.
    register(nodeType: .lazyView) { node, context in
      if let mcpView = McpAppHost.lazyView(for: node, context: context) {
        return mcpView
      }
      return AnyView(LazyView(node: node, context: context))
    }

    // SUSPENSE renders its primary children, or, while it is pending (`sys.suspense_pending`,
    // README §7 rule 4d), its FALLBACK with the primary children mounted but hidden. Under a stack
    // it is `display: contents` and the stack lays it out (`renderAetherStackNodeCore`).
    register(nodeType: .suspense) { node, context in
      AnyView(SuspenseView(node: node, context: context))
    }

    // ERROR_BOUNDARY renders its primary children, or only its FALLBACK child while
    // `sys.error_boundaries` lists it, exactly like Android's `errorBoundaryBuilder`.
    register(nodeType: .errorBoundary) { node, context in
      AnyView(ErrorBoundaryView(node: node, context: context))
    }

    registerLayoutComponents()
    registerScrollComponents()
    registerTextComponents()
    registerFormComponents()
    registerMediaComponents()
    registerNavigationComponents()
  }

  /// Registry keys of the built-ins `RenderSwiftUINode` renders directly on its fast path.
  private static let fastPathKeys: Set<String> = Set(
    [ClientNodeType.text, .stack, .box, .button, .scrollView, .each].map { $0.registryKey })

  @inline(__always)
  private static func isBuiltInFastPathType(_ type: String) -> Bool {
    fastPathKeys.contains(type)
  }

  /// Every built-in's registry key, by its case-folded spelling.
  private static let builtInKeysByFoldedName: [String: String] = {
    var keys: [String: String] = [:]
    for code in Int32(0)..<64 {
      let key = ClientNodeType.fromProtoType(code).registryKey
      keys[key.lowercased()] = key
    }
    return keys
  }()

  /// Whether `name` is (a spelling of) a built-in's registry key. A `custom_type` naming one never
  /// reaches it, and a native view cannot be registered under one.
  public static func isBuiltInKey(_ name: String) -> Bool {
    builtInKeysByFoldedName[name.lowercased()] != nil
  }

  /// `name` with a spelling of a built-in's registry key (`"Text"`, `"BUTTON"`, `"appbar"`)
  /// mapped to that key (`"text"`, `"Button"`, `"AppBar"`); any other name unchanged.
  @inline(__always)
  private static func canonicalKey(_ name: String) -> String {
    if fastPathKeys.contains(name) { return name }
    return builtInKeysByFoldedName[name.lowercased()] ?? name
  }

  /// Aliases already reported by `registryKey(forHostName:)`. Guarded by `lock`.
  private var loggedAliases: Set<String> = []

  /// The key a host registration under `name` lands on: a built-in's own key when `name` spells
  /// one in another case (so `override(type: "Text")` overrides TEXT), logged once per name.
  /// Call with `lock` held.
  private func registryKey(forHostName name: String) -> String {
    let key = Self.canonicalKey(name)
    if key != name, loggedAliases.insert(name).inserted {
      RuntimeEnv.shared.logger.info(
        "Component registration '\(name, privacy: .public)' overrides built-in '\(key, privacy: .public)'"
      )
    }
    return key
  }

  /// Registers the built-in builder for `nodeType` under its `registryKey`.
  internal func register(nodeType: ClientNodeType, builder: @escaping SwiftUIComponentBuilder) {
    register(type: nodeType.registryKey, builder: builder)
  }

  /// The builder a host (or a native view package) registered under `name`, never a built-in:
  /// `custom_type` names host components and native views, and a built-in dispatches by its node
  /// type alone, so a name that spells a built-in's key resolves to nothing.
  public func hostBuilder(for name: String) -> SwiftUIComponentBuilder? {
    guard !name.isEmpty, !Self.isBuiltInKey(name) else { return nil }
    lock.lock()
    defer { lock.unlock() }
    return overriddenTypes.contains(name) ? registry[name] : nil
  }

  /// Registers `builder` under `type`. Outside the defaults this is a host registration: a host
  /// component, or (when `type` spells a built-in's registry key in any case) an override of that
  /// built-in.
  public func register(type: String, builder: @escaping SwiftUIComponentBuilder) {
    lock.lock()
    defer { lock.unlock() }
    registerLocked(type: type, builder: builder)
  }

  /// Registers one builder under every name in `types` (host components reachable under several
  /// names). Built-ins register once, under `ClientNodeType.registryKey`.
  public func register(types: [String], builder: @escaping SwiftUIComponentBuilder) {
    lock.lock()
    defer { lock.unlock() }
    for type in types {
      registerLocked(type: type, builder: builder)
    }
  }

  private func registerLocked(type: String, builder: @escaping SwiftUIComponentBuilder) {
    guard !isRegisteringDefaults else {
      registry[type] = builder
      return
    }
    let key = registryKey(forHostName: type)
    registry[key] = builder
    overriddenTypes.insert(key)
    if Self.isBuiltInFastPathType(key) {
      hasBuiltInFastPathOverride = true
    }
  }

  public func get(type: String) -> SwiftUIComponentBuilder? {
    lock.lock()
    defer { lock.unlock() }
    return registry[type]
  }

  public func override(type: String, builder: @escaping SwiftUIComponentBuilder) {
    RuntimeEnv.shared.logger.info(
      "Registering custom developer override for component \(type, privacy: .public)")
    lock.lock()
    defer { lock.unlock() }
    let key = registryKey(forHostName: type)
    registry[key] = builder
    overriddenTypes.insert(key)
    if Self.isBuiltInFastPathType(key) {
      hasBuiltInFastPathOverride = true
    }
  }

  /// Whether a host app or test has registered a builder overriding `nodeType`'s built-in. When
  /// `false`, `RenderSwiftUINode` dispatches built-in container and leaf types directly as
  /// concrete SwiftUI views without `AnyView` type erasure.
  @inline(__always)
  public func hasHostOverride(for nodeType: ClientNodeType) -> Bool {
    hasHostOverrideForKey(nodeType.registryKey)
  }

  /// `hasHostOverride(for:)` by name; any spelling of a built-in's registry key counts as it.
  public func hasHostOverride(for type: String) -> Bool {
    hasHostOverrideForKey(Self.canonicalKey(type))
  }

  private func hasHostOverrideForKey(_ key: String) -> Bool {
    if !hasBuiltInFastPathOverride && Self.isBuiltInFastPathType(key) {
      return false
    }
    lock.lock()
    defer { lock.unlock() }
    return !overriddenTypes.isEmpty && overriddenTypes.contains(key)
  }

  /// Whether any built-in primitive builder (`box`, `stack`, `each`, `text`, `Button`,
  /// `scrollview`) has a custom override registered.
  internal func hasAnyBuiltInOverride() -> Bool {
    hasBuiltInFastPathOverride
  }
}

/// Renders an EACH node's Rust-expanded instances.
///
/// The core expands `NODE_TYPE_EACH` at layout-apply time and again whenever the items key or
/// the filter's query key is written (`reactive_repeater_bindings`), applying `FilterInfo` and
/// `max_results` as it goes (`RepeaterFilter`), so `node.children` is always the current, already
/// filtered instance list; `RenderSwiftUINode` re-resolves the node by id on every body pass,
/// which is how a re-expansion reaches this view. When the repeater is a direct child of a
/// `ScrollView` (`context.parentType == .scrollView`), it uses `LazyVStack` / `LazyHStack` along
/// the parent's scroll axis so items stay lazily realised rather than eagerly instantiating the
/// entire list.
///
/// Re-evaluation: the body runs inside a `NodeDependencyScope` of its own that records the items
/// key, so a rewritten list re-renders exactly this view rather than every repeater on every
/// store notification.
///
/// Rows are identified by instance id and carry `siblingIndex` only when they render it
/// (`identifiedSiblings(byInstanceId:)`, `childrenRenderSiblingIndex`), so a swap, removal or
/// insertion re-renders the rows it touches and not the ones after it. The lazy branches register
/// their rows with the tracker (`NodeInvalidationTracker.setLazyItems`): a change inside a row
/// that never appeared needs no work, and one inside a realised row without a subscription of
/// its own redraws that row alone, through this view's scope.
struct RepeaterView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext
  @Environment(\.nodeInvalidation) private var tracker
  /// Bumped when more of a windowed repeater (`PerfFlags.repeaterWindow`) mounts, so the
  /// body reads the new instances even when the repeater's own invalidation did not reach it.
  @State private var windowGeneration = 0

  var body: some View {
    let scopeId = "\(node.id(vp: context.vp)):repeater"
    NodeDependencyScope(scopeId: scopeId, observesInvalidation: true) {
      repeaterContent(scopeId: scopeId)
    }
    // The lazy items stay registered when the repeater disappears: if it comes back without a
    // body re-run (a tab or navigation round trip), its rows are still realised. A new tree
    // generation prunes them (`NodeInvalidationTracker.noteTreeGeneration`).
    .onDisappear {
      LazyPrefetch.shared.forget(scope: scopeId)
    }
  }

  /// A lazy row's `renderEnv`: the subtree redraws asked of it folded in
  /// (`NodeInvalidationTracker.lazyItemRedrawGeneration`).
  private func lazyRowEnv(_ sibling: SiblingIdentity) -> RenderEnv? {
    return context.renderEnv?.withSubtreeRedraw(
      generation: tracker.lazyItemRedrawGeneration(for: sibling.node.handle))
  }

  /// Evaluated inside the scope's recorder frame, so the state reads are attributed to it.
  ///
  /// A repeater under a vertical scroll may be windowed (see "Windowed repeaters" in
  /// `LazyScroll.swift`): the `LazyVStack` branch mounts more as its last rows appear, and every
  /// other branch mounts the rest at once, so no branch shows a truncated list.
  @ViewBuilder
  private func repeaterContent(scopeId: String) -> some View {
    let _ = windowGeneration
    let vp = context.vp
    let info = node.repeaterInfoVal(vp: vp)
    let visible = repeaterVisibleChildren(
      of: node, vp: vp, info: info, stateStore: context.stateStore)
    let siblings = identifiedSiblings(visible, vp: vp, byInstanceId: true)
    let indexed = childrenRenderSiblingIndex(node, vp: vp)
    let fromEnd = indexed && node.listMarkerReversedVal(vp: vp)
    let siblingCount = siblings.count
    let tracker = self.tracker
    // A repeater has no box of its own (`Kind::Contents` in core/src/computed.rs, CSS
    // `display: contents` on web): its rows are its parent's children, so the parent's gap spaces
    // them. Only a scroll view without a gap of its own still falls back to the repeater's, as
    // Android's virtualized scroll does.
    let parentGap = context.parent?.gapCgFloat(vp: vp, viewportState: context.viewportState)
    let spacing =
      parentGap
      ?? (context.parentType == .scrollView
        ? (node.gapCgFloat(vp: vp, viewportState: context.viewportState) ?? 0.0)
        : 0.0)
    let pending = repeaterPending(node.handle, vp: vp, viewportState: context.viewportState)
    let windowing = repeaterWindowingActive(vp: vp, viewportState: context.viewportState)
    if context.parentType == .scrollView {
      let handles = siblings.map { $0.node.handle }
      let _ = tracker.setLazyItems(handles, scope: scopeId)
      if context.parentDirection == STACK_DIRECTION_HORIZONTAL {
        LazyHStack(alignment: .center, spacing: spacing) {
          ForEach(siblings) { sibling in
            // Realised when the lazy stack builds the row, not on appear: a row that keeps its
            // identity across a new handle builds again without appearing again.
            let _ = tracker.markLazyItemRealized(sibling.node.handle)
            RenderSwiftUINode(
              node: sibling.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .scrollView,
              parentDirection: STACK_DIRECTION_HORIZONTAL,
              parent: node,
              siblingIndex: indexed
                ? renderedSiblingIndex(sibling.index, count: siblingCount, fromEnd: fromEnd) : nil,
              renderEnv: lazyRowEnv(sibling)
            )
            .id(sibling.id)
            .onAppear {
              LazyPrefetch.shared.itemAppeared(
                scope: scopeId, index: sibling.index, vp: vp, handles: handles)
            }
          }
        }
        .materializingAllRepeaterItems(armed: windowing || pending > 0, pending: pending) {
          await materializeAll()
        }
      } else if PerfFlags.captureLayoutBounds {
        // Laid out eagerly by the scroll view (`renderScrollChildrenVertically`), so nothing
        // scrolls this lazily; mount every item.
        LazyVStack(alignment: .leading, spacing: spacing) {
          verticalScrollRows(
            siblings, handles: handles, scopeId: scopeId, indexed: indexed, fromEnd: fromEnd,
            watchingWindow: false)
        }
        .materializingAllRepeaterItems(armed: windowing || pending > 0, pending: pending) {
          await materializeAll()
        }
      } else {
        LazyVStack(alignment: .leading, spacing: spacing) {
          verticalScrollRows(
            siblings, handles: handles, scopeId: scopeId, indexed: indexed, fromEnd: fromEnd,
            watchingWindow: windowing)
        }
        // A filter that hides every mounted item leaves no row to appear.
        .materializingAllRepeaterItems(
          armed: windowing, pending: siblings.isEmpty ? pending : 0
        ) {
          await mountMore()
        }
      }
    } else {
      let _ = tracker.setLazyItems([], scope: scopeId)
      let childParentType = context.parentType
      let childParentDirection = context.parentDirection
      Group {
        if childParentDirection == STACK_DIRECTION_HORIZONTAL {
          HStack(alignment: .center, spacing: spacing) {
            ForEach(siblings) { sibling in
              RenderSwiftUINode(
                node: sibling.node,
                viewportState: context.viewportState,
                stateStore: context.stateStore,
                navigationListener: context.navigationListener,
                parentType: childParentType,
                parentDirection: childParentDirection,
                parent: node,
                siblingIndex: indexed
                  ? renderedSiblingIndex(sibling.index, count: siblingCount, fromEnd: fromEnd) : nil,
                renderEnv: context.renderEnv
              )
            }
          }
        } else {
          VStack(alignment: .leading, spacing: spacing) {
            ForEach(siblings) { sibling in
              RenderSwiftUINode(
                node: sibling.node,
                viewportState: context.viewportState,
                stateStore: context.stateStore,
                navigationListener: context.navigationListener,
                parentType: childParentType,
                parentDirection: childParentDirection,
                parent: node,
                siblingIndex: indexed
                  ? renderedSiblingIndex(sibling.index, count: siblingCount, fromEnd: fromEnd) : nil,
                renderEnv: context.renderEnv
              )
            }
          }
        }
      }
      .materializingAllRepeaterItems(armed: windowing || pending > 0, pending: pending) {
        await materializeAll()
      }
    }
  }

  /// The rows of the vertical-scroll branch. With `watchingWindow`, each row reports its
  /// appearance (`lazyRowAppeared`); the flag is the same for every row and for the repeater's
  /// lifetime, so a row never switches modifier branches, and so never loses its state. Every
  /// row's appearance prefetches the images of the rows after it (`LazyPrefetch`).
  @ViewBuilder
  private func verticalScrollRows(
    _ siblings: [SiblingIdentity], handles: [Int64], scopeId: String, indexed: Bool,
    fromEnd: Bool, watchingWindow: Bool
  ) -> some View {
    let count = siblings.count
    let tracker = self.tracker
    let vp = context.vp
    ForEach(siblings) { sibling in
      // Realised when the lazy stack builds the row, not on appear: a row that keeps its
      // identity across a new handle builds again without appearing again.
      let _ = tracker.markLazyItemRealized(sibling.node.handle)
      RenderSwiftUINode(
        node: sibling.node,
        viewportState: context.viewportState,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        parentType: .scrollView,
        parentDirection: STACK_DIRECTION_VERTICAL,
        parent: node,
        siblingIndex: indexed
          ? renderedSiblingIndex(sibling.index, count: count, fromEnd: fromEnd) : nil,
        renderEnv: lazyRowEnv(sibling)
      )
      .id(scrollAnchorId(sibling))
      .onAppear {
        LazyPrefetch.shared.itemAppeared(
          scope: scopeId, index: sibling.index, vp: vp, handles: handles)
      }
      .onAppearIf(watchingWindow) {
        lazyRowAppeared(position: sibling.index, count: count, handles: handles, scopeId: scopeId)
      }
    }
  }

  /// A vertical-scroll row's `.id()`: its instance id (`<each>:<index>` or `<each>:k<key>`), so
  /// `ScrollViewProxy.scrollTo` finds the row in the `LazyVStack` realised or not, which is how a
  /// scroll to a row past the mounted window lands (`scrollTargetPath`). `identifiedSiblings`
  /// gives such rows a positional slot id instead when they cannot be invalidated on their own;
  /// the slot remains the fallback for an id-less row or a compiler auto-id.
  private func scrollAnchorId(_ sibling: SiblingIdentity) -> String {
    let nodeId = sibling.node.id(vp: context.vp)
    return nodeId.isEmpty || isCompilerAutoId(nodeId) ? sibling.id : nodeId
  }

  /// A row of the vertical-scroll branch appeared. Within the lookahead of the last mounted row
  /// (`LazyPrefetch.repeaterLookahead`: half a chunk, more for heavy rows), mounts the next
  /// chunk; at the last row of a fully mounted repeater, runs the end action the scroll view held
  /// back while it was not (`ScrollEndGate`).
  private func lazyRowAppeared(position: Int, count: Int, handles: [Int64], scopeId: String) {
    let vp = context.vp
    let viewportState = context.viewportState
    if repeaterPending(node.handle, vp: vp, viewportState: viewportState) > 0 {
      let lookahead = LazyPrefetch.shared.repeaterLookahead(
        scope: scopeId, vp: vp, handles: handles)
      guard position >= count - lookahead else { return }
      Task { await mountMore() }
    } else if position == count - 1 {
      ScrollEndGate.shared.repeaterFinished(node, vp: vp, viewportState: viewportState)
    }
  }

  /// Mounts the next `repeaterChunk` items.
  private func mountMore() async {
    if await materializeWindowedRepeater(
      node, more: repeaterChunk, context: context, tracker: tracker)
    {
      windowGeneration &+= 1
    }
  }

  /// Mounts every remaining item.
  private func materializeAll() async {
    if await materializeWindowedRepeater(node, more: -1, context: context, tracker: tracker) {
      windowGeneration &+= 1
    }
  }
}

private struct MaterializingRepeaterItemsModifier: ViewModifier {
  let armed: Bool
  let pending: Int
  let action: @MainActor () async -> Void

  nonisolated init(
    armed: Bool, pending: Int, action: @escaping @MainActor () async -> Void
  ) {
    self.armed = armed
    self.pending = pending
    self.action = action
  }

  @ViewBuilder
  func body(content: Content) -> some View {
    if armed {
      content.task(id: pending) {
        if pending > 0 { await action() }
      }
    } else {
      content
    }
  }
}

extension View {
  /// `onAppear(perform:)` when `enabled`, else nothing at all. Keep `enabled` constant for a
  /// view's lifetime: switching it switches branches, which discards the view's state.
  @ViewBuilder
  func onAppearIf(_ enabled: Bool, perform action: @escaping () -> Void) -> some View {
    if enabled {
      self.onAppear(perform: action)
    } else {
      self
    }
  }

  /// Runs `action` whenever `pending` turns positive or changes while positive, when `armed`; a
  /// repeater view uses it to mount the items its window left out. Unarmed, no task is attached.
  nonisolated func materializingAllRepeaterItems(
    armed: Bool, pending: Int, _ action: @escaping @MainActor () async -> Void
  ) -> some View {
    modifier(MaterializingRepeaterItemsModifier(armed: armed, pending: pending, action: action))
  }
}

/// The instances of an EACH node to render: its Rust-expanded children, as they are.
///
/// The core applies `FilterInfo` and `max_results` while it expands (`RepeaterFilter` in
/// `core/src/lib.rs`), so the children are already the filtered list, ids
/// `"<nodeId>:<i>:<childId>"` with `i` counting kept items. Filtering them again here against the
/// flat `<items>.<i>.<field>` projection read the wrong item whenever the filter had dropped one
/// (`i` is not the item's list index), which is the double filter `ClientConformanceTest` caught.
/// Android renders the expanded children as they are too.
///
/// The items key is recorded as a dependency (without copying the list out of the store), so a
/// caller evaluating inside a dependency scope re-runs when the list is rewritten. Internal
/// rather than private so the slice and conformance tests can pin these semantics directly.
internal func repeaterVisibleChildren(
  of node: UpbNode, vp: Int64? = nil, info: TypedRepeaterInfo?, stateStore: StateStore
) -> [UpbNode] {
  let resolvedVp = vp ?? resolveViewportPtr(handle: node.handle)
  if let info, !info.itemsStateKey.isEmpty {
    StateDependencyRecorder.record(info.itemsStateKey)
  }
  return node.children(vp: resolvedVp)
}
