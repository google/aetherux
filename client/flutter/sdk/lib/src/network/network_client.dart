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
import 'dart:collection';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../protocol/client_protocol.dart';
import '../protocol/http_errors.dart';
import '../protocol/transport_delegate.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import 'layout_stream.dart';
import 'sse_client.dart';

/// Normalizes an Aether app `base_path` (`aether_app_config.json`) to canonical
/// form: a leading `'/'`, no trailing `'/'`, and `''` when mounted at `'/'`
/// (`common/src/route.rs` `normalize_base_path`).
String normalizeAetherBasePath(String raw) {
  var trimmed = raw.trim();
  while (trimmed.startsWith('/')) {
    trimmed = trimmed.substring(1);
  }
  while (trimmed.endsWith('/')) {
    trimmed = trimmed.substring(0, trimmed.length - 1);
  }
  trimmed = trimmed.trim();
  return trimmed.isEmpty ? '' : '/$trimmed';
}

bool _urlHasRfc3986Scheme(String s) {
  final colon = s.indexOf(':');
  if (colon <= 0) {
    return false;
  }
  final first = s.codeUnitAt(0);
  final firstIsAlpha =
      (first >= 0x41 && first <= 0x5A) || (first >= 0x61 && first <= 0x7A);
  if (!firstIsAlpha) {
    return false;
  }
  for (var i = 1; i < colon; i++) {
    final c = s.codeUnitAt(i);
    final ok =
        (c >= 0x41 && c <= 0x5A) ||
        (c >= 0x61 && c <= 0x7A) ||
        (c >= 0x30 && c <= 0x39) ||
        c == 0x2B || // '+'
        c == 0x2D || // '-'
        c == 0x2E; // '.'
    if (!ok) {
      return false;
    }
  }
  return true;
}

/// Prefixes [route] with [basePath] using the exact rules of
/// `aether_common::route::apply_base_path` (leaving empty routes, `#anchor`,
/// `//host`, scheme-qualified URLs, and routes already under [basePath]
/// unchanged).
String applyAetherBasePath(String route, String basePath) {
  final base = normalizeAetherBasePath(basePath);
  final trimmed = route.trim();
  if (base.isEmpty || trimmed.isEmpty || trimmed.startsWith('#')) {
    return route;
  }
  if (trimmed.startsWith('//') || _urlHasRfc3986Scheme(trimmed)) {
    return route;
  }
  final rooted = trimmed.startsWith('/') ? trimmed : '/$trimmed';
  if (rooted.startsWith(base)) {
    final rest = rooted.substring(base.length);
    if (rest.isEmpty ||
        rest.startsWith('/') ||
        rest.startsWith('?') ||
        rest.startsWith('#')) {
      return rooted;
    }
  }
  return '$base$rooted';
}

/// The URL path of [route]'s native page under [basePath]: `/site/studio.pb`
/// for `/studio` under `/site`, `/site/index.pb` for `/`
/// (`aether_common::route_url`, through the client core). Every client fetches
/// this explicit file: a static host serves it as is, and `aether_server`
/// strips the extension and renders the route.
String aetherRouteUrl(String route, String basePath) {
  final url = withUtf8Bytes(
    route,
    (rp, rl) => withUtf8Bytes(
      basePath,
      (bp, bl) => cBridgeReadString(
        (ob, bc) => core.c_aether_route_url(rp, rl, bp, bl, ob, bc),
        core.c_aether_read_result_bytes,
      ),
    ),
  );
  return url.isEmpty ? route : url;
}

/// The `base_path` (`sys.base_path`) a fetched layout carries, normalized, or
/// `''` without one.
String aetherLayoutBasePath(Uint8List layoutBytes) => withNativeBytes(
  layoutBytes,
  (lp, ll) => cBridgeReadString(
    (ob, bc) => core.c_aether_layout_base_path(lp, ll, ob, bc),
    core.c_aether_read_result_bytes,
  ),
);

/// Bounded LRU cache of recent Layout Fingerprint Hashes (`lfh_*`) rendered by
/// an Aether client, advertised via `X-Aether-LFHs` so the server can skip
/// re-transmitting `LayoutResponse.visual_tree` bytes the client already holds.
final class LfhCache {
  /// Creates an LFH cache retaining at most [maxEntries] fingerprints.
  LfhCache({this.maxEntries = 32});

  /// Optional process-wide shared LFH cache.
  static final LfhCache shared = LfhCache();

  /// Maximum number of recent LFHs retained (`32` on Android and iOS).
  final int maxEntries;

  final LinkedHashMap<String, Uint8List?> _entries =
      LinkedHashMap<String, Uint8List?>();

  /// Records [lfh] (and optional `LayoutResponse.visual_tree` bytes) as
  /// recently held.
  void addLfh(String lfh, {Uint8List? visualTree}) {
    final clean = lfh.trim();
    if (clean.isEmpty) {
      return;
    }
    final priorTree = _entries.remove(clean);
    _entries[clean] = (visualTree != null && visualTree.isNotEmpty)
        ? visualTree
        : priorTree;
    while (_entries.length > maxEntries) {
      _entries.remove(_entries.keys.first);
    }
  }

