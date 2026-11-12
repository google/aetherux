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

import 'package:flutter/foundation.dart';

import '../ffi/upb_node.g.dart';
import '../state/observable_state_store.dart';
import '../state/storage_adapter.dart';
import 'action_dispatcher.dart';

// =============================================================================
// Phase 6.1: Authentication, OIDC PKCE, Credential Attachment & Account Reset
// =============================================================================

/// Authentication mode for an endpoint or app (`conformance/STATE_SEMANTICS.md` §22).
enum AuthMode {
  /// No authentication (`0`).
  none(0, 'none'),

  /// Cookie-based authentication (`1`).
  cookie(1, 'cookie'),

  /// Bearer token authentication (`2`).
  bearer(2, 'bearer'),

  /// Session-based authentication (`3`).
  session(3, 'session');

  const AuthMode(this.protoValue, this.wireName);

  /// Protobuf `EndpointAuth` enum number (`0..3`).
  final int protoValue;

  /// Canonical wire spelling (`"none" | "cookie" | "bearer" | "session"`).
  final String wireName;

  /// Whether credentials are enabled (`this != none`).
  bool get isEnabled => this != AuthMode.none;

  /// Parses `"none"`, `"cookie"`, `"bearer"`, or `"session"`.
  static AuthMode? tryParse(String raw) => switch (raw.trim()) {
    'none' => AuthMode.none,
    'cookie' => AuthMode.cookie,
    'bearer' => AuthMode.bearer,
    'session' => AuthMode.session,
    _ => null,
  };

  /// Maps a protobuf `EndpointAuth` integer (`ServerActionCommandPayload.auth`).
  static AuthMode fromProto(int value) => switch (value) {
    1 => AuthMode.cookie,
    2 => AuthMode.bearer,
    3 => AuthMode.session,
    _ => AuthMode.none,
  };
}

/// Request kind evaluated by [AuthPolicy.attachment].
enum AuthRequestKind {
  /// `SERVER_ACTION` command.
  serverAction('server_action'),

  /// Route navigation request to the app's server.
  route('route'),

  /// Layout or component (`X-Aether-LFHs`) request.
  layout('layout'),

  /// Lazy view request.
  lazyView('lazy_view'),

  /// `FETCH_RESOURCE` request.
  resource('resource'),

  /// Push notification register or unregister request.
  notifications('notifications'),

  /// Image, font, or media fetch (never carries credentials).
  media('media'),

  /// `http.fetch` from a sandboxed script (never carries credentials).
  scriptFetch('script_fetch');

  const AuthRequestKind(this.wireName);

  /// Conformance corpus spelling.
  final String wireName;

  /// Parses the snake_case name used in `auth_attachment_corpus.json`.
  static AuthRequestKind? tryParse(String raw) => switch (raw.trim()) {
    'server_action' => AuthRequestKind.serverAction,
    'route' => AuthRequestKind.route,
    'layout' => AuthRequestKind.layout,
    'lazy_view' => AuthRequestKind.lazyView,
    'resource' => AuthRequestKind.resource,
    'notifications' => AuthRequestKind.notifications,
    'media' => AuthRequestKind.media,
    'script_fetch' => AuthRequestKind.scriptFetch,
    _ => null,
  };
}

/// One outgoing client request checked against [AuthPolicy.attachment].
@immutable
final class AuthRequest {
  /// Creates an outgoing request descriptor for credential attachment evaluation.
  const AuthRequest({
    required this.kind,
    required this.url,
    this.appOrigin = '',
    this.endpointAuth = AuthMode.none,
    this.trusted = true,
  });

  /// Request category.
  final AuthRequestKind kind;

  /// Target URL (absolute `http(s)://` URL or `/` server-relative path).
  final String url;

  /// App's own origin (`scheme://host[:port]`).
  final String appOrigin;

  /// `ServerActionParams.auth` for [AuthRequestKind.serverAction].
  final AuthMode endpointAuth;

  /// Whether the active route is trusted.
  final bool trusted;
}

/// Normalized `(scheme, host, port)` origin matching `common/src/app_policy.rs`.
@immutable
final class _ParsedOrigin {
  const _ParsedOrigin({
    required this.scheme,
    required this.host,
    required this.port,
  });

  final String scheme;
  final String host;
  final int port;

  static _ParsedOrigin? tryParse(String raw) {
    final trimmed = raw.trim();
    final sep = trimmed.indexOf('://');
    if (sep <= 0) {
      return null;
    }
    final scheme = trimmed.substring(0, sep).toLowerCase();
    final defaultPort = switch (scheme) {
      'http' => 80,
      'https' => 443,
      _ => -1,
    };
    if (defaultPort < 0) {
      return null;
    }
    final rest = trimmed.substring(sep + 3);
    var end = rest.length;
    for (var i = 0; i < rest.length; i++) {
      final cu = rest.codeUnitAt(i);
      if (cu == 0x2F /* / */ || cu == 0x3F /* ? */ || cu == 0x23 /* # */ ) {
        end = i;
        break;
      }
    }
    final authority = rest.substring(0, end);
    if (authority.isEmpty || authority.contains('@')) {
      return null;
    }
    final lastColon = authority.lastIndexOf(':');
    String host;
    int port;
    if (lastColon > 0 && !authority.substring(lastColon + 1).contains(']')) {
      host = authority.substring(0, lastColon);
      final parsedPort = int.tryParse(authority.substring(lastColon + 1));
      if (parsedPort == null || parsedPort < 0 || parsedPort > 65535) {
        return null;
      }
      port = parsedPort;
    } else {
      host = authority;
      port = defaultPort;
    }
    if (host.isEmpty) {
      return null;
    }
    return _ParsedOrigin(scheme: scheme, host: host.toLowerCase(), port: port);
  }

  @override
  bool operator ==(Object other) =>
      other is _ParsedOrigin &&
      other.scheme == scheme &&
      other.host == host &&
      other.port == port;

  @override
  int get hashCode => Object.hash(scheme, host, port);
}

bool _isValidConfigOrigin(String raw) {
  final trimmed = raw.trim();
  final stripped = trimmed.endsWith('/')
      ? trimmed.substring(0, trimmed.length - 1)
      : trimmed;
  String host;
  if (stripped.startsWith('https://')) {
    host = stripped.substring('https://'.length);
  } else if (stripped.startsWith('http://')) {
    final rest = stripped.substring('http://'.length);
    final name = rest.split(':').first;
    if (name != 'localhost' && name != '127.0.0.1') {
      return false;
    }
    host = rest;
  } else {
    return false;
  }
  return host.isNotEmpty &&
      !host.contains('/') &&
      !host.contains('?') &&
      !host.contains('#') &&
      !host.contains('@') &&
      !host.contains(' ');
}

String _normalizeOriginString(String raw) {
  final trimmed = raw.trim();
  final stripped = trimmed.endsWith('/')
      ? trimmed.substring(0, trimmed.length - 1)
      : trimmed;
  return stripped.toLowerCase();
}

String? _extractEndpointOrigin(String endpoint) {
  final trimmed = endpoint.trim();
  final String schemePrefix;
  if (trimmed.startsWith('https://')) {
    schemePrefix = 'https://';
  } else if (trimmed.startsWith('http://')) {
    schemePrefix = 'http://';
  } else {
    return null;
  }
  final rest = trimmed.substring(schemePrefix.length);
  var slashIdx = rest.length;
  for (var i = 0; i < rest.length; i++) {
    final cu = rest.codeUnitAt(i);
    if (cu == 0x2F /* / */ || cu == 0x3F /* ? */ || cu == 0x23 /* # */ ) {
      slashIdx = i;
      break;
    }
  }
  final origin = trimmed.substring(0, schemePrefix.length + slashIdx);
  return _isValidConfigOrigin(origin) ? _normalizeOriginString(origin) : null;
}

/// Validated `auth` credential attachment policy (`STATE_SEMANTICS.md` §22 rule 1).
@immutable
final class AuthPolicy {
  /// Creates an [AuthPolicy] with default [mode] and allowed [origins].
  const AuthPolicy({
    this.mode = AuthMode.none,
    this.origins = const <String>[],
    this.loginRoute = defaultLoginRoute,
    this.oidc,
  });

  /// Default sign-in route when `auth.login_route` is omitted.
  static const String defaultLoginRoute = '/login';

  /// Default app credential mode (`auth.mode`).
  final AuthMode mode;

  /// Lowercased, sorted, deduplicated additional origins permitted to receive credentials.
  final List<String> origins;

  /// Unauthenticated redirect route (`errors.401` or `auth.login_route`, default `/login`).
  final String loginRoute;

  /// Optional OIDC + PKCE (`S256`) configuration (`auth.oidc`).
  final OidcConfig? oidc;

  /// Whether credentials are enabled on the app default or any origin.
  bool get isEnabled => mode.isEnabled || origins.isNotEmpty;

