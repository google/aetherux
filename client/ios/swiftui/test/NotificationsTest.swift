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
import SwiftProtobuf
import UserNotifications
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

private final class FakeNotificationCenter: NotificationCenterAdapter, @unchecked Sendable {
  private let lock = NSLock()
  private var _status: String
  private var _nextPromptResult: Result<(granted: Bool, newStatus: String), Error>
  private var _promptCount = 0

  init(
    status: String = "default",
    nextPromptResult: Result<(granted: Bool, newStatus: String), Error> = .success(
      (true, "granted"))
  ) {
    self._status = status
    self._nextPromptResult = nextPromptResult
  }

  var status: String {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _status
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _status = newValue
    }
  }

  var promptCount: Int {
    lock.lock()
    defer { lock.unlock() }
    return _promptCount
  }

  func setNextPrompt(granted: Bool, newStatus: String) {
    lock.lock()
    defer { lock.unlock() }
    _nextPromptResult = .success((granted, newStatus))
  }

  func authorizationStatus() async -> String {
    status
  }

  func requestAuthorization() async throws -> Bool {
    let outcome: Result<(granted: Bool, newStatus: String), Error> = {
      lock.lock()
      defer { lock.unlock() }
      _promptCount += 1
      return _nextPromptResult
    }()
    switch outcome {
    case .success(let pair):
      status = pair.newStatus
      return pair.granted
    case .failure(let err):
      throw err
    }
  }
}

private final class FakePushTransport: PushTransport, @unchecked Sendable {
  private let lock = NSLock()
  private var _token: PushToken?
  private var listeners: [UUID: @Sendable (PushToken) -> Void] = [:]

  init(token: PushToken? = PushToken(token: "apns_tok_initial")) {
    self._token = token
  }

  var token: PushToken? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _token
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _token = newValue
    }
  }

  func fetchToken() async -> PushToken? {
    token
  }

  func observeTokenRefresh(_ listener: @escaping @Sendable (PushToken) -> Void) -> (
    @Sendable () -> Void
  ) {
    let id = UUID()
    lock.lock()
    listeners[id] = listener
    lock.unlock()
    return { [weak self] in
      guard let self else { return }
      self.lock.lock()
      self.listeners.removeValue(forKey: id)
      self.lock.unlock()
    }
  }

  func emitTokenRefresh(_ newToken: PushToken) {
    let cbs: [@Sendable (PushToken) -> Void] = {
      lock.lock()
      defer { lock.unlock() }
      _token = newToken
      return Array(listeners.values)
    }()
    for cb in cbs { cb(newToken) }
  }
}

private struct RecordedPushRequest: Equatable, Sendable {
  let method: String
  let url: String
  let authorization: String?
  let bodyJson: String
}

private final class PushRequestRecorder: @unchecked Sendable {
  private let lock = NSLock()
  private var _requests: [RecordedPushRequest] = []
  private var _statusQueue: [Int] = []
  var defaultStatus: Int = 200

  var requests: [RecordedPushRequest] {
    lock.lock()
    defer { lock.unlock() }
    return _requests
  }

  func enqueueStatuses(_ codes: [Int]) {
    lock.lock()
    defer { lock.unlock() }
    _statusQueue.append(contentsOf: codes)
  }

  func clear() {
    lock.lock()
    defer { lock.unlock() }
    _requests.removeAll()
    _statusQueue.removeAll()
  }

  func send(_ req: URLRequest) -> (Data, URLResponse) {
    let status: Int = {
      lock.lock()
      defer { lock.unlock() }
      let bodyStr = req.httpBody.flatMap { String(data: $0, encoding: .utf8) } ?? ""
      _requests.append(
        RecordedPushRequest(
          method: req.httpMethod ?? "GET",
          url: req.url?.absoluteString ?? "",
          authorization: req.value(forHTTPHeaderField: "Authorization"),
          bodyJson: bodyStr
        )
      )
      return _statusQueue.isEmpty ? defaultStatus : _statusQueue.removeFirst()
    }()
    let http = HTTPURLResponse(
      url: req.url ?? URL(string: "https://app.example.com")!,
      statusCode: status,
      httpVersion: nil,
      headerFields: ["Content-Type": "application/json"]
    )!
    return (Data("{}".utf8), http)
  }
}

private final class MultiAccountBearerProvider: CredentialProvider, @unchecked Sendable {
  private let lock = NSLock()
  private var active: AuthAccountInfo?
  private var tokensByAccount: [String: String]
  private var refreshTokenByAccount: [String: String]
  private var known: [AuthAccountInfo]
  private var listeners: [UUID: @Sendable (AuthSnapshot) -> Void] = [:]

  init(
    initialAccount: AuthAccountInfo?,
    accounts: [AuthAccountInfo],
    tokens: [String: String],
    refreshedTokens: [String: String] = [:]
  ) {
    self.active = initialAccount
    self.known = accounts
    self.tokensByAccount = tokens
    self.refreshTokenByAccount = refreshedTokens
  }

  func credential(for request: CredentialRequest) async -> Credential? {
    guard request.kind == .bearer else { return nil }
    let tok: String? = {
      lock.lock()
      defer { lock.unlock() }
      guard let id = active?.id else { return nil }
      return tokensByAccount[id]
    }()
    guard let tok else { return nil }
    return .bearer(tok)
  }

