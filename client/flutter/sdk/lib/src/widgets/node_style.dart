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
import 'dart:ffi' as ffi;
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:ffi/ffi.dart' as pkg_ffi;
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';
import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../protocol/client_protocol.dart';
import 'fonts.dart';

const List<String> aetherDefaultFontFallback = <String>[
  'AetherRoboto',
  'Roboto',
  'NotoColorEmoji',
  'NotoNaskhArabic',
  'NotoSansJP',
  'NotoSansSymbols2',
  'NotoEmoji',
];

bool _defaultTokensLoaded = false;

/// Ensures the foundation and tutorial `DesignTokens` bundle (`core/styles/tokens.json`
/// + `apps/aetherux/src/styles/tokens.json` & `tokens.map.json`) is loaded into
/// the native `GLOBAL_TOKEN_RESOLVER` before styles or layouts are materialized.
void ensureDefaultAetherTokensLoaded() {
  if (_defaultTokensLoaded) {
    return;
  }
  _defaultTokensLoaded = true;
  final bytes = encodeAetherDefaultDesignTokensBytes();
  withNativeBytes(
    bytes,
    (ptr, len) => core.c_aether_load_tokens_bytes(ptr, len) != 0,
  );
  AppFonts.instance.sync();
}

/// Encodes the standard Aether foundation + `aetherux` design tokens as a
/// serialized `DesignTokens` protobuf (`protocol/layout.proto`).
Uint8List encodeAetherDefaultDesignTokensBytes() {
  const colorTokens = <(String, String, String)>[
    ('color-surface', '#ffffff', '#0b0f19'),
    ('color-surface-subtle', '#f8fafc', '#111827'),
    ('color-surface-container', '#f1f5f9', '#1e293b'),
    ('color-surface-elevated', '#ffffff', '#1e293b'),
    ('color-surface-overlay', 'rgba(15, 23, 42, 0.45)', 'rgba(0, 0, 0, 0.75)'),
    ('color-text', '#0f172a', '#f8fafc'),
    ('color-text-muted', '#475569', '#94a3b8'),
    ('color-text-subtle', '#64748b', '#64748b'),
    ('color-text-disabled', '#94a3b8', '#475569'),
    ('color-text-inverse', '#ffffff', '#0f172a'),
    ('color-primary', '#2563eb', '#3b82f6'),
    ('color-primary-hover', '#1d4ed8', '#60a5fa'),
    ('color-primary-active', '#1e40af', '#93c5fd'),
    ('color-primary-subtle', '#eff6ff', '#1e293b'),
    ('color-on-primary', '#ffffff', '#0b0f19'),
    ('brand-primary', '#2563eb', '#3b82f6'),
    ('brand-primary-hover', '#1d4ed8', '#60a5fa'),
    ('brand-primary-active', '#1e40af', '#93c5fd'),
    ('brand-primary-subtle', '#eff6ff', '#1e293b'),
    ('brand-focus-ring', '#2563eb', '#60a5fa'),
    ('color-accent', '#0284c7', '#38bdf8'),
    ('color-accent-subtle', '#f0f9ff', '#0c4a6e'),
    ('color-on-accent', '#ffffff', '#082f49'),
    ('color-focus-ring', '#2563eb', '#60a5fa'),
    ('color-border', '#e2e8f0', '#1e293b'),
    ('color-border-subtle', '#f1f5f9', '#161e2e'),
    ('color-border-hover', '#cbd5e1', '#334155'),
    ('color-border-focus', '#2563eb', '#60a5fa'),
    ('color-success', '#16a34a', '#22c55e'),
    ('color-success-subtle', '#f0fdf4', '#14532d'),
    ('color-on-success', '#ffffff', '#052e16'),
    ('color-on-success-subtle', '#14532d', '#bbf7d0'),
    ('color-warning', '#d97706', '#fbbf24'),
    (
      'color-warning-subtle',
      'rgba(245, 158, 11, 0.08)',
      'rgba(251, 191, 36, 0.12)',
    ),
    ('color-on-warning', '#ffffff', '#0f172a'),
    ('color-on-warning-subtle', '#78350f', '#fef3c7'),
    ('color-error', '#dc2626', '#f87171'),
    ('color-error-hover', '#b91c1c', '#f87171'),
    (
      'color-error-subtle',
      'rgba(239, 68, 68, 0.08)',
      'rgba(248, 113, 113, 0.12)',
    ),
    ('color-on-error', '#ffffff', '#0f172a'),
    ('color-on-error-subtle', '#7f1d1d', '#fecaca'),
    ('color-fatal', '#b91c1c', '#ef4444'),
    (
      'color-fatal-subtle',
      'rgba(220, 38, 38, 0.10)',
      'rgba(239, 68, 68, 0.15)',
    ),
    ('color-on-fatal', '#ffffff', '#0f172a'),
    ('color-on-fatal-subtle', '#7f1d1d', '#fecaca'),
    ('color-info', '#0284c7', '#38bdf8'),
    (
      'color-info-subtle',
      'rgba(14, 165, 233, 0.08)',
      'rgba(56, 189, 248, 0.12)',
    ),
    ('color-on-info', '#ffffff', '#0f172a'),
    ('color-on-info-subtle', '#0c4a6e', '#bae6fd'),
    ('color-comp-badge', '#7c3aed', '#a78bfa'),
    (
      'color-comp-badge-subtle',
      'rgba(124, 58, 237, 0.10)',
      'rgba(167, 139, 250, 0.15)',
    ),
    ('color-primary-container', '#e2e8f0', '#1e293b'),
    ('color-on-primary-container', '#0f172a', '#f8fafc'),
    ('color-secondary', '#475569', '#94a3b8'),
    ('color-on-secondary', '#ffffff', '#0f172a'),
    ('color-secondary-container', '#f1f5f9', '#334155'),
    ('color-on-secondary-container', '#1e293b', '#f1f5f9'),
    ('color-tertiary', '#64748b', '#cbd5e1'),
    ('color-on-tertiary', '#ffffff', '#0f172a'),
    ('color-background', '#ffffff', '#0f172a'),
    ('color-on-background', '#0f172a', '#f8fafc'),
    ('color-on-surface', '#0f172a', '#f8fafc'),
    ('color-surface-variant', '#f1f5f9', '#334155'),
    ('color-on-surface-variant', '#64748b', '#94a3b8'),
    ('color-surface-container-low', '#f8fafc', '#0f172a'),
    ('color-surface-container-high', '#e2e8f0', '#334155'),
    ('color-outline', '#cbd5e1', '#475569'),
    ('color-outline-variant', '#e2e8f0', '#334155'),
    ('color-error-container', '#fef2f2', '#7f1d1d'),
    ('color-on-error-container', '#7f1d1d', '#fecaca'),
    ('color-scrim', '#000000', '#000000'),
    ('studio-surface-canvas', '#e2e8f0', '#020617'),
    ('studio-canvas-dot', '#94a3b8', '#334155'),
    ('studio-surface-panel', '#ffffff', '#090d16'),
    ('studio-surface-chrome', '#f8fafc', '#0f172a'),
    ('studio-surface-well', '#f1f5f9', '#050811'),
    ('studio-surface-footer', '#f8fafc', '#070b13'),
    ('studio-surface-card', '#ffffff', '#0f172a'),
    ('studio-surface-subtle', '#f8fafc', 'rgba(255, 255, 255, 0.03)'),
    ('studio-border', '#cbd5e1', '#1e293b'),
    ('studio-border-hover', '#94a3b8', '#334155'),
    ('studio-accent', '#0284c7', '#38bdf8'),
    ('studio-pill-bg', '#e2e8f0', '#090d16'),
    ('studio-pill-bg-active', '#ffffff', '#334155'),
    ('studio-pill-border-active', '#94a3b8', '#475569'),
    ('studio-pill-text-active', '#0f172a', '#f8fafc'),
    ('studio-pill-text', '#475569', '#94a3b8'),
    ('studio-tab-underline-active', '#0284c7', '#38bdf8'),
    ('studio-path-bg', '#f1f5f9', '#090d16'),
    ('studio-path-text', '#0369a1', '#38bdf8'),
    ('studio-server-active-bg', '#15803d', '#15803d'),
    ('studio-server-active-text', '#ffffff', '#ffffff'),
    ('studio-device-bezel', '#334155', '#334155'),
    ('studio-telemetry-value', '#334155', '#cbd5e1'),
    ('studio-codeframe-bg', '#f8fafc', 'rgba(2, 6, 23, 0.55)'),
    ('studio-codeframe-border', '#cbd5e1', 'rgba(255, 255, 255, 0.08)'),
    ('studio-codeframe-text', '#1e293b', '#cbd5e1'),
  ];

  const dimensionTokens = <(String, String)>[
    ('radius-none', '0px'),
    ('radius-xs', '2px'),
    ('radius-sm', '4px'),
    ('radius-md', '8px'),
    ('radius-lg', '12px'),
    ('radius-xl', '16px'),
    ('radius-full', '9999px'),
    ('space-0', '0px'),
    ('space-1', '4px'),
    ('space-2', '8px'),
    ('space-3', '12px'),
    ('space-4', '16px'),
    ('space-5', '20px'),
    ('space-6', '24px'),
    ('space-8', '32px'),
    ('space-10', '40px'),
    ('space-12', '48px'),
    ('text-xs', '0.75rem'),
    ('text-sm', '0.875rem'),
    ('text-base', '1rem'),
    ('text-lg', '1.125rem'),
    ('text-xl', '1.25rem'),
    ('text-2xl', '1.5rem'),
    ('text-3xl', '1.875rem'),
    ('leading-none', '1'),
    ('leading-tight', '1.25'),
    ('leading-snug', '1.375'),
    ('leading-normal', '1.5'),
    ('leading-relaxed', '1.65'),
    ('demo-swatch-size', '48px'),
    ('shape-swatch-size', '48px'),
    ('sys-surface-blur-none', '0px'),
    ('sys-surface-blur-sm', '8px'),
    ('sys-surface-blur-md', '16px'),
    ('sys-surface-blur-lg', '24px'),
    ('sys-surface-blur-xl', '40px'),
  ];

  const typedStringTokens = <(String, String, String)>[
    ('icon-style-family', 'string', 'outlined'),
    ('sys-surface-material-chrome', 'surfaceMaterial', 'regular'),
    ('sys-surface-material-card', 'surfaceMaterial', 'none'),
    ('sys-surface-material-sheet', 'surfaceMaterial', 'regular'),
    ('sys-surface-material-popover', 'surfaceMaterial', 'thin'),
    ('sys-surface-material-glass', 'surfaceMaterial', 'regular'),
    ('sys-surface-material-glass-clear', 'surfaceMaterial', 'ultra-thin'),
    ('sys-icon-overflow', 'string', 'more_horiz'),
    ('sys-icon-more', 'string', 'more_horiz'),
    ('sys-icon-share', 'string', 'share'),
    ('sys-icon-back', 'string', 'arrow_back'),
    ('sys-icon-forward', 'string', 'arrow_forward'),
    ('sys-icon-close', 'string', 'close'),
    ('sys-icon-search', 'string', 'search'),
    ('sys-icon-add', 'string', 'add'),
    ('sys-icon-check', 'string', 'check'),
    ('sys-icon-delete', 'string', 'delete'),
    ('sys-icon-settings', 'string', 'settings'),
  ];

  const shadowTokens = <(String, String, String)>[
    ('shadow-0', 'none', 'none'),
    (
      'shadow-1',
      '0 1px 3px rgba(0, 0, 0, 0.06), 0 1px 2px rgba(0, 0, 0, 0.04)',
      '0 1px 3px rgba(0, 0, 0, 0.4)',
    ),
    (
      'shadow-2',
      '0 4px 6px -1px rgba(0, 0, 0, 0.08), 0 2px 4px -1px rgba(0, 0, 0, 0.04)',
      '0 4px 6px -1px rgba(0, 0, 0, 0.5)',
    ),
    (
      'shadow-3',
      '0 10px 15px -3px rgba(0, 0, 0, 0.1), 0 4px 6px -2px rgba(0, 0, 0, 0.05)',
      '0 10px 15px -3px rgba(0, 0, 0, 0.6)',
    ),
    (
      'shadow-4',
      '0 20px 25px -5px rgba(0, 0, 0, 0.12), 0 10px 10px -5px rgba(0, 0, 0, 0.04)',
      '0 20px 25px -5px rgba(0, 0, 0, 0.7)',
    ),
    (
      'studio-device-shadow',
      '0 20px 40px -12px rgba(15, 23, 42, 0.18), 0 4px 12px -2px rgba(15, 23, 42, 0.08)',
      '0 0 0 1px rgba(255, 255, 255, 0.16), 0 24px 60px -12px rgba(0, 0, 0, 0.75), 0 4px 16px -2px rgba(0, 0, 0, 0.5)',
    ),
  ];

  void writeVarint(BytesBuilder out, int value) {
    var v = value;
    while (v >= 0x80) {
      out.addByte((v & 0x7F) | 0x80);
      v >>>= 7;
    }
    out.addByte(v & 0x7F);
  }

  void writeStringField(BytesBuilder out, int fieldNumber, String s) {
    final utf8Bytes = utf8.encode(s);
    writeVarint(out, (fieldNumber << 3) | 2);
    writeVarint(out, utf8Bytes.length);
    out.add(utf8Bytes);
  }

  void addDesignToken(
    BytesBuilder bundle,
    String key,
    String type,
    String stringVal,
  ) {
    final tokenBuilder = BytesBuilder(copy: false);
    writeStringField(tokenBuilder, 1, key);
    writeStringField(tokenBuilder, 2, type);
    writeStringField(tokenBuilder, 3, stringVal);
    final tokenBytes = tokenBuilder.takeBytes();
    writeVarint(bundle, (2 << 3) | 2);
    writeVarint(bundle, tokenBytes.length);
    bundle.add(tokenBytes);
  }

  const highContrastColorTokens = <(String, String, String)>[
    ('color-surface', '#ffffff', '#000000'),
    ('color-background', '#ffffff', '#000000'),
    ('color-text', '#000000', '#ffffff'),
    ('color-on-surface', '#000000', '#ffffff'),
    ('color-on-background', '#000000', '#ffffff'),
    ('color-text-muted', '#1e293b', '#e2e8f0'),
    ('color-on-surface-variant', '#1e293b', '#e2e8f0'),
    ('color-border', '#475569', '#94a3b8'),
    ('color-outline', '#334155', '#cbd5e1'),
    ('color-primary', '#1d4ed8', '#60a5fa'),
    ('brand-primary', '#1d4ed8', '#60a5fa'),
    ('color-focus-ring', '#1d4ed8', '#93c5fd'),
    ('brand-focus-ring', '#1d4ed8', '#93c5fd'),
  ];

  final bundle = BytesBuilder(copy: false);
  writeStringField(bundle, 1, 'aether_flutter_default_tokens_v1');
  for (final (key, lightVal, darkVal) in colorTokens) {
    addDesignToken(bundle, key, 'color', lightVal);
    addDesignToken(bundle, '$key.dark', 'color', darkVal);
  }
  for (final (key, hcLightVal, hcDarkVal) in highContrastColorTokens) {
    addDesignToken(bundle, '$key.hc', 'color', hcLightVal);
    addDesignToken(bundle, '$key.hc.dark', 'color', hcDarkVal);
  }
  for (final (key, val) in dimensionTokens) {
    final type = key.startsWith('leading-') ? 'number' : 'dimension';
    addDesignToken(bundle, key, type, val);
  }
  for (final (key, lightVal, darkVal) in shadowTokens) {
    addDesignToken(bundle, key, 'shadow', lightVal);
    addDesignToken(bundle, '$key.dark', 'shadow', darkVal);
  }
  for (final (key, type, val) in typedStringTokens) {
    addDesignToken(bundle, key, type, val);
  }
  return bundle.takeBytes();
}

/// Encodes a `DesignTokens` protobuf bundle from `(key, type, value)` triples
/// and loads it into the native `GLOBAL_TOKEN_RESOLVER`.
bool loadAetherDesignTokens(
  String tokenHash,
  Iterable<(String key, String type, String value)> tokens,
) {
  void writeVarint(BytesBuilder out, int value) {
    var v = value;
    while (v >= 0x80) {
      out.addByte((v & 0x7F) | 0x80);
      v >>>= 7;
    }
    out.addByte(v & 0x7F);
  }

  void writeStringField(BytesBuilder out, int fieldNumber, String s) {
    final utf8Bytes = utf8.encode(s);
    writeVarint(out, (fieldNumber << 3) | 2);
    writeVarint(out, utf8Bytes.length);
    out.add(utf8Bytes);
  }

  final bundle = BytesBuilder(copy: false);
  writeStringField(bundle, 1, tokenHash);
  for (final (key, type, stringVal) in tokens) {
    final tokenBuilder = BytesBuilder(copy: false);
    writeStringField(tokenBuilder, 1, key);
    writeStringField(tokenBuilder, 2, type);
    writeStringField(tokenBuilder, 3, stringVal);
    final tokenBytes = tokenBuilder.takeBytes();
    writeVarint(bundle, (2 << 3) | 2);
    writeVarint(bundle, tokenBytes.length);
    bundle.add(tokenBytes);
  }
  final bytes = bundle.takeBytes();
  final ok = withNativeBytes(
    bytes,
    (ptr, len) => core.c_aether_load_tokens_bytes(ptr, len) != 0,
  );
  _syncTokenCachesWithGeneration();
  return ok;
}

/// Clears the Dart-side token caches and forces [ensureDefaultAetherTokensLoaded]
/// to reload the default token bundle on its next call.
void resetAetherTokenCacheForTesting() {
  _defaultTokensLoaded = false;
  _cachedTokenGeneration = -1;
  _tokenColorCache.clear();
  _tokenDimensionCache.clear();
  _tokenStringCache.clear();
  _tokenMaterialCache.clear();
}

/// Bit positions in `c_upb_tree_render_flags` (`core/render_flags/src/lib.rs`).
abstract final class RenderFlags {
  static const int styleMaskPadding = 1 << 0;
  static const int styleMaskMargin = 1 << 1;
  static const int styleMaskRadius = 1 << 2;
  static const int styleMaskBorder = 1 << 3;
  static const int styleMaskBorderSides = 1 << 4;
  static const int styleMaskOutline = 1 << 5;
  static const int styleMaskBoxShadows = 1 << 6;
  static const int styleMaskTransform = 1 << 7;
  static const int styleMaskInset = 1 << 8;
  static const int styleMaskTextStyle = 1 << 9;
  static const int styleMaskBackgroundGradient = 1 << 10;

  static const int hasBackgroundColor = 1 << 13;
  static const int hasOpacity = 1 << 14;
  static const int hasZIndex = 1 << 15;
  static const int isOverflowHidden = 1 << 17;
  static const int hasHoverOrActiveStyle = 1 << 19;
  static const int hasTapOrNav = 1 << 20;
  static const int hasA11yProps = 1 << 22;
  static const int hasReactiveBindings = 1 << 23;
  static const int isPlainStaticText = 1 << 25;
  static const int hasLocalScopeOrVisibility = 1 << 28;
  static const int hasActions = 1 << 32;
  static const int hasSemanticsExtras = 1 << 33;
  static const int hasLayoutStyle = 1 << 34;
  static const int mayBeInvalidated = 1 << 40;
  static const int textHasExtras = 1 << 60;
}

final ByteData _f32Scratch = ByteData(4);

double _bitsToFloat32(int bits) {
  _f32Scratch.setUint32(0, bits & 0xFFFFFFFF, Endian.little);
  return _f32Scratch.getFloat32(0, Endian.little);
}

int _cachedTokenGeneration = -1;
final Map<(String, bool, bool), Color?> _tokenColorCache =
    <(String, bool, bool), Color?>{};
final Map<String, double?> _tokenDimensionCache = <String, double?>{};
final Map<String, String?> _tokenStringCache = <String, String?>{};
final Map<String, int> _tokenMaterialCache = <String, int>{};

void _syncTokenCachesWithGeneration() {
  final gen = core.c_aether_token_generation();
  if (gen != _cachedTokenGeneration) {
    _cachedTokenGeneration = gen;
    _tokenColorCache.clear();
    _tokenDimensionCache.clear();
    _tokenStringCache.clear();
    _tokenMaterialCache.clear();
  }
}

String _normalizeTokenKey(String rawKey) {
  final trimmed = rawKey.trim();
  if (trimmed.startsWith('var(') && trimmed.endsWith(')')) {
    final inner = trimmed.substring(4, trimmed.length - 1);
    final comma = inner.indexOf(',');
    return (comma >= 0 ? inner.substring(0, comma) : inner).trim();
  }
  if (trimmed.startsWith(r'$')) {
    return trimmed.substring(1).trim();
  }
  return trimmed;
}

/// Looks up a runtime theme variable (`c_aether_viewport_get_theme_variable`) on
/// [viewportPtr] for [tokenKey], checking `tokenKey`, `--$clean`, and `clean`
/// (`UpbTreeStyle.cs:LookupThemeVariable` / `UpbTreeStyle.kt:resolveTokenKeyToColor`).
String? lookupAetherThemeVariable(int viewportPtr, String tokenKey) {
  if (viewportPtr == 0 || tokenKey.isEmpty) {
    return null;
  }
  final normalized = _normalizeTokenKey(tokenKey);
  if (normalized.isEmpty) {
    return null;
  }
  final clean = normalized.startsWith('--')
      ? normalized.substring(2)
      : normalized;
  final tree = UpbTree(viewportPtr);
  return tree.getThemeVariable(normalized) ??
      tree.getThemeVariable('--$clean') ??
      tree.getThemeVariable(clean);
}

/// Parses a CSS color literal (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
/// `rgb(...)`, `rgba(...)`, or `transparent`/`black`/`white`) into a Flutter
/// [Color], or `null` if invalid.
Color? parseAetherCssColor(String raw) {
  final s = raw.trim();
  if (s.isEmpty) {
    return null;
  }
  final lower = s.toLowerCase();
  if (lower == 'transparent') {
    return const Color(0x00000000);
  }
  if (lower == 'black') {
    return const Color(0xFF000000);
  }
  if (lower == 'white') {
    return const Color(0xFFFFFFFF);
  }
  if (s.startsWith('#')) {
    final hex = s.substring(1);
    if (hex.length == 3) {
      final r = int.tryParse(hex[0] * 2, radix: 16);
      final g = int.tryParse(hex[1] * 2, radix: 16);
      final b = int.tryParse(hex[2] * 2, radix: 16);
      if (r != null && g != null && b != null) {
        return Color.fromARGB(0xFF, r, g, b);
      }
    } else if (hex.length == 4) {
      final r = int.tryParse(hex[0] * 2, radix: 16);
      final g = int.tryParse(hex[1] * 2, radix: 16);
      final b = int.tryParse(hex[2] * 2, radix: 16);
      final a = int.tryParse(hex[3] * 2, radix: 16);
      if (r != null && g != null && b != null && a != null) {
        return Color.fromARGB(a, r, g, b);
      }
    } else if (hex.length == 6) {
      final rgb = int.tryParse(hex, radix: 16);
      if (rgb != null) {
        return Color(0xFF000000 | rgb);
      }
    } else if (hex.length == 8) {
      final rrggbbaa = int.tryParse(hex, radix: 16);
      if (rrggbbaa != null) {
        final r = (rrggbbaa >>> 24) & 0xFF;
        final g = (rrggbbaa >>> 16) & 0xFF;
        final b = (rrggbbaa >>> 8) & 0xFF;
        final a = rrggbbaa & 0xFF;
        return Color.fromARGB(a, r, g, b);
      }
    }
    return null;
  }
  if ((lower.startsWith('rgb(') || lower.startsWith('rgba(')) &&
      lower.endsWith(')')) {
    final openIdx = lower.indexOf('(');
    final inner = lower.substring(openIdx + 1, lower.length - 1);
    final parts = inner
        .split(RegExp(r'[,/\s]+'))
        .where((p) => p.isNotEmpty)
        .toList();
    if (parts.length >= 3) {
      final r = double.tryParse(parts[0]);
      final g = double.tryParse(parts[1]);
      final b = double.tryParse(parts[2]);
      if (r != null && g != null && b != null) {
        var a = 1.0;
        if (parts.length >= 4) {
          final aRaw = parts[3];
          if (aRaw.endsWith('%')) {
            final pct = double.tryParse(aRaw.substring(0, aRaw.length - 1));
            if (pct != null) {
              a = (pct / 100.0).clamp(0.0, 1.0);
            }
          } else {
            final parsedA = double.tryParse(aRaw);
            if (parsedA != null) {
              a = parsedA > 1.0
                  ? (parsedA / 255.0).clamp(0.0, 1.0)
                  : parsedA.clamp(0.0, 1.0);
            }
          }
        }
        return Color.fromARGB(
          (a * 255.0).round().clamp(0, 255),
          r.round().clamp(0, 255),
          g.round().clamp(0, 255),
          b.round().clamp(0, 255),
        );
      }
    }
  }
  return null;
}

