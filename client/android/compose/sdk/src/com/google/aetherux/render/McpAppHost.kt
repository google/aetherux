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

import android.annotation.SuppressLint
import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.border
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.security.SecureRandom
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext

/**
 * MCP App embeds (`<McpApp>`, `UIScreen.mcp_app_embeds`) on Android: the host of contracts C3 / C4
 * of the MCP Apps plan, mirroring the web's `McpAppHost`
 * (`client/web/runtime/src/plugins/iframe.ts`).
 *
 * The core owns the embed table, CEL evaluation, the check of a resolver's answer and the whole
 * SEP-1865 JSON-RPC bridge state machine (`core/src/mcp_apps.rs`); this side keeps what needs the
 * platform. For each `NODE_TYPE_HTML` slot node (`UINode.mcp_app_slot` with role `SOLE` or
 * `HTML_CONTENT`) the host:
 * 1. resolves the embed's `ui://` URI through the app's `mcp.readResource` host function when one
 *    is registered (its answer is never trusted), else the Aether server's `GET
 *    /_aether/api/v1/mcp_apps/resolve` relative to the screen's URL, re-resolving when the URI's
 *    value changes and dropping a stale answer;
 * 2. writes the slot state `mcp_apps.<id>.status` (`loading` -> `ready` | `error`), `.format`,
 *    `.error` and `.kind`;
 * 3. runs the embed's `onLoad` / `onError` action and hands a failure to the nearest
 *    `ERROR_BOUNDARY` (as a failed `LAZY_VIEW` does); the boundary's reset remounts the slot, which
 *    resolves again;
 * 4. shows the app in a [WebView] with JavaScript only: no file or content access, no DOM storage,
 *    no third-party cookies, no popups, navigation kept to the document's origin, permissions only
 *    for a trusted embed's allow list, inline HTML with an opaque origin;
 * 5. bridges the app: a document-start shim routes the app's `window.parent.postMessage` (the page
 *    is top level, so `parent` is the page itself) to a [WebViewCompat.addWebMessageListener] port
 *    under a random name, tagged with a per-document token, and host messages arrive as `message`
 *    events whose data is JSON, never code.
 *
 * Everything that needs a [WebView], a network or the store goes through [McpAppHostDeps] and
 * [McpAppFrame], so [McpAppController]'s logic runs (and is tested) without either.
 */

/** `McpAppSlotRole` numbers (`protocol/layout.proto`). */
/** The thread MCP App resolutions (blocking HTTP or host-function calls) run on. */
private val mcpAppIoDispatcher =
  Executors.newCachedThreadPool { runnable ->
      Thread(runnable, "aether-mcp-app-io").apply { isDaemon = true }
    }
    .asCoroutineDispatcher()

internal const val MCP_APP_SLOT_ROLE_SOLE = 1
internal const val MCP_APP_SLOT_ROLE_HOST = 2
internal const val MCP_APP_SLOT_ROLE_HTML_CONTENT = 3
internal const val MCP_APP_SLOT_ROLE_AETHER_CONTENT = 4

/** The reserved, client-owned state prefix of the slot state. */
internal const val MCP_APPS_STATE_PREFIX = "mcp_apps."
/** How long a loaded app has to send `ui/initialize` (contract C3, kind `handshake`). */
internal const val MCP_APP_HANDSHAKE_TIMEOUT_MS = 10_000L
/** The host function an embedding app registers to resolve embeds itself. */
internal const val MCP_APP_READ_RESOURCE_FN = "mcp.readResource"
/** The frame's height before the app reports its own, in dp (the HTML `<iframe>` default). */
internal const val MCP_APP_PLACEHOLDER_HEIGHT_DP = 150f
/** The tallest frame an app may ask for, in dp (`mcp_apps::MCP_APP_MAX_HEIGHT`). */
internal const val MCP_APP_MAX_HEIGHT_DP = 20_000.0
/**
 * Maximum size of a native `.pb` MCP App payload fetched by URL (4 MiB, `MCP_APP_MAX_PB_BYTES`).
 */
internal const val MCP_APP_MAX_PB_BYTES = 4 shl 20

internal const val MCP_APP_STATUS_IDLE = "idle"
internal const val MCP_APP_STATUS_LOADING = "loading"
internal const val MCP_APP_STATUS_READY = "ready"
internal const val MCP_APP_STATUS_ERROR = "error"

internal const val MCP_APP_KIND_RESOLVE = "resolve"
internal const val MCP_APP_KIND_HANDSHAKE = "handshake"
internal const val MCP_APP_KIND_CRASHED = "crashed"
internal const val MCP_APP_KIND_RENDER = "render"

/** How an `HTML` or `LAZY_VIEW` node with [hasSlot] / [role] / [embedId] renders. */
internal enum class McpAppSlotMode {
  /** Not an embed's frame: the ordinary `HTML` or `LAZY_VIEW` node. */
  ORDINARY,
  /** The embed's frame ([McpAppHtmlSlot] or [McpAppAetherSlot]). */
  FRAME,
  /** The inactive format branch of a `HOST` container: renders nothing. */
  NOTHING,
}

/** Whether [id] is a valid embed id (`[A-Za-z0-9_-]+`, `mcp_apps::is_valid_embed_id`). */
internal fun isValidMcpAppEmbedId(id: String): Boolean =
  id.isNotEmpty() && id.all { it.isLetterOrDigit() && it.code < 0x80 || it == '_' || it == '-' }

/**
 * The [McpAppSlotMode] of an `HTML` node's `mcp_app_slot`, as the web's `frame_embed_id` decides.
 */
internal fun mcpAppSlotMode(hasSlot: Boolean, role: Int, embedId: String): McpAppSlotMode =
  when {
    !hasSlot -> McpAppSlotMode.ORDINARY
    role == MCP_APP_SLOT_ROLE_AETHER_CONTENT -> McpAppSlotMode.NOTHING
    (role == MCP_APP_SLOT_ROLE_SOLE || role == MCP_APP_SLOT_ROLE_HTML_CONTENT) &&
      isValidMcpAppEmbedId(embedId) -> McpAppSlotMode.FRAME
    else -> McpAppSlotMode.ORDINARY
  }

/** [mcpAppSlotMode] of an `HTML` [node], read through the generated slot accessors. */
internal fun mcpAppSlotMode(node: UpbNode, vp: Long): McpAppSlotMode {
  if (!node.isValid || !node.hasMcpAppSlot(vp)) return McpAppSlotMode.ORDINARY
  return mcpAppSlotMode(true, node.mcpAppSlotRole(vp), node.mcpAppSlotEmbedId(vp))
}

/** The [McpAppSlotMode] of a `LAZY_VIEW` node's `mcp_app_slot` (native `.pb` MCP App embeds). */
internal fun mcpAppLazySlotMode(hasSlot: Boolean, role: Int, embedId: String): McpAppSlotMode =
  when {
    !hasSlot -> McpAppSlotMode.ORDINARY
    role == MCP_APP_SLOT_ROLE_HTML_CONTENT -> McpAppSlotMode.NOTHING
    role == MCP_APP_SLOT_ROLE_SOLE || role == MCP_APP_SLOT_ROLE_AETHER_CONTENT ->
      if (isValidMcpAppEmbedId(embedId)) McpAppSlotMode.FRAME else McpAppSlotMode.NOTHING
    else -> McpAppSlotMode.ORDINARY
  }

/** [mcpAppLazySlotMode] of a `LAZY_VIEW` [node], read through the generated slot accessors. */
internal fun mcpAppLazySlotMode(node: UpbNode, vp: Long): McpAppSlotMode {
  if (!node.isValid || !node.hasMcpAppSlot(vp)) return McpAppSlotMode.ORDINARY
  return mcpAppLazySlotMode(true, node.mcpAppSlotRole(vp), node.mcpAppSlotEmbedId(vp))
}

/** One entry of `AetherHostState.mcpAppEmbeds`. */
internal data class McpAppEmbedInfo(val id: String, val server: String, val displayMode: String)

/** One queued `Aether.mcpApp.*` JSON-RPC request/notification drained from a guest `StateStore`. */
internal data class McpAppGuestRequest(val callbackId: String, val message: String)

/** A checked resolution (`mcp_apps::validate_resolution*`): what the slot mounts, or why not. */
internal data class McpAppResolution(
  val ok: Boolean,
  val format: String = "",
  val url: String = "",
  val html: String = "",
  val pbBytes: ByteArray = ByteArray(0),
  /** The permissions a trusted embed may use, `; `-separated Permissions-Policy names. */
  val allow: String = "",
  val trusted: Boolean = false,
  val prefersBorder: Boolean = false,
  val connectDomains: List<String> = emptyList(),
  val error: String = "",
  val kind: String = "",
) {
  override fun equals(other: Any?): Boolean {
    if (this === other) return true
    if (other !is McpAppResolution) return false
    return ok == other.ok &&
      format == other.format &&
      url == other.url &&
      html == other.html &&
      pbBytes.contentEquals(other.pbBytes) &&
      allow == other.allow &&
      trusted == other.trusted &&
      prefersBorder == other.prefersBorder &&
      connectDomains == other.connectDomains &&
      error == other.error &&
      kind == other.kind
  }

  override fun hashCode(): Int {
    var result = ok.hashCode()
    result = 31 * result + format.hashCode()
    result = 31 * result + url.hashCode()
    result = 31 * result + html.hashCode()
    result = 31 * result + pbBytes.contentHashCode()
    result = 31 * result + allow.hashCode()
    result = 31 * result + trusted.hashCode()
    result = 31 * result + prefersBorder.hashCode()
    result = 31 * result + connectDomains.hashCode()
    result = 31 * result + error.hashCode()
    result = 31 * result + kind.hashCode()
    return result
  }

  companion object {
    fun failure(error: String, kind: String) =
      McpAppResolution(ok = false, error = error, kind = kind)
  }
}

/** What to do with one message from an app (`mcp_apps::BridgeOutcome`). */
internal data class McpAppBridgeOutcome(
  val reply: String = "",
  val actions: List<ClientAction> = emptyList(),
  val toolCallId: String = "",
  val event: String = "",
  /** In dp; negative for none. */
  val height: Double = -1.0,
  val openUrl: String = "",
  val becameReady: Boolean = false,
)

/** Decoders of the cursor buffers of `core/src/mcp_apps.rs` (formats in its module docs). */
internal object McpAppCodec {
  /** `i32 count, count x { str id, str server, str display_mode }`. */
  fun decodeEmbeds(bytes: ByteArray?): List<McpAppEmbedInfo> =
    decode(bytes, emptyList()) { c, maxBytes ->
      val count = c.readInt().coerceIn(0, maxBytes / 12)
      List(count) { McpAppEmbedInfo(c.readString(), c.readString(), c.readString()) }
    }

  /** `i32 n, n x write_action`. */
  fun decodeActions(bytes: ByteArray?): List<ClientAction> =
    decode(bytes, emptyList()) { c, maxBytes -> readActions(c, maxBytes) }

  /** `bool ok, str url, str html, str allow, str error, str kind`. */
  fun decodeResolution(bytes: ByteArray?): McpAppResolution =
    decode(
      bytes,
      McpAppResolution.failure("The resolution could not be checked.", MCP_APP_KIND_RESOLVE),
    ) { c, _ ->
      McpAppResolution(
        ok = c.readBool(),
        url = c.readString(),
        html = c.readString(),
        allow = c.readString(),
        error = c.readString(),
        kind = c.readString(),
      )
    }

