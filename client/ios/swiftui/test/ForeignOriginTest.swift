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

@testable import aether_client_ios_sdk

/// A navigation listener that records what the SDK hands it, and answers `onOpenOrigin` as told.
private final class OriginRecordingListener: NavigationListener, @unchecked Sendable {
  let takesOrigins: Bool
  var navigated: [String] = []
  var openedOrigins: [String] = []

  init(takesOrigins: Bool) {
    self.takesOrigins = takesOrigins
  }

  func onNavigate(url: String, replace: Bool) {
    navigated.append(url)
  }

  func onTitleChanged(title: String) {}

  func onOpenOrigin(url: String) -> Bool {
    openedOrigins.append(url)
    return takesOrigins
  }
}

/// A listener that does not implement `onOpenOrigin`, as an existing host would not.
private final class PlainListener: NavigationListener, @unchecked Sendable {
  var navigated: [String] = []

  func onNavigate(url: String, replace: Bool) {
    navigated.append(url)
  }

  func onTitleChanged(title: String) {}
}

/// Collects the URLs the SDK sends to the system browser.
private final class BrowserRecorder: @unchecked Sendable {
  private let lock = NSLock()
  private var _opened: [String] = []

  var opened: [String] { lock.withLock { _opened } }

  func record(_ url: URL) {
    lock.withLock { _opened.append(url.absoluteString) }
  }
}

/// The SDK's decision for URLs from other origins (`foreignOriginRoute`, applied by NAVIGATE), and
/// a router per canvas (`RouterRegistry`).
@MainActor
final class ForeignOriginTest: XCTestCase {
  private static let appOrigin = "https://app.example:443"
  private static let closed = ClientAppPolicy(
    devHost: false, externalAllow: [], perOriginTrust: false)
  private static let untrustedAnywhere = ClientAppPolicy(
    devHost: false, externalAllow: ["*"], perOriginTrust: false)
  private static let devHost = ClientAppPolicy(
    devHost: true, externalAllow: ["*"], perOriginTrust: true)

  nonisolated(unsafe) private var browser = BrowserRecorder()
  nonisolated(unsafe) private var restore: [() -> Void] = []

  /// Points the SDK at `https://app.example` with a recording browser, for one test. XCTest's
  /// `setUp` is not main-actor isolated, so each test calls this instead.
  private func prepare() {
    let environment = RuntimeEnv.shared
    let savedPolicy = environment.appPolicy
    let savedBaseURL = environment.baseURL
    let savedHistory = Router.shared.history
    environment.baseURL = URL(string: "https://app.example")!
    let browser = BrowserRecorder()
    self.browser = browser
    SystemBrowser.opener = { browser.record($0) }
    restore.append {
      SystemBrowser.opener = SystemBrowser.defaultOpener
      environment.appPolicy = savedPolicy
      environment.baseURL = savedBaseURL
      Router.shared.history = savedHistory
    }
  }

  private func finish() {
    restore.forEach { $0() }
    restore.removeAll()
  }

  private func navigate(
    _ url: String, store: StateStore, listener: NavigationListener?, trust: RouteTrust
  ) {
    var params = Aetherux_Protocol_NavigateParams()
    params.screenID = url
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .navigate
    cmd.navigateParams = params
    handleProtoCommand(cmd, stateStore: store, navigationListener: listener, trust: trust)
  }

  // MARK: - The decision

  func testDecisionFollowsThePolicyForAForeignOrigin() {
    let url = "https://other.example/app"
    XCTAssertEqual(
      foreignOriginRoute(
        for: url, trust: .hostOwned, policy: Self.closed, appOrigin: Self.appOrigin),
      .systemBrowser, "the closed default refuses")
    XCTAssertEqual(
      foreignOriginRoute(
        for: url, trust: .hostOwned, policy: Self.untrustedAnywhere, appOrigin: Self.appOrigin),
      .inPlace, "shown in place; the host keeps it untrusted")
    XCTAssertEqual(
      foreignOriginRoute(
        for: url, trust: .hostOwned, policy: Self.devHost, appOrigin: Self.appOrigin),
      .openOrigin)
  }

