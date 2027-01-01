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

/// Built-in components identified by `NodeType` alone (AUDIO, ICON, SEGMENTED_CONTROL, APP_BAR,
/// DIALOG_ACTIONS, LAZY_VIEW, ERROR_BOUNDARY, SCREEN), in the shapes the compilers emit (no
/// `custom_type`): dispatch, the APP_BAR primary-action slot and the DIALOG_ACTIONS button order
/// and alignment, and that a `custom_type` spelling a built-in's name no longer reaches it.
@MainActor
final class BuiltinNodeTypeTests: XCTestCase {

  private var prevPrecomputed = true

  override func setUp() {
    super.setUp()
    prevPrecomputed = PerfFlags.precomputedTreeAndAbi
    // A LAZY_VIEW's fetch fails at once, so it stays on its placeholder.
    LazyViewHttp.fetch = { _ in throw URLError(.cannotConnectToHost) }
  }

  override func tearDown() {
    PerfFlags.precomputedTreeAndAbi = prevPrecomputed
    LazyViewHttp.fetch = nil
    super.tearDown()
  }

  // MARK: - Fixtures

  private func dp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.dp = value
    return d
  }

  private func node(
    _ id: String, _ type: Aetherux_Protocol_NodeType, customType: String = "",
    children: [Aetherux_Protocol_UINode] = []
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = type
    n.customType = customType
    n.children = children
    return n
  }

  private func text(_ id: String, _ value: String) -> Aetherux_Protocol_UINode {
    var n = node(id, .text)
    n.textValue = value
    return n
  }

  private func button(_ id: String, _ label: String, primary: Bool) -> Aetherux_Protocol_UINode {
    var n = node(id, .button, children: [text("\(id)_label", label)])
    n.variant = primary ? .primary : .secondary
    return n
  }

  /// A padded, coloured, full-width horizontal row, so a STACK-layout difference shows.
  private func row(
    _ type: Aetherux_Protocol_NodeType, children: [Aetherux_Protocol_UINode],
    justify: Aetherux_Protocol_CssJustifyContent? = nil
  ) -> Aetherux_Protocol_UINode {
    var n = node("row", type, children: children)
    n.layoutStyle.direction = .horizontal
    n.layoutStyle.width = dp(360)
    n.layoutStyle.gap = dp(12)
    n.layoutStyle.padding.top = dp(8)
    n.layoutStyle.padding.bottom = dp(8)
    n.layoutStyle.padding.left = dp(16)
    n.layoutStyle.padding.right = dp(16)
    n.layoutStyle.backgroundColor.argb = 0xFF33_6699
    if let justify { n.layoutStyle.justifyContent = justify }
    return n
  }

  private func literal(_ value: String) -> Aetherux_Protocol_LiteralValue {
    var v = Aetherux_Protocol_LiteralValue()
    v.stringValue = value
    return v
  }

  /// One typed node of every built-in under test, as the compilers emit it.
  private func typedBuiltins() -> [(name: String, node: Aetherux_Protocol_UINode)] {
    var icon = node("icon", .icon)
    icon.textValue = "home"
    var audio = node("audio", .audio)
    audio.url = "https://example.com/clip.mp3"
    var lazy = node("lazy", .lazyView, children: [text("lazy_ph", "Loading")])
    lazy.url = "http://127.0.0.1:1/builtin_lazy"
    return [
      ("Icon", icon),
      ("Audio", audio),
      ("SegmentedControl", node("seg", .segmentedControl, children: [text("seg_a", "Day")])),
      ("AppBar", row(.appBar, children: [text("title", "Inbox")])),
      ("DialogActions", row(.dialogActions, children: [button("ok", "OK", primary: true)])),
      ("LazyView", lazy),
      (
        "ErrorBoundary",
        node(
          "eb", .errorBoundary,
          children: [
            text("eb_body", "Body"), node("eb_fb", .fallback, children: [text("eb_fbt", "Oops")]),
          ])
      ),
      ("Screen", node("screen", .screen, children: [text("screen_body", "Screen body")])),
    ]
  }

  /// `child` under a BOX root, applied to a fresh viewport.
  private func apply(_ child: Aetherux_Protocol_UINode) throws -> (AetherHostState, Int64) {
    var root = node("root", .box, children: [child])
    root.layoutStyle.width = dp(360)
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    let viewport = AetherHostState()
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: StateStore())
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    return (viewport, vp)
  }

  /// RGBA bytes of `child` rendered in a 360x200 window.
  private func raster(_ child: Aetherux_Protocol_UINode) throws -> [UInt8] {
    let (viewport, vp) = try apply(child)
    defer { withExtendedLifetime(viewport) {} }
    let stateStore = StateStore()
    let size = CGSize(width: 360, height: 200)
    let rootView = AnyView(
      ZStack(alignment: .topLeading) {
        Color.white
        RenderSwiftUINode(node: upbRoot(vp: vp), viewportState: viewport, stateStore: stateStore)
      }
      .environment(\.routeTrust, .hostOwned)
      .environment(\.colorScheme, .light)
      .frame(width: size.width, height: size.height, alignment: .topLeading)
      .ignoresSafeArea())
    #if canImport(UIKit)
      let controller = UIHostingController(rootView: rootView)
      controller.sizingOptions = []
      let window = UIWindow(frame: CGRect(origin: .zero, size: size))
      controller.view.frame = window.bounds
      window.rootViewController = controller
      window.makeKeyAndVisible()
      controller.view.setNeedsLayout()
      controller.view.layoutIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(0.05))
      controller.view.layoutIfNeeded()
      let format = UIGraphicsImageRendererFormat()
      format.scale = 1
      format.opaque = true
      // `layer.render(in:)`, as the other raster tests use: `drawHierarchy` needs a window scene,
      // which the test host does not have, and returns a blank (all-black) bitmap without one.
      let image = UIGraphicsImageRenderer(size: size, format: format).image { ctx in
        UIColor.white.setFill()
        ctx.fill(CGRect(origin: .zero, size: size))
        controller.view.layer.render(in: ctx.cgContext)
      }
      window.isHidden = true
      guard let cg = image.cgImage else {
        XCTFail("no bitmap")
        return []
      }
    #elseif canImport(AppKit)
      let host = TestWindowHost(
        frame: CGRect(origin: .zero, size: size),
        rootView: rootView)
      host.window.appearance = NSAppearance(named: .aqua)
      defer { host.teardown() }
      host.layoutIfNeeded()
      RunLoop.current.run(until: Date().addingTimeInterval(0.05))
      host.layoutIfNeeded()
      let view = host.hostingView
      guard
        let rep = NSBitmapImageRep(
          bitmapDataPlanes: nil,
          pixelsWide: Int(size.width),
          pixelsHigh: Int(size.height),
          bitsPerSample: 8,
          samplesPerPixel: 4,
          hasAlpha: true,
          isPlanar: false,
          colorSpaceName: .deviceRGB,
          bytesPerRow: Int(size.width) * 4,
          bitsPerPixel: 32
        )
      else {
        XCTFail("no bitmap rep")
        return []
      }
      view.cacheDisplay(in: view.bounds, to: rep)
      guard let cg = rep.cgImage else {
        XCTFail("no bitmap")
        return []
      }
    #endif
    let width = cg.width
    let height = cg.height
    var bytes = [UInt8](repeating: 255, count: width * height * 4)
    bytes.withUnsafeMutableBytes { buf in
      let ctx = CGContext(
        data: buf.baseAddress, width: width, height: height, bitsPerComponent: 8,
        bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      ctx?.setFillColor(red: 1, green: 1, blue: 1, alpha: 1)
      ctx?.fill(CGRect(x: 0, y: 0, width: width, height: height))
      ctx?.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))
    }
    return bytes
  }

  private func nonWhitePixels(_ bytes: [UInt8]) -> Int {
    var count = 0
    var i = 0
    while i + 3 < bytes.count {
      if bytes[i] < 250 || bytes[i + 1] < 250 || bytes[i + 2] < 250 { count += 1 }
      i += 4
    }
    return count
  }

  /// Runs `body` with the precomputed render-flags path on, then off.
  private func onBothPaths(_ body: (Bool) throws -> Void) rethrows {
    for precomputed in [true, false] {
      PerfFlags.precomputedTreeAndAbi = precomputed
      try body(precomputed)
    }
  }

  // MARK: - Tests

  /// The raster helper is not vacuous: an empty BOX draws nothing, and a coloured one draws.
  func testRasterHelperSeesInk() throws {
    XCTAssertEqual(nonWhitePixels(try raster(node("empty", .box))), 0, "blank bitmap is not white")
    var filled = node("filled", .box)
    filled.layoutStyle.width = dp(40)
    filled.layoutStyle.height = dp(40)
    filled.layoutStyle.backgroundColor.argb = 0xFF33_6699
    let ink = nonWhitePixels(try raster(filled))
    XCTAssertGreaterThan(ink, 1000)
    XCTAssertLessThan(ink, 360 * 200 / 2)
  }

  /// Every typed built-in reaches a builder: none renders the grey "Unresolved Component" box,
  /// and the visible ones draw.
  func testTypedBuiltinsDispatchByNodeType() throws {
    try onBothPaths { precomputed in
      for builtin in typedBuiltins() {
        let (viewport, vp) = try apply(builtin.node)
        guard let n = viewport.findNodeById(builtin.node.id) else {
          XCTFail("\(builtin.name): not mounted")
          continue
        }
        XCTAssertNotNil(
          ComponentRegistry.shared.get(type: n.nodeType(vp: vp).registryKey),
          "\(builtin.name): no builder for \(n.nodeType(vp: vp).registryKey)")
        // (SF Symbol glyphs do not show in a `layer.render(in:)` bitmap, so ICON is checked by
        // dispatch only.)
        if ["SegmentedControl", "AppBar", "DialogActions", "Screen"].contains(builtin.name) {
          XCTAssertGreaterThan(
            nonWhitePixels(try raster(builtin.node)), 0,
            "\(builtin.name) (precomputed: \(precomputed)) drew nothing")
        }
      }
    }
  }

  /// A typed `SEGMENTED_CONTROL` with `select_options` renders a native segmented picker that draws
  /// its segments and differs visually when the selected option changes.
  func testSegmentedControlRendersSelectOptions() throws {
    func makeSeg(selected: String) -> Aetherux_Protocol_UINode {
      var seg = node("seg_opts", .segmentedControl)
      seg.textValue = selected
      seg.layoutStyle.width = dp(280)
      for lbl in ["0.5x", "1.0x", "1.5x"] {
        var opt = Aetherux_Protocol_SelectOption()
        opt.label = lbl
        opt.value = lbl
        seg.selectOptions.append(opt)
      }
      return seg
    }
    try onBothPaths { precomputed in
      let bitmapA = try raster(makeSeg(selected: "0.5x"))
      let bitmapB = try raster(makeSeg(selected: "1.5x"))
      XCTAssertGreaterThan(
        nonWhitePixels(bitmapA), 0, "SegmentedControl drew nothing (precomputed: \(precomputed))")
      XCTAssertFalse(
        bitmapA == bitmapB,
        "SegmentedControl selection highlight did not move (precomputed: \(precomputed))")
    }
  }

  /// An APP_BAR without a primary action lays out exactly as a STACK of the same shape.
  func testAppBarWithoutPrimaryActionLaysOutAsStack() throws {
    let kids = [text("title", "Inbox"), text("action", "Edit")]
    try onBothPaths { precomputed in
      XCTAssertTrue(
        try raster(row(.appBar, children: kids)) == raster(row(.stack, children: kids)),
        "APP_BAR (precomputed: \(precomputed)) differs from STACK")
    }
  }

  /// An APP_BAR declaring a primary action appends the primary-action pill as its last item, as
  /// web's `ae-primary-action` slot does.
  func testAppBarRendersPrimaryActionSlot() throws {
    let kids = [text("title", "Inbox")]
    var withAction = row(.appBar, children: kids)
    withAction.componentProps["primaryActionLabel"] = literal("Compose")
    try onBothPaths { precomputed in
      let plain = try raster(row(.appBar, children: kids))
      let slotted = try raster(withAction)
      XCTAssertFalse(plain == slotted, "no primary-action pill (precomputed: \(precomputed))")
      XCTAssertGreaterThan(nonWhitePixels(slotted), nonWhitePixels(plain))
    }
  }

  /// DIALOG_ACTIONS lays out as the node's plain STACK (no justify default, as on the web) and
  /// shows a `[primary, secondary]` pair primary-last.
  func testDialogActionsOrdersPrimaryLast() throws {
    let ok = button("ok", "OK", primary: true)
    let cancel = button("cancel", "Cancel", primary: false)
    try onBothPaths { precomputed in
      XCTAssertTrue(
        try raster(row(.dialogActions, children: [ok, cancel]))
          == raster(row(.stack, children: [cancel, ok])),
        "DIALOG_ACTIONS order (precomputed: \(precomputed))")
      XCTAssertTrue(
        try raster(row(.dialogActions, children: [cancel, ok], justify: .flexEnd))
          == raster(row(.stack, children: [cancel, ok], justify: .flexEnd)),
        "DIALOG_ACTIONS authored justify (precomputed: \(precomputed))")
    }
  }

  /// Registration names that spell a built-in's registry key in another case resolve to that key;
  /// a CUSTOM `custom_type` or a native view never reaches a built-in.
  func testBuiltInRegistryNamesAreCaseFoldedAndNeverReachedByName() {
    for name in ["Icon", "icon", "ICON", "AppBar", "appbar", "TEXT", "Button", "scrollView"] {
      XCTAssertTrue(ComponentRegistry.isBuiltInKey(name), name)
      XCTAssertNil(ComponentRegistry.shared.hostBuilder(for: name), name)
    }
    XCTAssertFalse(ComponentRegistry.isBuiltInKey("my_widget"))
    XCTAssertEqual(
      ComponentRegistry.shared.hasHostOverride(for: "TEXT"),
      ComponentRegistry.shared.hasHostOverride(for: .text))
    NativeViews.register("Icon") { _ in AnyView(Color.red) }
    XCTAssertFalse(
      ComponentRegistry.shared.hasHostOverride(for: .icon),
      "a native view named like a built-in took it over")
  }

  /// A CUSTOM node whose `custom_type` spells a built-in's name is a host component: without a
  /// host registration it renders its children, not the built-in.
  func testCustomTypeNamingABuiltinDoesNotReachIt() throws {
    var named = node("bar", .custom, customType: "AppBar")
    named.componentProps["primaryActionLabel"] = literal("Compose")
    XCTAssertEqual(nonWhitePixels(try raster(named)), 0, "CUSTOM \"AppBar\" drew the app bar")
    var typed = node("bar", .appBar)
    typed.componentProps["primaryActionLabel"] = literal("Compose")
    XCTAssertGreaterThan(nonWhitePixels(try raster(typed)), 0)
  }

  /// A host registration under a name renders CUSTOM nodes of that `custom_type`.
  func testCustomTypeReachesHostRegistration() throws {
    let name = "builtin_test_host_\(UUID().uuidString.prefix(8))"
    ComponentRegistry.shared.register(type: name) { _, _ in
      AnyView(Color.red.frame(width: 40, height: 40))
    }
    XCTAssertGreaterThan(nonWhitePixels(try raster(node("host", .custom, customType: name))), 0)
  }

  /// `<meter>` (a BOX with SemanticTag METER and role `meter`, as the compilers emit it) renders
  /// the native gauge, which an otherwise empty BOX would not draw.
  func testMeterBoxRendersGaugeBySemanticTag() throws {
    var meter = node("meter", .box)
    meter.semanticTag = .meter
    meter.a11YRole = "meter"
    meter.progressValue = 0.6
    meter.layoutStyle.width = dp(200)
    try onBothPaths { precomputed in
      XCTAssertGreaterThan(
        nonWhitePixels(try raster(meter)), 0, "no gauge (precomputed: \(precomputed))")
    }
    var plain = meter
    plain.semanticTag = .unspecified
    plain.a11YRole = ""
    XCTAssertEqual(nonWhitePixels(try raster(plain)), 0)
  }

  /// `<details>` (a BOX with SemanticTag DETAILS) renders a disclosure: closed, its SUMMARY child
  /// shows and the rest does not.
  func testDetailsBoxRendersDisclosureBySemanticTag() throws {
    var summary = node("sum", .box, children: [text("sum_t", "More")])
    summary.semanticTag = .summary
    summary.a11YRole = "button"
    var details = node("det", .box, children: [summary, text("body", "Hidden body text")])
    details.semanticTag = .details
    details.a11YRole = "group"
    var summaryOnly = details
    summaryOnly.children = [summary]
    var open = details
    open.detailsOpen = true
    try onBothPaths { precomputed in
      XCTAssertTrue(
        try raster(details) == raster(summaryOnly),
        "closed details shows its body (precomputed: \(precomputed))")
      XCTAssertGreaterThan(
        nonWhitePixels(try raster(open)), nonWhitePixels(try raster(details)),
        "open details hides its body (precomputed: \(precomputed))")
    }
  }

  func testProtoTypeMapsBuiltinNodeTypes() {
    XCTAssertEqual(ClientNodeType.fromProtoType(33), .audio)
    XCTAssertEqual(ClientNodeType.fromProtoType(34), .icon)
    XCTAssertEqual(ClientNodeType.fromProtoType(35), .segmentedControl)
    XCTAssertEqual(ClientNodeType.fromProtoType(36), .appBar)
    XCTAssertEqual(ClientNodeType.fromProtoType(37), .dialogActions)
    XCTAssertEqual(ClientNodeType.fromProtoType(15), .lazyView)
    XCTAssertEqual(ClientNodeType.fromProtoType(17), .errorBoundary)
    XCTAssertEqual(ClientNodeType.fromProtoType(8), .screen)
  }

  func testStackLayoutCoversAppBarAndDialogActions() {
    XCTAssertTrue(ClientNodeType.stack.isStackLayout)
    XCTAssertTrue(ClientNodeType.appBar.isStackLayout)
    XCTAssertTrue(ClientNodeType.dialogActions.isStackLayout)
    for other: ClientNodeType in [.box, .custom, .audio, .icon, .segmentedControl, .each, .text] {
      XCTAssertFalse(other.isStackLayout, "\(other)")
    }
    XCTAssertFalse(isStackLayout(nil))
    XCTAssertTrue(isStackLayout(.appBar))
  }

  /// `render_flags` packs every type from 33 up into the CUSTOM code; the resolving overload
  /// reads the node's own type back, so dispatch sees `.appBar`, not `.custom`.
  func testRenderFlagsNodeTypeResolvesTypedBuiltins() throws {
    let cases: [(Aetherux_Protocol_NodeType, ClientNodeType)] = [
      (.audio, .audio), (.icon, .icon), (.segmentedControl, .segmentedControl),
      (.appBar, .appBar), (.dialogActions, .dialogActions), (.custom, .custom),
      (.stack, .stack), (.lazyView, .lazyView), (.errorBoundary, .errorBoundary),
      (.screen, .screen),
    ]
    for (protoType, expected) in cases {
      let (viewport, vp) = try apply(node("n", protoType, children: [text("t", "x")]))
      guard let n = viewport.findNodeById("n") else {
        XCTFail("\(protoType): node not mounted")
        continue
      }
      XCTAssertEqual(n.nodeType(vp: vp), expected, "\(protoType)")
      XCTAssertEqual(
        renderFlagsNodeType(n.renderFlags(vp: vp), node: n, vp: vp), expected, "\(protoType)")
    }
  }

  func testMediaPrewarmFindsTypedAudio() throws {
    // Keep the viewport alive: `vp` is only valid while it is.
    let (viewport, vp) = try apply(node("a", .audio))
    withExtendedLifetime(viewport) {
      XCTAssertEqual(MediaPrewarm.kinds(inTreeAt: vp), .media)
    }
  }

  // MARK: - ICON: name, fill, weight, size, RTL and a11y (pure: SF glyphs are not in the raster)

  /// Names resolve through core's shared icon table, with no token bundle loaded.
  func testIconNamesResolveThroughTheSharedTable() {
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("back"), "chevron.backward")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("arrow_back"), "chevron.backward")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("favorite"), "heart")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("favorite_border"), "heart")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("more_vert"), "ellipsis")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("sys.icon.share"), "square.and.arrow.up")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("sf:heart.circle"), "heart.circle")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("material:favorite"), "")
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("  "), "")
  }

  /// One cached lookup carries the table's flags: an outline alias implies OUTLINE, a pointing
  /// glyph carries `mirror_rtl`, and a repeat lookup in the same token generation is the same.
  func testIconResolveCarriesTheTableFlags() {
    let heartOutline = SemanticIcons.resolve("favorite_border")
    XCTAssertEqual(heartOutline.symbol, "heart")
    XCTAssertTrue(heartOutline.impliesOutline)
    XCTAssertFalse(SemanticIcons.resolve("favorite").impliesOutline)
    let back = SemanticIcons.resolve("back")
    XCTAssertEqual(back.symbol, "chevron.backward")
    XCTAssertNotEqual(back.flags & SemanticIcons.flagMirrorRtl, 0)
    XCTAssertEqual(SemanticIcons.resolve(" back "), back)
    XCTAssertEqual(SemanticIcons.resolve("  "), .init(symbol: "", flags: 0))
  }

  func testIconFillPicksTheSymbolVariant() {
    XCTAssertEqual(IconSpec.symbolVariant(for: .filled), .fill)
    XCTAssertEqual(IconSpec.symbolVariant(for: .outline), SymbolVariants.none)
    XCTAssertNil(IconSpec.symbolVariant(for: .unspecified))
    // An outline alias (`favorite_border`) implies OUTLINE unless the node sets a fill.
    XCTAssertEqual(
      IconSpec.symbolVariant(for: .unspecified, impliesOutline: true), SymbolVariants.none)
    XCTAssertEqual(IconSpec.symbolVariant(for: .filled, impliesOutline: true), .fill)
  }

  func testIconWeightMapsAllNineCssSteps() {
    let expected: [(Int32, Font.Weight)] = [
      (100, .ultraLight), (200, .thin), (300, .light), (400, .regular), (500, .medium),
      (600, .semibold), (700, .bold), (800, .heavy), (900, .black),
    ]
    for (css, weight) in expected {
      XCTAssertEqual(IconSpec.symbolWeight(cssWeight: css), weight, "\(css)")
    }
    XCTAssertNil(IconSpec.symbolWeight(cssWeight: 0))
  }

  /// Width, then the typed size, then the font size, then 20 (Android's order).
  func testIconSizePrecedence() {
    XCTAssertEqual(
      IconSpec.pointSize(width: 40, componentSize: .xs, fontSize: 18), 40)
    XCTAssertEqual(
      IconSpec.pointSize(width: nil, componentSize: .xl, fontSize: 18), 32)
    XCTAssertEqual(
      IconSpec.pointSize(width: nil, componentSize: .unspecified, fontSize: 18), 18)
    XCTAssertEqual(
      IconSpec.pointSize(width: nil, componentSize: .lg, fontSize: nil), 24)
    XCTAssertEqual(
      IconSpec.pointSize(width: nil, componentSize: .unspecified, fontSize: nil), 20)
  }

  /// SF Symbols that point localize themselves: the table's `mirror_rtl` never flips an icon, and
  /// the node's `mirror_in_rtl` flips only a symbol that does not localize itself.
  func testIconMirrorsOnlyOnMirrorInRtl() {
    let mirrorRtl = SemanticIcons.flagMirrorRtl
    XCTAssertFalse(IconSpec.flipsInRtl(mirrorInRtl: false, flags: 0))
    XCTAssertFalse(IconSpec.flipsInRtl(mirrorInRtl: false, flags: mirrorRtl))
    XCTAssertTrue(IconSpec.flipsInRtl(mirrorInRtl: true, flags: 0))
    // `back` is `chevron.backward`, which already points the right way in RTL.
    let back = SemanticIcons.resolve("back")
    XCTAssertFalse(IconSpec.flipsInRtl(mirrorInRtl: true, flags: back.flags))
  }

  /// A labelled icon is announced by its label; an unlabelled or hidden one is not announced.
  func testIconAccessibilityIsItsLabelOrNothing() {
    XCTAssertEqual(IconSpec.accessibilityLabel(label: "Like", hidden: false), "Like")
    XCTAssertNil(IconSpec.accessibilityLabel(label: "Like", hidden: true))
    XCTAssertNil(IconSpec.accessibilityLabel(label: "", hidden: false))
    XCTAssertNil(IconSpec.accessibilityLabel(label: nil, hidden: false))
  }

  /// `IconBundle` resolves `material:<name>` and custom multi-color SVGs on iOS while keeping
  /// catalog icons on native SF Symbols unless an override explicitly includes `PLATFORM_IOS`.
  func testIconBundleRendersMaterialAndCustomSvgsOnIosWhilePreservingSfSymbols() {
    // Hand-encode a tiny `IconBundle` protobuf:
    //   bundle_hash = "iosb1234"
    //   glyph 1: name="material:rocket_launch", paths=[d="M2 2L22 12L2 22Z"]
    //   glyph 2: name="brand_mark", view_box="0 0 32 32", paths=[d="M0 0H16V16H0Z", even_odd=true, argb=0xFF4285F4]
    //   glyph 3: name="home", platforms=[PLATFORM_ANDROID(2)], paths=[d="M1 1H23V23H1Z"]
    func pbVarint(_ v: UInt64) -> [UInt8] {
      var n = v
      var out: [UInt8] = []
      while n >= 0x80 {
        out.append(UInt8((n & 0x7F) | 0x80))
        n >>= 7
      }
      out.append(UInt8(n))
      return out
    }
    func pbLen(_ field: UInt64, _ bytes: [UInt8]) -> [UInt8] {
      pbVarint((field << 3) | 2) + pbVarint(UInt64(bytes.count)) + bytes
    }
    func pbStr(_ field: UInt64, _ s: String) -> [UInt8] {
      pbLen(field, Array(s.utf8))
    }
    func pbPath(d: String, evenOdd: Bool = false, argb: UInt32 = 0) -> [UInt8] {
      var b = pbStr(1, d)
      if evenOdd { b += pbVarint((2 << 3) | 0) + [1] }
      if argb != 0 { b += pbVarint((3 << 3) | 0) + pbVarint(UInt64(argb)) }
      return b
    }
    func pbGlyph(
      name: String, viewBox: String = "", d: String, evenOdd: Bool = false, argb: UInt32 = 0,
      platforms: [UInt64] = []
    ) -> [UInt8] {
      var g = pbStr(1, name)
      if !viewBox.isEmpty { g += pbStr(4, viewBox) }
      g += pbLen(5, pbPath(d: d, evenOdd: evenOdd, argb: argb))
      for p in platforms {
        g += pbVarint((7 << 3) | 0) + pbVarint(p)
      }
      return g
    }

    var bundleBytes = pbStr(1, "iosb1234")
    bundleBytes += pbLen(
      2, pbGlyph(name: "material:rocket_launch", d: "M2 2L22 12L2 22Z"))
    bundleBytes += pbLen(
      2,
      pbGlyph(
        name: "brand_mark", viewBox: "0 0 32 32", d: "M0 0H16V16H0Z", evenOdd: true,
        argb: 0xFF42_85F4))
    bundleBytes += pbLen(
      2, pbGlyph(name: "home", d: "M1 1H23V23H1Z", platforms: [2]))

    defer { SemanticIcons.clearIconBundle() }
    XCTAssertTrue(SemanticIcons.loadIconBundleBytes(Data(bundleBytes)))

    // `material:rocket_launch` resolves to a vector glyph on iOS!
    let rocket = SemanticIcons.resolveBundleGlyph(
      "material:rocket_launch", fill: .unspecified, cssWeight: 400)
    XCTAssertNotNil(rocket)
    XCTAssertEqual(rocket?.viewBoxW, 24)
    XCTAssertEqual(rocket?.paths.count, 1)

    // `app:brand_mark` & `brand_mark` resolve with viewBox 32x32, evenOdd, and original ARGB!
    let brand = SemanticIcons.resolveBundleGlyph(
      "app:brand_mark", fill: .unspecified, cssWeight: 0)
    XCTAssertNotNil(brand)
    XCTAssertEqual(brand?.viewBoxW, 32)
    XCTAssertEqual(brand?.paths.first?.evenOdd, true)
    XCTAssertEqual(brand?.paths.first?.argb, 0xFF42_85F4)

    // Decision 4: `home` override lists only Android, so iOS returns nil and keeps SF Symbol `house`!
    XCTAssertNil(SemanticIcons.resolveBundleGlyph("home", fill: .unspecified, cssWeight: 0))
    XCTAssertEqual(SemanticIcons.resolveSFSymbol("home"), "house")
  }

  /// The typed fields reach the arena: `icon_fill` and `size` read back as the mirror enums.
  func testIconTypedFieldsReadFromTheArena() throws {
    var icon = node("i", .icon)
    icon.textValue = "favorite"
    icon.iconFill = .filled
    icon.size = .lg
    let (viewport, vp) = try apply(icon)
    try withExtendedLifetime(viewport) {
      let n = try XCTUnwrap(viewport.findNodeById("i"))
      XCTAssertEqual(n.iconFillVal(vp: vp), .filled)
      XCTAssertEqual(n.sizeVal(vp: vp), .lg)
    }
  }

  // MARK: - Dividers and chips (s3)

  /// The bounding box (x, y, width, height) of the pixels within 8 of `rgb`, or nil.
  private func bbox(_ bytes: [UInt8], rgb: (UInt8, UInt8, UInt8), width: Int = 360)
    -> (x: Int, y: Int, w: Int, h: Int)?
  {
    var minX = Int.max
    var minY = Int.max
    var maxX = -1
    var maxY = -1
    var i = 0
    while i + 3 < bytes.count {
      let close =
        abs(Int(bytes[i]) - Int(rgb.0)) <= 8 && abs(Int(bytes[i + 1]) - Int(rgb.1)) <= 8
        && abs(Int(bytes[i + 2]) - Int(rgb.2)) <= 8
      if close {
        let p = i / 4
        let (x, y) = (p % width, p / width)
        minX = min(minX, x)
        minY = min(minY, y)
        maxX = max(maxX, x)
        maxY = max(maxY, y)
      }
      i += 4
    }
    guard maxX >= 0 else { return nil }
    return (minX, minY, maxX - minX + 1, maxY - minY + 1)
  }

  private func hr(_ id: String) -> Aetherux_Protocol_UINode {
    var n = node(id, .box)
    n.semanticTag = .hr
    return n
  }

  /// A styled horizontal divider (`.ae-divider`: a 1px box filled with `--color-border`; the test
  /// linker links inline styles) is that box: one 1pt rule across its container, in its colour.
  func testStyledHorizontalDividerIsOneRule() throws {
    var divider = hr("divider")
    divider.layoutStyle.height = dp(1)
    divider.layoutStyle.width.percentage = 1
    divider.layoutStyle.backgroundColor.argb = 0xFF33_6699
    let box = try XCTUnwrap(bbox(try raster(divider), rgb: (0x33, 0x66, 0x99)))
    XCTAssertEqual(box.h, 1, "\(box)")
    XCTAssertGreaterThanOrEqual(box.w, 350, "\(box)")
  }

  /// A styled vertical divider (`.ae-divider-vertical`) is 1pt wide and stretches to its row.
  func testStyledVerticalDividerStretchesToItsRow() throws {
    var divider = hr("vdivider")
    divider.layoutStyle.width = dp(1)
    divider.layoutStyle.alignSelf = .stretch
    divider.layoutStyle.backgroundColor.argb = 0xFF33_6699
    var rowNode = node("vrow", .stack, children: [text("vleft", "Left"), divider])
    rowNode.layoutStyle.direction = .horizontal
    rowNode.layoutStyle.height = dp(48)
    let box = try XCTUnwrap(bbox(try raster(rowNode), rgb: (0x33, 0x66, 0x99)))
    XCTAssertEqual(box.w, 1, "\(box)")
    XCTAssertEqual(box.h, 48, "\(box)")
  }

  /// An unstyled `hr` (no stylesheet) is today's default: a 1pt rule across its container.
  func testPlainHrIsUnchanged() throws {
    let bytes = try raster(hr("plain"))
    XCTAssertGreaterThanOrEqual(nonWhitePixels(bytes), 300)
    XCTAssertLessThanOrEqual(nonWhitePixels(bytes), 400)
  }

  /// A pressable chip (a button the stylesheet pads, `.ae-chip`) in a row is its content's width:
  /// not stretched across the row, and padded once.
  func testPressableChipInARowIsContentWidth() throws {
    var chip = node("chip", .button, children: [text("chip_label", "Toggle")])
    chip.classSelectors = ["ae-chip"]
    chip.layoutStyle.padding.top = dp(4)
    chip.layoutStyle.padding.bottom = dp(4)
    chip.layoutStyle.padding.left = dp(12)
    chip.layoutStyle.padding.right = dp(12)
    chip.layoutStyle.backgroundColor.argb = 0xFF99_3366
    var a = Aetherux_Protocol_Action()
    a.trigger = "onClick"
    a.scriptPayload = "x"
    chip.actions = [a]
    var rowNode = node("chip_row", .stack, children: [chip])
    rowNode.layoutStyle.direction = .horizontal
    rowNode.layoutStyle.width = dp(360)
    let box = try XCTUnwrap(bbox(try raster(rowNode), rgb: (0x99, 0x33, 0x66)))
    XCTAssertLessThan(box.w, 200, "\(box)")
    XCTAssertLessThan(box.h, 40, "\(box)")
  }

  /// A pressable chip with typed `onClick`, padding 4/12 and `extra` applied, in a 360pt row.
  private func chipRow(_ extra: (inout Aetherux_Protocol_UINode) -> Void)
    -> Aetherux_Protocol_UINode
  {
    var chip = node("chip", .button, children: [text("chip_label", "Toggle")])
    chip.classSelectors = ["ae-chip"]
    chip.layoutStyle.padding.top = dp(4)
    chip.layoutStyle.padding.bottom = dp(4)
    chip.layoutStyle.padding.left = dp(12)
    chip.layoutStyle.padding.right = dp(12)
    var a = Aetherux_Protocol_Action()
    a.trigger = "onClick"
    a.scriptPayload = "x"
    chip.actions = [a]
    extra(&chip)
    var rowNode = node("chip_row", .stack, children: [chip])
    rowNode.layoutStyle.direction = .horizontal
    rowNode.layoutStyle.width = dp(360)
    return rowNode
  }

  /// The runs of pixels within 8 of `rgb` along row `y`.
  private func runs(_ bytes: [UInt8], y: Int, rgb: (UInt8, UInt8, UInt8), width: Int = 360) -> Int {
    var count = 0
    var inRun = false
    for x in 0..<width {
      let i = (y * width + x) * 4
      let close =
        abs(Int(bytes[i]) - Int(rgb.0)) <= 8 && abs(Int(bytes[i + 1]) - Int(rgb.1)) <= 8
        && abs(Int(bytes[i + 2]) - Int(rgb.2)) <= 8
      if close && !inRun { count += 1 }
      inRun = close
    }
    return count
  }

  /// A bordered chip (`.ae-chip`: `border: 1px solid var(--color-border)`) shows one outline, the
  /// box model's around the padded box: the button body strokes nothing tight around the label.
  func testBorderedChipShowsASingleOutline() throws {
    try onBothPaths { _ in
      let bytes = try raster(
        chipRow { chip in
          chip.layoutStyle.backgroundColor.argb = 0xFF99_3366
          // 2pt so a whole pixel column of each edge is the border colour at scale 1 (a 1pt stroke
          // centred on the edge blends half a pixel with the fill on each side).
          chip.layoutStyle.border.width = 2
          chip.layoutStyle.border.style = .solid
          chip.layoutStyle.border.color.argb = 0xFF33_6699
        })
      let box = try XCTUnwrap(bbox(bytes, rgb: (0x33, 0x66, 0x99)))
      // Across the middle: the left and right edges of one outline, not two nested outlines.
      XCTAssertEqual(runs(bytes, y: box.y + box.h / 2, rgb: (0x33, 0x66, 0x99)), 2, "\(box)")
      // The fill covers the padded box inside that outline.
      let fill = try XCTUnwrap(bbox(bytes, rgb: (0x99, 0x33, 0x66)))
      XCTAssertGreaterThanOrEqual(fill.h, box.h - 4, "fill \(fill) outline \(box)")
      XCTAssertGreaterThanOrEqual(fill.w, box.w - 4, "fill \(fill) outline \(box)")
    }
  }

  /// A sized pressable chip (`.ae-chip .ae-chip-sm`, typed size SM) keeps the chip's content
  /// height: the button's 32pt `.ae-button-sm` geometry is only for a button no CSS pads.
  func testSizedPressableChipKeepsTheChipGeometry() throws {
    let bytes = try raster(
      chipRow { chip in
        chip.size = .sm
        chip.layoutStyle.padding.top = dp(2)
        chip.layoutStyle.padding.bottom = dp(2)
        chip.layoutStyle.padding.left = dp(8)
        chip.layoutStyle.padding.right = dp(8)
        chip.layoutStyle.backgroundColor.argb = 0xFF99_3366
      })
    let box = try XCTUnwrap(bbox(bytes, rgb: (0x99, 0x33, 0x66)))
    XCTAssertLessThan(box.h, 30, "\(box)")
    XCTAssertLessThan(box.w, 120, "\(box)")
  }

  /// A default-variant button the stylesheet pads and sizes (the `button` rule: padding 8/16,
  /// height 40, no background) is a full padded fill in the palette colour, not a label-sized pill
  /// inside a transparent padded frame.
  func testDefaultVariantPaddedButtonIsAFullPaddedFill() throws {
    try onBothPaths { _ in
      var button = node("plain_button", .button, children: [text("plain_button_label", "OK")])
      button.layoutStyle.padding.top = dp(8)
      button.layoutStyle.padding.bottom = dp(8)
      button.layoutStyle.padding.left = dp(16)
      button.layoutStyle.padding.right = dp(16)
      button.layoutStyle.height = dp(40)
      var rowNode = node("button_row", .stack, children: [button])
      rowNode.layoutStyle.direction = .horizontal
      rowNode.layoutStyle.width = dp(360)
      let bytes = try raster(rowNode)
      // Everything that is not the white page is the button: its palette fill and its label.
      var minX = Int.max
      var minY = Int.max
      var maxX = -1
      var maxY = -1
      for p in 0..<(bytes.count / 4) {
        let i = p * 4
        if bytes[i] < 250 || bytes[i + 1] < 250 || bytes[i + 2] < 250 {
          minX = min(minX, p % 360)
          maxX = max(maxX, p % 360)
          minY = min(minY, p / 360)
          maxY = max(maxY, p / 360)
        }
      }
      XCTAssertGreaterThanOrEqual(maxX, 0, "the button paints")
      let (w, h) = (maxX - minX + 1, maxY - minY + 1)
      // The 40pt box, and wider than the label by its 16pt side padding.
      XCTAssertGreaterThanOrEqual(h, 38, "\(w)x\(h)")
      XCTAssertGreaterThanOrEqual(w, 32 + 14, "\(w)x\(h)")
      XCTAssertLessThan(w, 200, "\(w)x\(h)")
    }
  }

  /// A 40pt padded button centers its label vertically inside the button box under both standard
  /// and fused box-model layout (`button { display: inline-flex; align-items: center; }`), rather
  /// than pinning the label to the top padding edge (`y = 9pt`).
  func testPaddedButtonCentersItsLabelVertically() throws {
    let savedFused = PerfFlags.fusedBoxModelLayout
    defer { PerfFlags.fusedBoxModelLayout = savedFused }
    for fused in [false, true] {
      PerfFlags.fusedBoxModelLayout = fused
      var labelNode = text("btn_center_label", "Explore")
      labelNode.layoutStyle.textStyle.color.argb = 0xFF11_8833
      var button = node("btn_center", .button, children: [labelNode])
      button.layoutStyle.padding.top = dp(8)
      button.layoutStyle.padding.bottom = dp(8)
      button.layoutStyle.padding.left = dp(16)
      button.layoutStyle.padding.right = dp(16)
      button.layoutStyle.height = dp(40)
      button.layoutStyle.backgroundColor.argb = 0xFF33_55AA
      var rowNode = node("btn_center_row", .stack, children: [button])
      rowNode.layoutStyle.direction = .horizontal
      rowNode.layoutStyle.width = dp(360)
      let bytes = try raster(rowNode)
      let buttonBox = try XCTUnwrap(bbox(bytes, rgb: (0x33, 0x55, 0xAA)), "fused=\(fused)")
      let labelBox = try XCTUnwrap(bbox(bytes, rgb: (0x11, 0x88, 0x33)), "fused=\(fused)")
      let buttonMidY = Double(buttonBox.y) + Double(buttonBox.h) / 2.0
      let labelMidY = Double(labelBox.y) + Double(labelBox.h) / 2.0
      XCTAssertLessThanOrEqual(
        abs(labelMidY - buttonMidY),
        2.0,
        "Button label vertical center (\(labelMidY)) must align with button box vertical center (\(buttonMidY)) when fused=\(fused); buttonBox=\(buttonBox), labelBox=\(labelBox)"
      )
    }
  }

  /// An `hr` with only a size paints nothing of its own, so it keeps the native 1pt rule inside its
  /// box (Android: `testSizedButUnpaintedHrKeepsTheNativeLineInsideItsBox`).
  func testSizedButUnpaintedHrKeepsTheNativeLine() throws {
    var sized = hr("sized")
    sized.layoutStyle.width = dp(80)
    sized.layoutStyle.height = dp(12)
    let ink = nonWhitePixels(try raster(sized))
    // One 1pt rule across 80pt, not nothing and not a filled 80x12 box.
    XCTAssertGreaterThanOrEqual(ink, 60)
    XCTAssertLessThanOrEqual(ink, 120)
  }

  /// Native view capability policy grants declared `untrustedAllow` capabilities on untrusted
  /// routes while stripping ungranted props and blocking ungranted events, merges app-level
  /// `configurePolicy` overrides while preserving registered gates, and grants all declared
  /// capabilities on trusted routes.
  func testNativeViewCapabilityPolicyAndGrants() throws {
    let componentName = "TestCapThreeView_\(UUID().uuidString.prefix(8))"
    defer { NativeViews.clearConfiguredPolicies() }

    let registeredPolicy = NativeViewPolicy(
      declaredCapabilities: ["scripts", "network", "camera", "sensors"],
      untrustedAllow: ["scripts"],
      untrustedBlocked: false,
      networkSchemes: ["https", "wss"],
      gatedProps: [
        "code": ["scripts"],
        "ar": ["camera"],
        "sharedRoom": ["network"],
        "xrHands": ["sensors"],
      ],
      gatedEvents: [
        "onGesture": ["sensors"],
        "onPeerJoin": ["network"],
      ]
    )

    var capturedScope: NativeViewScope?
    NativeViews.register(componentName, policy: registeredPolicy) { scope in
      capturedScope = scope
      return AnyView(Color.blue.frame(width: 40, height: 40))
    }

    var nv = node("cap_nv", .nativeView, customType: componentName)
    nv.layoutStyle.width = dp(40)
    nv.layoutStyle.height = dp(40)
    nv.componentProps["code"] = literal("scene.add(cube);")
    nv.componentProps["ar"] = literal("true")
    nv.componentProps["sharedRoom"] = literal("lobby")
    nv.componentProps["xrHands"] = literal("gestures")
    nv.componentProps["capabilities"] = literal("all")
    nv.componentProps["data-ae-capabilities"] = literal("all")

    var clickCmd = Aetherux_Protocol_Command()
    clickCmd.type = .setState
    clickCmd.setStateParams.key = "sandbox.mesh"
    clickCmd.setStateParams.value = literal("cube")
    var clickAct = Aetherux_Protocol_Action()
    clickAct.trigger = "onMeshClick"
    clickAct.commands = [clickCmd]

    var gestureCmd = Aetherux_Protocol_Command()
    gestureCmd.type = .setState
    gestureCmd.setStateParams.key = "sandbox.gesture"
    gestureCmd.setStateParams.value = literal("pinch")
    var gestureAct = Aetherux_Protocol_Action()
    gestureAct.trigger = "onGesture"
    gestureAct.commands = [gestureCmd]
    nv.actions = [clickAct, gestureAct]

    func mount(trust: RouteTrust) throws -> (StateStore, NativeViewScope) {
      capturedScope = nil
      let (viewport, vp) = try apply(nv)
      defer { withExtendedLifetime(viewport) {} }
      let stateStore = StateStore()
      RouteTrustRegistry.shared.register(trust, for: stateStore)
      defer { RouteTrustRegistry.shared.unregister(stateStore) }
      let size = CGSize(width: 360, height: 200)
      let rootView = AnyView(
        ZStack(alignment: .topLeading) {
          Color.white
          RenderSwiftUINode(node: upbRoot(vp: vp), viewportState: viewport, stateStore: stateStore)
        }
        .environment(\.routeTrust, trust)
        .frame(width: size.width, height: size.height, alignment: .topLeading))
      #if canImport(UIKit)
        let controller = UIHostingController(rootView: rootView)
        let window = UIWindow(frame: CGRect(origin: .zero, size: size))
        controller.view.frame = window.bounds
        window.rootViewController = controller
        window.makeKeyAndVisible()
        controller.view.setNeedsLayout()
        controller.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
        window.isHidden = true
      #elseif canImport(AppKit)
        let host = TestWindowHost(frame: CGRect(origin: .zero, size: size), rootView: rootView)
        defer { host.teardown() }
        host.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
      #endif
      let scope = try XCTUnwrap(capturedScope)
      return (stateStore, scope)
    }

    // 1. Default package policy on untrusted route: `scripts` granted; `ar`/`sharedRoom`/`xrHands` stripped.
    let (untrustedStore, scope1) = try mount(trust: .untrusted(route: "/guest", allowedRpc: []))
    XCTAssertEqual(scope1.capabilities, ["scripts"])
    XCTAssertEqual(scope1.capabilitySpec(), "scripts")
    XCTAssertTrue(scope1.hasCapability("scripts"))
    XCTAssertFalse(scope1.hasCapability("camera"))
    XCTAssertEqual(scope1.props.string("code"), "scene.add(cube);")
    XCTAssertNil(scope1.props.string("ar"))
    XCTAssertNil(scope1.props.string("sharedRoom"))
    XCTAssertNil(scope1.props.string("xrHands"))
    XCTAssertNil(scope1.props.string("capabilities"))
    XCTAssertNil(scope1.props.string("data-ae-capabilities"))
    XCTAssertTrue(scope1.isNetworkUrlAllowed("/assets/scene.glb"))
    XCTAssertTrue(scope1.isNetworkUrlAllowed("data:model/gltf-binary;base64,AA=="))
    XCTAssertFalse(scope1.isNetworkUrlAllowed("https://cdn.example/scene.glb"))

    scope1.dispatch("onMeshClick")
    scope1.dispatch("onGesture")
    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
    XCTAssertEqual(untrustedStore.getState(key: "sandbox.mesh"), "cube")
    XCTAssertNil(untrustedStore.getState(key: "sandbox.gesture"))

    // 2. App-level `configurePolicy` widening `sensors` + `network` with concrete `untrustedOrigins`.
    NativeViews.configurePolicy(
      componentName,
      NativeViewPolicy(
        declaredCapabilities: ["scripts", "network", "camera", "sensors"],
        untrustedAllow: ["scripts", "sensors", "network"],
        untrustedBlocked: false,
        networkSchemes: ["https", "wss"],
        untrustedOrigins: ["https://cdn.example", "wss://live.example"]
      ))
    let (widenedStore, scope2) = try mount(trust: .untrusted(route: "/guest", allowedRpc: []))
    XCTAssertEqual(scope2.capabilities, ["scripts", "sensors", "network"])
    XCTAssertEqual(
      scope2.capabilitySpec(),
      "network:https,wss@https://cdn.example,wss://live.example scripts sensors")
    XCTAssertEqual(scope2.props.string("xrHands"), "gestures")
    XCTAssertEqual(scope2.props.string("sharedRoom"), "lobby")
    XCTAssertNil(scope2.props.string("ar"))
    XCTAssertTrue(scope2.isNetworkUrlAllowed("https://cdn.example/scene.glb"))
    XCTAssertFalse(scope2.isNetworkUrlAllowed("https://other.example/scene.glb"))
    XCTAssertFalse(scope2.isNetworkUrlAllowed("http://cdn.example/scene.glb"))

    scope2.dispatch("onGesture")
    RunLoop.current.run(until: Date().addingTimeInterval(0.05))
    XCTAssertEqual(widenedStore.getState(key: "sandbox.gesture"), "pinch")

    // 3. Trusted route grants every declared capability.
    let (_, trustedScope) = try mount(trust: .hostOwned)
    XCTAssertEqual(trustedScope.capabilitySpec(), "all")
    XCTAssertEqual(trustedScope.capabilities, ["scripts", "network", "camera", "sensors"])
    XCTAssertEqual(trustedScope.props.string("ar"), "true")
    XCTAssertTrue(trustedScope.isNetworkUrlAllowed("https://other.example/scene.glb"))
  }

  @MainActor
  func testNativeViewContract4ChildrenAndFallbackIsolation() throws {
    let componentName = "Contract4TestContainer"
    let childProbe = NativeViewFallbackProbeBox()
    let fallbackProbe = NativeViewFallbackProbeBox()
    LegacyComponentRegistry.register(type: "c4_child_probe") { _, _, _ in
      AnyView(NativeViewFallbackProbeView(box: childProbe))
    }
    LegacyComponentRegistry.register(type: "c4_fallback_probe") { _, _, _ in
      AnyView(NativeViewFallbackProbeView(box: fallbackProbe))
    }

    var capturedHasChildren = false
    NativeViews.register(componentName, policy: .blockUntrusted) { scope in
      capturedHasChildren = scope.hasChildren
      return scope.children()
    }

    let childNode = node("c4_child", .custom, customType: "c4_child_probe")
    let fbProbeNode = node("c4_fb_probe", .custom, customType: "c4_fallback_probe")
    var fbNode = node("c4_fb", .fallback)
    fbNode.children = [fbProbeNode]
    var container = node("c4_panel", .nativeView, customType: componentName)
    container.children = [childNode, fbNode]

    func mount(_ rootNode: Aetherux_Protocol_UINode, trust: RouteTrust) throws {
      childProbe.rendered = false
      fallbackProbe.rendered = false
      let (viewport, vp) = try apply(rootNode)
      defer { withExtendedLifetime(viewport) {} }
      let stateStore = StateStore()
      RouteTrustRegistry.shared.register(trust, for: stateStore)
      defer { RouteTrustRegistry.shared.unregister(stateStore) }
      let size = CGSize(width: 320, height: 200)
      let rootView = AnyView(
        ZStack(alignment: .topLeading) {
          Color.white
          RenderSwiftUINode(node: upbRoot(vp: vp), viewportState: viewport, stateStore: stateStore)
        }
        .environment(\.routeTrust, trust)
        .frame(width: size.width, height: size.height, alignment: .topLeading))
      #if canImport(UIKit)
        let controller = UIHostingController(rootView: rootView)
        let window = UIWindow(frame: CGRect(origin: .zero, size: size))
        controller.view.frame = window.bounds
        window.rootViewController = controller
        window.makeKeyAndVisible()
        controller.view.setNeedsLayout()
        controller.view.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
        window.isHidden = true
      #elseif canImport(AppKit)
        let host = TestWindowHost(frame: CGRect(origin: .zero, size: size), rootView: rootView)
        defer { host.teardown() }
        host.layoutIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
      #endif
    }

    // Trusted route: renders authored children (`hasChildren == true`), never fallback.
    try mount(container, trust: .hostOwned)
    XCTAssertTrue(capturedHasChildren)
    XCTAssertTrue(childProbe.rendered, "Expected Contract 4 container to render authored children")
    XCTAssertFalse(fallbackProbe.rendered, "Expected fallback not to render on trusted route")

    // Untrusted blocked route: renders ONLY fallback, never authored children.
    try mount(container, trust: .untrusted(route: "/guest", allowedRpc: []))
    XCTAssertFalse(childProbe.rendered, "Blocked untrusted container must not render children")
    XCTAssertTrue(fallbackProbe.rendered, "Blocked untrusted container must render fallback")

    // Unregistered Contract 4 container: renders ONLY fallback (never authored children).
    var unregistered = node("c4_unreg", .nativeView, customType: "UnregisteredContract4Container")
    unregistered.children = [childNode, fbNode]
    try mount(unregistered, trust: .hostOwned)
    XCTAssertFalse(childProbe.rendered, "Unregistered container must not render children")
    XCTAssertTrue(fallbackProbe.rendered, "Unregistered container must render fallback")

    // Unregistered Contract 4 container with NO fallback renders nothing.
    var unregisteredNoFb = node("c4_unreg_nofb", .nativeView, customType: "UnregisteredContract4Container")
    unregisteredNoFb.children = [childNode]
    try mount(unregisteredNoFb, trust: .hostOwned)
    XCTAssertFalse(childProbe.rendered, "Unregistered container without fallback must render empty")
    XCTAssertFalse(fallbackProbe.rendered)
  }

  /// Static `NODE_TYPE_SVG` (`SvgVectorView`) applies `viewBox` (including negative origins),
  /// `preserveAspectRatio`, and viewport bounds clipping instead of drawing in raw unclipped units.
  func testStaticSvgAppliesNegativeOriginViewBoxPreserveAspectRatioAndViewportClip() throws {
    func strConst(_ value: String) -> Google_Api_Expr_V1alpha1_Expr {
      var e = Google_Api_Expr_V1alpha1_Expr()
      e.constExpr.stringValue = value
      return e
    }
    func pathEl(_ d: String, fill: String) -> Aetherux_Protocol_SvgElement {
      var p = Aetherux_Protocol_SvgElement()
      p.type = .path
      p.d = strConst(d)
      p.fill = strConst(fill)
      return p
    }
    func makeSvgNode(
      _ id: String,
      width: Float,
      height: Float,
      preserveAspectRatio: String = ""
    ) -> Aetherux_Protocol_UINode {
      var svg = node(id, .svg)
      svg.layoutStyle.width = dp(width)
      svg.layoutStyle.height = dp(height)
      svg.svgElement.type = .svg
      svg.svgElement.viewBox = "0 -960 960 960"
      svg.svgElement.preserveAspectRatio = preserveAspectRatio
      // Centered red square in the middle 50% of the viewBox + blue rect past maxX=960.
      svg.svgElement.children = [
        pathEl("M240-720h480v480H240v-480Z", fill: "#FF0000"),
        pathEl("M1040-720h480v480H1040Z", fill: "#0000FF"),
      ]
      return svg
    }

    var neighbor = node("svg_neighbor", .box)
    neighbor.layoutStyle.width = dp(24)
    neighbor.layoutStyle.height = dp(24)
    neighbor.layoutStyle.backgroundColor.argb = 0xFF00_FF00

    var stack = node(
      "svg_row", .stack,
      children: [
        makeSvgNode("svg_square", width: 24, height: 24),
        neighbor,
        makeSvgNode("svg_wide", width: 48, height: 24, preserveAspectRatio: "xMaxYMid meet"),
      ])
    stack.layoutStyle.direction = .horizontal
    stack.layoutStyle.width = dp(120)
    stack.layoutStyle.height = dp(48)

    try onBothPaths { precomputed in
      let raw = try raster(stack)
      let width = 360
      let height = 200
      XCTAssertEqual(raw.count, width * height * 4)

      func pixelAt(_ x: Int, _ y: Int) -> (r: UInt8, g: UInt8, b: UInt8) {
        let i = (y * width + x) * 4
        return (raw[i], raw[i + 1], raw[i + 2])
      }
      func isRed(_ p: (r: UInt8, g: UInt8, b: UInt8)) -> Bool {
        p.r > 200 && p.g < 50 && p.b < 50
      }
      func isGreen(_ p: (r: UInt8, g: UInt8, b: UInt8)) -> Bool {
        p.g > 200 && p.r < 50 && p.b < 50
      }
      func isBlue(_ p: (r: UInt8, g: UInt8, b: UInt8)) -> Bool {
        p.b > 200 && p.r < 50 && p.g < 50
      }
      func isWhite(_ p: (r: UInt8, g: UInt8, b: UInt8)) -> Bool {
        p.r > 240 && p.g > 240 && p.b > 240
      }

      // Locate the green 24x24 neighbor box separating the 24x24 square SVG (left) and 48x24
      // right-aligned SVG (right).
      var gMinX = Int.max
      var gMinY = Int.max
      var gMaxX = -1
      var gMaxY = -1
      var redCount = 0
      var blueCount = 0
      for y in 0..<height {
        for x in 0..<width {
          let p = pixelAt(x, y)
          if isGreen(p) {
            gMinX = min(gMinX, x)
            gMinY = min(gMinY, y)
            gMaxX = max(gMaxX, x)
            gMaxY = max(gMaxY, y)
          } else if isRed(p) {
            redCount += 1
          } else if isBlue(p) {
            blueCount += 1
          }
        }
      }
      XCTAssertEqual(blueCount, 0, "Overflow blue rect must be clipped (precomputed: \(precomputed))")
      XCTAssertLessThan(gMinX, gMaxX, "Expected green neighbor box to render")
      XCTAssertGreaterThan(redCount, 150, "Expected both scaled red SVG squares to render")

      let sqOriginX = gMinX - 24
      let sqOriginY = gMinY
      XCTAssertGreaterThanOrEqual(sqOriginX, 0)
      // 24x24 slot center maps to (480, -480) -> red; outer margin (2, 2) stays white.
      XCTAssertTrue(
        isRed(pixelAt(sqOriginX + 12, sqOriginY + 12)),
        "24x24 static SVG center should be red (precomputed: \(precomputed))")
      XCTAssertTrue(
        isWhite(pixelAt(sqOriginX + 2, sqOriginY + 2)),
        "24x24 static SVG corner margin should stay white (precomputed: \(precomputed))")

      // 48x24 slot with preserveAspectRatio="xMaxYMid meet" sits to the right of the 24x24 green
      // neighbor: its left half (x+12) stays white and its right half (x+36) holds the red icon.
      let wideOriginX = gMinX + 24
      XCTAssertTrue(
        isWhite(pixelAt(wideOriginX + 12, sqOriginY + 12)),
        "48x24 xMaxYMid SVG left half should stay white (precomputed: \(precomputed))")
      XCTAssertTrue(
        isRed(pixelAt(wideOriginX + 36, sqOriginY + 12)),
        "48x24 xMaxYMid SVG right half center should be red (precomputed: \(precomputed))")
    }
  }
}

