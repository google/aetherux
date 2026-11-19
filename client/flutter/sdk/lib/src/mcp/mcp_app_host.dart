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

/// Host runtime for `<McpApp>` embeds (`UIScreen.mcp_app_embeds`,
/// `UINode.mcp_app_slot`), mirroring Android (`McpAppHost.kt`), iOS
/// (`McpAppHost.swift`), and web (`runtime_mcp_apps.ts`).
///
/// The Rust core (`core/src/mcp_apps.rs`, bridged through `c_bridge.rs`) owns
/// the embed table, CEL evaluation of `resource_uri_expr` / `input_expr` /
/// `result_expr` / `tool_call_result_expr`, validation of the resolver's JSON
/// response (`mcpAppValidateResolution`), and the host side of the SEP-1865
/// JSON-RPC 2.0 bridge (`mcpAppHandleMessage`) with its per-document session.
///
/// This module owns the Flutter platform responsibilities:
/// 1. Slot role handling (`SOLE`, `HOST`, `HTML_CONTENT`, `AETHER_CONTENT`).
/// 2. Resolver transport (`mcp.readResource` host function when registered,
///    else `GET /_aether/api/v1/mcp_apps/resolve`).
/// 3. Sandboxed WebView frame (`webview_flutter` when a platform
///    [WebViewPlatform] is registered, or a host-supplied [WebViewAdapter] /
///    [McpAppHost.frameFactory]), with per-document capability token,
///    top-frame check, non-configurable `window.__AE_MCP_NATIVE_HOST__ = true`,
///    and `window.postMessage` JSON-RPC 2.0 interception.
/// 4. Handshake timeout (`10_000` ms), `SUSPENSE` first-load suspension,
///    `ERROR_BOUNDARY` fallback activation and reset re-resolution, and
///    `mcp_apps.<id>.*` slot state writes.
/// 5. Native `.pb` embeds ([McpAppAetherSlot]): `accept` negotiation with
///    HTML handoff, an isolated guest [RuntimeController] (own store, Boa
///    realm, and dispatcher; no `AgentTools`), `connectDomains` enforcement,
///    and the guest `Aether.mcpApp.*` outbox.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:webview_flutter/webview_flutter_latest.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart'
    show
        cBridgeReadBytes,
        cBridgeReadOptionalBytes,
        withNativeBytes,
        withUtf8Bytes;
import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../layout/flex_layout.dart'
    show
        aetherSubtreeWrapperHandle,
        queryAetherLayoutChildren,
        queryAetherLayoutInsets;
import '../network/network_client.dart' show NetworkClient;
import '../protocol/client_protocol.dart';
import '../protocol/http_errors.dart';
import '../protocol/transport_delegate.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';
import '../widgets/auth_offline_telemetry.dart';
import '../widgets/html_renderer.dart';
import '../widgets/node_renderer.dart'
    show NodeWidget, buildAetherFlexContainer;
import '../widgets/node_style.dart' show RenderFlags;
import '../widgets/runtime_controller.dart';

/// Reserved state prefix for MCP App slot state (`STATE_SEMANTICS.md` §26).
const String mcpAppsStatePrefix = 'mcp_apps.';

/// JavaScript channel name registered on the sandboxed MCP App WebView.
const String mcpAppPortName = '__AetherMcpBridge';

/// Handshake timeout in milliseconds for `ui/initialize` (`STATE_SEMANTICS.md` §26).
const int mcpAppHandshakeTimeoutMs = 10000;

/// Default height in logical pixels (dp) of an MCP App slot before
/// `ui/notifications/size-changed`.
const double mcpAppDefaultHeight = 320.0;

/// Maximum height in logical pixels (dp) an MCP App may request.
const double mcpAppMaxHeight = 20000.0;

/// Maximum byte length of a JSON-RPC message accepted from the WebView port.
const int mcpAppMaxMessageBytes = 1 << 20;

/// Wire value for `MCP_APP_SLOT_ROLE_UNSPECIFIED`.
const int mcpAppSlotRoleUnspecified = 0;

/// Wire value for `MCP_APP_SLOT_ROLE_SOLE`.
const int mcpAppSlotRoleSole = 1;

/// Wire value for `MCP_APP_SLOT_ROLE_HOST`.
const int mcpAppSlotRoleHost = 2;

/// Wire value for `MCP_APP_SLOT_ROLE_HTML_CONTENT`.
const int mcpAppSlotRoleHtmlContent = 3;

/// Wire value for `MCP_APP_SLOT_ROLE_AETHER_CONTENT`.
const int mcpAppSlotRoleAetherContent = 4;

/// Validates an MCP App `embed_id` against `[A-Za-z0-9_-]+`.
bool isValidMcpAppEmbedId(String id) => isValidAetherMcpAppEmbedId(id);

/// Resolves the [McpAppSlotMode] for raw wire [role] and [embedId].
McpAppSlotMode mcpAppSlotMode(bool hasSlot, int role, String embedId) =>
    aetherMcpAppSlotMode(
      hasSlot: hasSlot,
      role: McpAppSlotRole.fromValue(role) ?? McpAppSlotRole.unspecified,
      embedId: embedId,
    );

/// One entry in `UIScreen.mcp_app_embeds` decoded from `c_aether_viewport_mcp_app_embeds`.
@immutable
final class McpAppEmbedInfo {
  /// Creates an [McpAppEmbedInfo].
  const McpAppEmbedInfo({
    required this.id,
    required this.server,
    required this.displayMode,
  });

  /// Unique embed identifier (`[A-Za-z0-9_-]+`).
  final String id;

  /// Logical MCP server name (may be empty when inferred from URI authority).
  final String server;

  /// Initial display mode (`'inline'`, `'pip'`, or `'fullscreen'`).
  final String displayMode;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is McpAppEmbedInfo &&
          other.id == id &&
          other.server == server &&
          other.displayMode == displayMode);

  @override
  int get hashCode => Object.hash(id, server, displayMode);

  @override
  String toString() =>
      'McpAppEmbedInfo(id: $id, server: $server, displayMode: $displayMode)';
}

/// Validated resolution result from `c_aether_viewport_mcp_app_validate_resolution`.
@immutable
final class McpAppResolution {
  /// Creates an [McpAppResolution].
  const McpAppResolution({
    required this.ok,
    required this.url,
    required this.html,
    required this.allow,
    required this.error,
    required this.kind,
    this.format = 'html',
    this.pbBytes,
    this.trusted = false,
    this.prefersBorder = false,
    this.connectDomains = const <String>[],
  });

  /// Creates a failed [McpAppResolution] with [error] and [kind] (default `'resolve'`).
  const McpAppResolution.failure(String error, [String kind = 'resolve'])
    : this(ok: false, url: '', html: '', allow: '', error: error, kind: kind);

  /// Whether resolution succeeded.
  final bool ok;

  /// Trusted URL when resolved to an external URL (`""` when inline [html] is used).
  final String url;

  /// Self-contained HTML document when resolved to inline HTML (`""` when [url] is used).
  final String html;

  /// Semicolon-separated permission policy tokens (`camera`, `microphone`, `clipboard-write`).
  final String allow;

  /// Error message when [ok] is `false`.
  final String error;

  /// Failure kind (`'resolve'`, `'handshake'`, `'render'`) when [ok] is `false`.
  final String kind;

  /// Negotiated format: `'html'` (a sandboxed web view) or `'aether'` (a
  /// native `.pb` screen).
  final String format;

  /// Inline `.pb` `LayoutResponse` bytes when [format] is `'aether'` and the
  /// resolver answered a `blob` (`null` when [url] is used).
  final Uint8List? pbBytes;

  /// Whether the resolver marked this app trusted (never for
  /// `mcp.readResource` answers).
  final bool trusted;

  /// Whether the app asked for a host-drawn border (`_meta.ui.prefersBorder`).
  final bool prefersBorder;

  /// Sanitized `_meta.ui.csp.connectDomains` host-sources a native `.pb`
  /// guest may reach (default-deny when empty and untrusted).
  final List<String> connectDomains;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is McpAppResolution &&
          other.ok == ok &&
          other.url == url &&
          other.html == html &&
          other.allow == allow &&
          other.error == error &&
          other.kind == kind &&
          other.format == format &&
          other.trusted == trusted &&
          other.prefersBorder == prefersBorder &&
          listEquals(other.connectDomains, connectDomains) &&
          listEquals(other.pbBytes, pbBytes));

  @override
  int get hashCode => Object.hash(
    ok,
    url,
    html,
    allow,
    error,
    kind,
    format,
    trusted,
    prefersBorder,
    Object.hashAll(connectDomains),
    pbBytes?.length ?? -1,
  );
}

/// One queued `Aether.mcpApp.*` JSON-RPC request drained from a native `.pb`
/// guest's outbox.
@immutable
final class McpAppGuestRequest {
  /// Creates an [McpAppGuestRequest].
  const McpAppGuestRequest({required this.callbackId, required this.message});

  /// The guest Promise callback ID (`""` for notifications).
  final String callbackId;

  /// The SEP-1865 JSON-RPC message.
  final String message;
}

/// Outcome of handling one SEP-1865 JSON-RPC message via
/// `c_aether_viewport_mcp_app_handle_message`.
@immutable
final class McpAppBridgeOutcome {
  /// Creates an [McpAppBridgeOutcome].
  const McpAppBridgeOutcome({
    required this.reply,
    required this.actions,
    required this.toolCallId,
    required this.event,
    required this.height,
    required this.openUrl,
    required this.becameReady,
  });

  /// Immediate JSON-RPC response string to deliver back to the frame (`""` if none).
  final String reply;

  /// Embed actions (`onToolCall`, `onMessage`, `onContextUpdate`, `onLoad`, `onError`)
  /// with `$event` already bound in `Action.row_scope`.
  final List<ClientAction> actions;

  /// JSON-RPC request ID of a `tools/call` request awaiting `tool_call_result_expr`
  /// (`""` when this message is not a `tools/call`).
  final String toolCallId;

  /// JSON-encoded `$event` payload for [toolCallId].
  final String event;

  /// Clamped height in dp from `ui/notifications/size-changed`, or `null` if unchanged.
  final double? height;

  /// Validated external URL from `ui/open-link` (`http`, `https`, `mailto`, `tel`), or `""`.
  final String openUrl;

  /// Whether this message completed the `ui/notifications/initialized` handshake.
  final bool becameReady;
}

/// Loaded MCP App document descriptor paired with its per-document capability [token].
@immutable
final class McpAppDocument {
  /// Creates an [McpAppDocument].
  const McpAppDocument({
    required this.embedId,
    required this.token,
    required this.html,
    required this.url,
    required this.baseUrl,
    required this.allow,
  });

  /// Embed identifier (`UIScreen.mcp_app_embeds[i].id`).
  final String embedId;

  /// Per-document random capability token required on all bridge messages.
  final String token;

  /// Inline HTML document (`""` when [url] is used).
  final String html;

  /// Trusted URL (`""` when [html] is used).
  final String url;

  /// Base URL used for relative resolution.
  final String baseUrl;

  /// Semicolon-separated permission policy tokens (`camera`, `microphone`, `clipboard-write`).
  final String allow;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is McpAppDocument &&
          other.embedId == embedId &&
          other.token == token &&
          other.html == html &&
          other.url == url &&
          other.baseUrl == baseUrl &&
          other.allow == allow);

  @override
  int get hashCode => Object.hash(embedId, token, html, url, baseUrl, allow);
}

