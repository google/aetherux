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
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
// ignore: implementation_imports
import 'package:webview_flutter/src/navigation_delegate.dart';
// ignore: implementation_imports
import 'package:webview_flutter/src/webview_controller.dart';
// ignore: implementation_imports
import 'package:webview_flutter/src/webview_widget.dart';

import '../ffi/upb_node.g.dart';
import '../mcp/mcp_app_host.dart';
import 'node_style.dart';
import 'runtime_controller.dart';

/// How an `HTML` (or container) node with `UINode.mcp_app_slot` renders
/// (`STATE_SEMANTICS.md` §26, matching Android's `McpAppSlotMode` and iOS's
/// `McpAppHost`).
enum McpAppSlotMode {
  /// Not an MCP App slot frame: render the ordinary node.
  ordinary,

  /// The MCP App embed's HTML frame (`MCP_APP_SLOT_ROLE_SOLE` or
  /// `MCP_APP_SLOT_ROLE_HTML_CONTENT` with a valid `embed_id`).
  frame,

  /// The `MCP_APP_SLOT_ROLE_AETHER_CONTENT` branch: renders nothing on HTML
  /// embed clients.
  nothing,
}

/// Returns whether [id] is a valid MCP App embed identifier
/// (`[A-Za-z0-9_-]+`, matching `mcp_apps::is_valid_embed_id`).
bool isValidAetherMcpAppEmbedId(String id) {
  if (id.isEmpty) {
    return false;
  }
  for (var i = 0; i < id.length; i++) {
    final c = id.codeUnitAt(i);
    final isAlphaNum =
        (c >= 0x30 && c <= 0x39) ||
        (c >= 0x41 && c <= 0x5A) ||
        (c >= 0x61 && c <= 0x7A);
    if (!isAlphaNum && c != 0x5F && c != 0x2D) {
      return false;
    }
  }
  return true;
}

/// Resolves [McpAppSlotMode] from explicit `(hasSlot, role, embedId)`
/// values (`McpAppHost.kt:mcpAppSlotMode`).
McpAppSlotMode aetherMcpAppSlotMode({
  required bool hasSlot,
  required McpAppSlotRole role,
  required String embedId,
}) {
  if (!hasSlot) {
    return McpAppSlotMode.ordinary;
  }
  if (role == McpAppSlotRole.aetherContent) {
    return McpAppSlotMode.nothing;
  }
  if ((role == McpAppSlotRole.sole || role == McpAppSlotRole.htmlContent) &&
      isValidAetherMcpAppEmbedId(embedId)) {
    return McpAppSlotMode.frame;
  }
  return McpAppSlotMode.ordinary;
}

/// Resolves [McpAppSlotMode] for a `LAZY_VIEW` node from explicit
/// `(hasSlot, role, embedId)` values (`McpAppHost.kt:mcpAppLazySlotMode`).
McpAppSlotMode aetherMcpAppLazySlotMode({
  required bool hasSlot,
  required McpAppSlotRole role,
  required String embedId,
}) {
  if (!hasSlot) {
    return McpAppSlotMode.ordinary;
  }
  if (role == McpAppSlotRole.htmlContent) {
    return McpAppSlotMode.nothing;
  }
  if (role == McpAppSlotRole.sole || role == McpAppSlotRole.aetherContent) {
    return isValidAetherMcpAppEmbedId(embedId)
        ? McpAppSlotMode.frame
        : McpAppSlotMode.nothing;
  }
  return McpAppSlotMode.ordinary;
}

/// Resolves [McpAppSlotMode] for [node] in [viewportPtr] via the
/// generated `UINode.mcp_app_slot` accessors.
McpAppSlotMode resolveAetherMcpAppSlotMode(int viewportPtr, UpbNode node) {
  if (viewportPtr == 0 || !node.isValid || !node.hasMcpAppSlot(viewportPtr)) {
    return McpAppSlotMode.ordinary;
  }
  final role =
      McpAppSlotRole.fromValue(node.mcpAppSlotRole(viewportPtr)) ??
      McpAppSlotRole.unspecified;
  final embedId = node.mcpAppSlotEmbedId(viewportPtr);
  if (NodeType.fromValue(node.type(viewportPtr)) == NodeType.lazyView) {
    return aetherMcpAppLazySlotMode(
      hasSlot: true,
      role: role,
      embedId: embedId,
    );
  }
  return aetherMcpAppSlotMode(hasSlot: true, role: role, embedId: embedId);
}

/// Wraps a bare HTML fragment (`<iframe srcdoc>` / `html_source`) in a
/// standards-mode document with zero body margin and full-height root sizing,
/// matching Android's `wrapSrcDocHtml` (`MediaComponents.kt`).
String wrapAetherSrcDocHtml(String html) {
  final trimmed = html.trimLeft().toLowerCase();
  if (trimmed.startsWith('<!doctype') || trimmed.startsWith('<html')) {
    return html;
  }
  return '<!DOCTYPE html><html><head>'
      '<meta name="viewport" content="width=device-width,initial-scale=1">'
      '<style>html,body{margin:0;padding:0;width:100%;height:100%;}'
      'body>*:only-child{min-height:100%;height:auto!important;box-sizing:border-box;}</style>'
      '</head><body>$html</body></html>';
}

/// Returns whether an embedded HTML document may navigate to [uri]: web
/// content and inline documents only (`https`, `http`, `about`, `data`,
/// `blob`), never local files, app packages, or script URLs
/// (`WebContent.IsAllowedNavigation`).
bool isAllowedAetherHtmlNavigation(String? uri) {
  if (uri == null || uri.isEmpty) {
    return false;
  }
  final parsed = Uri.tryParse(uri);
  if (parsed == null || !parsed.hasScheme) {
    return false;
  }
  switch (parsed.scheme.toLowerCase()) {
    case 'https':
    case 'http':
    case 'about':
    case 'data':
    case 'blob':
      return true;
    default:
      return false;
  }
}

/// Attempts to construct a platform [WebViewController], returning `null`
/// when no platform `WebViewPlatform` implementation is registered (such as in
/// headless `flutter_test` environments).
WebViewController? _tryCreatePlatformWebViewController() {
  try {
    return WebViewController();
  } on Object {
    return null;
  }
}

