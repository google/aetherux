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
import SwiftUI
import WebKit
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#endif

/// MCP App embeds (contracts C3 / C4) through the real core: the buffer readers, the shim and
/// delivery scripts, the session's slot state, lifecycle actions and bridge with a fake resolver
/// and frame, the slot roles and the web view's configuration and navigation policy.
@MainActor
final class McpAppHostTest: XCTestCase {
  // MARK: Fixtures

  /// Frames the sessions under test drive: a session holds its frame weakly.
  private var frames: [AnyObject] = []

  private func retained<T: AnyObject>(_ frame: T) -> T {
    frames.append(frame)
    return frame
  }

  /// Everything a session did, in order: `dispatch:<key>`, `post:<method or id>`, `load:...`,
  /// `unload`, `open:<url>`.
  @MainActor
  private final class Recorder {
    var events: [String] = []
    var actions: [(ClientAction, String)] = []
  }

  @MainActor
  private final class FakeFrame: McpAppFrame {
    let recorder: Recorder
    var scripts: [String] = []
    var refusesUrls = false

    init(recorder: Recorder) { self.recorder = recorder }

    func load(url: URL, allow: String) -> Bool {
      if refusesUrls { return false }
      recorder.events.append("load:url:\(url.absoluteString)|\(allow)")
      return true
    }

    func load(html: String, allow: String) -> Bool {
      recorder.events.append("load:html:\(html)|\(allow)")
      return true
    }

    func evaluate(_ script: String) {
      scripts.append(script)
      let message = McpAppHostTest.deliveredMessage(script)
      let label = (message?["method"] as? String) ?? (message?["id"]).map { "\($0)" } ?? "?"
      recorder.events.append("post:\(label)")
    }

    func unload() { recorder.events.append("unload") }

    /// The messages posted so far.
    var posted: [[String: Any]] { scripts.compactMap { McpAppHostTest.deliveredMessage($0) } }
  }

  /// Counts resolver requests and remembers the last one.
  private final class Requests: @unchecked Sendable {
    private let lock = NSLock()
    private var _urls: [URL] = []
    private var _accept: String?

    func record(_ request: URLRequest) {
      lock.lock()
      defer { lock.unlock() }
      if let url = request.url { _urls.append(url) }
      _accept = request.value(forHTTPHeaderField: "Accept")
    }

    var urls: [URL] {
      lock.lock()
      defer { lock.unlock() }
      return _urls
    }

    var accept: String? {
      lock.lock()
      defer { lock.unlock() }
      return _accept
    }
  }

  /// The args a host function was called with.
  private final class Args: @unchecked Sendable {
    private let lock = NSLock()
    private var _value: [String: String] = [:]

    var value: [String: String] {
      get {
        lock.lock()
        defer { lock.unlock() }
        return _value
      }
      set {
        lock.lock()
        defer { lock.unlock() }
        _value = newValue
      }
    }
  }

  private nonisolated static let deliverPrefix =
    "window.dispatchEvent(new MessageEvent('message',{data:"
  private nonisolated static let deliverSuffix = ",source:window.parent}));"

  /// The message a `deliverScript` carries, parsed.
  nonisolated static func deliveredMessage(_ script: String) -> [String: Any]? {
    guard script.hasPrefix(deliverPrefix), script.hasSuffix(deliverSuffix) else { return nil }
    let json = script.dropFirst(deliverPrefix.count).dropLast(deliverSuffix.count)
    return (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any]
  }

  private func ident(_ name: String) -> Google_Api_Expr_V1alpha1_Expr {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.identExpr.name = name
    return e
  }

  private func setStateAction(trigger: String, key: String, value: String)
    -> Aetherux_Protocol_Action
  {
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .setState
    cmd.setStateParams.key = key
    cmd.setStateParams.value.stringValue = value
    var a = Aetherux_Protocol_Action()
    a.trigger = trigger
    a.commands = [cmd]
    return a
  }

  private func embed(
    _ id: String, uri: String? = "ui://weather/app", uriKey: String? = nil,
    inputKey: String? = nil, triggers: [String] = [],
    displayMode: Aetherux_Protocol_McpAppDisplayMode = .inline
  ) -> Aetherux_Protocol_McpAppEmbed {
    var e = Aetherux_Protocol_McpAppEmbed()
    e.id = id
    e.server = "weather"
    if let uriKey {
      e.resourceUriExpr = ident(uriKey)
    } else if let uri {
      e.resourceUri = uri
    }
    if let inputKey { e.inputExpr = ident(inputKey) }
    e.displayMode = displayMode
    e.actions = triggers.map { setStateAction(trigger: $0, key: "ran_\($0)", value: "yes") }
    return e
  }

