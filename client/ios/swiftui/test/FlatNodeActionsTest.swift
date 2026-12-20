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
#elseif canImport(AppKit)
  import AppKit
#endif

@MainActor
final class FlatNodeActionsTest: XCTestCase {

  private static let scrollID = "page"
  private static let cardID = "card"
  nonisolated(unsafe) private var savedHistory: [String] = []

  override func setUp() {
    super.setUp()
    savedHistory = Router.shared.history
    PerfFlags.fastText = true
    PerfFlags.fastTextFontFallback = true
    PerfFlags.precomputedTreeAndAbi = true
    FastTextFontRegistry.ensureInitialized()
  }

  override func tearDown() {
    Router.shared.history = savedHistory
    super.tearDown()
  }

  private final class RecordingNavigation: NavigationListener, @unchecked Sendable {
    var urls: [String] = []

    func onNavigate(url: String, replace: Bool) {
      urls.append(url)
    }

    func onTitleChanged(title: String) {}
  }

  private func uiNode(
    _ id: String,
    _ type: Aetherux_Protocol_NodeType,
    _ build: (inout Aetherux_Protocol_UINode) -> Void = { _ in }
  ) -> Aetherux_Protocol_UINode {
    var node = Aetherux_Protocol_UINode()
    node.id = id
    node.type = type
    build(&node)
    return node
  }

  private func text(
    _ id: String,
    _ value: String,
    _ build: (inout Aetherux_Protocol_UINode) -> Void = { _ in }
  ) -> Aetherux_Protocol_UINode {
    uiNode(id, .text) { node in
      node.textValue = value
      build(&node)
    }
  }

  private func setState(_ trigger: String, _ key: String, _ value: String)
    -> Aetherux_Protocol_Action
  {
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .setState
    cmd.setStateParams.key = key
    cmd.setStateParams.value.stringValue = value

    var act = Aetherux_Protocol_Action()
    act.trigger = trigger
    act.commands = [cmd]
    return act
  }

  private func page(_ item: Aetherux_Protocol_UINode) -> Aetherux_Protocol_UINode {
    uiNode(Self.scrollID, .scrollView) { sv in
      sv.layoutStyle.direction = .vertical
      sv.children = [
        uiNode("\(Self.scrollID)_stack", .stack) { stack in
          stack.layoutStyle.direction = .vertical
          stack.layoutStyle.gap.dp = 16
          stack.layoutStyle.padding.top.dp = 16
          stack.layoutStyle.padding.bottom.dp = 16
          stack.layoutStyle.padding.left.dp = 16
          stack.layoutStyle.padding.right.dp = 16
          stack.children = [item]
        }
      ]
    }
  }

