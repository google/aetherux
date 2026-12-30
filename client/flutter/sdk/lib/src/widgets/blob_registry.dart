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
import 'dart:math' as math;
import 'dart:typed_data';

import '../protocol/client_protocol.dart';
import '../state/observable_state_store.dart';

/// Lightweight metadata returned to Boa scripts for a host-owned binary blob.
final class BlobHandle {
  /// Creates a [BlobHandle].
  const BlobHandle({
    required this.blobId,
    required this.mimeType,
    required this.byteLength,
    this.name = '',
  });

  /// Opaque `blob_<lowercase-uuid>` identifier.
  final String blobId;

  /// Sanitized `type/subtype` MIME type.
  final String mimeType;

  /// Payload size in bytes.
  final int byteLength;

  /// Optional sanitized display filename (empty when omitted).
  final String name;

  /// Serializes this handle to the `< 500 B` JSON map handed to scripts.
  Map<String, Object> toJson() {
    final map = <String, Object>{
      'blobId': blobId,
      'mimeType': mimeType,
      'byteLength': byteLength,
    };
    if (name.isNotEmpty) {
      map['name'] = name;
    }
    return map;
  }

  @override
  bool operator ==(Object other) =>
      other is BlobHandle &&
      other.blobId == blobId &&
      other.mimeType == mimeType &&
      other.byteLength == byteLength &&
      other.name == name;

  @override
  int get hashCode => Object.hash(blobId, mimeType, byteLength, name);
}

/// Ownership attributes scoping a blob inside a [StateStore].
final class BlobOwner {
  /// Creates a [BlobOwner].
  const BlobOwner({
    this.isTrusted = true,
    this.isMcpGuest = false,
    this.sessionOrigin,
  });

  /// Whether the owning route is trusted.
  final bool isTrusted;

  /// Whether the owning route is an `<McpApp>` guest.
  final bool isMcpGuest;

  /// Optional session origin/namespace isolating multi-origin sessions.
  final String? sessionOrigin;

  @override
  bool operator ==(Object other) =>
      other is BlobOwner &&
      other.isTrusted == isTrusted &&
      other.isMcpGuest == isMcpGuest &&
      other.sessionOrigin == sessionOrigin;

  @override
  int get hashCode => Object.hash(isTrusted, isMcpGuest, sessionOrigin);
}

/// Exception thrown when a blob exceeds the per-store byte or count budget,
/// or when an expanded request body exceeds the maximum size.
final class BlobBudgetExceededException implements Exception {
  /// Creates a [BlobBudgetExceededException].
  const BlobBudgetExceededException(this.message);

  /// Human-readable error message.
  final String message;

  @override
  String toString() => message;
}

/// Prepared streaming request body built from blobs without buffering large
/// payloads in the Dart heap.
final class PreparedBlobBody {
  /// Creates a [PreparedBlobBody].
  const PreparedBlobBody({
    required this.contentLength,
    required this.openStream,
    this.contentType,
    this.overrideContentType = false,
  });

  /// Exact UTF-8 / binary byte length sent as `Content-Length`.
  final int contentLength;

  /// Opens a fresh byte stream for one HTTP hop.
  final Stream<List<int>> Function() openStream;

  /// Optional MIME type or `multipart/form-data; boundary=...` header.
  final String? contentType;

  /// Whether [contentType] replaces a caller-supplied `Content-Type`.
  final bool overrideContentType;
}

final class _BlobEntry {
  const _BlobEntry({
    required this.handle,
    required this.owner,
    this.bytes,
    this.file,
  });

  final BlobHandle handle;
  final BlobOwner owner;
  final Uint8List? bytes;
  final File? file;
}

final class _StoreBucket {
  int maxBytes = AetherBlobRegistry.defaultMaxStoreBytes;
  int totalBytes = 0;
  final Map<String, _BlobEntry> entries = <String, _BlobEntry>{};
}

final class _CompiledMultipartPart {
  const _CompiledMultipartPart(
    this.headerBytes, {
    this.inlineBytes,
    this.blobId,
  });

  final Uint8List headerBytes;
  final Uint8List? inlineBytes;
  final String? blobId;
}

