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
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Lifecycle scopes (STATE_SEMANTICS.md §11.1) through the core's pass API and the dispatcher.
@MainActor
final class LifecycleScopesTest: XCTestCase {
  private enum Guard {
    case always
    case key(String)
    /// Calls a function no evaluator knows (`lifecycle::VECTOR_ERROR_FUNCTION`).
    case error
  }

  private func guardExpr(_ guard_: Guard) -> Google_Api_Expr_V1alpha1_Expr? {
    var e = Google_Api_Expr_V1alpha1_Expr()
    switch guard_ {
    case .always: return nil
    case .key(let name): e.identExpr.name = name
    case .error: e.callExpr.function = "__ae_lifecycle_vector_error"
    }
    return e
  }

  private func scope(
    _ id: String, _ depth: UInt32, _ guard_: Guard,
    onMount: [Aetherux_Protocol_Action] = [], onUnmount: [Aetherux_Protocol_Action] = []
  ) -> Aetherux_Protocol_LifecycleScope {
    var s = Aetherux_Protocol_LifecycleScope()
    s.id = id
    s.depth = depth
    if let g = guardExpr(guard_) { s.guard = g }
    s.onMount = onMount
    s.onUnmount = onUnmount
    return s
  }

  private func apply(
    _ scopes: [Aetherux_Protocol_LifecycleScope], screenId: String,
    viewport: AetherHostState, store: StateStore
  ) throws {
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = screenId
    screen.root = root
    screen.lifecycleScopes = scopes
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: store)
  }

  private func script(_ code: String) -> Aetherux_Protocol_Action {
    var a = Aetherux_Protocol_Action()
    a.scriptPayload = code
    return a
  }

  private func setState(_ key: String, _ value: String) -> Aetherux_Protocol_Action {
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .setState
    cmd.setStateParams.key = key
    cmd.setStateParams.value.stringValue = value
    var a = Aetherux_Protocol_Action()
    a.commands = [cmd]
    return a
  }

  /// Mirrors `core/src/lifecycle.rs::LIFECYCLE_VECTORS`, replayed through the real pass API.
  func testLifecycleScopesMatchTheSharedVectors() throws {
    let m = LifecycleScopes.kindMount
    let u = LifecycleScopes.kindUnmount
    typealias Step = (Set<String>, [(Int32, String)])
    let vectors: [(String, [(String, UInt32, Guard)], [Step])] = [
      (
        "load mounts shallowest first; an absent guard is always mounted",
        [("leaf", 2, .key("open")), ("screen", 0, .always), ("mid", 1, .key("open"))],
        [(["open"], [(m, "screen"), (m, "mid"), (m, "leaf")])]
      ),
      (
        "unmounts run deepest first and before mounts",
        [
          ("screen", 0, .always), ("tab_a", 1, .key("a")), ("tab_a_row", 2, .key("a")),
          ("tab_b", 1, .key("b")),
        ],
        [
          (["a"], [(m, "screen"), (m, "tab_a"), (m, "tab_a_row")]),
          (["b"], [(u, "tab_a_row"), (u, "tab_a"), (m, "tab_b")]),
          ([], [(u, "tab_b")]),
        ]
      ),
      (
        "a guard that fails to evaluate is false",
        [("screen", 0, .always), ("broken", 1, .error)],
        [([], [(m, "screen")]), (["x"], [])]
      ),
      (
        "a pass that changes nothing returns nothing",
        [("panel", 0, .key("shown"))],
        [
          ([], []), (["shown"], [(m, "panel")]), (["shown"], []), ([], [(u, "panel")]),
          ([], []),
        ]
      ),
      (
        "one depth keeps declaration order",
        [("first", 1, .key("k")), ("second", 1, .key("k"))],
        [(["k"], [(m, "first"), (m, "second")]), ([], [(u, "first"), (u, "second")])]
      ),
    ]
    for (n, (name, scopes, steps)) in vectors.enumerated() {
      let viewport = AetherHostState()
      let store = StateStore()
      try apply(
        scopes.map { scope($0.0, $0.1, $0.2) }, screenId: "lifecycle_vector_\(n)",
        viewport: viewport, store: store)
      let keys: Set<String> = Set(
        scopes.compactMap {
          if case .key(let k) = $0.2 { return k }
          return nil
        })
      for (step, (truthy, want)) in steps.enumerated() {
        for k in keys { store.setState(key: k, value: truthy.contains(k) ? "true" : "") }
        let got = LifecycleScopes.decode(viewport.lifecyclePass(store: store))
        XCTAssertEqual(got.map(\.kind), want.map(\.0), "vector '\(name)' step \(step)")
        XCTAssertEqual(got.map(\.scopeId), want.map(\.1), "vector '\(name)' step \(step)")
      }
    }
  }

  /// The settle loop runs mount actions synchronously and in order, re-evaluates the guards their
  /// writes moved, runs unmount commands when a guard turns false, and on leave runs only
  /// teardown scripts.
  func testSettleRunsScopeActionsInsideTheTransaction() throws {
    let viewport = AetherHostState()
    let store = StateStore()
    try apply(
      [
        scope(
          "screen", 0, .always,
          onMount: [setState("open", "true"), script("Aether.state.screen_mounted = 'yes';")],
          onUnmount: [script("Aether.state.torn = 'screen';")]),
        scope(
          "Dialog_0", 1, .key("open"),
          onMount: [setState("draft", "typed")],
          onUnmount: [script("Aether.state.dialog_torn = 'yes';"), setState("draft", "")]),
      ],
      screenId: "lifecycle_settle", viewport: viewport, store: store)
    let trust = RouteTrust(isTrusted: true)
    let settle = {
      LifecycleScopes.settle(
        viewportState: viewport, stateStore: store, navigationListener: nil, layoutCache: nil,
        namespace: "default", trust: trust, scheduler: nil)
    }

    XCTAssertTrue(settle())
    XCTAssertEqual(store.getState(key: "screen_mounted"), "yes")
    XCTAssertEqual(store.getState(key: "draft"), "typed")
    XCTAssertFalse(settle())

    store.setState(key: "open", value: "")
    XCTAssertTrue(settle())
    XCTAssertEqual(store.getState(key: "dialog_torn"), "yes")
    XCTAssertEqual(store.getState(key: "draft"), "")

    store.setState(key: "open", value: "true")
    store.setState(key: "dialog_torn", value: "")
    XCTAssertTrue(settle())
    XCTAssertEqual(store.getState(key: "draft"), "typed")

    LifecycleScopes.leave(
      viewportState: viewport, stateStore: store, navigationListener: nil, layoutCache: nil,
      namespace: "default", trust: trust, scheduler: nil)
    XCTAssertEqual(store.getState(key: "dialog_torn"), "yes")
    XCTAssertEqual(store.getState(key: "torn"), "screen")
    // Leaving runs teardowns only: the dialog's reset command did not run.
    XCTAssertEqual(store.getState(key: "draft"), "typed")
  }

  /// `ActionScheduler`'s command timers (STATE_SEMANTICS.md §11.2): an id replaces, a cancel is
  /// final even for a repeating timer, and leaving the screen ends anonymous timers too.
  @MainActor
  func testCommandTimersReplaceByIdAndCancel() async throws {
    @MainActor final class Counter { var runs = 0 }
    let scheduler = ActionScheduler()
    let first = Counter()
    let second = Counter()
    scheduler.startCommandTimer(id: "poll", intervalMs: 5, repeats: true) { first.runs += 1 }
    scheduler.startCommandTimer(id: "poll", intervalMs: 5, repeats: true) { second.runs += 1 }
    try await Task.sleep(nanoseconds: 150_000_000)
    // A loaded simulator can starve a 5ms timer for the whole 150ms; give it up to two seconds.
    let deadline = Date().addingTimeInterval(2)
    while second.runs < 2, Date() < deadline {
      try await Task.sleep(nanoseconds: 10_000_000)
    }
    XCTAssertEqual(first.runs, 0)
    XCTAssertGreaterThan(second.runs, 1, "pending timers: \(scheduler.pendingCount)")

    scheduler.cancelCommandTimer(id: "poll")
    let stopped = second.runs
    try await Task.sleep(nanoseconds: 60_000_000)
    XCTAssertEqual(second.runs, stopped)

    let anonymous = Counter()
    scheduler.startCommandTimer(id: "", intervalMs: 5, repeats: true) { anonymous.runs += 1 }
    scheduler.cancelCommandTimers()
    try await Task.sleep(nanoseconds: 60_000_000)
    XCTAssertEqual(anonymous.runs, 0)
  }
}