/// Binary cursor decoders for the `c_aether_viewport_mcp_app_*` C ABI buffers.
abstract final class McpAppCodec {
  /// Decodes `c_aether_viewport_mcp_app_embeds` cursor bytes.
  static List<McpAppEmbedInfo> decodeEmbeds(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const <McpAppEmbedInfo>[];
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final n = c.readInt32().clamp(0, 1024);
      return List<McpAppEmbedInfo>.generate(
        n,
        (_) => McpAppEmbedInfo(
          id: c.readString(),
          server: c.readString(),
          displayMode: c.readString(),
        ),
        growable: false,
      );
    } on Object {
      return const <McpAppEmbedInfo>[];
    }
  }

  /// Decodes `c_aether_viewport_mcp_app_actions` cursor bytes.
  static List<ClientAction> decodeActions(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const <ClientAction>[];
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final n = c.readInt32().clamp(0, 64);
      return List<ClientAction>.generate(
        n,
        (_) => ClientAction.read(c),
        growable: false,
      );
    } on Object {
      return const <ClientAction>[];
    }
  }

  /// Decodes `c_aether_viewport_mcp_app_validate_resolution` cursor bytes.
  static McpAppResolution decodeResolution(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const McpAppResolution.failure(
        'Empty resolution buffer.',
        'resolve',
      );
    }
    try {
      final c = UpbBinaryCursor(bytes);
      return McpAppResolution(
        ok: c.readBool(),
        url: c.readString(),
        html: c.readString(),
        allow: c.readString(),
        error: c.readString(),
        kind: c.readString(),
      );
    } on Object {
      return const McpAppResolution.failure(
        'Malformed resolution buffer.',
        'resolve',
      );
    }
  }

  /// Decodes `c_aether_mcp_app_validate_resolution_with_accept` cursor bytes:
  /// `bool ok, str format, str url, str html, bytes pb, str allow,
  /// bool trusted, bool prefers_border, i32 n, n x str domain, str error,
  /// str kind`.
  static McpAppResolution decodeResolutionWithAccept(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const McpAppResolution.failure(
        'Empty resolution buffer.',
        'resolve',
      );
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final ok = c.readBool();
      final format = c.readString();
      final url = c.readString();
      final html = c.readString();
      final pb = c.readBytes();
      final allow = c.readString();
      final trusted = c.readBool();
      final prefersBorder = c.readBool();
      final domainCount = c.readInt32().clamp(0, 64);
      final domains = List<String>.generate(
        domainCount,
        (_) => c.readString(),
        growable: false,
      );
      final error = c.readString();
      final kind = c.readString();
      return McpAppResolution(
        ok: ok,
        url: url,
        html: html,
        allow: allow,
        error: error,
        kind: kind,
        format: format == 'aether' ? 'aether' : 'html',
        pbBytes: pb.isEmpty ? null : pb,
        trusted: trusted,
        prefersBorder: prefersBorder,
        connectDomains: domains,
      );
    } on Object {
      return const McpAppResolution.failure(
        'Malformed resolution buffer.',
        'resolve',
      );
    }
  }

  /// Decodes `c_aether_state_store_mcp_app_drain_guest_requests` cursor bytes
  /// (`i32 n, n x {str callback_id, str message}`).
  static List<McpAppGuestRequest> decodeGuestRequests(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const <McpAppGuestRequest>[];
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final n = c.readInt32().clamp(0, 256);
      return List<McpAppGuestRequest>.generate(
        n,
        (_) => McpAppGuestRequest(
          callbackId: c.readString(),
          message: c.readString(),
        ),
        growable: false,
      );
    } on Object {
      return const <McpAppGuestRequest>[];
    }
  }

  /// Decodes `c_aether_viewport_mcp_app_handle_message` cursor bytes.
  static McpAppBridgeOutcome decodeBridgeOutcome(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const McpAppBridgeOutcome(
        reply: '',
        actions: <ClientAction>[],
        toolCallId: '',
        event: '',
        height: null,
        openUrl: '',
        becameReady: false,
      );
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final reply = c.readString();
      final actionCount = c.readInt32().clamp(0, 64);
      final actions = List<ClientAction>.generate(
        actionCount,
        (_) => ClientAction.read(c),
        growable: false,
      );
      final toolCallId = c.readString();
      final event = c.readString();
      final rawHeight = c.readFloat64();
      final openUrl = c.readString();
      final becameReady = c.readBool();
      return McpAppBridgeOutcome(
        reply: reply,
        actions: actions,
        toolCallId: toolCallId,
        event: event,
        height: rawHeight.isFinite && rawHeight >= 0 ? rawHeight : null,
        openUrl: openUrl,
        becameReady: becameReady,
      );
    } on Object {
      return const McpAppBridgeOutcome(
        reply: '',
        actions: <ClientAction>[],
        toolCallId: '',
        event: '',
        height: null,
        openUrl: '',
        becameReady: false,
      );
    }
  }

  /// Decodes `c_aether_viewport_mcp_app_poll_notifications` cursor bytes.
  static List<String> decodeNotifications(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const <String>[];
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final n = c.readInt32().clamp(0, 64);
      return List<String>.generate(n, (_) => c.readString(), growable: false);
    } on Object {
      return const <String>[];
    }
  }
}

/// Seeds `mcp_apps.<id>.status = 'loading'` and `mcp_apps.<id>.format`
/// (`'html'`, or `'aether'` for an embed accepting native `.pb`) for every
/// valid embed in [tree] that does not yet have a value in [stateStore], so
/// the initial content branch of a `HOST` layout passes its guard from the
/// first frame (`STATE_SEMANTICS.md` §26).
void seedMcpAppSlotState(UpbTree tree, StateStore stateStore) {
  if (tree.viewportPtr == 0 || stateStore.isDisposed || !tree.mcpAppHasEmbeds) {
    return;
  }
  final embeds = McpAppCodec.decodeEmbeds(tree.mcpAppEmbeds());
  for (final embed in embeds) {
    if (!isValidMcpAppEmbedId(embed.id)) {
      continue;
    }
    final statusKey = '$mcpAppsStatePrefix${embed.id}.status';
    if ((stateStore.getString(statusKey) ?? '').isEmpty) {
      stateStore.setString(statusKey, 'loading');
    }
    final formatKey = '$mcpAppsStatePrefix${embed.id}.format';
    if ((stateStore.getString(formatKey) ?? '').isEmpty) {
      final accept = tree.mcpAppAccept(embed.id);
      stateStore.setString(formatKey, accept == 'html' ? 'html' : 'aether');
    }
  }
}

/// Writes `mcp_apps.<embedId>.status`, `.format`, `.error`, and `.kind`
/// in a single [StateStore] batch (`STATE_SEMANTICS.md` §26).
void writeMcpAppSlotState(
  StateStore stateStore,
  String embedId,
  String status,
  String? error,
  String? kind, {
  String format = 'html',
}) {
  if (!isValidMcpAppEmbedId(embedId) || stateStore.isDisposed) {
    return;
  }
  final prefix = '$mcpAppsStatePrefix$embedId.';
  stateStore.beginBatch();
  try {
    stateStore
      ..setString('${prefix}status', status)
      ..setString('${prefix}format', format);
    if (error != null) {
      stateStore.setString('${prefix}error', error);
    } else {
      stateStore.remove('${prefix}error');
    }
    if (kind != null) {
      stateStore.setString('${prefix}kind', kind);
    } else {
      stateStore.remove('${prefix}kind');
    }
  } finally {
    stateStore.commitBatch();
  }
}

final RegExp _safeIdentRegex = RegExp(r'^[A-Za-z0-9_]+$');
final RegExp _safeTokenRegex = RegExp(r'^[A-Za-z0-9]+$');

/// Builds the capability-token-scoped JavaScript bridge shim injected into the
/// top frame of an `<McpApp>` WebView (`McpAppHost.kt` `mcpAppShimScript`).
///
/// The shim:
/// - Runs only in the top frame (`window.top === window`).
/// - Captures `window[portName]` into a closure and deletes the global property
///   so subframes and later scripts cannot grab the raw bridge port.
/// - Defines `window.__AE_MCP_NATIVE_HOST__ = true` as non-configurable and
///   non-writable so `aether_mcp_app.js` sends JSON-RPC 2.0 to `window` rather
///   than `window.parent`.
/// - Wraps `window.postMessage` so JSON-RPC 2.0 objects (`jsonrpc === '2.0'`)
///   are forwarded over the native port prefixed with `'$token\n'`, while
///   non-JSON-RPC messages pass through to the original `window.postMessage`.
String mcpAppShimScript(String portName, String token) {
  if (!_safeIdentRegex.hasMatch(portName)) {
    throw ArgumentError.value(portName, 'portName', 'Invalid port identifier.');
  }
  if (!_safeTokenRegex.hasMatch(token)) {
    throw ArgumentError.value(token, 'token', 'Invalid capability token.');
  }
  return '(function(){'
      'if(window.top!==window)return;'
      "var port=window['$portName'];"
      'if(!port||typeof port.postMessage!==\'function\')return;'
      "try{delete window['$portName'];}catch(_){}"
      "Object.defineProperty(window,'__AE_MCP_NATIVE_HOST__',"
      '{value:true,configurable:false,writable:false});'
      'var orig=window.postMessage?window.postMessage.bind(window):null;'
      'window.postMessage=function(m,t,tr){'
      "if(m&&typeof m==='object'&&m.jsonrpc==='2.0'){"
      'var s;try{s=JSON.stringify(m);}catch(_){return;}'
      "if(typeof s==='string')port.postMessage('$token\\n'+s);"
      'return;'
      '}'
      'if(orig)return orig(m,t,tr);'
      '};'
      '})();';
}

/// Builds the JavaScript snippet that delivers a host JSON-RPC [message] into
/// the `<McpApp>` document as a `MessageEvent('message', {data, source: window})`,
/// escaping `U+2028` and `U+2029` line terminators (`McpAppHost.kt`
/// `mcpAppDeliverScript`). Returns `null` if [message] is not valid JSON.
String? mcpAppDeliverScript(String message) {
  final trimmed = message.trim();
  if (trimmed.isEmpty) {
    return null;
  }
  final canonical = canonicalizeAetherJson(trimmed);
  if (canonical == null) {
    return null;
  }
  final safe = canonical
      .replaceAll('\u2028', r'\u2028')
      .replaceAll('\u2029', r'\u2029');
  return "window.dispatchEvent(new MessageEvent('message',{data:$safe,source:window}));";
}

/// Parses a semicolon-separated `allow` policy string into the set of
/// recognized permission feature tokens (`camera`, `microphone`,
/// `clipboard-write`).
Set<String> mcpAppAllowFeatures(String allow) {
  if (allow.trim().isEmpty) {
    return const <String>{};
  }
  final out = <String>{};
  for (final part in allow.split(';')) {
    final token = part.trim().split(RegExp(r'\s+')).firstOrNull ?? '';
    if (token == 'camera' ||
        token == 'microphone' ||
        token == 'clipboard-write') {
      out.add(token);
    }
  }
  return out;
}

/// Filters [requested] WebView permission resources against the semicolon-separated
/// [allow] policy (`camera` and `microphone`).
List<String> mcpAppGrantedResources(
  String allow,
  List<String> requested, {
  required String cameraResource,
  required String micResource,
}) {
  final features = mcpAppAllowFeatures(allow);
  return <String>[
    for (final res in requested)
      if ((res == cameraResource && features.contains('camera')) ||
          (res == micResource && features.contains('microphone')))
        res,
  ];
}

/// Extracts the normalized `scheme://host[:port]` HTTP(S) origin of [url], or
/// `null` for non-HTTP(S), malformed, or credential-bearing URLs.
String? mcpAppHttpOrigin(String url) {
  final trimmed = url.trim();
  if (trimmed.isEmpty) {
    return null;
  }
  final uri = Uri.tryParse(trimmed);
  if (uri == null || !uri.hasScheme || !uri.hasAuthority) {
    return null;
  }
  if (uri.userInfo.isNotEmpty) {
    return null;
  }
  final scheme = uri.scheme.toLowerCase();
  if (scheme != 'http' && scheme != 'https') {
    return null;
  }
  final host = uri.host.toLowerCase();
  if (host.isEmpty) {
    return null;
  }
  final hasExplicitPort =
      uri.hasPort &&
      !((scheme == 'http' && uri.port == 80) ||
          (scheme == 'https' && uri.port == 443));
  final portSuffix = hasExplicitPort ? ':${uri.port}' : '';
  return '$scheme://$host$portSuffix';
}

/// Resolves the active screen's base URL on [controller] for relative MCP App
/// resolver requests.
String mcpAppScreenBaseUrl(RuntimeController controller) {
  final clientUri = controller.attachedClient?.baseUri;
  if (clientUri != null) {
    return clientUri.toString();
  }
  final origin = controller.actionDispatcher.currentOrigin.trim();
  if (origin.isNotEmpty) {
    return origin;
  }
  final activeRoute =
      controller.stateStore.getString('sys.active_route') ??
      controller.currentPath;
  if (activeRoute.startsWith('http://') || activeRoute.startsWith('https://')) {
    return activeRoute;
  }
  return '';
}

/// Handle to a scheduled handshake timeout timer.
abstract interface class McpAppCancellable {
  /// Cancels the scheduled callback if it has not yet fired.
  void cancel();
}

final class _TimerCancellable implements McpAppCancellable {
  _TimerCancellable(this._timer);
  final Timer _timer;

  @override
  void cancel() => _timer.cancel();
}

/// Abstraction over the WebView frame displaying an [McpAppDocument], used by
/// [McpAppHtmlSlot] and replaceable in tests via [McpAppHost.frameFactory].
abstract interface class McpAppFrame {
  /// Loads [doc] into the frame.
  void load(McpAppDocument doc);

  /// Delivers a host JSON-RPC [message] into [doc] if [doc] is still current.
  void deliver(McpAppDocument doc, String message);

