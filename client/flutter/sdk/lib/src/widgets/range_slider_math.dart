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

import 'package:flutter/widgets.dart';

/// Dual-thumb range slider math (STATE_SEMANTICS.md §33), mirroring
/// `common/src/range_slider.rs` and pinned by
/// `conformance/testdata/range_slider_vectors.json`.
abstract final class RangeSliderMath {
  static double _quantize(double v, double min, double max, double step) {
    final clamped = v.isFinite ? v.clamp(min, max).toDouble() : min;
    if (step.isFinite && step > 0) {
      final snapped = min + ((clamped - min) / step).roundToDouble() * step;
      return snapped.clamp(min, max).toDouble();
    }
    return clamped;
  }

  static (double, double) clampRange({
    required double start,
    required double end,
    required double min,
    required double max,
    required double step,
    required double minDistance,
    required bool movedStart,
  }) {
    if (!min.isFinite || !max.isFinite || max <= min) {
      return (min, min);
    }
    final span = max - min;
    final dist = (minDistance.isFinite && minDistance > 0)
        ? math.min(minDistance, span)
        : 0.0;
    var s = _quantize(start, min, max, step);
    var e = _quantize(end, min, max, step);
    if (e - s < dist) {
      if (movedStart) {
        s = _quantize(e - dist, min, max, step);
        if (e - s < dist) {
          s = math.max(e - dist, min);
        }
      } else {
        e = _quantize(s + dist, min, max, step);
        if (e - s < dist) {
          e = math.min(s + dist, max);
        }
      }
    }
    if (e < s) {
      if (movedStart) {
        s = e;
      } else {
        e = s;
      }
    }
    return (s, e);
  }

  static (double, double) stepRange({
    required double start,
    required double end,
    required double min,
    required double max,
    required double step,
    required double minDistance,
    required bool thumbStart,
    required int deltaSteps,
  }) {
    if (!min.isFinite || !max.isFinite || max <= min) {
      return (min, min);
    }
    final inc = (step.isFinite && step > 0) ? step : (max - min) / 10.0;
    final delta = inc * deltaSteps;
    if (thumbStart) {
      return clampRange(
        start: start + delta,
        end: end,
        min: min,
        max: max,
        step: step,
        minDistance: minDistance,
        movedStart: true,
      );
    }
    return clampRange(
      start: start,
      end: end + delta,
      min: min,
      max: max,
      step: step,
      minDistance: minDistance,
      movedStart: false,
    );
  }
}

/// Dual-thumb range slider built on pure `widgets.dart` so it works inside
/// Material and Cupertino hosts without requiring a `Material` ancestor.
final class NodeRangeSlider extends StatelessWidget {
  const NodeRangeSlider({
    required this.start,
    required this.end,
    required this.min,
    required this.max,
    required this.step,
    required this.minDistance,
    required this.onChanged,
    this.activeColor,
    this.inactiveColor,
    super.key,
  });

  final double start;
  final double end;
  final double min;
  final double max;
  final double step;
  final double minDistance;
  final Color? activeColor;
  final Color? inactiveColor;
  final void Function(double start, double end)? onChanged;

  @override
  Widget build(BuildContext context) {
    final active = activeColor ?? const Color(0xFF6750A4);
    final inactive = inactiveColor ?? const Color(0xFFE6E0E9);
    const thumbSize = 24.0;
    final span = math.max(max - min, 1e-6);
    final startFrac = ((start - min) / span).clamp(0.0, 1.0);
    final endFrac = ((end - min) / span).clamp(0.0, 1.0);

    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.hasBoundedWidth
            ? constraints.maxWidth
            : 200.0;
        final trackWidth = math.max(width - thumbSize, 1.0);
        final startX = thumbSize / 2 + startFrac * trackWidth;
        final endX = thumbSize / 2 + endFrac * trackWidth;

        void updateFromDx(double dx, bool isStart) {
          final cb = onChanged;
          if (cb == null) return;
          final frac = ((dx - thumbSize / 2) / trackWidth).clamp(0.0, 1.0);
          final raw = min + frac * (max - min);
          final (ns, ne) = RangeSliderMath.clampRange(
            start: isStart ? raw : start,
            end: isStart ? end : raw,
            min: min,
            max: max,
            step: step,
            minDistance: minDistance,
            movedStart: isStart,
          );
          cb(ns, ne);
        }

        Widget thumb(double cx, bool isStart) {
          return Positioned(
            left: cx - thumbSize / 2,
            top: (40 - thumbSize) / 2,
            child: Semantics(
              label: isStart ? 'minimum' : 'maximum',
              value: (isStart ? start : end).toStringAsFixed(2),
              slider: true,
              onIncrease: onChanged == null
                  ? null
                  : () {
                      final (ns, ne) = RangeSliderMath.stepRange(
                        start: start,
                        end: end,
                        min: min,
                        max: max,
                        step: step,
                        minDistance: minDistance,
                        thumbStart: isStart,
                        deltaSteps: 1,
                      );
                      onChanged!(ns, ne);
                    },
              onDecrease: onChanged == null
                  ? null
                  : () {
                      final (ns, ne) = RangeSliderMath.stepRange(
                        start: start,
                        end: end,
                        min: min,
                        max: max,
                        step: step,
                        minDistance: minDistance,
                        thumbStart: isStart,
                        deltaSteps: -1,
                      );
                      onChanged!(ns, ne);
                    },
              child: GestureDetector(
                onHorizontalDragUpdate: onChanged == null
                    ? null
                    : (d) => updateFromDx(cx + d.delta.dx, isStart),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: active,
                    shape: BoxShape.circle,
                    boxShadow: const <BoxShadow>[
                      BoxShadow(
                        color: Color(0x2E000000),
                        blurRadius: 3,
                        offset: Offset(0, 1),
                      ),
                    ],
                  ),
                  child: const SizedBox(width: thumbSize, height: thumbSize),
                ),
              ),
            ),
          );
        }

        return SizedBox(
          width: width,
          height: 40,
          child: Stack(
            children: <Widget>[
              Positioned(
                left: thumbSize / 2,
                right: thumbSize / 2,
                top: 18,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: inactive,
                    borderRadius: const BorderRadius.all(Radius.circular(2)),
                  ),
                  child: const SizedBox(height: 4),
                ),
              ),
              Positioned(
                left: startX,
                width: math.max(endX - startX, 0),
                top: 18,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: active,
                    borderRadius: const BorderRadius.all(Radius.circular(2)),
                  ),
                  child: const SizedBox(height: 4),
                ),
              ),
              thumb(startX, true),
              thumb(endX, false),
            ],
          ),
        );
      },
    );
  }
}
