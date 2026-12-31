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

/// Reactive Dart wrapper around Rust's `Arc<StateStore>`, bridging lock-free
/// `Dart_PostCObject` frames from any native thread into per-key listeners and
/// synchronous same-frame reconciliation.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import '../ffi/core_bridge.dart';
import '../ffi/upb_ffi_utils.dart';
import '../protocol/client_protocol.dart';
import 'state_write_gate.dart';
import 'storage_adapter.dart';

/// Listener invoked whenever a single key in [StateStore] changes.
typedef StateKeyListener = void Function(String key, String? value);

/// Lightweight observable cell for a single state key without depending on
/// `dart:ui` so pure-Dart VM tests and Flutter widgets share one store class.
final class KeyCell {
  KeyCell(this._value);

  String? _value;
  final Set<void Function(String? value)> _listeners =
      <void Function(String? value)>{};

  /// Current scalar string representation of the key (`null` if absent).
  String? get value => _value;

  void addListener(void Function(String? value) listener) {
    _listeners.add(listener);
  }

  void removeListener(void Function(String? value) listener) {
    _listeners.remove(listener);
  }

  bool get hasListeners => _listeners.isNotEmpty;

  void _update(String? next) {
    if (_value == next) {
      return;
    }
    _value = next;
    for (final listener in _listeners.toList(growable: false)) {
      listener(next);
    }
  }

  void _setQuiet(String? next) {
    _value = next;
  }
}

final class _StoreFinalizerToken {
  _StoreFinalizerToken({
    required this.storePtr,
    required this.portSubToken,
    required this.receivePort,
  });

  int storePtr;
  int portSubToken;
  final ReceivePort receivePort;
}

/// Reactive Aether state store backed by Rust's `StateStore`.
final class StateStore {
  /// Creates a new `StateStore` and subscribes an isolate [ReceivePort] for
  /// async native notifications.
  ///
  /// When [storageAdapter] is supplied, persisted `storage.*` entries in
  /// [storageNamespace] are hydrated immediately and subsequent trusted
  /// `storage.*` writes or removals are flushed automatically (never
  /// persisting `sandbox.*` keys from untrusted routes).
  StateStore({
    bool isTrusted = true,
    StorageAdapter? storageAdapter,
    String storageNamespace = 'default',
  }) : _receivePort = ReceivePort('StateStore') {
    ensureAetherDartApiDlInitialized();
    final ptr = c_aether_state_store_new();
    if (ptr == 0) {
      _receivePort.close();
      throw StateError('c_aether_state_store_new returned null handle.');
    }
    _storePtr = ptr;
    c_aether_state_store_set_route_trusted(_storePtr, isTrusted ? 1 : 0);
    _portSubToken = c_aether_flutter_state_store_subscribe_port(
      _storePtr,
      _receivePort.sendPort.nativePort,
    );
    _portSubscription = _receivePort.listen(_onNativeFrame);
    _finalizerToken = _StoreFinalizerToken(
      storePtr: _storePtr,
      portSubToken: _portSubToken,
      receivePort: _receivePort,
    );
    _finalizer.attach(this, _finalizerToken, detach: this);
    if (storageAdapter != null) {
      attachStorageAdapter(storageAdapter, namespace: storageNamespace);
    }
  }

  static final Finalizer<_StoreFinalizerToken> _finalizer =
      Finalizer<_StoreFinalizerToken>((token) {
        if (token.storePtr != 0) {
          if (token.portSubToken != 0) {
            c_aether_flutter_state_store_unsubscribe_port(
              token.storePtr,
              token.portSubToken,
            );
          }
          c_aether_state_store_free(token.storePtr);
          token.storePtr = 0;
        }
        token.receivePort.close();
      });

  final ReceivePort _receivePort;
  late final StreamSubscription<dynamic> _portSubscription;
  late final _StoreFinalizerToken _finalizerToken;
  int _storePtr = 0;
  int _portSubToken = 0;
  bool _disposed = false;

  final Map<String, KeyCell> _cells = <String, KeyCell>{};
  final Set<StateKeyListener> _keyListeners = <StateKeyListener>{};
  final Map<String, String?> _lastDeliveredValues = <String, String?>{};
  StorageAdapter? _storageAdapter;
  String _storageNamespace = 'default';
  bool _hydratingStorage = false;
  final Set<String> _hydratedStorageKeys = <String>{};

  /// Active persistent storage adapter for `storage.*` keys, if attached.
  StorageAdapter? get storageAdapter => _storageAdapter;

  /// Active persistent `storage.*` namespace (`'default'` or `'account:<id>'`).
  String get storageNamespace => _storageNamespace;

  /// Attaches (or detaches when `null`) a persistent [StorageAdapter] for
  /// trusted `storage.*` keys under [namespace].
  void attachStorageAdapter(
    StorageAdapter? adapter, {
    String namespace = 'default',
    bool hydrate = true,
  }) {
    _checkAlive();
    _storageAdapter = adapter;
    _storageNamespace = namespace.isEmpty ? 'default' : namespace;
    if (hydrate && adapter != null) {
      _hydrateStorageNamespace();
    }
  }

