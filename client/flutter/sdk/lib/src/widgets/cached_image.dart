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
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../state/observable_state_store.dart';
import 'blob_registry.dart';
import 'runtime_controller.dart';

/// Parsed candidate from an HTML `srcset` attribute.
final class SrcsetCandidate {
  /// Creates a parsed `srcset` candidate.
  const SrcsetCandidate({required this.url, this.widthPx, this.densityX});

  /// Candidate image URL.
  final String url;

  /// Optional width descriptor (`320w`).
  final int? widthPx;

  /// Optional pixel-density descriptor (`2x`).
  final double? densityX;
}

/// Parses an HTML `srcset` string into ordered [SrcsetCandidate]s.
List<SrcsetCandidate> parseAetherSrcsetCandidates(String srcset) {
  if (srcset.trim().isEmpty) {
    return const <SrcsetCandidate>[];
  }
  final out = <SrcsetCandidate>[];
  var i = 0;
  final n = srcset.length;
  bool isWsOrComma(int c) =>
      c == 0x20 ||
      c == 0x09 ||
      c == 0x0A ||
      c == 0x0D ||
      c == 0x0C ||
      c == 0x2C;
  bool isWs(int c) =>
      c == 0x20 || c == 0x09 || c == 0x0A || c == 0x0D || c == 0x0C;

  while (i < n) {
    while (i < n && isWsOrComma(srcset.codeUnitAt(i))) {
      i++;
    }
    if (i >= n) {
      break;
    }
    final urlStart = i;
    while (i < n && !isWs(srcset.codeUnitAt(i))) {
      if (srcset.codeUnitAt(i) == 0x2C &&
          !srcset.substring(urlStart, i).startsWith('data:')) {
        break;
      }
      i++;
    }
    var url = srcset.substring(urlStart, i);
    var trailingComma = false;
    while (url.endsWith(',')) {
      url = url.substring(0, url.length - 1);
      trailingComma = true;
    }
    var desc = '';
    if (!trailingComma) {
      final descStart = i;
      var depth = 0;
      while (i < n) {
        final ch = srcset.codeUnitAt(i);
        if (ch == 0x28) {
          depth++;
        } else if (ch == 0x29 && depth > 0) {
          depth--;
        } else if (ch == 0x2C && depth == 0) {
          i++;
          break;
        }
        i++;
      }
      desc = srcset.substring(descStart, i).replaceAll(',', '').trim();
    }
    if (url.isEmpty) {
      continue;
    }
    int? widthPx;
    double? densityX;
    if (desc.isEmpty) {
      densityX = 1.0;
    } else {
      final token = desc.split(RegExp(r'\s+')).first.toLowerCase();
      if (token.endsWith('w')) {
        final w = int.tryParse(token.substring(0, token.length - 1));
        if (w != null && w > 0) {
          widthPx = w;
        } else {
          continue;
        }
      } else if (token.endsWith('x')) {
        final x = double.tryParse(token.substring(0, token.length - 1));
        if (x != null && x.isFinite && x > 0) {
          densityX = x;
        } else {
          continue;
        }
      } else {
        continue;
      }
    }
    out.add(SrcsetCandidate(url: url, widthPx: widthPx, densityX: densityX));
  }
  return out;
}

/// Evaluates an HTML `sizes` attribute against [viewportWidthDp] into CSS px.
double resolveAetherSizesToCssPx(String sizes, double viewportWidthDp) {
  final safeVw = viewportWidthDp > 0 ? viewportWidthDp : 390.0;
  if (sizes.trim().isEmpty) {
    return safeVw;
  }
  for (final rawEntry in _splitTopLevelCommas(sizes)) {
    final trimmed = rawEntry.trim();
    if (trimmed.isEmpty) {
      continue;
    }
    var lengthExpr = trimmed;
    if (trimmed.startsWith('(')) {
      final closeIdx = _matchingCloseParen(trimmed, 0);
      if (closeIdx > 0 && closeIdx + 1 < trimmed.length) {
        final cond = trimmed.substring(1, closeIdx).trim();
        if (!_matchesMediaCondition(cond, safeVw)) {
          continue;
        }
        lengthExpr = trimmed.substring(closeIdx + 1).trim();
      }
    }
    final resolved = _parseCssSizeLengthPx(lengthExpr, safeVw);
    if (resolved != null && resolved > 0) {
      return resolved;
    }
  }
  return safeVw;
}