  /// Parses and validates `auth`, `endpoints`, and `notifications` from an
  /// `aether_app_config.json` map, matching `common/src/auth.rs` (`AuthPolicy::from_app_config`).
  ///
  /// Throws a [FormatException] whose message names the offending config key when malformed.
  factory AuthPolicy.fromAppConfig(Map<String, Object?> config) {
    Never fail(String msg) => throw FormatException(msg);

    const invalidAuthMsg =
        '`auth` must be "none", "cookie", "bearer", "session", a boolean, or an object with `mode`';

    AuthMode parseMode(String s) =>
        AuthMode.tryParse(s) ?? fail(invalidAuthMsg);
    AuthMode fromBool(bool b) => b ? AuthMode.session : AuthMode.none;

    var mode = AuthMode.none;
    final origins = <String>[];
    var loginRoute = defaultLoginRoute;
    OidcConfig? oidc;

    final rawAuth = config['auth'];
    if (rawAuth == null) {
      // Closed default.
    } else if (rawAuth is bool) {
      mode = fromBool(rawAuth);
    } else if (rawAuth is String) {
      mode = parseMode(rawAuth);
    } else if (rawAuth is Map) {
      oidc = OidcConfig.fromAuthObject(rawAuth);
      if (rawAuth.containsKey('mode')) {
        final rawMode = rawAuth['mode'];
        if (rawMode is! String) {
          fail(invalidAuthMsg);
        }
        mode = parseMode(rawMode);
      } else if (rawAuth.containsKey('enabled')) {
        final rawEnabled = rawAuth['enabled'];
        if (rawEnabled is! bool) {
          fail(invalidAuthMsg);
        }
        mode = fromBool(rawEnabled);
      } else if (oidc != null) {
        mode = AuthMode.bearer;
      } else if (rawAuth.containsKey('login_route')) {
        mode = AuthMode.none;
      } else {
        fail(invalidAuthMsg);
      }

      if (rawAuth.containsKey('login_route')) {
        final rawLogin = rawAuth['login_route'];
        if (rawLogin is! String) {
          fail('`auth.login_route` must be an app route path');
        }
        final trimmed = rawLogin.trim();
        final valid =
            trimmed.startsWith('/') &&
            trimmed.length > 1 &&
            !trimmed.startsWith('//') &&
            !trimmed.contains('?') &&
            !trimmed.contains('#') &&
            !trimmed.contains(' ') &&
            !trimmed.contains(r'\') &&
            !trimmed.contains('://');
        if (!valid) {
          fail(
            '`auth.login_route` must be an app route path such as "/signin" (got $rawLogin)',
          );
        }
        loginRoute = trimmed;
      }

      final rawOrigins = rawAuth['origins'];
      if (rawOrigins != null) {
        if (rawOrigins is! List) {
          fail('`auth.origins` must be a list of origins');
        }
        for (final item in rawOrigins) {
          if (item is! String || !_isValidConfigOrigin(item)) {
            fail(
              '`auth.origins` entry $item must be an origin such as "https://api.example.com"',
            );
          }
          origins.add(_normalizeOriginString(item));
        }
      }
    } else {
      fail(invalidAuthMsg);
    }

    // Collect `endpoints.routes` origins whose resolved `auth` is enabled.
    var defaultEndpointAuth = mode;
    final rawEndpoints = config['endpoints'];
    if (rawEndpoints is Map) {
      final rawDefault = rawEndpoints['default'];
      if (rawDefault is Map && rawDefault['auth'] is String) {
        final parsed = AuthMode.tryParse(rawDefault['auth'] as String);
        if (parsed == null) {
          fail('`endpoints.default.auth` is invalid');
        }
        defaultEndpointAuth = parsed;
      }
      final rawRoutes = rawEndpoints['routes'];
      if (rawRoutes is Map) {
        for (final entry in rawRoutes.entries) {
          final rule = entry.value;
          if (rule is! Map) {
            continue;
          }
          var routeAuth = defaultEndpointAuth;
          if (rule['auth'] is String) {
            final parsed = AuthMode.tryParse(rule['auth'] as String);
            if (parsed == null) {
              fail('`endpoints.routes.auth` is invalid');
            }
            routeAuth = parsed;
          }
          final origin = rule['origin'];
          if (routeAuth.isEnabled && origin is String) {
            if (!_isValidConfigOrigin(origin)) {
              fail('`endpoints.routes.origin` is invalid: $origin');
            }
            origins.add(_normalizeOriginString(origin));
          }
        }
      }
    }

    // When `mode` is enabled, include custom origins from `notifications`.
    if (mode.isEnabled) {
      final notifications = NotificationsPolicy.fromAppConfig(config);
      origins.addAll(notifications.authOrigins);
    }

    final errors = config['errors'];
    if (errors is Map && errors['401'] is String) {
      final err401 = (errors['401'] as String).trim();
      if (err401.startsWith('/')) {
        loginRoute = err401;
      }
    }

    final uniqueOrigins = origins.toSet().toList()..sort();
    return AuthPolicy(
      mode: mode,
      origins: List<String>.unmodifiable(uniqueOrigins),
      loginRoute: loginRoute,
      oidc: oidc,
    );
  }

  /// Determines which credentials [request] carries ([AuthMode.none] when none).
  AuthMode attachment(AuthRequest request) {
    final effectiveMode = switch (request.kind) {
      AuthRequestKind.serverAction => request.endpointAuth,
      AuthRequestKind.route ||
      AuthRequestKind.layout ||
      AuthRequestKind.lazyView ||
      AuthRequestKind.resource ||
      AuthRequestKind.notifications => mode,
      AuthRequestKind.media || AuthRequestKind.scriptFetch => AuthMode.none,
    };
    if (!effectiveMode.isEnabled || !request.trusted) {
      return AuthMode.none;
    }
    return _originAllowed(request.url, request.appOrigin)
        ? effectiveMode
        : AuthMode.none;
  }

  bool _originAllowed(String url, String appOrigin) {
    final trimmed = url.trim();
    if (trimmed.startsWith('/') && !trimmed.startsWith('//')) {
      return true;
    }
    final targetOrigin = _ParsedOrigin.tryParse(trimmed);
    if (targetOrigin == null) {
      return false;
    }
    final appParsed = _ParsedOrigin.tryParse(appOrigin);
    if (appParsed != null && appParsed == targetOrigin) {
      return true;
    }
    for (final allowed in origins) {
      final parsedAllowed = _ParsedOrigin.tryParse(allowed);
      if (parsedAllowed != null && parsedAllowed == targetOrigin) {
        return true;
      }
    }
    return false;
  }
}

/// OIDC / OAuth 2.0 Authorization Code + PKCE (`S256`) configuration (`auth.oidc`).
@immutable
final class OidcConfig {
  /// Creates an [OidcConfig].
  const OidcConfig({
    required this.issuer,
    required this.clientId,
    required this.redirectUri,
    this.scopes = const <String>['openid', 'profile', 'email'],
  });

  /// OIDC issuer base URL without trailing `/`.
  final String issuer;

  /// OAuth 2.0 client identifier.
  final String clientId;

  /// Requested OAuth scopes.
  final List<String> scopes;

  /// Registered redirect URI.
  final String redirectUri;

  /// Parses `auth.oidc` from a parsed `auth` map.
  static OidcConfig? fromAuthObject(Map<Object?, Object?> authObj) {
    final raw = authObj['oidc'];
    if (raw == null) {
      return null;
    }
    if (raw is! Map) {
      throw const FormatException(
        '`auth.oidc` must be an object with `issuer`, `client_id`, and `redirect_uri`',
      );
    }
    final rawIssuer = raw['issuer'];
    final issuerTrimmed = rawIssuer is String ? rawIssuer.trim() : '';
    if (!issuerTrimmed.startsWith('https://') &&
        !issuerTrimmed.startsWith('http://localhost')) {
      throw const FormatException(
        '`auth.oidc.issuer` must be an `https://` URL (or `http://localhost` for dev)',
      );
    }
    final issuer = issuerTrimmed.endsWith('/')
        ? issuerTrimmed.substring(0, issuerTrimmed.length - 1)
        : issuerTrimmed;
    final clientId = raw['client_id'] is String
        ? (raw['client_id'] as String).trim()
        : '';
    if (clientId.isEmpty) {
      throw const FormatException(
        '`auth.oidc.client_id` must be a non-empty string',
      );
    }
    final redirectUri = raw['redirect_uri'] is String
        ? (raw['redirect_uri'] as String).trim()
        : '';
    if (redirectUri.isEmpty) {
      throw const FormatException(
        '`auth.oidc.redirect_uri` must be a non-empty string',
      );
    }
    var scopes = const <String>['openid', 'profile', 'email'];
    final rawScopes = raw['scopes'];
    if (rawScopes != null) {
      if (rawScopes is! List) {
        throw const FormatException(
          '`auth.oidc.scopes` must be a list of strings',
        );
      }
      final parsed = <String>[];
      for (final item in rawScopes) {
        final s = item is String ? item.trim() : '';
        if (s.isEmpty) {
          throw const FormatException(
            '`auth.oidc.scopes` entries must be non-empty strings',
          );
        }
        parsed.add(s);
      }
      if (parsed.isEmpty) {
        throw const FormatException('`auth.oidc.scopes` must not be empty');
      }
      scopes = List<String>.unmodifiable(parsed);
    }
    return OidcConfig(
      issuer: issuer,
      clientId: clientId,
      redirectUri: redirectUri,
      scopes: scopes,
    );
  }

