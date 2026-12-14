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
import Combine
import Foundation
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#endif

/// Regression coverage for the render-invalidation path: how a core state write reaches the
/// canvas (`StateChangeDrain`), which nodes it re-renders (`NodeInvalidationTracker` fed by
/// `StateDependencyRecorder`), how typed bindings are classified and memoised
/// (`UpbBindingPlan` / `renderedBindingValue`), and the smaller registries that used to redraw or
/// re-identify more than they had to (`identifiedSiblings`, `ScrollRegistry`). The `FETCH_RESOURCE` state machine lives here too because its terminal
/// states are what the bound views re-render on.
final class RenderInvalidationTests: XCTestCase {
  private var savedDevMode = false

  override func setUp() {
    super.setUp()
    savedDevMode = RuntimeEnv.shared.isDevMode
    RuntimeEnv.shared.isDevMode = true
    MockURLProtocol.requestHandler = nil
  }

  /// Mirrors `AetherHostTests.tearDown`: the URL mocks are process-global, so a handler or
  /// session left behind here would answer (and be blamed on) another suite's late request.
  override func tearDown() {
    MockURLProtocol.requestHandler = nil
    let injected = urlSessionForServerActions
    urlSessionForServerActions = URLSession.shared
    if injected !== URLSession.shared {
      injected.invalidateAndCancel()
    }
    RuntimeEnv.shared.isDevMode = savedDevMode
    super.tearDown()
  }

  // MARK: - Helpers

  final class Counter {
    var value = 0
  }

  /// Subscribes to `nodeId`'s invalidations and counts them.
  func subscribe(
    _ tracker: NodeInvalidationTracker, _ nodeId: String, into bag: inout Set<AnyCancellable>
  ) -> Counter {
    let counter = Counter()
    tracker.publisher(for: nodeId).sink { _ in counter.value += 1 }.store(in: &bag)
    return counter
  }

  /// Runs everything already enqueued on the main queue (the drain and `ScrollRegistry` both hop
  /// to main asynchronously). Blocks run in FIFO order, so work enqueued before this call has run
  /// by the time it returns.
  func drainMainQueue() {
    let done = expectation(description: "main queue drained")
    DispatchQueue.main.async { done.fulfill() }
    wait(for: [done], timeout: 2.0)
  }

  func installMockSession() {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
  }

  func cmd(
    _ type: Aetherux_Protocol_CommandType,
    _ payload: Aetherux_Protocol_Command.OneOf_Payload? = nil
  ) -> Aetherux_Protocol_Command {
    var c = Aetherux_Protocol_Command()
    c.type = type
    if let payload { c.payload = payload }
    return c
  }

  func box(_ id: String, children: [Aetherux_Protocol_UINode] = [])
    -> Aetherux_Protocol_UINode
  {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = .box
    n.children = children
    return n
  }

  func ident(_ name: String) -> Google_Api_Expr_V1alpha1_Expr {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.identExpr.name = name
    return e
  }

  func stringConst(_ value: String) -> Google_Api_Expr_V1alpha1_Expr {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.constExpr.stringValue = value
    return e
  }

  func call(_ function: String, _ args: [Google_Api_Expr_V1alpha1_Expr])
    -> Google_Api_Expr_V1alpha1_Expr
  {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.callExpr.function = function
    e.callExpr.args = args
    return e
  }

  func select(_ operand: Google_Api_Expr_V1alpha1_Expr, _ field: String)
    -> Google_Api_Expr_V1alpha1_Expr
  {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.selectExpr.operand = operand
    e.selectExpr.field = field
    return e
  }

  func binding(_ key: String, _ ast: Google_Api_Expr_V1alpha1_Expr)
    -> Aetherux_Protocol_StateBinding
  {
    var b = Aetherux_Protocol_StateBinding()
    b.key = key
    b.ast = ast
    return b
  }

  /// A typed background `StyleOverride`: the core styles a node only from these, not from a
  /// string-keyed `backgroundColor` binding.
  func backgroundOverride(_ value: Google_Api_Expr_V1alpha1_Expr)
    -> Aetherux_Protocol_StyleOverride
  {
    var o = Aetherux_Protocol_StyleOverride()
    o.field = .background
    o.value = value
    return o
  }

  private func plan(_ expr: Google_Api_Expr_V1alpha1_Expr) throws -> UpbBindingPlan {
    UpbBindingPlan(astBytes: try expr.serializedData())
  }

  private func describe(_ plan: UpbBindingPlan) -> String {
    switch plan.kind {
    case .stateKey(let key): return "state:" + key
    case .constant(let value): return "const:" + value
    case .expression: return "expr"
    }
  }

