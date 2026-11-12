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

import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

#if os(iOS)
  /// Reports a shake gesture from inside the SwiftUI hierarchy.
  ///
  /// Replaces an `open override func motionEnded` in a `UIWindow` extension, which hooked every
  /// window in the process (keyboard, alert and host windows included) and would have clashed
  /// with any host that overrides the same method. UIKit delivers motion events to the first
  /// responder, so the controller claims that role when it appears and again whenever the
  /// keyboard hides -- a focused text field takes first responder while it is editing, and
  /// UIKit restores nobody when the field resigns. Shakes while a field is editing still go to
  /// the field (shake-to-undo), exactly as they should.
  struct ShakeDetector: UIViewControllerRepresentable {
    let onShake: () -> Void

    func makeUIViewController(context: Context) -> ShakeDetectingViewController {
      let controller = ShakeDetectingViewController()
      controller.onShake = onShake
      return controller
    }

    func updateUIViewController(_ controller: ShakeDetectingViewController, context: Context) {
      controller.onShake = onShake
    }
  }

  final class ShakeDetectingViewController: UIViewController {
    var onShake: (() -> Void)?
    private var keyboardObserver: NSObjectProtocol?

    override var canBecomeFirstResponder: Bool { true }

    override func viewDidLoad() {
      super.viewDidLoad()
      // Sits in a `.background` behind the canvas; it must never swallow touches.
      view.isUserInteractionEnabled = false
      view.backgroundColor = .clear
      keyboardObserver = NotificationCenter.default.addObserver(
        forName: UIResponder.keyboardDidHideNotification, object: nil, queue: .main
      ) { [weak self] _ in
        guard let self, self.viewIfLoaded?.window != nil, !self.isFirstResponder else { return }
        self.becomeFirstResponder()
      }
    }

    deinit {
      if let keyboardObserver {
        NotificationCenter.default.removeObserver(keyboardObserver)
      }
    }

    override func viewDidAppear(_ animated: Bool) {
      super.viewDidAppear(animated)
      becomeFirstResponder()
    }

    override func motionEnded(_ motion: UIEvent.EventSubtype, with event: UIEvent?) {
      guard motion == .motionShake else {
        super.motionEnded(motion, with: event)
        return
      }
      onShake?()
    }
  }
#endif

/// Network settings for the development server, read from the scaffolder-generated
/// `aether_network_config.json` bundled with the app. Every field has a working default so the
/// app runs against a local `./bin/aether dev` even when the file is missing.
struct NetworkConfig: Sendable {
  var scheme: String = RuntimeEnv.shared.isDevMode ? "http" : "https"
  var host: String = "127.0.0.1"
  var port: Int = 8080
  var defaultRoute: String = "/index"
  var clientVersion: String = SseClient.defaultClientVersion
  /// `"mode": "dev"` resolves routes from the dev server first; anything else is a production
  /// build, which shows the routes it ships first.
  var isDevRouteMode: Bool = false

  /// Base URL the SDK resolves relative resource paths against.
  var baseURL: URL? {
    var components = URLComponents()
    components.scheme = scheme
    components.host = host
    components.port = port
    return components.url
  }

  /// Human-readable `host:port` for the developer menu.
  var displayHost: String { "\(host):\(port)" }

  /// Reads the bundled configuration. This touches the file system, so callers run it off the
  /// main thread. The `subscribe_path` key the scaffolder writes is intentionally not read: the
  /// SDK's `SseClient` owns the dev-server subscribe endpoint.
  static func loadFromBundle() -> NetworkConfig {
    var config = NetworkConfig()
    guard let url = Bundle.main.url(forResource: "aether_network_config", withExtension: "json"),
      let data = try? Data(contentsOf: url),
      let json = try? JSONSerialization.jsonObject(with: data, options: []) as? [String: Any]
    else {
      return config
    }
    let explicitScheme = (json["scheme"] as? String).flatMap { $0.isEmpty ? nil : $0 }
    if let explicitScheme {
      config.scheme = explicitScheme
    }
    if let host = json["host"] as? String, !host.isEmpty {
      config.host = host
    }
    if explicitScheme == nil {
      let lowerHost = config.host.lowercased()
      if lowerHost == "127.0.0.1" || lowerHost == "localhost" || lowerHost == "::1" {
        config.scheme = "http"
      }
    }
    if let port = json["port"] as? Int {
      config.port = port
    }
    if let route = json["default_route"] as? String, !route.isEmpty {
      config.defaultRoute = route
    }
    if let version = json["client_version"] as? String, !version.isEmpty {
      config.clientVersion = version
    }
    config.isDevRouteMode = (json["mode"] as? String) == "dev"
    return config
  }
}

/// An installed route's layout and the trust the bundler stamped on it from
/// `sandbox.trusted_routes` (`LayoutCache` keeps it bound to this exact layout).
struct InstalledRoute: Sendable {
  let routeKey: String
  let layoutBytes: Data
  let isTrusted: Bool
  let allowedRpc: [String]

  init(_ layout: RouteLayout) {
    routeKey = layout.route
    layoutBytes = layout.layoutBytes
    isTrusted = layout.isTrusted
    allowedRpc = layout.allowedRpcs
  }

  func trust(route: String) -> RouteTrust {
    RouteTrust(isTrusted: isTrusted, allowedRpc: allowedRpc, currentRoute: route)
  }
}

/// Bridges the canvas' navigation callbacks to the host model. Held strongly by the model because
/// `UiViewportCanvas` only keeps a weak reference to its listener.
public final class AppNavigationDelegate: NavigationListener, @unchecked Sendable {
  public var onNavigateCallback: ((String) -> Void)?
  public var onNavigateWithTransitionCallback: ((String, Bool, String?) -> Void)?
  public var onTitleChangedCallback: ((String) -> Void)?
  /// Whether the host takes a URL from another origin to open in a session of its own; `nil`
  /// leaves it to the system browser. See `NavigationListener.onOpenOrigin`.
  public var onOpenOriginCallback: ((String) -> Bool)?

  public init(onNavigate: ((String) -> Void)? = nil) {
    self.onNavigateCallback = onNavigate
  }

  public func onNavigate(url: String, replace: Bool) {
    onNavigateCallback?(url)
  }

  public func onNavigate(url: String, replace: Bool, transition: String?) {
    if let onNavigateWithTransitionCallback {
      onNavigateWithTransitionCallback(url, replace, transition)
    } else {
      onNavigateCallback?(url)
    }
  }

  public func onTitleChanged(title: String) {
    onTitleChangedCallback?(title)
  }

  public func onOpenOrigin(url: String) -> Bool {
    onOpenOriginCallback?(url) ?? false
  }
}

// Developer-host sessions: how an app built with `"app_kind": "dev_host"` and
// `sandbox.external_routes.trust: "per_origin"` (AetherUX) shows apps from other origins. Each
// origin gets a session of its own -- its own viewport, state store, router and native asset
// scope, no access to the host's installed routes or state -- and its routes are trusted only as
// far as its own server says and the developer allowed. The SDK decides which URLs come here
// (`NavigationListener.onOpenOrigin`); ordinary apps never create one: their policy never asks.

/// Whether `origin` is this device: a developer's own dev server, opened trusted without asking.
func isLoopbackOrigin(_ origin: String) -> Bool {
  guard let url = URL(string: origin), let host = url.host?.lowercased() else { return false }
  return host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
}

/// `host:port` of an origin, for prompts and the session bar.
func originDisplayName(_ origin: String) -> String {
  guard let range = origin.range(of: "://") else { return origin }
  return String(origin[range.upperBound...])
}

/// How the capability prompt names `capability`.
func capabilityLabel(_ capability: String) -> String {
  switch capability {
  case Capability.camera: return "use the camera"
  case Capability.clipboardRead: return "read the clipboard"
  case Capability.location: return "use your location"
  default: return "use \(capability)"
  }
}

/// A URL from another origin waiting for the developer to choose how to open it.
struct PendingOriginOpen: Equatable {
  let url: String
  let origin: String
}

/// A capability prompt waiting for the developer's answer.
struct ConsentRequest {
  let origin: String
  let capability: String
  let onResult: @MainActor @Sendable (Bool) -> Void
}

/// The developer's answers, remembered per origin: whether to open it trusted, the dev server
/// token (`X-Aether-Token`) that answer is bound to, and whether it may use each sensitive
/// capability.
struct OriginChoices {
  private let suiteName: String
  private let defaults: UserDefaults

  /// `suiteName` is the `UserDefaults` suite the answers live in; tests pass one of their own.
  init(suiteName: String = "aether_dev_host_origins") {
    self.suiteName = suiteName
    defaults = UserDefaults(suiteName: suiteName) ?? .standard
  }

  func trust(_ origin: String) -> Bool? { read("trust|\(origin)") }

  func setTrust(_ origin: String, trusted: Bool) {
    defaults.set(true, forKey: "origin|\(origin)")
    defaults.set(trusted, forKey: "trust|\(origin)")
  }

  func token(_ origin: String) -> String? {
    defaults.string(forKey: "token|\(origin)")
  }

  func setToken(_ origin: String, token: String) {
    defaults.set(true, forKey: "origin|\(origin)")
    defaults.set(token, forKey: "token|\(origin)")
  }

  func recordOrigin(_ origin: String) {
    defaults.set(true, forKey: "origin|\(origin)")
  }

  func consent(_ origin: String, capability: String) -> Bool? {
    read("consent|\(origin)|\(capability)")
  }

  func setConsent(_ origin: String, capability: String, allowed: Bool) {
    defaults.set(allowed, forKey: "consent|\(origin)|\(capability)")
  }

  /// Every origin that has been opened or remembered, so its persisted storage can be wiped.
  func rememberedOrigins() -> Set<String> {
    var origins = Set<String>()
    for key in defaults.dictionaryRepresentation().keys {
      if key.hasPrefix("origin|") {
        origins.insert(String(key.dropFirst("origin|".count)))
      } else if key.hasPrefix("trust|") {
        origins.insert(String(key.dropFirst("trust|".count)))
      } else if key.hasPrefix("token|") {
        origins.insert(String(key.dropFirst("token|".count)))
      } else if key.hasPrefix("consent|") {
        let rest = key.dropFirst("consent|".count)
        if let sep = rest.lastIndex(of: "|") {
          origins.insert(String(rest[..<sep]))
        }
      }
    }
    return origins
  }

