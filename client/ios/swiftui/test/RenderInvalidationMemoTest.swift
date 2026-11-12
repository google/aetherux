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

@testable import aether_client_ios_sdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// FETCH_RESOURCE's state machine, per-generation handle memos, render flags and fast
// reconciliation.
extension RenderInvalidationTests {

  private func waitUntil(
    timeout: TimeInterval = 3.0, _ what: String = "condition", _ condition: () -> Bool
  ) async {
    let start = Date()
    while Date().timeIntervalSince(start) < timeout {
      if condition() { return }
      try? await Task.sleep(nanoseconds: 10_000_000)
    }
    XCTFail("\(what) not met within \(timeout)s")
  }

  // MARK: - #7 FETCH_RESOURCE drives a real state machine

  func testFetchResourceLoadsCachesAndServesTheCacheOnTheNextFetch() async {
    let store = StateStore()
    let resourceId = "feed_" + String(UUID().uuidString.prefix(8))
    let prefix = "resource.\(resourceId)."
    let body = "{\"items\":[1,2,3]}"
    installMockSession()
    let requests = Counter()
    MockURLProtocol.requestHandler = { request in
      requests.value += 1
      XCTAssertEqual(request.httpMethod, "GET")
      XCTAssertEqual(request.url?.path, "/resources/feed.json")
      XCTAssertNil(request.httpBody, "a resource fetch carries no JSON body")
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (response, body.data(using: .utf8)!)
    }

    var p = Aetherux_Protocol_FetchResourceParams()
    p.resourceID = resourceId
    p.url = "/resources/feed.json"
    p.forceRefetch = true
    handleProtoCommand(
      cmd(.fetchResource, .fetchResourceParams(p)), stateStore: store, navigationListener: nil,
      trust: .hostOwned)
    XCTAssertEqual(
      store.getState(key: prefix + "status"), "loading", "the loading state publishes synchronously"
    )
    XCTAssertEqual(store.getState(key: prefix + "url"), "/resources/feed.json")
    XCTAssertEqual(store.getState(key: prefix + "forceRefetch"), "true")

    await waitUntil("loaded") { store.getState(key: prefix + "status") == "loaded" }
    XCTAssertEqual(store.getState(key: prefix + "data"), body)
    XCTAssertEqual(store.getState(key: prefix + "error"), "")
    XCTAssertEqual(ResourceCacheManager.shared.get(resourceId: resourceId)?.body, Data(body.utf8))
    XCTAssertEqual(requests.value, 1)

    // Without force_refetch the cached body is served synchronously and nothing hits the network.
    MockURLProtocol.requestHandler = { _ in
      XCTFail("a cached resource must not be fetched again")
      throw URLError(.cancelled)
    }
    var again = p
    again.forceRefetch = false
    store.setState(key: prefix + "status", value: "stale")
    handleProtoCommand(
      cmd(.fetchResource, .fetchResourceParams(again)), stateStore: store,
      navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(store.getState(key: prefix + "status"), "loaded")
    XCTAssertEqual(store.getState(key: prefix + "data"), body)
    XCTAssertEqual(store.getState(key: prefix + "forceRefetch"), "false")
    try? await Task.sleep(nanoseconds: 100_000_000)
    XCTAssertEqual(requests.value, 1)
    _ = ResourceCacheManager.shared.invalidate(tagPattern: resourceId)
  }

  func testFetchResourceFailureRecordsErrorKeepsOldDataAndCachesNothing() async {
    let store = StateStore()
    let resourceId = "broken_" + String(UUID().uuidString.prefix(8))
    let prefix = "resource.\(resourceId)."
    store.setState(key: prefix + "data", value: "previous")
    installMockSession()
    MockURLProtocol.requestHandler = { request in
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 503, httpVersion: nil, headerFields: nil)!
      return (response, "oops".data(using: .utf8)!)
    }

    var p = Aetherux_Protocol_FetchResourceParams()
    p.resourceID = resourceId
    p.url = "/resources/broken.json"
    p.forceRefetch = true
    handleProtoCommand(
      cmd(.fetchResource, .fetchResourceParams(p)), stateStore: store, navigationListener: nil,
      trust: .hostOwned)
    XCTAssertEqual(store.getState(key: prefix + "status"), "loading")

    await waitUntil("error after 503") { store.getState(key: prefix + "status") == "error" }
    XCTAssertEqual(store.getState(key: prefix + "error"), "HTTP 503 Service Unavailable")
    XCTAssertEqual(
      store.getState(key: prefix + "data"), "previous", "a failed fetch leaves the last good body")
    XCTAssertNil(
      ResourceCacheManager.shared.get(resourceId: resourceId), "a failure must not poison the cache"
    )

    // Nothing was cached, so the next fetch retries even without force_refetch; a transport
    // failure lands in the same terminal state.
    let attempts = Counter()
    MockURLProtocol.requestHandler = { _ in
      attempts.value += 1
      throw URLError(.notConnectedToInternet)
    }
    p.forceRefetch = false
    handleProtoCommand(
      cmd(.fetchResource, .fetchResourceParams(p)), stateStore: store, navigationListener: nil,
      trust: .hostOwned)
    XCTAssertEqual(store.getState(key: prefix + "status"), "loading", "not cached: fetched again")
    await waitUntil("error after transport failure") {
      store.getState(key: prefix + "status") == "error"
    }
    XCTAssertEqual(attempts.value, 1)
    XCTAssertFalse((store.getState(key: prefix + "error") ?? "").isEmpty)
    XCTAssertEqual(store.getState(key: prefix + "data"), "previous")
    XCTAssertNil(ResourceCacheManager.shared.get(resourceId: resourceId))

    // A fetch without a resource id has nowhere to land: nothing is written or requested.
    var anonymous = Aetherux_Protocol_FetchResourceParams()
    anonymous.url = "/resources/anonymous.json"
    anonymous.forceRefetch = true
    handleProtoCommand(
      cmd(.fetchResource, .fetchResourceParams(anonymous)), stateStore: store,
      navigationListener: nil, trust: .hostOwned)
    try? await Task.sleep(nanoseconds: 100_000_000)
    XCTAssertEqual(attempts.value, 1)
    XCTAssertNil(store.getState(key: "resource..status"))
  }

