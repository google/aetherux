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
import UIKit
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

/// Cross-platform Flexbox & Box-Model Bounding-Box Conformance Suite (iOS SwiftUI vs Web CSS ground
/// truth, and iOS vs Android).
///
/// Evaluates:
/// - **Tier A (76 Synthetic Fixed-Leaf Flexbox Cases)**: Isolates container layout math
///   (`flex_grow`, `flex_shrink`, `min/max` clamping, `justify_content`, `align_items`,
///   `align_self`, `gap`, `padding`/`margin` border-box, `flex_wrap`, `%` sizing, `aspect_ratio`,
///   3-level nested dashboard) using explicitly-sized leaf boxes so font metrics cannot mask
///   container bugs.
/// - **Tier B (18 Golden Routes)**: Measures real-world bounding-box agreement across all 18 golden
///   routes at a `360x640` logical viewport, separating structural containers (`STACK`, `BOX`,
///   `SCROLL_VIEW`, `SCREEN`, `ROUTER`, `ROUTE`) from leaf/control nodes (`TEXT`, `BUTTON`, etc.).
///   Floors gate X, Y, width and height of containers and leaves.
///
/// Each tier runs in two `RenderMode`s: the standard native tree (`captureLayoutBounds`, which
/// gives every node a view), and the production fast path (`leanComposeNode`, `flattenBoxStack`,
/// `lazyScrollByDefault`, `flatCanvasLists`, `fastText`) measured through `LayoutBoundsProbe`,
/// which records bounds without changing the render path and reports the nodes a flat canvas draws
/// (`collectFlatNodeBounds(in:)`). The fast path must place every node it renders where the
/// standard tree does.
///
/// **Fonts.** Comparisons across platforms (against the web reference and Android) draw all text
/// with the same bundled test fonts (`conformance/testdata/test_fonts.css`, loaded as the app's
/// fonts through `compilers/jsx/native/testfonts/tokens.ios.pb`; the web reference inlines the same
/// faces): text width differences between system fonts are expected, not layout bugs. The fast path
/// vs standard comparison stays on the system fonts a shipped app draws with by default, so native
/// font rendering keeps a gate of its own.
///
/// **iOS vs Android** (`conformance/testdata/mobile_layout_bounds_golden.json`): the standard-mode
/// bounds of every structural container of the golden routes, as each platform measures them. This
/// test checks that iOS still measures its own section (so the golden is current) and that iOS's
/// live bounds agree with the Android section within 1pt on X/width and 2pt on Y/height
/// (`mobileXWTolerance`, `mobileYHTolerance`). The Android `FlexLayoutBoundsTest.kt` does the same
/// from its side. Known divergences are listed, with a reason, in
/// `mobile_layout_bounds_allowlist.json`; an entry that no longer diverges fails the test.
///
/// Regenerating the iOS section (only when a layout change is intended): run
/// `bazel test //client/ios/swiftui:flex_layout_bounds_test --test_env=AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN=1`.
/// The test writes `mobile_layout_bounds_golden.ios.json` to the undeclared outputs and prints one
/// `MOBILE_BOUNDS_GOLDEN_IOS <route> <json>` line per route (also whenever the section is stale);
/// splice them into the golden's `ios` section.
@MainActor
final class FlexLayoutBoundsTest: XCTestCase {

  /// Loads the app's design tokens, as a shipped client receives them (`LayoutResponse.tokens`):
  /// the web reference (`flex_layout_conformance_test.rs`) resolves the routes' `var(--token)`
  /// sizes against the same framework + app tokens.
  override func setUp() {
    super.setUp()
    useFonts(.native)
  }

  /// Which fonts text draws with. The cross-platform comparisons (against the web reference and
  /// Android) draw every platform's text with the same bundled test fonts
  /// (`conformance/testdata/test_fonts.css`, which the web reference applies too): text width
  /// differences between system fonts are not layout bugs. The same-platform comparisons (fast
  /// path vs standard tree) keep the system fonts a shipped app draws with by default.
  private enum FontMode: String {
    case native = "compilers/jsx/native/tokens.ios.pb"
    case test = "compilers/jsx/native/testfonts/tokens.ios.pb"
  }

  /// The runfile of each test font `src` (relative to the runfiles root), looked up once.
  nonisolated(unsafe) private static var fontFiles: [String: URL] = [:]

  /// The font mode last loaded: loading a golden route (`TestLinker.goldenRoute`) loads the route
  /// goldens' own tokens, which carry no font faces, so the mode is loaded again after each route.
  nonisolated(unsafe) private var activeFontMode: FontMode = .native

  /// Loads `mode`'s tokens; their bundled faces resolve to the hermetic test font runfiles.
  nonisolated private func useFonts(_ mode: FontMode) {
    activeFontMode = mode
    Fonts.shared.fontFileResolver = { src in
      if let cached = FlexLayoutBoundsTest.fontFiles[src] { return cached }
      let url = GoldenRoutes.runfileURL(suffix: src)
      FlexLayoutBoundsTest.fontFiles[src] = url
      return url
    }
    guard let url = GoldenRoutes.runfileURL(suffix: mode.rawValue),
      let bytes = try? Data(contentsOf: url)
    else {
      XCTFail("Missing \(mode.rawValue) in runfiles")
      return
    }
    XCTAssertTrue(TokenResolver.shared.loadBundle(bytes), "\(mode.rawValue) is not DesignTokens")
    if mode == .test {
      XCTAssertNotNil(
        Fonts.shared.font(family: "Aether Test Sans", size: 14, weight: 400, italic: false),
        "the test fonts' default sans family")
    }
  }

  private struct CorpusFile: Decodable {
    let cases: [SyntheticCase]
    let golden_routes: [GoldenRouteEntry]
  }

  private struct SyntheticCase: Decodable {
    let id: String
    let category: String
    let description: String
    let screen_pb_base64: String
    let node_order: [String]
    let web_bounds: [String: WebRect]
  }

  private struct GoldenRouteEntry: Decodable {
    let route_name: String
    let suffix: String
    let container_ids: [String]
    let leaf_ids: [String]
    let web_bounds: [String: WebRect]
  }

  private struct WebRect: Decodable {
    let x: Double
    let y: Double
    let width: Double
    let height: Double
  }

  /// The renderer configuration a corpus run measures.
  private enum RenderMode: String {
    /// Every node gets a view (`captureLayoutBounds` turns the fast paths off).
    case standard
    /// Production fast paths, measured through `LayoutBoundsProbe`.
    case fastPath = "fast_path"
  }

  private static let viewportBounds = CGRect(x: 0, y: 0, width: 360, height: 640)
  private static let mobileXWTolerance = 1.0
  private static let mobileYHTolerance = 2.0
  /// Fast path vs standard tree, per edge.
  private static let fastPathTolerance = 1.0
  /// The golden keeps two decimals; a re-measurement on the same platform must round-trip.
  private static let goldenSelfTolerance = 0.05

  // Measured with the app's design tokens and the shared test fonts (`useFonts(.test)`), against
  // the web reference drawn with the same fonts. Raised from 139 / 201 / 23 / 305 / 103 / 179 /
  // 304 (container Y / H, leaf within / X / Y / W / H) when both sides drew the same font: SF Pro
  // against the web reference's system font had made most text-sized nodes differ by font
  // metrics alone. Raised again from 200 / 265 / 126 / 394 / 204 / 349 / 357 when wrapped text
  // took the full offered width (as CSS does) and form fields their `.ae-input` / `.ae-select` box.
  // Lowered from 221 / 278 / 217 / 429 / 270 / 363 / 405 by native control deferral,
  // measured once the corpus loop kept the test fonts (each route's token load
  // had reset them to SF Pro): an unstyled field is now iOS's rounded-border field (34pt against
  // web's 44px `input` box) and an unstyled button iOS's own (36pt against 40px), so everything
  // below one moves. Android measures the same containers (mobile_layout_bounds_allowlist.json).
  private static let standardStructY2Floor = 197
  private static let standardStructH2Floor = 252
  private static let standardLeafCapturedFloor = 448
  private static let standardLeafWithin2Floor = 190
  private static let standardLeafX2Floor = 421
  private static let standardLeafY2Floor = 245
  private static let standardLeafW2Floor = 350
  private static let standardLeafH2Floor = 390
  private static let fastStructCapturedFloor = 273
  // Lowered from 360 to 358 when 06_gestures_animations crossed the 8-item lazy-scroll threshold
  // (fast-path realizes only on-screen items in lazy lists).
  private static let fastLeafCapturedFloor = 358
  private static let fastZooFlatNodesFloor = 918
  private static let fastComparedFloor = 2150
  private static let mobileComparedFloor = 379

  /// The standard-mode run of each font mode, shared by the tests of one process.
  private static var cachedStandardRuns: [String: CorpusResult] = [:]