/// Resolves an Aether design token color for [dark] and [highContrast],
/// consulting viewport runtime theme variables first when [viewportPtr] is
/// non-zero, or `null` if unknown.
Color? resolveAetherTokenColor(
  String tokenKey, {
  required bool dark,
  bool highContrast = false,
  int viewportPtr = 0,
}) {
  if (tokenKey.isEmpty) {
    return null;
  }
  final normalized = _normalizeTokenKey(tokenKey);
  if (normalized.isEmpty) {
    return null;
  }
  if (viewportPtr != 0) {
    final themeVar = lookupAetherThemeVariable(viewportPtr, normalized);
    if (themeVar != null && themeVar.isNotEmpty) {
      final parsed = parseAetherCssColor(themeVar);
      if (parsed != null) {
        return parsed;
      }
    }
  }
  _syncTokenCachesWithGeneration();
  final cacheKey = (normalized, dark, highContrast);
  if (_tokenColorCache.containsKey(cacheKey)) {
    return _tokenColorCache[cacheKey];
  }
  final packed = withUtf8Bytes(
    normalized,
    (ptr, len) => core.c_aether_resolve_color_for_theme(
      ptr,
      len,
      dark ? 1 : 0,
      highContrast ? 1 : 0,
    ),
  );
  final resolved = packed >= 0
      ? Color(packed & 0xFFFFFFFF)
      : _fallbackTokenColor(normalized, dark: dark, highContrast: highContrast);
  _tokenColorCache[cacheKey] = resolved;
  return resolved;
}

Color? _fallbackTokenColor(
  String rawKey, {
  required bool dark,
  bool highContrast = false,
}) {
  final stripped = rawKey.startsWith('--') ? rawKey.substring(2) : rawKey;
  final key = stripped.replaceAll('.', '-');
  if (highContrast) {
    final hcMatch = switch (key) {
      'color-surface' || 'color-background' =>
        dark ? const Color(0xFF000000) : const Color(0xFFFFFFFF),
      'color-text' || 'color-on-surface' || 'color-on-background' =>
        dark ? const Color(0xFFFFFFFF) : const Color(0xFF000000),
      'color-text-muted' || 'color-on-surface-variant' =>
        dark ? const Color(0xFFE2E8F0) : const Color(0xFF1E293B),
      'color-border' =>
        dark ? const Color(0xFF94A3B8) : const Color(0xFF475569),
      'color-outline' =>
        dark ? const Color(0xFFCBD5E1) : const Color(0xFF334155),
      'color-primary' || 'brand-primary' =>
        dark ? const Color(0xFF60A5FA) : const Color(0xFF1D4ED8),
      'color-focus-ring' || 'brand-focus-ring' =>
        dark ? const Color(0xFF93C5FD) : const Color(0xFF1D4ED8),
      _ => null,
    };
    if (hcMatch != null) {
      return hcMatch;
    }
  }
  return switch (key) {
    'color-surface' => dark ? const Color(0xFF0B0F19) : const Color(0xFFFFFFFF),
    'color-surface-subtle' || 'color-surface-container-low' =>
      dark ? const Color(0xFF111827) : const Color(0xFFF8FAFC),
    'color-surface-container' ||
    'color-surface-variant' ||
    'color-secondary-container' =>
      dark ? const Color(0xFF1E293B) : const Color(0xFFF1F5F9),
    'color-surface-container-high' ||
    'color-primary-container' ||
    'color-outline-variant' =>
      dark ? const Color(0xFF334155) : const Color(0xFFE2E8F0),
    'color-surface-elevated' =>
      dark ? const Color(0xFF1E293B) : const Color(0xFFFFFFFF),
    'color-surface-overlay' =>
      dark ? const Color(0xBF000000) : const Color(0x730F172A),
    'color-background' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-text' ||
    'color-on-surface' ||
    'color-on-background' ||
    'color-on-primary-container' =>
      dark ? const Color(0xFFF8FAFC) : const Color(0xFF0F172A),
    'color-text-muted' || 'color-secondary' =>
      dark ? const Color(0xFF94A3B8) : const Color(0xFF475569),
    'color-on-surface-variant' =>
      dark ? const Color(0xFF94A3B8) : const Color(0xFF64748B),
    'color-on-secondary' || 'color-on-tertiary' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-on-secondary-container' =>
      dark ? const Color(0xFFF1F5F9) : const Color(0xFF1E293B),
    'color-tertiary' =>
      dark ? const Color(0xFFCBD5E1) : const Color(0xFF64748B),
    'color-outline' => dark ? const Color(0xFF475569) : const Color(0xFFCBD5E1),
    'color-error-container' =>
      dark ? const Color(0xFF7F1D1D) : const Color(0xFFFEF2F2),
    'color-on-error-container' =>
      dark ? const Color(0xFFFECACA) : const Color(0xFF7F1D1D),
    'color-scrim' => const Color(0xFF000000),
    'color-text-subtle' => const Color(0xFF64748B),
    'color-text-disabled' =>
      dark ? const Color(0xFF475569) : const Color(0xFF94A3B8),
    'color-text-inverse' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-primary' ||
    'brand-primary' => dark ? const Color(0xFF3B82F6) : const Color(0xFF2563EB),
    'color-primary-hover' || 'brand-primary-hover' =>
      dark ? const Color(0xFF60A5FA) : const Color(0xFF1D4ED8),
    'color-primary-active' || 'brand-primary-active' =>
      dark ? const Color(0xFF93C5FD) : const Color(0xFF1E40AF),
    'color-primary-subtle' || 'brand-primary-subtle' =>
      dark ? const Color(0xFF1E293B) : const Color(0xFFEFF6FF),
    'color-on-primary' =>
      dark ? const Color(0xFF0B0F19) : const Color(0xFFFFFFFF),
    'color-accent' => dark ? const Color(0xFF38BDF8) : const Color(0xFF0284C7),
    'color-accent-subtle' =>
      dark ? const Color(0xFF0C4A6E) : const Color(0xFFF0F9FF),
    'color-on-accent' =>
      dark ? const Color(0xFF082F49) : const Color(0xFFFFFFFF),
    'color-focus-ring' || 'brand-focus-ring' =>
      dark ? const Color(0xFF60A5FA) : const Color(0xFF2563EB),
    'color-border' => dark ? const Color(0xFF1E293B) : const Color(0xFFE2E8F0),
    'color-border-subtle' =>
      dark ? const Color(0xFF161E2E) : const Color(0xFFF1F5F9),
    'color-border-hover' =>
      dark ? const Color(0xFF334155) : const Color(0xFFCBD5E1),
    'color-border-focus' =>
      dark ? const Color(0xFF60A5FA) : const Color(0xFF2563EB),
    'color-success' => dark ? const Color(0xFF22C55E) : const Color(0xFF16A34A),
    'color-success-subtle' =>
      dark ? const Color(0xFF14532D) : const Color(0xFFF0FDF4),
    'color-on-success' =>
      dark ? const Color(0xFF052E16) : const Color(0xFFFFFFFF),
    'color-on-success-subtle' =>
      dark ? const Color(0xFFBBF7D0) : const Color(0xFF14532D),
    'color-warning' => dark ? const Color(0xFFFBBF24) : const Color(0xFFD97706),
    'color-warning-subtle' =>
      dark ? const Color(0x1FFBBF24) : const Color(0x14F59E0B),
    'color-on-warning' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-on-warning-subtle' =>
      dark ? const Color(0xFFFEF3C7) : const Color(0xFF78350F),
    'color-error' => dark ? const Color(0xFFF87171) : const Color(0xFFDC2626),
    'color-error-hover' =>
      dark ? const Color(0xFFF87171) : const Color(0xFFB91C1C),
    'color-error-subtle' =>
      dark ? const Color(0x1FF87171) : const Color(0x14EF4444),
    'color-on-error' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-on-error-subtle' =>
      dark ? const Color(0xFFFECACA) : const Color(0xFF7F1D1D),
    'color-fatal' => dark ? const Color(0xFFEF4444) : const Color(0xFFB91C1C),
    'color-fatal-subtle' =>
      dark ? const Color(0x26EF4444) : const Color(0x1ADC2626),
    'color-on-fatal' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-on-fatal-subtle' =>
      dark ? const Color(0xFFFECACA) : const Color(0xFF7F1D1D),
    'color-info' => dark ? const Color(0xFF38BDF8) : const Color(0xFF0284C7),
    'color-info-subtle' =>
      dark ? const Color(0x1F38BDF8) : const Color(0x140EA5E9),
    'color-on-info' => dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'color-on-info-subtle' =>
      dark ? const Color(0xFFBAE6FD) : const Color(0xFF0C4A6E),
    'color-comp-badge' =>
      dark ? const Color(0xFFA78BFA) : const Color(0xFF7C3AED),
    'color-comp-badge-subtle' =>
      dark ? const Color(0x26A78BFA) : const Color(0x1A7C3AED),
    'studio-surface-canvas' || 'sys-color-studio-surface-canvas' =>
      dark ? const Color(0xFF020617) : const Color(0xFFE2E8F0),
    'studio-canvas-dot' || 'sys-color-studio-canvas-dot' =>
      dark ? const Color(0xFF334155) : const Color(0xFF94A3B8),
    'studio-surface-panel' || 'sys-color-studio-surface-panel' =>
      dark ? const Color(0xFF090D16) : const Color(0xFFFFFFFF),
    'studio-surface-chrome' || 'sys-color-studio-surface-chrome' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFF8FAFC),
    'studio-surface-well' || 'sys-color-studio-surface-well' =>
      dark ? const Color(0xFF050811) : const Color(0xFFF1F5F9),
    'studio-surface-footer' || 'sys-color-studio-surface-footer' =>
      dark ? const Color(0xFF070B13) : const Color(0xFFF8FAFC),
    'studio-surface-card' || 'sys-color-studio-surface-card' =>
      dark ? const Color(0xFF0F172A) : const Color(0xFFFFFFFF),
    'studio-surface-subtle' || 'sys-color-studio-surface-subtle' =>
      dark ? const Color(0x08FFFFFF) : const Color(0xFFF8FAFC),
    'studio-border' => dark ? const Color(0xFF1E293B) : const Color(0xFFCBD5E1),
    'studio-border-hover' =>
      dark ? const Color(0xFF334155) : const Color(0xFF94A3B8),
    'studio-accent' || 'studio-tab-underline-active' =>
      dark ? const Color(0xFF38BDF8) : const Color(0xFF0284C7),
    'studio-pill-bg' || 'sys-color-studio-pill-bg' =>
      dark ? const Color(0xFF090D16) : const Color(0xFFE2E8F0),
    'studio-pill-bg-active' || 'sys-color-studio-pill-bg-active' =>
      dark ? const Color(0xFF334155) : const Color(0xFFFFFFFF),
    'studio-pill-border-active' || 'sys-color-studio-pill-border-active' =>
      dark ? const Color(0xFF475569) : const Color(0xFF94A3B8),
    'studio-pill-text-active' || 'sys-color-studio-pill-text-active' =>
      dark ? const Color(0xFFF8FAFC) : const Color(0xFF0F172A),
    'studio-pill-text' || 'sys-color-studio-pill-text' =>
      dark ? const Color(0xFF94A3B8) : const Color(0xFF475569),
    'studio-path-bg' || 'sys-color-studio-path-bg' =>
      dark ? const Color(0xFF090D16) : const Color(0xFFF1F5F9),
    'studio-path-text' || 'sys-color-studio-path-text' =>
      dark ? const Color(0xFF38BDF8) : const Color(0xFF0369A1),
    'studio-server-active-bg' ||
    'sys-color-studio-server-active-bg' => const Color(0xFF15803D),
    'studio-server-active-text' ||
    'sys-color-studio-server-active-text' => const Color(0xFFFFFFFF),
    'studio-device-bezel' ||
    'sys-color-studio-device-bezel' => const Color(0xFF334155),
    'studio-telemetry-value' || 'sys-color-studio-telemetry-value' =>
      dark ? const Color(0xFFCBD5E1) : const Color(0xFF334155),
    'studio-codeframe-bg' || 'sys-color-studio-codeframe-bg' =>
      dark ? const Color(0x8C020617) : const Color(0xFFF8FAFC),
    'studio-codeframe-border' || 'sys-color-studio-codeframe-border' =>
      dark ? const Color(0x14FFFFFF) : const Color(0xFFCBD5E1),
    'studio-codeframe-text' || 'sys-color-studio-codeframe-text' =>
      dark ? const Color(0xFFCBD5E1) : const Color(0xFF1E293B),
    _ => null,
  };
}

/// Resolves an Aether dimension token key in dp, consulting viewport runtime
/// theme variables first when [viewportPtr] is non-zero, or `null` if
/// unset/unknown.
double? resolveAetherTokenDimensionDp(String tokenKey, {int viewportPtr = 0}) {
  if (tokenKey.isEmpty) {
    return null;
  }
  final normalized = _normalizeTokenKey(tokenKey);
  if (normalized.isEmpty) {
    return null;
  }
  if (viewportPtr != 0) {
    final themeVar = lookupAetherThemeVariable(viewportPtr, normalized);
    if (themeVar != null && themeVar.isNotEmpty) {
      var t = themeVar.trim().toLowerCase();
      var scale = 1.0;
      if (t.endsWith('rem')) {
        t = t.substring(0, t.length - 3).trim();
        scale = 16.0;
      } else if (t.endsWith('px') || t.endsWith('dp') || t.endsWith('sp')) {
        t = t.substring(0, t.length - 2).trim();
      }
      final parsed = double.tryParse(t);
      if (parsed != null && parsed.isFinite) {
        return parsed * scale;
      }
    }
  }
  _syncTokenCachesWithGeneration();
  if (_tokenDimensionCache.containsKey(normalized)) {
    return _tokenDimensionCache[normalized];
  }
  final val = withUtf8Bytes(normalized, core.c_aether_resolve_dimension_dp);
  final resolved = (val.isFinite && val >= 0)
      ? val
      : _fallbackTokenDimensionDp(normalized);
  _tokenDimensionCache[normalized] = resolved;
  return resolved;
}

/// Resolves a string design token key (`c_aether_resolve_string_token_key`),
/// consulting viewport runtime theme variables first when [viewportPtr] is
/// non-zero, or `null` when undefined.
String? resolveAetherTokenString(String tokenKey, {int viewportPtr = 0}) {
  if (tokenKey.isEmpty) {
    return null;
  }
  final normalized = _normalizeTokenKey(tokenKey);
  if (normalized.isEmpty) {
    return null;
  }
  if (viewportPtr != 0) {
    final themeVar = lookupAetherThemeVariable(viewportPtr, normalized);
    if (themeVar != null && themeVar.isNotEmpty) {
      return themeVar;
    }
  }
  _syncTokenCachesWithGeneration();
  if (_tokenStringCache.containsKey(normalized)) {
    return _tokenStringCache[normalized];
  }
  final resolved = withUtf8Bytes(normalized, (keyPtr, keyLen) {
    const inlineCap = 256;
    final buf = pkg_ffi.calloc<ffi.Uint8>(inlineCap);
    try {
      final len = core.c_aether_resolve_string_token_key(
        keyPtr,
        keyLen,
        buf,
        inlineCap,
      );
      if (len <= 0) {
        return null;
      }
      if (len <= inlineCap) {
        return utf8.decode(buf.asTypedList(len), allowMalformed: true);
      }
      final full = pkg_ffi.calloc<ffi.Uint8>(len);
      try {
        final copied = core.c_aether_read_result_bytes(full, len);
        return utf8.decode(full.asTypedList(copied), allowMalformed: true);
      } finally {
        pkg_ffi.calloc.free(full);
      }
    } finally {
      pkg_ffi.calloc.free(buf);
    }
  });
  _tokenStringCache[normalized] = resolved;
  return resolved;
}

/// Resolves a font-family string design token (e.g. `font-sans: "Inter, sans-serif"`)
/// down to its named (non-generic) families, or `null` when undefined.
String? resolveAetherTokenFontFamily(String tokenKey, {int viewportPtr = 0}) {
  final raw = resolveAetherTokenString(tokenKey, viewportPtr: viewportPtr);
  if (raw == null || raw.trim().isEmpty) {
    return null;
  }
  for (final part in raw.split(',')) {
    var f = part.trim();
    if (f.length >= 2 &&
        ((f.startsWith('"') && f.endsWith('"')) ||
            (f.startsWith("'") && f.endsWith("'")))) {
      f = f.substring(1, f.length - 1).trim();
    }
    if (f.isEmpty) {
      continue;
    }
    final lower = f.toLowerCase();
    if (lower == 'sans-serif' ||
        lower == 'serif' ||
        lower == 'monospace' ||
        lower == 'system-ui' ||
        lower == 'ui-sans-serif' ||
        lower == 'ui-serif' ||
        lower == 'ui-monospace') {
      continue;
    }
    return AppFonts.instance.canonicalFamilyName(f) ?? f;
  }
  return null;
}

/// Resolves a `surfaceMaterial` design token key via
/// `c_aether_resolve_material_token_key` (`0` when undefined).
int resolveAetherMaterialTokenKey(String tokenKey) {
  if (tokenKey.isEmpty) {
    return 0;
  }
  final normalized = _normalizeTokenKey(tokenKey);
  if (normalized.isEmpty) {
    return 0;
  }
  _syncTokenCachesWithGeneration();
  final cached = _tokenMaterialCache[normalized];
  if (cached != null) {
    return cached;
  }
  final raw = withUtf8Bytes(
    normalized,
    core.c_aether_resolve_material_token_key,
  );
  _tokenMaterialCache[normalized] = raw;
  return raw;
}

/// Resolves [node]'s `surface_material` (`UpbTreeStyle.kt:surfaceMaterialVal` /
/// `UpbTreeStyle.cs:SurfaceMaterialKind`): typed enum first, then
/// `c_aether_resolve_material_token_key`, then viewport runtime theme variable,
/// then token key keyword fallback.
SurfaceMaterial resolveAetherSurfaceMaterial(int viewportPtr, UpbNode node) {
  if (viewportPtr == 0 || !node.isValid) {
    return SurfaceMaterial.unspecified;
  }
  if (node.hasLayoutStyleSurfaceMaterialMaterial(viewportPtr)) {
    final direct = SurfaceMaterial.fromValue(
      node.layoutStyleSurfaceMaterialMaterial(viewportPtr),
    );
    if (direct != null && direct != SurfaceMaterial.unspecified) {
      return direct;
    }
  }
  if (node.hasLayoutStyleSurfaceMaterialTokenKey(viewportPtr)) {
    final key = node.layoutStyleSurfaceMaterialTokenKey(viewportPtr);
    final raw = resolveAetherMaterialTokenKey(key);
    if (raw > 0) {
      final fromToken = SurfaceMaterial.fromValue(raw);
      if (fromToken != null && fromToken != SurfaceMaterial.unspecified) {
        return fromToken;
      }
    }
    final themeVar = lookupAetherThemeVariable(viewportPtr, key);
    if (themeVar != null && themeVar.isNotEmpty) {
      final parsed = _parseSurfaceMaterialKeyword(themeVar);
      if (parsed != null) {
        return parsed;
      }
    }
    final fallback = _parseSurfaceMaterialKeyword(key);
    if (fallback != null) {
      return fallback;
    }
  }
  return SurfaceMaterial.unspecified;
}

SurfaceMaterial? _parseSurfaceMaterialKeyword(String raw) {
  final lower = raw.trim().toLowerCase();
  if (lower == 'none' || lower == 'solid') {
    return SurfaceMaterial.noneVariant;
  }
  if (lower.contains('ultra-thin') ||
      lower.contains('ultrathin') ||
      lower.contains('ultra_thin')) {
    return SurfaceMaterial.ultraThin;
  }
  if (lower.contains('liquid-glass-clear') ||
      lower.contains('liquidglassclear') ||
      lower.contains('liquid_glass_clear')) {
    return SurfaceMaterial.liquidGlassClear;
  }
  if (lower.contains('liquid-glass') ||
      lower.contains('liquidglass') ||
      lower.contains('liquid_glass')) {
    return SurfaceMaterial.liquidGlass;
  }
  if (lower.contains('thin')) {
    return SurfaceMaterial.thin;
  }
  if (lower.contains('thick')) {
    return SurfaceMaterial.thick;
  }
  if (lower.contains('chrome')) {
    return SurfaceMaterial.chrome;
  }
  if (lower.contains('tonal')) {
    return SurfaceMaterial.tonal;
  }
  if (lower.contains('regular')) {
    return SurfaceMaterial.regular;
  }
  return null;
}

double? _fallbackTokenDimensionDp(String rawKey) {
  final key = rawKey.startsWith('--') ? rawKey.substring(2) : rawKey;
  return switch (key) {
    'radius-none' => 0.0,
    'radius-xs' => 2.0,
    'radius-sm' => 4.0,
    'radius-md' => 8.0,
    'radius-lg' => 12.0,
    'radius-xl' => 16.0,
    'radius-full' => 9999.0,
    'space-0' => 0.0,
    'space-1' => 4.0,
    'space-2' => 8.0,
    'space-3' => 12.0,
    'space-4' => 16.0,
    'space-5' => 20.0,
    'space-6' => 24.0,
    'space-8' => 32.0,
    'space-10' => 40.0,
    'space-12' => 48.0,
    'text-xs' => 12.0,
    'text-sm' => 14.0,
    'text-base' => 16.0,
    'text-lg' => 18.0,
    'text-xl' => 20.0,
    'text-2xl' => 24.0,
    'text-3xl' => 30.0,
    'leading-none' => 1.0,
    'leading-tight' => 1.25,
    'leading-snug' => 1.375,
    'leading-normal' => 1.5,
    'leading-relaxed' => 1.65,
    _ => null,
  };
}

/// Resolves a node's CSS `accent-color` (`layout_style.accent_color`), or
/// `null` if unset.
Color? resolveAetherNodeAccentColor({
  required int viewportPtr,
  required UpbNode node,
  required bool isDark,
  bool isHighContrast = false,
}) {
  if (node.hasLayoutStyleAccentColorArgb(viewportPtr)) {
    return Color(node.layoutStyleAccentColorArgb(viewportPtr));
  }
  final tokenKey = node.layoutStyleAccentColorTokenKey(viewportPtr);
  if (tokenKey.isNotEmpty) {
    return resolveAetherTokenColor(
      tokenKey,
      dark: isDark,
      highContrast: isHighContrast,
      viewportPtr: viewportPtr,
    );
  }
  return null;
}

/// The role-token name of a button variant (`.ae-button-danger` reads
/// `--button-danger-bg`), or `null` for a variant with no web role class.
String? _buttonRoleName(ComponentVariant? variant) => switch (variant) {
  ComponentVariant.primary => 'primary',
  ComponentVariant.secondary => 'secondary',
  ComponentVariant.outline => 'outline',
  ComponentVariant.ghost => 'ghost',
  ComponentVariant.destructive => 'danger',
  _ => null,
};

/// The app's `--button-<variant>-<slot>` role token (`button.secondary.bg` in
/// `tokens.json`), or `null` when it defines none, so the semantic default
/// applies, as the web's `var(--button-secondary-bg, var(--color-...))` does.
Color? _buttonRoleColor(
  ComponentVariant? variant,
  String slot, {
  required bool dark,
  required bool highContrast,
  required int viewportPtr,
}) {
  final role = _buttonRoleName(variant);
  if (role == null) {
    return null;
  }
  return resolveAetherTokenColor(
    'button-$role-$slot',
    dark: dark,
    highContrast: highContrast,
    viewportPtr: viewportPtr,
  );
}

