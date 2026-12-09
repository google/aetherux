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

/// Raster and layout bounds parity tests for the Flutter renderer, mirroring
/// `client/android/compose/test/RenderParityTest.kt` and
/// `client/ios/swiftui/test/RenderParityTest.swift`:
/// - `conformance/testdata/visual_style_zoo_corpus.json` vs
///   `conformance/testdata/visual_style_zoo_rgba.json` (24 cases, 36x64 10x10
///   RGBA grid fingerprint + LTR/RTL logical mirroring)
/// - `rtl_layout_parity.pb` unpinned content stack LTR vs RTL mirroring
/// - `style_effects_parity.pb` sibling `z-index` stacking, inset box shadows,
///   and repeating gradient tiles
/// - Whole-app `ar-XB` RTL pseudo-locale determinism and mirroring across all
///   18 golden routes
/// - `conformance/testdata/mobile_layout_bounds_golden.json` structural
///   container bounds parity across all 18 golden routes.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

const int _width = 360;
const int _height = 640;
const int _cell = 10;
const int _gridW = _width ~/ _cell;
const int _gridH = _height ~/ _cell;

const double _maxMeanAbsDiff = 2.0;
const int _changedCellThreshold = 24;
const double _maxChangedCellFraction = 0.015;
const int _zooMaxCellDelta = 16;
const double _zooMinSimilarFraction = 0.95;
const double _similaritySlack = 0.005;
const double _minRtlChangedFraction = 0.10;
const int _minRoutesMirroredUnderRtl = 15;

final Map<String, Uint8List> _cachedGoldenRouteGrids = <String, Uint8List>{};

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
      _findRunfile('compilers/jsx/native/$routeName.pb') ??
      _findRunfile('compilers/jsx/testdata/golden/aetherux/jsx/$routeName.pb');
}

Future<void> _loadHermeticFontsAndTokens() async {
  ensureDefaultAetherTokensLoaded();
  final tokensFile =
      _findRunfile('compilers/jsx/native/testfonts/tokens.android.pb') ??
      _findRunfile('compilers/jsx/native/tokens.android.pb');
  if (tokensFile != null) {
    final tmp = RuntimeController();
    tmp.loadTokensBytes(tokensFile.readAsBytesSync());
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
  required GlobalKey boundaryKey,
  Size size = const Size(360, 640),
}) => MediaQuery(
  data: MediaQueryData(size: size, disableAnimations: true),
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
          width: size.width,
          height: size.height,
          child: ColoredBox(color: const Color(0xFFFFFFFF), child: child),
        ),
      ),
    ),
  ),
);

final class _Comparison {
  const _Comparison({
    required this.meanAbsDiff,
    required this.changedCellFraction,
    required this.similarCellFraction,
    required this.similarDelta,
    required this.maxCellDelta,
  });

  final double meanAbsDiff;
  final double changedCellFraction;
  final double similarCellFraction;
  final int similarDelta;
  final int maxCellDelta;

  bool get matches =>
      meanAbsDiff <= _maxMeanAbsDiff &&
      changedCellFraction <= _maxChangedCellFraction;

  String get summary =>
      'mean |d| ${meanAbsDiff.toStringAsFixed(2)}, '
      'changed cells ${(changedCellFraction * 100).toStringAsFixed(2)}%, '
      'cells within $similarDelta/255 ${(similarCellFraction * 100).toStringAsFixed(2)}%, '
      'max cell delta $maxCellDelta';
}

Uint8List _rgbaGrid(Uint8List rgba) {
  final out = Uint8List(_gridW * _gridH * 4);
  for (var gy = 0; gy < _gridH; gy++) {
    for (var gx = 0; gx < _gridW; gx++) {
      var r = 0;
      var g = 0;
      var b = 0;
      var a = 0;
      for (var y = gy * _cell; y < (gy + 1) * _cell; y++) {
        for (var x = gx * _cell; x < (gx + 1) * _cell; x++) {
          final idx = (y * _width + x) * 4;
          r += rgba[idx];
          g += rgba[idx + 1];
          b += rgba[idx + 2];
          a += rgba[idx + 3];
        }
      }
      const n = _cell * _cell;
      final o = (gy * _gridW + gx) * 4;
      out[o] = r ~/ n;
      out[o + 1] = g ~/ n;
      out[o + 2] = b ~/ n;
      out[o + 3] = a ~/ n;
    }
  }
  return out;
}

