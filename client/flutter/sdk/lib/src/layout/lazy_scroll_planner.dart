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

/// Decoder and host-gate wrapper for Rust's shared `SCROLL_VIEW` lazy-scroll
/// planner (`c_upb_tree_plan_lazy_scroll` in `core/src/lazy_scroll_host.rs` and
/// `decide_lazy_scroll` in `core/lazy_scroll/src/lib.rs`).
library;

import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:ffi/ffi.dart' as pkg_ffi;

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';

/// Default minimum item count before an un-virtualized vertical `SCROLL_VIEW`
/// switches from eager flex layout to lazy `ListView.builder` mounting
/// (`DEFAULT_MIN_ITEMS` in `core/lazy_scroll/src/lib.rs`).
const int aetherLazyScrollMinItems = 8;

const int _packedHeaderLen = 5;
const int _packedPaddingLen = 12;
const int _packedItemStride = 3;

/// Trailing words after the observed handles: the item width cap of a centered
/// column wrapper (`f32` dp bits, `0.0` when items take the full width).
const int _packedTrailerLen = 1;

/// Reason a `SCROLL_VIEW` stayed on the eager layout path, matching the
/// declaration order of `aether_lazy_scroll::LazyScrollKeepReason`.
enum LazyScrollKeepReason {
  disabled('Disabled'),
  horizontal('Horizontal'),
  nestedUnbounded('NestedUnbounded'),
  optedOut('OptedOut'),
  scrollAlignment('ScrollAlignment'),
  percentagePadding('PercentagePadding'),
  notHoistableWrapper('NotHoistableWrapper'),
  wrapperGap('WrapperGap'),
  overlayOrLifecycleInSubtree('OverlayOrLifecycleInSubtree'),
  childNeedsWeight('ChildNeedsWeight'),
  belowMinItems('BelowMinItems');

  const LazyScrollKeepReason(this.wireName);

  /// Canonical reason string used in `conformance/testdata/lazy_scroll_plans.json`.
  final String wireName;

  /// Resolves a `keep_reason_code` (`0..10`) from `c_upb_tree_plan_lazy_scroll`.
  static LazyScrollKeepReason? fromCode(int code) {
    if (code < 0 || code >= values.length) {
      return null;
    }
    return values[code];
  }
}

double _f32FromLowBits(int word) {
  final bd = ByteData(4)..setUint32(0, word & 0xFFFFFFFF, Endian.little);
  return bd.getFloat32(0, Endian.little);
}

/// Six-edge CSS padding decoded from `c_upb_tree_plan_lazy_scroll`.
final class LazyEdgePadding {
  const LazyEdgePadding({
    required this.left,
    required this.top,
    required this.right,
    required this.bottom,
    required this.start,
    required this.end,
  });

  static const LazyEdgePadding unset = LazyEdgePadding(
    left: double.nan,
    top: double.nan,
    right: double.nan,
    bottom: double.nan,
    start: double.nan,
    end: double.nan,
  );

  final double left;
  final double top;
  final double right;
  final double bottom;
  final double start;
  final double end;

  /// Resolves logical `start`/`end` overrides and clamps unset (`NaN`) or
  /// negative values to `0.0`.
  ({double left, double top, double right, double bottom}) resolve({
    required bool isRtl,
  }) {
    double clean(double v) => v.isFinite && v > 0 ? v : 0.0;
    final rawL = isRtl
        ? (end.isFinite ? end : left)
        : (start.isFinite ? start : left);
    final rawR = isRtl
        ? (start.isFinite ? start : right)
        : (end.isFinite ? end : right);
    return (
      left: clean(rawL),
      top: clean(top),
      right: clean(rawR),
      bottom: clean(bottom),
    );
  }
}

/// One materialized lazy-scroll item slot in [LazyScrollPlan].
final class LazyScrollItem {
  const LazyScrollItem({
    required this.node,
    required this.container,
    required this.topGapDp,
    required this.isPlaceholder,
  });

  final UpbNode node;
  final UpbNode container;

  /// Leading (`top`) CSS flex gap before this item in dp (`item.top_gap_dp`).
  final double topGapDp;
  final bool isPlaceholder;
}

/// Decoded result of `c_upb_tree_plan_lazy_scroll` after applying host gates.
final class LazyScrollPlan {
  const LazyScrollPlan({
    required this.status,
    required this.scrollView,
    required this.wrapper,
    required this.scrollPadding,
    required this.wrapperPadding,
    required this.items,
    required this.observedHandles,
    this.itemMaxWidthDp = 0.0,
  });

