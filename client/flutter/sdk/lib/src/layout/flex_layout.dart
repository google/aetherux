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

import 'dart:ffi' as ffi;
import 'dart:math' as math;

import 'package:ffi/ffi.dart' as pkg_ffi;
import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../ffi/core_bridge.dart' as core;

/// Synthetic container handle wrapping the screen root and hoisted
/// `position: fixed` descendants (`SCREEN_WRAPPER_HANDLE` in
/// `core/layout_solver/src/host.rs`).
const int aetherScreenWrapperHandle = -2;

/// Base handle for synthetic subtree wrappers (`-3 - h`).
const int aetherSubtreeWrapperBase = -3;

/// Computes the synthetic subtree wrapper handle for node handle [handle].
int aetherSubtreeWrapperHandle(int handle) => aetherSubtreeWrapperBase - handle;

const int _headerLen = 7;
const int _recordLen = 5;

const int _runPerformLayout = 0;
const int _runComputeSize = 1;

const int _availDefinite = 0;
const int _availMinContent = 1;
const int _availMaxContent = 2;

const int _sizingInherent = 0;

/// Bit in a solver child record's `flags` marking `display: none` / `hidden`.
const int aetherLayoutFlagExcluded = 1;

/// Bit in a solver child record's `flags` marking `position: absolute`/`fixed`.
const int aetherLayoutFlagOutOfFlow = 2;

/// Bit in a solver child record's `flags` marking baseline contributor.
const int aetherLayoutFlagBaselineSource = 4;

/// Bit in a solver child entry's `flags` marking a `position: fixed` descendant
/// hoisted into the enclosing Screen/wrapper solve (`CHILD_FLAG_HOISTED` in
/// `core/src/layout_ffi.rs`).
const int aetherLayoutFlagHoisted = 1 << 8;

/// Solver child descriptor returned by [queryAetherLayoutChildren] in exact
/// Taffy record order.
final class LayoutChildEntry {
  /// Creates a solver child entry for [handle] and [flags].
  const LayoutChildEntry({required this.handle, required this.flags});

  /// Arena node handle in `UpbNodeTree`.
  final int handle;

  /// Bitmask of `aetherLayoutFlag*` flags computed by the Rust host.
  final int flags;

  /// Whether this child is excluded from layout and painting (`display: none`).
  bool get isExcluded => (flags & aetherLayoutFlagExcluded) != 0;

  /// Whether this child was hoisted into an enclosing Screen/wrapper solve.
  bool get isHoisted => (flags & aetherLayoutFlagHoisted) != 0;
}

/// Queries `c_aether_layout_children` for [containerHandle] in [viewportPtr],
/// returning children in exact solver record order, or `null` if
/// [containerHandle] is invalid or non-renderable (`display: none`/`contents`).
List<LayoutChildEntry>? queryAetherLayoutChildren(
  int viewportPtr,
  int containerHandle,
) {
  if (viewportPtr == 0) {
    return const <LayoutChildEntry>[];
  }
  const initialPairsCap = 64; // 32 children * 2 i64s.
  final scratch = pkg_ffi.calloc<ffi.Int64>(initialPairsCap);
  try {
    final count = core.c_aether_layout_children(
      viewportPtr,
      containerHandle,
      scratch,
      initialPairsCap,
    );
    if (count < 0) {
      return null;
    }
    if (count == 0) {
      return const <LayoutChildEntry>[];
    }
    if (count * 2 <= initialPairsCap) {
      return _decodeLayoutChildren(scratch, count);
    }
    final neededCap = count * 2;
    final heap = pkg_ffi.calloc<ffi.Int64>(neededCap);
    try {
      final retry = core.c_aether_layout_children(
        viewportPtr,
        containerHandle,
        heap,
        neededCap,
      );
      if (retry <= 0) {
        return const <LayoutChildEntry>[];
      }
      final n = retry < count ? retry : count;
      return _decodeLayoutChildren(heap, n);
    } finally {
      pkg_ffi.calloc.free(heap);
    }
  } finally {
    pkg_ffi.calloc.free(scratch);
  }
}

List<LayoutChildEntry> _decodeLayoutChildren(
  ffi.Pointer<ffi.Int64> pairsPtr,
  int count,
) {
  final raw = pairsPtr.asTypedList(count * 2);
  return List<LayoutChildEntry>.generate(
    count,
    (index) =>
        LayoutChildEntry(handle: raw[index * 2], flags: raw[index * 2 + 1]),
    growable: false,
  );
}

/// Queries `c_aether_layout_insets` for [handle] in [viewportPtr] (`padding` +
/// `border`, in dp `[top, right, bottom, left]`), resolving percentage padding
/// against [cbWidth].
EdgeInsets queryAetherLayoutInsets(
  int viewportPtr,
  int handle, {
  double cbWidth = double.nan,
}) {
  if (viewportPtr == 0) {
    return EdgeInsets.zero;
  }
  final out = pkg_ffi.calloc<ffi.Float>(4);
  try {
    final rc = core.c_aether_layout_insets(viewportPtr, handle, cbWidth, out);
    if (rc < 0) {
      return EdgeInsets.zero;
    }
    final slice = out.asTypedList(4);
    double clean(double v) => v.isFinite && v > 0 ? v : 0.0;
    return EdgeInsets.fromLTRB(
      clean(slice[3]),
      clean(slice[0]),
      clean(slice[1]),
      clean(slice[2]),
    );
  } finally {
    pkg_ffi.calloc.free(out);
  }
}

/// Marker mixin for custom [RenderBox] wrappers that implement exact
/// [RenderBox.computeDryLayout], [RenderBox.computeDryBaseline], and intrinsic
/// dimension methods even when wrapping a [LayoutBuilder] descendant.
mixin DryMeasurableBox on RenderBox {}

/// Mutable bridge forwarding an outer `ScrollView` frame's [BoxConstraints] to
/// its inner eager [RenderFlexLayout] during layout without `LayoutBuilder`.
final class ScrollportBox {
  RenderFlexLayout? _target;
  BoxConstraints? _constraints;

  /// Latest scrollport constraints recorded by [ScrollportScope].
  BoxConstraints? get constraints => _constraints;

  void _updateFromWetLayout(BoxConstraints value) {
    _constraints = value;
    final target = _target;
    if (target != null && target._scrollportConstraints != value) {
      target
        .._scrollportConstraints = value
        ..markNeedsLayout();
    }
  }
}

/// Wraps an eager `SingleChildScrollView` so its inner [RenderFlexLayout]
/// receives the scrollport's outer [BoxConstraints] on both dry and wet passes.
final class ScrollportScope extends SingleChildRenderObjectWidget {
  /// Creates an [ScrollportScope] updating [box] deflated by [padding].
  const ScrollportScope({
    required this.box,
    required super.child,
    this.padding = EdgeInsets.zero,
    super.key,
  });

  /// Bridge connected to the inner [FlexLayout].
  final ScrollportBox box;

  /// Optional safe-area padding between the scrollport and inner [FlexLayout].
  final EdgeInsets padding;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderScrollportScope(box: box, padding: padding);

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderScrollportScope renderObject,
  ) {
    renderObject
      ..box = box
      ..padding = padding;
  }
}