  /**
   * `bool ok, str format, str url, str html, bytes pb_bytes, str allow, bool trusted, bool
   * prefers_border, i32 n_connect, n_connect x str, str error, str kind`.
   */
  fun decodeResolutionWithAccept(bytes: ByteArray?): McpAppResolution =
    decode(
      bytes,
      McpAppResolution.failure("The resolution could not be checked.", MCP_APP_KIND_RESOLVE),
    ) { c, maxBytes ->
      val ok = c.readBool()
      val format = c.readString()
      val url = c.readString()
      val html = c.readString()
      val pbBytes = c.readBytes()
      val allow = c.readString()
      val trusted = c.readBool()
      val prefersBorder = c.readBool()
      val nConnect = c.readInt().coerceIn(0, maxBytes / 4)
      val connectDomains = List(nConnect) { c.readString() }
      val error = c.readString()
      val kind = c.readString()
      McpAppResolution(
        ok = ok,
        format = format,
        url = url,
        html = html,
        pbBytes = pbBytes,
        allow = allow,
        trusted = trusted,
        prefersBorder = prefersBorder,
        connectDomains = connectDomains,
        error = error,
        kind = kind,
      )
    }

  /** `i32 n, n x { str callback_id, str message }`. */
  fun decodeGuestRequests(bytes: ByteArray?): List<McpAppGuestRequest> =
    decode(bytes, emptyList()) { c, maxBytes ->
      val count = c.readInt().coerceIn(0, maxBytes / 8)
      List(count) { McpAppGuestRequest(c.readString(), c.readString()) }
    }

  /**
   * `str reply, i32 n, n x write_action, str tool_call_id, str event, f64 height, str open_url,
   * bool became_ready`.
   */
  fun decodeOutcome(bytes: ByteArray?): McpAppBridgeOutcome =
    decode(bytes, McpAppBridgeOutcome()) { c, maxBytes ->
      McpAppBridgeOutcome(
        reply = c.readString(),
        actions = readActions(c, maxBytes),
        toolCallId = c.readString(),
        event = c.readString(),
        height = c.readDouble(),
        openUrl = c.readString(),
        becameReady = c.readBool(),
      )
    }

  /** `i32 n, n x str message`. */
  fun decodeMessages(bytes: ByteArray?): List<String> =
    decode(bytes, emptyList()) { c, maxBytes ->
      List(c.readInt().coerceIn(0, maxBytes / 4)) { c.readString() }
    }

  private fun readActions(c: UpbBinaryCursor, maxBytes: Int): List<ClientAction> =
    List(c.readInt().coerceIn(0, maxBytes / 4)) { ClientProtocolDecoder.readAction(c) }

  private inline fun <T> decode(bytes: ByteArray?, empty: T, read: (UpbBinaryCursor, Int) -> T): T {
    if (bytes == null || bytes.isEmpty()) return empty
    return try {
      read(UpbBinaryCursor(bytes), bytes.size)
    } catch (e: RuntimeException) {
      Log.w("Malformed MCP App buffer from the core: ${e.message}")
      empty
    }
  }
}

/**
 * The document-start script of an embed's page: routes the app's `postMessage` to the native port
 * [portName], tagged with the document's [token]. The page is top level, so `window.parent` and
 * `window.top` are `window`, and replacing `window.postMessage` covers every way SEP-1865 apps post
 * to their host. Frames inside the page keep their own `postMessage`. [portName] and [token] are
 * generated hex, never page data.
 */
internal fun mcpAppShimScript(portName: String, token: String): String {
  require(portName.all { it.isLetterOrDigit() || it == '_' }) { "bad port name" }
  require(token.all { it.isLetterOrDigit() }) { "bad token" }
  return "(function(){" +
    "if(window.top!==window)return;" +
    "var port=window['$portName'];" +
    "if(!port)return;" +
    "try{delete window['$portName'];}catch(e){}" +
    "try{Object.defineProperty(window,'__AE_MCP_NATIVE_HOST__',{value:true," +
    "configurable:false,writable:false});}catch(e){window.__AE_MCP_NATIVE_HOST__=true;}" +
    "var send=function(m){var s;try{s=JSON.stringify(m);}catch(e){return;}" +
    "if(typeof s!=='string')return;port.postMessage('$token\\n'+s);};" +
    // Only JSON-RPC 2.0 objects go to the host; anything else is the page posting to itself.
    "var own=window.postMessage;" +
    "var post=function(m){if(m&&typeof m==='object'&&m.jsonrpc==='2.0'){send(m);return;}" +
    "return own.apply(window,arguments);};" +
    "try{Object.defineProperty(window,'postMessage',{value:post," +
    "configurable:false,writable:false});}catch(e){window.postMessage=post;}" +
    "})();"
}

/**
 * The script that delivers the JSON-RPC [message] to an embed's page as a `message` event from its
 * host (`source` is `window.parent`, the page itself), or null when [message] is not valid JSON.
 * The message is re-serialized from its parse ([canonicalJson]) with U+2028 / U+2029 escaped, so
 * nothing but data reaches the page, as [embedParamsScript] does.
 */
internal fun mcpAppDeliverScript(message: String): String? {
  val json = canonicalJson(message.trim()) ?: return null
  val safe = json.replace("\u2028", "\\u2028").replace("\u2029", "\\u2029")
  return "window.dispatchEvent(new MessageEvent('message',{data:$safe,source:window}));"
}

/** The Permissions-Policy names of an `allow` list (`mcp_apps::allow_list`). */
internal fun mcpAppAllowFeatures(allow: String): Set<String> =
  allow.split(';').map { it.trim() }.filter { it.isNotEmpty() }.toSet()

/**
 * The [PermissionRequest] resources an embed with [allow] may have: the camera and microphone when
 * its (trusted) allow list names them, nothing else.
 */
internal fun mcpAppGrantedResources(requested: Array<String>, allow: String): Array<String> {
  val features = mcpAppAllowFeatures(allow)
  return requested
    .filter {
      (it == PermissionRequest.RESOURCE_VIDEO_CAPTURE && "camera" in features) ||
        (it == PermissionRequest.RESOURCE_AUDIO_CAPTURE && "microphone" in features)
    }
    .toTypedArray()
}

/**
 * Configures [webView] for an embed with [allow] as close to `<iframe sandbox="allow-scripts">`
 * (never `allow-same-origin`) as a [WebView] goes: scripts on, no file or content access, no DOM
 * storage or databases, no popups, no mixed content, no third-party cookies; geolocation only when
 * a trusted embed's allow list names it.
 */
@SuppressLint("SetJavaScriptEnabled")
internal fun configureMcpAppWebView(webView: WebView, allow: String) {
  val features = mcpAppAllowFeatures(allow)
  with(webView.settings) {
    javaScriptEnabled = true
    javaScriptCanOpenWindowsAutomatically = false
    setSupportMultipleWindows(false)
    allowFileAccess = false
    allowContentAccess = false
    @Suppress("DEPRECATION")
    allowFileAccessFromFileURLs = false
    @Suppress("DEPRECATION")
    allowUniversalAccessFromFileURLs = false
    domStorageEnabled = false
    @Suppress("DEPRECATION")
    databaseEnabled = false
    setGeolocationEnabled("geolocation" in features)
    mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
    safeBrowsingEnabled = true
  }
  CookieManager.getInstance().setAcceptThirdPartyCookies(webView, false)
}

/**
 * Writes an embed's slot state in one batch: `status`, `format`, and `error` / `kind` (cleared when
 * null). The `mcp_apps.` prefix is client-owned, so it is written directly, as the `media.` keys
 * are.
 */
internal fun writeMcpAppSlotState(
  stateStore: StateStore,
  embedId: String,
  status: String,
  error: String?,
  kind: String?,
  format: String = "html",
) {
  val prefix = "$MCP_APPS_STATE_PREFIX$embedId."
  stateStore.beginBatch()
  try {
    stateStore.setState(prefix + "status", status)
    stateStore.setState(prefix + "format", format)
    if (error == null) stateStore.removeState(prefix + "error")
    else stateStore.setState(prefix + "error", error)
    if (kind == null) stateStore.removeState(prefix + "kind")
    else stateStore.setState(prefix + "kind", kind)
  } finally {
    stateStore.commitBatch()
  }
}

/**
 * Seeds the slot state of the screen's embeds that the store does not hold yet: `status =
 * "loading"`, and `format = "html"` when the embed explicitly requires HTML, else `"aether"` so an
 * `auto` `HOST` layout mounts its native `AETHER_CONTENT` branch first and hands off to
 * `HTML_CONTENT` only when the resolver returns HTML.
 */
internal fun seedMcpAppSlotState(viewportState: AetherHostState, stateStore: StateStore) {
  if (!viewportState.mcpAppHasEmbeds()) return
  for (embed in McpAppCodec.decodeEmbeds(viewportState.mcpAppEmbeds())) {
    if (!isValidMcpAppEmbedId(embed.id)) continue
    val initialFormat = if (viewportState.mcpAppAccept(embed.id) == "html") "html" else "aether"
    for ((field, value) in listOf("status" to MCP_APP_STATUS_LOADING, "format" to initialFormat)) {
      val key = "$MCP_APPS_STATE_PREFIX${embed.id}.$field"
      if (stateStore.getState(key).isNullOrEmpty()) stateStore.setState(key, value)
    }
  }
}

/**
 * Single-use handoff cache from an `auto` `AETHER_CONTENT` slot to its sibling `HTML_CONTENT` slot
 * when `/_aether/api/v1/mcp_apps/resolve?accept=aether,html` (or `mcp.readResource`) answers HTML,
 * avoiding a duplicate resolution request.
 */
internal object McpAppHandoffCache {
  private data class Entry(val uri: String, val resolution: McpAppResolution)

  private val map =
    Collections.synchronizedMap(WeakHashMap<AetherHostState, MutableMap<String, Entry>>())

  fun put(viewportState: AetherHostState, embedId: String, uri: String, r: McpAppResolution) {
    synchronized(map) {
      val inner = map.getOrPut(viewportState) { HashMap() }
      inner[embedId] = Entry(uri, r)
    }
  }

  fun consume(viewportState: AetherHostState, embedId: String, uri: String): McpAppResolution? {
    synchronized(map) {
      val inner = map[viewportState] ?: return null
      val entry = inner.remove(embedId) ?: return null
      if (inner.isEmpty()) map.remove(viewportState)
      return if (entry.uri == uri) entry.resolution else null
    }
  }
}

/**
 * Active native `.pb` MCP App guest handle registered for outbound `connectDomains` enforcement,
 * `InvokeHostFunction("callTool")` interception, external link interception, and `Aether.mcpApp.*`
 * outbox wakeup.
 */
internal class McpAppGuestHandle(
  val embedId: String,
  val guestStore: StateStore,
  val guestViewport: AetherHostState,
  val guestEngine: AotEngine,
  private val onWakeup: () -> Unit,
  private val onToolCall: (name: String, argumentsRaw: String) -> Unit,
  private val onOpenLink: (url: String) -> Unit,
) {
  fun notifyOutbox() = onWakeup()

  fun invokeToolCall(name: String, argumentsRaw: String) = onToolCall(name, argumentsRaw)

  fun openLink(url: String) = onOpenLink(url)
}

/** Process-wide registry of mounted native `.pb` MCP App guest stores and engines. */
internal object McpAppGuestRegistry {
  private val byStore = ConcurrentHashMap<StateStore, McpAppGuestHandle>()
  private val byEngine = ConcurrentHashMap<AotEngine, McpAppGuestHandle>()

