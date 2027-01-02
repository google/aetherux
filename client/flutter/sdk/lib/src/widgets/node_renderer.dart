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
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart'
    show DefaultMaterialLocalizations, MaterialLocalizations, RefreshIndicator;
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../layout/flex_layout.dart';
import '../layout/lazy_scroll_planner.dart';
import '../mcp/mcp_app_host.dart';
import '../native_views/native_view_registry.dart';
import '../protocol/client_protocol.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import 'auth_offline_telemetry.dart';
import 'cached_image.dart';
import 'catalog_icon_data.dart';
import 'collapsing_header.dart';
import 'form_components.dart';
import 'html_renderer.dart';
import 'lazy_view.dart';
import 'lazy_view_loading.dart';
import 'media_playback.dart';
import 'node_accessibility.dart';
import 'node_gestures.dart';
import 'node_style.dart';
import 'range_slider_math.dart';
import 'runtime_controller.dart';
import 'scroll_primitives.dart';
import 'scroll_transition.dart';
import 'transitions.dart';
import 'visibility.dart';

/// Inherited scope providing the effective [TargetPlatform] for platform-adaptive
/// Material 3 (Android) vs. Cupertino (iOS/macOS) control rendering inside an
/// `AetherHost`.
final class PlatformScope extends InheritedWidget {
  /// Creates an [PlatformScope] exposing [platform].
  const PlatformScope({
    required this.platform,
    required super.child,
    super.key,
  });

  /// Effective target platform for Aether controls.
  final TargetPlatform platform;

  /// Returns the nearest [PlatformScope.platform] or
  /// [defaultTargetPlatform].
  static TargetPlatform of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<PlatformScope>()?.platform ??
      defaultTargetPlatform;

  @override
  bool updateShouldNotify(covariant PlatformScope oldWidget) =>
      oldWidget.platform != platform;
}

/// Returns `true` when [context] resolves to an Apple platform
/// ([TargetPlatform.iOS] or [TargetPlatform.macOS]) where Cupertino Human
/// Interface Guidelines controls are used instead of Material 3 controls.
bool isAetherCupertinoPlatform(BuildContext context) {
  final platform = PlatformScope.of(context);
  return platform == TargetPlatform.iOS || platform == TargetPlatform.macOS;
}

/// Builds an [FlexLayout] container for [containerHandle] whose child widgets
/// match `c_aether_layout_children` 1-to-1 in Taffy record order.
Widget buildAetherFlexContainer({
  required RuntimeController controller,
  required int containerHandle,
  required TextDirection textDirection,
  Axis? scrollAxis,
  ScrollportBox? scrollportBox,
  BoxConstraints? scrollportConstraints,
  void Function(int handle)? debugOnBuild,
}) {
  final vp = controller.viewportPtr;
  final entries =
      queryAetherLayoutChildren(vp, containerHandle) ??
      const <LayoutChildEntry>[];
  final children = <Widget>[
    for (final entry in entries)
      () {
        final childNode = UpbNode(entry.handle);
        final isSticky =
            vp != 0 &&
            PositionType.fromValue(childNode.layoutStylePosition(vp)) ==
                PositionType.sticky;
        final isHoistedFixedPlaceholder =
            vp != 0 &&
            entry.isExcluded &&
            !entry.isHoisted &&
            PositionType.fromValue(childNode.layoutStylePosition(vp)) ==
                PositionType.fixed &&
            !(childNode.hasHidden(vp) && childNode.hidden(vp)) &&
            CssDisplay.fromValue(childNode.layoutStyleDisplay(vp)) !=
                CssDisplay.noneVariant;
        return FlexLayoutChild(
          key: ValueKey<int>(entry.handle),
          nodeHandle: entry.handle,
          zIndex: _readChildZIndex(vp, entry.handle),
          isSticky: isSticky,
          stickyInsets: isSticky
              ? _readChildStickyInsets(vp, childNode, textDirection)
              : null,
          child: isHoistedFixedPlaceholder
              ? const SizedBox.shrink()
              : NodeWidget(
                  controller: controller,
                  handle: entry.handle,
                  debugOnBuild: debugOnBuild,
                ),
        );
      }(),
  ];
  return FlexLayout(
    viewportPtr: vp,
    containerHandle: containerHandle,
    invalidationListenable: controller.listenableForLayout(containerHandle),
    isNodeExiting: controller.isNodeExiting,
    scrollAxis: scrollAxis,
    scrollportBox: scrollportBox,
    scrollportConstraints: scrollportConstraints,
    textDirection: textDirection,
    children: children,
  );
}

int _readChildZIndex(int vp, int handle) {
  if (vp == 0 || handle < 0) {
    return 0;
  }
  final node = UpbNode(handle);
  return node.hasLayoutStyleZIndex(vp) ? node.layoutStyleZIndex(vp) : 0;
}

StickyInsets _readChildStickyInsets(
  int vp,
  UpbNode node,
  TextDirection textDirection,
) {
  (double?, double?) readEdge({
    required bool hasDp,
    required double Function() dp,
    required bool hasPct,
    required double Function() pct,
    required bool hasTok,
    required String Function() tok,
  }) {
    if (hasDp) {
      return (dp(), null);
    }
    if (hasPct) {
      return (null, pct());
    }
    if (hasTok) {
      final resolved = resolveAetherTokenDimensionDp(tok());
      if (resolved != null) {
        return (resolved, null);
      }
    }
    return (null, null);
  }

  final (topDp, topPct) = readEdge(
    hasDp: node.hasLayoutStyleInsetTopDp(vp),
    dp: () => node.layoutStyleInsetTopDp(vp),
    hasPct: node.hasLayoutStyleInsetTopPercentage(vp),
    pct: () => node.layoutStyleInsetTopPercentage(vp),
    hasTok: node.hasLayoutStyleInsetTopTokenKey(vp),
    tok: () => node.layoutStyleInsetTopTokenKey(vp),
  );
  final (bottomDp, bottomPct) = readEdge(
    hasDp: node.hasLayoutStyleInsetBottomDp(vp),
    dp: () => node.layoutStyleInsetBottomDp(vp),
    hasPct: node.hasLayoutStyleInsetBottomPercentage(vp),
    pct: () => node.layoutStyleInsetBottomPercentage(vp),
    hasTok: node.hasLayoutStyleInsetBottomTokenKey(vp),
    tok: () => node.layoutStyleInsetBottomTokenKey(vp),
  );
  final (physLeftDp, physLeftPct) = readEdge(
    hasDp: node.hasLayoutStyleInsetLeftDp(vp),
    dp: () => node.layoutStyleInsetLeftDp(vp),
    hasPct: node.hasLayoutStyleInsetLeftPercentage(vp),
    pct: () => node.layoutStyleInsetLeftPercentage(vp),
    hasTok: node.hasLayoutStyleInsetLeftTokenKey(vp),
    tok: () => node.layoutStyleInsetLeftTokenKey(vp),
  );
  final (physRightDp, physRightPct) = readEdge(
    hasDp: node.hasLayoutStyleInsetRightDp(vp),
    dp: () => node.layoutStyleInsetRightDp(vp),
    hasPct: node.hasLayoutStyleInsetRightPercentage(vp),
    pct: () => node.layoutStyleInsetRightPercentage(vp),
    hasTok: node.hasLayoutStyleInsetRightTokenKey(vp),
    tok: () => node.layoutStyleInsetRightTokenKey(vp),
  );
  final (startDp, startPct) = readEdge(
    hasDp: node.hasLayoutStyleInsetStartDp(vp),
    dp: () => node.layoutStyleInsetStartDp(vp),
    hasPct: node.hasLayoutStyleInsetStartPercentage(vp),
    pct: () => node.layoutStyleInsetStartPercentage(vp),
    hasTok: node.hasLayoutStyleInsetStartTokenKey(vp),
    tok: () => node.layoutStyleInsetStartTokenKey(vp),
  );
  final (endDp, endPct) = readEdge(
    hasDp: node.hasLayoutStyleInsetEndDp(vp),
    dp: () => node.layoutStyleInsetEndDp(vp),
    hasPct: node.hasLayoutStyleInsetEndPercentage(vp),
    pct: () => node.layoutStyleInsetEndPercentage(vp),
    hasTok: node.hasLayoutStyleInsetEndTokenKey(vp),
    tok: () => node.layoutStyleInsetEndTokenKey(vp),
  );

  final isRtl = textDirection == TextDirection.rtl;
  final leftDp = (isRtl ? endDp : startDp) ?? physLeftDp;
  final leftPct = (isRtl ? endPct : startPct) ?? physLeftPct;
  final rightDp = (isRtl ? startDp : endDp) ?? physRightDp;
  final rightPct = (isRtl ? startPct : endPct) ?? physRightPct;

  return StickyInsets(
    topDp: topDp,
    topPct: topPct,
    rightDp: rightDp,
    rightPct: rightPct,
    bottomDp: bottomDp,
    bottomPct: bottomPct,
    leftDp: leftDp,
    leftPct: leftPct,
  );
}

String? _routePathOf(UpbNode node, int vp) {
  final url = node.url(vp).trim();
  if (url.isNotEmpty) {
    return url;
  }
  for (final k in const <String>['path', 'route_path', 'pathAttr']) {
    final v = node.componentProps(vp, k).trim();
    if (v.isNotEmpty) {
      return v;
    }
  }
  return null;
}

void _collectRouterRoutes(
  UpbTree tree,
  UpbNode parent,
  int vp,
  List<UpbNode> out,
) {
  final count = tree.childCount(parent);
  for (var i = 0; i < count; i++) {
    final c = tree.childAt(parent, i);
    if (!tree.isValid(c)) {
      continue;
    }
    if (_routePathOf(c, vp) != null) {
      out.add(c);
    } else {
      _collectRouterRoutes(tree, c, vp, out);
    }
  }
}

bool _isRouteActive(
  UpbTree tree,
  UpbNode routeNode,
  int vp,
  RuntimeController controller,
) {
  var cur = tree.parentOf(routeNode);
  UpbNode? router;
  while (cur.isValid) {
    if (NodeType.fromValue(cur.type(vp)) == NodeType.router) {
      router = cur;
      break;
    }
    cur = tree.parentOf(cur);
  }
  if (router == null) {
    return true;
  }
  final routes = <UpbNode>[];
  _collectRouterRoutes(tree, router, vp, routes);
  if (routes.isEmpty) {
    return true;
  }
  var active =
      controller.stateStore.getString('sys.active_route')?.trim() ?? '';
  if (active.isEmpty) {
    for (final k in const <String>[
      'initialRoute',
      'initialPath',
      'initial-path',
    ]) {
      final v = router.componentProps(vp, k).trim();
      if (v.isNotEmpty) {
        active = v;
        break;
      }
    }
  }
  if (active.isEmpty) {
    active = '/home';
  }
  String clean(String p) => p.startsWith('/') ? p.substring(1) : p;
  final cleanActive = clean(active);
  UpbNode? selected;
  for (final r in routes) {
    final p = _routePathOf(r, vp);
    if (p != null && clean(p) == cleanActive) {
      selected = r;
      break;
    }
  }
  selected ??= routes.first;
  return selected.handle == routeNode.handle;
}

/// Surgical per-handle Flutter widget rendering a single `UpbNode` from Rust's
/// `UpbNodeTree` arena.
///
/// Subscribes exclusively to [RuntimeController.listenableForNode] for
/// [handle] (plus any direct control state key), so mutating a state key
/// rebuilds only the bound leaf handles without rebuilding sibling subtrees.
final class NodeWidget extends StatefulWidget {
  /// Creates a surgical node widget for arena [handle].
  const NodeWidget({
    required this.controller,
    required this.handle,
    this.renderOverlayContent = false,
    this.debugOnBuild,
    super.key,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// Arena handle in `UpbNodeTree`.
  final int handle;

  /// Whether this widget is rendering the modal surface of a `DIALOG` or
  /// `DRAWER` inside the top-level viewport overlay layer rather than its
  /// zero-sized in-flow placeholder slot.
  final bool renderOverlayContent;

  /// Optional test hook invoked whenever this handle's [State.build] executes.
  final void Function(int handle)? debugOnBuild;

  @override
  State<NodeWidget> createState() => _NodeWidgetState();
}

final class _NodeWidgetState extends State<NodeWidget> {
  Listenable? _nodeListenable;
  KeyCell? _boundKeyCell;
  String _boundKeyName = '';
  FocusNode? _watchedInputFocusNode;
  final List<GestureRecognizer> _ownedRecognizers = <GestureRecognizer>[];
  Timer? _inputDebounceTimer;
  bool _mountActionsFired = false;
  bool _isHovered = false;
  bool _isPressed = false;
  bool _isFocused = false;
  bool _hadAnimationWrapper = false;
  bool? _detailsOpenOverride;
  final GlobalKey _scrollBoundsRootKey = GlobalKey();
  List<ClientAction> _cachedUnmountActions = const <ClientAction>[];
  String _lastSlotKey = '';
  String _registeredScrollSlotKey = '';
  bool _wasScrollEndReached = false;
  double _lastEndReachedMaxExtent = 0.0;
  bool _wasLazyScroll = false;
  // Scroll-linked state (STATE_SEMANTICS.md §13): the last values written and
  // whether a frame-aligned write is pending.
  (double, double)? _lastScrollLink;
  bool _scrollLinkPending = false;
  Completer<void>? _refreshCompleter;
  final ScrollportBox _scrollportBox = ScrollportBox();

  @override
  void initState() {
    super.initState();
    _attachNodeListener();
    _syncControlCellSubscription();
  }

  @override
  void didUpdateWidget(covariant NodeWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller) ||
        oldWidget.handle != widget.handle) {
      _fireUnmountActionsIfNeeded(oldWidget.controller);
      _unregisterScrollSlotOn(oldWidget.controller);
      _detachNodeListener(oldWidget.controller, oldWidget.handle);
      _detachControlCell();
      _syncInputFocusListener(null);
      _mountActionsFired = false;
      _cachedUnmountActions = const <ClientAction>[];
      _lastSlotKey = '';
      _wasScrollEndReached = false;
      _lastEndReachedMaxExtent = 0.0;
      _wasLazyScroll = false;
      _isHovered = false;
      _isPressed = false;
      _isFocused = false;
      _hadAnimationWrapper = false;
      _detailsOpenOverride = null;
      if (_refreshCompleter != null && !_refreshCompleter!.isCompleted) {
        _refreshCompleter!.complete();
      }
      _refreshCompleter = null;
      _attachNodeListener();
    }
    _syncControlCellSubscription();
  }

  void _attachNodeListener() {
    final listenable = widget.controller.listenableForNode(widget.handle);
    _nodeListenable = listenable;
    listenable.addListener(_handlePulse);
  }

  void _detachNodeListener(RuntimeController ctrl, int handle) {
    _nodeListenable?.removeListener(_handlePulse);
    _nodeListenable = null;
    if (!ctrl.isDisposed) {
      ctrl.pruneHandleListenersIfUnused(handle);
    }
  }

  void _syncControlCellSubscription() {
    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = UpbNode(widget.handle);
    var desiredKey = '';
    if (vp != 0 && tree.isValid(node)) {
      final nodeType = NodeType.fromValue(node.type(vp));
      final rawBound = RuntimeController.fieldStateKey(node, vp);
      final rawInput = rawBound.isNotEmpty
          ? rawBound
          : (nodeType != NodeType.input ? node.formFieldName(vp) : '');
      final rawDialog = node.dialogVisibleKey(vp);
      final rawDrawer = node.drawerVisibleKey(vp);
      final rawVisible = rawDialog.isNotEmpty ? rawDialog : rawDrawer;
      // A `"true"`/`"false"` visible key is a value, not a state key to observe.
      final raw = rawInput.isNotEmpty
          ? rawInput
          : (rawVisible == 'true' || rawVisible == 'false' ? '' : rawVisible);
      if (raw.isNotEmpty) {
        desiredKey = StateWriteGate.controlReadKey(
          key: raw,
          isTrusted: widget.controller.stateStore.isRouteTrusted,
        );
      } else if (NodeType.fromValue(node.type(vp)) == NodeType.errorBoundary) {
        desiredKey = 'sys.error_boundaries';
      } else if (NodeType.fromValue(node.type(vp)) == NodeType.suspense) {
        desiredKey = RuntimeController.suspensePendingKey;
      } else {
        final parentNode = tree.parentOf(node);
        final parentType = parentNode.isValid
            ? NodeType.fromValue(parentNode.type(vp))
            : null;
        if (parentType == NodeType.errorBoundary) {
          desiredKey = 'sys.error_boundaries';
        } else if (parentType == NodeType.suspense) {
          desiredKey = RuntimeController.suspensePendingKey;
        }
      }
    }
    if (desiredKey == _boundKeyName) {
      return;
    }
    _detachControlCell();
    if (desiredKey.isNotEmpty && !widget.controller.stateStore.isDisposed) {
      final cell = widget.controller.stateStore.cellForKey(desiredKey);
      _boundKeyCell = cell;
      _boundKeyName = desiredKey;
      cell.addListener(_onControlCellChanged);
    }
  }

  void _detachControlCell() {
    _boundKeyCell?.removeListener(_onControlCellChanged);
    _boundKeyCell = null;
    _boundKeyName = '';
  }

  void _onControlCellChanged(String? _) => _handlePulse();

  void _handlePulse() {
    if (!mounted) {
      return;
    }
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) {
          setState(() {});
        }
      });
      return;
    }
    setState(() {});
  }

  void _clearOwnedRecognizers() {
    for (final recognizer in _ownedRecognizers) {
      recognizer.dispose();
    }
    _ownedRecognizers.clear();
  }

  void _syncInputFocusListener(FocusNode? target) {
    if (identical(_watchedInputFocusNode, target)) {
      return;
    }
    _watchedInputFocusNode?.removeListener(_onInputFocusNodeChanged);
    _watchedInputFocusNode = target;
    if (target != null) {
      _isFocused = target.hasFocus;
      target.addListener(_onInputFocusNodeChanged);
    }
  }

  void _onInputFocusNodeChanged() {
    final fn = _watchedInputFocusNode;
    if (fn == null || !mounted) {
      return;
    }
    final focused = fn.hasFocus;
    if (_isFocused == focused) {
      return;
    }
    setState(() => _isFocused = focused);
    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !tree.isValid(node)) {
      return;
    }
    final slotKey = _controlSlotId(node, vp);
    if (!focused) {
      final currentVal = widget.controller
          .textControllerFor(slotKey, node.textValue(vp))
          .text;
      if (SyncTriggerType.fromValue(node.inputSyncTrigger(vp)) ==
          SyncTriggerType.onCommit) {
        final rawKey = node.inputStateKey(vp);
        if (rawKey.isNotEmpty) {
          widget.controller.stateStore.writeGated(
            key: rawKey,
            value: currentVal,
            source: StateWriteSource.layoutCommand,
            isTrusted: widget.controller.stateStore.isRouteTrusted,
          );
        }
        final changeActions = _actionsMatching(tree, node, const <String>{
          'onChange',
          'onInput',
        });
        if (changeActions.isNotEmpty) {
          _fireActions(
            changeActions,
            slotKey,
            context,
            event: <String, Object?>{'value': currentVal},
          );
        }
      }
      final err = evaluateAetherNodeValidation(
        tree: tree,
        node: node,
        value: currentVal,
        evaluateExpr: widget.controller.actionDispatcher.evaluateExpr,
      );
      widget.controller.setValidationError(
        slotKey,
        err,
        nodeHandle: node.handle,
      );
      if (err != null && err.isNotEmpty) {
        final invalidActions = _actionsMatching(tree, node, const <String>{
          'onInvalid',
          'invalid',
          'on_invalid',
          'ACTION_TRIGGER_ON_INVALID',
        });
        if (invalidActions.isNotEmpty) {
          _fireActions(
            invalidActions,
            slotKey,
            context,
            userGesture: false,
            event: <String, Object?>{
              'value': currentVal,
              'validationMessage': err,
            },
          );
        }
      }
    }
    if ((tree.renderFlags(node) & RenderFlags.hasActions) == 0) {
      return;
    }
    final actions = _actionsMatching(
      tree,
      node,
      focused
          ? const <String>{'onFocus', 'focus'}
          : const <String>{'onBlur', 'blur'},
    );
    if (actions.isNotEmpty) {
      _fireActions(actions, slotKey, context);
    }
  }

  void _fireUnmountActionsIfNeeded(RuntimeController ctrl) {
    if (!_mountActionsFired ||
        _cachedUnmountActions.isEmpty ||
        ctrl.isDisposed) {
      return;
    }
    for (final action in _cachedUnmountActions) {
      ctrl.actionDispatcher.dispatchActionSync(
        action,
        nodeKey: _lastSlotKey,
        userGesture: false,
      );
    }
    _cachedUnmountActions = const <ClientAction>[];
  }

  void _unregisterScrollSlotOn(RuntimeController ctrl) {
    if (_registeredScrollSlotKey.isEmpty) {
      return;
    }
    final key = _registeredScrollSlotKey;
    _registeredScrollSlotKey = '';
    if (!ctrl.isDisposed) {
      ctrl.unregisterScrollItemController(key);
      ctrl.scrollAutoAdvance.cancel(key);
    }
  }

  @override
  void dispose() {
    _inputDebounceTimer?.cancel();
    if (_refreshCompleter != null && !_refreshCompleter!.isCompleted) {
      _refreshCompleter!.complete();
    }
    _refreshCompleter = null;
    _unregisterScrollSlotOn(widget.controller);
    _fireUnmountActionsIfNeeded(widget.controller);
    _clearOwnedRecognizers();
    _syncInputFocusListener(null);
    _detachControlCell();
    _detachNodeListener(widget.controller, widget.handle);
    super.dispose();
  }

  String _controlSlotId(UpbNode node, int vp) {
    final id = node.id(vp);
    return id.isNotEmpty ? id : 'h_${node.handle}';
  }

  List<ClientAction> _actionsMatching(
    UpbTree tree,
    UpbNode node,
    Set<String> triggers,
  ) {
    final vp = tree.viewportPtr;
    final count = node.actionsCount(vp);
    if (count <= 0) {
      return const <ClientAction>[];
    }
    final matched = <ClientAction>[];
    for (var i = 0; i < count; i++) {
      final trig = node.actionsTrigger(vp, i);
      if (triggers.contains(trig)) {
        final bytes = tree.actionBytes(node, i);
        if (bytes != null && bytes.isNotEmpty) {
          final decoded = ClientAction.fromProtoBytes(bytes);
          if (decoded != null) {
            matched.add(decoded);
          }
        }
      }
    }
    return matched;
  }

  List<Future<void>> _fireActions(
    List<ClientAction> actions,
    String slotKey,
    BuildContext context, {
    Map<String, Object?>? event,
    bool userGesture = true,
    int formEncType = 0,
  }) {
    if (userGesture && actions.isNotEmpty) {
      final vp = widget.controller.viewportPtr;
      final node = UpbNode(widget.handle);
      if (vp != 0 && widget.controller.tree.isValid(node)) {
        final telemetry = resolveAetherNodeTelemetry(
          vp,
          node,
          eventKind: 'interaction',
          trigger: actions.first.trigger,
        );
        if (telemetry != null) {
          widget.controller.telemetryAdapter?.recordEvent(telemetry);
        }
      }
    }
    return <Future<void>>[
      for (final action in actions)
        widget.controller.actionDispatcher.dispatchAction(
          action,
          nodeKey: slotKey,
          context: context,
          event: event,
          // Only triggers from the user's own input grant activation
          // (`ActionDispatcher.gestureTriggers`); the rest are ignored.
          userGesture: userGesture,
          formEncType: formEncType,
        ),
    ];
  }

  void _dispatchLinkUrlNavigation(
    UpbNode node,
    int vp,
    String linkUrl,
    BuildContext context,
  ) {
    final linkOpts = resolveAetherLinkNavigationOptions(vp, node);
    final store = widget.controller.stateStore;
    if (linkOpts.downloadFilename != null) {
      store.setString(
        'sys.link.last_download_filename',
        linkOpts.downloadFilename!,
      );
    }
    if (linkOpts.opensInNewContext) {
      store.setString('sys.link.last_target_context', 'new');
    }
    if (linkOpts.linkRelations.isNotEmpty) {
      final sortedRels = linkOpts.linkRelations.toList()..sort();
      store.setString('sys.link.last_relations', sortedRels.join(' '));
    }
    final telemetry = resolveAetherNodeTelemetry(
      vp,
      node,
      eventKind: 'interaction',
      trigger: 'onTap',
    );
    if (telemetry != null) {
      widget.controller.telemetryAdapter?.recordEvent(telemetry);
    }
    unawaited(
      widget.controller.actionDispatcher.dispatchCommand(
        ClientCommand(
          commandType: 2,
          payloadTag: 3,
          payload: NavigateCommandPayload(
            screenId: linkUrl,
            replace: linkOpts.replacesHistoryEntry,
            prefetchStrategy: linkOpts.prefetchStrategy.wireValue,
          ),
          once: false,
        ),
        context: context,
      ),
    );
  }

  static bool _urlIsLink(UpbNode node, int vp, NodeType nodeType) {
    switch (nodeType) {
      case NodeType.image:
      case NodeType.video:
      case NodeType.lazyView:
      case NodeType.subLayoutRef:
      case NodeType.svg:
      case NodeType.html:
      case NodeType.nativeView:
      case NodeType.cameraView:
      case NodeType.canvas:
      case NodeType.audio:
        return false;
      default:
        break;
    }
    switch (SemanticTag.fromValue(node.semanticTag(vp))) {
      case SemanticTag.img:
      case SemanticTag.video:
      case SemanticTag.audio:
      case SemanticTag.iframe:
      case SemanticTag.picture:
      case SemanticTag.source:
      case SemanticTag.track:
      case SemanticTag.embed:
      case SemanticTag.object:
        return false;
      default:
        return true;
    }
  }

  String _resolvePrefetchDestination(
    UpbTree tree,
    UpbNode node,
    int vp,
    NodeType nodeType,
    int renderFlags,
  ) {
    if (_urlIsLink(node, vp, nodeType)) {
      final url = node.url(vp).trim();
      if (url.isNotEmpty) {
        return url;
      }
    }
    if ((renderFlags & RenderFlags.hasActions) != 0) {
      final tapActions = _actionsMatching(tree, node, const <String>{
        'onTap',
        'onClick',
        'onPress',
      });
      for (final action in tapActions) {
        for (final cmd in action.commands) {
          final payload = cmd.payload;
          if (payload is NavigateCommandPayload &&
              payload.screenId.trim().isNotEmpty) {
            return payload.screenId.trim();
          }
        }
      }
    }
    return '';
  }

  @override
  Widget build(BuildContext context) {
    final built = _buildNode(context);
    // A SUSPENSE's content: while the SUSPENSE is pending (README §7 rule 4d)
    // it stays mounted, so the loads under it continue, but [Offstage]. The
    // wrapper is always there under a SUSPENSE, so revealing keeps its state.
    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !tree.isValid(node)) {
      return built;
    }
    final parent = tree.parentOf(node);
    if (!parent.isValid ||
        NodeType.fromValue(parent.type(vp)) != NodeType.suspense) {
      return built;
    }
    if (NodeType.fromValue(node.type(vp)) == NodeType.fallback) {
      // It stands where the content will: the lazy views that content hides
      // load once it is near the viewport (`STATE_SEMANTICS.md` §28).
      final suspenseId = parent.id(vp);
      if (suspenseId.isEmpty) {
        return built;
      }
      return SuspenseFallbackProbe(
        controller: widget.controller,
        suspenseId: suspenseId,
        child: built,
      );
    }
    return Offstage(
      offstage: widget.controller.isPendingSuspense(parent.id(vp)),
      child: built,
    );
  }

  Widget _buildNode(BuildContext context) {
    widget.debugOnBuild?.call(widget.handle);
    _syncControlCellSubscription();

    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !tree.isValid(node)) {
      return const SizedBox.shrink();
    }

    final nodeType = NodeType.fromValue(node.type(vp)) ?? NodeType.box;

    // Declarative DIALOG, DRAWER, and POPOVER nodes occupy zero space in their
    // in-flow parent slot; AetherHost renders open overlays in the top layer.
    final isPopoverNode = aetherPopoverModeOf(node.popoverMode(vp)) != null;
    if ((nodeType == NodeType.dialog ||
            nodeType == NodeType.drawer ||
            isPopoverNode) &&
        !widget.renderOverlayContent) {
      return const SizedBox.shrink();
    }

    final isHiddenByAttr =
        (node.hasHidden(vp) && node.hidden(vp)) ||
        resolveAetherMcpAppSlotMode(vp, node) == McpAppSlotMode.nothing;
    final displayEnum = CssDisplay.fromValue(node.layoutStyleDisplay(vp));
    final isDisplayNone = displayEnum == CssDisplay.noneVariant;
    var isHiddenByVisKey = false;
    if (nodeType != NodeType.dialog && nodeType != NodeType.drawer) {
      final visKey = node.dialogVisibleKey(vp);
      if (visKey == 'false' || visKey == '0') {
        isHiddenByVisKey = true;
      }
    }

    var isExcludedByParent = false;
    final parentNode = tree.parentOf(node);
    final parentIsErrorBoundary =
        parentNode.isValid &&
        NodeType.fromValue(parentNode.type(vp)) == NodeType.errorBoundary;
    final parentErrored =
        parentIsErrorBoundary &&
        widget.controller.isErroredBoundary(parentNode.id(vp));
    // A pending SUSPENSE shows its FALLBACK; its content is hidden in [build].
    final parentPendingSuspense =
        parentNode.isValid &&
        NodeType.fromValue(parentNode.type(vp)) == NodeType.suspense &&
        widget.controller.isPendingSuspense(parentNode.id(vp));
    // A NATIVE_VIEW's `FALLBACK` child is shown when the view is unavailable
    // (native view contracts 3..4); authored non-FALLBACK children (contract 4)
    // are rendered by container native views via `contentChildren`.
    final parentIsNativeView =
        parentNode.isValid &&
        NodeType.fromValue(parentNode.type(vp)) == NodeType.nativeView;
    if (nodeType == NodeType.fallback &&
        (parentPendingSuspense || parentIsNativeView)) {
      isExcludedByParent = false;
    } else if (nodeType == NodeType.fallback || parentErrored) {
      isExcludedByParent = (nodeType == NodeType.fallback) != parentErrored;
    }
    if (!isExcludedByParent &&
        node.hasMcpAppSlot(vp) &&
        resolveAetherMcpAppSlotMode(vp, node) == McpAppSlotMode.nothing) {
      isExcludedByParent = true;
    }
    if (!isExcludedByParent &&
        nodeType == NodeType.route &&
        !_isRouteActive(tree, node, vp, widget.controller)) {
      isExcludedByParent = true;
    }

    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final isHighContrast = MediaQuery.maybeHighContrastOf(context) ?? false;
    final slotKey = _controlSlotId(node, vp);
    final nodeId = node.id(vp);

    if (isHiddenByAttr ||
        isDisplayNone ||
        isHiddenByVisKey ||
        isExcludedByParent) {
      if (_mountActionsFired) {
        _fireUnmountActionsIfNeeded(widget.controller);
        _mountActionsFired = false;
      }
      if (_hadAnimationWrapper ||
          nodeHasAnyAnimationOrTransition(vp, node, styleNode: node)) {
        _hadAnimationWrapper = true;
        Widget hiddenAnim = AnimatedNodeWrapper(
          controller: widget.controller,
          node: node,
          styleNode: node,
          slotKey: slotKey,
          isVisible: false,
          isDark: isDark,
          isHighContrast: isHighContrast,
          restingOpacity: 1.0,
          restingBackgroundColor: null,
          restingTransform: null,
          borderRadius: null,
          child: null,
        );
        if (nodeId.isNotEmpty && !widget.renderOverlayContent) {
          hiddenAnim = KeyedSubtree(
            key: widget.controller.globalKeyForId(nodeId),
            child: hiddenAnim,
          );
        }
        return hiddenAnim;
      }
      return const SizedBox.shrink();
    }

    final ambientDir = Directionality.maybeOf(context) ?? TextDirection.ltr;
    final explicitDir = LayoutDirection.fromValue(
      node.layoutStyleLayoutDirection(vp),
    );
    final dir = switch (explicitDir) {
      LayoutDirection.ltr => TextDirection.ltr,
      LayoutDirection.rtl => TextDirection.rtl,
      LayoutDirection.auto => _resolveAutoLayoutDirection(tree, node),
      _ => ambientDir,
    };

    final renderFlags = tree.renderFlags(node);
    _lastSlotKey = slotKey;

    if ((renderFlags & RenderFlags.hasActions) != 0) {
      _cachedUnmountActions = _actionsMatching(tree, node, const <String>{
        'onUnmount',
        'unmount',
      });
      if (!_mountActionsFired) {
        _mountActionsFired = true;
        final mountActions = _actionsMatching(tree, node, const <String>{
          'onMount',
          'onLoad',
        });
        if (mountActions.isNotEmpty) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) {
              _fireActions(mountActions, slotKey, context, userGesture: false);
            }
          });
        }
      }
    } else {
      _mountActionsFired = true;
      _cachedUnmountActions = const <ClientAction>[];
    }

    final interactionStates = tree.interactionStates(node);
    final nodeTelemetry = resolveAetherNodeTelemetry(vp, node);
    if (nodeTelemetry != null) {
      widget.controller.telemetryAdapter?.recordEvent(nodeTelemetry);
    }
    final linkOpts = resolveAetherLinkNavigationOptions(vp, node);
    final prefetchDest =
        (linkOpts.prefetchesOnViewport || linkOpts.prefetchesOnHover)
        ? _resolvePrefetchDestination(tree, node, vp, nodeType, renderFlags)
        : '';
    if (linkOpts.prefetchesOnViewport && prefetchDest.isNotEmpty) {
      widget.controller.routePrefetch.prefetchRoute(
        prefetchDest,
        PrefetchStrategy.viewport,
      );
    }
    final isFocusVisible =
        _isFocused &&
        FocusManager.instance.highlightMode == FocusHighlightMode.traditional;
    final activeMask =
        ((_isFocused && (interactionStates & 1) != 0) ? 1 : 0) |
        ((isFocusVisible && (interactionStates & 2) != 0) ? 2 : 0) |
        ((_isHovered && (interactionStates & 4) != 0) ? 4 : 0) |
        ((_isPressed && (interactionStates & 8) != 0) ? 8 : 0);
    final styleNode = activeMask != 0
        ? tree.stateStyle(node, activeMask)
        : node;
    final styleRenderFlags = styleNode.handle == node.handle
        ? renderFlags
        : tree.renderFlags(styleNode);

    final boxStyle = ResolvedBoxStyle.resolve(
      viewportPtr: vp,
      node: node,
      renderFlags: renderFlags,
      textDirection: dir,
      isDark: isDark,
      isHighContrast: isHighContrast,
      nodeType: nodeType,
      styleNode: styleNode,
      styleRenderFlags: styleRenderFlags,
    );

    final hasAnim =
        _hadAnimationWrapper ||
        nodeHasAnyAnimationOrTransition(vp, node, styleNode: styleNode);
    if (hasAnim) {
      _hadAnimationWrapper = true;
    }

    var current = _buildBodyByType(
      context: context,
      tree: tree,
      node: node,
      styleNode: styleNode,
      nodeType: nodeType,
      dir: dir,
      isDark: isDark,
      isHighContrast: isHighContrast,
      slotKey: slotKey,
    );

    if (nodeType != NodeType.scrollView &&
        (boxStyle.scrollOverflowX || boxStyle.scrollOverflowY)) {
      if (boxStyle.scrollOverflowX) {
        current = SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: current,
        );
      }
      if (boxStyle.scrollOverflowY) {
        current = SingleChildScrollView(
          scrollDirection: Axis.vertical,
          child: current,
        );
      }
    }

    if (styleNode.handle != node.handle &&
        nodeType != NodeType.button &&
        nodeType != NodeType.input &&
        (styleRenderFlags & RenderFlags.styleMaskTextStyle) != 0) {
      Color? interactionTextColor;
      if (styleNode.hasLayoutStyleTextStyleColorArgb(vp)) {
        interactionTextColor = Color(
          styleNode.layoutStyleTextStyleColorArgb(vp),
        );
      } else if (styleNode.layoutStyleTextStyleColorTokenKey(vp).isNotEmpty) {
        interactionTextColor = resolveAetherTokenColor(
          styleNode.layoutStyleTextStyleColorTokenKey(vp),
          dark: isDark,
          highContrast: isHighContrast,
        );
      }
      if (interactionTextColor != null) {
        current = _ButtonScope(
          contentColor: interactionTextColor,
          child: current,
        );
      }
    }

    final suppressOverlayScrimChrome =
        widget.renderOverlayContent &&
        (nodeType == NodeType.dialog || nodeType == NodeType.drawer) &&
        isAetherOverlayBackdropScrimColor(vp, node);

    if (boxStyle.backdropBlurDp > 0 && !suppressOverlayScrimChrome) {
      current = BackdropFilter(
        filter: ui.ImageFilter.blur(
          sigmaX: boxStyle.backdropBlurDp,
          sigmaY: boxStyle.backdropBlurDp,
        ),
        child: current,
      );
    }

    final fractionalRadius = boxStyle.fractionalBorderRadius;
    if (boxStyle.clipOverflow ||
        (boxStyle.backdropBlurDp > 0 && !suppressOverlayScrimChrome)) {
      if (boxStyle.hasPercentageBorderRadius && fractionalRadius != null) {
        current = ClipRRect(
          clipper: _FractionalRRectClipper(fractionalRadius),
          child: current,
        );
      } else {
        final radius = boxStyle.borderRadius;
        current = radius != null
            ? ClipRRect(borderRadius: radius, child: current)
            : ClipRect(child: current);
      }
    } else if (boxStyle.clipOverflowX != boxStyle.clipOverflowY) {
      current = ClipRect(
        clipper: _AxisClipper(
          clipX: boxStyle.clipOverflowX,
          clipY: boxStyle.clipOverflowY,
        ),
        child: current,
      );
    }

    final handOffStaticDecToAnim =
        hasAnim &&
        !boxStyle.hasPercentageBorderRadius &&
        boxStyle.decoration != null;
    if (boxStyle.decoration != null &&
        !handOffStaticDecToAnim &&
        !suppressOverlayScrimChrome) {
      if (boxStyle.hasPercentageBorderRadius && fractionalRadius != null) {
        current = CustomPaint(
          painter: _FractionalBoxPainter(
            baseDecoration: boxStyle.decoration!,
            fractionalRadius: fractionalRadius,
          ),
          child: current,
        );
      } else {
        current = DecoratedBox(
          decoration: boxStyle.decoration!,
          child: current,
        );
      }
    }

    if (boxStyle.hasForegroundPaint) {
      current = CustomPaint(
        foregroundPainter: BoxForegroundPainter(
          borderRadius: boxStyle.borderRadius,
          dashedDottedBorders: boxStyle.dashedDottedBorders,
          outline: boxStyle.outline,
          insetShadows: boxStyle.insetShadows,
        ),
        child: current,
      );
    }

    final touchFb = boxStyle.touchFeedback;
    if (_isPressed && touchFb != null && touchFb.enabled != false) {
      current = CustomPaint(
        foregroundPainter: _TouchFeedbackPainter(
          feedback: touchFb,
          fallbackRadius: boxStyle.borderRadius,
          fractionalRadius: fractionalRadius,
          isDark: isDark,
        ),
        child: current,
      );
    }

    final effectiveOpacity =
        (nodeType == NodeType.button &&
            node.disabled(vp) &&
            (styleRenderFlags & RenderFlags.hasOpacity) == 0)
        ? 0.38
        : boxStyle.opacity;
    if (!hasAnim) {
      if (effectiveOpacity < 1.0) {
        current = Opacity(opacity: effectiveOpacity, child: current);
      }

      final tf = boxStyle.transform;
      if (tf != null && !tf.isIdentity) {
        if (tf.hasPercentTranslation) {
          final childToTransform = current;
          current = LayoutBuilder(
            builder: (_, constraints) => Transform(
              transform: tf.toMatrix4(
                Size(
                  constraints.hasBoundedWidth ? constraints.maxWidth : 0.0,
                  constraints.hasBoundedHeight ? constraints.maxHeight : 0.0,
                ),
              ),
              alignment: tf.originAlignment,
              origin: tf.originOffset,
              child: childToTransform,
            ),
          );
        } else {
          current = Transform(
            transform: tf.toMatrix4(),
            alignment: tf.originAlignment,
            origin: tf.originOffset,
            child: current,
          );
        }
      }
    }

    // A scroll transition (STATE_SEMANTICS.md §13) paints the visual content
    // by its phase in the enclosing scrollable; gestures stay outside it.
    final scrollTransition = ScrollTransitionSpec.of(node, vp);
    if (scrollTransition != null) {
      current = AetherScrollTransition(spec: scrollTransition, child: current);
    }

    // Attach node-level tap / long-press / double-tap gestures for non-button,
    // non-control nodes that carry interactive actions or navigation URLs.
    final svgHasHitRegions =
        nodeType == NodeType.svg && node.svgElementHitRegionsCount(vp) > 0;
    final handlesOwnPrimaryTap =
        svgHasHitRegions ||
        nodeType == NodeType.button ||
        nodeType == NodeType.input ||
        nodeType == NodeType.checkbox ||
        nodeType == NodeType.radioButton ||
        nodeType == NodeType.switchVariant ||
        nodeType == NodeType.slider ||
        nodeType == NodeType.picker ||
        nodeType == NodeType.segmentedControl;

    final pointerEventsNone =
        (renderFlags & RenderFlags.hasTapOrNav) != 0 &&
        styleNode.layoutStylePointerEvents(vp) == 2;
    final hasPopoverTarget =
        !pointerEventsNone && node.popoverTargetId(vp).isNotEmpty;
    var hasInteractiveTap =
        !pointerEventsNone && (nodeType == NodeType.button || hasPopoverTarget);
    if (!pointerEventsNone &&
        !handlesOwnPrimaryTap &&
        ((renderFlags & RenderFlags.hasActions) != 0 ||
            (renderFlags & RenderFlags.hasTapOrNav) != 0 ||
            hasPopoverTarget)) {
      final tapActions = _actionsMatching(tree, node, const <String>{
        'onTap',
        'onClick',
        'onPress',
      });
      final longPressActions = _actionsMatching(tree, node, const <String>{
        'onLongPress',
      });
      final doubleTapActions = _actionsMatching(tree, node, const <String>{
        'onDoubleTap',
      });
      final linkUrl = _urlIsLink(node, vp, nodeType) ? node.url(vp) : '';
      if (tapActions.isNotEmpty ||
          longPressActions.isNotEmpty ||
          doubleTapActions.isNotEmpty ||
          linkUrl.isNotEmpty ||
          hasPopoverTarget) {
        hasInteractiveTap = true;
        current = GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap:
              (tapActions.isNotEmpty || linkUrl.isNotEmpty || hasPopoverTarget)
              ? () {
                  if (hasPopoverTarget) {
                    widget.controller.performPopoverTargetAction(node);
                  }
                  if (tapActions.isNotEmpty) {
                    _fireActions(tapActions, slotKey, context);
                  } else if (linkUrl.isNotEmpty) {
                    _dispatchLinkUrlNavigation(node, vp, linkUrl, context);
                  }
                }
              : null,
          onLongPress: longPressActions.isNotEmpty
              ? () => _fireActions(longPressActions, slotKey, context)
              : null,
          onDoubleTap: doubleTapActions.isNotEmpty
              ? () => _fireActions(doubleTapActions, slotKey, context)
              : null,
          child: current,
        );
      }
    }

    if (!pointerEventsNone) {
      current = wrapWithNodeGestures(
        tree: tree,
        node: node,
        slotKey: slotKey,
        stateStore: widget.controller.stateStore,
        dropZones: widget.controller.dropZoneRegistry,
        onFireActions: (actions, event) {
          if (mounted) {
            _fireActions(actions, slotKey, context, event: event);
          }
        },
        child: current,
      );
    }

    final trackPressed =
        !pointerEventsNone &&
        ((interactionStates & 8) != 0 ||
            (touchFb != null && touchFb.enabled != false && hasInteractiveTap));
    if (trackPressed) {
      current = Listener(
        behavior: HitTestBehavior.translucent,
        onPointerDown: (_) {
          if (!_isPressed && mounted) {
            setState(() => _isPressed = true);
          }
        },
        onPointerUp: (_) {
          if (_isPressed && mounted) {
            setState(() => _isPressed = false);
          }
        },
        onPointerCancel: (_) {
          if (_isPressed && mounted) {
            setState(() => _isPressed = false);
          }
        },
        child: current,
      );
    }
    final hasHoverPrefetch =
        linkOpts.prefetchesOnHover && prefetchDest.isNotEmpty;
    if (!pointerEventsNone &&
        ((interactionStates & 4) != 0 ||
            boxStyle.cursor != null ||
            hasHoverPrefetch)) {
      current = MouseRegion(
        cursor: boxStyle.cursor ?? MouseCursor.defer,
        onEnter: ((interactionStates & 4) != 0 || hasHoverPrefetch)
            ? (_) {
                if (hasHoverPrefetch) {
                  widget.controller.routePrefetch.prefetchRoute(
                    prefetchDest,
                    PrefetchStrategy.hover,
                  );
                }
                if ((interactionStates & 4) != 0 && !_isHovered && mounted) {
                  setState(() => _isHovered = true);
                }
              }
            : null,
        onExit: (interactionStates & 4) != 0
            ? (_) {
                if (_isHovered && mounted) {
                  setState(() => _isHovered = false);
                }
              }
            : null,
        child: current,
      );
    }

    // Focus tracking (`:focus`, `:focus-visible`, `tab_index`, `onFocus`, `onBlur`).
    final hasTabIndex = node.hasTabIndex(vp);
    final tabIndex = hasTabIndex ? node.tabIndex(vp) : 0;
    final stylesFocus = (interactionStates & 3) != 0;
    final focusActions = (renderFlags & RenderFlags.hasActions) != 0
        ? _actionsMatching(tree, node, const <String>{'onFocus', 'focus'})
        : const <ClientAction>[];
    final blurActions = (renderFlags & RenderFlags.hasActions) != 0
        ? _actionsMatching(tree, node, const <String>{'onBlur', 'blur'})
        : const <ClientAction>[];
    final isDisabledNode = node.disabled(vp);
    final isInputNode = nodeType == NodeType.input;
    final needsFocusWrapper =
        hasTabIndex ||
        stylesFocus ||
        hasPopoverTarget ||
        hasHoverPrefetch ||
        focusActions.isNotEmpty ||
        blurActions.isNotEmpty ||
        (nodeId.isNotEmpty &&
            handlesOwnPrimaryTap &&
            !svgHasHitRegions &&
            !isInputNode) ||
        (node.autoFocus(vp) && !isInputNode);
    if (isInputNode) {
      final inputFn = widget.controller.focusNodeFor(slotKey);
      inputFn.canRequestFocus = !isDisabledNode;
      inputFn.skipTraversal = hasTabIndex && tabIndex < 0;
      _syncInputFocusListener(inputFn);
      if (hasTabIndex && tabIndex > 0) {
        current = FocusTraversalOrder(
          order: NumericFocusOrder(tabIndex.toDouble()),
          child: current,
        );
      }
    } else {
      _syncInputFocusListener(null);
      if (needsFocusWrapper) {
        current = Focus(
          focusNode: widget.controller.focusNodeFor(slotKey),
          includeSemantics: nodeType != NodeType.segmentedControl,
          autofocus: node.autoFocus(vp) && !isDisabledNode,
          canRequestFocus: !isDisabledNode,
          skipTraversal: tabIndex < 0,
          onFocusChange: (focused) {
            if (_isFocused != focused && mounted) {
              setState(() => _isFocused = focused);
            }
            if (focused && hasHoverPrefetch) {
              widget.controller.routePrefetch.prefetchRoute(
                prefetchDest,
                PrefetchStrategy.hover,
              );
            }
            if (focused && focusActions.isNotEmpty && mounted) {
              _fireActions(focusActions, slotKey, context);
            } else if (!focused && blurActions.isNotEmpty && mounted) {
              _fireActions(blurActions, slotKey, context);
            }
          },
          onKeyEvent: (_, event) {
            if (isDisabledNode || event is! KeyDownEvent) {
              return KeyEventResult.ignored;
            }
            if (event.logicalKey == LogicalKeyboardKey.enter ||
                event.logicalKey == LogicalKeyboardKey.space) {
              if (_activateFocusedNode(
                tree: tree,
                node: node,
                nodeType: nodeType,
                slotKey: slotKey,
                context: context,
              )) {
                return KeyEventResult.handled;
              }
            }
            return KeyEventResult.ignored;
          },
          child: current,
        );
        if (hasTabIndex && tabIndex > 0) {
          current = FocusTraversalOrder(
            order: NumericFocusOrder(tabIndex.toDouble()),
            child: current,
          );
        }
      }
    }

    current = wrapWithNodeAccessibility(
      context: context,
      controller: widget.controller,
      tree: tree,
      node: node,
      styleNode: styleNode,
      nodeType: nodeType,
      renderFlags: renderFlags,
      isDark: isDark,
      isHighContrast: isHighContrast,
      slotKey: slotKey,
      child: current,
      onFireInlineRunActions: (actions) {
        if (mounted) {
          _fireActions(actions, slotKey, context);
        }
      },
    );

    if (dir != ambientDir) {
      current = Directionality(textDirection: dir, child: current);
    }

    final sharedTag = node.sharedElementTag(vp);
    if (sharedTag.isNotEmpty &&
        !widget.renderOverlayContent &&
        Navigator.maybeOf(context) != null) {
      current = Hero(tag: sharedTag, child: current);
    }

    if (boxStyle.hitSlop != null) {
      current = _HitSlopBox(slop: boxStyle.hitSlop!, child: current);
    }

    if (node.hasInert(vp) && node.inert(vp)) {
      current = IgnorePointer(child: ExcludeSemantics(child: current));
    } else if (pointerEventsNone &&
        (handlesOwnPrimaryTap || tree.childCount(node) == 0)) {
      current = IgnorePointer(child: current);
    }

    if (hasAnim) {
      current = AnimatedNodeWrapper(
        controller: widget.controller,
        node: node,
        styleNode: styleNode,
        slotKey: slotKey,
        isVisible: true,
        isDark: isDark,
        isHighContrast: isHighContrast,
        restingOpacity: effectiveOpacity,
        restingBackgroundColor: boxStyle.decoration?.color,
        restingTransform: boxStyle.transform,
        borderRadius: boxStyle.borderRadius,
        restingDecoration: handOffStaticDecToAnim ? boxStyle.decoration : null,
        // The base color (not a hover / pressed one), as Android and iOS.
        restingTextColor: _restingTextColor(
          vp,
          node,
          dark: isDark,
          highContrast: isHighContrast,
        ),
        child: current,
      );
    }

    final visSpecs = collectNodeAndRunVisibilityActions(
      tree,
      node,
      renderFlags: renderFlags,
    );
    if (visSpecs.isNotEmpty) {
      current = VisibilityWrapper(
        slotKey: slotKey,
        actions: visSpecs,
        groups: widget.controller.visibilityGroups,
        resolveOnceKey: (expr) =>
            widget.controller.actionDispatcher.evaluateExpr(expr),
        onDispatch: (action, event) {
          if (mounted) {
            _fireActions(
              <ClientAction>[action],
              slotKey,
              context,
              event: event,
              userGesture: false,
            );
          }
        },
        child: current,
      );
    }

    if (nodeType != NodeType.html &&
        node.hasScaleToFit(vp) &&
        node.scaleToFit(vp)) {
      current = FittedBox(
        fit: BoxFit.contain,
        alignment: Alignment.topLeft,
        child: current,
      );
    }

    if (nodeId.isNotEmpty && !widget.renderOverlayContent) {
      current = KeyedSubtree(
        key: widget.controller.globalKeyForId(nodeId),
        child: current,
      );
    }

    return current;
  }

  Widget _buildBodyByType({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required NodeType nodeType,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    switch (nodeType) {
      case NodeType.box:
      case NodeType.stack:
        return _buildBoxOrStackBody(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );

      case NodeType.screen:
      case NodeType.router:
      case NodeType.route:
      case NodeType.fallback:
      case NodeType.appBar:
      case NodeType.dialogActions:
        final solverChildren = queryAetherLayoutChildren(vp, node.handle);
        if (solverChildren != null) {
          return buildAetherFlexContainer(
            controller: widget.controller,
            containerHandle: node.handle,
            textDirection: dir,
            debugOnBuild: widget.debugOnBuild,
          );
        }
        return _buildFallbackTreeChildren(tree, node);

      case NodeType.lazyView:
        final mcpSlotMode = resolveAetherMcpAppSlotMode(vp, node);
        if (mcpSlotMode == McpAppSlotMode.nothing) {
          return const SizedBox.shrink();
        }
        if (mcpSlotMode == McpAppSlotMode.frame) {
          return McpAppAetherSlot(
            controller: widget.controller,
            handle: node.handle,
            textDirection: dir,
            isDark: isDark,
            isHighContrast: isHighContrast,
            debugOnBuild: widget.debugOnBuild,
          );
        }
        return LazyViewWidget(
          controller: widget.controller,
          nodeHandle: node.handle,
          textDirection: dir,
          debugOnBuild: widget.debugOnBuild,
        );

      case NodeType.each:
        while (tree.repeaterPending(node) > 0) {
          tree.materializeRepeater(node, 64);
        }
        final eachSolverChildren = queryAetherLayoutChildren(vp, node.handle);
        if (eachSolverChildren != null) {
          return buildAetherFlexContainer(
            controller: widget.controller,
            containerHandle: node.handle,
            textDirection: dir,
            debugOnBuild: widget.debugOnBuild,
          );
        }
        return _buildFallbackTreeChildren(tree, node);

      case NodeType.errorBoundary:
        final ebSolverChildren = queryAetherLayoutChildren(vp, node.handle);
        if (ebSolverChildren != null) {
          return buildAetherFlexContainer(
            controller: widget.controller,
            containerHandle: node.handle,
            textDirection: dir,
            debugOnBuild: widget.debugOnBuild,
          );
        }
        return _buildErrorBoundaryFallbackChildren(tree, node);

      case NodeType.suspense:
        return _buildSuspenseChildren(tree, node);

      case NodeType.subLayoutRef:
        return _buildFallbackTreeChildren(tree, node);

      case NodeType.text:
        return _buildTextNode(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );

      case NodeType.button:
        return _buildButtonNode(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
        );

      case NodeType.input:
        return _buildInputNode(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
        );

      case NodeType.checkbox:
        final role = node.a11yRole(vp).trim().toLowerCase();
        final toggleKind = switch (role) {
          'switch' => _ToggleKind.switchControl,
          'radio' || 'radiobutton' => _ToggleKind.radio,
          _ => _ToggleKind.checkbox,
        };
        return _buildToggleControl(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
          kind: toggleKind,
        );

      case NodeType.switchVariant:
        return _buildToggleControl(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
          kind: _ToggleKind.switchControl,
        );

      case NodeType.radioButton:
        return _buildToggleControl(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
          kind: _ToggleKind.radio,
        );

      case NodeType.slider:
        return _buildSliderControl(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
        );

      case NodeType.picker:
      case NodeType.datePicker:
        return _buildPickerControl(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          nodeType: nodeType,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
        );

      case NodeType.segmentedControl:
        return _buildSegmentedControl(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
        );

      case NodeType.scrollView:
        return _buildScrollView(
          context: context,
          tree: tree,
          node: node,
          dir: dir,
          slotKey: slotKey,
        );

      case NodeType.dialog:
      case NodeType.drawer:
        return _buildOverlaySurfaceChildren(tree, node, dir);

      case NodeType.icon:
        return _buildIconNode(
          tree: tree,
          node: node,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );

      case NodeType.image:
        return _buildImageNode(
          context: context,
          tree: tree,
          node: node,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );

      case NodeType.progress:
        return _buildProgressNode(
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );

      case NodeType.svg:
        return _buildSvgNode(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
          slotKey: slotKey,
        );

      case NodeType.nativeView:
      case NodeType.custom:
        return _buildNativeOrCustomNode(
          context: context,
          tree: tree,
          node: node,
        );

      case NodeType.video:
        return _buildVideoNode(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          slotKey: slotKey,
        );

      case NodeType.audio:
        return _buildAudioNode(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          slotKey: slotKey,
        );

      case NodeType.html:
        return _buildHtmlNode(
          context: context,
          tree: tree,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );

      case NodeType.canvas:
        return _buildCanvasNode(context: context, tree: tree, node: node);

      case NodeType.cameraView:
        return _buildCameraViewNode(context: context, tree: tree, node: node);
    }
  }

  Widget _buildBoxOrStackBody({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
  }) {
    // A collapsing header's container (STATE_SEMANTICS.md §13).
    if (isCollapsingHeaderContainer(tree, node)) {
      return CollapsingHeaderContainer(
        controller: widget.controller,
        handle: node.handle,
        debugOnBuild: widget.debugOnBuild,
      );
    }
    final vp = tree.viewportPtr;
    final semTag = SemanticTag.fromValue(node.semanticTag(vp));
    if (semTag == SemanticTag.hr && tree.childCount(node) == 0) {
      final renderFlags = tree.renderFlags(node);
      final hasExplicitRuleStyle =
          node.hasLayoutStyleHeightDp(vp) ||
          (renderFlags &
                  (RenderFlags.hasBackgroundColor |
                      RenderFlags.styleMaskBorder |
                      RenderFlags.styleMaskBorderSides)) !=
              0;
      if (!hasExplicitRuleStyle) {
        final hrColor =
            resolveAetherTokenColor(
              'color-border',
              dark: isDark,
              highContrast: isHighContrast,
            ) ??
            (isDark ? const Color(0xFF334155) : const Color(0xFFE2E8F0));
        return SizedBox(
          height: 1.0,
          width: double.infinity,
          child: ColoredBox(color: hrColor),
        );
      }
    }

    if (semTag == SemanticTag.li || node.a11yRole(vp) == 'listitem') {
      return _buildListItemBody(
        context: context,
        tree: tree,
        node: node,
        styleNode: styleNode,
        dir: dir,
        isDark: isDark,
        isHighContrast: isHighContrast,
      );
    }

    if (semTag == SemanticTag.details) {
      return _buildDetailsBody(tree: tree, node: node);
    }

    if (semTag == SemanticTag.summary) {
      final hasCoalescedText = (tree.typoHi(node) & (1 << 61)) != 0;
      if (hasCoalescedText ||
          (tree.childCount(node) == 0 && node.textValue(vp).isNotEmpty)) {
        return _buildTextNode(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
        );
      }
    }

    if (semTag == SemanticTag.meter || node.a11yRole(vp) == 'meter') {
      return _buildMeterBody(
        tree: tree,
        node: node,
        isDark: isDark,
        isHighContrast: isHighContrast,
      );
    }

    final solverChildren = queryAetherLayoutChildren(vp, node.handle);
    if (solverChildren != null) {
      return buildAetherFlexContainer(
        controller: widget.controller,
        containerHandle: node.handle,
        textDirection: dir,
        debugOnBuild: widget.debugOnBuild,
      );
    }
    if (semTag == SemanticTag.ul || semTag == SemanticTag.ol) {
      final count = tree.childCount(node);
      if (count <= 0) {
        return const SizedBox.shrink();
      }
      final gap = node.hasLayoutStyleRowGapDp(vp)
          ? node.layoutStyleRowGapDp(vp)
          : (node.hasLayoutStyleGapDp(vp) ? node.layoutStyleGapDp(vp) : 0.0);
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          for (var i = 0; i < count; i++) ...<Widget>[
            if (i > 0 && gap > 0) SizedBox(height: gap),
            NodeWidget(
              key: ValueKey<int>(tree.childAt(node, i).handle),
              controller: widget.controller,
              handle: tree.childAt(node, i).handle,
              debugOnBuild: widget.debugOnBuild,
            ),
          ],
        ],
      );
    }
    return _buildFallbackTreeChildren(tree, node);
  }

  Widget _buildListItemBody({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
  }) {
    final vp = tree.viewportPtr;
    final parent = tree.parentOf(node);
    final parentTag = tree.isValid(parent)
        ? SemanticTag.fromValue(parent.semanticTag(vp))
        : null;
    final parentOl = parentTag == SemanticTag.ol;
    final parentUl = parentTag == SemanticTag.ul;

    final ownStyle = _resolveNodeListMarkerStyle(vp, node);
    final parentStyle = tree.isValid(parent)
        ? _resolveNodeListMarkerStyle(vp, parent)
        : 0;
    final styleCode = ownStyle != 0 ? ownStyle : parentStyle;

    var marker = '';
    if (parentOl || parentUl || styleCode != 0) {
      final startVal = (tree.isValid(parent) && parent.hasListMarkerStart(vp))
          ? parent.listMarkerStart(vp)
          : 1;
      final isReversed = tree.isValid(parent) && parent.listMarkerReversed(vp);
      final totalItems = tree.isValid(parent) ? tree.childCount(parent) : 1;
      var itemIndex = 0;
      if (tree.isValid(parent)) {
        for (var i = 0; i < totalItems; i++) {
          if (tree.childAt(parent, i).handle == node.handle) {
            itemIndex = i;
            break;
          }
        }
      }
      final explicitVal = int.tryParse(node.textValue(vp));
      final num =
          explicitVal ??
          (isReversed
              ? (startVal + totalItems - 1 - itemIndex)
              : (startVal + itemIndex));
      marker = _formatListItemMarker(
        parentOl: parentOl,
        num: num,
        styleCode: styleCode,
      );
    }

    final childCount = tree.childCount(node);
    bool isBlockChild(UpbNode c) {
      final cType = NodeType.fromValue(c.type(vp)) ?? NodeType.box;
      final cTag = SemanticTag.fromValue(c.semanticTag(vp));
      return cType != NodeType.text || cTag == SemanticTag.p;
    }

    var hasBlockChild = false;
    for (var i = 0; i < childCount; i++) {
      if (isBlockChild(tree.childAt(node, i))) {
        hasBlockChild = true;
        break;
      }
    }

    final explicitDisplay = CssDisplay.fromValue(
      styleNode.layoutStyleDisplay(vp),
    );
    final hasExplicitFlexOrGridDisplay =
        explicitDisplay == CssDisplay.flex ||
        explicitDisplay == CssDisplay.inlineFlex ||
        explicitDisplay == CssDisplay.grid ||
        explicitDisplay == CssDisplay.inlineGrid;

    final mqSize = MediaQuery.maybeSizeOf(context);
    final fallbackColor = _ButtonScope.maybeOf(context);
    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      styleNode: styleNode,
      isDark: isDark,
      isHighContrast: isHighContrast,
      fallbackColor: fallbackColor,
      viewportWidth: mqSize?.width ?? 390.0,
      viewportHeight: mqSize?.height ?? 844.0,
    );

    final hasCoalescedText = (tree.typoHi(node) & (1 << 61)) != 0;
    final bodyChildren = <Widget>[];
    if (!hasExplicitFlexOrGridDisplay &&
        !hasBlockChild &&
        (hasCoalescedText ||
            (childCount == 0 && node.textValue(vp).isNotEmpty))) {
      bodyChildren.add(
        _buildTextNode(
          context: context,
          tree: tree,
          node: node,
          styleNode: styleNode,
          dir: dir,
          isDark: isDark,
          isHighContrast: isHighContrast,
        ),
      );
    } else if (hasExplicitFlexOrGridDisplay &&
        queryAetherLayoutChildren(vp, node.handle) != null) {
      bodyChildren.add(
        buildAetherFlexContainer(
          controller: widget.controller,
          containerHandle: node.handle,
          textDirection: dir,
          debugOnBuild: widget.debugOnBuild,
        ),
      );
    } else if (childCount > 0) {
      _clearOwnedRecognizers();
      var i = 0;
      while (i < childCount) {
        final child = tree.childAt(node, i);
        if (isBlockChild(child)) {
          bodyChildren.add(
            NodeWidget(
              key: ValueKey<int>(child.handle),
              controller: widget.controller,
              handle: child.handle,
              debugOnBuild: widget.debugOnBuild,
            ),
          );
          i++;
          continue;
        }
        final runStart = i;
        while (i < childCount && !isBlockChild(tree.childAt(node, i))) {
          i++;
        }
        final runEnd = i;
        if (runEnd - runStart == 1) {
          bodyChildren.add(
            NodeWidget(
              key: ValueKey<int>(child.handle),
              controller: widget.controller,
              handle: child.handle,
              debugOnBuild: widget.debugOnBuild,
            ),
          );
          continue;
        }
        final spans = <InlineSpan>[];
        for (var j = runStart; j < runEnd; j++) {
          final c = tree.childAt(node, j);
          final cFlags = tree.renderFlags(c);
          final hasInlineBoxChrome =
              (cFlags &
                      (RenderFlags.hasBackgroundColor |
                          RenderFlags.styleMaskPadding |
                          RenderFlags.styleMaskBorder |
                          RenderFlags.styleMaskBorderSides |
                          RenderFlags.styleMaskBackgroundGradient)) !=
                  0 ||
              c.hasLayoutStyleBackgroundColorArgb(vp) ||
              c.layoutStyleBackgroundColorTokenKey(vp).isNotEmpty;
          if (hasInlineBoxChrome) {
            spans.add(
              WidgetSpan(
                alignment: PlaceholderAlignment.middle,
                child: NodeWidget(
                  key: ValueKey<int>(c.handle),
                  controller: widget.controller,
                  handle: c.handle,
                  debugOnBuild: widget.debugOnBuild,
                ),
              ),
            );
            continue;
          }
          final cTypo = ResolvedTypography.resolve(
            tree: tree,
            node: c,
            styleNode: c,
            isDark: isDark,
            isHighContrast: isHighContrast,
            fallbackColor: typo.style.color ?? fallbackColor,
            viewportWidth: mqSize?.width ?? 390.0,
            viewportHeight: mqSize?.height ?? 844.0,
          );
          final cTapActions = (cFlags & RenderFlags.hasActions) != 0
              ? _actionsMatching(tree, c, const <String>{
                  'onTap',
                  'onClick',
                  'onPress',
                })
              : const <ClientAction>[];
          final cLinkUrl =
              ((cFlags & RenderFlags.hasTapOrNav) != 0 &&
                  _urlIsLink(c, vp, NodeType.text))
              ? c.url(vp)
              : '';
          if ((cTapActions.isNotEmpty || cLinkUrl.isNotEmpty) &&
              tree.textSpans(c).isEmpty) {
            final rec = TapGestureRecognizer()
              ..onTap = () {
                if (!mounted) {
                  return;
                }
                if (cTapActions.isNotEmpty) {
                  _fireActions(cTapActions, _controlSlotId(c, vp), context);
                } else if (cLinkUrl.isNotEmpty) {
                  _dispatchLinkUrlNavigation(c, vp, cLinkUrl, context);
                }
              };
            _ownedRecognizers.add(rec);
            spans.add(
              TextSpan(
                text: cTypo.plainRenderedText(tree, c),
                style: cTypo.style,
                recognizer: rec,
              ),
            );
          } else {
            spans.add(
              cTypo.buildTextSpan(
                tree: tree,
                node: c,
                ownedRecognizers: _ownedRecognizers,
                onRunTap: (actions) {
                  if (mounted) {
                    _fireActions(actions, _controlSlotId(c, vp), context);
                  }
                },
              ),
            );
          }
        }
        bodyChildren.add(
          RichText(
            key: ValueKey<int>(child.handle),
            text: TextSpan(style: typo.style, children: spans),
            textAlign: typo.textAlign,
            textDirection: dir,
            softWrap: true,
            locale: typo.style.locale,
          ),
        );
      }
    }

    if (marker.isEmpty) {
      if (bodyChildren.isEmpty) {
        return const SizedBox.shrink();
      }
      if (bodyChildren.length == 1 && !hasBlockChild) {
        return bodyChildren.single;
      }
    }

    return _ListItemLayout(
      hasMarker: marker.isNotEmpty,
      markerGap: 6.0,
      blockGap: 4.0,
      fillBodyWidth: hasBlockChild || hasExplicitFlexOrGridDisplay,
      textDirection: dir,
      children: <Widget>[
        if (marker.isNotEmpty)
          Text(marker, style: typo.style, textDirection: dir),
        ...bodyChildren,
      ],
    );
  }

  static int _resolveNodeListMarkerStyle(int vp, UpbNode node) {
    final cssLst = node.layoutStyleListStyleType(vp);
    if (cssLst != 0) {
      return switch (cssLst) {
        1 => 9, // LIST_STYLE_TYPE_NONE -> LIST_MARKER_STYLE_NONE
        2 => 6, // DISC
        3 => 7, // CIRCLE
        4 => 8, // SQUARE
        5 => 1, // DECIMAL
        6 => 2, // LOWER_ALPHA
        7 => 3, // UPPER_ALPHA
        8 => 4, // LOWER_ROMAN
        9 => 5, // UPPER_ROMAN
        _ => 0,
      };
    }
    return node.listMarkerStyle(vp);
  }

  static String _formatListItemMarker({
    required bool parentOl,
    required int num,
    required int styleCode,
  }) {
    return switch (styleCode) {
      9 => '',
      6 => '•',
      7 => '◦',
      8 => '▪',
      1 => '$num.',
      2 => '${_toAlphabeticListNumber(num, upper: false)}.',
      3 => '${_toAlphabeticListNumber(num, upper: true)}.',
      4 => '${_toRomanListNumber(num).toLowerCase()}.',
      5 => '${_toRomanListNumber(num)}.',
      _ => parentOl ? '$num.' : '•',
    };
  }

  static String _toAlphabeticListNumber(int value, {required bool upper}) {
    if (value <= 0) {
      return value.toString();
    }
    final base = upper ? 65 : 97;
    var n = value;
    final chars = <int>[];
    while (n > 0) {
      n -= 1;
      chars.add(base + (n % 26));
      n ~/= 26;
    }
    return String.fromCharCodes(chars.reversed);
  }

  static String _toRomanListNumber(int value) {
    if (value <= 0 || value >= 4000) {
      return value.toString();
    }
    const pairs = <(int, String)>[
      (1000, 'M'),
      (900, 'CM'),
      (500, 'D'),
      (400, 'CD'),
      (100, 'C'),
      (90, 'XC'),
      (50, 'L'),
      (40, 'XL'),
      (10, 'X'),
      (9, 'IX'),
      (5, 'V'),
      (4, 'IV'),
      (1, 'I'),
    ];
    var rem = value;
    final buf = StringBuffer();
    for (final (numVal, sym) in pairs) {
      while (rem >= numVal) {
        buf.write(sym);
        rem -= numVal;
      }
    }
    return buf.toString();
  }

  Widget _buildFallbackTreeChildren(
    UpbTree tree,
    UpbNode node, {
    Axis defaultAxis = Axis.vertical,
  }) {
    final vp = tree.viewportPtr;
    final count = tree.childCount(node);
    if (count <= 0) {
      return const SizedBox.shrink();
    }
    if (count == 1) {
      final child = tree.childAt(node, 0);
      return NodeWidget(
        key: ValueKey<int>(child.handle),
        controller: widget.controller,
        handle: child.handle,
        debugOnBuild: widget.debugOnBuild,
      );
    }
    final stackDir = StackDirection.fromValue(node.layoutStyleDirection(vp));
    final axis = switch (stackDir) {
      StackDirection.horizontal => Axis.horizontal,
      StackDirection.vertical => Axis.vertical,
      _ => defaultAxis,
    };
    return Wrap(
      direction: axis,
      alignment: WrapAlignment.center,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: <Widget>[
        for (var i = 0; i < count; i++)
          NodeWidget(
            key: ValueKey<int>(tree.childAt(node, i).handle),
            controller: widget.controller,
            handle: tree.childAt(node, i).handle,
            debugOnBuild: widget.debugOnBuild,
          ),
      ],
    );
  }

  /// A `SUSPENSE` under a parent that does not flatten it: its children in a
  /// column. Each child's own widget picks what shows (README §7 rule 4d): the
  /// `FALLBACK` only while the `SUSPENSE` is pending, the content otherwise
  /// (kept mounted but [Offstage] while pending). Under a solver container the
  /// `SUSPENSE` is `display: contents` and the container lays out the records
  /// the core picked.
  Widget _buildSuspenseChildren(UpbTree tree, UpbNode node) {
    final count = tree.childCount(node);
    if (count <= 0) {
      return const SizedBox.shrink();
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (var i = 0; i < count; i++)
          NodeWidget(
            key: ValueKey<int>(tree.childAt(node, i).handle),
            controller: widget.controller,
            handle: tree.childAt(node, i).handle,
            debugOnBuild: widget.debugOnBuild,
          ),
      ],
    );
  }

  Widget _buildErrorBoundaryFallbackChildren(UpbTree tree, UpbNode node) {
    final vp = tree.viewportPtr;
    final count = tree.childCount(node);
    if (count <= 0) {
      return const SizedBox.shrink();
    }
    final wantFallback = widget.controller.isErroredBoundary(node.id(vp));
    final selected = <UpbNode>[];
    for (var i = 0; i < count; i++) {
      final child = tree.childAt(node, i);
      final isFallback =
          NodeType.fromValue(child.type(vp)) == NodeType.fallback;
      if (isFallback == wantFallback) {
        selected.add(child);
      }
    }
    if (selected.isEmpty) {
      return const SizedBox.shrink();
    }
    if (selected.length == 1) {
      return NodeWidget(
        key: ValueKey<int>(selected.first.handle),
        controller: widget.controller,
        handle: selected.first.handle,
        debugOnBuild: widget.debugOnBuild,
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (final child in selected)
          NodeWidget(
            key: ValueKey<int>(child.handle),
            controller: widget.controller,
            handle: child.handle,
            debugOnBuild: widget.debugOnBuild,
          ),
      ],
    );
  }

  Widget _buildOverlaySurfaceChildren(
    UpbTree tree,
    UpbNode node,
    TextDirection dir,
  ) {
    final vp = tree.viewportPtr;
    final nodeType = NodeType.fromValue(node.type(vp)) ?? NodeType.box;
    if ((nodeType == NodeType.dialog || nodeType == NodeType.drawer) &&
        (isAetherOverlayBackdropScrimColor(vp, node) ||
            aetherOverlayChildProvidesOwnSurface(tree, vp, node, nodeType))) {
      return _buildFallbackTreeChildren(tree, node);
    }
    final solverChildren = queryAetherLayoutChildren(vp, node.handle);
    if (solverChildren != null) {
      return buildAetherFlexContainer(
        controller: widget.controller,
        containerHandle: node.handle,
        textDirection: dir,
        debugOnBuild: widget.debugOnBuild,
      );
    }
    return _buildFallbackTreeChildren(tree, node);
  }

  String _resolveOwningFormId(UpbTree tree, UpbNode start) {
    final vp = tree.viewportPtr;
    if (vp == 0 || !tree.isValid(start)) {
      return '';
    }
    final explicit = start.formId(vp);
    if (explicit.isNotEmpty) {
      return explicit;
    }
    var cur = start;
    while (tree.isValid(cur)) {
      if (SemanticTag.fromValue(cur.semanticTag(vp)) == SemanticTag.form) {
        return cur.id(vp);
      }
      cur = tree.parentOf(cur);
    }
    return '';
  }

  List<ClientAction> _ancestorFormSubmitActions(UpbTree tree, UpbNode start) {
    final vp = tree.viewportPtr;
    if (vp != 0 && tree.isValid(start)) {
      final explicit = start.formId(vp);
      if (explicit.isNotEmpty) {
        final targetForm = tree.findById(explicit);
        if (targetForm.isValid) {
          final submit = _actionsMatching(tree, targetForm, const <String>{
            'onSubmit',
            'submit',
          });
          if (submit.isNotEmpty) {
            return submit;
          }
        }
      }
    }
    var cur = tree.parentOf(start);
    while (tree.isValid(cur)) {
      final submit = _actionsMatching(tree, cur, const <String>{
        'onSubmit',
        'submit',
      });
      if (submit.isNotEmpty) {
        return submit;
      }
      cur = tree.parentOf(cur);
    }
    return const <ClientAction>[];
  }

  bool _submitFormForNode(
    UpbTree tree,
    UpbNode node,
    String slotKey,
    BuildContext context, {
    List<ClientAction> primaryActions = const <ClientAction>[],
    Map<String, Object?>? event,
  }) {
    final formId = _resolveOwningFormId(tree, node);
    final isValid = widget.controller.validateForm(formId, context: context);
    if (!isValid) {
      return false;
    }
    final store = widget.controller.stateStore;
    final formKeyName = formId.isEmpty ? 'default' : formId;
    final fields = widget.controller.collectFormData(formId);
    store.writeGated(
      key: '__form_$formKeyName',
      value: encodeAetherFormPayloadJson(fields),
      source: StateWriteSource.layoutCommand,
      isTrusted: store.isRouteTrusted,
    );
    final encType = resolveAetherEffectiveFormEncType(tree, node);
    final actions = primaryActions.isNotEmpty
        ? primaryActions
        : _ancestorFormSubmitActions(tree, node);
    if (actions.isNotEmpty) {
      final pending = _fireActions(
        actions,
        slotKey,
        context,
        event: event,
        formEncType: encType,
      );
      unawaited(
        Future.wait(pending).whenComplete(() {
          if (!widget.controller.isDisposed) {
            widget.controller.agentTools.onFormSubmitted(formKeyName);
          }
        }),
      );
    } else if (!widget.controller.isDisposed) {
      // An agent tool waiting for the user to submit this form.
      widget.controller.agentTools.onFormSubmitted(formKeyName);
    }
    return true;
  }

  EdgeInsets? _resolveOptionalCssPadding(
    int vp,
    UpbNode node,
    TextDirection dir,
  ) {
    final isRtl = dir == TextDirection.rtl;
    double? readSide(bool hasDp, double dp, String tokenKey) {
      if (hasDp) {
        return dp;
      }
      return resolveAetherTokenDimensionDp(tokenKey);
    }

    final top = readSide(
      node.hasLayoutStylePaddingTopDp(vp),
      node.layoutStylePaddingTopDp(vp),
      node.layoutStylePaddingTopTokenKey(vp),
    );
    final bottom = readSide(
      node.hasLayoutStylePaddingBottomDp(vp),
      node.layoutStylePaddingBottomDp(vp),
      node.layoutStylePaddingBottomTokenKey(vp),
    );
    var left = readSide(
      node.hasLayoutStylePaddingLeftDp(vp),
      node.layoutStylePaddingLeftDp(vp),
      node.layoutStylePaddingLeftTokenKey(vp),
    );
    var right = readSide(
      node.hasLayoutStylePaddingRightDp(vp),
      node.layoutStylePaddingRightDp(vp),
      node.layoutStylePaddingRightTokenKey(vp),
    );
    final start = readSide(
      node.hasLayoutStylePaddingStartDp(vp),
      node.layoutStylePaddingStartDp(vp),
      node.layoutStylePaddingStartTokenKey(vp),
    );
    final end = readSide(
      node.hasLayoutStylePaddingEndDp(vp),
      node.layoutStylePaddingEndDp(vp),
      node.layoutStylePaddingEndTokenKey(vp),
    );
    if (start != null) {
      if (isRtl) {
        right = start;
      } else {
        left = start;
      }
    }
    if (end != null) {
      if (isRtl) {
        left = end;
      } else {
        right = end;
      }
    }
    if (top == null && bottom == null && left == null && right == null) {
      return null;
    }
    return EdgeInsets.fromLTRB(
      math.max(0.0, left ?? 0.0),
      math.max(0.0, top ?? 0.0),
      math.max(0.0, right ?? 0.0),
      math.max(0.0, bottom ?? 0.0),
    );
  }

  EdgeInsets _resolveInputPadding(
    int vp,
    UpbNode node,
    int renderFlags,
    TextDirection dir,
  ) {
    if ((renderFlags & RenderFlags.styleMaskPadding) != 0) {
      return _resolveOptionalCssPadding(vp, node, dir) ?? EdgeInsets.zero;
    }
    final isCompactCssHeight =
        (node.hasLayoutStyleHeightDp(vp) &&
            node.layoutStyleHeightDp(vp) > 0 &&
            node.layoutStyleHeightDp(vp) <= 30.0) ||
        (node.hasLayoutStyleMaxHeightDp(vp) &&
            node.layoutStyleMaxHeightDp(vp) > 0 &&
            node.layoutStyleMaxHeightDp(vp) <= 30.0);
    // No CSS padding: Material 3's 16dp side insets (`_buildInputNode` draws
    // the outlined box around them).
    return isCompactCssHeight
        ? const EdgeInsets.symmetric(horizontal: 10, vertical: 0)
        : const EdgeInsets.symmetric(horizontal: 16, vertical: 8);
  }

  Widget _buildTextNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
  }) {
    _clearOwnedRecognizers();
    final vp = tree.viewportPtr;
    final mqSize = MediaQuery.maybeSizeOf(context);
    final buttonContentColor = _ButtonScope.maybeOf(context);
    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      styleNode: styleNode,
      isDark: isDark,
      isHighContrast: isHighContrast,
      fallbackColor: buttonContentColor,
      viewportWidth: mqSize?.width ?? 390.0,
      viewportHeight: mqSize?.height ?? 844.0,
    );
    void handleRunTap(List<ClientAction> actions) {
      if (mounted) {
        _fireActions(actions, _controlSlotId(node, vp), context);
      }
    }

    if (isAetherContentEditable(node.contentEditable(vp))) {
      final slotKey = _controlSlotId(node, vp);
      final pad = _resolveOptionalCssPadding(vp, styleNode, dir);
      return ContentEditableText(
        controller: widget.controller,
        handle: node.handle,
        slotKey: slotKey,
        textStyle: typo.style,
        textAlign: typo.textAlign,
        textDirection: dir,
        padding: pad,
        onInputValue: (val) {
          if (!mounted) {
            return;
          }
          final actions = _actionsMatching(tree, node, const <String>{
            'onInput',
            'input',
          });
          if (actions.isNotEmpty) {
            _fireActions(
              actions,
              slotKey,
              context,
              event: <String, Object?>{'value': val},
            );
          }
        },
        onChangeValue: (val) {
          if (!mounted) {
            return;
          }
          final actions = _actionsMatching(tree, node, const <String>{
            'onChange',
            'change',
          });
          if (actions.isNotEmpty) {
            _fireActions(
              actions,
              slotKey,
              context,
              event: <String, Object?>{'value': val},
            );
          }
        },
      );
    }

    final hasIndicator = typo.hasTruncationIndicator(tree, node);
    final needsCustomTruncation =
        hasIndicator ||
        typo.truncation == TextTruncation.start ||
        typo.truncation == TextTruncation.middle ||
        typo.truncation == TextTruncation.endAtWord;
    final hasAutoSize = typo.autoSize != null && typo.autoSize!.hasAny;
    final isFade = typo.isFadeTruncation;

    final usesDryHost = needsCustomTruncation || hasAutoSize || isFade;
    Widget textWidget;
    if (usesDryHost) {
      textWidget = _RichTextView(
        tree: tree,
        node: node,
        typo: typo,
        dir: dir,
        onRunTap: handleRunTap,
      );
    } else {
      final span = typo.buildTextSpan(
        tree: tree,
        node: node,
        ownedRecognizers: _ownedRecognizers,
        onRunTap: handleRunTap,
      );
      Widget richText(InlineSpan text) => RichText(
        text: text,
        textAlign: typo.textAlign,
        textDirection: dir,
        maxLines: typo.maxLines,
        overflow: typo.overflow,
        softWrap: typo.softWrap,
        locale: typo.style.locale,
      );
      // A `color` transition track (the text's, or that of the ancestor it
      // inherits its color from) animates the color it draws (§17.3).
      final baseColor = typo.style.color;
      final colorTiming = baseColor == null
          ? null
          : resolveTextColorTiming(node, vp);
      textWidget = colorTiming == null
          ? richText(span)
          : TextColorTransition(
              target: baseColor!,
              timing: colorTiming,
              reduceMotion: () {
                final store = widget.controller.stateStore;
                if (store.isDisposed) {
                  return false;
                }
                final v = store.getString('sys.reduce_motion');
                return v == 'true' || v == '1' || v == 'reduce';
              },
              builder: (c) => richText(
                c == baseColor ? span : recolorTextSpan(span, baseColor, c),
              ),
            );
    }
    final pad = _resolveOptionalCssPadding(vp, styleNode, dir);
    if (pad != null) {
      textWidget = Padding(padding: pad, child: textWidget);
    }
    if (typo.userSelectable) {
      textWidget = NodeSelectableText(child: textWidget);
      if (usesDryHost) {
        textWidget = _DryTextHost(
          typo: typo,
          plainText: typo.plainRenderedText(tree, node),
          dir: dir,
          padding: pad,
          child: textWidget,
        );
      }
    }
    return textWidget;
  }

  bool _activateFocusedNode({
    required UpbTree tree,
    required UpbNode node,
    required NodeType nodeType,
    required String slotKey,
    required BuildContext context,
  }) {
    final vp = tree.viewportPtr;
    if (vp == 0 || !tree.isValid(node)) {
      return false;
    }
    if (nodeType == NodeType.checkbox ||
        nodeType == NodeType.switchVariant ||
        nodeType == NodeType.radioButton) {
      if (node.readOnly(vp)) {
        return false;
      }
      final store = widget.controller.stateStore;
      final isTrusted = store.isRouteTrusted;
      final rawKey = node.inputStateKey(vp);
      final effKey = rawKey.isNotEmpty
          ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
          : '';
      final boundVal = effKey.isNotEmpty ? store.getString(effKey) : null;
      final textVal = node.textValue(vp);
      final radioTargetVal = textVal.isNotEmpty ? textVal : 'true';
      final rawRole = node.a11yRole(vp).trim().toLowerCase();
      final isRadio =
          nodeType == NodeType.radioButton ||
          rawRole == 'radio' ||
          rawRole == 'radiobutton';
      final curChecked = isRadio
          ? (boundVal != null
                ? boundVal == radioTargetVal
                : (node.hasChecked(vp) && node.checked(vp)))
          : (boundVal != null
                ? (boundVal == 'true' || boundVal == '1')
                : ((node.hasChecked(vp) && node.checked(vp)) ||
                      textVal == 'true' ||
                      textVal == '1'));
      final nextChecked = isRadio ? true : !curChecked;
      if (rawKey.isNotEmpty) {
        store.writeGated(
          key: rawKey,
          value: isRadio ? radioTargetVal : (nextChecked ? 'true' : 'false'),
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
      final changeActions = _actionsMatching(tree, node, const <String>{
        'onChange',
        'onTap',
        'onClick',
      });
      if (changeActions.isNotEmpty) {
        _fireActions(
          changeActions,
          slotKey,
          context,
          event: <String, Object?>{
            'value': isRadio ? radioTargetVal : nextChecked,
            'checked': nextChecked,
          },
        );
      }
      return true;
    }
    final toggledPopover = widget.controller.performPopoverTargetAction(node);
    final tapActions = _actionsMatching(tree, node, const <String>{
      'onTap',
      'onClick',
      'onPress',
      'tap',
      'click',
      'press',
    });
    if (tapActions.isNotEmpty) {
      _fireActions(tapActions, slotKey, context);
      return true;
    }
    if (toggledPopover) {
      return true;
    }
    final linkUrl = nodeType != NodeType.image ? node.url(vp) : '';
    if (linkUrl.isNotEmpty) {
      _dispatchLinkUrlNavigation(node, vp, linkUrl, context);
      return true;
    }
    if (nodeType == NodeType.button) {
      final btnType = ButtonType.fromValue(node.buttonType(vp));
      if (btnType == ButtonType.reset) {
        widget.controller.resetForm(_resolveOwningFormId(tree, node));
        return true;
      }
      if (btnType == ButtonType.submit) {
        _submitFormForNode(tree, node, slotKey, context);
        return true;
      }
    }
    return false;
  }

  Widget _buildButtonNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final disabled = node.disabled(vp);
    final tapActions = _actionsMatching(tree, node, const <String>{
      'onTap',
      'onClick',
      'onPress',
      'tap',
      'click',
      'press',
    });
    final linkUrl = node.url(vp);
    final btnType = ButtonType.fromValue(node.buttonType(vp));
    final isSubmitBtn = btnType == ButtonType.submit;
    final isResetBtn = btnType == ButtonType.reset;
    var contentColor = resolveAetherButtonContentColor(
      viewportPtr: vp,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (styleNode.handle != node.handle) {
      if (styleNode.hasLayoutStyleTextStyleColorArgb(vp)) {
        contentColor = Color(styleNode.layoutStyleTextStyleColorArgb(vp));
      } else if (styleNode.layoutStyleTextStyleColorTokenKey(vp).isNotEmpty) {
        contentColor =
            resolveAetherTokenColor(
              styleNode.layoutStyleTextStyleColorTokenKey(vp),
              dark: isDark,
              highContrast: isHighContrast,
            ) ??
            contentColor;
      }
    }
    Widget content;
    final solverChildren = queryAetherLayoutChildren(vp, node.handle);
    if (solverChildren != null && solverChildren.isNotEmpty) {
      content = buildAetherFlexContainer(
        controller: widget.controller,
        containerHandle: node.handle,
        textDirection: dir,
        debugOnBuild: widget.debugOnBuild,
      );
    } else {
      final Widget inner;
      if (tree.childCount(node) > 0) {
        inner = _buildFallbackTreeChildren(
          tree,
          node,
          defaultAxis: Axis.horizontal,
        );
      } else {
        _clearOwnedRecognizers();
        final typo = ResolvedTypography.resolve(
          tree: tree,
          node: node,
          styleNode: styleNode,
          isDark: isDark,
          isHighContrast: isHighContrast,
          fallbackColor: contentColor,
        );
        // A typed size has no geometry of its own: the theme's
        // `.ae-button-<size>` sizes the button through its style.
        final effectiveStyle = typo.style;
        final rawLabel = tree.renderedText(node);
        final fallbackLabel = rawLabel.isNotEmpty ? rawLabel : node.label(vp);
        inner = Text(
          typo.applyTransform(fallbackLabel),
          style: effectiveStyle,
          textAlign: TextAlign.center,
          textDirection: dir,
        );
      }
      final isCompactCssHeight =
          (styleNode.hasLayoutStyleHeightDp(vp) &&
              styleNode.layoutStyleHeightDp(vp) > 0 &&
              styleNode.layoutStyleHeightDp(vp) <= 30.0) ||
          (styleNode.hasLayoutStyleMaxHeightDp(vp) &&
              styleNode.layoutStyleMaxHeightDp(vp) > 0 &&
              styleNode.layoutStyleMaxHeightDp(vp) <= 30.0);
      final defaultPad = EdgeInsets.symmetric(
        horizontal: 16,
        vertical: isCompactCssHeight ? 0.0 : 8.0,
      );
      final pad = _resolveOptionalCssPadding(vp, styleNode, dir) ?? defaultPad;
      content = Padding(
        padding: pad,
        child: Center(widthFactor: 1.0, heightFactor: 1.0, child: inner),
      );
    }

    if (contentColor != null) {
      content = _ButtonScope(contentColor: contentColor, child: content);
    }

    if (disabled || styleNode.layoutStylePointerEvents(vp) == 2) {
      return IgnorePointer(child: content);
    }

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        widget.controller.performPopoverTargetAction(node);
        if (isResetBtn) {
          widget.controller.resetForm(_resolveOwningFormId(tree, node));
          if (tapActions.isNotEmpty) {
            _fireActions(tapActions, slotKey, context);
          }
          return;
        }
        if (isSubmitBtn) {
          _submitFormForNode(
            tree,
            node,
            slotKey,
            context,
            primaryActions: tapActions,
          );
          return;
        }
        if (tapActions.isNotEmpty) {
          _fireActions(tapActions, slotKey, context);
        } else if (linkUrl.isNotEmpty) {
          _dispatchLinkUrlNavigation(node, vp, linkUrl, context);
        }
      },
      child: MouseRegion(
        cursor:
            resolveAetherCssCursor(
              CssCursor.fromValue(styleNode.layoutStyleCursor(vp)),
            ) ??
            SystemMouseCursors.click,
        child: content,
      ),
    );
  }

  Widget _buildInputNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = RuntimeController.fieldStateKey(node, vp);
    final fieldName = node.formFieldName(vp);
    final owningFormId = fieldName.isNotEmpty
        ? widget.controller.owningFormIdFor(node)
        : '';
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty ? store.getString(effKey) : null;
    final seededUnboundVal = rawKey.isEmpty && fieldName.isNotEmpty
        ? (widget.controller.getFormFieldValue(owningFormId, fieldName) ??
              store.getString(
                StateWriteGate.controlReadKey(
                  key: fieldName,
                  isTrusted: isTrusted,
                ),
              ))
        : null;
    final initialText = boundVal ?? seededUnboundVal ?? node.textValue(vp);

    final tc = widget.controller.textControllerFor(slotKey, initialText);
    final fn = widget.controller.focusNodeFor(slotKey);
    if (boundVal != null && tc.text != boundVal) {
      tc.value = tc.value.copyWith(
        text: boundVal,
        selection: TextSelection.collapsed(offset: boundVal.length),
        composing: TextRange.empty,
      );
    } else if (rawKey.isEmpty && seededUnboundVal == null) {
      // A computed `value` (no state key to bind): follow it when what it
      // reads changes, as Android and iOS do, but never under the user's
      // cursor.
      final computed = node.textValue(vp);
      if (widget.controller.unboundFieldValueChanged(slotKey, computed) &&
          !fn.hasFocus &&
          tc.text != computed) {
        tc.value = tc.value.copyWith(
          text: computed,
          selection: TextSelection.collapsed(offset: computed.length),
          composing: TextRange.empty,
        );
      }
    }

    final disabled = node.disabled(vp);
    final readOnly = node.readOnly(vp);
    final multiline = node.inputMultiline(vp);
    final placeholder = node.inputPlaceholder(vp);
    final inputConfig = resolveAetherInputConfig(vp, node);
    final inputType = inputConfig.inputType;
    final syncTrigger = SyncTriggerType.fromValue(node.inputSyncTrigger(vp));
    final debounceMs = node.inputSyncDebounceMs(vp);

    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      styleNode: styleNode,
      isDark: isDark,
      isHighContrast: isHighContrast,
      fallbackColor: _ButtonScope.maybeOf(context),
    );

    if (inputType == InputType.file) {
      return FileInputControl(
        controller: widget.controller,
        node: node,
        isDark: isDark,
        isHighContrast: isHighContrast,
        textStyle: typo.style,
        onChanged: (uris) {
          if (!mounted) {
            return;
          }
          final actions = _actionsMatching(tree, node, const <String>{
            'onChange',
            'onInput',
          });
          if (actions.isNotEmpty) {
            _fireActions(
              actions,
              slotKey,
              context,
              event: <String, Object?>{'value': uris},
            );
          }
        },
      );
    }

    void commitText(String value, {required bool isSubmit}) {
      if (rawKey.isNotEmpty) {
        store.writeGated(
          key: rawKey,
          value: value,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      } else if (fieldName.isNotEmpty) {
        widget.controller.setFormFieldValue(owningFormId, fieldName, value);
      }
      if (!mounted) {
        return;
      }
      if (isSubmit || widget.controller.validationErrorFor(slotKey) != null) {
        final err = evaluateAetherNodeValidation(
          tree: tree,
          node: node,
          value: value,
          evaluateExpr: widget.controller.actionDispatcher.evaluateExpr,
        );
        widget.controller.setValidationError(
          slotKey,
          err,
          nodeHandle: node.handle,
        );
        if (isSubmit && err != null && err.isNotEmpty) {
          final invalidActions = _actionsMatching(tree, node, const <String>{
            'onInvalid',
            'invalid',
            'on_invalid',
            'ACTION_TRIGGER_ON_INVALID',
          });
          if (invalidActions.isNotEmpty) {
            _fireActions(
              invalidActions,
              slotKey,
              context,
              userGesture: false,
              event: <String, Object?>{
                'value': value,
                'validationMessage': err,
              },
            );
          }
          return;
        }
      }
      final event = <String, Object?>{'value': value};
      final triggers = isSubmit
          ? const <String>{'onSubmit', 'onChange'}
          : const <String>{'onChange', 'onInput'};
      final actions = _actionsMatching(tree, node, triggers);
      if (isSubmit) {
        // The keyboard's enter / done key is an Enter key press, which
        // `onKeyDown` / `onKeyUp` handlers (`e.key === 'Enter'`) observe.
        final keyActions = _actionsMatching(tree, node, const <String>{
          'onKeyDown',
          'onKeyUp',
        });
        if (keyActions.isNotEmpty) {
          _fireActions(
            keyActions,
            slotKey,
            context,
            event: <String, Object?>{
              'key': 'Enter',
              'code': 'Enter',
              'value': value,
            },
          );
        }
        if (actions.isEmpty && keyActions.isEmpty) {
          _submitFormForNode(tree, node, slotKey, context, event: event);
          return;
        }
      }
      if (actions.isNotEmpty) {
        _fireActions(
          actions,
          slotKey,
          context,
          event: event,
          formEncType: isSubmit
              ? resolveAetherEffectiveFormEncType(tree, node)
              : 0,
        );
      }
    }

    final maxLength = node.maxLength(vp);
    final labelText = node.label(vp);
    final ambientDir = Directionality.maybeOf(context) ?? TextDirection.ltr;
    final inputPadding = _resolveInputPadding(
      vp,
      node,
      tree.renderFlags(node),
      ambientDir,
    );
    final stackAlignment = switch (typo.textAlign) {
      TextAlign.center => Alignment.center,
      TextAlign.right => Alignment.centerRight,
      TextAlign.end => AlignmentDirectional.centerEnd,
      TextAlign.left => Alignment.centerLeft,
      _ => AlignmentDirectional.centerStart,
    };
    final cursorColor =
        typo.style.color ??
        resolveAetherTokenColor(
          'color-primary',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFF2563EB);
    final subtleColor =
        resolveAetherTokenColor(
          'color-text-subtle',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFF9AA0A6) : const Color(0xFF747775));

    Widget innerEditor = Stack(
      alignment: stackAlignment,
      children: <Widget>[
        if (placeholder.isNotEmpty && tc.text.isEmpty)
          ExcludeSemantics(
            child: IgnorePointer(
              child: Text(
                placeholder,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                textAlign: typo.textAlign,
                style: typo.style.copyWith(color: subtleColor),
              ),
            ),
          ),
        EditableText(
          key: widget.controller.editableTextKeyFor(slotKey),
          controller: tc,
          focusNode: fn,
          readOnly:
              readOnly ||
              disabled ||
              inputConfig.suppressKeyboard ||
              inputConfig.isPickerKind,
          autofocus: node.autoFocus(vp),
          obscureText: inputConfig.obscureText,
          keyboardType: inputConfig.keyboardType,
          textInputAction: inputConfig.textInputAction,
          textCapitalization: inputConfig.textCapitalization,
          autofillHints: inputConfig.autofillHints,
          autocorrect: inputConfig.autocorrect,
          enableSuggestions: inputConfig.enableSuggestions,
          textAlign: typo.textAlign,
          maxLines: multiline
              ? (node.visibleLineCount(vp) > 0
                    ? node.visibleLineCount(vp)
                    : null)
              : 1,
          inputFormatters: maxLength > 0
              ? <TextInputFormatter>[
                  LengthLimitingTextInputFormatter(maxLength),
                ]
              : null,
          style: typo.style,
          cursorColor: cursorColor,
          backgroundCursorColor: const Color(0xFF9E9E9E),
          onChanged: (value) {
            setState(() {});
            if (syncTrigger == SyncTriggerType.onCommit) {
              return;
            }
            if (debounceMs > 0) {
              _inputDebounceTimer?.cancel();
              _inputDebounceTimer = Timer(
                Duration(milliseconds: debounceMs),
                () {
                  if (mounted) {
                    commitText(value, isSubmit: false);
                  }
                },
              );
            } else {
              commitText(value, isSubmit: false);
            }
          },
          onSubmitted: (value) => commitText(value, isSubmit: true),
        ),
      ],
    );

    if (inputType == InputType.search &&
        tc.text.isNotEmpty &&
        !disabled &&
        !readOnly) {
      innerEditor = Row(
        children: <Widget>[
          Expanded(child: innerEditor),
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () {
              tc.clear();
              setState(() {});
              commitText('', isSubmit: false);
            },
            child: Padding(
              padding: const EdgeInsets.only(left: 6),
              child: Text('×', style: typo.style.copyWith(color: subtleColor)),
            ),
          ),
        ],
      );
    }

    Widget field = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        if (disabled) {
          return;
        }
        if (inputConfig.isPickerKind && !readOnly) {
          showAetherValuePickerModal(
            controller: widget.controller,
            inputType: inputType,
            currentValue: tc.text,
            minIso8601: node.minValueIso8601(vp),
            maxIso8601: node.maxValueIso8601(vp),
            isDark: isDark,
            onCommit: (nextVal) {
              tc.value = TextEditingValue(
                text: nextVal,
                selection: TextSelection.collapsed(offset: nextVal.length),
              );
              if (mounted) {
                setState(() {});
              }
              commitText(nextVal, isSubmit: false);
            },
          );
          return;
        }
        fn.requestFocus();
      },
      child: Padding(padding: inputPadding, child: innerEditor),
    );
    // An unstyled field (no CSS background, border or padding: no `size` and
    // no app class) is Material 3's outlined field, as on Android: a 4dp
    // outline, 16dp side insets, and at least 56dp tall unless CSS sets its
    // height. Web draws its own default `<input>`, iOS its rounded border.
    final inputFlags = tree.renderFlags(node);
    final isUnstyledField =
        (inputFlags &
            (RenderFlags.styleMaskPadding |
                RenderFlags.styleMaskBorder |
                RenderFlags.styleMaskBorderSides |
                RenderFlags.hasBackgroundColor)) ==
        0;
    if (isUnstyledField) {
      final hasCssHeight =
          node.hasLayoutStyleHeightDp(vp) && node.layoutStyleHeightDp(vp) > 0;
      field = Container(
        constraints: hasCssHeight ? null : const BoxConstraints(minHeight: 56),
        alignment: multiline
            ? AlignmentDirectional.topStart
            : AlignmentDirectional.centerStart,
        decoration: BoxDecoration(
          color: isDark ? const Color(0xFF0B0F19) : const Color(0xFFFFFFFF),
          border: Border.all(
            // The Aether theme's `outline` (`color.border-hover`), as Android.
            color: isDark ? const Color(0xFF334155) : const Color(0xFFCBD5E1),
          ),
          borderRadius: BorderRadius.circular(4),
        ),
        child: field,
      );
    }

    final colWidthDp = resolveAetherVisibleColumnWidthDp(
      viewportPtr: vp,
      node: node,
      renderFlags: tree.renderFlags(node),
      textStyle: typo.style,
      textDirection: ambientDir,
      horizontalPaddingDp: inputPadding.horizontal,
    );
    if (colWidthDp != null) {
      field = SizedBox(width: colWidthDp, child: field);
    }

    final datalistId = node.datalistId(vp);
    final suggestions = (_isFocused && datalistId.isNotEmpty)
        ? aetherDatalistSuggestions(
            aetherDatalistOptionValues(tree, node),
            tc.text,
          )
        : const <String>[];
    final validationError = widget.controller.validationErrorFor(slotKey);

    if (labelText.isNotEmpty ||
        suggestions.isNotEmpty ||
        (validationError != null && validationError.isNotEmpty)) {
      field = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          if (labelText.isNotEmpty) ...<Widget>[
            Text(
              labelText,
              style: typo.style.copyWith(
                fontSize: (typo.style.fontSize ?? 14) * 0.85,
              ),
            ),
            const SizedBox(height: 4),
          ],
          field,
          if (suggestions.isNotEmpty) ...<Widget>[
            const SizedBox(height: 4),
            Wrap(
              spacing: 6,
              runSpacing: 4,
              children: <Widget>[
                for (final item in suggestions)
                  GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: () {
                      tc.value = TextEditingValue(
                        text: item,
                        selection: TextSelection.collapsed(offset: item.length),
                      );
                      setState(() {});
                      commitText(item, isSubmit: false);
                    },
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        color: isDark
                            ? const Color(0xFF1E293B)
                            : const Color(0xFFF1F5F9),
                        borderRadius: const BorderRadius.all(
                          Radius.circular(6),
                        ),
                      ),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 8,
                          vertical: 4,
                        ),
                        child: Text(
                          item,
                          style: typo.style.copyWith(
                            fontSize: (typo.style.fontSize ?? 14) * 0.85,
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ],
          if (validationError != null &&
              validationError.isNotEmpty) ...<Widget>[
            const SizedBox(height: 4),
            Text(
              validationError,
              style: typo.style.copyWith(
                fontSize: (typo.style.fontSize ?? 14) * 0.8,
                color:
                    resolveAetherTokenColor(
                      'color-error',
                      dark: isDark,
                      highContrast: isHighContrast,
                    ) ??
                    const Color(0xFFDC2626),
              ),
            ),
          ],
        ],
      );
    }

    if (disabled) {
      return Opacity(opacity: 0.5, child: IgnorePointer(child: field));
    }
    return field;
  }

  Widget _buildToggleControl({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
    required _ToggleKind kind,
  }) {
    final vp = tree.viewportPtr;
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = RuntimeController.fieldStateKey(node, vp);
    final fieldName = node.formFieldName(vp);
    final owningFormId = fieldName.isNotEmpty
        ? widget.controller.owningFormIdFor(node)
        : '';
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty
        ? store.getString(effKey)
        : (fieldName.isNotEmpty
              ? (widget.controller.getFormFieldValue(owningFormId, fieldName) ??
                    store.getString(
                      StateWriteGate.controlReadKey(
                        key: fieldName,
                        isTrusted: isTrusted,
                      ),
                    ))
              : null);
    final disabled = node.disabled(vp) || node.readOnly(vp);

    final textVal = node.textValue(vp);
    final radioTargetVal = textVal.isNotEmpty ? textVal : 'true';

    final isChecked = switch (kind) {
      _ToggleKind.radio =>
        boundVal != null
            ? boundVal == radioTargetVal
            : (node.hasChecked(vp) && node.checked(vp)),
      _ =>
        boundVal != null
            ? (boundVal == 'true' || boundVal == '1')
            : ((node.hasChecked(vp) && node.checked(vp)) ||
                  textVal == 'true' ||
                  textVal == '1'),
    };

    void handleToggle(bool next) {
      if (disabled) {
        return;
      }
      final nextStr = kind == _ToggleKind.radio
          ? radioTargetVal
          : (next ? 'true' : 'false');
      if (rawKey.isNotEmpty) {
        store.writeGated(
          key: rawKey,
          value: nextStr,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      } else if (fieldName.isNotEmpty) {
        widget.controller.setFormFieldValue(
          owningFormId,
          fieldName,
          nextStr,
          nodeHandle: node.handle,
        );
      }
      final actions = _actionsMatching(tree, node, const <String>{
        'onChange',
        'onTap',
        'onClick',
      });
      if (actions.isNotEmpty) {
        // Android `InteractionEvent.of("value" to newVal, "checked" to newVal)`.
        final checked = kind == _ToggleKind.radio ? true : next;
        _fireActions(
          actions,
          slotKey,
          context,
          event: <String, Object?>{
            'value': kind == _ToggleKind.radio ? radioTargetVal : checked,
            'checked': checked,
          },
        );
      }
    }

    final explicitAccent = resolveAetherNodeAccentColor(
      viewportPtr: vp,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    final activeColor =
        explicitAccent ??
        resolveAetherTokenColor(
          'color-primary',
          dark: isDark,
          highContrast: isHighContrast,
        );
    final uncheckedBorderColor =
        resolveAetherTokenColor(
          'color-border-hover',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        resolveAetherTokenColor(
          'color-border',
          dark: isDark,
          highContrast: isHighContrast,
        );
    final inactiveTrackColor = resolveAetherTokenColor(
      'color-surface-container',
      dark: isDark,
      highContrast: isHighContrast,
    );
    final checkColor = explicitAccent != null
        ? (explicitAccent.computeLuminance() > 0.5
              ? const Color(0xFF000000)
              : const Color(0xFFFFFFFF))
        : resolveAetherTokenColor(
            'color-on-primary',
            dark: isDark,
            highContrast: isHighContrast,
          );

    final control = switch (kind) {
      _ToggleKind.checkbox => NodeCheckbox(
        value: isChecked,
        onChanged: disabled ? null : handleToggle,
        activeColor: activeColor,
        inactiveColor: uncheckedBorderColor,
        checkColor: checkColor,
        excludeSemantics: true,
      ),
      _ToggleKind.switchControl => NodeSwitch(
        value: isChecked,
        onChanged: disabled ? null : handleToggle,
        activeColor: activeColor,
        inactiveColor: inactiveTrackColor,
        excludeSemantics: true,
      ),
      _ToggleKind.radio => NodeRadio(
        selected: isChecked,
        onSelected: disabled ? null : () => handleToggle(true),
        activeColor: activeColor,
        inactiveColor: uncheckedBorderColor,
        excludeSemantics: true,
      ),
    };

    final labelText = node.label(vp);
    if (labelText.isEmpty) {
      return control;
    }
    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: disabled ? null : () => handleToggle(!isChecked),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          control,
          const SizedBox(width: 8),
          Flexible(child: Text(labelText, style: typo.style)),
        ],
      ),
    );
  }

  Widget _buildSliderControl({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = RuntimeController.fieldStateKey(node, vp);
    final fieldName = node.formFieldName(vp);
    final owningFormId = fieldName.isNotEmpty
        ? widget.controller.owningFormIdFor(node)
        : '';
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty
        ? store.getString(effKey)
        : (fieldName.isNotEmpty
              ? (widget.controller.getFormFieldValue(owningFormId, fieldName) ??
                    store.getString(
                      StateWriteGate.controlReadKey(
                        key: fieldName,
                        isTrusted: isTrusted,
                      ),
                    ))
              : null);
    final disabled = node.disabled(vp) || node.readOnly(vp);

    final min = node.hasMinValueNumber(vp) ? node.minValueNumber(vp) : 0.0;
    final rawMax = node.hasMaxValueNumber(vp) ? node.maxValueNumber(vp) : 100.0;
    final max = rawMax > min ? rawMax : min + 1.0;
    final step = node.hasValueStep(vp) && node.valueStep(vp) > 0
        ? node.valueStep(vp)
        : null;
    final divisions = step != null
        ? ((max - min) / step).round().clamp(1, 10000)
        : null;

    final parsed = double.tryParse(boundVal ?? node.textValue(vp)) ?? min;
    final value = parsed.clamp(min, max);
    final activeColor =
        resolveAetherNodeAccentColor(
          viewportPtr: vp,
          node: node,
          isDark: isDark,
          isHighContrast: isHighContrast,
        ) ??
        resolveAetherTokenColor(
          'color-primary',
          dark: isDark,
          highContrast: isHighContrast,
        );
    final inactiveColor = resolveAetherTokenColor(
      'color-surface-container',
      dark: isDark,
      highContrast: isHighContrast,
    );

    final rangeEndKey = node.sliderRangeEndKey(vp);
    if (rangeEndKey.isNotEmpty) {
      final minDistance = node.hasSliderMinDistance(vp)
          ? node.sliderMinDistance(vp)
          : 0.0;
      final effEndKey = StateWriteGate.controlReadKey(
        key: rangeEndKey,
        isTrusted: isTrusted,
      );
      final rawEnd = double.tryParse(store.getString(effEndKey) ?? '') ?? max;
      final (clampedStart, clampedEnd) = RangeSliderMath.clampRange(
        start: value,
        end: rawEnd,
        min: min,
        max: max,
        step: step ?? 0.0,
        minDistance: minDistance,
        movedStart: false,
      );
      return NodeRangeSlider(
        start: clampedStart,
        end: clampedEnd,
        min: min,
        max: max,
        step: step ?? 0.0,
        minDistance: minDistance,
        activeColor: activeColor,
        inactiveColor: inactiveColor,
        onChanged: disabled
            ? null
            : (ns, ne) {
                if (rawKey.isNotEmpty) {
                  final fmtS = cBridgeReadString(
                    (ob, bc) => core.c_aether_js_number_to_string(ns, ob, bc),
                    core.c_aether_read_result_bytes,
                  );
                  store.writeGated(
                    key: rawKey,
                    value: fmtS,
                    source: StateWriteSource.layoutCommand,
                    isTrusted: isTrusted,
                  );
                }
                final fmtE = cBridgeReadString(
                  (ob, bc) => core.c_aether_js_number_to_string(ne, ob, bc),
                  core.c_aether_read_result_bytes,
                );
                store.writeGated(
                  key: rangeEndKey,
                  value: fmtE,
                  source: StateWriteSource.layoutCommand,
                  isTrusted: isTrusted,
                );
                final actions = _actionsMatching(tree, node, const <String>{
                  'onInput',
                });
                if (actions.isNotEmpty) {
                  _fireActions(
                    actions,
                    slotKey,
                    context,
                    event: <String, Object?>{'start': ns, 'end': ne},
                  );
                }
              },
        onChangeEnd: disabled
            ? null
            : (ns, ne) {
                final actions = _actionsMatching(tree, node, const <String>{
                  'onChange',
                });
                if (actions.isNotEmpty) {
                  _fireActions(
                    actions,
                    slotKey,
                    context,
                    event: <String, Object?>{'start': ns, 'end': ne},
                  );
                }
              },
      );
    }

    return NodeSlider(
      value: value,
      min: min,
      max: max,
      divisions: divisions,
      activeColor: activeColor,
      inactiveColor: inactiveColor,
      excludeSemantics: true,
      onChanged: disabled
          ? null
          : (next) {
              if (rawKey.isNotEmpty || fieldName.isNotEmpty) {
                final formatted = cBridgeReadString(
                  (ob, bc) => core.c_aether_js_number_to_string(next, ob, bc),
                  core.c_aether_read_result_bytes,
                );
                if (rawKey.isNotEmpty) {
                  store.writeGated(
                    key: rawKey,
                    value: formatted,
                    source: StateWriteSource.layoutCommand,
                    isTrusted: isTrusted,
                  );
                } else {
                  widget.controller.setFormFieldValue(
                    owningFormId,
                    fieldName,
                    formatted,
                    nodeHandle: node.handle,
                  );
                }
              }
              final actions = _actionsMatching(tree, node, const <String>{
                'onInput',
              });
              if (actions.isNotEmpty) {
                _fireActions(
                  actions,
                  slotKey,
                  context,
                  event: <String, Object?>{'value': next},
                );
              }
            },
      onChangeEnd: disabled
          ? null
          : (next) {
              final actions = _actionsMatching(tree, node, const <String>{
                'onChange',
              });
              if (actions.isNotEmpty) {
                _fireActions(
                  actions,
                  slotKey,
                  context,
                  event: <String, Object?>{'value': next},
                );
              }
            },
    );
  }

  Widget _buildPickerControl({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required UpbNode styleNode,
    required NodeType nodeType,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = RuntimeController.fieldStateKey(node, vp);
    final fieldName = node.formFieldName(vp);
    final owningFormId = fieldName.isNotEmpty
        ? widget.controller.owningFormIdFor(node)
        : '';
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty
        ? store.getString(effKey)
        : (fieldName.isNotEmpty
              ? (widget.controller.getFormFieldValue(owningFormId, fieldName) ??
                    store.getString(
                      StateWriteGate.controlReadKey(
                        key: fieldName,
                        isTrusted: isTrusted,
                      ),
                    ))
              : null);
    final textVal = node.textValue(vp);
    final disabled = node.disabled(vp) || node.readOnly(vp);

    final allowMultiple = node.allowsMultipleSelection(vp);
    final options = readAetherSelectOptions(vp, node);
    final defaultSelected = options
        .where((o) => o.isSelected)
        .map((o) => o.value)
        .firstOrNull;
    final validValues = options.map((o) => o.value).toSet();

    final candidate =
        boundVal ?? (textVal.isNotEmpty ? textVal : defaultSelected);
    final String? currentSelection;
    if (allowMultiple && candidate != null && candidate.contains(',')) {
      currentSelection = candidate;
    } else {
      currentSelection = (candidate != null && validValues.contains(candidate))
          ? candidate
          : (options.isNotEmpty ? options.first.value : candidate);
    }

    void selectValue(String next) {
      if (disabled) {
        return;
      }
      if (rawKey.isNotEmpty) {
        store.writeGated(
          key: rawKey,
          value: next,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      } else if (fieldName.isNotEmpty) {
        widget.controller.setFormFieldValue(
          owningFormId,
          fieldName,
          next,
          nodeHandle: node.handle,
        );
      }
      final actions = _actionsMatching(tree, node, const <String>{'onChange'});
      if (actions.isNotEmpty) {
        _fireActions(
          actions,
          slotKey,
          context,
          event: <String, Object?>{'value': next},
        );
      }
    }

    final String selectedLabel;
    if (options.isNotEmpty) {
      if (allowMultiple &&
          currentSelection != null &&
          currentSelection.contains(',')) {
        final chosenSet = currentSelection
            .split(',')
            .map((s) => s.trim())
            .where((s) => s.isNotEmpty)
            .toSet();
        selectedLabel = options
            .where((o) => chosenSet.contains(o.value))
            .map((o) => o.label.isNotEmpty ? o.label : o.value)
            .join(', ');
      } else {
        selectedLabel =
            options
                .where((o) => o.value == currentSelection)
                .map((o) => o.label)
                .firstOrNull ??
            '';
      }
    } else {
      final placeholder = node.inputPlaceholder(vp);
      selectedLabel = (currentSelection != null && currentSelection.isNotEmpty)
          ? currentSelection
          : (placeholder.isNotEmpty
                ? placeholder
                : (nodeType == NodeType.datePicker ? 'YYYY-MM-DD' : ''));
    }

    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      styleNode: styleNode,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    final renderFlags = tree.renderFlags(node);
    final styleRenderFlags = tree.renderFlags(styleNode);
    final hasOwnBoxStyle =
        node.style(vp) != 0 ||
        styleNode.handle != node.handle &&
            (styleRenderFlags &
                    (RenderFlags.hasBackgroundColor |
                        RenderFlags.styleMaskBorder |
                        RenderFlags.styleMaskBorderSides |
                        RenderFlags.styleMaskBackgroundGradient)) !=
                0 ||
        (renderFlags &
                (RenderFlags.hasBackgroundColor |
                    RenderFlags.styleMaskBorder |
                    RenderFlags.styleMaskBorderSides |
                    RenderFlags.styleMaskBackgroundGradient)) !=
            0;
    final borderColor =
        resolveAetherTokenColor(
          'color-border',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFFC4C7C5);
    final bgColor =
        resolveAetherTokenColor(
          'color-surface',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF));
    final iconColor =
        typo.style.color ??
        (isDark ? const Color(0xFFF8FAFC) : const Color(0xFF0F172A));
    final isCupertino = isAetherCupertinoPlatform(context);
    final isCompactDateOrTime = isCupertino && nodeType == NodeType.datePicker;
    final platterBg = isCupertino
        ? (isDark ? const Color(0xFF1E293B) : const Color(0xFFF1F5F9))
        : bgColor;
    final accentColor =
        resolveAetherTokenColor(
          'color-primary',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFF007AFF);
    final dir = Directionality.maybeOf(context) ?? TextDirection.ltr;
    final explicitPadding =
        ((renderFlags | styleRenderFlags) & RenderFlags.styleMaskPadding) != 0
        ? _resolveOptionalCssPadding(vp, styleNode, dir)
        : null;
    final explicitH = styleNode.hasLayoutStyleHeightDp(vp)
        ? styleNode.layoutStyleHeightDp(vp)
        : (node.hasLayoutStyleHeightDp(vp) ? node.layoutStyleHeightDp(vp) : -1);
    final explicitMaxH = styleNode.hasLayoutStyleMaxHeightDp(vp)
        ? styleNode.layoutStyleMaxHeightDp(vp)
        : (node.hasLayoutStyleMaxHeightDp(vp)
              ? node.layoutStyleMaxHeightDp(vp)
              : -1);
    final isCompactCssH =
        (explicitH > 0 && explicitH <= 30.0) ||
        (explicitMaxH > 0 && explicitMaxH <= 30.0);
    final effectivePadding =
        explicitPadding ??
        EdgeInsets.symmetric(horizontal: 10, vertical: isCompactCssH ? 0 : 8);

    Widget content = Padding(
      padding: effectivePadding,
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: <Widget>[
            Flexible(
              child: Text(
                selectedLabel,
                style: isCompactDateOrTime
                    ? typo.style.copyWith(
                        color: accentColor,
                        fontWeight: FontWeight.w500,
                      )
                    : typo.style,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            if (!isCompactDateOrTime) ...<Widget>[
              const SizedBox(width: 8),
              CustomPaint(
                size: const Size(12, 12),
                painter: _ChevronDownPainter(
                  color: isCupertino ? accentColor : iconColor,
                ),
              ),
            ],
          ],
        ),
      ),
    );

    if (!hasOwnBoxStyle) {
      content = DecoratedBox(
        decoration: BoxDecoration(
          color: platterBg,
          border: isCupertino ? null : Border.all(color: borderColor),
          borderRadius: BorderRadius.all(Radius.circular(isCupertino ? 8 : 6)),
        ),
        child: content,
      );
    }

    final hasOptionGroups = options.any((o) => o.groupLabel.isNotEmpty);
    void openOptionsSheet() {
      showAetherSelectOptionsModal(
        controller: widget.controller,
        options: options,
        initialSelection: currentSelection ?? '',
        allowMultiple: allowMultiple,
        isDark: isDark,
        onSelect: selectValue,
      );
    }

    Widget control = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onLongPress: (disabled || options.isEmpty) ? null : openOptionsSheet,
      onTap: disabled
          ? null
          : () {
              if (options.isEmpty) {
                if (nodeType == NodeType.datePicker) {
                  showAetherValuePickerModal(
                    controller: widget.controller,
                    inputType: InputType.date,
                    currentValue: currentSelection ?? '',
                    minIso8601: node.minValueIso8601(vp),
                    maxIso8601: node.maxValueIso8601(vp),
                    isDark: isDark,
                    onCommit: selectValue,
                  );
                }
                return;
              }
              if (allowMultiple || hasOptionGroups) {
                openOptionsSheet();
                return;
              }
              final enabledOpts = options.where((o) => o.enabled).toList();
              if (enabledOpts.isEmpty) {
                return;
              }
              final idx = enabledOpts.indexWhere(
                (o) => o.value == currentSelection,
              );
              final nextOpt = enabledOpts[(idx + 1) % enabledOpts.length];
              selectValue(nextOpt.value);
            },
      child: content,
    );
    if (disabled && (renderFlags & RenderFlags.hasOpacity) == 0) {
      control = Opacity(opacity: 0.38, child: IgnorePointer(child: control));
    }
    return control;
  }

  Widget _buildSegmentedControl({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = RuntimeController.fieldStateKey(node, vp);
    final fieldName = node.formFieldName(vp);
    final owningFormId = fieldName.isNotEmpty
        ? widget.controller.owningFormIdFor(node)
        : '';
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty
        ? store.getString(effKey)
        : (fieldName.isNotEmpty
              ? (widget.controller.getFormFieldValue(owningFormId, fieldName) ??
                    store.getString(
                      StateWriteGate.controlReadKey(
                        key: fieldName,
                        isTrusted: isTrusted,
                      ),
                    ))
              : null);
    final textVal = node.textValue(vp);
    final disabled = node.disabled(vp) || node.readOnly(vp);

    final count = node.selectOptionsCount(vp);
    if (count <= 0) {
      return const SizedBox.shrink();
    }

    final segments = <({String value, String label, bool enabled})>[];
    String? firstVal;
    String? selectedVal;
    for (var i = 0; i < count; i++) {
      final label = node.selectOptionsLabel(vp, i);
      final rawOptVal = node.selectOptionsValue(vp, i);
      final optVal = rawOptVal.isNotEmpty ? rawOptVal : label;
      firstVal ??= optVal;
      if (node.selectOptionsIsSelected(vp, i)) {
        selectedVal ??= optVal;
      }
      segments.add((
        value: optVal,
        label: label,
        enabled: !node.selectOptionsDisabled(vp, i),
      ));
    }

    final active =
        boundVal ??
        (textVal.isNotEmpty ? textVal : null) ??
        selectedVal ??
        firstVal!;
    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    final explicitAccent = resolveAetherNodeAccentColor(
      viewportPtr: vp,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    final borderColor =
        resolveAetherTokenColor(
          'color-border-hover',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFF747775);
    final activeBg =
        explicitAccent ??
        (isDark ? const Color(0xFF1E3A8A) : const Color(0xFFD3E3FD));
    final activeFg =
        (explicitAccent != null
            ? (explicitAccent.computeLuminance() > 0.5
                  ? const Color(0xFF000000)
                  : const Color(0xFFFFFFFF))
            : null) ??
        (isDark ? const Color(0xFFF8FAFC) : const Color(0xFF0F172A));
    final hasExplicitTextColor =
        ((tree.typoHi(node) >>> 46) & 0x3) != 0 ||
        node.hasLayoutStyleTextStyleColorArgb(vp) ||
        node.layoutStyleTextStyleColorTokenKey(vp).isNotEmpty;
    final inactiveFg = hasExplicitTextColor
        ? (typo.style.color ?? const Color(0xFF475569))
        : (resolveAetherTokenColor(
                'color-text-muted',
                dark: isDark,
                highContrast: isHighContrast,
              ) ??
              (isDark ? const Color(0xFF94A3B8) : const Color(0xFF475569)));
    final hasExplicitFontSize =
        ((tree.typoHi(node) >>> 42) & 0x3) != 0 ||
        node.hasLayoutStyleTextStyleFontSizeDp(vp);
    final baseLabelStyle = typo.style.copyWith(
      fontSize: hasExplicitFontSize ? typo.style.fontSize : 13,
    );

    final isCompactSegH =
        (node.hasLayoutStyleHeightDp(vp) &&
            node.layoutStyleHeightDp(vp) > 0 &&
            node.layoutStyleHeightDp(vp) <= 30.0) ||
        (node.hasLayoutStyleMaxHeightDp(vp) &&
            node.layoutStyleMaxHeightDp(vp) > 0 &&
            node.layoutStyleMaxHeightDp(vp) <= 30.0);

    // `CupertinoSlidingSegmentedControl` cannot disable individual segments
    // (its thumb would move onto a rejected segment), so per-segment disabled
    // options keep the pill rendering below, which honors them.
    if (isAetherCupertinoPlatform(context) &&
        segments.length >= 2 &&
        segments.every((s) => s.enabled)) {
      final children = <String, Widget>{
        for (final seg in segments)
          seg.value: Padding(
            padding: EdgeInsets.symmetric(
              horizontal: 10,
              vertical: isCompactSegH ? 0 : 6,
            ),
            child: Text(
              seg.label,
              textAlign: TextAlign.center,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: baseLabelStyle.copyWith(
                fontWeight: seg.value == active
                    ? FontWeight.w600
                    : (typo.style.fontWeight ?? FontWeight.w400),
                color: seg.value == active ? activeFg : inactiveFg,
              ),
            ),
          ),
      };
      if (children.length >= 2) {
        return Opacity(
          opacity: disabled ? 0.5 : 1.0,
          child: IgnorePointer(
            ignoring: disabled,
            child: SizedBox(
              width: double.infinity,
              child: CupertinoSlidingSegmentedControl<String>(
                groupValue: children.containsKey(active)
                    ? active
                    : segments.first.value,
                thumbColor:
                    explicitAccent ??
                    (isDark
                        ? const Color(0xFF334155)
                        : const Color(0xFFFFFFFF)),
                backgroundColor: isDark
                    ? const Color(0xFF1E293B)
                    : const Color(0xFFE2E8F0),
                children: children,
                onValueChanged: (next) {
                  if (next == null || disabled) {
                    return;
                  }
                  if (rawKey.isNotEmpty) {
                    store.writeGated(
                      key: rawKey,
                      value: next,
                      source: StateWriteSource.layoutCommand,
                      isTrusted: isTrusted,
                    );
                  } else if (fieldName.isNotEmpty) {
                    widget.controller.setFormFieldValue(
                      owningFormId,
                      fieldName,
                      next,
                      nodeHandle: node.handle,
                    );
                  }
                  final actions = _actionsMatching(tree, node, const <String>{
                    'onChange',
                  });
                  if (actions.isNotEmpty) {
                    _fireActions(
                      actions,
                      slotKey,
                      context,
                      event: <String, Object?>{'value': next},
                    );
                  }
                },
              ),
            ),
          ),
        );
      }
    }

    Widget pill = DecoratedBox(
      decoration: BoxDecoration(
        border: Border.all(color: borderColor),
        borderRadius: const BorderRadius.all(Radius.circular(20)),
      ),
      child: ClipRRect(
        borderRadius: const BorderRadius.all(Radius.circular(20)),
        child: Row(
          children: <Widget>[
            for (final seg in segments)
              Expanded(
                child: Semantics(
                  container: true,
                  excludeSemantics: true,
                  button: true,
                  inMutuallyExclusiveGroup: true,
                  selected: seg.value == active,
                  enabled: !disabled && seg.enabled,
                  label: seg.label,
                  onTap: (disabled || !seg.enabled)
                      ? null
                      : () {
                          if (rawKey.isNotEmpty) {
                            store.writeGated(
                              key: rawKey,
                              value: seg.value,
                              source: StateWriteSource.layoutCommand,
                              isTrusted: isTrusted,
                            );
                          } else if (fieldName.isNotEmpty) {
                            widget.controller.setFormFieldValue(
                              owningFormId,
                              fieldName,
                              seg.value,
                              nodeHandle: node.handle,
                            );
                          }
                          final actions = _actionsMatching(
                            tree,
                            node,
                            const <String>{'onChange'},
                          );
                          if (actions.isNotEmpty) {
                            _fireActions(
                              actions,
                              slotKey,
                              context,
                              event: <String, Object?>{'value': seg.value},
                            );
                          }
                        },
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: (disabled || !seg.enabled)
                        ? null
                        : () {
                            if (rawKey.isNotEmpty) {
                              store.writeGated(
                                key: rawKey,
                                value: seg.value,
                                source: StateWriteSource.layoutCommand,
                                isTrusted: isTrusted,
                              );
                            } else if (fieldName.isNotEmpty) {
                              widget.controller.setFormFieldValue(
                                owningFormId,
                                fieldName,
                                seg.value,
                                nodeHandle: node.handle,
                              );
                            }
                            final actions = _actionsMatching(
                              tree,
                              node,
                              const <String>{'onChange'},
                            );
                            if (actions.isNotEmpty) {
                              _fireActions(
                                actions,
                                slotKey,
                                context,
                                event: <String, Object?>{'value': seg.value},
                              );
                            }
                          },
                    child: ColoredBox(
                      color: seg.value == active
                          ? activeBg
                          : const Color(0x00000000),
                      child: Center(
                        child: Padding(
                          padding: EdgeInsets.symmetric(
                            horizontal: 12,
                            vertical: isCompactSegH ? 0 : 8,
                          ),
                          child: Text(
                            seg.label,
                            textAlign: TextAlign.center,
                            style: baseLabelStyle.copyWith(
                              fontWeight: seg.value == active
                                  ? FontWeight.w600
                                  : (typo.style.fontWeight ?? FontWeight.w400),
                              color: seg.value == active
                                  ? activeFg
                                  : inactiveFg,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
    if (disabled && (tree.renderFlags(node) & RenderFlags.hasOpacity) == 0) {
      pill = Opacity(opacity: 0.38, child: IgnorePointer(child: pill));
    }
    return pill;
  }

  List<int> _logicalScrollItemHandles(
    UpbTree tree,
    UpbNode scrollNode,
    LazyScrollPlan? plan,
  ) {
    if (plan != null && plan.isLazy && plan.items.isNotEmpty) {
      return <int>[
        for (final item in plan.items)
          if (!item.isPlaceholder) item.node.handle,
      ];
    }
    final vp = tree.viewportPtr;
    final directCount = tree.childCount(scrollNode);
    if (directCount <= 0) {
      return const <int>[];
    }
    if (directCount == 1) {
      final only = tree.childAt(scrollNode, 0);
      final onlyType = NodeType.fromValue(only.type(vp));
      if (onlyType == NodeType.each ||
          onlyType == NodeType.box ||
          onlyType == NodeType.stack) {
        final innerCount = tree.childCount(only);
        if (innerCount > 0) {
          return <int>[
            for (var i = 0; i < innerCount; i++) tree.childAt(only, i).handle,
          ];
        }
      }
    }
    final out = <int>[];
    for (var i = 0; i < directCount; i++) {
      final child = tree.childAt(scrollNode, i);
      if (NodeType.fromValue(child.type(vp)) == NodeType.each) {
        final eachCount = tree.childCount(child);
        for (var j = 0; j < eachCount; j++) {
          out.add(tree.childAt(child, j).handle);
        }
      } else {
        out.add(child.handle);
      }
    }
    return out;
  }

  List<({int index, double contentOffset, double extent})>
  _collectCurrentScrollItems({
    required ScrollController sc,
    required Axis axis,
  }) {
    if (!sc.hasClients) {
      return const <({int index, double contentOffset, double extent})>[];
    }
    return collectRenderedScrollItems(
      scrollRootContext: _scrollBoundsRootKey.currentContext,
      position: sc.position,
      axis: axis,
    );
  }

  /// Writes `scroll_offset_key` / `scroll_progress_key` (§13) from [sc] on the
  /// next frame, at most once per frame, never as an action.
  void _scheduleScrollLink(
    ScrollController sc,
    String offsetKey,
    String progressKey,
  ) {
    if ((offsetKey.isEmpty && progressKey.isEmpty) || _scrollLinkPending) {
      return;
    }
    _scrollLinkPending = true;
    SchedulerBinding.instance.scheduleFrameCallback((_) {
      _scrollLinkPending = false;
      if (!mounted || widget.controller.isDisposed || !sc.hasClients) {
        return;
      }
      final pos = sc.position;
      if (!pos.hasContentDimensions) {
        return;
      }
      final link = ScrollPrimitives.scrollLink(
        pos.pixels - pos.minScrollExtent,
        0,
        pos.maxScrollExtent - pos.minScrollExtent,
      );
      if (_lastScrollLink == link) {
        return;
      }
      _lastScrollLink = link;
      final store = widget.controller.stateStore;
      String fmt(double v) => v == v.roundToDouble() ? '${v.toInt()}' : '$v';
      if (offsetKey.isNotEmpty) {
        store.writeGated(
          key: offsetKey,
          value: fmt(link.$1),
          source: StateWriteSource.layoutCommand,
          isTrusted: store.isRouteTrusted,
        );
      }
      if (progressKey.isNotEmpty) {
        store.writeGated(
          key: progressKey,
          value: fmt(link.$2),
          source: StateWriteSource.layoutCommand,
          isTrusted: store.isRouteTrusted,
        );
      }
    });
    SchedulerBinding.instance.scheduleFrame();
  }

  void _syncScrollActiveItemState({
    required ScrollController sc,
    required Axis axis,
    required ScrollSnapMode snapMode,
    required String activeItemKey,
  }) {
    if (activeItemKey.isEmpty ||
        widget.controller.isDisposed ||
        !sc.hasClients) {
      return;
    }
    final items = _collectCurrentScrollItems(sc: sc, axis: axis);
    if (items.isEmpty) {
      return;
    }
    final pos = sc.position;
    final activeIdx = ScrollPrimitives.activeItem(
      items: <({int index, double startInViewport, double size})>[
        for (final it in items)
          (
            index: it.index,
            startInViewport: it.contentOffset - pos.pixels,
            size: it.extent,
          ),
      ],
      viewportSize: pos.viewportDimension,
      snapMode: snapMode,
    );
    if (activeIdx == null || activeIdx < 0) {
      return;
    }
    final store = widget.controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final readKey = StateWriteGate.controlReadKey(
      key: activeItemKey,
      isTrusted: isTrusted,
    );
    final nextStr = '$activeIdx';
    if (store.getString(readKey) != nextStr) {
      store.writeGated(
        key: activeItemKey,
        value: nextStr,
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
  }

  Map<String, Object?> _buildScrollEventPayload(
    ScrollMetrics metrics,
    bool isHorizontal,
  ) {
    final rootBox = _scrollBoundsRootKey.currentContext?.findRenderObject();
    final boxSize = (rootBox is RenderBox && rootBox.hasSize)
        ? rootBox.size
        : Size(
            isHorizontal ? metrics.viewportDimension : 0.0,
            isHorizontal ? 0.0 : metrics.viewportDimension,
          );
    final mainContent = metrics.maxScrollExtent + metrics.viewportDimension;
    final payload = <String, Object?>{
      'scrollX': isHorizontal ? metrics.pixels : 0.0,
      'scrollY': isHorizontal ? 0.0 : metrics.pixels,
      'contentWidth': isHorizontal ? mainContent : boxSize.width,
      'contentHeight': isHorizontal ? boxSize.height : mainContent,
      'viewportWidth': boxSize.width,
      'viewportHeight': boxSize.height,
    };
    if (_registeredScrollSlotKey.isNotEmpty) {
      final sc = widget.controller.scrollControllerFor(
        _registeredScrollSlotKey,
      );
      if (sc.hasClients) {
        final items = _collectCurrentScrollItems(
          sc: sc,
          axis: isHorizontal ? Axis.horizontal : Axis.vertical,
        );
        if (items.isNotEmpty) {
          payload['itemCount'] = items.length;
          final vp = widget.controller.viewportPtr;
          final node = UpbNode(widget.handle);
          final snapMode = vp != 0 && widget.controller.tree.isValid(node)
              ? (ScrollSnapMode.fromValue(node.scrollSnapMode(vp)) ??
                    ScrollSnapMode.unspecified)
              : ScrollSnapMode.unspecified;
          payload['itemIndex'] = ScrollPrimitives.activeItemInContent(
            items: <(double, double)>[
              for (final it in items)
                (it.contentOffset, it.contentOffset + it.extent),
            ],
            viewportStart: metrics.pixels,
            viewportEnd: metrics.pixels + metrics.viewportDimension,
            snapMode: snapMode,
          );
        }
      }
    }
    return payload;
  }

  void _checkScrollEndReached({
    required ScrollMetrics metrics,
    required UpbTree tree,
    required UpbNode node,
    required String slotKey,
    required BuildContext context,
    required double threshold,
    required String isLoadingKey,
  }) {
    if (metrics.maxScrollExtent <= 0) {
      _wasScrollEndReached = false;
      _lastEndReachedMaxExtent = 0.0;
      return;
    }
    if (metrics.maxScrollExtent > _lastEndReachedMaxExtent + 1.0) {
      _wasScrollEndReached = false;
    }
    _lastEndReachedMaxExtent = metrics.maxScrollExtent;

    final nowReached = threshold <= 1.0
        ? metrics.pixels >= metrics.maxScrollExtent * threshold
        : metrics.extentAfter <= threshold;
    if (!nowReached) {
      _wasScrollEndReached = false;
      return;
    }
    if (_wasScrollEndReached) {
      return;
    }
    final store = widget.controller.stateStore;
    if (isLoadingKey.isNotEmpty) {
      final readKey = StateWriteGate.controlReadKey(
        key: isLoadingKey,
        isTrusted: store.isRouteTrusted,
      );
      final loadingVal = store.getString(readKey);
      if (loadingVal == 'true' || loadingVal == '1') {
        return;
      }
    }
    _wasScrollEndReached = true;
    final endActions = _actionsMatching(tree, node, const <String>{
      'onEndReached',
    });
    if (endActions.isNotEmpty) {
      _fireActions(endActions, slotKey, context, userGesture: false);
    }
  }

  Widget _buildScrollView({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required TextDirection dir,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final isHorizontal =
        StackDirection.fromValue(node.layoutStyleDirection(vp)) ==
        StackDirection.horizontal;
    final axis = isHorizontal ? Axis.horizontal : Axis.vertical;
    final initialOffset = isHorizontal
        ? (node.hasInitialScrollX(vp) ? node.initialScrollX(vp) : 0.0)
        : (node.hasInitialScrollY(vp) ? node.initialScrollY(vp) : 0.0);
    final sc = widget.controller.scrollControllerFor(
      slotKey,
      initialOffset: initialOffset,
    );

    final isVirtualized =
        node.hasScrollVirtualized(vp) && node.scrollVirtualized(vp);
    final rawItemHeight = node.scrollItemHeight(vp);
    final scrollItemHeight = rawItemHeight > 0 ? rawItemHeight.toDouble() : 0.0;
    final rawOverscan = node.scrollOverscanCount(vp);
    final scrollOverscanCount = rawOverscan > 0 ? rawOverscan : 0;
    final cacheExtent = scrollOverscanCount > 0
        ? (scrollItemHeight > 0.0 ? scrollItemHeight : 72.0) *
              scrollOverscanCount
        : null;

    final snapMode =
        ScrollSnapMode.fromValue(node.scrollSnapMode(vp)) ??
        ScrollSnapMode.unspecified;
    final snapDecel =
        ScrollSnapDeceleration.fromValue(node.scrollSnapDeceleration(vp)) ??
        ScrollSnapDeceleration.unspecified;
    final overscrollMode =
        ScrollOverscrollMode.fromValue(node.scrollOverscrollMode(vp)) ??
        ScrollOverscrollMode.unspecified;
    final rawEndThreshold = node.scrollEndReachedThreshold(vp);
    final endThreshold = rawEndThreshold > 0.0 ? rawEndThreshold : 0.8;
    final isLoadingKey = node.scrollIsLoadingKey(vp);
    final refreshActions = !isHorizontal
        ? _actionsMatching(tree, node, const <String>{'onRefresh'})
        : const <ClientAction>[];
    final isRefreshing = refreshActions.isNotEmpty && node.scrollRefreshing(vp);
    if (!isRefreshing &&
        _refreshCompleter != null &&
        !_refreshCompleter!.isCompleted) {
      _refreshCompleter!.complete();
      _refreshCompleter = null;
    }
    final activeItemKey = node.scrollActiveItemStateKey(vp);
    final scrollOffsetKey = node.scrollOffsetKey(vp);
    final scrollProgressKey = node.scrollProgressKey(vp);
    final indicatorVisible = node.scrollIndicatorVisible(vp);
    final disableNestedScroll =
        node.hasDisableNestedScroll(vp) && node.disableNestedScroll(vp);
    final useSafeAreaInsets =
        node.hasSafeAreaScrollInsets(vp) && node.safeAreaScrollInsets(vp);
    // A collapsing header's scroll view (§13): its content starts below the
    // expanded header and scrolls under it; the header follows its controller.
    final collapsingScope = CollapsingHeaderScope.forScroll(
      context,
      node.handle,
    );
    final headerInset = collapsingScope == null || isHorizontal
        ? EdgeInsets.zero
        : EdgeInsets.only(top: collapsingScope.inset);
    final safePadding =
        (useSafeAreaInsets ? MediaQuery.paddingOf(context) : EdgeInsets.zero) +
        headerInset;
    if (collapsingScope != null && !isHorizontal) {
      final model = collapsingScope.model;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) {
          model.attach(sc);
        }
      });
    }

    final basePhysics = switch (overscrollMode) {
      ScrollOverscrollMode.never => const ClampingScrollPhysics(),
      ScrollOverscrollMode.always => const BouncingScrollPhysics(
        parent: AlwaysScrollableScrollPhysics(),
      ),
      ScrollOverscrollMode.ifContentScrolls =>
        isAetherCupertinoPlatform(context)
            ? const BouncingScrollPhysics()
            : const ClampingScrollPhysics(),
      _ => null,
    };

    final mqSize = MediaQuery.maybeSizeOf(context);
    final ancestorScroll = Scrollable.maybeOf(context);
    final inUnboundedVertical =
        ancestorScroll != null &&
        axisDirectionToAxis(ancestorScroll.axisDirection) == Axis.vertical;
    final plan = planAetherLazyScroll(
      viewportPtr: vp,
      scrollView: node,
      viewportWidthDp: mqSize?.width ?? 0.0,
      viewportHeightDp: mqSize?.height ?? 0.0,
      isVirtualized: isVirtualized,
      isHorizontal: isHorizontal,
      inUnboundedVerticalScroll: inUnboundedVertical,
      wasLazy: _wasLazyScroll,
    );
    if (plan != null && plan.isLazy) {
      _wasLazyScroll = true;
    }

    final snappedPhysics = snapMode != ScrollSnapMode.unspecified
        ? SnapScrollPhysics(
            snapMode: snapMode,
            deceleration: snapDecel,
            axis: axis,
            scrollRootKey: _scrollBoundsRootKey,
            fallbackItemExtent: scrollItemHeight > 0.0
                ? scrollItemHeight
                : null,
            parent: basePhysics,
          )
        : basePhysics;
    final effectivePhysics = refreshActions.isNotEmpty
        ? AlwaysScrollableScrollPhysics(parent: snappedPhysics)
        : snappedPhysics;

    if (_registeredScrollSlotKey != slotKey) {
      _unregisterScrollSlotOn(widget.controller);
      _registeredScrollSlotKey = slotKey;
    }
    widget.controller.registerScrollItemController(
      slotKey,
      itemCount: () {
        if (!mounted || widget.controller.isDisposed) {
          return 0;
        }
        final currentTree = widget.controller.tree;
        final currentNode = UpbNode(widget.handle);
        if (!currentTree.isValid(currentNode)) {
          return 0;
        }
        if (plan != null && plan.isLazy && plan.items.isNotEmpty) {
          return plan.items.length;
        }
        return _logicalScrollItemHandles(currentTree, currentNode, null).length;
      },
      scrollToItem: (rawIndex, alignStr, {required animated, durationMs}) {
        if (!mounted || widget.controller.isDisposed || !sc.hasClients) {
          return;
        }
        final alignCode = ScrollPrimitives.resolveAlign(alignStr, snapMode);
        final items = _collectCurrentScrollItems(sc: sc, axis: axis);
        final totalCount =
            (plan != null && plan.isLazy && plan.items.isNotEmpty)
            ? plan.items.length
            : (items.isNotEmpty
                  ? items.length
                  : _logicalScrollItemHandles(
                      widget.controller.tree,
                      UpbNode(widget.handle),
                      null,
                    ).length);
        final index = ScrollPrimitives.clampIndex(rawIndex, totalCount);
        if (index == null) {
          return;
        }
        final match = items.where((it) => it.index == index).firstOrNull;
        if (match != null) {
          final target = ScrollPrimitives.alignOffset(
            currentScrollOffset: sc.offset,
            maxScrollExtent: sc.position.maxScrollExtent,
            viewportSize: sc.position.viewportDimension,
            contentItemOffset: match.contentOffset,
            itemSize: match.extent,
            align: alignCode,
          );
          final dur = durationMs ?? (animated ? 250 : 0);
          if (dur > 0) {
            unawaited(
              sc.animateTo(
                target,
                duration: Duration(milliseconds: dur),
                curve: Curves.easeOutCubic,
              ),
            );
          } else {
            sc.jumpTo(target);
          }
          return;
        }
        if (index >= 0) {
          final estItem = scrollItemHeight > 0.0
              ? scrollItemHeight
              : (items.isNotEmpty && items.first.extent > 0.0
                    ? items.first.extent
                    : 56.0);
          final roughTarget = (index * estItem).clamp(
            0.0,
            sc.position.maxScrollExtent,
          );
          sc.jumpTo(roughTarget);
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (!mounted || widget.controller.isDisposed || !sc.hasClients) {
              return;
            }
            final refined = _collectCurrentScrollItems(
              sc: sc,
              axis: axis,
            ).where((it) => it.index == index).firstOrNull;
            if (refined != null) {
              final target = ScrollPrimitives.alignOffset(
                currentScrollOffset: sc.offset,
                maxScrollExtent: sc.position.maxScrollExtent,
                viewportSize: sc.position.viewportDimension,
                contentItemOffset: refined.contentOffset,
                itemSize: refined.extent,
                align: alignCode,
              );
              sc.jumpTo(target);
            }
          });
        }
      },
    );

    if (scrollOffsetKey.isNotEmpty || scrollProgressKey.isNotEmpty) {
      _scheduleScrollLink(sc, scrollOffsetKey, scrollProgressKey);
    }
    if (activeItemKey.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && !widget.controller.isDisposed && sc.hasClients) {
          _syncScrollActiveItemState(
            sc: sc,
            axis: axis,
            snapMode: snapMode,
            activeItemKey: activeItemKey,
          );
        }
      });
    }

    final Widget scrollable;
    if (plan != null && plan.isLazy && plan.items.isNotEmpty) {
      final isRtl = dir == TextDirection.rtl;
      final sp = plan.scrollPadding.resolve(isRtl: isRtl);
      final wp = plan.wrapperPadding.resolve(isRtl: isRtl);
      final combinedPadding = EdgeInsets.fromLTRB(
        sp.left + wp.left + safePadding.left,
        sp.top + wp.top + safePadding.top,
        sp.right + wp.right + safePadding.right,
        sp.bottom + wp.bottom + safePadding.bottom,
      );
      final hasPlaceholdersOrGaps = plan.items.any(
        (it) => it.isPlaceholder || it.topGapDp > 0,
      );

      scrollable = ListView.builder(
        controller: sc,
        scrollDirection: axis,
        physics: effectivePhysics,
        cacheExtent: cacheExtent,
        itemExtent: (scrollItemHeight > 0.0 && !hasPlaceholdersOrGaps)
            ? scrollItemHeight
            : null,
        padding: combinedPadding,
        itemCount: plan.items.length,
        itemBuilder: (context, index) {
          final item = plan.items[index];
          if (item.isPlaceholder) {
            if (tree.repeaterPending(item.container) > 0) {
              WidgetsBinding.instance.addPostFrameCallback((_) {
                if (mounted && !widget.controller.isDisposed) {
                  tree.materializeRepeater(item.container, 16);
                  setState(() {});
                }
              });
            }
            return SizedBox(
              height: scrollItemHeight > 0.0 ? scrollItemHeight : 24.0,
            );
          }
          Widget childWidget = NodeWidget(
            key: ValueKey<int>(item.node.handle),
            controller: widget.controller,
            handle: item.node.handle,
            debugOnBuild: widget.debugOnBuild,
          );
          if (scrollItemHeight > 0.0 && hasPlaceholdersOrGaps) {
            childWidget = SizedBox(
              height: scrollItemHeight,
              child: childWidget,
            );
          }
          if (plan.itemMaxWidthDp > 0) {
            // A centered column wrapper: the item is as wide as the column
            // allows, at most its cap, and centered like the eager column.
            childWidget = Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                constraints: BoxConstraints(maxWidth: plan.itemMaxWidthDp),
                child: SizedBox(width: double.infinity, child: childWidget),
              ),
            );
          }
          if (item.topGapDp > 0) {
            return Padding(
              padding: EdgeInsets.only(top: item.topGapDp),
              child: childWidget,
            );
          }
          return childWidget;
        },
      );
    } else if (isHorizontal && isVirtualized) {
      // Materialize repeaters inside horizontal virtualized lists and mount
      // a horizontal ListView.builder so off-screen items build lazily.
      final directCount = tree.childCount(node);
      for (var i = 0; i < directCount; i++) {
        final child = tree.childAt(node, i);
        if (NodeType.fromValue(child.type(vp)) == NodeType.each) {
          while (tree.repeaterPending(child) > 0) {
            tree.materializeRepeater(child, 64);
          }
        }
      }
      final horizHandles = _logicalScrollItemHandles(tree, node, null);
      final cssPad =
          _resolveOptionalCssPadding(vp, node, dir) ?? EdgeInsets.zero;
      final horizPad = cssPad + safePadding;
      final gap = node.hasLayoutStyleColumnGapDp(vp)
          ? node.layoutStyleColumnGapDp(vp)
          : (node.hasLayoutStyleGapDp(vp) ? node.layoutStyleGapDp(vp) : 0.0);
      scrollable = ListView.builder(
        controller: sc,
        scrollDirection: Axis.horizontal,
        physics: effectivePhysics,
        cacheExtent: cacheExtent,
        itemExtent: (scrollItemHeight > 0.0 && gap <= 0)
            ? scrollItemHeight
            : null,
        padding: horizPad,
        itemCount: horizHandles.length,
        itemBuilder: (context, index) {
          Widget childWidget = NodeWidget(
            key: ValueKey<int>(horizHandles[index]),
            controller: widget.controller,
            handle: horizHandles[index],
            debugOnBuild: widget.debugOnBuild,
          );
          if (scrollItemHeight > 0.0 && gap > 0) {
            childWidget = SizedBox(width: scrollItemHeight, child: childWidget);
          }
          if (index > 0 && gap > 0) {
            return Padding(
              padding: EdgeInsetsDirectional.only(start: gap),
              child: childWidget,
            );
          }
          return childWidget;
        },
      );
    } else {
      var innerFlex = buildAetherFlexContainer(
        controller: widget.controller,
        containerHandle: node.handle,
        textDirection: dir,
        scrollAxis: axis,
        scrollportBox: _scrollportBox,
        debugOnBuild: widget.debugOnBuild,
      );
      if (safePadding != EdgeInsets.zero) {
        innerFlex = Padding(padding: safePadding, child: innerFlex);
      }
      scrollable = ScrollportScope(
        box: _scrollportBox,
        padding: safePadding,
        child: SingleChildScrollView(
          controller: sc,
          scrollDirection: axis,
          physics: effectivePhysics,
          child: innerFlex,
        ),
      );
    }

    final decoratedScrollable = indicatorVisible
        ? RawScrollbar(
            controller: sc,
            thickness: 4.0,
            radius: const Radius.circular(2.0),
            child: scrollable,
          )
        : ScrollConfiguration(
            behavior: ScrollConfiguration.of(context)
                .copyWith(scrollbars: false),
            child: scrollable,
          );

    Widget scrollableChild = decoratedScrollable;
    if (refreshActions.isNotEmpty) {
      final scrollHandle = node.handle;
      final refreshIndicator = RefreshIndicator(
        onRefresh: () async {
          if (!mounted || widget.controller.isDisposed) return;
          final liveTree = widget.controller.tree;
          final liveNode = UpbNode(scrollHandle);
          if (!liveTree.isValid(liveNode)) return;
          final liveVp = liveTree.viewportPtr;
          if (liveNode.scrollRefreshing(liveVp)) return;
          final liveActions = _actionsMatching(
            liveTree,
            liveNode,
            const <String>{'onRefresh'},
          );
          if (liveActions.isEmpty) return;
          final futures = _fireActions(
            liveActions,
            slotKey,
            context,
            userGesture: true,
          );
          if (futures.isNotEmpty) {
            await Future.wait(futures);
          }
          if (!mounted || widget.controller.isDisposed) return;
          final afterTree = widget.controller.tree;
          if (afterTree.isValid(liveNode) &&
              liveNode.scrollRefreshing(afterTree.viewportPtr)) {
            if (_refreshCompleter != null && !_refreshCompleter!.isCompleted) {
              _refreshCompleter!.complete();
            }
            final completer = Completer<void>();
            _refreshCompleter = completer;
            await completer.future.timeout(
              const Duration(seconds: 30),
              onTimeout: () {},
            );
            if (identical(_refreshCompleter, completer)) {
              _refreshCompleter = null;
            }
          }
        },
        child: scrollableChild,
      );
      if (Localizations.of<MaterialLocalizations>(
            context,
            MaterialLocalizations,
          ) !=
          null) {
        scrollableChild = refreshIndicator;
      } else if (Localizations.maybeLocaleOf(context) != null) {
        scrollableChild = Localizations.override(
          context: context,
          delegates: const <LocalizationsDelegate<dynamic>>[
            DefaultMaterialLocalizations.delegate,
          ],
          child: refreshIndicator,
        );
      } else {
        scrollableChild = Localizations(
          locale: const Locale('en', 'US'),
          delegates: const <LocalizationsDelegate<dynamic>>[
            DefaultWidgetsLocalizations.delegate,
            DefaultMaterialLocalizations.delegate,
          ],
          child: refreshIndicator,
        );
      }
    }

    Widget result = NotificationListener<ScrollNotification>(
      onNotification: (notification) {
        if (notification.depth != 0) {
          return disableNestedScroll;
        }
        if (notification is UserScrollNotification &&
            notification.direction != ScrollDirection.idle) {
          widget.controller.scrollAutoAdvance.onUserInteraction(slotKey);
        }
        if (notification is ScrollStartNotification) {
          final startActions = _actionsMatching(tree, node, const <String>{
            'onScrollStart',
          });
          if (startActions.isNotEmpty) {
            _fireActions(
              startActions,
              slotKey,
              context,
              event: _buildScrollEventPayload(
                notification.metrics,
                isHorizontal,
              ),
              userGesture: notification.dragDetails != null,
            );
          }
        } else if (notification is ScrollUpdateNotification) {
          _scheduleScrollLink(sc, scrollOffsetKey, scrollProgressKey);
          final scrollActions = _actionsMatching(tree, node, const <String>{
            'onScroll',
          });
          if (scrollActions.isNotEmpty) {
            _fireActions(
              scrollActions,
              slotKey,
              context,
              event: _buildScrollEventPayload(
                notification.metrics,
                isHorizontal,
              ),
              userGesture: notification.dragDetails != null,
            );
          }
          if (activeItemKey.isNotEmpty) {
            _syncScrollActiveItemState(
              sc: sc,
              axis: axis,
              snapMode: snapMode,
              activeItemKey: activeItemKey,
            );
          }
          _checkScrollEndReached(
            metrics: notification.metrics,
            tree: tree,
            node: node,
            slotKey: slotKey,
            context: context,
            threshold: endThreshold,
            isLoadingKey: isLoadingKey,
          );
        } else if (notification is ScrollEndNotification) {
          final endScrollActions = _actionsMatching(tree, node, const <String>{
            'onScrollEnd',
          });
          if (endScrollActions.isNotEmpty) {
            _fireActions(
              endScrollActions,
              slotKey,
              context,
              event: _buildScrollEventPayload(
                notification.metrics,
                isHorizontal,
              ),
              userGesture: false,
            );
          }
          if (activeItemKey.isNotEmpty) {
            _syncScrollActiveItemState(
              sc: sc,
              axis: axis,
              snapMode: snapMode,
              activeItemKey: activeItemKey,
            );
          }
          _checkScrollEndReached(
            metrics: notification.metrics,
            tree: tree,
            node: node,
            slotKey: slotKey,
            context: context,
            threshold: endThreshold,
            isLoadingKey: isLoadingKey,
          );
        }
        return disableNestedScroll;
      },
      child: scrollableChild,
    );

    final fadeStartDp = node.scrollFadeStartDp(vp);
    final fadeEndDp = node.scrollFadeEndDp(vp);
    if (fadeStartDp > 0.0 || fadeEndDp > 0.0) {
      final isRtl = dir == TextDirection.rtl;
      final effStart = (isHorizontal && isRtl) ? fadeEndDp : fadeStartDp;
      final effEnd = (isHorizontal && isRtl) ? fadeStartDp : fadeEndDp;
      result = ShaderMask(
        blendMode: BlendMode.dstIn,
        shaderCallback: (rect) {
          final extent = isHorizontal ? rect.width : rect.height;
          final safeExtent = extent > 1.0 ? extent : 200.0;
          final sFrac = (effStart / safeExtent).clamp(0.0, 0.45);
          final eFrac = (effEnd / safeExtent).clamp(0.0, 0.45);
          return LinearGradient(
            begin: isHorizontal ? Alignment.centerLeft : Alignment.topCenter,
            end: isHorizontal ? Alignment.centerRight : Alignment.bottomCenter,
            colors: <Color>[
              effStart > 0.0
                  ? const Color(0x00FFFFFF)
                  : const Color(0xFFFFFFFF),
              const Color(0xFFFFFFFF),
              const Color(0xFFFFFFFF),
              effEnd > 0.0 ? const Color(0x00FFFFFF) : const Color(0xFFFFFFFF),
            ],
            stops: <double>[0.0, sFrac, 1.0 - eFrac, 1.0],
          ).createShader(rect);
        },
        child: result,
      );
    }

    return BoundsRootScope(
      rootKey: _scrollBoundsRootKey,
      child: KeyedSubtree(key: _scrollBoundsRootKey, child: result),
    );
  }

  Widget _buildIconNode({
    required UpbTree tree,
    required UpbNode node,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
  }) {
    final vp = tree.viewportPtr;
    final rawName = tree.renderedText(node).trim();
    final name = rawName.isNotEmpty ? rawName : node.label(vp).trim();
    final resolved = name.isNotEmpty
        ? withUtf8Bytes(
            name,
            (ptr, len) => cBridgeReadString(
              (ob, bc) => core.c_aether_resolve_material_icon(ptr, len, ob, bc),
              core.c_aether_read_result_bytes,
            ),
          )
        : '';
    final flags = name.isNotEmpty
        ? withUtf8Bytes(name, core.c_aether_icon_flags)
        : 0;

    final buttonContentColor = _ButtonScope.maybeOf(context);
    final typo = ResolvedTypography.resolve(
      tree: tree,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
      fallbackColor: buttonContentColor,
    );
    final componentSizeDp = switch (ComponentSize.fromValue(node.size(vp))) {
      ComponentSize.xs => 14.0,
      ComponentSize.sm => 16.0,
      ComponentSize.md => 20.0,
      ComponentSize.lg => 24.0,
      ComponentSize.xl => 32.0,
      _ => null,
    };
    final hasExplicitFontSize =
        ((tree.typoHi(node) >>> 42) & 0x3) != 0 ||
        node.hasLayoutStyleTextStyleFontSizeDp(vp);
    final iconSize =
        (node.hasLayoutStyleWidthDp(vp) && node.layoutStyleWidthDp(vp) > 0)
        ? node.layoutStyleWidthDp(vp)
        : (componentSizeDp ??
              (hasExplicitFontSize ? typo.style.fontSize : null) ??
              24.0);
    final iconColor = typo.style.color;
    final iconFillMode = IconFill.fromValue(node.iconFill(vp));
    final impliesOutline = (flags & 2) != 0;
    final isOutline =
        iconFillMode == IconFill.outline ||
        (iconFillMode == IconFill.unspecified && impliesOutline);
    final isFilled = iconFillMode == IconFill.filled;
    final hasExplicitWeight =
        ((tree.typoHi(node) >>> 26) & 0xFFFF) != 0 ||
        node.layoutStyleTextStyleFontWeight(vp) != 0;
    final cssWeight = hasExplicitWeight && typo.style.fontWeight != null
        ? typo.style.fontWeight!.value
        : 0;

    final bundleGlyph = _IconBundleCache.resolve(
      name: name,
      fill: node.iconFill(vp),
      weight: cssWeight,
    );
    if (bundleGlyph != null) {
      Widget glyph = CustomPaint(
        size: Size.square(iconSize),
        painter: _IconGlyphPainter(
          glyph: bundleGlyph,
          tintColor:
              iconColor ??
              (isDark ? const Color(0xFFFFFFFF) : const Color(0xFF000000)),
        ),
      );
      final shouldMirror =
          dir == TextDirection.rtl &&
          (node.mirrorInRtl(vp) || bundleGlyph.mirrorRtl);
      if (shouldMirror) {
        glyph = Transform.scale(scaleX: -1, child: glyph);
      }
      return glyph;
    }

    // Offline baseline: every catalog icon has a generated `Icons.*` constant; a name outside the
    // catalog when no `IconBundle` is loaded draws as text, as on Android and the web.
    final iconData = catalogIconData(
      (resolved.isNotEmpty ? resolved : name).toLowerCase(),
      outline: isOutline,
    );
    if (iconData == null) {
      return Text(name, style: typo.style.copyWith(fontSize: iconSize));
    }

    Widget glyph = Icon(
      iconData,
      size: iconSize,
      fill: isOutline ? 0.0 : (isFilled ? 1.0 : null),
      weight: hasExplicitWeight && typo.style.fontWeight != null
          ? typo.style.fontWeight!.value.toDouble()
          : null,
      fontWeight: hasExplicitWeight ? typo.style.fontWeight : null,
      color: iconColor,
    );
    // Direction-aware `Icons.*` constants (`arrow_back`) flip themselves in RTL; the catalog's
    // `mirror_rtl` flag and the node's `mirror_in_rtl` decide instead (below), so the glyph is laid
    // out left-to-right rather than flipped twice.
    if (iconData.matchTextDirection) {
      glyph = Directionality(textDirection: TextDirection.ltr, child: glyph);
    }

    final shouldMirror =
        dir == TextDirection.rtl && (node.mirrorInRtl(vp) || (flags & 1) != 0);
    if (shouldMirror) {
      glyph = Transform.scale(scaleX: -1, child: glyph);
    }
    return glyph;
  }

  Widget _buildImageNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required TextDirection dir,
    required bool isDark,
    required bool isHighContrast,
  }) {
    final vp = tree.viewportPtr;
    final mqSize = MediaQuery.maybeSizeOf(context);
    final dpr = MediaQuery.maybeDevicePixelRatioOf(context) ?? 1.0;
    final url = resolveAetherImageSourceUrl(
      viewportPtr: vp,
      node: node,
      viewportWidthDp: mqSize?.width ?? 390.0,
      devicePixelRatio: dpr,
      isDark: isDark,
    );
    final alt = node.imageAlt(vp);
    final fit = switch (node.imageAspectScale(vp).toLowerCase()) {
      'contain' => BoxFit.contain,
      'fill' => BoxFit.fill,
      'fitwidth' || 'fit-width' => BoxFit.fitWidth,
      'fitheight' || 'fit-height' => BoxFit.fitHeight,
      'none' => BoxFit.none,
      'scaledown' || 'scale-down' => BoxFit.scaleDown,
      _ => BoxFit.cover,
    };
    final Color? tintColor;
    if (node.hasLayoutStyleImageTintArgb(vp)) {
      tintColor = Color(node.layoutStyleImageTintArgb(vp));
    } else if (node.layoutStyleImageTintTokenKey(vp).isNotEmpty) {
      tintColor = resolveAetherTokenColor(
        node.layoutStyleImageTintTokenKey(vp),
        dark: isDark,
        highContrast: isHighContrast,
      );
    } else {
      tintColor = null;
    }

    Widget img;
    if (url.isEmpty) {
      img = const SizedBox.shrink();
    } else {
      final svgData = _resolveSimpleSvgForUrl(url);
      if (svgData != null) {
        final w = node.hasLayoutStyleWidthDp(vp)
            ? node.layoutStyleWidthDp(vp)
            : svgData.viewBoxWidth;
        final h = node.hasLayoutStyleHeightDp(vp)
            ? node.layoutStyleHeightDp(vp)
            : svgData.viewBoxHeight;
        img = CustomPaint(
          painter: _SimpleSvgXmlPainter(svgData),
          size: Size(w > 0 ? w : 24.0, h > 0 ? h : 24.0),
        );
        if (tintColor != null) {
          img = ColorFiltered(
            colorFilter: ColorFilter.mode(tintColor, BlendMode.srcIn),
            child: img,
          );
        }
      } else {
        img = RichImageView(
          controller: widget.controller,
          node: node,
          resolvedUrl: url,
          fit: fit,
          tintColor: tintColor,
          lookupPredecoded: _lookupPredecodedImage,
          resolveLocalFile: _resolveLocalRasterFile,
          fallbackBuilder: (targetUrl) => CustomPaint(
            painter: _FallbackRasterPainter(url: targetUrl, alt: alt),
            size: const Size(240, 140),
          ),
        );
      }
    }

    if (dir == TextDirection.rtl && node.mirrorInRtl(vp)) {
      img = Transform.scale(scaleX: -1, child: img);
    }
    return img;
  }

  Widget _buildVideoNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required String slotKey,
  }) {
    final vp = tree.viewportPtr;
    final posterUrl = node.mediaPoster(vp).isNotEmpty
        ? node.mediaPoster(vp)
        : node.url(vp);
    final predecodedPoster = _lookupPredecodedImage(posterUrl);

    final Widget backdrop;
    if (predecodedPoster != null) {
      backdrop = RawImage(
        image: predecodedPoster,
        fit: BoxFit.cover,
        width: double.infinity,
        height: double.infinity,
      );
    } else {
      backdrop = CustomPaint(
        painter: _FallbackRasterPainter(
          url: posterUrl.isNotEmpty ? posterUrl : 'video://oceans',
          alt: 'Video poster',
        ),
        size: const Size(320, 160),
      );
    }

    return VideoView(
      controller: widget.controller,
      handle: node.handle,
      isDark: isDark,
      posterBackdrop: backdrop,
      overlayChildren: <Widget>[
        for (var i = 0; i < tree.childCount(node); i++)
          NodeWidget(
            key: ValueKey<int>(tree.childAt(node, i).handle),
            controller: widget.controller,
            handle: tree.childAt(node, i).handle,
            debugOnBuild: widget.debugOnBuild,
          ),
      ],
      onMediaEvent: (trig, event) {
        if (!mounted) {
          return;
        }
        final actions = _actionsMatching(tree, node, <String>{trig});
        if (actions.isNotEmpty) {
          _fireActions(
            actions,
            slotKey,
            context,
            event: event,
            userGesture: false,
          );
        }
      },
    );
  }

  Widget _buildAudioNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required String slotKey,
  }) {
    return AudioView(
      controller: widget.controller,
      handle: node.handle,
      isDark: isDark,
      onMediaEvent: (trig, event) {
        if (!mounted) {
          return;
        }
        final actions = _actionsMatching(tree, node, <String>{trig});
        if (actions.isNotEmpty) {
          _fireActions(
            actions,
            slotKey,
            context,
            event: event,
            userGesture: false,
          );
        }
      },
    );
  }

  Widget _buildHtmlNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
  }) {
    final htmlHandle = node.handle;
    final hasImageLongPress = _actionsMatching(tree, node, const <String>{
      'onImageLongPress',
    }).isNotEmpty;
    final slotKey = _controlSlotId(node, tree.viewportPtr);
    return RichHtmlView(
      controller: widget.controller,
      handle: node.handle,
      isDark: isDark,
      isHighContrast: isHighContrast,
      fallbackChildren: () => _buildFallbackTreeChildren(tree, node),
      onImageLongPress: hasImageLongPress
          ? (src, alt) {
              if (!mounted || widget.controller.isDisposed) {
                return;
              }
              final liveTree = widget.controller.tree;
              final liveNode = UpbNode(htmlHandle);
              if (!liveTree.isValid(liveNode)) {
                return;
              }
              final actions = _actionsMatching(
                liveTree,
                liveNode,
                const <String>{'onImageLongPress'},
              );
              if (actions.isEmpty) {
                return;
              }
              _fireActions(
                actions,
                slotKey,
                context,
                userGesture: true,
                event: <String, Object?>{'src': src, 'alt': alt},
              );
            }
          : null,
      onLinkTap: (href) {
        if (!mounted || href.isEmpty) {
          return;
        }
        unawaited(
          widget.controller.actionDispatcher.dispatchCommand(
            ClientCommand(
              commandType: 2,
              payloadTag: 3,
              payload: NavigateCommandPayload(screenId: href),
              once: false,
            ),
            context: context,
          ),
        );
      },
    );
  }

  Widget _buildProgressNode({
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
  }) {
    final vp = tree.viewportPtr;
    final isCircular =
        ProgressStyle.fromValue(node.progressStyle(vp)) ==
        ProgressStyle.circular;
    double? progressVal;
    if (node.hasProgressValue(vp)) {
      final raw = node.progressValue(vp);
      final maxVal = node.hasMaxValueNumber(vp) && node.maxValueNumber(vp) > 0
          ? node.maxValueNumber(vp)
          : 1.0;
      progressVal = (raw / maxVal).clamp(0.0, 1.0);
    }

    var activeColor = resolveAetherNodeAccentColor(
      viewportPtr: vp,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (activeColor == null) {
      if (node.hasLayoutStyleTextStyleColorArgb(vp)) {
        activeColor = Color(node.layoutStyleTextStyleColorArgb(vp));
      } else if (node.layoutStyleTextStyleColorTokenKey(vp).isNotEmpty) {
        activeColor = resolveAetherTokenColor(
          node.layoutStyleTextStyleColorTokenKey(vp),
          dark: isDark,
          highContrast: isHighContrast,
        );
      }
    }
    activeColor ??= resolveAetherTokenColor(
      'color-primary',
      dark: isDark,
      highContrast: isHighContrast,
    );

    Color? trackColor;
    if (node.hasLayoutStyleBackgroundColorArgb(vp)) {
      trackColor = Color(node.layoutStyleBackgroundColorArgb(vp));
    } else if (node.layoutStyleBackgroundColorTokenKey(vp).isNotEmpty) {
      trackColor = resolveAetherTokenColor(
        node.layoutStyleBackgroundColorTokenKey(vp),
        dark: isDark,
        highContrast: isHighContrast,
      );
    }
    trackColor ??= resolveAetherTokenColor(
      'color-surface-container',
      dark: isDark,
      highContrast: isHighContrast,
    );

    double? diameter;
    if (isCircular) {
      if (node.hasLayoutStyleWidthDp(vp) && node.layoutStyleWidthDp(vp) > 0) {
        diameter = node.layoutStyleWidthDp(vp);
      } else {
        diameter = switch (ComponentSize.fromValue(node.size(vp))) {
          ComponentSize.xs => 16.0,
          ComponentSize.sm => 20.0,
          ComponentSize.lg => 36.0,
          ComponentSize.xl => 48.0,
          _ => 28.0,
        };
      }
    }

    return NodeProgressIndicator(
      value: progressVal,
      circular: isCircular,
      activeColor: activeColor,
      trackColor: trackColor,
      diameter: diameter,
      excludeSemantics: true,
    );
  }

  Widget _buildSvgNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
    required String slotKey,
  }) {
    final rawNodeBytes = tree.nodeProtoBytes(node);
    if (rawNodeBytes == null || rawNodeBytes.isEmpty) {
      return const SizedBox.shrink();
    }
    final scene = ClientSvgScene.fromNodeProtoBytes(rawNodeBytes);
    if (scene == null) {
      return const SizedBox.shrink();
    }
    final intrinsicSize = _resolveSvgIntrinsicSize(
      tree.viewportPtr,
      node,
      scene,
    );
    final animInfo = tree.svgAnimationInfo(node);
    final Widget baseSvg;
    if (_svgSceneNeedsAe2d(
          scene,
          animInfo.isAnimated,
          widget.controller.actionDispatcher.evaluateExpr,
        ) ||
        (scene.rootElement != null &&
            scene.rootElement!.hitRegions.isNotEmpty &&
            scene.rootElement!.viewBox.trim().isNotEmpty)) {
      baseSvg = _AnimatedSvgWidget(
        controller: widget.controller,
        handle: node.handle,
        nodeId: node.id(tree.viewportPtr),
        intrinsicSize: intrinsicSize,
        isAnimated: animInfo.isAnimated,
        targetFps: animInfo.targetFps,
        onAnimationCompleteActions: _actionsMatching(tree, node, const <String>{
          'onAnimationComplete',
          'ON_ANIMATION_COMPLETE',
        }),
      );
    } else {
      final buttonColor = _ButtonScope.maybeOf(context);
      final typo = ResolvedTypography.resolve(
        tree: tree,
        node: node,
        isDark: isDark,
        isHighContrast: isHighContrast,
        fallbackColor: buttonColor,
      );
      baseSvg = CustomPaint(
        painter: SvgPainter(
          scene: scene,
          evaluateExpr: widget.controller.actionDispatcher.evaluateExpr,
          isDark: isDark,
          isHighContrast: isHighContrast,
          currentColor: typo.style.color,
        ),
        size: intrinsicSize,
      );
    }
    final rootEl = scene.rootElement;
    if (rootEl == null || rootEl.hitRegions.isEmpty) {
      return baseSvg;
    }
    final tapActions = _actionsMatching(tree, node, const <String>{
      'onTap',
      'onClick',
      'onPress',
    });
    return _SvgHitRegionsOverlay(
      rootElement: rootEl,
      intrinsicSize: intrinsicSize,
      onRegionActivated: (hit, tapOffset) {
        if (!mounted || tapActions.isEmpty) {
          return;
        }
        _fireActions(
          tapActions,
          slotKey,
          context,
          event: <String, Object?>{
            'id': hit.id,
            'kind': hit.kind,
            'label': hit.label,
            'callback': hit.callback,
            'tooltip': hit.tooltip,
            'from': hit.fromId,
            'to': hit.toId,
            'x': tapOffset.dx,
            'y': tapOffset.dy,
          },
        );
      },
      child: baseSvg,
    );
  }

  static bool _svgSceneNeedsAe2d(
    ClientSvgScene scene,
    bool isAnimated,
    String Function(ClientExpr? expr, [Uint8List? rowScope]) evalExpr,
  ) {
    if (isAnimated) {
      return true;
    }
    bool walk(ClientSvgElement el) {
      if (el.animate || el.needsAe2dAttributes) {
        return true;
      }
      switch (el.elementType) {
        case 9: // SVG_ELEMENT_TYPE_TEXT
        case 10: // SVG_ELEMENT_TYPE_TSPAN
        case 12: // SVG_ELEMENT_TYPE_DEFS
        case 13: // SVG_ELEMENT_TYPE_LINEAR_GRADIENT
        case 14: // SVG_ELEMENT_TYPE_RADIAL_GRADIENT
        case 15: // SVG_ELEMENT_TYPE_STOP
        case 16: // SVG_ELEMENT_TYPE_CLIP_PATH
        case 17: // SVG_ELEMENT_TYPE_ANIMATE
        case 18: // SVG_ELEMENT_TYPE_ANIMATE_TRANSFORM
          return true;
      }
      if (el.fill != null && evalExpr(el.fill).contains('url(')) {
        return true;
      }
      if (el.stroke != null && evalExpr(el.stroke).contains('url(')) {
        return true;
      }
      for (final child in el.children) {
        if (walk(child)) {
          return true;
        }
      }
      return false;
    }

    final root = scene.rootElement;
    if (root != null && walk(root)) {
      return true;
    }
    for (final child in scene.childElements) {
      if (walk(child)) {
        return true;
      }
    }
    return false;
  }

  Size _resolveSvgIntrinsicSize(int vp, UpbNode node, ClientSvgScene scene) {
    final eval = widget.controller.actionDispatcher.evaluateExpr;
    double? w;
    double? h;
    if (node.hasLayoutStyleWidthDp(vp)) {
      final dp = node.layoutStyleWidthDp(vp);
      if (dp.isFinite && dp > 0) {
        w = dp;
      }
    } else if (node.hasLayoutStyleWidthTokenKey(vp)) {
      w = resolveAetherTokenDimensionDp(node.layoutStyleWidthTokenKey(vp));
    }
    if (node.hasLayoutStyleHeightDp(vp)) {
      final dp = node.layoutStyleHeightDp(vp);
      if (dp.isFinite && dp > 0) {
        h = dp;
      }
    } else if (node.hasLayoutStyleHeightTokenKey(vp)) {
      h = resolveAetherTokenDimensionDp(node.layoutStyleHeightTokenKey(vp));
    }

    final rootEl = scene.rootElement;
    if (rootEl != null) {
      if (w == null && rootEl.width != null) {
        final parsed = double.tryParse(eval(rootEl.width, null));
        if (parsed != null && parsed.isFinite && parsed > 0) {
          w = parsed;
        }
      }
      if (h == null && rootEl.height != null) {
        final parsed = double.tryParse(eval(rootEl.height, null));
        if (parsed != null && parsed.isFinite && parsed > 0) {
          h = parsed;
        }
      }
      if ((w == null || h == null) && rootEl.viewBox.isNotEmpty) {
        final parts = rootEl.viewBox.trim().split(RegExp(r'[\s,]+'));
        if (parts.length >= 4) {
          final vbW = double.tryParse(parts[2]);
          final vbH = double.tryParse(parts[3]);
          if (w == null && vbW != null && vbW.isFinite && vbW > 0) {
            w = vbW;
          }
          if (h == null && vbH != null && vbH.isFinite && vbH > 0) {
            h = vbH;
          }
        }
      }
    }
    return Size(w ?? 24.0, h ?? 24.0);
  }

  Widget _buildNativeOrCustomNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
  }) {
    final vp = tree.viewportPtr;
    final customType = node.customType(vp);

    final propCount = node.componentPropsCount(vp);
    final componentProps = <String, String>{};
    for (var i = 0; i < propCount; i++) {
      final k = node.componentPropsKey(vp, i);
      if (k.isNotEmpty) {
        componentProps[k] = node.componentProps(vp, k);
      }
    }

    final attrCount = node.dataAttributesCount(vp);
    final dataAttributes = <String, String>{};
    for (var i = 0; i < attrCount; i++) {
      final k = node.dataAttributesKey(vp, i);
      if (k.isNotEmpty) {
        dataAttributes[k] = node.dataAttributes(vp, k);
      }
    }

    // Split a native view's children into `FALLBACK` (used when unregistered or
    // blocked on an untrusted route; contract 3/4) and authored content children
    // (rendered by Contract 4 container native views via `contentChildren`).
    final childCount = tree.childCount(node);
    final children = <Widget>[];
    final contentChildren = <Widget>[];
    for (var i = 0; i < childCount; i++) {
      final child = tree.childAt(node, i);
      final widgetChild = NodeWidget(
        key: ValueKey<int>(child.handle),
        controller: widget.controller,
        handle: child.handle,
        debugOnBuild: widget.debugOnBuild,
      );
      if (NodeType.fromValue(child.type(vp)) == NodeType.fallback) {
        children.add(widgetChild);
      } else {
        contentChildren.add(widgetChild);
      }
    }

    final props = NativeViewProps(
      viewportPtr: vp,
      node: node,
      customType: customType,
      componentProps: Map<String, String>.unmodifiable(componentProps),
      dataAttributes: Map<String, String>.unmodifiable(dataAttributes),
      stateStore: widget.controller.stateStore,
      isTrustedRoute: widget.controller.stateStore.isRouteTrusted,
      children: List<Widget>.unmodifiable(children),
      contentChildren: List<Widget>.unmodifiable(contentChildren),
    );
    return widget.controller.nativeViewRegistry.build(context, props);
  }

  static TextDirection _resolveAutoLayoutDirection(UpbTree tree, UpbNode node) {
    return _findFirstStrongDirection(tree, node) ?? TextDirection.ltr;
  }

  static TextDirection? _findFirstStrongDirection(UpbTree tree, UpbNode node) {
    final text = tree.renderedText(node);
    for (final cp in text.runes) {
      if (_isStrongRtlCodePoint(cp)) {
        return TextDirection.rtl;
      }
      if (_isStrongLtrCodePoint(cp)) {
        return TextDirection.ltr;
      }
    }
    final vp = tree.viewportPtr;
    final count = tree.childCount(node);
    for (var i = 0; i < count; i++) {
      final child = tree.childAt(node, i);
      final childDir = LayoutDirection.fromValue(
        child.layoutStyleLayoutDirection(vp),
      );
      if (childDir == LayoutDirection.ltr || childDir == LayoutDirection.rtl) {
        continue;
      }
      final found = _findFirstStrongDirection(tree, child);
      if (found != null) {
        return found;
      }
    }
    return null;
  }

  static bool _isStrongRtlCodePoint(int cp) {
    return (cp >= 0x0590 && cp <= 0x08FF) ||
        cp == 0x200F ||
        (cp >= 0xFB1D && cp <= 0xFDFF) ||
        (cp >= 0xFE70 && cp <= 0xFEFF) ||
        (cp >= 0x10800 && cp <= 0x10FFF) ||
        (cp >= 0x1E800 && cp <= 0x1EFFF);
  }

  static bool _isStrongLtrCodePoint(int cp) {
    return (cp >= 0x0041 && cp <= 0x005A) ||
        (cp >= 0x0061 && cp <= 0x007A) ||
        (cp >= 0x00C0 && cp <= 0x02AF) ||
        (cp >= 0x0370 && cp <= 0x052F) ||
        (cp >= 0x0900 && cp <= 0x1FFF) ||
        cp == 0x200E ||
        (cp >= 0x3040 && cp <= 0xD7AF);
  }

  Widget _buildDetailsBody({required UpbTree tree, required UpbNode node}) {
    final vp = tree.viewportPtr;
    final count = tree.childCount(node);
    if (count <= 0) {
      return const SizedBox.shrink();
    }
    final isOpen = _detailsOpenOverride ?? node.detailsOpen(vp);
    var summaryIdx = -1;
    for (var i = 0; i < count; i++) {
      final c = tree.childAt(node, i);
      if (SemanticTag.fromValue(c.semanticTag(vp)) == SemanticTag.summary) {
        summaryIdx = i;
        break;
      }
    }
    if (summaryIdx < 0) {
      summaryIdx = 0;
    }
    final summaryNode = tree.childAt(node, summaryIdx);
    final summaryWidget = Semantics(
      button: true,
      expanded: isOpen,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () {
          if (mounted) {
            setState(() => _detailsOpenOverride = !isOpen);
            widget.controller.markNodeLayoutDirty(node.handle);
          }
        },
        child: NodeWidget(
          key: ValueKey<int>(summaryNode.handle),
          controller: widget.controller,
          handle: summaryNode.handle,
          debugOnBuild: widget.debugOnBuild,
        ),
      ),
    );
    if (!isOpen) {
      return summaryWidget;
    }
    final gap = node.hasLayoutStyleRowGapDp(vp)
        ? node.layoutStyleRowGapDp(vp)
        : (node.hasLayoutStyleGapDp(vp) ? node.layoutStyleGapDp(vp) : 0.0);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        summaryWidget,
        for (var i = 0; i < count; i++)
          if (i != summaryIdx) ...<Widget>[
            if (gap > 0) SizedBox(height: gap),
            NodeWidget(
              key: ValueKey<int>(tree.childAt(node, i).handle),
              controller: widget.controller,
              handle: tree.childAt(node, i).handle,
              debugOnBuild: widget.debugOnBuild,
            ),
          ],
      ],
    );
  }

  Widget _buildMeterBody({
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    required bool isHighContrast,
  }) {
    final vp = tree.viewportPtr;
    final minVal = node.hasMinValueNumber(vp) ? node.minValueNumber(vp) : 0.0;
    final rawVal = node.hasProgressValue(vp)
        ? node.progressValue(vp)
        : (double.tryParse(tree.renderedText(node).trim()) ?? minVal);
    final maxVal =
        (node.hasMaxValueNumber(vp) && node.maxValueNumber(vp) > minVal)
        ? node.maxValueNumber(vp)
        : (rawVal <= 1.0 && minVal >= 0.0 ? 1.0 : 100.0);
    final span = (maxVal - minVal) > 0.0 ? (maxVal - minVal) : 1.0;
    final fraction = ((rawVal - minVal) / span).clamp(0.0, 1.0);

    var gaugeColor = resolveAetherNodeAccentColor(
      viewportPtr: vp,
      node: node,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (gaugeColor == null) {
      final low = node.hasMeterThresholdsLow(vp)
          ? node.meterThresholdsLow(vp)
          : minVal;
      final high = node.hasMeterThresholdsHigh(vp)
          ? node.meterThresholdsHigh(vp)
          : maxVal;
      final optimum = node.hasMeterThresholdsOptimum(vp)
          ? node.meterThresholdsOptimum(vp)
          : ((low + high) * 0.5);
      int regionOf(double v) => v < low ? -1 : (v > high ? 1 : 0);
      final dist = (regionOf(rawVal) - regionOf(optimum)).abs();
      final tokenKey = switch (dist) {
        0 => 'color-success',
        1 => 'color-warning',
        _ => 'color-error',
      };
      gaugeColor = resolveAetherTokenColor(
        tokenKey,
        dark: isDark,
        highContrast: isHighContrast,
      );
    }

    final trackColor =
        resolveAetherTokenColor(
          'color-surface-container',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFF1E293B) : const Color(0xFFF1F5F9));

    return NodeProgressIndicator(
      value: fraction,
      circular: false,
      activeColor: gaugeColor,
      trackColor: trackColor,
      excludeSemantics: true,
    );
  }

  Widget _buildCameraViewNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
  }) {
    final vp = tree.viewportPtr;
    final scans = _actionsMatching(tree, node, const <String>{
      'onBarcodeScanned',
    });
    final slotKey = _controlSlotId(node, vp);
    final facing =
        CameraFacing.fromValue(node.cameraFacing(vp)) ??
        CameraFacing.unspecified;
    final isFront = facing == CameraFacing.front;
    final explicitLabel = node.a11yLabel(vp);
    final semanticLabel = explicitLabel.isNotEmpty
        ? explicitLabel
        : (isFront ? 'Front camera viewfinder' : 'Camera viewfinder');
    final w =
        (node.hasLayoutStyleWidthDp(vp) && node.layoutStyleWidthDp(vp) > 0)
        ? node.layoutStyleWidthDp(vp)
        : (resolveAetherTokenDimensionDp(node.layoutStyleWidthTokenKey(vp)) ??
              320.0);
    final h =
        (node.hasLayoutStyleHeightDp(vp) && node.layoutStyleHeightDp(vp) > 0)
        ? node.layoutStyleHeightDp(vp)
        : (resolveAetherTokenDimensionDp(node.layoutStyleHeightTokenKey(vp)) ??
              240.0);
    final childCount = tree.childCount(node);
    return CameraView(
      controller: widget.controller,
      facing: facing,
      semanticLabel: semanticLabel,
      width: w,
      height: h,
      onBarcodeScanned: scans.isEmpty
          ? null
          : (data, type) {
              if (!mounted) {
                return;
              }
              _fireActions(
                scans,
                slotKey,
                context,
                event: <String, Object?>{'data': data, 'type': type},
                userGesture: false,
              );
            },
      overlayChildren: <Widget>[
        for (var i = 0; i < childCount; i++)
          NodeWidget(
            key: ValueKey<int>(tree.childAt(node, i).handle),
            controller: widget.controller,
            handle: tree.childAt(node, i).handle,
            debugOnBuild: widget.debugOnBuild,
          ),
      ],
    );
  }

  Widget _buildCanvasNode({
    required BuildContext context,
    required UpbTree tree,
    required UpbNode node,
  }) {
    final vp = tree.viewportPtr;
    final info = tree.canvas2dInfo(node);
    final w =
        (node.hasLayoutStyleWidthDp(vp) && node.layoutStyleWidthDp(vp) > 0)
        ? node.layoutStyleWidthDp(vp)
        : (resolveAetherTokenDimensionDp(node.layoutStyleWidthTokenKey(vp)) ??
              (info.width > 0 ? info.width : 300.0));
    final h =
        (node.hasLayoutStyleHeightDp(vp) && node.layoutStyleHeightDp(vp) > 0)
        ? node.layoutStyleHeightDp(vp)
        : (resolveAetherTokenDimensionDp(node.layoutStyleHeightTokenKey(vp)) ??
              (info.height > 0 ? info.height : 150.0));
    final isTrusted = widget.controller.stateStore.isRouteTrusted;
    final watchKeys = <String>[];
    node.forEachCanvas2dWatchKeys(vp, (i) {
      final raw = node.canvas2dWatchKeys(vp, i);
      if (raw.isNotEmpty) {
        watchKeys.add(
          StateWriteGate.controlReadKey(key: raw, isTrusted: isTrusted),
        );
      }
    });
    final drawFn = node.canvas2dDrawFn(vp);
    final animate = node.canvas2dAnimate(vp) || info.animate;
    final targetFps = node.canvas2dTargetFps(vp) > 0
        ? node.canvas2dTargetFps(vp)
        : info.targetFps;
    return _Canvas2DWidget(
      controller: widget.controller,
      handle: node.handle,
      intrinsicSize: Size(w, h),
      drawFn: drawFn,
      animate: animate,
      targetFps: targetFps,
      watchKeys: List<String>.unmodifiable(watchKeys),
    );
  }

  static Uint8List? _decodeHexBytes(String hex) {
    final clean = hex.replaceAll(RegExp(r'\s+'), '');
    if (clean.isEmpty || clean.length.isOdd) {
      return null;
    }
    final out = Uint8List(clean.length ~/ 2);
    for (var i = 0; i < out.length; i++) {
      final byteVal = int.tryParse(
        clean.substring(i * 2, i * 2 + 2),
        radix: 16,
      );
      if (byteVal == null) {
        return null;
      }
      out[i] = byteVal;
    }
    return out;
  }
}

/// Wrapper widget for `TEXT` nodes with `user_selectable: true`
/// (`user-select: text` / `all`).
final class NodeSelectableText extends StatelessWidget {
  /// Creates a selectable text wrapper around [child].
  const NodeSelectableText({required this.child, super.key});

  /// The rendered text widget.
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Semantics(container: true, child: child);
  }
}

abstract final class _Canvas2DFramePacing {
  static int minFrameIntervalMicros(int targetFps) =>
      targetFps > 0 ? (1000000 ~/ targetFps) * 3 ~/ 4 : 0;

  static bool isFrameDue(int elapsedMicros, int targetFps, bool isFirstFrame) {
    final minInterval = minFrameIntervalMicros(targetFps);
    return isFirstFrame || minInterval == 0 || elapsedMicros >= minInterval;
  }

  static String normalizeKey(String key) {
    if (key.startsWith('state.')) {
      return key.substring(6);
    }
    if (key.startsWith('props.')) {
      return key.substring(6);
    }
    return key;
  }

  static bool watchesKey(List<String> watchKeys, String changedKey) {
    if (watchKeys.isEmpty) {
      return true;
    }
    final key = normalizeKey(changedKey);
    for (final raw in watchKeys) {
      final watched = normalizeKey(raw);
      if (watched == key ||
          key.startsWith('$watched.') ||
          watched.startsWith('$key.')) {
        return true;
      }
    }
    return false;
  }
}

final class _Canvas2DWidget extends StatefulWidget {
  const _Canvas2DWidget({
    required this.controller,
    required this.handle,
    required this.intrinsicSize,
    required this.drawFn,
    required this.animate,
    required this.targetFps,
    required this.watchKeys,
  });

  final RuntimeController controller;
  final int handle;
  final Size intrinsicSize;
  final String drawFn;
  final bool animate;
  final int targetFps;
  final List<String> watchKeys;

  @override
  State<_Canvas2DWidget> createState() => _Canvas2DWidgetState();
}

final class _Canvas2DWidgetState extends State<_Canvas2DWidget>
    with SingleTickerProviderStateMixin {
  Ticker? _ticker;
  int _lastDrawMicros = 0;
  bool _drewFirstFrame = false;
  double _tSec = 0.0;
  double _dtSec = 0.0;
  double _pointerX = -1.0;
  double _pointerY = -1.0;
  bool _pointerDown = false;
  bool _redrawPending = false;
  bool _reducedMotion = false;

  bool get _isAnimated =>
      widget.drawFn.isNotEmpty &&
      !widget.drawFn.startsWith('AE2D:') &&
      widget.animate &&
      !_reducedMotion;

  @override
  void initState() {
    super.initState();
    widget.controller.stateStore.addKeyListener(_onStateKey);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _syncAnimationState();
  }

  @override
  void didUpdateWidget(covariant _Canvas2DWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      oldWidget.controller.stateStore.removeKeyListener(_onStateKey);
      widget.controller.stateStore.addKeyListener(_onStateKey);
    }
    if (oldWidget.drawFn != widget.drawFn ||
        oldWidget.handle != widget.handle) {
      _tSec = 0.0;
      _dtSec = 0.0;
      _lastDrawMicros = 0;
      _drewFirstFrame = false;
    }
    _syncAnimationState();
  }

  void _syncAnimationState() {
    final mqReduced = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    final sysReduced =
        widget.controller.stateStore.getString('sys.reduce_motion') == 'reduce';
    final nextReduced = mqReduced || sysReduced;
    if (_reducedMotion != nextReduced) {
      _reducedMotion = nextReduced;
      if (_reducedMotion) {
        _tSec = 0.0;
        _dtSec = 0.0;
      }
    }
    if (_isAnimated) {
      _ticker ??= createTicker(_onTick);
      if (!_ticker!.isActive) {
        _lastDrawMicros = 0;
        _drewFirstFrame = false;
        _ticker!.start();
      }
    } else {
      _ticker?.stop();
    }
  }

  void _onTick(Duration elapsed) {
    if (!mounted) {
      return;
    }
    final nowMicros = elapsed.inMicroseconds;
    final deltaMicros = _drewFirstFrame ? (nowMicros - _lastDrawMicros) : 0;
    if (_Canvas2DFramePacing.isFrameDue(
      deltaMicros,
      widget.targetFps,
      !_drewFirstFrame,
    )) {
      _drewFirstFrame = true;
      _lastDrawMicros = nowMicros;
      setState(() {
        _tSec = nowMicros / 1000000.0;
        _dtSec = deltaMicros > 0 ? deltaMicros / 1000000.0 : (1.0 / 120.0);
      });
    }
  }

  void _onStateKey(String key, String? _) {
    if (!mounted) {
      return;
    }
    if (key == 'sys.reduce_motion') {
      _syncAnimationState();
      if (mounted) {
        setState(() {});
      }
      return;
    }
    if (_isAnimated || widget.drawFn.isEmpty) {
      return;
    }
    if (!_Canvas2DFramePacing.watchesKey(widget.watchKeys, key)) {
      return;
    }
    if (_redrawPending) {
      return;
    }
    _redrawPending = true;
    scheduleMicrotask(() {
      _redrawPending = false;
      if (mounted) {
        setState(() {});
      }
    });
  }

  void _updatePointer(Offset localPos, {required bool down}) {
    _pointerX = localPos.dx;
    _pointerY = localPos.dy;
    _pointerDown = down;
    if (!_isAnimated && mounted) {
      setState(() {});
    }
  }

  @override
  void dispose() {
    _ticker?.dispose();
    if (!widget.controller.stateStore.isDisposed) {
      widget.controller.stateStore.removeKeyListener(_onStateKey);
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final dpr = MediaQuery.maybeDevicePixelRatioOf(context) ?? 1.0;
    return LayoutBuilder(
      builder: (context, constraints) {
        final w = constraints.hasBoundedWidth && constraints.maxWidth > 0
            ? constraints.maxWidth
            : widget.intrinsicSize.width;
        final h = constraints.hasBoundedHeight && constraints.maxHeight > 0
            ? constraints.maxHeight
            : widget.intrinsicSize.height;
        Uint8List? displayList;
        final tree = widget.controller.tree;
        final node = UpbNode(widget.handle);
        if (widget.drawFn.isNotEmpty &&
            tree.viewportPtr != 0 &&
            tree.isValid(node)) {
          displayList = tree.evalCanvasDisplayList(
            node,
            width: w,
            height: h,
            dpr: dpr,
            tSec: _reducedMotion ? 0.0 : _tSec,
            dtSec: _reducedMotion ? 0.0 : _dtSec,
            pointerX: _pointerX,
            pointerY: _pointerY,
            pointerDown: _pointerDown,
            isTrusted: widget.controller.stateStore.isRouteTrusted,
          );
          if ((displayList == null || displayList.isEmpty) &&
              widget.drawFn.startsWith('AE2D:')) {
            displayList = _NodeWidgetState._decodeHexBytes(
              widget.drawFn.substring(5).trim(),
            );
          }
        }
        return Listener(
          behavior: HitTestBehavior.translucent,
          onPointerDown: (e) => _updatePointer(e.localPosition, down: true),
          onPointerMove: (e) => _updatePointer(e.localPosition, down: true),
          onPointerHover: (e) =>
              _updatePointer(e.localPosition, down: _pointerDown),
          onPointerUp: (e) => _updatePointer(e.localPosition, down: false),
          onPointerCancel: (e) => _updatePointer(e.localPosition, down: false),
          child: CustomPaint(
            size: Size(w, h),
            painter: Canvas2DPainter(displayList: displayList),
          ),
        );
      },
    );
  }
}

final class _AnimatedSvgWidget extends StatefulWidget {
  const _AnimatedSvgWidget({
    required this.controller,
    required this.handle,
    required this.nodeId,
    required this.intrinsicSize,
    required this.isAnimated,
    required this.targetFps,
    required this.onAnimationCompleteActions,
  });

  final RuntimeController controller;
  final int handle;
  final String nodeId;
  final Size intrinsicSize;
  final bool isAnimated;
  final int targetFps;
  final List<ClientAction> onAnimationCompleteActions;

  @override
  State<_AnimatedSvgWidget> createState() => _AnimatedSvgWidgetState();
}

final class _AnimatedSvgWidgetState extends State<_AnimatedSvgWidget>
    with SingleTickerProviderStateMixin {
  Ticker? _ticker;
  int _lastDrawMicros = 0;
  bool _drewFirstFrame = false;
  double _baseSec = 0.0;
  double _tSec = 0.0;
  double _dtSec = 0.0;
  double _pointerX = -1.0;
  double _pointerY = -1.0;
  bool _pointerDown = false;
  bool _reducedMotion = false;
  bool _redrawPending = false;

  // Per-SVG playback edge tracking (`STATE_SEMANTICS.md` §16).
  bool _firedComplete = false;
  bool _wasStopped = false;
  int _lastLoopCount = -1;

  bool get _shouldAnimate => widget.isAnimated && !_reducedMotion;

  @override
  void initState() {
    super.initState();
    widget.controller.stateStore.addKeyListener(_onStateKey);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _syncAnimationState();
  }

  @override
  void didUpdateWidget(covariant _AnimatedSvgWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      oldWidget.controller.stateStore.removeKeyListener(_onStateKey);
      widget.controller.stateStore.addKeyListener(_onStateKey);
    }
    if (oldWidget.handle != widget.handle) {
      _baseSec = 0.0;
      _tSec = 0.0;
      _dtSec = 0.0;
      _firedComplete = false;
      _wasStopped = false;
      _lastLoopCount = -1;
    }
    _syncAnimationState();
  }

  void _syncAnimationState() {
    final mqReduced = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
    final sysReduced =
        widget.controller.stateStore.getString('sys.reduce_motion') == 'reduce';
    final nextReduced = mqReduced || sysReduced;
    if (_reducedMotion != nextReduced) {
      _reducedMotion = nextReduced;
      if (_reducedMotion) {
        _tSec = 0.0;
        _dtSec = 0.0;
      }
    }
    if (_shouldAnimate) {
      _ticker ??= createTicker(_onTick);
      if (!_ticker!.isActive) {
        _baseSec = _wasStopped ? 0.0 : _tSec;
        _wasStopped = false;
        _lastDrawMicros = 0;
        _drewFirstFrame = false;
        _ticker!.start();
      }
    } else {
      _ticker?.stop();
    }
  }

  void _onTick(Duration elapsed) {
    if (!mounted) {
      return;
    }
    final nowMicros = elapsed.inMicroseconds;
    final deltaMicros = _drewFirstFrame ? (nowMicros - _lastDrawMicros) : 0;
    if (_Canvas2DFramePacing.isFrameDue(
      deltaMicros,
      widget.targetFps,
      !_drewFirstFrame,
    )) {
      _drewFirstFrame = true;
      _lastDrawMicros = nowMicros;
      setState(() {
        if (_wasStopped) {
          _baseSec = -(nowMicros / 1000000.0);
          _wasStopped = false;
        }
        _tSec = _baseSec + nowMicros / 1000000.0;
        _dtSec = deltaMicros > 0 ? deltaMicros / 1000000.0 : (1.0 / 120.0);
      });
    }
  }

  void _onStateKey(String key, String? _) {
    if (!mounted) {
      return;
    }
    if (key == 'sys.reduce_motion') {
      _syncAnimationState();
      if (mounted) {
        setState(() {});
      }
      return;
    }
    if (_shouldAnimate || _redrawPending) {
      return;
    }
    _redrawPending = true;
    scheduleMicrotask(() {
      _redrawPending = false;
      if (mounted) {
        setState(() {});
      }
    });
  }

  void _updatePointer(Offset localPos, {required bool down}) {
    _pointerX = localPos.dx;
    _pointerY = localPos.dy;
    _pointerDown = down;
    if (!_shouldAnimate && mounted) {
      setState(() {});
    }
  }

  void _observePlaybackHeader(Uint8List dl) {
    if (dl.length < 12) {
      return;
    }
    final flagsLo = dl[6];
    final flagsHi = dl[7];
    final completed = (flagsLo & 0x02) != 0;
    final playing = (flagsLo & 0x04) != 0;
    if ((flagsLo & 0x08) != 0) {
      _wasStopped = true;
    }
    final loops = (flagsLo >> 4) & 0x0F;
    final loopEnded =
        _lastLoopCount >= 0 && loops != _lastLoopCount && (flagsLo & 0x08) == 0;
    _lastLoopCount = loops;
    final completedEdge = completed && !_firedComplete;
    if (!completed) {
      _firedComplete = false;
    }
    if (completedEdge || loopEnded) {
      if (completed) {
        _firedComplete = true;
      }
      if (widget.onAnimationCompleteActions.isNotEmpty) {
        final progress = (flagsHi / 200.0).clamp(0.0, 1.0);
        final slotKey = widget.nodeId.isNotEmpty
            ? widget.nodeId
            : 'handle_${widget.handle}';
        final actions = List<ClientAction>.of(
          widget.onAnimationCompleteActions,
          growable: false,
        );
        scheduleMicrotask(() {
          if (!mounted) {
            return;
          }
          for (final action in actions) {
            unawaited(
              widget.controller.actionDispatcher.dispatchAction(
                action,
                nodeKey: slotKey,
                context: context,
                userGesture: false,
                event: <String, Object?>{
                  'progress': progress,
                  'playing': playing,
                },
              ),
            );
          }
        });
      }
    }
  }

  @override
  void dispose() {
    _ticker?.dispose();
    if (!widget.controller.stateStore.isDisposed) {
      widget.controller.stateStore.removeKeyListener(_onStateKey);
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final w = constraints.hasBoundedWidth && constraints.maxWidth > 0
            ? constraints.maxWidth
            : widget.intrinsicSize.width;
        final h = constraints.hasBoundedHeight && constraints.maxHeight > 0
            ? constraints.maxHeight
            : widget.intrinsicSize.height;
        Uint8List? displayList;
        final tree = widget.controller.tree;
        final node = UpbNode(widget.handle);
        if (tree.viewportPtr != 0 && tree.isValid(node)) {
          displayList = tree.evalSvgDisplayList(
            node,
            targetWidth: w,
            targetHeight: h,
            tSec: _reducedMotion ? 0.0 : _tSec,
            dtSec: _reducedMotion ? 0.0 : _dtSec,
            pointerX: _pointerX,
            pointerY: _pointerY,
            pointerDown: _pointerDown,
            isTrusted: widget.controller.stateStore.isRouteTrusted,
          );
          if (displayList != null) {
            _observePlaybackHeader(displayList);
          }
        }
        return Listener(
          behavior: HitTestBehavior.translucent,
          onPointerDown: (e) => _updatePointer(e.localPosition, down: true),
          onPointerMove: (e) => _updatePointer(e.localPosition, down: true),
          onPointerHover: (e) =>
              _updatePointer(e.localPosition, down: _pointerDown),
          onPointerUp: (e) => _updatePointer(e.localPosition, down: false),
          onPointerCancel: (e) => _updatePointer(e.localPosition, down: false),
          child: CustomPaint(
            size: Size(w, h),
            painter: Canvas2DPainter(displayList: displayList),
          ),
        );
      },
    );
  }
}

final class _Ae2dSavedPaintState {
  const _Ae2dSavedPaintState({
    required this.globalAlpha,
    required this.blendMode,
    required this.fillColor,
    required this.fillShader,
    required this.strokeColor,
    required this.lineWidth,
    required this.lineCap,
    required this.lineJoin,
    required this.miterLimit,
    required this.dashIntervals,
    required this.dashPhase,
    required this.shadowBlur,
    required this.shadowDx,
    required this.shadowDy,
    required this.shadowColor,
  });

  final double globalAlpha;
  final BlendMode blendMode;
  final Color fillColor;
  final ui.Shader? fillShader;
  final Color strokeColor;
  final double lineWidth;
  final StrokeCap lineCap;
  final StrokeJoin lineJoin;
  final double miterLimit;
  final List<double>? dashIntervals;
  final double dashPhase;
  final double shadowBlur;
  final double shadowDx;
  final double shadowDy;
  final Color shadowColor;
}

/// Replays an `AE2D` v1 28-opcode binary 2D canvas display list
/// (`core/src/canvas2d.rs`) onto a Flutter [Canvas].
final class Canvas2DPainter extends CustomPainter {
  /// Creates a painter for [displayList].
  const Canvas2DPainter({required this.displayList});

  /// Canonical 12-byte `AE2D` v1 header length (`"AE2D"`, `u16` version,
  /// `u16` flags, `u32` command count).
  static const int headerBytes = 12;

  /// Binary `AE2D` v1 display list bytes, or `null` when empty.
  final Uint8List? displayList;

  static BlendMode _blendModeFor(int code) => switch (code) {
    1 => BlendMode.multiply,
    2 => BlendMode.screen,
    3 => BlendMode.overlay,
    4 => BlendMode.darken,
    5 => BlendMode.lighten,
    12 => BlendMode.plus,
    13 => BlendMode.dstOut,
    14 => BlendMode.srcATop,
    _ => BlendMode.srcOver,
  };

  static Color _applyAlpha(Color c, double a) {
    if (a >= 0.999) {
      return c;
    }
    final effA = (c.a * a.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    return c.withValues(alpha: effA);
  }

  static Path _dashPath(Path source, List<double> intervals, double phase) {
    if (intervals.isEmpty) {
      return source;
    }
    var cycle = 0.0;
    for (final v in intervals) {
      cycle += v;
    }
    if (cycle <= 0.0) {
      return source;
    }
    final out = Path()..fillType = source.fillType;
    final normPhase = ((phase % cycle) + cycle) % cycle;
    for (final metric in source.computeMetrics()) {
      final totalLen = metric.length;
      if (totalLen <= 0.0) {
        continue;
      }
      var idx = 0;
      var remPhase = normPhase;
      while (remPhase > 0.0 && remPhase >= intervals[idx]) {
        remPhase -= intervals[idx];
        idx = (idx + 1) % intervals.length;
      }
      var dist = 0.0;
      var segRem = intervals[idx] - remPhase;
      while (dist < totalLen) {
        final next = math.min(dist + segRem, totalLen);
        if (idx.isEven && next > dist) {
          out.addPath(metric.extractPath(dist, next), Offset.zero);
        }
        dist = next;
        idx = (idx + 1) % intervals.length;
        segRem = intervals[idx];
      }
    }
    return out;
  }

  @override
  void paint(Canvas canvas, Size size) {
    final dl = displayList;
    if (dl == null || dl.length < 8) {
      return;
    }
    if (dl[0] == 0x41 && dl[1] == 0x45 && dl[2] == 0x32 && dl[3] == 0x53) {
      // `AE2S` retained multi-list scene (`core/src/canvas2d_scene.rs`).
      final sbd = ByteData.sublistView(dl);
      final ver = sbd.getUint16(4, Endian.little);
      final count = sbd.getUint16(6, Endian.little);
      if (ver != 1 || count == 0 || count > 64) {
        return;
      }
      var at = 8;
      for (var i = 0; i < count; i++) {
        if (at + 4 > dl.length) {
          return;
        }
        final len = sbd.getUint32(at, Endian.little);
        at += 4;
        if (len < headerBytes || len > 65536 || at + len > dl.length) {
          return;
        }
        _paintSingleList(Uint8List.sublistView(dl, at, at + len), canvas, size);
        at += len;
      }
      return;
    }
    _paintSingleList(dl, canvas, size);
  }

  static void _paintSingleList(Uint8List dl, Canvas canvas, Size size) {
    if (dl.length < headerBytes) {
      return;
    }
    if (dl[0] != 0x41 || dl[1] != 0x45 || dl[2] != 0x32 || dl[3] != 0x44) {
      return;
    }
    final bd = ByteData.sublistView(dl);
    final version = bd.getUint16(4, Endian.little);
    if (version != 1) {
      return;
    }

    final baseSave = canvas.getSaveCount();
    // Composite into an offscreen surface so `OP_CLEAR_RECT` (`BlendMode.clear`)
    // and blend modes composite against transparent canvas pixels rather than
    // punching black through the host window (`Canvas2D.kt`
    // `Ae2dSurfaceModifier`).
    canvas.saveLayer(Offset.zero & size, Paint());
    canvas.clipRect(Offset.zero & size);

    var globalAlpha = 1.0;
    var blendMode = BlendMode.srcOver;
    var fillColor = const Color(0xFF000000);
    ui.Shader? fillShader;
    var strokeColor = const Color(0xFF000000);
    var lineWidth = 1.0;
    var lineCap = StrokeCap.butt;
    var lineJoin = StrokeJoin.miter;
    var miterLimit = 10.0;
    List<double>? dashIntervals;
    var dashPhase = 0.0;
    var shadowBlur = 0.0;
    var shadowDx = 0.0;
    var shadowDy = 0.0;
    var shadowColor = const Color(0x00000000);

    final stateStack = <_Ae2dSavedPaintState>[];
    var currentPath = Path();

    bool hasShadow() =>
        shadowColor.a > 0.0 &&
        (shadowBlur > 0.0 || shadowDx != 0.0 || shadowDy != 0.0);

    Paint buildFillPaint() {
      final p = Paint()
        ..isAntiAlias = true
        ..style = PaintingStyle.fill
        ..blendMode = blendMode;
      if (fillShader != null) {
        p
          ..shader = fillShader
          ..color = Color.fromRGBO(255, 255, 255, globalAlpha.clamp(0.0, 1.0));
      } else {
        p.color = _applyAlpha(fillColor, globalAlpha);
      }
      return p;
    }

    Paint buildStrokePaint() {
      return Paint()
        ..isAntiAlias = true
        ..style = PaintingStyle.stroke
        ..strokeWidth = lineWidth
        ..strokeCap = lineCap
        ..strokeJoin = lineJoin
        ..strokeMiterLimit = miterLimit
        ..blendMode = blendMode
        ..color = _applyAlpha(strokeColor, globalAlpha);
    }

    Paint buildShadowPaint({required bool stroke}) {
      final p = Paint()
        ..isAntiAlias = true
        ..style = stroke ? PaintingStyle.stroke : PaintingStyle.fill
        ..blendMode = blendMode
        ..color = _applyAlpha(shadowColor, globalAlpha);
      if (stroke) {
        p
          ..strokeWidth = lineWidth
          ..strokeCap = lineCap
          ..strokeJoin = lineJoin
          ..strokeMiterLimit = miterLimit;
      }
      if (shadowBlur > 0.0) {
        p.maskFilter = ui.MaskFilter.blur(
          ui.BlurStyle.normal,
          math.max(0.1, shadowBlur * 0.5),
        );
      }
      return p;
    }

    void drawWithOptionalShadow({
      required bool stroke,
      required void Function(Paint paint) drawBody,
    }) {
      if (hasShadow()) {
        canvas.save();
        canvas.translate(shadowDx, shadowDy);
        drawBody(buildShadowPaint(stroke: stroke));
        canvas.restore();
      }
      drawBody(stroke ? buildStrokePaint() : buildFillPaint());
    }

    try {
      var pos = headerBytes;
      final limit = dl.length;
      while (pos < limit) {
        final op = dl[pos];
        pos += 1;
        switch (op) {
          case 0x01: // OP_SAVE
            if (stateStack.length < 64) {
              canvas.save();
              stateStack.add(
                _Ae2dSavedPaintState(
                  globalAlpha: globalAlpha,
                  blendMode: blendMode,
                  fillColor: fillColor,
                  fillShader: fillShader,
                  strokeColor: strokeColor,
                  lineWidth: lineWidth,
                  lineCap: lineCap,
                  lineJoin: lineJoin,
                  miterLimit: miterLimit,
                  dashIntervals: dashIntervals,
                  dashPhase: dashPhase,
                  shadowBlur: shadowBlur,
                  shadowDx: shadowDx,
                  shadowDy: shadowDy,
                  shadowColor: shadowColor,
                ),
              );
            }
          case 0x02: // OP_RESTORE
            if (stateStack.isNotEmpty) {
              final s = stateStack.removeLast();
              globalAlpha = s.globalAlpha;
              blendMode = s.blendMode;
              fillColor = s.fillColor;
              fillShader = s.fillShader;
              strokeColor = s.strokeColor;
              lineWidth = s.lineWidth;
              lineCap = s.lineCap;
              lineJoin = s.lineJoin;
              miterLimit = s.miterLimit;
              dashIntervals = s.dashIntervals;
              dashPhase = s.dashPhase;
              shadowBlur = s.shadowBlur;
              shadowDx = s.shadowDx;
              shadowDy = s.shadowDy;
              shadowColor = s.shadowColor;
              canvas.restore();
            }
          case 0x03: // OP_TRANSFORM (6 * f32)
            if (pos + 24 > limit) {
              pos = limit;
              break;
            }
            final a = bd.getFloat32(pos, Endian.little);
            final b = bd.getFloat32(pos + 4, Endian.little);
            final c = bd.getFloat32(pos + 8, Endian.little);
            final d = bd.getFloat32(pos + 12, Endian.little);
            final e = bd.getFloat32(pos + 16, Endian.little);
            final f = bd.getFloat32(pos + 20, Endian.little);
            pos += 24;
            canvas.transform(
              Float64List.fromList(<double>[
                a,
                b,
                0,
                0,
                c,
                d,
                0,
                0,
                0,
                0,
                1,
                0,
                e,
                f,
                0,
                1,
              ]),
            );
          case 0x04: // OP_TRANSLATE
            if (pos + 8 > limit) {
              pos = limit;
              break;
            }
            final tx = bd.getFloat32(pos, Endian.little);
            final ty = bd.getFloat32(pos + 4, Endian.little);
            pos += 8;
            canvas.translate(tx, ty);
          case 0x05: // OP_ROTATE
            if (pos + 4 > limit) {
              pos = limit;
              break;
            }
            final rad = bd.getFloat32(pos, Endian.little);
            pos += 4;
            canvas.rotate(rad);
          case 0x06: // OP_SCALE
            if (pos + 8 > limit) {
              pos = limit;
              break;
            }
            final sx = bd.getFloat32(pos, Endian.little);
            final sy = bd.getFloat32(pos + 4, Endian.little);
            pos += 8;
            canvas.scale(sx, sy);
          case 0x07: // OP_SET_GLOBAL_ALPHA
            if (pos + 4 > limit) {
              pos = limit;
              break;
            }
            globalAlpha = bd.getFloat32(pos, Endian.little).clamp(0.0, 1.0);
            pos += 4;
          case 0x08: // OP_SET_BLEND_MODE
            if (pos + 1 > limit) {
              pos = limit;
              break;
            }
            blendMode = _blendModeFor(dl[pos]);
            pos += 1;
          case 0x10: // OP_SET_FILL_COLOR
            if (pos + 4 > limit) {
              pos = limit;
              break;
            }
            fillColor = Color(bd.getUint32(pos, Endian.little));
            fillShader = null;
            pos += 4;
          case 0x11: // OP_SET_STROKE_COLOR
            if (pos + 4 > limit) {
              pos = limit;
              break;
            }
            strokeColor = Color(bd.getUint32(pos, Endian.little));
            pos += 4;
          case 0x12: // OP_SET_FILL_LINEAR_GRADIENT
            if (pos + 17 > limit) {
              pos = limit;
              break;
            }
            final x0 = bd.getFloat32(pos, Endian.little);
            final y0 = bd.getFloat32(pos + 4, Endian.little);
            final x1 = bd.getFloat32(pos + 8, Endian.little);
            final y1 = bd.getFloat32(pos + 12, Endian.little);
            final count = dl[pos + 16];
            pos += 17;
            if (pos + count * 8 > limit) {
              pos = limit;
              break;
            }
            final stops = List<double>.filled(count, 0.0);
            final colors = List<Color>.filled(count, const Color(0xFF000000));
            for (var i = 0; i < count; i++) {
              stops[i] = bd.getFloat32(pos, Endian.little).clamp(0.0, 1.0);
              colors[i] = Color(bd.getUint32(pos + 4, Endian.little));
              pos += 8;
            }
            if (count >= 2 && (x0 != x1 || y0 != y1)) {
              fillShader = ui.Gradient.linear(
                Offset(x0, y0),
                Offset(x1, y1),
                colors,
                stops,
              );
            } else if (count >= 1) {
              fillColor = colors[0];
              fillShader = null;
            }
          case 0x13: // OP_SET_FILL_RADIAL_GRADIENT
            if (pos + 25 > limit) {
              pos = limit;
              break;
            }
            final x0 = bd.getFloat32(pos, Endian.little);
            final y0 = bd.getFloat32(pos + 4, Endian.little);
            final r0 = bd.getFloat32(pos + 8, Endian.little);
            final x1 = bd.getFloat32(pos + 12, Endian.little);
            final y1 = bd.getFloat32(pos + 16, Endian.little);
            final r1 = bd.getFloat32(pos + 20, Endian.little);
            final count = dl[pos + 24];
            pos += 25;
            if (pos + count * 8 > limit) {
              pos = limit;
              break;
            }
            final stops = List<double>.filled(count, 0.0);
            final colors = List<Color>.filled(count, const Color(0xFF000000));
            for (var i = 0; i < count; i++) {
              stops[i] = bd.getFloat32(pos, Endian.little).clamp(0.0, 1.0);
              colors[i] = Color(bd.getUint32(pos + 4, Endian.little));
              pos += 8;
            }
            if (count >= 2 && r1 > 0.0) {
              final hasDistinctFocal = x0 != x1 || y0 != y1 || r0 > 0.0;
              fillShader = ui.Gradient.radial(
                Offset(x1, y1),
                r1,
                colors,
                stops,
                ui.TileMode.clamp,
                null,
                hasDistinctFocal ? Offset(x0, y0) : null,
                math.max(0.0, r0),
              );
            } else if (count >= 1) {
              fillColor = colors[0];
              fillShader = null;
            }
          case 0x14: // OP_SET_LINE_STYLE
            if (pos + 10 > limit) {
              pos = limit;
              break;
            }
            lineWidth = math.max(0.0, bd.getFloat32(pos, Endian.little));
            final capCode = dl[pos + 4];
            final joinCode = dl[pos + 5];
            miterLimit = math.max(0.0, bd.getFloat32(pos + 6, Endian.little));
            pos += 10;
            lineCap = switch (capCode) {
              1 => StrokeCap.round,
              2 => StrokeCap.square,
              _ => StrokeCap.butt,
            };
            lineJoin = switch (joinCode) {
              1 => StrokeJoin.round,
              2 => StrokeJoin.bevel,
              _ => StrokeJoin.miter,
            };
          case 0x15: // OP_SET_LINE_DASH
            if (pos + 5 > limit) {
              pos = limit;
              break;
            }
            final phase = bd.getFloat32(pos, Endian.little);
            final count = dl[pos + 4];
            pos += 5;
            if (pos + count * 4 > limit) {
              pos = limit;
              break;
            }
            if (count == 0) {
              dashIntervals = null;
              dashPhase = 0.0;
            } else {
              final raw = List<double>.generate(count, (i) {
                return math.max(0.0, bd.getFloat32(pos + i * 4, Endian.little));
              }, growable: false);
              pos += count * 4;
              final evenIntervals = count.isEven
                  ? raw
                  : <double>[...raw, ...raw];
              var sum = 0.0;
              for (final v in evenIntervals) {
                sum += v;
              }
              if (sum > 0.0) {
                dashIntervals = evenIntervals;
                dashPhase = phase;
              } else {
                dashIntervals = null;
                dashPhase = 0.0;
              }
            }
          case 0x16: // OP_SET_SHADOW
            if (pos + 16 > limit) {
              pos = limit;
              break;
            }
            shadowBlur = math.max(0.0, bd.getFloat32(pos, Endian.little));
            shadowDx = bd.getFloat32(pos + 4, Endian.little);
            shadowDy = bd.getFloat32(pos + 8, Endian.little);
            shadowColor = Color(bd.getUint32(pos + 12, Endian.little));
            pos += 16;
          case 0x20: // OP_BEGIN_PATH
            currentPath = Path();
          case 0x21: // OP_MOVE_TO
            if (pos + 8 > limit) {
              pos = limit;
              break;
            }
            currentPath.moveTo(
              bd.getFloat32(pos, Endian.little),
              bd.getFloat32(pos + 4, Endian.little),
            );
            pos += 8;
          case 0x22: // OP_LINE_TO
            if (pos + 8 > limit) {
              pos = limit;
              break;
            }
            currentPath.lineTo(
              bd.getFloat32(pos, Endian.little),
              bd.getFloat32(pos + 4, Endian.little),
            );
            pos += 8;
          case 0x23: // OP_QUAD_TO
            if (pos + 16 > limit) {
              pos = limit;
              break;
            }
            currentPath.quadraticBezierTo(
              bd.getFloat32(pos, Endian.little),
              bd.getFloat32(pos + 4, Endian.little),
              bd.getFloat32(pos + 8, Endian.little),
              bd.getFloat32(pos + 12, Endian.little),
            );
            pos += 16;
          case 0x24: // OP_CUBIC_TO
            if (pos + 24 > limit) {
              pos = limit;
              break;
            }
            currentPath.cubicTo(
              bd.getFloat32(pos, Endian.little),
              bd.getFloat32(pos + 4, Endian.little),
              bd.getFloat32(pos + 8, Endian.little),
              bd.getFloat32(pos + 12, Endian.little),
              bd.getFloat32(pos + 16, Endian.little),
              bd.getFloat32(pos + 20, Endian.little),
            );
            pos += 24;
          case 0x25: // OP_ARC
            if (pos + 21 > limit) {
              pos = limit;
              break;
            }
            final cx = bd.getFloat32(pos, Endian.little);
            final cy = bd.getFloat32(pos + 4, Endian.little);
            final r = math.max(0.0, bd.getFloat32(pos + 8, Endian.little));
            final startRad = bd.getFloat32(pos + 12, Endian.little);
            final endRad = bd.getFloat32(pos + 16, Endian.little);
            final ccw = dl[pos + 20] != 0;
            pos += 21;
            if (r > 0.0) {
              final oval = Rect.fromCircle(center: Offset(cx, cy), radius: r);
              final delta = (endRad - startRad).abs();
              if (delta >= (2.0 * math.pi) - 1e-4) {
                currentPath.addOval(oval);
              } else {
                var sweep = endRad - startRad;
                if (!ccw && sweep < 0.0) {
                  sweep += 2.0 * math.pi;
                } else if (ccw && sweep > 0.0) {
                  sweep -= 2.0 * math.pi;
                }
                currentPath.arcTo(oval, startRad, sweep, false);
              }
            }
          case 0x26: // OP_CLOSE_PATH
            currentPath.close();
          case 0x27: // OP_FILL (1B evenodd)
            if (pos + 1 > limit) {
              pos = limit;
              break;
            }
            final evenodd = dl[pos] != 0;
            pos += 1;
            currentPath.fillType = evenodd
                ? PathFillType.evenOdd
                : PathFillType.nonZero;
            final pathToFill = currentPath;
            drawWithOptionalShadow(
              stroke: false,
              drawBody: (paint) => canvas.drawPath(pathToFill, paint),
            );
          case 0x28: // OP_STROKE
            if (lineWidth > 0.0) {
              final pathToStroke = dashIntervals != null
                  ? _dashPath(currentPath, dashIntervals, dashPhase)
                  : currentPath;
              drawWithOptionalShadow(
                stroke: true,
                drawBody: (paint) => canvas.drawPath(pathToStroke, paint),
              );
            }
          case 0x29: // OP_CLIP (1B evenodd)
            if (pos + 1 > limit) {
              pos = limit;
              break;
            }
            final evenodd = dl[pos] != 0;
            pos += 1;
            currentPath.fillType = evenodd
                ? PathFillType.evenOdd
                : PathFillType.nonZero;
            canvas.clipPath(currentPath);
          case 0x30: // OP_CLEAR_RECT
            if (pos + 16 > limit) {
              pos = limit;
              break;
            }
            final x = bd.getFloat32(pos, Endian.little);
            final y = bd.getFloat32(pos + 4, Endian.little);
            final w = bd.getFloat32(pos + 8, Endian.little);
            final h = bd.getFloat32(pos + 12, Endian.little);
            pos += 16;
            canvas.drawRect(
              Rect.fromPoints(Offset(x, y), Offset(x + w, y + h)),
              Paint()..blendMode = BlendMode.clear,
            );
          case 0x31: // OP_FILL_RECT
            if (pos + 16 > limit) {
              pos = limit;
              break;
            }
            final x = bd.getFloat32(pos, Endian.little);
            final y = bd.getFloat32(pos + 4, Endian.little);
            final w = bd.getFloat32(pos + 8, Endian.little);
            final h = bd.getFloat32(pos + 12, Endian.little);
            pos += 16;
            if (w != 0.0 && h != 0.0) {
              final rect = Rect.fromPoints(Offset(x, y), Offset(x + w, y + h));
              drawWithOptionalShadow(
                stroke: false,
                drawBody: (paint) => canvas.drawRect(rect, paint),
              );
            }
          case 0x32: // OP_STROKE_RECT
            if (pos + 16 > limit) {
              pos = limit;
              break;
            }
            final x = bd.getFloat32(pos, Endian.little);
            final y = bd.getFloat32(pos + 4, Endian.little);
            final w = bd.getFloat32(pos + 8, Endian.little);
            final h = bd.getFloat32(pos + 12, Endian.little);
            pos += 16;
            if (lineWidth > 0.0 && (w != 0.0 || h != 0.0)) {
              final rect = Rect.fromPoints(Offset(x, y), Offset(x + w, y + h));
              if (dashIntervals != null) {
                final dashed = _dashPath(
                  Path()..addRect(rect),
                  dashIntervals,
                  dashPhase,
                );
                drawWithOptionalShadow(
                  stroke: true,
                  drawBody: (paint) => canvas.drawPath(dashed, paint),
                );
              } else {
                drawWithOptionalShadow(
                  stroke: true,
                  drawBody: (paint) => canvas.drawRect(rect, paint),
                );
              }
            }
          case 0x33: // OP_FILL_ROUND_RECT (6 * f32: x, y, w, h, rx, ry)
            if (pos + 24 > limit) {
              pos = limit;
              break;
            }
            final x = bd.getFloat32(pos, Endian.little);
            final y = bd.getFloat32(pos + 4, Endian.little);
            final w = bd.getFloat32(pos + 8, Endian.little);
            final h = bd.getFloat32(pos + 12, Endian.little);
            final rx = math.max(0.0, bd.getFloat32(pos + 16, Endian.little));
            final ry = math.max(0.0, bd.getFloat32(pos + 20, Endian.little));
            pos += 24;
            if (w != 0.0 && h != 0.0) {
              final rrect = RRect.fromRectXY(
                Rect.fromPoints(Offset(x, y), Offset(x + w, y + h)),
                rx,
                ry,
              );
              drawWithOptionalShadow(
                stroke: false,
                drawBody: (paint) => canvas.drawRRect(rrect, paint),
              );
            }
          case 0x34: // OP_FILL_TEXT
            if (pos + 17 > limit) {
              pos = limit;
              break;
            }
            final x = bd.getFloat32(pos, Endian.little);
            final y = bd.getFloat32(pos + 4, Endian.little);
            final fontSize = math.max(
              1.0,
              bd.getFloat32(pos + 8, Endian.little),
            );
            final weight = bd.getUint16(pos + 12, Endian.little);
            final align = dl[pos + 14];
            final byteLen = bd.getUint16(pos + 15, Endian.little);
            pos += 17;
            if (pos + byteLen > limit) {
              pos = limit;
              break;
            }
            final text = utf8.decode(
              Uint8List.sublistView(dl, pos, pos + byteLen),
              allowMalformed: true,
            );
            pos += byteLen;
            if (text.isNotEmpty) {
              final fwIndex = ((weight.clamp(100, 900) ~/ 100) - 1).clamp(0, 8);
              final fw = FontWeight.values[fwIndex];
              final tp = TextPainter(
                text: TextSpan(
                  text: text,
                  style: TextStyle(
                    fontFamily: 'AetherRoboto',
                    fontFamilyFallback: aetherDefaultFontFallback,
                    fontSize: fontSize,
                    fontWeight: fw,
                    foreground: buildFillPaint(),
                  ),
                ),
                textDirection: TextDirection.ltr,
              )..layout();
              final baseline = tp.computeDistanceToActualBaseline(
                TextBaseline.alphabetic,
              );
              final dx = switch (align) {
                1 => x - tp.width * 0.5,
                2 => x - tp.width,
                _ => x,
              };
              final dy =
                  y -
                  (baseline.isFinite && baseline > 0
                      ? baseline
                      : tp.height * 0.8);
              if (hasShadow()) {
                final shadowTp = TextPainter(
                  text: TextSpan(
                    text: text,
                    style: TextStyle(
                      fontFamily: 'AetherRoboto',
                      fontFamilyFallback: aetherDefaultFontFallback,
                      fontSize: fontSize,
                      fontWeight: fw,
                      foreground: buildShadowPaint(stroke: false),
                    ),
                  ),
                  textDirection: TextDirection.ltr,
                )..layout();
                shadowTp.paint(canvas, Offset(dx + shadowDx, dy + shadowDy));
                shadowTp.dispose();
              }
              tp.paint(canvas, Offset(dx, dy));
              tp.dispose();
            }
          default:
            pos = limit;
        }
      }
    } finally {
      while (canvas.getSaveCount() > baseSave) {
        canvas.restore();
      }
    }
  }

  @override
  bool shouldRepaint(covariant Canvas2DPainter oldDelegate) {
    final a = displayList;
    final b = oldDelegate.displayList;
    if (identical(a, b)) {
      return false;
    }
    if (a == null || b == null || a.length != b.length) {
      return true;
    }
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) {
        return true;
      }
    }
    return false;
  }
}

enum _ToggleKind { checkbox, switchControl, radio }

/// Platform-adaptive checkbox widget used by `<Checkbox>` nodes (Material 3 on
/// Android, [CupertinoCheckbox] on iOS/macOS).
final class NodeCheckbox extends StatelessWidget {
  /// Creates an Aether checkbox.
  const NodeCheckbox({
    required this.value,
    required this.onChanged,
    this.activeColor,
    this.inactiveColor,
    this.checkColor,
    this.excludeSemantics = false,
    super.key,
  });

  /// Whether the checkbox is checked.
  final bool value;

  /// Callback invoked when toggled, or `null` when disabled.
  final ValueChanged<bool>? onChanged;

  /// Optional fill/border color when checked (`accent-color` or `color-primary`).
  final Color? activeColor;

  /// Optional border color when unchecked (`color-border-hover`).
  final Color? inactiveColor;

  /// Optional checkmark glyph color (`color-on-primary`).
  final Color? checkColor;

  /// When `true`, skips internal [Semantics] so an outer [NodeWidget] can
  /// own a single merged accessibility node without `CheckedState` conflicts.
  final bool excludeSemantics;

  @override
  Widget build(BuildContext context) {
    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final resolvedActive =
        activeColor ??
        resolveAetherTokenColor('color-primary', dark: isDark) ??
        const Color(0xFF2563EB);
    final resolvedInactive =
        inactiveColor ??
        resolveAetherTokenColor('color-border-hover', dark: isDark) ??
        const Color(0xFFCBD5E1);
    final resolvedCheck =
        checkColor ??
        resolveAetherTokenColor('color-on-primary', dark: isDark) ??
        const Color(0xFFFFFFFF);
    if (isAetherCupertinoPlatform(context)) {
      final box = SizedBox(
        width: 24,
        height: 24,
        child: Center(
          child: CupertinoCheckbox(
            value: value,
            activeColor: resolvedActive,
            checkColor: resolvedCheck,
            onChanged: onChanged != null
                ? (next) => onChanged!(next ?? false)
                : null,
          ),
        ),
      );
      if (excludeSemantics) {
        return ExcludeSemantics(child: box);
      }
      return Semantics(checked: value, enabled: onChanged != null, child: box);
    }
    final gesture = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onChanged != null ? () => onChanged!(!value) : null,
      child: SizedBox(
        width: 24,
        height: 24,
        child: Center(
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: value ? resolvedActive : const Color(0x00000000),
              border: Border.all(
                color: value ? resolvedActive : resolvedInactive,
                width: 2,
              ),
              borderRadius: const BorderRadius.all(Radius.circular(4)),
            ),
            child: SizedBox(
              width: 18,
              height: 18,
              child: value
                  ? Center(
                      child: CustomPaint(
                        size: const Size(11, 11),
                        painter: _CheckmarkPainter(color: resolvedCheck),
                      ),
                    )
                  : null,
            ),
          ),
        ),
      ),
    );
    if (excludeSemantics) {
      return gesture;
    }
    return Semantics(
      checked: value,
      enabled: onChanged != null,
      child: gesture,
    );
  }
}

/// Platform-adaptive switch widget used by `<Switch>` nodes (Material 3 on
/// Android, [CupertinoSwitch] on iOS/macOS).
final class NodeSwitch extends StatelessWidget {
  /// Creates an Aether switch.
  const NodeSwitch({
    required this.value,
    required this.onChanged,
    this.activeColor,
    this.inactiveColor,
    this.excludeSemantics = false,
    super.key,
  });

  /// Whether the switch is toggled on.
  final bool value;

  /// Callback invoked when toggled, or `null` when disabled.
  final ValueChanged<bool>? onChanged;

  /// Optional active track color (`accent-color` or `color-primary`).
  final Color? activeColor;

  /// Optional inactive track color (`color-surface-container`).
  final Color? inactiveColor;

  /// When `true`, skips internal [Semantics] so an outer [NodeWidget] can
  /// own a single merged accessibility node without `Tristate` conflicts.
  final bool excludeSemantics;

  @override
  Widget build(BuildContext context) {
    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final resolvedActive =
        activeColor ??
        resolveAetherTokenColor('color-primary', dark: isDark) ??
        const Color(0xFF2563EB);
    final resolvedInactive =
        inactiveColor ??
        resolveAetherTokenColor('color-surface-container', dark: isDark) ??
        const Color(0xFFF1F5F9);
    if (isAetherCupertinoPlatform(context)) {
      final box = SizedBox(
        width: 44,
        height: 26,
        child: FittedBox(
          fit: BoxFit.contain,
          child: CupertinoSwitch(
            value: value,
            activeTrackColor: resolvedActive,
            inactiveTrackColor: resolvedInactive,
            onChanged: onChanged,
          ),
        ),
      );
      if (excludeSemantics) {
        return ExcludeSemantics(child: box);
      }
      return Semantics(toggled: value, enabled: onChanged != null, child: box);
    }
    final gesture = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onChanged != null ? () => onChanged!(!value) : null,
      child: SizedBox(
        width: 44,
        height: 26,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: value ? resolvedActive : resolvedInactive,
            borderRadius: const BorderRadius.all(Radius.circular(13)),
          ),
          child: Align(
            alignment: value
                ? AlignmentDirectional.centerEnd
                : AlignmentDirectional.centerStart,
            child: const Padding(
              padding: EdgeInsets.symmetric(horizontal: 3),
              child: SizedBox(
                width: 20,
                height: 20,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: Color(0xFFFFFFFF),
                    shape: BoxShape.circle,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    if (excludeSemantics) {
      return gesture;
    }
    return Semantics(
      toggled: value,
      enabled: onChanged != null,
      child: gesture,
    );
  }
}

/// Platform-adaptive radio button widget used by `<RadioButton>` nodes
/// (Material 3 on Android, [CupertinoRadio] on iOS/macOS).
final class NodeRadio extends StatelessWidget {
  /// Creates an Aether radio button.
  const NodeRadio({
    required this.selected,
    required this.onSelected,
    this.activeColor,
    this.inactiveColor,
    this.excludeSemantics = false,
    super.key,
  });

  /// Whether this radio option is selected.
  final bool selected;

  /// Callback invoked when tapped, or `null` when disabled.
  final VoidCallback? onSelected;

  /// Optional selected ring/dot color (`accent-color` or `color-primary`).
  final Color? activeColor;

  /// Optional unselected ring color (`color-border-hover`).
  final Color? inactiveColor;

  /// When `true`, skips internal [Semantics] so an outer [NodeWidget] can
  /// own a single merged accessibility node without `CheckedState` conflicts.
  final bool excludeSemantics;

  @override
  Widget build(BuildContext context) {
    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final resolvedActive =
        activeColor ??
        resolveAetherTokenColor('color-primary', dark: isDark) ??
        const Color(0xFF2563EB);
    final resolvedInactive =
        inactiveColor ??
        resolveAetherTokenColor('color-border-hover', dark: isDark) ??
        const Color(0xFFCBD5E1);
    if (isAetherCupertinoPlatform(context)) {
      final box = SizedBox(
        width: 24,
        height: 24,
        child: Center(
          child: CupertinoRadio<bool>(
            value: true,
            groupValue: selected,
            activeColor: resolvedActive,
            onChanged: onSelected != null ? (_) => onSelected!() : null,
          ),
        ),
      );
      if (excludeSemantics) {
        return ExcludeSemantics(child: box);
      }
      return Semantics(
        inMutuallyExclusiveGroup: true,
        checked: selected,
        enabled: onSelected != null,
        child: box,
      );
    }
    final gesture = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onSelected,
      child: SizedBox(
        width: 24,
        height: 24,
        child: Center(
          child: DecoratedBox(
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              border: Border.all(
                color: selected ? resolvedActive : resolvedInactive,
                width: 2,
              ),
            ),
            child: SizedBox(
              width: 18,
              height: 18,
              child: selected
                  ? Center(
                      child: SizedBox(
                        width: 10,
                        height: 10,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            color: resolvedActive,
                            shape: BoxShape.circle,
                          ),
                        ),
                      ),
                    )
                  : null,
            ),
          ),
        ),
      ),
    );
    if (excludeSemantics) {
      return gesture;
    }
    return Semantics(
      inMutuallyExclusiveGroup: true,
      checked: selected,
      enabled: onSelected != null,
      child: gesture,
    );
  }
}

/// Platform-adaptive horizontal slider widget used by `<Slider>` nodes
/// (Material 3 on Android, [CupertinoSlider] on iOS/macOS).
final class NodeSlider extends StatefulWidget {
  /// Creates an Aether slider.
  const NodeSlider({
    required this.value,
    required this.min,
    required this.max,
    required this.onChanged,
    this.onChangeEnd,
    this.divisions,
    this.activeColor,
    this.inactiveColor,
    this.excludeSemantics = false,
    super.key,
  });

  /// Current numeric value in `[min, max]`.
  final double value;

  /// Minimum value.
  final double min;

  /// Maximum value.
  final double max;

  /// Optional discrete step count.
  final int? divisions;

  /// Callback invoked continuously when dragged or tapped, or `null` when
  /// disabled.
  final ValueChanged<double>? onChanged;

  /// Callback invoked once on commit (tap release or drag end), or `null` when
  /// disabled.
  final ValueChanged<double>? onChangeEnd;

  /// Optional active track and thumb color (`accent-color` or `color-primary`).
  final Color? activeColor;

  /// Optional inactive track color (`color-surface-container`).
  final Color? inactiveColor;

  /// When `true`, wraps [CupertinoSlider] in [ExcludeSemantics] so an outer
  /// [NodeWidget] can own unified slider accessibility semantics.
  final bool excludeSemantics;

  @override
  State<NodeSlider> createState() => _NodeSliderState();
}

final class _NodeSliderState extends State<NodeSlider> {
  double? _latestValue;
  bool _dirty = false;
  bool _dragging = false;

  void _emitAtPosition(double dx, double width) {
    final cb = widget.onChanged;
    if (cb == null || width <= 0) {
      return;
    }
    var frac = (dx / width).clamp(0.0, 1.0);
    final divs = widget.divisions;
    if (divs != null && divs > 0) {
      frac = (frac * divs).round() / divs;
    }
    final next = widget.min + frac * (widget.max - widget.min);
    _latestValue = next;
    _dirty = true;
    cb(next);
  }

  void _commitLatest() {
    if (!_dirty) {
      return;
    }
    _dirty = false;
    final committed = _latestValue;
    final endCb = widget.onChangeEnd;
    if (committed != null && endCb != null) {
      endCb(committed);
    }
  }

  @override
  Widget build(BuildContext context) {
    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final resolvedActive =
        widget.activeColor ??
        resolveAetherTokenColor('color-primary', dark: isDark) ??
        const Color(0xFF2563EB);
    final resolvedInactive =
        widget.inactiveColor ??
        resolveAetherTokenColor('color-surface-container', dark: isDark) ??
        const Color(0xFFF1F5F9);
    if (isAetherCupertinoPlatform(context)) {
      final safeMax = widget.max > widget.min ? widget.max : widget.min + 1.0;
      final slider = ConstrainedBox(
        constraints: const BoxConstraints(
          minWidth: 160,
          minHeight: 28,
          maxHeight: 28,
        ),
        child: CupertinoSlider(
          value: widget.value.clamp(widget.min, safeMax),
          min: widget.min,
          max: safeMax,
          divisions: widget.divisions,
          activeColor: resolvedActive,
          onChanged: widget.onChanged,
          onChangeEnd: widget.onChangeEnd,
        ),
      );
      return widget.excludeSemantics ? ExcludeSemantics(child: slider) : slider;
    }
    final span = widget.max > widget.min ? (widget.max - widget.min) : 1.0;
    final frac = ((widget.value - widget.min) / span).clamp(0.0, 1.0);
    return Builder(
      builder: (innerContext) {
        double currentWidth() {
          final ro = innerContext.findRenderObject();
          if (ro is RenderBox && ro.hasSize && ro.size.width > 0) {
            return ro.size.width;
          }
          return 160.0;
        }

        return GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: widget.onChanged != null
              ? (d) {
                  _dragging = false;
                  _emitAtPosition(d.localPosition.dx, currentWidth());
                }
              : null,
          onTapUp: widget.onChangeEnd != null ? (_) => _commitLatest() : null,
          onTapCancel: widget.onChangeEnd != null
              ? () {
                  scheduleMicrotask(() {
                    if (mounted && !_dragging) {
                      _commitLatest();
                    }
                  });
                }
              : null,
          onHorizontalDragStart: widget.onChanged != null
              ? (d) {
                  _dragging = true;
                  _emitAtPosition(d.localPosition.dx, currentWidth());
                }
              : null,
          onHorizontalDragUpdate: widget.onChanged != null
              ? (d) => _emitAtPosition(d.localPosition.dx, currentWidth())
              : null,
          onHorizontalDragEnd: widget.onChangeEnd != null
              ? (_) {
                  _dragging = false;
                  _commitLatest();
                }
              : null,
          onHorizontalDragCancel: widget.onChangeEnd != null
              ? () {
                  _dragging = false;
                  _commitLatest();
                }
              : null,
          child: ConstrainedBox(
            constraints: const BoxConstraints(
              minWidth: 160,
              minHeight: 28,
              maxHeight: 28,
            ),
            child: CustomPaint(
              size: const Size(160, 28),
              painter: _SliderTrackPainter(
                fraction: frac,
                activeColor: resolvedActive,
                inactiveColor: resolvedInactive,
              ),
            ),
          ),
        );
      },
    );
  }
}

final class _SliderTrackPainter extends CustomPainter {
  const _SliderTrackPainter({
    required this.fraction,
    required this.activeColor,
    required this.inactiveColor,
  });

  final double fraction;
  final Color activeColor;
  final Color inactiveColor;

  @override
  void paint(Canvas canvas, Size size) {
    final cy = size.height * 0.5;
    final activeX = size.width * fraction;
    canvas
      ..drawLine(
        Offset(0, cy),
        Offset(size.width, cy),
        Paint()
          ..color = inactiveColor
          ..strokeWidth = 4
          ..strokeCap = StrokeCap.round,
      )
      ..drawLine(
        Offset(0, cy),
        Offset(activeX, cy),
        Paint()
          ..color = activeColor
          ..strokeWidth = 4
          ..strokeCap = StrokeCap.round,
      )
      ..drawCircle(Offset(activeX, cy), 8, Paint()..color = activeColor);
  }

  @override
  bool shouldRepaint(covariant _SliderTrackPainter oldDelegate) =>
      oldDelegate.fraction != fraction ||
      oldDelegate.activeColor != activeColor ||
      oldDelegate.inactiveColor != inactiveColor;
}

/// Platform-adaptive progress indicator used by `<Progress>` nodes (Material 3
/// on Android, [CupertinoActivityIndicator] when circular on iOS/macOS).
final class NodeProgressIndicator extends StatelessWidget {
  /// Creates an Aether progress indicator.
  const NodeProgressIndicator({
    required this.value,
    required this.circular,
    this.activeColor,
    this.trackColor,
    this.diameter,
    this.excludeSemantics = false,
    super.key,
  });

  /// Determinate progress in `[0.0, 1.0]`, or `null` when indeterminate.
  final double? value;

  /// Whether to render a circular ring instead of a linear bar.
  final bool circular;

  /// Optional active bar/ring color (`accent-color`, `color`, or `color-primary`).
  final Color? activeColor;

  /// Optional background track color (`background-color` or `color-surface-container`).
  final Color? trackColor;

  /// Optional circular ring diameter in dp.
  final double? diameter;

  /// Whether ancestor node accessibility owns the `SemanticsNode`.
  final bool excludeSemantics;

  @override
  Widget build(BuildContext context) {
    final indicator = _buildIndicator(context);
    return excludeSemantics ? ExcludeSemantics(child: indicator) : indicator;
  }

  Widget _buildIndicator(BuildContext context) {
    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final resolvedActive =
        activeColor ??
        resolveAetherTokenColor('color-primary', dark: isDark) ??
        const Color(0xFF2563EB);
    final resolvedTrack =
        trackColor ??
        resolveAetherTokenColor('color-surface-container', dark: isDark) ??
        const Color(0xFFF1F5F9);
    final effective = (value ?? 0.65).clamp(0.0, 1.0);
    if (circular) {
      final sizeDp = diameter ?? 28.0;
      if (isAetherCupertinoPlatform(context)) {
        final radius = (sizeDp * 0.43).clamp(6.0, 24.0);
        return Center(
          child: SizedBox(
            width: sizeDp,
            height: sizeDp,
            child: Center(
              child: value != null
                  ? CupertinoActivityIndicator.partiallyRevealed(
                      progress: effective,
                      radius: radius,
                      color: resolvedActive,
                    )
                  : CupertinoActivityIndicator(
                      radius: radius,
                      color: resolvedActive,
                    ),
            ),
          ),
        );
      }
      return Center(
        child: SizedBox(
          width: sizeDp,
          height: sizeDp,
          child: CustomPaint(
            painter: _CircularProgressPainter(
              fraction: effective,
              activeColor: resolvedActive,
              trackColor: resolvedTrack,
            ),
          ),
        ),
      );
    }
    return SizedBox(
      height: 6,
      width: double.infinity,
      child: CustomPaint(
        painter: _LinearProgressPainter(
          fraction: effective,
          activeColor: resolvedActive,
          trackColor: resolvedTrack,
        ),
      ),
    );
  }
}

final class _LinearProgressPainter extends CustomPainter {
  const _LinearProgressPainter({
    required this.fraction,
    required this.activeColor,
    required this.trackColor,
  });

  final double fraction;
  final Color activeColor;
  final Color trackColor;

  @override
  void paint(Canvas canvas, Size size) {
    final bg = RRect.fromRectAndRadius(
      Offset.zero & size,
      const Radius.circular(3),
    );
    final fg = RRect.fromRectAndRadius(
      Rect.fromLTWH(0, 0, size.width * fraction, size.height),
      const Radius.circular(3),
    );
    canvas
      ..drawRRect(bg, Paint()..color = trackColor)
      ..drawRRect(fg, Paint()..color = activeColor);
  }

  @override
  bool shouldRepaint(covariant _LinearProgressPainter oldDelegate) =>
      oldDelegate.fraction != fraction ||
      oldDelegate.activeColor != activeColor ||
      oldDelegate.trackColor != trackColor;
}

final class _CircularProgressPainter extends CustomPainter {
  const _CircularProgressPainter({
    required this.fraction,
    required this.activeColor,
    required this.trackColor,
  });

  final double fraction;
  final Color activeColor;
  final Color trackColor;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    final stroke = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 3
      ..strokeCap = StrokeCap.round;
    canvas
      ..drawArc(
        rect.deflate(2),
        0,
        math.pi * 2,
        false,
        stroke..color = trackColor,
      )
      ..drawArc(
        rect.deflate(2),
        -math.pi * 0.5,
        math.pi * 2 * fraction,
        false,
        stroke..color = activeColor,
      );
  }

  @override
  bool shouldRepaint(covariant _CircularProgressPainter oldDelegate) =>
      oldDelegate.fraction != fraction ||
      oldDelegate.activeColor != activeColor ||
      oldDelegate.trackColor != trackColor;
}

/// [CustomPainter] rendering declarative `ClientSvgScene` vector primitives
/// (`rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, and
/// `<g>` groups) with live CEL expression evaluation.
final class SvgPainter extends CustomPainter {
  /// Creates an SVG scene painter.
  const SvgPainter({
    required this.scene,
    required this.evaluateExpr,
    required this.isDark,
    this.isHighContrast = false,
    this.currentColor,
  });

  /// Decoded SVG scene hierarchy.
  final ClientSvgScene scene;

  /// CEL expression evaluator bound to the active `AotEngine`.
  final String Function(ClientExpr? expr) evaluateExpr;

  /// Whether dark theme colors are active.
  final bool isDark;

  /// Whether high-contrast theme colors are active.
  final bool isHighContrast;

  /// Ambient CSS `currentColor` inherited from the node or ancestor button.
  final Color? currentColor;

  double _num(ClientExpr? expr, [double fallback = 0.0]) {
    if (expr == null) {
      return fallback;
    }
    final raw = evaluateExpr(expr).trim();
    if (raw.isEmpty) {
      return fallback;
    }
    return double.tryParse(raw) ?? fallback;
  }

  String _str(ClientExpr? expr) =>
      expr == null ? '' : evaluateExpr(expr).trim();

  @override
  void paint(Canvas canvas, Size size) {
    if (!size.width.isFinite ||
        !size.height.isFinite ||
        size.width <= 0 ||
        size.height <= 0) {
      return;
    }
    canvas.save();
    final root = scene.rootElement;
    if (root != null && root.viewBox.trim().isNotEmpty) {
      final xf = _SvgViewBoxTransform.fromViewBox(
        root.viewBox,
        root.preserveAspectRatio,
        size,
      );
      canvas.clipRect(Offset.zero & size);
      canvas.translate(xf.translateX, xf.translateY);
      canvas.scale(xf.scaleX, xf.scaleY);
    }
    final rootFill = root != null ? _str(root.fill) : '';
    final rootStroke = root != null ? _str(root.stroke) : '';
    final rootStrokeW = root?.strokeWidth != null
        ? _num(root!.strokeWidth, 1.0)
        : null;
    if (root != null) {
      _paintElement(
        canvas,
        root,
        inheritedFill: rootFill,
        inheritedStroke: rootStroke,
        inheritedStrokeWidth: rootStrokeW,
      );
    }
    for (final el in scene.childElements) {
      _paintElement(
        canvas,
        el,
        inheritedFill: rootFill,
        inheritedStroke: rootStroke,
        inheritedStrokeWidth: rootStrokeW,
      );
    }
    canvas.restore();
  }

  void _paintElement(
    Canvas canvas,
    ClientSvgElement el, {
    String inheritedFill = '',
    String inheritedStroke = '',
    double? inheritedStrokeWidth,
  }) {
    final ownFill = _str(el.fill);
    final ownStroke = _str(el.stroke);
    final fillRaw = ownFill.isNotEmpty ? ownFill : inheritedFill;
    final strokeRaw = ownStroke.isNotEmpty ? ownStroke : inheritedStroke;
    final strokeW = el.strokeWidth != null
        ? _num(el.strokeWidth, inheritedStrokeWidth ?? 1.0)
        : (inheritedStrokeWidth ?? 1.0);

    final effectiveCurrent =
        currentColor ??
        (isDark ? const Color(0xFFFFFFFF) : const Color(0xFF000000));
    final fillColor = _parseSvgColor(
      fillRaw.isEmpty && strokeRaw.isEmpty ? 'currentColor' : fillRaw,
      currentColor: effectiveCurrent,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    final strokeColor = _parseSvgColor(
      strokeRaw,
      currentColor: effectiveCurrent,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );

    switch (el.elementType) {
      case 2: // SVG_ELEMENT_TYPE_LINE
        if (strokeColor != null && strokeW > 0) {
          final paint = Paint()
            ..style = PaintingStyle.stroke
            ..color = strokeColor
            ..strokeWidth = strokeW;
          canvas.drawLine(
            Offset(_num(el.x1), _num(el.y1)),
            Offset(_num(el.x2), _num(el.y2)),
            paint,
          );
        }
      case 3: // SVG_ELEMENT_TYPE_RECT
        final rect = Rect.fromLTWH(
          _num(el.x),
          _num(el.y),
          math.max(0.0, _num(el.width)),
          math.max(0.0, _num(el.height)),
        );
        final rx = _num(el.rx);
        final ry = el.ry != null ? _num(el.ry) : rx;
        if (rx > 0 || ry > 0) {
          final rrect = RRect.fromRectXY(rect, rx, ry);
          _drawRRect(canvas, rrect, fillColor, strokeColor, strokeW);
        } else {
          _drawRect(canvas, rect, fillColor, strokeColor, strokeW);
        }
      case 4: // SVG_ELEMENT_TYPE_CIRCLE
        final center = Offset(_num(el.cx), _num(el.cy));
        final radius = math.max(0.0, _num(el.r));
        if (fillColor != null) {
          canvas.drawCircle(center, radius, Paint()..color = fillColor);
        }
        if (strokeColor != null && strokeW > 0) {
          canvas.drawCircle(
            center,
            radius,
            Paint()
              ..style = PaintingStyle.stroke
              ..color = strokeColor
              ..strokeWidth = strokeW,
          );
        }
      case 5: // SVG_ELEMENT_TYPE_ELLIPSE
        final oval = Rect.fromCenter(
          center: Offset(_num(el.cx), _num(el.cy)),
          width: math.max(0.0, _num(el.rx) * 2),
          height: math.max(0.0, _num(el.ry) * 2),
        );
        if (fillColor != null) {
          canvas.drawOval(oval, Paint()..color = fillColor);
        }
        if (strokeColor != null && strokeW > 0) {
          canvas.drawOval(
            oval,
            Paint()
              ..style = PaintingStyle.stroke
              ..color = strokeColor
              ..strokeWidth = strokeW,
          );
        }
      case 6: // SVG_ELEMENT_TYPE_PATH
        final d = _str(el.d);
        if (d.isNotEmpty) {
          final path = _parseSvgPath(d);
          _drawPath(canvas, path, fillColor, strokeColor, strokeW);
        }
      case 7: // SVG_ELEMENT_TYPE_POLYLINE
      case 8: // SVG_ELEMENT_TYPE_POLYGON
        final pts = _parsePoints(_str(el.points));
        if (pts.length >= 2) {
          final path = Path()..moveTo(pts.first.dx, pts.first.dy);
          for (var i = 1; i < pts.length; i++) {
            path.lineTo(pts[i].dx, pts[i].dy);
          }
          if (el.elementType == 8) {
            path.close();
          }
          _drawPath(
            canvas,
            path,
            el.elementType == 8 ? fillColor : null,
            strokeColor,
            strokeW,
          );
        }
      default:
        break;
    }

    for (final child in el.children) {
      _paintElement(
        canvas,
        child,
        inheritedFill: fillRaw,
        inheritedStroke: strokeRaw,
        inheritedStrokeWidth: strokeW,
      );
    }
  }

  static void _drawRect(
    Canvas canvas,
    Rect rect,
    Color? fill,
    Color? stroke,
    double strokeW,
  ) {
    if (fill != null) {
      canvas.drawRect(rect, Paint()..color = fill);
    }
    if (stroke != null && strokeW > 0) {
      canvas.drawRect(
        rect,
        Paint()
          ..style = PaintingStyle.stroke
          ..color = stroke
          ..strokeWidth = strokeW,
      );
    }
  }

  static void _drawRRect(
    Canvas canvas,
    RRect rrect,
    Color? fill,
    Color? stroke,
    double strokeW,
  ) {
    if (fill != null) {
      canvas.drawRRect(rrect, Paint()..color = fill);
    }
    if (stroke != null && strokeW > 0) {
      canvas.drawRRect(
        rrect,
        Paint()
          ..style = PaintingStyle.stroke
          ..color = stroke
          ..strokeWidth = strokeW,
      );
    }
  }

  static void _drawPath(
    Canvas canvas,
    Path path,
    Color? fill,
    Color? stroke,
    double strokeW,
  ) {
    if (fill != null) {
      canvas.drawPath(path, Paint()..color = fill);
    }
    if (stroke != null && strokeW > 0) {
      canvas.drawPath(
        path,
        Paint()
          ..style = PaintingStyle.stroke
          ..color = stroke
          ..strokeWidth = strokeW,
      );
    }
  }

  static List<Offset> _parsePoints(String raw) {
    if (raw.isEmpty) {
      return const <Offset>[];
    }
    final nums = raw
        .split(RegExp(r'[\s,]+'))
        .where((s) => s.isNotEmpty)
        .map(double.tryParse)
        .whereType<double>()
        .toList();
    final out = <Offset>[];
    for (var i = 0; i + 1 < nums.length; i += 2) {
      out.add(Offset(nums[i], nums[i + 1]));
    }
    return out;
  }

  /// Parses an SVG `d` path attribute into a Flutter [Path].
  static Path parseSvgPath(String d) => _parseSvgPath(d);

  static Path _parseSvgPath(String d) {
    final path = Path();
    final tokens = RegExp(
      r'[MmLlHhVvCcSsQqTtZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?',
    ).allMatches(d).map((m) => m.group(0)!).toList();
    var i = 0;
    var cmd = '';
    var prevCmd = '';
    var cx = 0.0;
    var cy = 0.0;
    var startX = 0.0;
    var startY = 0.0;
    var lastCtrlX = 0.0;
    var lastCtrlY = 0.0;

    double nextNum() =>
        i < tokens.length ? (double.tryParse(tokens[i++]) ?? 0.0) : 0.0;
    bool hasNumAhead() =>
        i < tokens.length && double.tryParse(tokens[i]) != null;

    while (i < tokens.length) {
      final tok = tokens[i];
      if (RegExp(r'^[A-Za-z]$').hasMatch(tok)) {
        cmd = tok;
        i++;
      } else if (cmd.isEmpty) {
        break;
      }

      switch (cmd) {
        case 'M':
          cx = nextNum();
          cy = nextNum();
          startX = cx;
          startY = cy;
          lastCtrlX = cx;
          lastCtrlY = cy;
          path.moveTo(cx, cy);
          prevCmd = 'M';
          cmd = 'L';
        case 'm':
          cx += nextNum();
          cy += nextNum();
          startX = cx;
          startY = cy;
          lastCtrlX = cx;
          lastCtrlY = cy;
          path.moveTo(cx, cy);
          prevCmd = 'm';
          cmd = 'l';
        case 'L':
          do {
            cx = nextNum();
            cy = nextNum();
            lastCtrlX = cx;
            lastCtrlY = cy;
            path.lineTo(cx, cy);
            prevCmd = 'L';
          } while (hasNumAhead());
        case 'l':
          do {
            cx += nextNum();
            cy += nextNum();
            lastCtrlX = cx;
            lastCtrlY = cy;
            path.lineTo(cx, cy);
            prevCmd = 'l';
          } while (hasNumAhead());
        case 'H':
          do {
            cx = nextNum();
            lastCtrlX = cx;
            lastCtrlY = cy;
            path.lineTo(cx, cy);
            prevCmd = 'H';
          } while (hasNumAhead());
        case 'h':
          do {
            cx += nextNum();
            lastCtrlX = cx;
            lastCtrlY = cy;
            path.lineTo(cx, cy);
            prevCmd = 'h';
          } while (hasNumAhead());
        case 'V':
          do {
            cy = nextNum();
            lastCtrlX = cx;
            lastCtrlY = cy;
            path.lineTo(cx, cy);
            prevCmd = 'V';
          } while (hasNumAhead());
        case 'v':
          do {
            cy += nextNum();
            lastCtrlX = cx;
            lastCtrlY = cy;
            path.lineTo(cx, cy);
            prevCmd = 'v';
          } while (hasNumAhead());
        case 'C':
          do {
            final x1 = nextNum();
            final y1 = nextNum();
            final x2 = nextNum();
            final y2 = nextNum();
            cx = nextNum();
            cy = nextNum();
            lastCtrlX = x2;
            lastCtrlY = y2;
            path.cubicTo(x1, y1, x2, y2, cx, cy);
            prevCmd = 'C';
          } while (hasNumAhead());
        case 'c':
          do {
            final x1 = cx + nextNum();
            final y1 = cy + nextNum();
            final x2 = cx + nextNum();
            final y2 = cy + nextNum();
            cx += nextNum();
            cy += nextNum();
            lastCtrlX = x2;
            lastCtrlY = y2;
            path.cubicTo(x1, y1, x2, y2, cx, cy);
            prevCmd = 'c';
          } while (hasNumAhead());
        case 'S':
          do {
            final isSmooth =
                prevCmd == 'C' ||
                prevCmd == 'c' ||
                prevCmd == 'S' ||
                prevCmd == 's';
            final x1 = isSmooth ? (2.0 * cx - lastCtrlX) : cx;
            final y1 = isSmooth ? (2.0 * cy - lastCtrlY) : cy;
            final x2 = nextNum();
            final y2 = nextNum();
            cx = nextNum();
            cy = nextNum();
            lastCtrlX = x2;
            lastCtrlY = y2;
            path.cubicTo(x1, y1, x2, y2, cx, cy);
            prevCmd = 'S';
          } while (hasNumAhead());
        case 's':
          do {
            final isSmooth =
                prevCmd == 'C' ||
                prevCmd == 'c' ||
                prevCmd == 'S' ||
                prevCmd == 's';
            final x1 = isSmooth ? (2.0 * cx - lastCtrlX) : cx;
            final y1 = isSmooth ? (2.0 * cy - lastCtrlY) : cy;
            final x2 = cx + nextNum();
            final y2 = cy + nextNum();
            cx += nextNum();
            cy += nextNum();
            lastCtrlX = x2;
            lastCtrlY = y2;
            path.cubicTo(x1, y1, x2, y2, cx, cy);
            prevCmd = 's';
          } while (hasNumAhead());
        case 'Q':
          do {
            final x1 = nextNum();
            final y1 = nextNum();
            cx = nextNum();
            cy = nextNum();
            lastCtrlX = x1;
            lastCtrlY = y1;
            path.quadraticBezierTo(x1, y1, cx, cy);
            prevCmd = 'Q';
          } while (hasNumAhead());
        case 'q':
          do {
            final x1 = cx + nextNum();
            final y1 = cy + nextNum();
            cx += nextNum();
            cy += nextNum();
            lastCtrlX = x1;
            lastCtrlY = y1;
            path.quadraticBezierTo(x1, y1, cx, cy);
            prevCmd = 'q';
          } while (hasNumAhead());
        case 'T':
          do {
            final isSmooth =
                prevCmd == 'Q' ||
                prevCmd == 'q' ||
                prevCmd == 'T' ||
                prevCmd == 't';
            final x1 = isSmooth ? (2.0 * cx - lastCtrlX) : cx;
            final y1 = isSmooth ? (2.0 * cy - lastCtrlY) : cy;
            cx = nextNum();
            cy = nextNum();
            lastCtrlX = x1;
            lastCtrlY = y1;
            path.quadraticBezierTo(x1, y1, cx, cy);
            prevCmd = 'T';
          } while (hasNumAhead());
        case 't':
          do {
            final isSmooth =
                prevCmd == 'Q' ||
                prevCmd == 'q' ||
                prevCmd == 'T' ||
                prevCmd == 't';
            final x1 = isSmooth ? (2.0 * cx - lastCtrlX) : cx;
            final y1 = isSmooth ? (2.0 * cy - lastCtrlY) : cy;
            cx += nextNum();
            cy += nextNum();
            lastCtrlX = x1;
            lastCtrlY = y1;
            path.quadraticBezierTo(x1, y1, cx, cy);
            prevCmd = 't';
          } while (hasNumAhead());
        case 'Z':
        case 'z':
          path.close();
          cx = startX;
          cy = startY;
          lastCtrlX = cx;
          lastCtrlY = cy;
          prevCmd = 'Z';
          cmd = '';
        default:
          cmd = '';
      }
    }
    return path;
  }

  static Color? _parseSvgColor(
    String raw, {
    Color? currentColor,
    bool isDark = false,
    bool isHighContrast = false,
  }) {
    final trimmed = raw.trim();
    final s = trimmed.toLowerCase();
    if (s.isEmpty || s == 'none' || s == 'transparent') {
      return null;
    }
    if (s == 'currentcolor') {
      return currentColor;
    }
    if (s.startsWith('var(--') && s.endsWith(')')) {
      final tokenKey = trimmed.substring(6, trimmed.length - 1).trim();
      return resolveAetherTokenColor(
        tokenKey,
        dark: isDark,
        highContrast: isHighContrast,
      );
    }
    if (s.startsWith('#')) {
      final hex = s.substring(1);
      if (hex.length == 3) {
        final r = int.tryParse('${hex[0]}${hex[0]}', radix: 16);
        final g = int.tryParse('${hex[1]}${hex[1]}', radix: 16);
        final b = int.tryParse('${hex[2]}${hex[2]}', radix: 16);
        if (r != null && g != null && b != null) {
          return Color.fromARGB(255, r, g, b);
        }
      } else if (hex.length == 6) {
        final rgb = int.tryParse(hex, radix: 16);
        if (rgb != null) {
          return Color(0xFF000000 | rgb);
        }
      } else if (hex.length == 8) {
        final rgba = int.tryParse(hex, radix: 16);
        if (rgba != null) {
          final r = (rgba >>> 24) & 0xFF;
          final g = (rgba >>> 16) & 0xFF;
          final b = (rgba >>> 8) & 0xFF;
          final a = rgba & 0xFF;
          return Color.fromARGB(a, r, g, b);
        }
      }
    }
    return switch (s) {
      'black' => const Color(0xFF000000),
      'white' => const Color(0xFFFFFFFF),
      'red' => const Color(0xFFFF0000),
      'green' => const Color(0xFF008000),
      'blue' => const Color(0xFF0000FF),
      'yellow' => const Color(0xFFFFFF00),
      'orange' => const Color(0xFFFFA500),
      'purple' => const Color(0xFF800080),
      'gray' || 'grey' => const Color(0xFF808080),
      _ => resolveAetherTokenColor(
        trimmed,
        dark: isDark,
        highContrast: isHighContrast,
      ),
    };
  }

  @override
  bool shouldRepaint(covariant SvgPainter oldDelegate) => true;
}

final class _ButtonScope extends InheritedWidget {
  const _ButtonScope({required this.contentColor, required super.child});

  final Color contentColor;

  static Color? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_ButtonScope>()?.contentColor;

  @override
  bool updateShouldNotify(covariant _ButtonScope oldWidget) =>
      oldWidget.contentColor != contentColor;
}

final class _SimpleSvgPathEntry {
  const _SimpleSvgPathEntry({required this.path, required this.color});

  final Path path;
  final Color color;
}

final class _SimpleSvgXmlData {
  const _SimpleSvgXmlData({
    required this.viewBoxMinX,
    required this.viewBoxMinY,
    required this.viewBoxWidth,
    required this.viewBoxHeight,
    required this.paths,
  });

  final double viewBoxMinX;
  final double viewBoxMinY;
  final double viewBoxWidth;
  final double viewBoxHeight;
  final List<_SimpleSvgPathEntry> paths;
}

final class _SimpleSvgXmlPainter extends CustomPainter {
  const _SimpleSvgXmlPainter(this.data);

  final _SimpleSvgXmlData data;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) {
      return;
    }
    final sx = data.viewBoxWidth > 0 ? size.width / data.viewBoxWidth : 1.0;
    final sy = data.viewBoxHeight > 0 ? size.height / data.viewBoxHeight : 1.0;
    canvas
      ..save()
      ..translate(-data.viewBoxMinX * sx, -data.viewBoxMinY * sy)
      ..scale(sx, sy);
    final paint = Paint()
      ..isAntiAlias = true
      ..style = PaintingStyle.fill;
    for (final entry in data.paths) {
      paint.color = entry.color;
      canvas.drawPath(entry.path, paint);
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _SimpleSvgXmlPainter oldDelegate) =>
      !identical(oldDelegate.data, data);
}

final Map<String, _SimpleSvgXmlData> _simpleSvgCache =
    <String, _SimpleSvgXmlData>{};

final RegExp _svgViewBoxRegex = RegExp(
  r'''viewBox=["']\s*(-?[0-9.]+)[\s,]+(-?[0-9.]+)[\s,]+([0-9.]+)[\s,]+([0-9.]+)\s*["']''',
);
final RegExp _svgStyleFillRegex = RegExp(
  r'''\.([a-zA-Z0-9_-]+)\s*\{[^}]*fill:\s*([^;}]+)''',
);
final RegExp _svgPathTagRegex = RegExp(
  r'''<path[^>]*d=["']([^"']+)["'][^>]*>''',
);
final RegExp _svgClassAttrRegex = RegExp(r'''class=["']([^"']+)["']''');
final RegExp _svgFillAttrRegex = RegExp(r'''fill=["']([^"']+)["']''');

_SimpleSvgXmlData? _resolveSimpleSvgForUrl(String url) {
  final cached = _simpleSvgCache[url];
  if (cached != null) {
    return cached;
  }
  String? xml;
  if (url.startsWith('data:image/svg+xml')) {
    final comma = url.indexOf(',');
    if (comma >= 0) {
      final header = url.substring(0, comma);
      final body = url.substring(comma + 1);
      try {
        if (header.contains(';base64')) {
          xml = utf8.decode(base64.decode(body));
        } else {
          xml = Uri.decodeComponent(body);
        }
      } on FormatException {
        xml = null;
      }
    }
  } else if (url.toLowerCase().endsWith('.svg')) {
    if (url.endsWith('/images/aetherux_logo_black.svg') ||
        url == 'images/aetherux_logo_black.svg') {
      xml = _kAetherUxLogoBlackSvg;
    } else if (url.endsWith('/images/aetherux_logo_white.svg') ||
        url == 'images/aetherux_logo_white.svg') {
      xml = _kAetherUxLogoWhiteSvg;
    } else if (url.endsWith('/images/aetherux_icon_black.svg') ||
        url == 'images/aetherux_icon_black.svg') {
      xml = _kAetherUxIconBlackSvg;
    } else if (url.endsWith('/images/aetherux_icon_white.svg') ||
        url == 'images/aetherux_icon_white.svg') {
      xml = _kAetherUxIconWhiteSvg;
    } else if (url.contains('googlesymbols/delete') ||
        url.endsWith('/delete.svg') ||
        url.endsWith('/trash.svg')) {
      xml = _kMaterialDeleteSvg;
    } else {
      final clean = url.startsWith('/') ? url.substring(1) : url;
      final srcDir = Platform.environment['TEST_SRCDIR'];
      final fromManifest = _manifestRunfile('apps/aetherux/src/$clean');
      final candidates = <String>[
        clean,
        if (srcDir != null && srcDir.isNotEmpty) ...<String>[
          '$srcDir/$clean',
          '$srcDir/_main/apps/aetherux/src/$clean',
        ],
        if (fromManifest != null) fromManifest,
      ];
      for (final path in candidates) {
        final f = File(path);
        if (f.existsSync()) {
          try {
            xml = f.readAsStringSync();
            break;
          } on IOException {
            // Ignore unreadable local candidate.
          }
        }
      }
    }
  }
  if (xml == null || xml.isEmpty) {
    return null;
  }
  final parsed = _parseSimpleSvgXml(xml);
  if (parsed != null) {
    _simpleSvgCache[url] = parsed;
  }
  return parsed;
}

_SimpleSvgXmlData? _parseSimpleSvgXml(String svgXml) {
  var vbMinX = 0.0;
  var vbMinY = 0.0;
  var vbW = 100.0;
  var vbH = 100.0;
  final vbMatch = _svgViewBoxRegex.firstMatch(svgXml);
  if (vbMatch != null) {
    vbMinX = double.tryParse(vbMatch.group(1) ?? '') ?? 0.0;
    vbMinY = double.tryParse(vbMatch.group(2) ?? '') ?? 0.0;
    vbW = double.tryParse(vbMatch.group(3) ?? '') ?? 100.0;
    vbH = double.tryParse(vbMatch.group(4) ?? '') ?? 100.0;
  }

  final styleFills = <String, Color>{};
  for (final m in _svgStyleFillRegex.allMatches(svgXml)) {
    final cls = m.group(1);
    final rawColor = m.group(2);
    if (cls != null && rawColor != null) {
      final c = SvgPainter._parseSvgColor(rawColor);
      if (c != null) {
        styleFills[cls] = c;
      }
    }
  }

  final paths = <_SimpleSvgPathEntry>[];
  for (final m in _svgPathTagRegex.allMatches(svgXml)) {
    final tag = m.group(0) ?? '';
    final d = m.group(1) ?? '';
    if (d.isEmpty) {
      continue;
    }
    var color = const Color(0xFF000000);
    final clsMatch = _svgClassAttrRegex.firstMatch(tag);
    if (clsMatch != null) {
      final cls = clsMatch.group(1);
      if (cls != null && styleFills.containsKey(cls)) {
        color = styleFills[cls]!;
      }
    }
    final fillMatch = _svgFillAttrRegex.firstMatch(tag);
    if (fillMatch != null) {
      final f = SvgPainter._parseSvgColor(fillMatch.group(1) ?? '');
      if (f != null) {
        color = f;
      }
    }
    paths.add(
      _SimpleSvgPathEntry(path: SvgPainter.parseSvgPath(d), color: color),
    );
  }
  if (paths.isEmpty) {
    return null;
  }
  return _SimpleSvgXmlData(
    viewBoxMinX: vbMinX,
    viewBoxMinY: vbMinY,
    viewBoxWidth: vbW,
    viewBoxHeight: vbH,
    paths: paths,
  );
}

const String _kAetherUxLogoBlackSvg = '''
<svg viewBox="0 0 192 32">
  <style>
    .cls-1 { fill: #000000; }
    .cls-2 { fill: #aaa9aa; }
    .cls-3 { fill: #686058; }
  </style>
  <path class="cls-3" d="M11.7,23.13c1.16-1.09,2.09-2.58,4.09-2.58s2.8.8,5.64,5.06l-3.41-11.57c-2.62.99-4.57,5.33-6.33,9.09Z"/>
  <path class="cls-1" d="M11.47,5.52c.57-1.09,1.09-3.62,4.41-3.62,3.73,0,4.21,2.81,4.64,3.62s10.86,21.55,10.86,21.55c0,0,1.45,2.55-.08,2.97,0,0-4.41.76-7.46-1.17-3.1-1.91-5.86-14.1-10.68-15.24,0,0-3.16-1.28-6.96,2.91,0,0,4.73-9.96,5.28-11.01Z"/>
  <path class="cls-2" d="M20.53,5.43c-.57-1.09-1.09-3.62-4.41-3.62-3.73,0-4.21,2.81-4.64,3.62S.62,26.98.62,26.98c0,0-1.45,2.55.08,2.97,0,0,4.41.76,7.46-1.17,3.1-1.91,5.86-14.1,10.68-15.24,0,0,3.39-1.28,7.2,2.91,0,0-4.96-9.96-5.51-11.01Z"/>
  <path class="cls-1" d="M58.61,25.52c0,1.09,0.17,2.1,1.2,2.56,0.2,0.11,0.33,0.11,0.33,0.2s-0.2,0.14-0.43,0.14h-3.6c-0.46-1.06-0.73-2.23-0.8-3.41h-0.06c-1.3,2.7-3.24,3.92-6.18,3.92-3.48,0-7.05-1.6-7.05-5.58,0-5.07,7.75-5.58,11.25-5.58h1.91v-1.09c0-3.21-1.5-5.47-4.88-5.47-3.07,0-4.88,0.9-6.07,3.84-0.14,0.3-0.2,0.57-0.27,0.57s-0.11-0.17-0.17-0.36l-0.87-3c2.75-1.44,4.91-1.67,7.88-1.67,3.81,0,7.81,1.36,7.81,5.58v9.39ZM55.16,18.39h-1.97c-3.6,0-7.32,1.06-7.32,5.47,0,2.44,1.77,4.21,4.14,4.21,3.94,0,5.15-4.14,5.15-7.35v-2.34Z"/>
  <path class="cls-1" d="M66.34,17.4c-0.06,0.77-0.11,1.47-0.11,2.17,0,6.21,3.21,8.52,6.45,8.52,3.84,0,6.68-2.64,7.81-6.54h0.7c-1.06,4.6-4.41,7.38-8.96,7.38-5.69,0-9.88-3.84-9.88-9.18s4.21-9.18,9.88-9.18c3.65,0,8.05,2.21,8.52,6.84h-14.43ZM76.56,16.75c0-3.27-1.58-5.58-5.04-5.58-3.04,0-4.68,2.7-5.04,5.58h10.08Z"/>
  <path class="cls-1" d="M83.64,12.95c-0.2,0-0.33-0.14-0.33-0.3s0.27-0.3,0.68-0.46c1.91-0.68,3.51-2.21,4.74-4.74,0.11-0.24,0.24-0.33,0.36-0.33,0.17,0,0.17,0.24,0.17,0.46v4.3h3.71l-0.24,1.06h-3.48v9.48c0,4.44,1.06,5.25,2.15,5.61,0.27,0.11,0.41,0.14,0.41,0.24s-0.24,0.14-0.54,0.14h-4.04c-0.93-0.43-1.41-1.17-1.41-2.44V12.95h-2.17Z"/>
  <path class="cls-1" d="M95.89,8.23c0-1.8-0.36-2.44-1.09-2.54-0.24-0.03-0.54-0.06-0.54-0.17,0-0.14,0.27-0.17,0.57-0.24,1.5-0.33,2.91-0.68,4.51-1.09v10.95h0.06c0.93-3.34,3.21-4.6,6.45-4.6,3.68,0,7.11,1.91,7.11,7.21v6.45c-0.06,3.18,0.36,3.65,1.33,3.97,0.24,0.06,0.43,0.17,0.43,0.24,0,0.11-0.17,0.11-0.49,0.11-0.3,0-1.17-0.11-3-0.11s-3,0.11-3.44,0.11c-0.2,0-0.36,0-0.36-0.11,0-0.06,0.06-0.17,0.3-0.2,1.2-0.14,1.8-1.03,1.8-4v-6.48c0-3.07-1.36-6.35-4.91-6.35-3.97,0-5.28,4.08-5.28,8.75v4.08c0,2.1,0.11,3.68,1.6,3.94,0.24,0.03,0.36,0.11,0.36,0.2,0,0.14-0.11,0.17-0.3,0.17-0.24,0-1.6-0.11-3.41-0.11s-3.34,0.11-3.57,0.11c-0.2,0-0.3-0.03-0.3-0.17,0-0.11,0.14-0.17,0.36-0.2,1.67-0.27,1.8-1.83,1.8-3.94V8.23Z"/>
  <path class="cls-1" d="M120.15,17.4c-0.06,0.77-0.11,1.47-0.11,2.17,0,6.21,3.21,8.52,6.45,8.52,3.84,0,6.68-2.64,7.81-6.54h0.7c-1.06,4.6-4.41,7.38-8.96,7.38-5.69,0-9.88-3.84-9.88-9.18s4.21-9.18,9.88-9.18c3.65,0,8.05,2.21,8.52,6.84h-14.43ZM130.37,16.75c0-3.27-1.58-5.58-5.04-5.58-3.04,0-4.68,2.7-5.04,5.58h10.08Z"/>
  <path class="cls-1" d="M142.22,15.21h0.06c1.3-2.78,3.65-4.81,6.78-4.68l-1.41,3.44c-0.57-0.43-1.36-0.54-2.07-0.54-1.91,0-3.18,2.44-3.18,4.6v6.15c0,2.1,0.17,3.68,1.91,4,0.24,0.06,0.33,0.14,0.33,0.2,0,0.11-0.11,0.11-0.27,0.11-0.24,0-1.88-0.11-3.71-0.11s-3.38,0.11-3.57,0.11c-0.17,0-0.3-0.03-0.3-0.11s0.14-0.14,0.36-0.17c1.58-0.57,1.8-1.23,1.8-4.04v-7.98c0-2.31-0.14-3.51-1.3-3.78-0.33-0.11-0.49-0.2-0.49-0.27,0.03-0.14,0.46-0.11,0.7-0.17,1.53-0.27,2.94-0.6,4.33-1.09v4.3Z"/>
  <path class="cls-2" d="M169.86,23.78c0,2.78,0.41,3.65,1.83,4,0.14,0.03,0.2,0.06,0.2,0.11,0,0.11-0.2,0.14-0.43,0.14h-3.97c-0.49-1.09-0.8-2.27-0.87-3.84h-0.06c-1.11,2.97-3.07,4.33-6.51,4.33-4.77,0-7.11-1.83-7.11-7.21v-6.75c0-1.94-0.14-2.34-1.06-2.67-0.27-0.06-0.49-0.17-0.49-0.27s0.2-0.11,0.49-0.14c1.5-0.2,2.91-0.54,4.51-0.98v10.81c0,3.07,1.36,6.35,4.91,6.35s5.15-3.3,5.15-6.42v-6.72c0-2.04-0.36-2.47-0.98-2.78-0.3-0.17-0.43-0.2-0.43-0.24,0-0.11,0.36-0.17,0.54-0.2,1.3-0.2,2.64-0.43,4.3-0.84v13.26Z"/>
  <path class="cls-2" d="M183.1,17.7l1.71-2.07c0.77-0.98,2.07-2.4,2.07-3.27,0-0.43-0.17-0.77-0.43-1.03-0.17-0.24-0.54-0.27-0.54-0.43,0-0.11,0.24-0.17,0.43-0.17,0.8,0,1.09,0.14,2.37,0.14,1.2,0,1.5-0.14,2.31-0.14,0.2,0,0.33,0,0.33,0.14,0,0.17-0.49,0.24-1.2,0.84-0.9,0.77-2.1,1.64-2.97,2.56l-3.68,4,3.48,4.71c0.84,1.17,3,4.04,4.3,4.84,0.41,0.24,0.68,0.3,0.7,0.41,0.03,0.06-0.17,0.11-0.33,0.11s-0.68-0.11-3.41-0.11c-2.54,0-3.38,0.11-3.57,0.11-0.17,0-0.3-0.03-0.3-0.14s0.33-0.14,0.57-0.2c0.36-0.17,0.57-0.46,0.57-0.87,0-0.46-0.9-1.77-1.91-3.13l-2.5-3.44-2.31,2.97c-1.14,1.27-1.91,2.78-1.91,3.54,0,0.43,0.27,0.9,0.68,0.98,0.27,0.11,0.43,0.14,0.43,0.2,0,0.11-0.2,0.11-0.43,0.11-0.17,0-0.98-0.11-2.27-0.11-1.36,0-2.5,0.11-2.7,0.11-0.17,0-0.3-0.03-0.3-0.14,0-0.14,0.33-0.11,0.8-0.41,1.83-1.2,2.91-2.4,4.47-4.21l3.27-3.71-3.34-4.63c-1.47-1.94-2.94-3.6-3.44-4-0.24-0.2-0.77-0.27-0.77-0.36,0-0.14,0.14-0.14,0.54-0.14,1.01,0,1.41,0.14,3,0.14s1.94-0.14,2.94-0.14c0.27,0,0.43,0,0.43,0.14,0,0.17-0.98,0.17-0.98,1.09,0,0.63,0.93,1.8,1.8,2.97l2.07,2.78Z"/>
</svg>
''';

const String _kAetherUxLogoWhiteSvg = '''
<svg viewBox="0 0 192 32">
  <style>
    .cls-1 { fill: #ffffff; }
    .cls-2 { fill: #aaa9aa; }
    .cls-3 { fill: #686058; }
  </style>
  <path class="cls-3" d="M11.7,23.13c1.16-1.09,2.09-2.58,4.09-2.58s2.8.8,5.64,5.06l-3.41-11.57c-2.62.99-4.57,5.33-6.33,9.09Z"/>
  <path class="cls-1" d="M11.47,5.52c.57-1.09,1.09-3.62,4.41-3.62,3.73,0,4.21,2.81,4.64,3.62s10.86,21.55,10.86,21.55c0,0,1.45,2.55-.08,2.97,0,0-4.41.76-7.46-1.17-3.1-1.91-5.86-14.1-10.68-15.24,0,0-3.16-1.28-6.96,2.91,0,0,4.73-9.96,5.28-11.01Z"/>
  <path class="cls-2" d="M20.53,5.43c-.57-1.09-1.09-3.62-4.41-3.62-3.73,0-4.21,2.81-4.64,3.62S.62,26.98.62,26.98c0,0-1.45,2.55.08,2.97,0,0,4.41.76,7.46-1.17,3.1-1.91,5.86-14.1,10.68-15.24,0,0,3.39-1.28,7.2,2.91,0,0-4.96-9.96-5.51-11.01Z"/>
  <path class="cls-1" d="M58.61,25.52c0,1.09,0.17,2.1,1.2,2.56,0.2,0.11,0.33,0.11,0.33,0.2s-0.2,0.14-0.43,0.14h-3.6c-0.46-1.06-0.73-2.23-0.8-3.41h-0.06c-1.3,2.7-3.24,3.92-6.18,3.92-3.48,0-7.05-1.6-7.05-5.58,0-5.07,7.75-5.58,11.25-5.58h1.91v-1.09c0-3.21-1.5-5.47-4.88-5.47-3.07,0-4.88,0.9-6.07,3.84-0.14,0.3-0.2,0.57-0.27,0.57s-0.11-0.17-0.17-0.36l-0.87-3c2.75-1.44,4.91-1.67,7.88-1.67,3.81,0,7.81,1.36,7.81,5.58v9.39ZM55.16,18.39h-1.97c-3.6,0-7.32,1.06-7.32,5.47,0,2.44,1.77,4.21,4.14,4.21,3.94,0,5.15-4.14,5.15-7.35v-2.34Z"/>
  <path class="cls-1" d="M66.34,17.4c-0.06,0.77-0.11,1.47-0.11,2.17,0,6.21,3.21,8.52,6.45,8.52,3.84,0,6.68-2.64,7.81-6.54h0.7c-1.06,4.6-4.41,7.38-8.96,7.38-5.69,0-9.88-3.84-9.88-9.18s4.21-9.18,9.88-9.18c3.65,0,8.05,2.21,8.52,6.84h-14.43ZM76.56,16.75c0-3.27-1.58-5.58-5.04-5.58-3.04,0-4.68,2.7-5.04,5.58h10.08Z"/>
  <path class="cls-1" d="M83.64,12.95c-0.2,0-0.33-0.14-0.33-0.3s0.27-0.3,0.68-0.46c1.91-0.68,3.51-2.21,4.74-4.74,0.11-0.24,0.24-0.33,0.36-0.33,0.17,0,0.17,0.24,0.17,0.46v4.3h3.71l-0.24,1.06h-3.48v9.48c0,4.44,1.06,5.25,2.15,5.61,0.27,0.11,0.41,0.14,0.41,0.24s-0.24,0.14-0.54,0.14h-4.04c-0.93-0.43-1.41-1.17-1.41-2.44V12.95h-2.17Z"/>
  <path class="cls-1" d="M95.89,8.23c0-1.8-0.36-2.44-1.09-2.54-0.24-0.03-0.54-0.06-0.54-0.17,0-0.14,0.27-0.17,0.57-0.24,1.5-0.33,2.91-0.68,4.51-1.09v10.95h0.06c0.93-3.34,3.21-4.6,6.45-4.6,3.68,0,7.11,1.91,7.11,7.21v6.45c-0.06,3.18,0.36,3.65,1.33,3.97,0.24,0.06,0.43,0.17,0.43,0.24,0,0.11-0.17,0.11-0.49,0.11-0.3,0-1.17-0.11-3-0.11s-3,0.11-3.44,0.11c-0.2,0-0.36,0-0.36-0.11,0-0.06,0.06-0.17,0.3-0.2,1.2-0.14,1.8-1.03,1.8-4v-6.48c0-3.07-1.36-6.35-4.91-6.35-3.97,0-5.28,4.08-5.28,8.75v4.08c0,2.1,0.11,3.68,1.6,3.94,0.24,0.03,0.36,0.11,0.36,0.2,0,0.14-0.11,0.17-0.3,0.17-0.24,0-1.6-0.11-3.41-0.11s-3.34,0.11-3.57,0.11c-0.2,0-0.3-0.03-0.3-0.17,0-0.11,0.14-0.17,0.36-0.2,1.67-0.27,1.8-1.83,1.8-3.94V8.23Z"/>
  <path class="cls-1" d="M120.15,17.4c-0.06,0.77-0.11,1.47-0.11,2.17,0,6.21,3.21,8.52,6.45,8.52,3.84,0,6.68-2.64,7.81-6.54h0.7c-1.06,4.6-4.41,7.38-8.96,7.38-5.69,0-9.88-3.84-9.88-9.18s4.21-9.18,9.88-9.18c3.65,0,8.05,2.21,8.52,6.84h-14.43ZM130.37,16.75c0-3.27-1.58-5.58-5.04-5.58-3.04,0-4.68,2.7-5.04,5.58h10.08Z"/>
  <path class="cls-1" d="M142.22,15.21h0.06c1.3-2.78,3.65-4.81,6.78-4.68l-1.41,3.44c-0.57-0.43-1.36-0.54-2.07-0.54-1.91,0-3.18,2.44-3.18,4.6v6.15c0,2.1,0.17,3.68,1.91,4,0.24,0.06,0.33,0.14,0.33,0.2,0,0.11-0.11,0.11-0.27,0.11-0.24,0-1.88-0.11-3.71-0.11s-3.38,0.11-3.57,0.11c-0.17,0-0.3-0.03-0.3-0.11s0.14-0.14,0.36-0.17c1.58-0.57,1.8-1.23,1.8-4.04v-7.98c0-2.31-0.14-3.51-1.3-3.78-0.33-0.11-0.49-0.2-0.49-0.27,0.03-0.14,0.46-0.11,0.7-0.17,1.53-0.27,2.94-0.6,4.33-1.09v4.3Z"/>
  <path class="cls-2" d="M169.86,23.78c0,2.78,0.41,3.65,1.83,4,0.14,0.03,0.2,0.06,0.2,0.11,0,0.11-0.2,0.14-0.43,0.14h-3.97c-0.49-1.09-0.8-2.27-0.87-3.84h-0.06c-1.11,2.97-3.07,4.33-6.51,4.33-4.77,0-7.11-1.83-7.11-7.21v-6.75c0-1.94-0.14-2.34-1.06-2.67-0.27-0.06-0.49-0.17-0.49-0.27s0.2-0.11,0.49-0.14c1.5-0.2,2.91-0.54,4.51-0.98v10.81c0,3.07,1.36,6.35,4.91,6.35s5.15-3.3,5.15-6.42v-6.72c0-2.04-0.36-2.47-0.98-2.78-0.3-0.17-0.43-0.2-0.43-0.24,0-0.11,0.36-0.17,0.54-0.2,1.3-0.2,2.64-0.43,4.3-0.84v13.26Z"/>
  <path class="cls-2" d="M183.1,17.7l1.71-2.07c0.77-0.98,2.07-2.4,2.07-3.27,0-0.43-0.17-0.77-0.43-1.03-0.17-0.24-0.54-0.27-0.54-0.43,0-0.11,0.24-0.17,0.43-0.17,0.8,0,1.09,0.14,2.37,0.14,1.2,0,1.5-0.14,2.31-0.14,0.2,0,0.33,0,0.33,0.14,0,0.17-0.49,0.24-1.2,0.84-0.9,0.77-2.1,1.64-2.97,2.56l-3.68,4,3.48,4.71c0.84,1.17,3,4.04,4.3,4.84,0.41,0.24,0.68,0.3,0.7,0.41,0.03,0.06-0.17,0.11-0.33,0.11s-0.68-0.11-3.41-0.11c-2.54,0-3.38,0.11-3.57,0.11-0.17,0-0.3-0.03-0.3-0.14s0.33-0.14,0.57-0.2c0.36-0.17,0.57-0.46,0.57-0.87,0-0.46-0.9-1.77-1.91-3.13l-2.5-3.44-2.31,2.97c-1.14,1.27-1.91,2.78-1.91,3.54,0,0.43,0.27,0.9,0.68,0.98,0.27,0.11,0.43,0.14,0.43,0.2,0,0.11-0.2,0.11-0.43,0.11-0.17,0-0.98-0.11-2.27-0.11-1.36,0-2.5,0.11-2.7,0.11-0.17,0-0.3-0.03-0.3-0.14,0-0.14,0.33-0.11,0.8-0.41,1.83-1.2,2.91-2.4,4.47-4.21l3.27-3.71-3.34-4.63c-1.47-1.94-2.94-3.6-3.44-4-0.24-0.2-0.77-0.27-0.77-0.36,0-0.14,0.14-0.14,0.54-0.14,1.01,0,1.41,0.14,3,0.14s1.94-0.14,2.94-0.14c0.27,0,0.43,0,0.43,0.14,0,0.17-0.98,0.17-0.98,1.09,0,0.63,0.93,1.8,1.8,2.97l2.07,2.78Z"/>
</svg>
''';

const String _kAetherUxIconBlackSvg = '''
<svg viewBox="0 0 32 32">
  <style>
    .cls-1 { fill: #000000; }
    .cls-2 { fill: #aaa9aa; }
    .cls-3 { fill: #686058; }
  </style>
  <path class="cls-3" d="M11.7,23.13c1.16-1.09,2.09-2.58,4.09-2.58s2.8.8,5.64,5.06l-3.41-11.57c-2.62.99-4.57,5.33-6.33,9.09Z"/>
  <path class="cls-1" d="M11.47,5.52c.57-1.09,1.09-3.62,4.41-3.62,3.73,0,4.21,2.81,4.64,3.62s10.86,21.55,10.86,21.55c0,0,1.45,2.55-.08,2.97,0,0-4.41.76-7.46-1.17-3.1-1.91-5.86-14.1-10.68-15.24,0,0-3.16-1.28-6.96,2.91,0,0,4.73-9.96,5.28-11.01Z"/>
  <path class="cls-2" d="M20.53,5.43c-.57-1.09-1.09-3.62-4.41-3.62-3.73,0-4.21,2.81-4.64,3.62S.62,26.98.62,26.98c0,0-1.45,2.55.08,2.97,0,0,4.41.76,7.46-1.17,3.1-1.91,5.86-14.1,10.68-15.24,0,0,3.39-1.28,7.2,2.91,0,0-4.96-9.96-5.51-11.01Z"/>
</svg>
''';

const String _kAetherUxIconWhiteSvg = '''
<svg viewBox="0 0 32 32">
  <style>
    .cls-1 { fill: #5a5859; }
    .cls-2 { fill: #aaa9aa; }
    .cls-3 { fill: #ffffff; }
  </style>
  <path class="cls-1" d="M11.7,23.13c1.16-1.09,2.09-2.58,4.09-2.58s2.8.8,5.64,5.06l-3.41-11.57c-2.62.99-4.57,5.33-6.33,9.09Z"/>
  <path class="cls-2" d="M11.47,5.52c.57-1.09,1.09-3.62,4.41-3.62,3.73,0,4.21,2.81,4.64,3.62s10.86,21.55,10.86,21.55c0,0,1.45,2.55-.08,2.97,0,0-4.41.76-7.46-1.17-3.1-1.91-5.86-14.1-10.68-15.24,0,0-3.16-1.28-6.96,2.91,0,0,4.73-9.96,5.28-11.01Z"/>
  <path class="cls-3" d="M20.53,5.43c-.57-1.09-1.09-3.62-4.41-3.62-3.73,0-4.21,2.81-4.64,3.62S.62,26.98.62,26.98c0,0-1.45,2.55.08,2.97,0,0,4.41.76,7.46-1.17,3.1-1.91,5.86-14.1,10.68-15.24,0,0,3.39-1.28,7.2,2.91,0,0-4.96-9.96-5.51-11.01Z"/>
</svg>
''';

const String _kMaterialDeleteSvg = '''
<svg viewBox="0 0 24 24">
  <path fill="#64748b" d="M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM8 9h8v10H8V9zm7.5-5l-1-1h-5l-1 1H5v2h14V4h-3.5z"/>
</svg>
''';

final Map<String, ui.Image> _predecodedImages = <String, ui.Image>{};

/// Registers a pre-decoded [ui.Image] under [urlKey] so `<Image>` and `<Video>`
/// nodes matching [urlKey] render synchronously via [RawImage].
void registerAetherDecodedImage(String urlKey, ui.Image image) {
  _predecodedImages[urlKey] = image;
  if (urlKey.startsWith('/')) {
    _predecodedImages[urlKey.substring(1)] = image;
  } else {
    _predecodedImages['/$urlKey'] = image;
  }
}

ui.Image? _lookupPredecodedImage(String url) {
  if (url.isEmpty) {
    return null;
  }
  return _predecodedImages[url];
}

/// The runfiles manifest's lines, read once (empty outside a test with one).
List<String>? _runfilesManifest;

/// The runfile whose runfiles path is [rel] or ends with `/[rel]`, looked up in
/// the runfiles manifest, else under the test's package (dev-time lookup of the
/// app's sources).
String? _manifestRunfile(String rel) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  final lines = _runfilesManifest ??= _readRunfilesManifest();
  for (final line in lines) {
    final space = line.indexOf(' ');
    final key = space < 0 ? line : line.substring(0, space);
    if (key == rel || key.endsWith('/$rel')) {
      if (srcDir != null && File('$srcDir/$key').existsSync()) {
        return '$srcDir/$key';
      }
      return space < 0 ? null : line.substring(space + 1);
    }
  }
  return lines.isEmpty ? _testPackageRunfile(rel) : null;
}

/// [rel] under the nearest ancestor of the test's package (`$TEST_TARGET`) that
/// has it, for runfiles trees without a manifest (e.g. remote execution).
String? _testPackageRunfile(String rel) {
  final env = Platform.environment;
  final srcDir = env['TEST_SRCDIR'];
  final target = env['TEST_TARGET'];
  if (srcDir == null || srcDir.isEmpty || target == null) {
    return null;
  }
  final workspace = env['TEST_WORKSPACE'] ?? '';
  final package = target.replaceFirst(RegExp('^/+'), '').split(':').first;
  final parts = package.isEmpty ? <String>[] : package.split('/');
  for (var i = parts.length; i > 0; i--) {
    final path = [
      srcDir,
      workspace,
      ...parts.take(i),
      rel,
    ].where((p) => p.isNotEmpty).join('/');
    if (FileSystemEntity.typeSync(path) != FileSystemEntityType.notFound) {
      return path;
    }
  }
  return null;
}

List<String> _readRunfilesManifest() {
  final env = Platform.environment;
  for (final dir in <String?>[env['RUNFILES_DIR'], env['TEST_SRCDIR']]) {
    if (dir == null || dir.isEmpty) {
      continue;
    }
    final manifest = File('$dir/MANIFEST');
    try {
      if (manifest.existsSync()) {
        return manifest.readAsLinesSync();
      }
    } on IOException {
      return const <String>[];
    }
  }
  return const <String>[];
}

File? _resolveLocalRasterFile(String url) {
  if (url.isEmpty ||
      url.startsWith('http://') ||
      url.startsWith('https://') ||
      url.startsWith('data:')) {
    return null;
  }
  final clean = url.startsWith('/') ? url.substring(1) : url;
  final srcDir = Platform.environment['TEST_SRCDIR'];
  final fromManifest = _manifestRunfile('apps/aetherux/src/$clean');
  final candidates = <String>[
    clean,
    if (srcDir != null && srcDir.isNotEmpty) ...<String>[
      '$srcDir/$clean',
      '$srcDir/_main/apps/aetherux/src/$clean',
    ],
    if (fromManifest != null) fromManifest,
  ];
  for (final p in candidates) {
    final f = File(p);
    if (f.existsSync()) {
      return f;
    }
  }
  return null;
}

final class _CheckmarkPainter extends CustomPainter {
  const _CheckmarkPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2.0
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    final path = Path()
      ..moveTo(size.width * 0.15, size.height * 0.52)
      ..lineTo(size.width * 0.42, size.height * 0.78)
      ..lineTo(size.width * 0.85, size.height * 0.22);
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(covariant _CheckmarkPainter oldDelegate) =>
      oldDelegate.color != color;
}

final class _ChevronDownPainter extends CustomPainter {
  const _ChevronDownPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.8
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    final path = Path()
      ..moveTo(size.width * 0.18, size.height * 0.35)
      ..lineTo(size.width * 0.50, size.height * 0.68)
      ..lineTo(size.width * 0.82, size.height * 0.35);
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(covariant _ChevronDownPainter oldDelegate) =>
      oldDelegate.color != color;
}

final class _FallbackRasterPainter extends CustomPainter {
  const _FallbackRasterPainter({required this.url, required this.alt});

  final String url;
  final String alt;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) {
      return;
    }
    final rect = Offset.zero & size;
    final lower = url.toLowerCase();
    final List<Color> gradientColors;
    if (lower.contains('oceans')) {
      gradientColors = const <Color>[
        Color(0xFF0C4A6E),
        Color(0xFF0284C7),
        Color(0xFF38BDF8),
      ];
    } else if (lower.contains('unsplash')) {
      gradientColors = const <Color>[
        Color(0xFF4F46E5),
        Color(0xFFEC4899),
        Color(0xFFF59E0B),
      ];
    } else if (lower.contains('brighton')) {
      gradientColors = const <Color>[
        Color(0xFF0369A1),
        Color(0xFF38BDF8),
        Color(0xFFFDE047),
      ];
    } else if (lower.contains('oxford')) {
      gradientColors = const <Color>[
        Color(0xFF1E3A8A),
        Color(0xFF3B82F6),
        Color(0xFF93C5FD),
      ];
    } else {
      gradientColors = const <Color>[
        Color(0xFF0F766E),
        Color(0xFF14B8A6),
        Color(0xFF99F6E4),
      ];
    }

    canvas
      ..save()
      ..clipRect(rect)
      ..drawRect(
        rect,
        Paint()
          ..shader = LinearGradient(
            begin: Alignment.topLeft,
            end: Alignment.bottomRight,
            colors: gradientColors,
          ).createShader(rect),
      );

    // Decorative sun / orb and horizon wave for visual depth.
    final sunRadius = math.min(size.width, size.height) * 0.16;
    canvas.drawCircle(
      Offset(size.width * 0.78, size.height * 0.28),
      sunRadius,
      Paint()..color = const Color(0x44FFFFFF),
    );

    final hill = Path()
      ..moveTo(0, size.height)
      ..lineTo(0, size.height * 0.68)
      ..quadraticBezierTo(
        size.width * 0.32,
        size.height * 0.46,
        size.width * 0.62,
        size.height * 0.66,
      )
      ..quadraticBezierTo(
        size.width * 0.82,
        size.height * 0.78,
        size.width,
        size.height * 0.58,
      )
      ..lineTo(size.width, size.height)
      ..close();
    canvas
      ..drawPath(hill, Paint()..color = const Color(0x330F172A))
      ..restore();
  }

  @override
  bool shouldRepaint(covariant _FallbackRasterPainter oldDelegate) =>
      oldDelegate.url != url || oldDelegate.alt != alt;
}

final class _AxisClipper extends CustomClipper<Rect> {
  const _AxisClipper({required this.clipX, required this.clipY});

  final bool clipX;
  final bool clipY;

  @override
  Rect getClip(Size size) {
    const bleed = 100000.0;
    return Rect.fromLTRB(
      clipX ? 0.0 : -bleed,
      clipY ? 0.0 : -bleed,
      clipX ? size.width : size.width + bleed,
      clipY ? size.height : size.height + bleed,
    );
  }

  @override
  bool shouldReclip(covariant _AxisClipper oldClipper) =>
      oldClipper.clipX != clipX || oldClipper.clipY != clipY;
}

final class _FractionalRRectClipper extends CustomClipper<RRect> {
  const _FractionalRRectClipper(this.fractionalRadius);

  final FractionalBorderRadius fractionalRadius;

  @override
  RRect getClip(Size size) =>
      fractionalRadius.resolveForSize(size).toRRect(Offset.zero & size);

  @override
  bool shouldReclip(covariant _FractionalRRectClipper oldClipper) =>
      oldClipper.fractionalRadius != fractionalRadius;
}

final class _FractionalBoxPainter extends CustomPainter {
  const _FractionalBoxPainter({
    required this.baseDecoration,
    required this.fractionalRadius,
  });

  final BoxDecoration baseDecoration;
  final FractionalBorderRadius fractionalRadius;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) {
      return;
    }
    final resolved = baseDecoration.copyWith(
      borderRadius: fractionalRadius.resolveForSize(size),
    );
    final boxPainter = resolved.createBoxPainter();
    boxPainter.paint(canvas, Offset.zero, ImageConfiguration(size: size));
    boxPainter.dispose();
  }

  @override
  bool shouldRepaint(covariant _FractionalBoxPainter oldDelegate) =>
      oldDelegate.baseDecoration != baseDecoration ||
      oldDelegate.fractionalRadius != fractionalRadius;
}

final class _TouchFeedbackPainter extends CustomPainter {
  const _TouchFeedbackPainter({
    required this.feedback,
    required this.fallbackRadius,
    required this.fractionalRadius,
    required this.isDark,
  });

  final ResolvedTouchFeedback feedback;
  final BorderRadius? fallbackRadius;
  final FractionalBorderRadius? fractionalRadius;
  final bool isDark;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0 || feedback.enabled == false) {
      return;
    }
    final rawColor =
        feedback.color ??
        (isDark ? const Color(0x2EFFFFFF) : const Color(0x1F0F172A));
    final color = feedback.color != null && rawColor.a >= 0.99
        ? rawColor.withValues(alpha: 0.22)
        : rawColor;
    final paint = Paint()..color = color;
    final rect = Offset.zero & size;
    final clipToView = feedback.clipToView ?? true;

    BorderRadius? cornerRadius;
    if (feedback.cornerRadiusDp != null && feedback.cornerRadiusDp! >= 0) {
      cornerRadius = BorderRadius.circular(feedback.cornerRadiusDp!);
    } else if (fractionalRadius != null && fractionalRadius!.hasPercentage) {
      cornerRadius = fractionalRadius!.resolveForSize(size);
    } else {
      cornerRadius = fallbackRadius;
    }

    canvas.save();
    if (clipToView) {
      if (cornerRadius != null) {
        canvas.clipRRect(cornerRadius.toRRect(rect));
      } else {
        canvas.clipRect(rect);
      }
    }
    if (feedback.radiusDp != null && feedback.radiusDp! > 0) {
      canvas.drawCircle(rect.center, feedback.radiusDp!, paint);
    } else if (cornerRadius != null) {
      canvas.drawRRect(cornerRadius.toRRect(rect), paint);
    } else {
      canvas.drawRect(rect, paint);
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _TouchFeedbackPainter oldDelegate) =>
      oldDelegate.feedback != feedback ||
      oldDelegate.fallbackRadius != fallbackRadius ||
      oldDelegate.fractionalRadius != fractionalRadius ||
      oldDelegate.isDark != isDark;
}

final class _HitSlopBox extends SingleChildRenderObjectWidget {
  const _HitSlopBox({required this.slop, required super.child});

  final EdgeInsets slop;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderHitSlopBox(slop);

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderHitSlopBox renderObject,
  ) {
    renderObject.slop = slop;
  }
}

final class _RenderHitSlopBox extends RenderProxyBox {
  _RenderHitSlopBox(this._slop);

  EdgeInsets _slop;
  EdgeInsets get slop => _slop;
  set slop(EdgeInsets value) {
    if (_slop == value) {
      return;
    }
    _slop = value;
  }

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) {
    final expanded = Rect.fromLTRB(
      -_slop.left,
      -_slop.top,
      size.width + _slop.right,
      size.height + _slop.bottom,
    );
    if (!expanded.contains(position)) {
      return false;
    }
    final clamped = size.contains(position)
        ? position
        : Offset(
            position.dx.clamp(0.0, math.max(0.0, size.width - 0.001)),
            position.dy.clamp(0.0, math.max(0.0, size.height - 0.001)),
          );
    final hitChild = result.addWithPaintOffset(
      offset: position - clamped,
      position: position,
      hitTest: (res, transformed) =>
          super.hitTestChildren(res, position: transformed),
    );
    if (hitChild || hitTestSelf(clamped)) {
      result.add(BoxHitTestEntry(this, position));
      return true;
    }
    return false;
  }
}

final class _RichTextView extends StatefulWidget {
  const _RichTextView({
    required this.tree,
    required this.node,
    required this.typo,
    required this.dir,
    required this.onRunTap,
  });

  final UpbTree tree;
  final UpbNode node;
  final ResolvedTypography typo;
  final TextDirection dir;
  final void Function(List<ClientAction> actions) onRunTap;

  @override
  State<_RichTextView> createState() => _RichTextViewState();
}

final class _RichTextViewState extends State<_RichTextView> {
  final List<GestureRecognizer> _recognizers = <GestureRecognizer>[];

  void _disposeRecognizers() {
    for (final r in _recognizers) {
      r.dispose();
    }
    _recognizers.clear();
  }

  @override
  void dispose() {
    _disposeRecognizers();
    super.dispose();
  }

  static int _clampUtf16Boundary(String text, int index, {required bool end}) {
    final clamped = index.clamp(0, text.length);
    if (clamped <= 0 || clamped >= text.length) {
      return clamped;
    }
    final prevUnit = text.codeUnitAt(clamped - 1);
    final curUnit = text.codeUnitAt(clamped);
    // Avoid splitting a UTF-16 high/low surrogate pair.
    if ((prevUnit & 0xFC00) == 0xD800 && (curUnit & 0xFC00) == 0xDC00) {
      return end ? clamped - 1 : clamped + 1;
    }
    return clamped;
  }

  static bool _spanHasWidgetPlaceholder(InlineSpan span) {
    if (span is WidgetSpan) {
      return true;
    }
    if (span is TextSpan && span.children != null) {
      for (final c in span.children!) {
        if (_spanHasWidgetPlaceholder(c)) {
          return true;
        }
      }
    }
    return false;
  }

  bool _measuresWithinBounds(
    TextSpan candidate,
    double maxWidth,
    int? maxLines,
  ) {
    if (_spanHasWidgetPlaceholder(candidate)) {
      // TextPainter requires placeholder dimensions when WidgetSpans exist;
      // measure using the flattened plain-text representation instead.
      final plain = candidate.toPlainText(includePlaceholders: true);
      final tp = TextPainter(
        text: TextSpan(text: plain, style: candidate.style),
        textAlign: widget.typo.textAlign,
        textDirection: widget.dir,
        maxLines: maxLines,
        locale: candidate.style?.locale,
      )..layout(maxWidth: maxWidth);
      final fits =
          !tp.didExceedMaxLines &&
          (widget.typo.softWrap || tp.width <= maxWidth + 0.5);
      tp.dispose();
      return fits;
    }
    final tp = TextPainter(
      text: candidate,
      textAlign: widget.typo.textAlign,
      textDirection: widget.dir,
      maxLines: maxLines,
      locale: candidate.style?.locale,
    )..layout(maxWidth: maxWidth);
    final fits =
        !tp.didExceedMaxLines &&
        (widget.typo.softWrap || tp.width <= maxWidth + 0.5);
    tp.dispose();
    return fits;
  }

  @override
  Widget build(BuildContext context) {
    final typo = widget.typo;
    final tree = widget.tree;
    final node = widget.node;
    final dir = widget.dir;

    final plainForDry = typo.plainRenderedText(tree, node);
    return _DryTextHost(
      typo: typo,
      plainText: plainForDry,
      dir: dir,
      child: LayoutBuilder(
        builder: (_, constraints) {
          _disposeRecognizers();
          final maxWidth = constraints.hasBoundedWidth
              ? constraints.maxWidth
              : double.infinity;
          final maxHeight = constraints.hasBoundedHeight
              ? constraints.maxHeight
              : double.infinity;
          final plainText = plainForDry;

          var effectiveStyle = typo.style;
          final autoSize = typo.autoSize;
          if (autoSize != null &&
              autoSize.hasAny &&
              maxWidth.isFinite &&
              maxWidth > 0 &&
              plainText.isNotEmpty) {
            final chosenFs = autoSize.selectFontSize(
              baseFontSize: typo.style.fontSize ?? 14.0,
              fits: (candFs) {
                final tp = TextPainter(
                  text: TextSpan(
                    text: plainText,
                    style: typo.style.copyWith(fontSize: candFs),
                  ),
                  textAlign: typo.textAlign,
                  textDirection: dir,
                  maxLines: typo.maxLines,
                  locale: typo.style.locale,
                )..layout(maxWidth: maxWidth);
                final ok =
                    !tp.didExceedMaxLines &&
                    (typo.softWrap || tp.width <= maxWidth + 0.5) &&
                    (!maxHeight.isFinite || tp.height <= maxHeight + 0.5);
                tp.dispose();
                return ok;
              },
            );
            effectiveStyle = typo.style.copyWith(fontSize: chosenFs);
          }

          final hasIndicator = typo.hasTruncationIndicator(tree, node);
          final needsCustomTrunc =
              hasIndicator ||
              typo.truncation == TextTruncation.start ||
              typo.truncation == TextTruncation.middle ||
              typo.truncation == TextTruncation.endAtWord;

          var renderedSpan = typo.buildTextSpan(
            tree: tree,
            node: node,
            ownedRecognizers: _recognizers,
            onRunTap: widget.onRunTap,
            baseStyleOverride: effectiveStyle,
          );
          var effectiveOverflow = typo.overflow;
          var didOverflow = false;

          if (maxWidth.isFinite && maxWidth > 0 && plainText.isNotEmpty) {
            final checkMaxLines = typo.maxLines ?? (typo.softWrap ? null : 1);
            didOverflow = !_measuresWithinBounds(
              renderedSpan,
              maxWidth,
              checkMaxLines,
            );

            if (didOverflow && needsCustomTrunc) {
              _disposeRecognizers();
              final indicatorSpan = hasIndicator
                  ? typo.buildIndicatorSpan(
                      tree: tree,
                      node: node,
                      ownedRecognizers: _recognizers,
                      onRunTap: widget.onRunTap,
                      baseStyleOverride: effectiveStyle,
                    )
                  : null;
              final markerSpan = indicatorSpan ?? const TextSpan(text: '…');

              if (typo.truncation == TextTruncation.start) {
                var lo = 0;
                var hi = plainText.length;
                var best = 0;
                while (lo <= hi) {
                  final mid = (lo + hi) >> 1;
                  final startIdx = _clampUtf16Boundary(
                    plainText,
                    plainText.length - mid,
                    end: false,
                  );
                  final cand = TextSpan(
                    style: effectiveStyle,
                    children: <InlineSpan>[
                      markerSpan,
                      TextSpan(text: plainText.substring(startIdx)),
                    ],
                  );
                  if (_measuresWithinBounds(cand, maxWidth, checkMaxLines)) {
                    best = mid;
                    lo = mid + 1;
                  } else {
                    hi = mid - 1;
                  }
                }
                final startIdx = _clampUtf16Boundary(
                  plainText,
                  plainText.length - best,
                  end: false,
                );
                renderedSpan = TextSpan(
                  style: effectiveStyle,
                  children: <InlineSpan>[
                    markerSpan,
                    TextSpan(text: plainText.substring(startIdx).trimLeft()),
                  ],
                );
                effectiveOverflow = TextOverflow.clip;
              } else if (typo.truncation == TextTruncation.middle) {
                var lo = 0;
                var hi = plainText.length;
                var best = 0;
                while (lo <= hi) {
                  final mid = (lo + hi) >> 1;
                  final headLen = _clampUtf16Boundary(
                    plainText,
                    (mid + 1) >> 1,
                    end: true,
                  );
                  final tailLen = mid - headLen;
                  final tailStart = _clampUtf16Boundary(
                    plainText,
                    plainText.length - tailLen,
                    end: false,
                  );
                  final cand = TextSpan(
                    style: effectiveStyle,
                    children: <InlineSpan>[
                      TextSpan(text: plainText.substring(0, headLen)),
                      markerSpan,
                      TextSpan(text: plainText.substring(tailStart)),
                    ],
                  );
                  if (_measuresWithinBounds(cand, maxWidth, checkMaxLines)) {
                    best = mid;
                    lo = mid + 1;
                  } else {
                    hi = mid - 1;
                  }
                }
                final headLen = _clampUtf16Boundary(
                  plainText,
                  (best + 1) >> 1,
                  end: true,
                );
                final tailLen = best - headLen;
                final tailStart = _clampUtf16Boundary(
                  plainText,
                  plainText.length - tailLen,
                  end: false,
                );
                renderedSpan = TextSpan(
                  style: effectiveStyle,
                  children: <InlineSpan>[
                    TextSpan(text: plainText.substring(0, headLen).trimRight()),
                    markerSpan,
                    TextSpan(text: plainText.substring(tailStart).trimLeft()),
                  ],
                );
                effectiveOverflow = TextOverflow.clip;
              } else {
                // `endAtWord` or trailing `truncation_indicator` (`end`/`unspecified`).
                var lo = 0;
                var hi = plainText.length;
                var best = 0;
                while (lo <= hi) {
                  final mid = _clampUtf16Boundary(
                    plainText,
                    (lo + hi) >> 1,
                    end: true,
                  );
                  final cand = TextSpan(
                    style: effectiveStyle,
                    children: <InlineSpan>[
                      TextSpan(text: plainText.substring(0, mid)),
                      markerSpan,
                    ],
                  );
                  if (_measuresWithinBounds(cand, maxWidth, checkMaxLines)) {
                    best = mid;
                    lo = ((lo + hi) >> 1) + 1;
                  } else {
                    hi = ((lo + hi) >> 1) - 1;
                  }
                }
                if (typo.truncation == TextTruncation.endAtWord &&
                    best > 0 &&
                    best < plainText.length) {
                  var wordCut = best;
                  while (wordCut > 0 &&
                      !RegExp(r'\s').hasMatch(plainText[wordCut])) {
                    wordCut--;
                  }
                  while (wordCut > 0 &&
                      RegExp(r'\s').hasMatch(plainText[wordCut - 1])) {
                    wordCut--;
                  }
                  if (wordCut > 0) {
                    best = _clampUtf16Boundary(plainText, wordCut, end: true);
                  }
                }
                final prefixSpan = typo.buildTextSpan(
                  tree: tree,
                  node: node,
                  ownedRecognizers: _recognizers,
                  onRunTap: widget.onRunTap,
                  baseStyleOverride: effectiveStyle,
                  maxCodeUnits: best,
                );
                renderedSpan = TextSpan(
                  style: effectiveStyle,
                  children: <InlineSpan>[prefixSpan, markerSpan],
                );
                effectiveOverflow = TextOverflow.clip;
              }
            }
          }

          Widget rich = RichText(
            text: renderedSpan,
            textAlign: typo.textAlign,
            textDirection: dir,
            maxLines: typo.maxLines,
            overflow: effectiveOverflow,
            softWrap: typo.softWrap,
            locale: effectiveStyle.locale,
          );

          if (typo.isFadeTruncation && didOverflow && maxWidth.isFinite) {
            final fadeW = math.max(1.0, typo.fadeWidthDp ?? 24.0);
            final fadeOff = math.max(0.0, typo.fadeOffsetDp ?? 0.0);
            final isRtl = dir == TextDirection.rtl;
            rich = ShaderMask(
              blendMode: BlendMode.dstIn,
              shaderCallback: (rect) {
                final w = rect.width > 1.0 ? rect.width : maxWidth;
                final endFrac = ((w - fadeOff) / w).clamp(0.0, 1.0);
                final startFrac = ((w - fadeOff - fadeW) / w).clamp(
                  0.0,
                  endFrac,
                );
                return LinearGradient(
                  begin: isRtl ? Alignment.centerRight : Alignment.centerLeft,
                  end: isRtl ? Alignment.centerLeft : Alignment.centerRight,
                  colors: const <Color>[
                    Color(0xFFFFFFFF),
                    Color(0xFFFFFFFF),
                    Color(0x00FFFFFF),
                    Color(0x00FFFFFF),
                  ],
                  stops: <double>[0.0, startFrac, endFrac, 1.0],
                ).createShader(rect);
              },
              child: rich,
            );
          }

          return rich;
        },
      ),
    );
  }
}

final class _DryTextHost extends SingleChildRenderObjectWidget {
  const _DryTextHost({
    required this.typo,
    required this.plainText,
    required this.dir,
    this.padding,
    required super.child,
  });

  final ResolvedTypography typo;
  final String plainText;
  final TextDirection dir;
  final EdgeInsets? padding;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderDryTextHost(typo, plainText, dir, padding);

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderDryTextHost renderObject,
  ) {
    renderObject
      ..typo = typo
      ..plainText = plainText
      ..dir = dir
      ..padding = padding;
  }
}

final class _RenderDryTextHost extends RenderProxyBox with DryMeasurableBox {
  _RenderDryTextHost(this._typo, this._plainText, this._dir, this._padding);

  ResolvedTypography _typo;
  String _plainText;
  TextDirection _dir;
  EdgeInsets? _padding;

  set typo(ResolvedTypography value) {
    if (identical(_typo, value)) {
      return;
    }
    _typo = value;
    markNeedsLayout();
  }

  set plainText(String value) {
    if (_plainText == value) {
      return;
    }
    _plainText = value;
    markNeedsLayout();
  }

  set dir(TextDirection value) {
    if (_dir == value) {
      return;
    }
    _dir = value;
    markNeedsLayout();
  }

  set padding(EdgeInsets? value) {
    if (_padding == value) {
      return;
    }
    _padding = value;
    markNeedsLayout();
  }

  TextPainter _layoutProbePainter({
    required double maxWidth,
    double maxHeight = double.infinity,
  }) {
    var effectiveStyle = _typo.style;
    final autoSize = _typo.autoSize;
    if (autoSize != null &&
        autoSize.hasAny &&
        maxWidth.isFinite &&
        maxWidth > 0 &&
        _plainText.isNotEmpty) {
      final chosenFs = autoSize.selectFontSize(
        baseFontSize: _typo.style.fontSize ?? 14.0,
        fits: (candFs) {
          final tp = TextPainter(
            text: TextSpan(
              text: _plainText,
              style: _typo.style.copyWith(fontSize: candFs),
            ),
            textAlign: _typo.textAlign,
            textDirection: _dir,
            maxLines: _typo.maxLines,
            locale: _typo.style.locale,
          )..layout(maxWidth: maxWidth);
          final ok =
              !tp.didExceedMaxLines &&
              (_typo.softWrap || tp.width <= maxWidth + 0.5) &&
              (!maxHeight.isFinite || tp.height <= maxHeight + 0.5);
          tp.dispose();
          return ok;
        },
      );
      effectiveStyle = _typo.style.copyWith(fontSize: chosenFs);
    }
    return TextPainter(
      text: TextSpan(text: _plainText, style: effectiveStyle),
      textAlign: _typo.textAlign,
      textDirection: _dir,
      maxLines: _typo.maxLines ?? (_typo.softWrap ? null : 1),
      locale: effectiveStyle.locale,
    )..layout(maxWidth: maxWidth);
  }

  @override
  Size computeDryLayout(covariant BoxConstraints constraints) {
    final pad = _padding ?? EdgeInsets.zero;
    final deflated = constraints.deflate(pad);
    final maxW = deflated.hasBoundedWidth ? deflated.maxWidth : double.infinity;
    final maxH = deflated.hasBoundedHeight
        ? deflated.maxHeight
        : double.infinity;
    final tp = _layoutProbePainter(maxWidth: maxW, maxHeight: maxH);
    final raw = pad.inflateSize(tp.size);
    tp.dispose();
    return constraints.constrain(raw);
  }

  @override
  double? computeDryBaseline(
    covariant BoxConstraints constraints,
    TextBaseline baseline,
  ) {
    final pad = _padding ?? EdgeInsets.zero;
    final deflated = constraints.deflate(pad);
    final maxW = deflated.hasBoundedWidth ? deflated.maxWidth : double.infinity;
    final maxH = deflated.hasBoundedHeight
        ? deflated.maxHeight
        : double.infinity;
    final tp = _layoutProbePainter(maxWidth: maxW, maxHeight: maxH);
    final b = tp.computeDistanceToActualBaseline(baseline);
    tp.dispose();
    return b.isFinite ? b + pad.top : null;
  }

  @override
  double computeMinIntrinsicWidth(double height) {
    final pad = _padding ?? EdgeInsets.zero;
    final innerH = height.isFinite
        ? math.max(0.0, height - pad.vertical)
        : height;
    final tp = _layoutProbePainter(
      maxWidth: double.infinity,
      maxHeight: innerH,
    );
    final w = tp.minIntrinsicWidth + pad.horizontal;
    tp.dispose();
    return w;
  }

  @override
  double computeMaxIntrinsicWidth(double height) {
    final pad = _padding ?? EdgeInsets.zero;
    final innerH = height.isFinite
        ? math.max(0.0, height - pad.vertical)
        : height;
    final tp = _layoutProbePainter(
      maxWidth: double.infinity,
      maxHeight: innerH,
    );
    final w = tp.maxIntrinsicWidth + pad.horizontal;
    tp.dispose();
    return w;
  }

  @override
  double computeMinIntrinsicHeight(double width) {
    final pad = _padding ?? EdgeInsets.zero;
    final innerW = width.isFinite
        ? math.max(0.0, width - pad.horizontal)
        : width;
    final tp = _layoutProbePainter(maxWidth: innerW);
    final h = tp.height + pad.vertical;
    tp.dispose();
    return h;
  }

  @override
  double computeMaxIntrinsicHeight(double width) {
    final pad = _padding ?? EdgeInsets.zero;
    final innerW = width.isFinite
        ? math.max(0.0, width - pad.horizontal)
        : width;
    final tp = _layoutProbePainter(maxWidth: innerW);
    final h = tp.height + pad.vertical;
    tp.dispose();
    return h;
  }
}

final class _ListItemParentData extends ContainerBoxParentData<RenderBox> {}

final class _ListItemLayout extends MultiChildRenderObjectWidget {
  const _ListItemLayout({
    required this.hasMarker,
    required this.markerGap,
    required this.blockGap,
    required this.fillBodyWidth,
    required this.textDirection,
    required super.children,
  });

  final bool hasMarker;
  final double markerGap;
  final double blockGap;
  final bool fillBodyWidth;
  final TextDirection textDirection;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderListItemLayout(
        hasMarker: hasMarker,
        markerGap: markerGap,
        blockGap: blockGap,
        fillBodyWidth: fillBodyWidth,
        textDirection: textDirection,
      );

  @override
  void updateRenderObject(
    BuildContext context,
    covariant _RenderListItemLayout renderObject,
  ) {
    renderObject
      ..hasMarker = hasMarker
      ..markerGap = markerGap
      ..blockGap = blockGap
      ..fillBodyWidth = fillBodyWidth
      ..textDirection = textDirection;
  }
}

final class _RenderListItemLayout extends RenderBox
    with
        ContainerRenderObjectMixin<RenderBox, _ListItemParentData>,
        RenderBoxContainerDefaultsMixin<RenderBox, _ListItemParentData>,
        DryMeasurableBox {
  _RenderListItemLayout({
    required bool hasMarker,
    required double markerGap,
    required double blockGap,
    required bool fillBodyWidth,
    required TextDirection textDirection,
    // Named private initializing formals require Dart 3.12+, above ^3.8.0.
    // ignore: prefer_initializing_formals
  }) : _hasMarker = hasMarker,
       // ignore: prefer_initializing_formals
       _markerGap = markerGap,
       // ignore: prefer_initializing_formals
       _blockGap = blockGap,
       // ignore: prefer_initializing_formals
       _fillBodyWidth = fillBodyWidth,
       // ignore: prefer_initializing_formals
       _textDirection = textDirection;

  bool _hasMarker;
  bool get hasMarker => _hasMarker;
  set hasMarker(bool value) {
    if (_hasMarker != value) {
      _hasMarker = value;
      markNeedsLayout();
    }
  }

  double _markerGap;
  double get markerGap => _markerGap;
  set markerGap(double value) {
    if (_markerGap != value) {
      _markerGap = value;
      markNeedsLayout();
    }
  }

  double _blockGap;
  double get blockGap => _blockGap;
  set blockGap(double value) {
    if (_blockGap != value) {
      _blockGap = value;
      markNeedsLayout();
    }
  }

  bool _fillBodyWidth;
  bool get fillBodyWidth => _fillBodyWidth;
  set fillBodyWidth(bool value) {
    if (_fillBodyWidth != value) {
      _fillBodyWidth = value;
      markNeedsLayout();
    }
  }

  TextDirection _textDirection;
  TextDirection get textDirection => _textDirection;
  set textDirection(TextDirection value) {
    if (_textDirection != value) {
      _textDirection = value;
      markNeedsLayout();
    }
  }

  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _ListItemParentData) {
      child.parentData = _ListItemParentData();
    }
  }

  Size _solveLayout(BoxConstraints constraints, {required bool dry}) {
    var child = firstChild;
    RenderBox? markerBox;
    var markerSize = Size.zero;
    if (_hasMarker && child != null) {
      markerBox = child;
      final markerConstraints = BoxConstraints(maxWidth: constraints.maxWidth);
      markerSize = dry
          ? markerBox.getDryLayout(markerConstraints)
          : (markerBox..layout(markerConstraints, parentUsesSize: true)).size;
      child = childAfter(child);
    }

    final hasBody = child != null;
    final effMarkerGap = (markerBox != null && hasBody) ? _markerGap : 0.0;
    final BoxConstraints bodyConstraints;
    if (constraints.hasBoundedWidth) {
      final remW = math.max(
        0.0,
        constraints.maxWidth - markerSize.width - effMarkerGap,
      );
      final minW = (_fillBodyWidth || constraints.hasTightWidth) ? remW : 0.0;
      bodyConstraints = BoxConstraints(minWidth: minW, maxWidth: remW);
    } else {
      bodyConstraints = const BoxConstraints();
    }

    var bodyTotalH = 0.0;
    var maxBodyW = 0.0;
    var bodyIdx = 0;
    final bodyBoxes = <RenderBox>[];
    final bodySizes = <Size>[];
    while (child != null) {
      final bSize = dry
          ? child.getDryLayout(bodyConstraints)
          : (child..layout(bodyConstraints, parentUsesSize: true)).size;
      if (!dry) {
        bodyBoxes.add(child);
        bodySizes.add(bSize);
      }
      if (bodyIdx > 0) {
        bodyTotalH += _blockGap;
      }
      bodyTotalH += bSize.height;
      if (bSize.width > maxBodyW) {
        maxBodyW = bSize.width;
      }
      bodyIdx++;
      child = childAfter(child);
    }

    final rawW = markerSize.width + (hasBody ? effMarkerGap + maxBodyW : 0.0);
    final rawH = math.max(markerSize.height, bodyTotalH);
    final outSize = constraints.constrain(Size(rawW, rawH));

    if (!dry) {
      final isRtl = _textDirection == TextDirection.rtl;
      if (markerBox != null) {
        final mpd = markerBox.parentData! as _ListItemParentData;
        mpd.offset = Offset(isRtl ? outSize.width - markerSize.width : 0.0, 0);
      }
      final bodyAvailW = math.max(
        0.0,
        outSize.width - markerSize.width - effMarkerGap,
      );
      var y = 0.0;
      for (var i = 0; i < bodyBoxes.length; i++) {
        final box = bodyBoxes[i];
        final sz = bodySizes[i];
        final bpd = box.parentData! as _ListItemParentData;
        final x = isRtl
            ? math.max(0.0, bodyAvailW - sz.width)
            : (markerSize.width + effMarkerGap);
        bpd.offset = Offset(x, y);
        y += sz.height + _blockGap;
      }
    }
    return outSize;
  }

  @override
  void performLayout() {
    size = _solveLayout(constraints, dry: false);
  }

  @override
  Size computeDryLayout(covariant BoxConstraints constraints) =>
      _solveLayout(constraints, dry: true);

  @override
  double? computeDryBaseline(
    covariant BoxConstraints constraints,
    TextBaseline baseline,
  ) {
    final first = firstChild;
    if (first == null) {
      return null;
    }
    return first.getDryBaseline(
      BoxConstraints(maxWidth: constraints.maxWidth),
      baseline,
    );
  }

  @override
  double? computeDistanceToActualBaseline(TextBaseline baseline) =>
      defaultComputeDistanceToFirstActualBaseline(baseline);

  @override
  double computeMinIntrinsicWidth(double height) {
    var child = firstChild;
    var markerW = 0.0;
    if (_hasMarker && child != null) {
      markerW = child.getMinIntrinsicWidth(height);
      child = childAfter(child);
    }
    final hasBody = child != null;
    var maxBodyW = 0.0;
    while (child != null) {
      maxBodyW = math.max(maxBodyW, child.getMinIntrinsicWidth(height));
      child = childAfter(child);
    }
    return markerW + (hasBody && _hasMarker ? _markerGap : 0.0) + maxBodyW;
  }

  @override
  double computeMaxIntrinsicWidth(double height) {
    var child = firstChild;
    var markerW = 0.0;
    if (_hasMarker && child != null) {
      markerW = child.getMaxIntrinsicWidth(height);
      child = childAfter(child);
    }
    final hasBody = child != null;
    var maxBodyW = 0.0;
    while (child != null) {
      maxBodyW = math.max(maxBodyW, child.getMaxIntrinsicWidth(height));
      child = childAfter(child);
    }
    return markerW + (hasBody && _hasMarker ? _markerGap : 0.0) + maxBodyW;
  }

  @override
  double computeMinIntrinsicHeight(double width) =>
      computeMaxIntrinsicHeight(width);

  @override
  double computeMaxIntrinsicHeight(double width) {
    var child = firstChild;
    var markerW = 0.0;
    var markerH = 0.0;
    if (_hasMarker && child != null) {
      markerW = child.getMaxIntrinsicWidth(double.infinity);
      markerH = child.getMaxIntrinsicHeight(width);
      child = childAfter(child);
    }
    final hasBody = child != null;
    final effGap = (_hasMarker && hasBody) ? _markerGap : 0.0;
    final remW = width.isFinite
        ? math.max(0.0, width - markerW - effGap)
        : double.infinity;
    var bodyH = 0.0;
    var idx = 0;
    while (child != null) {
      if (idx > 0) {
        bodyH += _blockGap;
      }
      bodyH += child.getMaxIntrinsicHeight(remW);
      idx++;
      child = childAfter(child);
    }
    return math.max(markerH, bodyH);
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    defaultPaint(context, offset);
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      defaultHitTestChildren(result, position: position);
}

final class _DecodedIconPath {
  const _DecodedIconPath({
    required this.path,
    required this.argb,
    required this.opacity,
  });

  final Path path;
  final int argb;
  final double opacity;
}

final class _DecodedIconGlyph {
  const _DecodedIconGlyph({
    required this.viewBoxMinX,
    required this.viewBoxMinY,
    required this.viewBoxW,
    required this.viewBoxH,
    required this.mirrorRtl,
    required this.paths,
  });

  final double viewBoxMinX;
  final double viewBoxMinY;
  final double viewBoxW;
  final double viewBoxH;
  final bool mirrorRtl;
  final List<_DecodedIconPath> paths;

  static (int, int) _readVarint(Uint8List b, int start) {
    var result = 0;
    var shift = 0;
    var i = start;
    while (i < b.length) {
      final byte = b[i++];
      result |= (byte & 0x7F) << shift;
      if ((byte & 0x80) == 0) {
        return (result, i);
      }
      shift += 7;
    }
    return (result, i);
  }

  static _DecodedIconPath? _decodePath(Uint8List b) {
    var d = '';
    var evenOdd = false;
    var argb = 0;
    var opacity = 1.0;
    var i = 0;
    while (i < b.length) {
      final (tag, next) = _readVarint(b, i);
      i = next;
      final field = tag >>> 3;
      final wire = tag & 0x7;
      if (wire == 0) {
        final (v, after) = _readVarint(b, i);
        i = after;
        if (field == 2) {
          evenOdd = v != 0;
        } else if (field == 3) {
          argb = v & 0xFFFFFFFF;
        }
      } else if (wire == 2) {
        final (len, after) = _readVarint(b, i);
        i = after;
        final end = (i + len).clamp(i, b.length);
        if (field == 1) {
          d = utf8.decode(b.sublist(i, end), allowMalformed: true);
        }
        i = end;
      } else if (wire == 5) {
        if (i + 4 <= b.length && field == 4) {
          final bd = ByteData.sublistView(b, i, i + 4);
          final f = bd.getFloat32(0, Endian.little);
          if (f > 0) {
            opacity = f.clamp(0.0, 1.0);
          }
        }
        i += 4;
      } else if (wire == 1) {
        i += 8;
      } else {
        break;
      }
    }
    if (d.isEmpty) {
      return null;
    }
    final path = SvgPainter.parseSvgPath(d);
    if (evenOdd) {
      path.fillType = PathFillType.evenOdd;
    }
    return _DecodedIconPath(path: path, argb: argb, opacity: opacity);
  }

  static _DecodedIconGlyph? fromProtoBytes(Uint8List bytes) {
    if (bytes.isEmpty) {
      return null;
    }
    var viewBox = '';
    var mirrorRtl = false;
    final paths = <_DecodedIconPath>[];
    var i = 0;
    while (i < bytes.length) {
      final (tag, next) = _readVarint(bytes, i);
      i = next;
      final field = tag >>> 3;
      final wire = tag & 0x7;
      if (wire == 0) {
        final (v, after) = _readVarint(bytes, i);
        i = after;
        if (field == 6) {
          mirrorRtl = v != 0;
        }
      } else if (wire == 2) {
        final (len, after) = _readVarint(bytes, i);
        i = after;
        final end = (i + len).clamp(i, bytes.length);
        final sub = bytes.sublist(i, end);
        if (field == 4) {
          viewBox = utf8.decode(sub, allowMalformed: true);
        } else if (field == 5) {
          final dp = _decodePath(sub);
          if (dp != null) {
            paths.add(dp);
          }
        }
        i = end;
      } else if (wire == 5) {
        i += 4;
      } else if (wire == 1) {
        i += 8;
      } else {
        break;
      }
    }
    if (paths.isEmpty) {
      return null;
    }
    var vx = 0.0;
    var vy = 0.0;
    var vw = 24.0;
    var vh = 24.0;
    if (viewBox.trim().isNotEmpty) {
      final parts = viewBox.trim().split(RegExp(r'[\s,]+'));
      if (parts.length == 4) {
        vx = double.tryParse(parts[0]) ?? 0.0;
        vy = double.tryParse(parts[1]) ?? 0.0;
        final pw = double.tryParse(parts[2]) ?? 24.0;
        final ph = double.tryParse(parts[3]) ?? 24.0;
        if (pw > 0) vw = pw;
        if (ph > 0) vh = ph;
      }
    }
    return _DecodedIconGlyph(
      viewBoxMinX: vx,
      viewBoxMinY: vy,
      viewBoxW: vw,
      viewBoxH: vh,
      mirrorRtl: mirrorRtl,
      paths: paths,
    );
  }
}

final class _IconBundleCache {
  _IconBundleCache._();

  static const int _platformFlutter = 7;
  static const int _maxEntries = 512;
  static int _generationKey = -1;
  static final Map<String, _DecodedIconGlyph?> _entries =
      <String, _DecodedIconGlyph?>{};

  static _DecodedIconGlyph? resolve({
    required String name,
    required int fill,
    required int weight,
  }) {
    final trimmed = name.trim();
    if (trimmed.isEmpty || trimmed.startsWith('sf:')) {
      return null;
    }
    final gen =
        (core.c_aether_token_generation() * 31) ^
        core.c_aether_icon_bundle_generation();
    if (gen != _generationKey) {
      _entries.clear();
      _generationKey = gen;
    }
    final key = '$trimmed|$fill|$weight';
    if (_entries.containsKey(key)) {
      return _entries[key];
    }
    final rawBytes = withUtf8Bytes(
      trimmed,
      (ptr, len) => cBridgeReadBytes(
        (ob, bc) => core.c_aether_icon_glyph(
          ptr,
          len,
          fill,
          weight,
          _platformFlutter,
          ob,
          bc,
        ),
        core.c_aether_read_result_bytes,
      ),
    );
    final decoded = _DecodedIconGlyph.fromProtoBytes(rawBytes);
    if (_entries.length < _maxEntries) {
      _entries[key] = decoded;
    }
    return decoded;
  }
}

final class _IconGlyphPainter extends CustomPainter {
  const _IconGlyphPainter({required this.glyph, required this.tintColor});

  final _DecodedIconGlyph glyph;
  final Color tintColor;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) {
      return;
    }
    canvas.save();
    canvas.scale(size.width / glyph.viewBoxW, size.height / glyph.viewBoxH);
    if (glyph.viewBoxMinX != 0 || glyph.viewBoxMinY != 0) {
      canvas.translate(-glyph.viewBoxMinX, -glyph.viewBoxMinY);
    }
    final paint = Paint()..style = PaintingStyle.fill;
    for (final bp in glyph.paths) {
      final base = bp.argb != 0 ? Color(bp.argb) : tintColor;
      paint.color = bp.opacity < 1.0
          ? base.withValues(alpha: (base.a * bp.opacity).clamp(0.0, 1.0))
          : base;
      canvas.drawPath(bp.path, paint);
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _IconGlyphPainter oldDelegate) =>
      !identical(oldDelegate.glyph, glyph) ||
      oldDelegate.tintColor != tintColor;
}

final class _SvgViewBoxTransform {
  const _SvgViewBoxTransform({
    required this.scaleX,
    required this.scaleY,
    required this.translateX,
    required this.translateY,
  });

  factory _SvgViewBoxTransform.fromViewBox(
    String viewBox,
    String preserveAspectRatio,
    Size viewSize,
  ) {
    if (!viewSize.width.isFinite ||
        !viewSize.height.isFinite ||
        viewSize.width <= 0 ||
        viewSize.height <= 0) {
      return const _SvgViewBoxTransform(
        scaleX: 1.0,
        scaleY: 1.0,
        translateX: 0.0,
        translateY: 0.0,
      );
    }
    final raw = viewBox.trim();
    if (raw.isEmpty) {
      return const _SvgViewBoxTransform(
        scaleX: 1.0,
        scaleY: 1.0,
        translateX: 0.0,
        translateY: 0.0,
      );
    }
    final parts = raw.split(RegExp(r'[\s,]+'));
    if (parts.length < 4) {
      return const _SvgViewBoxTransform(
        scaleX: 1.0,
        scaleY: 1.0,
        translateX: 0.0,
        translateY: 0.0,
      );
    }
    final vbX = double.tryParse(parts[0]);
    final vbY = double.tryParse(parts[1]);
    final vbW = double.tryParse(parts[2]);
    final vbH = double.tryParse(parts[3]);
    if (vbX == null ||
        vbY == null ||
        vbW == null ||
        vbH == null ||
        !vbX.isFinite ||
        !vbY.isFinite ||
        !vbW.isFinite ||
        !vbH.isFinite ||
        vbW <= 0 ||
        vbH <= 0) {
      return const _SvgViewBoxTransform(
        scaleX: 1.0,
        scaleY: 1.0,
        translateX: 0.0,
        translateY: 0.0,
      );
    }
    final sx = viewSize.width / vbW;
    final sy = viewSize.height / vbH;
    final words = preserveAspectRatio
        .trim()
        .toLowerCase()
        .split(RegExp(r'\s+'))
        .where((w) => w.isNotEmpty && w != 'defer')
        .toList(growable: false);
    final align = words.isNotEmpty ? words.first : 'xmidymid';
    final isSlice = words.length > 1 && words[1] == 'slice';
    if (align == 'none') {
      return _SvgViewBoxTransform(
        scaleX: sx,
        scaleY: sy,
        translateX: -vbX * sx,
        translateY: -vbY * sy,
      );
    }
    final ax = align.contains('xmin')
        ? 0.0
        : (align.contains('xmax') ? 1.0 : 0.5);
    final ay = align.contains('ymin')
        ? 0.0
        : (align.contains('ymax') ? 1.0 : 0.5);
    final scale = isSlice ? math.max(sx, sy) : math.min(sx, sy);
    return _SvgViewBoxTransform(
      scaleX: scale,
      scaleY: scale,
      translateX: (viewSize.width - vbW * scale) * ax - vbX * scale,
      translateY: (viewSize.height - vbH * scale) * ay - vbY * scale,
    );
  }

  final double scaleX;
  final double scaleY;
  final double translateX;
  final double translateY;

  Offset? toSvgPoint(Offset pt) {
    if (scaleX <= 0 || scaleY <= 0) {
      return null;
    }
    return Offset((pt.dx - translateX) / scaleX, (pt.dy - translateY) / scaleY);
  }

  Rect toViewRect(double x, double y, double w, double h) {
    return Rect.fromLTWH(
      translateX + x * scaleX,
      translateY + y * scaleY,
      w * scaleX,
      h * scaleY,
    );
  }
}

/// The area of [region] when `(sx, sy)` hits it, or -1 (`STATE_SEMANTICS.md`
/// §16.1): inside the positive-area bounds, then inside the closed polygon
/// (even-odd) or within `strokeSlop` of the open polyline when it has an
/// outline. The area is the outline's, else `width * height`.
double svgHitRegionAreaAt(ClientSvgHitRegion region, double sx, double sy) {
  final rw = region.width;
  final rh = region.height;
  if (!(rw > 0 &&
      rh > 0 &&
      sx >= region.x &&
      sx <= region.x + rw &&
      sy >= region.y &&
      sy <= region.y + rh)) {
    return -1;
  }
  final v = region.polygon;
  final n = v.length;
  final slop = region.strokeSlop;
  var area = 0.0;
  if (slop > 0 && n >= 4 && n.isEven) {
    var near = false;
    for (var i = 0; i + 3 < n; i += 2) {
      final dx = v[i + 2] - v[i];
      final dy = v[i + 3] - v[i + 1];
      final len2 = dx * dx + dy * dy;
      area += math.sqrt(len2) * 2 * slop;
      final t = len2 > 0
          ? (((sx - v[i]) * dx + (sy - v[i + 1]) * dy) / len2)
                .clamp(0.0, 1.0)
                .toDouble()
          : 0.0;
      final qx = v[i] + t * dx - sx;
      final qy = v[i + 1] + t * dy - sy;
      if (qx * qx + qy * qy <= slop * slop) near = true;
    }
    if (!near) return -1;
  } else if (!(slop > 0) && n >= 6 && n.isEven) {
    var inside = false;
    var twice = 0.0;
    for (var i = 0, j = n - 2; i < n; j = i, i += 2) {
      final xi = v[i], yi = v[i + 1], xj = v[j], yj = v[j + 1];
      if ((yi > sy) != (yj > sy) &&
          sx < (xj - xi) * (sy - yi) / (yj - yi) + xi) {
        inside = !inside;
      }
      twice += xj * yi - xi * yj;
    }
    if (!inside) return -1;
    area = (twice / 2).abs();
  }
  return area > 0 ? area : rw * rh;
}

/// A hit region's tap rank (§16.1): nodes and the like 0, `edge` 1,
/// `subgraph` 2; lower wins.
int svgHitRegionRank(String kind) {
  switch (kind.trim().toLowerCase()) {
    case 'edge':
      return 1;
    case 'subgraph':
      return 2;
    default:
      return 0;
  }
}

ClientSvgHitRegion? _hitTestSvgRegions(
  List<ClientSvgHitRegion> regions,
  String viewBox,
  String preserveAspectRatio,
  Size viewSize,
  Offset localPt,
) {
  if (regions.isEmpty) {
    return null;
  }
  final xf = _SvgViewBoxTransform.fromViewBox(
    viewBox,
    preserveAspectRatio,
    viewSize,
  );
  final svgPt = xf.toSvgPoint(localPt);
  if (svgPt == null) {
    return null;
  }
  ClientSvgHitRegion? best;
  var bestRank = 3;
  var bestArea = double.infinity;
  for (final region in regions) {
    final area = svgHitRegionAreaAt(region, svgPt.dx, svgPt.dy);
    if (area < 0) {
      continue;
    }
    final rank = svgHitRegionRank(region.kind);
    if (best == null ||
        rank < bestRank ||
        (rank == bestRank && area <= bestArea)) {
      best = region;
      bestRank = rank;
      bestArea = area;
    }
  }
  return best;
}

final class _SvgHitRegionsOverlay extends StatelessWidget {
  const _SvgHitRegionsOverlay({
    required this.rootElement,
    required this.intrinsicSize,
    required this.onRegionActivated,
    required this.child,
  });

  final ClientSvgElement rootElement;
  final Size intrinsicSize;
  final void Function(ClientSvgHitRegion region, Offset tapOffset)
  onRegionActivated;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (_, constraints) {
        final viewW =
            constraints.hasBoundedWidth && constraints.maxWidth.isFinite
            ? constraints.maxWidth
            : intrinsicSize.width;
        final viewH =
            constraints.hasBoundedHeight && constraints.maxHeight.isFinite
            ? constraints.maxHeight
            : intrinsicSize.height;
        final viewSize = Size(viewW, viewH);
        final xf = _SvgViewBoxTransform.fromViewBox(
          rootElement.viewBox,
          rootElement.preserveAspectRatio,
          viewSize,
        );
        return GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapUp: (details) {
            final hit = _hitTestSvgRegions(
              rootElement.hitRegions,
              rootElement.viewBox,
              rootElement.preserveAspectRatio,
              viewSize,
              details.localPosition,
            );
            if (hit != null) {
              onRegionActivated(hit, details.localPosition);
            }
          },
          child: Stack(
            alignment: Alignment.topLeft,
            clipBehavior: Clip.none,
            children: <Widget>[
              child,
              for (final hit in rootElement.hitRegions)
                if (hit.width > 0 && hit.height > 0)
                  Builder(
                    builder: (_) {
                      final rect = xf.toViewRect(
                        hit.x,
                        hit.y,
                        hit.width,
                        hit.height,
                      );
                      final vw = math.max(1.0, rect.width);
                      final vh = math.max(1.0, rect.height);
                      final a11yName = hit.a11yName;
                      return Positioned(
                        left: rect.left,
                        top: rect.top,
                        width: vw,
                        height: vh,
                        child: Semantics(
                          container: true,
                          button: true,
                          label: a11yName,
                          tooltip: hit.tooltip.isNotEmpty ? hit.tooltip : null,
                          onTap: () => onRegionActivated(
                            hit,
                            Offset(rect.left + vw * 0.5, rect.top + vh * 0.5),
                          ),
                          child: const SizedBox.expand(),
                        ),
                      );
                    },
                  ),
            ],
          ),
        );
      },
    );
  }
}

/// The text color (CSS `color`) [node] sets, or `null` (§17.3).
Color? _restingTextColor(
  int vp,
  UpbNode node, {
  required bool dark,
  required bool highContrast,
}) {
  if (node.hasLayoutStyleTextStyleColorArgb(vp)) {
    return Color(node.layoutStyleTextStyleColorArgb(vp));
  }
  final token = node.layoutStyleTextStyleColorTokenKey(vp);
  return token.isEmpty
      ? null
      : resolveAetherTokenColor(token, dark: dark, highContrast: highContrast);
}