/// Resolves the default foreground text/icon color for a `NODE_TYPE_BUTTON`
/// based on its `ComponentVariant`, or `null` if unspecified.
Color? resolveAetherButtonContentColor({
  required int viewportPtr,
  required UpbNode node,
  required bool isDark,
  bool isHighContrast = false,
}) {
  if (node.hasLayoutStyleTextStyleColorArgb(viewportPtr)) {
    return Color(node.layoutStyleTextStyleColorArgb(viewportPtr));
  }
  final explicitToken = node.layoutStyleTextStyleColorTokenKey(viewportPtr);
  if (explicitToken.isNotEmpty) {
    final c = resolveAetherTokenColor(
      explicitToken,
      dark: isDark,
      highContrast: isHighContrast,
      viewportPtr: viewportPtr,
    );
    if (c != null) {
      return c;
    }
  }
  final rawVariant = ComponentVariant.fromValue(node.variant(viewportPtr));
  final variant =
      (rawVariant == null || rawVariant == ComponentVariant.unspecified)
      ? (node.style(viewportPtr) == 0 ? ComponentVariant.primary : null)
      : rawVariant;
  final roleFg = _buttonRoleColor(
    rawVariant,
    'fg',
    dark: isDark,
    highContrast: isHighContrast,
    viewportPtr: viewportPtr,
  );
  if (roleFg != null) {
    return roleFg;
  }
  return switch (variant) {
    ComponentVariant.primary => resolveAetherTokenColor(
      'color-on-primary',
      dark: isDark,
      highContrast: isHighContrast,
      viewportPtr: viewportPtr,
    ),
    ComponentVariant.secondary ||
    ComponentVariant.ghost => resolveAetherTokenColor(
      'color-text',
      dark: isDark,
      highContrast: isHighContrast,
      viewportPtr: viewportPtr,
    ),
    ComponentVariant.outline => resolveAetherTokenColor(
      'color-primary',
      dark: isDark,
      highContrast: isHighContrast,
      viewportPtr: viewportPtr,
    ),
    ComponentVariant.destructive => resolveAetherTokenColor(
      'color-on-error',
      dark: isDark,
      highContrast: isHighContrast,
      viewportPtr: viewportPtr,
    ),
    _ => null,
  };
}

/// Resolved 2D CSS transform (`translate`, `scale`, `rotate`, `skew`, and
/// `transform-origin`) read from `UpbNode.layout_style.transform`.
final class ResolvedTransform {
  /// Creates a resolved CSS transform.
  const ResolvedTransform({
    this.translateXDp = 0.0,
    this.translateXPercent = 0.0,
    this.translateYDp = 0.0,
    this.translateYPercent = 0.0,
    this.scaleX = 1.0,
    this.scaleY = 1.0,
    this.rotateDeg = 0.0,
    this.skewXDeg = 0.0,
    this.skewYDeg = 0.0,
    this.originAlignment = Alignment.center,
    this.originOffset = Offset.zero,
  });

  /// Horizontal translation in logical pixels (dp).
  final double translateXDp;

  /// Horizontal translation as a fraction of the node's width (`1.0 = 100%`).
  final double translateXPercent;

  /// Vertical translation in logical pixels (dp).
  final double translateYDp;

  /// Vertical translation as a fraction of the node's height (`1.0 = 100%`).
  final double translateYPercent;

  /// Horizontal scale factor (`1.0` = unscaled).
  final double scaleX;

  /// Vertical scale factor (`1.0` = unscaled).
  final double scaleY;

  /// Clockwise rotation in degrees.
  final double rotateDeg;

  /// Horizontal skew angle in degrees.
  final double skewXDeg;

  /// Vertical skew angle in degrees.
  final double skewYDeg;

  /// Fractional alignment for `transform-origin` (default [Alignment.center]).
  final Alignment originAlignment;

  /// Additional pixel offset for `transform-origin`.
  final Offset originOffset;

  /// Whether this transform requires the widget's laid-out size (`%` translate).
  bool get hasPercentTranslation =>
      translateXPercent != 0.0 || translateYPercent != 0.0;

  /// Whether all transform components are identity.
  bool get isIdentity =>
      translateXDp == 0.0 &&
      translateXPercent == 0.0 &&
      translateYDp == 0.0 &&
      translateYPercent == 0.0 &&
      scaleX == 1.0 &&
      scaleY == 1.0 &&
      rotateDeg == 0.0 &&
      skewXDeg == 0.0 &&
      skewYDeg == 0.0;

  /// Builds a 4x4 transformation [Matrix4] given optional [size] for `%`
  /// translations.
  Matrix4 toMatrix4([Size size = Size.zero]) {
    final tx = translateXDp + translateXPercent * size.width;
    final ty = translateYDp + translateYPercent * size.height;
    final mat = Matrix4.translationValues(tx, ty, 0.0);
    if (rotateDeg != 0.0) {
      mat.rotateZ(rotateDeg * (math.pi / 180.0));
    }
    if (skewXDeg != 0.0 || skewYDeg != 0.0) {
      final skewMat = Matrix4.identity();
      if (skewXDeg != 0.0) {
        skewMat.setEntry(0, 1, math.tan(skewXDeg * (math.pi / 180.0)));
      }
      if (skewYDeg != 0.0) {
        skewMat.setEntry(1, 0, math.tan(skewYDeg * (math.pi / 180.0)));
      }
      mat.multiply(skewMat);
    }
    if (scaleX != 1.0 || scaleY != 1.0) {
      mat.multiply(Matrix4.diagonal3Values(scaleX, scaleY, 1.0));
    }
    return mat;
  }

  /// Parses a CSS `transform-origin` string into `(Alignment, Offset)`.
  static (Alignment, Offset) parseTransformOrigin(String raw) {
    final trimmed = raw.trim().toLowerCase();
    if (trimmed.isEmpty) {
      return (Alignment.center, Offset.zero);
    }
    final parts = trimmed.split(RegExp(r'\s+'));
    (double, double)? parseAxis(String tok) {
      switch (tok) {
        case 'left' || 'top':
          return (0.0, 0.0);
        case 'center':
          return (0.5, 0.0);
        case 'right' || 'bottom':
          return (1.0, 0.0);
        default:
          if (tok.endsWith('%')) {
            final v = double.tryParse(tok.substring(0, tok.length - 1));
            return v != null ? (v / 100.0, 0.0) : null;
          }
          if (tok.endsWith('px') || tok.endsWith('dp')) {
            final v = double.tryParse(tok.substring(0, tok.length - 2));
            return v != null ? (0.0, v) : null;
          }
          final v = double.tryParse(tok);
          return v != null ? (0.0, v) : null;
      }
    }

    final swap =
        parts[0] == 'top' ||
        parts[0] == 'bottom' ||
        (parts.length > 1 && (parts[1] == 'left' || parts[1] == 'right'));
    final String xTok;
    final String yTok;
    if (parts.length == 1 && swap) {
      xTok = 'center';
      yTok = parts[0];
    } else if (parts.length == 1) {
      xTok = parts[0];
      yTok = 'center';
    } else if (swap) {
      xTok = parts[1];
      yTok = parts[0];
    } else {
      xTok = parts[0];
      yTok = parts[1];
    }

    final x = parseAxis(xTok);
    final y = parseAxis(yTok);
    if (x == null || y == null) {
      return (Alignment.center, Offset.zero);
    }
    return (Alignment(x.$1 * 2.0 - 1.0, y.$1 * 2.0 - 1.0), Offset(x.$2, y.$2));
  }
}

/// Single resolved border side preserving `solid`, `dashed`, and `dotted`
/// stroke styles.
final class ResolvedBorderSide {
  /// Creates a resolved border side.
  const ResolvedBorderSide({
    required this.width,
    required this.color,
    required this.style,
  });

  /// Stroke width in dp.
  final double width;

  /// Stroke color.
  final Color color;

  /// Stroke style (`solid`, `dashed`, `dotted`, `noneVariant`).
  final AetherBorderStyle style;

  /// Whether this side is `dashed` or `dotted` (painted via foreground painter).
  bool get isDashedOrDotted =>
      style == AetherBorderStyle.dashed || style == AetherBorderStyle.dotted;

  /// Converts a `solid` side to a Flutter [BorderSide] (`BorderSide.none` for
  /// `dashed`/`dotted` or `noneVariant`).
  BorderSide toFlutterSolidSide() =>
      style == AetherBorderStyle.solid && width > 0
      ? BorderSide(width: width, color: color)
      : BorderSide.none;
}

/// Resolved 4-side border specification for foreground `dashed`/`dotted`
/// painting.
final class ResolvedBorderSides {
  /// Creates resolved 4-side borders.
  const ResolvedBorderSides({
    this.top,
    this.right,
    this.bottom,
    this.left,
    this.isUniform = false,
  });

  /// Top side.
  final ResolvedBorderSide? top;

  /// Right side.
  final ResolvedBorderSide? right;

  /// Bottom side.
  final ResolvedBorderSide? bottom;

  /// Left side.
  final ResolvedBorderSide? left;

  /// Whether all 4 sides share an identical uniform border.
  final bool isUniform;

  /// Whether any side is `dashed` or `dotted`.
  bool get hasDashedOrDotted =>
      (top?.isDashedOrDotted ?? false) ||
      (right?.isDashedOrDotted ?? false) ||
      (bottom?.isDashedOrDotted ?? false) ||
      (left?.isDashedOrDotted ?? false);
}

/// Resolved CSS `outline` (`width`, `style`, `color`, `offset`).
final class ResolvedOutline {
  /// Creates a resolved outline.
  const ResolvedOutline({
    required this.width,
    required this.color,
    required this.style,
    this.offset = 0.0,
  });

  /// Outline stroke width in dp.
  final double width;

  /// Outline stroke color.
  final Color color;

  /// Outline stroke style (`solid`, `dashed`, `dotted`).
  final AetherBorderStyle style;

  /// Outline offset from the border box in dp.
  final double offset;
}

/// Foreground [CustomPainter] for `dashed`/`dotted` borders, CSS `outline`, and
/// `inset` box shadows.
final class BoxForegroundPainter extends CustomPainter {
  /// Creates a foreground painter for non-standard box strokes and inset
  /// shadows.
  const BoxForegroundPainter({
    this.borderRadius,
    this.dashedDottedBorders,
    this.outline,
    this.insetShadows,
  });

  /// Box corner radii.
  final BorderRadius? borderRadius;

  /// Optional `dashed`/`dotted` border sides.
  final ResolvedBorderSides? dashedDottedBorders;

  /// Optional CSS `outline`.
  final ResolvedOutline? outline;

  /// Optional `inset` box shadows.
  final List<BoxShadow>? insetShadows;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    final rrect = borderRadius != null
        ? borderRadius!.toRRect(rect)
        : RRect.fromRectXY(rect, 0, 0);

    final insets = insetShadows;
    if (insets != null && insets.isNotEmpty) {
      for (final shadow in insets) {
        canvas.save();
        if (borderRadius != null) {
          canvas.clipRRect(rrect);
        } else {
          canvas.clipRect(rect);
        }
        final spread = shadow.spreadRadius;
        final innerRRect = _adjustRRect(
          rrect.scaleRadii(),
          -spread,
        ).shift(shadow.offset);
        final outerRect = rect.inflate(
          math.max(shadow.blurRadius * 2.0, 24.0) +
              shadow.offset.distance +
              spread.abs(),
        );
        final shadowPath = Path()
          ..fillType = PathFillType.evenOdd
          ..addRect(outerRect)
          ..addRRect(innerRRect);
        final paint = Paint()..color = shadow.color;
        if (shadow.blurRadius > 0) {
          paint.maskFilter = ui.MaskFilter.blur(
            ui.BlurStyle.normal,
            shadow.blurSigma,
          );
        }
        canvas.drawPath(shadowPath, paint);
        canvas.restore();
      }
    }

    final borders = dashedDottedBorders;
    if (borders != null && borders.hasDashedOrDotted) {
      if (borders.isUniform &&
          borders.top != null &&
          borders.top!.isDashedOrDotted) {
        final side = borders.top!;
        final half = side.width / 2.0;
        final Path path;
        if (rrect.isRect) {
          path = Path()..addRect(rect.deflate(half));
        } else {
          path = Path()..addRRect(_adjustRRect(rrect.scaleRadii(), -half));
        }
        _drawStyledPath(canvas, path, side.width, side.color, side.style);
      } else {
        void drawSide(ResolvedBorderSide? s, Offset p1, Offset p2) {
          if (s == null || !s.isDashedOrDotted || s.width <= 0) {
            return;
          }
          final path = Path()
            ..moveTo(p1.dx, p1.dy)
            ..lineTo(p2.dx, p2.dy);
          _drawStyledPath(canvas, path, s.width, s.color, s.style);
        }

        if (borders.top != null) {
          final y = borders.top!.width / 2.0;
          drawSide(borders.top, Offset(0, y), Offset(size.width, y));
        }
        if (borders.bottom != null) {
          final y = size.height - borders.bottom!.width / 2.0;
          drawSide(borders.bottom, Offset(0, y), Offset(size.width, y));
        }
        if (borders.left != null) {
          final x = borders.left!.width / 2.0;
          drawSide(borders.left, Offset(x, 0), Offset(x, size.height));
        }
        if (borders.right != null) {
          final x = size.width - borders.right!.width / 2.0;
          drawSide(borders.right, Offset(x, 0), Offset(x, size.height));
        }
      }
    }

    final ol = outline;
    if (ol != null &&
        ol.width > 0 &&
        ol.style != AetherBorderStyle.noneVariant) {
      final delta = ol.offset + ol.width / 2.0;
      final Path path;
      if (rrect.isRect) {
        path = Path()..addRect(rect.inflate(delta));
      } else {
        path = Path()..addRRect(_adjustRRect(rrect.scaleRadii(), delta));
      }
      _drawStyledPath(canvas, path, ol.width, ol.color, ol.style);
    }
  }

  static RRect _adjustRRect(RRect rrect, double delta) {
    final outer = rrect.outerRect.inflate(delta);
    Radius adj(Radius r) => (r.x <= 0 && r.y <= 0)
        ? Radius.zero
        : Radius.elliptical(
            math.max(0.0, r.x + delta),
            math.max(0.0, r.y + delta),
          );
    return RRect.fromRectAndCorners(
      outer,
      topLeft: adj(rrect.tlRadius),
      topRight: adj(rrect.trRadius),
      bottomRight: adj(rrect.brRadius),
      bottomLeft: adj(rrect.blRadius),
    );
  }

  static void _drawStyledPath(
    Canvas canvas,
    Path path,
    double width,
    Color color,
    AetherBorderStyle style,
  ) {
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = width
      ..color = color;
    if (style == AetherBorderStyle.solid) {
      canvas.drawPath(path, paint);
      return;
    }
    final isDotted = style == AetherBorderStyle.dotted;
    paint.strokeCap = isDotted ? StrokeCap.round : StrokeCap.butt;
    final dashLen = isDotted ? 0.01 : 3.0 * width;
    final gapLen = isDotted ? 2.0 * width : 3.0 * width;
    final dashedPath = Path();
    for (final metric in path.computeMetrics()) {
      var dist = 0.0;
      while (dist < metric.length) {
        final next = math.min(dist + dashLen, metric.length);
        dashedPath.addPath(metric.extractPath(dist, next), Offset.zero);
        dist += dashLen + gapLen;
      }
    }
    canvas.drawPath(dashedPath, paint);
  }

  @override
  bool shouldRepaint(covariant BoxForegroundPainter oldDelegate) =>
      oldDelegate.borderRadius != borderRadius ||
      oldDelegate.dashedDottedBorders != dashedDottedBorders ||
      oldDelegate.outline != outline ||
      oldDelegate.insetShadows != insetShadows;
}

/// Resolves a 6-arm `DimensionValue` (`auto`, `dp`, `percentage`, `token_key`,
/// `vh`, `vw`) to logical pixels, or `null` when unset / `auto` without
/// [autoFallback].
double? resolveAetherDimensionDp({
  required bool hasAuto,
  required bool Function() readAuto,
  required bool hasDp,
  required double Function() readDp,
  required bool hasTokenKey,
  required String Function() readTokenKey,
  required bool hasPercentage,
  required double Function() readPercentage,
  required bool hasVh,
  required double Function() readVh,
  required bool hasVw,
  required double Function() readVw,
  double referenceLength = 0.0,
  double viewportWidth = 390.0,
  double viewportHeight = 844.0,
  double? autoFallback,
  int viewportPtr = 0,
}) {
  if (hasDp) {
    return readDp();
  }
  if (hasTokenKey) {
    final resolved = resolveAetherTokenDimensionDp(
      readTokenKey(),
      viewportPtr: viewportPtr,
    );
    if (resolved != null) {
      return resolved;
    }
  }
  if (hasPercentage) {
    return readPercentage() * referenceLength;
  }
  if (hasVw) {
    return readVw() * viewportWidth;
  }
  if (hasVh) {
    return readVh() * viewportHeight;
  }
  if (hasAuto && readAuto()) {
    return autoFallback;
  }
  return null;
}

/// Maps an [CssCursor] enum value to a Flutter [MouseCursor], or `null`
/// when unspecified / `auto`.
MouseCursor? resolveAetherCssCursor(CssCursor? cursor) => switch (cursor) {
  null || CssCursor.unspecified || CssCursor.auto => null,
  CssCursor.defaultVariant => SystemMouseCursors.basic,
  CssCursor.noneVariant => SystemMouseCursors.none,
  CssCursor.contextMenu => SystemMouseCursors.contextMenu,
  CssCursor.help => SystemMouseCursors.help,
  CssCursor.pointer => SystemMouseCursors.click,
  CssCursor.progress => SystemMouseCursors.progress,
  CssCursor.wait => SystemMouseCursors.wait,
  CssCursor.cell => SystemMouseCursors.cell,
  CssCursor.crosshair => SystemMouseCursors.precise,
  CssCursor.text => SystemMouseCursors.text,
  CssCursor.verticalText => SystemMouseCursors.verticalText,
  CssCursor.alias => SystemMouseCursors.alias,
  CssCursor.copy => SystemMouseCursors.copy,
  CssCursor.move => SystemMouseCursors.move,
  CssCursor.noDrop => SystemMouseCursors.noDrop,
  CssCursor.notAllowed => SystemMouseCursors.forbidden,
  CssCursor.grab => SystemMouseCursors.grab,
  CssCursor.grabbing => SystemMouseCursors.grabbing,
  CssCursor.allScroll => SystemMouseCursors.allScroll,
  CssCursor.colResize => SystemMouseCursors.resizeColumn,
  CssCursor.rowResize => SystemMouseCursors.resizeRow,
  CssCursor.nResize => SystemMouseCursors.resizeUp,
  CssCursor.eResize => SystemMouseCursors.resizeRight,
  CssCursor.sResize => SystemMouseCursors.resizeDown,
  CssCursor.wResize => SystemMouseCursors.resizeLeft,
  CssCursor.neResize => SystemMouseCursors.resizeUpRight,
  CssCursor.nwResize => SystemMouseCursors.resizeUpLeft,
  CssCursor.seResize => SystemMouseCursors.resizeDownRight,
  CssCursor.swResize => SystemMouseCursors.resizeDownLeft,
  CssCursor.ewResize => SystemMouseCursors.resizeLeftRight,
  CssCursor.nsResize => SystemMouseCursors.resizeUpDown,
  CssCursor.neswResize => SystemMouseCursors.resizeUpRightDownLeft,
  CssCursor.nwseResize => SystemMouseCursors.resizeUpLeftDownRight,
  CssCursor.zoomIn => SystemMouseCursors.zoomIn,
  CssCursor.zoomOut => SystemMouseCursors.zoomOut,
};

/// Resolved `LayoutStyle.touch_feedback` configuration for press highlights.
final class ResolvedTouchFeedback {
  /// Creates resolved touch feedback metadata.
  const ResolvedTouchFeedback({
    this.enabled,
    this.clipToView,
    this.color,
    this.radiusDp,
    this.cornerRadiusDp,
  });

  /// Explicit `enabled` override (`false` suppresses press ripple/highlight).
  final bool? enabled;

  /// Whether the press highlight clips to the node's bounds (default `true`).
  final bool? clipToView;

  /// Explicit highlight/ripple color.
  final Color? color;

  /// Optional circular ripple radius in dp.
  final double? radiusDp;

  /// Optional press highlight corner radius in dp.
  final double? cornerRadiusDp;
}

/// Corner-radius specification supporting percentage (`50%`) radii resolved
/// against the laid-out box [Size].
final class FractionalBorderRadius {
  /// Creates a fractional border-radius descriptor.
  const FractionalBorderRadius({
    this.topLeftDp = 0.0,
    this.topLeftPct = 0.0,
    this.topRightDp = 0.0,
    this.topRightPct = 0.0,
    this.bottomLeftDp = 0.0,
    this.bottomLeftPct = 0.0,
    this.bottomRightDp = 0.0,
    this.bottomRightPct = 0.0,
  });

  final double topLeftDp;
  final double topLeftPct;
  final double topRightDp;
  final double topRightPct;
  final double bottomLeftDp;
  final double bottomLeftPct;
  final double bottomRightDp;
  final double bottomRightPct;

  /// Whether any corner uses a percentage of the box dimensions.
  bool get hasPercentage =>
      topLeftPct > 0 ||
      topRightPct > 0 ||
      bottomLeftPct > 0 ||
      bottomRightPct > 0;

  /// Resolves concrete elliptical [BorderRadius] against [size].
  BorderRadius resolveForSize(Size size) {
    Radius corner(double dp, double pct) {
      if (pct > 0 && size.width > 0 && size.height > 0) {
        return Radius.elliptical(
          math.max(0.0, dp + pct * size.width),
          math.max(0.0, dp + pct * size.height),
        );
      }
      final fallback = pct > 0
          ? math.max(dp, pct * math.min(size.width, size.height))
          : dp;
      return Radius.circular(math.max(0.0, fallback));
    }

    return BorderRadius.only(
      topLeft: corner(topLeftDp, topLeftPct),
      topRight: corner(topRightDp, topRightPct),
      bottomLeft: corner(bottomLeftDp, bottomLeftPct),
      bottomRight: corner(bottomRightDp, bottomRightPct),
    );
  }
}

final class _TileAxis {
  const _TileAxis._({this.dp, this.fraction});
  const _TileAxis.auto() : dp = null, fraction = null;
  const _TileAxis.dp(double v) : dp = v, fraction = null;
  const _TileAxis.fraction(double f) : dp = null, fraction = f;

  final double? dp;
  final double? fraction;

  bool get isAuto => dp == null && fraction == null;

  double resolve(double boxLength) {
    if (dp != null) {
      return dp!;
    }
    if (fraction != null) {
      return fraction! * boxLength;
    }
    return boxLength;
  }
}

final class _BackgroundTile {
  const _BackgroundTile(this.width, this.height);

  final _TileAxis width;
  final _TileAxis height;

  static _BackgroundTile? parse(String raw) {
    final first = raw.split(',').first.trim().toLowerCase();
    if (first.isEmpty || first == 'cover' || first == 'contain') {
      return null;
    }
    final tokens = first
        .split(RegExp(r'\s+'))
        .where((t) => t.isNotEmpty)
        .toList(growable: false);
    if (tokens.isEmpty || tokens.length > 2) {
      return null;
    }
    _TileAxis? parseAxis(String tok) {
      if (tok == 'auto') {
        return const _TileAxis.auto();
      }
      if (tok.endsWith('%')) {
        final v = double.tryParse(tok.substring(0, tok.length - 1));
        if (v != null && v.isFinite && v >= 0) {
          return _TileAxis.fraction(v / 100.0);
        }
        return null;
      }
      if (tok.endsWith('px') || tok.endsWith('dp')) {
        final v = double.tryParse(tok.substring(0, tok.length - 2));
        if (v != null && v.isFinite && v >= 0) {
          return _TileAxis.dp(v);
        }
        return null;
      }
      if (tok == '0') {
        return const _TileAxis.dp(0.0);
      }
      return null;
    }

    final w = parseAxis(tokens[0]);
    if (w == null) {
      return null;
    }
    final h = tokens.length == 2
        ? parseAxis(tokens[1])
        : const _TileAxis.auto();
    if (h == null || (w.isAuto && h.isAuto)) {
      return null;
    }
    return _BackgroundTile(w, h);
  }
}