  fun register(handle: McpAppGuestHandle) {
    byStore[handle.guestStore] = handle
    byEngine[handle.guestEngine] = handle
  }

  fun unregister(handle: McpAppGuestHandle) {
    byStore.remove(handle.guestStore, handle)
    byEngine.remove(handle.guestEngine, handle)
  }

  fun get(stateStore: StateStore): McpAppGuestHandle? = byStore[stateStore]

  fun isGuest(stateStore: StateStore): Boolean = byStore.containsKey(stateStore)

  fun notify(stateStore: StateStore) {
    byStore[stateStore]?.notifyOutbox()
  }

  fun notifyByEngine(engine: AotEngine) {
    byEngine[engine]?.notifyOutbox()
  }

  /**
   * Checks whether an outbound network call (`SERVER_ACTION`, `FETCH_RESOURCE`, declarative
   * resource, or `HTTP_FETCH` plugin) is permitted:
   * - For a mounted native `.pb` MCP App guest store, `guestStore.mcpAppIsConnectAllowed` enforces
   *   `connectDomains` (default-deny when untrusted and empty; unrestricted when trusted).
   * - For all other screens, delegates to the route's trust and `allowedRpc` path globbing.
   */
  fun isOutboundRpcAllowed(
    rawUrl: String,
    resolvedUrl: String?,
    viewportState: AetherHostState?,
    stateStore: StateStore,
  ): Boolean {
    if (byStore.containsKey(stateStore)) {
      val target =
        resolvedUrl ?: RuntimeEnv.resolve(rawUrl, viewportState?.serverBaseUrl) ?: return false
      return stateStore.mcpAppIsConnectAllowed(target)
    }
    val isTrusted = viewportState?.isTrusted ?: false
    return isTrusted || (viewportState?.isRpcAllowed(rawUrl) == true)
  }
}

/** Whether [node] already declares an explicit CSS/layout border on [vp]. */
internal fun nodeHasExplicitBorder(node: UpbNode, vp: Long): Boolean {
  if (!node.isValid || vp == 0L) return false
  val flags = node.renderFlags(vp)
  return (flags and RENDER_FLAG_STYLE_BORDER) != 0L
}

/** A pending operation that can be called off. */
internal fun interface McpAppCancellable {
  fun cancel()
}

/** What [McpAppController] needs from the viewport, the store, the network and the main thread. */
internal interface McpAppHostDeps {
  /** `AetherHostState.mcpAppUri`: the embed's current URI ("" for none). */
  fun uri(embedId: String): String

  /** `AetherHostState.mcpAppActions`, decoded. */
  fun actions(embedId: String, trigger: String, eventJson: String): List<ClientAction>

  /** `AetherHostState.mcpAppResetSession`: the teardown to post to the old document, or "". */
  fun resetSession(embedId: String): String

  /** `AetherHostState.mcpAppHandleMessage`, decoded, with the page's theme and client version. */
  fun handleMessage(embedId: String, message: String): McpAppBridgeOutcome

  /** `AetherHostState.mcpAppCompleteToolCall`. */
  fun completeToolCall(embedId: String, toolCallId: String, eventJson: String): String

  /** `AetherHostState.mcpAppPendingNotifications`, decoded, with the page's theme. */
  fun pendingNotifications(embedId: String): List<String>

  /** Resolves [uri] off the main thread and calls [done] on it (unless cancelled). */
  fun resolve(
    server: String,
    uri: String,
    embedId: String,
    done: (McpAppResolution) -> Unit,
  ): McpAppCancellable

  /** [writeMcpAppSlotState]. */
  fun writeSlotState(embedId: String, status: String, error: String?, kind: String?)

  /** Runs [action] through the normal dispatcher, synchronously. */
  fun dispatch(action: ClientAction, actionKey: String)

  /** Opens an http(s) [url] outside the app. */
  fun openUrl(url: String)

  /** Shows the nearest `ERROR_BOUNDARY`'s fallback; false when the slot has none. */
  fun markErrorBoundary(): Boolean

  /** Runs [block] on the main thread after [delayMs]. */
  fun schedule(delayMs: Long, block: () -> Unit): McpAppCancellable

  /**
   * Holds the nearest `SUSPENSE` pending ([pending]) or settles this slot's hold on it: the embed's
   * first resolution is a suspension source (README §7 rule 4d).
   */
  fun markSuspense(pending: Boolean) {}

  /** Consumes an `auto` handoff resolution already fetched for [embedId] and [uri], if any. */
  fun consumeHandoff(embedId: String, uri: String): McpAppResolution? = null

  /** Hands off an `auto` resolution that negotiated `"aether"` to the sibling `.pb` slot. */
  fun handoffToAether(embedId: String, uri: String, resolution: McpAppResolution): Boolean = false
}

/** The web view showing one embed document, as [McpAppController] talks to it. */
internal interface McpAppFrame {
  /** Runs [script] in the document's main frame. */
  fun evaluate(script: String)
}

/** One document an embed's web view loads: [url], or [html] with an opaque origin. */
internal class McpAppDocument(
  val generation: Int,
  val url: String,
  val html: String,
  val allow: String,
  val prefersBorder: Boolean = false,
)

/**
 * One embed slot: resolution, slot state, lifecycle actions, the document its frame loads and the
 * host side of the bridge. Call everything on the main thread.
 */
internal class McpAppController(
  val embedId: String,
  val server: String,
  private val deps: McpAppHostDeps,
) {
  /** [MCP_APP_STATUS_IDLE], `loading`, `ready` or `error`. */
  var status: String = MCP_APP_STATUS_IDLE
    private set

  /** The document the frame should show; null while resolving, after a failure or disposal. */
  var document: McpAppDocument? by mutableStateOf(null)
    private set

  /** The frame's height, from `ui/notifications/size-changed`. */
  var heightDp: Float by mutableFloatStateOf(MCP_APP_PLACEHOLDER_HEIGHT_DP)
    private set

  /** The web view showing [document], once it exists. */
  var frame: McpAppFrame? = null

  private var uri: String? = null
  /** Bumped by every resolution, failure and disposal; stale answers are dropped. */
  private var generation = 0
  private var resolving: McpAppCancellable? = null
  private var handshakeTimer: McpAppCancellable? = null
  private var initialized = false
  private var ready = false
  private var disposed = false
  private var syncing = false
  private var resync = false
  /** Whether a resolution finished (or failed) once: later ones suspend nothing. */
  private var settledOnce = false

  /**
   * Brings the embed up to date: resolves on first use and whenever its URI's value changed, and
   * otherwise posts the notifications a ready app has not seen. Call after every state change.
   */
  fun sync() {
    if (disposed) return
    if (syncing) {
      resync = true
      return
    }
    syncing = true
    try {
      for (pass in 0 until MAX_SYNC_PASSES) {
        resync = false
        val current = deps.uri(embedId)
        if (status == MCP_APP_STATUS_IDLE || current != uri) {
          resolve(current)
        } else if (ready) {
          postPendingNotifications()
        }
        if (!resync || disposed) break
      }
    } finally {
      syncing = false
    }
  }

  /** The slot left the composition: tears the app down and drops every answer still to come. */
  fun dispose() {
    if (disposed) return
    unload()
    generation++
    disposed = true
    document = null
    frame = null
    deps.markSuspense(false)
  }

  private fun resolve(next: String) {
    unload()
    val gen = ++generation
    uri = next
    status = MCP_APP_STATUS_LOADING
    document = null
    deps.writeSlotState(embedId, MCP_APP_STATUS_LOADING, null, null)
    if (!settledOnce) deps.markSuspense(true)
    if (!next.startsWith("ui://")) {
      fail(
        gen,
        if (next.isEmpty()) "The embed has no resource URI." else "Not a ui:// resource URI: $next",
        MCP_APP_KIND_RESOLVE,
      )
      return
    }
    val handoff = deps.consumeHandoff(embedId, next)
    if (handoff != null) {
      if (handoff.ok) {
        if (handoff.format == "aether" && deps.handoffToAether(embedId, next, handoff)) {
          deps.markSuspense(false)
          return
        }
        load(gen, handoff)
      } else {
        fail(gen, handoff.error, handoff.kind.ifEmpty { MCP_APP_KIND_RESOLVE })
      }
      return
    }
    val pending =
      deps.resolve(server, next, embedId) done@{ r ->
        if (gen != generation || disposed) return@done
        resolving = null
        if (r.ok) {
          if (r.format == "aether" && deps.handoffToAether(embedId, next, r)) {
            deps.markSuspense(false)
            return@done
          }
          load(gen, r)
        } else {
          fail(gen, r.error, r.kind.ifEmpty { MCP_APP_KIND_RESOLVE })
        }
      }
    if (gen == generation && status == MCP_APP_STATUS_LOADING) resolving = pending
  }

  private fun load(gen: Int, r: McpAppResolution) {
    initialized = false
    ready = false
    document = McpAppDocument(gen, r.url, r.html, r.allow, r.prefersBorder)
    status = MCP_APP_STATUS_READY
    deps.writeSlotState(embedId, MCP_APP_STATUS_READY, null, null)
    settledOnce = true
    deps.markSuspense(false)
    runLifecycle(TRIGGER_ON_LOAD, Json.stringify(mapOf("format" to "html")))
  }

  private fun fail(gen: Int, message: String, kind: String) {
    if (gen != generation || disposed) return
    unload()
    generation++
    status = MCP_APP_STATUS_ERROR
    document = null
    deps.writeSlotState(embedId, MCP_APP_STATUS_ERROR, message, kind)
    settledOnce = true
    deps.markSuspense(false)
    runLifecycle(TRIGGER_ON_ERROR, Json.stringify(mapOf("error" to message, "kind" to kind)))
    // The message can carry server-authored text, so it is traced only.
    Log.v { "MCP App embed $embedId failed ($kind): $message" }
    if (!deps.markErrorBoundary()) {
      Log.w(
        "MCP App embed $embedId failed ($kind). Wrap it in an <ErrorBoundary> to show a fallback."
      )
    }
  }

  /** Stops talking to the current document: its teardown first, if its session was live. */
  private fun unload() {
    val teardown = deps.resetSession(embedId)
    if (teardown.isNotEmpty()) post(teardown)
    handshakeTimer?.cancel()
    handshakeTimer = null
    resolving?.cancel()
    resolving = null
    initialized = false
    ready = false
  }

  /** [doc] finished loading: the app has [MCP_APP_HANDSHAKE_TIMEOUT_MS] to send `ui/initialize`. */
  fun onPageFinished(doc: McpAppDocument) {
    if (disposed || doc !== document || initialized || handshakeTimer != null) return
    val gen = generation
    handshakeTimer =
      deps.schedule(MCP_APP_HANDSHAKE_TIMEOUT_MS) {
        handshakeTimer = null
        if (gen == generation && !initialized) {
          fail(
            gen,
            "The app did not send ui/initialize within ${MCP_APP_HANDSHAKE_TIMEOUT_MS / 1000} s.",
            MCP_APP_KIND_HANDSHAKE,
          )
        }
      }
  }

  /**
   * The frame starts a new document of its own (a same-origin navigation, a reload): the bridge
   * session starts over, after posting the old document its teardown when [teardown] (it is still
   * there).
   */
  fun onDocumentReplaced(doc: McpAppDocument, teardown: Boolean) {
    if (disposed || doc !== document) return
    val message = deps.resetSession(embedId)
    if (teardown && message.isNotEmpty()) post(message)
    handshakeTimer?.cancel()
    handshakeTimer = null
    initialized = false
    ready = false
  }

  /** The web view's renderer process went away (`onRenderProcessGone`). */
  fun onRenderProcessGone(doc: McpAppDocument) {
    if (disposed || doc !== document) return
    frame = null
    fail(generation, "The app's web view process went away.", MCP_APP_KIND_CRASHED)
  }

  /** The device's WebView lacks what the bridge needs. */
  fun onUnsupported(doc: McpAppDocument) {
    if (disposed || doc !== document) return
    frame = null
    fail(
      generation,
      "This device's WebView cannot host MCP Apps (it needs WebMessageListener and " +
        "document-start scripts).",
      MCP_APP_KIND_RENDER,
    )
  }

  /** One message ([message], JSON) from [doc]'s app, already checked to be its main frame's. */
  fun onMessage(doc: McpAppDocument, message: String) {
    if (disposed || doc !== document || status != MCP_APP_STATUS_READY) return
    val gen = generation
    val outcome = deps.handleMessage(embedId, message)
    if (!initialized && outcome.reply.isNotEmpty() && isInitializeRequest(message)) {
      initialized = true
      handshakeTimer?.cancel()
      handshakeTimer = null
    }
    if (outcome.reply.isNotEmpty()) post(outcome.reply)
    for ((i, action) in outcome.actions.withIndex()) {
      // An action may replace or tear down the embed; its document then hears nothing more.
      if (gen != generation || disposed) return
      dispatch(action, "mcp:$embedId:${action.trigger}:$i")
    }
    if (gen != generation || disposed) return
    if (outcome.toolCallId.isNotEmpty()) {
      post(deps.completeToolCall(embedId, outcome.toolCallId, outcome.event))
    }
    if (outcome.height >= 0) {
      heightDp = outcome.height.coerceIn(0.0, MCP_APP_MAX_HEIGHT_DP).toFloat()
    }
    if (outcome.openUrl.isNotEmpty()) deps.openUrl(outcome.openUrl)
    if (outcome.becameReady) ready = true
    if (ready && (outcome.becameReady || outcome.actions.isNotEmpty())) postPendingNotifications()
  }

  private fun postPendingNotifications() {
    for (m in deps.pendingNotifications(embedId)) post(m)
  }

  private fun runLifecycle(trigger: String, eventJson: String) {
    for ((i, action) in deps.actions(embedId, trigger, eventJson).withIndex()) {
      dispatch(action, "mcp:$embedId:$trigger:$i")
    }
  }

  private fun dispatch(action: ClientAction, key: String) {
    try {
      deps.dispatch(action, key)
    } catch (e: Exception) {
      // A host handler's failure is the host's own error, not the embed's (plan §4.6).
      Log.e("MCP App action failed", e)
    }
  }

  private fun post(message: String) {
    val f = frame ?: return
    val script = mcpAppDeliverScript(message) ?: return
    try {
      f.evaluate(script)
    } catch (e: RuntimeException) {
      Log.w("Could not post to MCP App embed $embedId: ${e.message}")
    }
  }

  private companion object {
    const val MAX_SYNC_PASSES = 4
    const val TRIGGER_ON_LOAD = "onLoad"
    const val TRIGGER_ON_ERROR = "onError"

    fun isInitializeRequest(message: String): Boolean {
      val m = Json.parseObject(message) ?: return false
      return m["method"] == "ui/initialize" && m["id"] != null
    }
  }
}

