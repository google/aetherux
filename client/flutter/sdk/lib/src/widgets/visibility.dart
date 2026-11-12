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
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../protocol/client_protocol.dart';
import 'node_style.dart';
import 'transitions.dart';

/// Trigger names handled by viewport intersection observation (`STATE_SEMANTICS.md` §11 & §15).
const Set<String> kAetherVisibilityTriggers = <String>{
  'onVisible',
  'onHidden',
  'onVisibilityChange',
  'onDwellCancel',
  'onActive',
  'onInactive',
  'onAppear',
  'onDisappear',
  'onIntersect',
  'onViewportEnter',
  'onViewportExit',
  'visible',
  'intersect',
};

/// Returns whether [action] declares an intersection visibility trigger.
bool isAetherVisibilityAction(ClientAction action) =>
    kAetherVisibilityTriggers.contains(action.trigger);

/// Hysteresis threshold pair matching `core/src/visibility.rs::Thresholds`.
@immutable
final class VisibilityThresholds {
  /// Builds clamped `[0.0, 1.0]` entry and hysteresis exit thresholds.
  factory VisibilityThresholds(double enter, [double? exit]) {
    final cleanEnter = enter.isFinite ? enter.clamp(0.0, 1.0) : 0.0;
    final cleanExit = (exit != null && exit.isFinite)
        ? math.min(cleanEnter, exit.clamp(0.0, 1.0))
        : cleanEnter;
    return VisibilityThresholds._(enter: cleanEnter, exit: cleanExit);
  }

  const VisibilityThresholds._({required this.enter, required this.exit});

  /// Entry threshold (`0.0` means any strictly positive pixel `ratio > 0.0`).
  final double enter;

  /// Hysteresis exit threshold (`<= enter`; `0.0` means leaving at `ratio <= 0.0`).
  final double exit;
}

/// Direction of an entered-state crossing (`core/src/visibility.rs::Crossing`).
enum VisibilityCrossing {
  /// `INCREASE`: node entered (`onVisible` by default).
  enter,

  /// `DECREASE`: node left (`onHidden` by default).
  exit,
}

/// Pure hysteresis crossing function matching `core/src/visibility.rs::crossing`
/// (`CROSSING_VECTORS`).
VisibilityCrossing? aetherVisibilityCrossing({
  required bool entered,
  required double ratio,
  required VisibilityThresholds thresholds,
}) {
  final clamped = ratio.isFinite ? ratio.clamp(0.0, 1.0) : 0.0;
  if (!entered) {
    final enters = thresholds.enter <= 0.0
        ? clamped > 0.0
        : clamped >= thresholds.enter;
    return enters ? VisibilityCrossing.enter : null;
  }
  final exits = thresholds.exit <= 0.0
      ? clamped <= 0.0
      : clamped < thresholds.exit;
  return exits ? VisibilityCrossing.exit : null;
}

/// Candidate measurement for mutually exclusive visibility-group election
/// (`core/src/visibility.rs::GroupCandidate`, `STATE_SEMANTICS.md` §15).
@immutable
final class GroupCandidate {
  /// Creates a candidate measurement in viewport/window coordinates.
  const GroupCandidate({
    required this.id,
    required this.visible,
    required this.area,
    required this.enter,
    required this.exit,
  });

  /// Stable candidate identifier.
  final int id;

  /// Visible rectangle `(left, top, right, bottom)` in window coordinates.
  final (double, double, double, double) visible;

  /// Unclipped total area of the candidate's box.
  final double area;

  /// Entry threshold in `[0.0, 1.0]`.
  final double enter;

  /// Hysteresis exit threshold in `[0.0, enter]`.
  final double exit;

  /// Visible rectangle after clipping above [occlusionTop].
  (double, double, double, double) effectiveRect(double occlusionTop) {
    final (l, t, r, b) = visible;
    return (l, math.max(t, occlusionTop), r, b);
  }

  /// Effective visible ratio after clipping above [occlusionTop].
  double effectiveRatio(double occlusionTop) {
    final (l, t, r, b) = effectiveRect(occlusionTop);
    if (area <= 0.0) {
      return (b >= t && r >= l) ? 1.0 : 0.0;
    }
    return ((math.max(0.0, r - l) * math.max(0.0, b - t)) / area).clamp(
      0.0,
      1.0,
    );
  }
}

