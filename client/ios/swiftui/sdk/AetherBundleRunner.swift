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

import Foundation
import aether_client_core_shared
import os

/// An installed route's layout bytes and the trust stamped on it by the bundler.
public struct InstalledBundleRoute: Sendable {
  public let routeKey: String
  public let layoutBytes: Data
  public let isTrusted: Bool
  public let allowedRpc: [String]

  public init(_ layout: RouteLayout) {
    self.routeKey = layout.route
    self.layoutBytes = layout.layoutBytes
    self.isTrusted = layout.isTrusted
    self.allowedRpc = layout.allowedRpcs
  }

  public init(routeKey: String, layoutBytes: Data, isTrusted: Bool, allowedRpc: [String]) {
    self.routeKey = routeKey
    self.layoutBytes = layoutBytes
    self.isTrusted = isTrusted
    self.allowedRpc = allowedRpc
  }

  public func trust(route: String) -> RouteTrust {
    RouteTrust(isTrusted: isTrusted, allowedRpc: allowedRpc, currentRoute: route)
  }
}

/// Reusable runtime bootstrap and bundle runner for standalone native Apple host shells.
///
/// Opens an on-disk `StorageProvider` under Application Support (with `isExcludedFromBackup = true`
/// so cache directories are not backed up and callers avoid `":memory:"` footguns), loads the
/// bundled native asset seed, constructs `StateStore` and `AetherHostState`, and binds persistent
/// `storage.*` storage to `storageNamespace` (default `"default"`) before applying routes.
@MainActor
public final class AetherBundleRunner {
  public nonisolated static let defaultStorageNamespace = "default"
  public nonisolated static let defaultInitialRoute = "/index"
  public nonisolated static let defaultStorageDirectoryName = "AetherUX"
  public nonisolated static let defaultDatabaseFileName = "aether_layout_cache.db"
  public nonisolated static let defaultMaxGlobalBytes: Int64 = 52_428_800
  public nonisolated static let defaultBundleCandidates: [(String, String?)] = [
    ("bundle.ios.latest", "_aether/bundles"),
    ("bundle.macos.latest", "_aether/bundles"),
    ("bundle.global.latest", "_aether/bundles"),
    ("latest_ios", "_aether/bundles"),
    ("latest_macos", "_aether/bundles"),
    ("latest", "_aether/bundles"),
    ("latest", nil),
    ("main", nil),
  ]

  public let layoutCache: LayoutCache
  public let stateStore: StateStore
  public let viewportState: AetherHostState
  public let storageNamespace: String

  private let onRegisterNativeViews: @MainActor () -> Void
  private let onRegisterHostFunctions: @MainActor () -> Void
  private let onConfigureTelemetry: @MainActor (AetherBundleRunner) -> Void
  private var hooksRegistered = false

  public init(
    storageNamespace: String = AetherBundleRunner.defaultStorageNamespace,
    layoutCache: LayoutCache = LayoutCache(),
    stateStore: StateStore = StateStore(),
    viewportState: AetherHostState = AetherHostState(),
    onRegisterNativeViews: @escaping @MainActor () -> Void = {},
    onRegisterHostFunctions: @escaping @MainActor () -> Void = {},
    onConfigureTelemetry: @escaping @MainActor (AetherBundleRunner) -> Void = { _ in }
  ) {
    self.storageNamespace = storageNamespace
    self.layoutCache = layoutCache
    self.stateStore = stateStore
    self.viewportState = viewportState
    self.onRegisterNativeViews = onRegisterNativeViews
    self.onRegisterHostFunctions = onRegisterHostFunctions
    self.onConfigureTelemetry = onConfigureTelemetry
    self.stateStore.bindPersistentStorage(
      layoutCache: layoutCache, namespaceId: storageNamespace)
  }

  /// Invokes host registration hooks (native views, host functions, telemetry) at most once.
  public func registerHooks() {
    guard !hooksRegistered else { return }
    hooksRegistered = true
    onRegisterNativeViews()
    onRegisterHostFunctions()
    onConfigureTelemetry(self)
  }