/** Test hook for the resolver's HTTP request, as [LazyViewHttp] is for lazy views. */
internal object McpAppHttp {
  /** Replaces the real opener while non-null. Test-only. */
  @Volatile var opener: ((url: String) -> java.net.HttpURLConnection)? = null

  /** The largest resolver answer read (inline HTML included). */
  const val MAX_BODY_BYTES = 8 shl 20

  private const val TIMEOUT_MS = 10_000

  /**
   * GETs [url] as JSON; returns its status and body (the error body for a non-2xx status). The
   * request carries the user's credentials exactly when a route request to [appBaseUrl] would
   * (`Auth.openAuthorized`, `AuthRequestKind.ROUTE`), as the web resolver call is same-origin.
   */
  fun get(
    url: String,
    appBaseUrl: String? = null,
    trusted: Boolean = false,
    inSession: Boolean = false,
  ): Pair<Int, String> {
    val (status, bytes) =
      getRaw(
        url = url,
        acceptHeader = "application/json",
        maxBytes = MAX_BODY_BYTES,
        appBaseUrl = appBaseUrl,
        trusted = trusted,
        inSession = inSession,
      )
    return status to String(bytes, Charsets.UTF_8)
  }

  /**
   * GETs a native `.pb` MCP App layout payload at [url], bounded to [maxBytes] (4 MiB by default).
   */
  fun getBytes(
    url: String,
    appBaseUrl: String? = null,
    trusted: Boolean = false,
    maxBytes: Int = MCP_APP_MAX_PB_BYTES,
    inSession: Boolean = false,
  ): Pair<Int, ByteArray> =
    getRaw(
      url = url,
      acceptHeader = "application/x-protobuf, application/octet-stream",
      maxBytes = maxBytes,
      appBaseUrl = appBaseUrl,
      trusted = trusted,
      includeAssetHeaders = true,
      inSession = inSession,
    )

  private fun getRaw(
    url: String,
    acceptHeader: String,
    maxBytes: Int,
    appBaseUrl: String?,
    trusted: Boolean,
    includeAssetHeaders: Boolean = false,
    inSession: Boolean = false,
  ): Pair<Int, ByteArray> {
    val conn =
      Auth.openAuthorized(
        url = url,
        kind = AuthRequestKind.ROUTE,
        appBaseUrl = appBaseUrl,
        trusted = trusted,
        inSession = inSession,
        open = {
          (opener?.invoke(url)
              ?: (java.net.URL(url).openConnection() as java.net.HttpURLConnection))
            .apply {
              connectTimeout = TIMEOUT_MS
              readTimeout = TIMEOUT_MS
              requestMethod = "GET"
              useCaches = false
              if (!trusted || inSession) instanceFollowRedirects = false
              setRequestProperty("Accept", acceptHeader)
              setRequestProperty("Accept-Language", resolveAcceptLanguageHeader())
              setRequestProperty("X-Aether-Client", "native")
              if (includeAssetHeaders) {
                for ((hk, hv) in LayoutCache.nativeAssetHeaders()) {
                  setRequestProperty(hk, hv)
                }
              }
            }
        },
      )
    try {
      val status = conn.responseCode
      val stream = if (status in 200..299) conn.inputStream else conn.errorStream
      val body = stream?.use { readBoundedBytes(it, maxBytes) } ?: ByteArray(0)
      return status to body
    } finally {
      conn.disconnect()
    }
  }

  private fun readBoundedBytes(input: java.io.InputStream, maxBytes: Int): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buf = ByteArray(8192)
    while (true) {
      val n = input.read(buf)
      if (n < 0) break
      if (out.size() + n > maxBytes) throw java.io.IOException("MCP App payload too large")
      out.write(buf, 0, n)
    }
    return out.toByteArray()
  }
}

internal fun mcpAppAcceptJsonArray(accept: String): String {
  val tokens = accept.split(',').map { it.trim() }.filter { it.isNotEmpty() }
  if (tokens.isEmpty()) return "[\"html\"]"
  return Json.stringify(tokens)
}

/**
 * Resolves embeds of a screen loaded from [baseUrl] (contract C3): through the app's
 * `mcp.readResource` host function when registered (called with `server`, `uri`, `accept` (JSON
 * array, e.g. `["html"]` or `["aether","html"]`) and `embedId` as args; its returned bytes are the
 * C2 resolve JSON as UTF-8, never trusted), else the Aether server's resolver. Blocking: call off
 * the main thread.
 */
internal class McpAppResolver(
  private val baseUrl: () -> String,
  private val isTrusted: () -> Boolean,
  private val inSession: () -> Boolean = { false },
) {
  fun resolve(
    server: String,
    uri: String,
    embedId: String,
    accept: String = "html",
  ): McpAppResolution {
    val base = baseUrl()
    val normalizedAccept = accept.ifEmpty { "html" }
    val trusted = isTrusted()
    val isolated = inSession()
    if (!isolated && HostFunctionRegistry.isCallable(MCP_APP_READ_RESOURCE_FN, trusted)) {
      val call =
        HostFunctionCall(
          functionId = MCP_APP_READ_RESOURCE_FN,
          instanceId = embedId,
          args =
            mapOf(
              "server" to server,
              "uri" to uri,
              "accept" to mcpAppAcceptJsonArray(normalizedAccept),
              "embedId" to embedId,
            ),
          payload = ByteArray(0),
          payloadType = "",
        )
      val body = HostFunctionRegistry.invoke(call, trusted)?.toString(Charsets.UTF_8)
      return McpAppCodec.decodeResolutionWithAccept(
        AetherHostState.mcpAppValidateResolutionWithAccept(
          body.orEmpty(),
          200,
          base,
          true,
          normalizedAccept,
        )
      )
    }
    val url = AetherHostState.mcpAppResolveRequestUrlWithAccept(base, uri, server, normalizedAccept)
    if (url.isEmpty()) {
      return McpAppResolution.failure(
        "No resolver is available for this screen.",
        MCP_APP_KIND_RESOLVE,
      )
    }
    val (status, body) =
      try {
        McpAppHttp.get(url, base, trusted, inSession = isolated)
      } catch (e: java.io.IOException) {
        Log.v { "MCP App resolution of $uri failed: ${e.message}" }
        return McpAppResolution.failure("The resolver could not be reached.", MCP_APP_KIND_RESOLVE)
      }
    return McpAppCodec.decodeResolutionWithAccept(
      AetherHostState.mcpAppValidateResolutionWithAccept(
        body,
        status,
        base,
        false,
        normalizedAccept,
      )
    )
  }
}

/** The URL [viewportState]'s screen was loaded from, to resolve against; "" when unknown. */
internal fun mcpAppScreenBaseUrl(viewportState: AetherHostState): String {
  val configured =
    viewportState.serverBaseUrl.ifEmpty { viewportState.sessionOrigin?.ifEmpty { null } }
  val route = viewportState.currentRoute.trim().trimStart('/')
  val url =
    if (route.isEmpty()) RuntimeEnv.baseUrlOrNull(configured)?.let { "$it/" }
    else if (viewportState.sessionOrigin != null) {
      RuntimeEnv.resolve(LayoutCache.routeUrl(route, ""), configured)
    } else {
      RuntimeEnv.resolveRoute(route, configured)
    }
  return url.orEmpty()
}