/// Returns whether a platform WebView implementation is currently registered
/// with `webview_flutter`.
///
/// True on Android/iOS/macOS when `webview_flutter` is initialized (or when a
/// custom/fake `WebViewPlatform.instance` is installed); false in headless
/// `flutter_test` environments where no platform WebView is registered.
bool get hasPlatformWebViewSupport =>
    _tryCreatePlatformWebViewController() != null;

/// Validates and canonicalizes a JSON string for `embed_params` delivery,
/// returning `null` when [text] is empty or invalid JSON
/// (`MediaComponents.kt:canonicalizeJson`).
String? canonicalizeAetherJson(String? text) {
  if (text == null) {
    return null;
  }
  final trimmed = text.trim();
  if (trimmed.isEmpty) {
    return null;
  }
  try {
    final decoded = jsonDecode(trimmed);
    return jsonEncode(decoded);
  } on FormatException {
    return null;
  }
}

/// Builds the JavaScript snippet delivering `UINode.embed_params` to an
/// embedded document (`window.postMessage({type:'aether:params',params:...},'*')`),
/// matching Android's `embedParamsScript` (`MediaComponents.kt:475`) and iOS's
/// `MediaComponents.swift`.
///
/// Escapes U+2028 and U+2029 so the JSON literal is safe inside a JS statement.
String? buildAetherEmbedParamsScript(String? params) {
  final canonical = canonicalizeAetherJson(params);
  if (canonical == null) {
    return null;
  }
  final safe = canonical
      .replaceAll('\u2028', r'\u2028')
      .replaceAll('\u2029', r'\u2029');
  return "window.postMessage({type:'aether:params',params:$safe},'*');";
}

/// Tracks one-shot delivery of `UINode.embed_params` per `(pageKey, script)`
/// pair (`MediaComponents.kt:EmbedParamsDelivery`).
final class EmbedParamsDelivery {
  String? _deliveredPageKey;
  String? _deliveredScript;

  /// Returns the script to evaluate on page load, or `null` if already delivered.
  String? scriptToDeliverOnLoad(String pageKey, String? script) {
    if (script == null) {
      return null;
    }
    if (pageKey == _deliveredPageKey && script == _deliveredScript) {
      return null;
    }
    _deliveredPageKey = pageKey;
    _deliveredScript = script;
    return script;
  }

  /// Returns the script to evaluate when `embed_params` changes while the same
  /// page remains loaded.
  String? scriptToDeliverOnUpdate(String pageKey, String? script) {
    if (script == null || pageKey != _deliveredPageKey) {
      return null;
    }
    if (script == _deliveredScript) {
      return null;
    }
    _deliveredScript = script;
    return script;
  }
}

/// Parsed HTML `<iframe>` `sandbox` token flags (`UINode.sandbox`).
final class HtmlSandboxFlags {
  /// Creates parsed HTML sandbox flags.
  const HtmlSandboxFlags({
    required this.raw,
    required this.isSandboxed,
    required this.allowScripts,
    required this.allowSameOrigin,
    required this.allowForms,
    required this.allowPopups,
    required this.allowModals,
    required this.allowDownloads,
    required this.tokens,
  });

  /// Raw `UINode.sandbox` attribute value.
  final String raw;

  /// Whether sandboxing is active.
  final bool isSandboxed;

  /// Whether `allow-scripts` is present.
  final bool allowScripts;

  /// Whether `allow-same-origin` is present.
  final bool allowSameOrigin;

  /// Whether `allow-forms` is present.
  final bool allowForms;

  /// Whether `allow-popups` is present.
  final bool allowPopups;

  /// Whether `allow-modals` is present.
  final bool allowModals;

  /// Whether `allow-downloads` is present.
  final bool allowDownloads;

  /// Normalized lowercase token set.
  final Set<String> tokens;
}

/// Parses `UINode.sandbox` space-separated tokens into [HtmlSandboxFlags].
HtmlSandboxFlags parseAetherHtmlSandboxFlags(
  String sandbox, {
  bool isTrustedRoute = true,
}) {
  final tokens = sandbox
      .trim()
      .toLowerCase()
      .split(RegExp(r'\s+'))
      .where((t) => t.isNotEmpty)
      .toSet();
  if (tokens.isEmpty) {
    // Untrusted routes always sandbox embedded HTML even when `sandbox` is empty.
    return HtmlSandboxFlags(
      raw: sandbox,
      isSandboxed: !isTrustedRoute,
      allowScripts: isTrustedRoute,
      allowSameOrigin: isTrustedRoute,
      allowForms: isTrustedRoute,
      allowPopups: false,
      allowModals: false,
      allowDownloads: false,
      tokens: const <String>{},
    );
  }
  return HtmlSandboxFlags(
    raw: sandbox,
    isSandboxed: true,
    allowScripts: tokens.contains('allow-scripts'),
    allowSameOrigin: isTrustedRoute && tokens.contains('allow-same-origin'),
    allowForms: tokens.contains('allow-forms'),
    allowPopups: tokens.contains('allow-popups'),
    allowModals: tokens.contains('allow-modals'),
    allowDownloads: tokens.contains('allow-downloads'),
    tokens: Set<String>.unmodifiable(tokens),
  );
}

/// Validates that an image `src` reported from `<Html onImageLongPress>` uses
/// a safe web, data-image, blob, or relative URL (blocking `javascript:`,
/// `vbscript:`, `file:`, and control characters).
bool isSafeAetherHtmlImageUrl(String? raw) {
  if (raw == null) {
    return false;
  }
  final trimmed = raw.trim();
  if (trimmed.isEmpty) {
    return false;
  }
  for (var i = 0; i < trimmed.length; i++) {
    final code = trimmed.codeUnitAt(i);
    if (code < 0x20 || code == 0x7F) {
      return false;
    }
  }
  if (trimmed.startsWith('//') ||
      trimmed.startsWith('/') ||
      trimmed.startsWith('./') ||
      trimmed.startsWith('../')) {
    return true;
  }
  final schemeMatch = RegExp(r'^([a-zA-Z][a-zA-Z0-9+.-]*):')
      .firstMatch(trimmed);
  if (schemeMatch == null) {
    return true;
  }
  final scheme = schemeMatch.group(1)!.toLowerCase();
  if (scheme == 'http' || scheme == 'https' || scheme == 'blob') {
    return true;
  }
  if (scheme == 'data') {
    return trimmed.toLowerCase().startsWith('data:image/');
  }
  return false;
}

