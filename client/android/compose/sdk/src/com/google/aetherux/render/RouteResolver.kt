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

/**
 * A route's layout with the trust that goes with it.
 *
 * Trust comes from the app's `sandbox.trusted_routes` (`aether_app_config.json`) and nowhere else:
 * - [Source.LOCAL]: the bundler stamped it on the route's template in the app's bundle, and the
 *   cache kept it bound to that exact layout ([LayoutCache.resolveRoute]).
 * - [Source.SERVER]: the app's own server sent it as `X-Aether-Trust: 1` on the layout response. A
 *   response from any other origin, or without the header, is untrusted.
 */
class ResolvedRoute(
  /** The path or URL that was asked for. */
  val path: String,
  /** The cache's route key for a local copy; [path] for a server response. */
  val routeKey: String,
  val layoutBytes: ByteArray,
  val isTrusted: Boolean,
  /** RPC endpoints the route's scripts may call when it is untrusted. */
  val allowedRpc: List<String>,
  val source: Source,
  /** The dev server's per-run pairing token (`X-Aether-Token`), when present on a response. */
  val serverToken: String? = null,
  /** Final response URL after any HTTP redirects (`Source.SERVER` only), if known. */
  val finalUrl: String? = null,
) {
  enum class Source {
    LOCAL,
    SERVER,
  }
}

/** Where [RouteResolver] looks for a route first. */
enum class RouteMode {
  /** The installed copy first; the app's server only for a route the app does not ship. */
  PRODUCTION,
  /** The dev server first, so edits show up; the installed copy when the server is unreachable. */
  DEV,
}

/**
 * Resolves navigation targets to layouts: the single place native `NAVIGATE`, script `router.push`,
 * and the host's initial load find a route's layout and its trust.
 */
object RouteResolver {
  /** The response header carrying the app server's trust decision for a route. */
  const val HEADER_TRUST = "X-Aether-Trust"

  /** The response header carrying a dev server's per-run pairing token. */
  const val HEADER_TOKEN = "X-Aether-Token"