  /// Switches the active persistent `storage.*` [namespace] (for example from
  /// `'default'` to `'account:<id>'` on sign-in or back to `'default'` on
  /// sign-out), clearing in-memory keys from the previous namespace without
  /// deleting them from disk and hydrating the new namespace's entries.
  void switchStorageNamespace(String namespace) {
    _checkAlive();
    final nextNs = namespace.isEmpty ? 'default' : namespace;
    if (_storageNamespace == nextNs) {
      return;
    }
    final previousKeys = List<String>.of(_hydratedStorageKeys, growable: false);
    _hydratedStorageKeys.clear();
    _storageNamespace = nextNs;
    _hydratingStorage = true;
    try {
      for (final key in previousKeys) {
        withUtf8Bytes(key, (kp, kl) {
          c_aether_state_store_remove(_storePtr, kp, kl);
        });
        _deliverAuthoritativeKey(key);
      }
    } finally {
      _hydratingStorage = false;
    }
    _drainChangedKeys();
    if (_storageAdapter != null) {
      _hydrateStorageNamespace();
    }
  }

  void _hydrateStorageNamespace() {
    final adapter = _storageAdapter;
    if (adapter == null || _disposed || _storePtr == 0) {
      return;
    }
    final persisted = adapter.readAll(namespace: _storageNamespace);
    if (persisted.isEmpty) {
      return;
    }
    final prevHydrating = _hydratingStorage;
    _hydratingStorage = true;
    try {
      for (final entry in persisted.entries) {
        final key = entry.key;
        final val = entry.value;
        if (!key.startsWith('storage.')) {
          continue;
        }
        _hydratedStorageKeys.add(key);
        final trimmed = val.trim();
        var setAsJson = false;
        if ((trimmed.startsWith('{') && trimmed.endsWith('}')) ||
            (trimmed.startsWith('[') && trimmed.endsWith(']'))) {
          final ok = withUtf8Bytes(
            key,
            (kp, kl) => withUtf8Bytes(
              trimmed,
              (jp, jl) =>
                  c_aether_state_store_set_json(_storePtr, kp, kl, jp, jl),
            ),
          );
          setAsJson = ok != 0;
        }
        if (!setAsJson) {
          withUtf8Bytes(key, (kp, kl) {
            withUtf8Bytes(val, (vp, vl) {
              c_aether_state_store_set(_storePtr, kp, kl, vp, vl);
            });
          });
        }
        if (setAsJson) {
          _forceNotifyKey(key);
        } else {
          _deliverAuthoritativeKey(key);
        }
      }
      _drainChangedKeys();
    } finally {
      _hydratingStorage = prevHydrating;
    }
  }

  void _persistStorageKeyIfApplicable(String key, String? scalarValue) {
    final adapter = _storageAdapter;
    if (_hydratingStorage || adapter == null || !key.startsWith('storage.')) {
      return;
    }
    if (scalarValue == null) {
      _hydratedStorageKeys.remove(key);
      adapter.remove(key, namespace: _storageNamespace);
      return;
    }
    _hydratedStorageKeys.add(key);
    final jsonVal = getJsonString(key);
    if (jsonVal != null) {
      final trimmed = jsonVal.trim();
      if ((trimmed.startsWith('{') && trimmed.endsWith('}')) ||
          (trimmed.startsWith('[') && trimmed.endsWith(']'))) {
        adapter.write(key, trimmed, namespace: _storageNamespace);
        return;
      }
    }
    adapter.write(key, scalarValue, namespace: _storageNamespace);
  }

  /// Raw native `Arc<StateStore>` pointer (`0` after [dispose]).
  int get nativePtr => _storePtr;

  /// Whether this store has been disposed.
  bool get isDisposed => _disposed;

  /// Whether the active route bound to this store is trusted.
  bool get isRouteTrusted =>
      !_disposed && c_aether_state_store_is_route_trusted(_storePtr) != 0;

  set isRouteTrusted(bool trusted) {
    _checkAlive();
    c_aether_state_store_set_route_trusted(_storePtr, trusted ? 1 : 0);
  }

  void _checkAlive() {
    if (_disposed || _storePtr == 0) {
      throw StateError('StateStore has already been disposed.');
    }
  }

  /// Registers a global key-change listener invoked synchronously on local
  /// writes and asynchronously when native threads mutate state.
  void addKeyListener(StateKeyListener listener) {
    _keyListeners.add(listener);
  }

  /// Removes a previously registered [listener].
  void removeKeyListener(StateKeyListener listener) {
    _keyListeners.remove(listener);
  }

  /// Returns a shared [KeyCell] tracking [key].
  KeyCell cellForKey(String key) =>
      _cells.putIfAbsent(key, () => KeyCell(getString(key)));

  /// Reads the scalar string representation of [key], or `null` if unset.
  String? getString(String key) {
    if (_disposed || _storePtr == 0) {
      return null;
    }
    return withUtf8Bytes(
      key,
      (kp, kl) => cBridgeReadOptionalString(
        (ob, bc) => c_aether_state_store_get(_storePtr, kp, kl, ob, bc),
        c_aether_read_result_bytes,
      ),
    );
  }

  /// Reads [key] as canonical JSON text (`null` when unset, JSON literal for
  /// strings/numbers/booleans/lists/structs).
  String? getJsonString(String key) {
    if (_disposed || _storePtr == 0) {
      return null;
    }
    return withUtf8Bytes(
      key,
      (kp, kl) => cBridgeReadOptionalString(
        (ob, bc) => c_aether_state_store_get_json(_storePtr, kp, kl, ob, bc),
        c_aether_read_result_bytes,
      ),
    );
  }

