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
import Foundation
import SwiftUI
import UIKit

// The pod compiles the SDK into this same module; other builds link it as modules of its own.
#if canImport(AetherUXSdk)
  import AetherUXSdk
  /// The SDK's router. The core's bindings declare a `Router` too: as separate modules they make
  /// the bare name ambiguous, and in the pod the core's is renamed.
  private typealias SurfaceRouter = AetherUXSdk.Router
#else
  private typealias SurfaceRouter = Router
#endif
#if canImport(aether_client_core_shared)
  import aether_client_core_shared
#endif

/// One Aether surface inside a React Native screen: the SDK's SwiftUI `AetherHost` in a
/// `UIHostingController`, plus the state, host-call, and navigation wiring the `<AetherHost>`
/// props describe.
///
/// Free of React Native types so it compiles and is tested against the SDK alone; the Fabric
/// component view (`AetherHostComponentView.mm`) maps props and events onto it. Main thread only.
@objc(AetherHostBridge)
@MainActor
public final class AetherHostBridge: NSObject {
  @objc public var onStateChange: ((String, String) -> Void)?
  @objc public var onHostCall: ((String, [String: String]) -> Void)?
  @objc public var onNavigate: ((String, Bool) -> Void)?
  @objc public var onLoadError: ((String) -> Void)?

  /// The view to add to the component view.
  @objc public var view: UIView { hostingController.view }

  private let hostingController = UIHostingController(rootView: AnyView(EmptyView()))
  private let stateStore = StateStore()
  private let router = SurfaceRouter()
  private var viewportState: AetherHostState?
  private var routeTrust = RouteTrust.untrusted(route: "", allowedRpc: [])
  private lazy var navigation = ReactNativeNavigation(owner: self)

  private var source = ""
  private var sourceOrigin: String?
  private var currentURL = ""
  private var trusted = false
  private var interceptNavigation = false
  private var watchKeys: Set<String> = []
  fileprivate private(set) var hostFunctions: Set<String> = []
  internal var currentRouteTrust: RouteTrust { routeTrust }
  internal var currentLoadedURL: String { currentURL }
  internal var stateStoreForTesting: StateStore { stateStore }
  internal var navigationForTesting: NavigationListener { navigation }
  internal var surfaceRouterCurrentRouteForTesting: String? { router.currentRoute }
  /// The last value written from JavaScript per key, so the write's own echo isn't reported.
  private var written: [String: String] = [:]
  private var loadTask: Task<Void, Never>?
  private var changes: AnyCancellable?
  private var closed = false

  @objc public override init() {
    super.init()
    hostingController.view.backgroundColor = .clear
    RouterRegistry.shared.register(router, for: stateStore)
    changes = StateChangeDrain.drain(for: stateStore).events
      .receive(on: DispatchQueue.main)
      .sink { [weak self] event in
        MainActor.assumeIsolated { self?.report(event.changes) }
      }
    ReactNativeHostCalls.shared.attach(self)
  }

  /// Makes the hosting controller a child of `parent`, so SwiftUI gets appearance and trait
  /// changes. Call when the component view moves to a window.
  @objc public func attach(to parent: UIViewController?) {
    guard let parent, hostingController.parent !== parent else { return }
    hostingController.willMove(toParent: nil)
    hostingController.removeFromParent()
    parent.addChild(hostingController)
    hostingController.didMove(toParent: parent)
  }

  /// Shows the route at `url`, an absolute URL.
  @objc public func setSource(_ url: String) {
    guard url != source else { return }
    source = url
    sourceOrigin = Self.origin(of: url)
    currentURL = ""
    router.clear()
    load(url)
  }

  /// Whether a route the app's own server marks trusted (`X-Aether-Trust: 1`) may run trusted.
  /// False confines every route to the sandbox. Takes effect on the next load.
  @objc public func setTrusted(_ value: Bool) {
    guard value != trusted else { return }
    trusted = value
    if !source.isEmpty { load(currentURL.isEmpty ? source : currentURL) }
  }

  /// Writes the keys of `json` (a string-to-string object) whose values changed.
  @objc public func setStateJSON(_ json: String) {
    guard let data = json.data(using: .utf8),
      let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    else { return }
    for key in Array(written.keys) where object[key] == nil {
      written.removeValue(forKey: key)
    }
    for (key, raw) in object {
      let value = raw as? String ?? "\(raw)"
      guard written[key] != value else { continue }
      written[key] = value
      stateStore.setState(key: key, value: value)
    }
  }

  @objc public func setWatchKeys(_ keys: [String]) {
    watchKeys = Set(keys)
  }