  /// Initializes the default on-disk `LayoutCache` and loads the bundled native asset seed off the
  /// main thread. Safe to call before `loadBundledRoute`.
  @discardableResult
  public func prepareStorage(
    databasePath: String? = nil,
    bundle: Bundle = .main,
    maxGlobalBytes: Int64 = AetherBundleRunner.defaultMaxGlobalBytes
  ) async -> Bool {
    let cache = layoutCache
    let seedURL = Self.resolveNativeSeedURL(in: bundle)
    let initialized = await Task.detached(priority: .userInitiated) {
      let ok = Self.initializeDefaultLayoutCache(
        cache, databasePath: databasePath, maxGlobalBytes: maxGlobalBytes)
      _ = Self.loadBundledNativeSeed(cache, seedURL: seedURL)
      return ok
    }.value
    // Re-bind after opening StorageProvider so any storage.* read during startup clears its
    // cached miss entry in StateStore.
    stateStore.bindPersistentStorage(layoutCache: layoutCache, namespaceId: storageNamespace)
    return initialized
  }

  /// Resolves the installed copy of `route` (preferring `/<locale>/...` or `/<lang>/...` when
  /// `preferredLocale` is set and the bundle ships that prefix) from `layoutCache`.
  public nonisolated static func resolveInstalledRoute(
    _ route: String,
    layoutCache: LayoutCache,
    preferredLocale: String? = savedAppLocale()
  ) -> InstalledBundleRoute? {
    let clean = route.hasPrefix("/") ? route : "/\(route)"
    if !route.contains("://"),
      let tag = preferredLocale?.trimmingCharacters(in: .whitespacesAndNewlines),
      !tag.isEmpty
    {
      let bcp47 = tag.replacingOccurrences(of: "_", with: "-")
      var candidates: [String] = [bcp47]
      let primary =
        tag.split(whereSeparator: { $0 == "-" || $0 == "_" }).first.map(String.init) ?? ""
      if !primary.isEmpty && !candidates.contains(primary) {
        candidates.append(primary)
      }
      for cand in candidates {
        if clean != "/\(cand)" && !clean.hasPrefix("/\(cand)/") {
          let prefixed = clean == "/" ? "/\(cand)" : "/\(cand)\(clean)"
          if let resolved = aetheruxClientResolveRoute(path: prefixed, layoutCache: layoutCache) {
            return InstalledBundleRoute(resolved)
          }
        }
      }
    }
    return aetheruxClientResolveRoute(path: route, layoutCache: layoutCache).map(
      InstalledBundleRoute.init)
  }