  /// Builds an OAuth 2.0 Authorization Code + PKCE (`S256`) URL against `{issuer}/authorize`.
  String authorizationUrl({
    required String codeVerifier,
    required String state,
    String? loginHint,
  }) {
    final challenge = pkceCodeChallengeS256(codeVerifier);
    final scopeStr = scopes.join(' ');
    final base = issuer.endsWith('/')
        ? issuer.substring(0, issuer.length - 1)
        : issuer;
    final buffer = StringBuffer(base)
      ..write('/authorize?response_type=code&client_id=')
      ..write(_urlEncodeComponent(clientId))
      ..write('&redirect_uri=')
      ..write(_urlEncodeComponent(redirectUri))
      ..write('&scope=')
      ..write(_urlEncodeComponent(scopeStr))
      ..write('&code_challenge=')
      ..write(_urlEncodeComponent(challenge))
      ..write('&code_challenge_method=S256&state=')
      ..write(_urlEncodeComponent(state));
    final trimmedHint = loginHint?.trim() ?? '';
    if (trimmedHint.isNotEmpty) {
      buffer
        ..write('&login_hint=')
        ..write(_urlEncodeComponent(trimmedHint));
    }
    return buffer.toString();
  }

  /// Computes RFC 7636 PKCE `S256` code challenge (`BASE64URL-ENCODE(SHA256(ASCII(verifier)))`).
  static String pkceCodeChallengeS256(String codeVerifier) {
    final digest = _sha256Bytes(utf8.encode(codeVerifier));
    return base64UrlEncode(digest).replaceAll('=', '');
  }
}

String _urlEncodeComponent(String input) {
  final bytes = utf8.encode(input);
  final out = StringBuffer();
  for (final b in bytes) {
    final isAlnum =
        (b >= 0x30 && b <= 0x39) ||
        (b >= 0x41 && b <= 0x5A) ||
        (b >= 0x61 && b <= 0x7A);
    if (isAlnum ||
        b == 0x2D /* - */ ||
        b == 0x5F /* _ */ ||
        b == 0x2E /* . */ ||
        b == 0x7E /* ~ */ ) {
      out.writeCharCode(b);
    } else {
      out
        ..write('%')
        ..write(b.toRadixString(16).padLeft(2, '0').toUpperCase());
    }
  }
  return out.toString();
}

List<int> _sha256Bytes(List<int> data) {
  const k = <int>[
    0x428a2f98,
    0x71374491,
    0xb5c0fbcf,
    0xe9b5dba5,
    0x3956c25b,
    0x59f111f1,
    0x923f82a4,
    0xab1c5ed5,
    0xd807aa98,
    0x12835b01,
    0x243185be,
    0x550c7dc3,
    0x72be5d74,
    0x80deb1fe,
    0x9bdc06a7,
    0xc19bf174,
    0xe49b69c1,
    0xefbe4786,
    0x0fc19dc6,
    0x240ca1cc,
    0x2de92c6f,
    0x4a7484aa,
    0x5cb0a9dc,
    0x76f988da,
    0x983e5152,
    0xa831c66d,
    0xb00327c8,
    0xbf597fc7,
    0xc6e00bf3,
    0xd5a79147,
    0x06ca6351,
    0x14292967,
    0x27b70a85,
    0x2e1b2138,
    0x4d2c6dfc,
    0x53380d13,
    0x650a7354,
    0x766a0abb,
    0x81c2c92e,
    0x92722c85,
    0xa2bfe8a1,
    0xa81a664b,
    0xc24b8b70,
    0xc76c51a3,
    0xd192e819,
    0xd6990624,
    0xf40e3585,
    0x106aa070,
    0x19a4c116,
    0x1e376c08,
    0x2748774c,
    0x34b0bcb5,
    0x391c0cb3,
    0x4ed8aa4a,
    0x5b9cca4f,
    0x682e6ff3,
    0x748f82ee,
    0x78a5636f,
    0x84c87814,
    0x8cc70208,
    0x90befffa,
    0xa4506ceb,
    0xbef9a3f7,
    0xc67178f2,
  ];
  final state = <int>[
    0x6a09e667,
    0xbb67ae85,
    0x3c6ef372,
    0xa54ff53a,
    0x510e527f,
    0x9b05688c,
    0x1f83d9ab,
    0x5be0cd19,
  ];
  int rotr32(int x, int n) =>
      ((x & 0xFFFFFFFF) >>> n) | ((x << (32 - n)) & 0xFFFFFFFF);
  int add32(int a, int b) => (a + b) & 0xFFFFFFFF;

  final bitLen = data.length * 8;
  final msg = <int>[...data, 0x80];
  while ((msg.length + 8) % 64 != 0) {
    msg.add(0);
  }
  for (var shift = 56; shift >= 0; shift -= 8) {
    msg.add((bitLen >>> shift) & 0xFF);
  }
  final w = List<int>.filled(64, 0);
  for (var offset = 0; offset < msg.length; offset += 64) {
    for (var i = 0; i < 16; i++) {
      final j = offset + i * 4;
      w[i] =
          ((msg[j] & 0xFF) << 24) |
          ((msg[j + 1] & 0xFF) << 16) |
          ((msg[j + 2] & 0xFF) << 8) |
          (msg[j + 3] & 0xFF);
    }
    for (var i = 16; i < 64; i++) {
      final s0 =
          rotr32(w[i - 15], 7) ^
          rotr32(w[i - 15], 18) ^
          ((w[i - 15] & 0xFFFFFFFF) >>> 3);
      final s1 =
          rotr32(w[i - 2], 17) ^
          rotr32(w[i - 2], 19) ^
          ((w[i - 2] & 0xFFFFFFFF) >>> 10);
      w[i] = add32(add32(add32(w[i - 16], s0), w[i - 7]), s1);
    }
    var a = state[0];
    var b = state[1];
    var c = state[2];
    var d = state[3];
    var e = state[4];
    var f = state[5];
    var g = state[6];
    var h = state[7];
    for (var i = 0; i < 64; i++) {
      final s1 = rotr32(e, 6) ^ rotr32(e, 11) ^ rotr32(e, 25);
      final ch = (e & f) ^ ((~e & 0xFFFFFFFF) & g);
      final temp1 = add32(add32(add32(add32(h, s1), ch), k[i]), w[i]);
      final s0 = rotr32(a, 2) ^ rotr32(a, 13) ^ rotr32(a, 22);
      final maj = (a & b) ^ (a & c) ^ (b & c);
      final temp2 = add32(s0, maj);
      h = g;
      g = f;
      f = e;
      e = add32(d, temp1);
      d = c;
      c = b;
      b = a;
      a = add32(temp1, temp2);
    }
    state[0] = add32(state[0], a);
    state[1] = add32(state[1], b);
    state[2] = add32(state[2], c);
    state[3] = add32(state[3], d);
    state[4] = add32(state[4], e);
    state[5] = add32(state[5], f);
    state[6] = add32(state[6], g);
    state[7] = add32(state[7], h);
  }
  final out = <int>[];
  for (final word in state) {
    out
      ..add((word >>> 24) & 0xFF)
      ..add((word >>> 16) & 0xFF)
      ..add((word >>> 8) & 0xFF)
      ..add(word & 0xFF);
  }
  return out;
}

/// Account metadata published to `sys.auth.account` and `sys.auth.accounts` (`STATE_SEMANTICS.md` §22).
@immutable
final class AuthAccountInfo {
  /// Creates an account profile descriptor.
  const AuthAccountInfo({
    required this.id,
    this.displayName,
    this.email,
    this.avatarUrl,
  });

  /// Stable opaque account identifier.
  final String id;

  /// Human-readable display name.
  final String? displayName;

  /// Account email address.
  final String? email;

  /// Account avatar image URL.
  final String? avatarUrl;

  /// Serializes this account into the JSON shape consumed by `core/src/auth_state.rs`.
  Map<String, Object?> toJson() => <String, Object?>{
    'id': id,
    'displayName': displayName,
    'email': email,
    'avatarUrl': avatarUrl,
  };
}

/// Snapshot of the host credential provider's authentication state (`STATE_SEMANTICS.md` §22).
@immutable
final class AuthSnapshot {
  /// Creates an authentication snapshot.
  const AuthSnapshot({
    required this.status,
    this.account,
    this.accounts = const <AuthAccountInfo>[],
  });

  /// `"signed_in" | "signed_out" | "loading" | "refreshing"`.
  final String status;

  /// Active account when [status] is `"signed_in"`.
  final AuthAccountInfo? account;

  /// All signed-in accounts on the device.
  final List<AuthAccountInfo> accounts;

  /// Serializes this snapshot into the JSON shape consumed by `applyAuthSnapshotJson`.
  Map<String, Object?> toJson() => <String, Object?>{
    'status': status,
    'account': account?.toJson(),
    'accounts': accounts.map((a) => a.toJson()).toList(growable: false),
  };
}

/// Host credential provider interface (`STATE_SEMANTICS.md` §22).
///
/// Tokens never enter `StateStore`, CEL, scripts, or `$event`; they are
/// returned only through [authorizationHeaders] when [AuthPolicy.attachment]
/// approves an outgoing request.
abstract interface class CredentialProvider {
  /// Current authentication snapshot.
  AuthSnapshot get currentSnapshot;

  /// Stream of authentication snapshot updates.
  Stream<AuthSnapshot> get snapshots;

