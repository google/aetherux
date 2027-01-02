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
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../network/sse_client.dart';
import '../protocol/client_protocol.dart';
import '../protocol/http_errors.dart';
import '../protocol/locale_tags.dart';
import '../protocol/transport_delegate.dart';
import '../security/route_trust.dart';
import '../security/untrusted_dialog.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import 'auth_offline_telemetry.dart';
import 'blob_registry.dart';

export '../protocol/transport_delegate.dart';

/// One file selected via `<input type="file">` or
/// `Aether.device.showFilePicker()`.
final class PickedFile {
  /// Creates a picked file descriptor.
  const PickedFile({
    required this.uri,
    required this.name,
    this.mimeType = '',
    this.sizeBytes = 0,
  });

  /// Platform URI or path of the selected file.
  final String uri;

  /// Display filename shown in the file input status text.
  final String name;

  /// Optional MIME type reported by the host file picker.
  final String mimeType;

  /// File size in bytes when known.
  final int sizeBytes;
}

/// Factory hook creating an [SseClient] for script `Aether.subscribe()` calls.
/// Tests may supply a custom factory to inspect or stub stream connections.
typedef SseClientFactory = SseClient Function({
  required Uri baseUri,
  required String subscribePath,
  required String route,
  required List<String> channels,
  required void Function(SseEvent event) onEvent,
  required void Function(List<String> batch) onPushStateJsonBatch,
  required void Function(String error) onError,
  bool autoReconnect,
  bool verbatimEndpoint,
  void Function()? onClose,
  String? Function(Uri url, {required String initialScheme})?
  redirectDenialReason,
});

/// Host adapter backing `Aether.secureStorage` on Flutter (trusted routes only).
///
/// Hosts typically wrap `flutter_secure_storage` and store [serializedEntry]
/// under a slot derived from [namespace] and [key]. When unconfigured,
/// `Aether.secureStorage` and `secretHeaders` fail closed.
abstract interface class SecureStorageAdapter {
  /// Persists [serializedEntry] for ([namespace], [key]).
  Future<void> write(String namespace, String key, String serializedEntry);

  /// Reads the serialized entry for ([namespace], [key]), or `null` if absent.
  Future<String?> read(String namespace, String key);

  /// Removes the entry for ([namespace], [key]) if present.
  Future<void> delete(String namespace, String key);
}

/// In-memory [SecureStorageAdapter] intended for tests and ephemeral hosts.
final class InMemorySecureStorageAdapter implements SecureStorageAdapter {
  final Map<String, String> _items = <String, String>{};

  static String _slot(String namespace, String key) =>
      '${utf8.encode(namespace).length}:$namespace:$key';

  @override
  Future<void> write(
    String namespace,
    String key,
    String serializedEntry,
  ) async {
    _items[_slot(namespace, key)] = serializedEntry;
  }

  @override
  Future<String?> read(String namespace, String key) async =>
      _items[_slot(namespace, key)];

  @override
  Future<void> delete(String namespace, String key) async {
    _items.remove(_slot(namespace, key));
  }
}

/// Host-side operations on `Aether.secureStorage` entries. Scripts cannot reach
/// them: one that could change a secret's hosts could send the stored secret to
/// a server of its choosing.
///
/// Operations on one adapter never interleave with each other or with the
/// writes of `Aether.secureStorage`, so each is atomic. [namespace] is the
/// `RuntimeController.secureStorageNamespace` of the app that owns the secret.
/// Arguments that break the rules of `Aether.secureStorage.set` throw an
/// [ArgumentError].
abstract final class SecureStorageHost {
  static final Expando<Future<void>> _tails = Expando<Future<void>>();

  /// The form `Aether.secureStorage` compares hosts in: lowercase, with `[::1]`
  /// as `::1`. Null for anything but an exact ASCII hostname (a wildcard,
  /// scheme, port, path, or non-ASCII character).
  static String? normalizeHost(String raw) =>
      ActionDispatcher._normalizeSecureStorageHost(raw);

  /// Stores [value] as the secret [key] unless one exists, for a host moving a
  /// secret out of storage of its own. Completes with true when it was stored
  /// and false when the key was already set (its value and hosts are kept), so
  /// in both cases the caller can delete the old copy. Throws a
  /// [FormatException] when the key holds an entry that cannot be read: keep
  /// the old copy then, and delete the entry to migrate over it.
  static Future<bool> migrateIfAbsent(
    SecureStorageAdapter adapter, {
    required String key,
    required String value,
    required List<String> allowedHosts,
    String? namespace,
  }) async {
    final entry = _checkedEntry(key, value, allowedHosts);
    final ns = _slotNamespace(namespace);
    return _serialized(adapter, () async {
      final stored = await adapter.read(ns, key);
      if (stored != null) {
        // An entry that cannot be read must not cost the caller the only good
        // copy.
        if (ActionDispatcher._decodeSecureStorageEntry(stored) == null) {
          throw const FormatException('Corrupt secure storage entry');
        }
        return false;
      }
      await adapter.write(ns, key, entry);
      return true;
    });
  }

  /// Replaces the hosts the secret [key] may be sent to and keeps its value,
  /// for a host whose user changed an API endpoint. Completes with false when
  /// there is no such secret, and throws a [FormatException] when its entry is
  /// corrupt.
  ///
  /// Confirm [allowedHosts] with the user or take them from trusted
  /// configuration, never from script.
  static Future<bool> rebindAllowedHosts(
    SecureStorageAdapter adapter, {
    required String key,
    required List<String> allowedHosts,
    String? namespace,
  }) async {
    _checkKey(key);
    final hosts = _checkedHosts(allowedHosts);
    final ns = _slotNamespace(namespace);
    return _serialized(adapter, () async {
      final raw = await adapter.read(ns, key);
      if (raw == null) {
        return false;
      }
      final entry = ActionDispatcher._decodeSecureStorageEntry(raw);
      if (entry == null) {
        throw const FormatException('Corrupt secure storage entry');
      }
      await adapter.write(ns, key, _encode(entry.$1, hosts));
      return true;
    });
  }

  /// Runs [op] after every earlier operation on [adapter] has settled.
  static Future<T> _serialized<T>(
    SecureStorageAdapter adapter,
    Future<T> Function() op,
  ) {
    final tail = _tails[adapter];
    final result = tail == null ? op() : tail.then((_) => op());
    _tails[adapter] = result.then<void>((_) {}, onError: (Object _) {});
    return result;
  }

  static String _slotNamespace(String? namespace) =>
      namespace == null || namespace.isEmpty
      ? 'h:'
      : 's:${utf8.encode(namespace).length}:$namespace';

  static String _encode(String value, List<String> hosts) =>
      jsonEncode(<String, Object>{'v': value, 'h': hosts});

  static void _checkKey(String key) {
    if (!ActionDispatcher._isValidSecureStorageKey(key)) {
      throw ArgumentError(r'key must match ^[A-Za-z0-9._-]{1,64}$');
    }
  }

  /// The serialized entry for `set(key, value, { allowedHosts })`.
  static String _checkedEntry(
    String key,
    String value,
    List<String> allowedHosts,
  ) {
    _checkKey(key);
    const maxBytes = ActionDispatcher._maxSecureStorageValueBytes;
    final valueBytes = utf8.encode(value).length;
    if (valueBytes == 0 || valueBytes > maxBytes) {
      throw ArgumentError('value must be 1 to $maxBytes bytes');
    }
    if (!ActionDispatcher._isPrintableAscii(value)) {
      throw ArgumentError(
        'value must contain only printable ASCII characters (0x20-0x7E)',
      );
    }
    return _encode(value, _checkedHosts(allowedHosts));
  }

  static List<String> _checkedHosts(List<String> rawHosts) {
    const maxHosts = ActionDispatcher._maxSecureStorageAllowedHosts;
    if (rawHosts.isEmpty || rawHosts.length > maxHosts) {
      throw ArgumentError(
        'allowedHosts must contain 1 to $maxHosts exact hostnames',
      );
    }
    final hosts = <String>{};
    for (final raw in rawHosts) {
      final host = normalizeHost(raw);
      if (host == null) {
        throw ArgumentError(
          'allowedHosts entry must be an exact hostname without wildcards, schemes, paths, or ports',
        );
      }
      hosts.add(host);
    }
    return hosts.toList(growable: false);
  }
}

/// Host adapter invoked for `<input type="file">` and
/// `Aether.device.showFilePicker()` on trusted routes.
///
/// Return `null` when no picker can be presented (`unavailable`), an empty list
/// when the user cancels (`cancelled`), or a non-empty list (`picked`).
typedef FilePickerAdapter = Future<List<PickedFile>?> Function({
  required List<String> mimeTypes,
  required bool allowMultiple,
});

/// Callback signature for host functions invoked via
/// `COMMAND_TYPE_INVOKE_HOST_FUNCTION` or `McpAppResolver` (`mcp.readResource`).
///
/// May optionally return serialized `StateDelta` protobuf bytes (or raw UTF-8
/// JSON bytes for `mcp.readResource`) to apply.
typedef HostFunctionHandler = Future<Uint8List?> Function(
  String instanceId,
  Map<String, String> evaluatedArgs,
  Uint8List payload,
  String payloadType,
);

/// Reply returned by an [AsyncHostFunctionHandler]: optional JSON text
/// resolved by `await Aether.host(...)` in scripts (capped at 256 KiB UTF-8)
/// and optional serialized `StateDelta` bytes applied before the Promise
/// resolves.
final class HostFunctionReply {
  /// Creates a host-function reply.
  const HostFunctionReply({this.resultJson, this.stateDelta});

  /// Optional JSON text resolved by `await Aether.host(...)`.
  final String? resultJson;

  /// Optional serialized `StateDelta` bytes applied before resolution.
  final Uint8List? stateDelta;
}

/// Host function returning a [HostFunctionReply] (JSON result and/or
/// `StateDelta` bytes).
typedef AsyncHostFunctionHandler = Future<HostFunctionReply?> Function(
  String instanceId,
  Map<String, String> args,
  Uint8List payload,
  String payloadType,
);

final class _ActiveFetch {
  _ActiveFetch(this.client);

  final HttpClient client;
  bool aborted = false;
  bool timedOut = false;
  bool _closed = false;

  void cancel() {
    aborted = true;
    close(force: true);
  }

  void close({bool force = false}) {
    if (_closed && !force) {
      return;
    }
    _closed = true;
    client.close(force: force);
  }
}

typedef _ResolvedHostFunction = ({
  HostFunctionHandler? syncHandler,
  AsyncHostFunctionHandler? asyncHandler,
  bool denied,
});

/// Process-wide registry of host functions callable via
/// `COMMAND_TYPE_INVOKE_HOST_FUNCTION`, script `Aether.host(...)`, or
/// `McpAppResolver` (`mcp.readResource`) when not overridden on a specific
/// [RuntimeController] / [ActionDispatcher].
abstract final class HostFunctionRegistry {
  static final Map<String, HostFunctionHandler> _handlers =
      <String, HostFunctionHandler>{};
  static final Map<String, AsyncHostFunctionHandler> _asyncHandlers =
      <String, AsyncHostFunctionHandler>{};
  static final Set<String> _untrustedIds = <String>{};

  /// Registers [handler] under [functionId].
  static void register(
    String functionId,
    HostFunctionHandler handler, {
    bool allowUntrusted = false,
  }) {
    _asyncHandlers.remove(functionId);
    _handlers[functionId] = handler;
    if (allowUntrusted) {
      _untrustedIds.add(functionId);
    } else {
      _untrustedIds.remove(functionId);
    }
  }

  /// Registers an async [handler] returning a [HostFunctionReply] under
  /// [functionId], replacing any existing registration for that id.
  static void registerAsync(
    String functionId,
    AsyncHostFunctionHandler handler, {
    bool allowUntrusted = false,
  }) {
    _handlers.remove(functionId);
    _asyncHandlers[functionId] = handler;
    if (allowUntrusted) {
      _untrustedIds.add(functionId);
    } else {
      _untrustedIds.remove(functionId);
    }
  }

  /// Removes the handler registered under [functionId].
  static void unregister(String functionId) {
    _handlers.remove(functionId);
    _asyncHandlers.remove(functionId);
    _untrustedIds.remove(functionId);
  }

  /// Clears all globally registered host functions.
  static void clear() {
    _handlers.clear();
    _asyncHandlers.clear();
    _untrustedIds.clear();
  }

  /// Whether [functionId] is registered (ignoring route trust).
  static bool isRegistered(String functionId) =>
      _handlers.containsKey(functionId) ||
      _asyncHandlers.containsKey(functionId);

  /// Whether [functionId] is registered and callable under [isTrusted].
  static bool hasRegisteredFunction(
    String functionId, {
    bool isTrusted = true,
  }) {
    if (!isRegistered(functionId)) {
      return false;
    }
    return isTrusted || _untrustedIds.contains(functionId);
  }

  static _ResolvedHostFunction? _lookup(
    String functionId, {
    required bool isTrusted,
  }) {
    final syncFn = _handlers[functionId];
    final asyncFn = _asyncHandlers[functionId];
    if (syncFn == null && asyncFn == null) {
      return null;
    }
    if (!isTrusted && !_untrustedIds.contains(functionId)) {
      return (syncHandler: null, asyncHandler: null, denied: true);
    }
    return (syncHandler: syncFn, asyncHandler: asyncFn, denied: false);
  }

  /// Invokes [functionId] directly and returns its raw response bytes, or
  /// `null` if not registered or not allowed under [isTrusted].
  static Future<Uint8List?> invokeDirect(
    String functionId, {
    required String instanceId,
    required Map<String, String> args,
    Uint8List? payload,
    String payloadType = '',
    bool isTrusted = true,
  }) async {
    final resolved = _lookup(functionId, isTrusted: isTrusted);
    if (resolved == null || resolved.denied) {
      return null;
    }
    final bytes = payload ?? Uint8List(0);
    if (resolved.syncHandler != null) {
      return resolved.syncHandler!(instanceId, args, bytes, payloadType);
    }
    final reply = await resolved.asyncHandler!(
      instanceId,
      args,
      bytes,
      payloadType,
    );
    return reply?.stateDelta;
  }
}

/// Backwards-compatible alias for [HostFunctionRegistry].
/// One resolved file attachment for `COMMAND_TYPE_SHARE`.
class ShareFileData {
  const ShareFileData({
    required this.filename,
    required this.mimeType,
    required this.data,
    required this.dataText,
    required this.url,
  });

  final String filename;
  final String mimeType;
  final Uint8List data;
  final String dataText;
  final String url;
}

/// Host hook opening the system share sheet for `COMMAND_TYPE_SHARE`.
typedef ShareHandler = Future<void> Function({
  required String title,
  required String text,
  required String url,
});

/// Host hook opening the system share sheet with files for `COMMAND_TYPE_SHARE`.
typedef ShareFilesHandler = Future<void> Function({
  required String title,
  required String text,
  required String url,
  required String dialogTitle,
  required List<ShareFileData> files,
});

/// Host camera adapter for `COMMAND_TYPE_CAMERA`. [action] is `scan_qr`,
/// `capture_photo`, `pick_image`, or `request_permission`; the result's
/// `value` is the captured value on success or the error message on failure.
typedef CameraHandler = Future<({bool ok, String value})> Function(
  String action, {
  required String facing,
  required double quality,
  required bool allowEditing,
});

/// Host credential provider for `COMMAND_TYPE_AUTH` (`AuthParams.Op` number
/// [op]). Returns `null` on success or an error code for `$event.error`.
typedef AuthHandler = Future<String?> Function({
  required int op,
  required String accountId,
  required String loginHint,
});

/// Host notifications adapter for `COMMAND_TYPE_NOTIFICATIONS`
/// (`NotificationsParams.Op` number [op]). Returns `null` on success or an
/// error code for `$event.error`.
typedef NotificationsHandler = Future<String?> Function(int op);

/// Collects the field values of a form (`SERIALIZE_FORM`), keyed by field
/// name. [formNodeId] is empty for the implicit `default` form.
typedef FormDataCollector = Map<String, String> Function(String formNodeId);

/// Host media hook for `COMMAND_TYPE_MEDIA_CONTROL`, invoked after the
/// `media.<id>.*` state is recorded.
typedef MediaControlHandler = void Function(
  String targetNodeId,
  String command, {
  required double seekTimeSeconds,
  required bool muted,
  required double volume,
  required double playbackRate,
});

/// Active imperative dialog presentation request (`alert`, `confirm`, `prompt`,
/// or node-targeted modal).
final class DialogRequest {
  /// Creates an imperative dialog request.
  const DialogRequest({
    required this.dialogType,
    required this.title,
    required this.message,
    required this.confirmLabel,
    required this.cancelLabel,
    required this.targetNodeId,
    required this.modal,
    required this.onConfirm,
    required this.onCancel,
    required this.targetStateKey,
    required this.rowScope,
  });

  /// Optional proto `DialogParams.DialogType` (`0=alert, 1=confirm, 2=prompt`).
  final int? dialogType;

  /// Resolved dialog heading text.
  final String title;

  /// Resolved dialog body text.
  final String message;

  /// Primary confirmation button label.
  final String confirmLabel;

  /// Secondary cancellation button label.
  final String cancelLabel;

  /// Target `UINode.id` when opening a declarative `NODE_TYPE_DIALOG` subtree.
  final String targetNodeId;

  /// Whether backdrop interaction is blocked.
  final bool modal;

  /// Commands run when the user confirms the dialog.
  final List<ClientCommand> onConfirm;

  /// Commands run when the user cancels or dismisses the dialog.
  final List<ClientCommand> onCancel;

  /// Optional state key receiving confirmation boolean or prompt text.
  final String targetStateKey;

  /// Repeater/let scope captured at dispatch time.
  final Uint8List rowScope;
}

/// Dispatches `ClientAction` and `ClientCommand` payloads against `AotEngine`,
/// `StateStore`, `Router`, and platform services while enforcing all
/// route-trust and recursion caps.
final class ActionDispatcher {
  /// Creates an action dispatcher bound to [stateStore], [aotEnginePtr], and
  /// [routerPtr].
  ActionDispatcher({
    required this.stateStore,
    required this.aotEnginePtr,
    required this.routerPtr,
    this.transportDelegate,
    this.untrustedNavigationHandler,
    this.onNavigateLayoutBytes,
    this.onRouterCommand,
    this.onReloadRequested,
    this.onFocusNode,
    this.onScrollNode,
    this.onScrollNodeItem,
    this.onScrollIntoView,
    this.onDialogRequest,
    this.onCloseNodeDialog,
    this.onTitleChanged,
    this.onLocaleChanged,
    this.isMcpAppGuest = false,
    this.guestNamespace = '',
  });

  /// Whether this dispatcher belongs to a mounted native `.pb` `<McpApp>` guest
  /// viewport.
  final bool isMcpAppGuest;

  /// Isolated Boa JS realm namespace (`mcp_app:<embedId>:<seq>`) when
  /// [isMcpAppGuest] is `true`.
  final String guestNamespace;

  /// Callback invoked after any Boa JS or state derivation execution on an
  /// `<McpApp>` guest so queued `Aether.mcpApp.*` outbox requests drain
  /// immediately.
  void Function()? onAfterGuestScript;

  /// Callback invoked when an `<McpApp>` guest calls `Aether.host('callTool')`.
  void Function(String toolName, String argsJson)? onGuestCallTool;

  /// Callback invoked when an `<McpApp>` guest navigates to an external
  /// `http://` or `https://` URL (`ui/open-link`).
  void Function(String url)? onGuestOpenLink;

  /// Reactive state store receiving gated writes.
  final StateStore stateStore;

  /// Native `AotEngine` pointer for CEL and sandboxed JS evaluation.
  final int aotEnginePtr;

  /// Native `Router` pointer for local route resolution and history management.
  final int routerPtr;

  /// Optional network transport delegate.
  TransportDelegate? transportDelegate;

  /// Optional confirmation hook for untrusted external navigations.
  UntrustedNavigationHandler? untrustedNavigationHandler;

  /// Callback invoked when the embedded `Router` resolves a local route's
  /// `LayoutResponse` bytes.
  final void Function(String path, Uint8List layoutBytes)?
  onNavigateLayoutBytes;

  /// Callback invoked for every `ShellNavigationCommand` drained from the
  /// embedded `Router` (`PushScreen`, `ReplaceScreen`, `PopScreen`,
  /// `ReloadScreen`, `RefreshViewport`).
  final void Function(ClientShellNavigationCommand command)? onRouterCommand;

  /// Callback invoked when a router reload or `system.refresh` is requested and
  /// no router backstack frame handled it directly.
  final void Function(String? path)? onReloadRequested;

  /// Callback invoked for `FocusNode` (`focus: true`) and `BlurNode` (`false`).
  final void Function(String nodeId, {required bool focus, bool selectAll})?
  onFocusNode;

  /// Callback invoked for `ScrollNode` coordinate scrolls.
  final void Function(
    String nodeId, {
    required double x,
    required double y,
    required bool relative,
    required bool animated,
    int? durationMs,
  })?
  onScrollNode;

  /// Callback invoked for `ScrollNode` item-index and auto-advance scrolls.
  final void Function(
    String nodeId, {
    required int? itemIndex,
    required String align,
    required bool animated,
    required int autoAdvanceIntervalMs,
    required bool autoAdvanceLoop,
    required bool autoAdvanceCancelOnInteraction,
    int? durationMs,
  })?
  onScrollNodeItem;

  /// Callback invoked for `ScrollIntoView`.
  final void Function(String nodeId, {required bool animated})?
  onScrollIntoView;

  /// Callback invoked when an imperative `Dialog` command opens.
  final void Function(DialogRequest? request)? onDialogRequest;

  /// Callback invoked when a node-targeted `Dialog` command toggles visibility.
  final void Function(String targetNodeId, {required bool open})?
  onCloseNodeDialog;

  /// Callback invoked when `SetMetadata` updates the document/screen title.
  final void Function(String title)? onTitleChanged;

  /// Callback invoked when `SetLocale` updates the active BCP-47 locale.
  final void Function(String locale)? onLocaleChanged;

  /// Origin of the current route (e.g. `https://app.example.com`).
  String currentOrigin = 'https://aether.local';

  /// Active route path used to scope untrusted resource invalidations.
  String _currentRoutePath = '/';
  String get currentRoutePath => _currentRoutePath;
  set currentRoutePath(String value) {
    setCurrentRoutePath(value);
  }

  /// Updates [currentRoutePath], optionally re-seeding `_aether_loc_route` on
  /// [stateStore] (disabled for child `LAZY_VIEW` sub-viewports sharing the
  /// host store so mounting a lazy view does not clobber an in-page sub-route).
  void setCurrentRoutePath(String value, {bool seedLocation = true}) {
    _currentRoutePath = value;
    if (seedLocation &&
        !_disposed &&
        !stateStore.isDisposed &&
        value.isNotEmpty) {
      stateStore.setStringQuiet('_aether_loc_route', value);
    }
  }

  /// Optional callback invoked when [setInPageActiveRoute] clears the location
  /// stack, used by child `LAZY_VIEW` controllers to clear the root dispatcher.
  void Function()? onLocationCleared;

  /// Initial route title seeded by [RuntimeController] when applying a layout.
  String initialRouteTitle = '';

  /// Registered in-page route patterns for `isKnownInPageRoute`.
  Set<String> knownRoutes = <String>{'/'};

  /// Allowed destination URL patterns on untrusted screens.
  List<String> allowedDestinations = const <String>[];

  /// Allowed RPC URL patterns (`ServerAction` / `FetchResource`).
  List<RpcAllowPattern> allowedRpcs = const <RpcAllowPattern>[];

  /// Allowed resource invalidation tag patterns on untrusted screens.
  List<String> allowedInvalidationPatterns = const <String>[];

  /// Opens the system share sheet (`COMMAND_TYPE_SHARE`); `null` shares nothing.
  ShareHandler? shareHandler;

  /// Opens the system share sheet with files (`COMMAND_TYPE_SHARE` when `files` is non-empty).
  ShareFilesHandler? shareFilesHandler;

  /// Camera adapter (`COMMAND_TYPE_CAMERA`); `null` fails `CameraUnavailable`.
  CameraHandler? cameraHandler;

  /// Optional server base URI used to resolve relative `Aether.subscribe()`
  /// endpoints (synced automatically by `RuntimeController.attachClient`).
  Uri? baseUri;

  /// Optional test seam overriding [SseClient] construction for
  /// `Aether.subscribe()`.
  SseClientFactory? sseClientFactory;

  final Map<String, SseClient> _sseSubscriptions = <String, SseClient>{};
  final List<_RouterLocationEntry> _locationStack = <_RouterLocationEntry>[];
  final Map<String, String> _locationSubscribers = <String, String>{};
  static int _locationEpoch = 0;

  /// Notifies host widgets (`PopScope`) when the same-route location stack can pop.
  final ValueNotifier<bool> canPopLocation = ValueNotifier<bool>(false);

  static const int _maxLocationStackDepth = 200;
  static const int _maxLocationSubscribers = 64;
  static const int _maxLocationPathnameBytes = 16 * 1024;
  static const int _maxLocationSearchBytes = 64 * 1024;
  static const int _maxLocationHashBytes = 64 * 1024;
  static const int _maxLocationTitleBytes = 4 * 1024;

  /// Number of active script-owned `Aether.subscribe()` streams.
  int get activeSseSubscriptionCount => _sseSubscriptions.length;

  /// Whether trusted, non-MCP-guest routes may issue plain `http://` script
  /// fetches to strict loopback hosts (`127.0.0.1`, `localhost`, `::1`).
  bool allowLoopbackHttp = false;