List<String> _splitTopLevelCommas(String input) {
  final parts = <String>[];
  var depth = 0;
  var start = 0;
  for (var i = 0; i < input.length; i++) {
    final c = input.codeUnitAt(i);
    if (c == 0x28) {
      depth++;
    } else if (c == 0x29 && depth > 0) {
      depth--;
    } else if (c == 0x2C && depth == 0) {
      parts.add(input.substring(start, i));
      start = i + 1;
    }
  }
  parts.add(input.substring(start));
  return parts;
}

int _matchingCloseParen(String text, int openIndex) {
  var depth = 0;
  for (var i = openIndex; i < text.length; i++) {
    final c = text.codeUnitAt(i);
    if (c == 0x28) {
      depth++;
    } else if (c == 0x29) {
      depth--;
      if (depth == 0) {
        return i;
      }
    }
  }
  return -1;
}

bool _matchesMediaCondition(String cond, double vw) {
  final m = RegExp(
    r'^(min-width|max-width)\s*:\s*([0-9.]+)\s*(px|rem|em)?$',
    caseSensitive: false,
  ).firstMatch(cond);
  if (m == null) {
    return false;
  }
  final prop = m.group(1)!.toLowerCase();
  final rawNum = double.tryParse(m.group(2)!) ?? 0.0;
  final unit = (m.group(3) ?? 'px').toLowerCase();
  final thresholdPx = (unit == 'rem' || unit == 'em') ? rawNum * 16.0 : rawNum;
  return prop == 'min-width' ? vw >= thresholdPx : vw <= thresholdPx;
}

double? _parseCssSizeLengthPx(String expr, double vw) {
  final lower = expr.trim().toLowerCase();
  if (lower.endsWith('vw')) {
    final v = double.tryParse(lower.substring(0, lower.length - 2).trim());
    return v != null ? vw * (v / 100.0) : null;
  }
  if (lower.endsWith('px')) {
    return double.tryParse(lower.substring(0, lower.length - 2).trim());
  }
  if (lower.endsWith('rem') || lower.endsWith('em')) {
    final cut = lower.endsWith('rem') ? 3 : 2;
    final v = double.tryParse(lower.substring(0, lower.length - cut).trim());
    return v != null ? v * 16.0 : null;
  }
  return double.tryParse(lower);
}

/// Picks the best `srcset` URL for [slotCssWidthPx] and [devicePixelRatio].
String? pickAetherSrcsetUrl({
  required String srcset,
  required String sizes,
  required double viewportWidthDp,
  required double devicePixelRatio,
  double? explicitSlotWidthDp,
}) {
  final candidates = parseAetherSrcsetCandidates(srcset);
  if (candidates.isEmpty) {
    return null;
  }
  final dpr = devicePixelRatio > 0 ? devicePixelRatio : 1.0;
  final widthCandidates =
      candidates.where((c) => c.widthPx != null).toList(growable: false)
        ..sort((a, b) => a.widthPx!.compareTo(b.widthPx!));
  if (widthCandidates.isNotEmpty) {
    final slotCss =
        explicitSlotWidthDp ??
        resolveAetherSizesToCssPx(sizes, viewportWidthDp);
    final neededDevicePx = slotCss * dpr;
    for (final c in widthCandidates) {
      if (c.widthPx! >= neededDevicePx) {
        return c.url;
      }
    }
    return widthCandidates.last.url;
  }

  final densityCandidates =
      candidates.where((c) => c.densityX != null).toList(growable: false)
        ..sort((a, b) => a.densityX!.compareTo(b.densityX!));
  if (densityCandidates.isNotEmpty) {
    for (final c in densityCandidates) {
      if (c.densityX! >= dpr) {
        return c.url;
      }
    }
    return densityCandidates.last.url;
  }
  return candidates.first.url;
}

