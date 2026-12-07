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
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#endif

/// Cross-Platform Behavioral Conformance Runner for iOS SwiftUI.
///
/// Executes every case in `conformance/testdata/client_behavior_corpus.json` against the real iOS
/// UPB arena (`applySerializedLayout`, `upbFindById`, `protoAction(forTrigger:vp:)`), command
/// dispatcher (`handleProtoAction`), and repeater visibility engine (`repeaterVisibleChildren`).
/// Every case must hold exactly as written: there is no per-platform escape hatch. The corpus
/// schema is documented in `conformance/behavior_conformance_test.rs`.
///
/// Asynchronous work (the scheduler's timers, request continuations) runs on the main actor, so
/// nothing it schedules runs until the runner spins the main run loop: `expected_state_immediate`
/// sees exactly the synchronous effects, and settling spins the run loop until `expected_state`
/// holds or a deadline passes.
final class ClientConformanceTest: XCTestCase {

  private static let knownCaseKeys: Set<String> = [
    "id", "description", "is_trusted", "initial_state", "screen_pb_base64", "allowed_rpc",
    "mock_http_response", "host_functions", "trigger", "repeater_check",
    "expected_state_immediate", "expected_state", "expected_clipboard_text",
    "expected_web_ssr_substrings", "expected_web_action_js_substrings",
  ]
  private static let absent = "__ABSENT__"

  private struct BehaviorCorpus: Decodable {
    let cases: [BehaviorCase]
  }

  private struct BehaviorCase: Decodable {
    let id: String
    let description: String
    let is_trusted: Bool
    let initial_state: [String: String]
    let screen_pb_base64: String
    let allowed_rpc: [String]?
    let mock_http_response: MockHttpResponse?
    let host_functions: [HostFunctionSpec]?
    let trigger: ActionTrigger?
    let repeater_check: RepeaterCheck?
    let expected_state_immediate: [String: String]?
    let expected_state: [String: String]
    let expected_clipboard_text: String?
  }

  private struct ActionTrigger: Decodable {
    let node_id: String
    let event: String
  }

  private struct RepeaterCheck: Decodable {
    let repeater_node_id: String
    let expected_visible_count: Int
  }

  fileprivate struct MockHttpResponse: Decodable {
    let status: Int?
    let body: String?
    let latency_ms: Int?
    let dns_failure: Bool?
  }

  private struct HostFunctionSpec: Decodable {
    let function_id: String
    let allow_untrusted: Bool
  }

