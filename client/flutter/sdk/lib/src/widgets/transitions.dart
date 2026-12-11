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

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform, immutable;
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart' show c_upb_tree_text_color_transition_source;
import '../protocol/client_protocol.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import 'node_style.dart';
import 'runtime_controller.dart';

/// A resolved physics spring (STATE_SEMANTICS.md §30).
@immutable
final class SpringParams {
  const SpringParams({
    required this.stiffness,
    required this.dampingRatio,
    required this.mass,
    required this.restThreshold,
  });

  final double stiffness;
  final double dampingRatio;
  final double mass;
  final double restThreshold;

  /// Undamped angular frequency ω0 = √(k / m), rad/s.
  double get omega0 => math.sqrt(stiffness / mass);

  @override
  bool operator ==(Object other) =>
      other is SpringParams &&
      other.stiffness == stiffness &&
      other.dampingRatio == dampingRatio &&
      other.mass == mass &&
      other.restThreshold == restThreshold;

  @override
  int get hashCode => Object.hash(stiffness, dampingRatio, mass, restThreshold);

  @override
  String toString() =>
      'SpringParams(k: $stiffness, zeta: $dampingRatio, m: $mass, rest: $restThreshold)';
}

/// Physics springs (STATE_SEMANTICS.md §30), mirroring `common/src/spring.rs`
/// and pinned by `conformance/testdata/spring_vectors.json`. Positions are
/// normalized: a spring starts at 0 and settles at 1, velocities in travel per
/// second.
abstract final class SpringMath {
  static const int unspecified = 0;
  static const int platformDefault = 1;
  static const int snappy = 2;
  static const int bouncy = 3;
  static const int gentle = 4;
  static const int effects = 5;
  static const double defaultRestThreshold = 0.001;
  static const int maxSettleMs = 10000;

  /// Whether [platform] resolves presets with the Apple (SwiftUI) springs
  /// rather than the Material 3 motion scheme (§30.1).
  static bool isApple(TargetPlatform platform) =>
      platform == TargetPlatform.iOS || platform == TargetPlatform.macOS;

  /// `(dampingRatio, stiffness)` of a preset in a family (§30.1).
  static (double, double) presetValues(int preset, {required bool apple}) {
    if (apple) {
      (double, double) swiftUI(double duration, double bounce) {
        final w = 2 * math.pi / duration;
        return (1 - bounce, w * w);
      }

      return switch (preset) {
        snappy => swiftUI(0.5, 0.15),
        bouncy => swiftUI(0.5, 0.3),
        gentle => swiftUI(0.8, 0),
        _ => swiftUI(0.5, 0),
      };
    }
    return switch (preset) {
      snappy => (0.9, 1400.0),
      bouncy => (0.6, 800.0),
      gentle => (0.9, 300.0),
      effects => (1.0, 1600.0),
      _ => (0.9, 700.0),
    };
  }

  /// Resolves a `SpringSpec` (§30.1), or `null` when it names no spring (no
  /// preset, stiffness or damping ratio). [effectsProperty]: opacity and color,
  /// whose platform default is the effects spring.
  static SpringParams? resolve({
    required int preset,
    double? stiffness,
    double? dampingRatio,
    double? mass,
    double? restThreshold,
    required bool effectsProperty,
    required bool apple,
  }) {
    if (preset == unspecified && stiffness == null && dampingRatio == null) {
      return null;
    }
    final base = preset >= snappy && preset <= effects
        ? preset
        : (effectsProperty ? effects : platformDefault);
    final (z, k) = presetValues(base, apple: apple);
    double positive(double? v, double d) =>
        v != null && v.isFinite && v > 0 ? v : d;
    return SpringParams(
      stiffness: positive(stiffness, k),
      dampingRatio: positive(dampingRatio, z),
      mass: positive(mass, 1),
      restThreshold: positive(restThreshold, defaultRestThreshold),
    );
  }

  /// The normalized `(position, velocity)` [t] seconds after starting at 0
  /// with velocity [v0].
  static (double, double) state(SpringParams p, double v0, double t) {
    if (t <= 0) {
      return (0, v0);
    }
    final w0 = p.omega0;
    final z = p.dampingRatio;
    const y0 = -1.0;
    if ((z - 1).abs() < 1e-6) {
      final e = math.exp(-w0 * t);
      final b = v0 + w0 * y0;
      return (1 + e * (y0 + b * t), e * (b - w0 * (y0 + b * t)));
    }
    if (z < 1) {
      final wd = w0 * math.sqrt(1 - z * z);
      final b = (v0 + z * w0 * y0) / wd;
      final e = math.exp(-z * w0 * t);
      final c = math.cos(wd * t);
      final s = math.sin(wd * t);
      return (
        1 + e * (y0 * c + b * s),
        e * ((b * wd - z * w0 * y0) * c - (y0 * wd + z * w0 * b) * s),
      );
    }
    final root = math.sqrt(z * z - 1);
    final r1 = -w0 * (z - root);
    final r2 = -w0 * (z + root);
    final c2 = (v0 - r1 * y0) / (r2 - r1);
    final c1 = y0 - c2;
    final e1 = math.exp(r1 * t);
    final e2 = math.exp(r2 * t);
    return (1 + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2);
  }

  /// The first whole millisecond at which the spring is within
  /// `restThreshold` of its target and slower than `restThreshold · ω0`
  /// (§30.2): when a spring track's batch ends.
  static int settleMs(SpringParams p, [double v0 = 0]) {
    final r = p.restThreshold;
    final vmax = r * p.omega0;
    for (var ms = 0; ms <= maxSettleMs; ms++) {
      final (x, v) = state(p, v0, ms / 1000);
      if ((x - 1).abs() < r && v.abs() < vmax) {
        return ms;
      }
    }
    return maxSettleMs;
  }
}

/// Pure CSS cubic-bezier easing, timing inheritance, and batch settlement math
/// matching `core/src/transitions.rs` and `conformance/testdata/transition_vectors.json`.
abstract final class TransitionMath {
  static const double _eps = 1e-6;
  static const List<double> _easeInOut = <double>[0.42, 0.0, 0.58, 1.0];

  /// Parses a CSS easing keyword or `cubic-bezier(x1, y1, x2, y2)` into four
  /// control-point coordinates `[x1, y1, x2, y2]`, clamping `x1` and `x2` to
  /// `[0, 1]` and falling back to `ease-in-out` (`[0.42, 0.0, 0.58, 1.0]`).
  static List<double> parseCurve(String curve) {
    final trimmed = curve.trim().toLowerCase();
    if (trimmed.startsWith('cubic-bezier(') && trimmed.endsWith(')')) {
      final inner = trimmed.substring(
        'cubic-bezier('.length,
        trimmed.length - 1,
      );
      final parts = inner.split(',');
      if (parts.length == 4) {
        final v0 = double.tryParse(parts[0].trim());
        final v1 = double.tryParse(parts[1].trim());
        final v2 = double.tryParse(parts[2].trim());
        final v3 = double.tryParse(parts[3].trim());
        if (v0 != null &&
            v1 != null &&
            v2 != null &&
            v3 != null &&
            v0.isFinite &&
            v1.isFinite &&
            v2.isFinite &&
            v3.isFinite) {
          return <double>[v0.clamp(0.0, 1.0), v1, v2.clamp(0.0, 1.0), v3];
        }
      }
      return _easeInOut;
    }

    final buf = StringBuffer();
    for (var i = 0; i < trimmed.length; i++) {
      final code = trimmed.codeUnitAt(i);
      if (code >= 0x61 && code <= 0x7A) {
        buf.writeCharCode(code);
      }
    }
    return switch (buf.toString()) {
      'linear' => const <double>[0.0, 0.0, 1.0, 1.0],
      'ease' => const <double>[0.25, 0.1, 0.25, 1.0],
      'easein' => const <double>[0.42, 0.0, 1.0, 1.0],
      'easeout' => const <double>[0.0, 0.0, 0.58, 1.0],
      _ => _easeInOut,
    };
  }

  /// Evaluates a 4-element `[x1, y1, x2, y2]` cubic-bezier curve at progress
  /// `t` in `[0, 1]` using 8 Newton-Raphson iterations with bisection fallback.
  static double sampleCurve(List<double> points, double t) {
    if (t <= 0.0) {
      return 0.0;
    }
    if (t >= 1.0) {
      return 1.0;
    }
    final x1 = points[0];
    final y1 = points[1];
    final x2 = points[2];
    final y2 = points[3];

    var u = t;
    for (var i = 0; i < 8; i++) {
      final x = _bezier(x1, x2, u) - t;
      if (x.abs() < _eps) {
        return _bezier(y1, y2, u);
      }
      final d = _bezierDerivative(x1, x2, u);
      if (d.abs() < _eps) {
        break;
      }
      u -= x / d;
    }

    var lo = 0.0;
    var hi = 1.0;
    u = t;
    while (hi - lo > _eps) {
      final x = _bezier(x1, x2, u);
      if ((x - t).abs() < _eps) {
        break;
      }
      if (t > x) {
        lo = u;
      } else {
        hi = u;
      }
      u = 0.5 * (lo + hi);
    }
    return _bezier(y1, y2, u);
  }

  static double _bezier(double p1, double p2, double u) {
    final oneMinusU = 1.0 - u;
    return 3.0 * oneMinusU * oneMinusU * u * p1 +
        3.0 * oneMinusU * u * u * p2 +
        u * u * u;
  }

  static double _bezierDerivative(double p1, double p2, double u) {
    final oneMinusU = 1.0 - u;
    return 3.0 * oneMinusU * oneMinusU * p1 +
        6.0 * oneMinusU * u * (p2 - p1) +
        3.0 * u * u * (1.0 - p2);
  }

  /// Resolves effective `(durationMs, delayMs, curve)` for an animation track,
  /// inheriting from the parent `AnimationSpec` and `LayoutStyle.transition_duration_ms`.
  static ({int durationMs, int delayMs, String curve}) resolveTiming({
    required int trackDurationMs,
    required int trackDelayMs,
    required String trackCurve,
    required int animationDurationMs,
    required int animationDelayMs,
    required String animationCurve,
    int transitionDurationMs = 0,
  }) {
    final durationMs = trackDurationMs > 0
        ? trackDurationMs
        : (animationDurationMs > 0
              ? animationDurationMs
              : (transitionDurationMs > 0 ? transitionDurationMs : 1000));
    final delayMs = trackDelayMs > 0
        ? trackDelayMs
        : math.max<int>(0, animationDelayMs);
    final curve = trackCurve.isNotEmpty
        ? trackCurve
        : (animationCurve.isNotEmpty ? animationCurve : 'ease-in-out');
    return (durationMs: durationMs, delayMs: delayMs, curve: curve);
  }