  /// Ingests `bundleBytes` (or the first matching shipped bundle resource in `bundle`), optionally
  /// applies bundled policies, and resolves `initialRoute` (preferring any saved locale-prefixed
  /// route) from `layoutCache`.
  public func loadBundledRoute(
    initialRoute: String = AetherBundleRunner.defaultInitialRoute,
    bundle: Bundle = .main,
    bundleBytes: Data? = nil,
    bundleCandidates: [(String, String?)] = AetherBundleRunner.defaultBundleCandidates,
    applyPolicies: Bool = true,
    navigationListener: (any NavigationListener)? = nil,
    clientVersion: String = "0.0.0",
    currentRoute: (@MainActor @Sendable () -> String?)? = nil
  ) async -> InstalledBundleRoute? {
    registerHooks()
    let cache = layoutCache
    let preferredLocale = savedAppLocale()
    let candidateURLs: [URL] = bundleCandidates.compactMap {
      bundle.url(forResource: $0.0, withExtension: "pb", subdirectory: $0.1)
    }
    let result = await Task.detached(priority: .userInitiated) {
      () -> (installed: InstalledBundleRoute?, policyBundle: Data?) in
      let logger = RuntimeEnv.shared.logger
      if let explicit = bundleBytes, !explicit.isEmpty {
        do {
          try aetheruxClientIngestDeltaBundle(deltaProtoBytes: explicit, layoutCache: cache)
        } catch {
          logger.error(
            "Failed to ingest shipped bundle (ensure prepareStorage() or LayoutCache.initialize completed): \(error.localizedDescription, privacy: .public)"
          )
          return (nil, nil)
        }
        let resolved = Self.resolveInstalledRoute(
          initialRoute, layoutCache: cache, preferredLocale: preferredLocale)
        return (resolved, explicit)
      }
      var policyBundle: Data? = nil
      for url in candidateURLs {
        let data: Data
        do {
          data = try Data(contentsOf: url)
        } catch {
          logger.error(
            "Failed reading shipped bundle \(url.lastPathComponent, privacy: .public): \(error.localizedDescription, privacy: .public)"
          )
          continue
        }
        do {
          try aetheruxClientIngestDeltaBundle(deltaProtoBytes: data, layoutCache: cache)
        } catch {
          logger.error(
            "Failed ingesting shipped bundle \(url.lastPathComponent, privacy: .public) (ensure prepareStorage() or LayoutCache.initialize completed): \(error.localizedDescription, privacy: .public)"
          )
          continue
        }
        if policyBundle == nil {
          policyBundle = data
        }
        if let resolved = Self.resolveInstalledRoute(
          initialRoute, layoutCache: cache, preferredLocale: preferredLocale)
        {
          return (resolved, policyBundle)
        }
      }
      return (nil, policyBundle)
    }.value

    if applyPolicies {
      if let policyBundle = result.policyBundle {
        _ = Self.applyBundledPolicies(
          bundleBytes: policyBundle,
          stateStore: stateStore,
          layoutCache: layoutCache,
          viewportState: viewportState,
          navigationListener: navigationListener,
          clientVersion: clientVersion,
          currentRoute: currentRoute ?? { initialRoute }
        )
      } else {
        Self.resetBundledPolicies(
          stateStore: stateStore,
          layoutCache: layoutCache,
          viewportState: viewportState,
          navigationListener: navigationListener,
          clientVersion: clientVersion,
          currentRoute: currentRoute ?? { initialRoute }
        )
      }
    }
    return result.installed
  }

  /// Loads the shipped bundle, resolves `initialRoute` (preferring any saved locale-prefixed
  /// route), and applies the resolved route to `viewportState` and `stateStore`. Returns the
  /// applied route, or `nil` if none was installed or applying failed.
  @discardableResult
  public func start(
    initialRoute: String = AetherBundleRunner.defaultInitialRoute,
    bundle: Bundle = .main,
    bundleBytes: Data? = nil,
    bundleCandidates: [(String, String?)] = AetherBundleRunner.defaultBundleCandidates,
    applyPolicies: Bool = true,
    navigationListener: (any NavigationListener)? = nil,
    clientVersion: String = "0.0.0",
    currentRoute: (@MainActor @Sendable () -> String?)? = nil
  ) async -> InstalledBundleRoute? {
    guard
      let installed = await loadBundledRoute(
        initialRoute: initialRoute,
        bundle: bundle,
        bundleBytes: bundleBytes,
        bundleCandidates: bundleCandidates,
        applyPolicies: applyPolicies,
        navigationListener: navigationListener,
        clientVersion: clientVersion,
        currentRoute: currentRoute
      )
    else { return nil }
    do {
      let trust = installed.trust(route: initialRoute)
      let ns = trust.currentRoute.isEmpty ? "default_static" : trust.currentRoute
      viewportState.setLayoutCache(cache: layoutCache)
      stateStore.setRouteTrusted(trusted: false)
      _ = stateStore.resetRouteState()
      RouteTrustRegistry.shared.register(trust, for: stateStore)
      try applyAetherLayout(
        bytes: installed.layoutBytes, viewportState: viewportState, stateStore: stateStore)
      registerViewportGeneration(vp: viewportState.getRawPointerOrZero())
      LfhCache.shared.syncNativeAssets()
      let script = viewportState.getScriptModule()
      let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
      if !script.isEmpty {
        let modBytes = engine.evaluateScriptModule(
          script: script, namespaceId: ns, isTrusted: trust.isTrusted)
        dispatchScriptExecutionPluginCalls(
          responseBytes: modBytes,
          engine: engine,
          trust: trust,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: ns,
          scheduler: nil)
      }
      let derivBytes = engine.runStateDerivationAndFlushInNamespace(
        viewportState: viewportState, namespaceId: ns)
      dispatchScriptExecutionPluginCalls(
        responseBytes: derivBytes,
        engine: engine,
        trust: trust,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: ns,
        scheduler: nil)
      _ = LifecycleScopes.settle(
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: ns,
        trust: trust,
        scheduler: nil
      )
      let initialChanges = stateStore.pollStateChanges()
      if !initialChanges.isEmpty {
        _ = try? viewportState.applyChangedKeysHandles(keys: initialChanges.map { $0.key })
      }
      return installed
    } catch {
      stateStore.setRouteTrusted(trusted: false)
      RouteTrustRegistry.shared.register(
        .untrusted(route: initialRoute, allowedRpc: []), for: stateStore)
      RuntimeEnv.shared.logger.error(
        "Failed applying shipped layout: \(error.localizedDescription, privacy: .public)")
      return nil
    }
  }