/// Configuration passed to a host [WebViewAdapter] for `NODE_TYPE_HTML`.
final class HtmlEmbedConfig {
  /// Creates an HTML embed configuration.
  const HtmlEmbedConfig({
    required this.nodeId,
    required this.htmlSource,
    required this.url,
    required this.sandbox,
    required this.embedParams,
    required this.embedParamsScript,
    required this.scaleToFit,
    required this.mcpAppSlotMode,
    required this.mcpAppEmbedId,
    this.onImageLongPress,
  });

  /// Node identifier.
  final String nodeId;

  /// Inline `srcdoc` HTML source (`UINode.html_source`).
  final String htmlSource;

  /// External frame URL (`UINode.url`).
  final String url;

  /// Parsed `UINode.sandbox` policy.
  final HtmlSandboxFlags sandbox;

  /// Raw `UINode.embed_params` JSON string.
  final String embedParams;

  /// Ready-to-evaluate `window.postMessage` script for [embedParams] (`null` when empty/invalid).
  final String? embedParamsScript;

  /// Whether `UINode.scale_to_fit` is enabled on this node.
  final bool scaleToFit;

  /// Resolved `UINode.mcp_app_slot` mode.
  final McpAppSlotMode mcpAppSlotMode;

  /// `UINode.mcp_app_slot.embed_id` when [mcpAppSlotMode] is [McpAppSlotMode.frame].
  final String mcpAppEmbedId;

  /// Optional callback invoked when the user long-presses an `<img>` element.
  final void Function(String src, String alt)? onImageLongPress;
}

/// Optional host-supplied WebView builder for `NODE_TYPE_HTML` (`url`,
/// `html_source`, `sandbox`, `embed_params`, or `mcp_app_slot`).
typedef WebViewAdapter = Widget Function(
  BuildContext context,
  HtmlEmbedConfig config,
);

/// Resolves [HtmlEmbedConfig] from [node] in [viewportPtr].
HtmlEmbedConfig resolveAetherHtmlEmbedConfig(
  int viewportPtr,
  UpbNode node, {
  required bool isTrustedRoute,
  void Function(String src, String alt)? onImageLongPress,
}) {
  final rawId = node.id(viewportPtr);
  final nodeId = rawId.isNotEmpty ? rawId : 'h_${node.handle}';
  final htmlSource = node.htmlSource(viewportPtr);
  final url = node.url(viewportPtr);
  final rawSandbox = node.sandbox(viewportPtr);
  final embedParams = node.embedParams(viewportPtr);
  final scaleToFit =
      node.hasScaleToFit(viewportPtr) && node.scaleToFit(viewportPtr);
  final mcpMode = resolveAetherMcpAppSlotMode(viewportPtr, node);
  final mcpEmbedId = node.hasMcpAppSlot(viewportPtr)
      ? node.mcpAppSlotEmbedId(viewportPtr)
      : '';

  return HtmlEmbedConfig(
    nodeId: nodeId,
    htmlSource: htmlSource,
    url: url,
    sandbox: parseAetherHtmlSandboxFlags(
      rawSandbox,
      isTrustedRoute: isTrustedRoute,
    ),
    embedParams: embedParams,
    embedParamsScript: buildAetherEmbedParamsScript(embedParams),
    scaleToFit: scaleToFit,
    mcpAppSlotMode: mcpMode,
    mcpAppEmbedId: mcpEmbedId,
    onImageLongPress: onImageLongPress,
  );
}

/// Token-styled pure-Flutter HTML renderer and WebView bridge for
/// `NODE_TYPE_HTML`, supporting `html_source`, `url`, `sandbox`,
/// `embed_params`, `scale_to_fit`, and `mcp_app_slot`.
final class RichHtmlView extends StatefulWidget {
  /// Creates a rich HTML view widget.
  const RichHtmlView({
    required this.controller,
    required this.handle,
    required this.isDark,
    required this.isHighContrast,
    required this.fallbackChildren,
    this.onLinkTap,
    this.onImageLongPress,
    super.key,
  });

  /// Owning viewport runtime controller.
  final RuntimeController controller;

  /// UPB node handle of the `HTML` node.
  final int handle;

  /// Whether dark mode is active.
  final bool isDark;

  /// Whether high-contrast mode is active.
  final bool isHighContrast;

  /// Builder for fallback child nodes when `html_source` and `url` are empty.
  final Widget Function() fallbackChildren;

  /// Optional callback invoked when an `<a href="...">` link is tapped.
  final void Function(String href)? onLinkTap;

  /// Optional callback invoked when an `<img>` element is long-pressed.
  final void Function(String src, String alt)? onImageLongPress;

  @override
  State<RichHtmlView> createState() => _RichHtmlViewState();
}

final class _RichHtmlViewState extends State<RichHtmlView> {
  final List<TapGestureRecognizer> _recognizers = <TapGestureRecognizer>[];
  final Set<int> _toggledDetailsBlocks = <int>{};
  WebViewController? _platformWebViewController;
  bool _probedPlatformWebView = false;

  WebViewController? _resolvePlatformWebViewController() {
    if (!_probedPlatformWebView) {
      _probedPlatformWebView = true;
      _platformWebViewController = _tryCreatePlatformWebViewController();
    }
    return _platformWebViewController;
  }

  void _disposeRecognizers() {
    for (final r in _recognizers) {
      r.dispose();
    }
    _recognizers.clear();
  }

  @override
  void dispose() {
    _disposeRecognizers();
    super.dispose();
  }

  Widget _maybeWrapScaleToFit(Widget child, bool scaleToFit) {
    if (!scaleToFit) {
      return child;
    }
    return FittedBox(
      fit: BoxFit.contain,
      alignment: Alignment.topLeft,
      child: child,
    );
  }

