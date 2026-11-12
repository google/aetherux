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

@testable import aether_client_ios_sdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Vertical slice for the pure UPB arena architecture on iOS.
///
/// The Swift counterpart of `client/android/compose/test/UpbSliceTest.kt`, case
/// for case. It proves the whole path end to end: a real `.pb` parses into the
/// arena, `render_tree` is published on the viewport, the C ABI tree bridge
/// walks it, generated accessors read typed fields out of arena memory, and
/// SwiftUI renders the result -- with no intermediate wrapper objects, no
/// attribute map, and no string key lookups anywhere in the path.
///
/// Everything else validates pieces in isolation: the drift guard proves
/// codegen is self-consistent, `UpbBridgeLinkTest` proves the symbols resolve,
/// and the Rust unit tests prove the tree indexes correctly. None of them
/// proves the pieces compose.
final class UpbSliceTest: XCTestCase {

  /// Parses the checked-in sample layout into a viewport.
  ///
  /// The viewport is returned alongside its raw pointer and must be kept alive
  /// by the caller: `vp` is a pointer into the Rust object retained by the
  /// viewport's `UpbTreeRef`, so releasing the last Swift reference frees the
  /// arena and turns every subsequent accessor into a silent default read.
  private func loadDashboard() throws -> (UiViewportState, Int64) {
    let viewportState = UiViewportState()
    let stateStore = StateStore()
    try applySerializedLayout(
      bytes: try loadSampleLayout(), viewportState: viewportState, stateStore: stateStore)
    return (viewportState, viewportState.getRawPointerOrZero())
  }

  /// Locates `search_dashboard.pb` in the test runfiles.
  private func loadSampleLayout() throws -> Data {
    // The linked twin native clients receive (`route_goldens_native`).
    guard let data = TestLinker.goldenRoute("core/test/search_dashboard.pb") else {
      throw XCTSkip("the linked search_dashboard.pb is not present in runfiles")
    }
    return data
  }

  /// Diagnostic: separates "is there a tree?" from "can this ABI read it?".
  ///
  /// Stands in for Android's calling-convention probe. There is no iOS analogue
  /// of `@CriticalNative`, but the two entry points still differ in shape:
  /// `upbFindById` passes a UTF-8 buffer *into* Rust, while `upbRoot` passes
  /// only a scalar. If find-by-id resolves while root does not, the tree was
  /// published fine and the fault is purely in the scalar-only path.
  func testFindByIdAndRootResolveTheSameTree() throws {
    let (viewport, vp) = try loadDashboard()
    defer { withExtendedLifetime(viewport) {} }

    let byId = upbFindById(vp: vp, id: "dashboard_root")
    let byRoot = upbRoot(vp: vp)

    XCTAssertTrue(byId.resolves(vp: vp), "buffer-passing read should resolve")
    XCTAssertTrue(byRoot.resolves(vp: vp), "scalar-only read should resolve")
    XCTAssertEqual(byId.handle, byRoot.handle, "both entry points should name one node")
  }

  /// The parse path actually publishes a tree the C ABI bridge can see.
  ///
  /// This is the single most load-bearing assumption in the architecture: every
  /// accessor resolves against `viewport.render_tree`, and if the real parse
  /// path never populated it, all 602 accessors would silently return defaults.
  func testParsedLayoutPublishesTreeToBridge() throws {
    let (viewport, vp) = try loadDashboard()
    defer { withExtendedLifetime(viewport) {} }
    XCTAssertNotEqual(vp, 0)

    let root = upbRoot(vp: vp)
    XCTAssertNotEqual(root.handle, -1)
    XCTAssertTrue(root.resolves(vp: vp))
    XCTAssertGreaterThan(root.childCount(vp: vp), 0)
  }