  private func loadCorpusData() throws -> Data {
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("client_behavior_corpus.json") {
          return try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
        }
      }
    }
    let bundle = Bundle(for: type(of: self))
    if let url = bundle.url(forResource: "client_behavior_corpus", withExtension: "json") {
      return try Data(contentsOf: url)
    }
    throw XCTSkip("client_behavior_corpus.json not present in runfiles")
  }

  /// `host_functions`: replaces `host.<arg>` with each evaluated argument.
  private static let echoArgsHostFunction: HostFunction = { call in
    var delta = Aetherux_Protocol_StateDelta()
    for (arg, value) in call.args.sorted(by: { $0.key < $1.key }) {
      var op = Aetherux_Protocol_StatePatchOperation()
      op.op = .patchOpReplace
      op.statePath = "host.\(arg)"
      var literal = Aetherux_Protocol_LiteralValue()
      literal.stringValue = value
      op.value = literal
      delta.operations.append(op)
    }
    return try? delta.serializedData()
  }

  /// Spins the main run loop, reconciling after each turn, until `done()` or `timeout`.
  /// Turns the main run loop (reconciling after each turn) until `done` holds, for at most
  /// `turns` turns of 5 ms. Counted in turns rather than against a wall-clock deadline: a case's
  /// `DELAYED_COMMAND` (600 ms in `untrusted_confirm_dialog_writes_nothing`) runs on a sleeping
  /// task that then hops to the main actor, and on a stalled CI simulator (single tests in this
  /// suite have taken 50-110 s there) the 10 s deadline could pass before that hop ran. A stall
  /// now costs one turn, after which the queued command runs.
  private func settle(
    turns: Int = 2_000, reconcile: () -> Void, until done: () -> Bool
  ) {
    reconcile()
    for _ in 0..<turns where !done() {
      RunLoop.main.run(until: Date().addingTimeInterval(0.005))
      reconcile()
    }
  }

  func testClientBehaviorCorpusConformance() throws {
    let data = try loadCorpusData()
    // Strict schema: an unknown field is a corpus typo or a runner that fell behind.
    let raw = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
    XCTAssertEqual(Set(raw.keys), ["cases"])
    for rawCase in try XCTUnwrap(raw["cases"] as? [[String: Any]]) {
      let unknown = Set(rawCase.keys).subtracting(Self.knownCaseKeys)
      XCTAssertTrue(unknown.isEmpty, "[\(rawCase["id"] ?? "?")] unknown corpus fields \(unknown)")
    }
    let corpus = try JSONDecoder().decode(BehaviorCorpus.self, from: data)
    XCTAssertGreaterThanOrEqual(
      corpus.cases.count, 90, "Corpus must contain at least 90 behavioral cases")
    // NAVIGATE cases push onto the process-wide router; later tests read its current route.
    let savedHistory = Router.shared.history
    let savedForwardStack = Router.shared.forwardStack
    let savedSession = urlSessionForServerActions
    defer {
      Router.shared.history = savedHistory
      Router.shared.forwardStack = savedForwardStack
      urlSessionForServerActions = savedSession
      ConformanceURLProtocol.response = nil
      setSavedAppLocale(nil)
    }

    for testCase in corpus.cases {
      runCase(testCase)
    }
  }

  private func runCase(_ testCase: BehaviorCase) {
    let caseId = testCase.id
    guard let pbData = Data(base64Encoded: testCase.screen_pb_base64) else {
      XCTFail("[\(caseId)] Failed to decode screen_pb_base64")
      return
    }

    let viewportState = AetherHostState()
    let stateStore = StateStore()
    let trust = RouteTrust(isTrusted: testCase.is_trusted, allowedRpc: testCase.allowed_rpc ?? [])
    RouteTrustRegistry.shared.register(trust, for: stateStore)
    OpenDialogStack.shared.clear()
    OnceRegistry.shared.clear()
    let pasteboard = InMemoryPasteboard()
    pasteboardOverrideForTesting = pasteboard
    if let mock = testCase.mock_http_response {
      ConformanceURLProtocol.response = mock
      let config = URLSessionConfiguration.ephemeral
      config.protocolClasses = [ConformanceURLProtocol.self]
      urlSessionForServerActions = URLSession(configuration: config)
    }
    for spec in testCase.host_functions ?? [] {
      HostFunctionRegistry.shared.register(
        spec.function_id, allowUntrusted: spec.allow_untrusted, Self.echoArgsHostFunction)
    }
    defer {
      ActionScheduler.shared.cancelAll()
      for spec in testCase.host_functions ?? [] {
        HostFunctionRegistry.shared.unregister(spec.function_id)
      }
      if testCase.mock_http_response != nil {
        urlSessionForServerActions = URLSession.shared
        ConformanceURLProtocol.response = nil
      }
      setSavedAppLocale(nil)
      pasteboardOverrideForTesting = nil
      RouteTrustRegistry.shared.unregister(stateStore)
      withExtendedLifetime(viewportState) {}
    }

    // 1. Seed initial_state before mounting the layout so arena repeaters see initial items.
    for (k, v) in testCase.initial_state {
      stateStore.setState(key: k, value: v)
    }

    // 2. Parse and mount the UIScreen protobuf into the UPB arena.
    do {
      try applySerializedLayout(
        bytes: pbData, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("[\(caseId)] applySerializedLayout failed: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    XCTAssertNotEqual(vp, 0, "[\(caseId)] UPB viewport pointer must be non-zero")
    registerViewportGeneration(vp: vp)
    XCTAssertTrue(
      upbRoot(vp: vp).resolves(vp: vp), "[\(caseId)] UPB root node must resolve")

    // 3. Fire the declarative Action trigger if specified.
    if let trigger = testCase.trigger {
      let targetNode = upbFindById(vp: vp, id: trigger.node_id)
      XCTAssertTrue(
        targetNode.resolves(vp: vp),
        "[\(caseId)] Trigger target node '\(trigger.node_id)' must resolve in UPB arena")
      guard let protoAction = targetNode.protoAction(forTrigger: trigger.event, vp: vp) else {
        XCTFail(
          "[\(caseId)] Action '\(trigger.event)' must exist on node '\(trigger.node_id)'")
        return
      }
      handleProtoAction(
        protoAction,
        stateStore: stateStore,
        navigationListener: nil,
        actionKey: "\(trigger.node_id):\(trigger.event)")
    }

    // 4. The synchronous effects, before anything scheduled runs.
    for (key, expectedVal) in testCase.expected_state_immediate ?? [:] {
      XCTAssertEqual(
        stateStore.getState(key: key) ?? Self.absent, expectedVal,
        "[\(caseId)] Immediate state mismatch for key '\(key)'")
    }

    // 5. Settle, then check StateStore contents against canonical expected_state. Like the
    // canvas, every pass reconciles the native tree (repeater expansion, bindings) with the keys
    // that changed.
    let drain = StateChangeDrain.drain(for: stateStore)
    let reconcile = {
      let keys = drain.drainNow().map(\.key)
      if !keys.isEmpty { viewportState.applyChangedKeys(keys) }
    }
    settle(reconcile: reconcile) {
      testCase.expected_state.allSatisfy { key, value in
        (stateStore.getState(key: key) ?? Self.absent) == value
      }
    }
    reconcile()
    for (key, expectedVal) in testCase.expected_state {
      let actualVal = stateStore.getState(key: key) ?? Self.absent
      XCTAssertEqual(
        actualVal,
        expectedVal,
        "[\(caseId)] Canonical state mismatch for key '\(key)'")
    }

    // 6. Verify Repeater visibility if specified.
    if let repCheck = testCase.repeater_check {
      let repNode = upbFindById(vp: vp, id: repCheck.repeater_node_id)
      XCTAssertTrue(
        repNode.resolves(vp: vp),
        "[\(caseId)] Repeater node '\(repCheck.repeater_node_id)' must resolve in UPB arena")
      let visible = repeaterVisibleChildren(
        of: repNode,
        info: repNode.repeaterInfoVal(vp: vp),
        stateStore: stateStore)
      let actualVisible = visible.count
      let info = repNode.repeaterInfoVal(vp: vp)
      let itemsKey = info?.itemsStateKey ?? ""
      let itemCount = Int(stateStore.getState(key: "\(itemsKey).length") ?? "") ?? 0
      let fieldValues = (info?.filterMatchFields ?? []).map { field in
        (0..<itemCount).map { stateStore.getState(key: "\(itemsKey).\($0).\(field)") ?? "nil" }
      }
      let query = stateStore.getState(key: info?.filterQueryStateKey ?? "") ?? "nil"
      XCTAssertEqual(
        actualVisible,
        repCheck.expected_visible_count,
        "[\(caseId)] Repeater visible item count mismatch; children="
          + "\(repNode.children(vp: vp).map { $0.id(vp: vp) }) visible="
          + "\(visible.map { $0.id(vp: vp) }) fields=\(fieldValues) query=\(query)"
          + " info=\(String(describing: info))")
    }

    // 7. Verify the system clipboard if specified.
    if let expectedClipboard = testCase.expected_clipboard_text {
      XCTAssertEqual(
        pasteboard.string ?? "", expectedClipboard,
        "[\(caseId)] Clipboard text mismatch")
    }
  }
}

/// The pasteboard the runner installs (`pasteboardOverrideForTesting`): `UIPasteboard.general`
/// hangs in the headless simulator, which has no pasteboard daemon.
private final class InMemoryPasteboard: AetherUXSdk.Pasteboard {
  var string: String? = ""
}

/// Answers every request with the case's `mock_http_response` (a JSON body after its latency, or
/// a DNS failure).
private final class ConformanceURLProtocol: URLProtocol {
  nonisolated(unsafe) static var response: ClientConformanceTest.MockHttpResponse?

  override class func canInit(with request: URLRequest) -> Bool { true }

  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

  override func startLoading() {
    guard let mock = ConformanceURLProtocol.response, let url = request.url else {
      client?.urlProtocol(self, didFailWithError: URLError(.cancelled))
      return
    }
    let latency = Double(mock.latency_ms ?? 0) / 1000
    DispatchQueue.global().asyncAfter(deadline: .now() + latency) { [self] in
      if mock.dns_failure == true {
        client?.urlProtocol(self, didFailWithError: URLError(.cannotFindHost))
        return
      }
      let response = HTTPURLResponse(
        url: url, statusCode: mock.status ?? 200, httpVersion: "HTTP/1.1",
        headerFields: ["Content-Type": "application/json"])!
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: Data((mock.body ?? "").utf8))
      client?.urlProtocolDidFinishLoading(self)
    }
  }

  override func stopLoading() {}
}
