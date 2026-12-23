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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.content.ComponentCallbacks2
import android.content.Context
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.io.File
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Decoded bitmaps by [ImageCache.cacheKey]. */
internal object BoundedBitmapCache {
  private const val MAX_CACHE_BYTES = 32 * 1024 * 1024 // 32 MB
  private val imageBitmapMap = ConcurrentHashMap<String, ImageBitmap>()
  private val lru =
    object : LruCache<String, Bitmap>(MAX_CACHE_BYTES) {
      override fun sizeOf(key: String, value: Bitmap): Int {
        return value.allocationByteCount.coerceAtLeast(1)
      }

      override fun entryRemoved(
        evicted: Boolean,
        key: String,
        oldValue: Bitmap,
        newValue: Bitmap?,
      ) {
        if (newValue == null) {
          imageBitmapMap.remove(key)
        } else {
          imageBitmapMap[key] = newValue.asImageBitmap()
        }
      }
    }

  @Synchronized operator fun get(key: String): Bitmap? = lru.get(key)

  @Synchronized
  fun getImageBitmap(key: String): ImageBitmap? {
    val bmp = lru.get(key) ?: return null
    return imageBitmapMap[key] ?: bmp.asImageBitmap().also { imageBitmapMap[key] = it }
  }

  @Synchronized
  operator fun set(key: String, value: Bitmap) {
    imageBitmapMap[key] = value.asImageBitmap()
    lru.put(key, value)
  }

  @Synchronized
  fun put(key: String, value: Bitmap): Bitmap? {
    imageBitmapMap[key] = value.asImageBitmap()
    return lru.put(key, value)
  }

  @Synchronized
  fun remove(key: String): Bitmap? {
    imageBitmapMap.remove(key)
    return lru.remove(key)
  }

  @Synchronized
  fun clear() {
    imageBitmapMap.clear()
    lru.evictAll()
  }

  @Synchronized fun containsKey(key: String): Boolean = lru.get(key) != null

  @Synchronized
  fun trimMemory(level: Int) {
    when {
      level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND -> {
        imageBitmapMap.clear()
        lru.evictAll()
      }
      level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW -> lru.trimToSize(MAX_CACHE_BYTES / 2)
    }
  }
}

internal val bitmapCache = BoundedBitmapCache

/** `FetchPriority` (layout.proto). */
internal const val FETCH_PRIORITY_HIGH = 1
internal const val FETCH_PRIORITY_LOW = 2

/** `CrossOriginMode` (layout.proto). */
internal const val CROSS_ORIGIN_MODE_ANONYMOUS = 1
internal const val CROSS_ORIGIN_MODE_USE_CREDENTIALS = 2

/** `ReferrerPolicy` (layout.proto); values correspond 1:1 to the web Referrer-Policy tokens. */
internal const val REFERRER_POLICY_UNSPECIFIED = 0
internal const val REFERRER_POLICY_NO_REFERRER = 1
internal const val REFERRER_POLICY_NO_REFERRER_WHEN_DOWNGRADE = 2
internal const val REFERRER_POLICY_ORIGIN = 3
internal const val REFERRER_POLICY_ORIGIN_WHEN_CROSS_ORIGIN = 4
internal const val REFERRER_POLICY_SAME_ORIGIN = 5
internal const val REFERRER_POLICY_STRICT_ORIGIN = 6
internal const val REFERRER_POLICY_STRICT_ORIGIN_WHEN_CROSS_ORIGIN = 7
internal const val REFERRER_POLICY_UNSAFE_URL = 8

/**
 * How the network request for one image is made, from the node that shows it: `fetch_priority`,
 * `cross_origin_mode` and `referrer_policy` (layout.proto), plus the route the image is shown on,
 * which is the referring document. Mirrors iOS `ImageFetchOptions` (CachedImage.swift).
 */