/// Default prominence comparator (`core/src/visibility.rs::more_prominent`):
/// topmost effective visible rect wins; ties break leading-most (leftmost in
/// LTR, rightmost in RTL).
bool aetherMoreProminent(
  GroupCandidate a,
  GroupCandidate b,
  double occlusionTop, {
  required bool isRtl,
}) {
  final (al, at, ar, _) = a.effectiveRect(occlusionTop);
  final (bl, bt, br, _) = b.effectiveRect(occlusionTop);
  if (at != bt) {
    return at < bt;
  }
  return isRtl ? ar > br : al < bl;
}

/// Reference visibility-group election (`core/src/visibility.rs::elect`,
/// `group_election_vectors`).
int? aetherElectGroup({
  required List<GroupCandidate> candidates,
  required int? current,
  required double occlusionTop,
  required bool isRtl,
  bool Function(GroupCandidate a, GroupCandidate b)? comparator,
}) {
  bool isProminent(GroupCandidate a, GroupCandidate b) => comparator != null
      ? comparator(a, b)
      : aetherMoreProminent(a, b, occlusionTop, isRtl: isRtl);

  bool eligible(GroupCandidate c) {
    final ratio = c.effectiveRatio(occlusionTop);
    return c.enter <= 0.0 ? ratio > 0.0 : ratio >= c.enter;
  }

  GroupCandidate? best;
  for (final c in candidates) {
    if (!eligible(c)) {
      continue;
    }
    if (best == null || isProminent(c, best)) {
      best = c;
    }
  }

  if (current != null) {
    GroupCandidate? cur;
    for (final c in candidates) {
      if (c.id == current) {
        cur = c;
        break;
      }
    }
    if (cur != null) {
      final ratio = cur.effectiveRatio(occlusionTop);
      final exits = cur.exit <= 0.0 ? ratio <= 0.0 : ratio < cur.exit;
      final shifts =
          !exits && best != null && best.id != cur.id && isProminent(best, cur);
      if (!exits && !shifts) {
        return cur.id;
      }
    }
  }
  return best?.id;
}

/// Pure state machine tracking intersection thresholds, hysteresis exit ratios,
/// direction filters, dwell timers, `onDwellCancel`, and `once` / `onceKey`
/// guards for a single [ClientAction].
final class VisibilityTracker {
  /// Creates an intersection visibility tracker for [action].
  VisibilityTracker({
    required this.action,
    required this.onFire,
    this.resolveOnceKey,
  }) : thresholds = VisibilityThresholds(
         action.intersectionRatio,
         action.intersectionExitRatio,
       );

  /// Action whose `intersectionRatio`, `intersectionDirection`, `dwellMs`,
  /// `intersectionExitRatio`, and `trigger` govern firing.
  final ClientAction action;

  /// Clamped hysteresis thresholds for [action].
  final VisibilityThresholds thresholds;

  /// Callback invoked with the `$event` map (`visibleRatio`, `direction`,
  /// `intersectionRatio`, `isIntersecting`).
  final void Function(Map<String, Object?> event) onFire;

  /// Optional evaluator for `action.onceKey` (`ClientExpr`).
  final String Function(ClientExpr expr)? resolveOnceKey;

  bool _entered = false;
  double _lastFraction = 0.0;
  bool _firedOnce = false;
  final Set<String> _firedOnceKeys = <String>{};
  Timer? _dwellTimer;
  double _pendingDwellFraction = 0.0;

  /// Entry threshold in `[0.0, 1.0]`.
  double get entryThreshold => thresholds.enter;

  /// Hysteresis exit threshold in `[0.0, entryThreshold]`.
  double get exitThreshold => thresholds.exit;

  bool get _isDwellCancelTrigger => action.trigger == 'onDwellCancel';

  bool get _firesOnEnter {
    if (_isDwellCancelTrigger) {
      return false;
    }
    switch (action.trigger) {
      case 'onHidden':
      case 'onDisappear':
      case 'onViewportExit':
      case 'onInactive':
        return false;
      case 'onVisibilityChange':
        return action.intersectionDirection != 2;
      default:
        return action.intersectionDirection != 2;
    }
  }

