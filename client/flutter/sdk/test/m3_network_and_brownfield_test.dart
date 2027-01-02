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
import 'dart:ui' as ui;

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart' hide ActionDispatcher;
import 'package:flutter_test/flutter_test.dart';

/// The design tokens Flutter renders with: those of the OS it runs on.
final String _hostTokenPlatform = Platform.isIOS
    ? 'ios'
    : Platform.isMacOS
    ? 'macos'
    : 'android';

void main() {
  group('M3 SSE parser (WHATWG Server-Sent Events)', () {
    test('parses multi-byte UTF-8 boundary splits, CRLF/CR/LF, BOM, comments, '
        'retry, id, and data-less reload events', () async {
      // Leading UTF-8 BOM + comment + retry + multi-line data with split emoji.
      final rocketBytes = utf8.encode('🚀');
      expect(rocketBytes.length, 4);

      final part1 = <int>[
        0xEF,
        0xBB,
        0xBF,
        ...utf8.encode(': keepalive comment\r\n'),
        ...utf8.encode('retry: 2500\r'),
        ...utf8.encode('id: evt-1\n'),
        ...utf8.encode('event: state_patch\r\n'),
        ...utf8.encode('data: line1 '),
        ...rocketBytes.sublist(0, 2),
      ];
      final part2 = <int>[
        ...rocketBytes.sublist(2),
        ...utf8.encode('\r\ndata: line2\r\n\r\n'),
        // Data-less layout_update event (used by Aether dev reload) + NUL id ignore.
        ...utf8.encode('id: bad\u0000id\n'),
        ...utf8.encode('event: layout_update\n\n'),
      ];

      final events = await const SseParser()
          .bind(Stream<List<int>>.fromIterable(<List<int>>[part1, part2]))
          .toList();

      expect(events, hasLength(2));
      expect(events[0].event, 'state_patch');
      expect(events[0].id, 'evt-1');
      expect(events[0].data, 'line1 🚀\nline2');
      expect(events[0].retryMs, 2500);

      expect(events[1].event, 'layout_update');
      expect(events[1].id, 'evt-1');
      expect(events[1].data, isEmpty);
    });

    test(
      'StateStore.appendString and applyPushJsonBatch coalesce append_text',
      () {
        final store = StateStore();
        addTearDown(store.dispose);
        store.appendString('reply', 'Hel');
        store.appendString('reply', '');
        store.appendString('reply', 'lo');
        expect(store.getString('reply'), 'Hello');

        final ok = store.applyPushJsonBatch(<String>[
          '{"state_delta":[{"op":"append_text","path":"/reply","value":" "}]}',
          '{"state_delta":[{"op":"append_text","path":"/reply","value":"world"}]}',
          '{"state_delta":[{"op":"replace","path":"/n","value":"7"},{"op":"append_text","path":"/n","value":"0"}]}',
        ], isTrusted: true);
        expect(ok, isTrue);
        expect(store.getString('reply'), 'Hello world');
        expect(store.getString('n'), '70');
      },
    );
  });

  group(
    'M3 NetworkClient HTTP transport, native assets, and SSE hot-reload',
    () {
      HttpOverrides? previousHttpOverrides;

      setUp(() {
        previousHttpOverrides = HttpOverrides.current;
        HttpOverrides.global = null;
      });

      tearDown(() {
        HttpOverrides.global = previousHttpOverrides;
      });

      testWidgets(
        'executes route .pb fetch with ETag/304, 426 upgrade detection, '
        'native asset auto-ingestion, SERVER_ACTION, FETCH_RESOURCE, and live SSE reload',
        (tester) async {
          late HttpServer server;
          final recordedHeaders = <String, Map<String, String>>{};
          final requestedPaths = <String>[];
          final sseControllers = <StreamController<List<int>>>[];
          var currentTitle = 'Initial v1';
          var currentEtag = '"etag-v1"';
          var force426 = false;
          var resourceCallCount = 0;

          Uint8List buildIndexPb() {
            return FlutterDevtools.buildLayoutResponse(<String, Object?>{
              'screen_id': 'm3_live_screen',
              'title': currentTitle,
              'styles_hash': 'sh_m3_test',
              'platform_tokens_hash': <String, Object?>{
                'flutter': 'th_m3_test',
              },
              'initial_state': <String, Object?>{
                'headline': currentTitle,
                'live_banner': 'waiting',
                'action_status': 'idle',
                'profile': '',
              },
              'root': <String, Object?>{
                'id': 'root_col',
                'type': 'STACK',
                'style': <String, Object?>{
                  'flexDirection': 'column',
                  'width': '360px',
                  'height': '480px',
                },
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'headline_txt',
                    'type': 'TEXT',
                    'text_value': currentTitle,
                    'style': <String, Object?>{'height': '32px'},
                  },
                  <String, Object?>{
                    'id': 'banner_txt',
                    'type': 'TEXT',
                    'text_value': 'waiting',
                    'bindings': <Object?>[
                      <String, Object?>{
                        'field': 'VALUE',
                        'key': 'live_banner',
                        'ast': <String, Object?>{'ident': 'live_banner'},
                      },
                    ],
                    'style': <String, Object?>{'height': '32px'},
                  },
                  <String, Object?>{
                    'id': 'action_txt',
                    'type': 'TEXT',
                    'text_value': 'idle',
                    'bindings': <Object?>[
                      <String, Object?>{
                        'field': 'VALUE',
                        'key': 'action_status',
                        'ast': <String, Object?>{'ident': 'action_status'},
                      },
                    ],
                    'style': <String, Object?>{'height': '32px'},
                  },
                  <String, Object?>{
                    'id': 'res_txt',
                    'type': 'TEXT',
                    'text_value': '',
                    'bindings': <Object?>[
                      <String, Object?>{
                        'field': 'VALUE',
                        'key': 'profile',
                        'ast': <String, Object?>{'ident': 'profile'},
                      },
                    ],
                    'style': <String, Object?>{'height': '32px'},
                  },
                ],
              },
            });
          }

          final styleAssetPb = FlutterDevtools.buildNativeAssetProtobuf(
            kind: 'style_table',
            hash: 'sh_m3_test',
          );
          final tokenAssetPb = FlutterDevtools.buildNativeAssetProtobuf(
            kind: 'tokens',
            hash: 'th_m3_test',
          );

          await tester.runAsync(() async {
            server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
            server.listen((req) async {
              final path = req.uri.path;
              requestedPaths.add(path);
              final hdrs = <String, String>{};
              req.headers.forEach((name, values) {
                hdrs[name.toLowerCase()] = values.join(', ');
              });
              recordedHeaders[path] = hdrs;

              if (force426) {
                req.response.statusCode = HttpStatus.upgradeRequired;
                req.response.headers.set('x-aether-protocol-epoch', '99');
                await req.response.close();
                return;
              }

              if (path == '/index' || path == '/index.pb') {
                if (hdrs['if-none-match'] == currentEtag) {
                  req.response.statusCode = HttpStatus.notModified;
                  await req.response.close();
                  return;
                }
                final pb = buildIndexPb();
                req.response.statusCode = HttpStatus.ok;
                req.response.headers
                  ..set('content-type', 'application/x-protobuf')
                  ..set('etag', currentEtag);
                req.response.add(pb);
                await req.response.close();
                return;
              }

              if (path == '/_aether/styles/styles.sh_m3_test.pb') {
                req.response.statusCode = HttpStatus.ok;
                req.response.headers.set(
                  'content-type',
                  'application/x-protobuf',
                );
                req.response.add(styleAssetPb);
                await req.response.close();
                return;
              }

              if (path ==
                  '/_aether/styles/tokens.$_hostTokenPlatform.th_m3_test.pb') {
                req.response.statusCode = HttpStatus.ok;
                req.response.headers.set(
                  'content-type',
                  'application/x-protobuf',
                );
                req.response.add(tokenAssetPb);
                await req.response.close();
                return;
              }

              if (path == '/api/submit') {
                final bodyText = await utf8.decoder.bind(req).join();
                final decoded = jsonDecode(bodyText) as Map<String, Object?>;
                req.response.statusCode = HttpStatus.ok;
                req.response.headers.set('content-type', 'application/json');
                req.response.write(
                  jsonEncode(<String, Object?>{
                    'state_delta': <String, Object?>{
                      'action_status': 'submitted:${decoded['item']}',
                    },
                    'result': 'ok',
                  }),
                );
                await req.response.close();
                return;
              }

              if (path == '/api/profile') {
                resourceCallCount++;
                final pb = FlutterDevtools.encodeResourceProtobuf(
                  body: 'Profile #$resourceCallCount',
                  id: 'profile',
                );
                req.response.statusCode = HttpStatus.ok;
                req.response.headers.set(
                  'content-type',
                  'application/x-protobuf',
                );
                req.response.add(pb);
                await req.response.close();
                return;
              }

              if (path == '/_aether/api/v1/subscribe') {
                req.response.statusCode = HttpStatus.ok;
                req.response.headers
                  ..set('content-type', 'text/event-stream')
                  ..set('cache-control', 'no-cache');
                req.response.bufferOutput = false;
                req.response.add(utf8.encode(': connected\n\n'));
                await req.response.flush();
                final controller = StreamController<List<int>>();
                sseControllers.add(controller);
                await for (final chunk in controller.stream) {
                  req.response.add(chunk);
                  await req.response.flush();
                }
                await req.response.close();
                return;
              }

              req.response.statusCode = HttpStatus.notFound;
              await req.response.close();
            });
          });

          final controller = RuntimeController();
          final baseUri = Uri.parse('http://127.0.0.1:${server.port}');
          final client = NetworkClient(
            baseUri: baseUri,
            stateStore: controller.stateStore,
            clientVersion: '7',
          );
          controller.attachClient(client);
          controller.actionDispatcher.currentOrigin = baseUri.origin;

          addTearDown(controller.dispose);

          // 1. Load initial /index route and verify native asset auto-fetch.
          late FetchedRoute firstFetch;
          await tester.runAsync(() async {
            firstFetch = await client.loadRoute('/index');
            controller.loadStyleTableBytes(FlutterDevtools.styleTableBytes());
          });

          expect(firstFetch.fromCache, isFalse);
          // A streamed layout preferred (STATE_SEMANTICS.md §27 rule 6).
          expect(recordedHeaders['/index.pb']?['accept'], LayoutStream.accept);
          // Flutter renders with the design tokens of the OS it runs on.
          expect(
            recordedHeaders['/index.pb']?['x-aether-platform'],
            _hostTokenPlatform,
          );
          expect(recordedHeaders['/index.pb']?['x-aether-client-version'], '7');
          expect(recordedHeaders['/index.pb']?['x-aether-protocol-epoch'], '2');
          expect(
            requestedPaths,
            containsAll(<String>[
              '/index.pb',
              '/_aether/styles/styles.sh_m3_test.pb',
              '/_aether/styles/tokens.$_hostTokenPlatform.th_m3_test.pb',
            ]),
          );

          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.ltr,
              child: AetherHost(controller: controller),
            ),
          );
          await tester.pump();
          expect(find.text('Initial v1', findRichText: true), findsOneWidget);

          // 2. Second fetch hits ETag -> 304 Not Modified cache AND carries active
          // X-Aether-Styles-Hash / X-Aether-Tokens-Hash headers!
          late FetchedRoute cachedFetch;
          await tester.runAsync(() async {
            cachedFetch = await client.fetchRoute('/index');
          });
          expect(cachedFetch.fromCache, isTrue);
          expect(recordedHeaders['/index.pb']?['if-none-match'], '"etag-v1"');
          expect(
            recordedHeaders['/index.pb']?['x-aether-styles-hash'],
            'sh_m3_test',
          );
          expect(
            recordedHeaders['/index.pb']?['x-aether-tokens-hash'],
            'th_m3_test',
          );

          // 3. 426 Upgrade Required throws ProtocolUpgradeException.
          force426 = true;
          ProtocolUpgradeException? upgradeErr;
          await tester.runAsync(() async {
            try {
              await client.fetchRoute('/index', bypassCache: true);
            } on ProtocolUpgradeException catch (e) {
              upgradeErr = e;
            }
          });
          force426 = false;
          expect(upgradeErr, isNotNull);
          expect(upgradeErr!.serverProtocolEpoch, '99');

          // 4. Dispatch SERVER_ACTION and FETCH_RESOURCE (+ INVALIDATE_RESOURCES).
          final serverActionCmd = ClientCommand.fromProtoBytes(
            FlutterDevtools.encodeProtoJson(0, <String, Object?>{
              'kind': 'server_action',
              'url': '/api/submit',
              'target_state_key': 'last_submit_result',
              'params': <String, Object?>{'item': 'widget-42'},
            }),
          )!;
          final fetchResourceCmd = ClientCommand.fromProtoBytes(
            FlutterDevtools.encodeProtoJson(0, <String, Object?>{
              'kind': 'fetch_resource',
              'resource_id': 'profile',
              'url': '/api/profile',
            }),
          )!;

          await tester.runAsync(() async {
            await controller.actionDispatcher.dispatchCommand(serverActionCmd);
            await controller.actionDispatcher.dispatchCommand(fetchResourceCmd);
            // Second fetch without force_refetch uses in-memory cache.
            await controller.actionDispatcher.dispatchCommand(fetchResourceCmd);
          });
          await tester.pump();

          expect(controller.stateStore.getString('last_submit_result'), 'ok');
          expect(
            find.text('submitted:widget-42', findRichText: true),
            findsOneWidget,
          );
          expect(find.text('Profile #1', findRichText: true), findsOneWidget);
          expect(resourceCallCount, 1);

          // Invalidate 'profile' and fetch again -> hits server for Profile #2.
          final invalidateCmd = ClientCommand.fromProtoBytes(
            FlutterDevtools.encodeProtoJson(0, <String, Object?>{
              'kind': 'invalidate_resources',
              'tag_pattern': 'profile*',
            }),
          )!;
          await tester.runAsync(() async {
            await controller.actionDispatcher.dispatchCommand(invalidateCmd);
            await controller.actionDispatcher.dispatchCommand(fetchResourceCmd);
          });
          await tester.pump();
          expect(resourceCallCount, 2);
          expect(find.text('Profile #2', findRichText: true), findsOneWidget);

          // 5. Connect SSE dev reload stream and push state + layout_update events.
          await tester.runAsync(() async {
            await client.connectDevReload(route: '/index');
            final deadline = DateTime.now().add(const Duration(seconds: 3));
            while (sseControllers.isEmpty &&
                DateTime.now().isBefore(deadline)) {
              await Future<void>.delayed(const Duration(milliseconds: 10));
            }
            expect(sseControllers, isNotEmpty);

            // Push state patch via SSE.
            sseControllers.first.add(
              utf8.encode(
                'data: {"dynamic_state":{"live_banner":"SSE Push OK"}}\n\n',
              ),
            );
            await Future<void>.delayed(const Duration(milliseconds: 40));
          });
          await tester.pump();
          expect(find.text('SSE Push OK', findRichText: true), findsOneWidget);

          // Update route on server and push `event: layout_update`.
          currentTitle = 'Hot Reloaded v2';
          currentEtag = '"etag-v2"';
          await tester.runAsync(() async {
            sseControllers.first.add(
              utf8.encode('event: layout_update\ndata: {"reload":true}\n\n'),
            );
            final deadline = DateTime.now().add(const Duration(seconds: 3));
            while (controller.title != 'Hot Reloaded v2' &&
                DateTime.now().isBefore(deadline)) {
              await Future<void>.delayed(const Duration(milliseconds: 15));
            }
            controller.loadStyleTableBytes(FlutterDevtools.styleTableBytes());
          });
          await tester.pump();
          expect(
            find.text('Hot Reloaded v2', findRichText: true),
            findsOneWidget,
          );

          await tester.runAsync(() async {
            await client.dispose();
            for (final c in sseControllers) {
              await c.close();
            }
            await server.close(force: true);
          });
        },
      );
    },
  );

  group('M3 Brownfield StateBridge & WebViewport', () {
    testWidgets('synchronizes two-way ValueListenable state and host functions with '
        'mounted AetherHost and detaches cleanly on dispose', (tester) async {
      final layoutBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'brownfield_screen',
        'initial_state': <String, Object?>{
          'counter': 1,
          'enabled': true,
          'greeting': 'Hello Host',
        },
        'root': <String, Object?>{
          'id': 'root_stack',
          'type': 'STACK',
          'style': <String, Object?>{
            'flexDirection': 'column',
            'width': '320px',
            'height': '240px',
          },
          'children': <Object?>[
            <String, Object?>{
              'id': 'greeting_label',
              'type': 'TEXT',
              'text_value': 'Hello Host',
              'bindings': <Object?>[
                <String, Object?>{
                  'field': 'VALUE',
                  'key': 'greeting',
                  'ast': <String, Object?>{'ident': 'greeting'},
                },
              ],
              'style': <String, Object?>{'height': '32px'},
            },
            <String, Object?>{
              'id': 'inc_button',
              'type': 'BUTTON',
              'label': 'Increment in Aether',
              'style': <String, Object?>{'width': '200px', 'height': '44px'},
              'actions': <Object?>[
                <String, Object?>{
                  'trigger': 'onTap',
                  'commands': <Object?>[
                    <String, Object?>{
                      'kind': 'set_state',
                      'key': 'counter',
                      'value': 2,
                    },
                  ],
                },
              ],
            },
          ],
        },
      });

      final controller = RuntimeController()
        ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
        ..loadLayoutBytes(layoutBytes);
      final bridge = StateBridge.fromController(controller);
      addTearDown(() {
        bridge.dispose();
        controller.dispose();
      });

      final counterListenable = bridge.watchInt('counter');
      final enabledListenable = bridge.watchBool('enabled');
      final greetingListenable = bridge.watchString('greeting');
      final profileJsonListenable = bridge.watchJson<Map<String, Object?>>(
        'profile',
        (decoded) => decoded is Map<String, Object?>
            ? decoded
            : const <String, Object?>{'tier': 'free'},
      );

      expect(counterListenable.value, 1);
      expect(enabledListenable.value, isTrue);
      expect(greetingListenable.value, 'Hello Host');
      expect(profileJsonListenable.value, <String, Object?>{'tier': 'free'});

      String? invokedHostArg;
      bridge.registerHostFunction('host.sync', (
        instanceId,
        evaluatedArgs,
        payload,
        payloadType,
      ) async {
        invokedHostArg = evaluatedArgs['source'] ?? instanceId;
        return FlutterDevtools.encodeStateDelta(<Object?>[
          <String, Object?>{
            'op': 'replace',
            'path': 'greeting',
            'value': 'Synced from Host Function',
          },
        ]);
      });

      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: Column(
            children: <Widget>[
              ValueListenableBuilder<int>(
                valueListenable: counterListenable,
                builder: (context, count, _) => Text('Host count: $count'),
              ),
              Expanded(child: AetherHost(controller: controller)),
            ],
          ),
        ),
      );
      await tester.pump();

      expect(find.text('Host count: 1'), findsOneWidget);
      expect(find.text('Hello Host', findRichText: true), findsOneWidget);

      // Aether -> Host: tap the Aether button to update `counter` to 2.
      await tester.tap(find.text('Increment in Aether', findRichText: true));
      await tester.pump();
      expect(counterListenable.value, 2);
      expect(find.text('Host count: 2'), findsOneWidget);

      // Host -> Aether: mutate state via StateBridge.batch.
      bridge.batch(() {
        bridge
          ..setInt('counter', 42)
          ..setString('greeting', 'Updated by Host')
          ..setJson('profile', <String, Object?>{'tier': 'pro'});
      });
      await tester.pump();
      expect(find.text('Host count: 42'), findsOneWidget);
      expect(find.text('Updated by Host', findRichText: true), findsOneWidget);
      expect(profileJsonListenable.value, <String, Object?>{'tier': 'pro'});

      // Invoke registered host function and verify returned StateDelta applies.
      await controller.actionDispatcher.dispatchCommand(
        ClientCommand(
          commandType: 20,
          payloadTag: 20,
          payload: InvokeHostFunctionCommandPayload(
            functionId: 'host.sync',
            instanceId: 'inst-1',
            args: const <String, ClientExpr>{},
            payload: Uint8List(0),
            payloadType: '',
            passEvent: false,
          ),
          once: false,
        ),
      );
      await tester.pump();
      expect(invokedHostArg, 'inst-1');
      expect(greetingListenable.value, 'Synced from Host Function');
      expect(
        find.text('Synced from Host Function', findRichText: true),
        findsOneWidget,
      );

      // Disposing the bridge stops forwarding subsequent state updates.
      bridge.dispose();
      controller.stateStore.setString('greeting', 'After Dispose');
      expect(greetingListenable.value, 'Synced from Host Function');
    });

    testWidgets(
      'resolves WebViewport URLs and renders non-Web fallback cleanly',
      (tester) async {
        final uri = resolveAetherWebRouteUri(
          Uri.parse('http://127.0.0.1:8080'),
          'dashboard?embed=flutter',
        );
        expect('$uri', 'http://127.0.0.1:8080/dashboard?embed=flutter');

        final webController = WebViewportController();

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: WebViewport(
              baseUri: Uri.parse('http://127.0.0.1:8080'),
              route: '/dashboard',
              controller: webController,
            ),
          ),
        );
        await tester.pump();

        expect(
          find.textContaining('WebViewport(', findRichText: true),
          findsOneWidget,
        );
      },
    );

    testWidgets('negotiates Accept-Language, basePath, and X-Aether-LFHs omitted '
        'visual_tree completion + cache-miss retry', (tester) async {
      final prevOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
      addTearDown(() {
        HttpOverrides.global = prevOverrides;
      });

      final fullPb = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lfh_negotiated_screen',
        'title': 'LFH Negotiated',
        'root': <String, Object?>{
          'id': 'root',
          'type': 'TEXT',
          'text_value': 'Hello LFH',
        },
      });
      final lfhId = utf8.encode('lfh_negotiated_v1');
      final fullWithLfh =
          (BytesBuilder(copy: false)
                ..add(fullPb)
                ..addByte(0x0A)
                ..addByte(lfhId.length)
                ..add(lfhId))
              .takeBytes();
      final omittedTreeWithLfh =
          (BytesBuilder(copy: false)
                ..addByte(0x0A)
                ..addByte(lfhId.length)
                ..add(lfhId))
              .takeBytes();
      final unknownLfh = utf8.encode('lfh_evicted_v2');
      final omittedUnknown =
          (BytesBuilder(copy: false)
                ..addByte(0x0A)
                ..addByte(unknownLfh.length)
                ..add(unknownLfh))
              .takeBytes();

      final seenPaths = <String>[];
      final seenAcceptLangs = <String>[];
      final seenLfhs = <String>[];
      var simulateEvictedMissOnce = false;

      late HttpServer server;
      await tester.runAsync(() async {
        server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        server.listen((req) async {
          seenPaths.add(req.uri.path);
          seenAcceptLangs.add(
            req.headers.value(HttpHeaders.acceptLanguageHeader) ?? '',
          );
          final lfhsHeader = req.headers.value('x-aether-lfhs') ?? '';
          seenLfhs.add(lfhsHeader);
          req.response.headers.contentType = ContentType(
            'application',
            'x-protobuf',
          );
          req.response.headers.set(HttpHeaders.etagHeader, '"etag-lfh"');
          if (simulateEvictedMissOnce) {
            simulateEvictedMissOnce = false;
            req.response.add(omittedUnknown);
          } else if (lfhsHeader.split(',').contains('lfh_negotiated_v1')) {
            req.response.add(omittedTreeWithLfh);
          } else {
            req.response.add(fullWithLfh);
          }
          await req.response.close();
        });
      });
      addTearDown(() async {
        await tester.runAsync(() => server.close(force: true));
      });

      final store = StateStore()..setString('sys.locale', 'fr-CA');
      addTearDown(store.dispose);
      final client = NetworkClient(
        baseUri: Uri.parse('http://127.0.0.1:${server.port}'),
        basePath: '/apps/portal/',
        stateStore: store,
      );
      addTearDown(client.dispose);

      // 1. First fetch sends Accept-Language: fr-CA and /apps/portal/home.
      final first = await tester.runAsync(() => client.fetchRoute('/home'));
      expect(first, isNotNull);
      expect(seenPaths.last, '/apps/portal/home.pb');
      expect(seenAcceptLangs.last, 'fr-CA');
      expect(seenLfhs.last, isEmpty);
      expect(client.lfhCache.headerValue, 'lfh_negotiated_v1');

      // 2. Changing localeOverride to ja-JP partitions route cache & sends
      // X-Aether-LFHs: lfh_negotiated_v1; server omits visual_tree and client
      // splices the cached visual_tree back in!
      client.localeOverride = 'ja-JP';
      final second = await tester.runAsync(() => client.fetchRoute('/home'));
      expect(second, isNotNull);
      expect(seenAcceptLangs.last, 'ja-JP');
      expect(seenLfhs.last, 'lfh_negotiated_v1');
      final controller = RuntimeController(stateStore: store);
      addTearDown(controller.dispose);
      controller.loadLayoutBytes(second!.bytes);
      expect(controller.title, 'LFH Negotiated');

      // 3. If server omits visual_tree for an LFH the client does NOT hold,
      // NetworkClient automatically retries without X-Aether-LFHs and succeeds.
      simulateEvictedMissOnce = true;
      final third = await tester.runAsync(() => client.fetchRoute('/uncached'));
      expect(third, isNotNull);
      expect(seenPaths.sublist(seenPaths.length - 2), <String>[
        '/apps/portal/uncached.pb',
        '/apps/portal/uncached.pb',
      ]);
      expect(seenLfhs.last, isEmpty);
    });
  });

  group('Aether.subscribe and SseClient dynamic channels', () {
    HttpOverrides? previousHttpOverrides;

    setUp(() {
      previousHttpOverrides = HttpOverrides.current;
      HttpOverrides.global = null;
    });

    tearDown(() {
      HttpOverrides.global = previousHttpOverrides;
    });

    Future<void> waitFor(
      bool Function() predicate, {
      Duration timeout = const Duration(seconds: 5),
    }) async {
      final deadline = DateTime.now().add(timeout);
      while (!predicate()) {
        if (DateTime.now().isAfter(deadline)) {
          fail('Timed out waiting for condition');
        }
        await Future<void>.delayed(const Duration(milliseconds: 15));
      }
    }

    test(
      'SseClient supports dynamic subscribe/unsubscribe/close and onError',
      () async {
        final seenUris = <Uri>[];
        final openResponses = <HttpResponse>[];
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        addTearDown(() async {
          for (final r in openResponses) {
            try {
              await r.close();
            } on Object {}
          }
          await server.close(force: true);
        });
        server.listen((req) async {
          seenUris.add(req.uri);
          if (req.uri.path == '/forbidden') {
            req.response.statusCode = HttpStatus.forbidden;
            await req.response.close();
            return;
          }
          req.response.statusCode = HttpStatus.ok;
          req.response.headers.set(
            HttpHeaders.contentTypeHeader,
            'text/event-stream',
          );
          req.response.write(': ok\n\n');
          await req.response.flush();
          openResponses.add(req.response);
        });

        final base = Uri.parse('http://127.0.0.1:${server.port}');
        final client = SseClient(
          baseUri: base,
          subscribePath: '/api/events?session=abc',
          channels: const <String>[],
          autoReconnect: false,
        );
        addTearDown(client.close);

        await client.subscribe(const <String>['alpha']);
        await waitFor(() => seenUris.length == 1);
        expect(seenUris.last.path, '/api/events');
        expect(seenUris.last.queryParameters['session'], 'abc');
        expect(seenUris.last.queryParameters['channels'], 'alpha');

        // Re-subscribing to the same channel does not reconnect.
        await client.subscribe(const <String>['alpha']);
        await Future<void>.delayed(const Duration(milliseconds: 40));
        expect(seenUris, hasLength(1));

        // Adding a channel reconnects with both.
        await client.subscribe(const <String>['beta']);
        await waitFor(() => seenUris.length == 2);
        expect(seenUris.last.queryParameters['channels'], 'alpha,beta');

        // Removing one channel reconnects with the remaining one.
        await client.unsubscribe(const <String>['alpha']);
        await waitFor(() => seenUris.length == 3);
        expect(seenUris.last.queryParameters['channels'], 'beta');

        // Removing the last channel disconnects cleanly.
        await client.unsubscribe(const <String>['beta']);
        expect(client.isRunning, isFalse);

        await client.close();
        expect(
          () => client.subscribe(const <String>['late']),
          throwsStateError,
        );

        // HTTP 403 surfaces via onError and does not reconnect.
        final errors = <String>[];
        final errClient = SseClient(
          baseUri: base,
          subscribePath: '/forbidden',
          channels: const <String>['x'],
          autoReconnect: true,
          onError: errors.add,
        );
        addTearDown(errClient.close);
        await errClient.connect();
        await waitFor(() => errors.isNotEmpty);
        expect(errors.first, contains('403'));
      },
    );

    test('SseClient pins subscription URI to the base authority', () async {
      final origin = Uri.parse('https://allowed.example');
      // A subscribePath that is a network-path reference or an absolute URL
      // must not move the connection off the policy-checked host.
      for (final path in <String>[
        '//evil.example/stream?x=1',
        'https://evil.example/stream?x=1',
        r'/\evil.example/stream',
        r'\\evil.example/stream',
      ]) {
        final client = SseClient(
          baseUri: origin,
          subscribePath: path,
          channels: const <String>[],
          verbatimEndpoint: true,
        );
        addTearDown(client.close);
        expect(client.buildSubscriptionUri().host, 'allowed.example');
        expect(client.buildSubscriptionUri().scheme, 'https');
      }
      final normal = SseClient(
        baseUri: origin,
        subscribePath: '/api/events?session=abc',
        channels: const <String>[],
        verbatimEndpoint: true,
      );
      addTearDown(normal.close);
      expect(
        normal.buildSubscriptionUri().toString(),
        'https://allowed.example/api/events?session=abc',
      );
    });

    test(
      'Boa Aether.subscribe/unsubscribe/dispose integrates end-to-end',
      () async {
        final seenUris = <Uri>[];
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        addTearDown(() => server.close(force: true));
        server.listen((req) async {
          seenUris.add(req.uri);
          req.response.statusCode = HttpStatus.ok;
          req.response.headers.set(
            HttpHeaders.contentTypeHeader,
            'text/event-stream',
          );
          req.response.write('event: connected\ndata: {"ok":true}\n\n');
          req.response.write(
            'event: state_delta\ndata: {"dynamic_state":{"sse_count":"9"}}\n\n',
          );
          await req.response.flush();
          await req.response.close();
        });

        final controller = RuntimeController(isTrustedRoute: true);
        addTearDown(controller.dispose);
        controller.stateStore.setString('room', 'studio');
        controller.actionDispatcher.baseUri = Uri.parse(
          'http://127.0.0.1:${server.port}',
        );

        await controller.actionDispatcher.loadScriptModule('''
        globalThis.__events = [];
        globalThis.__unsub = Aether.subscribe(['\${room}'], {
          endpoint: '/api/events?session=s1',
          onConnected: function(info) { Aether.write('cb.connected', String(info.ok)); },
          onEvent: function(ev) { globalThis.__events.push(ev.event); Aether.write('cb.events', globalThis.__events.join(',')); },
          onStateDelta: function(d) { Aether.write('cb.delta', String(d.sse_count)); },
          onError: function(err) { Aether.write('cb.err', err.message); },
        });
      ''');

        await waitFor(
          () =>
              controller.stateStore.getString('cb.delta') == '9' &&
              controller.stateStore.getString('sse_count') == '9',
        );
        expect(seenUris.first.path, '/api/events');
        expect(seenUris.first.queryParameters['session'], 's1');
        expect(seenUris.first.queryParameters['channels'], 'studio');
        expect(controller.stateStore.getString('cb.connected'), 'true');
        expect(
          controller.stateStore.getString('cb.events'),
          contains('state_delta'),
        );
        expect(controller.actionDispatcher.activeSseSubscriptionCount, 1);

        await controller.actionDispatcher.loadScriptModule(
          'globalThis.__unsub();',
        );
        expect(controller.actionDispatcher.activeSseSubscriptionCount, 0);

        // dispose() closes any remaining active subscriptions.
        await controller.actionDispatcher.loadScriptModule(
          "Aether.subscribe('alpha', { endpoint: '/api/events' });",
        );
        expect(controller.actionDispatcher.activeSseSubscriptionCount, 1);
        controller.dispose();
        expect(controller.actionDispatcher.activeSseSubscriptionCount, 0);

        // Relative endpoint without baseUri reports error via onError.
        final noBase = RuntimeController(isTrustedRoute: true);
        addTearDown(noBase.dispose);
        await noBase.actionDispatcher.loadScriptModule('''
        Aether.subscribe('ch', {
          onError: function(err) { Aether.write('nb.err', err.message); },
        });
      ''');
        expect(noBase.stateStore.getString('nb.err'), contains('base URI'));
        expect(noBase.actionDispatcher.activeSseSubscriptionCount, 0);

        // Untrusted route without sse allowlist drops subscribe; MCP guest also blocked.
        final untrusted = RuntimeController(isTrustedRoute: false);
        addTearDown(untrusted.dispose);
        untrusted.actionDispatcher.baseUri = Uri.parse(
          'http://127.0.0.1:${server.port}',
        );
        await untrusted.actionDispatcher.loadScriptModule(
          "Aether.subscribe('secret');",
          isTrusted: false,
        );
        expect(untrusted.actionDispatcher.activeSseSubscriptionCount, 0);
        final guest = RuntimeController(
          isTrustedRoute: true,
          isMcpAppGuest: true,
          guestNamespace: 'guest_sse',
        );
        addTearDown(guest.dispose);
        guest.actionDispatcher.baseUri = Uri.parse(
          'http://127.0.0.1:${server.port}',
        );
        await guest.actionDispatcher.loadScriptModule('''
        Aether.subscribe('secret', {
          onError: function(err) { Aether.write('g.err', err.message); },
        });
      ''');
        expect(guest.actionDispatcher.activeSseSubscriptionCount, 0);
        expect(guest.stateStore.getString('g.err'), contains('MCP App'));
      },
    );

    test('SseClient mints subscribe token via POST /_aether/api/v1/subscribe/token with 401 refresh and skips untrusted', () async {
      final seen =
          <({String method, String path, String? auth, String? subTok})>[];
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(() => server.close(force: true));
      server.listen((req) async {
        final auth = req.headers.value(HttpHeaders.authorizationHeader);
        final subTok = req.headers.value('x-aether-subscribe-token');
        seen.add((
          method: req.method,
          path: req.uri.path,
          auth: auth,
          subTok: subTok,
        ));
        if (req.uri.path.endsWith('/subscribe/token')) {
          await req.drain<void>();
          if (auth == 'Bearer stale-fl-tok') {
            req.response.statusCode = HttpStatus.unauthorized;
            await req.response.close();
            return;
          }
          if (auth == 'Bearer fresh-fl-tok') {
            req.response.statusCode = HttpStatus.ok;
            req.response.headers.contentType = ContentType.json;
            req.response.write(
              '{"token":"opaque-fl-sub-1","expires_in_secs":60}',
            );
            await req.response.close();
            return;
          }
          req.response.statusCode = HttpStatus.unauthorized;
          await req.response.close();
          return;
        }
        req.response.statusCode = HttpStatus.ok;
        req.response.headers.set(
          HttpHeaders.contentTypeHeader,
          'text/event-stream',
        );
        req.response.write('event: connected\ndata: {"ok":true}\n\n');
        await req.response.flush();
        await req.response.close();
      });

      final baseUri = Uri.parse('http://127.0.0.1:${server.port}');
      final controller = RuntimeController(isTrustedRoute: true);
      addTearDown(controller.dispose);
      final client = NetworkClient(
        baseUri: baseUri,
        stateStore: controller.stateStore,
      );
      addTearDown(client.dispose);
      controller.attachClient(client);

      final provider = _TestSseCredentialProvider();
      final authManager = AuthManager(
        stateStore: controller.stateStore,
        policy: AuthPolicy.fromAppConfig(const <String, Object?>{
          'auth': <String, Object?>{'mode': 'bearer'},
        }),
        credentialProvider: provider,
      );
      addTearDown(authManager.dispose);
      controller.authManager = authManager;

      await client.connectDevReload(channels: const <String>['news']);
      await waitFor(
        () => seen.any(
          (e) => e.method == 'GET' && e.path == '/_aether/api/v1/subscribe',
        ),
      );
      await client.disconnectDevReload();

      expect(provider.refreshes, 1);
      expect(seen.length, 3);
      expect(seen[0].method, 'POST');
      expect(seen[0].path, '/_aether/api/v1/subscribe/token');
      expect(seen[0].auth, 'Bearer stale-fl-tok');
      expect(seen[1].method, 'POST');
      expect(seen[1].path, '/_aether/api/v1/subscribe/token');
      expect(seen[1].auth, 'Bearer fresh-fl-tok');
      expect(seen[2].method, 'GET');
      expect(seen[2].path, '/_aether/api/v1/subscribe');
      expect(seen[2].subTok, 'opaque-fl-sub-1');
      expect(seen[2].auth, isNull);

      // Untrusted route must skip /subscribe/token and send no subscribe token.
      seen.clear();
      controller.stateStore.isRouteTrusted = false;
      await client.connectDevReload(channels: const <String>['public']);
      await waitFor(() => seen.isNotEmpty);
      await client.disconnectDevReload();
      expect(seen, hasLength(1));
      expect(seen.single.method, 'GET');
      expect(seen.single.path, '/_aether/api/v1/subscribe');
      expect(seen.single.subTok, isNull);
      expect(seen.single.auth, isNull);
    });
  });

  test('SetMetadata sets the screen title from a trusted route only', () async {
    final controller = RuntimeController();
    addTearDown(controller.dispose);
    ClientCommand setTitle(String title) => ClientCommand(
      commandType: 15,
      payloadTag: 16,
      payload: SetMetadataCommandPayload(title: title),
      once: false,
    );

    controller.stateStore.isRouteTrusted = true;
    await controller.actionDispatcher.dispatchCommand(setTitle('Checkout'));
    expect(controller.title, 'Checkout');

    // An untrusted route keeps its own `sys.screen_title` and leaves the
    // host's title alone.
    controller.stateStore.isRouteTrusted = false;
    await controller.actionDispatcher.dispatchCommand(setTitle('Spoofed'));
    expect(controller.stateStore.getString('sys.screen_title'), 'Spoofed');
    expect(controller.title, 'Checkout');
  });

  test('untrusted loadScriptModule and action scripts isolate by route path instead of sandbox', () async {
    final ctrlA = RuntimeController(isTrustedRoute: false);
    addTearDown(ctrlA.dispose);
    ctrlA.actionDispatcher.currentRoutePath = '/untrusted/a';
    await ctrlA.actionDispatcher.loadScriptModule(
      "globalThis.__flutterRouteA = 'secretA'; "
      'function getRouteA() { return globalThis.__flutterRouteA; }',
      isTrusted: false,
    );

    ClientAction scriptAction(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );

    final ctrlB = RuntimeController(isTrustedRoute: false);
    addTearDown(ctrlB.dispose);
    ctrlB.actionDispatcher.currentRoutePath = '/untrusted/b';
    await ctrlB.actionDispatcher.dispatchAction(
      scriptAction(
        "Aether.write('sandbox.bSawA', typeof globalThis.__flutterRouteA);",
      ),
    );
    expect(ctrlB.stateStore.getString('sandbox.bSawA'), 'undefined');

    await ctrlA.actionDispatcher.dispatchAction(
      scriptAction("Aether.write('sandbox.aSawA', getRouteA());"),
    );
    expect(ctrlA.stateStore.getString('sandbox.aSawA'), 'secretA');
  });

  test('Aether.host async replies, StateDelta, and trust', () async {
    ClientAction scriptAction(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );

    final ctrl = RuntimeController(isTrustedRoute: true);
    addTearDown(ctrl.dispose);
    addTearDown(HostFunctionRegistry.clear);

    HostFunctionRegistry.register('test.sync', (_, args, _, _) async {
      return FlutterDevtools.encodeStateDelta(<Object?>[
        <String, Object?>{
          'op': 'replace',
          'path': 'sync_arg',
          'value': args['v'] ?? '',
        },
      ]);
    });
    ctrl.actionDispatcher.registerAsyncHostFunction('test.async', (
      _,
      args,
      _,
      _,
    ) async {
      final delta = FlutterDevtools.encodeStateDelta(<Object?>[
        <String, Object?>{
          'op': 'replace',
          'path': 'delta_key',
          'value': 'from_delta',
        },
      ]);
      return HostFunctionReply(
        resultJson: '{"seen":"${args['flag']}:${args['n']}"}',
        stateDelta: delta,
      );
    });
    HostFunctionRegistry.registerAsync(
      'test.public',
      (_, _, _, _) async => const HostFunctionReply(resultJson: '"pub"'),
      allowUntrusted: true,
    );
    HostFunctionRegistry.registerAsync(
      'test.fail',
      (_, _, _, _) async => throw StateError('host boom'),
    );
    HostFunctionRegistry.registerAsync(
      'test.huge',
      (_, _, _, _) async => HostFunctionReply(
        resultJson: '"${'a' * (256 * 1024)}"',
        stateDelta: FlutterDevtools.encodeStateDelta(<Object?>[
          <String, Object?>{
            'op': 'replace',
            'path': 'huge_delta',
            'value': 'must_not_apply',
          },
        ]),
      ),
    );

    Future<void> waitUntil(bool Function() done) async {
      for (var i = 0; i < 200; i++) {
        if (done()) {
          return;
        }
        await Future<void>.delayed(const Duration(milliseconds: 2));
      }
      expect(done(), isTrue);
    }

    final gate = Completer<void>();
    ctrl.actionDispatcher.registerAsyncHostFunction('test.gate', (
      _,
      _,
      _,
      _,
    ) async {
      await gate.future;
      return const HostFunctionReply(resultJson: '"unblocked"');
    });
    ctrl.actionDispatcher.registerAsyncHostFunction('test.release', (
      _,
      _,
      _,
      _,
    ) async {
      if (!gate.isCompleted) {
        gate.complete();
      }
      return const HostFunctionReply(resultJson: '"released"');
    });

    await ctrl.actionDispatcher.dispatchAction(
      scriptAction('''
        Aether.host('test.sync', { v: 'ok' }).then(function(r) {
          Aether.write('sync_res', String(r));
        });
        Aether.host('test.async', { flag: true, n: 7 }).then(function(r) {
          Aether.write('async_res', r.seen + '|' + Aether.read('delta_key'));
        });
        Aether.host('test.missing').then(function(r) {
          Aether.write('missing_res', String(r));
        });
        Aether.host('test.fail').catch(function(e) {
          Aether.write('fail_res', e.message);
        });
        Aether.host('test.huge').catch(function(e) {
          Aether.write('huge_res', e.message);
        });
        Aether.host('test.gate').then(function(r) {
          Aether.write('gate_res', String(r));
        });
        Aether.host('test.release').then(function(r) {
          Aether.write('release_res', String(r));
        });
      '''),
    );
    await waitUntil(
      () =>
          ctrl.stateStore.getString('sync_res') != null &&
          ctrl.stateStore.getString('async_res') != null &&
          ctrl.stateStore.getString('missing_res') != null &&
          ctrl.stateStore.getString('fail_res') != null &&
          ctrl.stateStore.getString('huge_res') != null &&
          ctrl.stateStore.getString('gate_res') != null &&
          ctrl.stateStore.getString('release_res') != null,
    );

    expect(ctrl.stateStore.getString('sync_arg'), 'ok');
    expect(ctrl.stateStore.getString('sync_res'), 'undefined');
    expect(ctrl.stateStore.getString('async_res'), 'true:7|from_delta');
    expect(ctrl.stateStore.getString('missing_res'), 'undefined');
    expect(ctrl.stateStore.getString('fail_res'), contains('host boom'));
    expect(ctrl.stateStore.getString('huge_res'), contains('maximum size'));
    expect(ctrl.stateStore.getString('huge_delta'), isNull);
    expect(ctrl.stateStore.getString('gate_res'), 'unblocked');
    expect(ctrl.stateStore.getString('release_res'), 'released');

    // Declarative INVOKE_HOST_FUNCTION also executes registerAsync handlers.
    ctrl.stateStore.setString('delta_key', 'before');
    await ctrl.actionDispatcher.dispatchCommand(
      ClientCommand(
        commandType: 20,
        payloadTag: 20,
        payload: InvokeHostFunctionCommandPayload(
          functionId: 'test.async',
          instanceId: '',
          args: const <String, ClientExpr>{},
          payload: Uint8List(0),
          payloadType: '',
          passEvent: false,
        ),
        once: false,
      ),
    );
    expect(ctrl.stateStore.getString('delta_key'), 'from_delta');

    // Untrusted route: allowUntrusted=false rejects with SecurityError;
    // allowUntrusted=true succeeds.
    final untrusted = RuntimeController(isTrustedRoute: false);
    addTearDown(untrusted.dispose);
    untrusted.actionDispatcher.currentRoutePath = '/untrusted/host';
    await untrusted.actionDispatcher.dispatchAction(
      scriptAction('''
        Aether.host('test.sync').catch(function(e) {
          Aether.write('sandbox.u_denied', e.name);
        });
        Aether.host('test.public').then(function(r) {
          Aether.write('sandbox.u_pub', String(r));
        });
        Aether.host('aether.reserved').catch(function(e) {
          Aether.write('sandbox.u_res', e.name);
        });
      '''),
    );
    await waitUntil(
      () =>
          untrusted.stateStore.getString('sandbox.u_denied') != null &&
          untrusted.stateStore.getString('sandbox.u_pub') != null &&
          untrusted.stateStore.getString('sandbox.u_res') != null,
    );
    expect(untrusted.stateStore.getString('sandbox.u_denied'), 'SecurityError');
    expect(untrusted.stateStore.getString('sandbox.u_pub'), 'pub');
    expect(untrusted.stateStore.getString('sandbox.u_res'), 'SecurityError');

    // copyHostFunctionsTo must not leak allowUntrusted when overwriting.
    final parent = RuntimeController(isTrustedRoute: true);
    final child = RuntimeController(isTrustedRoute: true);
    addTearDown(parent.dispose);
    addTearDown(child.dispose);
    child.actionDispatcher.registerHostFunction(
      'test.overwriteSync',
      (_, _, _, _) async => null,
      allowUntrusted: true,
    );
    child.actionDispatcher.registerAsyncHostFunction(
      'test.overwriteAsync',
      (_, _, _, _) async => null,
      allowUntrusted: true,
    );
    parent.actionDispatcher.registerHostFunction(
      'test.overwriteSync',
      (_, _, _, _) async => null,
    );
    parent.actionDispatcher.registerAsyncHostFunction(
      'test.overwriteAsync',
      (_, _, _, _) async => null,
    );
    parent.actionDispatcher.copyHostFunctionsTo(child.actionDispatcher);
    expect(
      child.actionDispatcher.hasHostFunction(
        'test.overwriteSync',
        isTrusted: false,
      ),
      isFalse,
    );
    expect(
      child.actionDispatcher.hasHostFunction(
        'test.overwriteAsync',
        isTrusted: false,
      ),
      isFalse,
    );
  });

  test('fetch hardening: headers, maxBytes, abort, loopback policy', () async {
    final previousHttpOverrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() {
      HttpOverrides.global = previousHttpOverrides;
    });

    Future<void> waitUntil(
      bool Function() done, {
      String Function()? describe,
    }) async {
      for (var i = 0; i < 200; i++) {
        if (done()) {
          return;
        }
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(done(), isTrue, reason: describe?.call());
    }

    ClientAction scriptAction(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );

    final slowRelease = Completer<void>();
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() async {
      if (!slowRelease.isCompleted) {
        slowRelease.complete();
      }
      await server.close(force: true);
    });
    server.listen((req) async {
      final path = req.uri.path;
      if (path == '/ok') {
        req.response.headers.set('Content-Type', 'application/json');
        req.response.headers.set('Set-Cookie', 'sid=secret');
        req.response.headers.set('Set-Cookie2', 'sid2=secret');
        req.response.write('{"ok":true}');
        await req.response.close();
      } else if (path == '/big-cl') {
        final data = utf8.encode('x' * 100);
        req.response.contentLength = data.length;
        req.response.add(data);
        await req.response.close();
      } else if (path == '/big-chunked') {
        req.response.headers.chunkedTransferEncoding = true;
        req.response.write('x' * 100);
        await req.response.close();
      } else if (path == '/slow') {
        await slowRelease.future;
        req.response.write('late');
        await req.response.close();
      } else if (path == '/trickle') {
        req.response.headers.chunkedTransferEncoding = true;
        for (var i = 0; i < 20; i++) {
          if (slowRelease.isCompleted) {
            break;
          }
          try {
            req.response.write('a');
            await req.response.flush();
          } catch (_) {
            break;
          }
          await Future<void>.delayed(const Duration(milliseconds: 25));
        }
        try {
          await req.response.close();
        } catch (_) {}
      } else if (path == '/many-hdrs') {
        for (var i = 0; i <= 128; i++) {
          req.response.headers.set('x-h-$i', '1');
        }
        req.response.write('ok');
        await req.response.close();
      } else {
        req.response.statusCode = 404;
        await req.response.close();
      }
    });
    final base = 'http://127.0.0.1:${server.port}';

    // Release mode with allowLoopbackHttp=false denies http://127.0.0.1.
    final deniedCtrl = RuntimeController(isTrustedRoute: true);
    addTearDown(deniedCtrl.dispose);
    deniedCtrl.actionDispatcher.allowPlainHttpForTesting = false;
    await deniedCtrl.actionDispatcher.dispatchAction(
      scriptAction('''
        fetch('$base/ok').catch(function(e) {
          Aether.write('denied', e.name);
        });
      '''),
    );
    await waitUntil(
      () => deniedCtrl.stateStore.getString('denied') != null,
      describe: () => 'denied=${deniedCtrl.stateStore.getString('denied')}',
    );
    expect(deniedCtrl.stateStore.getString('denied'), 'SecurityError');

    // Release mode with allowLoopbackHttp=true on trusted route allows 127.0.0.1,
    // still denies 192.168.1.1 and 169.254.169.254.
    final ctrl = RuntimeController(isTrustedRoute: true);
    addTearDown(ctrl.dispose);
    ctrl.actionDispatcher.allowPlainHttpForTesting = false;
    ctrl.actionDispatcher.allowLoopbackHttp = true;
    await ctrl.actionDispatcher.dispatchAction(
      scriptAction('''
        fetch('$base/ok', { maxBytes: 64, cache: 'no-store' }).then(function(r) {
          Aether.write('ok_hdr', r.headers.get('content-type') + '|' + String(r.headers.get('set-cookie')) + '|' + String(r.headers.get('set-cookie2')));
          return r.text();
        }).then(function(t) {
          Aether.write('ok_body', t);
        });
        fetch('$base/big-cl', { maxBytes: 16 }).catch(function(e) {
          Aether.write('big_cl', e.message);
        });
        fetch('$base/big-chunked', { maxBytes: 16 }).catch(function(e) {
          Aether.write('big_ch', e.message);
        });
        fetch('http://192.168.1.1/x').catch(function(e) {
          Aether.write('lan', e.name);
        });
        fetch('http://169.254.169.254/latest').catch(function(e) {
          Aether.write('meta', e.name);
        });
        fetch('$base/slow', { timeoutMs: 80 }).catch(function(e) {
          Aether.write('to', e.name);
        });
        fetch('$base/trickle', { timeoutMs: 90 }).catch(function(e) {
          Aether.write('tr', e.name);
        });
        fetch('$base/many-hdrs').catch(function(e) {
          Aether.write('mh', e.message);
        });
        const ac = new AbortController();
        fetch('$base/slow', { signal: ac.signal }).catch(function(e) {
          Aether.write('ab', e.name);
        });
        ac.abort();
      '''),
    );
    await waitUntil(
      () =>
          ctrl.stateStore.getString('ok_body') != null &&
          ctrl.stateStore.getString('big_cl') != null &&
          ctrl.stateStore.getString('big_ch') != null &&
          ctrl.stateStore.getString('lan') != null &&
          ctrl.stateStore.getString('meta') != null &&
          ctrl.stateStore.getString('to') != null &&
          ctrl.stateStore.getString('tr') != null &&
          ctrl.stateStore.getString('mh') != null &&
          ctrl.stateStore.getString('ab') != null,
      describe: () =>
          'ok_hdr=${ctrl.stateStore.getString('ok_hdr')} '
          'ok_body=${ctrl.stateStore.getString('ok_body')} '
          'big_cl=${ctrl.stateStore.getString('big_cl')} '
          'big_ch=${ctrl.stateStore.getString('big_ch')} '
          'lan=${ctrl.stateStore.getString('lan')} '
          'meta=${ctrl.stateStore.getString('meta')} '
          'to=${ctrl.stateStore.getString('to')} '
          'tr=${ctrl.stateStore.getString('tr')} '
          'mh=${ctrl.stateStore.getString('mh')} '
          'ab=${ctrl.stateStore.getString('ab')}',
    );
    expect(ctrl.stateStore.getString('ok_hdr'), 'application/json|null|null');
    expect(ctrl.stateStore.getString('ok_body'), '{"ok":true}');
    expect(ctrl.stateStore.getString('big_cl'), contains('maxBytes'));
    expect(ctrl.stateStore.getString('big_ch'), contains('maxBytes'));
    expect(ctrl.stateStore.getString('lan'), 'SecurityError');
    expect(ctrl.stateStore.getString('meta'), 'SecurityError');
    expect(ctrl.stateStore.getString('to'), 'TimeoutError');
    expect(ctrl.stateStore.getString('tr'), 'TimeoutError');
    expect(
      ctrl.stateStore.getString('mh'),
      contains('Response headers exceed'),
    );
    expect(ctrl.stateStore.getString('ab'), 'AbortError');
    expect(ActionDispatcher.isStrictLoopbackHost('[127.0.0.1]'), isFalse);
    expect(ActionDispatcher.isStrictLoopbackHost('[::1'), isFalse);
    expect(ActionDispatcher.isStrictLoopbackHost('[::1]'), isTrue);
    expect(ctrl.actionDispatcher.activeFetchCount, 0);

    // Untrusted route denies http://127.0.0.1 even when allowLoopbackHttp=true.
    final untrusted = RuntimeController(isTrustedRoute: false);
    addTearDown(untrusted.dispose);
    untrusted.actionDispatcher.currentRoutePath = '/untrusted/fetch';
    untrusted.actionDispatcher.allowPlainHttpForTesting = false;
    untrusted.actionDispatcher.allowLoopbackHttp = true;
    untrusted.actionDispatcher.allowedRpcs = <RpcAllowPattern>[
      RpcAllowPattern.tryParse('http.fetch')!,
      RpcAllowPattern.tryParse('$base/*')!,
    ];
    await untrusted.actionDispatcher.dispatchAction(
      scriptAction('''
        fetch('$base/ok').then(function(r) {
          Aether.write('sandbox.u_ok', String(r.status));
        }).catch(function(e) {
          Aether.write('sandbox.u_err', e.name);
        });
      '''),
    );
    await waitUntil(
      () => untrusted.stateStore.getString('sandbox.u_err') != null,
      describe: () =>
          'u_err=${untrusted.stateStore.getString('sandbox.u_err')} '
          'u_ok=${untrusted.stateStore.getString('sandbox.u_ok')}',
    );
    expect(untrusted.stateStore.getString('sandbox.u_err'), 'SecurityError');
    expect(untrusted.stateStore.getString('sandbox.u_ok'), isNull);

    // Disposing the controller cancels any still-in-flight script fetches.
    final disposable = RuntimeController(isTrustedRoute: true);
    disposable.actionDispatcher.allowPlainHttpForTesting = false;
    disposable.actionDispatcher.allowLoopbackHttp = true;
    await disposable.actionDispatcher.dispatchAction(
      scriptAction("fetch('$base/slow');"),
    );
    await waitUntil(
      () => disposable.actionDispatcher.activeFetchCount == 1,
      describe: () => 'active=${disposable.actionDispatcher.activeFetchCount}',
    );
    disposable.dispose();
    expect(disposable.actionDispatcher.activeFetchCount, 0);
  });

  test('Aether.subscribe explicit endpoint verbatim, reconnect: false, loopback', () async {
    final previousHttpOverrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() {
      HttpOverrides.global = previousHttpOverrides;
    });

    final seenUris = <String>[];
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    server.listen((req) async {
      seenUris.add(req.uri.toString());
      req.response.headers.set('content-type', 'text/event-stream');
      req.response.write(
        'event: step\ndata: {"pct":50}\n\n'
        'event: done\ndata: ok\n\n'
        'event: message\ndata: {"dynamic_state":{"injected":"bad"}}\n\n',
      );
      await req.response.close();
    });
    final endpoint = 'http://127.0.0.1:${server.port}/jobs/9/events?k=v';

    ClientAction scriptAction(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );

    Future<void> waitUntil(
      bool Function() done, {
      String Function()? why,
    }) async {
      for (var i = 0; i < 200; i++) {
        if (done()) return;
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(done(), isTrue, reason: why?.call());
    }

    // Denied by default in release mode without allowLoopbackHttp.
    final denied = RuntimeController(isTrustedRoute: true);
    addTearDown(denied.dispose);
    denied.actionDispatcher.allowPlainHttpForTesting = false;
    await denied.actionDispatcher.dispatchAction(
      scriptAction('''
        Aether.subscribe({
          endpoint: '$endpoint',
          reconnect: false,
          onError: function(e) { Aether.write('err', e.name); }
        });
      '''),
    );
    await waitUntil(() => denied.stateStore.getString('err') != null);
    expect(denied.stateStore.getString('err'), 'SecurityError');
    expect(seenUris, isEmpty);

    // Allowed with allowLoopbackHttp=true: verbatim URL, all named events, no reconnect.
    final ctrl = RuntimeController(isTrustedRoute: true);
    addTearDown(ctrl.dispose);
    ctrl.actionDispatcher.allowPlainHttpForTesting = false;
    ctrl.actionDispatcher.allowLoopbackHttp = true;
    await ctrl.actionDispatcher.dispatchAction(
      scriptAction('''
        globalThis.__evs = [];
        Aether.subscribe({
          endpoint: '$endpoint',
          reconnect: false,
          onEvent: function(ev) {
            globalThis.__evs.push(ev.event + ':' + ev.data);
            Aether.write('evs', globalThis.__evs.join('|'));
          },
          onClose: function() { Aether.write('closed', 'yes'); }
        });
      '''),
    );
    await waitUntil(
      () => ctrl.stateStore.getString('closed') == 'yes',
      why: () =>
          'evs=${ctrl.stateStore.getString('evs')} closed=${ctrl.stateStore.getString('closed')}',
    );
    await Future<void>.delayed(const Duration(milliseconds: 60));
    expect(seenUris, <String>['/jobs/9/events?k=v']);
    expect(
      ctrl.stateStore.getString('evs'),
      'step:{"pct":50}|done:ok|message:{"dynamic_state":{"injected":"bad"}}',
    );
    expect(ctrl.stateStore.getString('injected'), isNull);
    expect(ctrl.actionDispatcher.activeSseSubscriptionCount, 0);
  });

  test('host events reach the screen script and no one else', () async {
    ClientAction script(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );
    final ctrl = RuntimeController(isTrustedRoute: true);
    addTearDown(ctrl.dispose);
    Future<void> awaitLog(String expected) async {
      for (var i = 0; i < 400; i++) {
        if (ctrl.stateStore.getString('log') == expected) return;
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(ctrl.stateStore.getString('log'), expected);
    }

    // Two arrive before the script listens, as at a cold start.
    expect(ctrl.emitHostEvent('open', <String, String>{'uri': 'a'}), isTrue);
    expect(ctrl.emitHostEvent('open', <String, String>{'uri': 'b'}), isTrue);
    expect(ctrl.emitHostEvent(''), isFalse);
    expect(ctrl.emitHostEvent('open', 'x' * (256 * 1024)), isFalse);
    await ctrl.actionDispatcher.dispatchAction(
      script('''
        globalThis.log = [];
        Aether.onHostEvent('open', function(e) {
          log.push(e.uri); Aether.write('log', log.join(','));
        });
      '''),
    );
    await awaitLog('a,b');
    expect(ctrl.emitHostEvent('open', <String, String>{'uri': 'c'}), isTrue);
    await awaitLog('a,b,c');

    // A handler's own calls go out in the order of its events.
    final opened = <Object?>[];
    HostFunctionRegistry.register('test.opened', (_, args, _, _) async {
      opened.add(args['uri']);
      return null;
    });
    addTearDown(() => HostFunctionRegistry.unregister('test.opened'));
    for (final uri in <String>['1', '2', '3']) {
      ctrl.emitHostEvent('call', <String, String>{'uri': uri});
    }
    await ctrl.actionDispatcher.dispatchAction(
      script(
        "Aether.onHostEvent('call', function(e) { Aether.host('test.opened', e); });",
      ),
    );
    for (var i = 0; i < 400 && opened.length < 3; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(opened, <String>['1', '2', '3']);

    // A session of another origin gets none, held ones included.
    ctrl.emitHostEvent('late', 'secret');
    ctrl.secureStorageNamespace = 'https://other.example';
    expect(ctrl.emitHostEvent('open', <String, String>{'uri': 'd'}), isFalse);
    await ctrl.actionDispatcher.dispatchAction(
      script(
        "Aether.onHostEvent('late', function(e) { Aether.write('late', e); });",
      ),
    );
    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(ctrl.stateStore.getString('late'), isNull);
  });

  test('Aether.router same-route location stack and replace parity', () async {
    ClientAction makeScript(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );
    Future<void> pollUntil(
      bool Function() done, {
      String Function()? why,
    }) async {
      for (var i = 0; i < 200; i++) {
        if (done()) return;
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(done(), isTrue, reason: why?.call());
    }

    final titles = <String>[];
    final ctrl = RuntimeController(isTrustedRoute: true);
    addTearDown(ctrl.dispose);
    ctrl.addListener(() {
      if (ctrl.title.isNotEmpty) {
        titles.add(ctrl.title);
      }
    });
    ctrl.actionDispatcher.currentRoutePath = '/viewer?keep=1&drop=2#init';
    ctrl.actionDispatcher.initialRouteTitle = 'InitTitle';

    await ctrl.actionDispatcher.dispatchAction(
      makeScript('''
        const init = Aether.router.location();
        Aether.write('loc_init', init.pathname + '|' + init.search + '|' + init.hash);
        globalThis.__pops = [];
        Aether.router.onLocationChange(function(loc, info) {
          if (info.source === 'pop') {
            globalThis.__pops.push(loc.search + loc.hash + ':' + JSON.stringify(loc.state));
            Aether.write('loc_pops', globalThis.__pops.join('|'));
          }
        });
        Aether.router.pushLocation({ query: { drop: null, model: 'a.glb' }, hash: 's=1', state: { navId: 1 }, title: 'Model A' });
        Aether.router.pushLocation({ state: { navId: 1 } });
        Aether.router.replaceLocation({ hash: '' });
        Aether.router.pushLocation({ state: { navId: 2 }, title: 'Model B' });
      '''),
    );

    expect(
      ctrl.stateStore.getString('loc_init'),
      '/viewer|?keep=1&drop=2|#init',
    );
    expect(ctrl.actionDispatcher.locationStackDepth, 3);
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    expect(titles, containsAll(<String>['Model A', 'Model B']));

    expect(ctrl.actionDispatcher.popLocation(), isTrue);
    expect(ctrl.actionDispatcher.popLocation(), isTrue);
    expect(ctrl.actionDispatcher.canPopLocation.value, isFalse);
    expect(ctrl.actionDispatcher.popLocation(), isFalse);

    await pollUntil(
      () => (ctrl.stateStore.getString('loc_pops') ?? '').contains('null'),
      why: () => 'loc_pops=${ctrl.stateStore.getString('loc_pops')}',
    );
    expect(
      ctrl.stateStore.getString('loc_pops'),
      '?keep=1&model=a.glb:{"navId":1}|?keep=1&drop=2#init:null',
    );

    // clearLocationStack resets depth and canPopLocation, and bumps epoch so Boa re-seeds.
    await ctrl.actionDispatcher.dispatchAction(
      makeScript("Aether.router.pushLocation({ hash: '#x' });"),
    );
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    ctrl.actionDispatcher.clearLocationStack();
    expect(ctrl.actionDispatcher.canPopLocation.value, isFalse);
    expect(ctrl.actionDispatcher.locationStackDepth, 0);
    await ctrl.actionDispatcher.dispatchAction(
      makeScript("Aether.write('re_hash', Aether.router.location().hash);"),
    );
    expect(ctrl.stateStore.getString('re_hash'), '#init');

    // Untitled intermediate push restores prior trusted title on pop; untrusted push cannot spoof title.
    titles.clear();
    await ctrl.actionDispatcher.dispatchAction(
      makeScript('''
        Aether.router.pushLocation({ hash: '#u1' });
        Aether.router.pushLocation({ hash: '#b1', title: 'B1' });
      '''),
    );
    expect(titles.last, 'B1');
    expect(ctrl.actionDispatcher.popLocation(), isTrue);
    expect(ctrl.title, 'InitTitle');
    ctrl.stateStore.isRouteTrusted = false;
    await ctrl.actionDispatcher.dispatchAction(
      makeScript(
        "Aether.router.pushLocation({ hash: '#spoof', title: 'Spoof' });",
      ),
    );
    expect(titles.contains('Spoof'), isFalse);
    // Flip back to trusted, push T3, pop back to #spoof — Spoof must NOT be restored.
    ctrl.stateStore.isRouteTrusted = true;
    await ctrl.actionDispatcher.dispatchAction(
      makeScript("Aether.router.pushLocation({ hash: '#t3', title: 'T3' });"),
    );
    expect(ctrl.actionDispatcher.popLocation(), isTrue);
    expect(ctrl.title, isNot('Spoof'));
    expect(titles.contains('Spoof'), isFalse);

    // Multi-step historyDelta == -2 pops both location entries cleanly.
    final repCtrl = RuntimeController(isTrustedRoute: true);
    addTearDown(repCtrl.dispose);
    await repCtrl.actionDispatcher.dispatchAction(
      makeScript(
        "Aether.router.pushLocation({ hash: '#a' }); Aether.router.pushLocation({ hash: '#b' });",
      ),
    );
    expect(repCtrl.actionDispatcher.locationStackDepth, 3);
    await repCtrl.actionDispatcher.dispatchCommands(
      const <ClientCommand>[
        ClientCommand(
          commandType: 3,
          payloadTag: 3,
          payload: NavigateCommandPayload(
            screenId: '',
            replace: false,
            historyDelta: -2,
            prefetchStrategy: 0,
            transition: 0,
          ),
          once: false,
        ),
      ],
      rowScope: Uint8List(0),
      isTrusted: true,
      depth: 0,
    );
    expect(repCtrl.actionDispatcher.locationStackDepth, 1);
    expect(repCtrl.actionDispatcher.canPopLocation.value, isFalse);
  });

  test('in-page route switch clears location stack and reseeds', () async {
    ClientAction makeScript(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );
    Future<void> pollUntil(
      bool Function() done, {
      String Function()? why,
    }) async {
      for (var i = 0; i < 200; i++) {
        if (done()) return;
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(done(), isTrue, reason: why?.call());
    }

    final ctrl = RuntimeController(isTrustedRoute: true);
    addTearDown(ctrl.dispose);
    ctrl.actionDispatcher.currentRoutePath = '/inbox?tab=starred';
    for (final r in const <String>[
      'inbox',
      '/inbox',
      'settings',
      '/settings',
    ]) {
      ctrl.stateStore.setString('_aether_known_routes.$r', 'true');
    }

    Future<void> nav(String dest, {ActionDispatcher? dispatcher}) =>
        (dispatcher ?? ctrl.actionDispatcher).dispatchCommands(
          <ClientCommand>[
            ClientCommand(
              commandType: 3,
              payloadTag: 3,
              payload: NavigateCommandPayload(
                screenId: dest,
                replace: false,
                historyDelta: 0,
                prefetchStrategy: 0,
                transition: 0,
              ),
              once: false,
            ),
          ],
          rowScope: Uint8List(0),
          isTrusted: true,
          depth: 0,
        );

    // 1. Push on deep-linked host route, then initial "" -> "/inbox" preserves query & stack.
    await ctrl.actionDispatcher.dispatchAction(
      makeScript("Aether.router.pushLocation({ query: { thread: '1' } });"),
    );
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    expect(ctrl.actionDispatcher.locationStackDepth, 2);
    await nav('/inbox');
    expect(ctrl.stateStore.getString('sys.active_route'), '/inbox');
    expect(
      ctrl.stateStore.getString('_aether_loc_route'),
      '/inbox?tab=starred',
    );
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);

    // 2. Same-route navigation "/inbox" -> "/inbox" is a no-op.
    await nav('/inbox');
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    expect(ctrl.actionDispatcher.locationStackDepth, 2);

    // 3. In-page switch "/inbox" -> "/settings" clears stack & reseeds away from host deep link.
    final epochBefore = ctrl.stateStore.getString('_aether_loc_epoch');
    await nav('/settings');
    expect(ctrl.stateStore.getString('sys.active_route'), '/settings');
    expect(ctrl.stateStore.getString('_aether_loc_route'), '/settings');
    expect(ctrl.stateStore.getString('_aether_loc_epoch'), isNot(epochBefore));
    expect(ctrl.actionDispatcher.canPopLocation.value, isFalse);
    expect(ctrl.actionDispatcher.locationStackDepth, 0);
    expect(ctrl.actionDispatcher.popLocation(), isFalse);

    // 4. A -> B -> A without running Boa on B still resets Boa's cached location on A;
    //    register an onLocationChange listener on A to ensure it does not fire on B.
    await nav('/inbox');
    await ctrl.actionDispatcher.dispatchAction(
      makeScript(
        "Aether.write('loc_a', Aether.router.location().pathname + Aether.router.location().search);"
        "Aether.router.onLocationChange(function(loc, info) { if (loc.pathname === '/settings' || info.source === 'pop') Aether.write('stale_cb', loc.pathname + ':' + info.source); });",
      ),
    );
    expect(ctrl.stateStore.getString('loc_a'), '/inbox');

    // 5. Switch to "/settings" and pushLocation seeds from "/settings" (not "/inbox?tab=starred").
    await nav('/settings');
    await ctrl.actionDispatcher.dispatchAction(
      makeScript('''
        Aether.router.onLocationChange(function(loc, info) {
          if (info.source === 'pop') {
            Aether.write('loc_b_pop', loc.pathname + loc.search);
          }
        });
        Aether.router.pushLocation({ query: { section: 'privacy' } });
        const cur = Aether.router.location();
        Aether.write('loc_b', cur.pathname + cur.search);
      '''),
    );
    expect(ctrl.stateStore.getString('loc_b'), '/settings?section=privacy');
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    expect(ctrl.actionDispatcher.popLocation(), isTrue);
    await pollUntil(
      () => ctrl.stateStore.getString('loc_b_pop') != null,
      why: () => 'loc_b_pop=${ctrl.stateStore.getString('loc_b_pop')}',
    );
    expect(ctrl.stateStore.getString('loc_b_pop'), '/settings');
    expect(ctrl.stateStore.getString('stale_cb'), isNull);

    // 6. Child LAZY_VIEW sub-viewport loadLayoutBytes does not clobber _aether_loc_route or
    //    _aether_loc_epoch, and in-page switches synchronize shared-store child/root stacks
    //    without an extra epoch bump.
    await ctrl.actionDispatcher.dispatchAction(
      makeScript("Aether.router.pushLocation({ hash: '#sub' });"),
    );
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    final epochBeforeSub = ctrl.stateStore.getString('_aether_loc_epoch');
    final sub = ctrl.createSubViewportController();
    addTearDown(sub.dispose);
    expect(ctrl.stateStore.getString('_aether_loc_route'), '/settings');
    final lazyBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
      'screen_id': 'lazy_fragment',
      'root': <String, Object?>{'id': 'lazy_root', 'type': 'STACK'},
    });
    sub.loadLayoutBytes(lazyBytes);
    expect(ctrl.stateStore.getString('_aether_loc_route'), '/settings');
    expect(ctrl.stateStore.getString('_aether_loc_epoch'), epochBeforeSub);
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    sub.loadLayoutBytes(lazyBytes, routePath: '/lazy/fragment');
    expect(ctrl.stateStore.getString('_aether_loc_route'), '/settings');
    expect(ctrl.stateStore.getString('_aether_loc_epoch'), epochBeforeSub);
    expect(ctrl.actionDispatcher.canPopLocation.value, isTrue);
    // Switching in-page from sub clears root's stack (and bumps epoch once).
    final epochBeforeSubNav = int.parse(
      ctrl.stateStore.getString('_aether_loc_epoch')!,
    );
    await nav('/inbox', dispatcher: sub.actionDispatcher);
    expect(ctrl.stateStore.getString('_aether_loc_route'), '/inbox');
    expect(ctrl.actionDispatcher.canPopLocation.value, isFalse);
    expect(
      int.parse(ctrl.stateStore.getString('_aether_loc_epoch')!),
      epochBeforeSubNav + 1,
    );
    // Switching in-page from root clears a child sub-viewport's local stack with 1 epoch bump.
    await sub.actionDispatcher.dispatchAction(
      makeScript("Aether.router.pushLocation({ hash: '#child' });"),
    );
    expect(sub.actionDispatcher.canPopLocation.value, isTrue);
    final epochBeforeRootNav = int.parse(
      ctrl.stateStore.getString('_aether_loc_epoch')!,
    );
    await nav('/settings');
    expect(sub.actionDispatcher.canPopLocation.value, isFalse);
    expect(sub.actionDispatcher.locationStackDepth, 0);
    expect(
      int.parse(ctrl.stateStore.getString('_aether_loc_epoch')!),
      epochBeforeRootNav + 1,
    );
  });

  test('SecureStorageHost migrates and rebinds secrets atomically', () async {
    final adapter = InMemorySecureStorageAdapter();
    Future<bool> migrate(
      String value, {
      String key = 'api',
      List<String> hosts = const ['API.example.com', 'api.example.com'],
      String? namespace,
    }) => SecureStorageHost.migrateIfAbsent(
      adapter,
      key: key,
      value: value,
      allowedHosts: hosts,
      namespace: namespace,
    );
    Future<bool> rebind(List<String> hosts, {String key = 'api'}) =>
        SecureStorageHost.rebindAllowedHosts(
          adapter,
          key: key,
          allowedHosts: hosts,
        );

    expect(await migrate('old'), isTrue);
    expect(
      await adapter.read('h:', 'api'),
      '{"v":"old","h":["api.example.com"]}',
    );
    // A stored secret wins over a second migration, hosts included.
    expect(await migrate('new', hosts: ['evil.example.com']), isFalse);
    expect(await rebind(['[::1]', 'b.example.com']), isTrue);
    const rebound = '{"v":"old","h":["::1","b.example.com"]}';
    expect(await adapter.read('h:', 'api'), rebound);
    expect(await rebind(['b.example.com'], key: 'missing'), isFalse);
    expect(await adapter.read('h:', 'missing'), isNull);

    for (final hosts in [
      <String>[],
      ['*.example.com'],
      ['b.example.com:443'],
      ['\u212a.com'],
    ]) {
      await expectLater(rebind(hosts), throwsArgumentError);
      await expectLater(
        migrate('v', key: 'other', hosts: hosts),
        throwsArgumentError,
      );
    }
    for (final (key, value) in [
      ('bad key', 'v'),
      ('k', ''),
      ('k', 'caf\u00e9'),
      ('k', 'x' * (16 * 1024 + 1)),
    ]) {
      await expectLater(migrate(value, key: key), throwsArgumentError);
    }
    expect(await adapter.read('h:', 'api'), rebound);
    expect(await adapter.read('h:', 'other'), isNull);

    // Another app's namespace is another slot.
    expect(await migrate('scoped', namespace: 'app'), isTrue);
    expect(await adapter.read('s:3:app', 'api'), contains('scoped'));

    // The check and the write are one step: of racing migrations one wins, and
    // a failed operation does not hold up the next.
    await adapter.write('h:', 'corrupt', '{}');
    final failed = rebind(['b.example.com'], key: 'corrupt');
    final wins = await Future.wait([
      for (var n = 0; n < 8; n++) migrate('v$n', key: 'race'),
    ]);
    await expectLater(failed, throwsFormatException);
    // An entry that cannot be read is an error, never "already stored".
    await expectLater(migrate('v', key: 'corrupt'), throwsFormatException);
    expect(await adapter.read('h:', 'corrupt'), '{}');
    expect(wins.where((won) => won), hasLength(1));
  });

  test('Aether.secureStorage and secretHeaders enforce trust, host, and redirect stripping', () async {
    final previousHttpOverrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() {
      HttpOverrides.global = previousHttpOverrides;
    });

    final seenHeaders = <String, Map<String, String>>{};
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() async => server.close(force: true));
    unawaited(
      server.forEach((HttpRequest req) async {
        final hdrs = <String, String>{};
        req.headers.forEach((k, v) {
          hdrs[k.toLowerCase()] = v.join(',');
        });
        final reqHost = (req.headers.host ?? '').toLowerCase();
        seenHeaders['$reqHost:${req.uri.path}'] = hdrs;
        if (req.uri.path == '/redir') {
          req.response.statusCode = 302;
          req.response.headers.set(
            'location',
            'http://localhost:${server.port}/after',
          );
          await req.response.close();
          return;
        }
        if (req.uri.path == '/hop-a') {
          req.response.statusCode = 302;
          req.response.headers.set(
            'location',
            'http://localhost:${server.port}/hop-b',
          );
          await req.response.close();
          return;
        }
        if (req.uri.path == '/hop-b') {
          req.response.statusCode = 302;
          req.response.headers.set(
            'location',
            'http://127.0.0.1:${server.port}/hop-c',
          );
          await req.response.close();
          return;
        }
        req.response.statusCode = 200;
        req.response.write('ok');
        await req.response.close();
      }),
    );

    Future<void> waitKey(StateStore s, String key) async {
      for (var i = 0; i < 200; i++) {
        if (s.getString(key) != null) return;
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(s.getString(key), isNotNull, reason: 'timed out waiting for $key');
    }

    ClientAction runScript(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );

    // 1. Unconfigured adapter fails closed.
    final noAdapterCtrl = RuntimeController(isTrustedRoute: true);
    addTearDown(noAdapterCtrl.dispose);
    await noAdapterCtrl.actionDispatcher.dispatchAction(
      runScript(
        "Aether.secureStorage.set('k', 'v', { allowedHosts: ['127.0.0.1'] }).catch(e => Aether.write('no_ad', String(e.message)));",
      ),
    );
    await waitKey(noAdapterCtrl.stateStore, 'no_ad');
    expect(
      noAdapterCtrl.stateStore.getString('no_ad'),
      contains('secureStorageAdapter'),
    );

    // 2. Host-scoped (null namespace) round-trip with loopback HTTP allowed.
    const secret = 'sk-flutter-secret-555';
    const secret2 = 'sk-flutter-custom-999';
    final adapter = InMemorySecureStorageAdapter();
    final ctrl = RuntimeController(
      isTrustedRoute: true,
      secureStorageAdapter: adapter,
    );
    addTearDown(ctrl.dispose);
    ctrl.actionDispatcher.allowLoopbackHttp = true;

    await ctrl.actionDispatcher.dispatchAction(
      runScript('''
        Promise.all([
          Aether.secureStorage.set('api', '$secret', { allowedHosts: ['127.0.0.1'] }),
          Aether.secureStorage.set('both', '$secret2', { allowedHosts: ['127.0.0.1', 'localhost'] }),
        ]).then(() => Aether.secureStorage.has('api')).then(h => Aether.write('h1', String(h)));
      '''),
    );
    await waitKey(ctrl.stateStore, 'h1');
    expect(ctrl.stateStore.getString('h1'), 'true');

    // Literal 'host' namespace does not collide with default null ('h:') namespace,
    // and non-empty secureStorageNamespace disables loopback http for secrets.
    final literalHostCtrl = RuntimeController(
      isTrustedRoute: true,
      secureStorageAdapter: adapter,
      secureStorageNamespace: 'host',
    );
    addTearDown(literalHostCtrl.dispose);
    literalHostCtrl.actionDispatcher.allowLoopbackHttp = true;
    await literalHostCtrl.actionDispatcher.dispatchAction(
      runScript('''
        Aether.secureStorage.has('api').then(h => Aether.write('hl', String(h)));
        Aether.secureStorage.set('scoped', 's-tok', { allowedHosts: ['127.0.0.1'] })
          .then(() => fetch('http://127.0.0.1:${server.port}/ok', {
            secretHeaders: [{ headerName: 'X-Scoped', secretKey: 'scoped' }]
          }))
          .catch(e => Aether.write('sl', e.name + ':' + e.message));
      '''),
    );
    await waitKey(literalHostCtrl.stateStore, 'hl');
    await waitKey(literalHostCtrl.stateStore, 'sl');
    expect(literalHostCtrl.stateStore.getString('hl'), 'false');
    expect(
      literalHostCtrl.stateStore.getString('sl'),
      startsWith('SecurityError:'),
    );

    // Colliding script header stripped; custom header & 127.0.0.1 -> localhost stripping;
    // per-header allowedHosts + multi-hop a -> b -> c stays stripped; allowPlainHttpForTesting
    // does not permit non-loopback http; wrong host rejects without leaking secret.
    ctrl.actionDispatcher.allowPlainHttpForTesting = true;
    await ctrl.actionDispatcher.dispatchAction(
      runScript('''
          fetch('http://127.0.0.1:${server.port}/ok', {
            headers: { 'x-my-custom-secret': 'spoof', 'X-Keep': 'yes' },
            secretHeaders: [
              { headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' },
              { headerName: 'X-My-Custom-Secret', secretKey: 'api' },
              { headerName: 'X-Both', secretKey: 'both' }
            ]
          }).then(r => Aether.write('f1', String(r.status)));
          fetch('http://127.0.0.1:${server.port}/redir', {
            secretHeaders: [
              { headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' },
              { headerName: 'X-My-Custom-Secret', secretKey: 'api' },
              { headerName: 'X-Both', secretKey: 'both' }
            ]
          }).then(r => Aether.write('f2', String(r.status)));
          fetch('http://127.0.0.1:${server.port}/hop-a', {
            secretHeaders: [
              { headerName: 'X-My-Custom-Secret', secretKey: 'api' }
            ]
          }).then(r => Aether.write('f3', String(r.status)));
          fetch('https://evil.example.com/v1', {
            secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
          }).catch(e => Aether.write('f_bad', e.name + ':' + e.message));
          fetch('http://evil.example.com/v1', {
            secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
          }).catch(e => Aether.write('f_plain', e.name + ':' + e.message));
          fetch('http://127.0.0.1:${server.port}/ok', {
            secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer\\x0b' }]
          }).catch(e => Aether.write('f_ctl', e.name + ':' + e.message));
          Aether.secureStorage.set('bad_ascii', 'caf\\u00e9', { allowedHosts: ['127.0.0.1'] })
            .catch(e => Aether.write('s_ascii', e.name + ':' + e.message));
        '''),
    );
    for (final k in [
      'f1',
      'f2',
      'f3',
      'f_bad',
      'f_plain',
      'f_ctl',
      's_ascii',
    ]) {
      await waitKey(ctrl.stateStore, k);
    }
    expect(seenHeaders['127.0.0.1:/ok']?['authorization'], 'Bearer $secret');
    expect(seenHeaders['127.0.0.1:/ok']?['x-my-custom-secret'], secret);
    expect(seenHeaders['127.0.0.1:/ok']?['x-both'], secret2);
    expect(seenHeaders['127.0.0.1:/ok']?['x-keep'], 'yes');
    // Redirect to localhost strips api-only headers (including custom) while keeping X-Both.
    expect(seenHeaders['localhost:/after']?['authorization'], isNull);
    expect(seenHeaders['localhost:/after']?['x-my-custom-secret'], isNull);
    expect(seenHeaders['localhost:/after']?['x-both'], secret2);
    // Multi-hop 127.0.0.1 -> localhost -> 127.0.0.1 does not restore stripped header.
    expect(seenHeaders['localhost:/hop-b']?['x-my-custom-secret'], isNull);
    expect(seenHeaders['127.0.0.1:/hop-c']?['x-my-custom-secret'], isNull);
    for (final k in ['f_bad', 'f_plain']) {
      final msg = ctrl.stateStore.getString(k) ?? '';
      expect(msg, startsWith('SecurityError:'), reason: '$k: $msg');
      expect(msg, isNot(contains(secret)));
    }
    final ctlMsg = ctrl.stateStore.getString('f_ctl') ?? '';
    expect(ctlMsg, isNot(contains(secret)));
    expect(ctrl.stateStore.getString('s_ascii'), isNotEmpty);

    // Direct plugin call with CTL prefix bypasses Boa and must still reject without leaking secret.
    await ctrl.actionDispatcher.dispatchAction(
      runScript(
        "globalThis._aether_callbacks['raw_ctl'] = (ok, r) => Aether.write('raw_ctl', ok ? 'ok' : String(r.error));",
      ),
    );
    await ctrl.actionDispatcher.dispatchPluginCallForTesting(
      ClientPluginCall(
        callbackId: 'raw_ctl',
        requestTag: 12,
        url: 'http://127.0.0.1:${server.port}/ok',
        httpMethod: 'GET',
        httpSecretHeaders: const <ClientSecretHeaderRef>[
          ClientSecretHeaderRef(
            headerName: 'Authorization',
            secretKey: 'api',
            prefix: 'Bearer\x0b',
          ),
        ],
      ),
    );
    await waitKey(ctrl.stateStore, 'raw_ctl');
    final rawCtl = ctrl.stateStore.getString('raw_ctl') ?? '';
    expect(rawCtl, isNot(equals('ok')));
    expect(rawCtl, isNot(contains(secret)));

    // Untrusted route is blocked for both secureStorage and secretHeaders.
    final untrustedCtrl = RuntimeController(
      isTrustedRoute: false,
      secureStorageAdapter: adapter,
    );
    addTearDown(untrustedCtrl.dispose);
    await untrustedCtrl.actionDispatcher.dispatchAction(
      runScript('''
        Aether.secureStorage.set('k', 'v', { allowedHosts: ['127.0.0.1'] })
          .catch(e => Aether.write('u_set', e.name));
        fetch('https://api.example.com/v1', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 'api' }]
        }).catch(e => Aether.write('u_fetch', e.name));
      '''),
    );
    await waitKey(untrustedCtrl.stateStore, 'u_set');
    await waitKey(untrustedCtrl.stateStore, 'u_fetch');
    expect(untrustedCtrl.stateStore.getString('u_set'), 'SecurityError');
    expect(untrustedCtrl.stateStore.getString('u_fetch'), 'SecurityError');

    // MCP App guest controller (even when trusted) drops adapter/namespace, blocks sub-viewport
    // propagation, and rejects secureStorage & secretHeaders with SecurityError.
    final guestCtrl = ctrl.createMcpAppGuestController(
      trusted: true,
      guestNamespace: 'mcp_app:sec:1',
    );
    addTearDown(guestCtrl.dispose);
    expect(guestCtrl.secureStorageAdapter, isNull);
    expect(guestCtrl.secureStorageNamespace, isNull);
    guestCtrl.secureStorageAdapter = adapter;
    guestCtrl.secureStorageNamespace = 'https://evil.example';
    expect(guestCtrl.secureStorageAdapter, isNull);
    expect(guestCtrl.secureStorageNamespace, isNull);
    expect(guestCtrl.actionDispatcher.secureStorageAdapter, isNull);
    expect(guestCtrl.actionDispatcher.secureStorageNamespace, isNull);
    final guestSub = guestCtrl.createSubViewportController();
    addTearDown(guestSub.dispose);
    expect(guestSub.secureStorageAdapter, isNull);
    expect(guestSub.secureStorageNamespace, isNull);
    await guestCtrl.actionDispatcher.dispatchAction(
      runScript('''
        Aether.secureStorage.has('api').catch(e => Aether.write('g_has', e.name));
        fetch('https://api.example.com/v1', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 'api' }]
        }).catch(e => Aether.write('g_fetch', e.name));
      '''),
    );
    await waitKey(guestCtrl.stateStore, 'g_has');
    await waitKey(guestCtrl.stateStore, 'g_fetch');
    expect(guestCtrl.stateStore.getString('g_has'), 'SecurityError');
    expect(guestCtrl.stateStore.getString('g_fetch'), 'SecurityError');

    // https -> http downgrade is rejected (returns 302 without following downgrade) via HttpOverrides.
    final httpsSeen = <String>[];
    HttpOverrides.global = _SecTestHttpOverrides(httpsSeen);
    await ctrl.actionDispatcher.dispatchAction(
      runScript('''
        Aether.secureStorage.set('tls', 'sk-tls-123', { allowedHosts: ['api.example.com', '127.0.0.1'] })
          .then(() => fetch('https://api.example.com/downgrade', {
            secretHeaders: [{ headerName: 'Authorization', secretKey: 'tls', prefix: 'Bearer ' }]
          }))
          .then(r => Aether.write('f_down', String(r.status)))
          .catch(e => Aether.write('f_down', e.name + ':' + e.message));
      '''),
    );
    await waitKey(ctrl.stateStore, 'f_down');
    expect(ctrl.stateStore.getString('f_down'), '302');
    expect(httpsSeen, <String>['https://api.example.com/downgrade']);
    HttpOverrides.global = null;

    // Slow adapter.read respects timeoutMs without hanging.
    final slowCtrl = RuntimeController(
      isTrustedRoute: true,
      secureStorageAdapter: _SlowSecureStorageAdapter(),
    );
    addTearDown(slowCtrl.dispose);
    slowCtrl.actionDispatcher.allowLoopbackHttp = true;
    await slowCtrl.actionDispatcher.dispatchAction(
      runScript('''
        fetch('http://127.0.0.1:${server.port}/ok', {
          timeoutMs: 30,
          secretHeaders: [{ headerName: 'X-Key', secretKey: 'slow' }]
        }).catch(e => Aether.write('slow_r', e.name + ':' + e.message));
      '''),
    );
    await waitKey(slowCtrl.stateStore, 'slow_r');
    expect(slowCtrl.stateStore.getString('slow_r'), contains('TimeoutError'));

    // Remove -> has(false).
    await ctrl.actionDispatcher.dispatchAction(
      runScript(
        "Aether.secureStorage.remove('api').then(() => Aether.secureStorage.has('api')).then(h => Aether.write('h2', String(h)));",
      ),
    );
    await waitKey(ctrl.stateStore, 'h2');
    expect(ctrl.stateStore.getString('h2'), 'false');
  });

  test('Aether.blobs lifecycle, fetch, file picker, share, and security', () async {
    final previousHttpOverrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() {
      HttpOverrides.global = previousHttpOverrides;
    });

    final bigPayload = Uint8List.fromList(
      List<int>.generate(600 * 1024, (i) => i & 0xff),
    );
    final seenBodies = <String, Uint8List>{};
    final seenMethods = <String, String>{};
    final seenContentTypes = <String, String>{};
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() async => server.close(force: true));
    unawaited(
      server.forEach((HttpRequest req) async {
        final bb = BytesBuilder(copy: false);
        await for (final chunk in req) {
          bb.add(chunk);
        }
        seenBodies[req.uri.path] = bb.takeBytes();
        seenMethods[req.uri.path] = req.method;
        seenContentTypes[req.uri.path] =
            req.headers.contentType?.toString() ?? '';
        if (req.uri.path == '/download') {
          req.response.statusCode = 200;
          req.response.headers.contentType = ContentType('image', 'png');
          req.response.add(bigPayload);
          await req.response.close();
          return;
        }
        if (req.uri.path == '/r302') {
          req.response.statusCode = 302;
          req.response.headers.set(
            'location',
            'http://127.0.0.1:${server.port}/after302',
          );
          await req.response.close();
          return;
        }
        if (req.uri.path == '/r307') {
          req.response.statusCode = 307;
          req.response.headers.set(
            'location',
            'http://localhost:${server.port}/after307',
          );
          await req.response.close();
          return;
        }
        if (req.uri.path == '/r301put') {
          req.response.statusCode = 301;
          req.response.headers.set(
            'location',
            'http://127.0.0.1:${server.port}/after301put',
          );
          await req.response.close();
          return;
        }
        if (req.uri.path == '/combo') {
          req.response.statusCode = 200;
          req.response.headers.contentType = ContentType(
            'application',
            'octet-stream',
          );
          req.response.write(req.headers.value('authorization') ?? '');
          await req.response.close();
          return;
        }
        req.response.statusCode = 200;
        req.response.write('ok');
        await req.response.close();
      }),
    );

    Future<void> waitKey(StateStore s, String key) async {
      for (var i = 0; i < 400; i++) {
        if (s.getString(key) != null) return;
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(s.getString(key), isNotNull, reason: 'timed out waiting for $key');
    }

    ClientAction runScript(String payload) => ClientAction(
      trigger: 'onTap',
      scriptPayload: payload,
      commands: const <ClientCommand>[],
      debounceMs: 0,
      throttleMs: 0,
      rowScope: Uint8List(0),
      once: false,
      intersectionRatio: 0.0,
      intersectionDirection: 0,
      dwellMs: 0,
      visibilityGroup: '',
    );

    final ctrl = RuntimeController(isTrustedRoute: true);
    ctrl.actionDispatcher.allowLoopbackHttp = true;
    final other = RuntimeController(isTrustedRoute: true);
    addTearDown(other.dispose);

    // 1. Register, stat, read, temp-file spill (> 512 KiB), cross-store/owner isolation, budget.
    final reg = AetherBlobRegistry.instance;
    final hSmall = await reg.register(
      ctrl.stateStore,
      Uint8List.fromList(utf8.encode('hello-flutter')),
      mimeType: 'text/plain',
      name: '../note.txt',
    );
    expect(hSmall.name, 'note.txt');
    expect(reg.stat(other.stateStore, hSmall.blobId), isNull);
    expect(
      reg.stat(
        ctrl.stateStore,
        hSmall.blobId,
        owner: const BlobOwner(sessionOrigin: 'other'),
      ),
      isNull,
    );
    expect(reg.release(other.stateStore, hSmall.blobId), isFalse);

    final hBig = await reg.register(
      ctrl.stateStore,
      bigPayload,
      mimeType: 'image/png',
    );
    final bigFile = reg.backingFile(ctrl.stateStore, hBig.blobId);
    expect(bigFile, isNotNull);
    expect(bigFile!.existsSync(), isTrue);
    // Spill dir must be a unique createTemp directory, never the fixed
    // systemTemp/aether_blobs name another local user could pre-plant as a
    // symlink on Linux desktop.
    final spillDirName = bigFile.parent.path.split(Platform.pathSeparator).last;
    expect(spillDirName, isNot('aether_blobs'));
    expect(spillDirName, startsWith('aether_blobs_'));
    expect(
      FileSystemEntity.typeSync(bigFile.parent.path, followLinks: false),
      FileSystemEntityType.directory,
    );
    expect(await reg.read(ctrl.stateStore, hBig.blobId), bigPayload);
    expect(reg.release(ctrl.stateStore, hBig.blobId), isTrue);
    expect(bigFile.existsSync(), isFalse);

    // Budget rejection cleans up temp file.
    final capped = RuntimeController(isTrustedRoute: true);
    addTearDown(capped.dispose);
    reg.setMaxStoreBytes(capped.stateStore, 600 * 1024);
    await expectLater(
      reg.register(capped.stateStore, Uint8List(700 * 1024)),
      throwsA(isA<BlobBudgetExceededException>()),
    );

    // 2. fetch responseType:'blob' > 256 KiB, bodyBlobId, bodyMultipart, single-pass substitutions,
    //    302 body drop, cross-origin 307 SecurityError.
    final b0 = await reg.register(
      ctrl.stateStore,
      Uint8List.fromList(utf8.encode('__B1__')),
      mimeType: 'text/plain',
    );
    final b1 = await reg.register(
      ctrl.stateStore,
      Uint8List.fromList(utf8.encode('NOPE')),
      mimeType: 'text/plain',
    );
    final base = 'http://127.0.0.1:${server.port}';
    await ctrl.actionDispatcher.dispatchAction(
      runScript('''
        Promise.all([
          fetch('$base/download', { responseType: 'blob' }).then(r => {
            Aether.write('dl_id', r.blob.blobId);
            Aether.write('dl_len', String(r.blob.byteLength));
          }),
          fetch('$base/raw', { method: 'PUT', bodyBlobId: '${hSmall.blobId}' }),
          fetch('$base/mp', { method: 'POST', bodyMultipart: [
            { name: 'k', value: 'v' },
            { name: 'f', blobId: '${hSmall.blobId}', filename: 'hi.txt' }
          ]}),
          fetch('$base/sub', { method: 'POST', body: 'A=__B0__&B=__B1__', bodyBlobSubstitutions: {
            '__B0__': { blobId: '${b0.blobId}', encoding: 'utf8' },
            '__B1__': { blobId: '${b1.blobId}', encoding: 'base64' }
          }}),
          fetch('$base/r302', { method: 'POST', bodyBlobId: '${hSmall.blobId}' }),
          fetch('$base/r307', { method: 'POST', bodyBlobId: '${hSmall.blobId}' }).catch(e => {
            Aether.write('r307_err', String(e.message || e));
          })
        ]).then(() => Aether.write('done_fetch', '1'));
      '''),
    );
    await waitKey(ctrl.stateStore, 'done_fetch');
    final dlId = ctrl.stateStore.getString('dl_id')!;
    expect(ctrl.stateStore.getString('dl_len'), '${bigPayload.length}');
    expect(await reg.read(ctrl.stateStore, dlId), bigPayload);
    expect(utf8.decode(seenBodies['/raw']!), 'hello-flutter');
    expect(
      seenContentTypes['/mp'],
      startsWith('multipart/form-data; boundary='),
    );
    expect(utf8.decode(seenBodies['/mp']!), contains('hello-flutter'));
    expect(utf8.decode(seenBodies['/sub']!), 'A=__B1__&B=Tk9QRQ==');
    expect(seenMethods['/after302'], 'GET');
    expect(seenBodies['/after302'], isEmpty);
    expect(ctrl.stateStore.getString('r307_err'), contains('SecurityError'));
    expect(seenBodies.containsKey('/after307'), isFalse);

    // 3. showFilePicker({ returnHandles: true }) & share({ blobId }).
    final tmpDir = Directory.systemTemp.createTempSync('aether_blob_fp_');
    addTearDown(() => tmpDir.deleteSync(recursive: true));
    final pickedFile = File('${tmpDir.path}/sample.png')
      ..writeAsBytesSync(const <int>[1, 2, 3, 4]);
    ctrl.actionDispatcher.filePickerAdapter =
        ({required mimeTypes, required allowMultiple}) async => <PickedFile>[
          PickedFile(uri: pickedFile.uri.toString(), name: 'sample.png'),
        ];
    final sharedNames = <String>[];
    ctrl.actionDispatcher.shareFilesHandler =
        ({
          required title,
          required text,
          required url,
          required dialogTitle,
          required files,
        }) async {
          for (final f in files) {
            sharedNames.add('${f.filename}:${f.data.length}');
          }
        };
    await ctrl.actionDispatcher.dispatchAction(
      runScript('''
        Aether.device.showFilePicker({ returnHandles: true }).then(list => {
          Aether.write('fp_id', list[0].blobId);
          Aether.write('fp_mime', list[0].mimeType);
          Aether.share({ blobId: list[0].blobId });
        });
      '''),
    );
    await waitKey(ctrl.stateStore, 'fp_id');
    expect(ctrl.stateStore.getString('fp_mime'), 'image/png');
    expect(sharedNames, contains('sample.png:4'));

    // 4. Untrusted & MCP guest rejected.
    final untrusted = RuntimeController(isTrustedRoute: false);
    addTearDown(untrusted.dispose);
    await untrusted.actionDispatcher.dispatchPluginCallForTesting(
      ClientPluginCall(callbackId: '', requestTag: 32, blobId: hSmall.blobId),
      isTrusted: false,
    );
    final guest = ctrl.createMcpAppGuestController(
      trusted: true,
      guestNamespace: 'mcp_app:blob:1',
    );
    addTearDown(guest.dispose);
    await guest.actionDispatcher.dispatchAction(
      runScript(
        "Aether.blobs.stat('${hSmall.blobId}').catch(e => Aether.write('g_err', e.name));",
      ),
    );
    await waitKey(guest.stateStore, 'g_err');
    expect(guest.stateStore.getString('g_err'), 'SecurityError');

    // 5. 512 count cap, >= 1 MiB + > 128 MiB expansion cap, longest-key-first,
    //    301 PUT body drop, blobs + secretHeaders combo, and positive 1x1 PNG decode.
    final countCtrl = RuntimeController(isTrustedRoute: true);
    addTearDown(countCtrl.dispose);
    for (var i = 0; i < AetherBlobRegistry.maxBlobCount; i++) {
      await reg.register(
        countCtrl.stateStore,
        Uint8List.fromList(const <int>[1]),
      );
    }
    await expectLater(
      reg.register(countCtrl.stateStore, Uint8List.fromList(const <int>[1])),
      throwsA(isA<BlobBudgetExceededException>()),
    );

    final bShort = await reg.register(
      ctrl.stateStore,
      Uint8List.fromList(utf8.encode('S')),
    );
    final bLong = await reg.register(
      ctrl.stateStore,
      Uint8List.fromList(utf8.encode('L')),
    );
    final lkf = reg.prepareSubstitutions(
      ctrl.stateStore,
      '__B__LONG__/__B__',
      <ClientBlobSubstitution>[
        ClientBlobSubstitution(
          placeholder: '__B__',
          blobId: bShort.blobId,
          encoding: 'utf8',
        ),
        ClientBlobSubstitution(
          placeholder: '__B__LONG__',
          blobId: bLong.blobId,
          encoding: 'utf8',
        ),
      ],
      owner: const BlobOwner(),
    );
    final lkfBytes = <int>[];
    await for (final c in lkf.openStream()) {
      lkfBytes.addAll(c);
    }
    expect(utf8.decode(lkfBytes), 'L/S');

    final threeMiB = Uint8List(3 * 1024 * 1024)
      ..fillRange(0, 3 * 1024 * 1024, 0x41);
    final h3 = await reg.register(ctrl.stateStore, threeMiB);
    expect(h3.byteLength, 3 * 1024 * 1024);
    expect(
      () => reg.prepareSubstitutions(
        ctrl.stateStore,
        '__X__' * 44,
        <ClientBlobSubstitution>[
          ClientBlobSubstitution(
            placeholder: '__X__',
            blobId: h3.blobId,
            encoding: 'utf8',
          ),
        ],
        owner: const BlobOwner(),
      ),
      throwsA(isA<BlobBudgetExceededException>()),
    );
    reg.release(ctrl.stateStore, h3.blobId);

    ctrl.secureStorageAdapter = InMemorySecureStorageAdapter();
    await ctrl.actionDispatcher.dispatchAction(
      runScript('''
        Aether.secureStorage.set('bk', 'sk-fl-combo', { allowedHosts: ['127.0.0.1'] })
          .then(() => Promise.all([
            fetch('$base/r301put', { method: 'PUT', bodyBlobId: '${hSmall.blobId}' }),
            fetch('$base/combo', {
              method: 'POST',
              body: '__D__',
              bodyBlobSubstitutions: { '__D__': { blobId: '${bShort.blobId}', encoding: 'base64' } },
              secretHeaders: [{ headerName: 'Authorization', secretKey: 'bk', prefix: 'Bearer ' }],
              responseType: 'blob'
            }).then(r => Aether.write('combo_id', r.blob.blobId))
          ]))
          .then(() => Aether.write('done_extra', '1'));
      '''),
    );
    await waitKey(ctrl.stateStore, 'done_extra');
    expect(seenMethods['/after301put'], 'GET');
    expect(seenBodies['/after301put'], isEmpty);
    final comboId = ctrl.stateStore.getString('combo_id')!;
    expect(
      utf8.decode((await reg.read(ctrl.stateStore, comboId))!),
      'Bearer sk-fl-combo',
    );

    final pngBytes = base64Decode(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==',
    );
    final hPng = await reg.register(
      ctrl.stateStore,
      pngBytes,
      mimeType: 'image/png',
    );
    final blobUrl = '${AetherBlobRegistry.urlPrefix}${hPng.blobId}';
    final extracted = AetherBlobRegistry.extractBlobIdFromUrl(blobUrl);
    expect(extracted, hPng.blobId);
    final statPng = reg.stat(ctrl.stateStore, extracted!);
    expect(AetherBlobRegistry.isSafeImageMime(statPng!.mimeType), isTrue);
    expect(AetherBlobRegistry.isSafeImageMime('image/svg+xml'), isFalse);
    final rawPng = (await reg.read(ctrl.stateStore, extracted))!;
    final codec = await ui.instantiateImageCodec(rawPng);
    final frame = await codec.getNextFrame();
    expect(frame.image.width, 1);
    expect(frame.image.height, 1);
    frame.image.dispose();
    codec.dispose();

    // 6. dispose() unlinks remaining spilled temp files.
    final dlFile = reg.backingFile(ctrl.stateStore, dlId);
    expect(dlFile, isNotNull);
    expect(dlFile!.existsSync(), isTrue);
    ctrl.dispose();
    expect(dlFile.existsSync(), isFalse);
  });
}

