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
import 'dart:typed_data';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

/// Deterministic binary cursor writer matching `core/src/cursor_codec.rs`.
final class _CursorWriter {
  final BytesBuilder _out = BytesBuilder();

  void writeBool(bool v) => _out.addByte(v ? 1 : 0);

  void writeInt32(int v) {
    final bd = ByteData(4)..setInt32(0, v, Endian.little);
    _out.add(bd.buffer.asUint8List());
  }

  void writeFloat64(double v) {
    final bd = ByteData(8)..setFloat64(0, v, Endian.little);
    _out.add(bd.buffer.asUint8List());
  }

  void writeStr(String s) {
    final utf = utf8.encode(s);
    writeInt32(utf.length);
    _out.add(utf);
  }

  Uint8List toBytes() => _out.takeBytes();
}

/// Deterministic [McpAppHostDeps] test double matching `FakeDeps` in
/// `McpAppHostTest.kt`.
final class _FakeDeps implements McpAppHostDeps {
  String? embedId = 'seat_map';
  String uri = 'ui://flights/seats';
  String server = 'flights';
  final List<void Function(McpAppResolution)> pendingResolves =
      <void Function(McpAppResolution)>[];
  final List<(String, String, String)> resolveCalls =
      <(String, String, String)>[];
  final List<String> resets = <String>[];
  final List<(String, String)> handledMessages = <(String, String)>[];
  McpAppBridgeOutcome nextOutcome = const McpAppBridgeOutcome(
    reply: '',
    actions: <ClientAction>[],
    toolCallId: '',
    event: '',
    height: null,
    openUrl: '',
    becameReady: false,
  );
  String nextToolReply = '';
  final List<String> notifications = <String>[];
  final List<(String, String, Map<String, String>)> embedActionCalls =
      <(String, String, Map<String, String>)>[];
  final List<ClientAction> ranActions = <ClientAction>[];
  final List<(String, String, String?, String?)> slotWrites =
      <(String, String, String?, String?)>[];
  final List<bool> suspenseMarks = <bool>[];
  int errorBoundaryMarks = 0;
  final List<String> openedUrls = <String>[];
  final List<McpAppDocument> loadedDocs = <McpAppDocument>[];
  final List<(McpAppDocument, bool)> replacedDocs = <(McpAppDocument, bool)>[];
  final List<(String, String)> delivered = <(String, String)>[];
  final List<double> heights = <double>[];
  void Function()? handshakeFire;
  int handshakeCancels = 0;
  int _tokenSeq = 0;

  @override
  String? readEmbedId() => embedId;

  @override
  String resolveUri(String id) => uri;

  @override
  String resolveServer(String id) => server;

  @override
  void resolve(
    String id,
    String uri,
    String server,
    void Function(McpAppResolution resolution) onDone,
  ) {
    resolveCalls.add((id, uri, server));
    pendingResolves.add(onDone);
  }

  @override
  void resetSession(String id) => resets.add(id);

  @override
  McpAppBridgeOutcome handleMessage(String id, String message) {
    handledMessages.add((id, message));
    return nextOutcome;
  }

  @override
  String toolResultReply(String id, String callId, String event) =>
      nextToolReply;

  @override
  List<String> pollNotifications(String id) {
    final copy = List<String>.of(notifications);
    notifications.clear();
    return copy;
  }

  @override
  void runEmbedActions(String id, String trigger, Map<String, String> event) {
    embedActionCalls.add((id, trigger, event));
  }

  @override
  void runAction(ClientAction action) => ranActions.add(action);

  @override
  void writeSlotState(String id, String status, String? error, String? kind) {
    slotWrites.add((id, status, error, kind));
  }

  @override
  void markSuspense(bool suspended) => suspenseMarks.add(suspended);

  @override
  bool markErrorBoundary() {
    errorBoundaryMarks += 1;
    return true;
  }

  @override
  void openExternalUrl(String url) => openedUrls.add(url);

  @override
  McpAppCancellable scheduleHandshakeTimeout(
    int delayMs,
    void Function() onFire,
  ) {
    handshakeFire = onFire;
    return _FakeCancellable(() {
      handshakeCancels += 1;
      if (identical(handshakeFire, onFire)) {
        handshakeFire = null;
      }
    });
  }

  void fireHandshakeTimeout() {
    final cb = handshakeFire;
    handshakeFire = null;
    cb?.call();
  }

  @override
  String newToken() {
    _tokenSeq += 1;
    return 'tok$_tokenSeq';
  }

  @override
  void onDocumentLoaded(McpAppDocument doc) => loadedDocs.add(doc);

  @override
  void onDocumentReplaced(McpAppDocument doc, {required bool teardown}) {
    replacedDocs.add((doc, teardown));
  }

  @override
  void deliverToFrame(McpAppDocument doc, String message) {
    delivered.add((doc.token, message));
  }

  @override
  void onHeightChanged(double heightDp) => heights.add(heightDp);
}

final class _FakeCancellable implements McpAppCancellable {
  _FakeCancellable(this._onCancel);
  final void Function() _onCancel;

  @override
  void cancel() => _onCancel();
}

/// Test [McpAppFrame] recording loaded documents, delivered messages, heights,
/// and teardowns.
final class _RecordingFrame implements McpAppFrame {
  _RecordingFrame(this.controller);

  final McpAppController controller;
  final List<McpAppDocument> loaded = <McpAppDocument>[];
  final List<String> delivered = <String>[];
  final List<double> heights = <double>[];
  bool destroyed = false;

  @override
  void load(McpAppDocument doc) {
    loaded.add(doc);
    controller.onPageFinished(doc);
  }

  @override
  void deliver(McpAppDocument doc, String message) {
    delivered.add(message);
  }

  @override
  void setHeight(double heightDp) {
    heights.add(heightDp);
  }

  @override
  void destroy() {
    destroyed = true;
  }

  void postFromGuest(Map<String, Object?> rpc) {
    final doc = loaded.last;
    controller.onMessage(doc, '${doc.token}\n${jsonEncode(rpc)}');
  }
}

Widget _wrapViewport(Widget child) => Directionality(
  textDirection: TextDirection.ltr,
  child: MediaQuery(
    data: const MediaQueryData(size: Size(400, 600)),
    child: child,
  ),
);

