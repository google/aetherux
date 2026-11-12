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
#endif

// Color-scheme and contrast restyles, cumulative state styles and the paint and border facet
// caches.
extension RenderInvalidationTests {

  /// High-contrast theme tokens: `applyContrast(high: true)` restyles a shared `StyleSet` slot
  /// whose token has a `.hc` value, but not a slot whose token has no contrast variant; the first
  /// then resolves to the `.hc` value, and
  /// `TokenResolver` follows the core's `.hc.dark` → `.dark` → `.hc` chain in dark.
  @MainActor
  func testApplyContrastRestylesHighContrastTokensOnly() throws {
    let suffix = UUID().uuidString.prefix(8).lowercased()
    let hcToken = "ri.hc.ink.\(suffix)"
    let flatToken = "ri.hc.flat.\(suffix)"
    let darkToken = "ri.hc.dark.\(suffix)"

    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = "ri-hc-tokens-\(suffix)"
    for (key, hex) in [
      (hcToken, "#102030"),
      ("\(hcToken).hc", "#000000"),
      (flatToken, "#336699"),
      (darkToken, "#111111"),
      ("\(darkToken).dark", "#EEEEEE"),
      ("\(darkToken).hc", "#000001"),
    ] {
      var t = Aetherux_Protocol_DesignToken()
      t.key = key
      t.type = "color"
      t.stringVal = hex
      bundle.tokens.append(t)
    }
    XCTAssertTrue(TokenResolver.shared.loadBundle(try bundle.serializedData()))

    // Resolver chain with explicit flags.
    let resolver = TokenResolver.shared
    XCTAssertEqual(
      resolver.resolveColor(key: hcToken, isDark: false, highContrast: true),
      Color(argb: 0xFF00_0000))
    XCTAssertEqual(
      resolver.resolveColor(key: hcToken, isDark: true, highContrast: true),
      Color(argb: 0xFF00_0000))
    XCTAssertEqual(
      resolver.resolveColor(key: darkToken, isDark: true, highContrast: true),
      Color(argb: 0xFFEE_EEEE))
    XCTAssertEqual(
      resolver.resolveColor(key: darkToken, isDark: false, highContrast: true),
      Color(argb: 0xFF00_0001))
    XCTAssertEqual(
      resolver.resolveColor(key: flatToken, isDark: true, highContrast: true),
      Color(argb: 0xFF33_6699))

    let viewportState = UiViewportState()
    _ = viewportState.applyColorScheme(dark: false)
    _ = viewportState.applyContrast(high: false)
    defer {
      _ = viewportState.applyContrast(high: false)
      withExtendedLifetime(viewportState) {}
    }

    var hcPaint = Aetherux_Protocol_PaintFacet()
    hcPaint.backgroundColor.tokenID = 1
    var flatPaint = Aetherux_Protocol_PaintFacet()
    flatPaint.backgroundColor.tokenID = 2
    var ref1 = Aetherux_Protocol_StyleRef()
    ref1.paint = 1
    var ref2 = Aetherux_Protocol_StyleRef()
    ref2.paint = 2
    var set1 = Aetherux_Protocol_StyleSet()
    set1.combos = [ref1]
    var set2 = Aetherux_Protocol_StyleSet()
    set2.combos = [ref2]
    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "ri-hc-styles-\(suffix)"
    table.tokens = [hcToken, flatToken]
    table.paints = [hcPaint, flatPaint]
    table.sets = [set1, set2]
    XCTAssertTrue(StyleTables.load(table))

    var linkedHc = box("hc_linked_ink")
    linkedHc.style = 1
    var linkedFlat = box("hc_linked_flat")
    linkedFlat.style = 2

    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box("hc_root", children: [linkedHc, linkedFlat])
    // Already linked: its nodes name sets in the table this test loads.
    try applySerializedLayout(
      bytes: try screen.serializedData(), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()

    let inkNode = try XCTUnwrap(viewportState.findNodeById("hc_linked_ink"))
    let flatNode = try XCTUnwrap(viewportState.findNodeById("hc_linked_flat"))

    XCTAssertFalse(upbHighContrastIsOn())
    XCTAssertEqual(
      inkNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFF10_2030))

    let changed = Set(viewportState.applyContrast(high: true))
    XCTAssertTrue(upbHighContrastIsOn())
    XCTAssertEqual(changed, [inkNode.handle])
    XCTAssertFalse(changed.contains(flatNode.handle))

    XCTAssertEqual(
      inkNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFF00_0000))
    XCTAssertEqual(
      flatNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFF33_6699))

    // And back: the same node restyles to the base value.
    XCTAssertEqual(Set(viewportState.applyContrast(high: false)), [inkNode.handle])
    XCTAssertFalse(upbHighContrastIsOn())
    XCTAssertEqual(
      inkNode.backgroundColorVal(vp: vp, viewportState: viewportState), Color(argb: 0xFF10_2030))
  }

  /// C2 facet ids, cumulative `stateStyle`, `PaintFacetCache` and dirty phases:
  /// - `interactionStates` and `stateStyle(vp:active:)` resolve cumulative `hover + pressed` and
  ///   `focus + hover` combinations;
  /// - `styleRef(vp:active:)` returns `(layout, text, paint)` facet ids per active state mask;
  /// - `PaintFacetCache.entry` shares resolved paint values across nodes with the same `paint`
  ///   facet id and refreshes when the color scheme changes;
  /// - `takeDirtyPhases` reports `.paint` for a paint-only `StyleSwitch` class toggle so a
  ///   mounted ordered list skips the list-marker `subtreeIds` redraw, whereas a text-facet class
  ///   toggle reports `.text` and escalates to `subtreeIds`.
  @MainActor
  func testC2FacetIdsCumulativeStateStylesPaintFacetCacheAndDirtyPhases() throws {
    let suffix = UUID().uuidString.prefix(8).lowercased()
    let surfaceToken = "ri.c2.surface.\(suffix)"

    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = "ri-c2-tokens-\(suffix)"
    for (key, hex) in [
      (surfaceToken, "#112233"),
      ("\(surfaceToken).dark", "#CCDDEE"),
    ] {
      var t = Aetherux_Protocol_DesignToken()
      t.key = key
      t.type = "color"
      t.stringVal = hex
      bundle.tokens.append(t)
    }
    XCTAssertTrue(TokenResolver.shared.loadBundle(try bundle.serializedData()))

    let viewportState = UiViewportState()
    _ = viewportState.applyColorScheme(dark: false)
    PaintFacetCache.invalidate()
    defer {
      _ = viewportState.applyColorScheme(dark: false)
      PaintFacetCache.invalidate()
      withExtendedLifetime(viewportState) {}
    }

    var layout1 = Aetherux_Protocol_LayoutFacet()
    layout1.padding.top.dp = 8
    var text1 = Aetherux_Protocol_TextFacet()
    text1.textStyle.fontSize.dp = 14
    text1.listStyleType = .decimal
    var text2 = Aetherux_Protocol_TextFacet()
    text2.textStyle.fontSize.dp = 20
    text2.listStyleType = .decimal

    var paint1 = Aetherux_Protocol_PaintFacet()
    paint1.backgroundColor.tokenID = 1
    paint1.radius.topLeft.dp = 6
    var paint2 = Aetherux_Protocol_PaintFacet()
    paint2.backgroundColor.argb = 0xFF22_0000
    paint2.radius.topLeft.dp = 10
    var paint3 = Aetherux_Protocol_PaintFacet()
    paint3.backgroundColor.argb = 0xFF33_0000
    paint3.radius.topLeft.dp = 12
    var paint4 = Aetherux_Protocol_PaintFacet()
    paint4.backgroundColor.argb = 0xFF44_0000
    paint4.radius.topLeft.dp = 16

    func ref(_ l: UInt32, _ t: UInt32, _ p: UInt32) -> Aetherux_Protocol_StyleRef {
      var r = Aetherux_Protocol_StyleRef()
      r.layout = l
      r.text = t
      r.paint = p
      return r
    }
    func styleSet(_ states: StyleState, _ combos: [Aetherux_Protocol_StyleRef])
      -> Aetherux_Protocol_StyleSet
    {
      var s = Aetherux_Protocol_StyleSet()
      s.interactionStates = states.rawValue
      s.combos = combos
      return s
    }

    // Set 1: base (1, 1, 1)
    // Set 2: paint-only diff from set 1 -> (1, 1, 2)
    // Set 3: text diff from set 1 -> (1, 2, 1)
    // Set 4: hover | pressed combos -> [base: 1, hover: 2, pressed: 3, hover+pressed: 4]
    // Set 5: focus | hover combos -> [base: 1, focus: 4, hover: 2, focus+hover: 3]
    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "ri-c2-styles-\(suffix)"
    table.tokens = [surfaceToken]
    table.layouts = [layout1]
    table.texts = [text1, text2]
    table.paints = [paint1, paint2, paint3, paint4]
    table.sets = [
      styleSet([], [ref(1, 1, 1)]),
      styleSet([], [ref(1, 1, 2)]),
      styleSet([], [ref(1, 2, 1)]),
      styleSet([.hover, .pressed], [ref(1, 1, 1), ref(1, 1, 2), ref(1, 1, 3), ref(1, 1, 4)]),
      styleSet([.focus, .hover], [ref(1, 1, 1), ref(1, 1, 4), ref(1, 1, 2), ref(1, 1, 3)]),
    ]
    XCTAssertTrue(StyleTables.load(table))

    var shareA = box("c2_share_a")
    shareA.style = 1
    var shareB = box("c2_share_b")
    shareB.style = 1
    var hpNodeProto = box("c2_hp")
    hpNodeProto.style = 4
    var fhNodeProto = box("c2_fh")
    fhNodeProto.style = 5

    // Ordered list (`semanticTag = .ol` -> `childrenRenderSiblingIndex == true`) with a
    // `StyleSwitch` that toggles between set 1 (base), set 2 (paint-only diff), and set 3 (text
    // diff) via `class.c2_list.*` state keys.
    func styleCase(_ key: String, _ setId: UInt32) -> Aetherux_Protocol_StyleCase {
      var c = Aetherux_Protocol_StyleCase()
      c.key = key
      c.style = setId
      return c
    }
    var listSwitch = Aetherux_Protocol_StyleSwitch()
    listSwitch.cases = [
      styleCase("|", 1),
      styleCase("paint-alt|", 2),
      styleCase("text-alt|", 3),
    ]
    var listItem = box("c2_list_item")
    listItem.style = 1
    var listNodeProto = Aetherux_Protocol_UINode()
    listNodeProto.id = "c2_list"
    listNodeProto.type = .stack
    listNodeProto.semanticTag = .ol
    listNodeProto.children = [listItem]
    listNodeProto.style = 1
    listNodeProto.styleSwitch = listSwitch

    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box(
      "c2_root", children: [shareA, shareB, hpNodeProto, fhNodeProto, listNodeProto])
    // Already linked: its nodes name sets in the table this test loads.
    try applySerializedLayout(
      bytes: try screen.serializedData(), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let nodeA = try XCTUnwrap(viewportState.findNodeById("c2_share_a"))
    let nodeB = try XCTUnwrap(viewportState.findNodeById("c2_share_b"))
    let hpNode = try XCTUnwrap(viewportState.findNodeById("c2_hp"))
    let fhNode = try XCTUnwrap(viewportState.findNodeById("c2_fh"))
    let listNode = try XCTUnwrap(viewportState.findNodeById("c2_list"))
    XCTAssertTrue(childrenRenderSiblingIndex(listNode, vp: vp))

    // 1. `styleRef` and `interactionStates` + cumulative `stateStyle`.
    XCTAssertEqual(nodeA.styleRef(vp: vp), StyleRefIds(layout: 1, text: 1, paint: 1))
    XCTAssertEqual(nodeA.interactionStates(vp: vp), [])
    XCTAssertEqual(hpNode.interactionStates(vp: vp), [.hover, .pressed])
    XCTAssertEqual(fhNode.interactionStates(vp: vp), [.focus, .hover])

    XCTAssertEqual(
      hpNode.stateStyle(vp: vp, active: [.hover]).backgroundColorVal(
        vp: vp, viewportState: viewportState),
      Color(argb: 0xFF22_0000))
    XCTAssertEqual(
      hpNode.stateStyle(vp: vp, active: [.pressed]).backgroundColorVal(
        vp: vp, viewportState: viewportState),
      Color(argb: 0xFF33_0000))
    XCTAssertEqual(
      hpNode.stateStyle(vp: vp, active: [.hover, .pressed]).backgroundColorVal(
        vp: vp, viewportState: viewportState),
      Color(argb: 0xFF44_0000),
      "hovered+pressed reads the cumulative combo")
    XCTAssertEqual(
      hpNode.styleRef(vp: vp, active: [.hover, .pressed]),
      StyleRefIds(layout: 1, text: 1, paint: 4))

    XCTAssertEqual(
      fhNode.stateStyle(vp: vp, active: [.focus, .focusVisible]).backgroundColorVal(
        vp: vp, viewportState: viewportState),
      Color(argb: 0xFF44_0000))
    XCTAssertEqual(
      fhNode.stateStyle(vp: vp, active: [.focus, .hover]).backgroundColorVal(
        vp: vp, viewportState: viewportState),
      Color(argb: 0xFF33_0000))

    // 2. `PaintFacetCache` shares the resolved entry across `nodeA` and `nodeB` (same paintId = 1)
    // and refreshes on `applyColorScheme(dark: true)`.
    let entryA = try XCTUnwrap(
      PaintFacetCache.entry(
        node: nodeA, vp: vp, flags: nodeA.renderFlags(vp: vp), viewportState: viewportState))
    let entryB = try XCTUnwrap(
      PaintFacetCache.entry(
        node: nodeB, vp: vp, flags: nodeB.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertEqual(entryA.key, entryB.key)
    XCTAssertEqual(entryA.background, Color(argb: 0xFF11_2233))
    XCTAssertEqual(entryA.corners?.topLeft, 6)

    _ = viewportState.applyColorScheme(dark: true)
    let darkEntryA = try XCTUnwrap(
      PaintFacetCache.entry(
        node: nodeA, vp: vp, flags: nodeA.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertEqual(darkEntryA.background, Color(argb: 0xFFCC_DDEE))
    _ = viewportState.applyColorScheme(dark: false)

    // 3. `takeDirtyPhases` and phase-aware `invalidationTargets` on a mounted ordered list.
    let tracker = NodeInvalidationTracker()
    _ = tracker.publisher(for: "c2_list")

    stateStore.setState(key: "class.c2_list.paint-alt", value: "true")
    let paintChanged = viewportState.applyChangedKeysFast(["class.c2_list.paint-alt"])
    let listHandle = listNode.handle
    XCTAssertEqual(paintChanged, [listHandle])
    let paintPhases = takeDirtyPhases(vp: vp, handles: paintChanged)
    XCTAssertEqual(paintPhases, [.paint])
    let paintTargets = tracker.invalidationTargets(
      forHandles: paintChanged, phases: paintPhases, viewportState: viewportState)
    XCTAssertEqual(paintTargets.nodeIds, ["c2_list"])
    XCTAssertTrue(
      paintTargets.subtreeIds.isEmpty,
      "paint-only change on a list skips the list-marker subtree redraw")

    // Switching from set 2 (`paint-alt`) to set 3 (`text-alt`) changes both text and paint facets,
    // which is not paint-only and therefore escalates to `subtreeIds` so list markers re-render.
    stateStore.setState(key: "class.c2_list.paint-alt", value: "false")
    stateStore.setState(key: "class.c2_list.text-alt", value: "true")
    let textChanged = viewportState.applyChangedKeysFast([
      "class.c2_list.paint-alt", "class.c2_list.text-alt",
    ])
    XCTAssertEqual(textChanged, [listHandle])
    let textPhases = takeDirtyPhases(vp: vp, handles: textChanged)
    XCTAssertEqual(textPhases, [[.text, .paint]])
    XCTAssertFalse(textPhases[0].isPaintOnly)
    let textTargets = tracker.invalidationTargets(
      forHandles: textChanged, phases: textPhases, viewportState: viewportState)
    XCTAssertEqual(textTargets.nodeIds, ["c2_list"])
    XCTAssertEqual(textTargets.subtreeIds, ["c2_list"])
  }

  /// C3 border facet split, `BorderFacetCache`, `StyleOverride` (`STYLE_FACET_OWN`), and
  /// `LayoutStyle.background_gradient` resolution:
  /// - two nodes sharing `(layout, paint)` facet ids share one `BorderFacetCache` entry;
  /// - a border-color-only facet change misses the cached `(layout, paint)` entry and reports a
  ///   paint-only dirty phase;
  /// - a dark-mode flip misses the light `BorderFacetCache` entry and resolves the dark border
  ///   color token;
  /// - a node with a `StyleOverride` on a paint field (`borderColor` / `background`) reports
  ///   `styleRef.paint == STYLE_FACET_OWN` while keeping `styleRef.layout`, bypassing
  ///   `BorderFacetCache` and `PaintFacetCache`;
  /// - `backgroundGradientVal` and `PaintFacetCache.entry(...).backgroundGradient` resolve linear
  ///   and radial `GradientInfo` stops (including `StyleOverride` gradient strings).
  @MainActor
  func testC3BorderFacetCacheStyleOverridesAndBackgroundGradients() throws {
    let suffix = UUID().uuidString.prefix(8).lowercased()
    let borderToken = "ri.c3.border.\(suffix)"
    let gradStartToken = "ri.c3.grad.start.\(suffix)"

    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = "ri-c3-tokens-\(suffix)"
    for (key, hex) in [
      (borderToken, "#224466"),
      ("\(borderToken).dark", "#AACCEE"),
      (gradStartToken, "#FF0000"),
      ("\(gradStartToken).dark", "#00FF00"),
    ] {
      var t = Aetherux_Protocol_DesignToken()
      t.key = key
      t.type = "color"
      t.stringVal = hex
      bundle.tokens.append(t)
    }
    XCTAssertTrue(TokenResolver.shared.loadBundle(try bundle.serializedData()))

    let viewportState = UiViewportState()
    _ = viewportState.applyColorScheme(dark: false)
    PaintFacetCache.invalidate()
    BorderFacetCache.invalidate()
    defer {
      _ = viewportState.applyColorScheme(dark: false)
      PaintFacetCache.invalidate()
      BorderFacetCache.invalidate()
      withExtendedLifetime(viewportState) {}
    }

    // Layout facet 1: border width + style (color lives in PaintFacet).
    var layout1 = Aetherux_Protocol_LayoutFacet()
    layout1.border.width = 2
    layout1.border.style = .solid
    layout1.borderSides.top.width = 3
    layout1.borderSides.top.style = .dashed

    // Paint facet 1: themed border color token 1 + linear background gradient.
    var stop0 = Aetherux_Protocol_GradientStop()
    stop0.color.tokenID = 2
    stop0.offset = 0.0
    var stop1 = Aetherux_Protocol_GradientStop()
    stop1.color.argb = 0xFF00_00FF
    stop1.offset = 1.0
    var paint1 = Aetherux_Protocol_PaintFacet()
    paint1.border.color.tokenID = 1
    paint1.borderSides.top.color.tokenID = 1
    paint1.backgroundGradient.kind = .linear
    paint1.backgroundGradient.angleDeg = 135
    paint1.backgroundGradient.stops = [stop0, stop1]

    // Paint facet 2: different border color only (same layout facet 1).
    var paint2 = Aetherux_Protocol_PaintFacet()
    paint2.border.color.argb = 0xFF99_1122
    paint2.borderSides.top.color.argb = 0xFF99_1122

    func ref(_ l: UInt32, _ p: UInt32) -> Aetherux_Protocol_StyleRef {
      var r = Aetherux_Protocol_StyleRef()
      r.layout = l
      r.paint = p
      return r
    }
    func styleSet(_ r: Aetherux_Protocol_StyleRef) -> Aetherux_Protocol_StyleSet {
      var s = Aetherux_Protocol_StyleSet()
      s.combos = [r]
      return s
    }

    var table = Aetherux_Protocol_StyleTable()
    table.stylesHash = "ri-c3-styles-\(suffix)"
    table.tokens = [borderToken, gradStartToken]
    table.layouts = [layout1]
    table.paints = [paint1, paint2]
    table.sets = [
      styleSet(ref(1, 1)),
      styleSet(ref(1, 2)),
    ]
    XCTAssertTrue(StyleTables.load(table))

    // Two nodes sharing (layout=1, paint=1), plus a node with (layout=1, paint=2) and a
    // `StyleSwitch` node that toggles between set 1 and set 2.
    var borderA = box("c3_border_a")
    borderA.style = 1
    var borderB = box("c3_border_b")
    borderB.style = 1
    var borderAlt = box("c3_border_alt")
    borderAlt.style = 2

    func styleCase(_ key: String, _ setId: UInt32) -> Aetherux_Protocol_StyleCase {
      var c = Aetherux_Protocol_StyleCase()
      c.key = key
      c.style = setId
      return c
    }
    var borderSwitch = Aetherux_Protocol_StyleSwitch()
    borderSwitch.cases = [
      styleCase("|", 1),
      styleCase("alt-border|", 2),
    ]
    var switchBox = box("c3_switch")
    switchBox.style = 1
    switchBox.styleSwitch = borderSwitch

    // Node with a `StyleOverride` on `.borderColor` and `.background` (radial gradient string).
    var borderOverride = Aetherux_Protocol_StyleOverride()
    borderOverride.field = .borderColor
    borderOverride.value = stringConst("#FF5500")
    var bgOverride = Aetherux_Protocol_StyleOverride()
    bgOverride.field = .background
    bgOverride.value = stringConst("radial-gradient(#112233 0%, #445566 100%)")
    var overrideBox = box("c3_override")
    overrideBox.style = 1
    overrideBox.styleOverrides = [borderOverride, bgOverride]

    let stateStore = StateStore()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = box(
      "c3_root", children: [borderA, borderB, borderAlt, switchBox, overrideBox])
    // Already linked: its nodes name sets in the table this test loads.
    try applySerializedLayout(
      bytes: try screen.serializedData(), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    let nodeA = try XCTUnwrap(viewportState.findNodeById("c3_border_a"))
    let nodeB = try XCTUnwrap(viewportState.findNodeById("c3_border_b"))
    let nodeAlt = try XCTUnwrap(viewportState.findNodeById("c3_border_alt"))
    let nodeSwitch = try XCTUnwrap(viewportState.findNodeById("c3_switch"))
    let nodeOverride = try XCTUnwrap(viewportState.findNodeById("c3_override"))

    // 1. Two nodes sharing `(layout=1, paint=1)` share one `BorderFacetCache` entry.
    let entryA = try XCTUnwrap(
      BorderFacetCache.entry(
        node: nodeA, vp: vp, flags: nodeA.renderFlags(vp: vp), viewportState: viewportState))
    let entryB = try XCTUnwrap(
      BorderFacetCache.entry(
        node: nodeB, vp: vp, flags: nodeB.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertEqual(entryA.key, entryB.key)
    XCTAssertEqual(entryA.border?.width, 2)
    XCTAssertEqual(entryA.border?.color, Color(argb: 0xFF22_4466))
    XCTAssertEqual(entryA.borderSides?.top?.width, 3)
    XCTAssertEqual(entryA.borderSides?.top?.color, Color(argb: 0xFF22_4466))

    // 2. A border-color-only facet change (`paint=2`, same `layout=1`) misses the cache entry and
    //    toggling `alt-border` on `c3_switch` reports a `.paint` dirty phase.
    let entryAlt = try XCTUnwrap(
      BorderFacetCache.entry(
        node: nodeAlt, vp: vp, flags: nodeAlt.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertNotEqual(entryAlt.key, entryA.key)
    XCTAssertEqual(entryAlt.key.layoutId, entryA.key.layoutId)
    XCTAssertNotEqual(entryAlt.key.paintId, entryA.key.paintId)
    XCTAssertEqual(entryAlt.border?.width, 2)
    XCTAssertEqual(entryAlt.border?.color, Color(argb: 0xFF99_1122))

    stateStore.setState(key: "class.c3_switch.alt-border", value: "true")
    let switchChanged = viewportState.applyChangedKeysFast(["class.c3_switch.alt-border"])
    XCTAssertEqual(switchChanged, [nodeSwitch.handle])
    XCTAssertEqual(takeDirtyPhases(vp: vp, handles: switchChanged), [.paint])
    let switchEntryAfter = try XCTUnwrap(
      BorderFacetCache.entry(
        node: nodeSwitch, vp: vp, flags: nodeSwitch.renderFlags(vp: vp),
        viewportState: viewportState))
    XCTAssertEqual(switchEntryAfter.key, entryAlt.key)
    XCTAssertEqual(switchEntryAfter.border?.color, Color(argb: 0xFF99_1122))

    // 3. Linear `background_gradient` on `PaintFacet` resolves via `PaintFacetCache` and refreshes
    //    when flipping to dark mode; `BorderFacetCache` also misses on dark mode flip.
    let paintEntryA = try XCTUnwrap(
      PaintFacetCache.entry(
        node: nodeA, vp: vp, flags: nodeA.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertEqual(
      paintEntryA.backgroundGradient,
      TypedGradient(
        isRadial: false,
        angleDeg: 135,
        stops: [
          TypedGradientStop(color: Color(argb: 0xFFFF_0000), offset: 0.0),
          TypedGradientStop(color: Color(argb: 0xFF00_00FF), offset: 1.0),
        ]))

    _ = viewportState.applyColorScheme(dark: true)
    let darkBorderA = try XCTUnwrap(
      BorderFacetCache.entry(
        node: nodeA, vp: vp, flags: nodeA.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertNotEqual(darkBorderA.key, entryA.key)
    XCTAssertTrue(darkBorderA.key.isDark)
    XCTAssertEqual(darkBorderA.border?.color, Color(argb: 0xFFAA_CCEE))
    let darkPaintA = try XCTUnwrap(
      PaintFacetCache.entry(
        node: nodeA, vp: vp, flags: nodeA.renderFlags(vp: vp), viewportState: viewportState))
    XCTAssertEqual(darkPaintA.backgroundGradient?.stops.first?.color, Color(argb: 0xFF00_FF00))
    _ = viewportState.applyColorScheme(dark: false)

    // 4. `StyleOverride` node marks `styleRef.paint == STYLE_FACET_OWN` while keeping `layout == 1`,
    //    bypasses `BorderFacetCache` and `PaintFacetCache`, and resolves its overridden border color
    //    and radial `background_gradient`.
    XCTAssertEqual(
      nodeOverride.styleRef(vp: vp),
      StyleRefIds(layout: 1, text: 0, paint: STYLE_FACET_OWN))
    XCTAssertNil(
      BorderFacetCache.entry(
        node: nodeOverride, vp: vp, flags: nodeOverride.renderFlags(vp: vp),
        viewportState: viewportState))
    XCTAssertNil(
      PaintFacetCache.entry(
        node: nodeOverride, vp: vp, flags: nodeOverride.renderFlags(vp: vp),
        viewportState: viewportState))
    let overrideBorder = try XCTUnwrap(
      nodeOverride.borderVal(vp: vp, viewportState: viewportState))
    XCTAssertEqual(overrideBorder.width, 2)
    XCTAssertEqual(overrideBorder.color, Color(argb: 0xFFFF_5500))
    XCTAssertEqual(
      nodeOverride.backgroundGradientVal(vp: vp, viewportState: viewportState),
      TypedGradient(
        isRadial: true,
        angleDeg: 180,
        stops: [
          TypedGradientStop(color: Color(argb: 0xFF11_2233), offset: 0.0),
          TypedGradientStop(color: Color(argb: 0xFF44_5566), offset: 1.0),
        ]))
  }
}
