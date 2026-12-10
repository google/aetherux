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

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';

/// Pure scroll geometry, alignment, active-item, and auto-advance primitives
/// matching `core/src/scroll_primitives.rs` (`STATE_SEMANTICS.md` §13).
final class ScrollPrimitives {
  ScrollPrimitives._();

  /// `ScrollAlign` enum numbers from `protocol/layout.proto`.
  static const int alignNearest = 0;
  static const int alignStart = 1;
  static const int alignCenter = 2;
  static const int alignEnd = 3;

  /// Resolves `ScrollNodeParams.align` (`"start"`, `"center"`, `"end"`,
  /// `"nearest"`), falling back to [snapMode]'s alignment or [alignStart]
  /// (`resolve_align` in `core/src/scroll_primitives.rs`).
  static int resolveAlign(String align, ScrollSnapMode snapMode) {
    switch (align.trim().toLowerCase()) {
      case 'start':
        return alignStart;
      case 'center':
        return alignCenter;
      case 'end':
        return alignEnd;
      case 'nearest':
        return alignNearest;
      default:
        return switch (snapMode) {
          ScrollSnapMode.center => alignCenter,
          ScrollSnapMode.end => alignEnd,
          _ => alignStart,
        };
    }
  }

  /// Clamps an index scroll target to `[0, count - 1]`, or returns `null` when
  /// [count] `<= 0` (`clamp_index` in `core/src/scroll_primitives.rs`).
  static int? clampIndex(int index, int count) {
    if (count <= 0) {
      return null;
    }
    return index.clamp(0, count - 1);
  }

  /// Computes the signed scroll delta in dp required to align an item occupying
  /// `[itemStart, itemStart + itemSize]` within `[0, viewportSize]`
  /// (where `itemStart` is relative to the visible viewport origin).
  static double alignDelta({
    required double itemStart,
    required double itemSize,
    required double viewportSize,
    required int align,
  }) {
    switch (align) {
      case alignStart:
        return itemStart;
      case alignCenter:
        return itemStart + (itemSize - viewportSize) * 0.5;
      case alignEnd:
        return itemStart + itemSize - viewportSize;
      case alignNearest:
      default:
        final itemEnd = itemStart + itemSize;
        if (itemStart >= 0.0 && itemEnd <= viewportSize) {
          return 0.0;
        }
        if (itemStart < 0.0 || itemSize > viewportSize) {
          return itemStart;
        }
        return itemEnd - viewportSize;
    }
  }

  /// Computes the clamped target scroll offset in `[0, maxScrollExtent]` to
  /// align an item at scroll-content coordinate `[contentItemOffset, +itemSize]`.
  static double alignOffset({
    required double currentScrollOffset,
    required double maxScrollExtent,
    required double viewportSize,
    required double contentItemOffset,
    required double itemSize,
    required int align,
  }) {
    final relStart = contentItemOffset - currentScrollOffset;
    final delta = alignDelta(
      itemStart: relStart,
      itemSize: itemSize,
      viewportSize: viewportSize,
      align: align,
    );
    final raw = currentScrollOffset + delta;
    return raw.clamp(0.0, math.max(0.0, maxScrollExtent));
  }

  /// Reference content-space `align_offset` matching
  /// `core/src/scroll_primitives.rs::align_offset` (`ALIGN_VECTORS`).
  static double alignOffsetInContent({
    required double itemStart,
    required double itemEnd,
    required double offset,
    required double viewportLen,
    required double contentLen,
    required int align,
  }) => alignOffset(
    currentScrollOffset: offset,
    maxScrollExtent: math.max(0.0, contentLen - viewportLen),
    viewportSize: viewportLen,
    contentItemOffset: itemStart,
    itemSize: itemEnd - itemStart,
    align: align,
  );