  /// Returns HTTP headers (e.g. `Authorization: Bearer ...` or `Cookie`) for [mode].
  Future<Map<String, String>> authorizationHeaders(AuthMode mode);

  /// Performs `AuthParams.Op.SIGN_IN` (`0`). Returns `null` on success or an `$event.error` code.
  Future<String?> signIn({String loginHint = ''});

  /// Performs `AuthParams.Op.SIGN_OUT` (`1`). Returns `null` on success or an `$event.error` code.
  Future<String?> signOut();

  /// Performs `AuthParams.Op.SWITCH_ACCOUNT` (`2`). Returns `null` on success or an `$event.error` code.
  Future<String?> switchAccount({String accountId = ''});

  /// Performs `AuthParams.Op.REFRESH` (`3`). Returns `null` on success or an `$event.error` code.
  Future<String?> refresh();
}

/// Coordinates `sys.auth.*` state, account-change resets, storage namespace re-keying,
/// `COMMAND_TYPE_AUTH` dispatch, credential header attachment, and single-flight 401 refresh.
final class AuthManager {
  /// Creates an [AuthManager] bound to [stateStore].
  AuthManager({
    required this.stateStore,
    this.policy = const AuthPolicy(),
    this.credentialProvider,
    this.offlineQueue,
    this.onNavigateLoginRoute,
    this.layoutCachePtr = 0,
  }) {
    final provider = credentialProvider;
    if (provider != null) {
      applySnapshot(provider.currentSnapshot);
      _subscription = provider.snapshots.listen(applySnapshot);
    }
  }

  /// Reactive state store receiving `sys.auth.*` updates and namespace switches.
  final StateStore stateStore;

  /// Credential attachment policy.
  final AuthPolicy policy;

  /// Optional host credential provider.
  final CredentialProvider? credentialProvider;

  /// Optional offline action queue notified when the active account changes.
  OfflineQueue? offlineQueue;

  /// Optional callback invoked when an unauthenticated navigation or failed 401 refresh
  /// redirects to [AuthPolicy.loginRoute].
  final void Function(String loginRoute)? onNavigateLoginRoute;

  /// Optional native `LayoutCache` pointer cleared on account switch.
  int layoutCachePtr;

  StreamSubscription<AuthSnapshot>? _subscription;
  Future<String?>? _inFlightRefresh;

  /// Applies [snapshot] to [stateStore] (`sys.auth.*`), resetting account-scoped
  /// state and re-keying `storage.*` when the active account changes.
  ///
  /// Returns `true` when the active account changed.
  bool applySnapshot(AuthSnapshot snapshot) {
    return applySnapshotJson(jsonEncode(snapshot.toJson()));
  }

  /// Applies a raw JSON auth snapshot (`conformance/testdata/auth_account_reset_corpus.json`).
  bool applySnapshotJson(String snapshotJson) {
    final changed = stateStore.applyAuthSnapshotJson(
      snapshotJson,
      layoutCachePtr: layoutCachePtr,
    );
    offlineQueue?.onAuthStateChanged(
      status: stateStore.getString('sys.auth.status') ?? 'signed_out',
      accountId: stateStore.getString('sys.auth.account.id') ?? '',
    );
    return changed;
  }

  /// Marks `sys.auth.status = "signed_out"` on an unrecovered 401 without wiping
  /// the current account's storage namespace (`STATE_SEMANTICS.md` §22 rule 3).
  void markSignedOut() {
    stateStore.markAuthSignedOut();
  }

  /// Wires this manager into [dispatcher]'s `authHandler`.
  void bindToDispatcher(ActionDispatcher dispatcher) {
    dispatcher.authHandler = handleAuthCommand;
  }

  /// Handles `COMMAND_TYPE_AUTH` (`op`: `0=SIGN_IN, 1=SIGN_OUT, 2=SWITCH_ACCOUNT, 3=REFRESH`).
  Future<String?> handleAuthCommand({
    required int op,
    required String accountId,
    required String loginHint,
  }) async {
    final provider = credentialProvider;
    if (provider == null) {
      return 'unavailable';
    }
    return switch (op) {
      0 => provider.signIn(loginHint: loginHint),
      1 => provider.signOut(),
      2 => provider.switchAccount(accountId: accountId),
      3 => _refreshSingleFlight(provider),
      _ => Future<String?>.value('unsupported_op'),
    };
  }

  Future<String?> _refreshSingleFlight(CredentialProvider provider) {
    final existing = _inFlightRefresh;
    if (existing != null) {
      return existing;
    }
    final future = () async {
      try {
        return await provider.refresh();
      } finally {
        _inFlightRefresh = null;
      }
    }();
    _inFlightRefresh = future;
    return future;
  }

  /// Returns credential headers for [request] when [policy] attaches credentials.
  Future<Map<String, String>> headersForRequest(AuthRequest request) async {
    final mode = policy.attachment(request);
    if (!mode.isEnabled) {
      return const <String, String>{};
    }
    final provider = credentialProvider;
    if (provider == null) {
      return const <String, String>{};
    }
    return provider.authorizationHeaders(mode);
  }

  /// Executes an authenticated request with single-flight 401 refresh-and-retry
  /// (`STATE_SEMANTICS.md` §22 rule 2).
  Future<({int statusCode, T response})> executeWith401Retry<T>({
    required AuthRequest request,
    required Future<({int statusCode, T response})> Function(
      Map<String, String> authHeaders,
    )
    send,
  }) async {
    final mode = policy.attachment(request);
    final initialHeaders = mode.isEnabled && credentialProvider != null
        ? await credentialProvider!.authorizationHeaders(mode)
        : const <String, String>{};
    final first = await send(initialHeaders);
    if (first.statusCode != 401 ||
        !mode.isEnabled ||
        credentialProvider == null) {
      return first;
    }
    final refreshErr = await _refreshSingleFlight(credentialProvider!);
    if (refreshErr != null) {
      markSignedOut();
      onNavigateLoginRoute?.call(policy.loginRoute);
      return first;
    }
    final retryHeaders = await credentialProvider!.authorizationHeaders(mode);
    final second = await send(retryHeaders);
    if (second.statusCode == 401) {
      markSignedOut();
      onNavigateLoginRoute?.call(policy.loginRoute);
    }
    return second;
  }

  /// Cancels the credential provider subscription.
  void dispose() {
    _subscription?.cancel();
    _subscription = null;
  }
}

// =============================================================================
// Phase 6.2: Persistent Offline Server Action Queue (`STATE_SEMANTICS.md` §6a)
// =============================================================================

/// Validated `offline.queue` configuration (`common/src/offline.rs`).
@immutable
final class OfflinePolicy {
  /// Creates an [OfflinePolicy].
  const OfflinePolicy({
    this.serviceWorker = false,
    this.pwa = false,
    this.queue = const <String>[],
  });

  /// Maximum number of `queue` patterns accepted from `aether_app_config.json`.
  static const int maxQueuePatterns = 64;

  /// Whether the offline Service Worker is enabled on web.
  final bool serviceWorker;

  /// Whether PWA manifest linking is enabled on web.
  final bool pwa;

  /// Server-action path patterns queued while offline (`/api/todos` or `/api/todos/*`).
  final List<String> queue;

  /// Whether `pattern` is a valid `offline.queue` entry (`common/src/offline.rs`).
  static bool isValidQueuePattern(String pattern) {
    if (!pattern.startsWith('/') ||
        pattern.startsWith('//') ||
        pattern.length > 256) {
      return false;
    }
    final withoutTrailingStar = pattern.endsWith('*')
        ? pattern.substring(0, pattern.length - 1)
        : pattern;
    if (withoutTrailingStar.contains('*')) {
      return false;
    }
    for (var i = 0; i < pattern.length; i++) {
      final cu = pattern.codeUnitAt(i);
      final isAlnum =
          (cu >= 0x30 && cu <= 0x39) ||
          (cu >= 0x41 && cu <= 0x5A) ||
          (cu >= 0x61 && cu <= 0x7A);
      final isAllowedSymbol =
          cu == 0x2F /* / */ ||
          cu == 0x2D /* - */ ||
          cu == 0x5F /* _ */ ||
          cu == 0x2E /* . */ ||
          cu == 0x7E /* ~ */ ||
          cu == 0x2A /* * */ ||
          cu == 0x3A /* : */ ||
          cu == 0x40 /* @ */;
      if (!isAlnum && !isAllowedSymbol) {
        return false;
      }
    }
    return true;
  }

  /// Parses `offline` (or `web.offline`) from an `aether_app_config.json` map.
  factory OfflinePolicy.fromAppConfig(Map<String, Object?> config) {
    Map<Object?, Object?>? section;
    if (config['offline'] is Map) {
      section = config['offline'] as Map<Object?, Object?>;
    } else if (config['web'] is Map) {
      final web = config['web'] as Map<Object?, Object?>;
      if (web['offline'] is Map) {
        section = web['offline'] as Map<Object?, Object?>;
      }
    }
    if (section == null) {
      return const OfflinePolicy();
    }
    final pwa = section['pwa'] == true;
    final sw = pwa || section['service_worker'] == true;
    final queue = <String>[];
    final rawQueue = section['queue'];
    if (rawQueue is List) {
      for (final item in rawQueue) {
        if (queue.length >= maxQueuePatterns) {
          break;
        }
        if (item is String) {
          final trimmed = item.trim();
          if (isValidQueuePattern(trimmed) && !queue.contains(trimmed)) {
            queue.add(trimmed);
          }
        }
      }
    }
    return OfflinePolicy(
      serviceWorker: sw,
      pwa: pwa,
      queue: List<String>.unmodifiable(queue),
    );
  }

