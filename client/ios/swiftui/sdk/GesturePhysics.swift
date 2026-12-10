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

/// A node's `GestureConfig` physics (STATE_SEMANTICS.md §31): unset values are `nil`.
public struct GesturePhysicsSpec: Equatable, Sendable {
  public var minX: Double?
  public var maxX: Double?
  public var minY: Double?
  public var maxY: Double?
  public var behavior: Int32
  public var coefficient: Double?
  public var snapX: [Double]
  public var snapY: [Double]
  public var releaseSpring: SpringFields?
  public var snapIndexKey: String?
  public var scaleKey: String?
  public var rotationKey: String?
  public var minScale: Double?
  public var maxScale: Double?

  public init(
    minX: Double? = nil, maxX: Double? = nil, minY: Double? = nil, maxY: Double? = nil,
    behavior: Int32 = 0, coefficient: Double? = nil, snapX: [Double] = [], snapY: [Double] = [],
    releaseSpring: SpringFields? = nil, snapIndexKey: String? = nil, scaleKey: String? = nil,
    rotationKey: String? = nil, minScale: Double? = nil, maxScale: Double? = nil
  ) {
    self.minX = minX
    self.maxX = maxX
    self.minY = minY
    self.maxY = maxY
    self.behavior = behavior
    self.coefficient = coefficient
    self.snapX = snapX
    self.snapY = snapY
    self.releaseSpring = releaseSpring
    self.snapIndexKey = snapIndexKey
    self.scaleKey = scaleKey
    self.rotationKey = rotationKey
    self.minScale = minScale
    self.maxScale = maxScale
  }

  /// Whether any drag limit is set.
  public var hasBounds: Bool { minX != nil || maxX != nil || minY != nil || maxY != nil }

  /// Whether a release can move the drag keys (bounds or snap points).
  public var settlesOnRelease: Bool { hasBounds || !snapX.isEmpty || !snapY.isEmpty }

  /// Whether the node pinches or rotates.
  public var hasPinchOrRotation: Bool { scaleKey != nil || rotationKey != nil }

  /// The release spring (§31.3): the authored one, else the platform default.
  public func releaseParams(material: Bool = false) -> SpringMath.Params {
    if let p = SpringMath.resolve(releaseSpring, effectsProperty: false, material: material) {
      return p
    }
    let (z, k) = SpringMath.presetValues(SpringMath.platformDefault, material: material)
    return SpringMath.Params(
      stiffness: k, dampingRatio: z, mass: 1, restThreshold: SpringMath.defaultRestThreshold)
  }
}

extension UpbNode {
  /// The `GestureConfig` physics of this node (§31), `nil` when it sets none.
  public func gesturePhysicsSpec(vp: Int64) -> GesturePhysicsSpec? {
    guard isValid else { return nil }
    func nonEmpty(_ s: String) -> String? { s.isEmpty ? nil : s }
    let spec = GesturePhysicsSpec(
      minX: hasGestureBoundsMinX(vp: vp) ? Double(gestureBoundsMinX(vp: vp)) : nil,
      maxX: hasGestureBoundsMaxX(vp: vp) ? Double(gestureBoundsMaxX(vp: vp)) : nil,
      minY: hasGestureBoundsMinY(vp: vp) ? Double(gestureBoundsMinY(vp: vp)) : nil,
      maxY: hasGestureBoundsMaxY(vp: vp) ? Double(gestureBoundsMaxY(vp: vp)) : nil,
      behavior: gestureBoundsBehavior(vp: vp),
      coefficient: hasGestureBoundsRubberBandCoefficient(vp: vp)
        ? Double(gestureBoundsRubberBandCoefficient(vp: vp)) : nil,
      snapX: (0..<max(0, gestureSnapPointsXCount(vp: vp))).map {
        Double(gestureSnapPointsX(vp: vp, $0))
      },
      snapY: (0..<max(0, gestureSnapPointsYCount(vp: vp))).map {
        Double(gestureSnapPointsY(vp: vp, $0))
      },
      releaseSpring: SpringFields(
        preset: gestureReleaseSpringPreset(vp: vp),
        stiffness: hasGestureReleaseSpringStiffness(vp: vp)
          ? gestureReleaseSpringStiffness(vp: vp) : nil,
        dampingRatio: hasGestureReleaseSpringDampingRatio(vp: vp)
          ? gestureReleaseSpringDampingRatio(vp: vp) : nil,
        mass: hasGestureReleaseSpringMass(vp: vp) ? gestureReleaseSpringMass(vp: vp) : nil,
        restThreshold: hasGestureReleaseSpringRestThreshold(vp: vp)
          ? gestureReleaseSpringRestThreshold(vp: vp) : nil),
      snapIndexKey: nonEmpty(gestureSnapIndexKey(vp: vp)),
      scaleKey: nonEmpty(gestureScaleKey(vp: vp)),
      rotationKey: nonEmpty(gestureRotationKey(vp: vp)),
      minScale: hasGestureMinScale(vp: vp) ? Double(gestureMinScale(vp: vp)) : nil,
      maxScale: hasGestureMaxScale(vp: vp) ? Double(gestureMaxScale(vp: vp)) : nil)
    guard spec.settlesOnRelease || spec.hasPinchOrRotation || spec.snapIndexKey != nil else {
      return nil
    }
    return spec
  }
}

