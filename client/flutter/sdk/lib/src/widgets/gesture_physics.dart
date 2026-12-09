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

import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import '../ffi/upb_node.g.dart';
import 'transitions.dart';

/// A node's `GestureConfig` physics (STATE_SEMANTICS.md §31): unset values
/// are `null`.
@immutable
final class GesturePhysicsSpec {
  const GesturePhysicsSpec({
    this.minX,
    this.maxX,
    this.minY,
    this.maxY,
    this.behavior = 0,
    this.coefficient,
    this.snapX = const <double>[],
    this.snapY = const <double>[],
    this.springPreset = 0,
    this.springStiffness,
    this.springDampingRatio,
    this.springMass,
    this.springRestThreshold,
    this.snapIndexKey = '',
    this.scaleKey = '',
    this.rotationKey = '',
    this.minScale,
    this.maxScale,
  });

  final double? minX;
  final double? maxX;
  final double? minY;
  final double? maxY;
  final int behavior;
  final double? coefficient;
  final List<double> snapX;
  final List<double> snapY;
  final int springPreset;
  final double? springStiffness;
  final double? springDampingRatio;
  final double? springMass;
  final double? springRestThreshold;
  final String snapIndexKey;
  final String scaleKey;
  final String rotationKey;
  final double? minScale;
  final double? maxScale;

  /// Whether any drag limit is set.
  bool get hasBounds =>
      minX != null || maxX != null || minY != null || maxY != null;

  /// Whether a release can move the drag keys (bounds or snap points).
  bool get settlesOnRelease =>
      hasBounds || snapX.isNotEmpty || snapY.isNotEmpty;

  /// Whether the node pinches or rotates.
  bool get hasPinchOrRotation => scaleKey.isNotEmpty || rotationKey.isNotEmpty;

  /// The release spring (§31.3): the authored one, else the platform default.
  SpringParams releaseParams({required bool apple}) {
    final active =
        springPreset != SpringMath.unspecified ||
        springStiffness != null ||
        springDampingRatio != null;
    return SpringMath.resolve(
      preset: active ? springPreset : SpringMath.platformDefault,
      stiffness: springStiffness,
      dampingRatio: springDampingRatio,
      mass: springMass,
      restThreshold: springRestThreshold,
      effectsProperty: false,
      apple: apple,
    )!;
  }

  /// The physics of [node], `null` when it sets none.
  static GesturePhysicsSpec? of(UpbNode node, int vp) {
    double? opt(bool has, double v) => has ? v : null;
    final spec = GesturePhysicsSpec(
      minX: opt(node.hasGestureBoundsMinX(vp), node.gestureBoundsMinX(vp)),
      maxX: opt(node.hasGestureBoundsMaxX(vp), node.gestureBoundsMaxX(vp)),
      minY: opt(node.hasGestureBoundsMinY(vp), node.gestureBoundsMinY(vp)),
      maxY: opt(node.hasGestureBoundsMaxY(vp), node.gestureBoundsMaxY(vp)),
      behavior: node.gestureBoundsBehavior(vp),
      coefficient: opt(
        node.hasGestureBoundsRubberBandCoefficient(vp),
        node.gestureBoundsRubberBandCoefficient(vp),
      ),
      snapX: List<double>.generate(
        node.gestureSnapPointsXCount(vp),
        (i) => node.gestureSnapPointsX(vp, i),
      ),
      snapY: List<double>.generate(
        node.gestureSnapPointsYCount(vp),
        (i) => node.gestureSnapPointsY(vp, i),
      ),
      springPreset: node.gestureReleaseSpringPreset(vp),
      springStiffness: opt(
        node.hasGestureReleaseSpringStiffness(vp),
        node.gestureReleaseSpringStiffness(vp),
      ),
      springDampingRatio: opt(
        node.hasGestureReleaseSpringDampingRatio(vp),
        node.gestureReleaseSpringDampingRatio(vp),
      ),
      springMass: opt(
        node.hasGestureReleaseSpringMass(vp),
        node.gestureReleaseSpringMass(vp),
      ),
      springRestThreshold: opt(
        node.hasGestureReleaseSpringRestThreshold(vp),
        node.gestureReleaseSpringRestThreshold(vp),
      ),
      snapIndexKey: node.gestureSnapIndexKey(vp),
      scaleKey: node.gestureScaleKey(vp),
      rotationKey: node.gestureRotationKey(vp),
      minScale: opt(node.hasGestureMinScale(vp), node.gestureMinScale(vp)),
      maxScale: opt(node.hasGestureMaxScale(vp), node.gestureMaxScale(vp)),
    );
    if (!spec.settlesOnRelease &&
        !spec.hasPinchOrRotation &&
        spec.snapIndexKey.isEmpty) {
      return null;
    }
    return spec;
  }
}

