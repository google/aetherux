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

@MainActor
final class FastTextParityTest: XCTestCase {

  override func setUp() {
    super.setUp()
    PerfFlags.fastText = true
    PerfFlags.fastTextFontFallback = true
    PerfFlags.precomputedTreeAndAbi = true
    PerfFlags.androidNativeTextParity = false
    FastTextDiagnostics.platformFallbacks = 0
  }

  override func tearDown() {
    PerfFlags.fastText = true
    PerfFlags.fastTextFontFallback = true
    PerfFlags.precomputedTreeAndAbi = true
    PerfFlags.androidNativeTextParity = false
    super.tearDown()
  }

  func testFastTextFontRegistryInitializesAndShapesRuns() throws {
    FastTextFontRegistry.ensureInitialized()
    XCTAssertTrue(FastTextFontRegistry.isInitialized)

    var textNode = Aetherux_Protocol_UINode()
    textNode.id = "ft_hello"
    textNode.type = .text
    textNode.textValue = "Hello FastText 你好 🌍"
    textNode.layoutStyle.textStyle.fontSize.dp = 16
    textNode.layoutStyle.textStyle.fontWeight = 600

    var screen = Aetherux_Protocol_UIScreen()
    screen.root = textNode

    let stateStore = StateStore()
    let viewport = UiViewportState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let root = upbRoot(vp: vp)
    let (typoLo, typoHi) = root.packedTypography(vp: vp)
    let state = FastTextState(
      vp: vp,
      handle: root.handle,
      revision: c_upb_tree_revision(vp),
      typoLo: typoLo,
      typoHi: typoHi,
      maxLines: Int32.max,
      letterSpacingSp: .nan,
      isRtl: false,
      viewportState: viewport
    )

    let packed = state.measure(minWidthPx: 0, maxWidthPx: 320)
    let w = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
    let h = Int((UInt64(bitPattern: packed) >> 32) & 0xFFFF)
    XCTAssertGreaterThan(w, 40)
    XCTAssertGreaterThan(h, 12)
    XCTAssertFalse(state.usePlatformFallback)
    XCTAssertEqual(FastTextDiagnostics.platformFallbacks, 0)

    let bytes = drawInTestBitmapContext(width: max(w, 1), height: max(h, 1)) { ctx in
      state.draw(in: ctx)
    }
    XCTAssertFalse(bytes.isEmpty)
  }

  func testFastTextDrawsPillsAndLineStyles() throws {
    FastTextFontRegistry.ensureInitialized()

    var run0 = Aetherux_Protocol_StyledRun()
    run0.startIndex = 0
    run0.length = 4
    run0.monospace = true
    run0.semanticTag = .code

    var run1 = Aetherux_Protocol_StyledRun()
    run1.startIndex = 5
    run1.length = 4
    run1.semanticTag = .mark
    run1.underline = "solid"
    run1.decorationStyle = .wavy

    var run2 = Aetherux_Protocol_StyledRun()
    run2.startIndex = 10
    run2.length = 6
    run2.strikethrough = true
    run2.decorationStyle = .dashed
    run2.backgroundColor = 0xFFFF_E0E0
    run2.backgroundRadius = 4

    var textNode = Aetherux_Protocol_UINode()
    textNode.id = "ft_styled"
    textNode.type = .text
    textNode.textValue = "code mark dashed"
    textNode.styledRuns = [run0, run1, run2]
    textNode.layoutStyle.textStyle.fontSize.dp = 16

    var screen = Aetherux_Protocol_UIScreen()
    screen.root = textNode

    let stateStore = StateStore()
    let viewport = UiViewportState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let root = upbRoot(vp: vp)
    XCTAssertFalse(
      isRichText(node: root, vp: vp, onFastText: true),
      "FastText handles code/mark pills, rounded backgrounds, and wavy/dashed lines without falling back to RichText"
    )

    let (typoLo, typoHi) = root.packedTypography(vp: vp)
    let state = FastTextState(
      vp: vp,
      handle: root.handle,
      revision: c_upb_tree_revision(vp),
      typoLo: typoLo,
      typoHi: typoHi,
      maxLines: Int32.max,
      letterSpacingSp: .nan,
      isRtl: false,
      viewportState: viewport
    )
    let packed = state.measure(minWidthPx: 0, maxWidthPx: 300)
    let w = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
    let h = Int((UInt64(bitPattern: packed) >> 32) & 0xFFFF)
    XCTAssertGreaterThan(w, 30)
    XCTAssertGreaterThan(h, 12)

    let bytes = drawInTestBitmapContext(width: w, height: h) { ctx in
      state.draw(in: ctx)
    }
    var nonZeroBytes = 0
    for byte in bytes where byte != 0 {
      nonZeroBytes += 1
    }
    XCTAssertGreaterThan(nonZeroBytes, 32, "Expected drawn glyphs and decorations in bitmap")
  }