final class _ResolvedSubKey {
  const _ResolvedSubKey({
    required this.bytes,
    required this.blobId,
    required this.base64,
    required this.expandedLen,
  });

  final Uint8List bytes;
  final String blobId;
  final bool base64;
  final int expandedLen;
}

final class _SubSegment {
  const _SubSegment.literal(this.start, this.end)
    : blobId = null,
      base64 = false;
  const _SubSegment.blob(this.blobId, {required this.base64})
    : start = 0,
      end = 0;

  final int start;
  final int end;
  final String? blobId;
  final bool base64;
}

/// Session-scoped registry of opaque binary blobs keyed weakly by [StateStore].
///
/// Blobs up to [tempFileThresholdBytes] (512 KiB) stay in memory; larger blobs
/// spill to private temp files under `Directory.systemTemp/aether_blobs`. All
/// entries and backing temp files are deleted on [release] and [releaseAll]
/// (invoked from `ActionDispatcher.dispose`).
final class AetherBlobRegistry {
  AetherBlobRegistry._();

  /// Shared singleton registry.
  static final AetherBlobRegistry instance = AetherBlobRegistry._();

  /// Default per-store byte budget (128 MiB).
  static const int defaultMaxStoreBytes = 128 * 1024 * 1024;

  /// Maximum simultaneous blobs per store.
  static const int maxBlobCount = 512;

  /// Default `fetch(..., { responseType: 'blob' })` cap (32 MiB).
  static const int defaultFetchMaxBytes = 32 * 1024 * 1024;

  /// Threshold above which blobs spill to a temp file (512 KiB).
  static const int tempFileThresholdBytes = 512 * 1024;

  /// Maximum MIME type byte length.
  static const int maxMimeBytes = 256;

  /// Maximum sanitized filename byte length.
  static const int maxNameBytes = 255;

  /// Maximum multipart parts per `fetch` call.
  static const int maxMultipartParts = 64;

  /// Maximum multipart part name byte length.
  static const int maxMultipartNameBytes = 256;

  /// Maximum placeholder keys in `bodyBlobSubstitutions`.
  static const int maxSubstitutions = 16;

  /// Maximum placeholder key byte length.
  static const int maxSubKeyBytes = 128;

  /// Maximum total placeholder replacements per request.
  static const int maxSubOccurrences = 64;

  /// Maximum expanded request body size (128 MiB).
  static const int maxExpandedBodyBytes = 128 * 1024 * 1024;

  /// URL scheme prefix used for native `<Image src="aether-blob://...">`.
  static const String urlPrefix = 'aether-blob://';

  static const int _base64ChunkBytes = 48 * 1024; // divisible by 3
  static const Set<String> _safeImageMimes = <String>{
    'image/png',
    'image/jpeg',
    'image/jpg',
    'image/gif',
    'image/webp',
    'image/avif',
  };
  static const String _hex = '0123456789abcdef';

  final Expando<_StoreBucket> _buckets = Expando<_StoreBucket>(
    'AetherBlobRegistry',
  );
  final math.Random _rng = math.Random.secure();

  _StoreBucket _bucketFor(StateStore store) =>
      _buckets[store] ??= _StoreBucket();

