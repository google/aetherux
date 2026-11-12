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

/// Cross-platform behavioral conformance runner for the Flutter client.
///
/// Executes every case in `conformance/testdata/client_behavior_corpus.json`
/// against the real Flutter runtime (`RuntimeController`,
/// `ActionDispatcher`, `NetworkClient`), verifying parity with Android
/// (`ClientConformanceTest.kt`), iOS (`ClientConformanceTest.swift`), and Web
/// SSR (`behavior_conformance_test.rs`) with no per-platform escape hatch. The
/// corpus schema is documented in `behavior_conformance_test.rs`.
///
/// Asynchronous work runs on the test's fake clock: nothing scheduled by the
/// dispatch runs until the runner pumps, so `expected_state_immediate` sees the
/// effects that complete without waiting on a timer or the transport, and
/// settling advances the clock in small steps (timers fire in deadline order).
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const String _absent = '__ABSENT__';
const Duration _settleStep = Duration(milliseconds: 5);
const Duration _settleDeadline = Duration(seconds: 10);

const Set<String> _knownCaseKeys = <String>{
  'id',
  'description',
  'is_trusted',
  'initial_state',
  'screen_pb_base64',
  'allowed_rpc',
  'mock_http_response',
  'host_functions',
  'trigger',
  'repeater_check',
  'expected_state_immediate',
  'expected_state',
  'expected_clipboard_text',
  'expected_web_ssr_substrings',
  'expected_web_action_js_substrings',
};

void main() {
  testWidgets('client behavior corpus conformance', (tester) async {
    final corpus = jsonDecode(
      _findRunfile('conformance/testdata/client_behavior_corpus.json')
          .readAsStringSync(),
    ) as Map<String, Object?>;
    expect(corpus.keys.toSet(), <String>{'cases'});
    final cases = (corpus['cases']! as List<Object?>)
        .cast<Map<String, Object?>>();
    expect(cases.length, greaterThanOrEqualTo(90));

    final clipboard = _FakeClipboard();
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      clipboard.handle,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );

    // Every case runs even after one fails, so a run reports all divergences
    // at once.
    final failures = <String>[];
    for (final testCase in cases) {
      final caseId = testCase['id']! as String;
      try {
        await _runCase(tester, testCase, caseId, clipboard);
      } on TestFailure catch (e) {
        failures.add('[$caseId] ${e.message}');
      } on Object catch (e, st) {
        failures.add('[$caseId] threw $e\n$st');
      }
    }
    if (failures.isNotEmpty) {
      final outDir = Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
      if (outDir != null && outDir.isNotEmpty) {
        File('$outDir/conformance_failures.txt')
            .writeAsStringSync(failures.join('\n\n'));
      }
    }
    expect(
      failures,
      isEmpty,
      reason:
          '${failures.length} of ${cases.length} conformance cases failed:\n'
          '${failures.join('\n')}',
    );
  });
}

