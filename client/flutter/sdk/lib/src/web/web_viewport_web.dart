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

import 'dart:convert';
import 'dart:js_interop';
import 'dart:ui_web' as ui_web;

import 'package:flutter/widgets.dart';

@JS('document')
external _DomDocument get _document;

@JS('window')
external _DomWindow get _window;

extension type _DomDocument._(JSObject _) implements JSObject {
  external _DomIFrameElement createElement(String tagName);
}

extension type _DomStyle._(JSObject _) implements JSObject {
  external set border(String value);
  external set width(String value);
  external set height(String value);
}

extension type _DomWindow._(JSObject _) implements JSObject {
  external void addEventListener(String type, JSFunction listener);
  external void removeEventListener(String type, JSFunction listener);
  external void postMessage(JSAny? message, String targetOrigin);
}

extension type _DomIFrameElement._(JSObject _) implements JSObject {
  external set src(String value);
  external String get src;
  external _DomStyle get style;
  external void setAttribute(String name, String value);
  external _DomWindow? get contentWindow;
}

extension type _DomMessageEvent._(JSObject _) implements JSObject {
  external String get origin;
  external JSAny? get data;
}

int _nextWebViewId = 0;

/// Flutter Web implementation of `WebPlatformBinding` using
/// `dart:js_interop` and `ui_web.platformViewRegistry` (`HtmlElementView`).
final class WebPlatformBinding {
  /// Creates and registers an `<iframe>` platform view factory.
  WebPlatformBinding({
    required Uri initialUri,
    required this.sandboxFlags,
    required this.onMessage,
  }) : _currentUri = initialUri,
       _viewType = 'aether-web-viewport-${++_nextWebViewId}' {
    final iframe = _document.createElement('iframe');
    iframe.style
      ..border = '0'
      ..width = '100%'
      ..height = '100%';
    if (sandboxFlags.trim().isNotEmpty) {
      iframe.setAttribute('sandbox', sandboxFlags.trim());
    }
    iframe.src = initialUri.toString();
    _iframe = iframe;

    ui_web.platformViewRegistry.registerViewFactory(
      _viewType,
      (int _) => iframe,
    );

    final listener = ((_DomMessageEvent event) {
      if (_disposed) {
        return;
      }
      final expectedOrigin = _originOf(_currentUri);
      if (expectedOrigin.isNotEmpty && event.origin != expectedOrigin) {
        return;
      }
      final rawData = event.data;
      if (rawData == null || !rawData.isA<JSString>()) {
        return;
      }
      final jsonStr = (rawData as JSString).toDart;
      try {
        final decoded = jsonDecode(jsonStr);
        if (decoded is Map<String, Object?>) {
          final msgType = '${decoded['type'] ?? ''}';
          if (msgType.isNotEmpty) {
            final payload = decoded['payload'];
            onMessage(
              msgType,
              payload is Map<String, Object?>
                  ? payload
                  : const <String, Object?>{},
              event.origin,
            );
          }
        }
      } on Object {
        // Ignore non-JSON postMessage frames.
      }
    }).toJS;
    _messageListener = listener;
    _window.addEventListener('message', listener);
  }

  /// Configured HTML iframe sandbox policy.
  final String sandboxFlags;

  /// Callback invoked for verified incoming postMessage frames.
  final void Function(String type, Map<String, Object?> payload, String origin)
  onMessage;

  final String _viewType;
  late final _DomIFrameElement _iframe;
  late final JSFunction _messageListener;
  Uri _currentUri;
  bool _disposed = false;

  /// Navigates the underlying `<iframe>` to [nextUri].
  void updateUri(Uri nextUri) {
    if (_disposed) {
      return;
    }
    _currentUri = nextUri;
    _iframe.src = nextUri.toString();
  }

  /// Sends a JSON message to the embedded `<iframe>` restricted to the origin
  /// of `_currentUri`.
  void postMessage(String type, Map<String, Object?> payload) {
    if (_disposed) {
      return;
    }
    final targetOrigin = _originOf(_currentUri);
    final encoded = jsonEncode(<String, Object?>{
      'type': type,
      'payload': payload,
    });
    _iframe.contentWindow?.postMessage(
      encoded.toJS,
      targetOrigin.isEmpty ? '*' : targetOrigin,
    );
  }

  /// Builds the [HtmlElementView] hosting the registered `<iframe>`.
  Widget build(
    BuildContext context, {
    required Uri resolvedUri,
    Widget Function(BuildContext context, Uri resolvedUri)?
    nonWebFallbackBuilder,
  }) {
    return HtmlElementView(viewType: _viewType);
  }

  /// Removes the window `message` listener.
  void dispose() {
    if (_disposed) {
      return;
    }
    _disposed = true;
    _window.removeEventListener('message', _messageListener);
  }

  static String _originOf(Uri uri) {
    if (!uri.hasScheme || !uri.hasAuthority) {
      return '';
    }
    return uri.origin;
  }
}

/// Factory creating an [WebPlatformBinding] on Flutter Web.
WebPlatformBinding createWebPlatformBinding({
  required Uri initialUri,
  required String sandboxFlags,
  required void Function(
    String type,
    Map<String, Object?> payload,
    String origin,
  )
  onMessage,
}) => WebPlatformBinding(
  initialUri: initialUri,
  sandboxFlags: sandboxFlags,
  onMessage: onMessage,
);