  @override
  Widget build(BuildContext context) {
    _disposeRecognizers();
    final vp = widget.controller.viewportPtr;
    final tree = widget.controller.tree;
    final node = UpbNode(widget.handle);
    if (vp == 0 || !tree.isValid(node)) {
      return const SizedBox.shrink();
    }

    final config = resolveAetherHtmlEmbedConfig(
      vp,
      node,
      isTrustedRoute: widget.controller.stateStore.isRouteTrusted,
      onImageLongPress: widget.onImageLongPress,
    );
    if (config.mcpAppSlotMode == McpAppSlotMode.nothing) {
      return const SizedBox.shrink();
    }

    if (config.mcpAppSlotMode == McpAppSlotMode.frame) {
      return _maybeWrapScaleToFit(
        McpAppHtmlSlot(
          controller: widget.controller,
          handle: widget.handle,
          config: config,
          isDark: widget.isDark,
        ),
        config.scaleToFit,
      );
    }

    final adapter = widget.controller.webViewAdapter;
    if (adapter != null &&
        (config.url.isNotEmpty || config.htmlSource.isNotEmpty)) {
      return _maybeWrapScaleToFit(adapter(context, config), config.scaleToFit);
    }

    if (config.htmlSource.isEmpty && config.url.isEmpty) {
      return _maybeWrapScaleToFit(widget.fallbackChildren(), config.scaleToFit);
    }

    final platformController =
        (config.htmlSource.isNotEmpty || config.url.isNotEmpty)
        ? _resolvePlatformWebViewController()
        : null;
    if (platformController != null) {
      return _maybeWrapScaleToFit(
        _PlatformHtmlWebView(
          controller: platformController,
          config: config,
          onLinkTap: widget.onLinkTap,
          onImageLongPress: widget.onImageLongPress,
        ),
        config.scaleToFit,
      );
    }

    if (config.htmlSource.isEmpty && config.url.isNotEmpty) {
      return _maybeWrapScaleToFit(
        DecoratedBox(
          decoration: BoxDecoration(
            color: widget.isDark
                ? const Color(0xFF1E293B)
                : const Color(0xFFF1F5F9),
            borderRadius: const BorderRadius.all(Radius.circular(8)),
          ),
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: Text(
              config.url,
              style: TextStyle(
                fontFamily: 'AetherRoboto',
                fontFamilyFallback: aetherDefaultFontFallback,
                fontSize: 12,
                color:
                    resolveAetherTokenColor(
                      'color-primary',
                      dark: widget.isDark,
                      highContrast: widget.isHighContrast,
                    ) ??
                    const Color(0xFF38BDF8),
              ),
            ),
          ),
        ),
        config.scaleToFit,
      );
    }

    final blocks = _parseHtmlBlocks(config.htmlSource);
    final hasExplicitBg =
        node.hasLayoutStyleBackgroundColorArgb(vp) ||
        node.layoutStyleBackgroundColorTokenKey(vp).isNotEmpty;
    final defaultBg = const Color(0xFF1E293B);
    final headingColor =
        resolveAetherTokenColor(
          'color-accent',
          dark: true,
          highContrast: widget.isHighContrast,
        ) ??
        const Color(0xFF38BDF8);
    final bodyColor = const Color(0xFF94A3B8);
    final codeBg = const Color(0xFF0F172A);
    final linkColor =
        resolveAetherTokenColor(
          'color-primary',
          dark: widget.isDark,
          highContrast: widget.isHighContrast,
        ) ??
        const Color(0xFF38BDF8);

    final children = <Widget>[];
    for (var i = 0; i < blocks.length; i++) {
      if (i > 0) {
        children.add(const SizedBox(height: 6));
      }
      children.add(
        _buildBlockWidget(
          blocks[i],
          blockIndex: i,
          headingColor: headingColor,
          bodyColor: bodyColor,
          codeBg: codeBg,
          linkColor: linkColor,
        ),
      );
    }

