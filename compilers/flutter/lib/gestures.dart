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

/// Aether gesture physics (`package:aether_flutter/gestures.dart`, STATE_SEMANTICS.md §31):
/// limits and snap points for the drag state the wrapped `GestureDetector` writes.
library aether_gestures;

import 'widgets.dart';

/// What a bounded drag does past its limits.
enum BoundsBehavior {
  /// Rubber band on Apple platforms, clamp elsewhere.
  platform,

  /// The value stops at the limit.
  clamp,

  /// The value moves past the limit with increasing resistance and springs back on release.
  rubberBand,
}

/// Wraps a `GestureDetector` whose `onPanUpdate` / `onHorizontalDragUpdate` writes drag state:
/// the value stays within `[minX, maxX]` / `[minY, maxY]` (dp), and on release springs to the snap
/// point nearest where the fling would carry it. The state named `snapIndexKey` gets its index.
class DragPhysics extends Widget {
  final double? minX;
  final double? maxX;
  final double? minY;
  final double? maxY;
  final BoundsBehavior behavior;
  final double? rubberBandCoefficient;
  final List<double> snapPointsX;
  final List<double> snapPointsY;
  final String? snapIndexKey;

  /// What a pinch past its scale limits, or a rotation past [minRotation] /
  /// [maxRotation] (degrees), does: rubber band (the platform default) and
  /// spring back when the fingers lift, or clamp (STATE_SEMANTICS.md §31.4).
  final BoundsBehavior transformBehavior;
  final double? minRotation;
  final double? maxRotation;
  final Widget child;

  const DragPhysics({
    super.key,
    this.minX,
    this.maxX,
    this.minY,
    this.maxY,
    this.behavior = BoundsBehavior.platform,
    this.rubberBandCoefficient,
    this.snapPointsX = const [],
    this.snapPointsY = const [],
    this.snapIndexKey,
    this.transformBehavior = BoundsBehavior.platform,
    this.minRotation,
    this.maxRotation,
    required this.child,
  });
}
