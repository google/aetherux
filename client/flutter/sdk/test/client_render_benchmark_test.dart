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

/// Client render benchmark suite for the Flutter renderer across golden routes,
/// mirroring `ClientRenderBenchmarkTest.kt` and `ClientRenderBenchmarkTest.swift`.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const int _width = 360;
const int _height = 640;
const int _warmupIterations = 2;
const int _measuredIterations = 10;

const List<String> _goldenRoutes = <String>[
  'search_dashboard',
  '00_overview_hub',
  '01_layout_fundamentals',
  '02_interactive_states',
  '03_design_tokens_theming',
  '04_navigation_routing',
  '05_scroll_repeating_feeds',
  '06_gestures_animations',
  '07_vector_canvas',
  '08_rich_third_party_views',
  '09_todomvc',
  '10_device_integrations',
  '11_inpage_navigation',
  '12_streaming_ssr',
  '13_component_gallery',
  '14_offline',
  '15_async_resources',
  '16_entities',
];

late final List<File> _cachedRunfiles = () {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir == null || srcDir.isEmpty) {
    return const <File>[];
  }
  final root = Directory(srcDir);
  if (!root.existsSync()) {
    return const <File>[];
  }
  final out = <File>[];
  for (final entity in root.listSync(recursive: true, followLinks: true)) {
    if (entity is File) {
      out.add(entity);
    }
  }
  return out;
}();

Iterable<File> _runfiles() => _cachedRunfiles;

