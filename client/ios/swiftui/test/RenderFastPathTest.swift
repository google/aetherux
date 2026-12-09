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

/// The renderer fast paths ported from Android: the packed `edgeKinds` inset reads, the
/// process-wide SVG path cache, the synchronous image memory hit and the memory-pressure hookup.
@MainActor
final class RenderFastPathTest: XCTestCase {

  /// The insets the renderer resolved before `edgeKinds`: every edge probed through the
  /// `has_dp` / `has_token_key` / `has_percentage` accessors.
  private func probedInsets(
    _ node: UpbNode, vp: Int64, viewportState: AetherHostState, parentSize: CGFloat?,
    isMargin: Bool, layoutDirection: LayoutDirection
  ) -> EdgeInsets {
    let s = viewportState
    let p = parentSize
    let top =
      isMargin
      ? node.marginTopCgFloat(vp: vp, viewportState: s, parentSize: p)
      : node.paddingTopCgFloat(vp: vp, viewportState: s, parentSize: p)
    let bottom =
      isMargin
      ? node.marginBottomCgFloat(vp: vp, viewportState: s, parentSize: p)
      : node.paddingBottomCgFloat(vp: vp, viewportState: s, parentSize: p)
    let left =
      isMargin
      ? node.marginLeftCgFloat(vp: vp, viewportState: s, parentSize: p)
      : node.paddingLeftCgFloat(vp: vp, viewportState: s, parentSize: p)
    let right =
      isMargin
      ? node.marginRightCgFloat(vp: vp, viewportState: s, parentSize: p)
      : node.paddingRightCgFloat(vp: vp, viewportState: s, parentSize: p)
    let start =
      isMargin
      ? node.marginStartCgFloat(vp: vp, viewportState: s, parentSize: p)
      : node.paddingStartCgFloat(vp: vp, viewportState: s, parentSize: p)
    let end =
      isMargin
      ? node.marginEndCgFloat(vp: vp, viewportState: s, parentSize: p)
      : node.paddingEndCgFloat(vp: vp, viewportState: s, parentSize: p)
    let isRtl = layoutDirection == .rightToLeft
    return EdgeInsets(
      top: top ?? 0, leading: (start ?? (isRtl ? right : left)) ?? 0, bottom: bottom ?? 0,
      trailing: (end ?? (isRtl ? left : right)) ?? 0)
  }

  private func dimension(_ kind: UInt64, _ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    switch kind {
    case UpbEdgeKinds.dp: d.dp = value
    case UpbEdgeKinds.token: d.tokenKey = "spacing.unknown_\(Int(value))"
    case UpbEdgeKinds.percentage: d.percentage = value / 100
    case UpbEdgeKinds.vw: d.vw = value / 100
    case UpbEdgeKinds.vh: d.vh = value / 100
    default: d.auto = true
    }
    return d
  }

  /// Edge insets whose six edges (left, top, right, bottom, start, end) use `kinds` in that order;
  /// `UpbEdgeKinds.none` leaves an edge unset.
  private func insets(_ kinds: [UInt64]) -> Aetherux_Protocol_EdgeInsets {
    var e = Aetherux_Protocol_EdgeInsets()
    for (edge, kind) in kinds.enumerated() where kind != UpbEdgeKinds.none {
      let d = dimension(kind, Float(4 * (edge + 1)))
      switch edge {
      case UpbEdgeKinds.left: e.left = d
      case UpbEdgeKinds.top: e.top = d
      case UpbEdgeKinds.right: e.right = d
      case UpbEdgeKinds.bottom: e.bottom = d
      case UpbEdgeKinds.start: e.start = d
      default: e.end = d
      }
    }
    return e
  }

  /// A STACK whose children cover every `DimensionValue` arm on every padding and margin edge,
  /// physical-only and logical-over-physical, plus a child with no insets at all.
  private func insetSampleRoot() -> Aetherux_Protocol_UINode {
    let n = UpbEdgeKinds.none
    let dp = UpbEdgeKinds.dp
    let tok = UpbEdgeKinds.token
    let pct = UpbEdgeKinds.percentage
    let auto = UpbEdgeKinds.auto
    let vw = UpbEdgeKinds.vw
    let vh = UpbEdgeKinds.vh
    let layouts: [(padding: [UInt64]?, margin: [UInt64]?)] = [
      (nil, nil),
      ([dp, dp, dp, dp, n, n], nil),
      (nil, [dp, tok, pct, auto, n, n]),
      ([pct, pct, pct, pct, pct, pct], [pct, n, pct, n, n, n]),
      ([tok, n, tok, n, dp, n], [auto, auto, n, n, n, auto]),
      ([vw, vh, dp, pct, n, tok], [vh, vw, tok, dp, pct, n]),
      ([n, n, n, n, dp, pct], [n, n, n, n, tok, dp]),
      ([dp, tok, pct, vw, vh, auto], [tok, pct, vw, vh, auto, dp]),
    ]
    var root = Aetherux_Protocol_UINode()
    root.id = "inset_root"
    root.type = .stack
    root.layoutStyle.direction = .vertical
    root.layoutStyle.padding = insets([dp, n, n, n, n, n])
    root.children = layouts.enumerated().map { index, layout in
      var child = Aetherux_Protocol_UINode()
      child.id = "inset_\(index)"
      child.type = .box
      if let padding = layout.padding { child.layoutStyle.padding = insets(padding) }
      if let margin = layout.margin { child.layoutStyle.margin = insets(margin) }
      return child
    }
    return root
  }