    Widget content = Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisAlignment: MainAxisAlignment.center,
        mainAxisSize: MainAxisSize.min,
        children: children,
      ),
    );
    if (!hasExplicitBg) {
      content = ColoredBox(color: defaultBg, child: content);
    }
    return _maybeWrapScaleToFit(content, config.scaleToFit);
  }

  Widget _buildBlockWidget(
    _HtmlBlock block, {
    required int blockIndex,
    required Color headingColor,
    required Color bodyColor,
    required Color codeBg,
    required Color linkColor,
  }) {
    switch (block.kind) {
      case _HtmlBlockKind.heading:
        final size = switch (block.level) {
          1 => 20.0,
          2 => 17.0,
          3 => 15.0,
          4 => 14.0,
          5 => 13.0,
          _ => 12.0,
        };
        return RichText(
          text: _buildInlineSpan(
            block.rawInnerHtml,
            TextStyle(
              fontFamily: 'AetherRoboto',
              fontFamilyFallback: aetherDefaultFontFallback,
              fontSize: size,
              fontWeight: FontWeight.w700,
              color: headingColor,
            ),
            linkColor: linkColor,
            codeBg: codeBg,
          ),
        );
      case _HtmlBlockKind.blockquote:
        return DecoratedBox(
          decoration: BoxDecoration(
            border: Border(left: BorderSide(color: headingColor, width: 3)),
          ),
          child: Padding(
            padding: const EdgeInsets.only(left: 10, top: 2, bottom: 2),
            child: RichText(
              text: _buildInlineSpan(
                block.rawInnerHtml,
                TextStyle(
                  fontFamily: 'AetherRoboto',
                  fontFamilyFallback: aetherDefaultFontFallback,
                  fontSize: 12,
                  fontStyle: FontStyle.italic,
                  color: bodyColor,
                ),
                linkColor: linkColor,
                codeBg: codeBg,
              ),
            ),
          ),
        );
      case _HtmlBlockKind.pre:
        return DecoratedBox(
          decoration: BoxDecoration(
            color: codeBg,
            borderRadius: const BorderRadius.all(Radius.circular(6)),
          ),
          child: Padding(
            padding: const EdgeInsets.all(10),
            child: Text(
              _decodeHtmlEntities(_stripHtmlTags(block.rawInnerHtml)),
              style: const TextStyle(
                fontFamily: 'AetherMono',
                fontFamilyFallback: aetherDefaultFontFallback,
                fontSize: 11,
                color: Color(0xFFE2E8F0),
              ),
            ),
          ),
        );
      case _HtmlBlockKind.unorderedList:
      case _HtmlBlockKind.orderedList:
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            for (var idx = 0; idx < block.items.length; idx++)
              Padding(
                padding: const EdgeInsets.only(top: 2, bottom: 2),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      block.kind == _HtmlBlockKind.orderedList
                          ? '${idx + 1}. '
                          : '• ',
                      style: TextStyle(
                        fontFamily: 'AetherRoboto',
                        fontFamilyFallback: aetherDefaultFontFallback,
                        fontSize: 12,
                        color: bodyColor,
                      ),
                    ),
                    Expanded(
                      child: RichText(
                        text: _buildInlineSpan(
                          block.items[idx],
                          TextStyle(
                            fontFamily: 'AetherRoboto',
                            fontFamilyFallback: aetherDefaultFontFallback,
                            fontSize: 12,
                            color: bodyColor,
                          ),
                          linkColor: linkColor,
                          codeBg: codeBg,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
          ],
        );
      case _HtmlBlockKind.table:
        return Table(
          border: TableBorder.all(color: const Color(0xFF334155)),
          defaultVerticalAlignment: TableCellVerticalAlignment.middle,
          children: <TableRow>[
            for (final row in block.rows)
              TableRow(
                children: <Widget>[
                  for (final cell in row)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 4,
                      ),
                      child: Text(
                        _decodeHtmlEntities(_stripHtmlTags(cell)),
                        style: TextStyle(
                          fontFamily: 'AetherRoboto',
                          fontFamilyFallback: aetherDefaultFontFallback,
                          fontSize: 11,
                          color: bodyColor,
                        ),
                      ),
                    ),
                ],
              ),
          ],
        );
      case _HtmlBlockKind.details:
        final isOpen = _toggledDetailsBlocks.contains(blockIndex)
            ? !block.initiallyOpen
            : block.initiallyOpen;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () {
                setState(() {
                  if (!_toggledDetailsBlocks.remove(blockIndex)) {
                    _toggledDetailsBlocks.add(blockIndex);
                  }
                });
              },
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Text(
                    isOpen ? '▾ ' : '▸ ',
                    style: TextStyle(
                      fontFamily: 'AetherRoboto',
                      fontFamilyFallback: aetherDefaultFontFallback,
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                      color: headingColor,
                    ),
                  ),
                  Flexible(
                    child: RichText(
                      text: _buildInlineSpan(
                        block.summaryHtml.isNotEmpty
                            ? block.summaryHtml
                            : 'Details',
                        TextStyle(
                          fontFamily: 'AetherRoboto',
                          fontFamilyFallback: aetherDefaultFontFallback,
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                          color: headingColor,
                        ),
                        linkColor: linkColor,
                        codeBg: codeBg,
                      ),
                    ),
                  ),
                ],
              ),
            ),
            if (isOpen && block.rawInnerHtml.isNotEmpty) ...<Widget>[
              const SizedBox(height: 4),
              Padding(
                padding: const EdgeInsets.only(left: 12),
                child: RichText(
                  text: _buildInlineSpan(
                    block.rawInnerHtml,
                    TextStyle(
                      fontFamily: 'AetherRoboto',
                      fontFamilyFallback: aetherDefaultFontFallback,
                      fontSize: 12,
                      color: bodyColor,
                    ),
                    linkColor: linkColor,
                    codeBg: codeBg,
                  ),
                ),
              ),
            ],
          ],
        );
      case _HtmlBlockKind.image:
        final label = block.imageAlt.isNotEmpty
            ? block.imageAlt
            : block.imageSrc;
        final tile = DecoratedBox(
          decoration: BoxDecoration(
            color: codeBg,
            borderRadius: const BorderRadius.all(Radius.circular(6)),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
            child: Text(
              label,
              style: TextStyle(
                fontFamily: 'AetherRoboto',
                fontFamilyFallback: aetherDefaultFontFallback,
                fontSize: 12,
                color: linkColor,
              ),
            ),
          ),
        );
        if (widget.onImageLongPress != null &&
            isSafeAetherHtmlImageUrl(block.imageSrc)) {
          return GestureDetector(
            onLongPress: () =>
                widget.onImageLongPress!(block.imageSrc, block.imageAlt),
            child: tile,
          );
        }
        return tile;
      case _HtmlBlockKind.divider:
        return const SizedBox(
          height: 1,
          width: double.infinity,
          child: ColoredBox(color: Color(0xFF334155)),
        );
      case _HtmlBlockKind.paragraph:
        return RichText(
          text: _buildInlineSpan(
            block.rawInnerHtml,
            TextStyle(
              fontFamily: 'AetherRoboto',
              fontFamilyFallback: aetherDefaultFontFallback,
              fontSize: 12,
              color: bodyColor,
            ),
            linkColor: linkColor,
            codeBg: codeBg,
          ),
        );
    }
  }

  TextSpan _buildInlineSpan(
    String rawHtml,
    TextStyle baseStyle, {
    required Color linkColor,
    required Color codeBg,
  }) {
    final normalized = rawHtml.replaceAll(
      RegExp(r'<br\s*/?>', caseSensitive: false),
      '\n',
    );
    final tagPattern = RegExp(
      r'<(strong|b|em|i|u|s|del|code|mark|sub|sup|a)\b([^>]*)>(.*?)</\1>',
      caseSensitive: false,
      dotAll: true,
    );
    final spans = <InlineSpan>[];
    var cursor = 0;
    for (final match in tagPattern.allMatches(normalized)) {
      if (match.start > cursor) {
        spans.add(
          TextSpan(
            text: _decodeHtmlEntities(
              _stripHtmlTags(normalized.substring(cursor, match.start)),
            ),
            style: baseStyle,
          ),
        );
      }
      final tag = (match.group(1) ?? '').toLowerCase();
      final attrs = match.group(2) ?? '';
      final inner = match.group(3) ?? '';
      var spanStyle = baseStyle;
      TapGestureRecognizer? recognizer;
      switch (tag) {
        case 'strong' || 'b':
          spanStyle = spanStyle.copyWith(fontWeight: FontWeight.w700);
        case 'em' || 'i':
          spanStyle = spanStyle.copyWith(fontStyle: FontStyle.italic);
        case 'u':
          spanStyle = spanStyle.copyWith(decoration: TextDecoration.underline);
        case 's' || 'del':
          spanStyle = spanStyle.copyWith(
            decoration: TextDecoration.lineThrough,
          );
        case 'code':
          spanStyle = spanStyle.copyWith(
            fontFamily: 'AetherMono',
            backgroundColor: codeBg,
            color: const Color(0xFFE2E8F0),
          );
        case 'mark':
          spanStyle = spanStyle.copyWith(
            backgroundColor: const Color(0x66FACC15),
            color: const Color(0xFFFEF08A),
          );
        case 'sub' || 'sup':
          spanStyle = spanStyle.copyWith(
            fontSize: (baseStyle.fontSize ?? 12.0) * 0.8,
          );
        case 'a':
          spanStyle = spanStyle.copyWith(
            color: linkColor,
            decoration: TextDecoration.underline,
          );
          final hrefMatch = RegExp(
            r'''href\s*=\s*["']([^"']+)["']''',
            caseSensitive: false,
          ).firstMatch(attrs);
          final href = hrefMatch?.group(1) ?? '';
          if (href.isNotEmpty && widget.onLinkTap != null) {
            recognizer = TapGestureRecognizer()
              ..onTap = () => widget.onLinkTap!(href);
            _recognizers.add(recognizer);
          }
      }
      spans.add(
        TextSpan(
          text: _decodeHtmlEntities(_stripHtmlTags(inner)),
          style: spanStyle,
          recognizer: recognizer,
        ),
      );
      cursor = match.end;
    }
    if (cursor < normalized.length) {
      spans.add(
        TextSpan(
          text: _decodeHtmlEntities(
            _stripHtmlTags(normalized.substring(cursor)),
          ),
          style: baseStyle,
        ),
      );
    }
    if (spans.isEmpty) {
      return TextSpan(
        text: _decodeHtmlEntities(_stripHtmlTags(normalized)),
        style: baseStyle,
      );
    }
    return TextSpan(style: baseStyle, children: spans);
  }
}

