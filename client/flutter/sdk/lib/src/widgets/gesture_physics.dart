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
    this.snapFractionsX = const <double>[],
    this.snapFractionsY = const <double>[],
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
    this.minRotation,
    this.maxRotation,
    this.transformBehavior = 0,
  });

  final double? minX;
  final double? maxX;
  final double? minY;
  final double? maxY;
  final int behavior;
  final double? coefficient;
  final List<double> snapX;
  final List<double> snapY;

  /// Snap points as fractions of the node's width / height (§31.3).
  final List<double> snapFractionsX;
  final List<double> snapFractionsY;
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
  final double? minRotation;
  final double? maxRotation;
  final int transformBehavior;

  /// Whether any drag limit is set.
  bool get hasBounds =>
      minX != null || maxX != null || minY != null || maxY != null;

  /// Whether a release can move the drag keys (bounds or snap points).
  bool get settlesOnRelease =>
      hasBounds ||
      snapX.isNotEmpty ||
      snapY.isNotEmpty ||
      snapFractionsX.isNotEmpty ||
      snapFractionsY.isNotEmpty;

  /// The x snap points for a node [width] wide (§31.3): dp points, then
  /// fractions × width.
  List<double> resolvedSnapX(double width) =>
      GesturePhysics.resolveSnapPoints(snapX, snapFractionsX, width);

  /// The y snap points for a node [height] tall.
  List<double> resolvedSnapY(double height) =>
      GesturePhysics.resolveSnapPoints(snapY, snapFractionsY, height);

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
      snapFractionsX: List<double>.generate(
        node.gestureSnapFractionsXCount(vp),
        (i) => node.gestureSnapFractionsX(vp, i),
      ),
      snapFractionsY: List<double>.generate(
        node.gestureSnapFractionsYCount(vp),
        (i) => node.gestureSnapFractionsY(vp, i),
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
      minRotation: opt(
        node.hasGestureMinRotation(vp),
        node.gestureMinRotation(vp),
      ),
      maxRotation: opt(
        node.hasGestureMaxRotation(vp),
        node.gestureMaxRotation(vp),
      ),
      transformBehavior: node.gestureTransformBehavior(vp),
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
  /// The snap points of one axis (§31.3): [points] (dp), then each of
  /// [fractions] times [size], the node's size along the axis measured at drag
  /// start (0 when not finite and positive).
  static List<double> resolveSnapPoints(
    List<double> points,
    List<double> fractions,
    double size,
  ) {
    if (fractions.isEmpty) {
      return points;
    }
    final dim = size.isFinite && size > 0 ? size : 0.0;
    return [...points, for (final f in fractions) f * dim + 0.0];
  }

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

  /// The rubber band's dimension (§31.2): the node's size along the axis
  /// measured at drag start, else the bounds' span, else the default.
  static double rubberBandDimension(
    double? measured, {
    double? min,
    double? max,
  }) {
    if (measured != null && measured.isFinite && measured >= 1) {
      return measured;
    }
    return min != null && max != null && max - min >= 1
        ? max - min
        : defaultRubberBandDimension;
  }

  /// The presented value of a drag whose unbounded value is [raw] (§31.2).
  static double applyBounds(
    double raw, {
    double? min,
    double? max,
    required int behavior,
    double? coefficient,
    required bool apple,
    double? dimension,
  }) => _bounded(
    raw,
    min: min,
    max: max,
    rubber: isRubberBand(behavior, apple: apple),
    coefficient: coefficient,
    d: rubberBandDimension(dimension, min: min, max: max),
  );

  static double _bounded(
    double raw, {
    double? min,
    double? max,
    required bool rubber,
    double? coefficient,
    required double d,
  }) {
    final c = coefficient != null && coefficient.isFinite && coefficient > 0
        ? coefficient
        : defaultRubberBandCoefficient;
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

  static final double scaleRubberBandDimension = math.log(2);
  static const double rotationRubberBandDimension = 90;

  /// Whether `transform_behavior` rubber-bands pinch and rotation (§31.4):
  /// only an explicit clamp clamps, in either family, as both platforms'
  /// photo viewers over-scale and spring back.
  static bool isTransformRubberBand(int behavior) => behavior != clamp;

  /// A pinch's presented scale (§31.4), rubber-banded in log space.
  static double boundedScale(
    double start,
    double gestureScale, {
    double? min,
    double? max,
    required int behavior,
  }) {
    final s = start * gestureScale;
    if (!isTransformRubberBand(behavior)) {
      return pinchScale(start, gestureScale, min: min, max: max);
    }
    if (s.isNaN || s <= 0) {
      return min ?? s;
    }
    final lo = min != null && min > 0 ? math.log(min) : null;
    final hi = max != null && max > 0 ? math.log(max) : null;
    final d = lo != null && hi != null && hi - lo > 1e-6
        ? hi - lo
        : scaleRubberBandDimension;
    return math.exp(
      _bounded(math.log(s), min: lo, max: hi, rubber: true, d: d),
    );
  }

  /// A rotation's presented angle in degrees (§31.4).
  static double boundedRotation(
    double start,
    double gestureDegrees, {
    double? min,
    double? max,
    required int behavior,
  }) => _bounded(
    start + gestureDegrees,
    min: min,
    max: max,
    rubber: isTransformRubberBand(behavior),
    d: min != null && max != null && max - min >= 1
        ? max - min
        : rotationRubberBandDimension,
  );

  /// The limit a pinch or rotation springs back to, or `null` (§31.4).
  static double? transformSettleTarget(
    double value, {
    double? min,
    double? max,
  }) {
    if (min != null && value < min) {
      return min;
    }
    if (max != null && value > max) {
      return max;
    }
    return null;
  }
}