  bool get _firesOnExit {
    if (_isDwellCancelTrigger) {
      return false;
    }
    switch (action.trigger) {
      case 'onHidden':
      case 'onDisappear':
      case 'onViewportExit':
      case 'onInactive':
        return true;
      case 'onVisibilityChange':
        return action.intersectionDirection != 1;
      default:
        return action.intersectionDirection == 2 ||
            (action.intersectionDirection == 0 &&
                action.intersectionExitRatio != null);
    }
  }

  bool _canPassOnceGuard() {
    final keyExpr = action.onceKey;
    if (keyExpr != null && resolveOnceKey != null) {
      final resolved = resolveOnceKey!(keyExpr);
      if (resolved.isNotEmpty && _firedOnceKeys.contains(resolved)) {
        return false;
      }
    }
    if (action.once && _firedOnce) {
      return false;
    }
    return true;
  }

  void _recordOnceFired() {
    if (action.once) {
      _firedOnce = true;
    }
    final keyExpr = action.onceKey;
    if (keyExpr != null && resolveOnceKey != null) {
      final resolved = resolveOnceKey!(keyExpr);
      if (resolved.isNotEmpty) {
        _firedOnceKeys.add(resolved);
      }
    }
  }

  Map<String, Object?> _buildEvent(double ratio, {required bool isEnter}) =>
      <String, Object?>{
        'visibleRatio': ratio,
        'direction': isEnter ? 'increase' : 'decrease',
        'intersectionRatio': ratio,
        'isIntersecting': isEnter,
      };

  /// Feeds the latest visible [fraction] (`[0.0, 1.0]`) into the state machine.
  void onFraction(double fraction) {
    final clamped = fraction.isFinite ? fraction.clamp(0.0, 1.0) : 0.0;
    final crossing = aetherVisibilityCrossing(
      entered: _entered,
      ratio: clamped,
      thresholds: thresholds,
    );
    _lastFraction = clamped;

    if (crossing == VisibilityCrossing.exit) {
      _entered = false;
      final hadPendingDwell = _dwellTimer != null;
      _dwellTimer?.cancel();
      _dwellTimer = null;
      if (hadPendingDwell) {
        if (_isDwellCancelTrigger && _canPassOnceGuard()) {
          _recordOnceFired();
          onFire(_buildEvent(clamped, isEnter: false));
        }
        return;
      }
      if (_firesOnExit && _canPassOnceGuard()) {
        _recordOnceFired();
        onFire(_buildEvent(clamped, isEnter: false));
      }
      return;
    }

    if (_entered && _dwellTimer != null) {
      _pendingDwellFraction = clamped;
    }

    if (crossing == VisibilityCrossing.enter) {
      _entered = true;
      final dwell = action.dwellMs;
      if (_isDwellCancelTrigger) {
        if (dwell > 0) {
          _dwellTimer?.cancel();
          _dwellTimer = Timer(Duration(milliseconds: dwell), () {
            _dwellTimer = null;
          });
        }
        return;
      }
      if (!_firesOnEnter || !_canPassOnceGuard()) {
        return;
      }
      if (dwell > 0) {
        _dwellTimer?.cancel();
        _pendingDwellFraction = clamped;
        _dwellTimer = Timer(Duration(milliseconds: dwell), () {
          _dwellTimer = null;
          if (!_entered || !_canPassOnceGuard()) {
            return;
          }
          _recordOnceFired();
          onFire(_buildEvent(_pendingDwellFraction, isEnter: true));
        });
      } else {
        _recordOnceFired();
        onFire(_buildEvent(clamped, isEnter: true));
      }
    }
  }

  /// Latest reported intersection fraction in `[0.0, 1.0]`.
  double get lastFraction => _lastFraction;

  /// Cancels any pending dwell timer.
  void dispose() {
    _dwellTimer?.cancel();
    _dwellTimer = null;
  }
}

final class _VisibilityGroupMember {
  _VisibilityGroupMember({
    required this.numericId,
    required this.memberId,
    required this.nodeId,
    required this.thresholds,
    required this.dwellMs,
    required this.onActivate,
    required this.onDeactivate,
  });

  final int numericId;
  final String memberId;
  final String nodeId;
  final VisibilityThresholds thresholds;
  final int dwellMs;
  void Function(double fraction) onActivate;
  void Function(double fraction) onDeactivate;
  (double, double, double, double) visible = (0.0, 0.0, 0.0, 0.0);
  double area = 0.0;
  bool hasMeasured = false;
  Timer? dwellTimer;
  bool activatedAfterDwell = false;