  // MARK: - #10 handle memo eviction is per generation

  /// `UpbHandleMemo` keeps the newest `retainedGenerations` generations, drops the oldest one
  /// wholesale when a newer one arrives, replaces in place through `setValue`, and starts over
  /// with only the current generation when it reaches `maxEntries`.
  func testHandleMemoEvictsWholeGenerationsAndResetsAtCapacity() {
    let memo = UpbHandleMemo<String>(retainedGenerations: 2, maxEntries: 5)
    var computed = 0
    func value(_ generation: UInt32, _ index: UInt32) -> String {
      memo.getOrCompute(handle: memoHandle(generation, index)) {
        computed += 1
        return "g\(generation)i\(index)"
      }
    }

    XCTAssertNil(memo.value(handle: memoHandle(1, 0)))
    XCTAssertEqual(value(1, 0), "g1i0")
    XCTAssertEqual(value(1, 0), "g1i0")
    XCTAssertEqual(computed, 1, "a second read is memoised")
    XCTAssertEqual(value(1, 1), "g1i1")
    XCTAssertEqual(value(2, 0), "g2i0")
    XCTAssertEqual(computed, 3)
    XCTAssertEqual(memo.value(handle: memoHandle(1, 0)), "g1i0", "two generations are retained")
    XCTAssertEqual(memo.value(handle: memoHandle(1, 1)), "g1i1")

    // A third generation evicts the oldest one wholesale and leaves the middle one alone.
    XCTAssertEqual(value(3, 0), "g3i0")
    XCTAssertNil(memo.value(handle: memoHandle(1, 0)))
    XCTAssertNil(memo.value(handle: memoHandle(1, 1)))
    XCTAssertEqual(memo.value(handle: memoHandle(2, 0)), "g2i0")
    XCTAssertEqual(memo.value(handle: memoHandle(3, 0)), "g3i0")

    // Generation 1 coming back makes it the newest again, so generation 2 goes next.
    XCTAssertEqual(value(1, 0), "g1i0")
    XCTAssertEqual(computed, 5, "an evicted entry is recomputed")
    XCTAssertNil(memo.value(handle: memoHandle(2, 0)))
    XCTAssertEqual(memo.value(handle: memoHandle(3, 0)), "g3i0")

    // `setValue` replaces in place; the entry still counts once.
    memo.setValue("replaced", handle: memoHandle(3, 0))
    XCTAssertEqual(memo.value(handle: memoHandle(3, 0)), "replaced")
    XCTAssertEqual(value(3, 0), "replaced")
    XCTAssertEqual(computed, 5)

    // Fill to capacity (gen 3: 0-3, gen 1: 0). Re-setting an existing handle at capacity keeps
    // everything; a new handle resets the memo to just its own generation.
    XCTAssertEqual(value(3, 1), "g3i1")
    XCTAssertEqual(value(3, 2), "g3i2")
    XCTAssertEqual(value(3, 3), "g3i3")
    XCTAssertEqual(computed, 8)
    memo.setValue("still here", handle: memoHandle(1, 0))
    XCTAssertEqual(memo.value(handle: memoHandle(1, 0)), "still here")
    XCTAssertEqual(memo.value(handle: memoHandle(3, 3)), "g3i3")
    XCTAssertEqual(value(3, 4), "g3i4")
    XCTAssertEqual(computed, 9)
    XCTAssertNil(memo.value(handle: memoHandle(1, 0)), "capacity reset drops other generations")
    XCTAssertNil(memo.value(handle: memoHandle(3, 0)), "and the current generation's old entries")
    XCTAssertNil(memo.value(handle: memoHandle(3, 3)))
    XCTAssertEqual(memo.value(handle: memoHandle(3, 4)), "g3i4")

    // Only generation 3 is retained after the reset: it survives one newer generation, not two.
    XCTAssertEqual(value(4, 0), "g4i0")
    XCTAssertEqual(memo.value(handle: memoHandle(3, 4)), "g3i4")
    XCTAssertEqual(value(5, 0), "g5i0")
    XCTAssertNil(memo.value(handle: memoHandle(3, 4)))
    XCTAssertEqual(memo.value(handle: memoHandle(4, 0)), "g4i0")
    XCTAssertEqual(computed, 11)
  }

  /// Generation churn from several threads at once — each one minting and evicting the others'
  /// generations — must neither crash nor ever hand back a value that belongs to another handle.
  func testHandleMemoSurvivesConcurrentGenerationChurn() {
    let memo = UpbHandleMemo<String>(retainedGenerations: 3, maxEntries: 512)
    let threads = 8
    let perThread: UInt32 = 400
    DispatchQueue.concurrentPerform(iterations: threads) { thread in
      let generation = UInt32(thread + 1)
      for index in 0..<perThread {
        let handle = memoHandle(generation, index)
        let produced = memo.getOrCompute(handle: handle) { "g\(generation)i\(index)" }
        XCTAssertEqual(produced, "g\(generation)i\(index)")
        if index % 7 == 0 {
          memo.setValue("g\(generation)i\(index)", handle: handle)
        }
      }
    }
    var retained = 0
    for thread in 0..<threads {
      let generation = UInt32(thread + 1)
      for index in 0..<perThread {
        if let found = memo.value(handle: memoHandle(generation, index)) {
          XCTAssertEqual(found, "g\(generation)i\(index)")
          retained += 1
        }
      }
    }
    XCTAssertGreaterThan(retained, 0, "the last generations written must still be memoised")
    XCTAssertLessThanOrEqual(retained, 512, "the capacity reset runs before the insert")
  }