_Comparison _compare(
  Uint8List expected,
  Uint8List actual, {
  int similarDelta = _zooMaxCellDelta,
}) {
  if (expected.length != actual.length || expected.isEmpty) {
    return _Comparison(
      meanAbsDiff: 255.0,
      changedCellFraction: 1.0,
      similarCellFraction: 0.0,
      similarDelta: similarDelta,
      maxCellDelta: 255,
    );
  }
  var total = 0;
  var changed = 0;
  var similar = 0;
  var maxDelta = 0;
  final cells = expected.length ~/ 4;
  for (var c = 0; c < cells; c++) {
    var cellMax = 0;
    for (var ch = 0; ch < 4; ch++) {
      final i = c * 4 + ch;
      final d = (expected[i] - actual[i]).abs();
      total += d;
      cellMax = math.max(cellMax, d);
    }
    if (cellMax > _changedCellThreshold) {
      changed++;
    }
    if (cellMax <= similarDelta) {
      similar++;
    }
    maxDelta = math.max(maxDelta, cellMax);
  }
  return _Comparison(
    meanAbsDiff: total / expected.length,
    changedCellFraction: changed / cells,
    similarCellFraction: similar / cells,
    similarDelta: similarDelta,
    maxCellDelta: maxDelta,
  );
}

String _hex(Uint8List bytes) {
  final sb = StringBuffer();
  for (final b in bytes) {
    sb.write(b.toRadixString(16).padLeft(2, '0'));
  }
  return sb.toString();
}

Uint8List _unhex(String s) {
  final out = Uint8List(s.length ~/ 2);
  for (var i = 0; i < out.length; i++) {
    out[i] = int.parse(s.substring(2 * i, 2 * i + 2), radix: 16);
  }
  return out;
}

(int, int) _readProtoVarint(Uint8List buf, int pos) {
  var result = 0;
  var shift = 0;
  var cur = pos;
  while (cur < buf.length) {
    final b = buf[cur++];
    result |= (b & 0x7F) << shift;
    if ((b & 0x80) == 0) {
      return (result, cur);
    }
    shift += 7;
  }
  return (result, cur);
}

(Uint8List, Uint8List) _findFirstField3(Uint8List msg) {
  var pos = 0;
  while (pos < msg.length) {
    final fieldStart = pos;
    final (tag, afterTag) = _readProtoVarint(msg, pos);
    pos = afterTag;
    final fieldNum = tag >> 3;
    final wireType = tag & 0x07;
    if (wireType == 2) {
      final (len, afterLen) = _readProtoVarint(msg, pos);
      pos = afterLen;
      final fieldEnd = math.min(msg.length, pos + len);
      if (fieldNum == 3) {
        return (
          Uint8List.sublistView(msg, fieldStart, fieldEnd),
          Uint8List.sublistView(msg, pos, fieldEnd),
        );
      }
      pos = fieldEnd;
    } else if (wireType == 0) {
      final (_, afterVal) = _readProtoVarint(msg, pos);
      pos = afterVal;
    } else if (wireType == 5) {
      pos += 4;
    } else if (wireType == 1) {
      pos += 8;
    } else {
      break;
    }
  }
  return (Uint8List(0), Uint8List(0));
}

/// Extracts the first child of `UIScreen.root` as an unpinned `UIScreen`
/// (without `<main dir="rtl">` or `UIScreen.layout_direction = RTL`), matching
/// `firstChild = true` in Android/iOS `RenderParityTest`.
Uint8List _extractFirstChildAsUnpinnedScreen(Uint8List rawScreenPb) {
  final (_, rootPayload) = _findFirstField3(rawScreenPb);
  if (rootPayload.isNotEmpty) {
    final (firstChildRawField, _) = _findFirstField3(rootPayload);
    if (firstChildRawField.isNotEmpty) {
      return Uint8List.fromList(firstChildRawField);
    }
  }
  return rawScreenPb;
}

