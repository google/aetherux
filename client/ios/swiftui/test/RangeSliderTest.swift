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

final class RangeSliderTest: XCTestCase {
  /// Any runfiles path ending in `suffix`; covers repositories that place the data under a prefix.
  private static func runfilesMatches(_ suffix: String) -> [URL] {
    guard let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] else { return [] }
    let enumerator = FileManager.default.enumerator(atPath: srcDir)
    while let element = enumerator?.nextObject() as? String {
      if element.hasSuffix(suffix) {
        return [URL(fileURLWithPath: srcDir).appendingPathComponent(element)]
      }
    }
    return []
  }

  private func vectors() throws -> [String: Any] {
    let suffix = "conformance/testdata/range_slider_vectors.json"
    let candidates = [
      URL(fileURLWithPath: suffix),
      ProcessInfo.processInfo.environment["TEST_SRCDIR"].map {
        URL(fileURLWithPath: $0).appendingPathComponent("_main").appendingPathComponent(suffix)
      },
      Bundle(for: Self.self).resourceURL?.appendingPathComponent(suffix),
      Bundle(for: Self.self).url(forResource: "range_slider_vectors", withExtension: "json"),
    ].compactMap { $0 } + Self.runfilesMatches(suffix)
    let url = try XCTUnwrap(
      candidates.first(where: { FileManager.default.fileExists(atPath: $0.path) }),
      "range_slider_vectors.json missing from \(candidates.map(\.path))")
    let data = try Data(contentsOf: url)
    return try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
  }

  func testNegativeMinimumIsKept() {
    let range = sanitizeNumericRange(min: -0.35, max: 0.35, step: 0.01)
    XCTAssertEqual(range.min, -0.35)
    XCTAssertEqual(range.max, 0.35)
    XCTAssertEqual(range.step, 0.01)
  }

  func testMatchesSharedVectors() throws {
    let v = try vectors()
    func num(_ any: Any?) -> Double { (any as? NSNumber)?.doubleValue ?? 0 }
    for c in v["clamp"] as? [[String: Any]] ?? [] {
      let (s, e) = RangeSliderMath.clampRange(
        start: num(c["start"]), end: num(c["end"]), min: num(c["min"]), max: num(c["max"]),
        step: num(c["step"]), minDistance: num(c["min_distance"]),
        movedStart: c["moved_start"] as? Bool ?? true)
      XCTAssertEqual(s, num(c["expected_start"]), accuracy: 1e-4, "\(c)")
      XCTAssertEqual(e, num(c["expected_end"]), accuracy: 1e-4, "\(c)")
    }
    for c in v["step"] as? [[String: Any]] ?? [] {
      let (s, e) = RangeSliderMath.stepRange(
        start: num(c["start"]), end: num(c["end"]), min: num(c["min"]), max: num(c["max"]),
        step: num(c["step"]), minDistance: num(c["min_distance"]),
        thumbStart: c["thumb_start"] as? Bool ?? true,
        deltaSteps: (c["delta_steps"] as? NSNumber)?.intValue ?? 0)
      XCTAssertEqual(s, num(c["expected_start"]), accuracy: 1e-4, "\(c)")
      XCTAssertEqual(e, num(c["expected_end"]), accuracy: 1e-4, "\(c)")
    }
  }
}
