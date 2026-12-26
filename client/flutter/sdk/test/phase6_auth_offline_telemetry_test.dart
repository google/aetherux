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
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// The runfile whose runfiles path is [rel] or ends with `/[rel]`, looked up in
/// the runfiles manifest.
String? _manifestRunfile(String rel) {
  final env = Platform.environment;
  final srcDir = env['TEST_SRCDIR'];
  for (final dir in <String?>[env['RUNFILES_DIR'], srcDir]) {
    if (dir == null || dir.isEmpty) {
      continue;
    }
    final manifest = File('$dir/MANIFEST');
    if (!manifest.existsSync()) {
      continue;
    }
    for (final line in manifest.readAsLinesSync()) {
      final space = line.indexOf(' ');
      final key = space < 0 ? line : line.substring(0, space);
      if (key == rel || key.endsWith('/$rel')) {
        if (srcDir != null && File('$srcDir/$key').existsSync()) {
          return '$srcDir/$key';
        }
        return space < 0 ? null : line.substring(space + 1);
      }
    }
    return null;
  }
  return null;
}

/// [rel] under the nearest ancestor of the test's package (`$TEST_TARGET`) that
/// has it, for runfiles trees without a manifest (e.g. remote execution).
String? _testPackageRunfile(String rel) {
  final env = Platform.environment;
  final srcDir = env['TEST_SRCDIR'];
  final target = env['TEST_TARGET'];
  if (srcDir == null || srcDir.isEmpty || target == null) {
    return null;
  }
  final workspace = env['TEST_WORKSPACE'] ?? '';
  final package = target.replaceFirst(RegExp('^/+'), '').split(':').first;
  final parts = package.isEmpty ? <String>[] : package.split('/');
  for (var i = parts.length; i > 0; i--) {
    final path = [
      srcDir,
      workspace,
      ...parts.take(i),
      rel,
    ].where((p) => p.isNotEmpty).join('/');
    if (FileSystemEntity.typeSync(path) != FileSystemEntityType.notFound) {
      return path;
    }
  }
  return null;
}

File _resolveTestDataFile(String relativePath) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  final workspace = Platform.environment['TEST_WORKSPACE'];
  final fromManifest =
      _manifestRunfile(relativePath) ?? _testPackageRunfile(relativePath);
  final candidates = <String>[
    relativePath,
    if (srcDir != null && srcDir.isNotEmpty) ...<String>[
      if (workspace != null && workspace.isNotEmpty)
        '$srcDir/$workspace/$relativePath',
      '$srcDir/_main/$relativePath',
    ],
    if (fromManifest != null) fromManifest,
  ];
  for (final p in candidates) {
    final f = File(p);
    if (f.existsSync()) {
      return f;
    }
  }
  throw StateError('Unable to locate test data file: $relativePath');
}

void _patchEntities(StateStore store, List<Map<String, Object?>> patches) {
  final bytes = FlutterDevtools.encodeProtoJson(8, <String, Object?>{
    'patches': patches,
  });
  store.applyEntityPatches(bytes, isTrusted: true);
}

final class _FakeCredentialProvider implements CredentialProvider {
  _FakeCredentialProvider({
    AuthSnapshot initial = const AuthSnapshot(status: 'signed_out'),
  }) : _current = initial;

  AuthSnapshot _current;
  final StreamController<AuthSnapshot> _controller =
      StreamController<AuthSnapshot>.broadcast();

  String token = 'tok_initial';
  int refreshCalls = 0;
  String? nextRefreshError;

  @override
  AuthSnapshot get currentSnapshot => _current;

  @override
  Stream<AuthSnapshot> get snapshots => _controller.stream;

  void emit(AuthSnapshot next) {
    _current = next;
    _controller.add(next);
  }

  @override
  Future<Map<String, String>> authorizationHeaders(AuthMode mode) async {
    if (!mode.isEnabled) {
      return const <String, String>{};
    }
    return <String, String>{'Authorization': 'Bearer $token'};
  }

