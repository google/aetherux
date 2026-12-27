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
import 'package:aether_flutter/src/widgets/catalog_icon_data.dart';
import 'package:flutter/material.dart' show Icon, Icons;
import 'package:flutter/widgets.dart' hide ActionDispatcher;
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
              child: AetherHost(controller: ctrl),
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
              child: AetherHost(controller: ctrl),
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
              child: AetherHost(controller: ctrl),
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
    test('every catalog icon maps to its Flutter Material constant', () {
      expect(catalogIconData('videocam'), Icons.videocam);
      expect(catalogIconData('favorite'), Icons.favorite);
      // Outline aliases draw their outline constant; icons without one draw the filled glyph.
      expect(catalogIconData('favorite', outline: true), Icons.favorite_border);
      expect(catalogIconData('videocam', outline: true), Icons.videocam);
      expect(catalogIconData('not_an_icon'), isNull);
    });

    testWidgets(
      'a catalog icon draws its glyph; an unknown name draws its text',
      (tester) async {
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'catalog_icons',
            'root': <String, Object?>{
              'type': 'NODE_TYPE_STACK',
              'id': 'root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_ICON',
                  'id': 'cam',
                  'text_value': 'videocam',
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_ICON',
                  'id': 'sf_heart',
                  'text_value': 'heart',
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_ICON',
                  'id': 'outline_alias',
                  'text_value': 'favorite_border',
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_ICON',
                  'id': 'unknown',
                  'text_value': 'not_an_icon',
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
              child: AetherHost(controller: ctrl),
            ),
          ),
        );
        await tester.pump();
        expect(tester.takeException(), isNull);
        expect(find.byIcon(Icons.videocam), findsOneWidget);
        // An SF Symbol name draws its catalog entry's Material glyph; an outline alias its outline.
        expect(find.byIcon(Icons.favorite), findsOneWidget);
        expect(find.byIcon(Icons.favorite_border), findsOneWidget);
        expect(find.text('videocam', findRichText: true), findsNothing);
        expect(find.text('not_an_icon', findRichText: true), findsOneWidget);
        expect(find.byType(Icon), findsNWidgets(3));
      },
    );

    testWidgets(
      'IconBundle renders material:<name> and custom multi-color SVGs via CustomPaint',
      (tester) async {
        Uint8List pbVarint(int v) {
          final out = <int>[];
          var n = v;
          while (n >= 0x80) {
            out.add((n & 0x7F) | 0x80);
            n = n >>> 7;
          }
          out.add(n);
          return Uint8List.fromList(out);
        }

        Uint8List pbLen(int field, List<int> body) => Uint8List.fromList(<int>[
          ...pbVarint((field << 3) | 2),
          ...pbVarint(body.length),
          ...body,
        ]);

        Uint8List pbStr(int field, String s) => pbLen(field, s.codeUnits);

        Uint8List pbPath({
          required String d,
          bool evenOdd = false,
          int argb = 0,
        }) {
          final b = <int>[...pbStr(1, d)];
          if (evenOdd) {
            b.addAll(<int>[...pbVarint(2 << 3), 1]);
          }
          if (argb != 0) {
            b.addAll(<int>[...pbVarint(3 << 3), ...pbVarint(argb)]);
          }
          return Uint8List.fromList(b);
        }

        Uint8List pbGlyph({
          required String name,
          String viewBox = '',
          required String d,
          bool evenOdd = false,
          int argb = 0,
        }) {
          final g = <int>[...pbStr(1, name)];
          if (viewBox.isNotEmpty) {
            g.addAll(pbStr(4, viewBox));
          }
          g.addAll(pbLen(5, pbPath(d: d, evenOdd: evenOdd, argb: argb)));
          return Uint8List.fromList(g);
        }

        final bundleBytes = Uint8List.fromList(<int>[
          ...pbStr(1, 'fltb1234'),
          ...pbLen(
            2,
            pbGlyph(name: 'material:rocket_launch', d: 'M2 2L22 12L2 22Z'),
          ),
          ...pbLen(
            2,
            pbGlyph(
              name: 'brand_mark',
              viewBox: '0 0 32 32',
              d: 'M0 0H16V16H0Z',
              evenOdd: true,
              argb: 0xFF4285F4,
            ),
          ),
        ]);

        final ctrl = RuntimeController();
        addTearDown(() {
          ctrl.clearIconBundle();
          ctrl.dispose();
        });
        expect(ctrl.loadIconBundleBytes(bundleBytes), isTrue);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'bundle_icons',
            'root': <String, Object?>{
              'type': 'NODE_TYPE_STACK',
              'id': 'root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_ICON',
                  'id': 'rocket',
                  'text_value': 'material:rocket_launch',
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_ICON',
                  'id': 'brand',
                  'text_value': 'app:brand_mark',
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
              child: AetherHost(controller: ctrl),
            ),
          ),
        );
        await tester.pump();
        expect(tester.takeException(), isNull);
        expect(
          find.text('material:rocket_launch', findRichText: true),
          findsNothing,
        );
        expect(find.text('app:brand_mark', findRichText: true), findsNothing);
        expect(find.byType(CustomPaint), findsAtLeastNWidgets(2));
      },
    );

    testWidgets('a direction-aware catalog icon mirrors once in RTL', (
      tester,
    ) async {
      final ctrl = RuntimeController();
      addTearDown(ctrl.dispose);
      final layoutBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'rtl_icons',
        'root': <String, Object?>{
          'type': 'NODE_TYPE_STACK',
          'id': 'root',
          'children': <Object?>[
            <String, Object?>{
              'type': 'NODE_TYPE_ICON',
              'id': 'back',
              'text_value': 'arrow_back',
            },
          ],
        },
      });
      ctrl
        ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
        ..loadLayoutBytes(layoutBytes);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.rtl,
          child: MediaQuery(
            data: const MediaQueryData(size: Size(400, 600)),
            child: AetherHost(controller: ctrl),
          ),
        ),
      );
      await tester.pump();
      final icon = find.byIcon(Icons.arrow_back);
      expect(icon, findsOneWidget);
      // `Icons.arrow_back` would flip itself in RTL: the icon is laid out LTR and the catalog's
      // `mirror_rtl` flips it, once.
      expect(Directionality.of(tester.element(icon)), TextDirection.ltr);
      final flips = find
          .ancestor(of: icon, matching: find.byType(Transform))
          .evaluate()
          .where((e) => (e.widget as Transform).transform.storage[0] == -1);
      expect(flips.length, 1);
    });

    testWidgets(
      r'SVG hit_regions dispatch $event on region tap, suppress blank taps, and expose button semantics',
      (tester) async {
        final semanticsHandle = tester.ensureSemantics();
        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        try {
          Map<String, Object?> selectEventField(String field) =>
              <String, Object?>{
                'select': <String, Object?>{
                  'operand': <String, Object?>{'ident': r'$event'},
                  'field': field,
                },
              };

          final layoutBytes = FlutterDevtools.buildLayoutResponse(
            <String, Object?>{
              'screen_id': 'svg_hit_regions',
              'root': <String, Object?>{
                'type': 'NODE_TYPE_STACK',
                'id': 'root',
                'children': <Object?>[
                  <String, Object?>{
                    'type': 'NODE_TYPE_SVG',
                    'id': 'diagram',
                    'a11y_label': 'Flowchart diagram',
                    'style': <String, Object?>{'width': 200.0, 'height': 100.0},
                    'svg_element': <String, Object?>{
                      'type': 'SVG',
                      'view_box': '0 0 200 100',
                      'hit_regions': <Object?>[
                        <String, Object?>{
                          'id': 'sg1',
                          'kind': 'subgraph',
                          'label': 'Cluster',
                          'x': 0.0,
                          'y': 0.0,
                          'width': 120.0,
                          'height': 100.0,
                        },
                        <String, Object?>{
                          'id': 'A',
                          'kind': 'node',
                          'label': 'Start Node',
                          'x': 20.0,
                          'y': 10.0,
                          'width': 60.0,
                          'height': 40.0,
                          'callback': 'cbStart',
                          'tooltip': 'Run start',
                        },
                      ],
                    },
                    'actions': <Object?>[
                      <String, Object?>{
                        'trigger': 'onTap',
                        'commands': <Object?>[
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'hit_id',
                            'value_expr': selectEventField('id'),
                          },
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'hit_kind',
                            'value_expr': selectEventField('kind'),
                          },
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'hit_label',
                            'value_expr': selectEventField('label'),
                          },
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'hit_cb',
                            'value_expr': selectEventField('callback'),
                          },
                          <String, Object?>{
                            'kind': 'set_state',
                            'key': 'hit_tip',
                            'value_expr': selectEventField('tooltip'),
                          },
                        ],
                      },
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
                child: AetherHost(controller: ctrl),
              ),
            ),
          );
          await tester.pump();
          expect(tester.takeException(), isNull);

          // 1. Overlapping subgraph + node resolves node (`A`).
          await tester.tapAt(const Offset(40, 25));
          await tester.pump();
          expect(ctrl.stateStore.getString('hit_id'), equals('A'));
          expect(ctrl.stateStore.getString('hit_kind'), equals('node'));
          expect(ctrl.stateStore.getString('hit_label'), equals('Start Node'));
          expect(ctrl.stateStore.getString('hit_cb'), equals('cbStart'));
          expect(ctrl.stateStore.getString('hit_tip'), equals('Run start'));

          // 2. Tap inside subgraph only (`x = 100, y = 80`) resolves subgraph (`sg1`).
          await tester.tapAt(const Offset(100, 80));
          await tester.pump();
          expect(ctrl.stateStore.getString('hit_id'), equals('sg1'));
          expect(ctrl.stateStore.getString('hit_kind'), equals('subgraph'));

          // 3. Tap outside all hit regions (`x = 170, y = 50`) suppresses `onTap`.
          ctrl.stateStore.setString('hit_id', 'none');
          await tester.tapAt(const Offset(170, 50));
          await tester.pump();
          expect(ctrl.stateStore.getString('hit_id'), equals('none'));

          // 4. Accessibility semantics exposes per-region buttons whose tap action dispatches `$event`.
          expect(find.semantics.byLabel('Start Node'), findsOneWidget);
          tester.semantics.tap(find.semantics.byLabel('Start Node'));
          await tester.pump();
          expect(ctrl.stateStore.getString('hit_id'), equals('A'));

          // 5. RTL parent directionality keeps physical SVG viewBox coordinates un-mirrored.
          await tester.pumpWidget(
            Directionality(
              textDirection: TextDirection.rtl,
              child: MediaQuery(
                data: const MediaQueryData(size: Size(400, 600)),
                child: AetherHost(controller: ctrl),
              ),
            ),
          );
          await tester.pump();
          final nodeSem = find.semantics
              .byLabel('Start Node')
              .evaluate()
              .single;
          expect(nodeSem.rect, equals(const Rect.fromLTWH(0, 0, 60, 40)));
          expect(nodeSem.transform?.getTranslation().x, equals(20.0));
          expect(nodeSem.transform?.getTranslation().y, equals(10.0));
          ctrl.stateStore.setString('hit_id', 'none');
          final svgTopLeft = tester.getTopLeft(
            find.byType(GestureDetector).first,
          );
          await tester.tapAt(svgTopLeft + const Offset(40, 25));
          await tester.pump();
          expect(ctrl.stateStore.getString('hit_id'), equals('A'));
        } finally {
          semanticsHandle.dispose();
        }
      },
    );

    testWidgets('SVG hit_regions follow polygon and polyline outlines', (
      tester,
    ) async {
      final ctrl = RuntimeController();
      addTearDown(ctrl.dispose);
      final layoutBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'svg_hit_outlines',
        'root': <String, Object?>{
          'type': 'NODE_TYPE_STACK',
          'id': 'root',
          'children': <Object?>[
            <String, Object?>{
              'type': 'NODE_TYPE_SVG',
              'id': 'diagram',
              'style': <String, Object?>{'width': 100.0, 'height': 100.0},
              'svg_element': <String, Object?>{
                'type': 'SVG',
                'view_box': '0 0 100 100',
                'hit_regions': <Object?>[
                  <String, Object?>{
                    'id': 'diamond',
                    'kind': 'node',
                    'x': 0.0,
                    'y': 0.0,
                    'width': 40.0,
                    'height': 40.0,
                    'polygon': <double>[20, 0, 40, 20, 20, 40, 0, 20],
                  },
                  <String, Object?>{
                    'id': 'edge',
                    'kind': 'message',
                    'x': 48.0,
                    'y': 48.0,
                    'width': 44.0,
                    'height': 44.0,
                    'polygon': <double>[50, 50, 90, 50, 90, 90],
                    'stroke_slop': 2.0,
                  },
                ],
              },
              'actions': <Object?>[
                <String, Object?>{
                  'trigger': 'onTap',
                  'commands': <Object?>[
                    <String, Object?>{
                      'kind': 'set_state',
                      'key': 'hit_id',
                      'value_expr': <String, Object?>{
                        'select': <String, Object?>{
                          'operand': <String, Object?>{'ident': r'$event'},
                          'field': 'id',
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
      ctrl
        ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
        ..loadLayoutBytes(layoutBytes);
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: MediaQuery(
            data: const MediaQueryData(size: Size(400, 600)),
            child: AetherHost(controller: ctrl),
          ),
        ),
      );
      await tester.pump();
      expect(tester.takeException(), isNull);

      Future<String?> tapAt(double x, double y) async {
        ctrl.stateStore.setString('hit_id', 'none');
        await tester.tapAt(Offset(x, y));
        await tester.pump();
        return ctrl.stateStore.getString('hit_id');
      }

      expect(await tapAt(20, 20), equals('diamond'));
      expect(await tapAt(2, 2), equals('none'), reason: 'box corner outside');
      expect(await tapAt(70, 51), equals('edge'));
      expect(await tapAt(60, 80), equals('none'), reason: 'far from the line');
    });

    test('Aether.device.showFilePicker resolves picked, cancelled, unavailable, '
        'concurrent, and trust-gate via Boa async plugin bridge', () async {
      final ctrl = RuntimeController();
      addTearDown(ctrl.dispose);

      // 1. No adapter installed -> unavailable + rejected Promise.
      await ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker({ mimeTypes: ['application/pdf'] }).then(
            function(r) { Aether.write('fp_res', JSON.stringify(r)); },
            function(e) { Aether.write('fp_err', (e && e.error) || String(e)); }
          );
        ''');
      expect(
        ctrl.stateStore.getString('sys.device.file_picker'),
        equals('unavailable'),
      );
      expect(
        ctrl.stateStore.getString('fp_err'),
        contains('No file picker is available'),
      );

      // 2. Single file picked + hostile filename escaping + multiple=false cap.
      List<String>? seenMimes;
      bool? seenMultiple;
      ctrl.filePickerAdapter =
          ({
            required List<String> mimeTypes,
            required bool allowMultiple,
          }) async {
            seenMimes = mimeTypes;
            seenMultiple = allowMultiple;
            return const <PickedFile>[
              PickedFile(uri: 'file:///docs/1', name: 'we"ird\\name\n.pdf'),
              PickedFile(uri: 'file:///docs/2', name: 'ignored.pdf'),
            ];
          };
      await ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker({ mimeTypes: ['application/pdf', 'model/gltf-binary'] }).then(
            function(r) { Aether.write('fp_res', JSON.stringify(r)); }
          );
        ''');
      expect(
        seenMimes,
        equals(const <String>['application/pdf', 'model/gltf-binary']),
      );
      expect(seenMultiple, isFalse);
      expect(
        ctrl.stateStore.getString('sys.device.file_picker'),
        equals('picked'),
      );
      expect(
        ctrl.stateStore.getString('sys.device.file_picker.uri'),
        equals('file:///docs/1'),
      );
      expect(
        ctrl.stateStore.getString('sys.device.file_picker.name'),
        equals('we"ird\\name\n.pdf'),
      );
      final parsed = jsonDecode(
        ctrl.stateStore.getString('fp_res')!,
      ) as Map<String, Object?>;
      expect(parsed['status'], equals('picked'));
      expect(parsed['uri'], equals('file:///docs/1'));
      expect(parsed['name'], equals('we"ird\\name\n.pdf'));
      expect((parsed['files'] as List<Object?>).length, equals(1));

      // 3. Multiple files picked.
      ctrl.filePickerAdapter =
          ({
            required List<String> mimeTypes,
            required bool allowMultiple,
          }) async {
            return const <PickedFile>[
              PickedFile(uri: 'file:///a.glb', name: 'a.glb'),
              PickedFile(uri: 'file:///b.png', name: 'b.png'),
            ];
          };
      await ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker({ multiple: true }).then(
            function(r) { Aether.write('fp_multi', String(r.files.length)); }
          );
        ''');
      expect(ctrl.stateStore.getString('fp_multi'), equals('2'));

      // 4. Cancelled ([]).
      ctrl.filePickerAdapter = ({
        required List<String> mimeTypes,
        required bool allowMultiple,
      }) async => const <PickedFile>[];
      await ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker().then(
            function(r) { Aether.write('fp_cancel', r.status + ':' + r.files.length); }
          );
        ''');
      expect(
        ctrl.stateStore.getString('sys.device.file_picker'),
        equals('cancelled'),
      );
      expect(ctrl.stateStore.getString('fp_cancel'), equals('cancelled:0'));

      // 5. Adapter returns null -> unavailable.
      ctrl.filePickerAdapter = ({
        required List<String> mimeTypes,
        required bool allowMultiple,
      }) async => null;
      await ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker().then(
            function(_) {},
            function(e) { Aether.write('fp_null_err', e.status); }
          );
        ''');
      expect(
        ctrl.stateStore.getString('sys.device.file_picker'),
        equals('unavailable'),
      );
      expect(ctrl.stateStore.getString('fp_null_err'), equals('error'));

      // 6. Concurrent call while first is in flight rejects without losing the first.
      final completer = Completer<List<PickedFile>?>();
      var calls = 0;
      ctrl.filePickerAdapter =
          ({required List<String> mimeTypes, required bool allowMultiple}) {
            calls++;
            return completer.future;
          };
      final first = ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker().then(
            function(r) { Aether.write('fp_c1', r.name); }
          );
        ''');
      await ctrl.actionDispatcher.loadScriptModule('''
          Aether.device.showFilePicker().then(
            function(_) {},
            function(e) { Aether.write('fp_c2', e.error); }
          );
        ''');
      expect(calls, equals(1));
      expect(ctrl.stateStore.getString('fp_c2'), contains('already open'));
      completer.complete(const <PickedFile>[
        PickedFile(uri: 'file:///ok', name: 'ok.glb'),
      ]);
      await first;
      expect(ctrl.stateStore.getString('fp_c1'), equals('ok.glb'));

      // 7. Untrusted route and MCP App guest blocked before invoking adapter.
      var blockedCalls = 0;
      final untrusted = RuntimeController(
        isTrustedRoute: false,
        filePickerAdapter:
            ({
              required List<String> mimeTypes,
              required bool allowMultiple,
            }) async {
              blockedCalls++;
              return const <PickedFile>[
                PickedFile(uri: 'file:///t', name: 't'),
              ];
            },
      );
      addTearDown(untrusted.dispose);
      await untrusted.actionDispatcher.loadScriptModule(
        'Aether.device.showFilePicker();',
        isTrusted: false,
      );
      expect(untrusted.stateStore.getString('sys.device.file_picker'), isNull);
      expect(blockedCalls, equals(0));

      final guest = RuntimeController(
        isMcpAppGuest: true,
        guestNamespace: 'mcp_app:e1:1',
        filePickerAdapter:
            ({
              required List<String> mimeTypes,
              required bool allowMultiple,
            }) async {
              blockedCalls++;
              return const <PickedFile>[
                PickedFile(uri: 'file:///t', name: 't'),
              ];
            },
      );
      addTearDown(guest.dispose);
      await guest.actionDispatcher.loadScriptModule(
        'Aether.device.showFilePicker();',
      );
      expect(guest.stateStore.getString('sys.device.file_picker'), isNull);
      expect(blockedCalls, equals(0));
    });

    testWidgets(
      'HTML onImageLongPress dispatches src and alt and blocks unsafe URLs',
      (tester) async {
        expect(isSafeAetherHtmlImageUrl('/api/gmail/attachment?id=9'), isTrue);
        expect(isSafeAetherHtmlImageUrl('https://cdn.example/a.png'), isTrue);
        expect(isSafeAetherHtmlImageUrl('data:image/png;base64,AAAA'), isTrue);
        expect(isSafeAetherHtmlImageUrl('javascript:alert(1)'), isFalse);
        expect(isSafeAetherHtmlImageUrl('file:///etc/passwd'), isFalse);
        expect(isSafeAetherHtmlImageUrl('data:text/html,bad'), isFalse);
        expect(
          ActionDispatcher.gestureTriggers.contains('onImageLongPress'),
          isTrue,
        );

        final ctrl = RuntimeController(isTrustedRoute: true);
        addTearDown(ctrl.dispose);
        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'html_image_lp',
            'root': <String, Object?>{
              'id': 'mail_html',
              'type': 'NODE_TYPE_HTML',
              'html_source': '<p>Attachment <img src="/api/gmail/attachment?id=9" alt="Boarding Pass" /></p><img src=/inline/icon.png/>',
              'actions': <Object?>[
                <String, Object?>{
                  'trigger': 'onImageLongPress',
                  'commands': <Object?>[
                    <String, Object?>{
                      'kind': 'set_state',
                      'key': 'picked_src',
                      'value_expr': <String, Object?>{
                        'select': <String, Object?>{
                          'operand': <String, Object?>{'ident': '\$event'},
                          'field': 'src',
                        },
                      },
                    },
                    <String, Object?>{
                      'kind': 'set_state',
                      'key': 'picked_alt',
                      'value_expr': <String, Object?>{
                        'select': <String, Object?>{
                          'operand': <String, Object?>{'ident': '\$event'},
                          'field': 'alt',
                        },
                      },
                    },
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
            child: AetherHost(controller: ctrl),
          ),
        );
        await tester.pump();

        expect(find.text('Boarding Pass'), findsOneWidget);
        await tester.longPress(find.text('Boarding Pass'));
        await tester.pump();

        expect(
          ctrl.stateStore.getString('picked_src'),
          equals('/api/gmail/attachment?id=9'),
        );
        expect(
          ctrl.stateStore.getString('picked_alt'),
          equals('Boarding Pass'),
        );
      },
    );
  });
}
