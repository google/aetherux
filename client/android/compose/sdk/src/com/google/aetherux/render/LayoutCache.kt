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

@file:Suppress("PackageName")

package com.google.aetherux.render

import androidx.annotation.Keep

/**
 * High-performance, JNA-free JNI wrapper for the native Rust LayoutCache. Implements
 * [AutoCloseable] for explicit, deterministic native lifetime management.
 *
 * The `Long` this class holds is a generation-tagged handle into a native side table, not a heap
 * address; a handle from a closed cache resolves to nothing rather than to freed memory.
 */
@androidx.compose.runtime.Stable
class LayoutCache : AutoCloseable {
  private var nativeHandle: Long
  private var storageProvider: StorageProvider? = null

  init {
    val handle = nativeCreate()
    if (handle == 0L) throw OutOfMemoryError("Failed to allocate native LayoutCache")
    nativeHandle = handle
  }

  /** Retrieves the native handle. */
  fun getRawHandle(): Long {
    val handle = nativeHandle
    if (handle == 0L) throw IllegalStateException("LayoutCache has been closed!")
    return handle
  }

  /** Natively initializes the platform-native SQLite storage provider. */
  fun initialize(
    context: android.content.Context,
    maxGlobalBytes: Long? = null,
    maxNamespaceBytes: Long? = null,
  ) {
    val handle = getRawHandle()
    try {
      // Coerce to applicationContext so the native JNI GlobalRef never pins an Activity.
      val appContext = context.applicationContext ?: context
      storageProvider?.close()
      val provider = StorageProvider(appContext)
      storageProvider = provider
      nativeInitialize(
        handle,
        provider,
        maxGlobalBytes ?: 0L,
        maxNamespaceBytes ?: 0L,
        maxGlobalBytes != null,
        maxNamespaceBytes != null,
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Resolves a cached asset path for a given asset ID/name. */
  fun resolveAsset(assetName: String): String? {
    val handle = getRawHandle()
    try {
      return nativeResolveAsset(handle, assetName)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Retrieves cached layout bytes for [routePath] if present in the cache. */
  fun getLayout(routePath: String): ByteArray? {
    val clean = routePath.substringBefore("?").substringBefore("#").trim('/').ifEmpty { "index" }
    for (candidate in listOf(routePath, clean, "$clean.pb", "/$clean")) {
      val resolved = resolveAsset(candidate) ?: continue
      val file = java.io.File(resolved)
      if (file.isFile && file.canRead()) {
        return runCatching { file.readBytes() }.getOrNull()
      }
    }
    return null
  }

  /** Natively registers a local asset mapping. */
  fun registerAsset(assetId: String, localPath: String, hash: String) {
    val handle = getRawHandle()
    try {
      nativeRegisterAsset(handle, assetId, localPath, hash)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * The installed copy of the route [path] names (from the app's bundle), with the trust the
   * bundler gave it from `sandbox.trusted_routes`, or null when there is none.
   */
  fun resolveRoute(path: String): ResolvedRoute? {
    val handle = getRawHandle()
    try {
      val meta = nativeResolveRouteMeta(handle, path) ?: return null
      if (meta.size < 3) return null
      val lfh = meta[1] ?: return null
      // The record vouches for `lfh` only, and the bytes are read by that hash (fingerprint
      // checked), so the trust always describes these bytes.
      val bytes = nativeLoadLayoutByHash(handle, lfh) ?: return null
      return ResolvedRoute(
        path = path,
        routeKey = meta[0].orEmpty(),
        layoutBytes = bytes,
        isTrusted = meta[2] == "1",
        allowedRpc = meta.drop(3).filterNotNull(),
        source = ResolvedRoute.Source.LOCAL,
      )
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Makes a fetched route or lazy-view [response] whole against the layouts this client holds by
   * LFH: a response carrying its layout is returned as it is (and the layout kept, so a later
   * answer may omit it); a response carrying only the route's state gets the held layout spliced
   * in. Null when the response omits a layout this client does not hold: fetch again without
   * advertising any LFH.
   */
  fun completeLayoutResponse(response: ByteArray): ByteArray? {
    val handle = getRawHandle()
    try {
      return nativeCompleteLayoutResponse(handle, response)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /** Natively commits a template registry promotion. */
  fun commitRegistryPromotion(registryHash: String) {
    val handle = getRawHandle()
    try {
      nativeCommitRegistryPromotion(handle, registryHash)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Clears a non-reserved user storage namespace (such as `"origin:<origin>"` when a developer host
   * resets its remembered sessions).
   */
  fun clearNamespace(namespaceId: String) {
    val handle = getRawHandle()
    try {
      nativeClearNamespace(handle, namespaceId)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Loads the app's bundled `NativeAssetSeed` (the styles and platform tokens shipped at install
   * time) and restores any newer copies the server delivered earlier. Call once after [initialize]
   * and before the first request, so that request reports real hashes.
   */
  fun loadNativeSeed(seed: ByteArray): Boolean {
    val handle = getRawHandle()
    try {
      return nativeLoadNativeSeed(handle, seed)
    } finally {
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * [loadNativeSeed] with the seed the build staged at [assetPath] in the APK's assets. An app
   * without one still restores persisted server copies.
   */
  fun loadBundledNativeSeed(
    context: android.content.Context,
    assetPath: String = BUNDLED_SEED_ASSET,
  ): Boolean {
    val seed =
      try {
        context.assets.open(assetPath).use { it.readBytes() }
      } catch (_: java.io.IOException) {
        ByteArray(0)
      }
    return loadNativeSeed(seed)
  }

  override fun close() {
    synchronized(this) {
      storageProvider?.close()
      storageProvider = null
      if (nativeHandle != 0L) {
        nativeDestroy(nativeHandle)
        nativeHandle = 0L
      }
    }
  }

  // No finalizer. Finalizers are deprecated for removal, cost every instance
  // a trip through the finalizer queue whether or not they are needed, cannot
  // be cancelled once close() has already run, and stall WeakReference reads
  // long enough to drop frames. A native peer's lifetime is managed by
  // close(), not by the garbage collector.

  companion object {
    init {
      JniSafe.ensureClassRegistered(
        "com/google/aetherux/render/LayoutCache",
        LayoutCache::class.java,
      )
    }

    // Plain native: allocates the cache and claims a table slot.
    @JvmStatic @Keep private external fun nativeCreate(): Long

    // Plain native: dropping the cache releases the storage provider's
    // GlobalRef, and DeleteGlobalRef is a JNI call.
    @JvmStatic @Keep private external fun nativeDestroy(handle: Long)

    // Plain native: creates a GlobalRef and looks up four jmethodIDs.
    @JvmStatic
    @Keep
    private external fun nativeInitialize(
      handle: Long,
      provider: Any,
      maxGlobalBytes: Long,
      maxNamespaceBytes: Long,
      hasGlobalLimit: Boolean,
      hasNamespaceLimit: Boolean,
    )

    // Plain native: takes the cache's storage_provider mutex and then calls
    // the provider's get_item while still holding it. On Android that
    // provider is JniStorageProvider, so this is a JNI upcall into Kotlin
    // and a disk read, not the map lookup the old comment claimed.
    @JvmStatic
    @Keep
    private external fun nativeResolveAsset(handle: Long, assetName: String): String?

    // Plain native: same shape as nativeResolveAsset in the other
    // direction. It holds the storage_provider mutex across the provider's
    // set_item, which on Android is a JNI upcall into Kotlin that writes
    // through to disk.
    @JvmStatic
    @Keep
    external fun nativeRegisterAsset(handle: Long, assetId: String, localPath: String, hash: String)

    // Plain native: promotion rewrites the registry and touches storage.
    @JvmStatic @Keep external fun nativeCommitRegistryPromotion(handle: Long, registryHash: String)

    // Plain native: wipes one non-reserved storage namespace in memory and SQLite.
    @JvmStatic @Keep private external fun nativeClearNamespace(handle: Long, namespaceId: String)

    // Plain native: reads the route manifest and its trust record from storage.
    // `[route, lfh, "1"|"0", allowedRpc...]`, or null.
    @JvmStatic
    @Keep
    private external fun nativeResolveRouteMeta(handle: Long, path: String): Array<String?>?

    // Plain native: reads storage and checks the fingerprint.
    @JvmStatic
    @Keep
    private external fun nativeLoadLayoutByHash(handle: Long, lfh: String): ByteArray?

    // Plain native: parses a response of unbounded size and reads or writes storage.
    @JvmStatic
    @Keep
    private external fun nativeCompleteLayoutResponse(handle: Long, response: ByteArray): ByteArray?

    // Plain native: parses a bundle of unbounded size.
    // `["1"|"0" dev_host, "1"|"0" per_origin_trust, "1"|"0" allow_loopback_http, allow...]`.
    @JvmStatic @Keep private external fun nativeAppPolicy(bundle: ByteArray): Array<String?>?

    // Plain native: parses a bundle of unbounded size.
    // `["1"|"0" enabled, mode (EndpointAuth number), origin...]`.
    @JvmStatic @Keep private external fun nativeAuthPolicy(bundle: ByteArray): Array<String?>?

    // Plain native: parses a bundle of unbounded size.
    // `["1"|"0" background_audio, "1"|"0" pip, cast_receiver_app_id, route...]`.
    @JvmStatic @Keep private external fun nativeMediaPolicy(bundle: ByteArray): Array<String?>?

    /** See [MediaAppPolicy.fromBundle]. */
    @JvmStatic
    internal fun mediaPolicyOf(bundle: ByteArray): Array<String?>? = nativeMediaPolicy(bundle)

    // Plain native: parses a bundle of unbounded size.
    // `["1"|"0" enabled, register_endpoint, unregister_endpoint, foreground, android_transport,
    // web_vapid_public_key, channel_count, (id, name, importance, description)*N, app_routes...]`.
    @JvmStatic
    @Keep
    private external fun nativeNotificationsPolicy(bundle: ByteArray): Array<String?>?

    /** See [NotificationsPolicy.fromBundle]. */
    @JvmStatic
    internal fun notificationsPolicyOf(bundle: ByteArray): Array<String?>? =
      nativeNotificationsPolicy(bundle)

    // Plain native: parses a bundle of unbounded size. The `offline.queue` path patterns.
    @JvmStatic @Keep private external fun nativeOfflineQueue(bundle: ByteArray): Array<String?>?

    /** See [OfflinePolicy.fromBundle]. */
    @JvmStatic
    internal fun offlineQueueOf(bundle: ByteArray): Array<String?>? = nativeOfflineQueue(bundle)

    // Plain native: string rules only (`aether_common::auth`). The `EndpointAuth` number.
    @JvmStatic
    @Keep
    private external fun nativeAuthAttachment(
      enabled: Boolean,
      mode: Int,
      origins: Array<String>,
      kind: Int,
      url: String,
      appOrigin: String,
      endpointAuth: Int,
      trusted: Boolean,
    ): Int

    /** See [AuthPolicy.fromBundle]. */
    @JvmStatic
    internal fun authPolicyOf(bundle: ByteArray): Array<String?>? = nativeAuthPolicy(bundle)

    /** See [Auth.kindFor]. */
    @JvmStatic
    internal fun authAttachment(
      policy: AuthPolicy,
      kind: Int,
      url: String,
      appOrigin: String,
      endpointAuth: Int,
      trusted: Boolean,
    ): Int =
      nativeAuthAttachment(
        policy.enabled,
        policy.mode,
        policy.origins.toTypedArray(),
        kind,
        url,
        appOrigin,
        endpointAuth,
        trusted,
      )

    // Plain native: parses a bundle of unbounded size. The normalized `base_path`, or "".
    @JvmStatic @Keep private external fun nativeBasePath(bundle: ByteArray): String?

    // Plain native: string rules only (`aether_common::route::apply_base_path`).
    @JvmStatic
    @Keep
    private external fun nativeApplyBasePath(route: String, basePath: String): String?

    /** See [RuntimeEnv.basePath]: the `base_path` stamped into [bundle], or "" without one. */
    @JvmStatic fun basePathOf(bundle: ByteArray): String = nativeBasePath(bundle).orEmpty()

    // Plain native: string rules only (`aether_common::route_url::route_url`, `.pb`).
    @JvmStatic @Keep private external fun nativeRouteUrl(route: String, basePath: String): String?

    // Plain native: reads `LayoutResponse.base_path` from a serialized layout.
    @JvmStatic @Keep private external fun nativeLayoutBasePath(layout: ByteArray): String?

    /**
     * The URL path of [route]'s native page under [basePath]: `/site/studio.pb` for `/studio` under
     * `/site`, `/site/index.pb` for `/` (`aether_common::route_url`). See
     * [RuntimeEnv.resolveRoute].
     */
    @JvmStatic
    internal fun routeUrl(route: String, basePath: String): String =
      nativeRouteUrl(route, basePath) ?: route

    /** The `base_path` a fetched layout ([layout], a `LayoutResponse`) carries, or "". */
    @JvmStatic
    fun layoutBasePathOf(layout: ByteArray): String = nativeLayoutBasePath(layout).orEmpty()

    /** [route] under [basePath], as the app's server mounts it. See [RuntimeEnv.resolveRoute]. */
    @JvmStatic
    internal fun applyBasePath(route: String, basePath: String): String =
      if (basePath.isEmpty()) route else nativeApplyBasePath(route, basePath) ?: route

    // Plain native: matches the URL's origin against the allow list.
    @JvmStatic
    @Keep
    private external fun nativeExternalAccess(
      devHost: Boolean,
      perOriginTrust: Boolean,
      externalAllow: Array<String>,
      url: String,
    ): Int

    /** See [AppPolicy.fromBundle]. */
    @JvmStatic
    internal fun appPolicyOf(bundle: ByteArray): Array<String?>? = nativeAppPolicy(bundle)

    /** See [AppPolicy.accessFor]: 0 refuse, 1 untrusted, 2 per-origin. */
    @JvmStatic
    internal fun externalAccess(
      devHost: Boolean,
      perOriginTrust: Boolean,
      externalAllow: Array<String>,
      url: String,
    ): Int = nativeExternalAccess(devHost, perOriginTrust, externalAllow, url)

    // Plain native: matches the URL's origin against the allow list.
    @JvmStatic
    @Keep
    private external fun nativeRequiresDevServer(
      devHost: Boolean,
      externalAllow: Array<String>,
      url: String,
    ): Boolean

    /** See [AppPolicy.requiresDevServer]. */
    @JvmStatic
    internal fun requiresDevServer(devHost: Boolean, externalAllow: Array<String>, url: String) =
      nativeRequiresDevServer(devHost, externalAllow, url)

    // Plain native: parses a proto of unbounded size and takes the cache's
    // write lock. Was @FastNative, which blocked GC for both.
    @JvmStatic @Keep external fun nativeIngestDeltaBundle(bytes: ByteArray, handle: Long)

    // Plain native: parses the seed and reads storage.
    @JvmStatic
    @Keep
    private external fun nativeLoadNativeSeed(handle: Long, seed: ByteArray): Boolean

    // Plain native: parses a StyleTable of unbounded size.
    @JvmStatic @Keep private external fun nativeLoadStyleTable(bytes: ByteArray): Boolean

    /**
     * Replaces the process-wide style table with [bytes] (a serialized `StyleTable`). For hosts
     * that link screens themselves, such as benchmarks using the dev linker; apps get their table
     * from [loadNativeSeed] and the server instead.
     */
    @JvmStatic fun loadStyleTable(bytes: ByteArray): Boolean = nativeLoadStyleTable(bytes)

    // Plain native: alternating header names and values.
    @JvmStatic @Keep private external fun nativeNativeAssetHeaders(): Array<String?>?

    // Plain native: swaps the core's active native asset scope.
    @JvmStatic @Keep private external fun nativeBeginSessionNativeAssets(): Long

    @JvmStatic @Keep private external fun nativeEndSessionNativeAssets(): Boolean

    /**
     * Gives a developer host's session (an app from another origin) a native asset scope of its
     * own: the host's styles and tokens are parked, the session starts empty and never persists, so
     * nothing it is sent can restyle the host. Call before the session's first layout request and
     * tag the session's viewports with the returned id ([AetherHostState.nativeAssetScope]); 0
     * means the scope could not be created, so don't open the session. A second call replaces the
     * open session's scope. Call before pointing [RuntimeEnv.baseUrl] at the session's server, and
     * point that back before [endSessionNativeAssets], so no image of one app is cached as the
     * other's.
     */
    @JvmStatic
    fun beginSessionNativeAssets(): Long {
      // A second call replaces the open session; the host's base URL stays the first one's.
      val hostBase = if (activeSession.scope == 0L) RuntimeEnv.baseUrl else activeSession.hostBase
      val scope = nativeBeginSessionNativeAssets()
      activeSession = if (scope == 0L) NO_SESSION else ActiveSession(scope, hostBase)
      TokenResolver.syncGeneration()
      return scope
    }

    /** An open session's scope id and the base URL the host had when it opened it. */
    internal data class ActiveSession(val scope: Long, val hostBase: String?)

    private val NO_SESSION = ActiveSession(0L, null)

    /** The open session, with scope 0 when none is open (iOS `NativeAssetSessions.active`). */
    @Volatile
    internal var activeSession: ActiveSession = NO_SESSION
      private set

    /**
     * Ends the session's native asset scope and restores the host's exactly. Returns false when no
     * session was open.
     */
    @JvmStatic
    fun endSessionNativeAssets(): Boolean =
      nativeEndSessionNativeAssets().also {
        activeSession = NO_SESSION
        TokenResolver.syncGeneration()
      }

    // Plain native: parses the layout envelope; `kind, hash, path` triples.
    @JvmStatic
    @Keep
    private external fun nativeNativeAssetsToFetch(layout: ByteArray): Array<String?>?

    // Plain native: parses the asset and may write storage.
    @JvmStatic
    @Keep
    private external fun nativeIngestFetchedNativeAsset(
      scope: Long,
      kind: String,
      hash: String,
      bytes: ByteArray,
    ): Boolean

    /** Where the build stages the seed in the APK's assets. */
    const val BUNDLED_SEED_ASSET = "aether/seed.pb"

    /** How long one style or token download may hold a screen before it mounts without it. */
    internal const val NATIVE_ASSET_TIMEOUT_MS = 5_000

    /**
     * Fetches the styles and tokens [layoutBytes] names but this client lacks (a static
     * `<route>.pb` names them without carrying them) from the bundler's paths under [baseUrl], and
     * activates them, so the screen mounts with the right styles instead of restyling later. A
     * session viewport passes its [scope] so a fetch that outlives its session is dropped.
     * Blocking: call off the main thread, before applying the layout. Returns whether every needed
     * asset is now active; on `false` the caller mounts anyway, with the assets it has.
     */
    @JvmStatic
    @JvmOverloads
    fun fetchMissingNativeAssets(
      layoutBytes: ByteArray,
      baseUrl: String?,
      scope: Long = 0L,
    ): Boolean {
      val flat = nativeNativeAssetsToFetch(layoutBytes) ?: return true
      var complete = true
      var i = 0
      while (i + 2 < flat.size) {
        val kind = flat[i]
        val hash = flat[i + 1]
        val path = flat[i + 2]
        i += 3
        if (kind == null || hash == null || path == null) continue
        val bytes =
          try {
            val url = RuntimeEnv.resolve(path, baseUrl) ?: return false
            val conn = urlConnectionFactory(java.net.URL(url))
            conn.connectTimeout = NATIVE_ASSET_TIMEOUT_MS
            conn.readTimeout = NATIVE_ASSET_TIMEOUT_MS
            try {
              if (conn.responseCode == 200) conn.inputStream.use { it.readBytes() } else null
            } finally {
              conn.disconnect()
            }
          } catch (e: java.io.IOException) {
            Log.w("Could not fetch $path: ${e.message}")
            null
          }
        if (bytes == null || !nativeIngestFetchedNativeAsset(scope, kind, hash, bytes)) {
          Log.w("Mounting without $kind $hash")
          complete = false
        }
      }
      return complete
    }

    /**
     * The headers every layout request carries so the server sends styles and tokens only when this
     * client's copies are stale. Produced by the core; merge them verbatim.
     */
    @JvmStatic
    fun nativeAssetHeaders(): Map<String, String> {
      val flat = nativeNativeAssetHeaders() ?: return emptyMap()
      val headers = LinkedHashMap<String, String>(flat.size / 2)
      var i = 0
      while (i + 1 < flat.size) {
        val name = flat[i]
        val value = flat[i + 1]
        if (name != null && value != null) headers[name] = value
        i += 2
      }
      return headers
    }
  }
}

/** Top-level package function matching the legacy UniFFI signature. */
fun aetheruxClientIngestDeltaBundle(bundleBytes: ByteArray, layoutCache: LayoutCache) {
  try {
    LayoutCache.nativeIngestDeltaBundle(bundleBytes, layoutCache.getRawHandle())
  } finally {
    JniSafe.reachabilityFence(layoutCache)
  }
}