  /// Computes the batch completion time `max(delay + duration)` across started
  /// tracks (`0` if empty).
  static int batchEndMs(Iterable<({int delayMs, int durationMs})> tracks) {
    var end = 0;
    for (final t in tracks) {
      final candidate =
          math.max<int>(0, t.delayMs) + math.max<int>(0, t.durationMs);
      if (candidate > end) {
        end = candidate;
      }
    }
    return end;
  }

  /// Returns `true` when a track participates in declarative mount, change, or
  /// unmount transitions rather than pure `@keyframes` playback.
  static bool isTransitionTrack({
    required bool animateOnMount,
    required bool animateOnUnmount,
    required bool transitionOnChange,
    required bool hasEnterFrom,
    required bool hasExitTo,
  }) =>
      animateOnMount ||
      animateOnUnmount ||
      transitionOnChange ||
      hasEnterFrom ||
      hasExitTo;
}

/// Inherited scope identifying the coordinate root (`AetherHost` or nearest
/// `SCROLL_VIEW`) for `BoundsOrigin.root` FLIP bounds transitions.
final class BoundsRootScope extends InheritedWidget {
  /// Creates a bounds root scope anchored to [rootKey].
  const BoundsRootScope({
    required this.rootKey,
    required super.child,
    super.key,
  });

  /// Key attached to the coordinate-space root `RenderBox`.
  final GlobalKey rootKey;

  /// Looks up the nearest [BoundsRootScope] key, if any.
  static GlobalKey? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<BoundsRootScope>()?.rootKey;

  @override
  bool updateShouldNotify(covariant BoundsRootScope oldWidget) =>
      oldWidget.rootKey != rootKey;
}

final class _DecodedStop {
  const _DecodedStop({
    required this.offset,
    this.floatValue,
    this.colorValue,
    this.rawValue = '',
  });

  final double offset;
  final double? floatValue;
  final Color? colorValue;
  final String rawValue;
}

final class _DecodedTrack {
  const _DecodedTrack({
    required this.property,
    required this.propertyName,
    required this.durationMs,
    required this.delayMs,
    required this.curve,
    required this.curvePoints,
    required this.animateOnMount,
    required this.animateOnUnmount,
    required this.transitionOnChange,
    required this.hasEnterFrom,
    required this.enterFrom,
    required this.hasExitTo,
    required this.exitTo,
    required this.boundsOrigin,
    required this.stops,
    this.spring,
    this.enterFromFraction = false,
    this.exitToFraction = false,
  });

  final AnimatedPropertyType property;
  final String propertyName;
  final int durationMs;
  final int delayMs;
  final String curve;
  final List<double> curvePoints;
  final bool animateOnMount;
  final bool animateOnUnmount;
  final bool transitionOnChange;
  final bool hasEnterFrom;
  final double enterFrom;
  final bool hasExitTo;
  final double exitTo;
  final BoundsOrigin boundsOrigin;
  final List<_DecodedStop> stops;

  /// A spring track's spring (§30); then [durationMs] is its settle time.
  final SpringParams? spring;

  /// [enterFrom] / [exitTo] of a translation track as a fraction of the node's
  /// own size (§17.3): the slide runs on a fraction channel resting at 0.
  final bool enterFromFraction;
  final bool exitToFraction;

  bool get isTranslation =>
      property == AnimatedPropertyType.animatedPropertyTranslationX ||
      property == AnimatedPropertyType.animatedPropertyTranslationY;

  bool get isBoundsProperty =>
      property == AnimatedPropertyType.animatedPropertyBoundsX ||
      property == AnimatedPropertyType.animatedPropertyBoundsY ||
      property == AnimatedPropertyType.animatedPropertyBoundsWidth ||
      property == AnimatedPropertyType.animatedPropertyBoundsHeight;
}

final class _DecodedAnimationSpec {
  const _DecodedAnimationSpec({
    required this.name,
    required this.durationMs,
    required this.delayMs,
    required this.curve,
    required this.repeatMode,
    required this.repeatCount,
    required this.direction,
    required this.animateOnMount,
    required this.animateOnUnmount,
    required this.triggerStateKey,
    required this.transitionDurationMs,
    required this.tracks,
  });

  final String name;
  final int durationMs;
  final int delayMs;
  final String curve;
  final AnimationRepeatMode repeatMode;
  final int repeatCount;
  final AnimationDirection direction;
  final bool animateOnMount;
  final bool animateOnUnmount;
  final String triggerStateKey;
  final int transitionDurationMs;
  final List<_DecodedTrack> tracks;

  bool get hasUnmountTracks =>
      animateOnUnmount || tracks.any((t) => t.animateOnUnmount || t.hasExitTo);
}

final class _ActiveScalarTween {
  _ActiveScalarTween({
    required this.property,
    required this.from,
    required this.to,
    required this.startElapsedMs,
    required this.delayMs,
    required this.durationMs,
    required this.curvePoints,
    this.spring,
    this.initialVelocity = 0,
  });

  final AnimatedPropertyType property;
  final double from;
  final double to;
  final int startElapsedMs;
  final int delayMs;
  final int durationMs;
  final List<double> curvePoints;

  /// A spring track's spring (§30): it starts with [initialVelocity] (units
  /// per second), the velocity the tween it replaces was moving at.
  final SpringParams? spring;
  final double initialVelocity;

  double get _v0 =>
      (to - from).abs() < 1e-9 ? 0 : initialVelocity / (to - from);

  double sampleAt(int nowMs) {
    final rel = nowMs - startElapsedMs - delayMs;
    if (rel <= 0) {
      return from;
    }
    if (durationMs <= 0 || rel >= durationMs) {
      return to;
    }
    final p = spring;
    if (p != null) {
      final (x, _) = SpringMath.state(p, _v0, rel / 1000);
      return from + (to - from) * x;
    }
    final eased = TransitionMath.sampleCurve(curvePoints, rel / durationMs);
    return from + (to - from) * eased;
  }

  /// The presented velocity (units per second) at [nowMs], which a
  /// re-targeted spring continues from (§30.3).
  double velocityAt(int nowMs) {
    final rel = nowMs - startElapsedMs - delayMs;
    if (durationMs <= 0 || rel >= durationMs) {
      return 0;
    }
    final p = spring;
    if (rel <= 0) {
      return p != null ? initialVelocity : 0;
    }
    if (p != null) {
      final (_, v) = SpringMath.state(p, _v0, rel / 1000);
      return (to - from) * v;
    }
    return (sampleAt(nowMs) - sampleAt(nowMs - 1)) * 1000;
  }

  bool isFinishedAt(int nowMs) =>
      nowMs - startElapsedMs >= math.max(0, delayMs) + math.max(0, durationMs);
}

final class _ActiveColorTween {
  _ActiveColorTween({
    required this.from,
    required this.to,
    required this.startElapsedMs,
    required this.delayMs,
    required this.durationMs,
    required this.curvePoints,
    this.spring,
  });

  final Color from;
  final Color to;
  final int startElapsedMs;
  final int delayMs;
  final int durationMs;
  final List<double> curvePoints;

  /// A spring track's spring (§30).
  final SpringParams? spring;

  Color sampleAt(int nowMs) {
    final rel = nowMs - startElapsedMs - delayMs;
    if (rel <= 0) {
      return from;
    }
    if (durationMs <= 0 || rel >= durationMs) {
      return to;
    }
    final p = spring;
    final eased = p != null
        ? SpringMath.state(p, 0, rel / 1000).$1.clamp(0.0, 1.0)
        : TransitionMath.sampleCurve(curvePoints, rel / durationMs);
    return Color.lerp(from, to, eased) ?? to;
  }

  bool isFinishedAt(int nowMs) =>
      nowMs - startElapsedMs >= math.max(0, delayMs) + math.max(0, durationMs);
}

/// Returns `true` when [node] declares any `AnimationSpec` tracks, `@keyframes`,
/// `trigger_state_key`, or CSS `transition_duration_ms`.
bool nodeHasAnyAnimationOrTransition(
  int vp,
  UpbNode node, {
  UpbNode? styleNode,
}) {
  if (vp == 0 || !node.isValid) {
    return false;
  }
  final sNode = (styleNode != null && styleNode.isValid) ? styleNode : node;
  return node.animationTracksCount(vp) > 0 ||
      node.animationName(vp).isNotEmpty ||
      node.animationTriggerStateKey(vp).isNotEmpty ||
      node.animationDurationMs(vp) > 0 ||
      node.animationAnimateOnMount(vp) ||
      node.animationAnimateOnUnmount(vp) ||
      sNode.layoutStyleTransitionDurationMs(vp) > 0 ||
      node.layoutStyleTransitionDurationMs(vp) > 0;
}

/// Returns `true` when [node] declares an unmount animation that must retain its
/// widget/layout box until its exit tween finishes.
bool nodeHasUnmountAnimation(int vp, UpbNode node) {
  if (vp == 0 || !node.isValid) {
    return false;
  }
  if (node.animationAnimateOnUnmount(vp)) {
    return true;
  }
  final trackCount = node.animationTracksCount(vp);
  for (var i = 0; i < trackCount; i++) {
    if (node.animationTracksAnimateOnUnmount(vp, i) ||
        node.hasAnimationTracksExitTo(vp, i)) {
      return true;
    }
  }
  return false;
}

/// Stateful motion wrapper driving `@keyframes` animations, `trigger_state_key`
/// tweens, CSS `transition_duration_ms`, and `STATE_SEMANTICS.md §17`
/// declarative mount / change / FLIP bounds / unmount transitions.
final class AnimatedNodeWrapper extends StatefulWidget {
  /// Creates a motion wrapper around [child] (or `null` when hidden/unmounting).
  const AnimatedNodeWrapper({
    required this.controller,
    required this.node,
    required this.styleNode,
    required this.slotKey,
    required this.isVisible,
    required this.isDark,
    required this.isHighContrast,
    required this.restingOpacity,
    required this.restingBackgroundColor,
    required this.restingTransform,
    required this.borderRadius,
    this.restingDecoration,
    this.restingTextColor,
    required this.child,
    super.key,
  });

  /// Owning viewport controller.
  final RuntimeController controller;

  /// Base UPB node handle.
  final UpbNode node;

  /// Active state-style UPB node handle (`:hover`/`:active`/`:focus` or [node]).
  final UpbNode styleNode;

  /// Node action slot key for `onAnimationComplete` / `onTransitionComplete`.
  final String slotKey;

  /// Whether the node is currently visible (false triggers unmount exit tracks).
  final bool isVisible;

  /// Active dark-mode flag for token color stops.
  final bool isDark;

