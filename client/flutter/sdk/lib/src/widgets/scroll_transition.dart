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

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import 'scroll_primitives.dart';

/// One edge of a scroll transition (STATE_SEMANTICS.md §13): each property's
/// value at |phase| 1, null where it keeps the identity.
final class ScrollTransitionEdge {
  const ScrollTransitionEdge({
    this.opacity,
    this.scale,
    this.offsetX,
    this.offsetY,
    this.rotation,
  });

  final double? opacity;
  final double? scale;
  final double? offsetX;
  final double? offsetY;
  final double? rotation;

  @override
  bool operator ==(Object other) =>
      other is ScrollTransitionEdge &&
      other.opacity == opacity &&
      other.scale == scale &&
      other.offsetX == offsetX &&
      other.offsetY == offsetY &&
      other.rotation == rotation;

  @override
  int get hashCode => Object.hash(opacity, scale, offsetX, offsetY, rotation);
}

/// A node's scroll transition: each property's value at a phase
/// (`ScrollPrimitives.scrollTransitionValue`).
final class ScrollTransitionSpec {
  const ScrollTransitionSpec(this.leading, this.trailing);

  final ScrollTransitionEdge leading;
  final ScrollTransitionEdge trailing;

  double _v(double phase, double identity, double? l, double? t) =>
      ScrollPrimitives.scrollTransitionValue(phase, identity, l, t);

  double opacity(double phase) =>
      _v(phase, 1, leading.opacity, trailing.opacity).clamp(0.0, 1.0);
  double scale(double phase) => _v(phase, 1, leading.scale, trailing.scale);
  double offsetX(double phase) =>
      _v(phase, 0, leading.offsetX, trailing.offsetX);
  double offsetY(double phase) =>
      _v(phase, 0, leading.offsetY, trailing.offsetY);
  double rotation(double phase) =>
      _v(phase, 0, leading.rotation, trailing.rotation);

  /// [node]'s scroll transition, or null.
  static ScrollTransitionSpec? of(UpbNode node, int vp) {
    if (!node.hasScrollTransition(vp)) return null;
    double? opt(bool has, double v) => has && v.isFinite ? v : null;
    return ScrollTransitionSpec(
      ScrollTransitionEdge(
        opacity: opt(
          node.hasScrollTransitionLeadingOpacity(vp),
          node.scrollTransitionLeadingOpacity(vp),
        ),
        scale: opt(
          node.hasScrollTransitionLeadingScale(vp),
          node.scrollTransitionLeadingScale(vp),
        ),
        offsetX: opt(
          node.hasScrollTransitionLeadingOffsetX(vp),
          node.scrollTransitionLeadingOffsetX(vp),
        ),
        offsetY: opt(
          node.hasScrollTransitionLeadingOffsetY(vp),
          node.scrollTransitionLeadingOffsetY(vp),
        ),
        rotation: opt(
          node.hasScrollTransitionLeadingRotationDeg(vp),
          node.scrollTransitionLeadingRotationDeg(vp),
        ),
      ),
      ScrollTransitionEdge(
        opacity: opt(
          node.hasScrollTransitionTrailingOpacity(vp),
          node.scrollTransitionTrailingOpacity(vp),
        ),
        scale: opt(
          node.hasScrollTransitionTrailingScale(vp),
          node.scrollTransitionTrailingScale(vp),
        ),
        offsetX: opt(
          node.hasScrollTransitionTrailingOffsetX(vp),
          node.scrollTransitionTrailingOffsetX(vp),
        ),
        offsetY: opt(
          node.hasScrollTransitionTrailingOffsetY(vp),
          node.scrollTransitionTrailingOffsetY(vp),
        ),
        rotation: opt(
          node.hasScrollTransitionTrailingRotationDeg(vp),
          node.scrollTransitionTrailingRotationDeg(vp),
        ),
      ),
    );
  }

  @override
  bool operator ==(Object other) =>
      other is ScrollTransitionSpec &&
      other.leading == leading &&
      other.trailing == trailing;

  @override
  int get hashCode => Object.hash(leading, trailing);
}

/// A node's scroll transition (STATE_SEMANTICS.md §13): paints [child] with
/// the opacity, scale, translation and rotation of its phase in the enclosing
/// [Scrollable]'s viewport, computed at paint time (after layout) and repainted
/// on every scroll. Layout and hit testing are the child's own. With reduced
/// motion only opacity applies. Outside a scrollable it paints the identity.
final class AetherScrollTransition extends SingleChildRenderObjectWidget {
  const AetherScrollTransition({super.key, required this.spec, super.child});