enum _HtmlBlockKind {
  heading,
  paragraph,
  blockquote,
  pre,
  unorderedList,
  orderedList,
  table,
  details,
  image,
  divider,
}

final class _HtmlBlock {
  const _HtmlBlock({
    required this.kind,
    this.rawInnerHtml = '',
    this.summaryHtml = '',
    this.initiallyOpen = false,
    this.level = 3,
    this.items = const <String>[],
    this.rows = const <List<String>>[],
    this.imageSrc = '',
    this.imageAlt = '',
  });

  final _HtmlBlockKind kind;
  final String rawInnerHtml;
  final String summaryHtml;
  final bool initiallyOpen;
  final int level;
  final List<String> items;
  final List<List<String>> rows;
  final String imageSrc;
  final String imageAlt;
}

final RegExp _kHtmlImgTagRegex = RegExp(
  r'''<img\b((?:"[^"]*"|'[^']*'|[^>"'])*)/?>''',
  caseSensitive: false,
  dotAll: true,
);

_HtmlBlock? _parseImgBlock(String attrs) {
  final srcMatch = RegExp(
    r'''src\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`/]+(?:/[^\s"'=<>`/]+)*))''',
    caseSensitive: false,
  ).firstMatch(attrs);
  final altMatch = RegExp(
    r'''alt\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))''',
    caseSensitive: false,
  ).firstMatch(attrs);
  final src = _decodeHtmlEntities(
    srcMatch?.group(1) ?? srcMatch?.group(2) ?? srcMatch?.group(3) ?? '',
  ).trim();
  final alt = _decodeHtmlEntities(
    altMatch?.group(1) ?? altMatch?.group(2) ?? altMatch?.group(3) ?? '',
  ).trim();
  if (src.isEmpty) {
    return null;
  }
  return _HtmlBlock(kind: _HtmlBlockKind.image, imageSrc: src, imageAlt: alt);
}

void _emitTextAndNestedImages(String rawFragment, List<_HtmlBlock> out) {
  final imgMatches = _kHtmlImgTagRegex.allMatches(rawFragment).toList();
  if (imgMatches.isEmpty) {
    if (_decodeHtmlEntities(_stripHtmlTags(rawFragment)).trim().isNotEmpty) {
      out.add(
        _HtmlBlock(kind: _HtmlBlockKind.paragraph, rawInnerHtml: rawFragment),
      );
    }
    return;
  }
  var pos = 0;
  for (final im in imgMatches) {
    if (im.start > pos) {
      final before = rawFragment.substring(pos, im.start).trim();
      if (_decodeHtmlEntities(_stripHtmlTags(before)).trim().isNotEmpty) {
        out.add(
          _HtmlBlock(kind: _HtmlBlockKind.paragraph, rawInnerHtml: before),
        );
      }
    }
    final imgBlock = _parseImgBlock(im.group(1) ?? '');
    if (imgBlock != null) {
      out.add(imgBlock);
    }
    pos = im.end;
  }
  if (pos < rawFragment.length) {
    final after = rawFragment.substring(pos).trim();
    if (_decodeHtmlEntities(_stripHtmlTags(after)).trim().isNotEmpty) {
      out.add(_HtmlBlock(kind: _HtmlBlockKind.paragraph, rawInnerHtml: after));
    }
  }
}

