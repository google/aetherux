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

import CoreGraphics
import Foundation
import SwiftUI
import UIKit
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Raster parity of the SwiftUI renderer; the Android counterpart is `RenderParityTest.kt`.
///
/// Every screen renders into a `360x640` window and is reduced to an **RGBA fingerprint**: the 1x
/// bitmap's average R, G, B and A over each 10x10-point cell, a 36x64 grid of 4 bytes per cell,
/// row-major. It is coarse on purpose: it catches anything that moves, resizes, recolours
/// (including tint, alpha and theme-token regressions a luminance grid misses), shows or hides a
/// region, and ignores sub-cell antialiasing and glyph rasterisation noise. It does not catch a
/// change confined to a few pixels (a one-character text edit), which the unit tests cover.
///
/// Gates:
/// - **Golden routes** match `testdata/raster_fingerprints.json` (same-platform tolerance:
///   `maxMeanAbsDiff`, `changedCellThreshold`, `maxChangedCellFraction`). Each route renders twice;
///   one that is not deterministic fails on its own.
/// - **LTR vs RTL**: the RTL parity fixture and every logical-property zoo case render differently
///   under `rtl` than under `ltr`.
/// - **Visual Style Zoo** (`conformance/testdata/visual_style_zoo_corpus.json`, text-free): every
///   case matches the shared golden `visual_style_zoo_rgba.json` (recorded on Android) within the
///   cross-platform tolerance (`zooMinSimilarFraction` of the cells within `zooMaxCellDelta`/255
///   per channel). Cases where iOS and Android still draw differently are listed with a reason in
///   `visual_style_zoo_ios_allowlist.json`; an entry that starts matching fails, so the list
///   only shrinks.
/// - **Flat canvas vs native tree** (`testFlatCanvasMatchesNativeTreeRender`): with
///   `flatCanvasLists` + `fastText` every zoo case and golden route renders like the native SwiftUI
///   tree (`flatMinSimilarFraction` of the cells within `flatMaxCellDelta`/255). The test asserts
///   the flat canvas drew the zoo lists, so the comparison is not vacuous.
///
/// Recording: with `--test_env=AETHER_UPDATE_RASTER_FINGERPRINTS=1` the test writes
/// `raster_fingerprints.json` to its undeclared outputs; it also prints a
/// `RASTER_FINGERPRINT <route> <hex>` line for every route without or not matching its
/// fingerprint. Copy them into the fixture only when a visual change is intended. Zoo mismatches
/// print `VISUAL_ZOO_RGBA_IOS <case> <hex>` lines.
@MainActor
final class RenderParityTest: XCTestCase {