  @override
  Future<String?> signIn({String loginHint = ''}) async {
    emit(
      AuthSnapshot(
        status: 'signed_in',
        account: AuthAccountInfo(
          id: 'alice',
          displayName: 'Alice',
          email: loginHint.isNotEmpty ? loginHint : 'alice@example.com',
        ),
      ),
    );
    return null;
  }

  @override
  Future<String?> signOut() async {
    emit(const AuthSnapshot(status: 'signed_out'));
    return null;
  }

  @override
  Future<String?> switchAccount({String accountId = ''}) async {
    emit(
      AuthSnapshot(
        status: 'signed_in',
        account: AuthAccountInfo(id: accountId, displayName: accountId),
      ),
    );
    return null;
  }

  @override
  Future<String?> refresh() async {
    refreshCalls += 1;
    await Future<void>.delayed(const Duration(milliseconds: 10));
    if (nextRefreshError != null) {
      return nextRefreshError;
    }
    token = 'tok_refreshed_$refreshCalls';
    return null;
  }
}

final class _FakeNotificationsAdapter implements NotificationsAdapter {
  @override
  String permission = 'default';

  @override
  bool registered = false;

  @override
  Future<({String permission, String? errorCode})> requestPermission() async {
    permission = 'granted';
    return (permission: permission, errorCode: null);
  }

  @override
  Future<({bool registered, String? errorCode})> register() async {
    registered = true;
    return (registered: true, errorCode: null);
  }

  @override
  Future<({bool registered, String? errorCode})> unregister() async {
    registered = false;
    return (registered: false, errorCode: null);
  }
}