/// Resolves the best URL for an `IMAGE` node from `<picture><source>` entries,
/// `image_srcset` / `image_sizes`, or `url`.
String resolveAetherImageSourceUrl({
  required int viewportPtr,
  required UpbNode node,
  required double viewportWidthDp,
  required double devicePixelRatio,
  required bool isDark,
}) {
  final explicitW =
      node.hasLayoutStyleWidthDp(viewportPtr) &&
          node.layoutStyleWidthDp(viewportPtr) > 0
      ? node.layoutStyleWidthDp(viewportPtr)
      : null;

  final sourceCount = node.imageSourcesCount(viewportPtr);
  for (var i = 0; i < sourceCount; i++) {
    final media = node.imageSourcesMedia(viewportPtr, i).trim();
    if (media.isNotEmpty &&
        !_matchesPictureSourceMedia(media, viewportWidthDp, isDark)) {
      continue;
    }
    final type = node.imageSourcesType(viewportPtr, i).trim().toLowerCase();
    if (type.isNotEmpty && !_isSupportedImageMime(type)) {
      continue;
    }
    final srcSet = node.imageSourcesSrcset(viewportPtr, i);
    final srcSizes = node.imageSourcesSizes(viewportPtr, i);
    final picked = pickAetherSrcsetUrl(
      srcset: srcSet,
      sizes: srcSizes.isNotEmpty ? srcSizes : node.imageSizes(viewportPtr),
      viewportWidthDp: viewportWidthDp,
      devicePixelRatio: devicePixelRatio,
      explicitSlotWidthDp: explicitW,
    );
    if (picked != null && picked.isNotEmpty) {
      return picked;
    }
  }

  final ownSrcset = node.imageSrcset(viewportPtr);
  if (ownSrcset.isNotEmpty) {
    final picked = pickAetherSrcsetUrl(
      srcset: ownSrcset,
      sizes: node.imageSizes(viewportPtr),
      viewportWidthDp: viewportWidthDp,
      devicePixelRatio: devicePixelRatio,
      explicitSlotWidthDp: explicitW,
    );
    if (picked != null && picked.isNotEmpty) {
      return picked;
    }
  }
  return node.url(viewportPtr);
}

bool _matchesPictureSourceMedia(String media, double vw, bool isDark) {
  final inner = media.startsWith('(') && media.endsWith(')')
      ? media.substring(1, media.length - 1).trim()
      : media;
  final schemeMatch = RegExp(
    r'prefers-color-scheme\s*:\s*(dark|light)',
    caseSensitive: false,
  ).firstMatch(inner);
  if (schemeMatch != null) {
    final wantDark = schemeMatch.group(1)!.toLowerCase() == 'dark';
    return wantDark == isDark;
  }
  return _matchesMediaCondition(inner, vw);
}

bool _isSupportedImageMime(String mime) => switch (mime) {
  'image/png' ||
  'image/jpeg' ||
  'image/jpg' ||
  'image/gif' ||
  'image/webp' ||
  'image/bmp' ||
  'image/svg+xml' => true,
  _ => false,
};

/// W3C Referrer Policy §8.3 computation matching Android's `ReferrerPolicies`.
abstract final class ReferrerPolicies {
  /// Maximum serialized referrer byte/character length per W3C §8.3.
  static const int maxReferrerLength = 4096;

  /// Computes the `Referer` header value to send when fetching [targetUrl] from
  /// [sourceUrl] under [policy], or `null` when omitted.
  static String? referrerFor({
    required ReferrerPolicy policy,
    required String? sourceUrl,
    required String targetUrl,
  }) {
    if (sourceUrl == null || sourceUrl.isEmpty) {
      return null;
    }
    final src = Uri.tryParse(sourceUrl);
    final dst = Uri.tryParse(targetUrl);
    if (src == null || dst == null || !_isHttpScheme(src.scheme)) {
      return null;
    }
    final effective = policy == ReferrerPolicy.unspecified
        ? ReferrerPolicy.strictOriginWhenCrossOrigin
        : policy;
    final strippedFull = _stripForReferrer(src, originOnly: false);
    final originOnly = _stripForReferrer(src, originOnly: true);
    final sameOrigin = _isSameOrigin(src, dst);
    final downgrade =
        _isPotentiallyTrustworthy(src) && !_isPotentiallyTrustworthy(dst);

    final candidate = switch (effective) {
      ReferrerPolicy.noReferrer => null,
      ReferrerPolicy.noReferrerWhenDowngrade => downgrade ? null : strippedFull,
      ReferrerPolicy.origin => originOnly,
      ReferrerPolicy.originWhenCrossOrigin =>
        sameOrigin ? strippedFull : originOnly,
      ReferrerPolicy.sameOrigin => sameOrigin ? strippedFull : null,
      ReferrerPolicy.strictOrigin => downgrade ? null : originOnly,
      ReferrerPolicy.strictOriginWhenCrossOrigin ||
      ReferrerPolicy.unspecified =>
        sameOrigin ? strippedFull : (downgrade ? null : originOnly),
      ReferrerPolicy.unsafeUrl => strippedFull,
    };
    if (candidate == null) {
      return null;
    }
    if (candidate.length > maxReferrerLength) {
      return originOnly.length <= maxReferrerLength ? originOnly : null;
    }
    return candidate;
  }

  static bool _isHttpScheme(String s) {
    final l = s.toLowerCase();
    return l == 'http' || l == 'https';
  }