  /// Reads [key] decoded as a Dart JSON value (`Map`, `List`, `String`, `num`,
  /// `bool`, or `null`).
  Object? getJson(String key) {
    final raw = getJsonString(key);
    if (raw == null || raw.isEmpty) {
      return null;
    }
    return jsonDecode(raw);
  }

  /// Writes a scalar string [value] to [key] directly (trusted host write).
  void setString(String key, String value) {
    _checkAlive();
    withUtf8Bytes(key, (kp, kl) {
      withUtf8Bytes(value, (vp, vl) {
        c_aether_state_store_set(_storePtr, kp, kl, vp, vl);
      });
    });
    _deliverAuthoritativeKey(key);
    _drainChangedKeys();
  }

  /// Appends [chunk] onto [key] in place inside the native store (trusted host
  /// write). Empty chunks and read-only keys are no-ops.
  void appendString(String key, String chunk) {
    _checkAlive();
    if (chunk.isEmpty) {
      return;
    }
    withUtf8Bytes(key, (kp, kl) {
      withUtf8Bytes(chunk, (cp, cl) {
        c_aether_state_store_append_state_string(_storePtr, kp, kl, cp, cl);
      });
    });
    _deliverAuthoritativeKey(key);
    _drainChangedKeys();
  }

  /// Writes a scalar string [value] to [key] in the native store and records it
  /// as already delivered so async `ReceivePort` echoes do not re-fire
  /// synchronous key listeners (safe during widget `build` / `LayoutBuilder`).
  void setStringQuiet(String key, String value) {
    if (_disposed || _storePtr == 0) {
      return;
    }
    withUtf8Bytes(key, (kp, kl) {
      withUtf8Bytes(value, (vp, vl) {
        c_aether_state_store_set(_storePtr, kp, kl, vp, vl);
      });
    });
    _lastDeliveredValues[key] = value;
    _cells[key]?._setQuiet(value);
    _persistStorageKeyIfApplicable(key, value);
  }

  /// Writes a structured JSON-encodable [value] (`Map`, `List`, `num`, `bool`,
  /// `String`, or `null`) to [key] using `aether_literal_json`.
  bool setJson(String key, Object? value) {
    _checkAlive();
    final encoded = jsonEncode(value);
    final ok = withUtf8Bytes(
      key,
      (kp, kl) => withUtf8Bytes(
        encoded,
        (jp, jl) => c_aether_state_store_set_json(_storePtr, kp, kl, jp, jl),
      ),
    );
    if (ok != 0) {
      _forceNotifyKey(key);
      _drainChangedKeys();
      return true;
    }
    return false;
  }

  /// Writes [value] through the route trust gate (`c_aether_state_store_write_gated`),
  /// returning the effective key written (e.g. `sandbox.<key>`) or `null` if
  /// blocked.
  String? writeGated({
    required String key,
    required String value,
    required StateWriteSource source,
    bool? isTrusted,
  }) {
    _checkAlive();
    final trusted = isTrusted ?? isRouteTrusted;
    final effectiveKey = withUtf8Bytes(
      key,
      (kp, kl) => withUtf8Bytes(
        value,
        (vp, vl) => cBridgeReadOptionalString(
          (ob, bc) => c_aether_state_store_write_gated(
            _storePtr,
            kp,
            kl,
            vp,
            vl,
            source.wireValue,
            trusted ? 1 : 0,
            ob,
            bc,
          ),
          c_aether_read_result_bytes,
        ),
      ),
    );
    if (effectiveKey != null && effectiveKey.isNotEmpty) {
      _deliverAuthoritativeKey(effectiveKey);
    }
    _drainChangedKeys();
    return effectiveKey;
  }

  /// Removes [key] from the store.
  void remove(String key) {
    _checkAlive();
    withUtf8Bytes(key, (kp, kl) {
      c_aether_state_store_remove(_storePtr, kp, kl);
    });
    _deliverAuthoritativeKey(key);
    _drainChangedKeys();
  }

  /// Holds an event for the screen's script; see
  /// `RuntimeController.emitHostEvent`, which also wakes it.
  bool holdHostEvent(String type, String payloadJson) {
    _checkAlive();
    return withUtf8Bytes(
          type,
          (tp, tl) => withUtf8Bytes(
            payloadJson,
            (pp, pl) =>
                c_aether_state_store_emit_host_event(_storePtr, tp, tl, pp, pl),
          ),
        ) !=
        0;
  }

  /// Refuses host events for good: this store shows another origin's app.
  void refuseHostEvents() {
    _checkAlive();
    c_aether_state_store_refuse_host_events(_storePtr);
  }

  /// Coalesces multiple mutations between [beginBatch] and [commitBatch].
  void beginBatch() {
    _checkAlive();
    c_aether_state_store_begin_batch(_storePtr);
  }

  /// Commits a batch started by [beginBatch].
  void commitBatch() {
    _checkAlive();
    c_aether_state_store_commit_batch(_storePtr);
    _drainChangedKeys();
  }

  /// Returns whether outbound network URL [url] is permitted by this guest
  /// store's `connectDomains` policy (always `true` when this store is not an
  /// `<McpApp>` guest store).
  bool mcpAppIsConnectAllowed(String url) {
    if (_disposed || _storePtr == 0 || url.isEmpty) {
      return false;
    }
    return withUtf8Bytes(
          url,
          (ptr, len) => c_aether_state_store_mcp_app_is_connect_allowed(
            _storePtr,
            ptr,
            len,
          ),
        ) !=
        0;
  }