  GroupCandidate toCandidate() => GroupCandidate(
    id: numericId,
    visible: visible,
    area: area,
    enter: thresholds.enter,
    exit: thresholds.exit,
  );
}

final class _VisibilityGroupBucket {
  final Map<String, _VisibilityGroupMember> members =
      <String, _VisibilityGroupMember>{};
  int? activeNumericId;
  String? activeMemberId;
  bool enabled = true;
  bool isRtl = false;
  bool Function(GroupCandidate a, GroupCandidate b)? comparator;
  Timer? debounceTimer;
}

/// Arbitrates mutually exclusive `Action.visibility_group` memberships
/// (`STATE_SEMANTICS.md` §15, matching `core/src/visibility.rs::elect`).
final class VisibilityGroups {
  final Map<String, _VisibilityGroupBucket> _groups =
      <String, _VisibilityGroupBucket>{};
  int _nextId = 1;
  double _occlusionTop = 0.0;

  /// Sets top bar occlusion in logical pixels (`§15` effective visibility).
  void setOcclusion({double top = 0.0}) {
    final clean = top.isFinite && top > 0.0 ? top : 0.0;
    if (_occlusionTop == clean) {
      return;
    }
    _occlusionTop = clean;
    flushAll();
  }

  /// Enables or pauses arbitration on [group]. Disabling deactivates any
  /// currently active winner immediately.
  void setGroupEnabled(String group, {required bool enabled}) {
    final bucket = _groups.putIfAbsent(group, _VisibilityGroupBucket.new);
    if (bucket.enabled == enabled) {
      return;
    }
    bucket.enabled = enabled;
    bucket.debounceTimer?.cancel();
    bucket.debounceTimer = null;
    _arbitrate(bucket);
  }

  /// Overrides the prominence comparator for [group] (`null` restores default
  /// topmost-then-leading ordering).
  void setComparator(
    String group,
    bool Function(GroupCandidate a, GroupCandidate b)? comparator,
  ) {
    final bucket = _groups.putIfAbsent(group, _VisibilityGroupBucket.new);
    bucket.comparator = comparator;
    flushAll();
  }

  /// Returns the currently active `nodeId` (or `memberId`) in [group], if any.
  String? activeNode(String group) {
    final bucket = _groups[group];
    if (bucket == null || bucket.activeMemberId == null) {
      return null;
    }
    return bucket.members[bucket.activeMemberId!]?.nodeId;
  }

  /// Registers or updates [memberId] in [group] (`""` is the default group per
  /// `STATE_SEMANTICS.md` §15).
  void registerMember({
    required String group,
    required String memberId,
    String? nodeId,
    required double threshold,
    double? exitThreshold,
    int dwellMs = 0,
    required void Function(double fraction) onActivate,
    required void Function(double fraction) onDeactivate,
  }) {
    final bucket = _groups.putIfAbsent(group, _VisibilityGroupBucket.new);
    final thresholds = VisibilityThresholds(threshold, exitThreshold);
    final existing = bucket.members[memberId];
    if (existing != null) {
      existing
        ..onActivate = onActivate
        ..onDeactivate = onDeactivate;
      return;
    }
    bucket.members[memberId] = _VisibilityGroupMember(
      numericId: _nextId++,
      memberId: memberId,
      nodeId: nodeId ?? memberId,
      thresholds: thresholds,
      dwellMs: dwellMs > 0 ? dwellMs : 0,
      onActivate: onActivate,
      onDeactivate: onDeactivate,
    );
  }

  /// Updates [memberId]'s visible window rectangle and box [area] in [group].
  void updateCandidate(
    String group,
    String memberId, {
    required (double, double, double, double) visibleRect,
    required double area,
    bool isRtl = false,
    bool immediate = false,
  }) {
    final bucket = _groups[group];
    if (bucket == null) {
      return;
    }
    final member = bucket.members[memberId];
    if (member == null) {
      return;
    }
    bucket.isRtl = isRtl;
    member
      ..visible = visibleRect
      ..area = area
      ..hasMeasured = true;
    if (immediate) {
      bucket.debounceTimer?.cancel();
      bucket.debounceTimer = null;
      _arbitrate(bucket);
    } else {
      bucket.debounceTimer ??= Timer(const Duration(milliseconds: 16), () {
        bucket.debounceTimer = null;
        _arbitrate(bucket);
      });
    }
  }

