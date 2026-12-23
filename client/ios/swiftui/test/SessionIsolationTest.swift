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

import AetherProtocol
import Foundation
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

/// What a developer host's origin session shares with the host, and what it must not: the
/// prefetched-route and resource caches answer only the server an entry came from and drop a
/// closed session's entries, and `FlatScreenView` takes the same per-session inputs as the canvas.
@MainActor
final class SessionIsolationTest: XCTestCase {
  private static let host = URL(string: "https://host.example")!
  // `.invalid` never resolves, so a refetch these tests trigger fails fast in the background.
  private static let session = URL(string: "http://session.invalid:8080")!
  private static let sessionOrigin = "http://session.invalid:8080"

  /// Runs `body` with the base URL at the host's server, restoring it afterwards. XCTest's `setUp`
  /// is not main-actor isolated, so each test wraps itself instead.
  private func withHostBase(_ body: () throws -> Void) rethrows {
    let saved = RuntimeEnv.shared.baseURL
    RuntimeEnv.shared.baseURL = Self.host
    defer { RuntimeEnv.shared.baseURL = saved }
    try body()
  }

  // MARK: - Prefetched routes

  func testPrefetchedRouteIsServedOnlyToTheServerItCameFrom() {
    withHostBase {
      let manager = PrefetchManager()
      let hostBytes = Data("host".utf8)
      let sessionBytes = Data("session".utf8)
      manager.store(route: "/", data: hostBytes)

      // The session's `/` is its own server's: the host's layout is not handed to it.
      RuntimeEnv.shared.baseURL = Self.session
      XCTAssertNil(manager.prefetched(route: "/"))
      XCTAssertFalse(manager.cachedRoutes.contains("/"))
      manager.store(route: "/", data: sessionBytes)
      XCTAssertEqual(manager.prefetched(route: "/"), sessionBytes)

      // Nor the session's to the host.
      RuntimeEnv.shared.baseURL = Self.host
      XCTAssertEqual(manager.prefetched(route: "/"), hostBytes)

      // Closing the session drops what it warmed; the host's entry stays.
      manager.evict(origin: Self.sessionOrigin)
      XCTAssertEqual(manager.prefetched(route: "/"), hostBytes)
      RuntimeEnv.shared.baseURL = Self.session
      XCTAssertNil(manager.prefetched(route: "/"))
      XCTAssertNil(manager.consume(route: "/"))
    }
  }

  func testAbsolutePrefetchKeysAreTheSameFromEitherSide() {
    withHostBase {
      let manager = PrefetchManager()
      let bytes = Data("abs".utf8)
      // The route `/page` is the page file `/page.pb`; an absolute URL names its file as is.
      manager.store(route: "https://host.example/page.pb", data: bytes)
      XCTAssertEqual(manager.prefetched(route: "/page"), bytes, "the same resolved URL")
      RuntimeEnv.shared.baseURL = Self.session
      XCTAssertNil(manager.prefetched(route: "/page"))
      XCTAssertEqual(manager.prefetched(route: "https://host.example/page.pb"), bytes)
    }
  }

  // MARK: - Resources

  private func fetch(_ resourceId: String, url: String, into store: StateStore) {
    var params = Aetherux_Protocol_FetchResourceParams()
    params.resourceID = resourceId
    params.url = url
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .fetchResource
    cmd.fetchResourceParams = params
    handleProtoCommand(cmd, stateStore: store, navigationListener: nil, trust: .hostOwned)
  }