  /// Comma-separated `X-Aether-LFHs` request header value (`''` when empty).
  String get headerValue => _entries.keys.join(',');

  /// Ordered snapshot of cached LFHs from oldest to newest.
  List<String> get recentLfhs =>
      List<String>.unmodifiable(_entries.keys.toList(growable: false));

  /// Clears all cached LFHs and held visual trees.
  void clear() => _entries.clear();

  /// Extracts field 1 (`string lfh = 1`, wire tag `0x0A`) and field 2
  /// (`bytes visual_tree = 2`, wire tag `0x12`) from a serialized
  /// `LayoutResponse` envelope without full protobuf message decoding.
  static ({String lfh, Uint8List? visualTree}) inspectLayoutResponse(
    Uint8List bytes,
  ) {
    var pos = 0;
    final limit = bytes.length;
    int readVarint() {
      var result = 0;
      var shift = 0;
      while (pos < limit && shift < 63) {
        final b = bytes[pos++];
        result |= (b & 0x7F) << shift;
        if ((b & 0x80) == 0) {
          return result;
        }
        shift += 7;
      }
      return -1;
    }

    var lfh = '';
    Uint8List? visualTree;
    while (pos < limit) {
      final tag = readVarint();
      if (tag <= 0) {
        break;
      }
      switch (tag & 0x07) {
        case 0:
          if (readVarint() < 0 && pos >= limit) {
            pos = limit;
          }
        case 1:
          pos += 8;
          if (pos > limit) {
            return (lfh: lfh, visualTree: visualTree);
          }
        case 2:
          final len = readVarint();
          if (len < 0 || pos + len > limit) {
            return (lfh: lfh, visualTree: visualTree);
          }
          if (tag == 0x0A && len > 0) {
            lfh = utf8.decode(
              Uint8List.sublistView(bytes, pos, pos + len),
              allowMalformed: true,
            );
          } else if (tag == 0x12 && len > 0) {
            visualTree = Uint8List.fromList(
              Uint8List.sublistView(bytes, pos, pos + len),
            );
          }
          pos += len;
        case 5:
          pos += 4;
          if (pos > limit) {
            return (lfh: lfh, visualTree: visualTree);
          }
        default:
          return (lfh: lfh, visualTree: visualTree);
      }
    }
    return (lfh: lfh, visualTree: visualTree);
  }

  /// Returns `true` when [screenBytes] (a `UIScreen` protobuf) contains a
  /// non-empty `root` node (field 3, wire tag `0x1A`).
  static bool _hasScreenRoot(Uint8List screenBytes) {
    var pos = 0;
    var limit = screenBytes.length;
    if (limit >= 36 &&
        screenBytes[limit - 36] == 0xAE &&
        screenBytes[limit - 35] == 0x0B &&
        screenBytes[limit - 34] == 0x1D &&
        screenBytes[limit - 33] == 0x1D) {
      limit -= 36;
    }
    if (limit >= 4 &&
        screenBytes[0] == 0xAE &&
        screenBytes[1] == 0x0B &&
        screenBytes[2] == 0x1D &&
        screenBytes[3] == 0x1D) {
      pos = 4;
    }

    int readVarint() {
      var result = 0;
      var shift = 0;
      while (pos < limit && shift < 64) {
        final b = screenBytes[pos++];
        result |= (b & 0x7F) << shift;
        if ((b & 0x80) == 0) {
          return result;
        }
        shift += 7;
      }
      return -1;
    }

    while (pos < limit) {
      final tag = readVarint();
      if (tag <= 0) {
        return false;
      }
      final wireType = tag & 0x07;
      switch (wireType) {
        case 0:
          if (readVarint() < 0) {
            return false;
          }
        case 1:
          pos += 8;
          if (pos > limit) {
            return false;
          }
        case 2:
          final len = readVarint();
          if (len < 0 || pos + len > limit) {
            return false;
          }
          if (tag == 0x1A && len > 0) {
            return true;
          }
          pos += len;
        case 5:
          pos += 4;
          if (pos > limit) {
            return false;
          }
        default:
          return false;
      }
    }
    return false;
  }

  /// Completes a `LayoutResponse` whose `visual_tree` was omitted on an
  /// `X-Aether-LFHs` cache hit, or records `visual_tree` when present
  /// (mirroring `aetherux_client_complete_layout_response` in
  /// `core/src/layout_cache.rs`). Returns `null` if the response omitted a
  /// `visual_tree` this cache does not hold.
  Uint8List? completeOrRecordLayoutResponse(Uint8List responseBytes) {
    final info = inspectLayoutResponse(responseBytes);
    if (!info.lfh.startsWith('lfh_')) {
      return responseBytes;
    }
    if (info.visualTree != null &&
        info.visualTree!.isNotEmpty &&
        _hasScreenRoot(info.visualTree!)) {
      addLfh(info.lfh, visualTree: info.visualTree);
      return responseBytes;
    }
    final held = _entries[info.lfh];
    if (held == null || held.isEmpty) {
      return null;
    }
    // Refresh MRU order and splice field 2 (`0x12 <varint len> <held>`).
    addLfh(info.lfh, visualTree: held);
    final out = BytesBuilder(copy: false)
      ..add(responseBytes)
      ..addByte(0x12);
    var rem = held.length;
    while (rem >= 0x80) {
      out.addByte((rem & 0x7F) | 0x80);
      rem >>= 7;
    }
    out
      ..addByte(rem)
      ..add(held);
    return out.takeBytes();
  }
}