  String _nextUuidV4() {
    final bytes = Uint8List(16);
    for (var i = 0; i < 16; i++) {
      bytes[i] = _rng.nextInt(256);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    final sb = StringBuffer();
    for (var i = 0; i < 16; i++) {
      if (i == 4 || i == 6 || i == 8 || i == 10) {
        sb.writeCharCode(0x2d);
      }
      sb
        ..write(_hex[(bytes[i] >> 4) & 0xf])
        ..write(_hex[bytes[i] & 0xf]);
    }
    return sb.toString();
  }

  String _nextBoundary() {
    final sb = StringBuffer('----AetherBlob');
    for (var i = 0; i < 16; i++) {
      final b = _rng.nextInt(256);
      sb
        ..write(_hex[(b >> 4) & 0xf])
        ..write(_hex[b & 0xf]);
    }
    return sb.toString();
  }

  File _newTempFile(String blobId) {
    final dir = Directory(
      '${Directory.systemTemp.path}${Platform.pathSeparator}aether_blobs',
    );
    if (!dir.existsSync()) {
      dir.createSync(recursive: true);
    }
    return File('${dir.path}${Platform.pathSeparator}$blobId.bin');
  }

  static void _deleteQuietly(File? file) {
    if (file == null) {
      return;
    }
    try {
      if (file.existsSync()) {
        file.deleteSync();
      }
    } on Object {
      // Best-effort cleanup.
    }
  }

  /// Validates canonical `blob_<lowercase-uuid>` syntax before lookup.
  static bool isValidBlobId(String id) {
    if (id.length != 41 || !id.startsWith('blob_')) {
      return false;
    }
    for (var i = 0; i < 36; i++) {
      final c = id.codeUnitAt(i + 5);
      if (i == 8 || i == 13 || i == 18 || i == 23) {
        if (c != 0x2d) {
          return false;
        }
      } else {
        final isHex = (c >= 0x30 && c <= 0x39) || (c >= 0x61 && c <= 0x66);
        if (!isHex) {
          return false;
        }
      }
    }
    return true;
  }

  /// Extracts a valid `blobId` from an `aether-blob://` URL, or returns `null`.
  static String? extractBlobIdFromUrl(String url) {
    if (!url.startsWith(urlPrefix)) {
      return null;
    }
    final id = url.substring(urlPrefix.length);
    return isValidBlobId(id) ? id : null;
  }

  /// Returns whether [mimeType] is an allowed raster image MIME type for
  /// `<Image src="aether-blob://...">` (SVG is excluded).
  static bool isSafeImageMime(String mimeType) =>
      _safeImageMimes.contains(mimeType.trim().toLowerCase());

  /// Sanitizes a MIME type string to `type/subtype`, defaulting to
  /// `application/octet-stream`.
  static String sanitizeMimeType(String? raw) {
    if (raw == null || raw.isEmpty) {
      return 'application/octet-stream';
    }
    final semi = raw.indexOf(';');
    final base = (semi >= 0 ? raw.substring(0, semi) : raw)
        .trim()
        .toLowerCase();
    if (base.isEmpty || base.length > maxMimeBytes) {
      return 'application/octet-stream';
    }
    final slash = base.indexOf('/');
    if (slash <= 0 ||
        slash == base.length - 1 ||
        base.indexOf('/', slash + 1) >= 0) {
      return 'application/octet-stream';
    }
    for (var i = 0; i < base.length; i++) {
      final c = base.codeUnitAt(i);
      final ok =
          (c >= 0x61 && c <= 0x7a) ||
          (c >= 0x30 && c <= 0x39) ||
          c == 0x2f ||
          c == 0x2d ||
          c == 0x2e ||
          c == 0x2b ||
          c == 0x5f;
      if (!ok) {
        return 'application/octet-stream';
      }
    }
    return base;
  }

  /// Sanitizes a filename (strips separators, quotes, `..`, and control chars).
  static String sanitizeName(String? raw) {
    if (raw == null || raw.isEmpty) {
      return '';
    }
    final sb = StringBuffer();
    var utf8Len = 0;
    var lastDot = false;
    for (final rune in raw.runes) {
      if (rune <= 0x1f ||
          rune == 0x7f ||
          rune == 0x2f ||
          rune == 0x5c ||
          rune == 0x22) {
        lastDot = false;
        continue;
      }
      if (rune == 0x2e && lastDot) {
        continue;
      }
      final ch = String.fromCharCode(rune);
      final chLen = utf8.encode(ch).length;
      if (utf8Len + chLen > maxNameBytes) {
        break;
      }
      sb.write(ch);
      utf8Len += chLen;
      lastDot = rune == 0x2e;
    }
    var out = sb.toString();
    while (out.startsWith('.')) {
      out = out.substring(1);
    }
    while (out.endsWith('.')) {
      out = out.substring(0, out.length - 1);
    }
    return out.trim();
  }

  /// Validates a multipart field name (printable ASCII excluding `"` and `\`).
  static bool isValidMultipartName(String raw) {
    if (raw.isEmpty) {
      return false;
    }
    final bytes = utf8.encode(raw);
    if (bytes.length > maxMultipartNameBytes) {
      return false;
    }
    for (final b in bytes) {
      if (b < 0x20 || b > 0x7e || b == 0x22 || b == 0x5c) {
        return false;
      }
    }
    return true;
  }

  /// Validates a `bodyBlobSubstitutions` placeholder key.
  static bool isValidPlaceholderKey(String raw) {
    if (raw.isEmpty) {
      return false;
    }
    final bytes = utf8.encode(raw);
    if (bytes.length > maxSubKeyBytes) {
      return false;
    }
    for (final b in bytes) {
      if (b < 0x20 || b > 0x7e) {
        return false;
      }
    }
    return true;
  }

  /// Best-effort MIME guess from a filename extension.
  static String guessMimeFromName(String name) {
    final dot = name.lastIndexOf('.');
    if (dot < 0 || dot == name.length - 1) {
      return 'application/octet-stream';
    }
    switch (name.substring(dot + 1).toLowerCase()) {
      case 'png':
        return 'image/png';
      case 'jpg':
      case 'jpeg':
        return 'image/jpeg';
      case 'gif':
        return 'image/gif';
      case 'webp':
        return 'image/webp';
      case 'avif':
        return 'image/avif';
      case 'svg':
        return 'image/svg+xml';
      case 'pdf':
        return 'application/pdf';
      case 'json':
        return 'application/json';
      case 'txt':
      case 'md':
      case 'csv':
        return 'text/plain';
      case 'glb':
        return 'model/gltf-binary';
      case 'gltf':
        return 'model/gltf+json';
      case 'mp3':
        return 'audio/mpeg';
      case 'wav':
        return 'audio/wav';
      case 'mp4':
        return 'video/mp4';
      default:
        return 'application/octet-stream';
    }
  }

  /// Sets the maximum total bytes retained for [store] (default 128 MiB).
  void setMaxStoreBytes(StateStore store, int maxBytes) {
    _bucketFor(store).maxBytes = math.max(0, maxBytes);
  }

  /// Returns the remaining byte budget for [store].
  int remainingBytes(StateStore store) {
    final bucket = _buckets[store];
    if (bucket == null) {
      return defaultMaxStoreBytes;
    }
    return math.max(0, bucket.maxBytes - bucket.totalBytes);
  }

  void _checkBudget(_StoreBucket bucket, int additionalBytes) {
    if (bucket.entries.length >= maxBlobCount) {
      throw const BlobBudgetExceededException(
        'Blob count exceeds limit ($maxBlobCount)',
      );
    }
    if (additionalBytes < 0 ||
        bucket.totalBytes > bucket.maxBytes - additionalBytes) {
      throw BlobBudgetExceededException(
        'Blob exceeds session budget (${bucket.maxBytes} bytes)',
      );
    }
  }

  /// Registers [bytes] for [store] and returns its opaque [BlobHandle].
  Future<BlobHandle> register(
    StateStore store,
    Uint8List bytes, {
    String mimeType = 'application/octet-stream',
    String name = '',
    BlobOwner owner = const BlobOwner(),
  }) async {
    final bucket = _bucketFor(store);
    _checkBudget(bucket, bytes.length);
    final blobId = 'blob_${_nextUuidV4()}';
    final cleanMime = sanitizeMimeType(mimeType);
    final cleanName = sanitizeName(name);
    File? file;
    Uint8List? mem;
    if (bytes.length > tempFileThresholdBytes) {
      final dst = _newTempFile(blobId);
      try {
        await dst.writeAsBytes(bytes, flush: true);
      } catch (_) {
        _deleteQuietly(dst);
        rethrow;
      }
      file = dst;
    } else {
      mem = Uint8List.fromList(bytes);
    }
    try {
      _checkBudget(bucket, bytes.length);
    } catch (_) {
      _deleteQuietly(file);
      rethrow;
    }
    final handle = BlobHandle(
      blobId: blobId,
      mimeType: cleanMime,
      byteLength: bytes.length,
      name: cleanName,
    );
    bucket.entries[blobId] = _BlobEntry(
      handle: handle,
      owner: owner,
      bytes: mem,
      file: file,
    );
    bucket.totalBytes += bytes.length;
    return handle;
  }

  /// Streams [stream] into [store]'s registry up to [maxBytes], spilling to a
  /// private temp file once exceeding [tempFileThresholdBytes].
  Future<BlobHandle> registerStream(
    StateStore store,
    Stream<List<int>> stream, {
    required int maxBytes,
    String mimeType = 'application/octet-stream',
    String name = '',
    BlobOwner owner = const BlobOwner(),
    String overflowMessage = '',
    void Function()? onChunkCheck,
    Duration Function()? chunkTimeout,
  }) async {
    final bucket = _bucketFor(store);
    if (bucket.entries.length >= maxBlobCount) {
      throw const BlobBudgetExceededException(
        'Blob count exceeds limit ($maxBlobCount)',
      );
    }
    final effectiveCap = math.min(maxBytes, remainingBytes(store));
    final blobId = 'blob_${_nextUuidV4()}';
    final builder = BytesBuilder(copy: false);
    File? tempFile;
    IOSink? sink;
    var total = 0;
    try {
      final iter = StreamIterator<List<int>>(stream);
      try {
        while (true) {
          onChunkCheck?.call();
          final hasNext = chunkTimeout != null
              ? await iter.moveNext().timeout(chunkTimeout())
              : await iter.moveNext();
          if (!hasNext) {
            break;
          }
          onChunkCheck?.call();
          final chunk = iter.current;
          if (chunk.isEmpty) {
            continue;
          }
          total += chunk.length;
          if (total > effectiveCap) {
            throw BlobBudgetExceededException(
              overflowMessage.isNotEmpty
                  ? overflowMessage
                  : 'Response exceeds maxBytes ($maxBytes bytes)',
            );
          }
          if (sink == null) {
            if (total > tempFileThresholdBytes) {
              tempFile = _newTempFile(blobId);
              sink = tempFile.openWrite();
              if (builder.isNotEmpty) {
                sink.add(builder.takeBytes());
              }
              sink.add(chunk);
            } else {
              builder.add(chunk);
            }
          } else {
            sink.add(chunk);
          }
        }
      } finally {
        await iter.cancel().catchError((_) {});
      }
      if (sink != null) {
        await sink.flush();
        await sink.close();
        sink = null;
      }
    } catch (_) {
      if (sink != null) {
        await sink.close().catchError((_) {});
      }
      _deleteQuietly(tempFile);
      rethrow;
    }
    try {
      _checkBudget(bucket, total);
    } catch (_) {
      _deleteQuietly(tempFile);
      rethrow;
    }
    final handle = BlobHandle(
      blobId: blobId,
      mimeType: sanitizeMimeType(mimeType),
      byteLength: total,
      name: sanitizeName(name),
    );
    bucket.entries[blobId] = _BlobEntry(
      handle: handle,
      owner: owner,
      bytes: tempFile == null ? builder.takeBytes() : null,
      file: tempFile,
    );
    bucket.totalBytes += total;
    return handle;
  }

  /// Copies [file] into [store]'s blob registry within the remaining budget.
  Future<BlobHandle> registerFile(
    StateStore store,
    File file, {
    String mimeType = '',
    String? name,
    BlobOwner owner = const BlobOwner(),
  }) async {
    final effectiveName =
        name ??
        file.uri.pathSegments.where((s) => s.isNotEmpty).lastOrNull ??
        '';
    final resolvedMime =
        (mimeType.isEmpty || mimeType == 'application/octet-stream')
        ? guessMimeFromName(effectiveName)
        : mimeType;
    return registerStream(
      store,
      file.openRead(),
      maxBytes: remainingBytes(store),
      mimeType: resolvedMime,
      name: effectiveName,
      owner: owner,
      overflowMessage: 'Blob exceeds session budget',
    );
  }

  /// Returns metadata for [blobId] if owned by ([store], [owner]), else `null`.
  BlobHandle? stat(
    StateStore store,
    String blobId, {
    BlobOwner owner = const BlobOwner(),
  }) {
    if (!isValidBlobId(blobId)) {
      return null;
    }
    final entry = _buckets[store]?.entries[blobId];
    if (entry == null || entry.owner != owner) {
      return null;
    }
    return entry.handle;
  }

  /// Reads all bytes of [blobId] if owned by ([store], [owner]), else `null`.
  Future<Uint8List?> read(
    StateStore store,
    String blobId, {
    BlobOwner owner = const BlobOwner(),
  }) async {
    if (!isValidBlobId(blobId)) {
      return null;
    }
    final entry = _buckets[store]?.entries[blobId];
    if (entry == null || entry.owner != owner) {
      return null;
    }
    if (entry.bytes != null) {
      return Uint8List.fromList(entry.bytes!);
    }
    final file = entry.file;
    if (file == null) {
      return null;
    }
    try {
      return await file.readAsBytes();
    } on Object {
      return null;
    }
  }

  /// Returns the backing [File] for [blobId] when spilled to disk (for tests).
  File? backingFile(
    StateStore store,
    String blobId, {
    BlobOwner owner = const BlobOwner(),
  }) {
    if (!isValidBlobId(blobId)) {
      return null;
    }
    final entry = _buckets[store]?.entries[blobId];
    if (entry == null || entry.owner != owner) {
      return null;
    }
    return entry.file;
  }

  /// Opens a stream of raw or base64-encoded UTF-8 bytes for [blobId].
  Stream<List<int>> openRead(
    StateStore store,
    String blobId, {
    BlobOwner owner = const BlobOwner(),
    bool encodeBase64 = false,
  }) async* {
    final entry = isValidBlobId(blobId)
        ? _buckets[store]?.entries[blobId]
        : null;
    if (entry == null || entry.owner != owner) {
      throw StateError("fetch: blob '$blobId' was not found");
    }
    if (!encodeBase64) {
      if (entry.bytes != null) {
        yield entry.bytes!;
        return;
      }
      final file = entry.file;
      if (file == null) {
        throw StateError("fetch: blob '$blobId' was not found");
      }
      yield* file.openRead();
      return;
    }
    if (entry.bytes != null) {
      final data = entry.bytes!;
      for (var offset = 0; offset < data.length; offset += _base64ChunkBytes) {
        final end = math.min(offset + _base64ChunkBytes, data.length);
        yield ascii.encode(
          base64.encode(Uint8List.sublistView(data, offset, end)),
        );
      }
      return;
    }
    final file = entry.file;
    if (file == null) {
      throw StateError("fetch: blob '$blobId' was not found");
    }
    var pending = <int>[];
    await for (final chunk in file.openRead()) {
      pending.addAll(chunk);
      final full = (pending.length ~/ _base64ChunkBytes) * _base64ChunkBytes;
      if (full > 0) {
        yield ascii.encode(base64.encode(pending.sublist(0, full)));
        pending = pending.sublist(full);
      }
    }
    if (pending.isNotEmpty) {
      yield ascii.encode(base64.encode(pending));
    }
  }

  /// Releases [blobId] if owned by ([store], [owner]) and removes its temp file.
  bool release(
    StateStore store,
    String blobId, {
    BlobOwner owner = const BlobOwner(),
  }) {
    if (!isValidBlobId(blobId)) {
      return false;
    }
    final bucket = _buckets[store];
    final entry = bucket?.entries[blobId];
    if (bucket == null || entry == null || entry.owner != owner) {
      return false;
    }
    bucket.entries.remove(blobId);
    bucket.totalBytes = math.max(
      0,
      bucket.totalBytes - entry.handle.byteLength,
    );
    _deleteQuietly(entry.file);
    return true;
  }

  /// Releases all blobs owned by [store] and removes all backing temp files.
  void releaseAll(StateStore store) {
    final bucket = _buckets[store];
    if (bucket == null) {
      return;
    }
    final files = bucket.entries.values
        .map((e) => e.file)
        .whereType<File>()
        .toList();
    bucket.entries.clear();
    bucket.totalBytes = 0;
    for (final f in files) {
      _deleteQuietly(f);
    }
  }

  /// Prepares a raw binary body from `bodyBlobId`.
  PreparedBlobBody prepareRawBlob(
    StateStore store,
    String blobId, {
    required BlobOwner owner,
  }) {
    if (!isValidBlobId(blobId)) {
      throw const FormatException('fetch: bodyBlobId is invalid');
    }
    final handle = stat(store, blobId, owner: owner);
    if (handle == null) {
      throw StateError("fetch: blob '$blobId' was not found");
    }
    return PreparedBlobBody(
      contentLength: handle.byteLength,
      contentType: handle.mimeType,
      openStream: () => openRead(store, blobId, owner: owner),
    );
  }

  /// Prepares a `multipart/form-data` body from `bodyMultipart`.
  PreparedBlobBody prepareMultipart(
    StateStore store,
    List<ClientMultipartPart> parts, {
    required BlobOwner owner,
  }) {
    if (parts.length > maxMultipartParts) {
      throw const FormatException(
        'fetch: bodyMultipart exceeds maximum of $maxMultipartParts parts',
      );
    }
    final boundary = _nextBoundary();
    final crlf = Uint8List.fromList(const <int>[0x0d, 0x0a]);
    final closing = Uint8List.fromList(utf8.encode('--$boundary--\r\n'));
    final compiled = <_CompiledMultipartPart>[];
    var total = 0;
    for (final part in parts) {
      if (!isValidMultipartName(part.name)) {
        throw const FormatException(
          'fetch: bodyMultipart part name is invalid',
        );
      }
      if (part.blobId.isNotEmpty && part.value.isNotEmpty) {
        throw const FormatException(
          'fetch: bodyMultipart part cannot specify both value and blobId',
        );
      }
      if (part.blobId.isNotEmpty) {
        final handle = stat(store, part.blobId, owner: owner);
        if (handle == null) {
          throw StateError("fetch: blob '${part.blobId}' was not found");
        }
        final cleanFn = sanitizeName(
          part.filename.isEmpty ? handle.name : part.filename,
        );
        final fn = cleanFn.isEmpty ? 'blob' : cleanFn;
        final hdr = Uint8List.fromList(
          utf8.encode(
            '--$boundary\r\n'
            'Content-Disposition: form-data; name="${part.name}"; '
            'filename="$fn"\r\n'
            'Content-Type: ${handle.mimeType}\r\n\r\n',
          ),
        );
        final add = hdr.length + handle.byteLength + crlf.length;
        if (total > maxExpandedBodyBytes - add) {
          throw const BlobBudgetExceededException(
            'fetch: multipart body exceeds maximum of '
            '$maxExpandedBodyBytes bytes',
          );
        }
        total += add;
        compiled.add(_CompiledMultipartPart(hdr, blobId: part.blobId));
      } else {
        final hdr = Uint8List.fromList(
          utf8.encode(
            '--$boundary\r\n'
            'Content-Disposition: form-data; name="${part.name}"\r\n\r\n',
          ),
        );
        final val = Uint8List.fromList(utf8.encode(part.value));
        final add = hdr.length + val.length + crlf.length;
        if (total > maxExpandedBodyBytes - add) {
          throw const BlobBudgetExceededException(
            'fetch: multipart body exceeds maximum of '
            '$maxExpandedBodyBytes bytes',
          );
        }
        total += add;
        compiled.add(_CompiledMultipartPart(hdr, inlineBytes: val));
      }
    }
    if (total > maxExpandedBodyBytes - closing.length) {
      throw const BlobBudgetExceededException(
        'fetch: multipart body exceeds maximum of $maxExpandedBodyBytes bytes',
      );
    }
    total += closing.length;
    return PreparedBlobBody(
      contentLength: total,
      contentType: 'multipart/form-data; boundary=$boundary',
      overrideContentType: true,
      openStream: () async* {
        for (final part in compiled) {
          yield part.headerBytes;
          if (part.blobId != null) {
            yield* openRead(store, part.blobId!, owner: owner);
          } else if (part.inlineBytes != null) {
            yield part.inlineBytes!;
          }
          yield crlf;
        }
        yield closing;
      },
    );
  }

  /// Prepares a single-pass, longest-key-first expanded body from [template]
  /// and `bodyBlobSubstitutions`.
  PreparedBlobBody prepareSubstitutions(
    StateStore store,
    String template,
    List<ClientBlobSubstitution> subs, {
    required BlobOwner owner,
  }) {
    if (subs.length > maxSubstitutions) {
      throw const FormatException(
        'fetch: bodyBlobSubstitutions exceeds maximum of '
        '$maxSubstitutions entries',
      );
    }
    final resolved = <_ResolvedSubKey>[];
    final seen = <String>{};
    for (final sub in subs) {
      if (!isValidPlaceholderKey(sub.placeholder)) {
        throw const FormatException(
          'fetch: bodyBlobSubstitutions placeholder key must be 1..128 '
          'printable ASCII characters',
        );
      }
      if (!seen.add(sub.placeholder)) {
        throw FormatException(
          "fetch: duplicate bodyBlobSubstitutions key '${sub.placeholder}'",
        );
      }
      if (!isValidBlobId(sub.blobId)) {
        throw const FormatException(
          'fetch: bodyBlobSubstitutions blobId is invalid',
        );
      }
      final bool isBase64;
      if (sub.encoding == 'base64') {
        isBase64 = true;
      } else if (sub.encoding == 'utf8') {
        isBase64 = false;
      } else {
        throw const FormatException(
          "fetch: bodyBlobSubstitutions encoding must be 'base64' or 'utf8'",
        );
      }
      final handle = stat(store, sub.blobId, owner: owner);
      if (handle == null) {
        throw StateError("fetch: blob '${sub.blobId}' was not found");
      }
      final expLen = isBase64
          ? ((handle.byteLength + 2) ~/ 3) * 4
          : handle.byteLength;
      resolved.add(
        _ResolvedSubKey(
          bytes: Uint8List.fromList(utf8.encode(sub.placeholder)),
          blobId: sub.blobId,
          base64: isBase64,
          expandedLen: expLen,
        ),
      );
    }
    resolved.sort((a, b) => b.bytes.length.compareTo(a.bytes.length));
    final tplBytes = Uint8List.fromList(utf8.encode(template));
    final segments = <_SubSegment>[];
    var pos = 0;
    var litStart = 0;
    var occurrences = 0;
    var total = 0;
    while (pos < tplBytes.length) {
      _ResolvedSubKey? matched;
      for (final rk in resolved) {
        if (pos + rk.bytes.length <= tplBytes.length) {
          var eq = true;
          for (var j = 0; j < rk.bytes.length; j++) {
            if (tplBytes[pos + j] != rk.bytes[j]) {
              eq = false;
              break;
            }
          }
          if (eq) {
            matched = rk;
            break;
          }
        }
      }
      if (matched != null) {
        occurrences += 1;
        if (occurrences > maxSubOccurrences) {
          throw const FormatException(
            'fetch: bodyBlobSubstitutions exceeds maximum of '
            '$maxSubOccurrences occurrences',
          );
        }
        if (pos > litStart) {
          final len = pos - litStart;
          if (total > maxExpandedBodyBytes - len) {
            throw const BlobBudgetExceededException(
              'fetch: expanded body exceeds maximum of '
              '$maxExpandedBodyBytes bytes',
            );
          }
          total += len;
          segments.add(_SubSegment.literal(litStart, pos));
        }
        if (total > maxExpandedBodyBytes - matched.expandedLen) {
          throw const BlobBudgetExceededException(
            'fetch: expanded body exceeds maximum of '
            '$maxExpandedBodyBytes bytes',
          );
        }
        total += matched.expandedLen;
        segments.add(_SubSegment.blob(matched.blobId, base64: matched.base64));
        pos += matched.bytes.length;
        litStart = pos;
      } else {
        pos += 1;
      }
    }
    if (litStart < tplBytes.length) {
      final len = tplBytes.length - litStart;
      if (total > maxExpandedBodyBytes - len) {
        throw const BlobBudgetExceededException(
          'fetch: expanded body exceeds maximum of '
          '$maxExpandedBodyBytes bytes',
        );
      }
      total += len;
      segments.add(_SubSegment.literal(litStart, tplBytes.length));
    }
    return PreparedBlobBody(
      contentLength: total,
      openStream: () async* {
        for (final seg in segments) {
          if (seg.blobId != null) {
            yield* openRead(
              store,
              seg.blobId!,
              owner: owner,
              encodeBase64: seg.base64,
            );
          } else {
            yield Uint8List.sublistView(tplBytes, seg.start, seg.end);
          }
        }
      },
    );
  }
}
