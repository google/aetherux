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

/// When a `LAZY_VIEW` starts its first load (`conformance/STATE_SEMANTICS.md`
/// "Lazy view loading"): at mount for `loading="eager"`, otherwise once its box
/// comes within one viewport of the visible viewport. Under a pending
/// `SUSPENSE` the content has no box of its own, so the `FALLBACK` on screen in
/// its place decides. Android's `LazyViewLoading.kt`, iOS's
/// `LazyViewLoading.swift`.
library;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import 'ui_viewport_canvas.dart';

/// `LoadingStrategy.LOADING_STRATEGY_EAGER` (layout.proto).
const int aetherLoadingStrategyEager = 1;

/// Whether a lazy view with this `loading_strategy` waits to come near the
/// viewport: everything but `eager`.
bool aetherLazyViewWaitsForViewport(int loadingStrategy) =>
    loadingStrategy != aetherLoadingStrategyEager;

/// Whether [box] intersects the viewport of [viewport] size at the origin,
/// grown by one viewport on every side. Edges touching count, as an
/// IntersectionObserver's `isIntersecting` does, so a zero-size box on the
/// margin is near.
bool isAetherNearViewport(Rect box, Size viewport) =>
    box.right >= -viewport.width &&
    box.left <= 2 * viewport.width &&
    box.bottom >= -viewport.height &&
    box.top <= 2 * viewport.height;

/// The ids of the `SUSPENSE`s whose content holds [node], nearest first: each
/// `SUSPENSE` ancestor with a `FALLBACK` and an id, reached through its content
/// (a `FALLBACK`'s subtree shows while its suspense is pending, so it is not
/// hidden by it). A pending one hides [node].
List<String> aetherHidingSuspenseCandidates(UpbTree tree, UpbNode node) {
  final vp = tree.viewportPtr;
  final out = <String>[];
  if (vp == 0) {
    return out;
  }
  var prev = node;
  var parent = tree.parentOf(node);
  var depth = 0;
  while (parent.isValid && depth++ < 256) {
    if (NodeType.fromValue(parent.type(vp)) == NodeType.suspense &&
        NodeType.fromValue(prev.type(vp)) != NodeType.fallback) {
      var hasFallback = false;
      final count = tree.childCount(parent);
      for (var i = 0; i < count; i++) {
        if (NodeType.fromValue(tree.childAt(parent, i).type(vp)) ==
            NodeType.fallback) {
          hasFallback = true;
          break;
        }
      }
      final id = parent.id(vp);
      if (hasFallback && id.isNotEmpty) {
        out.add(id);
      }
    }
    prev = parent;
    parent = tree.parentOf(parent);
  }
  return out;
}

/// The `SUSPENSE` whose `FALLBACK` stands in for a node with these
/// [candidates] (nearest first) while [isPending] holds for them: the
/// outermost pending one, as everything inside its content is hidden. `null`
/// when none is pending.
String? aetherHidingSuspenseId(
  List<String> candidates,
  bool Function(String id) isPending,
) {
  for (var i = candidates.length - 1; i >= 0; i--) {
    if (isPending(candidates[i])) {
      return candidates[i];
    }
  }
  return null;
}

/// Whether each pending `SUSPENSE`'s shown `FALLBACK` is within a viewport of
/// the screen, by suspense id, per [RuntimeController]. A lazy view its
/// content hides waits on this instead of its own box.
final class SuspenseFallbackNear extends ChangeNotifier {
  SuspenseFallbackNear._();

  static final Expando<SuspenseFallbackNear> _byController =
      Expando<SuspenseFallbackNear>('SuspenseFallbackNear');

  /// The registry of [controller]'s viewport.
  static SuspenseFallbackNear of(RuntimeController controller) =>
      _byController[controller] ??= SuspenseFallbackNear._();

  final Map<String, bool> _near = <String, bool>{};

  /// Whether the `FALLBACK` of `SUSPENSE` [suspenseId] is near.
  bool isNear(String suspenseId) => _near[suspenseId] ?? false;

  /// Records whether the `FALLBACK` of `SUSPENSE` [suspenseId] is near.
  void set(String suspenseId, {required bool near}) {
    if (_near[suspenseId] == near) {
      return;
    }
    _near[suspenseId] = near;
    notifyListeners();
  }

  /// Forgets `SUSPENSE` [suspenseId] (its `FALLBACK` left the tree).
  void remove(String suspenseId) {
    if (_near.remove(suspenseId) != null) {
      notifyListeners();
    }
  }
}

/// The viewport lazy views measure against: the root box of an
/// `UiViewportCanvas` and its size. Rebuilt with a new [size] when the viewport
/// resizes, which re-checks every waiting lazy view.
final class LazyViewportScope extends InheritedWidget {
  /// Creates the scope for the viewport whose root box carries [rootKey].
  const LazyViewportScope({
    required this.rootKey,
    required this.size,
    required super.child,
    super.key,
  });

