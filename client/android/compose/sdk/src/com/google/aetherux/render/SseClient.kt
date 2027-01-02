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

import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Android SSE client for Aether's `/_aether/api/v1/subscribe` stream.
 *
 * The stream carries JSON signals, the same contract the web runtime and the iOS `SseClient`
 * consume (`server/src/handlers/subscribe.rs`). Two kinds of event matter here:
 *
 * - **Reload signals.** When the server reports that the current layout is stale,
 *   [onReloadRequested] runs on the main thread and the host refetches the layout over its normal
 *   protobuf request; no event carries layout bytes.
 * - **State payloads.** A `message` / `state` / `state_delta` / `layout_response` / `layout_update`
 *   event may carry an RFC 6902-style array under `state_delta` / `patch` / `operations`, or a
 *   `dynamic_state` object. The Rust core maps either shape to flat writes
 *   ([StateStore.jsonStateUpdates], shared with iOS) and every write goes through the route-trust
 *   gate ([applyGatedStateChanges]) as a server-response write: an untrusted route's stream can
 *   only reach `sandbox.*`, and `sys.` / `_aether` keys are never writable from the wire at any
 *   trust level. Without a [stateStore] state payloads are ignored.
 *
 * Subscribe with [subscribe] (multi-channel, `channels=`) or [connect] (the dev server's
 * single-channel form, `channel=`), the twins of the iOS calls.
 */
