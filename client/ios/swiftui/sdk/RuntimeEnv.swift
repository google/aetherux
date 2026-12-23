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
import aether_client_core_shared
import os

/// Process-wide configuration for the Aether UX SDK.
///
/// Hosts configure this once at startup (before the first `AetherHost` is created), e.g.
///
/// ```swift
/// RuntimeEnv.shared.baseURL = URL(string: "https://aether.example.com")!
/// RuntimeEnv.shared.isDevMode = false
/// ```
///
/// All properties are safe to read and write from any thread. In release builds the defaults
/// fail closed: `baseURL` points at an unreachable placeholder and `isDevMode` is `false`, so
/// nothing is sent to a developer endpoint unless the host opts in explicitly.
public final class RuntimeEnv: @unchecked Sendable {
  public static let shared = RuntimeEnv()

  /// Notification posted by `ObservableStateStore` when a patch has been applied. The `object`
  /// of the notification is the store instance that applied the patch.
  public static let stateStorePatchTrigger = Notification.Name("AetherUXStateStorePatchTrigger")

  /// Logger used by the SDK. Payloads that may contain user data are logged as `.private`.
  public let logger = Logger(subsystem: "com.google.aetherux", category: "sdk")

  private let lock = NSLock()
  private var _baseURL: URL
  private var _isDevMode: Bool

  private init() {
    #if DEBUG
      _baseURL = URL(string: "http://localhost:8080")!
      _isDevMode = true
    #else
      // Placeholder that fails closed; hosts must override this at startup.
      _baseURL = URL(string: "https://localhost")!
      _isDevMode = false
    #endif
  }

