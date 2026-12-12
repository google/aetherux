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

final class SheetDetentsTest: XCTestCase {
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
    let suffix = "conformance/testdata/sheet_detent_vectors.json"
    let candidates = [
      URL(fileURLWithPath: suffix),
      ProcessInfo.processInfo.environment["TEST_SRCDIR"].map {
        URL(fileURLWithPath: $0).appendingPathComponent("_main").appendingPathComponent(suffix)
      },
      Bundle(for: Self.self).resourceURL?.appendingPathComponent(suffix),
      Bundle(for: Self.self).url(forResource: "sheet_detent_vectors", withExtension: "json"),
    ].compactMap { $0 } + Self.runfilesMatches(suffix)
    let url = try XCTUnwrap(
      candidates.first(where: { FileManager.default.fileExists(atPath: $0.path) }),
      "sheet_detent_vectors.json missing from \(candidates.map(\.path))")
    let data = try Data(contentsOf: url)
    return try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
  }

  func testMatchesSharedVectors() throws {
    let v = try vectors()
    for c in v["resolve"] as? [[String: Any]] ?? [] {
      let detents: [SheetDetentSpec] = (c["detents"] as? [[String: Any]] ?? []).map { d in
        if let f = d["fraction"] as? NSNumber { return .fraction(f.doubleValue) }
        if let h = d["height_dp"] as? NSNumber { return .heightDp(h.doubleValue) }
        return .fitContent
      }
      let peek = (c["peek_fraction"] as? NSNumber)?.doubleValue
      let got = SheetDetentMath.resolveDetents(
        detents, peekFraction: peek,
        viewportHeight: (c["viewport_height"] as? NSNumber)?.doubleValue ?? 0,
        contentHeight: (c["content_height"] as? NSNumber)?.doubleValue ?? 0)
      let expected = (c["expected"] as? [NSNumber] ?? []).map(\.doubleValue)
      XCTAssertEqual(got.count, expected.count, "\(c)")
      for (a, b) in zip(got, expected) {
        XCTAssertEqual(a, b, accuracy: 1e-4, "\(c)")
      }
    }
    for c in v["nearest"] as? [[String: Any]] ?? [] {
      let heights = (c["heights"] as? [NSNumber] ?? []).map(\.doubleValue)
      let got = SheetDetentMath.nearestDetent(
        heights: heights,
        currentHeight: (c["current_height"] as? NSNumber)?.doubleValue ?? 0,
        velocityY: (c["velocity_y"] as? NSNumber)?.doubleValue ?? 0,
        apple: (c["family"] as? String) == "apple",
        dismissible: c["dismissible"] as? Bool ?? true)
      let expected = (c["expected"] as? NSNumber)?.intValue
      XCTAssertEqual(got, expected, "\(c)")
    }
    for c in v["drag_indicator"] as? [[String: Any]] ?? [] {
      let explicit = c["explicit"] as? Bool
      let got = SheetDetentMath.showDragIndicator(
        explicit: explicit,
        detentCount: (c["detent_count"] as? NSNumber)?.intValue ?? 1,
        apple: (c["family"] as? String) == "apple")
      XCTAssertEqual(got, c["expected"] as? Bool, "\(c)")
    }
    for c in v["background_interaction"] as? [[String: Any]] ?? [] {
      let got = SheetDetentMath.allowsBackgroundInteraction(
        modal: c["modal"] as? Bool ?? true,
        activeIndex: (c["active_index"] as? NSNumber)?.intValue ?? 0,
        upTo: (c["up_to"] as? NSNumber)?.intValue)
      XCTAssertEqual(got, c["expected"] as? Bool, "\(c)")
    }
  }
}
