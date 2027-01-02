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

package com.google.aetherux.app

import android.content.Context
import androidx.compose.runtime.mutableStateOf
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.SseClient
import com.google.aetherux.render.StateStore

// Developer-host sessions: how an app built with `"app_kind": "dev_host"` and
// `sandbox.external_routes.trust: "per_origin"` (AetherUX) shows apps from other origins. Each
// origin gets a session of its own -- its own viewport and state store, no access to the host's
// installed routes or state -- and its routes are trusted only as far as its own server says and
// the developer allowed. Ordinary apps never create one: their policy never asks the host to.

/** An app from another [origin] a developer host opened at [url], in a session of its own. */
class OriginSession(
  val origin: String,
  val url: String,
  val trusted: Boolean,
  layoutCache: LayoutCache? = null,
) {
  val stateStore = StateStore().apply { bindPersistentStorage(layoutCache, "origin:$origin") }
  val viewportState =
    AetherHostState().apply {
      setStateStore(stateStore)
      serverBaseUrl = origin
      sessionOrigin = origin
      // Opened untrusted: no route in the session is trusted, whatever its server says.
      trustCeiling = trusted
      // Its own back/forward history, apart from the host's.
      navigationHistory = com.google.aetherux.render.NavigationHistory()
    }

  /** The route currently showing in this session, updated on navigation and used for hot reload. */
  val activePath = mutableStateOf(url)

  /** Whether its first layout is showing. */
  val ready = mutableStateOf(false)

  /** Live-reload stream connected to [origin]'s dev server while the session is open. */
  private var sseClient: SseClient? = null

  /**
   * Opens the dev-server SSE stream against [origin] (`/_aether/api/v1/subscribe`). Reload signals
   * call [onReloadRequested], and state pushes are gated by [viewportState]'s trust into this
   * session's [stateStore].
   */
  fun startLiveStream(
    clientVersion: String,
    onReloadRequested: () -> Unit,
    onEvent: ((event: String, data: String) -> Unit)? = null,
  ) {
    stopLiveStream()
    var hasConnectedBefore = false
    val liveStream =
      SseClient(
        baseUrl = origin,
        stateStore = stateStore,
        clientVersion = clientVersion,
        isTrusted = { viewportState.isTrusted },
        inSession = { true },
        appBaseUrl = { origin },
        onReloadRequested = onReloadRequested,
        onEvent = { event, data ->
          if (event == "connected") {
            // The initial layout is already loading; only a reconnect needs a refresh.
            if (hasConnectedBefore) onReloadRequested()
            hasConnectedBefore = true
          }
          onEvent?.invoke(event, data)
        },
      )
    sseClient = liveStream
    try {
      liveStream.connect()
    } catch (_: Exception) {}
  }

  fun stopLiveStream() {
    sseClient?.close()
    sseClient = null
  }

  fun close() {
    stopLiveStream()
    viewportState.close()
    stateStore.close()
  }
}

/**
 * The developer's answers, remembered per origin: whether to open it trusted, the dev server token
 * (`X-Aether-Token`) that answer is bound to, and whether it may use each sensitive capability.
 */
class OriginChoices(context: Context) {
  private val prefs = context.getSharedPreferences("aether_dev_host_origins", Context.MODE_PRIVATE)

  fun trust(origin: String): Boolean? = read("trust|$origin")

  fun setTrust(origin: String, trusted: Boolean) {
    prefs.edit().putBoolean("origin|$origin", true).putBoolean("trust|$origin", trusted).apply()
  }

  fun token(origin: String): String? = prefs.getString("token|$origin", null)

  fun setToken(origin: String, token: String) {
    prefs.edit().putBoolean("origin|$origin", true).putString("token|$origin", token).apply()
  }

  fun recordOrigin(origin: String) {
    prefs.edit().putBoolean("origin|$origin", true).apply()
  }

  fun consent(origin: String, capability: String): Boolean? = read("consent|$origin|$capability")

  fun setConsent(origin: String, capability: String, allowed: Boolean) =
    write("consent|$origin|$capability", allowed)

  /** Every origin that has been opened or remembered, so its persisted storage can be wiped. */
  fun rememberedOrigins(): Set<String> {
    val origins = mutableSetOf<String>()
    for (key in prefs.all.keys) {
      when {
        key.startsWith("origin|") -> origins.add(key.removePrefix("origin|"))
        key.startsWith("trust|") -> origins.add(key.removePrefix("trust|"))
        key.startsWith("token|") -> origins.add(key.removePrefix("token|"))
        key.startsWith("consent|") -> {
          val rest = key.removePrefix("consent|")
          val sep = rest.lastIndexOf('|')
          if (sep > 0) origins.add(rest.substring(0, sep))
        }
      }
    }
    return origins
  }