  static bool _isPotentiallyTrustworthy(Uri uri) {
    final scheme = uri.scheme.toLowerCase();
    if (scheme == 'https') {
      return true;
    }
    if (scheme != 'http') {
      return false;
    }
    final host = uri.host.toLowerCase();
    return host == 'localhost' ||
        host == '127.0.0.1' ||
        host == '::1' ||
        host == '[::1]' ||
        host.endsWith('.localhost');
  }

  static bool _isSameOrigin(Uri a, Uri b) =>
      a.scheme.toLowerCase() == b.scheme.toLowerCase() &&
      a.host.toLowerCase() == b.host.toLowerCase() &&
      _effectivePort(a) == _effectivePort(b);

  static int _effectivePort(Uri u) {
    if (u.hasPort) {
      return u.port;
    }
    return u.scheme.toLowerCase() == 'https' ? 443 : 80;
  }

  static String _stripForReferrer(Uri u, {required bool originOnly}) {
    final cleaned = Uri(
      scheme: u.scheme.toLowerCase(),
      host: u.host.toLowerCase(),
      port: u.hasPort ? u.port : null,
      path: originOnly ? '/' : (u.path.isEmpty ? '/' : u.path),
      query: originOnly || !u.hasQuery ? null : u.query,
    );
    return cleaned.toString();
  }
}

/// Cross-origin credential attachment rule matching Android's `ImageFetchPolicy`.
abstract final class ImageFetchPolicy {
  /// Returns `true` when [mode] permits credentials on [targetUrl] relative to
  /// [originUrl].
  static bool requestsCredentials({
    required CrossOriginMode mode,
    required String targetUrl,
    required String? originUrl,
  }) {
    return switch (mode) {
      CrossOriginMode.useCredentials => true,
      CrossOriginMode.anonymous => _sameOrigin(targetUrl, originUrl),
      CrossOriginMode.unspecified => false,
    };
  }

  static bool _sameOrigin(String targetUrl, String? originUrl) {
    if (originUrl == null || originUrl.isEmpty) {
      return false;
    }
    final a = Uri.tryParse(targetUrl);
    final b = Uri.tryParse(originUrl);
    if (a == null || b == null) {
      return false;
    }
    return ReferrerPolicies._isSameOrigin(a, b);
  }
}

/// Coordinates `fetchPriority="high"` vs `"low"` image loads so low-priority
/// fetches yield while high-priority fetches are in flight.
final class ImagePriorityCoordinator {
  ImagePriorityCoordinator._();

  /// Shared process-wide coordinator.
  static final ImagePriorityCoordinator instance = ImagePriorityCoordinator._();

  int _highInFlight = 0;
  final List<Completer<void>> _lowWaiters = <Completer<void>>[];

  /// Number of `HIGH`-priority image loads currently in flight.
  int get highInFlight => _highInFlight;

  /// Runs [work] honoring [priority] (`image_priority` or `fetch_priority`).
  Future<T> schedule<T>(
    FetchPriority priority,
    Future<T> Function() work,
  ) async {
    if (priority == FetchPriority.high) {
      _highInFlight++;
      try {
        return await work();
      } finally {
        _highInFlight = math.max(0, _highInFlight - 1);
        if (_highInFlight == 0 && _lowWaiters.isNotEmpty) {
          final ready = List<Completer<void>>.of(_lowWaiters);
          _lowWaiters.clear();
          for (final w in ready) {
            if (!w.isCompleted) {
              w.complete();
            }
          }
        }
      }
    }
    if (priority == FetchPriority.low && _highInFlight > 0) {
      final waiter = Completer<void>();
      _lowWaiters.add(waiter);
      await waiter.future.timeout(
        const Duration(milliseconds: 2000),
        onTimeout: () {
          _lowWaiters.remove(waiter);
        },
      );
    }
    return work();
  }
}

/// Decodes a `data:image/...` URI into raw bytes, or `null` if invalid.
Uint8List? decodeAetherDataImageUri(String url) {
  if (!url.startsWith('data:')) {
    return null;
  }
  final comma = url.indexOf(',');
  if (comma < 0) {
    return null;
  }
  final meta = url.substring(5, comma).toLowerCase();
  final payload = url.substring(comma + 1);
  try {
    if (meta.contains(';base64')) {
      return base64Decode(payload.replaceAll(RegExp(r'\s+'), ''));
    }
    return Uint8List.fromList(utf8.encode(Uri.decodeComponent(payload)));
  } on FormatException {
    return null;
  }
}

/// One item in an `image_gallery` lightbox group.
final class GalleryMember {
  /// Creates a gallery item.
  const GalleryMember({
    required this.handle,
    required this.url,
    required this.alt,
  });

  /// Arena handle of the originating `IMAGE` node.
  final int handle;

