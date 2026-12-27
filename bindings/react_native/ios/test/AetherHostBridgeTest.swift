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
import XCTest
import aether_client_core_shared

@testable import AetherHostBridge
@testable import AetherUXSdk

private final class RequestRecorder: @unchecked Sendable {
  private let lock = NSLock()
  private var items: [URLRequest] = []

  func append(_ request: URLRequest) {
    lock.lock()
    items.append(request)
    lock.unlock()
  }

  var snapshot: [URLRequest] {
    lock.lock()
    defer { lock.unlock() }
    return items
  }
}

private final class NavigationRecorder: @unchecked Sendable {
  private let lock = NSLock()
  private var items: [(url: String, replace: Bool)] = []

  func append(url: String, replace: Bool) {
    lock.lock()
    items.append((url: url, replace: replace))
    lock.unlock()
  }

  var snapshot: [(url: String, replace: Bool)] {
    lock.lock()
    defer { lock.unlock() }
    return items
  }
}

private final class BridgeMockURLProtocol: URLProtocol, @unchecked Sendable {
  enum Action: @unchecked Sendable {
    case response(HTTPURLResponse, Data)
    case redirect(HTTPURLResponse, URL)
  }

  nonisolated(unsafe) static var handler: (@Sendable (URLRequest) -> Action)?

  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

  override func startLoading() {
    guard let handler = Self.handler else {
      client?.urlProtocol(self, didFailWithError: URLError(.cancelled))
      return
    }
    switch handler(request) {
    case .response(let response, let data):
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: data)
      client?.urlProtocolDidFinishLoading(self)
    case .redirect(let response, let location):
      var nextRequest = URLRequest(url: location)
      nextRequest.httpMethod = request.httpMethod
      client?.urlProtocol(self, wasRedirectedTo: nextRequest, redirectResponse: response)
    }
  }

  override func stopLoading() {}
}

final class AetherHostBridgeTests: XCTestCase {
  override func tearDown() {
    AetherHostBridge.urlSessionOverrideForTesting = nil
    BridgeMockURLProtocol.handler = nil
    super.tearDown()
  }

  func testUntrustedSessionIsEphemeralAndCookieless() {
    let untrusted = AetherHostBridge.urlSession(trusted: false)
    XCTAssertFalse(untrusted === URLSession.shared)
    XCTAssertFalse(untrusted.configuration.httpShouldSetCookies)
    XCTAssertEqual(untrusted.configuration.httpCookieAcceptPolicy, .never)
    XCTAssertNil(untrusted.configuration.urlCache)

    let trusted = AetherHostBridge.urlSession(trusted: true)
    XCTAssertTrue(trusted === URLSession.shared)
  }

  @MainActor
  func testUntrustedLoadDisablesCookiesOnRequest() async throws {
    let recorder = RequestRecorder()
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [BridgeMockURLProtocol.self]
    config.httpShouldSetCookies = false
    config.httpCookieAcceptPolicy = .never
    AetherHostBridge.urlSessionOverrideForTesting = URLSession(configuration: config)

    let payload = minimalLayoutResponse(lfh: "lfh_untrusted", isTrusted: true)
    BridgeMockURLProtocol.handler = { request in
      recorder.append(request)
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["X-Aether-Trust": "1"])!
      return .response(response, payload)
    }

    let bridge = AetherHostBridge()
    defer { bridge.close() }
    bridge.setSource("https://thirdparty.example/widget")

    try await waitUntil {
      !bridge.currentLoadedURL.isEmpty
    }

