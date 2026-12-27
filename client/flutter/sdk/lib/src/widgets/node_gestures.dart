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

import 'dart:async' show scheduleMicrotask;
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../protocol/client_protocol.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import 'gesture_physics.dart';
import 'node_style.dart';
import 'transitions.dart';

/// Classifies a 2D swipe displacement `(dx, dy)` and velocity `(vx, vy)` (in
/// dp and dp/s) into `'left'`, `'right'`, `'up'`, `'down'`, or `null` when
/// below threshold, matching `NodeGestures.kt`.
String? classifyAetherSwipeDirection({
  required double dx,
  required double dy,
  required double vx,
  required double vy,
  double thresholdDp = 48.0,
}) {
  final dist = math.sqrt(dx * dx + dy * dy);
  final speed = math.sqrt(vx * vx + vy * vy);
  final effectiveMin = speed >= 300.0
      ? math.min(thresholdDp, 16.0)
      : thresholdDp;
  if (dist < effectiveMin) {
    return null;
  }
  if (dx.abs() >= dy.abs()) {
    return dx >= 0.0 ? 'right' : 'left';
  }
  return dy >= 0.0 ? 'down' : 'up';
}

/// Drop-target registration entry inside [DropZoneRegistry].
final class DropTargetEntry {
  /// Creates a drop target entry.
  DropTargetEntry({
    required this.slotKey,
    required this.contextGetter,
    required this.onEnter,
    required this.onOver,
    required this.onLeave,
    required this.onDrop,
  });

  /// Stable slot identifier for the drop zone node.
  final String slotKey;

  /// Returns the live [BuildContext] of the drop zone, or `null` if unmounted.
  final BuildContext? Function() contextGetter;

  /// Callback fired when a dragged node enters this drop zone.
  final void Function(Map<String, Object?> event) onEnter;

  /// Callback fired while a dragged node moves inside this drop zone.
  final void Function(Map<String, Object?> event) onOver;

  /// Callback fired when a dragged node leaves this drop zone without dropping.
  final void Function(Map<String, Object?> event) onLeave;

  /// Callback fired when a dragged node is released inside this drop zone.
  final void Function(Map<String, Object?> event) onDrop;
}

/// Per-viewport registry of active HTML5/Aether drop targets (`onDragEnter`,
/// `onDragOver`, `onDragLeave`, `onDrop`) hit-tested by `draggable` nodes.
final class DropZoneRegistry {
  final Map<String, DropTargetEntry> _targets = <String, DropTargetEntry>{};

  /// Registers or updates [entry].
  void register(DropTargetEntry entry) {
    _targets[entry.slotKey] = entry;
  }

  /// Unregisters [slotKey].
  void unregister(String slotKey) {
    _targets.remove(slotKey);
  }

  /// Finds the deepest/last-registered drop target containing [globalPosition],
  /// excluding [excludeSlotKey].
  ({DropTargetEntry entry, Offset localPosition})? hitTest(
    Offset globalPosition, {
    String? excludeSlotKey,
  }) {
    ({DropTargetEntry entry, Offset localPosition})? match;
    for (final entry in _targets.values) {
      if (entry.slotKey == excludeSlotKey) {
        continue;
      }
      final ctx = entry.contextGetter();
      if (ctx == null || !ctx.mounted) {
        continue;
      }
      final ro = ctx.findRenderObject();
      if (ro is! RenderBox || !ro.attached || !ro.hasSize) {
        continue;
      }
      final local = ro.globalToLocal(globalPosition);
      if ((Offset.zero & ro.size).contains(local)) {
        match = (entry: entry, localPosition: local);
      }
    }
    return match;
  }

  /// Clears all registered drop zones.
  void clear() => _targets.clear();
}