Shader _createTiledGradientShader(
  Rect rect,
  _BackgroundTile tile,
  Shader Function(Rect tileRect) buildTileShader,
) {
  final tw = tile.width.resolve(rect.width);
  final th = tile.height.resolve(rect.height);
  if (!tw.isFinite || !th.isFinite || tw <= 0 || th <= 0) {
    return buildTileShader(rect);
  }
  if (tw >= rect.width && th >= rect.height) {
    return buildTileShader(Rect.fromLTWH(rect.left, rect.top, tw, th));
  }
  final w = tw.clamp(1.0, math.max(rect.width, 1.0)).round().clamp(1, 2048);
  final h = th.clamp(1.0, math.max(rect.height, 1.0)).round().clamp(1, 2048);
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  final shaderRect = Rect.fromLTWH(
    0.0,
    0.0,
    math.max(tw, 1.0),
    math.max(th, 1.0),
  );
  canvas.drawRect(
    Rect.fromLTWH(0.0, 0.0, w.toDouble(), h.toDouble()),
    Paint()..shader = buildTileShader(shaderRect),
  );
  final picture = recorder.endRecording();
  final image = picture.toImageSync(w, h);
  picture.dispose();
  final matrix = Matrix4.translationValues(rect.left, rect.top, 0.0).storage;
  return ui.ImageShader(image, TileMode.repeated, TileMode.repeated, matrix);
}

final class _CssLinearGradient extends LinearGradient {
  const _CssLinearGradient({
    required this.angleDeg,
    required super.begin,
    required super.end,
    required super.colors,
    super.stops,
    super.tileMode,
    this.tile,
  });

  final double angleDeg;
  final _BackgroundTile? tile;

  Shader _buildSingleShader(Rect rect) {
    final radians = angleDeg * (math.pi / 180.0);
    final dx = math.sin(radians);
    final dy = -math.cos(radians);
    final halfLength =
        ((rect.width * dx).abs() + (rect.height * dy).abs()) / 2.0;
    final center = rect.center;
    return ui.Gradient.linear(
      Offset(center.dx - dx * halfLength, center.dy - dy * halfLength),
      Offset(center.dx + dx * halfLength, center.dy + dy * halfLength),
      colors,
      stops,
    );
  }

  @override
  Shader createShader(Rect rect, {TextDirection? textDirection}) {
    if (rect.width <= 0 || rect.height <= 0) {
      return super.createShader(rect, textDirection: textDirection);
    }
    if (tile != null) {
      return _createTiledGradientShader(rect, tile!, _buildSingleShader);
    }
    return _buildSingleShader(rect);
  }
}

final class _CssRadialGradient extends RadialGradient {
  const _CssRadialGradient({
    required super.colors,
    super.stops,
    super.tileMode,
    this.tile,
  });

  final _BackgroundTile? tile;

  Shader _buildSingleShader(Rect rect) {
    final radius =
        math.sqrt(rect.width * rect.width + rect.height * rect.height) / 2.0;
    return ui.Gradient.radial(
      rect.center,
      math.max(radius, 0.001),
      colors,
      stops,
    );
  }

  @override
  Shader createShader(Rect rect, {TextDirection? textDirection}) {
    if (rect.width <= 0 || rect.height <= 0) {
      return super.createShader(rect, textDirection: textDirection);
    }
    if (tile != null) {
      return _createTiledGradientShader(rect, tile!, _buildSingleShader);
    }
    return _buildSingleShader(rect);
  }
}

/// Resolved visual box decoration, clipping, opacity, transform, and stacking
/// properties read from a `UpbNode` without allocating protobuf wrappers.
final class ResolvedBoxStyle {
  /// Creates resolved box styling.
  const ResolvedBoxStyle({
    this.decoration,
    this.borderRadius,
    this.fractionalBorderRadius,
    this.opacity = 1.0,
    this.zIndex = 0,
    this.clipOverflow = false,
    this.clipOverflowX = false,
    this.clipOverflowY = false,
    this.scrollOverflowX = false,
    this.scrollOverflowY = false,
    this.transform,
    this.dashedDottedBorders,
    this.outline,
    this.insetShadows,
    this.backdropBlurDp = 0.0,
    this.cursor,
    this.touchFeedback,
    this.hitSlop,
  });

  /// Optional Flutter [BoxDecoration] (background, gradient, border, shadows).
  final BoxDecoration? decoration;

  /// Resolved border radius used for [decoration] and overflow clipping.
  final BorderRadius? borderRadius;

  /// Optional percentage-bearing border radius resolved once box [Size] is known.
  final FractionalBorderRadius? fractionalBorderRadius;

  /// Opacity in `[0.0, 1.0]`.
  final double opacity;

  /// CSS `z-index` stacking order.
  final int zIndex;

  /// Whether `overflow: hidden` clips child content on both axes.
  final bool clipOverflow;

  /// Whether horizontal overflow is clipped (`overflow-x: hidden`).
  final bool clipOverflowX;

  /// Whether vertical overflow is clipped (`overflow-y: hidden`).
  final bool clipOverflowY;

  /// Whether horizontal overflow scrolls (`overflow-x: scroll` / `auto`).
  final bool scrollOverflowX;

  /// Whether vertical overflow scrolls (`overflow-y: scroll` / `auto`).
  final bool scrollOverflowY;

  /// Optional CSS 2D transform (`translate`, `scale`, `rotate`, `skew`).
  final ResolvedTransform? transform;

  /// Optional `dashed`/`dotted` border sides painted in the foreground.
  final ResolvedBorderSides? dashedDottedBorders;

  /// Optional CSS `outline` painted in the foreground.
  final ResolvedOutline? outline;

  /// Optional `inset` box shadows painted in the foreground.
  final List<BoxShadow>? insetShadows;

  /// Resolved Gaussian backdrop blur radius in dp (`0.0` when unset).
  final double backdropBlurDp;

  /// Optional CSS `cursor` mapped to a Flutter [MouseCursor].
  final MouseCursor? cursor;

  /// Optional `touch_feedback` configuration for interactive press states.
  final ResolvedTouchFeedback? touchFeedback;

  /// Optional `hit_slop` expansion insets around interactive tap targets.
  final EdgeInsets? hitSlop;

  /// Whether any corner radius depends on the widget's laid-out box [Size].
  bool get hasPercentageBorderRadius =>
      fractionalBorderRadius?.hasPercentage ?? false;

  /// Resolves the effective [BorderRadius] for [size].
  BorderRadius? resolveBorderRadiusForSize(Size size) =>
      hasPercentageBorderRadius
      ? fractionalBorderRadius!.resolveForSize(size)
      : borderRadius;

  /// Whether any foreground painter (`dashed`/`dotted` border, `outline`, or
  /// `inset` shadow) needs to be drawn over the node.
  bool get hasForegroundPaint =>
      (dashedDottedBorders?.hasDashedOrDotted ?? false) ||
      outline != null ||
      (insetShadows != null && insetShadows!.isNotEmpty);

  /// Whether the node has any explicit background, gradient, or border.
  bool get hasOwnBoxDecoration =>
      decoration != null &&
      (decoration!.color != null ||
          decoration!.gradient != null ||
          decoration!.border != null ||
          (dashedDottedBorders?.hasDashedOrDotted ?? false));

