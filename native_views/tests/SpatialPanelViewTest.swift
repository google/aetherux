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
import SwiftProtobuf
import SwiftUI
import XCTest
import aether_client_core_shared
import aether_devtools
import aether_ux_native_views_spatial_panel_ios

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#endif

@MainActor
private final class SpatialChildProbeBox {
  var appearCount = 0
  var disappearCount = 0
  var renderCount = 0
  var isVisible = false
}

private struct SpatialChildProbeView: View {
  let box: SpatialChildProbeBox

  var body: some View {
    let _ = { box.renderCount += 1 }()
    Text("Probe")
      .onAppear {
        box.appearCount += 1
        box.isVisible = true
      }
      .onDisappear {
        box.disappearCount += 1
        box.isVisible = false
      }
  }
}

private struct SpatialAttachmentWindowView: View {
  @ObservedObject var store: SpatialPanelAttachmentStore

  var body: some View {
    ZStack {
      ForEach(store.panels) { panel in
        panel.content()
      }
    }
  }
}

@MainActor
final class SpatialPanelViewTest: XCTestCase {

  private func linkScreen(_ screen: Aetherux_Protocol_UIScreen) throws -> Data {
    let raw = try screen.serializedData()
    guard let linked = aetherDevLink(screen: raw) else {
      throw NSError(domain: "SpatialPanelViewTest", code: 1)
    }
    guard StyleTables.load(aetherDevStyleTableBytes()) else {
      throw NSError(domain: "SpatialPanelViewTest", code: 2)
    }
    return linked
  }

  private func linkNode(_ node: Aetherux_Protocol_UINode) throws -> Aetherux_Protocol_UINode {
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = node
    return try Aetherux_Protocol_UIScreen(serializedBytes: linkScreen(screen)).root
  }

  private func makeNode(
    id: String,
    type: Aetherux_Protocol_NodeType,
    customType: String = "",
    props: [String: String] = [:],
    children: [Aetherux_Protocol_UINode] = []
  ) -> Aetherux_Protocol_UINode {
    var node = Aetherux_Protocol_UINode()
    node.id = id
    node.type = type
    if !customType.isEmpty {
      node.customType = customType
    }
    for (k, v) in props {
      var val = Aetherux_Protocol_LiteralValue()
      val.stringValue = v
      node.componentProps[k] = val
    }
    node.children = children
    return node
  }

  func testSpecParsingAndBillboardDpiParity() {
    XCTAssertEqual(SpatialPanelBillboard.parse("spherical"), .full)
    XCTAssertEqual(SpatialPanelBillboard.parse("cylindrical"), .y)
    XCTAssertEqual(SpatialPanelBillboard.parse("capsule"), .capsule)
    XCTAssertEqual(SpatialPanelFallbackMode.parse("projected"), .projected)
    XCTAssertEqual(SpatialPanelFallbackMode.parse("unknown"), .bottomSheet)

    let spec = SpatialPanelSpec(
      id: "  hud  ",
      anchor: .head(distance: 1.5),
      widthMeters: 10.0,
      maxHeightMeters: 0.01,
      billboard: .full,
      movable: true,
      dpi: 9999
    )
    XCTAssertEqual(spec.id, "hud")
    XCTAssertEqual(spec.widthMeters, 4.0, accuracy: 1e-5)
    XCTAssertEqual(spec.maxHeightMeters, 0.05, accuracy: 1e-5)
    XCTAssertEqual(spec.dpi, 4096)
  }