  /// Loads `root` through the real Rust core and hands `nodeId` back with its viewport and store.
  /// A `UpbNode` is a handle into the viewport's arena, so reads must stay inside `body`. The
  /// screen is linked first unless `link` is false (a test of a field linking consumes, such as
  /// `classSelectors`).
  func withArenaScreen(
    _ root: Aetherux_Protocol_UINode,
    _ nodeId: String,
    link: Bool = true,
    _ body: (UpbNode, Int64, StateStore) -> Void
  ) {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = link ? TestLinker.link(screen) : try screen.serializedData()
      try applySerializedLayout(bytes: bytes, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("Failed to apply typed screen: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    guard let node = viewportState.findNodeById(nodeId) else {
      XCTFail("Failed to resolve \(nodeId) from the typed screen")
      return
    }
    body(node, vp, stateStore)
    withExtendedLifetime(viewportState) {}
  }

  // MARK: - #1 core writes wake the canvas

  /// A direct core write -- typed `SET_STATE`, a plugin result, a server-action response -- used
  /// to sit in the change queue until something unrelated happened to poll it. The drain is the
  /// single consumer of that queue: the Rust sink wakes it, it pops once per main-queue turn and
  /// fans the batch out.
  func testStateChangeDrainCoalescesCoreWritesIntoOneMainThreadBatch() {
    let store = StateStore()
    let drain = StateChangeDrain.drain(for: store)
    XCTAssertTrue(
      StateChangeDrain.drain(for: store) === drain, "one drain, and therefore one sink, per store")
    var bag = Set<AnyCancellable>()
    var events: [StateChangeDrain.Event] = []
    drain.events.sink { events.append($0) }.store(in: &bag)

    store.setState(key: "ri_a", value: "1")
    store.setState(key: "ri_b", value: "2")
    XCTAssertTrue(store.hasPendingStateChanges())
    XCTAssertTrue(events.isEmpty, "delivery is deferred to the next main-queue turn")
    drainMainQueue()
    XCTAssertEqual(events.count, 1, "two writes before the run loop turned are one batch")
    XCTAssertEqual(events.first?.changes.map { $0.key }, ["ri_a", "ri_b"])
    XCTAssertEqual(events.first?.changes.map { $0.value }, ["1", "2"])
    XCTAssertEqual(events.first?.isDerived, false)
    XCTAssertFalse(store.hasPendingStateChanges())

    // Writing the value a key already holds is not a change and wakes nobody.
    store.setState(key: "ri_a", value: "1")
    XCTAssertFalse(store.hasPendingStateChanges())
    drainMainQueue()
    XCTAssertEqual(events.count, 1)

    // A batch is invisible until commit, then arrives as one burst. A subscriber that drains
    // synchronously gets it, and the deferred pass that follows must not deliver an empty batch.
    store.beginBatch()
    store.setState(key: "ri_c", value: "3")
    store.setState(key: "ri_a", value: "10")
    XCTAssertFalse(store.hasPendingStateChanges(), "nothing is queued until commit")
    store.commitBatch()
    let drained = drain.drainNow()
    XCTAssertEqual(Set(drained.map { $0.key }), ["ri_c", "ri_a"])
    XCTAssertEqual(events.count, 2)
    drainMainQueue()
    XCTAssertEqual(events.count, 2, "the scheduled pass after a synchronous drain found nothing")
    XCTAssertTrue(drain.drainNow().isEmpty)
    XCTAssertEqual(events.count, 2)

    // Derived changes are re-broadcast without touching the queue and are flagged as such, so
    // the subscriber that derived them does not derive again.
    drain.publishDerived([StateChange(key: "ri_d", value: "4")])
    XCTAssertEqual(events.count, 3)
    XCTAssertEqual(events.last?.isDerived, true)
    XCTAssertEqual(events.last?.changes.map { $0.key }, ["ri_d"])
    XCTAssertFalse(store.hasPendingStateChanges())
  }

  /// WS2 2D: a user interaction's writes are delivered in the same main-thread turn with
  /// `optimizedUpdates`, on the next turn without it; a subscriber re-entering `drainNow` from
  /// its handler is deferred to the next pass rather than delivered nested and out of order.
  func testInteractionDrainIsSynchronousAndNotReentrant() {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }

    // No drain registered for the store: the helper must not create one (and start consuming
    // the queue on behalf of nobody).
    let headless = StateStore()
    PerfFlags.optimizedUpdates = true
    headless.setState(key: "ri_headless", value: "1")
    StateChangeDrain.drainAfterUserInteraction(on: headless)
    XCTAssertTrue(headless.hasPendingStateChanges())

    let store = StateStore()
    let drain = StateChangeDrain.drain(for: store)
    var bag = Set<AnyCancellable>()
    var events: [StateChangeDrain.Event] = []
    var nestedResults: [[StateChange]] = []
    drain.events.sink { event in
      events.append(event)
      if event.changes.contains(where: { $0.key == "ri_tap" }) {
        store.setState(key: "ri_nested", value: "1")
        nestedResults.append(drain.drainNow())
      }
    }.store(in: &bag)

    PerfFlags.optimizedUpdates = false
    store.setState(key: "ri_off", value: "1")
    StateChangeDrain.drainAfterUserInteraction(on: store)
    XCTAssertTrue(events.isEmpty, "flag off: delivery stays on the next main-queue turn")
    drainMainQueue()
    XCTAssertEqual(events.count, 1)

    PerfFlags.optimizedUpdates = true
    store.setState(key: "ri_tap", value: "1")
    StateChangeDrain.drainAfterUserInteraction(on: store)
    XCTAssertEqual(events.count, 2, "flag on: delivered in the interaction's own turn")
    XCTAssertEqual(events.last?.changes.map { $0.key }, ["ri_tap"])
    XCTAssertEqual(nestedResults.count, 1)
    XCTAssertTrue(nestedResults[0].isEmpty, "nested drainNow is deferred, not delivered nested")
    drainMainQueue()
    XCTAssertEqual(events.count, 3)
    XCTAssertEqual(events.last?.changes.map { $0.key }, ["ri_nested"])
    XCTAssertFalse(store.hasPendingStateChanges())
  }

  // MARK: - #2 / #3 per-node invalidation