  /// Convenience updater synthesizing a `100x100` box at `(0, order * 120)` for
  /// unit tests passing scalar [fraction] directly.
  void updateFraction(
    String group,
    String memberId,
    double fraction, {
    bool immediate = false,
  }) {
    final bucket = _groups[group];
    final member = bucket?.members[memberId];
    if (member == null) {
      return;
    }
    final clamped = fraction.isFinite ? fraction.clamp(0.0, 1.0) : 0.0;
    final top = member.numericId * 120.0;
    updateCandidate(
      group,
      memberId,
      visibleRect: (0.0, top, 100.0, top + 100.0 * clamped),
      area: 10000.0,
      immediate: immediate,
    );
  }

  /// Removes [memberId] from [group], immediately re-arbitrating if it held the slot.
  void unregisterMember(String group, String memberId) {
    final bucket = _groups[group];
    if (bucket == null) {
      return;
    }
    final removed = bucket.members.remove(memberId);
    if (removed == null) {
      return;
    }
    removed.dwellTimer?.cancel();
    removed.dwellTimer = null;
    if (bucket.activeMemberId == memberId) {
      bucket
        ..activeMemberId = null
        ..activeNumericId = null;
      if (removed.activatedAfterDwell) {
        removed.activatedAfterDwell = false;
        removed.onDeactivate(0.0);
      }
      bucket.debounceTimer?.cancel();
      bucket.debounceTimer = null;
      _arbitrate(bucket);
    }
    if (bucket.members.isEmpty) {
      bucket.debounceTimer?.cancel();
      _groups.remove(group);
    }
  }

  /// Immediately settles all pending debounced group arbitrations.
  void flushAll() {
    for (final bucket in _groups.values) {
      bucket.debounceTimer?.cancel();
      bucket.debounceTimer = null;
      _arbitrate(bucket);
    }
  }

  void _deactivateMember(_VisibilityGroupMember member) {
    member.dwellTimer?.cancel();
    member.dwellTimer = null;
    if (member.activatedAfterDwell) {
      member.activatedAfterDwell = false;
      final ratio = member.toCandidate().effectiveRatio(_occlusionTop);
      member.onDeactivate(ratio);
    }
  }

  void _activateMember(
    _VisibilityGroupBucket bucket,
    _VisibilityGroupMember winner,
  ) {
    winner.dwellTimer?.cancel();
    winner.dwellTimer = null;
    if (winner.dwellMs > 0) {
      winner.dwellTimer = Timer(Duration(milliseconds: winner.dwellMs), () {
        winner.dwellTimer = null;
        if (bucket.activeMemberId != winner.memberId || !bucket.enabled) {
          return;
        }
        winner.activatedAfterDwell = true;
        final ratio = winner.toCandidate().effectiveRatio(_occlusionTop);
        winner.onActivate(ratio);
      });
    } else {
      winner.activatedAfterDwell = true;
      final ratio = winner.toCandidate().effectiveRatio(_occlusionTop);
      winner.onActivate(ratio);
    }
  }

  void _arbitrate(_VisibilityGroupBucket bucket) {
    if (!bucket.enabled) {
      final prevId = bucket.activeMemberId;
      bucket
        ..activeMemberId = null
        ..activeNumericId = null;
      if (prevId != null) {
        final prev = bucket.members[prevId];
        if (prev != null) {
          _deactivateMember(prev);
        }
      }
      return;
    }

    final measured = <_VisibilityGroupMember>[
      for (final m in bucket.members.values)
        if (m.hasMeasured) m,
    ];
    final nextNumeric = aetherElectGroup(
      candidates: <GroupCandidate>[for (final m in measured) m.toCandidate()],
      current: bucket.activeNumericId,
      occlusionTop: _occlusionTop,
      isRtl: bucket.isRtl,
      comparator: bucket.comparator,
    );

    _VisibilityGroupMember? winner;
    if (nextNumeric != null) {
      for (final m in measured) {
        if (m.numericId == nextNumeric) {
          winner = m;
          break;
        }
      }
    }

    final prevId = bucket.activeMemberId;
    final nextId = winner?.memberId;
    if (prevId == nextId) {
      return;
    }
    bucket
      ..activeMemberId = nextId
      ..activeNumericId = winner?.numericId;
    if (prevId != null) {
      final prev = bucket.members[prevId];
      if (prev != null) {
        _deactivateMember(prev);
      }
    }
    if (winner != null) {
      _activateMember(bucket, winner);
    }
  }