void main() {
  setUpAll(() {
    ensureDefaultAetherTokensLoaded();
  });

  group(
    'Phase 6.1 — Auth Attachment Corpus, OIDC PKCE & Account Reset Corpus',
    () {
      test('passes all vectors in auth_attachment_corpus.json', () {
        final file = _resolveTestDataFile(
          'conformance/testdata/auth_attachment_corpus.json',
        );
        final root =
            jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
        final cases = (root['cases'] as List<Object?>)
            .cast<Map<String, Object?>>();
        expect(cases, isNotEmpty);

        for (final c in cases) {
          final name = c['name'] as String;
          final config = (c['config'] as Map<Object?, Object?>)
              .cast<String, Object?>();
          final expectError = c['expect_error'] as String?;
          if (expectError != null) {
            expect(
              () => AuthPolicy.fromAppConfig(config),
              throwsA(
                isA<FormatException>().having(
                  (e) => e.message,
                  'message',
                  contains(expectError),
                ),
              ),
              reason: 'Case "$name" should fail mentioning "$expectError"',
            );
            continue;
          }

          final policy = AuthPolicy.fromAppConfig(config);
          final expectPolicy = (c['expect_policy'] as Map<Object?, Object?>)
              .cast<String, Object?>();
          expect(
            policy.mode.wireName,
            expectPolicy['mode'],
            reason: 'Case "$name" policy.mode',
          );
          expect(
            policy.origins,
            (expectPolicy['origins'] as List<Object?>).cast<String>(),
            reason: 'Case "$name" policy.origins',
          );

          final appOrigin = (c['app_origin'] as String?) ?? '';
          final checks = (c['checks'] as List<Object?>)
              .cast<Map<String, Object?>>();
          for (final chk in checks) {
            final kind = AuthRequestKind.tryParse(chk['kind'] as String)!;
            final url = chk['url'] as String;
            final endpointAuth = chk['endpoint_auth'] is String
                ? AuthMode.tryParse(chk['endpoint_auth'] as String)!
                : AuthMode.none;
            final trusted = (chk['trusted'] as bool?) ?? true;
            final got = policy.attachment(
              AuthRequest(
                kind: kind,
                url: url,
                appOrigin: appOrigin,
                endpointAuth: endpointAuth,
                trusted: trusted,
              ),
            );
            expect(
              got.wireName,
              chk['expect'],
              reason: 'Case "$name" check url="$url" kind="${kind.wireName}"',
            );
          }
        }
      });

      test(
        'computes RFC 7636 PKCE S256 challenge and OIDC authorization URL',
        () {
          const verifier = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk';
          expect(
            OidcConfig.pkceCodeChallengeS256(verifier),
            'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
          );

          final policy = AuthPolicy.fromAppConfig(const <String, Object?>{
            'auth': <String, Object?>{
              'oidc': <String, Object?>{
                'issuer': 'https://accounts.example.com/',
                'client_id': 'client_123',
                'redirect_uri': 'https://app.example.com/cb',
              },
            },
          });
          expect(policy.mode, AuthMode.bearer);
          expect(policy.oidc, isNotNull);
          final url = policy.oidc!.authorizationUrl(
            codeVerifier: verifier,
            state: 'xyz_state',
            loginHint: 'alice@example.com',
          );
          expect(
            url,
            'https://accounts.example.com/authorize'
            '?response_type=code'
            '&client_id=client_123'
            '&redirect_uri=https%3A%2F%2Fapp.example.com%2Fcb'
            '&scope=openid%20profile%20email'
            '&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM'
            '&code_challenge_method=S256'
            '&state=xyz_state'
            '&login_hint=alice%40example.com',
          );
        },
      );

      test('passes all steps in auth_account_reset_corpus.json', () {
        final file = _resolveTestDataFile(
          'conformance/testdata/auth_account_reset_corpus.json',
        );
        final root =
            jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
        final steps = (root['steps'] as List<Object?>)
            .cast<Map<String, Object?>>();
        expect(steps, isNotEmpty);

        final adapter = MemoryStorageAdapter();
        final store = StateStore(storageAdapter: adapter);
        final authManager = AuthManager(stateStore: store);
        addTearDown(() {
          authManager.dispose();
          store.dispose();
        });

        for (final step in steps) {
          final stepId = step['id'] as String;
          final seedState = step['seed_state'] as Map<Object?, Object?>?;
          if (seedState != null) {
            for (final entry in seedState.entries) {
              store.setString(entry.key as String, entry.value as String);
            }
          }
          final seedEntities = step['seed_entities'] as List<Object?>?;
          final seedRollbackId = step['seed_rollback_id'] as String?;
          if (seedEntities != null) {
            final patches = <Map<String, Object?>>[];
            for (final rawEnt in seedEntities.cast<Map<Object?, Object?>>()) {
              final rawFields =
                  (rawEnt['fields'] as Map<Object?, Object?>?) ??
                  const <Object?, Object?>{};
              patches.add(<String, Object?>{
                'type': rawEnt['type'],
                'id': rawEnt['id'],
                'rollback_id': seedRollbackId ?? '',
                'fields': <String, Object?>{
                  for (final kv in rawFields.entries)
                    kv.key as String: <String, Object?>{
                      'const_string': '${kv.value}',
                    },
                },
              });
            }
            _patchEntities(store, patches);
          } else if (seedRollbackId != null && seedRollbackId.isNotEmpty) {
            _patchEntities(store, <Map<String, Object?>>[
              <String, Object?>{
                'type': 'video',
                'id': 'v1',
                'rollback_id': seedRollbackId,
                'fields': const <String, Object?>{},
              },
            ]);
          }

          var accountChanged = false;
          if (step['mark_signed_out'] == true) {
            authManager.markSignedOut();
          } else {
            final snapshotJson = jsonEncode(step['snapshot']);
            accountChanged = authManager.applySnapshotJson(snapshotJson);
          }

          final exp = (step['expect'] as Map<Object?, Object?>)
              .cast<String, Object?>();
          expect(
            accountChanged,
            exp['account_changed'],
            reason: 'Step "$stepId" account_changed',
          );
          expect(
            store.getString('sys.auth.status'),
            exp['status'],
            reason: 'Step "$stepId" sys.auth.status',
          );
          if (exp.containsKey('account_id')) {
            expect(
              store.getString('sys.auth.account.id'),
              exp['account_id'],
              reason: 'Step "$stepId" sys.auth.account.id',
            );
          }
          if (exp.containsKey('display_name')) {
            expect(
              store.getString('sys.auth.account.displayName'),
              exp['display_name'],
              reason: 'Step "$stepId" sys.auth.account.displayName',
            );
          }
          expect(
            store.storageNamespace,
            exp['storage_namespace'],
            reason: 'Step "$stepId" storageNamespace',
          );
          final rawExpectedStates = exp['state'] as Map<Object?, Object?>?;
          if (rawExpectedStates != null) {
            final expectedStates = rawExpectedStates.cast<String, Object?>();
            for (final kv in expectedStates.entries) {
              expect(
                store.getString(kv.key),
                kv.value,
                reason: 'Step "$stepId" state["${kv.key}"]',
              );
            }
          }
        }
      });

      test(
        'single-flight 401 refresh retries once and redirects on failure',
        () async {
          final store = StateStore();
          final provider = _FakeCredentialProvider(
            initial: const AuthSnapshot(
              status: 'signed_in',
              account: AuthAccountInfo(id: 'alice', displayName: 'Alice'),
            ),
          );
          String? redirectedTo;
          final policy = AuthPolicy.fromAppConfig(const <String, Object?>{
            'auth': <String, Object?>{
              'mode': 'bearer',
              'login_route': '/signin',
            },
          });
          final manager = AuthManager(
            stateStore: store,
            policy: policy,
            credentialProvider: provider,
            onNavigateLoginRoute: (route) => redirectedTo = route,
          );
          addTearDown(() {
            manager.dispose();
            store.dispose();
          });

          final req = const AuthRequest(
            kind: AuthRequestKind.resource,
            url: '/api/profile',
          );
          var callCount = 0;
          final res = await manager.executeWith401Retry<String>(
            request: req,
            send: (headers) async {
              callCount += 1;
              if (callCount == 1) {
                expect(headers['Authorization'], 'Bearer tok_initial');
                return (statusCode: 401, response: 'unauthorized');
              }
              expect(headers['Authorization'], 'Bearer tok_refreshed_1');
              return (statusCode: 200, response: 'ok');
            },
          );
          expect(res.statusCode, 200);
          expect(res.response, 'ok');
          expect(provider.refreshCalls, 1);
          expect(redirectedTo, isNull);

          // Now fail refresh -> marks signed_out and navigates to `/signin`.
          provider.nextRefreshError = 'token_expired';
          final failed = await manager.executeWith401Retry<String>(
            request: req,
            send: (_) async => (statusCode: 401, response: 'unauthorized'),
          );
          expect(failed.statusCode, 401);
          expect(store.getString('sys.auth.status'), 'signed_out');
          expect(redirectedTo, '/signin');
        },
      );
    },
  );

  group('Phase 6.2 — Persistent OfflineQueue', () {
    test('persists FIFO entries, renames entity rollback frames, and replays or rejects', () async {
      final adapter = MemoryStorageAdapter();
      final store = StateStore(storageAdapter: adapter);
      store.setString('sys.network.online', 'false');
      final policy = OfflinePolicy.fromAppConfig(const <String, Object?>{
        'offline': <String, Object?>{
          'queue': <Object?>['/api/todos/*', '/api/notes'],
        },
      });
      final queue = OfflineQueue(
        stateStore: store,
        policy: policy,
        storageAdapter: adapter,
      );
      addTearDown(() {
        queue.dispose();
        store.dispose();
      });

      expect(queue.matches('/api/todos/42'), isTrue);
      expect(queue.matches('/api/other'), isFalse);

      // Seed entity and optimistic mutation before enqueueing.
      _patchEntities(store, <Map<String, Object?>>[
        <String, Object?>{
          'type': 'todo',
          'id': '1',
          'fields': <String, Object?>{
            'title': <String, Object?>{'const_string': 'Original'},
          },
        },
      ]);
      _patchEntities(store, <Map<String, Object?>>[
        <String, Object?>{
          'type': 'todo',
          'id': '1',
          'rollback_id': 'rb_todo_1',
          'fields': <String, Object?>{
            'title': <String, Object?>{'const_string': 'Edited Offline'},
          },
        },
      ]);
      store.setString('todo_title', 'Edited Offline');

      final entry1 = queue.enqueue(
        url: '/api/todos/1',
        params: const <String, String>{'title': 'Edited Offline'},
        targetKey: 'todo_save_result',
        errorKey: 'todo_save_err',
        rollbackOnError: true,
        rollbackId: 'rb_todo_1',
        snapshot: const <String, String>{'todo_title': 'Original'},
      );
      expect(entry1.rollbackId, startsWith('oq:'));
      expect(store.getString('sys.offline.pending'), '1');
      expect(store.getString('sys.offline.pending_count'), '1');

      // Hydrate a second queue from the same storage adapter to verify persistence.
      final rehydrated = OfflineQueue(
        stateStore: store,
        policy: policy,
        storageAdapter: adapter,
      );
      expect(rehydrated.pendingCount, 1);
      expect(rehydrated.entries.first.id, entry1.id);
      rehydrated.dispose();

      // Replay with 422 rejection -> rolls back optimistic state & entity frame, writes `sys.offline.rejected`.
      final seenHeaders = <Map<String, String>>[];
      queue.replaySender = (entry, headers) async {
        seenHeaders.add(headers);
        return (
          statusCode: 422,
          responseBody: '',
          errorMessage: 'Validation failed',
        );
      };
      store.setString('sys.network.online', 'true');
      await queue.flush();

      expect(seenHeaders, hasLength(1));
      expect(seenHeaders.first['Idempotency-Key'], entry1.id);
      expect(queue.pendingCount, 0);
      expect(store.getString('sys.offline.pending'), '0');
      expect(store.getString('todo_title'), 'Original');
      // The renamed entity rollback frame was already rolled back by `flush()`.
      expect(store.rollbackEntityMutation(entry1.rollbackId), isFalse);
      expect(store.getString('todo_save_err'), 'Validation failed');
      expect(store.getString('todo_save_err_status'), '422');
      expect(store.getString('sys.offline.rejected.status'), '422');
      expect(store.getString('sys.offline.rejected.url'), '/api/todos/1');
    });
  });

  group('Phase 6.3 — Push Notifications & Tap-Routing Corpus', () {
    test('passes all vectors in notifications_tap_routing_corpus.json', () {
      final file = _resolveTestDataFile(
        'conformance/testdata/notifications_tap_routing_corpus.json',
      );
      final root = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
      final allowedRoutes = (root['allowed_routes'] as List<Object?>)
          .cast<String>();
      final cases = (root['cases'] as List<Object?>)
          .cast<Map<String, Object?>>();
      expect(cases, isNotEmpty);

      final store = StateStore();
      final adapter = _FakeNotificationsAdapter();
      final navigated = <NotificationTapOutcome>[];
      final manager = NotificationsManager(
        stateStore: store,
        adapter: adapter,
        allowedRoutes: allowedRoutes,
        onNavigateRoute: navigated.add,
      );
      addTearDown(store.dispose);

      for (final c in cases) {
        final caseId = c['id'] as String;
        if (c['reset_deduper'] == true) {
          manager.resetTapHistory();
        }
        final coldStart = (c['cold_start'] as bool?) ?? false;
        final payload = c['payload']!;
        final outcome = manager.evaluateTap(payload, coldStart: coldStart);
        final exp = (c['expect'] as Map<Object?, Object?>)
            .cast<String, Object?>();

        expect(
          outcome.decision,
          exp['decision'],
          reason: 'Case "$caseId" decision',
        );
        expect(outcome.route, exp['route'], reason: 'Case "$caseId" route');
        expect(
          outcome.fullRoute,
          exp['full_route'],
          reason: 'Case "$caseId" full_route',
        );
        if (exp.containsKey('params')) {
          expect(
            outcome.params,
            (exp['params'] as Map<Object?, Object?>).cast<String, String>(),
            reason: 'Case "$caseId" params',
          );
        }
        if (exp.containsKey('title')) {
          expect(outcome.title, exp['title'], reason: 'Case "$caseId" title');
        }
        if (exp.containsKey('body')) {
          expect(outcome.body, exp['body'], reason: 'Case "$caseId" body');
        }
        if (exp.containsKey('channel')) {
          expect(
            outcome.channel,
            exp['channel'],
            reason: 'Case "$caseId" channel',
          );
        }
      }
      expect(navigated, isNotEmpty);
    });

    test(
      'handles REQUEST_PERMISSION, REGISTER, and UNREGISTER commands',
      () async {
        final store = StateStore();
        final adapter = _FakeNotificationsAdapter();
        final manager = NotificationsManager(
          stateStore: store,
          adapter: adapter,
        );
        addTearDown(store.dispose);

        expect(store.getString('sys.notifications.permission'), 'default');
        expect(store.getString('sys.notifications.registered'), 'false');

        expect(await manager.handleNotificationsCommand(1), isNull);
        expect(store.getString('sys.notifications.permission'), 'granted');
        expect(store.getString('sys.notifications.registered'), 'true');

        expect(await manager.handleNotificationsCommand(2), isNull);
        expect(store.getString('sys.notifications.registered'), 'false');
      },
    );
  });

  group('Phase 6.4 — Route Prefetch, Link Options, Haptic Intensity, Share Dialog Title & Telemetry', () {
    testWidgets(
      'wires link options, viewport prefetch, telemetry, haptic intensity, and share dialogTitle',
      (tester) async {
        final controller = RuntimeController();
        final telemetry = InMemoryTelemetryAdapter(
          stateStore: controller.stateStore,
        );
        controller.telemetryAdapter = telemetry;
        addTearDown(controller.dispose);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'phase6_screen',
            'root': <String, Object?>{
              'id': 'root_col',
              'type': 'STACK',
              'children': <Object?>[
                <String, Object?>{
                  'id': 'cta_link',
                  'type': 'BUTTON',
                  'text_value': 'Download Report',
                  'url': '/reports/q4',
                  'target_context': 'NEW',
                  'link_relations': 'noopener external prefetch',
                  'download_filename': 'q4_report.pdf',
                  'prefetch_strategy': 'VIEWPORT',
                  'replaces_history_entry': true,
                  'tracking_id': 'trk_download_q4',
                  'tracking_type': 'cta_button',
                  'tracking_description': 'Quarterly report download link',
                  'logging_payload': 'payload_v1',
                },
              ],
            },
          },
        );
        controller.loadLayoutBytes(layoutBytes);

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: AetherHost(controller: controller),
          ),
        );
        await tester.pump();

        // Viewport prefetch and impression telemetry fired on build.
        expect(
          controller.stateStore.getString('prefetch.route./reports/q4'),
          'true',
        );
        expect(
          controller.routePrefetch.prefetchedDestinations,
          contains('/reports/q4'),
        );
        expect(telemetry.events, hasLength(1));
        expect(telemetry.events.first.eventKind, 'impression');
        expect(telemetry.events.first.trackingId, 'trk_download_q4');
        expect(telemetry.events.first.trackingType, 'cta_button');
        expect(
          telemetry.events.first.trackingDescription,
          'Quarterly report download link',
        );
        expect(
          utf8.decode(telemetry.events.first.loggingPayload),
          'payload_v1',
        );

        // Tap button -> records link navigation options and interaction telemetry.
        await tester.tap(find.text('Download Report'));
        await tester.pump();

        expect(
          controller.stateStore.getString('sys.link.last_download_filename'),
          'q4_report.pdf',
        );
        expect(
          controller.stateStore.getString('sys.link.last_target_context'),
          'new',
        );
        expect(
          controller.stateStore.getString('sys.link.last_relations'),
          'external noopener prefetch',
        );
        expect(telemetry.events, hasLength(2));
        expect(telemetry.events.last.eventKind, 'interaction');

        // Haptic intensity and Share dialogTitle dispatch.
        await controller.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 12,
            payloadTag: 15,
            payload: HapticCommandPayload(
              pattern: 0,
              durationMs: 0,
              intensity: 0.75,
            ),
            once: false,
          ),
        );
        expect(
          controller.stateStore.getString('sys.haptic.last_intensity'),
          '0.75',
        );

        await controller.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 14,
            payloadTag: 17,
            payload: ShareCommandPayload(
              title: 'Doc',
              text: 'Body',
              url: 'https://example.com',
              filesStateKey: 'Share Q4 Report',
            ),
            once: false,
          ),
        );
        expect(
          controller.stateStore.getString('sys.share.last_dialog_title'),
          'Share Q4 Report',
        );

        final capturedFiles = <ShareFileData>[];
        controller.actionDispatcher.shareFilesHandler =
            ({
              required String title,
              required String text,
              required String url,
              required String dialogTitle,
              required List<ShareFileData> files,
            }) async {
              capturedFiles.addAll(files);
            };
        await controller.actionDispatcher.dispatchCommand(
          ClientCommand(
            commandType: 18,
            payloadTag: 19,
            payload: ShareCommandPayload(
              title: 'Inline Photo',
              text: '',
              url: '',
              filesStateKey: 'Share Photo',
              files: <ShareFilePayload>[
                ShareFilePayload(
                  filename: 'photo.png',
                  mimeType: 'image/png',
                  data: Uint8List.fromList(<int>[137, 80, 78, 71]),
                  url: '',
                ),
              ],
            ),
            once: false,
          ),
        );
        expect(capturedFiles.length, 1);
        expect(capturedFiles.first.filename, 'photo.png');
        expect(capturedFiles.first.mimeType, 'image/png');
        expect(capturedFiles.first.data, <int>[137, 80, 78, 71]);

        // Sanitization, disallowed scheme filtering, and untrusted allowlist/HTTPS/cap checks.
        capturedFiles.clear();
        controller.stateStore.isRouteTrusted = false;
        controller.actionDispatcher.allowedRpcs = <RpcAllowPattern>[
          RpcAllowPattern.tryParse('https://cdn.example.com/public/*')!,
        ];
        await controller.actionDispatcher.dispatchAction(
          ClientAction(
            trigger: 'onTap',
            scriptPayload: '',
            commands: <ClientCommand>[
              ClientCommand(
                commandType: 18,
                payloadTag: 19,
                payload: ShareCommandPayload(
                  title: 'Untrusted',
                  text: '',
                  url: '',
                  filesStateKey: '',
                  files: <ShareFilePayload>[
                    ShareFilePayload(
                      filename: '../../etc/passwd/photo',
                      mimeType: 'image/png',
                      data: Uint8List.fromList(<int>[1, 2]),
                      url: '',
                    ),
                    ShareFilePayload(
                      filename: 'local.txt',
                      mimeType: 'text/plain',
                      data: Uint8List(0),
                      url: 'file:///etc/passwd',
                    ),
                    ShareFilePayload(
                      filename: 'blocked.png',
                      mimeType: 'image/png',
                      data: Uint8List(0),
                      url: 'https://evil.example.com/secret.png',
                    ),
                    ShareFilePayload(
                      filename: 'plain.png',
                      mimeType: 'image/png',
                      data: Uint8List(0),
                      url: 'http://cdn.example.com/public/a.png',
                    ),
                  ],
                ),
                once: false,
              ),
            ],
            debounceMs: 0,
            throttleMs: 0,
            rowScope: Uint8List(0),
            once: false,
            intersectionRatio: 0,
            intersectionDirection: 0,
            dwellMs: 0,
            visibilityGroup: '',
          ),
          userGesture: true,
        );
        expect(capturedFiles.length, 1);
        expect(capturedFiles.first.filename, 'photo.png');
        expect(capturedFiles.first.data, <int>[1, 2]);

        // Boa script Aether.share({ files }) dispatches via plugin call tag 16.
        capturedFiles.clear();
        controller.stateStore.isRouteTrusted = true;
        await controller.actionDispatcher.dispatchAction(
          ClientAction(
            trigger: 'onTap',
            commands: const <ClientCommand>[],
            scriptPayload: "Aether.share({ title: 'From Script', files: [{ filename: '../chart', data: 'data:image/png;base64,iVBORw==' }] });",
            debounceMs: 0,
            throttleMs: 0,
            rowScope: Uint8List(0),
            once: false,
            intersectionRatio: 0,
            intersectionDirection: 0,
            dwellMs: 0,
            visibilityGroup: '',
          ),
          userGesture: true,
        );
        expect(capturedFiles.length, 1);
        expect(capturedFiles.first.filename, 'chart.png');
        expect(capturedFiles.first.mimeType, 'image/png');
        expect(capturedFiles.first.data, <int>[137, 80, 78, 71]);
      },
    );

    testWidgets(
      'triggers hover prefetch on focus and queues SERVER_ACTION automatically when offline',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        final replayedUrls = <String>[];
        controller.offlineQueue = OfflineQueue(
          stateStore: controller.stateStore,
          policy: const OfflinePolicy(queue: <String>['/api/todos/*']),
          replaySender: (entry, headers) async {
            replayedUrls.add(entry.url);
            return (
              statusCode: 200,
              responseBody: 'synced_ok',
              errorMessage: '',
            );
          },
        );

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'hover_offline_screen',
            'root': <String, Object?>{
              'id': 'root_col',
              'type': 'STACK',
              'children': <Object?>[
                <String, Object?>{
                  'id': 'hover_btn',
                  'type': 'BUTTON',
                  'text_value': 'Open Settings',
                  'url': '/settings/profile',
                  'prefetch_strategy': 'HOVER',
                },
              ],
            },
          },
        );
        controller.loadLayoutBytes(layoutBytes);

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: AetherHost(controller: controller),
          ),
        );
        await tester.pump();

        // Not prefetched until hovered or focused.
        expect(
          controller.stateStore.getString('prefetch.route./settings/profile'),
          isNull,
        );
        controller.focusNodeFor('hover_btn').requestFocus();
        await tester.pump();
        expect(
          controller.stateStore.getString('prefetch.route./settings/profile'),
          'true',
        );

        // Go offline and dispatch a SERVER_ACTION matching `/api/todos/*`.
        controller.stateStore
          ..setString('todo_status', 'draft')
          ..setString('sys.network.online', 'false');

        await controller.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 5,
            payloadTag: 6,
            payload: ServerActionCommandPayload(
              url: '/api/todos/42',
              params: <String, ClientLiteralValue>{},
              targetStateKey: 'todo_status',
              onSuccess: <ClientCommand>[],
              onError: <ClientCommand>[],
              errorStateKey: 'todo_err',
              rollbackOnError: true,
              rollbackId: '',
              targetBinding: '',
              encType: 0,
              mobileTransport: 0,
              grpcPath: '',
              endpointOrigin: '',
              timeoutMs: 0,
              responseMode: 2,
              method: 2,
              responseBinding: '',
              httpErrorsSucceed: false,
              responseAsText: true,
              auth: 0,
            ),
            once: false,
          ),
        );

        expect(controller.stateStore.getString('sys.offline.pending'), '1');
        expect(controller.offlineQueue!.pendingCount, 1);

        // Reconnect -> queue automatically replays and updates targetStateKey.
        controller.stateStore.setString('sys.network.online', 'true');
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 20));

        expect(replayedUrls, <String>['/api/todos/42']);
        expect(controller.stateStore.getString('sys.offline.pending'), '0');
        expect(controller.stateStore.getString('todo_status'), 'synced_ok');
      },
    );
  });
}