/** [McpAppHostDeps] over a viewport, its store and the main thread. */
internal class ViewportMcpAppDeps(
  private val viewportState: AetherHostState,
  private val stateStore: StateStore,
  private val scope: CoroutineScope,
  private val theme: () -> String,
  private val dispatcher: (ClientAction, String) -> Unit,
  private val boundary: () -> Boolean,
  private val opener: (String) -> Unit,
  private val onStateChanged: (() -> Unit)?,
  private val suspense: (Boolean) -> Unit = {},
  private val resolver: McpAppResolver =
    McpAppResolver(
      { mcpAppScreenBaseUrl(viewportState) },
      { viewportState.isTrusted },
      { viewportState.sessionOrigin != null || McpAppGuestRegistry.isGuest(stateStore) },
    ),
) : McpAppHostDeps {
  private val main = Handler(Looper.getMainLooper())

  override fun uri(embedId: String) = viewportState.mcpAppUri(embedId, stateStore)

  override fun actions(embedId: String, trigger: String, eventJson: String) =
    McpAppCodec.decodeActions(viewportState.mcpAppActions(embedId, trigger, eventJson))

  override fun resetSession(embedId: String) = viewportState.mcpAppResetSession(embedId)

  override fun handleMessage(embedId: String, message: String) =
    McpAppCodec.decodeOutcome(
      viewportState.mcpAppHandleMessage(embedId, message, theme(), RouteResolver.clientVersion)
    )

  override fun completeToolCall(embedId: String, toolCallId: String, eventJson: String) =
    viewportState.mcpAppCompleteToolCall(embedId, stateStore, toolCallId, eventJson)

  override fun pendingNotifications(embedId: String) =
    McpAppCodec.decodeMessages(
      viewportState.mcpAppPendingNotifications(embedId, stateStore, theme())
    )

  override fun resolve(
    server: String,
    uri: String,
    embedId: String,
    done: (McpAppResolution) -> Unit,
  ): McpAppCancellable {
    // Launched on [scope] (the composition's, on the main thread), so [done] runs there; the
    // blocking request runs on the host's own I/O thread.
    val accept = viewportState.mcpAppAccept(embedId).ifEmpty { "html" }
    val job = scope.launch {
      val r =
        withContext(mcpAppIoDispatcher) {
          try {
            resolver.resolve(server, uri, embedId, accept)
          } catch (e: RuntimeException) {
            Log.v { "MCP App resolution of $uri threw: ${e.message}" }
            McpAppResolution.failure("The embed could not be resolved.", MCP_APP_KIND_RESOLVE)
          }
        }
      done(r)
    }
    return McpAppCancellable { job.cancel() }
  }

  override fun consumeHandoff(embedId: String, uri: String): McpAppResolution? =
    McpAppHandoffCache.consume(viewportState, embedId, uri)

  override fun handoffToAether(
    embedId: String,
    uri: String,
    resolution: McpAppResolution,
  ): Boolean {
    if (viewportState.mcpAppAccept(embedId) != "aether,html") return false
    McpAppHandoffCache.put(viewportState, embedId, uri, resolution)
    writeMcpAppSlotState(stateStore, embedId, MCP_APP_STATUS_LOADING, null, null, format = "aether")
    onStateChanged?.invoke()
    return true
  }

  override fun writeSlotState(embedId: String, status: String, error: String?, kind: String?) {
    writeMcpAppSlotState(stateStore, embedId, status, error, kind)
    onStateChanged?.invoke()
  }

  override fun dispatch(action: ClientAction, actionKey: String) = dispatcher(action, actionKey)

  override fun openUrl(url: String) = opener(url)

  override fun markErrorBoundary(): Boolean = boundary()

  override fun markSuspense(pending: Boolean) = suspense(pending)

  override fun schedule(delayMs: Long, block: () -> Unit): McpAppCancellable {
    val r = Runnable { block() }
    main.postDelayed(r, delayMs)
    return McpAppCancellable { main.removeCallbacks(r) }
  }
}

/** Calls [onChange] on the main thread after state changes, coalesced to one call per loop turn. */
private class McpAppStateWatcher(private val onChange: () -> Unit) :
  StateStore.StateChangeListener {
  private val main = Handler(Looper.getMainLooper())
  private val scheduled = AtomicBoolean(false)
  private val tick = Runnable {
    scheduled.set(false)
    onChange()
  }

  override fun onStateChanged(key: String, value: String) {
    if (scheduled.compareAndSet(false, true)) main.post(tick)
  }

  fun cancel() {
    main.removeCallbacks(tick)
  }
}

private val mcpAppRandom = SecureRandom()

private fun randomHex(bytes: Int): String {
  val b = ByteArray(bytes)
  mcpAppRandom.nextBytes(b)
  return b.joinToString("") { "%02x".format(it.toInt() and 0xFF) }
}

/** The http(s) origin (`scheme://host[:port]`) of [url], or null. */
internal fun mcpAppHttpOrigin(url: String?): String? {
  if (url.isNullOrEmpty()) return null
  val u =
    try {
      Uri.parse(url)
    } catch (e: RuntimeException) {
      return null
    }
  val scheme = u.scheme?.lowercase() ?: return null
  if (scheme != "http" && scheme != "https") return null
  val host = u.host?.lowercase()?.ifEmpty { null } ?: return null
  val port = u.port
  return if (port >= 0) "$scheme://$host:$port" else "$scheme://$host"
}

/**
 * The [WebView] of one embed document [doc]: sandboxed ([configureMcpAppWebView]), bridged through
 * a randomly named [WebViewCompat.addWebMessageListener] port and a document-start shim
 * ([mcpAppShimScript]) whose token changes with every document, so a message counts only when it
 * comes from the main frame of the document currently loaded.
 */
@SuppressLint("RequiresFeature")
internal class McpAppWebFrame(
  context: Context,
  private val controller: McpAppController,
  private val doc: McpAppDocument,
  private val openExternal: (String) -> Unit,
) : McpAppFrame {
  val webView = WebView(context)
  private val main = Handler(Looper.getMainLooper())
  private val portName = "__aeMcp" + randomHex(8)
  private var token = ""
  private var shim: ScriptHandler? = null
  private var expectingStart = false
  private var origin: String? = mcpAppHttpOrigin(doc.url)
  private var destroyed = false

  private val client =
    object : WebViewClient() {
      override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
        if (!request.isForMainFrame) return false
        val target = request.url?.toString().orEmpty()
        val targetOrigin = mcpAppHttpOrigin(target)
        // The redirects of a navigation the host started or allowed.
        if (request.isRedirect && expectingStart) return false
        if (targetOrigin != null && targetOrigin == origin) {
          controller.onDocumentReplaced(doc, teardown = true)
          rotateToken()
          return false
        }
        // Away from the document's origin: links open outside the app, nothing else navigates.
        if (targetOrigin != null && request.hasGesture()) openExternal(target)
        return true
      }

      override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
        if (destroyed) return
        if (!expectingStart) controller.onDocumentReplaced(doc, teardown = false)
        expectingStart = false
        if (doc.url.isNotEmpty()) origin = mcpAppHttpOrigin(url) ?: origin
      }

      override fun onPageFinished(view: WebView, url: String?) {
        if (!destroyed) controller.onPageFinished(doc)
      }

      override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        destroyed = true
        main.post { controller.onRenderProcessGone(doc) }
        return true
      }
    }

  private val chrome =
    object : WebChromeClient() {
      override fun onPermissionRequest(request: PermissionRequest) {
        val granted = mcpAppGrantedResources(request.resources, doc.allow)
        if (granted.isEmpty()) request.deny() else request.grant(granted)
      }

      override fun onGeolocationPermissionsShowPrompt(
        origin: String?,
        callback: GeolocationPermissions.Callback?,
      ) {
        callback?.invoke(origin, "geolocation" in mcpAppAllowFeatures(doc.allow), false)
      }
    }

  /** Configures the web view, installs the bridge and loads [doc]. */
  fun start() {
    webView.tag = this
    configureMcpAppWebView(webView, doc.allow)
    webView.webViewClient = client
    webView.webChromeClient = chrome
    if (
      !WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER) ||
        !WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
    ) {
      main.post { controller.onUnsupported(doc) }
      return
    }
    WebViewCompat.addWebMessageListener(webView, portName, setOf("*")) {
      _,
      message,
      _,
      isMainFrame,
      _ ->
      onPost(message.data, isMainFrame)
    }
    rotateToken()
    if (doc.url.isNotEmpty()) {
      webView.loadUrl(doc.url)
    } else {
      // A null base gives the document an opaque origin, like `srcdoc` in a sandboxed frame.
      webView.loadDataWithBaseURL(null, doc.html, "text/html", "utf-8", null)
    }
  }

  private fun rotateToken() {
    token = randomHex(16)
    shim?.remove()
    shim =
      WebViewCompat.addDocumentStartJavaScript(
        webView,
        mcpAppShimScript(portName, token),
        setOf("*"),
      )
    expectingStart = true
  }

  private fun onPost(data: String?, isMainFrame: Boolean) {
    if (destroyed || !isMainFrame || data == null) return
    val sep = data.indexOf('\n')
    if (sep <= 0 || data.substring(0, sep) != token) return
    controller.onMessage(doc, data.substring(sep + 1))
  }

  override fun evaluate(script: String) {
    if (!destroyed) webView.evaluateJavascript(script, null)
  }

  /** Releases the web view (it must not be used afterwards). */
  fun destroy() {
    val crashed = destroyed
    destroyed = true
    if (!crashed) {
      shim?.remove()
      webView.stopLoading()
    }
    shim = null
    webView.destroy()
  }
}

/**
 * Renders an embed's frame for the `HTML` slot [node] of [embedId]: an empty box of the frame's
 * height while the embed resolves or after it failed, the app's [WebView] once it is ready.
 */
@Composable
internal fun McpAppHtmlSlot(
  node: UpbNode,
  layoutModifier: Modifier,
  context: ComposeComponentContext,
  embedId: String,
) {
  val vp = LocalViewportHandle.current
  val viewportState = context.viewportState
  val stateStore = context.stateStore
  val androidContext = LocalContext.current
  val namespace = LocalActiveNamespace.current
  val onStateChanged = LocalOnStateStoreChanged.current
  val actionScope = rememberCoroutineScope()
  val resolveScope = remember { CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate) }
  val theme = if (viewportState.isDarkScheme(isSystemInDarkTheme())) "dark" else "light"
  val currentTheme = rememberUpdatedState(theme)
  val controller =
    remember(viewportState, stateStore, embedId, node.handle) {
      val embed =
        McpAppCodec.decodeEmbeds(viewportState.mcpAppEmbeds()).firstOrNull { it.id == embedId }
      if (embed == null) {
        Log.w("No MCP App embed '$embedId' on this screen; its slot stays empty.")
        null
      } else {
        McpAppController(
          embedId,
          embed.server,
          ViewportMcpAppDeps(
            viewportState = viewportState,
            stateStore = stateStore,
            scope = resolveScope,
            theme = { currentTheme.value },
            dispatcher = { action, key ->
              handleProtoAction(
                action = action,
                stateStore = stateStore,
                scope = actionScope,
                navigationListener = context.navigationListener,
                layoutCache = context.layoutCache,
                namespace = namespace,
                context = androidContext,
                onStateChanged = onStateChanged,
                viewportState = viewportState,
                currentPath = viewportState.currentRoute,
                actionKey = key,
                userInitiated = false,
              )
            },
            boundary = {
              val id = nearestErrorBoundaryId(vp, node)
              if (id != null) {
                markErrorBoundary(stateStore, id, true)
                onStateChanged?.invoke()
              }
              id != null
            },
            opener = { url -> openInSystemBrowser(androidContext, url) },
            onStateChanged = onStateChanged,
            suspense = suspense@{ pending ->
                val id = nearestSuspenseId(vp, node) ?: return@suspense
                val source = "mcp:$vp:$embedId"
                if (pending) suspendSuspense(stateStore, id, source)
                else settleSuspense(stateStore, source)
                onStateChanged?.invoke()
              },
          ),
        )
      }
    }
  if (controller == null) {
    Box(modifier = layoutModifier.height(MCP_APP_PLACEHOLDER_HEIGHT_DP.dp))
    return
  }
  DisposableEffect(controller) {
    val watcher = McpAppStateWatcher { controller.sync() }
    stateStore.registerListener(watcher)
    controller.sync()
    onDispose {
      stateStore.removeListener(watcher)
      watcher.cancel()
      controller.dispose()
      resolveScope.cancel()
    }
  }
  // A theme change reaches a ready app as `ui/notifications/host-context-changed`.
  LaunchedEffect(controller, theme) { controller.sync() }

  val doc = controller.document
  val htmlBorderModifier =
    if (doc?.prefersBorder == true && !nodeHasExplicitBorder(node, vp)) {
      Modifier.border(1.dp, Theme.colorScheme.outlineVariant)
    } else {
      Modifier
    }
  Box(modifier = layoutModifier.then(htmlBorderModifier).height(controller.heightDp.dp)) {
    // Creating a WebView is expensive, so it waits a frame, as the plain HTML node's does.
    if (doc != null && rememberReadyAfterFirstFrame(doc)) {
      key(doc.generation) {
        AndroidView(
          factory = { ctx ->
            val frame =
              McpAppWebFrame(ctx, controller, doc) { url ->
                openInSystemBrowser(androidContext, url)
              }
            controller.frame = frame
            frame.start()
            frame.webView
          },
          onRelease = { view ->
            val frame = view.tag as? McpAppWebFrame
            if (frame != null) {
              if (controller.frame === frame) controller.frame = null
              frame.destroy()
            }
          },
          modifier = Modifier.fillMaxSize(),
        )
      }
    }
  }
}

