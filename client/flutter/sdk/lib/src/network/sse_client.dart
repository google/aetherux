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

/// Single Server-Sent Event frame decoded by [SseParser].
final class SseEvent {
  /// Creates an immutable SSE event.
  const SseEvent({
    required this.event,
    required this.data,
    this.id,
    this.retryMs,
  });

  /// Event name (`'message'` when no `event:` line was sent).
  final String event;

  /// Concatenated `data:` lines joined by `\n`.
  final String data;

  /// Last non-NUL `id:` field seen on the stream, if any.
  final String? id;

  /// Optional reconnect interval in milliseconds from a `retry:` line.
  final int? retryMs;

  @override
  String toString() =>
      'SseEvent(event: $event, id: $id, retryMs: $retryMs, data: $data)';
}

/// WHATWG-compliant Server-Sent Events (`text/event-stream`) byte-stream
/// parser that handles multi-byte UTF-8 sequences split across TCP chunks,
/// `\r\n` / `\r` / `\n` line endings, leading UTF-8 BOM, comment heartbeats,
/// and data-less reload events.
final class SseParser extends StreamTransformerBase<List<int>, SseEvent> {
  /// Creates an SSE stream transformer.
  const SseParser();

  static const Set<String> _dataOptionalReloadEvents = <String>{
    'layout_update',
    'resync_required',
    'reload',
  };

  @override
  Stream<SseEvent> bind(Stream<List<int>> stream) {
    late final StreamController<SseEvent> controller;
    StreamSubscription<String>? sub;

    var lineBuffer = StringBuffer();
    var sawFirstChar = false;
    var pendingCarriageReturn = false;

    String? eventType;
    final dataLines = <String>[];
    var hasDataField = false;
    String? lastEventId;
    int? retryMs;

    void dispatchFrame() {
      final effectiveEvent = (eventType == null || eventType!.isEmpty)
          ? 'message'
          : eventType!;
      final isReloadWithoutData =
          !hasDataField &&
          eventType != null &&
          _dataOptionalReloadEvents.contains(effectiveEvent);
      if (hasDataField || isReloadWithoutData) {
        controller.add(
          SseEvent(
            event: effectiveEvent,
            data: dataLines.join('\n'),
            id: lastEventId,
            retryMs: retryMs,
          ),
        );
      }
      eventType = null;
      dataLines.clear();
      hasDataField = false;
      retryMs = null;
    }

    void processLine(String rawLine) {
      if (rawLine.isEmpty) {
        dispatchFrame();
        return;
      }
      if (rawLine.startsWith(':')) {
        // Heartbeat / comment line.
        return;
      }
      final colonIdx = rawLine.indexOf(':');
      final String field;
      var value = '';
      if (colonIdx < 0) {
        field = rawLine;
      } else {
        field = rawLine.substring(0, colonIdx);
        final valueStart =
            (colonIdx + 1 < rawLine.length &&
                rawLine.codeUnitAt(colonIdx + 1) == 0x20)
            ? colonIdx + 2
            : colonIdx + 1;
        value = rawLine.substring(valueStart);
      }

      switch (field) {
        case 'event':
          eventType = value;
        case 'data':
          hasDataField = true;
          dataLines.add(value);
        case 'id':
          // Per WHATWG SSE spec, ignore `id` fields containing NUL (`\u0000`).
          if (!value.contains('\u0000')) {
            lastEventId = value;
          }
        case 'retry':
          if (value.isNotEmpty && _isAsciiDigits(value)) {
            final parsed = int.tryParse(value);
            if (parsed != null && parsed >= 0) {
              retryMs = parsed;
            }
          }
      }
    }

    void onChunk(String text) {
      var chunk = text;
      if (!sawFirstChar && chunk.isNotEmpty) {
        sawFirstChar = true;
        if (chunk.codeUnitAt(0) == 0xFEFF) {
          chunk = chunk.substring(1);
        }
      }
      var i = 0;
      final len = chunk.length;
      if (pendingCarriageReturn && len > 0) {
        pendingCarriageReturn = false;
        if (chunk.codeUnitAt(0) == 0x0A) {
          i = 1;
        }
      }
      while (i < len) {
        final cu = chunk.codeUnitAt(i);
        if (cu == 0x0D) {
          processLine(lineBuffer.toString());
          lineBuffer = StringBuffer();
          if (i + 1 < len) {
            if (chunk.codeUnitAt(i + 1) == 0x0A) {
              i += 2;
              continue;
            }
          } else {
            pendingCarriageReturn = true;
          }
          i++;
        } else if (cu == 0x0A) {
          processLine(lineBuffer.toString());
          lineBuffer = StringBuffer();
          i++;
        } else {
          lineBuffer.writeCharCode(cu);
          i++;
        }
      }
    }

    controller = StreamController<SseEvent>(
      onListen: () {
        sub = const Utf8Decoder(allowMalformed: true)
            .bind(stream)
            .listen(
              onChunk,
              onError: controller.addError,
              onDone: () {
                controller.close();
              },
            );
      },
      onPause: () => sub?.pause(),
      onResume: () => sub?.resume(),
      onCancel: () => sub?.cancel(),
    );
    return controller.stream;
  }