  /// Reference content-space `active_item` matching
  /// `core/src/scroll_primitives.rs::active_item` (`ACTIVE_ITEM_VECTORS`).
  ///
  /// With [ScrollSnapMode.center], returns the item intersecting the
  /// viewport centre (or nearest visible item when the centre falls in a gap,
  /// earlier index winning ties). Otherwise returns the first item in logical
  /// order that is at least partly visible (`end > viewportStart && start < viewportEnd`),
  /// or `-1` when none is visible.
  static int activeItemInContent({
    required List<(double, double)> items,
    required double viewportStart,
    required double viewportEnd,
    required ScrollSnapMode snapMode,
  }) {
    if (items.isEmpty || viewportEnd <= viewportStart) {
      return -1;
    }
    if (snapMode == ScrollSnapMode.center) {
      final centre = (viewportStart + viewportEnd) * 0.5;
      int? bestIdx;
      var bestDist = double.infinity;
      for (var i = 0; i < items.length; i++) {
        final (s, e) = items[i];
        if (s <= centre && centre < e) {
          return i;
        }
        if (e <= viewportStart || s >= viewportEnd) {
          continue;
        }
        final d = centre < s ? (s - centre) : (centre - e);
        if (d < bestDist) {
          bestDist = d;
          bestIdx = i;
        }
      }
      return bestIdx ?? -1;
    }
    for (var i = 0; i < items.length; i++) {
      final (s, e) = items[i];
      if (e > viewportStart && s < viewportEnd) {
        return i;
      }
    }
    return -1;
  }

  /// Selects the active child index (`scroll_active_item_state_key`) among
  /// [items] (`(index, startInViewport, size)`), returning `null` when none is
  /// visible in `[0, viewportSize)`.
  static int? activeItem({
    required List<({int index, double startInViewport, double size})> items,
    required double viewportSize,
    required ScrollSnapMode snapMode,
  }) {
    if (items.isEmpty || viewportSize <= 0.0) {
      return null;
    }
    final slot = activeItemInContent(
      items: <(double, double)>[
        for (final it in items)
          (it.startInViewport, it.startInViewport + it.size),
      ],
      viewportStart: 0.0,
      viewportEnd: viewportSize,
      snapMode: snapMode,
    );
    return slot >= 0 && slot < items.length ? items[slot].index : null;
  }

  /// `core/src/scroll_primitives.rs::scroll_transition_phase` (§13): 0 while a
  /// node spanning `[itemStart, itemEnd]` is fully visible in (or covers) the
  /// viewport, running to -1 past the leading edge and +1 past the trailing
  /// edge by the hidden fraction of min(node, viewport) length. Logical
  /// coordinates along the scroll axis; rounded to 4 decimals.
  static double scrollTransitionPhase(
    double itemStart,
    double itemEnd,
    double viewportStart,
    double viewportEnd,
  ) {
    final finite =
        itemStart.isFinite &&
        itemEnd.isFinite &&
        viewportStart.isFinite &&
        viewportEnd.isFinite;
    final viewportLen = viewportEnd - viewportStart;
    if (!finite || viewportLen <= 0) return 0;
    final len = itemEnd - itemStart;
    final side = itemStart < viewportStart ? -1.0 : 1.0;
    if (len <= 0) {
      return itemStart >= viewportStart && itemStart <= viewportEnd ? 0 : side;
    }
    final visible = math.max(
      0.0,
      math.min(itemEnd, viewportEnd) - math.max(itemStart, viewportStart),
    );
    final ratio = math.min(visible / math.min(len, viewportLen), 1.0);
    if (ratio >= 1) return 0;
    return (side * (1 - ratio) * 10000).roundToDouble() / 10000;
  }

  /// `core/src/scroll_primitives.rs::scroll_transition_value` (§13):
  /// [identity] at phase 0, interpolated to [leading] at -1 or [trailing] at
  /// +1 (null keeps the identity).
  static double scrollTransitionValue(
    double phase,
    double identity,
    double? leading,
    double? trailing,
  ) {
    if (!phase.isFinite) return identity;
    final target = (phase < 0 ? leading : trailing) ?? identity;
    return identity + (target - identity) * math.min(phase.abs(), 1.0);
  }