  /// Reads visual box properties from [node] using [renderFlags] to skip absent
  /// submessages in `O(1)`. When [styleNode] is provided (e.g. a hovered/active
  /// state-style slot), reads `LayoutStyle` properties from [styleNode] while
  /// reading `UINode` identity fields (`type`, `variant`, `style`) from [node].
  static ResolvedBoxStyle resolve({
    required int viewportPtr,
    required UpbNode node,
    required int renderFlags,
    required TextDirection textDirection,
    required bool isDark,
    bool isHighContrast = false,
    NodeType? nodeType,
    UpbNode? styleNode,
    int? styleRenderFlags,
  }) {
    final sNode = (styleNode != null && styleNode.isValid) ? styleNode : node;
    final sFlags = styleRenderFlags ?? renderFlags;
    final effectiveType =
        nodeType ?? NodeType.fromValue(node.type(viewportPtr));
    final isButton = effectiveType == NodeType.button;
    final isInput = effectiveType == NodeType.input;
    final isUnstyledNode = node.style(viewportPtr) == 0;
    final rawButtonVariant = isButton
        ? ComponentVariant.fromValue(node.variant(viewportPtr))
        : null;
    final buttonVariant = isButton
        ? ((rawButtonVariant == null ||
                  rawButtonVariant == ComponentVariant.unspecified)
              ? (isUnstyledNode &&
                        (sFlags &
                                (RenderFlags.hasBackgroundColor |
                                    RenderFlags.styleMaskBackgroundGradient |
                                    RenderFlags.styleMaskBorder |
                                    RenderFlags.styleMaskBorderSides)) ==
                            0
                    ? ComponentVariant.primary
                    : ComponentVariant.unspecified)
              : rawButtonVariant)
        : null;

    if ((sFlags & RenderFlags.hasLayoutStyle) == 0 &&
        !isButton &&
        !(isInput && isUnstyledNode)) {
      return const ResolvedBoxStyle();
    }

    Color? bgColor;
    var hasExplicitBg = false;
    if ((sFlags & RenderFlags.hasBackgroundColor) != 0 ||
        sNode.hasLayoutStyleBackgroundColorArgb(viewportPtr) ||
        sNode.layoutStyleBackgroundColorTokenKey(viewportPtr).isNotEmpty) {
      hasExplicitBg = true;
      if (sNode.hasLayoutStyleBackgroundColorArgb(viewportPtr)) {
        bgColor = Color(sNode.layoutStyleBackgroundColorArgb(viewportPtr));
      } else {
        bgColor = resolveAetherTokenColor(
          sNode.layoutStyleBackgroundColorTokenKey(viewportPtr),
          dark: isDark,
          highContrast: isHighContrast,
          viewportPtr: viewportPtr,
        );
      }
    }

    Gradient? gradient;
    if ((sFlags & RenderFlags.styleMaskBackgroundGradient) != 0) {
      gradient = _resolveGradient(
        viewportPtr,
        sNode,
        isDark: isDark,
        isHighContrast: isHighContrast,
        backgroundColor: bgColor,
      );
    }

    final (backdropBlurDp, materialFallbackBg) = _resolveBackdropAndMaterial(
      viewportPtr,
      sNode,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (!hasExplicitBg &&
        bgColor == null &&
        gradient == null &&
        materialFallbackBg != null) {
      bgColor = materialFallbackBg;
    }

    if (isButton && !hasExplicitBg && bgColor == null && gradient == null) {
      bgColor =
          _buttonRoleColor(
            rawButtonVariant,
            'bg',
            dark: isDark,
            highContrast: isHighContrast,
            viewportPtr: viewportPtr,
          ) ??
          switch (buttonVariant) {
            ComponentVariant.primary => resolveAetherTokenColor(
              'color-primary',
              dark: isDark,
              highContrast: isHighContrast,
              viewportPtr: viewportPtr,
            ),
            ComponentVariant.secondary => resolveAetherTokenColor(
              'color-surface-container',
              dark: isDark,
              highContrast: isHighContrast,
              viewportPtr: viewportPtr,
            ),
            ComponentVariant.destructive => resolveAetherTokenColor(
              'color-error',
              dark: isDark,
              highContrast: isHighContrast,
              viewportPtr: viewportPtr,
            ),
            _ => null,
          };
    }

    BorderRadius? borderRadius;
    FractionalBorderRadius? fractionalBorderRadius;
    if ((sFlags & RenderFlags.styleMaskRadius) != 0) {
      (borderRadius, fractionalBorderRadius) = _resolveBorderRadius(
        viewportPtr,
        sNode,
        textDirection,
      );
    }
    if (isButton &&
        borderRadius == null &&
        fractionalBorderRadius == null &&
        buttonVariant != null &&
        buttonVariant != ComponentVariant.unspecified) {
      final r =
          resolveAetherTokenDimensionDp(
            'radius-md',
            viewportPtr: viewportPtr,
          ) ??
          8.0;
      borderRadius = BorderRadius.all(Radius.circular(r));
    }

    ResolvedBorderSide? uniformResolved;
    if ((sFlags & RenderFlags.styleMaskBorder) != 0) {
      uniformResolved = _resolveUniformBorderSide(
        viewportPtr,
        sNode,
        isDark: isDark,
        isHighContrast: isHighContrast,
      );
    }

    BoxBorder? border;
    ResolvedBorderSides? dashedDottedBorders;
    if ((sFlags & RenderFlags.styleMaskBorderSides) != 0) {
      final resolvedSides = _resolveBorderSides(
        viewportPtr,
        sNode,
        textDirection,
        isDark: isDark,
        isHighContrast: isHighContrast,
        baseSide: uniformResolved,
      );
      if (resolvedSides != null) {
        final topSolid =
            resolvedSides.top?.toFlutterSolidSide() ?? BorderSide.none;
        final rightSolid =
            resolvedSides.right?.toFlutterSolidSide() ?? BorderSide.none;
        final bottomSolid =
            resolvedSides.bottom?.toFlutterSolidSide() ?? BorderSide.none;
        final leftSolid =
            resolvedSides.left?.toFlutterSolidSide() ?? BorderSide.none;
        if (topSolid != BorderSide.none ||
            rightSolid != BorderSide.none ||
            bottomSolid != BorderSide.none ||
            leftSolid != BorderSide.none) {
          border = Border(
            top: topSolid,
            right: rightSolid,
            bottom: bottomSolid,
            left: leftSolid,
          );
        }
        if (resolvedSides.hasDashedOrDotted) {
          dashedDottedBorders = resolvedSides;
        }
      }
    } else if (uniformResolved != null) {
      if (uniformResolved.isDashedOrDotted) {
        dashedDottedBorders = ResolvedBorderSides(
          top: uniformResolved,
          right: uniformResolved,
          bottom: uniformResolved,
          left: uniformResolved,
          isUniform: true,
        );
      } else if (uniformResolved.style == AetherBorderStyle.solid &&
          uniformResolved.width > 0) {
        border = Border.all(
          width: uniformResolved.width,
          color: uniformResolved.color,
        );
      }
    }

    if (isButton && border == null && dashedDottedBorders == null) {
      // `1px solid var(--button-<variant>-border, ...)`: the semantic stroke
      // is `--color-border` for secondary and outline, none for the others.
      final roleBorder = _buttonRoleColor(
        rawButtonVariant,
        'border',
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: viewportPtr,
      );
      final borderColor =
          roleBorder ??
          ((buttonVariant == ComponentVariant.secondary ||
                  buttonVariant == ComponentVariant.outline)
              ? resolveAetherTokenColor(
                  'color-border',
                  dark: isDark,
                  highContrast: isHighContrast,
                  viewportPtr: viewportPtr,
                )
              : null);
      if (borderColor != null) {
        border = Border.all(width: 1.0, color: borderColor);
      }
    }

    if (isInput &&
        isUnstyledNode &&
        !hasExplicitBg &&
        bgColor == null &&
        gradient == null &&
        border == null &&
        dashedDottedBorders == null) {
      bgColor = resolveAetherTokenColor(
        'color-surface',
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: viewportPtr,
      );
      borderRadius ??= BorderRadius.all(
        Radius.circular(
          resolveAetherTokenDimensionDp(
                'radius-md',
                viewportPtr: viewportPtr,
              ) ??
              8.0,
        ),
      );
      final borderColor = resolveAetherTokenColor(
        'color-border',
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: viewportPtr,
      );
      if (borderColor != null) {
        border = Border.all(width: 1.0, color: borderColor);
      }
    }

    ResolvedOutline? outline;
    if ((sFlags & RenderFlags.styleMaskOutline) != 0) {
      outline = _resolveOutline(
        viewportPtr,
        sNode,
        isDark: isDark,
        isHighContrast: isHighContrast,
      );
    }

    List<BoxShadow>? shadows;
    List<BoxShadow>? insetShadows;
    if ((sFlags & RenderFlags.styleMaskBoxShadows) != 0) {
      (shadows, insetShadows) = _resolveShadows(
        viewportPtr,
        sNode,
        isDark: isDark,
        isHighContrast: isHighContrast,
      );
    }

    ResolvedTransform? transform;
    if ((sFlags & RenderFlags.styleMaskTransform) != 0) {
      transform = _resolveTransform(viewportPtr, sNode);
    }

    var opacity = 1.0;
    if ((sFlags & RenderFlags.hasOpacity) != 0 &&
        sNode.hasLayoutStyleOpacity(viewportPtr)) {
      opacity = sNode.layoutStyleOpacity(viewportPtr).clamp(0.0, 1.0);
    }

    final zIndex =
        ((sFlags & RenderFlags.hasZIndex) != 0 &&
            sNode.hasLayoutStyleZIndex(viewportPtr))
        ? sNode.layoutStyleZIndex(viewportPtr)
        : 0;

    final ov = OverflowMode.fromValue(sNode.layoutStyleOverflow(viewportPtr));
    final ovX = OverflowMode.fromValue(sNode.layoutStyleOverflowX(viewportPtr));
    final ovY = OverflowMode.fromValue(sNode.layoutStyleOverflowY(viewportPtr));
    final effOvX = (ovX != null && ovX != OverflowMode.unspecified) ? ovX : ov;
    final effOvY = (ovY != null && ovY != OverflowMode.unspecified) ? ovY : ov;
    final scrollOverflowX =
        effOvX == OverflowMode.scroll || effOvX == OverflowMode.auto;
    final scrollOverflowY =
        effOvY == OverflowMode.scroll || effOvY == OverflowMode.auto;
    final flagOverflowHidden = (sFlags & RenderFlags.isOverflowHidden) != 0;
    final clipOverflowX =
        effOvX == OverflowMode.hidden ||
        (flagOverflowHidden &&
            effOvX != OverflowMode.visible &&
            !scrollOverflowX);
    final clipOverflowY =
        effOvY == OverflowMode.hidden ||
        (flagOverflowHidden &&
            effOvY != OverflowMode.visible &&
            !scrollOverflowY);
    final clipOverflow =
        (clipOverflowX && clipOverflowY) || backdropBlurDp > 0.0;

    final cursor = resolveAetherCssCursor(
      CssCursor.fromValue(sNode.layoutStyleCursor(viewportPtr)),
    );
    final touchFeedback = _resolveTouchFeedback(
      viewportPtr,
      sNode,
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    final hitSlop = _resolveHitSlop(viewportPtr, sNode, textDirection);

    BoxDecoration? decoration;
    if (bgColor != null ||
        gradient != null ||
        border != null ||
        borderRadius != null ||
        fractionalBorderRadius != null ||
        (shadows != null && shadows.isNotEmpty)) {
      decoration = BoxDecoration(
        color: gradient == null ? bgColor : null,
        gradient: gradient,
        border: border,
        borderRadius: borderRadius,
        boxShadow: shadows,
      );
    }

    return ResolvedBoxStyle(
      decoration: decoration,
      borderRadius: borderRadius,
      fractionalBorderRadius: fractionalBorderRadius,
      opacity: opacity,
      zIndex: zIndex,
      clipOverflow: clipOverflow,
      clipOverflowX: clipOverflowX,
      clipOverflowY: clipOverflowY,
      scrollOverflowX: scrollOverflowX,
      scrollOverflowY: scrollOverflowY,
      transform: transform,
      dashedDottedBorders: dashedDottedBorders,
      outline: outline,
      insetShadows: insetShadows,
      backdropBlurDp: backdropBlurDp,
      cursor: cursor,
      touchFeedback: touchFeedback,
      hitSlop: hitSlop,
    );
  }

  static (double, Color?) _resolveBackdropAndMaterial(
    int vp,
    UpbNode node, {
    required bool isDark,
    required bool isHighContrast,
  }) {
    var blurDp = 0.0;
    if (node.hasLayoutStyleBackdropBlurDp(vp)) {
      blurDp = math.max(0.0, node.layoutStyleBackdropBlurDp(vp));
    } else if (node.hasLayoutStyleBackdropBlurTokenKey(vp)) {
      blurDp = math.max(
        0.0,
        resolveAetherTokenDimensionDp(
              node.layoutStyleBackdropBlurTokenKey(vp),
              viewportPtr: vp,
            ) ??
            0.0,
      );
    }

    final material = resolveAetherSurfaceMaterial(vp, node);

    if (blurDp <= 0.0 && material != SurfaceMaterial.unspecified) {
      blurDp = switch (material) {
        SurfaceMaterial.ultraThin => 8.0,
        SurfaceMaterial.thin || SurfaceMaterial.liquidGlassClear => 12.0,
        SurfaceMaterial.regular => 16.0,
        SurfaceMaterial.chrome || SurfaceMaterial.liquidGlass => 20.0,
        SurfaceMaterial.thick => 24.0,
        _ => 0.0,
      };
    }

    Color? fallbackBg;
    if (material == SurfaceMaterial.tonal) {
      fallbackBg = resolveAetherTokenColor(
        'color-surface-container',
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: vp,
      );
    } else if (material != SurfaceMaterial.unspecified &&
        material != SurfaceMaterial.noneVariant) {
      final baseSurface =
          resolveAetherTokenColor(
            'color-surface',
            dark: isDark,
            highContrast: isHighContrast,
            viewportPtr: vp,
          ) ??
          (isDark ? const Color(0xFF0B0F19) : const Color(0xFFFFFFFF));
      final alpha = switch (material) {
        SurfaceMaterial.ultraThin || SurfaceMaterial.liquidGlassClear => 0.72,
        SurfaceMaterial.thin => 0.80,
        SurfaceMaterial.regular ||
        SurfaceMaterial.chrome ||
        SurfaceMaterial.liquidGlass => 0.88,
        SurfaceMaterial.thick => 0.94,
        _ => 0.85,
      };
      fallbackBg = baseSurface.withValues(alpha: alpha);
    } else if (blurDp > 0.0) {
      final baseSurface =
          resolveAetherTokenColor(
            'color-surface',
            dark: isDark,
            highContrast: isHighContrast,
            viewportPtr: vp,
          ) ??
          (isDark ? const Color(0xFF0B0F19) : const Color(0xFFFFFFFF));
      fallbackBg = baseSurface.withValues(alpha: 0.85);
    }

    return (blurDp, fallbackBg);
  }

  static ResolvedOutline? _resolveOutline(
    int vp,
    UpbNode node, {
    required bool isDark,
    required bool isHighContrast,
  }) {
    final styleEnum =
        AetherBorderStyle.fromValue(node.layoutStyleOutlineStyle(vp)) ??
        AetherBorderStyle.solid;
    if (styleEnum == AetherBorderStyle.noneVariant) {
      return null;
    }
    var width = 0.0;
    if (node.hasLayoutStyleOutlineWidthDp(vp)) {
      width = node.layoutStyleOutlineWidthDp(vp);
    } else if (node.hasLayoutStyleOutlineWidthTokenKey(vp)) {
      width =
          resolveAetherTokenDimensionDp(
            node.layoutStyleOutlineWidthTokenKey(vp),
            viewportPtr: vp,
          ) ??
          0.0;
    }
    if (width <= 0) {
      return null;
    }
    var offset = 0.0;
    if (node.hasLayoutStyleOutlineOffsetDp(vp)) {
      offset = node.layoutStyleOutlineOffsetDp(vp);
    } else if (node.hasLayoutStyleOutlineOffsetTokenKey(vp)) {
      offset =
          resolveAetherTokenDimensionDp(
            node.layoutStyleOutlineOffsetTokenKey(vp),
            viewportPtr: vp,
          ) ??
          0.0;
    }
    Color? color;
    if (node.hasLayoutStyleOutlineColorArgb(vp)) {
      color = Color(node.layoutStyleOutlineColorArgb(vp));
    } else if (node.layoutStyleOutlineColorTokenKey(vp).isNotEmpty) {
      color = resolveAetherTokenColor(
        node.layoutStyleOutlineColorTokenKey(vp),
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: vp,
      );
    }
    return ResolvedOutline(
      width: width,
      color: color ?? const Color(0xFF000000),
      style: styleEnum,
      offset: offset,
    );
  }

  static (BorderRadius?, FractionalBorderRadius?) _resolveBorderRadius(
    int vp,
    UpbNode node,
    TextDirection dir,
  ) {
    final isRtl = dir == TextDirection.rtl;
    var tl = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusTopLeftDp(vp),
      readDp: () => node.layoutStyleRadiusTopLeftDp(vp),
      tokenKey: node.layoutStyleRadiusTopLeftTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusTopLeftPercentage(vp),
      readPct: () => node.layoutStyleRadiusTopLeftPercentage(vp),
    );
    var tr = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusTopRightDp(vp),
      readDp: () => node.layoutStyleRadiusTopRightDp(vp),
      tokenKey: node.layoutStyleRadiusTopRightTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusTopRightPercentage(vp),
      readPct: () => node.layoutStyleRadiusTopRightPercentage(vp),
    );
    var bl = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusBottomLeftDp(vp),
      readDp: () => node.layoutStyleRadiusBottomLeftDp(vp),
      tokenKey: node.layoutStyleRadiusBottomLeftTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusBottomLeftPercentage(vp),
      readPct: () => node.layoutStyleRadiusBottomLeftPercentage(vp),
    );
    var br = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusBottomRightDp(vp),
      readDp: () => node.layoutStyleRadiusBottomRightDp(vp),
      tokenKey: node.layoutStyleRadiusBottomRightTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusBottomRightPercentage(vp),
      readPct: () => node.layoutStyleRadiusBottomRightPercentage(vp),
    );

    final ts = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusTopStartDp(vp),
      readDp: () => node.layoutStyleRadiusTopStartDp(vp),
      tokenKey: node.layoutStyleRadiusTopStartTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusTopStartPercentage(vp),
      readPct: () => node.layoutStyleRadiusTopStartPercentage(vp),
    );
    final te = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusTopEndDp(vp),
      readDp: () => node.layoutStyleRadiusTopEndDp(vp),
      tokenKey: node.layoutStyleRadiusTopEndTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusTopEndPercentage(vp),
      readPct: () => node.layoutStyleRadiusTopEndPercentage(vp),
    );
    final bs = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusBottomStartDp(vp),
      readDp: () => node.layoutStyleRadiusBottomStartDp(vp),
      tokenKey: node.layoutStyleRadiusBottomStartTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusBottomStartPercentage(vp),
      readPct: () => node.layoutStyleRadiusBottomStartPercentage(vp),
    );
    final be = _readCornerRadiusSpec(
      vp: vp,
      hasDp: node.hasLayoutStyleRadiusBottomEndDp(vp),
      readDp: () => node.layoutStyleRadiusBottomEndDp(vp),
      tokenKey: node.layoutStyleRadiusBottomEndTokenKey(vp),
      hasPct: node.hasLayoutStyleRadiusBottomEndPercentage(vp),
      readPct: () => node.layoutStyleRadiusBottomEndPercentage(vp),
    );

    if (ts != null) {
      if (isRtl) {
        tr = ts;
      } else {
        tl = ts;
      }
    }
    if (te != null) {
      if (isRtl) {
        tl = te;
      } else {
        tr = te;
      }
    }
    if (bs != null) {
      if (isRtl) {
        br = bs;
      } else {
        bl = bs;
      }
    }
    if (be != null) {
      if (isRtl) {
        bl = be;
      } else {
        br = be;
      }
    }

    final topLDp = tl?.$1 ?? 0.0;
    final topLPct = tl?.$2 ?? 0.0;
    final topRDp = tr?.$1 ?? 0.0;
    final topRPct = tr?.$2 ?? 0.0;
    final botLDp = bl?.$1 ?? 0.0;
    final botLPct = bl?.$2 ?? 0.0;
    final botRDp = br?.$1 ?? 0.0;
    final botRPct = br?.$2 ?? 0.0;

    final anyPct = topLPct > 0 || topRPct > 0 || botLPct > 0 || botRPct > 0;
    final anyDp = topLDp > 0 || topRDp > 0 || botLDp > 0 || botRDp > 0;
    if (!anyPct && !anyDp) {
      return (null, null);
    }
    final fixed = BorderRadius.only(
      topLeft: Radius.circular(math.max(0, topLDp)),
      topRight: Radius.circular(math.max(0, topRDp)),
      bottomLeft: Radius.circular(math.max(0, botLDp)),
      bottomRight: Radius.circular(math.max(0, botRDp)),
    );
    if (!anyPct) {
      return (fixed, null);
    }
    return (
      anyDp ? fixed : null,
      FractionalBorderRadius(
        topLeftDp: math.max(0, topLDp),
        topLeftPct: math.max(0, topLPct),
        topRightDp: math.max(0, topRDp),
        topRightPct: math.max(0, topRPct),
        bottomLeftDp: math.max(0, botLDp),
        bottomLeftPct: math.max(0, botLPct),
        bottomRightDp: math.max(0, botRDp),
        bottomRightPct: math.max(0, botRPct),
      ),
    );
  }

  static (double, double)? _readCornerRadiusSpec({
    required int vp,
    required bool hasDp,
    required double Function() readDp,
    required String tokenKey,
    required bool hasPct,
    required double Function() readPct,
  }) {
    if (hasPct) {
      final p = readPct();
      if (p > 0) {
        return (0.0, p);
      }
    }
    if (hasDp) {
      final dp = readDp();
      if (dp > 0) {
        return (dp, 0.0);
      }
    }
    final tok = resolveAetherTokenDimensionDp(tokenKey, viewportPtr: vp);
    if (tok != null && tok > 0) {
      return (tok, 0.0);
    }
    return null;
  }

  static ResolvedTouchFeedback? _resolveTouchFeedback(
    int vp,
    UpbNode node, {
    required bool isDark,
    required bool isHighContrast,
  }) {
    final enabled = node.hasLayoutStyleTouchFeedbackEnabled(vp)
        ? node.layoutStyleTouchFeedbackEnabled(vp)
        : null;
    final clipToView = node.hasLayoutStyleTouchFeedbackClipToView(vp)
        ? node.layoutStyleTouchFeedbackClipToView(vp)
        : null;
    Color? color;
    if (node.hasLayoutStyleTouchFeedbackColorArgb(vp)) {
      color = Color(node.layoutStyleTouchFeedbackColorArgb(vp));
    } else if (node.hasLayoutStyleTouchFeedbackColorTokenKey(vp)) {
      color = resolveAetherTokenColor(
        node.layoutStyleTouchFeedbackColorTokenKey(vp),
        dark: isDark,
        highContrast: isHighContrast,
      );
    }
    final radiusDp = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleTouchFeedbackRadiusAuto(vp),
      readAuto: () => node.layoutStyleTouchFeedbackRadiusAuto(vp),
      hasDp: node.hasLayoutStyleTouchFeedbackRadiusDp(vp),
      readDp: () => node.layoutStyleTouchFeedbackRadiusDp(vp),
      hasTokenKey: node.hasLayoutStyleTouchFeedbackRadiusTokenKey(vp),
      readTokenKey: () => node.layoutStyleTouchFeedbackRadiusTokenKey(vp),
      hasPercentage: node.hasLayoutStyleTouchFeedbackRadiusPercentage(vp),
      readPercentage: () => node.layoutStyleTouchFeedbackRadiusPercentage(vp),
      hasVh: node.hasLayoutStyleTouchFeedbackRadiusVh(vp),
      readVh: () => node.layoutStyleTouchFeedbackRadiusVh(vp),
      hasVw: node.hasLayoutStyleTouchFeedbackRadiusVw(vp),
      readVw: () => node.layoutStyleTouchFeedbackRadiusVw(vp),
      referenceLength: 48.0,
    );
    final cornerRadiusDp = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleTouchFeedbackCornerRadiusAuto(vp),
      readAuto: () => node.layoutStyleTouchFeedbackCornerRadiusAuto(vp),
      hasDp: node.hasLayoutStyleTouchFeedbackCornerRadiusDp(vp),
      readDp: () => node.layoutStyleTouchFeedbackCornerRadiusDp(vp),
      hasTokenKey: node.hasLayoutStyleTouchFeedbackCornerRadiusTokenKey(vp),
      readTokenKey: () => node.layoutStyleTouchFeedbackCornerRadiusTokenKey(vp),
      hasPercentage: node.hasLayoutStyleTouchFeedbackCornerRadiusPercentage(vp),
      readPercentage: () =>
          node.layoutStyleTouchFeedbackCornerRadiusPercentage(vp),
      hasVh: node.hasLayoutStyleTouchFeedbackCornerRadiusVh(vp),
      readVh: () => node.layoutStyleTouchFeedbackCornerRadiusVh(vp),
      hasVw: node.hasLayoutStyleTouchFeedbackCornerRadiusVw(vp),
      readVw: () => node.layoutStyleTouchFeedbackCornerRadiusVw(vp),
      referenceLength: 48.0,
    );
    if (enabled == null &&
        clipToView == null &&
        color == null &&
        radiusDp == null &&
        cornerRadiusDp == null) {
      return null;
    }
    return ResolvedTouchFeedback(
      enabled: enabled,
      clipToView: clipToView,
      color: color,
      radiusDp: radiusDp,
      cornerRadiusDp: cornerRadiusDp,
    );
  }

  static EdgeInsets? _resolveHitSlop(int vp, UpbNode node, TextDirection dir) {
    final top = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleHitSlopTopAuto(vp),
      readAuto: () => node.layoutStyleHitSlopTopAuto(vp),
      hasDp: node.hasLayoutStyleHitSlopTopDp(vp),
      readDp: () => node.layoutStyleHitSlopTopDp(vp),
      hasTokenKey: node.hasLayoutStyleHitSlopTopTokenKey(vp),
      readTokenKey: () => node.layoutStyleHitSlopTopTokenKey(vp),
      hasPercentage: node.hasLayoutStyleHitSlopTopPercentage(vp),
      readPercentage: () => node.layoutStyleHitSlopTopPercentage(vp),
      hasVh: node.hasLayoutStyleHitSlopTopVh(vp),
      readVh: () => node.layoutStyleHitSlopTopVh(vp),
      hasVw: node.hasLayoutStyleHitSlopTopVw(vp),
      readVw: () => node.layoutStyleHitSlopTopVw(vp),
      viewportPtr: vp,
    );
    final bottom = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleHitSlopBottomAuto(vp),
      readAuto: () => node.layoutStyleHitSlopBottomAuto(vp),
      hasDp: node.hasLayoutStyleHitSlopBottomDp(vp),
      readDp: () => node.layoutStyleHitSlopBottomDp(vp),
      hasTokenKey: node.hasLayoutStyleHitSlopBottomTokenKey(vp),
      readTokenKey: () => node.layoutStyleHitSlopBottomTokenKey(vp),
      hasPercentage: node.hasLayoutStyleHitSlopBottomPercentage(vp),
      readPercentage: () => node.layoutStyleHitSlopBottomPercentage(vp),
      hasVh: node.hasLayoutStyleHitSlopBottomVh(vp),
      readVh: () => node.layoutStyleHitSlopBottomVh(vp),
      hasVw: node.hasLayoutStyleHitSlopBottomVw(vp),
      readVw: () => node.layoutStyleHitSlopBottomVw(vp),
      viewportPtr: vp,
    );
    var left = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleHitSlopLeftAuto(vp),
      readAuto: () => node.layoutStyleHitSlopLeftAuto(vp),
      hasDp: node.hasLayoutStyleHitSlopLeftDp(vp),
      readDp: () => node.layoutStyleHitSlopLeftDp(vp),
      hasTokenKey: node.hasLayoutStyleHitSlopLeftTokenKey(vp),
      readTokenKey: () => node.layoutStyleHitSlopLeftTokenKey(vp),
      hasPercentage: node.hasLayoutStyleHitSlopLeftPercentage(vp),
      readPercentage: () => node.layoutStyleHitSlopLeftPercentage(vp),
      hasVh: node.hasLayoutStyleHitSlopLeftVh(vp),
      readVh: () => node.layoutStyleHitSlopLeftVh(vp),
      hasVw: node.hasLayoutStyleHitSlopLeftVw(vp),
      readVw: () => node.layoutStyleHitSlopLeftVw(vp),
      viewportPtr: vp,
    );
    var right = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleHitSlopRightAuto(vp),
      readAuto: () => node.layoutStyleHitSlopRightAuto(vp),
      hasDp: node.hasLayoutStyleHitSlopRightDp(vp),
      readDp: () => node.layoutStyleHitSlopRightDp(vp),
      hasTokenKey: node.hasLayoutStyleHitSlopRightTokenKey(vp),
      readTokenKey: () => node.layoutStyleHitSlopRightTokenKey(vp),
      hasPercentage: node.hasLayoutStyleHitSlopRightPercentage(vp),
      readPercentage: () => node.layoutStyleHitSlopRightPercentage(vp),
      hasVh: node.hasLayoutStyleHitSlopRightVh(vp),
      readVh: () => node.layoutStyleHitSlopRightVh(vp),
      hasVw: node.hasLayoutStyleHitSlopRightVw(vp),
      readVw: () => node.layoutStyleHitSlopRightVw(vp),
      viewportPtr: vp,
    );
    final start = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleHitSlopStartAuto(vp),
      readAuto: () => node.layoutStyleHitSlopStartAuto(vp),
      hasDp: node.hasLayoutStyleHitSlopStartDp(vp),
      readDp: () => node.layoutStyleHitSlopStartDp(vp),
      hasTokenKey: node.hasLayoutStyleHitSlopStartTokenKey(vp),
      readTokenKey: () => node.layoutStyleHitSlopStartTokenKey(vp),
      hasPercentage: node.hasLayoutStyleHitSlopStartPercentage(vp),
      readPercentage: () => node.layoutStyleHitSlopStartPercentage(vp),
      hasVh: node.hasLayoutStyleHitSlopStartVh(vp),
      readVh: () => node.layoutStyleHitSlopStartVh(vp),
      hasVw: node.hasLayoutStyleHitSlopStartVw(vp),
      readVw: () => node.layoutStyleHitSlopStartVw(vp),
      viewportPtr: vp,
    );
    final end = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleHitSlopEndAuto(vp),
      readAuto: () => node.layoutStyleHitSlopEndAuto(vp),
      hasDp: node.hasLayoutStyleHitSlopEndDp(vp),
      readDp: () => node.layoutStyleHitSlopEndDp(vp),
      hasTokenKey: node.hasLayoutStyleHitSlopEndTokenKey(vp),
      readTokenKey: () => node.layoutStyleHitSlopEndTokenKey(vp),
      hasPercentage: node.hasLayoutStyleHitSlopEndPercentage(vp),
      readPercentage: () => node.layoutStyleHitSlopEndPercentage(vp),
      hasVh: node.hasLayoutStyleHitSlopEndVh(vp),
      readVh: () => node.layoutStyleHitSlopEndVh(vp),
      hasVw: node.hasLayoutStyleHitSlopEndVw(vp),
      readVw: () => node.layoutStyleHitSlopEndVw(vp),
      viewportPtr: vp,
    );
    final isRtl = dir == TextDirection.rtl;
    if (start != null) {
      if (isRtl) {
        right = start;
      } else {
        left = start;
      }
    }
    if (end != null) {
      if (isRtl) {
        left = end;
      } else {
        right = end;
      }
    }
    final t = math.max(0.0, top ?? 0.0);
    final b = math.max(0.0, bottom ?? 0.0);
    final l = math.max(0.0, left ?? 0.0);
    final r = math.max(0.0, right ?? 0.0);
    if (t <= 0 && b <= 0 && l <= 0 && r <= 0) {
      return null;
    }
    return EdgeInsets.fromLTRB(l, t, r, b);
  }

  static ResolvedBorderSide? _resolveUniformBorderSide(
    int vp,
    UpbNode node, {
    required bool isDark,
    required bool isHighContrast,
  }) {
    final styleEnum =
        AetherBorderStyle.fromValue(node.layoutStyleBorderStyle(vp)) ??
        AetherBorderStyle.solid;
    if (styleEnum == AetherBorderStyle.noneVariant) {
      return null;
    }
    var width = node.layoutStyleBorderWidth(vp);
    if (width <= 0) {
      if (node.hasLayoutStyleBorderWidthDimDp(vp)) {
        width = node.layoutStyleBorderWidthDimDp(vp);
      } else {
        width =
            resolveAetherTokenDimensionDp(
              node.layoutStyleBorderWidthDimTokenKey(vp),
              viewportPtr: vp,
            ) ??
            0.0;
      }
    }
    if (width <= 0) {
      return null;
    }
    Color? color;
    if (node.hasLayoutStyleBorderColorArgb(vp)) {
      final argb = node.layoutStyleBorderColorArgb(vp);
      if ((argb >>> 24) == 0 &&
          node.layoutStyleBorderColorTokenKey(vp).isEmpty) {
        return null;
      }
      color = Color(argb);
    } else {
      color = resolveAetherTokenColor(
        node.layoutStyleBorderColorTokenKey(vp),
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: vp,
      );
    }
    return ResolvedBorderSide(
      width: width,
      color: color ?? const Color(0xFF000000),
      style: styleEnum,
    );
  }

  static ResolvedBorderSides? _resolveBorderSides(
    int vp,
    UpbNode node,
    TextDirection dir, {
    required bool isDark,
    required bool isHighContrast,
    ResolvedBorderSide? baseSide,
  }) {
    var top = baseSide;
    var right = baseSide;
    var bottom = baseSide;
    var left = baseSide;

    final topSide = _readBorderSide(
      vp: vp,
      styleVal: node.layoutStyleBorderSidesTopStyle(vp),
      widthVal: node.layoutStyleBorderSidesTopWidth(vp),
      hasWidthDimDp: node.hasLayoutStyleBorderSidesTopWidthDimDp(vp),
      widthDimDp: node.layoutStyleBorderSidesTopWidthDimDp(vp),
      widthTokenKey: node.layoutStyleBorderSidesTopWidthDimTokenKey(vp),
      hasColorArgb: node.hasLayoutStyleBorderSidesTopColorArgb(vp),
      colorArgb: node.layoutStyleBorderSidesTopColorArgb(vp),
      colorTokenKey: node.layoutStyleBorderSidesTopColorTokenKey(vp),
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (topSide != null) {
      top = topSide;
    }

    final bottomSide = _readBorderSide(
      vp: vp,
      styleVal: node.layoutStyleBorderSidesBottomStyle(vp),
      widthVal: node.layoutStyleBorderSidesBottomWidth(vp),
      hasWidthDimDp: node.hasLayoutStyleBorderSidesBottomWidthDimDp(vp),
      widthDimDp: node.layoutStyleBorderSidesBottomWidthDimDp(vp),
      widthTokenKey: node.layoutStyleBorderSidesBottomWidthDimTokenKey(vp),
      hasColorArgb: node.hasLayoutStyleBorderSidesBottomColorArgb(vp),
      colorArgb: node.layoutStyleBorderSidesBottomColorArgb(vp),
      colorTokenKey: node.layoutStyleBorderSidesBottomColorTokenKey(vp),
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (bottomSide != null) {
      bottom = bottomSide;
    }

    final leftSide = _readBorderSide(
      vp: vp,
      styleVal: node.layoutStyleBorderSidesLeftStyle(vp),
      widthVal: node.layoutStyleBorderSidesLeftWidth(vp),
      hasWidthDimDp: node.hasLayoutStyleBorderSidesLeftWidthDimDp(vp),
      widthDimDp: node.layoutStyleBorderSidesLeftWidthDimDp(vp),
      widthTokenKey: node.layoutStyleBorderSidesLeftWidthDimTokenKey(vp),
      hasColorArgb: node.hasLayoutStyleBorderSidesLeftColorArgb(vp),
      colorArgb: node.layoutStyleBorderSidesLeftColorArgb(vp),
      colorTokenKey: node.layoutStyleBorderSidesLeftColorTokenKey(vp),
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (leftSide != null) {
      left = leftSide;
    }

    final rightSide = _readBorderSide(
      vp: vp,
      styleVal: node.layoutStyleBorderSidesRightStyle(vp),
      widthVal: node.layoutStyleBorderSidesRightWidth(vp),
      hasWidthDimDp: node.hasLayoutStyleBorderSidesRightWidthDimDp(vp),
      widthDimDp: node.layoutStyleBorderSidesRightWidthDimDp(vp),
      widthTokenKey: node.layoutStyleBorderSidesRightWidthDimTokenKey(vp),
      hasColorArgb: node.hasLayoutStyleBorderSidesRightColorArgb(vp),
      colorArgb: node.layoutStyleBorderSidesRightColorArgb(vp),
      colorTokenKey: node.layoutStyleBorderSidesRightColorTokenKey(vp),
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (rightSide != null) {
      right = rightSide;
    }

    final isRtl = dir == TextDirection.rtl;
    final startSide = _readBorderSide(
      vp: vp,
      styleVal: node.layoutStyleBorderSidesStartStyle(vp),
      widthVal: node.layoutStyleBorderSidesStartWidth(vp),
      hasWidthDimDp: node.hasLayoutStyleBorderSidesStartWidthDimDp(vp),
      widthDimDp: node.layoutStyleBorderSidesStartWidthDimDp(vp),
      widthTokenKey: node.layoutStyleBorderSidesStartWidthDimTokenKey(vp),
      hasColorArgb: node.hasLayoutStyleBorderSidesStartColorArgb(vp),
      colorArgb: node.layoutStyleBorderSidesStartColorArgb(vp),
      colorTokenKey: node.layoutStyleBorderSidesStartColorTokenKey(vp),
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (startSide != null) {
      if (isRtl) {
        right = startSide;
      } else {
        left = startSide;
      }
    }

    final endSide = _readBorderSide(
      vp: vp,
      styleVal: node.layoutStyleBorderSidesEndStyle(vp),
      widthVal: node.layoutStyleBorderSidesEndWidth(vp),
      hasWidthDimDp: node.hasLayoutStyleBorderSidesEndWidthDimDp(vp),
      widthDimDp: node.layoutStyleBorderSidesEndWidthDimDp(vp),
      widthTokenKey: node.layoutStyleBorderSidesEndWidthDimTokenKey(vp),
      hasColorArgb: node.hasLayoutStyleBorderSidesEndColorArgb(vp),
      colorArgb: node.layoutStyleBorderSidesEndColorArgb(vp),
      colorTokenKey: node.layoutStyleBorderSidesEndColorTokenKey(vp),
      isDark: isDark,
      isHighContrast: isHighContrast,
    );
    if (endSide != null) {
      if (isRtl) {
        left = endSide;
      } else {
        right = endSide;
      }
    }

    if (top == null && right == null && bottom == null && left == null) {
      return null;
    }
    return ResolvedBorderSides(
      top: top,
      right: right,
      bottom: bottom,
      left: left,
    );
  }

  static ResolvedBorderSide? _readBorderSide({
    required int vp,
    required int styleVal,
    required double widthVal,
    required bool hasWidthDimDp,
    required double widthDimDp,
    required String widthTokenKey,
    required bool hasColorArgb,
    required int colorArgb,
    required String colorTokenKey,
    required bool isDark,
    required bool isHighContrast,
  }) {
    if (styleVal <= 0) {
      return null;
    }
    final styleEnum =
        AetherBorderStyle.fromValue(styleVal) ?? AetherBorderStyle.solid;
    if (styleEnum == AetherBorderStyle.noneVariant) {
      return const ResolvedBorderSide(
        width: 0,
        color: Color(0x00000000),
        style: AetherBorderStyle.noneVariant,
      );
    }
    var width = widthVal;
    if (width <= 0) {
      if (hasWidthDimDp) {
        width = widthDimDp;
      } else if (widthTokenKey.isNotEmpty) {
        width =
            resolveAetherTokenDimensionDp(widthTokenKey, viewportPtr: vp) ??
            0.0;
      }
    }
    if (width <= 0) {
      return null;
    }
    Color? color;
    if (hasColorArgb) {
      if ((colorArgb >>> 24) == 0 && colorTokenKey.isEmpty) {
        return const ResolvedBorderSide(
          width: 0,
          color: Color(0x00000000),
          style: AetherBorderStyle.noneVariant,
        );
      }
      color = Color(colorArgb);
    } else if (colorTokenKey.isNotEmpty) {
      color = resolveAetherTokenColor(
        colorTokenKey,
        dark: isDark,
        highContrast: isHighContrast,
        viewportPtr: vp,
      );
    }
    return ResolvedBorderSide(
      width: width,
      color: color ?? const Color(0xFF000000),
      style: styleEnum,
    );
  }

  static ResolvedTransform? _resolveTransform(int vp, UpbNode node) {
    var txDp = 0.0;
    var txPct = 0.0;
    if (node.hasLayoutStyleTransformTranslateXDp(vp)) {
      txDp = node.layoutStyleTransformTranslateXDp(vp);
    } else if (node.hasLayoutStyleTransformTranslateXTokenKey(vp)) {
      txDp =
          resolveAetherTokenDimensionDp(
            node.layoutStyleTransformTranslateXTokenKey(vp),
            viewportPtr: vp,
          ) ??
          0.0;
    } else if (node.hasLayoutStyleTransformTranslateXPercentage(vp)) {
      txPct = node.layoutStyleTransformTranslateXPercentage(vp);
    }

    var tyDp = 0.0;
    var tyPct = 0.0;
    if (node.hasLayoutStyleTransformTranslateYDp(vp)) {
      tyDp = node.layoutStyleTransformTranslateYDp(vp);
    } else if (node.hasLayoutStyleTransformTranslateYTokenKey(vp)) {
      tyDp =
          resolveAetherTokenDimensionDp(
            node.layoutStyleTransformTranslateYTokenKey(vp),
            viewportPtr: vp,
          ) ??
          0.0;
    } else if (node.hasLayoutStyleTransformTranslateYPercentage(vp)) {
      tyPct = node.layoutStyleTransformTranslateYPercentage(vp);
    }

    final rawSx = node.layoutStyleTransformScaleX(vp);
    final rawSy = node.layoutStyleTransformScaleY(vp);
    final sx = rawSx == 0.0 ? 1.0 : rawSx;
    final sy = rawSy == 0.0 ? 1.0 : rawSy;
    final rot = node.layoutStyleTransformRotateDeg(vp);
    final skewX = node.layoutStyleTransformSkewXDeg(vp);
    final skewY = node.layoutStyleTransformSkewYDeg(vp);
    final (originAlign, originOffset) = ResolvedTransform.parseTransformOrigin(
      node.layoutStyleTransformOrigin(vp),
    );

    final resolved = ResolvedTransform(
      translateXDp: txDp,
      translateXPercent: txPct,
      translateYDp: tyDp,
      translateYPercent: tyPct,
      scaleX: sx,
      scaleY: sy,
      rotateDeg: rot,
      skewXDeg: skewX,
      skewYDeg: skewY,
      originAlignment: originAlign,
      originOffset: originOffset,
    );
    return resolved.isIdentity ? null : resolved;
  }

  static Gradient? _resolveGradient(
    int vp,
    UpbNode node, {
    required bool isDark,
    required bool isHighContrast,
    Color? backgroundColor,
  }) {
    final stopCount = node.layoutStyleBackgroundGradientStopsCount(vp);
    if (stopCount < 2) {
      return null;
    }
    final colors = <Color>[];
    final stops = <double>[];
    for (var i = 0; i < stopCount; i++) {
      Color? c;
      if (node.hasLayoutStyleBackgroundGradientStopsColorArgb(vp, i)) {
        c = Color(node.layoutStyleBackgroundGradientStopsColorArgb(vp, i));
      } else {
        c = resolveAetherTokenColor(
          node.layoutStyleBackgroundGradientStopsColorTokenKey(vp, i),
          dark: isDark,
          highContrast: isHighContrast,
          viewportPtr: vp,
        );
      }
      var resolvedColor = c ?? const Color(0x00000000);
      if (backgroundColor != null &&
          backgroundColor.a > 0 &&
          resolvedColor.a < 1.0) {
        resolvedColor = Color.alphaBlend(resolvedColor, backgroundColor);
      }
      colors.add(resolvedColor);
      stops.add(node.layoutStyleBackgroundGradientStopsOffset(vp, i));
    }
    final tile = _BackgroundTile.parse(node.layoutStyleBackgroundSize(vp));
    final tileMode = tile != null ? TileMode.repeated : TileMode.clamp;
    final kind = GradientKind.fromValue(
      node.layoutStyleBackgroundGradientKind(vp),
    );
    if (kind == GradientKind.radial) {
      return _CssRadialGradient(
        colors: colors,
        stops: stops,
        tileMode: tileMode,
        tile: tile,
      );
    }
    final angleDeg = node.layoutStyleBackgroundGradientAngleDeg(vp);
    final angleRad = (angleDeg - 90.0) * (math.pi / 180.0);
    final dx = math.cos(angleRad);
    final dy = math.sin(angleRad);
    return _CssLinearGradient(
      angleDeg: angleDeg,
      begin: Alignment(-dx, -dy),
      end: Alignment(dx, dy),
      colors: colors,
      stops: stops,
      tileMode: tileMode,
      tile: tile,
    );
  }

  static (List<BoxShadow>?, List<BoxShadow>?) _resolveShadows(
    int vp,
    UpbNode node, {
    required bool isDark,
    required bool isHighContrast,
  }) {
    final count = node.layoutStyleBoxShadowsCount(vp);
    if (count <= 0) {
      return (null, null);
    }
    final outer = <BoxShadow>[];
    final inset = <BoxShadow>[];
    for (var i = 0; i < count; i++) {
      final ox = node.hasLayoutStyleBoxShadowsOffsetXDp(vp, i)
          ? node.layoutStyleBoxShadowsOffsetXDp(vp, i)
          : 0.0;
      final oy = node.hasLayoutStyleBoxShadowsOffsetYDp(vp, i)
          ? node.layoutStyleBoxShadowsOffsetYDp(vp, i)
          : 0.0;
      final blur = node.hasLayoutStyleBoxShadowsBlurRadiusDp(vp, i)
          ? math.max(0.0, node.layoutStyleBoxShadowsBlurRadiusDp(vp, i))
          : 0.0;
      final spread = node.hasLayoutStyleBoxShadowsSpreadRadiusDp(vp, i)
          ? node.layoutStyleBoxShadowsSpreadRadiusDp(vp, i)
          : 0.0;
      Color? color;
      if (node.hasLayoutStyleBoxShadowsColorArgb(vp, i)) {
        color = Color(node.layoutStyleBoxShadowsColorArgb(vp, i));
      } else {
        color = resolveAetherTokenColor(
          node.layoutStyleBoxShadowsColorTokenKey(vp, i),
          dark: isDark,
          highContrast: isHighContrast,
          viewportPtr: vp,
        );
      }
      final boxShadow = BoxShadow(
        color: color ?? const Color(0x33000000),
        offset: Offset(ox, oy),
        blurRadius: blur,
        spreadRadius: spread,
      );
      if (node.layoutStyleBoxShadowsInset(vp, i)) {
        inset.add(boxShadow);
      } else {
        outer.add(boxShadow);
      }
    }
    return (outer.isEmpty ? null : outer, inset.isEmpty ? null : inset);
  }
}

/// Resolved `TextAutoSize` configuration (`layout_style.text_style.auto_size`)
/// supporting candidate lists or `[minFontSize, maxFontSize]` step search.
final class ResolvedTextAutoSize {
  /// Creates resolved auto-size constraints.
  const ResolvedTextAutoSize({
    this.minFontSize,
    this.maxFontSize,
    this.step,
    this.candidates = const <double>[],
  });

  /// Minimum font size in dp.
  final double? minFontSize;

  /// Maximum font size in dp.
  final double? maxFontSize;

  /// Decrement step size in dp (`1.0` fallback when unset).
  final double? step;

  /// Explicit discrete candidate sizes in dp.
  final List<double> candidates;

  /// Whether at least one auto-size constraint or candidate was specified.
  bool get hasAny =>
      minFontSize != null || maxFontSize != null || candidates.isNotEmpty;

  /// Chooses the largest font size that satisfies [fits], falling back to the
  /// smallest candidate or [minFontSize].
  double selectFontSize({
    required double baseFontSize,
    required bool Function(double candidateFontSize) fits,
  }) {
    if (candidates.isNotEmpty) {
      final sorted = <double>[
        for (final c in candidates)
          if (c.isFinite && c > 0) c,
      ]..sort((a, b) => b.compareTo(a));
      if (sorted.isNotEmpty) {
        for (final candidate in sorted) {
          if (fits(candidate)) {
            return candidate;
          }
        }
        return sorted.last;
      }
    }
    final maxFs = (maxFontSize != null && maxFontSize! > 0)
        ? maxFontSize!
        : baseFontSize;
    final minFs = math.max(
      1.0,
      (minFontSize != null && minFontSize! > 0) ? minFontSize! : 8.0,
    );
    if (maxFs <= minFs) {
      return maxFs;
    }
    final stepFs = (step != null && step! > 0) ? step! : 1.0;
    var current = maxFs;
    while (current >= minFs - 1e-6) {
      if (fits(current)) {
        return current;
      }
      current -= stepFs;
    }
    return minFs;
  }
}

/// Decodes `typo_lo` / `typo_hi` (`upb_node_tree_pack.rs`) and packed
/// `StyledRun` records into Flutter [TextStyle], [TextAlign], and [TextSpan].
final class ResolvedTypography {
  /// Creates resolved typography metadata for a text or button node.
  const ResolvedTypography({
    required this.style,
    required this.textAlign,
    required this.maxLines,
    required this.overflow,
    required this.softWrap,
    required this.textTransform,
    required this.hasSpansOrCoalescedText,
    this.userSelectable = false,
    this.truncation = TextTruncation.unspecified,
    this.fadeWidthDp,
    this.fadeOffsetDp,
    this.autoSize,
    this.truncationIndicatorText = '',
    this.linkActiveColor,
    this.highlightPaddingHorizontal,
    this.highlightPaddingVertical,
    this.fontVariations,
  });

  /// Base Flutter [TextStyle] for the node.
  final TextStyle style;

  /// Resolved paragraph alignment.
  final TextAlign textAlign;

  /// Optional maximum line count (`null` when unbounded).
  final int? maxLines;

  /// Overflow truncation policy.
  final TextOverflow overflow;

  /// Whether lines wrap at container width.
  final bool softWrap;

  /// Packed CSS `text-transform` (`0=none, 1=upper, 2=lower, 3=capitalize`).
  final int textTransform;

  /// Whether `c_upb_tree_text_spans` / `c_upb_tree_rendered_text` is populated.
  final bool hasSpansOrCoalescedText;

  /// Whether the user can select and copy this text (`user-select: text`).
  final bool userSelectable;

  /// Explicit rich truncation mode (`end`, `start`, `middle`, `endAtWord`, `fade`).
  final TextTruncation truncation;

  /// Width in dp of the trailing alpha gradient when `truncation == fade`.
  final double? fadeWidthDp;

  /// Inset in dp from the trailing edge before fade reaches alpha `0`.
  final double? fadeOffsetDp;

  /// Optional responsive font auto-sizing configuration.
  final ResolvedTextAutoSize? autoSize;

  /// Plain-text fallback for `UINode.truncation_indicator`.
  final String truncationIndicatorText;

  /// Active/tint color for inline link runs (`UINode.link_active_color`).
  final Color? linkActiveColor;

  /// Horizontal pill padding override in dp (`UINode.highlight_padding_horizontal`).
  final double? highlightPaddingHorizontal;

  /// Vertical pill padding override in dp (`UINode.highlight_padding_vertical`).
  final double? highlightPaddingVertical;

  /// OpenType variable-font axis coordinates (`wght`, `wdth`, `slnt`, `opsz`, ...).
  final List<ui.FontVariation>? fontVariations;

  /// Whether fade-out truncation is active on this text node.
  bool get isFadeTruncation =>
      truncation == TextTruncation.fade ||
      fadeWidthDp != null ||
      fadeOffsetDp != null;

  /// Whether [node] declares a non-empty `truncation_indicator`.
  bool hasTruncationIndicator(UpbTree tree, UpbNode node) =>
      truncationIndicatorText.isNotEmpty ||
      node.truncationIndicatorStyledRunsCount(tree.viewportPtr) > 0 ||
      tree.indicatorTextSpans(node).isNotEmpty;

  /// Unpacks `typoLo` and `typoHi` words from [tree] for [node].
  static ResolvedTypography resolve({
    required UpbTree tree,
    required UpbNode node,
    required bool isDark,
    bool isHighContrast = false,
    Color? fallbackColor,
    UpbNode? styleNode,
    double viewportWidth = 390.0,
    double viewportHeight = 844.0,
  }) {
    final vp = tree.viewportPtr;
    final sNode = (styleNode != null && styleNode.isValid) ? styleNode : node;
    final isStateVariant = sNode.handle != node.handle;
    final typoLo = tree.typoLo(node);
    final typoHi = tree.typoHi(node);
    final renderFlags = tree.renderFlags(node);
    final sRenderFlags = isStateVariant ? tree.renderFlags(sNode) : renderFlags;
    final hasTextStyleSubmsg =
        ((renderFlags | sRenderFlags) & RenderFlags.styleMaskTextStyle) != 0;
    final isUnpackedNode = typoLo == 0 && typoHi == 0 && hasTextStyleSubmsg;

    final fontSizeBits = typoLo & 0xFFFFFFFF;
    final colorArgb = (typoLo >>> 32) & 0xFFFFFFFF;
    final lineHeightBits = typoHi & 0xFFFFFFFF;
    final weightNum = (typoHi >>> 32) & 0x3FF;
    final fontSizeKind = (typoHi >>> 42) & 0x3;
    final lineHeightKind = (typoHi >>> 44) & 0x3;
    final colorKind = (typoHi >>> 46) & 0x3;
    final fontStyleCode = (typoHi >>> 48) & 0x3;
    final fontFamilyCode = (typoHi >>> 50) & 0x7;
    final decorationCode = (typoHi >>> 53) & 0x3;
    final alignCode = (typoHi >>> 55) & 0x7;
    var transformCode = (typoHi >>> 58) & 0x3;
    final hasExtras = (typoHi & (1 << 60)) != 0;
    final hasSpans = (typoHi & (1 << 61)) != 0;

    var fontSize = 14.0;
    if (fontSizeKind == 1) {
      final raw = _bitsToFloat32(fontSizeBits);
      if (raw.isFinite && raw > 0) {
        fontSize = raw;
      }
    } else if (fontSizeKind == 2) {
      final mult = _bitsToFloat32(fontSizeBits);
      if (mult.isFinite && mult > 0) {
        fontSize = 14.0 * mult;
      }
    } else if (fontSizeKind == 3) {
      final tok = resolveAetherTokenDimensionDp(
        node.layoutStyleTextStyleFontSizeTokenKey(vp),
        viewportPtr: vp,
      );
      if (tok != null && tok > 0) {
        fontSize = tok;
      }
    }
    if (isUnpackedNode || isStateVariant) {
      if (sNode.hasLayoutStyleTextStyleFontSizeDp(vp)) {
        final raw = sNode.layoutStyleTextStyleFontSizeDp(vp);
        if (raw.isFinite && raw > 0) {
          fontSize = raw;
        }
      } else if (sNode.hasLayoutStyleTextStyleFontSizePercentage(vp)) {
        final mult = sNode.layoutStyleTextStyleFontSizePercentage(vp);
        if (mult.isFinite && mult > 0) {
          fontSize = 14.0 * mult;
        }
      } else if (sNode.hasLayoutStyleTextStyleFontSizeTokenKey(vp)) {
        final tok = resolveAetherTokenDimensionDp(
          sNode.layoutStyleTextStyleFontSizeTokenKey(vp),
          viewportPtr: vp,
        );
        if (tok != null && tok > 0) {
          fontSize = tok;
        }
      }
    }

    double? heightMultiplier;
    if (lineHeightKind == 1) {
      final raw = _bitsToFloat32(lineHeightBits);
      if (raw.isFinite && raw > 0 && fontSize > 0) {
        heightMultiplier = raw / fontSize;
      }
    } else if (lineHeightKind == 2) {
      final mult = _bitsToFloat32(lineHeightBits);
      if (mult.isFinite && mult > 0) {
        heightMultiplier = mult;
      }
    } else if (lineHeightKind == 3) {
      final lhKey = node.layoutStyleTextStyleLineHeightTokenKey(vp);
      final tok = resolveAetherTokenDimensionDp(lhKey, viewportPtr: vp);
      if (tok != null && tok > 0 && fontSize > 0) {
        heightMultiplier = (lhKey.contains('leading') && tok <= 4.0)
            ? tok
            : (tok / fontSize);
      }
    }
    if (isUnpackedNode || isStateVariant) {
      if (sNode.hasLayoutStyleTextStyleLineHeightDp(vp)) {
        final raw = sNode.layoutStyleTextStyleLineHeightDp(vp);
        if (raw.isFinite && raw > 0 && fontSize > 0) {
          heightMultiplier = raw / fontSize;
        }
      } else if (sNode.hasLayoutStyleTextStyleLineHeightPercentage(vp)) {
        final mult = sNode.layoutStyleTextStyleLineHeightPercentage(vp);
        if (mult.isFinite && mult > 0) {
          heightMultiplier = mult;
        }
      } else if (sNode.hasLayoutStyleTextStyleLineHeightTokenKey(vp)) {
        final lhKey = sNode.layoutStyleTextStyleLineHeightTokenKey(vp);
        final tok = resolveAetherTokenDimensionDp(lhKey, viewportPtr: vp);
        if (tok != null && tok > 0 && fontSize > 0) {
          heightMultiplier = (lhKey.contains('leading') && tok <= 4.0)
              ? tok
              : (tok / fontSize);
        }
      }
    }

    var color = fallbackColor;
    if (colorKind == 1) {
      color = Color(colorArgb);
    } else if (colorKind == 2) {
      color =
          resolveAetherTokenColor(
            node.layoutStyleTextStyleColorTokenKey(vp),
            dark: isDark,
            highContrast: isHighContrast,
            viewportPtr: vp,
          ) ??
          fallbackColor;
    }
    if (isUnpackedNode || isStateVariant) {
      if (sNode.hasLayoutStyleTextStyleColorArgb(vp)) {
        color = Color(sNode.layoutStyleTextStyleColorArgb(vp));
      } else if (sNode.layoutStyleTextStyleColorTokenKey(vp).isNotEmpty) {
        color =
            resolveAetherTokenColor(
              sNode.layoutStyleTextStyleColorTokenKey(vp),
              dark: isDark,
              highContrast: isHighContrast,
              viewportPtr: vp,
            ) ??
            fallbackColor;
      }
    }

    FontWeight? fontWeight;
    final stateWeight = (isUnpackedNode || isStateVariant)
        ? sNode.layoutStyleTextStyleFontWeight(vp)
        : 0;
    final effectiveWeight = stateWeight > 0 ? stateWeight : weightNum;
    if (effectiveWeight > 0) {
      final clamped = ((effectiveWeight / 100).round() * 100).clamp(100, 900);
      fontWeight = FontWeight.values[(clamped ~/ 100) - 1];
    }

    final stateFontStyle = (isUnpackedNode || isStateVariant)
        ? sNode.layoutStyleTextStyleFontStyle(vp)
        : 0;
    final effectiveFontStyleCode = stateFontStyle != 0
        ? stateFontStyle
        : fontStyleCode;
    final fontStyle = effectiveFontStyleCode == 2
        ? FontStyle.italic
        : FontStyle.normal;
    final stateFontFamily = (isUnpackedNode || isStateVariant)
        ? sNode.layoutStyleTextStyleFontFamily(vp)
        : '';
    final rawFontFamily = stateFontFamily.isNotEmpty
        ? stateFontFamily
        : switch (fontFamilyCode) {
            3 => 'monospace',
            2 => 'serif',
            5 => node.layoutStyleTextStyleFontFamily(vp),
            _ => null,
          };
    final fontFamily = _normalizeCssFontFamily(rawFontFamily, viewportPtr: vp);
    final stateDecoration = (isUnpackedNode || isStateVariant)
        ? sNode.layoutStyleTextStyleTextDecoration(vp)
        : 0;
    final effectiveDecorationCode = stateDecoration != 0
        ? stateDecoration
        : decorationCode;
    final decoration = switch (effectiveDecorationCode) {
      1 => TextDecoration.underline,
      2 => TextDecoration.lineThrough,
      _ => TextDecoration.none,
    };

    TextDecorationStyle? decorationStyle;
    double? letterSpacing;
    int? maxLines;
    var overflow = TextOverflow.clip;
    var softWrap = true;
    var userSelectable = false;
    List<Shadow>? shadows;
    var truncation = TextTruncation.unspecified;
    double? fadeWidthDp;
    double? fadeOffsetDp;
    ResolvedTextAutoSize? autoSize;
    List<ui.FontVariation>? fontVariations;

    if (hasExtras || hasTextStyleSubmsg) {
      final ml = sNode.layoutStyleTextStyleMaxLines(vp);
      if (ml > 0) {
        maxLines = ml;
        overflow = TextOverflow.ellipsis;
      }
      if (sNode.hasLayoutStyleTextStyleLetterSpacingDp(vp)) {
        letterSpacing = sNode.layoutStyleTextStyleLetterSpacingDp(vp);
      } else if (sNode
          .layoutStyleTextStyleLetterSpacingTokenKey(vp)
          .isNotEmpty) {
        letterSpacing = resolveAetherTokenDimensionDp(
          sNode.layoutStyleTextStyleLetterSpacingTokenKey(vp),
          viewportPtr: vp,
        );
      }
      final ws = CssWhiteSpace.fromValue(
        sNode.layoutStyleTextStyleWhiteSpace(vp),
      );
      if (ws == CssWhiteSpace.nowrap) {
        softWrap = false;
        maxLines ??= 1;
      }
      final to = CssTextOverflow.fromValue(
        sNode.layoutStyleTextStyleTextOverflow(vp),
      );
      if (to == CssTextOverflow.ellipsis) {
        overflow = TextOverflow.ellipsis;
      }
      final rawTrunc = TextTruncation.fromValue(
        sNode.layoutStyleTextStyleTruncation(vp),
      );
      if (rawTrunc != null && rawTrunc != TextTruncation.unspecified) {
        truncation = rawTrunc;
      }
      fadeWidthDp = resolveAetherDimensionDp(
        hasAuto: sNode.hasLayoutStyleTextStyleFadeWidthAuto(vp),
        readAuto: () => sNode.layoutStyleTextStyleFadeWidthAuto(vp),
        hasDp: sNode.hasLayoutStyleTextStyleFadeWidthDp(vp),
        readDp: () => sNode.layoutStyleTextStyleFadeWidthDp(vp),
        hasTokenKey: sNode.hasLayoutStyleTextStyleFadeWidthTokenKey(vp),
        readTokenKey: () => sNode.layoutStyleTextStyleFadeWidthTokenKey(vp),
        hasPercentage: sNode.hasLayoutStyleTextStyleFadeWidthPercentage(vp),
        readPercentage: () => sNode.layoutStyleTextStyleFadeWidthPercentage(vp),
        hasVh: sNode.hasLayoutStyleTextStyleFadeWidthVh(vp),
        readVh: () => sNode.layoutStyleTextStyleFadeWidthVh(vp),
        hasVw: sNode.hasLayoutStyleTextStyleFadeWidthVw(vp),
        readVw: () => sNode.layoutStyleTextStyleFadeWidthVw(vp),
        referenceLength: viewportWidth,
        viewportWidth: viewportWidth,
        viewportHeight: viewportHeight,
        viewportPtr: vp,
      );
      fadeOffsetDp = resolveAetherDimensionDp(
        hasAuto: sNode.hasLayoutStyleTextStyleFadeOffsetAuto(vp),
        readAuto: () => sNode.layoutStyleTextStyleFadeOffsetAuto(vp),
        hasDp: sNode.hasLayoutStyleTextStyleFadeOffsetDp(vp),
        readDp: () => sNode.layoutStyleTextStyleFadeOffsetDp(vp),
        hasTokenKey: sNode.hasLayoutStyleTextStyleFadeOffsetTokenKey(vp),
        readTokenKey: () => sNode.layoutStyleTextStyleFadeOffsetTokenKey(vp),
        hasPercentage: sNode.hasLayoutStyleTextStyleFadeOffsetPercentage(vp),
        readPercentage: () =>
            sNode.layoutStyleTextStyleFadeOffsetPercentage(vp),
        hasVh: sNode.hasLayoutStyleTextStyleFadeOffsetVh(vp),
        readVh: () => sNode.layoutStyleTextStyleFadeOffsetVh(vp),
        hasVw: sNode.hasLayoutStyleTextStyleFadeOffsetVw(vp),
        readVw: () => sNode.layoutStyleTextStyleFadeOffsetVw(vp),
        referenceLength: viewportWidth,
        viewportWidth: viewportWidth,
        viewportHeight: viewportHeight,
        viewportPtr: vp,
      );
      switch (truncation) {
        case TextTruncation.end:
          overflow = TextOverflow.ellipsis;
        case TextTruncation.start:
        case TextTruncation.middle:
        case TextTruncation.endAtWord:
          overflow = TextOverflow.ellipsis;
        case TextTruncation.fade:
          overflow = TextOverflow.clip;
          if (maxLines == null) {
            softWrap = false;
            maxLines = 1;
          }
        case TextTruncation.unspecified:
          if (fadeWidthDp != null || fadeOffsetDp != null) {
            overflow = TextOverflow.clip;
          }
      }
      autoSize = _resolveTextAutoSize(
        vp,
        sNode,
        baseFontSize: fontSize,
        viewportWidth: viewportWidth,
        viewportHeight: viewportHeight,
      );
      final fvCount = sNode.layoutStyleTextStyleFontVariationsCount(vp);
      if (fvCount > 0) {
        final vars = <ui.FontVariation>[];
        for (var i = 0; i < fvCount; i++) {
          final tag = sNode.layoutStyleTextStyleFontVariationsTag(vp, i);
          final val = sNode.layoutStyleTextStyleFontVariationsValue(vp, i);
          if (tag.length == 4 && val.isFinite) {
            vars.add(ui.FontVariation(tag, val));
            if (tag == 'wght') {
              final clamped = ((val / 100).round() * 100).clamp(100, 900);
              fontWeight = FontWeight.values[(clamped ~/ 100) - 1];
            }
          }
        }
        if (vars.isNotEmpty) {
          fontVariations = vars;
        }
      }
      decorationStyle = _decodeTextDecorationStyle(
        sNode.layoutStyleTextStyleDecorationStyle(vp),
      );
      if (sNode.hasLayoutStyleTextStyleUserSelectable(vp)) {
        userSelectable = sNode.layoutStyleTextStyleUserSelectable(vp);
      }
      final shadowCount = sNode.layoutStyleTextStyleTextShadowsCount(vp);
      if (shadowCount > 0) {
        shadows = <Shadow>[
          for (var i = 0; i < shadowCount; i++)
            Shadow(
              color: sNode.hasLayoutStyleTextStyleTextShadowsColorArgb(vp, i)
                  ? Color(sNode.layoutStyleTextStyleTextShadowsColorArgb(vp, i))
                  : (resolveAetherTokenColor(
                          sNode.layoutStyleTextStyleTextShadowsColorTokenKey(
                            vp,
                            i,
                          ),
                          dark: isDark,
                          highContrast: isHighContrast,
                          viewportPtr: vp,
                        ) ??
                        const Color(0x66000000)),
              offset: Offset(
                sNode.layoutStyleTextStyleTextShadowsOffsetXDp(vp, i),
                sNode.layoutStyleTextStyleTextShadowsOffsetYDp(vp, i),
              ),
              blurRadius: math.max(
                0.0,
                sNode.layoutStyleTextStyleTextShadowsBlurRadiusDp(vp, i),
              ),
            ),
        ];
      }
    }

    final TextAlign textAlign;
    final stateAlign = (isUnpackedNode || isStateVariant)
        ? sNode.layoutStyleTextStyleTextAlign(vp)
        : 0;
    if (stateAlign != 0) {
      textAlign = switch (stateAlign) {
        1 => TextAlign.left,
        2 => TextAlign.right,
        3 => TextAlign.center,
        4 => TextAlign.justify,
        5 => TextAlign.start,
        6 => TextAlign.end,
        _ => TextAlign.start,
      };
    } else if (alignCode != 0) {
      textAlign = switch (alignCode) {
        2 => TextAlign.end,
        3 => TextAlign.left,
        4 => TextAlign.right,
        5 => TextAlign.center,
        6 => TextAlign.justify,
        _ => TextAlign.start,
      };
    } else {
      textAlign = TextAlign.start;
    }

    if (isUnpackedNode || isStateVariant) {
      final stTransform = sNode.layoutStyleTextStyleTextTransform(vp);
      if (stTransform != 0) {
        transformCode = stTransform;
      }
    }

    final langTag = node.languageTag(vp);
    final locale = _parseBcp47Locale(langTag);
    final indicatorText = node.truncationIndicatorText(vp);
    final linkActiveColor = node.hasLinkActiveColor(vp)
        ? Color(node.linkActiveColor(vp))
        : resolveAetherTokenColor(
            'color-primary',
            dark: isDark,
            highContrast: isHighContrast,
            viewportPtr: vp,
          );
    final highlightPadH = node.hasHighlightPaddingHorizontal(vp)
        ? node.highlightPaddingHorizontal(vp)
        : null;
    final highlightPadV = node.hasHighlightPaddingVertical(vp)
        ? node.highlightPaddingVertical(vp)
        : null;

    return ResolvedTypography(
      style: TextStyle(
        color:
            color ??
            (isDark ? const Color(0xFFFFFFFF) : const Color(0xFF111111)),
        fontSize: fontSize,
        height: heightMultiplier,
        fontWeight: fontWeight,
        fontStyle: fontStyle,
        fontFamily: fontFamily,
        fontFamilyFallback: aetherDefaultFontFallback,
        fontVariations: fontVariations,
        decoration: decoration,
        decorationStyle: decorationStyle,
        letterSpacing: letterSpacing,
        shadows: shadows,
        locale: locale,
      ),
      textAlign: textAlign,
      maxLines: maxLines,
      overflow: overflow,
      softWrap: softWrap,
      textTransform: transformCode,
      hasSpansOrCoalescedText: hasSpans,
      userSelectable: userSelectable,
      truncation: truncation,
      fadeWidthDp: fadeWidthDp,
      fadeOffsetDp: fadeOffsetDp,
      autoSize: autoSize,
      truncationIndicatorText: indicatorText,
      linkActiveColor: linkActiveColor,
      highlightPaddingHorizontal: highlightPadH,
      highlightPaddingVertical: highlightPadV,
      fontVariations: fontVariations,
    );
  }

  static ResolvedTextAutoSize? _resolveTextAutoSize(
    int vp,
    UpbNode node, {
    required double baseFontSize,
    required double viewportWidth,
    required double viewportHeight,
  }) {
    final minFs = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleTextStyleAutoSizeMinFontSizeAuto(vp),
      readAuto: () => node.layoutStyleTextStyleAutoSizeMinFontSizeAuto(vp),
      hasDp: node.hasLayoutStyleTextStyleAutoSizeMinFontSizeDp(vp),
      readDp: () => node.layoutStyleTextStyleAutoSizeMinFontSizeDp(vp),
      hasTokenKey: node.hasLayoutStyleTextStyleAutoSizeMinFontSizeTokenKey(vp),
      readTokenKey: () =>
          node.layoutStyleTextStyleAutoSizeMinFontSizeTokenKey(vp),
      hasPercentage: node.hasLayoutStyleTextStyleAutoSizeMinFontSizePercentage(
        vp,
      ),
      readPercentage: () =>
          node.layoutStyleTextStyleAutoSizeMinFontSizePercentage(vp),
      hasVh: node.hasLayoutStyleTextStyleAutoSizeMinFontSizeVh(vp),
      readVh: () => node.layoutStyleTextStyleAutoSizeMinFontSizeVh(vp),
      hasVw: node.hasLayoutStyleTextStyleAutoSizeMinFontSizeVw(vp),
      readVw: () => node.layoutStyleTextStyleAutoSizeMinFontSizeVw(vp),
      referenceLength: baseFontSize,
      viewportWidth: viewportWidth,
      viewportHeight: viewportHeight,
      viewportPtr: vp,
    );
    final maxFs = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleTextStyleAutoSizeMaxFontSizeAuto(vp),
      readAuto: () => node.layoutStyleTextStyleAutoSizeMaxFontSizeAuto(vp),
      hasDp: node.hasLayoutStyleTextStyleAutoSizeMaxFontSizeDp(vp),
      readDp: () => node.layoutStyleTextStyleAutoSizeMaxFontSizeDp(vp),
      hasTokenKey: node.hasLayoutStyleTextStyleAutoSizeMaxFontSizeTokenKey(vp),
      readTokenKey: () =>
          node.layoutStyleTextStyleAutoSizeMaxFontSizeTokenKey(vp),
      hasPercentage: node.hasLayoutStyleTextStyleAutoSizeMaxFontSizePercentage(
        vp,
      ),
      readPercentage: () =>
          node.layoutStyleTextStyleAutoSizeMaxFontSizePercentage(vp),
      hasVh: node.hasLayoutStyleTextStyleAutoSizeMaxFontSizeVh(vp),
      readVh: () => node.layoutStyleTextStyleAutoSizeMaxFontSizeVh(vp),
      hasVw: node.hasLayoutStyleTextStyleAutoSizeMaxFontSizeVw(vp),
      readVw: () => node.layoutStyleTextStyleAutoSizeMaxFontSizeVw(vp),
      referenceLength: baseFontSize,
      viewportWidth: viewportWidth,
      viewportHeight: viewportHeight,
      viewportPtr: vp,
    );
    final stepFs = resolveAetherDimensionDp(
      hasAuto: node.hasLayoutStyleTextStyleAutoSizeStepAuto(vp),
      readAuto: () => node.layoutStyleTextStyleAutoSizeStepAuto(vp),
      hasDp: node.hasLayoutStyleTextStyleAutoSizeStepDp(vp),
      readDp: () => node.layoutStyleTextStyleAutoSizeStepDp(vp),
      hasTokenKey: node.hasLayoutStyleTextStyleAutoSizeStepTokenKey(vp),
      readTokenKey: () => node.layoutStyleTextStyleAutoSizeStepTokenKey(vp),
      hasPercentage: node.hasLayoutStyleTextStyleAutoSizeStepPercentage(vp),
      readPercentage: () => node.layoutStyleTextStyleAutoSizeStepPercentage(vp),
      hasVh: node.hasLayoutStyleTextStyleAutoSizeStepVh(vp),
      readVh: () => node.layoutStyleTextStyleAutoSizeStepVh(vp),
      hasVw: node.hasLayoutStyleTextStyleAutoSizeStepVw(vp),
      readVw: () => node.layoutStyleTextStyleAutoSizeStepVw(vp),
      referenceLength: baseFontSize,
      viewportWidth: viewportWidth,
      viewportHeight: viewportHeight,
      viewportPtr: vp,
    );
    final candCount = node.layoutStyleTextStyleAutoSizeCandidatesCount(vp);
    final candidates = <double>[];
    for (var i = 0; i < candCount; i++) {
      final c = resolveAetherDimensionDp(
        hasAuto: node.hasLayoutStyleTextStyleAutoSizeCandidatesAuto(vp, i),
        readAuto: () => node.layoutStyleTextStyleAutoSizeCandidatesAuto(vp, i),
        hasDp: node.hasLayoutStyleTextStyleAutoSizeCandidatesDp(vp, i),
        readDp: () => node.layoutStyleTextStyleAutoSizeCandidatesDp(vp, i),
        hasTokenKey: node.hasLayoutStyleTextStyleAutoSizeCandidatesTokenKey(
          vp,
          i,
        ),
        readTokenKey: () =>
            node.layoutStyleTextStyleAutoSizeCandidatesTokenKey(vp, i),
        hasPercentage: node.hasLayoutStyleTextStyleAutoSizeCandidatesPercentage(
          vp,
          i,
        ),
        readPercentage: () =>
            node.layoutStyleTextStyleAutoSizeCandidatesPercentage(vp, i),
        hasVh: node.hasLayoutStyleTextStyleAutoSizeCandidatesVh(vp, i),
        readVh: () => node.layoutStyleTextStyleAutoSizeCandidatesVh(vp, i),
        hasVw: node.hasLayoutStyleTextStyleAutoSizeCandidatesVw(vp, i),
        readVw: () => node.layoutStyleTextStyleAutoSizeCandidatesVw(vp, i),
        referenceLength: baseFontSize,
        viewportWidth: viewportWidth,
        viewportHeight: viewportHeight,
        viewportPtr: vp,
      );
      if (c != null && c.isFinite && c > 0) {
        candidates.add(c);
      }
    }
    if (minFs == null &&
        maxFs == null &&
        stepFs == null &&
        candidates.isEmpty) {
      return null;
    }
    return ResolvedTextAutoSize(
      minFontSize: minFs,
      maxFontSize: maxFs,
      step: stepFs,
      candidates: candidates,
    );
  }

  static TextDecorationStyle? _decodeTextDecorationStyle(int code) =>
      switch (AetherTextDecorationStyle.fromValue(code)) {
        AetherTextDecorationStyle.solid => TextDecorationStyle.solid,
        AetherTextDecorationStyle.dotted => TextDecorationStyle.dotted,
        AetherTextDecorationStyle.dashed => TextDecorationStyle.dashed,
        AetherTextDecorationStyle.double => TextDecorationStyle.double,
        AetherTextDecorationStyle.wavy => TextDecorationStyle.wavy,
        _ => null,
      };

  static Locale? _parseBcp47Locale(String raw) {
    final tag = raw.trim();
    if (tag.isEmpty) {
      return null;
    }
    final parts = tag.split(RegExp(r'[-_]'));
    if (parts.isEmpty || parts.first.isEmpty) {
      return null;
    }
    if (parts.length == 1) {
      return Locale(parts[0]);
    }
    if (parts.length == 2) {
      return parts[1].length == 4
          ? Locale.fromSubtags(languageCode: parts[0], scriptCode: parts[1])
          : Locale(parts[0], parts[1]);
    }
    return Locale.fromSubtags(
      languageCode: parts[0],
      scriptCode: parts[1].length == 4 ? parts[1] : null,
      countryCode: parts[1].length == 4 ? parts[2] : parts[1],
    );
  }

  /// Applies CSS `text-transform` to [input].
  String applyTransform(String input) {
    if (input.isEmpty) {
      return input;
    }
    return switch (textTransform) {
      1 => input.toUpperCase(),
      2 => input.toLowerCase(),
      3 => _capitalizeWords(input),
      _ => input,
    };
  }

  static String _normalizeCssFontFamily(String? raw, {int viewportPtr = 0}) {
    if (raw == null || raw.isEmpty) {
      return resolveAetherTokenFontFamily(
            'font-sans',
            viewportPtr: viewportPtr,
          ) ??
          AppFonts.instance.defaultFamilyFor(monospace: false) ??
          'AetherRoboto';
    }
    var trimmed = raw.trim();
    if (trimmed.toLowerCase().startsWith('var(') && trimmed.endsWith(')')) {
      final inner = trimmed.substring(4, trimmed.length - 1).trim();
      final varName = inner.split(',').first.trim();
      final resolvedToken = resolveAetherTokenFontFamily(
        varName,
        viewportPtr: viewportPtr,
      );
      if (resolvedToken != null && resolvedToken.isNotEmpty) {
        return resolvedToken;
      }
      trimmed = varName;
    } else if (trimmed.startsWith('--') ||
        trimmed == 'font-sans' ||
        trimmed == 'font-mono' ||
        trimmed == 'font-serif') {
      final resolvedToken = resolveAetherTokenFontFamily(
        trimmed,
        viewportPtr: viewportPtr,
      );
      if (resolvedToken != null && resolvedToken.isNotEmpty) {
        return resolvedToken;
      }
    }
    final custom = AppFonts.instance.canonicalFamilyName(trimmed);
    if (custom != null && custom.isNotEmpty) {
      return custom;
    }
    final lower = trimmed.toLowerCase();
    if (lower.contains('mono') ||
        lower.contains('code') ||
        lower.contains('courier')) {
      return resolveAetherTokenFontFamily(
            'font-mono',
            viewportPtr: viewportPtr,
          ) ??
          AppFonts.instance.defaultFamilyFor(monospace: true) ??
          'monospace';
    }
    if (lower.contains('serif') && !lower.contains('sans-serif')) {
      return resolveAetherTokenFontFamily(
            'font-serif',
            viewportPtr: viewportPtr,
          ) ??
          'serif';
    }
    if (lower.startsWith('var(') ||
        lower.contains('sans') ||
        lower.contains('system') ||
        lower.contains('inter') ||
        lower.contains('roboto') ||
        lower.contains(',')) {
      return resolveAetherTokenFontFamily(
            'font-sans',
            viewportPtr: viewportPtr,
          ) ??
          AppFonts.instance.defaultFamilyFor(monospace: false) ??
          'AetherRoboto';
    }
    return trimmed;
  }

  static String _capitalizeWords(String s) => s.replaceAllMapped(
    RegExp(r'\b\p{L}', unicode: true),
    (m) => m.group(0)!.toUpperCase(),
  );

  /// Returns the plain transformed text for [node].
  String plainRenderedText(UpbTree tree, UpbNode node) {
    final vp = tree.viewportPtr;
    return applyTransform(
      hasSpansOrCoalescedText ? tree.renderedText(node) : node.textValue(vp),
    );
  }

  /// Collects interactive inline runs (`(label, actions)`) from [node]'s body
  /// and `truncation_indicator` spans so `Semantics.customSemanticsActions`
  /// exposes one assistive action per inline link (`multi_link_runs`).
  List<({String label, List<ClientAction> actions})>
  collectInteractiveInlineRuns(UpbTree tree, UpbNode node) {
    final vp = tree.viewportPtr;
    if (vp == 0 || !tree.isValid(node)) {
      return const <({String label, List<ClientAction> actions})>[];
    }
    final out = <({String label, List<ClientAction> actions})>[];
    final seenLabels = <String>{};

    void collectFrom(String text, List<UpbTextSpan> spans) {
      if (text.isEmpty || spans.isEmpty) {
        return;
      }
      final codeUnitsLen = text.length;
      for (final span in spans) {
        final start = span.start.clamp(0, codeUnitsLen);
        final end = (span.start + span.length).clamp(start, codeUnitsLen);
        if (end <= start || span.isAttachment) {
          continue;
        }
        final isIndicator = (span.runRef & 0x80000000) != 0;
        final runIdx = span.runRef & 0x7FFFFFFF;
        final hasValidRunRef =
            span.runRef != 0xFFFFFFFF &&
            runIdx >= 0 &&
            (isIndicator
                ? runIdx < node.truncationIndicatorStyledRunsCount(vp)
                : runIdx < node.styledRunsCount(vp));
        final attachmentUrl = hasValidRunRef
            ? (isIndicator
                  ? node.truncationIndicatorStyledRunsAttachmentUrl(vp, runIdx)
                  : node.styledRunsAttachmentUrl(vp, runIdx))
            : '';
        if (attachmentUrl.isNotEmpty) {
          continue;
        }
        final actions = <ClientAction>[];
        final hasRunActions =
            span.hasActions ||
            (isIndicator &&
                hasValidRunRef &&
                node.truncationIndicatorStyledRunsActionsCount(vp, runIdx) > 0);
        if (hasRunActions) {
          var idx = 0;
          while (true) {
            final bytes = tree.runActionBytes(node, span.runRef, idx);
            if (bytes == null || bytes.isEmpty) {
              break;
            }
            final decoded = ClientAction.fromProtoBytes(bytes);
            if (decoded != null) {
              actions.add(decoded);
            }
            idx++;
          }
        }
        if (actions.isEmpty && hasValidRunRef) {
          final linkUrl = isIndicator
              ? node.truncationIndicatorStyledRunsLinkUrl(vp, runIdx)
              : node.styledRunsLinkUrl(vp, runIdx);
          if (linkUrl.isNotEmpty) {
            actions.add(
              ClientAction(
                trigger: 'onTap',
                scriptPayload: '',
                commands: <ClientCommand>[
                  ClientCommand(
                    commandType: 2,
                    payloadTag: 3,
                    payload: NavigateCommandPayload(screenId: linkUrl),
                    once: false,
                  ),
                ],
                debounceMs: 0,
                throttleMs: 0,
                rowScope: Uint8List(0),
                once: false,
                intersectionRatio: 0.0,
                intersectionDirection: 0,
                dwellMs: 0,
                visibilityGroup: '',
              ),
            );
          }
        }
        if (actions.isEmpty) {
          continue;
        }
        final label = text.substring(start, end).trim();
        if (label.isNotEmpty && seenLabels.add(label)) {
          out.add((label: label, actions: actions));
        }
      }
    }

    if (hasSpansOrCoalescedText) {
      collectFrom(plainRenderedText(tree, node), tree.textSpans(node));
    }
    final indText = applyTransform(truncationIndicatorText);
    if (indText.isNotEmpty) {
      collectFrom(indText, tree.indicatorTextSpans(node));
    }
    return out;
  }

  /// Builds a rich [TextSpan] for [node], attaching [TapGestureRecognizer]s to
  /// interactive runs (`HAS_ACTIONS` bit `1 << 15`), links, inline attachments,
  /// and rounded code/mark pills, storing allocated recognizers in
  /// [ownedRecognizers] for widget lifecycle disposal.
  TextSpan buildTextSpan({
    required UpbTree tree,
    required UpbNode node,
    required List<GestureRecognizer> ownedRecognizers,
    required void Function(List<ClientAction> actions) onRunTap,
    TextStyle? baseStyleOverride,
    int? maxCodeUnits,
  }) {
    final effBase = baseStyleOverride ?? style;
    final fullText = plainRenderedText(tree, node);
    final clippedText = (maxCodeUnits != null && maxCodeUnits < fullText.length)
        ? fullText.substring(0, math.max(0, maxCodeUnits))
        : fullText;
    if (!hasSpansOrCoalescedText || clippedText.isEmpty) {
      return TextSpan(text: clippedText, style: effBase);
    }
    final spans = tree.textSpans(node);
    if (spans.isEmpty) {
      return TextSpan(text: clippedText, style: effBase);
    }
    return _buildRichSpans(
      tree: tree,
      node: node,
      fullText: clippedText,
      spans: spans,
      baseStyle: effBase,
      ownedRecognizers: ownedRecognizers,
      onRunTap: onRunTap,
    );
  }

  /// Builds the rich [TextSpan] for `UINode.truncation_indicator` (e.g. a
  /// clickable `"… more"` suffix), or `null` if no indicator is configured.
  TextSpan? buildIndicatorSpan({
    required UpbTree tree,
    required UpbNode node,
    required List<GestureRecognizer> ownedRecognizers,
    required void Function(List<ClientAction> actions) onRunTap,
    TextStyle? baseStyleOverride,
  }) {
    final effBase = baseStyleOverride ?? style;
    final indText = applyTransform(truncationIndicatorText);
    final indSpans = tree.indicatorTextSpans(node);
    if (indText.isEmpty && indSpans.isEmpty) {
      return null;
    }
    if (indSpans.isEmpty) {
      return TextSpan(text: indText, style: effBase);
    }
    return _buildRichSpans(
      tree: tree,
      node: node,
      fullText: indText,
      spans: indSpans,
      baseStyle: effBase,
      ownedRecognizers: ownedRecognizers,
      onRunTap: onRunTap,
    );
  }

  TextSpan _buildRichSpans({
    required UpbTree tree,
    required UpbNode node,
    required String fullText,
    required List<UpbTextSpan> spans,
    required TextStyle baseStyle,
    required List<GestureRecognizer> ownedRecognizers,
    required void Function(List<ClientAction> actions) onRunTap,
  }) {
    final vp = tree.viewportPtr;
    final children = <InlineSpan>[];
    var cursor = 0;
    final codeUnitsLen = fullText.length;
    final baseFontSize = baseStyle.fontSize ?? 14.0;
    final scaleFactor = (style.fontSize != null && style.fontSize! > 0)
        ? (baseFontSize / style.fontSize!)
        : 1.0;

    for (final span in spans) {
      final start = span.start.clamp(0, codeUnitsLen);
      final end = (span.start + span.length).clamp(start, codeUnitsLen);
      if (start > cursor) {
        children.add(TextSpan(text: fullText.substring(cursor, start)));
      }

      final isIndicator = (span.runRef & 0x80000000) != 0;
      final runIdx = span.runRef & 0x7FFFFFFF;
      final hasValidRunRef =
          span.runRef != 0xFFFFFFFF &&
          runIdx >= 0 &&
          (isIndicator
              ? runIdx < node.truncationIndicatorStyledRunsCount(vp)
              : runIdx < node.styledRunsCount(vp));

      final isCodePill = span.isCodePill;
      final isMarkPill = span.isMarkPill;
      final isLinkFlag = span.isLink;
      final isAttachmentFlag = span.isAttachment;
      final isRoundedBgFlag = span.isRoundedBg;
      final hasFontVarsFlag = span.hasFontVariations;
      final packedRad = span.packedRadiusDp;

      final runSemanticTag = hasValidRunRef
          ? SemanticTag.fromValue(
              isIndicator
                  ? node.truncationIndicatorStyledRunsSemanticTag(vp, runIdx)
                  : node.styledRunsSemanticTag(vp, runIdx),
            )
          : null;
      final linkUrl = hasValidRunRef
          ? (isIndicator
                ? node.truncationIndicatorStyledRunsLinkUrl(vp, runIdx)
                : node.styledRunsLinkUrl(vp, runIdx))
          : '';
      final attachmentUrl = (isAttachmentFlag || hasValidRunRef)
          ? (hasValidRunRef
                ? (isIndicator
                      ? node.truncationIndicatorStyledRunsAttachmentUrl(
                          vp,
                          runIdx,
                        )
                      : node.styledRunsAttachmentUrl(vp, runIdx))
                : '')
          : '';
      final isAttachment = isAttachmentFlag || attachmentUrl.isNotEmpty;

      if (end > start || isAttachment) {
        final actions = <ClientAction>[];
        final hasRunActions =
            span.hasActions ||
            (isIndicator &&
                hasValidRunRef &&
                node.truncationIndicatorStyledRunsActionsCount(vp, runIdx) > 0);
        if (hasRunActions) {
          var idx = 0;
          while (true) {
            final bytes = tree.runActionBytes(node, span.runRef, idx);
            if (bytes == null || bytes.isEmpty) {
              break;
            }
            final decoded = ClientAction.fromProtoBytes(bytes);
            if (decoded != null) {
              actions.add(decoded);
            }
            idx++;
          }
        }
        if (actions.isEmpty && linkUrl.isNotEmpty) {
          actions.add(
            ClientAction(
              trigger: 'onTap',
              scriptPayload: '',
              commands: <ClientCommand>[
                ClientCommand(
                  commandType: 2,
                  payloadTag: 3,
                  payload: NavigateCommandPayload(screenId: linkUrl),
                  once: false,
                ),
              ],
              debounceMs: 0,
              throttleMs: 0,
              rowScope: Uint8List(0),
              once: false,
              intersectionRatio: 0.0,
              intersectionDirection: 0,
              dwellMs: 0,
              visibilityGroup: '',
            ),
          );
        }

        GestureRecognizer? recognizer;
        if (actions.isNotEmpty && !isAttachment) {
          final tap = TapGestureRecognizer()..onTap = () => onRunTap(actions);
          ownedRecognizers.add(tap);
          recognizer = tap;
        }

        final double? runFontSize;
        if (span.fontSize > 0) {
          runFontSize = span.fontSize * scaleFactor;
        } else if (span.isSub || span.isSup) {
          runFontSize = baseFontSize * 0.8;
        } else if (span.isSmall) {
          runFontSize = baseFontSize * 0.85;
        } else {
          runFontSize = null;
        }
        final effectiveRunFontSize = runFontSize ?? baseFontSize;

        if (isAttachment) {
          final attAlt = hasValidRunRef
              ? (isIndicator
                    ? node.truncationIndicatorStyledRunsAttachmentAlt(
                        vp,
                        runIdx,
                      )
                    : node.styledRunsAttachmentAlt(vp, runIdx))
              : '';
          final attAlign = hasValidRunRef
              ? InlineAttachmentAlign.fromValue(
                  isIndicator
                      ? node.truncationIndicatorStyledRunsAttachmentAlign(
                          vp,
                          runIdx,
                        )
                      : node.styledRunsAttachmentAlign(vp, runIdx),
                )
              : InlineAttachmentAlign.unspecified;
          final attWidth = hasValidRunRef
              ? (isIndicator
                    ? resolveAetherDimensionDp(
                        hasAuto: node
                            .hasTruncationIndicatorStyledRunsAttachmentWidthAuto(
                              vp,
                              runIdx,
                            ),
                        readAuto: () => node
                            .truncationIndicatorStyledRunsAttachmentWidthAuto(
                              vp,
                              runIdx,
                            ),
                        hasDp: node
                            .hasTruncationIndicatorStyledRunsAttachmentWidthDp(
                              vp,
                              runIdx,
                            ),
                        readDp: () =>
                            node.truncationIndicatorStyledRunsAttachmentWidthDp(
                              vp,
                              runIdx,
                            ),
                        hasTokenKey: node
                            .hasTruncationIndicatorStyledRunsAttachmentWidthTokenKey(
                              vp,
                              runIdx,
                            ),
                        readTokenKey: () => node
                            .truncationIndicatorStyledRunsAttachmentWidthTokenKey(
                              vp,
                              runIdx,
                            ),
                        hasPercentage: node
                            .hasTruncationIndicatorStyledRunsAttachmentWidthPercentage(
                              vp,
                              runIdx,
                            ),
                        readPercentage: () => node
                            .truncationIndicatorStyledRunsAttachmentWidthPercentage(
                              vp,
                              runIdx,
                            ),
                        hasVh: node
                            .hasTruncationIndicatorStyledRunsAttachmentWidthVh(
                              vp,
                              runIdx,
                            ),
                        readVh: () =>
                            node.truncationIndicatorStyledRunsAttachmentWidthVh(
                              vp,
                              runIdx,
                            ),
                        hasVw: node
                            .hasTruncationIndicatorStyledRunsAttachmentWidthVw(
                              vp,
                              runIdx,
                            ),
                        readVw: () =>
                            node.truncationIndicatorStyledRunsAttachmentWidthVw(
                              vp,
                              runIdx,
                            ),
                        referenceLength: effectiveRunFontSize,
                        autoFallback: effectiveRunFontSize,
                      )
                    : resolveAetherDimensionDp(
                        hasAuto: node.hasStyledRunsAttachmentWidthAuto(
                          vp,
                          runIdx,
                        ),
                        readAuto: () =>
                            node.styledRunsAttachmentWidthAuto(vp, runIdx),
                        hasDp: node.hasStyledRunsAttachmentWidthDp(vp, runIdx),
                        readDp: () =>
                            node.styledRunsAttachmentWidthDp(vp, runIdx),
                        hasTokenKey: node.hasStyledRunsAttachmentWidthTokenKey(
                          vp,
                          runIdx,
                        ),
                        readTokenKey: () =>
                            node.styledRunsAttachmentWidthTokenKey(vp, runIdx),
                        hasPercentage: node
                            .hasStyledRunsAttachmentWidthPercentage(vp, runIdx),
                        readPercentage: () => node
                            .styledRunsAttachmentWidthPercentage(vp, runIdx),
                        hasVh: node.hasStyledRunsAttachmentWidthVh(vp, runIdx),
                        readVh: () =>
                            node.styledRunsAttachmentWidthVh(vp, runIdx),
                        hasVw: node.hasStyledRunsAttachmentWidthVw(vp, runIdx),
                        readVw: () =>
                            node.styledRunsAttachmentWidthVw(vp, runIdx),
                        referenceLength: effectiveRunFontSize,
                        autoFallback: effectiveRunFontSize,
                      ))
              : null;
          final attHeight = hasValidRunRef
              ? (isIndicator
                    ? resolveAetherDimensionDp(
                        hasAuto: node
                            .hasTruncationIndicatorStyledRunsAttachmentHeightAuto(
                              vp,
                              runIdx,
                            ),
                        readAuto: () => node
                            .truncationIndicatorStyledRunsAttachmentHeightAuto(
                              vp,
                              runIdx,
                            ),
                        hasDp: node
                            .hasTruncationIndicatorStyledRunsAttachmentHeightDp(
                              vp,
                              runIdx,
                            ),
                        readDp: () => node
                            .truncationIndicatorStyledRunsAttachmentHeightDp(
                              vp,
                              runIdx,
                            ),
                        hasTokenKey: node
                            .hasTruncationIndicatorStyledRunsAttachmentHeightTokenKey(
                              vp,
                              runIdx,
                            ),
                        readTokenKey: () => node
                            .truncationIndicatorStyledRunsAttachmentHeightTokenKey(
                              vp,
                              runIdx,
                            ),
                        hasPercentage: node
                            .hasTruncationIndicatorStyledRunsAttachmentHeightPercentage(
                              vp,
                              runIdx,
                            ),
                        readPercentage: () => node
                            .truncationIndicatorStyledRunsAttachmentHeightPercentage(
                              vp,
                              runIdx,
                            ),
                        hasVh: node
                            .hasTruncationIndicatorStyledRunsAttachmentHeightVh(
                              vp,
                              runIdx,
                            ),
                        readVh: () => node
                            .truncationIndicatorStyledRunsAttachmentHeightVh(
                              vp,
                              runIdx,
                            ),
                        hasVw: node
                            .hasTruncationIndicatorStyledRunsAttachmentHeightVw(
                              vp,
                              runIdx,
                            ),
                        readVw: () => node
                            .truncationIndicatorStyledRunsAttachmentHeightVw(
                              vp,
                              runIdx,
                            ),
                        referenceLength: effectiveRunFontSize,
                        autoFallback: effectiveRunFontSize,
                      )
                    : resolveAetherDimensionDp(
                        hasAuto: node.hasStyledRunsAttachmentHeightAuto(
                          vp,
                          runIdx,
                        ),
                        readAuto: () =>
                            node.styledRunsAttachmentHeightAuto(vp, runIdx),
                        hasDp: node.hasStyledRunsAttachmentHeightDp(vp, runIdx),
                        readDp: () =>
                            node.styledRunsAttachmentHeightDp(vp, runIdx),
                        hasTokenKey: node.hasStyledRunsAttachmentHeightTokenKey(
                          vp,
                          runIdx,
                        ),
                        readTokenKey: () =>
                            node.styledRunsAttachmentHeightTokenKey(vp, runIdx),
                        hasPercentage: node
                            .hasStyledRunsAttachmentHeightPercentage(
                              vp,
                              runIdx,
                            ),
                        readPercentage: () => node
                            .styledRunsAttachmentHeightPercentage(vp, runIdx),
                        hasVh: node.hasStyledRunsAttachmentHeightVh(vp, runIdx),
                        readVh: () =>
                            node.styledRunsAttachmentHeightVh(vp, runIdx),
                        hasVw: node.hasStyledRunsAttachmentHeightVw(vp, runIdx),
                        readVw: () =>
                            node.styledRunsAttachmentHeightVw(vp, runIdx),
                        referenceLength: effectiveRunFontSize,
                        autoFallback: effectiveRunFontSize,
                      ))
              : null;
          final placeholderAlign = switch (attAlign) {
            InlineAttachmentAlign.bottom => PlaceholderAlignment.bottom,
            InlineAttachmentAlign.baseline =>
              PlaceholderAlignment.aboveBaseline,
            InlineAttachmentAlign.center => PlaceholderAlignment.middle,
            _ => PlaceholderAlignment.middle,
          };
          final resolvedW = math.max(1.0, attWidth ?? effectiveRunFontSize);
          final resolvedH = math.max(1.0, attHeight ?? effectiveRunFontSize);
          children.add(
            WidgetSpan(
              alignment: placeholderAlign,
              baseline: placeholderAlign == PlaceholderAlignment.aboveBaseline
                  ? TextBaseline.alphabetic
                  : null,
              child: _buildInlineAttachmentWidget(
                url: attachmentUrl,
                alt: attAlt,
                width: resolvedW,
                height: resolvedH,
                onTap: actions.isNotEmpty ? () => onRunTap(actions) : null,
              ),
            ),
          );
          cursor = math.max(cursor, end);
          continue;
        }

        final isLink =
            isLinkFlag || linkUrl.isNotEmpty || runSemanticTag == SemanticTag.a;
        final isCode = isCodePill || runSemanticTag == SemanticTag.code;
        final isMark = isMarkPill || runSemanticTag == SemanticTag.mark;

        final decorations = <TextDecoration>[
          if (span.isUnderline || (isLink && !span.isStrikethrough))
            TextDecoration.underline,
          if (span.isStrikethrough) TextDecoration.lineThrough,
        ];
        FontWeight? runWeight;
        if (span.fontWeight > 0) {
          final clamped = ((span.fontWeight / 100).round() * 100).clamp(
            100,
            900,
          );
          runWeight = FontWeight.values[(clamped ~/ 100) - 1];
        } else if (span.isBold) {
          runWeight = FontWeight.bold;
        }

        List<ui.FontVariation>? runFontVars;
        if (hasFontVarsFlag && hasValidRunRef) {
          final fvCount = isIndicator
              ? node.truncationIndicatorStyledRunsFontVariationsCount(
                  vp,
                  runIdx,
                )
              : node.styledRunsFontVariationsCount(vp, runIdx);
          if (fvCount > 0) {
            final vars = <ui.FontVariation>[];
            for (var i = 0; i < fvCount; i++) {
              final tag = isIndicator
                  ? node.truncationIndicatorStyledRunsFontVariationsTag(
                      vp,
                      runIdx,
                      i,
                    )
                  : node.styledRunsFontVariationsTag(vp, runIdx, i);
              final val = isIndicator
                  ? node.truncationIndicatorStyledRunsFontVariationsValue(
                      vp,
                      runIdx,
                      i,
                    )
                  : node.styledRunsFontVariationsValue(vp, runIdx, i);
              if (tag.length == 4 && val.isFinite) {
                vars.add(ui.FontVariation(tag, val));
                if (tag == 'wght' && runWeight == null) {
                  final clamped = ((val / 100).round() * 100).clamp(100, 900);
                  runWeight = FontWeight.values[(clamped ~/ 100) - 1];
                }
              }
            }
            if (vars.isNotEmpty) {
              runFontVars = vars;
            }
          }
        }

        String? runFontFamily;
        if (span.isMonospace || isCode) {
          runFontFamily =
              AppFonts.instance.defaultFamilyFor(monospace: true) ??
              'monospace';
        } else if (span.hasFontFamily && hasValidRunRef) {
          final rawFam = isIndicator
              ? node.truncationIndicatorStyledRunsFontFamily(vp, runIdx)
              : node.styledRunsFontFamily(vp, runIdx);
          if (rawFam.isNotEmpty) {
            runFontFamily = _normalizeCssFontFamily(rawFam);
          }
        }
        double? runLetterSpacing;
        if (span.hasLetterSpacing && hasValidRunRef) {
          if (isIndicator &&
              node.hasTruncationIndicatorStyledRunsLetterSpacing(vp, runIdx)) {
            runLetterSpacing = node.truncationIndicatorStyledRunsLetterSpacing(
              vp,
              runIdx,
            );
          } else if (!isIndicator &&
              node.hasStyledRunsLetterSpacing(vp, runIdx)) {
            runLetterSpacing = node.styledRunsLetterSpacing(vp, runIdx);
          }
        }
        final runFeatures = (span.isSub || span.isSup)
            ? <ui.FontFeature>[
                if (span.isSub) const ui.FontFeature.subscripts(),
                if (span.isSup) const ui.FontFeature.superscripts(),
              ]
            : null;
        final explicitRadius = hasValidRunRef
            ? (isIndicator
                  ? (node.hasTruncationIndicatorStyledRunsBackgroundRadius(
                          vp,
                          runIdx,
                        )
                        ? node.truncationIndicatorStyledRunsBackgroundRadius(
                            vp,
                            runIdx,
                          )
                        : null)
                  : (node.hasStyledRunsBackgroundRadius(vp, runIdx)
                        ? node.styledRunsBackgroundRadius(vp, runIdx)
                        : null))
            : null;
        final radiusDp =
            explicitRadius ??
            (packedRad > 0 ? packedRad : ((isCode || isMark) ? 4.0 : 0.0));
        final runColor = span.fgArgb != 0
            ? Color(span.fgArgb)
            : (isLink ? linkActiveColor : null);
        final runText = fullText.substring(start, end);

        final isPill =
            isCode ||
            isMark ||
            isRoundedBgFlag ||
            radiusDp > 0 ||
            (span.bgArgb != 0 &&
                (highlightPaddingHorizontal != null ||
                    highlightPaddingVertical != null));

        final runStyle = TextStyle(
          fontWeight: runWeight,
          fontStyle: span.isItalic ? FontStyle.italic : null,
          fontFamily: runFontFamily,
          fontSize: runFontSize,
          letterSpacing: runLetterSpacing,
          fontFeatures: runFeatures,
          fontVariations: runFontVars,
          color: runColor,
          backgroundColor: (!isPill && span.bgArgb != 0)
              ? Color(span.bgArgb)
              : null,
          decoration: decorations.isEmpty
              ? null
              : TextDecoration.combine(decorations),
          decorationStyle: _decodeTextDecorationStyle(span.decorationStyleCode),
        );

        if (isPill) {
          final pillBg = span.bgArgb != 0
              ? Color(span.bgArgb)
              : (isCode ? const Color(0x1F64748B) : const Color(0x4DFACC15));
          final padH = math.max(
            0.0,
            highlightPaddingHorizontal ?? (isCode ? 4.0 : 3.0),
          );
          final padV = math.max(0.0, highlightPaddingVertical ?? 1.0);
          Widget pill = DecoratedBox(
            decoration: BoxDecoration(
              color: pillBg,
              borderRadius: BorderRadius.circular(math.max(0.0, radiusDp)),
            ),
            child: Padding(
              padding: EdgeInsets.symmetric(horizontal: padH, vertical: padV),
              child: Text(runText, style: baseStyle.merge(runStyle)),
            ),
          );
          if (actions.isNotEmpty) {
            recognizer?.dispose();
            ownedRecognizers.remove(recognizer);
            pill = GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => onRunTap(actions),
              child: pill,
            );
          }
          children.add(
            WidgetSpan(alignment: PlaceholderAlignment.middle, child: pill),
          );
        } else {
          children.add(
            TextSpan(text: runText, style: runStyle, recognizer: recognizer),
          );
        }
      }
      cursor = math.max(cursor, end);
    }

    if (cursor < codeUnitsLen) {
      children.add(TextSpan(text: fullText.substring(cursor)));
    }

    return TextSpan(style: baseStyle, children: children);
  }

  static Widget _buildInlineAttachmentWidget({
    required String url,
    required String alt,
    required double width,
    required double height,
    VoidCallback? onTap,
  }) {
    Widget visual;
    if (url.startsWith('data:image/')) {
      final commaIdx = url.indexOf(',');
      Uint8List? bytes;
      if (commaIdx > 0 && url.substring(0, commaIdx).contains(';base64')) {
        try {
          bytes = base64Decode(url.substring(commaIdx + 1).trim());
        } on FormatException {
          bytes = null;
        }
      }
      visual = (bytes != null && bytes.isNotEmpty)
          ? Image.memory(
              bytes,
              width: width,
              height: height,
              fit: BoxFit.contain,
              errorBuilder: (_, _, _) => SizedBox(width: width, height: height),
            )
          : SizedBox(width: width, height: height);
    } else if (url.startsWith('http://') || url.startsWith('https://')) {
      visual = Image.network(
        url,
        width: width,
        height: height,
        fit: BoxFit.contain,
        errorBuilder: (_, _, _) => SizedBox(width: width, height: height),
      );
    } else {
      visual = SizedBox(
        width: width,
        height: height,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: const Color(0x1F64748B),
            borderRadius: BorderRadius.circular(2.0),
          ),
        ),
      );
    }
    if (onTap != null) {
      visual = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: visual,
      );
    }
    return Semantics(
      label: alt.isNotEmpty ? alt : null,
      image: true,
      child: SizedBox(width: width, height: height, child: visual),
    );
  }
}