  func testSpatialPanel3DAttachmentRefreshesWhenChildrenAddedOrRemovedWithConstantProps() throws {
    registerSpatialPanel()

    let suffix = UUID().uuidString.prefix(8).lowercased()
    let probeAType = "sp_probe_a_\(suffix)"
    let probeBType = "sp_probe_b_\(suffix)"
    let probeA = SpatialChildProbeBox()
    let probeB = SpatialChildProbeBox()
    LegacyComponentRegistry.register(type: probeAType) { _, _, _ in
      AnyView(SpatialChildProbeView(box: probeA))
    }
    LegacyComponentRegistry.register(type: probeBType) { _, _, _ in
      AnyView(SpatialChildProbeView(box: probeB))
    }

    let childA = makeNode(id: "child_a", type: .custom, customType: probeAType)
    let panelProps = [
      "target": "scene",
      "anchor": "world",
      "open": "true",
    ]
    let panelNode = makeNode(
      id: "hud",
      type: .nativeView,
      customType: "SpatialPanel",
      props: panelProps,
      children: [childA]
    )
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = makeNode(id: "sp_root", type: .box, children: [panelNode])

    let viewport = AetherHostState()
    let stateStore = StateStore()
    RouteTrustRegistry.shared.register(.hostOwned, for: stateStore)
    defer { RouteTrustRegistry.shared.unregister(stateStore) }

    let attachmentStore = SpatialPanelAttachmentStore(isSpatialSessionActive: true)
    SpatialPanelHostRegistry.shared.register(
      store: stateStore, targetId: "scene", host: attachmentStore)
    defer {
      SpatialPanelHostRegistry.shared.unregister(
        store: stateStore, targetId: "scene", host: attachmentStore)
    }

    try applySerializedLayout(
      bytes: linkScreen(screen), viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let tracker = NodeInvalidationTracker()
    let size = CGRect(x: 0, y: 0, width: 320, height: 320)

    #if canImport(UIKit)
      let mainWindow = UIWindow(frame: size)
      let mainController = UIHostingController(
        rootView: RenderSwiftUINode(
          node: upbRoot(vp: vp), viewportState: viewport, stateStore: stateStore
        )
        .environment(\.nodeInvalidation, tracker)
        .environment(\.routeTrust, .hostOwned)
        .frame(width: size.width, height: size.height))
      mainController.view.frame = mainWindow.bounds
      mainWindow.rootViewController = mainController
      mainWindow.makeKeyAndVisible()

      let attachmentWindow = UIWindow(frame: size)
      let attachmentController = UIHostingController(
        rootView: SpatialAttachmentWindowView(store: attachmentStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: size.width, height: size.height))
      attachmentController.view.frame = attachmentWindow.bounds
      attachmentWindow.rootViewController = attachmentController
      attachmentWindow.makeKeyAndVisible()

      func settle() {
        mainController.view.setNeedsLayout()
        mainController.view.layoutIfNeeded()
        attachmentController.view.setNeedsLayout()
        attachmentController.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.15))
        mainController.view.setNeedsLayout()
        mainController.view.layoutIfNeeded()
        attachmentController.view.setNeedsLayout()
        attachmentController.view.layoutIfNeeded()
      }

      defer {
        attachmentWindow.isHidden = true
        attachmentWindow.rootViewController = nil
        mainWindow.isHidden = true
        mainWindow.rootViewController = nil
      }

      settle()
      XCTAssertEqual(attachmentStore.panels.map(\.id), ["hud"])
      XCTAssertEqual(probeA.appearCount, 1)
      XCTAssertTrue(probeA.isVisible)
      XCTAssertEqual(probeB.appearCount, 0)
      XCTAssertFalse(probeB.isVisible)

      // Insert a dynamic child into `<SpatialPanel>` while its own props stay unchanged.
      let childB = try linkNode(makeNode(id: "child_b", type: .custom, customType: probeBType))
      var insertOp = Aetherux_Protocol_InsertNode()
      insertOp.parentID = "hud"
      insertOp.index = -1
      insertOp.node = childB
      var insertPatch = Aetherux_Protocol_TreePatch()
      insertPatch.insert = insertOp
      var insertPatches = Aetherux_Protocol_TreePatches()
      insertPatches.patches = [insertPatch]

      let addHandles = viewport.applyTreePatchesFast(try insertPatches.serializedData())
      XCTAssertFalse(addHandles.isEmpty)
      let currentVp = viewport.getRawPointerOrZero()
      XCTAssertEqual(
        upbFindById(vp: currentVp, id: "hud").customComponentProps(vp: currentVp),
        panelProps,
        "SpatialPanel props must remain constant while children change"
      )
      let addTargets = tracker.invalidationTargets(
        forHandles: addHandles,
        phases: takeDirtyPhases(vp: currentVp, handles: addHandles),
        viewportState: viewport)
      tracker.requestRedraws(addTargets)
      _ = tracker.invalidate(stateKeys: [], nodeIds: addTargets.nodeIds)
      settle()

      XCTAssertEqual(probeB.appearCount, 1, "Added child must mount in 3D SpatialPanel attachment")
      XCTAssertTrue(probeB.isVisible)

      // Remove the child while `<SpatialPanel>`'s own props still stay constant.
      var removeOp = Aetherux_Protocol_RemoveNode()
      removeOp.nodeID = "child_b"
      var removePatch = Aetherux_Protocol_TreePatch()
      removePatch.remove = removeOp
      var removePatches = Aetherux_Protocol_TreePatches()
      removePatches.patches = [removePatch]