  /// Forgets `origin`'s trust, paired server token, and capability consents (when a different
  /// server answers on the same LAN address), while keeping `origin` in `rememberedOrigins()` so a
  /// full reset still wipes its persisted storage namespace.
  func forget(_ origin: String) {
    defaults.removeObject(forKey: "trust|\(origin)")
    defaults.removeObject(forKey: "token|\(origin)")
    let consentPrefix = "consent|\(origin)|"
    for key in defaults.dictionaryRepresentation().keys where key.hasPrefix(consentPrefix) {
      defaults.removeObject(forKey: key)
    }
  }

  /// Forgets every answer, so each origin asks again the next time it opens.
  func clear() {
    defaults.removePersistentDomain(forName: suiteName)
  }

  private func read(_ key: String) -> Bool? {
    defaults.object(forKey: key) == nil ? nil : defaults.bool(forKey: key)
  }
}

/// The web home of AetherUX's open links (`tools/scaffolder.py` claims them for a dev host).
let openLinkHost = "aetherux.dev"
/// The custom scheme of AetherUX's open links: `aetherux://open?url=<url>&t=<token>`.
let openLinkScheme = "aetherux"

/// The parameters of an AetherUX open link, or `nil` when `raw` is not one:
/// `https://aetherux.dev/open#url=<url>&t=<token>` (which a phone's camera can also open; the
/// parameters may also be a query) or `aetherux://open?url=<url>&t=<token>`.
private func openLinkParams(_ raw: String) -> String? {
  let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
  let lower = trimmed.lowercased()
  func after(_ prefix: String) -> String? {
    guard lower.hasPrefix(prefix) else { return nil }
    let rest = String(trimmed.dropFirst(prefix.count))
    guard rest.isEmpty || "/?#".contains(rest.first!) else { return nil }
    return String(rest.drop(while: { $0 == "/" }))
  }
  guard let rest = after("https://\(openLinkHost)/open") ?? after("\(openLinkScheme)://open")
  else { return nil }
  let fragment = rest.firstIndex(of: "#").map { String(rest[rest.index(after: $0)...]) } ?? ""
  var query = ""
  if rest.hasPrefix("?") {
    query = String(rest.dropFirst().prefix(while: { $0 != "#" }))
  }
  return fragment.isEmpty ? query : fragment
}

/// Whether `raw` is an AetherUX open link (see `unwrapOpenLink`).
func isOpenLink(_ raw: String) -> Bool { openLinkParams(raw) != nil }

/// Unwraps an AetherUX open link to the dev server URL it carries, with its `t` (the server's
/// identity) as `?_aether_token=`, the way a plain QR code carries it. Done here, on the device:
/// opening one never asks aetherux.dev anything. Any other URL comes back unchanged; an open link
/// without an http(s) `url` that has a host is `nil`, so it is dropped.
func unwrapOpenLink(_ raw: String) -> String? {
  guard let params = openLinkParams(raw) else {
    return raw.trimmingCharacters(in: .whitespacesAndNewlines)
  }
  var values: [String: String] = [:]
  for part in params.split(separator: "&") {
    let pieces = part.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
    func decode(_ s: Substring) -> String {
      let plus = s.replacingOccurrences(of: "+", with: " ")
      return plus.removingPercentEncoding ?? plus
    }
    let key = decode(pieces[0])
    if values[key] == nil {
      values[key] = pieces.count > 1 ? decode(pieces[1]) : ""
    }
  }
  let inner = (values["url"] ?? "").trimmingCharacters(in: .whitespaces)
  guard let parsed = URL(string: inner), let scheme = parsed.scheme?.lowercased(),
    scheme == "http" || scheme == "https", let host = parsed.host, !host.isEmpty
  else { return nil }
  let token = (values["t"] ?? "").trimmingCharacters(in: .whitespaces)
  guard !token.isEmpty else { return inner }
  let hashIndex = inner.firstIndex(of: "#")
  let base = hashIndex.map { String(inner[..<$0]) } ?? inner
  let fragment = hashIndex.map { String(inner[$0...]) } ?? ""
  let encoded = token.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? token
  return "\(base)\(base.contains("?") ? "&" : "?")_aether_token=\(encoded)\(fragment)"
}

/// Strips a `?_aether_token=<token>` pairing parameter from `rawUrl`, returning the clean route
/// URL and the non-empty token (or `nil` when absent).
func extractPairingToken(_ rawUrl: String) -> (url: String, token: String?) {
  let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
  guard var components = URLComponents(string: trimmed),
    let items = components.queryItems,
    items.contains(where: { $0.name == "_aether_token" })
  else {
    return (trimmed, nil)
  }
  var token: String? = nil
  var kept: [URLQueryItem] = []
  for item in items {
    if item.name == "_aether_token" {
      if let value = item.value?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty {
        token = value
      }
    } else {
      kept.append(item)
    }
  }
  components.queryItems = kept.isEmpty ? nil : kept
  return (components.url?.absoluteString ?? trimmed, token)
}

/// What `verifySessionServerToken` decided about a session layout response.
enum SessionServerCheck: Equatable {
  /// Show it.
  case accepted
  /// Another dev server answers at the origin now: forget it and ask again.
  case serverChanged
  /// The origin is not an `aether dev` server (no `X-Aether-Token`), and the app's policy shows
  /// it only as one (`aetheruxClientRequiresDevServer`): refuse it.
  case notDevServer
}

/// Verifies or binds `origin`'s dev-server identity token (`X-Aether-Token`) on a session layout
/// response.
///
/// Loopback origins are never gated. For non-loopback origins:
/// - With `requireDevServer`, a response without a token is `.notDevServer`: a developer host
///   opens apps under development, not deployed ones. Anything remembered for an origin that
///   answered as a dev server before is forgotten.
/// - If `originChoices` has no token recorded yet and the server sent `serverToken`, binds it so
///   future responses must come from the same dev server.
/// - If `originChoices` has a recorded token and `serverToken` differs (or is missing), forgets
///   `origin`'s remembered trust, token, and capability consents and returns `.serverChanged` so
///   the host closes the session and asks again.
func verifySessionServerToken(
  origin: String, serverToken: String?, originChoices: OriginChoices,
  requireDevServer: Bool = false
) -> SessionServerCheck {
  if isLoopbackOrigin(origin) { return .accepted }
  let paired = originChoices.token(origin)
  if requireDevServer, serverToken?.isEmpty ?? true {
    if paired != nil { originChoices.forget(origin) }
    return .notDevServer
  }
  guard let paired else {
    if let serverToken, !serverToken.isEmpty {
      originChoices.setToken(origin, token: serverToken)
    }
    return .accepted
  }
  if serverToken == paired { return .accepted }
  originChoices.forget(origin)
  return .serverChanged
}

/// The `URLSession` layout fetches go through: the shared one, or one built from
/// `configuration` (tests install a `URLProtocol` stub there).
func harnessURLSession(_ configuration: URLSessionConfiguration?) -> URLSession {
  configuration.map { URLSession(configuration: $0) } ?? .shared
}

/// A session's own network identity: an ephemeral `URLSession` with its own in-memory cookies
/// and credentials and no shared cache, so the app never carries the host's (even to the host's
/// own backend) and leaves none behind when it closes. `template` only lends its protocol stubs
/// and timeouts (tests); the cookie and credential stores are always the session's own.
func sessionNetwork(template: URLSessionConfiguration?) -> URLSession {
  let configuration = URLSessionConfiguration.ephemeral
  if let template {
    configuration.protocolClasses = template.protocolClasses
    configuration.timeoutIntervalForRequest = template.timeoutIntervalForRequest
    configuration.timeoutIntervalForResource = template.timeoutIntervalForResource
  }
  return URLSession(configuration: configuration)
}

/// An app from another `origin` a developer host opened in a session of its own: its own state
/// store, viewport and router, no `LayoutCache` (so none of the host's installed routes is
/// reachable), its own native asset scope, and routes trusted only when its own server says so
/// and the developer opened it `trusted`. The SDK opens no other origin in-app from it.
@MainActor
final class OriginSession: ObservableObject {
  let origin: String
  let trusted: Bool
  let stateStore = StateStore()
  /// SDK wrapper around `stateStore`; the session's own `SseClient` routes `dynamic_state` pushes
  /// through it, so they land in the session's store, never the host's.
  let observableStateStore: ObservableStateStore
  /// The session's history, apart from the host's (`Router.shared`). The SDK records the
  /// session's navigations here; back past its first route closes the session. Qualified because
  /// the core module has a `Router` of its own (the ROUTER component's).
  let router = AetherUXSdk.Router()
  let navigationDelegate = AppNavigationDelegate()
  /// The core native asset scope (`NativeAssetSessions.begin()`) its viewports and fetches use.
  let nativeAssetScope: UInt64
  @Published private(set) var viewportState = UiViewportState()
  @Published private(set) var viewportTrust: RouteTrust
  @Published private(set) var hasRoot = false
  @Published private(set) var isLoading = false
  @Published private(set) var errorMessage: String? = nil
  @Published private(set) var scriptModule: String? = nil
  /// Called when the app asks to leave (back at its first route).
  var onCloseRequested: (() -> Void)?
  /// Called when `X-Aether-Token` no longer matches the paired token for `origin`, with the route
  /// that was being loaded so the host can close the session and ask again.
  var onTokenMismatch: ((String) -> Void)?

  /// Everything the session's app sends goes through this: its layouts and stream here, and the
  /// SDK's requests through `RuntimeEnv.sessionURLSession`, which the host points at it.
  let network: URLSession

  private let clientVersion: String
  private let originChoices: OriginChoices
  /// Whether `origin` shows only once it answers as an `aether dev` server (the app's policy,
  /// `aetheruxClientRequiresDevServer`): a developer host opens apps under development.
  private let requiresDevServer: Bool
  private let logger = RuntimeEnv.shared.logger
  private var currentRoute: String? = nil
  private var fetchTask: Task<Void, Never>? = nil
  /// The session's own dev-server stream (hot reload), against its own origin.
  private var sseClient: SseClient? = nil
  private var isClosed = false