  /// Resolves (and creates) the default on-disk SQLite cache path under Application Support,
  /// marking its directory `isExcludedFromBackup = true`.
  public nonisolated static func defaultStorageDatabasePath(
    fileManager: FileManager = .default,
    baseDirectoryURL: URL? = nil,
    directoryName: String = defaultStorageDirectoryName,
    fileName: String = defaultDatabaseFileName
  ) -> String? {
    let logger = RuntimeEnv.shared.logger
    guard
      let supportDir = baseDirectoryURL
        ?? fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
    else {
      logger.error("Layout cache disabled: no Application Support directory")
      return nil
    }
    var cacheDir = supportDir.appendingPathComponent(directoryName, isDirectory: true)
    do {
      try fileManager.createDirectory(at: cacheDir, withIntermediateDirectories: true)
    } catch {
      logger.error(
        "Layout cache directory setup failed: \(error.localizedDescription, privacy: .public)")
      return nil
    }
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    do {
      try cacheDir.setResourceValues(values)
    } catch {
      logger.warning(
        "Layout cache backup exclusion failed: \(error.localizedDescription, privacy: .public)")
    }
    return cacheDir.appendingPathComponent(fileName).path
  }

  /// Opens the on-disk `StorageProvider` and initializes `cache`. Intended to run off the main
  /// thread.
  @discardableResult
  public nonisolated static func initializeDefaultLayoutCache(
    _ cache: LayoutCache,
    databasePath: String? = nil,
    maxGlobalBytes: Int64 = defaultMaxGlobalBytes
  ) -> Bool {
    let logger = RuntimeEnv.shared.logger
    guard let dbPath = databasePath ?? defaultStorageDatabasePath() else {
      return false
    }
    guard let storageProvider = StorageProvider(databasePath: dbPath) else {
      logger.error("Layout cache disabled: could not open \(dbPath, privacy: .private)")
      return false
    }
    do {
      try cache.initialize(
        storageProvider: storageProvider,
        maxGlobalBytes: maxGlobalBytes,
        maxNamespaceBytes: nil,
        writeMode: nil
      )
      return true
    } catch {
      logger.error(
        "Layout cache initialisation failed: \(error.localizedDescription, privacy: .public)")
      return false
    }
  }

  /// Resolves the bundled native asset seed URL (`aether_seed.pb` or `aether/seed.pb`) in `bundle`.
  public nonisolated static func resolveNativeSeedURL(in bundle: Bundle = .main) -> URL? {
    bundle.url(forResource: "aether_seed", withExtension: "pb")
      ?? bundle.url(forResource: "seed", withExtension: "pb", subdirectory: "aether")
  }