  /// Clears all groups and cancels pending timers without firing callbacks.
  void clear() {
    for (final bucket in _groups.values) {
      bucket.debounceTimer?.cancel();
      for (final m in bucket.members.values) {
        m.dwellTimer?.cancel();
      }
    }
    _groups.clear();
  }
}

/// Collects all visibility actions from a node's own `actions`, `styled_runs`,
/// `rich_text_components` (folded into `styled_runs`), and
/// `truncation_indicator.styled_runs`.
List<ClientAction> collectNodeAndRunVisibilityActions(
  UpbTree tree,
  UpbNode node, {
  int? renderFlags,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node)) {
    return const <ClientAction>[];
  }
  final flags = renderFlags ?? tree.renderFlags(node);
  final hasNodeActions = (flags & RenderFlags.hasActions) != 0;
  final hasStyledRuns =
      node.styledRunsCount(vp) > 0 || node.richTextComponentsCount(vp) > 0;
  final hasIndicatorRuns = node.truncationIndicatorStyledRunsCount(vp) > 0;
  if (!hasNodeActions && !hasStyledRuns && !hasIndicatorRuns) {
    return const <ClientAction>[];
  }
  final out = <ClientAction>[];

  if (hasNodeActions) {
    final nodeActionCount = node.actionsCount(vp);
    for (var i = 0; i < nodeActionCount; i++) {
      final trig = node.actionsTrigger(vp, i);
      if (!kAetherVisibilityTriggers.contains(trig)) {
        continue;
      }
      final bytes = tree.actionBytes(node, i);
      if (bytes != null && bytes.isNotEmpty) {
        final decoded = ClientAction.fromProtoBytes(bytes);
        if (decoded != null) {
          out.add(decoded);
        }
      }
    }
  }

  final seenRunRefs = <int>{};
  if (hasStyledRuns) {
    for (final span in tree.textSpans(node)) {
      if (!span.hasActions ||
          span.runRef == 0xFFFFFFFF ||
          !seenRunRefs.add(span.runRef)) {
        continue;
      }
      var idx = 0;
      while (true) {
        final bytes = tree.runActionBytes(node, span.runRef, idx);
        if (bytes == null || bytes.isEmpty) {
          break;
        }
        final decoded = ClientAction.fromProtoBytes(bytes);
        if (decoded != null && isAetherVisibilityAction(decoded)) {
          out.add(decoded);
        }
        idx++;
      }
    }
  }

  if (hasIndicatorRuns) {
    for (final span in tree.indicatorTextSpans(node)) {
      final runIdx = span.runRef & 0x7FFFFFFF;
      final isInd = (span.runRef & 0x80000000) != 0;
      if (!isInd ||
          span.runRef == 0xFFFFFFFF ||
          runIdx >= node.truncationIndicatorStyledRunsCount(vp) ||
          node.truncationIndicatorStyledRunsActionsCount(vp, runIdx) <= 0 ||
          !seenRunRefs.add(span.runRef)) {
        continue;
      }
      var idx = 0;
      while (true) {
        final bytes = tree.runActionBytes(node, span.runRef, idx);
        if (bytes == null || bytes.isEmpty) {
          break;
        }
        final decoded = ClientAction.fromProtoBytes(bytes);
        if (decoded != null && isAetherVisibilityAction(decoded)) {
          out.add(decoded);
        }
        idx++;
      }
    }
  }

  return out;
}

/// Observes the visible intersection ratio of [child] relative to the nearest
/// [BoundsRootScope] (scrollport or viewport canvas) and drives
/// [VisibilityTracker]s and [VisibilityGroups].
final class VisibilityWrapper extends StatefulWidget {
  /// Creates a visibility observer wrapper around [child].
  const VisibilityWrapper({
    required this.slotKey,
    required this.actions,
    required this.groups,
    required this.resolveOnceKey,
    required this.onDispatch,
    required this.child,
    super.key,
  });

