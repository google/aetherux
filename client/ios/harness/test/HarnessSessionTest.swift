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
import aether_devtools

@testable import AetherUXHarness
@testable import AetherUXSdk

/// Plays scripted responses for every request a test model makes: layouts and the dev-server
/// stream. Records requests, and which streams were stopped, so tests can see what the harness
/// asked for without a network.
final class HarnessStubProtocol: URLProtocol, @unchecked Sendable {
  struct Response {
    var status = 200
    var headers: [String: String] = [:]
    var body = Data()
    /// `false` keeps the response open (a live event stream) until the task is cancelled.
    var finish = true
  }

  private static let lock = NSLock()
  // Guarded by `lock`.
  nonisolated(unsafe) private static var handler: ((URLRequest) -> Response)?
  nonisolated(unsafe) private static var requests: [URLRequest] = []
  nonisolated(unsafe) private static var stopped: [URL] = []
  nonisolated(unsafe) private static var openStreams: [HarnessStubProtocol] = []

  static func install(_ handler: @escaping (URLRequest) -> Response) {
    lock.withLock {
      Self.handler = handler
      requests = []
      stopped = []
      openStreams = []
    }
  }

  static func reset() {
    lock.withLock {
      handler = nil
      requests = []
      stopped = []
      openStreams = []
    }
  }

  /// Sends `events` on every stream still open, so a test decides when the server speaks.
  static func send(_ events: String) {
    let streams = lock.withLock { openStreams }
    for stream in streams {
      stream.client?.urlProtocol(stream, didLoad: Data(events.utf8))
    }
  }

  static var recorded: [URLRequest] { lock.withLock { requests } }
  static var stoppedURLs: [URL] { lock.withLock { stopped } }
  static var openStreamCount: Int { lock.withLock { openStreams.count } }

  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

  override func startLoading() {
    let handler = Self.lock.withLock { () -> ((URLRequest) -> Response)? in
      Self.requests.append(request)
      return Self.handler
    }
    guard let handler, let url = request.url else {
      client?.urlProtocol(self, didFailWithError: URLError(.cancelled))
      return
    }
    let scripted = handler(request)
    let response = HTTPURLResponse(
      url: url, statusCode: scripted.status, httpVersion: nil, headerFields: scripted.headers)!
    client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
    if !scripted.body.isEmpty {
      client?.urlProtocol(self, didLoad: scripted.body)
    }
    if scripted.finish {
      client?.urlProtocolDidFinishLoading(self)
    } else {
      Self.lock.withLock { Self.openStreams.append(self) }
    }
  }

  override func stopLoading() {
    guard let url = request.url else { return }
    Self.lock.withLock {
      Self.stopped.append(url)
      Self.openStreams.removeAll { $0 === self }
    }
  }
}

/// Collects the answers a capability prompt delivers.
@MainActor
final class ConsentResults {
  var values: [Bool] = []
}

/// The developer host's sessions end to end through `HostModel`: the "Open <host>?"
/// confirmation and remembered choices, the untrusted ceiling, loopback auto-trust, capability
/// consent, `aether.devHost.resetOrigins`, and a session's own hot reload stream.
@MainActor
final class HarnessSessionTest: XCTestCase {
  private static let subscribePath = "/_aether/api/v1/subscribe"
  /// A state push as the server sends it: a default `message` event carrying a `dynamic_state`
  /// object, with one ordinary key and one sandbox key.
  private static let statePush =
    "data: {\"dynamic_state\":{\"greeting\":\"hi\",\"sandbox.n\":\"1\"}}\n\n"

  /// A one-box layout, linked the way the bundler links compiled screens.
  private static let layoutBytes: Data = {
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .box
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    var response = Aetherux_Protocol_LayoutResponse()
    // swiftlint:disable:next force_try
    response.visualTree = aetherDevLink(screen: try! screen.serializedData()) ?? Data()
    // swiftlint:disable:next force_try
    return try! response.serializedData()
  }()