final class _RenderScrollportScope extends RenderProxyBox
    with DryMeasurableBox {
  _RenderScrollportScope({
    required ScrollportBox box,
    required EdgeInsets padding,
    // Named private initializing formals (`this._box`) require Dart 3.12+,
    // above this package's ^3.8.0 SDK constraint.
    // ignore: prefer_initializing_formals
  }) : _box = box,
       // ignore: prefer_initializing_formals
       _padding = padding;

  ScrollportBox _box;
  EdgeInsets _padding;

  ScrollportBox get box => _box;
  set box(ScrollportBox value) {
    if (identical(_box, value)) {
      return;
    }
    _box = value;
    markNeedsLayout();
  }

  EdgeInsets get padding => _padding;
  set padding(EdgeInsets value) {
    if (_padding == value) {
      return;
    }
    _padding = value;
    markNeedsLayout();
  }

  @override
  Size computeDryLayout(covariant BoxConstraints constraints) {
    final target = _box._target;
    if (target == null) {
      return constraints.smallest;
    }
    final deflated = constraints.deflate(_padding);
    final saved = target._scrollportConstraints;
    target._scrollportConstraints = deflated;
    try {
      final innerConstraints = target._scrollAxis == Axis.horizontal
          ? BoxConstraints(
              minHeight: deflated.minHeight,
              maxHeight: deflated.maxHeight,
            )
          : BoxConstraints(
              minWidth: deflated.minWidth,
              maxWidth: deflated.maxWidth,
            );
      final inner = target.getDryLayout(innerConstraints);
      return constraints.constrain(
        Size(
          inner.width + _padding.horizontal,
          inner.height + _padding.vertical,
        ),
      );
    } finally {
      target._scrollportConstraints = saved;
    }
  }

  @override
  double? computeDryBaseline(
    covariant BoxConstraints constraints,
    TextBaseline baseline,
  ) => null;

  @override
  double computeMinIntrinsicWidth(double height) {
    final target = _box._target;
    if (target == null) {
      return 0.0;
    }
    final h = height.isFinite
        ? math.max(0.0, height - _padding.vertical)
        : double.infinity;
    return target.getMinIntrinsicWidth(h) + _padding.horizontal;
  }

  @override
  double computeMaxIntrinsicWidth(double height) {
    final target = _box._target;
    if (target == null) {
      return 0.0;
    }
    final h = height.isFinite
        ? math.max(0.0, height - _padding.vertical)
        : double.infinity;
    return target.getMaxIntrinsicWidth(h) + _padding.horizontal;
  }

  @override
  double computeMinIntrinsicHeight(double width) {
    final target = _box._target;
    if (target == null) {
      return 0.0;
    }
    final w = width.isFinite
        ? math.max(0.0, width - _padding.horizontal)
        : double.infinity;
    return target.getMinIntrinsicHeight(w) + _padding.vertical;
  }

  @override
  double computeMaxIntrinsicHeight(double width) {
    final target = _box._target;
    if (target == null) {
      return 0.0;
    }
    final w = width.isFinite
        ? math.max(0.0, width - _padding.horizontal)
        : double.infinity;
    return target.getMaxIntrinsicHeight(w) + _padding.vertical;
  }

  @override
  void performLayout() {
    invokeLayoutCallback<BoxConstraints>((c) {
      _box._updateFromWetLayout(c.deflate(_padding));
    });
    super.performLayout();
  }
}

/// Resolved CSS `inset` (`top`, `right`, `bottom`, `left`) constraints for a
/// `position: sticky` child inside [RenderFlexLayout].
@immutable
final class StickyInsets {
  /// Creates sticky inset constraints in logical pixels (`*Dp`) or scrollport
  /// fractions (`*Pct` in `[0.0, 1.0]`, e.g. `0.1` for `10%`).
  const StickyInsets({
    this.topDp,
    this.topPct,
    this.rightDp,
    this.rightPct,
    this.bottomDp,
    this.bottomPct,
    this.leftDp,
    this.leftPct,
  });

  /// Fixed top inset in logical pixels.
  final double? topDp;

  /// Percentage top inset (`[0.0, 1.0]` of scrollport height).
  final double? topPct;

  /// Fixed right inset in logical pixels.
  final double? rightDp;

  /// Percentage right inset (`[0.0, 1.0]` of scrollport width).
  final double? rightPct;

  /// Fixed bottom inset in logical pixels.
  final double? bottomDp;

  /// Percentage bottom inset (`[0.0, 1.0]` of scrollport height).
  final double? bottomPct;

  /// Fixed left inset in logical pixels.
  final double? leftDp;

  /// Percentage left inset (`[0.0, 1.0]` of scrollport width).
  final double? leftPct;

  /// Whether at least one edge inset is specified.
  bool get hasAny =>
      topDp != null ||
      topPct != null ||
      rightDp != null ||
      rightPct != null ||
      bottomDp != null ||
      bottomPct != null ||
      leftDp != null ||
      leftPct != null;

  /// Resolves top inset against [scrollportHeight].
  double? resolveTop(double scrollportHeight) =>
      topDp ?? (topPct != null ? topPct! * scrollportHeight : null);

  /// Resolves bottom inset against [scrollportHeight].
  double? resolveBottom(double scrollportHeight) =>
      bottomDp ?? (bottomPct != null ? bottomPct! * scrollportHeight : null);

  /// Resolves left inset against [scrollportWidth].
  double? resolveLeft(double scrollportWidth) =>
      leftDp ?? (leftPct != null ? leftPct! * scrollportWidth : null);

  /// Resolves right inset against [scrollportWidth].
  double? resolveRight(double scrollportWidth) =>
      rightDp ?? (rightPct != null ? rightPct! * scrollportWidth : null);

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is StickyInsets &&
          other.topDp == topDp &&
          other.topPct == topPct &&
          other.rightDp == rightDp &&
          other.rightPct == rightPct &&
          other.bottomDp == bottomDp &&
          other.bottomPct == bottomPct &&
          other.leftDp == leftDp &&
          other.leftPct == leftPct);

  @override
  int get hashCode => Object.hash(
    topDp,
    topPct,
    rightDp,
    rightPct,
    bottomDp,
    bottomPct,
    leftDp,
    leftPct,
  );
}

/// Parent data stored on each child of [RenderFlexLayout].
final class FlexLayoutParentData extends ContainerBoxParentData<RenderBox> {
  /// Arena handle of this child node.
  int nodeHandle = -1;

  /// Stacking order (`LayoutStyle.z_index`), defaulting to `0`.
  int zIndex = 0;

  /// Whether this child uses `LayoutStyle.position == POSITION_TYPE_STICKY`.
  bool isSticky = false;

  /// Resolved sticky edge insets when [isSticky] is `true`.
  StickyInsets? stickyInsets;

  /// Solver record flags from the most recent layout pass.
  int recordFlags = 0;

  /// Whether Taffy marked this child `FLAG_EXCLUDED` (`display: none`).
  bool isExcluded = false;