  func refresh(_ request: CredentialRequest, rejected: Credential) async -> Credential? {
    guard request.kind == .bearer else { return nil }
    let fresh: String? = {
      lock.lock()
      defer { lock.unlock() }
      guard let id = active?.id, let next = refreshTokenByAccount[id] else { return nil }
      tokensByAccount[id] = next
      return next
    }()
    guard let fresh else { return nil }
    return .bearer(fresh)
  }

  func signOut() async -> AuthResult {
    setAccount(nil)
    return .success(nil)
  }

  func switchAccount(accountId: String?) async -> AuthResult {
    let found: AuthAccountInfo? = {
      lock.lock()
      defer { lock.unlock() }
      return known.first { $0.id == accountId }
    }()
    guard let found else { return .cancelled }
    setAccount(found)
    return .success(found)
  }

  func accounts() -> [AuthAccountInfo] {
    lock.lock()
    defer { lock.unlock() }
    return known
  }

  func currentAccount() -> AuthAccountInfo? {
    lock.lock()
    defer { lock.unlock() }
    return active
  }

  func setAccount(_ account: AuthAccountInfo?) {
    let (snap, cbs): (AuthSnapshot, [@Sendable (AuthSnapshot) -> Void]) = {
      lock.lock()
      defer { lock.unlock() }
      active = account
      let snap = AuthSnapshot(
        status: account != nil ? "signed_in" : "signed_out",
        account: account,
        accounts: known
      )
      return (snap, Array(listeners.values))
    }()
    for cb in cbs { cb(snap) }
  }

  func observe(_ listener: @escaping @Sendable (AuthSnapshot) -> Void) -> (@Sendable () -> Void) {
    let id = UUID()
    let snap: AuthSnapshot = {
      lock.lock()
      defer { lock.unlock() }
      listeners[id] = listener
      return AuthSnapshot(
        status: active != nil ? "signed_in" : "signed_out",
        account: active,
        accounts: known
      )
    }()
    listener(snap)
    return { [weak self] in
      guard let self else { return }
      self.lock.lock()
      self.listeners.removeValue(forKey: id)
      self.lock.unlock()
    }
  }
}

private final class NavSpy: NavigationListener, @unchecked Sendable {
  private let lock = NSLock()
  private var _urls: [String] = []

  var urls: [String] {
    lock.lock()
    defer { lock.unlock() }
    return _urls
  }

  func onNavigate(url: String, replace: Bool) {
    lock.lock()
    _urls.append(url)
    lock.unlock()
  }

  func onTitleChanged(title: String) {}
}

/// iOS Push Notifications conformance & SDK unit tests (`STATE_SEMANTICS.md` §25).
@MainActor
final class NotificationsTest: XCTestCase {
  nonisolated(unsafe) private var savedBaseURL: URL!
  nonisolated(unsafe) private var savedLocale: String?
  nonisolated(unsafe) private var savedTransport: (any PushTransport)?

  override func setUp() {
    super.setUp()
    savedBaseURL = RuntimeEnv.shared.baseURL
    savedLocale = savedAppLocale()
    savedTransport = PlatformAdapters.shared.pushTransport
    RuntimeEnv.shared.baseURL = URL(string: "https://app.example.com")!
    setSavedAppLocale("fr-FR")
    Auth.shared.provider = nil
    Auth.shared.policy = ClientAuthPolicy(enabled: false, mode: .none, origins: [])
    ApnsPushTransport.shared.resetForTesting()
    Notifications.shared.resetForTesting()
    Notifications.shared.notificationCenter = FakeNotificationCenter(status: "default")
    Router.shared.clear()
  }

  override func tearDown() {
    Notifications.shared.resetForTesting()
    ApnsPushTransport.shared.resetForTesting()
    PlatformAdapters.shared.pushTransport = savedTransport
    Auth.shared.provider = nil
    Auth.shared.policy = ClientAuthPolicy(enabled: false, mode: .none, origins: [])
    setSavedAppLocale(savedLocale)
    RuntimeEnv.shared.baseURL = savedBaseURL
    Router.shared.clear()
    super.tearDown()
  }

  // MARK: - 1. Tap-Routing Conformance Corpus Replay