  init(
    origin: String, trusted: Bool, clientVersion: String, nativeAssetScope: UInt64,
    layoutCache: LayoutCache? = nil, originChoices: OriginChoices = OriginChoices(),
    urlSessionConfiguration: URLSessionConfiguration? = nil, requiresDevServer: Bool = false
  ) {
    self.origin = origin
    self.trusted = trusted
    self.clientVersion = clientVersion
    self.nativeAssetScope = nativeAssetScope
    self.originChoices = originChoices
    self.requiresDevServer = requiresDevServer
    network = sessionNetwork(template: urlSessionConfiguration)
    stateStore.bindPersistentStorage(layoutCache: layoutCache, namespaceId: "origin:\(origin)")
    viewportTrust = RouteTrust(isTrusted: false, sessionOrigin: origin)
    observableStateStore = ObservableStateStore(coreStore: stateStore)
    navigationDelegate.onNavigateCallback = { [weak self] path in
      Task { @MainActor in
        self?.navigate(to: path)
      }
    }
  }

  var displayName: String { originDisplayName(origin) }

  func start(url: String) {
    // The first route is the root of the session's history: back from it leaves the session.
    router.clear()
    router.push(url)
    load(url)
    startLiveStream()
  }

  func reload() {
    guard let currentRoute else { return }
    load(currentRoute)
  }

  func close() {
    isClosed = true
    fetchTask?.cancel()
    fetchTask = nil
    stopLiveStream()
    RouteTrustRegistry.shared.unregister(stateStore)
    // Cancelled rather than invalidated: a fetch already scheduled may still ask it for a task,
    // which an invalidated session answers with an exception. It has no delegate, so dropping it
    // frees it, its cookies with it.
    network.getAllTasks { tasks in tasks.forEach { $0.cancel() } }
  }

  /// Hot reload for the session's app: its own server's dev stream, as the host keeps one for
  /// its own. A change there reloads the session's route; state pushes land in the session's
  /// store under the session's trust. Whether or not the host itself is a dev build: a session
  /// is always another developer's dev server, so its stream may use plain http.
  func startLiveStream() {
    stopLiveStream()
    guard !isClosed, let baseUrl = URL(string: origin) else { return }
    let client = SseClient(
      baseUrl: baseUrl, stateStore: observableStateStore,
      sessionConfiguration: network.configuration)
    client.clientVersion = clientVersion
    client.allowsPlainHTTP = true
    client.onReloadRequested = { [weak self] in
      Task { @MainActor [weak self] in self?.reload() }
    }
    var hasConnectedBefore = false
    let logger = self.logger
    client.onEvent = { [weak self] name, json in
      switch name {
      case "connected":
        // The first layout is already loading; only a reconnect needs a refresh.
        if hasConnectedBefore {
          Task { @MainActor [weak self] in self?.reload() }
        }
        hasConnectedBefore = true
      case "compiler_error":
        let message =
          (json["message"] as? String) ?? (json["error"] as? String) ?? String(describing: json)
        logger.error("Session dev server compiler error: \(message, privacy: .public)")
      default:
        break
      }
    }
    sseClient = client
    client.connect()
  }

  func stopLiveStream() {
    sseClient?.close()
    sseClient = nil
  }

  /// Loads a route the session's layout navigated to. The SDK has already recorded it in
  /// `router` and sent other origins to the system browser; `performFetch` still refuses
  /// anything that resolves off the session's origin.
  func navigate(to path: String) {
    guard !isClosed else { return }
    if path == "back" {
      goBack()
      return
    }
    let target = path.trimmingCharacters(in: .whitespacesAndNewlines)
    let lower = target.lowercased()
    if lower.hasPrefix("mailto:") || lower.hasPrefix("tel:") {
      openInSystem(target)
      return
    }
    load(target)
  }

  /// Shows the route the SDK's back left current in `router`; past the first one, back to the
  /// host.
  func goBack() {
    guard let previous = router.currentRoute else {
      onCloseRequested?()
      return
    }
    load(previous)
  }

  private func openInSystem(_ target: String) {
    guard let url = URL(string: target) else { return }
    logger.info("A session's app opened a URL outside the app")
    PlatformShim.openURL(url)
  }

  private func load(_ route: String) {
    fetchTask?.cancel()
    // Recorded now, so a reload that comes early (hot reload) refetches the route in flight.
    currentRoute = route
    fetchTask = Task { await performFetch(route: route) }
  }

  private func performFetch(route: String) async {
    isLoading = true
    errorMessage = nil
    defer { isLoading = false }

    // Resolved against the base URL, which follows the session while it is open; whatever that
    // yields must still be on the session's own origin.
    guard let url = HostModel.layoutURL(for: route), aetherOrigin(of: url) == origin else {
      fail("Cannot load \(route) from \(displayName)")
      return
    }
    let request = HostModel.layoutRequest(url: url, clientVersion: clientVersion)
    do {
      var (data, response) = try await network.data(for: request)
      guard !Task.isCancelled, !isClosed else { return }
      guard var http = response as? HTTPURLResponse else {
        throw URLError(.badServerResponse)
      }
      if HostModel.shouldTryStaticPbFallback(http: http, data: data) {
        for fallbackURL in HostModel.staticPbFallbackURLs(for: url) {
          let fallbackRequest = HostModel.layoutRequest(
            url: fallbackURL, clientVersion: clientVersion)
          let (fallbackData, fallbackResponse) = try await network.data(for: fallbackRequest)
          guard !Task.isCancelled, !isClosed else { return }
          if let fallbackHttp = fallbackResponse as? HTTPURLResponse,
            (200..<300).contains(fallbackHttp.statusCode),
            !fallbackData.isEmpty,
            !HostModel.isStaticHtmlResponse(http: fallbackHttp, data: fallbackData)
          {
            data = fallbackData
            http = fallbackHttp
            break
          }
        }
      }
      // A redirect off the origin would be another app shown inside this session.
      guard http.url.flatMap(aetherOrigin(of:)) == origin else {
        fail("\(displayName) redirected \(route) to another origin")
        return
      }
      guard (200..<300).contains(http.statusCode), !data.isEmpty else {
        fail("\(displayName) responded with HTTP \(http.statusCode) for \(route)")
        return
      }
      let rawToken = http.value(forHTTPHeaderField: "X-Aether-Token")?
        .trimmingCharacters(in: .whitespacesAndNewlines)
      let serverToken = (rawToken?.isEmpty == false) ? rawToken : nil
      switch verifySessionServerToken(
        origin: origin, serverToken: serverToken, originChoices: originChoices,
        requireDevServer: requiresDevServer)
      {
      case .accepted:
        break
      case .serverChanged:
        logger.warning(
          "Session server token changed for \(self.displayName, privacy: .public); asking again")
        onTokenMismatch?(route)
        return
      case .notDevServer:
        // A developer host opens apps under development, not deployed ones: nothing of this
        // origin is shown or remembered, and its stream stops.
        logger.warning("\(self.displayName, privacy: .public) is not an aether dev server")
        originChoices.forget(origin)
        stopLiveStream()
        errorMessage =
          "\(displayName) is not an Aether dev server. AetherUX opens apps served by "
          + "\"aether dev\"."
        return
      }
      let network = self.network
      await NativeAssetFetcher.fetchMissing(for: data, scope: nativeAssetScope) {
        try await network.data(for: $0)
      }
      guard !Task.isCancelled, !isClosed else { return }
      // The origin's own server decides, capped by the developer's choice.
      let routeTrusted = trusted && HostModel.isRouteTrusted(http: http, layoutBytes: data)
      try apply(
        layoutBytes: data,
        trust: RouteTrust(
          isTrusted: routeTrusted, allowedRpc: [], currentRoute: route, sessionOrigin: origin))
      currentRoute = route
      logger.info("Session route \(route, privacy: .public) loaded (trusted: \(routeTrusted))")
    } catch is CancellationError {
      return
    } catch let error as URLError where error.code == .cancelled {
      return
    } catch {
      fail("Could not load \(route) from \(displayName) (\(error.localizedDescription))")
    }
  }

  private func fail(_ message: String) {
    logger.error("Session load failed: \(message, privacy: .public)")
    if !hasRoot {
      errorMessage = message
    }
  }

  /// Parses a serialised `LayoutResponse` into a fresh viewport with no layout cache, tagged with
  /// the session's native asset scope so styles it carries land in the session's scope only.
  private func apply(layoutBytes: Data, trust: RouteTrust) throws {
    let newViewportState = UiViewportState()
    newViewportState.setNativeAssetScope(scope: nativeAssetScope)
    if hasRoot {
      LifecycleScopes.leave(
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationDelegate,
        layoutCache: nil,
        namespace: "default_static",
        trust: viewportTrust,
        scheduler: ActionScheduler()
      )
    }
    _ = stateStore.resetRouteState()
    // Register trust before `applySerializedLayout` so initial state bindings (e.g. `storage.*`)
    // evaluate under the route's trust on mount, and so the session's stream writes state under
    // this route's trust even before (or without) a canvas registering it.
    RouteTrustRegistry.shared.register(trust, for: stateStore)
    try applySerializedLayout(
      bytes: layoutBytes, viewportState: newViewportState, stateStore: stateStore)
    registerViewportGeneration(vp: newViewportState.getRawPointerOrZero())
    LfhCache.shared.syncNativeAssets()
    let script = newViewportState.getScriptModule()
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: nil)
    if !script.isEmpty {
      try? engine.loadJsBundle(bundleJs: script)
    }
    engine.runStateDerivation(viewportState: newViewportState)
    _ = LifecycleScopes.settle(
      viewportState: newViewportState,
      stateStore: stateStore,
      navigationListener: navigationDelegate,
      layoutCache: nil,
      namespace: "default_static",
      trust: trust,
      scheduler: ActionScheduler()
    )
    let initialChanges = stateStore.pollStateChanges()
    if !initialChanges.isEmpty {
      _ = try? newViewportState.applyChangedKeysHandles(keys: initialChanges.map { $0.key })
    }
    scriptModule = script.isEmpty ? nil : script
    viewportTrust = trust
    viewportState = newViewportState
    hasRoot = newViewportState.getRootNodeId() != nil
  }
}