/// Gesture physics (STATE_SEMANTICS.md §31), mirroring `common/src/gestures.rs` and pinned by
/// `conformance/testdata/gesture_vectors.json` (`GesturePhysicsTest`). Lengths are points (dp)
/// and velocities points per second. iOS is the Apple family: drags rubber-band past their bounds
/// by default (UIScrollView's formula) and a release projects with UIScrollView's normal
/// deceleration. `material: true` gives the family the other clients use elsewhere.
public enum GesturePhysics {
  public static let clamp: Int32 = 2
  public static let rubberBand: Int32 = 3
  public static let defaultRubberBandCoefficient = 0.55
  public static let defaultRubberBandDimension = 400.0
  public static let appleDecelerationRate = 0.998
  public static let materialScrollFriction = 0.015
  static let materialInflexion = 0.35
  static let materialPhysicalCoeff = 9.80665 * 39.37 * 160.0 * 0.84

  public static func isRubberBand(_ behavior: Int32, material: Bool = false) -> Bool {
    switch behavior {
    case clamp: return false
    case rubberBand: return true
    default: return !material
    }
  }

  /// The presented value of a drag whose unbounded value is `raw` (§31.2).
  public static func applyBounds(
    _ raw: Double, min lo: Double?, max hi: Double?, behavior: Int32, coefficient: Double?,
    material: Bool = false
  ) -> Double {
    let rubber = isRubberBand(behavior, material: material)
    let c = coefficient.flatMap { $0.isFinite && $0 > 0 ? $0 : nil } ?? defaultRubberBandCoefficient
    var d = defaultRubberBandDimension
    if let lo, let hi, hi - lo >= 1 { d = hi - lo }
    func band(_ x: Double) -> Double { (1 - 1 / (x * c / d + 1)) * d }
    if let lo, raw < lo { return rubber ? lo - band(lo - raw) : lo }
    if let hi, raw > hi { return rubber ? hi + band(raw - hi) : hi }
    return raw
  }

  /// How far a fling at `velocity` carries (§31.3).
  public static func flingDistance(_ velocity: Double, material: Bool = false) -> Double {
    guard velocity.isFinite, velocity != 0 else { return 0 }
    if !material {
      let r = appleDecelerationRate
      return velocity / 1000 * r / (1 - r)
    }
    let decel = log(0.78) / log(0.9)
    let fc = materialScrollFriction * materialPhysicalCoeff
    let l = log(materialInflexion * abs(velocity) / fc)
    let distance = fc * exp(decel / (decel - 1) * l)
    return velocity < 0 ? -distance : distance
  }

  /// The index of the snap point nearest `value` (ties: lower index), or -1.
  public static func nearestSnap(_ value: Double, _ points: [Double]) -> Int {
    var best = -1
    var bestD = Double.greatestFiniteMagnitude
    for (i, p) in points.enumerated() where abs(p - value) < bestD {
      best = i
      bestD = abs(p - value)
    }
    return best
  }

  /// Where a release comes to rest (§31.3): `(target, snapIndex)` (index -1 without snap
  /// points), or `nil` when the value stays where it was released.
  public static func releaseTarget(
    position: Double, velocity: Double, points: [Double], min lo: Double?, max hi: Double?,
    material: Bool = false
  ) -> (Double, Int)? {
    if !points.isEmpty {
      var p = position + flingDistance(velocity, material: material)
      if let lo { p = Swift.max(p, lo) }
      if let hi { p = Swift.min(p, hi) }
      let i = nearestSnap(p, points)
      return (points[i], i)
    }
    if let lo, position < lo { return (lo, -1) }
    if let hi, position > hi { return (hi, -1) }
    return nil
  }

  /// A pinch's scale (§31.4): start × gesture scale, within the limits.
  public static func pinchScale(
    start: Double, gestureScale: Double, min lo: Double?, max hi: Double?
  ) -> Double {
    var s = start * gestureScale
    if let hi { s = Swift.min(s, hi) }
    if let lo { s = Swift.max(s, lo) }
    return s
  }
}
