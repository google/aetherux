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

/// End-to-end interaction tests over the real compiled aetherux lessons.
///
/// Each test mounts a lesson's compiled route in an `AetherHost` and
/// drives it the way a user would -- taps, typing, drags -- through Flutter's
/// hit testing, gesture arena and text input, then asserts what the screen
/// shows. A lesson transport serves `apps/aetherux/src/resources/*` for
/// resource fetches and server actions (as the dev server does) and resolves
/// navigations to the other compiled lessons. Mid-flow screenshots are written
/// to `TEST_UNDECLARED_OUTPUTS_DIR` as `aetherux_flow_<name>.png`.
library;

import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const Size _phone = Size(430, 932);

void main() {
  setUpAll(() async {
    await _loadFonts();
  });

  testWidgets('Lesson 2: counter, text inputs and derived validation', (
    tester,
  ) async {
    final h = await _LessonHarness.open(tester, 'jsx/02_interactive_states');
    expect(h.textOf('badge_counter_text'), '0');

    await h.tapText('Increment');
    await h.tapText('Increment');
    await h.tapText('Decrement');
    expect(h.textOf('badge_counter_text'), '1');

    await h.typeInto(0, 'Ada');
    expect(h.hasText('Ada!'), isTrue, reason: 'greeting follows the name');
    expect(h.hasText('Stranger'), isFalse);

    await h.typeInto(1, '12');
    expect(h.hasText('Enter a five-digit ZIP code'), isTrue);
    await h.typeInto(1, '94043');
    expect(
      h.hasText('Enter a five-digit ZIP code'),
      isFalse,
      reason: 'the derived error clears for a valid ZIP code',
    );

    await h.typeInto(2, 'Ships SDUI on Flutter.');
    expect(h.hasText('Ships SDUI on Flutter.'), isTrue);
    expect(h.hasText('No bio provided'), isFalse);
    await h.capture('02_interactive_states');
    await h.close();
  });

  testWidgets('Lesson 2: header Next and Previous navigate between lessons', (
    tester,
  ) async {
    final h = await _LessonHarness.open(tester, 'jsx/02_interactive_states');
    await h.tapText('Next ▶');
    expect(h.hasText('Lesson 3', contains: true), isTrue);
    expect(h.transport.navigations, isNotEmpty);
    await h.tapText('◀ Previous');
    expect(h.hasText('Lesson 2: State and user inputs'), isTrue);
    await h.close();
  });

  testWidgets('Lesson 5: typing filters the client-side repeater', (
    tester,
  ) async {
    // Tall enough that both feeds are built (the repeater is lazy).
    final h = await _LessonHarness.open(
      tester,
      'jsx/05_scroll_repeating_feeds',
      size: const Size(430, 2600),
    );
    const google = 'Google Announces Aether UX: A New Approach to SDUI';
    const kotlin = 'Understanding Dynamic Layout Loops in UI Frameworks';
    // Each story shows in the static feed and the filtered repeater.
    expect(h.countText(google), 2);
    expect(h.countText(kotlin), 2);

    await h.typeInto(0, 'kotlin');
    expect(h.countText(kotlin), 2, reason: 'the matching story stays');
    expect(h.countText(google), 1, reason: 'only the static copy remains');

    await h.typeInto(0, '');
    expect(h.countText(google), 2, reason: 'clearing the filter restores it');
    await h.close();
  });

  for (final platform in const <TargetPlatform>[
    TargetPlatform.android,
    TargetPlatform.iOS,
  ]) {
    final label = platform == TargetPlatform.iOS ? 'Cupertino' : 'Material';

    testWidgets('Lesson 9 ($label): add, complete, filter and delete todos', (
      tester,
    ) async {
      final h = await _LessonHarness.open(
        tester,
        'jsx/09_todomvc',
        platform: platform,
      );
      expect(h.textOf('lbl_items_left'), '2 items left');

      await h.typeInto(0, 'Write interaction tests');
      await h.submitText();
      expect(h.hasText('Write interaction tests'), isTrue);
      expect(h.textOf('lbl_items_left'), '3 items left');
      await h.capture('09_todomvc_added_${platform.name}');

      // Complete the first todo.
      await h.tapCheckbox(0);
      expect(h.textOf('lbl_items_left'), '2 items left');

      await h.tapText('Active');
      expect(h.hasText('Learn Aether fundamentals'), isFalse);
      expect(h.hasText('Write interaction tests'), isTrue);
      await h.tapText('Completed');
      expect(h.hasText('Learn Aether fundamentals'), isTrue);
      expect(h.hasText('Write interaction tests'), isFalse);
      await h.tapText('All');

      await h.tapText('Clear completed');
      expect(h.hasText('Learn Aether fundamentals'), isFalse);
      expect(h.hasText('Deploy dev server on Cloudtop'), isFalse);

      // Delete the remaining first row with its trash button.
      final before = h.countText('Verify hot reload sync');
      await h.tapNode('btn_delete_todo');
      expect(h.countText('Verify hot reload sync'), before - 1);
      expect(h.textOf('lbl_items_left'), '1 item left');
      await h.capture('09_todomvc_done_${platform.name}');
      await h.close();
    });

    testWidgets('Lesson 13 ($label): every form control writes its state', (
      tester,
    ) async {
      final h = await _LessonHarness.open(
        tester,
        'jsx/13_component_gallery',
        platform: platform,
      );

      final switchBefore = h.switchValue(0);
      await h.tapSwitch(0);
      expect(h.switchValue(0), !switchBefore);

      final syncBefore = h.checkboxValue(0);
      await h.tapCheckbox(0);
      expect(h.checkboxValue(0), !syncBefore);
      final metricsBefore = h.checkboxValue(1);
      await h.tapText('Share anonymous performance metrics');
      expect(
        h.checkboxValue(1),
        !metricsBefore,
        reason: 'tapping the label toggles its checkbox',
      );

      expect(h.countText('75%'), 2);
      await h.dragSlider(const Offset(-90, 0), fraction: 0.75);
      expect(h.countText('75%'), 0, reason: 'the slider moved the volume');

      await h.tapText('Monthly');
      expect(h.segmentedSelection(), 'Monthly');

      await h.tapText('Enterprise');
      expect(h.hasText('Starter'), isTrue, reason: 'the picker advanced');

      await h.tapText('Open inspector sheet');
      expect(h.hasText('Cluster inspector'), isTrue);
      await h.capture('13_component_gallery_sheet_${platform.name}');
      await h.tapText('Close inspector');
      expect(h.hasText('Cluster inspector'), isFalse);
      await h.close();
    });
  }

  testWidgets('Lesson 11: anchor links scroll to their section', (
    tester,
  ) async {
    final h = await _LessonHarness.open(tester, 'jsx/11_inpage_navigation');
    final before = h.scrollOffset();
    await h.tapAnchor('#faq');
    expect(h.scrollOffset(), greaterThan(before));
    expect(h.transport.navigations, isEmpty, reason: 'anchors stay in-page');
    await h.close();
  });

  testWidgets('Lesson 15: resource mount, delta Add/Update/Delete, reload', (
    tester,
  ) async {
    final h = await _LessonHarness.open(
      tester,
      'jsx/15_async_resources',
      size: const Size(430, 2600),
    );
    expect(h.transport.fetchUrls, contains('/resources/initial_feed.json'));
    expect(h.hasText('Coffee Maker Pro'), isTrue);
    expect(h.hasText('Wireless Noise-Canceling Earbuds'), isTrue);

    await h.tapText('Add');
    expect(h.hasText('Smart Watch Series 5'), isTrue);
    expect(h.hasText('Appended Smart Watch Series 5', contains: true), isTrue);

    await h.tapText('Update');
    expect(h.hasText('Coffee Maker Pro (20% OFF Sale!)'), isTrue);
    expect(h.hasText(r'$63.99'), isTrue);

    await h.tapText('Delete');
    expect(h.hasText('Wireless Noise-Canceling Earbuds'), isFalse);
    await h.capture('15_async_resources_mutated');

    await h.tapText('Reload from server');
    expect(h.hasText('Wireless Noise-Canceling Earbuds'), isTrue);
    expect(h.hasText('Coffee Maker Pro'), isTrue);
    await h.close();
  });

  testWidgets(
    'Lesson 16: optimistic save, rollback on 404, cross-screen sync',
    (tester) async {
      final h = await _LessonHarness.open(tester, 'jsx/16_entities');
      await h.tapText('Coffee Maker');
      final saved = h.findTextContaining('Saved: ');
      expect(saved, isNotNull);
      final startPrice = RegExp(r'\$([0-9.]+)').firstMatch(saved!)!.group(1)!;
      final raised = '\$${(double.parse(startPrice) + 10).toStringAsFixed(2)}';

      await h.tapText(r'+ $10');
      expect(
        h.hasText(raised),
        isTrue,
        reason: 'the draft shows the new price',
      );
      await h.tapText('Low Stock');
      await h.capture('16_entities_draft');

      await h.tapText('Save changes');
      expect(h.hasText('✓ Saved on every screen.'), isTrue);
      expect(h.hasText('Saved: $raised · Low Stock'), isTrue);
      expect(
        h.transport.serverActionUrls,
        contains('/resources/mutation_ack.json'),
      );

      // A save to a missing endpoint rolls the optimistic edit back.
      await h.tapSwitch(0);
      await h.tapText(r'+ $10');
      await h.tapText('Save changes');
      expect(h.hasText('HTTP 404 Not Found', contains: true), isTrue);
      expect(h.hasText('rolled back on every screen', contains: true), isTrue);
      expect(
        h.hasText('Saved: $raised · Low Stock'),
        isTrue,
        reason: 'the rejected price is rolled back to the last saved one',
      );
      await h.capture('16_entities_rolled_back');

      // Lesson 15 reads the same normalized entity.
      await h.tapText('Open Lesson 15 →');
      expect(h.hasText('Lesson 15: Async resources and state deltas'), isTrue);
      expect(h.hasText(raised), isTrue, reason: 'the saved price syncs across');
      expect(h.hasText('Low Stock'), isTrue);
      await h.capture('16_entities_synced_to_15');
      await h.close();
    },
  );

  testWidgets(
    'P3 (G6): router reload, system.refresh, and PopScreen navigation commands',
    (tester) async {
      final store = StateStore();
      addTearDown(store.dispose);
      final controller = RuntimeController(stateStore: store)
        ..loadStyleTableBytes(_fixtures.styleTable);
      addTearDown(controller.dispose);

      final refreshedRoutes = <String>[];
      controller.onRefreshRequired = refreshedRoutes.add;

      final route00 = _fixtures.routes['jsx/00_overview_hub']!;
      final route01 = _fixtures.routes['jsx/01_layout_fundamentals']!;
      controller
        ..registerStaticRoute('/jsx/00_overview_hub', route00)
        ..registerStaticRoute('/jsx/01_layout_fundamentals', route01)
        ..loadLayoutBytes(route00, routePath: '/jsx/00_overview_hub');

      expect(controller.currentPath, '/jsx/00_overview_hub');
      expect(controller.navigationBackStackPaths, <String>[
        '/jsx/00_overview_hub',
      ]);

      // Push /jsx/01_layout_fundamentals via navigate command.
      await controller.actionDispatcher.dispatchCommands(
        const <ClientCommand>[
          ClientCommand(
            commandType: 3,
            payloadTag: 3,
            payload: NavigateCommandPayload(
              screenId: '/jsx/01_layout_fundamentals',
            ),
            once: false,
          ),
        ],
        rowScope: Uint8List(0),
        isTrusted: true,
        depth: 0,
      );
      expect(controller.currentPath, '/jsx/01_layout_fundamentals');
      expect(controller.navigationBackStackPaths, <String>[
        '/jsx/00_overview_hub',
        '/jsx/01_layout_fundamentals',
      ]);

      // Reload current route via RuntimeController.reload() (c_aether_router_reload).
      await controller.reload();
      expect(refreshedRoutes, contains('/jsx/01_layout_fundamentals'));
      expect(controller.currentPath, '/jsx/01_layout_fundamentals');

      // Reload via 'system.refresh' host function.
      refreshedRoutes.clear();
      await controller.actionDispatcher.dispatchCommands(
        <ClientCommand>[
          ClientCommand(
            commandType: 25,
            payloadTag: 25,
            payload: InvokeHostFunctionCommandPayload(
              functionId: 'system.refresh',
              instanceId: '',
              args: const <String, ClientExpr>{},
              payload: Uint8List(0),
              payloadType: '',
              passEvent: false,
            ),
            once: false,
          ),
        ],
        rowScope: Uint8List(0),
        isTrusted: true,
        depth: 0,
      );
      await tester.pump();
      expect(refreshedRoutes, contains('/jsx/01_layout_fundamentals'));

      // Pop back to /jsx/00_overview_hub via navigate('back').
      await controller.actionDispatcher.dispatchCommands(
        const <ClientCommand>[
          ClientCommand(
            commandType: 3,
            payloadTag: 3,
            payload: NavigateCommandPayload(screenId: 'back'),
            once: false,
          ),
        ],
        rowScope: Uint8List(0),
        isTrusted: true,
        depth: 0,
      );
      expect(controller.currentPath, '/jsx/00_overview_hub');
      expect(controller.navigationBackStackPaths, <String>[
        '/jsx/00_overview_hub',
      ]);
    },
  );
}