  /// Whether [url] matches any configured `offline.queue` pattern on [appOrigin].
  bool matches(String url, {String appOrigin = ''}) {
    if (queue.isEmpty) {
      return false;
    }
    final path = _sameOriginActionPath(url, appOrigin: appOrigin);
    if (path == null) {
      return false;
    }
    for (final pattern in queue) {
      if (_queuePatternMatches(pattern, path)) {
        return true;
      }
    }
    return false;
  }
}

String? _sameOriginActionPath(String url, {required String appOrigin}) {
  final trimmed = url.trim();
  String pathPart;
  if (trimmed.startsWith('/') && !trimmed.startsWith('//')) {
    pathPart = trimmed;
  } else {
    final targetOrigin = _ParsedOrigin.tryParse(trimmed);
    final baseOrigin = _ParsedOrigin.tryParse(appOrigin);
    if (targetOrigin == null ||
        baseOrigin == null ||
        targetOrigin != baseOrigin) {
      return null;
    }
    final sep = trimmed.indexOf('://');
    final afterScheme = trimmed.substring(sep + 3);
    final slashIdx = afterScheme.indexOf('/');
    pathPart = slashIdx >= 0 ? afterScheme.substring(slashIdx) : '/';
  }
  var end = pathPart.length;
  for (var i = 0; i < pathPart.length; i++) {
    final cu = pathPart.codeUnitAt(i);
    if (cu == 0x3F /* ? */ || cu == 0x23 /* # */ ) {
      end = i;
      break;
    }
  }
  var norm = pathPart.substring(0, end);
  if (norm.length > 1 && norm.endsWith('/')) {
    norm = norm.substring(0, norm.length - 1);
  }
  final segments = norm.split('/');
  if (segments.any((s) => s == '.' || s == '..')) {
    return null;
  }
  return norm.isEmpty ? '/' : norm;
}

bool _queuePatternMatches(String pattern, String path) {
  var p = pattern.trim();
  if (p.length > 1 && p.endsWith('/')) {
    p = p.substring(0, p.length - 1);
  }
  if (p.endsWith('/*')) {
    final prefix = p.substring(0, p.length - 2);
    if (prefix.isEmpty) {
      return path.startsWith('/');
    }
    return path == prefix || path.startsWith('$prefix/');
  }
  return path == p;
}

/// One queued offline server action (`client/android/compose/sdk/src/com/google/aetherux/render/OfflineQueue.kt`).
final class QueuedServerAction {
  /// Creates a queued offline server action entry.
  QueuedServerAction({
    required this.id,
    required this.url,
    required this.method,
    required this.headers,
    required this.body,
    required this.params,
    required this.targetKey,
    required this.errorKey,
    required this.rollbackOnError,
    required this.rollbackId,
    required this.snapshot,
    required this.queuedAtMs,
    this.auth = AuthMode.none,
    this.accountId = '',
    this.attempts = 0,
  });

  /// Unique `Idempotency-Key` UUID v4.
  final String id;

  /// Resolved endpoint URL or path.
  final String url;

  /// HTTP method (`POST`, `PUT`, `PATCH`, `DELETE`).
  final String method;

  /// Evaluated request headers.
  final Map<String, String> headers;

  /// Optional evaluated request body string.
  final String? body;

  /// Evaluated string parameters.
  final Map<String, String> params;

  /// Target state key or binding (`target_state_key` / `target_binding`).
  final String targetKey;

  /// Error state key (`error_state_key`).
  final String errorKey;

  /// Whether optimistic state should be rolled back on 4xx rejection.
  final bool rollbackOnError;

  /// Unique rollback frame identifier (`oq:<id>:<rollbackId>`).
  final String rollbackId;

  /// Pre-optimistic state key snapshot.
  final Map<String, String> snapshot;

  /// Epoch milliseconds when queued.
  final int queuedAtMs;

  /// Endpoint authentication mode.
  final AuthMode auth;

  /// Account ID active when the action was queued.
  final String accountId;

  /// Number of replay attempts made so far.
  int attempts;

  /// Serializes this entry for persistence.
  Map<String, Object?> toJson() => <String, Object?>{
    'id': id,
    'url': url,
    'method': method,
    'headers': headers,
    'body': body,
    'params': params,
    'targetKey': targetKey,
    'errorKey': errorKey,
    'rollbackOnError': rollbackOnError,
    'rollbackId': rollbackId,
    'snapshot': snapshot,
    'queuedAtMs': queuedAtMs,
    'auth': auth.wireName,
    'accountId': accountId,
    'attempts': attempts,
  };

  /// Deserializes a persisted queue entry, or returns `null` if malformed.
  static QueuedServerAction? fromJson(Object? raw) {
    if (raw is! Map) {
      return null;
    }
    final id = raw['id'] is String ? raw['id'] as String : '';
    final url = raw['url'] is String ? raw['url'] as String : '';
    if (id.isEmpty || url.isEmpty) {
      return null;
    }
    Map<String, String> stringMap(Object? m) {
      if (m is! Map) {
        return const <String, String>{};
      }
      return <String, String>{
        for (final entry in m.entries)
          if (entry.key is String && entry.value is String)
            entry.key as String: entry.value as String,
      };
    }

    return QueuedServerAction(
      id: id,
      url: url,
      method: raw['method'] is String ? raw['method'] as String : 'POST',
      headers: stringMap(raw['headers']),
      body: raw['body'] is String ? raw['body'] as String : null,
      params: stringMap(raw['params']),
      targetKey: raw['targetKey'] is String ? raw['targetKey'] as String : '',
      errorKey: raw['errorKey'] is String ? raw['errorKey'] as String : '',
      rollbackOnError: raw['rollbackOnError'] == true,
      rollbackId: raw['rollbackId'] is String
          ? raw['rollbackId'] as String
          : '',
      snapshot: stringMap(raw['snapshot']),
      queuedAtMs: raw['queuedAtMs'] is int ? raw['queuedAtMs'] as int : 0,
      auth: raw['auth'] is String
          ? (AuthMode.tryParse(raw['auth'] as String) ?? AuthMode.none)
          : AuthMode.none,
      accountId: raw['accountId'] is String ? raw['accountId'] as String : '',
      attempts: raw['attempts'] is int ? raw['attempts'] as int : 0,
    );
  }
}

/// Replay sender callback for [OfflineQueue].
///
/// Returns `(statusCode: 0, ...)` on a transient network error, or the HTTP status
/// code (`200..299` success, `400..499` permanent rejection, `500..599` retryable).
typedef OfflineReplaySender =
    Future<({int statusCode, String responseBody, String errorMessage})>
    Function(QueuedServerAction entry, Map<String, String> requestHeaders);

/// Persistent FIFO queue for offline server actions (`STATE_SEMANTICS.md` §6a),
/// matching Android's `OfflineQueue.kt`.
final class OfflineQueue {
  /// Creates an [OfflineQueue] bound to [stateStore].
  OfflineQueue({
    required this.stateStore,
    this.policy = const OfflinePolicy(),
    this.storageAdapter,
    this.appOrigin = 'https://aether.local',
    this.replaySender,
  }) {
    _lastOnline = stateStore.getString('sys.network.online') != 'false';
    _hydrateFromStorage();
    _publishCount();
    _keyListener = _onStateKeyChanged;
    stateStore.addKeyListener(_keyListener!);
  }

  /// Storage key under `_aether_offline_queue` namespace.
  static const String storageNamespace = '_aether_offline_queue';

  /// Storage entry key holding the JSON array of queued actions (`storage.*` prefix required by [StorageAdapter]).
  static const String storageKey = 'storage._aether_offline_queue_v1';

  /// Maximum queued entries before oldest entries are evicted.
  static const int maxEntries = 200;

  /// Maximum transient failure replay attempts before dropping an entry.
  static const int maxReplayAttempts = 5;

  /// Reactive state store receiving `sys.offline.pending` and `sys.offline.rejected`.
  final StateStore stateStore;

  /// Offline queue policy (`offline.queue` path patterns).
  final OfflinePolicy policy;

  /// Optional persistent storage adapter.
  final StorageAdapter? storageAdapter;

  /// App's own origin for matching absolute URLs against `offline.queue` patterns.
  final String appOrigin;

  /// Sender invoked when replaying queued actions once connectivity returns.
  OfflineReplaySender? replaySender;

  final List<QueuedServerAction> _entries = <QueuedServerAction>[];
  void Function(String key, String? value)? _keyListener;
  bool _flushing = false;
  bool _lastOnline = true;
  final math.Random _random = math.Random();

  /// Read-only view of currently queued actions.
  List<QueuedServerAction> get entries =>
      List<QueuedServerAction>.unmodifiable(_entries);

  /// Current number of pending offline actions (`sys.offline.pending`).
  int get pendingCount => _entries.length;

  /// Whether [url] matches a configured `offline.queue` pattern.
  bool matches(String url) => policy.matches(url, appOrigin: appOrigin);