  @objc public func setHostFunctions(_ names: [String]) {
    let next = Set(names)
    guard next != hostFunctions else { return }
    let previous = hostFunctions
    hostFunctions = next
    ReactNativeHostCalls.shared.update(previous: previous, next: next)
  }

  /// True: navigation requests go to `onNavigate`. False: the surface loads them.
  @objc public func setInterceptNavigation(_ value: Bool) {
    interceptNavigation = value
  }

  /// Releases the surface. The bridge can't be used afterwards.
  @objc public func close() {
    guard !closed else { return }
    closed = true
    loadTask?.cancel()
    changes = nil
    RouterRegistry.shared.unregister(stateStore)
    ReactNativeHostCalls.shared.detach(self)
    hostingController.rootView = AnyView(EmptyView())
    hostingController.willMove(toParent: nil)
    hostingController.removeFromParent()
    viewportState = nil
  }

  fileprivate func owns(_ storeID: ObjectIdentifier?) -> Bool {
    storeID == ObjectIdentifier(stateStore)
  }

  fileprivate func dispatchHostCall(_ name: String, _ args: [String: String]) {
    guard !closed, hostFunctions.contains(name) else { return }
    onHostCall?(name, args)
  }

  fileprivate func navigate(to url: String, replace: Bool) {
    guard !closed else { return }
    let base = currentURL.isEmpty ? source : currentURL
    let resolved = Self.resolve(url, against: base)
    if interceptNavigation {
      onNavigate?(resolved, replace)
    } else {
      load(resolved)
    }
  }

  fileprivate func pop() {
    guard !closed else { return }
    if interceptNavigation {
      onNavigate?("back", false)
    }
  }

  internal func navigateForTesting(url: String, replace: Bool = false) {
    navigate(to: url, replace: replace)
  }

  private func reapplyWrittenState() {
    for (key, value) in written where stateStore.getState(key: key) != value {
      stateStore.setState(key: key, value: value)
    }
  }

  private func report(_ changes: [StateChange]) {
    guard !closed else { return }
    for change in changes where watchKeys.contains(change.key) && written[change.key] != change.value {
      onStateChange?(change.key, change.value)
    }
  }

  nonisolated private static let untrustedURLSession: URLSession = {
    let config = URLSessionConfiguration.ephemeral
    config.httpShouldSetCookies = false
    config.httpCookieAcceptPolicy = .never
    config.urlCache = nil
    return URLSession(configuration: config)
  }()

  /// Test seam for `URLSession` injection, matching `urlSessionForServerActions`.
  nonisolated(unsafe) internal static var urlSessionOverrideForTesting: URLSession?

  nonisolated static func urlSession(trusted: Bool) -> URLSession {
    if let override = urlSessionOverrideForTesting {
      return override
    }
    return trusted ? URLSession.shared : untrustedURLSession
  }

  nonisolated static func origin(of url: String) -> String? {
    guard let parsed = URL(string: url.trimmingCharacters(in: .whitespacesAndNewlines)) else {
      return nil
    }
    return aetherOrigin(of: parsed)
  }

  private func load(_ url: String) {
    loadTask?.cancel()
    guard let target = URL(string: url),
      let targetScheme = target.scheme?.lowercased(),
      targetScheme == "https" || targetScheme == "http"
    else {
      if !url.isEmpty { onLoadError?("Can't load \(url): not an http(s) URL") }
      return
    }
    let pinnedOrigin = sourceOrigin
    let targetOrigin = aetherOrigin(of: target)
    let trustedLoad = trusted && pinnedOrigin != nil && targetOrigin == pinnedOrigin
    var request = Self.layoutRequest(for: target)
    if !trustedLoad {
      request.httpShouldHandleCookies = false
    }
    let session = Self.urlSession(trusted: trustedLoad)
    let redirectDelegate = CrossOriginRedirectDelegate(pinnedOrigin: trustedLoad ? pinnedOrigin : nil)
    loadTask = Task { [weak self] in
      do {
        let (data, response) = try await session.data(for: request, delegate: redirectDelegate)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
          !data.isEmpty
        else {
          throw URLError(.badServerResponse)
        }
        await NativeAssetFetcher.fetchMissing(for: data)
        // Trust stays pinned to `sourceOrigin`: only responses whose final post-redirect URL
        // shares `sourceOrigin` and whose server affirms trust may run trusted. Carry the
        // post-redirect final URL into `currentURL` / `currentRoute` so relative navigation from a
        // redirected page resolves against the actual landing origin instead of `sourceOrigin`.
        let finalURL = http.url ?? target
        let redirected = http.url != nil && http.url != request.url
        let appliedURL = redirected ? finalURL.absoluteString : url
        let finalScheme = finalURL.scheme?.lowercased()
        let appliedRoute =
          (finalScheme == "http" || finalScheme == "https")
          ? appliedURL : (redirected ? finalURL.path : target.path)
        let finalOrigin = aetherOrigin(of: finalURL)
        let sameAsPinned =
          pinnedOrigin != nil && finalOrigin == pinnedOrigin && !redirectDelegate.leftPinnedOrigin
        let routeTrusted =
          trustedLoad && sameAsPinned && Self.serverTrusts(http: http, layoutBytes: data)
        guard let self, !Task.isCancelled, !self.closed else { return }
        try self.apply(
          layoutBytes: data, url: appliedURL,
          trust: RouteTrust(isTrusted: routeTrusted, currentRoute: appliedRoute))
      } catch is CancellationError {
        return
      } catch let error as URLError where error.code == .cancelled {
        return
      } catch {
        guard let self, !self.closed else { return }
        self.onLoadError?("Could not load \(url) (\(error.localizedDescription))")
      }
    }
  }

