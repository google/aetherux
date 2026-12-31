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
import 'dart:ui' as ui;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../layout/flex_layout.dart';
import '../protocol/client_protocol.dart';
import '../protocol/locale_tags.dart';
import '../state/state_write_gate.dart';
import 'action_dispatcher.dart';
import 'fonts.dart';
import 'lazy_view_loading.dart';
import 'node_renderer.dart';
import 'node_style.dart';
import 'runtime_controller.dart';
import 'sheet_detents.dart';
import 'transitions.dart';

TextDirection _directionFromLocaleTag(String tag, TextDirection fallback) {
  if (tag.isEmpty) {
    return fallback;
  }
  return isRtlLanguageTag(tag) ? TextDirection.rtl : TextDirection.ltr;
}

/// Top-level Flutter widget mounting an Aether server-driven UI screen from an
/// [RuntimeController].
final class AetherHost extends StatefulWidget {
  /// Creates an Aether viewport bound to [controller].
  const AetherHost({
    required this.controller,
    this.platformOverride,
    this.debugOnNodeBuild,
    super.key,
  });

  /// Runtime controller owning the native UPB arena, Taffy cache, and state.
  final RuntimeController controller;

  /// Optional override for the target platform (defaults to
  /// [defaultTargetPlatform]), controlling whether Aether controls render with
  /// Material 3 (Android) or Cupertino (iOS/macOS) styling.
  final TargetPlatform? platformOverride;

  /// Optional test callback invoked whenever an `NodeWidget` for `handle`
  /// runs its `build` method.
  final void Function(int handle)? debugOnNodeBuild;

  @override
  State<AetherHost> createState() => _AetherHostState();
}

final class _AetherHostState extends State<AetherHost> {
  final GlobalKey _viewportBoundsRootKey = GlobalKey();
  int _treeGenerationEpoch = 0;
  int _lastTreeGeneration = -1;
  TextDirection? _lastAmbientDir;

  @override
  void initState() {
    super.initState();
    _lastTreeGeneration = widget.controller.viewportPtr != 0
        ? widget.controller.tree.generation
        : -1;
    widget.controller.addListener(_onControllerChanged);
  }