  func testDecisionLeavesRelativeAndOwnOriginTargetsInPlace() {
    for target in ["/next", "next?q=1", "#anchor", "https://app.example/next", "mailto:a@b.c"] {
      XCTAssertEqual(
        foreignOriginRoute(
          for: target, trust: .hostOwned, policy: Self.closed, appOrigin: Self.appOrigin),
        .inPlace, target)
    }
  }

  func testDecisionSendsAnUntrustedRoutesAbsoluteURLOut() {
    let untrusted = RouteTrust.untrusted(route: "/r", allowedRpc: [])
    for target in ["https://app.example/next", "https://other.example/"] {
      XCTAssertEqual(
        foreignOriginRoute(
          for: target, trust: untrusted, policy: Self.devHost, appOrigin: Self.appOrigin),
        .systemBrowser, target)
    }
  }

  func testDecisionInsideASessionOpensOnlyTheSessionsOrigin() {
    let session = RouteTrust(isTrusted: true, sessionOrigin: "http://10.0.0.5:8080")
    XCTAssertEqual(
      foreignOriginRoute(
        for: "http://10.0.0.5:8080/next", trust: session, policy: Self.devHost,
        appOrigin: Self.appOrigin),
      .inPlace)
    for target in ["https://other.example/", "https://app.example/", "http://10.0.0.5:9090/"] {
      XCTAssertEqual(
        foreignOriginRoute(
          for: target, trust: session, policy: Self.devHost, appOrigin: Self.appOrigin),
        .systemBrowser, "a session never opens another origin in-app: \(target)")
    }
  }

  func testDecisionRefusesAnAbsoluteURLWithoutAnOrigin() {
    XCTAssertEqual(
      foreignOriginRoute(
        for: "https://user@other.example/", trust: .hostOwned, policy: Self.devHost,
        appOrigin: Self.appOrigin),
      .systemBrowser)
  }

  // MARK: - NAVIGATE

  func testRefusedOriginOpensInTheBrowserAndNeverReachesTheHost() {
    prepare()
    defer { finish() }
    RuntimeEnv.shared.appPolicy = Self.closed
    let store = StateStore()
    let listener = OriginRecordingListener(takesOrigins: true)
    Router.shared.clear()
    navigate("https://other.example/x", store: store, listener: listener, trust: .hostOwned)
    XCTAssertEqual(browser.opened, ["https://other.example/x"])
    XCTAssertTrue(listener.navigated.isEmpty)
    XCTAssertTrue(listener.openedOrigins.isEmpty)
    XCTAssertTrue(Router.shared.history.isEmpty, "a URL that left the app is not in history")
  }

  func testUntrustedPolicyNavigatesInPlace() {
    prepare()
    defer { finish() }
    RuntimeEnv.shared.appPolicy = Self.untrustedAnywhere
    let store = StateStore()
    let listener = OriginRecordingListener(takesOrigins: true)
    navigate("https://other.example/x", store: store, listener: listener, trust: .hostOwned)
    XCTAssertTrue(browser.opened.isEmpty)
    XCTAssertEqual(listener.navigated, ["https://other.example/x"])
    XCTAssertTrue(listener.openedOrigins.isEmpty)
  }

  func testPerOriginGoesToTheHostsHook() {
    prepare()
    defer { finish() }
    RuntimeEnv.shared.appPolicy = Self.devHost
    let store = StateStore()
    let listener = OriginRecordingListener(takesOrigins: true)
    navigate("  https://other.example/x ", store: store, listener: listener, trust: .hostOwned)
    XCTAssertEqual(listener.openedOrigins, ["https://other.example/x"])
    XCTAssertTrue(listener.navigated.isEmpty, "the host opens it in a session, not as a screen")
    XCTAssertTrue(browser.opened.isEmpty)
  }

  func testPerOriginTheHostDeclinesOpensInTheBrowser() {
    prepare()
    defer { finish() }
    RuntimeEnv.shared.appPolicy = Self.devHost
    let store = StateStore()
    let listener = OriginRecordingListener(takesOrigins: false)
    navigate("https://other.example/x", store: store, listener: listener, trust: .hostOwned)
    XCTAssertEqual(listener.openedOrigins, ["https://other.example/x"])
    XCTAssertTrue(listener.navigated.isEmpty, "never shown in place without a session")
    XCTAssertEqual(browser.opened, ["https://other.example/x"])
  }