  func testFastTextHitTestAndRunActionLabels() throws {
    FastTextFontRegistry.ensureInitialized()

    var plainRun = Aetherux_Protocol_StyledRun()
    plainRun.startIndex = 0
    plainRun.length = 6

    var act = Aetherux_Protocol_Action()
    act.trigger = "onTap"

    var linkRun = Aetherux_Protocol_StyledRun()
    linkRun.startIndex = 6
    linkRun.length = 9
    linkRun.actions = [act]

    var textNode = Aetherux_Protocol_UINode()
    textNode.id = "ft_hit"
    textNode.type = .text
    textNode.textValue = "Plain ClickHere"
    textNode.styledRuns = [plainRun, linkRun]
    textNode.layoutStyle.textStyle.fontSize.dp = 18

    var screen = Aetherux_Protocol_UIScreen()
    screen.root = textNode

    let stateStore = StateStore()
    let viewport = UiViewportState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let root = upbRoot(vp: vp)
    let (typoLo, typoHi) = root.packedTypography(vp: vp)
    let state = FastTextState(
      vp: vp,
      handle: root.handle,
      revision: c_upb_tree_revision(vp),
      typoLo: typoLo,
      typoHi: typoHi,
      maxLines: Int32.max,
      letterSpacingSp: .nan,
      isRtl: false,
      viewportState: viewport
    )
    let packed = state.measure(minWidthPx: 0, maxWidthPx: 300)
    let w = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
    let h = Int((UInt64(bitPattern: packed) >> 32) & 0xFFFF)
    XCTAssertGreaterThan(w, 40)
    XCTAssertGreaterThan(h, 12)

    let midY = CGFloat(h) / 2.0
    XCTAssertNil(
      state.runRef(at: CGPoint(x: 4.0, y: midY)),
      "Plain prefix run has no actions so hit-test should return nil"
    )
    let hitRef = state.runRef(at: CGPoint(x: CGFloat(w) - 8.0, y: midY))
    XCTAssertEqual(hitRef, 1, "Trailing actionable run should hit-test to runRef 1")

    let labels = fastTextRunActionLabels(vp: vp, handle: root.handle, text: state.semanticsText())
    XCTAssertEqual(labels.count, 1)
    XCTAssertEqual(labels.first?.0, 1)
    XCTAssertEqual(labels.first?.1, "ClickHere")
  }

  func testRichTextGateRespectsOnFastText() throws {
    var attRun = Aetherux_Protocol_StyledRun()
    attRun.startIndex = 0
    attRun.length = 1
    attRun.attachment.url = "asset://icon"
    attRun.attachment.width.dp = 16
    attRun.attachment.height.dp = 16

    var attNode = Aetherux_Protocol_UINode()
    attNode.id = "att_text"
    attNode.type = .text
    attNode.textValue = "\u{FFFC}Icon"
    attNode.styledRuns = [attRun]

    var screen = Aetherux_Protocol_UIScreen()
    screen.root = attNode

    let stateStore = StateStore()
    let viewport = UiViewportState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let root = upbRoot(vp: vp)
    XCTAssertTrue(
      isRichText(node: root, vp: vp, onFastText: true),
      "Inline attachments must still route to RichText when FastText is enabled"
    )
  }