      let removeHandles = viewport.applyTreePatchesFast(try removePatches.serializedData())
      XCTAssertFalse(removeHandles.isEmpty)
      let removeTargets = tracker.invalidationTargets(
        forHandles: removeHandles,
        phases: takeDirtyPhases(vp: viewport.getRawPointerOrZero(), handles: removeHandles),
        viewportState: viewport)
      tracker.requestRedraws(removeTargets)
      _ = tracker.invalidate(stateKeys: [], nodeIds: removeTargets.nodeIds)
      settle()

      XCTAssertEqual(
        probeB.disappearCount, 1, "Removed child must unmount from 3D SpatialPanel attachment")
      XCTAssertFalse(probeB.isVisible)
      XCTAssertTrue(probeA.isVisible)
    #endif

    withExtendedLifetime(viewport) {}
  }

  func testSpatialPanel3DAttachmentRefreshesLeanTextOnSubtreeRedraw() throws {
    registerSpatialPanel()

    var renderedTexts: [String] = []
    RenderProbe.onRender = { node, vp in
      if let text = node.textValueStr(vp: vp), !text.isEmpty {
        renderedTexts.append(text)
      }
    }
    defer { RenderProbe.onRender = nil }

    var leanText = makeNode(id: "n_000001", type: .text)
    leanText.textValue = "Initial"
    let panelNode = makeNode(
      id: "hud",
      type: .nativeView,
      customType: "SpatialPanel",
      props: ["target": "scene", "anchor": "world", "open": "true"],
      children: [leanText]
    )
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = makeNode(id: "sp_root", type: .box, children: [panelNode])

    let viewport = AetherHostState()
    let stateStore = StateStore()
    RouteTrustRegistry.shared.register(.hostOwned, for: stateStore)
    defer { RouteTrustRegistry.shared.unregister(stateStore) }

    let attachmentStore = SpatialPanelAttachmentStore(isSpatialSessionActive: true)
    SpatialPanelHostRegistry.shared.register(
      store: stateStore, targetId: "scene", host: attachmentStore)
    defer {
      SpatialPanelHostRegistry.shared.unregister(
        store: stateStore, targetId: "scene", host: attachmentStore)
    }

    try applySerializedLayout(
      bytes: linkScreen(screen), viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let tracker = NodeInvalidationTracker()
    let size = CGRect(x: 0, y: 0, width: 320, height: 320)

    #if canImport(UIKit)
      let mainWindow = UIWindow(frame: size)
      let mainController = UIHostingController(
        rootView: RenderSwiftUINode(
          node: upbRoot(vp: vp), viewportState: viewport, stateStore: stateStore
        )
        .environment(\.nodeInvalidation, tracker)
        .environment(\.routeTrust, .hostOwned)
        .frame(width: size.width, height: size.height))
      mainController.view.frame = mainWindow.bounds
      mainWindow.rootViewController = mainController
      mainWindow.makeKeyAndVisible()

      let attachmentWindow = UIWindow(frame: size)
      let attachmentController = UIHostingController(
        rootView: SpatialAttachmentWindowView(store: attachmentStore)
          .environment(\.nodeInvalidation, tracker)
          .environment(\.routeTrust, .hostOwned)
          .frame(width: size.width, height: size.height))
      attachmentController.view.frame = attachmentWindow.bounds
      attachmentWindow.rootViewController = attachmentController
      attachmentWindow.makeKeyAndVisible()

      func settle() {
        mainController.view.setNeedsLayout()
        mainController.view.layoutIfNeeded()
        attachmentController.view.setNeedsLayout()
        attachmentController.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.15))
        mainController.view.setNeedsLayout()
        mainController.view.layoutIfNeeded()
        attachmentController.view.setNeedsLayout()
        attachmentController.view.layoutIfNeeded()
      }

      defer {
        attachmentWindow.isHidden = true
        attachmentWindow.rootViewController = nil
        mainWindow.isHidden = true
        mainWindow.rootViewController = nil
      }

      settle()
      XCTAssertTrue(renderedTexts.contains("Initial"))
      renderedTexts.removeAll()

      var updatedText = makeNode(id: "n_000001", type: .text)
      updatedText.textValue = "Updated"
      var updateOp = Aetherux_Protocol_UpdateNode()
      updateOp.nodeID = "n_000001"
      updateOp.node = try linkNode(updatedText)
      var updatePatch = Aetherux_Protocol_TreePatch()
      updatePatch.update = updateOp
      var updatePatches = Aetherux_Protocol_TreePatches()
      updatePatches.patches = [updatePatch]

      let handles = viewport.applyTreePatchesFast(try updatePatches.serializedData())
      let targets = tracker.invalidationTargets(
        forHandles: handles,
        phases: takeDirtyPhases(vp: viewport.getRawPointerOrZero(), handles: handles),
        viewportState: viewport)
      tracker.requestRedraws(targets)
      _ = tracker.invalidate(stateKeys: [], nodeIds: targets.nodeIds)
      settle()

      XCTAssertTrue(
        renderedTexts.contains("Updated"),
        "Updated lean child text must render in 3D attachment, got: \(renderedTexts)")
    #endif

    withExtendedLifetime(viewport) {}
  }

  @MainActor
  private final class FakePeerHostOwner: NSObject {
    @objc func aetherProjectSpatialNode(_ args: NSDictionary) -> NSArray? {
      guard
        let name = args["node"] as? String,
        name == "Lamp",
        let ox = (args["ox"] as? NSNumber)?.doubleValue,
        let oy = (args["oy"] as? NSNumber)?.doubleValue
      else { return nil }
      return [
        NSNumber(value: 100.0 + ox),
        NSNumber(value: 200.0 + oy),
        NSNumber(value: 2.5),
        NSNumber(value: true),
      ]
    }
  }

  @MainActor
  func testNotificationPeerBridgeRegistersProjectsDiscoversAndUnregisters() {
    let store = StateStore()
    let registry = SpatialPanelHostRegistry()
    let owner = FakePeerHostOwner()
    let token = UUID().uuidString

    // Peer mounted before registry initializes responds to `discover` synchronously without
    // bumping `@Published var version` inside `resolve()`.
    let discoverObs = NotificationCenter.default.addObserver(
      forName: Notification.Name("com.google.aetherux.spatialPanelHost.discover"),
      object: nil,
      queue: nil
    ) { note in
      NotificationCenter.default.post(
        name: Notification.Name("com.google.aetherux.spatialPanelHost.register"),
        object: note.object,
        userInfo: [
          "store": store,
          "targetId": "scene",
          "token": token,
          "owner": owner,
        ])
    }
    defer { NotificationCenter.default.removeObserver(discoverObs) }

    let versionBefore = registry.version
    let resolved = registry.resolve(store: store, targetId: "scene")
    XCTAssertEqual(registry.version, versionBefore)
    XCTAssertNotNil(resolved)
    XCTAssertFalse(resolved?.isSpatialSessionActive ?? true)
    let pt = resolved?.projectNodeToScreen(nodeName: "Lamp", offsetX: 10, offsetY: 5, offsetZ: 0)
    XCTAssertEqual(pt, SpatialProjectedPoint(x: 110, y: 205, z: 2.5, visible: true))

    // Unregistering the bridged token removes it cleanly.
    NotificationCenter.default.post(
      name: Notification.Name("com.google.aetherux.spatialPanelHost.unregister"),
      object: nil,
      userInfo: [
        "store": store,
        "targetId": "scene",
        "token": token,
      ])
    XCTAssertNil(registry.resolve(store: store, targetId: "scene"))

    // Explicit host registration takes precedence and is not overwritten by a subsequent peer register.
    let explicit = SpatialPanelAttachmentStore(isSpatialSessionActive: true)
    registry.register(store: store, targetId: "scene", host: explicit)
    NotificationCenter.default.post(
      name: Notification.Name("com.google.aetherux.spatialPanelHost.register"),
      object: registry,
      userInfo: [
        "store": store,
        "targetId": "scene",
        "token": token,
        "owner": owner,
      ])
    XCTAssertTrue(registry.resolve(store: store, targetId: "scene") === explicit)

    // Unregistering a skipped token does not clobber the explicit host.
    NotificationCenter.default.post(
      name: Notification.Name("com.google.aetherux.spatialPanelHost.unregister"),
      object: nil,
      userInfo: [
        "store": store,
        "targetId": "scene",
        "token": token,
      ])
    XCTAssertTrue(registry.resolve(store: store, targetId: "scene") === explicit)
    registry.unregister(store: store, targetId: "scene", host: explicit)
    XCTAssertNil(registry.resolve(store: store, targetId: "scene"))
    withExtendedLifetime(owner) {}
  }
}