  /**
   * Forgets [origin]'s trust, paired server token, and capability consents (when a different server
   * answers on the same LAN address), while keeping [origin] in [rememberedOrigins] so a full reset
   * still wipes its persisted storage namespace.
   */
  fun forget(origin: String) {
    val editor = prefs.edit().remove("trust|$origin").remove("token|$origin")
    val consentPrefix = "consent|$origin|"
    for (key in prefs.all.keys) {
      if (key.startsWith(consentPrefix)) editor.remove(key)
    }
    editor.apply()
  }

  private fun read(key: String): Boolean? =
    if (prefs.contains(key)) prefs.getBoolean(key, false) else null

  private fun write(key: String, value: Boolean) = prefs.edit().putBoolean(key, value).apply()

  /** Forgets every answer, so each origin asks again the next time it opens. */
  fun clear() = prefs.edit().clear().apply()
}

/**
 * Strips a `?_aether_token=<token>` pairing parameter from [rawUrl], returning the clean route URL
 * and the non-empty token (or null when absent).
 */
fun extractPairingToken(rawUrl: String): Pair<String, String?> {
  val trimmed = rawUrl.trim()
  val hashIdx = trimmed.indexOf('#')
  val beforeHash = if (hashIdx >= 0) trimmed.substring(0, hashIdx) else trimmed
  val fragment = if (hashIdx >= 0) trimmed.substring(hashIdx) else ""
  val qIdx = beforeHash.indexOf('?')
  if (qIdx < 0) return trimmed to null
  val base = beforeHash.substring(0, qIdx)
  val rawQuery = beforeHash.substring(qIdx + 1)
  var token: String? = null
  var removed = false
  val kept = mutableListOf<String>()
  for (part in rawQuery.split('&')) {
    if (part.isEmpty()) continue
    val eq = part.indexOf('=')
    val rawKey = if (eq >= 0) part.substring(0, eq) else part
    val key =
      try {
        java.net.URLDecoder.decode(rawKey, "UTF-8")
      } catch (_: IllegalArgumentException) {
        rawKey
      }
    if (key == "_aether_token") {
      removed = true
      val rawVal = if (eq >= 0) part.substring(eq + 1) else ""
      val decoded =
        try {
          java.net.URLDecoder.decode(rawVal, "UTF-8").trim()
        } catch (_: IllegalArgumentException) {
          rawVal.trim()
        }
      if (decoded.isNotEmpty()) token = decoded
    } else {
      kept.add(part)
    }
  }
  if (!removed) return trimmed to null
  val rebuiltQuery = if (kept.isEmpty()) "" else "?${kept.joinToString("&")}"
  return "$base$rebuiltQuery$fragment" to token
}

/** The web home of AetherUX's open links (`tools/scaffolder.py` claims them for a dev host). */
const val OPEN_LINK_HOST = "aetherux.dev"

/** The custom scheme of AetherUX's open links: `aetherux://open?url=<url>&t=<token>`. */
const val OPEN_LINK_SCHEME = "aetherux"

/**
 * The parameters of an AetherUX open link, or null when [raw] is not one:
 * `https://aetherux.dev/open#url=<url>&t=<token>` (which a phone's camera can also open; the
 * parameters may also be a query) or `aetherux://open?url=<url>&t=<token>`.
 */
private fun openLinkParams(raw: String): String? {
  val trimmed = raw.trim()
  val lower = trimmed.lowercase()
  fun after(prefix: String): String? {
    if (!lower.startsWith(prefix)) return null
    val rest = trimmed.substring(prefix.length)
    return if (rest.isEmpty() || rest[0] in "/?#") rest.trimStart('/') else null
  }
  val rest =
    after("https://$OPEN_LINK_HOST/open") ?: after("$OPEN_LINK_SCHEME://open") ?: return null
  val hash = rest.indexOf('#')
  val query = if (rest.startsWith("?")) rest.substring(1).substringBefore('#') else ""
  val fragment = if (hash >= 0) rest.substring(hash + 1) else ""
  return fragment.ifEmpty { query }
}

/** Whether [raw] is an AetherUX open link (see [unwrapOpenLink]). */
fun isOpenLink(raw: String): Boolean = openLinkParams(raw) != null

/**
 * Unwraps an AetherUX open link to the dev server URL it carries, with its `t` (the server's
 * identity) as `?_aether_token=`, the way a plain QR code carries it. Done here, on the device:
 * opening one never asks aetherux.dev anything. Any other URL comes back unchanged; an open link
 * without an http(s) `url` that has a host is null, so it is dropped.
 */
fun unwrapOpenLink(raw: String): String? {
  val params = openLinkParams(raw) ?: return raw.trim()
  val values = mutableMapOf<String, String>()
  for (part in params.split('&')) {
    if (part.isEmpty()) continue
    val eq = part.indexOf('=')
    val key = decodeParam(if (eq >= 0) part.substring(0, eq) else part)
    if (key !in values) values[key] = decodeParam(if (eq >= 0) part.substring(eq + 1) else "")
  }
  val inner = values["url"]?.trim().orEmpty()
  val scheme = inner.substringBefore("://", "").lowercase()
  if (scheme != "http" && scheme != "https") return null
  val host =
    try {
      java.net.URI(inner).host
    } catch (_: Exception) {
      null
    }
  if (host.isNullOrEmpty()) return null
  val token = values["t"]?.trim().orEmpty()
  if (token.isEmpty()) return inner
  val hashIdx = inner.indexOf('#')
  val base = if (hashIdx >= 0) inner.substring(0, hashIdx) else inner
  val fragment = if (hashIdx >= 0) inner.substring(hashIdx) else ""
  val sep = if (base.contains('?')) "&" else "?"
  return "$base${sep}_aether_token=${java.net.URLEncoder.encode(token, "UTF-8")}$fragment"
}