  func testCenteredAndRightAlignedFastTextRepositionsAcrossBoxWidth() throws {
    FastTextFontRegistry.ensureInitialized()

    var centerNode = Aetherux_Protocol_UINode()
    centerNode.id = "ft_center"
    centerNode.type = .text
    centerNode.textValue = "Hi"
    centerNode.layoutStyle.textStyle.fontSize.dp = 16
    centerNode.layoutStyle.textStyle.textAlign = .center

    var screen = Aetherux_Protocol_UIScreen()
    screen.root = centerNode

    let stateStore = StateStore()
    let viewport = UiViewportState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let root = upbRoot(vp: vp)
    let (typoLo, typoHi) = root.packedTypography(vp: vp)
    let state = FastTextState(
      vp: vp,
      handle: root.handle,
      revision: c_upb_tree_revision(vp),
      typoLo: typoLo,
      typoHi: typoHi,
      maxLines: Int32.max,
      letterSpacingSp: .nan,
      isRtl: false,
      viewportState: viewport
    )

    // Intrinsic shrink-wrap pass (`minWidthPx: 0, maxWidthPx: 300`).
    let shrinkPacked = state.measure(minWidthPx: 0, maxWidthPx: 300)
    let shrinkW = Int((UInt64(bitPattern: shrinkPacked) >> 48) & 0x7FFF)
    XCTAssertLessThan(shrinkW, 80)

    // Placement pass across a 300pt content box (`minWidthPx: 300, maxWidthPx: 300`).
    let placedPacked = state.measure(minWidthPx: 300, maxWidthPx: 300)
    let placedW = Int((UInt64(bitPattern: placedPacked) >> 48) & 0x7FFF)
    XCTAssertEqual(placedW, 300)
  }