internal data class ImageFetchOptions(
  /** `FetchPriority`: HIGH loads go first, LOW loads wait for them ([ImageFetchPriority]). */
  val fetchPriority: Int = 0,
  /** `CrossOriginMode`: which credentials the request may carry ([ImageFetchPolicy]). */
  val crossOriginMode: Int = 0,
  /** `ReferrerPolicy`: the `Referer` the request sends ([ReferrerPolicies]). */
  val referrerPolicy: Int = REFERRER_POLICY_UNSPECIFIED,
  /** The route the image is shown on (`AetherHostState.currentRoute`); empty for none. */
  val route: String = "",
  /** The app's server (`AetherHostState.serverBaseUrl`); empty for the configured default. */
  val serverBaseUrl: String = "",
  /** Whether that route is trusted, which credentials require ([Auth.kindFor]). */
  val trusted: Boolean = false,
) {
  companion object {
    @JvmField val DEFAULT = ImageFetchOptions()
  }
}

/**
 * The `Referer` a request sends under a `ReferrerPolicy`, per the W3C Referrer Policy spec
 * ("Determine request's Referrer", §8.3). Mirrors iOS `ReferrerPolicies` (CachedImage.swift).
 */
internal object ReferrerPolicies {
  /** Longest referrer sent in full; a longer one is cut to its origin (spec step 7). */
  private const val MAX_REFERRER_LENGTH = 4096

  private class ParsedUrl(val scheme: String, val host: String, val port: Int, val full: String) {
    val origin: String
      get() = if (port == defaultPort(scheme)) "$scheme://$host/" else "$scheme://$host:$port/"
  }

  private fun defaultPort(scheme: String): Int = if (scheme == "https") 443 else 80

  /** [url] if it is an absolute http(s) URL, stripped of its fragment and user info. */
  private fun parse(url: String): ParsedUrl? {
    val uri =
      try {
        java.net.URI(url.trim())
      } catch (_: java.net.URISyntaxException) {
        return null
      }
    val scheme = uri.scheme?.lowercase() ?: return null
    if (scheme != "http" && scheme != "https") return null
    val host = uri.host?.lowercase()?.takeIf { it.isNotEmpty() } ?: return null
    val port = if (uri.port >= 0) uri.port else defaultPort(scheme)
    // Serialized as a URL parser would: no default port, `/` for an empty path, no fragment.
    val portPart = if (port == defaultPort(scheme)) "" else ":$port"
    val path = uri.rawPath?.takeIf { it.isNotEmpty() } ?: "/"
    val query = uri.rawQuery?.let { "?$it" } ?: ""
    return ParsedUrl(scheme, host, port, "$scheme://$host$portPart$path$query")
  }

  private fun isLocalhost(host: String): Boolean =
    host == "localhost" || host == "127.0.0.1" || host == "[::1]" || host.endsWith(".localhost")

  /**
   * The `Referer` header value for a request from document [source] to [target] under [policy]
   * (`ReferrerPolicy`; UNSPECIFIED is the spec default, strict-origin-when-cross-origin), or null
   * to send none. Only http(s) documents refer.
   */
  fun referrerFor(policy: Int, source: String?, target: String): String? {
    if (policy == REFERRER_POLICY_NO_REFERRER || source.isNullOrEmpty()) return null
    val from = parse(source) ?: return null
    val to = parse(target) ?: return null
    val full = if (from.full.length > MAX_REFERRER_LENGTH) from.origin else from.full
    val origin = from.origin
    val sameOrigin = from.scheme == to.scheme && from.host == to.host && from.port == to.port
    // A TLS-protected document asking a non-trustworthy URL: https -> plain http.
    val downgrade = from.scheme == "https" && to.scheme == "http" && !isLocalhost(to.host)
    return when (policy) {
      REFERRER_POLICY_UNSAFE_URL -> full
      REFERRER_POLICY_ORIGIN -> origin
      REFERRER_POLICY_STRICT_ORIGIN -> if (downgrade) null else origin
      REFERRER_POLICY_NO_REFERRER_WHEN_DOWNGRADE -> if (downgrade) null else full
      REFERRER_POLICY_SAME_ORIGIN -> if (sameOrigin) full else null
      REFERRER_POLICY_ORIGIN_WHEN_CROSS_ORIGIN -> if (sameOrigin) full else origin
      else ->
        when {
          sameOrigin -> full
          downgrade -> null
          else -> origin
        }
    }
  }