  final ScrollTransitionSpec spec;

  @override
  RenderAetherScrollTransition createRenderObject(BuildContext context) =>
      RenderAetherScrollTransition(
        spec: spec,
        scrollable: Scrollable.maybeOf(context),
        reduceMotion: MediaQuery.maybeDisableAnimationsOf(context) ?? false,
      );

  @override
  void updateRenderObject(
    BuildContext context,
    RenderAetherScrollTransition renderObject,
  ) {
    renderObject
      ..spec = spec
      ..scrollable = Scrollable.maybeOf(context)
      ..reduceMotion = MediaQuery.maybeDisableAnimationsOf(context) ?? false;
  }
}

/// The render object of [AetherScrollTransition].
final class RenderAetherScrollTransition extends RenderProxyBox {
  RenderAetherScrollTransition({
    required ScrollTransitionSpec spec,
    ScrollableState? scrollable,
    bool reduceMotion = false,
  }) : _spec = spec,
       _scrollable = scrollable,
       _reduceMotion = reduceMotion;

  ScrollTransitionSpec _spec;
  set spec(ScrollTransitionSpec v) {
    if (v == _spec) return;
    _spec = v;
    markNeedsPaint();
  }

  bool _reduceMotion;
  set reduceMotion(bool v) {
    if (v == _reduceMotion) return;
    _reduceMotion = v;
    markNeedsPaint();
  }

  ScrollableState? _scrollable;
  ScrollPosition? _listening;
  set scrollable(ScrollableState? v) {
    if (identical(v, _scrollable)) return;
    _unlisten();
    _scrollable = v;
    if (attached) _listen();
    markNeedsPaint();
  }

  void _listen() {
    final position = _scrollable?.position;
    if (position == null) return;
    position.addListener(markNeedsPaint);
    _listening = position;
  }

  void _unlisten() {
    _listening?.removeListener(markNeedsPaint);
    _listening = null;
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _listen();
  }

  @override
  void detach() {
    _unlisten();
    super.detach();
  }

  @override
  bool get alwaysNeedsCompositing => child != null;

  /// The phase of this box in its scrollable's viewport (0 when there is
  /// none).
  double get phase {
    final scrollable = _scrollable;
    final viewport = scrollable?.context.findRenderObject();
    if (scrollable == null ||
        viewport is! RenderBox ||
        !viewport.attached ||
        !viewport.hasSize ||
        !hasSize) {
      return 0;
    }
    final r = MatrixUtils.transformRect(
      getTransformTo(viewport),
      Offset.zero & size,
    );
    final vp = viewport.size;
    switch (scrollable.axisDirection) {
      case AxisDirection.down:
        return ScrollPrimitives.scrollTransitionPhase(
          r.top,
          r.bottom,
          0,
          vp.height,
        );
      case AxisDirection.up:
        return ScrollPrimitives.scrollTransitionPhase(
          vp.height - r.bottom,
          vp.height - r.top,
          0,
          vp.height,
        );
      case AxisDirection.right:
        return ScrollPrimitives.scrollTransitionPhase(
          r.left,
          r.right,
          0,
          vp.width,
        );
      case AxisDirection.left:
        // RTL horizontal: the leading edge is on the right.
        return ScrollPrimitives.scrollTransitionPhase(
          vp.width - r.right,
          vp.width - r.left,
          0,
          vp.width,
        );
    }
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    final child = this.child;
    if (child == null) return;
    final p = phase;
    final alpha = (_spec.opacity(p) * 255).round();
    final motion = !_reduceMotion;
    final s = motion ? _spec.scale(p) : 1.0;
    final tx = motion ? _spec.offsetX(p) : 0.0;
    final ty = motion ? _spec.offsetY(p) : 0.0;
    final rad = motion ? _spec.rotation(p) * math.pi / 180 : 0.0;
    final cx = size.width / 2;
    final cy = size.height / 2;
    final transform = Matrix4.identity()
      ..translate(cx + tx, cy + ty)
      ..rotateZ(rad)
      ..scale(s, s)
      ..translate(-cx, -cy);
    layer = context.pushOpacity(
      offset,
      alpha,
      (ctx, o) => ctx.pushTransform(
        needsCompositing,
        o,
        transform,
        (c, oo) => c.paintChild(child, oo),
      ),
      oldLayer: layer as OpacityLayer?,
    );
  }
}
