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
#elseif canImport(AppKit)
  import AppKit
#endif

// Conditional rendering and hidden subtrees, invalidation targets, TableBench render counts,
// lazy repeater rows and camera overlays.
extension RenderInvalidationTests {

  // MARK: - conditional_render and hidden subtrees

  /// `{show && <Panel/>}` reaches the renderer as the typed `hidden` the core folds the
  /// `conditional_render` binding into. A write that only a node inside the closed panel reads
  /// reports that node changed, but it is not mounted and nothing on screen shows it, so the
  /// canvas's id mapping leaves it out and the update needs no redraw. Opening the panel keeps
  /// it in (it is no longer hidden, so the redraw that mounts it still happens); closing a mounted
  /// panel keeps it in too, so its view can go.
  func testChangedNodesInAClosedConditionalAreDroppedOnlyWhileUnmounted() throws {
    var label = Aetherux_Protocol_UINode()
    label.id = "cr_label"
    label.type = .text
    label.stateBindings = [binding("value", ident("title"))]
    var panel = box("cr_panel", children: [label])
    panel.stateBindings = [binding("conditional_render", ident("show"))]
    var visible = Aetherux_Protocol_UINode()
    visible.id = "cr_visible"
    visible.type = .text
    visible.stateBindings = [binding("value", ident("title"))]

    let viewportState = AetherHostState()
    let stateStore = StateStore()
    stateStore.setState(key: "title", value: "a")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("cr_root", children: [panel, visible])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    XCTAssertTrue(upbFindById(vp: vp, id: "cr_panel").hiddenVal(vp: vp), "a missing key is off")

    // As mounted by the canvas: the closed panel renders nothing, so only the visible text is.
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    _ = subscribe(tracker, "cr_root", into: &bag)
    let visibleCounter = subscribe(tracker, "cr_visible", into: &bag)
    let isMounted: (String) -> Bool = { tracker.isMounted($0) }

    stateStore.setState(key: "title", value: "b")
    var changed = viewportState.applyChangedKeysFast(["title"])
    XCTAssertEqual(viewportState.nodeIds(forHandles: changed), ["cr_label", "cr_visible"])
    var ids = viewportState.nodeIds(forHandles: changed, isMounted: isMounted)
    XCTAssertEqual(ids, ["cr_visible"])
    XCTAssertTrue(
      tracker.invalidate(stateKeys: ["title"], nodeIds: ids), "no redraw for a hidden subtree")
    XCTAssertEqual(visibleCounter.value, 1)

    // Opening: the panel is not hidden any more and not mounted yet, so the canvas redraws.
    stateStore.setState(key: "show", value: "true")
    changed = viewportState.applyChangedKeysFast(["show"])
    XCTAssertFalse(upbFindById(vp: vp, id: "cr_panel").hiddenVal(vp: vp))
    ids = viewportState.nodeIds(forHandles: changed, isMounted: isMounted)
    XCTAssertTrue(ids.contains("cr_panel"))
    XCTAssertFalse(tracker.invalidate(stateKeys: ["show"], nodeIds: ids))

    // Closing a mounted panel: it stays in and re-renders to nothing, without a redraw.
    let panelCounter = subscribe(tracker, "cr_panel", into: &bag)
    _ = subscribe(tracker, "cr_label", into: &bag)
    stateStore.setState(key: "show", value: "false")
    changed = viewportState.applyChangedKeysFast(["show"])
    XCTAssertTrue(upbFindById(vp: vp, id: "cr_panel").hiddenVal(vp: vp))
    ids = viewportState.nodeIds(forHandles: changed, isMounted: isMounted)
    XCTAssertTrue(ids.contains("cr_panel"))
    XCTAssertTrue(tracker.invalidate(stateKeys: ["show"], nodeIds: ids))
    XCTAssertEqual(panelCounter.value, 1)
    withExtendedLifetime(viewportState) {}
  }

