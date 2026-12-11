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

import 'package:flutter/cupertino.dart';
import 'package:flutter/scheduler.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../protocol/client_protocol.dart';
import '../state/state_write_gate.dart';
import 'node_renderer.dart';
import 'node_style.dart';
import 'runtime_controller.dart';

/// The collapsing header's math (STATE_SEMANTICS.md §13), mirroring
/// `common/src/collapsing_header.rs` and pinned by
/// `conformance/testdata/collapsing_header_vectors.json`.
abstract final class CollapsingHeaderMath {
  static const int variantMedium = 2;
  static const int variantSmall = 3;
  static const int exitUntilCollapsed = 1;
  static const int enterAlways = 2;
  static const int pinned = 3;

  /// `(expanded, collapsed)` dp for [variant] in the Apple or Material family.
  static (double, double) metrics(int variant, {required bool apple}) {
    if (apple) {
      return variant == variantSmall ? (44.0, 44.0) : (96.0, 44.0);
    }
    return switch (variant) {
      variantMedium => (112.0, 64.0),
      variantSmall => (64.0, 64.0),
      _ => (152.0, 64.0),
    };
  }

  static double minHeight(int behavior, double expanded, double collapsed) {
    if (behavior == enterAlways) {
      return collapsed < expanded ? collapsed : 0.0;
    }
    if (behavior == pinned) {
      return expanded;
    }
    return collapsed < expanded ? collapsed : expanded;
  }

  static double _finite0(double v) => v.isFinite ? v : 0.0;

  static double height(
    int behavior,
    double expanded,
    double collapsed,
    double offset,
    double previous,
    double delta,
  ) {
    final off = _finite0(offset) < 0 ? 0.0 : _finite0(offset);
    final lo = minHeight(behavior, expanded, collapsed);
    if (behavior == pinned) {
      return expanded;
    }
    if (behavior == enterAlways) {
      final prev = previous.isFinite ? previous : expanded;
      final h = (prev - _finite0(delta)).clamp(lo, expanded).toDouble();
      final atLeast = expanded - off;
      return (h > atLeast ? h : atLeast).clamp(lo, expanded).toDouble();
    }
    return (expanded - off).clamp(lo, expanded).toDouble();
  }

  /// How far [height] has collapsed, in [0, 1] (4 decimals).
  static double fraction(
    int behavior,
    double expanded,
    double collapsed,
    double height,
  ) {
    final range = expanded - minHeight(behavior, expanded, collapsed);
    if (range <= 0 || !height.isFinite) {
      return 0.0;
    }
    final f = ((expanded - height) / range).clamp(0.0, 1.0);
    return (f * 10000).round() / 10000;
  }

  static double? snapHeight(
    int behavior,
    double expanded,
    double collapsed,
    double height,
  ) {
    final lo = minHeight(behavior, expanded, collapsed);
    if (expanded - lo <= 0 ||
        !height.isFinite ||
        height >= expanded ||
        height <= lo) {
      return null;
    }
    return fraction(behavior, expanded, collapsed, height) < 0.5
        ? expanded
        : lo;
  }

  static double? snapOffset(
    int behavior,
    double expanded,
    double collapsed,
    double offset,
  ) {
    if (behavior == enterAlways || behavior == pinned) {
      return null;
    }
    final h = height(behavior, expanded, collapsed, offset, expanded, 0);
    final target = snapHeight(behavior, expanded, collapsed, h);
    return target == null ? null : expanded - target;
  }

  static FractionRequest? fractionRequest(
    int behavior,
    double expanded,
    double collapsed,
    double offset,
    double extent,
    double height,
    double requested,
  ) {
    if (!(requested == 0 || requested == 1) || behavior == pinned) {
      return null;
    }
    final lo = minHeight(behavior, expanded, collapsed);
    if (expanded - lo <= 0 ||
        fraction(behavior, expanded, collapsed, height) == requested) {
      return null;
    }
    final off = _finite0(offset);
    final clampedOff = off > 0 ? off : 0.0;
    if (behavior == enterAlways) {
      final target = requested == 0
          ? expanded
          : (lo > expanded - clampedOff ? lo : expanded - clampedOff);
      return target != height ? FractionHeight(target) : null;
    }
    if (requested == 0) {
      return const FractionScrollTo(0);
    }
    final clampedExtent = _finite0(extent);
    final maxScroll = clampedExtent > 0 ? clampedExtent : 0.0;
    final delta = expanded - collapsed;
    final target = delta < maxScroll ? delta : maxScroll;
    return target > clampedOff ? FractionScrollTo(target) : null;
  }
}

