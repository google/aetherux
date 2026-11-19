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
import android.content.pm.ApplicationInfo
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Where the SDK is allowed to talk to, and whether this build may show developer detail.
 *
 * The emulator loopback alias below used to be written out longhand at fifteen call sites -- the
 * layout fetch, the image loader, the style and token resolvers, both OTA bundle URLs, the
 * telemetry sink, and more. Every one of them was an unconditional default, so a release build with
 * no configured server would quietly attempt cleartext HTTP to `10.0.2.2`, an address that means
 * "the host machine" only under the Android emulator and means nothing (or somebody else's machine,
 * on a network that happens to route it) anywhere else.
 *
 * It now lives here once, and it applies only to a debuggable build. A release build that has not
 * been given a server base URL resolves no relative URL at all: the request is dropped and [Log.e]
 * says so once. That is the intended behaviour -- there is no correct production host for this SDK
 * to guess, and silently reaching for the emulator alias is worse than not reaching at all.
 */
object RuntimeEnv {
  /**
   * The Android emulator's alias for the host machine's loopback interface.
   *
   * Usable only from a debuggable build, via [baseUrlOrNull].
   */
  private const val DEV_LOOPBACK_BASE_URL = "http://10.0.2.2:8080"

  /** Optional process-wide base URL configured by the host application. */
  @Volatile var baseUrl: String? = null

  /**
   * The path the app's server mounts its routes under (`base_path` in `aether_app_config.json`), or
   * "" at the root. The host sets it from the bundle it ships ([LayoutCache.basePathOf]), as it
   * does the app policy. [resolveRoute] puts the app's own route and lazy view requests under it.
   */
  @Volatile var basePath: String = ""

  /**
   * Whether this process is a debuggable build.
   *
   * There is no generated `BuildConfig` on this target, so this is read from the host application's
   * own manifest flag by [configureFrom] rather than from a compile-time constant. It stays `false`
   * until that happens, which is the safe direction to be wrong in: an unconfigured SDK behaves
   * like a release build.
   */
  @Volatile
  var debuggable: Boolean = false
    private set

  /** Reported once, not once per node; see [reportMissingHost]. */
  private val reportedMissingHost = AtomicBoolean(false)

  /**
   * Reads the debuggable flag from [context].
   *
   * Idempotent and cheap, so it is called from the composable entry point rather than requiring
   * host applications to remember an init call.
   */
  fun configureFrom(context: Context) {
    debuggable = (context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0
  }

  /**
   * The base URL to resolve relative URLs against, or `null` if there is none.
   *
   * [configured] is the host application's own setting (for instance
   * `AetherHostState.serverBaseUrl`) and always wins. The emulator loopback is the fallback, and
   * only on a debuggable build.
   */
  fun baseUrlOrNull(configured: String? = null): String? {
    val explicit = (configured ?: baseUrl)?.trimEnd('/')?.ifEmpty { null }
    if (explicit != null) return explicit
    if (debuggable) return DEV_LOOPBACK_BASE_URL
    reportMissingHost()
    return null
  }

  /**
   * Resolves [url] against the configured base URL.
   *
   * An absolute URL is returned unchanged. A relative one needs a base, so it returns `null` when
   * there is none and the caller is expected to drop the request rather than invent a host for it.
   */
  fun resolve(url: String, configured: String? = null): String? {
    if (url.startsWith("http://") || url.startsWith("https://")) return url
    val base = baseUrlOrNull(configured) ?: return null
    return if (url.startsWith("/")) "$base$url" else "$base/$url"
  }

  /**
   * Resolves the app route or lazy view layout [route] like [resolve], as the URL of its native
   * page: `<basePath>/<route>.pb` ([LayoutCache.routeUrl], the shared `aether_common::route_url`
   * rules: `/` is `index.pb`, absolute URLs and `#anchor`s are left as they are, and a target
   * already under [basePath] is not prefixed again). A static host serves that file as it is;
   * `aether_server` strips the extension and renders the route. Static assets and resources are not
   * mounted under it; use [resolve].
   */
  fun resolveRoute(route: String, configured: String? = null): String? {
    if (route.startsWith("http://") || route.startsWith("https://")) return route
    return resolve(LayoutCache.routeUrl(route, basePath), configured)
  }

  /**
   * Adopts the `base_path` a fetched layout ([layoutBytes], a serialized `LayoutResponse`) carries,
   * when it carries one: a page fetched from a static host names where the app's other routes and
   * assets are. A layout without one leaves [basePath] as it is (the shipped bundle's).
   */
  fun adoptBasePathFrom(layoutBytes: ByteArray) {
    val layoutBasePath = LayoutCache.layoutBasePathOf(layoutBytes)
    if (layoutBasePath.isNotEmpty()) basePath = layoutBasePath
  }

  /**
   * Says once that there is nowhere to send the request.
   *
   * Loud, because a release build silently fetching nothing is exactly the confusion this is meant
   * to prevent; once, because the callers include the per-node image loader and the style resolver,
   * and an error per node per recomposition is how a log stops being read.
   */
  private fun reportMissingHost() {
    if (reportedMissingHost.compareAndSet(false, true)) {
      Log.e(
        "No Aether server base URL is configured and this is not a debuggable build, so " +
          "relative URLs cannot be resolved and those requests are being dropped. Set the " +
          "server base URL on the viewport state."
      )
    } else {
      Log.v { "Dropped a relative URL: no server base URL is configured." }
    }
  }
}

/**
 * The layout fingerprints (LFHs) this process has rendered recently, sent as `X-Aether-LFHs` so the
 * server can skip re-sending screens the client already holds.
 */
object LfhCache {
  private val recentLfhs = java.util.Collections.synchronizedSet(LinkedHashSet<String>())

