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

package com.google.aetherux.render

import android.content.Context
import com.google.aetherux.adapter.NavigationListener
import java.lang.ref.WeakReference
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Reusable runtime bootstrap and bundle runner for standalone native Android host shells.
 *
 * Initializes an on-disk [LayoutCache], loads the bundled native asset seed, constructs
 * [AetherHostState] and [StateStore], and binds persistent `storage.*` storage to
 * [storageNamespace] (default `"default"`) before ingesting a shipped bundle and resolving
 * routes so `useStorage` values survive app restarts without every shell duplicating bootstrap
 * wiring.
 */
class AetherBundleRunner(
  context: Context,
  val storageNamespace: String = DEFAULT_STORAGE_NAMESPACE,
  val seedAssetPath: String = LayoutCache.BUNDLED_SEED_ASSET,
  val bundleAssetCandidates: List<String> = DEFAULT_BUNDLE_ASSET_CANDIDATES,
  val maxGlobalBytes: Long? = null,
  val maxNamespaceBytes: Long? = null,
  val onRegisterNativeViews: () -> Unit = {},
  val onRegisterHostFunctions: (Context) -> Unit = {},
  val onConfigureTelemetry: (AetherBundleRunner) -> Unit = {},
  layoutCacheFactory: ((Context, String, Long?, Long?) -> LayoutCache)? = null,
) : AutoCloseable {

  private val appContext: Context = context.applicationContext ?: context
  private val contextRef: WeakReference<Context> = WeakReference(context)

  /** Viewport state owning the active rendered node tree. */
  val viewportState: AetherHostState = AetherHostState()

  /** Reactive state store bound to [layoutCache] for persistent `storage.*` keys. */
  val stateStore: StateStore = StateStore()

  /** On-disk layout and persistent storage cache. */
  val layoutCache: LayoutCache

  private val hooksRegistered = AtomicBoolean(false)
  private val closed = AtomicBoolean(false)

  /** Policies extracted from a shipped bundle and applied to the runtime singletons. */
  data class BundledPolicies(
    val appPolicy: AppPolicy,
    val notificationsPolicy: NotificationsPolicy,
    val basePath: String,
  )

  init {
    viewportState.setStateStore(stateStore)
    layoutCache =
      layoutCacheFactory?.invoke(appContext, seedAssetPath, maxGlobalBytes, maxNamespaceBytes)
        ?: createDefaultLayoutCache(appContext, seedAssetPath, maxGlobalBytes, maxNamespaceBytes)
    stateStore.bindPersistentStorage(layoutCache, storageNamespace)
  }

  /** Invokes host registration hooks (native views, host functions, telemetry) at most once. */
  fun registerHooks() {
    if (!hooksRegistered.compareAndSet(false, true)) return
    onRegisterNativeViews()
    onRegisterHostFunctions(appContext)
    onConfigureTelemetry(this)
  }

  /**
   * Ingests [bundleBytes] (or the first non-empty asset in [bundleAssetCandidates]), applies the
   * bundle's stamped policies when [applyPolicies] is true, and resolves [initialRoute] from
   * [layoutCache].
   */
  fun loadBundle(
    initialRoute: String = DEFAULT_INITIAL_ROUTE,
    bundleBytes: ByteArray? = null,
    applyPolicies: Boolean = true,
    navigationListener: NavigationListener? = null,
    clientVersion: String = "0.0.0",
    currentRoute: () -> String = { initialRoute },
  ): ResolvedRoute? {
    registerHooks()
    val policyContext = contextRef.get() ?: appContext
    val payload = bundleBytes?.takeIf { it.isNotEmpty() } ?: readFirstBundledAsset()
    if (payload != null) {
      aetheruxClientIngestDeltaBundle(payload, layoutCache)
      if (applyPolicies) {
        applyBundledPolicies(
          context = policyContext,
          bundleBytes = payload,
          stateStore = stateStore,
          layoutCache = layoutCache,
          viewportState = viewportState,
          navigationListener = navigationListener,
          clientVersion = clientVersion,
          currentRoute = currentRoute,
        )
      }
    } else if (applyPolicies) {
      RouteResolver.appPolicy = AppPolicy.CLOSED
      MediaSessions.policy = MediaAppPolicy.CLOSED
      Auth.policy = AuthPolicy.CLOSED
      Auth.bindStateStore(stateStore, layoutCache)
      Notifications.configure(
        context = policyContext,
        policy = NotificationsPolicy.CLOSED,
        stateStore = stateStore,
        layoutCache = layoutCache,
        viewportState = viewportState,
        navigationListener = navigationListener,
        appVersion = clientVersion,
      )
      OfflineQueue.configure(
        context = appContext,
        policy = OfflinePolicy.CLOSED,
        stateStore = stateStore,
        currentRoute = currentRoute,
      )
    }
    val localized =
      if (RouteResolver.hasLocaleOverride) {
        RouteResolver.resolveLocalPrefixedForAppLocale(initialRoute, layoutCache)
      } else {
        null
      }
    return localized ?: RouteResolver.resolveLocal(initialRoute, layoutCache)
  }

  /**
   * Loads the shipped bundle, resolves [initialRoute], and applies the resolved route to
   * [viewportState] and [stateStore]. Returns the applied route, or null if none was installed.
   */
  fun start(
    initialRoute: String = DEFAULT_INITIAL_ROUTE,
    bundleBytes: ByteArray? = null,
    applyPolicies: Boolean = true,
    navigationListener: NavigationListener? = null,
    clientVersion: String = "0.0.0",
    currentRoute: () -> String = { initialRoute },
  ): ResolvedRoute? {
    val resolved =
      loadBundle(
        initialRoute = initialRoute,
        bundleBytes = bundleBytes,
        applyPolicies = applyPolicies,
        navigationListener = navigationListener,
        clientVersion = clientVersion,
        currentRoute = currentRoute,
      ) ?: return null
    applyResolvedRoute(resolved, viewportState, stateStore, layoutCache)
    return resolved
  }

  private fun readFirstBundledAsset(): ByteArray? {
    for (assetPath in bundleAssetCandidates) {
      val bytes =
        try {
          appContext.assets.open(assetPath).use { it.readBytes() }
        } catch (_: Exception) {
          null
        }
      if (bytes != null && bytes.isNotEmpty()) return bytes
    }
    return null
  }

  override fun close() {
    if (!closed.compareAndSet(false, true)) return
    viewportState.close()
    stateStore.close()
    layoutCache.close()
  }

  companion object {
    const val DEFAULT_STORAGE_NAMESPACE = "default"
    const val DEFAULT_INITIAL_ROUTE = "/index"
    val DEFAULT_BUNDLE_ASSET_CANDIDATES: List<String> =
      listOf(
        "_aether/bundles/bundle.android.latest.pb",
        "_aether/bundles/bundle.global.latest.pb",
        "_aether/bundles/latest.pb",
      )

    /**
     * Opens the default on-disk [LayoutCache] for [context] and loads the bundled native asset
     * seed (plus any newer server copies persisted over it).
     */
    @JvmStatic
    @JvmOverloads
    fun createDefaultLayoutCache(
      context: Context,
      seedAssetPath: String = LayoutCache.BUNDLED_SEED_ASSET,
      maxGlobalBytes: Long? = null,
      maxNamespaceBytes: Long? = null,
    ): LayoutCache {
      val appContext = context.applicationContext ?: context
      return LayoutCache().apply {
        initialize(appContext, maxGlobalBytes, maxNamespaceBytes)
        loadBundledNativeSeed(appContext, seedAssetPath)
      }
    }

    /** Applies policies stamped into the shipped [bundleBytes] to the SDK runtime singletons. */
    @JvmStatic
    @JvmOverloads
    fun applyBundledPolicies(
      context: Context,
      bundleBytes: ByteArray,
      stateStore: StateStore,
      layoutCache: LayoutCache,
      viewportState: AetherHostState,
      navigationListener: NavigationListener? = null,
      clientVersion: String = "0.0.0",
      currentRoute: () -> String = { DEFAULT_INITIAL_ROUTE },
    ): BundledPolicies {
      val appContext = context.applicationContext ?: context
      val appPolicy = AppPolicy.fromBundle(bundleBytes)
      RouteResolver.appPolicy = appPolicy
      MediaSessions.policy = MediaAppPolicy.fromBundle(bundleBytes)
      Auth.policy = AuthPolicy.fromBundle(bundleBytes)
      Auth.bindStateStore(stateStore, layoutCache)
      val notificationsPolicy = NotificationsPolicy.fromBundle(bundleBytes)
      Notifications.configure(
        context = context,
        policy = notificationsPolicy,
        stateStore = stateStore,
        layoutCache = layoutCache,
        viewportState = viewportState,
        navigationListener = navigationListener,
        appVersion = clientVersion,
      )
      val basePath = LayoutCache.basePathOf(bundleBytes)
      RuntimeEnv.basePath = basePath
      OfflineQueue.configure(
        context = appContext,
        policy = OfflinePolicy.fromBundle(bundleBytes),
        stateStore = stateStore,
        currentRoute = currentRoute,
      )
      return BundledPolicies(
        appPolicy = appPolicy,
        notificationsPolicy = notificationsPolicy,
        basePath = basePath,
      )
    }
  }
}