  /// Whether [lastNonExcludedSize] and [lastNonExcludedOffset] are populated.
  bool hasLastNonExcludedBox = false;

  /// Last laid-out size before the node became excluded, retained during exit animations.
  Size lastNonExcludedSize = Size.zero;

  /// Last laid-out offset before the node became excluded, retained during exit animations.
  Offset lastNonExcludedOffset = Offset.zero;
}

/// Attaches [nodeHandle], [zIndex], and sticky metadata to a child of [FlexLayout].
final class FlexLayoutChild extends ParentDataWidget<FlexLayoutParentData> {
  /// Creates parent data configuration for a child of [FlexLayout].
  const FlexLayoutChild({
    required this.nodeHandle,
    required super.child,
    this.zIndex = 0,
    this.isSticky = false,
    this.stickyInsets,
    super.key,
  });

  /// Arena handle of the child node.
  final int nodeHandle;

  /// CSS `z-index` stacking order for paint and hit-test ordering.
  final int zIndex;

  /// Whether this child has `position: sticky`.
  final bool isSticky;

  /// Sticky edge insets (`top`/`right`/`bottom`/`left`) when [isSticky] is `true`.
  final StickyInsets? stickyInsets;

  @override
  void applyParentData(RenderObject renderObject) {
    final parentData = renderObject.parentData! as FlexLayoutParentData;
    var needsPaint = false;
    if (parentData.nodeHandle != nodeHandle) {
      parentData.nodeHandle = nodeHandle;
      needsPaint = true;
    }
    if (parentData.zIndex != zIndex) {
      parentData.zIndex = zIndex;
      needsPaint = true;
    }
    if (parentData.isSticky != isSticky) {
      parentData.isSticky = isSticky;
      needsPaint = true;
    }
    if (parentData.stickyInsets != stickyInsets) {
      parentData.stickyInsets = stickyInsets;
      needsPaint = true;
    }
    if (needsPaint) {
      final targetParent = renderObject.parent;
      if (targetParent is RenderObject) {
        targetParent.markNeedsPaint();
      }
    }
  }

  @override
  Type get debugTypicalAncestorWidgetClass => FlexLayout;
}

/// Multi-child widget delegating CSS Flexbox and 1x1 Box Grid layout directly
/// to Rust's Taffy solver (`c_aether_layout_solve`).
final class FlexLayout extends MultiChildRenderObjectWidget {
  /// Creates an Aether Flexbox/Overlay container for [containerHandle].
  const FlexLayout({
    required this.viewportPtr,
    required this.containerHandle,
    required super.children,
    this.invalidationListenable,
    this.isNodeExiting,
    this.scrollAxis,
    this.scrollportBox,
    this.scrollportConstraints,
    this.textDirection = TextDirection.ltr,
    super.key,
  });

  /// Pointer to the native `AetherHostState`.
  final int viewportPtr;

  /// Arena node handle (or `aetherScreenWrapperHandle` `-2`) solved by Taffy.
  final int containerHandle;

  /// Optional notifier pulsing when this container's style or child list mutates.
  final Listenable? invalidationListenable;

  /// Optional predicate returning `true` when an excluded child handle is
  /// currently playing an unmount exit animation and must retain its last box.
  final bool Function(int nodeHandle)? isNodeExiting;

  /// When non-null, sizes this flex container as an eager `ScrollView` content
  /// box along [scrollAxis] while solving Taffy against [scrollportConstraints].
  final Axis? scrollAxis;

  /// Live bridge from an enclosing [ScrollportScope].
  final ScrollportBox? scrollportBox;

  /// Outer scrollport frame constraints used to solve Taffy when [scrollAxis]
  /// is non-null (since `SingleChildScrollView` passes unbounded constraints
  /// along the scroll axis).
  final BoxConstraints? scrollportConstraints;

  /// Ambient inline direction (`ltr` or `rtl`).
  final TextDirection textDirection;

  @override
  RenderFlexLayout createRenderObject(BuildContext context) => RenderFlexLayout(
    viewportPtr: viewportPtr,
    containerHandle: containerHandle,
    invalidationListenable: invalidationListenable,
    isNodeExiting: isNodeExiting,
    scrollAxis: scrollAxis,
    scrollportBox: scrollportBox,
    scrollportConstraints: scrollportConstraints,
    scrollPosition: Scrollable.maybeOf(context)?.position,
    textDirection: textDirection,
  );

  @override
  void updateRenderObject(
    BuildContext context,
    covariant RenderFlexLayout renderObject,
  ) {
    renderObject
      ..viewportPtr = viewportPtr
      ..containerHandle = containerHandle
      ..invalidationListenable = invalidationListenable
      ..isNodeExiting = isNodeExiting
      ..scrollAxis = scrollAxis
      ..scrollportBox = scrollportBox
      ..scrollportConstraints = scrollportConstraints
      ..scrollPosition = Scrollable.maybeOf(context)?.position
      ..textDirection = textDirection;
  }
}

