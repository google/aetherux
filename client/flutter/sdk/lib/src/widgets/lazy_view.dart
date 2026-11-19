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
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../ffi/upb_node.g.dart';
import '../layout/flex_layout.dart';
import '../network/layout_stream.dart';
import '../network/network_client.dart';
import '../protocol/client_protocol.dart';
import '../state/observable_state_store.dart';
import 'auth_offline_telemetry.dart';
import 'lazy_view_loading.dart';
import 'node_renderer.dart';
import 'runtime_controller.dart';

/// Raw HTTP response returned by [LazyViewHttp.fetcher] or
/// [RuntimeController.lazyViewFetcher].
typedef LazyViewFetchResult = ({
  int statusCode,
  Uint8List body,
  Map<String, String> headers,
});

/// Pluggable async fetcher signature for `LAZY_VIEW` sub-layouts.
typedef LazyViewFetcher = Future<LazyViewFetchResult> Function(
  Uri uri,
  Map<String, String> headers,
);

/// Resolves a `LAZY_VIEW` or route target URL against the currently active
/// screen path (`sys.active_route`), matching Android (`resolveRelativeRouteUrl`
/// in `ComponentRegistry.kt`) and iOS (`resolveRelativeRouteUrl` in
/// `ComponentRegistry.swift`).
String resolveAetherRelativeRouteUrl(
  String targetUrl, {
  String? activeScreenPath,
}) {
  final target = targetUrl.trim();
  if (target.isEmpty) {
    return '';
  }
  final lower = target.toLowerCase();
  if (lower.startsWith('http://') || lower.startsWith('https://')) {
    return target;
  }

  final rawBase = (activeScreenPath == null || activeScreenPath.trim().isEmpty)
      ? '/demo/tsx/00_overview_hub'
      : activeScreenPath.trim();
  final normalizedBase = rawBase.startsWith('/') ? rawBase : '/$rawBase';

  if (target.startsWith('demo/') || target.startsWith('reference_app/')) {
    return '/$target';
  }

  try {
    final baseUri = Uri.parse('aether://route$normalizedBase');
    final resolved = baseUri.resolve(target);
    final path = resolved.path.isEmpty ? target : resolved.path;
    if (resolved.hasQuery) {
      return '$path?${resolved.query}';
    }
    return path;
  } on FormatException {
    return target.startsWith('/') ? target : '/$target';
  }
}

/// Ensures the path segment of [urlOrPath] ends with `.pb` before any query or
/// fragment.
String ensureAetherPbSuffix(String urlOrPath) {
  final trimmed = urlOrPath.trim();
  if (trimmed.isEmpty) {
    return '';
  }
  final qIdx = trimmed.indexOf('?');
  final hIdx = trimmed.indexOf('#');
  final splitIdx = (qIdx >= 0 && hIdx >= 0)
      ? (qIdx < hIdx ? qIdx : hIdx)
      : (qIdx >= 0 ? qIdx : hIdx);
  final pathPart = splitIdx >= 0 ? trimmed.substring(0, splitIdx) : trimmed;
  final suffixPart = splitIdx >= 0 ? trimmed.substring(splitIdx) : '';
  final withPb = pathPart.toLowerCase().endsWith('.pb')
      ? pathPart
      : '$pathPart.pb';
  return '$withPb$suffixPart';
}

/// Resolves [rawTargetUrl] into a concrete `.pb` [Uri] against [activeRoute]
/// and [baseUri].
Uri? resolveAetherLazyViewTargetUri(
  String rawTargetUrl, {
  String? activeRoute,
  Uri? baseUri,
}) {
  final routeUrl = resolveAetherRelativeRouteUrl(
    rawTargetUrl,
    activeScreenPath: activeRoute,
  );
  if (routeUrl.isEmpty) {
    return null;
  }
  final withPb = ensureAetherPbSuffix(routeUrl);
  final lower = withPb.toLowerCase();
  if (lower.startsWith('http://') || lower.startsWith('https://')) {
    return Uri.tryParse(withPb);
  }
  if (baseUri != null) {
    try {
      return baseUri.resolve(withPb);
    } on FormatException {
      return null;
    }
  }
  // When no server origin is configured, construct a synthetic local URI so
  // custom test fetchers can still intercept relative `LAZY_VIEW` loads.
  final normalized = withPb.startsWith('/') ? withPb : '/$withPb';
  return Uri.tryParse('http://localhost$normalized');
}