  /// Test hook overriding `kDebugMode` plain-HTTP allowance for script fetches.
  @visibleForTesting
  bool? allowPlainHttpForTesting;

  final Map<String, _ActiveFetch> _activeFetches = <String, _ActiveFetch>{};

  /// Number of in-flight script `http.fetch` requests owned by this dispatcher.
  int get activeFetchCount => _activeFetches.length;

  /// Optional host file picker adapter for `Aether.device.showFilePicker()`.
  FilePickerAdapter? filePickerAdapter;

  /// Optional host adapter backing `Aether.secureStorage` on trusted routes.
  SecureStorageAdapter? secureStorageAdapter;

  /// Optional isolation namespace (e.g. `dev_host` `sessionOrigin`) scoping
  /// `Aether.secureStorage` keys on this dispatcher.
  String? get secureStorageNamespace => _secureStorageNamespace;

  set secureStorageNamespace(String? namespace) {
    _secureStorageNamespace = namespace;
    if (_isOtherOriginSession && !_disposed && !stateStore.isDisposed) {
      stateStore.refuseHostEvents();
    }
  }

  String? _secureStorageNamespace;

  bool get _isOtherOriginSession =>
      _secureStorageNamespace?.isNotEmpty ?? false;

  bool _filePickerOpen = false;

  /// Credential provider (`COMMAND_TYPE_AUTH`); `null` fails `unavailable`.
  AuthHandler? authHandler;

  /// Optional auth manager notified on unrecovered 401 server actions.
  AuthManager? authManager;

  /// Optional offline action queue receiving eligible failed/offline server actions.
  OfflineQueue? offlineQueue;

  /// Notifications adapter (`COMMAND_TYPE_NOTIFICATIONS`); `null` fails
  /// `unavailable`.
  NotificationsHandler? notificationsHandler;

  /// Form field collector (`SERIALIZE_FORM`); `null` serializes `{}`.
  FormDataCollector? formDataCollector;

  /// Media hook (`COMMAND_TYPE_MEDIA_CONTROL`).
  MediaControlHandler? onMediaControl;

  /// Open declarative dialogs in open order, so an empty-target close with a
  /// presentation closes the top-most one (STATE_SEMANTICS.md §16).
  final List<
    ({String nodeId, int presentation, String stateKey, String bindingKey})
  >
  _openDialogs =
      <
        ({String nodeId, int presentation, String stateKey, String bindingKey})
      >[];

  final Map<String, HostFunctionHandler> _hostFunctions =
      <String, HostFunctionHandler>{};
  final Map<String, AsyncHostFunctionHandler> _asyncHostFunctions =
      <String, AsyncHostFunctionHandler>{};
  final Set<String> _untrustedHostFunctions = <String>{};
  final Set<String> _firedSessionOnceKeys = <String>{};
  final Set<String> _firedRouteOnceIds = <String>{};
  final Map<String, Timer> _debounceTimers = <String, Timer>{};
  final Map<String, int> _throttleLastFiredMs = <String, int>{};
  final Set<Timer> _anonymousTimers = <Timer>{};
  final Map<String, Timer> _namedTimers = <String, Timer>{};
  final Map<String, ({String url, int atMs})> _resourceFetchedAt =
      <String, ({String url, int atMs})>{};
  int _routeEpoch = 0;
  DateTime? _userActivationAt;
  bool _disposed = false;

  /// Action triggers that come from the user's own input.
  static const Set<String> gestureTriggers = <String>{
    'onTap',
    'onPress',
    'onClick',
    'onDoubleTap',
    'onLongPress',
    'onImageLongPress',
    'onContextMenu',
    'onSubmit',
    'onKeyDown',
    'onKeyUp',
    'onChange',
    'onInput',
    'onDragStart',
    'onDragEnd',
    'onDrop',
    'onSwipe',
    'onSwipeLeft',
    'onSwipeRight',
    'onSwipeUp',
    'onSwipeDown',
    'onPan',
    'onPinch',
  };

  /// How long a user gesture lasts: Chrome's transient activation window.
  static const Duration userActivationWindow = Duration(seconds: 5);

  /// Whether a user gesture happened within [userActivationWindow].
  bool get _userActivation {
    final at = _userActivationAt;
    if (at == null) {
      return false;
    }
    final elapsed = DateTime.now().difference(at);
    return !elapsed.isNegative && elapsed <= userActivationWindow;
  }

  /// Uses up the user activation, returning whether there was one
  /// (`navigator.share` semantics).
  bool _consumeUserActivation() {
    final active = _userActivation;
    _userActivationAt = null;
    return active;
  }

  /// Registers a host function callable via `COMMAND_TYPE_INVOKE_HOST_FUNCTION`.
  ///
  /// Untrusted routes may only call functions registered with
  /// [allowUntrusted]; their calls to any other function are skipped.
  void registerHostFunction(
    String functionId,
    HostFunctionHandler handler, {
    bool allowUntrusted = false,
  }) {
    _asyncHostFunctions.remove(functionId);
    _hostFunctions[functionId] = handler;
    if (allowUntrusted) {
      _untrustedHostFunctions.add(functionId);
    } else {
      _untrustedHostFunctions.remove(functionId);
    }
  }

  /// Registers an async host function returning a [HostFunctionReply] on this
  /// dispatcher, replacing any existing registration for [functionId].
  void registerAsyncHostFunction(
    String functionId,
    AsyncHostFunctionHandler handler, {
    bool allowUntrusted = false,
  }) {
    _hostFunctions.remove(functionId);
    _asyncHostFunctions[functionId] = handler;
    if (allowUntrusted) {
      _untrustedHostFunctions.add(functionId);
    } else {
      _untrustedHostFunctions.remove(functionId);
    }
  }

  /// Removes the host function registered as [functionId], if any.
  void unregisterHostFunction(String functionId) {
    _hostFunctions.remove(functionId);
    _asyncHostFunctions.remove(functionId);
    _untrustedHostFunctions.remove(functionId);
  }

  _ResolvedHostFunction? _lookupHostFunction(
    String functionId, {
    required bool isTrusted,
  }) {
    final syncFn = _hostFunctions[functionId];
    final asyncFn = _asyncHostFunctions[functionId];
    if (syncFn != null || asyncFn != null) {
      if (!isTrusted && !_untrustedHostFunctions.contains(functionId)) {
        return (syncHandler: null, asyncHandler: null, denied: true);
      }
      return (syncHandler: syncFn, asyncHandler: asyncFn, denied: false);
    }
    return HostFunctionRegistry._lookup(functionId, isTrusted: isTrusted);
  }

  /// Whether [functionId] is registered on this dispatcher or in
  /// [HostFunctionRegistry] and callable under [isTrusted].
  bool hasHostFunction(String functionId, {bool isTrusted = true}) {
    final resolved = _lookupHostFunction(functionId, isTrusted: isTrusted);
    return resolved != null && !resolved.denied;
  }

  /// Directly invokes [functionId] on this dispatcher or in
  /// [HostFunctionRegistry] and returns its raw response bytes, or `null` if
  /// not registered or not allowed under [isTrusted].
  Future<Uint8List?> invokeHostFunctionDirect(
    String functionId, {
    required String instanceId,
    required Map<String, String> args,
    Uint8List? payload,
    String payloadType = '',
    bool isTrusted = true,
  }) async {
    final resolved = _lookupHostFunction(functionId, isTrusted: isTrusted);
    if (resolved == null || resolved.denied) {
      return null;
    }
    final bytes = payload ?? Uint8List(0);
    if (resolved.syncHandler != null) {
      return resolved.syncHandler!(instanceId, args, bytes, payloadType);
    }
    final reply = await resolved.asyncHandler!(
      instanceId,
      args,
      bytes,
      payloadType,
    );
    return reply?.stateDelta;
  }

  /// Copies all host functions registered on this dispatcher into [other].
  void copyHostFunctionsTo(ActionDispatcher other) {
    other._hostFunctions.addAll(_hostFunctions);
    other._asyncHostFunctions.addAll(_asyncHostFunctions);
    for (final id in _hostFunctions.keys) {
      other._asyncHostFunctions.remove(id);
      other._untrustedHostFunctions.remove(id);
    }
    for (final id in _asyncHostFunctions.keys) {
      other._hostFunctions.remove(id);
      other._untrustedHostFunctions.remove(id);
    }
    other._untrustedHostFunctions.addAll(_untrustedHostFunctions);
  }

  /// Evaluates a CEL [expr] in [rowScope] against `AotEngine`.
  String evaluateExpr(ClientExpr? expr, [Uint8List? rowScope]) {
    if (expr == null || expr.rawProto.isEmpty || aotEnginePtr == 0) {
      return '';
    }
    final scope = rowScope ?? Uint8List(0);
    return withNativeBytes(
      expr.rawProto,
      (astPtr, astLen) => withNativeBytes(
        scope,
        (scopePtr, scopeLen) => cBridgeReadString(
          (ob, bc) => core.c_aether_aot_evaluate_ast(
            aotEnginePtr,
            astPtr,
            astLen,
            scopePtr,
            scopeLen,
            ob,
            bc,
          ),
          core.c_aether_read_result_bytes,
        ),
      ),
    );
  }

  /// Cancels all timers and per-route `once` markers when leaving a screen,
  /// and invalidates in-flight declarative resource fetches of the old route.
  void cancelRouteTimers() {
    _routeEpoch++;
    for (final timer in _debounceTimers.values) {
      timer.cancel();
    }
    _debounceTimers.clear();
    _throttleLastFiredMs.clear();
    for (final timer in _anonymousTimers) {
      timer.cancel();
    }
    _anonymousTimers.clear();
    for (final timer in _namedTimers.values) {
      timer.cancel();
    }
    _namedTimers.clear();
    _firedRouteOnceIds.clear();
    _openDialogs.clear();
  }

  /// Releases all timers and script-owned SSE streams owned by this dispatcher.
  void dispose() {
    if (_disposed) {
      return;
    }
    _disposed = true;
    cancelRouteTimers();
    for (final client in _sseSubscriptions.values) {
      unawaited(client.dispose());
    }
    _sseSubscriptions.clear();
    for (final fetch in _activeFetches.values) {
      fetch.cancel();
    }
    _activeFetches.clear();
    _locationStack.clear();
    _locationSubscribers.clear();
    canPopLocation.dispose();
    AetherBlobRegistry.instance.releaseAll(stateStore);
  }

  /// Dispatches [action] originating from [nodeKey] (for debounce/throttle/`once`
  /// tracking).
  ///
  /// [userGesture] marks an action dispatched for the user's own input. When
  /// its trigger is one of [gestureTriggers], it opens a transient user
  /// activation window ([userActivationWindow]) in which gesture-gated commands
  /// (`CLIPBOARD` writes, `SHARE`, `AUTH` sign-in, notification permission
  /// requests) may run on untrusted routes, matching the browser model, Android
  /// (`UserActivation.kt`), and iOS (`UserActivation`).
  Future<void> dispatchAction(
    ClientAction action, {
    String nodeKey = '',
    BuildContext? context,
    bool userGesture = false,
    Map<String, Object?>? event,
    int formEncType = 0,
  }) async {
    if (_disposed) {
      return;
    }
    if (userGesture && gestureTriggers.contains(action.trigger)) {
      _userActivationAt = DateTime.now();
    }
    final actionSlotKey = '$nodeKey:${action.trigger}';
    // `$event` (STATE_SEMANTICS.md §10) is bound only while this action's
    // commands are evaluated; it never enters state.
    final scope = (event == null || event.isEmpty)
        ? action.rowScope
        : _scopeWithEvent(action.rowScope, event);

    if (action.once) {
      final onceKeyExpr = action.onceKey;
      if (onceKeyExpr != null && onceKeyExpr.rawProto.isNotEmpty) {
        final evaluatedKey = evaluateExpr(onceKeyExpr, action.rowScope);
        if (evaluatedKey.isNotEmpty &&
            !_firedSessionOnceKeys.add(evaluatedKey)) {
          return;
        }
      } else if (!_firedRouteOnceIds.add(actionSlotKey)) {
        return;
      }
    }

    if (action.throttleMs > 0) {
      final now = DateTime.now().millisecondsSinceEpoch;
      final last = _throttleLastFiredMs[actionSlotKey];
      final minGap = clampedMilliseconds(action.throttleMs);
      if (last != null && now - last < minGap) {
        return;
      }
      _throttleLastFiredMs[actionSlotKey] = now;
    }

    if (action.debounceMs > 0) {
      _debounceTimers.remove(actionSlotKey)?.cancel();
      final delay = clampedMilliseconds(action.debounceMs);
      final completer = Completer<void>();
      _debounceTimers[actionSlotKey] = Timer(
        Duration(milliseconds: delay),
        () async {
          _debounceTimers.remove(actionSlotKey);
          if (!_disposed) {
            await _executeActionBody(
              action,
              scope,
              context: context != null && context.mounted ? context : null,
              formEncType: formEncType,
            );
          }
          if (!completer.isCompleted) {
            completer.complete();
          }
        },
      );
      return completer.future;
    }

    await _executeActionBody(
      action,
      scope,
      context: context,
      formEncType: formEncType,
    );
  }

  Future<void> _executeActionBody(
    ClientAction action,
    Uint8List scope, {
    BuildContext? context,
    int formEncType = 0,
  }) async {
    if (action.isDualEncoded) {
      debugPrint(
        'ActionDispatcher: dual-encoded Action (${action.trigger}) '
        'detected; executing lowered commands and ignoring script_payload.',
      );
    }

    final isTrusted = stateStore.isRouteTrusted;
    final allCommands = <ClientCommand>[...action.commands];

    final ref = action.commandsRef;
    if (ref != null && ref.rawProto.isNotEmpty && aotEnginePtr != 0) {
      final resolvedCursor = withNativeBytes(
        ref.rawProto,
        (astPtr, astLen) => withNativeBytes(
          scope,
          (scopePtr, scopeLen) => cBridgeReadBytes(
            (ob, bc) => core.c_aether_aot_resolve_commands_ref(
              aotEnginePtr,
              astPtr,
              astLen,
              scopePtr,
              scopeLen,
              ob,
              bc,
            ),
            core.c_aether_read_result_bytes,
          ),
        ),
      );
      if (resolvedCursor.isNotEmpty) {
        allCommands.addAll(ClientCommand.listFromCursorBytes(resolvedCursor));
      }
    }

    if (allCommands.isNotEmpty) {
      await dispatchCommands(
        allCommands,
        rowScope: scope,
        isTrusted: isTrusted,
        depth: 0,
        context: context,
        formEncType: formEncType,
      );
      return;
    }

    if (action.scriptPayload.isNotEmpty && aotEnginePtr != 0) {
      await _evaluateSandboxedScript(
        action.scriptPayload,
        isTrusted: isTrusted,
        context: context,
        rowScope: scope,
      );
    }
  }

  /// Synchronously executes [action] (for `UIScreen.lifecycle_scopes` and
  /// `onUnmount` transitions so state writes settle before the next pass),
  /// kicking off any asynchronous I/O commands via [unawaited].
  void dispatchActionSync(
    ClientAction action, {
    String nodeKey = '',
    bool userGesture = false,
  }) {
    if (_disposed) {
      return;
    }
    if (action.debounceMs > 0 || action.throttleMs > 0) {
      unawaited(
        dispatchAction(action, nodeKey: nodeKey, userGesture: userGesture),
      );
      return;
    }
    final actionSlotKey = '$nodeKey:${action.trigger}';
    if (action.once) {
      final onceKeyExpr = action.onceKey;
      if (onceKeyExpr != null && onceKeyExpr.rawProto.isNotEmpty) {
        final evaluatedKey = evaluateExpr(onceKeyExpr, action.rowScope);
        if (evaluatedKey.isNotEmpty &&
            !_firedSessionOnceKeys.add(evaluatedKey)) {
          return;
        }
      } else if (!_firedRouteOnceIds.add(actionSlotKey)) {
        return;
      }
    }

    final isTrusted = stateStore.isRouteTrusted;
    final scope = action.rowScope;
    final allCommands = <ClientCommand>[...action.commands];
    final ref = action.commandsRef;
    if (ref != null && ref.rawProto.isNotEmpty && aotEnginePtr != 0) {
      final resolvedCursor = withNativeBytes(
        ref.rawProto,
        (astPtr, astLen) => withNativeBytes(
          scope,
          (scopePtr, scopeLen) => cBridgeReadBytes(
            (ob, bc) => core.c_aether_aot_resolve_commands_ref(
              aotEnginePtr,
              astPtr,
              astLen,
              scopePtr,
              scopeLen,
              ob,
              bc,
            ),
            core.c_aether_read_result_bytes,
          ),
        ),
      );
      if (resolvedCursor.isNotEmpty) {
        allCommands.addAll(ClientCommand.listFromCursorBytes(resolvedCursor));
      }
    }
    if (allCommands.isNotEmpty) {
      _dispatchCommandsSync(allCommands, scope, isTrusted, 0);
      return;
    }
    if (action.scriptPayload.isNotEmpty && aotEnginePtr != 0) {
      unawaited(
        _evaluateSandboxedScript(
          action.scriptPayload,
          isTrusted: isTrusted,
          rowScope: scope,
        ),
      );
    }
  }

  void _dispatchCommandsSync(
    List<ClientCommand> commands,
    Uint8List scope,
    bool isTrusted,
    int depth,
  ) {
    if (_disposed || commands.isEmpty) {
      return;
    }
    if (depth > SecurityConstants.maxRecursionDepthTrusted ||
        (!isTrusted && depth >= SecurityConstants.maxRecursionDepthUntrusted)) {
      return;
    }
    final maxBatch = isTrusted
        ? SecurityConstants.maxActionBatchTrusted
        : SecurityConstants.maxActionBatchUntrusted;
    final count = math.min(commands.length, maxBatch);
    for (var i = 0; i < count; i++) {
      if (_disposed) {
        return;
      }
      final cmd = commands[i];
      if (cmd.once) {
        final keyExpr = cmd.onceKey;
        if (keyExpr != null && keyExpr.rawProto.isNotEmpty) {
          final key = evaluateExpr(keyExpr, scope);
          if (key.isNotEmpty && !_firedSessionOnceKeys.add(key)) {
            continue;
          }
        } else if (!_firedRouteOnceIds.add('cmd:${identityHashCode(cmd)}')) {
          continue;
        }
      }
      switch (cmd.payload) {
        case final SetStateCommandPayload p:
          _handleSetState(p, scope, isTrusted);
        case final ToggleStateCommandPayload p:
          _handleToggleState(p, isTrusted);
        case final DelayedCommandPayload p:
          _handleDelayed(p, scope, isTrusted, depth);
        case final FocusNodeCommandPayload p:
          _handleFocus(p, scope);
        case final BlurNodeCommandPayload p:
          _handleBlur(p, scope);
        case final ScrollNodeCommandPayload p:
          _handleScrollNode(p, scope);
        case final MediaControlCommandPayload p:
          _handleMediaControl(p, scope);
        case final SerializeFormCommandPayload p:
          _handleSerializeForm(p, isTrusted);
        case final SetLocaleCommandPayload p:
          _handleSetLocale(p, scope);
        case final PatchEntitiesCommandPayload p:
          stateStore.applyEntityPatches(p.rawBytes, isTrusted: isTrusted);
        case final SetTimerCommandPayload p:
          _handleSetTimer(p, scope, isTrusted, depth);
        case final CancelTimerCommandPayload p:
          final id = p.timerIdExpr != null
              ? evaluateExpr(p.timerIdExpr, scope)
              : p.timerId;
          if (id.isNotEmpty) {
            _namedTimers.remove(id)?.cancel();
          }
        case final ConditionalCommandPayload p:
          final cond = p.condition != null && p.condition!.rawProto.isNotEmpty
              ? evaluateExpr(p.condition, scope)
              : '';
          final branch = cond == 'true' ? p.thenCommands : p.elseCommands;
          _dispatchCommandsSync(branch, scope, isTrusted, depth + 1);
        case final BatchCommandPayload p:
          _dispatchCommandsSync(p.commands, scope, isTrusted, depth + 1);
        case final LetCommandPayload p:
          if (p.commands.isNotEmpty) {
            var nextScope = scope;
            if (aotEnginePtr != 0) {
              for (final binding in p.bindings) {
                final expr = binding.valueExpr;
                if (binding.name.isEmpty ||
                    expr == null ||
                    expr.rawProto.isEmpty) {
                  continue;
                }
                nextScope = withNativeBytes(
                  nextScope,
                  (scopePtr, scopeLen) => withUtf8Bytes(
                    binding.name,
                    (namePtr, nameLen) => withNativeBytes(
                      expr.rawProto,
                      (astPtr, astLen) => cBridgeReadBytes(
                        (ob, bc) => core.c_aether_aot_row_scope_with_binding(
                          aotEnginePtr,
                          scopePtr,
                          scopeLen,
                          namePtr,
                          nameLen,
                          astPtr,
                          astLen,
                          ob,
                          bc,
                        ),
                        core.c_aether_read_result_bytes,
                      ),
                    ),
                  ),
                );
              }
            }
            _dispatchCommandsSync(p.commands, nextScope, isTrusted, depth + 1);
          }
        default:
          unawaited(
            dispatchCommand(
              cmd,
              rowScope: scope,
              isTrusted: isTrusted,
              depth: depth,
            ),
          );
      }
    }
  }

  /// Dispatches an ordered list of [commands] at [depth], running at most
  /// `maxActionBatch` commands for [isTrusted]. Each command enforces the
  /// recursion cap itself ([dispatchCommand]).
  Future<void> dispatchCommands(
    List<ClientCommand> commands, {
    Uint8List? rowScope,
    bool? isTrusted,
    int depth = 0,
    BuildContext? context,
    int formEncType = 0,
  }) async {
    if (_disposed || commands.isEmpty) {
      return;
    }
    final trusted = isTrusted ?? stateStore.isRouteTrusted;
    final maxBatch = trusted
        ? SecurityConstants.maxActionBatchTrusted
        : SecurityConstants.maxActionBatchUntrusted;
    final count = math.min(commands.length, maxBatch);
    final activeScope = rowScope ?? Uint8List(0);
    for (var i = 0; i < count; i++) {
      if (_disposed) {
        return;
      }
      await dispatchCommand(
        commands[i],
        rowScope: activeScope,
        isTrusted: trusted,
        depth: depth,
        context: context,
        formEncType: formEncType,
      );
    }
  }

  /// Runs a nested command list (a continuation, branch, or body) one level
  /// deeper than the command that owns it (STATE_SEMANTICS.md §18).
  Future<void> _runNested(
    List<ClientCommand> commands,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context, {
    int formEncType = 0,
  }) => dispatchCommands(
    commands,
    rowScope: scope,
    isTrusted: isTrusted,
    depth: depth + 1,
    context: context,
    formEncType: formEncType,
  );