  /// Stable node slot identifier (`node.id` or `h_<handle>`).
  final String slotKey;

  /// Visibility actions attached to this node or its inline text runs.
  final List<ClientAction> actions;

  /// Per-viewport mutually exclusive visibility group arbiter.
  final VisibilityGroups groups;

  /// Evaluator for `ClientAction.onceKey` expressions.
  final String Function(ClientExpr expr) resolveOnceKey;

  /// Dispatcher invoked when an action fires (`userGesture = false`).
  final void Function(ClientAction action, Map<String, Object?> event)
  onDispatch;

  /// Wrapped widget subtree.
  final Widget child;

  @override
  State<VisibilityWrapper> createState() => _VisibilityWrapperState();
}

final class _VisibilityWrapperState extends State<VisibilityWrapper> {
  final List<VisibilityTracker> _trackers = <VisibilityTracker>[];
  final List<({String group, String memberId, ClientAction action})>
  _groupRegistrations =
      <({String group, String memberId, ClientAction action})>[];
  ScrollPosition? _scrollPosition;
  bool _postFrameScheduled = false;

  @override
  void initState() {
    super.initState();
    _rebuildTrackers();
    _scheduleMeasurement();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final nextPos = Scrollable.maybeOf(context)?.position;
    if (!identical(_scrollPosition, nextPos)) {
      _scrollPosition?.removeListener(_onScrollChanged);
      _scrollPosition = nextPos;
      _scrollPosition?.addListener(_onScrollChanged);
    }
    _scheduleMeasurement();
  }