  /// `invalidationTargets` turns the reconcile's changed handles into the narrowest re-render:
  /// the patched node when it is mounted, else the subtree of its nearest mounted ancestor, else
  /// nothing when no view of it exists (a self-healing release, a lazy item that never appeared),
  /// and a canvas redraw only when no ancestor can reach it (Android: `invalidateNodes`).
  func testInvalidationTargetsResolveChangedHandlesToTheNarrowestReRender() throws {
    var label = Aetherux_Protocol_UINode()
    label.id = "it_txt"
    label.type = .text
    label.stateBindings = [binding("value", ident("title"))]
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    stateStore.setState(key: "title", value: "a")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("it_root", children: [box("it_card", children: [label])])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let cardHandle = upbFindById(vp: vp, id: "it_card").handle

    typealias Targets = NodeInvalidationTracker.InvalidationTargets
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    var step = 0
    func targets() -> Targets {
      step += 1
      stateStore.setState(key: "title", value: "v\(step)")
      let changed = viewportState.applyChangedKeysFast(["title"])
      XCTAssertEqual(viewportState.nodeIds(forHandles: changed), ["it_txt"])
      return tracker.invalidationTargets(forHandles: changed, viewportState: viewportState)
    }

    XCTAssertEqual(targets(), Targets(needsCanvasRedraw: true), "nothing mounted")

    _ = subscribe(tracker, "it_root", into: &bag)
    tracker.mount(nodeId: "it_root")
    XCTAssertEqual(
      targets(), Targets(nodeIds: ["it_root"], subtreeIds: ["it_root"]),
      "the nearest mounted ancestor redraws its subtree")

    _ = subscribe(tracker, "it_card", into: &bag)
    tracker.mount(nodeId: "it_card")
    XCTAssertEqual(targets(), Targets(nodeIds: ["it_card"], subtreeIds: ["it_card"]))

    _ = subscribe(tracker, "it_txt", into: &bag)
    tracker.mount(nodeId: "it_txt")
    XCTAssertEqual(targets(), Targets(nodeIds: ["it_txt"]), "a mounted node re-renders itself")

    // A view that re-renders when it appears again needs nothing now; any other release does.
    tracker.release(nodeId: "it_txt", selfHealing: true)
    XCTAssertEqual(targets(), Targets())
    tracker.noteTreeGeneration(Int32.min)
    XCTAssertEqual(
      targets(), Targets(nodeIds: ["it_card"], subtreeIds: ["it_card"]),
      "a new tree generation forgets self-healing releases")
    _ = subscribe(tracker, "it_txt", into: &bag)
    tracker.mount(nodeId: "it_txt")
    tracker.release(nodeId: "it_txt")
    XCTAssertEqual(targets(), Targets(nodeIds: ["it_card"], subtreeIds: ["it_card"]))

    // A self-healing ancestor redraws its subtree when it appears again.
    tracker.release(nodeId: "it_card", selfHealing: true)
    XCTAssertEqual(targets(), Targets(subtreeIds: ["it_card"]))
    tracker.noteTreeGeneration(Int32.min)

    // Inside a lazy item: nothing until it appears, then the item redraws through its scroll.
    tracker.setLazyItems([cardHandle], scope: "it_scroll:lazy-scroll")
    XCTAssertTrue(tracker.isUnrealizedLazyItem(cardHandle))
    XCTAssertEqual(targets(), Targets(), "an item that never appeared renders fresh")
    tracker.markLazyItemRealized(cardHandle)
    let lazy = targets()
    XCTAssertEqual(
      lazy, Targets(nodeIds: ["it_scroll:lazy-scroll"], lazyItemHandles: [cardHandle]))
    XCTAssertEqual(tracker.lazyItemRedrawGeneration(for: cardHandle), 0)
    tracker.requestRedraws(lazy)
    XCTAssertEqual(tracker.lazyItemRedrawGeneration(for: cardHandle), 1)

    // Re-planning with the item kept keeps it realised; dropping it forgets it.
    let otherHandle = upbFindById(vp: vp, id: "it_txt").handle
    tracker.setLazyItems([otherHandle, cardHandle], scope: "it_scroll:lazy-scroll")
    XCTAssertFalse(tracker.isUnrealizedLazyItem(cardHandle))
    XCTAssertTrue(tracker.isUnrealizedLazyItem(otherHandle))
    tracker.setLazyItems([], scope: "it_scroll:lazy-scroll")
    XCTAssertFalse(tracker.isUnrealizedLazyItem(cardHandle))
    let root = targets()
    XCTAssertEqual(root, Targets(nodeIds: ["it_root"], subtreeIds: ["it_root"]))

    XCTAssertEqual(tracker.subtreeRedrawGeneration(for: "it_root"), 0)
    tracker.requestRedraws(root)
    XCTAssertEqual(tracker.subtreeRedrawGeneration(for: "it_root"), 1)
    XCTAssertNotEqual(tracker.subtreeRedrawGeneration(for: ["it_root", "it_card"]), 0)
    XCTAssertEqual(tracker.subtreeRedrawGeneration(for: ["it_card"]), 0)
    withExtendedLifetime(viewportState) {}
  }

  /// The patched node's own visibility and identity: an id-less node has no view to re-render,
  /// so the identified node above it redraws its subtree (mounted now, or released and on its
  /// next appear); a node that hides or shows itself is removed or inserted by its parent, so it
  /// is not skipped as hidden; a node under a hidden ancestor shows nothing and needs nothing.
  func testInvalidationTargetsForIdlessAndSelfHiddenNodes() throws {
    var plain = Aetherux_Protocol_UINode()
    plain.type = .text
    plain.stateBindings = [binding("value", ident("title"))]
    var label = Aetherux_Protocol_UINode()
    label.id = "ih_label"
    label.type = .text
    label.stateBindings = [binding("value", ident("title"))]
    var panel = box("ih_panel", children: [label])
    panel.stateBindings = [binding("conditional_render", ident("show"))]
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    stateStore.setState(key: "title", value: "a")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box(
      "ih_root", children: [box("ih_card", children: [box("", children: [plain])]), panel])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    XCTAssertTrue(upbFindById(vp: vp, id: "ih_panel").hiddenVal(vp: vp))

    typealias Targets = NodeInvalidationTracker.InvalidationTargets
    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    func targets(_ key: String, _ value: String) -> Targets {
      stateStore.setState(key: key, value: value)
      let changed = viewportState.applyChangedKeysFast([key])
      return tracker.invalidationTargets(forHandles: changed, viewportState: viewportState)
    }
    _ = subscribe(tracker, "ih_root", into: &bag)
    tracker.mount(nodeId: "ih_root")
    _ = subscribe(tracker, "ih_card", into: &bag)
    tracker.mount(nodeId: "ih_card")

    // A change in the closed panel needs nothing.
    XCTAssertEqual(targets("title", "b"), Targets(), "a hidden ancestor hides the change")

    // An id-less node, as the reconcile reports one it inserted or rewrote: its card redraws its
    // subtree, now while mounted, or on its next appear once released.
    var plainNode = upbFindById(vp: vp, id: "ih_card")
    while let child = plainNode.children(vp: vp).first { plainNode = child }
    let plainHandle = plainNode.handle
    XCTAssertEqual(UpbNode(handle: plainHandle).id(vp: vp), "")
    XCTAssertEqual(
      tracker.invalidationTargets(forHandles: [plainHandle], viewportState: viewportState),
      Targets(nodeIds: ["ih_card"], subtreeIds: ["ih_card"]),
      "a mounted ancestor of an id-less node redraws its subtree")
    tracker.release(nodeId: "ih_card", selfHealing: true)
    XCTAssertEqual(
      tracker.invalidationTargets(forHandles: [plainHandle], viewportState: viewportState),
      Targets(subtreeIds: ["ih_card"]),
      "a released ancestor redraws its subtree when it appears again")

    // Opening and closing the unmounted panel: its parent inserts and removes it.
    XCTAssertEqual(
      targets("show", "true"), Targets(nodeIds: ["ih_root"], subtreeIds: ["ih_root"]),
      "a node that shows itself is inserted by its parent")
    XCTAssertFalse(upbFindById(vp: vp, id: "ih_panel").hiddenVal(vp: vp))
    XCTAssertEqual(
      targets("show", "false"), Targets(nodeIds: ["ih_root"], subtreeIds: ["ih_root"]),
      "a node that hides itself is removed by its parent")
    XCTAssertTrue(upbFindById(vp: vp, id: "ih_panel").hiddenVal(vp: vp))
    withExtendedLifetime(viewportState) {}
  }