  @override
  void didUpdateWidget(covariant AetherHost oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      oldWidget.controller.removeListener(_onControllerChanged);
      _lastTreeGeneration = widget.controller.viewportPtr != 0
          ? widget.controller.tree.generation
          : -1;
      _lastAmbientDir = null;
      _treeGenerationEpoch++;
      widget.controller.addListener(_onControllerChanged);
    }
  }

  void _onControllerChanged() {
    if (!mounted) {
      return;
    }
    final nextGen = widget.controller.viewportPtr != 0
        ? widget.controller.tree.generation
        : -1;
    if (nextGen != _lastTreeGeneration) {
      _lastTreeGeneration = nextGen;
      _treeGenerationEpoch++;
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

  @override
  void dispose() {
    widget.controller.removeListener(_onControllerChanged);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ambientDir = Directionality.maybeOf(context) ?? TextDirection.ltr;
    final ambientChanged =
        _lastAmbientDir != null && _lastAmbientDir != ambientDir;
    _lastAmbientDir = ambientDir;
    final localeOverride = widget.controller.localeOverride;
    final storeDir =
        widget.controller.stateStore
            .getString('sys.dir')
            ?.trim()
            .toLowerCase() ??
        '';
    final storeLocale =
        widget.controller.stateStore.getString('sys.locale')?.trim() ?? '';
    final resolvedDir = (localeOverride != null && localeOverride.isNotEmpty)
        ? _directionFromLocaleTag(localeOverride, ambientDir)
        : ambientChanged
        ? ambientDir
        : switch (storeDir) {
            'rtl' => TextDirection.rtl,
            'ltr' => TextDirection.ltr,
            _ =>
              storeLocale.isNotEmpty
                  ? _directionFromLocaleTag(storeLocale, ambientDir)
                  : ambientDir,
          };

    final mqData = MediaQuery.maybeOf(context);
    final mqSize = mqData?.size ?? const Size(390, 844);
    final textScaler = mqData?.textScaler;
    final fontScale = textScaler != null ? textScaler.scale(14.0) / 14.0 : 1.0;
    final systemIsDark = mqData?.platformBrightness == Brightness.dark;
    final isDark = widget.controller.effectiveIsDark(systemIsDark);
    final isHighContrast = mqData?.highContrast ?? false;
    final reduceMotion = mqData?.disableAnimations ?? false;
    final rawViewPadding = mqData?.viewPadding ?? EdgeInsets.zero;
    final safeAreaInsets = rawViewPadding != EdgeInsets.zero
        ? rawViewPadding
        : (mqData?.padding ?? EdgeInsets.zero);
    final effectiveMqData = (mqData ?? const MediaQueryData()).copyWith(
      platformBrightness: isDark ? Brightness.dark : Brightness.light,
    );
    final defaultTextColor =
        resolveAetherTokenColor(
          'color-text',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFFF8FAFC) : const Color(0xFF0F172A));
    final primaryColor =
        resolveAetherTokenColor(
          'color-primary',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFF007AFF);
    final effectivePlatform =
        widget.platformOverride ?? PlatformScope.of(context);

    return ValueListenableBuilder<bool>(
      valueListenable: widget.controller.actionDispatcher.canPopLocation,
      builder: (context, canPopLocation, child) {
        return PopScope(
          canPop: !canPopLocation,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) {
              widget.controller.actionDispatcher.popLocation();
            }
          },
          child: child!,
        );
      },
      child: MediaQuery(
        data: effectiveMqData,
        child: PlatformScope(
          platform: effectivePlatform,
          child: CupertinoTheme(
            data: CupertinoThemeData(
              brightness: isDark ? Brightness.dark : Brightness.light,
              primaryColor: primaryColor,
            ),
            child: Directionality(
              textDirection: resolvedDir,
              child: DefaultTextStyle(
                style: TextStyle(
                  fontFamily:
                      AppFonts.instance.defaultFamilyFor(monospace: false) ??
                      'AetherRoboto',
                  fontFamilyFallback: aetherDefaultFontFallback,
                  fontSize: 14,
                  color: defaultTextColor,
                ),
                child: LayoutBuilder(
                  builder: (context, constraints) {
                    final vw =
                        constraints.hasBoundedWidth && constraints.maxWidth > 0
                        ? constraints.maxWidth
                        : mqSize.width;
                    final vh =
                        constraints.hasBoundedHeight &&
                            constraints.maxHeight > 0
                        ? constraints.maxHeight
                        : mqSize.height;

                    widget.controller.updateEnvironment(
                      viewportWidth: vw,
                      viewportHeight: vh,
                      fontScale: fontScale,
                      isDark: systemIsDark,
                      isHighContrast: isHighContrast,
                      reduceMotion: reduceMotion,
                      safeAreaInsets: safeAreaInsets,
                      textDirection: resolvedDir,
                      fromBuild: true,
                    );

                    final rootNode = widget.controller.viewportPtr != 0
                        ? widget.controller.tree.root
                        : UpbNode.none;

                    return LazyViewportScope(
                      rootKey: _viewportBoundsRootKey,
                      size: Size(vw, vh),
                      child: BoundsRootScope(
                        rootKey: _viewportBoundsRootKey,
                        child: Stack(
                          key: _viewportBoundsRootKey,
                          fit: StackFit.passthrough,
                          children: <Widget>[
                            if (rootNode.isValid)
                              KeyedSubtree(
                                key: ValueKey<int>(_treeGenerationEpoch),
                                child: buildAetherFlexContainer(
                                  controller: widget.controller,
                                  containerHandle: aetherScreenWrapperHandle,
                                  textDirection: resolvedDir,
                                  debugOnBuild: widget.debugOnNodeBuild,
                                ),
                              )
                            else
                              const SizedBox.shrink(),
                            _ModalOverlayLayer(
                              controller: widget.controller,
                              textDirection: resolvedDir,
                              debugOnNodeBuild: widget.debugOnNodeBuild,
                            ),
                          ],
                        ),
                      ),
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Independent overlay sibling rendering open declarative `DIALOG` / `DRAWER`
/// nodes and imperative `COMMAND_TYPE_DIALOG` requests without rebuilding the
/// underlying screen widget tree.
final class _ModalOverlayLayer extends StatefulWidget {
  const _ModalOverlayLayer({
    required this.controller,
    required this.textDirection,
    this.debugOnNodeBuild,
  });

  final RuntimeController controller;
  final TextDirection textDirection;
  final void Function(int handle)? debugOnNodeBuild;

  @override
  State<_ModalOverlayLayer> createState() => _ModalOverlayLayerState();
}

final class _ModalOverlayLayerState extends State<_ModalOverlayLayer> {
  final TextEditingController _promptController = TextEditingController();
  final FocusNode _promptFocusNode = FocusNode();
  final Map<int, Timer> _autoDismissTimers = <int, Timer>{};
  final Set<int> _autoDismissFired = <int>{};

  /// Dispatches a dialog or drawer's `onOpenChange` and `onClose` handlers with
  /// `$event = { value: false, open: false }`. Returns `true` when at least one
  /// dismiss handler is declared on [node].
  bool _hasOverlayDismissActions(UpbNode node, int vp) {
    final tree = widget.controller.tree;
    if (vp == 0 || !tree.isValid(node)) {
      return false;
    }
    final count = node.actionsCount(vp);
    for (var i = 0; i < count; i++) {
      final trig = node.actionsTrigger(vp, i);
      if (trig == 'onOpenChange' || trig == 'onClose') {
        return true;
      }
    }
    return false;
  }

  bool _isOpenValueOverlay(UpbNode node, NodeType type, int vp) {
    final rawKey = type == NodeType.dialog
        ? node.dialogVisibleKey(vp)
        : node.drawerVisibleKey(vp);
    return rawKey == 'true' || rawKey.isEmpty;
  }

  bool _fireOverlayDismissActions(
    UpbNode node,
    int vp,
    BuildContext? context, {
    bool userGesture = true,
  }) {
    final tree = widget.controller.tree;
    if (vp == 0 || !tree.isValid(node)) {
      return false;
    }
    final count = node.actionsCount(vp);
    if (count <= 0) {
      return false;
    }
    final id = node.id(vp);
    const event = <String, Object?>{'value': false, 'open': false};
    var fired = false;
    for (final wanted in const <String>['onOpenChange', 'onClose']) {
      for (var i = 0; i < count; i++) {
        if (node.actionsTrigger(vp, i) != wanted) {
          continue;
        }
        final bytes = tree.actionBytes(node, i);
        if (bytes == null || bytes.isEmpty) {
          continue;
        }
        final action = ClientAction.fromProtoBytes(bytes);
        if (action != null) {
          fired = true;
          unawaited(
            widget.controller.actionDispatcher.dispatchAction(
              action,
              nodeKey: id,
              context: context,
              event: event,
              userGesture: userGesture,
            ),
          );
        }
      }
    }
    return fired;
  }

  /// Marks an open value-driven overlay dismissed; returns false for a keyed
  /// or currently-false one (so a command-opened `open={false}` dialog is not
  /// latched closed for its next `false -> true` transition).
  bool _dismissValueOverlay(UpbNode node, NodeType type, int vp) {
    final rawKey = type == NodeType.dialog
        ? node.dialogVisibleKey(vp)
        : node.drawerVisibleKey(vp);
    if (rawKey != 'true' && rawKey.isNotEmpty) {
      return false;
    }
    widget.controller.dismissValueOverlay(
      RuntimeController.valueOverlayLatchKey(node, vp),
    );
    return true;
  }

  final Map<int, GlobalKey> _popoverSurfaceKeys = <int, GlobalKey>{};
  final Set<int> _expandedSheetHandles = <int>{};
  final Map<int, int> _sheetDetentIndices = <int, int>{};
  DialogRequest? _lastPromptRequest;
  double _sheetDragDy = 0.0;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_onChanged);
    widget.controller.stateStore.addKeyListener(_onStateKey);
  }

  @override
  void didUpdateWidget(covariant _ModalOverlayLayer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      oldWidget.controller.removeListener(_onChanged);
      oldWidget.controller.stateStore.removeKeyListener(_onStateKey);
      widget.controller.addListener(_onChanged);
      widget.controller.stateStore.addKeyListener(_onStateKey);
    }
  }

  void _onStateKey(String _, String? _) => _onChanged();

  void _onChanged() {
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

  @override
  void dispose() {
    for (final timer in _autoDismissTimers.values) {
      timer.cancel();
    }
    _autoDismissTimers.clear();
    _autoDismissFired.clear();
    widget.controller.removeListener(_onChanged);
    if (!widget.controller.stateStore.isDisposed) {
      widget.controller.stateStore.removeKeyListener(_onStateKey);
    }
    _promptFocusNode.dispose();
    _promptController.dispose();
    super.dispose();
  }

  void _collectOpenOverlayNodes(
    UpbTree tree,
    UpbNode node,
    List<
      ({UpbNode node, NodeType type, String visKey, PopoverMode? popoverMode})
    >
    out,
    Set<String> liveTrueLatches,
  ) {
    final vp = tree.viewportPtr;
    if (!tree.isValid(node)) {
      return;
    }
    // `hidden` or `display: none`: no overlay inside it opens.
    if (node.hidden(vp)) {
      return;
    }
    final popMode = aetherPopoverModeOf(node.popoverMode(vp));
    if (popMode != null) {
      final id = node.id(vp);
      final popKey = 'popover.$id.open';
      if (id.isNotEmpty &&
          widget.controller.stateStore.getString(popKey) == 'true') {
        final type = NodeType.fromValue(node.type(vp)) ?? NodeType.box;
        out.add((node: node, type: type, visKey: popKey, popoverMode: popMode));
      }
      return;
    }
    final type = NodeType.fromValue(node.type(vp)) ?? NodeType.box;
    if (type == NodeType.dialog || type == NodeType.drawer) {
      final rawKey = type == NodeType.dialog
          ? node.dialogVisibleKey(vp)
          : node.drawerVisibleKey(vp);
      var isOpen = false;
      // A literal `open`, or one the core evaluated from an expression
      // (`open={a && b}`), puts the value on the key instead of a state key's
      // name; such an overlay has no key to write on dismiss.
      final literal = rawKey == 'true' || rawKey == 'false';
      final visKey = literal ? '' : rawKey;
      if (rawKey.isEmpty) {
        final latch = RuntimeController.valueOverlayLatchKey(node, vp);
        liveTrueLatches.add(latch);
        isOpen = !widget.controller.isValueOverlayDismissed(latch);
      } else if (literal) {
        if (rawKey == 'true') {
          final latch = RuntimeController.valueOverlayLatchKey(node, vp);
          liveTrueLatches.add(latch);
          isOpen = !widget.controller.isValueOverlayDismissed(latch);
        }
      } else {
        final effKey = StateWriteGate.controlReadKey(
          key: rawKey,
          isTrusted: widget.controller.stateStore.isRouteTrusted,
        );
        final val = widget.controller.stateStore.getString(effKey);
        isOpen = val == 'true' || val == '1';
      }
      if (!isOpen) {
        final id = node.id(vp);
        if (id.isNotEmpty) {
          final cmdOpen = widget.controller.stateStore.getString(
            type == NodeType.dialog ? 'dialog.$id.open' : 'modal.$id.open',
          );
          if (cmdOpen == 'true' || cmdOpen == '1') {
            isOpen = true;
          }
        }
      }
      if (isOpen) {
        out.add((node: node, type: type, visKey: visKey, popoverMode: null));
      }
      return;
    }
    final childCount = tree.childCount(node);
    for (var i = 0; i < childCount; i++) {
      _collectOpenOverlayNodes(
        tree,
        tree.childAt(node, i),
        out,
        liveTrueLatches,
      );
    }
  }

  void _syncAutoDismissTimers(
    int vp,
    List<
      ({UpbNode node, NodeType type, String visKey, PopoverMode? popoverMode})
    >
    openDeclarative,
  ) {
    final openHandles = <int>{
      for (final entry in openDeclarative) entry.node.handle,
    };
    _expandedSheetHandles.removeWhere((h) => !openHandles.contains(h));
    _sheetDetentIndices.removeWhere((h, _) => !openHandles.contains(h));
    _popoverSurfaceKeys.removeWhere((h, _) => !openHandles.contains(h));
    _autoDismissFired.removeWhere((h) => !openHandles.contains(h));
    final activeHandles = <int>{};
    for (final entry in openDeclarative) {
      if (entry.popoverMode != null || entry.type != NodeType.dialog) {
        continue;
      }
      final autoMs = entry.node.dialogAutoDismissMs(vp);
      if (autoMs <= 0) {
        continue;
      }
      final h = entry.node.handle;
      activeHandles.add(h);
      if (!_autoDismissTimers.containsKey(h) &&
          !_autoDismissFired.contains(h)) {
        final id = entry.node.id(vp);
        final visKey = entry.visKey;
        _autoDismissTimers[h] = Timer(Duration(milliseconds: autoMs), () {
          _autoDismissTimers.remove(h);
          _autoDismissFired.add(h);
          if (!mounted || widget.controller.isDisposed) {
            return;
          }
          final liveTree = widget.controller.tree;
          final liveVp = liveTree.viewportPtr;
          final validNode = liveTree.isValid(entry.node);
          final hasHandlers =
              validNode && _hasOverlayDismissActions(entry.node, liveVp);
          final isControlledValue =
              hasHandlers &&
              visKey.isEmpty &&
              _isOpenValueOverlay(entry.node, entry.type, liveVp);
          if (!isControlledValue) {
            if (visKey.isNotEmpty) {
              widget.controller.stateStore.writeGated(
                key: visKey,
                value: 'false',
                source: StateWriteSource.layoutCommand,
                isTrusted: widget.controller.stateStore.isRouteTrusted,
              );
            } else if (validNode &&
                _dismissValueOverlay(entry.node, entry.type, liveVp)) {
              setState(() {});
            }
            if (id.isNotEmpty) {
              widget.controller.stateStore
                ..setString('dialog.$id.open', 'false')
                ..setString('modal.$id.open', 'false')
                ..writeGated(
                  key: '${id}_visible',
                  value: 'false',
                  source: StateWriteSource.layoutCommand,
                  isTrusted: widget.controller.stateStore.isRouteTrusted,
                );
            }
          }
          if (hasHandlers) {
            _fireOverlayDismissActions(
              entry.node,
              liveVp,
              mounted ? context : null,
              userGesture: false,
            );
          }
        });
      }
    }
    final stale = _autoDismissTimers.keys
        .where((h) => !activeHandles.contains(h))
        .toList();
    for (final h in stale) {
      _autoDismissTimers.remove(h)?.cancel();
    }
  }

  @override
  Widget build(BuildContext context) {
    final vp = widget.controller.viewportPtr;
    final openDeclarative =
        <
          ({
            UpbNode node,
            NodeType type,
            String visKey,
            PopoverMode? popoverMode,
          })
        >[];
    final liveTrueLatches = <String>{};
    if (vp != 0) {
      final tree = widget.controller.tree;
      final root = tree.root;
      if (root.isValid) {
        _collectOpenOverlayNodes(tree, root, openDeclarative, liveTrueLatches);
      }
      widget.controller.retainValueOverlayLatches(liveTrueLatches);
      _syncAutoDismissTimers(vp, openDeclarative);
    } else {
      widget.controller.retainValueOverlayLatches(liveTrueLatches);
      if (_autoDismissTimers.isNotEmpty) {
        for (final t in _autoDismissTimers.values) {
          t.cancel();
        }
        _autoDismissTimers.clear();
        _autoDismissFired.clear();
      }
    }

    final imperativeReq = widget.controller.activeDialogRequest;
    if (imperativeReq != null &&
        !identical(imperativeReq, _lastPromptRequest)) {
      _lastPromptRequest = imperativeReq;
      _promptController.text = '';
    }
    final customModal = widget.controller.customModalOverlay;

    if (openDeclarative.isEmpty &&
        imperativeReq == null &&
        customModal == null) {
      return const SizedBox.shrink();
    }

    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        for (final entry in openDeclarative)
          entry.popoverMode != null
              ? _buildPopoverOverlay(context, vp, entry)
              : _buildDeclarativeOverlay(context, vp, entry),
        if (imperativeReq != null)
          _buildImperativeDialog(context, imperativeReq),
        if (customModal != null) Builder(builder: customModal),
      ],
    );
  }

  Widget _buildPopoverOverlay(
    BuildContext context,
    int vp,
    ({UpbNode node, NodeType type, String visKey, PopoverMode? popoverMode})
    entry,
  ) {
    final node = entry.node;
    final mode = entry.popoverMode!;
    final id = node.id(vp);
    final tree = widget.controller.tree;
    final renderFlags = tree.renderFlags(node);
    final isDark = widget.controller.effectiveIsDark(
      MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark,
    );
    final isHighContrast = MediaQuery.maybeHighContrastOf(context) ?? false;
    final lightDismiss = mode != PopoverMode.manual;

    final boxStyle = ResolvedBoxStyle.resolve(
      viewportPtr: vp,
      node: node,
      renderFlags: renderFlags,
      textDirection: widget.textDirection,
      isDark: isDark,
      isHighContrast: isHighContrast,
      nodeType: entry.type,
    );
    final hasOwnBg =
        boxStyle.decoration?.color != null ||
        boxStyle.decoration?.gradient != null;
    final defaultSurfaceColor =
        resolveAetherTokenColor(
          'color-surface-elevated',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFF1E293B) : const Color(0xFFFFFFFF));
    final radius = boxStyle.borderRadius ?? BorderRadius.circular(8);
    final hasOwnPadding = (renderFlags & RenderFlags.styleMaskPadding) != 0;

    Widget surface = NodeWidget(
      controller: widget.controller,
      handle: node.handle,
      renderOverlayContent: true,
      debugOnBuild: widget.debugOnNodeBuild,
    );
    if (!hasOwnPadding) {
      surface = Padding(padding: const EdgeInsets.all(12), child: surface);
    }
    final surfaceKey = _popoverSurfaceKeys.putIfAbsent(
      node.handle,
      GlobalKey.new,
    );
    surface = DecoratedBox(
      key: surfaceKey,
      decoration: BoxDecoration(
        color: hasOwnBg ? null : defaultSurfaceColor,
        borderRadius: radius,
        boxShadow: const <BoxShadow>[
          BoxShadow(
            color: Color(0x2E000000),
            blurRadius: 12,
            offset: Offset(0, 4),
          ),
        ],
      ),
      child: ClipRRect(borderRadius: radius, child: surface),
    );

    final hasTopInset = node.hasLayoutStyleInsetTopDp(vp);
    final hasLeftInset = node.hasLayoutStyleInsetLeftDp(vp);
    final positionedSurface = (hasTopInset || hasLeftInset)
        ? Positioned(
            top: hasTopInset ? node.layoutStyleInsetTopDp(vp) : null,
            left: hasLeftInset ? node.layoutStyleInsetLeftDp(vp) : null,
            child: surface,
          )
        : Align(alignment: Alignment.center, child: surface);

    return Stack(
      key: ValueKey<String>('popover_${node.handle}'),
      fit: StackFit.expand,
      children: <Widget>[
        if (lightDismiss)
          Listener(
            key: ValueKey<String>('popover_backdrop_${node.handle}'),
            behavior: HitTestBehavior.translucent,
            onPointerDown: (event) {
              final surfaceRo = surfaceKey.currentContext?.findRenderObject();
              if (surfaceRo is RenderBox &&
                  surfaceRo.attached &&
                  surfaceRo.hasSize) {
                final local = surfaceRo.globalToLocal(event.position);
                if ((Offset.zero & surfaceRo.size).contains(local)) {
                  return;
                }
              }
              widget.controller.markPopoverLightDismissed(id);
              if (entry.visKey.isNotEmpty) {
                widget.controller.stateStore.writeGated(
                  key: entry.visKey,
                  value: 'false',
                  source: StateWriteSource.layoutCommand,
                  isTrusted: widget.controller.stateStore.isRouteTrusted,
                );
              }
            },
            child: const SizedBox.expand(),
          ),
        positionedSurface,
      ],
    );
  }

  Widget _buildDeclarativeOverlay(
    BuildContext context,
    int vp,
    ({UpbNode node, NodeType type, String visKey, PopoverMode? popoverMode})
    entry,
  ) {
    final node = entry.node;
    final id = node.id(vp);
    final tree = widget.controller.tree;
    final renderFlags = tree.renderFlags(node);
    final isDark = widget.controller.effectiveIsDark(
      MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark,
    );
    final isHighContrast = MediaQuery.maybeHighContrastOf(context) ?? false;
    final dismissible = entry.type == NodeType.dialog
        ? (!node.hasDialogDismissible(vp) || node.dialogDismissible(vp))
        : true;
    final isModal = entry.type == NodeType.dialog
        ? (node.hasDialogModal(vp)
              ? node.dialogModal(vp)
              : (id.isEmpty ||
                    widget.controller.stateStore.getString(
                          'dialog.$id.modal',
                        ) !=
                        'false'))
        : (!node.hasDrawerModal(vp) || node.drawerModal(vp));
    final isBottomSheet =
        entry.type == NodeType.dialog &&
        DialogPresentation.fromValue(node.dialogPresentation(vp)) ==
            DialogPresentation.bottomSheet;
    final rawPeekFraction =
        (isBottomSheet && node.hasDialogSheetPeekFraction(vp))
        ? node.dialogSheetPeekFraction(vp)
        : 0.0;
    final sheetDetents = isBottomSheet
        ? SheetDetentMath.readDetents(node, vp)
        : const <SheetDetentSpec>[];
    final sheetDetentKey = isBottomSheet ? node.dialogSheetDetentKey(vp) : '';
    final sheetDragIndicator =
        (isBottomSheet && node.hasDialogSheetDragIndicator(vp))
        ? node.dialogSheetDragIndicator(vp)
        : null;
    final sheetBgUpTo =
        (isBottomSheet && node.hasDialogSheetBackgroundInteractionUpTo(vp))
        ? node.dialogSheetBackgroundInteractionUpTo(vp)
        : null;
    final effectiveDetentCount = sheetDetents.isNotEmpty
        ? sheetDetents.length
        : (rawPeekFraction > 0.0 && rawPeekFraction < 1.0 ? 2 : 1);
    final detentKeyRaw = sheetDetentKey.isNotEmpty
        ? widget.controller.stateStore.getString(sheetDetentKey)
        : null;
    final activeDetentIndex = SheetDetentMath.clampDetentIndex(
      int.tryParse(detentKeyRaw ?? '') ??
          (_sheetDetentIndices[node.handle] ?? 0),
      effectiveDetentCount,
    );
    final showDragIndicator = SheetDetentMath.showDragIndicator(
      explicit: sheetDragIndicator,
      detentCount: effectiveDetentCount,
      apple: isAetherCupertinoPlatform(context),
    );
    final allowBgInteraction = SheetDetentMath.allowsBackgroundInteraction(
      modal: isModal,
      activeIndex: activeDetentIndex,
      upTo: sheetBgUpTo,
    );
    void selectDetent(int idx) {
      final clamped = SheetDetentMath.clampDetentIndex(
        idx,
        effectiveDetentCount,
      );
      setState(() {
        _sheetDetentIndices[node.handle] = clamped;
      });
      if (sheetDetentKey.isNotEmpty) {
        widget.controller.stateStore.writeGated(
          key: sheetDetentKey,
          value: '$clamped',
          source: StateWriteSource.layoutCommand,
          isTrusted: widget.controller.stateStore.isRouteTrusted,
        );
      }
    }

    final isSheetExpanded = _expandedSheetHandles.contains(node.handle);
    final peekFraction = isSheetExpanded ? 1.0 : rawPeekFraction;
    final canExpandSheet =
        isBottomSheet &&
        sheetDetents.isEmpty &&
        !isSheetExpanded &&
        rawPeekFraction > 0.0 &&
        rawPeekFraction < 1.0;
    final scrimOpacity = node.hasDialogScrimOpacity(vp)
        ? node.dialogScrimOpacity(vp).clamp(0.0, 1.0)
        : 0.54;
    final scrimBlur = node.dialogBackdropBlur(vp).clamp(0.0, 64.0).toDouble();

    void dismissOverlay() {
      if (!dismissible) {
        return;
      }
      final hasHandlers = _hasOverlayDismissActions(node, vp);
      final isControlledValue =
          hasHandlers &&
          entry.visKey.isEmpty &&
          _isOpenValueOverlay(node, entry.type, vp);
      if (!isControlledValue) {
        if (entry.visKey.isNotEmpty) {
          widget.controller.stateStore.writeGated(
            key: entry.visKey,
            value: 'false',
            source: StateWriteSource.layoutCommand,
            isTrusted: widget.controller.stateStore.isRouteTrusted,
          );
        } else if (_dismissValueOverlay(node, entry.type, vp)) {
          setState(() {});
        }
        if (id.isNotEmpty) {
          widget.controller.stateStore
            ..setString('dialog.$id.open', 'false')
            ..setString('modal.$id.open', 'false')
            ..writeGated(
              key: '${id}_visible',
              value: 'false',
              source: StateWriteSource.layoutCommand,
              isTrusted: widget.controller.stateStore.isRouteTrusted,
            );
        }
      }
      if (hasHandlers) {
        _fireOverlayDismissActions(node, vp, context);
      }
    }

    final isDocSearchModal =
        entry.type == NodeType.dialog &&
        !isBottomSheet &&
        isAetherTopAlignedDialog(tree, vp, node);
    final rawDrawerDir = entry.type == NodeType.drawer
        ? node.drawerDirection(vp).toLowerCase()
        : '';
    final isHorizontalDrawer =
        entry.type == NodeType.drawer &&
        rawDrawerDir != 'top' &&
        rawDrawerDir != 'bottom';
    final alignment = entry.type == NodeType.drawer
        ? switch (rawDrawerDir) {
            'right' || 'end' => AlignmentDirectional.centerEnd,
            'top' => Alignment.topCenter,
            'bottom' => Alignment.bottomCenter,
            _ => AlignmentDirectional.centerStart,
          }
        : (isBottomSheet
              ? Alignment.bottomCenter
              : (isDocSearchModal ? Alignment.topCenter : Alignment.center));

    final boxStyle = ResolvedBoxStyle.resolve(
      viewportPtr: vp,
      node: node,
      renderFlags: renderFlags,
      textDirection: widget.textDirection,
      isDark: isDark,
      isHighContrast: isHighContrast,
      nodeType: entry.type,
    );
    final hasOverlayScrimBg =
        isModal && isAetherOverlayBackdropScrimColor(vp, node);
    final effectiveScrimBlur = scrimBlur > 0
        ? scrimBlur
        : (hasOverlayScrimBg ? boxStyle.backdropBlurDp : 0.0);
    final ownBgColor =
        (!hasOverlayScrimBg &&
            boxStyle.decoration?.color != null &&
            ((boxStyle.decoration!.color!.toARGB32() >>> 24) & 0xFF) > 0)
        ? boxStyle.decoration!.color
        : null;
    final hasOwnNonScrimBg =
        ownBgColor != null ||
        (!hasOverlayScrimBg && boxStyle.decoration?.gradient != null);
    final defaultSurfaceColor =
        resolveAetherTokenColor(
          'color-surface-elevated',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFF1E293B) : const Color(0xFFFFFFFF));
    final drawerFallbackColor =
        resolveAetherTokenColor(
          'color-surface',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        defaultSurfaceColor;
    final radius =
        boxStyle.borderRadius ??
        (isBottomSheet
            ? const BorderRadius.vertical(top: Radius.circular(16))
            : (entry.type == NodeType.dialog
                  ? BorderRadius.circular(12)
                  : BorderRadius.zero));
    final hasOwnPadding =
        !hasOverlayScrimBg && (renderFlags & RenderFlags.styleMaskPadding) != 0;
    final childProvidesOwnSurface =
        !isBottomSheet &&
        aetherOverlayChildProvidesOwnSurface(tree, vp, node, entry.type);

    Widget scrim = ColoredBox(color: Color.fromRGBO(0, 0, 0, scrimOpacity));
    if (effectiveScrimBlur > 0) {
      scrim = ClipRect(
        child: BackdropFilter(
          filter: ui.ImageFilter.blur(
            sigmaX: effectiveScrimBlur,
            sigmaY: effectiveScrimBlur,
          ),
          child: scrim,
        ),
      );
    }

    Widget surface = NodeWidget(
      controller: widget.controller,
      handle: node.handle,
      renderOverlayContent: true,
      debugOnBuild: widget.debugOnNodeBuild,
    );

    Widget decorated;
    if (childProvidesOwnSurface && entry.type == NodeType.dialog) {
      decorated = Padding(
        padding: isDocSearchModal
            ? const EdgeInsets.fromLTRB(16, 48, 16, 24)
            : const EdgeInsets.all(16),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () {},
          child: surface,
        ),
      );
    } else if (childProvidesOwnSurface && entry.type == NodeType.drawer) {
      final singleChild = tree.childAt(node, 0);
      if (!aetherNodeHasOpaqueOrTokenSurface(tree, vp, singleChild)) {
        surface = ColoredBox(color: drawerFallbackColor, child: surface);
      }
      if (isHorizontalDrawer) {
        surface = SizedBox(height: double.infinity, child: surface);
      } else {
        surface = SizedBox(width: double.infinity, child: surface);
      }
      decorated = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () {},
        child: surface,
      );
    } else {
      if (!hasOwnPadding) {
        surface = Padding(padding: const EdgeInsets.all(16), child: surface);
      }
      if (isBottomSheet) {
        final handleColor = isDark
            ? const Color(0x66FFFFFF)
            : const Color(0x4D000000);
        final hasFixedHeight =
            (sheetDetents.isNotEmpty &&
                sheetDetents[activeDetentIndex] is! SheetDetentFitContent) ||
            (sheetDetents.isEmpty && peekFraction > 0.0);
        surface = Column(
          mainAxisSize: hasFixedHeight ? MainAxisSize.max : MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            if (showDragIndicator)
              Center(
                child: Padding(
                  padding: const EdgeInsets.only(top: 10, bottom: 4),
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: handleColor,
                      borderRadius: const BorderRadius.all(Radius.circular(2)),
                    ),
                    child: const SizedBox(width: 36, height: 4),
                  ),
                ),
              ),
            if (hasFixedHeight) Expanded(child: surface) else surface,
          ],
        );
        if (dismissible || canExpandSheet || sheetDetents.length > 1) {
          surface = GestureDetector(
            behavior: HitTestBehavior.opaque,
            onVerticalDragStart: (_) {
              _sheetDragDy = 0.0;
            },
            onVerticalDragUpdate: (d) {
              _sheetDragDy += d.delta.dy;
            },
            onVerticalDragEnd: (d) {
              final vel = d.primaryVelocity ?? 0.0;
              if (sheetDetents.isNotEmpty) {
                final vpH = MediaQuery.maybeSizeOf(context)?.height ?? 800.0;
                final heights = SheetDetentMath.resolveDetents(
                  sheetDetents,
                  peekFraction: rawPeekFraction > 0 ? rawPeekFraction : null,
                  viewportHeight: vpH,
                  contentHeight: vpH * 0.5,
                );
                final curH =
                    (heights[SheetDetentMath.clampDetentIndex(
                              activeDetentIndex,
                              heights.length,
                            )] -
                            _sheetDragDy)
                        .clamp(0.0, vpH);
                final settled = SheetDetentMath.nearestDetent(
                  heights: heights,
                  currentHeight: curH,
                  velocityY: vel,
                  apple: isAetherCupertinoPlatform(context),
                  dismissible: dismissible,
                );
                if (settled == null) {
                  if (dismissible) dismissOverlay();
                } else {
                  selectDetent(settled);
                }
              } else if (canExpandSheet &&
                  (vel < -200.0 || _sheetDragDy < -48.0)) {
                setState(() {
                  _expandedSheetHandles.add(node.handle);
                });
              } else if (dismissible && (vel > 200.0 || _sheetDragDy > 48.0)) {
                dismissOverlay();
              }
              _sheetDragDy = 0.0;
            },
            child: surface,
          );
        }
      }
      final ownWidthDp =
          (node.hasLayoutStyleWidthDp(vp) && node.layoutStyleWidthDp(vp) > 0)
          ? node.layoutStyleWidthDp(vp)
          : null;
      final ownWidthPct =
          (node.hasLayoutStyleWidthPercentage(vp) &&
              node.layoutStyleWidthPercentage(vp) > 0 &&
              !(hasOverlayScrimBg &&
                  node.layoutStyleWidthPercentage(vp) == 1.0))
          ? node.layoutStyleWidthPercentage(vp).clamp(0.0, 1.0)
          : null;
      final ownMaxWidthDp =
          (!hasOverlayScrimBg &&
              node.hasLayoutStyleMaxWidthDp(vp) &&
              node.layoutStyleMaxWidthDp(vp) > 0)
          ? node.layoutStyleMaxWidthDp(vp)
          : null;

      if (entry.type == NodeType.drawer) {
        if (isHorizontalDrawer) {
          if (ownWidthDp != null) {
            surface = SizedBox(
              width: ownWidthDp,
              height: double.infinity,
              child: surface,
            );
          } else if (ownWidthPct != null) {
            surface = FractionallySizedBox(
              widthFactor: ownWidthPct,
              heightFactor: 1.0,
              child: surface,
            );
          } else {
            final innerDrawer = surface;
            surface = LayoutBuilder(
              builder: (_, c) => SizedBox(
                width: c.hasBoundedWidth
                    ? math.min(c.maxWidth * 0.85, 360.0)
                    : 300.0,
                height: double.infinity,
                child: innerDrawer,
              ),
            );
          }
        } else {
          surface = SizedBox(width: double.infinity, child: surface);
        }
      } else if (ownWidthDp != null) {
        surface = SizedBox(width: ownWidthDp, child: surface);
      } else if (ownMaxWidthDp != null) {
        surface = ConstrainedBox(
          constraints: BoxConstraints(maxWidth: ownMaxWidthDp),
          child: surface,
        );
      } else if (isBottomSheet) {
        surface = SizedBox(width: double.infinity, child: surface);
      }

      final fallbackBg = entry.type == NodeType.drawer
          ? drawerFallbackColor
          : defaultSurfaceColor;
      decorated = DecoratedBox(
        decoration: BoxDecoration(
          color: hasOwnNonScrimBg ? null : fallbackBg,
          borderRadius: radius,
          boxShadow: const <BoxShadow>[
            BoxShadow(
              color: Color(0x3D000000),
              blurRadius: 16,
              offset: Offset(0, 6),
            ),
          ],
        ),
        child: ClipRRect(borderRadius: radius, child: surface),
      );
      if (!isBottomSheet) {
        decorated = GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () {},
          child: decorated,
        );
      }
      if (isBottomSheet && sheetDetents.isNotEmpty) {
        final spec = sheetDetents[activeDetentIndex];
        switch (spec) {
          case SheetDetentFraction(:final value):
            decorated = FractionallySizedBox(
              heightFactor: value.clamp(0.1, 1.0),
              alignment: Alignment.bottomCenter,
              child: decorated,
            );
          case SheetDetentHeightDp(:final dp):
            decorated = SizedBox(height: dp, child: decorated);
          case SheetDetentFitContent():
            break;
        }
      } else if (isBottomSheet && peekFraction > 0.0 && peekFraction <= 1.0) {
        decorated = FractionallySizedBox(
          heightFactor: peekFraction.clamp(0.1, 1.0),
          alignment: Alignment.bottomCenter,
          child: decorated,
        );
      }
    }

    return Stack(
      key: ValueKey<String>('overlay_${node.handle}'),
      fit: StackFit.expand,
      children: <Widget>[
        if (isModal && !allowBgInteraction)
          GestureDetector(
            key: ValueKey<String>('overlay_scrim_${node.handle}'),
            behavior: HitTestBehavior.opaque,
            onTap: dismissible ? dismissOverlay : null,
            child: scrim,
          ),
        Align(alignment: alignment, child: decorated),
      ],
    );
  }

  Widget _buildImperativeDialog(BuildContext context, DialogRequest req) {
    final isDark =
        MediaQuery.maybePlatformBrightnessOf(context) == Brightness.dark;
    final isHighContrast = MediaQuery.maybeHighContrastOf(context) ?? false;
    final surfaceColor =
        resolveAetherTokenColor(
          'color-surface-elevated',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFF1E293B) : const Color(0xFFFFFFFF));
    final titleColor =
        resolveAetherTokenColor(
          'color-text',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFFF8FAFC) : const Color(0xFF1F1F1F));
    final bodyColor =
        resolveAetherTokenColor(
          'color-text-muted',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        (isDark ? const Color(0xFFCBD5E1) : const Color(0xFF444746));
    final primaryColor =
        resolveAetherTokenColor(
          'color-primary',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFF0B57D0);
    final onPrimaryColor =
        resolveAetherTokenColor(
          'color-on-primary',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFFFFFFFF);
    final borderColor =
        resolveAetherTokenColor(
          'color-border',
          dark: isDark,
          highContrast: isHighContrast,
        ) ??
        const Color(0xFFC4C7C5);

    final isConfirmOrPrompt =
        (req.dialogType ?? 0) >= 1 ||
        req.cancelLabel.isNotEmpty ||
        req.onCancel.isNotEmpty;
    final isPrompt = req.dialogType == 2;

    void finish({required bool confirmed}) {
      widget.controller.clearDialogRequest();
      final store = widget.controller.stateStore;
      if (req.targetStateKey.isNotEmpty) {
        final writtenValue = isPrompt
            ? (confirmed ? _promptController.text : '')
            : (confirmed ? 'true' : 'false');
        store.writeGated(
          key: req.targetStateKey,
          value: writtenValue,
          source: StateWriteSource.layoutCommand,
          isTrusted: store.isRouteTrusted,
        );
      }
      final branch = confirmed ? req.onConfirm : req.onCancel;
      if (branch.isNotEmpty) {
        unawaited(
          widget.controller.actionDispatcher.dispatchCommands(
            branch,
            rowScope: req.rowScope,
            context: context,
          ),
        );
      }
    }

    return Stack(
      fit: StackFit.expand,
      children: <Widget>[
        GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: req.modal ? null : () => finish(confirmed: false),
          child: const ColoredBox(color: Color(0x8A000000)),
        ),
        Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 360),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: surfaceColor,
                borderRadius: const BorderRadius.all(Radius.circular(14)),
                boxShadow: const <BoxShadow>[
                  BoxShadow(
                    color: Color(0x3D000000),
                    blurRadius: 18,
                    offset: Offset(0, 6),
                  ),
                ],
              ),
              child: Padding(
                padding: const EdgeInsets.all(20),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    if (req.title.isNotEmpty)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 10),
                        child: Text(
                          req.title,
                          style: TextStyle(
                            fontSize: 18,
                            fontWeight: FontWeight.w600,
                            color: titleColor,
                          ),
                        ),
                      ),
                    if (req.message.isNotEmpty)
                      Text(
                        req.message,
                        style: TextStyle(fontSize: 14, color: bodyColor),
                      ),
                    if (isPrompt)
                      Padding(
                        padding: const EdgeInsets.only(top: 12),
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            border: Border.all(color: borderColor),
                            borderRadius: const BorderRadius.all(
                              Radius.circular(8),
                            ),
                          ),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 10,
                              vertical: 8,
                            ),
                            child: EditableText(
                              controller: _promptController,
                              focusNode: _promptFocusNode,
                              style: TextStyle(fontSize: 14, color: titleColor),
                              cursorColor: primaryColor,
                              backgroundCursorColor: const Color(0xFF9E9E9E),
                            ),
                          ),
                        ),
                      ),
                    const SizedBox(height: 18),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.end,
                      children: <Widget>[
                        if (isConfirmOrPrompt)
                          Padding(
                            padding: const EdgeInsets.only(right: 8),
                            child: GestureDetector(
                              behavior: HitTestBehavior.opaque,
                              onTap: () => finish(confirmed: false),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 14,
                                  vertical: 8,
                                ),
                                child: Text(
                                  req.cancelLabel.isNotEmpty
                                      ? req.cancelLabel
                                      : 'Cancel',
                                  style: TextStyle(
                                    fontSize: 14,
                                    fontWeight: FontWeight.w500,
                                    color: primaryColor,
                                  ),
                                ),
                              ),
                            ),
                          ),
                        GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: () => finish(confirmed: true),
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: primaryColor,
                              borderRadius: const BorderRadius.all(
                                Radius.circular(20),
                              ),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 16,
                                vertical: 8,
                              ),
                              child: Text(
                                req.confirmLabel.isNotEmpty
                                    ? req.confirmLabel
                                    : 'OK',
                                style: TextStyle(
                                  fontSize: 14,
                                  fontWeight: FontWeight.w500,
                                  color: onPrimaryColor,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