/// Whether [node] carries [className] in its `class_selectors` list.
bool aetherNodeHasClass(int vp, UpbNode node, String className) {
  if (vp == 0 || !node.isValid) {
    return false;
  }
  final count = node.classSelectorsCount(vp);
  for (var i = 0; i < count; i++) {
    if (node.classSelectors(vp, i) == className) {
      return true;
    }
  }
  return false;
}

/// Whether [node]'s own background color represents a translucent modal
/// backdrop scrim (e.g. `--color-surface-overlay` on `.ae-drawer` or
/// `.ae-dialog-overlay`) rather than an opaque surface fill.
bool isAetherOverlayBackdropScrimColor(int vp, UpbNode node) {
  if (vp == 0 || !node.isValid) {
    return false;
  }
  final tokenKey = node.layoutStyleBackgroundColorTokenKey(vp).toLowerCase();
  if (tokenKey.contains('surface-overlay') ||
      tokenKey.contains('scrim') ||
      tokenKey.contains('backdrop')) {
    return true;
  }
  if (!node.hasLayoutStyleBackgroundColorArgb(vp)) {
    return false;
  }
  final argb = node.layoutStyleBackgroundColorArgb(vp);
  final alpha = (argb >>> 24) & 0xFF;
  if (alpha == 0 || alpha > 0xEB) {
    return false;
  }
  if (aetherNodeHasClass(vp, node, 'ae-drawer') ||
      aetherNodeHasClass(vp, node, 'ae-drawer-overlay') ||
      aetherNodeHasClass(vp, node, 'ae-dialog-overlay') ||
      aetherNodeHasClass(vp, node, 'ae-doc-drawer') ||
      aetherNodeHasClass(vp, node, 'ae-doc-search-modal')) {
    return true;
  }
  final r = (argb >>> 16) & 0xFF;
  final g = (argb >>> 8) & 0xFF;
  final b = argb & 0xFF;
  return r <= 0x20 && g <= 0x28 && b <= 0x38;
}

