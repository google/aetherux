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

#if canImport(UIKit)
  import UIKit
#endif

/// `GesturePhysics` against `conformance/testdata/gesture_vectors.json` (STATE_SEMANTICS.md §31),
/// replayed in both families (iOS itself is the Apple family), the vectors the core, the web
/// runtime, Android and Flutter replay too.
final class GesturePhysicsTest: XCTestCase {

  private struct Tolerance: Decodable {
    let position: Double
    let projection: Double
    let transform: Double
  }

  private struct BoundsCase: Decodable {
    let value: Double
    let min: Double?
    let max: Double?
    let behavior: Int32
    let coefficient: Double?
    let dimension: Double?
    let expected: [String: Double]
  }

  private struct ProjectionCase: Decodable {
    let position: Double
    let velocity: Double
    let expected: [String: Double]
  }

  private struct ReleaseWant: Decodable {
    let target: Double
    let index: Int?
  }

  private struct ReleaseCase: Decodable {
    let position: Double
    let velocity: Double
    let snap_points: [Double]
    let min: Double?
    let max: Double?
    let same_index: Bool
    let expected: [String: ReleaseWant?]
  }

  private struct PinchCase: Decodable {
    let start: Double
    let gesture_scale: Double
    let min: Double?
    let max: Double?
    let expected: Double
  }

  private struct TransformWant: Decodable {
    let value: Double
    let settle: Double?
  }

  private struct TransformCase: Decodable {
    let kind: String
    let start: Double
    let delta: Double
    let min: Double?
    let max: Double?
    let behavior: Int32
    let expected: [String: TransformWant]
  }

  private struct SnapFractionCase: Decodable {
    let points: [Double]
    let fractions: [Double]
    let size: Double
    let expected: [Double]
  }

  private struct Vectors: Decodable {
    let platforms: [String: String]
    let tolerance: Tolerance
    let bounds: [BoundsCase]
    let projection: [ProjectionCase]
    let release: [ReleaseCase]
    let snap_fractions: [SnapFractionCase]
    let pinch: [PinchCase]
    let transform: [TransformCase]
  }

  private let families: [(String, Bool)] = [("material", true), ("apple", false)]