  /// Holds every image download open. The simulator cannot reach the golden routes' image server
  /// (`localhost:8080`), so a real request hangs until its 60s timeout; downloads are shared by URL
  /// (`InFlightImageLoads`), so a request an earlier render started could fail in the middle of a
  /// later render and flip that image from its loading state to its failure placeholder. With the
  /// downloads held open every render draws every remote image in its loading state.
  private final class PendingImageURLProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {}
    override func stopLoading() {}
  }

  private var savedImageSession: URLSession?
  private var savedImageCacheFolder: URL?
  private var imageCacheFolder: URL?

  override func setUp() {
    super.setUp()
    savedImageSession = ImageCache.sessionOverride
    savedImageCacheFolder = ImageCache.cacheFolderOverride
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(
      "render_parity_images_\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    imageCacheFolder = folder
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [PendingImageURLProtocol.self]
    ImageCache.cacheFolderOverride = folder
    ImageCache.sessionOverride = URLSession(configuration: config)
  }

  override func tearDown() {
    ImageCache.cancelPrefetch()
    ImageCache.sessionOverride = savedImageSession
    ImageCache.cacheFolderOverride = savedImageCacheFolder
    if let imageCacheFolder { try? FileManager.default.removeItem(at: imageCacheFolder) }
    super.tearDown()
  }

  nonisolated private static let fixtureSuffix =
    "client/ios/swiftui/testdata/raster_fingerprints.json"
  nonisolated private static let zooCorpusSuffix =
    "conformance/testdata/visual_style_zoo_corpus.json"
  nonisolated private static let zooGoldenSuffix = "conformance/testdata/visual_style_zoo_rgba.json"
  nonisolated private static let zooAllowlistSuffix =
    "client/ios/swiftui/testdata/visual_style_zoo_ios_allowlist.json"
  nonisolated private static let flatAllowlistSuffix =
    "conformance/testdata/flat_canvas_render_allowlist.json"
  nonisolated private static let crossPlatformRoutesSuffix =
    "conformance/testdata/golden_routes_rgba.json"
  nonisolated private static let testTokensSuffix =
    "compilers/jsx/native/testfonts/tokens.ios.pb"
  nonisolated private static let nativeTokensSuffix =
    "compilers/jsx/native/tokens.ios.pb"
  nonisolated(unsafe) private static var fontFiles: [String: URL] = [:]
  nonisolated private static let cell = 10
  nonisolated private static let gridWidth = Int(GoldenRoutes.bounds.width) / cell
  nonisolated private static let gridHeight = Int(GoldenRoutes.bounds.height) / cell

  /// Same platform: largest mean absolute byte difference (0...255) over the grid.
  nonisolated private static let maxMeanAbsDiff = 2.0
  /// A cell whose largest channel difference exceeds this is a "changed cell".
  nonisolated private static let changedCellThreshold = 24
  /// Same platform: largest fraction of changed cells.
  nonisolated private static let maxChangedCellFraction = 0.015
  /// Flat vs native (plan WS5.3): a cell is similar when every channel is within this.
  nonisolated private static let flatMaxCellDelta = 8
  /// Flat vs native: smallest fraction of similar cells.
  nonisolated private static let flatMinSimilarFraction = 0.98
  /// An allowlisted flat-vs-native similarity may drift this much before failing.
  nonisolated private static let similaritySlack = 0.005
  /// Zoo cases the flat canvas must draw for the flat-vs-native gate to count.
  nonisolated private static let minFlatDrawnCases = 20
  /// iOS vs the Android-recorded zoo golden: a cell matches when every channel is within this.
  nonisolated private static let zooMaxCellDelta = 16
  /// iOS vs the Android-recorded zoo golden: smallest fraction of matching cells.
  nonisolated private static let zooMinSimilarFraction = 0.95
  /// LTR vs RTL renders of a direction-sensitive screen differ in at least this many cells.
  nonisolated private static let minRtlChangedFraction = 0.10

  private struct Fixture: Decodable {
    let version: Int
    let grid: [Int]
    let routes: [String: String]
  }

  private struct ZooCorpus: Decodable {
    struct Case: Decodable {
      let id: String
      let dir: String
      let screen_pb_base64: String
    }
    let cases: [Case]
  }

  private struct ZooGolden: Decodable {
    let cases: [String: String]
  }

  private struct CrossPlatformRoutesGolden: Decodable {
    let routes: [String: String]
    let platform_floors: [String: [String: Double]]
  }

  private struct Comparison {
    let meanAbsDiff: Double
    let changedCellFraction: Double
    /// Fraction of cells whose every channel is within `similarDelta`.
    let similarCellFraction: Double
    let similarDelta: Int
    let maxCellDelta: Int
    var matches: Bool {
      meanAbsDiff <= RenderParityTest.maxMeanAbsDiff
        && changedCellFraction <= RenderParityTest.maxChangedCellFraction
    }
    var summary: String {
      String(
        format:
          "mean |d| %.2f, changed cells %.2f%%, cells within %d/255 %.2f%%, max cell delta %d",
        meanAbsDiff, changedCellFraction * 100, similarDelta, similarCellFraction * 100,
        maxCellDelta)
    }
  }

  func testGoldenRoutesMatchRasterFingerprints() throws {
    let update = ProcessInfo.processInfo.environment["AETHER_UPDATE_RASTER_FINGERPRINTS"] == "1"
    let fixture = try loadFixture()
    XCTAssertEqual(fixture.grid, [Self.gridWidth, Self.gridHeight], "Fixture grid size changed")
    XCTAssertEqual(fixture.version, 2, "Fixture must hold RGBA (version 2) fingerprints")

    let host = GoldenRouteHost()
    var fresh: [String: String] = [:]
    var report: [String] = ["", "=== IOS RENDER PARITY (vs testdata/raster_fingerprints.json) ==="]
    for suffix in GoldenRoutes.suffixes {
      let (routeName, data) = try GoldenRoutes.load(suffix: suffix)

      // Two independent renders: a route whose own output is not stable cannot be guarded, and
      // saying so is more useful than a flaky diff against the fixture.
      let first = try fingerprint(of: data, host: host)
      let second = try fingerprint(of: data, host: host)
      let selfComparison = compare(first, second)
      XCTAssertTrue(
        selfComparison.matches,
        "\(routeName) does not render deterministically (\(selfComparison.summary))")
      fresh[routeName] = first.hexString

      guard let expectedHex = fixture.routes[routeName], let expected = Data(hex: expectedHex)
      else {
        print("RASTER_FINGERPRINT \(routeName) \(first.hexString)")
        if !update {
          XCTFail("No fingerprint for \(routeName) in the fixture; see RASTER_FINGERPRINT above")
        }
        continue
      }
      XCTAssertEqual(expected.count, first.count, "Fingerprint size mismatch for \(routeName)")
      let comparison = compare(expected, first)
      report.append("\(routeName): \(comparison.summary) | self: \(selfComparison.summary)")
      if !comparison.matches {
        print("RASTER_FINGERPRINT \(routeName) \(first.hexString)")
        if !update {
          XCTFail("\(routeName) no longer matches its raster fingerprint (\(comparison.summary))")
        }
      }
    }
    report.append("=======================================================")
    print(report.joined(separator: "\n"))
    if update {
      try writeOutput(
        "raster_fingerprints.json",
        [
          "version": 2, "grid": [Self.gridWidth, Self.gridHeight], "cell": Self.cell,
          "channels": "rgba", "routes": fresh,
        ])
      // Fails in update mode so the run keeps its log and outputs.
      XCTFail("AETHER_UPDATE_RASTER_FINGERPRINTS=1: wrote raster_fingerprints.json")
    }
  }

  /// Cross-platform golden-route raster parity against `conformance/testdata/golden_routes_rgba.json`
  /// rendered with the shared hermetic test fonts (`compilers/jsx/native/testfonts/tokens.ios.pb`).
  func testGoldenRoutesMatchSharedCrossPlatformReference() throws {
    let shared = try decode(CrossPlatformRoutesGolden.self, suffix: Self.crossPlatformRoutesSuffix)
    let iosFloors = shared.platform_floors["ios"] ?? [:]
    XCTAssertEqual(shared.routes.count, 20)
    XCTAssertEqual(iosFloors.count, 20)

    let testTokensURL = try XCTUnwrap(
      GoldenRoutes.runfileURL(suffix: Self.testTokensSuffix),
      "Missing \(Self.testTokensSuffix) in runfiles"
    )
    let testTokensBytes = try Data(contentsOf: testTokensURL)
    let prevResolver = Fonts.shared.fontFileResolver
    Fonts.shared.fontFileResolver = { src in
      if let cached = RenderParityTest.fontFiles[src] { return cached }
      let url = GoldenRoutes.runfileURL(suffix: src)
      RenderParityTest.fontFiles[src] = url
      return url
    }
    defer {
      Fonts.shared.fontFileResolver = prevResolver
      if let nativeURL = GoldenRoutes.runfileURL(suffix: Self.nativeTokensSuffix),
        let nativeBytes = try? Data(contentsOf: nativeURL)
      {
        _ = TokenResolver.shared.loadBundle(nativeBytes)
      }
    }

    let host = GoldenRouteHost()
    var failures: [String] = []
    for suffix in GoldenRoutes.suffixes {
      let (routeName, data) = try GoldenRoutes.load(suffix: suffix)
      XCTAssertTrue(TokenResolver.shared.loadBundle(testTokensBytes))
      let actual = try fingerprint(of: data, host: host)
      guard let expectedHex = shared.routes[routeName], let expected = Data(hex: expectedHex) else {
        failures.append("Missing cross-platform golden for \(routeName)")
        continue
      }
      let cmp = compare(expected, actual, similarDelta: Self.changedCellThreshold)
      let floor = iosFloors[routeName] ?? 0.70
      print(
        String(
          format: "CROSS_PLATFORM_IOS %@ similar=%.4f floor=%.4f (%@)",
          routeName, cmp.similarCellFraction, floor, cmp.summary
        )
      )
      if cmp.similarCellFraction < floor - Self.similaritySlack {
        failures.append(
          String(
            format: "%@ regressed below cross-platform floor %.4f: got %.4f (%@)",
            routeName, floor, cmp.similarCellFraction, cmp.summary
          )
        )
      }
    }
    XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
  }

  /// Renders the inner VStack of `rtl_layout_parity.pb` under RTL (`sys.dir = "rtl"`) vs. LTR
  /// (`sys.dir = "ltr"`), verifying that logical edges, row child order, start/end text alignment,
  /// and `mirrorInRtl` flip between LTR and RTL while physical edges remain anchored on the
  /// physical left.
  func testRtlLayoutParityFlipsLogicalAndPreservesPhysical() throws {
    let (_, data) = try GoldenRoutes.load(
      suffix: "compilers/jsx/testdata/golden/aetherux/jsx/rtl_layout_parity.pb"
    )
    let host = GoldenRouteHost()

    let rtlFirst = try fingerprint(of: data, host: host, dirOverride: "rtl", firstChild: true)
    let rtlSecond = try fingerprint(of: data, host: host, dirOverride: "rtl", firstChild: true)
    XCTAssertTrue(
      compare(rtlFirst, rtlSecond).matches,
      "rtl_layout_parity RTL render must be deterministic"
    )

    let ltrFirst = try fingerprint(of: data, host: host, dirOverride: "ltr", firstChild: true)
    let ltrSecond = try fingerprint(of: data, host: host, dirOverride: "ltr", firstChild: true)
    XCTAssertTrue(
      compare(ltrFirst, ltrSecond).matches,
      "rtl_layout_parity LTR render must be deterministic"
    )

    let diff = compare(rtlFirst, ltrFirst)
    XCTAssertFalse(
      diff.matches,
      "rtl_layout_parity RTL and LTR rasters must differ significantly (\(diff.summary))"
    )
    XCTAssertGreaterThan(
      diff.changedCellFraction,
      Self.minRtlChangedFraction,
      "Expected at least 10% of grid cells to flip between RTL and LTR (\(diff.summary))"
    )
  }

  /// `style_effects_parity`: CSS `z-index` orders siblings. In the track, DOM order A, B, C with
  /// z 2, -1, 1 paints B, C, A; among in-flow siblings the raised first box stays above the
  /// second. Probes are placed relative to each fixture box, found by its unique color.
  func testStyleEffectsParityStacksSiblingsByZIndex() throws {
    let (_, data) = try GoldenRoutes.load(
      suffix: "compilers/jsx/testdata/golden/aetherux/jsx/style_effects_parity.pb"
    )
    let host = GoldenRouteHost()
    var raw: [UInt8] = []
    _ = try render(of: data, host: host, pixels: { raw = $0 })
    let width = Int(GoldenRoutes.bounds.width)
    XCTAssertFalse(raw.isEmpty, "Could not read back the raster")
    func rgb(_ i: Int) -> Int {
      (Int(raw[i * 4]) << 16) | (Int(raw[i * 4 + 1]) << 8) | Int(raw[i * 4 + 2])
    }
    func origin(_ color: Int) throws -> (Int, Int) {
      var minX = Int.max
      var minY = Int.max
      for i in 0..<(raw.count / 4) where rgb(i) == color {
        minX = min(minX, i % width)
        minY = min(minY, i / width)
      }
      guard minX < Int.max else {
        throw XCTSkip(String(format: "no #%06X pixel in style_effects_parity", color))
      }
      return (minX, minY)
    }
    func near(_ expected: Int, _ actual: Int) -> Bool {
      abs(((expected >> 16) & 0xFF) - ((actual >> 16) & 0xFF))
        + abs(((expected >> 8) & 0xFF) - ((actual >> 8) & 0xFF))
        + abs((expected & 0xFF) - (actual & 0xFF)) <= 24
    }
    func probe(_ from: (Int, Int), _ dx: Int, _ dy: Int) -> Int {
      rgb((from.1 + dy) * width + from.0 + dx)
    }
    let track = try origin(0xE2E8F0)
    let flow = try origin(0x7C3AED)
    let checks: [(Int, Int, String)] = [
      (probe(track, 120, 50), 0xDC2626, "A (z 2) over B (z -1)"),
      (probe(track, 200, 70), 0x16A34A, "C (z 1) over B (z -1)"),
      (probe(track, 120, 95), 0x2563EB, "B above its parent's background"),
      (probe(flow, 100, 20), 0x7C3AED, "raised in-flow box over its later sibling"),
      (probe(flow, 160, 20), 0xF59E0B, "later sibling outside the overlap"),
    ]
    func bbox(_ color: Int) -> String {
      var x0 = Int.max
      var y0 = Int.max
      var x1 = -1
      var y1 = -1
      for i in 0..<(raw.count / 4) where rgb(i) == color {
        x0 = min(x0, i % width)
        y0 = min(y0, i / width)
        x1 = max(x1, i % width)
        y1 = max(y1, i / width)
      }
      return x1 < 0 ? "none" : "\(x0),\(y0)-\(x1),\(y1)"
    }
    let layout =
      "track \(bbox(0xE2E8F0)) A \(bbox(0xDC2626)) B \(bbox(0x2563EB)) C \(bbox(0x16A34A))"
      + " raised \(bbox(0x7C3AED)) under \(bbox(0xF59E0B))"
    func check(_ c: (Int, Int, String)) {
      let (actual, expected, what) = c
      XCTAssertTrue(
        near(expected, actual),
        String(format: "%@: expected #%06X, got #%06X", what, expected, actual) + " (\(layout))")
    }
    checks.forEach(check)

    // Inset shadows, placed from the stripes box (#0EA5E9): the field sits one 116pt pitch to
    // the left of the card above the stripes, the ring one pitch to the right, 68pt higher.
    let stripes = try origin(0x0EA5E9)
    func luma(_ c: Int) -> Int {
      (((c >> 16) & 0xFF) * 299 + ((c >> 8) & 0xFF) * 587 + (c & 0xFF) * 114) / 1000
    }
    let fieldEdge = luma(probe(stripes, -116 + 52, -68 + 1))
    let fieldCenter = luma(probe(stripes, -116 + 52, -68 + 40))
    XCTAssertGreaterThanOrEqual(fieldCenter, 245, "inset field center stays white")
    XCTAssertLessThan(fieldEdge, fieldCenter - 25, "inset field top inner edge is shaded")
    check((probe(stripes, 116 + 52, -68 + 1), 0x2563EB, "inset ring band"))
    check((probe(stripes, 116 + 52, -68 + 20), 0xEFF6FF, "inset ring interior"))
    // 20pt stripes repeat; 16pt dots repeat (matching RenderParityTest.kt).
    check((probe(stripes, 15, 40), 0xE0F2FE, "stripe 0 light half"))
    check((probe(stripes, 25, 40), 0x0EA5E9, "stripe 1 blue half"))
    check((probe(stripes, -116 + 8, 8), 0x64748B, "dot at tile (0,0)"))
    check((probe(stripes, -116 + 40, 56), 0x64748B, "dot at tile (2,3)"))
    check((probe(stripes, -116 + 16, 16), 0xFFFFFF, "between dots"))
  }

  /// Whole-app `ar-XB` RTL pseudo-locale smoke test: mounts every golden route with
  /// `sys.locale = "ar-XB"` and `sys.dir = "rtl"` and verifies each route renders deterministically
  /// without crashing.
  func testWholeAppArXbSmokeRendersDeterministically() throws {
    let host = GoldenRouteHost()
    for suffix in GoldenRoutes.suffixes {
      let (routeName, data) = try GoldenRoutes.load(suffix: suffix)
      let first = try fingerprint(
        of: data, host: host, localeOverride: "ar-XB", dirOverride: "rtl")
      let second = try fingerprint(
        of: data, host: host, localeOverride: "ar-XB", dirOverride: "rtl")
      let selfComparison = compare(first, second)
      XCTAssertTrue(
        selfComparison.matches,
        "\(routeName) does not render deterministically under ar-XB (\(selfComparison.summary))"
      )
    }
  }

  /// Every zoo case matches the shared, Android-recorded RGBA golden within the cross-platform
  /// tolerance, and each logical LTR case differs from its RTL twin.
  func testVisualStyleZooMatchesSharedGolden() throws {
    let host = GoldenRouteHost()
    let golden = try decode(ZooGolden.self, suffix: Self.zooGoldenSuffix)
    let allowlist = try loadAllowlist()
    var fresh: [String: Data] = [:]
    var diverged = Set<String>()
    var failures: [String] = []
    let cases = try zooCases()
    XCTAssertGreaterThanOrEqual(cases.count, 24)
    for c in cases {
      let first = try fingerprint(of: TestLinker.link(c.raw), host: host, dirOverride: c.dir)
      let selfComparison = compare(
        first, try fingerprint(of: TestLinker.link(c.raw), host: host, dirOverride: c.dir))
      XCTAssertTrue(
        selfComparison.matches,
        "\(c.id) does not render deterministically (\(selfComparison.summary))")
      fresh[c.id] = first
      guard let hex = golden.cases[c.id], let expected = Data(hex: hex) else {
        failures.append("\(c.id) has no entry in visual_style_zoo_rgba.json")
        print("VISUAL_ZOO_RGBA_IOS \(c.id) \(first.hexString)")
        continue
      }
      let cmp = compare(expected, first, similarDelta: Self.zooMaxCellDelta)
      print("ZOO \(c.id): \(cmp.summary)")
      if cmp.similarCellFraction < Self.zooMinSimilarFraction {
        diverged.insert(c.id)
        print("VISUAL_ZOO_RGBA_IOS \(c.id) \(first.hexString)")
        if allowlist[c.id] == nil {
          failures.append("\(c.id) differs from the shared zoo golden (\(cmp.summary))")
        }
      }
    }
    for id in allowlist.keys.sorted() where !diverged.contains(id) {
      failures.append("\(id) now matches the zoo golden; delete it from the iOS allowlist")
    }
    for c in cases where c.id.hasSuffix("_ltr") {
      let twin = String(c.id.dropLast(4)) + "_rtl"
      guard let a = fresh[c.id], let b = fresh[twin] else {
        failures.append("\(c.id) has no RTL twin \(twin)")
        continue
      }
      let d = compare(a, b)
      if d.changedCellFraction < Self.minRtlChangedFraction {
        failures.append(
          "\(c.id) and \(twin) render alike (\(d.summary)); logical styles did not mirror")
      }
    }
    XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
  }

  /// The flat canvas list path draws what the native SwiftUI tree draws, for every zoo case and
  /// golden route, in two comparisons (the same as `RenderParityTest.kt`):
  /// - **flat**: `flatCanvasLists` off vs on with `fastText` on in both, so only the flat canvas
  ///   differs (it always draws text with FastText);
  /// - **fast_path** (plan WS5.3 as written): `flatCanvasLists` + `fastText` both off vs both on.
  ///
  /// Each must reach `flatMinSimilarFraction` of the cells within `flatMaxCellDelta`/255. Known
  /// divergences are listed in `conformance/testdata/flat_canvas_render_allowlist.json` as
  /// `ios/<comparison>/<screen>` with the similarity they must not fall below; an entry that
  /// reaches the threshold fails, so the list only shrinks.
  func testFlatCanvasMatchesNativeTreeRender() throws {
    let host = GoldenRouteHost()
    let allowlist = try loadFlatAllowlist()
    // Screens are (re)linked or reloaded right before each mount: see `zooCases`.
    var screens: [(String, () throws -> Data, String?)] = try zooCases().map { z in
      ("zoo:\(z.id)", { TestLinker.link(z.raw) }, z.dir)
    }
    for suffix in GoldenRoutes.suffixes {
      let name = try GoldenRoutes.load(suffix: suffix).name
      screens.append(("route:\(name)", { try GoldenRoutes.load(suffix: suffix).data }, nil))
    }
    var failures: [String] = []
    var seen = Set<String>()
    var flatDrawn = 0
    func check(_ comparison: String, _ name: String, _ native: Data, _ flat: Data) {
      let c = compare(native, flat, similarDelta: Self.flatMaxCellDelta)
      let key = "ios/\(comparison)/\(name)"
      print("FLAT_VS_NATIVE \(key) \(c.summary)")
      let floor = allowlist[key]
      if floor != nil { seen.insert(key) }
      if c.similarCellFraction >= Self.flatMinSimilarFraction {
        if floor != nil {
          failures.append("\(key) now matches (\(c.summary)); delete its allowlist entry")
        }
        return
      }
      print("FLAT_DIFF_RGBA \(key) \(native.hexString) \(flat.hexString)")
      if let floor {
        if c.similarCellFraction < floor - Self.similaritySlack {
          failures.append(
            "\(key) regressed below its allowlisted similarity \(floor) (\(c.summary))")
        }
      } else {
        failures.append("\(key): flat canvas differs from the native tree (\(c.summary))")
      }
    }
    for (name, data, dir) in screens {
      let standard = try withFlags(flat: false, fastText: false) {
        try render(of: data(), host: host, dirOverride: dir).grid
      }
      let fastTextNative = try withFlags(flat: false, fastText: true) {
        try render(of: data(), host: host, dirOverride: dir).grid
      }
      let (flat, hosts) = try withFlags(flat: true, fastText: true) {
        try render(of: data(), host: host, dirOverride: dir)
      }
      print("FLAT_HOSTS \(name) \(hosts)")
      if hosts > 0 { flatDrawn += 1 }
      check("flat", name, fastTextNative, flat)
      check("fast_path", name, standard, flat)
    }
    for key in allowlist.keys.sorted() where !seen.contains(key) {
      failures.append("\(key) names no screen; delete it")
    }
    XCTAssertGreaterThanOrEqual(
      flatDrawn, Self.minFlatDrawnCases,
      "the flat canvas drew too few screens; the comparison would be vacuous")
    XCTAssertTrue(failures.isEmpty, failures.joined(separator: "\n"))
  }

  /// Verifies that opening the Markdown mobile navigation drawer (`ae_doc_drawer` in
  /// `07_doc_shell_navigation.pb`) inside `AetherHost` renders:
  /// 1. A darkened modal backdrop scrim outside the drawer panel on the right (`x = 340`).
  /// 2. An opaque white drawer panel surface (`#FFFFFF`), ignoring `.ae-drawer`'s backdrop scrim
  ///    token (`--color-surface-overlay`).
  /// 3. Flat, shadow-free active nav pills (`Overview`, `#EFF6FF`) and text rows (`Quickstart`)
  ///    without any per-subview `.shadow(radius: 5)` halo bleeding onto the white panel below them.
  func testMarkdownOpenDrawerRendersOpaqueSurfaceWithoutTextOrActivePillDropShadow() throws {
    let screenData = try XCTUnwrap(
      TestLinker.goldenRoute("compilers/md/testdata/golden/07_doc_shell_navigation.pb"),
      "Expected linked 07_doc_shell_navigation.pb in route_goldens_native"
    )
    let prevAnimations = UIView.areAnimationsEnabled
    UIView.setAnimationsEnabled(false)
    let prevCapture = PerfFlags.captureLayoutBounds
    PerfFlags.captureLayoutBounds = true
    LayoutBoundsRegistry.clear()
    let host = GoldenRouteHost()
    let viewport = AetherHostState()
    let stateStore = StateStore()
    defer {
      host.unmount()
      PerfFlags.captureLayoutBounds = prevCapture
      LayoutBoundsRegistry.clear()
      UIView.setAnimationsEnabled(prevAnimations)
      withExtendedLifetime(viewport) {}
    }

    try applySerializedLayout(bytes: screenData, viewportState: viewport, stateStore: stateStore)
    stateStore.setState(key: "__ae_doc_drawer_open", value: "true")
    _ = try viewport.applyDataUpdate(updates: ["__ae_doc_drawer_open": "true"])
    registerViewportGeneration(vp: viewport.getRawPointerOrZero())

    host.hostingController.rootView = AnyView(
      AetherHost(
        viewportState: viewport,
        stateStore: stateStore,
        trust: .hostOwned
      )
      .environment(\.aetherReduceMotion, true)
      .frame(width: GoldenRoutes.bounds.width, height: GoldenRoutes.bounds.height)
      .coordinateSpace(name: "aether_viewport_root")
      .ignoresSafeArea(.all)
    )
    host.renderUntilStable()
    GoldenRoutes.settle(0.08)
    host.renderUntilStable()

    let bounds = LayoutBoundsRegistry.snapshot()
    let panelRect = try XCTUnwrap(bounds["ae_doc_mobile_inner"], "Missing ae_doc_mobile_inner")
    let overviewRect = try XCTUnwrap(bounds["ae_sb_m_lnk_0_0"], "Missing active Overview link")
    let quickstartRect = try XCTUnwrap(bounds["ae_sb_m_lnk_0_1"], "Missing Quickstart link")

    let image = host.rasterize(scale: 1)
    let raw = try XCTUnwrap(Self.rgbaPixels(of: image), "Could not read back open-drawer raster")
    let width = Int(GoldenRoutes.bounds.width)
    func pixel(_ x: Int, _ y: Int) -> (r: Int, g: Int, b: Int) {
      let i = (y * width + x) * 4
      return (Int(raw[i]), Int(raw[i + 1]), Int(raw[i + 2]))
    }

    // 1. Outside the drawer panel on the right, the modal backdrop scrim darkens the page.
    let scrimPx = pixel(340, 320)
    XCTAssertLessThan(
      scrimPx.r, 180,
      "Expected darkened backdrop scrim outside drawer at (340, 320), got RGB(\(scrimPx.r), \(scrimPx.g), \(scrimPx.b))"
    )

    // 2. Inside the open drawer below the nav items, the panel surface is opaque white (#FFFFFF),
    // proving `.ae-drawer`'s `rgba(0,0,0,0.4)` overlay token is not used as the panel fill.
    let panelEmptyX = max(16, min(Int(panelRect.x + panelRect.width) - 16, 250))
    let panelSurfacePx = pixel(panelEmptyX, 580)
    XCTAssertGreaterThanOrEqual(
      panelSurfacePx.r, 248,
      "Expected opaque white drawer surface at (\(panelEmptyX), 580), got RGB(\(panelSurfacePx.r), \(panelSurfacePx.g), \(panelSurfacePx.b))"
    )
    XCTAssertGreaterThanOrEqual(panelSurfacePx.g, 248)
    XCTAssertGreaterThanOrEqual(panelSurfacePx.b, 248)

    // 3. Immediately below the active `Overview` pill (#EFF6FF) and below `Quickstart`, the gap
    // pixels remain pure flat white (#FFFFFF) with zero `.shadow(radius: 5)` gray halo.
    let probeX = Int((overviewRect.x + overviewRect.width * 0.5).rounded())
    let belowOverviewY = Int(overviewRect.y + overviewRect.height.rounded(.up)) + 3
    let belowOverviewPx = pixel(probeX, belowOverviewY)
    XCTAssertGreaterThanOrEqual(
      belowOverviewPx.r, 252,
      "Active Overview pill cast an unexpected drop shadow at (\(probeX), \(belowOverviewY)): RGB(\(belowOverviewPx.r), \(belowOverviewPx.g), \(belowOverviewPx.b))"
    )
    XCTAssertGreaterThanOrEqual(belowOverviewPx.g, 252)
    XCTAssertGreaterThanOrEqual(belowOverviewPx.b, 252)

    let belowQuickstartY = Int(quickstartRect.y + quickstartRect.height.rounded(.up)) + 3
    let belowQuickstartPx = pixel(probeX, belowQuickstartY)
    XCTAssertGreaterThanOrEqual(
      belowQuickstartPx.r, 252,
      "Quickstart row cast an unexpected drop shadow at (\(probeX), \(belowQuickstartY)): RGB(\(belowQuickstartPx.r), \(belowQuickstartPx.g), \(belowQuickstartPx.b))"
    )
    XCTAssertGreaterThanOrEqual(belowQuickstartPx.g, 252)
    XCTAssertGreaterThanOrEqual(belowQuickstartPx.b, 252)
  }

  // MARK: - Helpers

  private func withFlags<T>(flat: Bool, fastText: Bool, _ body: () throws -> T) rethrows -> T {
    let prevFlat = PerfFlags.flatCanvasLists
    let prevFast = PerfFlags.fastText
    let prevProbe = LayoutBoundsProbe.enabled
    PerfFlags.flatCanvasLists = flat
    PerfFlags.fastText = fastText
    LayoutBoundsProbe.enabled = true
    defer {
      PerfFlags.flatCanvasLists = prevFlat
      PerfFlags.fastText = prevFast
      LayoutBoundsProbe.enabled = prevProbe
    }
    return try body()
  }

  /// `ios/...` entries of `flat_canvas_render_allowlist.json`: key -> allowlisted similarity.
  private func loadFlatAllowlist() throws -> [String: Double] {
    guard let url = GoldenRoutes.runfileURL(suffix: Self.flatAllowlistSuffix) else {
      XCTFail("Missing \(Self.flatAllowlistSuffix) in runfiles")
      throw XCTSkip("allowlist missing")
    }
    let obj = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
    let all = obj?["divergences"] as? [String: [String: Any]] ?? [:]
    var out: [String: Double] = [:]
    for (key, entry) in all where key.hasPrefix("ios/") {
      out[key] = (entry["min_similar"] as? NSNumber)?.doubleValue ?? 1
    }
    return out
  }

  private func decode<T: Decodable>(_ type: T.Type, suffix: String) throws -> T {
    guard let url = GoldenRoutes.runfileURL(suffix: suffix) else {
      XCTFail("Missing \(suffix) in runfiles")
      throw XCTSkip("fixture missing")
    }
    return try JSONDecoder().decode(type, from: Data(contentsOf: url))
  }

  private func loadFixture() throws -> Fixture {
    try decode(Fixture.self, suffix: Self.fixtureSuffix)
  }

  private func loadAllowlist() throws -> [String: String] {
    guard let url = GoldenRoutes.runfileURL(suffix: Self.zooAllowlistSuffix) else {
      XCTFail("Missing \(Self.zooAllowlistSuffix) in runfiles")
      throw XCTSkip("allowlist missing")
    }
    let obj = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
    return obj?["divergences"] as? [String: String] ?? [:]
  }

  /// The zoo cases, unlinked: link each (`TestLinker.link`) right before mounting it, since linking
  /// loads the process-wide style table and a golden route loads its own.
  private func zooCases() throws -> [(id: String, dir: String, raw: Data)] {
    let corpus = try decode(ZooCorpus.self, suffix: Self.zooCorpusSuffix)
    return try corpus.cases.map { c in
      let pb = try XCTUnwrap(Data(base64Encoded: c.screen_pb_base64), "bad base64 in \(c.id)")
      return (c.id, c.dir, pb)
    }
  }

  private func writeOutput(_ name: String, _ object: [String: Any]) throws {
    guard let dir = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] else {
      return
    }
    let data = try JSONSerialization.data(
      withJSONObject: object, options: [.sortedKeys, .prettyPrinted])
    try data.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name))
  }

  /// Mounts `data` (or its root's first child) in a fresh viewport, lets mount-time work land, and
  /// returns the RGBA fingerprint and how many flat canvas hosts drew a scene.
  private func render(
    of data: Data,
    host: GoldenRouteHost,
    localeOverride: String? = nil,
    dirOverride: String? = nil,
    firstChild: Bool = false,
    pixels: (([UInt8]) -> Void)? = nil
  ) throws -> (grid: Data, flatHosts: Int) {
    let viewport = AetherHostState()
    let stateStore = StateStore()
    let tracker = NodeInvalidationTracker()
    LayoutBoundsProbe.clear()
    defer {
      host.unmount()
      LayoutBoundsProbe.clear()
      withExtendedLifetime(viewport) {}
    }
    try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
    if let localeOverride {
      stateStore.setState(key: "sys.locale", value: localeOverride)
    }
    if let dirOverride {
      stateStore.setState(key: "sys.dir", value: dirOverride)
    }
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    var root = upbRoot(vp: vp)
    if firstChild {
      root = root.child(vp: vp, index: 0)
      XCTAssertTrue(root.resolves(vp: vp), "Expected a first child under the root")
    }
    host.mount(
      root: root, viewport: viewport, stateStore: stateStore, tracker: tracker,
      ignoresSafeArea: true)
    GoldenRoutes.settle(0.1)
    var waitedForImages = 0
    while InFlightImageLoads.shared.hasActiveLoads && waitedForImages < 20 {
      GoldenRoutes.settle(0.05)
      waitedForImages += 1
    }
    GoldenRoutes.settle(0.05)
    host.layout()
    let flatHosts = LayoutBoundsProbe.attachedFlatHostCount(vp: vp)
    let image = host.rasterize(scale: 1)
    if let pixels, let raw = Self.rgbaPixels(of: image) {
      pixels(raw)
    }
    let grid = try XCTUnwrap(Self.rgbaGrid(of: image), "Could not read back the raster")
    return (grid, flatHosts)
  }

  private func fingerprint(
    of data: Data, host: GoldenRouteHost, localeOverride: String? = nil,
    dirOverride: String? = nil, firstChild: Bool = false
  ) throws -> Data {
    try render(
      of: data, host: host, localeOverride: localeOverride, dirOverride: dirOverride,
      firstChild: firstChild
    ).grid
  }

  /// The image's sRGB RGBA bytes (premultiplied), row-major, at the golden viewport size.
  private static func rgbaPixels(of image: UIImage) -> [UInt8]? {
    guard let cgImage = image.cgImage else { return nil }
    let width = Int(GoldenRoutes.bounds.width)
    let height = Int(GoldenRoutes.bounds.height)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    let drawn: Bool = pixels.withUnsafeMutableBytes { buffer in
      guard
        let context = CGContext(
          data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { return false }
      context.interpolationQuality = .none
      context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
      return true
    }
    return drawn ? pixels : nil
  }

  /// Averages the image's R, G, B and A over `cell`x`cell` blocks, row-major, 4 bytes per cell.
  private static func rgbaGrid(of image: UIImage) -> Data? {
    guard let cgImage = image.cgImage else { return nil }
    let width = Int(GoldenRoutes.bounds.width)
    let height = Int(GoldenRoutes.bounds.height)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    let drawn: Bool = pixels.withUnsafeMutableBytes { buffer in
      guard
        let context = CGContext(
          data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { return false }
      context.interpolationQuality = .none
      context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
      return true
    }
    guard drawn else { return nil }

    var grid = Data(count: gridWidth * gridHeight * 4)
    for gy in 0..<gridHeight {
      for gx in 0..<gridWidth {
        var sums = [0, 0, 0, 0]
        for y in (gy * cell)..<((gy + 1) * cell) {
          let row = y * width * 4
          for x in (gx * cell)..<((gx + 1) * cell) {
            for ch in 0..<4 {
              sums[ch] += Int(pixels[row + x * 4 + ch])
            }
          }
        }
        let o = (gy * gridWidth + gx) * 4
        for ch in 0..<4 {
          grid[o + ch] = UInt8(sums[ch] / (cell * cell))
        }
      }
    }
    return grid
  }

  private func compare(_ expected: Data, _ actual: Data, similarDelta: Int = flatMaxCellDelta)
    -> Comparison
  {
    guard !expected.isEmpty, expected.count == actual.count else {
      return Comparison(
        meanAbsDiff: 255, changedCellFraction: 1, similarCellFraction: 0,
        similarDelta: similarDelta, maxCellDelta: 255)
    }
    let e = [UInt8](expected)
    let a = [UInt8](actual)
    var total = 0
    var changed = 0
    var similar = 0
    var maxDelta = 0
    let cells = e.count / 4
    for c in 0..<cells {
      var cellMax = 0
      for ch in 0..<4 {
        let d = abs(Int(e[c * 4 + ch]) - Int(a[c * 4 + ch]))
        total += d
        cellMax = max(cellMax, d)
      }
      if cellMax > Self.changedCellThreshold { changed += 1 }
      if cellMax <= similarDelta { similar += 1 }
      maxDelta = max(maxDelta, cellMax)
    }
    return Comparison(
      meanAbsDiff: Double(total) / Double(e.count),
      changedCellFraction: Double(changed) / Double(cells),
      similarCellFraction: Double(similar) / Double(cells),
      similarDelta: similarDelta,
      maxCellDelta: maxDelta)
  }
}

extension Data {
  fileprivate var hexString: String {
    map { String(format: "%02x", $0) }.joined()
  }

  fileprivate init?(hex: String) {
    guard hex.count % 2 == 0 else { return nil }
    var bytes = [UInt8]()
    bytes.reserveCapacity(hex.count / 2)
    var index = hex.startIndex
    while index < hex.endIndex {
      let next = hex.index(index, offsetBy: 2)
      guard let byte = UInt8(hex[index..<next], radix: 16) else { return nil }
      bytes.append(byte)
      index = next
    }
    self.init(bytes)
  }
}
