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
import 'dart:math' as math;

import 'package:ffi/ffi.dart' as pkg_ffi;
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart' hide ActionDispatcher;

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../layout/flex_layout.dart';
import '../mcp/agent_tool_bridge.dart';
import '../mcp/mcp_app_host.dart';
import '../native_views/native_view_registry.dart';
import '../network/layout_stream.dart';
import '../network/network_client.dart';
import '../network/sse_client.dart';
import '../protocol/client_protocol.dart';
import '../security/untrusted_dialog.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import 'action_dispatcher.dart';
import 'auth_offline_telemetry.dart';
import 'fonts.dart';
import 'form_components.dart';
import 'html_renderer.dart';
import 'media_playback.dart';
import 'node_gestures.dart';
import 'node_style.dart';
import 'scroll_primitives.dart';
import 'visibility.dart';

/// HTML / Aether `popover_mode` semantics (`auto`, `hint`, `manual`).
enum PopoverMode {
  /// Light-dismissed on outside tap/Escape; mutually exclusive with other `auto` popovers.
  auto,

  /// Light-dismissed on outside tap/Escape; coexists with open `auto` popovers.
  hint,

  /// Dismissed only via an explicit `popover_target_action` (`hide` / `toggle`).
  manual,
}

/// Parses a `UINode.popover_mode` string, returning `null` when empty (`""`) and
/// defaulting unrecognized non-empty strings to [PopoverMode.manual] per HTML spec.
PopoverMode? aetherPopoverModeOf(String raw) {
  final trimmed = raw.trim().toLowerCase();
  if (trimmed.isEmpty) {
    return null;
  }
  return switch (trimmed) {
    'auto' => PopoverMode.auto,
    'hint' => PopoverMode.hint,
    _ => PopoverMode.manual,
  };
}

bool _platformInitialized = false;

void _ensureFlutterPlatformTag() {
  ensureDefaultAetherTokensLoaded();
  if (_platformInitialized) {
    return;
  }
  withUtf8Bytes('flutter', core.c_aether_set_native_platform);
  _platformInitialized = true;
}

/// Lightweight per-handle [ChangeNotifier] used for surgical widget and layout
/// invalidation without rebuilding unaffected subtrees.
final class _HandlePulseNotifier extends ChangeNotifier {
  void pulse() => notifyListeners();
}

/// Controller owning the native `AetherHostState`, `AotEngine`, `LayoutCache`,
/// `Router`, [StateStore], [NativeViewRegistry], and
/// [ActionDispatcher] for an `AetherHost`.
final class RuntimeController extends ChangeNotifier {
  /// Creates a runtime controller, optionally sharing an external [stateStore]
  /// or [nativeViewRegistry].
  RuntimeController({
    StateStore? stateStore,
    NativeViewRegistry? nativeViewRegistry,
    TransportDelegate? transportDelegate,
    UntrustedNavigationHandler? untrustedNavigationHandler,
    FilePickerAdapter? filePickerAdapter,
    SecureStorageAdapter? secureStorageAdapter,
    String? secureStorageNamespace,
    this.mediaPlayerAdapter,
    this.cameraViewAdapter,
    this.webViewAdapter,
    this.telemetryAdapter,
    bool isTrustedRoute = true,
    this.isMcpAppGuest = false,
    String guestNamespace = '',
  }) : _filePickerAdapter = filePickerAdapter,
       _secureStorageAdapter = isMcpAppGuest ? null : secureStorageAdapter,
       _secureStorageNamespace = isMcpAppGuest ? null : secureStorageNamespace,
       _ownsStateStore = stateStore == null,
       stateStore = stateStore ?? StateStore(isTrusted: isTrustedRoute),
       nativeViewRegistry = nativeViewRegistry ?? NativeViewRegistry() {
    core.ensureAetherDartApiDlInitialized();
    _ensureFlutterPlatformTag();

    _viewportPtr = core.c_aether_viewport_new();
    _layoutCachePtr = core.c_aether_layout_cache_new();
    if (_viewportPtr == 0 || _layoutCachePtr == 0) {
      if (_viewportPtr != 0) {
        core.c_aether_viewport_free(_viewportPtr);
        _viewportPtr = 0;
      }
      if (_layoutCachePtr != 0) {
        core.c_aether_layout_cache_free(_layoutCachePtr);
        _layoutCachePtr = 0;
      }
      if (_ownsStateStore) {
        this.stateStore.dispose();
      }
      throw StateError(
        'Failed to allocate native AetherHostState/LayoutCache.',
      );
    }
    core.c_aether_viewport_bind_state_store(
      _viewportPtr,
      this.stateStore.nativePtr,
    );
    core.c_aether_viewport_bind_layout_cache(_viewportPtr, _layoutCachePtr);

    _aotEnginePtr = core.c_aether_aot_engine_new(
      this.stateStore.nativePtr,
      _layoutCachePtr,
    );
    _routerPtr = _aotEnginePtr != 0
        ? core.c_aether_aot_get_router(_aotEnginePtr)
        : 0;

    actionDispatcher = ActionDispatcher(
      stateStore: this.stateStore,
      aotEnginePtr: _aotEnginePtr,
      routerPtr: _routerPtr,
      transportDelegate: transportDelegate,
      untrustedNavigationHandler: untrustedNavigationHandler,
      onNavigateLayoutBytes: (path, bytes) {
        final root = _rootController;
        root._currentPath = path;
        root.actionDispatcher.currentRoutePath = path;
        root._setNativeStateQuiet('sys.active_route', path);
        root.loadLayoutBytes(bytes);
      },
      onRouterCommand: _handleRouterCommand,
      onReloadRequested: (path) {
        final root = _rootController;
        unawaited(
          root._reloadRoute(
            (path != null && path.isNotEmpty) ? path : root._currentPath,
          ),
        );
      },
      onFocusNode: _handleFocusCommand,
      onScrollNode: _handleScrollCommand,
      onScrollNodeItem: _handleScrollItemCommand,
      onScrollIntoView: _handleScrollIntoViewCommand,
      onDialogRequest: _handleDialogRequest,
      onCloseNodeDialog: _handleNodeDialogToggle,
      onTitleChanged: (nextTitle) {
        final root = _rootController;
        root._titleOverride = nextTitle;
        root.notifyListeners();
      },
      onLocaleChanged: (nextLocale) {
        final root = _rootController;
        root._localeOverride = nextLocale;
        root._attachedClient?.localeOverride = nextLocale;
        root.notifyListeners();
      },
      isMcpAppGuest: isMcpAppGuest,
      guestNamespace: guestNamespace,
    );

    this.stateStore.addKeyListener(_onStateKeyChanged);
    actionDispatcher.formDataCollector = collectFormData;
    actionDispatcher.onLocationCleared = () =>
        _rootController._clearSharedLocationStacks(except: actionDispatcher);
    actionDispatcher.filePickerAdapter = _filePickerAdapter;
    actionDispatcher.secureStorageAdapter = isMcpAppGuest
        ? null
        : _secureStorageAdapter;
    actionDispatcher.secureStorageNamespace = isMcpAppGuest
        ? null
        : _secureStorageNamespace;
  }

  /// Whether this controller hosts a mounted native `.pb` `<McpApp>` guest
  /// screen: an isolated store, Boa realm, and dispatcher that never registers
  /// `AgentTools` and is denied host navigation and privileged platform APIs.
  final bool isMcpAppGuest;

  /// The implicit form of fields outside any named `<form>`.
  static const String _defaultFormId = 'default';

  /// Live user-edited values of unbound form controls, keyed by owning form ID
  /// and `form_field_name` (cleared on layout replacement, form reset, or when
  /// an agent tool refills the field).
  final Map<String, Map<String, String>> _formFieldDrafts =
      <String, Map<String, String>>{};

  /// Returns the bound state key of [node] (`input_state_key`, else a direct
  /// `value` / `checked` / `selected` state binding), or empty when unbound.
  static String fieldStateKey(UpbNode node, int vp) {
    if (vp == 0 || !node.isValid) {
      return '';
    }
    final inputKey = node.inputStateKey(vp);
    if (inputKey.isNotEmpty) {
      return inputKey;
    }
    final count = node.stateBindingsCount(vp);
    for (var i = 0; i < count; i++) {
      final field = node.stateBindingsField(vp, i);
      final isControlField = switch (field) {
        BindingField.BINDING_FIELD_VALUE_VALUE ||
        BindingField.BINDING_FIELD_INPUT_STATE_KEY_VALUE ||
        BindingField.BINDING_FIELD_CHECKED_VALUE ||
        BindingField.BINDING_FIELD_IS_SELECTED_VALUE => true,
        0 => switch (node.stateBindingsKey(vp, i)) {
          'value' || 'checked' || 'selected' => true,
          _ => false,
        },
        _ => false,
      };
      if (isControlField) {
        final astBytes = upbReadBytes(
          (ob, bc) =>
              c_upb_tree_state_binding_ast_bytes(vp, node.handle, i, ob, bc),
        );
        if (astBytes != null && astBytes.isNotEmpty) {
          final key = ExprReads.fromAstBytes(astBytes)?.stateKey ?? '';
          if (key.isNotEmpty) {
            return key;
          }
        }
      }
    }
    return '';
  }

  /// Resolves the owning form ID of [node] (`form_id`, else the nearest named
  /// `<form>` ancestor, else `'default'`).
  String owningFormIdFor(UpbNode node) {
    final vp = _viewportPtr;
    if (_disposed || vp == 0 || !tree.isValid(node)) {
      return _defaultFormId;
    }
    final explicit = node.formId(vp);
    if (explicit.isNotEmpty) {
      return explicit;
    }
    var curr = tree.parentOf(node);
    while (curr.isValid) {
      if (SemanticTag.fromValue(curr.semanticTag(vp)) == SemanticTag.form) {
        final id = curr.id(vp);
        if (id.isNotEmpty) {
          return id;
        }
      }
      curr = tree.parentOf(curr);
    }
    return _defaultFormId;
  }

  /// Records or clears (`value == null`) a live user draft for [fieldName] in
  /// [formNodeId], optionally pulsing [nodeHandle] to rebuild its widget.
  void setFormFieldValue(
    String formNodeId,
    String fieldName,
    String? value, {
    int? nodeHandle,
  }) {
    if (fieldName.isEmpty) {
      return;
    }
    final targetFormId = formNodeId.isEmpty ? _defaultFormId : formNodeId;
    if (value == null) {
      final map = _formFieldDrafts[targetFormId];
      map?.remove(fieldName);
      if (map != null && map.isEmpty) {
        _formFieldDrafts.remove(targetFormId);
      }
    } else {
      (_formFieldDrafts[targetFormId] ??= <String, String>{})[fieldName] =
          value;
    }
    if (nodeHandle != null) {
      _nodeNotifiers[nodeHandle]?.pulse();
    }
  }

  /// Returns any live user draft recorded for [fieldName] in [formNodeId].
  String? getFormFieldValue(String formNodeId, String fieldName) {
    if (fieldName.isEmpty) {
      return null;
    }
    final targetFormId = formNodeId.isEmpty ? _defaultFormId : formNodeId;
    return _formFieldDrafts[targetFormId]?[fieldName];
  }

  String _resolveControlValue(
    UpbNode node,
    int vp,
    String formId, {
    required bool isTrusted,
  }) {
    final id = node.id(vp);
    final slotKey = id.isNotEmpty ? id : 'h_${node.handle}';
    final boundKey = fieldStateKey(node, vp);
    final fieldName = node.formFieldName(vp);
    final draft = getFormFieldValue(formId, fieldName);
    final liveText = _textControllers[slotKey]?.text;
    if (boundKey.isNotEmpty) {
      return stateStore.getString(
            StateWriteGate.controlReadKey(key: boundKey, isTrusted: isTrusted),
          ) ??
          draft ??
          liveText ??
          node.textValue(vp);
    }
    return draft ??
        liveText ??
        (fieldName.isNotEmpty
            ? stateStore.getString(
                StateWriteGate.controlReadKey(
                  key: fieldName,
                  isTrusted: isTrusted,
                ),
              )
            : null) ??
        node.textValue(vp);
  }

  /// The field values of [formNodeId] (empty: the implicit `default` form),
  /// keyed by `form_field_name`, for `SERIALIZE_FORM`.
  ///
  /// The same arena walk as Android's and iOS's `collectFormData`: every node
  /// owned by the form (its explicit `form_id`, else the nearest named
  /// `<form>` ancestor, else `default`) that names a field contributes its
  /// bound state (read through the control read gate, so an untrusted route's
  /// `storage.` field submits its sandboxed value), else its live draft, else
  /// its `text_value`.
  Map<String, String> collectFormData(String formNodeId) {
    final vp = _viewportPtr;
    final data = <String, String>{};
    if (_disposed || vp == 0) {
      return data;
    }
    final formId = formNodeId.isEmpty ? _defaultFormId : formNodeId;
    final upb = tree;
    final isTrusted = stateStore.isRouteTrusted;
    String? namedFormId(UpbNode node) {
      if (SemanticTag.fromValue(node.semanticTag(vp)) != SemanticTag.form) {
        return null;
      }
      final id = node.id(vp);
      return id.isEmpty ? null : id;
    }

    void walk(UpbNode node, String ancestorFormId) {
      if (!upb.isValid(node)) {
        return;
      }
      final childAncestor =
          namedFormId(node) ??
          ((formId != _defaultFormId && node.id(vp) == formId)
              ? formId
              : null) ??
          ancestorFormId;
      final explicit = node.formId(vp);
      final owner = explicit.isNotEmpty ? explicit : childAncestor;
      if (owner == formId) {
        final fieldName = node.formFieldName(vp);
        if (fieldName.isNotEmpty && !data.containsKey(fieldName)) {
          data[fieldName] = _resolveControlValue(
            node,
            vp,
            formId,
            isTrusted: isTrusted,
          );
        }
      }
      final count = upb.childCount(node);
      for (var i = 0; i < count; i++) {
        walk(upb.childAt(node, i), childAncestor);
      }
    }

    walk(upb.root, _defaultFormId);
    return data;
  }

  final bool _ownsStateStore;

  /// Reactive state store bound to this viewport.
  final StateStore stateStore;

  /// Registry of custom/native Flutter views (`UINode.custom_type`).
  final NativeViewRegistry nativeViewRegistry;

  FilePickerAdapter? _filePickerAdapter;

  /// Optional host adapter for `<input type="file">` and
  /// `Aether.device.showFilePicker()`. Returning `null` reports `unavailable`,
  /// an empty list reports `cancelled`, and a non-empty list reports `picked`.
  FilePickerAdapter? get filePickerAdapter => _filePickerAdapter;

  set filePickerAdapter(FilePickerAdapter? adapter) {
    _filePickerAdapter = adapter;
    actionDispatcher.filePickerAdapter = adapter;
  }