  private func loadVectors() throws -> Vectors {
    var data: Data?
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("gesture_vectors.json") {
          data = try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
          break
        }
      }
    }
    if data == nil,
      let url = Bundle(for: type(of: self)).url(
        forResource: "gesture_vectors", withExtension: "json")
    {
      data = try Data(contentsOf: url)
    }
    guard let data = data else { throw XCTSkip("gesture_vectors.json not present in runfiles") }
    return try JSONDecoder().decode(Vectors.self, from: data)
  }

  func testIosIsTheAppleFamily() throws {
    let v = try loadVectors()
    XCTAssertEqual(v.platforms["ios"], "apple")
    XCTAssertTrue(GesturePhysics.isRubberBand(1))
    XCTAssertFalse(GesturePhysics.isRubberBand(1, material: true))
  }

  func testBounds() throws {
    let v = try loadVectors()
    for c in v.bounds {
      for (name, material) in families {
        let got = GesturePhysics.applyBounds(
          c.value, min: c.min, max: c.max, behavior: c.behavior, coefficient: c.coefficient,
          material: material, dimension: c.dimension)
        XCTAssertEqual(
          got, c.expected[name] ?? .nan, accuracy: v.tolerance.position, "\(c) \(name)")
      }
    }
  }

  func testProjection() throws {
    let v = try loadVectors()
    for c in v.projection {
      for (name, material) in families {
        let got = c.position + GesturePhysics.flingDistance(c.velocity, material: material)
        XCTAssertEqual(
          got, c.expected[name] ?? .nan, accuracy: v.tolerance.projection, "\(c) \(name)")
      }
    }
  }

  func testSnapFractions() throws {
    let v = try loadVectors()
    XCTAssertFalse(v.snap_fractions.isEmpty)
    for c in v.snap_fractions {
      XCTAssertEqual(
        GesturePhysics.resolveSnapPoints(c.points, fractions: c.fractions, size: c.size),
        c.expected, "\(c)")
    }
  }

  func testRelease() throws {
    let v = try loadVectors()
    for c in v.release {
      var indices: [Int] = []
      for (name, material) in families {
        let got = GesturePhysics.releaseTarget(
          position: c.position, velocity: c.velocity, points: c.snap_points, min: c.min,
          max: c.max, material: material)
        guard let wantEntry = c.expected[name], let want = wantEntry else {
          XCTAssertNil(got, "\(c) \(name)")
          continue
        }
        guard let got else {
          XCTFail("\(c) \(name): no target")
          continue
        }
        XCTAssertEqual(got.0, want.target, accuracy: v.tolerance.position, "\(c) \(name)")
        XCTAssertEqual(got.1, want.index ?? -1, "\(c) \(name)")
        indices.append(got.1)
      }
      if c.same_index { XCTAssertLessThanOrEqual(Set(indices).count, 1, "\(c)") }
    }
  }

  func testPinch() throws {
    let v = try loadVectors()
    for c in v.pinch {
      XCTAssertEqual(
        GesturePhysics.pinchScale(
          start: c.start, gestureScale: c.gesture_scale, min: c.min, max: c.max),
        c.expected, accuracy: 1e-9)
    }
  }

  func testTransform() throws {
    let v = try loadVectors()
    for c in v.transform {
      for (name, _) in families {
        let got =
          c.kind == "scale"
          ? GesturePhysics.boundedScale(
            start: c.start, gestureScale: c.delta, min: c.min, max: c.max, behavior: c.behavior)
          : GesturePhysics.boundedRotation(
            start: c.start, gestureDegrees: c.delta, min: c.min, max: c.max, behavior: c.behavior)
        let want = try XCTUnwrap(c.expected[name])
        XCTAssertEqual(got, want.value, accuracy: v.tolerance.transform, "\(c) \(name)")
        let settle = GesturePhysics.transformSettleTarget(got, min: c.min, max: c.max)
        XCTAssertEqual(settle, want.settle, "\(c) \(name)")
      }
    }
  }

  /// §31.3: the Apple projection's constant is UIScrollView's own normal deceleration rate, and
  /// the closed form the clients use matches stepping that deceleration once per millisecond (the
  /// semantics of `DragGesture.Value.predictedEndTranslation`, which tests cannot construct).
  func testAppleProjectionMatchesUIScrollViewDeceleration() {
    #if canImport(UIKit)
      XCTAssertEqual(
        Double(UIScrollView.DecelerationRate.normal.rawValue),
        GesturePhysics.appleDecelerationRate, accuracy: 1e-6)
    #endif
    for v0 in [300.0, 1000.0, 3000.0, 8000.0] {
      var pos = 0.0
      var vel = v0 / 1000
      while abs(vel) > 1e-9 {
        vel *= GesturePhysics.appleDecelerationRate
        pos += vel
      }
      XCTAssertEqual(GesturePhysics.flingDistance(v0), pos, accuracy: abs(pos) * 1e-3, "\(v0)")
    }
  }

  func testReleaseSpringDefaultsToThePlatformSpring() {
    let spec = GesturePhysicsSpec(snapX: [0, -300])
    let p = spec.releaseParams()
    let (z, k) = SpringMath.presetValues(SpringMath.platformDefault)
    XCTAssertEqual(p.dampingRatio, z)
    XCTAssertEqual(p.stiffness, k)
    XCTAssertTrue(spec.settlesOnRelease)
    XCTAssertFalse(spec.hasPinchOrRotation)
  }

  /// Horizontal-only drag/swipe coexistence inside vertical `ScrollView`s: orthogonal vertical
  /// pans fail `DragAxisGate.shouldBegin` immediately (yielding to `UIScrollView`), while
  /// horizontal swipes pass the gate and preserve `drag_axis` on `UpbNode`.
  @MainActor
  func testDragAxisGateYieldsOrthogonalScrollAndAcceptsAlignedSwipes() {
    // Horizontal axis: vertical scroll yields; horizontal left/right swipes begin.
    XCTAssertFalse(
      DragAxisGate.shouldBegin(velocityX: 12, velocityY: -260, axis: DragAxisGate.horizontal))
    XCTAssertFalse(
      DragAxisGate.shouldBegin(velocityX: 0, velocityY: 180, axis: DragAxisGate.horizontal))
    XCTAssertFalse(
      DragAxisGate.shouldBegin(velocityX: 50, velocityY: 50, axis: DragAxisGate.horizontal))
    XCTAssertTrue(
      DragAxisGate.shouldBegin(velocityX: -320, velocityY: 25, axis: DragAxisGate.horizontal))
    XCTAssertTrue(
      DragAxisGate.shouldBegin(velocityX: 280, velocityY: -18, axis: DragAxisGate.horizontal))

    // Vertical axis: horizontal swipe yields; vertical drag begins.
    XCTAssertFalse(
      DragAxisGate.shouldBegin(velocityX: 240, velocityY: 15, axis: DragAxisGate.vertical))
    XCTAssertTrue(
      DragAxisGate.shouldBegin(velocityX: 10, velocityY: -240, axis: DragAxisGate.vertical))

    // Unspecified axis preserves full 2D drag recognition.
    XCTAssertTrue(
      DragAxisGate.shouldBegin(velocityX: 0, velocityY: 200, axis: DragAxisGate.unspecified))
    XCTAssertTrue(
      DragAxisGate.shouldBegin(velocityX: 200, velocityY: 0, axis: DragAxisGate.unspecified))

    #if os(iOS)
      // Verify the UIKit recognizer gate blocks simultaneous scroll interference once begun
      // and rejects zero-velocity touches before movement starts.
      let gate = AxisPanRecognizerGate(axis: DragAxisGate.horizontal)
      let pan = UIPanGestureRecognizer()
      let other = UIPanGestureRecognizer()
      XCTAssertFalse(gate.gestureRecognizer(pan, shouldRecognizeSimultaneouslyWith: other))
      XCTAssertFalse(gate.gestureRecognizerShouldBegin(pan))
    #endif
  }
}