  /// Serves layouts (claiming trust, which only a trusted session may believe) as a dev server
  /// does, with its identity (`X-Aether-Token`), and an open, silent event stream for every
  /// subscribe; tests speak on it with `HarnessStubProtocol.send`.
  private static func serve() -> (URLRequest) -> HarnessStubProtocol.Response {
    { request in
      if request.url?.path == subscribePath {
        return HarnessStubProtocol.Response(
          headers: ["Content-Type": "text/event-stream"], finish: false)
      }
      return HarnessStubProtocol.Response(
        headers: [
          "Content-Type": "application/x-protobuf", "X-Aether-Trust": "1",
          "X-Aether-Token": "test-dev-server",
        ],
        body: layoutBytes)
    }
  }

  private var restore: [() -> Void] = []

  /// A model with its own remembered-choices suite and the stub transport, and the process-wide
  /// settings it touches saved for `finish()`. XCTest's `setUp` is not main-actor isolated, so
  /// each test calls this instead.
  private func makeModel(devMode: Bool = false) -> HostModel {
    let environment = RuntimeEnv.shared
    let savedBase = environment.baseURL
    let savedDevMode = environment.isDevMode
    let savedPolicy = environment.appPolicy
    environment.isDevMode = devMode
    HarnessStubProtocol.install(Self.serve())
    let choices = OriginChoices(suiteName: "aether_harness_test_\(UUID().uuidString)")
    choices.clear()
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [HarnessStubProtocol.self]
    let model = HostModel(originChoices: choices, urlSessionConfiguration: configuration)
    if let provider = StorageProvider(databasePath: ":memory:") {
      try? model.layoutCache.initialize(
        storageProvider: provider, maxGlobalBytes: 10_485_760, maxNamespaceBytes: nil,
        writeMode: nil)
    }
    restore.append {
      model.closeSession()
      choices.clear()
      HostFunctionRegistry.shared.unregister("aether.devHost.resetOrigins")
      environment.capabilityConsent = nil
      environment.appPolicy = savedPolicy
      environment.isDevMode = savedDevMode
      environment.baseURL = savedBase
      HarnessStubProtocol.reset()
    }
    return model
  }

  private func finish() {
    restore.reversed().forEach { $0() }
    restore.removeAll()
  }

  /// Runs the main run loop until `condition` holds or `timeout` passes.
  private func spin(
    _ what: String, timeout: TimeInterval = 10, until condition: () -> Bool,
    file: StaticString = #filePath, line: UInt = #line
  ) {
    let deadline = Date().addingTimeInterval(timeout)
    while !condition() && Date() < deadline {
      RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }
    XCTAssertTrue(condition(), "timed out waiting for \(what)", file: file, line: line)
  }

  private func layoutRequests(to origin: String, path: String) -> [URLRequest] {
    HarnessStubProtocol.recorded.filter { request in
      guard let url = request.url, url.path == path else { return false }
      return aetherOrigin(of: url) == origin
    }
  }

  // MARK: - Confirmation and remembered choice

  func testForeignOriginAsksFirstAndRemembersTheAnswer() {
    defer { finish() }
    let model = makeModel()
    let origin = "http://192.168.1.20:3000"
    let url = "\(origin)/app"

    model.requestOpen(url: url)
    XCTAssertEqual(model.pendingOpen, PendingOriginOpen(url: url, origin: origin))
    XCTAssertNil(model.session, "nothing opens before the developer answers")

    // Cancel: no session, nothing remembered.
    model.answerOpen(trusted: nil)
    XCTAssertNil(model.pendingOpen)
    XCTAssertNil(model.session)
    XCTAssertNil(model.originChoices.trust(origin))

    // Trusted: remembered, and the session opens.
    model.requestOpen(url: url)
    XCTAssertNotNil(model.pendingOpen)
    model.answerOpen(trusted: true)
    XCTAssertEqual(model.originChoices.trust(origin), true)
    XCTAssertEqual(model.session?.origin, origin)
    XCTAssertEqual(model.session?.trusted, true)

    // Next time the remembered answer opens it straight away.
    model.closeSession()
    XCTAssertNil(model.session)
    model.requestOpen(url: url)
    XCTAssertNil(model.pendingOpen)
    XCTAssertEqual(model.session?.origin, origin)
    XCTAssertEqual(model.session?.trusted, true)
  }

  // MARK: - Untrusted ceiling