  SecureStorageAdapter? _secureStorageAdapter;

  /// Optional host adapter backing `Aether.secureStorage` on trusted routes.
  SecureStorageAdapter? get secureStorageAdapter => _secureStorageAdapter;

  set secureStorageAdapter(SecureStorageAdapter? adapter) {
    _secureStorageAdapter = isMcpAppGuest ? null : adapter;
    actionDispatcher.secureStorageAdapter = isMcpAppGuest ? null : adapter;
  }

  /// Sends an event to the screen's script, which listens with
  /// `Aether.onHostEvent(type, handler)`: a file opened from another app, a
  /// keyboard shortcut. [payload] is anything `jsonEncode` takes.
  ///
  /// An event nobody listens for yet is held, so one sent at a cold start or
  /// just before a navigation is not lost. It goes to the first trusted route
  /// with a listener for [type]. At most 64 events and 1 MiB are held; past
  /// that the oldest are dropped.
  ///
  /// Returns false when the event was refused: [type] is empty or over 256
  /// bytes, the payload is over 256 KiB or 16 levels, this controller is
  /// disposed, or it shows an MCP App or another origin's app.
  bool emitHostEvent(String type, [Object? payload]) =>
      actionDispatcher.emitHostEvent(type, jsonEncode(payload));

  String? _secureStorageNamespace;

  /// Optional isolation namespace (e.g. `sessionOrigin`) for
  /// `Aether.secureStorage`.
  String? get secureStorageNamespace => _secureStorageNamespace;

  set secureStorageNamespace(String? namespace) {
    _secureStorageNamespace = isMcpAppGuest ? null : namespace;
    actionDispatcher.secureStorageNamespace = isMcpAppGuest ? null : namespace;
  }

  /// Optional host adapter for `<video>` / `<audio>` native playback.
  MediaPlayerAdapter? mediaPlayerAdapter;

  /// Optional host adapter for `<CameraView>` live preview.
  CameraViewAdapter? cameraViewAdapter;

  /// Optional host adapter for untrusted/sandboxed `<Html>` embeds.
  WebViewAdapter? webViewAdapter;

  /// Optional host telemetry sink for node impressions and interactions.
  TelemetryAdapter? telemetryAdapter;

  AuthManager? _authManager;

  void _syncClientSseAuthDelegate() {
    final client = _attachedClient;
    if (client == null) {
      return;
    }
    final auth = _authManager;
    final isSessionScoped =
        actionDispatcher.secureStorageNamespace != null &&
        actionDispatcher.secureStorageNamespace!.isNotEmpty;
    if (auth == null || isMcpAppGuest || isSessionScoped) {
      client.sseAuthDelegate = null;
      return;
    }
    client.sseAuthDelegate = SseAuthDelegate(
      shouldAuthorize: (uri) =>
          auth.credentialProvider != null &&
          auth.policy
              .attachment(
                AuthRequest(
                  kind: AuthRequestKind.resource,
                  url: uri.toString(),
                  appOrigin: client.baseUri.origin,
                  trusted: stateStore.isRouteTrusted,
                ),
              )
              .isEnabled,
      headersForRequest: (uri) => auth.headersForRequest(
        AuthRequest(
          kind: AuthRequestKind.resource,
          url: uri.toString(),
          appOrigin: client.baseUri.origin,
          trusted: stateStore.isRouteTrusted,
        ),
      ),
      executeWith401Retry: (uri, send) => auth.executeWith401Retry<Object?>(
        request: AuthRequest(
          kind: AuthRequestKind.resource,
          url: uri.toString(),
          appOrigin: client.baseUri.origin,
          trusted: stateStore.isRouteTrusted,
        ),
        send: send,
      ),
    );
  }

  /// Optional authentication manager bound to this runtime.
  AuthManager? get authManager => _authManager;
  set authManager(AuthManager? value) {
    _authManager = value;
    actionDispatcher.authManager = value;
    if (value != null) {
      value.layoutCachePtr = _layoutCachePtr;
      value.offlineQueue ??= _offlineQueue;
      value.bindToDispatcher(actionDispatcher);
    } else {
      actionDispatcher.authHandler = null;
    }
    _syncClientSseAuthDelegate();
  }

  OfflineQueue? _offlineQueue;

  /// Optional persistent offline server action queue bound to this runtime.
  OfflineQueue? get offlineQueue => _offlineQueue;
  set offlineQueue(OfflineQueue? value) {
    _offlineQueue = value;
    actionDispatcher.offlineQueue = value;
    if (value != null) {
      _authManager?.offlineQueue ??= value;
    }
  }

  NotificationsManager? _notificationsManager;

  /// Optional push notifications manager bound to this runtime.
  NotificationsManager? get notificationsManager => _notificationsManager;
  set notificationsManager(NotificationsManager? value) {
    _notificationsManager = value;
    if (value != null) {
      value.bindToDispatcher(actionDispatcher);
    } else {
      actionDispatcher.notificationsHandler = null;
    }
  }

  /// Route prefetch coordinator (`UINode.prefetch_strategy`).
  late final RoutePrefetch routePrefetch = RoutePrefetch(
    stateStore: stateStore,
  );

  /// Shared media session arbiter coordinating concurrent `<video>` / `<audio>`
  /// nodes in this viewport.
  final MediaSessionArbiter mediaSessionArbiter = MediaSessionArbiter();

  /// Command and action dispatcher bound to this runtime.
  late final ActionDispatcher actionDispatcher;

  int _viewportPtr = 0;
  int _layoutCachePtr = 0;
  int _aotEnginePtr = 0;
  int _routerPtr = 0;
  bool _disposed = false;
  bool _applyingStateUpdate = false;

  String _currentPath = '/';
  String? _titleOverride;
  String? _localeOverride;
  int _nativeAssetScope = 0;
  String _loadedScriptModule = '';
  UpbTree? _retainedTreeSnapshot;
  final Map<String, Uint8List> _registeredRouteBytes = <String, Uint8List>{};
  final List<({String path, Uint8List layoutBytes})> _navigationStack =
      <({String path, Uint8List layoutBytes})>[];

  /// Optional host callback invoked when `ReloadScreen` or `RefreshViewport`
  /// requests a route refresh (matching iOS `AetherHost.onRefreshRequired`
  /// and Android `routeRefreshHandler`).
  void Function(String path)? onRefreshRequired;

  NetworkClient? _attachedClient;
  bool? _previousSystemIsDark;
  bool _themeSeededWithoutSystem = false;
  bool? _lastAppliedDark;
  bool? _lastAppliedHighContrast;
  double? _lastViewportWidth;
  double? _lastViewportHeight;
  double? _lastFontScale;
  DialogRequest? _activeDialogRequest;
  WidgetBuilder? _customModalOverlay;
  final Map<String, String> _validationErrors = <String, String>{};
  RuntimeController? _parentController;
  final Set<RuntimeController> _childControllers = <RuntimeController>{};

  RuntimeController get _rootController {
    var cur = this;
    while (cur._parentController != null && !cur._parentController!._disposed) {
      cur = cur._parentController!;
    }
    return cur;
  }

  /// Root viewport controller owning the top-level screen (returns `this` when
  /// this controller is not a `LAZY_VIEW` sub-viewport).
  RuntimeController get rootController => _rootController;

  /// Active custom modal overlay (select picker sheet, date/time/color picker).
  WidgetBuilder? get customModalOverlay => _customModalOverlay;

  /// Displays a custom modal overlay inside the viewport's overlay layer.
  void showCustomModalOverlay(WidgetBuilder builder) {
    final root = _rootController;
    if (root._disposed) {
      return;
    }
    root._customModalOverlay = builder;
    root.notifyListeners();
  }

  /// Dismisses any active custom modal overlay.
  void dismissCustomModalOverlay() {
    final root = _rootController;
    if (root._disposed || root._customModalOverlay == null) {
      return;
    }
    root._customModalOverlay = null;
    root.notifyListeners();
  }

  /// Returns the current inline validation error message for [slotKey], if any.
  String? validationErrorFor(String slotKey) => _validationErrors[slotKey];

  /// Sets or clears the inline validation error message for [slotKey].
  void setValidationError(String slotKey, String? message, {int? nodeHandle}) {
    if (_disposed) {
      return;
    }
    final clean = (message == null || message.isEmpty) ? null : message;
    final prev = _validationErrors[slotKey];
    if (prev == clean) {
      return;
    }
    if (clean == null) {
      _validationErrors.remove(slotKey);
    } else {
      _validationErrors[slotKey] = clean;
    }
    if (nodeHandle != null) {
      _nodeNotifiers[nodeHandle]?.pulse();
    }
    notifyListeners();
  }

  static const Set<String> _invalidActionTriggers = <String>{
    'onInvalid',
    'invalid',
    'on_invalid',
    'ACTION_TRIGGER_ON_INVALID',
  };

  /// Validates all form controls owned by [formNodeId] (empty: `default`),
  /// recording inline error messages, firing `onInvalid` actions on failing
  /// controls, and returning `true` iff every control is valid.
  bool validateForm(String formNodeId, {BuildContext? context}) {
    final vp = _viewportPtr;
    if (_disposed || vp == 0) {
      return true;
    }
    final formId = formNodeId.isEmpty ? _defaultFormId : formNodeId;
    final upb = tree;
    final isTrusted = stateStore.isRouteTrusted;
    var allValid = true;

    String? namedFormId(UpbNode node) {
      if (SemanticTag.fromValue(node.semanticTag(vp)) != SemanticTag.form) {
        return null;
      }
      final id = node.id(vp);
      return id.isEmpty ? null : id;
    }

    void walk(UpbNode node, String ancestorFormId) {
      if (!upb.isValid(node)) {
        return;
      }
      final childAncestor =
          namedFormId(node) ??
          ((formId != _defaultFormId && node.id(vp) == formId)
              ? formId
              : null) ??
          ancestorFormId;
      final explicit = node.formId(vp);
      final owner = explicit.isNotEmpty ? explicit : childAncestor;
      if (owner == formId) {
        final nodeType = NodeType.fromValue(node.type(vp));
        final isControl =
            nodeType == NodeType.input ||
            nodeType == NodeType.picker ||
            nodeType == NodeType.datePicker ||
            node.validationRulesCount(vp) > 0 ||
            (node.hasA11yRequired(vp) && node.a11yRequired(vp));
        if (isControl && !node.disabled(vp)) {
          final id = node.id(vp);
          final slotKey = id.isNotEmpty ? id : 'h_${node.handle}';
          final currentVal = _resolveControlValue(
            node,
            vp,
            formId,
            isTrusted: isTrusted,
          );
          final err = evaluateAetherNodeValidation(
            tree: upb,
            node: node,
            value: currentVal,
            evaluateExpr: actionDispatcher.evaluateExpr,
          );
          setValidationError(slotKey, err, nodeHandle: node.handle);
          if (err != null && err.isNotEmpty) {
            allValid = false;
            final actCount = node.actionsCount(vp);
            for (var i = 0; i < actCount; i++) {
              final trig = node.actionsTrigger(vp, i);
              if (_invalidActionTriggers.contains(trig)) {
                final bytes = upb.actionBytes(node, i);
                if (bytes != null && bytes.isNotEmpty) {
                  final decoded = ClientAction.fromProtoBytes(bytes);
                  if (decoded != null) {
                    unawaited(
                      actionDispatcher.dispatchAction(
                        decoded,
                        nodeKey: slotKey,
                        context: context,
                        userGesture: false,
                        event: <String, Object?>{
                          'value': currentVal,
                          'validationMessage': err,
                        },
                      ),
                    );
                  }
                }
              }
            }
          }
        }
      }
      final count = upb.childCount(node);
      for (var i = 0; i < count; i++) {
        walk(upb.childAt(node, i), childAncestor);
      }
    }

    walk(upb.root, _defaultFormId);
    return allValid;
  }

  /// Validates, serializes, and submits [formNodeId] (empty: `default`),
  /// dispatching its `onSubmit` actions before notifying any waiting agent
  /// tool ([AgentToolBridge.onFormSubmitted]).
  Future<bool> submitForm(String formNodeId, {BuildContext? context}) async {
    final vp = _viewportPtr;
    if (_disposed || vp == 0) {
      return false;
    }
    if (!validateForm(formNodeId, context: context)) {
      return false;
    }
    final formKeyName = formNodeId.isEmpty ? _defaultFormId : formNodeId;
    final fields = collectFormData(formNodeId);
    stateStore.writeGated(
      key: '__form_$formKeyName',
      value: encodeAetherFormPayloadJson(fields),
      source: StateWriteSource.layoutCommand,
      isTrusted: stateStore.isRouteTrusted,
    );
    final upb = tree;
    final formNode = formNodeId.isEmpty
        ? const UpbNode(0)
        : upb.findById(formNodeId);
    if (upb.isValid(formNode)) {
      final encType = resolveAetherEffectiveFormEncType(upb, formNode);
      final count = formNode.actionsCount(vp);
      for (var i = 0; i < count; i++) {
        final trig = formNode.actionsTrigger(vp, i);
        if (trig == 'onSubmit' || trig == 'submit') {
          final bytes = upb.actionBytes(formNode, i);
          if (bytes != null && bytes.isNotEmpty) {
            final decoded = ClientAction.fromProtoBytes(bytes);
            if (decoded != null) {
              await actionDispatcher.dispatchAction(
                decoded,
                nodeKey: formNodeId,
                context: context,
                event: const <String, Object?>{'type': 'submit'},
                userGesture: true,
                formEncType: encType,
              );
            }
          }
        }
      }
    }
    if (!_disposed && !isMcpAppGuest) {
      agentTools.onFormSubmitted(formKeyName);
    }
    return true;
  }