sealed class FractionRequest {
  const FractionRequest();
}

final class FractionScrollTo extends FractionRequest {
  const FractionScrollTo(this.offset);
  final double offset;

  @override
  bool operator ==(Object other) =>
      other is FractionScrollTo && other.offset == offset;

  @override
  int get hashCode => Object.hash(FractionScrollTo, offset);
}

final class FractionHeight extends FractionRequest {
  const FractionHeight(this.height);
  final double height;

  @override
  bool operator ==(Object other) =>
      other is FractionHeight && other.height == height;

  @override
  int get hashCode => Object.hash(FractionHeight, height);
}

/// Whether [node] is a collapsing header's container: it has the config, and
/// its first child (the header) is followed by a vertical scroll view.
bool isCollapsingHeaderContainer(UpbTree tree, UpbNode node) {
  final vp = tree.viewportPtr;
  if (!node.hasCollapsingHeader(vp) || tree.childCount(node) < 2) {
    return false;
  }
  final scroll = tree.childAt(node, 1);
  return tree.isValid(scroll) &&
      NodeType.fromValue(scroll.type(vp)) == NodeType.scrollView &&
      StackDirection.fromValue(scroll.layoutStyleDirection(vp)) !=
          StackDirection.horizontal;
}

/// Hands a collapsing header's scroll view its top inset (the expanded
/// header, which the content starts below and scrolls under) and the model it
/// reports its scroll controller to. Only the scroll view whose handle matches
/// reads it, never a scroll view nested in its content.
final class CollapsingHeaderScope extends InheritedWidget {
  const CollapsingHeaderScope({
    required this.scrollHandle,
    required this.inset,
    required this.model,
    required super.child,
    super.key,
  });

  final int scrollHandle;
  final double inset;
  final CollapsingHeaderModel model;

  /// The scope that applies to the scroll view [handle], if any.
  static CollapsingHeaderScope? forScroll(BuildContext context, int handle) {
    final scope = context
        .dependOnInheritedWidgetOfExactType<CollapsingHeaderScope>();
    return scope?.scrollHandle == handle ? scope : null;
  }

  @override
  bool updateShouldNotify(CollapsingHeaderScope oldWidget) =>
      oldWidget.inset != inset ||
      oldWidget.model != model ||
      oldWidget.scrollHandle != scrollHandle;
}

/// The header's height, following its scroll view's controller (§13): the
/// height and collapsed fraction from [CollapsingHeaderMath], the fraction
/// written to its state key at most once per frame, and a snap to the nearer
/// end when the scroll goes idle.
final class CollapsingHeaderModel extends ChangeNotifier {
  CollapsingHeaderModel({
    required this.behavior,
    required this.expanded,
    required this.collapsed,
    required this.snaps,
    required this.onFraction,
  }) : height = expanded;

  int behavior;
  double expanded;
  double collapsed;
  bool snaps;
  bool reduceMotion = false;
  void Function(double fraction) onFraction;

  double height;
  double _offset = 0;
  double? _lastFraction;
  bool _framePending = false;
  ScrollController? _controller;
  ScrollPosition? _position;
  double _animFrom = 0;

  double get fraction =>
      CollapsingHeaderMath.fraction(behavior, expanded, collapsed, height);

  /// Follows [controller] (idempotent).
  void attach(ScrollController controller) {
    if (identical(_controller, controller)) {
      return;
    }
    _controller?.removeListener(_onScroll);
    _controller = controller;
    controller.addListener(_onScroll);
    _onScroll();
  }

  void _onScroll() {
    final c = _controller;
    if (c == null || !c.hasClients) {
      return;
    }
    final pos = c.position;
    if (!identical(pos, _position)) {
      _position?.isScrollingNotifier.removeListener(_onScrolling);
      _position = pos;
      pos.isScrollingNotifier.addListener(_onScrolling);
    }
    final next = pos.pixels - pos.minScrollExtent;
    update(next);
  }

  /// The content scrolled to [offset] (logical dp from the top).
  void update(double offset) {
    final h = CollapsingHeaderMath.height(
      behavior,
      expanded,
      collapsed,
      offset,
      height,
      offset - _offset,
    );
    _offset = offset.isFinite && offset > 0 ? offset : 0;
    if (h != height) {
      height = h;
      notifyListeners();
    }
    _scheduleFraction();
  }