  /// Updates the frame's preferred height in logical pixels (dp).
  void setHeight(double heightDp);

  /// Tears down the frame and releases any underlying WebView resources.
  void destroy();
}

/// Platform dependency interface for [McpAppController], matching
/// `McpAppHostDeps` in `McpAppHost.kt`.
abstract interface class McpAppHostDeps {
  /// Reads the current `UINode.mcp_app_slot.embed_id` (`null` if unset).
  String? readEmbedId();

  /// Evaluates the embed's `resource_uri` / `resource_uri_expr`.
  String resolveUri(String id);

  /// Reads the embed's `server`.
  String resolveServer(String id);

  /// Resolves `(id, uri, server)` asynchronously and invokes [onDone].
  void resolve(
    String id,
    String uri,
    String server,
    void Function(McpAppResolution resolution) onDone,
  );

  /// Resets the core SEP-1865 bridge session for [id].
  void resetSession(String id);

  /// Passes a raw JSON-RPC [message] to `c_aether_viewport_mcp_app_handle_message`.
  McpAppBridgeOutcome handleMessage(String id, String message);

  /// Evaluates `tool_call_result_expr` for [callId] and [event] via
  /// `c_aether_viewport_mcp_app_tool_result_reply`.
  String toolResultReply(String id, String callId, String event);

  /// Polls outbound `ui/notifications/*` messages via
  /// `c_aether_viewport_mcp_app_poll_notifications`.
  List<String> pollNotifications(String id);

  /// Dispatches embed actions (`onLoad`, `onError`, etc.) for [trigger] with
  /// [event] bound as `$event`.
  void runEmbedActions(String id, String trigger, Map<String, String> event);

  /// Dispatches a decoded [ClientAction].
  void runAction(ClientAction action);

  /// Writes `mcp_apps.<id>.status`, `.format`, `.error`, and `.kind`.
  void writeSlotState(String id, String status, String? error, String? kind);

  /// Registers or settles the slot's first-load `SUSPENSE` source.
  void markSuspense(bool suspended);

  /// Marks the nearest `ERROR_BOUNDARY` ancestor as errored; returns `true` if
  /// an `ERROR_BOUNDARY` ancestor exists.
  bool markErrorBoundary();

  /// Opens a validated external URL (`http`, `https`, `mailto`, `tel`).
  void openExternalUrl(String url);

  /// Schedules the handshake timeout callback after [delayMs] milliseconds.
  McpAppCancellable scheduleHandshakeTimeout(
    int delayMs,
    void Function() onFire,
  );

  /// Generates a fresh per-document random capability token (`[0-9a-f]{32}`).
  String newToken();

  /// Called when a resolved [McpAppDocument] is ready to load into the frame.
  void onDocumentLoaded(McpAppDocument doc);

  /// Called when [doc] is replaced or unloaded; when [teardown] is `true`, the
  /// host sends `ui/resource-teardown` before tearing down the frame.
  void onDocumentReplaced(McpAppDocument doc, {required bool teardown});

  /// Delivers a JSON-RPC [message] to the frame displaying [doc].
  void deliverToFrame(McpAppDocument doc, String message);

  /// Updates the slot's height in logical pixels (dp).
  void onHeightChanged(double heightDp);
}

/// Lifecycle and SEP-1865 bridge state machine for a single `<McpApp>` slot,
/// matching `McpAppController` in `McpAppHost.kt`.
final class McpAppController {
  /// Creates an [McpAppController] backed by [deps].
  McpAppController(this.deps);

  /// Platform dependencies.
  final McpAppHostDeps deps;

  String? _embedId;
  String? _stateKey;
  String? _resolvingKey;
  String? _failedKey;
  int _gen = 0;
  bool _settledOnce = false;
  bool _initialized = false;
  bool _ready = false;
  bool _syncing = false;
  bool _resync = false;
  bool _disposed = false;
  McpAppDocument? _currentDoc;
  McpAppDocument? _activeDoc;
  McpAppCancellable? _handshakeTimer;

  static const int _maxSyncPasses = 4;

  static bool _isInitializeRequest(String message) {
    try {
      final decoded = jsonDecode(message);
      if (decoded is Map) {
        return decoded['method'] == 'ui/initialize' && decoded['id'] != null;
      }
    } on Object {
      // Malformed JSON is handled by the core bridge.
    }
    return false;
  }

  /// Currently loaded document, if any.
  McpAppDocument? get currentDocument => _currentDoc;

  /// Clears any failed resolution key so the next [sync] re-resolves the embed
  /// (used when an enclosing `ERROR_BOUNDARY` resets in place).
  void retryAfterErrorBoundaryReset() {
    if (_disposed) {
      return;
    }
    _failedKey = null;
    sync();
  }

  /// Synchronizes the slot with the current embed ID, URI, and reactive
  /// expressions (`input_expr`, `result_expr`, `sys.theme`).
  void sync() {
    if (_disposed) {
      return;
    }
    if (_syncing) {
      _resync = true;
      return;
    }
    _syncing = true;
    try {
      for (var pass = 0; pass < _maxSyncPasses; pass++) {
        _resync = false;
        _syncPass();
        if (!_resync || _disposed) {
          break;
        }
      }
    } finally {
      _syncing = false;
    }
  }

  void _syncPass() {
    final rawId = deps.readEmbedId()?.trim() ?? '';
    final id = isValidMcpAppEmbedId(rawId) ? rawId : '';
    if (id.isEmpty) {
      _unload();
      return;
    }
    _embedId = id;
    final uri = deps.resolveUri(id);
    final server = deps.resolveServer(id);
    final nextKey = '$id\n$server\n$uri';
    if (!uri.startsWith('ui://')) {
      if (_failedKey != nextKey) {
        _gen += 1;
        _resolvingKey = nextKey;
        if (!_settledOnce && _currentDoc == null) {
          deps.markSuspense(true);
        }
        deps.writeSlotState(id, 'loading', null, null);
        _fail(
          _gen,
          uri.isEmpty
              ? 'The embed has no resource URI.'
              : 'Not a ui:// resource URI: $uri',
          'resolve',
        );
      }
      return;
    }
    if (nextKey != _stateKey &&
        nextKey != _resolvingKey &&
        nextKey != _failedKey) {
      _resolve(nextKey, id, uri, server);
      return;
    }
    final doc = _activeDoc;
    if (_ready && doc != null) {
      for (final n in deps.pollNotifications(id)) {
        if (_activeDoc == doc) {
          deps.deliverToFrame(doc, n);
        }
      }
    }
  }

  /// Tears down the controller, cancelling in-flight resolutions and handshake
  /// timers and settling any pending `SUSPENSE`.
  void dispose() {
    if (_disposed) {
      return;
    }
    _disposed = true;
    _gen += 1;
    _cancelHandshake();
    _initialized = false;
    _ready = false;
    final doc = _currentDoc;
    if (doc != null) {
      _activeDoc = null;
      _currentDoc = null;
      deps.onDocumentReplaced(doc, teardown: true);
    }
    final id = _embedId;
    if (id != null) {
      deps.resetSession(id);
    }
    if (!_settledOnce) {
      _settledOnce = true;
      deps.markSuspense(false);
    }
  }

  void _resolve(String nextKey, String id, String uri, String server) {
    _gen += 1;
    final myGen = _gen;
    _resolvingKey = nextKey;
    _failedKey = null;
    _initialized = false;
    _ready = false;
    _cancelHandshake();
    if (!_settledOnce && _currentDoc == null) {
      deps.markSuspense(true);
    }
    deps.writeSlotState(id, 'loading', null, null);
    deps.resolve(id, uri, server, (r) {
      if (_disposed || myGen != _gen) {
        return;
      }
      if (!r.ok) {
        _fail(
          myGen,
          r.error.isEmpty ? 'MCP App failed to resolve.' : r.error,
          r.kind.isEmpty ? 'resolve' : r.kind,
        );
      } else {
        _load(myGen, r);
      }
    });
  }

  void _load(int gen, McpAppResolution r) {
    if (_disposed || gen != _gen) {
      return;
    }
    final id = _embedId;
    if (id == null) {
      return;
    }
    final prev = _currentDoc;
    if (prev != null) {
      _activeDoc = null;
      deps.onDocumentReplaced(prev, teardown: true);
    }
    deps.resetSession(id);
    _stateKey = _resolvingKey;
    _resolvingKey = null;
    _failedKey = null;
    _initialized = false;
    _ready = false;
    final token = deps.newToken();
    final baseUrl = r.url.isNotEmpty
        ? (mcpAppHttpOrigin(r.url) ?? 'https://aether-mcp.invalid/')
        : 'https://aether-mcp.invalid/';
    final doc = McpAppDocument(
      embedId: id,
      token: token,
      html: r.html,
      url: r.url,
      baseUrl: baseUrl,
      allow: r.allow,
    );
    _currentDoc = doc;
    _activeDoc = doc;
    if (!_settledOnce) {
      _settledOnce = true;
      deps.markSuspense(false);
    }
    deps.writeSlotState(id, 'ready', null, null);
    deps.onHeightChanged(mcpAppDefaultHeight);
    deps.onDocumentLoaded(doc);
    _startHandshakeTimer(gen);
    deps.runEmbedActions(id, 'onLoad', <String, String>{
      'format': 'html',
      'embedId': id,
    });
  }

  void _fail(int gen, String message, String kind) {
    if (_disposed || gen != _gen) {
      return;
    }
    final id = _embedId;
    if (id == null) {
      return;
    }
    _cancelHandshake();
    _initialized = false;
    _ready = false;
    final doc = _currentDoc;
    if (doc != null) {
      _activeDoc = null;
      deps.onDocumentReplaced(doc, teardown: false);
    }
    _stateKey = null;
    _failedKey = _resolvingKey;
    _resolvingKey = null;
    if (!_settledOnce) {
      _settledOnce = true;
      deps.markSuspense(false);
    }
    deps.writeSlotState(id, 'error', message, kind);
    deps.runEmbedActions(id, 'onError', <String, String>{
      'error': message,
      'message': message,
      'kind': kind,
      'embedId': id,
    });
    deps.markErrorBoundary();
  }

  void _unload() {
    _gen += 1;
    _cancelHandshake();
    _initialized = false;
    _ready = false;
    final doc = _currentDoc;
    if (doc != null) {
      _activeDoc = null;
      _currentDoc = null;
      deps.onDocumentReplaced(doc, teardown: true);
    }
    final id = _embedId;
    if (id != null) {
      deps.resetSession(id);
    }
    _embedId = null;
    _stateKey = null;
    _resolvingKey = null;
    _failedKey = null;
    if (!_settledOnce) {
      _settledOnce = true;
      deps.markSuspense(false);
    }
  }

  void _startHandshakeTimer(int gen) {
    _cancelHandshake();
    _handshakeTimer = deps.scheduleHandshakeTimeout(
      mcpAppHandshakeTimeoutMs,
      () {
        _handshakeTimer = null;
        if (_disposed || gen != _gen || _initialized) {
          return;
        }
        _resolvingKey = _stateKey;
        _fail(
          gen,
          'MCP App did not complete the initialization handshake before the timeout.',
          'handshake',
        );
      },
    );
  }

  void _cancelHandshake() {
    _handshakeTimer?.cancel();
    _handshakeTimer = null;
  }

  /// Called by the frame when [doc] finishes loading its main frame.
  void onPageFinished(McpAppDocument doc) {
    if (_disposed || _activeDoc != doc || _initialized) {
      return;
    }
    if (_handshakeTimer == null) {
      _startHandshakeTimer(_gen);
    }
  }

  /// Called by the frame when a same-origin navigation replaces the document in
  /// place, resetting the session and rotating the capability token.
  McpAppDocument? onInFrameNavigation(McpAppDocument oldDoc) {
    if (_disposed || _activeDoc != oldDoc) {
      return null;
    }
    final id = _embedId;
    if (id == null) {
      return null;
    }
    deps.onDocumentReplaced(oldDoc, teardown: true);
    deps.resetSession(id);
    _initialized = false;
    _ready = false;
    final rotated = McpAppDocument(
      embedId: oldDoc.embedId,
      token: deps.newToken(),
      html: oldDoc.html,
      url: oldDoc.url,
      baseUrl: oldDoc.baseUrl,
      allow: oldDoc.allow,
    );
    _currentDoc = rotated;
    _activeDoc = rotated;
    _startHandshakeTimer(_gen);
    return rotated;
  }

  /// Called by the frame when the WebView render process crashes or is killed.
  void onRenderProcessGone(McpAppDocument doc) {
    if (_disposed || _currentDoc != doc) {
      return;
    }
    _resolvingKey = _stateKey ?? _resolvingKey;
    _fail(_gen, "The app's web view process went away.", 'crashed');
  }

