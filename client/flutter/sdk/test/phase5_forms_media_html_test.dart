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

import 'dart:convert';
import 'dart:io';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

File _resolveTestDataFile(String relativePath) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  final candidates = <String>[
    relativePath,
    if (srcDir != null && srcDir.isNotEmpty) ...<String>[
      '$srcDir/_main/$relativePath',
      '$srcDir/_main/$relativePath',
    ],
  ];
  for (final p in candidates) {
    final f = File(p);
    if (f.existsSync()) {
      return f;
    }
  }
  throw StateError('Unable to locate test data file: $relativePath');
}

MediaSessionEvent _parseMediaSessionEvent(Map<String, Object?> ev) {
  final op = ev['event'] as String;
  final id = (ev['id'] as String?) ?? '';
  return switch (op) {
    'mount' => MediaSessionEvent.mount(
      id: id,
      caps: MediaNodeCaps(
        session: (ev['session'] as bool?) ?? false,
        backgroundAudio: (ev['background'] as bool?) ?? false,
        pip: PipMode.parse((ev['pip'] as String?) ?? 'never'),
        video: (ev['video'] as bool?) ?? true,
      ),
    ),
    'unmount' => MediaSessionEvent.unmount(
      id: id,
      movedTo: ev['moved_to'] as String?,
    ),
    'play' => MediaSessionEvent.play(
      id: id,
      muted: (ev['muted'] as bool?) ?? false,
    ),
    'pause' => MediaSessionEvent.pause(id: id),
    'mute' || 'set_muted' => MediaSessionEvent.setMuted(
      id: id,
      muted: (ev['muted'] as bool?) ?? false,
    ),
    'pip' || 'pip_changed' => MediaSessionEvent.pipChanged(
      id: id,
      active: (ev['active'] as bool?) ?? false,
    ),
    'background' => const MediaSessionEvent.background(),
    'foreground' => const MediaSessionEvent.foreground(),
    'remote' || 'remote_command' => const MediaSessionEvent.remote(),
    _ => throw ArgumentError('Unsupported media_session event: $op'),
  };
}