  static bool _isAsciiDigits(String s) {
    for (var i = 0; i < s.length; i++) {
      final cu = s.codeUnitAt(i);
      if (cu < 0x30 || cu > 0x39) {
        return false;
      }
    }
    return true;
  }
}

/// Live Server-Sent Events client for `/_aether/api/v1/subscribe` supporting
/// `bin/aether dev` hot-reload (`layout_update` / `resync_required`) and real-time
/// state push frames (`dynamic_state`).
final class SseClient {
  /// Creates an SSE subscription client.
  SseClient({
    required this.baseUri,
    this.subscribePath = '/_aether/api/v1/subscribe',
    this.clientVersion = '1',
    this.route = '/index',
    List<String> channels = const <String>['development'],
    this.initialRetryDelay = const Duration(milliseconds: 250),
    this.maxRetryDelay = const Duration(seconds: 5),
    this.coalesceWindow = const Duration(milliseconds: 16),
    this.autoReconnect = true,
    this.onConnected,
    this.onReloadNeeded,
    this.onPushStateJson,
    this.onPushStateJsonBatch,
    this.onEvent,
    this.onError,
    HttpClient? httpClient,
  }) : _channels = channels
           .map((c) => c.trim())
           .where((c) => c.isNotEmpty)
           .toSet()
           .toList(),
       _ownsHttpClient = httpClient == null,
       _httpClient = httpClient ?? HttpClient();

  /// Base HTTP origin (for example `http://127.0.0.1:8080`).
  final Uri baseUri;

  /// Server SSE subscription endpoint path.
  final String subscribePath;

  /// Reconciled `client_version` for platform `flutter`.
  final String clientVersion;

  /// Active route path watched by this subscription.
  String route;

  final List<String> _channels;

  /// Subscribed SSE channel names (`['development']` by default).
  List<String> get channels => List<String>.unmodifiable(_channels);

  /// Initial backoff delay before reconnecting after an unexpected disconnect.
  final Duration initialRetryDelay;

  /// Maximum backoff delay between reconnect attempts.
  final Duration maxRetryDelay;

  /// Window over which consecutive push-state payloads are coalesced before
  /// flushing (`Duration.zero` flushes immediately).
  final Duration coalesceWindow;

  /// Whether to automatically reconnect when the stream closes unexpectedly.
  final bool autoReconnect;

  /// Invoked when the server emits `event: connected`.
  final void Function(Map<String, Object?> payload)? onConnected;

  /// Invoked when the server emits `layout_update` or `resync_required`.
  final void Function(String? changedRoutePath)? onReloadNeeded;

  /// Invoked when the server pushes a state update JSON payload.
  final void Function(String jsonPayload)? onPushStateJson;

  /// Optional batch callback invoked once per [coalesceWindow] with buffered
  /// push-state payloads in FIFO order. Takes precedence over [onPushStateJson].
  final void Function(List<String> jsonPayloads)? onPushStateJsonBatch;

  /// Optional observer invoked for every decoded [SseEvent].
  final void Function(SseEvent event)? onEvent;

  /// Optional observer invoked when a stream request is rejected or fails.
  final void Function(String error)? onError;

  final bool _ownsHttpClient;
  final HttpClient _httpClient;

  StreamSubscription<SseEvent>? _subscription;
  HttpClientRequest? _activeRequest;
  Timer? _reconnectTimer;
  Timer? _pushFlushTimer;
  final List<String> _pendingPushPayloads = <String>[];
  String? _lastEventId;
  int _attemptCount = 0;
  bool _running = false;
  bool _disposed = false;

  /// Whether the SSE client is currently active.
  bool get isRunning => _running && !_disposed;

