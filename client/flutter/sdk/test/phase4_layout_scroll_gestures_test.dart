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

/// Phase 4 layout, virtualized scroll, overlays, gestures, visibility, and
/// lifecycle parity tests for the Flutter client runtime:
/// - `conformance/testdata/lazy_scroll_plans.json` across all golden routes
/// - `conformance/testdata/flex_layout_corpus.json` Tier A (76 synthetic cases,
///   337 exact Web CSS bounds) and Tier B (18 golden routes)
/// - Shared Rust conformance vectors: `CROSSING_VECTORS`,
///   `group_election_vectors`, `ACTIVE_ITEM_VECTORS`, `ALIGN_VECTORS`, and
///   `ADVANCE_VECTORS`
/// - CSS `position: sticky` + `inset` scroll-time clamping in `RenderFlexLayout`
/// - `SCROLL_VIEW`: snap, horizontal virtualization, `scroll_item_height`,
///   `scroll_overscan_count`, `scroll_active_item_state_key`,
///   `scroll_end_reached_threshold` + `scroll_is_loading_key`,
///   `scroll_indicator_visible`, `scroll_overscroll_mode`,
///   `disable_nested_scroll`, `safe_area_scroll_insets`, `onScrollStart`/
///   `onScroll`/`onScrollEnd`, and `SCROLL_NODE` item alignment + auto-advance
/// - Declarative `popover_*`, bottom-sheet `dialog_presentation` +
///   `dialog_sheet_peek_fraction` (drag-up-to-expand & drag-down-to-dismiss),
///   `dialog_auto_dismiss_ms`, non-modal `dialog_modal: false` /
///   `drawer_modal: false`
/// - Gestures (`gesture.drag_x_key`/`drag_y_key`, `onDragStart`/`onDragEnd`,
///   `onSwipe`, `onPan`, `draggable` + drop targets `onDragEnter`/`onDragOver`/
///   `onDrop`)
/// - Viewport intersection observers & `visibility_group` (`onAppear`,
///   `onDisappear`, `onVisible`, `onActive`/`onInactive`, `dwell_ms`,
///   `intersection_ratio`, `intersection_exit_ratio`, `intersection_direction`,
///   run-level actions)
/// - `UIScreen.lifecycle_scopes`, node `onUnmount`, and `ERROR_BOUNDARY`.
library;

import 'dart:convert';
import 'dart:io';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:aether_flutter/src/widgets/scroll_transition.dart';
import 'package:flutter/material.dart' show RefreshIndicator;
import 'package:flutter/physics.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

Iterable<File> _runfiles() sync* {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir == null || srcDir.isEmpty) {
    return;
  }
  final root = Directory(srcDir);
  if (!root.existsSync()) {
    return;
  }
  for (final entity in root.listSync(recursive: true, followLinks: true)) {
    if (entity is File) {
      yield entity;
    }
  }
}

File? _findRunfile(String suffix) {
  for (final f in _runfiles()) {
    if (f.path.replaceAll('\\', '/').endsWith(suffix)) {
      return f;
    }
  }
  return null;
}

File? _findStyleTableFile() =>
    _findRunfile('compilers/jsx/native/aetherux/style_table.pb') ??
    _findRunfile('compilers/jsx/native/style_table.pb');

File? _findGoldenRouteFile(String routeName) {
  if (routeName == 'search_dashboard') {
    return _findRunfile('core/test/search_dashboard.pb');
  }
  return _findRunfile('compilers/jsx/native/aetherux/jsx/$routeName.pb') ??
      _findRunfile('compilers/jsx/native/jsx/$routeName.pb') ??
      _findRunfile('compilers/jsx/native/$routeName.pb');
}

Future<void> _loadHermeticFontsAndTokens() async {
  ensureDefaultAetherTokensLoaded();
  final seedFile = _findRunfile('compilers/jsx/native/native_seed.pb');
  if (seedFile != null) {
    final tmp = RuntimeController();
    tmp.loadSeedBytes(seedFile.readAsBytesSync());
    tmp.dispose();
  }

  final roboto = <File>[];
  final singles = <String, File>{};
  for (final file in _runfiles()) {
    final path = file.path.replaceAll('\\', '/');
    if (RegExp(r'/Roboto-(Regular|Medium|Bold|Italic)\.ttf$').hasMatch(path)) {
      roboto.add(file);
    } else if (path.endsWith('/NotoColorEmoji.ttf')) {
      singles['NotoColorEmoji'] = file;
    } else if (path.endsWith('/NotoSansSymbols2-Regular.ttf')) {
      singles['NotoSansSymbols2'] = file;
    } else if (path.endsWith('/NotoSansMono[wdth,wght].ttf')) {
      singles['monospace'] = file;
    }
  }
  // `//conformance:test_sans_fonts` are Roboto copies with ◀ / ▶ glyphs added:
  // they are `Aether Test Sans` (as on Android and iOS), never `Roboto`.
  // Directory listing order differs between machines, so pick each family's
  // faces explicitly rather than registering both sets under every family.
  roboto.sort((a, b) => a.path.compareTo(b.path));
  final testSans = roboto
      .where(
        (f) => f.path
            .replaceAll('\\', '/')
            .contains('/conformance/testdata/fonts/'),
      )
      .toList();
  final upstream = roboto.where((f) => !testSans.contains(f)).toList();
  for (final family in const <String>['AetherRoboto', 'Roboto', 'sans-serif']) {
    if (roboto.isEmpty) {
      break;
    }
    final faces = family == 'Aether Test Sans'
        ? (testSans.isEmpty ? upstream : testSans)
        : (upstream.isEmpty ? testSans : upstream);
    final loader = FontLoader(family);
    for (final f in faces) {
      loader.addFont(
        Future<ByteData>.value(ByteData.sublistView(f.readAsBytesSync())),
      );
    }
    await loader.load();
  }
  for (final entry in singles.entries) {
    await (FontLoader(entry.key)..addFont(
          Future<ByteData>.value(
            ByteData.sublistView(entry.value.readAsBytesSync()),
          ),
        ))
        .load();
  }
}

Widget _wrapViewport(
  Widget child, {
  Size size = const Size(360, 640),
  EdgeInsets padding = EdgeInsets.zero,
}) => MediaQuery(
  data: MediaQueryData(size: size, padding: padding),
  child: WidgetsApp(
    color: const Color(0xFFFFFFFF),
    pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
      settings: settings,
      pageBuilder: (context, _, _) => builder(context),
    ),
    home: Align(
      alignment: Alignment.topLeft,
      child: SizedBox(width: size.width, height: size.height, child: child),
    ),
  ),
);

void _loadSpec(
  RuntimeController controller,
  Map<String, Object?> spec, {
  String routePath = '/test',
  bool? isTrusted = true,
}) {
  final bytes = FlutterDevtools.buildLayoutResponse(spec);
  controller
    ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
    ..loadLayoutBytes(bytes, routePath: routePath, isTrusted: isTrusted);
}

List<({UpbNode node, bool inUnboundedVerticalScroll})>
_collectScrollViewsPreorder(
  UpbTree tree,
  UpbNode node, {
  bool inUnboundedVerticalScroll = false,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node)) {
    return const <({UpbNode node, bool inUnboundedVerticalScroll})>[];
  }
  final out = <({UpbNode node, bool inUnboundedVerticalScroll})>[];
  var childInUnboundedVertical = inUnboundedVerticalScroll;
  if (NodeType.fromValue(node.type(vp)) == NodeType.scrollView) {
    out.add((node: node, inUnboundedVerticalScroll: inUnboundedVerticalScroll));
    final isHoriz =
        StackDirection.fromValue(node.layoutStyleDirection(vp)) ==
        StackDirection.horizontal;
    if (!isHoriz) {
      childInUnboundedVertical = true;
    }
  }
  final count = tree.childCount(node);
  for (var i = 0; i < count; i++) {
    out.addAll(
      _collectScrollViewsPreorder(
        tree,
        tree.childAt(node, i),
        inUnboundedVerticalScroll: childInUnboundedVertical,
      ),
    );
  }
  return out;
}