private val mcpAppGuestCounter = AtomicLong(0L)

/**
 * Mounted native `.pb` MCP App guest state: an isolated `(StateStore, AetherHostState, AotEngine)`
 * tuple whose Boa realm, state keys, declarative resources, and `agent_tools` never touch the
 * embedding host screen.
 */
internal class McpAppAetherGuest(
  val generation: Int,
  val uri: String,
  val namespace: String,
  val trusted: Boolean,
  val prefersBorder: Boolean,
  val guestStore: StateStore,
  val guestViewport: AetherHostState,
  val guestEngine: AotEngine,
  val guestRouter: Router,
  val guestLifecycle: LifecycleScopeRunner,
  val guestScope: CoroutineScope,
  val handle: McpAppGuestHandle,
  val stateChannel: Channel<Unit>,
  val outboxChannel: Channel<Unit>,
  val onGuestStateChanged: () -> Unit,
  private val stateListener: StateStore.StateChangeListener,
) {
  private val closed = AtomicBoolean(false)

  /**
   * Tears down the guest synchronously or from a coroutine: invokes `Aether.mcpApp.onTeardown`,
   * drains any final outbound notifications before resetting the parent session, unregisters from
   * [McpAppGuestRegistry], cancels guest coroutines/timers, and releases native handles.
   */
  suspend fun closeGracefully(drainFinalOutbox: suspend () -> Unit) {
    if (!closed.compareAndSet(false, true)) return
    try {
      if (guestViewport.lifecycleHasScopes()) {
        withContext(jsDispatcher) { guestLifecycle.leave() }
      }
    } catch (e: Exception) {
      Log.w("MCP App guest lifecycle teardown failed: ${e.message}")
    }
    try {
      withContext(jsDispatcher) { guestEngine.mcpAppInvokeGuestTeardown() }
      drainFinalOutbox()
    } catch (e: Exception) {
      Log.w("MCP App guest onTeardown failed: ${e.message}")
    }
    releaseResources()
  }

  /** Immediate synchronous cleanup when the composition disposes. */
  fun closeImmediately(onAfterTeardown: (suspend () -> Unit)? = null) {
    if (!closed.compareAndSet(false, true)) return
    // Best-effort non-blocking teardown on the JS thread before releasing handles.
    val store = guestStore
    val engine = guestEngine
    val router = guestRouter
    val vp = guestViewport
    val lifecycle = guestLifecycle
    guestStore.removeListener(stateListener)
    if (vp.stateStoreChangedWakeup === onGuestStateChanged) {
      vp.stateStoreChangedWakeup = null
    }
    McpAppGuestRegistry.unregister(handle)
    ScreenTimers.cancelAll(store)
    guestScope.cancel()
    stateChannel.close()
    outboxChannel.close()
    jsExecutorDestroyGuest(lifecycle, engine, router, vp, onAfterTeardown)
  }

  private fun releaseResources() {
    guestStore.removeListener(stateListener)
    if (guestViewport.stateStoreChangedWakeup === onGuestStateChanged) {
      guestViewport.stateStoreChangedWakeup = null
    }
    McpAppGuestRegistry.unregister(handle)
    ScreenTimers.cancelAll(guestStore)
    guestScope.cancel()
    stateChannel.close()
    outboxChannel.close()
    try {
      guestRouter.destroy()
    } catch (_: Exception) {}
    try {
      guestViewport.destroyEngine()
    } catch (_: Exception) {}
    try {
      guestViewport.close()
    } catch (_: Exception) {}
  }
}

private fun jsExecutorDestroyGuest(
  lifecycle: LifecycleScopeRunner,
  engine: AotEngine,
  router: Router,
  viewport: AetherHostState,
  onAfterTeardown: (suspend () -> Unit)? = null,
) {
  CoroutineScope(SupervisorJob() + jsDispatcher).launch {
    try {
      if (viewport.getRawHandleOrZero() != 0L && viewport.lifecycleHasScopes()) {
        lifecycle.leave()
      }
    } catch (_: Exception) {}
    try {
      engine.mcpAppInvokeGuestTeardown()
    } catch (_: Exception) {}
    if (onAfterTeardown != null) {
      try {
        withContext(Dispatchers.Main.immediate) { onAfterTeardown() }
      } catch (_: Exception) {}
    }
    try {
      router.destroy()
    } catch (_: Exception) {}
    try {
      viewport.destroyEngine()
    } catch (_: Exception) {}
    try {
      viewport.close()
    } catch (_: Exception) {}
  }
}

/**
 * Renders a native `.pb` MCP App slot (`LAZY_VIEW` with role `SOLE` or `AETHER_CONTENT`), resolving
 * `ui://` via `/_aether/api/v1/mcp_apps/resolve` (or `mcp.readResource`), handing off to
 * [McpAppHtmlSlot] without double-fetching when an `auto` embed resolves to HTML, and mounting the
 * `.pb` subtree inside an isolated `(StateStore, AetherHostState, AotEngine)` sandbox.
 */