  /// Active high-contrast flag for token color stops.
  final bool isHighContrast;

  /// Resting CSS opacity (`[0, 1]`).
  final double restingOpacity;

  /// Resting CSS background color (when solid).
  final Color? restingBackgroundColor;

  /// Resting text color (CSS `color`) when the node sets one. A change times a
  /// `color` transition track for the completion batch (§17.5); the text draws
  /// the animated color itself (`TextColorTransition`).
  final Color? restingTextColor;

  /// Resting CSS 2D transform.
  final ResolvedTransform? restingTransform;

  /// Resting border radius used if animated background color paints a box.
  final BorderRadius? borderRadius;

  /// Optional resting box decoration whose background color is overridden by
  /// animated `background-color` tracks while preserving borders and shadows.
  final BoxDecoration? restingDecoration;

  /// Rendered visible subtree (`null` when `!isVisible`).
  final Widget? child;

  @override
  State<AnimatedNodeWrapper> createState() => _AnimatedNodeWrapperState();
}

final class _AnimatedNodeWrapperState extends State<AnimatedNodeWrapper>
    with SingleTickerProviderStateMixin {
  final GlobalKey _measureKey = GlobalKey();
  Ticker? _ticker;
  int _clockBaseMs = 0;
  int _clockMs = 0;

  _DecodedAnimationSpec? _lastSpec;
  Widget? _lastVisibleChild;
  bool _wasVisible = false;
  bool _exiting = false;
  bool _didInitialMount = false;
  bool _keyframeActive = false;
  bool _keyframeCompleteFired = false;
  String _lastKeyframeSignature = '';
  int _keyframeStartMs = 0;

  KeyCell? _triggerCell;
  String _triggerKeyName = '';
  bool _triggerActive = false;
  String? _lastTriggerRawValue;
  int? _pendingTriggerCompleteMs;

  /// Size-relative mount / unmount slides (§17.3), keyed by TRANSLATION_X /
  /// TRANSLATION_Y: fractions of the node's own size, resting at 0.
  final Map<AnimatedPropertyType, _ActiveScalarTween> _fractionTweens =
      <AnimatedPropertyType, _ActiveScalarTween>{};
  final Map<AnimatedPropertyType, _ActiveScalarTween> _scalarTweens =
      <AnimatedPropertyType, _ActiveScalarTween>{};
  _ActiveColorTween? _bgColorTween;

  String? _pendingTransitionPhase;
  int _pendingBatchTargetMs = 0;

  double _prevRestingOpacity = 1.0;
  double _prevRestingTx = 0.0;
  double _prevRestingTy = 0.0;
  double _prevRestingSx = 1.0;
  double _prevRestingSy = 1.0;
  double _prevRestingRot = 0.0;
  Color? _prevRestingBg;
  Color? _prevRestingText;

  Rect? _lastMeasuredBounds;
  BoundsOrigin? _lastMeasuredOrigin;

  @override
  void initState() {
    super.initState();
    _ticker = createTicker(_onTick);
    _syncSpecAndTransitions(isFirstBuild: true);
  }

  @override
  void didUpdateWidget(covariant AnimatedNodeWrapper oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncSpecAndTransitions(isFirstBuild: false);
  }

  @override
  void dispose() {
    if (_exiting) {
      widget.controller.setNodeExiting(
        widget.node.handle,
        false,
        notifyLayout: false,
      );
    }
    _detachTriggerCell();
    _ticker?.dispose();
    super.dispose();
  }

  void _onTick(Duration elapsed) {
    _clockMs = _clockBaseMs + elapsed.inMilliseconds;
    var anyRunning = false;

    final spec = _lastSpec;
    if (spec != null && _keyframeActive && _hasKeyframeTracks(spec)) {
      final finished = _isKeyframeFinished(spec, _clockMs - _keyframeStartMs);
      if (!finished) {
        anyRunning = true;
      } else if (!_keyframeCompleteFired) {
        _keyframeCompleteFired = true;
        _dispatchLifecycleTrigger(const <String>{'onAnimationComplete'});
      }
    }

    if (_pendingTriggerCompleteMs != null) {
      if (_clockMs >= _pendingTriggerCompleteMs!) {
        _pendingTriggerCompleteMs = null;
        _dispatchLifecycleTrigger(const <String>{'onAnimationComplete'});
      } else {
        anyRunning = true;
      }
    }

    final completedScalars = <AnimatedPropertyType>[];
    for (final entry in _scalarTweens.entries) {
      if (entry.value.isFinishedAt(_clockMs)) {
        completedScalars.add(entry.key);
      } else {
        anyRunning = true;
      }
    }
    if (!_exiting) {
      for (final prop in completedScalars) {
        _scalarTweens.remove(prop);
      }
    }
    final completedFractions = <AnimatedPropertyType>[];
    for (final entry in _fractionTweens.entries) {
      if (entry.value.isFinishedAt(_clockMs)) {
        completedFractions.add(entry.key);
      } else {
        anyRunning = true;
      }
    }
    if (!_exiting) {
      for (final prop in completedFractions) {
        _fractionTweens.remove(prop);
      }
    }

    if (_bgColorTween != null) {
      if (_bgColorTween!.isFinishedAt(_clockMs)) {
        if (!_exiting) {
          _bgColorTween = null;
        }
      } else {
        anyRunning = true;
      }
    }

    if (_pendingTransitionPhase != null && _clockMs >= _pendingBatchTargetMs) {
      final settledPhase = _pendingTransitionPhase!;
      _pendingTransitionPhase = null;
      if (_exiting && settledPhase == 'unmount') {
        _exiting = false;
        widget.controller.setNodeExiting(widget.node.handle, false);
        _lastVisibleChild = null;
        _scalarTweens.clear();
        _fractionTweens.clear();
        _bgColorTween = null;
      }
      _dispatchLifecycleTrigger(
        const <String>{'onTransitionComplete', 'onTransitionEnd'},
        event: <String, Object?>{'phase': settledPhase},
      );
    } else if (_pendingTransitionPhase != null) {
      anyRunning = true;
    }

    if (!anyRunning) {
      _clockBaseMs = _clockMs;
      _ticker?.stop();
    }
    if (mounted) {
      setState(() {});
    }
  }

  void _ensureTickerRunning() {
    final t = _ticker;
    if (t != null && !t.isActive) {
      _clockBaseMs = _clockMs;
      t.start();
    }
  }

  bool _reduceMotionEnabled({bool allowInherited = true}) {
    if (!widget.controller.isDisposed &&
        !widget.controller.stateStore.isDisposed) {
      final sysVal = widget.controller.stateStore.getString(
        'sys.reduce_motion',
      );
      if (sysVal == 'true' || sysVal == '1') {
        return true;
      }
    }
    if (!allowInherited || !mounted) {
      return false;
    }
    return MediaQuery.maybeDisableAnimationsOf(context) ?? false;
  }

  _DecodedAnimationSpec _decodeSpec() {
    final vp = widget.controller.viewportPtr;
    final node = widget.node;
    final sNode = widget.styleNode.isValid ? widget.styleNode : node;
    if (vp == 0 || !widget.controller.tree.isValid(node)) {
      return _lastSpec ??
          const _DecodedAnimationSpec(
            name: '',
            durationMs: 0,
            delayMs: 0,
            curve: '',
            repeatMode: AnimationRepeatMode.unspecified,
            repeatCount: 0,
            direction: AnimationDirection.normal,
            animateOnMount: false,
            animateOnUnmount: false,
            triggerStateKey: '',
            transitionDurationMs: 0,
            tracks: <_DecodedTrack>[],
          );
    }

    final animName = node.animationName(vp);
    final animDur = node.animationDurationMs(vp);
    final animDelay = node.animationDelayMs(vp);
    final animCurve = node.animationCurve(vp);
    final repeatMode =
        AnimationRepeatMode.fromValue(node.animationRepeatMode(vp)) ??
        AnimationRepeatMode.unspecified;
    final repeatCount = node.animationRepeatCount(vp);
    final direction =
        AnimationDirection.fromValue(node.animationDirection(vp)) ??
        AnimationDirection.normal;
    final animMount = node.animationAnimateOnMount(vp);
    final animUnmount = node.animationAnimateOnUnmount(vp);
    final triggerKey = node.animationTriggerStateKey(vp);
    final styleTransDur = sNode.layoutStyleTransitionDurationMs(vp) > 0
        ? sNode.layoutStyleTransitionDurationMs(vp)
        : node.layoutStyleTransitionDurationMs(vp);

    // Springs (§30) resolve with the target platform's family.
    final apple = SpringMath.isApple(defaultTargetPlatform);
    SpringParams? animSpring({required bool effects}) => SpringMath.resolve(
      preset: node.animationSpringPreset(vp),
      stiffness: node.hasAnimationSpringStiffness(vp)
          ? node.animationSpringStiffness(vp)
          : null,
      dampingRatio: node.hasAnimationSpringDampingRatio(vp)
          ? node.animationSpringDampingRatio(vp)
          : null,
      mass: node.hasAnimationSpringMass(vp)
          ? node.animationSpringMass(vp)
          : null,
      restThreshold: node.hasAnimationSpringRestThreshold(vp)
          ? node.animationSpringRestThreshold(vp)
          : null,
      effectsProperty: effects,
      apple: apple,
    );

    final trackCount = node.animationTracksCount(vp);
    final tracks = <_DecodedTrack>[];
    for (var i = 0; i < trackCount; i++) {
      final rawProp =
          AnimatedPropertyType.fromValue(node.animationTracksProperty(vp, i)) ??
          AnimatedPropertyType.animatedPropertyUnspecified;
      final propName = node.animationTracksPropertyName(vp, i);
      final prop = rawProp != AnimatedPropertyType.animatedPropertyUnspecified
          ? rawProp
          : _propertyFromName(propName);
      final timing = TransitionMath.resolveTiming(
        trackDurationMs: node.animationTracksDurationMs(vp, i),
        trackDelayMs: node.animationTracksDelayMs(vp, i),
        trackCurve: node.animationTracksCurve(vp, i),
        animationDurationMs: animDur,
        animationDelayMs: animDelay,
        animationCurve: animCurve,
        transitionDurationMs: styleTransDur,
      );
      // A spring track (§30): its own spring, else the AnimationConfig's when
      // the track sets no duration or curve of its own.
      final effects =
          prop == AnimatedPropertyType.animatedPropertyOpacity ||
          prop == AnimatedPropertyType.animatedPropertyBackgroundColor ||
          prop == AnimatedPropertyType.animatedPropertyTextColor;
      final ownTiming =
          node.animationTracksDurationMs(vp, i) > 0 ||
          node.animationTracksCurve(vp, i).isNotEmpty;
      final isTransition =
          node.animationTracksTransitionOnChange(vp, i) ||
          node.animationTracksAnimateOnMount(vp, i) ||
          node.animationTracksAnimateOnUnmount(vp, i);
      final spring = !isTransition
          ? null
          : SpringMath.resolve(
                  preset: node.animationTracksSpringPreset(vp, i),
                  stiffness: node.hasAnimationTracksSpringStiffness(vp, i)
                      ? node.animationTracksSpringStiffness(vp, i)
                      : null,
                  dampingRatio: node.hasAnimationTracksSpringDampingRatio(vp, i)
                      ? node.animationTracksSpringDampingRatio(vp, i)
                      : null,
                  mass: node.hasAnimationTracksSpringMass(vp, i)
                      ? node.animationTracksSpringMass(vp, i)
                      : null,
                  restThreshold:
                      node.hasAnimationTracksSpringRestThreshold(vp, i)
                      ? node.animationTracksSpringRestThreshold(vp, i)
                      : null,
                  effectsProperty: effects,
                  apple: apple,
                ) ??
                (ownTiming ? null : animSpring(effects: effects));
      final boundsOrigin =
          BoundsOrigin.fromValue(node.animationTracksBoundsOrigin(vp, i)) ??
          BoundsOrigin.parent;
      final stopCount = node.animationTracksStopsCount(vp, i);
      final stops = <_DecodedStop>[];
      for (var j = 0; j < stopCount; j++) {
        final offset = node
            .animationTracksStopsOffset(vp, i, j)
            .clamp(0.0, 1.0);
        final floatVal = node.hasAnimationTracksStopsFloatValue(vp, i, j)
            ? node.animationTracksStopsFloatValue(vp, i, j)
            : null;
        final rawVal = node.animationTracksStopsRawValue(vp, i, j);
        Color? colorVal;
        if (node.hasAnimationTracksStopsColorValueArgb(vp, i, j)) {
          colorVal = Color(node.animationTracksStopsColorValueArgb(vp, i, j));
        } else if (node.hasAnimationTracksStopsColorValueTokenKey(vp, i, j)) {
          colorVal = resolveAetherTokenColor(
            node.animationTracksStopsColorValueTokenKey(vp, i, j),
            dark: widget.isDark,
            highContrast: widget.isHighContrast,
          );
        } else if (rawVal.isNotEmpty) {
          colorVal = _tryParseCssHexColor(rawVal);
        }
        stops.add(
          _DecodedStop(
            offset: offset,
            floatValue: floatVal,
            colorValue: colorVal,
            rawValue: rawVal,
          ),
        );
      }

      tracks.add(
        _DecodedTrack(
          property: prop,
          propertyName: propName,
          durationMs: spring != null
              ? SpringMath.settleMs(spring)
              : timing.durationMs,
          delayMs: timing.delayMs,
          curve: timing.curve,
          curvePoints: TransitionMath.parseCurve(timing.curve),
          spring: spring,
          animateOnMount: node.animationTracksAnimateOnMount(vp, i),
          animateOnUnmount: node.animationTracksAnimateOnUnmount(vp, i),
          transitionOnChange: node.animationTracksTransitionOnChange(vp, i),
          hasEnterFrom: node.hasAnimationTracksEnterFrom(vp, i),
          enterFrom: node.animationTracksEnterFrom(vp, i),
          hasExitTo: node.hasAnimationTracksExitTo(vp, i),
          exitTo: node.animationTracksExitTo(vp, i),
          boundsOrigin: boundsOrigin,
          stops: stops,
          enterFromFraction: node.animationTracksEnterFromFraction(vp, i),
          exitToFraction: node.animationTracksExitToFraction(vp, i),
        ),
      );
    }

    return _DecodedAnimationSpec(
      name: animName,
      durationMs: animDur,
      delayMs: animDelay,
      curve: animCurve,
      repeatMode: repeatMode,
      repeatCount: repeatCount,
      direction: direction,
      animateOnMount: animMount,
      animateOnUnmount: animUnmount,
      triggerStateKey: triggerKey,
      transitionDurationMs: styleTransDur,
      tracks: tracks,
    );
  }

  static AnimatedPropertyType _propertyFromName(String raw) {
    switch (raw.trim().toLowerCase()) {
      case 'opacity':
        return AnimatedPropertyType.animatedPropertyOpacity;
      case 'background-color' || 'backgroundcolor':
        return AnimatedPropertyType.animatedPropertyBackgroundColor;
      case 'translatex' || 'translation-x' || 'x':
        return AnimatedPropertyType.animatedPropertyTranslationX;
      case 'translatey' || 'translation-y' || 'y':
        return AnimatedPropertyType.animatedPropertyTranslationY;
      case 'scale':
        return AnimatedPropertyType.animatedPropertyScale;
      case 'scalex':
        return AnimatedPropertyType.animatedPropertyScaleX;
      case 'scaley':
        return AnimatedPropertyType.animatedPropertyScaleY;
      case 'rotate' || 'rotation' || 'rotation-deg':
        return AnimatedPropertyType.animatedPropertyRotationDeg;
      case 'bounds-x' || 'boundsx' || 'left':
        return AnimatedPropertyType.animatedPropertyBoundsX;
      case 'bounds-y' || 'boundsy' || 'top':
        return AnimatedPropertyType.animatedPropertyBoundsY;
      case 'bounds-width' || 'boundswidth' || 'width':
        return AnimatedPropertyType.animatedPropertyBoundsWidth;
      case 'bounds-height' || 'boundsheight' || 'height':
        return AnimatedPropertyType.animatedPropertyBoundsHeight;
      default:
        return AnimatedPropertyType.animatedPropertyUnspecified;
    }
  }

  static Color? _tryParseCssHexColor(String s) {
    final trimmed = s.trim().toLowerCase();
    if (trimmed == 'transparent') {
      return const Color(0x00000000);
    }
    if (trimmed.startsWith('#')) {
      final hex = trimmed.substring(1);
      if (hex.length == 3) {
        final v = int.tryParse(hex, radix: 16);
        if (v == null) {
          return null;
        }
        final r = (v >> 8) & 0xF;
        final g = (v >> 4) & 0xF;
        final b = v & 0xF;
        return Color.fromARGB(0xFF, (r << 4) | r, (g << 4) | g, (b << 4) | b);
      }
      if (hex.length == 4) {
        final v = int.tryParse(hex, radix: 16);
        if (v == null) {
          return null;
        }
        final r = (v >> 12) & 0xF;
        final g = (v >> 8) & 0xF;
        final b = (v >> 4) & 0xF;
        final a = v & 0xF;
        return Color.fromARGB(
          (a << 4) | a,
          (r << 4) | r,
          (g << 4) | g,
          (b << 4) | b,
        );
      }
      if (hex.length == 6) {
        final v = int.tryParse(hex, radix: 16);
        return v != null ? Color(0xFF000000 | v) : null;
      }
      if (hex.length == 8) {
        final v = int.tryParse(hex, radix: 16);
        if (v != null) {
          final rrggbb = v >>> 8;
          final aa = v & 0xFF;
          return Color((aa << 24) | rrggbb);
        }
      }
      return null;
    }
    if ((trimmed.startsWith('rgb(') || trimmed.startsWith('rgba(')) &&
        trimmed.endsWith(')')) {
      final open = trimmed.indexOf('(');
      final parts = trimmed
          .substring(open + 1, trimmed.length - 1)
          .split(RegExp(r'[,/\s]+'))
          .where((p) => p.isNotEmpty)
          .toList();
      if (parts.length >= 3) {
        final r = double.tryParse(parts[0])?.round().clamp(0, 255);
        final g = double.tryParse(parts[1])?.round().clamp(0, 255);
        final b = double.tryParse(parts[2])?.round().clamp(0, 255);
        var a = 255;
        if (parts.length >= 4) {
          final aStr = parts[3];
          if (aStr.endsWith('%')) {
            final pct = double.tryParse(aStr.substring(0, aStr.length - 1));
            if (pct != null) {
              a = (pct.clamp(0.0, 100.0) * 2.55).round();
            }
          } else {
            final af = double.tryParse(aStr);
            if (af != null) {
              a = (af.clamp(0.0, 1.0) * 255.0).round();
            }
          }
        }
        if (r != null && g != null && b != null) {
          return Color.fromARGB(a, r, g, b);
        }
      }
    }
    return null;
  }

  double _restingValueFor(AnimatedPropertyType prop) {
    final tf = widget.restingTransform;
    return switch (prop) {
      AnimatedPropertyType.animatedPropertyOpacity => widget.restingOpacity,
      AnimatedPropertyType.animatedPropertyTranslationX =>
        tf?.translateXDp ?? 0.0,
      AnimatedPropertyType.animatedPropertyTranslationY =>
        tf?.translateYDp ?? 0.0,
      AnimatedPropertyType.animatedPropertyScale => tf?.scaleX ?? 1.0,
      AnimatedPropertyType.animatedPropertyScaleX => tf?.scaleX ?? 1.0,
      AnimatedPropertyType.animatedPropertyScaleY => tf?.scaleY ?? 1.0,
      AnimatedPropertyType.animatedPropertyRotationDeg => tf?.rotateDeg ?? 0.0,
      _ => 0.0,
    };
  }

  double _currentDisplayedScalar(AnimatedPropertyType prop) {
    final active = _scalarTweens[prop];
    if (active != null) {
      return active.sampleAt(_clockMs);
    }
    return _restingValueFor(prop);
  }

  Color? _currentDisplayedBgColor() {
    final active = _bgColorTween;
    if (active != null) {
      return active.sampleAt(_clockMs);
    }
    return widget.restingBackgroundColor;
  }

  bool _isKeyframeTriggerSpec(_DecodedAnimationSpec spec) =>
      _hasKeyframeTracks(spec) &&
      (spec.name.isNotEmpty || spec.tracks.any((t) => t.stops.length > 2));

  void _syncTriggerSubscription(
    _DecodedAnimationSpec spec, {
    required bool isFirstBuild,
  }) {
    var desiredKey = '';
    if (spec.triggerStateKey.isNotEmpty &&
        !widget.controller.stateStore.isDisposed) {
      desiredKey = StateWriteGate.controlReadKey(
        key: spec.triggerStateKey,
        isTrusted: widget.controller.stateStore.isRouteTrusted,
      );
    }
    if (desiredKey == _triggerKeyName) {
      return;
    }
    _detachTriggerCell();
    if (desiredKey.isNotEmpty) {
      final cell = widget.controller.stateStore.cellForKey(desiredKey);
      _triggerCell = cell;
      _triggerKeyName = desiredKey;
      _lastTriggerRawValue = cell.value;
      _triggerActive = _isStateValueTruthy(cell.value);
      cell.addListener(_onTriggerStateChanged);
      if (isFirstBuild && !_isKeyframeTriggerSpec(spec)) {
        // Seed initial state-driven stop values without animating on mount.
        _applyTriggerTargets(spec, animate: false);
      }
    }
  }

  void _detachTriggerCell() {
    _triggerCell?.removeListener(_onTriggerStateChanged);
    _triggerCell = null;
    _triggerKeyName = '';
    _lastTriggerRawValue = null;
  }

  static bool _isStateValueTruthy(String? v) {
    if (v == null) {
      return false;
    }
    final t = v.trim().toLowerCase();
    return t.isNotEmpty && t != 'false' && t != '0' && t != 'null';
  }

  void _onTriggerStateChanged(String? nextRaw) {
    final spec = _lastSpec;
    if (spec == null) {
      return;
    }
    if (_isKeyframeTriggerSpec(spec)) {
      if (nextRaw == _lastTriggerRawValue) {
        return;
      }
      _lastTriggerRawValue = nextRaw;
      _triggerActive = _isStateValueTruthy(nextRaw);
      if (!_triggerActive) {
        return;
      }
      _keyframeActive = true;
      _keyframeStartMs = _clockMs;
      _keyframeCompleteFired = false;
      if (_reduceMotionEnabled()) {
        _keyframeCompleteFired = true;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) {
            _dispatchLifecycleTrigger(const <String>{'onAnimationComplete'});
          }
        });
      } else {
        _ensureTickerRunning();
      }
      if (mounted) {
        setState(() {});
      }
      return;
    }

    final nextActive = _isStateValueTruthy(nextRaw);
    if (nextActive == _triggerActive) {
      return;
    }
    _triggerActive = nextActive;
    _lastTriggerRawValue = nextRaw;
    _applyTriggerTargets(spec, animate: !_reduceMotionEnabled());
    if (mounted) {
      setState(() {});
    }
  }

  void _applyTriggerTargets(
    _DecodedAnimationSpec spec, {
    required bool animate,
  }) {
    var maxEndMs = 0;
    for (final track in spec.tracks) {
      if (track.stops.length < 2) {
        continue;
      }
      final first = track.stops.first;
      final last = track.stops.last;
      if (track.property ==
          AnimatedPropertyType.animatedPropertyBackgroundColor) {
        final targetColor = _triggerActive ? last.colorValue : first.colorValue;
        final startColor = _triggerActive ? first.colorValue : last.colorValue;
        if (targetColor != null) {
          final fromColor =
              _currentDisplayedBgColor() ?? startColor ?? targetColor;
          _bgColorTween = _ActiveColorTween(
            from: animate ? fromColor : targetColor,
            to: targetColor,
            startElapsedMs: _clockMs,
            delayMs: animate ? track.delayMs : 0,
            durationMs: animate ? track.durationMs : 0,
            curvePoints: track.curvePoints,
            spring: track.spring,
          );
          if (animate) {
            maxEndMs = math.max(
              maxEndMs,
              math.max(0, track.delayMs) + math.max(1, track.durationMs),
            );
            _ensureTickerRunning();
          }
        }
        continue;
      }
      final targetVal = _triggerActive ? last.floatValue : first.floatValue;
      final startVal = _triggerActive ? first.floatValue : last.floatValue;
      if (targetVal != null) {
        final fromVal = _scalarTweens.containsKey(track.property)
            ? _scalarTweens[track.property]!.sampleAt(_clockMs)
            : (startVal ?? targetVal);
        _scalarTweens[track.property] = _ActiveScalarTween(
          property: track.property,
          from: animate ? fromVal : targetVal,
          to: targetVal,
          startElapsedMs: _clockMs,
          delayMs: animate ? track.delayMs : 0,
          durationMs: animate ? track.durationMs : 0,
          curvePoints: track.curvePoints,
          spring: track.spring,
          initialVelocity:
              _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
        );
        if (animate) {
          maxEndMs = math.max(
            maxEndMs,
            math.max(0, track.delayMs) + math.max(1, track.durationMs),
          );
          _ensureTickerRunning();
        }
      }
    }
    if (animate && maxEndMs > 0) {
      _pendingTriggerCompleteMs = _clockMs + maxEndMs;
    } else if (animate) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) {
          _dispatchLifecycleTrigger(const <String>{'onAnimationComplete'});
        }
      });
    }
  }

  void _syncSpecAndTransitions({required bool isFirstBuild}) {
    final spec = widget.isVisible
        ? _decodeSpec()
        : (_lastSpec ?? _decodeSpec());
    if (widget.isVisible) {
      _lastSpec = spec;
      if (widget.child != null) {
        _lastVisibleChild = widget.child;
      }
    }
    _syncTriggerSubscription(spec, isFirstBuild: isFirstBuild);

    final reduceMotion = _reduceMotionEnabled(allowInherited: !isFirstBuild);
    final tf = widget.restingTransform;
    final curOpacity = widget.restingOpacity;
    final curTx = tf?.translateXDp ?? 0.0;
    final curTy = tf?.translateYDp ?? 0.0;
    final curSx = tf?.scaleX ?? 1.0;
    final curSy = tf?.scaleY ?? 1.0;
    final curRot = tf?.rotateDeg ?? 0.0;
    final curBg = widget.restingBackgroundColor;

    // 1. Keyframe animation start / signature tracking.
    final autoPlayKeyframes =
        _hasKeyframeTracks(spec) &&
        (spec.triggerStateKey.isEmpty || spec.animateOnMount);
    if (widget.isVisible && autoPlayKeyframes) {
      final sig =
          '${spec.name}|${spec.durationMs}|${spec.repeatMode.wireValue}|'
          '${spec.direction.wireValue}|${spec.tracks.length}';
      if (sig != _lastKeyframeSignature) {
        _lastKeyframeSignature = sig;
        _keyframeActive = true;
        _keyframeStartMs = _clockMs;
        _keyframeCompleteFired = false;
        if (reduceMotion) {
          _keyframeCompleteFired = true;
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) {
              _dispatchLifecycleTrigger(const <String>{'onAnimationComplete'});
            }
          });
        } else {
          _ensureTickerRunning();
        }
      }
    }

    // 2. Mount / Re-appear transition (`phase: 'mount'`).
    if (widget.isVisible && (!_didInitialMount || !_wasVisible)) {
      _didInitialMount = true;
      _wasVisible = true;
      _exiting = false;
      widget.controller.setNodeExiting(
        widget.node.handle,
        false,
        notifyLayout: false,
      );
      final started = <({int delayMs, int durationMs})>[];
      for (final track in spec.tracks) {
        final leftover = _fractionTweens[track.property];
        final mounts = track.animateOnMount || track.hasEnterFrom;
        if (track.stops.isNotEmpty ||
            !(mounts || (track.isTranslation && leftover != null)) ||
            track.isBoundsProperty) {
          continue;
        }
        if (track.property ==
            AnimatedPropertyType.animatedPropertyBackgroundColor) {
          continue;
        }
        if (track.isTranslation &&
            (track.enterFromFraction || leftover != null)) {
          // A size-relative slide: the fraction channel from `enterFrom` (or,
          // re-shown mid-exit, from where the exit is) back to 0.
          final from = leftover?.sampleAt(_clockMs) ?? track.enterFrom;
          if (from.abs() > 1e-6) {
            started.add((delayMs: track.delayMs, durationMs: track.durationMs));
            if (!reduceMotion) {
              _fractionTweens[track.property] = _ActiveScalarTween(
                property: track.property,
                from: from,
                to: 0,
                startElapsedMs: _clockMs,
                delayMs: track.delayMs,
                durationMs: track.durationMs,
                curvePoints: track.curvePoints,
                spring: track.spring,
                initialVelocity: leftover?.velocityAt(_clockMs) ?? 0,
              );
            } else {
              _fractionTweens.remove(track.property);
            }
          } else {
            _fractionTweens.remove(track.property);
          }
          if (track.enterFromFraction || !mounts) {
            continue;
          }
        }
        final toVal = _restingValueFor(track.property);
        final defaultFrom =
            (track.property == AnimatedPropertyType.animatedPropertyScale ||
                track.property == AnimatedPropertyType.animatedPropertyScaleX ||
                track.property == AnimatedPropertyType.animatedPropertyScaleY)
            ? 0.95
            : 0.0;
        final fromVal = track.hasEnterFrom ? track.enterFrom : defaultFrom;
        if ((fromVal - toVal).abs() > 1e-6) {
          started.add((delayMs: track.delayMs, durationMs: track.durationMs));
          if (!reduceMotion) {
            _scalarTweens[track.property] = _ActiveScalarTween(
              property: track.property,
              from: fromVal,
              to: toVal,
              startElapsedMs: _clockMs,
              delayMs: track.delayMs,
              durationMs: track.durationMs,
              curvePoints: track.curvePoints,
              spring: track.spring,
              initialVelocity:
                  _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
            );
          }
        }
      }
      if (started.isNotEmpty) {
        _schedulePhaseBatch('mount', started, reduceMotion: reduceMotion);
      }
    }
    // 3. Unmount / Hide transition (`phase: 'unmount'`).
    else if (!widget.isVisible && _wasVisible) {
      _wasVisible = false;
      final started = <({int delayMs, int durationMs})>[];
      for (final track in spec.tracks) {
        if (track.stops.isNotEmpty ||
            !(track.animateOnUnmount || track.hasExitTo) ||
            track.isBoundsProperty) {
          continue;
        }
        if (track.property ==
            AnimatedPropertyType.animatedPropertyBackgroundColor) {
          continue;
        }
        if (track.isTranslation && track.exitToFraction) {
          // A size-relative slide: the fraction channel to `exitTo`.
          started.add((delayMs: track.delayMs, durationMs: track.durationMs));
          if (!reduceMotion) {
            _fractionTweens[track.property] = _ActiveScalarTween(
              property: track.property,
              from: _fractionTweens[track.property]?.sampleAt(_clockMs) ?? 0,
              to: track.hasExitTo ? track.exitTo : 0,
              startElapsedMs: _clockMs,
              delayMs: track.delayMs,
              durationMs: track.durationMs,
              curvePoints: track.curvePoints,
              spring: track.spring,
              initialVelocity:
                  _fractionTweens[track.property]?.velocityAt(_clockMs) ?? 0,
            );
          }
          continue;
        }
        final fromVal = _currentDisplayedScalar(track.property);
        final defaultExit =
            (track.property == AnimatedPropertyType.animatedPropertyScale ||
                track.property == AnimatedPropertyType.animatedPropertyScaleX ||
                track.property == AnimatedPropertyType.animatedPropertyScaleY)
            ? 0.95
            : 0.0;
        final toVal = track.hasExitTo ? track.exitTo : defaultExit;
        started.add((delayMs: track.delayMs, durationMs: track.durationMs));
        if (!reduceMotion) {
          _scalarTweens[track.property] = _ActiveScalarTween(
            property: track.property,
            from: fromVal,
            to: toVal,
            startElapsedMs: _clockMs,
            delayMs: track.delayMs,
            durationMs: track.durationMs,
            curvePoints: track.curvePoints,
            spring: track.spring,
            initialVelocity:
                _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
          );
        }
      }
      if (started.isNotEmpty && _lastVisibleChild != null) {
        if (reduceMotion) {
          _exiting = false;
          widget.controller.setNodeExiting(
            widget.node.handle,
            false,
            notifyLayout: false,
          );
          _lastVisibleChild = null;
          _schedulePhaseBatch('unmount', started, reduceMotion: true);
        } else {
          _exiting = true;
          widget.controller.setNodeExiting(
            widget.node.handle,
            true,
            notifyLayout: false,
          );
          _schedulePhaseBatch('unmount', started, reduceMotion: false);
        }
      } else {
        _exiting = false;
        widget.controller.setNodeExiting(
          widget.node.handle,
          false,
          notifyLayout: false,
        );
        _lastVisibleChild = null;
      }
    }
    // 4. Property change transition (`phase: 'change'`) + CSS `transition_duration_ms`.
    else if (widget.isVisible && !isFirstBuild) {
      final started = <({int delayMs, int durationMs})>[];

      void maybeStartScalarChange(
        AnimatedPropertyType prop,
        double prevResting,
        double nextResting,
      ) {
        if ((prevResting - nextResting).abs() <= 1e-6) {
          return;
        }
        _DecodedTrack? matchedTrack;
        for (final t in spec.tracks) {
          if (t.transitionOnChange &&
              (t.property == prop ||
                  (t.property == AnimatedPropertyType.animatedPropertyScale &&
                      (prop == AnimatedPropertyType.animatedPropertyScaleX ||
                          prop ==
                              AnimatedPropertyType.animatedPropertyScaleY)))) {
            matchedTrack = t;
            break;
          }
        }
        if (matchedTrack == null && spec.transitionDurationMs <= 0) {
          return;
        }
        final fromVal = _scalarTweens.containsKey(prop)
            ? _scalarTweens[prop]!.sampleAt(_clockMs)
            : prevResting;
        final delayMs = matchedTrack?.delayMs ?? 0;
        final durationMs =
            matchedTrack?.durationMs ?? spec.transitionDurationMs;
        final curvePoints =
            matchedTrack?.curvePoints ??
            TransitionMath.parseCurve(
              spec.curve.isNotEmpty ? spec.curve : 'ease-in-out',
            );
        if (matchedTrack != null) {
          started.add((delayMs: delayMs, durationMs: durationMs));
        }
        if (!reduceMotion && durationMs > 0) {
          _scalarTweens[prop] = _ActiveScalarTween(
            property: prop,
            from: fromVal,
            to: nextResting,
            startElapsedMs: _clockMs,
            delayMs: delayMs,
            durationMs: durationMs,
            curvePoints: curvePoints,
            spring: matchedTrack?.spring,
            initialVelocity: _scalarTweens[prop]?.velocityAt(_clockMs) ?? 0,
          );
          _ensureTickerRunning();
        }
      }

      maybeStartScalarChange(
        AnimatedPropertyType.animatedPropertyOpacity,
        _prevRestingOpacity,
        curOpacity,
      );
      maybeStartScalarChange(
        AnimatedPropertyType.animatedPropertyTranslationX,
        _prevRestingTx,
        curTx,
      );
      maybeStartScalarChange(
        AnimatedPropertyType.animatedPropertyTranslationY,
        _prevRestingTy,
        curTy,
      );
      maybeStartScalarChange(
        AnimatedPropertyType.animatedPropertyScaleX,
        _prevRestingSx,
        curSx,
      );
      maybeStartScalarChange(
        AnimatedPropertyType.animatedPropertyScaleY,
        _prevRestingSy,
        curSy,
      );
      maybeStartScalarChange(
        AnimatedPropertyType.animatedPropertyRotationDeg,
        _prevRestingRot,
        curRot,
      );

      if (_prevRestingBg != curBg && _prevRestingBg != null && curBg != null) {
        _DecodedTrack? bgTrack;
        for (final t in spec.tracks) {
          if (t.transitionOnChange &&
              t.property ==
                  AnimatedPropertyType.animatedPropertyBackgroundColor) {
            bgTrack = t;
            break;
          }
        }
        if (bgTrack != null || spec.transitionDurationMs > 0) {
          final fromColor =
              _bgColorTween?.sampleAt(_clockMs) ?? _prevRestingBg!;
          final delayMs = bgTrack?.delayMs ?? 0;
          final durationMs = bgTrack?.durationMs ?? spec.transitionDurationMs;
          final curvePoints =
              bgTrack?.curvePoints ?? TransitionMath.parseCurve('ease');
          if (bgTrack != null) {
            started.add((delayMs: delayMs, durationMs: durationMs));
          }
          if (!reduceMotion && durationMs > 0) {
            _bgColorTween = _ActiveColorTween(
              from: fromColor,
              to: curBg,
              startElapsedMs: _clockMs,
              delayMs: delayMs,
              durationMs: durationMs,
              curvePoints: curvePoints,
              spring: bgTrack?.spring,
            );
            _ensureTickerRunning();
          }
        }
      }

      // A text-color change (§17.3) joins the batch; the text animates it.
      final curText = widget.restingTextColor;
      if (_prevRestingText != null &&
          curText != null &&
          _prevRestingText != curText) {
        for (final t in spec.tracks) {
          if (t.transitionOnChange &&
              t.property == AnimatedPropertyType.animatedPropertyTextColor) {
            started.add((delayMs: t.delayMs, durationMs: t.durationMs));
            break;
          }
        }
      }

      if (started.isNotEmpty) {
        _schedulePhaseBatch('change', started, reduceMotion: reduceMotion);
      }
    }

    _prevRestingText = widget.restingTextColor;
    _prevRestingOpacity = curOpacity;
    _prevRestingTx = curTx;
    _prevRestingTy = curTy;
    _prevRestingSx = curSx;
    _prevRestingSy = curSy;
    _prevRestingRot = curRot;
    _prevRestingBg = curBg;

    // 5. Schedule FLIP bounds measurement if any bounds track has `transitionOnChange`.
    if (widget.isVisible &&
        spec.tracks.any((t) => t.transitionOnChange && t.isBoundsProperty)) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _measureFlipBounds());
    }
  }

  void _measureFlipBounds() {
    if (!mounted || !widget.isVisible) {
      return;
    }
    final spec = _lastSpec;
    if (spec == null) {
      return;
    }
    final boxObj = _measureKey.currentContext?.findRenderObject();
    if (boxObj is! RenderBox || !boxObj.hasSize || !boxObj.attached) {
      return;
    }

    var originMode = BoundsOrigin.parent;
    for (final t in spec.tracks) {
      if (t.transitionOnChange &&
          t.isBoundsProperty &&
          t.boundsOrigin == BoundsOrigin.root) {
        originMode = BoundsOrigin.root;
        break;
      }
    }

    RenderBox? ancestorBox;
    if (originMode == BoundsOrigin.root) {
      final rootKey = BoundsRootScope.maybeOf(context);
      final rootObj = rootKey?.currentContext?.findRenderObject();
      if (rootObj is RenderBox && rootObj.attached) {
        ancestorBox = rootObj;
      }
    } else {
      var p = boxObj.parent;
      while (p != null && p is! RenderBox) {
        p = p.parent;
      }
      if (p is RenderBox && p.attached) {
        ancestorBox = p;
      }
    }

    final topLeft = boxObj.localToGlobal(Offset.zero, ancestor: ancestorBox);
    final currentBounds = topLeft & boxObj.size;
    final prevBounds = (_lastMeasuredOrigin == originMode)
        ? _lastMeasuredBounds
        : null;
    _lastMeasuredBounds = currentBounds;
    _lastMeasuredOrigin = originMode;

    if (prevBounds == null) {
      return;
    }

    final reduceMotion = _reduceMotionEnabled();
    final started = <({int delayMs, int durationMs})>[];
    for (final track in spec.tracks) {
      if (!track.transitionOnChange || !track.isBoundsProperty) {
        continue;
      }
      switch (track.property) {
        case AnimatedPropertyType.animatedPropertyBoundsX:
          final dx = prevBounds.left - currentBounds.left;
          if (dx.abs() > 0.5) {
            final curDelta =
                _scalarTweens[track.property]?.sampleAt(_clockMs) ?? 0.0;
            started.add((delayMs: track.delayMs, durationMs: track.durationMs));
            if (!reduceMotion) {
              _scalarTweens[track.property] = _ActiveScalarTween(
                property: track.property,
                from: dx + curDelta,
                to: 0.0,
                startElapsedMs: _clockMs,
                delayMs: track.delayMs,
                durationMs: track.durationMs,
                curvePoints: track.curvePoints,
                spring: track.spring,
                initialVelocity:
                    _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
              );
            }
          }
        case AnimatedPropertyType.animatedPropertyBoundsY:
          final dy = prevBounds.top - currentBounds.top;
          if (dy.abs() > 0.5) {
            final curDelta =
                _scalarTweens[track.property]?.sampleAt(_clockMs) ?? 0.0;
            started.add((delayMs: track.delayMs, durationMs: track.durationMs));
            if (!reduceMotion) {
              _scalarTweens[track.property] = _ActiveScalarTween(
                property: track.property,
                from: dy + curDelta,
                to: 0.0,
                startElapsedMs: _clockMs,
                delayMs: track.delayMs,
                durationMs: track.durationMs,
                curvePoints: track.curvePoints,
                spring: track.spring,
                initialVelocity:
                    _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
              );
            }
          }
        case AnimatedPropertyType.animatedPropertyBoundsWidth:
          if (currentBounds.width > 0.5 &&
              (prevBounds.width - currentBounds.width).abs() > 0.5) {
            final ratio = prevBounds.width / currentBounds.width;
            started.add((delayMs: track.delayMs, durationMs: track.durationMs));
            if (!reduceMotion) {
              _scalarTweens[track.property] = _ActiveScalarTween(
                property: track.property,
                from: ratio,
                to: 1.0,
                startElapsedMs: _clockMs,
                delayMs: track.delayMs,
                durationMs: track.durationMs,
                curvePoints: track.curvePoints,
                spring: track.spring,
                initialVelocity:
                    _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
              );
            }
          }
        case AnimatedPropertyType.animatedPropertyBoundsHeight:
          if (currentBounds.height > 0.5 &&
              (prevBounds.height - currentBounds.height).abs() > 0.5) {
            final ratio = prevBounds.height / currentBounds.height;
            started.add((delayMs: track.delayMs, durationMs: track.durationMs));
            if (!reduceMotion) {
              _scalarTweens[track.property] = _ActiveScalarTween(
                property: track.property,
                from: ratio,
                to: 1.0,
                startElapsedMs: _clockMs,
                delayMs: track.delayMs,
                durationMs: track.durationMs,
                curvePoints: track.curvePoints,
                spring: track.spring,
                initialVelocity:
                    _scalarTweens[track.property]?.velocityAt(_clockMs) ?? 0,
              );
            }
          }
        default:
          break;
      }
    }

    if (started.isNotEmpty) {
      _schedulePhaseBatch('change', started, reduceMotion: reduceMotion);
      if (mounted && !reduceMotion) {
        setState(() {});
      }
    }
  }

  void _schedulePhaseBatch(
    String phase,
    List<({int delayMs, int durationMs})> started, {
    required bool reduceMotion,
  }) {
    final batchMs = TransitionMath.batchEndMs(started);
    if (reduceMotion || batchMs <= 0) {
      _pendingTransitionPhase = null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) {
          _dispatchLifecycleTrigger(
            const <String>{'onTransitionComplete', 'onTransitionEnd'},
            event: <String, Object?>{'phase': phase},
          );
        }
      });
      return;
    }
    final candidateTarget = _clockMs + batchMs;
    if (_pendingTransitionPhase == phase &&
        _pendingBatchTargetMs > candidateTarget) {
      // Extend existing batch if needed.
    } else {
      _pendingTransitionPhase = phase;
      _pendingBatchTargetMs = candidateTarget;
    }
    _ensureTickerRunning();
  }

  bool _hasKeyframeTracks(_DecodedAnimationSpec spec) {
    return spec.tracks.any(
      (t) =>
          t.stops.length >= 2 &&
          !TransitionMath.isTransitionTrack(
            animateOnMount: t.animateOnMount,
            animateOnUnmount: t.animateOnUnmount,
            transitionOnChange: t.transitionOnChange,
            hasEnterFrom: t.hasEnterFrom,
            hasExitTo: t.hasExitTo,
          ),
    );
  }

  int _effectiveRepeatIterations(_DecodedAnimationSpec spec) {
    return switch (spec.repeatMode) {
      AnimationRepeatMode.infinite => -1,
      AnimationRepeatMode.count => math.max(1, spec.repeatCount),
      AnimationRepeatMode.once || AnimationRepeatMode.unspecified =>
        spec.repeatCount > 1 ? spec.repeatCount : 1,
    };
  }

  bool _isKeyframeFinished(_DecodedAnimationSpec spec, int elapsedMs) {
    final iterations = _effectiveRepeatIterations(spec);
    if (iterations < 0) {
      return false;
    }
    var maxTrackTotal = 0;
    for (final track in spec.tracks) {
      if (track.stops.length < 2) {
        continue;
      }
      final total =
          math.max(0, track.delayMs) +
          math.max(1, track.durationMs) * iterations;
      if (total > maxTrackTotal) {
        maxTrackTotal = total;
      }
    }
    return elapsedMs >= maxTrackTotal;
  }

  double _keyframeTrackProgress(
    _DecodedAnimationSpec spec,
    _DecodedTrack track,
    int elapsedMs,
  ) {
    if (_reduceMotionEnabled()) {
      return (spec.direction == AnimationDirection.reverse ||
              spec.direction == AnimationDirection.alternateReverse)
          ? 0.0
          : 1.0;
    }
    final afterDelay = elapsedMs - math.max(0, track.delayMs);
    if (afterDelay <= 0) {
      return (spec.direction == AnimationDirection.reverse ||
              spec.direction == AnimationDirection.alternateReverse)
          ? 1.0
          : 0.0;
    }
    final dur = math.max(1, track.durationMs);
    final iterations = _effectiveRepeatIterations(spec);
    int cycle;
    double rawT;
    if (iterations > 0 && afterDelay >= dur * iterations) {
      cycle = iterations - 1;
      rawT = 1.0;
    } else {
      cycle = afterDelay ~/ dur;
      rawT = (afterDelay % dur) / dur;
    }
    final reversed = switch (spec.direction) {
      AnimationDirection.normal => false,
      AnimationDirection.reverse => true,
      AnimationDirection.alternate => cycle.isOdd,
      AnimationDirection.alternateReverse => cycle.isEven,
    };
    final directed = reversed ? (1.0 - rawT) : rawT;
    return TransitionMath.sampleCurve(track.curvePoints, directed);
  }

  static double? _sampleScalarStops(List<_DecodedStop> stops, double p) {
    if (stops.isEmpty) {
      return null;
    }
    if (p <= stops.first.offset) {
      return stops.first.floatValue;
    }
    if (p >= stops.last.offset) {
      return stops.last.floatValue;
    }
    for (var i = 0; i < stops.length - 1; i++) {
      final a = stops[i];
      final b = stops[i + 1];
      if (p >= a.offset && p <= b.offset) {
        final av = a.floatValue;
        final bv = b.floatValue;
        if (av == null || bv == null) {
          return bv ?? av;
        }
        final span = b.offset - a.offset;
        final local = span > 1e-6 ? (p - a.offset) / span : 1.0;
        return av + (bv - av) * local;
      }
    }
    return stops.last.floatValue;
  }

  static Color? _sampleColorStops(List<_DecodedStop> stops, double p) {
    if (stops.isEmpty) {
      return null;
    }
    if (p <= stops.first.offset) {
      return stops.first.colorValue;
    }
    if (p >= stops.last.offset) {
      return stops.last.colorValue;
    }
    for (var i = 0; i < stops.length - 1; i++) {
      final a = stops[i];
      final b = stops[i + 1];
      if (p >= a.offset && p <= b.offset) {
        final ac = a.colorValue;
        final bc = b.colorValue;
        if (ac == null || bc == null) {
          return bc ?? ac;
        }
        final span = b.offset - a.offset;
        final local = span > 1e-6 ? (p - a.offset) / span : 1.0;
        return Color.lerp(ac, bc, local);
      }
    }
    return stops.last.colorValue;
  }

  void _dispatchLifecycleTrigger(
    Set<String> triggers, {
    Map<String, Object?>? event,
  }) {
    if (!mounted || widget.controller.isDisposed) {
      return;
    }
    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = widget.node;
    if (vp == 0 || !tree.isValid(node)) {
      return;
    }
    final count = node.actionsCount(vp);
    if (count <= 0) {
      return;
    }
    for (var i = 0; i < count; i++) {
      if (!triggers.contains(node.actionsTrigger(vp, i))) {
        continue;
      }
      final bytes = tree.actionBytes(node, i);
      if (bytes == null || bytes.isEmpty) {
        continue;
      }
      final action = ClientAction.fromProtoBytes(bytes);
      if (action != null) {
        unawaited(
          widget.controller.actionDispatcher.dispatchAction(
            action,
            nodeKey: widget.slotKey,
            context: context,
            event: event,
            userGesture: false,
          ),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final activeChild = widget.isVisible
        ? widget.child
        : (_exiting ? _lastVisibleChild : null);
    if (activeChild == null) {
      return const SizedBox.shrink();
    }

    final spec = _lastSpec;
    var effOpacity = widget.restingOpacity;
    final tf = widget.restingTransform;
    var effTx = tf?.translateXDp ?? 0.0;
    final effTxPct = tf?.translateXPercent ?? 0.0;
    var effTy = tf?.translateYDp ?? 0.0;
    final effTyPct = tf?.translateYPercent ?? 0.0;
    var effSx = tf?.scaleX ?? 1.0;
    var effSy = tf?.scaleY ?? 1.0;
    var effRot = tf?.rotateDeg ?? 0.0;
    final effSkewX = tf?.skewXDeg ?? 0.0;
    final effSkewY = tf?.skewYDeg ?? 0.0;
    final originAlign = tf?.originAlignment ?? Alignment.center;
    final originOffset = tf?.originOffset ?? Offset.zero;
    Color? animatedBgOverlay;

    // Apply active `@keyframes` values.
    if (spec != null && _keyframeActive && _hasKeyframeTracks(spec)) {
      final elapsed = _clockMs - _keyframeStartMs;
      for (final track in spec.tracks) {
        if (track.stops.length < 2) {
          continue;
        }
        final p = _keyframeTrackProgress(spec, track, elapsed);
        if (track.property ==
            AnimatedPropertyType.animatedPropertyBackgroundColor) {
          animatedBgOverlay = _sampleColorStops(track.stops, p);
          continue;
        }
        final v = _sampleScalarStops(track.stops, p);
        if (v == null) {
          continue;
        }
        switch (track.property) {
          case AnimatedPropertyType.animatedPropertyOpacity:
            effOpacity = v.clamp(0.0, 1.0);
          case AnimatedPropertyType.animatedPropertyTranslationX:
            effTx = v;
          case AnimatedPropertyType.animatedPropertyTranslationY:
            effTy = v;
          case AnimatedPropertyType.animatedPropertyScale:
            effSx = v;
            effSy = v;
          case AnimatedPropertyType.animatedPropertyScaleX:
            effSx = v;
          case AnimatedPropertyType.animatedPropertyScaleY:
            effSy = v;
          case AnimatedPropertyType.animatedPropertyRotationDeg:
            effRot = v;
          default:
            break;
        }
      }
    }

    // Apply active transition / state-trigger scalar tweens.
    for (final entry in _scalarTweens.entries) {
      final v = entry.value.sampleAt(_clockMs);
      switch (entry.key) {
        case AnimatedPropertyType.animatedPropertyOpacity:
          effOpacity = v.clamp(0.0, 1.0);
        case AnimatedPropertyType.animatedPropertyTranslationX:
          effTx = v;
        case AnimatedPropertyType.animatedPropertyTranslationY:
          effTy = v;
        case AnimatedPropertyType.animatedPropertyScale:
          effSx = v;
          effSy = v;
        case AnimatedPropertyType.animatedPropertyScaleX:
          effSx = v;
        case AnimatedPropertyType.animatedPropertyScaleY:
          effSy = v;
        case AnimatedPropertyType.animatedPropertyRotationDeg:
          effRot = v;
        default:
          break;
      }
    }

    if (_bgColorTween != null) {
      animatedBgOverlay = _bgColorTween!.sampleAt(_clockMs);
    }

    final flipDx =
        _scalarTweens[AnimatedPropertyType.animatedPropertyBoundsX]?.sampleAt(
          _clockMs,
        ) ??
        0.0;
    final flipDy =
        _scalarTweens[AnimatedPropertyType.animatedPropertyBoundsY]?.sampleAt(
          _clockMs,
        ) ??
        0.0;
    final flipSx =
        _scalarTweens[AnimatedPropertyType.animatedPropertyBoundsWidth]
            ?.sampleAt(_clockMs) ??
        1.0;
    final flipSy =
        _scalarTweens[AnimatedPropertyType.animatedPropertyBoundsHeight]
            ?.sampleAt(_clockMs) ??
        1.0;

    var current = activeChild;
    final baseDec = widget.restingDecoration;
    if (baseDec != null) {
      current = DecoratedBox(
        decoration: animatedBgOverlay != null
            ? baseDec.copyWith(color: animatedBgOverlay)
            : baseDec,
        child: current,
      );
    } else if (animatedBgOverlay != null) {
      current = DecoratedBox(
        decoration: BoxDecoration(
          color: animatedBgOverlay,
          borderRadius: widget.borderRadius,
        ),
        child: current,
      );
    }

    if (effOpacity < 1.0) {
      current = Opacity(opacity: effOpacity.clamp(0.0, 1.0), child: current);
    }

    final resolvedTf = ResolvedTransform(
      translateXDp: effTx,
      translateXPercent: effTxPct,
      translateYDp: effTy,
      translateYPercent: effTyPct,
      scaleX: effSx,
      scaleY: effSy,
      rotateDeg: effRot,
      skewXDeg: effSkewX,
      skewYDeg: effSkewY,
      originAlignment: originAlign,
      originOffset: originOffset,
    );
    if (!resolvedTf.isIdentity) {
      if (resolvedTf.hasPercentTranslation) {
        final inner = current;
        current = LayoutBuilder(
          builder: (_, constraints) => Transform(
            transform: resolvedTf.toMatrix4(
              Size(
                constraints.hasBoundedWidth ? constraints.maxWidth : 0.0,
                constraints.hasBoundedHeight ? constraints.maxHeight : 0.0,
              ),
            ),
            alignment: resolvedTf.originAlignment,
            origin: resolvedTf.originOffset,
            child: inner,
          ),
        );
      } else {
        current = Transform(
          transform: resolvedTf.toMatrix4(),
          alignment: resolvedTf.originAlignment,
          origin: resolvedTf.originOffset,
          child: current,
        );
      }
    }

    if (flipDx != 0.0 || flipDy != 0.0 || flipSx != 1.0 || flipSy != 1.0) {
      final flipMat = Matrix4.translationValues(flipDx, flipDy, 0.0)
        ..multiply(Matrix4.diagonal3Values(flipSx, flipSy, 1.0));
      current = Transform(
        transform: flipMat,
        alignment: Alignment.topLeft,
        child: current,
      );
    }

    // Size-relative slides (§17.3) move by fractions of the node's own size;
    // wrapped whenever the node has one, so the widget tree stays stable.
    if (spec?.tracks.any(
          (t) => t.isTranslation && (t.enterFromFraction || t.exitToFraction),
        ) ??
        false) {
      current = FractionalTranslation(
        translation: Offset(
          _fractionTweens[AnimatedPropertyType.animatedPropertyTranslationX]
                  ?.sampleAt(_clockMs) ??
              0.0,
          _fractionTweens[AnimatedPropertyType.animatedPropertyTranslationY]
                  ?.sampleAt(_clockMs) ??
              0.0,
        ),
        child: current,
      );
    }

    if (_exiting) {
      current = IgnorePointer(child: ExcludeSemantics(child: current));
    }

    return KeyedSubtree(key: _measureKey, child: current);
  }
}

/// The resolved timing of a node's text-color transition track
/// (`ANIMATED_PROPERTY_TEXT_COLOR`, STATE_SEMANTICS.md §17.3).
final class TextColorTiming {
  const TextColorTiming({
    required this.durationMs,
    required this.delayMs,
    required this.curvePoints,
    this.spring,
  });

  final int durationMs;
  final int delayMs;
  final List<double> curvePoints;
  final SpringParams? spring;
}

/// The timing of the text-color transition that animates the color [node]
/// draws: its own track, or that of the ancestor it inherits its color from
/// (CSS `color` inheritance). `null` when none.
TextColorTiming? resolveTextColorTiming(UpbNode node, int vp) {
  if (vp == 0) {
    return null;
  }
  final source = c_upb_tree_text_color_transition_source(vp, node.handle);
  return source < 0 ? null : _ownTextColorTiming(UpbNode(source), vp);
}

/// The timing of [node]'s own text-color transition track, or `null`.
TextColorTiming? _ownTextColorTiming(UpbNode node, int vp) {
  final count = node.animationTracksCount(vp);
  for (var i = 0; i < count; i++) {
    if (node.animationTracksProperty(vp, i) !=
        AnimatedPropertyType.animatedPropertyTextColor.wireValue) {
      continue;
    }
    // Colors are change transitions only (§17.3).
    if (!node.animationTracksTransitionOnChange(vp, i)) {
      continue;
    }
    final timing = TransitionMath.resolveTiming(
      trackDurationMs: node.animationTracksDurationMs(vp, i),
      trackDelayMs: node.animationTracksDelayMs(vp, i),
      trackCurve: node.animationTracksCurve(vp, i),
      animationDurationMs: node.animationDurationMs(vp),
      animationDelayMs: node.animationDelayMs(vp),
      animationCurve: node.animationCurve(vp),
      transitionDurationMs: node.layoutStyleTransitionDurationMs(vp),
    );
    final apple = SpringMath.isApple(defaultTargetPlatform);
    final ownTiming =
        node.animationTracksDurationMs(vp, i) > 0 ||
        node.animationTracksCurve(vp, i).isNotEmpty;
    // Colors default to the effects spring (§30), like opacity.
    final spring =
        SpringMath.resolve(
          preset: node.animationTracksSpringPreset(vp, i),
          stiffness: node.hasAnimationTracksSpringStiffness(vp, i)
              ? node.animationTracksSpringStiffness(vp, i)
              : null,
          dampingRatio: node.hasAnimationTracksSpringDampingRatio(vp, i)
              ? node.animationTracksSpringDampingRatio(vp, i)
              : null,
          mass: node.hasAnimationTracksSpringMass(vp, i)
              ? node.animationTracksSpringMass(vp, i)
              : null,
          restThreshold: node.hasAnimationTracksSpringRestThreshold(vp, i)
              ? node.animationTracksSpringRestThreshold(vp, i)
              : null,
          effectsProperty: true,
          apple: apple,
        ) ??
        (ownTiming
            ? null
            : SpringMath.resolve(
                preset: node.animationSpringPreset(vp),
                stiffness: node.hasAnimationSpringStiffness(vp)
                    ? node.animationSpringStiffness(vp)
                    : null,
                dampingRatio: node.hasAnimationSpringDampingRatio(vp)
                    ? node.animationSpringDampingRatio(vp)
                    : null,
                mass: node.hasAnimationSpringMass(vp)
                    ? node.animationSpringMass(vp)
                    : null,
                restThreshold: node.hasAnimationSpringRestThreshold(vp)
                    ? node.animationSpringRestThreshold(vp)
                    : null,
                effectsProperty: true,
                apple: apple,
              ));
    return TextColorTiming(
      durationMs: spring != null
          ? SpringMath.settleMs(spring)
          : timing.durationMs,
      delayMs: timing.delayMs,
      curvePoints: TransitionMath.parseCurve(timing.curve),
      spring: spring,
    );
  }
  return null;
}

/// [span] with every run drawn in [base] (or inheriting it) drawn in [color]
/// instead. Recognizers and other run fields are kept.
InlineSpan recolorTextSpan(InlineSpan span, Color base, Color color) {
  if (span is! TextSpan) {
    return span;
  }
  final style = span.style;
  final restyled = style == null
      ? null
      : (style.color == null || style.color == base)
      ? style.copyWith(color: color)
      : style;
  return TextSpan(
    text: span.text,
    style: restyled,
    recognizer: span.recognizer,
    mouseCursor: span.mouseCursor,
    onEnter: span.onEnter,
    onExit: span.onExit,
    semanticsLabel: span.semanticsLabel,
    locale: span.locale,
    spellOut: span.spellOut,
    children: span.children
        ?.map((c) => recolorTextSpan(c, base, color))
        .toList(),
  );
}

/// Animates a text's color changes on its text-color transition track
/// (§17.3): [builder] draws the text in the presented color, which starts at
/// [target] and, when [target] changes, moves to it with [timing]. Reduced
/// motion (§17.6) jumps.
class TextColorTransition extends StatefulWidget {
  const TextColorTransition({
    super.key,
    required this.target,
    required this.timing,
    required this.builder,
    this.reduceMotion,
  });

  final Color target;
  final TextColorTiming timing;
  final Widget Function(Color color) builder;

  /// Whether the runtime's `sys.reduce_motion` asks for no motion (§17.6), on
  /// top of the platform's setting.
  final bool Function()? reduceMotion;

  @override
  State<TextColorTransition> createState() => _TextColorTransitionState();
}

class _TextColorTransitionState extends State<TextColorTransition>
    with SingleTickerProviderStateMixin {
  Ticker? _ticker;
  _ActiveColorTween? _tween;
  int _clockMs = 0;

  void _onTick(Duration elapsed) {
    final tween = _tween;
    if (tween == null) {
      _ticker?.stop();
      return;
    }
    setState(() => _clockMs = elapsed.inMilliseconds);
    if (tween.isFinishedAt(_clockMs)) {
      _tween = null;
      _ticker?.stop();
    }
  }

  @override
  void didUpdateWidget(TextColorTransition old) {
    super.didUpdateWidget(old);
    if (old.target == widget.target) {
      return;
    }
    final reduceMotion =
        (widget.reduceMotion?.call() ?? false) ||
        (MediaQuery.maybeDisableAnimationsOf(context) ?? false);
    final from = _tween?.sampleAt(_clockMs) ?? old.target;
    _ticker?.stop();
    _clockMs = 0;
    if (reduceMotion || widget.timing.durationMs <= 0) {
      _tween = null;
      return;
    }
    _tween = _ActiveColorTween(
      from: from,
      to: widget.target,
      startElapsedMs: 0,
      delayMs: widget.timing.delayMs,
      durationMs: widget.timing.durationMs,
      curvePoints: widget.timing.curvePoints,
      spring: widget.timing.spring,
    );
    (_ticker ??= createTicker(_onTick)).start();
  }

  @override
  void dispose() {
    _ticker?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      widget.builder(_tween?.sampleAt(_clockMs) ?? widget.target);
}