  /// Dispatches a single [command] at recursion [depth].
  ///
  /// An action's own commands run at depth 0 and every nested list one level
  /// deeper. Trusted routes refuse dispatch past
  /// `maxRecursionDepthTrusted`; untrusted routes refuse it at
  /// `maxRecursionDepthUntrusted`, matching Android and iOS.
  Future<void> dispatchCommand(
    ClientCommand command, {
    Uint8List? rowScope,
    bool? isTrusted,
    int depth = 0,
    BuildContext? context,
    int formEncType = 0,
  }) async {
    if (_disposed) {
      return;
    }
    final trusted = isTrusted ?? stateStore.isRouteTrusted;
    if (depth > SecurityConstants.maxRecursionDepthTrusted ||
        (!trusted && depth >= SecurityConstants.maxRecursionDepthUntrusted)) {
      debugPrint(
        '[SecurityError] Max recursion depth reached for command dispatch',
      );
      return;
    }

    final scope = rowScope ?? Uint8List(0);
    if (command.once) {
      final keyExpr = command.onceKey;
      if (keyExpr != null && keyExpr.rawProto.isNotEmpty) {
        final key = evaluateExpr(keyExpr, scope);
        if (key.isNotEmpty && !_firedSessionOnceKeys.add(key)) {
          return;
        }
      } else {
        final identityKey = 'cmd:${identityHashCode(command)}';
        if (!_firedRouteOnceIds.add(identityKey)) {
          return;
        }
      }
    }

    switch (command.payload) {
      case final SetStateCommandPayload p:
        _handleSetState(p, scope, trusted);
      case final ToggleStateCommandPayload p:
        _handleToggleState(p, trusted);
      case final NavigateCommandPayload p:
        await _handleNavigate(p, scope, trusted, context);
      case final DelayedCommandPayload p:
        _handleDelayed(p, scope, trusted, depth);
      case final ParallelCommandPayload p:
        await _handleParallel(p, scope, trusted, depth, context);
      case final ServerActionCommandPayload p:
        await _handleServerAction(
          p,
          scope,
          trusted,
          depth,
          context,
          formEncType: formEncType,
        );
      case final FetchResourceCommandPayload p:
        await _handleFetchResource(p, scope, trusted, depth, context);
      case final InvalidateResourcesCommandPayload p:
        await _handleInvalidateResources(p, scope, trusted);
      case final FocusNodeCommandPayload p:
        _handleFocus(p, scope);
      case final BlurNodeCommandPayload p:
        _handleBlur(p, scope);
      case final ScrollIntoViewCommandPayload p:
        final target = _evaluateTargetId(
          p.targetNodeIdExpr,
          p.targetNodeId,
          scope,
        );
        if (target.isNotEmpty) {
          stateStore.setString(
            'scroll.$target.align_block',
            p.alignBlock.isEmpty ? 'start' : p.alignBlock,
          );
          onScrollIntoView?.call(target, animated: p.animated);
        }
      case final ScrollNodeCommandPayload p:
        _handleScrollNode(p, scope);
      case final MediaControlCommandPayload p:
        _handleMediaControl(p, scope);
      case final DialogCommandPayload p:
        await _handleDialog(p, scope, trusted, depth, context);
      case final ToggleClassCommandPayload p:
        final target = _evaluateTargetId(
          p.targetNodeIdExpr,
          p.targetNodeId,
          scope,
        );
        final className = p.classNameExpr != null
            ? evaluateExpr(p.classNameExpr, scope)
            : p.className;
        if (target.isNotEmpty && className.isNotEmpty) {
          final key = 'class.$target.$className';
          final next = p.toggle ?? stateStore.getString(key) != 'true';
          stateStore.setString(key, next ? 'true' : 'false');
        }
      case final SetMetadataCommandPayload p:
        final title = p.titleExpr != null
            ? evaluateExpr(p.titleExpr, scope)
            : p.title;
        stateStore.setString('sys.screen_title', title);
        // The screen title is the host app's: neither an MCP App guest nor an
        // untrusted route sets it, as on Android and iOS.
        if (!isMcpAppGuest && trusted) {
          onTitleChanged?.call(title);
        }
      case final HapticCommandPayload p:
        stateStore.setString(
          'sys.haptic.last_type',
          _hapticTypeName(p.pattern),
        );
        if (p.intensity > 0) {
          stateStore.setString(
            'sys.haptic.last_intensity',
            _float32String(p.intensity),
          );
        }
        unawaited(_handleHaptic(p));
      case final ClipboardCommandPayload p:
        await _handleClipboard(p, scope, trusted, depth, context);
      case final ShareCommandPayload p:
        await _handleShare(p, scope, trusted);
      case final CameraCommandPayload p:
        await _handleCamera(p, scope, trusted, depth, context);
      case final SerializeFormCommandPayload p:
        _handleSerializeForm(p, trusted);
      case final BatchCommandPayload p:
        await stateStore.runInBatch(
          () => _runNested(p.commands, scope, trusted, depth, context),
        );
      case final SetLocaleCommandPayload p:
        _handleSetLocale(p, scope);
      case final PatchEntitiesCommandPayload p:
        stateStore.applyEntityPatches(p.rawBytes, isTrusted: trusted);
      case final InvokeHostFunctionCommandPayload p:
        await _handleInvokeHostFunction(p, scope, trusted);
      case final ConditionalCommandPayload p:
        // STATE_SEMANTICS.md §18: only boolean `true` selects the then branch;
        // a missing condition or an evaluation failure falls through to else.
        final cond = p.condition != null && p.condition!.rawProto.isNotEmpty
            ? evaluateExpr(p.condition, scope)
            : '';
        final branch = cond == 'true' ? p.thenCommands : p.elseCommands;
        await _runNested(branch, scope, trusted, depth, context);
      case final SetTimerCommandPayload p:
        _handleSetTimer(p, scope, trusted, depth);
      case final CancelTimerCommandPayload p:
        final id = p.timerIdExpr != null
            ? evaluateExpr(p.timerIdExpr, scope)
            : p.timerId;
        if (id.isNotEmpty) {
          _namedTimers.remove(id)?.cancel();
        }
      case final ForEachCommandPayload p:
        await _handleForEach(p, scope, trusted, depth, context);
      case final LetCommandPayload p:
        await _handleLet(p, scope, trusted, depth, context);
      case final AuthCommandPayload p:
        await _handleAuth(p, scope, trusted, depth, context);
      case final NotificationsCommandPayload p:
        await _handleNotifications(p, scope, trusted, depth, context);
      default:
        break;
    }
  }

  /// Evaluates a target node id expression (STATE_SEMANTICS.md §21), else
  /// [fallback], stripping one leading `#`.
  String _evaluateTargetId(ClientExpr? expr, String fallback, Uint8List scope) {
    final raw = expr != null && expr.rawProto.isNotEmpty
        ? evaluateExpr(expr, scope)
        : fallback;
    return raw.startsWith('#') ? raw.substring(1) : raw;
  }