class SseClient(
  private val baseUrl: String,
  /** The store SSE state payloads are applied to; `null` ignores them. */
  private val stateStore: StateStore? = null,
  /**
   * Whether the route currently rendering [stateStore] is trusted, read on the main thread each
   * time a payload is applied (the host's `AetherHostState.isTrusted`). Fails closed: without an
   * answer the stream is an untrusted route's.
   */
  private val isTrusted: () -> Boolean = { false },
  private val onReloadRequested: (() -> Unit)? = null,
  /**
   * Observes every event on the main thread as its raw name and `data` text, the twin of iOS
   * `onEvent`: hosts use it for `connected` (refetch after a reconnect) and `compiler_error`
   * (surface the message). It runs before, and independently of, the reload and state handling
   * below; the SDK does not parse the text for the host, which keeps it free of a JSON library.
   */
  private val onEvent: ((event: String, data: String) -> Unit)? = null,
  /**
   * The client version this build was stamped with (`client_version` in the scaffolder-generated
   * `aether_network_config.json`). The server resolves it through `client_versions.json` to the
   * native view packages this build linked.
   */
  private val clientVersion: String = DEFAULT_CLIENT_VERSION,
  // A seam for tests, so the reconnect loop can be exercised without a
  // network. Deliberately not the SDK-wide `urlConnectionFactory`: that one
  // stamps a protobuf `Accept` and the LFH headers onto every connection,
  // which have no business on a `text/event-stream` request.
  private val connectionFactory: (URL) -> HttpURLConnection = defaultConnectionFactory,
  /**
   * Schedules a coalesced state flush on the main thread (one flush per display frame by default).
   * Injected by tests for deterministic frame-boundary control.
   */
  private val frameScheduler: (() -> Unit) -> Unit = defaultFrameScheduler,
  /** Server SSE subscription endpoint path (default `/_aether/api/v1/subscribe`). */
  private val subscribePath: String = "/_aether/api/v1/subscribe",
  /** Optional observer invoked on the main thread when a connection or HTTP error occurs. */
  private val onError: ((String) -> Unit)? = null,
  /**
   * When true (with no channel query), connect to [subscribePath] verbatim without appending
   * `platform`, `client_version`, `route`, or `channels` parameters, and skip implicit
   * reload/state-delta handling (only [onEvent] receives events).
   */
  private val verbatimEndpoint: Boolean = false,
  /** Whether to reconnect automatically on clean EOF or transient errors. Default true. */
  private val autoReconnect: Boolean = true,
  /** Optional observer invoked on the main thread when the stream terminates without reconnecting. */
  private val onClose: (() -> Unit)? = null,
  /**
   * Optional per-hop redirect policy check returning a denial message to reject a redirect, or
   * `null` to allow it. `https -> http` downgrades are always rejected even when omitted.
   */
  private val redirectDenialReason:
    ((currentUrl: String, nextUrl: String, sawHttps: Boolean) -> String?)? =
    null,
  /** Whether this client runs inside a foreign origin session or MCP App guest. */
  private val inSession: () -> Boolean = { false },
  /** Host server base URL used for origin comparison in [Auth]. */
  private val appBaseUrl: () -> String? = { RuntimeEnv.baseUrlOrNull() },
) : AutoCloseable {

  companion object {
    /** The client version of a build that wasn't stamped (native_views/README.md §5). */
    const val DEFAULT_CLIENT_VERSION = "v1"

    /** Opens the HTTP connection for an event stream; tests replace this to avoid network I/O. */
    @Volatile
    var defaultConnectionFactory: (URL) -> HttpURLConnection = {
      it.openConnection() as HttpURLConnection
    }

    /**
     * Schedules [flush] on the next display frame via `Choreographer` on the main looper (falling
     * back to `Handler.post` under Robolectric or when `Choreographer` is unavailable).
     */
    internal val defaultFrameScheduler: (() -> Unit) -> Unit = { flush ->
      val mainLooper = android.os.Looper.getMainLooper()
      if (mainLooper != null) {
        val useChoreographer = !android.os.Build.FINGERPRINT.equals("robolectric", ignoreCase = true)
        if (useChoreographer) {
          android.os.Handler(mainLooper).post {
            try {
              android.view.Choreographer.getInstance().postFrameCallback { flush() }
            } catch (_: Throwable) {
              flush()
            }
          }
        } else {
          android.os.Handler(mainLooper).post { flush() }
        }
      } else {
        flush()
      }
    }

    /**
     * Event names that ask the host to re-fetch its layout. Server contract (`subscribe.rs`,
     * `file_watcher.rs`): `layout_update` is a global reload (a dist bundle, style or script
     * changed, or a manual reload); `file_changed` is a source edit, which the server delivers only
     * for the subscribed `route` (so it is passed) and compiles on the next fetch;
     * `resync_required` means this subscriber lagged and missed events; `reconnect` is reserved.
     * The same set as iOS.
     */
    private val RELOAD_EVENTS =
      setOf("layout_update", "file_changed", "reconnect", "resync_required")

    /**
     * Event names whose payload may carry state or tree patches: the set the web runtime hands to
     * `handlePushMessage` (`plugins/sse.ts`) plus the legacy `state` name. The envelope is never
     * merged, so a `{"reload":true}` body yields no writes.
     */
    private val STATE_EVENTS =
      setOf("message", "state", "state_delta", "tree_patches", "layout_response", "layout_update")
  }

  private val executor = Executors.newSingleThreadExecutor()
  private val dispatcher = executor.asCoroutineDispatcher()
  private val scope = CoroutineScope(dispatcher + SupervisorJob())
  private val activeConnection = AtomicReference<HttpURLConnection?>(null)
  @Volatile private var lastEventId: String? = null

  /**
   * Guards [activeChannels], [singleChannelMode], [singleChannel], [connectionJob] and [closed] as
   * one unit.
   */
  private val lock = Any()

  private val activeChannels = mutableSetOf<String>()
  /**
   * Set by [connect]: subscribe with the singular `channel` query parameter (or none at all)
   * instead of the multi-channel `channels=` list.
   */
  private var singleChannelMode = false
  private var singleChannel: String? = null
  private var connectionJob: Job? = null
  @Volatile private var closed = false
  private val pendingLock = Any()
  private val pendingStatePayloads = ArrayList<String>()
  private var stateFlushScheduled = false

  /**
   * Connects to the SSE endpoint and subscribes to the provided channels.
   *
   * May be called repeatedly, including after an [unsubscribe] that removed the last channel.
   * Throws [IllegalStateException] if this client has been [close]d, on the calling thread -- see
   * the note on [close].
   */
  fun subscribe(channels: List<String>) {
    val resolved = channels.map(::interpolateChannel).filter { it.isNotEmpty() }
    if (resolved.isEmpty()) return
    synchronized(lock) {
      check(!closed) { "SseClient is closed and cannot subscribe again; construct a new one." }
      val alreadyActive =
        !singleChannelMode &&
          connectionJob?.isActive == true &&
          activeChannels.containsAll(resolved)
      singleChannelMode = false
      singleChannel = null
      activeChannels.addAll(resolved)
      // Re-subscribing to channels that are already streaming must not
      // tear down a healthy connection.
      if (!alreadyActive) restartStreamLocked()
    }
  }

  /** Drops [channels] from the subscription. */
  fun unsubscribe(channels: List<String>) {
    synchronized(lock) {
      if (closed) return
      val resolved = channels.map(::interpolateChannel).toSet() + channels.toSet()
      val removed = activeChannels.removeAll(resolved)
      if (removed) restartStreamLocked()
    }
  }

  /**
   * Dev single-channel mode, the twin of iOS `connect(channel:)`: subscribes with the singular
   * `channel` query parameter, or with none at all when [channel] is `null` (the server then
   * subscribes `development`). Idempotent for the channel already streaming.
   */
  fun connect(channel: String? = null) {
    val resolvedChannel = channel?.let(::interpolateChannel)
    synchronized(lock) {
      check(!closed) { "SseClient is closed and cannot connect again; construct a new one." }
      if (
        singleChannelMode && connectionJob?.isActive == true && singleChannel == resolvedChannel
      ) {
        return
      }
      singleChannelMode = true
      singleChannel = resolvedChannel
      activeChannels.clear()
      restartStreamLocked()
    }
  }

  /**
   * Cancels any running stream and starts one for the current subscription.
   *
   * Caller must hold [lock]. Leaves no stream running when nothing is subscribed.
   */
  private fun restartStreamLocked() {
    synchronized(pendingLock) {
      pendingStatePayloads.clear()
      stateFlushScheduled = false
    }
    connectionJob?.cancel()
    connectionJob = null
    activeConnection.getAndSet(null)?.disconnect()
    val channelQuery: String?
    val label: String
    if (singleChannelMode) {
      val channel = singleChannel?.let(::interpolateChannel)
      channelQuery = channel?.let { "channel=" + URLEncoder.encode(it, "UTF-8") }
      label = channel ?: "<default>"
    } else {
      val channelsToSubscribe = activeChannels.map(::interpolateChannel)
      if (channelsToSubscribe.isEmpty()) return
      channelQuery =
        "channels=" + channelsToSubscribe.joinToString(",") { URLEncoder.encode(it, "UTF-8") }
      label = channelsToSubscribe.toString()
    }
    connectionJob = scope.launch { runStream(channelQuery, label) }
  }

  private fun interpolateChannel(raw: String): String {
    if (!raw.contains("\${")) return raw
    val store = stateStore ?: return raw
    val sb = StringBuilder(raw.length)
    var rest = raw
    while (true) {
      val start = rest.indexOf("\${")
      if (start < 0) break
      sb.append(rest, 0, start)
      val afterOpen = rest.substring(start + 2)
      val end = afterOpen.indexOf('}')
      if (end < 0) {
        sb.append(rest.substring(start))
        rest = ""
        break
      }
      val key = afterOpen.substring(0, end).trim()
      val resolved = store.getState(key)?.takeIf { it.isNotEmpty() }
      if (resolved != null) {
        sb.append(resolved)
      } else {
        sb.append("\${").append(key).append('}')
      }
      rest = afterOpen.substring(end + 1)
    }
    sb.append(rest)
    return sb.toString()
  }

  private fun computeBackoffMs(attempt: Int): Long {
    val base = minOf(60_000L, 1000L * (1L shl minOf(attempt, 6)))
    return base + Random.nextLong(0, 500)
  }

  /**
   * The subscribe URL for [channelQuery] (`channels=..`, `channel=..` or none). The server scopes
   * `file_changed` to the subscribed `route`; without one, every source edit in the project asks
   * this screen to reload. The canvas keeps the route in `sys.active_route`, as on iOS.
   */
  internal fun subscribeUrl(channelQuery: String?): URL {
    val cleanBase = baseUrl.trimEnd('/')
    val rawPath = subscribePath.trim().ifEmpty { "/_aether/api/v1/subscribe" }
    val normalizedPath = if (rawPath.startsWith("/")) rawPath else "/$rawPath"
    if (verbatimEndpoint && channelQuery == null) {
      return URL("$cleanBase$normalizedPath")
    }
    val params = mutableListOf<String>()
    channelQuery?.let(params::add)
    params.add("platform=android")
    params.add("client_version=" + URLEncoder.encode(clientVersion, "UTF-8"))
    val route = stateStore?.getState("sys.active_route")
    if (!route.isNullOrEmpty()) {
      params.add("route=" + URLEncoder.encode(route, "UTF-8"))
    }
    val sep = if (normalizedPath.contains("?")) "&" else "?"
    return URL("$cleanBase$normalizedPath$sep" + params.joinToString("&"))
  }

  private fun subscribeTokenUrl(streamUrl: URL): URL? {
    val path = streamUrl.path
    if (!path.endsWith("/subscribe")) return null
    val portSuffix = if (streamUrl.port >= 0) ":${streamUrl.port}" else ""
    return URL("${streamUrl.protocol}://${streamUrl.host}$portSuffix$path/token")
  }

  private sealed interface SubscribeAuthOutcome {
    data class Ready(val headers: Map<String, String>) : SubscribeAuthOutcome

    data class PermanentFailure(val message: String) : SubscribeAuthOutcome

    data class TransientFailure(val message: String) : SubscribeAuthOutcome
  }

  private fun resolveSubscribeAuth(
    streamUrl: URL,
    channelQuery: String?,
  ): SubscribeAuthOutcome {
    val trusted = isTrusted()
    val sessionBlocked = inSession()
    val appBase = appBaseUrl()
    if (Auth.kindFor(
        AuthRequestKind.RESOURCE,
        streamUrl.toString(),
        appBase,
        trusted = trusted,
        inSession = sessionBlocked,
      ) == null
    ) {
      return SubscribeAuthOutcome.Ready(emptyMap())
    }
    val tokenUrl = if (!verbatimEndpoint) subscribeTokenUrl(streamUrl) else null
    if (tokenUrl == null) {
      val attached =
        Auth.attach(
          streamUrl.toString(),
          AuthRequestKind.RESOURCE,
          appBase,
          trusted = trusted,
          inSession = sessionBlocked,
        )
      return SubscribeAuthOutcome.Ready(attached?.credential?.headers ?: emptyMap())
    }
    val channelsPayload =
      if (channelQuery != null && channelQuery.startsWith("channels=")) {
        val list =
          java.net.URLDecoder.decode(channelQuery.removePrefix("channels="), "UTF-8")
            .split(',')
            .map { it.trim() }
            .filter { it.isNotEmpty() }
        org.json.JSONObject().put("channels", org.json.JSONArray(list)).toString()
      } else if (channelQuery != null && channelQuery.startsWith("channel=")) {
        val single =
          java.net.URLDecoder.decode(channelQuery.removePrefix("channel="), "UTF-8").trim()
        val arr = org.json.JSONArray()
        if (single.isNotEmpty()) arr.put(single)
        org.json.JSONObject().put("channels", arr).toString()
      } else {
        "{}"
      }
    var conn: HttpURLConnection? = null
    return try {
      conn =
        Auth.openAuthorized(
          url = tokenUrl.toString(),
          kind = AuthRequestKind.RESOURCE,
          appBaseUrl = appBase,
          trusted = trusted,
          inSession = sessionBlocked,
          open = {
            connectionFactory(tokenUrl).apply {
              requestMethod = "POST"
              instanceFollowRedirects = false
              doOutput = true
              setRequestProperty("Accept", "application/json")
              setRequestProperty("Content-Type", "application/json")
              setRequestProperty("X-Aether-Platform", "android")
              setRequestProperty("X-Aether-Client-Version", clientVersion)
              connectTimeout = 10000
              readTimeout = 10000
            }.also { activeConnection.set(it) }
          },
          send = { c ->
            c.outputStream.use { os -> os.write(channelsPayload.toByteArray(Charsets.UTF_8)) }
          },
        )
      activeConnection.set(conn)
      val status = conn.responseCode
      if (status == 200) {
        val body =
          conn.inputStream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }.orEmpty()
        val tok = runCatching { org.json.JSONObject(body).optString("token", "").trim() }.getOrDefault("")
        if (tok.isNotEmpty()) {
          SubscribeAuthOutcome.Ready(mapOf("X-Aether-Subscribe-Token" to tok))
        } else {
          SubscribeAuthOutcome.Ready(emptyMap())
        }
      } else if (status == 404 || status == 405 || status == 501) {
        val attached =
          Auth.attach(
            streamUrl.toString(),
            AuthRequestKind.RESOURCE,
            appBase,
            trusted = trusted,
            inSession = sessionBlocked,
          )
        SubscribeAuthOutcome.Ready(attached?.credential?.headers ?: emptyMap())
      } else if (status == 400 || status == 401 || status == 403) {
        SubscribeAuthOutcome.PermanentFailure("SSE subscribe token rejected with HTTP $status")
      } else {
        SubscribeAuthOutcome.TransientFailure("SSE subscribe token failed with HTTP $status")
      }
    } catch (e: Exception) {
      SubscribeAuthOutcome.TransientFailure(e.message ?: "SSE subscribe token request failed")
    } finally {
      activeConnection.compareAndSet(conn, null)
      conn?.disconnect()
    }
  }

  private suspend fun CoroutineScope.runStream(channelQuery: String?, label: String) {
    coroutineContext[Job]?.invokeOnCompletion { cause ->
      if (cause != null) {
        activeConnection.getAndSet(null)?.disconnect()
      }
    }
    var attempt = 0
    var cancelled = false
    try {
      outer@ while (isActive) {
        var connection: HttpURLConnection? = null
        try {
          var currentUrl = subscribeUrl(channelQuery)
          val authHeaders =
            when (val auth = resolveSubscribeAuth(currentUrl, channelQuery)) {
              is SubscribeAuthOutcome.Ready -> auth.headers
              is SubscribeAuthOutcome.PermanentFailure -> {
                Log.w(auth.message)
                onError?.let { cb -> runOnMain { cb(auth.message) } }
                break@outer
              }
              is SubscribeAuthOutcome.TransientFailure -> {
                onError?.let { cb -> runOnMain { cb(auth.message) } }
                if (!autoReconnect) break@outer
                val backoff = computeBackoffMs(attempt++)
                delay(backoff)
                continue@outer
              }
            }
          var sawHttps = currentUrl.protocol.equals("https", ignoreCase = true)
          var sendOriginHeaders = true
          var status = -1
          var redirectDenied = false
          for (hop in 0..10) {
            if (!isActive) break@outer
            connection =
              connectionFactory(currentUrl).apply {
                requestMethod = "GET"
                instanceFollowRedirects = false
                setRequestProperty("Accept", "text/event-stream")
                setRequestProperty("Cache-Control", "no-cache")
                if (!verbatimEndpoint && sendOriginHeaders) {
                  setRequestProperty("X-Aether-Platform", "android")
                  setRequestProperty("X-Aether-Client-Version", clientVersion)
                }
                if (sendOriginHeaders) {
                  for ((k, v) in authHeaders) {
                    setRequestProperty(k, v)
                  }
                  lastEventId?.let { id ->
                    if (id.isNotEmpty()) setRequestProperty("Last-Event-ID", id)
                  }
                }
                connectTimeout = 10000
                readTimeout = 60000
              }
            activeConnection.set(connection)
            status = connection.responseCode
            if (status in setOf(301, 302, 303, 307, 308) && hop < 10) {
              val location = connection.getHeaderField("Location")
              if (!location.isNullOrEmpty()) {
                val nextUrl =
                  try {
                    URL(currentUrl, location)
                  } catch (_: Exception) {
                    null
                  }
                if (nextUrl != null) {
                  val nextScheme = nextUrl.protocol.lowercase()
                  val denial =
                    if (nextScheme != "http" && nextScheme != "https") {
                      "SecurityError: Only http(s) URLs may be subscribed to"
                    } else if (sawHttps && nextScheme != "https") {
                      "SecurityError: Redirect from https to http is not allowed"
                    } else {
                      redirectDenialReason?.invoke(
                        currentUrl.toString(),
                        nextUrl.toString(),
                        sawHttps,
                      )
                    }
                  if (denial != null) {
                    Log.w("SSE redirect blocked: $denial")
                    onError?.let { cb -> runOnMain { cb(denial) } }
                    redirectDenied = true
                    break
                  }
                  if (!sameHttpOrigin(currentUrl, nextUrl)) {
                    sendOriginHeaders = false
                  }
                  activeConnection.compareAndSet(connection, null)
                  connection.disconnect()
                  connection = null
                  if (nextScheme == "https") sawHttps = true
                  currentUrl = nextUrl
                  continue
                }
              }
            }
            break
          }
          if (redirectDenied) break@outer
          val activeConn = connection ?: break@outer
          if (status != 200) {
            if (status == 400 || status == 401 || status == 403 || status == 404) {
              Log.w("SSE subscribe permanently rejected with HTTP $status; stopping reconnect.")
              onError?.let { cb -> runOnMain { cb("SSE subscribe rejected with HTTP $status") } }
              break
            }
            onError?.let { cb -> runOnMain { cb("SSE subscribe failed with HTTP $status") } }
            if (!autoReconnect) break
            val backoff = computeBackoffMs(attempt++)
            Log.v { "SSE subscribe failed with HTTP $status; retrying in ${backoff}ms" }
            delay(backoff)
            continue
          }

          attempt = 0
          Log.v { "Connected to Aether SSE channel stream: $label" }
          val reader = BufferedReader(InputStreamReader(activeConn.inputStream, Charsets.UTF_8))
          var currentEvent = "message"
          val currentData = StringBuilder()
          var hasData = false

          while (isActive) {
            val line = reader.readLine() ?: break
            if (line.isEmpty()) {
              // Reload signals are meaningful without a `data:` line, matching iOS
              // `SseClient.dispatch`.
              if (hasData || (!verbatimEndpoint && currentEvent in RELOAD_EVENTS)) {
                handleEvent(currentEvent, currentData.toString(), hasData)
              }
              currentData.setLength(0)
              hasData = false
              currentEvent = "message"
            } else if (line.startsWith(":")) {
              continue
            } else if (line.startsWith("id:")) {
              val idVal = line.substring(3).trim()
              if (!idVal.contains('\u0000')) lastEventId = idVal
            } else if (line.startsWith("event:")) {
              val ev = line.substring(6).trim()
              currentEvent = ev.ifEmpty { "message" }
            } else if (line.startsWith("data:")) {
              if (hasData) currentData.append("\n")
              hasData = true
              val after = line.substring(5)
              currentData.append(if (after.startsWith(" ")) after.substring(1) else after)
            }
          }
          if (!autoReconnect) break
          // The server closed the stream cleanly. Back off before
          // reconnecting too: without this, a server that ends every
          // stream straight away turns the loop into a busy spin.
          if (isActive) {
            val backoff = computeBackoffMs(attempt++)
            Log.v { "SSE stream ended, reconnecting in ${backoff}ms" }
            delay(backoff)
          }
        } catch (_: CancellationException) {
          cancelled = true
          break
        } catch (e: Exception) {
          if (closed || !isActive) {
            cancelled = true
            break
          }
          onError?.let { cb -> runOnMain { cb(e.message ?: "SSE connection error") } }
          if (!autoReconnect) break
          val backoff = computeBackoffMs(attempt++)
          Log.v { "SSE connection error, reconnecting in ${backoff}ms: ${e.message}" }
          delay(backoff)
        } finally {
          activeConnection.compareAndSet(connection, null)
          connection?.disconnect()
        }
      }
    } finally {
      if (!closed && !cancelled && isActive) {
        onClose?.let { cb -> runOnMain { cb() } }
      }
    }
  }

  internal fun handleEvent(event: String, data: String, hasData: Boolean = data.isNotEmpty()) {
    if (hasData) {
      onEvent?.let { observer -> runOnMain { observer(event, data) } }
    }
    if (verbatimEndpoint) return
    if (event == "connected") Log.v { "SSE stream connected: $data" }
    val reload = event in RELOAD_EVENTS
    val state = event in STATE_EVENTS && data.isNotEmpty()
    if (!reload && !state && event != "connected") {
      Log.v { "Ignoring SSE event '$event'" }
    }
    if (reload) requestReload()
    if (state) applyStatePayload(event, data)
  }

  /**
   * Buffers [data] and schedules at most one frame-coalesced flush on the main thread, where
   * [isTrusted] is answered and the Rust core coalesces consecutive `replace` / `append_text`
   * operations per key inside a single batch transaction.
   */
  private fun applyStatePayload(event: String, data: String) {
    if (stateStore == null || closed) return
    val trimmed = data.trimStart()
    if (!trimmed.startsWith("{")) {
      Log.w("SSE '$event' payload is not a JSON object; ignored")
      return
    }
    if (
      !trimmed.contains("state_delta") &&
        !trimmed.contains("stateDelta") &&
        !trimmed.contains("patch") &&
        !trimmed.contains("operations") &&
        !trimmed.contains("dynamic_state") &&
        !trimmed.contains("tree_patches_proto") &&
        !trimmed.contains("treePatchesProto")
    ) {
      return
    }
    val shouldSchedule: Boolean
    synchronized(pendingLock) {
      if (closed) return
      pendingStatePayloads.add(data)
      shouldSchedule = !stateFlushScheduled
      if (shouldSchedule) stateFlushScheduled = true
    }
    if (shouldSchedule) {
      try {
        frameScheduler(::flushPendingStateOnMain)
      } catch (t: Throwable) {
        synchronized(pendingLock) { stateFlushScheduled = false }
        throw t
      }
    }
  }

  private fun flushPendingStateOnMain() {
    val batch: Array<String>
    synchronized(pendingLock) {
      stateFlushScheduled = false
      if (closed || pendingStatePayloads.isEmpty()) {
        pendingStatePayloads.clear()
        return
      }
      batch = pendingStatePayloads.toTypedArray()
      pendingStatePayloads.clear()
    }
    val store = stateStore ?: return
    if (!closed) {
      store.applyPushMessagesJson(batch, isTrusted())
    }
  }

  private fun requestReload() {
    val callback = onReloadRequested ?: return
    runOnMain {
      flushPendingStateOnMain()
      callback.invoke()
    }
  }

  private fun runOnMain(block: () -> Unit) {
    if (closed) return
    val mainLooper = android.os.Looper.getMainLooper()
    if (mainLooper != null) {
      android.os.Handler(mainLooper).post { if (!closed) block() }
    } else {
      block()
    }
  }

  /** Permanently shuts this client down. */
  override fun close() {
    synchronized(lock) {
      if (closed) return
      closed = true
      synchronized(pendingLock) {
        pendingStatePayloads.clear()
        stateFlushScheduled = false
      }
      connectionJob?.cancel()
      connectionJob = null
      activeConnection.getAndSet(null)?.disconnect()
      activeChannels.clear()
      singleChannelMode = false
      singleChannel = null
      dispatcher.close()
      executor.shutdownNow()
    }
  }
}