/// Exception thrown when the Aether server responds with HTTP `426 Upgrade
/// Required` due to an incompatible wire `X-Aether-Protocol-Epoch`.
final class ProtocolUpgradeException implements Exception {
  /// Creates a protocol upgrade exception.
  const ProtocolUpgradeException({
    required this.uri,
    this.serverProtocolEpoch,
    this.message = 'Server requires a newer Aether protocol epoch (HTTP 426).',
  });

  /// Request URI that returned HTTP 426.
  final Uri uri;

  /// Server's `X-Aether-Protocol-Epoch` header value, if present.
  final String? serverProtocolEpoch;

  /// Human-readable error summary.
  final String message;

  @override
  String toString() =>
      'ProtocolUpgradeException(uri: $uri, '
      'serverProtocolEpoch: $serverProtocolEpoch, message: $message)';
}

/// Fetched route layout result returned by [NetworkClient.fetchRoute].
final class FetchedRoute {
  /// Creates an immutable fetched route descriptor.
  const FetchedRoute({
    required this.routePath,
    required this.bytes,
    required this.isTrusted,
    this.etag,
    this.fromCache = false,
  });

  /// Normalized route path (for example `'/index'`).
  final String routePath;

  /// Serialized `LayoutResponse` protobuf bytes.
  final Uint8List bytes;

  /// Route trust flag reported by `X-Aether-Trusted` (or client default).
  final bool isTrusted;

  /// Optional HTTP `ETag` associated with [bytes].
  final String? etag;

  /// Whether this response was served from a `304 Not Modified` cache hit.
  final bool fromCache;
}

final class _CachedRouteEntry {
  const _CachedRouteEntry({
    required this.bytes,
    required this.etag,
    required this.isTrusted,
  });

  final Uint8List bytes;
  final String etag;
  final bool isTrusted;
}

final class _CachedResourceEntry {
  const _CachedResourceEntry({
    required this.resourceId,
    required this.routePath,
    required this.contentType,
    required this.body,
    this.etag,
  });

  final String resourceId;
  final String routePath;
  final String? contentType;
  final Uint8List body;
  final String? etag;
}

/// Native asset descriptor reported by `c_aether_native_assets_to_fetch`.
final class NativeAssetDescriptor {
  /// Creates a native asset fetch descriptor.
  const NativeAssetDescriptor({
    required this.kind,
    required this.hash,
    required this.path,
  });

  /// Asset kind (`'style_table'` or `'tokens'`).
  final String kind;

  /// Expected content hash (`styles_hash` or `token_hash`).
  final String hash;

  /// Server-relative asset path (e.g. `_aether/styles/tokens.flutter.<hash>.pb`).
  final String path;
}

/// Callback invoked whenever [NetworkClient] fetches or hot-reloads a route's
/// `LayoutResponse` bytes.
typedef LayoutFetchedCallback = void Function(
  Uint8List bytes, {
  required String routePath,
  required bool isTrusted,
});

/// HTTP + OTA Native Asset + Server Action + Resource + SSE Dev-Reload client
/// for `package:aether_flutter`.
final class NetworkClient implements TransportDelegate {
  /// Creates an [NetworkClient] bound to [baseUri] and [stateStore].
  NetworkClient({
    required this.baseUri,
    required this.stateStore,
    this.clientVersion = '1',
    String basePath = '',
    this.localeOverride,
    this.isTrustedDefault = true,
    this.nativeAssetScope = 0,
    this.defaultTimeout = const Duration(seconds: 15),
    this.onLayoutFetched,
    this.onProtocolUpgradeRequired,
    LfhCache? lfhCache,
    HttpClient? httpClient,
  }) : _configuredBasePath = normalizeAetherBasePath(basePath),
       lfhCache = lfhCache ?? LfhCache(),
       _ownsHttpClient = httpClient == null,
       _httpClient = httpClient ?? HttpClient() {
    ensureFlutterPlatformTag();
  }

  /// Base server URI (for example `http://127.0.0.1:8080`).
  final Uri baseUri;

  /// Reactive state store receiving server action, resource, and SSE updates.
  final StateStore stateStore;

  /// Reconciled `client_version` sent via `X-Aether-Client-Version`.
  final String clientVersion;

  /// Normalized app `base_path` (`''` when mounted at `/`, or `'/_aether'`,
  /// `'/apps/demo'`, etc.) applied to route requests: the one a fetched layout
  /// carries (`sys.base_path`, from a static host), else the configured one.
  String get basePath => _layoutBasePath ?? _configuredBasePath;

  final String _configuredBasePath;
  String? _layoutBasePath;

  /// Explicit BCP 47 locale override (`SET_LOCALE`), taking precedence over
  /// `sys.locale` / `sys.deviceLocale` when building `Accept-Language`.
  String? localeOverride;

  /// Cache of recently rendered Layout Fingerprint Hashes (`X-Aether-LFHs`).
  final LfhCache lfhCache;

  /// Default route trust when the server omits `X-Aether-Trusted`.
  final bool isTrustedDefault;