  func testPerOriginWithoutAHookOrListenerOpensInTheBrowser() {
    prepare()
    defer { finish() }
    RuntimeEnv.shared.appPolicy = Self.devHost
    let store = StateStore()
    let plain = PlainListener()
    navigate("https://other.example/a", store: store, listener: plain, trust: .hostOwned)
    navigate("https://other.example/b", store: store, listener: nil, trust: .hostOwned)
    XCTAssertTrue(plain.navigated.isEmpty)
    XCTAssertEqual(browser.opened, ["https://other.example/a", "https://other.example/b"])
  }

  func testInsideASessionOtherOriginsLeaveAndItsOwnNavigatesInPlace() {
    prepare()
    defer { finish() }
    RuntimeEnv.shared.appPolicy = Self.devHost
    RuntimeEnv.shared.baseURL = URL(string: "http://10.0.0.5:8080")!
    let store = StateStore()
    let listener = OriginRecordingListener(takesOrigins: true)
    let trust = RouteTrust(isTrusted: true, sessionOrigin: "http://10.0.0.5:8080")
    navigate("https://other.example/x", store: store, listener: listener, trust: trust)
    XCTAssertEqual(browser.opened, ["https://other.example/x"])
    XCTAssertTrue(listener.openedOrigins.isEmpty, "a session never asks for another session")

    navigate("http://10.0.0.5:8080/next", store: store, listener: listener, trust: trust)
    XCTAssertEqual(listener.navigated, ["http://10.0.0.5:8080/next"])
    XCTAssertEqual(browser.opened.count, 1)
  }

  // MARK: - A router per canvas

  func testCanvasGivenARouterRecordsItsNavigationsThere() {
    prepare()
    defer { finish() }
    let store = StateStore()
    // Qualified: the core module has a `Router` too (the ROUTER component's).
    let sessionRouter = aether_client_ios_sdk.Router()
    Router.shared.clear()
    Router.shared.push("/host")
    _ = UiViewportCanvas(
      viewportState: UiViewportState(), stateStore: store, trust: .hostOwned,
      router: sessionRouter)
    let listener = OriginRecordingListener(takesOrigins: false)

    navigate("/one", store: store, listener: listener, trust: .hostOwned)
    navigate("/two", store: store, listener: listener, trust: .hostOwned)
    XCTAssertEqual(sessionRouter.history, ["/one", "/two"])
    XCTAssertEqual(Router.shared.history, ["/host"], "the host's history is untouched")

    var back = Aetherux_Protocol_NavigateParams()
    back.historyDelta = -1
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .navigate
    cmd.navigateParams = back
    handleProtoCommand(cmd, stateStore: store, navigationListener: listener, trust: .hostOwned)
    XCTAssertEqual(sessionRouter.history, ["/one"])
    XCTAssertEqual(Router.shared.history, ["/host"])
    XCTAssertEqual(listener.navigated.last, "back")
  }

  func testCanvasWithoutARouterKeepsUsingTheSharedOne() {
    prepare()
    defer { finish() }
    let store = StateStore()
    Router.shared.clear()
    _ = UiViewportCanvas(viewportState: UiViewportState(), stateStore: store, trust: .hostOwned)
    navigate("/shared", store: store, listener: nil, trust: .hostOwned)
    XCTAssertEqual(Router.shared.history, ["/shared"])
    XCTAssertTrue(RouterRegistry.shared.router(for: StateStore()) === Router.shared)
  }

  func testRefreshUsesTheCanvasRouterForTheScreenOnShow() {
    prepare()
    defer { finish() }
    let store = StateStore()
    let sessionRouter = Router(initialHistory: ["/session/home"])
    Router.shared.clear()
    Router.shared.push("/host/home")
    let refreshed = RefreshRecorder()
    let canvas = UiViewportCanvas(
      viewportState: UiViewportState(), stateStore: store, trust: .hostOwned,
      onRefreshRequired: { refreshed.paths.append($0) }, router: sessionRouter)
    getOrCreateAotEngine(for: store).refreshViewport()
    canvas.drainRouterCommands()
    XCTAssertEqual(refreshed.paths, ["/session/home"])
  }
}