  /// Typed fields read out of arena memory match the authored layout.
  func testReadsStronglyTypedFieldsFromArena() throws {
    let (viewport, vp) = try loadDashboard()
    defer { withExtendedLifetime(viewport) {} }
    let root = upbRoot(vp: vp)

    // String read through the C ABI pointer + out-length convention.
    XCTAssertEqual(root.id(vp: vp), "dashboard_root")

    // The legacy UniFFI path agrees, which confirms both read the same tree.
    XCTAssertEqual(viewport.getRootNodeId(), "dashboard_root")

    // find-by-id resolves to the very same handle as traversal.
    XCTAssertEqual(upbFindById(vp: vp, id: "dashboard_root").handle, root.handle)
  }

  /// Parent/child links round trip across the C ABI boundary.
  func testTraversesTreeStructure() throws {
    let (viewport, vp) = try loadDashboard()
    defer { withExtendedLifetime(viewport) {} }
    let root = upbRoot(vp: vp)

    let firstChild = root.child(vp: vp, index: 0)
    XCTAssertTrue(firstChild.resolves(vp: vp))
    XCTAssertEqual(firstChild.parent(vp: vp).handle, root.handle)

    var visited: Int32 = 0
    root.forEachChild(vp: vp) { child in
      XCTAssertTrue(child.resolves(vp: vp))
      visited += 1
    }
    XCTAssertEqual(visited, root.childCount(vp: vp))
  }

  /// SwiftUI draws a hierarchy sourced entirely from arena memory.
  ///
  /// The Android counterpart asserts on rendered text via Compose's semantics
  /// tree. There is no equivalent here: SwiftUI publishes strings only through
  /// `UIAccessibility`, and that tree is never materialized in a plain
  /// `ios_unit_test` because no accessibility runtime is attached -- an
  /// accessibility walk of this hierarchy comes back completely empty.
  ///
  /// So the assertion goes one level lower, to pixels. Rendering the real
  /// layout must produce drawing that an empty viewport does not. That can only
  /// happen if the pointer survived into the view body, traversal reached the
  /// content nodes, and the accessors returned real arena bytes -- the same
  /// chain the Android test covers, proven at the raster instead of the
  /// semantics layer.
  func testRendersArenaContentThroughSwiftUI() throws {
    let (viewport, vp) = try loadDashboard()
    defer { withExtendedLifetime(viewport) {} }
    registerViewportGeneration(vp: vp)

    // The arena half: a text node really is readable through the accessors.
    let arenaText = try XCTUnwrap(
      firstNonEmptyText(vp: vp, node: upbRoot(vp: vp)),
      "sample layout should expose text through the typed accessors")
    XCTAssertFalse(arenaText.isEmpty)

    let populated = try XCTUnwrap(render(viewportState: viewport, node: upbRoot(vp: vp)))

    // Baseline: an unpopulated viewport has no root, so nothing can be drawn.
    let emptyViewport = UiViewportState()
    let blank = try XCTUnwrap(
      render(viewportState: emptyViewport, node: UpbNode(handle: -1)))

    XCTAssertNotEqual(
      populated, blank,
      "rendering the parsed arena should differ from rendering an empty viewport")
  }

