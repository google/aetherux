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
import CoreGraphics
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
final class FlatSceneAndReplayerTest: XCTestCase {

  override func setUp() {
    super.setUp()
    PerfFlags.fastText = true
    PerfFlags.fastTextFontFallback = true
    PerfFlags.precomputedTreeAndAbi = true
    FastTextFontRegistry.ensureInitialized()
  }

  private enum OpArg {
    case f(Float)
    case i(Int32)

    var word: Int32 {
      switch self {
      case .f(let v): return Int32(bitPattern: v.bitPattern)
      case .i(let v): return v
      }
    }
  }

  private final class FlatOpList {
    private var words: [Int32] = []

    func op(_ code: Int32, _ args: OpArg...) {
      words.append(((Int32(args.count + 1)) << 16) | code)
      for a in args {
        words.append(a.word)
      }
    }

    func scene(w: Int32, h: Int32, strings: [String?] = []) -> FlatScene {
      FlatScene(
        widthPx: w,
        heightPx: h,
        paintOps: words,
        glyphRuns: [],
        glyphIds: [],
        glyphPositions: [],
        strings: strings,
        hitRegions: [],
        a11yNodes: [],
        hybridMounts: []
      )
    }
  }

  private let flatRed = Int32(bitPattern: 0xFFFF_0000)
  private let flatBlue = Int32(bitPattern: 0xFF00_00FF)
  private let flatGreen = Int32(bitPattern: 0xFF00_FF00)
  private let flatBlack = Int32(bitPattern: 0xFF00_0000)

  private struct PixelBuffer {
    let width: Int
    let height: Int
    let bytes: [UInt8]

    /// Returns `(r, g, b, a)` at `(x, y)` in `[0, 255]`.
    func rgba(_ x: Int, _ y: Int) -> (r: UInt8, g: UInt8, b: UInt8, a: UInt8) {
      let idx = (y * width + x) * 4
      return (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
    }

    func argb(_ x: Int, _ y: Int) -> Int32 {
      let p = rgba(x, y)
      let u = (UInt32(p.a) << 24) | (UInt32(p.r) << 16) | (UInt32(p.g) << 8) | UInt32(p.b)
      return Int32(bitPattern: u)
    }
  }

  private func drawFlat(
    _ scene: FlatScene,
    replayer: FlatSceneReplayer = FlatSceneReplayer()
  ) -> PixelBuffer {
    let w = Int(scene.widthPx)
    let h = Int(scene.heightPx)
    var bytes = [UInt8](repeating: 0, count: w * h * 4)
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue
    bytes.withUnsafeMutableBytes { rawPtr in
      guard
        let ctx = CGContext(
          data: rawPtr.baseAddress,
          width: w,
          height: h,
          bitsPerComponent: 8,
          bytesPerRow: w * 4,
          space: colorSpace,
          bitmapInfo: bitmapInfo
        )
      else { return }
      // Flip CTM so +y points downward (matching UIKit `UIGraphicsImageRenderer` / `UIView.draw`).
      ctx.translateBy(x: 0, y: CGFloat(h))
      ctx.scaleBy(x: 1, y: -1)
      replayer.draw(in: ctx, scene: scene)
    }
    return PixelBuffer(width: w, height: h, bytes: bytes)
  }

  func testFlatReplayerFillsRectsAndPerCornerRoundRects() {
    let ops = FlatOpList()
    ops.op(FlatOps.OP_DRAW_RECT, .f(0), .f(0), .f(50), .f(50), .i(flatRed))
    // Only the bottom-right corner is rounded (radii order tl, tr, br, bl).
    ops.op(
      FlatOps.OP_DRAW_RRECT,
      .f(50), .f(50), .f(100), .f(100),
      .f(0), .f(0), .f(20), .f(0),
      .i(flatBlue)
    )
    let replayer = FlatSceneReplayer()
    let bmp = drawFlat(ops.scene(w: 100, h: 100), replayer: replayer)
    XCTAssertEqual(replayer.lastOpCount, 2)
    XCTAssertEqual(bmp.argb(25, 25), flatRed)
    XCTAssertEqual(bmp.argb(75, 25), 0)
    XCTAssertEqual(bmp.argb(51, 51), flatBlue)
    XCTAssertEqual(bmp.argb(98, 51), flatBlue)
    XCTAssertEqual(bmp.argb(51, 98), flatBlue)
    XCTAssertEqual(bmp.rgba(98, 98).a, 0)
  }

  func testFlatReplayerStrokesSolidAndDashedBordersInside() {
    func borderScene(_ style: Int32) -> FlatScene {
      let ops = FlatOpList()
      ops.op(
        FlatOps.OP_DRAW_BORDER,
        .f(0), .f(0), .f(100), .f(100),
        .f(0), .f(0), .f(0), .f(0),
        .f(4), .i(flatBlack), .i(style)
      )
      return ops.scene(w: 100, h: 100)
    }

    let solid = drawFlat(borderScene(FlatOps.BORDER_SOLID))
    XCTAssertTrue((10..<90).allSatisfy { solid.argb($0, 2) == flatBlack })
    XCTAssertEqual(solid.rgba(50, 6).a, 0)
    XCTAssertEqual(solid.rgba(50, 50).a, 0)

    let dashed = drawFlat(borderScene(FlatOps.BORDER_DASHED))
    let covered = (10..<90).filter { dashed.rgba($0, 2).a > 200 }.count
    XCTAssertGreaterThan(covered, 20)
    XCTAssertLessThan(covered, 60)
  }

  func testFlatReplayerAppliesClipAlphaAndTranslate() {
    let clip = FlatOpList()
    clip.op(
      FlatOps.OP_PUSH_CLIP_RRECT,
      .f(0), .f(0), .f(50), .f(100),
      .f(0), .f(0), .f(0), .f(0)
    )
    clip.op(FlatOps.OP_DRAW_RECT, .f(0), .f(0), .f(100), .f(100), .i(flatRed))
    clip.op(FlatOps.OP_POP_CLIP)
    clip.op(FlatOps.OP_DRAW_RECT, .f(90), .f(0), .f(100), .f(10), .i(flatBlue))
    let clipped = drawFlat(clip.scene(w: 100, h: 100))
    XCTAssertEqual(clipped.argb(25, 50), flatRed)
    XCTAssertEqual(clipped.argb(75, 50), 0)
    XCTAssertEqual(clipped.argb(95, 5), flatBlue)

    let alpha = FlatOpList()
    alpha.op(FlatOps.OP_PUSH_ALPHA, .f(0), .f(0), .f(100), .f(100), .f(0.5))
    alpha.op(FlatOps.OP_DRAW_RECT, .f(0), .f(0), .f(100), .f(100), .i(flatBlack))
    alpha.op(FlatOps.OP_POP_ALPHA)
    let a = drawFlat(alpha.scene(w: 100, h: 100)).rgba(50, 50).a
    XCTAssertGreaterThanOrEqual(a, 120)
    XCTAssertLessThanOrEqual(a, 135)

    let translate = FlatOpList()
    translate.op(FlatOps.OP_PUSH_TRANSLATE, .f(60), .f(60))
    translate.op(FlatOps.OP_DRAW_RECT, .f(0), .f(0), .f(20), .f(20), .i(flatGreen))
    translate.op(FlatOps.OP_POP_TRANSLATE)
    translate.op(FlatOps.OP_DRAW_RECT, .f(0), .f(0), .f(10), .f(10), .i(flatBlue))
    let moved = drawFlat(translate.scene(w: 100, h: 100))
    XCTAssertEqual(moved.argb(70, 70), flatGreen)
    XCTAssertEqual(moved.argb(5, 5), flatBlue)
    XCTAssertEqual(moved.argb(15, 15), 0)
  }

  func testFlatReplayerPaintsLinearGradient() {
    let ops = FlatOpList()
    ops.op(
      FlatOps.OP_DRAW_GRADIENT,
      .f(0), .f(0), .f(100), .f(100),
      .f(0), .f(0), .f(0), .f(0),
      .i(FlatOps.GRADIENT_LINEAR),
      .f(0), .f(0), .f(100), .f(0),
      .i(2),
      .f(0), .i(flatRed),
      .f(1), .i(flatBlue)
    )
    let bmp = drawFlat(ops.scene(w: 100, h: 100))
    let left = bmp.rgba(2, 50)
    let right = bmp.rgba(97, 50)
    XCTAssertGreaterThan(left.r, 200)
    XCTAssertLessThan(left.b, 50)
    XCTAssertGreaterThan(right.b, 200)
    XCTAssertLessThan(right.r, 50)
  }

  func testFlatSceneBuildsAndDiffUpdatesInPlace() throws {
    var bindingExpr = Google_Api_Expr_V1alpha1_Expr()
    bindingExpr.identExpr.name = "flat_headline"

    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "value"
    binding.ast = bindingExpr

    var textNode = Aetherux_Protocol_UINode()
    textNode.id = "card_title"
    textNode.type = .text
    textNode.textValue = "Hi"
    textNode.stateBindings = [binding]

    var card = Aetherux_Protocol_UINode()
    card.id = "card"
    card.type = .stack
    card.layoutStyle.direction = .vertical
    card.children = [textNode]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "diff_test"
    screen.root = card

    let stateStore = StateStore()
    stateStore.setState(key: "flat_headline", value: "Hi")
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let item = upbFindById(vp: vp, id: "card")
    XCTAssertTrue(item.isValid)

    let ptr1 = c_upb_build_flat_scene(vp, item.handle, 320, 1.0, 1.0, 0, 0, 1, 0)
    XCTAssertNotEqual(ptr1, 0)
    let scene = FlatScene.createRetained(ptr: ptr1)
    defer { scene.releaseNative() }
    let initialGlyphCount = scene.glyphIdsSize
    XCTAssertGreaterThan(initialGlyphCount, 0)

    stateStore.setState(key: "flat_headline", value: "Hello there, wider headline")
    _ = try viewport.applyDataUpdate(updates: ["flat_headline": "Hello there, wider headline"])

    let ptr2 = c_upb_build_flat_scene(vp, item.handle, 320, 1.0, 1.0, 0, 0, 1, 0)
    XCTAssertNotEqual(ptr2, 0)
    let diffMask = scene.updateFromNative(ptr2)
    XCTAssertNotEqual(diffMask & FlatScene.FLAT_DIFF_GLYPH_IDS, 0)
    XCTAssertGreaterThan(scene.glyphIdsSize, initialGlyphCount)
  }

  #if canImport(UIKit)
    func testFlatHostTapRunsNodeActionsAndStyledRunActions() throws {
      var setRunTapped = Aetherux_Protocol_Command()
      setRunTapped.type = .setState
      setRunTapped.setStateParams.key = "run_tapped"
      setRunTapped.setStateParams.value.stringValue = "yes"

      var runAction = Aetherux_Protocol_Action()
      runAction.trigger = "onTap"
      runAction.commands = [setRunTapped]

      var styledRun = Aetherux_Protocol_StyledRun()
      styledRun.startIndex = 4
      styledRun.length = 4
      styledRun.actions = [runAction]

      var textNode = Aetherux_Protocol_UINode()
      textNode.id = "run_text"
      textNode.type = .text
      textNode.textValue = "tap here now"
      textNode.styledRuns = [styledRun]

      var setBtnTapped = Aetherux_Protocol_Command()
      setBtnTapped.type = .setState
      setBtnTapped.setStateParams.key = "btn_tapped"
      setBtnTapped.setStateParams.value.stringValue = "yes"

      var btnAction = Aetherux_Protocol_Action()
      btnAction.trigger = "onTap"
      btnAction.commands = [setBtnTapped]

      var btnLabel = Aetherux_Protocol_UINode()
      btnLabel.id = "btn_lbl"
      btnLabel.type = .text
      btnLabel.textValue = "Save"

      var btn = Aetherux_Protocol_UINode()
      btn.id = "btn"
      btn.type = .button
      btn.actions = [btnAction]
      btn.children = [btnLabel]

      var card = Aetherux_Protocol_UINode()
      card.id = "card"
      card.type = .stack
      card.layoutStyle.direction = .vertical
      card.layoutStyle.gap.dp = 8
      card.children = [textNode, btn]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "host_tap"
      screen.root = card

      let stateStore = StateStore()
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )

      let vp = viewport.getRawPointerOrZero()
      let cardNode = upbFindById(vp: vp, id: "card")
      let params = FlatSceneParams(vp: vp, item: cardNode.handle, widthPx: 320)
      guard let scene = params.build().scene else {
        XCTFail("Expected flat scene")
        return
      }

      let env = FlatActionEnv(viewportState: viewport, stateStore: stateStore)
      let host = FlatHostView(env: env)
      host.bind(scene: scene, params: params)

      let runRegionIdx = (0..<scene.hitRegionCount).first {
        (scene.hitFlags($0) & FlatScene.HIT_FLAG_RUN_ACTIONS) != 0
      }
      XCTAssertNotNil(runRegionIdx)
      if let i = runRegionIdx {
        let y = (scene.hitTop(i) + scene.hitBottom(i)) / 2.0
        // Tap on "tap" (outside "here"): does not fire run_tapped.
        host.performTap(x: scene.hitLeft(i) + 1.0, y: y)
        XCTAssertNil(stateStore.getState(key: "run_tapped"))

        // Tap on "here" (glyph 5): fires run_tapped.
        let runX = scene.hitLeft(i) + scene.glyphPositions[2 * 5] + 1.0
        host.performTap(x: runX, y: y)
        XCTAssertEqual(stateStore.getState(key: "run_tapped"), "yes")
      }

      let btnHandle = upbFindById(vp: vp, id: "btn").handle
      let btnRegionIdx = (0..<scene.hitRegionCount).first { scene.hitHandle($0) == btnHandle }
      XCTAssertNotNil(btnRegionIdx)
      if let bi = btnRegionIdx {
        var observedHandle: Int64 = 0
        host.clickObserver = { observedHandle = $0 }
        let bx = (scene.hitLeft(bi) + scene.hitRight(bi)) / 2.0
        let by = (scene.hitTop(bi) + scene.hitBottom(bi)) / 2.0
        host.performTap(x: bx, y: by)
        XCTAssertEqual(observedHandle, btnHandle)
        XCTAssertEqual(stateStore.getState(key: "btn_tapped"), "yes")
      }
      host.unbind()
    }

    func testFlatHostDispatchesImpressionsAndClicksAndDeduplicatesSameItemRebind() throws {
      final class RecordingTelemetry: TelemetryAdapter, @unchecked Sendable {
        let lock = NSLock()
        var impressions: [(String, [String: String])] = []
        var clicks: [(String, [String: String])] = []

        func onElementImpression(elementId: String, metadata: [String: String]) {
          lock.lock()
          impressions.append((elementId, metadata))
          lock.unlock()
        }

        func onElementClick(elementId: String, metadata: [String: String]) {
          lock.lock()
          clicks.append((elementId, metadata))
          lock.unlock()
        }

        func onRenderStart(surfaceId: String) {}
        func onRenderComplete(surfaceId: String, durationMs: Int64, success: Bool) {}
      }

      let telemetry = RecordingTelemetry()
      Telemetry.shared.register(telemetry)
      defer { Telemetry.shared.clearForTest() }

      var bindingExpr = Google_Api_Expr_V1alpha1_Expr()
      bindingExpr.identExpr.name = "telemetry_title"

      var binding = Aetherux_Protocol_StateBinding()
      binding.key = "value"
      binding.ast = bindingExpr

      var titleNode = Aetherux_Protocol_UINode()
      titleNode.id = "tel_title"
      titleNode.type = .text
      titleNode.textValue = "Initial title"
      var veLit = Aetherux_Protocol_LiteralValue()
      veLit.stringValue = "ve_title_2"
      titleNode.componentProps["ve"] = veLit
      titleNode.stateBindings = [binding]

      var setClicked = Aetherux_Protocol_Command()
      setClicked.type = .setState
      setClicked.setStateParams.key = "btn_clicked"
      setClicked.setStateParams.value.stringValue = "yes"

      var btnAction = Aetherux_Protocol_Action()
      btnAction.trigger = "onTap"
      btnAction.commands = [setClicked]

      var btnLabel = Aetherux_Protocol_UINode()
      btnLabel.id = "tel_btn_lbl"
      btnLabel.type = .text
      btnLabel.textValue = "Tap"

      var btn = Aetherux_Protocol_UINode()
      btn.id = "tel_btn"
      btn.type = .button
      btn.trackingID = "ve_btn_3"
      btn.trackingType = "cta_button"
      btn.actions = [btnAction]
      btn.children = [btnLabel]

      var card = Aetherux_Protocol_UINode()
      card.id = "tel_card"
      card.type = .stack
      card.layoutStyle.direction = .horizontal
      card.layoutStyle.gap.dp = 8
      card.trackingID = "ve_card_1"
      card.trackingType = "feed_card"
      card.trackingDescription = "Primary card"
      card.children = [titleNode, btn]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "tel_screen"
      screen.root = card

      let stateStore = StateStore()
      stateStore.setState(key: "telemetry_title", value: "Initial title")
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )

      let vp = viewport.getRawPointerOrZero()
      let cardNode = upbFindById(vp: vp, id: "tel_card")
      let params = FlatSceneParams(vp: vp, item: cardNode.handle, widthPx: 320)
      guard let scene1 = params.build().scene else {
        XCTFail("Expected flat scene")
        return
      }

      let env = FlatActionEnv(viewportState: viewport, stateStore: stateStore)
      let host = FlatHostView(env: env)
      host.bind(scene: scene1, params: params)
      Telemetry.shared.flushForTest()

      XCTAssertEqual(telemetry.impressions.map(\.0), ["tel_card", "tel_title", "tel_btn"])
      XCTAssertEqual(
        telemetry.impressions[0].1,
        [
          "ve": "ve_card_1",
          "trackingType": "feed_card",
          "trackingDescription": "Primary card",
          "siblingIndex": "0",
        ]
      )
      XCTAssertEqual(
        telemetry.impressions[1].1,
        [
          "ve": "ve_title_2",
          "parentElementId": "tel_card",
          "siblingIndex": "0",
        ]
      )
      XCTAssertEqual(
        telemetry.impressions[2].1,
        [
          "ve": "ve_btn_3",
          "trackingType": "cta_button",
          "parentElementId": "tel_card",
          "siblingIndex": "1",
        ]
      )

      // Same-item in-place data update rebinds the scene without re-firing impressions.
      stateStore.setState(key: "telemetry_title", value: "Updated title")
      _ = try viewport.applyDataUpdate(updates: ["telemetry_title": "Updated title"])
      guard let scene2 = params.build().scene else {
        XCTFail("Expected updated flat scene")
        return
      }
      host.bind(scene: scene2, params: params)
      Telemetry.shared.flushForTest()
      XCTAssertEqual(telemetry.impressions.count, 3)

      // Tapping the logged button dispatches click telemetry.
      let hitIdx = scene2.hitRegionCount - 1
      let x = (scene2.hitLeft(hitIdx) + scene2.hitRight(hitIdx)) / 2.0
      let y = (scene2.hitTop(hitIdx) + scene2.hitBottom(hitIdx)) / 2.0
      host.performTap(x: x, y: y)
      Telemetry.shared.flushForTest()
      XCTAssertEqual(stateStore.getState(key: "btn_clicked"), "yes")
      XCTAssertEqual(telemetry.clicks.map(\.0), ["tel_btn"])
      XCTAssertEqual(
        telemetry.clicks[0].1,
        [
          "ve": "ve_btn_3",
          "trackingType": "cta_button",
          "parentElementId": "tel_card",
          "siblingIndex": "1",
        ]
      )