Future<void> _runCase(
  WidgetTester tester,
  Map<String, Object?> testCase,
  String caseId,
  _FakeClipboard clipboard,
) async {
  final unknown = testCase.keys.toSet().difference(_knownCaseKeys);
  expect(unknown, isEmpty, reason: 'unknown corpus fields');

  final isTrusted = testCase['is_trusted']! as bool;
  final initialState = (testCase['initial_state']! as Map<String, Object?>)
      .cast<String, String>();
  // Mounting writes `sys.active_route` to the mount path, so mount at the
  // route the case seeds. Otherwise a blocked navigation would be checked
  // against the runner's placeholder route instead of the seeded one.
  final seededRoute = initialState['sys.active_route'];
  final routePath = seededRoute != null && seededRoute.isNotEmpty
      ? seededRoute
      : (isTrusted ? '/trusted' : '/guest');
  final pbBytes = base64Decode(testCase['screen_pb_base64']! as String);
  clipboard.text = '';

  final store = StateStore(isTrusted: isTrusted);
  final controller = RuntimeController(stateStore: store);
  final mock = testCase['mock_http_response'] as Map<String, Object?>?;
  final client = NetworkClient(
    baseUri: Uri.parse('https://aether.test'),
    stateStore: store,
    isTrustedDefault: isTrusted,
    httpClient: _FakeHttpClient(
      mock != null ? _MockHttpResponse.fromJson(mock) : null,
    ),
  );
  controller.actionDispatcher
    ..transportDelegate = client
    ..allowedRpcs = <RpcAllowPattern>[
      for (final raw
          in (testCase['allowed_rpc'] as List<Object?>? ?? const <Object?>[])
              .cast<String>())
        ?RpcAllowPattern.tryParse(raw),
    ];
  for (final spec
      in (testCase['host_functions'] as List<Object?>? ?? const <Object?>[])
          .cast<Map<String, Object?>>()) {
    controller.actionDispatcher.registerHostFunction(
      spec['function_id']! as String,
      _echoArgsHostFunction,
      allowUntrusted: spec['allow_untrusted']! as bool,
    );
  }

  try {
    // 1. Seed initial_state before mounting so arena repeaters see the items.
    for (final entry in initialState.entries) {
      store.setString(entry.key, entry.value);
    }

    // 2. Mount the UIScreen protobuf.
    controller.loadLayoutBytes(
      Uint8List.fromList(pbBytes),
      routePath: routePath,
      isTrusted: isTrusted,
    );
    final tree = controller.tree;
    expect(tree.root.isValid, isTrue, reason: 'UPB root node must resolve');

    // 3. Fire the declarative Action trigger if specified.
    final trigger = testCase['trigger'] as Map<String, Object?>?;
    if (trigger != null) {
      final nodeId = trigger['node_id']! as String;
      final event = trigger['event']! as String;
      final node = tree.findById(nodeId);
      expect(
        tree.isValid(node),
        isTrue,
        reason: "Trigger target node '$nodeId' must resolve in UPB arena",
      );
      final action = _findAction(tree, node, event);
      expect(
        action,
        isNotNull,
        reason: "Action '$event' must exist on node '$nodeId'",
      );
      unawaited(
        controller.actionDispatcher.dispatchAction(
          action!,
          nodeKey: nodeId,
          userGesture: event != 'onVisible',
        ),
      );
    }

    // 4. The effects that need no timer or transport response.
    await tester.pump();
    final immediate =
        (testCase['expected_state_immediate'] as Map<String, Object?>? ??
                const <String, Object?>{})
            .cast<String, String>();
    for (final entry in immediate.entries) {
      expect(
        store.getString(entry.key) ?? _absent,
        entry.value,
        reason: "Immediate state mismatch for key '${entry.key}'",
      );
    }

    // 5. Settle, then verify canonical expected_state.
    final expectedState = (testCase['expected_state']! as Map<String, Object?>)
        .cast<String, String>();
    bool matches() => expectedState.entries.every(
      (e) => (store.getString(e.key) ?? _absent) == e.value,
    );
    var elapsed = Duration.zero;
    while (!matches() && elapsed < _settleDeadline) {
      await tester.pump(_settleStep);
      elapsed += _settleStep;
    }
    for (final entry in expectedState.entries) {
      expect(
        store.getString(entry.key) ?? _absent,
        entry.value,
        reason: "Canonical state mismatch for key '${entry.key}'",
      );
    }

    // 6. Repeater visibility.
    final repCheck = testCase['repeater_check'] as Map<String, Object?>?;
    if (repCheck != null) {
      final repId = repCheck['repeater_node_id']! as String;
      final repNode = tree.findById(repId);
      expect(
        tree.isValid(repNode),
        isTrue,
        reason: "Repeater node '$repId' must resolve in UPB arena",
      );
      expect(
        tree.childCount(repNode),
        repCheck['expected_visible_count']! as int,
        reason: "Repeater visible item count mismatch for '$repId'",
      );
    }

    // 7. System clipboard.
    if (testCase.containsKey('expected_clipboard_text')) {
      expect(
        clipboard.text,
        testCase['expected_clipboard_text']! as String,
        reason: 'Clipboard text mismatch',
      );
    }
  } finally {
    controller.dispose();
    await client.dispose();
    store.dispose();
    // Drain timers the case left behind so the next case starts clean.
    await tester.pump(_settleDeadline);
  }
}

/// The action [event] fires on [node], decoded like the renderer does.
ClientAction? _findAction(UpbTree tree, UpbNode node, String event) {
  final vp = tree.viewportPtr;
  final count = node.actionsCount(vp);
  for (var i = 0; i < count; i++) {
    if (node.actionsTrigger(vp, i) != event) {
      continue;
    }
    final bytes = tree.actionBytes(node, i);
    if (bytes != null && bytes.isNotEmpty) {
      return ClientAction.fromProtoBytes(bytes);
    }
  }
  return null;
}

/// `host_functions`: replaces `host.<arg>` with each evaluated argument.
Future<Uint8List?> _echoArgsHostFunction(
  String instanceId,
  Map<String, String> evaluatedArgs,
  Uint8List payload,
  String payloadType,
) async {
  final keys = evaluatedArgs.keys.toList()..sort();
  final delta = BytesBuilder();
  for (final arg in keys) {
    final literal = _lenField(1, utf8.encode(evaluatedArgs[arg]!));
    final op = BytesBuilder()
      ..add(_lenField(5, utf8.encode('host.$arg')))
      ..add(_lenField(3, literal));
    delta.add(_lenField(3, op.takeBytes()));
  }
  return delta.takeBytes();
}

Uint8List _lenField(int field, List<int> bytes) {
  final out = BytesBuilder()
    ..add(_varint((field << 3) | 2))
    ..add(_varint(bytes.length))
    ..add(bytes);
  return out.takeBytes();
}