  /// Native asset session scope (`0` for host scope).
  final int nativeAssetScope;

  /// Default per-request HTTP timeout.
  final Duration defaultTimeout;

  /// Optional callback invoked when `loadRoute`, `navigateRemote`, or SSE
  /// dev-reload fetches new `LayoutResponse` bytes.
  LayoutFetchedCallback? onLayoutFetched;

  /// Optional callback invoked when the server returns HTTP `426 Upgrade Required`.
  void Function(ProtocolUpgradeException error)? onProtocolUpgradeRequired;

  /// Optional authentication delegate passed to [SseClient] for dev/live SSE.
  SseAuthDelegate? sseAuthDelegate;

  final bool _ownsHttpClient;
  final HttpClient _httpClient;

  final Map<String, _CachedRouteEntry> _routeCache =
      <String, _CachedRouteEntry>{};
  final Map<String, _CachedResourceEntry> _resourceCache =
      <String, _CachedResourceEntry>{};

  SseClient? _sseClient;
  String _activeRoute = '/index';
  bool _disposed = false;

  /// Active route path most recently fetched or watched via SSE.
  String get activeRoute => _activeRoute;

  /// Whether [connectDevReload] has an active SSE client.
  bool get isDevReloadConnected => _sseClient?.isRunning ?? false;

  /// Ensures the Rust core's `NATIVE_ASSETS.platform` is set to `'flutter'`
  /// so `c_aether_native_asset_headers` and `c_aether_native_assets_to_fetch`
  /// request `X-Aether-Platform: flutter` and `tokens.flutter.<hash>.pb`.
  static void ensureFlutterPlatformTag() {
    withUtf8Bytes('flutter', core.c_aether_set_native_platform);
  }

  /// Returns the current native asset negotiation headers from the Rust core
  /// (`X-Aether-Platform: flutter`, `X-Aether-Protocol-Epoch`, and any active
  /// `X-Aether-Styles-Hash` / `X-Aether-Tokens-Hash`).
  Map<String, String> nativeAssetHeaders() {
    ensureFlutterPlatformTag();
    final cursorBytes = cBridgeReadBytes(
      core.c_aether_native_asset_headers,
      core.c_aether_read_result_bytes,
    );
    if (cursorBytes.isEmpty) {
      return const <String, String>{};
    }
    final cursor = UpbBinaryCursor(cursorBytes);
    final count = cursor.readInt32();
    final headers = <String, String>{};
    for (var i = 0; i < count; i++) {
      final k = cursor.readString();
      final v = cursor.readString();
      if (k.isNotEmpty) {
        headers[k] = v;
      }
    }
    return headers;
  }