/// Wraps [child] with drag (`gesture.drag_x_key`, `gesture.drag_y_key`,
/// `draggable`, `onDragStart`, `onDragEnd`), drop-zone (`onDragEnter`,
/// `onDragOver`, `onDragLeave`, `onDrop`), swipe (`onSwipe`), and pan/pinch
/// (`onPan`, `onPinch`) recognizers when declared on [node].
Widget wrapWithNodeGestures({
  required UpbTree tree,
  required UpbNode node,
  required String slotKey,
  required StateStore stateStore,
  required DropZoneRegistry dropZones,
  required void Function(List<ClientAction> actions, Map<String, Object?> event)
  onFireActions,
  required Widget child,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node) || node.disabled(vp)) {
    return child;
  }

  final dragXKey = node.gestureDragXKey(vp);
  final dragYKey = node.gestureDragYKey(vp);
  final explicitDragAxis = node.gestureDragAxis(vp);
  final isDraggable = node.draggable(vp);
  final hasActions = (tree.renderFlags(node) & RenderFlags.hasActions) != 0;
  // Bounds, snap points, release spring and pinch / rotation keys (§31).
  final physics = GesturePhysicsSpec.of(node, vp);

  if (dragXKey.isEmpty &&
      dragYKey.isEmpty &&
      !isDraggable &&
      !hasActions &&
      physics == null) {
    return child;
  }

  List<ClientAction> matching(Set<String> triggers) {
    if (!hasActions) {
      return const <ClientAction>[];
    }
    final count = node.actionsCount(vp);
    if (count <= 0) {
      return const <ClientAction>[];
    }
    final out = <ClientAction>[];
    for (var i = 0; i < count; i++) {
      if (triggers.contains(node.actionsTrigger(vp, i))) {
        final bytes = tree.actionBytes(node, i);
        if (bytes != null && bytes.isNotEmpty) {
          final decoded = ClientAction.fromProtoBytes(bytes);
          if (decoded != null) {
            out.add(decoded);
          }
        }
      }
    }
    return out;
  }

  final dragStartActions = matching(const <String>{'onDragStart', 'dragstart'});
  final dragEndActions = matching(const <String>{'onDragEnd', 'dragend'});
  final swipeActions = matching(const <String>{
    'onSwipe',
    'onSwipeLeft',
    'onSwipeRight',
    'onSwipeUp',
    'onSwipeDown',
    'swipe',
  });
  final panActions = matching(const <String>{'onPan', 'pan'});
  final pinchActions = matching(const <String>{'onPinch', 'pinch'});
  // Once per gesture, when the fingers lift (§31.4).
  final pinchEndActions = matching(const <String>{'onPinchEnd'});
  final rotateEndActions = matching(const <String>{'onRotateEnd'});
  final dragEnterActions = matching(const <String>{'onDragEnter', 'dragenter'});
  final dragOverActions = matching(const <String>{'onDragOver', 'dragover'});
  final dragLeaveActions = matching(const <String>{'onDragLeave', 'dragleave'});
  final dropActions = matching(const <String>{'onDrop', 'drop'});

  final isDropZone =
      dragEnterActions.isNotEmpty ||
      dragOverActions.isNotEmpty ||
      dragLeaveActions.isNotEmpty ||
      dropActions.isNotEmpty;
  final needsPointerGesture =
      dragXKey.isNotEmpty ||
      dragYKey.isNotEmpty ||
      isDraggable ||
      dragStartActions.isNotEmpty ||
      dragEndActions.isNotEmpty ||
      swipeActions.isNotEmpty ||
      panActions.isNotEmpty ||
      pinchActions.isNotEmpty ||
      pinchEndActions.isNotEmpty ||
      rotateEndActions.isNotEmpty ||
      (physics?.hasPinchOrRotation ?? false);

  if (!isDropZone && !needsPointerGesture) {
    return child;
  }

  var swipeThresholdDp = 48.0;
  final rawAttrThresh = node.dataAttributes(vp, 'swipe-threshold-px');
  final rawPropThresh = node.componentProps(vp, 'swipe-threshold-px');
  final parsedThresh = double.tryParse(
    rawAttrThresh.isNotEmpty ? rawAttrThresh : rawPropThresh,
  );
  if (parsedThresh != null && parsedThresh > 0.0) {
    swipeThresholdDp = parsedThresh;
  }
  final attrDragData = node.dataAttributes(vp, 'drag-data');
  final propDragData = node.componentProps(vp, 'drag-data');
  final renderedText = tree.renderedText(node);
  final dragData = attrDragData.isNotEmpty
      ? attrDragData
      : (propDragData.isNotEmpty
            ? propDragData
            : (renderedText.isNotEmpty ? renderedText : node.id(vp)));

  var resolvedDragAxis = explicitDragAxis;
  if (resolvedDragAxis == 0 &&
      swipeActions.isNotEmpty &&
      dragEndActions.isEmpty &&
      dragStartActions.isEmpty &&
      panActions.isEmpty &&
      !isDraggable) {
    final hasGeneric = swipeActions.any(
      (a) => a.trigger == 'onSwipe' || a.trigger == 'swipe',
    );
    final hasHoriz = swipeActions.any(
      (a) => a.trigger == 'onSwipeLeft' || a.trigger == 'onSwipeRight',
    );
    final hasVert = swipeActions.any(
      (a) => a.trigger == 'onSwipeUp' || a.trigger == 'onSwipeDown',
    );
    if (!hasGeneric && hasHoriz && !hasVert && dragYKey.isEmpty) {
      resolvedDragAxis = 1;
    } else if (!hasGeneric && hasVert && !hasHoriz && dragXKey.isEmpty) {
      resolvedDragAxis = 2;
    }
  }

  return _NodeGestureHost(
    slotKey: slotKey,
    dragData: dragData,
    dragXKey: dragXKey,
    dragYKey: dragYKey,
    dragAxis: resolvedDragAxis,
    physics: physics,
    isDraggable: isDraggable,
    swipeThresholdDp: swipeThresholdDp,
    stateStore: stateStore,
    dropZones: dropZones,
    dragStartActions: dragStartActions,
    dragEndActions: dragEndActions,
    swipeActions: swipeActions,
    panActions: panActions,
    pinchActions: pinchActions,
    pinchEndActions: pinchEndActions,
    rotateEndActions: rotateEndActions,
    dragEnterActions: dragEnterActions,
    dragOverActions: dragOverActions,
    dragLeaveActions: dragLeaveActions,
    dropActions: dropActions,
    onFireActions: onFireActions,
    child: child,
  );
}

