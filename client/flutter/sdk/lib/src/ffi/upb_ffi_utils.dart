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
import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:ffi/ffi.dart' as pkg_ffi;

const int _outScratchCap = 512;
const int _keyScratchCap = 256;

/// Isolate-local scratch buffer for zero-malloc reads of common short strings
/// and byte payloads (`<= 512` bytes). Dart isolates are single-threaded, so a
/// top-level buffer per isolate is race-free.
final ffi.Pointer<ffi.Uint8> _outScratch = pkg_ffi.calloc<ffi.Uint8>(
  _outScratchCap,
);

/// Separate isolate-local scratch buffer for map lookup keys (`<= 256` bytes)
/// so keyed reads never alias [_outScratch].
final ffi.Pointer<ffi.Uint8> _keyScratch = pkg_ffi.calloc<ffi.Uint8>(
  _keyScratchCap,
);

/// Reads a UTF-8 string from an idempotent UPB C-ABI accessor that returns the
/// full byte length and copies when `len <= bufCap`.
String upbReadString(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) readFn,
) {
  final len = readFn(_outScratch, _outScratchCap);
  if (len <= 0) {
    return '';
  }
  if (len <= _outScratchCap) {
    return utf8.decode(_outScratch.asTypedList(len), allowMalformed: true);
  }
  final heap = pkg_ffi.calloc<ffi.Uint8>(len);
  try {
    final retry = readFn(heap, len);
    final n = retry < len ? retry : len;
    if (n <= 0) {
      return '';
    }
    return utf8.decode(heap.asTypedList(n), allowMalformed: true);
  } finally {
    pkg_ffi.calloc.free(heap);
  }
}

/// Reads an optional byte slice from an idempotent UPB C-ABI accessor,
/// returning `null` when empty/unset.
Uint8List? upbReadBytes(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) readFn,
) {
  final len = readFn(_outScratch, _outScratchCap);
  if (len <= 0) {
    return null;
  }
  if (len <= _outScratchCap) {
    return Uint8List.fromList(_outScratch.asTypedList(len));
  }
  final heap = pkg_ffi.calloc<ffi.Uint8>(len);
  try {
    final retry = readFn(heap, len);
    final n = retry < len ? retry : len;
    if (n <= 0) {
      return null;
    }
    return Uint8List.fromList(heap.asTypedList(n));
  } finally {
    pkg_ffi.calloc.free(heap);
  }
}

/// Reads a UTF-8 value from a keyed UPB map C-ABI accessor without allocating
/// heap buffers on common keys/values.
String upbReadKeyedString(
  String key,
  int Function(
    ffi.Pointer<ffi.Uint8> keyPtr,
    int keyLen,
    ffi.Pointer<ffi.Uint8> outBuf,
    int bufCap,
  )
  readFn,
) {
  final keyBytes = utf8.encode(key);
  final keyLen = keyBytes.length;
  if (keyLen <= _keyScratchCap) {
    _keyScratch.asTypedList(keyLen).setAll(0, keyBytes);
    return upbReadString(
      (outBuf, bufCap) => readFn(_keyScratch, keyLen, outBuf, bufCap),
    );
  }
  final heapKey = pkg_ffi.calloc<ffi.Uint8>(keyLen);
  try {
    heapKey.asTypedList(keyLen).setAll(0, keyBytes);
    return upbReadString(
      (outBuf, bufCap) => readFn(heapKey, keyLen, outBuf, bufCap),
    );
  } finally {
    pkg_ffi.calloc.free(heapKey);
  }
}

/// Calls [body] with UTF-8 bytes of [value] copied into native memory for the
/// duration of [body].
R withUtf8Bytes<R>(
  String value,
  R Function(ffi.Pointer<ffi.Uint8> ptr, int len) body,
) {
  final encoded = utf8.encode(value);
  final len = encoded.length;
  if (len == 0) {
    return body(ffi.nullptr, 0);
  }
  final buf = pkg_ffi.calloc<ffi.Uint8>(len);
  try {
    buf.asTypedList(len).setAll(0, encoded);
    return body(buf, len);
  } finally {
    pkg_ffi.calloc.free(buf);
  }
}