  /// Rasterizes `node` through the real renderer and returns the PNG bytes.
  private func render(
    viewportState: UiViewportState, node: UpbNode, stateStore: StateStore = StateStore()
  ) -> Data? {
    let view = RenderSwiftUINode(
      node: node,
      viewportState: viewportState,
      stateStore: stateStore
    )
    .frame(width: 360, height: 640)

    #if canImport(UIKit)
      let hostingController = UIHostingController(rootView: view)
      hostingController.view.frame = CGRect(x: 0, y: 0, width: 360, height: 640)
      let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 360, height: 640))
      window.rootViewController = hostingController
      window.makeKeyAndVisible()
      hostingController.view.setNeedsLayout()
      hostingController.view.layoutIfNeeded()

      let renderer = UIGraphicsImageRenderer(size: CGSize(width: 360, height: 640))
      return renderer.image { context in
        hostingController.view.layer.render(in: context.cgContext)
      }
      .pngData()
    #elseif canImport(AppKit)
      return MainActor.assumeIsolated {
        let hostingView = NSHostingView(rootView: view)
        hostingView.frame = CGRect(x: 0, y: 0, width: 360, height: 640)
        let window = NSWindow(
          contentRect: CGRect(x: 0, y: 0, width: 360, height: 640),
          styleMask: [.borderless],
          backing: .buffered,
          defer: false
        )
        window.contentView = hostingView
        hostingView.needsLayout = true
        hostingView.layoutSubtreeIfNeeded()
        hostingView.displayIfNeeded()
        guard let rep = hostingView.bitmapImageRepForCachingDisplay(in: hostingView.bounds) else {
          return nil
        }
        hostingView.cacheDisplay(in: hostingView.bounds, to: rep)
        return rep.representation(using: .png, properties: [:])
      }
    #endif
  }

  /// Depth-first search for the first non-empty `text_value` in the tree.
  private func firstNonEmptyText(vp: Int64, node: UpbNode) -> String? {
    guard node.resolves(vp: vp) else { return nil }
    let value = node.textValue(vp: vp)
    if !value.isEmpty { return value }
    var found: String?
    node.forEachChild(vp: vp) { child in
      if found == nil { found = firstNonEmptyText(vp: vp, node: child) }
    }
    return found
  }

  /// A handle retained across a layout reload must fail closed.
  ///
  /// SwiftUI `@State` and `@StateObject` hold handles across body
  /// re-evaluations, so this is the behaviour that keeps a stale cache from
  /// dereferencing freed arena memory.
  func testStaleHandlesFailClosedAfterReload() throws {
    let (firstViewport, firstVp) = try loadDashboard()
    let stale = upbRoot(vp: firstVp)
    XCTAssertTrue(stale.resolves(vp: firstVp))

    // Reparsing republishes a tree with a fresh generation.
    let (secondViewport, secondVp) = try loadDashboard()
    XCTAssertFalse(stale.resolves(vp: secondVp))
    XCTAssertEqual(stale.textValue(vp: secondVp), "")

    withExtendedLifetime(firstViewport) {}
    withExtendedLifetime(secondViewport) {}
  }

  /// The native EntityArena ingests binary Protobuf wire bytes across the C ABI
  /// without any JSON hop.
  func testEntityArenaIngestsBinaryProtoAndStateDeltas() throws {
    // Creating a viewport is what forces the native library to initialize.
    let (viewport, vp) = try loadDashboard()
    defer { withExtendedLifetime(viewport) {} }
    XCTAssertNotEqual(vp, 0)

    let sampleProto = Data([
      0x08, 0x65, 0x12, 0x09, 0x6D, 0x65, 0x64, 0x69, 0x61, 0x3A, 0x31, 0x30, 0x31,
    ])
    XCTAssertTrue(upbEntityArenaPutProto(key: "media:101", data: sampleProto))
  }

  // -----------------------------------------------------------------------
  // Action accessors.
  //
  // Two views of `UINode.actions` reach the renderer: `protoAction(forTrigger:)`
  // hands out the typed `Action` (commands, timings) that `handleProtoAction`
  // runs, and `node.actions` is the trigger -> `script_payload` string map every
  // call site falls back to when there is no typed handler. The map used to
  // JSON-encode commands and wrap timings into an envelope for a script
  // interpreter; that interpreter is gone, so these pin that the map is now the
  // raw payload and nothing else.
  // -----------------------------------------------------------------------

  /// Applies `root` as a `UIScreen` and hands the resolved node to `body`.
  ///
  /// The node must not escape: a `UpbNode` is an `Int64` handle into the arena
  /// owned by `viewportState`, and once that is released every accessor
  /// silently returns a zero value instead of crashing, which would turn a
  /// lifetime bug into a passing test asserting empty maps.
  private func withActionNode(
    _ root: Aetherux_Protocol_UINode,
    _ nodeId: String,
    _ body: (UpbNode, Int64) -> Void
  ) {
    let viewportState = UiViewportState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = TestLinker.link(screen)
      try applySerializedLayout(
        bytes: bytes, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("failed to apply action screen: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    guard let node = viewportState.findNodeById(nodeId) else {
      XCTFail("failed to resolve \(nodeId) from the action screen")
      return
    }
    body(node, vp)
    withExtendedLifetime(viewportState) {}
  }

  /// Builds a `Command` from a raw `CommandType` wire number.
  ///
  /// Raw numbers rather than generated case names, matching the production
  /// dispatch: if SwiftProtobuf ever renames a case the test should keep
  /// asserting the same wire contract rather than move with it.
  private func command(
    _ type: Int, _ payload: Aetherux_Protocol_Command.OneOf_Payload?
  ) -> Aetherux_Protocol_Command {
    var cmd = Aetherux_Protocol_Command()
    cmd.type = Aetherux_Protocol_CommandType(rawValue: type)!
    if let payload { cmd.payload = payload }
    return cmd
  }

  /// `COMMAND_TYPE_TOGGLE_STATE`, the smallest command with a parameter.
  private func toggleState(_ key: String) -> Aetherux_Protocol_Command {
    var params = Aetherux_Protocol_ToggleStateParams()
    params.key = key
    return command(1, .toggleStateParams(params))
  }

  private func action(
    trigger: String,
    script: String = "",
    commands: [Aetherux_Protocol_Command] = [],
    debounceMs: UInt32 = 0,
    throttleMs: UInt32 = 0
  ) -> Aetherux_Protocol_Action {
    var value = Aetherux_Protocol_Action()
    value.trigger = trigger
    value.scriptPayload = script
    value.commands = commands
    value.debounceMs = debounceMs
    value.throttleMs = throttleMs
    return value
  }

  private func node(id: String, actions: [Aetherux_Protocol_Action])
    -> Aetherux_Protocol_UINode
  {
    var root = Aetherux_Protocol_UINode()
    root.id = id
    root.actions = actions
    return root
  }

  /// Script-only actions arrive verbatim from the typed arena accessors.
  ///
  /// This is the common case: two arena string reads per action, no `UINode`
  /// parse. The multi-action case is what pins it -- neither ordering nor
  /// content may change between authoring and the map.
  func testScriptOnlyActionsReadStraightFromTypedAccessors() {
    let root = node(
      id: "fast_path_root",
      actions: [
        action(trigger: "onTap", script: "state.count = state.count + 1"),
        action(trigger: "onChange", script: "state.q = $event.value"),
      ])

    withActionNode(root, "fast_path_root") { node, _ in
      XCTAssertEqual(
        node.actions,
        [
          "onTap": "state.count = state.count + 1",
          "onChange": "state.q = $event.value",
        ])
    }
  }

  /// A commands-only action contributes no script to the string map.
  ///
  /// Structured commands are dispatched typed, through `protoAction(forTrigger:)`
  /// and `handleProtoAction`, which every call site consults before it looks at
  /// `node.actions`. The string map therefore hands out the raw (empty)
  /// `script_payload` and never a JSON rendering of the commands: the JSON
  /// interpreter that used to consume that is gone, so an encoded string here
  /// would only be a payload nothing can run.
  func testCommandsOnlyActionContributesNoScript() {
    let root = node(
      id: "commands_root",
      actions: [action(trigger: "onTap", commands: [toggleState("drawer_open")])])

    withActionNode(root, "commands_root") { node, vp in
      XCTAssertEqual(node.actions["onTap"], "", "commands are not rendered into the script map")
      let typed = node.protoAction(forTrigger: "onTap", vp: vp)
      XCTAssertEqual(typed?.commands.count, 1, "the typed path is where the commands live")
      XCTAssertEqual(typed?.commands.first?.type, .toggleState)
    }
  }

  /// An action carrying both encodings exposes each through its own path.
  ///
  /// The typed `Action` (commands) is what the call sites run; the string map
  /// carries the `script_payload` verbatim. (Such an action is a compiler
  /// defect, reported by `reportIfDualEncoded`; this only pins that the string
  /// map does not rewrite the script.)
  func testStringMapCarriesScriptPayloadVerbatimNextToCommands() {
    let root = node(
      id: "both_root",
      actions: [
        action(trigger: "onTap", script: "custom()", commands: [toggleState("ignored")])
      ])

    withActionNode(root, "both_root") { node, vp in
      XCTAssertEqual(node.actions["onTap"], "custom()")
      XCTAssertEqual(node.protoAction(forTrigger: "onTap", vp: vp)?.commands.count, 1)
    }
  }

  /// Debounce and throttle no longer re-wrap the script into a JSON envelope.
  ///
  /// The timings are typed fields on the `Action` and are applied by
  /// `handleProtoAction`; the string map hands out the bare `script_payload`.
  func testTimingsDoNotWrapTheScriptPayload() {
    let root = node(
      id: "timings_root",
      actions: [
        action(trigger: "onInput", script: "search()", debounceMs: 250, throttleMs: 100),
        action(trigger: "onTap", commands: [toggleState("drawer_open")], debounceMs: 250),
      ])

    withActionNode(root, "timings_root") { node, vp in
      XCTAssertEqual(node.actions["onInput"], "search()")
      XCTAssertEqual(node.actions["onTap"], "")
      let typed = node.protoAction(forTrigger: "onInput", vp: vp)
      XCTAssertEqual(typed?.debounceMs, 250)
      XCTAssertEqual(typed?.throttleMs, 100)
    }
  }

  /// An empty typed action still occupies its trigger.
  ///
  /// iOS-specific, with no Android analogue. The canvas resolves handlers with
  /// a `??` chain that falls through from `actions` to `componentProp`
  /// (`UiViewportCanvas.swift:1393`). The previous iOS accessor filtered empty
  /// payloads out, so an action with a trigger and nothing else became `nil`
  /// and the chain fell through to the legacy `componentProp` spelling. Android
  /// never filtered, so matching it means `""` is returned instead -- non-nil,
  /// and therefore shadowing the fallback.
  ///
  /// That is the intended "typed field wins" precedence, but it is invisible at
  /// the call site and easy to revert by re-adding an `isEmpty` guard, so it is
  /// pinned here explicitly.
  func testEmptyTypedActionShadowsComponentPropFallback() {
    var root = node(id: "shadow_root", actions: [action(trigger: "onTap")])
    var legacy = Aetherux_Protocol_LiteralValue()
    legacy.stringValue = "legacyHandler()"
    root.componentProps = ["onTap": legacy]

    withActionNode(root, "shadow_root") { node, vp in
      XCTAssertEqual(
        node.componentProp("onTap", vp: vp), "legacyHandler()",
        "the fallback the chain would reach must actually be present")
      XCTAssertNotNil(node.actions["onTap"], "an empty typed action still claims its trigger")
      XCTAssertEqual(node.actions["onTap"], "")

      let resolved = node.actions["onTap"] ?? node.componentProp("onTap", vp: vp) ?? ""
      XCTAssertEqual(resolved, "", "the typed action must shadow the componentProp fallback")
    }
  }

  // -----------------------------------------------------------------------
  // Repeaters.
  //
  // `NODE_TYPE_EACH` is expanded by the Rust core at layout-apply time from
  // the JSON list stored under the repeater's items key (`repeater_items` in
  // `upb_parser.rs`). The core also owns the filter: it narrows the list and
  // applies `max_results` *before* mounting, so the instances the renderer
  // receives are already the visible ones. Each kept item mounts the
  // template's children under `"<eachId>:<i>:<childId>"`, where `<i>` numbers
  // the kept items -- so ids renumber as a query narrows, and the rendered
  // text is the stabler thing to assert.
  //
  // These tests used to be written against a flat projection
  // (`<items>.length`, `<items>.<i>.<field>`) that the core never reads, and
  // against instance ids (`"list:0"`) it never mints, so every one of them
  // saw an empty list. Nothing caught it: the iOS SDK did not compile, so
  // this file had never run.
  // -----------------------------------------------------------------------

  /// `item.title` as a CEL select expression, the shape the compiler emits for
  /// a template binding.
  private func itemTitleExpr() -> Google_Api_Expr_V1alpha1_Expr {
    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = "item"
    var select = Google_Api_Expr_V1alpha1_Expr()
    select.selectExpr.operand = ident
    select.selectExpr.field = "title"
    return select
  }

  /// An EACH node over `items` whose template is a TEXT bound to `item.title`.
  private func repeaterNode(
    id: String = "list", filter: Aetherux_Protocol_FilterInfo? = nil
  ) -> Aetherux_Protocol_UINode {
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "value"
    binding.ast = itemTitleExpr()
    var row = Aetherux_Protocol_UINode()
    row.id = "row"
    row.type = .text
    row.stateBindings = [binding]

    var info = Aetherux_Protocol_RepeaterInfo()
    info.itemsStateKey = "items"
    info.itemVariableName = "item"
    info.indexVariableName = "i"
    if let filter { info.filter = filter }

    var each = Aetherux_Protocol_UINode()
    each.id = id
    each.type = .each
    each.repeater = info
    each.children = [row]
    return each
  }

  private func filterInfo(
    queryKey: String = "q",
    fields: [String] = ["title"],
    mode: Aetherux_Protocol_MatchMode = .unspecified,
    maxResults: Int32 = 0
  ) -> Aetherux_Protocol_FilterInfo {
    var filter = Aetherux_Protocol_FilterInfo()
    filter.queryStateKey = queryKey
    filter.matchFields = fields
    filter.matchMode = mode
    filter.maxResults = maxResults
    return filter
  }

  /// Seeds the repeater's list.
  ///
  /// The core reads one JSON list out of the items key; it has no notion of a
  /// per-field projection. `kind` rides along so a filter can match on a field
  /// that is not the one the template renders.
  private func seedItems(_ titles: [String], in stateStore: StateStore) {
    let rows = titles.map { "{\"title\":\"\($0)\",\"kind\":\"fruit\"}" }.joined(separator: ",")
    stateStore.setState(key: "items", value: "[\(rows)]")
  }

  /// Applies `root` as a screen over `stateStore` and returns the viewport.
  private func applyScreen(
    _ root: Aetherux_Protocol_UINode, stateStore: StateStore
  ) throws -> UiViewportState {
    let viewportState = UiViewportState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    return viewportState
  }

  /// Writes `query` to the filter's key and rebuilds.
  ///
  /// Filtering happens in the core at expansion time, so a query only takes
  /// effect once the repeaters reading that key have been re-expanded. This is
  /// the same call the canvas makes when it drains state changes.
  private func setQuery(
    _ query: String, on viewport: UiViewportState, stateStore: StateStore
  ) throws {
    stateStore.setState(key: "q", value: query)
    _ = try viewport.applyDataUpdate(updates: ["q": query])
  }

  /// The text the mounted instances render, in order.
  ///
  /// Read fresh each time: a rebuild republishes the tree, so both the node
  /// and the arena pointer have to be looked up again.
  private func rowTitles(
    _ viewport: UiViewportState, _ id: String = "list"
  ) throws -> [String] {
    let vp = viewport.getRawPointerOrZero()
    let list = try XCTUnwrap(viewport.findNodeById(id))
    return list.children.map { $0.textValue(vp: vp) }
  }

  /// The core expands the repeater from the list under its items key: one
  /// instance per item, in index order, ids `"<eachId>:<i>:<childId>"`, and
  /// the template's `item.title` binding resolved against that item.
  func testRepeaterExpandsFromItsItemsList() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Banana", "Cherry"], in: stateStore)
    let viewport = try applyScreen(repeaterNode(), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }
    let vp = viewport.getRawPointerOrZero()

    let list = try XCTUnwrap(viewport.findNodeById("list"))
    XCTAssertEqual(list.nodeType, .each)
    let kids = list.children
    XCTAssertEqual(kids.map { $0.id }, ["list:0:row", "list:1:row", "list:2:row"])
    XCTAssertEqual(kids.map { $0.textValue(vp: vp) }, ["Apple", "Banana", "Cherry"])

    // The core already decided what is visible (it applies `FilterInfo` while expanding), so the
    // renderer's own pass is an identity.
    let visible = repeaterVisibleChildren(
      of: list, info: list.repeaterInfoVal(vp: vp), stateStore: stateStore)
    XCTAssertEqual(visible.map { $0.id }, kids.map { $0.id })
  }

  /// The expanded instances reach the raster through the real EACH builder:
  /// the renderer draws what the core mounted, with no re-expansion of its
  /// own. Same pixel-level proof as `testRendersArenaContentThroughSwiftUI`,
  /// for the same reason.
  func testRepeaterRendersExpandedChildren() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Banana", "Cherry"], in: stateStore)
    let viewport = try applyScreen(repeaterNode(), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())
    let list = try XCTUnwrap(viewport.findNodeById("list"))

    let populated = try XCTUnwrap(
      render(viewportState: viewport, node: list, stateStore: stateStore))

    // Baseline: the same builder over a repeater whose list never resolved
    // has no instances to draw.
    let emptyStore = StateStore()
    let emptyViewport = try applyScreen(repeaterNode(), stateStore: emptyStore)
    defer { withExtendedLifetime(emptyViewport) {} }
    registerViewportGeneration(vp: emptyViewport.getRawPointerOrZero())
    let emptyList = try XCTUnwrap(emptyViewport.findNodeById("list"))
    XCTAssertTrue(emptyList.children.isEmpty)
    let blank = try XCTUnwrap(
      render(viewportState: emptyViewport, node: emptyList, stateStore: emptyStore))

    XCTAssertNotEqual(
      populated, blank, "rendering three expanded rows should differ from rendering none")
  }

  /// Substring is the default and matches case-insensitively anywhere in any
  /// of `match_fields`; an empty query lets everything through.
  func testRepeaterFilterSubstring() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Banana", "Cherry"], in: stateStore)
    let viewport = try applyScreen(
      repeaterNode(filter: filterInfo(fields: ["title"])), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }

    XCTAssertEqual(try rowTitles(viewport), ["Apple", "Banana", "Cherry"], "no query yet")

    try setQuery("AN", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), ["Banana"], "case-insensitive, anywhere in the field")

    try setQuery("  e  ", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), ["Apple", "Cherry"], "query is trimmed")

    try setQuery("zzz", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), [], "nothing matches")

    try setQuery("", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), ["Apple", "Banana", "Cherry"], "cleared query")
  }

  /// A field the items do not carry never matches, but another listed field
  /// still can: an item passes when any one field matches.
  func testRepeaterFilterMatchesAnyListedField() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Banana"], in: stateStore)
    let viewport = try applyScreen(
      repeaterNode(filter: filterInfo(fields: ["missing", "kind"])), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }

    try setQuery("fru", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), ["Apple", "Banana"], "every item is a fruit")

    try setQuery("apple", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), [], "title is not a listed field, so it cannot match")
  }

  func testRepeaterFilterPrefix() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Apricot", "Banana"], in: stateStore)
    let viewport = try applyScreen(
      repeaterNode(filter: filterInfo(mode: .prefix)), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }

    try setQuery("ap", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), ["Apple", "Apricot"])

    try setQuery("an", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), [], "a substring hit is not a prefix hit")
  }

  func testRepeaterFilterExact() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Apple Pie", "apple"], in: stateStore)
    let viewport = try applyScreen(
      repeaterNode(filter: filterInfo(mode: .exact)), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }

    try setQuery("Apple", on: viewport, stateStore: stateStore)
    XCTAssertEqual(try rowTitles(viewport), ["Apple", "apple"], "exact is still case-insensitive")
  }

  /// `max_results` caps what is kept, after filtering and in index order.
  func testRepeaterFilterMaxResults() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Banana", "Apricot", "Avocado"], in: stateStore)
    let viewport = try applyScreen(
      repeaterNode(filter: filterInfo(mode: .prefix, maxResults: 2)), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }

    XCTAssertEqual(
      try rowTitles(viewport), ["Apple", "Banana"],
      "the cap applies even before a query is typed")

    try setQuery("a", on: viewport, stateStore: stateStore)
    XCTAssertEqual(
      try rowTitles(viewport), ["Apple", "Apricot"], "the cap counts matches, not candidates")
  }

  /// The core re-reads the query on every rebuild, so the same node yields a
  /// different subset after the query key changes and the whole list again
  /// once it is cleared. This is what the canvas' redraw re-evaluates.
  func testRepeaterFilterFollowsQueryChanges() throws {
    let stateStore = StateStore()
    seedItems(["Apple", "Banana", "Cherry"], in: stateStore)
    let viewport = try applyScreen(repeaterNode(filter: filterInfo()), stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }

    /// Rasterises the list as it stands. A rebuild republishes the tree, so
    /// the generation and the node both have to be re-read before each draw.
    func draw() throws -> AnyHashable {
      registerViewportGeneration(vp: viewport.getRawPointerOrZero())
      let list = try XCTUnwrap(viewport.findNodeById("list"))
      return try XCTUnwrap(render(viewportState: viewport, node: list, stateStore: stateStore))
    }

    let all = try draw()
    try setQuery("cherry", on: viewport, stateStore: stateStore)
    let narrowed = try draw()
    try setQuery("", on: viewport, stateStore: stateStore)
    let restored = try draw()

    XCTAssertEqual(try rowTitles(viewport), ["Apple", "Banana", "Cherry"])
    XCTAssertNotEqual(all, narrowed, "one matching row should draw differently from three")
    XCTAssertEqual(all, restored, "clearing the query restores the full list")
  }

  /// A repeater whose items key was never populated has no `<items>.length`.
  /// The core then expands nothing and the builder shows whatever children the
  /// node has, unchanged: an EACH without repeater info keeps its static
  /// children, exactly as the JSON builder did for a value it could not parse.
  func testRepeaterWithoutLengthRendersStaticChildren() throws {
    var staticRow = Aetherux_Protocol_UINode()
    staticRow.id = "static_row"
    staticRow.type = .text
    staticRow.textValue = "placeholder"
    var each = Aetherux_Protocol_UINode()
    each.id = "list"
    each.type = .each
    each.children = [staticRow]

    let stateStore = StateStore()
    stateStore.setState(key: "q", value: "nomatch")
    let viewport = try applyScreen(each, stateStore: stateStore)
    defer { withExtendedLifetime(viewport) {} }
    let vp = viewport.getRawPointerOrZero()
    let list = try XCTUnwrap(viewport.findNodeById("list"))
    XCTAssertEqual(list.children.map { $0.id }, ["static_row"])

    // Without repeater info the node has no filter to apply.
    XCTAssertNil(list.repeaterInfoVal(vp: vp))
    XCTAssertEqual(
      repeaterVisibleChildren(of: list, info: nil, stateStore: stateStore).map { $0.id },
      ["static_row"])

    // And even a configured filter is inert while `<items>.length` is absent.
    let info = TypedRepeaterInfo(
      itemsStateKey: "items",
      itemVariableName: "item",
      indexVariableName: "",
      filterQueryStateKey: "q",
      filterMatchFields: ["title"],
      filterKeywordsField: "",
      filterMatchModeCode: 0,
      filterMaxResults: 0)
    XCTAssertNil(stateStore.getState(key: "items.length"))
    XCTAssertEqual(
      repeaterVisibleChildren(of: list, info: info, stateStore: stateStore).map { $0.id },
      ["static_row"])
  }
}