  /// Builds the full subscription [Uri] including `platform=flutter`,
  /// `client_version`, `route`, and `channels`.
  Uri buildSubscriptionUri() {
    final base = baseUri.resolve(subscribePath);
    final query = <String, String>{
      ...base.queryParameters,
      'platform': 'flutter',
      'client_version': clientVersion,
      'route': route,
      if (_channels.isNotEmpty) 'channels': _channels.join(','),
    };
    return base.replace(queryParameters: query);
  }

  /// Adds [nextChannels] to the active subscription set, connecting (or
  /// reconnecting) when the set changes.
  Future<void> subscribe(List<String> nextChannels) async {
    if (_disposed) {
      throw StateError(
        'SseClient is closed and cannot subscribe again; construct a new one.',
      );
    }
    var changed = false;
    for (final raw in nextChannels) {
      final ch = raw.trim();
      if (ch.isNotEmpty && !_channels.contains(ch)) {
        _channels.add(ch);
        changed = true;
      }
    }
    if (_channels.isEmpty) {
      return;
    }
    if (_running && !changed) {
      return;
    }
    _running = true;
    _attemptCount = 0;
    await _openStream();
  }

  /// Removes [dropChannels] from the active subscription set, disconnecting
  /// when no channels remain or reconnecting otherwise.
  Future<void> unsubscribe(List<String> dropChannels) async {
    if (_disposed || dropChannels.isEmpty) {
      return;
    }
    final drop = dropChannels
        .map((c) => c.trim())
        .where((c) => c.isNotEmpty)
        .toSet();
    final before = _channels.length;
    _channels.removeWhere(drop.contains);
    if (_channels.length == before) {
      return;
    }
    if (_channels.isEmpty) {
      await disconnect();
    } else if (_running) {
      _attemptCount = 0;
      await _openStream();
    }
  }

  /// Alias for [dispose], matching Android and iOS `SseClient.close()`.
  Future<void> close() => dispose();

  /// Starts the SSE subscription if not already running.
  Future<void> connect() async {
    if (_disposed || _running) {
      return;
    }
    _running = true;
    _attemptCount = 0;
    await _openStream();
  }

  Future<void> _openStream() async {
    if (!_running || _disposed) {
      return;
    }
    _reconnectTimer?.cancel();
    _reconnectTimer = null;
    await _subscription?.cancel();
    _subscription = null;

    try {
      final uri = buildSubscriptionUri();
      final req = await _httpClient.getUrl(uri);
      if (!_running || _disposed) {
        req.abort();
        return;
      }
      _activeRequest = req;
      req.headers
        ..set(HttpHeaders.acceptHeader, 'text/event-stream')
        ..set(HttpHeaders.cacheControlHeader, 'no-cache')
        ..set('X-Aether-Platform', 'flutter')
        ..set('X-Aether-Client-Version', clientVersion);
      if (_lastEventId != null && _lastEventId!.isNotEmpty) {
        req.headers.set('Last-Event-ID', _lastEventId!);
      }

      final resp = await req.close();
      _activeRequest = null;
      if (!_running || _disposed) {
        await resp.drain<void>();
        return;
      }
      if (resp.statusCode != HttpStatus.ok) {
        final code = resp.statusCode;
        await resp.drain<void>();
        if (_running && !_disposed) {
          onError?.call('SSE subscribe failed with HTTP $code');
          if (code != 400 && code != 401 && code != 403 && code != 404) {
            _scheduleReconnect();
          }
        }
        return;
      }

      _attemptCount = 0;
      _subscription = const SseParser()
          .bind(resp)
          .listen(
            _handleEvent,
            onError: (Object err) {
              if (_running && !_disposed) {
                onError?.call(err.toString());
              }
              _scheduleReconnect();
            },
            onDone: () {
              _scheduleReconnect();
            },
            cancelOnError: true,
          );
    } on Object catch (err) {
      _activeRequest = null;
      if (_running && !_disposed) {
        onError?.call(err.toString());
      }
      _scheduleReconnect();
    }
  }