  /// Resets all form controls owned by [formNodeId] (empty: `default`) to their
  /// initial default values and clears any validation errors on those controls.
  void resetForm(String formNodeId) {
    final vp = _viewportPtr;
    if (_disposed || vp == 0) {
      return;
    }
    final formId = formNodeId.isEmpty ? _defaultFormId : formNodeId;
    final upb = tree;
    final isTrusted = stateStore.isRouteTrusted;

    String? namedFormId(UpbNode node) {
      if (SemanticTag.fromValue(node.semanticTag(vp)) != SemanticTag.form) {
        return null;
      }
      final id = node.id(vp);
      return id.isEmpty ? null : id;
    }

    _formFieldDrafts.remove(formId);
    stateStore.beginBatch();
    try {
      void walk(UpbNode node, String ancestorFormId) {
        if (!upb.isValid(node)) {
          return;
        }
        final childAncestor =
            namedFormId(node) ??
            ((formId != _defaultFormId && node.id(vp) == formId)
                ? formId
                : null) ??
            ancestorFormId;
        final explicit = node.formId(vp);
        final owner = explicit.isNotEmpty ? explicit : childAncestor;
        if (owner == formId) {
          final id = node.id(vp);
          final slotKey = id.isNotEmpty ? id : 'h_${node.handle}';
          setValidationError(slotKey, null, nodeHandle: node.handle);
          final nodeType = NodeType.fromValue(node.type(vp));
          final boundKey = fieldStateKey(node, vp);
          final fieldName = node.formFieldName(vp);
          final stateKey = boundKey.isNotEmpty ? boundKey : fieldName;
          String? defaultVal;
          if (nodeType == NodeType.checkbox ||
              nodeType == NodeType.switchVariant ||
              nodeType == NodeType.radioButton) {
            defaultVal = node.checked(vp) ? 'true' : 'false';
          } else if (nodeType == NodeType.slider) {
            final tv = node.textValue(vp);
            defaultVal = tv.isNotEmpty
                ? tv
                : (node.hasMinValueNumber(vp) ? node.minValueNumber(vp) : 0.0)
                      .toString();
          } else if (nodeType == NodeType.input ||
              nodeType == NodeType.picker ||
              nodeType == NodeType.datePicker ||
              stateKey.isNotEmpty) {
            defaultVal = node.textValue(vp);
          }
          if (defaultVal != null) {
            if (stateKey.isNotEmpty) {
              stateStore.writeGated(
                key: stateKey,
                value: defaultVal,
                source: StateWriteSource.layoutCommand,
                isTrusted: isTrusted,
              );
            }
            final tc = _textControllers[slotKey];
            if (tc != null && tc.text != defaultVal) {
              tc.value = TextEditingValue(
                text: defaultVal,
                selection: TextSelection.collapsed(offset: defaultVal.length),
              );
            }
          }
        }
        final count = upb.childCount(node);
        for (var i = 0; i < count; i++) {
          walk(upb.childAt(node, i), childAncestor);
        }
      }

      walk(upb.root, _defaultFormId);
    } finally {
      stateStore.commitBatch();
    }
  }

  /// Effective dark-mode flag honoring any in-app `sys.theme` /
  /// `sys.colorScheme` override (`'dark'` / `'light'`), falling back to
  /// [systemIsDark] (or the last observed system brightness).
  bool effectiveIsDark([bool? systemIsDark]) {
    if (_themeSeededWithoutSystem && systemIsDark != null) {
      return systemIsDark;
    }
    if (!_disposed && !stateStore.isDisposed) {
      final rawTheme =
          stateStore.getString('sys.theme')?.trim().toLowerCase() ?? '';
      if (rawTheme == 'dark') {
        return true;
      }
      if (rawTheme == 'light') {
        return false;
      }
      final rawScheme =
          stateStore.getString('sys.colorScheme')?.trim().toLowerCase() ?? '';
      if (rawScheme == 'dark') {
        return true;
      }
      if (rawScheme == 'light') {
        return false;
      }
      final rawIsDark =
          stateStore.getString('sys.is_dark')?.trim().toLowerCase() ?? '';
      if (rawIsDark == 'true' || rawIsDark == '1') {
        return true;
      }
      if (rawIsDark == 'false' || rawIsDark == '0') {
        return false;
      }
    }
    return systemIsDark ?? _previousSystemIsDark ?? _lastAppliedDark ?? false;
  }

  final Map<int, _HandlePulseNotifier> _nodeNotifiers =
      <int, _HandlePulseNotifier>{};
  final Map<int, _HandlePulseNotifier> _layoutNotifiers =
      <int, _HandlePulseNotifier>{};
  final Map<String, FocusNode> _focusNodes = <String, FocusNode>{};
  final Map<String, TextEditingController> _textControllers =
      <String, TextEditingController>{};

  /// The last evaluated `text_value` of each text field bound to no state key
  /// (its `value` is computed), by slot key.
  final Map<String, String> _unboundFieldValues = <String, String>{};
  final Map<String, GlobalKey<EditableTextState>> _editableTextKeys =
      <String, GlobalKey<EditableTextState>>{};
  final Map<String, ScrollController> _scrollControllers =
      <String, ScrollController>{};
  final Map<String, GlobalKey> _scrollRootKeys = <String, GlobalKey>{};
  final Map<
    String,
    ({
      int Function() itemCount,
      void Function(
        int index,
        String align, {
        required bool animated,
        int? durationMs,
      })
      scrollToItem,
    })
  >
  _scrollItemControllers =
      <
        String,
        ({
          int Function() itemCount,
          void Function(
            int index,
            String align, {
            required bool animated,
            int? durationMs,
          })
          scrollToItem,
        })
      >{};
  final Map<String, GlobalKey> _nodeGlobalKeys = <String, GlobalKey>{};
  final Set<int> _exitingNodeHandles = <int>{};
  final Map<String, int> _popoverLightDismissedAtMs = <String, int>{};

  /// Value-driven dialogs and drawers (a literal, expression, or unbound `open`)
  /// the user or a close command dismissed. One stays closed until its value
  /// turns false (or unmounts/hides) and then true again.
  final Set<String> _dismissedValueOverlays = <String>{};

  static String valueOverlayLatchKey(UpbNode node, int vp) {
    final id = node.id(vp);
    return id.isNotEmpty ? id : 'h:${node.handle}';
  }

  bool isValueOverlayDismissed(String latch) =>
      _dismissedValueOverlays.contains(latch);

  void dismissValueOverlay(String latch) {
    _dismissedValueOverlays.add(latch);
  }

  void retainValueOverlayLatches(Set<String> liveLatches) {
    _dismissedValueOverlays.retainAll(liveLatches);
  }

  bool _hasMountedLayout = false;
  bool _settlingLifecycleScopes = false;

  /// Mutually exclusive `Action.visibility_group` arbiter for this viewport.
  final VisibilityGroups visibilityGroups = VisibilityGroups();

  /// Per-viewport drop-target registry for `draggable` / `onDrop` gestures.
  final DropZoneRegistry dropZoneRegistry = DropZoneRegistry();

  /// Per-viewport carousel auto-advance timer controller.
  final ScrollAutoAdvanceController scrollAutoAdvance =
      ScrollAutoAdvanceController();

  /// Grace window (ms) after light-dismissing a popover during which tapping its
  /// invoker with `toggle` will not immediately re-open it.
  static const int popoverLightDismissGraceMs = 300;

  /// Canonical state key listing whitespace-separated IDs of `ERROR_BOUNDARY`
  /// nodes currently rendering their `FALLBACK` subtree.
  static const String errorBoundariesKey = 'sys.error_boundaries';

  /// State key listing the ids of the `SUSPENSE`s whose content is pending,
  /// separated by whitespace (README §7 rule 4d): each shows its `FALLBACK`,
  /// its content mounted but hidden. Derived from [suspenseSourcesKey].
  static const String suspensePendingKey = 'sys.suspense_pending';

  /// State key holding the registered suspension sources, as
  /// whitespace-separated `<suspenseId>|<sourceId>` tokens.
  static const String suspenseSourcesKey = 'sys.suspense_sources';

  /// State-store key naming the kinds of suspension source this client loads,
  /// written before each layout apply. The core seeds a `<suspenseId>|seed`
  /// token for every `SUSPENSE` whose content holds one, so it is pending from
  /// the layout's first frame (`STATE_SEMANTICS.md` §27 rule 5).
  static const String suspenseLoadersKey = 'sys.suspense_loaders';

  /// The kinds of suspension source the Flutter client loads: lazy views and
  /// MCP Apps.
  static const String suspenseLoaders = 'lazy_view mcp_app';

  /// The source id of a core-seeded token (`<suspenseId>|seed:<owner>`).
  static const String suspenseSeedSource = 'seed';

  /// The viewport a layout is about to be applied to: the core tags that
  /// apply's seeds `seed:<owner>`, so each viewport drops only its own (a lazy
  /// view's sub-viewport shares its owner's store).
  static const String suspenseSeedOwnerKey = 'sys.suspense_seed_owner';

  static bool _isSeedSource(String source, [String? owner]) =>
      source == suspenseSeedSource ||
      (owner == null
          ? source.startsWith('$suspenseSeedSource:')
          : source == '$suspenseSeedSource:$owner');
  static final RegExp _whitespacePattern = RegExp(r'\s+');

  /// Live native `AetherHostState` pointer (`0` after [dispose]).
  int get viewportPtr => _viewportPtr;

  /// Live native `AotEngine` pointer (`0` after [dispose]).
  int get aotEnginePtr => _aotEnginePtr;

  /// Live native `Router` pointer (`0` after [dispose]).
  int get routerPtr => _routerPtr;

  /// Whether this controller has been disposed.
  bool get isDisposed => _disposed;

  /// Read-only UPB tree facade over [viewportPtr].
  UpbTree get tree => UpbTree(_viewportPtr);

  /// The agent tools (`useTool`) of this controller's screen.
  late final AgentToolBridge agentTools = AgentToolBridge(this);

  /// Native-asset session scope (`c_aether_viewport_set_native_asset_scope`).
  ///
  /// `0` selects the host/global scope; non-zero scopes isolate out-of-line
  /// style tables and token sets per foreign-origin session and are inherited
  /// by child `LAZY_VIEW` sub-viewports created via
  /// [createSubViewportController].
  int get nativeAssetScope => _nativeAssetScope;
  set nativeAssetScope(int value) {
    _nativeAssetScope = value;
    if (!_disposed && _viewportPtr != 0) {
      core.c_aether_viewport_set_native_asset_scope(_viewportPtr, value);
    }
  }

  /// Resolves a screen-scoped theme variable (`--*`) on this viewport via
  /// `c_aether_viewport_get_theme_variable`, returning `null` if unset.
  String? getThemeVariable(String key) =>
      _disposed ? null : tree.getThemeVariable(key);

  /// Sets a runtime theme variable (`--*`) on this viewport via
  /// `c_aether_viewport_set_theme_variable` and notifies listeners.
  void setThemeVariable(String key, String value) {
    if (_disposed || _viewportPtr == 0) {
      return;
    }
    tree.setThemeVariable(key, value);
    _markRootWrappersDirty();
    _pulseAllMountedHandles();
    notifyListeners();
  }

  /// Companion JS script module (`UIScreen.script_module`) attached to the
  /// currently mounted screen (`c_aether_viewport_script_module`).
  String get scriptModule => _disposed ? '' : tree.scriptModule;

  /// Snapshot of the outgoing render tree captured immediately before the most
  /// recent layout transition (`c_aether_viewport_snapshot_tree`), or `null` if
  /// no transition has occurred.
  UpbTree? get retainedTreeSnapshot => _retainedTreeSnapshot;

  /// Creates an owned, read-only snapshot of the current render tree via
  /// `c_aether_viewport_snapshot_tree`. Call [UpbTree.disposeSnapshot] when no
  /// longer needed.
  UpbTree? snapshotTree() => _disposed ? null : tree.snapshotTree();

  /// Ordered route paths currently on this viewport's navigation backstack.
  List<String> get navigationBackStackPaths =>
      List<String>.unmodifiable(_navigationStack.map((f) => f.path));

  /// Current route path.
  String get currentPath => _currentPath;

  /// Active screen title (`SetMetadata` override or `c_aether_viewport_title`).
  String get title {
    final override = _titleOverride;
    if (override != null && override.isNotEmpty) {
      return override;
    }
    if (_viewportPtr == 0) {
      return '';
    }
    return upbReadString(
      (ob, bc) => core.c_aether_viewport_title(_viewportPtr, ob, bc),
    );
  }

  /// Active locale override set by `COMMAND_TYPE_SET_LOCALE`, if any.
  String? get localeOverride => _localeOverride;

  /// Active imperative dialog request (`alert` / `confirm` / `prompt`), if any.
  DialogRequest? get activeDialogRequest => _activeDialogRequest;

  /// Dismisses the active imperative dialog request without running callbacks.
  void clearDialogRequest() {
    if (_activeDialogRequest != null) {
      _activeDialogRequest = null;
      notifyListeners();
    }
  }

  /// Loads a serialized `StyleTable` (`tokens.flutter.*.pb` / style table) into
  /// the global native style registry.
  bool loadStyleTableBytes(Uint8List bytes) {
    ensureDefaultAetherTokensLoaded();
    return withNativeBytes(
      bytes,
      (ptr, len) => core.c_aether_load_style_table_bytes(ptr, len) != 0,
    );
  }

  /// Loads serialized design `TokenSet` bytes into the global token registry.
  bool loadTokensBytes(Uint8List bytes) {
    final loaded = withNativeBytes(
      bytes,
      (ptr, len) => core.c_aether_load_tokens_bytes(ptr, len) != 0,
    );
    if (loaded) {
      AppFonts.instance.sync();
    }
    return loaded;
  }

  /// Loads serialized `IconBundle` bytes into the global icon bundle registry.
  bool loadIconBundleBytes(Uint8List bytes) {
    return withNativeBytes(
      bytes,
      (ptr, len) => core.c_aether_load_icon_bundle_bytes(ptr, len) != 0,
    );
  }

  /// Clears any loaded `IconBundle` in the global icon bundle registry.
  void clearIconBundle() {
    core.c_aether_clear_icon_bundle();
  }

  /// Loads serialized `aether_seed.flutter.pb` seed bundle bytes.
  bool loadSeedBytes(Uint8List bytes) {
    final loaded = withNativeBytes(
      bytes,
      (ptr, len) => core.c_aether_load_native_seed(ptr, len) != 0,
    );
    withUtf8Bytes('flutter', core.c_aether_set_native_platform);
    if (loaded) {
      AppFonts.instance.sync();
    }
    return loaded;
  }

  /// Connects [client] as this controller's [TransportDelegate] and wires
  /// `onLayoutFetched` so remote navigations and SSE dev hot-reloads update the
  /// active viewport immediately.
  void attachClient(NetworkClient client) {
    _attachedClient = client;
    nativeAssetScope = client.nativeAssetScope;
    if (_localeOverride != null) {
      client.localeOverride = _localeOverride;
    }
    actionDispatcher.transportDelegate = client;
    actionDispatcher.baseUri = client.baseUri;
    client.onLayoutFetched = (bytes, {required routePath, required isTrusted}) {
      _setNativeStateQuiet('sys.active_route', routePath);
      loadLayoutBytes(bytes, routePath: routePath, isTrusted: isTrusted);
    };
    _syncClientSseAuthDelegate();
  }

  /// Network client attached via [attachClient], if any.
  NetworkClient? get attachedClient => _attachedClient;

  /// Optional per-controller HTTP fetcher override for `LAZY_VIEW` sub-layout
  /// requests (for deterministic testing or custom host transport).
  Future<({int statusCode, Uint8List body, Map<String, String> headers})>
  Function(Uri uri, Map<String, String> headers)?
  lazyViewFetcher;

