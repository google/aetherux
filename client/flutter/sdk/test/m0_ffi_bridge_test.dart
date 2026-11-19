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
import 'dart:ffi' as ffi;
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:aether_flutter/aether_flutter_core.dart';
import 'package:ffi/ffi.dart' as pkg_ffi;
import 'package:test/test.dart';

/// Locates a runfile ending with [suffix] across Bazel `TEST_SRCDIR` or
/// relative OSS test directories.
Uint8List? _loadRunfile(String suffix) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir != null && srcDir.isNotEmpty) {
    final root = Directory(srcDir);
    if (root.existsSync()) {
      for (final entity in root.listSync(recursive: true, followLinks: true)) {
        final normalized = entity.path.replaceAll('\\', '/');
        if (entity is File && normalized.endsWith(suffix)) {
          return entity.readAsBytesSync();
        }
      }
    }
  }
  final local = File('../../../$suffix');
  if (local.existsSync()) {
    return local.readAsBytesSync();
  }
  return null;
}

/// Decodes a `Dart_PostCObject` `Uint8List` notification frame
/// `[key_len_u32_le][key_utf8][val_utf8]` into `(key, value)`.
(String, String) _decodeStateFrame(Uint8List frame) {
  if (frame.length < 4) {
    throw StateError('Malformed StateStore frame: ${frame.length} bytes');
  }
  final bd = ByteData.sublistView(frame, 0, 4);
  final keyLen = bd.getUint32(0, Endian.little);
  final key = utf8.decode(
    Uint8List.sublistView(frame, 4, 4 + keyLen),
    allowMalformed: true,
  );
  final val = utf8.decode(
    Uint8List.sublistView(frame, 4 + keyLen),
    allowMalformed: true,
  );
  return (key, val);
}

int _measureChildCallback(
  ffi.Pointer<ffi.Void> ctx,
  int childIndex,
  ffi.Pointer<CLayoutWireInput> input,
  ffi.Pointer<ffi.Float> outW,
  ffi.Pointer<ffi.Float> outH,
) {
  outW.value = 80.0;
  outH.value = 24.0;
  return 0;
}

int _baselineChildCallback(
  ffi.Pointer<ffi.Void> ctx,
  int childIndex,
  double width,
  double height,
  ffi.Pointer<ffi.Float> outBaseline,
) {
  outBaseline.value = height * 0.8;
  return 0;
}