  func testUntrustedSessionStaysUntrustedWhateverItsServerSays() throws {
    defer { finish() }
    let model = makeModel()
    let origin = "http://192.168.1.21:3000"
    model.requestOpen(url: "\(origin)/app")
    model.answerOpen(trusted: false)
    let session = try XCTUnwrap(model.session)
    XCTAssertFalse(session.trusted)

    // The server claims trust (`X-Aether-Trust: 1`); the developer's choice caps it.
    spin("the session's first layout") { session.viewportTrust.currentRoute == "\(origin)/app" }
    XCTAssertFalse(session.viewportTrust.isTrusted)
    XCTAssertEqual(session.viewportTrust.sessionOrigin, origin)
    XCTAssertFalse(layoutRequests(to: origin, path: "/app").isEmpty)
  }

  // MARK: - Loopback

  func testLoopbackOriginsOpenTrustedWithoutAsking() throws {
    defer { finish() }
    let model = makeModel()
    for origin in ["http://127.0.0.1:4000", "http://localhost:4000"] {
      model.requestOpen(url: "\(origin)/app")
      XCTAssertNil(model.pendingOpen, origin)
      let session = try XCTUnwrap(model.session, origin)
      XCTAssertEqual(session.origin, origin)
      XCTAssertTrue(session.trusted, origin)
      // A trusted session believes its own server's trust.
      spin("\(origin)'s first layout") { session.viewportTrust.isTrusted }
      XCTAssertEqual(session.viewportTrust.sessionOrigin, origin)
      model.closeSession()
    }
  }

  // MARK: - Capability consent

  func testCapabilityConsentIsAskedOncePerOriginAndCapability() throws {
    defer { finish() }
    let model = makeModel()
    model.installCapabilityConsent()
    let consent = try XCTUnwrap(RuntimeEnv.shared.capabilityConsent)
    let origin = "http://127.0.0.1:4100"
    model.requestOpen(url: "\(origin)/app")
    XCTAssertEqual(model.session?.origin, origin)

    let results = ConsentResults()
    consent(origin, Capability.camera) { results.values.append($0) }
    XCTAssertEqual(model.pendingConsents.count, 1)
    XCTAssertEqual(model.pendingConsents.first?.capability, Capability.camera)
    XCTAssertTrue(results.values.isEmpty, "nothing is decided before the developer answers")

    model.answerConsent(allowed: true)
    XCTAssertEqual(results.values, [true])
    XCTAssertTrue(model.pendingConsents.isEmpty)
    XCTAssertEqual(model.originChoices.consent(origin, capability: Capability.camera), true)

    // Remembered: answered at once, no prompt.
    consent(origin, Capability.camera) { results.values.append($0) }
    XCTAssertEqual(results.values, [true, true])
    XCTAssertTrue(model.pendingConsents.isEmpty)

    // A denial is remembered too.
    consent(origin, Capability.clipboardRead) { results.values.append($0) }
    model.answerConsent(allowed: false)
    consent(origin, Capability.clipboardRead) { results.values.append($0) }
    XCTAssertEqual(results.values, [true, true, false, false])
    XCTAssertTrue(model.pendingConsents.isEmpty)

    // Only the open session's origin can be granted anything.
    consent("http://192.168.1.99:3000", Capability.camera) { results.values.append($0) }
    XCTAssertEqual(results.values.last, false)
    XCTAssertTrue(model.pendingConsents.isEmpty)

    // Closing the session denies what it was still asking for.
    consent(origin, Capability.location) { results.values.append($0) }
    XCTAssertEqual(model.pendingConsents.count, 1)
    let countBeforeClose = results.values.count
    model.closeSession()
    XCTAssertTrue(model.pendingConsents.isEmpty)
    XCTAssertEqual(results.values.count, countBeforeClose + 1)
    XCTAssertEqual(results.values.last, false)
    XCTAssertNil(model.originChoices.consent(origin, capability: Capability.location))
  }

  // MARK: - aether.devHost.resetOrigins

