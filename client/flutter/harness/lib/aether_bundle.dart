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

import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'camera/system_camera.dart';
import 'host/app_host_functions.dart';
import 'native/native_views_registry.dart';

/// The native platform whose seed and design tokens this app uses: the OS it
/// runs on (`ios`, `macos`, otherwise `android`), as the core's
/// `token_platform` picks for Flutter.
String _hostTokenPlatform() {
  switch (defaultTargetPlatform) {
    case TargetPlatform.iOS:
      return 'ios';
    case TargetPlatform.macOS:
      return 'macos';
    default:
      return 'android';
  }
}

/// Staged network configuration from `assets/aether_network_config.json`.
final class NetworkConfig {
  /// Creates an immutable network configuration.
  const NetworkConfig({
    this.host = '127.0.0.1',
    this.port = 8080,
    this.subscribePath = '/_aether/api/v1/subscribe',
    this.defaultRoute = '/index',
    this.clientVersion = '1',
    this.mode = 'production',
  });

  /// Parses `aether_network_config.json` JSON object.
  factory NetworkConfig.fromJson(Map<String, Object?> json) {
    final rawPort = json['port'];
    return NetworkConfig(
      host: (json['host'] as String?) ?? '127.0.0.1',
      port: rawPort is num ? rawPort.toInt() : 8080,
      subscribePath:
          (json['subscribe_path'] as String?) ?? '/_aether/api/v1/subscribe',
      defaultRoute: (json['default_route'] as String?) ?? '/index',
      clientVersion: '${json['client_version'] ?? '1'}',
      mode: (json['mode'] as String?) ?? 'production',
    );
  }

  /// Dev or production Aether server host.
  final String host;

  /// Dev or production Aether server port.
  final int port;

  /// SSE subscription path for server-driven updates.
  final String subscribePath;

  /// Default entrypoint route path (for example `'/index'`).
  final String defaultRoute;

  /// Reconciled `client_versions.json` stamp for platform `flutter`.
  final String clientVersion;

  /// Route resolution mode (`'dev'` or `'production'`).
  final String mode;

  /// Base HTTP origin URL (`http://<host>:<port>`).
  Uri get baseUri => Uri(scheme: 'http', host: host, port: port);
}

/// Staged native-view stamp from `assets/aether_native_views.json`.
final class NativeViewsStamp {
  /// Creates an immutable native-views stamp.
  const NativeViewsStamp({
    this.clientVersion = '1',
    this.contract = 2,
    this.packages = const <String, String>{},
    this.untrustedBlocked = const <String>[],
  });

  /// Parses `aether_native_views.json` JSON object.
  factory NativeViewsStamp.fromJson(Map<String, Object?> json) {
    final rawPkgs = json['packages'];
    final pkgs = <String, String>{};
    if (rawPkgs is Map) {
      for (final entry in rawPkgs.entries) {
        pkgs['${entry.key}'] = '${entry.value}';
      }
    }
    final rawBlocked = json['untrusted_blocked'];
    final blocked = <String>[
      if (rawBlocked is List)
        for (final item in rawBlocked) '$item',
    ];
    final rawContract = json['contract'];
    return NativeViewsStamp(
      clientVersion: '${json['client_version'] ?? '1'}',
      contract: rawContract is num ? rawContract.toInt() : 2,
      packages: pkgs,
      untrustedBlocked: blocked,
    );
  }

  /// Reconciled `client_version` string.
  final String clientVersion;

  /// Native view contract major version.
  final int contract;

  /// Linked Flutter native view packages (`name -> semver`).
  final Map<String, String> packages;

  /// Component names blocked on untrusted routes.
  final List<String> untrustedBlocked;
}

/// Loader and initializer for a staged `<app>/flutter/` client bundle.
final class AppBundle {
  const AppBundle._();

  /// Dart package name declared in the staged `pubspec.yaml`.
  static const String packageName = 'aether_app_bundle';

  static Future<String?> _tryLoadString(
    AssetBundle bundle,
    String assetKey,
  ) async {
    for (final candidate in <String>[
      'packages/$packageName/$assetKey',
      assetKey,
    ]) {
      try {
        return await bundle.loadString(candidate);
      } on FlutterError {
        // Try next candidate path.
      } on Object {
        // Ignore missing optional assets.
      }
    }
    return null;
  }

  static Future<Uint8List?> _tryLoadBytes(
    AssetBundle bundle,
    String assetKey,
  ) async {
    for (final candidate in <String>[
      'packages/$packageName/$assetKey',
      assetKey,
    ]) {
      try {
        final data = await bundle.load(candidate);
        return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
      } on FlutterError {
        // Try next candidate path.
      } on Object {
        // Ignore missing optional assets.
      }
    }
    return null;
  }