  /// Key of the viewport's root `RenderBox`.
  final GlobalKey rootKey;

  /// The viewport's size.
  final Size size;

  /// The nearest scope, registering a dependency on it.
  static LazyViewportScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<LazyViewportScope>();

  @override
  bool updateShouldNotify(covariant LazyViewportScope oldWidget) =>
      oldWidget.size != size || oldWidget.rootKey != rootKey;
}

/// Reports whether [child]'s box is near the viewport ([isAetherNearViewport])
/// while [enabled]: after each build, on every scroll of any scroll view it
/// sits in, and when the viewport resizes. Adds no render object of its own.
final class NearViewportProbe extends StatefulWidget {
  /// Creates a probe around [child].
  const NearViewportProbe({
    required this.enabled,
    required this.onNear,
    required this.child,
    super.key,
  });

  /// Whether to measure at all.
  final bool enabled;

  /// Called with each measurement.
  final ValueChanged<bool> onNear;

  /// The measured widget.
  final Widget child;

  @override
  State<NearViewportProbe> createState() => _NearViewportProbeState();
}

final class _NearViewportProbeState extends State<NearViewportProbe> {
  final List<ScrollPosition> _positions = <ScrollPosition>[];
  bool _scheduled = false;

  @override
  void initState() {
    super.initState();
    _schedule();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Dependencies: the viewport's size (a resize re-checks) and every scroll
    // view this sits in.
    LazyViewportScope.maybeOf(context);
    MediaQuery.maybeSizeOf(context);
    _resubscribe();
    _schedule();
  }

  @override
  void didUpdateWidget(covariant NearViewportProbe oldWidget) {
    super.didUpdateWidget(oldWidget);
    _schedule();
  }

  @override
  void dispose() {
    _unsubscribe();
    super.dispose();
  }

  void _resubscribe() {
    _unsubscribe();
    var ctx = context;
    for (var i = 0; i < 32; i++) {
      final scrollable = Scrollable.maybeOf(ctx);
      if (scrollable == null) {
        break;
      }
      final position = scrollable.position;
      position.addListener(_measure);
      _positions.add(position);
      ctx = scrollable.context;
    }
  }

  void _unsubscribe() {
    for (final p in _positions) {
      p.removeListener(_measure);
    }
    _positions.clear();
  }

  void _schedule() {
    if (_scheduled || !widget.enabled) {
      return;
    }
    _scheduled = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      _measure();
    });
  }

  void _measure() {
    if (!mounted || !widget.enabled) {
      return;
    }
    final ro = context.findRenderObject();
    if (ro is! RenderBox || !ro.attached || !ro.hasSize) {
      return;
    }
    final scope = LazyViewportScope.maybeOf(context);
    final root = scope?.rootKey.currentContext?.findRenderObject();
    Offset topLeft;
    Size viewport;
    if (root is RenderBox && root.attached && root.hasSize) {
      topLeft = ro.localToGlobal(Offset.zero, ancestor: root);
      viewport = root.size;
    } else {
      topLeft = ro.localToGlobal(Offset.zero);
      viewport = MediaQuery.maybeSizeOf(context) ?? const Size(390, 844);
    }
    widget.onNear(isAetherNearViewport(topLeft & ro.size, viewport));
  }

  @override
  Widget build(BuildContext context) {
    _schedule();
    return widget.child;
  }
}

/// A `SUSPENSE`'s `FALLBACK`: reports whether it is near the viewport into
/// [SuspenseFallbackNear], for the lazy views its suspense's content
/// hides.
final class SuspenseFallbackProbe extends StatefulWidget {
  /// Creates the probe for the `FALLBACK` of `SUSPENSE` [suspenseId].
  const SuspenseFallbackProbe({
    required this.controller,
    required this.suspenseId,
    required this.child,
    super.key,
  });

  /// The viewport's controller.
  final RuntimeController controller;

  /// The `SUSPENSE` whose `FALLBACK` [child] is.
  final String suspenseId;

  /// The `FALLBACK`.
  final Widget child;

  @override
  State<SuspenseFallbackProbe> createState() => _SuspenseFallbackProbeState();
}

final class _SuspenseFallbackProbeState extends State<SuspenseFallbackProbe> {
  @override
  void didUpdateWidget(covariant SuspenseFallbackProbe oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.suspenseId != widget.suspenseId ||
        !identical(oldWidget.controller, widget.controller)) {
      SuspenseFallbackNear.of(oldWidget.controller)
          .remove(oldWidget.suspenseId);
    }
  }

  @override
  void dispose() {
    SuspenseFallbackNear.of(widget.controller).remove(widget.suspenseId);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => NearViewportProbe(
    enabled: true,
    onNear: (near) =>
        SuspenseFallbackNear.of(widget.controller)
            .set(widget.suspenseId, near: near),
    child: widget.child,
  );
}