void main() {
  tearDown(() {
    McpAppHost.frameFactory = null;
    McpAppHost.externalUrlOpener = null;
    McpAppResolver.override = null;
    McpAppHttp.fetcher = null;
    HostFunctionRegistry.clear();
  });

  group('Phase P5 — MCP App Host (G10, G11)', () {
    test('buffersDecode: decodes embeds, resolution, bridge outcome, and notifications', () {
      final embedsBuf =
          (_CursorWriter()
                ..writeInt32(2)
                ..writeStr('seat_map')
                ..writeStr('flights')
                ..writeStr('inline')
                ..writeStr('chart')
                ..writeStr('')
                ..writeStr('pip'))
              .toBytes();
      expect(
        McpAppCodec.decodeEmbeds(embedsBuf),
        equals(const <McpAppEmbedInfo>[
          McpAppEmbedInfo(
            id: 'seat_map',
            server: 'flights',
            displayMode: 'inline',
          ),
          McpAppEmbedInfo(id: 'chart', server: '', displayMode: 'pip'),
        ]),
      );

      final resBuf =
          (_CursorWriter()
                ..writeBool(true)
                ..writeStr('')
                ..writeStr('<!doctype html><p>hi</p>')
                ..writeStr('clipboard-write')
                ..writeStr('')
                ..writeStr(''))
              .toBytes();
      expect(
        McpAppCodec.decodeResolution(resBuf),
        equals(
          const McpAppResolution(
            ok: true,
            url: '',
            html: '<!doctype html><p>hi</p>',
            allow: 'clipboard-write',
            error: '',
            kind: '',
          ),
        ),
      );

      final outcomeBuf =
          (_CursorWriter()
                ..writeStr('{"jsonrpc":"2.0","id":1,"result":{}}')
                ..writeInt32(0)
                ..writeStr('7')
                ..writeStr('{"name":"pick"}')
                ..writeFloat64(480.0)
                ..writeStr('https://example.com/help')
                ..writeBool(true))
              .toBytes();
      final outcome = McpAppCodec.decodeBridgeOutcome(outcomeBuf);
      expect(outcome.reply, '{"jsonrpc":"2.0","id":1,"result":{}}');
      expect(outcome.actions, isEmpty);
      expect(outcome.toolCallId, '7');
      expect(outcome.event, '{"name":"pick"}');
      expect(outcome.height, 480.0);
      expect(outcome.openUrl, 'https://example.com/help');
      expect(outcome.becameReady, isTrue);

      final noHeightBuf =
          (_CursorWriter()
                ..writeStr('')
                ..writeInt32(0)
                ..writeStr('')
                ..writeStr('')
                ..writeFloat64(-1.0)
                ..writeStr('')
                ..writeBool(false))
              .toBytes();
      expect(McpAppCodec.decodeBridgeOutcome(noHeightBuf).height, isNull);

      final notesBuf =
          (_CursorWriter()
                ..writeInt32(2)
                ..writeStr('{"jsonrpc":"2.0","method":"a"}')
                ..writeStr('{"jsonrpc":"2.0","method":"b"}'))
              .toBytes();
      expect(
        McpAppCodec.decodeNotifications(notesBuf),
        equals(const <String>[
          '{"jsonrpc":"2.0","method":"a"}',
          '{"jsonrpc":"2.0","method":"b"}',
        ]),
      );

      expect(McpAppCodec.decodeEmbeds(Uint8List(0)), isEmpty);
      expect(McpAppCodec.decodeResolution(Uint8List(0)).ok, isFalse);
      expect(
        McpAppCodec.decodeResolution(Uint8List.fromList(<int>[1, 2])).ok,
        isFalse,
      );
      expect(McpAppCodec.decodeNotifications(Uint8List(0)), isEmpty);
    });

    test('scriptsCarryDataNotCode: validates shim script, delivery script, permissions, and origins', () {
      final shim = mcpAppShimScript('__AetherMcpBridge', 'deadbeef01');
      expect(shim, contains('if(window.top!==window)return;'));
      expect(shim, contains("delete window['__AetherMcpBridge']"));
      expect(
        shim,
        contains(
          "Object.defineProperty(window,'__AE_MCP_NATIVE_HOST__',"
          '{value:true,configurable:false,writable:false})',
        ),
      );
      expect(shim, contains("m.jsonrpc==='2.0'"));
      expect(shim, contains("port.postMessage('deadbeef01\\n'+s)"));

      expect(
        () => mcpAppShimScript("bad'name", 'deadbeef'),
        throwsArgumentError,
      );
      expect(
        () => mcpAppShimScript('__AetherMcpBridge', 'bad-token'),
        throwsArgumentError,
      );

      expect(mcpAppDeliverScript(''), isNull);
      expect(mcpAppDeliverScript('not json'), isNull);
      final deliver = mcpAppDeliverScript(
        '{"jsonrpc":"2.0","id":1,"result":{"line":"a\u2028b\u2029c","quote":"\'x\'"}}',
      );
      expect(deliver, isNotNull);
      expect(deliver, isNot(contains('\u2028')));
      expect(deliver, isNot(contains('\u2029')));
      expect(deliver, contains(r'\u2028'));
      expect(deliver, contains(r'\u2029'));
      expect(
        deliver,
        startsWith("window.dispatchEvent(new MessageEvent('message',{data:"),
      );
      expect(deliver, endsWith(',source:window}));'));

      expect(
        mcpAppAllowFeatures(
          'camera; microphone \'none\'; geolocation; clipboard-write',
        ),
        equals(const <String>{'camera', 'microphone', 'clipboard-write'}),
      );
      expect(
        mcpAppGrantedResources(
          'camera',
          const <String>['CAMERA', 'MIC', 'OTHER'],
          cameraResource: 'CAMERA',
          micResource: 'MIC',
        ),
        equals(const <String>['CAMERA']),
      );
      expect(
        mcpAppGrantedResources(
          '',
          const <String>['CAMERA', 'MIC'],
          cameraResource: 'CAMERA',
          micResource: 'MIC',
        ),
        isEmpty,
      );

      expect(
        mcpAppHttpOrigin('https://Widgets.Example.com:8443/app/index.html?x=1'),
        equals('https://widgets.example.com:8443'),
      );
      expect(
        mcpAppHttpOrigin('https://widgets.example.com:443/app'),
        equals('https://widgets.example.com'),
      );
      expect(
        mcpAppHttpOrigin('http://widgets.example.com:80/app'),
        equals('http://widgets.example.com'),
      );
      expect(mcpAppHttpOrigin('javascript:alert(1)'), isNull);
      expect(mcpAppHttpOrigin('https://user:pass@example.com/'), isNull);
    });

    test('slotRolesDecideWhatRenders: resolves SOLE, HTML_CONTENT, AETHER_CONTENT, and HOST', () {
      expect(isValidMcpAppEmbedId('seat_map-1'), isTrue);
      expect(isValidMcpAppEmbedId(''), isFalse);
      expect(isValidMcpAppEmbedId('bad.id'), isFalse);
      expect(isValidMcpAppEmbedId('bad/id'), isFalse);

      expect(
        mcpAppSlotMode(true, mcpAppSlotRoleSole, 'seat_map'),
        equals(McpAppSlotMode.frame),
      );
      expect(
        mcpAppSlotMode(true, mcpAppSlotRoleHtmlContent, 'e-1'),
        equals(McpAppSlotMode.frame),
      );
      expect(
        mcpAppSlotMode(true, mcpAppSlotRoleAetherContent, 'e1'),
        equals(McpAppSlotMode.nothing),
      );
      expect(
        mcpAppSlotMode(true, mcpAppSlotRoleHost, 'e1'),
        equals(McpAppSlotMode.ordinary),
      );
      expect(
        mcpAppSlotMode(true, mcpAppSlotRoleUnspecified, 'e1'),
        equals(McpAppSlotMode.ordinary),
      );
      expect(
        mcpAppSlotMode(true, mcpAppSlotRoleSole, 'bad.id'),
        equals(McpAppSlotMode.ordinary),
      );
      expect(
        mcpAppSlotMode(false, mcpAppSlotRoleSole, 'e1'),
        equals(McpAppSlotMode.ordinary),
      );
    });

    test('successWritesSlotStateAndRunsOnLoad: suspends first load, settles on ready, and delivers notifications', () {
      final d = _FakeDeps();
      final ctrl = McpAppController(d)..sync();

      expect(
        d.resolveCalls,
        equals(const <(String, String, String)>[
          ('seat_map', 'ui://flights/seats', 'flights'),
        ]),
      );
      expect(d.suspenseMarks, equals(const <bool>[true]));
      expect(
        d.slotWrites,
        equals(const <(String, String, String?, String?)>[
          ('seat_map', 'loading', null, null),
        ]),
      );

      d.pendingResolves.removeAt(0)(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<!doctype html><p>seats</p>',
          allow: 'clipboard-write',
          error: '',
          kind: '',
        ),
      );
      expect(d.loadedDocs, hasLength(1));
      final doc = d.loadedDocs.single;
      expect(doc.token, 'tok1');
      expect(doc.baseUrl, 'https://aether-mcp.invalid/');
      expect(d.heights, equals(const <double>[mcpAppDefaultHeight]));
      expect(d.handshakeFire, isNotNull);
      expect(d.suspenseMarks, equals(const <bool>[true, false]));
      expect(d.slotWrites.last, equals(('seat_map', 'ready', null, null)));
      expect(d.embedActionCalls, hasLength(1));
      expect(d.embedActionCalls.single.$1, 'seat_map');
      expect(d.embedActionCalls.single.$2, 'onLoad');
      expect(
        d.embedActionCalls.single.$3,
        equals(const <String, String>{'format': 'html', 'embedId': 'seat_map'}),
      );

      // Completing `ui/notifications/initialized` marks the bridge ready and
      // flushes queued notifications.
      d.nextOutcome = const McpAppBridgeOutcome(
        reply: '',
        actions: <ClientAction>[],
        toolCallId: '',
        event: '',
        height: null,
        openUrl: '',
        becameReady: true,
      );
      d.notifications.add(
        '{"jsonrpc":"2.0","method":"ui/notifications/tool-input","params":{}}',
      );
      ctrl.onMessage(
        doc,
        'tok1\n{"jsonrpc":"2.0","method":"ui/notifications/initialized"}',
      );
      expect(
        d.delivered,
        equals(const <(String, String)>[
          (
            'tok1',
            '{"jsonrpc":"2.0","method":"ui/notifications/tool-input","params":{}}',
          ),
        ]),
      );
      expect(d.handshakeFire, isNull);

      // Subsequent syncs deliver reactive notifications without re-resolving.
      d.notifications.add(
        '{"jsonrpc":"2.0","method":"ui/notifications/host-context-changed"}',
      );
      ctrl.sync();
      expect(d.resolveCalls, hasLength(1));
      expect(d.delivered, hasLength(2));

      // Changing the URI resolves again without re-suspending (first-load only),
      // and sends teardown to the previous document once the new one loads.
      d.uri = 'ui://flights/seats-v2';
      ctrl.sync();
      expect(d.resolveCalls, hasLength(2));
      expect(d.suspenseMarks, equals(const <bool>[true, false]));
      d.pendingResolves.removeAt(0)(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>v2</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );
      expect(d.replacedDocs, equals(<(McpAppDocument, bool)>[(doc, true)]));
      expect(d.loadedDocs.last.token, 'tok2');
    });

    test('failuresWriteSlotStateRunOnErrorAndReachTheBoundary: handles empty/non-ui URI and resolver failures', () {
      final d = _FakeDeps()..uri = 'https://not-a-ui-uri';
      final ctrl = McpAppController(d)..sync();

      expect(d.resolveCalls, isEmpty);
      expect(
        d.slotWrites.last,
        equals((
          'seat_map',
          'error',
          'Not a ui:// resource URI: https://not-a-ui-uri',
          'resolve',
        )),
      );
      expect(d.embedActionCalls.single.$2, 'onError');
      expect(
        d.embedActionCalls.single.$3,
        equals(const <String, String>{
          'error': 'Not a ui:// resource URI: https://not-a-ui-uri',
          'message': 'Not a ui:// resource URI: https://not-a-ui-uri',
          'kind': 'resolve',
          'embedId': 'seat_map',
        }),
      );
      expect(d.errorBoundaryMarks, 1);
      expect(d.suspenseMarks, equals(const <bool>[true, false]));

      // Syncing again with the same failing key does not retry until the URI changes.
      final writesCount = d.slotWrites.length;
      ctrl.sync();
      expect(d.slotWrites, hasLength(writesCount));

      d.uri = 'ui://flights/bad';
      ctrl.sync();
      expect(d.resolveCalls, hasLength(1));
      d.pendingResolves.removeAt(0)(
        const McpAppResolution.failure(
          'Unknown MCP server: flights',
          'resolve',
        ),
      );
      expect(
        d.slotWrites.last,
        equals(('seat_map', 'error', 'Unknown MCP server: flights', 'resolve')),
      );
      expect(d.errorBoundaryMarks, 2);
    });

    test('aStaleResolutionIsDropped: drops out-of-order stale resolution', () {
      final d = _FakeDeps();
      final ctrl = McpAppController(d)..sync();
      d.uri = 'ui://flights/second';
      ctrl.sync();
      expect(d.pendingResolves, hasLength(2));

      final r1 = d.pendingResolves.removeAt(0);
      final r2 = d.pendingResolves.removeAt(0);
      r2(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>second</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );
      r1(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>first</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );

      expect(d.loadedDocs, hasLength(1));
      expect(d.loadedDocs.single.html, '<p>second</p>');
    });

    test('bridgeOutcomesAreApplied: enforces capability token, replies, height, openUrl, and tool calls', () {
      final d = _FakeDeps();
      final ctrl = McpAppController(d)..sync();
      d.pendingResolves.removeAt(0)(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>app</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );
      final doc = d.loadedDocs.single;

      // Messages with a wrong or missing capability token are ignored.
      ctrl.onMessage(
        doc,
        'wrong\n{"jsonrpc":"2.0","id":1,"method":"ui/initialize"}',
      );
      ctrl.onMessage(doc, '{"jsonrpc":"2.0","id":1,"method":"ui/initialize"}');
      expect(d.handledMessages, isEmpty);

      d.nextOutcome = const McpAppBridgeOutcome(
        reply: '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2026-01-26"}}',
        actions: <ClientAction>[],
        toolCallId: '9',
        event: '{"name":"book"}',
        height: 512.0,
        openUrl: 'https://flights.example/help',
        becameReady: false,
      );
      d.nextToolReply = '{"jsonrpc":"2.0","id":9,"result":{"content":[{"type":"text","text":"ok"}]}}';
      ctrl.onMessage(
        doc,
        'tok1\n{"jsonrpc":"2.0","id":9,"method":"tools/call"}',
      );

      expect(d.handledMessages, hasLength(1));
      expect(
        d.delivered,
        equals(const <(String, String)>[
          (
            'tok1',
            '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2026-01-26"}}',
          ),
          (
            'tok1',
            '{"jsonrpc":"2.0","id":9,"result":{"content":[{"type":"text","text":"ok"}]}}',
          ),
        ]),
      );
      expect(d.heights.last, 512.0);
      expect(
        d.openedUrls,
        equals(const <String>['https://flights.example/help']),
      );
    });

    test('handshakeTimesOutUnlessTheAppInitializes: fails with handshake kind on timeout', () {
      final d = _FakeDeps();
      final ctrl = McpAppController(d)..sync();
      d.pendingResolves.removeAt(0)(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>silent</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );
      final doc = d.loadedDocs.single;

      d.fireHandshakeTimeout();
      expect(
        d.slotWrites.last,
        equals((
          'seat_map',
          'error',
          'MCP App did not complete the initialization handshake before the timeout.',
          'handshake',
        )),
      );
      expect(d.embedActionCalls.last.$2, 'onError');
      expect(d.embedActionCalls.last.$3['kind'], equals('handshake'));
      expect(d.replacedDocs, equals(<(McpAppDocument, bool)>[(doc, false)]));
      expect(d.errorBoundaryMarks, 1);

      // Late messages from the timed-out document are ignored.
      d.nextOutcome = const McpAppBridgeOutcome(
        reply: '',
        actions: <ClientAction>[],
        toolCallId: '',
        event: '',
        height: null,
        openUrl: '',
        becameReady: true,
      );
      ctrl.onMessage(
        doc,
        'tok1\n{"jsonrpc":"2.0","method":"ui/notifications/initialized"}',
      );
      expect(d.slotWrites.last.$2, 'error');
    });

    test('aCrashFailsTheEmbedAndDisposeTearsDown: handles render process crash and controller dispose', () {
      final d = _FakeDeps();
      final ctrl = McpAppController(d)..sync();
      d.pendingResolves.removeAt(0)(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>app</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );
      final doc = d.loadedDocs.single;

      ctrl.onRenderProcessGone(doc);
      expect(
        d.slotWrites.last,
        equals((
          'seat_map',
          'error',
          "The app's web view process went away.",
          'crashed',
        )),
      );
      expect(d.errorBoundaryMarks, 1);

      // Load a second URI, then dispose: teardown is sent and session is reset.
      d.uri = 'ui://flights/v2';
      ctrl.sync();
      d.pendingResolves.removeAt(0)(
        const McpAppResolution(
          ok: true,
          url: '',
          html: '<p>v2</p>',
          allow: '',
          error: '',
          kind: '',
        ),
      );
      final doc2 = d.loadedDocs.last;
      final resetsBefore = d.resets.length;
      ctrl.dispose();
      expect(d.replacedDocs.last, equals((doc2, true)));
      expect(d.resets.length, greaterThan(resetsBefore));
    });

    test(
      'slotStateIsWrittenToTheStore: seeds and updates mcp_apps.<id>.* keys',
      () {
        final store = StateStore();
        addTearDown(store.dispose);

        writeMcpAppSlotState(store, 'seat_map', 'loading', null, null);
        expect(store.getString('mcp_apps.seat_map.status'), 'loading');
        expect(store.getString('mcp_apps.seat_map.format'), 'html');
        expect(store.getString('mcp_apps.seat_map.error'), isNull);
        expect(store.getString('mcp_apps.seat_map.kind'), isNull);

        writeMcpAppSlotState(store, 'seat_map', 'error', 'boom', 'resolve');
        expect(store.getString('mcp_apps.seat_map.status'), 'error');
        expect(store.getString('mcp_apps.seat_map.error'), 'boom');
        expect(store.getString('mcp_apps.seat_map.kind'), 'resolve');

        writeMcpAppSlotState(store, 'seat_map', 'ready', null, null);
        expect(store.getString('mcp_apps.seat_map.status'), 'ready');
        expect(store.getString('mcp_apps.seat_map.error'), isNull);
        expect(store.getString('mcp_apps.seat_map.kind'), isNull);
      },
    );

    test('coreBridgeThroughFfi: drives SEP-1865 handshake, tool calls, and notifications over C ABI', () {
      final ctrl = RuntimeController();
      addTearDown(ctrl.dispose);

      ctrl.stateStore.setString('q', 'SFO');
      ctrl.stateStore.setString('res', '12A');

      final layoutBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'mcp_ffi_test',
        'mcp_app_embeds': <Object?>[
          <String, Object?>{
            'id': 'seat_map',
            'server': 'flights',
            'resource_uri': 'ui://flights/seats',
            'display_mode': 'inline',
            'input_expr': <String, Object?>{'ident': 'q'},
            'result_expr': <String, Object?>{'ident': 'res'},
            'tool_call_result_expr': <String, Object?>{'ident': 'tool_out'},
            'actions': <Object?>[
              <String, Object?>{
                'trigger': 'onLoad',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'loaded_embed',
                    'value_expr': <String, Object?>{'ident': r'$event.embedId'},
                  },
                ],
              },
              <String, Object?>{
                'trigger': 'onToolCall',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'called_tool',
                    'value_expr': <String, Object?>{'ident': r'$event.name'},
                  },
                ],
              },
            ],
          },
        ],
        'root': <String, Object?>{
          'type': 'NODE_TYPE_HTML',
          'id': 'slot',
          'mcp_app_slot': <String, Object?>{
            'embed_id': 'seat_map',
            'role': 'SOLE',
          },
        },
      });
      ctrl.loadLayoutBytes(layoutBytes);

      final tree = ctrl.tree;
      expect(tree.mcpAppHasEmbeds, isTrue);
      expect(
        McpAppCodec.decodeEmbeds(tree.mcpAppEmbeds()),
        equals(const <McpAppEmbedInfo>[
          McpAppEmbedInfo(
            id: 'seat_map',
            server: 'flights',
            displayMode: 'inline',
          ),
        ]),
      );
      expect(ctrl.stateStore.getString('mcp_apps.seat_map.status'), 'loading');
      expect(ctrl.stateStore.getString('mcp_apps.seat_map.format'), 'html');
      expect(
        tree.mcpAppUri('seat_map', ctrl.stateStore.nativePtr),
        'ui://flights/seats',
      );
      expect(
        mcpAppResolveRequestUrl(
          'https://app.example.com/flight',
          'ui://flights/seats',
          'flights',
        ),
        'https://app.example.com/_aether/api/v1/mcp_apps/resolve'
        '?uri=ui%3A%2F%2Fflights%2Fseats&server=flights&accept=html',
      );

      final htmlRes = McpAppCodec.decodeResolution(
        mcpAppValidateResolution(
          '{"format":"html","html":"<!doctype html><p>ok</p>","trusted":true,'
              '"meta":{"permissions":["camera","clipboardWrite"]}}',
          200,
          'https://app.example.com',
          fromHostFunction: false,
        ),
      );
      expect(htmlRes.ok, isTrue);
      expect(htmlRes.html, '<!doctype html><p>ok</p>');
      expect(htmlRes.allow, 'camera; clipboard-write');

      // `mcp.readResource` (`fromHostFunction: true`) never trusts `trusted: true`
      // and rejects non-http(s) URLs.
      final untrustedHostFn = McpAppCodec.decodeResolution(
        mcpAppValidateResolution(
          '{"format":"html","html":"<!doctype html><p>ok</p>","trusted":true,'
              '"meta":{"permissions":["camera"]}}',
          200,
          'https://app.example.com',
          fromHostFunction: true,
        ),
      );
      expect(untrustedHostFn.ok, isTrue);
      expect(untrustedHostFn.allow, isEmpty);

      final rejectedUrl = McpAppCodec.decodeResolution(
        mcpAppValidateResolution(
          '{"format":"html","url":"javascript:alert(1)"}',
          200,
          'https://app.example.com',
          fromHostFunction: true,
        ),
      );
      expect(rejectedUrl.ok, isFalse);
      expect(rejectedUrl.kind, 'policy');

      // SEP-1865 handshake: `ui/initialize` -> `ui/notifications/initialized`.
      final initOutcome = McpAppCodec.decodeBridgeOutcome(
        tree.mcpAppHandleMessage(
          'seat_map',
          '{"jsonrpc":"2.0","id":1,"method":"ui/initialize","params":{}}',
          'light',
          '0.1.0',
        ),
      );
      expect(initOutcome.reply, contains('"protocolVersion":"2026-01-26"'));
      expect(initOutcome.becameReady, isFalse);

      final readyOutcome = McpAppCodec.decodeBridgeOutcome(
        tree.mcpAppHandleMessage(
          'seat_map',
          '{"jsonrpc":"2.0","method":"ui/notifications/initialized"}',
          'light',
          '0.1.0',
        ),
      );
      expect(readyOutcome.becameReady, isTrue);
      final initialNotes = McpAppCodec.decodeNotifications(
        tree.mcpAppPendingNotifications(
          'seat_map',
          ctrl.stateStore.nativePtr,
          'light',
        ),
      );
      expect(initialNotes, hasLength(2));
      expect(initialNotes[0], contains('"ui/notifications/tool-input"'));
      expect(initialNotes[0], contains('"SFO"'));
      expect(initialNotes[1], contains('"ui/notifications/tool-result"'));
      expect(initialNotes[1], contains('"12A"'));

      // `tools/call` produces an action with `$event` bound and a formatted reply.
      ctrl.stateStore.setString('tool_out', 'seat-selected');
      final callOutcome = McpAppCodec.decodeBridgeOutcome(
        tree.mcpAppHandleMessage(
          'seat_map',
          '{"jsonrpc":"2.0","id":2,"method":"tools/call",'
              '"params":{"name":"select_seat","arguments":{"seat":"12A"}}}',
          'light',
          '0.1.0',
        ),
      );
      expect(callOutcome.toolCallId, '2');
      expect(callOutcome.actions, hasLength(1));
      final reply = tree.mcpAppCompleteToolCall(
        'seat_map',
        ctrl.stateStore.nativePtr,
        callOutcome.toolCallId,
        callOutcome.event,
      );
      expect(reply, contains('"seat-selected"'));

      // `ui/open-link` accepts https and rejects javascript:.
      expect(
        McpAppCodec.decodeBridgeOutcome(
          tree.mcpAppHandleMessage(
            'seat_map',
            '{"jsonrpc":"2.0","id":3,"method":"ui/open-link",'
                '"params":{"url":"https://example.com"}}',
            'light',
            '0.1.0',
          ),
        ).openUrl,
        'https://example.com',
      );
      expect(
        McpAppCodec.decodeBridgeOutcome(
          tree.mcpAppHandleMessage(
            'seat_map',
            '{"jsonrpc":"2.0","id":4,"method":"ui/open-link",'
                '"params":{"url":"javascript:alert(1)"}}',
            'light',
            '0.1.0',
          ),
        ).openUrl,
        isEmpty,
      );

      // `ui/notifications/size-changed` clamps to `mcpAppMaxHeight`.
      expect(
        McpAppCodec.decodeBridgeOutcome(
          tree.mcpAppHandleMessage(
            'seat_map',
            '{"jsonrpc":"2.0","method":"ui/notifications/size-changed",'
                '"params":{"height":99999}}',
            'light',
            '0.1.0',
          ),
        ).height,
        mcpAppMaxHeight,
      );

      // Theme change emits `ui/notifications/host-context-changed`.
      ctrl.stateStore.setString('sys.theme', 'dark');
      final themeNotes = McpAppCodec.decodeNotifications(
        tree.mcpAppPendingNotifications(
          'seat_map',
          ctrl.stateStore.nativePtr,
          'dark',
        ),
      );
      expect(themeNotes, hasLength(1));
      expect(
        themeNotes.single,
        contains('"ui/notifications/host-context-changed"'),
      );

      expect(
        tree.mcpAppResetSession('seat_map'),
        contains('"ui/resource-teardown"'),
      );
      expect(
        McpAppCodec.decodeNotifications(
          tree.mcpAppPendingNotifications(
            'seat_map',
            ctrl.stateStore.nativePtr,
            'dark',
          ),
        ),
        isEmpty,
      );
    });

    testWidgets('resolverAndHostFunctionOverride: resolves via mcp.readResource and HTTP, '
        'executes bridge actions, and hides AETHER_CONTENT', (tester) async {
      final ctrl = RuntimeController();
      addTearDown(ctrl.dispose);
      ctrl.actionDispatcher.currentOrigin = 'https://host.example.com';

      Map<String, String>? seenArgs;
      HostFunctionRegistry.register('mcp.readResource', (
        instanceId,
        args,
        payload,
        payloadType,
      ) async {
        seenArgs = args;
        return Uint8List.fromList(
          utf8.encode(
            '{"format":"html","html":"<!doctype html><p>from-host-fn</p>",'
            '"trusted":true,"meta":{"permissions":["camera"]}}',
          ),
        );
      });

      final res1 = await McpAppResolver.resolve(
        controller: ctrl,
        embedId: 'seat_map',
        uri: 'ui://flights/seats',
        server: 'flights',
      );
      expect(res1.ok, isTrue);
      expect(res1.html, '<!doctype html><p>from-host-fn</p>');
      expect(res1.allow, isEmpty);
      expect(seenArgs?['server'], 'flights');
      expect(seenArgs?['uri'], 'ui://flights/seats');
      expect(seenArgs?['accept'], '["html"]');
      expect(seenArgs?['embedId'], 'seat_map');

      // `mcp.readResource` returning a non-http(s) URL must be rejected.
      HostFunctionRegistry.register('mcp.readResource', (
        instanceId,
        args,
        payload,
        payloadType,
      ) async {
        return Uint8List.fromList(
          utf8.encode('{"format":"html","url":"javascript:alert(1)"}'),
        );
      });
      final rejected = await McpAppResolver.resolve(
        controller: ctrl,
        embedId: 'seat_map',
        uri: 'ui://flights/seats',
        server: 'flights',
      );
      expect(rejected.ok, isFalse);
      expect(rejected.kind, 'policy');
      HostFunctionRegistry.unregister('mcp.readResource');

      // Without `mcp.readResource`, falls back to HTTP GET resolver endpoint.
      String? requestedUrl;
      McpAppHttp.fetcher = (url, headers) async {
        requestedUrl = url;
        return (
          statusCode: 200,
          body:
              '{"format":"html","html":"<!doctype html><p>from-http</p>",'
              '"trusted":true,"meta":{"permissions":["clipboardWrite"]}}',
        );
      };
      final resHttp = await McpAppResolver.resolve(
        controller: ctrl,
        embedId: 'seat_map',
        uri: 'ui://flights/seats',
        server: 'flights',
      );
      expect(resHttp.ok, isTrue);
      expect(resHttp.html, '<!doctype html><p>from-http</p>');
      expect(resHttp.allow, 'clipboard-write');
      expect(
        requestedUrl,
        'https://host.example.com/_aether/api/v1/mcp_apps/resolve'
        '?uri=ui%3A%2F%2Fflights%2Fseats&server=flights&accept=html',
      );

      // Mount a full widget tree with an MCP App slot and an AETHER_CONTENT
      // sibling, driving the bridge through a recording frame.
      _RecordingFrame? frame;
      McpAppHost.frameFactory = (mcpCtrl) {
        frame = _RecordingFrame(mcpCtrl);
        return frame!;
      };
      final openedUrls = <String>[];
      McpAppHost.externalUrlOpener = openedUrls.add;

      ctrl.stateStore.setString('input_q', 'NYC');
      final layoutBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'mcp_widget_test',
        'mcp_app_embeds': <Object?>[
          <String, Object?>{
            'id': 'seat_map',
            'server': 'flights',
            'resource_uri': 'ui://flights/seats',
            'display_mode': 'inline',
            'input_expr': <String, Object?>{'ident': 'input_q'},
            'tool_call_result_expr': <String, Object?>{'ident': 'tool_arg'},
            'actions': <Object?>[
              <String, Object?>{
                'trigger': 'onLoad',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'loaded_id',
                    'value_expr': <String, Object?>{'ident': r'$event.embedId'},
                  },
                ],
              },
              <String, Object?>{
                'trigger': 'onToolCall',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'tool_arg',
                    'value_expr': <String, Object?>{
                      'ident': r'$event.arguments.seat',
                    },
                  },
                ],
              },
              <String, Object?>{
                'trigger': 'onMessage',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'msg_text',
                    'value_expr': <String, Object?>{
                      'ident': r'$event.content.text',
                    },
                  },
                ],
              },
              <String, Object?>{
                'trigger': 'onContextUpdate',
                'commands': <Object?>[
                  <String, Object?>{
                    'type': 'SET_STATE',
                    'key': 'ctx_seat',
                    'value_expr': <String, Object?>{
                      'ident': r'$event.structuredContent.seat',
                    },
                  },
                ],
              },
            ],
          },
        ],
        'root': <String, Object?>{
          'type': 'NODE_TYPE_BOX',
          'id': 'root_box',
          'mcp_app_slot': <String, Object?>{
            'embed_id': 'seat_map',
            'role': 'HOST',
          },
          'children': <Object?>[
            <String, Object?>{
              'type': 'NODE_TYPE_HTML',
              'id': 'html_slot',
              'mcp_app_slot': <String, Object?>{
                'embed_id': 'seat_map',
                'role': 'HTML_CONTENT',
              },
            },
            <String, Object?>{
              'type': 'NODE_TYPE_BOX',
              'id': 'aether_branch',
              'mcp_app_slot': <String, Object?>{
                'embed_id': 'seat_map',
                'role': 'AETHER_CONTENT',
              },
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_TEXT',
                  'id': 'aether_hidden_txt',
                  'text': 'ShouldNeverRenderOn3aClient',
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
        _wrapViewport(UiViewportCanvas(controller: ctrl)),
      );
      await tester.pumpAndSettle();

      expect(
        find.text('ShouldNeverRenderOn3aClient', findRichText: true),
        findsNothing,
      );
      expect(frame, isNotNull);
      expect(frame!.loaded, hasLength(1));

      // Complete SEP-1865 handshake.
      frame!.postFromGuest(<String, Object?>{
        'jsonrpc': '2.0',
        'id': 1,
        'method': 'ui/initialize',
        'params': const <String, Object?>{},
      });
      frame!.postFromGuest(<String, Object?>{
        'jsonrpc': '2.0',
        'method': 'ui/notifications/initialized',
      });
      await tester.pump();

      expect(ctrl.stateStore.getString('mcp_apps.seat_map.status'), 'ready');
      expect(ctrl.stateStore.getString('loaded_id'), 'seat_map');
      expect(
        frame!.delivered.any(
          (m) => m.contains('"ui/notifications/tool-input"'),
        ),
        isTrue,
      );

      // `tools/call` runs `onToolCall` synchronously so `tool_call_result_expr`
      // sees the newly written `tool_arg` state value!
      frame!.postFromGuest(<String, Object?>{
        'jsonrpc': '2.0',
        'id': 2,
        'method': 'tools/call',
        'params': <String, Object?>{
          'name': 'pick_seat',
          'arguments': <String, Object?>{'seat': '14F'},
        },
      });
      await tester.pump();
      expect(ctrl.stateStore.getString('tool_arg'), '14F');
      expect(frame!.delivered.last, contains('"14F"'));

      // `ui/message` and `ui/update-model-context` dispatch their actions.
      frame!.postFromGuest(<String, Object?>{
        'jsonrpc': '2.0',
        'id': 3,
        'method': 'ui/message',
        'params': <String, Object?>{
          'role': 'user',
          'content': <String, Object?>{'type': 'text', 'text': 'Confirm 14F'},
        },
      });
      frame!.postFromGuest(<String, Object?>{
        'jsonrpc': '2.0',
        'id': 4,
        'method': 'ui/update-model-context',
        'params': <String, Object?>{
          'structuredContent': <String, Object?>{'seat': '14F'},
        },
      });
      frame!.postFromGuest(<String, Object?>{
        'jsonrpc': '2.0',
        'id': 5,
        'method': 'ui/open-link',
        'params': <String, Object?>{'url': 'https://flights.example/terms'},
      });
      await tester.pump();

      expect(ctrl.stateStore.getString('msg_text'), 'Confirm 14F');
      expect(ctrl.stateStore.getString('ctx_seat'), '14F');
      expect(
        openedUrls,
        equals(const <String>['https://flights.example/terms']),
      );

      // Reactive `input_expr` state updates push a new `tool-input` notification.
      final deliveredBefore = frame!.delivered.length;
      ctrl.stateStore.setString('input_q', 'LAX');
      await tester.pump();
      expect(frame!.delivered.length, greaterThan(deliveredBefore));
      expect(frame!.delivered.last, contains('"LAX"'));
    });

    testWidgets(
      'errorBoundaryResetReResolves: failed MCP App activates ERROR_BOUNDARY '
      'fallback and re-resolves when sys.error_boundaries is cleared',
      (tester) async {
        var attempts = 0;
        McpAppResolver.override = (embedId, uri, server) async {
          attempts += 1;
          if (attempts == 1) {
            return const McpAppResolution.failure(
              'first attempt failed',
              'resolve',
            );
          }
          return const McpAppResolution(
            ok: true,
            url: '',
            html: '<!doctype html><p>recovered</p>',
            allow: '',
            error: '',
            kind: '',
          );
        };

        McpAppHost.frameFactory = (mcpCtrl) {
          late final _RecordingFrame f;
          f = _RecordingFrame(mcpCtrl);
          return _AutoInitFrame(mcpCtrl, f);
        };

        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'eb_reset_test',
            'mcp_app_embeds': <Object?>[
              <String, Object?>{
                'id': 'app',
                'server': 'srv',
                'resource_uri': 'ui://srv/app',
                'display_mode': 'inline',
              },
            ],
            'root': <String, Object?>{
              'type': 'NODE_TYPE_BOX',
              'id': 'root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_ERROR_BOUNDARY',
                  'id': 'eb',
                  'children': <Object?>[
                    <String, Object?>{
                      'type': 'NODE_TYPE_HTML',
                      'id': 'slot',
                      'mcp_app_slot': <String, Object?>{
                        'embed_id': 'app',
                        'role': 'SOLE',
                      },
                    },
                    <String, Object?>{
                      'type': 'NODE_TYPE_FALLBACK',
                      'id': 'fb',
                      'children': <Object?>[
                        <String, Object?>{
                          'type': 'NODE_TYPE_BUTTON',
                          'id': 'retry',
                          'text': 'Retry',
                          'actions': <Object?>[
                            <String, Object?>{
                              'trigger': 'onTap',
                              'commands': <Object?>[
                                <String, Object?>{
                                  'type': 'SET_STATE',
                                  'key': 'sys.error_boundaries',
                                  'value': '',
                                },
                              ],
                            },
                          ],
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
          _wrapViewport(UiViewportCanvas(controller: ctrl)),
        );
        await tester.pumpAndSettle();

        expect(attempts, 1);
        expect(ctrl.stateStore.getString('mcp_apps.app.status'), 'error');
        expect(ctrl.stateStore.getString('sys.error_boundaries'), 'eb');
        expect(find.text('Retry', findRichText: true), findsOneWidget);

        await tester.tap(find.text('Retry', findRichText: true));
        await tester.pumpAndSettle();

        expect(attempts, 2);
        expect(ctrl.stateStore.getString('sys.error_boundaries'), isEmpty);
        expect(ctrl.stateStore.getString('mcp_apps.app.status'), 'ready');
        expect(find.text('Retry', findRichText: true), findsNothing);
      },
    );

    testWidgets(
      'suspenseSeedHoldsMcpAppPendingFromFirstFrame (W-1b): seeds SUSPENSE '
      'before first frame, hands off to mcp:<vp>:<id>, and settles on ready',
      (tester) async {
        final completer = Completer<McpAppResolution>();
        McpAppResolver.override = (embedId, uri, server) => completer.future;

        McpAppHost.frameFactory = _RecordingFrame.new;

        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'w1b_suspense_seed_test',
            'mcp_app_embeds': <Object?>[
              <String, Object?>{
                'id': 'app',
                'server': 'srv',
                'resource_uri': 'ui://srv/app',
                'display_mode': 'inline',
              },
            ],
            'root': <String, Object?>{
              'type': 'NODE_TYPE_BOX',
              'id': 'root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_SUSPENSE',
                  'id': 's',
                  'children': <Object?>[
                    <String, Object?>{
                      'type': 'NODE_TYPE_FALLBACK',
                      'id': 's_fb',
                      'children': <Object?>[
                        <String, Object?>{
                          'type': 'NODE_TYPE_TEXT',
                          'id': 's_fb_txt',
                          'text': 'Loading MCP App...',
                        },
                      ],
                    },
                    <String, Object?>{
                      'type': 'NODE_TYPE_HTML',
                      'id': 's_slot',
                      'mcp_app_slot': <String, Object?>{
                        'embed_id': 'app',
                        'role': 'SOLE',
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

        // Immediately after `loadLayoutBytes`, BEFORE the widget tree builds its
        // first frame, the core has seeded `s|seed:<vp>` and `sys.suspense_pending = "s"`.
        final vp = ctrl.viewportPtr;
        expect(ctrl.stateStore.getString('sys.suspense_pending'), 's');
        expect(ctrl.stateStore.getString('sys.suspense_sources'), 's|seed:$vp');

        await tester.pumpWidget(
          _wrapViewport(UiViewportCanvas(controller: ctrl)),
        );
        await tester.pump();

        // Once McpAppHtmlSlot mounts, it claims the suspense source as `s|mcp:<vp>:app`,
        // replacing the seed token while keeping `s` pending.
        expect(ctrl.stateStore.getString('sys.suspense_pending'), 's');
        expect(
          ctrl.stateStore.getString('sys.suspense_sources'),
          's|mcp:$vp:app',
        );
        expect(
          find.text('Loading MCP App...', findRichText: true),
          findsOneWidget,
        );

        // Resolve the document; per STATE_SEMANTICS.md §27 rule 1, the embed's
        // first resolution (`mcp_apps.<id>.status` leaving `loading`) settles
        // the `SUSPENSE` ancestor.
        completer.complete(
          const McpAppResolution(
            ok: true,
            url: '',
            html: '<!doctype html><p>ready</p>',
            allow: '',
            error: '',
            kind: '',
          ),
        );
        await tester.pumpAndSettle();

        expect(ctrl.stateStore.getString('sys.suspense_pending'), isEmpty);
        expect(ctrl.stateStore.getString('sys.suspense_sources'), isEmpty);
        expect(
          find.text('Loading MCP App...', findRichText: true),
          findsNothing,
        );
      },
    );
  });

  group('native .pb McpApp', () {
    tearDown(() {
      McpAppHttp.bytesFetcher = null;
      McpAppGuestTransport.fetcher = null;
      McpAppAetherSlot.debugGuests.clear();
    });

    test('validates aether resolutions, accept URLs, and connectDomains', () {
      final guestBytes = FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'guest',
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'g'},
      });
      final body = jsonEncode(<String, Object?>{
        'format': 'aether',
        'blob': base64Encode(guestBytes),
        'trusted': true,
        'meta': <String, Object?>{
          'prefersBorder': true,
          'csp': <String, Object?>{
            'connectDomains': <String>[
              'https://api.flights.example',
              'javascript:alert(1)',
            ],
          },
        },
      });
      final res = McpAppCodec.decodeResolutionWithAccept(
        mcpAppValidateResolutionWithAccept(
          body,
          200,
          'https://app.example.com',
          fromHostFunction: false,
          accept: 'aether,html',
        ),
      );
      expect(res.ok, isTrue);
      expect(res.format, 'aether');
      expect(res.pbBytes, guestBytes);
      expect(res.trusted, isTrue);
      expect(res.prefersBorder, isTrue);
      expect(res.connectDomains, const <String>['https://api.flights.example']);

      // `mcp.readResource` answers are never trusted.
      final fromHostFn = McpAppCodec.decodeResolutionWithAccept(
        mcpAppValidateResolutionWithAccept(
          body,
          200,
          'https://app.example.com',
          fromHostFunction: true,
          accept: 'aether',
        ),
      );
      expect(fromHostFn.ok, isTrue);
      expect(fromHostFn.trusted, isFalse);

      // An HTML-only embed rejects an aether answer with `kind: format`.
      final rejected = McpAppCodec.decodeResolutionWithAccept(
        mcpAppValidateResolutionWithAccept(
          body,
          200,
          'https://app.example.com',
          fromHostFunction: false,
        ),
      );
      expect(rejected.ok, isFalse);
      expect(rejected.kind, 'format');

      expect(
        mcpAppResolveRequestUrlWithAccept(
          'https://app.example.com/flight',
          'ui://flights/seats',
          'flights',
          'aether,html',
        ),
        'https://app.example.com/_aether/api/v1/mcp_apps/resolve'
        '?uri=ui%3A%2F%2Fflights%2Fseats&server=flights&accept=aether,html',
      );

      const domains = <String>['https://api.flights.example'];
      expect(
        mcpAppCheckConnectUrl('https://api.flights.example/v1/seats', domains),
        isTrue,
      );
      expect(mcpAppCheckConnectUrl('https://evil.example/x', domains), isFalse);
      expect(
        mcpAppCheckConnectUrl('https://api.flights.example/x', const []),
        isFalse,
      );
    });

    testWidgets(
      'mounts an isolated guest, bridges tools and messages, syncs mcp.*, '
      'enforces connectDomains, contains privileges, and never leaks agent '
      'tools',
      (tester) async {
        final guestBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'seat_map_guest',
            'initial_state': <String, Object?>{'confirmed_seat': 'none'},
            'agent_tools': <Object?>[
              <String, Object?>{
                'name': 'guest_secret_tool',
                'description': 'Must never leak to the host',
              },
            ],
            'lifecycle_scopes': <Object?>[
              <String, Object?>{
                'id': 'scope_teardown',
                'on_mount': <Object?>[
                  <String, Object?>{
                    'trigger': 'onMount',
                    'script_payload':
                        'Aether.mcpApp.onTeardown(function(){ '
                        "Aether.mcpApp.sendMessage('guest_teardown_fired'); "
                        '});',
                  },
                ],
              },
            ],
            'root': <String, Object?>{
              'type': 'NODE_TYPE_STACK',
              'id': 'guest_root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_TEXT',
                  'id': 'guest_title',
                  'text': 'Guest seat map',
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_BUTTON',
                  'id': 'book',
                  'text': 'Book',
                  'actions': <Object?>[
                    <String, Object?>{
                      'trigger': 'onTap',
                      'script_payload':
                          "Aether.mcpApp.callTool('book_seat', "
                          "{ seat: '14A' }).then(function(r){ "
                          'Aether.state.confirmed_seat = '
                          "typeof r === 'string' ? r : "
                          '((r.content && r.content[0] && '
                          "r.content[0].text) || 'ok'); });",
                    },
                  ],
                },
                <String, Object?>{
                  'type': 'NODE_TYPE_BUTTON',
                  'id': 'help',
                  'text': 'Help',
                  'actions': <Object?>[
                    <String, Object?>{
                      'trigger': 'onTap',
                      'commands': <Object?>[
                        <String, Object?>{
                          'type': 'NAVIGATE',
                          'screen_id': 'https://airline.example/help',
                        },
                      ],
                    },
                  ],
                },
              ],
            },
          },
        );

        var resolveCalls = 0;
        McpAppResolver.override = (embedId, uri, server) async {
          resolveCalls += 1;
          return McpAppResolution(
            ok: true,
            url: '',
            html: '',
            allow: '',
            error: '',
            kind: '',
            format: 'aether',
            pbBytes: guestBytes,
            prefersBorder: true,
            connectDomains: const <String>['https://api.flights.example'],
          );
        };
        final openedUrls = <String>[];
        McpAppHost.externalUrlOpener = openedUrls.add;
        var secretHostInvoked = false;
        HostFunctionRegistry.register('secret_host_fn', (_, _, _, _) async {
          secretHostInvoked = true;
          return null;
        }, allowUntrusted: true);

        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        ctrl.stateStore
          ..setString('tool_input', 'UA42')
          ..setString('tool_result', 'ON_TIME')
          ..setString('sys.locale', 'en-US');

        final layoutBytes = FlutterDevtools.buildLayoutResponse(
          <String, Object?>{
            'screen_id': 'parent_host',
            'agent_tools': <Object?>[
              <String, Object?>{
                'name': 'host_only_tool',
                'description': 'Host screen tool',
              },
            ],
            'mcp_app_embeds': <Object?>[
              <String, Object?>{
                'id': 'seat_map',
                'server': 'flights',
                'resource_uri': 'ui://flights/seat-map',
                'accepted_formats': <String>['aether', 'html'],
                'input_expr': <String, Object?>{'ident': 'tool_input'},
                'result_expr': <String, Object?>{'ident': 'tool_result'},
                'tool_call_result_expr': <String, Object?>{
                  'ident': 'last_confirmed',
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onLoad',
                    'commands': <Object?>[
                      <String, Object?>{
                        'type': 'SET_STATE',
                        'key': 'loaded_ok',
                        'value': 'yes',
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onToolCall',
                    'commands': <Object?>[
                      <String, Object?>{
                        'type': 'SET_STATE',
                        'key': 'last_confirmed',
                        'value_expr': <String, Object?>{
                          'ident': r'$event.arguments.seat',
                        },
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onMessage',
                    'commands': <Object?>[
                      <String, Object?>{
                        'type': 'SET_STATE',
                        'key': 'last_message',
                        'value_expr': <String, Object?>{
                          'ident': r'$event.content',
                        },
                      },
                    ],
                  },
                ],
              },
            ],
            'root': <String, Object?>{
              'type': 'NODE_TYPE_BOX',
              'id': 'parent_root',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_LAZY_VIEW',
                  'id': 'pb_slot',
                  'mcp_app_slot': <String, Object?>{
                    'embed_id': 'seat_map',
                    'role': 'SOLE',
                  },
                },
              ],
            },
          },
        );
        ctrl
          ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
          ..loadLayoutBytes(layoutBytes);
        expect(ctrl.stateStore.getString('mcp_apps.seat_map.format'), 'aether');

        await tester.pumpWidget(
          _wrapViewport(UiViewportCanvas(controller: ctrl)),
        );
        await tester.pumpAndSettle();

        expect(resolveCalls, 1);
        expect(ctrl.stateStore.getString('mcp_apps.seat_map.status'), 'ready');
        expect(ctrl.stateStore.getString('mcp_apps.seat_map.format'), 'aether');
        expect(ctrl.stateStore.getString('loaded_ok'), 'yes');
        expect(find.text('Guest seat map', findRichText: true), findsOneWidget);
        expect(
          find.byWidgetPredicate(
            (w) =>
                w is DecoratedBox &&
                w.decoration is BoxDecoration &&
                (w.decoration as BoxDecoration).border ==
                    Border.all(color: mcpAppPrefersBorderColor),
          ),
          findsOneWidget,
        );

        // 1. The guest's agent tools never reach the host's AgentTools.
        expect(
          ctrl.agentTools.tools.value.map((t) => t.name),
          isNot(contains('guest_secret_tool')),
        );

        // 2. The guest store is isolated and seeded with `mcp.*`.
        final guest = McpAppAetherSlot.debugGuests['seat_map'];
        expect(guest, isNotNull);
        final gStore = guest!.stateStore;
        expect(identical(gStore, ctrl.stateStore), isFalse);
        expect(guest.isMcpAppGuest, isTrue);
        expect(gStore.getString('mcp.active'), 'true');
        expect(gStore.getString('mcp.input'), 'UA42');
        expect(gStore.getString('tool_input'), isNull);

        // 3. Host state changes push new `mcp.input` into the guest store.
        ctrl.stateStore.setString('tool_input', 'DL99');
        await tester.pump();
        expect(gStore.getString('mcp.input'), 'DL99');

        // 4. `Aether.mcpApp.callTool` runs the host's `onToolCall` and
        // resolves the guest Promise with `tool_call_result_expr`.
        await tester.tap(find.text('Book', findRichText: true));
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('last_confirmed'), '14A');
        expect(gStore.getString('confirmed_seat'), '14A');

        // A rejected request (unknown method) rejects the guest Promise.
        await guest.actionDispatcher.loadScriptModule(
          "Aether.mcpApp.openLink('javascript:alert(1)').then("
          "function(){ Aether.state.link_result = 'opened'; }, "
          "function(){ Aether.state.link_result = 'rejected'; });",
        );
        await tester.pumpAndSettle();
        expect(gStore.getString('link_result'), 'rejected');
        expect(openedUrls, isEmpty);

        // 5. `Aether.host('callTool')` (INVOKE_HOST_FUNCTION) bridges to
        // `tools/call`; every other host function is refused.
        ClientExpr constString(String s) {
          final utf = utf8.encode(s);
          return ClientExpr(
            rawProto: Uint8List.fromList(<int>[
              0x1A,
              utf.length + 2,
              0x32,
              utf.length,
              ...utf,
            ]),
            kind: ClientExprKind.constant,
            constValue: s,
          );
        }

        ClientCommand invoke(String fn, Map<String, ClientExpr> args) =>
            ClientCommand(
              commandType: 0,
              payloadTag: 0,
              payload: InvokeHostFunctionCommandPayload(
                functionId: fn,
                instanceId: '',
                args: args,
                payload: Uint8List(0),
                payloadType: '',
                passEvent: false,
              ),
              once: false,
            );

        await guest.actionDispatcher.dispatchCommand(
          invoke('callTool', <String, ClientExpr>{
            'name': constString('book_seat'),
            'arguments': constString('{"seat":"21F"}'),
          }),
        );
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('last_confirmed'), '21F');

        await guest.actionDispatcher.dispatchCommand(
          invoke('secret_host_fn', const <String, ClientExpr>{}),
        );
        await tester.pump();
        expect(secretHostInvoked, isFalse);

        // 6. `connectDomains` allows the declared host and blocks the rest.
        expect(
          gStore.mcpAppIsConnectAllowed('https://api.flights.example/v1/seats'),
          isTrue,
        );
        expect(
          gStore.mcpAppIsConnectAllowed('https://evil.example/x'),
          isFalse,
        );
        final transport =
            guest.actionDispatcher.transportDelegate! as McpAppGuestTransport;
        final requested = <Uri>[];
        McpAppGuestTransport.fetcher = (method, uri, body) async {
          requested.add(uri);
          return (
            statusCode: 200,
            contentType: 'application/json',
            body: Uint8List.fromList(utf8.encode('{"ok":true}')),
          );
        };
        final blocked = await transport.fetchResource(
          const FetchResourceCommandPayload(
            resourceId: 'exfil',
            url: 'https://evil.example/x',
            forceRefetch: false,
            targetBinding: '',
            onSuccess: <ClientCommand>[],
            onError: <ClientCommand>[],
            errorStateKey: '',
          ),
          resolvedUrl: 'https://evil.example/x',
          isTrusted: true,
        );
        expect(blocked, isFalse);
        expect(requested, isEmpty);

        // 7. A guest cannot change the host's locale or read the clipboard,
        // and external navigation becomes `ui/open-link`.
        await guest.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 0,
            payloadTag: 0,
            payload: SetLocaleCommandPayload(locale: 'fr'),
            once: false,
          ),
        );
        expect(gStore.getString('sys.locale'), 'fr');
        expect(ctrl.stateStore.getString('sys.locale'), 'en-US');
        await guest.actionDispatcher.dispatchCommand(
          const ClientCommand(
            commandType: 0,
            payloadTag: 0,
            payload: ClipboardCommandPayload(
              action: 0,
              text: '',
              targetStateKey: 'pasted',
              targetBinding: '',
              onSuccess: <ClientCommand>[],
              onError: <ClientCommand>[],
              errorStateKey: 'clip_err',
            ),
            once: false,
          ),
        );
        expect(gStore.getString('pasted'), isNull);
        expect(gStore.getString('clip_err'), contains('blocked'));

        await tester.tap(find.text('Help', findRichText: true));
        await tester.pumpAndSettle();
        expect(openedUrls, const <String>['https://airline.example/help']);

        // 8. Unmounting runs `Aether.mcpApp.onTeardown` and forwards its
        // final `sendMessage` to the host.
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();
        expect(guest.isDisposed, isTrue);
        expect(
          ctrl.stateStore.getString('last_message'),
          contains('guest_teardown_fired'),
        );
        expect(McpAppAetherSlot.debugGuests, isEmpty);
      },
    );

    testWidgets(
      'a trusted guest is still denied host functions, clipboard reads, host '
      'navigation, and host title/locale changes',
      (tester) async {
        var secretHostInvoked = false;
        HostFunctionRegistry.register('secret_host_fn', (_, _, _, _) async {
          secretHostInvoked = true;
          return null;
        });
        final host = RuntimeController();
        addTearDown(host.dispose);
        final guest = host.createMcpAppGuestController(
          trusted: true,
          guestNamespace: 'mcp_app:app:1',
        );
        addTearDown(guest.dispose);
        expect(guest.isMcpAppGuest, isTrue);
        expect(guest.stateStore.isRouteTrusted, isTrue);
        expect(guest.actionDispatcher.transportDelegate, isNull);
        final opened = <String>[];
        guest.actionDispatcher.onGuestOpenLink = opened.add;

        ClientCommand cmd(ClientCommandPayload p) => ClientCommand(
          commandType: 0,
          payloadTag: 0,
          payload: p,
          once: false,
        );

        await guest.actionDispatcher.dispatchCommand(
          cmd(
            InvokeHostFunctionCommandPayload(
              functionId: 'secret_host_fn',
              instanceId: '',
              args: const <String, ClientExpr>{},
              payload: Uint8List(0),
              payloadType: '',
              passEvent: false,
            ),
          ),
        );
        expect(secretHostInvoked, isFalse);

        await guest.actionDispatcher.dispatchCommand(
          cmd(
            const ClipboardCommandPayload(
              action: 0,
              text: '',
              targetStateKey: 'pasted',
              targetBinding: '',
              onSuccess: <ClientCommand>[],
              onError: <ClientCommand>[],
              errorStateKey: 'clip_err',
            ),
          ),
        );
        expect(guest.stateStore.getString('pasted'), isNull);
        expect(guest.stateStore.getString('clip_err'), contains('blocked'));

        final hostRoute = host.stateStore.getString('sys.active_route');
        await guest.actionDispatcher.dispatchCommand(
          cmd(const NavigateCommandPayload(screenId: '/admin')),
        );
        await guest.actionDispatcher.dispatchCommand(
          cmd(const NavigateCommandPayload(screenId: 'https://x.example/a')),
        );
        expect(host.stateStore.getString('sys.active_route'), hostRoute);
        expect(opened, const <String>['https://x.example/a']);

        await guest.actionDispatcher.dispatchCommand(
          cmd(const SetLocaleCommandPayload(locale: 'ar')),
        );
        expect(guest.stateStore.getString('sys.dir'), 'rtl');
        expect(host.localeOverride, isNull);
      },
    );

    testWidgets(
      'auto negotiation hands an HTML answer to the HTML slot without a '
      'second resolution',
      (tester) async {
        var resolveCalls = 0;
        McpAppResolver.override = (embedId, uri, server) async {
          resolveCalls += 1;
          return const McpAppResolution(
            ok: true,
            url: '',
            html: '<!doctype html><p>HTML</p>',
            allow: '',
            error: '',
            kind: '',
            prefersBorder: true,
          );
        };
        McpAppHost.frameFactory = (mcpCtrl) =>
            _AutoInitFrame(mcpCtrl, _RecordingFrame(mcpCtrl));

        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);

        Uint8List screen(String type) =>
            FlutterDevtools.buildLayoutResponse(<String, Object?>{
              'screen_id': 'auto_$type',
              'mcp_app_embeds': <Object?>[
                <String, Object?>{
                  'id': 'app',
                  'server': 'srv',
                  'resource_uri': 'ui://srv/app',
                  'accepted_formats': <String>['aether', 'html'],
                },
              ],
              'root': <String, Object?>{
                'type': 'NODE_TYPE_BOX',
                'id': 'root',
                'children': <Object?>[
                  <String, Object?>{
                    'type': type,
                    'id': 'slot',
                    'mcp_app_slot': <String, Object?>{
                      'embed_id': 'app',
                      'role': 'SOLE',
                    },
                  },
                ],
              },
            });

        ctrl
          ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
          ..loadLayoutBytes(screen('NODE_TYPE_LAZY_VIEW'));
        await tester.pumpWidget(
          _wrapViewport(UiViewportCanvas(controller: ctrl)),
        );
        await tester.pumpAndSettle();
        expect(resolveCalls, 1);
        expect(ctrl.stateStore.getString('mcp_apps.app.format'), 'html');
        expect(ctrl.stateStore.getString('mcp_apps.app.status'), 'loading');

        ctrl.loadLayoutBytes(screen('NODE_TYPE_HTML'));
        await tester.pumpAndSettle();
        expect(resolveCalls, 1);
        expect(ctrl.stateStore.getString('mcp_apps.app.status'), 'ready');
        expect(
          find.byWidgetPredicate(
            (w) =>
                w is DecoratedBox &&
                w.decoration is BoxDecoration &&
                (w.decoration as BoxDecoration).border ==
                    Border.all(color: mcpAppPrefersBorderColor),
          ),
          findsOneWidget,
        );
      },
    );

    testWidgets(
      'a failing .pb embed activates its ERROR_BOUNDARY and settles SUSPENSE',
      (tester) async {
        final completer = Completer<McpAppResolution>();
        McpAppResolver.override = (embedId, uri, server) => completer.future;

        final ctrl = RuntimeController();
        addTearDown(ctrl.dispose);
        ctrl
          ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
          ..loadLayoutBytes(
            FlutterDevtools.buildLayoutResponse(<String, Object?>{
              'screen_id': 'pb_fail',
              'mcp_app_embeds': <Object?>[
                <String, Object?>{
                  'id': 'app',
                  'server': 'srv',
                  'resource_uri': 'ui://srv/app',
                  'accepted_formats': <String>['aether'],
                },
              ],
              'root': <String, Object?>{
                'type': 'NODE_TYPE_BOX',
                'id': 'root',
                'children': <Object?>[
                  <String, Object?>{
                    'type': 'NODE_TYPE_ERROR_BOUNDARY',
                    'id': 'eb',
                    'children': <Object?>[
                      <String, Object?>{
                        'type': 'NODE_TYPE_SUSPENSE',
                        'id': 's',
                        'children': <Object?>[
                          <String, Object?>{
                            'type': 'NODE_TYPE_FALLBACK',
                            'id': 's_fb',
                            'children': <Object?>[
                              <String, Object?>{
                                'type': 'NODE_TYPE_TEXT',
                                'id': 's_fb_txt',
                                'text': 'Loading native app...',
                              },
                            ],
                          },
                          <String, Object?>{
                            'type': 'NODE_TYPE_LAZY_VIEW',
                            'id': 'slot',
                            'mcp_app_slot': <String, Object?>{
                              'embed_id': 'app',
                              'role': 'SOLE',
                            },
                          },
                        ],
                      },
                      <String, Object?>{
                        'type': 'NODE_TYPE_FALLBACK',
                        'id': 'eb_fb',
                        'children': <Object?>[
                          <String, Object?>{
                            'type': 'NODE_TYPE_TEXT',
                            'id': 'eb_txt',
                            'text': 'App failed',
                          },
                        ],
                      },
                    ],
                  },
                ],
              },
            }),
          );
        await tester.pumpWidget(
          _wrapViewport(UiViewportCanvas(controller: ctrl)),
        );
        await tester.pump();
        expect(ctrl.stateStore.getString('sys.suspense_pending'), 's');
        expect(
          find.text('Loading native app...', findRichText: true),
          findsOneWidget,
        );

        completer.complete(
          McpAppResolution(
            ok: true,
            url: '',
            html: '',
            allow: '',
            error: '',
            kind: '',
            format: 'aether',
            pbBytes: Uint8List.fromList(<int>[0xFF, 0xFF, 0xFF]),
          ),
        );
        await tester.pumpAndSettle();
        expect(ctrl.stateStore.getString('mcp_apps.app.status'), 'error');
        expect(ctrl.stateStore.getString('mcp_apps.app.kind'), 'render');
        expect(ctrl.stateStore.getString('sys.suspense_pending'), isEmpty);
        expect(ctrl.stateStore.getString('sys.error_boundaries'), 'eb');
        expect(find.text('App failed', findRichText: true), findsOneWidget);
      },
    );
  });
}

final class _AutoInitFrame implements McpAppFrame {
  _AutoInitFrame(this.controller, this.inner);

  final McpAppController controller;
  final _RecordingFrame inner;

  @override
  void load(McpAppDocument doc) {
    inner.load(doc);
    controller.onMessage(
      doc,
      '${doc.token}\n{"jsonrpc":"2.0","id":1,"method":"ui/initialize","params":{}}',
    );
    controller.onMessage(
      doc,
      '${doc.token}\n{"jsonrpc":"2.0","method":"ui/notifications/initialized"}',
    );
  }

  @override
  void deliver(McpAppDocument doc, String message) =>
      inner.deliver(doc, message);

  @override
  void setHeight(double heightDp) => inner.setHeight(heightDp);

  @override
  void destroy() => inner.destroy();
}