/// Whether [node] carries an explicit non-transparent, non-scrim surface fill.
bool aetherNodeHasOpaqueOrTokenSurface(UpbTree tree, int vp, UpbNode node) {
  if (vp == 0 || !node.isValid || isAetherOverlayBackdropScrimColor(vp, node)) {
    return false;
  }
  if (node.layoutStyleBackgroundColorTokenKey(vp).isNotEmpty) {
    return true;
  }
  if (node.hasLayoutStyleBackgroundColorArgb(vp) &&
      ((node.layoutStyleBackgroundColorArgb(vp) >>> 24) & 0xFF) > 0) {
    return true;
  }
  return (tree.renderFlags(node) & RenderFlags.styleMaskBackgroundGradient) !=
      0;
}

/// Whether a `DIALOG` [node] anchors near the top of the viewport (such as the
/// Markdown documentation search modal) rather than vertically centering.
bool isAetherTopAlignedDialog(UpbTree tree, int vp, UpbNode node) {
  if (vp == 0 || !node.isValid) {
    return false;
  }
  if (aetherNodeHasClass(vp, node, 'ae-doc-search-modal') ||
      node.id(vp) == 'ae_search_modal' ||
      node.dialogVisibleKey(vp) == '__ae_doc_search_modal_open') {
    return true;
  }
  final alignItems = CssAlign.fromValue(node.layoutStyleAlignItems(vp));
  final justify = CssJustifyContent.fromValue(
    node.layoutStyleJustifyContent(vp),
  );
  if (alignItems == CssAlign.flexStart ||
      justify == CssJustifyContent.flexStart) {
    return true;
  }
  return tree.childCount(node) == 1 &&
      tree.childAt(node, 0).id(vp) == 'ae_doc_search_card';
}