  func testCachedResourceIsServedOnlyToTheServerItCameFrom() {
    let cache = ResourceCacheManager.shared
    cache.clear()
    defer { cache.clear() }
    withHostBase {
      cache.set(
        resourceId: "iso_users", url: "/api/users", contentType: "application/json",
        body: Data(#"["host"]"#.utf8))

      // In the session the same id and URL is another server's resource: not replayed.
      RuntimeEnv.shared.baseURL = Self.session
      let sessionStore = StateStore()
      fetch("iso_users", url: "/api/users", into: sessionStore)
      XCTAssertNil(sessionStore.getState(key: "iso_users"))
      XCTAssertEqual(sessionStore.getState(key: "resource.iso_users.status"), "loading")

      // Back on the host's server it answers again.
      RuntimeEnv.shared.baseURL = Self.host
      let hostStore = StateStore()
      fetch("iso_users", url: "/api/users", into: hostStore)
      XCTAssertEqual(hostStore.getState(key: "iso_users"), #"["host"]"#)

      // A session's entries go when it closes; the host's stay.
      cache.set(
        resourceId: "iso_feed", url: "/feed",
        resolvedURL: Self.session.appendingPathComponent("feed").absoluteString,
        contentType: "application/json", body: Data("[]".utf8))
      cache.evict(origin: Self.sessionOrigin)
      XCTAssertNil(cache.get(resourceId: "iso_feed"))
      XCTAssertNotNil(cache.get(resourceId: "iso_users"))
    }
  }

  private final class RecordedURLs: @unchecked Sendable {
    private let lock = NSLock()
    private var urls: [String] = []

    func append(_ url: String) { lock.withLock { urls.append(url) } }
    var values: [String] { lock.withLock { urls } }
  }

  /// An origin session (`trust.sessionOrigin != nil`) must never overwrite, replay, evict, or
  /// trigger refetches for entries in the host's shared `ResourceCacheManager`, even when
  /// `trust.isTrusted == true` and the `resourceId` or absolute URL matches (parity with Android).
  func testOriginSessionFetchAndInvalidatePreserveHostResourceCache() async throws {
    let cache = ResourceCacheManager.shared
    let savedBase = RuntimeEnv.shared.baseURL
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let mockSession = URLSession(configuration: config)
    let recorded = RecordedURLs()

    cache.clear()
    PrefetchManager.shared.clear()
    urlSessionForServerActions = mockSession
    MockURLProtocol.requestHandler = { request in
      // `MockURLProtocol.requestHandler` is process-wide, and earlier tests leave relative-URL
      // tasks (such as `/api/users` or `/*.pb` prefetches) that resolve lazily against
      // `RuntimeEnv.shared.baseURL`; match only this test's exact URLs.
      guard let url = request.url,
        url.absoluteString == "https://session-iso.example/api/profile"
          || url.absoluteString == "https://host-iso.example/api/profile"
          || url.absoluteString == "https://host-iso.example/api/abs"
      else {
        throw URLError(.cancelled)
      }
      recorded.append(url.absoluteString)
      let body: String =
        url.path == "/api/abs" ? #"{"owner":"session-abs"}"# : #"{"owner":"session"}"#
      let response = HTTPURLResponse(
        url: url, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Type": "application/json"])!
      return (response, Data(body.utf8))
    }
    defer {
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
      mockSession.invalidateAndCancel()
      RuntimeEnv.shared.baseURL = savedBase
      PrefetchManager.shared.clear()
      cache.clear()
    }

    let hostBody = Data(#"{"owner":"host"}"#.utf8)
    let hostAbsBody = Data(#"{"owner":"host-abs"}"#.utf8)
    cache.set(
      resourceId: "shared_profile", url: "/api/profile",
      resolvedURL: "https://host-iso.example/api/profile",
      contentType: "application/json", body: hostBody)
    cache.set(
      resourceId: "host_abs", url: "https://host-iso.example/api/abs",
      resolvedURL: "https://host-iso.example/api/abs",
      contentType: "application/json", body: hostAbsBody)

    let sessionOrigin = "https://session-iso.example"
    RuntimeEnv.shared.baseURL = URL(string: sessionOrigin)!
    let sessionTrust = RouteTrust(isTrusted: true, sessionOrigin: sessionOrigin)
    let sessionStore = StateStore()

    // 1. Origin-session `fetchResource` with a colliding `resourceId` must not overwrite host cache.
    await fetchResource(
      resourceId: "shared_profile", urlStr: "/api/profile",
      stateStore: sessionStore, trust: sessionTrust)
    XCTAssertEqual(sessionStore.getState(key: "resource.shared_profile.status"), "loaded")
    XCTAssertEqual(sessionStore.getState(key: "resource.shared_profile.data"), #"{"owner":"session"}"#)
    XCTAssertEqual(cache.get(resourceId: "shared_profile")?.body, hostBody)
    XCTAssertTrue(recorded.values.contains("https://session-iso.example/api/profile"))

    // 2. Origin-session `FETCH_RESOURCE` for the same absolute URL must neither replay nor overwrite.
    var absParams = Aetherux_Protocol_FetchResourceParams()
    absParams.resourceID = "host_abs"
    absParams.url = "https://host-iso.example/api/abs"
    var absCmd = Aetherux_Protocol_Command()
    absCmd.type = .fetchResource
    absCmd.fetchResourceParams = absParams
    handleProtoCommand(absCmd, stateStore: sessionStore, navigationListener: nil, trust: sessionTrust)
    XCTAssertNil(sessionStore.getState(key: "host_abs"))
    XCTAssertEqual(sessionStore.getState(key: "resource.host_abs.status"), "loading")
    let deadline = Date().addingTimeInterval(5.0)
    while sessionStore.getState(key: "resource.host_abs.status") != "loaded", Date() < deadline {
      try await Task.sleep(nanoseconds: 20_000_000)
    }
    XCTAssertEqual(sessionStore.getState(key: "resource.host_abs.status"), "loaded")
    XCTAssertEqual(sessionStore.getState(key: "resource.host_abs.data"), #"{"owner":"session-abs"}"#)
    XCTAssertEqual(cache.get(resourceId: "host_abs")?.body, hostAbsBody)

    // 3. Origin-session `INVALIDATE_RESOURCES` must not evict host entries or refetch their URLs.
    let countBeforeInvalidate = recorded.values.count
    var invParams = Aetherux_Protocol_InvalidateResourcesParams()
    invParams.tagPattern = "*"
    var invCmd = Aetherux_Protocol_Command()
    invCmd.type = .invalidateResources
    invCmd.payload = .invalidateResourcesParams(invParams)
    handleProtoCommand(invCmd, stateStore: sessionStore, navigationListener: nil, trust: sessionTrust)
    try await Task.sleep(nanoseconds: 100_000_000)
    XCTAssertEqual(cache.get(resourceId: "shared_profile")?.body, hostBody)
    XCTAssertEqual(cache.get(resourceId: "host_abs")?.body, hostAbsBody)
    XCTAssertEqual(recorded.values.count, countBeforeInvalidate)
  }

  // MARK: - Images

  /// `/images/logo.png` is the host's file outside a session and the session's inside one: neither
  /// is served the other's bitmap from memory or disk, and nothing of the session's is left once
  /// it closes.
  func testCachedImageIsServedOnlyToTheAppItCameFrom() async throws {
    let env = RuntimeEnv.shared
    let savedBase = env.baseURL
    let savedMemory = ImageCache.memoryCacheOverride
    let savedFolder = ImageCache.cacheFolderOverride
    let savedDownloads = ImageCache.sessionOverride
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(
      "session_images_\(UUID().uuidString)", isDirectory: true)
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let mock = URLSession(configuration: config)
    let png = try XCTUnwrap(
      Data(
        base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
      ))
    let fetched = RecordedURLs()
    MockURLProtocol.requestHandler = { request in
      guard let url = request.url, url.path == "/images/iso_logo.png" else {
        throw URLError(.cancelled)
      }
      fetched.append(url.absoluteString)
      let response = HTTPURLResponse(
        url: url, statusCode: 200, httpVersion: nil, headerFields: ["Content-Type": "image/png"])!
      return (response, png)
    }
    ImageCache.memoryCacheOverride = DeterministicImageMemoryCache()
    ImageCache.cacheFolderOverride = folder
    ImageCache.sessionOverride = mock
    env.baseURL = Self.host
    defer {
      ImageCache.cancelPrefetch()
      MockURLProtocol.requestHandler = nil
      ImageCache.memoryCacheOverride = savedMemory
      ImageCache.cacheFolderOverride = savedFolder
      ImageCache.sessionOverride = savedDownloads
      mock.invalidateAndCancel()
      env.baseURL = savedBase
      NativeAssetSessions.end()
      try? FileManager.default.removeItem(at: folder)
    }

    let url = "/images/iso_logo.png"
    func shown(scope: UInt64? = nil) -> PlatformImage? {
      CachedImage.synchronousImage(for: url, loaded: nil, loadedUrl: nil, scope: scope)
    }
    let hostImage = try XCTUnwrap(ImageCache.decodeImage(from: png))
    ImageCache.memoryCache.setObject(hostImage, forKey: ImageCache.cacheKey(for: url) as NSString)
    XCTAssertTrue(ImageCache.storeToDisk(url: ImageCache.cacheKey(for: url), data: png))
    XCTAssertTrue(shown() === hostImage)

    // A session opens: its own server's file, not the host's from memory or disk.
    let scope = NativeAssetSessions.begin()
    XCTAssertNotEqual(scope, 0)
    // Before the base URL moves, the host's file is still the host's.
    XCTAssertEqual(
      ImageCache.source(for: url, scope: 0).resolved?.absoluteString,
      "https://host.example/images/iso_logo.png")
    env.baseURL = Self.session
    let sessionKey = ImageCache.cacheKey(for: url)
    XCTAssertNil(shown())
    XCTAssertNil(ImageCache.loadFromDisk(url: sessionKey))
    XCTAssertEqual(ImageCache.prefetch(urls: [url]), 1)
    let deadline = Date().addingTimeInterval(5)
    while shown() == nil, Date() < deadline {
      try await Task.sleep(nanoseconds: 20_000_000)
    }
    let sessionImage = try XCTUnwrap(shown())
    XCTAssertFalse(sessionImage === hostImage)
    XCTAssertEqual(fetched.values, ["http://session.invalid:8080/images/iso_logo.png"])
    // Disk writes run in the background; the session's never start one.
    try await Task.sleep(nanoseconds: 100_000_000)
    XCTAssertEqual(
      Set(try FileManager.default.contentsOfDirectory(atPath: folder.path)),
      [ImageCache.hashUrl(url), "\(ImageCache.hashUrl(url)).meta"])

    // The host's views stay mounted under the session, and keep the host's files and server.
    XCTAssertTrue(shown(scope: 0) === hostImage)
    let hostSource = ImageCache.source(for: url, scope: 0)
    XCTAssertEqual(hostSource.key, url)
    XCTAssertEqual(
      hostSource.resolved?.absoluteString, "https://host.example/images/iso_logo.png")

    // It closes: the host's image is as it was, and the session's is nobody's.
    env.baseURL = Self.host
    XCTAssertTrue(NativeAssetSessions.end())
    XCTAssertTrue(shown() === hostImage)
    let next = NativeAssetSessions.begin()
    env.baseURL = Self.session
    XCTAssertNotEqual(next, scope)
    XCTAssertNil(shown(), "another app on the same port starts empty")
    env.baseURL = Self.host
    NativeAssetSessions.end()
    XCTAssertNotNil(ImageCache.loadFromDisk(url: ImageCache.cacheKey(for: url)))
  }

  // MARK: - Prefetch identity

  /// The provider a host app signs in with, counting how often it is asked for a credential.
  private final class CountingProvider: CredentialProvider, @unchecked Sendable {
    private let lock = NSLock()
    private var asked = 0
    var requests: Int { lock.withLock { asked } }

    func credential(for request: CredentialRequest) async -> Credential? {
      lock.withLock { asked += 1 }
      return .bearer("host-token")
    }
  }

  /// A prefetch carries the identity of the route that asked for it: only the host's own trusted
  /// routes send the host's credentials, and only bytes fetched as the host (or a session's own
  /// trusted route) are cached.
  func testPrefetchCarriesOnlyTheIdentityOfTheRouteThatAskedForIt() async throws {
    let env = RuntimeEnv.shared
    let auth = Auth.shared
    let saved = (
      base: env.baseURL, session: env.sessionURLSession, policy: auth.policy,
      provider: auth.provider
    )
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let mock = URLSession(configuration: config)
    let sent = RecordedURLs()
    let provider = CountingProvider()
    PrefetchManager.shared.clear()
    urlSessionForServerActions = mock
    MockURLProtocol.requestHandler = { request in
      guard let url = request.url, url.path.hasPrefix("/pf_") else { throw URLError(.cancelled) }
      sent.append("\(url.path) \(request.value(forHTTPHeaderField: "Authorization") ?? "-")")
      let response = HTTPURLResponse(
        url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (response, Data("layout".utf8))
    }
    auth.policy = ClientAuthPolicy(enabled: true, mode: .bearer, origins: [])
    auth.provider = provider
    env.baseURL = Self.host
    env.sessionURLSession = nil
    let manager = PrefetchManager()
    defer {
      manager.clear()
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
      mock.invalidateAndCancel()
      auth.provider = saved.provider
      auth.policy = saved.policy
      env.sessionURLSession = saved.session
      env.baseURL = saved.base
    }

    func poll(_ done: () -> Bool) async throws {
      let deadline = Date().addingTimeInterval(10)
      while !done(), Date() < deadline { try await Task.sleep(nanoseconds: 20_000_000) }
    }
    func prefetch(_ route: String, trust: RouteTrust) async throws -> String? {
      manager.prefetch(route: route, trust: trust, stateStore: nil)
      try await poll { sent.values.contains { $0.hasPrefix("\(route).pb ") } }
      return sent.values.first { $0.hasPrefix("\(route).pb ") }
    }

    let own = try await prefetch("/pf_host", trust: .hostOwned)
    XCTAssertEqual(own, "/pf_host.pb Bearer host-token")
    try await poll { manager.prefetched(route: "/pf_host") != nil }
    XCTAssertNotNil(manager.prefetched(route: "/pf_host"))
    let asked = provider.requests

    let untrusted = try await prefetch(
      "/pf_untrusted", trust: .untrusted(route: "/promo", allowedRpc: []))
    XCTAssertEqual(untrusted, "/pf_untrusted.pb -")
    XCTAssertNil(manager.prefetched(route: "/pf_untrusted"))

    // Trusted by its resolver, and still another app: it prefetches nothing.
    let guestStore = StateStore()
    McpAppGuestRegistry.shared.register(
      McpAppGuestHandle(
        embedId: "pf", trusted: true, serverOrigin: nil, notifyOutbox: {}, onToolCall: { _, _ in },
        onOpenLink: { _ in }),
      for: guestStore)
    defer { McpAppGuestRegistry.shared.unregister(guestStore) }
    manager.prefetch(route: "/pf_guest", trust: .hostOwned, stateStore: guestStore)
    XCTAssertFalse(manager.prefetchedRoutes.contains("/pf_guest"))

    env.baseURL = Self.session
    env.sessionURLSession = mock
    let session = try await prefetch(
      "/pf_session", trust: RouteTrust(isTrusted: true, sessionOrigin: Self.sessionOrigin))
    XCTAssertEqual(session, "/pf_session.pb -")
    try await poll { manager.prefetched(route: "/pf_session") != nil }
    XCTAssertNotNil(manager.prefetched(route: "/pf_session"))
    // A caller that names no session is the open session's too.
    let unnamed = try await prefetch("/pf_unnamed", trust: .hostOwned)
    XCTAssertEqual(unnamed, "/pf_unnamed.pb -")

    XCTAssertEqual(provider.requests, asked, "only the host's own route asked for a credential")
  }

  /// The `URLSession` each identity's prefetch uses, with no test override installed.
  func testPrefetchSessionsNeverFallBackToTheHostsCookies() {
    let env = RuntimeEnv.shared
    let saved = env.sessionURLSession
    let own = URLSession(configuration: .ephemeral)
    env.sessionURLSession = own
    defer { env.sessionURLSession = saved }
    let session = RouteTrust(isTrusted: true, sessionOrigin: Self.sessionOrigin)
    XCTAssertTrue(serverActionSession(trust: session) === own)
    XCTAssertTrue(
      serverActionSession(trust: .untrusted(route: "/x", allowedRpc: [])) === untrustedRouteSession)
  }

  // MARK: - FlatScreenView

  #if canImport(UIKit)
    func testFlatScreenViewUsesTheRouterAndScopeItIsGiven() {
      let store = StateStore()
      // Qualified: the core module has a `Router` too (the ROUTER component's).
      let sessionRouter = AetherUXSdk.Router()
      let saved = Router.shared.history
      defer { Router.shared.history = saved }
      Router.shared.clear()
      let view = FlatScreenView(
        stateStore: store,
        trust: RouteTrust(isTrusted: true, sessionOrigin: Self.sessionOrigin),
        router: sessionRouter, nativeAssetScope: 7)
      defer { view.release() }
      XCTAssertTrue(RouterRegistry.shared.router(for: store) === sessionRouter)
      XCTAssertEqual(view.nativeAssetScope, 7)

      var params = Aetherux_Protocol_NavigateParams()
      params.screenID = "/next"
      var cmd = Aetherux_Protocol_Command()
      cmd.type = .navigate
      cmd.navigateParams = params
      handleProtoCommand(cmd, stateStore: store, navigationListener: nil, trust: view.trust)
      XCTAssertEqual(sessionRouter.history, ["/next"])
      XCTAssertTrue(Router.shared.history.isEmpty, "the host's history is untouched")
    }

    func testFlatScreenViewDefaultsToTheSharedRouter() {
      let store = StateStore()
      let view = FlatScreenView(stateStore: store)
      defer { view.release() }
      XCTAssertTrue(RouterRegistry.shared.router(for: store) === Router.shared)
      XCTAssertEqual(view.nativeAssetScope, 0)
    }
  #endif
}
