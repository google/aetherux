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

/// Test-only style linker and protobuf fixture builder for Aether Flutter SDK
/// unit and widget tests (`client/flutter/devtools`).
@ffi.DefaultAsset('package:aether_flutter_devtools/aether_flutter_devtools')
library;

import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:ffi/ffi.dart' as pkg_ffi;

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_dev_read_result_bytes',
  isLeaf: true,
)
external int _devReadResultBytes(ffi.Pointer<ffi.Uint8> outBuf, int bufCap);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_dev_link_screen')
external int _devLinkScreen(
  ffi.Pointer<ffi.Uint8> screenPtr,
  int screenLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<ffi.Size Function(ffi.Pointer<ffi.Uint8>, ffi.Size)>(
  symbol: 'c_aether_dev_style_table_bytes',
)
external int _devStyleTableBytes(ffi.Pointer<ffi.Uint8> outBuf, int bufCap);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_dev_build_layout_response_json')
external int _devBuildLayoutResponseJson(
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_dev_encode_state_delta_json')
external int _devEncodeStateDeltaJson(
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_dev_encode_resource_pb')
external int _devEncodeResourcePb(
  ffi.Pointer<ffi.Uint8> bodyPtr,
  int bodyLen,
  ffi.Pointer<ffi.Uint8> idPtr,
  int idLen,
  ffi.Pointer<ffi.Uint8> appendPtr,
  int appendLen,
  ffi.Pointer<ffi.Uint8> cursorPtr,
  int cursorLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Int32,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_dev_encode_proto_json')
external int _devEncodeProtoJson(
  int kind,
  ffi.Pointer<ffi.Uint8> jsonPtr,
  int jsonLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

@ffi.Native<
  ffi.IntPtr Function(
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
    ffi.Pointer<ffi.Uint8>,
    ffi.Size,
  )
>(symbol: 'c_aether_dev_build_native_asset_pb')
external int _devBuildNativeAssetPb(
  ffi.Pointer<ffi.Uint8> kindPtr,
  int kindLen,
  ffi.Pointer<ffi.Uint8> hashPtr,
  int hashLen,
  ffi.Pointer<ffi.Uint8> outBuf,
  int bufCap,
);

Uint8List? _callOptionalBytes(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) callFn,
) {
  const inlineCap = 4096;
  final scratch = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
  try {
    final len = callFn(scratch, inlineCap);
    if (len < 0) {
      return null;
    }
    if (len == 0) {
      return Uint8List(0);
    }
    if (len <= inlineCap) {
      return Uint8List.fromList(scratch.asTypedList(len));
    }
    final heap = pkg_ffi.calloc<ffi.Uint8>(len);
    try {
      final read = _devReadResultBytes(heap, len);
      return Uint8List.fromList(heap.asTypedList(read < len ? read : len));
    } finally {
      pkg_ffi.calloc.free(heap);
    }
  } finally {
    pkg_ffi.calloc.free(scratch);
  }
}

R _withUtf8<R>(String s, R Function(ffi.Pointer<ffi.Uint8> ptr, int len) body) {
  final encoded = utf8.encode(s);
  if (encoded.isEmpty) {
    return body(ffi.nullptr, 0);
  }
  final buf = pkg_ffi.calloc<ffi.Uint8>(encoded.length);
  try {
    buf.asTypedList(encoded.length).setAll(0, encoded);
    return body(buf, encoded.length);
  } finally {
    pkg_ffi.calloc.free(buf);
  }
}

/// Test-only helper exposing `InlineLinker` and JSON-to-protobuf fixture
/// builders for Dart/Flutter tests.
final class FlutterDevtools {
  const FlutterDevtools._();

  /// Returns the serialized process-wide `StyleTable` accumulated by linked
  /// screens so far.
  static Uint8List styleTableBytes() =>
      _callOptionalBytes(_devStyleTableBytes) ?? Uint8List(0);

  /// Links serialized `UIScreen` bytes into the process `StyleTable`.
  static Uint8List? linkScreenBytes(Uint8List rawScreen) {
    final buf = pkg_ffi.calloc<ffi.Uint8>(
      rawScreen.isEmpty ? 1 : rawScreen.length,
    );
    try {
      if (rawScreen.isNotEmpty) {
        buf.asTypedList(rawScreen.length).setAll(0, rawScreen);
      }
      return _callOptionalBytes(
        (ob, bc) => _devLinkScreen(buf, rawScreen.length, ob, bc),
      );
    } finally {
      pkg_ffi.calloc.free(buf);
    }
  }

  /// Builds a linked `LayoutResponse` protobuf from [screenSpec] and updates
  /// [styleTableBytes].
  static Uint8List buildLayoutResponse(Map<String, Object?> screenSpec) {
    final rawJson = jsonEncode(screenSpec);
    final result = _withUtf8(
      rawJson,
      (ptr, len) => _callOptionalBytes(
        (ob, bc) => _devBuildLayoutResponseJson(ptr, len, ob, bc),
      ),
    );
    if (result == null) {
      throw StateError('Failed to build linked LayoutResponse from fixture.');
    }
    return result;
  }

  /// Encodes a JSON list of `StatePatchOperation` maps into serialized
  /// `StateDelta` protobuf bytes.
  static Uint8List encodeStateDelta(List<Object?> operations) {
    final rawJson = jsonEncode(operations);
    final result = _withUtf8(
      rawJson,
      (ptr, len) => _callOptionalBytes(
        (ob, bc) => _devEncodeStateDeltaJson(ptr, len, ob, bc),
      ),
    );
    if (result == null) {
      throw StateError('Failed to encode StateDelta fixture.');
    }
    return result;
  }

  /// Encodes a resource response JSON body into an `application/x-protobuf`
  /// `LayoutResponse` carrying `resource_state_delta`.
  static Uint8List encodeResourceProtobuf({
    required Object? body,
    required String id,
    String appendKey = '',
    String cursorKey = '',
  }) {
    final bodyJson = jsonEncode(body);
    final result = _withUtf8(
      bodyJson,
      (bPtr, bLen) => _withUtf8(
        id,
        (iPtr, iLen) => _withUtf8(
          appendKey,
          (aPtr, aLen) => _withUtf8(
            cursorKey,
            (cPtr, cLen) => _callOptionalBytes(
              (ob, bc) => _devEncodeResourcePb(
                bPtr,
                bLen,
                iPtr,
                iLen,
                aPtr,
                aLen,
                cPtr,
                cLen,
                ob,
                bc,
              ),
            ),
          ),
        ),
      ),
    );
    if (result == null) {
      throw StateError('Failed to encode resource protobuf fixture.');
    }
    return result;
  }

  /// Encodes a JSON fixture object as protobuf wire bytes (`kind`: 0=Command,
  /// 1=Action, 2=Expr, 3=LiteralValue, 6=UINode/SvgScene).
  static Uint8List encodeProtoJson(int kind, Object? spec) {
    final rawJson = jsonEncode(spec);
    final result = _withUtf8(
      rawJson,
      (ptr, len) => _callOptionalBytes(
        (ob, bc) => _devEncodeProtoJson(kind, ptr, len, ob, bc),
      ),
    );
    if (result == null) {
      throw StateError('Failed to encode proto JSON for kind=$kind.');
    }
    return result;
  }

  /// Builds a serialized `StyleTable` (`kind: 'style_table'`) or `DesignTokens`
  /// (`kind: 'tokens'`) native asset protobuf stamped with [hash].
  static Uint8List buildNativeAssetProtobuf({
    required String kind,
    required String hash,
  }) {
    final result = _withUtf8(
      kind,
      (kPtr, kLen) => _withUtf8(
        hash,
        (hPtr, hLen) => _callOptionalBytes(
          (ob, bc) => _devBuildNativeAssetPb(kPtr, kLen, hPtr, hLen, ob, bc),
        ),
      ),
    );
    if (result == null) {
      throw StateError(
        'Failed to build native asset protobuf for kind=$kind, hash=$hash.',
      );
    }
    return result;
  }
}