  /// Parses a serialized `LayoutResponse` into a fresh viewport and shows it.
  private func apply(layoutBytes: Data, url: String, trust: RouteTrust) throws {
    let next = AetherHostState()
    if let previous = viewportState {
      let leaveNs = routeTrust.currentRoute.isEmpty ? "default_static" : routeTrust.currentRoute
      LifecycleScopes.leave(
        viewportState: previous, stateStore: stateStore, navigationListener: navigation,
        layoutCache: nil, namespace: leaveNs, trust: routeTrust)
    }
    _ = stateStore.resetRouteState()
    router.clear()
    reapplyWrittenState()
    // Registered before the layout is applied, so its initial bindings evaluate under it.
    RouteTrustRegistry.shared.register(trust, for: stateStore)
    try applySerializedLayout(bytes: layoutBytes, viewportState: next, stateStore: stateStore)
    reapplyWrittenState()
    registerViewportGeneration(vp: next.getRawPointerOrZero())
    LfhCache.shared.syncNativeAssets()
    let script = next.getScriptModule()
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: nil)
    let ns = trust.currentRoute.isEmpty ? "default_static" : trust.currentRoute
    if !script.isEmpty {
      let modBytes = engine.evaluateScriptModule(
        script: script, namespaceId: ns, isTrusted: trust.isTrusted)
      dispatchScriptExecutionPluginCalls(
        responseBytes: modBytes,
        engine: engine,
        trust: trust,
        stateStore: stateStore,
        navigationListener: navigation,
        layoutCache: nil,
        namespace: ns)
    }
    let derivBytes = engine.runStateDerivationAndFlushInNamespace(
      viewportState: next, namespaceId: ns)
    dispatchScriptExecutionPluginCalls(
      responseBytes: derivBytes,
      engine: engine,
      trust: trust,
      stateStore: stateStore,
      navigationListener: navigation,
      layoutCache: nil,
      namespace: ns)
    LifecycleScopes.settle(
      viewportState: next, stateStore: stateStore, navigationListener: navigation,
      layoutCache: nil, namespace: ns, trust: trust)
    let initialChanges = stateStore.pollStateChanges()
    if !initialChanges.isEmpty {
      _ = try? next.applyChangedKeysHandles(keys: initialChanges.map { $0.key })
    }
    currentURL = url
    routeTrust = trust
    viewportState = next
    hostingController.rootView = AnyView(
      AetherHost(
        viewportState: next,
        stateStore: stateStore,
        trust: trust,
        navigationListener: navigation,
        scriptModule: script.isEmpty ? nil : script,
        router: router
      ))
  }

  /// The request for a serialized `LayoutResponse` at `url`, as the SDK's other hosts send it.
  static func layoutRequest(for url: URL) -> URLRequest {
    var target = url
    if var components = URLComponents(url: url, resolvingAgainstBaseURL: false) {
      var items = components.queryItems ?? []
      if !items.contains(where: { $0.name == "platform" }) {
        items.append(URLQueryItem(name: "platform", value: PlatformShim.currentName))
      }
      components.queryItems = items
      target = components.url ?? url
    }
    var request = URLRequest(url: target)
    request.setValue(
      "application/x-protobuf, application/octet-stream", forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    request.setValue("native", forHTTPHeaderField: "X-Aether-Client")
    for (name, value) in aetherNativeAssetHeaders() {
      request.setValue(value, forHTTPHeaderField: name)
    }
    request.timeoutInterval = 15
    return request
  }

  /// Whether the response marks the route trusted: `X-Aether-Trust: 1`, or, from a static host
  /// that omits the header, the layout's own `is_trusted`.
  nonisolated static func serverTrusts(http: HTTPURLResponse, layoutBytes: Data) -> Bool {
    if let header = http.value(forHTTPHeaderField: "X-Aether-Trust")?
      .trimmingCharacters(in: .whitespacesAndNewlines), !header.isEmpty
    {
      return header == "1"
    }
    return LayoutResponseHeader(layoutBytes: layoutBytes)?.isTrusted ?? false
  }

  nonisolated static func resolve(_ url: String, against base: String) -> String {
    let trimmed = url.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty, !base.isEmpty, let baseURL = URL(string: base),
      let resolved = URL(string: trimmed, relativeTo: baseURL)
    else { return trimmed.isEmpty ? url : trimmed }
    return resolved.absoluteString
  }
}