  void _handleSetState(
    SetStateCommandPayload p,
    Uint8List scope,
    bool isTrusted,
  ) {
    // STATE_SEMANTICS.md §21: a dynamic `key_expr` may only name a
    // `storage.` / `session.` key; any other key it yields is dropped.
    final keyExpr = p.keyExpr;
    final String targetKey;
    if (keyExpr != null && keyExpr.rawProto.isNotEmpty) {
      final k = evaluateExpr(keyExpr, scope);
      if (!k.startsWith('storage.') && !k.startsWith('session.')) {
        return;
      }
      targetKey = k;
    } else {
      targetKey = p.key;
    }
    final valExpr = p.valueExpr;
    if (valExpr != null && valExpr.rawProto.isNotEmpty && aotEnginePtr != 0) {
      final writesCursor = withNativeBytes(
        valExpr.rawProto,
        (astPtr, astLen) => withNativeBytes(
          scope,
          (scopePtr, scopeLen) => cBridgeReadBytes(
            (ob, bc) => core.c_aether_aot_evaluate_state_writes(
              aotEnginePtr,
              astPtr,
              astLen,
              scopePtr,
              scopeLen,
              ob,
              bc,
            ),
            core.c_aether_read_result_bytes,
          ),
        ),
      );
      if (writesCursor.isNotEmpty) {
        final cursor = UpbBinaryCursor(writesCursor);
        final isObject = cursor.readBool();
        final topValue = cursor.readString();
        final entryCount = cursor.readInt32();
        if (targetKey.isEmpty && isObject) {
          stateStore.beginBatch();
          try {
            for (var i = 0; i < entryCount; i++) {
              final entryKey = cursor.readString();
              final entryVal = cursor.readString();
              stateStore.writeGated(
                key: entryKey,
                value: entryVal,
                source: StateWriteSource.layoutCommand,
                isTrusted: isTrusted,
              );
            }
          } finally {
            stateStore.commitBatch();
          }
          return;
        }
        if (targetKey.isNotEmpty) {
          stateStore.writeGated(
            key: targetKey,
            value: topValue,
            source: StateWriteSource.layoutCommand,
            isTrusted: isTrusted,
          );
        }
        return;
      }
    }

    if (targetKey.isEmpty) {
      return;
    }
    final literal = p.value;
    if (literal != null) {
      if (literal.listValue != null || literal.structValue != null) {
        final effectiveKey = StateWriteGate.gatedKey(
          key: targetKey,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
        if (effectiveKey != null) {
          stateStore.setJson(effectiveKey, literal.toJsonObject());
        }
      } else {
        stateStore.writeGated(
          key: targetKey,
          value: literal.toStateString(),
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
    } else {
      stateStore.writeGated(
        key: targetKey,
        value: '',
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
  }

  void _handleToggleState(ToggleStateCommandPayload p, bool isTrusted) {
    if (p.key.isEmpty) {
      return;
    }
    final readKey = StateWriteGate.controlReadKey(
      key: p.key,
      isTrusted: isTrusted,
    );
    final current = stateStore.getString(readKey);
    final next = (current == 'true' || current == '1') ? 'false' : 'true';
    stateStore.writeGated(
      key: p.key,
      value: next,
      source: StateWriteSource.layoutCommand,
      isTrusted: isTrusted,
    );
  }

  Future<void> _handleNavigate(
    NavigateCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    BuildContext? context,
  ) async {
    if (p.historyDelta < 0) {
      var remaining = -p.historyDelta;
      while (remaining > 0 && popLocation()) {
        remaining--;
      }
      if (remaining == 0) {
        return;
      }
      if (routerPtr != 0) {
        if (isMcpAppGuest) {
          return;
        }
        var popped = false;
        for (var i = 0; i < remaining; i++) {
          popped = core.c_aether_router_pop(routerPtr) != 0 || popped;
        }
        if (popped) {
          _drainRouterCommands();
        }
      }
      return;
    }

    final evaluatedDest = p.screenIdExpr != null
        ? evaluateExpr(p.screenIdExpr, scope)
        : '';
    final dest = (evaluatedDest.isNotEmpty ? evaluatedDest : p.screenId).trim();
    if (dest.isEmpty) {
      return;
    }
    if (dest == 'back' && routerPtr != 0) {
      if (isMcpAppGuest) {
        return;
      }
      if (core.c_aether_router_pop(routerPtr) != 0) {
        _drainRouterCommands();
      }
      return;
    }
    // `#anchor` targets scroll within the current screen and never touch
    // history or the sandbox (Android, iOS).
    if (dest.startsWith('#')) {
      final anchor = dest.substring(1);
      if (anchor.isNotEmpty) {
        onScrollIntoView?.call(anchor, animated: true);
      }
      return;
    }

    if (isMcpAppGuest) {
      final parsed = Uri.tryParse(dest);
      final scheme = parsed?.scheme.toLowerCase() ?? '';
      if (parsed != null &&
          parsed.hasAuthority &&
          (scheme == 'http' || scheme == 'https')) {
        onGuestOpenLink?.call(dest);
      }
      return;
    }

    final allowedDirectly = isDestinationAllowed(
      target: dest,
      isTrusted: isTrusted,
      baseOriginUrl: currentOrigin,
      allowedDestinations: allowedDestinations,
    );
    if (!allowedDirectly) {
      if (isTrusted) {
        return;
      }
      // Untrusted external cross-origin http/https navigation prompts the user;
      // blocked same-origin host routes (/admin, /settings) and dangerous
      // schemes are rejected outright without prompting.
      final parsed = Uri.tryParse(dest);
      final scheme = parsed?.scheme.toLowerCase() ?? '';
      if (parsed == null ||
          !parsed.hasAuthority ||
          (scheme != 'http' && scheme != 'https')) {
        return;
      }
      var confirmed = false;
      final customHandler = untrustedNavigationHandler;
      if (customHandler != null) {
        confirmed = await customHandler(
          context != null && context.mounted ? context : null,
          dest,
        );
      } else if (context != null && context.mounted) {
        confirmed = await showUntrustedNavigationConfirmationDialog(
          context,
          destinationUrl: dest,
        );
      }
      if (!confirmed) {
        return;
      }
    }

    // Every non-anchor navigation purges the untrusted-route sandbox before
    // leaving (Android `AetherHost.kt`, iOS `handleProtoCommand`).
    stateStore.purgeSandbox();
    if (p.prefetchStrategy != 0) {
      stateStore.setString('prefetch.route.$dest', 'true');
    }
    // An in-page route a ROUTER on the current layout declared only moves
    // `sys.active_route`; the ROUTER re-renders that route in place.
    if (isKnownInPageRoute(stateStore, dest)) {
      setInPageActiveRoute(dest);
      return;
    }

    if (routerPtr != 0) {
      final handled = withUtf8Bytes(
        dest,
        (pathPtr, pathLen) =>
            core.c_aether_router_navigate(
              routerPtr,
              pathPtr,
              pathLen,
              ffi.nullptr,
              0,
              p.transition,
              p.replace ? 1 : 0,
            ) !=
            0,
      );
      if (handled) {
        _drainRouterCommands();
        return;
      }
    }

    await transportDelegate?.navigateRemote(
      dest,
      replace: p.replace,
      transition: p.transition,
    );
  }

  /// Reloads the current route on the embedded `Router` via
  /// `c_aether_router_reload` and drains its command queue (`ReloadScreen`).
  ///
  /// Returns `true` when the router had a screen on its backstack to reload.
  /// When the router backstack is empty and [fallbackToRefresh] is `true`,
  /// invokes [onReloadRequested] for [currentRoutePath] (matching iOS
  /// `NativePlugins.swift` and Android `AetherHost.kt`).
  bool reloadRouter({bool fallbackToRefresh = true}) {
    if (_disposed || isMcpAppGuest) {
      return false;
    }
    if (routerPtr != 0 && core.c_aether_router_reload(routerPtr) != 0) {
      _drainRouterCommands();
      return true;
    }
    if (fallbackToRefresh) {
      onReloadRequested?.call(
        currentRoutePath.isNotEmpty ? currentRoutePath : null,
      );
    }
    return false;
  }

  /// Requests a viewport refresh (`system.refresh` / `RefreshViewport`),
  /// draining any queued router commands and invoking [onReloadRequested].
  void refreshViewport() {
    if (_disposed || isMcpAppGuest) {
      return;
    }
    _drainRouterCommands();
    onReloadRequested?.call(
      currentRoutePath.isNotEmpty ? currentRoutePath : null,
    );
  }

  String _effectiveScriptNamespace({
    bool? isTrustedOverride,
    String namespaceOverride = '',
  }) {
    if (isMcpAppGuest && guestNamespace.isNotEmpty) {
      return guestNamespace;
    }
    final effectiveTrusted =
        (isTrustedOverride ?? stateStore.isRouteTrusted) &&
        stateStore.isRouteTrusted;
    if (effectiveTrusted) {
      if (namespaceOverride.isNotEmpty && namespaceOverride != 'sandbox') {
        return namespaceOverride;
      }
      return 'system';
    }
    if (namespaceOverride.isNotEmpty && namespaceOverride != 'sandbox') {
      return namespaceOverride;
    }
    if (currentRoutePath.isNotEmpty) {
      return currentRoutePath;
    }
    final activeRoute = stateStore.getString('sys.active_route');
    if (activeRoute != null && activeRoute.isNotEmpty) {
      return activeRoute;
    }
    return 'default_static';
  }

  Future<void> _dispatchScriptResponseCursorBytes(
    Uint8List? cursorBytes, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    if (cursorBytes == null || cursorBytes.isEmpty) {
      _drainRouterCommands();
      onAfterGuestScript?.call();
      return;
    }
    final resp = ClientScriptExecutionResponse.read(
      UpbBinaryCursor(cursorBytes),
    );
    for (final call in resp.pluginCalls) {
      await _dispatchPluginCall(call, isTrusted: isTrusted, context: context);
    }
    _drainRouterCommands();
    onAfterGuestScript?.call();
  }

  /// Synchronously executes state derivation inside [namespace] (when untrusted)
  /// and dispatches any plugin calls queued during derivation asynchronously.
  void dispatchStateDerivation({
    required int viewportPtr,
    String namespace = '',
    BuildContext? context,
  }) {
    if (_disposed || aotEnginePtr == 0 || viewportPtr == 0) {
      return;
    }
    final routeTrusted = stateStore.isRouteTrusted;
    final effectiveNamespace = _effectiveScriptNamespace(
      isTrustedOverride: routeTrusted,
      namespaceOverride: namespace,
    );
    final cursorBytes = withUtf8Bytes(
      effectiveNamespace,
      (nsPtr, nsLen) => cBridgeReadOptionalBytes(
        (ob, bc) => core.c_aether_aot_run_state_derivation_in_namespace(
          aotEnginePtr,
          viewportPtr,
          nsPtr,
          nsLen,
          ob,
          bc,
        ),
        core.c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes != null && cursorBytes.isNotEmpty) {
      unawaited(
        _dispatchScriptResponseCursorBytes(
          cursorBytes,
          isTrusted: routeTrusted,
          context: context,
        ),
      );
    }
  }

  /// Evaluates a screen's companion `script_module` (`c_aether_viewport_script_module`)
  /// at top level (`wrap = false`, `c_aether_aot_load_js_bundle`) on `AotEngine`
  /// so top-level `function` declarations register on the realm global object,
  /// dispatching any plugin calls queued during module initialization.
  Future<void> loadScriptModule(
    String scriptModule, {
    bool isTrusted = true,
    String namespace = '',
    BuildContext? context,
  }) async {
    if (_disposed || aotEnginePtr == 0 || scriptModule.isEmpty) {
      return;
    }
    final effectiveNamespace = _effectiveScriptNamespace(
      isTrustedOverride: isTrusted,
      namespaceOverride: namespace,
    );
    final cursorBytes = withUtf8Bytes(
      scriptModule,
      (scriptPtr, scriptLen) => withUtf8Bytes(
        effectiveNamespace,
        (nsPtr, nsLen) => cBridgeReadOptionalBytes(
          (ob, bc) => core.c_aether_aot_load_js_bundle(
            aotEnginePtr,
            scriptPtr,
            scriptLen,
            nsPtr,
            nsLen,
            isTrusted ? 1 : 0,
            ob,
            bc,
          ),
          core.c_aether_read_result_bytes,
        ),
      ),
    );
    await _dispatchScriptResponseCursorBytes(
      cursorBytes,
      isTrusted: isTrusted && stateStore.isRouteTrusted,
      context: context,
    );
  }

  /// Resolves or rejects a pending `Aether.mcpApp.*` Promise [callbackId] in
  /// this guest's Boa realm using JSON-RPC 2.0 [replyJson], dispatching any
  /// plugin calls queued by microtasks.
  Future<void> resolveGuestReply(
    String callbackId,
    String replyJson, {
    BuildContext? context,
  }) async {
    if (_disposed || aotEnginePtr == 0 || callbackId.isEmpty) {
      return;
    }
    final cursorBytes = withUtf8Bytes(
      callbackId,
      (cbPtr, cbLen) => withUtf8Bytes(
        replyJson,
        (repPtr, repLen) => cBridgeReadOptionalBytes(
          (ob, bc) => core.c_aether_aot_mcp_app_resolve_guest_reply(
            aotEnginePtr,
            cbPtr,
            cbLen,
            repPtr,
            repLen,
            ob,
            bc,
          ),
          core.c_aether_read_result_bytes,
        ),
      ),
    );
    if (cursorBytes != null && cursorBytes.isNotEmpty) {
      final resp = ClientScriptExecutionResponse.read(
        UpbBinaryCursor(cursorBytes),
      );
      final isTrusted = stateStore.isRouteTrusted;
      for (final call in resp.pluginCalls) {
        await _dispatchPluginCall(call, isTrusted: isTrusted, context: context);
      }
    }
    _drainRouterCommands();
    onAfterGuestScript?.call();
  }

  /// Marks `mcp.active = false`, invokes registered `Aether.mcpApp.onTeardown`
  /// callbacks synchronously, and wakes [onAfterGuestScript].
  void invokeGuestTeardown() {
    if (_disposed || aotEnginePtr == 0) {
      return;
    }
    core.c_aether_aot_mcp_app_invoke_guest_teardown(aotEnginePtr);
    onAfterGuestScript?.call();
  }

  String _resolveGuestConnectUrl(String endpoint) {
    final trimmed = endpoint.trim();
    if (trimmed.isEmpty) {
      return '';
    }
    final lower = trimmed.toLowerCase();
    if (lower.startsWith('http://') || lower.startsWith('https://')) {
      return trimmed;
    }
    final origin = currentOrigin.trim();
    final originLower = origin.toLowerCase();
    if ((originLower.startsWith('http://') ||
            originLower.startsWith('https://')) &&
        !originLower.contains('aether-mcp.invalid') &&
        !originLower.contains('aether.local')) {
      final base = Uri.tryParse(origin);
      if (base != null && base.hasAuthority) {
        return base.resolve(trimmed).toString();
      }
    }
    return trimmed;
  }

  bool _isOutboundRpcAllowed(String endpoint, {required bool isTrusted}) {
    if (isMcpAppGuest) {
      final target = _resolveGuestConnectUrl(endpoint);
      return target.isNotEmpty && stateStore.mcpAppIsConnectAllowed(target);
    }
    return isTrusted ||
        isRpcAllowed(
          endpoint: endpoint,
          allowedRpc: allowedRpcs.map((r) => r.pattern).toList(growable: false),
          baseOriginUrl: currentOrigin,
        );
  }

  void _drainRouterCommands() {
    if (routerPtr == 0) {
      return;
    }
    final cursorBytes = cBridgeReadBytes(
      (ob, bc) => core.c_aether_router_poll_commands(routerPtr, ob, bc),
      core.c_aether_read_result_bytes,
    );
    final commands = ClientShellNavigationCommand.listFromCursorBytes(
      cursorBytes,
    );
    for (final nav in commands) {
      if (onRouterCommand != null) {
        onRouterCommand!(nav);
      } else if (nav.layoutBytes.isNotEmpty) {
        onNavigateLayoutBytes?.call(nav.path, nav.layoutBytes);
      } else if (nav.kind == 'ReloadScreen' || nav.kind == 'RefreshViewport') {
        onReloadRequested?.call(nav.path.isNotEmpty ? nav.path : null);
      }
    }
  }

  void _handleDelayed(
    DelayedCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
  ) {
    final child = p.command;
    if (child == null) {
      return;
    }
    final rawMs = p.delayMsExpr != null
        ? (int.tryParse(evaluateExpr(p.delayMsExpr, scope)) ?? p.delayMs)
        : p.delayMs;
    var delayMs = clampedMilliseconds(
      rawMs,
      maxMs: isTrusted
          ? SecurityConstants.maxSleepMsTrusted
          : SecurityConstants.maxSleepMsUntrusted,
    );
    if (!isTrusted && delayMs < SecurityConstants.minDelayMsUntrusted) {
      delayMs = SecurityConstants.minDelayMsUntrusted;
    }
    late final Timer timer;
    timer = Timer(Duration(milliseconds: delayMs), () {
      _anonymousTimers.remove(timer);
      if (!_disposed) {
        unawaited(
          dispatchCommand(
            child,
            rowScope: scope,
            isTrusted: isTrusted,
            depth: depth + 1,
          ),
        );
      }
    });
    _anonymousTimers.add(timer);
  }

  Future<void> _handleParallel(
    ParallelCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    final maxBatch = isTrusted
        ? SecurityConstants.maxActionBatchTrusted
        : SecurityConstants.maxActionBatchUntrusted;
    final slice = p.commands.take(maxBatch).toList(growable: false);
    try {
      await Future.wait(
        slice.map(
          (cmd) => dispatchCommand(
            cmd,
            rowScope: scope,
            isTrusted: isTrusted,
            depth: depth + 1,
            context: context,
          ),
        ),
      );
      if (p.onSuccess.isNotEmpty) {
        await dispatchCommands(
          p.onSuccess,
          rowScope: scope,
          isTrusted: isTrusted,
          depth: depth + 1,
          context: context,
        );
      }
    } on Exception catch (err) {
      if (p.errorStateKey.isNotEmpty) {
        stateStore.writeGated(
          key: p.errorStateKey,
          value: err.toString(),
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
      if (p.onError.isNotEmpty) {
        await dispatchCommands(
          p.onError,
          rowScope: scope,
          isTrusted: isTrusted,
          depth: depth + 1,
          context: context,
        );
      }
    }
  }

  /// Evaluates a state-valued expression (`SetStateParams.value_expr`,
  /// `optimistic_state`, `params_expr`) typed in the core: an object result is
  /// returned key by key (each value formatted for the store), anything else
  /// as the single [value].
  ({bool isObject, String value, List<(String, String)> entries})
  _evaluateStateWrites(ClientExpr expr, Uint8List scope) {
    if (expr.rawProto.isEmpty || aotEnginePtr == 0) {
      return (isObject: false, value: '', entries: const <(String, String)>[]);
    }
    final writesCursor = withNativeBytes(
      expr.rawProto,
      (astPtr, astLen) => withNativeBytes(
        scope,
        (scopePtr, scopeLen) => cBridgeReadBytes(
          (ob, bc) => core.c_aether_aot_evaluate_state_writes(
            aotEnginePtr,
            astPtr,
            astLen,
            scopePtr,
            scopeLen,
            ob,
            bc,
          ),
          core.c_aether_read_result_bytes,
        ),
      ),
    );
    if (writesCursor.isEmpty) {
      return (isObject: false, value: '', entries: const <(String, String)>[]);
    }
    final cursor = UpbBinaryCursor(writesCursor);
    final isObject = cursor.readBool();
    final value = cursor.readString();
    final count = cursor.readInt32();
    final entries = <(String, String)>[
      for (var i = 0; i < count; i++)
        (cursor.readString(), cursor.readString()),
    ];
    return (isObject: isObject, value: value, entries: entries);
  }

  /// Writes [value] to [key] as a structured JSON value through the route
  /// trust gate (`writeGatedTypedState(asJson: true)` on iOS).
  void _writeGatedJson(
    String key,
    Object? value,
    StateWriteSource source,
    bool isTrusted,
  ) {
    final effective = StateWriteGate.gatedKey(
      key: key,
      isTrusted: isTrusted,
      source: source,
    );
    if (effective != null) {
      stateStore.setJson(effective, value);
    }
  }

  Future<void> _handleServerAction(
    ServerActionCommandPayload rawPayload,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context, {
    int formEncType = 0,
  }) async {
    final p = (rawPayload.encType == 0 && formEncType != 0)
        ? ServerActionCommandPayload(
            url: rawPayload.url,
            params: rawPayload.params,
            targetStateKey: rawPayload.targetStateKey,
            onSuccess: rawPayload.onSuccess,
            onError: rawPayload.onError,
            errorStateKey: rawPayload.errorStateKey,
            optimisticState: rawPayload.optimisticState,
            rollbackOnError: rawPayload.rollbackOnError,
            rollbackId: rawPayload.rollbackId,
            targetBinding: rawPayload.targetBinding,
            encType: formEncType,
            mobileTransport: rawPayload.mobileTransport,
            grpcPath: rawPayload.grpcPath,
            endpointOrigin: rawPayload.endpointOrigin,
            timeoutMs: rawPayload.timeoutMs,
            responseMode: rawPayload.responseMode,
            method: rawPayload.method,
            urlExpr: rawPayload.urlExpr,
            paramsExpr: rawPayload.paramsExpr,
            headersExpr: rawPayload.headersExpr,
            bodyExpr: rawPayload.bodyExpr,
            responseBinding: rawPayload.responseBinding,
            httpErrorsSucceed: rawPayload.httpErrorsSucceed,
            responseAsText: rawPayload.responseAsText,
            auth: rawPayload.auth,
          )
        : rawPayload;
    final resolvedUrl = p.urlExpr != null
        ? evaluateExpr(p.urlExpr, scope)
        : p.url;
    // The allowlist is checked before any optimistic write, so a blocked
    // action has nothing to roll back and never shows the optimistic value.
    if (!_isOutboundRpcAllowed(resolvedUrl, isTrusted: isTrusted)) {
      debugPrint(
        '[Aether Security] Outbound serverAction blocked by route or MCP App '
        'connectDomains policy.',
      );
      return;
    }
    final delegate = transportDelegate;
    final queue = offlineQueue;
    if (delegate == null && queue == null) {
      return;
    }
    // Params are literals or dynamic CEL map entries (`params_expr`), merged
    // in order.
    final evaluatedParams = <String, String>{
      for (final entry in p.params.entries)
        entry.key: entry.value.toStateString(),
    };
    final paramsExpr = p.paramsExpr;
    if (paramsExpr != null && paramsExpr.rawProto.isNotEmpty) {
      final writes = _evaluateStateWrites(paramsExpr, scope);
      if (writes.isObject) {
        for (final (k, v) in writes.entries) {
          evaluatedParams[k] = v;
        }
      }
    }

    // Optimistic writes and their snapshot use the effective (gated) keys, so
    // the rollback restores exactly what was written and a reserved key is
    // neither written nor "restored" into existence.
    final targetKey = p.targetStateKey.isNotEmpty
        ? p.targetStateKey
        : p.targetBinding;
    String? gate(String key) => StateWriteGate.gatedKey(
      key: key,
      isTrusted: isTrusted,
      source: StateWriteSource.serverAction,
    );
    final optimistic = p.optimisticState;
    final hasOptimistic = optimistic != null && optimistic.rawProto.isNotEmpty;
    Map<String, String>? snapshot;
    if (hasOptimistic || p.rollbackOnError) {
      snapshot = <String, String>{};
      if (targetKey.isNotEmpty) {
        final effective = gate(targetKey);
        if (effective != null) {
          snapshot[effective] = stateStore.getString(effective) ?? '';
        }
      }
    }
    if (hasOptimistic) {
      final writes = _evaluateStateWrites(optimistic, scope);
      if (writes.isObject) {
        stateStore.beginBatch();
        try {
          for (final (k, v) in writes.entries) {
            final effective = gate(k);
            if (effective == null) {
              continue;
            }
            snapshot?.putIfAbsent(
              effective,
              () => stateStore.getString(effective) ?? '',
            );
            stateStore.writeGated(
              key: effective,
              value: v,
              source: StateWriteSource.serverAction,
              isTrusted: isTrusted,
            );
          }
        } finally {
          stateStore.commitBatch();
        }
      } else if (writes.value.isNotEmpty && targetKey.isNotEmpty) {
        final effective = gate(targetKey);
        if (effective != null) {
          snapshot?.putIfAbsent(
            effective,
            () => stateStore.getString(effective) ?? '',
          );
          stateStore.writeGated(
            key: effective,
            value: writes.value,
            source: StateWriteSource.serverAction,
            isTrusted: isTrusted,
          );
        }
      }
    }

    final isOffline = stateStore.getString('sys.network.online') == 'false';
    final isQueueable =
        queue != null &&
        isTrusted &&
        p.grpcPath.isEmpty &&
        p.method != 1 &&
        p.method != 6 &&
        queue.matches(resolvedUrl);

    void enqueueOffline() {
      final methodStr = switch (p.method) {
        1 => 'GET',
        3 => 'PUT',
        4 => 'PATCH',
        5 => 'DELETE',
        6 => 'HEAD',
        _ => 'POST',
      };
      final headers = <String, String>{};
      final headersExpr = p.headersExpr;
      if (headersExpr != null && headersExpr.rawProto.isNotEmpty) {
        final writes = _evaluateStateWrites(headersExpr, scope);
        if (writes.isObject) {
          for (final (k, v) in writes.entries) {
            headers[k] = v;
          }
        }
      }
      final bodyExpr = p.bodyExpr;
      final body = (bodyExpr != null && bodyExpr.rawProto.isNotEmpty)
          ? evaluateExpr(bodyExpr, scope)
          : null;
      queue?.enqueue(
        url: resolvedUrl,
        method: methodStr,
        headers: headers,
        body: body,
        params: evaluatedParams,
        targetKey: targetKey,
        errorKey: p.errorStateKey,
        rollbackOnError: p.rollbackOnError,
        rollbackId: p.rollbackId,
        snapshot: snapshot ?? const <String, String>{},
        auth: AuthMode.fromProto(p.auth),
      );
    }

    if (isOffline && isQueueable) {
      enqueueOffline();
      return;
    }
    if (delegate == null) {
      return;
    }

    ServerActionOutcome outcome;
    try {
      outcome = await delegate.executeServerAction(
        p,
        resolvedUrl: resolvedUrl,
        evaluatedParams: evaluatedParams,
        isTrusted: isTrusted,
      );
    } on Object catch (err) {
      outcome = ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessageFor(err),
      );
    }
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    if (!outcome.ok && outcome.httpStatus == 0 && isQueueable) {
      enqueueOffline();
      return;
    }

    // `<response_binding>` as one `{ok, status}` object, as on Android, iOS,
    // and web (`status` is `0` when no response arrived).
    void writeResponseMeta({required bool ok}) {
      if (p.responseBinding.isNotEmpty) {
        _writeGatedJson(
          p.responseBinding,
          <String, Object?>{'ok': ok, 'status': outcome.httpStatus},
          StateWriteSource.serverAction,
          isTrusted,
        );
      }
    }

    if (!outcome.ok) {
      if (outcome.httpStatus == 401 &&
          (p.auth > 0 || (authManager?.policy.isEnabled ?? false)) &&
          authManager?.credentialProvider != null) {
        authManager!.markSignedOut();
      }
      // One batch per outcome: subscribers see the error key, the rollback and
      // the flag together instead of rendering an intermediate state.
      stateStore.beginBatch();
      try {
        writeResponseMeta(ok: false);
        if (p.errorStateKey.isNotEmpty) {
          stateStore
            ..writeGated(
              key: p.errorStateKey,
              value: outcome.errorMessage,
              source: StateWriteSource.serverAction,
              isTrusted: isTrusted,
            )
            ..writeGated(
              key: '${p.errorStateKey}_status',
              value: '${outcome.httpStatus}',
              source: StateWriteSource.serverAction,
              isTrusted: isTrusted,
            );
        }
        if (p.rollbackOnError && snapshot != null) {
          for (final entry in snapshot.entries) {
            stateStore.writeGated(
              key: entry.key,
              value: entry.value,
              source: StateWriteSource.serverAction,
              isTrusted: isTrusted,
            );
          }
        }
        if (p.rollbackId.isNotEmpty) {
          // Restore or discard the entity frame (as on Android and iOS):
          // leaving it would pin a stale pre-mutation snapshot that a later
          // save reusing the same rollbackId would merge into.
          if (p.rollbackOnError) {
            stateStore.rollbackEntityMutation(p.rollbackId);
          } else {
            stateStore.commitEntityMutation(p.rollbackId);
          }
          stateStore.writeGated(
            key: p.rollbackId,
            value: 'true',
            source: StateWriteSource.serverAction,
            isTrusted: isTrusted,
          );
        }
      } finally {
        stateStore.commitBatch();
      }
      await _runNested(p.onError, scope, isTrusted, depth, context);
      return;
    }
    if (p.rollbackId.isNotEmpty) {
      stateStore.commitEntityMutation(p.rollbackId);
    }
    writeResponseMeta(
      ok: outcome.httpStatus >= 200 && outcome.httpStatus < 300,
    );
    await _runNested(p.onSuccess, scope, isTrusted, depth, context);
  }

  Future<void> _handleFetchResource(
    FetchResourceCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    final resId = p.resourceId;
    final rawUrl = p.urlExpr != null ? evaluateExpr(p.urlExpr, scope) : p.url;
    final url = (rawUrl.isEmpty && resId.isNotEmpty)
        ? (stateStore.resolveRegisteredResourceUrl(resId) ??
              stateStore.getString('resource.$resId.url') ??
              '')
        : rawUrl;
    if ((!isTrusted || isMcpAppGuest) && url.isEmpty) {
      return;
    }
    if (url.isNotEmpty && !_isOutboundRpcAllowed(url, isTrusted: isTrusted)) {
      debugPrint(
        '[Aether Security] Outbound fetchResource blocked by route or MCP App '
        'connectDomains policy.',
      );
      return;
    }
    // A fetch without a resource id has nowhere to land.
    if (resId.isEmpty) {
      return;
    }
    final prefix = 'resource.$resId.';

    Future<void> finishSuccess() async {
      if (p.targetBinding.isNotEmpty) {
        final value =
            stateStore.getString(resId) ??
            stateStore.getString('${prefix}data') ??
            '';
        stateStore.writeGated(
          key: p.targetBinding,
          value: value,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
      await _runNested(p.onSuccess, scope, isTrusted, depth, context);
    }

    Future<void> finishError() async {
      if (p.errorStateKey.isNotEmpty) {
        stateStore.writeGated(
          key: p.errorStateKey,
          value: stateStore.getString('${prefix}error') ?? '',
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
      await _runNested(p.onError, scope, isTrusted, depth, context);
    }

    stateStore
      ..setString('${prefix}url', url)
      ..setString('${prefix}forceRefetch', '${p.forceRefetch}');
    if (url.isEmpty) {
      stateStore
        ..setResourceLoading(resId, isLoading: false)
        ..setString('${prefix}status', 'loaded');
      await finishSuccess();
      return;
    }
    stateStore.setResourceLoading(resId, isLoading: true);
    final delegate = transportDelegate;
    if (delegate == null) {
      stateStore.setResourceError(resId, aetherNetworkErrorMessage('unknown'));
      await finishError();
      return;
    }
    try {
      await delegate.fetchResource(p, resolvedUrl: url, isTrusted: isTrusted);
    } on Object catch (err) {
      stateStore.setResourceError(resId, aetherNetworkErrorMessageFor(err));
    }
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    final status = stateStore.getString('${prefix}status');
    if (status == 'loaded') {
      await finishSuccess();
      return;
    }
    if (status != 'error') {
      stateStore.setResourceError(resId, aetherNetworkErrorMessage('unknown'));
    }
    await finishError();
  }

  Future<void> _handleInvalidateResources(
    InvalidateResourcesCommandPayload p,
    Uint8List scope,
    bool isTrusted,
  ) async {
    final pattern = p.tagPatternExpr != null
        ? evaluateExpr(p.tagPatternExpr, scope)
        : p.tagPattern;
    if (pattern.isEmpty) {
      return;
    }
    if (!isTrusted &&
        !isUntrustedInvalidationAllowed(
          tagPattern: pattern,
          currentRoute: currentRoutePath,
        ) &&
        !allowedInvalidationPatterns.contains(pattern)) {
      return;
    }
    await transportDelegate?.invalidateResources(pattern, isTrusted: isTrusted);
    // The same records as Android, iOS, and web.
    if (!_disposed && !stateStore.isDisposed) {
      stateStore
        ..setString('sys.resources.invalidated', pattern)
        ..setString(
          'resource.invalidated.$pattern',
          DateTime.now().millisecondsSinceEpoch.toString(),
        );
    }
    final matchedIds = stateStore.matchedRegisteredResourceIds(pattern);
    if (matchedIds.isNotEmpty) {
      await fetchDeclarativeResources(matchedIds, forceRefetch: true);
    }
  }

  /// Fetches declarative `UIScreen.resources` entries by [resourceIds] (on
  /// screen mount, when reactive URL dependencies change, or upon cache
  /// invalidation), mirroring Android's `fetchDeclarativeResources`:
  ///
  /// * Resources whose URL does not resolve (unknown, disabled, or empty) are
  ///   skipped.
  /// * On untrusted routes, URLs outside the RPC allowlist are skipped.
  /// * A request already in flight for the same URL is not issued twice
  ///   (unless [forceRefetch]).
  /// * An entity set already held by `GLOBAL_ENTITY_ARENA` paints from the
  ///   arena; within `stale_time_ms` of this dispatcher's last successful
  ///   fetch nothing more is done, after it the server is asked again
  ///   (bypassing the response cache, whose replay would revert edits).
  ///
  /// Each resource is fetched concurrently. Failures (including exceptions
  /// thrown by the [transportDelegate]) mark the resource as errored, and
  /// results that land after the route changed are not reported as errors.
  Future<void> fetchDeclarativeResources(
    List<String> resourceIds, {
    bool forceRefetch = false,
  }) async {
    if (_disposed || resourceIds.isEmpty) {
      return;
    }
    final delegate = transportDelegate;
    if (delegate == null) {
      return;
    }
    final isTrusted = stateStore.isRouteTrusted;
    final epoch = _routeEpoch;
    final pending = <Future<void>>[];
    for (final resourceId in resourceIds.toSet()) {
      if (_disposed || stateStore.isDisposed || resourceId.isEmpty) {
        continue;
      }
      final resolvedUrl = stateStore.resolveRegisteredResourceUrl(resourceId);
      if (resolvedUrl == null || resolvedUrl.isEmpty) {
        continue;
      }
      if (!_isOutboundRpcAllowed(resolvedUrl, isTrusted: isTrusted)) {
        debugPrint(
          'ActionDispatcher: declarative resource "$resourceId" blocked '
          'by route or MCP App connectDomains policy.',
        );
        continue;
      }
      if (!forceRefetch &&
          stateStore.getString('resource.$resourceId.status') == 'loading' &&
          stateStore.getString('resource.$resourceId.url') == resolvedUrl) {
        continue;
      }
      var force = forceRefetch;
      if (!forceRefetch && stateStore.hydrateEntitySetFromArena(resourceId)) {
        final last = _resourceFetchedAt[resourceId];
        final staleTimeMs = stateStore.resourceStaleTimeMs(resourceId);
        final fresh =
            last != null &&
            last.url == resolvedUrl &&
            staleTimeMs > 0 &&
            DateTime.now().millisecondsSinceEpoch - last.atMs < staleTimeMs;
        if (fresh) {
          continue;
        }
        force = true;
      }
      pending.add(
        _fetchOneDeclarativeResource(
          delegate: delegate,
          resourceId: resourceId,
          resolvedUrl: resolvedUrl,
          forceRefetch: force,
          isTrusted: isTrusted,
          epoch: epoch,
        ),
      );
    }
    if (pending.isNotEmpty) {
      await Future.wait(pending);
    }
  }

  Future<void> _fetchOneDeclarativeResource({
    required TransportDelegate delegate,
    required String resourceId,
    required String resolvedUrl,
    required bool forceRefetch,
    required bool isTrusted,
    required int epoch,
  }) async {
    stateStore
      ..setString('resource.$resourceId.url', resolvedUrl)
      ..setResourceLoading(resourceId, isLoading: true);
    var ok = false;
    String? failure;
    try {
      ok = await delegate.fetchResource(
        FetchResourceCommandPayload(
          resourceId: resourceId,
          url: resolvedUrl,
          targetBinding: '',
          forceRefetch: forceRefetch,
          onSuccess: const <ClientCommand>[],
          onError: const <ClientCommand>[],
          errorStateKey: '',
        ),
        resolvedUrl: resolvedUrl,
        isTrusted: isTrusted,
      );
    } on Object catch (err) {
      failure = err.toString();
    }
    if (_disposed || stateStore.isDisposed || epoch != _routeEpoch) {
      return;
    }
    if (ok) {
      _resourceFetchedAt[resourceId] = (
        url: resolvedUrl,
        atMs: DateTime.now().millisecondsSinceEpoch,
      );
      // A delegate that reports success without applying a body would leave
      // the resource loading forever.
      if (stateStore.getString('resource.$resourceId.status') == 'loading') {
        stateStore.setResourceLoading(resourceId, isLoading: false);
      }
      return;
    }
    final currentErr = stateStore.getString('resource.$resourceId.error');
    stateStore.setResourceError(
      resourceId,
      failure ??
          ((currentErr != null && currentErr.isNotEmpty)
              ? currentErr
              : 'Failed to fetch resource $resourceId'),
    );
  }

  /// `COMMAND_TYPE_DIALOG`, matching iOS (`ActionDispatcher.swift`) and
  /// Android: a CUSTOM dialog (or an untyped one naming a node) toggles the
  /// node's overlay and its `modal.<id>.open` / `dialog.<id>.open` /
  /// `<id>_visible` / `dialog.<id>.modal` keys; an empty-target close with a
  /// presentation closes the top-most open dialog of that presentation
  /// (STATE_SEMANTICS.md §16); anything else is an imperative alert, confirm,
  /// or prompt.
  Future<void> _handleDialog(
    DialogCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    final title = p.titleExpr != null
        ? evaluateExpr(p.titleExpr, scope)
        : p.title;
    final message = p.messageExpr != null
        ? evaluateExpr(p.messageExpr, scope)
        : p.message;
    final hasType = p.dialogType != null;
    final targetId = p.targetNodeId;
    if (targetId.isEmpty && !p.open) {
      if (p.presentation != 0) {
        _closeTopMostDialog(p.presentation, isTrusted);
        return;
      }
      if (!hasType && message.isEmpty && title.isEmpty) {
        onDialogRequest?.call(null);
        return;
      }
    }
    if (p.dialogType == 2 || (!hasType && targetId.isNotEmpty)) {
      final openStr = p.open ? 'true' : 'false';
      if (targetId.isNotEmpty) {
        if (p.open) {
          _openDialogs
            ..removeWhere((d) => d.nodeId == targetId)
            ..add((
              nodeId: targetId,
              presentation: p.presentation != 0 ? p.presentation : 1,
              stateKey: p.targetStateKey,
              bindingKey: p.targetBinding,
            ));
        } else {
          _openDialogs.removeWhere((d) => d.nodeId == targetId);
        }
        stateStore
          ..setString('modal.$targetId.open', openStr)
          ..setString('dialog.$targetId.open', openStr)
          ..setString('dialog.$targetId.modal', p.modal ? 'true' : 'false')
          ..writeGated(
            key: '${targetId}_visible',
            value: openStr,
            source: StateWriteSource.layoutCommand,
            isTrusted: isTrusted,
          );
        onCloseNodeDialog?.call(targetId, open: p.open);
      }
      for (final key in <String>{p.targetStateKey, p.targetBinding}) {
        if (key.isNotEmpty) {
          stateStore.writeGated(
            key: key,
            value: openStr,
            source: StateWriteSource.layoutCommand,
            isTrusted: isTrusted,
          );
        }
      }
      return;
    }
    if (!p.open) {
      onDialogRequest?.call(null);
      return;
    }
    final isConfirm = p.dialogType == 1;
    final resolvedTitle = title.isEmpty
        ? (isConfirm ? 'Confirm' : 'Alert')
        : title;
    // An untrusted route gets an in-canvas notice whose answer writes nothing
    // and runs nothing: an untrusted confirm cannot answer "OK" (iOS
    // `presentUntrustedDialogNotice`).
    onDialogRequest?.call(
      DialogRequest(
        dialogType: p.dialogType,
        title: resolvedTitle,
        message: message,
        confirmLabel: p.confirmLabel.isEmpty ? 'OK' : p.confirmLabel,
        cancelLabel: p.cancelLabel.isEmpty ? 'Cancel' : p.cancelLabel,
        targetNodeId: targetId,
        modal: p.modal,
        onConfirm: isTrusted ? p.onConfirm : const <ClientCommand>[],
        onCancel: isTrusted ? p.onCancel : const <ClientCommand>[],
        targetStateKey: isTrusted ? p.targetStateKey : '',
        rowScope: scope,
      ),
    );
  }

  /// Closes the most recently opened dialog of [presentation], resetting its
  /// target keys and open-state keys.
  void _closeTopMostDialog(int presentation, bool isTrusted) {
    final idx = _openDialogs.lastIndexWhere(
      (d) => d.presentation == presentation,
    );
    if (idx < 0) {
      return;
    }
    final target = _openDialogs.removeAt(idx);
    for (final key in <String>{target.stateKey, target.bindingKey}) {
      if (key.isNotEmpty) {
        stateStore.writeGated(
          key: key,
          value: 'false',
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
    }
    stateStore
      ..setString('modal.${target.nodeId}.open', 'false')
      ..setString('dialog.${target.nodeId}.open', 'false')
      ..writeGated(
        key: '${target.nodeId}_visible',
        value: 'false',
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    onCloseNodeDialog?.call(target.nodeId, open: false);
  }

  void _handleFocus(FocusNodeCommandPayload p, Uint8List scope) {
    final target = _evaluateTargetId(p.targetNodeIdExpr, p.targetNodeId, scope);
    if (target.isEmpty) {
      return;
    }
    // The canonical focus contract shared with the core, Android, and iOS.
    // `select_all` is written unconditionally so one select-all focus does not
    // latch the key for every later focus.
    stateStore
      ..setString('sys.focus_target_id', target)
      ..setString('sys.focused_node_id', target)
      ..setString('sys.blur_target_id', '')
      ..setString('sys.focus.select_all', p.selectAll ? 'true' : 'false');
    onFocusNode?.call(target, focus: true, selectAll: p.selectAll);
  }

  void _handleBlur(BlurNodeCommandPayload p, Uint8List scope) {
    final target = _evaluateTargetId(p.targetNodeIdExpr, p.targetNodeId, scope);
    if (target.isEmpty) {
      onFocusNode?.call('', focus: false);
      return;
    }
    // The focus keys are cleared only while they still name the blurred node,
    // so a stale blur cannot clobber a focus that has already moved on.
    stateStore.setString('sys.blur_target_id', target);
    if (stateStore.getString('sys.focus_target_id') == target) {
      stateStore.setString('sys.focus_target_id', '');
    }
    if (stateStore.getString('sys.focused_node_id') == target) {
      stateStore.setString('sys.focused_node_id', '');
    }
    onFocusNode?.call(target, focus: false);
  }

  void _handleScrollNode(ScrollNodeCommandPayload p, Uint8List scope) {
    final target = _evaluateTargetId(p.targetNodeIdExpr, p.targetNodeId, scope);
    if (p.itemIndex != null ||
        (p.itemIndexExpr != null && p.itemIndexExpr!.rawProto.isNotEmpty)) {
      // Index scrolls (STATE_SEMANTICS.md §13): `item_index_expr` wins, with
      // `$event` in scope, and write no `scroll.<id>.*` keys.
      int? resolvedIndex;
      if (p.itemIndexExpr != null && p.itemIndexExpr!.rawProto.isNotEmpty) {
        final parsed = double.tryParse(evaluateExpr(p.itemIndexExpr, scope));
        if (parsed != null && parsed.isFinite) {
          resolvedIndex = parsed.toInt();
        }
      } else {
        resolvedIndex = p.itemIndex;
      }
      if (resolvedIndex == null) {
        return;
      }
      onScrollNodeItem?.call(
        target,
        itemIndex: resolvedIndex,
        align: p.align,
        animated: p.animated,
        autoAdvanceIntervalMs: p.autoAdvanceIntervalMs,
        autoAdvanceLoop: p.autoAdvanceLoop,
        autoAdvanceCancelOnInteraction: p.autoAdvanceCancelOnInteraction,
        durationMs: p.durationMs,
      );
      return;
    }
    final hasAxisExpr =
        (p.xExpr != null && p.xExpr!.rawProto.isNotEmpty) ||
        (p.yExpr != null && p.yExpr!.rawProto.isNotEmpty);
    final hasAxisLiteral =
        p.x != 0.0 || p.y != 0.0 || p.deltaX != 0.0 || p.deltaY != 0.0;
    if (p.autoAdvanceIntervalMs > 0 ||
        (p.align.isNotEmpty && !hasAxisExpr && !hasAxisLiteral)) {
      onScrollNodeItem?.call(
        target,
        itemIndex: null,
        align: p.align,
        animated: p.animated,
        autoAdvanceIntervalMs: p.autoAdvanceIntervalMs,
        autoAdvanceLoop: p.autoAdvanceLoop,
        autoAdvanceCancelOnInteraction: p.autoAdvanceCancelOnInteraction,
        durationMs: p.durationMs,
      );
      return;
    }
    double? evalAxis(ClientExpr? expr) {
      if (expr == null || expr.rawProto.isEmpty) {
        return null;
      }
      final v = double.tryParse(evaluateExpr(expr, scope));
      return (v != null && v.isFinite) ? v : 0.0;
    }

    final evalX = evalAxis(p.xExpr);
    final evalY = evalAxis(p.yExpr);
    final relative = p.relative;
    final x = relative ? (evalX ?? p.deltaX) : (evalX ?? p.x);
    final y = relative ? (evalY ?? p.deltaY) : (evalY ?? p.y);
    if (target.isNotEmpty) {
      stateStore
        ..setString('scroll.$target.x', '$x')
        ..setString('scroll.$target.y', '$y');
    }
    onScrollNode?.call(
      target,
      x: x,
      y: y,
      relative: relative,
      animated: p.animated,
      durationMs: p.durationMs,
    );
  }

  static const List<String> _mediaCommandNames = <String>[
    'play',
    'pause',
    'stop',
    'seek',
    'setMuted',
    'setVolume',
    'setPlaybackRate',
    'togglePlay',
    'toggleMute',
    'seekRelative',
    'enterFullscreen',
    'exitFullscreen',
    'toggleFullscreen',
    'enterPip',
    'exitPip',
    'requestRemotePlayback',
  ];

  /// `COMMAND_TYPE_MEDIA_CONTROL`: records `media.<id>.*` state the same way as
  /// Android and iOS, then hands the command to [onMediaControl].
  void _handleMediaControl(MediaControlCommandPayload p, Uint8List scope) {
    final target = _evaluateTargetId(p.targetNodeIdExpr, p.targetNodeId, scope);
    if (target.isEmpty) {
      return;
    }
    double number(ClientExpr? expr, double fallback, {bool positive = false}) {
      if (expr == null || expr.rawProto.isEmpty) {
        return fallback;
      }
      final v = double.tryParse(evaluateExpr(expr, scope));
      return (v != null && v.isFinite && (!positive || v > 0)) ? v : fallback;
    }

    final seek = number(p.seekTimeSecondsExpr, p.seekTimeSeconds);
    final mutedExpr = p.mutedExpr;
    final muted = (mutedExpr != null && mutedExpr.rawProto.isNotEmpty)
        ? <String>{
            'true',
            '1',
          }.contains(evaluateExpr(mutedExpr, scope).trim().toLowerCase())
        : p.muted;
    final volume = number(p.volumeExpr, p.volume);
    final rate = number(p.playbackRateExpr, p.playbackRate, positive: true);
    final command = (p.command >= 0 && p.command < _mediaCommandNames.length)
        ? _mediaCommandNames[p.command]
        : 'play';
    final prefix = 'media.$target.';
    bool flag(String key) => stateStore.getString('$prefix$key') == 'true';
    stateStore.setString('${prefix}command', command);
    switch (p.command) {
      case 0:
        stateStore.setString('${prefix}playing', 'true');
      case 1:
        stateStore.setString('${prefix}playing', 'false');
      case 2:
        stateStore
          ..setString('${prefix}playing', 'false')
          ..setString('${prefix}time', '0.0')
          ..setString('${prefix}currentTime', '0.0');
      case 3:
        final time = _float32String(seek);
        stateStore
          ..setString('${prefix}seekTimeSeconds', time)
          ..setString('${prefix}time', time);
      case 4:
        stateStore.setString('${prefix}muted', muted ? 'true' : 'false');
      case 5:
        stateStore.setString('${prefix}volume', _float32String(volume));
      case 6:
        stateStore.setString(
          '${prefix}playbackRate',
          _float32String(rate.clamp(0.25, 4.0)),
        );
      case 7:
        stateStore.setString(
          '${prefix}playing',
          flag('playing') ? 'false' : 'true',
        );
      case 8:
        stateStore.setString(
          '${prefix}muted',
          flag('muted') ? 'false' : 'true',
        );
      case 9:
        final current =
            double.tryParse(
              stateStore.getString('${prefix}currentTime') ?? '',
            ) ??
            double.tryParse(stateStore.getString('${prefix}time') ?? '') ??
            0.0;
        final time = _float32String(math.max(0.0, current + seek));
        stateStore
          ..setString('${prefix}time', time)
          ..setString('${prefix}currentTime', time);
      case 10:
        stateStore.setString('${prefix}fullscreen', 'true');
      case 11:
        stateStore.setString('${prefix}fullscreen', 'false');
      case 12:
        stateStore.setString(
          '${prefix}fullscreen',
          flag('fullscreen') ? 'false' : 'true',
        );
      case 13:
        stateStore.setString('${prefix}pip', 'true');
      case 14:
        stateStore.setString('${prefix}pip', 'false');
      case 15:
        stateStore.setString('${prefix}remote', 'true');
    }
    onMediaControl?.call(
      target,
      command,
      seekTimeSeconds: seek,
      muted: muted,
      volume: volume,
      playbackRate: rate,
    );
  }

  static const int _shareMaxFilesTrusted = 16;
  static const int _shareMaxFilesUntrusted = 4;
  static const int _shareMaxBytesTrusted = 50 * 1024 * 1024;
  static const int _shareMaxBytesUntrusted = 4 * 1024 * 1024;

  static const Map<String, String> _shareMimeExtensions = <String, String>{
    'image/png': '.png',
    'image/jpeg': '.jpg',
    'image/jpg': '.jpg',
    'image/gif': '.gif',
    'image/webp': '.webp',
    'image/avif': '.avif',
    'image/svg+xml': '.svg',
    'image/heic': '.heic',
    'application/pdf': '.pdf',
    'text/csv': '.csv',
    'text/plain': '.txt',
    'application/json': '.json',
    'text/html': '.html',
    'audio/mpeg': '.mp3',
    'video/mp4': '.mp4',
    'application/zip': '.zip',
  };

  static final RegExp _shareSchemeRe = RegExp(r'^([a-zA-Z][a-zA-Z0-9+.-]*):');
  static final RegExp _shareIllegalNameCharsRe = RegExp(
    r'[\x00-\x1f\x7f:*?"<>|]',
  );
  static final RegExp _shareTrimDotsRe = RegExp(r'^[\s.]+|[\s.]+$');

  static String _sanitizeShareFilename(
    String raw,
    String mimeType,
    Set<String> usedNames,
  ) {
    final segments = raw.split(RegExp(r'[\\/]+')).where((s) => s.isNotEmpty);
    var base = segments.isEmpty ? '' : segments.last;
    base = base
        .replaceAll(_shareIllegalNameCharsRe, '')
        .replaceAll(_shareTrimDotsRe, '');
    final normMime = mimeType.split(';').first.trim().toLowerCase();
    final ext = _shareMimeExtensions[normMime] ?? '';
    if (base.isEmpty) {
      base = 'file$ext';
    } else if (!base.contains('.') && ext.isNotEmpty) {
      base = '$base$ext';
    }
    if (base.length > 120) {
      final dot = base.lastIndexOf('.');
      if (dot > 0 && base.length - dot <= 12) {
        final suffix = base.substring(dot);
        base = base.substring(0, 120 - suffix.length) + suffix;
      } else {
        base = base.substring(0, 120);
      }
    }
    var candidate = base;
    var n = 2;
    while (!usedNames.add(candidate.toLowerCase())) {
      final dot = base.lastIndexOf('.');
      candidate = dot > 0
          ? '${base.substring(0, dot)}_$n${base.substring(dot)}'
          : '${base}_$n';
      n++;
    }
    return candidate;
  }

  static Uint8List? _decodeBase64Flexible(String raw) {
    final clean = raw
        .replaceAll(RegExp(r'\s+'), '')
        .replaceAll('-', '+')
        .replaceAll('_', '/');
    if (clean.isEmpty) {
      return Uint8List(0);
    }
    if (clean.length % 4 == 1) {
      return null;
    }
    final rem = clean.length % 4;
    final padded = rem == 2
        ? '$clean=='
        : rem == 3
        ? '$clean='
        : clean;
    try {
      return Uint8List.fromList(base64.decode(padded));
    } on FormatException {
      return null;
    }
  }

  static ({Uint8List bytes, String? inferredMime})? _decodeShareDataString(
    String raw,
    int maxBytes,
  ) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty) {
      return null;
    }
    if (trimmed.length > maxBytes * 2 + 256) {
      return null;
    }
    Uint8List? decoded;
    String? inferredMime;
    if (trimmed.length >= 5 &&
        trimmed.substring(0, 5).toLowerCase() == 'data:') {
      final comma = trimmed.indexOf(',');
      if (comma < 0) {
        return null;
      }
      final meta = trimmed.substring(5, comma);
      final payload = trimmed.substring(comma + 1);
      var isBase64 = false;
      final parts = meta.split(';');
      for (var i = 0; i < parts.length; i++) {
        final p = parts[i].trim();
        if (i == 0 && p.contains('/')) {
          inferredMime = p;
        } else if (p.toLowerCase() == 'base64') {
          isBase64 = true;
        }
      }
      if (isBase64) {
        decoded = _decodeBase64Flexible(payload);
      } else {
        try {
          decoded = Uint8List.fromList(
            utf8.encode(Uri.decodeComponent(payload)),
          );
        } on ArgumentError {
          decoded = Uint8List.fromList(utf8.encode(payload));
        }
      }
    } else {
      decoded = _decodeBase64Flexible(trimmed);
    }
    if (decoded == null || decoded.length > maxBytes) {
      return null;
    }
    return (bytes: decoded, inferredMime: inferredMime);
  }

  static bool _hasDisallowedShareUrlScheme(String rawUrl) {
    final m = _shareSchemeRe.firstMatch(rawUrl.trim());
    if (m == null) {
      return false;
    }
    final scheme = (m.group(1) ?? '').toLowerCase();
    return scheme != 'http' && scheme != 'https';
  }

  bool _isInsecureUntrustedShareUrl(String rawUrl) {
    final trimmed = rawUrl.trim();
    Uri? parsed = Uri.tryParse(trimmed);
    if (parsed == null) {
      return true;
    }
    if (!parsed.hasScheme) {
      final base = baseUri ?? Uri.tryParse(currentOrigin);
      if (base != null && base.hasScheme) {
        parsed = base.resolveUri(parsed);
      }
    }
    if (!parsed.hasScheme) {
      return false;
    }
    final scheme = parsed.scheme.toLowerCase();
    if (scheme == 'https') {
      return false;
    }
    if (scheme == 'http') {
      final host = parsed.host.toLowerCase();
      return host != 'localhost' && host != '127.0.0.1' && host != '::1';
    }
    return true;
  }

  /// `COMMAND_TYPE_SHARE`: an untrusted route may open the share sheet only
  /// for a user gesture, and opening it uses the gesture up (`navigator.share`).
  Future<void> _handleShare(
    ShareCommandPayload p,
    Uint8List scope,
    bool isTrusted,
  ) async {
    final trusted = isTrusted && !isMcpAppGuest;
    if (!trusted && !_consumeUserActivation()) {
      debugPrint(
        '[SecurityError] share on an untrusted route needs a user gesture',
      );
      return;
    }
    String eval(ClientExpr? expr, String fallback) =>
        expr != null && expr.rawProto.isNotEmpty
        ? evaluateExpr(expr, scope)
        : fallback;
    final dialogTitle = eval(p.dialogTitleExpr, p.dialogTitle);
    if (dialogTitle.isNotEmpty) {
      stateStore.setString('sys.share.last_dialog_title', dialogTitle);
    }
    final title = eval(p.titleExpr, p.title);
    final text = eval(p.textExpr, p.text);
    final url = eval(p.urlExpr, p.url);
    if (p.blobId.isNotEmpty && !trusted) {
      debugPrint(
        '[SecurityError] sharing blobs is only available on trusted routes',
      );
      return;
    }
    if (p.files.isNotEmpty || p.blobId.isNotEmpty) {
      final maxFiles = trusted
          ? _shareMaxFilesTrusted
          : _shareMaxFilesUntrusted;
      final maxTotalBytes = trusted
          ? _shareMaxBytesTrusted
          : _shareMaxBytesUntrusted;
      final usedNames = <String>{};
      final resolvedFiles = <ShareFileData>[];
      var totalBytes = 0;

      if (p.blobId.isNotEmpty && AetherBlobRegistry.isValidBlobId(p.blobId)) {
        final owner = _blobOwner(isTrusted: true);
        final handle = AetherBlobRegistry.instance.stat(
          stateStore,
          p.blobId,
          owner: owner,
        );
        if (handle != null &&
            handle.byteLength <= maxTotalBytes &&
            resolvedFiles.length < maxFiles) {
          final blobBytes = await AetherBlobRegistry.instance.read(
            stateStore,
            p.blobId,
            owner: owner,
          );
          if (blobBytes != null && blobBytes.length <= maxTotalBytes) {
            final safeName = _sanitizeShareFilename(
              handle.name.isEmpty ? 'blob' : handle.name,
              handle.mimeType,
              usedNames,
            );
            totalBytes += blobBytes.length;
            resolvedFiles.add(
              ShareFileData(
                filename: safeName,
                mimeType: handle.mimeType,
                data: blobBytes,
                dataText: '',
                url: '',
              ),
            );
          }
        }
      }

      for (final f in p.files.take(
        math.max(0, maxFiles - resolvedFiles.length),
      )) {
        final remaining = maxTotalBytes - totalBytes;
        if (remaining <= 0) {
          break;
        }
        final rawName = eval(f.filenameExpr, f.filename);
        var mimeType = eval(f.mimeTypeExpr, f.mimeType).trim();
        final dataText = f.dataExpr != null ? eval(f.dataExpr, '') : '';
        final rawFileUrl = eval(f.urlExpr, f.url).trim();

        var bytes = Uint8List(0);
        var resolvedUrl = '';
        if (f.data.isNotEmpty) {
          if (f.data.length > remaining) {
            continue;
          }
          bytes = f.data;
        } else if (dataText.isNotEmpty) {
          final decoded = _decodeShareDataString(dataText, remaining);
          if (decoded == null) {
            continue;
          }
          bytes = decoded.bytes;
          if (mimeType.isEmpty && decoded.inferredMime != null) {
            mimeType = decoded.inferredMime!;
          }
        } else if (rawFileUrl.isNotEmpty) {
          if (rawFileUrl.length >= 5 &&
              rawFileUrl.substring(0, 5).toLowerCase() == 'data:') {
            final decoded = _decodeShareDataString(rawFileUrl, remaining);
            if (decoded == null) {
              continue;
            }
            bytes = decoded.bytes;
            if (mimeType.isEmpty && decoded.inferredMime != null) {
              mimeType = decoded.inferredMime!;
            }
          } else {
            if (_hasDisallowedShareUrlScheme(rawFileUrl)) {
              debugPrint(
                '[SecurityError] Blocked share file URL with disallowed scheme',
              );
              continue;
            }
            if (!trusted) {
              if (!_isOutboundRpcAllowed(rawFileUrl, isTrusted: false)) {
                debugPrint(
                  '[SecurityError] Blocked share file URL by route policy',
                );
                continue;
              }
              if (_isInsecureUntrustedShareUrl(rawFileUrl)) {
                debugPrint(
                  '[SecurityError] Blocked plain-http share file URL on untrusted route',
                );
                continue;
              }
            }
            resolvedUrl = rawFileUrl;
          }
        } else {
          continue;
        }

        if (mimeType.isEmpty) {
          mimeType = 'application/octet-stream';
        }
        final safeName = _sanitizeShareFilename(rawName, mimeType, usedNames);
        totalBytes += bytes.length;
        resolvedFiles.add(
          ShareFileData(
            filename: safeName,
            mimeType: mimeType,
            data: bytes,
            dataText: '',
            url: resolvedUrl,
          ),
        );
      }

      if (resolvedFiles.isNotEmpty) {
        final filesHandler = shareFilesHandler;
        if (filesHandler != null) {
          try {
            await filesHandler(
              title: title,
              text: text,
              url: url,
              dialogTitle: dialogTitle,
              files: resolvedFiles,
            );
          } on Object catch (err) {
            debugPrint('ActionDispatcher: share files failed: $err');
          }
          return;
        }
      }
      if (text.isEmpty && url.isEmpty) {
        return;
      }
    }
    final handler = shareHandler;
    if (handler == null) {
      return;
    }
    try {
      await handler(title: title, text: text, url: url);
    } on Object catch (err) {
      debugPrint('ActionDispatcher: share failed: $err');
    }
  }

  static const List<String> _cameraActionNames = <String>[
    'scan_qr',
    'capture_photo',
    'pick_image',
    'request_permission',
  ];

  /// `COMMAND_TYPE_CAMERA`: blocked on untrusted routes; otherwise records the
  /// `sys.camera.*` keys and runs exactly one continuation once
  /// [cameraHandler] answers (`CameraUnavailable` without one).
  Future<void> _handleCamera(
    CameraCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    if (!isTrusted || isMcpAppGuest) {
      debugPrint('[SecurityError] camera action is blocked on untrusted route');
      return;
    }
    final action = (p.action >= 0 && p.action < _cameraActionNames.length)
        ? _cameraActionNames[p.action]
        : 'scan_qr';
    final facing = switch (p.facing) {
      1 => 'back',
      2 => 'front',
      _ => 'default',
    };
    stateStore
      ..setString('sys.camera.action', action)
      ..setString('sys.camera.facing', facing)
      ..setString('sys.camera.quality', _float32String(p.quality))
      ..setString(
        'sys.camera.allow_editing',
        p.allowEditing ? 'true' : 'false',
      );
    final handler = cameraHandler;
    ({bool ok, String value}) result;
    if (handler == null) {
      result = (ok: false, value: 'CameraUnavailable');
    } else {
      try {
        result = await handler(
          action,
          facing: facing,
          quality: p.quality,
          allowEditing: p.allowEditing,
        );
      } on Object catch (err) {
        result = (ok: false, value: err.toString());
      }
    }
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    if (result.ok) {
      for (final key in <String>{p.targetStateKey, p.targetBinding}) {
        if (key.isNotEmpty) {
          stateStore.setString(key, result.value);
        }
      }
      await _runNested(p.onSuccess, scope, isTrusted, depth, context);
    } else {
      if (p.errorStateKey.isNotEmpty) {
        stateStore.setString(p.errorStateKey, result.value);
      }
      await _runNested(p.onError, scope, isTrusted, depth, context);
    }
  }

  /// `COMMAND_TYPE_SERIALIZE_FORM`: writes the form's fields
  /// ([formDataCollector]) as a deterministic JSON object to `target_binding`
  /// (default `$form`) and `target_state_key`, both through the trust gate.
  void _handleSerializeForm(SerializeFormCommandPayload p, bool isTrusted) {
    final data =
        formDataCollector?.call(p.formNodeId) ?? const <String, String>{};
    final sortedKeys = data.keys.toList()..sort();
    final json = jsonEncode(<String, String>{
      for (final k in sortedKeys) k: data[k]!,
    });
    final binding = p.targetBinding.isEmpty ? r'$form' : p.targetBinding;
    for (final key in <String>{binding, p.targetStateKey}) {
      if (key.isNotEmpty) {
        stateStore.writeGated(
          key: key,
          value: json,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
    }
  }

  /// `COMMAND_TYPE_SET_LOCALE`: an invalid tag, or an expression resolving to
  /// nothing, is ignored; a valid tag is published to `sys.locale` and its
  /// direction to `sys.dir` right away; `locale: ""` resets to the device
  /// locale.
  void _handleSetLocale(SetLocaleCommandPayload p, Uint8List scope) {
    var rawTag = p.locale;
    final expr = p.localeExpr;
    if (expr != null && expr.rawProto.isNotEmpty) {
      final evaluated = evaluateExpr(expr, scope).trim();
      if (evaluated.isEmpty || evaluated == 'null') {
        return;
      }
      rawTag = evaluated;
    }
    final trimmed = rawTag.trim();
    if (trimmed.isNotEmpty && !isValidBcp47LanguageTag(trimmed)) {
      return;
    }
    final effective = trimmed.isNotEmpty
        ? canonicalBcp47LanguageTag(trimmed)
        : (stateStore.getString('sys.deviceLocale') ?? '');
    if (effective.isNotEmpty) {
      stateStore.beginBatch();
      try {
        stateStore
          ..setString('sys.locale', effective)
          ..setString('sys.dir', isRtlLanguageTag(effective) ? 'rtl' : 'ltr');
      } finally {
        stateStore.commitBatch();
      }
    }
    // An `<McpApp>` guest may only change its own locale, never the host's.
    if (!isMcpAppGuest) {
      onLocaleChanged?.call(effective);
    }
  }

  /// `COMMAND_TYPE_AUTH` (STATE_SEMANTICS.md §22): refused on untrusted
  /// routes; `SIGN_IN` / `SWITCH_ACCOUNT` use up the user gesture; without an
  /// [authHandler] only `on_error` runs with `$event.error = "unavailable"`.
  Future<void> _handleAuth(
    AuthCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    if (!isTrusted || isMcpAppGuest) {
      debugPrint('AUTH: refused on untrusted route');
      return;
    }
    Future<void> run(List<ClientCommand> commands, String? errorCode) =>
        _runNested(
          commands,
          errorCode == null
              ? scope
              : _scopeWithEvent(scope, <String, String>{'error': errorCode}),
          isTrusted,
          depth,
          context,
        );
    final needsGesture = p.op == 0 || p.op == 2;
    if (needsGesture && !_consumeUserActivation()) {
      await run(p.onError, 'user_activation_required');
      return;
    }
    final handler = authHandler;
    if (handler == null) {
      await run(p.onError, 'unavailable');
      return;
    }
    final accountIdExpr = p.accountIdExpr;
    final accountId = accountIdExpr != null && accountIdExpr.rawProto.isNotEmpty
        ? evaluateExpr(accountIdExpr, scope)
        : p.accountId;
    String? error;
    try {
      error = await handler(
        op: p.op,
        accountId: accountId,
        loginHint: p.loginHint,
      );
    } on Object catch (err) {
      error = err.toString();
    }
    if (_disposed) {
      return;
    }
    await run(error == null ? p.onSuccess : p.onError, error);
  }

  /// `COMMAND_TYPE_NOTIFICATIONS` (STATE_SEMANTICS.md §25): refused on
  /// untrusted routes; `REQUEST_PERMISSION` uses up the user gesture; without a
  /// [notificationsHandler] only `on_error` runs with
  /// `$event.error = "unavailable"`.
  Future<void> _handleNotifications(
    NotificationsCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    if (!isTrusted || isMcpAppGuest) {
      debugPrint('NOTIFICATIONS: refused on untrusted route');
      return;
    }
    Future<void> run(List<ClientCommand> commands, String? errorCode) =>
        _runNested(
          commands,
          errorCode == null
              ? scope
              : _scopeWithEvent(scope, <String, String>{'error': errorCode}),
          isTrusted,
          depth,
          context,
        );
    if (p.op == 0 && !_consumeUserActivation()) {
      await run(p.onError, 'user_activation_required');
      return;
    }
    final handler = notificationsHandler;
    if (handler == null) {
      await run(p.onError, 'unavailable');
      return;
    }
    String? error;
    try {
      error = await handler(p.op);
    } on Object catch (err) {
      error = err.toString();
    }
    if (_disposed) {
      return;
    }
    await run(error == null ? p.onSuccess : p.onError, error);
  }

  /// [scope] with [fields] bound as `$event`: a serialized
  /// `LiteralStruct {"$event": {...}}` appended to the row scope, which
  /// protobuf map merging lets win (Android / iOS `InteractionEvent`). Values may
  /// be strings, booleans, numbers, or nested string-keyed maps.
  static Uint8List _scopeWithEvent(
    Uint8List scope,
    Map<String, Object?> fields,
  ) {
    final entry = _lenField(1, <int>[
      ..._lenField(1, utf8.encode(r'$event')),
      ..._lenField(2, _lenField(6, _encodeStructFields(fields))),
    ]);
    return Uint8List.fromList(<int>[...scope, ...entry]);
  }

  /// The map entries of a `LiteralStruct` for [fields].
  static Uint8List _encodeStructFields(Map<String, Object?> fields) {
    final out = BytesBuilder();
    for (final entry in fields.entries) {
      final value = _encodeLiteralValue(entry.value);
      if (value == null) {
        continue;
      }
      out.add(
        _lenField(1, <int>[
          ..._lenField(1, utf8.encode(entry.key)),
          ..._lenField(2, value),
        ]),
      );
    }
    return out.takeBytes();
  }

  /// A `LiteralValue` (string 1, double 2, bool 3, struct 6) for [value].
  static Uint8List? _encodeLiteralValue(Object? value) {
    switch (value) {
      case final String s:
        return _lenField(1, utf8.encode(s));
      case final bool b:
        return Uint8List.fromList(<int>[(3 << 3) | 0, if (b) 1 else 0]);
      case final num n:
        final bits = ByteData(8)..setFloat64(0, n.toDouble(), Endian.little);
        return Uint8List.fromList(<int>[
          (2 << 3) | 1,
          ...bits.buffer.asUint8List(),
        ]);
      case final Map<String, Object?> m:
        return _lenField(6, _encodeStructFields(m));
    }
    return null;
  }

  static Uint8List _lenField(int field, List<int> bytes) {
    final out = BytesBuilder()
      ..add(_varint((field << 3) | 2))
      ..add(_varint(bytes.length))
      ..add(bytes);
    return out.takeBytes();
  }

  static List<int> _varint(int value) {
    final out = <int>[];
    var v = value;
    while (v >= 0x80) {
      out.add((v & 0x7F) | 0x80);
      v >>= 7;
    }
    out.add(v);
    return out;
  }

  /// The `sys.haptic.last_type` spelling of a `HapticPattern` (STATE_SEMANTICS.md
  /// §24).
  static String _hapticTypeName(int pattern) => switch (pattern) {
    0 => 'selection',
    1 => 'light',
    2 => 'medium',
    3 => 'heavy',
    4 => 'success',
    5 => 'warning',
    6 => 'error',
    _ => 'custom',
  };

  /// The shortest decimal text that round-trips [value] as a 32-bit float,
  /// spelled like Swift's `String(Float)` / Kotlin's `Float.toString()`
  /// (`42.5`, `0.75`, `85.0`), which Android and iOS write for float fields.
  static String _float32String(double value) {
    final box = Float32List(1)..[0] = value;
    final target = box[0];
    if (!target.isFinite) {
      return target.toString();
    }
    for (var precision = 1; precision <= 9; precision++) {
      final parsed = double.parse(target.toStringAsPrecision(precision));
      box[0] = parsed;
      if (box[0] == target) {
        return parsed.toString();
      }
    }
    return target.toString();
  }

  Future<void> _handleHaptic(HapticCommandPayload p) async {
    final intensity = p.intensity;
    switch (p.pattern) {
      case 1:
        await HapticFeedback.lightImpact();
      case 2:
        await HapticFeedback.mediumImpact();
      case 3:
        await HapticFeedback.heavyImpact();
      default:
        if (intensity >= 0.75) {
          await HapticFeedback.heavyImpact();
        } else if (intensity >= 0.4) {
          await HapticFeedback.mediumImpact();
        } else if (intensity > 0.0) {
          await HapticFeedback.lightImpact();
        } else {
          await HapticFeedback.selectionClick();
        }
    }
  }

  Future<void> _handleClipboard(
    ClipboardCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    // `ClipboardParams.Action`: 0 = READ, 1 = WRITE. Same policy as Android
    // and iOS (STATE_SEMANTICS.md §6): an untrusted route may never read the
    // clipboard, and may write it only right after a user gesture, at most
    // `maxClipboardSize` UTF-16 code units, refused whole (never truncated).
    final isRead = p.action == 0;
    final textToCopy = isRead
        ? ''
        : (p.textExpr != null ? evaluateExpr(p.textExpr, scope) : p.text);
    String? refusal;
    // `<McpApp>` guests get the untrusted clipboard policy even when the
    // resolver marked them trusted.
    if (!isTrusted || isMcpAppGuest) {
      if (isRead) {
        refusal = 'clipboard.readText is blocked on untrusted route';
      } else if (!_userActivation) {
        refusal =
            'clipboard.writeText on an untrusted route needs a user gesture';
      } else if (textToCopy.length > SecurityConstants.maxClipboardSize) {
        refusal =
            'clipboard.writeText on an untrusted route is limited to '
            '${SecurityConstants.maxClipboardSize} characters';
      }
    }
    if (refusal != null) {
      debugPrint('[SecurityError] $refusal');
      if (p.errorStateKey.isNotEmpty) {
        stateStore.writeGated(
          key: p.errorStateKey,
          value: refusal,
          source: StateWriteSource.layoutCommand,
          isTrusted: isTrusted,
        );
      }
      if (p.onError.isNotEmpty) {
        await dispatchCommands(
          p.onError,
          rowScope: scope,
          isTrusted: isTrusted,
          depth: depth + 1,
          context: context,
        );
      }
      return;
    }
    if (!isRead) {
      await Clipboard.setData(ClipboardData(text: textToCopy));
      if (p.onSuccess.isNotEmpty) {
        await dispatchCommands(
          p.onSuccess,
          rowScope: scope,
          isTrusted: isTrusted,
          depth: depth + 1,
          context: context,
        );
      }
    } else {
      final data = await Clipboard.getData(Clipboard.kTextPlain);
      final pasted = data?.text ?? '';
      for (final key in <String>[p.targetStateKey, p.targetBinding]) {
        if (key.isNotEmpty) {
          stateStore.writeGated(
            key: key,
            value: pasted,
            source: StateWriteSource.layoutCommand,
            isTrusted: isTrusted,
          );
        }
      }
      if (p.onSuccess.isNotEmpty) {
        await dispatchCommands(
          p.onSuccess,
          rowScope: scope,
          isTrusted: isTrusted,
          depth: depth + 1,
          context: context,
        );
      }
    }
  }

  Future<void> _handleInvokeHostFunction(
    InvokeHostFunctionCommandPayload p,
    Uint8List scope,
    bool isTrusted,
  ) async {
    if (isMcpAppGuest) {
      // A guest may only call `callTool`, which routes to the host's
      // `tools/call` bridge; every other host function is blocked.
      if (p.functionId != 'callTool') {
        debugPrint(
          '[SecurityError] MCP App guest blocked from host function '
          '"${p.functionId}".',
        );
        return;
      }
      final args = <String, String>{
        for (final entry in p.args.entries)
          entry.key: evaluateExpr(entry.value, scope),
      };
      final toolName = args['name'] ?? args['tool'] ?? '';
      final argsJson = args['arguments'] ?? args['args'] ?? '{}';
      if (toolName.isNotEmpty) {
        onGuestCallTool?.call(toolName, argsJson.isEmpty ? '{}' : argsJson);
      }
      return;
    }
    if (!isTrusted && p.functionId.startsWith('aether.')) {
      debugPrint(
        '[SecurityError] Reserved host function "${p.functionId}" is blocked '
        'on untrusted routes.',
      );
      return;
    }
    if (!_hostFunctions.containsKey(p.functionId) &&
        !_asyncHostFunctions.containsKey(p.functionId) &&
        !HostFunctionRegistry.isRegistered(p.functionId)) {
      if (p.functionId == 'router.reload') {
        reloadRouter();
      } else if (p.functionId == 'system.refresh') {
        refreshViewport();
      }
      return;
    }
    if (!hasHostFunction(p.functionId, isTrusted: isTrusted)) {
      return;
    }
    final evaluatedArgs = <String, String>{
      for (final entry in p.args.entries)
        entry.key: evaluateExpr(entry.value, scope),
    };
    final deltaBytes = await invokeHostFunctionDirect(
      p.functionId,
      instanceId: p.instanceId,
      args: evaluatedArgs,
      payload: _patchHostPayload(p.payloadType, p.payload, evaluatedArgs),
      payloadType: p.payloadType,
      isTrusted: isTrusted,
    );
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    if (deltaBytes != null && deltaBytes.isNotEmpty) {
      stateStore.applyDeltaBytes(
        deltaBytes,
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
  }

  /// The typed payload of message type [payloadType] with the [args] that name
  /// its fields written in (`c_aether_patch_host_payload`), so the handler
  /// reads one final message; [payload] as authored when the type has no
  /// registered schema or no arg names a field. The handler still receives
  /// every arg.
  static Uint8List _patchHostPayload(
    String payloadType,
    Uint8List payload,
    Map<String, String> args,
  ) {
    if (payloadType.isEmpty || args.isEmpty) {
      return payload;
    }
    final sb = StringBuffer();
    for (final entry in args.entries) {
      if (entry.key.isEmpty) {
        continue;
      }
      sb
        ..write(entry.key)
        ..write('\u0000')
        ..write(entry.value)
        ..write('\u0000');
    }
    final patched = withUtf8Bytes(
      payloadType,
      (typePtr, typeLen) => withNativeBytes(
        payload,
        (payloadPtr, payloadLen) => withUtf8Bytes(
          sb.toString(),
          (argsPtr, argsLen) => cBridgeReadOptionalBytes(
            (ob, bc) => core.c_aether_patch_host_payload(
              typePtr,
              typeLen,
              payloadPtr,
              payloadLen,
              argsPtr,
              argsLen,
              ob,
              bc,
            ),
            core.c_aether_read_result_bytes,
          ),
        ),
      ),
    );
    return patched ?? payload;
  }

  void _handleSetTimer(
    SetTimerCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
  ) {
    if (p.commands.isEmpty) {
      return;
    }
    final id = p.timerIdExpr != null
        ? evaluateExpr(p.timerIdExpr, scope)
        : p.timerId;
    final rawMs = p.intervalMsExpr != null
        ? (int.tryParse(evaluateExpr(p.intervalMsExpr, scope)) ?? p.intervalMs)
        : p.intervalMs;
    var intervalMs = clampedMilliseconds(rawMs);
    if (!isTrusted && intervalMs < SecurityConstants.minDelayMsUntrusted) {
      intervalMs = SecurityConstants.minDelayMsUntrusted;
    }
    if (id.isNotEmpty) {
      _namedTimers.remove(id)?.cancel();
    }
    if (p.repeat) {
      final timer = Timer.periodic(Duration(milliseconds: intervalMs), (t) {
        if (_disposed) {
          t.cancel();
          return;
        }
        unawaited(
          dispatchCommands(
            p.commands,
            rowScope: scope,
            isTrusted: isTrusted,
            depth: depth + 1,
          ),
        );
      });
      if (id.isNotEmpty) {
        _namedTimers[id] = timer;
      } else {
        _anonymousTimers.add(timer);
      }
    } else {
      late final Timer timer;
      timer = Timer(Duration(milliseconds: intervalMs), () {
        if (id.isNotEmpty) {
          _namedTimers.remove(id);
        } else {
          _anonymousTimers.remove(timer);
        }
        if (!_disposed) {
          unawaited(
            dispatchCommands(
              p.commands,
              rowScope: scope,
              isTrusted: isTrusted,
              depth: depth + 1,
            ),
          );
        }
      });
      if (id.isNotEmpty) {
        _namedTimers[id] = timer;
      } else {
        _anonymousTimers.add(timer);
      }
    }
  }

  Future<void> _handleForEach(
    ForEachCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    final listExpr = p.listExpr;
    if (listExpr == null ||
        listExpr.rawProto.isEmpty ||
        p.commands.isEmpty ||
        aotEnginePtr == 0) {
      return;
    }
    final scopesCursor = withNativeBytes(
      scope,
      (scopePtr, scopeLen) => withNativeBytes(
        listExpr.rawProto,
        (astPtr, astLen) => withUtf8Bytes(
          p.itemBinding,
          (itemPtr, itemLen) => withUtf8Bytes(
            p.indexBinding,
            (idxPtr, idxLen) => cBridgeReadBytes(
              (ob, bc) => core.c_aether_aot_row_scopes_for_each(
                aotEnginePtr,
                scopePtr,
                scopeLen,
                astPtr,
                astLen,
                itemPtr,
                itemLen,
                idxPtr,
                idxLen,
                ob,
                bc,
              ),
              core.c_aether_read_result_bytes,
            ),
          ),
        ),
      ),
    );
    if (scopesCursor.isEmpty) {
      return;
    }
    final cursor = UpbBinaryCursor(scopesCursor);
    final rawCount = cursor.readInt32();
    final count = math.min(
      math.max(0, rawCount),
      SecurityConstants.maxLoopIterations,
    );
    final rowScopes = List<Uint8List>.generate(
      count,
      (_) => cursor.readBytes(),
      growable: false,
    );
    await stateStore.runInBatch(() async {
      for (final iterScope in rowScopes) {
        await _runNested(p.commands, iterScope, isTrusted, depth, context);
      }
    });
  }

  Future<void> _handleLet(
    LetCommandPayload p,
    Uint8List scope,
    bool isTrusted,
    int depth,
    BuildContext? context,
  ) async {
    if (p.commands.isEmpty) {
      return;
    }
    var nextScope = scope;
    if (aotEnginePtr != 0) {
      for (final binding in p.bindings) {
        final expr = binding.valueExpr;
        if (binding.name.isEmpty || expr == null || expr.rawProto.isEmpty) {
          continue;
        }
        nextScope = withNativeBytes(
          nextScope,
          (scopePtr, scopeLen) => withUtf8Bytes(
            binding.name,
            (namePtr, nameLen) => withNativeBytes(
              expr.rawProto,
              (astPtr, astLen) => cBridgeReadBytes(
                (ob, bc) => core.c_aether_aot_row_scope_with_binding(
                  aotEnginePtr,
                  scopePtr,
                  scopeLen,
                  namePtr,
                  nameLen,
                  astPtr,
                  astLen,
                  ob,
                  bc,
                ),
                core.c_aether_read_result_bytes,
              ),
            ),
          ),
        );
      }
    }
    await _runNested(p.commands, nextScope, isTrusted, depth, context);
  }

  /// Runs [scriptPayload] in the sandbox. [rowScope] is the dispatching
  /// action's `Action.row_scope` (with `$event` merged in): its variables, a
  /// list row's item and index, are in scope for the script.
  Future<void> _evaluateSandboxedScript(
    String scriptPayload, {
    required bool isTrusted,
    String namespace = '',
    BuildContext? context,
    Uint8List? rowScope,
  }) async {
    final rpcJoined = allowedRpcs.map((r) => r.pattern).join('\x00');
    final effectiveNamespace = _effectiveScriptNamespace(
      isTrustedOverride: isTrusted,
      namespaceOverride: namespace,
    );
    final cursorBytes = withUtf8Bytes(
      scriptPayload,
      (scriptPtr, scriptLen) => withUtf8Bytes(
        effectiveNamespace,
        (nsPtr, nsLen) => withUtf8Bytes(
          rpcJoined,
          (rpcPtr, rpcLen) => withNativeBytes(
            rowScope ?? Uint8List(0),
            (scopePtr, scopeLen) => cBridgeReadOptionalBytes(
              (ob, bc) => core.c_aether_aot_evaluate_script_sandboxed(
                aotEnginePtr,
                scriptPtr,
                scriptLen,
                nsPtr,
                nsLen,
                isTrusted ? 1 : 0,
                rpcPtr,
                rpcLen,
                scopePtr,
                scopeLen,
                ob,
                bc,
              ),
              core.c_aether_read_result_bytes,
            ),
          ),
        ),
      ),
    );
    if (cursorBytes == null || cursorBytes.isEmpty) {
      _drainRouterCommands();
      onAfterGuestScript?.call();
      return;
    }
    final resp = ClientScriptExecutionResponse.read(
      UpbBinaryCursor(cursorBytes),
    );
    for (final call in resp.pluginCalls) {
      await _dispatchPluginCall(call, isTrusted: isTrusted, context: context);
    }
    _drainRouterCommands();
    onAfterGuestScript?.call();
  }

  /// Plugin request tags an `<McpApp>` guest may never use, even when the
  /// resolver marked it trusted: GoBack (3), RouterReload (4), SystemRefresh
  /// (5), Camera (7), Location (8), Biometric (9), FilePicker (18),
  /// SseSubscribe (21), HostInvoke (23), SecureStorageSet (29),
  /// SecureStorageHas (30), SecureStorageRemove (31), BlobStat (32),
  /// BlobRelease (33), and BlobUrl (34).
  static const Set<int> _guestBlockedPluginTags = <int>{
    3,
    4,
    5,
    7,
    8,
    9,
    18,
    21,
    23,
    29,
    30,
    31,
    32,
    33,
    34,
  };

  Future<void> _resolvePluginResult(
    Uint8List resultCursorBytes, {
    BuildContext? context,
  }) async {
    if (_disposed || aotEnginePtr == 0) {
      return;
    }
    final cursorBytes = withNativeBytes(
      resultCursorBytes,
      (ptr, len) => cBridgeReadOptionalBytes(
        (ob, bc) => core.c_aether_aot_resolve_plugin_result_cursor(
          aotEnginePtr,
          ptr,
          len,
          ob,
          bc,
        ),
        core.c_aether_read_result_bytes,
      ),
    );
    if (cursorBytes != null && cursorBytes.isNotEmpty) {
      final resp = ClientScriptExecutionResponse.read(
        UpbBinaryCursor(cursorBytes),
      );
      final isTrusted = stateStore.isRouteTrusted;
      for (final call in resp.pluginCalls) {
        await _dispatchPluginCall(call, isTrusted: isTrusted, context: context);
      }
    }
    _drainRouterCommands();
    onAfterGuestScript?.call();
  }

  Future<void> _handleFilePickerPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    if (!isTrusted) {
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            'SecurityError: File picker is blocked on untrusted routes',
          ),
          context: context,
        );
      }
      return;
    }
    final adapter = filePickerAdapter;
    if (adapter == null || _filePickerOpen) {
      stateStore.setString('sys.device.file_picker', 'unavailable');
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            _filePickerOpen ? 'A file picker is already open.' : 'No file picker is available. Install a filePickerAdapter on RuntimeController.',
          ),
          context: context,
        );
      }
      return;
    }
    final allowMultiple = call.filePickerMultiple ?? false;
    final mimeTypes = call.filePickerMimeTypes ?? const <String>[];
    _filePickerOpen = true;
    List<PickedFile>? picked;
    try {
      picked = await adapter(
        mimeTypes: mimeTypes,
        allowMultiple: allowMultiple,
      );
    } catch (e) {
      debugPrint('FilePicker adapter threw: $e');
      picked = null;
    } finally {
      _filePickerOpen = false;
    }
    if (_disposed) {
      return;
    }
    if (picked == null) {
      stateStore.setString('sys.device.file_picker', 'unavailable');
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            'No file picker is available. Install a filePickerAdapter on RuntimeController.',
          ),
          context: context,
        );
      }
      return;
    }
    final chosen = allowMultiple ? picked : picked.take(1).toList();
    stateStore.setString(
      'sys.device.file_picker',
      chosen.isEmpty ? 'cancelled' : 'picked',
    );
    if (chosen.isNotEmpty) {
      stateStore
        ..setString('sys.device.file_picker.uri', chosen.first.uri)
        ..setString('sys.device.file_picker.name', chosen.first.name);
    }
    if (cb.isNotEmpty) {
      if (call.filePickerReturnHandles == true) {
        if (isMcpAppGuest) {
          await _resolvePluginResult(
            ClientPluginResult.error(
              cb,
              'SecurityError: File picker is blocked on untrusted routes',
            ),
            context: context,
          );
          return;
        }
        if (chosen.isEmpty) {
          await _resolvePluginResult(
            ClientPluginResult.http(cb, 200, '[]'),
            context: context,
          );
          return;
        }
        final owner = _blobOwner(isTrusted: true);
        final created = <BlobHandle>[];
        try {
          for (final f in chosen) {
            final parsedUri = Uri.tryParse(f.uri);
            final File file;
            if (parsedUri != null && parsedUri.hasScheme) {
              if (parsedUri.scheme != 'file') {
                throw const FormatException(
                  'Unsupported picked file URI scheme',
                );
              }
              file = File.fromUri(parsedUri);
            } else {
              file = File(f.uri);
            }
            final handle = await AetherBlobRegistry.instance.registerFile(
              stateStore,
              file,
              mimeType: f.mimeType,
              name: f.name,
              owner: owner,
            );
            created.add(handle);
          }
          if (!_disposed) {
            await _resolvePluginResult(
              ClientPluginResult.http(
                cb,
                200,
                jsonEncode(created.map((h) => h.toJson()).toList()),
              ),
              context: context,
            );
          } else {
            for (final h in created) {
              AetherBlobRegistry.instance.release(
                stateStore,
                h.blobId,
                owner: owner,
              );
            }
          }
        } catch (e) {
          for (final h in created) {
            AetherBlobRegistry.instance.release(
              stateStore,
              h.blobId,
              owner: owner,
            );
          }
          if (!_disposed) {
            await _resolvePluginResult(
              ClientPluginResult.error(cb, e.toString()),
              context: context,
            );
          }
        }
        return;
      }
      await _resolvePluginResult(
        ClientPluginResult.files(
          cb,
          chosen.map((f) => (uri: f.uri, name: f.name)).toList(),
        ),
        context: context,
      );
    }
  }

  @visibleForTesting
  Future<void> dispatchPluginCallForTesting(
    ClientPluginCall call, {
    bool isTrusted = true,
  }) => _dispatchPluginCall(call, isTrusted: isTrusted);

  Future<void> _dispatchPluginCall(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    if (isMcpAppGuest && _guestBlockedPluginTags.contains(call.requestTag)) {
      debugPrint(
        '[SecurityError] MCP App guest blocked from plugin request '
        '${call.requestTag}.',
      );
      if (call.callbackId.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            call.callbackId,
            call.requestTag == 18
                ? 'SecurityError: File picker is blocked on untrusted routes'
                : 'SecurityError: Plugin request ${call.requestTag} is blocked for MCP App guests',
          ),
          context: context,
        );
      }
      return;
    }
    switch (call.requestTag) {
      case 6: // OpenUrl
        final url = call.url ?? '';
        if (isMcpAppGuest && url.isNotEmpty) {
          await _handleNavigate(
            NavigateCommandPayload(
              screenId: url,
              replace: false,
              historyDelta: 0,
              prefetchStrategy: 0,
              transition: 0,
            ),
            Uint8List(0),
            isTrusted,
            context,
          );
        }
      case 2: // Navigate
        final path = call.path ?? '';
        if (path.isNotEmpty) {
          await _handleNavigate(
            NavigateCommandPayload(
              screenId: path,
              replace: false,
              historyDelta: 0,
              prefetchStrategy: 0,
              transition: call.transition ?? 0,
            ),
            Uint8List(0),
            isTrusted,
            context,
          );
        }
      case 3: // GoBack
        if (popLocation()) {
          break;
        }
        if (routerPtr != 0 && core.c_aether_router_pop(routerPtr) != 0) {
          _drainRouterCommands();
        }
      case 4: // RouterReload
        reloadRouter();
      case 5: // SystemRefresh
        refreshViewport();
      case 12: // HttpFetch
        unawaited(
          _handleHttpFetchPlugin(call, isTrusted: isTrusted, context: context),
        );
      case 13: // Clipboard
        final clip = call.clipboard;
        if (clip != null) {
          await _handleClipboard(clip, Uint8List(0), isTrusted, 0, context);
        }
      case 14: // Dialog
        final dlg = call.dialog;
        if (dlg != null) {
          await _handleDialog(dlg, Uint8List(0), isTrusted, 0, context);
        }
      case 15: // Haptic
        final hap = call.haptic;
        if (hap != null) {
          await _handleHaptic(hap);
        }
      case 16: // Share
        final sh = call.share;
        if (sh != null) {
          await _handleShare(sh, Uint8List(0), isTrusted);
        }
      case 17: // Focus
        final f = call.focus;
        if (f != null && f.targetNodeId.isNotEmpty) {
          onFocusNode?.call(
            f.targetNodeId,
            focus: true,
            selectAll: f.selectAll,
          );
        }
      case 18: // FilePicker
        await _handleFilePickerPlugin(
          call,
          isTrusted: isTrusted,
          context: context,
        );
      case 20: // SetLocale
        final loc = call.setLocale;
        if (loc != null) {
          _handleSetLocale(loc, Uint8List(0));
        }
      case 21: // SseSubscribe
        await _handleSseSubscribePlugin(
          call,
          isTrusted: isTrusted,
          context: context,
        );
      case 22: // SseUnsubscribe
        _handleSseUnsubscribePlugin(call);
      case 23: // HostInvoke
        unawaited(
          _handleHostInvokePlugin(call, isTrusted: isTrusted, context: context),
        );
      case 24: // HttpAbort
        _handleHttpAbortPlugin(call);
      case 25: // RouterReplace
        final path = call.path ?? '';
        if (path.isNotEmpty) {
          await _handleNavigate(
            NavigateCommandPayload(
              screenId: path,
              replace: true,
              historyDelta: 0,
              prefetchStrategy: 0,
              transition: call.transition ?? 0,
            ),
            Uint8List(0),
            isTrusted,
            context,
          );
        }
      case 26: // RouterUpdateLocation
        _handleRouterUpdateLocationPlugin(call, isTrusted: isTrusted);
      case 27: // RouterLocationSubscribe
        final subId = call.locationSubscriptionId ?? '';
        if (!_disposed &&
            !stateStore.isDisposed &&
            subId.isNotEmpty &&
            call.callbackId.isNotEmpty) {
          // Bound script-reachable subscribers (locationSubscribe is allowed on
          // untrusted routes); re-subscribing an existing id still replaces it.
          if (_locationSubscribers.containsKey(subId) ||
              _locationSubscribers.length < _maxLocationSubscribers) {
            _locationSubscribers[subId] = call.callbackId;
          }
        }
      case 28: // RouterLocationUnsubscribe
        final subId = call.locationSubscriptionId ?? '';
        if (subId.isNotEmpty) {
          _locationSubscribers.remove(subId);
        }
      case 29: // SecureStorageSet
        unawaited(
          _handleSecureStorageSetPlugin(
            call,
            isTrusted: isTrusted,
            context: context,
          ),
        );
      case 30: // SecureStorageHas
        unawaited(
          _handleSecureStorageHasPlugin(
            call,
            isTrusted: isTrusted,
            context: context,
          ),
        );
      case 31: // SecureStorageRemove
        unawaited(
          _handleSecureStorageRemovePlugin(
            call,
            isTrusted: isTrusted,
            context: context,
          ),
        );
      case 32: // BlobStat
        await _handleBlobStatPlugin(
          call,
          isTrusted: isTrusted,
          context: context,
        );
      case 33: // BlobRelease
        await _handleBlobReleasePlugin(
          call,
          isTrusted: isTrusted,
          context: context,
        );
      case 34: // BlobUrl
        await _handleBlobUrlPlugin(
          call,
          isTrusted: isTrusted,
          context: context,
        );
      case 35: // HostEventsSubscribe
        if (!_disposed &&
            !stateStore.isDisposed &&
            call.callbackId.isNotEmpty) {
          _hostEventsCallback = call.callbackId;
          _wakeHostEvents();
        }
    }
  }

  /// The script callback that takes one held host event, once a screen has
  /// listened for any.
  String? _hostEventsCallback;

  void _wakeHostEvents() {
    final callback = _hostEventsCallback;
    if (callback == null || _disposed || stateStore.isDisposed) return;
    // On a later turn of the event loop: a script asks for the next event before
    // its handler's own calls, and those go first.
    unawaited(
      Future<void>(
        () => _resolvePluginResult(ClientPluginResult.ack(callback, 0)),
      ),
    );
  }

  /// Sends an event to the screen's script; see
  /// `RuntimeController.emitHostEvent`.
  bool emitHostEvent(String type, String payloadJson) {
    if (_disposed || stateStore.isDisposed) return false;
    if (!stateStore.holdHostEvent(type, payloadJson)) return false;
    _wakeHostEvents();
    return true;
  }

  static const int _maxHostFunctionIdBytes = 256;
  static const int _maxHostInvokeValueBytes = 256 * 1024;
  static const int _defaultFetchTimeoutMs = 30000;
  static const int _maxFetchTimeoutMs = 300000;
  static const int _maxFetchRedirects = 10;
  static const int _maxFetchResponseHeaders = 128;
  static const int _maxFetchResponseHeaderBytes = 32 * 1024;

  static const Set<String> _crossOriginStrippedHeaders = <String>{
    'authorization',
    'proxy-authorization',
    'cookie',
    'x-api-key',
    'x-goog-api-key',
  };

  static const Set<String> _redirectGetStrippedBodyHeaders = <String>{
    'content-type',
    'content-encoding',
    'content-language',
    'content-location',
  };

  static bool _sameHttpOrigin(Uri a, Uri b) =>
      a.scheme.toLowerCase() == b.scheme.toLowerCase() &&
      a.host.toLowerCase() == b.host.toLowerCase() &&
      a.port == b.port;

  static const Set<String> _forbiddenScriptRequestHeaders = <String>{
    'cookie',
    'authorization',
    'host',
    'origin',
    'referer',
    'set-cookie',
    'content-length',
    'connection',
    'transfer-encoding',
  };

  static bool _isForbiddenScriptRequestHeader(String name) {
    final lower = name.trim().toLowerCase();
    return _forbiddenScriptRequestHeaders.contains(lower) ||
        lower.startsWith('sec-') ||
        lower.startsWith('proxy-');
  }

  /// Whether [host] (parsed from a URL) is a strict loopback host
  /// (`127.0.0.1`, `localhost`, or `::1`).
  static bool isStrictLoopbackHost(String host) {
    final trimmed = host.trim().toLowerCase();
    return trimmed == '127.0.0.1' ||
        trimmed == 'localhost' ||
        trimmed == '::1' ||
        trimmed == '[::1]';
  }

  String? _scriptFetchDenialReason(
    Uri resolved, {
    required String initialScheme,
    required bool isTrusted,
  }) {
    final scheme = resolved.scheme.toLowerCase();
    if (scheme != 'http' && scheme != 'https') {
      return 'SecurityError: Only http(s) URLs may be fetched';
    }
    if (initialScheme == 'https' && scheme != 'https') {
      return 'SecurityError: Redirect from https to http is not allowed';
    }
    if (scheme != 'https') {
      final debugPlain = allowPlainHttpForTesting ?? kDebugMode;
      final allowLoopback =
          isTrusted &&
          !isMcpAppGuest &&
          allowLoopbackHttp &&
          isStrictLoopbackHost(resolved.host);
      if (!debugPlain && !allowLoopback) {
        return 'SecurityError: Only https URLs may be fetched';
      }
    }
    if (!_isOutboundRpcAllowed(resolved.toString(), isTrusted: isTrusted)) {
      return isMcpAppGuest
          ? 'SecurityError: Network request is blocked by MCP App connectDomains'
          : 'SecurityError: Network request is blocked by RPC allowlist';
    }
    return null;
  }

  void _handleHttpAbortPlugin(ClientPluginCall call) {
    final reqId = call.httpRequestId ?? '';
    if (reqId.isEmpty) {
      return;
    }
    final active = _activeFetches.remove(reqId);
    active?.cancel();
  }

  Future<void> _handleHttpFetchPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    Future<void> reject(String message) async {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, message),
          context: context,
        );
      }
    }

    final rawUrl = (call.url ?? '').trim();
    final parsed = Uri.tryParse(rawUrl);
    Uri? resolved;
    if (parsed != null && parsed.hasScheme) {
      resolved = parsed.hasAuthority ? parsed : null;
    } else if (parsed != null && baseUri != null) {
      resolved = baseUri!.resolveUri(parsed);
    }
    if (resolved == null) {
      await reject('Invalid url parameters');
      return;
    }
    final initialScheme = resolved.scheme.toLowerCase();
    final initialDenial = _scriptFetchDenialReason(
      resolved,
      initialScheme: initialScheme,
      isTrusted: isTrusted,
    );
    if (initialDenial != null) {
      await reject(initialDenial);
      return;
    }

    final responseType = (call.httpResponseType ?? '').trim().toLowerCase();
    if (responseType.isNotEmpty &&
        responseType != 'text' &&
        responseType != 'blob') {
      await reject("fetch: responseType must be 'text' or 'blob'");
      return;
    }
    final wantsBlobResponse = responseType == 'blob';
    final bodyBlobId = call.httpBodyBlobId ?? '';
    final bodyMultipart =
        call.httpBodyMultipart ?? const <ClientMultipartPart>[];
    final bodySubs =
        call.httpBodyBlobSubstitutions ?? const <ClientBlobSubstitution>[];
    final hasBodyBlob = bodyBlobId.isNotEmpty;
    final hasBodyMultipart = bodyMultipart.isNotEmpty;
    final hasBodySubs = bodySubs.isNotEmpty;
    final hasAnyBlobBody = hasBodyBlob || hasBodyMultipart || hasBodySubs;
    if ((wantsBlobResponse || hasAnyBlobBody) &&
        (!isTrusted || isMcpAppGuest)) {
      await reject(
        'SecurityError: blob fetch options are only available on trusted routes',
      );
      return;
    }
    final bodyModeCount =
        (hasBodyBlob ? 1 : 0) +
        (hasBodyMultipart ? 1 : 0) +
        (hasBodySubs ? 1 : 0);
    if (bodyModeCount > 1) {
      await reject(
        'fetch: bodyBlobId, bodyMultipart, and bodyBlobSubstitutions are mutually exclusive',
      );
      return;
    }
    final initialBody = call.httpBody ?? '';
    if ((hasBodyBlob || hasBodyMultipart) && initialBody.isNotEmpty) {
      await reject(
        'fetch: body cannot be combined with bodyBlobId or bodyMultipart',
      );
      return;
    }
    if (hasBodySubs && initialBody.isEmpty) {
      await reject(
        'fetch: bodyBlobSubstitutions requires a non-empty body template string',
      );
      return;
    }
    final initialMethodUpper = (call.httpMethod ?? '').trim().isEmpty
        ? 'GET'
        : call.httpMethod!.trim().toUpperCase();
    if (hasAnyBlobBody &&
        (initialMethodUpper == 'GET' || initialMethodUpper == 'HEAD')) {
      await reject('fetch: request with GET/HEAD method cannot have a body');
      return;
    }

    final secretRefs =
        call.httpSecretHeaders ?? const <ClientSecretHeaderRef>[];
    final isSessionScoped =
        secureStorageNamespace != null && secureStorageNamespace!.isNotEmpty;
    final allowLoopbackForSecrets =
        isTrusted && !isMcpAppGuest && !isSessionScoped && allowLoopbackHttp;
    if (secretRefs.isNotEmpty && (!isTrusted || isMcpAppGuest)) {
      await reject(
        'SecurityError: secretHeaders are only allowed on trusted routes',
      );
      return;
    }
    if (secretRefs.length > _maxFetchSecretHeaders) {
      await reject(
        'fetch: secretHeaders exceeds maximum of $_maxFetchSecretHeaders entries',
      );
      return;
    }

    final rawTimeout = call.httpTimeoutMs ?? 0;
    final timeoutMs = rawTimeout > 0
        ? math.min(rawTimeout, _maxFetchTimeoutMs)
        : _defaultFetchTimeoutMs;
    final rawMax = call.httpMaxBytes ?? 0;
    final int maxBytes;
    if (wantsBlobResponse) {
      final rem = AetherBlobRegistry.instance.remainingBytes(stateStore);
      final requested = rawMax > 0
          ? rawMax
          : AetherBlobRegistry.defaultFetchMaxBytes;
      maxBytes = math.min(
        requested,
        math.min(rem, AetherBlobRegistry.defaultMaxStoreBytes),
      );
    } else {
      maxBytes = rawMax > 0
          ? math.min(rawMax, _maxHostInvokeValueBytes)
          : _maxHostInvokeValueBytes;
    }
    final reqId = (call.httpRequestId ?? '').isNotEmpty
        ? call.httpRequestId!
        : cb;
    final cacheMode = (call.httpCacheMode ?? '').trim().toLowerCase();

    final active = _ActiveFetch(HttpClient());
    active.client.connectionTimeout = Duration(milliseconds: timeoutMs);
    if (reqId.isNotEmpty) {
      _activeFetches.remove(reqId)?.cancel();
      _activeFetches[reqId] = active;
    }

    final deadline = DateTime.now().add(Duration(milliseconds: timeoutMs));
    Duration remaining() {
      final left = deadline.difference(DateTime.now());
      return left.isNegative ? Duration.zero : left;
    }

    final timeoutTimer = Timer(Duration(milliseconds: timeoutMs), () {
      if (!active.aborted) {
        active.timedOut = true;
        active.close(force: true);
      }
    });

    final injectedSecretValues = <String>[];
    try {
      var currentUri = resolved;
      var sawHttps = initialScheme == 'https';
      var method = initialMethodUpper;
      var body = hasBodySubs ? '' : initialBody;
      final blobOwner = _blobOwner(isTrusted: true);
      PreparedBlobBody? blobBody;
      final currentHeaders = <String, String>{};
      (call.httpHeaders ?? const <String, String>{}).forEach((k, v) {
        if (!_isForbiddenScriptRequestHeader(k)) {
          currentHeaders[k] = v;
        }
      });
      if (hasAnyBlobBody) {
        if (hasBodyBlob) {
          blobBody = AetherBlobRegistry.instance.prepareRawBlob(
            stateStore,
            bodyBlobId,
            owner: blobOwner,
          );
        } else if (hasBodyMultipart) {
          blobBody = AetherBlobRegistry.instance.prepareMultipart(
            stateStore,
            bodyMultipart,
            owner: blobOwner,
          );
        } else if (hasBodySubs) {
          blobBody = AetherBlobRegistry.instance.prepareSubstitutions(
            stateStore,
            initialBody,
            bodySubs,
            owner: blobOwner,
          );
        }
        final ct = blobBody?.contentType;
        if (ct != null && ct.isNotEmpty) {
          final hasExistingCt = currentHeaders.keys.any(
            (k) => k.trim().toLowerCase() == 'content-type',
          );
          if (blobBody!.overrideContentType) {
            currentHeaders.removeWhere(
              (k, _) => k.trim().toLowerCase() == 'content-type',
            );
            currentHeaders['Content-Type'] = ct;
          } else if (!hasExistingCt) {
            currentHeaders['Content-Type'] = ct;
          }
        }
      }
      final injectedSecretHeaders = <String, Set<String>>{};
      if (secretRefs.isNotEmpty) {
        final adapter = secureStorageAdapter;
        if (adapter == null) {
          await reject(
            'No secure storage is available. Install a secureStorageAdapter on RuntimeController.',
          );
          return;
        }
        final initialHost = resolved.host;
        final normInitialHost = _normalizeSecureStorageHost(initialHost);
        final initialSchemeOk =
            initialScheme == 'https' ||
            (initialScheme == 'http' &&
                allowLoopbackForSecrets &&
                isStrictLoopbackHost(initialHost));
        if (!initialSchemeOk || normInitialHost == null) {
          await reject(
            'SecurityError: secretHeaders require https (or allowlisted loopback http)',
          );
          return;
        }
        final ns = _effectiveSecureStorageNamespace();
        for (final ref in secretRefs) {
          if (!_isValidSecretHeaderToken(ref.headerName)) {
            await reject(
              'fetch: secretHeaders headerName is not a valid HTTP header token',
            );
            return;
          }
          final lower = ref.headerName.toLowerCase();
          if (_isForbiddenSecretHeader(lower)) {
            await reject(
              "SecurityError: header '${ref.headerName}' may not be set via secretHeaders",
            );
            return;
          }
          if (injectedSecretHeaders.containsKey(lower)) {
            await reject(
              "fetch: duplicate secretHeaders entry '${ref.headerName}'",
            );
            return;
          }
          if (!_isValidSecureStorageKey(ref.secretKey)) {
            await reject('fetch: secretHeaders secretKey is invalid');
            return;
          }
          if (utf8.encode(ref.prefix).length >
                  _maxFetchSecretHeaderPrefixBytes ||
              !_isPrintableAscii(ref.prefix)) {
            await reject(
              'fetch: secretHeaders prefix must contain only printable ASCII characters (0x20-0x7E)',
            );
            return;
          }
          String? rawEntry;
          try {
            final left = remaining();
            if (active.timedOut || left == Duration.zero) {
              throw TimeoutException('The operation timed out.');
            }
            rawEntry = await adapter.read(ns, ref.secretKey).timeout(left);
          } on TimeoutException {
            rethrow;
          } catch (_) {
            if (active.aborted || _disposed) {
              return;
            }
            if (active.timedOut) {
              throw TimeoutException('The operation timed out.');
            }
            await reject("Failed to read secret '${ref.secretKey}'");
            return;
          }
          if (active.aborted || _disposed) {
            return;
          }
          if (rawEntry == null) {
            await reject(
              "Secret '${ref.secretKey}' was not found in secure storage",
            );
            return;
          }
          final decoded = _decodeSecureStorageEntry(rawEntry);
          if (decoded == null) {
            await reject("Failed to read secret '${ref.secretKey}'");
            return;
          }
          final (secretValue, allowedHosts) = decoded;
          final allowedSet = allowedHosts
              .map(_normalizeSecureStorageHost)
              .whereType<String>()
              .toSet();
          if (!allowedSet.contains(normInitialHost)) {
            await reject(
              "SecurityError: secret '${ref.secretKey}' is not allowed for host '$initialHost'",
            );
            return;
          }
          if (!_isPrintableAscii(secretValue)) {
            await reject(
              "Secret '${ref.secretKey}' contains invalid characters",
            );
            return;
          }
          final combined = '${ref.prefix}$secretValue';
          injectedSecretValues.add(combined);
          if (secretValue != combined) {
            injectedSecretValues.add(secretValue);
          }
          currentHeaders.removeWhere((k, _) => k.trim().toLowerCase() == lower);
          currentHeaders[ref.headerName] = combined;
          injectedSecretHeaders[lower] = allowedSet;
        }
      }
      for (var hop = 0; hop <= _maxFetchRedirects; hop++) {
        if (active.aborted || _disposed) {
          return;
        }
        if (active.timedOut || remaining() == Duration.zero) {
          throw TimeoutException('The operation timed out.');
        }
        if (currentUri.scheme.toLowerCase() == 'https') {
          sawHttps = true;
        }
        final request = await active.client
            .openUrl(method, currentUri)
            .timeout(remaining());
        request.followRedirects = false;
        request.persistentConnection = false;
        var hasCacheControl = false;
        for (final entry in currentHeaders.entries) {
          final k = entry.key;
          final v = entry.value;
          final lower = k.trim().toLowerCase();
          if (lower == 'cache-control') {
            hasCacheControl = true;
          }
          try {
            request.headers.set(k, v);
          } catch (e) {
            active.close(force: true);
            if (!active.aborted && !_disposed) {
              if (injectedSecretHeaders.containsKey(lower)) {
                await reject('fetch: failed to set secret header');
              } else {
                await reject(
                  _redactSecrets(e.toString(), injectedSecretValues),
                );
              }
            }
            return;
          }
        }
        if ((cacheMode == 'no-store' || cacheMode == 'no-cache') &&
            !hasCacheControl) {
          request.headers.set('cache-control', cacheMode);
        }
        if (blobBody != null) {
          request.contentLength = blobBody.contentLength;
          await request.addStream(blobBody.openStream()).timeout(remaining());
        } else if (body.isNotEmpty &&
            (method == 'POST' ||
                method == 'PUT' ||
                method == 'PATCH' ||
                method == 'DELETE')) {
          final encoded = utf8.encode(body);
          request.contentLength = encoded.length;
          request.add(encoded);
        }
        final response = await request.close().timeout(remaining());
        final status = response.statusCode;
        if (!isMcpAppGuest &&
            (status == 301 ||
                status == 302 ||
                status == 303 ||
                status == 307 ||
                status == 308) &&
            hop < _maxFetchRedirects) {
          final loc = response.headers.value(HttpHeaders.locationHeader);
          if (loc != null && loc.isNotEmpty) {
            Uri? nextUri;
            try {
              nextUri = currentUri.resolve(loc);
            } catch (_) {
              nextUri = null;
            }
            if (nextUri != null) {
              final denial = _scriptFetchDenialReason(
                nextUri,
                initialScheme: sawHttps ? 'https' : initialScheme,
                isTrusted: isTrusted,
              );
              if (denial == null) {
                final isCrossOrigin = !_sameHttpOrigin(currentUri, nextUri);
                if (blobBody != null &&
                    (status == 307 || status == 308) &&
                    isCrossOrigin) {
                  active.close(force: true);
                  if (!active.aborted && !active.timedOut) {
                    await reject(
                      'SecurityError: cross-origin redirect with blob body is not allowed',
                    );
                  } else if (active.timedOut && !active.aborted) {
                    throw TimeoutException('The operation timed out.');
                  }
                  return;
                }
                unawaited(response.drain<void>().catchError((_) {}));
                if (isCrossOrigin) {
                  currentHeaders.removeWhere((k, _) {
                    final lower = k.trim().toLowerCase();
                    return _crossOriginStrippedHeaders.contains(lower) &&
                        !injectedSecretHeaders.containsKey(lower);
                  });
                }
                if (injectedSecretHeaders.isNotEmpty) {
                  final nextScheme = nextUri.scheme.toLowerCase();
                  final nextHost = nextUri.host;
                  final normNextHost = _normalizeSecureStorageHost(nextHost);
                  final nextSchemeOk =
                      nextScheme == 'https' ||
                      (nextScheme == 'http' &&
                          allowLoopbackForSecrets &&
                          isStrictLoopbackHost(nextHost));
                  final toStrip = <String>{};
                  injectedSecretHeaders.forEach((lower, allowedSet) {
                    if (!nextSchemeOk ||
                        normNextHost == null ||
                        !allowedSet.contains(normNextHost)) {
                      toStrip.add(lower);
                    }
                  });
                  if (toStrip.isNotEmpty) {
                    currentHeaders.removeWhere(
                      (k, _) => toStrip.contains(k.trim().toLowerCase()),
                    );
                    toStrip.forEach(injectedSecretHeaders.remove);
                  }
                }
                if (nextUri.scheme.toLowerCase() == 'https') {
                  sawHttps = true;
                }
                currentUri = nextUri;
                if ((status == 301 || status == 302 || status == 303) &&
                    method != 'GET' &&
                    method != 'HEAD') {
                  method = 'GET';
                  body = '';
                  blobBody = null;
                  currentHeaders.removeWhere((k, _) {
                    final lower = k.trim().toLowerCase();
                    return _redirectGetStrippedBodyHeaders.contains(lower) ||
                        lower == 'content-length';
                  });
                }
                continue;
              }
            }
          }
        }
        final respHeaders = <String, String>{};
        var headerCount = 0;
        var headerBytes = 0;
        response.headers.forEach((name, values) {
          headerCount += values.isEmpty ? 1 : values.length;
          final joined = values.join(', ');
          headerBytes += utf8.encode(name).length + utf8.encode(joined).length;
          if (headerCount > _maxFetchResponseHeaders ||
              headerBytes > _maxFetchResponseHeaderBytes) {
            return;
          }
          final lower = name.trim().toLowerCase();
          if (lower.isEmpty ||
              lower == 'set-cookie' ||
              lower == 'set-cookie2') {
            return;
          }
          respHeaders[lower] = joined;
        });
        if (headerCount > _maxFetchResponseHeaders ||
            headerBytes > _maxFetchResponseHeaderBytes) {
          active.close(force: true);
          if (!active.aborted && !active.timedOut) {
            await reject(
              'Response headers exceed maximum limit '
              '($_maxFetchResponseHeaders headers / '
              '$_maxFetchResponseHeaderBytes bytes)',
            );
          } else if (active.timedOut && !active.aborted) {
            throw TimeoutException('The operation timed out.');
          }
          return;
        }
        if (response.contentLength > maxBytes) {
          active.close(force: true);
          if (!active.aborted && !active.timedOut) {
            await reject('Response exceeds maxBytes ($maxBytes bytes)');
          } else if (active.timedOut && !active.aborted) {
            throw TimeoutException('The operation timed out.');
          }
          return;
        }
        if (wantsBlobResponse) {
          final contentType =
              respHeaders['content-type'] ?? 'application/octet-stream';
          final handle = await AetherBlobRegistry.instance.registerStream(
            stateStore,
            response,
            maxBytes: maxBytes,
            mimeType: contentType,
            owner: blobOwner,
            overflowMessage: 'Response exceeds maxBytes ($maxBytes bytes)',
            onChunkCheck: () {
              if (active.aborted || _disposed) {
                throw const _FetchAbortedSentinel();
              }
              if (active.timedOut || remaining() == Duration.zero) {
                throw TimeoutException('The operation timed out.');
              }
            },
            chunkTimeout: remaining,
          );
          if (active.aborted || _disposed) {
            AetherBlobRegistry.instance.release(
              stateStore,
              handle.blobId,
              owner: blobOwner,
            );
            return;
          }
          if (active.timedOut) {
            AetherBlobRegistry.instance.release(
              stateStore,
              handle.blobId,
              owner: blobOwner,
            );
            throw TimeoutException('The operation timed out.');
          }
          if (cb.isNotEmpty) {
            await _resolvePluginResult(
              ClientPluginResult.http(
                cb,
                status,
                jsonEncode(handle.toJson()),
                headers: respHeaders,
              ),
              context: context,
            );
          }
          return;
        }
        final builder = BytesBuilder(copy: false);
        var total = 0;
        await for (final chunk in response.timeout(remaining())) {
          if (active.aborted || _disposed) {
            return;
          }
          if (active.timedOut || remaining() == Duration.zero) {
            throw TimeoutException('The operation timed out.');
          }
          total += chunk.length;
          if (total > maxBytes) {
            active.close(force: true);
            if (!active.aborted && !active.timedOut) {
              await reject('Response exceeds maxBytes ($maxBytes bytes)');
            } else if (active.timedOut && !active.aborted) {
              throw TimeoutException('The operation timed out.');
            }
            return;
          }
          builder.add(chunk);
        }
        if (active.timedOut && !active.aborted) {
          throw TimeoutException('The operation timed out.');
        }
        if (active.aborted || _disposed) {
          return;
        }
        final respBody = utf8.decode(builder.takeBytes(), allowMalformed: true);
        if (cb.isNotEmpty) {
          await _resolvePluginResult(
            ClientPluginResult.http(cb, status, respBody, headers: respHeaders),
            context: context,
          );
        }
        return;
      }
    } on _FetchAbortedSentinel {
      return;
    } on TimeoutException {
      if (!active.aborted) {
        await reject('TimeoutError: The operation timed out.');
      }
    } catch (e) {
      if (!active.aborted) {
        final msg = active.timedOut
            ? 'TimeoutError: The operation timed out.'
            : _redactSecrets(e.toString(), injectedSecretValues);
        await reject(msg);
      }
    } finally {
      timeoutTimer.cancel();
      active.close();
      if (reqId.isNotEmpty && identical(_activeFetches[reqId], active)) {
        _activeFetches.remove(reqId);
      }
    }
  }

