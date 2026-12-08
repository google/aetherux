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
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter_core.dart';
import 'package:test/test.dart';

/// Loads a runfile ending with [suffix] from `TEST_SRCDIR` or relative paths.
String? _loadRunfileText(String suffix) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir != null && srcDir.isNotEmpty) {
    final root = Directory(srcDir);
    if (root.existsSync()) {
      for (final entity in root.listSync(recursive: true, followLinks: true)) {
        final normalized = entity.path.replaceAll('\\', '/');
        if (entity is File && normalized.endsWith(suffix)) {
          return entity.readAsStringSync();
        }
      }
    }
  }
  final local = File('../../../$suffix');
  if (local.existsSync()) {
    return local.readAsStringSync();
  }
  return null;
}

/// Deep structural JSON equality (treating `1` and `1.0` as equal numbers when
/// comparing JSON decoded numbers, while keeping `String` vs `num` distinct).
bool _jsonDeepEqual(Object? a, Object? b) {
  if (identical(a, b)) {
    return true;
  }
  if (a is num && b is num) {
    return a.toDouble() == b.toDouble();
  }
  if (a is String && b is String) {
    return a == b;
  }
  if (a is bool && b is bool) {
    return a == b;
  }
  if (a is List && b is List) {
    if (a.length != b.length) {
      return false;
    }
    for (var i = 0; i < a.length; i++) {
      if (!_jsonDeepEqual(a[i], b[i])) {
        return false;
      }
    }
    return true;
  }
  if (a is Map && b is Map) {
    if (a.length != b.length) {
      return false;
    }
    for (final entry in a.entries) {
      if (!b.containsKey(entry.key) ||
          !_jsonDeepEqual(entry.value, b[entry.key])) {
        return false;
      }
    }
    return true;
  }
  return false;
}

final class _CachedResourceEntry {
  const _CachedResourceEntry({
    required this.url,
    required this.contentType,
    required this.body,
  });

  final String url;
  final String contentType;
  final Uint8List body;
}

enum _ResourceEncoding { json, protobuf }