@Composable
internal fun McpAppAetherSlot(
  node: UpbNode,
  layoutModifier: Modifier,
  context: ComposeComponentContext,
  embedId: String,
) {
  val vp = LocalViewportHandle.current
  val viewportState = context.viewportState
  val stateStore = context.stateStore
  val androidContext = LocalContext.current
  val parentNamespace = LocalActiveNamespace.current
  val parentViewportScope = LocalViewportCoroutineScope.current
  val onParentStateChanged = LocalOnStateStoreChanged.current
  val scope = rememberCoroutineScope()
  val slotScope = remember { CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate) }
  val isDark = viewportState.isDarkScheme(isSystemInDarkTheme())
  val theme = if (isDark) "dark" else "light"
  val currentTheme = rememberUpdatedState(theme)

  val embed =
    remember(viewportState, embedId) {
      McpAppCodec.decodeEmbeds(viewportState.mcpAppEmbeds()).firstOrNull { it.id == embedId }
    }
  if (embed == null) {
    Log.w("No MCP App embed '$embedId' on this screen; its native slot stays empty.")
    Box(modifier = layoutModifier.height(MCP_APP_PLACEHOLDER_HEIGHT_DP.dp))
    return
  }

  val errorBoundaryId = remember(node.handle, vp) { nearestErrorBoundaryId(vp, node) }
  val suspenseId = remember(node.handle, vp) { nearestSuspenseId(vp, node) }
  val suspenseSource = remember(node.handle, vp, embedId) { "mcp_pb:$vp:$embedId" }
  val isSlotIsolated = viewportState.sessionOrigin != null || McpAppGuestRegistry.isGuest(stateStore)
  val resolver =
    remember(viewportState, stateStore) {
      McpAppResolver(
        { mcpAppScreenBaseUrl(viewportState) },
        { viewportState.isTrusted },
        { viewportState.sessionOrigin != null || McpAppGuestRegistry.isGuest(stateStore) },
      )
    }

  var activeGuest by remember { mutableStateOf<McpAppAetherGuest?>(null) }
  var explicitHeightDp by remember { mutableStateOf<Float?>(null) }
  val generationRef = remember { AtomicLong(0L) }
  var activeUriRef by remember { mutableStateOf<String?>(null) }
  var settledOnce by remember { mutableStateOf(false) }
  var activeLoadJob by remember { mutableStateOf<kotlinx.coroutines.Job?>(null) }
  val disposedRef = remember { AtomicBoolean(false) }

  fun markSuspense(pending: Boolean) {
    val id = suspenseId ?: return
    if (pending) suspendSuspense(stateStore, id, suspenseSource)
    else settleSuspense(stateStore, suspenseSource)
    onParentStateChanged?.invoke()
  }

  fun dispatchParentAction(action: ClientAction, key: String) {
    try {
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        scope = parentViewportScope ?: scope,
        navigationListener = context.navigationListener,
        layoutCache = context.layoutCache,
        namespace = parentNamespace,
        context = androidContext,
        onStateChanged = onParentStateChanged,
        viewportState = viewportState,
        currentPath = viewportState.currentRoute,
        actionKey = key,
        userInitiated = false,
      )
    } catch (e: Exception) {
      Log.e("MCP App host action failed", e)
    }
  }

  fun runParentLifecycle(trigger: String, eventJson: String) {
    val actions =
      McpAppCodec.decodeActions(viewportState.mcpAppActions(embedId, trigger, eventJson))
    for ((i, action) in actions.withIndex()) {
      dispatchParentAction(action, "mcp:$embedId:$trigger:$i")
    }
  }

  suspend fun processGuestMessage(
    guest: McpAppAetherGuest,
    callbackId: String,
    message: String,
    allowOutgoingTeardown: Boolean = false,
  ) {
    if (disposedRef.get()) return
    if (!allowOutgoingTeardown && generationRef.get() != guest.generation.toLong()) return
    val outcome =
      withContext(Dispatchers.Main.immediate) {
        if (disposedRef.get()) return@withContext null
        if (!allowOutgoingTeardown && generationRef.get() != guest.generation.toLong()) {
          return@withContext null
        }
        val decoded =
          McpAppCodec.decodeOutcome(
            viewportState.mcpAppHandleMessage(
              embedId,
              message,
              currentTheme.value,
              RouteResolver.clientVersion,
            )
          )
        for ((i, action) in decoded.actions.withIndex()) {
          if (disposedRef.get()) return@withContext null
          if (!allowOutgoingTeardown && generationRef.get() != guest.generation.toLong()) {
            return@withContext null
          }
          dispatchParentAction(action, "mcp:$embedId:${action.trigger}:$i")
        }
        if (disposedRef.get()) return@withContext null
        if (!allowOutgoingTeardown && generationRef.get() != guest.generation.toLong()) {
          return@withContext null
        }
        if (!allowOutgoingTeardown && decoded.height >= 0) {
          explicitHeightDp = decoded.height.coerceIn(0.0, MCP_APP_MAX_HEIGHT_DP).toFloat()
        }
        if (decoded.openUrl.isNotEmpty()) {
          openInSystemBrowser(androidContext, decoded.openUrl)
        }
        val reply =
          if (!allowOutgoingTeardown && decoded.toolCallId.isNotEmpty()) {
            viewportState.mcpAppCompleteToolCall(
              embedId,
              stateStore,
              decoded.toolCallId,
              decoded.event,
            )
          } else {
            decoded.reply
          }
        decoded to reply
      } ?: return

    if (allowOutgoingTeardown) return
    val (_, reply) = outcome
    if (callbackId.isNotEmpty() && reply.isNotEmpty()) {
      val resp =
        withContext(jsDispatcher) { guest.guestEngine.mcpAppResolveGuestReply(callbackId, reply) }
      if (resp != null && resp.pluginCallsList.isNotEmpty()) {
        withContext(Dispatchers.Main.immediate) {
          for (call in resp.pluginCallsList) {
            dispatchNativePluginCall(
              call = call,
              engine = guest.guestEngine,
              viewportState = guest.guestViewport,
              scope = guest.guestScope,
              context = androidContext,
              onStateChanged = guest.onGuestStateChanged,
              stateStore = guest.guestStore,
              navigationListener = null,
              layoutCache = if (!isSlotIsolated && guest.trusted) context.layoutCache else null,
            )
          }
        }
      }
      guest.stateChannel.trySend(Unit)
      guest.outboxChannel.trySend(Unit)
    }
  }

  suspend fun drainGuestOutbox(guest: McpAppAetherGuest, allowOutgoingTeardown: Boolean = false) {
    var passes = 0
    while (passes < 8) {
      passes++
      val batch = McpAppCodec.decodeGuestRequests(guest.guestStore.mcpAppDrainGuestRequests())
      if (batch.isEmpty()) break
      for (req in batch) {
        processGuestMessage(guest, req.callbackId, req.message, allowOutgoingTeardown)
      }
    }
  }

  fun failEmbed(gen: Long, message: String, kind: String) {
    if (disposedRef.get() || generationRef.get() != gen) return
    generationRef.incrementAndGet()
    val prev = activeGuest
    activeGuest = null
    explicitHeightDp = null
    prev?.closeImmediately()
    viewportState.mcpAppResetSession(embedId)
    writeMcpAppSlotState(
      stateStore,
      embedId,
      MCP_APP_STATUS_ERROR,
      message,
      kind,
      format = "aether",
    )
    settledOnce = true
    markSuspense(false)
    runParentLifecycle("onError", Json.stringify(mapOf("error" to message, "kind" to kind)))
    if (errorBoundaryId != null) {
      markErrorBoundary(stateStore, errorBoundaryId, true)
      onParentStateChanged?.invoke()
    } else {
      Log.w(
        "MCP App embed $embedId failed ($kind). Wrap it in an <ErrorBoundary> to show a fallback."
      )
    }
  }

  fun startResolveAndMount(nextUri: String) {
    activeLoadJob?.cancel()
    val gen = generationRef.incrementAndGet()
    activeUriRef = nextUri
    explicitHeightDp = null
    val outgoing = activeGuest
    activeGuest = null

    if (nextUri.isEmpty() || !nextUri.startsWith("ui://")) {
      outgoing?.closeImmediately()
      viewportState.mcpAppResetSession(embedId)
      val errMsg =
        if (nextUri.isEmpty()) "The embed has no resource URI."
        else "Not a ui:// resource URI: $nextUri"
      writeMcpAppSlotState(
        stateStore,
        embedId,
        MCP_APP_STATUS_ERROR,
        errMsg,
        MCP_APP_KIND_RESOLVE,
        format = "aether",
      )
      settledOnce = true
      markSuspense(false)
      runParentLifecycle(
        "onError",
        Json.stringify(mapOf("error" to errMsg, "kind" to MCP_APP_KIND_RESOLVE)),
      )
      if (errorBoundaryId != null) {
        markErrorBoundary(stateStore, errorBoundaryId, true)
      }
      onParentStateChanged?.invoke()
      return
    }

    writeMcpAppSlotState(stateStore, embedId, MCP_APP_STATUS_LOADING, null, null, format = "aether")
    if (!settledOnce) markSuspense(true)
    onParentStateChanged?.invoke()

    val accept = viewportState.mcpAppAccept(embedId).ifEmpty { "aether,html" }
    val handoff = McpAppHandoffCache.consume(viewportState, embedId, nextUri)

    activeLoadJob = slotScope.launch {
      try {
        if (outgoing != null) {
          outgoing.closeGracefully { drainGuestOutbox(outgoing, allowOutgoingTeardown = true) }
          viewportState.mcpAppResetSession(embedId)
        }
        if (disposedRef.get() || generationRef.get() != gen) return@launch

        val res =
          handoff
            ?: withContext(mcpAppIoDispatcher) {
              try {
                resolver.resolve(embed.server, nextUri, embedId, accept)
              } catch (e: RuntimeException) {
                Log.v { "MCP App resolution of $nextUri threw: ${e.message}" }
                McpAppResolution.failure("The embed could not be resolved.", MCP_APP_KIND_RESOLVE)
              }
            }

        if (disposedRef.get() || generationRef.get() != gen) return@launch
        if (!res.ok) {
          failEmbed(
            gen,
            res.error.ifEmpty { "The embed could not be resolved." },
            res.kind.ifEmpty { MCP_APP_KIND_RESOLVE },
          )
          return@launch
        }
        if (res.format == "html") {
          // `auto` negotiated HTML: hand the validated resolution to sibling `McpAppHtmlSlot`
          // so it mounts immediately without a duplicate network request.
          McpAppHandoffCache.put(viewportState, embedId, nextUri, res)
          settleSuspense(stateStore, suspenseSource)
          writeMcpAppSlotState(
            stateStore,
            embedId,
            MCP_APP_STATUS_LOADING,
            null,
            null,
            format = "html",
          )
          onParentStateChanged?.invoke()
          return@launch
        }

        val screenBase = mcpAppScreenBaseUrl(viewportState)
        val isIsolated =
          viewportState.sessionOrigin != null || McpAppGuestRegistry.isGuest(stateStore)
        // The guest runs under the trust its resolver gave it, as on iOS and Flutter. Only the
        // payload request is held to the embedding route: a guest embedded by an untrusted route
        // is fetched without the user's credentials, as iOS sends it with the route's trust.
        val guestTrusted = res.trusted
        val fetchTrusted = res.trusted && viewportState.isTrusted
        val guestLayoutCache = if (!isIsolated && guestTrusted) context.layoutCache else null
        val pbBytes =
          withContext(mcpAppIoDispatcher) {
            val rawBytes =
              if (res.pbBytes.isNotEmpty()) {
                res.pbBytes
              } else {
                val (status, fetched) =
                  McpAppHttp.getBytes(
                    res.url,
                    screenBase,
                    trusted = fetchTrusted,
                    inSession = isIsolated,
                  )
                if (status !in 200..299 || fetched.isEmpty()) {
                  throw java.io.IOException("MCP App .pb fetch returned HTTP $status")
                }
                fetched
              }
            val completed =
              if (guestLayoutCache != null) {
                guestLayoutCache.completeLayoutResponse(rawBytes) ?: rawBytes
              } else {
                rawBytes
              }
            LayoutCache.fetchMissingNativeAssets(
              completed,
              mcpAppHttpOrigin(res.url) ?: viewportState.serverBaseUrl,
              viewportState.nativeAssetScope,
            )
            completed
          }

        if (disposedRef.get() || generationRef.get() != gen) return@launch

        val guestNs = "mcp_app:$embedId:${mcpAppGuestCounter.incrementAndGet()}"
        val guestStore = StateStore()
        val guestViewport = AetherHostState()
        val guestScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        val stateChannel = Channel<Unit>(Channel.CONFLATED)
        val outboxChannel = Channel<Unit>(Channel.CONFLATED)
        val onGuestStateChanged: () -> Unit = { stateChannel.trySend(Unit) }
        val stateListener =
          object : StateStore.StateChangeListener {
            override fun onStateChanged(key: String, value: String) {
              stateChannel.trySend(Unit)
            }
          }
        var published = false

        val guestEngine =
          guestViewport.getOrCreateEngine(
            guestStore,
            guestLayoutCache,
          )
        val guestRouter = guestEngine.getRouter()
        val guestLifecycle =
          LifecycleScopeRunner(
              viewportState = guestViewport,
              stateStore = guestStore,
              engine = guestEngine,
              scope = guestScope,
              context = androidContext,
              layoutCache = guestLayoutCache,
              navigationListener = null,
            )
            .also {
              it.namespace = guestNs
              it.onStateChanged = onGuestStateChanged
            }

        val guestRef = arrayOfNulls<McpAppAetherGuest>(1)
        val guestHandle =
          McpAppGuestHandle(
            embedId = embedId,
            guestStore = guestStore,
            guestViewport = guestViewport,
            guestEngine = guestEngine,
            onWakeup = { outboxChannel.trySend(Unit) },
            onToolCall = { toolName, argsRaw ->
              val g = guestRef[0] ?: return@McpAppGuestHandle
              val parsedArgs = Json.parseObject(argsRaw) ?: emptyMap()
              val msg =
                Json.stringify(
                  mapOf(
                    "jsonrpc" to "2.0",
                    "id" to "host_fn_${mcpAppGuestCounter.incrementAndGet()}",
                    "method" to "tools/call",
                    "params" to mapOf("name" to toolName, "arguments" to parsedArgs),
                  )
                )
              guestScope.launch { processGuestMessage(g, "", msg) }
            },
            onOpenLink = { linkUrl ->
              val g = guestRef[0] ?: return@McpAppGuestHandle
              val msg =
                Json.stringify(
                  mapOf(
                    "jsonrpc" to "2.0",
                    "id" to "open_link_${mcpAppGuestCounter.incrementAndGet()}",
                    "method" to "ui/open-link",
                    "params" to mapOf("url" to linkUrl),
                  )
                )
              guestScope.launch { processGuestMessage(g, "", msg) }
            },
          )

        val guest =
          McpAppAetherGuest(
            generation = gen.toInt(),
            uri = nextUri,
            namespace = guestNs,
            trusted = guestTrusted,
            prefersBorder = res.prefersBorder,
            guestStore = guestStore,
            guestViewport = guestViewport,
            guestEngine = guestEngine,
            guestRouter = guestRouter,
            guestLifecycle = guestLifecycle,
            guestScope = guestScope,
            handle = guestHandle,
            stateChannel = stateChannel,
            outboxChannel = outboxChannel,
            onGuestStateChanged = onGuestStateChanged,
            stateListener = stateListener,
          )
        guestRef[0] = guest

        try {
          withContext(Dispatchers.IO) {
            guestViewport.nativeAssetScope = viewportState.nativeAssetScope
            guestViewport.isTrusted = guestTrusted
            guestViewport.allowedRpc = emptyList()
            guestViewport.serverBaseUrl = mcpAppHttpOrigin(res.url) ?: viewportState.serverBaseUrl
            guestViewport.currentRoute = ""
            guestViewport.setStateStore(guestStore)
            guestViewport.inheritTextFrom(viewportState, node)
            guestViewport.stateStoreChangedWakeup = onGuestStateChanged

            val themeNow = currentTheme.value
            guestStore.beginBatch()
            try {
              guestStore.setState("sys.platform", "android")
              guestStore.setState("sys.theme", themeNow)
              guestStore.setState("sys.is_dark", if (themeNow == "dark") "true" else "false")
              stateStore
                .getState("sys.locale")
                ?.takeIf { it.isNotEmpty() }
                ?.let { guestStore.setState("sys.locale", it) }
              stateStore
                .getState("sys.deviceLocale")
                ?.takeIf { it.isNotEmpty() }
                ?.let { guestStore.setState("sys.deviceLocale", it) }
              stateStore
                .getState("sys.dir")
                ?.takeIf { it.isNotEmpty() }
                ?.let { guestStore.setState("sys.dir", it) }
            } finally {
              guestStore.commitBatch()
            }

            viewportState.mcpAppInitGuestStore(
              embedId,
              stateStore,
              guestStore,
              guestNs,
              themeNow,
              res.trusted,
              res.connectDomains,
            )
            McpAppGuestRegistry.register(guestHandle)
            guestStore.registerListener(stateListener)

            applySerializedLayout(pbBytes, guestViewport, guestStore, publishGeneration = false)
            val rootNode = upbRoot(guestViewport.getRawHandleOrZero())
            if (!rootNode.isValid) {
              throw IllegalArgumentException("Invalid MCP App .pb screen")
            }
            guestViewport.applyColorSchemeFromBackground(themeNow == "dark")

            if (guestViewport.hasScriptModule()) {
              withContext(jsDispatcher) { guestEngine.runStateDerivation(guestViewport) }
            }
            if (guestViewport.lifecycleHasScopes()) {
              withContext(jsDispatcher) { guestLifecycle.settle() }
            }
            val initialChanged = guestStore.pollChangedKeys()
            if (initialChanged.isNotEmpty()) {
              if (PerfFlags.optimizedUpdates) {
                guestViewport.applyChangedKeysFromBackground(initialChanged)
              } else {
                withContext(Dispatchers.Main) { guestViewport.applyChangedKeys(initialChanged) }
              }
            }
            guestViewport.onGenerationChanged()
          }

          if (disposedRef.get() || generationRef.get() != gen) return@launch

          // Start guest state reconciliation & outbox loops before publishing to Compose.
          guestScope.launch(Dispatchers.IO) {
            val stateMutex = Mutex()
            for (wakeup in stateChannel) {
              if (guestViewport.getRawHandleOrZero() == 0L) break
              stateMutex.lock()
              try {
                val changes = guestStore.pollChangedKeys()
                if (changes.isEmpty()) continue
                val derived =
                  if (guestViewport.getRawHandleOrZero() != 0L && guestViewport.hasScriptModule()) {
                    withContext(jsDispatcher) {
                      if (guestViewport.getRawHandleOrZero() != 0L) {
                        guestEngine.runStateDerivation(guestViewport)
                      }
                    }
                    outboxChannel.trySend(Unit)
                    val dc = guestStore.pollChangedKeys()
                    if (dc.isNotEmpty()) changes + dc else changes
                  } else {
                    changes
                  }
                val allChanges =
                  if (
                    guestViewport.getRawHandleOrZero() != 0L &&
                      guestViewport.lifecycleHasScopes() &&
                      withContext(jsDispatcher) { guestLifecycle.settle() }
                  ) {
                    outboxChannel.trySend(Unit)
                    val sc = guestStore.pollChangedKeys()
                    if (sc.isNotEmpty()) derived + sc else derived
                  } else {
                    derived
                  }
                if (PerfFlags.optimizedUpdates) {
                  try {
                    guestViewport.applyChangedKeysFromBackground(allChanges)
                  } catch (e: Exception) {
                    Log.e("Failed to apply MCP App guest state update", e)
                  }
                } else {
                  withContext(Dispatchers.Main) {
                    try {
                      guestViewport.applyChangedKeys(allChanges)
                    } catch (e: Exception) {
                      Log.e("Failed to apply MCP App guest state update", e)
                    }
                  }
                }
                val refetchIds = guestStore.resourcesToRefetchForChangedKeys(allChanges)
                if (refetchIds.isNotEmpty()) {
                  withContext(Dispatchers.Main) {
                    fetchDeclarativeResources(
                      resourceIds = refetchIds,
                      stateStore = guestStore,
                      viewportState = guestViewport,
                      scope = guestScope,
                      onStateChanged = onGuestStateChanged,
                    )
                  }
                }
              } finally {
                stateMutex.unlock()
              }
            }
          }

          guestScope.launch {
            for (wakeup in outboxChannel) {
              if (guestViewport.getRawHandleOrZero() == 0L) break
              drainGuestOutbox(guest)
            }
          }

          // Drain any outbound requests emitted during initial bundle evaluation or onMount!
          drainGuestOutbox(guest)
          if (disposedRef.get() || generationRef.get() != gen) return@launch

          val mountResourceIds = guestStore.registeredResourceIdsToFetchOnMount()
          if (mountResourceIds.isNotEmpty()) {
            fetchDeclarativeResources(
              resourceIds = mountResourceIds,
              stateStore = guestStore,
              viewportState = guestViewport,
              scope = guestScope,
              onStateChanged = onGuestStateChanged,
            )
          }

          activeGuest = guest
          published = true
          errorBoundaryId?.let { markErrorBoundary(stateStore, it, false) }
          writeMcpAppSlotState(
            stateStore,
            embedId,
            MCP_APP_STATUS_READY,
            null,
            null,
            format = "aether",
          )
          settledOnce = true
          markSuspense(false)
          runParentLifecycle("onLoad", Json.stringify(mapOf("format" to "aether")))
        } finally {
          if (!published) {
            guest.closeImmediately()
          }
        }
      } catch (e: CancellationException) {
        throw e
      } catch (e: java.io.IOException) {
        Log.v { "MCP App .pb load of '$nextUri' failed: ${e.message}" }
        failEmbed(gen, "Failed to load the MCP App layout.", MCP_APP_KIND_RESOLVE)
      } catch (e: Exception) {
        Log.v { "MCP App .pb render of '$nextUri' failed: ${e.message}" }
        failEmbed(gen, "The MCP App layout could not be rendered.", MCP_APP_KIND_RENDER)
      }
    }
  }

  fun syncParentToGuest() {
    if (disposedRef.get()) return
    val currentUri = viewportState.mcpAppUri(embedId, stateStore)
    if (activeUriRef == null || currentUri != activeUriRef) {
      startResolveAndMount(currentUri)
      return
    }
    val guest = activeGuest ?: return
    val themeNow = currentTheme.value
    val changed =
      viewportState.mcpAppSyncGuestStore(embedId, stateStore, guest.guestStore, themeNow)
    val themeChanged = guest.guestStore.getState("sys.theme") != themeNow
    if (changed || themeChanged) {
      guest.guestStore.setState("sys.theme", themeNow)
      guest.guestStore.setState("sys.is_dark", if (themeNow == "dark") "true" else "false")
      guest.guestScope.launch(Dispatchers.IO) {
        guest.guestViewport.applyColorSchemeFromBackground(themeNow == "dark")
      }
      guest.stateChannel.trySend(Unit)
    }
  }

  val latestSync = rememberUpdatedState(::syncParentToGuest)

  DisposableEffect(viewportState, embedId, node.handle) {
    disposedRef.set(false)
    val watcher = McpAppStateWatcher { latestSync.value() }
    stateStore.registerListener(watcher)
    latestSync.value()
    onDispose {
      disposedRef.set(true)
      generationRef.incrementAndGet()
      stateStore.removeListener(watcher)
      watcher.cancel()
      activeLoadJob?.cancel()
      slotScope.cancel()
      val guest = activeGuest
      activeGuest = null
      if (guest != null) {
        val themeSnap = currentTheme.value
        guest.closeImmediately {
          if (viewportState.getRawHandleOrZero() != 0L) {
            val finalReqs =
              McpAppCodec.decodeGuestRequests(guest.guestStore.mcpAppDrainGuestRequests())
            for (req in finalReqs) {
              val decoded =
                McpAppCodec.decodeOutcome(
                  viewportState.mcpAppHandleMessage(
                    embedId,
                    req.message,
                    themeSnap,
                    RouteResolver.clientVersion,
                  )
                )
              for ((i, action) in decoded.actions.withIndex()) {
                dispatchParentAction(action, "mcp:$embedId:${action.trigger}:$i")
              }
            }
            viewportState.mcpAppResetSession(embedId)
          }
        }
      }
      settleSuspense(stateStore, suspenseSource)
    }
  }

  LaunchedEffect(theme) { latestSync.value() }

  val guest = activeGuest
  val guestVpHandle = guest?.guestViewport?.getRawHandleOrZero() ?: 0L
  val guestRoot = if (guestVpHandle != 0L) upbRoot(guestVpHandle) else null
  val isLoaded = guest != null && guestRoot != null && guestRoot.isValid

  val minHeightDpVal = node.minHeightDp(vp, viewportState) ?: MCP_APP_PLACEHOLDER_HEIGHT_DP.dp
  val heightModifier =
    when {
      explicitHeightDp != null -> Modifier.height(explicitHeightDp!!.dp)
      !isLoaded -> Modifier.heightIn(min = minHeightDpVal)
      else -> Modifier
    }
  val borderModifier =
    if (guest?.prefersBorder == true && !nodeHasExplicitBorder(node, vp)) {
      Modifier.border(1.dp, Theme.colorScheme.outlineVariant)
    } else {
      Modifier
    }

  Box(modifier = layoutModifier.then(borderModifier).then(heightModifier)) {
    if (isLoaded && guest != null && guestRoot != null) {
      rememberNodeVersion(viewportState, node).intValue
      viewportState.paintEpochState.intValue
      guest.guestViewport.inheritTextFrom(viewportState, node)
      key(guest.generation, isDark) {
        val guestRunEnv =
          remember(guest.guestStore, guest.trusted, isSlotIsolated, context.layoutCache) {
            RunActionEnv(
              stateStore = guest.guestStore,
              layoutCache = if (!isSlotIsolated && guest.trusted) context.layoutCache else null,
              navigationListener = null,
            )
          }
        val guestPrefetch = remember { PrefetchCoordinator() }
        val guestBoundsRoot = remember { BoundsRoot() }
        // Deliberately NO LazyAgentToolsAttachment and LocalAgentToolSession = null:
        // an embedded MCP App's internal `useTool` / `<form toolName>` declarations must never
        // surface on the host screen's AgentTools / WebMCP / AppFunctions surface.
        CompositionLocalProvider(
          LocalViewportState provides guest.guestViewport,
          LocalViewportHandle provides guestVpHandle,
          LocalViewportRuntime provides guest.guestViewport.runtimeScope,
          LocalViewportCoroutineScope provides guest.guestScope,
          LocalEngine provides guest.guestEngine,
          LocalActiveNamespace provides guest.namespace,
          LocalActivePath provides "",
          LocalOnStateStoreChanged provides guest.onGuestStateChanged,
          LocalRunActionEnv provides guestRunEnv,
          LocalAgentToolSession provides null,
          LocalPrefetchCoordinator provides guestPrefetch,
          LocalBoundsRoot provides guestBoundsRoot,
          LocalBoundsAncestorOffset provides null,
        ) {
          RenderComposeNode(
            node = guestRoot,
            viewportState = guest.guestViewport,
            stateStore = guest.guestStore,
            modifier = guestBoundsRoot.modifier,
            parent = null,
            layoutCache = if (!isSlotIsolated && guest.trusted) context.layoutCache else null,
            navigationListener = null,
          )
        }
      }
    }
  }
}