  /// Drains queued `Aether.mcpApp.*` JSON-RPC requests (`i32 n, n x {cb, msg}`)
  /// from this guest store's outbox.
  Uint8List mcpAppDrainGuestRequests() {
    if (_disposed || _storePtr == 0) {
      return Uint8List(0);
    }
    return cBridgeReadBytes(
      (ob, bc) =>
          c_aether_state_store_mcp_app_drain_guest_requests(_storePtr, ob, bc),
      c_aether_read_result_bytes,
    );
  }

  /// Runs [action] inside a [beginBatch] / [commitBatch] scope.
  Future<T> runInBatch<T>(Future<T> Function() action) async {
    beginBatch();
    try {
      return await action();
    } finally {
      if (!_disposed && _storePtr != 0) {
        commitBatch();
      }
    }
  }

  /// Applies serialized `StateDelta` protobuf [bytes] under [source] and
  /// [isTrusted].
  bool applyDeltaBytes(
    Uint8List bytes, {
    StateWriteSource source = StateWriteSource.layoutCommand,
    bool? isTrusted,
  }) {
    _checkAlive();
    final trusted = isTrusted ?? isRouteTrusted;
    final ok = withNativeBytes(
      bytes,
      (ptr, len) => c_aether_state_store_apply_delta_bytes(
        _storePtr,
        ptr,
        len,
        source.wireValue,
        trusted ? 1 : 0,
      ),
    );
    _refreshTrackedCells();
    return ok != 0;
  }

  /// Applies a JSON WebSocket/SSE push frame (`{"dynamic_state": ...}`).
  bool applyPushJson(String jsonText, {bool? isTrusted}) {
    _checkAlive();
    final trusted = isTrusted ?? isRouteTrusted;
    final ok = withUtf8Bytes(
      jsonText,
      (ptr, len) => c_aether_state_store_apply_push_json(
        _storePtr,
        ptr,
        len,
        trusted ? 1 : 0,
      ),
    );
    _refreshTrackedCells();
    return ok != 0;
  }

  /// Applies a batch of JSON SSE push frames in FIFO order, coalescing
  /// consecutive `replace` / `append_text` operations per key inside one Rust
  /// transaction.
  bool applyPushJsonBatch(List<String> payloads, {bool? isTrusted}) {
    _checkAlive();
    if (payloads.isEmpty) {
      return true;
    }
    if (payloads.length == 1) {
      return applyPushJson(payloads[0], isTrusted: isTrusted);
    }
    final encoded = <List<int>>[];
    var totalLen = 0;
    for (final text in payloads) {
      final bytes = utf8.encode(text);
      RangeError.checkValueInInterval(bytes.length, 0, 0xFFFFFFFF, 'payload');
      encoded.add(bytes);
      totalLen += 4 + bytes.length;
    }
    final framed = Uint8List(totalLen);
    final header = ByteData.sublistView(framed);
    var offset = 0;
    for (final bytes in encoded) {
      header.setUint32(offset, bytes.length, Endian.little);
      offset += 4;
      framed.setRange(offset, offset + bytes.length, bytes);
      offset += bytes.length;
    }
    final trusted = isTrusted ?? isRouteTrusted;
    final ok = withNativeBytes(
      framed,
      (ptr, len) => c_aether_state_store_apply_push_json_batch(
        _storePtr,
        ptr,
        len,
        trusted ? 1 : 0,
      ),
    );
    _refreshTrackedCells();
    return ok != 0;
  }

  /// Applies a top-level JSON state object (`{"unread_count": 5, "news_feed": [...]}`)
  /// via Rust's `json_response_state_delta` and notifies listeners for all
  /// top-level keys.
  bool applyJsonStateObject(String jsonText, {bool? isTrusted}) {
    _checkAlive();
    final trusted = isTrusted ?? isRouteTrusted;
    final ok = withUtf8Bytes(
      jsonText,
      (ptr, len) => c_aether_state_store_apply_json_state_delta(
        _storePtr,
        ptr,
        len,
        trusted ? 1 : 0,
      ),
    );
    _refreshTrackedCells();
    if (ok != 0) {
      try {
        final decoded = jsonDecode(jsonText);
        if (decoded is Map) {
          for (final k in decoded.keys) {
            if (k is String && k.isNotEmpty) {
              _forceNotifyKey(k);
            }
          }
        }
      } on Object {
        // Native delta already applied.
      }
      return true;
    }
    return false;
  }

  /// Registers a declarative `Resource` specification (`append_key` and
  /// `cursor_key`) for subsequent [applyResourceResponse] calls.
  void registerResource({
    required String id,
    String appendKey = '',
    String cursorKey = '',
  }) {
    _checkAlive();
    withUtf8Bytes(id, (ip, il) {
      withUtf8Bytes(appendKey, (ap, al) {
        withUtf8Bytes(cursorKey, (cp, cl) {
          c_aether_state_store_register_resource(
            _storePtr,
            ip,
            il,
            ap,
            al,
            cp,
            cl,
          );
        });
      });
    });
  }