  void _scheduleFraction() {
    if (_framePending) {
      return;
    }
    _framePending = true;
    SchedulerBinding.instance.scheduleFrameCallback((_) {
      _framePending = false;
      final f = fraction;
      if (f == _lastFraction) {
        return;
      }
      _lastFraction = f;
      onFraction(f);
    });
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  void _onScrolling() {
    final pos = _position;
    if (pos == null || pos.isScrollingNotifier.value || !snaps) {
      return;
    }
    if (behavior == CollapsingHeaderMath.enterAlways) {
      final target = CollapsingHeaderMath.snapHeight(
        behavior,
        expanded,
        collapsed,
        height,
      );
      if (target != null) {
        animateHeight(target);
      }
      return;
    }
    final target = CollapsingHeaderMath.snapOffset(
      behavior,
      expanded,
      collapsed,
      pos.pixels - pos.minScrollExtent,
    );
    if (target == null) {
      return;
    }
    final to = target + pos.minScrollExtent;
    if (reduceMotion) {
      pos.jumpTo(to);
    } else {
      pos.animateTo(
        to,
        duration: const Duration(milliseconds: 250),
        curve: Curves.easeOutCubic,
      );
    }
  }

  /// Settles an enter-always header to [target] without moving the content.
  void animateHeight(double target) {
    if (reduceMotion) {
      height = target;
      notifyListeners();
      _scheduleFraction();
      return;
    }
    _animFrom = height;
    final start = SchedulerBinding.instance.currentFrameTimeStamp;
    void tick(Duration now) {
      final t = ((now - start).inMicroseconds / 200000).clamp(0.0, 1.0);
      final eased = 1 - (1 - t) * (1 - t);
      height = _animFrom + (target - _animFrom) * eased;
      notifyListeners();
      _scheduleFraction();
      if (t < 1) {
        SchedulerBinding.instance.scheduleFrameCallback(tick);
      }
    }

    SchedulerBinding.instance.scheduleFrameCallback(tick);
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  /// Applies an app write to `collapsed_fraction_key` (two-way, §13).
  void applyExternalFraction(String? raw) {
    final requested = raw == null ? null : double.tryParse(raw);
    if (requested == null || !(requested == 0 || requested == 1)) {
      return;
    }
    if (requested == _lastFraction) {
      return;
    }
    final pos = _position;
    final extent = pos != null
        ? (pos.maxScrollExtent - pos.minScrollExtent)
        : (expanded - collapsed);
    final req = CollapsingHeaderMath.fractionRequest(
      behavior,
      expanded,
      collapsed,
      _offset,
      extent,
      height,
      requested,
    );
    switch (req) {
      case null:
        return;
      case FractionHeight(:final height):
        animateHeight(height);
      case FractionScrollTo(:final offset):
        if (pos == null) {
          return;
        }
        final to = offset + pos.minScrollExtent;
        if (reduceMotion) {
          pos.jumpTo(to);
        } else {
          pos.animateTo(
            to,
            duration: const Duration(milliseconds: 250),
            curve: Curves.easeOutCubic,
          );
        }
    }
  }

  @override
  void dispose() {
    _controller?.removeListener(_onScroll);
    _position?.isScrollingNotifier.removeListener(_onScrolling);
    super.dispose();
  }
}

/// A collapsing header's container (§13): the scroll view (child 1) fills the
/// container with its content inset by the expanded header, and the header
/// (child 0) is drawn over its top edge at the height its scroll gives it, in
/// the platform's app-bar metrics and typography (Material 3 on Android and
/// other non-Apple targets, iOS large titles on Apple targets). The title is
/// the header's first child (or the header itself when it is a TEXT); its other
/// children are the actions.
final class CollapsingHeaderContainer extends StatefulWidget {
  const CollapsingHeaderContainer({
    required this.controller,
    required this.handle,
    this.debugOnBuild,
    super.key,
  });

  final RuntimeController controller;
  final int handle;
  final void Function(int handle)? debugOnBuild;

  @override
  State<CollapsingHeaderContainer> createState() =>
      _CollapsingHeaderContainerState();
}

final class _CollapsingHeaderContainerState
    extends State<CollapsingHeaderContainer> {
  CollapsingHeaderModel? _model;
  String _watchedKey = '';
  void Function(String? value)? _keyListener;

  void _syncKeyListener(String key) {
    if (_watchedKey == key) {
      return;
    }
    if (_watchedKey.isNotEmpty && _keyListener != null) {
      widget.controller.stateStore
          .cellForKey(_watchedKey)
          .removeListener(_keyListener!);
    }
    _watchedKey = key;
    if (key.isEmpty) {
      _keyListener = null;
      return;
    }
    void onChange(String? value) {
      _model?.applyExternalFraction(value);
    }

    _keyListener = onChange;
    widget.controller.stateStore.cellForKey(key).addListener(onChange);
  }

  void _writeFraction(String key, double f) {
    if (key.isEmpty || widget.controller.isDisposed) {
      return;
    }
    final store = widget.controller.stateStore;
    store.writeGated(
      key: key,
      value: f == f.roundToDouble() ? '${f.toInt()}' : '$f',
      source: StateWriteSource.layoutCommand,
      isTrusted: store.isRouteTrusted,
    );
  }

  @override
  void dispose() {
    if (_watchedKey.isNotEmpty && _keyListener != null) {
      widget.controller.stateStore
          .cellForKey(_watchedKey)
          .removeListener(_keyListener!);
    }
    _model?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tree = widget.controller.tree;
    final vp = tree.viewportPtr;
    final node = UpbNode(widget.handle);
    if (!isCollapsingHeaderContainer(tree, node)) {
      return const SizedBox.shrink();
    }
    final apple = isAetherCupertinoPlatform(context);
    final variant = node.collapsingHeaderVariant(vp);
    final rawBehavior = node.collapsingHeaderBehavior(vp);
    final behavior = rawBehavior == 0
        ? CollapsingHeaderMath.exitUntilCollapsed
        : rawBehavior;
    final snaps =
        !node.hasCollapsingHeaderSnap(vp) || node.collapsingHeaderSnap(vp);
    final key = node.collapsingHeaderCollapsedFractionKey(vp);
    final (expanded, collapsed) = CollapsingHeaderMath.metrics(
      variant,
      apple: apple,
    );
    final model = _model ??= CollapsingHeaderModel(
      behavior: behavior,
      expanded: expanded,
      collapsed: collapsed,
      snaps: snaps,
      onFraction: (f) => _writeFraction(key, f),
    );
    model
      ..behavior = behavior
      ..expanded = expanded
      ..collapsed = collapsed
      ..snaps = snaps
      ..reduceMotion = MediaQuery.maybeOf(context)?.disableAnimations ?? false
      ..onFraction = (f) => _writeFraction(key, f);
    _syncKeyListener(key);

    final header = tree.childAt(node, 0);
    final scroll = tree.childAt(node, 1);
    final headerChildren = tree.childCount(header);
    final hasLeading = node.collapsingHeaderLeading(vp) && headerChildren >= 2;
    final leading = hasLeading
        ? NodeWidget(
            key: ValueKey<int>(tree.childAt(header, 0).handle),
            controller: widget.controller,
            handle: tree.childAt(header, 0).handle,
            debugOnBuild: widget.debugOnBuild,
          )
        : null;
    final title = headerChildren == 0
        ? header
        : tree.childAt(header, hasLeading ? 1 : 0);
    final actionsStart = hasLeading ? 2 : 1;
    final actions = <Widget>[
      for (var i = actionsStart; i < headerChildren; i++)
        NodeWidget(
          key: ValueKey<int>(tree.childAt(header, i).handle),
          controller: widget.controller,
          handle: tree.childAt(header, i).handle,
          debugOnBuild: widget.debugOnBuild,
        ),
    ];
    final stack = Stack(
      children: <Widget>[
        Positioned.fill(
          child: CollapsingHeaderScope(
            scrollHandle: scroll.handle,
            inset: expanded,
            model: model,
            child: NodeWidget(
              key: ValueKey<int>(scroll.handle),
              controller: widget.controller,
              handle: scroll.handle,
              debugOnBuild: widget.debugOnBuild,
            ),
          ),
        ),
        Positioned(
          top: 0,
          left: 0,
          right: 0,
          child: ListenableBuilder(
            listenable: model,
            builder: (context, _) => _HeaderBar(
              controller: widget.controller,
              leading: leading,
              title: title,
              actions: actions,
              small: variant == CollapsingHeaderMath.variantSmall,
              apple: apple,
              height: model.height,
              collapsed: collapsed,
              fraction: model.fraction,
            ),
          ),
        ),
      ],
    );
    // The container normally has a definite size (the layout solver's frame);
    // in an unbounded parent it takes the screen's height.
    return LayoutBuilder(
      builder: (context, constraints) => constraints.hasBoundedHeight
          ? stack
          : SizedBox(
              height: MediaQuery.maybeSizeOf(context)?.height ?? 600,
              child: stack,
            ),
    );
  }
}

/// The drawn bar: a toolbar row (the toolbar-size title, which fades in as the
/// header collapses, and the actions at the trailing end) over the large title.
final class _HeaderBar extends StatelessWidget {
  const _HeaderBar({
    required this.controller,
    required this.leading,
    required this.title,
    required this.actions,
    required this.small,
    required this.apple,
    required this.height,
    required this.collapsed,
    required this.fraction,
  });

  final RuntimeController controller;
  final Widget? leading;
  final UpbNode title;
  final List<Widget> actions;
  final bool small;
  final bool apple;
  final double height;
  final double collapsed;
  final double fraction;

  Widget _titleText(TextStyle style, {bool semantic = true}) {
    final tree = controller.tree;
    final vp = tree.viewportPtr;
    final isText = NodeType.fromValue(title.type(vp)) == NodeType.text;
    if (!isText) {
      return semantic
          ? Semantics(
              header: true,
              child: NodeWidget(controller: controller, handle: title.handle),
            )
          : const SizedBox.shrink();
    }
    final text = ListenableBuilder(
      listenable: controller.listenableForNode(title.handle),
      builder: (context, _) => Text(
        title.textValue(vp),
        style: style,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        textAlign: apple && !semantic ? TextAlign.center : TextAlign.start,
      ),
    );
    return semantic
        ? Semantics(header: true, child: text)
        : ExcludeSemantics(child: text);
  }

  @override
  Widget build(BuildContext context) {
    // The Aether theme's surface and text tokens (the host's dark / high
    // contrast state and any runtime theme variables); Material 3 tints the
    // bar toward the surface container as content scrolls under it.
    final dark =
        MediaQuery.maybeOf(context)?.platformBrightness == Brightness.dark;
    final highContrast = MediaQuery.maybeHighContrastOf(context) ?? false;
    final vp = controller.tree.viewportPtr;
    Color? token(String key) => resolveAetherTokenColor(
      key,
      dark: dark,
      highContrast: highContrast,
      viewportPtr: vp,
    );
    final surface =
        token('color-surface') ??
        (apple
            ? (dark ? const Color(0xFF1C1C1E) : const Color(0xFFF9F9F9))
            : (dark ? const Color(0xFF141218) : const Color(0xFFFEF7FF)));
    final background = apple
        ? surface
        : Color.lerp(
            surface,
            token('color-surface-container') ?? surface,
            fraction.clamp(0.0, 1.0),
          )!;
    final foreground =
        token('color-text') ??
        (dark ? const Color(0xFFE6E0E9) : const Color(0xFF1D1B20));
    final inline = apple
        ? TextStyle(
            fontSize: 17,
            fontWeight: FontWeight.w600,
            color: foreground,
          )
        : TextStyle(fontSize: 22, height: 28 / 22, color: foreground);
    final large = apple
        ? TextStyle(
            fontSize: 34,
            fontWeight: FontWeight.w700,
            color: foreground,
          )
        : TextStyle(fontSize: 28, height: 36 / 28, color: foreground);
    final row = SizedBox(
      height: collapsed,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16),
        child: Row(
          children: <Widget>[
            if (leading != null)
              Padding(
                padding: const EdgeInsetsDirectional.only(end: 8),
                child: leading!,
              ),
            Expanded(
              child: small
                  ? _titleText(inline)
                  : Opacity(
                      opacity: (fraction * 4 - 3).clamp(0.0, 1.0),
                      // The heading is the large title while it is shown.
                      child: _titleText(inline, semantic: height <= collapsed),
                    ),
            ),
            ...actions,
          ],
        ),
      ),
    );
    return ClipRect(
      child: SizedBox(
        height: height,
        child: ColoredBox(
          color: background,
          child: OverflowBox(
            alignment: Alignment.topCenter,
            minHeight: 0,
            maxHeight: double.infinity,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                row,
                if (!small && height > collapsed)
                  SizedBox(
                    height: height - collapsed,
                    child: Align(
                      alignment: AlignmentDirectional.bottomStart,
                      child: Padding(
                        padding: EdgeInsets.fromLTRB(16, 0, 16, apple ? 8 : 28),
                        child: Opacity(
                          opacity: (1 - fraction * 2).clamp(0.0, 1.0),
                          child: _titleText(large),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