  func testResetOriginsForgetsEveryChoiceAndClosesTheSession() {
    defer { finish() }
    let model = makeModel()
    model.appPolicy = ClientAppPolicy(devHost: true, externalAllow: ["*"], perOriginTrust: true)
    model.registerDevHostFunctions()
    let origin = "http://192.168.1.22:3000"
    model.requestOpen(url: "\(origin)/app")
    model.answerOpen(trusted: true)
    model.originChoices.setConsent(origin, capability: Capability.camera, allowed: true)
    XCTAssertNotNil(model.session)

    let call = HostFunctionCall(
      functionID: "aether.devHost.resetOrigins", instanceID: "", args: [:], payload: Data(),
      payloadType: "")
    _ = HostFunctionRegistry.shared.invoke(call, isTrusted: true)
    spin("the session to close") { model.session == nil }
    XCTAssertNil(model.originChoices.trust(origin))
    XCTAssertNil(model.originChoices.consent(origin, capability: Capability.camera))

    // Asked again next time.
    model.requestOpen(url: "\(origin)/app")
    XCTAssertNotNil(model.pendingOpen)
  }

  func testResetOriginsExistsOnlyInADeveloperHost() {
    defer { finish() }
    let model = makeModel()
    model.registerDevHostFunctions()
    let origin = "http://192.168.1.23:3000"
    model.originChoices.setTrust(origin, trusted: true)
    let call = HostFunctionCall(
      functionID: "aether.devHost.resetOrigins", instanceID: "", args: [:], payload: Data(),
      payloadType: "")
    _ = HostFunctionRegistry.shared.invoke(call, isTrusted: true)
    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
    XCTAssertEqual(model.originChoices.trust(origin), true, "an ordinary app has no such function")
  }

  // MARK: - Session hot reload (#4)

  func testSessionHotReloadsFromItsOwnOriginAndKeepsStateApart() throws {
    defer { finish() }
    let model = makeModel(devMode: true)
    let origin = "http://127.0.0.1:4200"
    model.requestOpen(url: "\(origin)/app")
    let session = try XCTUnwrap(model.session)
    spin("the session's first layout") { session.viewportTrust.isTrusted }

    // Its stream is against its own origin, not the host's server.
    spin("the session's stream") { HarnessStubProtocol.openStreamCount > 0 }
    let subscribe = try XCTUnwrap(layoutRequests(to: origin, path: Self.subscribePath).first)
    XCTAssertEqual(subscribe.url?.host, "127.0.0.1")
    XCTAssertEqual(subscribe.url?.port, 4200)

    // The server says hello, then reports a source edit.
    let firstViewport = session.viewportState
    HarnessStubProtocol.send(
      "event: connected\ndata: {}\n\n"
        + "event: file_changed\ndata: {\"path\":\"src/app.tsx\"}\n\n")

    // The edit reloads the session's route from its own server: a second layout request, then
    // a new viewport. The reload replaces the route's state (`resetRouteState`), so the state is
    // pushed only once it has applied; pushed with the edit, it raced the reload and was wiped.
    spin("the hot reload") { self.layoutRequests(to: origin, path: "/app").count >= 2 }
    spin("the reloaded layout") { session.viewportState !== firstViewport }
    HarnessStubProtocol.send(Self.statePush)

    // State lands in the session's store under the session's trust (trusted loopback), never in
    // the host's.
    spin("the pushed state") { session.stateStore.getState(key: "greeting") == "hi" }
    XCTAssertEqual(session.stateStore.getState(key: "sandbox.n"), "1")
    XCTAssertNil(model.stateStore.getState(key: "greeting"))
    XCTAssertNil(model.stateStore.getState(key: "sandbox.n"))

    // Closing the session stops its stream.
    model.closeSession()
    spin("the stream to stop") {
      HarnessStubProtocol.stoppedURLs.contains { $0.path == Self.subscribePath }
    }
  }

  func testUntrustedSessionStreamWritesOnlyItsSandbox() throws {
    defer { finish() }
    let model = makeModel(devMode: true)
    let origin = "http://192.168.1.24:3000"
    model.requestOpen(url: "\(origin)/app")
    model.answerOpen(trusted: false)
    let session = try XCTUnwrap(model.session)
    spin("the session's first layout") { session.viewportTrust.currentRoute == "\(origin)/app" }
    spin("the session's stream") { HarnessStubProtocol.openStreamCount > 0 }
    HarnessStubProtocol.send(Self.statePush)
    spin("the sandboxed write") { session.stateStore.getState(key: "sandbox.n") == "1" }
    XCTAssertNil(session.stateStore.getState(key: "greeting"), "an untrusted route's push")
    XCTAssertNil(model.stateStore.getState(key: "sandbox.n"))
  }