  /// `core/src/scroll_primitives.rs::scroll_link` (§13): the offset a scroll
  /// view writes to its scroll-linked keys, clamped to `[0, extent]` and
  /// rounded to 0.1, and its fraction of the extent rounded to 4 decimals (0
  /// when the content does not scroll).
  static (double, double) scrollLink(
    double offset,
    double viewport,
    double content,
  ) {
    final extent = content - viewport > 0 ? content - viewport : 0.0;
    final clamped = offset.isFinite
        ? offset.clamp(0.0, extent).toDouble()
        : 0.0;
    final progress = extent > 0 ? clamped / extent : 0.0;
    return (
      (clamped * 10).roundToDouble() / 10,
      (progress * 10000).roundToDouble() / 10000,
    );
  }

  /// `core/src/scroll_primitives.rs::logical_scroll_position` (§13): the
  /// logical position of a horizontal scroll (0 at the leading edge) when the
  /// platform reports [position] with [origin] in RTL: 0 already logical
  /// (Flutter's `ScrollPosition.pixels`), 1 negative, 2 from the physical left
  /// edge.
  static double logicalScrollPosition(
    double position,
    double viewport,
    double content, {
    required bool rtl,
    required int origin,
  }) {
    if (!rtl || origin == 0) {
      return position;
    }
    if (origin == 1) {
      return -position;
    }
    final extent = content - viewport > 0 ? content - viewport : 0.0;
    return extent - position;
  }

  /// Computes the next item index for carousel auto-advance, matching
  /// `core/src/scroll_primitives.rs::next_auto_advance` (`ADVANCE_VECTORS`).
  static int? nextAutoAdvance({
    required int currentIndex,
    required int itemCount,
    required bool loop,
  }) {
    if (itemCount <= 0) {
      return null;
    }
    if (currentIndex + 1 < itemCount) {
      return currentIndex + 1;
    }
    if (loop && itemCount > 1) {
      return 0;
    }
    return null;
  }
}

/// Inspects live rendered child extents inside a scroll container (`ListView`
/// or `SingleChildScrollView` -> `RenderFlexLayout`) in content coordinates.
List<({int index, double contentOffset, double extent})>
collectRenderedScrollItems({
  required BuildContext? scrollRootContext,
  required ScrollPosition position,
  required Axis axis,
}) {
  if (scrollRootContext == null) {
    return const <({int index, double contentOffset, double extent})>[];
  }
  final rootRo = scrollRootContext.findRenderObject();
  if (rootRo is! RenderBox || !rootRo.attached || !rootRo.hasSize) {
    return const <({int index, double contentOffset, double extent})>[];
  }

  RenderSliverList? sliverList;
  RenderBox? flexContainer;

  void visit(RenderObject node) {
    if (sliverList != null || flexContainer != null) {
      return;
    }
    if (node is RenderSliverList) {
      sliverList = node;
      return;
    }
    if (node.runtimeType.toString() == 'RenderFlexLayout' &&
        node is RenderBox) {
      flexContainer = node;
      return;
    }
    node.visitChildren(visit);
  }

  rootRo.visitChildren(visit);

  final out = <({int index, double contentOffset, double extent})>[];
  if (sliverList != null) {
    var child = sliverList!.firstChild;
    while (child != null) {
      final pd = child.parentData;
      if (pd is SliverMultiBoxAdaptorParentData &&
          pd.index != null &&
          pd.layoutOffset != null) {
        final ext = axis == Axis.horizontal
            ? child.size.width
            : child.size.height;
        out.add((
          index: pd.index!,
          contentOffset: pd.layoutOffset!,
          extent: ext,
        ));
      }
      child = sliverList!.childAfter(child);
    }
    out.sort((a, b) => a.index.compareTo(b.index));
    return out;
  }

  if (flexContainer != null) {
    var idx = 0;
    void collectFlexChildren(RenderObject child) {
      if (child is RenderBox && child.hasSize) {
        final topLeftInRoot = child.localToGlobal(
          Offset.zero,
          ancestor: rootRo,
        );
        final inViewport = axis == Axis.horizontal
            ? topLeftInRoot.dx
            : topLeftInRoot.dy;
        final ext = axis == Axis.horizontal
            ? child.size.width
            : child.size.height;
        out.add((
          index: idx++,
          contentOffset: inViewport + position.pixels,
          extent: ext,
        ));
      }
    }

    flexContainer!.visitChildren(collectFlexChildren);
  }
  return out;
}