  /// Android's `tableBenchRemoveAndSwapRecompositionCount` (ComponentRegistryTest.kt): a keyed
  /// EACH of 20 table rows in a scroll view. Selecting a row, relabelling two, swapping two,
  /// removing one and re-inserting it re-render only the rows involved -- the update path is the
  /// canvas's (`invalidationTargets`, then one `invalidate`), counted with `RenderProbe`.
  /// The scroll view is tall enough to realise every row, so the counts are Android's.
  @MainActor
  func testTableBenchRemoveAndSwapRenderCounts() throws {
    let savedWindow = PerfFlags.repeaterWindow
    PerfFlags.repeaterWindow = 0
    defer {
      PerfFlags.repeaterWindow = savedWindow
      RenderProbe.onRender = nil
    }
    func dp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
      var d = Aetherux_Protocol_DimensionValue()
      d.dp = value
      return d
    }
    var label = Aetherux_Protocol_UINode()
    label.id = "node_1"
    label.type = .text
    label.stateBindings = [binding("value", ident("row.label"))]
    var cell = Aetherux_Protocol_UINode()
    cell.type = .box
    cell.children = [label]
    var row = Aetherux_Protocol_UINode()
    row.id = "node_0"
    row.type = .stack
    row.layoutStyle.direction = .horizontal
    row.layoutStyle.width = dp(288)
    row.layoutStyle.height = dp(28)
    row.styleOverrides = [backgroundOverride(ident("row.bg"))]
    row.children = [cell]
    var each = Aetherux_Protocol_UINode()
    each.id = "tb_each"
    each.type = .each
    each.layoutStyle.direction = .vertical
    each.repeater.itemsStateKey = "set:rows"
    each.repeater.itemVariableName = "row"
    each.repeater.key = ident("row.id")
    each.children = [row]
    var scrollNode = Aetherux_Protocol_UINode()
    scrollNode.id = "tb_scroll"
    scrollNode.type = .scrollView
    scrollNode.layoutStyle.direction = .vertical
    scrollNode.layoutStyle.width = dp(288)
    scrollNode.layoutStyle.height = dp(600)
    scrollNode.scrollVirtualized = false
    scrollNode.children = [each]
    var root = Aetherux_Protocol_UINode()
    root.id = "tb_root"
    root.type = .stack
    root.children = [scrollNode]
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "tb_test"
    screen.root = root

    func delta(_ ids: [Int], entities: Bool) throws -> Data {
      var d = Aetherux_Protocol_StateDelta()
      var set = Aetherux_Protocol_StatePatchOperation()
      set.op = .patchOpReplace
      set.setID = "set:rows"
      for id in ids {
        if entities {
          var op = Aetherux_Protocol_StatePatchOperation()
          op.op = .patchOpReplace
          op.entityType = "row"
          op.entityID = "\(id)"
          for (k, v) in [("id", "\(id)"), ("label", "Label \(id)"), ("bg", "#00000000")] {
            var literal = Aetherux_Protocol_LiteralValue()
            literal.stringValue = v
            op.entityProperties[k] = literal
          }
          d.operations.append(op)
        }
        set.entityIds.append("row:\(id)")
      }
      d.operations.append(set)
      return try d.serializedData()
    }