  /// Non-negative when lazy virtualization is eligible; negative when the
  /// planner or host gates chose eager layout (`-(keepReasonCode + 1)`).
  final int status;
  final UpbNode scrollView;
  final UpbNode wrapper;
  final LazyEdgePadding scrollPadding;
  final LazyEdgePadding wrapperPadding;
  final List<LazyScrollItem> items;
  final List<int> observedHandles;

  /// When the hoisted wrapper is a centered column (`max-width` with
  /// `align-self: center`), the widest an item may be in dp
  /// (`item_max_width_dp`); `0.0` when items take the list's full width. The
  /// host caps every item at it and centers it inside the content padding.
  final double itemMaxWidthDp;

  /// Whether this `SCROLL_VIEW` should mount lazily via `ListView.builder`.
  bool get isLazy => status >= 0;

  /// Reason code (`>= 0`) when [isLazy] is `false`.
  int get keepEagerReasonCode => status < 0 ? (-status - 1) : -1;

  /// Decoded [LazyScrollKeepReason] when [isLazy] is `false`.
  LazyScrollKeepReason? get keepReason =>
      LazyScrollKeepReason.fromCode(keepEagerReasonCode);

  LazyScrollPlan _withKeepReason(LazyScrollKeepReason reason) => LazyScrollPlan(
    status: -(reason.index + 1),
    scrollView: scrollView,
    wrapper: wrapper,
    scrollPadding: scrollPadding,
    wrapperPadding: wrapperPadding,
    items: items,
    observedHandles: observedHandles,
    itemMaxWidthDp: itemMaxWidthDp,
  );
}

/// Returns whether [node]'s height is bounded by a non-percentage CSS `height`,
/// `max-height`, or `image_height` (`has_bounded_height` in
/// `core/lazy_scroll/src/lib.rs`).
bool hasAetherScrollBoundedHeight(int viewportPtr, UpbNode node) {
  if (viewportPtr == 0 || !node.isValid) {
    return false;
  }
  final hasFixedHeight =
      node.hasLayoutStyleHeightDp(viewportPtr) ||
      node.hasLayoutStyleHeightTokenKey(viewportPtr) ||
      node.hasLayoutStyleHeightVw(viewportPtr) ||
      node.hasLayoutStyleHeightVh(viewportPtr);
  if (hasFixedHeight) {
    return true;
  }
  if (node.imageHeight(viewportPtr) > 0) {
    return true;
  }
  return node.hasLayoutStyleMaxHeightDp(viewportPtr) ||
      node.hasLayoutStyleMaxHeightTokenKey(viewportPtr) ||
      node.hasLayoutStyleMaxHeightVw(viewportPtr) ||
      node.hasLayoutStyleMaxHeightVh(viewportPtr);
}

LazyEdgePadding _decodeEdgePadding(Int64List words, int offset) =>
    LazyEdgePadding(
      left: _f32FromLowBits(words[offset]),
      top: _f32FromLowBits(words[offset + 1]),
      right: _f32FromLowBits(words[offset + 2]),
      bottom: _f32FromLowBits(words[offset + 3]),
      start: _f32FromLowBits(words[offset + 4]),
      end: _f32FromLowBits(words[offset + 5]),
    );