/// Host-side session for the showcase surface: owns the SDK objects that must outlive SwiftUI
/// view identity (`StateStore`, `LayoutCache`), loads layouts, and keeps the dev-server live
/// stream open. All published state is mutated on the main actor; network and disk work runs on
/// background tasks.
@MainActor
final class HostModel: ObservableObject {
  @Published private(set) var viewportState = UiViewportState()
  @Published private(set) var hasRoot = false
  @Published private(set) var isLoading = false
  @Published private(set) var errorMessage: String? = nil
  @Published private(set) var scriptModule: String? = nil
  /// Trust the canvas renders `viewportState` under, from the route itself and never assumed:
  /// what the bundler stamped on the installed route from `sandbox.trusted_routes`, or the app
  /// server's `X-Aether-Trust` for a layout it served. Untrusted for anything else, including
  /// deep-link payloads and layouts from other servers.
  @Published private(set) var viewportTrust: RouteTrust = .untrusted(route: "", allowedRpc: [])

  let stateStore = StateStore()
  /// SDK wrapper around `stateStore`; `SseClient` routes `dynamic_state` pushes through it.
  let observableStateStore: ObservableStateStore
  let layoutCache = LayoutCache()
  let navigationDelegate = AppNavigationDelegate()
  private(set) var config = NetworkConfig()
  /// The app's own server, as bundled: the only origin whose `X-Aether-Trust` is believed for the
  /// host's routes. An app from another origin is shown in a session of its own (`session`),
  /// which checks its own origin instead; this one never moves.
  private var appServerOrigin: String? = nil
  /// This app's policy for origins it does not own (`app_kind` and `sandbox.external_routes`),
  /// from the bundle it ships and only there. Closed until a bundle says otherwise: no foreign
  /// origin opens in-app. The SDK applies it (`RuntimeEnv.appPolicy`) and hands this model
  /// only the URLs that are to open in a session (`onOpenOrigin`).
  var appPolicy = ClientAppPolicy(devHost: false, externalAllow: [], perOriginTrust: false) {
    didSet { RuntimeEnv.shared.appPolicy = appPolicy }
  }
  /// Where this app's server mounts its routes (`base_path`), from the bundle it ships. The SDK
  /// uses it (`RuntimeEnv.basePath`) except while a session for another origin is open.
  private var hostBasePath = ""

  // Developer host only (`"app_kind": "dev_host"`): the app from another origin being shown, a
  // URL waiting for the developer to choose how to open it, and capability prompts.
  @Published private(set) var session: OriginSession? = nil
  @Published private(set) var pendingOpen: PendingOriginOpen? = nil
  @Published private(set) var pendingConsents: [ConsentRequest] = []
  let originChoices: OriginChoices
  /// Base configuration for layout fetches and dev streams, the host's and its sessions'; nil
  /// uses the shared session. Tests install a `URLProtocol` stub here.
  let urlSessionConfiguration: URLSessionConfiguration?
  private lazy var urlSession = harnessURLSession(urlSessionConfiguration)

  private let logger = RuntimeEnv.shared.logger
  private var didStart = false
  /// Whether `appPolicy` has been read from the bundle; an open link waits for it (`pendingLink`).
  private var policyKnown = false
  private var pendingLink: String? = nil
  private var fetchTask: Task<Void, Never>? = nil
  private var sseClient: SseClient? = nil
  private var lastAppliedLayoutBytes: Data? = nil

  init(
    originChoices: OriginChoices = OriginChoices(),
    urlSessionConfiguration: URLSessionConfiguration? = nil
  ) {
    self.originChoices = originChoices
    self.urlSessionConfiguration = urlSessionConfiguration
    stateStore.bindPersistentStorage(layoutCache: layoutCache, namespaceId: "default")
    observableStateStore = ObservableStateStore(coreStore: stateStore)
    navigationDelegate.onNavigateCallback = { [weak self] path in
      Task { @MainActor in
        self?.navigate(to: path)
      }
    }
    navigationDelegate.onNavigateWithTransitionCallback = { [weak self] path, _, transition in
      Task { @MainActor in
        self?.navigate(to: path, transition: transition)
      }
    }
    // The SDK asks only for a developer host's per-origin URLs. Taking one means asking the
    // developer (or reusing their answer) and opening a session; this may run off the main
    // thread, so the work hops there and the answer is just "taken".
    navigationDelegate.onOpenOriginCallback = { [weak self] url in
      guard let self else { return false }
      Task { @MainActor in
        self.requestOpen(url: url)
      }
      return true
    }
  }

  /// Boots the session once: registers native views, configures `RuntimeEnv`, initialises
  /// the layout cache, renders the bundled layout (or fetches one) and opens the live stream.
  func start() {
    guard !didStart else { return }
    didStart = true

    NativeViewsRegistry.registerAll()
    // Host-owned presentation seam: without this, `aether.device.showFilePicker()` rejects with
    // "No file picker is available" (see DeviceHardware.filePickerAdapter).
    #if canImport(UIKit)
      DeviceHardware.shared.filePickerAdapter = UIKitFilePickerAdapter()
    #elseif canImport(AppKit)
      DeviceHardware.shared.filePickerAdapter = AppKitFilePickerAdapter()
    #endif
    installCapabilityConsent()

    let cache = layoutCache
    Task {
      // Reading the bundled config and opening the SQLite cache are disk I/O; keep them off main.
      let loaded = await Task.detached(priority: .userInitiated) { () -> NetworkConfig in
        Self.initializeLayoutCache(cache)
        Self.loadNativeSeed(cache)
        return NetworkConfig.loadFromBundle()
      }.value
      apply(config: loaded)
      await loadOfflineBundle()
      startLiveStream()
    }
  }

  /// Apps opened in a session of their own ask before using the camera, the clipboard or the
  /// location; without a handler the SDK refuses those outright.
  func installCapabilityConsent() {
    RuntimeEnv.shared.capabilityConsent = { [weak self] origin, capability, onResult in
      guard let self else {
        onResult(false)
        return
      }
      self.requestConsent(origin: origin, capability: capability, onResult: onResult)
    }
  }

  func stop() {
    stopLiveStream()
    fetchTask?.cancel()
    fetchTask = nil
  }

  /// Loads `route` (a server path such as `/index`, or an absolute URL) from the server. Passing
  /// `nil` reloads the active route when one is showing, or the configured default route. Ignored
  /// while a session covers the host: the base URL then points at the session's origin, not this
  /// app's server.
  ///
  /// `transition` animates the swap when the route changes. With `installedFallback`, the
  /// installed copy of the route shows when the server cannot answer for it (dev mode's
  /// server-first resolution, Android `RouteResolver.resolve`'s `remote() ?: local()`).
  func fetchLayout(route: String? = nil, transition: String? = nil, installedFallback: Bool = false)
  {
    guard session == nil else {
      logger.info("Ignoring a host layout load while a session is open")
      return
    }
    fetchTask?.cancel()
    let current = viewportTrust.currentRoute
    let target = route ?? (!current.isEmpty ? current : config.defaultRoute)
    fetchTask = Task {
      await performFetch(
        route: target, transition: transition, installedFallback: installedFallback)
    }
  }

  /// Reloads whatever is showing: the open session's route, or the host's default route.
  func reload() {
    if let session {
      session.reload()
    } else {
      fetchLayout()
    }
  }