void main() {
  setUpAll(() {
    ensureAetherDartApiDlInitialized();
    // Repeated initialization must be an idempotent no-op.
    ensureAetherDartApiDlInitialized();
  });

  test('ABI anchor links and null viewports fail closed', () {
    expect(c_aether_flutter_abi_anchor(), greaterThan(0));

    const nullTree = UpbTree(0);
    expect(nullTree.root, equals(UpbNode.none));
    expect(nullTree.root.isValid, isFalse);
    expect(nullTree.isValid(nullTree.root), isFalse);
    expect(nullTree.nodeCount, equals(0));
    expect(nullTree.root.id(0), isEmpty);
    expect(c_upb_viewport_retain(0), equals(0));
    c_upb_viewport_release(0);
  });

  test('StateStore ReceivePort async notifications, overflow & NUL bytes', () async {
    final store = c_aether_state_store_new();
    expect(store, isNonZero);

    final receivePort = ReceivePort();
    final events = <(String, String)>[];
    final fourEvents = Completer<void>();

    final sub = receivePort.listen((dynamic raw) {
      if (raw is Uint8List) {
        events.add(_decodeStateFrame(raw));
        if (events.length >= 4 && !fourEvents.isCompleted) {
          fourEvents.complete();
        }
      }
    });

    final token = c_aether_flutter_state_store_subscribe_port(
      store,
      receivePort.sendPort.nativePort,
    );
    expect(token, isNonZero);

    try {
      // 1. UTF-8 emoji key/value.
      withUtf8Bytes('greeting', (kp, kl) {
        withUtf8Bytes('Hello Flutter 🚀', (vp, vl) {
          c_aether_state_store_set(store, kp, kl, vp, vl);
        });
      });

      // 2. Leading + interior NUL bytes in string value.
      const nulPayload = '\x00alpha\x00beta\x00gamma';
      withUtf8Bytes('nul_slot', (kp, kl) {
        withUtf8Bytes(nulPayload, (vp, vl) {
          c_aether_state_store_set(store, kp, kl, vp, vl);
        });
      });

      // 3. JSON push envelope (`dynamic_state`).
      withUtf8Bytes('{"dynamic_state":{"items":[1,2,3]}}', (jp, jl) {
        expect(
          c_aether_state_store_apply_push_json(store, jp, jl, 1),
          equals(1),
        );
      });

      // 4. Large >512-byte payload exercising thread-local parked overflow read.
      final largePayload = 'AetherFlutter!' * 80; // 1,120 bytes > 512.
      withUtf8Bytes('big_blob', (kp, kl) {
        withUtf8Bytes(largePayload, (vp, vl) {
          c_aether_state_store_set(store, kp, kl, vp, vl);
        });
      });

      // Verify synchronous reads (including >512-byte overflow & interior NUL).
      final syncNul = withUtf8Bytes(
        'nul_slot',
        (kp, kl) => cBridgeReadOptionalString(
          (ob, bc) => c_aether_state_store_get(store, kp, kl, ob, bc),
          c_aether_read_result_bytes,
        ),
      );
      expect(syncNul, equals(nulPayload));

      final syncLarge = withUtf8Bytes(
        'big_blob',
        (kp, kl) => cBridgeReadOptionalString(
          (ob, bc) => c_aether_state_store_get(store, kp, kl, ob, bc),
          c_aether_read_result_bytes,
        ),
      );
      expect(syncLarge, equals(largePayload));

      await fourEvents.future.timeout(const Duration(seconds: 5));
      expect(events[0], equals(('greeting', 'Hello Flutter 🚀')));
      expect(events[1], equals(('nul_slot', nulPayload)));
      expect(events[2], equals(('items', '[1,2,3]')));
      expect(events[3], equals(('big_blob', largePayload)));

      // Unsubscribe must immediately silence further notifications.
      c_aether_flutter_state_store_unsubscribe_port(store, token);
      withUtf8Bytes('after_unsub', (kp, kl) {
        withUtf8Bytes('silent', (vp, vl) {
          c_aether_state_store_set(store, kp, kl, vp, vl);
        });
      });
      await Future<void>.delayed(const Duration(milliseconds: 50));
      expect(events, hasLength(4));
    } finally {
      await sub.cancel();
      receivePort.close();
      c_aether_state_store_free(store);
    }
  });

  test('Linked search_dashboard.pb loads into UpbTree & solves Flexbox', () {
    final styleTableBytes = _loadRunfile('compilers/jsx/native/style_table.pb');
    final routeBytes = _loadRunfile('compilers/jsx/native/search_dashboard.pb');
    expect(
      styleTableBytes,
      isNotNull,
      reason: 'compilers/jsx/native/style_table.pb missing from runfiles',
    );
    expect(
      routeBytes,
      isNotNull,
      reason: 'compilers/jsx/native/search_dashboard.pb missing from runfiles',
    );

    final loadedTable = withNativeBytes(
      styleTableBytes!,
      c_aether_load_style_table_bytes,
    );
    expect(loadedTable, equals(1));

    final store = c_aether_state_store_new();
    final vp = c_aether_viewport_new();
    final secondVp = c_aether_viewport_new();
    try {
      final rc = withNativeBytes(routeBytes!, (ptr, len) {
        final errBuf = pkg_ffi.calloc<ffi.Uint8>(256);
        try {
          return c_aether_viewport_apply_layout(
            vp,
            store,
            ptr,
            len,
            errBuf,
            256,
          );
        } finally {
          pkg_ffi.calloc.free(errBuf);
        }
      });
      expect(rc, equals(0));

      final tree = UpbTree(vp);
      expect(tree.nodeCount, greaterThan(0));
      expect(tree.generation, greaterThan(0));

      final root = tree.root;
      expect(root.isValid, isTrue);
      expect(tree.isValid(root), isTrue);
      expect(root.id(vp), equals('dashboard_root'));
      expect(tree.findById('dashboard_root'), equals(root));
      expect(tree.childCount(root), greaterThan(0));

      final rootType = NodeType.fromValue(root.type(vp));
      expect(rootType, isNotNull);
      expect(rootType!.wireValue, greaterThanOrEqualTo(0));
      expect(CssKeywords.of(CssKeywords.cssDisplay, 0), isEmpty);

      // Generation tagging must fail closed across independent viewports.
      withNativeBytes(
        routeBytes,
        (ptr, len) => c_aether_viewport_apply_layout(
          secondVp,
          store,
          ptr,
          len,
          ffi.nullptr,
          0,
        ),
      );
      expect(UpbTree(secondVp).isValid(root), isFalse);

      // Query layout children & solve root Flexbox geometry via Taffy C-ABI.
      final maxChildren = tree.childCount(root) + 4;
      final pairs = pkg_ffi.calloc<ffi.Int64>(maxChildren * 2);
      final wireIn = pkg_ffi.calloc<CLayoutWireInput>();
      final outCap = 7 + maxChildren * 5;
      final outFloats = pkg_ffi.calloc<ffi.Float>(outCap);
      final measureCb =
          ffi.NativeCallable<CLayoutMeasureCallbackNative>.isolateLocal(
            _measureChildCallback,
            exceptionalReturn: -1,
          );
      final baselineCb =
          ffi.NativeCallable<CLayoutBaselineCallbackNative>.isolateLocal(
            _baselineChildCallback,
            exceptionalReturn: -1,
          );

      try {
        final layoutKids = c_aether_layout_children(
          vp,
          root.handle,
          pairs,
          maxChildren * 2,
        );
        expect(layoutKids, greaterThan(0));

        wireIn.ref
          ..runMode =
              0 // RUN_PERFORM_LAYOUT
          ..knownW = double.nan
          ..knownH = double.nan
          ..availWKind =
              0 // AVAIL_DEFINITE
          ..availW = 1024.0
          ..availHKind =
              0 // AVAIL_DEFINITE
          ..availH = 768.0
          ..parentW = 1024.0
          ..parentH = 768.0
          ..minW = 0.0
          ..minH = 0.0
          ..sizingMode = 0; // SIZING_INHERENT

        final records = c_aether_layout_solve(
          vp,
          root.handle,
          wireIn,
          ffi.nullptr,
          measureCb.nativeFunction,
          baselineCb.nativeFunction,
          outFloats,
          outCap,
        );
        expect(records, equals(layoutKids));
        expect(outFloats[0], greaterThan(0.0)); // Solved container width.
        expect(outFloats[1], greaterThan(0.0)); // Solved container height.
      } finally {
        measureCb.close();
        baselineCb.close();
        pkg_ffi.calloc.free(outFloats);
        pkg_ffi.calloc.free(wireIn);
        pkg_ffi.calloc.free(pairs);
      }
    } finally {
      c_aether_viewport_free(secondVp);
      c_aether_viewport_free(vp);
      c_aether_state_store_free(store);
    }
  });

  test(
    'Flutter platform header & tokens fallback work without proto edits',
    () {
      try {
        withUtf8Bytes('flutter', c_aether_set_native_platform);
        final headerCursor = cBridgeReadBytes(
          c_aether_native_asset_headers,
          c_aether_read_result_bytes,
        );
        expect(headerCursor.length, greaterThanOrEqualTo(4));
        final bd = ByteData.sublistView(headerCursor);
        final count = bd.getInt32(0, Endian.little);
        var offset = 4;
        String readCursorStr() {
          final len = bd.getInt32(offset, Endian.little);
          offset += 4;
          if (len <= 0) {
            return '';
          }
          final str = utf8.decode(
            Uint8List.sublistView(headerCursor, offset, offset + len),
          );
          offset += len;
          return str;
        }

        final headers = <String, String>{};
        for (var i = 0; i < count; i++) {
          final k = readCursorStr();
          final v = readCursorStr();
          headers[k] = v;
        }
        // Flutter renders with the design tokens of the OS it runs on.
        final hostTokenPlatform = Platform.isIOS
            ? 'ios'
            : Platform.isMacOS
            ? 'macos'
            : 'android';
        expect(headers['X-Aether-Platform'], equals(hostTokenPlatform));

        // Wire-encoded `LayoutResponse { visual_tree: UIScreen { root: UINode {} }, tokens_hash: "deadbeef" }`.
        final layoutResp = Uint8List.fromList(<int>[
          0x12,
          0x02,
          0x1A,
          0x00,
          0x3A,
          0x08,
          ...utf8.encode('deadbeef'),
        ]);
        final fetchBytes = withNativeBytes(
          layoutResp,
          (ptr, len) => cBridgeReadBytes(
            (ob, bc) => c_aether_native_assets_to_fetch(ptr, len, ob, bc),
            c_aether_read_result_bytes,
          ),
        );
        final decoded = utf8.decode(fetchBytes);
        expect(
          decoded,
          contains('/_aether/styles/tokens.$hostTokenPlatform.deadbeef.pb'),
        );
      } finally {
        c_aether_set_native_platform(ffi.nullptr, 0);
      }
    },
  );
}
