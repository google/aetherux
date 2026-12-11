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

import Foundation
import XCTest

@testable import AetherUXSdk

/// The collapsing header (STATE_SEMANTICS.md §13): `CollapsingHeaderMath` against
/// `conformance/testdata/collapsing_header_vectors.json`, and the model iOS draws the header from
/// (height, fraction writes, snap targets).
final class CollapsingHeaderTest: XCTestCase {

  private func loadVectors() throws -> [String: Any] {
    var data: Data?
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("collapsing_header_vectors.json") {
          data = try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
          break
        }
      }
    }
    if data == nil,
      let url = Bundle(for: type(of: self)).url(
        forResource: "collapsing_header_vectors", withExtension: "json")
    {
      data = try Data(contentsOf: url)
    }
    guard let data else {
      throw XCTSkip("collapsing_header_vectors.json not present in runfiles")
    }
    return try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
  }

  private func num(_ v: Any?) -> Double {
    (v as? NSNumber)?.doubleValue ?? .nan
  }

  func testMetricsVectors() throws {
    let v = try loadVectors()
    for c in try XCTUnwrap(v["metrics"] as? [[String: Any]]) {
      let (e, col) = CollapsingHeaderMath.metrics(
        variant: Int32(num(c["variant"])), apple: (c["family"] as? String) == "apple")
      XCTAssertEqual(e, num(c["expanded"]), "\(c)")
      XCTAssertEqual(col, num(c["collapsed"]), "\(c)")
    }
  }

  func testSequenceVectors() throws {
    let v = try loadVectors()
    let tol = num(v["tolerance"])
    for c in try XCTUnwrap(v["sequences"] as? [[String: Any]]) {
      let behavior = Int32(num(c["behavior"]))
      let e = num(c["expanded"])
      let col = num(c["collapsed"])
      var height = e
      var offset = 0.0
      for s in try XCTUnwrap(c["steps"] as? [[String: Any]]) {
        let next = num(s["offset"])
        let delta = next.isFinite ? next - offset : 0
        height = CollapsingHeaderMath.height(
          behavior: behavior, expanded: e, collapsed: col, offset: next, previous: height,
          delta: delta)
        offset = next.isFinite ? max(next, 0) : 0
        XCTAssertEqual(height, num(s["height"]), accuracy: tol, "\(c) \(s)")
        XCTAssertEqual(
          CollapsingHeaderMath.fraction(
            behavior: behavior, expanded: e, collapsed: col, height: height),
          num(s["fraction"]), accuracy: 1e-4, "\(s)")
        let snapH = s["snap_height"].map { num($0) }
        XCTAssertEqual(
          CollapsingHeaderMath.snapHeight(
            behavior: behavior, expanded: e, collapsed: col, height: height), snapH, "\(s)")
        if behavior != CollapsingHeaderMath.enterAlways {
          let snapO = s["snap_offset"].map { num($0) }
          XCTAssertEqual(
            CollapsingHeaderMath.snapOffset(
              behavior: behavior, expanded: e, collapsed: col, offset: offset), snapO, "\(s)")
        }
      }
    }
    for c in v["requests"] as? [[String: Any]] ?? [] {
      let (e, col) = CollapsingHeaderMath.metrics(
        variant: Int32(c["variant"] as? Int ?? 0),
        apple: (c["family"] as? String) == "apple")
      let got = CollapsingHeaderMath.fractionRequest(
        behavior: Int32(c["behavior"] as? Int ?? 0),
        expanded: e,
        collapsed: col,
        offset: num(c["offset"]),
        extent: num(c["extent"]),
        height: num(c["height"]),
        requested: num(c["requested"]))
      let expected: CollapsingHeaderMath.FractionRequest?
      if let r = c["result"] as? [String: Any] {
        if let st = r["scroll_to"] {
          expected = .scrollTo(num(st))
        } else {
          expected = .height(num(r["height"]))
        }
      } else {
        expected = nil
      }
      XCTAssertEqual(got, expected, "\(c)")
    }
  }

  func testNativeNavBarSelection() {
    XCTAssertTrue(
      CollapsingHeaderMath.usesNativeNavBar(
        isNavStackRoot: true, titleIsText: true, variant: 1,
        behavior: CollapsingHeaderMath.exitUntilCollapsed))
    XCTAssertTrue(
      CollapsingHeaderMath.usesNativeNavBar(
        isNavStackRoot: true, titleIsText: true, variant: CollapsingHeaderMath.variantSmall,
        behavior: CollapsingHeaderMath.pinned))
    XCTAssertFalse(
      CollapsingHeaderMath.usesNativeNavBar(
        isNavStackRoot: false, titleIsText: true, variant: 1,
        behavior: CollapsingHeaderMath.exitUntilCollapsed))
    XCTAssertFalse(
      CollapsingHeaderMath.usesNativeNavBar(
        isNavStackRoot: true, titleIsText: false, variant: 1,
        behavior: CollapsingHeaderMath.exitUntilCollapsed))
    XCTAssertFalse(
      CollapsingHeaderMath.usesNativeNavBar(
        isNavStackRoot: true, titleIsText: true, variant: 1,
        behavior: CollapsingHeaderMath.enterAlways))
    XCTAssertFalse(
      CollapsingHeaderMath.usesNativeNavBar(
        isNavStackRoot: true, titleIsText: true, variant: 1,
        behavior: CollapsingHeaderMath.pinned))
  }

  func testModelFollowsTheOffsetAndWritesEachFractionOnce() {
    let model = CollapsingHeaderModel()
    var writes: [Double] = []
    model.onFraction = { writes.append($0) }
    model.configure(
      behavior: CollapsingHeaderMath.exitUntilCollapsed, expanded: 96, collapsed: 44, snaps: true)
    XCTAssertEqual(model.height, 96)
    XCTAssertEqual(writes, [0])
    model.update(offset: -30)  // The bounce reads as the top.
    XCTAssertEqual(model.height, 96)
    model.update(offset: 26)
    XCTAssertEqual(model.height, 70)
    model.update(offset: 26)
    model.update(offset: 300)
    XCTAssertEqual(model.height, 44)
    XCTAssertEqual(writes, [0, 0.5, 1], "a fraction that does not change is not written again")
  }

  func testSnapTargets() {
    let model = CollapsingHeaderModel()
    model.configure(
      behavior: CollapsingHeaderMath.exitUntilCollapsed, expanded: 96, collapsed: 44, snaps: true)
    model.update(offset: 20)
    XCTAssertEqual(model.snapTarget().offset, 0, "less than half collapsed expands")
    model.update(offset: 30)
    XCTAssertEqual(model.snapTarget().offset, 52, "half or more collapses")
    model.update(offset: 300)
    XCTAssertNil(model.snapTarget().offset, "an end never snaps")

    model.configure(
      behavior: CollapsingHeaderMath.exitUntilCollapsed, expanded: 96, collapsed: 44, snaps: false)
    model.update(offset: 20)
    XCTAssertNil(model.snapTarget().offset)

    let enter = CollapsingHeaderModel()
    enter.configure(
      behavior: CollapsingHeaderMath.enterAlways, expanded: 44, collapsed: 44, snaps: true)
    enter.update(offset: 300)
    enter.update(offset: 290)
    XCTAssertEqual(enter.height, 10)
    XCTAssertEqual(enter.snapTarget().height, 0)
    enter.setHeight(0)
    XCTAssertEqual(enter.fraction, 1)
  }
}