  /// Creates an isolated child [RuntimeController] for a `LAZY_VIEW`
  /// sub-viewport sharing this controller's [stateStore],
  /// [nativeViewRegistry], transport, auth/offline/telemetry adapters, and
  /// environment metrics without taking ownership of [stateStore].
  RuntimeController createSubViewportController() {
    final sub = RuntimeController(
      stateStore: stateStore,
      nativeViewRegistry: nativeViewRegistry,
      transportDelegate: actionDispatcher.transportDelegate,
      untrustedNavigationHandler: actionDispatcher.untrustedNavigationHandler,
      isTrustedRoute: stateStore.isRouteTrusted,
    );
    sub._attachedClient = _attachedClient;
    sub.actionDispatcher.baseUri = actionDispatcher.baseUri;
    sub.nativeAssetScope = _nativeAssetScope;
    sub.onRefreshRequired = onRefreshRequired;
    sub._currentPath = _currentPath;
    sub._localeOverride = _localeOverride;
    sub._previousSystemIsDark = _previousSystemIsDark;
    sub._lastAppliedDark = _lastAppliedDark;
    sub._lastAppliedHighContrast = _lastAppliedHighContrast;
    sub._lastViewportWidth = _lastViewportWidth;
    sub._lastViewportHeight = _lastViewportHeight;
    sub._lastFontScale = _lastFontScale;
    sub.filePickerAdapter = filePickerAdapter;
    if (!isMcpAppGuest && !sub.isMcpAppGuest) {
      sub.secureStorageAdapter = secureStorageAdapter;
      sub.secureStorageNamespace = secureStorageNamespace;
    }
    sub.mediaPlayerAdapter = mediaPlayerAdapter;
    sub.cameraViewAdapter = cameraViewAdapter;
    sub.webViewAdapter = webViewAdapter;
    sub.telemetryAdapter = telemetryAdapter;
    sub.lazyViewFetcher = lazyViewFetcher;
    sub._authManager = _authManager;
    sub.actionDispatcher.authManager = _authManager;
    sub.actionDispatcher.authHandler = actionDispatcher.authHandler;
    sub._offlineQueue = _offlineQueue;
    sub.actionDispatcher.offlineQueue = _offlineQueue;
    sub._notificationsManager = _notificationsManager;
    sub.actionDispatcher.notificationsHandler =
        actionDispatcher.notificationsHandler;
    sub.actionDispatcher.currentOrigin = actionDispatcher.currentOrigin;
    sub.actionDispatcher.setCurrentRoutePath(
      actionDispatcher.currentRoutePath,
      seedLocation: false,
    );
    actionDispatcher.copyHostFunctionsTo(sub.actionDispatcher);
    sub._parentController = this;
    _childControllers.add(sub);
    return sub;
  }

  /// The host controller whose environment updates reach this `<McpApp>`
  /// guest controller (never its [rootController]: a guest has no access to
  /// the host's router, title, locale, or `AgentTools`).
  RuntimeController? _guestHostController;

  /// Creates an isolated native `.pb` `<McpApp>` guest [RuntimeController]
  /// (`STATE_SEMANTICS.md` §26): its own non-persisted [StateStore], Boa realm
  /// [guestNamespace], router, and [ActionDispatcher] with no transport, auth,
  /// offline queue, host functions, or platform adapters. It inherits only
  /// this controller's native asset scope, origin, and environment metrics.
  RuntimeController createMcpAppGuestController({
    required bool trusted,
    required String guestNamespace,
  }) {
    final guest = RuntimeController(
      isTrustedRoute: trusted,
      isMcpAppGuest: true,
      guestNamespace: guestNamespace,
    );
    guest.nativeAssetScope = _nativeAssetScope;
    guest._currentPath = '/';
    guest.actionDispatcher.currentOrigin = actionDispatcher.currentOrigin;
    guest._guestHostController = this;
    _childControllers.add(guest);
    return guest;
  }