/// Calls [body] with `nullptr, 0` when [value] is `null`, or UTF-8 bytes of
/// [value] when non-null (distinguishing `None` from `Some("")` across C ABI).
R withOptionalUtf8Bytes<R>(
  String? value,
  R Function(ffi.Pointer<ffi.Uint8> ptr, int len) body,
) {
  if (value == null) {
    return body(ffi.nullptr, 0);
  }
  final encoded = utf8.encode(value);
  final len = encoded.length;
  // Allocate 1 byte when `value.isEmpty` so `ptr` is non-null (`Some("")`).
  final buf = pkg_ffi.calloc<ffi.Uint8>(len == 0 ? 1 : len);
  try {
    if (len > 0) {
      buf.asTypedList(len).setAll(0, encoded);
    }
    return body(buf, len);
  } finally {
    pkg_ffi.calloc.free(buf);
  }
}

/// Calls [body] with [bytes] copied into native memory for the duration of
/// [body].
R withNativeBytes<R>(
  Uint8List bytes,
  R Function(ffi.Pointer<ffi.Uint8> ptr, int len) body,
) {
  final len = bytes.length;
  if (len == 0) {
    final sentinel = pkg_ffi.calloc<ffi.Uint8>(1);
    try {
      return body(sentinel, 0);
    } finally {
      pkg_ffi.calloc.free(sentinel);
    }
  }
  final buf = pkg_ffi.calloc<ffi.Uint8>(len);
  try {
    buf.asTypedList(len).setAll(0, bytes);
    return body(buf, len);
  } finally {
    pkg_ffi.calloc.free(buf);
  }
}

/// Reads a byte buffer from a `c_aether_*` C-ABI call that parks overflowing
/// outputs in thread-local storage (`c_aether_read_result_bytes`), ensuring
/// side-effecting calls execute once.
Uint8List cBridgeReadBytes(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) callFn,
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) readParkedFn,
) {
  final len = callFn(_outScratch, _outScratchCap);
  if (len <= 0) {
    return Uint8List(0);
  }
  if (len <= _outScratchCap) {
    return Uint8List.fromList(_outScratch.asTypedList(len));
  }
  final heap = pkg_ffi.calloc<ffi.Uint8>(len);
  try {
    final read = readParkedFn(heap, len);
    final n = read < len ? read : len;
    if (n <= 0) {
      return Uint8List(0);
    }
    return Uint8List.fromList(heap.asTypedList(n));
  } finally {
    pkg_ffi.calloc.free(heap);
  }
}

/// Same as [cBridgeReadBytes] for signed-return `c_aether_*` calls where `< 0`
/// indicates `None` / blocked / error.
Uint8List? cBridgeReadOptionalBytes(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) callFn,
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) readParkedFn,
) {
  final len = callFn(_outScratch, _outScratchCap);
  if (len < 0) {
    return null;
  }
  if (len == 0) {
    return Uint8List(0);
  }
  if (len <= _outScratchCap) {
    return Uint8List.fromList(_outScratch.asTypedList(len));
  }
  final heap = pkg_ffi.calloc<ffi.Uint8>(len);
  try {
    final read = readParkedFn(heap, len);
    final n = read < len ? read : len;
    return Uint8List.fromList(heap.asTypedList(n));
  } finally {
    pkg_ffi.calloc.free(heap);
  }
}

/// Decodes a UTF-8 string from [cBridgeReadBytes].
String cBridgeReadString(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) callFn,
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) readParkedFn,
) {
  final bytes = cBridgeReadBytes(callFn, readParkedFn);
  if (bytes.isEmpty) {
    return '';
  }
  return utf8.decode(bytes, allowMalformed: true);
}

/// Decodes an optional UTF-8 string from [cBridgeReadOptionalBytes].
String? cBridgeReadOptionalString(
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) callFn,
  int Function(ffi.Pointer<ffi.Uint8> outBuf, int bufCap) readParkedFn,
) {
  final bytes = cBridgeReadOptionalBytes(callFn, readParkedFn);
  if (bytes == null) {
    return null;
  }
  if (bytes.isEmpty) {
    return '';
  }
  return utf8.decode(bytes, allowMalformed: true);
}
