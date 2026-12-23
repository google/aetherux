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

import AVFoundation
import AetherProtocol
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

class AetherHostTests: XCTestCase {

  /// Resets the process-global URL mocks between tests.
  ///
  /// `MockURLProtocol.canInit(with:)` returns `true` for *every* request and
  /// `MockURLProtocol.requestHandler` is a `static var`, so a handler installed by one test stays
  /// installed for the rest of the suite. Most server-action tests set the globals and never
  /// restore them (`testServerActionDispatchesAndUpdatesState` at ~:596 is the main offender;
  /// only the test at ~:2652 uses `defer`).
  ///
  /// The symptom is a failure attributed to an unrelated test: a request that completes after its
  /// own test has finished runs the stale handler, and its `XCTAssert`s are recorded against
  /// whichever test is executing at that moment. This was observed as
  /// `testTextInputInitialValSync` failing with "Missing request body" and a `/api/translate`
  /// Content-Type assertion -- neither of which that test contains. It does not reproduce every
  /// run, because it depends on request timing.
  ///
  /// Clearing the handler here means a leaked late request hits the `guard let handler` in
  /// `startLoading()` and fails its own request instead of corrupting an unrelated test. The
  /// injected session is also invalidated so any still-running server-action task is cancelled
  /// before the next test begins.
  override func tearDown() {
    PrefetchManager.shared.clear()
    MockURLProtocol.requestHandler = nil
    let injected = urlSessionForServerActions
    urlSessionForServerActions = URLSession.shared
    if injected !== URLSession.shared {
      injected.invalidateAndCancel()
    }
    super.tearDown()
  }

  /// Server-action tests drive relative `/api/...` URLs through a mocked session; dev mode is what
  /// permits an untrusted route to use the plain-http base URL those resolve against.
  override func setUp() {
    super.setUp()
    RuntimeEnv.shared.isDevMode = true
    PrefetchManager.shared.clear()
    // Start every test with no handler so a request leaked by a previous test's server action
    // can never be answered by (or attributed to) a handler this test installs later.
    MockURLProtocol.requestHandler = nil
  }