    let initialIds = Array(1...20)
    var response = Aetherux_Protocol_LayoutResponse()
    response.visualTree = TestLinker.link(screen)
    response.initialEntities = try delta(initialIds, entities: true)
    let tracker = NodeInvalidationTracker()
    let viewport = AetherHostState()
    let stateStore = StateStore()
    try applySerializedLayout(
      bytes: try response.serializedData(), viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let rootNode = try XCTUnwrap(viewport.findNodeById("tb_root"))
    XCTAssertEqual(upbFindById(vp: vp, id: "tb_each").children(vp: vp).count, 20)

    var rendered: [String] = []
    RenderProbe.onRender = { node, vp in rendered.append("\(node.id(vp: vp))#\(node.handle)")
    }

    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 320, height: 640),
      rootView: AnyView(
        RenderSwiftUINode(node: rootNode, viewportState: viewport, stateStore: stateStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: 320, height: 640)))
    defer {
      host.teardown()
      RenderProbe.onRender = nil
      withExtendedLifetime(viewport) {}
    }
    /// Runs the run loop until a pass renders nothing new (at least 0.1s, at most 2s), so a late
    /// render on a loaded machine is still counted.
    func settle() {
      host.layoutIfNeeded()
      let deadline = Date().addingTimeInterval(2)
      RunLoop.current.run(until: Date().addingTimeInterval(0.1))
      var seen = rendered.count
      while Date() < deadline {
        host.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
        if rendered.count == seen { break }
        seen = rendered.count
      }
    }
    /// The canvas's turn (`handleDrainedChanges`) for keys already in the store; returns what
    /// re-rendered.
    func update(_ keys: [String]) -> [String] {
      rendered.removeAll()
      let changed = viewport.applyChangedKeysFast(keys)
      let targets = tracker.invalidationTargets(forHandles: changed, viewportState: viewport)
      tracker.requestRedraws(targets)
      XCTAssertFalse(targets.needsCanvasRedraw, "\(keys) must not redraw the canvas")
      XCTAssertTrue(tracker.invalidate(stateKeys: Set(keys), nodeIds: targets.nodeIds))
      settle()
      return rendered
    }

    settle()
    let mounted = rendered.count
    let lastRowId = upbFindById(vp: vp, id: "tb_each").children(vp: vp).last?.id(vp: vp) ?? ""
    XCTAssertTrue(tracker.isMounted(lastRowId), "every row is realised (\(lastRowId))")

    func patchRows(_ patches: [(id: String, prop: String, value: String)]) throws {
      var d = Aetherux_Protocol_StateDelta()
      for p in patches {
        var op = Aetherux_Protocol_StatePatchOperation()
        op.op = .patchOpReplace
        op.entityType = "row"
        op.entityID = p.id
        var literal = Aetherux_Protocol_LiteralValue()
        literal.stringValue = p.value
        op.entityProperties[p.prop] = literal
        d.operations.append(op)
      }
      _ = try stateStore.applyStateDelta(bytes: try d.serializedData())
    }

    // S1: select row 3.
    try patchRows([(id: "3", prop: "bg", value: "#FEE2E2")])
    let select = update(["set:rows"])
    // S2: relabel rows 1 and 11.
    try patchRows([
      (id: "1", prop: "label", value: "Label 1 !!!"),
      (id: "11", prop: "label", value: "Label 11 !!!"),
    ])
    let partial = update(["set:rows"])
    // S3: swap index 1 (id 2) and index 18 (id 19).
    var s3Ids = initialIds
    s3Ids.swapAt(1, 18)
    _ = try? stateStore.applyStateDelta(bytes: try delta(s3Ids, entities: false))
    let swap = update(["set:rows"])
    // S4: remove index 2 (id 3).
    var s4Ids = s3Ids
    s4Ids.remove(at: 2)
    _ = try? stateStore.applyStateDelta(bytes: try delta(s4Ids, entities: false))
    let remove = update(["set:rows"])
    // S4 -> S3: re-insert it.
    _ = try? stateStore.applyStateDelta(bytes: try delta(s3Ids, entities: false))
    let reinsert = update(["set:rows"])

    print(
      "TABLEBENCH mount=\(mounted) select=\(select.count) partial=\(partial.count) "
        + "swap=\(swap.count) remove=\(remove.count) reinsert=\(reinsert.count)\n"
        + "  select=\(select)\n  partial=\(partial)\n  swap=\(swap)\n  remove=\(remove)\n"
        + "  reinsert=\(reinsert)")
    let order = upbFindById(vp: vp, id: "tb_each").children(vp: vp).map { $0.id(vp: vp) }
    XCTAssertEqual(order.count, 20)
    XCTAssertTrue(order[1].hasPrefix("tb_each:k19"), "the swap is in the tree: \(order)")
    XCTAssertTrue(order[2].hasPrefix("tb_each:k3"), "and so is the re-insert: \(order)")
    // Android: select 1, partial 2, swap 2, remove 2, reinsert 5. Before keyed lean rows and the
    // narrowest-target resolver iOS re-rendered select 3, swap 3, remove 18, reinsert 25.
    // Select only re-renders the row's view, but SwiftUI still re-evaluates the bodies of its
    // id-less cell and label without consulting `RenderSwiftUINode.==` (an explicit
    // `.equatable()` does not change that), so it stays at the row's 3 nodes. SwiftUI decides how
    // many times it evaluates those bodies (once or twice, by load), so select and reinsert count
    // the distinct nodes rendered: the re-inserted row's 3 nodes and the EACH. A swap or removal
    // re-renders only the EACH: every surviving row keeps its handle and is skipped. The counts
    // are exact so that fewer renders (a missed update) fail as well as more.
    XCTAssertEqual(Set(select).count, 3, "\(select)")
    XCTAssertTrue(select.allSatisfy { $0.contains("tb_each:k3") || !$0.contains("tb_each:k") })
    XCTAssertEqual(partial.count, 2, "\(partial)")
    XCTAssertEqual(
      Set(partial.map { $0.split(separator: "#")[0] }),
      ["tb_each:k1:node_1", "tb_each:k11:node_1"])
    XCTAssertEqual(swap.map { $0.split(separator: "#")[0] }, ["tb_each"], "\(swap)")
    XCTAssertEqual(remove.map { $0.split(separator: "#")[0] }, ["tb_each"], "\(remove)")
    XCTAssertEqual(Set(reinsert).count, 4, "\(reinsert)")
    XCTAssertEqual(reinsert.first?.split(separator: "#").first, "tb_each", "\(reinsert)")
    XCTAssertTrue(
      reinsert.dropFirst().allSatisfy { $0.contains("tb_each:k3") || !$0.contains("tb_each:k") },
      "only the re-inserted row renders: \(reinsert)")
  }

  /// A repeater under a scroll view registers its rows as lazy items, and a row is realised when
  /// the `LazyVStack` builds it: the first rows are, the rows far below the fold are not, so a
  /// change inside them needs no work. Hiding the repeater keeps its rows registered, so a row
  /// that comes back without its body re-running still redraws.
  @MainActor
  func testLazyRepeaterRowsAreRealisedWhenBuilt() throws {
    let savedWindow = PerfFlags.repeaterWindow
    PerfFlags.repeaterWindow = 0
    defer { PerfFlags.repeaterWindow = savedWindow }
    var label = Aetherux_Protocol_UINode()
    label.id = "lz_label"
    label.type = .text
    label.layoutStyle.height.dp = 40
    label.stateBindings = [binding("value", ident("row.label"))]
    var each = Aetherux_Protocol_UINode()
    each.id = "lz_each"
    each.type = .each
    each.layoutStyle.direction = .vertical
    each.repeater.itemsStateKey = "set:rows"
    each.repeater.itemVariableName = "row"
    each.repeater.key = ident("row.id")
    each.children = [label]
    var scrollNode = Aetherux_Protocol_UINode()
    scrollNode.id = "lz_scroll"
    scrollNode.type = .scrollView
    scrollNode.layoutStyle.direction = .vertical
    scrollNode.layoutStyle.height.dp = 400
    scrollNode.children = [each]
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "lz_test"
    screen.root = box("lz_root", children: [scrollNode])

    var initial = Aetherux_Protocol_StateDelta()
    var set = Aetherux_Protocol_StatePatchOperation()
    set.op = .patchOpReplace
    set.setID = "set:rows"
    for id in 1...200 {
      var op = Aetherux_Protocol_StatePatchOperation()
      op.op = .patchOpReplace
      op.entityType = "row"
      op.entityID = "\(id)"
      for (k, v) in [("id", "\(id)"), ("label", "Row \(id)")] {
        var literal = Aetherux_Protocol_LiteralValue()
        literal.stringValue = v
        op.entityProperties[k] = literal
      }
      initial.operations.append(op)
      set.entityIds.append("row:\(id)")
    }
    initial.operations.append(set)
    var response = Aetherux_Protocol_LayoutResponse()
    response.visualTree = TestLinker.link(screen)
    response.initialEntities = try initial.serializedData()
    let tracker = NodeInvalidationTracker()
    let viewport = AetherHostState()
    let stateStore = StateStore()
    try applySerializedLayout(
      bytes: try response.serializedData(), viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let rows = upbFindById(vp: vp, id: "lz_each").children(vp: vp)
    XCTAssertEqual(rows.count, 200)
    let rootNode = try XCTUnwrap(viewport.findNodeById("lz_root"))

    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 320, height: 640),
      rootView: AnyView(
        RenderSwiftUINode(node: rootNode, viewportState: viewport, stateStore: stateStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: 320, height: 640)))
    defer {
      host.teardown()
      withExtendedLifetime(viewport) {}
    }
    host.layoutIfNeeded()
    RunLoop.current.run(until: Date().addingTimeInterval(0.3))
    host.layoutIfNeeded()

    let first = rows[0].handle
    let last = rows[199].handle
    XCTAssertFalse(tracker.isUnrealizedLazyItem(first), "the first row was built")
    XCTAssertTrue(tracker.isUnrealizedLazyItem(last), "the last row was never built")

    func patchRow200(_ labelValue: String) throws {
      var d = Aetherux_Protocol_StateDelta()
      var op = Aetherux_Protocol_StatePatchOperation()
      op.op = .patchOpReplace
      op.entityType = "row"
      op.entityID = "200"
      var literal = Aetherux_Protocol_LiteralValue()
      literal.stringValue = labelValue
      op.entityProperties["label"] = literal
      d.operations.append(op)
      _ = try stateStore.applyStateDelta(bytes: try d.serializedData())
    }

    // A change inside the unbuilt row needs nothing.
    typealias Targets = NodeInvalidationTracker.InvalidationTargets
    try patchRow200("changed")
    var changed = viewport.applyChangedKeysFast(["set:rows"])
    XCTAssertFalse(changed.isEmpty)
    XCTAssertEqual(
      tracker.invalidationTargets(forHandles: changed, viewportState: viewport),
      Targets(), "an unbuilt row reads the tree fresh when it is built")

    // Dropping the window keeps the registration (the repeater's disappear no longer clears it).
    host.teardown()
    RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    XCTAssertFalse(tracker.isUnrealizedLazyItem(first), "hiding the list keeps its rows realised")
    XCTAssertTrue(tracker.isUnrealizedLazyItem(last))
    try patchRow200("again")
    changed = viewport.applyChangedKeysFast(["set:rows"])
    XCTAssertEqual(
      tracker.invalidationTargets(forHandles: changed, viewportState: viewport), Targets())
  }

  /// A CAMERA_VIEW's children are overlay UI laid over the viewfinder, as on web. They used to be
  /// dropped: never shown, and a binding in them had no view to invalidate, so every write to it
  /// redrew the whole canvas.
  @MainActor
  func testCameraViewRendersItsChildrenAsAnOverlay() throws {
    var hint = Aetherux_Protocol_UINode()
    hint.id = "cam_hint"
    hint.type = .text
    hint.stateBindings = [binding("value", ident("facing"))]
    var camera = Aetherux_Protocol_UINode()
    camera.id = "cam"
    camera.type = .cameraView
    camera.children = [hint]

    let viewportState = AetherHostState()
    let stateStore = StateStore()
    stateStore.setState(key: "facing", value: "back")
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("cam_root", children: [camera])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let tracker = NodeInvalidationTracker()
    let bounds = CGRect(x: 0, y: 0, width: 390, height: 844)
    let host = TestWindowHost(
      frame: bounds,
      rootView: RenderSwiftUINode(
        node: upbRoot(vp: vp), viewportState: viewportState, stateStore: stateStore
      )
      .environment(\.nodeInvalidation, tracker)
      .frame(width: bounds.width, height: bounds.height))
    host.layoutIfNeeded()
    RunLoop.current.run(until: Date().addingTimeInterval(0.1))
    XCTAssertTrue(tracker.isMounted("cam_hint"), "overlay child mounted")

    stateStore.setState(key: "facing", value: "front")
    let changed = viewportState.applyChangedKeysFast(["facing"])
    let ids = viewportState.nodeIds(forHandles: changed, isMounted: { tracker.isMounted($0) })
    XCTAssertTrue(ids.contains("cam_hint"))
    XCTAssertTrue(tracker.invalidate(stateKeys: ["facing"], nodeIds: ids), "no redraw")
    host.teardown()
    withExtendedLifetime(viewportState) {}
  }

  /// C1 late-bound theme tokens: `applyColorScheme(dark:)` restyles shared `StyleSet` slots,
  /// invalidates cached
  /// `AttributedString` runs whose packed span colors changed, and reports only the themed slots
  /// so `NodeInvalidationTracker` repaints their mounted ancestor without touching flat subtrees.
  @MainActor
  func testApplyColorSchemeRestylesLinkedOwnAndSpanTokensAndInvalidatesOnlyThemedSubtrees() throws {
    let suffix = UUID().uuidString.prefix(8).lowercased()
    let inkToken = "ri.c1.ink.\(suffix)"
    let flatToken = "ri.c1.flat.\(suffix)"
    let spanToken = "ri.c1.span.\(suffix)"

    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = "ri-c1-tokens-\(suffix)"
    for (key, hex) in [
      (inkToken, "#102030"),
      ("\(inkToken).dark", "#D0E0F0"),
      (flatToken, "#336699"),
      (spanToken, "#AA1122"),
      ("\(spanToken).dark", "#EE8899"),
    ] {
      var t = Aetherux_Protocol_DesignToken()
      t.key = key
      t.type = "color"
      t.stringVal = hex
      bundle.tokens.append(t)
    }
    XCTAssertTrue(TokenResolver.shared.loadBundle(try bundle.serializedData()))

    let viewportState = AetherHostState()
    _ = viewportState.applyColorScheme(dark: false)
    defer {
      _ = viewportState.applyColorScheme(dark: false)
      withExtendedLifetime(viewportState) {}
    }

    // Style 1 uses themed token 1 (`inkToken`); style 2 uses non-varying token 2 (`flatToken`);
    // style 3 uses themed text paint color token 3 (`spanToken`) for `StyledRun.style`.
    var inkPaint = Aetherux_Protocol_PaintFacet()
    inkPaint.backgroundColor.tokenID = 1
    var flatPaint = Aetherux_Protocol_PaintFacet()
    flatPaint.backgroundColor.tokenID = 2
    var spanPaint = Aetherux_Protocol_PaintFacet()
    spanPaint.textStyle.color.tokenID = 3
    var ref1 = Aetherux_Protocol_StyleRef()
    ref1.paint = 1
    var ref2 = Aetherux_Protocol_StyleRef()
    ref2.paint = 2
    var ref3 = Aetherux_Protocol_StyleRef()
    ref3.paint = 3
    var set1 = Aetherux_Protocol_StyleSet()
    set1.combos = [ref1]
    var set2 = Aetherux_Protocol_StyleSet()
    set2.combos = [ref2]
    var set3 = Aetherux_Protocol_StyleSet()
    set3.combos = [ref3]
    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "ri-c1-styles-\(suffix)"
    table.tokens = [inkToken, flatToken, spanToken]
    table.paints = [inkPaint, flatPaint, spanPaint]
    table.sets = [set1, set2, set3]
    XCTAssertTrue(StyleTables.load(table))

    // 1. Linked themed box (`style = 1`).
    var linkedInk = box("c1_linked_ink")
    linkedInk.style = 1

    // 2. Linked flat box (`style = 2`, token has no `.dark` variant).
    var linkedFlat = box("c1_linked_flat")
    linkedFlat.style = 2

    // 3. Static text with a themed styled run (`styled_runs[0].style = 3`).
    var run = Aetherux_Protocol_StyledRun()
    run.startIndex = 0
    run.length = 5
    run.style = 3
    var styledText = Aetherux_Protocol_UINode()
    styledText.id = "c1_styled_text"
    styledText.type = .text
    styledText.textValue = "Hello"
    styledText.styledRuns = [run]

    // Wrap the themed nodes and the flat node under separate mounted ancestors so we can verify
    // `invalidationTargets` marks only the themed branch. Include a dummy state binding on each
    // branch container so `RENDER_FLAG_MAY_BE_INVALIDATED` is set and the containers mount as
    // `InvalidatableSwiftUINode` subscribers.
    var themedBranch = box("c1_themed_branch", children: [linkedInk, styledText])
    themedBranch.stateBindings = [binding("accessibility_label", ident("branch_label"))]
    var flatBranch = box("c1_flat_branch", children: [linkedFlat])
    flatBranch.stateBindings = [binding("accessibility_label", ident("branch_label"))]

    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("c1_root", children: [themedBranch, flatBranch])
    // Already linked: its nodes name sets in the table this test loads.
    try applySerializedLayout(
      bytes: try screen.serializedData(), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    let gen = c_upb_tree_generation(vp)
    registerViewportGeneration(vp: vp)

    let tracker = NodeInvalidationTracker()
    _ = tracker.publisher(for: "c1_themed_branch")
    _ = tracker.publisher(for: "c1_flat_branch")

    let inkNode = try XCTUnwrap(viewportState.findNodeById("c1_linked_ink"))
    let flatNode = try XCTUnwrap(viewportState.findNodeById("c1_linked_flat"))
    let textNode = try XCTUnwrap(viewportState.findNodeById("c1_styled_text"))

    // Light mode checks.
    XCTAssertFalse(upbColorSchemeIsDark())
    XCTAssertEqual(
      inkNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFF10_2030))
    XCTAssertEqual(
      flatNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFF33_6699))
    let lightSpans = textNode.packedTextSpans(vp: vp)
    XCTAssertEqual(lightSpans.first?.fgArgb, 0xFFAA_1122)
    let lightAttr = buildAetherAttributedString(
      text: "Hello",
      spans: lightSpans,
      baseFontSize: 14,
      baseWeight: .regular,
      baseDesign: .default,
      baseItalic: false,
      cacheHandle: textNode.handle,
      cacheViewport: vp,
      cacheGeneration: gen
    )
    XCTAssertEqual(lightAttr.runs.first?.foregroundColor, Color(argb: 0xFFAA_1122))

    // Flip to dark mode: only `inkNode` and `textNode` should be reported changed.
    let changedToDark = Set(viewportState.applyColorScheme(dark: true))
    XCTAssertTrue(upbColorSchemeIsDark())
    XCTAssertEqual(changedToDark, [inkNode.handle, textNode.handle])
    XCTAssertFalse(changedToDark.contains(flatNode.handle))

    // Repeat call with the same scheme changes nothing.
    XCTAssertEqual(viewportState.applyColorScheme(dark: true), [])

    // Linked style and `resolveThemeColor("var(...)")` both resolve dark.
    XCTAssertEqual(
      inkNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFFD0_E0F0))
    XCTAssertEqual(
      resolveThemeColor("var(--\(inkToken))", viewportState: viewportState),
      Color(argb: 0xFFD0_E0F0))

    // Packed spans updated in place on the same `(handle, vp, gen)` must not hit the stale light
    // `AttributedString` cache entry.
    let darkSpans = textNode.packedTextSpans(vp: vp)
    XCTAssertEqual(darkSpans.first?.fgArgb, 0xFFEE_8899)
    let darkAttr = buildAetherAttributedString(
      text: "Hello",
      spans: darkSpans,
      baseFontSize: 14,
      baseWeight: .regular,
      baseDesign: .default,
      baseItalic: false,
      cacheHandle: textNode.handle,
      cacheViewport: vp,
      cacheGeneration: gen
    )
    XCTAssertEqual(darkAttr.runs.first?.foregroundColor, Color(argb: 0xFFEE_8899))

    // Lean themed descendants escalate to `c1_themed_branch`'s subtree epoch without touching
    // `c1_flat_branch`. And the restyle dirty phases are paint-only, then forgotten once taken.
    let changedHandles = Array(changedToDark)
    let dirtyPhases = takeDirtyPhases(vp: vp, handles: changedHandles)
    XCTAssertEqual(dirtyPhases, Array(repeating: .paint, count: changedHandles.count))
    XCTAssertTrue(dirtyPhases.allSatisfy(\.isPaintOnly))
    XCTAssertEqual(
      takeDirtyPhases(vp: vp, handles: changedHandles),
      Array(repeating: .all, count: changedHandles.count),
      "second take after draining falls back to .all")

    let targets = tracker.invalidationTargets(
      forHandles: changedHandles, phases: dirtyPhases, viewportState: viewportState)
    XCTAssertEqual(targets.subtreeIds, ["c1_themed_branch"])
    XCTAssertFalse(targets.subtreeIds.contains("c1_flat_branch"))
  }

  /// Subtree append (`InsertNode` at `index = -1`) and `<Suspense>` subtree replacement
  /// (`UpdateNode` with `replaceChildren = true` wrapped in a `LayoutResponse` envelope):
  /// existing siblings preserve their `NodeHandle`s across `InsertNode` so only the parent list
  /// container invalidates (zero sibling re-renders), and `<Suspense>` replacement swaps the
  /// placeholder's children in place while applying accompanying `stateDelta`.
  func testSubtreeAppendAndSuspenseReplacementViaApplyTreePatchesFast() throws {
    var row1 = Aetherux_Protocol_UINode()
    row1.id = "feed_row_1"
    row1.type = .text
    row1.textValue = "Item 1"

    var row2 = Aetherux_Protocol_UINode()
    row2.id = "feed_row_2"
    row2.type = .text
    row2.textValue = "Item 2"

    var skeleton = Aetherux_Protocol_UINode()
    skeleton.id = "suspense_skeleton"
    skeleton.type = .text
    skeleton.textValue = "Loading..."

    let suspenseSlot = box("suspense_slot", children: [skeleton])
    let feedList = box("feed_list", children: [row1, row2, suspenseSlot])

    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = feedList
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let feedHandleBefore = upbFindById(vp: vp, id: "feed_list").handle
    let row1HandleBefore = upbFindById(vp: vp, id: "feed_row_1").handle
    let row2HandleBefore = upbFindById(vp: vp, id: "feed_row_2").handle
    let suspenseHandleBefore = upbFindById(vp: vp, id: "suspense_slot").handle

    let tracker = NodeInvalidationTracker()
    var bag = Set<AnyCancellable>()
    let feedCounter = subscribe(tracker, "feed_list", into: &bag)
    let row1Counter = subscribe(tracker, "feed_row_1", into: &bag)
    let row2Counter = subscribe(tracker, "feed_row_2", into: &bag)
    let suspenseCounter = subscribe(tracker, "suspense_slot", into: &bag)
    tracker.mount(nodeId: "feed_list")
    tracker.mount(nodeId: "feed_row_1")
    tracker.mount(nodeId: "feed_row_2")
    tracker.mount(nodeId: "suspense_slot")

    // 1. Append a new subtree (`feed_row_3`) to `feed_list` via `InsertNode` (`index = -1`).
    var row3Title = Aetherux_Protocol_UINode()
    row3Title.id = "feed_row_3_title"
    row3Title.type = .text
    row3Title.textValue = "Streamed Item 3"
    let row3 = box("feed_row_3", children: [row3Title])

    var insertOp = Aetherux_Protocol_InsertNode()
    insertOp.parentID = "feed_list"
    insertOp.index = -1
    insertOp.node = row3
    var appendPatch = Aetherux_Protocol_TreePatch()
    appendPatch.insert = insertOp
    var appendPatches = Aetherux_Protocol_TreePatches()
    appendPatches.patches = [appendPatch]

    let appendChanged = viewportState.applyTreePatchesFast(try appendPatches.serializedData())
    XCTAssertEqual(appendChanged, [feedHandleBefore])
    // Sibling handles are preserved across `InsertNode` (`TreeEdit::ReconcileChildren`).
    XCTAssertEqual(upbFindById(vp: vp, id: "feed_row_1").handle, row1HandleBefore)
    XCTAssertEqual(upbFindById(vp: vp, id: "feed_row_2").handle, row2HandleBefore)
    XCTAssertEqual(upbFindById(vp: vp, id: "suspense_slot").handle, suspenseHandleBefore)
    XCTAssertEqual(
      upbFindById(vp: vp, id: "feed_row_3_title").textValue(vp: vp), "Streamed Item 3")

    let appendTargets = tracker.invalidationTargets(
      forHandles: appendChanged, viewportState: viewportState)
    XCTAssertEqual(appendTargets.nodeIds, ["feed_list"])
    XCTAssertTrue(tracker.invalidate(stateKeys: [], nodeIds: appendTargets.nodeIds))
    XCTAssertEqual(feedCounter.value, 1)
    XCTAssertEqual(row1Counter.value, 0, "existing sibling row 1 must not re-render on append")
    XCTAssertEqual(row2Counter.value, 0, "existing sibling row 2 must not re-render on append")
    XCTAssertEqual(suspenseCounter.value, 0)

    // 2. Stream a `<Suspense>` subtree replacement wrapped in a `LayoutResponse` envelope.
    var resolvedText = Aetherux_Protocol_UINode()
    resolvedText.id = "suspense_resolved"
    resolvedText.type = .text
    resolvedText.stateBindings = [binding("value", ident("streamed.headline"))]
    let replacementSlot = box("suspense_slot", children: [resolvedText])

    var updateOp = Aetherux_Protocol_UpdateNode()
    updateOp.nodeID = "suspense_slot"
    updateOp.node = replacementSlot
    updateOp.replaceChildren = true
    var replacePatch = Aetherux_Protocol_TreePatch()
    replacePatch.update = updateOp
    var replacePatches = Aetherux_Protocol_TreePatches()
    replacePatches.patches = [replacePatch]

    var deltaOp = Aetherux_Protocol_StatePatchOperation()
    deltaOp.op = .patchOpReplace
    deltaOp.statePath = "streamed.headline"
    deltaOp.value.stringValue = "Live Weather: 72°F"

    var envelope = Aetherux_Protocol_LayoutResponse()
    envelope.treePatches = replacePatches
    envelope.stateDelta.operations = [deltaOp]

    let replaceChanged = viewportState.applyTreePatchesFast(try envelope.serializedData())
    XCTAssertTrue(replaceChanged.contains(suspenseHandleBefore))
    XCTAssertEqual(upbFindById(vp: vp, id: "suspense_skeleton").handle, -1)
    XCTAssertEqual(
      upbFindById(vp: vp, id: "suspense_resolved").textValue(vp: vp), "Live Weather: 72°F")

    let replaceTargets = tracker.invalidationTargets(
      forHandles: replaceChanged, viewportState: viewportState)
    XCTAssertTrue(replaceTargets.nodeIds.contains("suspense_slot"))
    XCTAssertTrue(tracker.invalidate(stateKeys: [], nodeIds: replaceTargets.nodeIds))
    XCTAssertEqual(suspenseCounter.value, 1)
    XCTAssertEqual(row1Counter.value, 0)
    XCTAssertEqual(row2Counter.value, 0)
    withExtendedLifetime(viewportState) {}
  }
}