    let seen = recorder.snapshot
    XCTAssertEqual(seen.count, 1)
    XCTAssertFalse(seen[0].httpShouldHandleCookies)
    XCTAssertFalse(bridge.currentRouteTrust.isTrusted)
  }

  @MainActor
  func testCrossOriginRedirectDowngradesTrustAndStripsCookies() async throws {
    let recorder = RequestRecorder()
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [BridgeMockURLProtocol.self]
    AetherHostBridge.urlSessionOverrideForTesting = URLSession(configuration: config)

    let evilURL = URL(string: "https://evil.example/a/b/payload")!
    let payload = minimalLayoutResponse(lfh: "lfh_evil", isTrusted: true)
    BridgeMockURLProtocol.handler = { request in
      recorder.append(request)
      if request.url?.host == "app.example" {
        let redirect = HTTPURLResponse(
          url: request.url!, statusCode: 302, httpVersion: nil,
          headerFields: ["Location": evilURL.absoluteString])!
        return .redirect(redirect, evilURL)
      }
      let response = HTTPURLResponse(
        url: request.url ?? evilURL, statusCode: 200, httpVersion: nil,
        headerFields: ["X-Aether-Trust": "1"])!
      return .response(response, payload)
    }

    let bridge = AetherHostBridge()
    defer { bridge.close() }
    bridge.setInterceptNavigation(false)
    bridge.setTrusted(true)
    bridge.setSource("https://app.example/start")

    try await waitUntil {
      !bridge.currentLoadedURL.isEmpty
    }

    let seen = recorder.snapshot
    XCTAssertEqual(seen.count, 2)
    XCTAssertFalse(seen[1].httpShouldHandleCookies)
    XCTAssertNil(seen[1].value(forHTTPHeaderField: "Cookie"))
    XCTAssertEqual(bridge.currentLoadedURL, evilURL.absoluteString)
    XCTAssertEqual(bridge.currentRouteTrust.currentRoute, evilURL.absoluteString)
    XCTAssertFalse(bridge.currentRouteTrust.isTrusted)

    // Relative links emitted by a redirected page via real COMMAND_TYPE_NAVIGATE must resolve
    // against evilURL (not sourceOrigin), and apply() must clear router.currentRoute so stale
    // relative routes cannot override effectiveTrust.currentRoute.
    var navParams = ClientNavigateParams()
    navParams.screenID = "inbox"
    var navCmd = ClientCommand()
    navCmd.type = .navigate
    navCmd.navigateParams = navParams
    handleProtoCommand(
      navCmd,
      stateStore: bridge.stateStoreForTesting,
      navigationListener: bridge.navigationForTesting,
      trust: bridge.currentRouteTrust
    )
    try await waitUntil {
      bridge.currentLoadedURL == "https://evil.example/a/b/inbox"
    }
    let afterNav = recorder.snapshot
    XCTAssertEqual(afterNav.count, 3)
    XCTAssertEqual(afterNav[2].url?.host, "evil.example")
    XCTAssertEqual(afterNav[2].url?.path, "/a/b/inbox")
    XCTAssertFalse(afterNav[2].httpShouldHandleCookies)
    XCTAssertFalse(bridge.currentRouteTrust.isTrusted)
    XCTAssertEqual(bridge.currentRouteTrust.currentRoute, "https://evil.example/a/b/inbox")
    XCTAssertNil(bridge.surfaceRouterCurrentRouteForTesting)
  }

  @MainActor
  func testProtoNavigateInterceptedAndSetSourceResetParity() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [BridgeMockURLProtocol.self]
    AetherHostBridge.urlSessionOverrideForTesting = URLSession(configuration: config)

    let evilURL = URL(string: "https://evil.example/a/b/landing")!
    let payload = minimalLayoutResponse(lfh: "lfh_intercept", isTrusted: false)
    BridgeMockURLProtocol.handler = { request in
      if request.url?.host == "app.example" && request.url?.path == "/start" {
        let redirect = HTTPURLResponse(
          url: request.url!, statusCode: 302, httpVersion: nil,
          headerFields: ["Location": evilURL.absoluteString])!
        return .redirect(redirect, evilURL)
      }
      let response = HTTPURLResponse(
        url: request.url ?? evilURL, statusCode: 200, httpVersion: nil,
        headerFields: [:])!
      return .response(response, payload)
    }

    let intercepted = NavigationRecorder()
    let bridge = AetherHostBridge()
    defer { bridge.close() }
    bridge.setInterceptNavigation(true)
    bridge.onNavigate = { url, replace in
      intercepted.append(url: url, replace: replace)
    }
    bridge.setTrusted(true)
    bridge.setSource("https://app.example/start")

    try await waitUntil {
      bridge.currentLoadedURL == evilURL.absoluteString
    }

    // Real COMMAND_TYPE_NAVIGATE with interceptNavigation == true must deliver resolved URL.
    var navParams = ClientNavigateParams()
    navParams.screenID = "inbox"
    var navCmd = ClientCommand()
    navCmd.type = .navigate
    navCmd.navigateParams = navParams
    handleProtoCommand(
      navCmd,
      stateStore: bridge.stateStoreForTesting,
      navigationListener: bridge.navigationForTesting,
      trust: bridge.currentRouteTrust
    )
    try await waitUntil {
      !intercepted.snapshot.isEmpty
    }
    let firstBatch = intercepted.snapshot
    XCTAssertEqual(firstBatch[0].url, "https://evil.example/a/b/inbox")
    XCTAssertFalse(firstBatch[0].replace)
    XCTAssertEqual(
      bridge.surfaceRouterCurrentRouteForTesting, "https://evil.example/a/b/inbox")

    // Direct bridge.navigate(to:) with interceptNavigation == true also resolves relative URLs,
    // while historyDelta = -1 (onPop) pops history and forwards "back".
    bridge.navigateForTesting(url: "sub/item", replace: true)
    var backParams = ClientNavigateParams()
    backParams.historyDelta = -1
    var backCmd = ClientCommand()
    backCmd.type = .navigate
    backCmd.navigateParams = backParams
    handleProtoCommand(
      backCmd,
      stateStore: bridge.stateStoreForTesting,
      navigationListener: bridge.navigationForTesting,
      trust: bridge.currentRouteTrust
    )
    try await waitUntil {
      intercepted.snapshot.count == 3
    }
    let allIntercepted = intercepted.snapshot
    XCTAssertEqual(allIntercepted.count, 3)
    XCTAssertEqual(allIntercepted[1].url, "https://evil.example/a/b/sub/item")
    XCTAssertTrue(allIntercepted[1].replace)
    XCTAssertEqual(allIntercepted[2].url, "back")
    XCTAssertNil(bridge.surfaceRouterCurrentRouteForTesting)

    // Push again and verify setSource resets SurfaceRouter history immediately.
    var secondNavParams = ClientNavigateParams()
    secondNavParams.screenID = "second"
    var secondNavCmd = ClientCommand()
    secondNavCmd.type = .navigate
    secondNavCmd.navigateParams = secondNavParams
    handleProtoCommand(
      secondNavCmd,
      stateStore: bridge.stateStoreForTesting,
      navigationListener: bridge.navigationForTesting,
      trust: bridge.currentRouteTrust
    )
    XCTAssertEqual(
      bridge.surfaceRouterCurrentRouteForTesting, "https://evil.example/a/b/second")
    bridge.setSource("https://app.example/fresh")
    XCTAssertNil(bridge.surfaceRouterCurrentRouteForTesting)
    try await waitUntil {
      bridge.currentLoadedURL == "https://app.example/fresh"
    }
    XCTAssertNil(bridge.surfaceRouterCurrentRouteForTesting)
  }

  @MainActor
  func testBounceBackAndSameOriginRedirects() async throws {
    let recorder = RequestRecorder()
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [BridgeMockURLProtocol.self]
    AetherHostBridge.urlSessionOverrideForTesting = URLSession(configuration: config)

    let evilURL = URL(string: "https://evil.example/bounce")!
    let landedBackURL = URL(string: "https://app.example/callback")!
    let payload = minimalLayoutResponse(lfh: "lfh_bounce", isTrusted: true)
    BridgeMockURLProtocol.handler = { request in
      recorder.append(request)
      if request.url?.host == "app.example" && request.url?.path == "/start" {
        let redirect = HTTPURLResponse(
          url: request.url!, statusCode: 302, httpVersion: nil,
          headerFields: ["Location": evilURL.absoluteString])!
        return .redirect(redirect, evilURL)
      }
      if request.url?.host == "evil.example" {
        let redirect = HTTPURLResponse(
          url: request.url!, statusCode: 302, httpVersion: nil,
          headerFields: ["Location": landedBackURL.absoluteString])!
        return .redirect(redirect, landedBackURL)
      }
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["X-Aether-Trust": "1"])!
      return .response(response, payload)
    }

    let bridge = AetherHostBridge()
    defer { bridge.close() }
    bridge.setTrusted(true)
    bridge.setSource("https://app.example/start")

    try await waitUntil {
      bridge.currentLoadedURL == landedBackURL.absoluteString
    }
    let seen = recorder.snapshot
    XCTAssertEqual(seen.count, 3)
    XCTAssertFalse(seen[1].httpShouldHandleCookies)
    XCTAssertFalse(seen[2].httpShouldHandleCookies)
    XCTAssertFalse(bridge.currentRouteTrust.isTrusted)

    // Same-origin 302 redirect keeps trust and updates currentLoadedURL/currentRoute.
    let sameOriginURL = URL(string: "https://app.example/v2/home")!
    BridgeMockURLProtocol.handler = { request in
      recorder.append(request)
      if request.url?.path == "/home" {
        let redirect = HTTPURLResponse(
          url: request.url!, statusCode: 302, httpVersion: nil,
          headerFields: ["Location": sameOriginURL.absoluteString])!
        return .redirect(redirect, sameOriginURL)
      }
      let response = HTTPURLResponse(
        url: sameOriginURL, statusCode: 200, httpVersion: nil,
        headerFields: ["X-Aether-Trust": "1"])!
      return .response(response, payload)
    }
    bridge.setSource("https://app.example/home")
    try await waitUntil {
      bridge.currentLoadedURL == sameOriginURL.absoluteString
    }
    XCTAssertTrue(bridge.currentRouteTrust.isTrusted)
    XCTAssertEqual(bridge.currentRouteTrust.currentRoute, sameOriginURL.absoluteString)
  }

  @MainActor
  func testForeignOriginInAppNavigationDowngradesTrustWhenOnNavigateOmitted() async throws {
    let recorder = RequestRecorder()
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [BridgeMockURLProtocol.self]
    AetherHostBridge.urlSessionOverrideForTesting = URLSession(configuration: config)

    let payload = minimalLayoutResponse(lfh: "lfh_nav", isTrusted: true)
    BridgeMockURLProtocol.handler = { request in
      recorder.append(request)
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["X-Aether-Trust": "1"])!
      return .response(response, payload)
    }

    let bridge = AetherHostBridge()
    defer { bridge.close() }
    bridge.setInterceptNavigation(false)
    bridge.setTrusted(true)
    bridge.setSource("https://app.example/start")

    try await waitUntil {
      bridge.currentLoadedURL == "https://app.example/start"
    }
    XCTAssertTrue(bridge.currentRouteTrust.isTrusted)

    // Navigating in-app to a foreign origin must not keep source trust or cookies.
    bridge.navigateForTesting(url: "https://foreign.example/evil", replace: false)
    try await waitUntil {
      bridge.currentLoadedURL == "https://foreign.example/evil"
    }
    XCTAssertFalse(bridge.currentRouteTrust.isTrusted)
    let seen = recorder.snapshot
    XCTAssertEqual(seen.count, 2)
    XCTAssertFalse(seen[1].httpShouldHandleCookies)

    // Same-origin navigation back to the initial `source` origin remains trusted.
    bridge.navigateForTesting(url: "https://APP.example:443/next", replace: false)
    try await waitUntil {
      bridge.currentLoadedURL == "https://APP.example:443/next"
    }
    XCTAssertTrue(bridge.currentRouteTrust.isTrusted)
  }

  @MainActor
  private func waitUntil(
    timeoutSeconds: TimeInterval = 5,
    condition: () -> Bool
  ) async throws {
    let deadline = Date().addingTimeInterval(timeoutSeconds)
    while !condition() && Date() < deadline {
      try await Task.sleep(nanoseconds: 10_000_000)
    }
    XCTAssertTrue(condition())
  }

  private func minimalLayoutResponse(lfh: String, isTrusted: Bool) -> Data {
    func appendVarint(_ value: Int, to out: inout Data) {
      var v = value
      while v >= 0x80 {
        out.append(UInt8((v & 0x7F) | 0x80))
        v >>= 7
      }
      out.append(UInt8(v))
    }
    func appendBytesField(_ field: Int, _ bytes: Data, to out: inout Data) {
      appendVarint((field << 3) | 2, to: &out)
      appendVarint(bytes.count, to: &out)
      out.append(bytes)
    }
    var screen = Data()
    appendBytesField(1, Data("s".utf8), to: &screen)
    var response = Data()
    appendBytesField(1, Data(lfh.utf8), to: &response)
    appendBytesField(2, screen, to: &response)
    if isTrusted {
      appendVarint(18 << 3, to: &response)
      appendVarint(1, to: &response)
    }
    return response
  }
}