  /// A session is always another developer's dev server, so it hot reloads over plain http even
  /// when the host itself is a release build (not in dev mode).
  func testSessionStreamsEvenWhenTheHostIsAReleaseBuild() throws {
    defer { finish() }
    let model = makeModel(devMode: false)
    let origin = "http://127.0.0.1:4300"
    model.requestOpen(url: "\(origin)/app")
    let session = try XCTUnwrap(model.session)
    spin("the first layout") { session.viewportTrust.currentRoute == "\(origin)/app" }
    spin("the session's stream") { HarnessStubProtocol.openStreamCount > 0 }
    XCTAssertFalse(layoutRequests(to: origin, path: Self.subscribePath).isEmpty)
  }

  // MARK: - Open links

  func testOpenLinksUnwrapToTheDevServerTheyCarry() {
    let lan = "http://192.168.1.46:3000/app"
    let enc = "http%3A%2F%2F192.168.1.46%3A3000%2Fapp"
    XCTAssertEqual(
      unwrapOpenLink("https://aetherux.dev/open#url=\(enc)&t=abc"), "\(lan)?_aether_token=abc")
    XCTAssertEqual(unwrapOpenLink("https://AETHERUX.dev/open/?url=\(enc)"), lan)
    XCTAssertEqual(
      unwrapOpenLink("aetherux://open?url=\(enc)&t=a%20b"), "\(lan)?_aether_token=a%20b")
    XCTAssertEqual(unwrapOpenLink(" \(lan) "), lan)
    XCTAssertFalse(isOpenLink(lan))
    XCTAssertFalse(isOpenLink("https://aetherux.dev/opener#url=\(enc)"))
    XCTAssertFalse(isOpenLink("https://aetherux.dev.evil.test/open#url=\(enc)"))
    // An open link without a usable dev server URL is dropped.
    XCTAssertNil(unwrapOpenLink("https://aetherux.dev/open"))
    XCTAssertNil(unwrapOpenLink("aetherux://open?url=javascript%3Aalert(1)"))
    XCTAssertNil(unwrapOpenLink("aetherux://open?url=http%3A%2F%2F"))
  }

  /// The in-app scanner's `https://aetherux.dev/open#url=…&t=…` is unwrapped on the device: no
  /// request to aetherux.dev, the server it names is bound, and the first contact still asks.
  func testInAppOpenLinkIsUnwrappedLocallyAndStillAsks() throws {
    defer { finish() }
    let model = makeModel()
    let origin = "http://192.168.1.44:3000"
    model.requestOpen(
      url: "https://aetherux.dev/open#url=http%3A%2F%2F192.168.1.44%3A3000%2Fapp&t=server-l")
    XCTAssertEqual(model.pendingOpen, PendingOriginOpen(url: "\(origin)/app", origin: origin))
    XCTAssertEqual(model.originChoices.token(origin), "server-l")
    model.answerOpen(trusted: true)
    XCTAssertNotNil(model.session)
    XCTAssertFalse(
      HarnessStubProtocol.recorded.contains { $0.url?.host == "aetherux.dev" })
  }

  /// An open link the system delivers (a QR code scanned with the phone's camera) goes through
  /// the same prompt, which it never skips, even for a loopback origin; it waits for the app's
  /// policy, and only a developer host acts on it. Any other URL is ignored.
  func testSystemDeliveredOpenLinkAsksEvenForLoopbackAndOtherUrlsAreIgnored() throws {
    defer { finish() }
    let model = makeModel()
    model.appPolicy = ClientAppPolicy(devHost: true, externalAllow: ["*"], perOriginTrust: true)
    model.openLink("http://192.168.1.45:3000/app")
    XCTAssertNil(model.pendingOpen)
    XCTAssertNil(model.session)

    model.openLink("aetherux://open?url=http%3A%2F%2F127.0.0.1%3A4600%2Fapp")
    XCTAssertEqual(
      model.pendingOpen,
      PendingOriginOpen(url: "http://127.0.0.1:4600/app", origin: "http://127.0.0.1:4600"))
    XCTAssertNil(model.session)
  }

  // MARK: - Developer servers only