  private func fmtRect(_ r: LayoutRect?) -> String {
    guard let r = r else { return "MISSING" }
    return String(format: "(x=%.1f, y=%.1f, w=%.1f, h=%.1f)", r.x, r.y, r.width, r.height)
  }

  private func fmtWebRect(_ r: WebRect) -> String {
    return String(format: "(x=%.1f, y=%.1f, w=%.1f, h=%.1f)", r.x, r.y, r.width, r.height)
  }

  private static func maxDelta(_ a: LayoutRect, _ b: LayoutRect) -> Double {
    max(
      max(abs(Double(a.x - b.x)), abs(Double(a.y - b.y))),
      max(abs(Double(a.width - b.width)), abs(Double(a.height - b.height))))
  }

  private static func maxDelta(_ a: LayoutRect, _ w: WebRect) -> Double {
    max(
      max(abs(Double(a.x) - w.x), abs(Double(a.y) - w.y)),
      max(abs(Double(a.width) - w.width), abs(Double(a.height) - w.height)))
  }

  /// Mounts the linked screen `screenData` and returns every node's laid-out bounds plus how many
  /// of them a flat canvas reported.
  private func measureScreenBounds(
    screenData: Data,
    window: UIWindow,
    hostingController: UIHostingController<AnyView>,
    state: [String: String] = [:]
  ) throws -> (bounds: [String: LayoutRect], flatNodes: Int) {
    let stateStore = StateStore()
    let viewport = AetherHostState()
    let tracker = NodeInvalidationTracker()
    defer { withExtendedLifetime(viewport) {} }
    LayoutBoundsRegistry.clear()
    LayoutBoundsProbe.clear()
    defer { LayoutBoundsProbe.clear() }

    try applySerializedLayout(bytes: screenData, viewportState: viewport, stateStore: stateStore)
    // What `AetherHost.writeViewportMetrics` writes on a geometry change; this harness
    // renders `RenderSwiftUINode` directly.
    stateStore.setState(key: "sys.viewportWidth", value: "360")
    stateStore.setState(key: "sys.viewportHeight", value: "640")
    // The renderer resolves `vw` / `vh` from the recorded canvas size.
    CanvasViewport.size = Self.viewportBounds.size
    for (key, value) in state {
      stateStore.setState(key: key, value: value)
    }
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let root = upbRoot(vp: vp)
    guard root.resolves(vp: vp) else {
      return ([:], 0)
    }

    hostingController.rootView = AnyView(
      ZStack(alignment: .topLeading) {
        Color.clear
        RenderSwiftUINode(node: root, viewportState: viewport, stateStore: stateStore)
      }
      .environment(\.nodeInvalidation, tracker)
      .frame(
        width: Self.viewportBounds.width,
        height: Self.viewportBounds.height,
        alignment: .topLeading
      )
      .coordinateSpace(name: "aether_viewport_root")
      .ignoresSafeArea()
    )

    let view: UIView = hostingController.view
    for _ in 0..<4 {
      view.setNeedsLayout()
      view.layoutIfNeeded()
      CATransaction.flush()
      _ = CFRunLoopRunInMode(CFRunLoopMode.defaultMode, 0.005, true)
    }
    GoldenRoutes.settle(0.01)
    view.setNeedsLayout()
    view.layoutIfNeeded()
    CATransaction.flush()

    var captured = LayoutBoundsRegistry.snapshot()
    var flatNodes = 0
    for (nodeId, rect) in LayoutBoundsProbe.collectFlatNodeBounds(in: view, vp: vp)
    where captured[nodeId] == nil {
      captured[nodeId] = LayoutRect(
        x: rect.minX, y: rect.minY, width: rect.width, height: rect.height)
      flatNodes += 1
    }
    hostingController.rootView = AnyView(EmptyView())
    view.setNeedsLayout()
    view.layoutIfNeeded()
    return (captured, flatNodes)
  }

  /// One corpus run's totals and per-route bounds.
  private struct CorpusResult {
    var cases = 0
    var tierAPassed = 0
    var tierAMatched = 0
    var structCaptured = 0
    var structWidth = 0
    var structX = 0
    var structY2 = 0
    var structHeight2 = 0
    var leafCaptured = 0
    var leafWithin2 = 0
    var leafX2 = 0
    var leafY2 = 0
    var leafWidth2 = 0
    var leafHeight2 = 0
    var flatNodes = 0
    var tierABounds: [String: [String: LayoutRect]] = [:]
    var routeBounds: [String: [String: LayoutRect]] = [:]
    var routeContainers: [String: [String]] = [:]
    var routeLeaves: [String: [String]] = [:]
    var routeOrder: [String] = []
  }

  /// The SwiftUI layout at 1.0 pt (standard mode), plus the iOS-vs-Android container check.
  func testEvaluateCrossPlatformFlexLayoutCorpus() throws {
    useFonts(.test)
    guard let r = try standardRun(fonts: .test) else { return }
    XCTAssertEqual(r.cases, 76)
    XCTAssertEqual(r.tierAPassed, 76)
    XCTAssertEqual(r.tierAMatched, 337)
    // Measured against the corpus regenerated with every node's id kept and no desktop
    // scrollbar gutter (flex_layout_conformance_test.rs); the routes now carry 16 fewer
    // structural containers than when these floors were first set.
    // Raised when sized buttons took their `ae-button-<size>` height natively; width / X lowered
    // by one (to Android's 344 / 357) with native control deferral.
    XCTAssertGreaterThanOrEqual(r.structCaptured, 362)
    XCTAssertGreaterThanOrEqual(r.structWidth, 344)
    XCTAssertGreaterThanOrEqual(r.structX, 357)
    // Container Y / height and leaf X / Y / width / height (within 2pt of web), measured when
    // these floors were added; a regression in vertical layout or text metrics lowers them.
    XCTAssertGreaterThanOrEqual(r.structY2, Self.standardStructY2Floor)
    XCTAssertGreaterThanOrEqual(r.structHeight2, Self.standardStructH2Floor)
    XCTAssertGreaterThanOrEqual(r.leafCaptured, Self.standardLeafCapturedFloor)
    XCTAssertGreaterThanOrEqual(r.leafWithin2, Self.standardLeafWithin2Floor)
    XCTAssertGreaterThanOrEqual(r.leafX2, Self.standardLeafX2Floor)
    XCTAssertGreaterThanOrEqual(r.leafY2, Self.standardLeafY2Floor)
    XCTAssertGreaterThanOrEqual(r.leafWidth2, Self.standardLeafW2Floor)
    XCTAssertGreaterThanOrEqual(r.leafHeight2, Self.standardLeafH2Floor)
    try checkMobileBoundsGolden(r)
  }