  private func apply(_ root: Aetherux_Protocol_UINode) throws -> (AetherHostState, StateStore) {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "flat_actions"
    screen.root = root
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewportState,
      stateStore: stateStore
    )
    return (viewportState, stateStore)
  }

  private func profileCard() -> Aetherux_Protocol_UINode {
    uiNode(Self.cardID, .stack) { card in
      card.testID = "card"
      card.layoutStyle.direction = .vertical
      card.layoutStyle.gap.dp = 8
      card.actions = [setState("onTap", "card_tapped", "yes")]
      card.children = [
        text("title", "Ada Lovelace") { $0.a11YHeadingLevel = 2 },
        text("body", "Analyst"),
        text("price", "$5") { $0.a11YLabel = "Five dollars" },
        uiNode("avatar", .image) { img in
          img.layoutStyle.width.dp = 48
          img.layoutStyle.height.dp = 48
          img.url = "https://example.com/avatar.png"
          img.imageAlt = "Avatar"
        },
        uiNode("follow", .button) { btn in
          btn.children = [text("follow_label", "Follow")]
          btn.actions = [setState("onTap", "followed", "yes")]
        },
      ]
    }
  }

  private func buildScene(_ viewportState: AetherHostState, _ itemID: String) -> FlatScene {
    let vp = viewportState.getRawPointerOrZero()
    let item = upbFindById(vp: vp, id: itemID)
    XCTAssertTrue(item.isValid)
    let result = FlatScene.build(
      vp: vp,
      itemHandle: item.handle,
      widthPx: 328,
      density: 1.0,
      fontScale: 1.0,
      isRtl: false,
      dark: false
    )
    XCTAssertNotNil(
      result.scene,
      "Expected flat scene, got fallbackReasons=0x\(String(result.fallbackReasons, radix: 16))"
    )
    return result.scene!
  }

  func testStateTapAndLinkNavigationMatchSwiftUIClick() throws {
    let stateItem = uiNode("tap_card", .stack) {
      $0.testID = "tap_card"
      $0.layoutStyle.direction = .vertical
      $0.actions = [setState("onTap", "tapped", "yes")]
      $0.children = [text("tap_label", "Tap me")]
    }
    let navItem = uiNode("nav_card", .stack) {
      $0.testID = "nav_card"
      $0.layoutStyle.direction = .vertical
      $0.url = "/details"
      $0.children = [text("nav_label", "Open details")]
    }
    let root = uiNode("root", .stack) {
      $0.layoutStyle.direction = .vertical
      $0.children = [stateItem, navItem]
    }

    let (flatVs, flatStore) = try apply(root)
    defer { withExtendedLifetime(flatVs) {} }
    let flatNav = RecordingNavigation()
    let env = FlatActionEnv(
      viewportState: flatVs,
      stateStore: flatStore,
      navigationListener: flatNav
    )
    let vp = flatVs.getRawPointerOrZero()

    XCTAssertTrue(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "tap_card").handle))
    XCTAssertTrue(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "nav_card").handle))
    XCTAssertFalse(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "tap_label").handle))
    XCTAssertFalse(
      FlatNodeActions.hasLongClick(vp: vp, handle: upbFindById(vp: vp, id: "tap_card").handle))

    XCTAssertEqual(flatStore.getState(key: "tapped"), "yes")
    XCTAssertEqual(flatNav.urls, ["/details"])
  }

  func testButtonClickAndLongPressMatchSwiftUI() throws {
    let root = uiNode("root", .stack) {
      $0.layoutStyle.direction = .vertical
      $0.children = [
        uiNode("btn", .button) { b in
          b.textValue = "Save"
          b.testID = "btn"
          b.actions = [setState("onClick", "saved", "yes")]
        },
        uiNode("disabled_btn", .button) { b in
          b.textValue = "Nope"
          b.disabled = true
          b.actions = [setState("onClick", "disabled_ran", "yes")]
        },
        uiNode("press_card", .stack) { c in
          c.testID = "press_card"
          c.layoutStyle.direction = .vertical
          c.actions = [setState("onLongPress", "long_pressed", "yes")]
          c.children = [text("press_label", "Hold me")]
        },
      ]
    }

    let (flatVs, flatStore) = try apply(root)
    defer { withExtendedLifetime(flatVs) {} }
    let env = FlatActionEnv(viewportState: flatVs, stateStore: flatStore)
    let vp = flatVs.getRawPointerOrZero()

    XCTAssertTrue(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "btn").handle))
    XCTAssertFalse(
      FlatNodeActions.click(
        env: env, vp: vp, handle: upbFindById(vp: vp, id: "disabled_btn").handle))

    let press = upbFindById(vp: vp, id: "press_card").handle
    XCTAssertTrue(FlatNodeActions.hasLongClick(vp: vp, handle: press))
    XCTAssertTrue(FlatNodeActions.longClick(env: env, vp: vp, handle: press))

    XCTAssertEqual(flatStore.getState(key: "saved"), "yes")
    XCTAssertNil(flatStore.getState(key: "disabled_ran"))
    XCTAssertEqual(flatStore.getState(key: "long_pressed"), "yes")
  }

  #if canImport(UIKit)
    func testA11yHelperExposesSceneNodes() throws {
      let (viewportState, stateStore) = try apply(page(profileCard()))
      defer { withExtendedLifetime(viewportState) {} }
      let scene = buildScene(viewportState, Self.cardID)
      let env = FlatActionEnv(viewportState: viewportState, stateStore: stateStore)

      let host = UIView()
      let helper = FlatA11yHelper(host: host, env: env)
      helper.scene = scene
      helper.vp = viewportState.getRawPointerOrZero()

      var ids: [Int] = []
      helper.getVisibleVirtualViews(&ids)
      XCTAssertEqual(ids, [0, 1, 2, 3, 4, 5])
      XCTAssertEqual(scene.a11yNodeCount, 6)

      let card = helper.createAccessibilityNodeInfo(0)
      XCTAssertEqual(card.className, "android.widget.Button")
      XCTAssertTrue(card.isClickable)
      XCTAssertEqual(card.viewIdResourceName, "card")

      let heading = helper.createAccessibilityNodeInfo(1)
      XCTAssertEqual(heading.className, "android.widget.TextView")
      XCTAssertEqual(heading.text, "Ada Lovelace")
      XCTAssertTrue(heading.isHeading)
      XCTAssertFalse(heading.isClickable)
      XCTAssertNil(heading.viewIdResourceName)

      let body = helper.createAccessibilityNodeInfo(2)
      XCTAssertEqual(body.text, "Analyst")
      XCTAssertFalse(body.isHeading)
      XCTAssertNil(body.contentDescription)

      let price = helper.createAccessibilityNodeInfo(3)
      XCTAssertEqual(price.className, "android.widget.TextView")
      XCTAssertEqual(price.text, "$5")
      XCTAssertEqual(price.contentDescription, "Five dollars")

      let image = helper.createAccessibilityNodeInfo(4)
      XCTAssertEqual(image.className, "android.widget.ImageView")
      XCTAssertEqual(image.contentDescription, "Avatar")
      XCTAssertNil(image.text)

      let button = helper.createAccessibilityNodeInfo(5)
      XCTAssertEqual(button.className, "android.widget.Button")
      XCTAssertEqual(button.text, "Follow")
      XCTAssertTrue(button.isClickable)
      XCTAssertTrue(button.isEnabled)

      let cardBounds = card.boundsInParent
      let headingBounds = heading.boundsInParent
      let bodyBounds = body.boundsInParent
      XCTAssertTrue(cardBounds.contains(headingBounds))
      XCTAssertLessThanOrEqual(headingBounds.maxY, bodyBounds.minY)
      XCTAssertFalse(headingBounds.isEmpty)

      // Touch exploration finds the topmost node: the heading, not the card under it.
      XCTAssertEqual(
        helper.getVirtualViewAt(Float(headingBounds.midX), Float(headingBounds.midY)),
        1
      )

      // ACTION_CLICK runs the node's tap pipeline.
      XCTAssertTrue(helper.performAction(0, action: FlatA11yHelper.ACTION_CLICK))
      XCTAssertTrue(helper.performAction(5, action: FlatA11yHelper.ACTION_CLICK))
      XCTAssertFalse(helper.performAction(2, action: FlatA11yHelper.ACTION_CLICK))

      XCTAssertEqual(stateStore.getState(key: "card_tapped"), "yes")
      XCTAssertEqual(stateStore.getState(key: "followed"), "yes")

      // Traversal order matches pre-order labels.
      let flatOrder = ids.compactMap { id -> String? in
        let info = helper.createAccessibilityNodeInfo(id)
        if let desc = info.contentDescription, !desc.isEmpty { return desc }
        if let txt = info.text, !txt.isEmpty { return txt }
        return nil
      }
      XCTAssertEqual(flatOrder, ["Ada Lovelace", "Analyst", "Five dollars", "Avatar", "Follow"])
    }
  #endif

  private func strExpr(_ s: String) -> Google_Api_Expr_V1alpha1_Expr {
    var expr = Google_Api_Expr_V1alpha1_Expr()
    expr.constExpr.stringValue = s
    return expr
  }

  func testCommandsRefRunsTableEntriesAndHostFunctionsReceiveEvaluatedArgs() throws {
    let lock = NSLock()
    nonisolated(unsafe) var calls: [HostFunctionCall] = []
    HostFunctionRegistry.shared.register("test.record", allowUntrusted: true) { call in
      lock.lock()
      calls.append(call)
      lock.unlock()
      return nil
    }
    defer { HostFunctionRegistry.shared.unregister("test.record") }

    var setFromTable = Aetherux_Protocol_Command()
    setFromTable.type = .setState
    setFromTable.setStateParams.key = "from_table"
    setFromTable.setStateParams.value.stringValue = "yes"

    var callHost = Aetherux_Protocol_Command()
    callHost.type = .invokeHostFunction
    callHost.invokeHostFunctionParams.functionID = "test.record"
    callHost.invokeHostFunctionParams.args["who"] = strExpr("ada")

    var ref = Google_Api_Expr_V1alpha1_Expr()
    ref.listExpr.elements = [strExpr("k_set"), strExpr("k_missing"), strExpr("k_host")]

    let root = uiNode("root", .stack) {
      $0.layoutStyle.direction = .vertical
      $0.children = [
        uiNode("ref_card", .stack) { c in
          c.testID = "ref_card"
          c.layoutStyle.direction = .vertical
          var act = Aetherux_Protocol_Action()
          act.trigger = "onTap"
          act.commandsRef = ref
          c.actions = [act]
          c.children = [text("ref_label", "Tap me")]
        }
      ]
    }

    let vs = AetherHostState()
    defer { withExtendedLifetime(vs) {} }
    let store = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "commands_ref"
    screen.root = root
    var setList = Aetherux_Protocol_CommandList()
    setList.commands = [setFromTable]
    var hostList = Aetherux_Protocol_CommandList()
    hostList.commands = [callHost]
    screen.commandTable["k_set"] = setList
    screen.commandTable["k_host"] = hostList
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: vs,
      stateStore: store
    )

    let env = FlatActionEnv(
      viewportState: vs,
      stateStore: store,
      navigationListener: RecordingNavigation()
    )
    let vp = vs.getRawPointerOrZero()
    XCTAssertTrue(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "ref_card").handle))
    XCTAssertEqual(store.getState(key: "from_table"), "yes")
    XCTAssertEqual(calls.count, 1)
    XCTAssertEqual(calls[0].functionID, "test.record")
    XCTAssertEqual(calls[0].args, ["who": "ada"])
  }

  /// A session screen (an app from another origin, opened in a developer host) never reaches a
  /// host function, not even one registered `allowUntrusted`, which covers only the app's own
  /// untrusted routes. The host's own trusted route does.
  func testHostFunctionsRunForTheAppButNeverForASession() {
    let lock = NSLock()
    nonisolated(unsafe) var calls: [[String: String]] = []
    nonisolated(unsafe) var callStores: [ObjectIdentifier?] = []
    nonisolated(unsafe) var receivedStore: StateStore? = nil
    HostFunctionRegistry.shared.register("test.host", allowUntrusted: true) { call in
      lock.lock()
      calls.append(call.args)
      callStores.append(call.storeID)
      receivedStore = call.stateStore
      lock.unlock()
      call.stateStore?.setState(key: "host.written", value: call.args["name"] ?? "")
      return nil
    }
    defer { HostFunctionRegistry.shared.unregister("test.host") }

    var callHost = Aetherux_Protocol_Command()
    callHost.type = .invokeHostFunction
    callHost.invokeHostFunctionParams.functionID = "test.host"
    callHost.invokeHostFunctionParams.args["name"] = strExpr("opened")

    let sessionStore = StateStore()
    handleProtoCommand(
      callHost, stateStore: sessionStore, navigationListener: nil,
      trust: RouteTrust(
        isTrusted: true, currentRoute: "/x", sessionOrigin: "http://192.168.1.20:8080"))
    XCTAssertTrue(calls.isEmpty)
    XCTAssertNil(receivedStore)
    XCTAssertNil(sessionStore.getState(key: "host.written"))

    let appStore = StateStore()
    handleProtoCommand(
      callHost, stateStore: appStore, navigationListener: nil,
      trust: RouteTrust(isTrusted: true, currentRoute: "/x"))
    XCTAssertEqual(calls, [["name": "opened"]])
    // The call names and exposes the surface store that made it.
    XCTAssertEqual(callStores, [ObjectIdentifier(appStore)])
    XCTAssertTrue(receivedStore === appStore)
    XCTAssertEqual(appStore.getState(key: "host.written"), "opened")
  }

  private func itemField(_ field: String) -> Google_Api_Expr_V1alpha1_Expr {
    var operand = Google_Api_Expr_V1alpha1_Expr()
    operand.identExpr.name = "item"
    var expr = Google_Api_Expr_V1alpha1_Expr()
    expr.selectExpr.operand = operand
    expr.selectExpr.field = field
    return expr
  }

  private func recordHost(_ argField: String) -> Aetherux_Protocol_Command {
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .invokeHostFunction
    cmd.invokeHostFunctionParams.functionID = "test.row"
    cmd.invokeHostFunctionParams.args["who"] = itemField(argField)
    return cmd
  }

  func testListRowVariablesReachCommandsRefAndHostFunctionArgs() throws {
    let lock = NSLock()
    nonisolated(unsafe) var calls: [HostFunctionCall] = []
    HostFunctionRegistry.shared.register("test.row", allowUntrusted: true) { call in
      lock.lock()
      calls.append(call)
      lock.unlock()
      return nil
    }
    defer { HostFunctionRegistry.shared.unregister("test.row") }

    let row = uiNode("row", .stack) { c in
      c.layoutStyle.direction = .vertical
      var act = Aetherux_Protocol_Action()
      act.trigger = "onTap"
      act.commands = [recordHost("name")]
      act.commandsRef = itemField("cmd")
      c.actions = [act]
      c.children = [text("row_label", "Row")]
    }
    let feed = uiNode("feed", .each) {
      $0.repeater.itemsStateKey = "items"
      $0.repeater.itemVariableName = "item"
      $0.children = [row]
    }
    let root = uiNode("root", .stack) {
      $0.layoutStyle.direction = .vertical
      $0.children = [feed]
    }

    let vs = AetherHostState()
    defer { withExtendedLifetime(vs) {} }
    let store = StateStore()
    store.setState(
      key: "items",
      value:
        #"[{"name":"ada","cmd":"k_nick","nick":"countess"},{"name":"bob","cmd":"k_nick","nick":"builder"}]"#
    )
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "row_scope"
    screen.root = root
    var nickList = Aetherux_Protocol_CommandList()
    nickList.commands = [recordHost("nick")]
    screen.commandTable["k_nick"] = nickList
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: vs,
      stateStore: store
    )

    let env = FlatActionEnv(
      viewportState: vs,
      stateStore: store,
      navigationListener: RecordingNavigation()
    )
    let vp = vs.getRawPointerOrZero()
    XCTAssertTrue(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "feed:1:row").handle)
    )
    XCTAssertTrue(
      FlatNodeActions.click(env: env, vp: vp, handle: upbFindById(vp: vp, id: "feed:0:row").handle)
    )
    XCTAssertEqual(calls.compactMap { $0.args["who"] }, ["bob", "builder", "ada", "countess"])
  }

  func testPrewarmLocalAssetImageDecodesOtaAssetIntoMemoryCache() throws {
    let name = "flat_prewarm_test.png"
    let scratch = FileManager.default.temporaryDirectory
      .appendingPathComponent(UUID().uuidString, isDirectory: true)
    let dir = scratch.appendingPathComponent("aether_ota_assets", isDirectory: true)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let savedMemoryCache = ImageCache.memoryCacheOverride
    ImageCache.memoryCacheOverride = DeterministicImageMemoryCache()
    ImageCache.otaAssetsFolderOverride = dir
    let fileURL = dir.appendingPathComponent(name)
    let pngData = makeSolidTestPngData(width: 4, height: 3)
    try pngData.write(to: fileURL)
    let url = "asset://\(name)"
    defer {
      ImageCache.memoryCacheOverride = savedMemoryCache
      ImageCache.otaAssetsFolderOverride = nil
      try? FileManager.default.removeItem(at: scratch)
    }

    XCTAssertTrue(prewarmLocalAssetImage(url))
    let cached = ImageCache.memoryCache.object(forKey: url as NSString)
    XCTAssertNotNil(cached)
    XCTAssertFalse(prewarmLocalAssetImage("asset://missing.png"))
    XCTAssertFalse(prewarmLocalAssetImage("https://example.com/a.png"))
  }
}