  /// Returns to the bundled launcher layout (or the default route when no bundle is shipped).
  func returnHome(transition: String? = nil) {
    ScreenTransitionRegistry.shared.setActiveTransition(transition, for: stateStore)
    closeSession()
    fetchTask?.cancel()
    let defaultRoute = config.defaultRoute
    let hasLocaleOverride =
      !(savedAppLocale()?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
    let localizedInstalled = hasLocaleOverride ? installedLocalePrefixedRoute(defaultRoute) : nil
    // Dev mode: the server's copy first, the installed one only when the server cannot answer
    // (Android `RouteResolver`). Showing the installed copy and then the server's swapped the
    // screen twice: the page reflowed, and the second, unanimated swap cut the transition short.
    if policyKnown, config.isDevRouteMode {
      fetchLayout(route: defaultRoute, transition: transition, installedFallback: true)
      return
    }
    if policyKnown, let installed = localizedInstalled ?? installedRoute(defaultRoute) {
      do {
        try apply(
          layoutBytes: installed.layoutBytes,
          trust: installed.trust(route: defaultRoute),
          transition: transition
        )
        if hasLocaleOverride && localizedInstalled == nil {
          fetchLayout(route: defaultRoute)
        }
        return
      } catch {
        logger.error(
          "Failed applying installed home route: \(error.localizedDescription, privacy: .public)")
      }
    }
    fetchTask = Task { await loadOfflineBundle() }
  }

  /// Handles a navigation request coming from the host's rendered layout.
  func navigate(to path: String, transition: String? = nil) {
    guard session == nil else {
      logger.info("Ignoring a host navigation while a session is open")
      return
    }
    ScreenTransitionRegistry.shared.setActiveTransition(transition, for: stateStore)
    logger.info("Navigating to \(path, privacy: .public)")
    if path == "/" || path == "/index" || path == "index" {
      returnHome(transition: transition)
      return
    }
    let target = path.trimmingCharacters(in: .whitespacesAndNewlines)
    let lower = target.lowercased()
    if lower.hasPrefix("mailto:") || lower.hasPrefix("tel:") {
      openInSystem(target)
      return
    }
    if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
      // The SDK already applied the app's policy: what reaches here is this app's server or an
      // origin the policy shows in place. `performFetch` believes only this app's server, so
      // anything else stays untrusted.
      fetchLayout(route: target)
      return
    }
    // Dev mode: the server's copy first, the installed one only when the server cannot answer
    // (Android `RouteResolver.resolve`: `remote() ?: local()`), so the screen swaps once, animated.
    if config.isDevRouteMode {
      fetchLayout(route: path, transition: transition, installedFallback: true)
      return
    }
    // Show the bundled route immediately when available, and when a locale override lacks a
    // pre-bundled variant also refresh asynchronously from the server.
    let hasLocaleOverride =
      !(savedAppLocale()?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
    let localizedInstalled = hasLocaleOverride ? installedLocalePrefixedRoute(path) : nil
    if let installed = localizedInstalled ?? installedRoute(path) {
      fetchTask?.cancel()
      do {
        try apply(
          layoutBytes: installed.layoutBytes,
          trust: installed.trust(route: path),
          transition: transition
        )
        if hasLocaleOverride && localizedInstalled == nil {
          fetchLayout(route: path)
        }
        return
      } catch {
        logger.error(
          "Failed applying the installed route: \(error.localizedDescription, privacy: .public)")
      }
    }
    fetchLayout(route: path, transition: transition)
  }

  /// Hands `target` to the system (browser, mail, dialer) instead of showing it in-app.
  private func openInSystem(_ target: String) {
    guard let url = URL(string: target) else { return }
    logger.info("Opening a URL outside the app")
    PlatformShim.openURL(url)
  }

  // MARK: - Origin sessions (developer host)

  /// Opens `url`, an app from another origin the SDK handed over (`onOpenOrigin`), once the
  /// developer has chosen how: trusted or not. Their own dev server on this device opens trusted
  /// without asking; otherwise a remembered answer is reused, or the developer is asked.
  ///
  /// A QR code's `?_aether_token=<token>` names the dev server that printed it. It never skips
  /// that first question (anyone can print a QR code); it binds the origin to that server, so a
  /// response from any other is refused, and when it names a different server than the one
  /// remembered, everything remembered for the origin, its storage included, is forgotten first.
  ///
  /// `rawUrl` may be an AetherUX open link (`unwrapOpenLink`). One that came from outside the app
  /// (`fromOutside`) always asks, even for a loopback origin: on a phone, that is whatever happens
  /// to listen there, not the developer's own server.
  func requestOpen(url rawUrl: String, fromOutside: Bool = false) {
    guard let unwrapped = unwrapOpenLink(rawUrl) else {
      logger.warning("Dropping an open link without a dev server URL")
      return
    }
    let (url, qrToken) = extractPairingToken(unwrapped)
    // The SDK only hands over http(s) URLs with an origin; anything else is dropped.
    guard let parsed = URL(string: url), let origin = aetherOrigin(of: parsed) else {
      logger.warning("Dropping a session request for a URL without an origin")
      return
    }
    originChoices.recordOrigin(origin)
    if isLoopbackOrigin(origin) && !fromOutside {
      openSession(url: url, origin: origin, trusted: true)
      return
    }
    if let qrToken {
      if let paired = originChoices.token(origin), paired != qrToken {
        forgetOrigin(origin)
      }
      originChoices.setToken(origin, token: qrToken)
    }
    if let remembered = originChoices.trust(origin) {
      openSession(url: url, origin: origin, trusted: remembered)
    } else {
      pendingOpen = PendingOriginOpen(url: url, origin: origin)
    }
  }

  /// Opens the dev server an AetherUX open link the system handed this app carries: a QR code
  /// scanned with the phone's camera, or a link tapped elsewhere. Only a developer host claims
  /// those links (`tools/scaffolder.py`) and only a developer host acts on them. One that arrives
  /// before the app has read its policy from its bundle waits for it. The dev server it names must
  /// be one this app's policy opens in a session (`sandbox.external_routes.allow`), as for one an
  /// app navigates to: a link cannot widen the policy.
  func openLink(_ link: String) {
    guard isOpenLink(link) else { return }
    guard appPolicy.devHost else {
      if !policyKnown {
        pendingLink = link
      } else {
        logger.warning("Ignoring an open link: this app is not a developer host")
      }
      return
    }
    guard let target = unwrapOpenLink(link).map({ extractPairingToken($0).url }),
      aetheruxClientExternalAccess(policy: appPolicy, url: target) == .perOrigin
    else {
      logger.warning("Ignoring an open link to a server this app's policy does not open")
      return
    }
    requestOpen(url: link, fromOutside: true)
  }

  /// The developer's answer to `pendingOpen`: trusted, untrusted, or `nil` to cancel.
  func answerOpen(trusted: Bool?) {
    guard let pending = pendingOpen else { return }
    pendingOpen = nil
    guard let trusted else { return }
    originChoices.setTrust(pending.origin, trusted: trusted)
    openSession(url: pending.url, origin: pending.origin, trusted: trusted)
  }

  /// Shows `url` in a session of its own for `origin`: its own viewport, state store, router and
  /// native asset scope, none of this app's installed routes, and trust from its own server only
  /// when the developer trusted it. The base URL follows the session so the app's relative
  /// requests reach its own server; the host's live stream pauses meanwhile.
  private func openSession(url: String, origin: String, trusted: Bool) {
    closeSession()
    guard let base = URL(string: origin) else { return }
    // Before the session's first fetch, so nothing it loads can restyle the host.
    let scope = NativeAssetSessions.begin()
    guard scope != 0 else {
      logger.error("Not opening a session: its native asset scope could not begin")
      return
    }
    fetchTask?.cancel()
    stopLiveStream()
    originChoices.recordOrigin(origin)
    RuntimeEnv.shared.baseURL = base
    // This app's `base_path` says where its own server mounts routes, not where the session's does.
    RuntimeEnv.shared.basePath = ""
    let session = OriginSession(
      origin: origin, trusted: trusted, clientVersion: config.clientVersion,
      nativeAssetScope: scope, layoutCache: layoutCache, originChoices: originChoices,
      urlSessionConfiguration: urlSessionConfiguration,
      requiresDevServer: aetheruxClientRequiresDevServer(policy: appPolicy, url: url))
    session.onCloseRequested = { [weak self, weak session] in
      guard let self, let session, self.session === session else { return }
      self.closeSession()
    }
    session.onTokenMismatch = { [weak self, weak session] route in
      guard let self, let session, self.session === session else { return }
      let origin = session.origin
      let reopenUrl =
        route.hasPrefix("http://") || route.hasPrefix("https://")
        ? route
        : "\(origin)\(route.hasPrefix("/") ? route : "/\(route)")"
      // Another server answers there now: nothing remembered for the old one carries over.
      self.forgetOrigin(origin)
      self.pendingOpen = PendingOriginOpen(url: reopenUrl, origin: origin)
    }
    self.session = session
    // The SDK's own requests for the session's routes use the session's network identity.
    RuntimeEnv.shared.sessionURLSession = session.network
    logger.info("Opening \(origin, privacy: .public) in its own session (trusted: \(trusted))")
    session.start(url: url)
  }

  /// Forgets everything remembered for `origin` (trust, server token, consents) and wipes its
  /// persisted storage, closing its session first if it is open: another server answers there.
  func forgetOrigin(_ origin: String) {
    if session?.origin == origin { closeSession() }
    originChoices.forget(origin)
    try? layoutCache.dbClearNamespace(namespaceId: "origin:\(origin)")
  }

  /// Back to this app's own routes and server.
  func closeSession() {
    guard let session else { return }
    session.close()
    // The host's styles and tokens come back before its canvas shows again.
    NativeAssetSessions.end()
    // Nothing the session fetched or warmed outlives it (Android drops the same on close).
    ResourceCacheManager.shared.evict(origin: session.origin)
    PrefetchManager.shared.evict(origin: session.origin)
    self.session = nil
    RuntimeEnv.shared.sessionURLSession = nil
    // Nothing the closed session asked for is granted later.
    let stale = pendingConsents.filter { $0.origin == session.origin }
    pendingConsents.removeAll { $0.origin == session.origin }
    for request in stale { request.onResult(false) }
    if let baseURL = config.baseURL {
      RuntimeEnv.shared.baseURL = baseURL
    }
    RuntimeEnv.shared.basePath = hostBasePath
    if didStart { startLiveStream() }
  }

  /// The harness's own host functions, which exist only in a developer host. Called once the
  /// bundle's policy is known; any other app has them unregistered. Trusted-only (the default),
  /// and the SDK never lets a session call them.
  func registerDevHostFunctions() {
    let resetOrigins = "aether.devHost.resetOrigins"
    guard appPolicy.devHost else {
      HostFunctionRegistry.shared.unregister(resetOrigins)
      return
    }
    HostFunctionRegistry.shared.register(resetOrigins) { [weak self] _ in
      // Host functions run on the dispatching thread; the choices and the session are this
      // model's main-actor state. The open session closes before its storage is wiped, so
      // nothing it still holds is written back after.
      Task { @MainActor in
        guard let self else { return }
        var origins = self.originChoices.rememberedOrigins()
        if let activeOrigin = self.session?.origin {
          origins.insert(activeOrigin)
        }
        self.closeSession()
        for origin in origins {
          try? self.layoutCache.dbClearNamespace(namespaceId: "origin:\(origin)")
        }
        self.originChoices.clear()
        self.logger.info("Forgot every remembered origin choice and cleared per-origin storage")
      }
      return nil
    }
  }

  /// Asks the developer, once per origin and capability, before a session's app uses it. Only
  /// the open session's origin can be granted anything.
  func requestConsent(
    origin: String, capability: String, onResult: @escaping @MainActor @Sendable (Bool) -> Void
  ) {
    guard session?.origin == origin else {
      onResult(false)
      return
    }
    if let remembered = originChoices.consent(origin, capability: capability) {
      onResult(remembered)
      return
    }
    pendingConsents.append(
      ConsentRequest(origin: origin, capability: capability, onResult: onResult))
  }

  /// The developer's answer to the first pending capability prompt, remembered.
  func answerConsent(allowed: Bool) {
    guard !pendingConsents.isEmpty else { return }
    let request = pendingConsents.removeFirst()
    originChoices.setConsent(request.origin, capability: request.capability, allowed: allowed)
    request.onResult(allowed)
  }

  /// The locale-prefixed installed copy of `route` (`/<locale>/...` or `/<lang>/...`) when the
  /// user has chosen an in-app locale and the bundle ships that prefix, or nil.
  private func installedLocalePrefixedRoute(_ route: String) -> InstalledRoute? {
    let clean = route.hasPrefix("/") ? route : "/\(route)"
    guard !route.contains("://"),
      let tag = savedAppLocale()?.trimmingCharacters(in: .whitespacesAndNewlines), !tag.isEmpty
    else {
      return nil
    }
    // `savedAppLocale` may use `_` (`en_XA`); bundle keys use BCP-47 `-` (`en-XA`).
    let bcp47 = tag.replacingOccurrences(of: "_", with: "-")
    var candidates: [String] = [bcp47]
    let primary =
      tag.split(whereSeparator: { $0 == "-" || $0 == "_" }).first.map(String.init) ?? ""
    if !primary.isEmpty && !candidates.contains(primary) {
      candidates.append(primary)
    }
    for cand in candidates {
      if clean != "/\(cand)" && !clean.hasPrefix("/\(cand)/") {
        let prefixed = clean == "/" ? "/\(cand)" : "/\(cand)\(clean)"
        if let resolved = aetheruxClientResolveRoute(path: prefixed, layoutCache: layoutCache) {
          return InstalledRoute(resolved)
        }
      }
    }
    return nil
  }

  /// The installed copy of `route`, with the trust the bundler stamped on it.
  /// When the user has chosen an in-app locale, a locale-prefixed installed route (`/<locale>/...`
  /// or `/<lang>/...`) is preferred over the unprefixed one so offline language switches resolve
  /// localized layouts.
  private func installedRoute(_ route: String) -> InstalledRoute? {
    if let prefixed = installedLocalePrefixedRoute(route) {
      return prefixed
    }
    return aetheruxClientResolveRoute(path: route, layoutCache: layoutCache).map(
      InstalledRoute.init)
  }

  /// Applies a layout delivered out of band, e.g. from an `aether://preview?payload=` deep link.
  /// Any app or web page can open that link, so the payload is only honoured in dev mode and its
  /// scripts run as an untrusted route (no clipboard, camera, host-route navigation or RPC).
  func applyDeepLinkPayload(_ data: Data) {
    guard RuntimeEnv.shared.isDevMode else {
      logger.warning("Ignoring aether://preview deep link outside dev mode")
      return
    }
    closeSession()
    isLoading = true
    errorMessage = nil
    do {
      try apply(layoutBytes: data, trust: .untrusted(route: "", allowedRpc: []))
    } catch {
      errorMessage = "Layout apply error: \(error.localizedDescription)"
    }
    isLoading = false
  }

  // MARK: - Configuration

  private func apply(config loaded: NetworkConfig) {
    if appServerOrigin == nil {
      appServerOrigin = loaded.baseURL.flatMap(aetherOrigin(of:))
    }
    config = loaded
    if let baseURL = loaded.baseURL {
      RuntimeEnv.shared.baseURL = baseURL
    }
    logger.info(
      "Aether base URL: \(RuntimeEnv.shared.baseURL.absoluteString, privacy: .public)")
  }

  /// Opens the on-disk layout cache in Application Support and hands it to the Rust core. The
  /// cache is fully reproducible from the server, so the directory is excluded from backups.
  /// Runs off the main thread.
  private nonisolated static func initializeLayoutCache(_ cache: LayoutCache) {
    let logger = RuntimeEnv.shared.logger
    let fileManager = FileManager.default
    guard
      let supportDir = fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask)
        .first
    else {
      logger.error("Layout cache disabled: no Application Support directory")
      return
    }
    var cacheDir = supportDir.appendingPathComponent("AetherUX", isDirectory: true)
    do {
      try fileManager.createDirectory(at: cacheDir, withIntermediateDirectories: true)
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      try cacheDir.setResourceValues(values)
    } catch {
      logger.error(
        "Layout cache directory setup failed: \(error.localizedDescription, privacy: .public)")
      return
    }

    let dbPath = cacheDir.appendingPathComponent("aether_layout_cache.db").path
    // Platform-native SQLite storage provider; the core only sees the AetherStorageProvider API.
    guard let storageProvider = StorageProvider(databasePath: dbPath) else {
      logger.error("Layout cache disabled: could not open \(dbPath, privacy: .private)")
      return
    }
    do {
      try cache.initialize(
        storageProvider: storageProvider,
        maxGlobalBytes: 52_428_800,
        maxNamespaceBytes: nil,
        writeMode: nil
      )
    } catch {
      logger.error(
        "Layout cache initialisation failed: \(error.localizedDescription, privacy: .public)")
    }
  }