  /// A developer host opens apps under development only: a LAN origin its policy admits through
  /// `"*"` that answers without `X-Aether-Token` (a deployed server) is refused, nothing of it is
  /// shown or remembered, and the developer is told why. Loopback stays exempt.
  func testDeveloperHostRefusesAServerThatIsNotAnAetherDevServer() throws {
    defer { finish() }
    let model = makeModel()
    model.appPolicy = ClientAppPolicy(devHost: true, externalAllow: ["*"], perOriginTrust: true)
    HarnessStubProtocol.install { request in
      if request.url?.path == Self.subscribePath {
        return HarnessStubProtocol.Response(
          headers: ["Content-Type": "text/event-stream"], finish: false)
      }
      return HarnessStubProtocol.Response(
        headers: ["Content-Type": "application/x-protobuf", "X-Aether-Trust": "1"],
        body: Self.layoutBytes)
    }
    let origin = "http://192.168.1.50:3000"
    model.requestOpen(url: "\(origin)/app")
    model.answerOpen(trusted: true)
    let session = try XCTUnwrap(model.session)
    spin("the refusal") { session.errorMessage != nil }
    XCTAssertFalse(session.hasRoot)
    XCTAssertTrue(session.errorMessage?.contains("not an Aether dev server") == true)
    XCTAssertNil(model.originChoices.trust(origin))
    model.closeSession()

    let loopback = "http://127.0.0.1:4700"
    model.requestOpen(url: "\(loopback)/app")
    let local = try XCTUnwrap(model.session)
    spin("the loopback layout") { local.viewportTrust.isTrusted }
    XCTAssertNil(local.errorMessage)
  }

  /// A system-delivered open link cannot widen the policy: with `allow: ["local_network"]`, a link
  /// to a public origin is ignored (nothing asked, nothing bound), while one to a LAN dev server
  /// still asks.
  func testSystemDeliveredOpenLinkOutsideTheAllowListIsIgnored() {
    defer { finish() }
    let model = makeModel()
    model.appPolicy = ClientAppPolicy(
      devHost: true, externalAllow: ["local_network"], perOriginTrust: true)
    model.openLink("aetherux://open?url=https%3A%2F%2Fapps.example%2Fapp&t=abc")
    XCTAssertNil(model.pendingOpen)
    XCTAssertNil(model.session)
    XCTAssertNil(model.originChoices.token("https://apps.example:443"))

    model.openLink("aetherux://open?url=http%3A%2F%2F192.168.1.51%3A3000%2Fapp")
    XCTAssertEqual(
      model.pendingOpen,
      PendingOriginOpen(url: "http://192.168.1.51:3000/app", origin: "http://192.168.1.51:3000"))
  }

  // MARK: - Session network identity

  /// While a session is open the SDK's requests go through the session's own ephemeral network
  /// identity: never the host's cookies, and nothing of the session's left behind after.
  func testSessionHasItsOwnNetworkIdentity() throws {
    defer { finish() }
    let model = makeModel()
    XCTAssertNil(RuntimeEnv.shared.sessionURLSession)
    let hostBackend = try XCTUnwrap(URL(string: "https://api.host.example/"))
    let hostCookie = try XCTUnwrap(
      HTTPCookie(properties: [
        .domain: "api.host.example", .path: "/", .name: "host_session", .value: "secret",
      ]))
    HTTPCookieStorage.shared.setCookie(hostCookie)
    defer { HTTPCookieStorage.shared.deleteCookie(hostCookie) }

    model.requestOpen(url: "http://127.0.0.1:4400/app")
    let session = try XCTUnwrap(model.session)
    let network = try XCTUnwrap(RuntimeEnv.shared.sessionURLSession)
    XCTAssertTrue(network === session.network)
    XCTAssertTrue(network !== URLSession.shared)
    let jar = try XCTUnwrap(network.configuration.httpCookieStorage)
    XCTAssertTrue(jar !== HTTPCookieStorage.shared)
    XCTAssertTrue((jar.cookies(for: hostBackend) ?? []).isEmpty)

    model.closeSession()
    XCTAssertNil(RuntimeEnv.shared.sessionURLSession)
  }

  // MARK: - Per-origin persistent storage (#3)