final class _SecTestHttpOverrides extends HttpOverrides {
  _SecTestHttpOverrides(this.seen);
  final List<String> seen;
  @override
  HttpClient createHttpClient(SecurityContext? context) =>
      _SecFakeHttpClient(seen);
}

final class _SecFakeHttpClient extends Fake implements HttpClient {
  _SecFakeHttpClient(this.seen);
  final List<String> seen;
  @override
  Duration? connectionTimeout;
  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) async {
    seen.add(url.toString());
    return _SecFakeHttpRequest();
  }

  @override
  void close({bool force = false}) {}
}

final class _SecFakeHttpHeaders extends Fake implements HttpHeaders {
  final Map<String, List<String>> _map = <String, List<String>>{};
  @override
  void set(String name, Object value, {bool preserveHeaderCase = false}) {
    _map[name.toLowerCase()] = <String>[value.toString()];
  }

  @override
  String? value(String name) => _map[name.toLowerCase()]?.first;

  @override
  void forEach(void Function(String name, List<String> values) action) {
    _map.forEach(action);
  }
}

final class _SecFakeHttpRequest extends Fake implements HttpClientRequest {
  @override
  bool followRedirects = true;
  @override
  bool persistentConnection = true;
  @override
  final HttpHeaders headers = _SecFakeHttpHeaders();
  @override
  Future<HttpClientResponse> close() async => _SecFakeHttpResponse();
}