  /// Activates the styles and tokens shipped in `seedURL` (or resolved from `bundle`) plus any
  /// newer server copies persisted over them. Intended to run off the main thread after
  /// `initializeDefaultLayoutCache`.
  @discardableResult
  public nonisolated static func loadBundledNativeSeed(
    _ cache: LayoutCache,
    bundle: Bundle = .main
  ) -> Bool {
    loadBundledNativeSeed(cache, seedURL: resolveNativeSeedURL(in: bundle))
  }

  /// Activates the styles and tokens from an already-resolved `seedURL` plus any newer server
  /// copies persisted over them.
  @discardableResult
  public nonisolated static func loadBundledNativeSeed(
    _ cache: LayoutCache,
    seedURL: URL?
  ) -> Bool {
    let seed = seedURL.flatMap { try? Data(contentsOf: $0) } ?? Data()
    let ok = cache.loadNativeSeed(seedBytes: seed)
    if !ok {
      RuntimeEnv.shared.logger.error("Bundled aether_seed.pb is not a NativeAssetSeed")
    }
    LfhCache.shared.syncNativeAssets()
    return ok
  }

  /// Applies policies stamped into the shipped `bundleBytes` to the SDK runtime singletons.
  @discardableResult
  public static func applyBundledPolicies(
    bundleBytes: Data,
    stateStore: StateStore,
    layoutCache: LayoutCache,
    viewportState: AetherHostState,
    navigationListener: (any NavigationListener)? = nil,
    clientVersion: String = "0.0.0",
    currentRoute: (@MainActor @Sendable () -> String?)? = nil
  ) -> (appPolicy: ClientAppPolicy, basePath: String) {
    let appPolicy = aetheruxClientAppPolicy(bundleBytes: bundleBytes)
    RuntimeEnv.shared.appPolicy = appPolicy
    MediaSessions.shared.policy = MediaAppPolicy.fromBundle(bundleBytes)
    let basePath = aetheruxClientBasePath(bundleBytes: bundleBytes)
    RuntimeEnv.shared.basePath = basePath
    Auth.shared.policy = aetheruxClientAuthPolicy(bundleBytes: bundleBytes)
    Auth.shared.bindStateStore(stateStore, layoutCache: layoutCache)
    OfflineQueue.shared.configure(
      policy: OfflinePolicy.fromBundle(bundleBytes: bundleBytes),
      stateStore: stateStore,
      currentRoute: currentRoute
    )
    Notifications.shared.configure(
      policy: NotificationsPolicy.fromBundle(bundleBytes: bundleBytes),
      stateStore: stateStore,
      layoutCache: layoutCache,
      viewportState: viewportState,
      navigationListener: navigationListener,
      appVersion: clientVersion
    )
    return (appPolicy, basePath)
  }

  /// Resets all runtime policy singletons to closed defaults when no shipped bundle was ingested.
  public static func resetBundledPolicies(
    stateStore: StateStore,
    layoutCache: LayoutCache,
    viewportState: AetherHostState,
    navigationListener: (any NavigationListener)? = nil,
    clientVersion: String = "0.0.0",
    currentRoute: (@MainActor @Sendable () -> String?)? = nil
  ) {
    RuntimeEnv.shared.appPolicy = ClientAppPolicy(
      devHost: false, externalAllow: [], perOriginTrust: false)
    MediaSessions.shared.policy = .closed
    RuntimeEnv.shared.basePath = ""
    Auth.shared.policy = ClientAuthPolicy(enabled: false, mode: .none, origins: [])
    Auth.shared.bindStateStore(stateStore, layoutCache: layoutCache)
    OfflineQueue.shared.configure(
      policy: .closed,
      stateStore: stateStore,
      currentRoute: currentRoute
    )
    Notifications.shared.configure(
      policy: .closed,
      stateStore: stateStore,
      layoutCache: layoutCache,
      viewportState: viewportState,
      navigationListener: navigationListener,
      appVersion: clientVersion
    )
  }
}