  /// Enqueues an offline server action, renaming its entity mutation rollback
  /// frame so subsequent saves cannot overwrite it (`STATE_SEMANTICS.md` §6a).
  QueuedServerAction enqueue({
    required String url,
    String method = 'POST',
    Map<String, String> headers = const <String, String>{},
    String? body,
    Map<String, String> params = const <String, String>{},
    String targetKey = '',
    String errorKey = '',
    bool rollbackOnError = false,
    String rollbackId = '',
    Map<String, String> snapshot = const <String, String>{},
    AuthMode auth = AuthMode.none,
  }) {
    final id = _generateUuidV4();
    var uniqueRollbackId = '';
    if (rollbackId.isNotEmpty) {
      uniqueRollbackId = 'oq:$id:$rollbackId';
      stateStore.renameEntityMutation(rollbackId, uniqueRollbackId);
    }
    final activeAccountId = auth.isEnabled
        ? (stateStore.getString('sys.auth.account.id') ?? '')
        : '';
    if (_entries.length >= maxEntries) {
      final evicted = _entries.removeAt(0);
      if (evicted.rollbackId.isNotEmpty) {
        stateStore.commitEntityMutation(evicted.rollbackId);
      }
    }
    final entry = QueuedServerAction(
      id: id,
      url: url,
      method: method,
      headers: Map<String, String>.unmodifiable(headers),
      body: body,
      params: Map<String, String>.unmodifiable(params),
      targetKey: targetKey,
      errorKey: errorKey,
      rollbackOnError: rollbackOnError,
      rollbackId: uniqueRollbackId,
      snapshot: Map<String, String>.unmodifiable(snapshot),
      queuedAtMs: DateTime.now().millisecondsSinceEpoch,
      auth: auth,
      accountId: activeAccountId,
    );
    _entries.add(entry);
    _persistToStorage();
    _publishCount();
    return entry;
  }

  /// Discards and rolls back authenticated entries that belong to a previous
  /// account when the user signs out or switches accounts (`STATE_SEMANTICS.md` §22 rule 3).
  void onAuthStateChanged({required String status, required String accountId}) {
    final kept = <QueuedServerAction>[];
    var changed = false;
    for (final entry in _entries) {
      final discard =
          entry.auth.isEnabled &&
          (status == 'signed_out' ||
              (entry.accountId.isNotEmpty &&
                  accountId.isNotEmpty &&
                  entry.accountId != accountId));
      if (discard) {
        _revertEntry(entry);
        changed = true;
      } else {
        kept.add(entry);
      }
    }
    if (changed) {
      _entries
        ..clear()
        ..addAll(kept);
      _persistToStorage();
      _publishCount();
    }
  }

  /// Replays queued actions in FIFO order while `sys.network.online != "false"`.
  Future<void> flush() async {
    if (_flushing || _entries.isEmpty) {
      return;
    }
    final sender = replaySender;
    if (sender == null) {
      return;
    }
    if (stateStore.getString('sys.network.online') == 'false') {
      return;
    }
    _flushing = true;
    try {
      while (_entries.isNotEmpty) {
        if (stateStore.getString('sys.network.online') == 'false') {
          break;
        }
        final entry = _entries.first;
        final authStatus =
            stateStore.getString('sys.auth.status') ?? 'signed_out';
        final currentAccount =
            stateStore.getString('sys.auth.account.id') ?? '';
        if (entry.auth.isEnabled &&
            (authStatus == 'signed_out' ||
                (entry.accountId.isNotEmpty &&
                    currentAccount.isNotEmpty &&
                    entry.accountId != currentAccount))) {
          _entries.removeAt(0);
          _revertEntry(entry);
          _persistToStorage();
          _publishCount();
          continue;
        }

        final requestHeaders = <String, String>{
          ...entry.headers,
          'Idempotency-Key': entry.id,
        };
        ({int statusCode, String responseBody, String errorMessage}) outcome;
        try {
          outcome = await sender(entry, requestHeaders);
        } on Object catch (err) {
          outcome = (
            statusCode: 0,
            responseBody: '',
            errorMessage: err.toString(),
          );
        }

        final code = outcome.statusCode;
        if (code >= 200 && code < 300) {
          _entries.removeAt(0);
          if (entry.rollbackId.isNotEmpty) {
            stateStore.commitEntityMutation(entry.rollbackId);
          }
          if (entry.targetKey.isNotEmpty && outcome.responseBody.isNotEmpty) {
            stateStore.setString(entry.targetKey, outcome.responseBody);
          }
          _persistToStorage();
          _publishCount();
        } else if (code == 401 && entry.auth.isEnabled) {
          // Stop flushing until re-authenticated.
          break;
        } else if (code >= 400 && code < 500) {
          // Permanent client error: revert optimistic writes and publish `sys.offline.rejected`.
          _entries.removeAt(0);
          _rejectEntry(
            entry,
            status: code,
            message: outcome.errorMessage.isNotEmpty
                ? outcome.errorMessage
                : 'HTTP $code',
          );
          _persistToStorage();
          _publishCount();
        } else {
          // Network failure (0) or 5xx: retry up to maxReplayAttempts.
          entry.attempts += 1;
          if (entry.attempts >= maxReplayAttempts) {
            _entries.removeAt(0);
            _rejectEntry(
              entry,
              status: code,
              message: outcome.errorMessage.isNotEmpty
                  ? outcome.errorMessage
                  : 'Offline replay exceeded $maxReplayAttempts attempts',
            );
          }
          _persistToStorage();
          _publishCount();
          break;
        }
      }
    } finally {
      _flushing = false;
    }
  }

  void _revertEntry(QueuedServerAction entry) {
    if (entry.rollbackOnError) {
      for (final kv in entry.snapshot.entries) {
        stateStore.setString(kv.key, kv.value);
      }
    }
    if (entry.rollbackId.isNotEmpty) {
      if (entry.rollbackOnError) {
        stateStore.rollbackEntityMutation(entry.rollbackId);
      } else {
        stateStore.commitEntityMutation(entry.rollbackId);
      }
    }
  }

  void _rejectEntry(
    QueuedServerAction entry, {
    required int status,
    required String message,
  }) {
    stateStore.beginBatch();
    try {
      _revertEntry(entry);
      if (entry.errorKey.isNotEmpty) {
        stateStore
          ..setString(entry.errorKey, message)
          ..setString('${entry.errorKey}_status', '$status');
      }
      stateStore.setJson('sys.offline.rejected', <String, Object?>{
        'url': entry.url,
        'status': status,
        'error': message,
      });
    } finally {
      stateStore.commitBatch();
    }
  }

  void _publishCount() {
    final countStr = '${_entries.length}';
    stateStore
      ..setString('sys.offline.pending', countStr)
      ..setString('sys.offline.pending_count', countStr);
  }

  void _hydrateFromStorage() {
    final adapter = storageAdapter;
    if (adapter == null) {
      return;
    }
    final raw = adapter.readAll(namespace: storageNamespace)[storageKey];
    if (raw == null || raw.isEmpty) {
      return;
    }
    try {
      final decoded = jsonDecode(raw);
      if (decoded is List) {
        for (final item in decoded) {
          final parsed = QueuedServerAction.fromJson(item);
          if (parsed != null && _entries.length < maxEntries) {
            _entries.add(parsed);
          }
        }
      }
    } on Object {
      // Ignore corrupt persisted entries.
    }
  }

  void _persistToStorage() {
    final adapter = storageAdapter;
    if (adapter == null) {
      return;
    }
    if (_entries.isEmpty) {
      adapter.remove(storageKey, namespace: storageNamespace);
    } else {
      final encoded = jsonEncode(
        _entries.map((e) => e.toJson()).toList(growable: false),
      );
      adapter.write(storageKey, encoded, namespace: storageNamespace);
    }
  }

  void _onStateKeyChanged(String key, String? value) {
    if (key == 'sys.network.online' || key == 'sys.network' || key == '*') {
      final online = stateStore.getString('sys.network.online') != 'false';
      if (online && !_lastOnline && _entries.isNotEmpty) {
        unawaited(flush());
      }
      _lastOnline = online;
    }
  }

  String _generateUuidV4() {
    final bytes = List<int>.generate(16, (_) => _random.nextInt(256));
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    String hex(int start, int end) => bytes
        .sublist(start, end)
        .map((b) => b.toRadixString(16).padLeft(2, '0'))
        .join();
    return '${hex(0, 4)}-${hex(4, 6)}-${hex(6, 8)}-${hex(8, 10)}-${hex(10, 16)}';
  }

  /// Detaches the state store listener.
  void dispose() {
    final listener = _keyListener;
    if (listener != null) {
      stateStore.removeKeyListener(listener);
      _keyListener = null;
    }
  }
}

// =============================================================================
// Phase 6.3: Push Notifications & Tap-Routing (`STATE_SEMANTICS.md` §25)
// =============================================================================

/// Validated `notifications` policy from `aether_app_config.json` (`common/src/notifications.rs`).
@immutable
final class NotificationsPolicy {
  /// Creates an [NotificationsPolicy].
  const NotificationsPolicy({
    this.enabled = false,
    this.registerEndpoint = defaultPushRegisterEndpoint,
    this.unregisterEndpoint = defaultPushUnregisterEndpoint,
    this.foreground = 'banner',
    this.vapidPublicKey = '',
  });