/// Whether a `DIALOG` or `DRAWER` [node] acts as a pass-through modal wrapper
/// whose single child renders its own card or drawer panel surface.
bool aetherOverlayChildProvidesOwnSurface(
  UpbTree tree,
  int vp,
  UpbNode node,
  NodeType nodeType,
) {
  if (vp == 0 ||
      !node.isValid ||
      aetherNodeHasOpaqueOrTokenSurface(tree, vp, node) ||
      tree.childCount(node) != 1) {
    return false;
  }
  final child = tree.childAt(node, 0);
  if (!child.isValid) {
    return false;
  }
  final childHasSurface = aetherNodeHasOpaqueOrTokenSurface(tree, vp, child);
  final childId = child.id(vp);
  if (nodeType == NodeType.dialog) {
    return childHasSurface ||
        childId == 'ae_doc_search_card' ||
        aetherNodeHasClass(vp, child, 'ae-dialog-card') ||
        aetherNodeHasClass(vp, child, 'ae-doc-search-card');
  }
  if (nodeType == NodeType.drawer) {
    final hasScrimBg = isAetherOverlayBackdropScrimColor(vp, node);
    final hasOwnWidthDp =
        node.hasLayoutStyleWidthDp(vp) && node.layoutStyleWidthDp(vp) > 0;
    final hasOwnWidthPct =
        node.hasLayoutStyleWidthPercentage(vp) &&
        node.layoutStyleWidthPercentage(vp) > 0 &&
        !(hasScrimBg && node.layoutStyleWidthPercentage(vp) == 1.0);
    if (hasOwnWidthDp || hasOwnWidthPct) {
      return false;
    }
    return childHasSurface ||
        childId == 'ae_doc_mobile_inner' ||
        aetherNodeHasClass(vp, child, 'ae-drawer-content') ||
        aetherNodeHasClass(vp, child, 'ae-doc-sidebar') ||
        (child.hasLayoutStyleWidthDp(vp) && child.layoutStyleWidthDp(vp) > 0);
  }
  return false;
}