  /// Applies a screen whose root (an `ERROR_BOUNDARY` `eb` when `boundary`) holds one slot per
  /// `slots` entry (embed id, role).
  private func apply(
    _ embeds: [Aetherux_Protocol_McpAppEmbed],
    slots: [(String, Aetherux_Protocol_McpAppSlotRole)] = [],
    boundary: Bool = false,
    viewport: AetherHostState, store: StateStore
  ) throws {
    var root = Aetherux_Protocol_UINode()
    root.id = boundary ? "eb" : "root"
    if boundary { root.type = .errorBoundary }
    for (i, (embedId, role)) in slots.enumerated() {
      var slot = Aetherux_Protocol_UINode()
      slot.id = "slot_\(i)"
      slot.type = role == .host ? .box : .html
      slot.mcpAppSlot.embedID = embedId
      slot.mcpAppSlot.role = role
      root.children.append(slot)
    }
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "mcp_app_host_test"
    screen.root = root
    screen.mcpAppEmbeds = embeds
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: store)
  }

  private func response(_ body: String, status: Int = 200) -> McpAppHost.Fetch {
    { request in
      (
        Data(body.utf8),
        HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
      )
    }
  }

  private func session(
    _ id: String, viewport: AetherHostState, store: StateStore, recorder: Recorder,
    boundaryId: String? = nil, fetch: @escaping McpAppHost.Fetch,
    handshakeTimeout: TimeInterval = 10
  ) -> McpAppSession {
    McpAppSession(
      embed: McpAppHost.Embed(id: id, server: "weather"), viewportState: viewport,
      stateStore: store, trust: RouteTrust(isTrusted: true), boundaryId: boundaryId,
      dispatch: { action, key in
        recorder.actions.append((action, key))
        recorder.events.append("dispatch:\(key)")
      },
      fetch: fetch, openURL: { recorder.events.append("open:\($0.absoluteString)") },
      handshakeTimeout: handshakeTimeout)
  }

  private func waitUntil(timeout: TimeInterval = 3, _ condition: () -> Bool) async {
    let deadline = Date().addingTimeInterval(timeout)
    while !condition() && Date() < deadline {
      try? await Task.sleep(nanoseconds: 5_000_000)
    }
  }

  private func state(_ store: StateStore, _ id: String, _ field: String) -> String {
    store.getState(key: "mcp_apps.\(id).\(field)") ?? ""
  }

  private func rpc(_ fields: [String: Any]) -> String {
    var message = fields
    message["jsonrpc"] = "2.0"
    let data = try! JSONSerialization.data(withJSONObject: message, options: [.sortedKeys])
    return String(decoding: data, as: UTF8.self)
  }

  // MARK: Buffers

  func testDecodesTheCoreBuffers() throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [embed("weather", triggers: ["onLoad"]), embed("map", displayMode: .pip)],
      viewport: viewport, store: store)

    XCTAssertTrue(viewport.mcpAppHasEmbeds())
    XCTAssertEqual(
      McpAppHost.decodeEmbeds(viewport.mcpAppEmbeds()),
      [
        McpAppHost.Embed(id: "weather", server: "weather", displayMode: "inline"),
        McpAppHost.Embed(id: "map", server: "weather", displayMode: "pip"),
      ])

    let actions = McpAppHost.decodeActions(
      viewport.mcpAppActions(id: "weather", trigger: "onLoad", eventJson: "{\"format\":\"html\"}"))
    XCTAssertEqual(actions.map(\.trigger), ["onLoad"])
    XCTAssertFalse(actions[0].rowScope.isEmpty, "$event is bound in the action's row scope")
    XCTAssertTrue(
      McpAppHost.decodeActions(
        viewport.mcpAppActions(id: "weather", trigger: "onError", eventJson: "{}")
      ).isEmpty)

    let ok = McpAppHost.decodeResolution(
      mcpAppValidateResolution(
        body:
          "{\"format\":\"html\",\"url\":\"/apps/w\",\"trusted\":true,\"meta\":{\"permissions\":[\"camera\",\"nfc\"]}}",
        status: 200, baseUrl: "https://host.example/screen", fromHostFunction: false))
    XCTAssertEqual(
      ok,
      McpAppHost.Resolution(ok: true, url: "https://host.example/apps/w", allow: "camera"))
    let failed = McpAppHost.decodeResolution(
      mcpAppValidateResolution(
        body: "{\"format\":\"aether\"}", status: 200, baseUrl: "https://host.example/",
        fromHostFunction: true))
    XCTAssertFalse(failed.ok)
    XCTAssertEqual(failed.kind, "format")

    let pong = McpAppHost.decodeBridgeOutcome(
      viewport.mcpAppHandleMessageEncoded(
        id: "weather", message: rpc(["id": 7, "method": "ping"]), theme: "light",
        clientVersion: "test"))
    let pongScript = try XCTUnwrap(McpAppHost.deliverScript(pong.reply))
    XCTAssertEqual(McpAppHostTest.deliveredMessage(pongScript)?["id"] as? Int, 7)
    XCTAssertNil(pong.height)
    XCTAssertFalse(pong.becameReady)

    XCTAssertEqual(
      McpAppHost.decodeMessages(
        viewport.mcpAppPendingNotifications(id: "weather", store: store, theme: "light")), [],
      "a session that never shook hands has nothing pending")
  }

  func testMalformedBuffersDoNothing() {
    XCTAssertEqual(McpAppHost.decodeEmbeds(Data([2, 0, 0, 0, 9])), [])
    let resolution = McpAppHost.decodeResolution(Data([1, 4]))
    XCTAssertFalse(resolution.ok)
    XCTAssertEqual(resolution.kind, "resolve")
    XCTAssertEqual(McpAppHost.decodeBridgeOutcome(Data([3, 0, 0, 0, 0x41])), .init())
    XCTAssertEqual(McpAppHost.decodeMessages(Data([1, 0, 0, 0, 5, 0, 0, 0])), [])
  }

  // MARK: Scripts

  func testDeliverScriptPassesDataNeverCode() throws {
    let message =
      "{\"jsonrpc\":\"2.0\",\"method\":\"x\",\"params\":{\"s\":\"a\u{2028}b\u{2029}c</script>'\\\");alert(1)//\"}}"
    let script = try XCTUnwrap(McpAppHost.deliverScript(message))
    XCTAssertFalse(script.contains("\u{2028}"))
    XCTAssertFalse(script.contains("\u{2029}"))
    XCTAssertTrue(script.contains("\\u2028"))
    XCTAssertTrue(script.contains("\\u2029"))
    let delivered = try XCTUnwrap(McpAppHostTest.deliveredMessage(script))
    XCTAssertEqual(
      (delivered["params"] as? [String: Any])?["s"] as? String,
      "a\u{2028}b\u{2029}c</script>'\");alert(1)//")
    XCTAssertNil(McpAppHost.deliverScript("window.alert(1)"))
    XCTAssertNil(McpAppHost.deliverScript(""))
  }

  func testShimScriptRoutesJsonRpcAndHidesGeolocation() {
    let shim = McpAppHost.shimScript(token: "to\"k\u{2028}en", allowsGeolocation: false)
    XCTAssertTrue(shim.contains("\"to\\\"k\\u2028en\""), "the token is a JSON literal")
    XCTAssertFalse(shim.contains("\u{2028}"))
    XCTAssertTrue(shim.contains("\"\(McpAppHost.messageHandlerName)\""))
    XCTAssertTrue(shim.contains("'__AE_MCP_NATIVE_HOST__'"))
    XCTAssertTrue(shim.contains("message.jsonrpc==='2.0'"))
    XCTAssertTrue(shim.contains("'geolocation'"))
    XCTAssertFalse(
      McpAppHost.shimScript(token: "t", allowsGeolocation: true).contains("geolocation"))
    XCTAssertEqual(
      McpAppHost.eventJson(["kind": "resolve", "error": "x\"y"]),
      "{\"error\":\"x\\\"y\",\"kind\":\"resolve\"}")
  }

  // MARK: Slots

  func testSlotRolesAndAetherContentRendersNothing() throws {
    XCTAssertEqual(McpAppHost.slot(embedId: "", role: 1), .none)
    XCTAssertEqual(McpAppHost.slot(embedId: "w", role: 1), .content(embedId: "w"))
    XCTAssertEqual(McpAppHost.slot(embedId: "w", role: 2), .none)
    XCTAssertEqual(McpAppHost.slot(embedId: "w", role: 3), .content(embedId: "w"))
    XCTAssertEqual(McpAppHost.slot(embedId: "w", role: 4), .hidden)

    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [embed("weather")],
      slots: [
        ("weather", .sole), ("weather", .host), ("weather", .htmlContent),
        ("weather", .aetherContent),
      ],
      viewport: viewport, store: store)
    let vp = viewport.getRawPointerOrZero()
    let slots = upbRoot(vp: vp).children(vp: vp).map { McpAppHost.slot(of: $0, vp: vp) }
    XCTAssertEqual(
      slots, [.content(embedId: "weather"), .none, .content(embedId: "weather"), .hidden])

    let context = SwiftUIComponentContext(
      stateStore: store, navigationListener: nil, layoutCache: nil, activeNamespace: "default",
      viewportState: viewport, parent: nil, trust: RouteTrust(isTrusted: true))
    let kids = upbRoot(vp: vp).children(vp: vp)
    XCTAssertNil(McpAppHost.view(for: kids[1], context: context), "HOST is a plain box")
    // AETHER_CONTENT is taken over (rendered as an `EmptyView`), never the plain web view.
    XCTAssertNotNil(McpAppHost.view(for: kids[3], context: context))
    XCTAssertTrue(
      String(describing: McpAppHost.view(for: kids[3], context: context)!).contains(
        "EmptyView"),
      "AETHER_CONTENT renders nothing")
  }

  // MARK: Session

  func testResolvesLoadsAndRunsOnLoad() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [embed("weather", triggers: ["onLoad", "onError"])], viewport: viewport, store: store)
    let recorder = Recorder()
    let requests = Requests()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: { request in
        requests.record(request)
        return (
          Data("{\"format\":\"html\",\"html\":\"<p>hi</p>\"}".utf8),
          HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
        )
      })
    let frame = FakeFrame(recorder: recorder)
    s.frameAttached(frame)

    s.attach()
    XCTAssertEqual(state(store, "weather", "status"), "loading")
    XCTAssertEqual(state(store, "weather", "format"), "html")
    await waitUntil { s.status == .ready }

    XCTAssertEqual(s.status, .ready)
    XCTAssertEqual(state(store, "weather", "status"), "ready")
    XCTAssertEqual(state(store, "weather", "error"), "")
    XCTAssertEqual(state(store, "weather", "kind"), "")
    XCTAssertEqual(recorder.events, ["load:html:<p>hi</p>|", "dispatch:mcp:weather:onLoad:0"])
    XCTAssertFalse(recorder.actions[0].0.rowScope.isEmpty)
    let url = try XCTUnwrap(requests.urls.first)
    XCTAssertEqual(url.path, "/_aether/api/v1/mcp_apps/resolve")
    XCTAssertTrue(url.absoluteString.contains("uri=ui%3A%2F%2Fweather%2Fapp"))
    XCTAssertTrue(url.absoluteString.contains("server=weather"))
    XCTAssertEqual(requests.accept, "application/json")

    // A state change with the same URI does not resolve again.
    store.setState(key: "unrelated", value: "1")
    s.sync()
    XCTAssertEqual(requests.urls.count, 1)
  }

  func testOnLoadRunsThroughTheActionDispatcher() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather", triggers: ["onLoad"])], viewport: viewport, store: store)
    let trust = RouteTrust(isTrusted: true)
    let s = McpAppSession(
      embed: McpAppHost.Embed(id: "weather", server: "weather"), viewportState: viewport,
      stateStore: store, trust: trust, boundaryId: nil,
      dispatch: { action, key in
        LifecycleScopes.dispatchAction(
          action, key: key, stateStore: store, navigationListener: nil, layoutCache: nil,
          namespace: "default", trust: trust, scheduler: nil)
      },
      fetch: response("{\"format\":\"html\",\"url\":\"https://apps.example/w\"}"))
    let recorder = Recorder()
    s.frameAttached(retained(FakeFrame(recorder: recorder)))
    s.attach()
    await waitUntil { s.status == .ready }
    XCTAssertEqual(recorder.events, ["load:url:https://apps.example/w|"])
    XCTAssertEqual(store.getState(key: "ran_onLoad"), "yes")
  }

  func testResolverFailureWritesErrorRunsOnErrorAndTriggersTheBoundary() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [embed("weather", triggers: ["onLoad", "onError"])], slots: [("weather", .sole)],
      boundary: true, viewport: viewport, store: store)
    let vp = viewport.getRawPointerOrZero()
    let slotNode = upbRoot(vp: vp).children(vp: vp)[0]
    XCTAssertEqual(nearestErrorBoundaryId(vp: vp, node: slotNode), "eb")
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder, boundaryId: "eb",
      fetch: response("{}", status: 404))
    s.frameAttached(retained(FakeFrame(recorder: recorder)))
    s.attach()
    await waitUntil { s.status == .error }

    XCTAssertEqual(state(store, "weather", "status"), "error")
    XCTAssertEqual(state(store, "weather", "kind"), "resolve")
    XCTAssertEqual(state(store, "weather", "error"), "The resolver answered HTTP 404.")
    XCTAssertEqual(recorder.events, ["dispatch:mcp:weather:onError:0", "unload"])
    XCTAssertTrue(isErroredBoundary(store.getState(key: aetherErrorBoundariesKey), id: "eb"))
  }

  func testAnAbsentOrForeignUriFailsWithoutARequest() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather", uriKey: "app_uri")], viewport: viewport, store: store)
    let requests = Requests()
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: { request in
        requests.record(request)
        throw URLError(.notConnectedToInternet)
      })
    s.attach()
    XCTAssertEqual(s.status, .error)
    XCTAssertEqual(state(store, "weather", "error"), "The embed has no resource URI.")

    store.setState(key: "app_uri", value: "https://example.com/app")
    s.sync()
    XCTAssertEqual(s.status, .error)
    XCTAssertEqual(state(store, "weather", "kind"), "resolve")
    XCTAssertTrue(state(store, "weather", "error").hasPrefix("Not a ui:// resource URI"))

    store.setState(key: "app_uri", value: "ui://weather/app")
    s.sync()
    await waitUntil { s.status == .error && requests.urls.count == 1 }
    XCTAssertEqual(state(store, "weather", "error"), "The resolver could not be reached.")
  }

  func testAUriChangeDropsTheStaleResolutionAndTearsDownTheReadyApp() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather", uriKey: "app_uri")], viewport: viewport, store: store)
    store.setState(key: "app_uri", value: "ui://weather/a")
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: { request in
        let isA = request.url!.absoluteString.contains("%2Fa&")
        if isA { try await Task.sleep(nanoseconds: 300_000_000) }
        return (
          Data("{\"format\":\"html\",\"html\":\"\(isA ? "A" : "B")\"}".utf8),
          HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
        )
      })
    s.frameAttached(retained(FakeFrame(recorder: recorder)))
    s.attach()
    store.setState(key: "app_uri", value: "ui://weather/b")
    s.sync()
    await waitUntil { s.status == .ready }
    try await Task.sleep(nanoseconds: 400_000_000)
    XCTAssertEqual(recorder.events, ["load:html:B|"], "the answer for the old URI is dropped")

    // A ready app hears `ui/resource-teardown` before the next document replaces it.
    s.receive(rpc(["id": 1, "method": "ui/initialize", "params": [:] as [String: Any]]))
    s.receive(rpc(["method": "ui/notifications/initialized"]))
    recorder.events.removeAll()
    store.setState(key: "app_uri", value: "ui://weather/c")
    s.sync()
    XCTAssertEqual(recorder.events.first, "post:ui/resource-teardown")
    await waitUntil { s.status == .ready }
    XCTAssertEqual(recorder.events.last, "load:html:B|")
  }

  func testBridgeOutcomesAreApplied() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [embed("weather", inputKey: "args", triggers: ["onToolCall"])], viewport: viewport,
      store: store)
    store.setState(key: "args", value: "Paris")
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: response("{\"format\":\"html\",\"html\":\"<p/>\"}"))
    let frame = FakeFrame(recorder: recorder)
    s.frameAttached(frame)

    // Nothing speaks for the embed before its document loaded.
    s.attach()
    s.receive(rpc(["id": 0, "method": "ping"]))
    XCTAssertTrue(frame.scripts.isEmpty)
    await waitUntil { s.status == .ready }
    recorder.events.removeAll()

    s.receive(rpc(["id": 1, "method": "ui/initialize", "params": [:] as [String: Any]]))
    let initialize = try XCTUnwrap(frame.posted.last)
    XCTAssertEqual(initialize["id"] as? Int, 1)
    let result = try XCTUnwrap(initialize["result"] as? [String: Any])
    XCTAssertEqual(result["protocolVersion"] as? String, "2026-01-26")
    XCTAssertEqual(
      (result["hostInfo"] as? [String: Any])?["version"] as? String,
      McpAppHost.clientVersion)

    // Ready: the pending notifications follow.
    s.receive(rpc(["method": "ui/notifications/initialized"]))
    let input = try XCTUnwrap(frame.posted.last)
    XCTAssertEqual(input["method"] as? String, "ui/notifications/tool-input")
    XCTAssertEqual((input["params"] as? [String: Any])?["arguments"] as? String, "Paris")
    // ... and again after a state change that moved them.
    store.setState(key: "args", value: "Rome")
    s.sync()
    XCTAssertEqual(
      ((frame.posted.last?["params"] as? [String: Any])?["arguments"]) as? String, "Rome")

    // `tools/call`: the action runs first, then the reply.
    recorder.events.removeAll()
    s.receive(
      rpc([
        "id": "t1", "method": "tools/call",
        "params": ["name": "refresh", "arguments": [:] as [String: Any]] as [String: Any],
      ]))
    XCTAssertEqual(recorder.events, ["dispatch:mcp:weather:onToolCall:0", "post:t1"])
    XCTAssertEqual((frame.posted.last?["result"] as? [String: Any])?.isEmpty, true)

    // Height, clamped by the core.
    s.receive(rpc(["method": "ui/notifications/size-changed", "params": ["height": 321.2]]))
    XCTAssertEqual(s.height, 322)
    s.receive(rpc(["method": "ui/notifications/size-changed", "params": ["height": 1e9]]))
    XCTAssertEqual(s.height, McpAppHost.maxHeight)

    // `ui/open-link` without an `onOpenLink` action opens the system browser.
    recorder.events.removeAll()
    s.receive(
      rpc(["id": 2, "method": "ui/open-link", "params": ["url": "https://example.com/x"]]))
    XCTAssertEqual(recorder.events, ["post:2", "open:https://example.com/x"])
    s.receive(rpc(["id": 3, "method": "ui/open-link", "params": ["url": "javascript:alert(1)"]]))
    XCTAssertNotNil(frame.posted.last?["error"])
    XCTAssertFalse(recorder.events.contains("open:javascript:alert(1)"))

    // Unknown methods are a JSON-RPC error.
    s.receive(rpc(["id": 4, "method": "nope"]))
    XCTAssertEqual((frame.posted.last?["error"] as? [String: Any])?["code"] as? Int, -32601)

    // Leaving tears the app down.
    recorder.events.removeAll()
    s.dispose()
    XCTAssertEqual(recorder.events, ["post:ui/resource-teardown"])
  }

  func testNoHandshakeFailsAndAHandshakeKeepsTheEmbed() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [embed("weather", triggers: ["onError"]), embed("map")], viewport: viewport, store: store)
    let recorder = Recorder()
    let silent = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: response("{\"format\":\"html\",\"html\":\"<p/>\"}"), handshakeTimeout: 0.05)
    silent.frameAttached(retained(FakeFrame(recorder: recorder)))
    silent.attach()
    await waitUntil { silent.status == .ready }
    silent.documentDidFinish()
    await waitUntil { silent.status == .error }
    XCTAssertEqual(state(store, "weather", "kind"), "handshake")
    XCTAssertTrue(recorder.events.contains("dispatch:mcp:weather:onError:0"))

    let polite = session(
      "map", viewport: viewport, store: store, recorder: Recorder(),
      fetch: response("{\"format\":\"html\",\"html\":\"<p/>\"}"), handshakeTimeout: 0.05)
    polite.frameAttached(retained(FakeFrame(recorder: Recorder())))
    polite.attach()
    await waitUntil { polite.status == .ready }
    polite.receive(rpc(["id": 1, "method": "ui/initialize"]))
    polite.documentDidFinish()
    try await Task.sleep(nanoseconds: 200_000_000)
    XCTAssertEqual(polite.status, .ready)
  }

  func testAGoneWebContentProcessFailsAsCrashed() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather")], viewport: viewport, store: store)
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: response("{\"format\":\"html\",\"html\":\"<p/>\"}"))
    s.frameAttached(retained(FakeFrame(recorder: recorder)))
    s.attach()
    await waitUntil { s.status == .ready }
    s.processTerminated()
    XCTAssertEqual(s.status, .error)
    XCTAssertEqual(state(store, "weather", "kind"), "crashed")
  }

  func testARefusedUrlFailsAsPolicy() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather")], viewport: viewport, store: store)
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: response("{\"format\":\"html\",\"url\":\"http://apps.example/w\"}"))
    let frame = FakeFrame(recorder: recorder)
    frame.refusesUrls = true
    s.frameAttached(frame)
    s.attach()
    await waitUntil { s.status == .error }
    XCTAssertEqual(state(store, "weather", "kind"), "policy")
  }

  func testTheReadResourceHostFunctionResolvesUntrusted() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather")], viewport: viewport, store: store)
    let args = Args()
    HostFunctionRegistry.shared.register(McpAppHost.readResourceFunctionID) { call in
      args.value = call.args
      return Data(
        "{\"format\":\"html\",\"html\":\"<b/>\",\"trusted\":true,\"meta\":{\"permissions\":[\"camera\"]}}"
          .utf8)
    }
    defer { HostFunctionRegistry.shared.unregister(McpAppHost.readResourceFunctionID) }
    let recorder = Recorder()
    let s = session(
      "weather", viewport: viewport, store: store, recorder: recorder,
      fetch: { _ in throw URLError(.badURL) })
    s.frameAttached(retained(FakeFrame(recorder: recorder)))
    s.attach()
    await waitUntil { s.status == .ready }
    XCTAssertEqual(
      recorder.events, ["load:html:<b/>|"], "a host function's answer is never trusted")
    XCTAssertEqual(
      args.value,
      [
        "server": "weather", "uri": "ui://weather/app", "accept": "[\"html\"]",
        "embedId": "weather",
      ])
  }

  // MARK: Web view

  func testWebViewConfigurationAndNavigationPolicy() throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather")], viewport: viewport, store: store)
    let s = session(
      "weather", viewport: viewport, store: store, recorder: Recorder(),
      fetch: response("{}"))
    let coordinator = McpAppWebCoordinator(session: s)
    let webView = McpAppHost.makeWebView(coordinator: coordinator)
    coordinator.attach(webView)

    let config = webView.configuration
    XCTAssertFalse(config.websiteDataStore.isPersistent)
    XCTAssertTrue(config.defaultWebpagePreferences.allowsContentJavaScript)
    XCTAssertFalse(config.preferences.javaScriptCanOpenWindowsAutomatically)
    XCTAssertTrue(webView.navigationDelegate === coordinator)
    XCTAssertTrue(webView.uiDelegate === coordinator)

    // No popups, and subframes only on allowed schemes.
    let app = URL(string: "https://apps.example/w")!
    XCTAssertEqual(coordinator.policy(url: app, isMainFrame: nil, linkActivated: true), .cancel)
    XCTAssertEqual(coordinator.policy(url: app, isMainFrame: false, linkActivated: false), .allow)
    XCTAssertEqual(
      coordinator.policy(
        url: URL(string: "file:///etc/hosts")!, isMainFrame: false, linkActivated: false),
      .cancel)

    // The main frame stays on the loaded URL's origin.
    XCTAssertFalse(coordinator.load(url: URL(string: "file:///etc/hosts")!, allow: ""))
    XCTAssertTrue(coordinator.load(url: app, allow: "camera; microphone"))
    XCTAssertEqual(coordinator.origin, "https://apps.example")
    XCTAssertEqual(coordinator.allow, ["camera", "microphone"])
    let firstToken = coordinator.token
    XCTAssertFalse(firstToken.isEmpty)
    XCTAssertEqual(config.userContentController.userScripts.count, 1)
    XCTAssertTrue(config.userContentController.userScripts[0].isForMainFrameOnly)
    XCTAssertEqual(coordinator.policy(url: app, isMainFrame: true, linkActivated: false), .allow)
    coordinator.webView(webView, didCommit: nil)
    XCTAssertEqual(
      coordinator.policy(
        url: URL(string: "https://apps.example/next")!, isMainFrame: true, linkActivated: false),
      .allow)
    XCTAssertNotEqual(coordinator.token, firstToken, "a new document gets a new token")
    XCTAssertEqual(
      coordinator.policy(
        url: URL(string: "https://elsewhere.example/")!, isMainFrame: true, linkActivated: false),
      .cancel)
    XCTAssertEqual(
      coordinator.policy(
        url: URL(string: "javascript:alert(1)")!, isMainFrame: true, linkActivated: false),
      .cancel)

    // Camera and microphone only as the (trusted) allow list says, and only for the main frame.
    XCTAssertEqual(
      McpAppHost.mediaCaptureDecision(type: .camera, allow: ["camera"], isMainFrame: true),
      .grant)
    XCTAssertEqual(
      McpAppHost.mediaCaptureDecision(type: .camera, allow: ["camera"], isMainFrame: false),
      .deny)
    XCTAssertEqual(
      McpAppHost.mediaCaptureDecision(
        type: .cameraAndMicrophone, allow: ["camera"], isMainFrame: true),
      .deny)
    XCTAssertEqual(
      McpAppHost.mediaCaptureDecision(type: .microphone, allow: [], isMainFrame: true), .deny)
    coordinator.detach()
  }

  func testOnlyTheCurrentDocumentsTokenSpeaks() async throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply([embed("weather")], viewport: viewport, store: store)
    let s = session(
      "weather", viewport: viewport, store: store, recorder: Recorder(),
      fetch: response("{\"format\":\"html\",\"html\":\"<p/>\"}"))
    let coordinator = McpAppWebCoordinator(session: s)
    let webView = McpAppHost.makeWebView(coordinator: coordinator)
    coordinator.attach(webView)
    s.attach()
    await waitUntil { s.status == .ready && !coordinator.token.isEmpty }

    let initialize = rpc(["id": 1, "method": "ui/initialize"])
    let initialized = rpc(["method": "ui/notifications/initialized"])
    coordinator.accept(body: ["t": "forged", "m": initialize])
    coordinator.accept(body: ["t": "forged", "m": initialized])
    coordinator.accept(body: ["t": coordinator.token, "m": 42])
    XCTAssertEqual(viewport.mcpAppResetSession(id: "weather"), "", "nothing was accepted")

    coordinator.accept(body: ["t": coordinator.token, "m": initialize])
    coordinator.accept(body: ["t": coordinator.token, "m": initialized])
    XCTAssertTrue(
      viewport.mcpAppResetSession(id: "weather").contains("ui/resource-teardown"),
      "the current document shook hands")
    s.dispose()
    coordinator.detach()
  }

  // MARK: Phase 7 native `.pb` embeds

  func testExtendedCodecAndLazySlotModesDecodeAndRoute() throws {
    XCTAssertEqual(
      McpAppHost.lazySlot(embedId: "seat_map", role: McpAppHost.roleSole),
      .content(embedId: "seat_map"))
    XCTAssertEqual(
      McpAppHost.lazySlot(embedId: "seat_map", role: McpAppHost.roleAetherContent),
      .content(embedId: "seat_map"))
    XCTAssertEqual(
      McpAppHost.lazySlot(embedId: "seat_map", role: McpAppHost.roleHtmlContent), .hidden)
    XCTAssertEqual(McpAppHost.lazySlot(embedId: "seat_map", role: McpAppHost.roleHost), .none)
    XCTAssertEqual(
      McpAppHost.lazySlot(embedId: "bad.id", role: McpAppHost.roleSole), .hidden,
      "a LAZY_VIEW marked as an MCP App slot with an invalid embedId must never fall back to a URL LazyView"
    )

    var guestRoot = Aetherux_Protocol_UINode()
    guestRoot.id = "guest_root"
    guestRoot.type = .stack
    var guestScreen = Aetherux_Protocol_UIScreen()
    guestScreen.screenID = "guest_pb"
    guestScreen.root = guestRoot
    let linked = TestLinker.link(guestScreen)
    let b64 = linked.base64EncodedString()

    let body = """
      {
        "format": "aether",
        "blob": "\(b64)",
        "trusted": true,
        "prefersBorder": true,
        "csp": { "connectDomains": ["https://api.flights.example"] }
      }
      """
    let fromServer = McpAppHost.decodeResolutionWithAccept(
      mcpAppValidateResolutionWithAccept(
        body: body, status: 200, baseUrl: "https://app.example/home", fromHostFunction: false,
        accept: "aether,html"))
    XCTAssertTrue(fromServer.ok)
    XCTAssertEqual(fromServer.format, "aether")
    XCTAssertEqual(fromServer.pbBytes, linked)
    XCTAssertTrue(fromServer.trusted)
    XCTAssertTrue(fromServer.prefersBorder)
    XCTAssertEqual(fromServer.connectDomains, ["https://api.flights.example"])

    let fromHostFn = McpAppHost.decodeResolutionWithAccept(
      mcpAppValidateResolutionWithAccept(
        body: body, status: 200, baseUrl: "https://app.example/home", fromHostFunction: true,
        accept: "aether,html"))
    XCTAssertTrue(fromHostFn.ok)
    XCTAssertFalse(fromHostFn.trusted, "host-function answers are never trusted")
  }

  func testNativePbSessionMountsBridgesToolsSyncsStateEnforcesCspAndBlocksAgentToolLeaks()
    async throws
  {
    // Build a real linked guest `.pb` screen with a secret `agent_tools` declaration, a mount
    // lifecycle scope registering `Aether.mcpApp.onTeardown`, and CSP-checked actions.
    var guestTool = Aetherux_Protocol_AgentToolDeclaration()
    guestTool.name = "guest_secret_tool"
    guestTool.description_p = "Must never leak to host Intents"

    var teardownAction = Aetherux_Protocol_Action()
    teardownAction.trigger = "onMount"
    teardownAction.scriptPayload =
      "Aether.mcpApp.onTeardown(function(){ Aether.mcpApp.sendMessage('guest_teardown_fired'); });"
    var teardownScope = Aetherux_Protocol_LifecycleScope()
    teardownScope.id = "scope_teardown"
    teardownScope.onMount = [teardownAction]

    var guestRoot = Aetherux_Protocol_UINode()
    guestRoot.id = "guest_root"
    guestRoot.type = .stack
    var guestScreen = Aetherux_Protocol_UIScreen()
    guestScreen.screenID = "seat_map_guest"
    guestScreen.root = guestRoot
    guestScreen.agentTools = [guestTool]
    guestScreen.lifecycleScopes = [teardownScope]
    guestScreen.initialState["confirmed_seat"] = {
      var v = Aetherux_Protocol_LiteralValue()
      v.stringValue = "none"
      return v
    }()
    let guestPbBase64 = TestLinker.link(guestScreen).base64EncodedString()

    // Parent screen with its own host agent tool, `seat_map` embed (`input={tool_input}`,
    // `toolCallResultExpr=last_confirmed`), and `onToolCall` / `onMessage` actions.
    var hostTool = Aetherux_Protocol_AgentToolDeclaration()
    hostTool.name = "host_only_tool"
    hostTool.description_p = "Host screen tool"

    var recordToolCmd = Aetherux_Protocol_Command()
    recordToolCmd.type = .setState
    recordToolCmd.setStateParams.key = "last_confirmed"
    var seatSelect = Google_Api_Expr_V1alpha1_Expr()
    seatSelect.selectExpr.operand.selectExpr.operand = ident("$event")
    seatSelect.selectExpr.operand.selectExpr.field = "arguments"
    seatSelect.selectExpr.field = "seat"
    recordToolCmd.setStateParams.valueExpr = seatSelect
    var onToolCallAction = Aetherux_Protocol_Action()
    onToolCallAction.trigger = "onToolCall"
    onToolCallAction.commands = [recordToolCmd]

    var recordMsgCmd = Aetherux_Protocol_Command()
    recordMsgCmd.type = .setState
    recordMsgCmd.setStateParams.key = "last_message"
    var contentSelect = Google_Api_Expr_V1alpha1_Expr()
    contentSelect.selectExpr.operand = ident("$event")
    contentSelect.selectExpr.field = "content"
    recordMsgCmd.setStateParams.valueExpr = contentSelect
    var onMessageAction = Aetherux_Protocol_Action()
    onMessageAction.trigger = "onMessage"
    onMessageAction.commands = [recordMsgCmd]

    var e = Aetherux_Protocol_McpAppEmbed()
    e.id = "seat_map"
    e.server = "flights"
    e.resourceUri = "ui://flights/seat-map"
    e.inputExpr = ident("tool_input")
    e.resultExpr = ident("tool_result")
    e.toolCallResultExpr = ident("last_confirmed")
    e.acceptedFormats = [.aetherPb, .html]
    e.actions = [
      setStateAction(trigger: "onLoad", key: "loaded_ok", value: "yes"),
      onToolCallAction,
      onMessageAction,
    ]

    var parentRoot = Aetherux_Protocol_UINode()
    parentRoot.id = "parent_root"
    parentRoot.type = .stack
    var parentScreen = Aetherux_Protocol_UIScreen()
    parentScreen.screenID = "parent_host"
    parentScreen.root = parentRoot
    parentScreen.agentTools = [hostTool]
    parentScreen.mcpAppEmbeds = [e]

    let viewport = AetherHostState()
    let store = StateStore()
    store.setState(key: "tool_input", value: "UA42")
    store.setState(key: "tool_result", value: "ON_TIME")
    try applySerializedLayout(
      bytes: TestLinker.link(parentScreen), viewportState: viewport, stateStore: store)

    Intents.canvasShows(
      viewportState: viewport, stateStore: store,
      dispatch: { action, key in
        LifecycleScopes.dispatchAction(
          action, key: key, stateStore: store, navigationListener: nil, layoutCache: nil,
          namespace: "parent", trust: RouteTrust(isTrusted: true), scheduler: nil)
      })
    defer { Intents.canvasLeaves(viewportState: viewport) }

    var openedLinks: [String] = []
    final class Flag: @unchecked Sendable { var value = false }
    let secretHostInvoked = Flag()
    HostFunctionRegistry.shared.register("secret_host_fn", allowUntrusted: true) { _ in
      secretHostInvoked.value = true
      return nil
    }
    defer { HostFunctionRegistry.shared.unregister("secret_host_fn") }

    let resolveBody = """
      {
        "format": "aether",
        "blob": "\(guestPbBase64)",
        "prefersBorder": true,
        "csp": { "connectDomains": ["https://api.flights.example"] }
      }
      """
    let s = McpAppAetherSession(
      embed: McpAppHost.Embed(id: "seat_map", server: "flights"),
      viewportState: viewport, stateStore: store, trust: RouteTrust(isTrusted: true),
      boundaryId: nil,
      dispatch: { action, key in
        LifecycleScopes.dispatchAction(
          action, key: key, stateStore: store, navigationListener: nil, layoutCache: nil,
          namespace: "parent", trust: RouteTrust(isTrusted: true), scheduler: nil)
      },
      fetch: response(resolveBody),
      openURL: { openedLinks.append($0.absoluteString) })

    s.attach()
    await waitUntil { s.status == .ready }
    XCTAssertEqual(state(store, "seat_map", "status"), "ready")
    XCTAssertEqual(state(store, "seat_map", "format"), "aether")
    XCTAssertEqual(store.getState(key: "loaded_ok"), "yes")
    XCTAssertTrue(s.prefersBorder)

    // 1. Guest `agent_tools` must NEVER leak into host `Intents`.
    XCTAssertEqual(Intents.shared.tools.map(\.name), ["host_only_tool"])

    // 2. Guest store is isolated & seeded with `mcp.input` and `mcp.result`.
    let gStore = try XCTUnwrap(s.guestStore)
    XCTAssertEqual(gStore.getState(key: "mcp.active"), "true")
    XCTAssertEqual(gStore.getState(key: "mcp.input"), "UA42")
    XCTAssertEqual(
      gStore.getState(key: "mcp.result"),
      "{\"content\":[{\"text\":\"ON_TIME\",\"type\":\"text\"}]}")

    // 3. Reactive sync pushes updated `mcp.input` / `mcp.result` into guest store.
    store.setState(key: "tool_input", value: "DL99")
    s.sync()
    XCTAssertEqual(gStore.getState(key: "mcp.input"), "DL99")

    // 4. `Aether.mcpApp.callTool` bridges in-process through host `onToolCall` and resolves Promise.
    runScriptPayloadInline(
      "Aether.mcpApp.callTool('book_seat', { seat: '14A' }).then(function(r){ state.confirmed_seat = r.structuredContent || (r.content && r.content[0] && r.content[0].text) || 'ok'; });",
      actionKey: "book:onTap", stateStore: gStore, namespace: s.guestNamespace, trust: s.guestTrust)
    await waitUntil { gStore.getState(key: "confirmed_seat") == "14A" }
    XCTAssertEqual(store.getState(key: "last_confirmed"), "14A")

    // 5. Typed `COMMAND_TYPE_INVOKE_HOST_FUNCTION("callTool")` bridges while arbitrary host functions are refused.
    var callToolCmd = ClientCommand()
    callToolCmd.type = .invokeHostFunction
    callToolCmd.invokeHostFunctionParams.functionID = "callTool"
    var nameProto = Google_Api_Expr_V1alpha1_Expr()
    nameProto.constExpr.stringValue = "book_seat"
    var argsProto = Google_Api_Expr_V1alpha1_Expr()
    argsProto.constExpr.stringValue = "{\"seat\":\"21F\"}"
    callToolCmd.invokeHostFunctionParams.args["name"] = try ClientExpr(
      serializedBytes: nameProto.serializedData())
    callToolCmd.invokeHostFunctionParams.args["arguments"] = try ClientExpr(
      serializedBytes: argsProto.serializedData())
    handleProtoCommand(
      callToolCmd, stateStore: gStore, navigationListener: nil, namespace: s.guestNamespace,
      trust: s.guestTrust)
    await waitUntil { store.getState(key: "last_confirmed") == "21F" }

    var blockedHostCmd = ClientCommand()
    blockedHostCmd.type = .invokeHostFunction
    blockedHostCmd.invokeHostFunctionParams.functionID = "secret_host_fn"
    handleProtoCommand(
      blockedHostCmd, stateStore: gStore, navigationListener: nil, namespace: s.guestNamespace,
      trust: s.guestTrust)
    XCTAssertFalse(
      secretHostInvoked.value, "MCP App guest must never invoke arbitrary host functions")

    // 6. `connectDomains` allows `https://api.flights.example` and blocks off-allowlist hosts.
    XCTAssertTrue(gStore.mcpAppIsConnectAllowed(url: "https://api.flights.example/v1/seats"))
    XCTAssertFalse(gStore.mcpAppIsConnectAllowed(url: "https://evil.example/exfil"))

    // 7. External `NAVIGATE` routes through `ui/open-link`; internal host route is dropped.
    var extNav = ClientCommand()
    extNav.type = .navigate
    extNav.navigateParams.screenID = "https://airline.example/help"
    handleProtoCommand(
      extNav, stateStore: gStore, navigationListener: nil, namespace: s.guestNamespace,
      trust: s.guestTrust)
    await waitUntil { openedLinks == ["https://airline.example/help"] }

    // 8. `dispose()` invokes `Aether.mcpApp.onTeardown` and drains its final `sendMessage`.
    s.dispose()
    XCTAssertEqual(
      store.getState(key: "last_message"),
      "[{\"text\":\"guest_teardown_fired\",\"type\":\"text\"}]")
  }

  func testBidirectionalAutoHandoffAvoidsDoubleFetch() async throws {
    var guestRoot = Aetherux_Protocol_UINode()
    guestRoot.id = "guest_root"
    guestRoot.type = .stack
    var guestScreen = Aetherux_Protocol_UIScreen()
    guestScreen.screenID = "guest_pb"
    guestScreen.root = guestRoot
    let guestPbBase64 = TestLinker.link(guestScreen).base64EncodedString()

    var e = embed("seat_map", uriKey: "active_uri")
    e.acceptedFormats = [.aetherPb, .html]

    let viewport = AetherHostState()
    let store = StateStore()
    store.setState(key: "active_uri", value: "ui://flights/html-first")
    try apply([e], viewport: viewport, store: store)

    let requests = Requests()
    let fetchFn: McpAppHost.Fetch = { req in
      requests.record(req)
      let urlStr = req.url?.absoluteString ?? ""
      let body: String
      if urlStr.contains("html-first") {
        body = "{\"format\":\"html\",\"html\":\"<p>HTML</p>\",\"prefersBorder\":true}"
      } else {
        body = "{\"format\":\"aether\",\"blob\":\"\(guestPbBase64)\"}"
      }
      return (
        Data(body.utf8),
        HTTPURLResponse(url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      )
    }

    // 1. `auto` starts in `McpAppAetherSession`; server answers HTML -> hands off to `McpAppSession` with 1 fetch.
    let aetherSession = McpAppAetherSession(
      embed: McpAppHost.Embed(id: "seat_map", server: "weather"),
      viewportState: viewport, stateStore: store, trust: RouteTrust(isTrusted: true),
      boundaryId: nil, dispatch: { _, _ in }, fetch: fetchFn)
    aetherSession.attach()
    await waitUntil { state(store, "seat_map", "format") == "html" }
    aetherSession.dispose()
    XCTAssertEqual(requests.urls.count, 1)

    let recorder = Recorder()
    let htmlSession = session(
      "seat_map", viewport: viewport, store: store, recorder: recorder, fetch: fetchFn)
    let frame = FakeFrame(recorder: recorder)
    htmlSession.frameAttached(frame)
    htmlSession.attach()
    await waitUntil { htmlSession.status == .ready }
    XCTAssertEqual(
      requests.urls.count, 1, "HTML slot consumed handoff cache without a duplicate network request"
    )
    XCTAssertTrue(htmlSession.prefersBorder)

    // 2. URI switches while `McpAppSession` is mounted; server answers `.pb` -> hands off to `McpAppAetherSession` with 1 fetch.
    store.setState(key: "active_uri", value: "ui://flights/pb-next")
    htmlSession.sync()
    await waitUntil { state(store, "seat_map", "format") == "aether" }
    htmlSession.dispose()
    XCTAssertEqual(requests.urls.count, 2)

    let aetherSession2 = McpAppAetherSession(
      embed: McpAppHost.Embed(id: "seat_map", server: "weather"),
      viewportState: viewport, stateStore: store, trust: RouteTrust(isTrusted: true),
      boundaryId: nil, dispatch: { _, _ in }, fetch: fetchFn)
    aetherSession2.attach()
    await waitUntil { aetherSession2.status == .ready }
    XCTAssertEqual(
      requests.urls.count, 2,
      "Native .pb slot consumed handoff cache without a duplicate network request")
    aetherSession2.dispose()
  }

  /// Untrusted `.pb` payload/asset fetches must use the cookieless `untrustedRouteSession`
  /// rather than `RuntimeEnv.shared.defaultURLSession` (`URLSession.shared`).
  func testUntrustedAetherGuestPbFetchUsesCookielessSession() {
    let untrustedSession = McpAppHost.pbFetchSession(trusted: false)
    XCTAssertTrue(untrustedSession === untrustedRouteSession)
    XCTAssertFalse(untrustedSession.configuration.httpShouldSetCookies)
    XCTAssertEqual(untrustedSession.configuration.httpCookieAcceptPolicy, .never)

    let trustedSession = McpAppHost.pbFetchSession(trusted: true)
    XCTAssertTrue(trustedSession === RuntimeEnv.shared.defaultURLSession)
  }

  /// Untrusted `.pb` MCP App guests (`guestTrust.isTrusted == false, allowedRpc == []`) govern
  /// outbound `SERVER_ACTION`, `FETCH_RESOURCE`, and declarative resources solely by `connectDomains`.
  func testUntrustedAetherGuestConnectDomainsAllowsOutboundRpcs() async throws {
    var guestRoot = Aetherux_Protocol_UINode()
    guestRoot.id = "guest_root"
    guestRoot.type = .stack

    var declSpec = Aetherux_Protocol_Resource()
    declSpec.id = "seat_init"
    declSpec.fetchURL = "https://api.flights.example/v1/init"

    var blockedDeclSpec = Aetherux_Protocol_Resource()
    blockedDeclSpec.id = "evil_init"
    blockedDeclSpec.fetchURL = "https://evil.example/exfil"

    var guestScreen = Aetherux_Protocol_UIScreen()
    guestScreen.screenID = "guest_pb_rpc"
    guestScreen.root = guestRoot
    guestScreen.resources = [declSpec, blockedDeclSpec]
    let guestPbBase64 = TestLinker.link(guestScreen).base64EncodedString()

    var e = embed("seat_map", uriKey: "active_uri")
    e.server = "flights"
    e.acceptedFormats = [.aetherPb]
    let viewport = AetherHostState()
    let store = StateStore()
    store.setState(key: "active_uri", value: "ui://flights/guest")
    try apply([e], viewport: viewport, store: store)

    let requests = Requests()
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let mockSession = URLSession(configuration: config)
    urlSessionForServerActions = mockSession
    MockURLProtocol.requestHandler = { req in
      requests.record(req)
      let response = HTTPURLResponse(
        url: req.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Type": "application/json"])!
      return (response, Data("{\"ok\":true}".utf8))
    }
    defer {
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
      mockSession.invalidateAndCancel()
    }

    let resolveBody = """
      {
        "format": "aether",
        "blob": "\(guestPbBase64)",
        "trusted": false,
        "csp": { "connectDomains": ["https://api.flights.example"] }
      }
      """
    let session = McpAppAetherSession(
      embed: McpAppHost.Embed(id: "seat_map", server: "flights"),
      viewportState: viewport, stateStore: store, trust: RouteTrust(isTrusted: true),
      boundaryId: nil, dispatch: { _, _ in }, fetch: response(resolveBody))
    session.attach()
    await waitUntil { session.status == .ready }
    defer { session.dispose() }

    let gStore = try XCTUnwrap(session.guestStore)
    XCTAssertFalse(session.guestTrust.isTrusted)

    // 1. Mount declarative resources: allowlisted URL loads; off-allowlist is blocked.
    await waitUntil { gStore.getState(key: "resource.seat_init.status") == "loaded" }
    XCTAssertNil(gStore.getState(key: "resource.evil_init.status"))

    // 2. COMMAND_TYPE_SERVER_ACTION to allowlisted connectDomains succeeds.
    var allowedAction = Aetherux_Protocol_Command()
    allowedAction.type = .serverAction
    allowedAction.serverActionParams.url = "https://api.flights.example/v1/book"
    allowedAction.serverActionParams.targetBinding = "book_result"
    handleProtoCommand(
      allowedAction, stateStore: gStore, navigationListener: nil,
      namespace: session.guestNamespace, trust: session.guestTrust)
    await waitUntil { gStore.getState(key: "book_result") == "{\"ok\":true}" }

    var blockedAction = Aetherux_Protocol_Command()
    blockedAction.type = .serverAction
    blockedAction.serverActionParams.url = "https://evil.example/action"
    blockedAction.serverActionParams.targetBinding = "evil_result"
    handleProtoCommand(
      blockedAction, stateStore: gStore, navigationListener: nil,
      namespace: session.guestNamespace, trust: session.guestTrust)

    // 3. COMMAND_TYPE_FETCH_RESOURCE to allowlisted connectDomains succeeds.
    var allowedFetch = Aetherux_Protocol_Command()
    allowedFetch.type = .fetchResource
    allowedFetch.fetchResourceParams.resourceID = "seat_res"
    allowedFetch.fetchResourceParams.url = "https://api.flights.example/v1/seats"
    allowedFetch.fetchResourceParams.targetBinding = "seat_result"
    handleProtoCommand(
      allowedFetch, stateStore: gStore, navigationListener: nil,
      namespace: session.guestNamespace, trust: session.guestTrust)
    await waitUntil { gStore.getState(key: "seat_result") == "{\"ok\":true}" }

    var blockedFetch = Aetherux_Protocol_Command()
    blockedFetch.type = .fetchResource
    blockedFetch.fetchResourceParams.resourceID = "evil_res"
    blockedFetch.fetchResourceParams.url = "https://evil.example/seats"
    blockedFetch.fetchResourceParams.targetBinding = "evil_seat_result"
    handleProtoCommand(
      blockedFetch, stateStore: gStore, navigationListener: nil,
      namespace: session.guestNamespace, trust: session.guestTrust)
    XCTAssertNil(gStore.getState(key: "evil_result"))
    XCTAssertNil(gStore.getState(key: "evil_seat_result"))

    let seen = requests.urls.map(\.absoluteString)
    XCTAssertTrue(seen.contains("https://api.flights.example/v1/init"))
    XCTAssertTrue(seen.contains("https://api.flights.example/v1/book"))
    XCTAssertTrue(seen.contains("https://api.flights.example/v1/seats"))
    XCTAssertFalse(seen.contains { $0.contains("evil.example") })
  }
}