/// Loaded sub-viewport layout paired with the `LAZY_VIEW` `url` it was fetched
/// for.
final class LoadedLazyLayout {
  /// Creates an [LoadedLazyLayout] for [url] and [controller].
  const LoadedLazyLayout({required this.url, required this.controller});

  /// Resolved `UINode.url` value this sub-viewport was loaded from.
  final String url;

  /// Child [RuntimeController] owning the sub-viewport's native
  /// `AetherHostState`.
  final RuntimeController controller;
}

/// Publishes [fetched] only if its [LoadedLazyLayout.url] still matches
/// [latestUrl], disposing any superseded [RuntimeController] so rapid
/// `url` changes never leak native viewports.
LoadedLazyLayout? dropStaleLazyLayout({
  required LoadedLazyLayout? current,
  required LoadedLazyLayout fetched,
  required String latestUrl,
}) {
  if (fetched.url == latestUrl) {
    if (current != null && !identical(current.controller, fetched.controller)) {
      current.controller.dispose();
    }
    return fetched;
  }
  fetched.controller.dispose();
  return null;
}

/// HTTP transport and LFH delta-completion pipeline for `LAZY_VIEW` sub-layouts.
final class LazyViewHttp {
  LazyViewHttp._();

  /// Optional global fetcher override for hermetic tests.
  static LazyViewFetcher? fetcher;

  /// Process-wide fallback LFH cache when no [NetworkClient] is attached to the
  /// controller.
  static final LfhCache lfhCache = LfhCache();

  /// Resolves the base [Uri] for relative `LAZY_VIEW` URLs on [controller].
  static Uri? resolveBaseUri(RuntimeController controller) {
    final clientUri = controller.attachedClient?.baseUri;
    if (clientUri != null) {
      return clientUri;
    }
    final origin = controller.actionDispatcher.currentOrigin.trim();
    if (origin.isNotEmpty) {
      final parsed = Uri.tryParse(origin);
      if (parsed != null && parsed.hasScheme) {
        return parsed;
      }
    }
    return null;
  }