  func testTapRoutingCorpusReplaysIdenticallyOnIos() throws {
    guard let data = Self.loadRunfile("conformance/testdata/notifications_tap_routing_corpus.json"),
      let root = try JSONSerialization.jsonObject(with: data) as? [String: Any],
      let allowedRoutes = root["allowed_routes"] as? [String],
      let cases = root["cases"] as? [[String: Any]]
    else {
      XCTFail("Could not load notifications_tap_routing_corpus.json from runfiles")
      return
    }
    XCTAssertFalse(cases.isEmpty)

    let store = StateStore()
    for entry in cases {
      let caseId = (entry["id"] as? String) ?? "<unnamed>"
      if (entry["reset_deduper"] as? Bool) == true {
        store.resetNotificationTapHistory()
      }
      let coldStart = (entry["cold_start"] as? Bool) ?? false
      let payloadJson: String
      if let rawStr = entry["payload"] as? String {
        payloadJson = rawStr
      } else if let obj = entry["payload"] {
        let encoded = try JSONSerialization.data(withJSONObject: obj, options: [])
        payloadJson = String(data: encoded, encoding: .utf8) ?? ""
      } else {
        payloadJson = ""
      }

      let outcome = store.evaluateNotificationTap(
        payloadJson: payloadJson,
        allowedRoutes: allowedRoutes,
        coldStart: coldStart
      )
      guard let expect = entry["expect"] as? [String: Any] else {
        XCTFail("Missing expect in \(caseId)")
        continue
      }
      XCTAssertEqual(outcome.decision, expect["decision"] as? String, "decision in \(caseId)")
      if let expRoute = expect["route"] as? String {
        XCTAssertEqual(outcome.route, expRoute, "route in \(caseId)")
      }
      if let expFull = expect["full_route"] as? String {
        XCTAssertEqual(outcome.fullRoute, expFull, "full_route in \(caseId)")
      }
      if let expTitle = expect["title"] as? String {
        XCTAssertEqual(outcome.title, expTitle, "title in \(caseId)")
      }
      if let expBody = expect["body"] as? String {
        XCTAssertEqual(outcome.body, expBody, "body in \(caseId)")
      }
      if let expChannel = expect["channel"] as? String {
        XCTAssertEqual(outcome.channel, expChannel, "channel in \(caseId)")
      }
      if let expParams = expect["params"] as? [String: String] {
        let decodedParams =
          (try? JSONSerialization.jsonObject(with: Data(outcome.paramsJson.utf8)))
          as? [String: String] ?? [:]
        XCTAssertEqual(decodedParams, expParams, "params in \(caseId)")
      }
    }
  }

  // MARK: - 2. Bundle Policy Decoding

  func testNotificationsPolicyFromBundleDefaultsOverridesAndDevHostClosed() {
    XCTAssertEqual(NotificationsPolicy.fromBundle(bundleBytes: Data()), .closed)
    XCTAssertEqual(NotificationsPolicy.fromBundle(bundleBytes: Data([0xFF, 0x00, 0x01])), .closed)

    // Convention-over-config bundle (`enabled: true` with empty endpoints -> v1 defaults).
    let defaultBundle = Self.encodeNotificationsBundle(
      devHost: false,
      enabled: true,
      registerEndpoint: "",
      unregisterEndpoint: "",
      foreground: "",
      channels: [],
      appRoutes: ["/", "/watch"]
    )
    let defaultPolicy = NotificationsPolicy.fromBundle(bundleBytes: defaultBundle)
    XCTAssertTrue(defaultPolicy.enabled)
    XCTAssertEqual(defaultPolicy.registerEndpoint, "/_aether/api/v1/push/register")
    XCTAssertEqual(defaultPolicy.unregisterEndpoint, "/_aether/api/v1/push/unregister")
    XCTAssertEqual(defaultPolicy.foreground, "banner")
    XCTAssertEqual(defaultPolicy.appRoutes, ["/", "/watch"])

    // Custom overrides bundle.
    let customBundle = Self.encodeNotificationsBundle(
      devHost: false,
      enabled: true,
      registerEndpoint: "https://push.example.com/v1/reg",
      unregisterEndpoint: "https://push.example.com/v1/unreg",
      foreground: "action",
      channels: [("uploads", "New uploads", "high", "Creator alerts")],
      appRoutes: ["/watch/[id]"]
    )
    let customPolicy = NotificationsPolicy.fromBundle(bundleBytes: customBundle)
    XCTAssertTrue(customPolicy.enabled)
    XCTAssertEqual(customPolicy.registerEndpoint, "https://push.example.com/v1/reg")
    XCTAssertEqual(customPolicy.unregisterEndpoint, "https://push.example.com/v1/unreg")
    XCTAssertEqual(customPolicy.foreground, "action")
    XCTAssertEqual(
      customPolicy.channels,
      [
        NotificationsChannelConfig(
          id: "uploads", name: "New uploads", importance: "high", description: "Creator alerts")
      ]
    )
    XCTAssertEqual(customPolicy.appRoutes, ["/watch/[id]"])

    // Developer host (`APP_KIND_DEV_HOST = 1`) is always closed even if `notifications.enabled`.
    let devHostBundle = Self.encodeNotificationsBundle(
      devHost: true,
      enabled: true,
      registerEndpoint: "",
      unregisterEndpoint: "",
      foreground: "action",
      channels: [],
      appRoutes: ["/"]
    )
    XCTAssertEqual(NotificationsPolicy.fromBundle(bundleBytes: devHostBundle), .closed)
  }

  // MARK: - 3. Command Guards & Permission Flows (`default`, `denied`, `provisional`, `granted`)