  /** Whether [a] and [b] are absolute http(s) URLs of the same origin. */
  fun sameOrigin(a: String, b: String): Boolean {
    val x = parse(a) ?: return false
    val y = parse(b) ?: return false
    return x.scheme == y.scheme && x.host == y.host && x.port == y.port
  }
}

/** Which credentials an image request may carry. Mirrors iOS `ImageFetchPolicy`. */
internal object ImageFetchPolicy {
  /**
   * Whether an image request to [target] asks for the user's credentials under [crossOriginMode],
   * given the app's server [appBaseUrl]. `USE_CREDENTIALS` asks for any origin, `ANONYMOUS` only
   * for the app's own origin (a browser's `crossorigin="anonymous"`: same-origin credentials only),
   * and an unset mode never: images otherwise go out without credentials. Asking is not receiving:
   * [Auth]'s attachment rule (trusted routes, the app's origin and `auth_origins` only) still
   * decides.
   */
  fun requestsCredentials(crossOriginMode: Int, target: String, appBaseUrl: String?): Boolean =
    when (crossOriginMode) {
      CROSS_ORIGIN_MODE_USE_CREDENTIALS -> true
      CROSS_ORIGIN_MODE_ANONYMOUS ->
        appBaseUrl != null && ReferrerPolicies.sameOrigin(target, appBaseUrl)
      else -> false
    }
}

/**
 * Scheduling of image downloads by `fetch_priority`: a HIGH load runs at once with a raised thread
 * priority and holds LOW loads back until no HIGH load is in flight (bounded by
 * [LOW_PRIORITY_MAX_WAIT_MS], so a slow hero image cannot starve the rest); a LOW load also runs at
 * background thread priority. AUTO and unset loads run as before. Mirrors iOS, where the priority
 * maps to `URLSessionTask.priority` and the download task's priority.
 */
internal object ImageFetchPriority {
  /** Longest a LOW load waits for HIGH loads to finish. */
  internal const val LOW_PRIORITY_MAX_WAIT_MS = 2_000L

  private val highInFlight = MutableStateFlow(0)

  /** The `android.os.Process` thread priority the blocking download runs at, or null to keep. */
  fun threadPriorityFor(fetchPriority: Int): Int? =
    when (fetchPriority) {
      FETCH_PRIORITY_HIGH -> android.os.Process.THREAD_PRIORITY_DEFAULT
      FETCH_PRIORITY_LOW -> android.os.Process.THREAD_PRIORITY_BACKGROUND
      else -> null
    }

  /** Whether a load of [fetchPriority] yields to HIGH loads in flight. */
  fun yieldsToHighPriority(fetchPriority: Int): Boolean = fetchPriority == FETCH_PRIORITY_LOW

  /** Runs the load [block] scheduled for [fetchPriority]. */
  suspend fun <T> schedule(fetchPriority: Int, block: suspend () -> T): T {
    if (yieldsToHighPriority(fetchPriority)) {
      withTimeoutOrNull(LOW_PRIORITY_MAX_WAIT_MS) { highInFlight.first { it == 0 } }
    }
    if (fetchPriority != FETCH_PRIORITY_HIGH) return block()
    highInFlight.update { it + 1 }
    try {
      return block()
    } finally {
      highInFlight.update { it - 1 }
    }
  }

  /** Runs the blocking download [block] on the calling thread at [fetchPriority]'s priority. */
  inline fun <T> withThreadPriority(fetchPriority: Int, block: () -> T): T {
    val target = threadPriorityFor(fetchPriority) ?: return block()
    val previous = android.os.Process.getThreadPriority(android.os.Process.myTid())
    android.os.Process.setThreadPriority(target)
    try {
      return block()
    } finally {
      android.os.Process.setThreadPriority(previous)
    }
  }
}

