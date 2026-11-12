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

/// Untrusted route security policy: canonical URL normalization, `allowedRpc`
/// glob matching, destination blocklists, resource invalidation scoping, and
/// numeric duration clamping (matching `SecurityPolicy.swift` and Android's
/// `SecurityPolicy.kt`).
library;

import '../state/observable_state_store.dart';

/// Shared security limits enforced on untrusted SDUI / GenUI routes.
abstract final class SecurityConstants {
  static const int maxRecursionDepthTrusted = 16;
  static const int maxRecursionDepthUntrusted = 3;
  static const int maxActionBatchTrusted = 64;
  static const int maxActionBatchUntrusted = 8;
  static const int minDelayMsUntrusted = 50;
  static const int maxSleepMsUntrusted = 10000;
  static const int maxSleepMsTrusted = 30000;
  static const int maxTimerMs = 86400000;
  static const int maxLoopIterations = 10000;
  static const String sandboxPrefix = 'sandbox.';
  static const int maxClipboardSize = 10000;
  static const List<String> defaultBlockedHostRoutes = <String>[
    '/settings*',
    '/admin*',
    '/account*',
    '/debug*',
  ];
}

/// Clamps a layout- or script-supplied millisecond duration into
/// `[minMs, maxMs]`, mapping `NaN` and infinities to `minMs`.
int clampedMilliseconds(
  num value, {
  int minMs = 0,
  int maxMs = SecurityConstants.maxTimerMs,
}) {
  final asDouble = value.toDouble();
  if (!asDouble.isFinite) {
    return minMs;
  }
  final clamped = asDouble.clamp(minMs.toDouble(), maxMs.toDouble());
  return clamped.toInt();
}

/// Canonicalized URL / route path used for security policy comparisons so
/// percent-encoded dot segments (`%2e%2e`), backslashes, and duplicate slashes
/// cannot bypass path allowlists or blocklists.
final class NormalizedRoute {
  NormalizedRoute._({
    required this.scheme,
    required this.host,
    required this.port,
    required this.path,
    required this.isMalformed,
  });

  factory NormalizedRoute.parse(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty) {
      return NormalizedRoute._(
        scheme: null,
        host: null,
        port: null,
        path: '/',
        isMalformed: true,
      );
    }
    for (var i = 0; i < trimmed.length; i++) {
      final code = trimmed.codeUnitAt(i);
      if (code < 0x20 || code == 0x7F) {
        return NormalizedRoute._(
          scheme: null,
          host: null,
          port: null,
          path: '/',
          isMalformed: true,
        );
      }
    }
    if (trimmed.contains('\\')) {
      return NormalizedRoute._(
        scheme: null,
        host: null,
        port: null,
        path: '/',
        isMalformed: true,
      );
    }

    final schemeMatch = RegExp(r'^([a-zA-Z][a-zA-Z0-9+.-]*):')
        .firstMatch(trimmed);
    if (schemeMatch != null && !trimmed.startsWith('//')) {
      final scheme = schemeMatch.group(1)!.toLowerCase();
      if (!webSchemes.contains(scheme)) {
        return NormalizedRoute._(
          scheme: scheme,
          host: null,
          port: null,
          path: '/',
          isMalformed: false,
        );
      }
      final uri = Uri.tryParse(trimmed);
      if (uri == null || !uri.hasAuthority || uri.userInfo.isNotEmpty) {
        return NormalizedRoute._(
          scheme: scheme,
          host: null,
          port: null,
          path: '/',
          isMalformed: true,
        );
      }
      final host = canonicalHost(uri.host);
      if (host.isEmpty) {
        return NormalizedRoute._(
          scheme: scheme,
          host: null,
          port: null,
          path: '/',
          isMalformed: true,
        );
      }
      final decodedPath = _percentDecodePath(uri.path);
      if (decodedPath == null) {
        return NormalizedRoute._(
          scheme: scheme,
          host: host,
          port: uri.hasPort ? uri.port : null,
          path: '/',
          isMalformed: true,
        );
      }
      return NormalizedRoute._(
        scheme: scheme,
        host: host,
        port: uri.hasPort ? uri.port : null,
        path: _normalizePathSegments(decodedPath),
        isMalformed: false,
      );
    }

    if (trimmed.startsWith('//')) {
      return NormalizedRoute._(
        scheme: null,
        host: null,
        port: null,
        path: '/',
        isMalformed: true,
      );
    }