  /// Inspects serialized `LayoutResponse` [layoutBytes] via
  /// `c_aether_native_assets_to_fetch` to determine which out-of-line native
  /// assets (`style_table` / `tokens`) must be fetched before rendering.
  List<NativeAssetDescriptor> nativeAssetsToFetch(Uint8List layoutBytes) {
    if (layoutBytes.isEmpty) {
      return const <NativeAssetDescriptor>[];
    }
    ensureFlutterPlatformTag();
    final cursorBytes = withNativeBytes(
      layoutBytes,
      (ptr, len) => cBridgeReadBytes(
        (ob, bc) => core.c_aether_native_assets_to_fetch(ptr, len, ob, bc),
        core.c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes.isEmpty) {
      return const <NativeAssetDescriptor>[];
    }
    final cursor = UpbBinaryCursor(cursorBytes);
    final count = cursor.readInt32();
    if (count <= 0) {
      return const <NativeAssetDescriptor>[];
    }
    return List<NativeAssetDescriptor>.generate(
      count,
      (_) => NativeAssetDescriptor(
        kind: cursor.readString(),
        hash: cursor.readString(),
        path: cursor.readString(),
      ),
      growable: false,
    );
  }

  /// Resolves the canonical BCP 47 `Accept-Language` header value from
  /// [localeOverride], `sys.locale`, `sys.deviceLocale`, or the host platform.
  String resolveAcceptLanguage() {
    final override = localeOverride?.trim() ?? '';
    if (override.isNotEmpty) {
      return override.replaceAll('_', '-');
    }
    if (!stateStore.isDisposed) {
      final sysLocale = stateStore.getString('sys.locale')?.trim() ?? '';
      if (sysLocale.isNotEmpty && sysLocale != 'und') {
        return sysLocale.replaceAll('_', '-');
      }
      final devLocale = stateStore.getString('sys.deviceLocale')?.trim() ?? '';
      if (devLocale.isNotEmpty && devLocale != 'und') {
        return devLocale.replaceAll('_', '-');
      }
    }
    try {
      final raw = Platform.localeName.split('.').first.trim();
      if (raw.isNotEmpty &&
          raw != 'C' &&
          raw != 'POSIX' &&
          raw.toLowerCase() != 'und') {
        return raw.replaceAll('_', '-');
      }
    } on Object {
      // Fallback below.
    }
    return 'en-US';
  }

  /// Fetches `LayoutResponse` protobuf bytes for [routePath], negotiating
  /// `ETag` (`If-None-Match` -> `304 Not Modified`), `Accept-Language`,
  /// `X-Aether-LFHs`, `basePath`, protocol epoch (`426`), and any out-of-line
  /// OTA native assets (`styles.<hash>.pb`, `tokens.flutter.<hash>.pb`).
  Future<FetchedRoute> fetchRoute(
    String routePath, {
    bool bypassCache = false,
    Map<String, String>? extraHeaders,
  }) => _fetchRouteInternal(
    routePath,
    bypassCache: bypassCache,
    advertiseLfhs: !bypassCache,
    extraHeaders: extraHeaders,
  );

  Future<FetchedRoute> _fetchRouteInternal(
    String routePath, {
    required bool bypassCache,
    required bool advertiseLfhs,
    Map<String, String>? extraHeaders,
  }) async {
    _checkAlive();
    final normalized = _normalizeRoute(routePath);
    _activeRoute = normalized;
    final sse = _sseClient;
    if (sse != null) {
      sse.route = normalized;
    }

    // The route's explicit `.pb` page: a static host serves the file and the
    // server renders the route, so one request answers either.
    final routedPath = aetherRouteUrl(normalized, basePath);
    final targetUri = _resolveUri(routedPath);
    final req = await _httpClient.getUrl(targetUri).timeout(defaultTimeout);
    req.headers
      ..set(HttpHeaders.acceptHeader, LayoutStream.accept)
      ..set(HttpHeaders.acceptLanguageHeader, resolveAcceptLanguage())
      ..set('X-Aether-Client-Version', clientVersion);
    for (final entry in nativeAssetHeaders().entries) {
      req.headers.set(entry.key, entry.value);
    }
    final lfhHeader = advertiseLfhs ? lfhCache.headerValue : '';
    if (lfhHeader.isNotEmpty) {
      req.headers.set('X-Aether-LFHs', lfhHeader);
    }
    if (extraHeaders != null) {
      for (final entry in extraHeaders.entries) {
        req.headers.set(entry.key, entry.value);
      }
    }
    final acceptLang =
        req.headers.value(HttpHeaders.acceptLanguageHeader) ?? '';
    final cacheKey = '$normalized|$acceptLang';
    final cached = _routeCache[cacheKey];
    if (!bypassCache && cached != null && cached.etag.isNotEmpty) {
      req.headers.set(HttpHeaders.ifNoneMatchHeader, cached.etag);
    }

    final resp = await req.close().timeout(defaultTimeout);
    final status = resp.statusCode;

    if (status == HttpStatus.notModified) {
      await resp.drain<void>();
      if (cached != null) {
        return FetchedRoute(
          routePath: normalized,
          bytes: cached.bytes,
          isTrusted: cached.isTrusted,
          etag: cached.etag,
          fromCache: true,
        );
      }
      if (advertiseLfhs && lfhHeader.isNotEmpty) {
        return _fetchRouteInternal(
          routePath,
          bypassCache: bypassCache,
          advertiseLfhs: false,
          extraHeaders: extraHeaders,
        );
      }
    }

    // A streamed layout (STATE_SEMANTICS.md §27 rule 6): its shell is the
    // route's layout here, and the rest follows once the controller applies it.
    if (status >= 200 &&
        status < 300 &&
        LayoutStream.isStream(
          resp.headers.value(HttpHeaders.contentTypeHeader),
        )) {
      final shell = await LayoutStreams.instance.readShell(
        resp,
        complete: lfhCache.completeOrRecordLayoutResponse,
      );
      if (shell == null) {
        throw HttpException(
          'GET $targetUri returned an empty layout stream',
          uri: targetUri,
        );
      }
      final isTrusted = _parseTrustedHeader(
        resp.headers.value('x-aether-trusted'),
        fallback: isTrustedDefault,
      );
      await _fetchAndIngestMissingNativeAssets(shell);
      return FetchedRoute(
        routePath: normalized,
        bytes: shell,
        isTrusted: isTrusted,
      );
    }

    final rawBodyBytes = await _readResponseBytes(resp);
    if (status == HttpStatus.upgradeRequired) {
      final epoch = resp.headers.value('x-aether-protocol-epoch');
      final err = ProtocolUpgradeException(
        uri: targetUri,
        serverProtocolEpoch: epoch,
      );
      onProtocolUpgradeRequired?.call(err);
      throw err;
    }
    if (status < 200 || status >= 300) {
      throw HttpException(
        'GET $targetUri failed with HTTP $status',
        uri: targetUri,
      );
    }

    final completedBytes = lfhCache.completeOrRecordLayoutResponse(
      rawBodyBytes,
    );
    if (completedBytes == null) {
      if (advertiseLfhs) {
        return _fetchRouteInternal(
          routePath,
          bypassCache: true,
          advertiseLfhs: false,
          extraHeaders: extraHeaders,
        );
      }
      throw HttpException(
        'GET $targetUri returned LayoutResponse without visual_tree',
        uri: targetUri,
      );
    }
    final headerLfh = resp.headers.value('x-aether-lfh');
    if (headerLfh != null && headerLfh.trim().isNotEmpty) {
      lfhCache.addLfh(headerLfh);
    }

    final trustedHeader = resp.headers.value('x-aether-trusted');
    final isTrusted = _parseTrustedHeader(
      trustedHeader,
      fallback: isTrustedDefault,
    );
    final etag = resp.headers.value(HttpHeaders.etagHeader);

    await _fetchAndIngestMissingNativeAssets(completedBytes);

    if (etag != null && etag.isNotEmpty) {
      _routeCache[cacheKey] = _CachedRouteEntry(
        bytes: completedBytes,
        etag: etag,
        isTrusted: isTrusted,
      );
    }

    return FetchedRoute(
      routePath: normalized,
      bytes: completedBytes,
      isTrusted: isTrusted,
      etag: etag,
    );
  }

  /// Fetches [routePath] and delivers the resulting `LayoutResponse` bytes to
  /// [onLayoutFetched].
  Future<FetchedRoute> loadRoute(
    String routePath, {
    bool bypassCache = false,
  }) async {
    final fetched = await fetchRoute(routePath, bypassCache: bypassCache);
    if (!_disposed) {
      onLayoutFetched?.call(
        fetched.bytes,
        routePath: fetched.routePath,
        isTrusted: fetched.isTrusted,
      );
    }
    return fetched;
  }

  Future<void> _fetchAndIngestMissingNativeAssets(Uint8List layoutBytes) async {
    // A page from a static host names where the app's other routes and assets
    // are (`sys.base_path`); later route requests go under it.
    final layoutBasePath = aetherLayoutBasePath(layoutBytes);
    if (layoutBasePath.isNotEmpty) {
      _layoutBasePath = layoutBasePath;
    }
    final missing = nativeAssetsToFetch(layoutBytes);
    if (missing.isEmpty) {
      return;
    }
    for (final asset in missing) {
      if (_disposed || asset.path.isEmpty) {
        return;
      }
      final assetUri = _resolveUri(
        asset.path.startsWith('/') ? asset.path : '/${asset.path}',
      );
      try {
        final req = await _httpClient.getUrl(assetUri).timeout(defaultTimeout);
        req.headers.set(HttpHeaders.acceptHeader, 'application/x-protobuf');
        final resp = await req.close().timeout(defaultTimeout);
        if (resp.statusCode == HttpStatus.ok) {
          final bytes = await _readResponseBytes(resp);
          if (bytes.isNotEmpty) {
            withUtf8Bytes(asset.kind, (kp, kl) {
              withUtf8Bytes(asset.hash, (hp, hl) {
                withNativeBytes(bytes, (bp, bl) {
                  core.c_aether_ingest_fetched_native_asset(
                    nativeAssetScope,
                    kp,
                    kl,
                    hp,
                    hl,
                    bp,
                    bl,
                  );
                });
              });
            });
          }
        } else {
          await resp.drain<void>();
        }
      } on Object {
        // Non-fatal: `c_aether_viewport_apply_layout` still renders with
        // previously loaded or inline styles/tokens.
      }
    }
  }

  @override
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  }) async {
    if (_disposed || resolvedUrl.trim().isEmpty) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessage('unknown'),
      );
    }

    final paramsNul = _encodeNulPairs(evaluatedParams);
    final prepCursor = withUtf8Bytes(
      resolvedUrl,
      (actPtr, actLen) => withUtf8Bytes(
        payload.rollbackId,
        (rbPtr, rbLen) => withUtf8Bytes(
          paramsNul,
          (prmPtr, prmLen) => cBridgeReadOptionalBytes(
            (ob, bc) => core.c_aether_prepare_server_action_request(
              payload.mobileTransport,
              payload.encType,
              actPtr,
              actLen,
              rbPtr,
              rbLen,
              prmPtr,
              prmLen,
              ob,
              bc,
            ),
            core.c_aether_read_result_bytes,
          ),
        ),
      ),
    );
    if (prepCursor == null || prepCursor.isEmpty) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessage('unknown'),
      );
    }

    final cursor = UpbBinaryCursor(prepCursor);
    final reqContentType = cursor.readString();
    final reqAccept = cursor.readString();
    final reqBody = cursor.readBytes();

    final originBase = payload.endpointOrigin.trim().isNotEmpty
        ? Uri.parse(payload.endpointOrigin.trim())
        : baseUri;
    final targetUri = originBase.resolve(resolvedUrl);
    final timeout = payload.timeoutMs > 0
        ? Duration(milliseconds: payload.timeoutMs)
        : defaultTimeout;
    final isRaw = payload.responseMode == 2;
    final method = _httpMethodString(
      payload.method,
      responseMode: payload.responseMode,
    );

    final HttpClientResponse resp;
    final Uint8List respBytes;
    try {
      final req = await _httpClient.openUrl(method, targetUri).timeout(timeout);
      if (reqContentType.isNotEmpty) {
        req.headers.set(HttpHeaders.contentTypeHeader, reqContentType);
      }
      if (reqAccept.isNotEmpty) {
        req.headers.set(HttpHeaders.acceptHeader, reqAccept);
      }
      req.headers
        ..set(HttpHeaders.acceptLanguageHeader, resolveAcceptLanguage())
        ..set('X-Aether-Platform', 'flutter')
        ..set('X-Aether-Client-Version', clientVersion);
      if (method != 'GET' && method != 'HEAD' && reqBody.isNotEmpty) {
        req.contentLength = reqBody.length;
        req.add(reqBody);
      }
      resp = await req.close().timeout(timeout);
      respBytes = await _readResponseBytes(resp);
    } on Object catch (err) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessageFor(err),
      );
    }

    final status = resp.statusCode;
    final isHttpOk = status >= 200 && status < 300;
    if (!isHttpOk && !payload.httpErrorsSucceed) {
      return ServerActionOutcome.failure(
        httpStatus: status,
        errorMessage: aetherHttpErrorMessage(status),
      );
    }

    if (isRaw) {
      // `res.json()` lands as the value the body encodes, `res.text()` as the
      // exact text; neither is applied as a state delta.
      final text = utf8.decode(respBytes, allowMalformed: true);
      for (final key in <String>{
        payload.targetStateKey,
        payload.targetBinding,
      }) {
        if (key.isEmpty) {
          continue;
        }
        final effective = StateWriteGate.gatedKey(
          key: key,
          isTrusted: isTrusted,
          source: StateWriteSource.serverAction,
        );
        if (effective == null) {
          continue;
        }
        if (payload.responseAsText) {
          stateStore.setString(effective, text);
        } else {
          Object? decoded;
          var isJson = true;
          try {
            decoded = jsonDecode(text);
          } on FormatException {
            isJson = false;
          }
          if (isJson) {
            stateStore.setJson(effective, decoded);
          } else {
            stateStore.setString(effective, text);
          }
        }
      }
      return ServerActionOutcome.success(httpStatus: status);
    }

    if (respBytes.isNotEmpty) {
      final applied = stateStore.applyServerActionResponse(
        contentType: resp.headers.value(HttpHeaders.contentTypeHeader),
        body: respBytes,
        targetStateKey: payload.targetStateKey,
        targetBinding: payload.targetBinding,
        isTrusted: isTrusted,
      );
      if (!applied) {
        return ServerActionOutcome.failure(
          httpStatus: status,
          errorMessage: aetherUndecodableBodyMessage,
        );
      }
    }
    return ServerActionOutcome.success(httpStatus: status);
  }

  @override
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  }) async {
    if (_disposed || resolvedUrl.trim().isEmpty) {
      return false;
    }
    final targetUri = _resolveUri(resolvedUrl);
    final cacheKey = targetUri.toString();
    final resourceId = payload.resourceId.isNotEmpty
        ? payload.resourceId
        : payload.targetBinding;
    if (resourceId.isNotEmpty) {
      stateStore.registerResource(id: resourceId);
    }

    final cached = _resourceCache[cacheKey];
    try {
      final req = await _httpClient.getUrl(targetUri).timeout(defaultTimeout);
      req.headers
        ..set(
          HttpHeaders.acceptHeader,
          'application/x-protobuf, application/json;q=0.9',
        )
        ..set(HttpHeaders.acceptLanguageHeader, resolveAcceptLanguage());
      if (!payload.forceRefetch && cached != null) {
        if (cached.etag != null && cached.etag!.isNotEmpty) {
          req.headers.set(HttpHeaders.ifNoneMatchHeader, cached.etag!);
        } else {
          final rc = stateStore.applyResourceResponseRaw(
            id: resourceId,
            contentType: cached.contentType,
            body: cached.body,
            isTrusted: isTrusted,
          );
          return rc >= 0;
        }
      }

      final resp = await req.close().timeout(defaultTimeout);
      if (resp.statusCode == HttpStatus.notModified && cached != null) {
        await resp.drain<void>();
        final rc = stateStore.applyResourceResponseRaw(
          id: resourceId,
          contentType: cached.contentType,
          body: cached.body,
          isTrusted: isTrusted,
        );
        return rc >= 0;
      }

      final body = await _readResponseBytes(resp);
      if (resp.statusCode < 200 || resp.statusCode >= 300) {
        _failResource(resourceId, aetherHttpErrorMessage(resp.statusCode));
        return false;
      }

      final contentType = resp.headers.value(HttpHeaders.contentTypeHeader);
      final etag = resp.headers.value(HttpHeaders.etagHeader);
      final rc = stateStore.applyResourceResponseRaw(
        id: resourceId,
        contentType: contentType,
        body: body,
        isTrusted: isTrusted,
      );
      if (rc < 0) {
        _failResource(resourceId, aetherUndecodableBodyMessage);
        return false;
      }
      if (rc == 1) {
        _resourceCache[cacheKey] = _CachedResourceEntry(
          resourceId: resourceId,
          routePath: _activeRoute,
          contentType: contentType,
          body: body,
          etag: etag,
        );
      }
      return true;
    } on Object catch (err) {
      _failResource(resourceId, aetherNetworkErrorMessageFor(err));
      return false;
    }
  }

  /// Records a failed resource fetch: `resource.<id>.status = "error"` and the
  /// canonical [message] under `resource.<id>.error` (STATE_SEMANTICS.md §6).
  void _failResource(String resourceId, String message) {
    if (resourceId.isNotEmpty && !stateStore.isDisposed) {
      stateStore.setResourceError(resourceId, message);
    }
  }

  @override
  Future<void> invalidateResources(
    String tagPattern, {
    required bool isTrusted,
  }) async {
    final trimmed = tagPattern.trim();
    if (trimmed.isEmpty) {
      return;
    }
    if (trimmed == '*') {
      _resourceCache.clear();
      return;
    }
    final isPrefix = trimmed.endsWith('*');
    final prefix = isPrefix
        ? trimmed.substring(0, trimmed.length - 1)
        : trimmed;
    _resourceCache.removeWhere((urlKey, entry) {
      if (isPrefix) {
        return entry.resourceId.startsWith(prefix) ||
            entry.routePath.startsWith(prefix) ||
            urlKey.contains(prefix);
      }
      return entry.resourceId == trimmed ||
          entry.routePath == trimmed ||
          urlKey.endsWith(trimmed);
    });
  }

  @override
  Future<bool> navigateRemote(
    String destination, {
    required bool replace,
    required int transition,
  }) async {
    try {
      await loadRoute(destination);
      return true;
    } on Object {
      return false;
    }
  }

  /// Connects a live SSE stream to `/_aether/api/v1/subscribe` for `bin/aether
  /// dev` hot-reload and server-pushed state deltas.
  Future<void> connectDevReload({
    String? route,
    String subscribePath = '/_aether/api/v1/subscribe',
    List<String> channels = const <String>['development'],
    Duration initialRetryDelay = const Duration(milliseconds: 250),
  }) async {
    _checkAlive();
    if (route != null && route.trim().isNotEmpty) {
      _activeRoute = _normalizeRoute(route);
    }
    await _sseClient?.dispose();
    final sse = SseClient(
      baseUri: baseUri,
      subscribePath: subscribePath,
      clientVersion: clientVersion,
      route: _activeRoute,
      channels: channels,
      initialRetryDelay: initialRetryDelay,
      authDelegate: sseAuthDelegate,
      onReloadNeeded: (changedPath) {
        if (_disposed) {
          return;
        }
        final target = (changedPath != null && changedPath.trim().isNotEmpty)
            ? _normalizeRoute(changedPath)
            : _activeRoute;
        unawaited(_reloadSilently(target));
      },
      onPushStateJsonBatch: (batch) {
        if (!_disposed && !stateStore.isDisposed) {
          stateStore.applyPushJsonBatch(
            batch,
            isTrusted: stateStore.isRouteTrusted,
          );
        }
      },
    );
    _sseClient = sse;
    await sse.connect();
  }

  Future<void> _reloadSilently(String routePath) async {
    try {
      await loadRoute(routePath, bypassCache: true);
    } on Object {
      // Ignore transient reload errors while the dev compiler is mid-build.
    }
  }

  /// Disconnects any active SSE dev-reload stream.
  Future<void> disconnectDevReload() async {
    final sse = _sseClient;
    _sseClient = null;
    await sse?.dispose();
  }

  /// Closes any active SSE stream, clears caches, and closes the underlying
  /// [HttpClient] if owned by this instance.
  Future<void> dispose() async {
    if (_disposed) {
      return;
    }
    _disposed = true;
    await disconnectDevReload();
    _routeCache.clear();
    _resourceCache.clear();
    lfhCache.clear();
    if (_ownsHttpClient) {
      _httpClient.close(force: true);
    }
  }

  void _checkAlive() {
    if (_disposed) {
      throw StateError('NetworkClient has already been disposed.');
    }
  }

  Uri _resolveUri(String pathOrUrl) {
    final parsed = Uri.tryParse(pathOrUrl);
    if (parsed != null && parsed.hasScheme) {
      return parsed;
    }
    return baseUri.resolve(pathOrUrl);
  }

  static Future<Uint8List> _readResponseBytes(HttpClientResponse resp) async {
    final builder = BytesBuilder(copy: false);
    await for (final chunk in resp) {
      builder.add(chunk);
    }
    return builder.takeBytes();
  }

  static bool _parseTrustedHeader(String? header, {required bool fallback}) {
    if (header == null || header.trim().isEmpty) {
      return fallback;
    }
    final normalized = header.trim().toLowerCase();
    if (normalized == '0' || normalized == 'false') {
      return false;
    }
    if (normalized == '1' || normalized == 'true') {
      return true;
    }
    return fallback;
  }

  static String _encodeNulPairs(Map<String, String> params) {
    if (params.isEmpty) {
      return '';
    }
    final sb = StringBuffer();
    for (final entry in params.entries) {
      if (entry.key.isEmpty) {
        continue;
      }
      sb
        ..write(entry.key)
        ..write('\u0000')
        ..write(entry.value)
        ..write('\u0000');
    }
    return sb.toString();
  }

  /// The HTTP method for `ServerActionParams.method` (`HttpMethod`), with
  /// `ACTION_RESPONSE_MODE_RAW` defaulting to GET and everything else to POST.
  static String _httpMethodString(int methodCode, {required int responseMode}) {
    return switch (methodCode) {
      1 => 'GET',
      2 => 'POST',
      3 => 'PUT',
      4 => 'PATCH',
      5 => 'DELETE',
      6 => 'HEAD',
      _ => responseMode == 2 ? 'GET' : 'POST',
    };
  }

  static String _normalizeRoute(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty || trimmed == '/') {
      return '/index';
    }
    return trimmed.startsWith('/') ? trimmed : '/$trimmed';
  }
}
