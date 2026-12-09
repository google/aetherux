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

/// `SpringMath` against `conformance/testdata/spring_vectors.json` (STATE_SEMANTICS.md §30), the
/// vectors the core, the web runtime, Android and Flutter replay too.
final class SpringTest: XCTestCase {

  private struct Preset: Decodable {
    let stiffness: Double
    let damping_ratio: Double
  }

  private struct Spec: Decodable {
    let preset: Int32?
    let stiffness: Float?
    let damping_ratio: Float?
    let mass: Float?
    let rest_threshold: Float?
  }

  private struct Want: Decodable {
    let stiffness: Double
    let damping_ratio: Double
    let mass: Double
    let rest_threshold: Double
  }

  private struct ResolveCase: Decodable {
    let name: String
    let family: String
    let spec: Spec
    let effects_property: Bool
    let want: Want?
  }

  private struct Regime: Decodable {
    let name: String
    let stiffness: Double
    let damping_ratio: Double
    let mass: Double
    let initial_velocity: Double
    let rest_threshold: Double?
    let samples: [[Double]]?
    let settle_ms: Int?

    var params: SpringMath.Params {
      SpringMath.Params(
        stiffness: stiffness, dampingRatio: damping_ratio, mass: mass,
        restThreshold: rest_threshold ?? 0.001)
    }
  }

  private struct Vectors: Decodable {
    let preset_codes: [String: Int32]
    let presets: [String: [String: Preset]]
    let resolve: [ResolveCase]
    let samples: [Regime]
    let settle: [Regime]
  }

  private func loadVectors() throws -> Vectors {
    var data: Data?
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("spring_vectors.json") {
          data = try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
          break
        }
      }
    }
    if data == nil,
      let url = Bundle(for: type(of: self)).url(forResource: "spring_vectors", withExtension: "json")
    {
      data = try Data(contentsOf: url)
    }
    guard let data = data else { throw XCTSkip("spring_vectors.json not present in runfiles") }
    return try JSONDecoder().decode(Vectors.self, from: data)
  }

  func testPresetTables() throws {
    let v = try loadVectors()
    for (family, table) in v.presets {
      for (name, want) in table {
        let code = try XCTUnwrap(v.preset_codes[name])
        let (z, k) = SpringMath.presetValues(code, material: family == "material")
        XCTAssertEqual(k, want.stiffness, accuracy: 1e-3, "\(family) \(name)")
        XCTAssertEqual(z, want.damping_ratio, accuracy: 1e-9, "\(family) \(name)")
      }
    }
  }

  func testResolveVectors() throws {
    let v = try loadVectors()
    for c in v.resolve {
      let fields = SpringFields(
        preset: c.spec.preset ?? 0, stiffness: c.spec.stiffness,
        dampingRatio: c.spec.damping_ratio, mass: c.spec.mass,
        restThreshold: c.spec.rest_threshold)
      let got = SpringMath.resolve(
        fields, effectsProperty: c.effects_property, material: c.family == "material")
      guard let want = c.want else {
        XCTAssertNil(got, c.name)
        continue
      }
      let p = try XCTUnwrap(got, c.name)
      XCTAssertEqual(p.stiffness, want.stiffness, accuracy: 1e-3, c.name)
      XCTAssertEqual(p.dampingRatio, want.damping_ratio, accuracy: 1e-6, c.name)
      XCTAssertEqual(p.mass, want.mass, accuracy: 1e-6, c.name)
      XCTAssertEqual(p.restThreshold, want.rest_threshold, accuracy: 1e-6, c.name)
    }
  }

  func testSampleVectors() throws {
    let v = try loadVectors()
    for c in v.samples {
      for s in c.samples ?? [] {
        let (x, vel) = SpringMath.state(c.params, v0: c.initial_velocity, t: s[0] / 1000)
        XCTAssertEqual(x, s[1], accuracy: 1e-4, "\(c.name) x at \(s[0])")
        XCTAssertEqual(vel, s[2], accuracy: 1e-3, "\(c.name) v at \(s[0])")
      }
    }
  }

  func testSettleVectors() throws {
    let v = try loadVectors()
    for c in v.settle {
      let got = SpringMath.settleMs(c.params, v0: c.initial_velocity)
      XCTAssertLessThanOrEqual(abs(got - (c.settle_ms ?? -10)), 1, c.name)
    }
  }

  func testSpringTrackTiming() {
    let track = TypedAnimationTrack(
      propertyCode: 3, propertyName: "", stops: [], delayMs: 40, transitionOnChange: true,
      spring: SpringFields(preset: 1))
    let t = TransitionMath.resolveTrackTiming(
      track, animationSpring: nil, animationDurationMs: 0, animationDelayMs: 0,
      animationCurve: "", transitionDurationMs: 0)
    let spring = SpringMath.resolve(SpringFields(preset: 1), effectsProperty: false)
    XCTAssertEqual(t.spring, spring)
    // iOS's platform default is SwiftUI's `.smooth`: response 0.5 s, no bounce.
    XCTAssertEqual(spring?.response ?? 0, 0.5, accuracy: 1e-9)
    XCTAssertEqual(spring?.dampingRatio ?? 0, 1, accuracy: 1e-9)
    XCTAssertEqual(t.durationMs, SpringMath.settleMs(spring!))
    XCTAssertEqual(t.delayMs, 40)

    // The AnimationConfig's spring applies only to tracks without their own duration or curve.
    let plain = TypedAnimationTrack(
      propertyCode: 3, propertyName: "", stops: [], transitionOnChange: true)
    let inherited = TransitionMath.resolveTrackTiming(
      plain, animationSpring: SpringFields(preset: 3), animationDurationMs: 0,
      animationDelayMs: 0, animationCurve: "", transitionDurationMs: 0)
    XCTAssertEqual(inherited.spring?.dampingRatio ?? 0, 0.7, accuracy: 1e-9)
    let ownCurve = TypedAnimationTrack(
      propertyCode: 3, propertyName: "", stops: [], curve: "linear", transitionOnChange: true)
    XCTAssertNil(
      TransitionMath.resolveTrackTiming(
        ownCurve, animationSpring: SpringFields(preset: 3), animationDurationMs: 0,
        animationDelayMs: 0, animationCurve: "", transitionDurationMs: 0
      ).spring)
  }
}
