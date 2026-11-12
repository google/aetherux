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

import 'package:flutter/widgets.dart';

import 'web_viewport_stub.dart'
    if (dart.library.js_interop) 'web_viewport_web.dart'
    as impl;

/// Message received from or posted to an embedded Aether Web `<iframe>` via
/// `window.postMessage`.
final class WebMessage {
  /// Creates an immutable web bridge message.
  const WebMessage({
    required this.type,
    this.payload = const <String, Object?>{},
    this.origin = '',
  });

  /// Message discriminator (for example `'aether:state'`, `'aether:navigate'`).
  final String type;

  /// Decoded JSON payload map.
  final Map<String, Object?> payload;

  /// Sender `MessageEvent.origin` verified by the viewport.
  final String origin;
}

/// Controller for sending state updates or navigation commands to an embedded
/// [WebViewport].
final class WebViewportController {
  void Function(String type, Map<String, Object?> payload)? _sender;

  /// Whether an active web `<iframe>` is currently attached.
  bool get isAttached => _sender != null;

  /// Posts a structured message to the embedded Aether Web `<iframe>`
  /// restricted to the configured target origin.
  bool postMessage(String type, Map<String, Object?> payload) {
    final fn = _sender;
    if (fn == null) {
      return false;
    }
    fn(type, payload);
    return true;
  }

  /// Sends a host state mutation (`{'key': key, 'value': value}`) to the
  /// embedded Aether Web runtime.
  bool setState(String key, Object? value) => postMessage(
    'aether:set_state',
    <String, Object?>{'key': key, 'value': value},
  );

  /// Requests that the embedded Aether Web runtime navigate to [route].
  bool navigate(String route) =>
      postMessage('aether:navigate', <String, Object?>{'route': route});

  // ignore: use_setters_to_change_properties
  void _attach(
    void Function(String type, Map<String, Object?> payload) sender,
  ) {
    _sender = sender;
  }

  void _detach() {
    _sender = null;
  }
}

/// Resolves the target Aether Web route URL for [baseUri] and [routePath].
Uri resolveAetherWebRouteUri(Uri baseUri, String routePath) {
  final trimmed = routePath.trim();
  final normalized = (trimmed.isEmpty || trimmed == '/')
      ? '/index'
      : (trimmed.startsWith('/') ? trimmed : '/$trimmed');
  return baseUri.resolve(normalized);
}

/// Flutter Web viewport widget that embeds Aether's 28 KB web runtime inside
/// an `HtmlElementView` (`<iframe>`) using `dart:js_interop` and `dart:ui_web`
/// (Decision 3).
///
/// On non-Web platforms (iOS, Android, macOS, Linux, Windows), renders
/// [nonWebFallbackBuilder] if provided, or a diagnostic placeholder directing
/// callers to use `UiViewportCanvas` / `AppScreen`.
final class WebViewport extends StatefulWidget {
  /// Creates an [WebViewport] pointing at [baseUri] and [route].
  const WebViewport({
    required this.baseUri,
    this.route = '/index',
    this.controller,
    this.sandboxFlags = 'allow-scripts allow-same-origin allow-forms',
    this.onMessage,
    this.nonWebFallbackBuilder,
    super.key,
  });

  /// Base Aether server origin (for example `Uri.parse('http://127.0.0.1:8080')`).
  final Uri baseUri;

  /// Route path to mount inside the embedded web view.
  final String route;

  /// Optional controller for posting state/navigation messages into the iframe.
  final WebViewportController? controller;

  /// HTML `<iframe sandbox="...">` attribute policy.
  final String sandboxFlags;

  /// Callback invoked when the embedded Aether Web frame posts a message from
  /// the expected [baseUri] origin.
  final void Function(WebMessage message)? onMessage;

  /// Optional builder used when [WebViewport] is mounted on a non-Web
  /// target (`dart.library.ffi`).
  final Widget Function(BuildContext context, Uri resolvedUri)?
  nonWebFallbackBuilder;

  /// Resolved route [Uri] loaded by the underlying `<iframe>`.
  Uri get resolvedUri => resolveAetherWebRouteUri(baseUri, route);

  @override
  State<WebViewport> createState() => _WebViewportState();
}

final class _WebViewportState extends State<WebViewport> {
  late final impl.WebPlatformBinding _binding;

  @override
  void initState() {
    super.initState();
    _binding = impl.createWebPlatformBinding(
      initialUri: widget.resolvedUri,
      sandboxFlags: widget.sandboxFlags,
      onMessage: (type, payload, origin) {
        widget.onMessage?.call(
          WebMessage(type: type, payload: payload, origin: origin),
        );
      },
    );
    widget.controller?._attach(_binding.postMessage);
  }

  @override
  void didUpdateWidget(covariant WebViewport oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller?._detach();
      widget.controller?._attach(_binding.postMessage);
    }
    final nextUri = widget.resolvedUri;
    if (oldWidget.resolvedUri != nextUri) {
      _binding.updateUri(nextUri);
    }
  }

  @override
  void dispose() {
    widget.controller?._detach();
    _binding.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return _binding.build(
      context,
      resolvedUri: widget.resolvedUri,
      nonWebFallbackBuilder: widget.nonWebFallbackBuilder,
    );
  }
}