List<_HtmlBlock> _parseHtmlBlocks(String html) {
  final cleaned = html
      .replaceAll(
        RegExp(
          r'<(script|style)\b[^>]*>.*?</\1>',
          caseSensitive: false,
          dotAll: true,
        ),
        '',
      )
      .trim();
  if (cleaned.isEmpty) {
    return const <_HtmlBlock>[];
  }

  final blockRegex = RegExp(
    r'''<(h[1-6]|p|blockquote|pre|ul|ol|table|details)\b([^>]*)>(.*?)</\1>|<(img|hr)\b((?:"[^"]*"|'[^']*'|[^>"'])*)/?>''',
    caseSensitive: false,
    dotAll: true,
  );
  final matches = blockRegex.allMatches(cleaned).toList(growable: false);
  if (matches.isEmpty) {
    final out = <_HtmlBlock>[];
    _emitTextAndNestedImages(cleaned, out);
    if (out.isEmpty) {
      out.add(
        _HtmlBlock(kind: _HtmlBlockKind.paragraph, rawInnerHtml: cleaned),
      );
    }
    return out;
  }

  final out = <_HtmlBlock>[];
  var cursor = 0;
  for (final m in matches) {
    if (m.start > cursor) {
      final interText = cleaned.substring(cursor, m.start).trim();
      _emitTextAndNestedImages(interText, out);
    }
    cursor = m.end;
    final voidTag = m.group(4)?.toLowerCase();
    if (voidTag != null) {
      if (voidTag == 'hr') {
        out.add(const _HtmlBlock(kind: _HtmlBlockKind.divider));
      } else if (voidTag == 'img') {
        final imgBlock = _parseImgBlock(m.group(5) ?? '');
        if (imgBlock != null) {
          out.add(imgBlock);
        }
      }
      continue;
    }
    final tag = (m.group(1) ?? '').toLowerCase();
    final attrs = m.group(2) ?? '';
    final inner = (m.group(3) ?? '').trim();
    if (tag == 'details') {
      final isOpen = RegExp(r'\bopen\b', caseSensitive: false).hasMatch(attrs);
      final sumMatch = RegExp(
        r'<summary\b[^>]*>(.*?)</summary>',
        caseSensitive: false,
        dotAll: true,
      ).firstMatch(inner);
      final summaryHtml = (sumMatch?.group(1) ?? 'Details').trim();
      final bodyHtml = sumMatch != null
          ? (inner.substring(0, sumMatch.start) + inner.substring(sumMatch.end))
                .trim()
          : inner;
      out.add(
        _HtmlBlock(
          kind: _HtmlBlockKind.details,
          summaryHtml: summaryHtml,
          rawInnerHtml: bodyHtml,
          initiallyOpen: isOpen,
        ),
      );
      continue;
    }
    if (tag.startsWith('h') && tag.length == 2) {
      final level = int.tryParse(tag.substring(1)) ?? 3;
      out.add(
        _HtmlBlock(
          kind: _HtmlBlockKind.heading,
          rawInnerHtml: inner,
          level: level,
        ),
      );
      continue;
    }
    if (tag == 'blockquote') {
      out.add(_HtmlBlock(kind: _HtmlBlockKind.blockquote, rawInnerHtml: inner));
      continue;
    }
    if (tag == 'pre') {
      out.add(_HtmlBlock(kind: _HtmlBlockKind.pre, rawInnerHtml: inner));
      continue;
    }
    if (tag == 'ul' || tag == 'ol') {
      final liMatches = RegExp(
        r'<li\b[^>]*>(.*?)</li>',
        caseSensitive: false,
        dotAll: true,
      ).allMatches(inner);
      final items = <String>[
        for (final li in liMatches) (li.group(1) ?? '').trim(),
      ];
      if (items.isNotEmpty) {
        out.add(
          _HtmlBlock(
            kind: tag == 'ol'
                ? _HtmlBlockKind.orderedList
                : _HtmlBlockKind.unorderedList,
            items: items,
          ),
        );
      }
      continue;
    }
    if (tag == 'table') {
      final trMatches = RegExp(
        r'<tr\b[^>]*>(.*?)</tr>',
        caseSensitive: false,
        dotAll: true,
      ).allMatches(inner);
      final rows = <List<String>>[];
      for (final tr in trMatches) {
        final cellMatches = RegExp(
          r'<(?:th|td)\b[^>]*>(.*?)</(?:th|td)>',
          caseSensitive: false,
          dotAll: true,
        ).allMatches(tr.group(1) ?? '');
        final cells = <String>[
          for (final c in cellMatches) (c.group(1) ?? '').trim(),
        ];
        if (cells.isNotEmpty) {
          rows.add(cells);
        }
      }
      if (rows.isNotEmpty) {
        out.add(_HtmlBlock(kind: _HtmlBlockKind.table, rows: rows));
      }
      continue;
    }
    if (inner.isNotEmpty) {
      _emitTextAndNestedImages(inner, out);
    }
  }
  if (cursor < cleaned.length) {
    final trailing = cleaned.substring(cursor).trim();
    _emitTextAndNestedImages(trailing, out);
  }

  if (out.isEmpty) {
    out.add(_HtmlBlock(kind: _HtmlBlockKind.paragraph, rawInnerHtml: cleaned));
  }
  return out;
}

String _stripHtmlTags(String s) => s.replaceAll(RegExp(r'<[^>]+>'), '').trim();

String _decodeHtmlEntities(String input) {
  if (!input.contains('&')) {
    return input;
  }
  return input
      .replaceAll('&nbsp;', ' ')
      .replaceAll('&amp;', '&')
      .replaceAll('&lt;', '<')
      .replaceAll('&gt;', '>')
      .replaceAll('&quot;', '"')
      .replaceAll('&#39;', "'")
      .replaceAll('&apos;', "'")
      .replaceAllMapped(RegExp(r'&#x([0-9a-fA-F]+);'), (m) {
        final code = int.tryParse(m.group(1) ?? '', radix: 16);
        return code != null ? String.fromCharCode(code) : m.group(0)!;
      })
      .replaceAllMapped(RegExp(r'&#([0-9]+);'), (m) {
        final code = int.tryParse(m.group(1) ?? '');
        return code != null ? String.fromCharCode(code) : m.group(0)!;
      });
}

final class _PlatformHtmlWebView extends StatefulWidget {
  const _PlatformHtmlWebView({
    required this.controller,
    required this.config,
    this.onLinkTap,
    this.onImageLongPress,
  });

  final WebViewController controller;
  final HtmlEmbedConfig config;
  final void Function(String href)? onLinkTap;
  final void Function(String src, String alt)? onImageLongPress;

  @override
  State<_PlatformHtmlWebView> createState() => _PlatformHtmlWebViewState();
}

const String _kHtmlImageLongPressChannel = 'AetherHtmlImageLongPress';

String _generateImageLongPressToken() {
  final rng = math.Random.secure();
  final bytes = List<int>.generate(16, (_) => rng.nextInt(256));
  return bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();
}