void main() {
  setUpAll(() async {
    await _loadHermeticFontsAndTokens();
  });

  group('Phase 4 Shared Rust Conformance Vectors', () {
    test('replays CROSSING_VECTORS from core/src/visibility.rs', () {
      const e = VisibilityCrossing.enter;
      const x = VisibilityCrossing.exit;
      final vectors =
          <(double, double?, List<double>, List<VisibilityCrossing?>)>[
            (
              0.0,
              null,
              <double>[0.0, 0.01, 0.5, 0.0, 0.2],
              <VisibilityCrossing?>[null, e, null, x, e],
            ),
            (
              0.5,
              null,
              <double>[0.4, 0.5, 0.5, 0.49, 0.6],
              <VisibilityCrossing?>[null, e, null, x, e],
            ),
            (
              0.5,
              0.3,
              <double>[0.6, 0.4, 0.31, 0.29, 0.45, 0.5],
              <VisibilityCrossing?>[e, null, null, x, null, e],
            ),
            (
              0.2,
              0.9,
              <double>[0.3, 0.25, 0.19],
              <VisibilityCrossing?>[e, null, x],
            ),
            (
              1.0,
              null,
              <double>[0.99, 1.0, 0.999],
              <VisibilityCrossing?>[null, e, x],
            ),
            (0.5, null, <double>[2.0, double.nan], <VisibilityCrossing?>[e, x]),
          ];

      for (var i = 0; i < vectors.length; i++) {
        final (enter, exit, ratios, expected) = vectors[i];
        final thresholds = VisibilityThresholds(enter, exit);
        var entered = false;
        for (var step = 0; step < ratios.length; step++) {
          final got = aetherVisibilityCrossing(
            entered: entered,
            ratio: ratios[step],
            thresholds: thresholds,
          );
          expect(got, expected[step], reason: 'vector $i step $step');
          if (got == VisibilityCrossing.enter) {
            entered = true;
          } else if (got == VisibilityCrossing.exit) {
            entered = false;
          }
        }
      }
    });

    test('replays group_election_vectors from core/src/visibility.rs', () {
      GroupCandidate cand(
        int id,
        double top,
        double left,
        double ratio,
        double enter,
        double exit,
      ) => GroupCandidate(
        id: id,
        visible: (left, top, left + 100.0, top + 100.0 * ratio),
        area: 10000.0,
        enter: enter,
        exit: exit,
      );

      expect(
        aetherElectGroup(
          candidates: <GroupCandidate>[
            cand(1, 300, 0, 1.0, 0.5, 0.5),
            cand(2, 100, 0, 0.4, 0.5, 0.5),
          ],
          current: null,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        1,
      );
      expect(
        aetherElectGroup(
          candidates: <GroupCandidate>[
            cand(1, 300, 0, 1.0, 0.5, 0.5),
            cand(2, 100, 0, 0.6, 0.5, 0.5),
          ],
          current: null,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        2,
      );
      expect(
        aetherElectGroup(
          candidates: <GroupCandidate>[
            cand(1, 0, 0, 0.35, 0.5, 0.3),
            cand(2, 200, 0, 1.0, 0.5, 0.3),
          ],
          current: 1,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        1,
      );
      expect(
        aetherElectGroup(
          candidates: <GroupCandidate>[
            cand(1, 0, 0, 0.25, 0.5, 0.3),
            cand(2, 200, 0, 1.0, 0.5, 0.3),
          ],
          current: 1,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        2,
      );
      expect(
        aetherElectGroup(
          candidates: <GroupCandidate>[
            cand(1, 200, 0, 1.0, 0.5, 0.3),
            cand(2, 50, 0, 0.9, 0.5, 0.3),
          ],
          current: 1,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        2,
      );
      final occluded = <GroupCandidate>[
        cand(2, 0, 0, 1.0, 0.5, 0.5),
        cand(1, 200, 0, 1.0, 0.5, 0.5),
      ];
      expect(
        aetherElectGroup(
          candidates: occluded,
          current: null,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        2,
      );
      expect(
        aetherElectGroup(
          candidates: occluded,
          current: null,
          occlusionTop: 40.0,
          isRtl: false,
        ),
        2,
      );
      expect(
        aetherElectGroup(
          candidates: occluded,
          current: null,
          occlusionTop: 56.0,
          isRtl: false,
        ),
        1,
      );
      final tied = <GroupCandidate>[
        cand(1, 0, 0, 1.0, 0.0, 0.0),
        cand(2, 0, 200, 1.0, 0.0, 0.0),
      ];
      expect(
        aetherElectGroup(
          candidates: tied,
          current: null,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        1,
      );
      expect(
        aetherElectGroup(
          candidates: tied,
          current: null,
          occlusionTop: 0.0,
          isRtl: true,
        ),
        2,
      );
      expect(
        aetherElectGroup(
          candidates: <GroupCandidate>[cand(1, 0, 0, 0.1, 0.5, 0.5)],
          current: 9,
          occlusionTop: 0.0,
          isRtl: false,
        ),
        isNull,
      );
    });

    test('replays SCROLL_LINK_VECTORS from core/src/scroll_primitives.rs', () {
      const vectors = <(double, double, double, double, double)>[
        (0, 600, 1800, 0, 0),
        (300, 600, 1800, 300, 0.25),
        (1200, 600, 1800, 1200, 1),
        (-40, 600, 1800, 0, 0),
        (1260, 600, 1800, 1200, 1),
        (12, 600, 400, 0, 0),
        (123.456, 600, 1600, 123.5, 0.1235),
        (1, 100, 103, 1, 0.3333),
      ];
      for (final (off, vp, content, wantOff, wantP) in vectors) {
        final (o, p) = ScrollPrimitives.scrollLink(off, vp, content);
        expect(o, closeTo(wantOff, 1e-9), reason: '$off');
        expect(p, closeTo(wantP, 1e-9), reason: '$off');
      }
    });

    test('replays SCROLL_TRANSITION_PHASE_VECTORS and _VALUE_VECTORS', () {
      const phases = <(double, double, double, double, double)>[
        (100, 200, 0, 600, 0),
        (-50, 50, 0, 600, -0.5),
        (550, 650, 0, 600, 0.5),
        (-25, 75, 0, 600, -0.25),
        (-100, 0, 0, 600, -1),
        (600, 700, 0, 600, 1),
        (-900, -800, 0, 600, -1),
        (-200, 1000, 0, 600, 0),
        (-300, 500, 0, 600, -0.1667),
        (200, 1000, 0, 600, 0.3333),
        (950, 1050, 1000, 1600, -0.5),
        (300, 300, 0, 600, 0),
        (-10, -10, 0, 600, -1),
        (0, 100, 0, 0, 0),
      ];
      for (final (s, e, vs, ve, want) in phases) {
        expect(
          ScrollPrimitives.scrollTransitionPhase(s, e, vs, ve),
          closeTo(want, 1e-9),
          reason: '$s..$e in $vs..$ve',
        );
      }
      const values = <(double, double, double?, double?, double)>[
        (0, 1, 0.3, 0.3, 1),
        (-0.5, 1, 0.3, 0.3, 0.65),
        (0.25, 0, -20, 20, 5),
        (-0.25, 0, -20, 20, -5),
        (1, 1, null, 0.5, 0.5),
        (-1, 1, null, 0.5, 1),
        (-2, 0, 30, 30, 30),
      ];
      for (final (phase, identity, l, t, want) in values) {
        expect(
          ScrollPrimitives.scrollTransitionValue(phase, identity, l, t),
          closeTo(want, 1e-9),
          reason: 'value at $phase',
        );
      }
    });

    test(
      'replays SCROLL_LINK_RTL_VECTORS from core/src/scroll_primitives.rs',
      () {
        const vectors = <(double, double, double, int, double, double)>[
          (0, 300, 1000, 0, 0, 0),
          (350, 300, 1000, 0, 350, 0.5),
          (700, 300, 1000, 0, 700, 1),
          (-40, 300, 1000, 0, 0, 0),
          (760, 300, 1000, 0, 700, 1),
          (0, 300, 1000, 1, 0, 0),
          (-350, 300, 1000, 1, 350, 0.5),
          (-700, 300, 1000, 1, 700, 1),
          (25, 300, 1000, 1, 0, 0),
          (-780, 300, 1000, 1, 700, 1),
          (700, 300, 1000, 2, 0, 0),
          (350, 300, 1000, 2, 350, 0.5),
          (175, 300, 1000, 2, 525, 0.75),
          (0, 300, 1000, 2, 700, 1),
          (740, 300, 1000, 2, 0, 0),
          (-30, 300, 1000, 2, 700, 1),
          (0, 300, 200, 2, 0, 0),
          (-10, 300, 200, 1, 0, 0),
        ];
        for (final (pos, vp, content, origin, wantOff, wantP) in vectors) {
          final logical = ScrollPrimitives.logicalScrollPosition(
            pos,
            vp,
            content,
            rtl: true,
            origin: origin,
          );
          final (o, p) = ScrollPrimitives.scrollLink(logical, vp, content);
          expect(o, closeTo(wantOff, 1e-9), reason: 'rtl $pos origin $origin');
          expect(p, closeTo(wantP, 1e-9), reason: 'rtl $pos origin $origin');
          expect(
            ScrollPrimitives.logicalScrollPosition(
              pos,
              vp,
              content,
              rtl: false,
              origin: origin,
            ),
            pos,
          );
        }
      },
    );

    testWidgets(
      'an RTL horizontal SCROLL_VIEW writes its logical scroll offset',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{
              'display': 'flex',
              'dir': 'rtl',
              'width': '300px',
              'height': '200px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'rtl_feed',
                'type': 'SCROLL_VIEW',
                'scroll_offset_key': 'x',
                'scroll_progress_key': 'p',
                'style': <String, Object?>{
                  'width': '300px',
                  'height': '100px',
                  'flexDirection': 'row',
                },
                'children': <Object?>[
                  for (var i = 0; i < 10; i++)
                    <String, Object?>{
                      'id': 'rtl_item_$i',
                      'type': 'BOX',
                      'style': <String, Object?>{
                        'width': '100px',
                        'height': '100px',
                        'flexShrink': '0',
                      },
                    },
                ],
              },
            ],
          },
        });
        await tester.pumpWidget(
          _wrapViewport(
            AetherHost(controller: ctrl),
            size: const Size(300, 200),
          ),
        );
        await tester.pump();
        await tester.pump();
        double value(String key) =>
            double.parse(ctrl.stateStore.getString(key) ?? 'NaN');
        expect(value('x'), 0);
        expect(value('p'), 0);

        // The first item sits at the leading (right) edge.
        final first = tester.getTopLeft(
          find.byKey(ctrl.globalKeyForId('rtl_item_0')),
        );
        final second = tester.getTopLeft(
          find.byKey(ctrl.globalKeyForId('rtl_item_1')),
        );
        expect(first.dx, greaterThan(second.dx));

        // Dragging rightwards reveals the logical end: the offset grows.
        final feed = find.byKey(ctrl.globalKeyForId('rtl_feed'));
        await tester.drag(feed, const Offset(200, 0));
        await tester.pumpAndSettle();
        expect(value('x'), greaterThan(0));

        // Clamped at the logical end (1000px in a 300px viewport) ...
        await tester.drag(feed, const Offset(3000, 0));
        await tester.pumpAndSettle();
        expect(value('x'), 700);
        expect(value('p'), 1);

        // ... and at the leading edge.
        await tester.drag(feed, const Offset(-5000, 0));
        await tester.pumpAndSettle();
        expect(value('x'), 0);
        expect(value('p'), 0);
      },
    );

    test('replays ACTIVE_ITEM_VECTORS, ALIGN_VECTORS, and ADVANCE_VECTORS from core/src/scroll_primitives.rs', () {
      const three = <(double, double)>[
        (0.0, 100.0),
        (110.0, 210.0),
        (220.0, 320.0),
      ];
      final activeVectors =
          <(List<(double, double)>, double, double, ScrollSnapMode, int)>[
            (three, 0.0, 150.0, ScrollSnapMode.unspecified, 0),
            (three, 99.0, 249.0, ScrollSnapMode.unspecified, 0),
            (three, 100.0, 250.0, ScrollSnapMode.unspecified, 1),
            (three, 105.0, 255.0, ScrollSnapMode.start, 1),
            (three, 60.0, 210.0, ScrollSnapMode.center, 1),
            (three, 30.0, 180.0, ScrollSnapMode.center, 0),
            (three, 31.0, 181.0, ScrollSnapMode.center, 1),
            (
              const <(double, double)>[(0.0, 100.0)],
              200.0,
              300.0,
              ScrollSnapMode.unspecified,
              -1,
            ),
            (
              const <(double, double)>[(0.0, 100.0)],
              200.0,
              300.0,
              ScrollSnapMode.center,
              -1,
            ),
            (
              const <(double, double)>[],
              0.0,
              100.0,
              ScrollSnapMode.unspecified,
              -1,
            ),
          ];
      for (var i = 0; i < activeVectors.length; i++) {
        final (items, s, e, snap, want) = activeVectors[i];
        expect(
          ScrollPrimitives.activeItemInContent(
            items: items,
            viewportStart: s,
            viewportEnd: e,
            snapMode: snap,
          ),
          want,
          reason: 'active_item vector $i',
        );
      }

      final alignVectors =
          <(double, double, double, double, double, int, double)>[
            (300, 400, 0, 200, 1000, ScrollPrimitives.alignStart, 300),
            (300, 400, 0, 200, 1000, ScrollPrimitives.alignCenter, 250),
            (300, 400, 0, 200, 1000, ScrollPrimitives.alignEnd, 200),
            (900, 1000, 0, 200, 1000, ScrollPrimitives.alignStart, 800),
            (0, 100, 500, 200, 1000, ScrollPrimitives.alignCenter, 0),
            (300, 400, 250, 200, 1000, ScrollPrimitives.alignNearest, 250),
            (300, 400, 350, 200, 1000, ScrollPrimitives.alignNearest, 300),
            (300, 400, 0, 200, 1000, ScrollPrimitives.alignNearest, 200),
            (50, 100, 0, 200, 150, ScrollPrimitives.alignEnd, 0),
          ];
      for (var i = 0; i < alignVectors.length; i++) {
        final (s, e, off, vp, content, align, want) = alignVectors[i];
        expect(
          ScrollPrimitives.alignOffsetInContent(
            itemStart: s,
            itemEnd: e,
            offset: off,
            viewportLen: vp,
            contentLen: content,
            align: align,
          ),
          want,
          reason: 'align vector $i',
        );
      }

      expect(
        ScrollPrimitives.nextAutoAdvance(
          currentIndex: 0,
          itemCount: 3,
          loop: false,
        ),
        1,
      );
      expect(
        ScrollPrimitives.nextAutoAdvance(
          currentIndex: 2,
          itemCount: 3,
          loop: false,
        ),
        isNull,
      );
      expect(
        ScrollPrimitives.nextAutoAdvance(
          currentIndex: 2,
          itemCount: 3,
          loop: true,
        ),
        0,
      );
      expect(
        ScrollPrimitives.nextAutoAdvance(
          currentIndex: 0,
          itemCount: 1,
          loop: true,
        ),
        isNull,
      );
      expect(
        ScrollPrimitives.nextAutoAdvance(
          currentIndex: 0,
          itemCount: 0,
          loop: true,
        ),
        isNull,
      );
      expect(
        ScrollPrimitives.resolveAlign('', ScrollSnapMode.center),
        ScrollPrimitives.alignCenter,
      );
      expect(ScrollPrimitives.clampIndex(-3, 4), 0);
      expect(ScrollPrimitives.clampIndex(9, 4), 3);
      expect(ScrollPrimitives.clampIndex(0, 0), isNull);
    });
  });

  group('Phase 4 Conformance Corpora', () {
    test('matches collapsing_header_vectors.json', () {
      final file = _findRunfile(
        'conformance/testdata/collapsing_header_vectors.json',
      );
      expect(file, isNotNull, reason: 'collapsing_header_vectors.json missing');
      final v = jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
      double d(Object? x) => x is num ? x.toDouble() : double.nan;
      for (final raw in v['metrics']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        expect(
          CollapsingHeaderMath.metrics(
            (c['variant']! as num).toInt(),
            apple: c['family'] == 'apple',
          ),
          (d(c['expanded']), d(c['collapsed'])),
          reason: '$c',
        );
      }
      final tol = d(v['tolerance']);
      for (final raw in v['sequences']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final behavior = (c['behavior']! as num).toInt();
        final e = d(c['expanded']);
        final col = d(c['collapsed']);
        var height = e;
        var offset = 0.0;
        for (final rawStep in c['steps']! as List<Object?>) {
          final s = rawStep! as Map<String, Object?>;
          final next = d(s['offset']);
          final delta = next.isFinite ? next - offset : 0.0;
          height = CollapsingHeaderMath.height(
            behavior,
            e,
            col,
            next,
            height,
            delta,
          );
          offset = next.isFinite ? (next < 0 ? 0.0 : next) : 0.0;
          expect(height, closeTo(d(s['height']), tol), reason: '$c $s');
          expect(
            CollapsingHeaderMath.fraction(behavior, e, col, height),
            closeTo(d(s['fraction']), 1e-4),
            reason: '$c $s',
          );
          final snapH = s['snap_height'] == null ? null : d(s['snap_height']);
          expect(
            CollapsingHeaderMath.snapHeight(behavior, e, col, height),
            snapH,
            reason: '$s',
          );
          if (behavior != CollapsingHeaderMath.enterAlways) {
            final snapO = s['snap_offset'] == null ? null : d(s['snap_offset']);
            expect(
              CollapsingHeaderMath.snapOffset(behavior, e, col, offset),
              snapO,
              reason: '$s',
            );
          }
        }
      }
      for (final raw in v['requests']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final (e, col) = CollapsingHeaderMath.metrics(
          c['variant']! as int,
          apple: c['family'] == 'apple',
        );
        final got = CollapsingHeaderMath.fractionRequest(
          c['behavior']! as int,
          e,
          col,
          c['offset'] == null ? double.nan : d(c['offset']),
          c['extent'] == null ? double.nan : d(c['extent']),
          c['height'] == null ? double.nan : d(c['height']),
          c['requested'] == null ? double.nan : d(c['requested']),
        );
        final res = c['result'] as Map<String, Object?>?;
        final expected = res == null
            ? null
            : res.containsKey('scroll_to')
            ? FractionScrollTo(d(res['scroll_to']))
            : FractionHeight(d(res['height']));
        expect(got, expected, reason: '$c');
      }
    });

    test('matches sheet_detent_vectors.json', () {
      final file = _findRunfile(
        'conformance/testdata/sheet_detent_vectors.json',
      );
      expect(file, isNotNull, reason: 'sheet_detent_vectors.json missing');
      final v = jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
      double d(Object? x) => (x! as num).toDouble();
      for (final raw in v['resolve']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final detents = <SheetDetentSpec>[
          for (final item in c['detents']! as List<Object?>)
            () {
              final m = item! as Map<String, Object?>;
              if (m.containsKey('fraction')) {
                return SheetDetentFraction(d(m['fraction']));
              }
              if (m.containsKey('height_dp')) {
                return SheetDetentHeightDp(d(m['height_dp']));
              }
              return const SheetDetentFitContent();
            }(),
        ];
        final peek = c['peek_fraction'] == null ? null : d(c['peek_fraction']);
        final got = SheetDetentMath.resolveDetents(
          detents,
          peekFraction: peek,
          viewportHeight: d(c['viewport_height']),
          contentHeight: d(c['content_height']),
        );
        final exp = [for (final x in c['expected']! as List<Object?>) d(x)];
        expect(got.length, exp.length, reason: '$c');
        for (var i = 0; i < got.length; i++) {
          expect(got[i], closeTo(exp[i], 1e-4), reason: '$c [$i]');
        }
      }
      for (final raw in v['nearest']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final heights = [for (final x in c['heights']! as List<Object?>) d(x)];
        expect(
          SheetDetentMath.nearestDetent(
            heights: heights,
            currentHeight: d(c['current_height']),
            velocityY: d(c['velocity_y']),
            apple: c['family'] == 'apple',
            dismissible: c['dismissible']! as bool,
          ),
          c['expected'] as int?,
          reason: '$c',
        );
      }
      for (final raw in v['drag_indicator']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        expect(
          SheetDetentMath.showDragIndicator(
            explicit: c['explicit'] as bool?,
            detentCount: c['detent_count']! as int,
            apple: c['family'] == 'apple',
          ),
          c['expected']! as bool,
          reason: '$c',
        );
      }
      for (final raw in v['background_interaction']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        expect(
          SheetDetentMath.allowsBackgroundInteraction(
            modal: c['modal']! as bool,
            activeIndex: c['active_index']! as int,
            upTo: c['up_to'] as int?,
          ),
          c['expected']! as bool,
          reason: '$c',
        );
      }
    });

    test('matches range_slider_vectors.json', () {
      final file = _findRunfile(
        'conformance/testdata/range_slider_vectors.json',
      );
      expect(file, isNotNull, reason: 'range_slider_vectors.json missing');
      final v = jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
      double d(Object? x) => (x! as num).toDouble();
      for (final raw in v['clamp']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final (s, e) = RangeSliderMath.clampRange(
          start: d(c['start']),
          end: d(c['end']),
          min: d(c['min']),
          max: d(c['max']),
          step: d(c['step']),
          minDistance: d(c['min_distance']),
          movedStart: c['moved_start']! as bool,
        );
        expect(s, closeTo(d(c['expected_start']), 1e-4), reason: '$c');
        expect(e, closeTo(d(c['expected_end']), 1e-4), reason: '$c');
      }
      for (final raw in v['step']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final (s, e) = RangeSliderMath.stepRange(
          start: d(c['start']),
          end: d(c['end']),
          min: d(c['min']),
          max: d(c['max']),
          step: d(c['step']),
          minDistance: d(c['min_distance']),
          thumbStart: c['thumb_start']! as bool,
          deltaSteps: c['delta_steps']! as int,
        );
        expect(s, closeTo(d(c['expected_start']), 1e-4), reason: '$c');
        expect(e, closeTo(d(c['expected_end']), 1e-4), reason: '$c');
      }
    });

    testWidgets(
      'NodeSlider fires onChanged while dragging and onChangeEnd on release',
      (tester) async {
        final inputs = <double>[];
        final commits = <double>[];
        double val = 0.0;
        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: StatefulBuilder(
              builder: (context, setState) => Center(
                child: SizedBox(
                  width: 200,
                  child: NodeSlider(
                    value: val,
                    min: 0,
                    max: 100,
                    onChanged: (v) {
                      inputs.add(v);
                      setState(() => val = v);
                    },
                    onChangeEnd: commits.add,
                  ),
                ),
              ),
            ),
          ),
        );
        final box = tester.getRect(find.byType(NodeSlider));
        final gesture = await tester.startGesture(
          Offset(box.left + 20, box.center.dy),
        );
        await tester.pump();
        await gesture.moveTo(Offset(box.left + 60, box.center.dy));
        await tester.pump();
        await gesture.moveTo(Offset(box.left + 100, box.center.dy));
        await tester.pump();
        await gesture.moveTo(Offset(box.left + 140, box.center.dy));
        await tester.pump();
        expect(inputs.length, greaterThanOrEqualTo(2));
        expect(commits, isEmpty);
        await gesture.up();
        await tester.pump();
        expect(commits.length, 1);
        expect(commits.single, closeTo(inputs.last, 1e-6));
      },
    );

    test('matches gesture_vectors.json in both platform families', () {
      final file = _findRunfile('conformance/testdata/gesture_vectors.json');
      expect(file, isNotNull, reason: 'gesture_vectors.json missing');
      final v = jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
      double d(Object? x) => (x! as num).toDouble();
      double? od(Object? x) => x == null ? null : (x as num).toDouble();
      final platforms = v['platforms']! as Map<String, Object?>;
      expect(platforms['flutter_android'], 'material');
      expect(platforms['flutter_ios'], 'apple');
      final tol = v['tolerance']! as Map<String, Object?>;
      const families = <(String, bool)>[('material', false), ('apple', true)];
      for (final raw in v['bounds']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        for (final (name, apple) in families) {
          final got = GesturePhysics.applyBounds(
            d(c['value']),
            min: od(c['min']),
            max: od(c['max']),
            behavior: (c['behavior']! as num).toInt(),
            coefficient: od(c['coefficient']),
            apple: apple,
            dimension: od(c['dimension']),
          );
          final want = d((c['expected']! as Map<String, Object?>)[name]);
          expect(got, closeTo(want, d(tol['position'])), reason: '$c $name');
        }
      }
      for (final raw in v['projection']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        for (final (name, apple) in families) {
          final got =
              d(c['position']) +
              GesturePhysics.flingDistance(d(c['velocity']), apple: apple);
          final want = d((c['expected']! as Map<String, Object?>)[name]);
          expect(got, closeTo(want, d(tol['projection'])), reason: '$c $name');
        }
      }
      final fractionCases = v['snap_fractions']! as List<Object?>;
      expect(fractionCases, isNotEmpty);
      for (final raw in fractionCases) {
        final c = raw! as Map<String, Object?>;
        List<double> nums(String k) => (c[k]! as List<Object?>).map(d).toList();
        expect(
          GesturePhysics.resolveSnapPoints(
            nums('points'),
            nums('fractions'),
            d(c['size']),
          ),
          nums('expected'),
          reason: '$c',
        );
      }
      for (final raw in v['release']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        final points = (c['snap_points']! as List<Object?>).map(d).toList();
        final indices = <int>{};
        for (final (name, apple) in families) {
          final got = GesturePhysics.releaseTarget(
            d(c['position']),
            d(c['velocity']),
            points,
            min: od(c['min']),
            max: od(c['max']),
            apple: apple,
          );
          final want =
              (c['expected']! as Map<String, Object?>)[name]
                  as Map<String, Object?>?;
          if (want == null) {
            expect(got, isNull, reason: '$c $name');
            continue;
          }
          expect(got, isNotNull, reason: '$c $name');
          final (target, index) = got!;
          expect(
            target,
            closeTo(d(want['target']), d(tol['position'])),
            reason: '$c $name',
          );
          expect(index, (want['index'] as num?)?.toInt() ?? -1, reason: '$c');
          indices.add(index);
        }
        if (c['same_index'] == true) {
          expect(indices.length, lessThanOrEqualTo(1), reason: '$c');
        }
      }
      for (final raw in v['pinch']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        expect(
          GesturePhysics.pinchScale(
            d(c['start']),
            d(c['gesture_scale']),
            min: od(c['min']),
            max: od(c['max']),
          ),
          closeTo(d(c['expected']), 1e-9),
        );
      }
      for (final raw in v['transform']! as List<Object?>) {
        final c = raw! as Map<String, Object?>;
        for (final (name, _) in families) {
          final behavior = (c['behavior']! as num).toInt();
          final got = c['kind'] == 'scale'
              ? GesturePhysics.boundedScale(
                  d(c['start']),
                  d(c['delta']),
                  min: od(c['min']),
                  max: od(c['max']),
                  behavior: behavior,
                )
              : GesturePhysics.boundedRotation(
                  d(c['start']),
                  d(c['delta']),
                  min: od(c['min']),
                  max: od(c['max']),
                  behavior: behavior,
                );
          final want =
              (c['expected']! as Map<String, Object?>)[name]!
                  as Map<String, Object?>;
          expect(
            got,
            closeTo(d(want['value']), d(tol['transform'])),
            reason: '$c $name',
          );
          expect(
            GesturePhysics.transformSettleTarget(
              got,
              min: od(c['min']),
              max: od(c['max']),
            ),
            od(want['settle']),
            reason: '$c $name',
          );
        }
      }
    });

    test('fling projection matches Flutter\'s own scroll simulations', () {
      // §31.3: the shared formula against the native fling helpers, so a
      // drift in either shows up here. Clamping (Android) is Android's spline
      // decay; Bouncing (iOS) is UIScrollView's 0.998/ms deceleration.
      for (final v in <double>[300, 1000, 3000, 8000]) {
        final clamping = ClampingScrollSimulation(position: 0, velocity: v);
        final material = GesturePhysics.flingDistance(v, apple: false);
        // ignore: avoid_print
        print(
          'FLING material v=$v shared=${material.toStringAsFixed(2)} '
          'flutter=${clamping.x(60).toStringAsFixed(2)}',
        );
        expect(clamping.x(60), closeTo(material, material.abs() * 0.02 + 1));
        final bouncing = BouncingScrollSimulation(
          position: 0,
          velocity: v,
          leadingExtent: -1e9,
          trailingExtent: 1e9,
          spring: SpringDescription.withDampingRatio(mass: 0.5, stiffness: 100),
        );
        final apple = GesturePhysics.flingDistance(v, apple: true);
        // ignore: avoid_print
        print(
          'FLING apple v=$v shared=${apple.toStringAsFixed(2)} '
          'flutter=${bouncing.x(60).toStringAsFixed(2)}',
        );
        expect(bouncing.x(60), closeTo(apple, apple.abs() * 0.02 + 1));
      }
    });

    test('matches lazy_scroll_plans.json across all golden routes', () {
      final plansFile = _findRunfile(
        'conformance/testdata/lazy_scroll_plans.json',
      );
      expect(plansFile, isNotNull, reason: 'lazy_scroll_plans.json missing');
      final styleTableFile = _findStyleTableFile();
      expect(styleTableFile, isNotNull, reason: 'style_table.pb missing');

      final goldenPlans =
          jsonDecode(plansFile!.readAsStringSync()) as Map<String, Object?>;
      var checkedRoutes = 0;
      var checkedScrollViews = 0;

      for (final entry in goldenPlans.entries) {
        final routeName = entry.key;
        final expectedList = (entry.value as List<Object?>)
            .cast<Map<String, Object?>>();
        final routeFile = _findGoldenRouteFile(routeName);
        if (routeFile == null) {
          continue;
        }
        checkedRoutes++;

        final ctrl = RuntimeController();
        try {
          if (routeName == 'search_dashboard') {
            final linked = FlutterDevtools.linkScreenBytes(
              routeFile.readAsBytesSync(),
            );
            expect(linked, isNotNull);
            ctrl
              ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
              ..loadLayoutBytes(linked!, routePath: '/$routeName');
          } else {
            ctrl
              ..loadStyleTableBytes(styleTableFile!.readAsBytesSync())
              ..loadLayoutBytes(
                routeFile.readAsBytesSync(),
                routePath: '/$routeName',
              );
          }

          final scrollViews = _collectScrollViewsPreorder(
            ctrl.tree,
            ctrl.tree.root,
          );
          expect(
            scrollViews.length,
            expectedList.length,
            reason: 'ScrollView count mismatch in $routeName',
          );

          final vp = ctrl.viewportPtr;
          for (var i = 0; i < scrollViews.length; i++) {
            checkedScrollViews++;
            final svEntry = scrollViews[i];
            final sv = svEntry.node;
            final exp = expectedList[i];
            expect(sv.id(vp), exp['scroll_view'], reason: routeName);

            final isHorizontal =
                StackDirection.fromValue(sv.layoutStyleDirection(vp)) ==
                StackDirection.horizontal;
            final plan = planAetherLazyScroll(
              viewportPtr: vp,
              scrollView: sv,
              viewportWidthDp: 412.0,
              viewportHeightDp: 915.0,
              isVirtualized:
                  sv.hasScrollVirtualized(vp) && sv.scrollVirtualized(vp),
              isHorizontal: isHorizontal,
              inUnboundedVerticalScroll: svEntry.inUnboundedVerticalScroll,
            );
            final expectedLazy = exp['lazy'] as bool;
            if (expectedLazy) {
              expect(plan, isNotNull, reason: '$routeName ${sv.id(vp)}');
              expect(plan!.isLazy, isTrue, reason: '$routeName ${sv.id(vp)}');
              expect(
                plan.items.length,
                exp['items'] as int,
                reason: '$routeName ${sv.id(vp)} items',
              );
              final placeholders = plan.items
                  .where((it) => it.isPlaceholder)
                  .length;
              expect(
                placeholders,
                exp['placeholders'] as int,
                reason: '$routeName ${sv.id(vp)} placeholders',
              );
              final wrapperId = plan.wrapper.handle >= 0
                  ? plan.wrapper.id(vp)
                  : '';
              expect(
                wrapperId,
                (exp['wrapper'] as String?) ?? '',
                reason: '$routeName ${sv.id(vp)} wrapper',
              );
            } else {
              final reason = exp['reason'] as String? ?? '';
              expect(
                plan == null || !plan.isLazy,
                isTrue,
                reason: '$routeName ${sv.id(vp)} expected non-lazy ($reason)',
              );
              if (plan != null && reason.isNotEmpty) {
                expect(
                  plan.keepReason?.wireName,
                  reason,
                  reason: '$routeName ${sv.id(vp)} keepReason',
                );
              }
            }
          }
        } finally {
          ctrl.dispose();
        }
      }

      expect(checkedRoutes, greaterThanOrEqualTo(18));
      expect(checkedScrollViews, greaterThanOrEqualTo(18));
    });

    testWidgets(
      'matches flex_layout_corpus.json Tier A (76 cases, 337 nodes) & Tier B (18 routes)',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final corpusFile = _findRunfile(
          'conformance/testdata/flex_layout_corpus.json',
        );
        expect(
          corpusFile,
          isNotNull,
          reason: 'flex_layout_corpus.json missing',
        );
        final doc =
            jsonDecode(corpusFile!.readAsStringSync()) as Map<String, Object?>;
        final cases = (doc['cases'] as List<Object?>)
            .cast<Map<String, Object?>>();
        expect(cases.length, 76);

        var matchedNodes = 0;
        final failures = <String>[];

        for (final tc in cases) {
          final caseId = tc['id'] as String;
          final rawPb = base64Decode(tc['screen_pb_base64'] as String);
          final linkedPb = FlutterDevtools.linkScreenBytes(
            Uint8List.fromList(rawPb),
          );
          expect(linkedPb, isNotNull, reason: caseId);

          final ctrl = RuntimeController();
          ctrl.stateStore
            ..setString('sys.viewportWidth', '360')
            ..setString('sys.viewportHeight', '640');
          ctrl
            ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
            ..loadLayoutBytes(linkedPb!);

          await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
          await tester.pump();

          final webBounds = (tc['web_bounds'] as Map<String, Object?>)
              .cast<String, Map<String, Object?>>();
          final nodeOrder = (tc['node_order'] as List<Object?>).cast<String>();

          for (final nodeId in nodeOrder) {
            final exp = webBounds[nodeId];
            if (exp == null) {
              continue;
            }
            final gk = ctrl.globalKeyForId(nodeId);
            final ro = gk.currentContext?.findRenderObject();
            if (ro is! RenderBox || !ro.hasSize) {
              failures.add('[$caseId] #$nodeId missing RenderBox');
              continue;
            }
            final topLeft = ro.localToGlobal(Offset.zero);
            final size = ro.size;
            final expX = (exp['x'] as num).toDouble();
            final expY = (exp['y'] as num).toDouble();
            final expW = (exp['width'] as num).toDouble();
            final expH = (exp['height'] as num).toDouble();

            if ((topLeft.dx - expX).abs() <= 1.0 &&
                (topLeft.dy - expY).abs() <= 1.0 &&
                (size.width - expW).abs() <= 1.0 &&
                (size.height - expH).abs() <= 1.0) {
              matchedNodes++;
            } else {
              failures.add(
                '[$caseId] #$nodeId expected ($expX,$expY,$expW,$expH), '
                'got (${topLeft.dx},${topLeft.dy},${size.width},${size.height})',
              );
            }
          }

          await tester.pumpWidget(const SizedBox.shrink());
          ctrl.dispose();
        }

        expect(failures, isEmpty, reason: failures.join('\n'));
        expect(matchedNodes, 337);

        // Tier B: render all 18 golden routes at 360x640 and verify valid
        // finite container bounds matching Web CSS structural widths/positions.
        final styleTableFile = _findStyleTableFile();
        expect(styleTableFile, isNotNull);
        final goldenRoutes = (doc['golden_routes'] as List<Object?>)
            .cast<Map<String, Object?>>();
        expect(goldenRoutes.length, 18);

        var placedContainers = 0;
        var matchingStructuralXWidth = 0;
        for (final gr in goldenRoutes) {
          final routeName = gr['route_name'] as String;
          final routeFile = _findGoldenRouteFile(routeName);
          expect(routeFile, isNotNull, reason: 'Missing $routeName');

          final ctrl = RuntimeController();
          if (routeName == 'search_dashboard') {
            final linked = FlutterDevtools.linkScreenBytes(
              routeFile!.readAsBytesSync(),
            )!;
            ctrl
              ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
              ..loadLayoutBytes(linked, routePath: '/$routeName');
          } else {
            ctrl
              ..loadStyleTableBytes(styleTableFile!.readAsBytesSync())
              ..loadLayoutBytes(
                routeFile!.readAsBytesSync(),
                routePath: '/$routeName',
              );
          }

          await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
          await tester.pump();

          final webBounds = (gr['web_bounds'] as Map<String, Object?>)
              .cast<String, Map<String, Object?>>();
          for (final cid
              in (gr['container_ids'] as List<Object?>).cast<String>()) {
            final gk = ctrl.globalKeyForId(cid);
            final ro = gk.currentContext?.findRenderObject();
            if (ro is RenderBox && ro.hasSize) {
              placedContainers++;
              expect(ro.size.width.isFinite && ro.size.width >= 0, isTrue);
              expect(ro.size.height.isFinite && ro.size.height >= 0, isTrue);
              final exp = webBounds[cid];
              if (exp != null) {
                final topLeft = ro.localToGlobal(Offset.zero);
                final expX = (exp['x'] as num).toDouble();
                final expW = (exp['width'] as num).toDouble();
                if ((topLeft.dx - expX).abs() <= 2.0 &&
                    (ro.size.width - expW).abs() <= 2.0) {
                  matchingStructuralXWidth++;
                }
              }
            }
          }

          await tester.pumpWidget(const SizedBox.shrink());
          ctrl.dispose();
        }
        expect(placedContainers, greaterThan(40));
        expect(matchingStructuralXWidth / placedContainers, greaterThan(0.85));
      },
    );
  });

  group('Phase 4 Sticky Layout, Rich Scroll, Overlays, Gestures & Lifecycle', () {
    testWidgets(
      'a scroll transition paints by its phase in the scroll viewport (§13)',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        Map<String, Object?> box(String id, String height, {bool fx = false}) =>
            <String, Object?>{
              'id': id,
              'type': 'BOX',
              'style': <String, Object?>{
                'width': '300px',
                'height': height,
                'flexShrink': '0',
              },
              if (fx)
                'scroll_transition': <String, Object?>{
                  'leading': <String, Object?>{'opacity': 0.0, 'offset_y': -20},
                  'trailing': <String, Object?>{'opacity': 0.0, 'offset_y': 20},
                },
            };
        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'st_feed',
            'type': 'SCROLL_VIEW',
            'style': <String, Object?>{
              'width': '300px',
              'height': '300px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              box('st_spacer', '250px'),
              box('st_card', '100px', fx: true),
              box('st_tail', '600px'),
            ],
          },
        });
        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();
        final render = tester.renderObject<RenderAetherScrollTransition>(
          find.byType(AetherScrollTransition),
        );
        // 250..350 in a 300-tall viewport: half hidden past the trailing edge.
        expect(render.phase, closeTo(0.5, 1e-3));
        final layer = render.debugLayer! as OpacityLayer;
        expect(layer.alpha, (0.5 * 255).round());
        // Scrolled 100 up: fully in view, the identity.
        await tester.drag(find.byType(Scrollable).first, const Offset(0, -100));
        await tester.pump();
        expect(render.phase, 0);
        expect((render.debugLayer! as OpacityLayer).alpha, 255);
      },
    );

    testWidgets(
      'CSS position: sticky clamps header to scroll viewport and pushes out at section end',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'scroll_root',
            'type': 'SCROLL_VIEW',
            'style': <String, Object?>{
              'width': '360px',
              'height': '200px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'spacer_before',
                'type': 'BOX',
                'style': <String, Object?>{
                  'width': '360px',
                  'height': '60px',
                  'flexShrink': '0',
                },
              },
              <String, Object?>{
                'id': 'section_a',
                'type': 'BOX',
                'style': <String, Object?>{
                  'display': 'flex',
                  'width': '360px',
                  'height': '240px',
                  'flexDirection': 'column',
                  'flexShrink': '0',
                },
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'sticky_hdr',
                    'type': 'BOX',
                    'style': <String, Object?>{
                      'position': 'sticky',
                      'top': '10px',
                      'width': '360px',
                      'height': '40px',
                      'flexShrink': '0',
                    },
                  },
                  <String, Object?>{
                    'id': 'section_body',
                    'type': 'BOX',
                    'style': <String, Object?>{
                      'width': '360px',
                      'height': '200px',
                      'flexShrink': '0',
                    },
                  },
                ],
              },
              <String, Object?>{
                'id': 'tail_spacer',
                'type': 'BOX',
                'style': <String, Object?>{
                  'width': '360px',
                  'height': '400px',
                  'flexShrink': '0',
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(
            AetherHost(controller: ctrl),
            size: const Size(360, 200),
          ),
        );
        await tester.pump();

        double headerGlobalY() =>
            (ctrl
                        .globalKeyForId('sticky_hdr')
                        .currentContext!
                        .findRenderObject()!
                    as RenderBox)
                .localToGlobal(Offset.zero)
                .dy;

        // At scroll=0, header starts at y=60 (> inset.top=10).
        expect(headerGlobalY(), closeTo(60.0, 0.5));

        final sc = ctrl.scrollControllerFor('scroll_root');
        // Scroll to 100: section_a spans [-40, 200]; sticky_hdr clamps to y=10!
        sc.jumpTo(100.0);
        await tester.pump();
        expect(headerGlobalY(), closeTo(10.0, 0.5));

        // Scroll to 280: section_a bottom is at 300 - 280 = 20, so the 40dp
        // header is pushed up to 20 - 40 = -20!
        sc.jumpTo(280.0);
        await tester.pump();
        expect(headerGlobalY(), closeTo(-20.0, 0.5));
      },
    );

    testWidgets(
      'SCROLL_VIEW supports active_item_state_key, end_reached + is_loading_key, item align, and auto-advance',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        _loadSpec(ctrl, <String, Object?>{
          'initial_state': <String, Object?>{'end_hits': 0},
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{
              'display': 'flex',
              'width': '300px',
              'height': '200px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'carousel',
                'type': 'SCROLL_VIEW',
                'scroll_active_item_state_key': 'active_idx',
                'scroll_end_reached_threshold': 0.75,
                'scroll_is_loading_key': 'loading_more',
                'scroll_indicator_visible': false,
                'scroll_overscroll_mode': 'NEVER',
                'scroll_snap_mode': 'START',
                'scroll_snap_deceleration': 'NORMAL',
                'style': <String, Object?>{
                  'width': '300px',
                  'height': '100px',
                  'flexDirection': 'column',
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onEndReached',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'end_hits',
                        'value_expr': <String, Object?>{
                          'call': <String, Object?>{
                            'function': '_+_',
                            'args': <Object?>[
                              <String, Object?>{'ident': 'end_hits'},
                              <String, Object?>{'const': 1},
                            ],
                          },
                        },
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onScroll',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'last_scroll_y',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'scrollY',
                          },
                        },
                      },
                    ],
                  },
                ],
                'children': <Object?>[
                  for (var i = 0; i < 5; i++)
                    <String, Object?>{
                      'id': 'item_$i',
                      'type': 'BOX',
                      'style': <String, Object?>{
                        'width': '300px',
                        'height': '100px',
                        'flexShrink': '0',
                      },
                    },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(
            AetherHost(controller: ctrl),
            size: const Size(300, 200),
          ),
        );
        await tester.pump();

        expect(ctrl.stateStore.getString('active_idx'), '0');

        // Dispatch SCROLL_NODE to item 2 aligned start.
        await ctrl.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 12,
            payloadTag: 12,
            payload: ScrollNodeCommandPayload(
              targetNodeId: 'carousel',
              x: 0.0,
              y: 0.0,
              deltaX: 0.0,
              deltaY: 0.0,
              relative: false,
              animated: false,
              itemIndex: 2,
              align: 'start',
              autoAdvanceIntervalMs: 0,
              autoAdvanceLoop: false,
              autoAdvanceCancelOnInteraction: true,
            ),
            once: false,
          ),
        );
        await tester.pump();

        final sc = ctrl.scrollControllerFor('carousel');
        expect(sc.offset, closeTo(200.0, 0.5));
        expect(ctrl.stateStore.getString('active_idx'), '2');
        expect(ctrl.stateStore.getString('last_scroll_y'), isNotNull);

        // Guard endReached with loading_more = 'true'.
        ctrl.stateStore.setString('loading_more', 'true');
        sc.jumpTo(350.0); // > 400 * 0.75 = 300
        await tester.pump();
        expect(ctrl.stateStore.getString('end_hits'), '0');

        // Clear loading_more and scroll back then into threshold.
        sc.jumpTo(100.0);
        await tester.pump();
        ctrl.stateStore.setString('loading_more', 'false');
        sc.jumpTo(360.0);
        await tester.pump();
        expect(ctrl.stateStore.getString('end_hits'), '1');

        // Start auto-advance from item 0 (sc.jumpTo(0)) every 100ms.
        sc.jumpTo(0.0);
        await tester.pump();
        await ctrl.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 12,
            payloadTag: 12,
            payload: ScrollNodeCommandPayload(
              targetNodeId: 'carousel',
              x: 0.0,
              y: 0.0,
              deltaX: 0.0,
              deltaY: 0.0,
              relative: false,
              animated: false,
              align: 'start',
              autoAdvanceIntervalMs: 100,
              autoAdvanceLoop: true,
              autoAdvanceCancelOnInteraction: true,
            ),
            once: false,
          ),
        );
        await tester.pump(const Duration(milliseconds: 120));
        await tester.pump();
        // Cancel periodic auto-advance timer before test teardown.
        await ctrl.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 12,
            payloadTag: 12,
            payload: ScrollNodeCommandPayload(
              targetNodeId: 'carousel',
              x: 0.0,
              y: 0.0,
              deltaX: 0.0,
              deltaY: 0.0,
              relative: false,
              animated: false,
              align: 'start',
              autoAdvanceIntervalMs: 0,
              autoAdvanceLoop: false,
              autoAdvanceCancelOnInteraction: true,
            ),
            once: false,
          ),
        );
        await tester.pump();
        expect(sc.offset, closeTo(100.0, 0.5));
      },
    );

    testWidgets(
      'Popovers support toggle/show/hide & mutual exclusion; bottom-sheet expands on drag-up, dismisses on drag-down, and supports auto-dismiss',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{
              'display': 'flex',
              'width': '360px',
              'height': '640px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'btn_pop1',
                'type': 'BUTTON',
                'label': 'Toggle Pop 1',
                'popover_target_id': 'pop1',
                'popover_target_action': 'toggle',
              },
              <String, Object?>{
                'id': 'btn_pop2',
                'type': 'BUTTON',
                'label': 'Show Pop 2',
                'popover_target_id': 'pop2',
                'popover_target_action': 'show',
              },
              <String, Object?>{
                'id': 'pop1',
                'type': 'BOX',
                'popover_mode': 'auto',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'pop1_txt',
                    'type': 'TEXT',
                    'text': 'Popover One Body',
                  },
                ],
              },
              <String, Object?>{
                'id': 'pop2',
                'type': 'BOX',
                'popover_mode': 'auto',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'pop2_txt',
                    'type': 'TEXT',
                    'text': 'Popover Two Body',
                  },
                ],
              },
              <String, Object?>{
                'id': 'interactive_sheet',
                'type': 'DIALOG',
                'dialog_visible_key': 'peek_sheet_open',
                'dialog_presentation': 'BOTTOM_SHEET',
                'dialog_sheet_peek_fraction': 0.5,
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'peek_sheet_body',
                    'type': 'BOX',
                    'style': <String, Object?>{
                      'width': '360px',
                      'height': '560px',
                    },
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'peek_sheet_txt',
                        'type': 'TEXT',
                        'text': 'Interactive Peek Sheet',
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'sheet_dlg',
                'type': 'DIALOG',
                'dialog_visible_key': 'sheet_open',
                'dialog_presentation': 'BOTTOM_SHEET',
                'dialog_sheet_peek_fraction': 0.5,
                'dialog_auto_dismiss_ms': 500,
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'sheet_txt',
                    'type': 'TEXT',
                    'text': 'Half Sheet Toast',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();

        expect(find.text('Popover One Body', findRichText: true), findsNothing);
        expect(find.text('Popover Two Body', findRichText: true), findsNothing);

        await tester.tap(find.text('Toggle Pop 1'));
        await tester.pump();
        expect(
          find.text('Popover One Body', findRichText: true),
          findsOneWidget,
        );
        expect(ctrl.stateStore.getString('popover.pop1.open'), 'true');

        // Opening auto popover 2 closes auto popover 1.
        await tester.tap(find.text('Show Pop 2'));
        await tester.pump();
        expect(find.text('Popover One Body', findRichText: true), findsNothing);
        expect(
          find.text('Popover Two Body', findRichText: true),
          findsOneWidget,
        );

        // Close pop2 via light dismiss before testing bottom-sheet gestures.
        ctrl.stateStore.setString('popover.pop2.open', 'false');
        await tester.pump();

        // Open interactive 0.5 peek bottom sheet -> top starts at >= 320dp.
        ctrl.stateStore.setString('peek_sheet_open', 'true');
        await tester.pump();
        final peekTopBefore = tester
            .getTopLeft(find.text('Interactive Peek Sheet', findRichText: true))
            .dy;
        expect(peekTopBefore, greaterThanOrEqualTo(320.0));

        // Drag upward -> expands beyond 0.5 peek height!
        await tester.timedDrag(
          find.text('Interactive Peek Sheet', findRichText: true),
          const Offset(0, -120),
          const Duration(milliseconds: 80),
        );
        await tester.pump();
        final peekTopExpanded = tester
            .getTopLeft(find.text('Interactive Peek Sheet', findRichText: true))
            .dy;
        expect(peekTopExpanded, lessThan(peekTopBefore - 80.0));
        expect(ctrl.stateStore.getString('peek_sheet_open'), 'true');

        // Drag downward -> dismisses sheet!
        await tester.timedDrag(
          find.text('Interactive Peek Sheet', findRichText: true),
          const Offset(0, 140),
          const Duration(milliseconds: 80),
        );
        await tester.pump();
        expect(ctrl.stateStore.getString('peek_sheet_open'), 'false');

        // Open bottom-sheet dialog with 500ms auto-dismiss.
        ctrl.stateStore.setString('sheet_open', 'true');
        await tester.pump();
        expect(
          find.text('Half Sheet Toast', findRichText: true),
          findsOneWidget,
        );

        await tester.pump(const Duration(milliseconds: 550));
        await tester.pump();
        expect(ctrl.stateStore.getString('sheet_open'), 'false');
        expect(find.text('Half Sheet Toast', findRichText: true), findsNothing);
      },
    );

    testWidgets(
      'Gestures support drag_x/y_key, onSwipe, and draggable -> drop target',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{
              'display': 'flex',
              'width': '360px',
              'height': '400px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'drag_chip',
                'type': 'BOX',
                'draggable': true,
                'text_value': 'card_42',
                'gesture': <String, Object?>{
                  'drag_x_key': 'dx_state',
                  'drag_y_key': 'dy_state',
                },
                'style': <String, Object?>{'width': '100px', 'height': '60px'},
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onSwipe',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'swipe_dir',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'direction',
                          },
                        },
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'drop_bin',
                'type': 'BOX',
                'style': <String, Object?>{
                  'marginTop': '40px',
                  'width': '200px',
                  'height': '100px',
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onDrop',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'dropped_val',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'data',
                          },
                        },
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();

        final chipCenter = tester.getCenter(
          find.byKey(ctrl.globalKeyForId('drag_chip')),
        );
        final binCenter = tester.getCenter(
          find.byKey(ctrl.globalKeyForId('drop_bin')),
        );
        await tester.timedDragFrom(
          chipCenter,
          binCenter - chipCenter,
          const Duration(milliseconds: 50),
        );
        await tester.pump();

        expect(ctrl.stateStore.getString('dropped_val'), 'card_42');
        expect(
          double.parse(ctrl.stateStore.getString('dy_state') ?? '0'),
          greaterThan(50.0),
        );
        expect(ctrl.stateStore.getString('swipe_dir'), 'down');
      },
    );

    testWidgets(
      'a collapsing header draws over its scroll view and collapses with it',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'inbox_screen',
            'type': 'BOX',
            'style': <String, Object?>{'width': '360px', 'height': '600px'},
            'collapsing_header': <String, Object?>{
              'variant': 1,
              'collapsed_fraction_key': 'inboxCollapsed',
              'snap': false,
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'inbox_bar',
                'type': 'APP_BAR',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'inbox_title',
                    'type': 'TEXT',
                    'text_value': 'Inbox',
                  },
                  <String, Object?>{
                    'id': 'inbox_search',
                    'type': 'TEXT',
                    'text_value': 'Search',
                  },
                ],
              },
              <String, Object?>{
                'id': 'inbox_list',
                'type': 'SCROLL_VIEW',
                'style': <String, Object?>{
                  'flexDirection': 'column',
                  'flexGrow': 1,
                },
                'children': <Object?>[
                  for (var i = 0; i < 120; i++)
                    <String, Object?>{
                      'id': 'row_$i',
                      'type': 'TEXT',
                      'text_value': 'Message $i',
                      'style': <String, Object?>{'height': '60px'},
                    },
                ],
              },
            ],
          },
        });
        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();
        await tester.pump();

        Finder byId(String id) => find.byKey(ctrl.globalKeyForId(id));
        expect(byId('inbox_search'), findsOneWidget);
        // The title is the platform's app-bar text (large while expanded).
        expect(find.text('Inbox'), findsWidgets);
        expect(ctrl.stateStore.getString('inboxCollapsed'), '0');
        // The content starts below the expanded (152 dp) Material header.
        expect(tester.getTopLeft(byId('row_0')).dy, greaterThanOrEqualTo(152));

        await tester.drag(byId('row_2'), const Offset(0, -44));
        await tester.pump();
        await tester.pump();
        expect(
          double.parse(ctrl.stateStore.getString('inboxCollapsed') ?? '0'),
          closeTo(0.5, 0.05),
        );
        await tester.drag(byId('row_4'), const Offset(0, -300));
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('inboxCollapsed'), '1');
        await tester.drag(byId('inbox_list'), const Offset(0, 2000));
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('inboxCollapsed'), '0');
      },
    );

    testWidgets(
      'pinch end actions run once, pinch then rotate, when the last pointer lifts',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{'width': '360px', 'height': '400px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'photo',
                'type': 'BOX',
                'gesture': <String, Object?>{
                  'scale_key': 'zoom',
                  'min_scale': 1,
                  'max_scale': 4,
                },
                'style': <String, Object?>{'width': '300px', 'height': '300px'},
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onPinchEnd',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'pinch_end',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'type',
                          },
                        },
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onRotateEnd',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'rotate_end',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'type',
                          },
                        },
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();

        final center = tester.getCenter(
          find.byKey(ctrl.globalKeyForId('photo')),
        );
        final a = await tester.startGesture(center - const Offset(20, 0));
        final b = await tester.startGesture(center + const Offset(20, 0));
        await tester.pump();
        for (var i = 1; i <= 5; i++) {
          await a.moveTo(center - Offset(20.0 + 12 * i, 0));
          await b.moveTo(center + Offset(20.0 + 12 * i, 0));
          await tester.pump();
        }
        expect(
          double.parse(ctrl.stateStore.getString('zoom') ?? '0'),
          closeTo(4, 0.05),
        );

        await b.up();
        await tester.pump();
        expect(ctrl.stateStore.getString('pinch_end'), isNull);
        expect(ctrl.stateStore.getString('rotate_end'), isNull);

        await a.up();
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('pinch_end'), 'onPinchEnd');
        expect(ctrl.stateStore.getString('rotate_end'), 'onRotateEnd');
        expect(
          double.parse(ctrl.stateStore.getString('zoom') ?? '0'),
          closeTo(4, 1e-6),
        );
      },
    );

    testWidgets(
      'Visibility observers & visibility_group elect topmost winner once and respect dwell_ms',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        _loadSpec(ctrl, <String, Object?>{
          'initial_state': <String, Object?>{'impressions': 0},
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{
              'display': 'flex',
              'width': '300px',
              'height': '300px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'card_a',
                'type': 'BOX',
                'style': <String, Object?>{'width': '200px', 'height': '80px'},
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onActive',
                    'visibility_group': 'promo_banner',
                    'dwell_ms': 200,
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'impressions',
                        'value_expr': <String, Object?>{
                          'call': <String, Object?>{
                            'function': '_+_',
                            'args': <Object?>[
                              <String, Object?>{'ident': 'impressions'},
                              <String, Object?>{'const': 1},
                            ],
                          },
                        },
                      },
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'winner',
                        'value': 'card_a',
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'card_b',
                'type': 'BOX',
                'style': <String, Object?>{'width': '200px', 'height': '80px'},
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onActive',
                    'visibility_group': 'promo_banner',
                    'dwell_ms': 200,
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'impressions',
                        'value_expr': <String, Object?>{
                          'call': <String, Object?>{
                            'function': '_+_',
                            'args': <Object?>[
                              <String, Object?>{'ident': 'impressions'},
                              <String, Object?>{'const': 1},
                            ],
                          },
                        },
                      },
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'winner',
                        'value': 'card_b',
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();
        // Before 200ms dwell, impression has not fired yet.
        expect(ctrl.stateStore.getString('impressions'), '0');

        await tester.pump(const Duration(milliseconds: 220));
        // Both card_a and card_b share visibility_group 'promo_banner', so
        // topmost card_a wins and impressions increments to 1!
        expect(ctrl.stateStore.getString('impressions'), '1');
        expect(ctrl.stateStore.getString('winner'), 'card_a');
      },
    );

    testWidgets(
      'UIScreen.lifecycle_scopes, node onUnmount, and ERROR_BOUNDARY switch live',
      (tester) async {
        final ctrl = RuntimeController();

        _loadSpec(ctrl, <String, Object?>{
          'initial_state': <String, Object?>{'tab': 'a', 'scope_log': ''},
          'lifecycle_scopes': <Object?>[
            <String, Object?>{
              'id': 'scope_1',
              'guard': <String, Object?>{
                'call': <String, Object?>{
                  'function': '_==_',
                  'args': <Object?>[
                    <String, Object?>{'ident': 'tab'},
                    <String, Object?>{'const': 'a'},
                  ],
                },
              },
              'on_mount': <Object?>[
                <String, Object?>{
                  'kind': 'set_state',
                  'key': 'scope_log',
                  'value_expr': <String, Object?>{
                    'call': <String, Object?>{
                      'function': '_+_',
                      'args': <Object?>[
                        <String, Object?>{'ident': 'scope_log'},
                        <String, Object?>{'const': 'enter1;'},
                      ],
                    },
                  },
                },
              ],
              'on_unmount': <Object?>[
                <String, Object?>{
                  'kind': 'set_state',
                  'key': 'scope_log',
                  'value_expr': <String, Object?>{
                    'call': <String, Object?>{
                      'function': '_+_',
                      'args': <Object?>[
                        <String, Object?>{'ident': 'scope_log'},
                        <String, Object?>{'const': 'leave1;'},
                      ],
                    },
                  },
                },
              ],
            },
          ],
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{'width': '300px', 'height': '300px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'eb_1',
                'type': 'ERROR_BOUNDARY',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'healthy_child',
                    'type': 'TEXT',
                    'text': 'Healthy Content',
                    'actions': <Object?>[
                      <String, Object?>{
                        'trigger': 'onUnmount',
                        'commands': <Object?>[
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'unmounted_healthy',
                            'value': 'yes',
                          },
                        ],
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'fallback_child',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'fallback_txt',
                        'type': 'TEXT',
                        'text': 'Recovered Fallback',
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        // Scope 1 entered synchronously during loadLayoutBytes!
        expect(ctrl.stateStore.getString('scope_log'), 'enter1;');

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();

        expect(
          find.text('Healthy Content', findRichText: true),
          findsOneWidget,
        );
        expect(
          find.text('Recovered Fallback', findRichText: true),
          findsNothing,
        );

        // Switching tab -> 'b' leaves scope 1 synchronously!
        ctrl.stateStore.setString('tab', 'b');
        expect(ctrl.stateStore.getString('scope_log'), 'enter1;leave1;');

        // Tripping error boundary eb_1 swaps Healthy Content -> Fallback
        // AND fires healthy_child's onUnmount!
        ctrl.markErrorBoundary('eb_1', errored: true);
        await tester.pump();

        expect(find.text('Healthy Content', findRichText: true), findsNothing);
        expect(
          find.text('Recovered Fallback', findRichText: true),
          findsOneWidget,
        );
        expect(ctrl.stateStore.getString('unmounted_healthy'), 'yes');

        await tester.pumpWidget(const SizedBox.shrink());
        ctrl.dispose();
      },
    );

    testWidgets(
      'SUSPENSE shows its FALLBACK while a suspension source is pending',
      (tester) async {
        final ctrl = RuntimeController();
        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'style': <String, Object?>{'width': '300px', 'height': '300px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'sus_1',
                'type': 'SUSPENSE',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'sus_fb',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'sus_fb_txt',
                        'type': 'TEXT',
                        'text': 'Waiting',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'sus_content',
                    'type': 'TEXT',
                    'text': 'Loaded Content',
                    'actions': <Object?>[
                      <String, Object?>{
                        'trigger': 'onUnmount',
                        'commands': <Object?>[
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'unmounted_content',
                            'value': 'yes',
                          },
                        ],
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });
        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();

        // Settled: the content, never the FALLBACK.
        expect(find.text('Loaded Content', findRichText: true), findsOneWidget);
        expect(find.text('Waiting', findRichText: true), findsNothing);

        // A source finds the SUSPENSE (not through its FALLBACK) and holds it
        // pending: the FALLBACK shows, the content stays mounted but hidden.
        final content = ctrl.tree.findById('sus_content');
        final fallbackText = ctrl.tree.findById('sus_fb_txt');
        expect(ctrl.nearestSuspenseId(content), 'sus_1');
        expect(ctrl.nearestSuspenseId(fallbackText), isNull);
        ctrl.suspendSuspense('sus_1', 'src_a');
        ctrl.suspendSuspense('sus_1', 'src_b');
        await tester.pump();
        expect(ctrl.stateStore.getString('sys.suspense_pending'), 'sus_1');
        expect(find.text('Waiting', findRichText: true), findsOneWidget);
        expect(ctrl.stateStore.getString('unmounted_content'), isNull);

        // Pending until every source settles.
        ctrl.settleSuspense('src_a');
        await tester.pump();
        expect(find.text('Waiting', findRichText: true), findsOneWidget);
        ctrl.settleSuspense('src_b');
        await tester.pump();
        expect(ctrl.stateStore.getString('sys.suspense_pending'), '');
        expect(find.text('Waiting', findRichText: true), findsNothing);
        expect(find.text('Loaded Content', findRichText: true), findsOneWidget);
        expect(ctrl.stateStore.getString('unmounted_content'), isNull);

        await tester.pumpWidget(const SizedBox.shrink());
        ctrl.dispose();
      },
    );

    testWidgets(
      'horizontal-only swipe row inside vertical ScrollView preserves scrolling and handles swipes',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'swipe_scroll',
            'type': 'SCROLL_VIEW',
            'scroll_offset_key': 'scroll_y',
            'style': <String, Object?>{'width': '320px', 'height': '300px'},
            'children': <Object?>[
              for (var i = 0; i < 8; i++)
                <String, Object?>{
                  'id': 'row_$i',
                  'type': 'BOX',
                  'style': <String, Object?>{
                    'width': '320px',
                    'height': '100px',
                  },
                  'gesture': <String, Object?>{'drag_axis': 1},
                  'actions': <Object?>[
                    <String, Object?>{
                      'trigger': 'onSwipeLeft',
                      'commands': <Object?>[
                        <String, Object?>{
                          'kind': 'set_state',
                          'key': 'swipe_res',
                          'value': 'left_$i',
                        },
                      ],
                    },
                    <String, Object?>{
                      'trigger': 'onSwipeRight',
                      'commands': <Object?>[
                        <String, Object?>{
                          'kind': 'set_state',
                          'key': 'swipe_res',
                          'value': 'right_$i',
                        },
                      ],
                    },
                  ],
                },
            ],
          },
        });

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();

        // Vertical drag on a swipeable row must scroll the vertical ScrollView.
        await tester.drag(
          find.byKey(ctrl.globalKeyForId('row_1')),
          const Offset(0, -180),
        );
        await tester.pumpAndSettle();
        expect(
          double.tryParse(ctrl.stateStore.getString('scroll_y') ?? '0') ?? 0.0,
          greaterThan(20.0),
        );
        expect(ctrl.stateStore.getString('swipe_res'), isNull);

        // Horizontal swipe left/right on a visible row fires onSwipeLeft / onSwipeRight.
        await tester.drag(
          find.byKey(ctrl.globalKeyForId('row_2')),
          const Offset(-140, 0),
        );
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('swipe_res'), 'left_2');

        await tester.drag(
          find.byKey(ctrl.globalKeyForId('row_2')),
          const Offset(140, 0),
        );
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('swipe_res'), 'right_2');
      },
    );

    testWidgets(
      'SCROLL_VIEW pull-to-refresh fires onRefresh without invoking onRefreshRequired',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        var routeReloads = 0;
        ctrl.onRefreshRequired = (_) => routeReloads++;
        _loadSpec(ctrl, <String, Object?>{
          'root': <String, Object?>{
            'id': 'ptr_scroll',
            'type': 'SCROLL_VIEW',
            'scroll_refreshing': false,
            'disable_nested_scroll': true,
            'style': <String, Object?>{'width': '320px', 'height': '360px'},
            'state_bindings': <Object?>[
              <String, Object?>{
                'key': 'refreshing',
                'ast': <String, Object?>{'ident': 'is_syncing'},
              },
            ],
            'actions': <Object?>[
              <String, Object?>{
                'trigger': 'onRefresh',
                'commands': <Object?>[
                  <String, Object?>{
                    'kind': 'set_state',
                    'key': 'is_syncing',
                    'value': 'true',
                  },
                  <String, Object?>{
                    'kind': 'set_state',
                    'key': 'ptr_count',
                    'value': '1',
                  },
                ],
              },
            ],
            'children': <Object?>[
              for (var i = 0; i < 6; i++)
                <String, Object?>{
                  'id': 'ptr_item_$i',
                  'type': 'BOX',
                  'style': <String, Object?>{
                    'width': '320px',
                    'height': '90px',
                  },
                },
            ],
          },
        });

        await tester.pumpWidget(_wrapViewport(AetherHost(controller: ctrl)));
        await tester.pump();
        expect(find.byType(RefreshIndicator), findsOneWidget);
        expect(ctrl.stateStore.getString('ptr_count'), isNull);

        await tester.fling(
          find.byType(RefreshIndicator),
          const Offset(0, 300),
          1000,
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 500));

        expect(ctrl.stateStore.getString('ptr_count'), '1');
        expect(ctrl.stateStore.getString('is_syncing'), 'true');
        expect(routeReloads, 0);

        // Clearing reactive `refreshing` settles the RefreshIndicator completer.
        ctrl.stateStore.setString('is_syncing', 'false');
        await tester.pumpAndSettle();
        expect(routeReloads, 0);
      },
    );
  });
}