  /// Non-positive limits are clamped to 1 rather than breaking the memo: the generation being
  /// written stays readable, and older generations and entries are still bounded.
  func testHandleMemoClampsNonPositiveLimits() {
    let memo = UpbHandleMemo<String>(retainedGenerations: 0, maxEntries: 0)
    XCTAssertEqual(memo.getOrCompute(handle: memoHandle(1, 0)) { "g1i0" }, "g1i0")
    XCTAssertEqual(memo.value(handle: memoHandle(1, 0)), "g1i0", "the written bucket survives")
    memo.setValue("g1i1", handle: memoHandle(1, 1))
    XCTAssertNil(memo.value(handle: memoHandle(1, 0)), "a one-entry memo holds one entry")
    XCTAssertEqual(memo.value(handle: memoHandle(1, 1)), "g1i1")
    memo.setValue("g2i0", handle: memoHandle(2, 0))
    XCTAssertNil(memo.value(handle: memoHandle(1, 1)), "a newer generation evicts the older one")
    XCTAssertEqual(memo.value(handle: memoHandle(2, 0)), "g2i0")
  }

  /// A reversed `<ol>` numbers its items from the end, so each item is handed its negative
  /// distance from the end: removing an item changes the `siblingIndex` (an input
  /// `RenderSwiftUINode.==` compares) of exactly the items whose number changes. A plain `<ol>`
  /// hands the index, and other parents count from the start.
  func testReversedOrderedListItemsCountFromTheEnd() throws {
    func list(_ id: String, reversed: Bool) -> Aetherux_Protocol_UINode {
      var ol = box(id, children: (0..<3).map { box("\(id)_li_\($0)") })
      ol.semanticTag = .ol
      ol.listMarker.reversed = reversed
      return ol
    }
    let viewportState = UiViewportState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box(
      "rev_root", children: [list("rev_ol", reversed: true), list("fwd_ol", reversed: false)])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: StateStore())
    let vp = viewportState.getRawPointerOrZero()
    let reversedList = try XCTUnwrap(viewportState.findNodeById("rev_ol"))
    let forwardList = try XCTUnwrap(viewportState.findNodeById("fwd_ol"))
    let root = try XCTUnwrap(viewportState.findNodeById("rev_root"))

    XCTAssertTrue(childrenRenderSiblingIndex(reversedList, vp: vp))
    XCTAssertTrue(childrenCountFromEnd(reversedList, vp: vp))
    XCTAssertTrue(childrenRenderSiblingIndex(forwardList, vp: vp))
    XCTAssertFalse(childrenCountFromEnd(forwardList, vp: vp))
    XCTAssertFalse(childrenCountFromEnd(root, vp: vp))

