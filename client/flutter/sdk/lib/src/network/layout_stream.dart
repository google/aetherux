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

/// Native streamed layouts (STATE_SEMANTICS.md §27 rule 6).
///
/// A layout request that accepts [LayoutStream.contentType] may be
/// answered with one chunked response of frames: the shell (frame 0, a
/// `LayoutResponse` whose streamed `SUSPENSE`s hold only their `FALLBACK`),
/// then one frame per suspense carrying the `tree_patches` that deliver its
/// content. The fetch reads frame 0 and hands it on as the layout; the rest
/// waits in [LayoutStreams] until the controller applies those bytes,
/// and then follows into the same viewport frame by frame. Android's
/// `LayoutStream`.
library;

import 'dart:async';
import 'dart:typed_data';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';

/// Streamed layout constants.
abstract final class LayoutStream {
  /// The media type of a streamed layout response, and the `Accept` value
  /// that asks for one.
  static const String contentType = 'application/x-aether-layout-stream';

  /// The `Accept` header of a layout request: the stream preferred, a whole
  /// layout accepted.
  static const String accept =
      '$contentType, application/x-protobuf, application/octet-stream';

  /// Whether a response's `Content-Type` header value is a streamed layout.
  static bool isStream(String? contentTypeHeader) {
    if (contentTypeHeader == null) {
      return false;
    }
    return contentTypeHeader.split(';').first.trim().toLowerCase() ==
        contentType;
  }

  /// The length header of the next frame in [buffered] (only its first 10
  /// bytes are read, by the core): `-1` incomplete, `-2` malformed,
  /// otherwise `(headerLen << 32) | payloadLen`.
  static int frameHeader(Uint8List buffered) {
    if (buffered.isEmpty) {
      return -1;
    }
    final prefix = Uint8List.sublistView(
      buffered,
      0,
      buffered.length < 10 ? buffered.length : 10,
    );
    return withNativeBytes(
      prefix,
      (ptr, len) => core.c_aether_layout_stream_frame_header(ptr, len),
    );
  }
}

/// Reads the frames of a streamed layout response as its chunks arrive.
final class LayoutStreamReader {
  /// Reads [chunks] (an `HttpClientResponse`, or a test's stream).
  LayoutStreamReader(
    Stream<List<int>> chunks, {
    int Function(Uint8List buffered)? frameHeader,
  }) : _chunks = StreamIterator<List<int>>(chunks),
       _frameHeader = frameHeader ?? LayoutStream.frameHeader;

  final StreamIterator<List<int>> _chunks;
  final int Function(Uint8List buffered) _frameHeader;
  Uint8List _buf = Uint8List(0);

  /// The next frame, or `null` at the end of the stream. Throws a
  /// [FormatException] for a malformed stream or one that ends inside a frame.
  Future<Uint8List?> nextFrame() async {
    while (true) {
      if (_buf.isNotEmpty) {
        final header = _frameHeader(_buf);
        if (header == -2) {
          throw const FormatException('Malformed layout stream frame');
        }
        if (header >= 0) {
          final headerLen = header >> 32;
          final total = headerLen + (header & 0xffffffff);
          if (_buf.length >= total) {
            final frame = Uint8List.fromList(
              Uint8List.sublistView(_buf, headerLen, total),
            );
            _buf = Uint8List.fromList(Uint8List.sublistView(_buf, total));
            return frame;
          }
        }
      }
      if (!await _chunks.moveNext()) {
        if (_buf.isEmpty) {
          return null;
        }
        throw const FormatException('Layout stream ended inside a frame');
      }
      final chunk = _chunks.current;
      final grown = Uint8List(_buf.length + chunk.length)
        ..setRange(0, _buf.length, _buf)
        ..setRange(_buf.length, _buf.length + chunk.length, chunk);
      _buf = grown;
    }
  }

  /// Stops reading (the response is cancelled).
  Future<void> cancel() => _chunks.cancel();
}

/// The streamed layouts whose shell was fetched but not yet applied, keyed by
/// the shell's bytes. Android's `LayoutStreams`.
final class LayoutStreams {
  LayoutStreams._();

  /// The process-wide registry.
  static final LayoutStreams instance = LayoutStreams._();

  static const int _maxPending = 4;
  static const Duration _maxAge = Duration(seconds: 30);

  final List<({Uint8List shell, LayoutStreamReader reader, DateTime at})>
  _pending = [];

  /// Holds [reader], the rest of the stream whose frame 0 is [shell], until
  /// [shell] is applied.
  void register(Uint8List shell, LayoutStreamReader reader) {
    final now = DateTime.now();
    _pending.removeWhere((p) {
      final old = now.difference(p.at) > _maxAge;
      if (old) {
        unawaited(p.reader.cancel());
      }
      return old;
    });
    _pending.add((shell: shell, reader: reader, at: now));
    while (_pending.length > _maxPending) {
      unawaited(_pending.removeAt(0).reader.cancel());
    }
  }

  /// The rest of the stream whose frame 0 is [applied], if one waits.
  LayoutStreamReader? claim(Uint8List applied) {
    for (var i = 0; i < _pending.length; i++) {
      if (_sameBytes(_pending[i].shell, applied)) {
        return _pending.removeAt(i).reader;
      }
    }
    return null;
  }

  static bool _sameBytes(Uint8List a, Uint8List b) {
    if (identical(a, b)) {
      return true;
    }
    if (a.length != b.length) {
      return false;
    }
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) {
        return false;
      }
    }
    return true;
  }

  /// Reads frame 0 of the streamed response [chunks] and registers the rest
  /// under the bytes [complete] makes of it (the bytes that will be applied).
  /// Returns those bytes, or `null` when the stream has no frame or [complete]
  /// refuses it.
  Future<Uint8List?> readShell(
    Stream<List<int>> chunks, {
    Uint8List? Function(Uint8List shell)? complete,
  }) async {
    final reader = LayoutStreamReader(chunks);
    final Uint8List? shell;
    try {
      shell = await reader.nextFrame();
    } on Object {
      unawaited(reader.cancel());
      rethrow;
    }
    final bytes = shell == null ? null : (complete ?? (b) => b)(shell);
    if (bytes == null) {
      unawaited(reader.cancel());
      return null;
    }
    register(bytes, reader);
    return bytes;
  }
}