    var pathPart = trimmed;
    final hashIdx = pathPart.indexOf('#');
    if (hashIdx >= 0) {
      pathPart = pathPart.substring(0, hashIdx);
    }
    final queryIdx = pathPart.indexOf('?');
    if (queryIdx >= 0) {
      pathPart = pathPart.substring(0, queryIdx);
    }
    final decodedPath = _percentDecodePath(pathPart);
    if (decodedPath == null) {
      return NormalizedRoute._(
        scheme: null,
        host: null,
        port: null,
        path: '/',
        isMalformed: true,
      );
    }
    return NormalizedRoute._(
      scheme: null,
      host: null,
      port: null,
      path: _normalizePathSegments(decodedPath),
      isMalformed: false,
    );
  }

  static const Set<String> webSchemes = <String>{'http', 'https'};

  final String? scheme;
  final String? host;
  final int? port;
  final String path;
  final bool isMalformed;

  int? get effectivePort => port ?? defaultPort(scheme);

  static int? defaultPort(String? scheme) => switch (scheme) {
    'http' => 80,
    'https' => 443,
    _ => null,
  };

  static String canonicalHost(String rawHost) {
    var h = rawHost.trim().toLowerCase();
    while (h.endsWith('.')) {
      h = h.substring(0, h.length - 1);
    }
    return h;
  }

  bool hasSameOrigin(NormalizedRoute other) =>
      scheme != null &&
      host != null &&
      scheme == other.scheme &&
      host == other.host &&
      effectivePort == other.effectivePort;

  NormalizedRoute withOriginFrom(NormalizedRoute base) => NormalizedRoute._(
    scheme: base.scheme,
    host: base.host,
    port: base.port,
    path: path,
    isMalformed: isMalformed,
  );

  static String? _percentDecodePath(String rawPath) {
    try {
      final decoded = Uri.decodeComponent(rawPath);
      if (decoded.contains('\x00') || decoded.contains('\\')) {
        return null;
      }
      return decoded;
    } on ArgumentError {
      return null;
    }
  }

  static String _normalizePathSegments(String decoded) {
    final segments = <String>[];
    for (final part in decoded.split('/')) {
      if (part.isEmpty || part == '.') {
        continue;
      }
      if (part == '..') {
        if (segments.isNotEmpty) {
          segments.removeLast();
        }
        continue;
      }
      segments.add(part);
    }
    return '/${segments.join('/')}';
  }
}

final Map<String, RegExp> _globCache = <String, RegExp>{};

bool _globMatches(String glob, String text) {
  if (!glob.contains('*')) {
    return glob == text;
  }
  var regex = _globCache[glob];
  if (regex == null) {
    if (_globCache.length >= 256) {
      _globCache.clear();
    }
    final escaped = glob.split('*').map(RegExp.escape).join('.*');
    regex = RegExp('^$escaped\$', dotAll: true);
    _globCache[glob] = regex;
  }
  return regex.hasMatch(text);
}

/// Parsed entry of a route's `allowedRpc` list.
final class RpcAllowPattern {
  const RpcAllowPattern._({
    required this.pattern,
    required this.scheme,
    required this.hostGlob,
    required this.port,
    required this.pathGlob,
  });

  static RpcAllowPattern? tryParse(String raw) {
    final text = raw.trim();
    if (text.isEmpty) {
      return null;
    }
    final sepIdx = text.indexOf('://');
    if (sepIdx < 0) {
      final pathGlob = (text.startsWith('/') || text.startsWith('*'))
          ? text
          : '/$text';
      return RpcAllowPattern._(
        pattern: text,
        scheme: null,
        hostGlob: null,
        port: null,
        pathGlob: pathGlob,
      );
    }
    final schemeText = text.substring(0, sepIdx).toLowerCase();
    String? scheme;
    if (schemeText != '*') {
      if (!NormalizedRoute.webSchemes.contains(schemeText)) {
        return null;
      }
      scheme = schemeText;
    }
    final rest = text.substring(sepIdx + 3);
    final slashIdx = rest.indexOf('/');
    var hostPort = (slashIdx < 0 ? rest : rest.substring(0, slashIdx))
        .toLowerCase();
    if (hostPort.isEmpty || hostPort.contains('@')) {
      return null;
    }
    int? port;
    if (!hostPort.endsWith(']')) {
      final colonIdx = hostPort.lastIndexOf(':');
      if (colonIdx >= 0) {
        final portVal = int.tryParse(hostPort.substring(colonIdx + 1));
        if (portVal == null || portVal < 1 || portVal > 65535) {
          return null;
        }
        port = portVal;
        hostPort = hostPort.substring(0, colonIdx);
      }
    }
    final hostGlob = NormalizedRoute.canonicalHost(hostPort);
    if (hostGlob.isEmpty) {
      return null;
    }
    final pathText = slashIdx < 0 ? '' : rest.substring(slashIdx);
    return RpcAllowPattern._(
      pattern: text,
      scheme: scheme,
      hostGlob: hostGlob,
      port: port,
      pathGlob: pathText.isEmpty ? '/*' : pathText,
    );
  }

  final String pattern;
  final String? scheme;
  final String? hostGlob;
  final int? port;
  final String pathGlob;

  bool matches(NormalizedRoute route, {required bool isSameOrigin}) {
    final hg = hostGlob;
    if (hg != null) {
      final h = route.host;
      if (h == null) {
        return false;
      }
      if (scheme != null && scheme != route.scheme) {
        return false;
      }
      if (!_globMatches(hg, h)) {
        return false;
      }
      final expectedPort = port ?? NormalizedRoute.defaultPort(route.scheme);
      if (route.effectivePort != expectedPort) {
        return false;
      }
    } else if (!isSameOrigin) {
      return false;
    }
    return _globMatches(pathGlob, route.path);
  }
}