/// Mounts and drives one compiled lesson.
final class _LessonHarness {
  _LessonHarness._(this.tester, this.platform);

  static Future<_LessonHarness> open(
    WidgetTester tester,
    String route, {
    TargetPlatform platform = TargetPlatform.android,
    Size size = _phone,
  }) async {
    tester.view.physicalSize = size * 2;
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
    final h = _LessonHarness._(tester, platform);
    h.store = StateStore();
    h.transport = _LessonTransport(h);
    h.controller = RuntimeController(
      stateStore: h.store,
      transportDelegate: h.transport,
    )..loadStyleTableBytes(_fixtures.styleTable);
    h.load(route);
    await tester.pumpWidget(
      MediaQuery(
        data: MediaQueryData(size: size, devicePixelRatio: 2),
        child: WidgetsApp(
          color: const Color(0xFFF8FAFC),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, _, _) => builder(context),
          ),
          home: RepaintBoundary(
            key: h._boundaryKey,
            child: ColoredBox(
              color: const Color(0xFFF8FAFC),
              child: SizedBox.fromSize(
                size: size,
                child: AetherHost(
                  controller: h.controller,
                  platformOverride: platform,
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await h.settle();
    return h;
  }

  final WidgetTester tester;
  final TargetPlatform platform;
  late final StateStore store;
  late final RuntimeController controller;
  late final _LessonTransport transport;
  final GlobalKey _boundaryKey = GlobalKey();

  /// Loads the compiled lesson [route] (`jsx/<name>`) with its mock state.
  void load(String route) {
    final bytes = _fixtures.routes[route];
    if (bytes == null) {
      throw StateError('No compiled route $route in runfiles');
    }
    controller.loadLayoutBytes(bytes, routePath: '/$route');
    final mock = _fixtures.mocks[route];
    if (mock != null) {
      store.applyJsonStateObject(mock);
    }
  }

  /// Lets microtasks, transport futures, native state notifications and
  /// frames run.
  ///
  /// The core posts state changes from native threads to the store's isolate
  /// port; the test's fake-async zone never delivers port messages, so each
  /// step yields to the real event loop before pumping a frame.
  Future<void> settle() async {
    for (var i = 0; i < 6; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  UpbTree get _tree => controller.tree;

  /// The rendered text of the node with `id` [nodeId].
  String textOf(String nodeId) {
    final node = _tree.findById(nodeId);
    expect(_tree.isValid(node), isTrue, reason: 'node #$nodeId must exist');
    return _tree.renderedText(node);
  }

  Finder _text(String text, {bool contains = false}) => contains
      ? find.textContaining(text, findRichText: true)
      : find.text(text, findRichText: true);

  bool hasText(String text, {bool contains = false}) =>
      _text(text, contains: contains).evaluate().isNotEmpty;

  int countText(String text) => _text(text).evaluate().length;

  /// The first rendered text containing [fragment], or `null`.
  String? findTextContaining(String fragment) {
    for (final element in _text(fragment, contains: true).evaluate()) {
      final widget = element.widget;
      if (widget is RichText) {
        return widget.text.toPlainText();
      }
      if (widget is Text) {
        return widget.data ?? widget.textSpan?.toPlainText();
      }
    }
    return null;
  }

  Future<void> _tapFinder(Finder finder, String what) async {
    expect(finder, findsWidgets, reason: '$what must be on screen');
    await tester.ensureVisible(finder.first);
    await tester.pump();
    await tester.tap(finder.first);
    await settle();
  }

  Future<void> tapText(String text) => _tapFinder(_text(text), 'text "$text"');

  /// Taps an `href="#anchor"` link, matched by its rendered label.
  Future<void> tapAnchor(String href) async {
    final label = <String, String>{
      '#intro': 'Introduction',
      '#features': 'Features',
      '#faq': 'FAQ',
    }[href];
    final finder = _text(label ?? href, contains: true);
    await _tapFinder(finder, 'anchor $href');
  }

  /// Taps the widget rendering the node with `id` [nodeId] (the first match).
  /// Inside a repeater the compiler scopes row ids as
  /// `<repeater>:k<row key>:<id>`, so those match by their last segment.
  Future<void> tapNode(String nodeId) async {
    final finder = find.byWidgetPredicate((w) {
      if (w is! NodeWidget || controller.viewportPtr == 0) {
        return false;
      }
      final id = UpbNode(w.handle).id(controller.viewportPtr);
      return id == nodeId || id.endsWith(':$nodeId');
    });
    await _tapFinder(finder, 'node #$nodeId');
  }

  /// Types [text] into the [index]-th text field, replacing its contents.
  Future<void> typeInto(int index, String text) async {
    final field = find.byType(EditableText).at(index);
    await tester.ensureVisible(field);
    await tester.pump();
    await tester.enterText(field, text);
    await settle();
  }

  /// Presses the keyboard's done / enter action on the focused field.
  Future<void> submitText() async {
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await settle();
  }

  Finder get _switches => find.byWidgetPredicate((w) => w is NodeSwitch);

  bool switchValue(int index) =>
      tester.widget<NodeSwitch>(_switches.at(index)).value;

  Future<void> tapSwitch(int index) =>
      _tapFinder(_switches.at(index), 'switch $index');

  Finder get _checkboxes => find.byType(NodeCheckbox);

  bool checkboxValue(int index) =>
      tester.widget<NodeCheckbox>(_checkboxes.at(index)).value;

  Future<void> tapCheckbox(int index) =>
      _tapFinder(_checkboxes.at(index), 'checkbox $index');

  /// Drags the first slider's thumb, which sits at [fraction] of the track,
  /// by [delta]. Cupertino sliders only hit-test the thumb (as on iOS), so
  /// the drag must start there rather than at the widget's center.
  Future<void> dragSlider(Offset delta, {required double fraction}) async {
    final slider = find.byType(NodeSlider).first;
    await tester.ensureVisible(slider);
    await tester.pump();
    final rect = tester.getRect(slider);
    // Both slider styles inset the track by roughly the thumb radius plus
    // padding at each end.
    const inset = 22.0;
    final thumb = Offset(
      rect.left + inset + (rect.width - 2 * inset) * fraction,
      rect.center.dy,
    );
    await tester.dragFrom(thumb, delta);
    await settle();
  }

  /// The selected option of the first segmented control on screen.
  String? segmentedSelection() {
    final cupertino = find.byType(CupertinoSlidingSegmentedControl<String>);
    if (cupertino.evaluate().isNotEmpty) {
      return tester
          .widget<CupertinoSlidingSegmentedControl<String>>(cupertino.first)
          .groupValue;
    }
    // Material pill: the selected segment's label is drawn semi-bold.
    for (final option in const <String>['Daily', 'Weekly', 'Monthly']) {
      final label = _text(option);
      if (label.evaluate().isEmpty) {
        continue;
      }
      final widget = label.evaluate().first.widget;
      final style = widget is RichText
          ? widget.text.style
          : (widget as Text).style;
      if (style?.fontWeight == FontWeight.w600) {
        return option;
      }
    }
    return null;
  }

  /// The offset of the screen's main vertical scrollable (the one with the
  /// most content).
  double scrollOffset() {
    ScrollPosition? best;
    for (final element in find.byType(Scrollable).evaluate()) {
      final position = (element as StatefulElement).state is ScrollableState
          ? (element.state as ScrollableState).position
          : null;
      if (position == null || position.axis != Axis.vertical) {
        continue;
      }
      if (best == null || position.maxScrollExtent > best.maxScrollExtent) {
        best = position;
      }
    }
    return best?.pixels ?? 0;
  }

  /// Writes a PNG of the viewport for the flow gallery.
  Future<void> capture(String name) async {
    final outDir = Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
    if (outDir == null || outDir.isEmpty) {
      return;
    }
    final bytes = await tester.runAsync(() async {
      final boundary =
          _boundaryKey.currentContext!.findRenderObject()!
              as RenderRepaintBoundary;
      final image = await boundary.toImage(pixelRatio: 2);
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      image.dispose();
      return data?.buffer.asUint8List();
    });
    if (bytes != null) {
      File('$outDir/aetherux_flow_$name.png').writeAsBytesSync(bytes);
    }
  }

  Future<void> close() async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
    controller.dispose();
    store.dispose();
  }
}

/// Serves the app's static resources and compiled routes like the dev server.
final class _LessonTransport implements TransportDelegate {
  _LessonTransport(this._harness);

  final _LessonHarness _harness;
  final List<String> fetchUrls = <String>[];
  final List<String> serverActionUrls = <String>[];
  final List<String> navigations = <String>[];

  static String _path(String url) => Uri.parse(url).path;

  @override
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  }) async {
    final path = _path(resolvedUrl);
    serverActionUrls.add(path);
    final body = _fixtures.resources[path];
    if (body == null) {
      return const ServerActionOutcome.failure(
        httpStatus: 404,
        errorMessage: 'HTTP 404 Not Found',
      );
    }
    final applied = _harness.store.applyServerActionResponse(
      contentType: 'application/json',
      body: body,
      targetStateKey: payload.targetStateKey,
      targetBinding: payload.targetBinding,
      isTrusted: isTrusted,
    );
    return applied
        ? const ServerActionOutcome.success(httpStatus: 200)
        : const ServerActionOutcome.failure(
            httpStatus: 200,
            errorMessage: 'Undecodable response body',
          );
  }

  @override
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  }) async {
    final path = _path(resolvedUrl);
    fetchUrls.add(path);
    final id = payload.resourceId.isNotEmpty
        ? payload.resourceId
        : payload.targetBinding;
    final body = _fixtures.resources[path];
    if (body == null) {
      _harness.store.setResourceError(id, 'HTTP 404 Not Found');
      return false;
    }
    return _harness.store.applyResourceResponse(
      id: id,
      contentType: 'application/json',
      body: body,
      isTrusted: isTrusted,
    );
  }

  @override
  Future<void> invalidateResources(
    String tagPattern, {
    required bool isTrusted,
  }) async {}

  @override
  Future<bool> navigateRemote(
    String destination, {
    required bool replace,
    required int transition,
  }) async {
    navigations.add(destination);
    var name = destination.trim();
    while (name.startsWith('/')) {
      name = name.substring(1);
    }
    final route = name.contains('/') ? name : 'jsx/$name';
    if (!_fixtures.routes.containsKey(route)) {
      return false;
    }
    _harness.load(route);
    return true;
  }
}

/// Compiled routes, style table, static resources and mock state from
/// runfiles, loaded once.
final class _Fixtures {
  _Fixtures({
    required this.styleTable,
    required this.routes,
    required this.resources,
    required this.mocks,
  });

  final Uint8List styleTable;

  /// Compiled native routes keyed `jsx/<name>`.
  final Map<String, Uint8List> routes;

  /// `apps/aetherux/src/resources/*` keyed by URL path (`/resources/x.json`).
  final Map<String, Uint8List> resources;

  /// `<route>.mock.json` keyed like [routes].
  final Map<String, String> mocks;
}

final _Fixtures _fixtures = _loadFixtures();

_Fixtures _loadFixtures() {
  Uint8List? styleTable;
  final routes = <String, Uint8List>{};
  final resources = <String, Uint8List>{};
  final mocks = <String, String>{};
  const routeMarker = '/compilers/jsx/native/aetherux/';
  const srcMarker = '/apps/aetherux/src/';
  for (final file in _runfiles()) {
    final path = file.path.replaceAll(r'\', '/');
    if (path.contains('/compilers/jsx/native/') &&
        path.endsWith('/style_table.pb')) {
      styleTable = file.readAsBytesSync();
    } else if (path.contains(routeMarker) && path.endsWith('.pb')) {
      final rel = path.substring(
        path.indexOf(routeMarker) + routeMarker.length,
      );
      routes[rel.substring(0, rel.length - 3)] = file.readAsBytesSync();
    } else if (path.contains('${srcMarker}resources/')) {
      final rel = path.substring(
        path.indexOf(srcMarker) + srcMarker.length - 1,
      );
      resources[rel] = file.readAsBytesSync();
    } else if (path.contains(srcMarker) && path.endsWith('.mock.json')) {
      final rel = path.substring(path.indexOf(srcMarker) + srcMarker.length);
      mocks[rel.substring(0, rel.length - '.mock.json'.length)] = file
          .readAsStringSync();
    }
  }
  if (styleTable == null || routes.isEmpty) {
    throw StateError('Compiled aetherux routes missing from runfiles');
  }
  return _Fixtures(
    styleTable: styleTable,
    routes: routes,
    resources: resources,
    mocks: mocks,
  );
}

Iterable<File> _runfiles() sync* {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir == null || srcDir.isEmpty || !Directory(srcDir).existsSync()) {
    return;
  }
  for (final entity in Directory(
    srcDir,
  ).listSync(recursive: true, followLinks: true)) {
    if (entity is File) {
      yield entity;
    }
  }
}

/// Registers the hermetic Roboto, emoji and symbol fonts so screenshots
/// render real glyphs.
Future<void> _loadFonts() async {
  final roboto = <File>[];
  final singles = <String, File>{};
  for (final file in _runfiles()) {
    final path = file.path.replaceAll(r'\', '/');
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