  /// Seeds this sub-viewport's root inherited text context from [nodeHandle] in
  /// [parent] (`c_aether_viewport_inherit_text_from`), returning `true` when
  /// any node inside this sub-viewport was invalidated.
  bool inheritTextFrom(RuntimeController parent, int nodeHandle) {
    if (_disposed ||
        _viewportPtr == 0 ||
        parent._disposed ||
        parent._viewportPtr == 0) {
      return false;
    }
    const cap = 64;
    final scratch = pkg_ffi.calloc<ffi.Int64>(cap);
    try {
      final count = core.c_aether_viewport_inherit_text_from(
        _viewportPtr,
        parent._viewportPtr,
        nodeHandle,
        scratch,
        cap,
      );
      if (count <= 0) {
        return false;
      }
      _notifyChangedHandlesFromCall(scratch, cap, count);
      return true;
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  /// Registers a precompiled static route in the embedded `Router`.
  void registerStaticRoute(String path, Uint8List layoutBytes) {
    if (_disposed || _routerPtr == 0) {
      return;
    }
    _registeredRouteBytes[path] = layoutBytes;
    actionDispatcher.knownRoutes.add(path);
    withUtf8Bytes(path, (pathPtr, pathLen) {
      withNativeBytes(layoutBytes, (bytesPtr, bytesLen) {
        core.c_aether_router_register_route(
          _routerPtr,
          pathPtr,
          pathLen,
          bytesPtr,
          bytesLen,
        );
      });
    });
  }

  /// Reloads the current route on the embedded `Router` via
  /// `c_aether_router_reload` (falling back to reloading [currentPath] directly
  /// when the router backstack is empty).
  Future<bool> reload() async {
    if (_disposed) {
      return false;
    }
    final handledByRouter = actionDispatcher.reloadRouter(
      fallbackToRefresh: false,
    );
    if (!handledByRouter) {
      await _reloadRoute(_currentPath);
    }
    return handledByRouter;
  }

  void _handleRouterCommand(ClientShellNavigationCommand nav) {
    final root = _rootController;
    if (root._disposed) {
      return;
    }
    switch (nav.kind) {
      case 'PushScreen':
        final bytes = nav.layoutBytes.isNotEmpty
            ? nav.layoutBytes
            : root._registeredRouteBytes[nav.path];
        if (bytes != null && bytes.isNotEmpty) {
          root._currentPath = nav.path;
          root.actionDispatcher.currentRoutePath = nav.path;
          root._setNativeStateQuiet('sys.active_route', nav.path);
          root._navigationStack.add((path: nav.path, layoutBytes: bytes));
          root._applyLayoutBytesInternal(bytes, updateNavigationStack: false);
        }
      case 'ReplaceScreen':
        final bytes = nav.layoutBytes.isNotEmpty
            ? nav.layoutBytes
            : root._registeredRouteBytes[nav.path];
        if (bytes != null && bytes.isNotEmpty) {
          root._currentPath = nav.path;
          root.actionDispatcher.currentRoutePath = nav.path;
          root._setNativeStateQuiet('sys.active_route', nav.path);
          if (root._navigationStack.isNotEmpty) {
            root._navigationStack.removeLast();
          }
          root._navigationStack.add((path: nav.path, layoutBytes: bytes));
          root._applyLayoutBytesInternal(bytes, updateNavigationStack: false);
        }
      case 'PopScreen':
        if (root._navigationStack.length > 1) {
          root._navigationStack.removeLast();
        }
        final targetPath = nav.path.isNotEmpty
            ? nav.path
            : (root._navigationStack.isNotEmpty
                  ? root._navigationStack.last.path
                  : root._currentPath);
        final bytes = nav.layoutBytes.isNotEmpty
            ? nav.layoutBytes
            : (root._navigationStack.isNotEmpty &&
                      root._navigationStack.last.path == targetPath
                  ? root._navigationStack.last.layoutBytes
                  : root._registeredRouteBytes[targetPath]);
        root._currentPath = targetPath;
        root.actionDispatcher.currentRoutePath = targetPath;
        root._setNativeStateQuiet('sys.active_route', targetPath);
        if (bytes != null && bytes.isNotEmpty) {
          root._applyLayoutBytesInternal(bytes, updateNavigationStack: false);
        } else {
          root.actionDispatcher.clearLocationStack();
          unawaited(root._reloadRoute(targetPath));
        }
      case 'ReloadScreen':
        final targetPath = nav.path.isNotEmpty ? nav.path : root._currentPath;
        unawaited(root._reloadRoute(targetPath));
      case 'RefreshViewport':
        final targetPath = root._navigationStack.isNotEmpty
            ? root._navigationStack.last.path
            : root._currentPath;
        unawaited(root._reloadRoute(targetPath));
    }
  }

  Future<void> _reloadRoute(String path) async {
    if (_disposed) {
      return;
    }
    final targetPath = path.isNotEmpty ? path : _currentPath;
    onRefreshRequired?.call(targetPath);
    if (_attachedClient != null) {
      await _attachedClient!.loadRoute(targetPath, bypassCache: true);
      return;
    }
    final delegate = actionDispatcher.transportDelegate;
    if (delegate != null) {
      await delegate.navigateRemote(targetPath, transition: 0, replace: true);
      return;
    }
    var localBytes = _registeredRouteBytes[targetPath];
    if (localBytes == null || localBytes.isEmpty) {
      for (var i = _navigationStack.length - 1; i >= 0; i--) {
        if (_navigationStack[i].path == targetPath) {
          localBytes = _navigationStack[i].layoutBytes;
          break;
        }
      }
    }
    if (localBytes != null && localBytes.isNotEmpty) {
      _currentPath = targetPath;
      actionDispatcher.currentRoutePath = targetPath;
      _setNativeStateQuiet('sys.active_route', targetPath);
      _applyLayoutBytesInternal(localBytes, updateNavigationStack: false);
    }
  }

  /// Applies serialized `LayoutResponse` protobuf [bytes] to this viewport,
  /// throwing [FormatException] if UPB envelope validation fails.
  void loadLayoutBytes(Uint8List bytes, {String? routePath, bool? isTrusted}) {
    _applyLayoutBytesInternal(
      bytes,
      routePath: routePath,
      isTrusted: isTrusted,
      updateNavigationStack: true,
    );
  }

  /// Clears local same-route location stacks on every live controller sharing
  /// this root's [stateStore] (excluding [except] and isolated MCP App guests)
  /// without bumping `_aether_loc_epoch` a second time.
  void _clearSharedLocationStacks({required ActionDispatcher except}) {
    if (_disposed) {
      return;
    }
    if (actionDispatcher != except) {
      actionDispatcher.clearLocationStack(bumpEpoch: false);
    }
    if (_childControllers.isEmpty) {
      return;
    }
    for (final child in _childControllers.toList(growable: false)) {
      if (!child._disposed && child._parentController != null) {
        child._clearSharedLocationStacks(except: except);
      }
    }
  }

  void _applyLayoutBytesInternal(
    Uint8List bytes, {
    required bool updateNavigationStack,
    String? routePath,
    bool? isTrusted,
  }) {
    if (_disposed || _viewportPtr == 0) {
      throw StateError('RuntimeController has been disposed.');
    }
    ensureDefaultAetherTokensLoaded();
    if (isTrusted != null) {
      stateStore.isRouteTrusted = isTrusted;
    }
    final isSubViewport = _parentController != null;
    actionDispatcher.clearLocationStack(bumpEpoch: !isSubViewport);
    if (!isSubViewport) {
      _clearSharedLocationStacks(except: actionDispatcher);
    }
    if (routePath != null && routePath.isNotEmpty) {
      _currentPath = routePath;
      actionDispatcher
        ..setCurrentRoutePath(routePath, seedLocation: !isSubViewport)
        ..knownRoutes.add(routePath);
    } else if (_currentPath.isNotEmpty) {
      actionDispatcher.setCurrentRoutePath(
        _currentPath,
        seedLocation: !isSubViewport,
      );
    }
    if (_currentPath.isNotEmpty) {
      _registeredRouteBytes[_currentPath] = bytes;
    }
    if (updateNavigationStack) {
      final wasEmpty = _navigationStack.isEmpty;
      final isSameRoute =
          !wasEmpty && _navigationStack.last.path == _currentPath;
      if (wasEmpty) {
        _navigationStack.add((path: _currentPath, layoutBytes: bytes));
      } else if (isSameRoute) {
        _navigationStack[_navigationStack.length - 1] = (
          path: _currentPath,
          layoutBytes: bytes,
        );
      } else {
        _navigationStack.add((path: _currentPath, layoutBytes: bytes));
      }
      if (_routerPtr != 0 && _currentPath.isNotEmpty) {
        withUtf8Bytes(_currentPath, (pathPtr, pathLen) {
          withNativeBytes(bytes, (bytesPtr, bytesLen) {
            core.c_aether_router_register_route(
              _routerPtr,
              pathPtr,
              pathLen,
              bytesPtr,
              bytesLen,
            );
          });
          if (wasEmpty) {
            core.c_aether_router_seed_root(_routerPtr, pathPtr, pathLen);
          } else if (!isSameRoute) {
            core.c_aether_router_navigate(
              _routerPtr,
              pathPtr,
              pathLen,
              ffi.nullptr,
              0,
              0,
              0,
            );
            cBridgeReadBytes(
              (ob, bc) =>
                  core.c_aether_router_poll_commands(_routerPtr, ob, bc),
              core.c_aether_read_result_bytes,
            );
          }
        });
      }
    }

    if (_hasMountedLayout) {
      _leaveLifecycleScopes();
      _retainedTreeSnapshot?.disposeSnapshot();
      _retainedTreeSnapshot = tree.snapshotTree();
    }
    core.c_aether_viewport_set_native_asset_scope(
      _viewportPtr,
      _nativeAssetScope,
    );
    actionDispatcher.cancelRouteTimers();
    visibilityGroups.clear();
    dropZoneRegistry.clear();
    scrollAutoAdvance.clear();
    _popoverLightDismissedAtMs.clear();
    _dismissedValueOverlays.clear();
    _formFieldDrafts.clear();
    _activeDialogRequest = null;
    _titleOverride = null;
    actionDispatcher.initialRouteTitle = title;
    _exitingNodeHandles.clear();

    _setNativeStateQuiet('sys.platform', 'flutter');
    if (routePath != null && routePath.isNotEmpty) {
      if (routePath != '/test' ||
          stateStore.getString('sys.active_route') == null) {
        _setNativeStateQuiet('sys.active_route', _currentPath);
      }
      if (routePath != '/test' ||
          stateStore.getString('sys.initial_route') == null) {
        _setNativeStateQuiet('sys.initial_route', _currentPath);
      }
    }

    if (_themeSeededWithoutSystem) {
      _setNativeStateQuiet('sys.theme', '');
      _setNativeStateQuiet('sys.colorScheme', '');
      _themeSeededWithoutSystem = false;
    }
    final hadExplicitThemeBeforeApply =
        (stateStore.getString('sys.theme') ?? '').trim().isNotEmpty ||
        (stateStore.getString('sys.colorScheme') ?? '').trim().isNotEmpty;
    if (!hadExplicitThemeBeforeApply && _previousSystemIsDark != null) {
      final sysScheme = _previousSystemIsDark! ? 'dark' : 'light';
      _setNativeStateQuiet('sys.theme', sysScheme);
      _setNativeStateQuiet('sys.colorScheme', sysScheme);
      _setNativeStateQuiet(
        'sys.is_dark',
        _previousSystemIsDark! ? 'true' : 'false',
      );
    } else if (hadExplicitThemeBeforeApply) {
      final preApplyDark = effectiveIsDark();
      _setNativeStateQuiet('sys.is_dark', preApplyDark ? 'true' : 'false');
    }

    // The core seeds the suspenses whose sources this client loads.
    _setNativeStateQuiet(suspenseLoadersKey, suspenseLoaders);
    _setNativeStateQuiet(suspenseSeedOwnerKey, '$_viewportPtr');
    const errCap = 512;
    final errBuf = pkg_ffi.calloc<ffi.Uint8>(errCap);
    try {
      final rc = withNativeBytes(
        bytes,
        (ptr, len) => core.c_aether_viewport_apply_layout(
          _viewportPtr,
          stateStore.nativePtr,
          ptr,
          len,
          errBuf,
          errCap,
        ),
      );
      if (rc < 0) {
        var end = 0;
        final errSlice = errBuf.asTypedList(errCap);
        while (end < errCap && errSlice[end] != 0) {
          end++;
        }
        final msg = end > 0
            ? utf8.decode(
                Uint8List.sublistView(errSlice, 0, end),
                allowMalformed: true,
              )
            : 'c_aether_viewport_apply_layout failed ($rc)';
        throw FormatException(msg);
      }
    } finally {
      pkg_ffi.calloc.free(errBuf);
    }

    seedMcpAppSlotState(tree, stateStore);

    final postTheme = (stateStore.getString('sys.theme') ?? '').trim();
    final postScheme = (stateStore.getString('sys.colorScheme') ?? '').trim();
    if (postTheme.isEmpty && postScheme.isEmpty) {
      final fallbackDark = _previousSystemIsDark ?? false;
      final fallbackScheme = fallbackDark ? 'dark' : 'light';
      _setNativeStateQuiet('sys.theme', fallbackScheme);
      _setNativeStateQuiet('sys.colorScheme', fallbackScheme);
      _themeSeededWithoutSystem = _previousSystemIsDark == null;
    }

    _hasMountedLayout = true;
    _scheduleSuspenseSeedSettle();
    // The shell of a streamed layout: the rest of its response follows into
    // this viewport (STATE_SEMANTICS.md §27 rule 6).
    final rest = LayoutStreams.instance.claim(bytes);
    if (rest != null) {
      _drainLayoutStream(rest);
    }

    final activeRoute = stateStore.getString('sys.active_route');
    final activeNamespace = _currentPath.isNotEmpty
        ? _currentPath
        : (activeRoute != null && activeRoute.isNotEmpty
              ? activeRoute
              : 'default_static');
    final nextScript = tree.scriptModule;
    if (nextScript.isNotEmpty && nextScript != _loadedScriptModule) {
      _loadedScriptModule = nextScript;
      unawaited(
        actionDispatcher.loadScriptModule(
          nextScript,
          isTrusted: stateStore.isRouteTrusted,
          namespace: activeNamespace,
        ),
      );
    } else if (nextScript.isEmpty) {
      _loadedScriptModule = '';
    }

    if (_aotEnginePtr != 0 &&
        c_upb_viewport_has_state_derivation(_viewportPtr) != 0) {
      actionDispatcher.dispatchStateDerivation(
        viewportPtr: _viewportPtr,
        namespace: activeNamespace,
      );
      actionDispatcher.onAfterGuestScript?.call();
    }

    _settleLifecycleScopes();
    while (_pendingChangedKeys.isNotEmpty) {
      _applyChangedKey(_pendingChangedKeys.removeAt(0));
    }
    if (!isMcpAppGuest) {
      agentTools.onLayoutApplied(isRoot: _parentController == null);
    }

    final postApplyDark = effectiveIsDark();
    _lastAppliedDark = postApplyDark;
    _applyColorSchemeInternal(postApplyDark);
    if (_lastAppliedHighContrast != null) {
      _applyContrastInternal(_lastAppliedHighContrast!);
    }

    AppFonts.instance.sync();
    _markRootWrappersDirty();
    _pulseAllMountedHandles();
    notifyListeners();

    _scheduleDeclarativeResourceFetch(
      stateStore.registeredResourceIdsToFetchOnMount(),
    );
  }

  /// Synchronizes Flutter `MediaQuery` environment metrics with `AotEngine` and
  /// `AetherHostState` theme selectors.
  ///
  /// Pass [fromBuild] as `true` when invoked inside a widget `build` /
  /// `LayoutBuilder` callback so any re-entrant widget pulse is deferred safely
  /// if child widgets are already mounted.
  void updateEnvironment({
    required double viewportWidth,
    required double viewportHeight,
    required double fontScale,
    required bool isDark,
    bool isHighContrast = false,
    bool reduceMotion = false,
    EdgeInsets safeAreaInsets = EdgeInsets.zero,
    TextDirection textDirection = TextDirection.ltr,
    bool fromBuild = false,
  }) {
    if (_disposed || _viewportPtr == 0) {
      return;
    }
    final defer = fromBuild;
    _seedLocaleState(fromBuild: defer);

    final prevSystemDark = _previousSystemIsDark;
    _previousSystemIsDark = isDark;
    final existingTheme =
        stateStore.getString('sys.theme')?.trim().toLowerCase() ?? '';
    if (_themeSeededWithoutSystem ||
        existingTheme.isEmpty ||
        (prevSystemDark != null && prevSystemDark != isDark)) {
      _themeSeededWithoutSystem = false;
      final sysScheme = isDark ? 'dark' : 'light';
      _syncEnvKey('sys.theme', sysScheme, defer: defer);
      _syncEnvKey('sys.colorScheme', sysScheme, defer: defer);
      _syncEnvKey('sys.is_dark', isDark ? 'true' : 'false', defer: defer);
    }

    final resolvedDark = effectiveIsDark(isDark);
    _syncEnvKey('sys.platform', 'flutter', defer: defer);
    _syncEnvKey('sys.is_dark', resolvedDark ? 'true' : 'false', defer: defer);
    _syncEnvKey(
      'sys.contrast',
      isHighContrast ? 'more' : 'normal',
      defer: defer,
    );
    _syncEnvKey(
      'sys.reduce_motion',
      reduceMotion ? 'reduce' : 'no-preference',
      defer: defer,
    );
    _syncEnvKey('sys.os_version', defaultTargetPlatform.name, defer: defer);

    final fontScaleStr = fontScale.toString();
    _syncEnvKey('sys.font_scale', fontScaleStr, defer: defer);
    _syncEnvKey('sys.fontScale', fontScaleStr, defer: defer);

    _syncEnvKey(
      'sys.safe_area.top',
      safeAreaInsets.top.round().toString(),
      defer: defer,
    );
    _syncEnvKey(
      'sys.safe_area.bottom',
      safeAreaInsets.bottom.round().toString(),
      defer: defer,
    );
    _syncEnvKey(
      'sys.safe_area.left',
      safeAreaInsets.left.round().toString(),
      defer: defer,
    );
    _syncEnvKey(
      'sys.safe_area.right',
      safeAreaInsets.right.round().toString(),
      defer: defer,
    );

    final widthStr = viewportWidth.round().toString();
    final heightStr = viewportHeight.round().toString();
    _syncEnvKey('sys.viewport_width', widthStr, defer: defer);
    _syncEnvKey('sys.viewportWidth', widthStr, defer: defer);
    _syncEnvKey('sys.viewport_height', heightStr, defer: defer);
    _syncEnvKey('sys.viewportHeight', heightStr, defer: defer);

    final sizeChanged =
        _lastViewportWidth != viewportWidth ||
        _lastViewportHeight != viewportHeight ||
        _lastFontScale != fontScale ||
        _lastAppliedDark != resolvedDark;
    if (sizeChanged && _aotEnginePtr != 0) {
      _lastViewportWidth = viewportWidth;
      _lastViewportHeight = viewportHeight;
      _lastFontScale = fontScale;
      final scheme = resolvedDark ? 'dark' : 'light';
      withUtf8Bytes(scheme, (sp, sl) {
        withUtf8Bytes('flutter', (pp, pl) {
          core.c_aether_aot_update_environment(
            _aotEnginePtr,
            sp,
            sl,
            fontScale,
            viewportWidth,
            viewportHeight,
            pp,
            pl,
          );
        });
      });
      _applyMediaQueryChanges(defer: defer);
      core.c_aether_layout_mark_dirty(_viewportPtr, aetherScreenWrapperHandle);
    }

    final dirStr = textDirection == TextDirection.rtl ? 'rtl' : 'ltr';
    _syncEnvKey('sys.dir', dirStr, defer: defer);

    if (_lastAppliedDark != resolvedDark) {
      _lastAppliedDark = resolvedDark;
      _applyColorSchemeInternal(resolvedDark, deferWidgetPulse: defer);
    }
    if (_lastAppliedHighContrast != isHighContrast) {
      _lastAppliedHighContrast = isHighContrast;
      if (defer) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!_disposed && _viewportPtr != 0) {
            _applyContrastInternal(isHighContrast);
          }
        });
      } else {
        _applyContrastInternal(isHighContrast);
      }
    }
    if (_childControllers.isNotEmpty) {
      for (final child in _childControllers.toList(growable: false)) {
        if (!child._disposed) {
          child.updateEnvironment(
            viewportWidth: viewportWidth,
            viewportHeight: viewportHeight,
            fontScale: fontScale,
            isDark: isDark,
            isHighContrast: isHighContrast,
            reduceMotion: reduceMotion,
            safeAreaInsets: safeAreaInsets,
            textDirection: textDirection,
            fromBuild: fromBuild,
          );
        }
      }
    }
  }

  void _setNativeStateQuiet(String key, String value) {
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    stateStore.setStringQuiet(key, value);
  }

  bool _deferredEnvPulseScheduled = false;

  void _syncEnvKey(String key, String value, {required bool defer}) {
    if (stateStore.getString(key) == value) {
      return;
    }
    if (defer) {
      _setNativeStateQuiet(key, value);
      _applyEnvKeyInBuild(key);
    } else {
      stateStore.setString(key, value);
    }
  }

  /// Shows the answers the core just gave this screen's `@media` queries. A
  /// layout loaded before the viewport's size was known answered them for no
  /// size at all, so the first frame would show the wrong ones.
  void _applyMediaQueryChanges({required bool defer}) {
    if (!defer) {
      stateStore.drainNativeChanges();
      return;
    }
    final keys = stateStore.peekNativeChanges();
    if (keys.isEmpty) {
      return;
    }
    for (final key in keys) {
      if (key.startsWith('sys.media.')) {
        _applyEnvKeyInBuild(key);
      }
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_disposed) {
        stateStore.drainNativeChanges();
      }
    });
  }

  /// Applies [key] to the tree inside a build, redrawing any widget already
  /// mounted after this frame.
  void _applyEnvKeyInBuild(String key) {
    final changed = tree.applyChangedKey(key);
    if ((changed == null || changed.isNotEmpty) &&
        !_deferredEnvPulseScheduled) {
      _deferredEnvPulseScheduled = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _deferredEnvPulseScheduled = false;
        if (!_disposed && _viewportPtr != 0) {
          core.c_aether_layout_mark_dirty(
            _viewportPtr,
            aetherScreenWrapperHandle,
          );
          _pulseAllMountedHandles();
          notifyListeners();
        }
      });
    }
  }

  /// Seeds `sys.locale`, `sys.lang`, and `sys.deviceLocale` from the device
  /// when unset, as the Android and iOS canvases do on mount; a route's own
  /// `sys.locale` (or `SET_LOCALE`) always wins.
  void _seedLocaleState({required bool fromBuild}) {
    final deviceLocale = WidgetsBinding.instance.platformDispatcher.locale
        .toLanguageTag();
    final device = (deviceLocale.isEmpty || deviceLocale == 'und')
        ? 'en-US'
        : deviceLocale;
    final activeLocale =
        (_localeOverride != null && _localeOverride!.isNotEmpty)
        ? _localeOverride!
        : (stateStore.getString('sys.locale') ?? device);
    final seeds = <String, String>{
      if (stateStore.getString('sys.deviceLocale') == null)
        'sys.deviceLocale': device,
      if (stateStore.getString('sys.locale') == null)
        'sys.locale': activeLocale,
      if (stateStore.getString('sys.lang') == null)
        'sys.lang': activeLocale.split(RegExp(r'[-_]')).first,
    };
    for (final entry in seeds.entries) {
      if (fromBuild) {
        // Defer listener fan-out while child widgets are mid-build.
        _setNativeStateQuiet(entry.key, entry.value);
      } else {
        stateStore.setString(entry.key, entry.value);
      }
    }
  }

  void _applyColorSchemeInternal(bool isDark, {bool deferWidgetPulse = false}) {
    final scheme = isDark ? 'dark' : 'light';
    _setNativeStateQuiet('sys.theme', scheme);
    _setNativeStateQuiet('sys.colorScheme', scheme);
    _setNativeStateQuiet('sys.is_dark', isDark ? 'true' : 'false');
    const cap = 64;
    final scratch = pkg_ffi.calloc<ffi.Int64>(cap);
    try {
      final count = core.c_aether_viewport_apply_color_scheme(
        _viewportPtr,
        isDark ? 1 : 0,
        scratch,
        cap,
      );
      if (count > cap) {
        core.c_aether_take_parked_handles(scratch, cap);
      }
      tree
        ..applyChangedKey('sys.theme')
        ..applyChangedKey('sys.colorScheme')
        ..applyChangedKey('sys.is_dark');
      core.c_aether_layout_mark_dirty(_viewportPtr, aetherScreenWrapperHandle);
      if (deferWidgetPulse) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!_disposed && _viewportPtr != 0) {
            core.c_aether_layout_mark_dirty(
              _viewportPtr,
              aetherScreenWrapperHandle,
            );
            _pulseAllMountedHandles();
          }
        });
      } else {
        _pulseAllMountedHandles();
      }
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  void _applyContrastInternal(bool highContrast) {
    const cap = 64;
    final scratch = pkg_ffi.calloc<ffi.Int64>(cap);
    try {
      final count = core.c_aether_viewport_apply_contrast(
        _viewportPtr,
        highContrast ? 1 : 0,
        scratch,
        cap,
      );
      _notifyChangedHandlesFromCall(scratch, cap, count);
    } finally {
      pkg_ffi.calloc.free(scratch);
    }
  }

  void _notifyChangedHandlesFromCall(
    ffi.Pointer<ffi.Int64> scratch,
    int cap,
    int count,
  ) {
    if (count <= 0) {
      return;
    }
    if (count <= cap) {
      _dispatchInvalidatedHandles(
        List<int>.from(scratch.asTypedList(count), growable: false),
      );
      return;
    }
    final full = pkg_ffi.calloc<ffi.Int64>(count);
    try {
      final copied = core.c_aether_take_parked_handles(full, count);
      _dispatchInvalidatedHandles(
        List<int>.from(full.asTypedList(copied), growable: false),
      );
    } finally {
      pkg_ffi.calloc.free(full);
    }
  }

  /// Returns a surgical [Listenable] pulsing only when [handle]'s widget state
  /// changes.
  Listenable listenableForNode(int handle) =>
      _nodeNotifiers.putIfAbsent(handle, _HandlePulseNotifier.new);

  /// Returns a surgical [Listenable] pulsing when [handle]'s Taffy layout needs
  /// re-solving.
  Listenable listenableForLayout(int handle) =>
      _layoutNotifiers.putIfAbsent(handle, _HandlePulseNotifier.new);

  void _markRootWrappersDirty({bool pulse = false}) {
    if (_disposed || _viewportPtr == 0) {
      return;
    }
    core.c_aether_layout_mark_dirty(_viewportPtr, aetherScreenWrapperHandle);
    if (pulse) {
      _layoutNotifiers[aetherScreenWrapperHandle]?.pulse();
    }
    final root = tree.root;
    if (root.isValid) {
      final subWrapper = aetherSubtreeWrapperHandle(root.handle);
      core.c_aether_layout_mark_dirty(_viewportPtr, subWrapper);
      if (pulse) {
        _layoutNotifiers[subWrapper]?.pulse();
      }
    }
  }

  /// Invalidates cached Taffy solves for [handle] and its ancestors and marks
  /// their mounted [RenderFlexLayout] containers as needing layout.
  void markNodeLayoutDirty(int handle) {
    if (_disposed || _viewportPtr == 0) {
      return;
    }
    core.c_aether_layout_mark_dirty(_viewportPtr, handle);
    _layoutNotifiers[handle]?.pulse();
    var cur = tree.parentOf(UpbNode(handle));
    while (cur.isValid) {
      core.c_aether_layout_mark_dirty(_viewportPtr, cur.handle);
      _layoutNotifiers[cur.handle]?.pulse();
      cur = tree.parentOf(cur);
    }
    _markRootWrappersDirty(pulse: true);
  }

  /// Releases per-handle notifiers when no widget is mounted for [handle] and no
  /// listeners remain.
  void pruneHandleListenersIfUnused(int handle) {
    final nodeNotifier = _nodeNotifiers[handle];
    if (nodeNotifier != null && !nodeNotifier.hasListeners) {
      _nodeNotifiers.remove(handle)?.dispose();
    }
    final layoutNotifier = _layoutNotifiers[handle];
    if (layoutNotifier != null && !layoutNotifier.hasListeners) {
      _layoutNotifiers.remove(handle)?.dispose();
    }
  }

  /// Returns a shared [FocusNode] for `UINode.id` [nodeId].
  FocusNode focusNodeFor(String nodeId) =>
      _focusNodes.putIfAbsent(nodeId, FocusNode.new);

  /// Shows [text] in the control `UINode.id` [nodeId] an agent tool's
  /// parameter fills (`bound_node_id`), clearing any stale user draft on it.
  void fillAgentToolField(String nodeId, String text) {
    if (nodeId.isEmpty || _disposed) {
      return;
    }
    final vp = _viewportPtr;
    var isTextInput = true;
    int? targetHandle;
    if (vp != 0) {
      void findTarget(UpbNode node) {
        if (!tree.isValid(node) || targetHandle != null) {
          return;
        }
        if (node.id(vp) == nodeId) {
          targetHandle = node.handle;
          isTextInput = NodeType.fromValue(node.type(vp)) == NodeType.input;
          final fieldName = node.formFieldName(vp);
          setFormFieldValue(
            owningFormIdFor(node),
            fieldName.isNotEmpty ? fieldName : nodeId,
            null,
          );
          return;
        }
        final count = tree.childCount(node);
        for (var i = 0; i < count; i++) {
          findTarget(tree.childAt(node, i));
          if (targetHandle != null) {
            return;
          }
        }
      }

      findTarget(tree.root);
    }
    final tc = _textControllers[nodeId];
    if (tc != null) {
      if (tc.text != text) {
        tc.value = TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: text.length),
        );
      }
    } else if (isTextInput) {
      _textControllers[nodeId] = TextEditingController(text: text);
    }
    if (targetHandle != null) {
      _nodeNotifiers[targetHandle!]?.pulse();
    }
  }

  /// Returns a shared [TextEditingController] for [key], seeded with [initial].
  /// Whether the evaluated value of the unbound text field [key] changed to
  /// [value] since the last build (`false` the first time); records it.
  bool unboundFieldValueChanged(String key, String value) {
    final previous = _unboundFieldValues[key];
    _unboundFieldValues[key] = value;
    return previous != null && previous != value;
  }

  TextEditingController textControllerFor(String key, String initial) =>
      _textControllers.putIfAbsent(
        key,
        () => TextEditingController(text: initial),
      );

  /// Returns a stable [GlobalKey] preserving [EditableTextState] (and its open
  /// `TextInputConnection`) across focus, placeholder, and style wrapper updates.
  GlobalKey<EditableTextState> editableTextKeyFor(String key) =>
      _editableTextKeys.putIfAbsent(key, GlobalKey<EditableTextState>.new);

  /// Returns a shared [ScrollController] for [nodeId].
  ScrollController scrollControllerFor(
    String nodeId, {
    double initialOffset = 0.0,
  }) => _scrollControllers.putIfAbsent(
    nodeId,
    () => ScrollController(initialScrollOffset: initialOffset),
  );

  /// Returns a stable [GlobalKey] for a scroll container's root box.
  GlobalKey scrollRootKeyFor(String slotId) =>
      _scrollRootKeys.putIfAbsent(slotId, GlobalKey.new);

  /// Registers live item-scroll callbacks for `SCROLL_VIEW` [slotId].
  void registerScrollItemController(
    String slotId, {
    required int Function() itemCount,
    required void Function(
      int index,
      String align, {
      required bool animated,
      int? durationMs,
    })
    scrollToItem,
  }) {
    if (slotId.isEmpty) {
      return;
    }
    _scrollItemControllers[slotId] = (
      itemCount: itemCount,
      scrollToItem: scrollToItem,
    );
  }

  /// Unregisters item-scroll callbacks for [slotId].
  void unregisterScrollItemController(String slotId) {
    _scrollItemControllers.remove(slotId);
  }

  /// Records that popover [id] was just closed via light-dismiss at [nowMs].
  void markPopoverLightDismissed(String id, {int? nowMs}) {
    if (id.isNotEmpty) {
      _popoverLightDismissedAtMs[id] =
          nowMs ?? DateTime.now().millisecondsSinceEpoch;
    }
  }

  /// Consumes any light-dismiss timestamp for [id], returning `true` if within
  /// [popoverLightDismissGraceMs] of [nowMs].
  bool consumePopoverJustDismissed(String id, {int? nowMs}) {
    final dismissedAt = _popoverLightDismissedAtMs.remove(id);
    if (dismissedAt == null) {
      return false;
    }
    final delta =
        (nowMs ?? DateTime.now().millisecondsSinceEpoch) - dismissedAt;
    return delta >= 0 && delta <= popoverLightDismissGraceMs;
  }

  /// Executes `popover_target_id` / `popover_target_action` (`toggle`, `show`,
  /// `hide`) declared on [invokerNode], returning `true` if [invokerNode]
  /// targeted a valid popover node.
  bool performPopoverTargetAction(UpbNode invokerNode) {
    final vp = _viewportPtr;
    if (_disposed || vp == 0 || !invokerNode.isValid) {
      return false;
    }
    final targetId = invokerNode.popoverTargetId(vp);
    if (targetId.isEmpty) {
      return false;
    }
    final target = tree.findById(targetId);
    if (!target.isValid) {
      return false;
    }
    final targetMode = aetherPopoverModeOf(target.popoverMode(vp));
    if (targetMode == null) {
      return false;
    }
    final key = 'popover.$targetId.open';
    final isOpen = stateStore.getString(key) == 'true';
    final rawAction = invokerNode.popoverTargetAction(vp).trim().toLowerCase();
    final isToggle = rawAction.isEmpty || rawAction == 'toggle';
    if (isToggle && !isOpen && consumePopoverJustDismissed(targetId)) {
      return true;
    }
    final next = switch (rawAction) {
      'show' => true,
      'hide' => false,
      _ => !isOpen,
    };
    if (next && targetMode == PopoverMode.auto) {
      _closeOtherAutoPopovers(excludingId: targetId);
    }
    if (next != isOpen) {
      stateStore.setString(key, next ? 'true' : 'false');
    }
    return true;
  }

  void _closeOtherAutoPopovers({required String excludingId}) {
    final vp = _viewportPtr;
    if (vp == 0) {
      return;
    }
    final upb = tree;
    void walk(UpbNode node) {
      if (!upb.isValid(node)) {
        return;
      }
      final id = node.id(vp);
      if (id.isNotEmpty &&
          id != excludingId &&
          aetherPopoverModeOf(node.popoverMode(vp)) == PopoverMode.auto) {
        final otherKey = 'popover.$id.open';
        if (stateStore.getString(otherKey) == 'true') {
          stateStore.setString(otherKey, 'false');
        }
      }
      final count = upb.childCount(node);
      for (var i = 0; i < count; i++) {
        walk(upb.childAt(node, i));
      }
    }

    if (upb.root.isValid) {
      walk(upb.root);
    }
  }

  /// Whether `ERROR_BOUNDARY` [id] is currently marked as errored in
  /// `sys.error_boundaries`.
  bool isErroredBoundary(String id) {
    if (id.isEmpty || _disposed || stateStore.isDisposed) {
      return false;
    }
    final raw = stateStore.getString(errorBoundariesKey) ?? '';
    if (raw.isEmpty) {
      return false;
    }
    return raw.split(_whitespacePattern).contains(id);
  }

  /// Finds the nearest `ERROR_BOUNDARY` ancestor ID of [node], or `null` if none.
  String? nearestErrorBoundaryId(UpbNode node) {
    final vp = _viewportPtr;
    if (_disposed || vp == 0 || !node.isValid) {
      return null;
    }
    final upb = tree;
    var parent = upb.parentOf(node);
    var depth = 0;
    while (parent.isValid && depth++ < 256) {
      if (NodeType.fromValue(parent.type(vp)) == NodeType.errorBoundary) {
        final id = parent.id(vp);
        return id.isEmpty ? null : id;
      }
      parent = upb.parentOf(parent);
    }
    return null;
  }

  /// Marks or clears `ERROR_BOUNDARY` [id] in `sys.error_boundaries`.
  void markErrorBoundary(String id, {required bool errored}) {
    if (id.isEmpty || _disposed || stateStore.isDisposed) {
      return;
    }
    final raw = stateStore.getString(errorBoundariesKey) ?? '';
    final current = raw
        .split(_whitespacePattern)
        .where((s) => s.isNotEmpty)
        .toList();
    final next = errored
        ? <String>[...current, if (!current.contains(id)) id]
        : current.where((s) => s != id).toList();
    final joined = next.join(' ');
    if (joined != raw) {
      stateStore.setString(errorBoundariesKey, joined);
    }
  }

  /// Whether `SUSPENSE` [id] is listed in `sys.suspense_pending`.
  bool isPendingSuspense(String id) {
    if (id.isEmpty || _disposed || stateStore.isDisposed) {
      return false;
    }
    final raw = stateStore.getString(suspensePendingKey) ?? '';
    return raw.isNotEmpty && raw.split(_whitespacePattern).contains(id);
  }

  /// The id of the `SUSPENSE` a suspension source at [node] suspends: the
  /// nearest `SUSPENSE` ancestor with a `FALLBACK` child, skipping one whose
  /// `FALLBACK` holds [node]. `null` when there is none, or it has no id.
  String? nearestSuspenseId(UpbNode node) {
    final vp = _viewportPtr;
    if (_disposed || vp == 0 || !node.isValid) {
      return null;
    }
    final upb = tree;
    var prev = node;
    var parent = upb.parentOf(node);
    var depth = 0;
    while (parent.isValid && depth++ < 256) {
      if (NodeType.fromValue(parent.type(vp)) == NodeType.suspense) {
        final viaFallback =
            NodeType.fromValue(prev.type(vp)) == NodeType.fallback;
        var hasFallback = false;
        for (var i = 0; i < upb.childCount(parent); i++) {
          if (NodeType.fromValue(upb.childAt(parent, i).type(vp)) ==
              NodeType.fallback) {
            hasFallback = true;
            break;
          }
        }
        if (!viaFallback && hasFallback) {
          final id = parent.id(vp);
          return id.isEmpty ? null : id;
        }
      }
      prev = parent;
      parent = upb.parentOf(parent);
    }
    return null;
  }

  /// Registers suspension source [sourceId] (a load that started) as holding
  /// `SUSPENSE` [suspenseId] pending, e.g. from a host native view's first
  /// load. Settle it with [settleSuspense].
  void suspendSuspense(String suspenseId, String sourceId) {
    if (!_isSuspenseToken(suspenseId) ||
        !_isSuspenseToken(sourceId) ||
        _disposed ||
        stateStore.isDisposed) {
      return;
    }
    _writeSuspenseSources(
      nextSuspenseSources(
        stateStore.getString(suspenseSourcesKey),
        suspenseId,
        sourceId,
      ),
    );
  }

  /// Settles suspension source [sourceId] (loaded, failed, or gone).
  void settleSuspense(String sourceId) {
    if (_disposed || stateStore.isDisposed) {
      return;
    }
    final raw = stateStore.getString(suspenseSourcesKey) ?? '';
    if (raw.isEmpty) {
      return;
    }
    _writeSuspenseSources(nextSuspenseSources(raw, null, sourceId));
  }

  /// The source tokens after [sourceId] suspends [suspenseId], or settles
  /// everywhere when [suspenseId] is `null`, from the current
  /// [suspenseSourcesKey] value [current].
  static List<String> nextSuspenseSources(
    String? current,
    String? suspenseId,
    String sourceId,
  ) {
    final tokens = (current ?? '')
        .split(_whitespacePattern)
        .where((t) => t.isNotEmpty)
        .toList();
    if (suspenseId == null) {
      return tokens.where((t) {
        final bar = t.indexOf('|');
        return bar < 0 || t.substring(bar + 1) != sourceId;
      }).toList();
    }
    // The first real source of a suspense replaces its seed (whichever
    // viewport seeded it).
    final kept = tokens.where((t) {
      final bar = t.indexOf('|');
      return bar < 0 ||
          t.substring(0, bar) != suspenseId ||
          !_isSeedSource(t.substring(bar + 1));
    }).toList();
    final token = '$suspenseId|$sourceId';
    return kept.contains(token) ? kept : <String>[...kept, token];
  }

  /// The source tokens of [current] without [owner]'s seeds.
  static List<String> unseededSuspenseSources(String? current, String owner) =>
      (current ?? '').split(_whitespacePattern).where((t) {
        if (t.isEmpty) {
          return false;
        }
        final bar = t.indexOf('|');
        return bar < 0 || !_isSeedSource(t.substring(bar + 1), owner);
      }).toList();

  /// Drops this viewport's seeds no source claimed (`STATE_SEMANTICS.md` §27
  /// rule 5): a `SUSPENSE` whose content held a source that did not mount
  /// reveals. Another viewport's seeds are left.
  void settleSuspenseSeeds() {
    if (_disposed || stateStore.isDisposed || _viewportPtr == 0) {
      return;
    }
    final raw = stateStore.getString(suspenseSourcesKey) ?? '';
    if (!raw.contains('|$suspenseSeedSource')) {
      return;
    }
    _writeSuspenseSources(unseededSuspenseSources(raw, '$_viewportPtr'));
  }

  /// Drops the layout's unclaimed seeds after its first two frames, in which
  /// its sources mount and register.
  void _scheduleSuspenseSeedSettle() {
    final SchedulerBinding binding;
    try {
      binding = SchedulerBinding.instance;
    } on Object {
      return;
    }
    binding.addPostFrameCallback((_) {
      binding.addPostFrameCallback((_) => settleSuspenseSeeds());
      binding.scheduleFrame();
    });
  }

  /// Applies serialized `TreePatches` (or a `LayoutResponse` envelope carrying
  /// them, such as a streamed layout's later frame) to this viewport and
  /// rebuilds what they changed. Returns the changed node handles.
  List<int> applyTreePatches(Uint8List bytes) {
    if (_disposed || _viewportPtr == 0) {
      return const <int>[];
    }
    final generationBefore = tree.generation;
    final changed = tree.applyTreePatches(bytes);
    if (changed == null || tree.generation != generationBefore) {
      _markRootWrappersDirty();
      _pulseAllMountedHandles();
    } else if (changed.isNotEmpty) {
      _dispatchInvalidatedHandles(changed);
    }
    notifyListeners();
    // A delivered suspense may be seeded (§27 rule 5); its unclaimed seeds go
    // once the new content has rendered.
    _scheduleSuspenseSeedSettle();
    return changed ?? const <int>[];
  }

  /// Applies the rest of a streamed layout to this viewport, frame by frame,
  /// until the stream ends or the viewport shows another layout. A suspense
  /// the stream never delivers keeps its `FALLBACK`, as on the web.
  void _drainLayoutStream(LayoutStreamReader reader) {
    final generation = tree.generation;
    unawaited(() async {
      try {
        while (true) {
          final frame = await reader.nextFrame();
          if (frame == null ||
              _disposed ||
              _viewportPtr == 0 ||
              tree.generation != generation) {
            break;
          }
          applyTreePatches(frame);
        }
      } on Object catch (e) {
        debugPrint('Layout stream stopped: $e');
      } finally {
        unawaited(reader.cancel());
      }
    }());
  }

  /// The [suspensePendingKey] value derived from source [tokens].
  static String pendingSuspenseIds(List<String> tokens) {
    final seen = <String>[];
    for (final t in tokens) {
      final bar = t.indexOf('|');
      final id = bar < 0 ? t : t.substring(0, bar);
      if (id.isNotEmpty && !seen.contains(id)) {
        seen.add(id);
      }
    }
    return seen.join(' ');
  }

  static bool _isSuspenseToken(String s) =>
      s.isNotEmpty && !s.contains('|') && !s.contains(_whitespacePattern);

  void _writeSuspenseSources(List<String> tokens) {
    final sources = tokens.join(' ');
    if (sources != (stateStore.getString(suspenseSourcesKey) ?? '')) {
      stateStore.setString(suspenseSourcesKey, sources);
    }
    final pending = pendingSuspenseIds(tokens);
    if (pending != (stateStore.getString(suspensePendingKey) ?? '')) {
      stateStore.setString(suspensePendingKey, pending);
    }
  }

  List<({String scopeId, int kind, List<ClientAction> actions})>
  _decodeLifecycleTransitions(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const <({String scopeId, int kind, List<ClientAction> actions})>[];
    }
    final c = UpbBinaryCursor(bytes);
    final count = c.readInt32();
    if (count <= 0) {
      return const <({String scopeId, int kind, List<ClientAction> actions})>[];
    }
    final out = <({String scopeId, int kind, List<ClientAction> actions})>[];
    for (var i = 0; i < count; i++) {
      final scopeId = c.readString();
      final kind = c.readInt32();
      final n = math.max(0, c.readInt32());
      final actions = <ClientAction>[
        for (var j = 0; j < n; j++) ClientAction.read(c),
      ];
      out.add((scopeId: scopeId, kind: kind, actions: actions));
    }
    return out;
  }

  void _runLifecycleTransitions(
    List<({String scopeId, int kind, List<ClientAction> actions})> transitions,
  ) {
    for (final t in transitions) {
      final phase = switch (t.kind) {
        1 => 'mount',
        2 => 'watch-cleanup',
        3 => 'watch',
        _ => 'unmount',
      };
      for (var i = 0; i < t.actions.length; i++) {
        actionDispatcher.dispatchActionSync(
          t.actions[i],
          nodeKey: 'scope:${t.scopeId}:$phase:$i',
          userGesture: false,
        );
      }
    }
  }

  bool _settleLifecycleScopes() {
    if (_disposed ||
        _viewportPtr == 0 ||
        stateStore.isDisposed ||
        _settlingLifecycleScopes) {
      return false;
    }
    if (core.c_aether_viewport_lifecycle_has_scopes(_viewportPtr) == 0) {
      return false;
    }
    _settlingLifecycleScopes = true;
    var moved = false;
    try {
      for (var pass = 0; pass < 8; pass++) {
        final raw = cBridgeReadBytes(
          (ob, bc) => core.c_aether_viewport_lifecycle_pass(
            _viewportPtr,
            stateStore.nativePtr,
            ob,
            bc,
          ),
          core.c_aether_read_result_bytes,
        );
        final transitions = _decodeLifecycleTransitions(raw);
        if (transitions.isEmpty) {
          return moved;
        }
        moved = true;
        _runLifecycleTransitions(transitions);
        if (_aotEnginePtr != 0 &&
            c_upb_viewport_has_state_derivation(_viewportPtr) != 0) {
          final activeRoute = stateStore.getString('sys.active_route');
          final derivNamespace = _currentPath.isNotEmpty
              ? _currentPath
              : (activeRoute != null && activeRoute.isNotEmpty
                    ? activeRoute
                    : 'default_static');
          actionDispatcher.dispatchStateDerivation(
            viewportPtr: _viewportPtr,
            namespace: derivNamespace,
          );
        }
      }
      debugPrint(
        'RuntimeController: UIScreen.lifecycle_scopes did not settle '
        'after 8 passes.',
      );
      return moved;
    } finally {
      _settlingLifecycleScopes = false;
    }
  }

  void _leaveLifecycleScopes() {
    if (_viewportPtr == 0) {
      return;
    }
    if (core.c_aether_viewport_lifecycle_has_scopes(_viewportPtr) == 0) {
      return;
    }
    final raw = cBridgeReadBytes(
      (ob, bc) => core.c_aether_viewport_lifecycle_leave(_viewportPtr, ob, bc),
      core.c_aether_read_result_bytes,
    );
    final transitions = _decodeLifecycleTransitions(raw);
    if (transitions.isNotEmpty) {
      _runLifecycleTransitions(transitions);
    }
  }

  /// Returns a stable [GlobalKey] for `UINode.id` [nodeId] so `ScrollIntoView`
  /// can locate mounted render objects.
  GlobalKey globalKeyForId(String nodeId) =>
      _nodeGlobalKeys.putIfAbsent(nodeId, GlobalKey.new);

  /// Whether node [handle] is currently playing an unmount exit animation and
  /// should retain its last non-excluded layout bounds while hidden.
  bool isNodeExiting(int handle) => _exitingNodeHandles.contains(handle);

  /// Marks or clears [handle] as playing an unmount exit animation, pulsing
  /// ancestor layout containers when [notifyLayout] is `true`.
  void setNodeExiting(int handle, bool exiting, {bool notifyLayout = true}) {
    if (handle < 0) {
      return;
    }
    final changed = exiting
        ? _exitingNodeHandles.add(handle)
        : _exitingNodeHandles.remove(handle);
    if (!changed || !notifyLayout || _disposed || _viewportPtr == 0) {
      return;
    }
    final upb = tree;
    var parent = upb.parentOf(UpbNode(handle));
    while (parent.isValid) {
      _layoutNotifiers[parent.handle]?.pulse();
      parent = upb.parentOf(parent);
    }
    _layoutNotifiers[aetherScreenWrapperHandle]?.pulse();
  }

  void _onStateKeyChanged(String key, String? _) {
    if (_disposed || _viewportPtr == 0) {
      return;
    }
    _scheduleDeclarativeResourceFetch(
      stateStore.resourcesToRefetchForChangedKeys(<String>[key]),
    );
    // Keys that change while a tree update is running (state derivation's
    // writes, or anything its listeners write) are queued and applied right
    // after it, never dropped.
    if (!_pendingChangedKeys.contains(key)) {
      _pendingChangedKeys.add(key);
    }
    if (_applyingStateUpdate) {
      return;
    }
    _applyingStateUpdate = true;
    try {
      for (
        var applied = 0;
        _pendingChangedKeys.isNotEmpty && applied < 256;
        applied++
      ) {
        _applyChangedKey(_pendingChangedKeys.removeAt(0));
        if (_disposed || _viewportPtr == 0) {
          return;
        }
      }
      if (_settleLifecycleScopes()) {
        for (
          var applied = 0;
          _pendingChangedKeys.isNotEmpty && applied < 256;
          applied++
        ) {
          _applyChangedKey(_pendingChangedKeys.removeAt(0));
          if (_disposed || _viewportPtr == 0) {
            return;
          }
        }
      }
      _pendingChangedKeys.clear();
    } finally {
      _applyingStateUpdate = false;
    }
  }

  final List<String> _pendingChangedKeys = <String>[];

  void _applyChangedKey(String key) {
    {
      if (key == 'sys.theme' ||
          key == 'sys.colorScheme' ||
          key == 'sys.is_dark') {
        _themeSeededWithoutSystem = false;
        bool? explicitDark;
        if (key == 'sys.theme') {
          final th =
              stateStore.getString('sys.theme')?.trim().toLowerCase() ?? '';
          if (th == 'dark' || th == 'light') {
            explicitDark = th == 'dark';
            _setNativeStateQuiet('sys.colorScheme', th);
            _setNativeStateQuiet(
              'sys.is_dark',
              explicitDark ? 'true' : 'false',
            );
          }
        } else if (key == 'sys.colorScheme') {
          final cs =
              stateStore.getString('sys.colorScheme')?.trim().toLowerCase() ??
              '';
          if (cs == 'dark' || cs == 'light') {
            explicitDark = cs == 'dark';
            _setNativeStateQuiet('sys.theme', cs);
            _setNativeStateQuiet(
              'sys.is_dark',
              explicitDark ? 'true' : 'false',
            );
          }
        } else if (key == 'sys.is_dark') {
          final rawDark =
              stateStore.getString('sys.is_dark')?.trim().toLowerCase() ?? '';
          if (rawDark == 'true' || rawDark == '1') {
            explicitDark = true;
            _setNativeStateQuiet('sys.theme', 'dark');
            _setNativeStateQuiet('sys.colorScheme', 'dark');
          } else if (rawDark == 'false' || rawDark == '0') {
            explicitDark = false;
            _setNativeStateQuiet('sys.theme', 'light');
            _setNativeStateQuiet('sys.colorScheme', 'light');
          }
        }
        final nextDark = explicitDark ?? effectiveIsDark();
        if (_lastAppliedDark != nextDark) {
          _lastAppliedDark = nextDark;
          if (_aotEnginePtr != 0) {
            final scheme = nextDark ? 'dark' : 'light';
            withUtf8Bytes(scheme, (sp, sl) {
              withUtf8Bytes('flutter', (pp, pl) {
                core.c_aether_aot_update_environment(
                  _aotEnginePtr,
                  sp,
                  sl,
                  _lastFontScale ?? 1.0,
                  _lastViewportWidth ?? 390.0,
                  _lastViewportHeight ?? 844.0,
                  pp,
                  pl,
                );
              });
            });
          }
          _applyColorSchemeInternal(nextDark);
          notifyListeners();
        } else if (explicitDark != null) {
          for (final companionKey in const <String>[
            'sys.theme',
            'sys.colorScheme',
            'sys.is_dark',
          ]) {
            if (companionKey == key) {
              continue;
            }
            final companionChanged = tree.applyChangedKey(companionKey);
            if (companionChanged != null && companionChanged.isNotEmpty) {
              _dispatchInvalidatedHandles(companionChanged);
            }
          }
        }
      }
      if (key == errorBoundariesKey ||
          key == suspensePendingKey ||
          key == 'sys.active_route' ||
          key == 'sys.dir') {
        _markRootWrappersDirty();
        _pulseAllMountedHandles();
        notifyListeners();
      }
      if (_aotEnginePtr != 0 &&
          c_upb_viewport_has_state_derivation(_viewportPtr) != 0) {
        final activeRoute = stateStore.getString('sys.active_route');
        final derivNamespace = _currentPath.isNotEmpty
            ? _currentPath
            : (activeRoute != null && activeRoute.isNotEmpty
                  ? activeRoute
                  : 'default_static');
        actionDispatcher.dispatchStateDerivation(
          viewportPtr: _viewportPtr,
          namespace: derivNamespace,
        );
      }
      final changed = tree.applyChangedKey(key);
      if (changed == null) {
        _markRootWrappersDirty();
        _pulseAllMountedHandles();
        notifyListeners();
        return;
      }
      if (changed.isNotEmpty) {
        _dispatchInvalidatedHandles(changed);
      }
      if (c_upb_tree_needs_compaction(_viewportPtr) != 0) {
        final compacted = c_upb_tree_compact(_viewportPtr) != 0;
        if (compacted) {
          _markRootWrappersDirty();
          _pulseAllMountedHandles();
          notifyListeners();
        }
      }
    }
  }

  /// Starts [resourceIds]' declarative fetches in a microtask, so the loading
  /// state writes they make never re-enter [_onStateKeyChanged] while a tree
  /// update or layout load is in progress.
  void _scheduleDeclarativeResourceFetch(List<String> resourceIds) {
    if (resourceIds.isEmpty) {
      return;
    }
    scheduleMicrotask(() {
      if (!_disposed) {
        unawaited(actionDispatcher.fetchDeclarativeResources(resourceIds));
      }
    });
  }

  void _dispatchInvalidatedHandles(List<int> handles) {
    if (_disposed || _viewportPtr == 0 || handles.isEmpty) {
      return;
    }
    final upb = tree;
    final pulsedNodes = <int>{};
    final pulsedLayouts = <int>{};

    for (final h in handles) {
      if (h < 0) {
        continue;
      }
      pulsedNodes.add(h);
      pulsedLayouts.add(h);

      final node = UpbNode(h);
      final type = NodeType.fromValue(node.type(_viewportPtr));
      final display = CssDisplay.fromValue(
        node.layoutStyleDisplay(_viewportPtr),
      );
      final isFlattenedWrapper =
          type == NodeType.each ||
          type == NodeType.suspense ||
          type == NodeType.errorBoundary ||
          type == NodeType.route ||
          display == CssDisplay.contents;

      // Walk ancestors to mark Taffy layout dirty up to the screen wrapper;
      // only rebuild an ancestor widget if `h` is a flattened structural
      // wrapper (`EACH`, `SUSPENSE`, `ERROR_BOUNDARY`, `display: contents`).
      // A rebuilt ancestor with no mounted widget of its own was flattened by
      // the widget above it (e.g. a lazy `SCROLL_VIEW` mounts its wrappers'
      // children as list items), so the walk continues until it reaches an
      // ancestor whose widget actually builds that child list.
      var parent = upb.parentOf(node);
      var climbedWrapper = isFlattenedWrapper;
      while (parent.isValid) {
        pulsedLayouts.add(parent.handle);
        if (climbedWrapper) {
          pulsedNodes.add(parent.handle);
          final parentType = NodeType.fromValue(parent.type(_viewportPtr));
          final parentDisplay = CssDisplay.fromValue(
            parent.layoutStyleDisplay(_viewportPtr),
          );
          final parentMounted =
              _nodeNotifiers[parent.handle]?.hasListeners ?? false;
          climbedWrapper =
              !parentMounted ||
              parentType == NodeType.each ||
              parentType == NodeType.suspense ||
              parentType == NodeType.errorBoundary ||
              parentType == NodeType.route ||
              parentDisplay == CssDisplay.contents;
        }
        parent = upb.parentOf(parent);
      }
    }

    pulsedLayouts.add(aetherScreenWrapperHandle);
    final root = upb.root;
    if (root.isValid) {
      pulsedLayouts.add(aetherSubtreeWrapperHandle(root.handle));
    }
    for (final layoutHandle in pulsedLayouts) {
      core.c_aether_layout_mark_dirty(_viewportPtr, layoutHandle);
      _layoutNotifiers[layoutHandle]?.pulse();
    }
    for (final nodeHandle in pulsedNodes) {
      _nodeNotifiers[nodeHandle]?.pulse();
    }
  }

  void _pulseAllMountedHandles() {
    for (final n in _layoutNotifiers.values) {
      n.pulse();
    }
    for (final n in _nodeNotifiers.values) {
      n.pulse();
    }
  }

  void _handleFocusCommand(
    String nodeId, {
    required bool focus,
    bool selectAll = false,
  }) {
    if (nodeId.isEmpty) {
      FocusManager.instance.primaryFocus?.unfocus();
      return;
    }
    final fn = _focusNodes[nodeId];
    if (fn == null) {
      return;
    }
    if (focus) {
      fn.requestFocus();
      if (selectAll) {
        final tc = _textControllers[nodeId];
        if (tc != null) {
          tc.selection = TextSelection(
            baseOffset: 0,
            extentOffset: tc.text.length,
          );
        }
      }
    } else {
      fn.unfocus();
    }
  }

  void _handleScrollCommand(
    String nodeId, {
    required double x,
    required double y,
    required bool relative,
    required bool animated,
    int? durationMs,
  }) {
    if (nodeId.isNotEmpty) {
      scrollAutoAdvance.cancel(nodeId);
    }
    ScrollController? sc;
    if (nodeId.isNotEmpty) {
      sc = _scrollControllers[nodeId];
    } else if (_scrollControllers.isNotEmpty) {
      sc = _scrollControllers.values.first;
    }
    if (sc == null || !sc.hasClients) {
      return;
    }
    final isHorizontal = sc.position.axis == Axis.horizontal;
    final delta = isHorizontal ? (x != 0 ? x : y) : (y != 0 ? y : x);
    final target = relative
        ? (sc.offset + delta).clamp(
            sc.position.minScrollExtent,
            sc.position.maxScrollExtent,
          )
        : delta.clamp(sc.position.minScrollExtent, sc.position.maxScrollExtent);
    if (animated) {
      final dur = (durationMs != null && durationMs > 0) ? durationMs : 250;
      sc.animateTo(
        target,
        duration: Duration(milliseconds: dur),
        curve: Curves.easeOutCubic,
      );
    } else {
      sc.jumpTo(target);
    }
  }

  void _handleScrollItemCommand(
    String nodeId, {
    required int? itemIndex,
    required String align,
    required bool animated,
    required int autoAdvanceIntervalMs,
    required bool autoAdvanceLoop,
    required bool autoAdvanceCancelOnInteraction,
    int? durationMs,
  }) {
    final targetSlot = nodeId.isNotEmpty
        ? nodeId
        : (_scrollControllers.keys.isNotEmpty
              ? _scrollControllers.keys.first
              : '');
    if (targetSlot.isEmpty) {
      return;
    }

    void scrollOnce(int idx) {
      final registered = _scrollItemControllers[targetSlot];
      if (registered != null) {
        registered.scrollToItem(
          idx,
          align,
          animated: animated,
          durationMs: durationMs,
        );
        return;
      }
      final sc = _scrollControllers[targetSlot];
      if (sc == null || !sc.hasClients) {
        return;
      }
      final pos = sc.position;
      final items = collectRenderedScrollItems(
        scrollRootContext: _scrollRootKeys[targetSlot]?.currentContext,
        position: pos,
        axis: pos.axis,
      );
      final match = items.where((it) => it.index == idx).firstOrNull;
      if (match == null) {
        return;
      }
      final alignCode = switch (align.trim().toLowerCase()) {
        'start' => ScrollPrimitives.alignStart,
        'center' => ScrollPrimitives.alignCenter,
        'end' => ScrollPrimitives.alignEnd,
        _ => ScrollPrimitives.alignNearest,
      };
      final targetOffset = ScrollPrimitives.alignOffset(
        currentScrollOffset: pos.pixels,
        maxScrollExtent: pos.maxScrollExtent,
        viewportSize: pos.viewportDimension,
        contentItemOffset: match.contentOffset,
        itemSize: match.extent,
        align: alignCode,
      );
      if (animated) {
        final dur = (durationMs != null && durationMs > 0) ? durationMs : 250;
        unawaited(
          sc.animateTo(
            targetOffset,
            duration: Duration(milliseconds: dur),
            curve: Curves.easeOutCubic,
          ),
        );
      } else {
        sc.jumpTo(targetOffset);
      }
    }

    if (itemIndex != null) {
      scrollOnce(itemIndex);
    }

    if (autoAdvanceIntervalMs > 0) {
      var seedIdx = itemIndex;
      if (seedIdx == null) {
        final sc = _scrollControllers[targetSlot];
        if (sc != null && sc.hasClients) {
          final pos = sc.position;
          final items = collectRenderedScrollItems(
            scrollRootContext: _scrollRootKeys[targetSlot]?.currentContext,
            position: pos,
            axis: pos.axis,
          );
          seedIdx = ScrollPrimitives.activeItem(
            items: <({int index, double startInViewport, double size})>[
              for (final it in items)
                (
                  index: it.index,
                  startInViewport: it.contentOffset - pos.pixels,
                  size: it.extent,
                ),
            ],
            viewportSize: pos.viewportDimension,
            snapMode: ScrollSnapMode.unspecified,
          );
        }
      }
      scrollAutoAdvance.configure(
        nodeId: targetSlot,
        intervalMs: autoAdvanceIntervalMs,
        loop: autoAdvanceLoop,
        cancelOnInteraction: autoAdvanceCancelOnInteraction,
        initialIndex: seedIdx ?? 0,
        readItemCount: () {
          final registered = _scrollItemControllers[targetSlot];
          if (registered != null) {
            return registered.itemCount();
          }
          final sc = _scrollControllers[targetSlot];
          if (sc == null || !sc.hasClients) {
            return 0;
          }
          return collectRenderedScrollItems(
            scrollRootContext: _scrollRootKeys[targetSlot]?.currentContext,
            position: sc.position,
            axis: sc.position.axis,
          ).length;
        },
        scrollToIndex: scrollOnce,
      );
    } else {
      scrollAutoAdvance.cancel(targetSlot);
    }
  }

  void _handleScrollIntoViewCommand(String nodeId, {required bool animated}) {
    final revealed = tree.revealId(nodeId);
    if (revealed.isNotEmpty) {
      _dispatchInvalidatedHandles(revealed);
    }
    _scrollWhenBuilt(nodeId, animated: animated, attempt: 0, wrapped: false);
  }

  /// Scrolls the widget of `UINode.id` [nodeId] into view once it is built.
  ///
  /// A target inside a lazy list may not be built yet: the list is paged
  /// forward (then once from the top) a frame at a time until the target
  /// mounts, as Android's `animateScrollToItem` and iOS's `scrollTo` reach
  /// items that were never composed.
  void _scrollWhenBuilt(
    String nodeId, {
    required bool animated,
    required int attempt,
    required bool wrapped,
  }) {
    // A post-frame callback alone never runs on an idle screen (a tap on an
    // anchor link dirties nothing), so a frame is requested for it.
    WidgetsBinding.instance.scheduleFrame();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_disposed) {
        return;
      }
      final ctx = _nodeGlobalKeys[nodeId]?.currentContext;
      if (ctx != null && ctx.mounted) {
        unawaited(
          Scrollable.ensureVisible(
            ctx,
            duration: animated
                ? const Duration(milliseconds: 250)
                : Duration.zero,
            curve: Curves.easeOutCubic,
          ),
        );
        return;
      }
      if (attempt >= 64) {
        return;
      }
      ScrollController? sc;
      for (final candidate in _scrollControllers.values) {
        if (candidate.hasClients &&
            candidate.position.axis == Axis.vertical &&
            candidate.position.maxScrollExtent > 0) {
          sc = candidate;
          break;
        }
      }
      if (sc == null) {
        return;
      }
      final pos = sc.position;
      var nextWrapped = wrapped;
      if (pos.pixels >= pos.maxScrollExtent - 0.5) {
        if (wrapped) {
          return;
        }
        sc.jumpTo(pos.minScrollExtent);
        nextWrapped = true;
      } else {
        sc.jumpTo(
          (pos.pixels + pos.viewportDimension * 0.8).clamp(
            pos.minScrollExtent,
            pos.maxScrollExtent,
          ),
        );
      }
      _scrollWhenBuilt(
        nodeId,
        animated: animated,
        attempt: attempt + 1,
        wrapped: nextWrapped,
      );
    });
  }

  void _handleDialogRequest(DialogRequest? request) {
    final root = _rootController;
    root._activeDialogRequest = request;
    root.notifyListeners();
  }

  void _handleNodeDialogToggle(String targetNodeId, {required bool open}) {
    final target = tree.findById(targetNodeId);
    if (!target.isValid) {
      return;
    }
    final type = NodeType.fromValue(target.type(_viewportPtr));
    final visKey = type == NodeType.drawer
        ? target.drawerVisibleKey(_viewportPtr)
        : target.dialogVisibleKey(_viewportPtr);
    // A `"true"`/`"false"` key is a value, not a state key to write.
    if (visKey.isNotEmpty && visKey != 'true' && visKey != 'false') {
      stateStore.writeGated(
        key: visKey,
        value: open ? 'true' : 'false',
        source: StateWriteSource.layoutCommand,
        isTrusted: stateStore.isRouteTrusted,
      );
    } else if (!open && (visKey == 'true' || visKey.isEmpty)) {
      _dismissedValueOverlays.add(valueOverlayLatchKey(target, _viewportPtr));
      notifyListeners();
    }
  }

  @override
  void dispose() {
    if (_disposed) {
      return;
    }
    if (_hasMountedLayout) {
      _leaveLifecycleScopes();
    }
    final root = _rootController;
    _disposed = true;
    if (!identical(root, this)) {
      root.agentTools.removeSource(this);
    }
    _parentController?._childControllers.remove(this);
    _parentController = null;
    _guestHostController?._childControllers.remove(this);
    _guestHostController = null;
    _childControllers.clear();
    visibilityGroups.clear();
    dropZoneRegistry.clear();
    scrollAutoAdvance.clear();
    _scrollRootKeys.clear();
    _scrollItemControllers.clear();
    _popoverLightDismissedAtMs.clear();
    _dismissedValueOverlays.clear();
    agentTools.dispose();
    stateStore.removeKeyListener(_onStateKeyChanged);
    actionDispatcher.dispose();

    for (final notifier in _nodeNotifiers.values) {
      notifier.dispose();
    }
    _nodeNotifiers.clear();
    for (final notifier in _layoutNotifiers.values) {
      notifier.dispose();
    }
    _layoutNotifiers.clear();

    for (final fn in _focusNodes.values) {
      fn.dispose();
    }
    _focusNodes.clear();
    for (final tc in _textControllers.values) {
      tc.dispose();
    }
    _textControllers.clear();
    _unboundFieldValues.clear();
    _editableTextKeys.clear();
    for (final sc in _scrollControllers.values) {
      sc.dispose();
    }
    _scrollControllers.clear();
    _nodeGlobalKeys.clear();
    _exitingNodeHandles.clear();
    _registeredRouteBytes.clear();
    _navigationStack.clear();
    _retainedTreeSnapshot?.disposeSnapshot();
    _retainedTreeSnapshot = null;

    if (_routerPtr != 0) {
      core.c_aether_router_free(_routerPtr);
      _routerPtr = 0;
    }
    if (_aotEnginePtr != 0) {
      core.c_aether_aot_engine_free(_aotEnginePtr);
      _aotEnginePtr = 0;
    }
    if (_viewportPtr != 0) {
      core.c_aether_viewport_free(_viewportPtr);
      _viewportPtr = 0;
    }
    if (_layoutCachePtr != 0) {
      core.c_aether_layout_cache_free(_layoutCachePtr);
      _layoutCachePtr = 0;
    }
    if (_ownsStateStore) {
      stateStore.dispose();
    }
    super.dispose();
  }
}