  private const val FETCH_TIMEOUT_MS = 10_000
  private const val MAX_REDIRECTS = 10
  private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)

  /** Production unless the host was built for development (`mode` in its network config). */
  @Volatile var mode: RouteMode = RouteMode.PRODUCTION

  /**
   * The app's policy for foreign origins, from the bundle it ships ([AppPolicy.fromBundle]). Closed
   * until the host installs it: no foreign origin opens in-app.
   */
  @Volatile var appPolicy: AppPolicy = AppPolicy.CLOSED

  /** Sent as `X-Aether-Client-Version` on layout requests; the host sets its stamped version. */
  @Volatile var clientVersion: String = SseClient.DEFAULT_CLIENT_VERSION

  /** Opens the HTTP connection for a layout fetch; tests replace this to avoid network I/O. */
  @Volatile
  var connectionFactory: (java.net.URL) -> java.net.HttpURLConnection = { url ->
    urlConnectionFactory(url)
  }

  /** True when an explicit per-app locale override has been set via AppCompat. */
  val hasLocaleOverride: Boolean
    get() = !getAppCompatApplicationLocales().isEmpty

  /**
   * The layout for [path] (a route path, or an absolute URL, which only the network can serve), or
   * null when neither the installed copies nor the server have it. Blocking: call off the main
   * thread.
   */
  fun resolve(
    path: String,
    layoutCache: LayoutCache?,
    serverBaseUrl: String?,
    inSession: Boolean = false,
  ): ResolvedRoute? {
    val local = { resolveLocalForAppLocale(path, layoutCache) }
    val remote = { fetch(path, serverBaseUrl, layoutCache, inSession = inSession) }
    return when {
      inSession -> remote()
      mode == RouteMode.DEV -> remote() ?: local()
      hasLocaleOverride ->
        resolveLocalPrefixedForAppLocale(path, layoutCache)
          ?: remote()
          ?: resolveLocal(path, layoutCache)
      else -> local() ?: remote()
    }
  }

  /**
   * The locale-prefixed installed copy of [path] (e.g. `/es/docs/i18n` for `/docs/i18n`) when an
   * explicit per-app locale override is active and the bundle ships that locale prefix, or null.
   */
  fun resolveLocalPrefixedForAppLocale(path: String, layoutCache: LayoutCache?): ResolvedRoute? {
    if (layoutCache == null || isAbsoluteUrl(path)) return null
    val locale = getAppCompatApplicationLocales().takeIf { !it.isEmpty }?.get(0) ?: return null
    val clean = if (path.startsWith("/")) path else "/$path"
    val candidates = LinkedHashSet<String>()
    val fullTag = locale.toLanguageTag()
    if (!fullTag.isNullOrBlank()) candidates.add(fullTag)
    val lang = locale.language
    if (!lang.isNullOrBlank()) candidates.add(lang)
    for (cand in candidates) {
      if (clean != "/$cand" && !clean.startsWith("/$cand/")) {
        val prefixed = if (clean == "/") "/$cand" else "/$cand$clean"
        resolveLocal(prefixed, layoutCache)?.let {
          // Keep the unprefixed path as the route's identity, so the next switch localizes it
          // again rather than nesting prefixes.
          return ResolvedRoute(
            path = path,
            routeKey = it.routeKey,
            layoutBytes = it.layoutBytes,
            isTrusted = it.isTrusted,
            allowedRpc = it.allowedRpc,
            source = it.source,
            serverToken = it.serverToken,
            finalUrl = it.finalUrl,
          )
        }
      }
    }
    return null
  }

  /**
   * The installed copy of [path] in the per-app locale: with an override active, the
   * locale-prefixed route (`/es/docs/i18n` for `/docs/i18n`, as `"url_strategy": "prefix"` apps
   * install it) is preferred over the unprefixed one, so an offline language switch still shows the
   * translated page when the app ships it.
   */
  fun resolveLocalForAppLocale(path: String, layoutCache: LayoutCache?): ResolvedRoute? {
    return resolveLocalPrefixedForAppLocale(path, layoutCache) ?: resolveLocal(path, layoutCache)
  }

  /** The installed copy of [path], or null. */
  fun resolveLocal(path: String, layoutCache: LayoutCache?): ResolvedRoute? {
    if (layoutCache == null || isAbsoluteUrl(path)) return null
    return try {
      layoutCache.resolveRoute(path)
    } catch (e: Exception) {
      Log.w("Could not read an installed route: ${e.message}")
      null
    }
  }

  /**
   * Fetches [path]'s layout: a relative path from the app's server, an absolute URL from wherever
   * it points. Trusted only when the response comes from the app's server origin and either says
   * `X-Aether-Trust: 1` or (from a static CDN that omits `X-Aether-Trust`) carries a bundled
   * `LayoutResponse` envelope with `is_trusted = true`.
   */
  fun fetch(
    path: String,
    serverBaseUrl: String?,
    layoutCache: LayoutCache?,
    inSession: Boolean = false,
  ): ResolvedRoute? {
    val appBase = RuntimeEnv.baseUrlOrNull(serverBaseUrl)
    val url =
      if (isAbsoluteUrl(path)) {
        if (urlSchemeOf(path) !in setOf("http", "https")) return null
        path.trim()
      } else if (inSession) {
        RuntimeEnv.resolve(LayoutCache.routeUrl(path, ""), appBase) ?: return null
      } else {
        RuntimeEnv.resolveRoute(path, appBase) ?: return null
      }
    // `url` is the route's explicit `.pb` page ([RuntimeEnv.resolveRoute]): a static host serves
    // the file and the server renders the route, so one request answers either.
    return try {
      fetchOnce(url, path, appBase, layoutCache, inSession = inSession)?.let { outcome ->
        val resolved = outcome.route
        // A page from a static host names where the app's other routes and assets are.
        if (!inSession && outcome.stayedOnAppOrigin && !isAbsoluteUrl(path)) {
          RuntimeEnv.adoptBasePathFrom(resolved.layoutBytes)
        }
        resolved
      }
    } catch (e: java.io.IOException) {
      Log.w("Layout request failed: ${e.message}")
      null
    }
  }

  private class FetchOutcome(val route: ResolvedRoute, val stayedOnAppOrigin: Boolean)

  private fun fetchOnce(
    requestUrl: String,
    path: String,
    appBase: String?,
    layoutCache: LayoutCache?,
    inSession: Boolean = false,
  ): FetchOutcome? {
    var currentUrl = requestUrl
    var hopAppBase = appBase
    var hopInSession = inSession
    var redirected = false
    for (hop in 0..MAX_REDIRECTS) {
      // The user's credentials when the URL is the app's own (or an auth origin), with one
      // refresh and retry on a 401 (STATE_SEMANTICS.md §22). A dev_host or foreign-origin session
      // never carries host credentials.
      val conn =
        Auth.openAuthorized(
          url = currentUrl,
          kind = AuthRequestKind.ROUTE,
          appBaseUrl = hopAppBase,
          trusted = true,
          inSession = hopInSession,
          open = {
            connectionFactory(java.net.URL(currentUrl)).apply {
              connectTimeout = FETCH_TIMEOUT_MS
              readTimeout = FETCH_TIMEOUT_MS
              // Follow 3xx hops manually so Auth headers/cookies are stripped on cross-origin
              // redirects and post-redirect URLs are observed accurately.
              instanceFollowRedirects = false
              if (hopInSession) useCaches = false
              setRequestProperty("Accept", LayoutStream.ACCEPT)
              setRequestProperty("X-AetherUX-Runtime", "v2-modern")
              setRequestProperty("X-Aether-Client-Version", clientVersion)
              setRequestProperty("Accept-Language", resolveAcceptLanguageHeader())
              for ((name, value) in LayoutCache.nativeAssetHeaders()) {
                setRequestProperty(name, value)
              }
            }
          },
        )
      // A streamed layout keeps its connection open past this call: the rest of the response is
      // applied once the shell is (`LayoutStreams`), which closes it.
      var streamed = false
      try {
        val status = conn.responseCode
        if (status in REDIRECT_STATUS_CODES) {
          val location = conn.getHeaderField("Location")?.trim()?.takeIf { it.isNotEmpty() }
          if (location == null || hop == MAX_REDIRECTS) {
            Log.w(
              if (location == null) "Layout redirect HTTP $status missing Location header"
              else "Layout request exceeded $MAX_REDIRECTS redirects"
            )
            return null
          }
          val baseForLocation = conn.url?.toString()?.takeIf { it.isNotBlank() } ?: currentUrl
          val nextUrl = resolveRedirectUrl(baseForLocation, location) ?: return null
          val stillOnAppBase = hopAppBase != null && sameOrigin(nextUrl, hopAppBase)
          if (!stillOnAppBase) {
            // Once redirected off `appBase`, drop host trust and strip Auth credentials/cookies.
            hopInSession = true
            hopAppBase = null
          }
          redirected = true
          currentUrl = nextUrl
          continue
        }
        val trustHeader = conn.getHeaderField(HEADER_TRUST)?.trim()
        if (status != 200) {
          Log.w("Layout request returned HTTP $status")
          if (status == 401 && !hopInSession) {
            // `errors.401`, the login route, `errors.default`, then `/error`.
            for (candidate in Auth.unauthenticatedRouteCandidates()) {
              resolveLocal(candidate, layoutCache)?.let {
                return FetchOutcome(it, stayedOnAppOrigin = false)
              }
            }
          }
          return null
        }
        // Keeps the layout under its LFH, or splices a held one into a response that carries
        // only the route's state.
        val complete: (ByteArray) -> ByteArray? = { raw ->
          if (layoutCache == null || hopInSession) raw else layoutCache.completeLayoutResponse(raw)
        }
        val bytes: ByteArray
        if (LayoutStream.isStream(conn.contentType)) {
          // The shell of a streamed layout (STATE_SEMANTICS.md §27 rule 6).
          bytes =
            readLayoutStreamShell(conn.inputStream, onClose = { conn.disconnect() }, complete)
              ?: return null
          streamed = true
        } else {
          val raw = conn.inputStream.use { it.readBytes() }
          if (raw.isEmpty()) return null
          bytes =
            complete(raw)
              ?: run {
                Log.w("Layout response omitted a layout this client does not hold")
                return null
              }
        }
        // The final URL, after any redirect, is the origin that answered.
        val finalResponseUrl = conn.url?.toString()?.takeIf { it.isNotBlank() } ?: currentUrl
        val urlChanged = redirected || !finalResponseUrl.equals(requestUrl, ignoreCase = false)
        val fromAppServer = hopAppBase != null && sameOrigin(finalResponseUrl, hopAppBase)
        val trusted =
          fromAppServer &&
            when (trustHeader) {
              "1" -> true
              "0" -> false
              null -> extractLayoutResponseIsTrusted(bytes)
              else -> false
            }
        val serverToken = conn.getHeaderField(HEADER_TOKEN)?.trim()?.takeIf { it.isNotEmpty() }
        val allowedRpc =
          if (fromAppServer && !hopInSession) resolveLocal(path, layoutCache)?.allowedRpc.orEmpty()
          else emptyList()
        val resolvedPath =
          if (!urlChanged) {
            path
          } else if (isAbsoluteUrl(path)) {
            finalResponseUrl
          } else {
            runCatching { java.net.URI(finalResponseUrl).path?.takeIf { it.isNotEmpty() } }
              .getOrNull() ?: path
          }
        val resolvedRouteKey = if (urlChanged) resolvedPath else path
        val stayedOnAppOrigin = hopAppBase == null || sameOrigin(finalResponseUrl, hopAppBase)
        return FetchOutcome(
          ResolvedRoute(
            resolvedPath,
            resolvedRouteKey,
            bytes,
            trusted,
            allowedRpc,
            ResolvedRoute.Source.SERVER,
            serverToken,
            finalUrl = finalResponseUrl,
          ),
          stayedOnAppOrigin = stayedOnAppOrigin && !hopInSession,
        )
      } finally {
        if (!streamed) conn.disconnect()
      }
    }
    return null
  }

  private fun resolveRedirectUrl(currentUrl: String, location: String): String? =
    try {
      val resolved = java.net.URL(java.net.URL(currentUrl), location).toString()
      if (urlSchemeOf(resolved) in setOf("http", "https")) resolved else null
    } catch (_: Exception) {
      null
    }

  /**
   * Reads `LayoutResponse.is_trusted` (field 18, varint) from a serialized `LayoutResponse`
   * envelope without decoding the visual tree or state delta. Honored only when the envelope
   * carries a `LayoutResponse` `lfh` (`lfh_...` / `lfh-...`) so a bare `UIScreen` payload is never
   * treated as trusted.
   */
  internal fun extractLayoutResponseIsTrusted(bytes: ByteArray): Boolean {
    var pos = 0
    val limit = bytes.size
    fun readVarint(): Long {
      var result = 0L
      var shift = 0
      while (pos < limit && shift < 64) {
        val b = bytes[pos++].toInt()
        result = result or ((b and 0x7F).toLong() shl shift)
        if ((b and 0x80) == 0) return result
        shift += 7
      }
      return -1L
    }
    var lfh = ""
    var rawIsTrusted = false
    while (pos < limit) {
      val tag = readVarint()
      if (tag <= 0L) return false
      val fieldNumber = (tag ushr 3).toInt()
      when ((tag and 0x07L).toInt()) {
        0 -> {
          val v = readVarint()
          if (v < 0L && pos >= limit) return false
          if (fieldNumber == 18) rawIsTrusted = (v != 0L)
        }
        1 -> {
          pos += 8
          if (pos > limit) return false
        }
        2 -> {
          val len = readVarint().toInt()
          if (len < 0 || pos + len > limit) return false
          if (fieldNumber == 1 && len > 0) {
            lfh = String(bytes, pos, len, Charsets.UTF_8)
          }
          pos += len
        }
        5 -> {
          pos += 4
          if (pos > limit) return false
        }
        else -> return false
      }
    }
    return rawIsTrusted && lfh.startsWith("lfh")
  }

  /** Whether [path] is not a plain relative path (it names a scheme, or is protocol-relative). */
  internal fun isAbsoluteUrl(path: String): Boolean = urlSchemeOf(path) != ""

  /** Whether [a] and [b] share scheme, host and port (default ports made explicit). */
  internal fun sameOrigin(a: String, b: String): Boolean {
    val oa = originOf(a) ?: return false
    return oa == originOf(b)
  }

  private fun originOf(url: String): String? {
    return try {
      val uri = java.net.URI(url.trim())
      val scheme = uri.scheme?.lowercase() ?: return null
      val host = uri.host?.lowercase() ?: return null
      if (uri.userInfo != null || host.isEmpty()) return null
      val port =
        when {
          uri.port != -1 -> uri.port
          scheme == "https" -> 443
          scheme == "http" -> 80
          else -> return null
        }
      "$scheme://$host:$port"
    } catch (_: java.net.URISyntaxException) {
      null
    }
  }
}