  /// Returns the sorted IDs of declarative `UIScreen.resources` on the mounted
  /// screen that are enabled and resolve to a non-empty fetch URL on mount.
  List<String> registeredResourceIdsToFetchOnMount() {
    if (_disposed || _storePtr == 0) {
      return const <String>[];
    }
    final cursorBytes = cBridgeReadBytes(
      (ob, bc) =>
          c_aether_state_store_registered_resource_ids_to_fetch_on_mount(
            _storePtr,
            ob,
            bc,
          ),
      c_aether_read_result_bytes,
    );
    if (cursorBytes.isEmpty) {
      return const <String>[];
    }
    return UpbBinaryCursor(cursorBytes).readStringList();
  }

  /// Resolves the effective fetch URL of a registered `UIScreen.resources`
  /// entry (`null` when unknown, disabled, or empty).
  String? resolveRegisteredResourceUrl(String resourceId) {
    if (_disposed || _storePtr == 0 || resourceId.isEmpty) {
      return null;
    }
    return withUtf8Bytes(
      resourceId,
      (ip, il) => cBridgeReadOptionalString(
        (ob, bc) => c_aether_state_store_resolve_registered_resource_url(
          _storePtr,
          ip,
          il,
          ob,
          bc,
        ),
        c_aether_read_result_bytes,
      ),
    );
  }