  func testPerOriginPersistentStorageSurvivesReopenStaysIsolatedAndIsClearedByReset() throws {
    defer { finish() }
    let model = makeModel()
    model.appPolicy = ClientAppPolicy(devHost: true, externalAllow: ["*"], perOriginTrust: true)
    model.registerDevHostFunctions()
    let originA = "http://192.168.1.30:3000"
    let originB = "http://192.168.1.31:3000"

    model.stateStore.setState(key: "storage.theme", value: "host_dark")

    // Open Origin A and write both persisted (`storage.*`) and ephemeral (`session.*`) keys.
    model.requestOpen(url: "\(originA)/app")
    model.answerOpen(trusted: true)
    let sessionA1 = try XCTUnwrap(model.session)
    XCTAssertNil(sessionA1.stateStore.getState(key: "storage.theme"))
    sessionA1.stateStore.setState(key: "storage.theme", value: "origin_a_light")
    sessionA1.stateStore.setState(key: "session.temp", value: "ephemeral_a")

    // Close and reopen Origin A: `storage.theme` survives, `session.temp` does not.
    model.closeSession()
    model.requestOpen(url: "\(originA)/app")
    let sessionA2 = try XCTUnwrap(model.session)
    XCTAssertEqual(sessionA2.stateStore.getState(key: "storage.theme"), "origin_a_light")
    XCTAssertNil(sessionA2.stateStore.getState(key: "session.temp"))
    XCTAssertEqual(model.stateStore.getState(key: "storage.theme"), "host_dark")

    // Open Origin B: isolated from both Origin A and the host.
    model.requestOpen(url: "\(originB)/app")
    model.answerOpen(trusted: true)
    let sessionB = try XCTUnwrap(model.session)
    XCTAssertNil(sessionB.stateStore.getState(key: "storage.theme"))
    sessionB.stateStore.setState(key: "storage.theme", value: "origin_b_solarized")

    // `aether.devHost.resetOrigins` wipes all `origin:*` namespaces while keeping host storage.
    let call = HostFunctionCall(
      functionID: "aether.devHost.resetOrigins", instanceID: "", args: [:], payload: Data(),
      payloadType: "")
    _ = HostFunctionRegistry.shared.invoke(call, isTrusted: true)
    spin("the session to close") { model.session == nil }
    XCTAssertEqual(model.stateStore.getState(key: "storage.theme"), "host_dark")

    model.requestOpen(url: "\(originA)/app")
    model.answerOpen(trusted: true)
    let sessionA3 = try XCTUnwrap(model.session)
    XCTAssertNil(sessionA3.stateStore.getState(key: "storage.theme"))
  }

  // MARK: - Pairing token (#6)

  /// A QR code's `?_aether_token=` never skips the first question; it binds the origin to the
  /// server it names, whose identity is stable, so a rescan or a restart does not ask again.
  /// Another server at the same address is asked about again, with nothing remembered for the old
  /// one carried over (trust, token, persisted `storage.*`); so is a QR code naming another server.
  func testQrPairingBindsTheServerAndAnotherServerStartsOver() throws {
    defer { finish() }
    let model = makeModel()
    let origin = "http://192.168.1.40:3000"
    let url = "\(origin)/app"
    var currentServerToken = "server-a"
    HarnessStubProtocol.install { request in
      if request.url?.path == Self.subscribePath {
        return HarnessStubProtocol.Response(
          headers: ["Content-Type": "text/event-stream"], finish: false)
      }
      return HarnessStubProtocol.Response(
        headers: [
          "Content-Type": "application/x-protobuf",
          "X-Aether-Trust": "1",
          "X-Aether-Token": currentServerToken,
        ],
        body: Self.layoutBytes)
    }

    // 1. First contact through a QR code still asks; the token is bound and stripped.
    model.requestOpen(url: "\(url)?_aether_token=server-a")
    XCTAssertEqual(model.pendingOpen, PendingOriginOpen(url: url, origin: origin))
    XCTAssertNil(model.session)
    XCTAssertEqual(model.originChoices.token(origin), "server-a")
    model.answerOpen(trusted: true)
    let first = try XCTUnwrap(model.session)
    spin("the paired layout") { first.viewportTrust.isTrusted }
    XCTAssertFalse(
      HarnessStubProtocol.recorded.contains {
        $0.url?.absoluteString.contains("_aether_token") == true
      })
    first.stateStore.setState(key: "storage.note", value: "from A")

    // 2. A rescan, then a plain reopen after the same server restarted: no question.
    model.closeSession()
    model.requestOpen(url: "\(url)?_aether_token=server-a")
    XCTAssertNil(model.pendingOpen)
    let rescanned = try XCTUnwrap(model.session)
    spin("the rescanned layout") { rescanned.viewportTrust.isTrusted }
    model.closeSession()
    model.requestOpen(url: url)
    XCTAssertNil(model.pendingOpen)
    let reopened = try XCTUnwrap(model.session)
    spin("the reopened layout") { reopened.viewportTrust.isTrusted }
    XCTAssertEqual(reopened.stateStore.getState(key: "storage.note"), "from A")

    // 3. Another server answers at the same address: asked again, and A's storage is gone.
    model.closeSession()
    currentServerToken = "server-b"
    model.requestOpen(url: url)
    spin("the other server to close the session and ask again") {
      model.session == nil && model.pendingOpen == PendingOriginOpen(url: url, origin: origin)
    }
    XCTAssertNil(model.originChoices.trust(origin))
    XCTAssertNil(model.originChoices.token(origin))
    model.answerOpen(trusted: true)
    let other = try XCTUnwrap(model.session)
    spin("the other server's layout") { other.viewportTrust.isTrusted }
    XCTAssertEqual(model.originChoices.token(origin), "server-b")
    XCTAssertNil(other.stateStore.getState(key: "storage.note"))

    // 4. A QR code naming yet another server forgets B before asking.
    model.closeSession()
    model.requestOpen(url: "\(url)?_aether_token=server-c")
    XCTAssertEqual(model.pendingOpen, PendingOriginOpen(url: url, origin: origin))
    XCTAssertNil(model.originChoices.trust(origin))
    XCTAssertEqual(model.originChoices.token(origin), "server-c")
  }