  /// Base URL used to resolve relative resource paths (SSE endpoints, dev logs, bundles).
  public var baseURL: URL {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _baseURL
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _baseURL = newValue
    }
  }

  /// When `true`, plain `http://` connections and developer diagnostics (crash forwarding to the
  /// dev server, verbose logging) are permitted. Defaults to `true` in DEBUG builds only.
  public var isDevMode: Bool {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _isDevMode
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _isDevMode = newValue
    }
  }

  private var _grpcTransport: (any GrpcTransport)?
  private var _capabilityConsent: CapabilityConsentHandler?
  private var _sessionURLSession: URLSession?
  private var _appPolicy = ClientAppPolicy(devHost: false, externalAllow: [], perOriginTrust: false)
  private var _basePath = ""

  /// The path the app's server mounts its routes under (`base_path` in `aether_app_config.json`),
  /// or `""` at the root. Hosts set it from the bundle they ship, with
  /// `aetheruxClientBasePath(bundleBytes:)`, as they do `appPolicy`, and clear it while a session
  /// for another origin is open (that app's server mounts its routes where it does).
  /// `resolveRoute(_:)` puts the app's own route and lazy view requests under it.
  public var basePath: String {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _basePath
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _basePath = newValue
    }
  }

  /// The network identity of the app a developer host has open in a session of its own, or `nil`
  /// (the default) when none is open.
  ///
  /// The host sets it, with `baseURL`, when it opens a session and clears it when the session
  /// closes. It should be an ephemeral session (`URLSessionConfiguration.ephemeral`): its own
  /// in-memory cookies and credentials, no shared cache. While it is set, the SDK's requests that
  /// would otherwise use `URLSession.shared` (trusted server actions of the session's routes, lazy
  /// views, native asset fetches, downloads) use it instead, web views use a non-persistent data
  /// store, and the host's `grpcTransport` is never used for the session's routes. So the app
  /// never carries the host's cookies or credentials, even to the host's own backend, and leaves
  /// none of its own behind.
  public var sessionURLSession: URLSession? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _sessionURLSession
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _sessionURLSession = newValue
    }
  }

  /// `sessionURLSession` while a developer host has a session open, else `URLSession.shared`: the
  /// session SDK requests without a route of their own go through.
  public var defaultURLSession: URLSession { sessionURLSession ?? .shared }

  /// This app's policy for URLs from origins it does not own (`app_kind` and
  /// `sandbox.external_routes`). Hosts set it from the bundle they ship, with
  /// `aetheruxClientAppPolicy(bundleBytes:)`, and only from there: a policy read from a server
  /// response could be widened by that server. The default is closed: every foreign origin opens
  /// in the system browser. See `foreignOriginRoute(for:trust:policy:appOrigin:)`.
  public var appPolicy: ClientAppPolicy {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _appPolicy
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _appPolicy = newValue
    }
  }

  /// Asks the user whether an app from another origin may use a sensitive capability.
  ///
  /// `origin` is the app's `scheme://host:port` (`RouteTrust.sessionOrigin`), `capability` one of
  /// `Capability`'s names. Called on the main actor; the host shows its prompt (and may
  /// remember the answer per origin and capability) and calls `onResult` once, on the main actor.
  public typealias CapabilityConsentHandler =
    @MainActor @Sendable (
      _ origin: String,
      _ capability: String,
      _ onResult: @escaping @MainActor @Sendable (Bool) -> Void
    ) -> Void

  /// Consulted before an app a developer host opened in a session of its own
  /// (`RouteTrust.sessionOrigin`) uses the camera, reads the clipboard or asks for the location.
  /// `nil` (the default) refuses those capabilities to every such app; the host's own routes never
  /// consult it.
  public var capabilityConsent: CapabilityConsentHandler? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _capabilityConsent
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _capabilityConsent = newValue
    }
  }

  /// The host's gRPC channel for server actions whose endpoint is configured as
  /// `"mobile": "grpc"` in `aether_app_config.json`, or `nil` (the default) to use the built-in
  /// transport: a gRPC-Web (`application/grpc-web+proto`) POST over `URLSession`, which needs a
  /// gRPC-Web capable front (Envoy, ConnectRPC, GFE, ...) in front of the service. `URLSession`
  /// cannot read HTTP/2 trailers, so native gRPC (grpc-swift, an authenticated channel, ...) goes
  /// through a registered transport, which then owns TLS, auth, retries and discovery.
  public var grpcTransport: (any GrpcTransport)? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _grpcTransport
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _grpcTransport = newValue
    }
  }

  /// Resolves `pathOrUrl` against `baseURL`.
  ///
  /// - Absolute `http://` / `https://` URLs are returned unchanged.
  /// - Relative paths (with or without a leading `/`) are appended to `baseURL`. A query string is
  ///   carried over with its valid percent-escapes intact and everything else escaped, so a
  ///   malformed query (`?q=100%`) yields a valid URL instead of failing.
  /// - Any other scheme (`file:`, `javascript:`, `data:`, ...) and anything whose scheme position
  ///   is not a valid scheme (`java\tscript:`) yields `nil`.
  public func resolve(_ pathOrUrl: String) -> URL? {
    Self.resolve(pathOrUrl, against: baseURL)
  }

  /// `resolve(_:)` against `baseURL` rather than the current one.
  static func resolve(_ pathOrUrl: String, against baseURL: URL) -> URL? {
    let trimmed = pathOrUrl.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { return nil }
    let lower = trimmed.lowercased()
    if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
      return URL(string: trimmed)
    }
    guard case .relative = RouteTrust.classifyScheme(of: trimmed) else { return nil }
    var path = trimmed
    while path.hasPrefix("/") { path.removeFirst() }
    if path.isEmpty { return baseURL }
    guard let qIndex = path.firstIndex(of: "?") else {
      return baseURL.appendingPathComponent(path)
    }
    let pathPart = String(path[path.startIndex..<qIndex])
    let query = String(path[path.index(after: qIndex)...])
    let pathURL = pathPart.isEmpty ? baseURL : baseURL.appendingPathComponent(pathPart)
    // Composed as text and parsed with `URL(string:)`, which returns `nil` rather than raising the
    // way `URLComponents.percentEncodedQuery` does for input it does not accept.
    return URL(string: pathURL.absoluteString + "?" + RuntimeEnv.percentEncodedQuery(query))
  }

  /// Resolves the app route or lazy view layout `route` like `resolve(_:)`, as the URL of its
  /// native page: `<basePath>/<route>.pb` (`aetheruxClientRouteUrl`, the shared
  /// `aether_common::route_url` rules: `/` is `index.pb`, absolute URLs and `#anchor`s are left as
  /// they are, and a target already under `basePath` is not prefixed again). A static host serves
  /// that file as it is; `aether_server` strips the extension and renders the route. Static assets
  /// and resources are not mounted under it; use `resolve(_:)`.
  public func resolveRoute(_ route: String) -> URL? {
    resolve(aetheruxClientRouteUrl(route: route, basePath: basePath))
  }

  /// Adopts the `base_path` a fetched layout (`layoutBytes`, a serialized `LayoutResponse`)
  /// carries, when it carries one: a page fetched from a static host names where the app's other
  /// routes and assets are. A layout without one leaves `basePath` as it is (the shipped bundle's).
  public func adoptBasePath(fromLayout layoutBytes: Data) {
    let layoutBasePath = aetheruxClientLayoutBasePath(layoutBytes: layoutBytes)
    if !layoutBasePath.isEmpty {
      basePath = layoutBasePath
    }
  }

  /// Bytes that may appear unescaped in a URL query (RFC 3986 `query`): unreserved, sub-delims,
  /// `:`, `@`, `/` and `?`.
  private static let queryAllowedBytes: Set<UInt8> = Set(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~!$&'()*+,;=:@/?".utf8)

  /// Percent-encodes `query` byte-wise, keeping well-formed `%XX` escapes as they are so an
  /// already-encoded query round-trips, and escaping everything else (including a `%` that does
  /// not start an escape, spaces and non-ASCII).
  static func percentEncodedQuery(_ query: String) -> String {
    let input = Array(query.utf8)
    var output = ""
    output.reserveCapacity(input.count)
    var index = 0
    while index < input.count {
      let byte = input[index]
      if byte == UInt8(ascii: "%"), index + 2 < input.count,
        NormalizedRoute.hexValue(input[index + 1]) != nil,
        NormalizedRoute.hexValue(input[index + 2]) != nil
      {
        output.append(Character(UnicodeScalar(byte)))
        output.append(Character(UnicodeScalar(input[index + 1])))
        output.append(Character(UnicodeScalar(input[index + 2])))
        index += 3
        continue
      }
      if queryAllowedBytes.contains(byte) {
        output.append(Character(UnicodeScalar(byte)))
      } else {
        output.append(String(format: "%%%02X", byte))
      }
      index += 1
    }
    return output
  }
}