  /// Evaluates registered resources depending on [changedKeys] and returns the
  /// sorted IDs whose effective enabled URL changed to a non-empty URL.
  List<String> resourcesToRefetchForChangedKeys(List<String> changedKeys) {
    if (_disposed || _storePtr == 0 || changedKeys.isEmpty) {
      return const <String>[];
    }
    final keysNul = changedKeys.where((k) => k.isNotEmpty).join('\x00');
    if (keysNul.isEmpty) {
      return const <String>[];
    }
    final cursorBytes = withUtf8Bytes(
      keysNul,
      (kp, kl) => cBridgeReadBytes(
        (ob, bc) => c_aether_state_store_resources_to_refetch_for_changed_keys(
          _storePtr,
          kp,
          kl,
          ob,
          bc,
        ),
        c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes.isEmpty) {
      return const <String>[];
    }
    return UpbBinaryCursor(cursorBytes).readStringList();
  }

  /// Returns the sorted IDs of registered `UIScreen.resources` matching the
  /// invalidation glob [pattern].
  List<String> matchedRegisteredResourceIds(String pattern) {
    if (_disposed || _storePtr == 0 || pattern.isEmpty) {
      return const <String>[];
    }
    final cursorBytes = withUtf8Bytes(
      pattern,
      (pp, pl) => cBridgeReadBytes(
        (ob, bc) => c_aether_state_store_matched_registered_resource_ids(
          _storePtr,
          pp,
          pl,
          ob,
          bc,
        ),
        c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes.isEmpty) {
      return const <String>[];
    }
    return UpbBinaryCursor(cursorBytes).readStringList();
  }

  /// Marks a registered resource as in-flight (`isLoading: true`) or no longer
  /// in-flight (`isLoading: false`), synchronizing `ResourceSpec.loading_key`.
  void setResourceLoading(String resourceId, {required bool isLoading}) {
    if (_disposed || _storePtr == 0 || resourceId.isEmpty) {
      return;
    }
    withUtf8Bytes(resourceId, (ip, il) {
      c_aether_state_store_set_resource_loading(
        _storePtr,
        ip,
        il,
        isLoading ? 1 : 0,
      );
    });
    _refreshTrackedCells();
    _deliverAuthoritativeKey('resource.$resourceId.status');
    _deliverAuthoritativeKey('resource.$resourceId.error');
  }

  /// Marks a registered resource as failed with [errorMessage], synchronizing
  /// `ResourceSpec.loading_key` and `ResourceSpec.error_key`.
  void setResourceError(String resourceId, String errorMessage) {
    if (_disposed || _storePtr == 0 || resourceId.isEmpty) {
      return;
    }
    withUtf8Bytes(resourceId, (ip, il) {
      withUtf8Bytes(errorMessage, (ep, el) {
        c_aether_state_store_set_resource_error(_storePtr, ip, il, ep, el);
      });
    });
    _refreshTrackedCells();
    _deliverAuthoritativeKey('resource.$resourceId.status');
    _deliverAuthoritativeKey('resource.$resourceId.error');
  }

  /// Evaluates and applies a serialized `PatchEntitiesParams` batch
  /// (`COMMAND_TYPE_PATCH_ENTITIES`), returning the number of patches applied
  /// (`0` when refused, e.g. on an untrusted route, or invalid).
  int applyEntityPatches(Uint8List paramsBytes, {bool? isTrusted}) {
    if (_disposed || _storePtr == 0 || paramsBytes.isEmpty) {
      return 0;
    }
    final trusted = isTrusted ?? isRouteTrusted;
    final applied = withNativeBytes(
      paramsBytes,
      (ptr, len) => c_aether_state_store_apply_entity_patches(
        _storePtr,
        ptr,
        len,
        trusted ? 1 : 0,
      ),
    );
    _refreshTrackedCells();
    return applied;
  }

  /// Restores the entity fields that optimistic patches tagged [rollbackId]
  /// overwrote, on every entity set and binding (`true` when a frame existed).
  bool rollbackEntityMutation(String rollbackId) {
    if (_disposed || _storePtr == 0 || rollbackId.isEmpty) {
      return false;
    }
    final ok = withUtf8Bytes(
      rollbackId,
      (ip, il) =>
          c_aether_state_store_rollback_entity_mutation(_storePtr, ip, il),
    );
    _refreshTrackedCells();
    return ok != 0;
  }

  /// Discards the rollback frame of optimistic patches tagged [rollbackId]
  /// once the server confirmed them (`true` when a frame existed), so a later
  /// save reusing the id snapshots the confirmed values.
  bool commitEntityMutation(String rollbackId) {
    if (_disposed || _storePtr == 0 || rollbackId.isEmpty) {
      return false;
    }
    return withUtf8Bytes(
          rollbackId,
          (ip, il) =>
              c_aether_state_store_commit_entity_mutation(_storePtr, ip, il),
        ) !=
        0;
  }

  /// Renames the pending optimistic entity mutation frame [fromId] to [toId]
  /// (`StateStore::rename_entity_mutation`, offline queue `STATE_SEMANTICS.md` §6a).
  bool renameEntityMutation(String fromId, String toId) {
    if (_disposed || _storePtr == 0 || fromId.isEmpty || toId.isEmpty) {
      return false;
    }
    return withUtf8Bytes(
          fromId,
          (fp, fl) => withUtf8Bytes(
            toId,
            (tp, tl) => c_aether_state_store_rename_entity_mutation(
              _storePtr,
              fp,
              fl,
              tp,
              tl,
            ),
          ),
        ) !=
        0;
  }

  /// Applies a JSON auth snapshot (`{status, account, accounts}`) according to
  /// `STATE_SEMANTICS.md` §22, returning `true` when the active signed-in
  /// account changed (resetting `session.*`, `resource.*`, entity arena, and
  /// re-keying `storage.*` to `'account:<id>'` or `'default'`).
  bool applyAuthSnapshotJson(String snapshotJson, {int layoutCachePtr = 0}) {
    _checkAlive();
    final prevHydrating = _hydratingStorage;
    _hydratingStorage = true;
    var accountChanged = false;
    try {
      accountChanged =
          withUtf8Bytes(
            snapshotJson,
            (jp, jl) => c_aether_state_store_apply_auth_snapshot_json(
              _storePtr,
              jp,
              jl,
              layoutCachePtr,
            ),
          ) !=
          0;
      if (accountChanged) {
        _drainChangedKeys();
        final status = getString('sys.auth.status') ?? 'unknown';
        final accountObj = getJson('sys.auth.account');
        final accountId = (status == 'signed_in' && accountObj is Map)
            ? (accountObj['id'] as String? ?? '').trim()
            : '';
        final nextNs = accountId.isNotEmpty ? 'account:$accountId' : 'default';
        _hydratedStorageKeys.clear();
        _storageNamespace = nextNs;
        if (_storageAdapter != null) {
          _hydrateStorageNamespace();
        }
      }
      _drainChangedKeys();
    } finally {
      _hydratingStorage = prevHydrating;
    }
    _refreshTrackedCells();
    _forceNotifyKey('sys.auth');
    _forceNotifyKey('sys.auth.account');
    _forceNotifyKey('sys.auth.accounts');
    _deliverAuthoritativeKey('sys.auth.status');
    return accountChanged;
  }

  /// Marks `sys.auth.status = 'signed_out'` and `sys.auth.account = null`
  /// after an unrecovered 401 refresh failure (`STATE_SEMANTICS.md` §22 rule 3).
  void markAuthSignedOut() {
    _checkAlive();
    c_aether_state_store_mark_auth_signed_out(_storePtr);
    _refreshTrackedCells();
    _forceNotifyKey('sys.auth');
    _forceNotifyKey('sys.auth.account');
    _deliverAuthoritativeKey('sys.auth.status');
  }

  /// Publishes read-only `sys.notifications.permission` (`'default'` |
  /// `'granted'` | `'denied'` | `'provisional'`) and
  /// `sys.notifications.registered` (`STATE_SEMANTICS.md` §25).
  void publishNotificationsState({
    required String permission,
    required bool registered,
  }) {
    _checkAlive();
    withUtf8Bytes(permission, (pp, pl) {
      c_aether_state_store_publish_notifications_state(
        _storePtr,
        pp,
        pl,
        registered ? 1 : 0,
      );
    });
    _refreshTrackedCells();
    _forceNotifyKey('sys.notifications');
    _deliverAuthoritativeKey('sys.notifications.permission');
    _deliverAuthoritativeKey('sys.notifications.registered');
  }

  /// Clears the bounded notification tap deduplication ring on this store
  /// (`StateStore::reset_notification_tap_history`).
  void resetNotificationTapHistory() {
    if (_disposed || _storePtr == 0) {
      return;
    }
    c_aether_state_store_reset_notification_tap_history(_storePtr);
  }

  /// Evaluates a push notification tap against [allowedRoutes] and returns the
  /// 8 `NotificationTapOutcome` fields (`[decision, id, route, fullRoute,
  /// paramsJson, channel, title, body]`).
  List<String> evaluateNotificationTap({
    required String payloadJson,
    required List<String> allowedRoutes,
    required bool coldStart,
  }) {
    if (_disposed || _storePtr == 0) {
      return const <String>[];
    }
    final routesNul = allowedRoutes.where((r) => r.isNotEmpty).join('\x00');
    final cursorBytes = withUtf8Bytes(
      payloadJson,
      (pp, pl) => withUtf8Bytes(
        routesNul,
        (rp, rl) => cBridgeReadBytes(
          (ob, bc) => c_aether_state_store_evaluate_notification_tap(
            _storePtr,
            pp,
            pl,
            rp,
            rl,
            coldStart ? 1 : 0,
            ob,
            bc,
          ),
          c_aether_read_result_bytes,
        ),
      ),
    );
    if (cursorBytes.isEmpty) {
      return const <String>[];
    }
    return UpbBinaryCursor(cursorBytes).readStringList();
  }

  /// `ResourceSpec.stale_time_ms` of the registered resource [resourceId]
  /// (`0` when unknown or unset: always revalidate).
  int resourceStaleTimeMs(String resourceId) {
    if (_disposed || _storePtr == 0 || resourceId.isEmpty) {
      return 0;
    }
    return withUtf8Bytes(
      resourceId,
      (ip, il) =>
          c_aether_state_store_resource_stale_time_ms(_storePtr, ip, il),
    );
  }

  /// Hydrates a registered entity-set resource from `GLOBAL_ENTITY_ARENA` when
  /// the arena already holds the set (`true` when hydrated, `false` when the
  /// caller should fetch).
  bool hydrateEntitySetFromArena(String resourceId) {
    if (_disposed || _storePtr == 0 || resourceId.isEmpty) {
      return false;
    }
    final ok = withUtf8Bytes(
      resourceId,
      (ip, il) =>
          c_aether_state_store_hydrate_entity_set_from_arena(_storePtr, ip, il),
    );
    if (ok != 0) {
      _refreshTrackedCells();
      _forceNotifyKey(resourceId);
      _forceNotifyKey('entity_sets.$resourceId');
      _deliverAuthoritativeKey('resource.$resourceId.status');
      _deliverAuthoritativeKey('resource.$resourceId.error');
      return true;
    }
    return false;
  }

  /// Applies an HTTP `Resource` response (`application/json` or
  /// `application/x-protobuf`), returning `1` when applied and cacheable, `0`
  /// when applied and non-cacheable (e.g. `append_key`), or `-1` on error.
  int applyResourceResponseRaw({
    required String id,
    String? contentType,
    required Uint8List body,
    bool? isTrusted,
  }) {
    _checkAlive();
    final trusted = isTrusted ?? isRouteTrusted;
    final rc = withUtf8Bytes(
      id,
      (ip, il) => withOptionalUtf8Bytes(
        contentType,
        (cp, cl) => withNativeBytes(
          body,
          (bp, bl) => c_aether_state_store_apply_resource_response(
            _storePtr,
            ip,
            il,
            cp,
            cl,
            bp,
            bl,
            trusted ? 1 : 0,
          ),
        ),
      ),
    );
    _refreshTrackedCells();
    if (rc >= 0) {
      _forceNotifyKey(id);
      _forceNotifyKey('entity_sets.$id');
      _deliverAuthoritativeKey('resource.$id.status');
      _deliverAuthoritativeKey('resource.$id.error');
    }
    return rc;
  }

  /// Applies an HTTP `Resource` response (`application/json` or
  /// `application/x-protobuf`), returning `true` when applied (`>= 0`).
  bool applyResourceResponse({
    required String id,
    String? contentType,
    required Uint8List body,
    bool? isTrusted,
  }) =>
      applyResourceResponseRaw(
        id: id,
        contentType: contentType,
        body: body,
        isTrusted: isTrusted,
      ) >=
      0;

  /// Applies an HTTP `SERVER_ACTION` response body (`application/json` or
  /// `application/x-protobuf`).
  bool applyServerActionResponse({
    String? contentType,
    required Uint8List body,
    String targetStateKey = '',
    String targetBinding = '',
    bool? isTrusted,
  }) {
    _checkAlive();
    final trusted = isTrusted ?? isRouteTrusted;
    final ok = withOptionalUtf8Bytes(
      contentType,
      (cp, cl) => withNativeBytes(
        body,
        (bp, bl) => withUtf8Bytes(
          targetStateKey,
          (kp, kl) => withUtf8Bytes(
            targetBinding,
            (tp, tl) => c_aether_state_store_apply_server_action_response(
              _storePtr,
              cp,
              cl,
              bp,
              bl,
              kp,
              kl,
              tp,
              tl,
              trusted ? 1 : 0,
            ),
          ),
        ),
      ),
    );
    _refreshTrackedCells();
    return ok != 0;
  }

  /// Purges `sandbox.*` keys recorded for untrusted routes on this store.
  void purgeSandbox() {
    _checkAlive();
    c_aether_state_store_purge_sandbox(_storePtr);
    _refreshTrackedCells();
  }

  /// Clears transient route-scoped state while preserving `session.*`,
  /// `storage.*`, and `sys.*` namespaces, returning the cleared keys.
  List<String> resetRoute() {
    _checkAlive();
    final cursorBytes = cBridgeReadBytes(
      (ob, bc) => c_aether_state_store_reset_route(_storePtr, ob, bc),
      c_aether_read_result_bytes,
    );
    if (cursorBytes.isEmpty) {
      return const <String>[];
    }
    final cleared = UpbBinaryCursor(cursorBytes).readStringList();
    for (final k in cleared) {
      _deliverAuthoritativeKey(k);
    }
    return cleared;
  }

  void _onNativeFrame(dynamic raw) {
    if (_disposed || _storePtr == 0 || raw is! Uint8List || raw.length < 4) {
      return;
    }
    final bd = ByteData.sublistView(raw, 0, 4);
    final keyLen = bd.getUint32(0, Endian.little);
    if (4 + keyLen > raw.length) {
      return;
    }
    final key = utf8.decode(
      Uint8List.sublistView(raw, 4, 4 + keyLen),
      allowMalformed: true,
    );
    _deliverAuthoritativeKey(key);
    _drainChangedKeys();
  }

  /// Delivers the writes the core made through another C ABI call (an agent
  /// tool's `bound_state_key`s, `c_aether_viewport_agent_tool_prepare_invocation`)
  /// to listeners now.
  void drainNativeChanges() => _drainChangedKeys();

  /// The keys the core has changed since the last drain, without telling any
  /// listener, for a caller inside a build. The next drain delivers them.
  List<String> peekNativeChanges() {
    if (_disposed || _storePtr == 0) {
      return const <String>[];
    }
    final held = _peekedChanges;
    final fresh = _pollChangedKeys();
    if (held != null && fresh != null) {
      _peekedChanges = (
        keys: <String>{...held.keys, ...fresh.keys}.toList(),
        structured: held.structured.union(fresh.structured),
      );
    } else {
      _peekedChanges = held ?? fresh;
    }
    return _peekedChanges?.keys ?? const <String>[];
  }

  ({List<String> keys, Set<String> structured})? _peekedChanges;

  ({List<String> keys, Set<String> structured})? _pollChangedKeys() {
    final cursorBytes = cBridgeReadBytes(
      (ob, bc) => c_aether_state_store_poll_changed_keys(_storePtr, ob, bc),
      c_aether_read_result_bytes,
    );
    if (cursorBytes.isEmpty) {
      return null;
    }
    final cursor = UpbBinaryCursor(cursorBytes);
    final keys = cursor.readStringList();
    // Entity sets and other structured values are republished under a
    // fresh version token whose string form may equal the last delivered
    // one, so the core's word that they changed is taken as is.
    return (keys: keys, structured: cursor.readStringList().toSet());
  }

  bool _draining = false;

  /// Drains the core's committed change queue and delivers every changed key,
  /// so writes the core makes on its own (server responses, entity patches,
  /// resource bookkeeping, derived state) reach listeners in the same frame,
  /// and the queue never grows unbounded.
  void _drainChangedKeys() {
    if (_disposed || _storePtr == 0 || _draining) {
      return;
    }
    _draining = true;
    try {
      // Listeners may write more state; pick those changes up too.
      for (var pass = 0; pass < 8; pass++) {
        final changes = _peekedChanges ?? _pollChangedKeys();
        _peekedChanges = null;
        if (changes == null) {
          break;
        }
        for (final key in changes.keys) {
          if (changes.structured.contains(key)) {
            _forceNotifyKey(key);
          } else {
            _deliverAuthoritativeKey(key);
          }
        }
      }
    } finally {
      _draining = false;
    }
  }

  void _refreshTrackedCells() {
    if (_disposed || _storePtr == 0) {
      return;
    }
    _drainChangedKeys();
    final trackedKeys = <String>{..._cells.keys, ..._lastDeliveredValues.keys};
    for (final key in trackedKeys) {
      _deliverAuthoritativeKey(key);
    }
  }

  /// Unconditionally notifies listeners for structured or entity-set keys
  /// whose scalar string representation may not reflect inner field changes.
  void _forceNotifyKey(String key) {
    if (_disposed || _storePtr == 0) {
      return;
    }
    final latest = getString(key);
    _persistStorageKeyIfApplicable(key, latest);
    _lastDeliveredValues[key] = latest;
    final cell = _cells[key];
    if (cell != null) {
      cell._update(latest);
    }
    for (final listener in _keyListeners.toList(growable: false)) {
      listener(key, latest);
    }
  }

  /// Reads the live authoritative value of [key] from Rust so out-of-phase
  /// async `ReceivePort` echoes never overwrite a newer synchronous write.
  void _deliverAuthoritativeKey(String key) {
    if (_disposed || _storePtr == 0) {
      return;
    }
    final latest = getString(key);
    final hadPrior = _lastDeliveredValues.containsKey(key);
    final prior = _lastDeliveredValues[key];
    _lastDeliveredValues[key] = latest;
    if (!hadPrior || prior != latest) {
      _persistStorageKeyIfApplicable(key, latest);
    }
    final cell = _cells[key];
    if (cell != null) {
      cell._update(latest);
    }
    if (!hadPrior || prior != latest) {
      for (final listener in _keyListeners.toList(growable: false)) {
        listener(key, latest);
      }
    }
  }

  /// Unsubscribes the native Dart port, closes the [ReceivePort], and releases
  /// the underlying `Arc<StateStore>`.
  void dispose() {
    if (_disposed) {
      return;
    }
    _disposed = true;
    _finalizer.detach(this);
    _portSubscription.cancel();
    if (_storePtr != 0) {
      if (_portSubToken != 0) {
        c_aether_flutter_state_store_unsubscribe_port(_storePtr, _portSubToken);
        _portSubToken = 0;
        _finalizerToken.portSubToken = 0;
      }
      c_aether_state_store_free(_storePtr);
      _storePtr = 0;
      _finalizerToken.storePtr = 0;
    }
    _receivePort.close();
    _cells.clear();
    _keyListeners.clear();
    _lastDeliveredValues.clear();
  }
}