/// Whether an untrusted route may call [endpoint] under [allowedRpc] relative
/// to [baseOriginUrl] (defaults to `https://localhost`).
bool isRpcAllowed({
  required String endpoint,
  required List<String> allowedRpc,
  String baseOriginUrl = 'https://localhost',
}) {
  if (allowedRpc.isEmpty) {
    return false;
  }
  final parsed = NormalizedRoute.parse(endpoint);
  if (parsed.isMalformed) {
    return false;
  }
  if (parsed.scheme != null &&
      !NormalizedRoute.webSchemes.contains(parsed.scheme)) {
    return false;
  }
  final base = NormalizedRoute.parse(baseOriginUrl);
  final NormalizedRoute effective;
  final bool isSameOrigin;
  if (parsed.host == null) {
    effective = parsed.withOriginFrom(base);
    isSameOrigin = true;
  } else {
    effective = parsed;
    isSameOrigin = parsed.hasSameOrigin(base);
  }
  for (final raw in allowedRpc) {
    final allow = RpcAllowPattern.tryParse(raw);
    if (allow != null && allow.matches(effective, isSameOrigin: isSameOrigin)) {
      return true;
    }
  }
  return false;
}

final RegExp _allowedTagChars = RegExp(r'^[a-zA-Z0-9_.:*-]+$');
final RegExp _onlyWildcardsOrDots = RegExp(r'^[*.]+$');

/// Whether an untrusted route at [currentRoute] may invalidate [tagPattern].
bool isUntrustedInvalidationAllowed({
  required String tagPattern,
  required String currentRoute,
}) {
  if (tagPattern.isEmpty ||
      _onlyWildcardsOrDots.hasMatch(tagPattern) ||
      !_allowedTagChars.hasMatch(tagPattern)) {
    return false;
  }
  var trimmed = currentRoute;
  while (trimmed.startsWith('/')) {
    trimmed = trimmed.substring(1);
  }
  while (trimmed.endsWith('/')) {
    trimmed = trimmed.substring(0, trimmed.length - 1);
  }
  final cleanRoute = trimmed.replaceAll(RegExp(r'[/.-]'), '_');
  if (cleanRoute.isEmpty) {
    return false;
  }
  bool scopedTo(String prefix) {
    if (!tagPattern.startsWith(prefix)) {
      return false;
    }
    if (tagPattern.length == prefix.length) {
      return true;
    }
    final next = tagPattern[prefix.length];
    return '_.:-'.contains(next);
  }

  return scopedTo(cleanRoute) || scopedTo('route:$cleanRoute');
}

/// Whether [target] is permitted without user confirmation under
/// [blockedHostRoutes] and [allowedDestinations] when [isTrusted] is `false`.
bool isDestinationAllowed({
  required String target,
  required bool isTrusted,
  String baseOriginUrl = 'https://localhost',
  List<String> blockedHostRoutes = SecurityConstants.defaultBlockedHostRoutes,
  List<String> allowedDestinations = const <String>[],
}) {
  if (isTrusted) {
    return true;
  }
  final route = NormalizedRoute.parse(target);
  if (route.isMalformed) {
    return false;
  }
  if (route.scheme != null &&
      !NormalizedRoute.webSchemes.contains(route.scheme)) {
    return false;
  }
  if (route.host != null) {
    final base = NormalizedRoute.parse(baseOriginUrl);
    if (!route.hasSameOrigin(base)) {
      for (final raw in allowedDestinations) {
        final allow = RpcAllowPattern.tryParse(raw);
        if (allow != null && allow.matches(route, isSameOrigin: false)) {
          return true;
        }
      }
      return false;
    }
  }
  final clean = route.path.toLowerCase();
  for (final pattern in blockedHostRoutes) {
    final p = pattern.trim().toLowerCase();
    if (p.endsWith('*')) {
      final prefix = p.substring(0, p.length - 1);
      final trimmedPrefix = prefix.endsWith('/') && prefix.length > 1
          ? prefix.substring(0, prefix.length - 1)
          : prefix;
      if (clean.startsWith(prefix) || clean == trimmedPrefix) {
        return false;
      }
    } else if (clean == p) {
      return false;
    }
  }
  return true;
}

/// Whether [targetUrl] names an in-page `<Route>` already registered in [store].
bool isKnownInPageRoute(StateStore store, String targetUrl) {
  final cleanUrl = targetUrl.startsWith('/')
      ? targetUrl.substring(1)
      : targetUrl;
  return store.getString('_aether_known_routes.$cleanUrl') == 'true' ||
      store.getString('_aether_known_routes./$cleanUrl') == 'true' ||
      store.getString('_aether_route_titles.$cleanUrl') != null ||
      store.getString('_aether_route_titles.$targetUrl') != null;
}
