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