final class _NodeGestureHost extends StatefulWidget {
  const _NodeGestureHost({
    required this.slotKey,
    required this.dragData,
    required this.dragXKey,
    required this.dragYKey,
    this.dragAxis = 0,
    this.physics,
    required this.isDraggable,
    required this.swipeThresholdDp,
    required this.stateStore,
    required this.dropZones,
    required this.dragStartActions,
    required this.dragEndActions,
    required this.swipeActions,
    required this.panActions,
    required this.pinchActions,
    this.pinchEndActions = const <ClientAction>[],
    this.rotateEndActions = const <ClientAction>[],
    required this.dragEnterActions,
    required this.dragOverActions,
    required this.dragLeaveActions,
    required this.dropActions,
    required this.onFireActions,
    required this.child,
  });

  final String slotKey;
  final String dragData;
  final String dragXKey;
  final String dragYKey;
  final int dragAxis;
  final GesturePhysicsSpec? physics;
  final bool isDraggable;
  final double swipeThresholdDp;
  final StateStore stateStore;
  final DropZoneRegistry dropZones;
  final List<ClientAction> dragStartActions;
  final List<ClientAction> dragEndActions;
  final List<ClientAction> swipeActions;
  final List<ClientAction> panActions;
  final List<ClientAction> pinchActions;
  final List<ClientAction> pinchEndActions;
  final List<ClientAction> rotateEndActions;
  final List<ClientAction> dragEnterActions;
  final List<ClientAction> dragOverActions;
  final List<ClientAction> dragLeaveActions;
  final List<ClientAction> dropActions;
  final void Function(List<ClientAction> actions, Map<String, Object?> event)
  onFireActions;
  final Widget child;

  @override
  State<_NodeGestureHost> createState() => _NodeGestureHostState();
}