/// Renderer parity helpers with one mapping on both platforms (Android twins in
/// `AetherHostTypedFieldTest.kt`): `background-size` tiles, inline attachment lengths, the
/// semantic tag implicit roles, ARIA state text and CSS cursors.
@MainActor
final class RendererParityHelperTests: XCTestCase {
  func testBackgroundSizeTilesTheGradient() throws {
    for fill in ["", "cover", "contain", "auto", "auto auto", "bogus", "1px 2px 3px"] {
      XCTAssertNil(parseBackgroundTile(fill), fill)
    }
    let tile = try XCTUnwrap(parseBackgroundTile("20px 50%"))
    XCTAssertEqual(tile.resolve(in: CGSize(width: 200, height: 100)), CGSize(width: 20, height: 50))
    // One length: the height is `auto`, the box's.
    XCTAssertEqual(
      parseBackgroundTile("25%, 10px")?.resolve(in: CGSize(width: 80, height: 60)),
      CGSize(width: 20, height: 60))
  }

  func testInlineAttachmentLengthsResolveLikeTheirUnits() throws {
    let viewport = CGSize(width: 400, height: 800)
    func axis(
      isWidth: Bool = true, dp: Float = 0, pct: Float? = nil, vw: Float? = nil, vh: Float? = nil,
      auto: Bool = false
    ) -> CGFloat? {
      aetherAttachmentAxis(
        isWidth: isWidth, dp: dp, percentage: pct, vw: vw, vh: vh, tokenKey: "", isAuto: auto,
        viewport: viewport, viewportState: nil)
    }
    XCTAssertEqual(axis(dp: 24), 24)
    XCTAssertEqual(try XCTUnwrap(axis(vw: 0.1)), 40, accuracy: 1e-4)
    XCTAssertEqual(try XCTUnwrap(axis(isWidth: false, vh: 0.05)), 40, accuracy: 1e-4)
    // A percentage is of the (outermost) containing block on that axis.
    XCTAssertEqual(axis(pct: 0.5), 200)
    XCTAssertEqual(axis(isWidth: false, pct: 0.5), 400)
    XCTAssertNil(axis(dp: 24, auto: true))
    XCTAssertNil(axis())
    // An `auto` axis takes the other's length.
    XCTAssertEqual(aetherAttachmentSize(width: 32, height: nil), CGSize(width: 32, height: 32))
    XCTAssertEqual(aetherAttachmentSize(width: nil, height: nil), .zero)
  }

  func testSemanticTagsAndAriaStateText() {
    XCTAssertEqual(semanticTagA11yRole(.button), .button)
    XCTAssertEqual(semanticTagA11yRole(.th), .headerCell)
    XCTAssertEqual(semanticTagA11yRole(.div), .noRole)
    XCTAssertTrue(a11yTraits(forSemanticTagRole: .dialog).contains(.isModal))
    XCTAssertTrue(SemanticTagA11yRole.table.isContainer)
    XCTAssertEqual(ariaCurrentDescription(" Page "), "Current page")
    XCTAssertNil(ariaCurrentDescription("false"))
    XCTAssertEqual(ariaCurrentDescription("yes"), "Current")
    XCTAssertEqual(tableHeaderScopeDescription(2), "Column header")
  }

  func testInteractiveCursorsHighlightUnderThePointer() {
    XCTAssertTrue(NodeCursorModifier.highlights(6))  // pointer
    XCTAssertTrue(NodeCursorModifier.highlights(18))  // grab
    XCTAssertFalse(NodeCursorModifier.highlights(11))  // text
    XCTAssertFalse(NodeCursorModifier.highlights(0))
  }
}
