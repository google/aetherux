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

/// Signature-accurate API subset of `package:syncfusion_flutter_gauges`
/// (`SfLinearGauge`). Only the declarations ship here, no Syncfusion code.
/// `dartc` lowers a linear gauge whose ranges partition its scale into a
/// threshold `<meter>`: the range boundaries are `low` / `high` and the
/// green range is the `optimum` zone.
library syncfusion_flutter_gauges;

import 'painting.dart';
import 'widgets.dart';

enum LinearGaugeOrientation { horizontal, vertical }

enum LinearElementPosition { inside, outside, cross }

enum LinearEdgeStyle { bothFlat, bothCurve, startCurve, endCurve }

class LinearGaugeRange {
  const LinearGaugeRange({
    double startValue = 0,
    double endValue = 100,
    double startWidth = 5,
    double endWidth = 5,
    Color? color,
    LinearElementPosition position = LinearElementPosition.outside,
    Widget? child,
  });
}

class LinearBarPointer {
  const LinearBarPointer({
    required double value,
    double thickness = 5,
    Color? color,
    LinearEdgeStyle edgeStyle = LinearEdgeStyle.bothFlat,
    LinearElementPosition position = LinearElementPosition.cross,
    bool enableAnimation = true,
    int animationDuration = 1000,
    Widget? child,
  });
}

class LinearShapePointer {
  const LinearShapePointer({
    required double value,
    double width = 16,
    double height = 16,
    Color? color,
    LinearElementPosition position = LinearElementPosition.outside,
    bool enableAnimation = true,
  });
}

class LinearAxisTrackStyle {
  const LinearAxisTrackStyle({
    double thickness = 5,
    Color? color,
    LinearEdgeStyle edgeStyle = LinearEdgeStyle.bothFlat,
  });
}

class SfLinearGauge extends Widget {
  const SfLinearGauge({
    super.key,
    double minimum = 0,
    double maximum = 100,
    double interval = 0,
    LinearGaugeOrientation orientation = LinearGaugeOrientation.horizontal,
    bool isAxisInversed = false,
    bool isMirrored = false,
    bool showLabels = true,
    bool showTicks = true,
    bool showAxisTrack = true,
    LinearAxisTrackStyle axisTrackStyle = const LinearAxisTrackStyle(),
    List<LinearGaugeRange>? ranges,
    List<LinearBarPointer>? barPointers,
    List<LinearShapePointer>? markerPointers,
    bool animateAxis = false,
    bool animateRange = false,
    int animationDuration = 1000,
  });
}