String? _runCorpusCase(
  Map<String, Object?> testCase,
  _ResourceEncoding encoding,
) {
  final id = (testCase['id'] as String?) ?? 'unknown';
  final isTrusted = (testCase['is_trusted'] as bool?) ?? true;
  final store = StateStore(isTrusted: isTrusted);
  try {
    final initial = testCase['initial_state'];
    if (initial is Map<String, Object?>) {
      for (final entry in initial.entries) {
        store.setJson(entry.key, entry.value);
      }
    }

    final cache = <String, _CachedResourceEntry>{};
    final steps = (testCase['steps'] as List<Object?>?) ?? const <Object?>[];

    for (var i = 0; i < steps.length; i++) {
      final step = steps[i]! as Map<String, Object?>;
      final kind = (step['kind'] as String?) ?? '';
      if (kind == 'delta') {
        final ops = (step['operations'] as List<Object?>?) ?? const <Object?>[];
        final deltaBytes = FlutterDevtools.encodeStateDelta(ops);
        store.applyDeltaBytes(
          deltaBytes,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      } else if (kind == 'resource') {
        final spec = step['spec']! as Map<String, Object?>;
        final rid = (spec['id'] as String?) ?? '';
        final appendKey = (spec['append_key'] as String?) ?? '';
        final cursorKey = (spec['cursor_key'] as String?) ?? '';
        store.registerResource(
          id: rid,
          appendKey: appendKey,
          cursorKey: cursorKey,
        );
        final url = (step['url'] as String?) ?? '';
        final status = (step['status'] as num?)?.toInt() ?? 200;
        if (status == 200) {
          final bodyVal = step['body'];
          final String contentType;
          final Uint8List bodyBytes;
          if (encoding == _ResourceEncoding.json) {
            contentType = 'application/json';
            bodyBytes = Uint8List.fromList(utf8.encode(jsonEncode(bodyVal)));
          } else {
            contentType = 'application/x-protobuf';
            bodyBytes = FlutterDevtools.encodeResourceProtobuf(
              body: bodyVal,
              id: rid,
              appendKey: appendKey,
              cursorKey: cursorKey,
            );
          }
          final rc = store.applyResourceResponseRaw(
            id: rid,
            contentType: contentType,
            body: bodyBytes,
            isTrusted: isTrusted,
          );
          if (rc < 0) {
            return '$id [$encoding] step $i: resource apply failed ($rc)';
          }
          if (rc == 1) {
            cache[rid] = _CachedResourceEntry(
              url: url,
              contentType: contentType,
              body: bodyBytes,
            );
          } else {
            cache.remove(rid);
          }
        } else if (status == 304) {
          final hit = cache[rid];
          if (hit != null && hit.url == url) {
            final rc = store.applyResourceResponseRaw(
              id: rid,
              contentType: hit.contentType,
              body: hit.body,
              isTrusted: isTrusted,
            );
            if (rc < 0) {
              return '$id [$encoding] step $i: 304 replay failed ($rc)';
            }
          }
        } else {
          return '$id [$encoding] step $i: unsupported status $status';
        }
      } else {
        return '$id [$encoding] step $i: unknown kind $kind';
      }
    }

    final failures = <String>[];
    final expected = testCase['expected_state'];
    if (expected is Map<String, Object?>) {
      for (final entry in expected.entries) {
        final key = entry.key;
        final want = entry.value;
        final gotJson = store.getJson(key);
        if (!_jsonDeepEqual(gotJson, want)) {
          failures.add(
            '$key: want ${jsonEncode(want)}, got ${jsonEncode(gotJson)}',
          );
        }
        // Strings like "007" or "[1,2]" must stay strings on scalar read too.
        if (want is String) {
          final gotStr = store.getString(key);
          if (gotStr != want) {
            failures.add('$key: scalar string read $gotStr != $want');
          }
        }
      }
    }

    final absent =
        (testCase['expected_absent'] as List<Object?>?) ?? const <Object?>[];
    for (final rawKey in absent) {
      final key = rawKey! as String;
      final got = store.getString(key);
      if (got != null) {
        failures.add('$key: expected absent, got $got');
      }
    }

    if (failures.isNotEmpty) {
      return '$id [$encoding]: ${failures.join('; ')}';
    }
    return null;
  } finally {
    store.dispose();
  }
}

/// A packed lazy-scroll plan (`plan_lazy_scroll_packed`): header, 12 padding
/// edges (NaN = unset), `items` (node, container, gap), `observed`, and the
/// item width cap trailer.
Int64List _packedLazyPlan({
  required int items,
  required List<int> observed,
  double? itemMaxWidthDp,
}) {
  int f32(double v) {
    final b = ByteData(4)..setFloat32(0, v, Endian.little);
    return b.getUint32(0, Endian.little);
  }

  return Int64List.fromList([
    items,
    101,
    102,
    items,
    observed.length,
    for (var i = 0; i < 12; i++) f32(double.nan),
    for (var i = 0; i < items; i++) ...[200 + i, 102, f32(0)],
    ...observed,
    if (itemMaxWidthDp != null) f32(itemMaxWidthDp),
  ]);
}

void main() {
  group('Lazy scroll packed plan', () {
    test('decodes the item width cap of a centered column wrapper', () {
      final plan = decodePackedLazyScrollPlan(
        _packedLazyPlan(items: 3, observed: [101, 102], itemMaxWidthDp: 728),
      );
      expect(plan.isLazy, isTrue);
      expect(plan.items.length, 3);
      expect(plan.observedHandles, [101, 102]);
      expect(plan.itemMaxWidthDp, 728.0);
    });

    test('a full-width wrapper or a plan without the trailer has no cap', () {
      expect(
        decodePackedLazyScrollPlan(
          _packedLazyPlan(items: 3, observed: [101], itemMaxWidthDp: 0),
        ).itemMaxWidthDp,
        0.0,
      );
      expect(
        decodePackedLazyScrollPlan(_packedLazyPlan(items: 3, observed: [101]))
            .itemMaxWidthDp,
        0.0,
      );
    });
  });

  group('M1 ClientProtocol binary cursor decoders', () {
    test('decodes Command variants and nested Batch/Conditional payloads', () {
      final batchBytes = FlutterDevtools.encodeProtoJson(0, <String, Object?>{
        'kind': 'batch',
        'once': true,
        'commands': <Object?>[
          <String, Object?>{
            'kind': 'set_state',
            'key': 'cart.count',
            'value': 3,
          },
          <String, Object?>{
            'kind': 'conditional',
            'condition': <String, Object?>{'ident': 'is_member'},
            'then': <Object?>[
              <String, Object?>{
                'kind': 'navigate',
                'screen_id': '/checkout',
                'replace': true,
              },
            ],
            'else': <Object?>[
              <String, Object?>{'kind': 'toggle_state', 'key': 'upsell_open'},
            ],
          },
        ],
      });

      final decoded = ClientCommand.fromProtoBytes(batchBytes);
      expect(decoded, isNotNull);
      expect(decoded!.once, isTrue);
      expect(decoded.payload, isA<BatchCommandPayload>());

      final batch = decoded.payload as BatchCommandPayload;
      expect(batch.commands, hasLength(2));

      final setCmd = batch.commands[0].payload as SetStateCommandPayload;
      expect(setCmd.key, 'cart.count');
      expect(setCmd.value?.toJsonObject(), 3);

      final condCmd = batch.commands[1].payload as ConditionalCommandPayload;
      expect(condCmd.condition?.identName, 'is_member');
      expect(condCmd.thenCommands, hasLength(1));
      final nav = condCmd.thenCommands.first.payload as NavigateCommandPayload;
      expect(nav.screenId, '/checkout');
      expect(nav.replace, isTrue);

      expect(condCmd.elseCommands, hasLength(1));
      final tog =
          condCmd.elseCommands.first.payload as ToggleStateCommandPayload;
      expect(tog.key, 'upsell_open');
    });

    test(
      'detects dual-encoded Action carrying commands and script_payload',
      () {
        final actionBytes = FlutterDevtools.encodeProtoJson(
          1,
          <String, Object?>{
            'trigger': 'onTap',
            'script_payload': 'state.count = state.count + 1;',
            'debounce_ms': 120,
            'commands': <Object?>[
              <String, Object?>{
                'kind': 'set_state',
                'key': 'count',
                'value': 1,
              },
            ],
          },
        );

        final action = ClientAction.fromProtoBytes(actionBytes);
        expect(action, isNotNull);
        expect(action!.trigger, 'onTap');
        expect(action.debounceMs, 120);
        expect(action.isDualEncoded, isTrue);
        expect(action.commands, hasLength(1));
      },
    );

    test('extracts ExprReads dependency summary from CEL AST', () {
      final selectAst = FlutterDevtools.encodeProtoJson(2, <String, Object?>{
        'call': <String, Object?>{
          'function': '_+_',
          'args': <Object?>[
            <String, Object?>{
              'select': <String, Object?>{
                'operand': <String, Object?>{'ident': 'profile'},
                'field': 'name',
              },
            },
            <String, Object?>{'const': '!'},
          ],
        },
      });

      final reads = ExprReads.fromAstBytes(selectAst);
      expect(reads, isNotNull);
      expect(reads!.selectRoots, contains('profile'));
      expect(reads.selectPaths, contains('profile.name'));
      expect(reads.calls, contains('_+_'));
    });

    test('decodes ClientSvgScene vector tree from UINode proto bytes', () {
      final svgNodeBytes = FlutterDevtools.encodeProtoJson(6, <String, Object?>{
        'id': 'badge_svg',
        'type': 'SVG',
        'svg_element': <String, Object?>{
          'type': 'SVG',
          'view_box': '0 0 24 24',
          'children': <Object?>[
            <String, Object?>{
              'type': 'CIRCLE',
              'cx': 12,
              'cy': 12,
              'r': 10,
              'fill': '#0B57D0',
            },
            <String, Object?>{
              'type': 'PATH',
              'd': 'M 6 12 L 10 16 L 18 8',
              'stroke': '#FFFFFF',
              'stroke_width': 2,
            },
          ],
        },
      });

      final scene = ClientSvgScene.fromNodeProtoBytes(svgNodeBytes);
      expect(scene, isNotNull);
      expect(scene!.rootElement, isNotNull);
      expect(scene.rootElement!.viewBox, '0 0 24 24');
      expect(scene.rootElement!.children, hasLength(2));
      expect(scene.rootElement!.children[0].elementType, 4);
      expect(scene.rootElement!.children[1].elementType, 6);
    });
  });

  group('M1 State Semantics Conformance Corpus', () {
    test('every corpus case passes identically in JSON and Protobuf modes', () {
      final rawCorpus = _loadRunfileText(
        'conformance/testdata/state_semantics_corpus.json',
      );
      expect(
        rawCorpus,
        isNotNull,
        reason: 'state_semantics_corpus.json runfile must be present',
      );
      final parsed = jsonDecode(rawCorpus!) as Map<String, Object?>;
      final cases = (parsed['cases'] as List<Object?>)
          .cast<Map<String, Object?>>();
      expect(cases.length, greaterThanOrEqualTo(20));

      final failures = <String>[];
      for (final testCase in cases) {
        for (final enc in _ResourceEncoding.values) {
          final err = _runCorpusCase(testCase, enc);
          if (err != null) {
            failures.add(err);
          }
        }
      }
      expect(failures, isEmpty, reason: failures.join('\n'));
    });
  });

  group('M1 StateStore & Route Security Policy', () {
    test(
      'deduplicates rapid writes with live-authoritative reconciliation',
      () async {
        final store = StateStore();
        addTearDown(store.dispose);

        final observed = <String?>[];
        final cell = store.cellForKey('counter');
        cell.addListener(observed.add);

        await store.runInBatch(() async {
          for (var i = 1; i <= 5; i++) {
            store.setString('counter', '$i');
          }
        });

        // Allow async ReceivePort notifications from Rust to drain.
        await Future<void>.delayed(const Duration(milliseconds: 30));

        expect(store.getString('counter'), '5');
        expect(cell.value, '5');
        expect(observed.last, '5');
      },
    );

    test(
      'resetRoute clears transient keys while keeping persistent scopes',
      () {
        final store = StateStore();
        addTearDown(store.dispose);

        store
          ..setString('page.filter', 'active')
          ..setString('session.token', 'tok_123')
          ..setString('storage.theme', 'dark')
          ..setString('sys.online', 'true');

        final cleared = store.resetRoute();
        expect(cleared, contains('page.filter'));
        expect(store.getString('page.filter'), isNull);
        expect(store.getString('session.token'), 'tok_123');
        expect(store.getString('storage.theme'), 'dark');
        expect(store.getString('sys.online'), 'true');
      },
    );

    test('writeGated isolates untrusted writes to sandbox.* and purges', () {
      final store = StateStore(isTrusted: false);
      addTearDown(store.dispose);

      // Untrusted layout writes to storage.* / session.* redirect to sandbox.*
      final written = store.writeGated(
        key: 'storage.draft_note',
        value: 'hello',
        source: StateWriteSource.layoutCommand,
      );
      expect(written, 'sandbox.storage.draft_note');
      expect(store.getString('storage.draft_note'), isNull);
      expect(store.getString('sandbox.storage.draft_note'), 'hello');

      // Reserved sys.* namespaces and non-sandbox server responses are blocked.
      final blockedSys = store.writeGated(
        key: 'sys.admin',
        value: 'true',
        source: StateWriteSource.layoutCommand,
      );
      expect(blockedSys, isNull);
      expect(store.getString('sys.admin'), isNull);

      final blockedResp = store.writeGated(
        key: 'profile.name',
        value: 'spoof',
        source: StateWriteSource.serverResponse,
      );
      expect(blockedResp, isNull);

      final allowedSandboxResp = store.writeGated(
        key: 'sandbox.banner',
        value: 'promo',
        source: StateWriteSource.serverResponse,
      );
      expect(allowedSandboxResp, 'sandbox.banner');

      store.purgeSandbox();
      expect(store.getString('sandbox.storage.draft_note'), isEmpty);
      expect(store.getString('sandbox.banner'), isEmpty);
    });

    test(
      'route_trust blocks path traversal, dangerous schemes, and RPC leaks',
      () {
        expect(
          isDestinationAllowed(target: '/feed/home', isTrusted: false),
          isTrue,
        );
        expect(
          isDestinationAllowed(target: '/admin/users', isTrusted: false),
          isFalse,
        );
        expect(
          isDestinationAllowed(
            target: '/feed/%2e%2e/settings/security',
            isTrusted: false,
          ),
          isFalse,
        );
        expect(
          isDestinationAllowed(target: r'/feed\..\admin', isTrusted: false),
          isFalse,
        );
        expect(
          isDestinationAllowed(target: 'javascript:alert(1)', isTrusted: false),
          isFalse,
        );

        expect(
          isRpcAllowed(
            endpoint: '/api/v1/items',
            allowedRpc: const <String>['/api/v1/*'],
          ),
          isTrue,
        );
        expect(
          isRpcAllowed(
            endpoint: 'https://evil.example.com/api/v1/items',
            allowedRpc: const <String>['/api/v1/*'],
          ),
          isFalse,
        );

        expect(
          isUntrustedInvalidationAllowed(
            tagPattern: 'feed_home:items',
            currentRoute: '/feed/home',
          ),
          isTrue,
        );
        expect(
          isUntrustedInvalidationAllowed(
            tagPattern: '*',
            currentRoute: '/feed/home',
          ),
          isFalse,
        );
        expect(
          isUntrustedInvalidationAllowed(
            tagPattern: 'admin_panel:items',
            currentRoute: '/feed/home',
          ),
          isFalse,
        );
      },
    );

    test('persists trusted storage.* via JsonFileStorageAdapter, isolates '
        'sandbox.storage.*, and switches account namespaces', () {
      final tempDir = Directory.systemTemp.createTempSync(
        'aether_storage_test_',
      );
      addTearDown(() {
        if (tempDir.existsSync()) {
          tempDir.deleteSync(recursive: true);
        }
      });
      final storageFile = File('${tempDir.path}/aether_storage.json')
        ..writeAsStringSync('not-valid-json{{{');

      // Corrupt file fails open cleanly without throwing on startup.
      final corruptAdapter = JsonFileStorageAdapter(storageFile);
      expect(corruptAdapter.readAll(), isEmpty);

      final store1 = StateStore(
        storageAdapter: JsonFileStorageAdapter(storageFile),
      );
      addTearDown(store1.dispose);

      store1
        ..setString('storage.theme_pref', 'solarized')
        ..setJson('storage.cart', <String, Object?>{'items': 3})
        ..setString('session.ephemeral', 'not_persisted');

      // Untrusted route writes go to sandbox.storage.* and never touch disk.
      store1
        ..isRouteTrusted = false
        ..writeGated(
          key: 'storage.theme_pref',
          value: 'hijacked',
          source: StateWriteSource.layoutCommand,
        )
        ..writeGated(
          key: 'storage.secret',
          value: 'sandbox_only',
          source: StateWriteSource.layoutCommand,
        );
      expect(store1.getString('sandbox.storage.theme_pref'), 'hijacked');
      expect(store1.getString('storage.theme_pref'), 'solarized');

      // Switch to signed-in account namespace and write account-scoped prefs.
      store1
        ..isRouteTrusted = true
        ..switchStorageNamespace('account:user_42');
      expect(store1.getString('storage.theme_pref'), isNull);
      store1.setString('storage.theme_pref', 'midnight');

      // Reopen from disk in a fresh StateStore for both namespaces.
      final storeDefault = StateStore(
        storageAdapter: JsonFileStorageAdapter(storageFile),
      );
      addTearDown(storeDefault.dispose);
      expect(storeDefault.getString('storage.theme_pref'), 'solarized');
      expect(storeDefault.getJson('storage.cart'), <String, Object?>{
        'items': 3,
      });
      expect(storeDefault.getString('storage.secret'), isNull);
      expect(storeDefault.getString('session.ephemeral'), isNull);

      storeDefault.remove('storage.theme_pref');

      final storeAccount = StateStore(
        storageAdapter: JsonFileStorageAdapter(storageFile),
        storageNamespace: 'account:user_42',
      );
      addTearDown(storeAccount.dispose);
      expect(storeAccount.getString('storage.theme_pref'), 'midnight');

      storeAccount.switchStorageNamespace('default');
      expect(storeAccount.getString('storage.theme_pref'), isNull);
    });

    test('normalizes base_path and splices omitted visual_tree via LfhCache', () {
      expect(normalizeAetherBasePath(''), '');
      expect(normalizeAetherBasePath('/'), '');
      expect(normalizeAetherBasePath('  ///apps/sub///  '), '/apps/sub');

      expect(
        applyAetherBasePath('/dashboard?tab=1', '/apps/sub/'),
        '/apps/sub/dashboard?tab=1',
      );
      expect(
        applyAetherBasePath('/apps/sub/dashboard', '/apps/sub'),
        '/apps/sub/dashboard',
      );
      expect(
        applyAetherBasePath('/apps/subatomic', '/apps/sub'),
        '/apps/sub/apps/subatomic',
      );
      expect(applyAetherBasePath('#section', '/apps/sub'), '#section');
      expect(
        applyAetherBasePath('https://example.com/a', '/apps/sub'),
        'https://example.com/a',
      );

      final lfhCache = LfhCache(maxEntries: 3);
      lfhCache
        ..addLfh('lfh_1')
        ..addLfh('lfh_2')
        ..addLfh('lfh_3')
        ..addLfh('lfh_1') // Promotes lfh_1 to MRU
        ..addLfh('lfh_4'); // Evicts lfh_2
      expect(lfhCache.recentLfhs, <String>['lfh_3', 'lfh_1', 'lfh_4']);
      expect(lfhCache.headerValue, 'lfh_3,lfh_1,lfh_4');

      final fullBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lfh_screen',
        'root': <String, Object?>{
          'id': 'root',
          'type': 'TEXT',
          'text_value': 'Cached tree',
        },
      });
      final inspected = LfhCache.inspectLayoutResponse(fullBytes);
      expect(inspected.visualTree, isNotNull);
      expect(inspected.visualTree, isNotEmpty);

      // Build an envelope carrying field 2 (`visual_tree`) + field 1 (`lfh = "lfh_hit"`).
      final lfhBytes = utf8.encode('lfh_hit');
      final fullWithLfh =
          (BytesBuilder(copy: false)
                ..add(fullBytes)
                ..addByte(0x0A)
                ..addByte(lfhBytes.length)
                ..add(lfhBytes))
              .takeBytes();
      expect(lfhCache.completeOrRecordLayoutResponse(fullWithLfh), fullWithLfh);

      // Omitted visual_tree envelope carrying only field 1 (`lfh = "lfh_hit"`).
      final omittedTree =
          (BytesBuilder(copy: false)
                ..addByte(0x0A)
                ..addByte(lfhBytes.length)
                ..add(lfhBytes))
              .takeBytes();
      final completed = lfhCache.completeOrRecordLayoutResponse(omittedTree);
      expect(completed, isNotNull);
      final completedInfo = LfhCache.inspectLayoutResponse(completed!);
      expect(completedInfo.lfh, 'lfh_hit');
      expect(completedInfo.visualTree, inspected.visualTree);

      // Unknown LFH with omitted visual_tree returns null so caller can retry.
      final missBytes = utf8.encode('lfh_missing');
      final omittedMiss =
          (BytesBuilder(copy: false)
                ..addByte(0x0A)
                ..addByte(missBytes.length)
                ..add(missBytes))
              .takeBytes();
      expect(lfhCache.completeOrRecordLayoutResponse(omittedMiss), isNull);

      // Rootless UIScreen in visual_tree (e.g. only style_table_hash field 24 = 0xC2 0x01)
      // is treated as omitted and spliced from cache.
      final rootlessScreen = Uint8List.fromList(<int>[
        0xC2,
        0x01,
        0x03,
        0x61,
        0x62,
        0x63,
      ]);
      final rootlessEnvelope =
          (BytesBuilder(copy: false)
                ..addByte(0x0A)
                ..addByte(lfhBytes.length)
                ..add(lfhBytes)
                ..addByte(0x12)
                ..addByte(rootlessScreen.length)
                ..add(rootlessScreen))
              .takeBytes();
      final completedRootless = lfhCache.completeOrRecordLayoutResponse(
        rootlessEnvelope,
      );
      expect(completedRootless, isNotNull);
      final completedRootlessInfo = LfhCache.inspectLayoutResponse(
        completedRootless!,
      );
      expect(completedRootlessInfo.visualTree, inspected.visualTree);
    });
  });
}