  /// Activates the styles and tokens shipped in the app bundle (`aether_seed.pb`, staged by the
  /// scaffolder) plus any newer server copies persisted over them, so the first request reports
  /// their hashes. Runs off the main thread, after `initializeLayoutCache`.
  private nonisolated static func loadNativeSeed(_ cache: LayoutCache) {
    let seedURL =
      Bundle.main.url(forResource: "aether_seed", withExtension: "pb")
      ?? Bundle.main.url(forResource: "seed", withExtension: "pb", subdirectory: "aether")
    let seed = seedURL.flatMap { try? Data(contentsOf: $0) } ?? Data()
    if !cache.loadNativeSeed(seedBytes: seed) {
      RuntimeEnv.shared.logger.error("Bundled aether_seed.pb is not a NativeAssetSeed")
    }
    LfhCache.shared.syncNativeAssets()
  }

  // MARK: - Layout loading

  /// Installs the app's bundle into the layout cache and renders the default route from it under
  /// the trust the bundler stamped on it from `sandbox.trusted_routes`. A loose layout (no bundle
  /// record) renders untrusted. Falls back to the server when the app ships nothing for the route,
  /// and in dev mode also asks the server right away. Enables an offline cold start.
  private func loadOfflineBundle() async {
    let cache = layoutCache
    let route = config.defaultRoute
    // Plain values cross back to the main actor, not the generated record.
    let shipped = await Task.detached(priority: .userInitiated) {
      () -> (
        installed: InstalledRoute?, loose: (name: String, data: Data)?, policyBundle: Data?
      ) in
      let bundles: [(String, String?)] = [
        ("bundle.ios.latest", "_aether/bundles"),
        ("bundle.macos.latest", "_aether/bundles"),
        ("latest_ios", "_aether/bundles"),
        ("latest_macos", "_aether/bundles"),
        ("latest", "_aether/bundles"),
        ("latest", nil),
        ("main", nil),
      ]
      // This app's policy for foreign origins comes from the bundle it ships, and only there:
      // the first one that installs.
      var policyBundle: Data? = nil
      for (name, subdirectory) in bundles {
        guard
          let url = Bundle.main.url(
            forResource: name, withExtension: "pb", subdirectory: subdirectory),
          let data = try? Data(contentsOf: url)
        else { continue }
        guard
          (try? aetheruxClientIngestDeltaBundle(deltaProtoBytes: data, layoutCache: cache))
            != nil
        else { continue }
        if policyBundle == nil {
          policyBundle = data
        }
        if let installed = aetheruxClientResolveRoute(path: route, layoutCache: cache) {
          return (InstalledRoute(installed), nil, policyBundle)
        }
      }
      for name in ["index", "main", "latest_eager", "latest"] {
        if let url = Bundle.main.url(forResource: name, withExtension: "pb"),
          let data = try? Data(contentsOf: url)
        {
          return (nil, (name: name, data: data), policyBundle)
        }
      }
      return (nil, nil, policyBundle)
    }.value
    if let policyBundle = shipped.policyBundle {
      appPolicy = aetheruxClientAppPolicy(bundleBytes: policyBundle)
      // Where this app's server mounts its routes comes from the same shipped bundle.
      hostBasePath = aetheruxClientBasePath(bundleBytes: policyBundle)
      if session == nil { RuntimeEnv.shared.basePath = hostBasePath }
      Auth.shared.policy = aetheruxClientAuthPolicy(bundleBytes: policyBundle)
      Auth.shared.bindStateStore(stateStore, layoutCache: layoutCache)
      // Server actions the app queues while offline (`offline.queue`, STATE_SEMANTICS.md §6a).
      OfflineQueue.shared.configure(
        policy: OfflinePolicy.fromBundle(bundleBytes: policyBundle),
        stateStore: stateStore,
        currentRoute: { [weak self] in self?.viewportTrust.currentRoute })
      let notificationsPolicy = NotificationsPolicy.fromBundle(bundleBytes: policyBundle)
      Notifications.shared.configure(
        policy: notificationsPolicy,
        stateStore: stateStore,
        layoutCache: layoutCache,
        viewportState: viewportState,
        navigationListener: navigationDelegate,
        appVersion: config.clientVersion
      )
    } else {
      Notifications.shared.configure(
        policy: .closed,
        stateStore: stateStore,
        layoutCache: layoutCache,
        viewportState: viewportState,
        navigationListener: navigationDelegate,
        appVersion: config.clientVersion
      )
    }
    registerDevHostFunctions()
    policyKnown = true
    if let link = pendingLink {
      pendingLink = nil
      openLink(link)
    }
    let coldStartRoute = Notifications.shared.consumeInitialRoute(stateStore: stateStore)
    let initialRoute = coldStartRoute ?? route
    let hasLocaleOverride =
      !(savedAppLocale()?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
    let localizedInstalled = hasLocaleOverride ? installedLocalePrefixedRoute(initialRoute) : nil
    let initialInstalled =
      localizedInstalled ?? installedRoute(initialRoute) ?? shipped.installed
    // Dev mode with an installed copy to fall back on: the server's copy first, so the first
    // screen is laid out once rather than shown from the bundle and then swapped for the server's
    // (which reflowed it). The installed copy shows when the server cannot answer.
    if config.isDevRouteMode, initialInstalled != nil {
      fetchLayout(route: initialRoute, installedFallback: true)
      return
    }
    do {
      if let installed = initialInstalled {
        try apply(layoutBytes: installed.layoutBytes, trust: installed.trust(route: initialRoute))
        logger.info(
          "Installed route \(installed.routeKey, privacy: .public), trusted: \(installed.isTrusted)"
        )
        if config.isDevRouteMode || (hasLocaleOverride && localizedInstalled == nil) {
          fetchLayout(route: initialRoute)
        }
        return
      }
      if coldStartRoute == nil, let loose = shipped.loose {
        try apply(layoutBytes: loose.data, trust: .untrusted(route: initialRoute, allowedRpc: []))
        logger.info("Loaded loose \(loose.name, privacy: .public).pb (untrusted)")
        if config.isDevRouteMode { fetchLayout(route: initialRoute) }
        return
      }
    } catch {
      logger.error(
        "Failed applying the shipped layout: \(error.localizedDescription, privacy: .public)")
    }
    fetchLayout(route: initialRoute)
  }

  /// `route` resolved against the SDK's base URL under its base path, asking for the active
  /// platform's flavour of the layout.
  static func layoutURL(for route: String) -> URL? {
    guard let resolved = RuntimeEnv.shared.resolveRoute(route),
      var components = URLComponents(url: resolved, resolvingAgainstBaseURL: false)
    else {
      return nil
    }
    var items = components.queryItems ?? []
    if !items.contains(where: { $0.name == "platform" }) {
      items.append(URLQueryItem(name: "platform", value: PlatformShim.currentName))
    }
    components.queryItems = items
    return components.url
  }

  /// The request for a serialized `LayoutResponse` at `url`.
  static func layoutRequest(url: URL, clientVersion: String) -> URLRequest {
    var request = URLRequest(url: url)
    request.setValue(
      "application/x-protobuf, application/octet-stream", forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    request.setValue("native", forHTTPHeaderField: "X-Aether-Client")
    // Styles/tokens hashes and platform, so the server sends those assets only when stale.
    for (name, value) in aetherNativeAssetHeaders() {
      request.setValue(value, forHTTPHeaderField: name)
    }
    request.setValue(clientVersion, forHTTPHeaderField: "X-Aether-Client-Version")
    request.timeoutInterval = 15
    return request
  }

  /// Static `.pb` candidate URLs for a route URL when a static CDN does not route extensionless
  /// paths to `.pb` files.
  static func staticPbFallbackURLs(for url: URL) -> [URL] {
    guard var components = URLComponents(url: url, resolvingAgainstBaseURL: false) else {
      return []
    }
    let path = components.path
    if path.hasSuffix(".pb") {
      return []
    }
    let trimmed = path.replacingOccurrences(of: "/+$", with: "", options: .regularExpression)
    if trimmed.isEmpty {
      components.path = "/index.pb"
      return components.url.map { [$0] } ?? []
    }
    var candidates: [URL] = []
    components.path = "\(trimmed).pb"
    if let fileCandidate = components.url {
      candidates.append(fileCandidate)
    }
    components.path = "\(trimmed)/index.pb"
    if let indexCandidate = components.url {
      candidates.append(indexCandidate)
    }
    return candidates
  }

  /// True when an HTTP response is a static HTML document rather than a protobuf layout response.
  static func isStaticHtmlResponse(http: HTTPURLResponse, data: Data) -> Bool {
    if http.value(forHTTPHeaderField: "X-Aether-Trust") != nil {
      return false
    }
    if let contentType = http.value(forHTTPHeaderField: "Content-Type")?.lowercased(),
      contentType.contains("text/html")
    {
      return true
    }
    let prefixLen = min(data.count, 32)
    guard prefixLen > 0,
      let prefix = String(data: data.prefix(prefixLen), encoding: .utf8)?
        .trimmingCharacters(in: .whitespacesAndNewlines)
        .lowercased()
    else {
      return false
    }
    return prefix.hasPrefix("<!doctype html") || prefix.hasPrefix("<html")
  }

  /// True when an extensionless route response should fall back to static `.pb` candidate URLs.
  static func shouldTryStaticPbFallback(http: HTTPURLResponse, data: Data) -> Bool {
    if http.statusCode == 404 && http.value(forHTTPHeaderField: "X-Aether-Trust") == nil {
      return true
    }
    return (200..<300).contains(http.statusCode) && isStaticHtmlResponse(http: http, data: data)
  }

  /// Resolves route trust from `X-Aether-Trust` when present, falling back to the protobuf
  /// `LayoutResponse.is_trusted` field when served from a static CDN that omits custom headers.
  static func isRouteTrusted(http: HTTPURLResponse, layoutBytes: Data) -> Bool {
    if let header = http.value(forHTTPHeaderField: "X-Aether-Trust")?
      .trimmingCharacters(in: .whitespacesAndNewlines),
      !header.isEmpty
    {
      return header == "1"
    }
    return LayoutResponseHeader(layoutBytes: layoutBytes)?.isTrusted ?? false
  }

  /// Shows the installed copy of `route` (localized for the in-app locale when the bundle ships
  /// one) in place of a server answer that did not come; false when the app ships none.
  private func applyInstalledFallback(route: String, transition: String?, reason: String) -> Bool {
    guard let local = installedRoute(route),
      (try? apply(
        layoutBytes: local.layoutBytes, trust: local.trust(route: route), transition: transition))
        != nil
    else {
      return false
    }
    logger.info("\(reason, privacy: .public); showing the installed \(route, privacy: .public)")
    return true
  }

  private func performFetch(
    route: String, transition: String? = nil, installedFallback: Bool = false
  ) async {
    let alreadyShowingRoute = viewportTrust.currentRoute == route && hasRoot
    if !alreadyShowingRoute {
      isLoading = true
    }
    errorMessage = nil
    defer {
      if isLoading {
        isLoading = false
      }
    }

    guard let url = Self.layoutURL(for: route) else {
      if installedFallback,
        applyInstalledFallback(
          route: route, transition: transition, reason: "Route has no server URL")
      {
        return
      }
      if !hasRoot {
        errorMessage = "Cannot resolve route \(route) against \(RuntimeEnv.shared.baseURL)"
      }
      return
    }

    let request = Self.layoutRequest(url: url, clientVersion: config.clientVersion)

    do {
      // A streamed layout's shell; the rest follows once the SDK applies it (STATE_SEMANTICS.md
      // §27 rule 6).
      var (data, response) = try await LayoutStream.load(request, session: urlSession)
      guard !Task.isCancelled else { return }
      guard var http = response as? HTTPURLResponse else {
        throw URLError(.badServerResponse)
      }
      if Self.shouldTryStaticPbFallback(http: http, data: data) {
        for fallbackURL in Self.staticPbFallbackURLs(for: url) {
          let fallbackRequest = Self.layoutRequest(
            url: fallbackURL, clientVersion: config.clientVersion)
          let (fallbackData, fallbackResponse) = try await urlSession.data(for: fallbackRequest)
          guard !Task.isCancelled else { return }
          if let fallbackHttp = fallbackResponse as? HTTPURLResponse,
            (200..<300).contains(fallbackHttp.statusCode),
            !fallbackData.isEmpty,
            !Self.isStaticHtmlResponse(http: fallbackHttp, data: fallbackData)
          {
            data = fallbackData
            http = fallbackHttp
            break
          }
        }
      }
      guard (200..<300).contains(http.statusCode) else {
        if installedFallback,
          applyInstalledFallback(
            route: route, transition: transition,
            reason: "Server responded with HTTP \(http.statusCode)")
        {
          return
        }
        if !hasRoot {
          errorMessage = "Server responded with HTTP \(http.statusCode) for \(route)"
        }
        return
      }
      guard !data.isEmpty else {
        if installedFallback,
          applyInstalledFallback(
            route: route, transition: transition, reason: "Server sent an empty response")
        {
          return
        }
        if !hasRoot {
          errorMessage = "Empty response received for \(route)"
        }
        return
      }
      // Keeps the layout under its LFH, or splices a held one into a response that carries only
      // the route's state.
      guard
        let data = aetheruxClientCompleteLayoutResponse(
          responseBytes: data, layoutCache: layoutCache)
      else {
        logger.warning("Layout response for a layout this client does not hold")
        if installedFallback,
          applyInstalledFallback(
            route: route, transition: transition, reason: "Server response was incomplete")
        {
          return
        }
        if !hasRoot {
          errorMessage = "Incomplete response received for \(route)"
        }
        return
      }
      await NativeAssetFetcher.fetchMissing(for: data)
      guard !Task.isCancelled else { return }
      // Trusted only when the app's own server answered (after any redirect) and said so.
      let fromAppServer =
        appServerOrigin != nil && http.url.flatMap(aetherOrigin(of:)) == appServerOrigin
      let trusted = fromAppServer && Self.isRouteTrusted(http: http, layoutBytes: data)
      let allowedRpc = fromAppServer ? installedRoute(route)?.allowedRpc ?? [] : []
      let fetchedTrust = RouteTrust(isTrusted: trusted, allowedRpc: allowedRpc, currentRoute: route)
      if viewportTrust.currentRoute == route && hasRoot && lastAppliedLayoutBytes == data
        && viewportTrust == fetchedTrust
      {
        return
      }
      try apply(layoutBytes: data, trust: fetchedTrust, transition: transition)
      logger.info("Loaded layout for \(route, privacy: .public) from server (trusted: \(trusted))")
    } catch is CancellationError {
      return
    } catch let error as URLError where error.code == .cancelled {
      return
    } catch let error as URLError {
      if viewportTrust.currentRoute == route && hasRoot {
        return
      }
      // Offline: show the installed (bundled) copy of the route, localized for the in-app locale
      // when the bundle ships one, rather than an error page.
      if applyInstalledFallback(
        route: route, transition: transition, reason: "Server unreachable")
      {
        return
      }
      if !hasRoot {
        errorMessage =
          "Connection failed.\n\nMake sure the development server is running.\nRun: ./bin/aether dev\n\n(\(error.localizedDescription))"
      }
    } catch {
      if !hasRoot {
        errorMessage = "Layout apply error: \(error.localizedDescription)"
      }
    }
  }

  /// Parses a serialised `LayoutResponse` into a fresh viewport and publishes it under `trust`. The
  /// route's state replaces what the store held (`resetRouteState`).
  private func apply(layoutBytes: Data, trust: RouteTrust, transition: String? = nil) throws {
    let effectiveTransition =
      transition ?? ScreenTransitionRegistry.shared.activeTransitionToken(for: stateStore)
    ScreenTransitionRegistry.shared.setActiveTransition(effectiveTransition, for: stateStore)
    let newViewportState = UiViewportState()
    newViewportState.setLayoutCache(cache: layoutCache)
    if hasRoot {
      LifecycleScopes.leave(
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationDelegate,
        layoutCache: layoutCache,
        namespace: "default_static",
        trust: viewportTrust,
        scheduler: ActionScheduler()
      )
    }
    _ = stateStore.resetRouteState()
    RouteTrustRegistry.shared.register(trust, for: stateStore)
    try applySerializedLayout(
      bytes: layoutBytes, viewportState: newViewportState, stateStore: stateStore)
    registerViewportGeneration(vp: newViewportState.getRawPointerOrZero())
    LfhCache.shared.syncNativeAssets()
    let script = newViewportState.getScriptModule()
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
    if !script.isEmpty {
      try? engine.loadJsBundle(bundleJs: script)
    }
    engine.runStateDerivation(viewportState: newViewportState)
    _ = LifecycleScopes.settle(
      viewportState: newViewportState,
      stateStore: stateStore,
      navigationListener: navigationDelegate,
      layoutCache: layoutCache,
      namespace: "default_static",
      trust: trust,
      scheduler: ActionScheduler()
    )
    let initialChanges = stateStore.pollStateChanges()
    if !initialChanges.isEmpty {
      _ = try? newViewportState.applyChangedKeysHandles(keys: initialChanges.map { $0.key })
    }
    lastAppliedLayoutBytes = layoutBytes
    scriptModule = script.isEmpty ? nil : script
    let nextHasRoot = newViewportState.getRootNodeId() != nil
    let shouldAnimate =
      hasRoot && viewportTrust.currentRoute != trust.currentRoute
      && effectiveTransition != nil && effectiveTransition != "none"
    if shouldAnimate {
      withAnimation(ScreenTransitionRegistry.animation(for: effectiveTransition)) {
        viewportTrust = trust
        viewportState = newViewportState
        hasRoot = nextHasRoot
      }
    } else {
      viewportTrust = trust
      viewportState = newViewportState
      hasRoot = nextHasRoot
    }
    Notifications.shared.updateViewportState(newViewportState)
  }

  // MARK: - Dev-server live stream

  /// Subscribes to the dev server's Server-Sent Events channel through the SDK's `SseClient` and
  /// refetches the current layout whenever the server reports a change. Only runs in dev mode;
  /// `SseClient` owns reconnection with exponential backoff and only opens `http://` streams when
  /// `RuntimeEnv.shared.isDevMode` is set. Any previous client is closed first, so calling
  /// this after re-pointing `RuntimeEnv.shared.baseURL` moves the stream to the new server.
  private func startLiveStream() {
    stopLiveStream()
    guard RuntimeEnv.shared.isDevMode else { return }

    let client = SseClient(
      baseUrl: RuntimeEnv.shared.baseURL, stateStore: observableStateStore,
      sessionConfiguration: urlSessionConfiguration ?? .default)
    client.clientVersion = config.clientVersion
    client.onReloadRequested = { [weak self] in
      ImageCache.clearFailedLoads()
      Task { @MainActor [weak self] in self?.fetchLayout() }
    }
    var hasConnectedBefore = false
    let logger = self.logger
    client.onEvent = { [weak self, weak client] name, json in
      switch name {
      case "connected":
        // Refresh on reconnect, or when connecting for the first time after an initial offline
        // failure (e.g. an SSH tunnel started after app launch).
        if hasConnectedBefore || (client?.didRecoverFromError == true) {
          ImageCache.clearFailedLoads()
          Task { @MainActor [weak self] in self?.fetchLayout() }
        }
        hasConnectedBefore = true
      case "compiler_error":
        let message =
          (json["message"] as? String) ?? (json["error"] as? String) ?? String(describing: json)
        logger.error("Dev server compiler error: \(message, privacy: .public)")
      default:
        break
      }
    }
    sseClient = client
    client.connect()
  }

  private func stopLiveStream() {
    sseClient?.close()
    sseClient = nil
  }
}

public struct ContentView: View {
  @StateObject private var model = HostModel()
  @State private var showDevMenu = false

  public init() {}

  /// The canvas brings its own `NavigationStack`, so this view deliberately adds no navigation
  /// container of its own. Reload and "return to launcher" live in the developer menu (shake).
  public var body: some View {
    ZStack {
      hostContent
      // Over the host's canvas, which stays in the hierarchy so its state survives.
      if let session = model.session {
        OriginSessionView(session: session, model: model)
      }
    }
    .onAppear {
      model.start()
    }
    #if os(iOS)
      // Shake opens the developer menu. Lives in a background so it neither takes layout space
      // nor intercepts touches.
      .background(ShakeDetector { showDevMenu = true })
    #elseif os(macOS)
      .background(
        Button("") { showDevMenu.toggle() }
          .keyboardShortcut("d", modifiers: [.command, .shift])
          .opacity(0)
          .accessibilityHidden(true)
      )
    #endif
    .sheet(isPresented: $showDevMenu) {
      DevMenuSheet(
        serverHost: model.session?.displayName ?? model.config.displayHost,
        onReload: {
          showDevMenu = false
          model.reload()
        },
        onReturnHome: {
          showDevMenu = false
          model.returnHome()
        },
        onDismiss: {
          showDevMenu = false
        }
      )
    }
    .alert(
      "Open \(model.pendingOpen.map { originDisplayName($0.origin) } ?? "")?",
      // Dismissed only through its buttons, each of which answers.
      isPresented: Binding(get: { model.pendingOpen != nil }, set: { _ in })
    ) {
      Button("Open trusted") { model.answerOpen(trusted: true) }
      Button("Open untrusted") { model.answerOpen(trusted: false) }
      Button("Cancel", role: .cancel) { model.answerOpen(trusted: nil) }
    } message: {
      Text(
        "Trusted: the app gets its own storage, calls its own server, and may ask to use the "
          + "camera, as it would in its own build. Untrusted: it runs sandboxed. Either way it "
          + "cannot see this app's data or other apps you open.")
    }
    .onOpenURL { url in
      handleDeepLink(url)
    }
  }

  /// The host's own routes.
  @ViewBuilder
  private var hostContent: some View {
    VStack {
      if model.isLoading && !model.hasRoot {
        ProgressView("Loading Aether App...")
      } else if let error = model.errorMessage, !model.hasRoot {
        VStack(spacing: 12) {
          Image(systemName: "exclamationmark.triangle")
            .font(.largeTitle)
            .foregroundColor(.red)
          Text(error)
            .multilineTextAlignment(.center)
            .font(.subheadline)
          Button("Retry") { model.fetchLayout() }
            .buttonStyle(.borderedProminent)
        }
        .padding()
      } else if model.hasRoot {
        // Render the dynamic SwiftUI Canvas layout under the trust of whatever produced it:
        // host-owned for bundled and server layouts, untrusted for deep-link previews.
        UiViewportCanvas(
          viewportState: model.viewportState,
          stateStore: model.stateStore,
          trust: model.viewportTrust,
          navigationListener: model.navigationDelegate,
          layoutCache: model.layoutCache,
          onRefreshRequired: { path in model.navigate(to: path) },
          scriptModule: model.scriptModule
        )
      } else {
        Text("No layout loaded.")
          .foregroundColor(.gray)
      }
    }
  }

  /// Handles AetherUX open links (`https://aetherux.dev/open#...` as a Universal Link, which
  /// SwiftUI delivers here, and `aetherux://open?...`) and the dev tooling's
  /// `aether://preview?payload=<base64 LayoutResponse>` links.
  private func handleDeepLink(_ url: URL) {
    if isOpenLink(url.absoluteString) {
      model.openLink(url.absoluteString)
      return
    }
    guard url.scheme == "aether", url.host == "preview" else { return }
    guard let components = URLComponents(url: url, resolvingAgainstBaseURL: true),
      let base64Payload = components.queryItems?.first(where: { $0.name == "payload" })?.value,
      let data = Data(base64Encoded: base64Payload)
    else {
      RuntimeEnv.shared.logger.error("Ignoring malformed aether://preview deep link")
      return
    }
    model.applyDeepLinkPayload(data)
  }
}

/// An app from another origin, shown in a session of its own over the host: a bar naming the
/// origin and how far it is trusted, with a way back to the host, above the app's canvas.
struct OriginSessionView: View {
  @ObservedObject var session: OriginSession
  @ObservedObject var model: HostModel

  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Text("\(session.displayName) · \(session.trusted ? "trusted dev app" : "untrusted")")
          .font(.caption)
          .foregroundColor(.white)
          .lineLimit(1)
        Spacer()
        Button("Close") { model.closeSession() }
          .font(.caption.weight(.semibold))
          .foregroundColor(.white)
      }
      .padding(.horizontal, 12)
      .padding(.vertical, 8)
      .background(Color(red: 0x1E / 255, green: 0x29 / 255, blue: 0x3B / 255))

      if session.hasRoot {
        // No layout cache: none of the host's installed routes is reachable from here. Its own
        // router: the session's navigations stay out of the host's history.
        UiViewportCanvas(
          viewportState: session.viewportState,
          stateStore: session.stateStore,
          trust: session.viewportTrust,
          navigationListener: session.navigationDelegate,
          layoutCache: nil,
          onRefreshRequired: { _ in session.reload() },
          scriptModule: session.scriptModule,
          router: session.router
        )
      } else if let error = session.errorMessage {
        VStack(spacing: 12) {
          Image(systemName: "exclamationmark.triangle")
            .font(.largeTitle)
            .foregroundColor(.red)
          Text(error)
            .multilineTextAlignment(.center)
            .font(.subheadline)
        }
        .padding()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
      } else {
        ProgressView("Loading \(session.displayName)...")
          .frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
    .background(Color.aetherSystemBackground.ignoresSafeArea())
    .alert(
      consentTitle,
      // Dismissed only through its buttons, each of which answers.
      isPresented: Binding(get: { !model.pendingConsents.isEmpty }, set: { _ in })
    ) {
      Button("Allow") { model.answerConsent(allowed: true) }
      Button("Don't allow", role: .cancel) { model.answerConsent(allowed: false) }
    }
  }

  private var consentTitle: String {
    guard let request = model.pendingConsents.first else { return "" }
    return "Allow \(originDisplayName(request.origin)) to \(capabilityLabel(request.capability))?"
  }
}

struct DevMenuSheet: View {
  let serverHost: String
  let onReload: () -> Void
  let onReturnHome: () -> Void
  let onDismiss: () -> Void

  var body: some View {
    VStack(spacing: 20) {
      VStack(spacing: 6) {
        Image(systemName: "bolt.fill")
          .font(.system(size: 36))
        Text("Aether Developer Menu")
          .font(.headline)
          .fontWeight(.bold)
        Text("Server: \(serverHost)")
          .font(.caption)
          .foregroundColor(.secondary)
      }
      .padding(.top, 24)

      VStack(spacing: 12) {
        Button(action: onReload) {
          Label("Reload Layout", systemImage: "arrow.clockwise")
            .fontWeight(.semibold)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 8)
        }
        .buttonStyle(.borderedProminent)

        Button(action: onReturnHome) {
          Label("Return to Launcher", systemImage: "house")
            .fontWeight(.semibold)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 8)
        }
        .buttonStyle(.bordered)

        Button("Dismiss", action: onDismiss)
          .font(.subheadline)
          .foregroundColor(.secondary)
          .padding(.top, 4)
      }
      .padding(.horizontal, 24)

      Spacer()
    }
  }
}