  /// Called by the frame when the current platform cannot create a WebView.
  void onUnsupported(McpAppDocument doc) {
    if (_disposed || _currentDoc != doc) {
      return;
    }
    _resolvingKey = _stateKey ?? _resolvingKey;
    _fail(_gen, 'MCP Apps are not supported on this device.', 'render');
  }

  /// Processes a raw message posted to the frame's bridge port for [doc].
  void onMessage(McpAppDocument doc, String raw) {
    if (_disposed || _activeDoc != doc) {
      return;
    }
    final id = _embedId;
    if (id == null) {
      return;
    }
    if (raw.length > mcpAppMaxMessageBytes + 64) {
      return;
    }
    final nl = raw.indexOf('\n');
    if (nl <= 0) {
      return;
    }
    final tok = raw.substring(0, nl);
    if (tok != doc.token) {
      return;
    }
    final body = raw.substring(nl + 1);
    if (utf8.encode(body).length > mcpAppMaxMessageBytes) {
      return;
    }

    final myGen = _gen;
    final outcome = deps.handleMessage(id, body);
    if (!_initialized &&
        outcome.reply.isNotEmpty &&
        _isInitializeRequest(body)) {
      _initialized = true;
      _cancelHandshake();
    }
    if (outcome.reply.isNotEmpty && _activeDoc == doc) {
      deps.deliverToFrame(doc, outcome.reply);
    }
    if (outcome.becameReady && _activeDoc == doc) {
      _initialized = true;
      _ready = true;
      _cancelHandshake();
    }
    final h = outcome.height;
    if (h != null && h.isFinite && h > 0 && _activeDoc == doc) {
      deps.onHeightChanged(h.clamp(1.0, mcpAppMaxHeight));
    }
    if (outcome.openUrl.isNotEmpty && _activeDoc == doc) {
      deps.openExternalUrl(outcome.openUrl);
    }
    for (final action in outcome.actions) {
      if (_disposed || myGen != _gen || _activeDoc != doc) {
        return;
      }
      deps.runAction(action);
    }
    if (_disposed || myGen != _gen || _activeDoc != doc) {
      return;
    }
    if (outcome.toolCallId.isNotEmpty) {
      final toolReply = deps.toolResultReply(
        id,
        outcome.toolCallId,
        outcome.event,
      );
      if (toolReply.isNotEmpty && _activeDoc == doc) {
        deps.deliverToFrame(doc, toolReply);
      }
    }
    if (_ready && (outcome.becameReady || outcome.actions.isNotEmpty)) {
      for (final n in deps.pollNotifications(id)) {
        if (_activeDoc == doc) {
          deps.deliverToFrame(doc, n);
        }
      }
    }
  }
}

/// HTTP response tuple returned by [McpAppHttp.fetcher].
typedef McpAppHttpResult = ({int statusCode, String body});

/// Pluggable HTTP GET fetcher for `McpAppResolver`.
typedef McpAppHttpFetcher = Future<McpAppHttpResult> Function(
  String url,
  Map<String, String> headers,
);

/// HTTP transport for `/_aether/api/v1/mcp_apps/resolve`, supporting
/// [AuthManager] 401 retry and hermetic test overrides via [fetcher].
abstract final class McpAppHttp {
  /// Optional hermetic test override for HTTP GET requests.
  static McpAppHttpFetcher? fetcher;

  /// Performs an HTTP GET to [url] with `Accept: application/json` and
  /// `X-Aether-Client: native`.
  static Future<McpAppHttpResult> get(
    String url, {
    RuntimeController? controller,
  }) async {
    Future<McpAppHttpResult> sendOnce(Map<String, String> extraHeaders) async {
      final headers = <String, String>{
        'Accept': 'application/json',
        'X-Aether-Client': 'native',
        ...extraHeaders,
      };
      final custom = fetcher;
      if (custom != null) {
        return custom(url, headers);
      }
      final uri = Uri.tryParse(url);
      if (uri == null || !uri.hasScheme) {
        return (statusCode: 0, body: 'Invalid resolver URL');
      }
      final client = HttpClient()
        ..connectionTimeout = const Duration(seconds: 10);
      try {
        final req = await client.getUrl(uri);
        headers.forEach(req.headers.set);
        final resp = await req.close().timeout(const Duration(seconds: 15));
        final body = await resp.transform(utf8.decoder).join();
        return (statusCode: resp.statusCode, body: body);
      } on Object catch (err) {
        return (statusCode: 0, body: err.toString());
      } finally {
        client.close(force: true);
      }
    }

    final auth = controller?.authManager;
    if (auth != null && controller != null) {
      final outcome = await auth.executeWith401Retry<McpAppHttpResult>(
        request: AuthRequest(
          kind: AuthRequestKind.route,
          url: url,
          appOrigin: controller.actionDispatcher.currentOrigin,
          trusted: controller.stateStore.isRouteTrusted,
        ),
        send: (extraHeaders) async {
          final res = await sendOnce(extraHeaders);
          return (statusCode: res.statusCode, response: res);
        },
      );
      return outcome.response;
    }
    return sendOnce(const <String, String>{});
  }

  /// Optional hermetic test override for native `.pb` layout fetches.
  static Future<({int statusCode, Uint8List body})> Function(String url)?
  bytesFetcher;

  /// Fetches the native `.pb` `LayoutResponse` at [url] for a resolved
  /// `format: "aether"` embed: no cookies, no redirects, no credentials.
  static Future<({int statusCode, Uint8List body})> getBytes(String url) async {
    final custom = bytesFetcher;
    if (custom != null) {
      return custom(url);
    }
    final uri = Uri.tryParse(url);
    final scheme = uri?.scheme.toLowerCase() ?? '';
    if (uri == null || (scheme != 'http' && scheme != 'https')) {
      return (statusCode: 0, body: Uint8List(0));
    }
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 10);
    try {
      final req = await client.getUrl(uri);
      req
        ..followRedirects = false
        ..headers.set('Accept', 'application/x-protobuf')
        ..headers.set('X-Aether-Client', 'native')
        ..headers.set('X-Aether-Platform', 'flutter');
      req.cookies.clear();
      final resp = await req.close().timeout(const Duration(seconds: 15));
      final builder = BytesBuilder(copy: false);
      await for (final chunk in resp) {
        builder.add(chunk);
        if (builder.length > mcpAppMaxPbBytes) {
          return (statusCode: 0, body: Uint8List(0));
        }
      }
      return (statusCode: resp.statusCode, body: builder.takeBytes());
    } on Object {
      return (statusCode: 0, body: Uint8List(0));
    } finally {
      client.close(force: true);
    }
  }
}

/// Maximum native `.pb` MCP App payload size (`MCP_APP_MAX_PB_BYTES`, 4 MiB).
const int mcpAppMaxPbBytes = 4 * 1024 * 1024;

/// Pluggable resolver override signature for [McpAppResolver.override].
typedef McpAppResolverOverride = Future<McpAppResolution> Function(
  String embedId,
  String uri,
  String server,
);

/// Resolves `<McpApp>` embeds via the `mcp.readResource` host function when
/// registered, or via `GET /_aether/api/v1/mcp_apps/resolve` (`McpAppHost.kt`
/// `McpAppResolver`).
abstract final class McpAppResolver {
  /// Optional test override replacing both `mcp.readResource` and HTTP
  /// resolution.
  static McpAppResolverOverride? override;

  /// Resolves `(embedId, uri, server)` against [controller], negotiating
  /// [accept] (`'html'`, `'aether'`, or `'aether,html'`).
  static Future<McpAppResolution> resolve({
    required RuntimeController controller,
    required String embedId,
    required String uri,
    required String server,
    String accept = 'html',
  }) async {
    final custom = override;
    if (custom != null) {
      return custom(embedId, uri, server);
    }
    if (controller.isDisposed) {
      return const McpAppResolution.failure('Viewport is disposed.', 'resolve');
    }
    final base = mcpAppScreenBaseUrl(controller);
    final isTrusted = controller.stateStore.isRouteTrusted;
    final acceptJson = jsonEncode(
      accept
          .split(',')
          .map((s) => s.trim())
          .where((s) => s == 'aether' || s == 'html')
          .toList(growable: false),
    );
    if (controller.actionDispatcher.hasHostFunction(
      'mcp.readResource',
      isTrusted: isTrusted,
    )) {
      try {
        final raw = await controller.actionDispatcher.invokeHostFunctionDirect(
          'mcp.readResource',
          instanceId: embedId,
          args: <String, String>{
            'server': server,
            'uri': uri,
            'accept': acceptJson == '[]' ? '["html"]' : acceptJson,
            'embedId': embedId,
          },
          isTrusted: isTrusted,
        );
        if (raw == null || raw.isEmpty) {
          return const McpAppResolution.failure(
            'mcp.readResource returned no content.',
            'resolve',
          );
        }
        if (controller.isDisposed) {
          return const McpAppResolution.failure(
            'Viewport is disposed.',
            'resolve',
          );
        }
        final body = utf8.decode(raw, allowMalformed: true);
        return McpAppCodec.decodeResolutionWithAccept(
          mcpAppValidateResolutionWithAccept(
            body,
            200,
            base,
            fromHostFunction: true,
            accept: accept,
          ),
        );
      } on Object catch (err) {
        return McpAppResolution.failure(
          err.toString().isEmpty ? 'mcp.readResource failed.' : err.toString(),
          'resolve',
        );
      }
    }

    final url = mcpAppResolveRequestUrlWithAccept(base, uri, server, accept);
    if (url.isEmpty) {
      return const McpAppResolution.failure(
        'No resolver is available for this screen.',
        'resolve',
      );
    }
    final res = await McpAppHttp.get(url, controller: controller);
    if (controller.isDisposed) {
      return const McpAppResolution.failure('Viewport is disposed.', 'resolve');
    }
    if (res.statusCode <= 0) {
      return McpAppResolution.failure(
        res.body.isEmpty ? 'MCP App resolver request failed.' : res.body,
        'resolve',
      );
    }
    return McpAppCodec.decodeResolutionWithAccept(
      mcpAppValidateResolutionWithAccept(
        res.body,
        res.statusCode,
        base,
        fromHostFunction: false,
        accept: accept,
      ),
    );
  }
}

/// Single-use handoff from an `auto` (`accept=aether,html`) `AETHER_CONTENT`
/// slot to its sibling `HTML_CONTENT` slot when the resolver answered HTML, so
/// the HTML slot mounts without a second resolution request
/// (`McpAppHost.kt` `McpAppHandoffCache`).
abstract final class McpAppHandoffCache {
  static final Expando<Map<String, (String, McpAppResolution)>> _byController =
      Expando<Map<String, (String, McpAppResolution)>>('mcpAppHandoff');

  /// Stores [resolution] of [uri] for [embedId] on [controller].
  static void put(
    RuntimeController controller,
    String embedId,
    String uri,
    McpAppResolution resolution,
  ) {
    final inner = _byController[controller] ??=
        <String, (String, McpAppResolution)>{};
    inner[embedId] = (uri, resolution);
  }

  /// Removes and returns the stored resolution for [embedId] when it was for
  /// [uri].
  static McpAppResolution? consume(
    RuntimeController controller,
    String embedId,
    String uri,
  ) {
    final entry = _byController[controller]?.remove(embedId);
    if (entry == null) {
      return null;
    }
    return entry.$1 == uri ? entry.$2 : null;
  }
}

/// Test and embedding hooks for `<McpApp>` slots (`McpAppHost.kt` `McpAppHost`).
abstract final class McpAppHost {
  /// Optional factory used by tests or custom embedders to supply an
  /// [McpAppFrame] for each slot instead of the platform WebView.
  static McpAppFrame Function(McpAppController controller)? frameFactory;

  /// Optional test hook invoked when an `<McpApp>` requests `ui/open-link` or
  /// navigates its top frame to an external HTTP(S) URL.
  static void Function(String url)? externalUrlOpener;
}