  /// Fetches and LFH-completes the serialized `LayoutResponse` protobuf for
  /// [targetUri], returning `null` if the fetch or envelope completion fails.
  static Future<Uint8List?> fetchLayoutBytes({
    required RuntimeController controller,
    required Uri targetUri,
  }) async {
    Future<Uint8List?> performFetch({
      required Map<String, String> extraHeaders,
      required bool advertiseLfhs,
    }) async {
      final cache = controller.attachedClient?.lfhCache ?? lfhCache;
      final headers = <String, String>{
        'Accept': LayoutStream.accept,
        'Accept-Language': _resolveLocaleHeader(controller),
        'X-Aether-Client': 'native',
        ..._nativeAssetRequestHeaders(),
        ...extraHeaders,
      };
      if (advertiseLfhs) {
        final lfhHeader = cache.headerValue;
        if (lfhHeader.isNotEmpty) {
          headers['X-Aether-LFHs'] = lfhHeader;
        }
      }

      final activeFetcher = controller.lazyViewFetcher ?? fetcher;
      final LazyViewFetchResult res;
      if (activeFetcher != null) {
        res = await activeFetcher(targetUri, headers);
      } else {
        res = await _defaultHttpFetch(targetUri, headers);
      }

      if (res.statusCode == 200) {
        if (res.body.isEmpty) {
          return null;
        }
        final completed = cache.completeOrRecordLayoutResponse(res.body);
        final respLfh =
            res.headers['x-aether-lfh'] ?? res.headers['X-Aether-LFH'];
        if (respLfh != null && respLfh.trim().isNotEmpty) {
          cache.addLfh(respLfh);
        }
        if (completed == null) {
          if (advertiseLfhs) {
            return performFetch(
              extraHeaders: extraHeaders,
              advertiseLfhs: false,
            );
          }
          return null;
        }
        await _fetchMissingNativeAssets(
          layoutBytes: completed,
          targetUri: targetUri,
          extraHeaders: extraHeaders,
          activeFetcher: activeFetcher,
          nativeAssetScope: controller.nativeAssetScope,
        );
        return completed;
      }

      if (res.statusCode == 304 && advertiseLfhs) {
        return performFetch(extraHeaders: extraHeaders, advertiseLfhs: false);
      }
      return null;
    }

    try {
      final auth = controller.authManager;
      if (auth != null) {
        final outcome = await auth.executeWith401Retry<Uint8List?>(
          request: AuthRequest(
            kind: AuthRequestKind.lazyView,
            url: targetUri.toString(),
            appOrigin: controller.actionDispatcher.currentOrigin,
            trusted: controller.stateStore.isRouteTrusted,
          ),
          send: (extraHeaders) async {
            final activeFetcher = controller.lazyViewFetcher ?? fetcher;
            final cache = controller.attachedClient?.lfhCache ?? lfhCache;
            final headers = <String, String>{
              'Accept': LayoutStream.accept,
              'Accept-Language': _resolveLocaleHeader(controller),
              'X-Aether-Client': 'native',
              ..._nativeAssetRequestHeaders(),
              if (cache.headerValue.isNotEmpty)
                'X-Aether-LFHs': cache.headerValue,
              ...extraHeaders,
            };
            final res = activeFetcher != null
                ? await activeFetcher(targetUri, headers)
                : await _defaultHttpFetch(targetUri, headers);
            if (res.statusCode == 401) {
              return (statusCode: 401, response: null);
            }
            if (res.statusCode == 200 && res.body.isNotEmpty) {
              var completed = cache.completeOrRecordLayoutResponse(res.body);
              final respLfh =
                  res.headers['x-aether-lfh'] ?? res.headers['X-Aether-LFH'];
              if (respLfh != null && respLfh.trim().isNotEmpty) {
                cache.addLfh(respLfh);
              }
              completed ??= await performFetch(
                extraHeaders: extraHeaders,
                advertiseLfhs: false,
              );
              if (completed != null) {
                await _fetchMissingNativeAssets(
                  layoutBytes: completed,
                  targetUri: targetUri,
                  extraHeaders: extraHeaders,
                  activeFetcher: activeFetcher,
                  nativeAssetScope: controller.nativeAssetScope,
                );
                return (statusCode: 200, response: completed);
              }
              return (statusCode: 500, response: null);
            }
            if (res.statusCode == 304) {
              final retried = await performFetch(
                extraHeaders: extraHeaders,
                advertiseLfhs: false,
              );
              if (retried != null) {
                return (statusCode: 200, response: retried);
              }
            }
            return (statusCode: res.statusCode, response: null);
          },
        );
        return outcome.response;
      }
      return await performFetch(
        extraHeaders: const <String, String>{},
        advertiseLfhs: true,
      );
    } on Object {
      return null;
    }
  }

  static String _resolveLocaleHeader(RuntimeController controller) {
    final override = controller.localeOverride;
    if (override != null && override.trim().isNotEmpty) {
      return override.trim().replaceAll('_', '-');
    }
    final stateLocale = controller.stateStore.getString('sys.locale');
    if (stateLocale != null && stateLocale.trim().isNotEmpty) {
      return stateLocale.trim().replaceAll('_', '-');
    }
    return 'en-US';
  }