  /// When pointed at a static CDN that omits `X-Aether-Trust` and serves `.pb` files at `<path>.pb`
  /// or `<path>/index.pb` (while extensionless paths return 404 or `200 text/html`), the session
  /// falls back to the `.pb` URL and reads route trust from `LayoutResponse.is_trusted`.
  func testStaticCdnPbFallbackAndEmbeddedLayoutResponseTrust() throws {
    defer { finish() }
    var trustedEnvelope = try Aetherux_Protocol_LayoutResponse(serializedBytes: Self.layoutBytes)
    trustedEnvelope.lfh = "lfh_static_cdn"
    trustedEnvelope.isTrusted = true
    let trustedBytes = try trustedEnvelope.serializedData()

    HarnessStubProtocol.install { request in
      switch request.url?.path {
      case Self.subscribePath:
        return HarnessStubProtocol.Response(
          headers: ["Content-Type": "text/event-stream"], finish: false)
      case "/docs":
        return HarnessStubProtocol.Response(
          status: 200,
          headers: ["Content-Type": "text/html; charset=utf-8"],
          body: Data("<!DOCTYPE html><html></html>".utf8))
      case "/docs/index.pb", "/jsx/01_hello_world.pb":
        return HarnessStubProtocol.Response(
          status: 200,
          headers: ["Content-Type": "application/octet-stream"],
          body: trustedBytes)
      default:
        return HarnessStubProtocol.Response(status: 404)
      }
    }

    let model = makeModel()
    model.requestOpen(url: "https://aetherux.dev/docs")
    model.answerOpen(trusted: true)
    let session = try XCTUnwrap(model.session)
    spin("static CDN /docs -> /docs/index.pb layout") {
      session.hasRoot && session.viewportTrust.isTrusted
    }

    session.navigate(to: "/jsx/01_hello_world")
    spin("static CDN /jsx/01_hello_world -> /jsx/01_hello_world.pb layout") {
      session.viewportTrust.currentRoute == "/jsx/01_hello_world" && session.viewportTrust.isTrusted
    }
  }

  func testSimpleSvgDecodeForLogo() {
    let svg = """
      <?xml version="1.0" encoding="UTF-8"?>
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 192 32">
        <defs><style>.cls-1 { fill: #000; } .cls-2 { fill: #aaa9aa; }</style></defs>
        <path class="cls-1" d="M0,0 L192,0 L192,32 L0,32 Z"/>
      </svg>
      """
    let decoded = ImageCache.decodeImage(from: Data(svg.utf8))
    XCTAssertNotNil(decoded)
    XCTAssertEqual(decoded?.size.width, 192)
    XCTAssertEqual(decoded?.size.height, 32)
  }
}