  /// Full-resolution URL (`image_full_res_url` when non-empty, else `url`).
  final String url;

  /// Alt text caption.
  final String alt;
}

/// Collects all `IMAGE` nodes in [tree] sharing [galleryName] in tree order.
List<GalleryMember> collectAetherGalleryMembers(
  UpbTree tree,
  String galleryName,
) {
  final vp = tree.viewportPtr;
  if (vp == 0 || galleryName.isEmpty) {
    return const <GalleryMember>[];
  }
  final out = <GalleryMember>[];
  void walk(UpbNode n) {
    if (!tree.isValid(n)) {
      return;
    }
    if (NodeType.fromValue(n.type(vp)) == NodeType.image &&
        n.imageGallery(vp) == galleryName) {
      final fullRes = n.imageFullResUrl(vp);
      final url = fullRes.isNotEmpty ? fullRes : n.url(vp);
      if (url.isNotEmpty) {
        out.add(GalleryMember(handle: n.handle, url: url, alt: n.imageAlt(vp)));
      }
    }
    final count = tree.childCount(n);
    for (var i = 0; i < count; i++) {
      walk(tree.childAt(n, i));
    }
  }

  walk(tree.root);
  return out;
}

/// Rich `IMAGE` widget honoring `image_srcset`, `image_sizes`, `image_sources`,
/// `loading_strategy`, `fetch_priority` / `image_priority`, `cross_origin_mode`,
/// `referrer_policy`, `image_placeholder`, `image_error_placeholder`,
/// `image_fade_transition`, `image_playback_playing`, and
/// `image_zoomable` / `image_full_res_url` / `image_gallery` lightbox zoom.
final class RichImageView extends StatefulWidget {
  /// Creates a rich image view for [node].
  const RichImageView({
    required this.controller,
    required this.node,
    required this.resolvedUrl,
    required this.fit,
    required this.fallbackBuilder,
    required this.lookupPredecoded,
    required this.resolveLocalFile,
    this.tintColor,
    super.key,
  });

  /// Owning runtime controller.
  final RuntimeController controller;

  /// `IMAGE` node handle.
  final UpbNode node;

  /// Resolved candidate URL from `<picture>` / `srcset` / `url`.
  final String resolvedUrl;

  /// Box fit mode.
  final BoxFit fit;

  /// Fallback widget builder while loading or on error when no custom
  /// placeholder is specified.
  final Widget Function(String url) fallbackBuilder;

  /// Lookup callback for predecoded test/cached `ui.Image`s.
  final ui.Image? Function(String url) lookupPredecoded;

  /// Lookup callback for local filesystem raster assets.
  final File? Function(String url) resolveLocalFile;

  /// Optional tint color applied with `BlendMode.srcIn`.
  final Color? tintColor;

  @override
  State<RichImageView> createState() => _RichImageViewState();
}

final class _RichImageViewState extends State<RichImageView> {
  Uint8List? _networkBytes;
  ui.Image? _frozenFirstFrame;
  bool _loadFailed = false;
  bool _lazyActivated = false;
  String _loadedForKey = '';
  StateStore? _loadedForStore;

  @override
  void initState() {
    super.initState();
    _maybeStartLoad();
  }

  @override
  void didUpdateWidget(covariant RichImageView oldWidget) {
    super.didUpdateWidget(oldWidget);
    final storeChanged =
        !identical(oldWidget.controller, widget.controller) ||
        !identical(
          oldWidget.controller.stateStore,
          widget.controller.stateStore,
        );
    if (oldWidget.resolvedUrl != widget.resolvedUrl || storeChanged) {
      if (storeChanged) {
        _loadedForKey = '';
        _loadedForStore = null;
        _networkBytes = null;
        _loadFailed = false;
        _frozenFirstFrame?.dispose();
        _frozenFirstFrame = null;
      }
      _maybeStartLoad();
    }
  }

  @override
  void dispose() {
    _frozenFirstFrame?.dispose();
    super.dispose();
  }

