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

import '../ffi/upb_node.g.dart';
import 'gesture_physics.dart';

/// One authored resting height of a bottom sheet (STATE_SEMANTICS.md §32).
sealed class SheetDetentSpec {
  const SheetDetentSpec();
}

final class SheetDetentFraction extends SheetDetentSpec {
  const SheetDetentFraction(this.value);
  final double value;
}

final class SheetDetentHeightDp extends SheetDetentSpec {
  const SheetDetentHeightDp(this.dp);
  final double dp;
}

final class SheetDetentFitContent extends SheetDetentSpec {
  const SheetDetentFitContent();
}

/// Bottom-sheet detent math (STATE_SEMANTICS.md §32), mirroring
/// `common/src/sheet_detents.rs` and pinned by
/// `conformance/testdata/sheet_detent_vectors.json`.
abstract final class SheetDetentMath {
  static List<double> resolveDetents(
    List<SheetDetentSpec> detents, {
    double? peekFraction,
    required double viewportHeight,
    required double contentHeight,
  }) {
    if (!viewportHeight.isFinite || viewportHeight <= 0) {
      return const <double>[];
    }
    final content = (contentHeight.isFinite && contentHeight > 0)
        ? contentHeight
        : viewportHeight;
    if (detents.isEmpty) {
      if (peekFraction != null &&
          peekFraction.isFinite &&
          peekFraction > 0 &&
          peekFraction < 1) {
        return <double>[peekFraction * viewportHeight, viewportHeight];
      }
      return <double>[viewportHeight];
    }
    final out = <double>[];
    for (final d in detents) {
      final double h;
      switch (d) {
        case SheetDetentFraction(:final value):
          h = (value.isFinite && value > 0)
              ? math.min(value, 1.0) * viewportHeight
              : 0.0;
        case SheetDetentHeightDp(:final dp):
          h = (dp.isFinite && dp > 0) ? math.min(dp, viewportHeight) : 0.0;
        case SheetDetentFitContent():
          h = math.min(content, viewportHeight);
      }
      if (h > 0) {
        out.add(h);
      }
    }
    return out.isEmpty ? <double>[viewportHeight] : out;
  }

  static int clampDetentIndex(int index, int count) {
    if (count <= 0 || index <= 0) {
      return 0;
    }
    return index < count ? index : count - 1;
  }

  static int? nearestDetent({
    required List<double> heights,
    required double currentHeight,
    required double velocityY,
    required bool apple,
    required bool dismissible,
  }) {
    if (heights.isEmpty || !currentHeight.isFinite) {
      return null;
    }
    final projected =
        currentHeight - GesturePhysics.flingDistance(velocityY, apple: apple);
    var minH = double.infinity;
    for (final h in heights) {
      if (h < minH) minH = h;
    }
    if (dismissible && projected < minH * 0.5) {
      return null;
    }
    var bestIdx = 0;
    var bestDist = double.infinity;
    for (var i = 0; i < heights.length; i++) {
      final h = heights[i];
      final dist = (h - projected).abs();
      if (dist < bestDist - 1e-6 ||
          ((dist - bestDist).abs() <= 1e-6 && h > heights[bestIdx])) {
        bestDist = dist;
        bestIdx = i;
      }
    }
    return bestIdx;
  }

  static bool showDragIndicator({
    bool? explicit,
    required int detentCount,
    required bool apple,
  }) {
    if (explicit != null) {
      return explicit;
    }
    return apple ? detentCount >= 2 : true;
  }

  static bool allowsBackgroundInteraction({
    required bool modal,
    required int activeIndex,
    int? upTo,
  }) {
    if (!modal) {
      return true;
    }
    return upTo != null && upTo >= 0 && activeIndex <= upTo;
  }

  static List<SheetDetentSpec> readDetents(UpbNode node, int vp) {
    final count = node.dialogSheetDetentsCount(vp);
    if (count <= 0) {
      return const <SheetDetentSpec>[];
    }
    final out = <SheetDetentSpec>[];
    for (var i = 0; i < count; i++) {
      if (node.hasDialogSheetDetentsFraction(vp, i)) {
        out.add(SheetDetentFraction(node.dialogSheetDetentsFraction(vp, i)));
      } else if (node.hasDialogSheetDetentsHeightDp(vp, i)) {
        out.add(SheetDetentHeightDp(node.dialogSheetDetentsHeightDp(vp, i)));
      } else if (node.hasDialogSheetDetentsFitContent(vp, i) &&
          node.dialogSheetDetentsFitContent(vp, i)) {
        out.add(const SheetDetentFitContent());
      }
    }
    return out;
  }
}