/// Production [McpAppHostDeps] wiring an `<McpApp>` `UINode` in a
/// [RuntimeController] to the Rust core and a sandboxed [McpAppFrame].
final class ViewportMcpAppDeps implements McpAppHostDeps {
  /// Creates a [ViewportMcpAppDeps].
  ViewportMcpAppDeps({
    required this.controller,
    required this.nodeHandle,
    required this.onFrameHeightChanged,
    required this.onDocumentChanged,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// Arena handle of the `NODE_TYPE_HTML` slot node.
  final int nodeHandle;

  /// Callback invoked when the slot height changes.
  final void Function(double heightDp) onFrameHeightChanged;

  /// Callback invoked when the loaded [McpAppDocument] changes.
  final void Function(McpAppDocument? doc) onDocumentChanged;

  /// Active frame implementation bound to this slot.
  McpAppFrame? frame;

  String _suspenseSource = '';
  bool _suspended = false;
  static final math.Random _random = math.Random.secure();

  UpbNode get _node => UpbNode(nodeHandle);

  String _currentTheme() =>
      controller.stateStore.getString('sys.theme') == 'dark' ? 'dark' : 'light';

  @override
  String? readEmbedId() {
    final vp = controller.viewportPtr;
    if (vp == 0 || controller.isDisposed || !controller.tree.isValid(_node)) {
      return null;
    }
    return _node.hasMcpAppSlot(vp) ? _node.mcpAppSlotEmbedId(vp) : null;
  }

  @override
  String resolveUri(String id) => controller.isDisposed
      ? ''
      : controller.tree.mcpAppUri(id, controller.stateStore.nativePtr);

  @override
  String resolveServer(String id) {
    if (controller.isDisposed || !controller.tree.mcpAppHasEmbeds) {
      return '';
    }
    for (final embed in McpAppCodec.decodeEmbeds(
      controller.tree.mcpAppEmbeds(),
    )) {
      if (embed.id == id) {
        return embed.server;
      }
    }
    return '';
  }

  @override
  void resolve(
    String id,
    String uri,
    String server,
    void Function(McpAppResolution resolution) onDone,
  ) {
    void done(McpAppResolution r) {
      prefersBorder = r.ok && r.prefersBorder;
      onDone(r);
    }

    final handoff = McpAppHandoffCache.consume(controller, id, uri);
    if (handoff != null) {
      scheduleMicrotask(() => done(handoff));
      return;
    }
    unawaited(
      McpAppResolver.resolve(
        controller: controller,
        embedId: id,
        uri: uri,
        server: server,
      ).then(done),
    );
  }

  /// Whether the most recent successful resolution asked for a host-drawn
  /// border (`_meta.ui.prefersBorder`).
  bool prefersBorder = false;

  @override
  void resetSession(String id) {
    if (!controller.isDisposed) {
      controller.tree.mcpAppResetSession(id);
    }
  }

  @override
  McpAppBridgeOutcome handleMessage(String id, String message) =>
      McpAppCodec.decodeBridgeOutcome(
        controller.tree.mcpAppHandleMessage(
          id,
          message,
          _currentTheme(),
          '0.1.0',
        ),
      );

  @override
  String toolResultReply(String id, String callId, String event) =>
      controller.isDisposed
      ? ''
      : controller.tree.mcpAppCompleteToolCall(
          id,
          controller.stateStore.nativePtr,
          callId,
          event,
        );

  @override
  List<String> pollNotifications(String id) => controller.isDisposed
      ? const <String>[]
      : McpAppCodec.decodeNotifications(
          controller.tree.mcpAppPendingNotifications(
            id,
            controller.stateStore.nativePtr,
            _currentTheme(),
          ),
        );

  @override
  void runEmbedActions(String id, String trigger, Map<String, String> event) {
    if (controller.isDisposed) {
      return;
    }
    final eventJson = jsonEncode(event);
    final actions = McpAppCodec.decodeActions(
      controller.tree.mcpAppActions(id, trigger, eventJson),
    );
    for (final action in actions) {
      runAction(action);
    }
  }

  @override
  void runAction(ClientAction action) {
    if (controller.isDisposed) {
      return;
    }
    controller.actionDispatcher.dispatchActionSync(
      action,
      nodeKey: 'mcp_app:${readEmbedId() ?? ""}',
      userGesture: false,
    );
  }

  @override
  void writeSlotState(String id, String status, String? error, String? kind) {
    if (!controller.isDisposed) {
      writeMcpAppSlotState(controller.stateStore, id, status, error, kind);
    }
  }

  @override
  void markSuspense(bool suspended) {
    if (controller.isDisposed) {
      return;
    }
    if (suspended) {
      final suspenseId = controller.nearestSuspenseId(_node);
      if (suspenseId == null) {
        return;
      }
      final id = readEmbedId() ?? '${_node.handle}';
      _suspenseSource = 'mcp:${controller.viewportPtr}:$id';
      _suspended = true;
      controller.suspendSuspense(suspenseId, _suspenseSource);
    } else if (_suspended) {
      _suspended = false;
      if (_suspenseSource.isNotEmpty) {
        controller.settleSuspense(_suspenseSource);
      }
    }
  }

  @override
  bool markErrorBoundary() {
    if (controller.isDisposed) {
      return false;
    }
    final ebId = controller.nearestErrorBoundaryId(_node);
    if (ebId == null) {
      return false;
    }
    controller.markErrorBoundary(ebId, errored: true);
    return true;
  }

  @override
  void openExternalUrl(String url) {
    final opener = McpAppHost.externalUrlOpener;
    if (opener != null) {
      opener(url);
      return;
    }
    if (!controller.isDisposed) {
      unawaited(
        controller.actionDispatcher.dispatchCommand(
          ClientCommand(
            commandType: 2,
            payloadTag: 3,
            payload: NavigateCommandPayload(screenId: url),
            once: false,
          ),
        ),
      );
    }
  }

  @override
  McpAppCancellable scheduleHandshakeTimeout(
    int delayMs,
    void Function() onFire,
  ) => _TimerCancellable(Timer(Duration(milliseconds: delayMs), onFire));

  @override
  String newToken() {
    final bytes = List<int>.generate(16, (_) => _random.nextInt(256));
    final sb = StringBuffer();
    for (final b in bytes) {
      sb.write(b.toRadixString(16).padLeft(2, '0'));
    }
    return sb.toString();
  }

  @override
  void onDocumentLoaded(McpAppDocument doc) {
    onDocumentChanged(doc);
    frame?.load(doc);
  }

  @override
  void onDocumentReplaced(McpAppDocument doc, {required bool teardown}) {
    if (teardown && !controller.isDisposed) {
      final msg = controller.tree.mcpAppResetSession(doc.embedId);
      if (msg.isNotEmpty) {
        frame?.deliver(doc, msg);
      }
    }
  }

  @override
  void deliverToFrame(McpAppDocument doc, String message) {
    frame?.deliver(doc, message);
  }

  @override
  void onHeightChanged(double heightDp) {
    onFrameHeightChanged(heightDp);
  }
}

/// Sandboxed `webview_flutter` [McpAppFrame] implementation used when a
/// platform [WebViewPlatform] is registered and no custom [McpAppHost.frameFactory]
/// or [WebViewAdapter] overrides it.
final class _PlatformWebViewMcpAppFrame implements McpAppFrame {
  _PlatformWebViewMcpAppFrame({
    required this.mcpController,
    required this.webViewController,
  }) {
    unawaited(_configure());
  }

  final McpAppController mcpController;
  final WebViewController webViewController;
  McpAppDocument? _currentDoc;
  bool _destroyed = false;

  Future<void> _configure() async {
    try {
      await webViewController.setJavaScriptMode(JavaScriptMode.unrestricted);
      await webViewController.addJavaScriptChannel(
        mcpAppPortName,
        onMessageReceived: (message) {
          final doc = _currentDoc;
          if (!_destroyed && doc != null) {
            mcpController.onMessage(doc, message.message);
          }
        },
      );
      await webViewController.setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (request) {
            final doc = _currentDoc;
            if (_destroyed || doc == null) {
              return NavigationDecision.prevent;
            }
            if (!request.isMainFrame) {
              return NavigationDecision.navigate;
            }
            final navUrl = request.url;
            if (navUrl == 'about:blank' ||
                navUrl.startsWith('data:') ||
                navUrl == doc.baseUrl) {
              return NavigationDecision.navigate;
            }
            final navOrigin = mcpAppHttpOrigin(navUrl);
            final docOrigin = doc.url.isNotEmpty
                ? mcpAppHttpOrigin(doc.url)
                : null;
            if (navOrigin != null &&
                docOrigin != null &&
                navOrigin == docOrigin) {
              final rotated = mcpController.onInFrameNavigation(doc);
              if (rotated != null) {
                _currentDoc = rotated;
              }
              return NavigationDecision.navigate;
            }
            if (navOrigin != null) {
              mcpController.deps.openExternalUrl(navUrl);
            }
            return NavigationDecision.prevent;
          },
          onPageFinished: (_) async {
            final doc = _currentDoc;
            if (_destroyed || doc == null) {
              return;
            }
            if (doc.url.isNotEmpty) {
              try {
                await webViewController.runJavaScript(
                  mcpAppShimScript(mcpAppPortName, doc.token),
                );
              } on Object {
                // Ignore JS evaluation errors on torn-down pages.
              }
            }
            mcpController.onPageFinished(doc);
          },
          onWebResourceError: (error) {
            final doc = _currentDoc;
            if (_destroyed || doc == null) {
              return;
            }
            if ((error.isForMainFrame ?? true) &&
                error.errorType ==
                    WebResourceErrorType.webContentProcessTerminated) {
              mcpController.onRenderProcessGone(doc);
            }
          },
        ),
      );
    } on Object {
      // Ignore platform setup errors in headless environments.
    }
  }

  static String _injectShimIntoHtml(String html, String shimJs) {
    final tag = '<script>$shimJs</script>';
    final headMatch = RegExp(
      r'<head(\s[^>]*)?>',
      caseSensitive: false,
    ).firstMatch(html);
    if (headMatch != null) {
      return '${html.substring(0, headMatch.end)}$tag${html.substring(headMatch.end)}';
    }
    final htmlMatch = RegExp(
      r'<html(\s[^>]*)?>',
      caseSensitive: false,
    ).firstMatch(html);
    if (htmlMatch != null) {
      return '${html.substring(0, htmlMatch.end)}<head>$tag</head>${html.substring(htmlMatch.end)}';
    }
    return '<!DOCTYPE html><html><head>$tag</head><body>$html</body></html>';
  }

  @override
  void load(McpAppDocument doc) {
    if (_destroyed) {
      return;
    }
    _currentDoc = doc;
    final shim = mcpAppShimScript(mcpAppPortName, doc.token);
    if (doc.html.isNotEmpty) {
      final injected = _injectShimIntoHtml(doc.html, shim);
      unawaited(
        webViewController.loadHtmlString(injected, baseUrl: doc.baseUrl),
      );
    } else if (doc.url.isNotEmpty) {
      final uri = Uri.tryParse(doc.url);
      if (uri != null) {
        unawaited(webViewController.loadRequest(uri));
      }
    }
  }

  @override
  void deliver(McpAppDocument doc, String message) {
    if (_destroyed || _currentDoc != doc) {
      return;
    }
    final script = mcpAppDeliverScript(message);
    if (script != null) {
      unawaited(webViewController.runJavaScript(script));
    }
  }

  @override
  void setHeight(double heightDp) {}

  @override
  void destroy() {
    if (_destroyed) {
      return;
    }
    _destroyed = true;
    _currentDoc = null;
    try {
      unawaited(webViewController.loadHtmlString(''));
    } on Object {
      // Ignore teardown errors.
    }
  }
}

/// Frame used when a host [WebViewAdapter] is configured on [RuntimeController]
/// (without [McpAppHost.frameFactory]) or when no platform WebView is
/// available in headless mode.
final class _AdapterOrUnsupportedMcpAppFrame implements McpAppFrame {
  _AdapterOrUnsupportedMcpAppFrame({
    required this.mcpController,
    required this.hasAdapter,
  });

  final McpAppController mcpController;
  final bool hasAdapter;

  @override
  void load(McpAppDocument doc) {
    if (!hasAdapter) {
      // Without a platform WebView or host adapter, fail with `kind: 'render'`
      // so the slot transitions to `error` and activates the nearest
      // `ERROR_BOUNDARY`, matching Android without WebView support.
      scheduleMicrotask(() {
        mcpController.onUnsupported(doc);
      });
    }
  }

  @override
  void deliver(McpAppDocument doc, String message) {}

  @override
  void setHeight(double heightDp) {}

  @override
  void destroy() {}
}

