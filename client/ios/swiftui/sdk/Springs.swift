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
import SwiftUI

/// A `SpringSpec` as authored (STATE_SEMANTICS.md §30): unset numbers are `nil`.
public struct SpringFields: Equatable, Sendable {
  public var preset: Int32
  public var stiffness: Float?
  public var dampingRatio: Float?
  public var mass: Float?
  public var restThreshold: Float?

  public init(
    preset: Int32 = 0, stiffness: Float? = nil, dampingRatio: Float? = nil, mass: Float? = nil,
    restThreshold: Float? = nil
  ) {
    self.preset = preset
    self.stiffness = stiffness
    self.dampingRatio = dampingRatio
    self.mass = mass
    self.restThreshold = restThreshold
  }
}

/// Physics springs (STATE_SEMANTICS.md §30), mirroring `common/src/spring.rs` and pinned by
/// `conformance/testdata/spring_vectors.json` (`SpringTest`). Positions are normalized: a spring
/// starts at 0 and settles at 1, velocities in travel per second.
public enum SpringMath {
  public static let unspecified: Int32 = 0
  public static let platformDefault: Int32 = 1
  public static let snappy: Int32 = 2
  public static let bouncy: Int32 = 3
  public static let gentle: Int32 = 4
  public static let effects: Int32 = 5
  public static let defaultRestThreshold = 0.001
  public static let maxSettleMs = 10_000

  /// A resolved spring.
  public struct Params: Equatable, Sendable {
    public let stiffness: Double
    public let dampingRatio: Double
    public let mass: Double
    public let restThreshold: Double

    /// Undamped angular frequency ω0 = √(k / m), rad/s.
    public var omega0: Double { (stiffness / mass).squareRoot() }

    /// SwiftUI's `response`: the period of the undamped spring, 2π / ω0.
    public var response: Double { 2 * Double.pi / omega0 }
  }

  /// `(dampingRatio, stiffness)` of a preset (§30.1). iOS resolves with SwiftUI's springs
  /// (`.smooth`, `.snappy`, `.bouncy`, `.smooth(duration: 0.8)`); `material` gives the Material 3
  /// table the other clients use off Apple hosts.
  public static func presetValues(_ preset: Int32, material: Bool = false) -> (Double, Double) {
    if material {
      switch preset {
      case snappy: return (0.9, 1400)
      case bouncy: return (0.6, 800)
      case gentle: return (0.9, 300)
      case effects: return (1.0, 1600)
      default: return (0.9, 700)
      }
    }
    // SwiftUI `Spring(duration:bounce:)`: k = (2π / duration)², ζ = 1 - bounce.
    func swiftUI(_ duration: Double, _ bounce: Double) -> (Double, Double) {
      let w = 2 * Double.pi / duration
      return (1 - bounce, w * w)
    }
    switch preset {
    case snappy: return swiftUI(0.5, 0.15)
    case bouncy: return swiftUI(0.5, 0.3)
    case gentle: return swiftUI(0.8, 0)
    default: return swiftUI(0.5, 0)
    }
  }

  /// Resolves `fields` (§30.1), or `nil` when they name no spring (no preset, stiffness or damping
  /// ratio). `effectsProperty`: opacity and color, whose platform default is the effects spring.
  public static func resolve(
    _ fields: SpringFields?, effectsProperty: Bool, material: Bool = false
  ) -> Params? {
    guard let f = fields,
      f.preset != unspecified || f.stiffness != nil || f.dampingRatio != nil
    else { return nil }
    let base: Int32 =
      (snappy...effects).contains(f.preset)
      ? f.preset : effectsProperty ? effects : platformDefault
    let (z, k) = presetValues(base, material: material)
    func positive(_ v: Float?, _ d: Double) -> Double {
      guard let v = v.map({ Double($0) }), v.isFinite, v > 0 else { return d }
      return v
    }
    return Params(
      stiffness: positive(f.stiffness, k), dampingRatio: positive(f.dampingRatio, z),
      mass: positive(f.mass, 1), restThreshold: positive(f.restThreshold, defaultRestThreshold))
  }

  /// The normalized `(position, velocity)` `t` seconds after starting at 0 with velocity `v0`.
  public static func state(_ p: Params, v0: Double, t: Double) -> (Double, Double) {
    if t <= 0 { return (0, v0) }
    let w0 = p.omega0
    let z = p.dampingRatio
    let y0 = -1.0
    if abs(z - 1) < 1e-6 {
      let e = exp(-w0 * t)
      let b = v0 + w0 * y0
      return (1 + e * (y0 + b * t), e * (b - w0 * (y0 + b * t)))
    }
    if z < 1 {
      let wd = w0 * (1 - z * z).squareRoot()
      let b = (v0 + z * w0 * y0) / wd
      let e = exp(-z * w0 * t)
      let c = cos(wd * t)
      let s = sin(wd * t)
      return (
        1 + e * (y0 * c + b * s),
        e * ((b * wd - z * w0 * y0) * c - (y0 * wd + z * w0 * b) * s)
      )
    }
    let root = (z * z - 1).squareRoot()
    let r1 = -w0 * (z - root)
    let r2 = -w0 * (z + root)
    let c2 = (v0 - r1 * y0) / (r2 - r1)
    let c1 = y0 - c2
    let e1 = exp(r1 * t)
    let e2 = exp(r2 * t)
    return (1 + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
  }

  /// The first whole millisecond at which the spring is within `restThreshold` of its target and
  /// slower than `restThreshold · ω0` (§30.2): when a spring track's batch ends.
  public static func settleMs(_ p: Params, v0: Double = 0) -> Int {
    let r = p.restThreshold
    let vmax = r * p.omega0
    for ms in 0...maxSettleMs {
      let (x, v) = state(p, v0: v0, t: Double(ms) / 1000)
      if abs(x - 1) < r && abs(v) < vmax { return ms }
    }
    return maxSettleMs
  }

  /// The SwiftUI animation of a spring (§30.3). `.spring(response:dampingFraction:)` is the
  /// spring `.smooth`, `.snappy` and `.bouncy` are built from, available back to the iOS 16
  /// floor, and like them it carries the in-flight velocity into a re-targeted animation.
  static func animation(_ p: Params) -> Animation {
    .spring(response: p.response, dampingFraction: p.dampingRatio, blendDuration: 0)
  }
}

extension UpbNode {
  /// The `AnimationConfig.spring` of this node (§30): the spring its tracks fall back to.
  public func animationSpringFields(vp: Int64) -> SpringFields? {
    guard isValid else { return nil }
    return SpringFields(
      preset: animationSpringPreset(vp: vp),
      stiffness: hasAnimationSpringStiffness(vp: vp) ? animationSpringStiffness(vp: vp) : nil,
      dampingRatio: hasAnimationSpringDampingRatio(vp: vp)
        ? animationSpringDampingRatio(vp: vp) : nil,
      mass: hasAnimationSpringMass(vp: vp) ? animationSpringMass(vp: vp) : nil,
      restThreshold: hasAnimationSpringRestThreshold(vp: vp)
        ? animationSpringRestThreshold(vp: vp) : nil)
  }
}