  /// The production fast path places every node it renders where the standard tree does: Tier A
  /// passes as in standard mode, and every Tier B node both modes measure agrees within 1pt.
  func testEvaluateFastPathFlexLayoutCorpus() throws {
    useFonts(.native)
    guard let fast = try evaluateCorpus(mode: .fastPath, tolerance: 1.0),
      let standard = try standardRun(fonts: .native)
    else { return }
    // The text-free Visual Style Zoo is built to be flat-canvas eligible (eight pure-box lazy
    // items per screen), so it exercises the flat canvas bounds hook the golden routes rarely
    // reach (their items mostly hold controls, which keep a list native).
    let zooFast = try measureZoo(mode: .fastPath)
    let zooStandard = try measureZoo(mode: .standard)
    let zooFlatNodes = zooFast.values.reduce(0) { $0 + $1.flatNodes }

    let allowRoot = try loadJSON("conformance/testdata/fast_path_bounds_allowlist.json")
    let allowlist = Set(
      (allowRoot["divergences"] as? [String: Any] ?? [:]).keys.filter { $0.hasPrefix("ios/") })
    var mismatches: [String] = []
    var diverged = Set<String>()
    var compared = 0
    func compare(
      _ label: String, _ fastBounds: [String: LayoutRect],
      _ std: [String: LayoutRect], only ids: Set<String>?
    ) {
      for (nodeId, f) in fastBounds.sorted(by: { $0.key < $1.key }) {
        if let ids, !ids.contains(nodeId) { continue }
        guard let s = std[nodeId] else { continue }
        compared += 1
        if Self.maxDelta(f, s) > Self.fastPathTolerance {
          let key = "ios/\(label)/\(nodeId)"
          diverged.insert(key)
          print("  FAST_PATH_MISMATCH \(key): standard=\(fmtRect(s)) fast=\(fmtRect(f))")
          if !allowlist.contains(key) {
            mismatches.append("\(key): standard=\(fmtRect(s)) fast=\(fmtRect(f))")
          }
        }
      }
    }
    for (c, b) in fast.tierABounds.sorted(by: { $0.key < $1.key }) {
      compare("tierA:\(c)", b, standard.tierABounds[c] ?? [:], only: nil)
    }
    for route in fast.routeOrder {
      let ids = Set((fast.routeContainers[route] ?? []) + (fast.routeLeaves[route] ?? []))
      compare(route, fast.routeBounds[route] ?? [:], standard.routeBounds[route] ?? [:], only: ids)
    }
    let routeCompared = compared
    for (c, m) in zooFast.sorted(by: { $0.key < $1.key }) {
      compare("zoo:\(c)", m.bounds, zooStandard[c]?.bounds ?? [:], only: nil)
    }
    print(
      "FAST PATH vs STANDARD: compared=\(compared) (zoo \(compared - routeCompared)) "
        + "diverged=\(diverged.count) (not allowlisted: \(mismatches.count)); flat-canvas nodes: "
        + "routes=\(fast.flatNodes) zoo=\(zooFlatNodes)")
    let fixed = allowlist.subtracting(diverged).sorted()
    XCTAssertEqual(fast.tierAPassed, 76)
    XCTAssertEqual(fast.tierAMatched, 337)
    // Lazy lists only realise what is on screen (the first 640pt), so the fast path captures
    // fewer route nodes than the eager standard tree. Floors measured when the mode was added.
    XCTAssertGreaterThanOrEqual(fast.structCaptured, Self.fastStructCapturedFloor)
    XCTAssertGreaterThanOrEqual(fast.leafCaptured, Self.fastLeafCapturedFloor)
    // Non-vacuous: the flat canvas drew zoo items and the probe measured their nodes.
    XCTAssertGreaterThanOrEqual(
      zooFlatNodes, Self.fastZooFlatNodesFloor,
      "no zoo node was drawn by a flat canvas in fast-path mode")
    XCTAssertGreaterThanOrEqual(compared, Self.fastComparedFloor)
    XCTAssertTrue(
      mismatches.isEmpty,
      "fast-path bounds diverge from the standard tree:\n" + mismatches.joined(separator: "\n"))
    XCTAssertTrue(
      fixed.isEmpty,
      "fast_path_bounds_allowlist.json entries that no longer diverge (delete them):\n"
        + fixed.joined(separator: "\n"))
  }

  /// Bounds of every Visual Style Zoo case in `mode`, by case id.
  private func measureZoo(mode: RenderMode) throws -> [String: (
    bounds: [String: LayoutRect], flatNodes: Int
  )] {
    guard
      let url = GoldenRoutes.runfileURL(suffix: "conformance/testdata/visual_style_zoo_corpus.json")
    else {
      XCTFail("visual_style_zoo_corpus.json not found in TEST_SRCDIR")
      return [:]
    }
    struct Zoo: Decodable {
      struct Case: Decodable {
        let id: String
        let screen_pb_base64: String
      }
      let cases: [Case]
    }
    let zoo = try JSONDecoder().decode(Zoo.self, from: Data(contentsOf: url))
    let window = UIWindow(frame: Self.viewportBounds)
    let host = UIHostingController(rootView: AnyView(EmptyView()))
    host.sizingOptions = []
    host.view.frame = Self.viewportBounds
    window.rootViewController = host
    window.makeKeyAndVisible()
    let restore = applyMode(mode)
    defer { restore() }
    var out: [String: (bounds: [String: LayoutRect], flatNodes: Int)] = [:]
    for c in zoo.cases {
      let pb = try XCTUnwrap(Data(base64Encoded: c.screen_pb_base64))
      out[c.id] = try measureScreenBounds(
        screenData: TestLinker.link(pb), window: window, hostingController: host)
    }
    return out
  }

  /// Sets the flags of `mode` and returns a closure restoring the previous ones.
  private func applyMode(_ mode: RenderMode) -> () -> Void {
    let flagNames = [
      "captureLayoutBounds", "leanComposeNode", "flattenBoxStack", "lazyScrollByDefault",
      "flatCanvasLists", "fastText",
    ]
    let saved = flagNames.map { ($0, PerfFlags.get($0) ?? false) }
    let prevProbe = LayoutBoundsProbe.enabled
    switch mode {
    case .standard:
      PerfFlags.captureLayoutBounds = true
      LayoutBoundsProbe.enabled = false
    case .fastPath:
      PerfFlags.captureLayoutBounds = false
      for name in flagNames.dropFirst() { PerfFlags.set(name, true) }
      LayoutBoundsProbe.enabled = true
    }
    return {
      for (name, value) in saved { PerfFlags.set(name, value) }
      LayoutBoundsProbe.enabled = prevProbe
    }
  }

  private func standardRun(fonts: FontMode) throws -> CorpusResult? {
    if let cached = Self.cachedStandardRuns[fonts.rawValue] { return cached }
    useFonts(fonts)
    let r = try evaluateCorpus(mode: .standard, tolerance: 1.0)
    Self.cachedStandardRuns[fonts.rawValue] = r
    return r
  }

  // MARK: - iOS vs Android

  private func loadJSON(_ suffix: String) throws -> [String: Any] {
    guard let url = GoldenRoutes.runfileURL(suffix: suffix) else {
      XCTFail("\(suffix) not found in TEST_SRCDIR")
      throw XCTSkip("missing \(suffix)")
    }
    let obj = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
    return obj as? [String: Any] ?? [:]
  }

  private static func r2(_ v: CGFloat) -> Double { (Double(v) * 100).rounded() / 100 }