Future<(Uint8List grid, Uint8List rawRgba)> _renderAndCapture(
  WidgetTester tester, {
  required Uint8List styleTableBytes,
  required Uint8List layoutBytes,
  Map<String, String> state = const <String, String>{},
  String routePath = '/test',
}) async {
  final prevDisableShadows = debugDisableShadows;
  debugDisableShadows = false;
  final ctrl = RuntimeController();
  final boundaryKey = GlobalKey();
  try {
    ctrl.stateStore
      ..setString('sys.viewportWidth', '$_width')
      ..setString('sys.viewportHeight', '$_height');
    for (final e in state.entries) {
      ctrl.stateStore.setString(e.key, e.value);
    }
    ctrl
      ..loadStyleTableBytes(styleTableBytes)
      ..loadLayoutBytes(layoutBytes, routePath: routePath);
    for (final e in state.entries) {
      ctrl.stateStore.setString(e.key, e.value);
    }

    await tester.pumpWidget(
      _wrapViewport(AetherHost(controller: ctrl), boundaryKey: boundaryKey),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    final rawRgba = await tester.runAsync(() async {
      final boundary =
          boundaryKey.currentContext!.findRenderObject()!
              as RenderRepaintBoundary;
      final image = await boundary.toImage(pixelRatio: 1.0);
      final byteData = await image.toByteData(
        format: ui.ImageByteFormat.rawRgba,
      );
      image.dispose();
      return byteData!.buffer.asUint8List();
    });
    expect(rawRgba, isNotNull);
    expect(rawRgba!.length, _width * _height * 4);
    final grid = _rgbaGrid(rawRgba);

    await tester.pumpWidget(const SizedBox.shrink());
    return (grid, rawRgba);
  } finally {
    debugDisableShadows = prevDisableShadows;
    ctrl.dispose();
  }
}

void main() {
  setUpAll(() async {
    await _loadHermeticFontsAndTokens();
  });

  group('Flutter Render Parity & Cross-Platform Corpora (Phase P6: G12)', () {
    testWidgets(
      'golden routes match raster_fingerprints.json and render deterministically',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final update =
            Platform.environment['AETHER_UPDATE_RASTER_FINGERPRINTS'] == '1';
        final flexCorpusFile = _findRunfile(
          'conformance/testdata/flex_layout_corpus.json',
        );
        final fingerprintsFile = _findRunfile(
          'client/flutter/sdk/test/testdata/raster_fingerprints.json',
        );
        final styleTableFile = _findStyleTableFile();
        expect(flexCorpusFile, isNotNull);
        expect(fingerprintsFile, isNotNull);
        expect(styleTableFile, isNotNull);
        final styleTableBytes = styleTableFile!.readAsBytesSync();

        final corpusDoc = jsonDecode(
          flexCorpusFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        final goldenRoutes = (corpusDoc['golden_routes']! as List<Object?>)
            .cast<Map<String, Object?>>();
        final routeNames = <String>[
          for (final gr in goldenRoutes) gr['route_name']! as String,
          'rtl_layout_parity',
          'style_effects_parity',
        ];
        expect(routeNames.length, 20);

        final fixtureDoc = jsonDecode(
          fingerprintsFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        final expectedRoutes =
            (fixtureDoc['routes'] as Map<String, Object?>?)
                ?.cast<String, String>() ??
            const <String, String>{};

        final freshRoutes = <String, String>{};
        final failures = <String>[];

        for (final routeName in routeNames) {
          final routeFile = _findGoldenRouteFile(routeName);
          expect(routeFile, isNotNull, reason: 'Missing $routeName');
          final layoutBytes = routeFile!.readAsBytesSync();

          final (first, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTableBytes,
            layoutBytes: layoutBytes,
            routePath: '/$routeName',
          );
          final (second, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTableBytes,
            layoutBytes: layoutBytes,
            routePath: '/$routeName',
          );
          final selfCmp = _compare(first, second);
          if (!selfCmp.matches) {
            failures.add(
              '$routeName does not render deterministically (${selfCmp.summary})',
            );
          }
          final hexStr = _hex(first);
          freshRoutes[routeName] = hexStr;
          _cachedGoldenRouteGrids[routeName] = first;

          final wantHex = expectedRoutes[routeName];
          if (wantHex == null || wantHex.isEmpty) {
            // ignore: avoid_print
            print('RASTER_FINGERPRINT_FLUTTER $routeName $hexStr');
            if (!update) {
              failures.add(
                'no fingerprint for $routeName; see RASTER_FINGERPRINT_FLUTTER',
              );
            }
            continue;
          }
          final cmp = _compare(_unhex(wantHex), first);
          if (!cmp.matches) {
            // ignore: avoid_print
            print('RASTER_FINGERPRINT_FLUTTER $routeName $hexStr');
            if (!update) {
              failures.add(
                '$routeName no longer matches its raster fingerprint '
                '(${cmp.summary})',
              );
            }
          }
        }

        final undeclaredDir =
            Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
        if (undeclaredDir != null &&
            undeclaredDir.isNotEmpty &&
            (update || failures.isNotEmpty)) {
          final outObj = <String, Object?>{
            'version': 2,
            'grid': const <int>[_gridW, _gridH],
            'cell': _cell,
            'channels': 'rgba',
            'routes': freshRoutes,
          };
          File('$undeclaredDir/raster_fingerprints.json').writeAsStringSync(
            '${const JsonEncoder.withIndent(' ').convert(outObj)}\n',
          );
        }
        if (update) {
          failures.add(
            'AETHER_UPDATE_RASTER_FINGERPRINTS=1: wrote raster_fingerprints.json',
          );
        }
        expect(freshRoutes.length, 20);
        expect(failures, isEmpty, reason: failures.join('\n'));
      },
    );

    testWidgets(
      'golden routes match shared cross-platform golden_routes_rgba.json within ratcheted platform floors',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final sharedGoldenFile = _findRunfile(
          'conformance/testdata/golden_routes_rgba.json',
        );
        final styleTableFile = _findStyleTableFile();
        expect(sharedGoldenFile, isNotNull);
        expect(styleTableFile, isNotNull);
        final styleTableBytes = styleTableFile!.readAsBytesSync();

        final sharedDoc = jsonDecode(
          sharedGoldenFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        final sharedRoutes = (sharedDoc['routes']! as Map<String, Object?>)
            .cast<String, String>();
        final floorsByPlatform =
            sharedDoc['platform_floors']! as Map<String, Object?>;
        final flutterFloors =
            (floorsByPlatform['flutter']! as Map<String, Object?>)
                .cast<String, num>();
        expect(sharedRoutes.length, 20);
        expect(flutterFloors.length, 20);

        final failures = <String>[];
        for (final entry in sharedRoutes.entries) {
          final routeName = entry.key;
          final expectedBytes = _unhex(entry.value);
          var actualGrid = _cachedGoldenRouteGrids[routeName];
          if (actualGrid == null) {
            final routeFile = _findGoldenRouteFile(routeName);
            expect(routeFile, isNotNull, reason: 'Missing $routeName');
            final (grid, _) = await _renderAndCapture(
              tester,
              styleTableBytes: styleTableBytes,
              layoutBytes: routeFile!.readAsBytesSync(),
              routePath: '/$routeName',
            );
            actualGrid = grid;
            _cachedGoldenRouteGrids[routeName] = grid;
          }
          final cmp = _compare(
            expectedBytes,
            actualGrid,
            similarDelta: _changedCellThreshold,
          );
          final floor = (flutterFloors[routeName] ?? 0.75).toDouble();
          // ignore: avoid_print
          print(
            'CROSS_PLATFORM_FLUTTER $routeName '
            'similar=${cmp.similarCellFraction.toStringAsFixed(4)} '
            'floor=${floor.toStringAsFixed(4)} (${cmp.summary})',
          );
          if (cmp.similarCellFraction < floor - _similaritySlack) {
            failures.add(
              '$routeName regressed below cross-platform floor $floor: '
              'got ${cmp.similarCellFraction.toStringAsFixed(4)} '
              '(${cmp.summary})',
            );
          }
        }
        expect(failures, isEmpty, reason: failures.join('\n'));
      },
    );

    testWidgets(
      'visual_style_zoo_corpus.json matches visual_style_zoo_rgba.json and mirrors logical LTR/RTL twins',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final zooCorpusFile = _findRunfile(
          'conformance/testdata/visual_style_zoo_corpus.json',
        );
        final zooGoldenFile = _findRunfile(
          'conformance/testdata/visual_style_zoo_rgba.json',
        );
        final allowlistFile = _findRunfile(
          'client/flutter/sdk/test/testdata/visual_style_zoo_flutter_allowlist.json',
        );
        expect(zooCorpusFile, isNotNull);
        expect(zooGoldenFile, isNotNull);
        expect(allowlistFile, isNotNull);

        final corpusDoc = jsonDecode(
          zooCorpusFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        final goldenDoc = jsonDecode(
          zooGoldenFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        final allowDoc = jsonDecode(
          allowlistFile!.readAsStringSync(),
        ) as Map<String, Object?>;

        final cases = (corpusDoc['cases']! as List<Object?>)
            .cast<Map<String, Object?>>();
        expect(cases.length, greaterThanOrEqualTo(24));
        final goldenCases = (goldenDoc['cases']! as Map<String, Object?>)
            .cast<String, String>();
        final allowlisted = (allowDoc['divergences']! as Map<String, Object?>)
            .cast<String, Map<String, Object?>>();

        final fresh = <String, Uint8List>{};
        final diverged = <String>{};
        final failures = <String>[];

        for (final tc in cases) {
          final id = tc['id']! as String;
          final dir = (tc['dir'] as String?) ?? 'ltr';
          final rawPb = Uint8List.fromList(
            base64Decode(tc['screen_pb_base64']! as String),
          );
          final linkedPb = FlutterDevtools.linkScreenBytes(rawPb);
          expect(linkedPb, isNotNull, reason: 'linkScreenBytes failed for $id');
          final styleTable = FlutterDevtools.styleTableBytes();

          final (first, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTable,
            layoutBytes: linkedPb!,
            state: <String, String>{'sys.dir': dir},
          );
          final (second, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTable,
            layoutBytes: linkedPb,
            state: <String, String>{'sys.dir': dir},
          );
          final selfCmp = _compare(first, second);
          if (!selfCmp.matches) {
            failures.add(
              '$id does not render deterministically (${selfCmp.summary})',
            );
          }
          fresh[id] = first;

          final wantHex = goldenCases[id];
          if (wantHex == null || wantHex.isEmpty) {
            failures.add('$id has no entry in visual_style_zoo_rgba.json');
            continue;
          }
          final cmp = _compare(
            _unhex(wantHex),
            first,
            similarDelta: _zooMaxCellDelta,
          );
          // ignore: avoid_print
          print('ZOO $id: ${cmp.summary}');
          if (cmp.similarCellFraction < _zooMinSimilarFraction) {
            diverged.add(id);
            final allowEntry = allowlisted[id];
            if (allowEntry == null) {
              failures.add(
                '$id differs from visual_style_zoo_rgba.json (${cmp.summary})',
              );
            } else {
              final maxAllowedDelta = (allowEntry['max_channel_delta'] as num?)
                  ?.toInt();
              if (maxAllowedDelta != null &&
                  cmp.maxCellDelta > maxAllowedDelta) {
                failures.add(
                  '$id exceeded allowlisted max_channel_delta=$maxAllowedDelta '
                  '(${cmp.summary})',
                );
              }
              final minSim =
                  (allowEntry['min_similar'] as num?)?.toDouble() ?? 1.0;
              if (cmp.similarCellFraction < minSim - _similaritySlack) {
                failures.add(
                  '$id regressed below allowlisted min_similar=$minSim '
                  '(${cmp.summary})',
                );
              }
            }
          }
        }

        for (final id in allowlisted.keys.toList()..sort()) {
          if (!diverged.contains(id)) {
            failures.add(
              '$id now matches visual_style_zoo_rgba.json; delete it from '
              'visual_style_zoo_flutter_allowlist.json',
            );
          }
        }

        var rtlPairs = 0;
        for (final id in fresh.keys) {
          if (!id.endsWith('_ltr')) {
            continue;
          }
          final rtlId = '${id.substring(0, id.length - 4)}_rtl';
          final a = fresh[id];
          final b = fresh[rtlId];
          if (a == null || b == null) {
            failures.add('$id missing RTL twin $rtlId');
            continue;
          }
          rtlPairs++;
          final d = _compare(a, b);
          if (d.changedCellFraction < _minRtlChangedFraction) {
            failures.add(
              '$id and $rtlId render alike (${d.summary}); logical styles did '
              'not mirror',
            );
          }
        }
        expect(rtlPairs, greaterThanOrEqualTo(3));
        expect(failures, isEmpty, reason: failures.join('\n'));
      },
    );

    testWidgets(
      'rtl_layout_parity flips logical properties and preserves physical edges',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final rawFile = _findRunfile(
          'compilers/jsx/testdata/golden/aetherux/jsx/rtl_layout_parity.pb',
        );
        expect(rawFile, isNotNull);
        final unpinnedPb = _extractFirstChildAsUnpinnedScreen(
          rawFile!.readAsBytesSync(),
        );
        final linkedPb = FlutterDevtools.linkScreenBytes(unpinnedPb);
        expect(linkedPb, isNotNull);
        final styleTable = FlutterDevtools.styleTableBytes();

        final (rtlFirst, _) = await _renderAndCapture(
          tester,
          styleTableBytes: styleTable,
          layoutBytes: linkedPb!,
          state: const <String, String>{'sys.dir': 'rtl'},
        );
        final (rtlSecond, _) = await _renderAndCapture(
          tester,
          styleTableBytes: styleTable,
          layoutBytes: linkedPb,
          state: const <String, String>{'sys.dir': 'rtl'},
        );
        expect(
          _compare(rtlFirst, rtlSecond).matches,
          isTrue,
          reason: 'RTL render must be deterministic',
        );

        final (ltrFirst, _) = await _renderAndCapture(
          tester,
          styleTableBytes: styleTable,
          layoutBytes: linkedPb,
          state: const <String, String>{'sys.dir': 'ltr'},
        );
        final (ltrSecond, _) = await _renderAndCapture(
          tester,
          styleTableBytes: styleTable,
          layoutBytes: linkedPb,
          state: const <String, String>{'sys.dir': 'ltr'},
        );
        expect(
          _compare(ltrFirst, ltrSecond).matches,
          isTrue,
          reason: 'LTR render must be deterministic',
        );

        final rtlVsLtr = _compare(rtlFirst, ltrFirst);
        // ignore: avoid_print
        print('RTL vs LTR parity diff: ${rtlVsLtr.summary}');
        expect(
          rtlVsLtr.changedCellFraction,
          greaterThanOrEqualTo(_minRtlChangedFraction),
          reason:
              'RTL and LTR renders of rtl_layout_parity content stack must '
              'differ (${rtlVsLtr.summary})',
        );
      },
    );

    testWidgets(
      'style_effects_parity stacks siblings by z-index and draws inset shadows and repeating tiles',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final styleTableFile = _findStyleTableFile();
        final fxFile = _findGoldenRouteFile('style_effects_parity');
        expect(styleTableFile, isNotNull);
        expect(fxFile, isNotNull);

        final (_, rawRgba) = await _renderAndCapture(
          tester,
          styleTableBytes: styleTableFile!.readAsBytesSync(),
          layoutBytes: fxFile!.readAsBytesSync(),
        );

        int rgbAtIndex(int pixelIndex) {
          final o = pixelIndex * 4;
          return (rawRgba[o] << 16) | (rawRgba[o + 1] << 8) | rawRgba[o + 2];
        }

        (int, int) origin(int targetRgb) {
          var minX = 1 << 30;
          var minY = 1 << 30;
          const totalPixels = _width * _height;
          for (var i = 0; i < totalPixels; i++) {
            if (rgbAtIndex(i) == targetRgb) {
              minX = math.min(minX, i % _width);
              minY = math.min(minY, i ~/ _width);
            }
          }
          expect(
            minX,
            lessThan(1 << 30),
            reason:
                'no #${targetRgb.toRadixString(16).padLeft(6, '0')} pixel '
                'found in style_effects_parity',
          );
          return (minX, minY);
        }

        bool near(int expected, int actual) {
          final dr = (((expected >> 16) & 0xFF) - ((actual >> 16) & 0xFF))
              .abs();
          final dg = (((expected >> 8) & 0xFF) - ((actual >> 8) & 0xFF)).abs();
          final db = ((expected & 0xFF) - (actual & 0xFF)).abs();
          return dr + dg + db <= 24;
        }

        int probe((int, int) from, int dx, int dy) {
          final x = (from.$1 + dx).clamp(0, _width - 1);
          final y = (from.$2 + dy).clamp(0, _height - 1);
          return rgbAtIndex(y * _width + x);
        }

        final track = origin(0xE2E8F0);
        final flow = origin(0x7C3AED);
        final checks = <(int, int, String)>[
          (probe(track, 120, 50), 0xDC2626, 'A (z 2) over B (z -1)'),
          (probe(track, 200, 70), 0x16A34A, 'C (z 1) over B (z -1)'),
          (probe(track, 120, 95), 0x2563EB, 'B above parent background'),
          (
            probe(flow, 100, 20),
            0x7C3AED,
            'raised in-flow box over later sibling',
          ),
          (probe(flow, 160, 20), 0xF59E0B, 'later sibling outside overlap'),
        ];
        for (final (actual, expected, what) in checks) {
          expect(
            near(expected, actual),
            isTrue,
            reason:
                '$what: expected #${expected.toRadixString(16).padLeft(6, '0')}, '
                'got #${actual.toRadixString(16).padLeft(6, '0')}',
          );
        }

        final stripes = origin(0x0EA5E9);
        int luma(int c) =>
            (((c >> 16) & 0xFF) * 299 +
                ((c >> 8) & 0xFF) * 587 +
                (c & 0xFF) * 114) ~/
            1000;
        final fieldEdge = luma(probe(stripes, -116 + 52, -68 + 1));
        final fieldCenter = luma(probe(stripes, -116 + 52, -68 + 40));
        expect(
          fieldCenter,
          greaterThanOrEqualTo(245),
          reason: 'inset field center stays white ($fieldCenter)',
        );
        expect(
          fieldEdge,
          lessThan(fieldCenter - 25),
          reason:
              'inset field top inner edge is shaded ($fieldEdge vs $fieldCenter)',
        );
        expect(
          near(0x2563EB, probe(stripes, 116 + 52, -68 + 2)),
          isTrue,
          reason: 'inset spread-only ring band',
        );
        expect(
          near(0xEFF6FF, probe(stripes, 116 + 52, -68 + 20)),
          isTrue,
          reason: 'inset spread-only ring interior',
        );
        // 20dp stripes repeat; 16dp dots repeat (matching RenderParityTest.kt).
        expect(
          near(0xE0F2FE, probe(stripes, 15, 40)),
          isTrue,
          reason: 'stripe 0 light half',
        );
        expect(
          near(0x0EA5E9, probe(stripes, 25, 40)),
          isTrue,
          reason: 'stripe 1 blue half',
        );
        expect(
          near(0x64748B, probe(stripes, -116 + 8, 8)),
          isTrue,
          reason: 'dot at tile (0,0)',
        );
        expect(
          near(0x64748B, probe(stripes, -116 + 40, 56)),
          isTrue,
          reason: 'dot at tile (2,3)',
        );
        expect(
          near(0xFFFFFF, probe(stripes, -116 + 16, 16)),
          isTrue,
          reason: 'between dots',
        );
      },
    );

    testWidgets(
      'whole-app ar-XB RTL renders all golden routes deterministically and mirrors layout',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final flexCorpusFile = _findRunfile(
          'conformance/testdata/flex_layout_corpus.json',
        );
        final styleTableFile = _findStyleTableFile();
        expect(flexCorpusFile, isNotNull);
        expect(styleTableFile, isNotNull);
        final styleTableBytes = styleTableFile!.readAsBytesSync();

        final doc = jsonDecode(
          flexCorpusFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        final goldenRoutes = (doc['golden_routes']! as List<Object?>)
            .cast<Map<String, Object?>>();
        expect(goldenRoutes.length, 18);

        const rtlState = <String, String>{
          'sys.locale': 'ar-XB',
          'sys.dir': 'rtl',
        };
        var mirroredCount = 0;

        for (final gr in goldenRoutes) {
          final routeName = gr['route_name']! as String;
          final routeFile = _findGoldenRouteFile(routeName);
          expect(routeFile, isNotNull, reason: 'Missing $routeName');
          final layoutBytes = routeFile!.readAsBytesSync();

          final (rtl1, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTableBytes,
            layoutBytes: layoutBytes,
            state: rtlState,
            routePath: '/$routeName',
          );
          final (rtl2, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTableBytes,
            layoutBytes: layoutBytes,
            state: rtlState,
            routePath: '/$routeName',
          );
          final selfCmp = _compare(rtl1, rtl2);
          expect(
            selfCmp.matches,
            isTrue,
            reason:
                '$routeName under ar-XB is non-deterministic (${selfCmp.summary})',
          );

          final (ltr, _) = await _renderAndCapture(
            tester,
            styleTableBytes: styleTableBytes,
            layoutBytes: layoutBytes,
            state: const <String, String>{'sys.dir': 'ltr'},
            routePath: '/$routeName',
          );
          if (_compare(rtl1, ltr).changedCellFraction >= 0.01) {
            mirroredCount++;
          }
        }

        // ignore: avoid_print
        print('AR_XB routes mirrored: $mirroredCount / ${goldenRoutes.length}');
        expect(mirroredCount, greaterThanOrEqualTo(_minRoutesMirroredUnderRtl));
      },
    );

    testWidgets(
      'matches mobile_layout_bounds_golden.json structural container X/width bounds across all 18 golden routes',
      (tester) async {
        tester.view.physicalSize = const Size(360, 640);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });

        final goldenFile = _findRunfile(
          'conformance/testdata/mobile_layout_bounds_golden.json',
        );
        final allowlistFile = _findRunfile(
          'conformance/testdata/mobile_layout_bounds_allowlist.json',
        );
        final styleTableFile = _findStyleTableFile();
        expect(goldenFile, isNotNull);
        expect(allowlistFile, isNotNull);
        expect(styleTableFile, isNotNull);
        final styleTableBytes = styleTableFile!.readAsBytesSync();

        final goldenDoc =
            jsonDecode(goldenFile!.readAsStringSync()) as Map<String, Object?>;
        final allowDoc = jsonDecode(
          allowlistFile!.readAsStringSync(),
        ) as Map<String, Object?>;
        expect(allowDoc['divergences'], isA<Map<String, Object?>>());
        final routesMap = (goldenDoc['routes']! as Map<String, Object?>)
            .cast<String, Map<String, Object?>>();
        expect(routesMap.length, 18);

        var totalCompared = 0;
        var xwMatched = 0;
        var fullMatched = 0;
        final boundaryKey = GlobalKey();

        for (final entry in routesMap.entries) {
          final routeName = entry.key;
          final routeData = entry.value;
          final androidBounds = (routeData['android']! as Map<String, Object?>)
              .cast<String, List<Object?>>();
          final iosBounds = (routeData['ios']! as Map<String, Object?>)
              .cast<String, List<Object?>>();
          final routeFile = _findGoldenRouteFile(routeName);
          expect(routeFile, isNotNull, reason: 'Missing $routeName');

          final ctrl = RuntimeController();
          try {
            ctrl.stateStore
              ..setString('sys.viewportWidth', '$_width')
              ..setString('sys.viewportHeight', '$_height');
            ctrl
              ..loadStyleTableBytes(styleTableBytes)
              ..loadLayoutBytes(
                routeFile!.readAsBytesSync(),
                routePath: '/$routeName',
              );

            await tester.pumpWidget(
              _wrapViewport(
                AetherHost(controller: ctrl),
                boundaryKey: boundaryKey,
              ),
            );
            await tester.pump();

            for (final nodeEntry in androidBounds.entries) {
              final nodeId = nodeEntry.key;
              final gk = ctrl.globalKeyForId(nodeId);
              final ro = gk.currentContext?.findRenderObject();
              if (ro is! RenderBox || !ro.hasSize) {
                continue;
              }
              totalCompared++;
              final topLeft = ro.localToGlobal(Offset.zero);
              final size = ro.size;
              final aRect = nodeEntry.value.cast<num>();
              final iRect = iosBounds[nodeId]?.cast<num>() ?? aRect;
              final matchesAndroidXW =
                  (topLeft.dx - aRect[0].toDouble()).abs() <= 2.0 &&
                  (size.width - aRect[2].toDouble()).abs() <= 2.0;
              final matchesIosXW =
                  (topLeft.dx - iRect[0].toDouble()).abs() <= 2.0 &&
                  (size.width - iRect[2].toDouble()).abs() <= 2.0;
              final matchesAndroidYH =
                  (topLeft.dy - aRect[1].toDouble()).abs() <= 4.0 &&
                  (size.height - aRect[3].toDouble()).abs() <= 4.0;
              final matchesIosYH =
                  (topLeft.dy - iRect[1].toDouble()).abs() <= 4.0 &&
                  (size.height - iRect[3].toDouble()).abs() <= 4.0;
              if (matchesAndroidXW || matchesIosXW) {
                xwMatched++;
              }
              if ((matchesAndroidXW && matchesAndroidYH) ||
                  (matchesIosXW && matchesIosYH)) {
                fullMatched++;
              }
            }

            await tester.pumpWidget(const SizedBox.shrink());
          } finally {
            ctrl.dispose();
          }
        }

        // ignore: avoid_print
        print(
          'MOBILE_BOUNDS_GOLDEN: xwMatched=$xwMatched / $totalCompared '
          '(${(xwMatched * 100.0 / math.max(1, totalCompared)).toStringAsFixed(2)}%), '
          'fullMatched=$fullMatched / $totalCompared '
          '(${(fullMatched * 100.0 / math.max(1, totalCompared)).toStringAsFixed(2)}%)',
        );
        expect(totalCompared, greaterThanOrEqualTo(305));
        expect(xwMatched, greaterThanOrEqualTo(282));
        expect(xwMatched / totalCompared, greaterThanOrEqualTo(0.92));
        expect(fullMatched, greaterThanOrEqualTo(169));
      },
    );
  });
}