/// Snapping [ScrollPhysics] implementing `UINode.scroll_snap_mode` (`start`,
/// `center`, `end`) and `UINode.scroll_snap_deceleration` (`unspecified` / `fast`
/// single-item paging vs. `normal` natural-deceleration snapping).
final class SnapScrollPhysics extends ScrollPhysics {
  /// Creates snapping scroll physics.
  const SnapScrollPhysics({
    required this.snapMode,
    required this.deceleration,
    required this.axis,
    required this.scrollRootKey,
    this.fallbackItemExtent,
    super.parent,
  });

  /// Target snap alignment (`start`, `center`, `end`).
  final ScrollSnapMode snapMode;

  /// Deceleration mode (`unspecified`/`fast` = one-item paging, `normal` = free momentum).
  final ScrollSnapDeceleration deceleration;

  /// Scroll axis.
  final Axis axis;

  /// Key on the scroll root box used to measure variable-sized item boxes.
  final GlobalKey scrollRootKey;

  /// Optional uniform item extent hint (`scroll_item_height`).
  final double? fallbackItemExtent;

  @override
  SnapScrollPhysics applyTo(ScrollPhysics? ancestor) => SnapScrollPhysics(
    snapMode: snapMode,
    deceleration: deceleration,
    axis: axis,
    scrollRootKey: scrollRootKey,
    fallbackItemExtent: fallbackItemExtent,
    parent: buildParent(ancestor),
  );

  int get _alignCode => switch (snapMode) {
    ScrollSnapMode.center => ScrollPrimitives.alignCenter,
    ScrollSnapMode.end => ScrollPrimitives.alignEnd,
    _ => ScrollPrimitives.alignStart,
  };

  List<double> _snapTargets(ScrollMetrics metrics) {
    final pos = metrics is ScrollPosition ? metrics : null;
    if (pos != null) {
      final items = collectRenderedScrollItems(
        scrollRootContext: scrollRootKey.currentContext,
        position: pos,
        axis: axis,
      );
      if (items.isNotEmpty) {
        return <double>[
          for (final item in items)
            ScrollPrimitives.alignOffset(
              currentScrollOffset: pos.pixels,
              maxScrollExtent: metrics.maxScrollExtent,
              viewportSize: metrics.viewportDimension,
              contentItemOffset: item.contentOffset,
              itemSize: item.extent,
              align: _alignCode,
            ),
        ];
      }
    }
    final step = (fallbackItemExtent != null && fallbackItemExtent! > 0)
        ? fallbackItemExtent!
        : metrics.viewportDimension;
    if (step <= 0.0 || metrics.maxScrollExtent <= 0.0) {
      return const <double>[0.0];
    }
    final targets = <double>[];
    var offset = 0.0;
    while (offset < metrics.maxScrollExtent) {
      targets.add(offset);
      offset += step;
    }
    targets.add(metrics.maxScrollExtent);
    return targets;
  }