  /// Default versioned endpoint for registering a push token.
  static const String defaultPushRegisterEndpoint =
      '/_aether/api/v1/push/register';

  /// Default versioned endpoint for unregistering a push token.
  static const String defaultPushUnregisterEndpoint =
      '/_aether/api/v1/push/unregister';

  /// Whether push notifications are enabled.
  final bool enabled;

  /// Endpoint receiving `REGISTER` requests.
  final String registerEndpoint;

  /// Endpoint receiving `UNREGISTER` requests.
  final String unregisterEndpoint;

  /// Foreground push behavior (`"banner"` or `"action"`).
  final String foreground;

  /// Optional Web Push VAPID public key.
  final String vapidPublicKey;

  /// External origins referenced by [registerEndpoint] or [unregisterEndpoint].
  List<String> get authOrigins {
    if (!enabled) {
      return const <String>[];
    }
    final set = <String>{};
    for (final ep in <String>[registerEndpoint, unregisterEndpoint]) {
      final origin = _extractEndpointOrigin(ep);
      if (origin != null) {
        set.add(origin);
      }
    }
    final sorted = set.toList()..sort();
    return List<String>.unmodifiable(sorted);
  }

  /// Parses `notifications` from an `aether_app_config.json` map.
  factory NotificationsPolicy.fromAppConfig(Map<String, Object?> config) {
    final raw = config['notifications'];
    if (raw == null || raw == false) {
      return const NotificationsPolicy();
    }
    if (raw == true) {
      return const NotificationsPolicy(enabled: true);
    }
    if (raw is! Map) {
      throw FormatException(
        '`notifications` must be a boolean or an object, not $raw',
      );
    }
    final enabled = raw['enabled'] is bool ? raw['enabled'] as bool : true;
    final registerEp = raw['register_endpoint'] is String
        ? (raw['register_endpoint'] as String).trim()
        : defaultPushRegisterEndpoint;
    final unregisterEp = raw['unregister_endpoint'] is String
        ? (raw['unregister_endpoint'] as String).trim()
        : defaultPushUnregisterEndpoint;
    final foreground = raw['foreground'] is String
        ? (raw['foreground'] as String).trim()
        : 'banner';
    if (foreground != 'banner' && foreground != 'action') {
      throw FormatException(
        '`notifications.foreground` must be "banner" or "action", not $foreground',
      );
    }
    var vapid = '';
    if (raw['web'] is Map) {
      final web = raw['web'] as Map;
      if (web['vapid_public_key'] is String) {
        vapid = (web['vapid_public_key'] as String).trim();
      }
    }
    if (!enabled) {
      return const NotificationsPolicy();
    }
    return NotificationsPolicy(
      enabled: true,
      registerEndpoint: registerEp,
      unregisterEndpoint: unregisterEp,
      foreground: foreground,
      vapidPublicKey: vapid,
    );
  }
}

/// Parsed outcome of evaluating a push notification tap against allowed routes
/// (`conformance/testdata/notifications_tap_routing_corpus.json`).
@immutable
final class NotificationTapOutcome {
  /// Creates a notification tap evaluation outcome.
  const NotificationTapOutcome({
    required this.decision,
    required this.id,
    required this.route,
    required this.fullRoute,
    required this.params,
    required this.title,
    required this.body,
    required this.channel,
  });

  /// `"cold_start" | "warm_navigate" | "ignored_duplicate" | "ignored_route" | "invalid_payload"`.
  final String decision;

  /// Notification identifier (`aether.id`).
  final String id;

  /// Matched canonical route path without query string (e.g. `"/watch"`).
  final String route;

  /// Full route with merged, sorted query string (e.g. `"/watch?t=90&v=abc123"`).
  final String fullRoute;

  /// Merged query parameters as strings.
  final Map<String, String> params;

  /// Notification title (`title` or `aps.alert.title`).
  final String title;

  /// Notification body (`body` or `aps.alert.body`).
  final String body;

  /// Optional Android notification channel (`aether.channel`).
  final String channel;

  /// Whether the tap should navigate ([decision] is `"cold_start"` or `"warm_navigate"`).
  bool get shouldNavigate =>
      decision == 'cold_start' || decision == 'warm_navigate';

  /// Parses the 8-element `[decision, id, route, fullRoute, paramsJson, channel, title, body]`
  /// list returned by `StateStore.evaluateNotificationTap`.
  factory NotificationTapOutcome.fromFields(List<String> fields) {
    if (fields.length < 8) {
      return const NotificationTapOutcome(
        decision: 'invalid_payload',
        id: '',
        route: '',
        fullRoute: '',
        params: <String, String>{},
        title: '',
        body: '',
        channel: '',
      );
    }
    final paramsJson = fields[4];
    final params = <String, String>{};
    if (paramsJson.isNotEmpty) {
      try {
        final decoded = jsonDecode(paramsJson);
        if (decoded is Map) {
          for (final entry in decoded.entries) {
            if (entry.key is String && entry.value != null) {
              params[entry.key as String] = '${entry.value}';
            }
          }
        }
      } on Object {
        // Ignore malformed params JSON.
      }
    }
    return NotificationTapOutcome(
      decision: fields[0].isEmpty ? 'invalid_payload' : fields[0],
      id: fields[1],
      route: fields[2],
      fullRoute: fields[3],
      params: Map<String, String>.unmodifiable(params),
      channel: fields[5],
      title: fields[6],
      body: fields[7],
    );
  }
}

/// Host push notifications adapter interface (`STATE_SEMANTICS.md` §25).
abstract interface class NotificationsAdapter {
  /// Current OS notification permission (`"default" | "granted" | "denied"`).
  String get permission;

  /// Whether a push token is currently registered with the server.
  bool get registered;

  /// Requests OS notification permission (`NotificationsParams.Op.REQUEST_PERMISSION`).
  Future<({String permission, String? errorCode})> requestPermission();

  /// Acquires a push token and registers it (`NotificationsParams.Op.REGISTER`).
  Future<({bool registered, String? errorCode})> register();

  /// Unregisters the active push token (`NotificationsParams.Op.UNREGISTER`).
  Future<({bool registered, String? errorCode})> unregister();
}

/// Manages `sys.notifications.*` state, `COMMAND_TYPE_NOTIFICATIONS`, and
/// push notification tap-routing deduplication (`STATE_SEMANTICS.md` §25).
final class NotificationsManager {
  /// Creates an [NotificationsManager] bound to [stateStore].
  NotificationsManager({
    required this.stateStore,
    this.policy = const NotificationsPolicy(),
    this.adapter,
    this.allowedRoutes = const <String>[],
    this.onNavigateRoute,
  }) {
    final host = adapter;
    if (host != null) {
      stateStore.publishNotificationsState(
        permission: host.permission,
        registered: host.registered,
      );
    }
  }

  /// Reactive state store receiving `sys.notifications.*` updates.
  final StateStore stateStore;

  /// Validated `notifications` policy.
  final NotificationsPolicy policy;

  /// Optional host notifications adapter.
  final NotificationsAdapter? adapter;

  /// Allowed app route patterns for tap-routing validation.
  final List<String> allowedRoutes;

  /// Callback invoked when a valid, non-duplicate notification tap navigates.
  final void Function(NotificationTapOutcome outcome)? onNavigateRoute;

  /// Wires this manager into [dispatcher]'s `notificationsHandler`.
  void bindToDispatcher(ActionDispatcher dispatcher) {
    dispatcher.notificationsHandler = handleNotificationsCommand;
  }

  /// Handles `COMMAND_TYPE_NOTIFICATIONS` (`0=REQUEST_PERMISSION, 1=REGISTER, 2=UNREGISTER`).
  Future<String?> handleNotificationsCommand(int op) async {
    final host = adapter;
    if (host == null) {
      return 'unavailable';
    }
    switch (op) {
      case 0:
        final res = await host.requestPermission();
        stateStore.publishNotificationsState(
          permission: res.permission,
          registered: host.registered,
        );
        return res.errorCode;
      case 1:
        if (host.permission != 'granted') {
          final perm = await host.requestPermission();
          stateStore.publishNotificationsState(
            permission: perm.permission,
            registered: host.registered,
          );
          if (perm.permission != 'granted') {
            return perm.errorCode ?? 'permission_denied';
          }
        }
        final res = await host.register();
        stateStore.publishNotificationsState(
          permission: host.permission,
          registered: res.registered,
        );
        return res.errorCode;
      case 2:
        final res = await host.unregister();
        stateStore.publishNotificationsState(
          permission: host.permission,
          registered: res.registered,
        );
        return res.errorCode;
      default:
        return 'unsupported_op';
    }
  }

  /// Evaluates a push notification tap payload against [allowedRoutes] (or [routesOverride])
  /// and invokes [onNavigateRoute] when the decision is `"cold_start"` or `"warm_navigate"`.
  NotificationTapOutcome evaluateTap(
    Object payloadOrRawJson, {
    required bool coldStart,
    List<String>? routesOverride,
  }) {
    final payloadJson = payloadOrRawJson is String
        ? payloadOrRawJson
        : jsonEncode(payloadOrRawJson);
    final rawFields = stateStore.evaluateNotificationTap(
      payloadJson: payloadJson,
      allowedRoutes: routesOverride ?? allowedRoutes,
      coldStart: coldStart,
    );
    final outcome = NotificationTapOutcome.fromFields(rawFields);
    if (outcome.shouldNavigate) {
      stateStore.setString(
        'sys.notifications.last_tap_route',
        outcome.fullRoute,
      );
      onNavigateRoute?.call(outcome);
    }
    return outcome;
  }