/// Queries Rust's shared lazy-scroll planner for [scrollView] at the given
/// viewport dimensions and applies the host gates from
/// `aether_lazy_scroll::decide_lazy_scroll`.
LazyScrollPlan? planAetherLazyScroll({
  required int viewportPtr,
  required UpbNode scrollView,
  required double viewportWidthDp,
  required double viewportHeightDp,
  bool isVirtualized = false,
  bool isHorizontal = false,
  bool inUnboundedVerticalScroll = false,
  bool? hasBoundedHeight,
  bool wasLazy = false,
  int minItems = aetherLazyScrollMinItems,
  int hostOverrides = 0,
}) {
  if (viewportPtr == 0 || !scrollView.isValid) {
    return null;
  }
  if (isHorizontal) {
    return LazyScrollPlan(
      status: -(LazyScrollKeepReason.horizontal.index + 1),
      scrollView: scrollView,
      wrapper: UpbNode.none,
      scrollPadding: LazyEdgePadding.unset,
      wrapperPadding: LazyEdgePadding.unset,
      items: const <LazyScrollItem>[],
      observedHandles: const <int>[],
    );
  }
  final boundedH =
      hasBoundedHeight ?? hasAetherScrollBoundedHeight(viewportPtr, scrollView);
  if (inUnboundedVerticalScroll && !boundedH) {
    return LazyScrollPlan(
      status: -(LazyScrollKeepReason.nestedUnbounded.index + 1),
      scrollView: scrollView,
      wrapper: UpbNode.none,
      scrollPadding: LazyEdgePadding.unset,
      wrapperPadding: LazyEdgePadding.unset,
      items: const <LazyScrollItem>[],
      observedHandles: const <int>[],
    );
  }

  const initialCap = 128;
  final scratch = pkg_ffi.calloc<ffi.Int64>(initialCap);
  LazyScrollPlan? decoded;
  try {
    final total = c_upb_tree_plan_lazy_scroll(
      viewportPtr,
      scrollView.handle,
      isVirtualized ? 1 : 0,
      hostOverrides,
      viewportWidthDp.isFinite ? viewportWidthDp : 0.0,
      viewportHeightDp.isFinite ? viewportHeightDp : 0.0,
      scratch,
      initialCap,
    );
    if (total < _packedHeaderLen + _packedPaddingLen) {
      return null;
    }
    if (total <= initialCap) {
      decoded = _decodePackedPlan(scratch.asTypedList(total));
    } else {
      final full = pkg_ffi.calloc<ffi.Int64>(total);
      try {
        final retry = c_upb_tree_plan_lazy_scroll(
          viewportPtr,
          scrollView.handle,
          isVirtualized ? 1 : 0,
          hostOverrides,
          viewportWidthDp.isFinite ? viewportWidthDp : 0.0,
          viewportHeightDp.isFinite ? viewportHeightDp : 0.0,
          full,
          total,
        );
        if (retry < _packedHeaderLen + _packedPaddingLen) {
          return null;
        }
        final count = retry < total ? retry : total;
        decoded = _decodePackedPlan(full.asTypedList(count));
      } finally {
        pkg_ffi.calloc.free(full);
      }
    }
  } finally {
    pkg_ffi.calloc.free(scratch);
  }

  if (decoded.isLazy &&
      !isVirtualized &&
      !wasLazy &&
      decoded.items.length < minItems) {
    return decoded._withKeepReason(LazyScrollKeepReason.belowMinItems);
  }
  return decoded;
}

/// Decodes a packed plan from `c_upb_tree_plan_lazy_scroll` (exposed for
/// tests; hosts call [planAetherLazyScroll]).
LazyScrollPlan decodePackedLazyScrollPlan(Int64List words) =>
    _decodePackedPlan(words);

LazyScrollPlan _decodePackedPlan(Int64List words) {
  final status = words[0];
  final svHandle = words[1];
  final wrapperHandle = words[2];
  final nItems = words[3];
  final observedLen = words[4];

  final scrollPad = _decodeEdgePadding(words, _packedHeaderLen);
  final wrapperPad = _decodeEdgePadding(words, _packedHeaderLen + 6);

  var cursor = _packedHeaderLen + _packedPaddingLen;
  final items = <LazyScrollItem>[];
  for (
    var i = 0;
    i < nItems && cursor + _packedItemStride <= words.length;
    i++
  ) {
    final nodeH = words[cursor];
    final containerH = words[cursor + 1];
    final meta = words[cursor + 2];
    final gap = _f32FromLowBits(meta);
    final isPlaceholder = ((meta >> 32) & 0xFFFFFFFF) != 0;
    items.add(
      LazyScrollItem(
        node: UpbNode(nodeH),
        container: UpbNode(containerH),
        topGapDp: gap.isFinite && gap > 0 ? gap : 0.0,
        isPlaceholder: isPlaceholder,
      ),
    );
    cursor += _packedItemStride;
  }

  final observed = <int>[];
  for (var i = 0; i < observedLen && cursor < words.length; i++) {
    observed.add(words[cursor]);
    cursor += 1;
  }
  var itemMaxWidthDp = 0.0;
  if (cursor + _packedTrailerLen <= words.length) {
    final cap = _f32FromLowBits(words[cursor]);
    if (cap.isFinite && cap > 0) itemMaxWidthDp = cap;
  }

  return LazyScrollPlan(
    status: status,
    scrollView: UpbNode(svHandle),
    wrapper: wrapperHandle > 0 ? UpbNode(wrapperHandle) : UpbNode.none,
    scrollPadding: scrollPad,
    wrapperPadding: wrapperPad,
    items: List<LazyScrollItem>.unmodifiable(items),
    observedHandles: List<int>.unmodifiable(observed),
    itemMaxWidthDp: itemMaxWidthDp,
  );
}