String _buildHtmlImageLongPressScript(String token) {
  final quotedToken = jsonEncode(token);
  return '''
(function(tok){
  if (window.__aeImgLpInstalled) return;
  var ch = window.AetherHtmlImageLongPress;
  if (!ch || typeof ch.postMessage !== 'function') return;
  window.__aeImgLpInstalled = true;
  var timer = null, sx = 0, sy = 0, lastTouchAt = 0;
  function clear() { if (timer) { clearTimeout(timer); timer = null; } }
  function findImg(t) {
    while (t && t.nodeType === 1) {
      if (String(t.tagName || '').toUpperCase() === 'IMG') return t;
      t = t.parentElement;
    }
    return null;
  }
  function emit(img) {
    var src = (img.getAttribute('src') || img.currentSrc || img.src || '').trim();
    if (!src) return;
    ch.postMessage(JSON.stringify({token: tok, src: src, alt: img.getAttribute('alt') || ''}));
  }
  document.addEventListener('contextmenu', function(e) {
    var img = findImg(e.target);
    if (!img) return;
    clear();
    if (Date.now() - lastTouchAt < 600) { e.preventDefault(); return; }
    e.preventDefault();
    emit(img);
  }, true);
  document.addEventListener('touchstart', function(e) {
    if (!e.touches || e.touches.length !== 1) { clear(); return; }
    var img = findImg(e.target);
    if (!img) { clear(); return; }
    clear();
    sx = e.touches[0].clientX;
    sy = e.touches[0].clientY;
    timer = setTimeout(function() {
      timer = null;
      lastTouchAt = Date.now();
      emit(img);
    }, 500);
  }, {capture: true, passive: true});
  document.addEventListener('touchmove', function(e) {
    if (!timer) return;
    if (!e.touches || e.touches.length !== 1) { clear(); return; }
    var dx = e.touches[0].clientX - sx, dy = e.touches[0].clientY - sy;
    if (dx * dx + dy * dy > 100) { clear(); }
  }, {capture: true, passive: true});
  document.addEventListener('touchend', clear, {capture: true, passive: true});
  document.addEventListener('touchcancel', clear, {capture: true, passive: true});
})($quotedToken);
''';
}

final class _PlatformHtmlWebViewState extends State<_PlatformHtmlWebView> {
  final EmbedParamsDelivery _embedParamsDelivery = EmbedParamsDelivery();
  final String _imageLongPressToken = _generateImageLongPressToken();
  bool _imageLongPressChannelRegistered = false;

  String get _pageKey => widget.config.htmlSource.isNotEmpty
      ? 'srcdoc:${widget.config.htmlSource}'
      : 'url:${widget.config.url}';

  @override
  void initState() {
    super.initState();
    _configureController(initialLoad: true);
  }

  @override
  void didUpdateWidget(covariant _PlatformHtmlWebView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.controller, widget.controller)) {
      _imageLongPressChannelRegistered = false;
      _configureController(initialLoad: true);
      return;
    }
    if ((oldWidget.onImageLongPress == null) !=
        (widget.onImageLongPress == null)) {
      _syncImageLongPressChannel();
      if (widget.onImageLongPress != null &&
          widget.config.sandbox.allowScripts) {
        unawaited(
          widget.controller.runJavaScript(
            _buildHtmlImageLongPressScript(_imageLongPressToken),
          ),
        );
      }
    }
    final contentChanged =
        oldWidget.config.htmlSource != widget.config.htmlSource ||
        oldWidget.config.url != widget.config.url;
    if (contentChanged) {
      _loadContent();
      return;
    }

    if (widget.config.sandbox.allowScripts) {
      final updateScript = _embedParamsDelivery.scriptToDeliverOnUpdate(
        _pageKey,
        widget.config.embedParamsScript,
      );
      if (updateScript != null) {
        unawaited(widget.controller.runJavaScript(updateScript));
      }
    }
  }

  void _syncImageLongPressChannel() {
    if (widget.onImageLongPress != null && !_imageLongPressChannelRegistered) {
      _imageLongPressChannelRegistered = true;
      unawaited(
        widget.controller.addJavaScriptChannel(
          _kHtmlImageLongPressChannel,
          onMessageReceived: (message) {
            final cb = widget.onImageLongPress;
            if (cb == null) return;
            try {
              final decoded = jsonDecode(message.message);
              if (decoded is Map<String, Object?>) {
                if (decoded['token'] != _imageLongPressToken) return;
                final rawSrc = decoded['src'];
                final rawAlt = decoded['alt'];
                if (rawSrc is! String) return;
                final src = rawSrc.trim();
                final alt = rawAlt is String ? rawAlt : '';
                if (isSafeAetherHtmlImageUrl(src)) {
                  cb(src, alt);
                }
              }
            } on FormatException {
              // Ignore malformed payloads from embedded pages.
            }
          },
        ),
      );
    } else if (widget.onImageLongPress == null &&
        _imageLongPressChannelRegistered) {
      _imageLongPressChannelRegistered = false;
      unawaited(
        widget.controller.removeJavaScriptChannel(_kHtmlImageLongPressChannel),
      );
    }
  }

  void _configureController({required bool initialLoad}) {
    _syncImageLongPressChannel();
    unawaited(
      widget.controller.setNavigationDelegate(
        NavigationDelegate(
          onPageStarted: (url) {
            if (!isAllowedAetherHtmlNavigation(url)) {
              return;
            }
            if (widget.onLinkTap != null &&
                url != widget.config.url &&
                !url.startsWith('about:') &&
                !url.startsWith('data:')) {
              widget.onLinkTap!(url);
            }
          },
          onPageFinished: (_) {
            if (!widget.config.sandbox.allowScripts) {
              return;
            }
            if (widget.onImageLongPress != null) {
              unawaited(
                widget.controller.runJavaScript(
                  _buildHtmlImageLongPressScript(_imageLongPressToken),
                ),
              );
            }
            final script = _embedParamsDelivery.scriptToDeliverOnLoad(
              _pageKey,
              widget.config.embedParamsScript,
            );
            if (script != null) {
              unawaited(widget.controller.runJavaScript(script));
            }
          },
        ),
      ),
    );
    if (initialLoad) {
      _loadContent();
    }
  }

  void _loadContent() {
    if (widget.config.htmlSource.isNotEmpty) {
      unawaited(
        widget.controller.loadHtmlString(
          wrapAetherSrcDocHtml(widget.config.htmlSource),
        ),
      );
      return;
    }
    if (widget.config.url.isNotEmpty &&
        isAllowedAetherHtmlNavigation(widget.config.url)) {
      unawaited(widget.controller.loadRequest(Uri.parse(widget.config.url)));
    }
  }

  @override
  Widget build(BuildContext context) {
    return WebViewWidget(controller: widget.controller);
  }
}