  void _handleEvent(SseEvent event) {
    if (!_running || _disposed) {
      return;
    }
    if (event.id != null) {
      _lastEventId = event.id;
    }
    onEvent?.call(event);

    switch (event.event) {
      case 'connected':
        final decoded = _tryDecodeMap(event.data);
        if (decoded != null) {
          onConnected?.call(decoded);
        }
      case 'layout_update':
        final decoded = _tryDecodeMap(event.data);
        if (decoded != null && decoded['reload'] == false) {
          return;
        }
        final rawPath = decoded?['path'];
        final pathStr = rawPath is String && rawPath.isNotEmpty
            ? rawPath
            : null;
        if (pathStr == null ||
            _normalizeRoute(pathStr) == _normalizeRoute(route)) {
          _flushPendingPushPayloads();
          onReloadNeeded?.call(pathStr);
        }
      case 'resync_required':
      case 'reload':
        _flushPendingPushPayloads();
        onReloadNeeded?.call(null);
      case 'reconnect':
        final decoded = _tryDecodeMap(event.data);
        final retryMs = decoded?['retry_after_ms'];
        final customDelay = retryMs is num && retryMs >= 0
            ? Duration(milliseconds: retryMs.toInt())
            : initialRetryDelay;
        _scheduleReconnect(overrideDelay: customDelay);
      case 'message':
      case 'state':
      case 'state_delta':
      case 'state_update':
      case 'tree_patches':
      case 'layout_response':
      case 'push':
        if (event.data.trim().isNotEmpty) {
          _enqueuePushPayload(event.data);
        }
    }
  }

  void _enqueuePushPayload(String payload) {
    if (!_running || _disposed) {
      return;
    }
    if (onPushStateJsonBatch == null && onPushStateJson == null) {
      return;
    }
    _pendingPushPayloads.add(payload);
    if (coalesceWindow <= Duration.zero) {
      _flushPendingPushPayloads();
      return;
    }
    _pushFlushTimer ??= Timer(coalesceWindow, _flushPendingPushPayloads);
  }

  void _flushPendingPushPayloads() {
    _pushFlushTimer?.cancel();
    _pushFlushTimer = null;
    if (!_running || _disposed || _pendingPushPayloads.isEmpty) {
      _pendingPushPayloads.clear();
      return;
    }
    final batch = List<String>.of(_pendingPushPayloads);
    _pendingPushPayloads.clear();
    final batchHandler = onPushStateJsonBatch;
    if (batchHandler != null) {
      batchHandler(batch);
      return;
    }
    final singleHandler = onPushStateJson;
    if (singleHandler != null) {
      for (final item in batch) {
        if (!_running || _disposed) {
          break;
        }
        singleHandler(item);
      }
    }
  }

  void _scheduleReconnect({Duration? overrideDelay}) {
    if (!_running || _disposed || !autoReconnect) {
      return;
    }
    _reconnectTimer?.cancel();
    final Duration delay;
    if (overrideDelay != null) {
      delay = overrideDelay;
    } else {
      final multiplier = 1 << (_attemptCount < 6 ? _attemptCount : 6);
      final computedMs = initialRetryDelay.inMilliseconds * multiplier;
      final clampedMs = computedMs > maxRetryDelay.inMilliseconds
          ? maxRetryDelay.inMilliseconds
          : computedMs;
      delay = Duration(milliseconds: clampedMs);
      _attemptCount++;
    }
    _reconnectTimer = Timer(delay, () {
      if (_running && !_disposed) {
        unawaited(_openStream());
      }
    });
  }

  /// Stops the active SSE stream and cancels any pending reconnect timer.
  Future<void> disconnect() async {
    _running = false;
    _reconnectTimer?.cancel();
    _reconnectTimer = null;
    _pushFlushTimer?.cancel();
    _pushFlushTimer = null;
    _pendingPushPayloads.clear();
    try {
      _activeRequest?.abort();
    } on Object {
      // Ignore abort errors on already-closed requests.
    }
    _activeRequest = null;
    final sub = _subscription;
    _subscription = null;
    await sub?.cancel();
  }

  /// Permanently closes this client and its underlying [HttpClient] (if owned).
  Future<void> dispose() async {
    if (_disposed) {
      return;
    }
    _disposed = true;
    await disconnect();
    if (_ownsHttpClient) {
      _httpClient.close(force: true);
    }
  }

  static Map<String, Object?>? _tryDecodeMap(String raw) {
    if (raw.trim().isEmpty) {
      return null;
    }
    try {
      final decoded = jsonDecode(raw);
      if (decoded is Map<String, Object?>) {
        return decoded;
      }
    } on Object {
      // Ignore malformed JSON frames.
    }
    return null;
  }

  static String _normalizeRoute(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty || trimmed == '/') {
      return '/index';
    }
    return trimmed.startsWith('/') ? trimmed : '/$trimmed';
  }
}