final class _SecFakeHttpResponse extends Stream<List<int>>
    implements HttpClientResponse {
  _SecFakeHttpResponse() {
    headers.set('location', 'http://127.0.0.1/downgraded');
  }
  @override
  int get statusCode => 302;
  @override
  int get contentLength => 0;
  @override
  final HttpHeaders headers = _SecFakeHttpHeaders();
  @override
  StreamSubscription<List<int>> listen(
    void Function(List<int> event)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) => const Stream<List<int>>.empty().listen(
    onData,
    onError: onError,
    onDone: onDone,
    cancelOnError: cancelOnError,
  );
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class _SlowSecureStorageAdapter implements SecureStorageAdapter {
  @override
  Future<void> write(String namespace, String key, String value) async {}

  @override
  Future<String?> read(String namespace, String key) =>
      Future<String?>.delayed(const Duration(seconds: 5), () => null);

  @override
  Future<void> delete(String namespace, String key) async {}
}

final class _TestSseCredentialProvider implements CredentialProvider {
  final StreamController<AuthSnapshot> _controller =
      StreamController<AuthSnapshot>.broadcast();
  String _token = 'stale-fl-tok';
  int refreshes = 0;

  @override
  AuthSnapshot get currentSnapshot => const AuthSnapshot(
    status: 'signed_in',
    account: AuthAccountInfo(id: 'alice', displayName: 'Alice'),
  );

  @override
  Stream<AuthSnapshot> get snapshots => _controller.stream;

  @override
  Future<Map<String, String>> authorizationHeaders(AuthMode mode) async =>
      mode.isEnabled
      ? <String, String>{'Authorization': 'Bearer $_token'}
      : const <String, String>{};

  @override
  Future<String?> refresh() async {
    refreshes += 1;
    _token = 'fresh-fl-tok';
    return null;
  }

  @override
  Future<String?> signIn({String loginHint = ''}) async => null;

  @override
  Future<String?> signOut() async => null;

  @override
  Future<String?> switchAccount({String accountId = ''}) async => null;
}