  func testResolveFastTextTypographyUsesWhiteDefaultInDarkMode() throws {
    var textNode = Aetherux_Protocol_UINode()
    textNode.id = "ft_dark"
    textNode.type = .text
    textNode.textValue = "Dark Mode Text"
    textNode.layoutStyle.textStyle.fontSize.dp = 16

    var screen = Aetherux_Protocol_UIScreen()
    screen.root = textNode

    let stateStore = StateStore()
    let viewport = UiViewportState()
    viewport.applyColorScheme(dark: true)
    defer {
      viewport.applyColorScheme(dark: false)
      withExtendedLifetime(viewport) {}
    }
    try applySerializedLayout(
      bytes: TestLinker.link(screen),
      viewportState: viewport,
      stateStore: stateStore
    )

    let vp = viewport.getRawPointerOrZero()
    let root = upbRoot(vp: vp)
    let (rawLo, rawHi) = root.packedTypography(vp: vp)
    let (resolvedLo, resolvedHi) = resolveFastTextTypography(
      node: root,
      vp: vp,
      typoLo: rawLo,
      typoHi: rawHi,
      viewportState: viewport
    )
    let colorKind = (resolvedHi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK
    let fgArgb = UInt32(truncatingIfNeeded: resolvedLo >> 32)
    XCTAssertEqual(colorKind, 1)
    XCTAssertEqual(fgArgb, 0xFFFF_FFFF)
  }

  func testAppleSystemUIFontEmojiAndGreedyWrappingParity() throws {
    FastTextFontRegistry.ensureInitialized()
    #if canImport(UIKit)
      let emojiSamples: [(String, CGFloat, Int, UIFont.Weight)] = [
        ("🏠 Tutorial", 12, 600, .semibold),
        ("⚡ Live catalog synchronized", 14, 500, .medium),
        ("🚀 Launch", 16, 400, .regular),
      ]
      for (text, size, cssW, uiW) in emojiSamples {
        let uiFont = UIFont.systemFont(ofSize: size, weight: uiW)
        let line = CTLineCreateWithAttributedString(
          NSAttributedString(string: text, attributes: [.font: uiFont]))
        var asc: CGFloat = 0
        var dsc: CGFloat = 0
        var ldg: CGFloat = 0
        let ctWidth = Int(ceil(CTLineGetTypographicBounds(line, &asc, &dsc, &ldg)))

        var textNode = Aetherux_Protocol_UINode()
        textNode.id = "ft_emoji"
        textNode.type = .text
        textNode.textValue = text
        textNode.layoutStyle.textStyle.fontSize.dp = Float(size)
        textNode.layoutStyle.textStyle.fontWeight = UInt32(cssW)
        var screen = Aetherux_Protocol_UIScreen()
        screen.root = textNode
        let stateStore = StateStore()
        let viewport = UiViewportState()
        try applySerializedLayout(
          bytes: TestLinker.link(screen),
          viewportState: viewport,
          stateStore: stateStore
        )
        let vp = viewport.getRawPointerOrZero()
        let root = upbRoot(vp: vp)
        let (typoLo, typoHi) = root.packedTypography(vp: vp)
        let state = FastTextState(
          vp: vp,
          handle: root.handle,
          revision: c_upb_tree_revision(vp),
          typoLo: typoLo,
          typoHi: typoHi,
          maxLines: Int32.max,
          letterSpacingSp: .nan,
          isRtl: false,
          viewportState: viewport
        )
        let packed = state.measure(minWidthPx: 0, maxWidthPx: 10000)
        let ftWidth = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
        XCTAssertLessThanOrEqual(
          abs(ftWidth - ctWidth), 1,
          "Emoji + SFUI width mismatch for '\(text)': FastText=\(ftWidth) vs CoreText=\(ctWidth)"
        )
      }

      let greedySamples = [
        "Lesson 2: State and user inputs",
        "Lesson 4: Navigation and routing",
        "Lesson 7: 2D and 3D vector canvas",
      ]
      for text in greedySamples {
        var textNode = Aetherux_Protocol_UINode()
        textNode.id = "ft_greedy"
        textNode.type = .text
        textNode.textValue = text
        textNode.layoutStyle.textStyle.fontSize.dp = 24
        textNode.layoutStyle.textStyle.fontWeight = 700
        var screen = Aetherux_Protocol_UIScreen()
        screen.root = textNode
        let stateStore = StateStore()
        let viewport = UiViewportState()
        try applySerializedLayout(
          bytes: TestLinker.link(screen),
          viewportState: viewport,
          stateStore: stateStore
        )
        let vp = viewport.getRawPointerOrZero()
        let root = upbRoot(vp: vp)
        let (typoLo, typoHi) = root.packedTypography(vp: vp)
        let fastState = FastTextState(
          vp: vp,
          handle: root.handle,
          revision: c_upb_tree_revision(vp),
          typoLo: typoLo,
          typoHi: typoHi,
          maxLines: Int32.max,
          letterSpacingSp: .nan,
          isRtl: false,
          viewportState: viewport
        )
        let fastPacked = fastState.measure(minWidthPx: 0, maxWidthPx: 294)
        let fastH = Int((UInt64(bitPattern: fastPacked) >> 32) & 0xFFFF)

        let model = RichTextModel.build(
          node: root,
          vp: vp,
          viewportState: viewport,
          layoutDirection: .leftToRight,
          stateStore: stateStore,
          flags: root.renderFlags(vp: vp),
          stripSingleShadow: true
        )
        let greedyState = FastTextState(
          vp: vp,
          handle: root.handle,
          revision: c_upb_tree_revision(vp),
          typoLo: 0,
          typoHi: 0,
          maxLines: Int32.max,
          letterSpacingSp: .nan,
          isRtl: false,
          viewportState: viewport,
          prebuiltFallbackModel: model
        )
        let greedyPacked = greedyState.measure(minWidthPx: 0, maxWidthPx: 294)
        let greedyH = Int((UInt64(bitPattern: greedyPacked) >> 32) & 0xFFFF)
        XCTAssertEqual(
          fastH, greedyH,
          "Greedy line-breaking height must match FastText at 294pt for '\(text)'"
        )
      }
    #endif
  }
}