  /// Every padding and margin resolves to the same insets from one `edgeKinds` read as from
  /// probing each edge, in both layout directions and with and without a containing block for
  /// percentages, and the packed word reports every arm the tree sets.
  func testEdgeKindInsetsMatchPerEdgeProbes() throws {
    let viewportState = AetherHostState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = insetSampleRoot()
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: StateStore())
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    defer { withExtendedLifetime(viewportState) {} }

    var stack = [upbRoot(vp: vp)]
    var nodes = 0
    var seenKinds: [Bool: Set<UInt64>] = [false: [], true: []]
    while let node = stack.popLast() {
      nodes += 1
      let kinds = node.edgeKinds(vp: vp)
      for isMargin in [false, true] {
        let group = UpbEdgeKinds.group(kinds, isMargin: isMargin)
        for edge in UpbEdgeKinds.left...UpbEdgeKinds.end {
          seenKinds[isMargin]?.insert(UpbEdgeKinds.kind(ofEdge: edge, inGroup: group))
        }
        for direction in [LayoutDirection.leftToRight, .rightToLeft] {
          for parentSize in [nil, CGFloat(320)] {
            let packed = resolveNodeInsets(
              node: node, vp: vp, viewportState: viewportState, parentSize: parentSize,
              isMargin: isMargin, layoutDirection: direction)
            let probed = probedInsets(
              node, vp: vp, viewportState: viewportState, parentSize: parentSize,
              isMargin: isMargin, layoutDirection: direction)
            XCTAssertEqual(packed, probed, "\(node.id(vp: vp)) isMargin=\(isMargin) \(direction)")
          }
        }
        let probedPercentage =
          isMargin
          ? node.hasLayoutStyleMarginTopPercentage(vp: vp)
            || node.hasLayoutStyleMarginBottomPercentage(vp: vp)
            || node.hasLayoutStyleMarginLeftPercentage(vp: vp)
            || node.hasLayoutStyleMarginRightPercentage(vp: vp)
            || node.hasLayoutStyleMarginStartPercentage(vp: vp)
            || node.hasLayoutStyleMarginEndPercentage(vp: vp)
          : node.hasLayoutStylePaddingTopPercentage(vp: vp)
            || node.hasLayoutStylePaddingBottomPercentage(vp: vp)
            || node.hasLayoutStylePaddingLeftPercentage(vp: vp)
            || node.hasLayoutStylePaddingRightPercentage(vp: vp)
            || node.hasLayoutStylePaddingStartPercentage(vp: vp)
            || node.hasLayoutStylePaddingEndPercentage(vp: vp)
        XCTAssertEqual(
          node.hasPercentageEdge(vp: vp, isMargin: isMargin), probedPercentage,
          "\(node.id(vp: vp)) isMargin=\(isMargin)")
      }
      for i in 0..<node.childCount(vp: vp) { stack.append(node.child(vp: vp, index: i)) }
    }
    XCTAssertEqual(nodes, 9)
    // `vw` / `vh` edges read as `none`: only size constraints carry those arms, and insets ignore
    // them on both clients.
    let insetArms: Set<UInt64> = [
      UpbEdgeKinds.none, UpbEdgeKinds.dp, UpbEdgeKinds.token, UpbEdgeKinds.percentage,
      UpbEdgeKinds.auto,
    ]
    XCTAssertEqual(seenKinds[false], insetArms, "padding arms")
    XCTAssertEqual(seenKinds[true], insetArms, "margin arms")