  double _targetPixels(
    ScrollMetrics metrics,
    Tolerance tolerance,
    double velocity,
  ) {
    final targets = _snapTargets(metrics);
    if (targets.isEmpty) {
      return metrics.pixels;
    }

    if (deceleration == ScrollSnapDeceleration.normal) {
      final projected = (metrics.pixels + velocity * 0.20).clamp(
        metrics.minScrollExtent,
        metrics.maxScrollExtent,
      );
      var best = targets.first;
      var bestDist = (projected - best).abs();
      for (final t in targets.skip(1)) {
        final d = (projected - t).abs();
        if (d < bestDist) {
          bestDist = d;
          best = t;
        }
      }
      return best;
    }

    var currentIdx = 0;
    var bestDist = (metrics.pixels - targets.first).abs();
    for (var i = 1; i < targets.length; i++) {
      final d = (metrics.pixels - targets[i]).abs();
      if (d < bestDist) {
        bestDist = d;
        currentIdx = i;
      }
    }
    if (velocity > tolerance.velocity && currentIdx + 1 < targets.length) {
      return targets[currentIdx + 1];
    }
    if (velocity < -tolerance.velocity && currentIdx - 1 >= 0) {
      return targets[currentIdx - 1];
    }
    return targets[currentIdx];
  }

  @override
  Simulation? createBallisticSimulation(
    ScrollMetrics position,
    double velocity,
  ) {
    if ((velocity <= 0.0 && position.pixels <= position.minScrollExtent) ||
        (velocity >= 0.0 && position.pixels >= position.maxScrollExtent)) {
      return super.createBallisticSimulation(position, velocity);
    }
    final tol = toleranceFor(position);
    final target = _targetPixels(position, tol, velocity);
    if ((target - position.pixels).abs() < tol.distance) {
      return null;
    }
    return ScrollSpringSimulation(
      spring,
      position.pixels,
      target,
      velocity,
      tolerance: tol,
    );
  }

  @override
  bool get allowImplicitScrolling => false;
}

final class _AutoAdvanceEntry {
  _AutoAdvanceEntry({required this.timer, required this.cancelOnInteraction});

  final Timer timer;
  final bool cancelOnInteraction;
  int currentIndex = 0;
}

/// Manages active `ScrollNodeParams.auto_advance_interval_ms` timers keyed by
/// scroll node ID so user touch/drag interactions can cancel them when
/// `auto_advance_cancel_on_interaction` is `true`.
final class ScrollAutoAdvanceController {
  final Map<String, _AutoAdvanceEntry> _entries = <String, _AutoAdvanceEntry>{};

  /// Starts or replaces an auto-advance timer on [nodeId]. If [intervalMs] `<= 0`,
  /// cancels any active auto-advance timer on [nodeId].
  void configure({
    required String nodeId,
    required int intervalMs,
    required bool loop,
    required bool cancelOnInteraction,
    required int? initialIndex,
    required int Function() readItemCount,
    required void Function(int targetIndex) scrollToIndex,
  }) {
    cancel(nodeId);
    if (nodeId.isEmpty || intervalMs <= 0) {
      return;
    }
    late final _AutoAdvanceEntry entry;
    final timer = Timer.periodic(Duration(milliseconds: intervalMs), (_) {
      final count = readItemCount();
      final next = ScrollPrimitives.nextAutoAdvance(
        currentIndex: entry.currentIndex,
        itemCount: count,
        loop: loop,
      );
      if (next == null) {
        cancel(nodeId);
        return;
      }
      entry.currentIndex = next;
      scrollToIndex(next);
    });
    entry = _AutoAdvanceEntry(
      timer: timer,
      cancelOnInteraction: cancelOnInteraction,
    )..currentIndex = initialIndex ?? 0;
    _entries[nodeId] = entry;
  }

  /// Notifies that the user manually dragged [nodeId], cancelling auto-advance
  /// if `auto_advance_cancel_on_interaction` was enabled.
  void onUserInteraction(String nodeId) {
    final entry = _entries[nodeId];
    if (entry != null && entry.cancelOnInteraction) {
      cancel(nodeId);
    }
  }

  /// Cancels any auto-advance timer for [nodeId].
  void cancel(String nodeId) {
    _entries.remove(nodeId)?.timer.cancel();
  }

  /// Cancels all active auto-advance timers.
  void clear() {
    for (final entry in _entries.values) {
      entry.timer.cancel();
    }
    _entries.clear();
  }
}