  /// Reads the staged `aether_network_config.json` from [assetBundle].
  static Future<NetworkConfig> loadNetworkConfig({
    AssetBundle? assetBundle,
  }) async {
    final bundle = assetBundle ?? rootBundle;
    final raw = await _tryLoadString(
      bundle,
      'assets/aether_network_config.json',
    );
    if (raw == null || raw.trim().isEmpty) {
      return const NetworkConfig();
    }
    final decoded = jsonDecode(raw);
    if (decoded is Map<String, Object?>) {
      return NetworkConfig.fromJson(decoded);
    }
    return const NetworkConfig();
  }

  /// Reads the staged `aether_native_views.json` stamp from [assetBundle].
  static Future<NativeViewsStamp> loadNativeViewsStamp({
    AssetBundle? assetBundle,
  }) async {
    final bundle = assetBundle ?? rootBundle;
    final raw = await _tryLoadString(bundle, 'assets/aether_native_views.json');
    if (raw == null || raw.trim().isEmpty) {
      return const NativeViewsStamp();
    }
    final decoded = jsonDecode(raw);
    if (decoded is Map<String, Object?>) {
      return NativeViewsStamp.fromJson(decoded);
    }
    return const NativeViewsStamp();
  }

  /// Creates and hydrates an [RuntimeController] with all linked Flutter
  /// native views, host functions, native style/token seed, and precompiled
  /// static routes staged in [assetBundle].
  static Future<RuntimeController> createController({
    AssetBundle? assetBundle,
    StateStore? stateStore,
    NativeViewRegistry? nativeViewRegistry,
    TransportDelegate? transportDelegate,
    UntrustedNavigationHandler? untrustedNavigationHandler,
    String? initialRoute,
    bool isTrustedRoute = true,
  }) async {
    final bundle = assetBundle ?? rootBundle;
    final registry = nativeViewRegistry ?? NativeViewRegistry();
    registerAllNativeViews(registry);

    final controller = RuntimeController(
      stateStore: stateStore,
      nativeViewRegistry: registry,
      transportDelegate: transportDelegate,
      untrustedNavigationHandler: untrustedNavigationHandler,
      isTrustedRoute: isTrustedRoute,
    );
    try {
      registerAllNativeViewHostFunctions(controller);
      AppHostFunctions.registerAll(controller);

      final netConfig = await loadNetworkConfig(assetBundle: bundle);

      // Flutter has no seed or tokens of its own: those of the OS it runs on.
      final os = _hostTokenPlatform();
      final seedBytes =
          await _tryLoadBytes(bundle, 'assets/aether/seed.$os.pb') ??
          await _tryLoadBytes(bundle, 'assets/aether/seed.pb');
      if (seedBytes != null && seedBytes.isNotEmpty) {
        controller.loadSeedBytes(seedBytes);
      } else {
        final stylesBytes = await _tryLoadBytes(
          bundle,
          'assets/_aether/styles/styles.latest.pb',
        );
        if (stylesBytes != null && stylesBytes.isNotEmpty) {
          controller.loadStyleTableBytes(stylesBytes);
        }
        final tokensBytes = await _tryLoadBytes(
          bundle,
          'assets/_aether/styles/tokens.$os.latest.pb',
        );
        if (tokensBytes != null && tokensBytes.isNotEmpty) {
          controller.loadTokensBytes(tokensBytes);
        }
        final iconsBytes = await _tryLoadBytes(
          bundle,
          'assets/_aether/bundles/aether_icons.pb',
        );
        if (iconsBytes != null && iconsBytes.isNotEmpty) {
          controller.loadIconBundleBytes(iconsBytes);
        }
      }

      final loadedRoutes = <String, Uint8List>{};
      final manifestRaw = await _tryLoadString(
        bundle,
        'assets/routes_manifest.json',
      );
      if (manifestRaw != null && manifestRaw.trim().isNotEmpty) {
        final decoded = jsonDecode(manifestRaw);
        if (decoded is Map<String, Object?>) {
          final routesMap = decoded['routes'];
          if (routesMap is Map) {
            for (final entry in routesMap.entries) {
              final routePath = _normalizeRoute('${entry.key}');
              final assetPath = '${entry.value}';
              final pb = await _tryLoadBytes(bundle, assetPath);
              if (pb != null && pb.isNotEmpty) {
                loadedRoutes[routePath] = pb;
                controller.registerStaticRoute(routePath, pb);
                if (routePath == '/index') {
                  loadedRoutes['/'] = pb;
                  controller.registerStaticRoute('/', pb);
                }
              }
            }
          }
        }
      }

      final wantedRoute = _normalizeRoute(
        (initialRoute != null && initialRoute.trim().isNotEmpty)
            ? initialRoute
            : netConfig.defaultRoute,
      );

      final initialBytes =
          loadedRoutes[wantedRoute] ??
          loadedRoutes['/index'] ??
          loadedRoutes['/main'] ??
          (loadedRoutes.isNotEmpty ? loadedRoutes.values.first : null) ??
          await _tryLoadBytes(bundle, 'assets/main.pb');

      if (initialBytes != null && initialBytes.isNotEmpty) {
        controller.loadLayoutBytes(
          initialBytes,
          routePath: wantedRoute,
          isTrusted: isTrustedRoute,
        );
      }
      return controller;
    } on Object {
      controller.dispose();
      rethrow;
    }
  }