void main() {
  setUpAll(() {
    ensureDefaultAetherTokensLoaded();
  });

  group('Phase 5.3 — Playback & MediaSessionArbiter Conformance Corpora', () {
    test('passes all vectors in playback_corpus.json', () {
      final file = _resolveTestDataFile(
        'conformance/testdata/playback_corpus.json',
      );
      final root = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
      final cases = (root['cases'] as List<Object?>)
          .cast<Map<String, Object?>>();
      expect(cases, isNotEmpty);

      for (final c in cases) {
        final name = c['name'] as String;
        final caseDuration = (c['duration'] as num?)?.toDouble() ?? 0.0;
        final pb = Playback();
        final steps = (c['steps'] as List<Object?>)
            .cast<Map<String, Object?>>();
        for (var i = 0; i < steps.length; i++) {
          final step = steps[i];
          final inp = step['in'] as Map<String, Object?>;
          final frame = pb.advance(
            PlaybackInputs(
              tMs: (inp['t'] as num?)?.toDouble() ?? 0.0,
              durationMs: (inp['duration'] as num?)?.toDouble() ?? caseDuration,
              progress: (inp['progress'] as num?)?.toDouble(),
              progressStart: (inp['start'] as num?)?.toDouble() ?? 0.0,
              progressEnd: (inp['end'] as num?)?.toDouble() ?? 1.0,
              speed: (inp['speed'] as num?)?.toDouble() ?? 1.0,
              state: PlaybackState.parse(
                (inp['state'] as String?) ?? 'playing',
              ),
              looping: (inp['loop'] as bool?) ?? false,
            ),
          );
          final exp = step['out'] as Map<String, Object?>;
          expect(
            frame.progress,
            closeTo((exp['progress'] as num).toDouble(), 1e-6),
            reason: '$name step $i progress',
          );
          expect(
            frame.playing,
            equals(exp['playing'] as bool),
            reason: '$name step $i playing',
          );
          expect(
            frame.completed,
            equals(exp['completed'] as bool),
            reason: '$name step $i completed',
          );
          expect(
            frame.stopped,
            equals(exp['stopped'] as bool),
            reason: '$name step $i stopped',
          );
          expect(
            frame.loops,
            equals((exp['loops'] as num).toInt()),
            reason: '$name step $i loops',
          );
        }
      }
    });

    test('passes all vectors in media_session_corpus.json', () {
      final file = _resolveTestDataFile(
        'conformance/testdata/media_session_corpus.json',
      );
      final root = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
      final cases = (root['cases'] as List<Object?>)
          .cast<Map<String, Object?>>();
      expect(cases, isNotEmpty);

      for (final c in cases) {
        final name = c['name'] as String;
        final arbiter = MediaSessionArbiter();
        final steps = (c['steps'] as List<Object?>)
            .cast<Map<String, Object?>>();
        for (var i = 0; i < steps.length; i++) {
          final s = steps[i];
          final inp = s['in'] as Map<String, Object?>;
          final ev = _parseMediaSessionEvent(inp);
          final actual = arbiter.step(ev);
          final exp = s['out'] as Map<String, Object?>;
          expect(
            actual.owner,
            equals(exp['owner'] as String?),
            reason: '$name step $i owner',
          );
          expect(
            actual.pause,
            equals(
              ((exp['pause'] as List<Object?>?) ?? const <Object?>[])
                  .cast<String>(),
            ),
            reason: '$name step $i pause',
          );
          expect(
            actual.enterPip,
            equals(exp['enter_pip'] as String?),
            reason: '$name step $i enter_pip',
          );
          expect(
            actual.exitPip,
            equals(exp['exit_pip'] as String?),
            reason: '$name step $i exit_pip',
          );
          expect(
            actual.route,
            equals(exp['route'] as String?),
            reason: '$name step $i route',
          );
        }
      }
    });
  });

  group('Phase 5.2 — Rich Image Pipeline (srcset, sizes, W3C ReferrerPolicy, CORS, priority)', () {
    test(
      'parses srcset candidates and picks responsive density/width URLs',
      () {
        final candidates = parseAetherSrcsetCandidates(
          'hero-400.jpg 400w, hero-800.jpg 800w, hero-1600.jpg 1600w',
        );
        expect(candidates, hasLength(3));
        final slotPx = resolveAetherSizesToCssPx(
          '(max-width: 600px) 100vw, 50vw',
          500.0,
        );
        expect(slotPx, closeTo(500.0, 0.01));
        final picked = pickAetherSrcsetUrl(
          srcset: 'hero-400.jpg 400w, hero-800.jpg 800w, hero-1600.jpg 1600w',
          sizes: '(max-width: 600px) 100vw, 50vw',
          viewportWidthDp: 500.0,
          devicePixelRatio: 1.5,
        );
        expect(picked, equals('hero-800.jpg'));

        expect(
          pickAetherSrcsetUrl(
            srcset: 'icon-1x.png 1x, icon-2x.png 2x, icon-3x.png 3x',
            sizes: '',
            viewportWidthDp: 100,
            devicePixelRatio: 2.0,
          ),
          equals('icon-2x.png'),
        );
      },
    );

    test('computes W3C §8.3 ReferrerPolicy and 4096-byte cap', () {
      expect(
        ReferrerPolicies.referrerFor(
          policy: ReferrerPolicy.noReferrer,
          sourceUrl: 'https://app.example.com/a/b?secret=1#frag',
          targetUrl: 'https://app.example.com/img.png',
        ),
        isNull,
      );
      expect(
        ReferrerPolicies.referrerFor(
          policy: ReferrerPolicy.strictOriginWhenCrossOrigin,
          sourceUrl: 'https://app.example.com/a/b?q=1#frag',
          targetUrl: 'https://cdn.other.com/img.png',
        ),
        equals('https://app.example.com/'),
      );
      expect(
        ReferrerPolicies.referrerFor(
          policy: ReferrerPolicy.strictOriginWhenCrossOrigin,
          sourceUrl: 'https://app.example.com/a/b',
          targetUrl: 'http://insecure.example.com/img.png',
        ),
        isNull,
      );
      final hugePath = 'a' * 5000;
      expect(
        ReferrerPolicies.referrerFor(
          policy: ReferrerPolicy.unsafeUrl,
          sourceUrl: 'https://app.example.com/$hugePath',
          targetUrl: 'https://app.example.com/img.png',
        ),
        equals('https://app.example.com/'),
      );
    });

    test('evaluates CrossOriginMode credential attachment', () {
      expect(
        ImageFetchPolicy.requestsCredentials(
          mode: CrossOriginMode.unspecified,
          targetUrl: 'https://app.example.com/a.png',
          originUrl: 'https://app.example.com',
        ),
        isFalse,
      );
      expect(
        ImageFetchPolicy.requestsCredentials(
          mode: CrossOriginMode.anonymous,
          targetUrl: 'https://app.example.com/a.png',
          originUrl: 'https://app.example.com',
        ),
        isTrue,
      );
      expect(
        ImageFetchPolicy.requestsCredentials(
          mode: CrossOriginMode.anonymous,
          targetUrl: 'https://cdn.other.com/a.png',
          originUrl: 'https://app.example.com',
        ),
        isFalse,
      );
      expect(
        ImageFetchPolicy.requestsCredentials(
          mode: CrossOriginMode.useCredentials,
          targetUrl: 'https://cdn.other.com/a.png',
          originUrl: 'https://app.example.com',
        ),
        isTrue,
      );
    });

    test('decodes inline data:image/*;base64 URIs', () {
      const tinyPngBase64 =
          'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=';
      final bytes = decodeAetherDataImageUri(tinyPngBase64);
      expect(bytes, isNotNull);
      expect(bytes!.length, greaterThan(20));
    });
  });

  group('Phase 5.1 & 5.4 — Forms, HTML & MCP App Slot', () {
    test('maps accepted_media_types to MIME types', () {
      expect(
        aetherAcceptedMediaTypesToMimeTypes(const <String>[
          'image/*',
          '.pdf',
          'csv',
        ]),
        equals(const <String>['image/*', 'application/pdf', 'text/csv']),
      );
    });

    test('canonicalizes embed_params JSON and builds postMessage script', () {
      final canonical = canonicalizeAetherJson('{"b":2,"a":[true,null,"x"]}');
      expect(canonical, equals('{"b":2,"a":[true,null,"x"]}'));
      final script = buildAetherEmbedParamsScript('{"theme":"dark","count":3}');
      expect(script, isNotNull);
      expect(script, contains('aether:params'));
      expect(script, contains('{"theme":"dark","count":3}'));

      final delivery = EmbedParamsDelivery();
      expect(delivery.scriptToDeliverOnLoad('page_0', script), isNotNull);
      expect(delivery.scriptToDeliverOnLoad('page_0', script), isNull);
      expect(delivery.scriptToDeliverOnLoad('page_1', script), isNotNull);
      final updatedScript = buildAetherEmbedParamsScript('{"theme":"light"}');
      expect(
        delivery.scriptToDeliverOnUpdate('page_1', updatedScript),
        isNotNull,
      );
      expect(delivery.scriptToDeliverOnUpdate('page_1', updatedScript), isNull);
    });

    test(
      'parses sandbox flags and strips allow-same-origin on untrusted routes',
      () {
        final trustedFlags = parseAetherHtmlSandboxFlags(
          'allow-scripts allow-same-origin',
          isTrustedRoute: true,
        );
        expect(trustedFlags.isSandboxed, isTrue);
        expect(trustedFlags.allowScripts, isTrue);
        expect(trustedFlags.allowSameOrigin, isTrue);

        final untrustedFlags = parseAetherHtmlSandboxFlags(
          'allow-scripts allow-same-origin',
          isTrustedRoute: false,
        );
        expect(untrustedFlags.isSandboxed, isTrue);
        expect(untrustedFlags.allowScripts, isTrue);
        expect(untrustedFlags.allowSameOrigin, isFalse);
      },
    );

    test('resolves MCP App Slot modes and validates embed_id grammar', () {
      expect(isValidAetherMcpAppEmbedId('weather_card-1_v2'), isTrue);
      expect(isValidAetherMcpAppEmbedId('bad/id'), isFalse);
      expect(isValidAetherMcpAppEmbedId(''), isFalse);

      expect(
        aetherMcpAppSlotMode(
          hasSlot: true,
          role: McpAppSlotRole.sole,
          embedId: 'app_1',
        ),
        equals(McpAppSlotMode.frame),
      );
      expect(
        aetherMcpAppSlotMode(
          hasSlot: true,
          role: McpAppSlotRole.htmlContent,
          embedId: 'app_1',
        ),
        equals(McpAppSlotMode.frame),
      );
      expect(
        aetherMcpAppSlotMode(
          hasSlot: true,
          role: McpAppSlotRole.sole,
          embedId: '',
        ),
        equals(McpAppSlotMode.ordinary),
      );
      expect(
        aetherMcpAppSlotMode(
          hasSlot: true,
          role: McpAppSlotRole.aetherContent,
          embedId: 'app_1',
        ),
        equals(McpAppSlotMode.nothing),
      );
      expect(
        aetherMcpAppSlotMode(
          hasSlot: false,
          role: McpAppSlotRole.unspecified,
          embedId: '',
        ),
        equals(McpAppSlotMode.ordinary),
      );
    });

    testWidgets(
      'renders rich HTML tables, lists, details, code blocks, and links',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(<
          String,
          Object?
        >{
          'screen_id': 'html_test',
          'root': <String, Object?>{
            'type': 'NODE_TYPE_HTML',
            'id': 'doc',
            'html_source':
                '<h2>Release Notes</h2>'
                'Inter-block announcement'
                '<p>Welcome to <strong>AetherUX</strong> <code>v2.0</code>.</p>'
                '<ul><li>Fast</li><li>Safe</li></ul>'
                '<table><thead><tr><th>Platform</th><th>Status</th></tr></thead>'
                '<tbody><tr><td>Flutter</td><td>Ready</td></tr></tbody></table>'
                '<details><summary>More info</summary>Hidden details body</details>',
          },
        });
        ctrl
          ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
          ..loadLayoutBytes(layoutBytes);

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(size: Size(400, 600)),
              child: UiViewportCanvas(controller: ctrl),
            ),
          ),
        );
        await tester.pump();
        expect(find.text('Release Notes', findRichText: true), findsOneWidget);
        expect(
          find.text('Inter-block announcement', findRichText: true),
          findsOneWidget,
        );
        expect(find.text('Platform', findRichText: true), findsOneWidget);
        expect(find.text('Flutter', findRichText: true), findsOneWidget);
        expect(find.text('Ready', findRichText: true), findsOneWidget);
        expect(find.text('More info', findRichText: true), findsOneWidget);
        expect(
          find.text('Hidden details body', findRichText: true),
          findsNothing,
        );
        await tester.tap(find.text('More info', findRichText: true));
        await tester.pump();
        expect(
          find.text('Hidden details body', findRichText: true),
          findsOneWidget,
        );
      },
    );

    test(
      'wraps srcdoc HTML fragments and filters allowed HTML navigation schemes',
      () {
        final wrapped = wrapAetherSrcDocHtml('<div>Hello</div>');
        expect(wrapped, startsWith('<!DOCTYPE html><html><head>'));
        expect(wrapped, endsWith('<body><div>Hello</div></body></html>'));

        const fullDoc = '<!DOCTYPE html><html><body>Full</body></html>';
        expect(wrapAetherSrcDocHtml(fullDoc), equals(fullDoc));

        expect(isAllowedAetherHtmlNavigation('https://example.com/a'), isTrue);
        expect(isAllowedAetherHtmlNavigation('http://localhost:8080'), isTrue);
        expect(isAllowedAetherHtmlNavigation('about:blank'), isTrue);
        expect(
          isAllowedAetherHtmlNavigation('data:text/html,<h1>Hi</h1>'),
          isTrue,
        );
        expect(
          isAllowedAetherHtmlNavigation('blob:https://example.com/123'),
          isTrue,
        );
        expect(isAllowedAetherHtmlNavigation('javascript:alert(1)'), isFalse);
        expect(isAllowedAetherHtmlNavigation('file:///etc/passwd'), isFalse);
        expect(isAllowedAetherHtmlNavigation('ms-appx:///index.html'), isFalse);
        expect(isAllowedAetherHtmlNavigation('/relative/path'), isFalse);
        expect(isAllowedAetherHtmlNavigation(''), isFalse);
        expect(isAllowedAetherHtmlNavigation(null), isFalse);

        // In headless flutter_test without a registered WebViewPlatform,
        // hasPlatformWebViewSupport is false so RichHtmlView falls back to the
        // pure-Flutter HTML renderer.
        expect(hasPlatformWebViewSupport, isFalse);
      },
    );

    testWidgets(
      'delegates NODE_TYPE_HTML to host WebViewAdapter when configured',
      (tester) async {
        HtmlEmbedConfig? capturedConfig;
        final ctrl = RuntimeController(
          webViewAdapter: (context, config) {
            capturedConfig = config;
            return Text('CustomWebView:${config.nodeId}:${config.url}');
          },
        );
        addTearDown(ctrl.dispose);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'webview_adapter_test',
            'root': <String, Object?>{
              'type': 'NODE_TYPE_HTML',
              'id': 'embed_frame',
              'url': 'https://example.com/embed',
              'sandbox': 'allow-scripts',
              'embed_params': '{"theme":"dark"}',
            },
          },
        );
        ctrl
          ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
          ..loadLayoutBytes(layoutBytes);

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(size: Size(400, 600)),
              child: UiViewportCanvas(controller: ctrl),
            ),
          ),
        );
        await tester.pump();

        expect(
          find.text(
            'CustomWebView:embed_frame:https://example.com/embed',
            findRichText: true,
          ),
          findsOneWidget,
        );
        expect(capturedConfig, isNotNull);
        expect(capturedConfig!.sandbox.allowScripts, isTrue);
        expect(
          capturedConfig!.embedParamsScript,
          equals(
            "window.postMessage({type:'aether:params',params:{\"theme\":\"dark\"}},'*');",
          ),
        );
      },
    );

    test('exposes MCP Apps SEP-1865 bridge and Agent Tools C ABI bindings on UpbTree', () {
      final ctrl = RuntimeController();
      addTearDown(ctrl.dispose);

      final layoutBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'mcp_c_abi_test',
        'mcp_app_embeds': <Object?>[
          <String, Object?>{
            'id': 'chart',
            'server': 'analytics',
            'resource_uri': 'ui://analytics/chart',
            'display_mode': 'inline',
            'input_expr': <String, Object?>{'ident': 'query'},
            'tool_call_result_expr': <String, Object?>{'const': 'rows=3'},
            'actions': <Object?>[
              <String, Object?>{
                'trigger': 'onToolCall',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'last_tool',
                    'value': 'called',
                  },
                ],
              },
            ],
          },
        ],
        'root': <String, Object?>{
          'type': 'NODE_TYPE_HTML',
          'id': 'chart_slot',
          'mcp_app_slot': <String, Object?>{
            'embed_id': 'chart',
            'role': 'SOLE',
          },
        },
      });
      ctrl.stateStore.setString('query', 'q1');
      ctrl
        ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
        ..loadLayoutBytes(layoutBytes);

      final tree = ctrl.tree;
      final storePtr = ctrl.stateStore.nativePtr;
      expect(tree.mcpAppHasEmbeds, isTrue);
      expect(tree.mcpAppEmbeds().isNotEmpty, isTrue);
      expect(tree.mcpAppUri('chart', storePtr), equals('ui://analytics/chart'));
      expect(
        tree.mcpAppActions('chart', 'onToolCall', '{"name":"query"}'),
        isNotEmpty,
      );
      expect(tree.mcpAppResetSession('chart'), isEmpty);

      final resolveUrl = mcpAppResolveRequestUrl(
        'https://app.example.com/screen',
        'ui://analytics/chart',
        'analytics',
      );
      expect(
        resolveUrl,
        equals(
          'https://app.example.com/_aether/api/v1/mcp_apps/resolve?uri=ui%3A%2F%2Fanalytics%2Fchart&server=analytics&accept=html',
        ),
      );

      final validation = mcpAppValidateResolution(
        '{"format":"html","html":"<p>ok</p>","trusted":true,"_meta":{"ui":{"permissions":{"clipboardWrite":{}}}}}',
        200,
        'https://app.example.com',
        fromHostFunction: false,
      );
      expect(validation.isNotEmpty, isTrue);

      // Handshake and notifications via C ABI.
      final initOutcome = tree.mcpAppHandleMessage(
        'chart',
        '{"jsonrpc":"2.0","id":1,"method":"ui/initialize"}',
        'dark',
        '1.0.0',
      );
      expect(initOutcome.isNotEmpty, isTrue);

      final readyOutcome = tree.mcpAppHandleMessage(
        'chart',
        '{"jsonrpc":"2.0","method":"ui/notifications/initialized"}',
        'dark',
        '1.0.0',
      );
      expect(readyOutcome.isNotEmpty, isTrue);

      final notifs = tree.mcpAppPendingNotifications('chart', storePtr, 'dark');
      expect(notifs.isNotEmpty, isTrue);

      final toolCallReply = tree.mcpAppCompleteToolCall(
        'chart',
        storePtr,
        '7',
        '{"name":"query"}',
      );
      expect(toolCallReply, isNotEmpty);
      expect(toolCallReply, contains('"result":"rows=3"'));

      final teardown = tree.mcpAppResetSession('chart');
      expect(teardown, isNotEmpty);
      expect(teardown, contains('ui/resource-teardown'));

      // A screen without agent tools refuses every call.
      expect(tree.agentToolsHasTools, isFalse);
      expect(tree.agentToolsCatalog(storePtr), equals('[]'));
      final refused = AgentToolInvocation.decode(
        tree.agentToolPrepareInvocation('test_tool', '{}', storePtr),
      );
      expect(refused.ok, isFalse);
      expect(refused.error, contains('Unknown tool: test_tool'));
      expect(
        tree.agentToolEvaluateResult('test_tool', '{}', storePtr),
        isEmpty,
      );
    });

    testWidgets(
      'CSS-sized controls respect compact 28dp height without overflowing',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'css_sized_controls_28dp',
            'root': <String, Object?>{
              'type': 'NODE_TYPE_STACK',
              'id': 'root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_BUTTON',
                  'id': 'btn_28',
                  'text_value': 'CompactBtn',
                  'layout_style': <String, Object?>{
                    'height': <String, Object?>{'dp': 28.0},
                  },
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_PICKER',
                  'id': 'pk_28',
                  'layout_style': <String, Object?>{
                    'height': <String, Object?>{'dp': 28.0},
                  },
                  'select_options': <Object?>[
                    <String, Object?>{
                      'label': 'CompactOpt',
                      'value': '1',
                      'is_selected': true,
                    },
                  ],
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_SEGMENTED_CONTROL',
                  'id': 'seg_28',
                  'layout_style': <String, Object?>{
                    'height': <String, Object?>{'dp': 28.0},
                  },
                  'select_options': <Object?>[
                    <String, Object?>{'label': 'SegA', 'value': 'a'},
                    <String, Object?>{'label': 'SegB', 'value': 'b'},
                  ],
                },
              ],
            },
          },
        );
        ctrl
          ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
          ..loadLayoutBytes(layoutBytes);

        await tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MediaQuery(
              data: const MediaQueryData(size: Size(400, 600)),
              child: UiViewportCanvas(controller: ctrl),
            ),
          ),
        );
        await tester.pump();

        expect(tester.takeException(), isNull);
        expect(find.text('CompactBtn', findRichText: true), findsOneWidget);
        expect(find.text('CompactOpt', findRichText: true), findsOneWidget);
        expect(find.text('SegA', findRichText: true), findsOneWidget);
      },
    );
  });
}