  private func checkMobileBoundsGolden(_ run: CorpusResult) throws {
    var live: [String: [String: [Double]]] = [:]
    for route in run.routeOrder {
      var routeJson: [String: [Double]] = [:]
      for nodeId in run.routeContainers[route] ?? [] {
        guard let r = run.routeBounds[route]?[nodeId] else { continue }
        routeJson[nodeId] = [Self.r2(r.x), Self.r2(r.y), Self.r2(r.width), Self.r2(r.height)]
      }
      live[route] = routeJson
    }
    func printLive() {
      for route in run.routeOrder {
        let data = try? JSONSerialization.data(
          withJSONObject: live[route] ?? [:], options: [.sortedKeys])
        print(
          "MOBILE_BOUNDS_GOLDEN_IOS \(route) \(String(decoding: data ?? Data(), as: UTF8.self))")
      }
    }
    if ProcessInfo.processInfo.environment["AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN"] == "1" {
      if let dir = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] {
        let data = try JSONSerialization.data(
          withJSONObject: live, options: [.sortedKeys, .prettyPrinted])
        try data.write(
          to: URL(fileURLWithPath: dir).appendingPathComponent(
            "mobile_layout_bounds_golden.ios.json"))
      }
      printLive()
      // Fails, as the corpus generators do in update mode, so the run keeps its log and outputs.
      XCTFail("AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN=1: wrote the ios section")
      return
    }
    let golden = try loadJSON("conformance/testdata/mobile_layout_bounds_golden.json")
    let allowRoot = try loadJSON("conformance/testdata/mobile_layout_bounds_allowlist.json")
    let allowlist = allowRoot["divergences"] as? [String: Any] ?? [:]
    let routes = golden["routes"] as? [String: Any] ?? [:]
    var stale: [String] = []
    var diverged: [String] = []
    var divergedKeys = Set<String>()
    var compared = 0
    func arr(_ v: Any?) -> [Double]? {
      (v as? [Any])?.compactMap { ($0 as? NSNumber)?.doubleValue }
    }
    for route in run.routeOrder {
      let g = routes[route] as? [String: Any] ?? [:]
      let own = g["ios"] as? [String: Any] ?? [:]
      let android = g["android"] as? [String: Any] ?? [:]
      let liveRoute = live[route] ?? [:]
      for nodeId in Set(own.keys).union(liveRoute.keys).sorted() {
        let a = liveRoute[nodeId]
        let b = arr(own[nodeId])
        if let a, let b, a.count == 4, b.count == 4,
          (0..<4).allSatisfy({ abs(a[$0] - b[$0]) <= Self.goldenSelfTolerance })
        {
          continue
        }
        stale.append("\(route)/\(nodeId): golden=\(b ?? []) live=\(a ?? [])")
      }
      for (nodeId, a) in liveRoute.sorted(by: { $0.key < $1.key }) {
        guard let b = arr(android[nodeId]), b.count == 4 else { continue }
        compared += 1
        let dx = abs(a[0] - b[0])
        let dy = abs(a[1] - b[1])
        let dw = abs(a[2] - b[2])
        let dh = abs(a[3] - b[3])
        if dx > Self.mobileXWTolerance || dw > Self.mobileXWTolerance
          || dy > Self.mobileYHTolerance || dh > Self.mobileYHTolerance
        {
          let key = "\(route)/\(nodeId)"
          divergedKeys.insert(key)
          if allowlist[key] == nil { diverged.append("\(key): ios=\(a) android=\(b)") }
        }
      }
    }
    let fixed = allowlist.keys.filter { !divergedKeys.contains($0) }.sorted()
    print(
      "IOS vs ANDROID container bounds: compared=\(compared) diverged=\(divergedKeys.count) "
        + "(allowlisted=\(divergedKeys.count - diverged.count))")
    if !stale.isEmpty { printLive() }
    XCTAssertTrue(
      stale.isEmpty,
      "mobile_layout_bounds_golden.json's ios section is stale (see MOBILE_BOUNDS_GOLDEN_IOS):\n"
        + stale.prefix(40).joined(separator: "\n"))
    XCTAssertGreaterThanOrEqual(compared, Self.mobileComparedFloor)
    XCTAssertTrue(
      diverged.isEmpty,
      "iOS and Android container bounds diverge:\n" + diverged.joined(separator: "\n"))
    XCTAssertTrue(
      fixed.isEmpty,
      "mobile_layout_bounds_allowlist.json entries that no longer diverge (delete them):\n"
        + fixed.joined(separator: "\n"))
  }

  // MARK: - Error boundaries

  private func dp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.dp = value
    return d
  }

  private func node(
    _ id: String, _ type: Aetherux_Protocol_NodeType, width: Float? = nil,
    height: Float? = nil, children: [Aetherux_Protocol_UINode] = []
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = type
    if let width { n.layoutStyle.width = dp(width) }
    if let height { n.layoutStyle.height = dp(height) }
    n.children = children
    return n
  }

  /// Corpus case 65 plus a FALLBACK: a 360x100 row holding a 50x50 box and an ERROR_BOUNDARY
  /// `eb` around 60x50 and 70x50 boxes and a FALLBACK `fb` holding an 80x50 box.
  private func errorBoundaryScreen() throws -> Data {
    let fallback = node("fb", .fallback, children: [node("f", .box, width: 80, height: 50)])
    let boundary = node(
      "eb", .errorBoundary,
      children: [
        node("b", .box, width: 60, height: 50), node("c", .box, width: 70, height: 50), fallback,
      ])
    var row = node(
      "row", .stack, width: 360, height: 100,
      children: [node("a", .box, width: 50, height: 50), boundary])
    row.layoutStyle.direction = .horizontal
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = row
    return TestLinker.link(screen)
  }

  /// `sys.error_boundaries` decides what an ERROR_BOUNDARY shows (README §7 rule 4e): its
  /// primary children, or only its FALLBACK.
  func testErrorBoundaryHonoursErroredState() throws {
    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    defer { PerfFlags.captureLayoutBounds = prevCapture }
    let window = UIWindow(frame: Self.viewportBounds)
    let host = UIHostingController(rootView: AnyView(EmptyView()))
    host.sizingOptions = []
    host.view.frame = Self.viewportBounds
    window.rootViewController = host
    window.makeKeyAndVisible()
    let data = try errorBoundaryScreen()

    let healthy = try measureScreenBounds(screenData: data, window: window, hostingController: host)
      .bounds
    XCTAssertNotNil(healthy["b"])
    XCTAssertNotNil(healthy["c"])
    XCTAssertNil(healthy["f"], "a healthy boundary hides its FALLBACK")

    let errored = try measureScreenBounds(
      screenData: data, window: window, hostingController: host,
      state: ["sys.error_boundaries": "other eb"]
    ).bounds
    XCTAssertNil(errored["b"], "an errored boundary hides its primary children")
    XCTAssertNil(errored["c"])
    XCTAssertNotNil(errored["f"])
  }

  // MARK: - Resolving flexible lengths

  /// CSS Flexbox §9.7 step 4d/e freezes by the sign of the *total* violation. In a 300-wide row,
  /// `a` (grow 1, automatic minimum 200 from its child) and `b` (grow 1, max-width 50) each get
  /// 150 first: `a` violates its minimum by +50, `b` its maximum by -100. The total is negative,
  /// so only `b` freezes (at 50) and `a` takes the remaining 250 -- not 200 with 50 left unused.
  func testFlexFreezesOnlyTheViolatorsOfTheTotalViolationsSign() throws {
    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    defer { PerfFlags.captureLayoutBounds = prevCapture }
    let window = UIWindow(frame: Self.viewportBounds)
    let host = UIHostingController(rootView: AnyView(EmptyView()))
    host.sizingOptions = []
    host.view.frame = Self.viewportBounds
    window.rootViewController = host
    window.makeKeyAndVisible()

    var a = node("a", .stack, height: 50, children: [node("a_child", .box, width: 200, height: 50)])
    a.layoutStyle.direction = .horizontal
    a.layoutStyle.flexGrow = 1
    var b = node("b", .box, height: 50)
    b.layoutStyle.flexGrow = 1
    b.layoutStyle.maxWidth = dp(50)
    var row = node("row", .stack, width: 300, height: 100, children: [a, b])
    row.layoutStyle.direction = .horizontal
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = row

    let bounds = try measureScreenBounds(
      screenData: TestLinker.link(screen), window: window, hostingController: host
    ).bounds
    let aRect = try XCTUnwrap(bounds["a"])
    let bRect = try XCTUnwrap(bounds["b"])
    XCTAssertEqual(Double(aRect.width), 250, accuracy: 1)
    XCTAssertEqual(Double(bRect.width), 50, accuracy: 1)
    XCTAssertEqual(Double(bRect.x), 250, accuracy: 1)
  }

  /// `display: none` removes a node as `hidden` does, and lets it back in when the style changes:
  /// the desktop and mobile shells of one screen, of which `@media` rules show one at a time.
  func testDisplayNoneIsNotRenderedAndFollowsStyleChanges() throws {
    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    LayoutBoundsRegistry.clear()
    defer {
      PerfFlags.captureLayoutBounds = prevCapture
      LayoutBoundsRegistry.clear()
    }

    func shell(_ name: String) -> Aetherux_Protocol_UINode {
      var value = Google_Api_Expr_V1alpha1_Expr()
      value.identExpr.name = "\(name)_display"
      var display = Aetherux_Protocol_StyleOverride()
      display.field = .display
      display.value = value
      var shell = node(
        name, .stack, width: 300, height: 200,
        children: [node("\(name)_child", .box, width: 100, height: 50)])
      shell.styleOverrides = [display]
      return shell
    }
    var always = node("static_none", .box, width: 100, height: 50)
    always.layoutStyle.display = .none
    var root = node(
      "screen", .stack, width: 300, height: 600,
      children: [always, shell("desktop"), shell("mobile")])
    root.layoutStyle.direction = .vertical
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root

    let stateStore = StateStore()
    stateStore.setState(key: "desktop_display", value: "none")
    stateStore.setState(key: "mobile_display", value: "flex")
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())

    let window = UIWindow(frame: Self.viewportBounds)
    let hosting = UIHostingController(
      rootView: AnyView(
        AetherHost(viewportState: viewport, stateStore: stateStore, trust: .hostOwned)
          .environment(\.aetherReduceMotion, true)
          .frame(width: Self.viewportBounds.width, height: Self.viewportBounds.height)
          .coordinateSpace(name: "aether_viewport_root")
          .ignoresSafeArea()
      )
    )
    hosting.sizingOptions = []
    hosting.view.frame = Self.viewportBounds
    window.rootViewController = hosting
    window.makeKeyAndVisible()

    func assertOnlyShell(_ shown: String, gone: String) throws {
      for _ in 0..<4 {
        hosting.view.setNeedsLayout()
        hosting.view.layoutIfNeeded()
        GoldenRoutes.settle(0.02)
      }
      let bounds = LayoutBoundsRegistry.snapshot()
      XCTAssertNil(bounds["static_none"])
      XCTAssertNil(bounds[gone])
      XCTAssertNil(bounds["\(gone)_child"])
      XCTAssertNotNil(bounds["\(shown)_child"])
      // The hidden shell takes no room, so the other one starts at the top.
      XCTAssertEqual(Double(try XCTUnwrap(bounds[shown]).y), 0, accuracy: 1)
    }
    try assertOnlyShell("mobile", gone: "desktop")

    for (shown, gone) in [("desktop", "mobile"), ("mobile", "desktop")] {
      // Bounds outlive the views that recorded them.
      LayoutBoundsRegistry.clear()
      stateStore.setState(key: "\(shown)_display", value: "flex")
      stateStore.setState(key: "\(gone)_display", value: "none")
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      try assertOnlyShell(shown, gone: gone)
    }
  }

  /// A layout applied before `AetherHost` mounts answers its `@media` queries for an unknown window
  /// size (`0`). Mounting into an iPad `1024x800` `UIHostingController` and calling
  /// `layoutIfNeeded()` with zero `RunLoop` delay must render ONLY the desktop shell on frame 1 —
  /// never mounting the phone shell even transiently.
  func testMediaQueriesUseIPadWindowSizeInUnmaskedFirstFrame() throws {
    try assertIPadFirstFrameMediaQueries(storedWidth: nil, storedHeight: nil)
  }

  /// The same unmasked frame-1 guarantee holds when the store still carries an earlier phone size
  /// (e.g. reused store or stale pre-mount dimensions).
  func testMediaQueriesUseIPadWindowSizeInUnmaskedFirstFrameOverStalePhoneSize() throws {
    try assertIPadFirstFrameMediaQueries(storedWidth: "375", storedHeight: "812")
  }

  private func assertIPadFirstFrameMediaQueries(
    storedWidth: String?,
    storedHeight: String?
  ) throws {
    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    LayoutBoundsRegistry.clear()
    defer {
      PerfFlags.captureLayoutBounds = prevCapture
      LayoutBoundsRegistry.clear()
    }

    let mediaKey = "sys.media.ipad_first_frame"
    var widthIdent = Google_Api_Expr_V1alpha1_Expr()
    widthIdent.identExpr.name = "sys.viewportWidth"
    var threshold = Google_Api_Expr_V1alpha1_Expr()
    threshold.constExpr.doubleValue = 768.0
    var atLeast768 = Google_Api_Expr_V1alpha1_Expr()
    atLeast768.callExpr.function = "_>=_"
    atLeast768.callExpr.args = [widthIdent, threshold]

    var mediaIdent = Google_Api_Expr_V1alpha1_Expr()
    mediaIdent.identExpr.name = mediaKey

    var flexStr = Google_Api_Expr_V1alpha1_Expr()
    flexStr.constExpr.stringValue = "flex"
    var noneStr = Google_Api_Expr_V1alpha1_Expr()
    noneStr.constExpr.stringValue = "none"

    func shell(_ name: String, showOnTablet: Bool) -> Aetherux_Protocol_UINode {
      var condDisplay = Google_Api_Expr_V1alpha1_Expr()
      condDisplay.callExpr.function = "_?_:_"
      condDisplay.callExpr.args = showOnTablet
        ? [mediaIdent, flexStr, noneStr]
        : [mediaIdent, noneStr, flexStr]
      var display = Aetherux_Protocol_StyleOverride()
      display.field = .display
      display.value = condDisplay
      var shell = node(
        name, .stack, width: 300, height: 200,
        children: [node("\(name)_child", .box, width: 100, height: 50)])
      shell.styleOverrides = [display]
      return shell
    }

    var labelBinding = Aetherux_Protocol_StateBinding()
    labelBinding.key = "text"
    labelBinding.ast = mediaIdent
    var statusLabel = node("status_label", .text, width: 100, height: 24)
    statusLabel.stateBindings = [labelBinding]

    var scopeIdent = Google_Api_Expr_V1alpha1_Expr()
    scopeIdent.identExpr.name = "scope_mounted"
    var scopeBinding = Aetherux_Protocol_StateBinding()
    scopeBinding.key = "text"
    scopeBinding.ast = scopeIdent
    var scopeLabel = node("scope_label", .text, width: 100, height: 24)
    scopeLabel.stateBindings = [scopeBinding]

    var mountCmd = Aetherux_Protocol_Command()
    mountCmd.type = .setState
    mountCmd.setStateParams.key = "scope_mounted"
    mountCmd.setStateParams.value.stringValue = "yes"
    var mountAction = Aetherux_Protocol_Action()
    mountAction.commands = [mountCmd]
    var scope = Aetherux_Protocol_LifecycleScope()
    scope.id = "tablet_mount_scope"
    scope.depth = 0
    scope.guard = mediaIdent
    scope.onMount = [mountAction]

    var root = node(
      "screen", .stack, width: 1024, height: 800,
      children: [
        shell("desktop", showOnTablet: true),
        shell("mobile", showOnTablet: false),
        statusLabel,
        scopeLabel,
      ])
    root.layoutStyle.direction = .vertical

    var mq = Aetherux_Protocol_MediaQuery()
    mq.key = mediaKey
    mq.query = "(min-width: 768px)"
    mq.fallback = atLeast768

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "ipad_first_frame"
    screen.root = root
    screen.mediaQueries = [mq]
    screen.lifecycleScopes = [scope]

    let stateStore = StateStore()
    let observableStore = ObservableStateStore(coreStore: stateStore)
    if let storedWidth { stateStore.setState(key: "sys.viewportWidth", value: storedWidth) }
    if let storedHeight { stateStore.setState(key: "sys.viewportHeight", value: storedHeight) }

    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())

    let vpBefore = viewport.getRawPointerOrZero()
    XCTAssertEqual(viewport.findNodeById("status_label")?.textValueStr(vp: vpBefore), "false")

    let iPadBounds = CGRect(x: 0, y: 0, width: 1024, height: 800)
    let window = UIWindow(frame: iPadBounds)
    let hosting = UIHostingController(
      rootView: AnyView(
        AetherHost(viewportState: viewport, stateStore: stateStore, trust: .hostOwned)
          .environment(\.aetherReduceMotion, true)
          .frame(width: iPadBounds.width, height: iPadBounds.height)
          .coordinateSpace(name: "aether_viewport_root")
          .ignoresSafeArea()
      )
    )
    hosting.sizingOptions = []
    hosting.view.frame = iPadBounds
    window.rootViewController = hosting
    window.makeKeyAndVisible()
    hosting.view.setNeedsLayout()
    // Explicitly NO RunLoop.current.run(...) here: assert frame 1 itself without masking it.
    hosting.view.layoutIfNeeded()
    CATransaction.flush()

    let vpAfter = viewport.getRawPointerOrZero()
    XCTAssertEqual(stateStore.getState(key: mediaKey), "true")
    XCTAssertEqual(viewport.findNodeById("status_label")?.textValueStr(vp: vpAfter), "true")
    let frame1Bounds = LayoutBoundsRegistry.snapshot()
    XCTAssertNotNil(frame1Bounds["desktop_child"], "Frame 1 on 1024x800 must render desktop_child")
    XCTAssertNil(frame1Bounds["mobile"], "Frame 1 on 1024x800 must never render mobile shell")
    XCTAssertNil(frame1Bounds["mobile_child"], "Frame 1 on 1024x800 must never render mobile_child")

    // Verify dynamic resize to phone size switches to mobile cleanly, and that lifecycle scope
    // writes + ObservableStateStore updates were delivered rather than swallowed on appear.
    GoldenRoutes.settle(0.05)
    XCTAssertEqual(observableStore.getState(key: mediaKey), "true")
    XCTAssertEqual(stateStore.getState(key: "scope_mounted"), "yes")
    XCTAssertEqual(viewport.findNodeById("scope_label")?.textValueStr(vp: vpAfter), "yes")
    let phoneBounds = CGRect(x: 0, y: 0, width: 375, height: 812)
    window.frame = phoneBounds
    hosting.rootView = AnyView(
      AetherHost(viewportState: viewport, stateStore: stateStore, trust: .hostOwned)
        .environment(\.aetherReduceMotion, true)
        .frame(width: phoneBounds.width, height: phoneBounds.height)
        .coordinateSpace(name: "aether_viewport_root")
        .ignoresSafeArea()
    )
    hosting.view.frame = phoneBounds
    hosting.view.setNeedsLayout()
    hosting.view.layoutIfNeeded()
    GoldenRoutes.settle(0.05)

    // Verify `onGeometryChange` updated both the store and live viewport tree to phone layout.
    XCTAssertEqual(stateStore.getState(key: mediaKey), "false")
    XCTAssertEqual(viewport.findNodeById("status_label")?.textValueStr(vp: vpAfter), "false")

    // Re-measure the settled 375x812 tree cleanly (`BoundsCaptureModifier` only records visible
    // views; forcing a fresh pass via `.id` after clearing guarantees pre-resize `desktop` bounds
    // do not leak into `phoneSnapshot`).
    LayoutBoundsRegistry.clear()
    hosting.rootView = AnyView(
      AetherHost(viewportState: viewport, stateStore: stateStore, trust: .hostOwned)
        .environment(\.aetherReduceMotion, true)
        .id("phone_settled")
        .frame(width: phoneBounds.width, height: phoneBounds.height)
        .coordinateSpace(name: "aether_viewport_root")
        .ignoresSafeArea()
    )
    hosting.view.setNeedsLayout()
    hosting.view.layoutIfNeeded()
    CATransaction.flush()

    let phoneSnapshot = LayoutBoundsRegistry.snapshot()
    XCTAssertNotNil(phoneSnapshot["mobile_child"], "Resize to 375x812 must render mobile_child")
    XCTAssertNil(phoneSnapshot["desktop"], "Resize to 375x812 must hide desktop shell")
  }

  /// Renders every corpus case and golden route in `mode`, prints the report, and returns the
  /// totals (`tolerance` points per edge for Tier A and Tier B's 1pt counts), or nil when the
  /// corpus is missing. Restores the perf flags afterwards.
  private func evaluateCorpus(mode: RenderMode, tolerance: Double) throws -> CorpusResult? {
    guard
      let corpusURL = GoldenRoutes.runfileURL(
        suffix: "conformance/testdata/flex_layout_corpus.json")
    else {
      XCTFail("conformance/testdata/flex_layout_corpus.json not found in TEST_SRCDIR")
      return nil
    }
    let corpusData = try Data(contentsOf: corpusURL)
    let corpus = try JSONDecoder().decode(CorpusFile.self, from: corpusData)

    let window = UIWindow(frame: Self.viewportBounds)
    let hostingController = UIHostingController(rootView: AnyView(EmptyView()))
    hostingController.sizingOptions = []
    hostingController.view.frame = Self.viewportBounds
    window.rootViewController = hostingController
    window.makeKeyAndVisible()
    hostingController.view.setNeedsLayout()
    hostingController.view.layoutIfNeeded()

    let restore = applyMode(mode)
    defer { restore() }

    var result = CorpusResult()
    result.cases = corpus.cases.count
    var tierATotalNodes = 0

    print("\n================================================================================")
    print(
      "IOS SWIFTUI [\(mode.rawValue)] vs WEB CSS — TIER A: SYNTHETIC FLEXBOX CORPUS (\(corpus.cases.count) CASES)"
    )
    print("================================================================================")

    for c in corpus.cases {
      guard let pbData = Data(base64Encoded: c.screen_pb_base64) else {
        XCTFail("Invalid base64 in case \(c.id)")
        continue
      }
      let iosBounds = try measureScreenBounds(
        screenData: TestLinker.link(pbData), window: window, hostingController: hostingController
      ).bounds
      result.tierABounds[c.id] = iosBounds

      var caseMaxDelta: Double = 0.0
      var casePassed = true
      var nodeDiffs: [String] = []

      for nodeId in c.node_order {
        guard let webRect = c.web_bounds[nodeId] else { continue }
        tierATotalNodes += 1
        if let iosRect = iosBounds[nodeId] {
          let maxD = Self.maxDelta(iosRect, webRect)
          caseMaxDelta = max(caseMaxDelta, maxD)
          if maxD <= tolerance {
            result.tierAMatched += 1
          } else {
            casePassed = false
            nodeDiffs.append(
              "    - [\(nodeId)] Web=\(fmtWebRect(webRect)) | iOS=\(fmtRect(iosRect))")
          }
        } else {
          casePassed = false
          caseMaxDelta = .infinity
          nodeDiffs.append("    - [\(nodeId)] Web=\(fmtWebRect(webRect)) | iOS=MISSING")
        }
      }
      if casePassed { result.tierAPassed += 1 }
      print(
        String(
          format: "[%@] %-34@ (%-15@) max_delta=%.2fpt",
          casePassed ? "PASS" : "FAIL",
          c.id as NSString,
          c.category as NSString,
          caseMaxDelta
        )
      )
      for diff in nodeDiffs { print(diff) }
    }

    print(
      String(
        format: "TIER A SUMMARY [%@]: %d / %d cases passed, %d / %d nodes within <=%.1fpt",
        mode.rawValue, result.tierAPassed, corpus.cases.count, result.tierAMatched,
        tierATotalNodes, tolerance))

    // =========================================================================
    // Tier B: 18 Golden Routes
    // =========================================================================
    var structWeb = 0
    var struct1pt = 0
    var leafWeb = 0

    print("================================================================================")
    print("IOS SWIFTUI [\(mode.rawValue)] vs WEB CSS — TIER B: 18 GOLDEN ROUTES (360x640)")
    print("================================================================================")

    for r in corpus.golden_routes {
      let (_, routeData) = try GoldenRoutes.load(suffix: r.suffix)
      // The route's tokens replaced the active font mode's; without this every golden route after
      // the first drew in the system font instead of the shared test fonts.
      useFonts(activeFontMode)
      let measured = try measureScreenBounds(
        screenData: routeData, window: window, hostingController: hostingController)
      let iosBounds = measured.bounds
      result.flatNodes += measured.flatNodes
      result.routeOrder.append(r.route_name)
      result.routeBounds[r.route_name] = iosBounds
      result.routeContainers[r.route_name] = r.container_ids
      result.routeLeaves[r.route_name] = r.leaf_ids

      var rCap = 0
      var r1 = 0
      var rW1 = 0
      var rY2 = 0
      var rH2 = 0
      var rLeafCap = 0
      var rLeaf2 = 0
      var sampleStructDiffs: [String] = []

      for nodeId in r.container_ids {
        guard let webRect = r.web_bounds[nodeId] else { continue }
        structWeb += 1
        guard let iosRect = iosBounds[nodeId] else { continue }
        rCap += 1
        let dx = abs(Double(iosRect.x) - webRect.x)
        let dy = abs(Double(iosRect.y) - webRect.y)
        let dw = abs(Double(iosRect.width) - webRect.width)
        let dh = abs(Double(iosRect.height) - webRect.height)
        let maxD = max(max(dx, dy), max(dw, dh))
        if dx <= tolerance { result.structX += 1 }
        if dw <= tolerance {
          result.structWidth += 1
          rW1 += 1
        }
        if dy <= 2.0 {
          result.structY2 += 1
          rY2 += 1
        }
        if dh <= 2.0 {
          result.structHeight2 += 1
          rH2 += 1
        }
        if maxD <= tolerance {
          r1 += 1
          struct1pt += 1
        } else if sampleStructDiffs.count < 5 {
          sampleStructDiffs.append(
            "      [\(nodeId) (STRUCT)] Web=\(fmtWebRect(webRect)) | iOS=\(fmtRect(iosRect))")
        }
      }
      result.structCaptured += rCap

      for nodeId in r.leaf_ids {
        guard let webRect = r.web_bounds[nodeId] else { continue }
        leafWeb += 1
        guard let iosRect = iosBounds[nodeId] else { continue }
        rLeafCap += 1
        if abs(Double(iosRect.x) - webRect.x) <= 2.0 { result.leafX2 += 1 }
        if abs(Double(iosRect.y) - webRect.y) <= 2.0 { result.leafY2 += 1 }
        if abs(Double(iosRect.width) - webRect.width) <= 2.0 {
          result.leafWidth2 += 1
        } else {
          print(
            "LEAF_DIFF \(mode) \(r.route_name)/\(nodeId) web=\(fmtWebRect(webRect)) ios=\(fmtRect(iosRect))"
          )
        }
        if abs(Double(iosRect.height) - webRect.height) <= 2.0 { result.leafHeight2 += 1 }
        if Self.maxDelta(iosRect, webRect) <= 2.0 {
          result.leafWithin2 += 1
          rLeaf2 += 1
        }
      }
      result.leafCaptured += rLeafCap

      print(
        String(
          format:
            "%-26@ | struct %4d cap, %4d <=1pt, W %4d, Y %4d, H %4d | leaf %4d/%-4d <=2pt | flat %d",
          r.route_name as NSString, rCap, r1, rW1, rY2, rH2, rLeaf2, rLeafCap, measured.flatNodes))
      for s in sampleStructDiffs { print(s) }
    }

    print("--------------------------------------------------------------------------------")
    print(
      "TIER B TOTAL STRUCTURAL [\(mode.rawValue)]: captured=\(result.structCaptured)/\(structWeb), "
        + "<=1pt=\(struct1pt), W<=1pt=\(result.structWidth), X<=1pt=\(result.structX), "
        + "Y<=2pt=\(result.structY2), H<=2pt=\(result.structHeight2)")
    print(
      "TIER B TOTAL LEAF [\(mode.rawValue)]: captured=\(result.leafCaptured)/\(leafWeb), "
        + "<=2pt=\(result.leafWithin2), X<=2pt=\(result.leafX2), Y<=2pt=\(result.leafY2), "
        + "W<=2pt=\(result.leafWidth2), H<=2pt=\(result.leafHeight2); "
        + "flat-canvas nodes=\(result.flatNodes)")
    print("================================================================================\n")
    return result
  }

  /// Regression test for Lesson 01 `object-fit: cover` image filling (`n_ALyAdF`) and Lesson 02
  /// reactive counter text centering (`badge_counter_text`) and greeting baseline alignment
  /// (`Hello,` + `Stranger`).
  func testLesson01And02_imageCoverAndTextAlignmentParity() throws {
    XCTAssertEqual(resolveContentMode("cover"), .fill)
    XCTAssertEqual(resolveContentMode("contain"), .fit)
    XCTAssertEqual(resolveContentMode("scale-down"), .fit)

    let r = try XCTUnwrap(try standardRun(fonts: .native))
    let bounds01 = try XCTUnwrap(r.routeBounds["01_layout_fundamentals"])
    let imgRect = try XCTUnwrap(bounds01["n_ALyAdF"])
    XCTAssertEqual(imgRect.width, 294.0, accuracy: 1.0, "bath.png must fill card width (294pt)")
    XCTAssertEqual(imgRect.height, 120.0, accuracy: 1.0, "bath.png must fill card height (120pt)")

    let bounds02 = try XCTUnwrap(r.routeBounds["02_interactive_states"])
    let counterText = try XCTUnwrap(bounds02["badge_counter_text"])
    XCTAssertEqual(
      counterText.width, 48.0, accuracy: 1.0,
      "badge_counter_text must span the full 48pt container width"
    )
    XCTAssertEqual(
      FastTextRenderProbe.placedWidth(for: "badge_counter_text"),
      48,
      "FastTextLayout.placeSubviews must shape badge_counter_text across 48px (not intrinsic 18px) so '0' centers"
    )

    let helloRect = try XCTUnwrap(bounds02["n_4eE1ax"])
    let strangerRect = try XCTUnwrap(bounds02["n_DV6Xpv"])
    XCTAssertEqual(
      helloRect.y, strangerRect.y, accuracy: 1.0,
      "'Hello,' and 'Stranger' must share the same vertical alignment"
    )
    XCTAssertEqual(
      helloRect.height, strangerRect.height, accuracy: 1.0,
      "'Hello,' and 'Stranger' must share the same 18pt line height"
    )
  }

  /// Regression test for Markdown Documentation (`/docs/*`) layout, scroll containers, drawer
  /// sidebar overflow, inline `<li>` text coalescing, and header control sizing on iOS using
  /// the real style-linked `compilers/md` golden routes (`01_prose_and_headings.pb` and
  /// `02_lists_and_tables.pb`).
  func testMarkdownDocs_layoutScrollDrawerAndHeaderParity() throws {
    let screen01 = try XCTUnwrap(
      TestLinker.goldenRoute("compilers/md/testdata/golden/01_prose_and_headings.pb"),
      "Expected linked 01_prose_and_headings.pb in route_goldens_native"
    )
    let screen02 = try XCTUnwrap(
      TestLinker.goldenRoute("compilers/md/testdata/golden/02_lists_and_tables.pb"),
      "Expected linked 02_lists_and_tables.pb in route_goldens_native"
    )

    let window = UIWindow(frame: Self.viewportBounds)
    let hosting = UIHostingController(rootView: AnyView(EmptyView()))
    window.rootViewController = hosting
    window.makeKeyAndVisible()

    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    defer { PerfFlags.captureLayoutBounds = prevCapture }

    for screenData in [screen01, screen02] {
      let measured = try measureScreenBounds(
        screenData: screenData, window: window, hostingController: hosting)
      let navRect = try XCTUnwrap(measured.bounds["ae_doc_nav_bar"])
      let layoutRect = try XCTUnwrap(measured.bounds["ae_doc_layout"])
      let mainRect = try XCTUnwrap(measured.bounds["ae_doc_main"])
      let hamburgerRect = try XCTUnwrap(measured.bounds["ae_doc_hamburger"])
      let pickerRect = try XCTUnwrap(measured.bounds["ae_doc_lang_picker"])

      XCTAssertEqual(
        navRect.height, 60.0, accuracy: 1.0,
        "ae_doc_nav_bar must keep its full 60pt height via aether-docs.css flex-shrink: 0"
      )
      XCTAssertGreaterThanOrEqual(
        layoutRect.y, navRect.y + navRect.height - 1.0,
        "ae_doc_layout must sit below ae_doc_nav_bar, never overlapping header buttons"
      )
      XCTAssertLessThanOrEqual(
        mainRect.height, Self.viewportBounds.height - navRect.height + 1.0,
        "ae_doc_main must be bounded to the viewport below ae_doc_nav_bar and scroll its content"
      )
      XCTAssertEqual(hamburgerRect.width, 32.0, accuracy: 1.0)
      XCTAssertEqual(hamburgerRect.height, 32.0, accuracy: 1.0)
      XCTAssertEqual(pickerRect.height, 32.0, accuracy: 1.0)
      XCTAssertGreaterThanOrEqual(
        pickerRect.y, navRect.y,
        "ae_doc_lang_picker must remain inside ae_doc_nav_bar and never clip off the top of the screen"
      )
    }
  }

  /// Regression test for `index.md`-shaped rich unordered lists (`07_doc_shell_navigation.pb`)
  /// where an outer `<li>` (`* **Native rendering**:`) contains inline runs followed by a nested
  /// `<ul>` of multi-line items. Verifies in both `.standard` and `.fastPath` modes that the
  /// nested `<ul>` spans the remaining row width (not clamped to `"Native rendering:"`) and that
  /// neither the nested `<li>` items nor the following outer `<li>` (`Extensibility`) shrink or
  /// overlap vertically.
  func testMarkdownRichNestedListExpandsFullWidthWithoutOverlap() throws {
    let screenData = try XCTUnwrap(
      TestLinker.goldenRoute("compilers/md/testdata/golden/07_doc_shell_navigation.pb"),
      "Expected linked 07_doc_shell_navigation.pb in route_goldens_native"
    )
    let window = UIWindow(frame: Self.viewportBounds)
    let hosting = UIHostingController(rootView: AnyView(EmptyView()))
    hosting.sizingOptions = []
    hosting.view.frame = Self.viewportBounds
    window.rootViewController = hosting
    window.makeKeyAndVisible()

    for mode in [RenderMode.standard, RenderMode.fastPath] {
      let restore = applyMode(mode)
      defer { restore() }

      let bounds = try measureScreenBounds(
        screenData: screenData, window: window, hostingController: hosting
      ).bounds

      let outerUl = try XCTUnwrap(bounds["n_fTqPRF"], "Missing outer <ul> in \(mode.rawValue)")
      let nestedUl = try XCTUnwrap(bounds["n_wjAzgh"], "Missing nested <ul> in \(mode.rawValue)")
      XCTAssertGreaterThanOrEqual(
        nestedUl.width, outerUl.width * 0.80,
        "[\(mode.rawValue)] nested <ul> (\(fmtRect(nestedUl))) must span >=80% of outer <ul> (\(fmtRect(outerUl))), not clamp to 'Native rendering:' inline width"
      )

      let outerLis = ["n_TJ85W8", "n_WVUf7Q", "n_Ju4RCC", "n_9KIDx5"]
      var prevOuter: LayoutRect?
      for liId in outerLis {
        let rect = try XCTUnwrap(bounds[liId], "Missing outer <li> \(liId) in \(mode.rawValue)")
        XCTAssertGreaterThanOrEqual(
          rect.height, 34.0,
          "[\(mode.rawValue)] outer <li> \(liId) must preserve multi-line height (\(fmtRect(rect)))"
        )
        if let prev = prevOuter {
          XCTAssertGreaterThanOrEqual(
            rect.y, prev.y + prev.height - 0.5,
            "[\(mode.rawValue)] outer <li> \(liId) (\(fmtRect(rect))) overlaps previous <li> (\(fmtRect(prev)))"
          )
        }
        prevOuter = rect
      }

      let extLi = try XCTUnwrap(bounds["n_9KIDx5"])
      XCTAssertGreaterThanOrEqual(
        extLi.y, nestedUl.y + nestedUl.height - 0.5,
        "[\(mode.rawValue)] 'Extensibility' <li> (\(fmtRect(extLi))) must sit below nested <ul> (\(fmtRect(nestedUl)))"
      )

      let nestedLis = ["n_a9hPkK", "n_BLKdM4", "n_oBfVpJ", "n_KrkilO", "n_nfriSS"]
      var prevNested: LayoutRect?
      for liId in nestedLis {
        let rect = try XCTUnwrap(bounds[liId], "Missing nested <li> \(liId) in \(mode.rawValue)")
        XCTAssertGreaterThanOrEqual(
          rect.height, 34.0,
          "[\(mode.rawValue)] nested <li> \(liId) must wrap cleanly without vertical compression (\(fmtRect(rect)))"
        )
        if let prev = prevNested {
          XCTAssertGreaterThanOrEqual(
            rect.y, prev.y + prev.height - 0.5,
            "[\(mode.rawValue)] nested <li> \(liId) (\(fmtRect(rect))) overlaps previous nested <li> (\(fmtRect(prev)))"
          )
        }
        prevNested = rect
      }
    }
  }

  /// End-to-end UIKit hit-test and interaction parity test for the Markdown doc shell
  /// (`07_doc_shell_navigation.pb`) mounted inside `AetherHost`:
  /// 1. Static stroke-rounded SVGs inside header buttons (`Copy`, `Theme`, `Search`) and drawer
  ///    accordion chevrons (`ae_sb_m_chv_0`) report `svgNodeUsesPointer == false` and pass UIKit
  ///    `window.hitTest` straight through to the enclosing interactive responder instead of a
  ///    pointer-capturing `CGDrawingView`.
  /// 2. Tapping `Copy`, `Theme` (propagating `sys.theme` <-> `sys.is_dark`), `Search`, `Hamburger`,
  ///    and the drawer accordion header/chevron updates state and opens/collapses the expected UI.
  func testMarkdownDocShellHeaderButtonsAndDrawerChevronsHitTestAndDispatch() throws {
    let screenData = try XCTUnwrap(
      TestLinker.goldenRoute("compilers/md/testdata/golden/07_doc_shell_navigation.pb"),
      "Expected linked 07_doc_shell_navigation.pb in route_goldens_native"
    )
    let prevAnimations = UIView.areAnimationsEnabled
    UIView.setAnimationsEnabled(false)
    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    LayoutBoundsRegistry.clear()
    defer {
      PerfFlags.captureLayoutBounds = prevCapture
      LayoutBoundsRegistry.clear()
      UIView.setAnimationsEnabled(prevAnimations)
    }

    let stateStore = StateStore()
    let viewport = AetherHostState()
    defer { withExtendedLifetime(viewport) {} }
    try applySerializedLayout(bytes: screenData, viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)

    for svgId in [
      "ae_doc_copy_md_btn_icon_copy",
      "ae_doc_theme_icon_moon",
      "ae_doc_search_trigger_icon",
      "ae_sb_m_chv_0",
    ] {
      let svgNode = upbFindById(vp: vp, id: svgId)
      XCTAssertTrue(svgNode.isValid, "Expected SVG node \(svgId) in arena")
      XCTAssertFalse(
        svgNodeUsesPointer(node: svgNode, vp: vp),
        "\(svgId) does not reference pointer state and must not attach a simultaneous DragGesture"
      )
    }

    let window = UIWindow(frame: Self.viewportBounds)
    let hosting = UIHostingController(
      rootView: AnyView(
        AetherHost(
          viewportState: viewport,
          stateStore: stateStore,
          trust: .hostOwned
        )
        .environment(\.aetherReduceMotion, true)
        .frame(width: Self.viewportBounds.width, height: Self.viewportBounds.height)
        .coordinateSpace(name: "aether_viewport_root")
        .ignoresSafeArea()
      )
    )
    hosting.sizingOptions = []
    hosting.view.frame = Self.viewportBounds
    window.rootViewController = hosting
    window.makeKeyAndVisible()

    func settleLayout() {
      let view: UIView = hosting.view
      for _ in 0..<4 {
        view.setNeedsLayout()
        view.layoutIfNeeded()
        CATransaction.flush()
        _ = CFRunLoopRunInMode(CFRunLoopMode.defaultMode, 0.005, true)
      }
      GoldenRoutes.settle(0.02)
      view.setNeedsLayout()
      view.layoutIfNeeded()
      CATransaction.flush()
    }
    settleLayout()

    let initialBounds = LayoutBoundsRegistry.snapshot()
    for (btnId, iconId) in [
      ("ae_doc_copy_md_btn", "ae_doc_copy_md_btn_icon_copy"),
      ("ae_doc_theme_toggle", "ae_doc_theme_icon_moon"),
      ("ae_doc_search_trigger", "ae_doc_search_trigger_icon"),
    ] {
      let btnRect = try XCTUnwrap(initialBounds[btnId], "Missing bounds for \(btnId)")
      let iconRect = try XCTUnwrap(initialBounds[iconId], "Missing bounds for \(iconId)")
      let iconCenter = CGPoint(
        x: iconRect.x + iconRect.width / 2, y: iconRect.y + iconRect.height / 2)
      let btnEdge = CGPoint(x: btnRect.x + 2, y: btnRect.y + btnRect.height / 2)
      let iconHit = try XCTUnwrap(
        window.hitTest(iconCenter, with: nil), "Hit-test returned nil at \(iconId) center")
      let btnHit = try XCTUnwrap(
        window.hitTest(btnEdge, with: nil), "Hit-test returned nil at \(btnId) edge")
      XCTAssertFalse(
        String(describing: type(of: iconHit)).contains("CGDrawingView"),
        "\(iconId) must be hit-test transparent, not intercepted by \(type(of: iconHit))"
      )
      XCTAssertTrue(
        iconHit === btnHit,
        "Tapping \(iconId) (\(type(of: iconHit))) must hit the same responder as \(btnId) (\(type(of: btnHit)))"
      )
    }

    let actionEnv = FlatActionEnv(
      viewportState: viewport,
      stateStore: stateStore,
      activeNamespace: "default_static",
      routeTrust: .hostOwned
    )
    func tapNode(_ id: String) {
      let n = upbFindById(vp: vp, id: id)
      XCTAssertTrue(n.isValid, "Expected node \(id) in arena")
      XCTAssertTrue(
        FlatNodeActions.click(env: actionEnv, vp: vp, handle: n.handle),
        "Expected \(id) click to be handled"
      )
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      settleLayout()
    }

    // 1. Copy Markdown URL button
    tapNode("ae_doc_copy_md_btn")
    XCTAssertEqual(stateStore.getState(key: "__ae_doc_copied_page_md"), "true")

    // 2. Theme toggle button: updates sys.theme AND synchronizes sys.is_dark for native surfaces
    tapNode("ae_doc_theme_toggle")
    XCTAssertEqual(stateStore.getState(key: "sys.theme"), "dark")
    XCTAssertEqual(stateStore.getState(key: "sys.is_dark"), "true")
    tapNode("ae_doc_theme_toggle")
    XCTAssertEqual(stateStore.getState(key: "sys.theme"), "light")
    XCTAssertEqual(stateStore.getState(key: "sys.is_dark"), "false")

    // 3. Search trigger opens the modal card, then closes cleanly
    tapNode("ae_doc_search_trigger")
    XCTAssertEqual(stateStore.getState(key: "__ae_doc_search_modal_open"), "true")
    let searchBounds = LayoutBoundsRegistry.snapshot()
    let searchCard = try XCTUnwrap(
      searchBounds["ae_doc_search_card"], "Expected ae_doc_search_card when search modal is open")
    XCTAssertGreaterThan(searchCard.width, 200.0)
    XCTAssertGreaterThan(searchCard.height, 80.0)

    stateStore.setState(key: "__ae_doc_search_modal_open", value: "false")
    _ = try viewport.applyDataUpdate(updates: ["__ae_doc_search_modal_open": "false"])
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    settleLayout()

    // 4. Hamburger opens mobile drawer; chevron hit-tests identically to accordion title text
    tapNode("ae_doc_hamburger")
    XCTAssertEqual(stateStore.getState(key: "__ae_doc_drawer_open"), "true")
    let drawerBounds = LayoutBoundsRegistry.snapshot()
    let hdrRect = try XCTUnwrap(drawerBounds["ae_sb_m_hdr_0"], "Missing drawer accordion header")
    let ttlRect = try XCTUnwrap(drawerBounds["ae_sb_m_ttl_0"], "Missing drawer accordion title")
    let chvRect = try XCTUnwrap(drawerBounds["ae_sb_m_chv_0"], "Missing drawer accordion chevron")
    let ovwRect = try XCTUnwrap(drawerBounds["ae_sb_m_lnk_0_0"], "Missing active Overview link")
    XCTAssertGreaterThan(hdrRect.width, 180.0)
    XCTAssertGreaterThan(ovwRect.height, 24.0)

    let ttlHit = try XCTUnwrap(
      window.hitTest(
        CGPoint(x: ttlRect.x + ttlRect.width / 2, y: ttlRect.y + ttlRect.height / 2), with: nil),
      "Hit-test returned nil at drawer title \(fmtRect(ttlRect))")
    let chvHit = try XCTUnwrap(
      window.hitTest(
        CGPoint(x: chvRect.x + chvRect.width / 2, y: chvRect.y + chvRect.height / 2), with: nil),
      "Hit-test returned nil at drawer chevron \(fmtRect(chvRect))")
    XCTAssertFalse(
      String(describing: type(of: chvHit)).contains("CGDrawingView"),
      "Drawer chevron SVG must not intercept touches in a CGDrawingView"
    )
    XCTAssertTrue(
      chvHit === ttlHit,
      "Tapping drawer chevron (\(type(of: chvHit))) must hit the same accordion responder as the title text (\(type(of: ttlHit)))"
    )

    tapNode("ae_sb_m_hdr_0")
    XCTAssertEqual(stateStore.getState(key: "__ae_doc_sidebar_group_0"), "false")

    hosting.rootView = AnyView(EmptyView())
    hosting.view.setNeedsLayout()
    hosting.view.layoutIfNeeded()
  }
}