      // Unbinding and re-binding the item logs a fresh impression.
      host.unbind()
      host.bind(scene: scene2, params: params)
      Telemetry.shared.flushForTest()
      XCTAssertEqual(telemetry.impressions.count, 6)
      host.unbind()
    }

    func testFlatHostMountsHybridLeafAtItsRect() throws {
      var titleNode = Aetherux_Protocol_UINode()
      titleNode.id = "hyb_title"
      titleNode.type = .text
      titleNode.textValue = "Media"

      var canvasNode = Aetherux_Protocol_UINode()
      canvasNode.id = "hyb_canvas"
      canvasNode.type = .canvas
      canvasNode.layoutStyle.width.dp = 40
      canvasNode.layoutStyle.height.dp = 40

      var card = Aetherux_Protocol_UINode()
      card.id = "hyb_card"
      card.type = .stack
      card.layoutStyle.direction = .horizontal
      card.layoutStyle.gap.dp = 8
      card.children = [titleNode, canvasNode]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "hyb_screen"
      screen.root = card

      let stateStore = StateStore()
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )

      let vp = viewport.getRawPointerOrZero()
      let cardNode = upbFindById(vp: vp, id: "hyb_card")
      let params = FlatSceneParams(vp: vp, item: cardNode.handle, widthPx: 320)
      guard let scene = params.build().scene else {
        XCTFail("Expected hybrid flat scene")
        return
      }
      XCTAssertEqual(scene.hybridMountCount, 1)

      let pool = FlatHybridViewPool()
      let env = FlatActionEnv(viewportState: viewport, stateStore: stateStore)
      let host = FlatHostView(
        env: env,
        hybridPool: pool,
        hybridContent: {
          { handle, parentHandle, vp in
            AnyView(Color.blue)
          }
        }
      )
      host.bind(scene: scene, params: params)
      host.frame = CGRect(
        x: 0, y: 0, width: CGFloat(scene.widthPx), height: CGFloat(scene.heightPx))
      host.layoutIfNeeded()

      guard let mount = host.mountView(0) else {
        XCTFail("Expected hybrid mount subview")
        return
      }
      XCTAssertEqual(mount.frame.minX, CGFloat(scene.mountX(0).rounded()))
      XCTAssertEqual(mount.frame.minY, CGFloat(scene.mountY(0).rounded()))
      XCTAssertEqual(mount.frame.width, 40)
      XCTAssertEqual(mount.frame.height, 40)
      XCTAssertGreaterThan(mount.frame.minX, 8)
      XCTAssertEqual(scene.heightPx, 40)

      host.unbind()
      XCTAssertEqual(pool.pooledCount, 1)
    }
  #endif

  // MARK: - Phase 4: FlatScenePrefetcher, FlatCanvasHost, FlatScreenView

  func testDispatchFlatItemDiffCases() {
    final class Recorder: FlatItemUpdates {
      var insertedCount = 0
      var removedCount = 0
      var movedCount = 0
      var changedCount = 0
      var unchangedCount = 0

      func inserted(position: Int, count: Int) { insertedCount += count }
      func removed(position: Int, count: Int) { removedCount += count }
      func moved(from: Int, to: Int) { movedCount += 1 }
      func changed(position: Int, count: Int) { changedCount += count }
      func unchanged() { unchangedCount += 1 }
    }

    func makeItems(_ ids: [String], handles: [Int64]) -> FlatItems {
      FlatItems(
        vp: 1,
        keys: ids,
        handles: handles,
        containers: Array(repeating: 0, count: ids.count),
        gaps: Array(repeating: 0, count: ids.count),
        placeholders: Array(repeating: false, count: ids.count)
      )
    }

    let rec = Recorder()

    // Unchanged
    dispatchFlatItemDiff(
      old: makeItems(["a", "b", "c"], handles: [1, 2, 3]),
      new: makeItems(["a", "b", "c"], handles: [1, 2, 3]),
      out: rec
    )
    XCTAssertEqual(rec.unchangedCount, 1)

    // Single removal in middle
    dispatchFlatItemDiff(
      old: makeItems(["a", "b", "c", "d"], handles: [1, 2, 3, 4]),
      new: makeItems(["a", "b", "d"], handles: [1, 2, 4]),
      out: rec
    )
    XCTAssertEqual(rec.removedCount, 1)

    // Single insertion in middle
    dispatchFlatItemDiff(
      old: makeItems(["a", "b", "d"], handles: [1, 2, 4]),
      new: makeItems(["a", "b", "c", "d"], handles: [1, 2, 3, 4]),
      out: rec
    )
    XCTAssertEqual(rec.insertedCount, 1)

    // Content change with same keys
    dispatchFlatItemDiff(
      old: makeItems(["a", "b", "c"], handles: [1, 2, 3]),
      new: makeItems(["a", "b", "c"], handles: [1, 20, 3]),
      out: rec
    )
    XCTAssertEqual(rec.changedCount, 1)
  }

  func testFlatScenePrefetcherPrebuildsAndInvalidates() throws {
    var titleNode = Aetherux_Protocol_UINode()
    titleNode.id = "pf_title"
    titleNode.type = .text
    titleNode.textValue = "Prefetch Me"

    var card = Aetherux_Protocol_UINode()
    card.id = "pf_card"
    card.type = .box
    card.layoutStyle.padding.top.dp = 8
    card.layoutStyle.padding.bottom.dp = 8
    card.children = [titleNode]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "pf_screen"
    screen.root = card

    let stateStore = StateStore()
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let cardNode = upbFindById(vp: vp, id: "pf_card")
    let titleUpb = upbFindById(vp: vp, id: "pf_title")
    let params = FlatSceneParams(vp: vp, item: cardNode.handle, widthPx: 300)

    let prefetcher = FlatScenePrefetcher()
    defer { prefetcher.release() }
    prefetcher.request([params])

    let deadline = Date().addingTimeInterval(2.0)
    while Date() < deadline && prefetcher.calls == 0 {
      RunLoop.current.run(until: Date().addingTimeInterval(0.02))
    }
    XCTAssertEqual(prefetcher.calls, 1)
    XCTAssertEqual(
      prefetcher.builds, 1,
      "Prefetcher should build FlatScene into native cache on background queue")
    XCTAssertNotNil(params.build().scene)

    // Populate Swift memo and verify ancestor invalidation removes the cached entry.
    let rev = c_upb_tree_revision(vp)
    let builtSync = prefetcher.buildSynchronouslyForTest(
      handles: [cardNode.handle],
      treeRevision: rev,
      params: params,
      startIndex: 0,
      count: 1
    )
    XCTAssertEqual(builtSync, 1)
    XCTAssertEqual(prefetcher.cachedCount, 1)
    prefetcher.invalidate(handles: [titleUpb.handle], vp: vp)
    XCTAssertEqual(prefetcher.cachedCount, 0)
  }

  func testFlatCanvasQualifiesGatingRules() throws {
    let savedFlag = PerfFlags.flatCanvasLists
    defer { PerfFlags.flatCanvasLists = savedFlag }

    func makeBox(_ id: String) -> Aetherux_Protocol_UINode {
      var b = Aetherux_Protocol_UINode()
      b.id = id
      b.type = .box
      b.layoutStyle.height.dp = 30
      return b
    }
    func makeChart(_ id: String) -> Aetherux_Protocol_UINode {
      var c = Aetherux_Protocol_UINode()
      c.id = id
      c.type = .lazyView
      c.layoutStyle.height.dp = 30
      return c
    }
    func makeScroll(_ children: [Aetherux_Protocol_UINode]) -> Aetherux_Protocol_UINode {
      var w = Aetherux_Protocol_UINode()
      w.id = "wrap"
      w.type = .stack
      w.layoutStyle.direction = .vertical
      w.children = children
      var s = Aetherux_Protocol_UINode()
      s.id = "scroll"
      s.type = .scrollView
      s.layoutStyle.direction = .vertical
      s.children = [w]
      return s
    }

    let stateStore = StateStore()
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }

    // 10 pure boxes + 2 compose-only nodes (< 32 items, >= 2 FLAT_MODE_COMPOSE items).
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = makeScroll(
      (0..<10).map { makeBox("b\($0)") } + [makeChart("c1"), makeChart("c2")])
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    let scrollNode = upbFindById(vp: vp, id: "scroll")
    let plan = try XCTUnwrap(
      planLazyScroll(
        scroll: scrollNode,
        vp: vp,
        viewportState: viewport,
        stateStore: stateStore,
        isVirtualized: false,
        isNested: false
      ).plan)

    PerfFlags.flatCanvasLists = false
    XCTAssertFalse(flatCanvasQualifies(plan: plan, vp: vp))

    PerfFlags.flatCanvasLists = true
    XCTAssertFalse(
      flatCanvasQualifies(plan: plan, vp: vp),
      "Short non-virtualized list with 2+ FLAT_MODE_COMPOSE items stays on SwiftUI LazyVStack"
    )
    #if canImport(UIKit)
      XCTAssertTrue(
        flatCanvasQualifies(plan: plan, vp: vp, isVirtualized: true),
        "Virtualized list bypasses static-compose skip"
      )
    #else
      XCTAssertFalse(
        flatCanvasQualifies(plan: plan, vp: vp, isVirtualized: true),
        "macOS always routes through SwiftUI LazyVStack"
      )
    #endif
  }

  #if canImport(UIKit)
    func testFlatScrollViewVirtualizesRecyclesAndTargetedRebinds() throws {
      let savedFlag = PerfFlags.flatCanvasLists
      PerfFlags.flatCanvasLists = true
      defer { PerfFlags.flatCanvasLists = savedFlag }

      var rows: [Aetherux_Protocol_UINode] = []
      for i in 0..<40 {
        var txt = Aetherux_Protocol_UINode()
        txt.id = "row_txt_\(i)"
        txt.type = .text
        txt.textValue = "Row \(i)"
        if i == 0 {
          var expr = Google_Api_Expr_V1alpha1_Expr()
          expr.identExpr.name = "row0_label"
          var bind = Aetherux_Protocol_StateBinding()
          bind.key = "value"
          bind.ast = expr
          txt.stateBindings = [bind]
        }
        var box = Aetherux_Protocol_UINode()
        box.id = "row_\(i)"
        box.type = .box
        box.layoutStyle.height.dp = 50
        box.children = [txt]
        rows.append(box)
      }

      var wrap = Aetherux_Protocol_UINode()
      wrap.id = "wrap"
      wrap.type = .stack
      wrap.layoutStyle.direction = .vertical
      wrap.children = rows

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "feed_scroll"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.children = [wrap]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "feed_screen"
      screen.root = scroll

      let stateStore = StateStore()
      stateStore.setState(key: "row0_label", value: "Row 0")
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
      let vp = viewport.getRawPointerOrZero()
      let scrollNode = upbFindById(vp: vp, id: "feed_scroll")
      let plan = try XCTUnwrap(
        planLazyScroll(
          scroll: scrollNode,
          vp: vp,
          viewportState: viewport,
          stateStore: stateStore,
          isVirtualized: false,
          isNested: false
        ).plan)

      let flatScroll = FlatScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 240))
      defer { flatScroll.release() }
      let env = FlatActionEnv(viewportState: viewport, stateStore: stateStore)
      flatScroll.setEnvironment(
        viewportState: viewport,
        density: 1.0,
        fontScale: 1.0,
        isRtl: false,
        dark: false,
        actionEnv: env,
        hybridContent: { _, _, _ in AnyView(EmptyView()) },
        itemFallbackBuilder: nil,
        layoutCache: nil
      )
      flatScroll.submit(plan: plan, vp: vp)
      flatScroll.layoutIfNeeded()

      // Only visible + overscan rows are mounted, not all 40.
      XCTAssertGreaterThan(flatScroll.boundFlatViews.count, 0)
      XCTAssertLessThan(flatScroll.boundFlatViews.count, 25)
      XCTAssertGreaterThan(flatScroll.listState.flat.flatBinds, 0)

      // Targeted data update on row 0 rebinds only row 0 in place.
      let bindsBefore = flatScroll.listState.flat.flatBinds
      stateStore.setState(key: "row0_label", value: "Row 0 Updated")
      let changed = viewport.applyChangedKeysFast(["row0_label"])
      XCTAssertFalse(changed.isEmpty)
      XCTAssertEqual(flatScroll.listState.flat.dataUpdateRebinds, 1)
      XCTAssertEqual(flatScroll.listState.flat.flatBinds, bindsBefore)

      // Scrolling to item 35 recycles top rows and reuses them for bottom rows.
      let row0View = try XCTUnwrap(flatScroll.boundFlatViews[0])
      flatScroll.scrollToItem(index: 35, animated: false)
      XCTAssertNil(flatScroll.boundFlatViews[0])
      XCTAssertNotNil(flatScroll.boundFlatViews[35])
      XCTAssertTrue(
        flatScroll.boundFlatViews.values.contains(where: { $0 === row0View }),
        "Top row FlatHostView should be recycled and reused for a bottom row"
      )
    }

    func testFlatScreenViewRendersUpdatesPrebuildsAndFallsBack() throws {
      let savedFlag = PerfFlags.flatCanvasLists
      PerfFlags.flatCanvasLists = true
      defer { PerfFlags.flatCanvasLists = savedFlag }

      var expr = Google_Api_Expr_V1alpha1_Expr()
      expr.identExpr.name = "headline"
      var bind = Aetherux_Protocol_StateBinding()
      bind.key = "value"
      bind.ast = expr

      var txt = Aetherux_Protocol_UINode()
      txt.id = "scr_txt"
      txt.type = .text
      txt.textValue = "Hello Screen"
      txt.stateBindings = [bind]

      var root = Aetherux_Protocol_UINode()
      root.id = "scr_root"
      root.type = .box
      root.layoutStyle.padding.top.dp = 12
      root.layoutStyle.padding.bottom.dp = 12
      root.children = [txt]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "flat_screen"
      screen.root = root
      let payload = TestLinker.link(screen)

      let stateStore = StateStore()
      stateStore.setState(key: "headline", value: "Hello Screen")

      // 1. Prebuild and consume on matching width.
      let prebuilt = FlatScreenView.prebuildLayout(
        payload: payload,
        stateStore: stateStore,
        widthPx: 320,
        density: 1.0,
        fontScale: 1.0,
        isRtl: false,
        dark: false
      )
      XCTAssertNotNil(prebuilt?.flatScene)

      let screenView = FlatScreenView(
        frame: CGRect(x: 0, y: 0, width: 320, height: 480),
        stateStore: stateStore
      )
      defer { screenView.release() }
      if let prebuilt {
        screenView.consumePrebuiltLayout(prebuilt, payload: payload)
      }
      screenView.layoutIfNeeded()
      XCTAssertTrue(screenView.showingFlat)
      XCTAssertNotNil(screenView.flatScene)

      // 2. Zero-marshal state update keeps showingFlat = true.
      screenView.applyStateString(key: "headline", value: "Updated Headline")
      XCTAssertTrue(screenView.showingFlat)

      // 3. Fallback to AetherHost when root is FLAT_MODE_COMPOSE (e.g., LAZY_VIEW).
      var chartRoot = Aetherux_Protocol_UINode()
      chartRoot.id = "chart_root"
      chartRoot.type = .lazyView
      chartRoot.layoutStyle.width.dp = 200
      chartRoot.layoutStyle.height.dp = 200
      var chartScreen = Aetherux_Protocol_UIScreen()
      chartScreen.screenID = "chart_screen"
      chartScreen.root = chartRoot
      screenView.setLayout(payload: TestLinker.link(chartScreen))
      screenView.layoutIfNeeded()
      XCTAssertFalse(screenView.showingFlat)
      XCTAssertNotNil(screenView.hostingFallbackController)
    }

    /// Phase 4 Audit: verifies off-screen item memo eviction on state updates and
    /// `NodeInvalidationTracker` (`isMounted`, `invalidationTargets`, `invalidate`) integration with
    /// `FlatScrollView`.
    @MainActor
    func testFlatScrollViewOffscreenMemoEvictionAndTrackerIntegration() throws {
      FastTextFontRegistry.ensureInitialized()
      let prevFlat = PerfFlags.flatCanvasLists
      let prevFast = PerfFlags.fastText
      PerfFlags.flatCanvasLists = true
      PerfFlags.fastText = true
      defer {
        PerfFlags.flatCanvasLists = prevFlat
        PerfFlags.fastText = prevFast
      }

      var children: [Aetherux_Protocol_UINode] = []
      for i in 0..<25 {
        var txt = Aetherux_Protocol_UINode()
        txt.id = "audit_txt_\(i)"
        txt.type = .text
        txt.textValue = "Item \(i)"
        if i == 0 {
          var expr = Google_Api_Expr_V1alpha1_Expr()
          expr.identExpr.name = "audit_label_0"
          var bind = Aetherux_Protocol_StateBinding()
          bind.key = "value"
          bind.ast = expr
          txt.stateBindings = [bind]
        }
        var row = Aetherux_Protocol_UINode()
        row.id = "audit_row_\(i)"
        row.type = .box
        row.layoutStyle.height.dp = 60
        row.children = [txt]
        children.append(row)
      }

      var wrap = Aetherux_Protocol_UINode()
      wrap.id = "audit_wrap"
      wrap.type = .stack
      wrap.layoutStyle.direction = .vertical
      wrap.children = children

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "audit_scroll"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.children = [wrap]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "audit_screen"
      screen.root = scroll

      let stateStore = StateStore()
      stateStore.setState(key: "audit_label_0", value: "Initial 0")
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )
      let vp = viewport.getRawPointerOrZero()
      registerViewportGeneration(vp: vp)

      let scrollNode = upbRoot(vp: vp)
      let outcome = planLazyScroll(
        scroll: scrollNode,
        vp: vp,
        viewportState: viewport,
        stateStore: stateStore,
        isVirtualized: true,
        isNested: false,
        wasUnwrapped: false
      )
      let plan = try XCTUnwrap(outcome.plan)

      let tracker = NodeInvalidationTracker()
      let rv = FlatScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 180))
      defer { rv.release() }
      rv.tracker = tracker
      rv.bindDirect(
        node: scrollNode,
        vp: vp,
        plan: plan,
        viewportState: viewport,
        stateStore: stateStore,
        layoutCache: nil,
        navigationListener: nil,
        density: 1.0,
        fontScale: 1.0,
        isRtl: false,
        dark: false
      )
      rv.layoutIfNeeded()

      // 1. Visible flat-mounted items report isMounted = true, and invalidationTargets / invalidate
      // succeed without canvas redraw or fallback.
      XCTAssertTrue(tracker.isMounted("audit_row_0"))
      XCTAssertTrue(tracker.isMounted("audit_txt_0"))
      stateStore.setState(key: "audit_label_0", value: "Updated Onscreen")
      let changedOnscreen = viewport.applyChangedKeysFast(["audit_label_0"])
      let targets = tracker.invalidationTargets(
        forHandles: changedOnscreen,
        viewportState: viewport
      )
      XCTAssertFalse(targets.needsCanvasRedraw)
      XCTAssertTrue(targets.nodeIds.isEmpty)
      XCTAssertTrue(
        tracker.invalidate(
          stateKeys: ["audit_label_0"],
          nodeIds: viewport.nodeIds(
            forHandles: changedOnscreen, isMounted: { tracker.isMounted($0) })
        )
      )

      // 2. Full-tree invalidation (stateKeys: []) triggers onFlatTrackerInvalidate and rebinds.
      let bindsBeforeFull = rv.listState.flat.sceneBuilds
      XCTAssertTrue(tracker.invalidate(nodeIds: tracker.mountedNodeIds))
      XCTAssertGreaterThan(rv.listState.flat.sceneBuilds, bindsBeforeFull)

      // 3. Scroll item 0 off-screen, mutate it while off-screen, and scroll back to verify memo was
      // evicted and rebuilt on remount.
      rv.scrollToItem(index: 20)
      rv.layoutIfNeeded()
      XCTAssertNil(rv.boundFlatViews[0])
      XCTAssertFalse(tracker.isMounted("audit_row_0"))

      let buildsBeforeOffscreenReturn = rv.listState.flat.sceneBuilds
      stateStore.setState(key: "audit_label_0", value: "Updated Offscreen")
      _ = viewport.applyChangedKeysFast(["audit_label_0"])

      rv.scrollToItem(index: 0)
      rv.layoutIfNeeded()
      XCTAssertNotNil(rv.boundFlatViews[0])
      XCTAssertGreaterThan(
        rv.listState.flat.sceneBuilds,
        buildsBeforeOffscreenReturn,
        "Off-screen mutation must evict memo so scrolling back rebuilds item 0's scene"
      )
    }

    // MARK: - Phase 1 Parity: Root Scroll Mount, Prebuilt Scroll Mounts, Width Cache, Root Move Track

    func testFlatScreenViewMountsRootScrollViewDirectly() throws {
      let savedFlag = PerfFlags.flatCanvasLists
      PerfFlags.flatCanvasLists = true
      defer { PerfFlags.flatCanvasLists = savedFlag }

      var rows: [Aetherux_Protocol_UINode] = []
      for i in 0..<25 {
        var txt = Aetherux_Protocol_UINode()
        txt.id = "root_sc_txt_\(i)"
        txt.type = .text
        txt.textValue = "Item \(i)"
        if i == 0 {
          var expr = Google_Api_Expr_V1alpha1_Expr()
          expr.identExpr.name = "root_scroll_row0"
          var bind = Aetherux_Protocol_StateBinding()
          bind.key = "value"
          bind.ast = expr
          txt.stateBindings = [bind]
        }
        var row = Aetherux_Protocol_UINode()
        row.id = "root_sc_row_\(i)"
        row.type = .box
        row.layoutStyle.height.dp = 48
        row.children = [txt]
        rows.append(row)
      }

      var wrap = Aetherux_Protocol_UINode()
      wrap.id = "root_sc_wrap"
      wrap.type = .stack
      wrap.layoutStyle.direction = .vertical
      wrap.children = rows

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "root_sc"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.layoutStyle.width.percentage = 100
      scroll.layoutStyle.height.percentage = 100
      scroll.layoutStyle.backgroundColor.argb = UInt32(bitPattern: flatRed)
      scroll.scrollVirtualized = true
      scroll.children = [wrap]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "root_scroll_screen"
      screen.root = scroll
      let payload = TestLinker.link(screen)

      let stateStore = StateStore()
      stateStore.setState(key: "root_scroll_row0", value: "Item 0")
      let screenView = FlatScreenView(
        frame: CGRect(x: 0, y: 0, width: 320, height: 240),
        stateStore: stateStore
      )
      defer { screenView.release() }
      screenView.setLayout(route: "root_scroll", layoutBytes: payload)
      screenView.layoutIfNeeded()

      XCTAssertTrue(
        screenView.showingFlat, "Root 100%x100% SCROLL_VIEW must mount directly as flat")
      XCTAssertEqual(screenView.lastFallbackReasons, 0)
      XCTAssertNil(screenView.flatScene)
      let rv = try XCTUnwrap(screenView.rootScrollMountForTest)
      XCTAssertGreaterThan(rv.boundFlatViews.count, 0)

      var r: CGFloat = 0
      var g: CGFloat = 0
      var b: CGFloat = 0
      var a: CGFloat = 0
      XCTAssertTrue(rv.backgroundColor?.getRed(&r, green: &g, blue: &b, alpha: &a) == true)
      XCTAssertEqual(r, 1.0, accuracy: 0.01)
      XCTAssertEqual(g, 0.0, accuracy: 0.01)

      // In-place state update on row 0 updates only row 0 inside the root scroll mount.
      screenView.applyStateString(key: "root_scroll_row0", value: "Updated Item 0")
      XCTAssertTrue(screenView.showingFlat)
      XCTAssertEqual(rv.listState.flat.dataUpdateRebinds, 1)
    }

    func testFlatScreenViewPrebuildsScrollMountsOffMainThread() throws {
      let savedFlag = PerfFlags.flatCanvasLists
      PerfFlags.flatCanvasLists = true
      defer { PerfFlags.flatCanvasLists = savedFlag }

      func makeRows(prefix: String, count: Int) -> [Aetherux_Protocol_UINode] {
        (0..<count).map { i in
          var txt = Aetherux_Protocol_UINode()
          txt.id = "\(prefix)_txt_\(i)"
          txt.type = .text
          txt.textValue = "Row \(i)"
          var row = Aetherux_Protocol_UINode()
          row.id = "\(prefix)_row_\(i)"
          row.type = .box
          row.layoutStyle.height.dp = 48
          row.children = [txt]
          return row
        }
      }

      // (a) Root 100%x100% SCROLL_VIEW prebuilt on background queue.
      var wrapA = Aetherux_Protocol_UINode()
      wrapA.id = "pb_wrap_a"
      wrapA.type = .stack
      wrapA.layoutStyle.direction = .vertical
      wrapA.children = makeRows(prefix: "pb_a", count: 12)

      var scrollA = Aetherux_Protocol_UINode()
      scrollA.id = "pb_scroll_a"
      scrollA.type = .scrollView
      scrollA.layoutStyle.direction = .vertical
      scrollA.layoutStyle.width.percentage = 100
      scrollA.layoutStyle.height.percentage = 100
      scrollA.scrollVirtualized = true
      scrollA.children = [wrapA]

      var screenA = Aetherux_Protocol_UIScreen()
      screenA.screenID = "pb_screen_a"
      screenA.root = scrollA
      let payloadA = TestLinker.link(screenA)

      let storeA = StateStore()
      let prebuiltA = try XCTUnwrap(
        FlatScreenView.prebuildLayout(
          payload: payloadA,
          stateStore: storeA,
          widthPx: 320,
          route: "pb_route_a"
        )
      )
      XCTAssertTrue(prebuiltA.rootScrollMount)
      XCTAssertEqual(prebuiltA.scrollMounts.count, 1)

      let viewA = FlatScreenView(
        frame: CGRect(x: 0, y: 0, width: 320, height: 240),
        stateStore: storeA
      )
      defer { viewA.release() }
      viewA.consumePrebuiltLayout(prebuiltA)
      viewA.layoutIfNeeded()

      let rvA = try XCTUnwrap(viewA.rootScrollMountForTest)
      XCTAssertGreaterThan(rvA.boundFlatViews.count, 0)
      XCTAssertGreaterThan(rvA.listState.flat.memoHits, 0)
      XCTAssertEqual(
        rvA.listState.flat.sceneBuilds,
        0,
        "Prebuilt root scroll mount should hit prebuilt memos with 0 main-thread sceneBuilds"
      )

      // (b) Header + bounded-height SCROLL_VIEW hybrid mount prebuilt on background queue.
      var headerB = Aetherux_Protocol_UINode()
      headerB.id = "pb_hdr_b"
      headerB.type = .text
      headerB.textValue = "Feed Header"

      var wrapB = Aetherux_Protocol_UINode()
      wrapB.id = "pb_wrap_b"
      wrapB.type = .stack
      wrapB.layoutStyle.direction = .vertical
      wrapB.children = makeRows(prefix: "pb_b", count: 12)

      var scrollB = Aetherux_Protocol_UINode()
      scrollB.id = "pb_scroll_b"
      scrollB.type = .scrollView
      scrollB.layoutStyle.direction = .vertical
      scrollB.layoutStyle.width.dp = 320
      scrollB.layoutStyle.height.dp = 200
      scrollB.scrollVirtualized = true
      scrollB.children = [wrapB]

      var rootB = Aetherux_Protocol_UINode()
      rootB.id = "pb_root_b"
      rootB.type = .stack
      rootB.layoutStyle.direction = .vertical
      rootB.children = [headerB, scrollB]

      var screenB = Aetherux_Protocol_UIScreen()
      screenB.screenID = "pb_screen_b"
      screenB.root = rootB
      let payloadB = TestLinker.link(screenB)

      let storeB = StateStore()
      let prebuiltB = try XCTUnwrap(
        FlatScreenView.prebuildLayout(
          payload: payloadB,
          stateStore: storeB,
          widthPx: 320,
          route: "pb_route_b"
        )
      )
      XCTAssertFalse(prebuiltB.rootScrollMount)
      XCTAssertNotNil(prebuiltB.flatScene)
      XCTAssertEqual(prebuiltB.scrollMounts.count, 1)

      let viewB = FlatScreenView(
        frame: CGRect(x: 0, y: 0, width: 320, height: 280),
        stateStore: storeB
      )
      defer { viewB.release() }
      viewB.consumePrebuiltLayout(prebuiltB)
      viewB.layoutIfNeeded()

      XCTAssertTrue(viewB.showingFlat)
      let rvB = try XCTUnwrap(viewB.flatHostForTest?.mountView(0) as? FlatScrollView)
      XCTAssertGreaterThan(rvB.boundFlatViews.count, 0)
      XCTAssertGreaterThan(rvB.listState.flat.memoHits, 0)
      XCTAssertEqual(
        rvB.listState.flat.sceneBuilds,
        0,
        "Prebuilt hybrid scroll mount should hit prebuilt memos with 0 main-thread sceneBuilds"
      )
    }

    func testFlatScreenViewSpeculativeWidthCachePrebuildsBeforeMeasure() throws {
      let savedFlag = PerfFlags.flatCanvasLists
      PerfFlags.flatCanvasLists = true
      FlatScreenView.clearRememberedMeasuredWidthsForTest()
      defer {
        PerfFlags.flatCanvasLists = savedFlag
        FlatScreenView.clearRememberedMeasuredWidthsForTest()
      }

      var txt = Aetherux_Protocol_UINode()
      txt.id = "spec_txt"
      txt.type = .text
      txt.textValue = "Speculative Width"

      var root = Aetherux_Protocol_UINode()
      root.id = "spec_root"
      root.type = .box
      root.layoutStyle.padding.top.dp = 10
      root.layoutStyle.padding.bottom.dp = 10
      root.children = [txt]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "spec_screen"
      screen.root = root
      let payload = TestLinker.link(screen)

      // First mount at 360px records the measured width under both root id and route.
      let view1 = FlatScreenView(
        frame: CGRect(x: 0, y: 0, width: 360, height: 640),
        stateStore: StateStore()
      )
      defer { view1.release() }
      view1.setLayout(route: "speculative_route", layoutBytes: payload)
      view1.layoutIfNeeded()
      XCTAssertTrue(view1.showingFlat)
      XCTAssertEqual(FlatScreenView.rememberedMeasuredWidth(forKey: "spec_root"), 360)
      XCTAssertEqual(FlatScreenView.rememberedMeasuredWidth(forKey: "speculative_route"), 360)

      // Second mount starts with zero bounds and prebuildWidthPx == 0, yet prebuilds immediately
      // using the remembered width.
      let view2 = FlatScreenView(frame: .zero, stateStore: StateStore())
      defer { view2.release() }
      view2.setLayout(route: "speculative_route", layoutBytes: payload)
      XCTAssertTrue(
        view2.showingFlat, "Second view should pre-bind flat scene using remembered width")
      XCTAssertEqual(view2.flatScene?.widthPx, 360)
    }
  #endif

  func testFlatCanvasQualifiesDeclinesRootBoundsMoveTrack() throws {
    let savedFlag = PerfFlags.flatCanvasLists
    PerfFlags.flatCanvasLists = true
    defer { PerfFlags.flatCanvasLists = savedFlag }

    func makeScrollWithTrack(origin: Aetherux_Protocol_BoundsOrigin) -> Aetherux_Protocol_UIScreen {
      var track = Aetherux_Protocol_AnimationTrack()
      track.property = .animatedPropertyBoundsY
      track.boundsOrigin = origin
      track.transitionOnChange = true
      track.durationMs = 200

      var row = Aetherux_Protocol_UINode()
      row.id = "anim_row"
      row.type = .box
      row.layoutStyle.height.dp = 44
      row.animation.tracks = [track]

      var wrap = Aetherux_Protocol_UINode()
      wrap.id = "anim_wrap"
      wrap.type = .stack
      wrap.layoutStyle.direction = .vertical
      wrap.children = [row]

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "anim_scroll"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.scrollVirtualized = true
      scroll.children = [wrap]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "anim_screen"
      screen.root = scroll
      return screen
    }

    let stateStore = StateStore()
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }

    try applySerializedLayout(
      bytes: TestLinker.link(makeScrollWithTrack(origin: .root)),
      viewportState: viewport,
      stateStore: stateStore
    )
    let vp1 = viewport.getRawPointerOrZero()
    let row1 = upbFindById(vp: vp1, id: "anim_row")
    XCTAssertTrue(row1.hasRootBoundsMoveTrack(vp: vp1))
    let plan1 = try XCTUnwrap(
      planLazyScroll(
        scroll: upbFindById(vp: vp1, id: "anim_scroll"),
        vp: vp1,
        viewportState: viewport,
        stateStore: stateStore,
        isVirtualized: true,
        isNested: false
      ).plan
    )
    XCTAssertFalse(
      flatCanvasQualifies(plan: plan1, vp: vp1, isVirtualized: true),
      "List containing an item with BOUNDS_ORIGIN_ROOT move track must decline flatCanvasQualifies"
    )

    try applySerializedLayout(
      bytes: TestLinker.link(makeScrollWithTrack(origin: .parent)),
      viewportState: viewport,
      stateStore: stateStore
    )
    let vp2 = viewport.getRawPointerOrZero()
    let row2 = upbFindById(vp: vp2, id: "anim_row")
    XCTAssertFalse(row2.hasRootBoundsMoveTrack(vp: vp2))
    let plan2 = try XCTUnwrap(
      planLazyScroll(
        scroll: upbFindById(vp: vp2, id: "anim_scroll"),
        vp: vp2,
        viewportState: viewport,
        stateStore: stateStore,
        isVirtualized: true,
        isNested: false
      ).plan
    )
    #if canImport(UIKit)
      XCTAssertTrue(flatCanvasQualifies(plan: plan2, vp: vp2, isVirtualized: true))
    #else
      XCTAssertFalse(flatCanvasQualifies(plan: plan2, vp: vp2, isVirtualized: true))
    #endif
  }

  // MARK: - Phase 2 Parity: KeyedEntityListSync, Off-Main State Prep, Eager Scroll Mounts

  private struct SyncRow: Equatable {
    let id: Int
    var label: String
  }

  private struct TransientSyncRow: Equatable {
    let id: Int
    var label: String
    var localTag: Int
  }

  private func makeSync() -> KeyedEntityListSync<SyncRow> {
    KeyedEntityListSync<SyncRow>(
      setId: "set:rows",
      entityType: "row",
      keyOf: { String($0.id) },
      propertiesOf: { ["id": $0.id, "label": $0.label] }
    )
  }

  private func syncRows(_ ids: Int...) -> [SyncRow] {
    ids.map { SyncRow(id: $0, label: "r\($0)") }
  }

  func testKeyedEntityListSyncDiffAndStats() throws {
    // 1. Initial diff from empty emits REPLACE and writes every entity.
    let s1 = makeSync()
    XCTAssertNotNil(s1.diff(syncRows(1, 2)))
    XCTAssertEqual(s1.lastStats.setChange, .replace)
    XCTAssertEqual(s1.lastStats.setKeys, ["row:1", "row:2"])
    XCTAssertEqual(Set(s1.lastStats.writtenProperties.keys), Set(["1", "2"]))
    XCTAssertEqual(s1.lastStats.entitiesDeleted, 0)
    XCTAssertNil(s1.diff(syncRows(1, 2)))

    // 2. Unchanged list produces no delta.
    let s2 = makeSync()
    s2.reset(syncRows(1, 2, 3))
    XCTAssertNil(s2.diff(syncRows(1, 2, 3)))

    // 3. Changed property writes only that property.
    let s3 = makeSync()
    s3.reset(syncRows(1, 2, 3))
    XCTAssertNotNil(
      s3.diff([
        SyncRow(id: 1, label: "r1"),
        SyncRow(id: 2, label: "r2 !!!"),
        SyncRow(id: 3, label: "r3"),
      ])
    )
    XCTAssertEqual(s3.lastStats.setChange, .none)
    XCTAssertEqual(s3.lastStats.writtenProperties, ["2": Set(["label"])])
    XCTAssertEqual(s3.lastStats.entitiesDeleted, 0)

    // 4. Tail append is an ADD of only the new keys.
    let s4 = makeSync()
    s4.reset(syncRows(1, 2))
    _ = s4.diff(syncRows(1, 2, 3, 4))
    XCTAssertEqual(s4.lastStats.setChange, .add)
    XCTAssertEqual(s4.lastStats.setKeys, ["row:3", "row:4"])
    XCTAssertEqual(Set(s4.lastStats.writtenProperties.keys), Set(["3", "4"]))

    // 5. Removal is a REMOVE and deletes the entities.
    let s5 = makeSync()
    s5.reset(syncRows(1, 2, 3, 4))
    _ = s5.diff(syncRows(1, 3, 4))
    XCTAssertEqual(s5.lastStats.setChange, .remove)
    XCTAssertEqual(s5.lastStats.setKeys, ["row:2"])
    XCTAssertEqual(s5.lastStats.entitiesDeleted, 1)
    XCTAssertEqual(s5.lastStats.entitiesWritten, 0)

    // 6. Large removal falls back to REPLACE when that is smaller.
    let s6 = makeSync()
    s6.reset(syncRows(1, 2, 3, 4, 5))
    _ = s6.diff(syncRows(5))
    XCTAssertEqual(s6.lastStats.setChange, .replace)
    XCTAssertEqual(s6.lastStats.setKeys, ["row:5"])
    XCTAssertEqual(s6.lastStats.entitiesDeleted, 4)

    // 7. Reorder is one REPLACE with no entity writes.
    let s7 = makeSync()
    s7.reset(syncRows(1, 2, 3))
    _ = s7.diff(syncRows(1, 3, 2))
    XCTAssertEqual(s7.lastStats.setChange, .replace)
    XCTAssertEqual(s7.lastStats.setKeys, ["row:1", "row:3", "row:2"])
    XCTAssertEqual(s7.lastStats.entitiesWritten, 0)

    // 8. Evicted keys are written in full when they return.
    let s8 = makeSync()
    s8.reset(syncRows(1, 2))
    _ = s8.diff(syncRows(10, 20))
    XCTAssertEqual(s8.lastStats.entitiesDeleted, 2)
    _ = s8.diff(syncRows(1, 2))
    XCTAssertEqual(
      s8.lastStats.writtenProperties,
      ["1": Set(["id", "label"]), "2": Set(["id", "label"])]
    )

    // 9. Clearing removes every entity.
    let s9 = makeSync()
    s9.reset(syncRows(1, 2, 3))
    XCTAssertNotNil(s9.diff([]))
    XCTAssertEqual(s9.lastStats.setChange, .replace)
    XCTAssertEqual(s9.lastStats.entitiesDeleted, 3)
    XCTAssertEqual(s9.size, 0)

    // 10. Encodes a StateDelta with one operation per change (field 3 = 0x1A).
    let s10 = makeSync()
    s10.reset(syncRows(1, 2))
    let bytes = Array(try XCTUnwrap(s10.diff(syncRows(2, 3))))
    var i = 0
    var ops = 0
    while i < bytes.count {
      XCTAssertEqual(bytes[i], 0x1A)
      i += 1
      var len = 0
      var shift = 0
      while true {
        let b = Int(bytes[i])
        i += 1
        len |= (b & 0x7F) << shift
        if (b & 0x80) == 0 { break }
        shift += 7
      }
      i += len
      ops += 1
    }
    XCTAssertEqual(ops, 3)
  }

  func testKeyedEntityListSyncPropertyWriterMatchesMapAndRewindsEmpty() throws {
    let mapSync = makeSync()
    let writerSync = KeyedEntityListSync<SyncRow>(
      setId: "set:rows",
      entityType: "row",
      keyOf: { String($0.id) },
      recordStats: true
    ) { w, item, prev in
      if prev == nil || prev?.id != item.id { w.putInt("id", item.id) }
      if prev == nil || prev?.label != item.label { w.putString("label", item.label) }
    }

    // 1. Initial mount of 1,000 rows (tests >128B and >4KB submessage length backpatching)
    let initial = (1...1000).map { SyncRow(id: $0, label: "row_label_\($0)") }
    let mapMount = mapSync.diff(initial)
    let writerMount = writerSync.diff(initial)
    XCTAssertEqual(writerMount, mapMount)
    XCTAssertEqual(writerSync.lastStats.setChange, .replace)
    XCTAssertEqual(writerSync.lastStats.entitiesWritten, 1000)

    // 2. Partial in-place update (every 10th row, with a >200B string literal)
    let longSuffix = String(repeating: "x", count: 220)
    let updated = initial.enumerated().map { idx, row in
      idx % 10 == 0 ? SyncRow(id: row.id, label: "\(row.label)_\(longSuffix)") : row
    }
    let mapUpdate = mapSync.diff(updated)
    let writerUpdate = writerSync.diff(updated)
    XCTAssertEqual(writerUpdate, mapUpdate)
    XCTAssertEqual(writerSync.lastStats.setChange, .none)
    XCTAssertEqual(writerSync.lastStats.entitiesWritten, 100)

    // 3. Full replacement (1,000 new rows + 1,000 evicted rows)
    let replaced = (1001...2000).map { SyncRow(id: $0, label: "row_label_\($0)") }
    let mapReplace = mapSync.diff(replaced)
    let writerReplace = writerSync.diff(replaced)
    XCTAssertEqual(writerReplace, mapReplace)
    XCTAssertEqual(writerSync.lastStats.setChange, .replace)
    XCTAssertEqual(writerSync.lastStats.entitiesWritten, 1000)
    XCTAssertEqual(writerSync.lastStats.entitiesDeleted, 1000)

    // 4. Same-size list where early items mutated and a middle key diverged
    let midDiverged = replaced.enumerated().map { idx, row -> SyncRow in
      switch idx {
      case 0: return SyncRow(id: row.id, label: "mutated_before_divergence")
      case 500: return SyncRow(id: 9999, label: "inserted_key")
      default: return row
      }
    }
    let mapDiverged = mapSync.diff(midDiverged)
    let writerDiverged = writerSync.diff(midDiverged)
    XCTAssertEqual(writerDiverged, mapDiverged)
    XCTAssertEqual(writerSync.lastStats.setChange, .replace)
    XCTAssertEqual(writerSync.lastStats.entitiesWritten, 2)
    XCTAssertEqual(writerSync.lastStats.entitiesDeleted, 1)
    XCTAssertEqual(
      writerSync.lastStats.writtenProperties,
      ["1001": Set(["label"]), "9999": Set(["id", "label"])]
    )

    // 5. PropertyWriter rewinds operation when no persisted properties were written.
    let transientSync = KeyedEntityListSync<TransientSyncRow>(
      setId: "set:rows",
      entityType: "row",
      keyOf: { String($0.id) },
      recordStats: true
    ) { w, item, prev in
      if prev == nil || prev?.id != item.id { w.putInt("id", item.id) }
      if prev == nil || prev?.label != item.label { w.putString("label", item.label) }
    }
    transientSync.reset([
      TransientSyncRow(id: 1, label: "a", localTag: 0),
      TransientSyncRow(id: 2, label: "b", localTag: 0),
    ])
    XCTAssertNil(
      transientSync.diff([
        TransientSyncRow(id: 1, label: "a", localTag: 99),
        TransientSyncRow(id: 2, label: "b", localTag: 0),
      ])
    )
    XCTAssertEqual(transientSync.lastStats.entitiesWritten, 0)
    XCTAssertTrue(transientSync.lastStats.writtenProperties.isEmpty)
  }

  #if canImport(UIKit)
    func testEagerNonVirtualizedScrollMountAndBackgroundSubmitStateUpdate() throws {
      let savedFlag = PerfFlags.flatCanvasLists
      PerfFlags.flatCanvasLists = true
      defer { PerfFlags.flatCanvasLists = savedFlag }

      var labelExpr = Google_Api_Expr_V1alpha1_Expr()
      labelExpr.identExpr.name = "row.label"
      var labelBind = Aetherux_Protocol_StateBinding()
      labelBind.key = "value"
      labelBind.ast = labelExpr

      var txt = Aetherux_Protocol_UINode()
      txt.id = "eager_row_txt"
      txt.type = .text
      txt.textValue = ""
      txt.stateBindings = [labelBind]

      var rowTpl = Aetherux_Protocol_UINode()
      rowTpl.id = "eager_row_tpl"
      rowTpl.type = .box
      rowTpl.layoutStyle.height.dp = 40
      rowTpl.children = [txt]

      var keyExpr = Google_Api_Expr_V1alpha1_Expr()
      keyExpr.identExpr.name = "row.id"

      var each = Aetherux_Protocol_UINode()
      each.id = "eager_each"
      each.type = .each
      each.layoutStyle.direction = .vertical
      each.repeater.itemsStateKey = "set:rows"
      each.repeater.itemVariableName = "row"
      each.repeater.key = keyExpr
      each.children = [rowTpl]

      var wrap = Aetherux_Protocol_UINode()
      wrap.id = "eager_wrap"
      wrap.type = .stack
      wrap.layoutStyle.direction = .vertical
      wrap.children = [each]

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "eager_scroll"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.layoutStyle.width.percentage = 100
      scroll.layoutStyle.height.percentage = 100
      scroll.scrollVirtualized = false
      scroll.children = [wrap]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "eager_screen"
      screen.root = scroll
      let payload = TestLinker.link(screen)

      let stateStore = StateStore()
      let syncer = KeyedEntityListSync<SyncRow>(
        setId: "set:rows",
        entityType: "row",
        keyOf: { String($0.id) }
      ) { w, item, prev in
        if prev == nil || prev?.id != item.id { w.putString("id", String(item.id)) }
        if prev == nil || prev?.label != item.label { w.putString("label", item.label) }
      }
      let initialRows = (1...20).map { SyncRow(id: $0, label: "Row \($0)") }
      XCTAssertTrue(syncer.sync(store: stateStore, items: initialRows))

      let screenView = FlatScreenView(
        frame: CGRect(x: 0, y: 0, width: 320, height: 240),
        stateStore: stateStore
      )
      defer { screenView.release() }
      screenView.setLayout(route: "eager_route", layoutBytes: payload)
      screenView.layoutIfNeeded()

      XCTAssertTrue(
        screenView.showingFlat,
        "Non-virtualized scroll view with repeater must qualify for flat direct mount (R5)"
      )
      let rv = try XCTUnwrap(screenView.rootScrollMountForTest)
      XCTAssertTrue(rv.isEagerNonVirtualized)
      XCTAssertEqual(rv.plan?.size, 20)
      // Eager scroll mount measures all 20 rows up front (20 * 40 = 800pt).
      XCTAssertEqual(rv.contentSize.height, 800, accuracy: 1.0)

      // Exercise R3 (`submitStateUpdate`) + R4 (`KeyedEntityListSync`) off-main-thread preparation.
      let exp = expectation(description: "submitStateUpdate completed on main")
      let appendedRows = (1...25).map {
        SyncRow(id: $0, label: $0 == 1 ? "Row 1 Updated" : "Row \($0)")
      }
      screenView.submitStateUpdate(
        expectLargeBuild: true,
        mutation: { vpState, store in
          _ = syncer.sync(store: store, items: appendedRows)
          return vpState.applyChangedKeysFast(["set:rows", "row:1"])
        },
        completion: {
          exp.fulfill()
        }
      )
      wait(for: [exp], timeout: 5.0)
      screenView.layoutIfNeeded()

      XCTAssertEqual(rv.plan?.size, 25)
      XCTAssertEqual(rv.contentSize.height, 1000, accuracy: 1.0)
    }
  #endif

  // MARK: - Phase 3 Parity: NativeReaper & TableBench 6-Scenario Suite

  private final class FlagBox: @unchecked Sendable {
    let lock = NSLock()
    var value = false
  }

  @MainActor
  func testNativeReaperOffMainThreadReleaseAndHoldDrain() throws {
    XCTAssertTrue(NativeReaper.drain())
    let before = NativeReaper.releasedCount()

    let hold = NativeReaper.holdForTest()
    let customRan = FlagBox()
    NativeReaper.release {
      customRan.lock.lock()
      customRan.value = true
      customRan.lock.unlock()
    }
    // While parked by `hold`, the queued free must not have executed yet.
    XCTAssertEqual(NativeReaper.releasedCount(), before)
    XCTAssertFalse(customRan.value)
    hold.signal()

    XCTAssertTrue(NativeReaper.drain())
    XCTAssertTrue(customRan.value)
    XCTAssertEqual(NativeReaper.releasedCount(), before + 1)

    #if canImport(UIKit)
      // Verify `FlatScreenView` and `FlatScrollView` batch-release native scenes via `NativeReaper`.
      let savedFlat = PerfFlags.flatCanvasLists
      let savedFastText = PerfFlags.fastText
      PerfFlags.flatCanvasLists = true
      PerfFlags.fastText = true
      defer {
        PerfFlags.flatCanvasLists = savedFlat
        PerfFlags.fastText = savedFastText
      }

      var children: [Aetherux_Protocol_UINode] = []
      for i in 0..<8 {
        var txt = Aetherux_Protocol_UINode()
        txt.id = "reaper_txt_\(i)"
        txt.type = .text
        txt.textValue = "Reaper Item \(i)"
        var row = Aetherux_Protocol_UINode()
        row.id = "reaper_item_\(i)"
        row.type = .box
        row.layoutStyle.height.dp = 48
        row.children = [txt]
        children.append(row)
      }
      var stack = Aetherux_Protocol_UINode()
      stack.id = "reaper_stack"
      stack.type = .stack
      stack.layoutStyle.direction = .vertical
      stack.children = children

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "reaper_scroll"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.layoutStyle.width.percentage = 100
      scroll.layoutStyle.height.percentage = 100
      scroll.scrollVirtualized = true
      scroll.children = [stack]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "reaper_screen"
      screen.root = scroll
      let payload = TestLinker.link(screen)

      let screenView = FlatScreenView(frame: CGRect(x: 0, y: 0, width: 320, height: 240))
      screenView.setLayout(route: "reaper_route", layoutBytes: payload)
      screenView.layoutIfNeeded()
      XCTAssertTrue(screenView.showingFlat)
      XCTAssertTrue(NativeReaper.drain())

      let beforeRelease = NativeReaper.releasedCount()
      let releaseHold = NativeReaper.holdForTest()
      screenView.release()
      // `screenView.release()` returns on the main thread before `NativeReaper` runs the batch free.
      XCTAssertEqual(NativeReaper.releasedCount(), beforeRelease)
      releaseHold.signal()
      XCTAssertTrue(NativeReaper.drain())
      XCTAssertGreaterThan(NativeReaper.releasedCount(), beforeRelease)
    #endif
  }

  #if canImport(UIKit)
    private func buildTableBenchPayload(lazy: Bool) -> Data {
      var idBind = Aetherux_Protocol_StateBinding()
      idBind.key = "value"
      var idExpr = Google_Api_Expr_V1alpha1_Expr()
      idExpr.identExpr.name = "row.id"
      idBind.ast = idExpr

      var labelBind = Aetherux_Protocol_StateBinding()
      labelBind.key = "value"
      var labelExpr = Google_Api_Expr_V1alpha1_Expr()
      labelExpr.identExpr.name = "row.label"
      labelBind.ast = labelExpr

      var idText = Aetherux_Protocol_UINode()
      idText.type = .text
      idText.stateBindings = [idBind]
      idText.layoutStyle.textStyle.fontSize.dp = 13
      idText.layoutStyle.textStyle.color.argb = 0xFF64_748B

      var idBox = Aetherux_Protocol_UINode()
      idBox.type = .box
      idBox.layoutStyle.width.dp = 48
      idBox.layoutStyle.height.dp = 28
      idBox.children = [idText]

      var labelText = Aetherux_Protocol_UINode()
      labelText.type = .text
      labelText.stateBindings = [labelBind]
      labelText.layoutStyle.textStyle.fontSize.dp = 13
      labelText.layoutStyle.textStyle.color.argb = 0xFF0F_172A

      var labelBox = Aetherux_Protocol_UINode()
      labelBox.type = .box
      labelBox.layoutStyle.flexGrow = 1
      labelBox.layoutStyle.flexShrink = 1
      labelBox.layoutStyle.height.dp = 28
      labelBox.children = [labelText]

      var eqExpr = Google_Api_Expr_V1alpha1_Expr()
      eqExpr.callExpr.function = "_==_"
      var selExpr = Google_Api_Expr_V1alpha1_Expr()
      selExpr.identExpr.name = "selected_id"
      eqExpr.callExpr.args = [idExpr, selExpr]

      var condExpr = Google_Api_Expr_V1alpha1_Expr()
      condExpr.callExpr.function = "_?_:_"
      var selColor = Google_Api_Expr_V1alpha1_Expr()
      selColor.constExpr.stringValue = "#FEE2E2"
      var clearColor = Google_Api_Expr_V1alpha1_Expr()
      clearColor.constExpr.stringValue = "#00000000"
      condExpr.callExpr.args = [eqExpr, selColor, clearColor]

      var bgOverride = Aetherux_Protocol_StyleOverride()
      bgOverride.field = .background
      bgOverride.value = condExpr

      var rowTpl = Aetherux_Protocol_UINode()
      rowTpl.id = "node_0"
      rowTpl.type = .stack
      rowTpl.layoutStyle.direction = .horizontal
      rowTpl.layoutStyle.width.dp = 288
      rowTpl.layoutStyle.height.dp = 28
      rowTpl.styleOverrides = [bgOverride]
      rowTpl.children = [idBox, labelBox]

      var each = Aetherux_Protocol_UINode()
      each.id = "tb_each"
      each.type = .each
      each.layoutStyle.direction = .vertical
      each.repeater.itemsStateKey = "set:rows"
      each.repeater.itemVariableName = "row"
      each.repeater.key = idExpr
      each.children = [rowTpl]

      var scroll = Aetherux_Protocol_UINode()
      scroll.id = "tb_scroll"
      scroll.type = .scrollView
      scroll.layoutStyle.direction = .vertical
      scroll.layoutStyle.width.dp = 288
      scroll.layoutStyle.height.dp = 224
      scroll.scrollVirtualized = lazy
      scroll.children = [each]

      var headerBind = Aetherux_Protocol_StateBinding()
      headerBind.key = "value"
      var headerExpr = Google_Api_Expr_V1alpha1_Expr()
      headerExpr.identExpr.name = "header_text"
      headerBind.ast = headerExpr

      var headerText = Aetherux_Protocol_UINode()
      headerText.id = "tb_header_text"
      headerText.type = .text
      headerText.stateBindings = [headerBind]
      headerText.layoutStyle.textStyle.fontSize.dp = 14
      headerText.layoutStyle.textStyle.color.argb = 0xFFF8_FAFC

      var headerBox = Aetherux_Protocol_UINode()
      headerBox.id = "tb_header"
      headerBox.type = .box
      headerBox.layoutStyle.width.dp = 288
      headerBox.layoutStyle.height.dp = 28
      headerBox.layoutStyle.backgroundColor.argb = 0xFF1E_293B
      headerBox.children = [headerText]

      var root = Aetherux_Protocol_UINode()
      root.id = "tb_root"
      root.type = .stack
      root.layoutStyle.direction = .vertical
      root.layoutStyle.width.dp = 288
      root.children = [headerBox, scroll]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "table_bench_test_\(lazy)"
      screen.root = root
      var initHeader = Aetherux_Protocol_LiteralValue()
      initHeader.stringValue = "20 rows"
      screen.initialState["header_text"] = initHeader
      var initSel = Aetherux_Protocol_LiteralValue()
      initSel.stringValue = "0"
      screen.initialState["selected_id"] = initSel
      return TestLinker.link(screen)
    }

    @MainActor
    func testTableBenchFlatScreenViewSixScenariosLazyAndEager() throws {
      let savedFlat = PerfFlags.flatCanvasLists
      let savedFastText = PerfFlags.fastText
      let savedBg = PerfFlags.backgroundSceneBuild
      let savedWindow = PerfFlags.repeaterWindow
      PerfFlags.flatCanvasLists = true
      PerfFlags.fastText = true
      PerfFlags.backgroundSceneBuild = true
      defer {
        PerfFlags.flatCanvasLists = savedFlat
        PerfFlags.fastText = savedFastText
        PerfFlags.backgroundSceneBuild = savedBg
        PerfFlags.repeaterWindow = savedWindow
      }

      for lazy in [true, false] {
        PerfFlags.repeaterWindow = lazy ? PerfFlags.defaultRepeaterWindow : 0
        let payload = buildTableBenchPayload(lazy: lazy)
        let stateStore = StateStore()
        let syncer = KeyedEntityListSync<SyncRow>(
          setId: "set:rows",
          entityType: "row",
          keyOf: { String($0.id) }
        ) { w, item, prev in
          if prev == nil || prev?.id != item.id { w.putString("id", String(item.id)) }
          if prev == nil || prev?.label != item.label { w.putString("label", item.label) }
        }

        var rows = (1...20).map { SyncRow(id: $0, label: "Row \($0)") }
        XCTAssertTrue(syncer.sync(store: stateStore, items: rows))
        XCTAssertEqual(syncer.lastStats.setChange, .replace)
        XCTAssertEqual(syncer.lastStats.entitiesWritten, 20)
        XCTAssertEqual(syncer.lastStats.entitiesDeleted, 0)

        let screenView = FlatScreenView(
          frame: CGRect(x: 0, y: 0, width: 288, height: 320),
          stateStore: stateStore
        )
        screenView.setLayout(route: "tb_\(lazy)", layoutBytes: payload)
        screenView.layoutIfNeeded()
        XCTAssertTrue(screenView.showingFlat, "TableBench (lazy=\(lazy)) must render flat")

        func runUpdate(
          expectLarge: Bool = !lazy,
          _ block: @escaping @Sendable (AetherHostState, StateStore) -> [Int64]
        ) {
          let exp = expectation(description: "update lazy=\(lazy)")
          screenView.submitStateUpdate(
            expectLargeBuild: expectLarge,
            mutation: block,
            completion: { exp.fulfill() }
          )
          wait(for: [exp], timeout: 5.0)
          screenView.layoutIfNeeded()
        }

        // S1: selectRow
        runUpdate { vs, store in
          vs.applyStateString(key: "selected_id", value: "3", stateStore: store)
        }
        XCTAssertTrue(screenView.showingFlat)

        // S2: updateEvery10th
        for idx in stride(from: 0, to: rows.count, by: 10) {
          rows[idx].label += " !!!"
        }
        let snapS2 = rows
        runUpdate { vs, store in
          _ = syncer.sync(store: store, items: snapS2)
          return vs.applyChangedKeysFast(["set:rows"])
        }
        XCTAssertEqual(syncer.lastStats.setChange, .none)
        XCTAssertEqual(syncer.lastStats.entitiesWritten, 2)
        XCTAssertEqual(syncer.lastStats.entitiesDeleted, 0)

        // S3: swapRows
        rows.swapAt(1, 18)
        let snapS3 = rows
        runUpdate { vs, store in
          _ = syncer.sync(store: store, items: snapS3)
          return vs.applyChangedKeysFast(["set:rows"])
        }
        XCTAssertEqual(syncer.lastStats.setChange, .replace)
        XCTAssertEqual(syncer.lastStats.entitiesWritten, 0)
        XCTAssertEqual(syncer.lastStats.entitiesDeleted, 0)

        // S4: removeRow
        rows.remove(at: 2)
        let snapS4 = rows
        runUpdate { vs, store in
          _ = syncer.sync(store: store, items: snapS4)
          return vs.applyChangedKeysFast(["set:rows"])
        }
        XCTAssertEqual(syncer.lastStats.setChange, .remove)
        XCTAssertEqual(syncer.lastStats.entitiesWritten, 0)
        XCTAssertEqual(syncer.lastStats.entitiesDeleted, 1)

        // S5: appendRows
        let appended = (21...25).map { SyncRow(id: $0, label: "Row \($0)") }
        rows.append(contentsOf: appended)
        let snapS5 = rows
        runUpdate { vs, store in
          _ = syncer.sync(store: store, items: snapS5)
          return vs.applyChangedKeysFast(["set:rows"])
        }
        XCTAssertEqual(syncer.lastStats.setChange, .add)
        XCTAssertEqual(syncer.lastStats.entitiesWritten, 5)
        XCTAssertEqual(syncer.lastStats.entitiesDeleted, 0)

        // S6: replaceAll
        rows = (101...120).map { SyncRow(id: $0, label: "New Row \($0)") }
        let snapS6 = rows
        runUpdate { vs, store in
          _ = syncer.sync(store: store, items: snapS6)
          return vs.applyChangedKeysFast(["set:rows"])
        }
        XCTAssertEqual(syncer.lastStats.setChange, .replace)
        XCTAssertEqual(syncer.lastStats.entitiesWritten, 20)
        XCTAssertEqual(syncer.lastStats.entitiesDeleted, 24)
        XCTAssertTrue(screenView.showingFlat)
        screenView.release()
      }
      XCTAssertTrue(NativeReaper.drain())
    }

    // MARK: - Phase 4 Parity: Warm In-Place Hybrid Mounts & Intrinsic Control Promotion

    func testFlatHostOnRecycledKeepsHybridMountsAttachedInPlace() throws {
      let savedFastText = PerfFlags.fastText
      PerfFlags.fastText = true
      defer { PerfFlags.fastText = savedFastText }

      func makeRow(id: String, label: String, leadingPadDp: Float) -> Aetherux_Protocol_UINode {
        var cb = Aetherux_Protocol_UINode()
        cb.id = "\(id)_cb"
        cb.type = .checkbox

        var txt = Aetherux_Protocol_UINode()
        txt.id = "\(id)_txt"
        txt.type = .text
        txt.textValue = label
        txt.layoutStyle.textStyle.fontSize.dp = 14

        var row = Aetherux_Protocol_UINode()
        row.id = id
        row.type = .stack
        row.layoutStyle.direction = .horizontal
        row.layoutStyle.padding.left.dp = leadingPadDp
        row.layoutStyle.gap.dp = 8
        row.children = [cb, txt]
        return row
      }

      var root = Aetherux_Protocol_UINode()
      root.id = "warm_root"
      root.type = .stack
      root.layoutStyle.direction = .vertical
      root.children = [
        makeRow(id: "row0", label: "First Todo", leadingPadDp: 8),
        makeRow(id: "row1", label: "Second Todo", leadingPadDp: 24),
      ]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "warm_hybrid_screen"
      screen.root = root

      let stateStore = StateStore()
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )

      let vp = viewport.getRawPointerOrZero()
      let row0Node = upbFindById(vp: vp, id: "row0")
      let row1Node = upbFindById(vp: vp, id: "row1")

      let params0 = FlatSceneParams(vp: vp, item: row0Node.handle, widthPx: 320)
      let params1 = FlatSceneParams(vp: vp, item: row1Node.handle, widthPx: 320)
      let scene0 = try XCTUnwrap(params0.build().scene)
      let scene1 = try XCTUnwrap(params1.build().scene)
      XCTAssertEqual(scene0.hybridMountCount, 1)
      XCTAssertEqual(scene1.hybridMountCount, 1)

      let pool = FlatHybridViewPool()
      let env = FlatActionEnv(viewportState: viewport, stateStore: stateStore)
      let host = FlatHostView(env: env, hybridPool: pool, useDirectHybridRender: true)
      host.bind(scene: scene0, params: params0)
      host.frame = CGRect(
        x: 0, y: 0, width: CGFloat(scene0.widthPx), height: CGFloat(scene0.heightPx))
      host.layoutIfNeeded()

      let mountView0 = try XCTUnwrap(host.mountView(0))
      XCTAssertEqual(pool.createdCount, 1)
      XCTAssertEqual(pool.pooledCount, 0)
      XCTAssertTrue(mountView0.superview === host)
      XCTAssertEqual(mountView0.frame.minX, 8, accuracy: 0.5)
      XCTAssertEqual(mountView0.frame.width, 24, accuracy: 0.5)
      XCTAssertEqual(mountView0.frame.height, 24, accuracy: 0.5)

      // Recycling keeps the hybrid child view attached in place without returning it to `pool`.
      host.onRecycled()
      XCTAssertNil(host.scene)
      XCTAssertNil(host.params)
      XCTAssertEqual(host.mountCount, 1)
      XCTAssertEqual(pool.pooledCount, 0)
      XCTAssertTrue(mountView0.superview === host)

      // Rebinding to `row1` (which shifts the mount X from 8 -> 24 with the same 24x24 size) updates
      // the frame in place without detaching or creating a second `UIHostingController`.
      host.bind(scene: scene1, params: params1)
      XCTAssertTrue(host.mountView(0) === mountView0)
      XCTAssertTrue(mountView0.superview === host)
      XCTAssertEqual(pool.createdCount, 1)
      XCTAssertEqual(pool.pooledCount, 0)
      XCTAssertEqual(mountView0.frame.minX, 24, accuracy: 0.5)
      XCTAssertEqual(mountView0.frame.width, 24, accuracy: 0.5)
      XCTAssertEqual(mountView0.frame.height, 24, accuracy: 0.5)

      // Full `unbind()` detaches the mount and returns it to `pool`.
      host.unbind()
      XCTAssertEqual(host.mountCount, 0)
      XCTAssertNil(mountView0.superview)
      XCTAssertEqual(pool.pooledCount, 1)
      pool.releaseAll()
      XCTAssertEqual(pool.pooledCount, 0)
    }
  #endif

  func testIntrinsicSizedControlsPromoteToFlatHybridAndFourLeafCap() throws {
    let savedFastText = PerfFlags.fastText
    PerfFlags.fastText = true
    defer { PerfFlags.fastText = savedFastText }

    // Unsized Checkbox (24x24), RadioButton (24x24), Switch (52x32), and width-only Input (120x34,
    // the core's iOS rounded-border metric, `LayoutPlatform::Ios`):
    // 4 hybrid leaves in one row (`FLAT_MAX_HYBRID_LEAVES == 4`).
    var cb = Aetherux_Protocol_UINode()
    cb.id = "intr_cb"
    cb.type = .checkbox

    var rb = Aetherux_Protocol_UINode()
    rb.id = "intr_rb"
    rb.type = .radioButton

    var sw = Aetherux_Protocol_UINode()
    sw.id = "intr_sw"
    sw.type = .switch

    var inp = Aetherux_Protocol_UINode()
    inp.id = "intr_input"
    inp.type = .input
    inp.layoutStyle.width.dp = 120

    var row4 = Aetherux_Protocol_UINode()
    row4.id = "intr_row4"
    row4.type = .stack
    row4.layoutStyle.direction = .horizontal
    row4.layoutStyle.alignItems = .center
    row4.layoutStyle.gap.dp = 4
    row4.children = [cb, rb, sw, inp]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "intr_screen"
    screen.root = row4

    let stateStore = StateStore()
    // As `FlatScreenView` publishes it, so the macOS run uses the same metric.
    stateStore.setState(key: "sys.platform", value: "ios")
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let rowNode = upbFindById(vp: vp, id: "intr_row4")
    XCTAssertEqual(c_upb_tree_subtree_flat_mode(vp, rowNode.handle), FLAT_MODE_HYBRID)

    let params = FlatSceneParams(vp: vp, item: rowNode.handle, widthPx: 360)
    let scene = try XCTUnwrap(params.build().scene)
    XCTAssertEqual(scene.hybridMountCount, 4)
    XCTAssertEqual(scene.mountWidth(0), 24, accuracy: 0.5)
    XCTAssertEqual(scene.mountHeight(0), 24, accuracy: 0.5)
    XCTAssertEqual(scene.mountWidth(1), 24, accuracy: 0.5)
    XCTAssertEqual(scene.mountHeight(1), 24, accuracy: 0.5)
    XCTAssertEqual(scene.mountWidth(2), 52, accuracy: 0.5)
    XCTAssertEqual(scene.mountHeight(2), 32, accuracy: 0.5)
    XCTAssertEqual(scene.mountWidth(3), 120, accuracy: 0.5)
    XCTAssertEqual(scene.mountHeight(3), 34, accuracy: 0.5)
  }

  func testFlatScenePrefetcherDecodesNulUrlsAndFiltersRemoteSchemes() throws {
    let raw = Array("\0https://example.com/a.png\0\0asset://logo.png\0/rel/b.png\0".utf8)
    let decoded = raw.withUnsafeBufferPointer { FlatScenePrefetcher.decodeNulUrls($0) }
    XCTAssertEqual(decoded, ["https://example.com/a.png", "asset://logo.png", "/rel/b.png"])
    let empty = [UInt8]().withUnsafeBufferPointer { FlatScenePrefetcher.decodeNulUrls($0) }
    XCTAssertTrue(empty.isEmpty)

    XCTAssertTrue(FlatScenePrefetcher.isPrefetchableRemoteUrl("https://example.com/a.png"))
    XCTAssertTrue(FlatScenePrefetcher.isPrefetchableRemoteUrl("http://example.com/a.png"))
    XCTAssertTrue(FlatScenePrefetcher.isPrefetchableRemoteUrl("/images/a.png"))
    XCTAssertFalse(FlatScenePrefetcher.isPrefetchableRemoteUrl("//cdn.example.com/a.png"))
    XCTAssertFalse(FlatScenePrefetcher.isPrefetchableRemoteUrl("asset://logo.png"))
    XCTAssertFalse(FlatScenePrefetcher.isPrefetchableRemoteUrl("data:image/png;base64,AA"))
    XCTAssertFalse(FlatScenePrefetcher.isPrefetchableRemoteUrl(""))
    XCTAssertFalse(FlatScenePrefetcher.isPrefetchableRemoteUrl("https://example.com/a\0b.png"))

    #if canImport(UIKit)
      var imgA = Aetherux_Protocol_UINode()
      imgA.id = "img_a"
      imgA.type = .image
      imgA.url = "https://example.com/a.png"
      imgA.layoutStyle.width.dp = 24
      imgA.layoutStyle.height.dp = 24

      var imgB = Aetherux_Protocol_UINode()
      imgB.id = "img_b"
      imgB.type = .image
      imgB.url = "https://example.com/b.png"
      imgB.layoutStyle.width.dp = 24
      imgB.layoutStyle.height.dp = 24

      var imgDup = Aetherux_Protocol_UINode()
      imgDup.id = "img_dup"
      imgDup.type = .image
      imgDup.url = "https://example.com/a.png"
      imgDup.layoutStyle.width.dp = 24
      imgDup.layoutStyle.height.dp = 24

      var row = Aetherux_Protocol_UINode()
      row.id = "img_row"
      row.type = .stack
      row.layoutStyle.direction = .horizontal
      row.children = [imgA, imgDup, imgB]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "img_prefetch_screen"
      screen.root = row

      let stateStore = StateStore()
      let viewport = AetherHostState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )
      let vp = viewport.getRawPointerOrZero()
      let rowNode = upbFindById(vp: vp, id: "img_row")
      let scene = try XCTUnwrap(FlatSceneParams(vp: vp, item: rowNode.handle, widthPx: 200).build().scene)
      var urls: [String] = []
      FlatImageLoader.collectSceneImageUrls(scene: scene, into: &urls)
      XCTAssertEqual(urls, ["https://example.com/a.png", "https://example.com/b.png"])
      var capped: [String] = []
      FlatImageLoader.collectSceneImageUrls(scene: scene, into: &capped, limit: 1)
      XCTAssertEqual(capped, ["https://example.com/a.png"])
    #endif
  }
}