/// Gesture physics (STATE_SEMANTICS.md §31), mirroring
/// `common/src/gestures.rs` and pinned by
/// `conformance/testdata/gesture_vectors.json`. Lengths are logical pixels
/// (dp) and velocities dp/s. Flutter follows its target platform
/// (`SpringMath.isApple`): Apple hosts rubber-band past bounds and project a
/// release with `BouncingScrollSimulation`'s UIScrollView deceleration, others
/// clamp and project with the Android spline decay `ClampingScrollSimulation`
/// models.
abstract final class GesturePhysics {
  static const int clamp = 2;
  static const int rubberBand = 3;
  static const double defaultRubberBandCoefficient = 0.55;
  static const double defaultRubberBandDimension = 400;
  static const double appleDecelerationRate = 0.998;
  static const double materialScrollFriction = 0.015;
  static const double _materialInflexion = 0.35;
  static const double _materialPhysicalCoeff = 9.80665 * 39.37 * 160.0 * 0.84;

  static bool isRubberBand(int behavior, {required bool apple}) =>
      switch (behavior) {
        clamp => false,
        rubberBand => true,
        _ => apple,
      };

  /// The presented value of a drag whose unbounded value is [raw] (§31.2).
  static double applyBounds(
    double raw, {
    double? min,
    double? max,
    required int behavior,
    double? coefficient,
    required bool apple,
  }) {
    final rubber = isRubberBand(behavior, apple: apple);
    final c = coefficient != null && coefficient.isFinite && coefficient > 0
        ? coefficient
        : defaultRubberBandCoefficient;
    final d = min != null && max != null && max - min >= 1
        ? max - min
        : defaultRubberBandDimension;
    double band(double x) => (1 - 1 / (x * c / d + 1)) * d;
    if (min != null && raw < min) {
      return rubber ? min - band(min - raw) : min;
    }
    if (max != null && raw > max) {
      return rubber ? max + band(raw - max) : max;
    }
    return raw;
  }

  /// How far a fling at [velocity] carries (§31.3).
  static double flingDistance(double velocity, {required bool apple}) {
    if (!velocity.isFinite || velocity == 0) {
      return 0;
    }
    if (apple) {
      const r = appleDecelerationRate;
      return velocity / 1000 * r / (1 - r);
    }
    final decel = math.log(0.78) / math.log(0.9);
    const fc = materialScrollFriction * _materialPhysicalCoeff;
    final l = math.log(_materialInflexion * velocity.abs() / fc);
    return velocity.sign * fc * math.exp(decel / (decel - 1) * l);
  }

  /// The index of the snap point nearest [value] (ties: lower index), or -1.
  static int nearestSnap(double value, List<double> points) {
    var best = -1;
    var bestD = double.infinity;
    for (var i = 0; i < points.length; i++) {
      final d = (points[i] - value).abs();
      if (d < bestD) {
        best = i;
        bestD = d;
      }
    }
    return best;
  }

  /// Where a release comes to rest (§31.3): `(target, snapIndex)` (index -1
  /// without snap points), or `null` when the value stays where it was
  /// released.
  static (double, int)? releaseTarget(
    double position,
    double velocity,
    List<double> points, {
    double? min,
    double? max,
    required bool apple,
  }) {
    if (points.isNotEmpty) {
      var p = position + flingDistance(velocity, apple: apple);
      if (min != null) {
        p = math.max(p, min);
      }
      if (max != null) {
        p = math.min(p, max);
      }
      final i = nearestSnap(p, points);
      return (points[i], i);
    }
    if (min != null && position < min) {
      return (min, -1);
    }
    if (max != null && position > max) {
      return (max, -1);
    }
    return null;
  }

  /// A pinch's scale (§31.4): start × gesture scale, within the limits.
  static double pinchScale(
    double start,
    double gestureScale, {
    double? min,
    double? max,
  }) {
    var s = start * gestureScale;
    if (max != null) {
      s = math.min(s, max);
    }
    if (min != null) {
      s = math.max(s, min);
    }
    return s;
  }
}