/**
 * Installs [route] in [viewportState] under the trust it came with. The viewport is untrusted while
 * the layout is swapped, so neither the old layout nor the new one ever runs under the other's
 * trust. The route's state replaces what the store held ([StateStore.resetRouteState]): it is the
 * layout's `initial_state` plus the state that arrives with the route, nothing left over.
 */
fun applyResolvedRoute(
  route: ResolvedRoute,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache? = null,
) {
  // The outgoing screen's live lifecycle scopes run their teardowns (on this thread) before its
  // store is reset, while its trust still holds (STATE_SEMANTICS.md §11.1).
  LifecycleScopes.leaveDetached(viewportState, stateStore, layoutCache)
  ScreenTimers.cancelAll(stateStore)
  viewportState.isTrusted = false
  viewportState.allowedRpc = emptyList()
  stateStore.setRouteTrusted(false)
  // A resolved-route install can cross trust on the same store; the outgoing
  // route's location stack/subscribers must not survive into the incoming route
  // (a pop there would deliver the previous route's search/state/title).
  RouterLocationRegistry.seedRoute(stateStore, route.path)
  RouterLocationRegistry.clear(stateStore)
  stateStore.resetRouteState()
  viewportState.restoreRouteTrust(
    AetherHostState.RouteTrust(route.isTrusted, route.allowedRpc, route.path)
  )
  stateStore.setRouteTrusted(viewportState.isTrusted)
  try {
    applySerializedLayout(route.layoutBytes, viewportState, stateStore, layoutCache)
  } catch (t: Throwable) {
    viewportState.isTrusted = false
    viewportState.allowedRpc = emptyList()
    stateStore.setRouteTrusted(false)
    throw t
  }
  viewportState.currentLayoutBytes = route.layoutBytes
}