List<int> _varint(int value) {
  final out = <int>[];
  var v = value;
  while (v >= 0x80) {
    out.add((v & 0x7F) | 0x80);
    v >>= 7;
  }
  out.add(v);
  return out;
}

File _findRunfile(String relativeSuffix) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir != null && srcDir.isNotEmpty) {
    for (final entity in Directory(
      srcDir,
    ).listSync(recursive: true, followLinks: true)) {
      if (entity is File &&
          entity.path.replaceAll(r'\', '/').endsWith(relativeSuffix)) {
        return entity;
      }
    }
  }
  throw StateError('$relativeSuffix not found in runfiles');
}

/// The system clipboard behind `SystemChannels.platform`.
final class _FakeClipboard {
  String text = '';

  Future<Object?> handle(MethodCall call) async {
    switch (call.method) {
      case 'Clipboard.setData':
        final args = call.arguments as Map<Object?, Object?>;
        text = (args['text'] as String?) ?? '';
        return null;
      case 'Clipboard.getData':
        return <String, Object?>{'text': text};
      case 'Clipboard.hasStrings':
        return <String, Object?>{'value': text.isNotEmpty};
    }
    return null;
  }
}

/// `mock_http_response`: what every request of a case receives.
final class _MockHttpResponse {
  const _MockHttpResponse({
    required this.status,
    required this.body,
    required this.latency,
    required this.dnsFailure,
  });

  factory _MockHttpResponse.fromJson(Map<String, Object?> json) {
    final unknown = json.keys.toSet().difference(<String>{
      'status',
      'body',
      'latency_ms',
      'dns_failure',
    });
    if (unknown.isNotEmpty) {
      throw StateError('unknown mock_http_response fields: $unknown');
    }
    return _MockHttpResponse(
      status: (json['status'] as int?) ?? 0,
      body: utf8.encode((json['body'] as String?) ?? ''),
      latency: Duration(milliseconds: (json['latency_ms'] as int?) ?? 0),
      dnsFailure: (json['dns_failure'] as bool?) ?? false,
    );
  }

  final int status;
  final Uint8List body;
  final Duration latency;
  final bool dnsFailure;
}

/// An `HttpClient` answering every request with the case's mock response (or
/// failing like a DNS lookup), after its latency on the fake clock.
final class _FakeHttpClient extends Fake implements HttpClient {
  _FakeHttpClient(this.response);

  final _MockHttpResponse? response;

  Future<HttpClientRequest> _open(String method, Uri url) async {
    final r = response;
    if (r == null) {
      throw StateError('Unexpected HTTP $method $url: case has no mock');
    }
    if (r.dnsFailure) {
      throw SocketException('Failed host lookup: ${url.host}');
    }
    return _FakeHttpRequest(method, url, r);
  }

  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) =>
      _open(method, url);

  @override
  Future<HttpClientRequest> getUrl(Uri url) => _open('GET', url);

  @override
  Future<HttpClientRequest> postUrl(Uri url) => _open('POST', url);

  @override
  void close({bool force = false}) {}
}

final class _FakeHttpRequest extends Fake implements HttpClientRequest {
  _FakeHttpRequest(this.method, this.uri, this._response);

  @override
  final String method;

  @override
  final Uri uri;

  final _MockHttpResponse _response;

  @override
  final HttpHeaders headers = _FakeHttpHeaders();

  @override
  int contentLength = -1;

  @override
  void add(List<int> data) {}

  @override
  Future<HttpClientResponse> close() async {
    if (_response.latency > Duration.zero) {
      await Future<void>.delayed(_response.latency);
    }
    return _FakeHttpResponse(_response);
  }
}

final class _FakeHttpResponse extends Stream<List<int>>
    implements HttpClientResponse {
  _FakeHttpResponse(this._response);

  final _MockHttpResponse _response;

  @override
  int get statusCode => _response.status;

  @override
  final HttpHeaders headers = _FakeHttpHeaders(<String, String>{
    'content-type': 'application/json',
  });

  @override
  StreamSubscription<List<int>> listen(
    void Function(List<int> event)? onData, {
    Function? onError,
    void Function()? onDone,
    bool? cancelOnError,
  }) => Stream<List<int>>.fromIterable(<List<int>>[_response.body]).listen(
    onData,
    onError: onError,
    onDone: onDone,
    cancelOnError: cancelOnError,
  );

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final class _FakeHttpHeaders extends Fake implements HttpHeaders {
  _FakeHttpHeaders([Map<String, String>? initial])
    : _values = <String, String>{...?initial};

  final Map<String, String> _values;

  @override
  void set(String name, Object value, {bool preserveHeaderCase = false}) {
    _values[name.toLowerCase()] = value.toString();
  }

  @override
  String? value(String name) => _values[name.toLowerCase()];
}