final class _NodeGestureHostState extends State<_NodeGestureHost>
    with SingleTickerProviderStateMixin {
  double _cumDx = 0.0;
  double _cumDy = 0.0;
  // Gesture physics (§31): the unbounded drag value, the pinch / rotation
  // start values, the release spring in flight and the snap index it chose.
  double _rawDx = 0.0;
  double _rawDy = 0.0;
  double? _pinchStartScale;
  double _pinchStartRotation = 0.0;
  // Whether this gesture had two fingers down, and its last focal point.
  bool _pinched = false;
  final Set<int> _downPointers = <int>{};
  Offset _pinchFocal = Offset.zero;
  // The node's laid-out size at drag start: the rubber band's dimension.
  Size _dragSize = Size.zero;
  Ticker? _releaseTicker;
  List<(String, double, double, double, int)> _releasePlans = const [];
  SpringParams? _releaseSpring;
  int _snapIndex = -1;
  Offset _startGlobal = Offset.zero;
  Offset _lastGlobal = Offset.zero;
  int _lastMoveEpochMs = 0;
  DropTargetEntry? _hoveredDropTarget;

  bool get _isDropZone =>
      widget.dragEnterActions.isNotEmpty ||
      widget.dragOverActions.isNotEmpty ||
      widget.dragLeaveActions.isNotEmpty ||
      widget.dropActions.isNotEmpty;

  @override
  void initState() {
    super.initState();
    _syncDropZoneRegistration();
  }

  @override
  void didUpdateWidget(covariant _NodeGestureHost oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.slotKey != widget.slotKey ||
        !identical(oldWidget.dropZones, widget.dropZones)) {
      oldWidget.dropZones.unregister(oldWidget.slotKey);
    }
    _syncDropZoneRegistration();
  }

  void _syncDropZoneRegistration() {
    if (!_isDropZone) {
      widget.dropZones.unregister(widget.slotKey);
      return;
    }
    widget.dropZones.register(
      DropTargetEntry(
        slotKey: widget.slotKey,
        contextGetter: () => mounted ? context : null,
        onEnter: (ev) {
          if (mounted && widget.dragEnterActions.isNotEmpty) {
            widget.onFireActions(widget.dragEnterActions, ev);
          }
        },
        onOver: (ev) {
          if (mounted && widget.dragOverActions.isNotEmpty) {
            widget.onFireActions(widget.dragOverActions, ev);
          }
        },
        onLeave: (ev) {
          if (mounted && widget.dragLeaveActions.isNotEmpty) {
            widget.onFireActions(widget.dragLeaveActions, ev);
          }
        },
        onDrop: (ev) {
          if (mounted && widget.dropActions.isNotEmpty) {
            widget.onFireActions(widget.dropActions, ev);
          }
        },
      ),
    );
  }

  @override
  void dispose() {
    _releaseTicker?.dispose();
    widget.dropZones.unregister(widget.slotKey);
    super.dispose();
  }

  bool get _apple => SpringMath.isApple(defaultTargetPlatform);

  double _readNumber(String key, double fallback) {
    if (key.isEmpty) {
      return fallback;
    }
    final store = widget.stateStore;
    final raw = store.getString(
      StateWriteGate.controlReadKey(key: key, isTrusted: store.isRouteTrusted),
    );
    final v = double.tryParse(raw ?? '');
    return v != null && v.isFinite ? v : fallback;
  }

  void _writeNumber(String key, double value, {int decimals = 1}) {
    if (key.isEmpty) {
      return;
    }
    widget.stateStore.writeGated(
      key: key,
      value: _fmtNum(double.parse(value.toStringAsFixed(decimals))),
      source: StateWriteSource.layoutCommand,
      isTrusted: widget.stateStore.isRouteTrusted,
    );
  }

  /// A new touch catches a release spring in flight; the drag starts from the
  /// keys' current values.
  void _beginPhysicsDrag() {
    _releaseTicker?.stop();
    _dragSize = context.size ?? Size.zero;
    _snapIndex = -1;
    _rawDx = _readNumber(widget.dragXKey, 0);
    _rawDy = _readNumber(widget.dragYKey, 0);
    _cumDx = _rawDx;
    _cumDy = _rawDy;
  }

  /// Moves a physics drag by a delta, within its bounds (§31.2).
  void _movePhysicsDrag(Offset delta) {
    final spec = widget.physics!;
    _rawDx += delta.dx;
    _rawDy += delta.dy;
    _cumDx = GesturePhysics.applyBounds(
      _rawDx,
      min: spec.minX,
      max: spec.maxX,
      behavior: spec.behavior,
      coefficient: spec.coefficient,
      apple: _apple,
      dimension: _dragSize.width,
    );
    _cumDy = GesturePhysics.applyBounds(
      _rawDy,
      min: spec.minY,
      max: spec.maxY,
      behavior: spec.behavior,
      coefficient: spec.coefficient,
      apple: _apple,
      dimension: _dragSize.height,
    );
  }

  /// Release (§31.3): each keyed axis springs from its released value and
  /// velocity to the snap point nearest its projection, or back inside its
  /// bounds. The snap index is written at once, the values every frame.
  void _settle(double vx, double vy) {
    final spec = widget.physics;
    if (spec == null || !spec.settlesOnRelease) {
      return;
    }
    final apple = _apple;
    final plans = <(String, double, double, double, int)>[];
    var snapIndex = -1;
    final spring = spec.releaseParams(apple: apple);
    // Fraction snap points resolve against the size measured at drag start
    // (§31.3).
    final snapX = spec.resolvedSnapX(_dragSize.width);
    final snapY = spec.resolvedSnapY(_dragSize.height);
    void axis(
      String key,
      double from,
      double v,
      List<double> points,
      double? lo,
      double? hi, {
      required bool isX,
    }) {
      if (key.isEmpty) {
        return;
      }
      final t = GesturePhysics.releaseTarget(
        from,
        v,
        points,
        min: lo,
        max: hi,
        apple: apple,
      );
      if (t == null) {
        return;
      }
      final (to, index) = t;
      if (index >= 0 && (snapIndex < 0 || isX || snapX.isEmpty)) {
        snapIndex = index;
      }
      final travel = to - from;
      final v0 = travel.abs() > 1e-6 ? v / travel : 0.0;
      plans.add((key, from, to, v0, SpringMath.settleMs(spring, v0)));
    }

    axis(widget.dragXKey, _cumDx, vx, snapX, spec.minX, spec.maxX, isX: true);
    axis(widget.dragYKey, _cumDy, vy, snapY, spec.minY, spec.maxY, isX: false);
    _snapIndex = snapIndex;
    if (snapIndex >= 0 && spec.snapIndexKey.isNotEmpty) {
      widget.stateStore.writeGated(
        key: spec.snapIndexKey,
        value: '$snapIndex',
        source: StateWriteSource.layoutCommand,
        isTrusted: widget.stateStore.isRouteTrusted,
      );
    }
    if (plans.isEmpty) {
      return;
    }
    final reduceMotion =
        MediaQuery.maybeOf(context)?.disableAnimations ?? false;
    if (reduceMotion) {
      for (final (key, _, to, _, _) in plans) {
        _writeNumber(key, to);
      }
      return;
    }
    _releasePlans = plans;
    _releaseSpring = spring;
    final ticker = _releaseTicker ??= createTicker(_onReleaseTick);
    ticker.stop();
    ticker.start();
  }

  void _onReleaseTick(Duration elapsed) {
    final spring = _releaseSpring;
    if (spring == null) {
      _releaseTicker?.stop();
      return;
    }
    final ms = elapsed.inMicroseconds / 1000.0;
    var done = true;
    final scaleKey = widget.physics?.scaleKey ?? '';
    for (final (key, from, to, v0, settle) in _releasePlans) {
      final travel = to - from;
      final decimals = key == scaleKey ? 3 : 1;
      if (travel.abs() <= 1e-6 || ms >= settle) {
        _writeNumber(key, to, decimals: decimals);
      } else {
        done = false;
        final (x, _) = SpringMath.state(spring, v0, ms / 1000);
        _writeNumber(key, from + travel * x, decimals: decimals);
      }
    }
    if (done) {
      _releaseTicker?.stop();
    }
  }

  void _writePinch(ScaleUpdateDetails details) {
    if (details.pointerCount < 2) {
      return;
    }
    _pinched = true;
    _pinchFocal = details.localFocalPoint;
    final spec = widget.physics;
    if (spec == null || !spec.hasPinchOrRotation) {
      return;
    }
    final startScale = _pinchStartScale ??= _readNumber(spec.scaleKey, 1);
    if (spec.scaleKey.isNotEmpty) {
      _writeNumber(
        spec.scaleKey,
        GesturePhysics.boundedScale(
          startScale,
          details.scale,
          min: spec.minScale,
          max: spec.maxScale,
          behavior: spec.transformBehavior,
        ),
        decimals: 3,
      );
    }
    if (spec.rotationKey.isNotEmpty) {
      _writeNumber(
        spec.rotationKey,
        GesturePhysics.boundedRotation(
          _pinchStartRotation,
          details.rotation * 180 / math.pi,
          min: spec.minRotation,
          max: spec.maxRotation,
          behavior: spec.transformBehavior,
        ),
      );
    }
  }

  /// A pointer lifted or was cancelled. When it was the last one down and a
  /// pinch ran, the pinch finishes once the scale recognizer has handled the
  /// same event (its release runs first, as before).
  void _pointerLifted(PointerEvent event) {
    _downPointers.remove(event.pointer);
    if (_downPointers.isEmpty && _pinched) {
      scheduleMicrotask(() {
        if (mounted && _downPointers.isEmpty) {
          _finishPinch();
        }
      });
    }
  }

  /// The last pointer lifted (§31.4): a scale or rotation past its limit
  /// springs back on the release spring (alongside any drag release), then
  /// `onPinchEnd` and `onRotateEnd` run once each, in that order, with the
  /// settled values and the last two-finger focal point.
  void _finishPinch() {
    if (!_pinched) {
      return;
    }
    _pinched = false;
    final spec = widget.physics ?? const GesturePhysicsSpec();
    final apple = _apple;
    final spring = spec.releaseParams(apple: apple);
    final plans = <(String, double, double, double, int)>[];
    double settle(String key, double fallback, double? lo, double? hi) {
      final from = _readNumber(key, fallback);
      final to = key.isEmpty
          ? null
          : GesturePhysics.transformSettleTarget(from, min: lo, max: hi);
      if (to == null) {
        return from;
      }
      plans.add((key, from, to, 0.0, SpringMath.settleMs(spring, 0.0)));
      return to;
    }

    final scale = settle(spec.scaleKey, 1, spec.minScale, spec.maxScale);
    final rotation = settle(
      spec.rotationKey,
      0,
      spec.minRotation,
      spec.maxRotation,
    );
    if (plans.isNotEmpty) {
      final reduceMotion =
          MediaQuery.maybeOf(context)?.disableAnimations ?? false;
      if (reduceMotion) {
        for (final (key, _, to, _, _) in plans) {
          _writeNumber(key, to, decimals: key == spec.scaleKey ? 3 : 1);
        }
      } else {
        final running = _releaseTicker?.isActive ?? false;
        _releasePlans = running ? [..._releasePlans, ...plans] : plans;
        _releaseSpring = spring;
        final ticker = _releaseTicker ??= createTicker(_onReleaseTick);
        if (!running) {
          ticker.start();
        }
      }
    }
    final event = <String, Object?>{
      'scale': scale,
      'rotation': rotation,
      'focalX': _pinchFocal.dx.roundToDouble(),
      'focalY': _pinchFocal.dy.roundToDouble(),
    };
    if (widget.pinchEndActions.isNotEmpty) {
      widget.onFireActions(widget.pinchEndActions, <String, Object?>{
        'type': 'onPinchEnd',
        ...event,
      });
    }
    if (widget.rotateEndActions.isNotEmpty) {
      widget.onFireActions(widget.rotateEndActions, <String, Object?>{
        'type': 'onRotateEnd',
        ...event,
      });
    }
  }

  static String _fmtNum(double v) => cBridgeReadString(
    (ob, bc) => core.c_aether_js_number_to_string(v, ob, bc),
    core.c_aether_read_result_bytes,
  );

  void _writeDragStateKeys(double dx, double dy) {
    final isTrusted = widget.stateStore.isRouteTrusted;
    if (widget.dragXKey.isNotEmpty) {
      widget.stateStore.writeGated(
        key: widget.dragXKey,
        value: _fmtNum(dx),
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
    if (widget.dragYKey.isNotEmpty) {
      widget.stateStore.writeGated(
        key: widget.dragYKey,
        value: _fmtNum(dy),
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
  }

  Map<String, Object?> _buildDragEvent({
    required Offset globalPos,
    Offset? localInTarget,
  }) => <String, Object?>{
    'dragId': widget.slotKey,
    'data': widget.dragData,
    'x': (localInTarget ?? globalPos).dx,
    'y': (localInTarget ?? globalPos).dy,
    'globalX': globalPos.dx,
    'globalY': globalPos.dy,
    'deltaX': _cumDx,
    'deltaY': _cumDy,
  };

  @override
  Widget build(BuildContext context) {
    final usesScale =
        widget.pinchActions.isNotEmpty ||
        widget.pinchEndActions.isNotEmpty ||
        widget.rotateEndActions.isNotEmpty ||
        (widget.physics?.hasPinchOrRotation ?? false);
    final usesPan =
        !usesScale &&
        (widget.dragXKey.isNotEmpty ||
            widget.dragYKey.isNotEmpty ||
            widget.isDraggable ||
            widget.dragStartActions.isNotEmpty ||
            widget.dragEndActions.isNotEmpty ||
            widget.swipeActions.isNotEmpty ||
            widget.panActions.isNotEmpty);

    if (!usesScale && !usesPan) {
      return widget.child;
    }

    if (usesScale) {
      // The pointers down on the node: a pinch ends when the last one lifts
      // (§31.4), which the scale recognizer does not report when the finger
      // left behind by a two-finger pinch lifts without moving.
      return Listener(
        behavior: HitTestBehavior.translucent,
        onPointerDown: (event) => _downPointers.add(event.pointer),
        onPointerUp: _pointerLifted,
        onPointerCancel: _pointerLifted,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onScaleStart: (details) {
            _cumDx = 0.0;
            _cumDy = 0.0;
            final spec = widget.physics;
            // A restart while a finger is still down (two fingers became one)
            // keeps a pending pinch: it ends when the last pointer lifts.
            if (spec != null) {
              _beginPhysicsDrag();
              _pinchStartScale = null;
              _pinchStartRotation = _readNumber(spec.rotationKey, 0);
            }
            _startGlobal = details.focalPoint;
            _lastGlobal = details.focalPoint;
            _lastMoveEpochMs = DateTime.now().millisecondsSinceEpoch;
            if (widget.dragStartActions.isNotEmpty) {
              widget.onFireActions(
                widget.dragStartActions,
                _buildDragEvent(globalPos: details.focalPoint),
              );
            }
          },
          onScaleUpdate: (details) {
            if (widget.physics?.hasBounds ?? false) {
              _movePhysicsDrag(details.focalPointDelta);
            } else {
              _cumDx += details.focalPointDelta.dx;
              _cumDy += details.focalPointDelta.dy;
            }
            _writePinch(details);
            _lastGlobal = details.focalPoint;
            _lastMoveEpochMs = DateTime.now().millisecondsSinceEpoch;
            _writeDragStateKeys(_cumDx, _cumDy);
            if (widget.pinchActions.isNotEmpty &&
                (details.scale - 1.0).abs() > 1e-4) {
              widget.onFireActions(widget.pinchActions, <String, Object?>{
                'scale': details.scale,
                'rotation': details.rotation,
                'focalX': details.localFocalPoint.dx,
                'focalY': details.localFocalPoint.dy,
                'deltaX': details.focalPointDelta.dx,
                'deltaY': details.focalPointDelta.dy,
              });
            }
            if (widget.panActions.isNotEmpty) {
              widget.onFireActions(widget.panActions, <String, Object?>{
                'deltaX': details.focalPointDelta.dx,
                'deltaY': details.focalPointDelta.dy,
                'totalX': _cumDx,
                'totalY': _cumDy,
              });
            }
          },
          onScaleEnd: (details) {
            final vx = details.velocity.pixelsPerSecond.dx;
            final vy = details.velocity.pixelsPerSecond.dy;
            _finishGesture(vx: vx, vy: vy);
          },
          child: widget.child,
        ),
      );
    }

    void handleDragStart(DragStartDetails details) {
      final store = widget.stateStore;
      final isTrusted = store.isRouteTrusted;
      final initX = widget.dragXKey.isNotEmpty
          ? (double.tryParse(
                  store.getString(
                        StateWriteGate.controlReadKey(
                          key: widget.dragXKey,
                          isTrusted: isTrusted,
                        ),
                      ) ??
                      '',
                ) ??
                0.0)
          : 0.0;
      final initY = widget.dragYKey.isNotEmpty
          ? (double.tryParse(
                  store.getString(
                        StateWriteGate.controlReadKey(
                          key: widget.dragYKey,
                          isTrusted: isTrusted,
                        ),
                      ) ??
                      '',
                ) ??
                0.0)
          : 0.0;
      _cumDx = initX;
      _cumDy = initY;
      if (widget.physics != null) {
        _beginPhysicsDrag();
      }
      _startGlobal = details.globalPosition;
      _lastGlobal = details.globalPosition;
      _lastMoveEpochMs = DateTime.now().millisecondsSinceEpoch;
      _hoveredDropTarget = null;
      if (widget.dragStartActions.isNotEmpty) {
        widget.onFireActions(
          widget.dragStartActions,
          _buildDragEvent(globalPos: details.globalPosition),
        );
      }
    }

    void handleDragUpdate(DragUpdateDetails details) {
      final dx = widget.dragAxis == 2 ? 0.0 : details.delta.dx;
      final dy = widget.dragAxis == 1 ? 0.0 : details.delta.dy;
      if (widget.physics?.hasBounds ?? false) {
        _movePhysicsDrag(Offset(dx, dy));
      } else {
        _cumDx += dx;
        _cumDy += dy;
      }
      _lastGlobal = details.globalPosition;
      _lastMoveEpochMs = DateTime.now().millisecondsSinceEpoch;
      _writeDragStateKeys(_cumDx, _cumDy);

      if (widget.panActions.isNotEmpty) {
        widget.onFireActions(widget.panActions, <String, Object?>{
          'deltaX': dx,
          'deltaY': dy,
          'totalX': _cumDx,
          'totalY': _cumDy,
          'x': details.localPosition.dx,
          'y': details.localPosition.dy,
        });
      }

      if (widget.isDraggable) {
        final hit = widget.dropZones.hitTest(
          details.globalPosition,
          excludeSlotKey: widget.slotKey,
        );
        final nextTarget = hit?.entry;
        if (!identical(_hoveredDropTarget, nextTarget)) {
          _hoveredDropTarget?.onLeave(
            _buildDragEvent(globalPos: details.globalPosition),
          );
          _hoveredDropTarget = nextTarget;
          if (nextTarget != null) {
            nextTarget.onEnter(
              _buildDragEvent(
                globalPos: details.globalPosition,
                localInTarget: hit!.localPosition,
              ),
            );
          }
        } else if (nextTarget != null && hit != null) {
          nextTarget.onOver(
            _buildDragEvent(
              globalPos: details.globalPosition,
              localInTarget: hit.localPosition,
            ),
          );
        }
      }
    }

    void handleDragEnd(DragEndDetails details) {
      final nowMs = DateTime.now().millisecondsSinceEpoch;
      final isStale = (nowMs - _lastMoveEpochMs) > 100;
      final vx = (isStale || widget.dragAxis == 2)
          ? 0.0
          : details.velocity.pixelsPerSecond.dx;
      final vy = (isStale || widget.dragAxis == 1)
          ? 0.0
          : details.velocity.pixelsPerSecond.dy;
      _finishGesture(vx: vx, vy: vy);
    }

    void handleDragCancel() {
      if (_hoveredDropTarget != null) {
        _hoveredDropTarget!.onLeave(_buildDragEvent(globalPos: _lastGlobal));
        _hoveredDropTarget = null;
      }
    }

    if (widget.dragAxis == 1) {
      return GestureDetector(
        behavior: HitTestBehavior.opaque,
        onHorizontalDragStart: handleDragStart,
        onHorizontalDragUpdate: handleDragUpdate,
        onHorizontalDragEnd: handleDragEnd,
        onHorizontalDragCancel: handleDragCancel,
        child: widget.child,
      );
    }
    if (widget.dragAxis == 2) {
      return GestureDetector(
        behavior: HitTestBehavior.opaque,
        onVerticalDragStart: handleDragStart,
        onVerticalDragUpdate: handleDragUpdate,
        onVerticalDragEnd: handleDragEnd,
        onVerticalDragCancel: handleDragCancel,
        child: widget.child,
      );
    }
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onPanStart: handleDragStart,
      onPanUpdate: handleDragUpdate,
      onPanEnd: handleDragEnd,
      onPanCancel: handleDragCancel,
      child: widget.child,
    );
  }

  void _finishGesture({required double vx, required double vy}) {
    final totalDx = widget.dragAxis == 2
        ? 0.0
        : (_lastGlobal.dx - _startGlobal.dx);
    final totalDy = widget.dragAxis == 1
        ? 0.0
        : (_lastGlobal.dy - _startGlobal.dy);
    _pinchStartScale = null;
    _snapIndex = -1;
    _settle(vx, vy);
    final snap = _snapIndex >= 0
        ? <String, Object?>{'snapIndex': _snapIndex}
        : const <String, Object?>{};

    var dropped = false;
    if (widget.isDraggable) {
      final hit = widget.dropZones.hitTest(
        _lastGlobal,
        excludeSlotKey: widget.slotKey,
      );
      if (hit != null) {
        dropped = true;
        hit.entry.onDrop(
          _buildDragEvent(
            globalPos: _lastGlobal,
            localInTarget: hit.localPosition,
          ),
        );
      } else if (_hoveredDropTarget != null) {
        _hoveredDropTarget!.onLeave(_buildDragEvent(globalPos: _lastGlobal));
      }
      _hoveredDropTarget = null;
    }

    final swipeDirection = classifyAetherSwipeDirection(
      dx: totalDx,
      dy: totalDy,
      vx: vx,
      vy: vy,
      thresholdDp: widget.swipeThresholdDp,
    );
    if (widget.swipeActions.isNotEmpty && swipeDirection != null) {
      final matchingSwipe = widget.swipeActions.where((a) {
        return switch (a.trigger) {
          'onSwipeLeft' => swipeDirection == 'left',
          'onSwipeRight' => swipeDirection == 'right',
          'onSwipeUp' => swipeDirection == 'up',
          'onSwipeDown' => swipeDirection == 'down',
          _ => true,
        };
      }).toList();
      if (matchingSwipe.isNotEmpty) {
        widget.onFireActions(matchingSwipe, <String, Object?>{
          'direction': swipeDirection,
          'deltaX': totalDx,
          'deltaY': totalDy,
          'velocityX': vx,
          'velocityY': vy,
          ...snap,
        });
      }
    }

    if (widget.dragEndActions.isNotEmpty) {
      widget.onFireActions(widget.dragEndActions, <String, Object?>{
        ..._buildDragEvent(globalPos: _lastGlobal),
        'dropped': dropped,
        'direction': swipeDirection ?? '',
        'velocityX': vx,
        'velocityY': vy,
        ...snap,
      });
    }
  }
}