File? _findRunfile(String suffix) {
  final normSuffix = suffix.replaceAll('\\', '/');
  for (final f in _runfiles()) {
    if (f.path.replaceAll('\\', '/').endsWith(normSuffix)) {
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

Future<void> _loadHermeticFonts() async {
  final roboto = <File>[];
  for (final file in _runfiles()) {
    final path = file.path.replaceAll('\\', '/');
    if (RegExp(r'/Roboto-(Regular|Medium|Bold|Italic)\.ttf$').hasMatch(path)) {
      roboto.add(file);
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
  for (final family in const <String>[
    'Aether Test Sans',
    'AetherRoboto',
    'Roboto',
    'sans-serif',
  ]) {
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
}

Widget _wrapViewport(Widget child, {required GlobalKey boundaryKey}) =>
    MediaQuery(
      data: const MediaQueryData(size: Size(360, 640), disableAnimations: true),
      child: WidgetsApp(
        color: const Color(0xFFFFFFFF),
        pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
          settings: settings,
          pageBuilder: (context, _, _) => builder(context),
        ),
        home: Align(
          alignment: Alignment.topLeft,
          child: RepaintBoundary(
            key: boundaryKey,
            child: SizedBox(
              width: _width.toDouble(),
              height: _height.toDouble(),
              child: ColoredBox(color: const Color(0xFFFFFFFF), child: child),
            ),
          ),
        ),
      ),
    );

int _percentile(List<int> sorted, double p) {
  if (sorted.isEmpty) {
    return 0;
  }
  final idx = ((sorted.length - 1) * p).floor();
  return sorted[idx];
}

Map<String, num> _stats(List<int> samples) {
  final sorted = samples.toList()..sort();
  var sum = 0;
  for (final v in sorted) {
    sum += v;
  }
  return <String, num>{
    'p50': _percentile(sorted, 0.50),
    'p90': _percentile(sorted, 0.90),
    'mean': sorted.isEmpty ? 0.0 : sum / sorted.length,
  };
}

void main() {
  testWidgets('cold and warm mount across golden routes and PNG capture', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 640);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(() {
      tester.view.resetPhysicalSize();
      tester.view.resetDevicePixelRatio();
    });

    await _loadHermeticFonts();
    final styleFile = _findStyleTableFile();
    expect(styleFile, isNotNull);
    final styleBytes = styleFile!.readAsBytesSync();
    final tokensFile =
        _findRunfile('compilers/jsx/native/testfonts/tokens.android.pb') ??
        _findRunfile('compilers/jsx/native/tokens.android.pb');
    final tokensBytes = tokensFile?.readAsBytesSync();

    final loadedRoutes = <(String, Uint8List)>[];
    for (final name in _goldenRoutes) {
      final file = _findGoldenRouteFile(name);
      expect(file, isNotNull, reason: 'Missing golden route $name');
      loadedRoutes.add((name, file!.readAsBytesSync()));
    }

    // Warm Flutter's empty host shell once (just as Android's hostSetContent
    // does) BEFORE touching Aether FFI, so iteration 0 measures Aether's true
    // cold FFI load + token/style init + first surface mount!
    final hostKey = GlobalKey();
    await tester.pumpWidget(
      _wrapViewport(const SizedBox.shrink(), boundaryKey: hostKey),
    );
    await tester.pump();

    final coldFirstParseUs = <int>[];
    final coldFirstWidgetUs = <int>[];
    final coldFirstTotalUs = <int>[];

    final warmParseUs = List<List<int>>.generate(
      loadedRoutes.length,
      (_) => <int>[],
    );
    final warmWidgetUs = List<List<int>>.generate(
      loadedRoutes.length,
      (_) => <int>[],
    );
    final warmTotalUs = List<List<int>>.generate(
      loadedRoutes.length,
      (_) => <int>[],
    );

    var didInitGlobalTables = false;
    for (
      var iter = 0;
      iter < 1 + _warmupIterations + _measuredIterations;
      iter++
    ) {
      for (var idx = 0; idx < loadedRoutes.length; idx++) {
        final (name, bytes) = loadedRoutes[idx];
        final bKey = GlobalKey();
        final swParse = Stopwatch()..start();
        if (!didInitGlobalTables) {
          ensureDefaultAetherTokensLoaded();
          if (tokensBytes != null) {
            final initCtrl = RuntimeController()
              ..loadTokensBytes(tokensBytes)
              ..loadStyleTableBytes(styleBytes);
            initCtrl.dispose();
          }
          didInitGlobalTables = true;
        }
        final ctrl = RuntimeController();
        ctrl.stateStore
          ..setString('sys.viewportWidth', '$_width')
          ..setString('sys.viewportHeight', '$_height');
        if (iter == 0 && idx == 0 && tokensBytes == null) {
          ctrl.loadStyleTableBytes(styleBytes);
        } else {
          ctrl.loadStyleTableBytes(styleBytes);
        }
        ctrl.loadLayoutBytes(bytes, routePath: '/$name');
        swParse.stop();

        final swWidget = Stopwatch()..start();
        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: ctrl), boundaryKey: bKey),
        );
        await tester.pump();
        swWidget.stop();

        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();
        ctrl.dispose();

        final pUs = swParse.elapsedMicroseconds;
        final wUs = swWidget.elapsedMicroseconds;
        if (iter == 0) {
          coldFirstParseUs.add(pUs);
          coldFirstWidgetUs.add(wUs);
          coldFirstTotalUs.add(pUs + wUs);
        } else if (iter > _warmupIterations) {
          warmParseUs[idx].add(pUs);
          warmWidgetUs[idx].add(wUs);
          warmTotalUs[idx].add(pUs + wUs);
        }
      }
    }

    // Also time rendering one native Flutter screen to PNG via RepaintBoundary
    final pngTimesUs = <int>[];
    for (var i = 0; i < 3 + 10; i++) {
      final pKey = GlobalKey();
      final swPng = Stopwatch()..start();
      await tester.pumpWidget(
        _wrapViewport(
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: const <Widget>[
              Text('Interactive Surface'),
              SizedBox(height: 12),
              Text('Overview'),
              Text('Metrics'),
              Text('Deployments'),
            ],
          ),
          boundaryKey: pKey,
        ),
      );
      await tester.pump();
      final pngBytes = await tester.runAsync(() async {
        final boundary =
            pKey.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        final image = await boundary.toImage(pixelRatio: 1.0);
        final bd = await image.toByteData(format: ui.ImageByteFormat.png);
        image.dispose();
        return bd!.buffer.asUint8List();
      });
      swPng.stop();
      expect(pngBytes, isNotEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
      if (i >= 3) {
        pngTimesUs.add(swPng.elapsedMicroseconds);
      }
    }

    final routeEntries = <Map<String, Object>>[];
    final warmMedians = <int>[];
    for (var idx = 0; idx < loadedRoutes.length; idx++) {
      final (name, bytes) = loadedRoutes[idx];
      final totalStat = _stats(warmTotalUs[idx]);
      warmMedians.add(totalStat['p50']!.toInt());
      routeEntries.add(<String, Object>{
        'route': name,
        'payloadBytes': bytes.length,
        'coldFirstParseUs': coldFirstParseUs[idx],
        'coldFirstWidgetUs': coldFirstWidgetUs[idx],
        'coldFirstTotalUs': coldFirstTotalUs[idx],
        'parseUs': _stats(warmParseUs[idx]),
        'widgetUs': _stats(warmWidgetUs[idx]),
        'totalUs': totalStat,
      });
    }

    final report = <String, Object>{
      'platform': 'flutter',
      'viewport': '${_width}x$_height',
      'veryFirstColdRoute': loadedRoutes.first.$1,
      'veryFirstColdTotalUs': coldFirstTotalUs.first,
      'coldFirstMedianUs': _stats(coldFirstTotalUs)['p50']!,
      'warmMedianUs': _stats(warmMedians)['p50']!,
      'flutterTestPngRenderUs': _stats(pngTimesUs),
      'routes': routeEntries,
    };

    final outDir = Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
    if (outDir != null && outDir.isNotEmpty) {
      File(
        '$outDir/flutter_render_benchmark.json',
      ).writeAsStringSync(const JsonEncoder.withIndent('  ').convert(report));
    }
  }, timeout: const Timeout(Duration(minutes: 5)));
}