  func testTrackerInvalidatesDeclaredAndObservedDependentsOnly() {
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let a = subscribe(tracker, "a", into: &bag)
    let b = subscribe(tracker, "b", into: &bag)
    tracker.mount(nodeId: "a")
    tracker.mount(nodeId: "b")
    tracker.registerStateKeys(["k1"], for: "a")
    tracker.setObservedKeys(["k2"], for: "b")

    XCTAssertTrue(tracker.invalidate(stateKeys: ["k1"]))
    XCTAssertEqual(a.value, 1)
    XCTAssertEqual(b.value, 0)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["k2"]))
    XCTAssertEqual(a.value, 1)
    XCTAssertEqual(b.value, 1)

    XCTAssertTrue(
      tracker.invalidate(stateKeys: ["nobody"]),
      "a key without dependents is not a structural change; nothing redraws")
    XCTAssertTrue(tracker.invalidate(stateKeys: []))
    XCTAssertEqual(a.value, 1)
    XCTAssertEqual(b.value, 1)

    // Observed keys are replaced wholesale by the next body evaluation; declared keys persist.
    tracker.registerStateKeys(["d"], for: "b")
    tracker.setObservedKeys(["k3"], for: "b")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["k2"]))
    XCTAssertEqual(b.value, 1, "k2 is no longer read by b")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["k3"]))
    XCTAssertEqual(b.value, 2)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["d"]))
    XCTAssertEqual(b.value, 3, "declared keys survive an observed-key replacement")
    tracker.setObservedKeys([], for: "b")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["k3"]))
    XCTAssertEqual(b.value, 3)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["d"]))
    XCTAssertEqual(b.value, 4)

    XCTAssertTrue(tracker.hasEverDepended(on: "k2"))
    XCTAssertFalse(tracker.hasEverDepended(on: "never"))
  }

  func testTrackerWildcardDependentsJoinEveryInvalidation() {
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let wild = subscribe(tracker, "w", into: &bag)
    let plain = subscribe(tracker, "p", into: &bag)
    tracker.mount(nodeId: "w")
    tracker.mount(nodeId: "p")
    tracker.registerStateKeys([NodeInvalidationTracker.wildcardKey], for: "w")
    tracker.registerStateKeys(["only"], for: "p")

    XCTAssertTrue(tracker.invalidate(stateKeys: ["anything"]))
    XCTAssertEqual(wild.value, 1)
    XCTAssertEqual(plain.value, 0)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["only"]))
    XCTAssertEqual(wild.value, 2, "a wildcard dependent also joins targeted invalidations")
    XCTAssertEqual(plain.value, 1)

    // A wildcard picked up by observation is dropped by the next body that reads attributably.
    let observed = subscribe(tracker, "o", into: &bag)
    tracker.mount(nodeId: "o")
    tracker.setObservedKeys([NodeInvalidationTracker.wildcardKey], for: "o")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["x"]))
    XCTAssertEqual(observed.value, 1)
    tracker.setObservedKeys(["x2"], for: "o")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["x"]))
    XCTAssertEqual(observed.value, 1)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["x2"]))
    XCTAssertEqual(observed.value, 2)
  }

  /// SwiftUI can `onAppear` the replacement instance of a node before the outgoing instance's
  /// `onDisappear` (transitions, `.id()` swaps), so a release only tears down on the last one.
  func testTrackerReleaseIsMountCountedAndReportsUnsubscribedDependents() {
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let n = subscribe(tracker, "n", into: &bag)
    tracker.mount(nodeId: "n")
    tracker.mount(nodeId: "n")
    tracker.registerStateKeys(["k"], for: "n")

    tracker.release(nodeId: "n")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["k"]))
    XCTAssertEqual(n.value, 1, "one instance is still mounted, so its dependencies survive")
    XCTAssertTrue(tracker.invalidate(nodeIds: ["n"]))
    XCTAssertEqual(n.value, 2)

    tracker.release(nodeId: "n")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["k"]), "no dependents left: nothing to redraw")
    XCTAssertEqual(n.value, 2)
    XCTAssertFalse(
      tracker.invalidate(nodeIds: ["n"]),
      "a property patch for an unmounted node must fall back to a structural redraw")
    XCTAssertFalse(tracker.invalidate(nodeIds: []))

    // A dependent that registered keys but never subscribed means the tree changed underneath
    // the tracker; the caller must redraw structurally rather than trust the fan-out.
    tracker.mount(nodeId: "ghost")
    tracker.registerStateKeys(["g"], for: "ghost")
    XCTAssertFalse(tracker.invalidate(stateKeys: ["g"]))
    _ = subscribe(tracker, "ghost", into: &bag)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["g"]))
  }

  /// `observedState` inside a body attributes the read to the innermost evaluating scope;
  /// outside any body it is a plain `getState`.
  func testDependencyRecorderAttributesObservedReadsToTheEvaluatingScope() {
    XCTAssertTrue(Thread.isMainThread, "bodies evaluate on main; so does this test")
    let tracker = NodeInvalidationTracker()
    let store = StateStore()
    store.setState(key: "x", value: "1")
    store.setState(key: "y", value: "2")
    store.setState(key: "z", value: "3")
    var bag = Set<AnyCancellable>()
    let outer = subscribe(tracker, "outer", into: &bag)
    let inner = subscribe(tracker, "inner", into: &bag)
    tracker.mount(nodeId: "outer")
    tracker.mount(nodeId: "inner")

    StateDependencyRecorder.begin(scopeId: "outer", tracker: tracker)
    XCTAssertEqual(store.observedState(key: "x"), "1")
    StateDependencyRecorder.begin(scopeId: "inner", tracker: tracker)
    XCTAssertEqual(store.observedState(key: "y"), "2")
    StateDependencyRecorder.end()
    XCTAssertEqual(store.getState(key: "z"), "3", "getState is deliberately not recorded")
    XCTAssertNil(store.observedState(key: "absent"), "an absent key is still a dependency")
    StateDependencyRecorder.end()

    XCTAssertTrue(tracker.invalidate(stateKeys: ["x"]))
    XCTAssertEqual(outer.value, 1)
    XCTAssertEqual(inner.value, 0)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["y"]))
    XCTAssertEqual(outer.value, 1, "a nested scope's reads belong to the nested scope")
    XCTAssertEqual(inner.value, 1)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["z"]))
    XCTAssertEqual(outer.value, 1)
    XCTAssertEqual(inner.value, 1)
    XCTAssertTrue(tracker.invalidate(stateKeys: ["absent"]))
    XCTAssertEqual(outer.value, 2, "a key first read while absent re-renders once it is written")

    XCTAssertEqual(store.observedState(key: "z"), "3")
    XCTAssertFalse(tracker.hasEverDepended(on: "z"), "outside a frame nothing is recorded")
  }

  // MARK: - #4 stable ForEach identity

  func testIdentifiedSiblingsKeepAuthoredIdsAndFallBackForBlankOrDuplicateOnes() {
    let root = box("root", children: [box("a"), box(""), box("a"), box("b")])
    withArenaScreen(root, "root") { node, vp, _ in
      let kids = node.children
      XCTAssertEqual(kids.map { $0.id }, ["a", "", "a", "b"], "the arena keeps authored ids as is")
      let identified = identifiedSiblings(kids, vp: vp)
      XCTAssertEqual(identified.map { $0.id }, ["a", "\u{1}1:0", "\u{1}2:0", "b"])
      XCTAssertEqual(identified.map { $0.anchorId }, ["a", "\u{1}1:0", "\u{1}2:0", "b"])
      XCTAssertEqual(identified.map { $0.index }, [0, 1, 2, 3])
      XCTAssertEqual(identified.map { $0.node.id }, ["a", "", "a", "b"])
      XCTAssertEqual(
        Set(identified.map { $0.id }).count, identified.count, "ForEach never sees a duplicate")
    }
    XCTAssertTrue(identifiedSiblings([]).isEmpty)
  }

  func testIsCompilerAutoIdDistinguishesCompilerIdsFromAuthoredIds() {
    XCTAssertTrue(isCompilerAutoId("n_000000"))
    XCTAssertTrue(isCompilerAutoId("n_4F9aZ1"))
    XCTAssertTrue(isCompilerAutoId("n_zzzzzz"))
    XCTAssertFalse(isCompilerAutoId(""))
    XCTAssertFalse(isCompilerAutoId("n_"))
    XCTAssertFalse(isCompilerAutoId("n_1"))
    XCTAssertFalse(isCompilerAutoId("n_1234567"))
    XCTAssertFalse(isCompilerAutoId("n_123_56"))
    XCTAssertFalse(isCompilerAutoId("node_0"))
    XCTAssertFalse(isCompilerAutoId("node_user"))
    XCTAssertFalse(isCompilerAutoId("item_0"))
    XCTAssertFalse(isCompilerAutoId("list:0:n_000001"))

    let root = box(
      "root",
      children: [
        box("n_000010"),
        box("authored_row"),
        box("node_user"),
      ]
    )
    withArenaScreen(root, "root") { node, vp, _ in
      let identified = identifiedSiblings(node.children, vp: vp)
      XCTAssertEqual(
        identified.map { $0.id },
        ["\u{1}0:0", "authored_row", "node_user"],
        "compiler auto-ids fall back to structural slot keys while authored ids are preserved"
      )
    }
  }

  func testSetDeclaredStateKeysReplacesDependenciesOnInPlaceSlotReuse() {
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let hits = subscribe(tracker, "node_3", into: &bag)
    tracker.mount(nodeId: "node_3")
    tracker.setDeclaredStateKeys(["routeA_key"], for: "node_3")

    XCTAssertTrue(tracker.invalidate(stateKeys: ["routeA_key"]))
    XCTAssertEqual(hits.value, 1)

    // Simulate in-place slot reuse across routes where the incoming node also has id "node_3"
    // but declares a different state key.
    tracker.setDeclaredStateKeys(["routeB_key"], for: "node_3")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["routeA_key"]))
    XCTAssertEqual(hits.value, 1, "previous route's declared key was replaced")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["routeB_key"]))
    XCTAssertEqual(hits.value, 2, "new route's declared key fires the reused slot")
  }

  // MARK: - #20 class names read through the viewport pointer

  func testClassNamesReadThroughTheViewportPointer() {
    let arenaId = "ri_vp_" + UUID().uuidString
    var root = box(arenaId)
    root.classSelectors = ["card", "muted"]
    // Unlinked: linking resolves static classes into the node's style set and drops them.
    withArenaScreen(root, arenaId, link: false) { node, vp, _ in
      XCTAssertEqual(node.id(vp: vp), arenaId)
      XCTAssertEqual(node.classNames(vp: vp), ["card", "muted"])
      XCTAssertEqual(node.classNames(vp: vp), node.classNames)
    }
  }

  // MARK: - #7b linked styles are materialized by the core, never resolved at draw time

  /// The compiler's style linker resolved every class (inline values included) into a `StyleSet`
  /// and enumerated the class lists a `TOGGLE_CLASS` can produce into a `style_switch`. The core
  /// materializes the chosen set into the typed styles at mount and again on every
  /// `class.<id>.<cls>` write, so the canvas reads the merged node exactly as Android does. This
  /// pins what the canvas relies on: the base set lands in the typed styles, the hover combo is
  /// typed on the node, and a toggle write flips the typed style through the same path.
  func testLinkedStylesAreMaterializedIntoTheNodeAtMount() throws {
    let suffix = UUID().uuidString.prefix(8).lowercased()
    let baseClass = "ri-fold-\(suffix)"
    let toggledClass = "ri-fold-on-\(suffix)"
    let nodeId = "ri_fold_\(suffix)"

    // Facets: padding 24 (the inline value already won in the linker) and three backgrounds.
    var layout = Aetherux_Protocol_LayoutFacet()
    layout.padding.left.dp = 24
    var paints: [Aetherux_Protocol_PaintFacet] = []
    for argb: UInt32 in [0xFF22_4466, 0xFF44_6688, 0xFF99_8877] {
      var paint = Aetherux_Protocol_PaintFacet()
      paint.backgroundColor.argb = argb
      paints.append(paint)
    }
    func ref(layout: UInt32, paint: UInt32) -> Aetherux_Protocol_StyleRef {
      var r = Aetherux_Protocol_StyleRef()
      r.layout = layout
      r.paint = paint
      return r
    }
    var baseSet = Aetherux_Protocol_StyleSet()
    baseSet.interactionStates = 4  // hover
    baseSet.combos = [ref(layout: 1, paint: 1), ref(layout: 1, paint: 2)]
    var toggledSet = Aetherux_Protocol_StyleSet()
    toggledSet.combos = [ref(layout: 1, paint: 3)]
    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "ri-fold-\(suffix)"
    table.layouts = [layout]
    table.paints = paints
    table.sets = [baseSet, toggledSet]
    XCTAssertTrue(StyleTables.load(table))

    func styleCase(_ key: String, _ style: UInt32) -> Aetherux_Protocol_StyleCase {
      var c = Aetherux_Protocol_StyleCase()
      c.key = key
      c.style = style
      return c
    }
    var root = box(nodeId)
    root.classSelectors = [baseClass]
    root.style = 1
    root.styleSwitch.cases = [
      styleCase("\(baseClass)|", 1),
      styleCase("\(baseClass) \(toggledClass)|", 2),
    ]
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    // Already linked: its nodes name sets in the table this test loads.
    try applySerializedLayout(
      bytes: try screen.serializedData(), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    let node = try XCTUnwrap(viewportState.findNodeById(nodeId))

    XCTAssertTrue(node.hasLayoutStyleBackgroundColorArgb(vp: vp))
    XCTAssertEqual(UInt32(bitPattern: node.layoutStyleBackgroundColorArgb(vp: vp)), 0xFF22_4466)
    XCTAssertEqual(node.paddingLeftCgFloat(vp: vp), 24)
    XCTAssertTrue(node.hoverStyle(vp: vp).isValid, "the hover combo is typed on the node")

    // A TOGGLE_CLASS write reaches the typed style through the same core path; nothing on the
    // render side has to look the class up for it to show.
    _ = try viewportState.applyDataUpdate(updates: ["class.\(nodeId).\(toggledClass)": "true"])
    XCTAssertEqual(UInt32(bitPattern: node.layoutStyleBackgroundColorArgb(vp: vp)), 0xFF99_8877)
    XCTAssertEqual(node.paddingLeftCgFloat(vp: vp), 24)
    _ = try viewportState.applyDataUpdate(updates: ["class.\(nodeId).\(toggledClass)": "false"])
    XCTAssertEqual(UInt32(bitPattern: node.layoutStyleBackgroundColorArgb(vp: vp)), 0xFF22_4466)
    withExtendedLifetime(viewportState) {}
  }

  // MARK: - #20 binding plans and expression memoisation

  func testEvaluatorStateKeysMirrorTheRustIdentifierNormalisation() {
    XCTAssertEqual(
      aetherEvaluatorStateKeys(forIdentifier: "Aether.sys.theme"), ["sys.theme", "sys"])
    XCTAssertEqual(
      aetherEvaluatorStateKeys(forIdentifier: "Aether.state.user.name"), ["user.name", "user"])
    XCTAssertEqual(aetherEvaluatorStateKeys(forIdentifier: "state.count"), ["count"])
    XCTAssertEqual(aetherEvaluatorStateKeys(forIdentifier: "plain"), ["plain"])
    XCTAssertEqual(aetherEvaluatorStateKeys(forIdentifier: "Aether.state."), [])
    XCTAssertEqual(
      aetherEvaluatorStateKeys(forIdentifier: "js:compute"), ["js:compute"],
      "there is no script form: a `js:` spelling is an ordinary key")
  }

  func testBindingPlanClassifiesBareReadsConstantsAndExpressions() throws {
    XCTAssertEqual(describe(try plan(ident("user.name"))), "state:user.name")
    XCTAssertEqual(try plan(ident("user.name")).dependencies, [])
    XCTAssertEqual(describe(try plan(select(ident("profile"), "name"))), "state:profile.name")
    XCTAssertEqual(describe(try plan(stringConst("Hello"))), "const:Hello")
    XCTAssertEqual(describe(try plan(stringConst(""))), "const:", "an empty constant is a constant")

    let concat = try plan(call("_+_", [ident("first"), ident("Aether.state.last")]))
    XCTAssertEqual(describe(concat), "expr")
    XCTAssertEqual(concat.dependencies, ["first", "last"], "sorted, evaluator-normalised reads")

    XCTAssertEqual(
      try plan(call("_+_", [ident("user.name"), stringConst("!")])).dependencies,
      ["user", "user.name"], "a dotted read may resolve as the flat key or via its root object")
    XCTAssertEqual(
      try plan(call("_==_", [ident("Aether.sys.theme"), stringConst("dark")])).dependencies,
      ["sys", "sys.theme"])
    XCTAssertEqual(
      try plan(call("size", [select(ident("state.items"), "list")])).dependencies, ["items"],
      "a select chain reads its root identifier")

    XCTAssertNil(try plan(call("now", [])).dependencies, "volatile: evaluated on every render")
    XCTAssertEqual(
      try plan(call("_+_", [ident("js:compute"), stringConst("x")])).dependencies,
      ["js:compute"], "a `js:` spelling is an ordinary, attributable key")
    let garbage = UpbBindingPlan(astBytes: Data([0xFF, 0xFF, 0xFF]))
    XCTAssertEqual(describe(garbage), "expr")
    XCTAssertNil(garbage.dependencies, "an undecodable AST falls back to evaluating every time")
  }

  /// SwiftUI compares an `Equatable` view before re-evaluating its body: two `RenderSwiftUINode`
  /// values for the same arena node in the same slot are equal, so a container re-render leaves
  /// its unchanged children alone; a re-minted handle or a different slot is not.
  func testRenderSwiftUINodeEqualityTracksHandleAndSlotOnly() {
    let root = box("root", children: [box("a"), box("b")])
    withArenaScreen(root, "root") { rootNode, vp, store in
      let a = upbFindById(vp: vp, id: "a")
      let b = upbFindById(vp: vp, id: "b")
      let viewportState = AetherHostState()
      func render(_ node: UpbNode, index: Int? = 0, width: CGFloat? = nil) -> RenderSwiftUINode {
        RenderSwiftUINode(
          node: node, viewportState: viewportState, stateStore: store,
          navigationListener: nil, parentType: .box, parentDirection: STACK_DIRECTION_UNSPECIFIED,
          parent: rootNode,
          parentWidth: width, parentHeight: nil, siblingIndex: index)
      }
      XCTAssertEqual(render(a), render(a))
      XCTAssertNotEqual(render(a), render(b), "a different node")
      XCTAssertNotEqual(render(a), render(a, index: 1), "a different slot")
      XCTAssertNotEqual(render(a), render(a, width: 320), "a different parent width")
      XCTAssertNotEqual(
        render(a),
        RenderSwiftUINode(
          node: a, viewportState: viewportState, stateStore: StateStore(),
          navigationListener: nil, parentType: .box, parent: rootNode, siblingIndex: 0),
        "a different store")
    }
  }

  /// A text expression over a repeater's loop variable (`thread.a ? thread.a : thread.b`) can't be
  /// evaluated on the client, which has no row scope: with `coreValueFallback` it returns nil, so
  /// the renderer shows the value the core applied to the node, as a bare `thread.subject` read
  /// already does.
  func testTextExpressionOverAnUnknownRootFallsBackToTheCoreValue() {
    var text = Aetherux_Protocol_UINode()
    text.id = "sender"
    text.type = .text
    // The compiled form: field selections on the loop variable.
    let thread = ident("thread")
    text.stateBindings = [
      binding(
        "text",
        call(
          "_?_:_",
          [select(thread, "participantsDisplay"), select(thread, "participantsDisplay"),
            select(thread, "senderName")]))
    ]
    withArenaScreen(box("root", children: [text]), "sender") { node, _, store in
      XCTAssertEqual(node.bindingPlans["text"]?.dependencies?.contains("thread"), true)
      XCTAssertNil(
        renderedBindingValue(
          firstOf: ["value", "text"], of: node, stateStore: store, coreValueFallback: true),
        "a loop variable the store doesn't hold leaves the core's value in place")

      // A store that does hold the root evaluates on the client, as before.
      store.setState(key: "thread", value: #"{"participantsDisplay":"","senderName":"Ada"}"#)
      XCTAssertEqual(
        renderedBindingValue(
          firstOf: ["value", "text"], of: node, stateStore: store, coreValueFallback: true),
        "Ada")
    }
  }

  /// A binding the core marked `reads_row_scope` (a list row's text over its loop variable) always
  /// shows the core's value with the fallback on, even when the store holds a key with the loop
  /// variable's name (`item`).
  func testRowScopedBindingUsesTheCoreValueEvenWhenTheStoreHoldsTheName() throws {
    var label = Aetherux_Protocol_UINode()
    label.id = "row_label"
    label.type = .text
    label.stateBindings = [
      binding("text", call("_+_", [stringConst("#"), select(ident("item"), "title")]))
    ]
    var info = Aetherux_Protocol_RepeaterInfo()
    info.itemsStateKey = "items"
    info.itemVariableName = "item"
    var each = Aetherux_Protocol_UINode()
    each.id = "list"
    each.type = .each
    each.repeater = info
    each.children = [label]
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("root", children: [each])

    let viewportState = AetherHostState()
    let store = StateStore()
    store.setState(key: "items", value: #"[{"title":"row"}]"#)
    store.setState(key: "item", value: #"{"title":"global"}"#)
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: store)
    let node = try XCTUnwrap(viewportState.findNodeById("list:0:row_label"))
    XCTAssertEqual(node.bindingPlans["text"]?.readsRowScope, true)
    XCTAssertNil(
      renderedBindingValue(
        firstOf: ["value", "text"], of: node, stateStore: store, coreValueFallback: true))
    let vp = viewportState.getRawPointerOrZero()
    XCTAssertEqual(node.textValueStr(vp: vp), "#row", "the core applied the row's value")
    withExtendedLifetime(viewportState) {}
  }

  /// A list row's bare read of its loop variable (`checked={item.done}`) names no state key, so
  /// the control renders the core-applied value instead of reading a store key `item.done`; the
  /// same read outside a row still binds the state key.
  func testRowScopedBareReadIsNotAStateKeyBinding() throws {
    var check = Aetherux_Protocol_UINode()
    check.id = "done"
    check.type = .checkbox
    check.stateBindings = [binding("checked", ident("item.done"))]
    var info = Aetherux_Protocol_RepeaterInfo()
    info.itemsStateKey = "items"
    info.itemVariableName = "item"
    var each = Aetherux_Protocol_UINode()
    each.id = "list"
    each.type = .each
    each.repeater = info
    each.children = [check]
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("root", children: [each])

    let viewportState = AetherHostState()
    let store = StateStore()
    store.setState(key: "items", value: #"[{"done":true}]"#)
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: store)
    let vp = viewportState.getRawPointerOrZero()
    let row = try XCTUnwrap(viewportState.findNodeById("list:0:done"))
    XCTAssertNil(row.stateBinding(key: "checked", vp: vp))
    XCTAssertNil(row.stateBindings["checked"])
    withExtendedLifetime(viewportState) {}

    var plain = Aetherux_Protocol_UINode()
    plain.id = "plain"
    plain.type = .checkbox
    plain.stateBindings = [binding("checked", ident("agree"))]
    withArenaScreen(box("root", children: [plain]), "plain") { node, vp, _ in
      XCTAssertEqual(node.stateBinding(key: "checked", vp: vp), "agree")
    }
  }

  /// A core-evaluated visibility string (a row dialog's `visible` expression) is open unless it's
  /// empty, `false`, `0` or `null`.
  func testCoreEvaluatedVisibilityTruthiness() {
    XCTAssertTrue(isTruthyVisibility("true"))
    XCTAssertTrue(isTruthyVisibility("1"))
    XCTAssertTrue(isTruthyVisibility("3"))
    XCTAssertFalse(isTruthyVisibility("false"))
    XCTAssertFalse(isTruthyVisibility("0"))
    XCTAssertFalse(isTruthyVisibility(""))
    XCTAssertFalse(isTruthyVisibility(nil))
  }

  /// A flat dotted key (`form.email` set, `form` never set) is a held root: a non-row expression
  /// over it still evaluates on the client with the fallback on.
  func testFlatDottedKeyIsAHeldRootForTheCoreValueFallback() {
    var text = Aetherux_Protocol_UINode()
    text.id = "email"
    text.type = .text
    text.stateBindings = [
      binding("text", call("_+_", [stringConst("to: "), ident("form.email")]))
    ]
    withArenaScreen(box("root", children: [text]), "email") { node, _, store in
      store.setState(key: "form.email", value: "ada@example.com")
      XCTAssertEqual(
        renderedBindingValue(
          firstOf: ["value", "text"], of: node, stateStore: store, coreValueFallback: true),
        "to: ada@example.com")
    }
  }

  /// Cheap plans never touch the engine; an expression is evaluated once per distinct set of
  /// inputs, and its attributable reads are dependencies of the body that rendered it.
  func testRenderedBindingValueServesPlansWithoutTheEngineAndMemoisesExpressions() {
    var text = Aetherux_Protocol_UINode()
    text.id = "greeting"
    text.type = .text
    text.stateBindings = [
      binding("text", call("_+_", [ident("first"), ident("last")])),
      binding("value", ident("first")),
      binding("label", stringConst("Hello")),
    ]
    withArenaScreen(box("root", children: [text]), "greeting") { node, _, store in
      store.setState(key: "first", value: "Ada")
      store.setState(key: "last", value: "Lovelace")

      let plans = node.bindingPlans
      XCTAssertEqual(plans.count, 3)
      XCTAssertEqual(plans["text"].map { describe($0) }, "expr")
      XCTAssertEqual(plans["text"]?.dependencies, ["first", "last"])
      XCTAssertEqual(plans["value"].map { describe($0) }, "state:first")
      XCTAssertEqual(plans["label"].map { describe($0) }, "const:Hello")
      XCTAssertTrue(node.declaredStateDependencies.isSuperset(of: ["first", "last"]))
      XCTAssertFalse(node.declaredStateDependencies.contains(UpbNode.wildcardStateDependency))

      XCTAssertEqual(
        renderedBindingValue("value", of: node, stateStore: store), "Ada")
      XCTAssertEqual(
        renderedBindingValue("label", of: node, stateStore: store), "Hello")
      XCTAssertNil(renderedBindingValue("missing", of: node, stateStore: store))
      XCTAssertEqual(
        renderedBindingValue(
          firstOf: ["nope", "value", "label"], of: node, stateStore: store),
        "Ada")

      XCTAssertEqual(
        renderedBindingValue("text", of: node, stateStore: store), "AdaLovelace")

      // The memo records the inputs the engine saw. Poison its result: while those inputs are
      // unchanged the renderer must serve the memo and never consult the engine.
      guard var perNode = UpbBindingResultsCache.value(handle: node.handle, stamp: node.editStamp),
        let entry = perNode["text"]
      else {
        XCTFail("an expression evaluation must populate the per-node memo")
        return
      }
      XCTAssertEqual(entry.inputs, ["Ada", "Lovelace"])
      XCTAssertEqual(entry.storeId, ObjectIdentifier(store))
      XCTAssertEqual(entry.result, "AdaLovelace")
      perNode["text"] = UpbBindingEvaluation(
        storeId: entry.storeId, inputs: entry.inputs, result: "SENTINEL")
      UpbBindingResultsCache.setValue(perNode, handle: node.handle, stamp: node.editStamp)
      XCTAssertEqual(
        renderedBindingValue("text", of: node, stateStore: store), "SENTINEL",
        "same inputs: the memo is served, the engine is not run")

      // One input changes: the engine runs again and the memo is replaced.
      store.setState(key: "last", value: "Byron")
      XCTAssertEqual(
        renderedBindingValue("text", of: node, stateStore: store), "AdaByron")
      XCTAssertEqual(
        UpbBindingResultsCache.value(handle: node.handle, stamp: node.editStamp)?["text"]?.inputs,
        ["Ada", "Byron"])

      // Another store with identical values is a different evaluation (the memo is per store).
      let other = StateStore()
      other.setState(key: "first", value: "Ada")
      other.setState(key: "last", value: "Byron")
      XCTAssertEqual(
        renderedBindingValue("text", of: node, stateStore: other), "AdaByron")
      XCTAssertEqual(
        UpbBindingResultsCache.value(handle: node.handle, stamp: node.editStamp)?["text"]?.storeId,
        ObjectIdentifier(other))

      // Both the bare read and the expression's attributable reads are dependencies of the body
      // that rendered them, memo hit or not.
      let tracker = NodeInvalidationTracker()
      var bag = Set<AnyCancellable>()
      let counter = subscribe(tracker, "greeting", into: &bag)
      tracker.mount(nodeId: "greeting")
      StateDependencyRecorder.begin(scopeId: "greeting", tracker: tracker)
      _ = renderedBindingValue("text", of: node, stateStore: store)
      _ = renderedBindingValue("value", of: node, stateStore: store)
      _ = renderedBindingValue("label", of: node, stateStore: store)
      StateDependencyRecorder.end()
      XCTAssertTrue(tracker.invalidate(stateKeys: ["last"]))
      XCTAssertEqual(counter.value, 1)
      XCTAssertTrue(tracker.invalidate(stateKeys: ["first"]))
      XCTAssertEqual(counter.value, 2)
      XCTAssertTrue(tracker.invalidate(stateKeys: ["unrelated"]))
      XCTAssertEqual(counter.value, 2)
    }
  }

  // MARK: - #37 anchors fan out per viewport

  func testScrollRegistryFansOutPerViewportAndClearsPerScrollView() {
    let registry = ScrollRegistry.shared
    let viewportId = "ri_vp_" + UUID().uuidString
    let otherViewport = viewportId + "_other"
    defer {
      registry.clear(viewportId: viewportId)
      registry.clear(viewportId: otherViewport)
    }
    var outer: [String] = []
    var inner: [String] = []
    var foreign: [String] = []
    registry.registerScrollCallback(viewportId: viewportId, scrollKey: "outer") { outer.append($0) }
    registry.registerScrollCallback(viewportId: viewportId, scrollKey: "inner") { inner.append($0) }
    registry.registerScrollCallback(viewportId: otherViewport, scrollKey: "outer") {
      foreign.append($0)
    }
    XCTAssertEqual(registry.registeredCount(viewportId: viewportId), 2)
    XCTAssertEqual(registry.registeredCount(viewportId: otherViewport), 1)

    registry.scrollToAnchor(viewportId: viewportId, anchorId: "faq")
    drainMainQueue()
    XCTAssertEqual(outer, ["faq"])
    XCTAssertEqual(inner, ["faq"], "every scroll view is asked; a proxy ignores ids it lacks")
    XCTAssertEqual(foreign, [])

    // The inner scroll view disappears: the outer one keeps anchor support for the screen.
    registry.clear(viewportId: viewportId, scrollKey: "inner")
    XCTAssertEqual(registry.registeredCount(viewportId: viewportId), 1)
    registry.scrollToAnchor(viewportId: viewportId, anchorId: "top")
    drainMainQueue()
    XCTAssertEqual(outer, ["faq", "top"])
    XCTAssertEqual(inner, ["faq"])

    // Re-registering the same key replaces the callback rather than adding a second one.
    registry.registerScrollCallback(viewportId: viewportId, scrollKey: "outer") {
      outer.append("v2:" + $0)
    }
    XCTAssertEqual(registry.registeredCount(viewportId: viewportId), 1)
    registry.scrollToAnchor(viewportId: viewportId, anchorId: "end")
    drainMainQueue()
    XCTAssertEqual(outer, ["faq", "top", "v2:end"])

    // Canvas teardown drops the whole viewport and nothing else.
    registry.clear(viewportId: viewportId)
    XCTAssertEqual(registry.registeredCount(viewportId: viewportId), 0)
    XCTAssertEqual(registry.registeredCount(viewportId: otherViewport), 1)
    registry.scrollToAnchor(viewportId: viewportId, anchorId: "gone")
    drainMainQueue()
    XCTAssertEqual(outer, ["faq", "top", "v2:end"])
    XCTAssertEqual(foreign, [])
  }

}

/// A generation-tagged arena handle, as `UpbHandleMemo` keys them: `(generation << 32) | index`.
func memoHandle(_ generation: UInt32, _ index: UInt32) -> Int64 {
  Int64(bitPattern: (UInt64(generation) << 32) | UInt64(index))
}