  /// Clears the notification tap deduplication ring buffer.
  void resetTapHistory() {
    stateStore.resetNotificationTapHistory();
  }
}

// =============================================================================
// Phase 6.4: Route Prefetch, Link Navigation Options & Telemetry
// =============================================================================

/// Resolved link navigation attributes from a `UINode` (`target_context`,
/// `link_relations`, `download_filename`, `prefetch_strategy`,
/// `replaces_history_entry`).
@immutable
final class LinkNavigationOptions {
  /// Creates resolved link navigation options.
  const LinkNavigationOptions({
    required this.targetContext,
    required this.linkRelations,
    required this.downloadFilename,
    required this.prefetchStrategy,
    required this.replacesHistoryEntry,
  });

  /// `TargetContext` enum (`unspecified`, `current`, `newVariant`).
  final TargetContext targetContext;

  /// Parsed space-separated tokens from `UINode.link_relations` (e.g. `noopener`, `noreferrer`, `external`, `download`, `prefetch`).
  final Set<String> linkRelations;

  /// Optional download filename (`UINode.download_filename`), or `null` when unset.
  final String? downloadFilename;

  /// `PrefetchStrategy` enum (`unspecified`, `noneVariant`, `hover`, `viewport`).
  final PrefetchStrategy prefetchStrategy;

  /// Whether activating this node replaces the current history entry (`UINode.replaces_history_entry`).
  final bool replacesHistoryEntry;

  /// Whether the link opens in a new browsing context (`target="_blank"` or `rel="external"`).
  bool get opensInNewContext =>
      targetContext == TargetContext.newVariant ||
      linkRelations.contains('external');

  /// Whether the link triggers a download (`download_filename` present or `rel="download"`).
  bool get isDownload =>
      downloadFilename != null || linkRelations.contains('download');

  /// Whether the link requests route prefetching on hover/focus (`PREFETCH_STRATEGY_HOVER` or `rel="prefetch"`).
  bool get prefetchesOnHover =>
      prefetchStrategy == PrefetchStrategy.hover ||
      linkRelations.contains('prefetch');

  /// Whether the link requests route prefetching on viewport entry (`PREFETCH_STRATEGY_VIEWPORT`).
  bool get prefetchesOnViewport =>
      prefetchStrategy == PrefetchStrategy.viewport;
}

/// Reads [LinkNavigationOptions] from [node] at [vp].
LinkNavigationOptions resolveAetherLinkNavigationOptions(int vp, UpbNode node) {
  final targetContext =
      TargetContext.fromValue(node.targetContext(vp)) ??
      TargetContext.unspecified;
  final rawRel = node.linkRelations(vp).trim();
  final relations = rawRel.isEmpty
      ? const <String>{}
      : rawRel
            .split(RegExp(r'\s+'))
            .map((s) => s.toLowerCase())
            .where((s) => s.isNotEmpty)
            .toSet();
  final downloadFilename = node.hasDownloadFilename(vp)
      ? node.downloadFilename(vp)
      : null;
  final prefetchStrategy =
      PrefetchStrategy.fromValue(node.prefetchStrategy(vp)) ??
      PrefetchStrategy.unspecified;
  final replacesHistoryEntry = node.replacesHistoryEntry(vp);
  return LinkNavigationOptions(
    targetContext: targetContext,
    linkRelations: relations,
    downloadFilename: downloadFilename,
    prefetchStrategy: prefetchStrategy,
    replacesHistoryEntry: replacesHistoryEntry,
  );
}

/// Deduplicated route prefetch coordinator for `UINode.prefetch_strategy`
/// and `NavigateCommandPayload.prefetchStrategy`.
final class RoutePrefetch {
  /// Creates an [RoutePrefetch] coordinator bound to [stateStore].
  RoutePrefetch({required this.stateStore, this.onWarmRoute});

  /// Reactive state store receiving `prefetch.route.<dest> = "true"`.
  final StateStore stateStore;

  /// Optional host callback warming the route bundle or layout for `destination`.
  final FutureOr<void> Function(String destination, PrefetchStrategy strategy)?
  onWarmRoute;

  final Set<String> _prefetchedDestinations = <String>{};

  /// Set of destinations warmed during this session.
  Set<String> get prefetchedDestinations =>
      Set<String>.unmodifiable(_prefetchedDestinations);

  /// Warms [destination] under [strategy] if not already prefetched.
  void prefetchRoute(String destination, PrefetchStrategy strategy) {
    final trimmed = destination.trim();
    if (trimmed.isEmpty ||
        trimmed.startsWith('#') ||
        strategy == PrefetchStrategy.unspecified ||
        strategy == PrefetchStrategy.noneVariant) {
      return;
    }
    if (stateStore.getString('prefetch.route.$trimmed') != 'true') {
      stateStore.setString('prefetch.route.$trimmed', 'true');
    }
    if (_prefetchedDestinations.add(trimmed)) {
      onWarmRoute?.call(trimmed, strategy);
    }
  }
}

/// Structured telemetry / impression metadata extracted from a `UINode`
/// (`tracking_id`, `tracking_type`, `tracking_description`, `logging_payload`).
@immutable
final class TelemetryEvent {
  /// Creates a telemetry event.
  const TelemetryEvent({
    required this.nodeId,
    required this.eventKind,
    required this.trackingId,
    required this.trackingType,
    required this.trackingDescription,
    required this.loggingPayload,
    this.trigger = '',
  });

  /// `UINode.id`.
  final String nodeId;

  /// `"impression"` or `"interaction"`.
  final String eventKind;

  /// `UINode.tracking_id` (field 13).
  final String trackingId;

  /// `UINode.tracking_type` (field 127).
  final String trackingType;

  /// `UINode.tracking_description` (field 128).
  final String trackingDescription;

  /// `UINode.logging_payload` (field 219).
  final Uint8List loggingPayload;

  /// Action trigger name (e.g. `"onTap"`) when [eventKind] is `"interaction"`.
  final String trigger;

  /// Whether any tracking field or logging payload is populated.
  bool get hasTelemetry =>
      trackingId.isNotEmpty ||
      trackingType.isNotEmpty ||
      trackingDescription.isNotEmpty ||
      loggingPayload.isNotEmpty;
}

/// Reads telemetry metadata from [node] at [vp], returning `null` if no
/// tracking or logging fields are set on the node.
TelemetryEvent? resolveAetherNodeTelemetry(
  int vp,
  UpbNode node, {
  String eventKind = 'impression',
  String trigger = '',
}) {
  final trackingId = node.trackingId(vp);
  final trackingType = node.trackingType(vp);
  final trackingDescription = node.trackingDescription(vp);
  final loggingPayload = node.loggingPayload(vp) ?? Uint8List(0);
  if (trackingId.isEmpty &&
      trackingType.isEmpty &&
      trackingDescription.isEmpty &&
      loggingPayload.isEmpty) {
    return null;
  }
  return TelemetryEvent(
    nodeId: node.id(vp),
    eventKind: eventKind,
    trackingId: trackingId,
    trackingType: trackingType,
    trackingDescription: trackingDescription,
    loggingPayload: loggingPayload,
    trigger: trigger,
  );
}

/// Host telemetry sink receiving node impressions and user interactions.
abstract interface class TelemetryAdapter {
  /// Records an impression or interaction [event].
  void recordEvent(TelemetryEvent event);
}

/// In-memory [TelemetryAdapter] that deduplicates impressions per node
/// and records all interaction events.
final class InMemoryTelemetryAdapter implements TelemetryAdapter {
  /// Creates an [InMemoryTelemetryAdapter].
  InMemoryTelemetryAdapter({this.stateStore});

  /// Optional state store publishing `sys.telemetry.last_tracking_id`.
  final StateStore? stateStore;

  final List<TelemetryEvent> _events = <TelemetryEvent>[];
  final Set<String> _recordedImpressions = <String>{};

  /// Recorded telemetry events in chronological order.
  List<TelemetryEvent> get events => List<TelemetryEvent>.unmodifiable(_events);

  @override
  void recordEvent(TelemetryEvent event) {
    if (!event.hasTelemetry) {
      return;
    }
    if (event.eventKind == 'impression') {
      final key =
          '${event.nodeId}:${event.trackingId}:${event.trackingType}:${event.trackingDescription}';
      if (!_recordedImpressions.add(key)) {
        return;
      }
    }
    _events.add(event);
    final store = stateStore;
    if (store != null && !store.isDisposed) {
      if (event.trackingId.isNotEmpty) {
        store.setString('sys.telemetry.last_tracking_id', event.trackingId);
      }
      if (event.trackingType.isNotEmpty) {
        store.setString('sys.telemetry.last_tracking_type', event.trackingType);
      }
      if (event.trackingDescription.isNotEmpty) {
        store.setString(
          'sys.telemetry.last_tracking_description',
          event.trackingDescription,
        );
      }
    }
  }
}