  @override
  void didUpdateWidget(covariant VisibilityWrapper oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.slotKey != widget.slotKey ||
        !identical(oldWidget.groups, widget.groups) ||
        oldWidget.actions.length != widget.actions.length) {
      _disposeTrackersAndGroups(oldWidget.groups);
      _rebuildTrackers();
    }
    _scheduleMeasurement();
  }

  void _rebuildTrackers() {
    // Share one candidate slot per (group, slotKey) on this node so multiple
    // actions on the same node (e.g. `onActive` + `onInactive`) observe the
    // same election winner!
    final actionsByGroup = <String, List<ClientAction>>{};
    for (final action in widget.actions) {
      final group = action.visibilityGroup;
      if (group.isNotEmpty ||
          action.trigger == 'onActive' ||
          action.trigger == 'onInactive') {
        actionsByGroup.putIfAbsent(group, () => <ClientAction>[]).add(action);
      } else {
        _trackers.add(
          VisibilityTracker(
            action: action,
            resolveOnceKey: widget.resolveOnceKey,
            onFire: (event) {
              if (mounted) {
                widget.onDispatch(action, event);
              }
            },
          ),
        );
      }
    }

    for (final entry in actionsByGroup.entries) {
      final group = entry.key;
      final groupActions = entry.value;
      final memberId = widget.slotKey;
      final primary = groupActions.first;
      var maxDwell = 0;
      for (final a in groupActions) {
        if (a.dwellMs > maxDwell) {
          maxDwell = a.dwellMs;
        }
      }
      widget.groups.registerMember(
        group: group,
        memberId: memberId,
        nodeId: widget.slotKey,
        threshold: primary.intersectionRatio,
        exitThreshold: primary.intersectionExitRatio,
        dwellMs: maxDwell,
        onActivate: (frac) {
          if (!mounted) {
            return;
          }
          for (final act in groupActions) {
            final isInactiveOnly =
                act.trigger == 'onInactive' ||
                act.trigger == 'onHidden' ||
                act.trigger == 'onDisappear' ||
                act.trigger == 'onViewportExit' ||
                act.intersectionDirection == 2;
            if (!isInactiveOnly) {
              widget.onDispatch(act, <String, Object?>{
                'visibleRatio': frac,
                'direction': 'increase',
                'group': group,
                'intersectionRatio': frac,
                'isIntersecting': true,
              });
            }
          }
        },
        onDeactivate: (frac) {
          if (!mounted) {
            return;
          }
          for (final act in groupActions) {
            final firesDeactivate =
                act.trigger == 'onInactive' ||
                act.trigger == 'onHidden' ||
                act.trigger == 'onDisappear' ||
                act.trigger == 'onViewportExit' ||
                act.trigger == 'onVisibilityChange' ||
                act.intersectionDirection == 2 ||
                (act.intersectionDirection == 0 &&
                    act.intersectionExitRatio != null);
            if (firesDeactivate) {
              widget.onDispatch(act, <String, Object?>{
                'visibleRatio': frac,
                'direction': 'decrease',
                'group': group,
                'intersectionRatio': frac,
                'isIntersecting': false,
              });
            }
          }
        },
      );
      _groupRegistrations.add((
        group: group,
        memberId: memberId,
        action: primary,
      ));
    }
  }

  void _disposeTrackersAndGroups(VisibilityGroups groups) {
    for (final t in _trackers) {
      t.dispose();
    }
    _trackers.clear();
    for (final reg in _groupRegistrations) {
      groups.unregisterMember(reg.group, reg.memberId);
    }
    _groupRegistrations.clear();
  }

  void _onScrollChanged() {
    _measureAndReport();
  }

  void _scheduleMeasurement() {
    if (_postFrameScheduled) {
      return;
    }
    _postFrameScheduled = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _postFrameScheduled = false;
      if (mounted) {
        _measureAndReport();
      }
    });
  }

  void _measureAndReport() {
    if (!mounted) {
      return;
    }
    final ro = context.findRenderObject();
    if (ro is! RenderBox || !ro.attached || !ro.hasSize) {
      return;
    }
    final size = ro.size;
    final area = size.width * size.height;
    final isRtl = Directionality.maybeOf(context) == TextDirection.rtl;

    Rect clipBounds;
    Rect nodeRect;
    final rootKey = BoundsRootScope.maybeOf(context);
    final rootRo = rootKey?.currentContext?.findRenderObject();
    if (rootRo is RenderBox && rootRo.attached && rootRo.hasSize) {
      final topLeft = ro.localToGlobal(Offset.zero, ancestor: rootRo);
      nodeRect = topLeft & size;
      clipBounds = Offset.zero & rootRo.size;
    } else {
      final mqSize = MediaQuery.maybeSizeOf(context);
      final vpSize = mqSize ?? const Size(390, 844);
      final globalTopLeft = ro.localToGlobal(Offset.zero);
      nodeRect = globalTopLeft & size;
      clipBounds = Offset.zero & vpSize;
    }

    if (area <= 0.0) {
      final inside =
          nodeRect.left >= clipBounds.left &&
          nodeRect.right <= clipBounds.right &&
          nodeRect.top >= clipBounds.top &&
          nodeRect.bottom <= clipBounds.bottom;
      _reportMeasurement(
        fraction: inside ? 1.0 : 0.0,
        visibleRect: inside
            ? (nodeRect.left, nodeRect.top, nodeRect.right, nodeRect.bottom)
            : (0.0, 0.0, -1.0, -1.0),
        area: 0.0,
        isRtl: isRtl,
      );
      return;
    }

    final clipped = nodeRect.intersect(clipBounds);
    if (clipped.isEmpty || clipped.width <= 0.0 || clipped.height <= 0.0) {
      _reportMeasurement(
        fraction: 0.0,
        visibleRect: (0.0, 0.0, 0.0, 0.0),
        area: area,
        isRtl: isRtl,
      );
      return;
    }
    final frac = ((clipped.width * clipped.height) / area).clamp(0.0, 1.0);
    _reportMeasurement(
      fraction: frac,
      visibleRect: (clipped.left, clipped.top, clipped.right, clipped.bottom),
      area: area,
      isRtl: isRtl,
    );
  }

  void _reportMeasurement({
    required double fraction,
    required (double, double, double, double) visibleRect,
    required double area,
    required bool isRtl,
  }) {
    for (final tracker in _trackers) {
      tracker.onFraction(fraction);
    }
    for (final reg in _groupRegistrations) {
      widget.groups.updateCandidate(
        reg.group,
        reg.memberId,
        visibleRect: visibleRect,
        area: area,
        isRtl: isRtl,
        immediate: true,
      );
    }
  }

  @override
  void dispose() {
    _scrollPosition?.removeListener(_onScrollChanged);
    _scrollPosition = null;
    _disposeTrackersAndGroups(widget.groups);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