/** Most redirects an image download follows by hand ([fetchImageBytes]). */
private const val MAX_IMAGE_REDIRECTS = 5

/**
 * Downloads the image at absolute [url] as [options] ask: the `Referer` its referrer policy allows
 * for the route it is shown on, the credentials its cross-origin mode and [Auth] allow, and at its
 * fetch priority's thread priority. Blocking; call on an IO thread. Credentials never follow a
 * redirect: a redirected credentialed request is re-sent to the new location without them.
 */
internal fun fetchImageBytes(url: String, options: ImageFetchOptions): ByteArray {
  val appBase = RuntimeEnv.baseUrlOrNull(options.serverBaseUrl.ifEmpty { null })
  val referrerSource =
    options.route
      .takeIf { it.isNotEmpty() }
      ?.let { RuntimeEnv.resolveRoute(it, options.serverBaseUrl.ifEmpty { null }) }
  var target = url
  var credentialed = ImageFetchPolicy.requestsCredentials(options.crossOriginMode, target, appBase)
  var redirects = 0
  while (true) {
    val conn = java.net.URL(target).openConnection() as java.net.HttpURLConnection
    try {
      ReferrerPolicies.referrerFor(options.referrerPolicy, referrerSource, target)?.let {
        conn.setRequestProperty("Referer", it)
      }
      val credential =
        if (credentialed) {
          Auth.attach(target, AuthRequestKind.RESOURCE, appBase, options.trusted)?.credential
        } else {
          null
        }
      credential?.headers?.forEach { (name, value) -> conn.setRequestProperty(name, value) }
      // Followed by hand when credentials were attached, so they never reach another URL.
      conn.instanceFollowRedirects = credential == null
      val code = ImageFetchPriority.withThreadPriority(options.fetchPriority) { conn.responseCode }
      val location = conn.getHeaderField("Location")
      if (credential != null && code in 300..399 && location != null) {
        conn.disconnect()
        if (++redirects > MAX_IMAGE_REDIRECTS) throw java.io.IOException("Too many redirects")
        target = java.net.URL(java.net.URL(target), location).toString()
        credentialed = false
        continue
      }
      return ImageFetchPriority.withThreadPriority(options.fetchPriority) {
        conn.inputStream.use { it.readBytes() }
      }
    } catch (e: Exception) {
      conn.disconnect()
      throw e
    }
  }
}

object ImageCache {
  var cacheExpirationDays: Int = 30
  var maxDiskCacheSizeBytes: Long = 100 * 1024 * 1024 // 100MB

  private const val SESSION_KEY_PREFIX = "aether-session:"

  /**
   * What [url] is cached under and where it is fetched from, for the app whose native asset scope
   * is [scope]: 0 for the host, a session's id for a developer host's origin session, or null for
   * the app showing now.
   *
   * `/images/logo.png` names the session's file in a session and the host's elsewhere, so a
   * session's network URLs are keyed by its scope and the URL they resolve to; a later session on
   * the same port may be another app. The host's URLs, and sources that name no server, are their
   * own keys. The host's screens stay composed under a session, so a view passes the scope it was
   * created in, and a host URL resolves against the host's server even while a session is open.
   * Mirrors iOS `ImageCache.source(for:scope:)`.
   */
  internal fun source(url: String, scope: Long? = null): Pair<String, String?> {
    // Checked first: composition asks for every image's key, and only these name a server.
    val isNetwork =
      url.startsWith("/") || url.startsWith("http://") || url.startsWith("https://")
    if (!isNetwork) return url to null
    while (true) {
      val active = LayoutCache.activeSession
      val owner = scope ?: active.scope
      val hostBase = if (owner == 0L && active.scope != 0L) active.hostBase.orEmpty() else null
      val resolved = RuntimeEnv.resolve(url, hostBase)
      // The base URL follows the scope, so a session that opened meanwhile may have moved it.
      if (LayoutCache.activeSession.scope != active.scope) continue
      if (owner == 0L) return url to resolved
      return "$SESSION_KEY_PREFIX$owner:${resolved ?: url}" to resolved
    }
  }