  static String _normalizeRoute(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty || trimmed == '/') {
      return '/index';
    }
    return trimmed.startsWith('/') ? trimmed : '/$trimmed';
  }
}

/// Embeddable Flutter widget mounting a staged Aether screen for greenfield or
/// brownfield Flutter applications.
final class AppScreen extends StatefulWidget {
  /// Creates an embeddable Aether screen widget.
  const AppScreen({
    this.route,
    this.controller,
    this.stateStore,
    this.assetBundle,
    this.transportDelegate,
    this.enableDevReload,
    this.loadingBuilder,
    this.errorBuilder,
    super.key,
  });

  /// Initial route path (defaults to `aether_network_config.json`'s `default_route`).
  final String? route;

  /// Optional caller-owned [RuntimeController]. When omitted, this widget
  /// creates and disposes its own controller via [AppBundle.createController].
  final RuntimeController? controller;

  /// Optional shared [StateStore] for brownfield host state binding.
  final StateStore? stateStore;

  /// Optional custom [AssetBundle] (used in tests or custom asset loaders).
  final AssetBundle? assetBundle;

  /// Optional transport delegate for live server actions and resource fetches.
  final TransportDelegate? transportDelegate;

  /// Whether to connect an [NetworkClient] SSE hot-reload subscriber when
  /// `aether_network_config.json` has `mode: "dev"` (defaults to `true` in dev
  /// mode when [transportDelegate] is omitted).
  final bool? enableDevReload;

  /// Optional placeholder builder while bundled assets load asynchronously.
  final WidgetBuilder? loadingBuilder;

  /// Optional error builder if asset loading or layout parsing fails.
  final Widget Function(BuildContext context, Object error)? errorBuilder;

  @override
  State<AppScreen> createState() => _AppScreenState();
}

final class _AppScreenState extends State<AppScreen> {
  RuntimeController? _ownedController;
  NetworkClient? _ownedClient;
  Object? _loadError;
  bool _loading = false;

  @override
  void initState() {
    super.initState();
    if (widget.controller == null) {
      unawaited(_initOwnedController());
    }
  }

  @override
  void didUpdateWidget(covariant AppScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.controller != null && _ownedController != null) {
      _ownedClient?.dispose();
      _ownedClient = null;
      _ownedController?.dispose();
      _ownedController = null;
      _loading = false;
      _loadError = null;
    } else if (widget.controller == null &&
        (oldWidget.controller != null || oldWidget.route != widget.route)) {
      _ownedClient?.dispose();
      _ownedClient = null;
      _ownedController?.dispose();
      _ownedController = null;
      unawaited(_initOwnedController());
    }
  }

  Future<void> _initOwnedController() async {
    setState(() {
      _loading = true;
      _loadError = null;
    });
    try {
      final netConfig = await AppBundle.loadNetworkConfig(
        assetBundle: widget.assetBundle,
      );
      final created = await AppBundle.createController(
        assetBundle: widget.assetBundle,
        stateStore: widget.stateStore,
        transportDelegate: widget.transportDelegate,
        initialRoute: widget.route,
      );
      if (!mounted) {
        created.dispose();
        return;
      }
      final shouldConnectDev =
          widget.enableDevReload ??
          (netConfig.mode == 'dev' && widget.transportDelegate == null);
      if (shouldConnectDev && widget.transportDelegate == null) {
        final client = NetworkClient(
          baseUri: netConfig.baseUri,
          stateStore: created.stateStore,
          clientVersion: netConfig.clientVersion,
        );
        created.attachClient(client);
        unawaited(
          client.connectDevReload(
            route: created.currentPath,
            subscribePath: netConfig.subscribePath,
          ),
        );
        _ownedClient = client;
      }
      setState(() {
        _ownedController = created;
        _loading = false;
      });
    } on Object catch (err) {
      if (!mounted) {
        return;
      }
      setState(() {
        _loadError = err;
        _loading = false;
      });
    }
  }

  @override
  void dispose() {
    _ownedClient?.dispose();
    _ownedClient = null;
    _ownedController?.dispose();
    _ownedController = null;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final activeController = widget.controller ?? _ownedController;
    if (_loadError != null) {
      final errBuilder = widget.errorBuilder;
      if (errBuilder != null) {
        return errBuilder(context, _loadError!);
      }
      return Center(
        child: Text(
          'Failed to load Aether bundle: $_loadError',
          textDirection: TextDirection.ltr,
        ),
      );
    }
    if (activeController == null || _loading) {
      final loader = widget.loadingBuilder;
      if (loader != null) {
        return loader(context);
      }
      return const SizedBox.shrink();
    }
    // Idempotent; keeps a host-installed camera handler or viewfinder.
    installSystemCamera(activeController);
    return wrapWithSystemCamera(AetherHost(controller: activeController));
  }
}