  static Map<String, String>? _decodeHostInvokeArgs(String argsJson) {
    if (argsJson.isEmpty) {
      return const <String, String>{};
    }
    try {
      final decoded = jsonDecode(argsJson);
      if (decoded is! Map<String, dynamic>) {
        return null;
      }
      final out = <String, String>{};
      decoded.forEach((key, value) {
        if (value == null) {
          out[key] = 'null';
        } else if (value is String) {
          out[key] = value;
        } else if (value is num || value is bool) {
          out[key] = value.toString();
        } else {
          out[key] = jsonEncode(value);
        }
      });
      return out;
    } on FormatException {
      return null;
    }
  }

  Future<void> _handleHostInvokePlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    final functionId = call.hostFunctionId ?? '';
    final argsJson = call.hostArgsJson ?? '';
    Future<void> reject(String message) async {
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, message),
          context: context,
        );
      }
    }

    if (functionId.isEmpty) {
      await reject('Aether.host: functionId must not be empty');
      return;
    }
    if (utf8.encode(functionId).length > _maxHostFunctionIdBytes) {
      await reject(
        'Aether.host: functionId exceeds maximum length of '
        '$_maxHostFunctionIdBytes bytes',
      );
      return;
    }
    if (!isTrusted && functionId.startsWith('aether.')) {
      await reject(
        "SecurityError: reserved host function '$functionId' is blocked on "
        'untrusted routes',
      );
      return;
    }
    if (utf8.encode(argsJson).length > _maxHostInvokeValueBytes) {
      await reject(
        'Aether.host: args exceed maximum size of '
        '$_maxHostInvokeValueBytes bytes',
      );
      return;
    }
    final args = _decodeHostInvokeArgs(argsJson);
    if (args == null) {
      await reject('Aether.host: args must be a JSON object');
      return;
    }
    final resolved = _lookupHostFunction(functionId, isTrusted: isTrusted);
    if (resolved == null) {
      debugPrint(
        'INVOKE_HOST_FUNCTION: no host function registered for "$functionId".',
      );
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.hostInvoke(cb, handled: false),
          context: context,
        );
      }
      return;
    }
    if (resolved.denied) {
      debugPrint(
        '[SecurityError] Host function "$functionId" is not callable from an '
        'untrusted route.',
      );
      await reject(
        "SecurityError: Host function '$functionId' is not callable from an "
        'untrusted route',
      );
      return;
    }
    HostFunctionReply? reply;
    try {
      if (resolved.syncHandler != null) {
        final delta = await resolved.syncHandler!('', args, Uint8List(0), '');
        reply = delta != null ? HostFunctionReply(stateDelta: delta) : null;
      } else {
        reply = await resolved.asyncHandler!('', args, Uint8List(0), '');
      }
    } catch (e) {
      await reject(e.toString());
      return;
    }
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    final resultJson = reply?.resultJson ?? '';
    if (utf8.encode(resultJson).length > _maxHostInvokeValueBytes) {
      await reject(
        'Aether.host: result exceeds maximum size of '
        '$_maxHostInvokeValueBytes bytes',
      );
      return;
    }
    final delta = reply?.stateDelta;
    if (delta != null && delta.isNotEmpty) {
      stateStore.applyDeltaBytes(
        delta,
        source: StateWriteSource.layoutCommand,
        isTrusted: true,
      );
    }
    if (cb.isNotEmpty) {
      await _resolvePluginResult(
        ClientPluginResult.hostInvoke(
          cb,
          resultJson: resultJson,
          handled: true,
        ),
        context: context,
      );
    }
  }

  static final RegExp _sseChannelInterpRe = RegExp(r'\$\{([^}]+)\}');

  String _interpolateSseChannel(String raw) {
    if (!raw.contains(r'${')) {
      return raw;
    }
    return raw.replaceAllMapped(_sseChannelInterpRe, (match) {
      final key = (match.group(1) ?? '').trim();
      final val = key.isEmpty ? null : stateStore.getString(key);
      return (val != null && val.isNotEmpty) ? val : match.group(0)!;
    });
  }

  Future<void> _handleSseSubscribePlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    final subId = (call.sseSubscriptionId ?? '').isNotEmpty
        ? call.sseSubscriptionId!
        : cb;
    final channels = (call.sseChannels ?? const <String>[])
        .map((c) => _interpolateSseChannel(c.trim()))
        .where((c) => c.isNotEmpty)
        .toList();
    final rawEndpoint = (call.sseEndpoint ?? '').trim();
    if (subId.isEmpty || (channels.isEmpty && rawEndpoint.isEmpty)) {
      return;
    }
    final endpoint = rawEndpoint.isEmpty
        ? '/_aether/api/v1/subscribe'
        : rawEndpoint;
    final parsed = Uri.tryParse(endpoint);
    Uri? resolved;
    if (parsed != null && parsed.hasScheme) {
      final s = parsed.scheme.toLowerCase();
      if ((s == 'http' || s == 'https') && parsed.hasAuthority) {
        resolved = parsed;
      }
    } else if (parsed != null) {
      final base = baseUri;
      if (base == null) {
        if (cb.isNotEmpty) {
          await _resolvePluginResult(
            ClientPluginResult.error(
              cb,
              'No Aether server base URI is configured for a relative SSE endpoint',
            ),
            context: context,
          );
        }
        return;
      }
      resolved = base.resolveUri(parsed);
    }
    if (resolved == null) {
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, 'Invalid SSE endpoint URL'),
          context: context,
        );
      }
      return;
    }
    final scheme = resolved.scheme.toLowerCase();
    final denial = _scriptFetchDenialReason(
      resolved,
      initialScheme: scheme,
      isTrusted: isTrusted,
    );
    if (denial != null) {
      if (cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, denial),
          context: context,
        );
      }
      return;
    }
    final origin = Uri(
      scheme: scheme,
      host: resolved.host,
      port: resolved.hasPort ? resolved.port : null,
    );
    final pathPart = resolved.path.isEmpty ? '/' : resolved.path;
    final subscribePath = resolved.hasQuery
        ? '$pathPart?${resolved.query}'
        : pathPart;
    final route = currentRoutePath.isNotEmpty ? currentRoutePath : '/index';

    final autoReconnect = !(call.sseNoReconnect ?? false);
    final isVerbatim = channels.isEmpty && rawEndpoint.isNotEmpty;
    late final SseClient client;

    void onEvent(SseEvent ev) {
      if (_disposed ||
          stateStore.isDisposed ||
          cb.isEmpty ||
          !identical(_sseSubscriptions[subId], client)) {
        return;
      }
      final envelope = jsonEncode(<String, String>{
        'kind': 'event',
        'event': ev.event,
        'data': ev.data,
      });
      unawaited(
        _resolvePluginResult(
          ClientPluginResult.http(cb, 200, envelope),
          context: context,
        ),
      );
    }

    void onPushBatch(List<String> batch) {
      if (!_disposed &&
          !stateStore.isDisposed &&
          identical(_sseSubscriptions[subId], client)) {
        stateStore.applyPushJsonBatch(
          batch,
          isTrusted: stateStore.isRouteTrusted,
        );
      }
    }

    void onError(String err) {
      if (_disposed ||
          stateStore.isDisposed ||
          cb.isEmpty ||
          !identical(_sseSubscriptions[subId], client)) {
        return;
      }
      final envelope = jsonEncode(<String, String>{
        'kind': 'error',
        'error': err,
      });
      unawaited(
        _resolvePluginResult(
          ClientPluginResult.http(cb, 200, envelope),
          context: context,
        ),
      );
    }

    void onClose() {
      final wasCurrent = identical(_sseSubscriptions[subId], client);
      if (wasCurrent) {
        _sseSubscriptions.remove(subId);
        unawaited(client.dispose());
      }
      if (wasCurrent && !_disposed && !stateStore.isDisposed && cb.isNotEmpty) {
        unawaited(
          _resolvePluginResult(
            ClientPluginResult.http(cb, 200, '{"kind":"closed"}'),
            context: context,
          ),
        );
      }
    }

    String? redirectDenial(Uri uri, {required String initialScheme}) =>
        _scriptFetchDenialReason(
          uri,
          initialScheme: initialScheme,
          isTrusted: isTrusted,
        );

    final factory = sseClientFactory;
    client = factory != null
        ? factory(
            baseUri: origin,
            subscribePath: subscribePath,
            route: route,
            channels: channels,
            onEvent: onEvent,
            onPushStateJsonBatch: onPushBatch,
            onError: onError,
            autoReconnect: autoReconnect,
            verbatimEndpoint: isVerbatim,
            onClose: onClose,
            redirectDenialReason: redirectDenial,
          )
        : SseClient(
            baseUri: origin,
            subscribePath: subscribePath,
            route: route,
            channels: channels,
            autoReconnect: autoReconnect,
            verbatimEndpoint: isVerbatim,
            onEvent: onEvent,
            onPushStateJsonBatch: onPushBatch,
            onError: onError,
            onClose: onClose,
            redirectDenialReason: redirectDenial,
          );
    final previous = _sseSubscriptions.remove(subId);
    if (previous != null) {
      unawaited(previous.dispose());
    }
    final auth = authManager;
    final isSessionScoped =
        secureStorageNamespace != null && secureStorageNamespace!.isNotEmpty;
    if (auth != null && !isMcpAppGuest && !isSessionScoped) {
      final appOrigin = currentOrigin;
      client.authDelegate = SseAuthDelegate(
        shouldAuthorize: (uri) =>
            auth.credentialProvider != null &&
            auth.policy
                .attachment(
                  AuthRequest(
                    kind: AuthRequestKind.resource,
                    url: uri.toString(),
                    appOrigin: appOrigin,
                    trusted: isTrusted,
                  ),
                )
                .isEnabled,
        headersForRequest: (uri) => auth.headersForRequest(
          AuthRequest(
            kind: AuthRequestKind.resource,
            url: uri.toString(),
            appOrigin: appOrigin,
            trusted: isTrusted,
          ),
        ),
        executeWith401Retry: (uri, send) => auth.executeWith401Retry<Object?>(
          request: AuthRequest(
            kind: AuthRequestKind.resource,
            url: uri.toString(),
            appOrigin: appOrigin,
            trusted: isTrusted,
          ),
          send: send,
        ),
      );
    }
    _sseSubscriptions[subId] = client;
    unawaited(client.connect());
  }

  void _handleSseUnsubscribePlugin(ClientPluginCall call) {
    final subId = call.sseSubscriptionId ?? '';
    if (subId.isEmpty) {
      return;
    }
    final client = _sseSubscriptions.remove(subId);
    if (client != null) {
      unawaited(client.dispose());
    }
  }

  static const int _maxSecureStorageKeyBytes = 64;
  static const int _maxSecureStorageValueBytes = 16 * 1024;
  static const int _maxSecureStorageAllowedHosts = 32;
  static const int _maxSecureStorageHostBytes = 253;
  static const int _maxFetchSecretHeaders = 16;
  static const int _maxFetchSecretHeaderNameBytes = 128;
  static const int _maxFetchSecretHeaderPrefixBytes = 128;

  static final RegExp _secureStorageKeyPattern = RegExp(
    r'^[A-Za-z0-9._-]{1,64}$',
  );
  static final RegExp _rfc9110TokenPattern = RegExp(
    r"^[!#$%&'*+\-.^_`|~0-9A-Za-z]{1,128}$",
  );
  static final RegExp _hostLabelCharsPattern = RegExp(r'^[a-z0-9.-]+$');

  static const Set<String> _forbiddenSecretHeaders = <String>{
    'cookie',
    'host',
    'origin',
    'referer',
    'set-cookie',
    'set-cookie2',
    'connection',
    'content-length',
    'transfer-encoding',
    'keep-alive',
    'te',
    'trailer',
    'upgrade',
    'expect',
  };

  String _effectiveSecureStorageNamespace() =>
      SecureStorageHost._slotNamespace(secureStorageNamespace);

  static bool _isValidSecureStorageKey(String key) =>
      key.isNotEmpty &&
      key.length <= _maxSecureStorageKeyBytes &&
      _secureStorageKeyPattern.hasMatch(key);

  static bool _isPrintableAscii(String s) {
    for (var i = 0; i < s.length; i++) {
      final code = s.codeUnitAt(i);
      if (code < 0x20 || code > 0x7E) {
        return false;
      }
    }
    return true;
  }

  static String _redactSecrets(String message, List<String> secrets) {
    if (secrets.isEmpty || message.isEmpty) {
      return message;
    }
    final ordered = secrets.where((s) => s.isNotEmpty).toList()
      ..sort((a, b) => b.length.compareTo(a.length));
    var out = message;
    for (final secret in ordered) {
      if (out.contains(secret)) {
        out = out.replaceAll(secret, '[REDACTED]');
      }
    }
    return out;
  }

  static String? _normalizeSecureStorageHost(String raw) {
    if (raw.isEmpty || raw.length > _maxSecureStorageHostBytes) {
      return null;
    }
    for (var i = 0; i < raw.length; i++) {
      final c = raw.codeUnitAt(i);
      if (c <= 0x20 ||
          c >= 0x7F ||
          c == 0x2A || // *
          c == 0x2F || // /
          c == 0x5C || // \
          c == 0x3F || // ?
          c == 0x23 || // #
          c == 0x40 || // @
          c == 0x3B || // ;
          c == 0x2C || // ,
          c == 0x25) {
        // %
        return null;
      }
    }
    final lower = raw.toLowerCase();
    if (lower.startsWith('[') || lower.endsWith(']')) {
      if (!(lower.startsWith('[') && lower.endsWith(']'))) {
        return null;
      }
      final inner = lower.substring(1, lower.length - 1);
      return inner == '::1' ? '::1' : null;
    }
    if (lower == '::1') {
      return '::1';
    }
    if (lower.contains(':') || lower.contains('[') || lower.contains(']')) {
      return null;
    }
    if (lower.startsWith('.') || lower.endsWith('.') || lower.contains('..')) {
      return null;
    }
    if (!_hostLabelCharsPattern.hasMatch(lower)) {
      return null;
    }
    return lower;
  }

  static bool _isValidSecretHeaderToken(String name) =>
      name.isNotEmpty &&
      name.length <= _maxFetchSecretHeaderNameBytes &&
      _rfc9110TokenPattern.hasMatch(name);

  static bool _isForbiddenSecretHeader(String lower) =>
      _forbiddenSecretHeaders.contains(lower) ||
      lower.startsWith('proxy-') ||
      lower.startsWith('sec-');

  static (String, List<String>)? _decodeSecureStorageEntry(String raw) {
    try {
      final decoded = jsonDecode(raw);
      if (decoded is! Map<String, Object?>) {
        return null;
      }
      final value = decoded['v'];
      final rawHosts = decoded['h'];
      if (value is! String || rawHosts is! List<Object?>) {
        return null;
      }
      final hosts = <String>[];
      for (final h in rawHosts) {
        if (h is! String) {
          return null;
        }
        hosts.add(h);
      }
      return (value, hosts);
    } catch (_) {
      return null;
    }
  }

  Future<void> _handleSecureStorageSetPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    Future<void> reject(String message) async {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, message),
          context: context,
        );
      }
    }

    if (!isTrusted || isMcpAppGuest) {
      await reject(
        'SecurityError: Aether.secureStorage is only available on trusted routes',
      );
      return;
    }
    final adapter = secureStorageAdapter;
    if (adapter == null) {
      await reject(
        'No secure storage is available. Install a secureStorageAdapter on RuntimeController.',
      );
      return;
    }
    final key = call.secureStorageKey ?? '';
    final String encoded;
    try {
      encoded = SecureStorageHost._checkedEntry(
        key,
        call.secureStorageValue ?? '',
        call.secureStorageAllowedHosts ?? const <String>[],
      );
    } on ArgumentError catch (e) {
      await reject('Aether.secureStorage.set: ${e.message}');
      return;
    }
    final ns = _effectiveSecureStorageNamespace();
    try {
      await SecureStorageHost._serialized(
        adapter,
        () => adapter.write(ns, key, encoded),
      );
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.http(cb, 200, ''),
          context: context,
        );
      }
    } catch (_) {
      await reject("Aether.secureStorage.set failed for key '$key'");
    }
  }

  Future<void> _handleSecureStorageHasPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    Future<void> reject(String message) async {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, message),
          context: context,
        );
      }
    }

    if (!isTrusted || isMcpAppGuest) {
      await reject(
        'SecurityError: Aether.secureStorage is only available on trusted routes',
      );
      return;
    }
    final adapter = secureStorageAdapter;
    if (adapter == null) {
      await reject(
        'No secure storage is available. Install a secureStorageAdapter on RuntimeController.',
      );
      return;
    }
    final key = call.secureStorageKey ?? '';
    if (!_isValidSecureStorageKey(key)) {
      await reject(
        r'Aether.secureStorage.has: key must match ^[A-Za-z0-9._-]{1,64}$',
      );
      return;
    }
    try {
      final present =
          await adapter.read(_effectiveSecureStorageNamespace(), key) != null;
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.http(cb, 200, present ? 'true' : 'false'),
          context: context,
        );
      }
    } catch (_) {
      await reject("Aether.secureStorage.has failed for key '$key'");
    }
  }

  Future<void> _handleSecureStorageRemovePlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    Future<void> reject(String message) async {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, message),
          context: context,
        );
      }
    }

    if (!isTrusted || isMcpAppGuest) {
      await reject(
        'SecurityError: Aether.secureStorage is only available on trusted routes',
      );
      return;
    }
    final adapter = secureStorageAdapter;
    if (adapter == null) {
      await reject(
        'No secure storage is available. Install a secureStorageAdapter on RuntimeController.',
      );
      return;
    }
    final key = call.secureStorageKey ?? '';
    if (!_isValidSecureStorageKey(key)) {
      await reject(
        r'Aether.secureStorage.remove: key must match ^[A-Za-z0-9._-]{1,64}$',
      );
      return;
    }
    try {
      final ns = _effectiveSecureStorageNamespace();
      await SecureStorageHost._serialized(
        adapter,
        () => adapter.delete(ns, key),
      );
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.http(cb, 200, ''),
          context: context,
        );
      }
    } catch (_) {
      await reject("Aether.secureStorage.remove failed for key '$key'");
    }
  }

  BlobOwner _blobOwner({required bool isTrusted}) => BlobOwner(
    isTrusted: isTrusted,
    isMcpGuest: isMcpAppGuest,
    sessionOrigin: secureStorageNamespace,
  );

  Future<void> _handleBlobStatPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    if (!isTrusted || isMcpAppGuest) {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            'SecurityError: Aether.blobs is only available on trusted routes',
          ),
          context: context,
        );
      }
      return;
    }
    final blobId = call.blobId ?? '';
    if (!AetherBlobRegistry.isValidBlobId(blobId)) {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, 'Aether.blobs.stat: blobId is invalid'),
          context: context,
        );
      }
      return;
    }
    if (_disposed || cb.isEmpty) {
      return;
    }
    final handle = AetherBlobRegistry.instance.stat(
      stateStore,
      blobId,
      owner: _blobOwner(isTrusted: true),
    );
    await _resolvePluginResult(
      ClientPluginResult.http(
        cb,
        200,
        handle == null ? 'null' : jsonEncode(handle.toJson()),
      ),
      context: context,
    );
  }

  Future<void> _handleBlobReleasePlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    if (!isTrusted || isMcpAppGuest) {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            'SecurityError: Aether.blobs is only available on trusted routes',
          ),
          context: context,
        );
      }
      return;
    }
    final blobId = call.blobId ?? '';
    if (!AetherBlobRegistry.isValidBlobId(blobId)) {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            'Aether.blobs.release: blobId is invalid',
          ),
          context: context,
        );
      }
      return;
    }
    AetherBlobRegistry.instance.release(
      stateStore,
      blobId,
      owner: _blobOwner(isTrusted: true),
    );
    if (!_disposed && cb.isNotEmpty) {
      await _resolvePluginResult(
        ClientPluginResult.http(cb, 200, ''),
        context: context,
      );
    }
  }

  Future<void> _handleBlobUrlPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
    BuildContext? context,
  }) async {
    final cb = call.callbackId;
    if (!isTrusted || isMcpAppGuest) {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(
            cb,
            'SecurityError: Aether.blobs is only available on trusted routes',
          ),
          context: context,
        );
      }
      return;
    }
    final blobId = call.blobId ?? '';
    if (!AetherBlobRegistry.isValidBlobId(blobId)) {
      if (!_disposed && cb.isNotEmpty) {
        await _resolvePluginResult(
          ClientPluginResult.error(cb, 'Aether.blobs.url: blobId is invalid'),
          context: context,
        );
      }
      return;
    }
    if (_disposed || cb.isEmpty) {
      return;
    }
    final exists =
        AetherBlobRegistry.instance.stat(
          stateStore,
          blobId,
          owner: _blobOwner(isTrusted: true),
        ) !=
        null;
    await _resolvePluginResult(
      ClientPluginResult.http(
        cb,
        200,
        exists ? '${AetherBlobRegistry.urlPrefix}$blobId' : '',
      ),
      context: context,
    );
  }

  /// Current depth of the per-route same-route location stack (for tests/hosts).
  int get locationStackDepth => _locationStack.length;

  /// Clears the per-route same-route location stack and listeners on route change.
  ///
  /// Pass `bumpEpoch: false` when clearing a shared-store child `LAZY_VIEW`
  /// dispatcher or sibling stacks after the triggering dispatcher already
  /// bumped `_aether_loc_epoch`.
  void clearLocationStack({bool bumpEpoch = true}) {
    _locationStack.clear();
    _locationSubscribers.clear();
    if (bumpEpoch) {
      _locationEpoch++;
      if (!_disposed && !stateStore.isDisposed) {
        stateStore.setStringQuiet('_aether_loc_epoch', '$_locationEpoch');
      }
    }
    if (!_disposed && canPopLocation.value) {
      canPopLocation.value = false;
    }
  }

  /// Updates `sys.active_route` for an in-page `<Router>` transition. When
  /// switching between two distinct non-empty routes, re-seeds
  /// `_aether_loc_route` and calls [clearLocationStack] (bumping
  /// `_aether_loc_epoch`) before publishing `sys.active_route` so stale
  /// same-route entries from the previous sub-route are dropped before the new
  /// sub-route observes it. Initial `"" -> initialRoute` mounts preserve any
  /// host deep-link `_aether_loc_route` and stack.
  void setInPageActiveRoute(String newRoute) {
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    final oldActive = stateStore.getString('sys.active_route') ?? '';
    if (oldActive.isNotEmpty && newRoute.isNotEmpty && oldActive != newRoute) {
      stateStore.setStringQuiet('_aether_loc_route', newRoute);
      clearLocationStack();
      onLocationCleared?.call();
    }
    stateStore.setString('sys.active_route', newRoute);
  }

  static String _truncateUtf8(String value, int maxBytes) {
    final bytes = utf8.encode(value);
    if (bytes.length <= maxBytes) {
      return value;
    }
    var end = maxBytes;
    while (end > 0 && (bytes[end] & 0xC0) == 0x80) {
      end--;
    }
    return utf8.decode(bytes.sublist(0, end), allowMalformed: true);
  }

  static (String, String, String) _parseLocationRoute(String raw) {
    final hIdx = raw.indexOf('#');
    final hash = hIdx >= 0 && hIdx + 1 < raw.length
        ? _truncateUtf8(raw.substring(hIdx), _maxLocationHashBytes)
        : '';
    final beforeHash = hIdx >= 0 ? raw.substring(0, hIdx) : raw;
    final qIdx = beforeHash.indexOf('?');
    final search = qIdx >= 0 && qIdx + 1 < beforeHash.length
        ? _truncateUtf8(beforeHash.substring(qIdx), _maxLocationSearchBytes)
        : '';
    final pathname = _truncateUtf8(
      qIdx >= 0 ? beforeHash.substring(0, qIdx) : beforeHash,
      _maxLocationPathnameBytes,
    );
    return (pathname, search, hash);
  }

  void _handleRouterUpdateLocationPlugin(
    ClientPluginCall call, {
    required bool isTrusted,
  }) {
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    final rawSearch = call.locationSearch ?? '';
    final rawHash = call.locationHash ?? '';
    final normSearch = rawSearch == '?' ? '' : rawSearch;
    final normHash = rawHash == '#' ? '' : rawHash;
    final rawState = call.locationStateJson ?? 'null';
    final normState = rawState.isEmpty ? 'null' : rawState;
    final allowTitle = isTrusted && !isMcpAppGuest;
    final effHasTitle = allowTitle && (call.locationHasTitle ?? false);
    final effTitle = effHasTitle ? (call.locationTitle ?? '') : '';
    final replace = call.locationReplace ?? false;
    if ((normSearch.isNotEmpty && !normSearch.startsWith('?')) ||
        (normHash.isNotEmpty && !normHash.startsWith('#')) ||
        utf8.encode(normSearch).length > _maxLocationSearchBytes ||
        utf8.encode(normHash).length > _maxLocationHashBytes ||
        utf8.encode(normState).length > _maxHostInvokeValueBytes ||
        (effHasTitle &&
            utf8.encode(effTitle).length > _maxLocationTitleBytes)) {
      return;
    }
    if (_locationStack.isEmpty) {
      final seededLoc = stateStore.getString('_aether_loc_route') ?? '';
      final activeLoc = stateStore.getString('sys.active_route') ?? '';
      final seedRoute = seededLoc.isNotEmpty
          ? seededLoc
          : (_currentRoutePath.isNotEmpty ? _currentRoutePath : activeLoc);
      final (pathname, search, hash) = _parseLocationRoute(seedRoute);
      final initHasTitle = allowTitle && initialRouteTitle.isNotEmpty;
      _locationStack.add(
        _RouterLocationEntry(
          pathname: pathname,
          search: search,
          hash: hash,
          stateJson: 'null',
          hasTitle: initHasTitle,
          title: initHasTitle ? initialRouteTitle : '',
          allowTitle: initHasTitle,
        ),
      );
    }
    final top = _locationStack.last;
    if (!replace &&
        top.search == normSearch &&
        top.hash == normHash &&
        top.stateJson == normState) {
      return;
    }
    final inheritTitle =
        allowTitle && !effHasTitle && top.allowTitle && top.hasTitle;
    final entry = _RouterLocationEntry(
      pathname: top.pathname,
      search: normSearch,
      hash: normHash,
      stateJson: normState,
      hasTitle: effHasTitle || inheritTitle,
      title: effHasTitle ? effTitle : (inheritTitle ? top.title : ''),
      allowTitle: effHasTitle || inheritTitle,
    );
    if (replace) {
      _locationStack[_locationStack.length - 1] = entry;
    } else {
      if (_locationStack.length >= _maxLocationStackDepth) {
        _locationStack.removeAt(0);
      }
      _locationStack.add(entry);
    }
    if (effHasTitle && (!top.hasTitle || top.title != effTitle)) {
      onTitleChanged?.call(effTitle);
    }
    final canPop = _locationStack.length > 1;
    if (!_disposed && canPopLocation.value != canPop) {
      canPopLocation.value = canPop;
    }
  }

  /// Pops the top same-route location entry when depth > 1 and notifies Boa.
  bool popLocation() {
    if (_disposed || stateStore.isDisposed || _locationStack.length <= 1) {
      return false;
    }
    final popped = _locationStack.removeLast();
    final prev = _locationStack.last;
    final canPop = _locationStack.length > 1;
    if (canPopLocation.value != canPop) {
      canPopLocation.value = canPop;
    }
    if (prev.allowTitle &&
        prev.hasTitle &&
        stateStore.isRouteTrusted &&
        !isMcpAppGuest &&
        (!popped.hasTitle || prev.title != popped.title)) {
      onTitleChanged?.call(prev.title);
    }
    final envelope = jsonEncode(<String, Object>{
      'kind': 'pop',
      'pathname': prev.pathname,
      'search': prev.search,
      'hash': prev.hash,
      'stateJson': prev.stateJson,
      'hasTitle': prev.hasTitle && prev.allowTitle,
      'title': prev.allowTitle ? prev.title : '',
      'source': 'pop',
      'depth': _locationStack.length,
    });
    for (final cbId in _locationSubscribers.values.toList()) {
      if (!_disposed && !stateStore.isDisposed && cbId.isNotEmpty) {
        unawaited(
          _resolvePluginResult(ClientPluginResult.http(cbId, 200, envelope)),
        );
      }
    }
    return true;
  }
}

final class _RouterLocationEntry {
  const _RouterLocationEntry({
    required this.pathname,
    required this.search,
    required this.hash,
    required this.stateJson,
    required this.hasTitle,
    required this.title,
    this.allowTitle = false,
  });

  final String pathname;
  final String search;
  final String hash;
  final String stateJson;
  final bool hasTitle;
  final String title;
  final bool allowTitle;
}

final class _FetchAbortedSentinel implements Exception {
  const _FetchAbortedSentinel();
}