  func testCommandDispatchGuardsUntrustedForeignSessionGestureAndPermissions() async {
    let center = FakeNotificationCenter(status: "default")
    Notifications.shared.notificationCenter = center
    let store = StateStore()
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, appRoutes: ["/"]),
      stateStore: store
    )

    let cmd = Self.makeNotificationsCommand(
      op: .notificationsOpRequestPermission,
      onSuccessKey: "perm_ok",
      onErrorKey: "perm_err"
    )

    // 1. Untrusted route refuses silently.
    handleProtoCommand(
      cmd,
      stateStore: store,
      navigationListener: nil,
      trust: .untrusted(route: "/untrusted", allowedRpc: [])
    )
    XCTAssertEqual(center.promptCount, 0)
    XCTAssertNil(store.getState(key: "perm_err"))
    XCTAssertNil(store.getState(key: "perm_ok"))

    // 2. Foreign origin session inside a developer host (`sessionOrigin != nil`) refuses silently.
    handleProtoCommand(
      cmd,
      stateStore: store,
      navigationListener: nil,
      trust: RouteTrust(isTrusted: true, sessionOrigin: "https://other.example")
    )
    XCTAssertEqual(center.promptCount, 0)
    XCTAssertNil(store.getState(key: "perm_err"))

    // 3. Trusted route without user gesture fails immediately with `user_activation_required`.
    handleProtoCommand(cmd, stateStore: store, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(center.promptCount, 0)
    XCTAssertEqual(store.getState(key: "perm_err"), "user_activation_required")

    // 4. Denied permission updates `sys.notifications.permission` and fires `onError("denied")`.
    center.setNextPrompt(granted: false, newStatus: "denied")
    UserActivation.shared.notifyGesture(for: store)
    handleProtoCommand(cmd, stateStore: store, navigationListener: nil, trust: .hostOwned)
    await Self.waitUntil { store.getState(key: "sys.notifications.permission") == "denied" }
    XCTAssertEqual(center.promptCount, 1)
    XCTAssertEqual(store.getState(key: "perm_err"), "denied")

    // 5. Provisional iOS authorization succeeds (`onSuccess`) and publishes `"provisional"`.
    center.setNextPrompt(granted: true, newStatus: "provisional")
    UserActivation.shared.notifyGesture(for: store)
    handleProtoCommand(cmd, stateStore: store, navigationListener: nil, trust: .hostOwned)
    await Self.waitUntil { store.getState(key: "perm_ok") == "ok" }
    XCTAssertEqual(store.getState(key: "sys.notifications.permission"), "provisional")

    // 6. Full `.authorized` / `.ephemeral` maps to `"granted"`.
    XCTAssertEqual(SystemNotificationCenterAdapter.mapStatus(.authorized), "granted")
    #if os(iOS)
      XCTAssertEqual(SystemNotificationCenterAdapter.mapStatus(.ephemeral), "granted")
    #endif
    XCTAssertEqual(SystemNotificationCenterAdapter.mapStatus(.provisional), "provisional")
    XCTAssertEqual(SystemNotificationCenterAdapter.mapStatus(.denied), "denied")
    XCTAssertEqual(SystemNotificationCenterAdapter.mapStatus(.notDetermined), "default")
  }

  // MARK: - 4. Authenticated REGISTER & UNREGISTER + 401 Token Refresh

  func testRegisterAndUnregisterCarryAuthAndHandleUnauthenticatedAnd401Refresh() async throws {
    let center = FakeNotificationCenter(status: "provisional")
    let transport = FakePushTransport(
      token: PushToken(token: "apns_hex_token_1", platform: "ios", transport: "apns"))
    let recorder = PushRequestRecorder()
    PlatformAdapters.shared.pushTransport = transport
    Notifications.shared.notificationCenter = center
    Notifications.shared.sendRequest = { req in recorder.send(req) }

    let alice = AuthAccountInfo(id: "u_alice", displayName: "Alice")
    let authProvider = MultiAccountBearerProvider(
      initialAccount: nil,
      accounts: [alice],
      tokens: ["u_alice": "stale_tok"],
      refreshedTokens: ["u_alice": "fresh_tok"]
    )
    Auth.shared.policy = ClientAuthPolicy(enabled: true, mode: .bearer, origins: [])
    Auth.shared.provider = authProvider

    let store = StateStore()
    Auth.shared.bindStateStore(store)
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, appRoutes: ["/"]),
      stateStore: store,
      appVersion: "2.4.0"
    )

    // Signed-out REGISTER fails with `"unauthenticated"` without making any HTTP request.
    let unauthErr = await Notifications.shared.execute(
      op: .register, stateStore: store, layoutCache: nil)
    XCTAssertEqual(unauthErr, "unauthenticated")
    XCTAssertTrue(recorder.requests.isEmpty)
    XCTAssertEqual(store.getState(key: "sys.notifications.registered"), "false")

    // Sign Alice in; simulate 401 on first attempt -> refresh -> 200 on retry.
    authProvider.setAccount(alice)
    recorder.enqueueStatuses([401, 200])
    let regErr = await Notifications.shared.execute(
      op: .register, stateStore: store, layoutCache: nil)
    XCTAssertNil(regErr)
    XCTAssertEqual(store.getState(key: "sys.notifications.registered"), "true")
    XCTAssertEqual(recorder.requests.count, 2)
    XCTAssertEqual(
      recorder.requests[0].url, "https://app.example.com/_aether/api/v1/push/register")
    XCTAssertEqual(recorder.requests[0].authorization, "Bearer stale_tok")
    XCTAssertEqual(recorder.requests[1].authorization, "Bearer fresh_tok")

    let parsedBody =
      try JSONSerialization.jsonObject(with: Data(recorder.requests[1].bodyJson.utf8))
      as? [String: String]
    XCTAssertEqual(
      parsedBody,
      [
        "appVersion": "2.4.0",
        "locale": "fr-FR",
        "platform": "ios",
        "token": "apns_hex_token_1",
        "transport": "apns",
      ]
    )

    // UNREGISTER sends the refreshed bearer token and clears `sys.notifications.registered`.
    recorder.clear()
    let unregErr = await Notifications.shared.execute(
      op: .unregister, stateStore: store, layoutCache: nil)
    XCTAssertNil(unregErr)
    XCTAssertEqual(store.getState(key: "sys.notifications.registered"), "false")
    XCTAssertEqual(recorder.requests.count, 1)
    XCTAssertEqual(
      recorder.requests[0].url, "https://app.example.com/_aether/api/v1/push/unregister")
    XCTAssertEqual(recorder.requests[0].authorization, "Bearer fresh_tok")
  }

  // MARK: - 5. Built-in APNs Transport (`Data` -> lowercase hex, failure, & rotation)

  func testApnsPushTransportHexEncodingFailureAndTokenRotation() async {
    let center = FakeNotificationCenter(status: "granted")
    let recorder = PushRequestRecorder()
    PlatformAdapters.shared.pushTransport = ApnsPushTransport.shared
    Notifications.shared.notificationCenter = center
    Notifications.shared.sendRequest = { req in recorder.send(req) }

    let store = StateStore()
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, appRoutes: ["/"]),
      stateStore: store,
      appVersion: "1.0.0"
    )

    // 1. APNs failure resumes `fetchToken()` with `nil` -> `"unavailable"`.
    ApnsPushTransport.shared.requestRemoteNotifications = {
      AetherAppDelegate.didFailToRegister(error: URLError(.cannotConnectToHost))
    }
    let failErr = await Notifications.shared.execute(
      op: .register, stateStore: store, layoutCache: nil)
    XCTAssertEqual(failErr, "unavailable")
    XCTAssertTrue(recorder.requests.isEmpty)

    // 2. APNs success hex-encodes raw `Data` bytes in lowercase and registers.
    ApnsPushTransport.shared.requestRemoteNotifications = {
      AetherAppDelegate.didRegister(deviceToken: Data([0x00, 0xAB, 0xCD, 0xFF]))
    }
    let regErr = await Notifications.shared.execute(
      op: .register, stateStore: store, layoutCache: nil)
    XCTAssertNil(regErr)
    XCTAssertEqual(recorder.requests.count, 1)
    XCTAssertTrue(recorder.requests[0].bodyJson.contains("\"token\":\"00abcdff\""))
    XCTAssertTrue(recorder.requests[0].bodyJson.contains("\"transport\":\"apns\""))

    // 3. Out-of-band APNs token rotation automatically re-registers the new token; identical token
    //    redelivery is a no-op.
    AetherAppDelegate.didRegister(deviceToken: Data([0x00, 0xAB, 0xCD, 0xFF]))
    await Notifications.shared.flushLifecycleTasksForTesting()
    XCTAssertEqual(recorder.requests.count, 1)

    AetherAppDelegate.didRegister(deviceToken: Data([0x11, 0x22, 0x33, 0x44]))
    await Notifications.shared.flushLifecycleTasksForTesting()
    XCTAssertEqual(recorder.requests.count, 2)
    XCTAssertTrue(recorder.requests[1].bodyJson.contains("\"token\":\"11223344\""))
  }

  // MARK: - 6. Account Switch (`Alice -> Bob`) & Re-Bind Idempotency

  func testAccountSwitchUnregistersOutgoingBearerBeforeRegisteringIncomingAndRebindIsIdempotent()
    async
  {
    let center = FakeNotificationCenter(status: "granted")
    let transport = FakePushTransport(token: PushToken(token: "shared_device_apns_tok"))
    let recorder = PushRequestRecorder()
    PlatformAdapters.shared.pushTransport = transport
    Notifications.shared.notificationCenter = center
    Notifications.shared.sendRequest = { req in recorder.send(req) }

    let alice = AuthAccountInfo(id: "alice", displayName: "Alice")
    let bob = AuthAccountInfo(id: "bob", displayName: "Bob")
    let authProvider = MultiAccountBearerProvider(
      initialAccount: alice,
      accounts: [alice, bob],
      tokens: ["alice": "tok_alice", "bob": "tok_bob"]
    )
    Auth.shared.policy = ClientAuthPolicy(enabled: true, mode: .bearer, origins: [])
    Auth.shared.provider = authProvider

    let store = StateStore()
    Auth.shared.bindStateStore(store)
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, appRoutes: ["/", "/watch"]),
      stateStore: store,
      appVersion: "3.0.0"
    )

    let regErr = await Notifications.shared.execute(
      op: .register, stateStore: store, layoutCache: nil)
    XCTAssertNil(regErr)
    XCTAssertEqual(recorder.requests.count, 1)
    XCTAssertEqual(recorder.requests[0].authorization, "Bearer tok_alice")

    // Record a notification tap for Alice so we can verify account switch resets tap dedup history.
    let tapPayload = #"{"aether":{"id":"n_shared","route":"/watch","params":{"v":"1"}}}"#
    XCTAssertEqual(
      store.evaluateNotificationTap(
        payloadJson: tapPayload, allowedRoutes: ["/watch"], coldStart: false
      ).decision,
      "warm_navigate"
    )
    XCTAssertEqual(
      store.evaluateNotificationTap(
        payloadJson: tapPayload, allowedRoutes: ["/watch"], coldStart: false
      ).decision,
      "ignored_duplicate"
    )

    // Unbinding and re-binding a fresh `StateStore` while Alice is still signed in must NOT send a
    // redundant HTTP POST.
    recorder.clear()
    Notifications.shared.unbind(stateStore: store)
    let reboundStore = StateStore()
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, appRoutes: ["/", "/watch"]),
      stateStore: reboundStore,
      appVersion: "3.0.0"
    )
    Auth.shared.bindStateStore(reboundStore)
    await Notifications.shared.flushLifecycleTasksForTesting()
    XCTAssertTrue(recorder.requests.isEmpty)
    XCTAssertEqual(reboundStore.getState(key: "sys.notifications.registered"), "true")

    // Switch account `Alice -> Bob` via `COMMAND_TYPE_AUTH` (`SWITCH_ACCOUNT`):
    // 1. Unregisters under Alice's bearer token FIRST,
    // 2. Resets tap deduplication history,
    // 3. Re-registers under Bob's bearer token!
    var authParams = Aetherux_Protocol_AuthParams()
    authParams.op = .authOpSwitchAccount
    authParams.accountID = "bob"
    var switchCmd = Aetherux_Protocol_Command()
    switchCmd.type = .auth
    switchCmd.authParams = authParams
    UserActivation.shared.notifyGesture(for: reboundStore)
    handleProtoCommand(
      ClientCommand(switchCmd),
      stateStore: reboundStore,
      navigationListener: nil,
      trust: .hostOwned
    )
    await Self.waitUntil { reboundStore.getState(key: "sys.auth.account.id") == "bob" }
    await Notifications.shared.flushLifecycleTasksForTesting()

    XCTAssertEqual(recorder.requests.count, 2)
    XCTAssertEqual(
      recorder.requests[0].url, "https://app.example.com/_aether/api/v1/push/unregister")
    XCTAssertEqual(recorder.requests[0].authorization, "Bearer tok_alice")
    XCTAssertEqual(
      recorder.requests[1].url, "https://app.example.com/_aether/api/v1/push/register")
    XCTAssertEqual(recorder.requests[1].authorization, "Bearer tok_bob")
    XCTAssertEqual(reboundStore.getState(key: "sys.notifications.registered"), "true")

    // Verify tap deduplicator was cleared on `reboundStore` during account transition.
    XCTAssertEqual(
      reboundStore.evaluateNotificationTap(
        payloadJson: tapPayload, allowedRoutes: ["/watch"], coldStart: false
      ).decision,
      "warm_navigate"
    )
  }

  // MARK: - 7. Foreground `willPresent` (`banner` vs `action` + `$event` + foreign route clearing)

  func testForegroundWillPresentActionDispatchesRootOnNotificationAndSanitizesForeignRoute()
    throws
  {
    let store = StateStore()
    let vs = UiViewportState()
    RouteTrustRegistry.shared.register(.hostOwned, for: store)
    ViewportRegistry.shared.register(vs, for: store)
    defer {
      ViewportRegistry.shared.unregister(vs, for: store)
      RouteTrustRegistry.shared.unregister(store)
    }

    // Build a screen whose root `onNotification` writes
    // `$event.id + "|" + $event.route + "|" + $event.params.v + "|" + $event.title + "|" + $event.body`
    // into `notif_summary`.
    let summaryExpr = Self.concatStrings([
      Self.eventField("id"),
      Self.constString("|"),
      Self.eventField("route"),
      Self.constString("|"),
      Self.selectField(Self.eventField("params"), "v"),
      Self.constString("|"),
      Self.eventField("title"),
      Self.constString("|"),
      Self.eventField("body"),
    ])
    var setSummary = Aetherux_Protocol_SetStateParams()
    setSummary.key = "notif_summary"
    setSummary.valueExpr = summaryExpr
    var setCmd = Aetherux_Protocol_Command()
    setCmd.type = .setState
    setCmd.setStateParams = setSummary
    var onNotif = Aetherux_Protocol_Action()
    onNotif.trigger = "onNotification"
    onNotif.commands = [setCmd]
    var rootNode = Aetherux_Protocol_UINode()
    rootNode.id = "root_screen"
    rootNode.type = .stack
    rootNode.actions = [onNotif]

    try applySerializedLayout(
      bytes: TestLinker.link(root: rootNode), viewportState: vs, stateStore: store)

    // 1. `"banner"` mode returns `[.banner, .list, .sound]` and does not run `onNotification`.
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, foreground: "banner", appRoutes: ["/watch"]),
      stateStore: store,
      viewportState: vs
    )
    let validUserInfo: [AnyHashable: Any] = [
      "aps": ["alert": ["title": "Live stream", "body": "Starting now"]],
      "aether": ["id": "n_500", "route": "/watch", "params": ["v": "abc123"]],
    ]
    XCTAssertEqual(
      Notifications.shared.willPresent(userInfo: validUserInfo),
      [.banner, .list, .sound]
    )
    XCTAssertNil(store.getState(key: "notif_summary"))

    // 2. `"action"` mode leaves non-Aether notifications untouched (`[.banner, .list, .sound]`).
    Notifications.shared.configure(
      policy: NotificationsPolicy(enabled: true, foreground: "action", appRoutes: ["/watch"]),
      stateStore: store,
      viewportState: vs
    )
    let localUserInfo: [AnyHashable: Any] = [
      "aps": ["alert": ["title": "Reminder", "body": "Local timer"]]
    ]
    XCTAssertEqual(
      Notifications.shared.willPresent(userInfo: localUserInfo),
      [.banner, .list, .sound]
    )
    XCTAssertNil(store.getState(key: "notif_summary"))

    // 3. `"action"` mode suppresses the OS banner (`[]`) and dispatches root `onNotification`
    //    with `$event = {id, route, params, title, body}`.
    XCTAssertEqual(Notifications.shared.willPresent(userInfo: validUserInfo), [])
    XCTAssertEqual(
      store.getState(key: "notif_summary"),
      "n_500|/watch|abc123|Live stream|Starting now"
    )

    // 4. Foreign / unlisted route in `"action"` mode suppresses the banner (`[]`) and clears
    //    `$event.route` (`""`) and `$event.params` (`null`).
    let foreignUserInfo: [AnyHashable: Any] = [
      "aps": ["alert": ["title": "Alert", "body": "Notice"]],
      "aether": ["id": "n_501", "route": "/admin/secret", "params": ["v": "forbidden"]],
    ]
    XCTAssertEqual(Notifications.shared.willPresent(userInfo: foreignUserInfo), [])
    XCTAssertEqual(
      store.getState(key: "notif_summary"),
      "n_501||null|Alert|Notice"
    )
  }

  // MARK: - 8. Warm Tap Navigation, Duplicate Suppression & Cold-Start Launch Routing

  func testWarmTapNavigatesSuppressesDuplicatesAndColdStartLaunchOptionsAndDeferredDidReceive() {
    let navSpy = NavSpy()
    let store = StateStore()
    let policy = NotificationsPolicy(
      enabled: true,
      appRoutes: ["/", "/watch", "/channel/:handle"]
    )
    Notifications.shared.configure(
      policy: policy,
      stateStore: store,
      navigationListener: navSpy
    )

    // Warm tap navigates to `/watch?v=abc123`.
    let warmUserInfo: [AnyHashable: Any] = [
      "aether": ["id": "n_700", "route": "/watch", "params": ["v": "abc123"]],
      "nonJsonExtra": Date(),
    ]
    let firstTap = Notifications.shared.handleNotificationTap(userInfo: warmUserInfo)
    XCTAssertEqual(firstTap?.decision, "warm_navigate")
    XCTAssertEqual(navSpy.urls, ["/watch?v=abc123"])

    // Duplicate tap on `n_700` is ignored.
    let secondTap = Notifications.shared.handleNotificationTap(userInfo: warmUserInfo)
    XCTAssertEqual(secondTap?.decision, "ignored_duplicate")
    XCTAssertEqual(navSpy.urls, ["/watch?v=abc123"])

    // Foreign external URL tap is ignored.
    let foreignTap = Notifications.shared.handleNotificationTap(userInfo: [
      "aether": ["id": "n_701", "route": "https://evil.example/phish"]
    ])
    XCTAssertEqual(foreignTap?.decision, "ignored_route")
    XCTAssertEqual(navSpy.urls, ["/watch?v=abc123"])

    // Cold-start launch notification resolves initial route and seeds deduper.
    let coldStore = StateStore()
    #if canImport(UIKit)
      let launchOptions: [UIApplication.LaunchOptionsKey: Any] = [
        .remoteNotification: [
          "aether": ["id": "n_702", "route": "/watch", "params": ["v": "cold99"]]
        ]
      ]
      let initial = AetherAppDelegate.initialRoute(
        fromLaunchOptions: launchOptions,
        stateStore: coldStore,
        policy: policy
      )
    #elseif canImport(AppKit)
      let launchUserInfo: [AnyHashable: Any] = [
        NSApplication.launchUserNotificationUserInfoKey: [
          "aether": ["id": "n_702", "route": "/watch", "params": ["v": "cold99"]]
        ]
      ]
      let initial = AetherAppDelegate.initialRoute(
        fromLaunchUserInfo: launchUserInfo,
        stateStore: coldStore,
        policy: policy
      )
    #endif
    XCTAssertEqual(initial, "/watch?v=cold99")
    // Subsequent `didReceive` for the same cold-start notification id is ignored!
    let duplicateAfterCold = Notifications.shared.handleNotificationTap(
      userInfo: ["aether": ["id": "n_702", "route": "/watch", "params": ["v": "cold99"]]],
      stateStore: coldStore,
      navigationListener: navSpy
    )
    XCTAssertEqual(duplicateAfterCold?.decision, "ignored_duplicate")

    // Deferred cold-start `didReceive` arriving BEFORE `configure(...)` is held and resolved by
    // `consumeInitialRoute()`.
    Notifications.shared.resetForTesting()
    let deferredOutcome = Notifications.shared.handleNotificationTap(userInfo: [
      "aether": ["id": "n_703", "route": "/channel/ada"]
    ])
    XCTAssertEqual(deferredOutcome?.decision, "cold_start_deferred")
    let deferredStore = StateStore()
    Notifications.shared.configure(policy: policy, stateStore: deferredStore)
    XCTAssertEqual(
      Notifications.shared.consumeInitialRoute(stateStore: deferredStore),
      "/channel/ada"
    )
    XCTAssertNil(Notifications.shared.consumeInitialRoute(stateStore: deferredStore))
  }

  // MARK: - Test Helpers

  private static func loadRunfile(_ suffix: String) -> Data? {
    guard let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"],
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
    else { return nil }
    while let element = enumerator.nextObject() as? String {
      if element.hasSuffix(suffix) {
        return try? Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
      }
    }
    return nil
  }

  private static func waitUntil(
    timeoutSeconds: TimeInterval = 3.0,
    condition: @escaping @MainActor () -> Bool
  ) async {
    let deadline = Date().addingTimeInterval(timeoutSeconds)
    while !condition() && Date() < deadline {
      try? await Task.sleep(nanoseconds: 10_000_000)
    }
  }

  private static func makeNotificationsCommand(
    op: Aetherux_Protocol_NotificationsParams.Op,
    onSuccessKey: String,
    onErrorKey: String
  ) -> ClientCommand {
    var okSet = Aetherux_Protocol_SetStateParams()
    okSet.key = onSuccessKey
    var okVal = Aetherux_Protocol_LiteralValue()
    okVal.stringValue = "ok"
    okSet.value = okVal
    var okCmd = Aetherux_Protocol_Command()
    okCmd.type = .setState
    okCmd.setStateParams = okSet

    var errSet = Aetherux_Protocol_SetStateParams()
    errSet.key = onErrorKey
    errSet.valueExpr = eventField("error")
    var errCmd = Aetherux_Protocol_Command()
    errCmd.type = .setState
    errCmd.setStateParams = errSet

    var notifParams = Aetherux_Protocol_NotificationsParams()
    notifParams.op = op
    notifParams.onSuccess = [okCmd]
    notifParams.onError = [errCmd]

    var cmd = Aetherux_Protocol_Command()
    cmd.type = .notifications
    cmd.notificationsParams = notifParams
    return ClientCommand(cmd)
  }

  private static func constString(_ value: String) -> Google_Api_Expr_V1alpha1_Expr {
    var c = Google_Api_Expr_V1alpha1_Constant()
    c.stringValue = value
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.constExpr = c
    return e
  }

  private static func ident(_ name: String) -> Google_Api_Expr_V1alpha1_Expr {
    var id = Google_Api_Expr_V1alpha1_Expr.Ident()
    id.name = name
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.identExpr = id
    return e
  }

  private static func selectField(
    _ operand: Google_Api_Expr_V1alpha1_Expr, _ field: String
  ) -> Google_Api_Expr_V1alpha1_Expr {
    var sel = Google_Api_Expr_V1alpha1_Expr.Select()
    sel.operand = operand
    sel.field = field
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.selectExpr = sel
    return e
  }

  private static func eventField(_ field: String) -> Google_Api_Expr_V1alpha1_Expr {
    selectField(ident("$event"), field)
  }

  private static func concatStrings(
    _ parts: [Google_Api_Expr_V1alpha1_Expr]
  ) -> Google_Api_Expr_V1alpha1_Expr {
    guard var acc = parts.first else { return constString("") }
    for part in parts.dropFirst() {
      var call = Google_Api_Expr_V1alpha1_Expr.Call()
      call.function = "_+_"
      call.args = [acc, part]
      var next = Google_Api_Expr_V1alpha1_Expr()
      next.callExpr = call
      acc = next
    }
    return acc
  }

  /// Encodes a minimal `ProtoRepositoryBundle` (`app_policy = 12` -> `notifications = 7`) using raw
  /// protobuf wire tags so `NotificationsPolicy.fromBundle(bundleBytes:)` is tested end-to-end.
  private static func encodeNotificationsBundle(
    devHost: Bool,
    enabled: Bool,
    registerEndpoint: String,
    unregisterEndpoint: String,
    foreground: String,
    channels: [(id: String, name: String, importance: String, description: String)],
    appRoutes: [String]
  ) -> Data {
    func putVarint(_ out: inout Data, _ v: UInt64) {
      var x = v
      while x >= 0x80 {
        out.append(UInt8(x & 0x7F) | 0x80)
        x >>= 7
      }
      out.append(UInt8(x))
    }
    func putBool(_ out: inout Data, field: Int, _ val: Bool) {
      guard val else { return }
      putVarint(&out, UInt64((field << 3) | 0))
      putVarint(&out, 1)
    }
    func putBytes(_ out: inout Data, field: Int, _ bytes: Data) {
      putVarint(&out, UInt64((field << 3) | 2))
      putVarint(&out, UInt64(bytes.count))
      out.append(bytes)
    }
    func putString(_ out: inout Data, field: Int, _ str: String) {
      guard !str.isEmpty else { return }
      putBytes(&out, field: field, Data(str.utf8))
    }

    var notif = Data()
    putBool(&notif, field: 1, enabled)
    putString(&notif, field: 2, registerEndpoint)
    putString(&notif, field: 3, unregisterEndpoint)
    putString(&notif, field: 4, foreground)
    for ch in channels {
      var chData = Data()
      putString(&chData, field: 1, ch.id)
      putString(&chData, field: 2, ch.name)
      putString(&chData, field: 3, ch.importance)
      putString(&chData, field: 4, ch.description)
      putBytes(&notif, field: 6, chData)
    }
    for route in appRoutes {
      putString(&notif, field: 8, route)
    }

    var appPolicy = Data()
    if devHost {
      putVarint(&appPolicy, UInt64((1 << 3) | 0))
      putVarint(&appPolicy, 1)
    }
    putBytes(&appPolicy, field: 7, notif)

    var bundle = Data()
    putBytes(&bundle, field: 12, appPolicy)
    return bundle
  }
}