    // Spot-check concrete values: `inset_1` pads 4/8/12/16 dp on left/top/right/bottom, and
    // `inset_3` pads 4%..24% of a 320pt containing block with logical start/end winning.
    let dpNode = try XCTUnwrap(viewportState.findNodeById("inset_1"))
    XCTAssertEqual(
      resolveNodeInsets(
        node: dpNode, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: false),
      EdgeInsets(top: 8, leading: 4, bottom: 16, trailing: 12))
    XCTAssertEqual(
      resolveNodeInsets(
        node: dpNode, vp: vp, viewportState: viewportState, parentSize: nil, isMargin: false,
        layoutDirection: .rightToLeft),
      EdgeInsets(top: 8, leading: 12, bottom: 16, trailing: 4))
    let pctNode = try XCTUnwrap(viewportState.findNodeById("inset_3"))
    let pctInsets = resolveNodeInsets(
      node: pctNode, vp: vp, viewportState: viewportState, parentSize: 320, isMargin: false)
    XCTAssertEqual(pctInsets.top, 320 * 0.08, accuracy: 0.01)
    XCTAssertEqual(pctInsets.leading, 320 * 0.20, accuracy: 0.01)
    XCTAssertEqual(pctInsets.bottom, 320 * 0.16, accuracy: 0.01)
    XCTAssertEqual(pctInsets.trailing, 320 * 0.24, accuracy: 0.01)
  }

  func testEdgeKindsDecodesEachSlot() {
    // Padding: left = dp, end = percentage. Margin: top = token, start = auto.
    let padding = UpbEdgeKinds.dp | (UpbEdgeKinds.percentage << (5 * UpbEdgeKinds.bitsPerEdge))
    let margin =
      (UpbEdgeKinds.token << UpbEdgeKinds.bitsPerEdge)
      | (UpbEdgeKinds.auto << (4 * UpbEdgeKinds.bitsPerEdge))
    let kinds =
      padding | (margin << UpbEdgeKinds.marginShift) | (UpbEdgeKinds.dp << UpbEdgeKinds.sizeShift)
    let paddingGroup = UpbEdgeKinds.group(kinds, isMargin: false)
    let marginGroup = UpbEdgeKinds.group(kinds, isMargin: true)
    XCTAssertEqual(paddingGroup, padding, "size constraints must not leak into the padding group")
    XCTAssertEqual(marginGroup, margin, "size constraints must not leak into the margin group")
    XCTAssertEqual(
      UpbEdgeKinds.kind(ofEdge: UpbEdgeKinds.left, inGroup: paddingGroup), UpbEdgeKinds.dp)
    XCTAssertEqual(
      UpbEdgeKinds.kind(ofEdge: UpbEdgeKinds.end, inGroup: paddingGroup), UpbEdgeKinds.percentage)
    XCTAssertEqual(
      UpbEdgeKinds.kind(ofEdge: UpbEdgeKinds.top, inGroup: marginGroup), UpbEdgeKinds.token)
    XCTAssertEqual(
      UpbEdgeKinds.kind(ofEdge: UpbEdgeKinds.start, inGroup: marginGroup), UpbEdgeKinds.auto)
    XCTAssertTrue(UpbEdgeKinds.hasPercentage(inGroup: paddingGroup))
    XCTAssertFalse(UpbEdgeKinds.hasPercentage(inGroup: marginGroup))
  }

  func testSvgPathCacheParsesEachPathOnce() {
    SvgPathCache.removeAll()
    defer { SvgPathCache.removeAll() }
    var parses = 0
    let parse: (String) -> Path = { _ in
      parses += 1
      var path = Path()
      path.addRect(CGRect(x: 0, y: 0, width: 4, height: 4))
      return path
    }
    let first = SvgPathCache.path(for: "M0 0 L4 4 Z", parse: parse)
    let second = SvgPathCache.path(for: "M0 0 L4 4 Z", parse: parse)
    XCTAssertEqual(parses, 1, "a repeated `d` is served from the cache")
    XCTAssertEqual(first, second)
    _ = SvgPathCache.path(for: "M1 1 L2 2", parse: parse)
    XCTAssertEqual(parses, 2, "a different `d` parses")
    _ = SvgPathCache.path(for: "", parse: parse)
    _ = SvgPathCache.path(for: "", parse: parse)
    XCTAssertEqual(parses, 4, "an empty `d` is never cached")
  }

  func testSvgPathParserHandlesSmoothCubicsConcatenatedNumbersAndCompoundSubpaths() {
    SvgPathCache.removeAll()
    defer { SvgPathCache.removeAll() }

    // Wing path from aetherux_logo_black.svg: relative `c`, smooth cubic `s`, concatenated
    // decimals (`2.8.8`, `-2.62.99`), and `Z`.
    let wing =
      "M11.7,23.13c1.16-1.09,2.09-2.58,4.09-2.58s2.8.8,5.64,5.06l-3.41-11.57c-2.62.99-4.57,5.33-6.33,9.09Z"
    let wingPath = SvgPathCache.getOrParseSvgPath(wing)
    let wingBounds = wingPath.boundingRect
    XCTAssertGreaterThan(wingBounds.width, 9.0)
    XCTAssertGreaterThan(wingBounds.height, 10.0)

    // Compound subpath with `ZM` (no space between `Z` and `M`) for inner counter holes of `a`/`e`.
    let compound = "M0,0H20V20H0ZM5,5H15V15H5Z"
    let compoundPath = SvgPathCache.getOrParseSvgPath(compound)
    var moveCount = 0
    var closeCount = 0
    compoundPath.cgPath.applyWithBlock { element in
      switch element.pointee.type {
      case .moveToPoint:
        moveCount += 1
      case .closeSubpath:
        closeCount += 1
      default:
        break
      }
    }
    XCTAssertEqual(moveCount, 2, "ZM must start a second subpath for the inner counter hole")
    XCTAssertEqual(closeCount, 2, "both outer and inner subpaths must close")
  }

  func testSynchronousImageServesMemoryCacheHitOnFirstPass() {
    let savedMemoryCache = ImageCache.memoryCacheOverride
    ImageCache.memoryCacheOverride = DeterministicImageMemoryCache()
    defer { ImageCache.memoryCacheOverride = savedMemoryCache }

    let url = "https://example.com/render_fast_path_test.png"
    let other = "https://example.com/render_fast_path_other.png"
    let image = makeSolidTestImage(width: 2, height: 2)

    XCTAssertNil(CachedImage.synchronousImage(for: url, loaded: nil, loadedUrl: nil))
    ImageCache.memoryCache.setObject(image, forKey: url as NSString)
    XCTAssertTrue(
      CachedImage.synchronousImage(for: url, loaded: nil, loadedUrl: nil) === image,
      "a memory hit paints before the load task runs")
    XCTAssertTrue(
      CachedImage.synchronousImage(for: url, loaded: image, loadedUrl: url) === image)
    XCTAssertNil(
      CachedImage.synchronousImage(for: other, loaded: image, loadedUrl: url),
      "a bitmap loaded for another URL is never shown under this one")
    XCTAssertNil(CachedImage.synchronousImage(for: "", loaded: nil, loadedUrl: nil))
    XCTAssertNil(CachedImage.synchronousImage(for: "asset://icon", loaded: nil, loadedUrl: nil))
  }

  func testMemoryCacheOverrideReplacesAndRestoresDefaultCache() {
    let saved = ImageCache.memoryCacheOverride
    ImageCache.memoryCacheOverride = nil
    defer { ImageCache.memoryCacheOverride = saved }

    let defaultCache = ImageCache.memoryCache
    let overrideCache = DeterministicImageMemoryCache()
    let key = "https://example.com/override_test.png" as NSString
    let image = makeSolidTestImage(width: 2, height: 2)

    ImageCache.memoryCacheOverride = overrideCache
    XCTAssertTrue(ImageCache.memoryCache === overrideCache)
    ImageCache.memoryCache.setObject(image, forKey: key)
    XCTAssertTrue(overrideCache.object(forKey: key) === image)

    ImageCache.memoryCacheOverride = nil
    XCTAssertTrue(ImageCache.memoryCache === defaultCache)
    XCTAssertNil(defaultCache.object(forKey: key))
  }

  func testMemoryPressureMapsNotificationsToTrimLevels() {
    final class Levels: @unchecked Sendable {
      private let lock = NSLock()
      private var values: [UInt32] = []
      func append(_ level: UInt32) {
        lock.lock()
        values.append(level)
        lock.unlock()
      }
      var all: [UInt32] {
        lock.lock()
        defer { lock.unlock() }
        return values
      }
    }
    let center = NotificationCenter()
    let levels = Levels()
    let tokens = MemoryPressure.install(on: center) { levels.append($0) }
    defer {
      for token in tokens { center.removeObserver(token) }
    }

    #if canImport(UIKit)
      center.post(name: UIApplication.didReceiveMemoryWarningNotification, object: nil)
      center.post(name: UIApplication.didEnterBackgroundNotification, object: nil)
      center.post(name: UIApplication.willEnterForegroundNotification, object: nil)
      XCTAssertEqual(
        levels.all, [MemoryPressure.memoryWarningLevel, MemoryPressure.backgroundLevel])
    #elseif canImport(AppKit)
      center.post(name: NSApplication.didResignActiveNotification, object: nil)
      center.post(name: NSApplication.didBecomeActiveNotification, object: nil)
      XCTAssertEqual(levels.all, [MemoryPressure.backgroundLevel])
    #endif
    XCTAssertEqual(MemoryPressure.memoryWarningLevel, 3, "a memory warning is critical")
    XCTAssertEqual(MemoryPressure.backgroundLevel, 2, "backgrounding is moderate")
  }

  // MARK: - Weighted prefetch, image prefetch, batched keys, archetypes, flex memo

  private func pcDp(_ value: Float) -> Aetherux_Protocol_DimensionValue {
    var d = Aetherux_Protocol_DimensionValue()
    d.dp = value
    return d
  }

  private func pcNode(
    _ id: String, _ type: Aetherux_Protocol_NodeType, _ children: [Aetherux_Protocol_UINode] = []
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = type
    n.children = children
    return n
  }

  private func pcBound(_ id: String, key: String) -> Aetherux_Protocol_UINode {
    var n = pcNode(id, .text)
    n.textValue = "-"
    var ident = Google_Api_Expr_V1alpha1_Expr()
    ident.identExpr.name = key
    var binding = Aetherux_Protocol_StateBinding()
    binding.key = "value"
    binding.ast = ident
    n.stateBindings = [binding]
    return n
  }

  private func pcApply(_ root: Aetherux_Protocol_UINode, stateStore: StateStore = StateStore())
    throws -> (AetherHostState, Int64)
  {
    let viewportState = AetherHostState()
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewportState, stateStore: stateStore)
    let vp = viewportState.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    return (viewportState, vp)
  }

  private func pcPng() -> Data {
    makeSolidTestPngData(width: 2, height: 2, r: 0, g: 0, b: 255)
  }

  /// Polls `condition` until it holds. A prefetch runs on detached `.utility` tasks, the lowest
  /// priority work in the process, and CI runs this suite alongside other test targets and
  /// compiles on a 3-core runner, where such tasks can wait seconds for a thread (the same macOS
  /// job has stalled a 2 s main-thread wait for 22 s). The ceiling is therefore generous; a passing
  /// run returns as soon as the condition holds. `detail` is appended to the failure so a timeout
  /// shows what state the prefetch machinery was left in.
  private func pcWait(
    timeout: TimeInterval = 30, _ what: String, detail: () -> String = { "" },
    _ condition: () -> Bool
  ) async {
    let start = Date()
    while Date().timeIntervalSince(start) < timeout {
      if condition() { return }
      try? await Task.sleep(nanoseconds: 10_000_000)
    }
    if condition() { return }
    XCTFail("\(what) not met within \(timeout)s. \(detail())")
  }

  /// Serves a 2x2 PNG for every request and records the requested URLs.
  final class PrefetchURLProtocol: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var png = Data()
    private static let lock = NSLock()
    nonisolated(unsafe) private static var requested: [String] = []

    static var requestedUrls: [String] {
      lock.lock()
      defer { lock.unlock() }
      return requested
    }

    static func reset() {
      lock.lock()
      requested = []
      lock.unlock()
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
      Self.lock.lock()
      Self.requested.append(request.url?.absoluteString ?? "")
      Self.lock.unlock()
      let response = HTTPURLResponse(
        url: request.url ?? URL(string: "https://example.com")!, statusCode: 200,
        httpVersion: nil, headerFields: ["Content-Type": "image/png"])!
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: Self.png)
      client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
  }

  /// Routes `ImageCache` through `PrefetchURLProtocol`, an empty disk cache and a deterministic
  /// memory cache for `body`.
  private func withPrefetchNetwork(_ body: () async throws -> Void) async rethrows {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(
      "pc_prefetch_\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let savedFolder = ImageCache.cacheFolderOverride
    let savedSession = ImageCache.sessionOverride
    let savedMemoryCache = ImageCache.memoryCacheOverride
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [PrefetchURLProtocol.self]
    let session = URLSession(configuration: config)
    PrefetchURLProtocol.png = pcPng()
    PrefetchURLProtocol.reset()
    // `NSCache` evicts entries on its own under macOS VM memory pressure (observed on shared CI
    // runners even with only 4 tiny images in an empty cache). Use a fresh deterministic store for
    // the duration of each prefetch test.
    ImageCache.memoryCacheOverride = DeterministicImageMemoryCache()
    ImageCache.cacheFolderOverride = folder
    ImageCache.sessionOverride = session
    defer {
      ImageCache.cancelPrefetch()
      ImageCache.cacheFolderOverride = savedFolder
      ImageCache.sessionOverride = savedSession
      ImageCache.memoryCacheOverride = savedMemoryCache
      session.invalidateAndCancel()
      try? FileManager.default.removeItem(at: folder)
    }
    try await body()
  }

  /// Android's `weightedPrefetchAheadFraction` test (`ComponentRegistryTest.kt`), same points.
  func testWeightedPrefetchAheadFractionMatchesAndroid() {
    XCTAssertEqual(prefetchMinAhead, 0.5)
    XCTAssertEqual(prefetchMaxAhead, 0.75)
    XCTAssertEqual(weightedPrefetchAheadFraction(0), prefetchMinAhead)
    XCTAssertEqual(weightedPrefetchAheadFraction(prefetchLightItemNodes), prefetchMinAhead)
    XCTAssertEqual(weightedPrefetchAheadFraction(24), 0.625, accuracy: 1e-9)
    XCTAssertEqual(weightedPrefetchAheadFraction(prefetchHeavyItemNodes), prefetchMaxAhead)
    XCTAssertEqual(weightedPrefetchAheadFraction(10_000), prefetchMaxAhead)
  }

  /// The mean weight is the items' subtree node count (`c_upb_tree_item_topologies`), and it sizes
  /// the repeater lookahead: half a chunk for light items, three quarters for heavy ones, half
  /// with the flag off.
  func testLazyPrefetchWeighsItemsBySubtreeNodeCount() throws {
    let light = (0..<10).map { i in pcNode("pw_light_\(i)", .box, [pcNode("pw_lt_\(i)", .text)]) }
    let heavy = (0..<4).map { i in
      pcNode("pw_heavy_\(i)", .box, (0..<49).map { j in pcNode("pw_ht_\(i)_\(j)", .text) })
    }
    let (viewportState, vp) = try pcApply(pcNode("pw_root", .box, light + heavy))
    defer { withExtendedLifetime(viewportState) {} }
    let lightHandles = (0..<10).map { upbFindById(vp: vp, id: "pw_light_\($0)").handle }
    let heavyHandles = (0..<4).map { upbFindById(vp: vp, id: "pw_heavy_\($0)").handle }

    XCTAssertEqual(lazyItemsMeanWeight(vp: vp, handles: lightHandles), 2)
    XCTAssertEqual(lazyItemsMeanWeight(vp: vp, handles: heavyHandles), 50)
    XCTAssertEqual(lazyItemsMeanWeight(vp: vp, handles: []), 0)
    XCTAssertEqual(lazyItemsMeanWeight(vp: 0, handles: lightHandles), 0)
    // More items than the sample limit: an even sample of a uniform list has the same mean.
    let many = Array(repeating: lightHandles, count: 20).flatMap { $0 }
    XCTAssertEqual(lazyItemsMeanWeight(vp: vp, handles: many), 2)

    let prefetch = LazyPrefetch.shared
    defer {
      prefetch.forget(scope: "pw_light")
      prefetch.forget(scope: "pw_heavy")
    }
    XCTAssertEqual(
      prefetch.aheadFraction(scope: "pw_light", vp: vp, handles: lightHandles), prefetchMinAhead)
    XCTAssertEqual(
      prefetch.aheadFraction(scope: "pw_heavy", vp: vp, handles: heavyHandles), prefetchMaxAhead)

    let saved = PerfFlags.weightedPrefetch
    defer { PerfFlags.weightedPrefetch = saved }
    PerfFlags.weightedPrefetch = true
    XCTAssertEqual(
      prefetch.repeaterLookahead(scope: "pw_light", vp: vp, handles: lightHandles),
      repeaterChunk / 2)
    XCTAssertEqual(
      prefetch.repeaterLookahead(scope: "pw_heavy", vp: vp, handles: heavyHandles),
      Int((Double(repeaterChunk) * prefetchMaxAhead).rounded(.up)))
    PerfFlags.weightedPrefetch = false
    XCTAssertEqual(
      prefetch.repeaterLookahead(scope: "pw_heavy", vp: vp, handles: heavyHandles),
      repeaterChunk / 2)
  }

  /// An item's appearance fetches the images of the next `8 x aheadFraction` items (4 for light
  /// items) into the memory cache, and nothing with the flag off.
  func testLazyPrefetchFetchesImagesOfTheItemsAhead() async throws {
    let items = (0..<10).map { i -> Aetherux_Protocol_UINode in
      var image = pcNode("pi_img_\(i)", .image)
      image.url = "https://example.com/pc_item_\(i).png"
      return pcNode("pi_item_\(i)", .box, [image])
    }
    let (viewportState, vp) = try pcApply(pcNode("pi_root", .box, items))
    defer { withExtendedLifetime(viewportState) {} }
    let handles = (0..<10).map { upbFindById(vp: vp, id: "pi_item_\($0)").handle }
    let urls = (0..<10).map { "https://example.com/pc_item_\($0).png" }
    for url in urls { ImageCache.memoryCache.removeObject(forKey: url as NSString) }
    defer { for url in urls { ImageCache.memoryCache.removeObject(forKey: url as NSString) } }
    XCTAssertEqual(LazyPrefetch.shared.imageUrls(of: handles[3], vp: vp), [urls[3]])
    XCTAssertEqual(LazyPrefetch.shared.imageUrls(of: upbRoot(vp: vp).handle, vp: vp).count, 10)

    let saved = PerfFlags.weightedPrefetch
    defer {
      PerfFlags.weightedPrefetch = saved
      LazyPrefetch.shared.forget(scope: "pi_scope")
    }
    try await withPrefetchNetwork {
      PerfFlags.weightedPrefetch = false
      LazyPrefetch.shared.itemAppeared(scope: "pi_scope", index: 0, vp: vp, handles: handles)
      XCTAssertEqual(ImageCache.prefetchesInFlight, 0, "the flag off prefetches nothing")

      PerfFlags.weightedPrefetch = true
      LazyPrefetch.shared.itemAppeared(scope: "pi_scope", index: 0, vp: vp, handles: handles)
      await pcWait(
        "items 1-4 prefetched",
        detail: {
          let cached = (0..<10).filter {
            ImageCache.memoryCache.object(forKey: urls[$0] as NSString) != nil
          }
          let failed = (0..<10).filter { ImageCache.failedLoads.failedRecently(urls[$0]) }
          return "cached items \(cached), recently failed \(failed), "
            + "in flight \(ImageCache.prefetchesInFlight), "
            + "requested \(PrefetchURLProtocol.requestedUrls)"
        }
      ) {
        (1...4).allSatisfy { ImageCache.memoryCache.object(forKey: urls[$0] as NSString) != nil }
      }
      await pcWait("prefetches finish") { ImageCache.prefetchesInFlight == 0 }
      XCTAssertEqual(Set(PrefetchURLProtocol.requestedUrls), Set(urls[1...4]))
      XCTAssertNil(ImageCache.memoryCache.object(forKey: urls[0] as NSString))
      XCTAssertNil(ImageCache.memoryCache.object(forKey: urls[5] as NSString))
      // The last item has nothing after it.
      LazyPrefetch.shared.itemAppeared(scope: "pi_scope", index: 9, vp: vp, handles: handles)
      XCTAssertEqual(ImageCache.prefetchesInFlight, 0)
    }
  }

  /// `ImageCache.prefetch` reads a disk hit into memory without the network, fetches a miss
  /// through the shared download, and skips what it cannot or need not fetch.
  func testImagePrefetchLoadsDiskHitsAndFetchesMisses() async throws {
    let diskUrl = "https://example.com/pc_prefetch_disk.png"
    let netUrl = "https://example.com/pc_prefetch_net.png"
    for url in [diskUrl, netUrl] { ImageCache.memoryCache.removeObject(forKey: url as NSString) }
    defer {
      for url in [diskUrl, netUrl] { ImageCache.memoryCache.removeObject(forKey: url as NSString) }
    }
    try await withPrefetchNetwork {
      XCTAssertTrue(
        ImageCache.storeToDisk(
          url: diskUrl, data: pcPng(), folder: ImageCache.cacheFolderOverride, expirationDays: 1))
      let skipped = ["", "asset://icon", "data:image/png;base64,AA"]
      XCTAssertEqual(
        ImageCache.prefetch(urls: [diskUrl, diskUrl, netUrl] + skipped), 2,
        "one prefetch per URL; empty, asset and data URLs are skipped")
      await pcWait("both prefetched") {
        ImageCache.memoryCache.object(forKey: diskUrl as NSString) != nil
          && ImageCache.memoryCache.object(forKey: netUrl as NSString) != nil
      }
      await pcWait("prefetches finish") { ImageCache.prefetchesInFlight == 0 }
      XCTAssertEqual(PrefetchURLProtocol.requestedUrls, [netUrl], "a disk hit needs no request")
      XCTAssertEqual(ImageCache.prefetch(urls: [diskUrl, netUrl]), 0, "memory hits are skipped")
    }
  }

  /// `cancelPrefetch` drops every pending prefetch at once, and the same URL can be prefetched
  /// again afterwards.
  func testCancelPrefetchDropsPendingPrefetches() async throws {
    let urls = (0..<4).map { "https://example.com/pc_cancel_\($0).png" }
    for url in urls { ImageCache.memoryCache.removeObject(forKey: url as NSString) }
    defer { for url in urls { ImageCache.memoryCache.removeObject(forKey: url as NSString) } }
    try await withPrefetchNetwork {
      XCTAssertEqual(ImageCache.prefetch(urls: urls), 4)
      let cancelled = ImageCache.cancelPrefetch()
      XCTAssertLessThanOrEqual(cancelled, 4)
      XCTAssertEqual(ImageCache.prefetchesInFlight, 0)
      XCTAssertEqual(ImageCache.prefetch(urls: [urls[0]]), 1, "a cancelled URL can be asked again")
      await pcWait("the new prefetch lands") {
        ImageCache.memoryCache.object(forKey: urls[0] as NSString) != nil
      }
      await pcWait("prefetches finish") { ImageCache.prefetchesInFlight == 0 }
    }
  }

  /// A URL whose download fails is not prefetched again for every item that appears, until the
  /// failure expires; a later success clears it.
  func testImagePrefetchSkipsRecentlyFailedUrls() async throws {
    let url = "https://example.com/pc_prefetch_broken.png"
    ImageCache.memoryCache.removeObject(forKey: url as NSString)
    ImageCache.failedLoads.removeAll()
    var clock = Date()
    ImageCache.failedLoads.now = { clock }
    defer {
      ImageCache.failedLoads.now = Date.init
      ImageCache.failedLoads.removeAll()
      ImageCache.memoryCache.removeObject(forKey: url as NSString)
    }
    try await withPrefetchNetwork {
      PrefetchURLProtocol.png = Data("not an image".utf8)
      XCTAssertEqual(ImageCache.prefetch(urls: [url]), 1)
      await pcWait("the failure is recorded") { ImageCache.failedLoads.failedRecently(url) }
      await pcWait("prefetches finish") { ImageCache.prefetchesInFlight == 0 }
      XCTAssertEqual(ImageCache.prefetch(urls: [url]), 0, "a recent failure is skipped")
      XCTAssertEqual(PrefetchURLProtocol.requestedUrls, [url])

      clock = clock.addingTimeInterval(61)
      PrefetchURLProtocol.png = pcPng()
      XCTAssertEqual(ImageCache.prefetch(urls: [url]), 1, "an expired failure is asked again")
      await pcWait("the retry lands") {
        ImageCache.memoryCache.object(forKey: url as NSString) != nil
      }
      await pcWait("prefetches finish") { ImageCache.prefetchesInFlight == 0 }
      XCTAssertFalse(ImageCache.failedLoads.failedRecently(url), "a success clears the failure")
    }
  }

  /// `FailedImageLoads` expires entries after its TTL and holds at most `capacity`, evicting
  /// expired entries first and then the oldest.
  func testFailedImageLoadsExpireAndStayBounded() {
    var clock = Date(timeIntervalSince1970: 1000)
    let failed = FailedImageLoads(ttl: 10, capacity: 3)
    failed.now = { clock }
    failed.record("a")
    clock += 1
    failed.record("b")
    clock += 1
    failed.record("c")
    XCTAssertEqual(failed.count, 3)
    clock += 1
    failed.record("d")
    XCTAssertEqual(failed.count, 3, "bounded")
    XCTAssertFalse(failed.failedRecently("a"), "the oldest goes first")
    XCTAssertTrue(failed.failedRecently("b"))
    XCTAssertTrue(failed.failedRecently("d"))
    clock += 9.5
    XCTAssertFalse(failed.failedRecently("b"), "expired after the TTL")
    XCTAssertTrue(failed.failedRecently("d"))
    failed.clear("d")
    XCTAssertFalse(failed.failedRecently("d"))
  }

  /// Several changed keys reconcile in one C call (`c_upb_viewport_apply_changed_keys`) and report
  /// the same handles the UniFFI path does.
  func testApplyChangedKeysFastBatchesSeveralKeysThroughTheCAbi() throws {
    let savedFlag = PerfFlags.optimizedUpdates
    defer { PerfFlags.optimizedUpdates = savedFlag }
    let stateStore = StateStore()
    for key in ["bk_a", "bk_b", "bk_c"] { stateStore.setState(key: key, value: "0") }
    let root = pcNode(
      "bk_root", .box,
      [
        pcBound("bk_txt_a", key: "bk_a"), pcBound("bk_txt_b", key: "bk_b"),
        pcBound("bk_txt_c", key: "bk_c"),
      ])
    let (viewportState, vp) = try pcApply(root, stateStore: stateStore)
    defer { withExtendedLifetime(viewportState) {} }

    PerfFlags.optimizedUpdates = true
    stateStore.setState(key: "bk_a", value: "1")
    stateStore.setState(key: "bk_b", value: "1")
    var changed = viewportState.applyChangedKeysFast(["bk_a", "bk_b"])
    XCTAssertEqual(Set(viewportState.nodeIds(forHandles: changed)), ["bk_txt_a", "bk_txt_b"])
    XCTAssertEqual(upbFindById(vp: vp, id: "bk_txt_b").textValueStr(vp: vp), "1")

    // The C entry point handles the batch itself (no UniFFI fallback).
    stateStore.setState(key: "bk_b", value: "2")
    stateStore.setState(key: "bk_c", value: "2")
    var joined = Array("bk_b".utf8) + [0] + Array("bk_c".utf8)
    var out = [Int64](repeating: 0, count: 8)
    let total = joined.withUnsafeMutableBufferPointer { keys in
      out.withUnsafeMutableBufferPointer { buf in
        c_upb_viewport_apply_changed_keys(vp, keys.baseAddress, keys.count, buf.baseAddress, 8)
      }
    }
    XCTAssertGreaterThanOrEqual(total, 2)
    XCTAssertEqual(
      Set(viewportState.nodeIds(forHandles: Array(out.prefix(Int(total))))),
      ["bk_txt_b", "bk_txt_c"])
    joined = [0, 0]
    XCTAssertEqual(
      joined.withUnsafeMutableBufferPointer {
        c_upb_viewport_apply_changed_keys(vp, $0.baseAddress, $0.count, nil, 0)
      }, -1, "no key is not handled")

    // The UniFFI arm agrees.
    PerfFlags.optimizedUpdates = false
    stateStore.setState(key: "bk_a", value: "3")
    stateStore.setState(key: "bk_c", value: "3")
    changed = viewportState.applyChangedKeysFast(["bk_a", "bk_c"])
    XCTAssertEqual(Set(viewportState.nodeIds(forHandles: changed)), ["bk_txt_a", "bk_txt_c"])
  }

  /// `templateArchetypes` is the core's switch, not a Swift copy of it.
  func testTemplateArchetypesFlagIsTheCoreSwitch() {
    let saved = PerfFlags.templateArchetypes
    defer { PerfFlags.templateArchetypes = saved }
    XCTAssertTrue(PerfFlags.set("templateArchetypes", false))
    XCTAssertEqual(c_upb_template_archetypes_enabled(), 0)
    XCTAssertEqual(PerfFlags.get("templateArchetypes"), false)
    XCTAssertTrue(PerfFlags.set("templateArchetypes", true))
    XCTAssertEqual(c_upb_template_archetypes_enabled(), 1)
    XCTAssertEqual(PerfFlags.get("templateArchetypes"), true)
    PerfFlags.clearTemplateArchetypeCache()
    XCTAssertTrue(PerfFlags.templateArchetypes, "clearing the cache keeps it on")
  }

  /// The flex-item memo returns what building returns, serves a repeat, and misses when any key
  /// input changes: the environment, the parent's inputs, or an in-place edit of the node.
  func testFlexItemSpecMemoServesRepeatsAndMissesOnEveryInputChange() throws {
    let savedFlag = PerfFlags.flexItemMemo
    defer {
      PerfFlags.flexItemMemo = savedFlag
      FlexItemSpecMemo.shared.removeAll()
    }
    PerfFlags.flexItemMemo = true
    let stateStore = StateStore()
    stateStore.setState(key: "fm_label", value: "a")
    var sized = pcBound("fm_sized", key: "fm_label")
    sized.layoutStyle.width = pcDp(120)
    sized.layoutStyle.flexGrow = 1
    let plain = pcNode("fm_plain", .text)
    let (viewportState, vp) = try pcApply(
      pcNode("fm_root", .stack, [sized, plain]), stateStore: stateStore)
    defer { withExtendedLifetime(viewportState) {} }
    let memo = FlexItemSpecMemo.shared
    memo.removeAll()
    let trigger = UUID()
    func spec(
      _ id: String, size: CGSize? = CGSize(width: 320, height: 640), trigger: UUID? = trigger,
      direction: LayoutDirection = .leftToRight, inScroll: Bool = false
    ) -> FlexItemSpec {
      buildStackChildFlexSpec(
        node: upbFindById(vp: vp, id: id), vp: vp, viewportState: viewportState,
        layoutDirection: direction, inScroll: inScroll, viewportSize: size,
        redrawTrigger: trigger)
    }

    let first = spec("fm_sized")
    XCTAssertEqual(first.widthCg, 120)
    XCTAssertEqual(first.flexGrow, 1)
    XCTAssertEqual(spec("fm_sized"), first)
    XCTAssertEqual([memo.hits, memo.misses], [1, 1])
    XCTAssertEqual(spec("fm_sized", size: nil), first, "the memo returns what building returns")
    XCTAssertEqual([memo.hits, memo.misses], [1, 1], "no viewport size: built, not memoised")
    XCTAssertEqual(spec("fm_sized", trigger: nil), first)
    XCTAssertEqual([memo.hits, memo.misses], [1, 1], "no redraw trigger: built, not memoised")

    _ = spec("fm_sized", trigger: UUID())
    _ = spec("fm_sized", size: CGSize(width: 400, height: 640))
    _ = spec("fm_sized", direction: .rightToLeft)
    XCTAssertEqual(spec("fm_sized", inScroll: true).flexShrink, 0)
    let savedPrecomputed = PerfFlags.precomputedTreeAndAbi
    PerfFlags.precomputedTreeAndAbi = !savedPrecomputed
    _ = spec("fm_sized")
    PerfFlags.precomputedTreeAndAbi = savedPrecomputed
    XCTAssertEqual([memo.hits, memo.misses], [1, 6], "every key input misses")

    // A node with nothing worth memoising is built every time.
    _ = spec("fm_plain")
    XCTAssertEqual([memo.hits, memo.misses], [1, 6])

    // An in-place re-merge (same handle, new overlay) changes the edit stamp, so the memo misses.
    let handle = upbFindById(vp: vp, id: "fm_sized").handle
    let stamp = c_upb_tree_node_edit_stamp(vp, handle)
    stateStore.setState(key: "fm_label", value: "b")
    _ = viewportState.applyChangedKeysFast(["fm_label"])
    XCTAssertEqual(upbFindById(vp: vp, id: "fm_sized").handle, handle, "patched in place")
    XCTAssertNotEqual(c_upb_tree_node_edit_stamp(vp, handle), stamp)
    XCTAssertEqual(spec("fm_sized"), first)
    XCTAssertEqual([memo.hits, memo.misses], [1, 7])

    // The flag off never consults the memo.
    PerfFlags.flexItemMemo = false
    _ = spec("fm_sized")
    XCTAssertEqual([memo.hits, memo.misses], [1, 7])

    // Memory pressure empties it.
    PerfFlags.flexItemMemo = true
    _ = spec("fm_sized")
    XCTAssertEqual(memo.count, 7)
    MemoryPressure.trimSwiftCaches(level: MemoryPressure.backgroundLevel)
    XCTAssertEqual(memo.count, 0)
  }
}