private fun decodeParam(raw: String): String =
  try {
    java.net.URLDecoder.decode(raw, "UTF-8")
  } catch (_: IllegalArgumentException) {
    raw
  }

/**
 * [path] as an absolute URL on [origin]: unchanged when it already is an http(s) URL, otherwise
 * joined to [origin] with exactly one `/`.
 */
fun absoluteSessionUrl(origin: String, path: String): String =
  if (path.startsWith("http://") || path.startsWith("https://")) {
    path
  } else {
    origin.trimEnd('/') + if (path.startsWith("/")) path else "/$path"
  }

/** What [verifySessionServerToken] decided about a session layout response. */
enum class SessionServerCheck {
  /** Show it. */
  ACCEPTED,
  /** Another dev server answers at the origin now: forget it and ask again. */
  SERVER_CHANGED,
  /**
   * The origin is not an `aether dev` server (no `X-Aether-Token`), and the app's policy shows it
   * only as one ([com.google.aetherux.render.AppPolicy.requiresDevServer]): refuse it.
   */
  NOT_DEV_SERVER,
}

/**
 * Verifies or binds [origin]'s dev-server identity token (`X-Aether-Token`) on a session layout
 * response.
 *
 * Loopback origins are never gated. For non-loopback origins:
 * - With [requireDevServer], a response without a token is [SessionServerCheck.NOT_DEV_SERVER]: a
 *   developer host opens apps under development, not deployed ones. Anything remembered for an
 *   origin that answered as a dev server before is forgotten.
 * - If [originChoices] has no token recorded yet and the server sent [serverToken], binds it so
 *   future responses must come from the same dev server.
 * - If [originChoices] has a recorded token and [serverToken] differs (or is missing), forgets
 *   [origin]'s remembered trust, token, and capability consents and returns
 *   [SessionServerCheck.SERVER_CHANGED] so the host closes the session and asks again.
 */
fun verifySessionServerToken(
  origin: String,
  serverToken: String?,
  originChoices: OriginChoices,
  requireDevServer: Boolean = false,
): SessionServerCheck {
  if (isLoopbackOrigin(origin)) return SessionServerCheck.ACCEPTED
  val paired = originChoices.token(origin)
  if (requireDevServer && serverToken.isNullOrEmpty()) {
    if (paired != null) originChoices.forget(origin)
    return SessionServerCheck.NOT_DEV_SERVER
  }
  if (paired == null) {
    if (!serverToken.isNullOrEmpty()) {
      originChoices.setToken(origin, serverToken)
    }
    return SessionServerCheck.ACCEPTED
  }
  if (serverToken == paired) return SessionServerCheck.ACCEPTED
  originChoices.forget(origin)
  return SessionServerCheck.SERVER_CHANGED
}

/** A capability prompt waiting for the developer's answer. */
class ConsentRequest(val origin: String, val capability: String, val onResult: (Boolean) -> Unit)

/** `scheme://host:port` of an http(s) [url] (default port explicit), or null. */
fun originOf(url: String): String? =
  try {
    val uri = java.net.URI(url.trim())
    val scheme = uri.scheme?.lowercase()
    val host = uri.host?.lowercase()
    val port =
      when {
        uri.port != -1 -> uri.port
        scheme == "https" -> 443
        scheme == "http" -> 80
        else -> -1
      }
    if (scheme == null || host == null || port == -1 || uri.userInfo != null) null
    else "$scheme://$host:$port"
  } catch (_: java.net.URISyntaxException) {
    null
  }

/**
 * Whether [origin] is this device or the machine running its emulator: a developer's own dev
 * server, opened trusted without asking.
 */
fun isLoopbackOrigin(origin: String): Boolean {
  val host = origin.substringAfter("://").substringBeforeLast(':')
  return host == "10.0.2.2" || host == "127.0.0.1" || host == "localhost" || host == "[::1]"
}

/** How the capability prompt names [capability]. */
fun capabilityLabel(capability: String): String =
  when (capability) {
    com.google.aetherux.render.CapabilityConsent.CAPABILITY_CAMERA -> "use the camera"
    com.google.aetherux.render.CapabilityConsent.CAPABILITY_CLIPBOARD_READ -> "read the clipboard"
    com.google.aetherux.render.CapabilityConsent.CAPABILITY_LOCATION -> "use your location"
    else -> "use $capability"
  }