/// Widget rendered for a `NODE_TYPE_HTML` with `mcpAppSlotMode == McpAppSlotMode.frame`.
final class McpAppHtmlSlot extends StatefulWidget {
  /// Creates an [McpAppHtmlSlot].
  const McpAppHtmlSlot({
    required this.controller,
    required this.handle,
    required this.config,
    required this.isDark,
    super.key,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// Arena handle of the `NODE_TYPE_HTML` node.
  final int handle;

  /// Resolved HTML embed configuration for the node.
  final HtmlEmbedConfig config;

  /// Whether dark mode is active.
  final bool isDark;

  @override
  State<McpAppHtmlSlot> createState() => _McpAppHtmlSlotState();
}

final class _McpAppHtmlSlotState extends State<McpAppHtmlSlot> {
  late ViewportMcpAppDeps _deps;
  late McpAppController _mcpController;
  McpAppFrame? _frame;
  WebViewController? _platformWebViewController;
  McpAppDocument? _loadedDoc;
  double _heightDp = mcpAppDefaultHeight;
  bool _wasBoundaryErrored = false;

  @override
  void initState() {
    super.initState();
    _initController();
  }

  void _initController() {
    _deps = ViewportMcpAppDeps(
      controller: widget.controller,
      nodeHandle: widget.handle,
      onFrameHeightChanged: (h) {
        if (mounted && _heightDp != h) {
          setState(() {
            _heightDp = h;
          });
        }
      },
      onDocumentChanged: (doc) {
        if (mounted && _loadedDoc != doc) {
          setState(() {
            _loadedDoc = doc;
          });
        } else {
          _loadedDoc = doc;
        }
      },
    );
    _mcpController = McpAppController(_deps);
    final factory = McpAppHost.frameFactory;
    if (factory != null) {
      _frame = factory(_mcpController);
    } else if (widget.controller.webViewAdapter != null) {
      _frame = _AdapterOrUnsupportedMcpAppFrame(
        mcpController: _mcpController,
        hasAdapter: true,
      );
    } else if (hasPlatformWebViewSupport) {
      try {
        final wvc = WebViewController();
        _platformWebViewController = wvc;
        _frame = _PlatformWebViewMcpAppFrame(
          mcpController: _mcpController,
          webViewController: wvc,
        );
      } on Object {
        _frame = _AdapterOrUnsupportedMcpAppFrame(
          mcpController: _mcpController,
          hasAdapter: false,
        );
      }
    } else {
      _frame = _AdapterOrUnsupportedMcpAppFrame(
        mcpController: _mcpController,
        hasAdapter: false,
      );
    }
    _deps.frame = _frame;
    final ebId = widget.controller.nearestErrorBoundaryId(
      UpbNode(widget.handle),
    );
    _wasBoundaryErrored =
        ebId != null && widget.controller.isErroredBoundary(ebId);
    widget.controller.stateStore.addKeyListener(_onStateKeyChanged);
    _mcpController.sync();
  }

  void _onStateKeyChanged(String key, String? value) {
    if (!mounted || widget.controller.isDisposed) {
      return;
    }
    if (key == 'sys.error_boundaries') {
      final ebId = widget.controller.nearestErrorBoundaryId(
        UpbNode(widget.handle),
      );
      final nowErrored =
          ebId != null && widget.controller.isErroredBoundary(ebId);
      final cleared = _wasBoundaryErrored && !nowErrored;
      _wasBoundaryErrored = nowErrored;
      if (cleared) {
        _mcpController.retryAfterErrorBoundaryReset();
      }
      return;
    }
    if (key.startsWith(mcpAppsStatePrefix)) {
      if (key == '$mcpAppsStatePrefix${widget.config.mcpAppEmbedId}.status') {
        setState(() {});
      }
      return;
    }
    _mcpController.sync();
  }

  @override
  void didUpdateWidget(covariant McpAppHtmlSlot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller) ||
        oldWidget.handle != widget.handle) {
      oldWidget.controller.stateStore.removeKeyListener(_onStateKeyChanged);
      _mcpController.dispose();
      _frame?.destroy();
      _platformWebViewController = null;
      _loadedDoc = null;
      _heightDp = mcpAppDefaultHeight;
      _initController();
    } else {
      _mcpController.sync();
    }
  }

  @override
  void dispose() {
    widget.controller.stateStore.removeKeyListener(_onStateKeyChanged);
    _mcpController.dispose();
    _frame?.destroy();
    _frame = null;
    _platformWebViewController = null;
    super.dispose();
  }

  double _resolveExplicitHeight() {
    final vp = widget.controller.viewportPtr;
    final node = UpbNode(widget.handle);
    if (vp != 0 && widget.controller.tree.isValid(node)) {
      if (node.hasLayoutStyleHeightDp(vp)) {
        final h = node.layoutStyleHeightDp(vp);
        if (h.isFinite && h > 0) {
          return h;
        }
      }
    }
    return _heightDp;
  }

  @override
  Widget build(BuildContext context) => wrapMcpAppPrefersBorder(
    controller: widget.controller,
    handle: widget.handle,
    prefersBorder: _loadedDoc != null && _deps.prefersBorder,
    child: _buildContent(context),
  );

  Widget _buildContent(BuildContext context) {
    final effectiveHeight = _resolveExplicitHeight();
    final adapter = widget.controller.webViewAdapter;
    final doc = _loadedDoc;
    if (adapter != null) {
      final resolvedConfig = doc == null
          ? widget.config
          : HtmlEmbedConfig(
              nodeId: widget.config.nodeId,
              htmlSource: doc.html.isNotEmpty
                  ? doc.html
                  : widget.config.htmlSource,
              url: doc.url.isNotEmpty ? doc.url : widget.config.url,
              sandbox: widget.config.sandbox,
              embedParams: widget.config.embedParams,
              embedParamsScript: widget.config.embedParamsScript,
              scaleToFit: widget.config.scaleToFit,
              mcpAppSlotMode: widget.config.mcpAppSlotMode,
              mcpAppEmbedId: doc.embedId,
            );
      return SizedBox(
        height: effectiveHeight,
        width: double.infinity,
        child: adapter(context, resolvedConfig),
      );
    }

    final wvc = _platformWebViewController;
    if (wvc != null) {
      return SizedBox(
        height: effectiveHeight,
        width: double.infinity,
        child: WebViewWidget(controller: wvc),
      );
    }

    final status =
        widget.controller.stateStore.getString(
          '$mcpAppsStatePrefix${widget.config.mcpAppEmbedId}.status',
        ) ??
        'loading';
    return SizedBox(
      height: effectiveHeight,
      width: double.infinity,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: widget.isDark
              ? const Color(0xFF0F172A)
              : const Color(0xFFF8FAFC),
          borderRadius: const BorderRadius.all(Radius.circular(8)),
        ),
        child: Center(
          child: Text(
            'MCP App (${widget.config.mcpAppEmbedId}: $status)',
            style: TextStyle(
              fontFamily: 'AetherRoboto',
              fontSize: 12,
              color: widget.isDark
                  ? const Color(0xFF94A3B8)
                  : const Color(0xFF475569),
            ),
          ),
        ),
      ),
    );
  }
}

/// Whether [handle] in [controller] already declares an explicit CSS/layout
/// border, so a `prefersBorder` app does not get a second one.
bool mcpAppNodeHasExplicitBorder(RuntimeController controller, int handle) {
  final vp = controller.viewportPtr;
  final node = UpbNode(handle);
  if (vp == 0 || controller.isDisposed || !controller.tree.isValid(node)) {
    return false;
  }
  return (controller.tree.renderFlags(node) &
          (RenderFlags.styleMaskBorder | RenderFlags.styleMaskBorderSides)) !=
      0;
}

/// The host-drawn `1` dp border color for a `prefersBorder` `<McpApp>`.
const Color mcpAppPrefersBorderColor = Color(0x47808080);

/// Wraps [child] in the host-drawn `prefersBorder` border
/// (`_meta.ui.prefersBorder`) unless the slot node at [handle] declares its
/// own border.
Widget wrapMcpAppPrefersBorder({
  required RuntimeController controller,
  required int handle,
  required bool prefersBorder,
  required Widget child,
}) {
  if (!prefersBorder || mcpAppNodeHasExplicitBorder(controller, handle)) {
    return child;
  }
  return DecoratedBox(
    position: DecorationPosition.foreground,
    decoration: BoxDecoration(
      border: Border.all(color: mcpAppPrefersBorderColor),
    ),
    child: child,
  );
}

/// Opens [url] (validated by the core as `ui/open-link`) outside the app.
void openMcpAppExternalUrl(RuntimeController controller, String url) {
  final opener = McpAppHost.externalUrlOpener;
  if (opener != null) {
    opener(url);
    return;
  }
  if (!controller.isDisposed) {
    unawaited(
      controller.actionDispatcher.dispatchCommand(
        ClientCommand(
          commandType: 2,
          payloadTag: 3,
          payload: NavigateCommandPayload(screenId: url),
          once: false,
        ),
      ),
    );
  }
}

/// Fetches the out-of-line native assets (`style_table` / `tokens`) a native
/// `.pb` guest screen [layoutBytes] references, relative to [baseUri], into
/// [nativeAssetScope] (`LazyViewHttp` does the same for `LAZY_VIEW`).
Future<void> fetchMcpAppNativeAssets({
  required Uint8List layoutBytes,
  required Uri? baseUri,
  required int nativeAssetScope,
}) async {
  if (layoutBytes.isEmpty || baseUri == null) {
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
  final count = cursor.readInt32().clamp(0, 16);
  for (var i = 0; i < count; i++) {
    final kind = cursor.readString();
    final hash = cursor.readString();
    final path = cursor.readString();
    if (kind.isEmpty || hash.isEmpty || path.isEmpty) {
      continue;
    }
    final res = await McpAppHttp.getBytes(baseUri.resolve(path).toString());
    if (res.statusCode != 200 || res.body.isEmpty) {
      continue;
    }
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
}

/// [TransportDelegate] of a native `.pb` `<McpApp>` guest: every request is
/// re-checked against the guest's `connectDomains`, sent without cookies,
/// credentials, redirects, the host's auth manager, offline queue, or
/// response cache, and can never navigate the host.
final class McpAppGuestTransport implements TransportDelegate {
  /// Creates a transport for the guest whose [stateStore] holds its policy,
  /// resolving relative URLs against [baseUri].
  McpAppGuestTransport({required this.stateStore, required this.baseUri});

  /// The guest store (`connectDomains` policy and response target).
  final StateStore stateStore;

  /// The origin relative URLs resolve against (the `.pb` URL's origin, else
  /// the host screen's), or `null` when only absolute URLs are allowed.
  final Uri? baseUri;

  /// Optional hermetic test override for guest HTTP requests.
  static Future<({int statusCode, String? contentType, Uint8List body})>
  Function(String method, Uri uri, Uint8List body)?
  fetcher;

  static const Duration _timeout = Duration(seconds: 15);

  Uri? _resolve(String url) {
    final trimmed = url.trim();
    final parsed = Uri.tryParse(trimmed);
    if (parsed == null) {
      return null;
    }
    final target = parsed.hasScheme ? parsed : baseUri?.resolve(trimmed);
    if (target == null) {
      return null;
    }
    final scheme = target.scheme.toLowerCase();
    if (scheme != 'http' && scheme != 'https') {
      return null;
    }
    return stateStore.mcpAppIsConnectAllowed(target.toString()) ? target : null;
  }

  Future<({int statusCode, String? contentType, Uint8List body})> _send(
    String method,
    Uri uri,
    Uint8List body, {
    String contentType = '',
    String accept = '',
  }) async {
    final custom = fetcher;
    if (custom != null) {
      return custom(method, uri, body);
    }
    final client = HttpClient()..connectionTimeout = _timeout;
    try {
      final req = await client.openUrl(method, uri).timeout(_timeout);
      req
        ..followRedirects = false
        ..persistentConnection = false;
      req.cookies.clear();
      req.headers.set('X-Aether-Platform', 'flutter');
      if (contentType.isNotEmpty) {
        req.headers.set(HttpHeaders.contentTypeHeader, contentType);
      }
      if (accept.isNotEmpty) {
        req.headers.set(HttpHeaders.acceptHeader, accept);
      }
      if (method != 'GET' && method != 'HEAD' && body.isNotEmpty) {
        req
          ..contentLength = body.length
          ..add(body);
      }
      final resp = await req.close().timeout(_timeout);
      final builder = BytesBuilder(copy: false);
      await for (final chunk in resp) {
        builder.add(chunk);
      }
      return (
        statusCode: resp.statusCode,
        contentType: resp.headers.value(HttpHeaders.contentTypeHeader),
        body: builder.takeBytes(),
      );
    } finally {
      client.close(force: true);
    }
  }

  @override
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  }) async {
    final target = _resolve(resolvedUrl);
    if (target == null || stateStore.isDisposed) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessage('unknown'),
      );
    }
    final sb = StringBuffer();
    for (final entry in evaluatedParams.entries) {
      if (entry.key.isEmpty) {
        continue;
      }
      sb
        ..write(entry.key)
        ..write('\u0000')
        ..write(entry.value)
        ..write('\u0000');
    }
    final prep = withUtf8Bytes(
      target.toString(),
      (actPtr, actLen) => withUtf8Bytes(
        payload.rollbackId,
        (rbPtr, rbLen) => withUtf8Bytes(
          sb.toString(),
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
    if (prep == null || prep.isEmpty) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessage('unknown'),
      );
    }
    final cursor = UpbBinaryCursor(prep);
    final reqContentType = cursor.readString();
    final reqAccept = cursor.readString();
    final reqBody = cursor.readBytes();
    final isRaw = payload.responseMode == 2;
    final method = switch (payload.method) {
      1 => 'GET',
      2 => 'POST',
      3 => 'PUT',
      4 => 'PATCH',
      5 => 'DELETE',
      6 => 'HEAD',
      _ => isRaw ? 'GET' : 'POST',
    };
    final ({int statusCode, String? contentType, Uint8List body}) resp;
    try {
      resp = await _send(
        method,
        target,
        reqBody,
        contentType: reqContentType,
        accept: reqAccept,
      );
    } on Object catch (err) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessageFor(err),
      );
    }
    if (stateStore.isDisposed) {
      return ServerActionOutcome.failure(
        httpStatus: 0,
        errorMessage: aetherNetworkErrorMessage('unknown'),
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
      final text = utf8.decode(resp.body, allowMalformed: true);
      for (final key in <String>{
        payload.targetStateKey,
        payload.targetBinding,
      }) {
        final gated = key.isEmpty
            ? null
            : StateWriteGate.gatedKey(
                key: key,
                isTrusted: isTrusted,
                source: StateWriteSource.serverAction,
              );
        if (gated == null) {
          continue;
        }
        if (payload.responseAsText) {
          stateStore.setString(gated, text);
          continue;
        }
        try {
          stateStore.setJson(gated, jsonDecode(text));
        } on FormatException {
          stateStore.setString(gated, text);
        }
      }
      return ServerActionOutcome.success(httpStatus: status);
    }
    if (resp.body.isNotEmpty &&
        !stateStore.applyServerActionResponse(
          contentType: resp.contentType,
          body: resp.body,
          targetStateKey: payload.targetStateKey,
          targetBinding: payload.targetBinding,
          isTrusted: isTrusted,
        )) {
      return ServerActionOutcome.failure(
        httpStatus: status,
        errorMessage: aetherUndecodableBodyMessage,
      );
    }
    return ServerActionOutcome.success(httpStatus: status);
  }

  @override
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  }) async {
    final resourceId = payload.resourceId.isNotEmpty
        ? payload.resourceId
        : payload.targetBinding;
    if (stateStore.isDisposed || resourceId.isEmpty) {
      return false;
    }
    stateStore.registerResource(id: resourceId);
    final target = _resolve(resolvedUrl);
    if (target == null) {
      stateStore.setResourceError(
        resourceId,
        aetherNetworkErrorMessage('unknown'),
      );
      return false;
    }
    try {
      final resp = await _send(
        'GET',
        target,
        Uint8List(0),
        accept: 'application/x-protobuf, application/json;q=0.9',
      );
      if (stateStore.isDisposed) {
        return false;
      }
      if (resp.statusCode < 200 || resp.statusCode >= 300) {
        stateStore.setResourceError(
          resourceId,
          aetherHttpErrorMessage(resp.statusCode),
        );
        return false;
      }
      final rc = stateStore.applyResourceResponseRaw(
        id: resourceId,
        contentType: resp.contentType,
        body: resp.body,
        isTrusted: isTrusted,
      );
      if (rc < 0) {
        stateStore.setResourceError(resourceId, aetherUndecodableBodyMessage);
        return false;
      }
      return true;
    } on Object catch (err) {
      if (!stateStore.isDisposed) {
        stateStore.setResourceError(
          resourceId,
          aetherNetworkErrorMessageFor(err),
        );
      }
      return false;
    }
  }

  @override
  Future<void> invalidateResources(
    String tagPattern, {
    required bool isTrusted,
  }) async {}

  @override
  Future<bool> navigateRemote(
    String destination, {
    required bool replace,
    required int transition,
  }) async => false;
}

