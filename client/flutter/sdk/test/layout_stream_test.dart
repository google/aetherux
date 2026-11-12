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

/// Native streamed layouts (`STATE_SEMANTICS.md` §27 rule 6), mirroring
/// Android's `LayoutStreamTest.kt` and iOS's `LayoutStreamTest.swift`.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter_test/flutter_test.dart';

List<int> _varint(int value) {
  final out = <int>[];
  var v = value;
  while (v >= 0x80) {
    out.add((v & 0x7f) | 0x80);
    v >>= 7;
  }
  out.add(v);
  return out;
}

/// A length-delimited protobuf field.
List<int> _field(int number, List<int> payload) => [
  ..._varint((number << 3) | 2),
  ..._varint(payload.length),
  ...payload,
];

/// A varint protobuf field.
List<int> _intField(int number, int value) => [
  ..._varint(number << 3),
  ..._varint(value),
];

Uint8List _frame(List<int> payload) =>
    Uint8List.fromList([..._varint(payload.length), ...payload]);

/// [bytes] one at a time, as a slow network might deliver them.
Stream<List<int>> _trickle(List<int> bytes) =>
    Stream<List<int>>.fromIterable(bytes.map((b) => <int>[b]));

void main() {
  setUpAll(ensureDefaultAetherTokensLoaded);

  test('frames split out however the bytes arrive', () async {
    final big = List<int>.filled(300, 7);
    final reader = LayoutStreamReader(
      _trickle([
        ..._frame(utf8.encode('shell')),
        ..._frame(const []),
        ..._frame(big),
      ]),
    );
    expect(utf8.decode((await reader.nextFrame())!), 'shell');
    expect(await reader.nextFrame(), isEmpty);
    expect(await reader.nextFrame(), big);
    expect(await reader.nextFrame(), isNull);
    expect(
      LayoutStream.isStream('application/x-aether-layout-stream; x=y'),
      isTrue,
    );
    expect(LayoutStream.isStream('application/octet-stream'), isFalse);
  });

  test('a stream cut inside a frame fails', () async {
    final stream = [
      ..._frame(utf8.encode('shell')),
      ..._frame(utf8.encode('content')),
    ];
    final reader = LayoutStreamReader(
      Stream.value(stream.sublist(0, stream.length - 2)),
    );
    expect(utf8.decode((await reader.nextFrame())!), 'shell');
    await expectLater(reader.nextFrame(), throwsFormatException);
  });

  test('the rest of a stream follows the shell into the viewport', () async {
    // Frame 0: suspense `s` with only its FALLBACK, streamed
    // (`LayoutResponse.streamed_suspense_ids`, field 19, appended).
    final shell = Uint8List.fromList([
      ...FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'root': <String, Object?>{
          'id': 'root',
          'type': 'BOX',
          'children': <Object?>[
            <String, Object?>{
              'id': 's',
              'type': 'SUSPENSE',
              'children': <Object?>[
                <String, Object?>{'id': '', 'type': 'FALLBACK'},
              ],
            },
          ],
        },
      }),
      ..._field(19, utf8.encode('s')),
    ]);
    // Frame 1: `tree_patches` (16) inserting TEXT `t` under `s` at index 1,
    // and `settled_suspense_ids` (20).
    final textNode = [..._field(1, utf8.encode('t')), ..._intField(2, 2)];
    final insert = [
      ..._field(1, utf8.encode('s')),
      ..._intField(2, 1),
      ..._field(3, textNode),
    ];
    final content = [
      ..._field(16, _field(1, _field(1, insert))),
      ..._field(20, utf8.encode('s')),
    ];

    final bytes = await LayoutStreams.instance.readShell(
      _trickle([..._frame(shell), ..._frame(content)]),
    );
    expect(bytes, shell);

    final controller = RuntimeController();
    addTearDown(controller.dispose);
    controller
      ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
      ..loadLayoutBytes(bytes!, routePath: '/test', isTrusted: true);
    // The shell's first frame shows the FALLBACK.
    expect(controller.stateStore.getString('sys.suspense_pending'), 's');

    // The content frame follows on its own, and the suspense reveals.
    for (
      var i = 0;
      i < 500 &&
          (controller.stateStore.getString('sys.suspense_pending') ?? '')
              .isNotEmpty;
      i++
    ) {
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    expect(controller.stateStore.getString('sys.suspense_pending') ?? '', '');
    expect(controller.stateStore.getString('sys.suspense_sources') ?? '', '');
  });
}