  fun addLfh(lfh: String) {
    if (lfh.isBlank()) return
    synchronized(recentLfhs) {
      recentLfhs.add(lfh)
      if (recentLfhs.size > 32) {
        val iter = recentLfhs.iterator()
        if (iter.hasNext()) {
          iter.next()
          iter.remove()
        }
      }
    }
  }

  fun getLfhHeaderValue(): String {
    synchronized(recentLfhs) {
      return recentLfhs.joinToString(",")
    }
  }
}

private val appCompatDelegateClass: Class<*>? by lazy {
  runCatching { Class.forName("androidx.appcompat.app.AppCompatDelegate") }
    .recoverCatching { Class.forName("android.support.v7.app.AppCompatDelegate") }
    .getOrNull()
}

@Volatile
private var requestedAppLocales: androidx.core.os.LocaleListCompat =
  androidx.core.os.LocaleListCompat.getEmptyLocaleList()

/**
 * Whether this process chose the app locale itself ([setAppCompatApplicationLocales]). Its choice
 * is then authoritative: on API 33+ AppCompat forwards it to the system `LocaleManager`
 * asynchronously, so `AppCompatDelegate.getApplicationLocales()` can still answer with the
 * previously persisted choice (say `en`) right after a switch to `es`, and the reload would ask the
 * server for the old language.
 */
@Volatile private var requestedAppLocalesSet = false

internal fun getAppCompatApplicationLocales(): androidx.core.os.LocaleListCompat {
  if (requestedAppLocalesSet) return requestedAppLocales
  val delegateLocales = appCompatDelegateClass?.let { cls ->
    runCatching {
        cls.getMethod("getApplicationLocales").invoke(null) as? androidx.core.os.LocaleListCompat
      }
      .getOrNull()
  }
  if (delegateLocales != null && !delegateLocales.isEmpty) {
    return delegateLocales
  }
  return requestedAppLocales
}

fun setAppCompatApplicationLocales(locales: androidx.core.os.LocaleListCompat) {
  requestedAppLocales = locales
  requestedAppLocalesSet = true
  val cls = appCompatDelegateClass ?: return
  runCatching {
    cls
      .getMethod("setApplicationLocales", androidx.core.os.LocaleListCompat::class.java)
      .invoke(null, locales)
  }
}

/**
 * Builds the `Accept-Language` header from the application's per-app locale override
 * (`AppCompatDelegate.getApplicationLocales()`) when set, otherwise the device's default locale
 * list ([android.os.LocaleList.getDefault]).
 */
fun resolveAcceptLanguageHeader(): String {
  val appLocales = getAppCompatApplicationLocales()
  if (!appLocales.isEmpty) {
    val tags = appLocales.toLanguageTags()
    if (tags.isNotBlank()) return tags
  }
  val defaultTags = android.os.LocaleList.getDefault().toLanguageTags()
  if (defaultTags.isNotBlank()) return defaultTags
  return java.util.Locale.getDefault().toLanguageTag().ifBlank { "en" }
}

/**
 * Returns the device's primary system locale in canonical BCP 47, ignoring any per-app language
 * override so `sys.deviceLocale` always reflects the underlying device language.
 */
internal fun resolveDeviceLocaleTag(context: Context): String {
  val systemLocales = androidx.core.app.LocaleManagerCompat.getSystemLocales(context)
  val locale =
    (if (!systemLocales.isEmpty) systemLocales.get(0) else null) ?: java.util.Locale.getDefault()
  return locale.toLanguageTag().ifBlank { "en" }
}

internal var urlConnectionFactory: (java.net.URL) -> java.net.HttpURLConnection = { url ->
  val conn = url.openConnection() as java.net.HttpURLConnection
  conn.setRequestProperty("Accept", "application/x-protobuf, application/octet-stream")
  conn.setRequestProperty("Accept-Language", resolveAcceptLanguageHeader())
  conn.setRequestProperty("X-Aether-Client", "native")
  for ((name, value) in LayoutCache.nativeAssetHeaders()) {
    conn.setRequestProperty(name, value)
  }
  val lfhHeader = LfhCache.getLfhHeaderValue()
  if (lfhHeader.isNotBlank()) {
    conn.setRequestProperty("X-Aether-LFHs", lfhHeader)
  }
  conn
}