  /** The key half of [source]. */
  internal fun cacheKey(url: String, scope: Long? = null): String = source(url, scope).first

  /**
   * Whether [key] (from [cacheKey]) is a session's. A session's images stay in memory, so nothing
   * it fetched outlives it, and this app's bundled files are not its own.
   */
  internal fun isSessionKey(key: String): Boolean = key.startsWith(SESSION_KEY_PREFIX)

  fun hashUrl(url: String): String {
    return try {
      val md = MessageDigest.getInstance("MD5")
      val bytes = md.digest(url.toByteArray())
      bytes.joinToString("") { "%02x".format(it) }
    } catch (e: Exception) {
      url.hashCode().toString()
    }
  }

  /**
   * Connect and read timeout for a prefetch.
   *
   * Prefetching is speculative work, so it has no business holding a thread open indefinitely. This
   * also gives [cancelPrefetch] teeth: the download itself is a blocking read that cancellation
   * cannot interrupt, so the only bound on an in-flight fetch is the timeout.
   */
  private const val PREFETCH_TIMEOUT_MS = 10_000

  /**
   * The scope prefetches run on.
   *
   * Each call used to build a bare `CoroutineScope(Dispatchers.IO)` and drop it on the floor, so
   * the download loop it started was unreachable and uncancellable for the rest of the process --
   * it kept fetching for a screen the user had already left, and repeated calls piled up with
   * nothing able to stop any of them. A `SupervisorJob` so one failed prefetch does not take the
   * others with it, and so [cancelPrefetch] can cancel the children without killing the scope for
   * later use.
   */
  private val prefetchScope = CoroutineScope(Dispatchers.IO + SupervisorJob())

  /**
   * Stops prefetching.
   *
   * For a host application to call when the screen the prefetch was for has gone away. In-flight
   * downloads are not interrupted -- a blocking read is not cancellable -- but no further URL in
   * the list is started, and the scope remains usable for the next screen.
   */
  fun cancelPrefetch() {
    prefetchScope.coroutineContext[Job]?.cancelChildren()
  }

  fun prefetchScreenImages(context: Context, preloadUrls: List<String>, baseUrl: String? = null) {
    if (preloadUrls.isEmpty()) return
    RuntimeEnv.configureFrom(context)
    prefetchScope.launch {
      for (url in preloadUrls) {
        // Checked explicitly, and deliberately outside the try below: every
        // statement in the body is blocking I/O, so there is no suspension
        // point for a cancellation to land on, and the `catch (_: Exception)`
        // would swallow it if it were raised inside.
        ensureActive()
        try {
          val resolvedUrl = RuntimeEnv.resolve(url, baseUrl) ?: continue
          // This fills the disk cache only, which a session's images don't use. Checked after the
          // URL is resolved, since the base URL moves only while a session is open.
          if (LayoutCache.activeSession.scope != 0L) continue
          val urlHash = hashUrl(url)
          val cacheDir = File(context.cacheDir, "aether_image_cache")
          if (!cacheDir.exists()) cacheDir.mkdirs()
          val cacheFile = File(cacheDir, urlHash)
          val metaFile = File(cacheDir, "${urlHash}.meta")
          if (!cacheFile.exists()) {
            val connection =
              URL(resolvedUrl).openConnection().apply {
                connectTimeout = PREFETCH_TIMEOUT_MS
                readTimeout = PREFETCH_TIMEOUT_MS
              }
            val bytes = connection.getInputStream().use { it.readBytes() }
            cacheFile.writeBytes(bytes)
            val expiresAt =
              System.currentTimeMillis() + (cacheExpirationDays * 24L * 60 * 60 * 1000)
            metaFile.writeText(expiresAt.toString())
          }
        } catch (_: Exception) {}
      }
    }
  }
}