/// Widget rendered for a `LAZY_VIEW` whose `mcp_app_slot` resolves to
/// [McpAppSlotMode.frame]: a native Aether `.pb` `<McpApp>` embed
/// (`McpAppHost.kt` `McpAppAetherSlot`, `STATE_SEMANTICS.md` §26).
///
/// The guest screen runs in its own [RuntimeController]
/// ([RuntimeController.createMcpAppGuestController]) with an isolated store,
/// Boa realm, and dispatcher. It receives `mcp.input`, `mcp.result`,
/// `mcp.hostContext`, and `mcp.active` from the host, talks to the host only
/// through the SEP-1865 bridge (`Aether.mcpApp.*`), and its agent tools never
/// reach the host's `AgentTools`.
final class McpAppAetherSlot extends StatefulWidget {
  /// Creates an [McpAppAetherSlot].
  const McpAppAetherSlot({
    required this.controller,
    required this.handle,
    required this.textDirection,
    required this.isDark,
    this.isHighContrast = false,
    this.debugOnBuild,
    super.key,
  });

  /// Owning host viewport runtime controller.
  final RuntimeController controller;

  /// Arena handle of the `LAZY_VIEW` slot node.
  final int handle;

  /// Text direction inherited from the host.
  final TextDirection textDirection;

  /// Whether the host renders in dark mode.
  final bool isDark;

  /// Whether the host renders in high contrast.
  final bool isHighContrast;

  /// Optional rebuild instrumentation callback.
  final void Function(int handle)? debugOnBuild;

  /// The mounted guest controller of each embed ID, for tests.
  @visibleForTesting
  static final Map<String, RuntimeController> debugGuests =
      <String, RuntimeController>{};

  @override
  State<McpAppAetherSlot> createState() => _McpAppAetherSlotState();
}

final class _McpAppAetherSlotState extends State<McpAppAetherSlot> {
  static int _guestSeq = 0;
  static int _requestSeq = 0;

  RuntimeController? _guest;
  Listenable? _guestLayoutListenable;
  String? _activeUri;
  String _embedId = '';
  int _gen = 0;
  bool _settledOnce = false;
  bool _suspended = false;
  bool _prefersBorder = false;
  bool _wasBoundaryErrored = false;
  bool _drainScheduled = false;
  double? _explicitHeight;

  RuntimeController get _host => widget.controller;

  String get _suspenseSource => 'mcp_pb:${_host.viewportPtr}:$_embedId';

  String _currentTheme() =>
      _host.stateStore.getString('sys.theme') == 'dark' ? 'dark' : 'light';

  @override
  void initState() {
    super.initState();
    _attach();
  }

  void _attach() {
    _host.stateStore.addKeyListener(_onHostKeyChanged);
    final ebId = _host.nearestErrorBoundaryId(UpbNode(widget.handle));
    _wasBoundaryErrored = ebId != null && _host.isErroredBoundary(ebId);
    _sync();
  }

  void _detach(RuntimeController host) {
    host.stateStore.removeKeyListener(_onHostKeyChanged);
    _gen++;
    final guest = _guest;
    _guest = null;
    if (guest != null) {
      _teardownGuest(guest, host);
    } else if (!host.isDisposed && _embedId.isNotEmpty) {
      host.tree.mcpAppResetSession(_embedId);
    }
    _markSuspense(host, pending: false);
    _activeUri = null;
    _settledOnce = false;
    _explicitHeight = null;
    _prefersBorder = false;
  }

