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

/// Non-Web stub implementation of `WebPlatformBinding` used on native
/// VM targets where `dart:js_interop` and `dart:ui_web` are unavailable.
final class WebPlatformBinding {
  /// Creates a non-Web stub binding.
  WebPlatformBinding({
    required this.initialUri,
    required this.sandboxFlags,
    required this.onMessage,
  });

  /// Initial resolved route URI.
  final Uri initialUri;

  /// Configured iframe sandbox flags.
  final String sandboxFlags;

  /// Callback for incoming postMessage events.
  final void Function(String type, Map<String, Object?> payload, String origin)
  onMessage;

  Uri _currentUri = Uri();

  /// Updates the active URI.
  void updateUri(Uri nextUri) {
    _currentUri = nextUri;
  }

  /// No-op on non-Web targets.
  void postMessage(String type, Map<String, Object?> payload) {}

  /// Builds the fallback widget on non-Web targets.
  Widget build(
    BuildContext context, {
    required Uri resolvedUri,
    Widget Function(BuildContext context, Uri resolvedUri)?
    nonWebFallbackBuilder,
  }) {
    _currentUri = resolvedUri;
    if (nonWebFallbackBuilder != null) {
      return nonWebFallbackBuilder(context, _currentUri);
    }
    return Center(
      child: Text(
        'WebViewport($_currentUri)',
        textDirection: TextDirection.ltr,
      ),
    );
  }

  /// Releases resources (no-op on non-Web stub).
  void dispose() {}
}

/// Factory creating an [WebPlatformBinding] on non-Web platforms.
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