  static Map<String, String> _nativeAssetRequestHeaders() {
    NetworkClient.ensureFlutterPlatformTag();
    final cursorBytes = cBridgeReadBytes(
      core.c_aether_native_asset_headers,
      core.c_aether_read_result_bytes,
    );
    if (cursorBytes.isEmpty) {
      return const <String, String>{'X-Aether-Platform': 'flutter'};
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
    headers.putIfAbsent('X-Aether-Platform', () => 'flutter');
    return headers;
  }

  static Future<void> _fetchMissingNativeAssets({
    required Uint8List layoutBytes,
    required Uri targetUri,
    required Map<String, String> extraHeaders,
    required LazyViewFetcher? activeFetcher,
    required int nativeAssetScope,
  }) async {
    if (layoutBytes.isEmpty) {
      return;
    }
    NetworkClient.ensureFlutterPlatformTag();
    final cursorBytes = withNativeBytes(
      layoutBytes,
      (ptr, len) => cBridgeReadBytes(
        (ob, bc) => core.c_aether_native_assets_to_fetch(ptr, len, ob, bc),
        core.c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes.isEmpty) {
      return;
    }
    final cursor = UpbBinaryCursor(cursorBytes);
    final count = cursor.readInt32();
    if (count <= 0) {
      return;
    }
    for (var i = 0; i < count; i++) {
      final kind = cursor.readString();
      final hash = cursor.readString();
      final path = cursor.readString();
      if (kind.isEmpty || hash.isEmpty || path.isEmpty) {
        continue;
      }
      final assetUri = targetUri.resolve(path);
      try {
        final res = activeFetcher != null
            ? await activeFetcher(assetUri, extraHeaders)
            : await _defaultHttpFetch(assetUri, extraHeaders);
        if (res.statusCode == 200 && res.body.isNotEmpty) {
          withUtf8Bytes(kind, (kindPtr, kindLen) {
            withUtf8Bytes(hash, (hashPtr, hashLen) {
              withNativeBytes(res.body, (bytesPtr, bytesLen) {
                core.c_aether_ingest_fetched_native_asset(
                  nativeAssetScope,
                  kindPtr,
                  kindLen,
                  hashPtr,
                  hashLen,
                  bytesPtr,
                  bytesLen,
                );
              });
            });
          });
        }
      } on Object {
        // Non-fatal; layout falls back to embedded tokens/styles.
      }
    }
  }

  static Future<LazyViewFetchResult> _defaultHttpFetch(
    Uri uri,
    Map<String, String> headers,
  ) async {
    final client = HttpClient();
    var keepOpen = false;
    try {
      final request = await client.getUrl(uri);
      headers.forEach(request.headers.set);
      final response = await request.close();
      final respHeaders = <String, String>{};
      response.headers.forEach((name, values) {
        if (values.isNotEmpty) {
          respHeaders[name.toLowerCase()] = values.join(', ');
        }
      });
      if (response.statusCode == 200 &&
          LayoutStream.isStream(respHeaders['content-type'])) {
        // A streamed layout's shell: the rest follows into the lazy view's
        // viewport once it applies the shell (STATE_SEMANTICS.md §27 rule 6),
        // so the client stays open until then.
        final shell = await LayoutStreams.instance.readShell(response);
        keepOpen = shell != null;
        return (
          statusCode: response.statusCode,
          body: shell ?? Uint8List(0),
          headers: respHeaders,
        );
      }
      final builder = BytesBuilder(copy: false);
      await for (final chunk in response) {
        builder.add(chunk);
      }
      return (
        statusCode: response.statusCode,
        body: builder.takeBytes(),
        headers: respHeaders,
      );
    } finally {
      if (!keepOpen) {
        client.close(force: true);
      }
    }
  }
}

/// Renders an Aether `NODE_TYPE_LAZY_VIEW` node:
/// - Lazy (the default) starts its first load once it comes within one
///   viewport of the screen; `loading="eager"` loads at mount
///   (`STATE_SEMANTICS.md` "Lazy view loading"). Under a pending `SUSPENSE`
///   the `FALLBACK` on screen in its place decides.
/// - While unloaded, renders its inline fallback children with a minimum
///   placeholder height of [placeholderMinHeight] (`140.0` dp) unless the node
///   authors an explicit `min_height`.
/// - On first load under a `SUSPENSE` ancestor (with a `FALLBACK` child),
///   registers a suspension source (`sys.suspense_sources` /
///   `sys.suspense_pending`) until the fetch settles.
/// - On fetch or parse failure, marks the nearest `ERROR_BOUNDARY` ancestor in
///   `sys.error_boundaries`; on subsequent success, clears its mark.
/// - When a bound `url` changes to a new non-empty URL, keeps the previously
///   loaded sub-viewport visible on screen while the new layout fetches in the
///   background (no placeholder flash); when cleared to `""`, unloads back to
///   its inline children.
/// - Inherits typography from the `LAZY_VIEW` node into the sub-viewport via
///   `c_aether_viewport_inherit_text_from` and lays out the sub-viewport root
///   through `aetherSubtreeWrapperHandle`.
final class LazyViewWidget extends StatefulWidget {
  /// Creates an [LazyViewWidget] for [nodeHandle] in [controller].
  const LazyViewWidget({
    required this.controller,
    required this.nodeHandle,
    required this.textDirection,
    this.debugOnBuild,
    super.key,
  });

  /// Default minimum height (in logical pixels / dp) reserved for an unloaded
  /// `LAZY_VIEW` placeholder when no explicit `min_height` is authored.
  static const double placeholderMinHeight = 140.0;

  /// Parent viewport runtime controller.
  final RuntimeController controller;

  /// Arena handle of the `LAZY_VIEW` node in [controller].
  final int nodeHandle;

  /// Resolved text direction for the `LAZY_VIEW` container.
  final TextDirection textDirection;

  /// Optional rebuild instrumentation callback.
  final void Function(int handle)? debugOnBuild;

  @override
  State<LazyViewWidget> createState() => _LazyViewWidgetState();
}

final class _LazyViewWidgetState extends State<LazyViewWidget> {
  LoadedLazyLayout? _loaded;
  Listenable? _loadedLayoutListenable;
  String _latestTargetUrl = '';
  String _inFlightUrl = '';

  /// The url whose load last failed: not retried until the url changes, as on
  /// the other clients.
  String _failedUrl = '';
  int _fetchSeq = 0;
  bool _settledOnce = false;
  bool _isSuspended = false;

  /// Set once the first load starts: a new url then loads at once. Cleared by
  /// an unload (no url), after which the view waits to come near again.
  bool _started = false;

  /// Whether the view's own box is within a viewport of the screen.
  bool _selfNear = false;

  /// The suspense-pending cell and fallback registry this view listens to.
  KeyCell? _pendingCell;
  SuspenseFallbackNear? _fallbackNear;

  late final String _suspenseSourceId =
      'lazy_${widget.nodeHandle}_${identityHashCode(this)}';

  @override
  void initState() {
    super.initState();
    _attachNearListeners();
    _syncTargetUrl();
  }

  void _attachNearListeners() {
    final controller = widget.controller;
    if (controller.isDisposed || controller.stateStore.isDisposed) {
      return;
    }
    _pendingCell = controller.stateStore.cellForKey(
      RuntimeController.suspensePendingKey,
    )..addListener(_onPendingChanged);
    _fallbackNear = SuspenseFallbackNear.of(controller)
      ..addListener(_onNearChanged);
  }

  void _detachNearListeners() {
    _pendingCell?.removeListener(_onPendingChanged);
    _pendingCell = null;
    _fallbackNear?.removeListener(_onNearChanged);
    _fallbackNear = null;
  }

  void _onPendingChanged(String? _) => _onNearChanged();

  /// Re-checks whether to start, safely outside a build or layout.
  void _onNearChanged() {
    if (!mounted) {
      return;
    }
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) => _onNearChanged());
      return;
    }
    setState(() {});
    _syncTargetUrl();
  }

  void _onSelfNear(bool near) {
    if (_selfNear == near) {
      return;
    }
    _selfNear = near;
    if (near) {
      _onNearChanged();
    }
  }

  /// Whether the view waits for the viewport ([aetherLazyViewWaitsForViewport]).
  bool _waitsForViewport() {
    final vp = widget.controller.viewportPtr;
    final node = UpbNode(widget.nodeHandle);
    if (vp == 0 || !widget.controller.tree.isValid(node)) {
      return false;
    }
    return aetherLazyViewWaitsForViewport(node.loadingStrategy(vp));
  }

  /// The pending `SUSPENSE` whose `FALLBACK` stands in for this view, if any.
  String? _hiddenBy() {
    final controller = widget.controller;
    if (controller.isDisposed || controller.viewportPtr == 0) {
      return null;
    }
    final candidates = aetherHidingSuspenseCandidates(
      controller.tree,
      UpbNode(widget.nodeHandle),
    );
    if (candidates.isEmpty) {
      return null;
    }
    return aetherHidingSuspenseId(candidates, controller.isPendingSuspense);
  }

  /// Whether the first load may start (`STATE_SEMANTICS.md` §28).
  bool _shouldLoad() {
    if (_started || !_waitsForViewport()) {
      return true;
    }
    final hiddenBy = _hiddenBy();
    if (hiddenBy != null) {
      return SuspenseFallbackNear.of(widget.controller).isNear(hiddenBy);
    }
    return _selfNear;
  }

  @override
  void didUpdateWidget(covariant LazyViewWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller) ||
        oldWidget.nodeHandle != widget.nodeHandle) {
      _settleIfSuspended(oldWidget.controller);
      _detachLoadedListeners(oldWidget.controller);
      _detachNearListeners();
      _attachNearListeners();
      _loaded?.controller.dispose();
      _loaded = null;
      _latestTargetUrl = '';
      _inFlightUrl = '';
      _failedUrl = '';
      _settledOnce = false;
      _started = false;
      _selfNear = false;
    }
    _syncTargetUrl();
  }

  @override
  void dispose() {
    _fetchSeq++;
    _settleIfSuspended(widget.controller);
    _detachLoadedListeners();
    _detachNearListeners();
    _loaded?.controller.dispose();
    _loaded = null;
    super.dispose();
  }

  void _settleIfSuspended(RuntimeController controller) {
    if (_isSuspended) {
      _isSuspended = false;
      controller.settleSuspense(_suspenseSourceId);
    }
  }

  String _readCurrentUrl() {
    final vp = widget.controller.viewportPtr;
    if (vp == 0 || widget.controller.isDisposed) {
      return '';
    }
    final node = UpbNode(widget.nodeHandle);
    if (!widget.controller.tree.isValid(node)) {
      return '';
    }
    return node.url(vp).trim();
  }

  void _syncTargetUrl() {
    final nextUrl = _readCurrentUrl();
    _latestTargetUrl = nextUrl;

    if (nextUrl.isEmpty) {
      // No route to show: unload, and wait for the next one to come near.
      _fetchSeq++;
      _inFlightUrl = '';
      _failedUrl = '';
      _started = false;
      _settleIfSuspended(widget.controller);
      if (_loaded != null) {
        _detachLoadedListeners();
        _loaded!.controller.dispose();
        _loaded = null;
        widget.controller.markNodeLayoutDirty(widget.nodeHandle);
      }
      return;
    }

    if (_loaded != null && _loaded!.url == nextUrl) {
      return;
    }
    if (_inFlightUrl == nextUrl || _failedUrl == nextUrl) {
      return;
    }

    // The first load is registered at mount, before a lazy view comes near:
    // the FALLBACK holds until the view has loaded, however long it waits.
    final node = UpbNode(widget.nodeHandle);
    final suspenseId = !_settledOnce && !_isSuspended && _loaded == null
        ? widget.controller.nearestSuspenseId(node)
        : null;
    if (suspenseId != null) {
      _isSuspended = true;
      widget.controller.suspendSuspense(suspenseId, _suspenseSourceId);
    }
    if (!_shouldLoad()) {
      return;
    }
    _started = true;

    _inFlightUrl = nextUrl;
    final seq = ++_fetchSeq;

    unawaited(_runFetch(targetUrl: nextUrl, seq: seq));
  }

  Future<void> _runFetch({required String targetUrl, required int seq}) async {
    final parentController = widget.controller;
    if (parentController.isDisposed || parentController.viewportPtr == 0) {
      return;
    }
    final node = UpbNode(widget.nodeHandle);
    final errorBoundaryId = parentController.nearestErrorBoundaryId(node);
    final currentPath = parentController.currentPath.trim();
    final activeRoute =
        (currentPath.isNotEmpty && currentPath != '/' && currentPath != '/test')
        ? currentPath
        : (parentController.stateStore.getString('_aether_active_route') ??
              parentController.stateStore.getString('sys.active_route') ??
              parentController.stateStore.getString('sys.initial_route') ??
              parentController.currentPath);
    final baseUri = LazyViewHttp.resolveBaseUri(parentController);
    final targetUri = resolveAetherLazyViewTargetUri(
      targetUrl,
      activeRoute: activeRoute,
      baseUri: baseUri,
    );

    Uint8List? bytes;
    if (targetUri != null) {
      bytes = await LazyViewHttp.fetchLayoutBytes(
        controller: parentController,
        targetUri: targetUri,
      );
    }

    if (!mounted || parentController.isDisposed || seq != _fetchSeq) {
      return;
    }

    try {
      if (bytes == null || bytes.isEmpty) {
        _inFlightUrl = '';
        _failedUrl = targetUrl;
        if (errorBoundaryId != null) {
          parentController.markErrorBoundary(errorBoundaryId, errored: true);
        }
        return;
      }

      final subController = parentController.createSubViewportController();
      try {
        subController.loadLayoutBytes(bytes);
      } on Object {
        subController.dispose();
        _inFlightUrl = '';
        _failedUrl = targetUrl;
        if (errorBoundaryId != null) {
          parentController.markErrorBoundary(errorBoundaryId, errored: true);
        }
        return;
      }

      subController.inheritTextFrom(parentController, widget.nodeHandle);

      final published = dropStaleLazyLayout(
        current: _loaded,
        fetched: LoadedLazyLayout(url: targetUrl, controller: subController),
        latestUrl: _latestTargetUrl,
      );
      if (published == null) {
        return;
      }

      _detachLoadedListeners();
      _loaded = published;
      _inFlightUrl = '';
      _failedUrl = '';
      _attachLoadedListeners(published.controller);

      if (errorBoundaryId != null) {
        parentController.markErrorBoundary(errorBoundaryId, errored: false);
      }
      parentController.markNodeLayoutDirty(widget.nodeHandle);
      if (mounted) {
        setState(() {});
      }
    } finally {
      if (!_settledOnce) {
        _settledOnce = true;
        _settleIfSuspended(parentController);
      }
    }
  }

  void _attachLoadedListeners(RuntimeController subController) {
    if (!widget.controller.isDisposed) {
      widget.controller.rootController.agentTools.addSource(subController);
    }
    subController.addListener(_onSubViewportChanged);
    final root = subController.tree.root;
    if (root.isValid) {
      final listenable = subController.listenableForLayout(
        aetherSubtreeWrapperHandle(root.handle),
      );
      _loadedLayoutListenable = listenable;
      listenable.addListener(_onSubViewportChanged);
    }
  }

  void _detachLoadedListeners([RuntimeController? ownerOverride]) {
    final current = _loaded;
    if (current != null) {
      final owner = ownerOverride ?? widget.controller;
      if (!owner.isDisposed) {
        owner.rootController.agentTools.removeSource(current.controller);
      }
      current.controller.removeListener(_onSubViewportChanged);
    }
    _loadedLayoutListenable?.removeListener(_onSubViewportChanged);
    _loadedLayoutListenable = null;
  }

  void _onSubViewportChanged() {
    if (!mounted || widget.controller.isDisposed) {
      return;
    }
    widget.controller.markNodeLayoutDirty(widget.nodeHandle);
  }

  double _resolvePlaceholderMinHeight(int vp, UpbNode node) {
    final key = node.layoutStyleMinHeightTokenKey(vp);
    if (key.isNotEmpty) {
      final tokenDp = withUtf8Bytes(key, core.c_aether_resolve_dimension_dp);
      if (tokenDp.isFinite && tokenDp >= 0) {
        return tokenDp;
      }
    }
    if (node.hasLayoutStyleMinHeightVh(vp)) {
      final vh = node.layoutStyleMinHeightVh(vp);
      final vpH =
          double.tryParse(
            widget.controller.stateStore.getString('sys.viewport_height') ?? '',
          ) ??
          844.0;
      if (vh.isFinite && vh >= 0) {
        return vh * vpH;
      }
    }
    if (node.hasLayoutStyleMinHeightDp(vp)) {
      final dp = node.layoutStyleMinHeightDp(vp);
      if (dp.isFinite && dp >= 0) {
        return dp;
      }
    }
    return LazyViewWidget.placeholderMinHeight;
  }

  @override
  Widget build(BuildContext context) {
    final content = _buildContent(context);
    // Watches its own box until it comes near, unless a pending SUSPENSE hides
    // it (then that SUSPENSE's FALLBACK decides).
    final probing = !_started && _waitsForViewport() && _hiddenBy() == null;
    return NearViewportProbe(
      enabled: probing,
      onNear: _onSelfNear,
      child: content,
    );
  }

  Widget _buildContent(BuildContext context) {
    // Re-check the node's `url` on every build in case a `StateBinding` updated
    // `node.url(vp)` in place and pulsed this node widget.
    _syncTargetUrl();

    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = UpbNode(widget.nodeHandle);
    if (vp == 0 || !tree.isValid(node)) {
      return const SizedBox.shrink();
    }

    final loaded = _loaded;
    if (loaded != null &&
        !loaded.controller.isDisposed &&
        loaded.controller.viewportPtr != 0) {
      final subTree = loaded.controller.tree;
      final subRoot = subTree.root;
      if (subRoot.isValid) {
        loaded.controller.inheritTextFrom(widget.controller, widget.nodeHandle);
        final wrapperHandle = aetherSubtreeWrapperHandle(subRoot.handle);
        final solverChildren = queryAetherLayoutChildren(
          loaded.controller.viewportPtr,
          wrapperHandle,
        );
        var subChild = solverChildren != null
            ? buildAetherFlexContainer(
                controller: loaded.controller,
                containerHandle: wrapperHandle,
                textDirection: widget.textDirection,
                debugOnBuild: widget.debugOnBuild,
              )
            : NodeWidget(
                controller: loaded.controller,
                handle: subRoot.handle,
                debugOnBuild: widget.debugOnBuild,
              );
        final insets = queryAetherLayoutInsets(vp, widget.nodeHandle);
        if (insets != EdgeInsets.zero) {
          subChild = Padding(padding: insets, child: subChild);
        }
        return KeyedSubtree(
          key: ValueKey<String>('aether_lazy_loaded_${loaded.url}'),
          child: subChild,
        );
      }
    }

    final minHeightDp = _resolvePlaceholderMinHeight(vp, node);
    final solverChildren = queryAetherLayoutChildren(vp, widget.nodeHandle);
    final Widget fallbackChild;
    if (solverChildren != null) {
      fallbackChild = buildAetherFlexContainer(
        controller: widget.controller,
        containerHandle: widget.nodeHandle,
        textDirection: widget.textDirection,
        debugOnBuild: widget.debugOnBuild,
      );
    } else {
      final count = tree.childCount(node);
      if (count == 0) {
        fallbackChild = const SizedBox(width: double.infinity, height: 0);
      } else {
        fallbackChild = Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            for (var i = 0; i < count; i++)
              NodeWidget(
                key: ValueKey<int>(tree.childAt(node, i).handle),
                controller: widget.controller,
                handle: tree.childAt(node, i).handle,
                debugOnBuild: widget.debugOnBuild,
              ),
          ],
        );
      }
    }

    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: minHeightDp),
      child: fallbackChild,
    );
  }
}