  @override
  void didUpdateWidget(covariant McpAppAetherSlot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller) ||
        oldWidget.handle != widget.handle) {
      _detach(oldWidget.controller);
      _attach();
    } else {
      _sync();
    }
  }

  @override
  void dispose() {
    _detach(_host);
    super.dispose();
  }

  String _readEmbedId() {
    final vp = _host.viewportPtr;
    final node = UpbNode(widget.handle);
    if (vp == 0 || _host.isDisposed || !_host.tree.isValid(node)) {
      return '';
    }
    final id = node.hasMcpAppSlot(vp) ? node.mcpAppSlotEmbedId(vp).trim() : '';
    return isValidMcpAppEmbedId(id) ? id : '';
  }

  void _onHostKeyChanged(String key, String? value) {
    if (!mounted || _host.isDisposed) {
      return;
    }
    if (key == 'sys.error_boundaries') {
      final ebId = _host.nearestErrorBoundaryId(UpbNode(widget.handle));
      final nowErrored = ebId != null && _host.isErroredBoundary(ebId);
      final cleared = _wasBoundaryErrored && !nowErrored;
      _wasBoundaryErrored = nowErrored;
      if (cleared && _guest == null) {
        _activeUri = null;
        _sync();
      }
      return;
    }
    if (key.startsWith(mcpAppsStatePrefix) || key.startsWith('sys.suspense')) {
      return;
    }
    _sync();
  }

  void _sync() {
    if (!mounted || _host.isDisposed) {
      return;
    }
    final id = _readEmbedId();
    if (id != _embedId) {
      if (_embedId.isNotEmpty) {
        _gen++;
        final guest = _guest;
        _guest = null;
        if (guest != null) {
          _teardownGuest(guest, _host);
        }
        _markSuspense(_host, pending: false);
      }
      _embedId = id;
      _activeUri = null;
    }
    if (id.isEmpty) {
      return;
    }
    final uri = _host.tree.mcpAppUri(id, _host.stateStore.nativePtr);
    if (uri != _activeUri) {
      _startResolve(uri);
      return;
    }
    final guest = _guest;
    if (guest != null && !guest.isDisposed) {
      _host.tree.mcpAppSyncGuestStore(
        id: id,
        parentStorePtr: _host.stateStore.nativePtr,
        guestStorePtr: guest.stateStore.nativePtr,
        theme: _currentTheme(),
      );
    }
  }

  void _markSuspense(RuntimeController host, {required bool pending}) {
    if (host.isDisposed) {
      _suspended = false;
      return;
    }
    if (pending) {
      final suspenseId = host.nearestSuspenseId(UpbNode(widget.handle));
      if (suspenseId == null) {
        return;
      }
      _suspended = true;
      host.suspendSuspense(suspenseId, _suspenseSource);
    } else if (_suspended) {
      _suspended = false;
      host.settleSuspense(_suspenseSource);
    }
  }

  void _runHostLifecycle(String trigger, Map<String, String> event) {
    if (_host.isDisposed || _embedId.isEmpty) {
      return;
    }
    final actions = McpAppCodec.decodeActions(
      _host.tree.mcpAppActions(_embedId, trigger, jsonEncode(event)),
    );
    for (final action in actions) {
      _host.actionDispatcher.dispatchActionSync(
        action,
        nodeKey: 'mcp_app:$_embedId',
      );
    }
  }

  void _startResolve(String uri) {
    final gen = ++_gen;
    final id = _embedId;
    _activeUri = uri;
    _explicitHeight = null;
    final outgoing = _guest;
    _guest = null;
    if (outgoing != null) {
      _teardownGuest(outgoing, _host);
    }
    _host.tree.mcpAppResetSession(id);
    if (!uri.startsWith('ui://')) {
      _fail(
        gen,
        uri.isEmpty
            ? 'The embed has no resource URI.'
            : 'Not a ui:// resource URI: $uri',
        'resolve',
      );
      return;
    }
    writeMcpAppSlotState(
      _host.stateStore,
      id,
      'loading',
      null,
      null,
      format: 'aether',
    );
    if (!_settledOnce) {
      _markSuspense(_host, pending: true);
    }
    if (mounted) {
      setState(() {});
    }
    unawaited(_load(gen, id, uri));
  }

  Future<void> _load(int gen, String id, String uri) async {
    final host = _host;
    var server = '';
    for (final embed in McpAppCodec.decodeEmbeds(host.tree.mcpAppEmbeds())) {
      if (embed.id == id) {
        server = embed.server;
      }
    }
    final accept = host.tree.mcpAppAccept(id);
    final res =
        McpAppHandoffCache.consume(host, id, uri) ??
        await McpAppResolver.resolve(
          controller: host,
          embedId: id,
          uri: uri,
          server: server,
          accept: accept,
        );
    if (!mounted || host.isDisposed || gen != _gen) {
      return;
    }
    if (!res.ok) {
      _fail(
        gen,
        res.error.isEmpty ? 'The embed could not be resolved.' : res.error,
        res.kind.isEmpty ? 'resolve' : res.kind,
      );
      return;
    }
    if (res.format == 'html') {
      // `auto` negotiated HTML: hand the validated resolution to the sibling
      // `HTML_CONTENT` slot so it mounts without a second request.
      McpAppHandoffCache.put(host, id, uri, res);
      _markSuspense(host, pending: false);
      writeMcpAppSlotState(host.stateStore, id, 'loading', null, null);
      return;
    }

    final hostBase = Uri.tryParse(mcpAppScreenBaseUrl(host));
    final pbOrigin = res.url.isNotEmpty ? mcpAppHttpOrigin(res.url) : null;
    final baseUri = pbOrigin != null
        ? Uri.tryParse(pbOrigin)
        : (hostBase != null && hostBase.hasAuthority ? hostBase : null);
    var bytes = res.pbBytes ?? Uint8List(0);
    if (bytes.isEmpty && res.url.isNotEmpty) {
      final fetched = await McpAppHttp.getBytes(res.url);
      if (fetched.statusCode >= 200 && fetched.statusCode < 300) {
        bytes = fetched.body;
      }
    }
    if (!mounted || host.isDisposed || gen != _gen) {
      return;
    }
    if (bytes.isEmpty) {
      _fail(gen, 'Failed to load the MCP App layout.', 'resolve');
      return;
    }
    await fetchMcpAppNativeAssets(
      layoutBytes: bytes,
      baseUri: baseUri,
      nativeAssetScope: host.nativeAssetScope,
    );
    if (!mounted || host.isDisposed || gen != _gen) {
      return;
    }
    _mount(gen, id, res, bytes, baseUri);
  }

  void _mount(
    int gen,
    String id,
    McpAppResolution res,
    Uint8List bytes,
    Uri? baseUri,
  ) {
    final host = _host;
    final guestNs = 'mcp_app:$id:${++_guestSeq}';
    final RuntimeController guest;
    try {
      guest = host.createMcpAppGuestController(
        trusted: res.trusted,
        guestNamespace: guestNs,
      );
    } on Object {
      _fail(gen, 'The MCP App layout could not be rendered.', 'render');
      return;
    }
    final dispatcher = guest.actionDispatcher
      ..transportDelegate = McpAppGuestTransport(
        stateStore: guest.stateStore,
        baseUri: baseUri,
      );
    dispatcher.onAfterGuestScript = () {
      _scheduleDrain(gen, guest);
    };
    dispatcher.onGuestCallTool = (toolName, argsJson) {
      Object? args;
      try {
        args = jsonDecode(argsJson);
      } on FormatException {
        args = null;
      }
      unawaited(
        _processGuestMessage(
          gen,
          guest,
          '',
          jsonEncode(<String, Object?>{
            'jsonrpc': '2.0',
            'id': 'host_fn_${++_requestSeq}',
            'method': 'tools/call',
            'params': <String, Object?>{
              'name': toolName,
              'arguments': args is Map ? args : <String, Object?>{},
            },
          }),
        ),
      );
    };
    dispatcher.onGuestOpenLink = (url) {
      unawaited(
        _processGuestMessage(
          gen,
          guest,
          '',
          jsonEncode(<String, Object?>{
            'jsonrpc': '2.0',
            'id': 'open_link_${++_requestSeq}',
            'method': 'ui/open-link',
            'params': <String, Object?>{'url': url},
          }),
        ),
      );
    };
    if (baseUri != null) {
      dispatcher.currentOrigin = baseUri.origin;
    }

    var published = false;
    try {
      final theme = _currentTheme();
      final guestStore = guest.stateStore;
      guestStore.beginBatch();
      try {
        guestStore
          ..setString('sys.platform', 'flutter')
          ..setString('sys.theme', theme)
          ..setString('sys.is_dark', theme == 'dark' ? 'true' : 'false');
        for (final key in const <String>[
          'sys.locale',
          'sys.deviceLocale',
          'sys.dir',
        ]) {
          final v = host.stateStore.getString(key) ?? '';
          if (v.isNotEmpty) {
            guestStore.setString(key, v);
          }
        }
      } finally {
        guestStore.commitBatch();
      }
      host.tree.mcpAppInitGuestStore(
        id: id,
        parentStorePtr: host.stateStore.nativePtr,
        guestStorePtr: guestStore.nativePtr,
        guestNamespace: guestNs,
        theme: theme,
        trusted: res.trusted,
        connectDomains: res.connectDomains,
      );
      guest.loadLayoutBytes(bytes, routePath: '/');
      if (gen != _gen || !mounted || host.isDisposed) {
        return;
      }
      if (!guest.tree.root.isValid) {
        throw const FormatException('Invalid MCP App .pb screen');
      }
      guest.inheritTextFrom(host, widget.handle);
      guest.addListener(_onGuestChanged);
      final listenable = guest.listenableForLayout(
        aetherSubtreeWrapperHandle(guest.tree.root.handle),
      )..addListener(_onGuestChanged);
      _guestLayoutListenable = listenable;
      _guest = guest;
      McpAppAetherSlot.debugGuests[id] = guest;
      _prefersBorder = res.prefersBorder;
      published = true;
    } on Object {
      published = false;
    } finally {
      if (!published) {
        dispatcher
          ..onAfterGuestScript = null
          ..onGuestCallTool = null
          ..onGuestOpenLink = null;
        guest.dispose();
      }
    }
    if (!published) {
      if (gen == _gen && mounted && !host.isDisposed) {
        _fail(gen, 'The MCP App layout could not be rendered.', 'render');
      }
      return;
    }

    final ebId = host.nearestErrorBoundaryId(UpbNode(widget.handle));
    if (ebId != null) {
      host.markErrorBoundary(ebId, errored: false);
    }
    writeMcpAppSlotState(
      host.stateStore,
      id,
      'ready',
      null,
      null,
      format: 'aether',
    );
    _settledOnce = true;
    _markSuspense(host, pending: false);
    _runHostLifecycle('onLoad', <String, String>{
      'format': 'aether',
      'embedId': id,
    });
    _scheduleDrain(gen, guest);
    host.markNodeLayoutDirty(widget.handle);
    if (mounted) {
      setState(() {});
    }
  }

  void _onGuestChanged() {
    if (!mounted || _host.isDisposed) {
      return;
    }
    _host.markNodeLayoutDirty(widget.handle);
  }

  void _fail(int gen, String message, String kind) {
    if (gen != _gen || _host.isDisposed) {
      return;
    }
    _gen++;
    final id = _embedId;
    final guest = _guest;
    _guest = null;
    _explicitHeight = null;
    if (guest != null) {
      _teardownGuest(guest, _host);
    }
    _host.tree.mcpAppResetSession(id);
    writeMcpAppSlotState(
      _host.stateStore,
      id,
      'error',
      message,
      kind,
      format: 'aether',
    );
    _settledOnce = true;
    _markSuspense(_host, pending: false);
    _runHostLifecycle('onError', <String, String>{
      'error': message,
      'message': message,
      'kind': kind,
      'embedId': id,
    });
    final ebId = _host.nearestErrorBoundaryId(UpbNode(widget.handle));
    if (ebId != null) {
      _host.markErrorBoundary(ebId, errored: true);
      _wasBoundaryErrored = true;
    }
    if (mounted) {
      setState(() {});
    }
  }

  /// Drains the guest outbox in a microtask, so requests queued while a
  /// script or a layout load is running are handled once it returns.
  void _scheduleDrain(int gen, RuntimeController guest) {
    if (_drainScheduled) {
      return;
    }
    _drainScheduled = true;
    scheduleMicrotask(() {
      _drainScheduled = false;
      unawaited(_drainOutbox(gen, guest));
    });
  }

  Future<void> _drainOutbox(int gen, RuntimeController guest) async {
    for (var pass = 0; pass < 8; pass++) {
      if (gen != _gen || guest.isDisposed || _host.isDisposed) {
        return;
      }
      final batch = McpAppCodec.decodeGuestRequests(
        guest.stateStore.mcpAppDrainGuestRequests(),
      );
      if (batch.isEmpty) {
        return;
      }
      for (final req in batch) {
        await _processGuestMessage(gen, guest, req.callbackId, req.message);
      }
    }
  }

  Future<void> _processGuestMessage(
    int gen,
    RuntimeController guest,
    String callbackId,
    String message, {
    bool teardown = false,
  }) async {
    final host = _host;
    if (host.isDisposed || _embedId.isEmpty) {
      return;
    }
    if (!teardown && (gen != _gen || guest.isDisposed)) {
      return;
    }
    final id = _embedId;
    final outcome = McpAppCodec.decodeBridgeOutcome(
      host.tree.mcpAppHandleMessage(id, message, _currentTheme(), '0.1.0'),
    );
    for (final action in outcome.actions) {
      if (host.isDisposed || (!teardown && gen != _gen)) {
        return;
      }
      host.actionDispatcher.dispatchActionSync(action, nodeKey: 'mcp_app:$id');
    }
    if (teardown) {
      return;
    }
    final height = outcome.height;
    if (height != null && mounted && height != _explicitHeight) {
      setState(() => _explicitHeight = height.clamp(0.0, mcpAppMaxHeight));
      host.markNodeLayoutDirty(widget.handle);
    }
    if (outcome.openUrl.isNotEmpty) {
      openMcpAppExternalUrl(host, outcome.openUrl);
    }
    final reply = outcome.toolCallId.isNotEmpty
        ? host.tree.mcpAppCompleteToolCall(
            id,
            host.stateStore.nativePtr,
            outcome.toolCallId,
            outcome.event,
          )
        : outcome.reply;
    if (callbackId.isNotEmpty &&
        reply.isNotEmpty &&
        gen == _gen &&
        !guest.isDisposed) {
      await guest.actionDispatcher.resolveGuestReply(callbackId, reply);
    }
  }

  /// Runs the guest's `Aether.mcpApp.onTeardown` callbacks (`mcp.active`
  /// becomes `false`), forwards any final outbox notifications to the host,
  /// then disposes the guest (which also leaves its lifecycle scopes).
  void _teardownGuest(RuntimeController guest, RuntimeController host) {
    McpAppAetherSlot.debugGuests.removeWhere((_, g) => identical(g, guest));
    _guestLayoutListenable?.removeListener(_onGuestChanged);
    _guestLayoutListenable = null;
    guest.removeListener(_onGuestChanged);
    final dispatcher = guest.actionDispatcher
      ..onAfterGuestScript = null
      ..onGuestCallTool = null
      ..onGuestOpenLink = null;
    if (!guest.isDisposed) {
      dispatcher.invokeGuestTeardown();
      if (!host.isDisposed && _embedId.isNotEmpty) {
        final finalRequests = McpAppCodec.decodeGuestRequests(
          guest.stateStore.mcpAppDrainGuestRequests(),
        );
        for (final req in finalRequests) {
          unawaited(
            _processGuestMessage(_gen, guest, '', req.message, teardown: true),
          );
        }
      }
      guest.dispose();
    }
    if (!host.isDisposed && _embedId.isNotEmpty) {
      host.tree.mcpAppResetSession(_embedId);
    }
  }

  @override
  Widget build(BuildContext context) {
    widget.debugOnBuild?.call(widget.handle);
    final host = _host;
    final vp = host.viewportPtr;
    final node = UpbNode(widget.handle);
    if (vp == 0 || host.isDisposed || !host.tree.isValid(node)) {
      return const SizedBox.shrink();
    }
    final guest = _guest;
    final guestRoot = guest == null || guest.isDisposed
        ? null
        : guest.tree.root;
    if (guest == null || guestRoot == null || !guestRoot.isValid) {
      return SizedBox(width: double.infinity, height: _explicitHeight ?? 0);
    }
    final mq = MediaQuery.maybeOf(context);
    guest
      ..updateEnvironment(
        viewportWidth: mq?.size.width ?? 0,
        viewportHeight: mq?.size.height ?? 0,
        fontScale: mq?.textScaler.scale(1) ?? 1,
        isDark: widget.isDark,
        isHighContrast: widget.isHighContrast,
        reduceMotion: mq?.disableAnimations ?? false,
        textDirection: widget.textDirection,
        fromBuild: true,
      )
      ..inheritTextFrom(host, widget.handle);
    final wrapperHandle = aetherSubtreeWrapperHandle(guestRoot.handle);
    var content =
        queryAetherLayoutChildren(guest.viewportPtr, wrapperHandle) != null
        ? buildAetherFlexContainer(
            controller: guest,
            containerHandle: wrapperHandle,
            textDirection: widget.textDirection,
            debugOnBuild: widget.debugOnBuild,
          )
        : NodeWidget(
            controller: guest,
            handle: guestRoot.handle,
            debugOnBuild: widget.debugOnBuild,
          );
    final insets = queryAetherLayoutInsets(vp, widget.handle);
    if (insets != EdgeInsets.zero) {
      content = Padding(padding: insets, child: content);
    }
    final explicit = _explicitHeight;
    if (explicit != null) {
      content = SizedBox(height: explicit, child: content);
    }
    return KeyedSubtree(
      key: ValueKey<String>('aether_mcp_pb_${_embedId}_$_gen'),
      child: wrapMcpAppPrefersBorder(
        controller: host,
        handle: widget.handle,
        prefersBorder: _prefersBorder,
        child: content,
      ),
    );
  }
}