  void _maybeStartLoad() {
    final vp = widget.controller.viewportPtr;
    if (vp == 0 || !widget.controller.tree.isValid(widget.node)) {
      return;
    }
    final strategy =
        LoadingStrategy.fromValue(widget.node.loadingStrategy(vp)) ??
        LoadingStrategy.unspecified;
    if (strategy == LoadingStrategy.lazy && !_lazyActivated) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) {
          return;
        }
        setState(() => _lazyActivated = true);
        _startFetchIfNeeded();
      });
      return;
    }
    _lazyActivated = true;
    _startFetchIfNeeded();
  }

  void _startFetchIfNeeded() {
    final url = widget.resolvedUrl;
    final isGuest = widget.controller.isMcpAppGuest;
    if (url.isEmpty) {
      return;
    }
    if (url.startsWith(AetherBlobRegistry.urlPrefix)) {
      final store = widget.controller.stateStore;
      if (_loadedForKey == url && identical(_loadedForStore, store)) {
        return;
      }
      _loadedForKey = url;
      _loadedForStore = store;
      _loadFailed = false;
      final blobId = AetherBlobRegistry.extractBlobIdFromUrl(url);
      if (blobId == null || !store.isRouteTrusted || isGuest) {
        if (mounted) {
          setState(() => _loadFailed = true);
        } else {
          _loadFailed = true;
        }
        return;
      }
      final owner = BlobOwner(
        isTrusted: true,
        isMcpGuest: false,
        sessionOrigin:
            widget.controller.actionDispatcher.secureStorageNamespace,
      );
      final handle = AetherBlobRegistry.instance.stat(
        store,
        blobId,
        owner: owner,
      );
      if (handle == null ||
          !AetherBlobRegistry.isSafeImageMime(handle.mimeType)) {
        if (mounted) {
          setState(() => _loadFailed = true);
        } else {
          _loadFailed = true;
        }
        return;
      }
      unawaited(() async {
        final bytes = await AetherBlobRegistry.instance.read(
          store,
          blobId,
          owner: owner,
        );
        if (!mounted ||
            _loadedForKey != url ||
            !identical(_loadedForStore, store)) {
          return;
        }
        if (bytes != null) {
          setState(() {
            _networkBytes = bytes;
            _loadFailed = false;
          });
          _maybeDecodeFrozenFrame(bytes);
        } else {
          setState(() => _loadFailed = true);
        }
      }());
      return;
    }
    if (widget.lookupPredecoded(url) != null ||
        (!isGuest && widget.resolveLocalFile(url) != null)) {
      return;
    }
    final dataBytes = decodeAetherDataImageUri(url);
    if (dataBytes != null) {
      _networkBytes = dataBytes;
      _loadFailed = false;
      _loadedForKey = url;
      _maybeDecodeFrozenFrame(dataBytes);
      return;
    }
    if (!url.startsWith('http://') && !url.startsWith('https://')) {
      return;
    }
    if (_loadedForKey == url) {
      return;
    }
    if (isGuest && !widget.controller.stateStore.mcpAppIsConnectAllowed(url)) {
      _loadedForKey = url;
      if (mounted) {
        setState(() => _loadFailed = true);
      } else {
        _loadFailed = true;
      }
      return;
    }
    _loadedForKey = url;
    _loadFailed = false;

    final vp = widget.controller.viewportPtr;
    final priority = _effectivePriority(vp, widget.node);
    final referrerPolicy =
        ReferrerPolicy.fromValue(widget.node.referrerPolicy(vp)) ??
        ReferrerPolicy.unspecified;
    final crossOrigin =
        CrossOriginMode.fromValue(widget.node.crossOriginMode(vp)) ??
        CrossOriginMode.unspecified;
    final origin = widget.controller.actionDispatcher.currentOrigin;
    final referer = ReferrerPolicies.referrerFor(
      policy: referrerPolicy,
      sourceUrl: origin.isNotEmpty ? origin : widget.controller.currentPath,
      targetUrl: url,
    );
    final includeCredentials =
        !isGuest &&
        ImageFetchPolicy.requestsCredentials(
          mode: crossOrigin,
          targetUrl: url,
          originUrl: origin,
        );

    unawaited(
      ImagePriorityCoordinator.instance.schedule(priority, () async {
        try {
          final client = HttpClient();
          try {
            final req = await client.getUrl(Uri.parse(url));
            if (isGuest) {
              req.followRedirects = false;
            }
            if (referer != null && referer.isNotEmpty) {
              req.headers.set(HttpHeaders.refererHeader, referer);
            }
            if (!includeCredentials) {
              req.cookies.clear();
            }
            final resp = await req.close();
            if (resp.statusCode >= 200 && resp.statusCode < 300) {
              final builder = BytesBuilder(copy: false);
              await for (final chunk in resp) {
                builder.add(chunk);
              }
              final bytes = builder.takeBytes();
              if (mounted && _loadedForKey == url) {
                setState(() {
                  _networkBytes = bytes;
                  _loadFailed = false;
                });
                _maybeDecodeFrozenFrame(bytes);
              }
            } else if (mounted && _loadedForKey == url) {
              setState(() => _loadFailed = true);
            }
          } finally {
            client.close(force: true);
          }
        } on Object {
          if (mounted && _loadedForKey == url) {
            setState(() => _loadFailed = true);
          }
        }
      }),
    );
  }

  void _maybeDecodeFrozenFrame(Uint8List bytes) {
    final vp = widget.controller.viewportPtr;
    if (vp == 0 || !widget.controller.tree.isValid(widget.node)) {
      return;
    }
    final playing =
        !widget.node.hasImagePlaybackPlaying(vp) ||
        widget.node.imagePlaybackPlaying(vp);
    if (playing) {
      return;
    }
    unawaited(() async {
      try {
        final codec = await ui.instantiateImageCodec(bytes);
        final frame = await codec.getNextFrame();
        codec.dispose();
        if (mounted) {
          setState(() {
            _frozenFirstFrame?.dispose();
            _frozenFirstFrame = frame.image;
          });
        } else {
          frame.image.dispose();
        }
      } on Object {
        // Invalid test bytes fall back to error placeholder cleanly.
      }
    }());
  }

  static FetchPriority _effectivePriority(int vp, UpbNode node) {
    if (node.imagePriority(vp)) {
      return FetchPriority.high;
    }
    return FetchPriority.fromValue(node.fetchPriority(vp)) ??
        FetchPriority.unspecified;
  }

  Widget _buildPlaceholderWidget(int vp) {
    if (widget.node.hasImagePlaceholder(vp)) {
      final ph = widget.node.imagePlaceholder(vp);
      final parsedColor = _tryParsePlaceholderColor(ph);
      if (parsedColor != null) {
        return ColoredBox(color: parsedColor);
      }
      final phBytes = decodeAetherDataImageUri(ph);
      if (phBytes != null) {
        return Image.memory(
          phBytes,
          fit: widget.fit,
          excludeFromSemantics: true,
        );
      }
    }
    return widget.fallbackBuilder(widget.resolvedUrl);
  }

  Widget _buildErrorWidget(int vp) {
    if (widget.node.hasImageErrorPlaceholder(vp)) {
      final errPh = widget.node.imageErrorPlaceholder(vp);
      final parsedColor = _tryParsePlaceholderColor(errPh);
      if (parsedColor != null) {
        return ColoredBox(color: parsedColor);
      }
      final errBytes = decodeAetherDataImageUri(errPh);
      if (errBytes != null) {
        return Image.memory(
          errBytes,
          fit: widget.fit,
          excludeFromSemantics: true,
        );
      }
      final local = widget.resolveLocalFile(errPh);
      if (local != null) {
        return Image.file(local, fit: widget.fit, excludeFromSemantics: true);
      }
    }
    return widget.fallbackBuilder(widget.resolvedUrl);
  }

  static Color? _tryParsePlaceholderColor(String raw) {
    final s = raw.trim();
    if (!s.startsWith('#')) {
      return null;
    }
    final hex = s.substring(1);
    if (hex.length == 6) {
      final v = int.tryParse(hex, radix: 16);
      return v != null ? Color(0xFF000000 | v) : null;
    }
    if (hex.length == 8) {
      final v = int.tryParse(hex, radix: 16);
      return v != null ? Color(v) : null;
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final vp = widget.controller.viewportPtr;
    if (vp == 0 || !widget.controller.tree.isValid(widget.node)) {
      return const SizedBox.shrink();
    }
    final url = widget.resolvedUrl;
    if (url.isEmpty) {
      return widget.node.hasImageErrorPlaceholder(vp)
          ? _buildErrorWidget(vp)
          : const SizedBox.shrink();
    }
    if (!_lazyActivated) {
      return _buildPlaceholderWidget(vp);
    }

    final fade =
        widget.node.hasImageFadeTransition(vp) &&
        widget.node.imageFadeTransition(vp);
    final playing =
        !widget.node.hasImagePlaybackPlaying(vp) ||
        widget.node.imagePlaybackPlaying(vp);

    Widget content;
    final isBlobUrl = url.startsWith(AetherBlobRegistry.urlPrefix);
    final predecoded = isBlobUrl ? null : widget.lookupPredecoded(url);
    if (predecoded != null) {
      content = RawImage(
        image: predecoded,
        fit: widget.fit,
        width: double.infinity,
        height: double.infinity,
      );
    } else if (!playing && _frozenFirstFrame != null) {
      content = RawImage(
        image: _frozenFirstFrame,
        fit: widget.fit,
        width: double.infinity,
        height: double.infinity,
      );
    } else if (_loadFailed) {
      content = _buildErrorWidget(vp);
    } else if (_networkBytes != null) {
      content = Image.memory(
        _networkBytes!,
        fit: widget.fit,
        excludeFromSemantics: true,
        errorBuilder: (_, _, _) => _buildErrorWidget(vp),
      );
      if (fade) {
        content = TweenAnimationBuilder<double>(
          tween: Tween<double>(begin: 0.0, end: 1.0),
          duration: const Duration(milliseconds: 200),
          builder: (_, opacity, child) =>
              Opacity(opacity: opacity, child: child),
          child: content,
        );
      }
    } else {
      final localFile = widget.controller.isMcpAppGuest
          ? null
          : widget.resolveLocalFile(url);
      if (localFile != null) {
        content = Image.file(
          localFile,
          fit: widget.fit,
          excludeFromSemantics: true,
          frameBuilder: (_, child, frame, sync) =>
              (sync || frame != null) ? child : _buildPlaceholderWidget(vp),
          errorBuilder: (_, _, _) => _buildErrorWidget(vp),
        );
      } else {
        content = _buildPlaceholderWidget(vp);
      }
    }

    if (widget.tintColor != null) {
      content = ColorFiltered(
        colorFilter: ColorFilter.mode(widget.tintColor!, BlendMode.srcIn),
        child: content,
      );
    }

    final zoomable = widget.node.imageZoomable(vp);
    final fullRes = widget.node.imageFullResUrl(vp);
    final gallery = widget.node.imageGallery(vp);
    if (zoomable || fullRes.isNotEmpty || gallery.isNotEmpty) {
      content = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => _openLightbox(vp, url, fullRes, gallery),
        child: content,
      );
    }
    return content;
  }

  void _openLightbox(int vp, String url, String fullRes, String gallery) {
    final members = gallery.isNotEmpty
        ? collectAetherGalleryMembers(widget.controller.tree, gallery)
        : <GalleryMember>[
            GalleryMember(
              handle: widget.node.handle,
              url: fullRes.isNotEmpty ? fullRes : url,
              alt: widget.node.imageAlt(vp),
            ),
          ];
    if (members.isEmpty) {
      return;
    }
    final initialIdx = math.max(
      0,
      members.indexWhere((m) => m.handle == widget.node.handle),
    );
    final pageController = PageController(initialPage: initialIdx);

    widget.controller.showCustomModalOverlay((context) {
      var activeIndex = initialIdx;
      return StatefulBuilder(
        builder: (context, setModalState) {
          return ColoredBox(
            color: const Color(0xEB020617),
            child: Stack(
              fit: StackFit.expand,
              children: <Widget>[
                PageView.builder(
                  controller: pageController,
                  itemCount: members.length,
                  onPageChanged: (idx) =>
                      setModalState(() => activeIndex = idx),
                  itemBuilder: (context, idx) {
                    final item = members[idx];
                    final pre = widget.lookupPredecoded(item.url);
                    final data = decodeAetherDataImageUri(item.url);
                    final local = widget.resolveLocalFile(item.url);
                    final Widget pageImage;
                    if (pre != null) {
                      pageImage = RawImage(image: pre, fit: BoxFit.contain);
                    } else if (data != null) {
                      pageImage = Image.memory(data, fit: BoxFit.contain);
                    } else if (local != null) {
                      pageImage = Image.file(local, fit: BoxFit.contain);
                    } else {
                      pageImage = widget.fallbackBuilder(item.url);
                    }
                    return InteractiveViewer(
                      minScale: 1.0,
                      maxScale: 4.0,
                      child: Center(child: pageImage),
                    );
                  },
                ),
                Positioned(
                  top: 16,
                  right: 16,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: widget.controller.dismissCustomModalOverlay,
                    child: const DecoratedBox(
                      decoration: BoxDecoration(
                        color: Color(0x990F172A),
                        shape: BoxShape.circle,
                      ),
                      child: Padding(
                        padding: EdgeInsets.all(10),
                        child: Text(
                          '✕',
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w700,
                            color: Color(0xFFFFFFFF),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
                if (members.length > 1 || members[activeIndex].alt.isNotEmpty)
                  Positioned(
                    left: 16,
                    right: 16,
                    bottom: 20,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        if (members[activeIndex].alt.isNotEmpty)
                          Text(
                            members[activeIndex].alt,
                            textAlign: TextAlign.center,
                            style: const TextStyle(
                              fontSize: 13,
                              color: Color(0xFFE2E8F0),
                            ),
                          ),
                        if (members.length > 1) ...<Widget>[
                          const SizedBox(height: 4),
                          Text(
                            '${activeIndex + 1} / ${members.length}',
                            style: const TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.w600,
                              color: Color(0xFF94A3B8),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
              ],
            ),
          );
        },
      );
    });
  }
}