/// Custom [RenderBox] executing CSS Flexbox and Overlay layout via Taffy over
/// synchronous `dart:ffi` callbacks.
final class RenderFlexLayout extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, FlexLayoutParentData>,
        RenderBoxContainerDefaultsMixin<RenderBox, FlexLayoutParentData> {
  /// Creates a [RenderFlexLayout] bound to [viewportPtr] and [containerHandle].
  RenderFlexLayout({
    required int viewportPtr,
    required int containerHandle,
    Listenable? invalidationListenable,
    bool Function(int nodeHandle)? isNodeExiting,
    Axis? scrollAxis,
    ScrollportBox? scrollportBox,
    BoxConstraints? scrollportConstraints,
    ScrollPosition? scrollPosition,
    TextDirection textDirection = TextDirection.ltr,
    // ignore: prefer_initializing_formals
  }) : _scrollAxis = scrollAxis,
       _activeViewportPtr = viewportPtr,
       _activeContainerHandle = containerHandle,
       _activeInvalidationListenable = invalidationListenable,
       _activeIsNodeExiting = isNodeExiting,
       _scrollportConstraints =
           scrollportConstraints ?? scrollportBox?.constraints,
       _activeTextDirection = textDirection {
    _scrollportBox = scrollportBox;
    _scrollportBox?._target = this;
    _scrollPosition = scrollPosition;
    _measureCallable =
        ffi.NativeCallable<core.CLayoutMeasureCallbackNative>.isolateLocal(
          _handleMeasureCallback,
          exceptionalReturn: -1,
        );
    _baselineCallable =
        ffi.NativeCallable<core.CLayoutBaselineCallbackNative>.isolateLocal(
          _handleBaselineCallback,
          exceptionalReturn: -1,
        );
  }

  late final ffi.NativeCallable<core.CLayoutMeasureCallbackNative>
  _measureCallable;
  late final ffi.NativeCallable<core.CLayoutBaselineCallbackNative>
  _baselineCallable;

  int _activeViewportPtr;
  int _activeContainerHandle;
  Listenable? _activeInvalidationListenable;
  bool Function(int nodeHandle)? _activeIsNodeExiting;
  Axis? _scrollAxis;
  ScrollportBox? _scrollportBox;
  BoxConstraints? _scrollportConstraints;
  ScrollPosition? _scrollPosition;
  TextDirection _activeTextDirection;

  double _parentContentWidth = double.nan;
  double _parentContentHeight = double.nan;
  double _lastContentWidth = 0;
  double _lastContentHeight = 0;
  double _lastFirstBaseline = double.nan;
  bool _isPerformingWetLayout = false;

  /// Indexed view of children populated before invoking `c_aether_layout_solve`
  /// so `O(1)` measure/baseline callbacks avoid walking the linked list.
  List<RenderBox> _indexedChildren = const <RenderBox>[];

  /// Pointer to the native `AetherHostState`.
  int get viewportPtr => _activeViewportPtr;
  set viewportPtr(int value) {
    if (_activeViewportPtr == value) {
      return;
    }
    _activeViewportPtr = value;
    markNeedsLayout();
  }

  /// Arena handle solved by Taffy.
  int get containerHandle => _activeContainerHandle;
  set containerHandle(int value) {
    if (_activeContainerHandle == value) {
      return;
    }
    _activeContainerHandle = value;
    markNeedsLayout();
  }

  /// Optional notifier marking Taffy and Flutter layout dirty on mutation.
  Listenable? get invalidationListenable => _activeInvalidationListenable;
  set invalidationListenable(Listenable? value) {
    if (identical(_activeInvalidationListenable, value)) {
      return;
    }
    if (attached) {
      _activeInvalidationListenable?.removeListener(
        _handleExternalInvalidation,
      );
    }
    _activeInvalidationListenable = value;
    if (attached) {
      _activeInvalidationListenable?.addListener(_handleExternalInvalidation);
    }
  }

  /// Ambient inline text direction.
  TextDirection get textDirection => _activeTextDirection;
  set textDirection(TextDirection value) {
    if (_activeTextDirection == value) {
      return;
    }
    _activeTextDirection = value;
    markNeedsLayout();
  }

  /// Predicate returning `true` while an excluded child handle plays an exit animation.
  bool Function(int nodeHandle)? get isNodeExiting => _activeIsNodeExiting;
  set isNodeExiting(bool Function(int nodeHandle)? value) {
    if (identical(_activeIsNodeExiting, value)) {
      return;
    }
    _activeIsNodeExiting = value;
  }

  /// Scroll axis when this flex container is the content box of an eager `ScrollView`.
  Axis? get scrollAxis => _scrollAxis;
  set scrollAxis(Axis? value) {
    if (_scrollAxis == value) {
      return;
    }
    _scrollAxis = value;
    markNeedsLayout();
  }

  /// Live bridge from an enclosing [ScrollportScope].
  ScrollportBox? get scrollportBox => _scrollportBox;
  set scrollportBox(ScrollportBox? value) {
    if (identical(_scrollportBox, value)) {
      return;
    }
    if (identical(_scrollportBox?._target, this)) {
      _scrollportBox?._target = null;
    }
    _scrollportBox = value;
    _scrollportBox?._target = this;
    if (value?.constraints != null &&
        _scrollportConstraints != value!.constraints) {
      _scrollportConstraints = value.constraints;
      markNeedsLayout();
    }
  }

  /// Outer scrollport frame constraints used when [scrollAxis] is non-null.
  BoxConstraints? get scrollportConstraints => _scrollportConstraints;
  set scrollportConstraints(BoxConstraints? value) {
    final effective = value ?? _scrollportBox?.constraints;
    if (_scrollportConstraints == effective) {
      return;
    }
    _scrollportConstraints = effective;
    markNeedsLayout();
  }

  /// Enclosing [ScrollPosition] driving `position: sticky` child clamping.
  ScrollPosition? get scrollPosition => _scrollPosition;
  set scrollPosition(ScrollPosition? value) {
    if (identical(_scrollPosition, value)) {
      return;
    }
    if (attached) {
      _scrollPosition?.removeListener(_handleScrollForSticky);
    }
    _scrollPosition = value;
    if (attached) {
      _scrollPosition?.addListener(_handleScrollForSticky);
    }
    markNeedsPaint();
  }

  void _handleScrollForSticky() {
    var cur = firstChild;
    while (cur != null) {
      final data = cur.parentData! as FlexLayoutParentData;
      if (data.isSticky && !data.isExcluded) {
        markNeedsPaint();
        markNeedsSemanticsUpdate();
        return;
      }
      cur = data.nextSibling;
    }
  }

  /// Scrollable content width reported by Taffy (`out[4]`).
  double get contentWidth => _lastContentWidth;

  /// Scrollable content height reported by Taffy (`out[5]`).
  double get contentHeight => _lastContentHeight;

  void _handleExternalInvalidation() {
    if (_activeViewportPtr != 0) {
      core.c_aether_layout_mark_dirty(
        _activeViewportPtr,
        _activeContainerHandle,
      );
    }
    markNeedsLayout();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _activeInvalidationListenable?.addListener(_handleExternalInvalidation);
    _scrollPosition?.addListener(_handleScrollForSticky);
  }

  @override
  void detach() {
    _activeInvalidationListenable?.removeListener(_handleExternalInvalidation);
    _scrollPosition?.removeListener(_handleScrollForSticky);
    super.detach();
  }

  @override
  void dispose() {
    if (identical(_scrollportBox?._target, this)) {
      _scrollportBox?._target = null;
    }
    _activeInvalidationListenable?.removeListener(_handleExternalInvalidation);
    _scrollPosition?.removeListener(_handleScrollForSticky);
    _measureCallable.close();
    _baselineCallable.close();
    super.dispose();
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! FlexLayoutParentData) {
      child.parentData = FlexLayoutParentData();
    }
  }

  List<RenderBox> _collectChildrenList() {
    if (childCount == 0) {
      return const <RenderBox>[];
    }
    final result = <RenderBox>[];
    var child = firstChild;
    while (child != null) {
      result.add(child);
      final data = child.parentData! as FlexLayoutParentData;
      child = data.nextSibling;
    }
    return result;
  }

  RenderFlexLayout? _findDirectOrWrappedFlex(RenderBox box) {
    RenderBox? current = box;
    while (current != null) {
      if (current is RenderFlexLayout) {
        return current;
      }
      if (current is RenderShiftedBox || current is RenderConstrainedBox) {
        return null;
      }
      if (current is RenderProxyBox) {
        current = current.child;
      } else {
        return null;
      }
    }
    return null;
  }

  Axis? _findViewportAxis(RenderBox box) {
    RenderBox? current = box;
    while (current != null) {
      if (current is RenderViewportBase) {
        return current.axis;
      }
      if (current is RenderProxyBoxMixin) {
        current = current.child;
      } else if (current is RenderShiftedBox) {
        current = current.child;
      } else {
        return null;
      }
    }
    return null;
  }

  bool _supportsDryLayout(RenderBox box) {
    if (box is RenderFlexLayout || box is DryMeasurableBox) {
      return true;
    }
    if (box is RenderObjectWithLayoutCallbackMixin) {
      return false;
    }
    if (box is RenderParagraph &&
        !box.text.visitChildren(
          (s) =>
              !(s is PlaceholderSpan &&
                  s.alignment == PlaceholderAlignment.baseline),
        )) {
      return false;
    }
    var ok = true;
    box.visitChildren((child) {
      if (ok && child is RenderBox && !_supportsDryLayout(child)) {
        ok = false;
      }
    });
    return ok;
  }

  bool _supportsDryBaseline(RenderBox box) {
    if (box is DryMeasurableBox) {
      return true;
    }
    if (box is RenderParagraph && box.firstChild != null) {
      return false;
    }
    if (box is RenderFlexLayout ||
        box is RenderParagraph ||
        box is RenderEditable) {
      return true;
    }
    if (box is RenderProxyBoxMixin) {
      final inner = box.child;
      return inner == null || _supportsDryBaseline(inner);
    }
    if (box is RenderShiftedBox) {
      final inner = box.child;
      return inner == null || _supportsDryBaseline(inner);
    }
    if (box is RenderFlex ||
        box is RenderWrap ||
        box is RenderStack ||
        box is RenderListBody) {
      var ok = true;
      box.visitChildren((child) {
        if (ok && child is RenderBox && !_supportsDryBaseline(child)) {
          ok = false;
        }
      });
      return ok;
    }
    return false;
  }

  int _handleMeasureCallback(
    ffi.Pointer<ffi.Void> _,
    int childIndex,
    ffi.Pointer<core.CLayoutWireInput> inputPtr,
    ffi.Pointer<ffi.Float> outW,
    ffi.Pointer<ffi.Float> outH,
  ) {
    try {
      if (childIndex < 0 || childIndex >= _indexedChildren.length) {
        outW.value = 0;
        outH.value = 0;
        return 0;
      }
      final child = _indexedChildren[childIndex];
      final nestedFlex = _findDirectOrWrappedFlex(child);
      if (nestedFlex != null) {
        final measured = nestedFlex._solveWithNativeInput(inputPtr);
        outW.value = measured.width;
        outH.value = measured.height;
        return 0;
      }

      final input = inputPtr.ref;
      final probe = _constraintsFromWireInput(child, input);
      final Size measured;
      if (_isPerformingWetLayout) {
        child.layout(probe, parentUsesSize: true);
        measured = child.size;
      } else if (_supportsDryLayout(child)) {
        measured = child.getDryLayout(probe);
      } else {
        measured = probe.smallest;
      }
      outW.value = measured.width.isFinite ? math.max(0, measured.width) : 0;
      outH.value = measured.height.isFinite ? math.max(0, measured.height) : 0;
      return 0;
    } on Exception {
      outW.value = 0;
      outH.value = 0;
      return 0;
    }
  }

  int _handleBaselineCallback(
    ffi.Pointer<ffi.Void> _,
    int childIndex,
    double width,
    double height,
    ffi.Pointer<ffi.Float> outBaseline,
  ) {
    try {
      if (childIndex < 0 || childIndex >= _indexedChildren.length) {
        outBaseline.value = double.infinity;
        return 0;
      }
      final child = _indexedChildren[childIndex];
      final tight = BoxConstraints.tight(
        Size(
          width.isFinite ? math.max(0, width) : 0,
          height.isFinite ? math.max(0, height) : 0,
        ),
      );
      final double? baseline;
      final nestedFlex = _findDirectOrWrappedFlex(child);
      if (nestedFlex != null) {
        baseline = nestedFlex.getDryBaseline(tight, TextBaseline.alphabetic);
      } else if (_supportsDryBaseline(child)) {
        baseline = child.getDryBaseline(tight, TextBaseline.alphabetic);
      } else if (_isPerformingWetLayout) {
        child.layout(tight, parentUsesSize: true);
        baseline = child.getDistanceToBaseline(
          TextBaseline.alphabetic,
          onlyReal: true,
        );
      } else {
        baseline = null;
      }
      if (baseline == null || !baseline.isFinite) {
        outBaseline.value = double.infinity;
        return 0;
      }
      outBaseline.value = baseline;
      return 0;
    } on Exception {
      outBaseline.value = double.infinity;
      return 0;
    }
  }

  BoxConstraints _constraintsFromWireInput(
    RenderBox child,
    core.CLayoutWireInput input,
  ) {
    final minW = input.minW.isFinite && input.minW > 0 ? input.minW : 0.0;
    final minH = input.minH.isFinite && input.minH > 0 ? input.minH : 0.0;
    final canIntrinsics = _supportsDryLayout(child);

    final double resolvedMinW;
    double resolvedMaxW;
    if (!input.knownW.isNaN && input.knownW >= 0) {
      resolvedMinW = input.knownW;
      resolvedMaxW = input.knownW;
    } else if (input.availWKind == _availDefinite) {
      resolvedMinW = minW;
      resolvedMaxW = input.availW.isFinite
          ? math.max(minW, input.availW)
          : double.infinity;
    } else if (input.availWKind == _availMinContent && canIntrinsics) {
      final hHint = !input.knownH.isNaN && input.knownH >= 0
          ? input.knownH
          : (input.availHKind == _availDefinite && input.availH.isFinite
                ? math.max(0.0, input.availH)
                : double.infinity);
      final intrinsicW = child.getMinIntrinsicWidth(hHint);
      final targetW = intrinsicW.isFinite ? math.max(minW, intrinsicW) : minW;
      resolvedMinW = minW;
      resolvedMaxW = targetW;
    } else if (input.availWKind == _availMinContent) {
      resolvedMinW = minW;
      resolvedMaxW = minW;
    } else {
      resolvedMinW = minW;
      resolvedMaxW = double.infinity;
    }

    final double resolvedMinH;
    double resolvedMaxH;
    if (!input.knownH.isNaN && input.knownH >= 0) {
      resolvedMinH = input.knownH;
      resolvedMaxH = input.knownH;
    } else if (input.availHKind == _availDefinite) {
      resolvedMinH = minH;
      resolvedMaxH = input.availH.isFinite
          ? math.max(minH, input.availH)
          : double.infinity;
    } else if (input.availHKind == _availMinContent && canIntrinsics) {
      final wHint = resolvedMaxW;
      final intrinsicH = child.getMinIntrinsicHeight(wHint);
      final targetH = intrinsicH.isFinite ? math.max(minH, intrinsicH) : minH;
      resolvedMinH = minH;
      resolvedMaxH = targetH;
    } else if (input.availHKind == _availMinContent) {
      resolvedMinH = minH;
      resolvedMaxH = minH;
    } else {
      resolvedMinH = minH;
      resolvedMaxH = double.infinity;
    }

    final vpAxis = _findViewportAxis(child);
    if (vpAxis == Axis.horizontal && !resolvedMaxW.isFinite) {
      resolvedMaxW = resolvedMinW;
    } else if (vpAxis == Axis.vertical && !resolvedMaxH.isFinite) {
      resolvedMaxH = resolvedMinH;
    }

    return BoxConstraints(
      minWidth: resolvedMinW,
      maxWidth: resolvedMaxW,
      minHeight: resolvedMinH,
      maxHeight: resolvedMaxH,
    );
  }

  /// Executes `c_aether_layout_solve(runMode: 1)` directly using Taffy's exact
  /// [core.CLayoutWireInput] when a parent [RenderFlexLayout] measures this
  /// nested flex container.
  Size _solveWithNativeInput(ffi.Pointer<core.CLayoutWireInput> parentInput) {
    if (_activeViewportPtr == 0) {
      return Size.zero;
    }
    final savedChildren = _indexedChildren;
    final childrenList = _collectChildrenList();
    _indexedChildren = childrenList;
    final outLen = _headerLen + _recordLen * childrenList.length;
    final localInput = pkg_ffi.calloc<core.CLayoutWireInput>();
    final outFloats = pkg_ffi.calloc<ffi.Float>(outLen);
    try {
      final src = parentInput.ref;
      localInput.ref
        ..runMode = _runComputeSize
        ..knownW = src.knownW
        ..knownH = src.knownH
        ..availWKind = src.availWKind
        ..availW = src.availW
        ..availHKind = src.availHKind
        ..availH = src.availH
        ..parentW = src.parentW
        ..parentH = src.parentH
        ..minW = src.minW
        ..minH = src.minH
        ..sizingMode = src.sizingMode;
      final rc = core.c_aether_layout_solve(
        _activeViewportPtr,
        _activeContainerHandle,
        localInput,
        ffi.nullptr,
        _measureCallable.nativeFunction,
        _baselineCallable.nativeFunction,
        outFloats,
        outLen,
      );
      if (rc < 0) {
        return Size.zero;
      }
      final header = outFloats.asTypedList(_headerLen);
      final w = header[0].isFinite ? math.max(0.0, header[0]) : 0.0;
      final h = header[1].isFinite ? math.max(0.0, header[1]) : 0.0;
      _lastFirstBaseline = header[6];
      return Size(w, h);
    } finally {
      _indexedChildren = savedChildren;
      pkg_ffi.calloc.free(localInput);
      pkg_ffi.calloc.free(outFloats);
    }
  }

  void _populateWireInputFromConstraints(
    core.CLayoutWireInput wire,
    BoxConstraints c, {
    required int runMode,
  }) {
    final tightW = c.hasTightWidth && c.maxWidth.isFinite;
    final tightH = c.hasTightHeight && c.maxHeight.isFinite;
    wire
      ..runMode = runMode
      ..knownW = tightW ? c.maxWidth : double.nan
      ..knownH = tightH ? c.maxHeight : double.nan
      ..availWKind = c.hasBoundedWidth ? _availDefinite : _availMaxContent
      ..availW = c.hasBoundedWidth ? c.maxWidth : 0.0
      ..availHKind = c.hasBoundedHeight ? _availDefinite : _availMaxContent
      ..availH = c.hasBoundedHeight ? c.maxHeight : 0.0
      ..parentW = _parentContentWidth.isFinite
          ? _parentContentWidth
          : (c.hasBoundedWidth ? c.maxWidth : double.nan)
      ..parentH = _parentContentHeight.isFinite
          ? _parentContentHeight
          : (c.hasBoundedHeight ? c.maxHeight : double.nan)
      ..minW = c.minWidth.isFinite && c.minWidth > 0 ? c.minWidth : 0.0
      ..minH = c.minHeight.isFinite && c.minHeight > 0 ? c.minHeight : 0.0
      ..sizingMode = _sizingInherent;
  }

  @override
  Size computeDryLayout(covariant BoxConstraints constraints) {
    if (_activeViewportPtr == 0) {
      return constraints.smallest;
    }
    final solveConstraints = _scrollportConstraints ?? constraints;
    final savedChildren = _indexedChildren;
    final childrenList = _collectChildrenList();
    _indexedChildren = childrenList;
    final outLen = _headerLen + _recordLen * childrenList.length;
    final inputPtr = pkg_ffi.calloc<core.CLayoutWireInput>();
    final outFloats = pkg_ffi.calloc<ffi.Float>(outLen);
    try {
      _populateWireInputFromConstraints(
        inputPtr.ref,
        solveConstraints,
        runMode: _runComputeSize,
      );
      final rc = core.c_aether_layout_solve(
        _activeViewportPtr,
        _activeContainerHandle,
        inputPtr,
        ffi.nullptr,
        _measureCallable.nativeFunction,
        _baselineCallable.nativeFunction,
        outFloats,
        outLen,
      );
      if (rc < 0) {
        return constraints.smallest;
      }
      final header = outFloats.asTypedList(_headerLen);
      final w = header[0].isFinite ? math.max(0.0, header[0]) : 0.0;
      final h = header[1].isFinite ? math.max(0.0, header[1]) : 0.0;
      return constraints.constrain(Size(w, h));
    } finally {
      _indexedChildren = savedChildren;
      pkg_ffi.calloc.free(inputPtr);
      pkg_ffi.calloc.free(outFloats);
    }
  }

  @override
  double? computeDryBaseline(
    covariant BoxConstraints constraints,
    TextBaseline baseline,
  ) {
    if (_activeViewportPtr == 0) {
      return null;
    }
    final solveConstraints = _scrollportConstraints ?? constraints;
    final savedChildren = _indexedChildren;
    final childrenList = _collectChildrenList();
    _indexedChildren = childrenList;
    final outLen = _headerLen + _recordLen * childrenList.length;
    final inputPtr = pkg_ffi.calloc<core.CLayoutWireInput>();
    final outFloats = pkg_ffi.calloc<ffi.Float>(outLen);
    try {
      _populateWireInputFromConstraints(
        inputPtr.ref,
        solveConstraints,
        runMode: _runComputeSize,
      );
      final rc = core.c_aether_layout_solve(
        _activeViewportPtr,
        _activeContainerHandle,
        inputPtr,
        ffi.nullptr,
        _measureCallable.nativeFunction,
        _baselineCallable.nativeFunction,
        outFloats,
        outLen,
      );
      if (rc < 0) {
        return null;
      }
      final b = outFloats.asTypedList(_headerLen)[6];
      return b.isFinite ? b : null;
    } finally {
      _indexedChildren = savedChildren;
      pkg_ffi.calloc.free(inputPtr);
      pkg_ffi.calloc.free(outFloats);
    }
  }

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      _lastFirstBaseline.isFinite ? _lastFirstBaseline : null;

  @override
  void performLayout() {
    final childrenList = _collectChildrenList();
    if (_activeViewportPtr == 0) {
      for (final child in childrenList) {
        child.layout(const BoxConstraints.tightFor(width: 0, height: 0));
        (child.parentData! as FlexLayoutParentData)
          ..offset = Offset.zero
          ..isExcluded = true;
      }
      size = constraints.smallest;
      return;
    }

    final solveConstraints = _scrollportConstraints ?? constraints;
    final savedWet = _isPerformingWetLayout;
    _isPerformingWetLayout = true;
    _indexedChildren = childrenList;
    // Allow extra headroom in case Taffy reports more records than mounted
    // widgets (or fewer when dynamic children change mid-frame).
    final recordCap = math.max(childrenList.length + 8, 16);
    final outLen = _headerLen + _recordLen * recordCap;
    final inputPtr = pkg_ffi.calloc<core.CLayoutWireInput>();
    final outFloats = pkg_ffi.calloc<ffi.Float>(outLen);
    try {
      _populateWireInputFromConstraints(
        inputPtr.ref,
        solveConstraints,
        runMode: _runPerformLayout,
      );
      var solvedCount = core.c_aether_layout_solve(
        _activeViewportPtr,
        _activeContainerHandle,
        inputPtr,
        ffi.nullptr,
        _measureCallable.nativeFunction,
        _baselineCallable.nativeFunction,
        outFloats,
        outLen,
      );

      var activeOut = outFloats;
      var activeLen = outLen;
      ffi.Pointer<ffi.Float>? retryHeap;
      try {
        // ERR_BUFFER_TOO_SMALL == -2.
        if (solvedCount == -2) {
          final bigCap = math.max(childrenList.length * 2 + 32, 64);
          activeLen = _headerLen + _recordLen * bigCap;
          retryHeap = pkg_ffi.calloc<ffi.Float>(activeLen);
          activeOut = retryHeap;
          solvedCount = core.c_aether_layout_solve(
            _activeViewportPtr,
            _activeContainerHandle,
            inputPtr,
            ffi.nullptr,
            _measureCallable.nativeFunction,
            _baselineCallable.nativeFunction,
            activeOut,
            activeLen,
          );
        }

        if (solvedCount < 0) {
          for (final child in childrenList) {
            child.layout(const BoxConstraints.tightFor(width: 0, height: 0));
            (child.parentData! as FlexLayoutParentData)
              ..offset = Offset.zero
              ..isExcluded = true;
          }
          _lastContentWidth = 0;
          _lastContentHeight = 0;
          _lastFirstBaseline = double.nan;
          size = constraints.smallest;
          return;
        }

        final buf = activeOut.asTypedList(
          math.min(activeLen, _headerLen + _recordLen * solvedCount),
        );
        final rawContainerW = buf[0].isFinite ? math.max(0.0, buf[0]) : 0.0;
        final rawContainerH = buf[1].isFinite ? math.max(0.0, buf[1]) : 0.0;
        _lastContentWidth = buf[4].isFinite ? math.max(0.0, buf[4]) : 0.0;
        _lastContentHeight = buf[5].isFinite ? math.max(0.0, buf[5]) : 0.0;
        _lastFirstBaseline = buf[6];

        var maxInflowRight = 0.0;
        var maxInflowBottom = 0.0;
        var minInflowLeft = 0.0;
        var hasInflowChild = false;

        for (var i = 0; i < childrenList.length; i++) {
          final child = childrenList[i];
          final parentData = child.parentData! as FlexLayoutParentData;
          final nestedFlex = _findDirectOrWrappedFlex(child);
          if (nestedFlex != null) {
            nestedFlex
              .._parentContentWidth = _lastContentWidth
              .._parentContentHeight = _lastContentHeight;
          }

          if (i >= solvedCount) {
            child.layout(const BoxConstraints.tightFor(width: 0, height: 0));
            parentData
              ..offset = Offset.zero
              ..recordFlags = aetherLayoutFlagExcluded
              ..isExcluded = true;
            continue;
          }

          final base = _headerLen + i * _recordLen;
          final x = buf[base].isFinite ? buf[base] : 0.0;
          final y = buf[base + 1].isFinite ? buf[base + 1] : 0.0;
          final w = buf[base + 2].isFinite ? math.max(0.0, buf[base + 2]) : 0.0;
          final h = buf[base + 3].isFinite ? math.max(0.0, buf[base + 3]) : 0.0;
          final flags = buf[base + 4].isFinite ? buf[base + 4].toInt() : 0;
          final excluded = (flags & aetherLayoutFlagExcluded) != 0;

          parentData.recordFlags = flags;

          if ((flags &
                  (aetherLayoutFlagExcluded | aetherLayoutFlagOutOfFlow)) ==
              0) {
            hasInflowChild = true;
            if (x + w > maxInflowRight) {
              maxInflowRight = x + w;
            }
            if (x < minInflowLeft) {
              minInflowLeft = x;
            }
            if (y + h > maxInflowBottom) {
              maxInflowBottom = y + h;
            }
          }

          if (excluded) {
            final retainExiting =
                parentData.hasLastNonExcludedBox &&
                (_activeIsNodeExiting?.call(parentData.nodeHandle) ?? false);
            if (retainExiting) {
              parentData.isExcluded = false;
              child.layout(
                BoxConstraints.tight(parentData.lastNonExcludedSize),
                parentUsesSize: true,
              );
              parentData.offset = parentData.lastNonExcludedOffset;
            } else {
              parentData.isExcluded = true;
              child.layout(const BoxConstraints.tightFor(width: 0, height: 0));
              parentData.offset = Offset.zero;
            }
          } else {
            final solvedSize = Size(w, h);
            final solvedOffset = Offset(x, y);
            parentData
              ..isExcluded = false
              ..hasLastNonExcludedBox = true
              ..lastNonExcludedSize = solvedSize
              ..lastNonExcludedOffset = solvedOffset;
            child.layout(
              BoxConstraints.tight(solvedSize),
              parentUsesSize: true,
            );
            parentData.offset = solvedOffset;
          }
        }

        var effectiveW = rawContainerW;
        var effectiveH = rawContainerH;
        if (_scrollAxis != null && hasInflowChild) {
          var leftInset = 0.0;
          var rightInset = 0.0;
          var bottomInset = 0.0;
          final insetsPtr = pkg_ffi.calloc<ffi.Float>(4);
          try {
            final cbW = _parentContentWidth.isFinite
                ? _parentContentWidth
                : (solveConstraints.hasBoundedWidth
                      ? solveConstraints.maxWidth
                      : double.nan);
            final insetRc = core.c_aether_layout_insets(
              _activeViewportPtr,
              _activeContainerHandle,
              cbW,
              insetsPtr,
            );
            if (insetRc >= 4) {
              final ins = insetsPtr.asTypedList(4);
              if (ins[0].isFinite && ins[0] > 0.0) {
                leftInset = ins[0];
              }
              if (ins[2].isFinite && ins[2] > 0.0) {
                rightInset = ins[2];
              }
              if (ins[3].isFinite && ins[3] > 0.0) {
                bottomInset = ins[3];
              }
            }
          } finally {
            pkg_ffi.calloc.free(insetsPtr);
          }
          if (_scrollAxis == Axis.horizontal) {
            effectiveW = math.max(rawContainerW, maxInflowRight + rightInset);
            // An RTL row overflows to the left of the scrollport (negative x):
            // grow the content leftwards and shift every child into it, so the
            // leading (right) edge rests at scroll offset 0 and the overflow is
            // scrollable toward the logical end.
            if (_activeTextDirection == TextDirection.rtl &&
                minInflowLeft < 0.0) {
              final shift = leftInset - minInflowLeft;
              effectiveW += shift;
              for (final child in childrenList) {
                final data = child.parentData! as FlexLayoutParentData;
                if (data.isExcluded) {
                  continue;
                }
                data.offset = data.offset.translate(shift, 0);
              }
            }
          } else {
            effectiveH = math.max(rawContainerH, maxInflowBottom + bottomInset);
          }
        }

        size = constraints.constrain(Size(effectiveW, effectiveH));
      } finally {
        if (retryHeap != null) {
          pkg_ffi.calloc.free(retryHeap);
        }
      }
    } finally {
      _isPerformingWetLayout = savedWet;
      _indexedChildren = const <RenderBox>[];
      pkg_ffi.calloc.free(inputPtr);
      pkg_ffi.calloc.free(outFloats);
    }
  }

  RenderBox? _findScrollportBox() {
    var cur = parent;
    while (cur != null) {
      if (cur is RenderAbstractViewport && cur is RenderBox) {
        return cur as RenderBox;
      }
      cur = cur.parent;
    }
    return null;
  }

  Offset _effectiveChildOffset(RenderBox child, FlexLayoutParentData data) {
    final rawBase = data.offset;
    final insets = data.stickyInsets;
    if (!data.isSticky ||
        insets == null ||
        !insets.hasAny ||
        !hasSize ||
        !child.hasSize ||
        !attached) {
      return rawBase;
    }
    // Taffy solves `PositionType::Sticky` as `Position::Relative`, so `rawBase`
    // already includes Taffy's static relative inset offset (`+left`/`-right`,
    // `+top`/`-bottom` against parent content dimensions). Recover the unshifted
    // flow origin before clamping against the scrollport!
    final relLeft = insets.resolveLeft(_lastContentWidth);
    final relRight = insets.resolveRight(_lastContentWidth);
    final taffyRelX = relLeft ?? (relRight != null ? -relRight : 0.0);
    final relTop = insets.resolveTop(_lastContentHeight);
    final relBottom = insets.resolveBottom(_lastContentHeight);
    final taffyRelY = relTop ?? (relBottom != null ? -relBottom : 0.0);
    final base = Offset(rawBase.dx - taffyRelX, rawBase.dy - taffyRelY);

    final scrollport = _findScrollportBox();
    if (scrollport == null || !scrollport.attached || !scrollport.hasSize) {
      return base;
    }
    final vpSize = scrollport.size;
    final containerOrigin = localToGlobal(Offset.zero, ancestor: scrollport);
    final childSize = child.size;

    var dx = 0.0;
    final leftInset = insets.resolveLeft(vpSize.width);
    final rightInset = insets.resolveRight(vpSize.width);
    if (leftInset != null && leftInset.isFinite) {
      final minInScrollport = leftInset;
      final staticLeft = containerOrigin.dx + base.dx;
      if (staticLeft < minInScrollport) {
        final maxPush = math.max(0.0, size.width - childSize.width - base.dx);
        dx = (minInScrollport - staticLeft).clamp(0.0, maxPush);
      }
    } else if (rightInset != null && rightInset.isFinite) {
      final maxRightInScrollport = vpSize.width - rightInset;
      final staticRight = containerOrigin.dx + base.dx + childSize.width;
      if (staticRight > maxRightInScrollport) {
        final minPull = -math.max(0.0, base.dx);
        dx = (maxRightInScrollport - staticRight).clamp(minPull, 0.0);
      }
    }

    var dy = 0.0;
    final topInset = insets.resolveTop(vpSize.height);
    final bottomInset = insets.resolveBottom(vpSize.height);
    if (topInset != null && topInset.isFinite) {
      final minTopInScrollport = topInset;
      final staticTop = containerOrigin.dy + base.dy;
      if (staticTop < minTopInScrollport) {
        final maxPush = math.max(0.0, size.height - childSize.height - base.dy);
        dy = (minTopInScrollport - staticTop).clamp(0.0, maxPush);
      }
    } else if (bottomInset != null && bottomInset.isFinite) {
      final maxBottomInScrollport = vpSize.height - bottomInset;
      final staticBottom = containerOrigin.dy + base.dy + childSize.height;
      if (staticBottom > maxBottomInScrollport) {
        final minPull = -math.max(0.0, base.dy);
        dy = (maxBottomInScrollport - staticBottom).clamp(minPull, 0.0);
      }
    }

    if (dx == 0.0 && dy == 0.0) {
      return base;
    }
    return Offset(base.dx + dx, base.dy + dy);
  }

  List<RenderBox> _paintOrderedIncludedChildren() {
    if (childCount == 0) {
      return const <RenderBox>[];
    }
    final included =
        <({RenderBox child, int zIndex, bool isSticky, int domOrder})>[];
    var needsSort = false;
    var index = 0;
    var current = firstChild;
    while (current != null) {
      final data = current.parentData! as FlexLayoutParentData;
      if (!data.isExcluded) {
        if (data.zIndex != 0 || data.isSticky) {
          needsSort = true;
        }
        included.add((
          child: current,
          zIndex: data.zIndex,
          isSticky: data.isSticky,
          domOrder: index,
        ));
      }
      index++;
      current = data.nextSibling;
    }
    if (needsSort && included.length > 1) {
      included.sort((a, b) {
        final cmp = a.zIndex.compareTo(b.zIndex);
        if (cmp != 0) {
          return cmp;
        }
        if (a.zIndex == 0 && a.isSticky != b.isSticky) {
          return (a.isSticky ? 1 : 0).compareTo(b.isSticky ? 1 : 0);
        }
        return a.domOrder.compareTo(b.domOrder);
      });
    }
    return <RenderBox>[for (final entry in included) entry.child];
  }

  @override
  void applyPaintTransform(RenderObject child, Matrix4 transform) {
    final data = child.parentData! as FlexLayoutParentData;
    final offset = child is RenderBox
        ? _effectiveChildOffset(child, data)
        : data.offset;
    transform.translateByDouble(offset.dx, offset.dy, 0.0, 1.0);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final ordered = _paintOrderedIncludedChildren();
    for (final child in ordered) {
      final data = child.parentData! as FlexLayoutParentData;
      context.paintChild(child, _effectiveChildOffset(child, data) + offset);
    }
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    final ordered = _paintOrderedIncludedChildren();
    for (var i = ordered.length - 1; i >= 0; i--) {
      final child = ordered[i];
      final data = child.parentData! as FlexLayoutParentData;
      final effOffset = _effectiveChildOffset(child, data);
      final isHit = result.addWithPaintOffset(
        offset: effOffset,
        position: position,
        hitTest: (result, transformed) =>
            child.hitTest(result, position: transformed),
      );
      if (isHit) {
        return true;
      }
    }
    return false;
  }

  @override
  void visitChildrenForSemantics(RenderObjectVisitor visitor) {
    var child = firstChild;
    while (child != null) {
      final data = child.parentData! as FlexLayoutParentData;
      if (!data.isExcluded) {
        visitor(child);
      }
      child = data.nextSibling;
    }
  }
}