  /// An untrusted `RouteTrust` can never read the clipboard, but the same trust still lets the
  /// route write inside its `sandbox.` namespace.
  func testUntrustedRouteTrustBlocksClipboardReadButAllowsSandboxWrite() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)
    let trust = RouteTrust.untrusted(route: "/explore/untrusted", allowedRpc: [])
    #if canImport(UIKit)
      UIPasteboard.general.string = "host-secret"
    #elseif canImport(AppKit)
      NSPasteboard.general.clearContents()
      NSPasteboard.general.setString("host-secret", forType: .string)
    #endif

    dispatchNativePluginCall(
      plugin: "clipboard",
      method: "readText",
      callbackId: "cb_clip_untrusted",
      params: "{\"targetStateKey\":\"sandbox.clip\"}",
      engine: engine,
      trust: trust,
      stateStore: stateStore
    )
    XCTAssertNil(stateStore.getState(key: "sandbox.clip"))
    XCTAssertNil(stateStore.getState(key: "clip"))

    let setAction = setStateCmd("storage.note", "hello")
    handleProtoCommand(setAction, stateStore: stateStore, navigationListener: nil, trust: trust)
    XCTAssertEqual(
      stateStore.getState(key: "\(SecurityConstants.sandboxPrefix)storage.note"), "hello")
    XCTAssertNil(stateStore.getState(key: "storage.note"))

    handleProtoCommand(
      setAction, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "storage.note"), "hello")
  }

  @MainActor
  private func captureNodeSnapshot(rootNode: TestNode, fileName: String) {
    let stateStore = StateStore()
    let viewportState = AetherHostState()
    insertTestNodeIntoRustCore(viewportState: viewportState, parentId: "", node: rootNode)
    guard let upbRootNode = viewportState.findNodeById(rootNode.id) else {
      XCTFail("Failed to resolve root UpbNode for \(rootNode.id)")
      return
    }

    // Setup recursive SwiftUI render node
    let view = RenderSwiftUINode(
      node: upbRootNode,
      viewportState: viewportState,
      stateStore: stateStore
    )
    .frame(width: 360, height: 640)  // 360x640 logical points

    let host = TestWindowHost(
      frame: CGRect(x: 0, y: 0, width: 360, height: 640),
      rootView: view
    )
    defer { host.teardown() }
    host.layoutIfNeeded()

    #if canImport(UIKit)
      // Draw onto UIImage via synchronous Layer rendering for headless environments
      let renderer = UIGraphicsImageRenderer(size: CGSize(width: 360, height: 640))
      let image = renderer.image { context in
        host.controller.view.layer.render(in: context.cgContext)
      }
      guard let pngData = image.pngData() else {
        XCTFail("Failed to generate PNG data")
        return
      }
    #elseif canImport(AppKit)
      let nsView = host.hostingView
      guard
        let rep = nsView.bitmapImageRepForCachingDisplay(in: nsView.bounds)
      else {
        XCTFail("Failed to create NSBitmapImageRep")
        return
      }
      nsView.cacheDisplay(in: nsView.bounds, to: rep)
      guard let pngData = rep.representation(using: .png, properties: [:]) else {
        XCTFail("Failed to generate PNG data")
        return
      }
    #endif

    // Save to outputs directory
    let outputsDir = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] ?? "/tmp"
    let outputPath = URL(fileURLWithPath: outputsDir).appendingPathComponent(fileName)

    do {
      try pngData.write(to: outputPath)
      print("[Snapshot Success] Saved iOS SwiftUI snapshot to: \(outputPath.path)")
    } catch {
      XCTFail("Failed to write PNG file: \(error)")
    }
  }

  func testDesignTokensAndStyleResolver() {
    var token = Aetherux_Protocol_DesignToken()
    token.key = "color-primary"
    token.type = "color"
    token.stringVal = "#3B82F6"

    var dimToken = Aetherux_Protocol_DesignToken()
    dimToken.key = "space-medium"
    dimToken.type = "dimension"
    dimToken.floatVal = 16.0

    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = "test_hash_ios"
    bundle.tokens = [token, dimToken]

    TokenResolver.shared.loadBundle(bundle)

    var colorVal = Aetherux_Protocol_ColorValue()
    colorVal.tokenKey = "color-primary"
    let resolvedColor = TokenResolver.shared.resolveColor(colorVal)
    XCTAssertNotNil(resolvedColor)

    var dimVal = Aetherux_Protocol_DimensionValue()
    dimVal.tokenKey = "space-medium"
    let resolvedDim = TokenResolver.shared.resolveDimension(dimVal)
    XCTAssertEqual(resolvedDim, 16.0)

    // A linked style table keeps token references late-bound: the facet carries the key.
    var paint = Aetherux_Protocol_PaintFacet()
    paint.backgroundColor.tokenKey = "color-primary"
    var styleSet = Aetherux_Protocol_StyleSet()
    var base = Aetherux_Protocol_StyleRef()
    base.paint = 1
    styleSet.combos = [base]
    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "style_hash_ios"
    table.paints = [paint]
    table.sets = [styleSet]
    XCTAssertTrue(StyleTables.load(table))
    XCTAssertFalse(StyleTables.load(Data([0xFF, 0xFF])), "garbage is not a StyleTable")
  }

  @MainActor
  func testCaptureViewportSnapshot() {
    let textNode = TestNode(
      id: "lbl_test",
      nodeType: ClientNodeType.text,
      attributes: ["value": "AetherUX iOS Snapshot Test", "fontSize": "20", "color": "#0f172a"],
      children: [],
      actions: [:],
      stateBindings: [:]
    )
    let rootNode = TestNode(
      id: "root_stack",
      nodeType: ClientNodeType.stack,
      attributes: ["direction": "vertical", "padding": "16", "background": "#f8fafc"],
      children: [textNode],
      actions: [:],
      stateBindings: [:]
    )
    captureNodeSnapshot(rootNode: rootNode, fileName: "ios_swiftui_snapshot_test.png")
  }

  @MainActor
  func testCaptureGmChipSnapshot() {
    let rootNode = create_gm_chip_test_node()
    captureNodeSnapshot(rootNode: rootNode, fileName: "ios_gm_chip.png")
  }

  func testUpbPatchApplication() {
    let viewportState = AetherHostState()

    // 1. Insert an initial node to be patched
    viewportState.applyPatchInstruction(
      operation: 0,  // INSERT_NODE
      parentId: "",
      nodeId: "lbl_mvp_title",
      nodeType: 2,  // Text
      attributes: ["value": "Initial Text"],
      actions: [:],
      stateBindings: [:]
    )

    // Verify initial state
    XCTAssertEqual(viewportState.getRootNodeId(), "lbl_mvp_title")
    let vp = viewportState.getRawPointerOrZero()
    let initialNode = viewportState.findNodeById("lbl_mvp_title")
    XCTAssertNotNil(initialNode)
    XCTAssertEqual(initialNode?.textValueStr(vp: vp), "Initial Text")

    // 2. Serialized patch bytes.
    //
    // `TreePatches` is the wire form the core accepts; an update carries a whole replacement
    // node rather than a property delta. (This used to be written against `LayoutPatches` and
    // `applySerializedPatch`, neither of which exists -- `PropertyPatch` is a Rust-side struct
    // the core emits outward, not a proto a client can send in.)
    var updated = Aetherux_Protocol_UINode()
    updated.id = "lbl_mvp_title"
    updated.type = .text
    updated.textValue = "AetherUX + UPB Streaming!"

    var update = Aetherux_Protocol_UpdateNode()
    update.nodeID = "lbl_mvp_title"
    update.node = updated

    var patch = Aetherux_Protocol_TreePatch()
    patch.update = update

    var patches = Aetherux_Protocol_TreePatches()
    patches.patches = [patch]

    do {
      let patchData = try patches.serializedData()
      _ = try viewportState.applyTreePatches(patches: patchData)

      // 3. Verify the updated state
      let updatedVp = viewportState.getRawPointerOrZero()
      let updatedNode = viewportState.findNodeById("lbl_mvp_title")
      XCTAssertNotNil(updatedNode)
      XCTAssertEqual(updatedNode?.textValueStr(vp: updatedVp), "AetherUX + UPB Streaming!")
    } catch {
      XCTFail("Failed to apply UPB patch: \(error)")
    }
  }

  @MainActor
  func testCaptureInfoCardSnapshot() {
    let rootNode = create_info_card_test_node()
    captureNodeSnapshot(rootNode: rootNode, fileName: "ios_info_card.png")
  }

  @MainActor
  func testCaptureClickableHelloWorldSnapshot() {
    let rootNode = create_clickable_hello_world_test_node()
    captureNodeSnapshot(rootNode: rootNode, fileName: "ios_clickable_hello_world.png")
  }

  @MainActor
  func testCaptureDynamicLayoutSnapshot() {

    LegacyComponentRegistry.register(type: "avatar") { attributes, children, context in
      let size = attributes["fontSize"] ?? "32px"
      let url =
        attributes["src"]
        ?? "https://images.unsplash.com/photo-1534528741775-53994a69daeb?w=96&h=96&fit=crop"
      let innerNode = TestNode(
        id: "avatar_inner",
        nodeType: .box,
        attributes: ["width": size, "height": size, "borderRadius": "9999"],
        children: [
          TestNode(
            id: "avatar_img",
            nodeType: .image,
            attributes: [
              "src": url, "width": "100%", "height": "100%", "resizeMode": "aspectFill",
            ],
            children: [],
            actions: [:],
            stateBindings: [:]
          )
        ],
        actions: [:],
        stateBindings: [:]
      )
      return context.renderUpbNode(node: innerNode)
    }

    LegacyComponentRegistry.register(type: "avatar_v2") { attributes, children, context in
      let size = attributes["fontSize"] ?? "32px"
      let url =
        attributes["src"]
        ?? "https://images.unsplash.com/photo-1534528741775-53994a69daeb?w=96&h=96&fit=crop"
      let innerNode = TestNode(
        id: "avatar_inner",
        nodeType: .box,
        attributes: ["width": size, "height": size, "borderRadius": "9999"],
        children: [
          TestNode(
            id: "avatar_img",
            nodeType: .image,
            attributes: [
              "src": url, "width": "100%", "height": "100%", "resizeMode": "aspectFill",
            ],
            children: [],
            actions: [:],
            stateBindings: [:]
          )
        ],
        actions: [:],
        stateBindings: [:]
      )
      return context.renderUpbNode(node: innerNode)
    }

    LegacyComponentRegistry.register(type: "text_badge") { attributes, children, context in
      let bg = attributes["background"] ?? "rgba(0,0,0,0.8)"
      let color = attributes["color"] ?? "#fff"
      let value = attributes["value"] ?? ""
      let innerNode = TestNode(
        id: "badge_inner",
        nodeType: .box,
        attributes: [
          "background": bg, "borderRadius": "4", "paddingHorizontal": "6", "paddingVertical": "2",
        ],
        children: [
          TestNode(
            id: "badge_text",
            nodeType: .text,
            attributes: ["value": value, "color": color, "fontSize": "11", "fontWeight": "medium"],
            children: [],
            actions: [:],
            stateBindings: [:]
          )
        ],
        actions: [:],
        stateBindings: [:]
      )
      return context.renderUpbNode(node: innerNode)
    }

    LegacyComponentRegistry.register(type: "action_chip") { attributes, children, context in
      let label = attributes["label"] ?? ""
      let iconUrl = attributes["icon_url"] ?? ""
      var childNodes: [TestNode] = []
      if !iconUrl.isEmpty {
        childNodes.append(
          TestNode(
            id: "action_chip_icon",
            nodeType: .image,
            attributes: ["src": iconUrl, "width": "18px", "height": "18px"],
            children: [],
            actions: [:],
            stateBindings: [:]
          )
        )
      }
      childNodes.append(
        TestNode(
          id: "action_chip_text",
          nodeType: .text,
          attributes: [
            "value": label, "color": "#3c4043", "fontSize": "13", "fontWeight": "medium",
            "maxLines": "1",
          ],
          children: [],
          actions: [:],
          stateBindings: [:]
        )
      )
      let innerNode = TestNode(
        id: "action_chip_inner",
        nodeType: .box,
        attributes: [
          "background": "#fff", "borderRadius": "16", "border": "1px solid #dadce0",
          "paddingHorizontal": "12", "paddingVertical": "6", "height": "32px",
        ],
        children: [
          TestNode(
            id: "action_chip_stack",
            nodeType: .stack,
            attributes: ["direction": "horizontal", "gap": "6", "alignItems": "center"],
            children: childNodes,
            actions: [:],
            stateBindings: [:]
          )
        ],
        actions: [:],
        stateBindings: [:]
      )
      return context.renderUpbNode(node: innerNode)
    }

    LegacyComponentRegistry.register(type: "review_stars") { attributes, children, context in
      let ratingStr = attributes["rating"] ?? "5.0"
      let rating = Double(ratingStr) ?? 5.0
      let filledStars = Int(round(rating))
      var starsStr = ""
      for i in 0..<5 {
        starsStr += i < filledStars ? "★" : "☆"
      }
      let innerNode = TestNode(
        id: "review_stars_text",
        nodeType: .text,
        attributes: ["value": starsStr, "color": "#f59e0b", "fontSize": "10"],
        children: [],
        actions: [:],
        stateBindings: [:]
      )
      return context.renderUpbNode(node: innerNode)
    }

    let inputPath = "/tmp/snapshots/dynamic_layout.json"
    guard FileManager.default.fileExists(atPath: inputPath) else {
      print(
        "[Warning] /tmp/snapshots/dynamic_layout.json not found. Skipping iOS dynamic snapshot test."
      )
      return
    }

    do {
      let data = try Data(contentsOf: URL(fileURLWithPath: inputPath))
      if let jsonDict = try JSONSerialization.jsonObject(with: data, options: []) as? [String: Any],
        let rootNode = parseJsonDictToTestNode(jsonDict)
      {

        let outputNamePath = "/tmp/snapshots/dynamic_layout_output_name.txt"
        var outputName = "ios_dynamic_layout.png"
        if FileManager.default.fileExists(atPath: outputNamePath),
          let name = try? String(contentsOfFile: outputNamePath, encoding: .utf8)
        {
          outputName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        }

        captureNodeSnapshot(rootNode: rootNode, fileName: outputName)
      } else {
        XCTFail("Failed to parse layout JSON into rendering nodes")
      }
    } catch {
      XCTFail("Failed to execute iOS dynamic snapshot test: \(error)")
    }
  }

  private func parseJsonDictToTestNode(_ dict: [String: Any]) -> TestNode? {
    guard let id = dict["id"] as? String,
      let typeStr = dict["type"] as? String
    else {
      return nil
    }

    let nodeType: ClientNodeType
    switch typeStr {
    case "Box": nodeType = .box
    case "Stack": nodeType = .stack
    case "Text": nodeType = .text
    case "Image": nodeType = .image
    case "Input": nodeType = .input
    case "ScrollView": nodeType = .scrollView
    case "Canvas", "SVG": nodeType = .svg
    case "HTML": nodeType = .html
    default: nodeType = .box
    }

    var attributes: [String: String] = [:]
    if let attrsObj = dict["attributes"] as? [String: Any] {
      for (k, v) in attrsObj {
        attributes[k] = String(describing: v)
      }
    }

    var children: [TestNode] = []
    if let childrenArr = dict["children"] as? [[String: Any]] {
      for childDict in childrenArr {
        if let childNode = parseJsonDictToTestNode(childDict) {
          children.append(childNode)
        }
      }
    }

    var actions: [String: String] = [:]
    if let actObj = dict["actions"] as? [String: String] {
      actions = actObj
    }

    var stateBindings: [String: String] = [:]
    if let sbObj = dict["stateBindings"] as? [String: String] {
      stateBindings = sbObj
    }

    return TestNode(
      id: id,
      nodeType: nodeType,
      attributes: attributes,
      children: children,
      actions: actions,
      stateBindings: stateBindings
    )
  }

  func testProtobufLayoutApplication() {
    let viewportState = AetherHostState()
    let stateStore = StateStore()

    // The linked twin native clients receive (`route_goldens_native`).
    guard let data = TestLinker.goldenRoute("core/test/search_dashboard.pb") else {
      XCTFail("Failed to find the linked search_dashboard.pb in runfiles")
      return
    }

    do {
      try applySerializedLayout(bytes: data, viewportState: viewportState, stateStore: stateStore)

      XCTAssertEqual(viewportState.getRootNodeId(), "dashboard_root")

      let vp = viewportState.getRawPointerOrZero()
      let rootNode = viewportState.findNodeById("dashboard_root")
      XCTAssertNotNil(rootNode)
      XCTAssertEqual(rootNode?.nodeType, .stack)
      XCTAssertEqual(rootNode?.directionVal(vp: vp), STACK_DIRECTION_VERTICAL)

      let headerNode = viewportState.findNodeById("mvp_header_box")
      XCTAssertNotNil(headerNode)
      XCTAssertEqual(headerNode?.nodeType, .box)

    } catch {
      XCTFail("Failed to apply protobuf layout: \(error)")
    }
  }

  func testServerActionDispatchesAndUpdatesState() async {
    let stateStore = StateStore()
    stateStore.setState(key: "source_text", value: "hello")

    var p = Aetherux_Protocol_ServerActionParams()
    p.url = "/api/translate"
    // Params are literals, sent as written (Android and web agree): `state.source_text` is not
    // a store read.
    p.params = ["text": lit("state.source_text")]
    p.targetStateKey = "translated_text"
    let serverCmd = cmd(.serverAction, .serverActionParams(p))

    // Configure MockURLProtocol
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let mockSession = URLSession(configuration: config)
    urlSessionForServerActions = mockSession
    defer {
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
      mockSession.invalidateAndCancel()
    }

    let expectedResponse = "TRANSLATED: HELLO"

    MockURLProtocol.requestHandler = { request in
      // `MockURLProtocol.requestHandler` is process-wide; ignore any leftover request from an
      // earlier test (such as an in-flight route prefetch) so assertions only run on this call.
      guard request.url?.path == "/api/translate" else { throw URLError(.cancelled) }
      XCTAssertEqual(request.httpMethod, "POST")
      // The request Android's `executeServerAction` sends: JSON both ways over HTTP, and the
      // client identification the layout requests carry.
      XCTAssertEqual(
        request.value(forHTTPHeaderField: "Content-Type"), "application/json; charset=utf-8")
      XCTAssertEqual(request.value(forHTTPHeaderField: "Accept"), "application/json")
      XCTAssertEqual(request.value(forHTTPHeaderField: "X-Aether-Client"), "native")

      // Verify body
      // Note: URLProtocol might not have httpBody populated directly for some configurations,
      // but for URLSession.shared.data(for: request) it usually does if we set it.
      // If it is nil, we might need to check httpBodyStream.
      if let bodyData = request.httpBody {
        if let json = try? JSONSerialization.jsonObject(with: bodyData, options: [])
          as? [String: String]
        {
          XCTAssertEqual(json["text"], "state.source_text")
        } else {
          XCTFail("Invalid request body JSON")
        }
      } else if let stream = request.httpBodyStream {
        // Read from stream
        let data = Data(reading: stream)
        if let json = try? JSONSerialization.jsonObject(with: data, options: [])
          as? [String: String]
        {
          XCTAssertEqual(json["text"], "state.source_text")
        } else {
          XCTFail("Invalid request body JSON from stream")
        }
      } else {
        XCTFail("Missing request body")
      }

      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (response, expectedResponse.data(using: .utf8)!)
    }

    let expectation = self.expectation(description: "Server action completes")

    handleProtoCommand(
      serverCmd, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)

    // Poll for state change
    let start = Date()
    while Date().timeIntervalSince(start) < 2.0 {
      if stateStore.getState(key: "translated_text") == expectedResponse {
        expectation.fulfill()
        break
      }
      try? await Task.sleep(nanoseconds: 10_000_000)  // 10ms
    }

    await fulfillment(of: [expectation], timeout: 2.0)

    XCTAssertEqual(stateStore.getState(key: "translated_text"), expectedResponse)
  }

  func testServerActionBlockedOnUntrustedRouteWhenNotAllowlisted() async {
    let stateStore = StateStore()
    stateStore.setState(key: "status", value: "initial")

    var optimisticExpr = Google_Api_Expr_V1alpha1_Expr()
    optimisticExpr.constExpr.stringValue = "pending"
    var p = Aetherux_Protocol_ServerActionParams()
    p.url = "/api/unallowed_endpoint"
    p.targetStateKey = "status"
    p.optimisticState = optimisticExpr
    p.rollbackOnError = true

    // Only this action's endpoint counts: the shared handler can also see a request another
    // test left in flight.
    var connected = false
    MockURLProtocol.requestHandler = { request in
      if request.url?.path == "/api/unallowed_endpoint" { connected = true }
      throw URLError(.badURL)
    }

    handleProtoCommand(
      cmd(.serverAction, .serverActionParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: ["/resources/delta_append.json"])
    )

    try? await Task.sleep(nanoseconds: 50_000_000)

    XCTAssertFalse(connected)
    XCTAssertEqual(stateStore.getState(key: "status"), "initial")
  }

  func testServerActionAllowedOnUntrustedRouteWhenAllowlisted() async {
    let stateStore = StateStore()
    stateStore.setState(key: "status", value: "initial")

    var p = Aetherux_Protocol_ServerActionParams()
    p.url = "/resources/delta_append.json"
    p.targetStateKey = "status"

    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let mockSession = URLSession(configuration: config)
    urlSessionForServerActions = mockSession

    let expectedResponse = "{\"result\":\"success\"}"

    // The handler is process-wide: a request an earlier test left in flight (its own route's
    // layout, say) can reach it, so only this test's request gets the response; the state
    // assertion below is what proves it was sent.
    MockURLProtocol.requestHandler = { request in
      let ours = request.url?.path == "/resources/delta_append.json"
      let response = HTTPURLResponse(
        url: request.url!, statusCode: ours ? 200 : 404, httpVersion: nil, headerFields: nil)!
      return (response, ours ? expectedResponse.data(using: .utf8)! : Data())
    }

    let expectation = self.expectation(description: "Allowlisted server action completes")

    handleProtoCommand(
      cmd(.serverAction, .serverActionParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: ["/resources/delta_append.json"])
    )

    let start = Date()
    while Date().timeIntervalSince(start) < 2.0 {
      if stateStore.getState(key: "status") == expectedResponse {
        expectation.fulfill()
        break
      }
      try? await Task.sleep(nanoseconds: 10_000_000)
    }

    await fulfillment(of: [expectation], timeout: 2.0)
    XCTAssertEqual(stateStore.getState(key: "status"), expectedResponse)
  }

  func testParallelBatchTruncatedToMax8OnUntrustedRoute() {
    let stateStore = StateStore()

    let items = (1...12).map { setStateCmd("item_\($0)", "val_\($0)") }
    handleProtoAction(
      protoAction("onTap", items),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    for i in 1...8 {
      XCTAssertEqual(stateStore.getState(key: "item_\(i)"), "val_\(i)")
    }
    for i in 9...12 {
      XCTAssertNil(stateStore.getState(key: "item_\(i)"))
    }
  }

  func testParallelBatchUntruncatedOnTrustedRoute() {
    let stateStore = StateStore()

    let items = (1...12).map { setStateCmd("item_\($0)", "val_\($0)") }
    handleProtoAction(
      protoAction("onTap", items),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    for i in 1...12 {
      XCTAssertEqual(stateStore.getState(key: "item_\(i)"), "val_\(i)")
    }
  }

  func testDelayedRecursionDepthDroppedOnUntrustedRoute() async {
    let stateStore = StateStore()

    var delayed = Aetherux_Protocol_DelayedCommandParams()
    delayed.delayMs = 50
    delayed.command = setStateCmd("deep_key", "deep_val")

    handleProtoCommand(
      cmd(.delayed, .delayedCommandParams(delayed)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: []),
      depth: SecurityConstants.maxRecursionDepthUntrusted
    )

    try? await Task.sleep(nanoseconds: 100_000_000)
    XCTAssertNil(stateStore.getState(key: "deep_key"))
  }

  /// An image's `url` is its source, not a link: a tap on a logo inside a clickable row must
  /// reach the row, not navigate to the logo's file.
  func testAnImageUrlIsNotALink() {
    withProtoNode({
      $0.type = .image
      $0.url = "/images/logo.svg"
    }) { node, vp in
      XCTAssertFalse(node.urlIsLink(vp: vp))
      XCTAssertNil(node.linkNavigationVal(vp: vp))
    }
    withProtoNode({ $0.url = "/target" }) { node, vp in
      XCTAssertTrue(node.urlIsLink(vp: vp))
      XCTAssertNotNil(node.linkNavigationVal(vp: vp))
    }
  }

  /// A tappable node is a VoiceOver element: a button for a tap action, a link for a link; a
  /// control with accessibility of its own adds nothing.
  func testTappableNodesAreAccessibilityElements() {
    XCTAssertEqual(
      tapAccessibilityTraits(nodeType: .box, hasTapAction: true, hasLink: false), .isButton)
    XCTAssertEqual(
      tapAccessibilityTraits(nodeType: .stack, hasTapAction: false, hasLink: true), .isLink)
    XCTAssertEqual(
      tapAccessibilityTraits(nodeType: .text, hasTapAction: true, hasLink: true), .isButton)
    XCTAssertNil(tapAccessibilityTraits(nodeType: .box, hasTapAction: false, hasLink: false))
    XCTAssertNil(tapAccessibilityTraits(nodeType: .button, hasTapAction: true, hasLink: false))
    XCTAssertNil(tapAccessibilityTraits(nodeType: .checkbox, hasTapAction: true, hasLink: false))
  }

  /// A typed `link_navigation` node reaches the host's navigation interceptor.
  ///
  /// Drives `performTypedNavigation` with the `TypedLinkNavigation` the arena produced for a node
  /// carrying `url` + `replaces_history_entry` -- the same call the tap gesture makes -- and
  /// asserts the terminal effect: the listener saw the route and the replace flag. The in-app
  /// branch is a typed NAVIGATE command now; there is no action string anywhere in this path.
  func testNavigationInterceptor() {
    let listener = MockNavigationListener()

    withProtoNode({
      $0.url = "/target_profile_details"
      $0.replacesHistoryEntry = true
    }) { node, vp in
      guard let nav = node.linkNavigationVal(vp: vp) else {
        XCTFail("a node with a url must carry navigation")
        return
      }
      performTypedNavigation(
        nav: nav,
        stateStore: StateStore(),
        navigationListener: listener,
        layoutCache: nil,
        namespace: "global"
      )
    }

    XCTAssertTrue(listener.called)
    XCTAssertEqual(listener.lastUrl, "/target_profile_details")
    XCTAssertEqual(listener.lastReplace, true)
  }

  func testTextInputInitialValSync() {
    let stateStore = StateStore()
    stateStore.setState(key: "my_input", value: "Pre-existing Value")

    let viewportState = AetherHostState()
    insertTestNodeIntoRustCore(
      viewportState: viewportState,
      parentId: "",
      node: TestNode(
        id: "input_text",
        nodeType: .input,
        attributes: ["placeholder": "Enter Text", "stateKey": "my_input"],
        children: [],
        actions: [:],
        stateBindings: [:]
      )
    )
    guard let inputNode = viewportState.findNodeById("input_text") else {
      XCTFail("Failed to find input_text node")
      return
    }

    let textField = NativeTextField(
      node: inputNode,
      stateStore: stateStore,
      stateKey: "my_input",
      defaultValue: ""
    )

    XCTAssertEqual(textField.resolvedInitialVal, "Pre-existing Value")
  }

  func testStorageVirtualizationAndEphemeralNamespacing() {
    let stateStore = StateStore()
    Router.shared.clear()
    defer { Router.shared.clear() }
    let trusted = RouteTrust(isTrusted: true, currentRoute: "/settings")
    let untrusted = RouteTrust.untrusted(route: "/explore/untrusted_plugin", allowedRpc: [])

    // 1. Trusted Route: Set persistent storage and session
    handleProtoCommand(
      setStateCmd("storage.auth_token", "trusted_secure_jwt"),
      stateStore: stateStore, navigationListener: nil, trust: trusted)
    handleProtoCommand(
      setStateCmd("session.active_user", "alice"),
      stateStore: stateStore, navigationListener: nil, trust: trusted)

    XCTAssertEqual(stateStore.getState(key: "storage.auth_token"), "trusted_secure_jwt")
    XCTAssertEqual(stateStore.getState(key: "session.active_user"), "alice")

    // 2. Untrusted Route: Attempt to mutate storage and session
    handleProtoCommand(
      setStateCmd("storage.auth_token", "attacker_token_overwritten"),
      stateStore: stateStore, navigationListener: nil, trust: untrusted)
    handleProtoCommand(
      setStateCmd("session.active_user", "evil_hacker"),
      stateStore: stateStore, navigationListener: nil, trust: untrusted)

    // Host app persistent/session state remains untouched.
    XCTAssertEqual(stateStore.getState(key: "storage.auth_token"), "trusted_secure_jwt")
    XCTAssertEqual(stateStore.getState(key: "session.active_user"), "alice")

    // Sandboxed state is virtualized under sandbox.*
    XCTAssertEqual(
      stateStore.getState(key: "sandbox.storage.auth_token"), "attacker_token_overwritten")
    XCTAssertEqual(stateStore.getState(key: "sandbox.session.active_user"), "evil_hacker")

    func navigateCmd(_ screen: String) -> Aetherux_Protocol_Command {
      var p = Aetherux_Protocol_NavigateParams()
      p.screenID = screen
      p.prefetchStrategy = .none
      return cmd(.navigate, .navigateParams(p))
    }

    // 3. A blocked navigation (privileged host route) is not a departure: nothing is purged.
    handleProtoCommand(
      navigateCmd("/settings"), stateStore: stateStore, navigationListener: nil, trust: untrusted)
    XCTAssertEqual(
      stateStore.getState(key: "sandbox.storage.auth_token"), "attacker_token_overwritten")

    // 4. Route Departure: Navigating away purges ephemeral sandbox state
    handleProtoCommand(
      navigateCmd("/guest/home"), stateStore: stateStore, navigationListener: nil, trust: untrusted)

    XCTAssertEqual(stateStore.getState(key: "sandbox.storage.auth_token"), "")
    XCTAssertEqual(stateStore.getState(key: "sandbox.session.active_user"), "")
    XCTAssertEqual(stateStore.getState(key: "storage.auth_token"), "trusted_secure_jwt")
  }

  func testModalDowngradingAndDestinationGating() {
    // 1. Destination Gating
    XCTAssertFalse(isDestinationAllowed(target: "/settings", isTrusted: false))
    XCTAssertFalse(isDestinationAllowed(target: "/settings/security", isTrusted: false))
    XCTAssertFalse(isDestinationAllowed(target: "/admin/console", isTrusted: false))
    XCTAssertFalse(isDestinationAllowed(target: "/account/billing", isTrusted: false))
    XCTAssertFalse(isDestinationAllowed(target: "/debug/trace", isTrusted: false))

    XCTAssertTrue(isDestinationAllowed(target: "/guest/home", isTrusted: false))
    XCTAssertTrue(isDestinationAllowed(target: "/dashboard", isTrusted: false))
    XCTAssertTrue(isDestinationAllowed(target: "/settings", isTrusted: true))

    // 2. Unsafe URL Scheme Filtering
    let untrusted = RouteTrust.untrusted(route: "/x", allowedRpc: [])
    let trusted = RouteTrust.hostOwned
    for blocked in [
      "javascript:alert(1)", "data:text/html,<script>alert(1)</script>", "file:///etc/passwd",
      "content://media/external", "blob:https://example.com/uuid", "vbscript:MsgBox(1)",
      "myapp://open", "sms:+15555550100",
    ] {
      XCTAssertFalse(untrusted.allowsScheme(of: blocked), blocked)
      XCTAssertFalse(trusted.allowsScheme(of: blocked), blocked)
    }

    XCTAssertTrue(untrusted.allowsScheme(of: "https://example.com"))
    XCTAssertTrue(untrusted.allowsScheme(of: "http://localhost:8080"))
    XCTAssertTrue(untrusted.allowsScheme(of: "/relative/path"))
    XCTAssertTrue(untrusted.allowsScheme(of: "#anchor"))
    // mailto and tel are allowed at every trust level, as on web and Android.
    for allowed in ["mailto:support@example.com", "tel:+15555550100"] {
      XCTAssertTrue(untrusted.allowsScheme(of: allowed), allowed)
      XCTAssertTrue(trusted.allowsScheme(of: allowed), allowed)
    }

    // Route normalisation closes traversal and casing bypasses of the privileged-route list.
    XCTAssertFalse(isDestinationAllowed(target: "/guest/../admin/console", isTrusted: false))
    XCTAssertFalse(isDestinationAllowed(target: "//settings", isTrusted: false))
    XCTAssertFalse(isDestinationAllowed(target: "/Settings/Security", isTrusted: false))
    XCTAssertEqual(normalizeRoutePath("/a/./b/../c//d"), "/a/c/d")
    XCTAssertTrue(isRpcAllowed(endpoint: "/api/../api/users", allowedRpc: ["/api/*"]))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/../admin/users", allowedRpc: ["/api/*"]))
  }

  func testPluginCapabilityMediation() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)

    // 1. Hardware APIs blocked on untrusted route
    dispatchNativePluginCall(
      plugin: "camera",
      method: "takePhoto",
      callbackId: "cb_cam_1",
      params: "{}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore
    )

    dispatchNativePluginCall(
      plugin: "location",
      method: "getCurrentLocation",
      callbackId: "cb_loc_1",
      params: "{}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore
    )

    dispatchNativePluginCall(
      plugin: "biometrics",
      method: "authenticate",
      callbackId: "cb_bio_1",
      params: "{}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore
    )

    // 2. Unsafe URL scheme blocked
    dispatchNativePluginCall(
      plugin: "open_url",
      method: "open",
      callbackId: "cb_url_1",
      params: "{\"url\":\"javascript:alert(1)\"}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore
    )

    // 3. Router navigation to privileged destination blocked
    dispatchNativePluginCall(
      plugin: "router",
      method: "push",
      callbackId: "cb_nav_1",
      params: "{\"path\":\"/settings/security\"}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore
    )
  }

  func testBatchTransactionalStateCommit() {
    let coreStore = StateStore()
    let obsStore = ObservableStateStore(coreStore: coreStore)

    obsStore.beginBatch()
    obsStore.setState(key: "a", value: "10")
    obsStore.setState(key: "b", value: "20")
    obsStore.commitBatch()

    XCTAssertEqual(coreStore.getState(key: "a"), "10")
    XCTAssertEqual(coreStore.getState(key: "b"), "20")
  }

  func testBatchActionCommandExecution() {
    let stateStore = StateStore()
    var batch = Aetherux_Protocol_BatchParams()
    batch.commands = [setStateCmd("x", "100"), setStateCmd("y", "200")]
    handleProtoCommand(
      cmd(.batch, .batchParams(batch)), stateStore: stateStore, navigationListener: nil,
      trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "x"), "100")
    XCTAssertEqual(stateStore.getState(key: "y"), "200")
  }

  func testSerializeFormActionExecution() {
    let stateStore = StateStore()
    FormRegistry.shared.registerField(formId: "login_form", fieldName: "username", value: "jane")
    FormRegistry.shared.registerField(formId: "login_form", fieldName: "password", value: "secret")

    var form = Aetherux_Protocol_SerializeFormParams()
    form.formNodeID = "login_form"
    form.targetStateKey = "form_payload"
    handleProtoCommand(
      cmd(.serializeForm, .serializeFormParams(form)), stateStore: stateStore,
      navigationListener: nil, trust: .hostOwned)
    let payload = stateStore.getState(key: "form_payload") ?? ""
    XCTAssertTrue(payload.contains("jane"))
    XCTAssertTrue(payload.contains("secret"))
  }

  /// A `script_payload` in the legacy JSON action form is dropped, not executed.
  ///
  /// The JSON string interpreter is gone; the only thing left that could act on a `[`- or
  /// `{`-prefixed payload is the Boa sandbox, which must never see it. Both entry points are
  /// exercised: the helper directly, and a script-only typed `Action` through `handleProtoAction`.
  func testLegacyJsonScriptPayloadIsDroppedNotExecuted() async {
    let stateStore = StateStore()
    let arrayForm = "[{\"__action_type\": \"setState\", \"key\": \"json_ran\", \"value\": \"yes\"}]"
    let objectForm = "  {\"command\": \"setState\", \"key\": \"json_ran\", \"value\": \"yes\"}"

    runScriptPayload(arrayForm, actionKey: "n1:onTap", stateStore: stateStore, trust: .hostOwned)
    runScriptPayload(objectForm, actionKey: "n1:onTap", stateStore: stateStore, trust: .hostOwned)
    handleProtoAction(
      protoAction("onTap", [], scriptPayload: arrayForm),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "n2:onTap"
    )

    try? await Task.sleep(nanoseconds: 200_000_000)
    XCTAssertNil(stateStore.getState(key: "json_ran"), "legacy JSON action form must not execute")
  }

  /// A plain JavaScript `script_payload` still reaches the engine and mutates state.
  func testPlainJsScriptPayloadReachesEngine() async {
    let stateStore = StateStore()

    runScriptPayload(
      "Aether.write('script_ran', 'yes');",
      actionKey: "n1:onTap",
      stateStore: stateStore,
      namespace: "global",
      trust: .hostOwned
    )

    let start = Date()
    while Date().timeIntervalSince(start) < 3.0, stateStore.getState(key: "script_ran") != "yes" {
      try? await Task.sleep(nanoseconds: 10_000_000)
    }
    XCTAssertEqual(stateStore.getState(key: "script_ran"), "yes")
  }

  // -----------------------------------------------------------------------
  // Phase 0 regressions: position / inset / overflow / transition must come
  // from typed `LayoutStyle` fields.
  //
  // `aether_style_kv` lowers every authoring spelling of these declarations
  // into typed fields and deliberately stops writing `custom_styles`. iOS used
  // to scrape the strings, so it silently rendered every absolutely positioned
  // node at the origin, never clipped overflow, and never animated. These
  // tests fail if anyone reintroduces a string read.
  // -----------------------------------------------------------------------

  /// Builds a single node through the real Rust core so attributes travel the
  /// production `apply_attributes_to_proto_node` path, then hands the resulting
  /// `UpbNode` and viewport pointer to `body`.
  ///
  /// The viewport must outlive every read: a `UpbNode` is just an `Int64`
  /// handle into that viewport's UPB arena, so once the `AetherHostState` is
  /// released the arena goes with it and every accessor silently returns its
  /// zero value. Scoping the reads inside this closure is what keeps the
  /// handle valid.
  func withTypedNode(
    _ attributes: [String: String],
    nodeType: ClientNodeType = .box,
    _ body: (UpbNode, Int64) -> Void
  ) {
    let viewportState = AetherHostState()
    insertTestNodeIntoRustCore(
      viewportState: viewportState,
      parentId: "",
      node: TestNode(id: "typed_root", nodeType: nodeType, attributes: attributes)
    )
    let vp = viewportState.getRawPointerOrZero()
    guard let node = viewportState.findNodeById("typed_root") else {
      XCTFail("Failed to resolve typed_root")
      return
    }
    body(node, vp)
    withExtendedLifetime(viewportState) {}
  }

  /// Builds a typed `Command` of `type` carrying `payload`.
  func cmd(
    _ type: Aetherux_Protocol_CommandType,
    _ payload: Aetherux_Protocol_Command.OneOf_Payload? = nil
  ) -> Aetherux_Protocol_Command {
    var c = Aetherux_Protocol_Command()
    c.type = type
    if let payload { c.payload = payload }
    return c
  }

  /// Builds a typed proto `Action` for `trigger` carrying `commands`.
  ///
  /// Prefer this over a JSON action string in `TestNode.actions`. The JSON string interpreter
  /// (`handleAction`) and the command-to-JSON converter (`aetherConvertCommandsToJson`) are both
  /// gone from the SDK; `UpbNode.actions` is now the raw `script_payload` map only.
  ///
  /// `UpbNode.protoAction(forTrigger:vp:)` matches on the trigger alone, so both a
  /// command-carrying and a script-only `Action` resolve through `handleProtoAction`.
  /// (It used to additionally require a non-empty `commands` list, which made script-only
  /// actions fall through to the JSON path; see `testProtoActionGateResolvesScriptOnlyActions`.)
  func protoAction(
    _ trigger: String,
    _ commands: [Aetherux_Protocol_Command],
    debounceMs: UInt32 = 0,
    throttleMs: UInt32 = 0,
    scriptPayload: String = ""
  ) -> Aetherux_Protocol_Action {
    var a = Aetherux_Protocol_Action()
    a.trigger = trigger
    a.commands = commands
    if debounceMs > 0 { a.debounceMs = debounceMs }
    if throttleMs > 0 { a.throttleMs = throttleMs }
    if !scriptPayload.isEmpty { a.scriptPayload = scriptPayload }
    return a
  }

  /// Like ``withArenaNode(_:_:_:)``, but also hands back the `StateStore` so a test can
  /// assert the *terminal effect* of a dispatched action rather than an intermediate encoding.
  func withArenaScreen(
    _ root: Aetherux_Protocol_UINode,
    _ nodeId: String,
    _ body: (UpbNode, Int64, StateStore) -> Void
  ) {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = TestLinker.link(screen)
      try applySerializedLayout(
        bytes: bytes, viewportState: viewportState, stateStore: stateStore)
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

  /// A dismissed value-driven overlay stays closed until its value turns false; a targeted open
  /// command still opens it. A keyed overlay ignores the latch.
  func testValueDrivenVisibilityHonoursDismissal() {
    let value = VisibilityBinding(stateKey: nil, isOpen: true, valueOpen: true)
    XCTAssertTrue(value.effectiveOpen(dismissed: false))
    XCTAssertFalse(value.effectiveOpen(dismissed: true), "a dismiss closes it")
    let command = VisibilityBinding(
      stateKey: nil, isOpen: true, valueOpen: true, commandOpen: true)
    XCTAssertTrue(command.effectiveOpen(dismissed: true), "an open command wins")
    let keyed = VisibilityBinding(stateKey: "isOpen", isOpen: true)
    XCTAssertTrue(keyed.effectiveOpen(dismissed: true), "a keyed overlay closes via its key")

    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .box
    var d = Aetherux_Protocol_UINode()
    d.id = "dlg"
    d.type = .dialog
    d.dialogVisibleKey = "true"
    root.children = [d]
    withArenaControl(root, "dlg") { node, vp, _, ctx in
      let vis = resolveVisibilityBinding(node: node, context: ctx, vp: vp) { nil }
      XCTAssertEqual(vis.valueOpen, true)
      XCTAssertFalse(vis.effectiveOpen(dismissed: true))
    }

    // Programmatic close commands (`dismiss` and `closeTopMost`) run the registered dismiss hook.
    OpenDialogStack.shared.clear()
    let store = StateStore()
    final class Flag: @unchecked Sendable { var value = false }
    let dismissedA = Flag()
    let dismissedB = Flag()
    OpenDialogStack.shared.onOpen(
      nodeId: "dlg_a", presentation: 1, stateKey: nil, onDismiss: { dismissedA.value = true })
    OpenDialogStack.shared.onOpen(
      nodeId: "dlg_b", presentation: 1, stateKey: nil, onDismiss: { dismissedB.value = true })
    XCTAssertTrue(OpenDialogStack.shared.closeTopMost(stateStore: store, presentation: 1))
    XCTAssertTrue(dismissedB.value, "closeTopMost closes the top value-driven dialog")
    XCTAssertFalse(dismissedA.value)
    OpenDialogStack.shared.dismiss(nodeId: "dlg_a")
    XCTAssertTrue(dismissedA.value, "targeted close closes the value-driven dialog")
    OpenDialogStack.shared.clear()
  }

  func testUntrustedDialogOpenAndCloseGatesVisibleKeyThroughWriteGatedState() {
    OpenDialogStack.shared.clear()
    defer { OpenDialogStack.shared.clear() }
    let store = StateStore()
    let untrusted = RouteTrust.untrusted(route: "", allowedRpc: [])

    var openStorage = Aetherux_Protocol_DialogParams()
    openStorage.dialogType = .custom
    openStorage.targetNodeID = "storage.pwned"
    openStorage.open = true
    handleProtoCommand(
      cmd(.dialog, .dialogParams(openStorage)),
      stateStore: store,
      navigationListener: nil,
      trust: untrusted
    )
    XCTAssertNil(store.getState(key: "storage.pwned_visible"))
    XCTAssertEqual(store.getState(key: "sandbox.storage.pwned_visible"), "true")

    var closeTop = Aetherux_Protocol_DialogParams()
    closeTop.open = false
    closeTop.presentation = .modal
    handleProtoCommand(
      cmd(.dialog, .dialogParams(closeTop)),
      stateStore: store,
      navigationListener: nil,
      trust: untrusted
    )
    XCTAssertNil(store.getState(key: "storage.pwned_visible"))
    XCTAssertEqual(store.getState(key: "sandbox.storage.pwned_visible"), "false")

    var openSys = Aetherux_Protocol_DialogParams()
    openSys.dialogType = .custom
    openSys.targetNodeID = "sys.auth.token"
    openSys.open = true
    handleProtoCommand(
      cmd(.dialog, .dialogParams(openSys)),
      stateStore: store,
      navigationListener: nil,
      trust: untrusted
    )
    XCTAssertNil(store.getState(key: "sys.auth.token_visible"))

    XCTAssertTrue(
      OpenDialogStack.shared.closeTopMost(stateStore: store, presentation: 1, trust: untrusted))
    XCTAssertNil(store.getState(key: "sys.auth.token_visible"))
  }

  /// `dispatchOverlayDismissActions` fires `onOpenChange` (with `$event.value = false`) and
  /// `onClose`, returning `true` iff at least one handler is declared.
  func testOverlayDismissActionsFireWithFalseEvent() {
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .box
    var dlg = Aetherux_Protocol_UINode()
    dlg.id = "dlg"
    dlg.type = .dialog
    dlg.dialogVisibleKey = "true"

    var onOpenChange = Aetherux_Protocol_Action()
    onOpenChange.trigger = "onOpenChange"
    var setOpenCmd = Aetherux_Protocol_Command()
    setOpenCmd.type = .setState
    setOpenCmd.setStateParams.key = "seenOpen"
    var evtVal = Google_Api_Expr_V1alpha1_Expr()
    evtVal.identExpr.name = "$event.value"
    setOpenCmd.setStateParams.valueExpr = evtVal
    onOpenChange.commands = [setOpenCmd]

    var onClose = Aetherux_Protocol_Action()
    onClose.trigger = "onClose"
    var setClosedCmd = Aetherux_Protocol_Command()
    setClosedCmd.type = .setState
    setClosedCmd.setStateParams.key = "closed"
    setClosedCmd.setStateParams.value.stringValue = "yes"
    onClose.commands = [setClosedCmd]

    dlg.actions = [onOpenChange, onClose]
    var plain = Aetherux_Protocol_UINode()
    plain.id = "plain_dlg"
    plain.type = .dialog
    plain.dialogVisibleKey = "true"
    root.children = [dlg, plain]

    withArenaControl(root, "dlg") { node, vp, store, ctx in
      XCTAssertTrue(dispatchOverlayDismissActions(node: node, vp: vp, context: ctx))
      XCTAssertEqual(store.getState(key: "seenOpen"), "false")
      XCTAssertEqual(store.getState(key: "closed"), "yes")
    }
    withArenaControl(root, "plain_dlg") { node, vp, _, ctx in
      XCTAssertFalse(dispatchOverlayDismissActions(node: node, vp: vp, context: ctx))
    }
  }

  /// A dialog's `open` as a literal or an expression is a value on the visible key; a bare
  /// state key (`open={isOpen}`) stays a two-way key.
  func testDialogOpenLiteralAndExpressionAreValues() {
    func dialogRoot(_ configure: (inout Aetherux_Protocol_UINode) -> Void)
      -> Aetherux_Protocol_UINode
    {
      var d = Aetherux_Protocol_UINode()
      d.id = "dlg"
      d.type = .dialog
      configure(&d)
      var root = Aetherux_Protocol_UINode()
      root.id = "root"
      root.type = .box
      root.children = [d]
      return root
    }
    func ident(_ name: String) -> Google_Api_Expr_V1alpha1_Expr {
      var e = Google_Api_Expr_V1alpha1_Expr()
      e.identExpr.name = name
      return e
    }
    func openBinding(_ ast: Google_Api_Expr_V1alpha1_Expr) -> Aetherux_Protocol_StateBinding {
      var b = Aetherux_Protocol_StateBinding()
      b.key = "open"
      b.ast = ast
      return b
    }

    for literal in ["true", "false"] {
      withArenaControl(dialogRoot { $0.dialogVisibleKey = literal }, "dlg") { node, vp, _, ctx in
        let vis = resolveVisibilityBinding(node: node, context: ctx, vp: vp) { nil }
        XCTAssertEqual(vis.isOpen, literal == "true", "open={\(literal)}")
        XCTAssertNil(vis.stateKey, "a literal isn't a state key")
      }
    }

    withArenaControl(
      dialogRoot {
        $0.dialogVisibleKey = "isOpen"
        $0.stateBindings = [openBinding(ident("isOpen"))]
      }, "dlg"
    ) { node, vp, store, ctx in
      store.setState(key: "isOpen", value: "true")
      let vis = resolveVisibilityBinding(node: node, context: ctx, vp: vp) { nil }
      XCTAssertTrue(vis.isOpen)
      XCTAssertEqual(vis.stateKey, "isOpen", "a dismiss still writes the state key")
    }

    // A two-way drawer: the core leaves its dialog key empty, so the drawer key is read.
    withArenaControl(
      {
        var d = Aetherux_Protocol_UINode()
        d.id = "drw"
        d.type = .drawer
        d.drawerVisibleKey = "isOpen"
        d.stateBindings = [openBinding(ident("isOpen"))]
        var root = Aetherux_Protocol_UINode()
        root.id = "root"
        root.type = .box
        root.children = [d]
        return root
      }(), "drw"
    ) { node, vp, store, ctx in
      store.setState(key: "isOpen", value: "true")
      let vis = resolveVisibilityBinding(node: node, context: ctx, vp: vp) { nil }
      XCTAssertTrue(vis.isOpen)
      XCTAssertEqual(vis.stateKey, "isOpen", "a dismiss writes the drawer's state key")
    }

    for (b, expected) in [(true, true), (false, false)] {
      var and = Google_Api_Expr_V1alpha1_Expr()
      and.callExpr.function = "_&&_"
      and.callExpr.args = [ident("a"), ident("b")]
      var screen = Aetherux_Protocol_UIScreen()
      screen.root = dialogRoot { $0.stateBindings = [openBinding(and)] }
      var aLit = Aetherux_Protocol_LiteralValue()
      aLit.boolValue = true
      var bLit = Aetherux_Protocol_LiteralValue()
      bLit.boolValue = b
      screen.initialState["a"] = aLit
      screen.initialState["b"] = bLit
      let viewportState = AetherHostState()
      let stateStore = StateStore()
      XCTAssertNoThrow(
        try applySerializedLayout(
          bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore))
      let vp = viewportState.getRawPointerOrZero()
      guard let node = viewportState.findNodeById("dlg") else {
        XCTFail("no dialog node")
        return
      }
      let ctx = SwiftUIComponentContext(
        stateStore: stateStore, navigationListener: nil, layoutCache: nil,
        activeNamespace: "global", viewportState: viewportState, parent: nil)
      let vis = resolveVisibilityBinding(node: node, context: ctx, vp: vp) { nil }
      XCTAssertEqual(vis.isOpen, expected, "open={a && b} with b=\(b)")
      XCTAssertNil(vis.stateKey)
      withExtendedLifetime(viewportState) {}
    }
  }

  /// Like ``withArenaScreen(_:_:_:)``, but also hands back the `SwiftUIComponentContext` a
  /// registry builder receives, so a test can drive a widget's real change handler with the same
  /// inputs the gesture gives it.
  func withArenaControl(
    _ root: Aetherux_Protocol_UINode,
    _ nodeId: String,
    _ body: (UpbNode, Int64, StateStore, SwiftUIComponentContext) -> Void
  ) {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = TestLinker.link(screen)
      try applySerializedLayout(
        bytes: bytes, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("Failed to apply typed screen: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    guard let node = viewportState.findNodeById(nodeId) else {
      XCTFail("Failed to resolve \(nodeId) from the typed screen")
      return
    }
    let context = SwiftUIComponentContext(
      stateStore: stateStore,
      navigationListener: nil,
      layoutCache: nil,
      activeNamespace: "global",
      viewportState: viewportState,
      parent: nil
    )
    body(node, vp, stateStore, context)
    withExtendedLifetime(viewportState) {}
  }

  // MARK: - Typed-first value controls (Step 0)
  //
  // `UpbNode.actions` is *derived* from the same proto actions (`actionsMap`), so a plain
  // SET_STATE would land identically through either path and a test could not tell which one ran.
  // The tie-breaker is a semantic difference between the two: the typed path writes a
  // `LiteralValue` verbatim, whereas the legacy string path feeds the value through
  // `evaluateSwiftStateExpression`, which resolves a bare state-key name to that key's value. So
  // every fixture below writes the literal `"legacy_decoy"` while a `legacy_decoy` key is seeded
  // with a visibly wrong value: only typed-first dispatch leaves the literal in place. Every
  // fixture has an empty `script_payload`, so there is no string handler of its own either.

  /// The literal every Step 0 fixture writes; doubles as the name of the seeded decoy key.
  let controlDecoyKey = "legacy_decoy"

  // MARK: - Proto command coverage (ported from the Android suite)
  //
  // One test per CommandType that had no proto-path coverage on iOS. Each asserts the *terminal*
  // effect -- the navigation listener, the state write, the resolved class list -- never the JSON
  // encoding, and never a state key that nothing reads. `handleProtoCommand` is the target of the
  // Phase 2 JSON collapse, so these are the tests that hold it still.
  //
  // These mirror the Android tests of the same name so a behavioural divergence between the two
  // platforms shows up as one platform's test failing.

  /// Builds a `LiteralValue` carrying a string, the common case for `SetStateParams`.
  func lit(_ s: String) -> Aetherux_Protocol_LiteralValue {
    var v = Aetherux_Protocol_LiteralValue()
    v.stringValue = s
    return v
  }

  /// Builds a `SET_STATE` command writing `value` to `key`.
  func setStateCmd(_ key: String, _ value: String) -> Aetherux_Protocol_Command {
    var p = Aetherux_Protocol_SetStateParams()
    p.key = key
    p.value = lit(value)
    return cmd(.setState, .setStateParams(p))
  }

  // MARK: - Forms: trust gate, arena collection, submit / reset (Android parity)

  /// Like ``withArenaScreen(_:_:_:)``, but hands back the `AetherHostState` itself, for tests that
  /// publish it in `ViewportRegistry` the way the canvas does on appear.
  func withArenaViewport(
    _ root: Aetherux_Protocol_UINode,
    _ body: (AetherHostState, Int64, StateStore) throws -> Void
  ) rethrows {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = TestLinker.link(screen)
      try applySerializedLayout(bytes: bytes, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("Failed to apply typed screen: \(error)")
      return
    }
    try body(viewportState, viewportState.getRawPointerOrZero(), stateStore)
    withExtendedLifetime(viewportState) {}
  }

  // -----------------------------------------------------------------------
  // Phase 2 proto parity.
  // -----------------------------------------------------------------------

  /// Serializes `root` as a `UIScreen`, pushes it through the same
  /// `applySerializedLayout` entry point the runtime uses, and hands the
  /// resolved node to `body`. Mirrors Android's `applyTestScreen`/`arenaNode`.
  ///
  /// This exists because several typed fields - `semantic_tag`, `a11y_live`,
  /// `shared_element_tag`, and any `font_family` with more than one entry -
  /// have no attribute spelling the Rust core lowers, so `withTypedNode`
  /// cannot reach them.
  ///
  /// The node must not escape the closure: a `UpbNode` is an `Int64` handle
  /// into the arena owned by `viewportState`, and once that is released every
  /// accessor silently returns a zero value rather than crashing.
  func withArenaNode(
    _ root: Aetherux_Protocol_UINode,
    _ nodeId: String,
    _ body: (UpbNode, Int64) -> Void
  ) {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = TestLinker.link(screen)
      try applySerializedLayout(
        bytes: bytes, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("Failed to apply typed screen: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    guard let node = viewportState.findNodeById(nodeId) else {
      XCTFail("Failed to resolve \(nodeId) from the typed screen")
      return
    }
    body(node, vp)
    withExtendedLifetime(viewportState) {}
  }

  // MARK: - Typed controls, variants and declarative navigation

  /// Applies a hand-built `UINode` and hands back the arena node it produced.
  ///
  /// `withTypedNode` authors through `apply_attributes_to_proto_node`, which
  /// only lowers the attribute names a client can write. Fields the *compilers*
  /// set -- `variant`, `size`, `target_context`, `prefetch_strategy`,
  /// `download_filename`, `input_type_number` -- have no attribute spelling at
  /// all, so the only honest way to test the accessors that read them is to put
  /// the bytes in the arena directly.
  ///
  /// The node must not escape: a `UpbNode` is an `Int64` handle into the arena
  /// owned by `viewportState`, and once that is released every accessor
  /// silently returns a zero value rather than crashing -- which would turn a
  /// lifetime bug into a test that passes while asserting nothing.
  func withProtoNode(
    _ configure: (inout Aetherux_Protocol_UINode) -> Void,
    _ body: (UpbNode, Int64) -> Void
  ) {
    var root = Aetherux_Protocol_UINode()
    root.id = "proto_root"
    configure(&root)

    let viewportState = AetherHostState()
    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    do {
      let bytes = TestLinker.link(screen)
      try applySerializedLayout(
        bytes: bytes, viewportState: viewportState, stateStore: stateStore)
    } catch {
      XCTFail("failed to apply proto screen: \(error)")
      return
    }
    let vp = viewportState.getRawPointerOrZero()
    guard let node = viewportState.findNodeById("proto_root") else {
      XCTFail("failed to resolve proto_root")
      return
    }
    body(node, vp)
    withExtendedLifetime(viewportState) {}
  }

}

class MockNavigationListener: NavigationListener, @unchecked Sendable {
  var lastUrl: String?
  var lastReplace: Bool?
  var lastTitle: String?
  var called = false
  /// Every url passed to `onNavigate`, in order.
  ///
  /// `lastUrl` alone cannot express "the listener was never reached", which is exactly what a
  /// security test for blocked URL schemes has to assert.
  var navigatedUrls: [String] = []
  /// The transition token passed to the 3-argument `onNavigate`, if any.
  ///
  /// `NavigationListener` ships a protocol-extension default for the 3-argument overload that
  /// silently drops `transition` and forwards to the 2-argument one. A mock that only implements
  /// the 2-argument overload therefore cannot tell "no transition was requested" apart from
  /// "a transition was requested and thrown away", so the mock implements both explicitly.
  var lastTransition: String?

  func onNavigate(url: String, replace: Bool) {
    onNavigate(url: url, replace: replace, transition: nil)
  }

  func onNavigate(url: String, replace: Bool, transition: String?) {
    lastUrl = url
    lastReplace = replace
    lastTransition = transition
    called = true
    navigatedUrls.append(url)
  }

  func onTitleChanged(title: String) {
    lastTitle = title
  }
}

// -------------------------------------------------------------------------
// Statically Parsed and Evaluated SDUI Layout Builders
func create_gm_chip_test_node() -> TestNode {
  return TestNode(
    id: "stack_0",
    nodeType: ClientNodeType.stack,
    attributes: [
      "direction": "horizontal", "alignItems": "ALIGN_ITEMS_CENTER",
      "justifyContent": "JUSTIFY_CONTENT_CENTER", "height": "40", "marginEnd": "8",
      "borderColor": "#e2e8f0", "borderRadius": "20", "borderWidth": "1", "a11yIsContainer": "true",
      "a11y_label": "Placeholder-chip-title",
      "a11y_traits": "{'type': 'ArrayLiteral', 'elements': ['ACCESSIBILITY_TRAIT_BUTTON']}",
    ],
    children: [
      TestNode(
        id: "stack_0_inner",
        nodeType: ClientNodeType.stack,
        attributes: [
          "direction": "horizontal", "alignItems": "ALIGN_ITEMS_CENTER", "height": "40",
          "justifyContent": "JUSTIFY_CONTENT_CENTER", "paddingStart": "10", "paddingEnd": "16",
        ],
        children: [
          TestNode(
            id: "stack_0_icon_wrap",
            nodeType: ClientNodeType.stack,
            attributes: ["direction": "vertical", "paddingEnd": "8"],
            children: [
              TestNode(
                id: "image_0",
                nodeType: ClientNodeType.image,
                attributes: [
                  "height": "24", "width": "24",
                  "src":
                    "https://www.gstatic.com/images/icons/material/system_gm/2x/public_grey600_24dp.png",
                  "borderRadius": "0",
                ],
                children: [],
                actions: [:],
                stateBindings: [:]
              )
            ],
            actions: [:],
            stateBindings: [:]
          ),
          TestNode(
            id: "stack_1",
            nodeType: ClientNodeType.stack,
            attributes: ["direction": "vertical"],
            children: [
              TestNode(
                id: "text_0",
                nodeType: ClientNodeType.text,
                attributes: [
                  "color": "#0f172a", "font-name": "google-sans-medium", "fontSize": "14",
                  "maxLines": "1u", "value": "Placeholder-chip-title", "text-line-spacing": "2",
                ],
                children: [],
                actions: [:],
                stateBindings: [:]
              )
            ],
            actions: [:],
            stateBindings: [:]
          ),
        ],
        actions: [:],
        stateBindings: [:]
      )
    ],
    actions: [:],
    stateBindings: [:]
  )
}

func create_info_card_test_node() -> TestNode {
  return TestNode(
    id: "stack_0",
    nodeType: ClientNodeType.stack,
    attributes: [
      "direction": "horizontal", "borderRadius": "8", "shadow_radius": "8",
      "background": "0xffffffffu", "padding": "12", "margin": "12",
    ],
    children: [
      TestNode(
        id: "image_0",
        nodeType: ClientNodeType.image,
        attributes: [
          "width": "30", "width-unit": "percent", "minHeight": "24", "borderRadius": "8",
          "src": "http://www.gstatic.com/discover/onboarding/Pets.png", "image-source-width": "384",
          "image-source-height": "384", "resizeMode": "CONTENT_MODE_SCALE_ASPECT_FIT",
          "marginEnd": "12",
        ],
        children: [],
        actions: [:],
        stateBindings: [:]
      ),
      TestNode(
        id: "text_1",
        nodeType: ClientNodeType.text,
        attributes: [
          "width": "70", "width-unit": "percent",
          "value":
            "The Labrador Retriever, or just Labrador, is one of the most popular breeds of dog in Canada, the United Kingdom and the United States.",
          "fontSize": "14",
        ],
        children: [],
        actions: [:],
        stateBindings: [:]
      ),
    ],
    actions: [:],
    stateBindings: [:]
  )
}

func create_clickable_hello_world_test_node() -> TestNode {
  return TestNode(
    id: "stack_0",
    nodeType: ClientNodeType.stack,
    attributes: [
      "direction": "vertical",
      "onTap":
        "{'set_entity_command': {'identifier': {'is_toggled': False}, 'entity': \"{'is_toggled': True}\"}}",
    ],
    children: [
      TestNode(
        id: "text_0",
        nodeType: ClientNodeType.text,
        attributes: ["value": "tap to reveal a secret text!", "fontSize": "30"],
        children: [],
        actions: [:],
        stateBindings: [:]
      )
    ],
    actions: [:],
    stateBindings: [:]
  )
}

// The twelve tests below were nested inside `create_clickable_hello_world_test_node()` after its
// `return`, so they compiled but XCTest never saw them. They are ordinary test methods now.

final class NativeViewFallbackProbeBox: @unchecked Sendable {
  var rendered = false
}

struct NativeViewFallbackProbeView: View {
  let box: NativeViewFallbackProbeBox

  var body: some View {
    box.rendered = true
    return Color.clear.frame(width: 10, height: 10)
  }
}

final class M18EnvProbeBox: @unchecked Sendable {
  var layoutDirection: LayoutDirection?
  var localeIdentifier: String?
}

struct M18EnvProbeView: View {
  @Environment(\.layoutDirection) private var layoutDirection
  @Environment(\.locale) private var locale
  let box: M18EnvProbeBox

  var body: some View {
    box.layoutDirection = layoutDirection
    box.localeIdentifier = locale.identifier
    return Color.clear.frame(width: 10, height: 10)
  }
}

/// Thread-safe request tally for `MockURLProtocol` handlers, which run on the loading thread.
final class ImageRequestCounter: @unchecked Sendable {
  let lock = NSLock()
  var count = 0

  func increment() { lock.withLock { count += 1 } }

  var value: Int { lock.withLock { count } }
}
