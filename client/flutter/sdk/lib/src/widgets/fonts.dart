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

import 'package:ffi/ffi.dart' as pkg_ffi;
import 'package:flutter/services.dart';

import '../ffi/core_bridge.dart' as core;
import '../ffi/upb_ffi_utils.dart';

/// Synchronizes `@font-face` declarations and default `sans`/`mono` font
/// families decoded by the Rust core (`core/src/app_fonts.rs`) with Flutter's
/// [FontLoader] and the native `FastText` shaper (`c_aether_register_app_font_face`).
final class AppFonts {
  AppFonts._();

  /// Shared process-wide font registry synchronized with the Rust core.
  static final AppFonts instance = AppFonts._();

  /// Optional host callback resolving a `@font-face` `src` path (e.g.
  /// `fonts/Inter-Regular.ttf`) to a local filesystem path.
  String? Function(String src)? fontFileResolver;

  /// Optional host callback resolving a `@font-face` `src` path to raw `.ttf` /
  /// `.otf` bytes.
  Uint8List? Function(String src)? fontBytesResolver;

  int _syncedGeneration = -1;
  int _syncedTokenGeneration = -1;
  String? _defaultSansFamily;
  String? _defaultMonoFamily;
  final Set<String> _bundledFamilies = <String>{};
  final Map<String, String> _lowerToCanonicalFamily = <String, String>{};
  final Set<String> _registeredFaces = <String>{};
  final List<Future<void>> _pendingLoads = <Future<void>>[];

  /// Waits for any in-flight [FontLoader.load] futures initiated by [sync].
  Future<void> waitForPendingLoads() async {
    while (_pendingLoads.isNotEmpty) {
      final snapshot = List<Future<void>>.of(_pendingLoads);
      _pendingLoads.clear();
      await Future.wait(snapshot);
    }
  }

  /// Returns the app-configured default font family for sans-serif or
  /// monospace text, or `null` if unset.
  String? defaultFamilyFor({required bool monospace}) =>
      monospace ? _defaultMonoFamily : _defaultSansFamily;

  /// Whether [family] matches a `@font-face` family declared in the active
  /// design-token / seed bundle.
  bool hasBundledFamily(String family) =>
      _lowerToCanonicalFamily.containsKey(family.trim().toLowerCase());

  /// Resolves a CSS `font-family` list (such as `'Inter, system-ui, sans-serif'`)
  /// to a bundled `@font-face` family name when available, or `null` otherwise.
  String? canonicalFamilyName(String? rawCssFamily) {
    if (rawCssFamily == null || rawCssFamily.isEmpty) {
      return null;
    }
    for (final rawCandidate in rawCssFamily.split(',')) {
      var cleaned = rawCandidate.trim();
      if (cleaned.length >= 2 &&
          ((cleaned.startsWith('"') && cleaned.endsWith('"')) ||
              (cleaned.startsWith("'") && cleaned.endsWith("'")))) {
        cleaned = cleaned.substring(1, cleaned.length - 1).trim();
      }
      if (cleaned.isEmpty) {
        continue;
      }
      final canonical = _lowerToCanonicalFamily[cleaned.toLowerCase()];
      if (canonical != null) {
        return canonical;
      }
    }
    return null;
  }

  /// Synchronizes any newly loaded `@font-face` rules from the Rust core.
  ///
  /// Safe to call repeatedly; returns immediately in `O(1)` when
  /// `c_aether_app_fonts_generation()` and `c_aether_token_generation()` have
  /// not changed.
  void sync({bool force = false}) {
    final gen = core.c_aether_app_fonts_generation();
    final tokenGen = core.c_aether_token_generation();
    if (!force &&
        gen == _syncedGeneration &&
        tokenGen == _syncedTokenGeneration) {
      return;
    }
    _syncedGeneration = gen;
    _syncedTokenGeneration = tokenGen;

    final encoded = _readEncodedAppFonts();
    if (encoded.isEmpty) {
      return;
    }

    var registeredNativeFace = false;
    final pendingLoaderFaces = <String, List<ByteData>>{};
    for (final line in const LineSplitter().convert(encoded)) {
      if (line.isEmpty) {
        continue;
      }
      final fields = line.split('\t');
      if (fields.isEmpty) {
        continue;
      }
      if (fields[0] == 'D' && fields.length >= 3) {
        final slot = fields[1].trim();
        final family = fields[2].trim();
        if (family.isNotEmpty) {
          if (slot == 'mono') {
            _defaultMonoFamily = family;
          } else if (slot == 'sans') {
            _defaultSansFamily = family;
          }
        }
        continue;
      }
      if (fields[0] == 'F' && fields.length >= 6) {
        final family = fields[1].trim();
        if (family.isEmpty) {
          continue;
        }
        final weight = int.tryParse(fields[2].trim()) ?? 400;
        final maxWeight = int.tryParse(fields[3].trim()) ?? weight;
        final italic = fields[4].trim() == '1' ? 1 : 0;
        final src = fields[5].trim();
        _bundledFamilies.add(family);
        _lowerToCanonicalFamily[family.toLowerCase()] = family;

        final faceKey = '$family|$weight|$maxWeight|$italic|$src';
        if (_registeredFaces.contains(faceKey) || src.isEmpty) {
          continue;
        }

        final resolvedPath = _resolveFontFilePath(src);
        var registeredAny = false;
        if (resolvedPath != null) {
          withUtf8Bytes(resolvedPath, (pathPtr, pathLen) {
            withUtf8Bytes(family, (famPtr, famLen) {
              core.c_aether_register_app_font_face(
                pathPtr,
                pathLen,
                famPtr,
                famLen,
                weight,
                maxWeight,
                italic,
              );
            });
          });
          registeredAny = true;
          registeredNativeFace = true;
        }

        final fontBytes = _resolveFontBytes(src, resolvedPath);
        if (fontBytes != null && fontBytes.isNotEmpty) {
          pendingLoaderFaces
              .putIfAbsent(family, () => <ByteData>[])
              .add(ByteData.sublistView(fontBytes));
          registeredAny = true;
        }

        if (registeredAny) {
          _registeredFaces.add(faceKey);
        }
      }
    }

    if (registeredNativeFace) {
      core.c_aether_install_registered_font_fallback();
    }

    if (pendingLoaderFaces.isNotEmpty) {
      _loadIntoFlutterEngine(pendingLoaderFaces);
    }
  }