/// Forwards the surface's navigation requests to its bridge on the main thread.
private final class ReactNativeNavigation: NavigationListener, @unchecked Sendable {
  private weak var owner: AetherHostBridge?

  init(owner: AetherHostBridge) {
    self.owner = owner
  }

  func onNavigate(url: String, replace: Bool) {
    DispatchQueue.main.async { [weak owner] in
      MainActor.assumeIsolated { owner?.navigate(to: url, replace: replace) }
    }
  }

  func onPop() {
    DispatchQueue.main.async { [weak owner] in
      MainActor.assumeIsolated { owner?.pop() }
    }
  }

  func onTitleChanged(title: String) {}
}

/// Routes `Aether.host(...)` calls to the bridge whose surface made them. The SDK's registry is
/// process-wide and keyed by name, so each name is registered once while any bridge lists it.
@MainActor
private final class ReactNativeHostCalls {
  static let shared = ReactNativeHostCalls()

  private var bridges: [ObjectIdentifier: WeakBridge] = [:]
  private var counts: [String: Int] = [:]

  private struct WeakBridge {
    weak var bridge: AetherHostBridge?
  }

  func attach(_ bridge: AetherHostBridge) {
    bridges[ObjectIdentifier(bridge)] = WeakBridge(bridge: bridge)
  }

  func detach(_ bridge: AetherHostBridge) {
    bridges.removeValue(forKey: ObjectIdentifier(bridge))
    update(previous: bridge.hostFunctions, next: [])
  }

  func update(previous: Set<String>, next: Set<String>) {
    for name in next.subtracting(previous) {
      let count = counts[name, default: 0]
      counts[name] = count + 1
      if count == 0 { register(name) }
    }
    for name in previous.subtracting(next) {
      let count = counts[name, default: 0] - 1
      if count <= 0 {
        counts.removeValue(forKey: name)
        HostFunctionRegistry.shared.unregister(name)
      } else {
        counts[name] = count
      }
    }
  }

  private func register(_ name: String) {
    // Not callable from untrusted routes: a host call runs app code with app privileges.
    HostFunctionRegistry.shared.register(name) { call in
      let storeID = call.storeID
      let args = call.args
      DispatchQueue.main.async {
        MainActor.assumeIsolated {
          ReactNativeHostCalls.shared.bridges.values
            .compactMap(\.bridge)
            .first { $0.owns(storeID) }?
            .dispatchHostCall(name, args)
        }
      }
      return nil
    }
  }
}

/// Strips cookies across cross-origin HTTP 3xx hops (latched so bounce-back redirects never
/// regain cookies or host trust) and blocks non-HTTP(S) / userinfo redirect targets.
private final class CrossOriginRedirectDelegate: NSObject, URLSessionTaskDelegate,
  @unchecked Sendable
{
  private let pinnedOrigin: String?
  private let lock = NSLock()
  private var _leftPinnedOrigin = false

  var leftPinnedOrigin: Bool {
    lock.lock()
    defer { lock.unlock() }
    return _leftPinnedOrigin
  }

  init(pinnedOrigin: String?) {
    self.pinnedOrigin = pinnedOrigin
    super.init()
  }

  func urlSession(
    _ session: URLSession,
    task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    guard let redirectURL = request.url, let redirectOrigin = aetherOrigin(of: redirectURL) else {
      lock.lock()
      _leftPinnedOrigin = true
      lock.unlock()
      completionHandler(nil)
      return
    }
    lock.lock()
    if pinnedOrigin == nil || redirectOrigin != pinnedOrigin {
      _leftPinnedOrigin = true
    }
    let left = _leftPinnedOrigin
    lock.unlock()
    if left {
      var downgraded = request
      downgraded.httpShouldHandleCookies = false
      downgraded.setValue(nil, forHTTPHeaderField: "Cookie")
      completionHandler(downgraded)
      return
    }
    completionHandler(request)
  }
}