    XCTAssertEqual(
      (0..<3).map { renderedSiblingIndex($0, count: 3, fromEnd: true) }, [-3, -2, -1])
    XCTAssertEqual((0..<3).map { renderedSiblingIndex($0, count: 3, fromEnd: false) }, [0, 1, 2])
    // Removing the last item renumbers the other two (3, 2 -> 2, 1): their inputs change.
    XCTAssertEqual(
      (0..<2).map { renderedSiblingIndex($0, count: 2, fromEnd: true) }, [-2, -1])
    // Removing the first item leaves the others' numbers (2, 1) and inputs (-2, -1) alone.
    XCTAssertEqual(
      (1..<3).map { renderedSiblingIndex($0, count: 3, fromEnd: true) },
      (0..<2).map { renderedSiblingIndex($0, count: 2, fromEnd: true) })
  }

  /// An entry is served only under the edit stamp it was stored with: a node rewritten in place
  /// keeps its handle but not its stamp, and must be recomputed.
  func testHandleMemoEntriesAreScopedToTheEditStamp() {
    let memo = UpbHandleMemo<String>()
    let handle = memoHandle(1, 0)
    var computed = 0
    XCTAssertEqual(
      memo.getOrCompute(handle: handle, stamp: 0) {
        computed += 1
        return "a"
      }, "a")
    XCTAssertEqual(
      memo.getOrCompute(handle: handle, stamp: 0) {
        computed += 1
        return "x"
      }, "a")
    XCTAssertEqual(computed, 1, "same stamp: served")
    XCTAssertNil(memo.value(handle: handle, stamp: 7), "another stamp: not served")
    XCTAssertEqual(
      memo.getOrCompute(handle: handle, stamp: 7) {
        computed += 1
        return "b"
      }, "b")
    XCTAssertEqual(computed, 2, "new stamp: recomputed")
    XCTAssertNil(memo.value(handle: handle, stamp: 0), "the entry now belongs to the new stamp")
    memo.setValue("c", handle: handle, stamp: 9)
    XCTAssertEqual(memo.value(handle: handle, stamp: 9), "c")
    XCTAssertNil(memo.value(handle: handle, stamp: 7))
  }

  /// Precomputed `renderFlags(vp:)` reflects static text, styled boxes, reactive bindings, and
  /// in-place class re-merges (a `class.<id>.<cls>` write).
  func testRenderFlagsReflectNodeTraitsAndClassRemerge() throws {
    let suffix = UUID().uuidString.prefix(8).lowercased()
    let className = "rf-card-\(suffix)"

    var plainText = Aetherux_Protocol_UINode()
    plainText.id = "plain_txt"
    plainText.type = .text
    plainText.textValue = "Hello"

    var boundText = Aetherux_Protocol_UINode()
    boundText.id = "bound_txt"
    boundText.type = .text
    boundText.textValue = "Count"
    boundText.stateBindings = [binding("value", ident("counter"))]

    // Linked styles: the box's own set has padding only; toggling `<className>-on` switches it to
    // a set that adds a background.
    var layout = Aetherux_Protocol_LayoutFacet()
    layout.padding.left.dp = 12
    var paint = Aetherux_Protocol_PaintFacet()
    paint.backgroundColor.argb = 0xFF11_2233
    var plainSet = Aetherux_Protocol_StyleSet()
    var plainRef = Aetherux_Protocol_StyleRef()
    plainRef.layout = 1
    plainSet.combos = [plainRef]
    var paintedSet = Aetherux_Protocol_StyleSet()
    var paintedRef = plainRef
    paintedRef.paint = 1
    paintedSet.combos = [paintedRef]
    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "rf-\(suffix)"
    table.layouts = [layout]
    table.paints = [paint]
    table.sets = [plainSet, paintedSet]
    XCTAssertTrue(StyleTables.load(table))

    var styledBox = box("styled_box", children: [plainText, boundText])
    styledBox.classSelectors = [className]
    styledBox.style = 1
    var plainCase = Aetherux_Protocol_StyleCase()
    plainCase.key = "\(className)|"
    plainCase.style = 1
    var paintedCase = Aetherux_Protocol_StyleCase()
    paintedCase.key = "\(className) \(className)-on|"
    paintedCase.style = 2
    styledBox.styleSwitch.cases = [plainCase, paintedCase]

    let viewportState = UiViewportState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = styledBox
    // Already linked: its nodes name sets in the table this test loads.
    try applySerializedLayout(
      bytes: try screen.serializedData(), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    let plainNode = try XCTUnwrap(viewportState.findNodeById("plain_txt"))
    let plainFlags = plainNode.renderFlags(vp: vp)
    XCTAssertNotEqual(plainFlags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT, 0)
    XCTAssertEqual(plainFlags & RENDER_FLAG_ANY_DECORATION_MASK, 0)
    XCTAssertEqual(plainFlags & RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE, 0)

    let boundNode = try XCTUnwrap(viewportState.findNodeById("bound_txt"))
    let boundFlags = boundNode.renderFlags(vp: vp)
    XCTAssertEqual(boundFlags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT, 0)
    XCTAssertNotEqual(boundFlags & RENDER_FLAG_HAS_REACTIVE_BINDINGS, 0)
    XCTAssertNotEqual(boundFlags & RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE, 0)

    let boxNode = try XCTUnwrap(viewportState.findNodeById("styled_box"))
    let initialBoxFlags = boxNode.renderFlags(vp: vp)
    XCTAssertNotEqual(initialBoxFlags & STYLE_MASK_PADDING, 0)
    XCTAssertNotEqual(initialBoxFlags & RENDER_FLAG_HAS_LAYOUT_STYLE, 0)
    XCTAssertNotEqual(initialBoxFlags & RENDER_FLAG_HAS_CLASS_SELECTORS, 0)
    XCTAssertEqual(initialBoxFlags & RENDER_FLAG_HAS_BACKGROUND_COLOR, 0)

    // A class write switches the node to another linked set, updating the slot in place and
    // recomputing `render_flags` on the existing handle.
    _ = try viewportState.applyDataUpdate(updates: ["class.styled_box.\(className)-on": "true"])
    let updatedVp = viewportState.getRawPointerOrZero()
    let updatedBoxFlags = boxNode.renderFlags(vp: updatedVp)
    XCTAssertNotEqual(updatedBoxFlags & STYLE_MASK_PADDING, 0)
    XCTAssertNotEqual(updatedBoxFlags & RENDER_FLAG_HAS_LAYOUT_STYLE, 0)
    XCTAssertNotEqual(updatedBoxFlags & RENDER_FLAG_HAS_BACKGROUND_COLOR, 0)
  }

  /// `UpbNode.hasAction(forTriggers:vp:)` probes C-ABI trigger slices without decoding `Action`
  /// protobufs, and `ComponentRegistry.shared.hasHostOverride(for:)` remains `false` for built-in
  /// defaults until a host calls `override(type:builder:)`.
  func testHasActionAndComponentOverrideTracking() throws {
    var action = Aetherux_Protocol_Action()
    action.trigger = "onPress"
    action.scriptPayload = "Aether.write('tapped', '1')"

    var buttonNode = Aetherux_Protocol_UINode()
    buttonNode.id = "act_btn"
    buttonNode.type = .button
    buttonNode.textValue = "Tap"
    buttonNode.actions = [action]
    buttonNode.trackingID = "trk_1"

    let viewportState = UiViewportState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("root_box", children: [buttonNode])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    let btn = try XCTUnwrap(viewportState.findNodeById("act_btn"))
    let flags = btn.renderFlags(vp: vp)
    XCTAssertNotEqual(flags & RENDER_FLAG_HAS_ACTIONS, 0)
    XCTAssertNotEqual(flags & RENDER_FLAG_HAS_LOGGING, 0)
    XCTAssertTrue(btn.hasAction(forTriggers: ["onTap", "onPress"], vp: vp))
    XCTAssertFalse(btn.hasAction(forTriggers: ["onChange"], vp: vp))
    XCTAssertEqual(btn.protoActions(vp: vp)["onPress"], "Aether.write('tapped', '1')")

    XCTAssertFalse(ComponentRegistry.shared.hasHostOverride(for: "stack"))
    XCTAssertFalse(ComponentRegistry.shared.hasHostOverride(for: "box"))
    XCTAssertFalse(ComponentRegistry.shared.hasHostOverride(for: "Button"))
    XCTAssertFalse(ComponentRegistry.shared.hasHostOverride(for: "scrollview"))
    XCTAssertFalse(ComponentRegistry.shared.hasHostOverride(for: "each"))
    XCTAssertFalse(ComponentRegistry.shared.hasHostOverride(for: "text"))
  }

  /// A server `UpdateNode` rewrites a node in place: the handle survives and only its edit stamp
  /// moves. The handle-keyed memos (actions, binding plans, dependencies, expression results) must
  /// re-read the rewritten node instead of serving the old one's.
  func testInPlaceUpdateNodeRefreshesHandleKeyedMemos() throws {
    func button(_ payload: String, reads key: String) -> Aetherux_Protocol_UINode {
      var action = Aetherux_Protocol_Action()
      action.trigger = "onPress"
      action.scriptPayload = payload
      var node = Aetherux_Protocol_UINode()
      node.id = "memo_btn"
      node.type = .button
      node.textValue = "Tap"
      node.actions = [action]
      node.stateBindings = [binding("text", call("_+_", [ident(key), stringConst("!")]))]
      return node
    }
    let viewportState = UiViewportState()
    let stateStore = StateStore()
    stateStore.setState(key: "memo_first", value: "Ada")
    stateStore.setState(key: "memo_second", value: "Grace")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("memo_root", children: [button("old()", reads: "memo_first")])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)

    var vp = viewportState.getRawPointerOrZero()
    let before = try XCTUnwrap(viewportState.findNodeById("memo_btn"))
    XCTAssertEqual(before.protoActions(vp: vp)["onPress"], "old()")
    XCTAssertEqual(before.typedActions(vp: vp).first?.scriptPayload, "old()")
    XCTAssertEqual(before.bindingPlans(vp: vp)["text"]?.dependencies, ["memo_first"])
    XCTAssertTrue(before.declaredStateDependencies(vp: vp).contains("memo_first"))
    XCTAssertEqual(before.typedStateBindings.count, 1)
    XCTAssertEqual(renderedBindingValue("text", of: before, stateStore: stateStore), "Ada!")
    let stampBefore = before.editStamp(vp: vp)

    var update = Aetherux_Protocol_UpdateNode()
    update.nodeID = "memo_btn"
    update.node = button("new()", reads: "memo_second")
    var patch = Aetherux_Protocol_TreePatch()
    patch.update = update
    var patches = Aetherux_Protocol_TreePatches()
    patches.patches = [patch]
    _ = try viewportState.applyTreePatches(patches: try patches.serializedData())

    vp = viewportState.getRawPointerOrZero()
    let after = try XCTUnwrap(viewportState.findNodeById("memo_btn"))
    XCTAssertEqual(after.handle, before.handle, "an in-place rewrite keeps the handle")
    XCTAssertNotEqual(after.editStamp(vp: vp), stampBefore, "and moves the edit stamp")
    XCTAssertEqual(after.protoActions(vp: vp)["onPress"], "new()")
    XCTAssertEqual(after.typedActions(vp: vp).first?.scriptPayload, "new()")
    XCTAssertEqual(after.bindingPlans(vp: vp)["text"]?.dependencies, ["memo_second"])
    XCTAssertTrue(after.declaredStateDependencies(vp: vp).contains("memo_second"))
    XCTAssertFalse(after.declaredStateDependencies(vp: vp).contains("memo_first"))
    XCTAssertEqual(renderedBindingValue("text", of: after, stateStore: stateStore), "Grace!")
  }

  /// A pure-layout `STACK` that is the sole child of an eligible `BOX` carries
  /// `RENDER_FLAG_FLATTENABLE`, and mutating that `STACK` (e.g. via a class toggle) emits a patch
  /// for the parent `BOX` so its flattened view body invalidates.
  func testFlattenableBoxStackFlagAndParentInvalidation() throws {
    var innerStack = Aetherux_Protocol_UINode()
    innerStack.id = "inner_stack"
    innerStack.type = .stack
    innerStack.layoutStyle.direction = .horizontal
    innerStack.layoutStyle.gap.dp = 8
    innerStack.children = [box("leaf_a"), box("leaf_b")]

    var cardBox = Aetherux_Protocol_UINode()
    cardBox.id = "card_box"
    cardBox.type = .box
    cardBox.layoutStyle.padding.top.dp = 12
    cardBox.layoutStyle.backgroundColor.argb = 0xFF11_2233
    cardBox.children = [innerStack]

    let viewportState = UiViewportState()
    let stateStore = StateStore()
    viewportState.setStateStore(stateStore: stateStore)
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = cardBox
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    let stackNode = try XCTUnwrap(viewportState.findNodeById("inner_stack"))
    XCTAssertNotEqual(stackNode.renderFlags(vp: vp) & RENDER_FLAG_FLATTENABLE, 0)

    // Toggling a class on `inner_stack` re-merges `inner_stack` (clearing `RENDER_FLAG_FLATTENABLE`
    // because ` RENDER_FLAG_HAS_CLASS_SELECTORS` is now set) and includes `card_box` in the
    // returned patches so the parent `BOX` invalidates.
    let patches = try viewportState.applyDataUpdate(updates: ["class.inner_stack.extra": "true"])
    let patchedIds = Set(patches.map { $0.nodeId })
    XCTAssertTrue(patchedIds.contains("inner_stack"))
    XCTAssertTrue(patchedIds.contains("card_box"))

    let updatedVp = viewportState.getRawPointerOrZero()
    XCTAssertEqual(stackNode.renderFlags(vp: updatedVp) & RENDER_FLAG_FLATTENABLE, 0)
  }

  /// Invalidating a non-leaf container node (`localGeneration &+= 1`) re-evaluates the container's
  /// own body without bypassing `RenderSwiftUINode.==` on its unchanged children.
  @MainActor
  func testInvalidatingParentContainerDoesNotReevaluateUnchangedChildBody() throws {
    let probeType = "probe_leaf_\(UUID().uuidString.prefix(8))"
    let childBodyEvaluations = Counter()
    ComponentRegistry.shared.register(type: probeType) { _, _ in
      childBodyEvaluations.value += 1
      return AnyView(Text("probe"))
    }

    var child = Aetherux_Protocol_UINode()
    child.id = "probe_child"
    child.type = .custom
    child.customType = probeType

    var parentBox = box("card_box", children: [child])
    parentBox.styleOverrides = [backgroundOverride(ident("card_bg"))]

    let tracker = NodeInvalidationTracker()
    let viewport = UiViewportState()
    let stateStore = StateStore()
    stateStore.setState(key: "card_bg", value: "#112233")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = parentBox
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())
    let rootNode = try XCTUnwrap(viewport.findNodeById("card_box"))

    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 320, height: 240),
      rootView: AnyView(
        RenderSwiftUINode(node: rootNode, viewportState: viewport, stateStore: stateStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: 320, height: 240)))
    defer {
      host.teardown()
      withExtendedLifetime(viewport) {}
    }

    func settle() {
      host.layoutIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(0.15))
      host.layoutIfNeeded()
    }

    settle()
    XCTAssertEqual(childBodyEvaluations.value, 1, "child evaluated once on initial mount")

    // Invalidate the parent container (`card_box`) via its bound state key and nodeId; the child's
    // `RenderSwiftUINode` inputs are unchanged, so `Equatable` must skip re-evaluating the child.
    stateStore.setState(key: "card_bg", value: "#445566")
    XCTAssertTrue(tracker.invalidate(stateKeys: ["card_bg"]))
    XCTAssertTrue(tracker.invalidate(nodeIds: ["card_box"]))
    settle()
    XCTAssertEqual(
      childBodyEvaluations.value, 1,
      "parent invalidation must not bypass RenderSwiftUINode.== on unchanged children")

    // Targeting the child directly still invalidates and re-evaluates the child.
    XCTAssertTrue(tracker.invalidate(nodeIds: ["probe_child"]))
    settle()
    XCTAssertEqual(childBodyEvaluations.value, 2)

    // A subtree redraw of the parent (a patched descendant without a subscription of its own)
    // reaches the unchanged child through its `renderEnv`, without a canvas redraw.
    tracker.requestSubtreeRedraw(["card_box"])
    XCTAssertTrue(tracker.invalidate(nodeIds: ["card_box"]))
    settle()
    XCTAssertEqual(childBodyEvaluations.value, 3, "a subtree redraw re-evaluates the child")

    // And only once: the next plain invalidation of the parent skips the child again.
    XCTAssertTrue(tracker.invalidate(nodeIds: ["card_box"]))
    settle()
    XCTAssertEqual(childBodyEvaluations.value, 3)
  }

  /// Paginating a feed appends to its repeater: the instances already mounted keep their handles,
  /// so the `RenderSwiftUINode.==` check skips their bodies and only the appended rows evaluate.
  @MainActor
  func testRepeaterAppendDoesNotReevaluateExistingItemBodies() throws {
    let probeType = "probe_row_\(UUID().uuidString.prefix(8))"
    let rowBodyEvaluations = Counter()
    ComponentRegistry.shared.register(type: probeType) { _, _ in
      rowBodyEvaluations.value += 1
      return AnyView(Text("row"))
    }

    var row = Aetherux_Protocol_UINode()
    row.id = "row"
    row.type = .custom
    row.customType = probeType
    var feed = Aetherux_Protocol_UINode()
    feed.id = "feed"
    feed.type = .each
    feed.repeater.itemsStateKey = "items"
    feed.repeater.itemVariableName = "item"
    feed.children = [row]

    func items(_ n: Int) -> String {
      "[" + (0..<n).map { "{\"n\":\($0)}" }.joined(separator: ",") + "]"
    }
    let tracker = NodeInvalidationTracker()
    let viewport = UiViewportState()
    let stateStore = StateStore()
    stateStore.setState(key: "items", value: items(5))
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("root", children: [feed])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())
    let rootNode = try XCTUnwrap(viewport.findNodeById("root"))

    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 320, height: 480),
      rootView: AnyView(
        RenderSwiftUINode(node: rootNode, viewportState: viewport, stateStore: stateStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: 320, height: 480)))
    defer {
      host.teardown()
      withExtendedLifetime(viewport) {}
    }

    func settle() {
      host.layoutIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(0.15))
      host.layoutIfNeeded()
    }

    settle()
    // SwiftUI may evaluate a body more than once on first mount; only the deltas matter.
    XCTAssertGreaterThanOrEqual(rowBodyEvaluations.value, 5, "every row mounted")
    let firstRow = try XCTUnwrap(viewport.findNodeById("feed:0:row"))
    let beforeAppend = rowBodyEvaluations.value

    stateStore.setState(key: "items", value: items(7))
    let patches = try viewport.applyDataUpdate(updates: ["items": items(7)])
    XCTAssertEqual(Set(patches.map { $0.nodeId }), ["feed"])
    tracker.invalidate(stateKeys: ["items"])
    tracker.invalidate(nodeIds: ["feed"])
    settle()

    XCTAssertEqual(
      try XCTUnwrap(viewport.findNodeById("feed:0:row")).handle, firstRow.handle,
      "an append keeps the existing instances' handles")
    let appendDelta = rowBodyEvaluations.value - beforeAppend

    // A change inside the list rebuilds it: new handles, so every row evaluates again. This is
    // also the harness check: in some suite orderings the hosted view does not re-render a
    // structural EACH change at all (the rebuild evaluates nothing), and then the append count
    // says nothing about skipping.
    let beforeRebuild = rowBodyEvaluations.value
    let rebuilt = "[" + (0..<7).map { "{\"m\":\($0)}" }.joined(separator: ",") + "]"
    stateStore.setState(key: "items", value: rebuilt)
    _ = try viewport.applyDataUpdate(updates: ["items": rebuilt])
    tracker.invalidate(stateKeys: ["items"])
    tracker.invalidate(nodeIds: ["feed"])
    settle()
    let rebuildDelta = rowBodyEvaluations.value - beforeRebuild
    try XCTSkipIf(
      rebuildDelta == 0, "the hosted view did not re-render the EACH; append count not meaningful")
    XCTAssertEqual(rebuildDelta, 7, "a rebuild evaluates every row")
    XCTAssertEqual(appendDelta, 2, "only the two appended rows evaluate; existing rows are skipped")
  }

  /// The canvas's update turn (`UiViewportCanvas.handleDrainedChanges`): the reconcile returns the
  /// changed handles, and one `invalidate(stateKeys:nodeIds:)` re-renders the patched node and the
  /// key's readers synchronously, each exactly once -- no main-queue hop, nothing to coalesce, and
  /// the same on both `optimizedUpdates` arms.
  func testChangedHandlesAndKeyReadersInvalidateOnceSynchronously() throws {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }

    var boundText = Aetherux_Protocol_UINode()
    boundText.id = "once_txt"
    boundText.type = .text
    boundText.textValue = "Initial"
    boundText.stateBindings = [binding("value", ident("counter"))]

    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let counter = subscribe(tracker, "once_txt", into: &bag)
    let readerCounter = subscribe(tracker, "once_reader", into: &bag)
    let bystanderCounter = subscribe(tracker, "once_bystander", into: &bag)
    tracker.mount(nodeId: "once_txt")
    tracker.mount(nodeId: "once_reader")
    tracker.mount(nodeId: "once_bystander")
    tracker.registerStateKeys(["counter"], for: "once_txt")
    tracker.setObservedKeys(["counter"], for: "once_reader")
    tracker.registerStateKeys(["unrelated"], for: "once_bystander")

    let viewportState = UiViewportState()
    let stateStore = StateStore()
    stateStore.setState(key: "counter", value: "0")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("once_root", children: [boundText])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    registerViewportGeneration(vp: viewportState.getRawPointerOrZero())

    for (step, optimized) in [true, false].enumerated() {
      PerfFlags.optimizedUpdates = optimized
      let before = (counter.value, readerCounter.value)
      stateStore.setState(key: "counter", value: "\(step + 1)")
      let changed = viewportState.applyChangedKeysFast(["counter"])
      let ids = viewportState.nodeIds(forHandles: changed)
      XCTAssertEqual(ids, ["once_txt"], "optimizedUpdates=\(optimized)")
      XCTAssertTrue(tracker.invalidate(stateKeys: ["counter"], nodeIds: ids))
      XCTAssertEqual(counter.value, before.0 + 1, "patched node re-renders once, synchronously")
      XCTAssertEqual(readerCounter.value, before.1 + 1, "key reader re-renders once")
      drainMainQueue()
      XCTAssertEqual(counter.value, before.0 + 1, "nothing is delivered late")
      XCTAssertEqual(readerCounter.value, before.1 + 1)
    }
    XCTAssertEqual(bystanderCounter.value, 0)
    withExtendedLifetime(viewportState) {}
  }

  /// A changed node the tracker has no subscriber for (a structural change, or a lazy item not
  /// realized yet) makes the combined invalidation report failure so the canvas redraws.
  func testUnmountedChangedNodeFallsBackToRedraw() {
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let counter = subscribe(tracker, "mounted_txt", into: &bag)
    tracker.mount(nodeId: "mounted_txt")
    tracker.registerStateKeys(["k"], for: "mounted_txt")

    XCTAssertTrue(tracker.invalidate(stateKeys: ["k"], nodeIds: ["mounted_txt"]))
    XCTAssertEqual(counter.value, 1, "a node named by both the key and the patch fires once")
    XCTAssertFalse(tracker.invalidate(stateKeys: ["k"], nodeIds: ["not_mounted"]))
    XCTAssertEqual(counter.value, 2, "mounted targets still re-render")
    XCTAssertTrue(tracker.invalidate(stateKeys: [], nodeIds: []), "nothing changed")
  }

  func testCoalescedTextParentIncludesChildStateDependencies() {
    var childSpan = Aetherux_Protocol_UINode()
    childSpan.id = "inline_span"
    childSpan.type = .text
    childSpan.semanticTag = .span
    childSpan.textValue = "initial"
    childSpan.stateBindings = [binding("value", ident("live_badge"))]

    var para = Aetherux_Protocol_UINode()
    para.id = "para_parent"
    para.type = .text
    para.semanticTag = .p
    para.children = [childSpan]

    let root = box("root", children: [para])
    withArenaScreen(root, "root") { rootNode, vp, _ in
      let paraNode = rootNode.children[0]
      let deps = paraNode.declaredStateDependencies(vp: vp)
      XCTAssertEqual(
        deps, ["live_badge"],
        "coalesced parent TEXT must union state dependencies from folded child TEXT nodes"
      )
    }
  }

  func testBuildAetherAttributedStringRemapsUtf16OffsetsUnderUppercaseExpansion() {
    // "straße bold": 'ß' at UTF-16 index 4 expands to "SS" when uppercased ("STRASSE BOLD"),
    // shifting the "bold" span from [7, 11) in rawText to [8, 12) in transformed text.
    let raw = "straße bold"
    let transformed = raw.uppercased()
    XCTAssertEqual(transformed, "STRASSE BOLD")
    let span = AetherPackedTextSpan(
      startUtf16: 7,
      endUtf16: 11,
      fgArgb: 0xFFFF_0000,
      bgArgb: 0,
      fontSizeValue: 0,
      fontWeight: 700,
      styleFlags: PACKED_TEXT_SPAN_FLAG_BOLD
    )
    let attr = buildAetherAttributedString(
      text: transformed,
      rawText: raw,
      textTransformCode: 1,
      spans: [span],
      baseFontSize: 16.0,
      baseWeight: .regular,
      baseDesign: .default,
      baseItalic: false
    )
    let runs = Array(attr.runs)
    XCTAssertEqual(runs.count, 2)
    XCTAssertEqual(String(attr[runs[0].range].characters), "STRASSE ")
    XCTAssertNil(runs[0].foregroundColor)
    XCTAssertEqual(String(attr[runs[1].range].characters), "BOLD")
    XCTAssertNotNil(runs[1].foregroundColor)
  }

  func testStretchBoxWithFullWidthStackSetsFlattenableFlag() {
    var leaf = Aetherux_Protocol_UINode()
    leaf.id = "leaf_txt"
    leaf.type = .text
    leaf.textValue = "Hello"

    var innerStack = Aetherux_Protocol_UINode()
    innerStack.id = "inner_stack"
    innerStack.type = .stack
    innerStack.layoutStyle.direction = .vertical
    var fullWidth = Aetherux_Protocol_DimensionValue()
    fullWidth.percentage = 100
    innerStack.layoutStyle.width = fullWidth
    innerStack.children = [leaf]

    var outerBox = box("outer_box", children: [innerStack])
    outerBox.layoutStyle.alignItems = .stretch

    withArenaScreen(outerBox, "outer_box") { rootNode, vp, _ in
      let stackChild = rootNode.child(vp: vp, index: 0)
      let flags = stackChild.renderFlags(vp: vp)
      XCTAssertNotEqual(
        flags & RENDER_FLAG_FLATTENABLE, 0,
        "Box(align_items=stretch) -> Stack(width=100%) must set RENDER_FLAG_FLATTENABLE"
      )
      XCTAssertNotEqual(flags & RENDER_FLAG_IS_FULL_WIDTH, 0)
    }
  }

  func testFastSingleKeyReconciliationAndHasStateDerivation() throws {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }
    PerfFlags.optimizedUpdates = true

    var boundText = Aetherux_Protocol_UINode()
    boundText.id = "fast_txt"
    boundText.type = .text
    boundText.textValue = "0"
    boundText.stateBindings = [binding("value", ident("counter"))]

    let viewportState = UiViewportState()
    let stateStore = StateStore()
    let layoutCache = LayoutCache()
    stateStore.setState(key: "counter", value: "0")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("root_box", children: [boundText])
    screen.scriptModule = "function helper(x) { return x; }"
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)

    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    XCTAssertTrue(
      viewportState.hasStateDerivation,
      "non-empty scriptModule should start with hasStateDerivation == true before first run"
    )
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
    engine.runStateDerivation(viewportState: viewportState)
    XCTAssertFalse(
      viewportState.hasStateDerivation,
      "helper-only scriptModule should clear hasStateDerivation after initial evaluation"
    )

    stateStore.setState(key: "counter", value: "42")
    let changed = viewportState.applyChangedKeysFast(["counter"])
    let updatedNode = upbFindById(vp: vp, id: "fast_txt")
    XCTAssertEqual(updatedNode.textValueStr(vp: vp), "42")
    XCTAssertTrue(changed.contains(updatedNode.handle), "the C ABI path returns the changed node")
    XCTAssertEqual(viewportState.nodeIds(forHandles: changed), ["fast_txt"])
    XCTAssertEqual(
      viewportState.applyChangedKeysFast(["counter"]), [],
      "an unchanged value reports nothing to invalidate")

    // The UniFFI arm reports the same contract.
    PerfFlags.optimizedUpdates = false
    stateStore.setState(key: "counter", value: "43")
    let slowChanged = viewportState.applyChangedKeysFast(["counter"])
    XCTAssertEqual(upbFindById(vp: vp, id: "fast_txt").textValueStr(vp: vp), "43")
    XCTAssertEqual(viewportState.nodeIds(forHandles: slowChanged), ["fast_txt"])
    withExtendedLifetime(viewportState) {}
  }

  /// More changed nodes than the fast path's inline buffer: the full list comes back through the
  /// core's overflow stash.
  func testFastReconciliationReturnsEveryHandlePastTheInlineBuffer() throws {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }
    PerfFlags.optimizedUpdates = true

    let count = 100
    let texts: [Aetherux_Protocol_UINode] = (0..<count).map { i in
      var t = Aetherux_Protocol_UINode()
      t.id = "many_\(i)"
      t.type = .text
      t.textValue = "0"
      t.stateBindings = [binding("value", ident("shared"))]
      return t
    }
    let viewportState = UiViewportState()
    let stateStore = StateStore()
    stateStore.setState(key: "shared", value: "0")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("many_root", children: texts)
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    registerViewportGeneration(vp: viewportState.getRawPointerOrZero())

    stateStore.setState(key: "shared", value: "1")
    let changed = viewportState.applyChangedKeysFast(["shared"])
    XCTAssertGreaterThanOrEqual(changed.count, count)
    XCTAssertEqual(
      viewportState.nodeIds(forHandles: changed).filter { $0.hasPrefix("many_") }.count, count)
    withExtendedLifetime(viewportState) {}
  }
}