  /// Installs any registered native `FastText` font faces into the core's
  /// fallback chain (`c_aether_install_registered_font_fallback`).
  bool installRegisteredFontFallback() =>
      core.c_aether_install_registered_font_fallback() != 0;

  /// Clears cached state in Dart so unit tests can re-verify custom resolvers.
  void resetForTest() {
    _syncedGeneration = -1;
    _syncedTokenGeneration = -1;
    _defaultSansFamily = null;
    _defaultMonoFamily = null;
    _bundledFamilies.clear();
    _lowerToCanonicalFamily.clear();
    _registeredFaces.clear();
    fontFileResolver = null;
    fontBytesResolver = null;
  }

  static String _readEncodedAppFonts() {
    final needed = core.c_aether_app_fonts_encoded(ffi.nullptr, 0);
    if (needed <= 0) {
      return '';
    }
    final buf = pkg_ffi.calloc<ffi.Uint8>(needed);
    try {
      final written = core.c_aether_app_fonts_encoded(buf, needed);
      final len = written < needed ? written : needed;
      if (len <= 0) {
        return '';
      }
      return utf8.decode(buf.asTypedList(len), allowMalformed: true);
    } finally {
      pkg_ffi.calloc.free(buf);
    }
  }

  String? _resolveFontFilePath(String src) {
    final custom = fontFileResolver?.call(src);
    if (custom != null && custom.isNotEmpty) {
      final f = File(custom);
      if (f.existsSync()) {
        return f.path;
      }
    }
    if (src.startsWith('data:') ||
        src.startsWith('http://') ||
        src.startsWith('https://')) {
      return null;
    }
    final normalized = src.startsWith('file://')
        ? Uri.parse(src).toFilePath()
        : src;
    final direct = File(normalized);
    if (direct.existsSync()) {
      return direct.path;
    }
    return null;
  }

  Uint8List? _resolveFontBytes(String src, String? resolvedPath) {
    final customBytes = fontBytesResolver?.call(src);
    if (customBytes != null && customBytes.isNotEmpty) {
      return customBytes;
    }
    if (src.startsWith('data:')) {
      final comma = src.indexOf(',');
      if (comma > 0) {
        final header = src.substring(0, comma).toLowerCase();
        final payload = src.substring(comma + 1);
        if (header.contains(';base64')) {
          try {
            return base64Decode(payload.replaceAll(RegExp(r'\s+'), ''));
          } on FormatException {
            return null;
          }
        }
      }
      return null;
    }
    if (resolvedPath != null) {
      try {
        return File(resolvedPath).readAsBytesSync();
      } on IOException {
        return null;
      }
    }
    return null;
  }

  void _loadIntoFlutterEngine(Map<String, List<ByteData>> families) {
    try {
      // Ensure a binary messenger / ServicesBinding exists before invoking FontLoader.
      if (ServicesBinding.rootIsolateToken == null &&
          !_hasInitializedServicesBinding()) {
        return;
      }
      for (final entry in families.entries) {
        final loader = FontLoader(entry.key);
        for (final data in entry.value) {
          loader.addFont(Future<ByteData>.value(data));
        }
        late final Future<void> fut;
        fut = loader.load().catchError((Object _) {}).whenComplete(() {
          _pendingLoads.remove(fut);
        });
        _pendingLoads.add(fut);
      }
    } on Object {
      // Headless pure-Dart unit tests without a Flutter engine still exercise
      // FastText registration via `c_aether_register_app_font_face`.
    }
  }

  static bool _hasInitializedServicesBinding() {
    try {
      // Accessing defaultBinaryMessenger throws if no binding is initialized.
      ServicesBinding.instance.defaultBinaryMessenger;
      return true;
    } on Object {
      return false;
    }
  }
}
