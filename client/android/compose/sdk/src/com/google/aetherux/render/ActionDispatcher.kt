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
@file:OptIn(
  androidx.compose.ui.ExperimentalComposeUiApi::class,
  androidx.compose.animation.ExperimentalSharedTransitionApi::class,
)

package com.google.aetherux.render

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.setValue
import androidx.compose.ui.draw.blur
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHostState.DialogButton
import com.google.aetherux.render.AetherHostState.DialogModel
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

internal val activeTimers = java.util.concurrent.ConcurrentHashMap<String, kotlinx.coroutines.Job>()

/** Dispatch seam populated by `Notifications` when push notifications are configured. */
object NotificationsCommandBridge {
  interface Handler {
    fun isAvailable(): Boolean

    suspend fun execute(
      op: NotificationsParams.Op,
      context: Context?,
      stateStore: StateStore,
      layoutCache: LayoutCache?,
    ): String?
  }

  @Volatile var handler: Handler? = Notifications
}

/**
 * The `Action.once` bookkeeping (STATE_SEMANTICS.md §12): node-instance keys (`node:...`) and
 * session keys from `once_key` (`key:...`), process-wide, oldest first out past [CAP].
 */
internal object OnceRegistry {
  private const val CAP = 10_000
  // Insertion-ordered, so the first element is the oldest.
  private val fired = LinkedHashSet<String>()

  @Synchronized fun hasFired(key: String): Boolean = key in fired

  /** Marks [key] fired; false when it already was. */
  @Synchronized
  fun markFired(key: String): Boolean {
    if (!fired.add(key)) return false
    if (fired.size > CAP) fired.remove(fired.first())
    return true
  }

  @Synchronized fun clear() = fired.clear()
}

/**
 * Tracks currently open `NODE_TYPE_DIALOG` overlays in open order so an empty-target `DIALOG { open
 * = false, presentation }` command (`STATE_SEMANTICS.md` §16) closes the top-most open dialog of
 * that presentation without ever falling through to `AlertDialog`.
 */
internal object OpenDialogStack {
  data class Entry(
    val nodeId: String,
    val presentation: Int,
    val stateKey: String? = null,
    val bindingKey: String? = null,
    val onDismiss: (() -> Unit)? = null,
  )

  private val entries = LinkedHashMap<String, Entry>()

  @Synchronized
  fun onOpen(
    nodeId: String,
    presentation: Int,
    stateKey: String? = null,
    bindingKey: String? = null,
    onDismiss: (() -> Unit)? = null,
  ) {
    if (nodeId.isEmpty()) return
    val existing = entries.remove(nodeId)
    val resolvedPres = if (presentation != 0) presentation else (existing?.presentation ?: 1)
    val resolvedKey = if (!stateKey.isNullOrEmpty()) stateKey else existing?.stateKey
    val resolvedBinding = if (!bindingKey.isNullOrEmpty()) bindingKey else existing?.bindingKey
    val resolvedDismiss = onDismiss ?: existing?.onDismiss
    entries[nodeId] = Entry(nodeId, resolvedPres, resolvedKey, resolvedBinding, resolvedDismiss)
  }

  @Synchronized
  fun onClose(nodeId: String) {
    if (nodeId.isEmpty()) return
    entries.remove(nodeId)
  }

  /**
   * Removes [nodeId] from the open stack and runs its dismiss hook (for value-driven dialogs
   * closed by a targeted `DIALOG { open = false }` command).
   */
  fun dismiss(nodeId: String) {
    if (nodeId.isEmpty()) return
    val hook = synchronized(this) { entries.remove(nodeId)?.onDismiss }
    hook?.invoke()
  }

  @Synchronized
  fun closeTopMost(
    stateStore: StateStore,
    presentation: Int,
    isTrusted: Boolean = false,
    onStateChanged: (() -> Unit)? = null,
  ): Boolean {
    if (presentation == 0) return false
    val target =
      entries.values.lastOrNull { entry -> entry.presentation == presentation } ?: return false
    entries.remove(target.nodeId)
    if (!target.stateKey.isNullOrEmpty()) {
      stateStore.writeGatedState(
        target.stateKey,
        "false",
        StateWriteSource.LAYOUT_COMMAND,
        isTrusted,
      )
    }
    if (!target.bindingKey.isNullOrEmpty()) {
      stateStore.writeGatedState(
        target.bindingKey,
        "false",
        StateWriteSource.LAYOUT_COMMAND,
        isTrusted,
      )
    }
    stateStore.setState("modal.${target.nodeId}.open", "false")
    stateStore.setState("dialog.${target.nodeId}.open", "false")
    stateStore.writeGatedState(
      "${target.nodeId}_visible",
      "false",
      StateWriteSource.LAYOUT_COMMAND,
      isTrusted,
    )
    target.onDismiss?.invoke()
    onStateChanged?.invoke()
    return true
  }

  @Synchronized fun clear() = entries.clear()
}

private val activeThrottles = java.util.concurrent.ConcurrentHashMap<String, Long>()

/**
 * Action keys already reported by [reportDualEncoding], so a handler on a hot path warns once
 * instead of once per frame.
 *
 * Carrying both encodings is a property of the *compiled layout*, not of any single dispatch, so
 * repeating the warning adds no information and would drown the log it is meant to draw attention
 * to.
 */
private val reportedDualEncodings =
  java.util.Collections.newSetFromMap(java.util.concurrent.ConcurrentHashMap<String, Boolean>())

/**
 * Test hook invoked with the action key whenever a dual-encoded action is first seen.
 *
 * `android.util.Log` output is not practically assertable here, and a warning nothing verifies is a
 * warning that quietly stops firing.
 */
internal var dualEncodingListener: ((String) -> Unit)? = null

/** Clears the dedupe set. Tests only -- the set is process-global and would leak between cases. */
internal fun resetDualEncodingReports() {
  reportedDualEncodings.clear()
}

/**
 * Reports a [ClientAction] that carries *both* a command list and a script payload.
 *
 * These are two complete encodings of the same handler, and the compiler is supposed to emit
 * exactly one: a handler lowers to typed commands all-or-nothing, and only falls back to a script
 * when some statement cannot be lowered. Both present therefore means the compiler emitted a
 * fallback it did not need, and the two can drift apart silently -- the client runs the commands,
 * the web SSR path used to run the script, and nothing compared them.
 *
 * The client resolves this in favour of commands (typed, bounded, no arbitrary JS) and says so
 * loudly, because the defect is upstream and invisible from here.
 */
private fun reportDualEncoding(key: String) {
  if (!reportedDualEncodings.add(key)) return
  Log.w(
    "An action carries both typed commands and a script payload. These are redundant " +
      "encodings of one handler and may disagree. Running the typed commands and ignoring " +
      "the script. Fix the compiler to emit only one."
  )
  Log.v { "Dual-encoded action key: '$key'" }
  dualEncodingListener?.invoke(key)
}

/**
 * The URL schemes a navigation or `open_url` target may use, for every trust level: the same fixed
 * list as web (`navigateSafe`) and iOS (`RouteTrust.allowedSchemes`). Relative targets are always
 * allowed.
 */
internal val ALLOWED_URL_SCHEMES = setOf("http", "https", "mailto", "tel")

private val URL_SCHEME_SYNTAX = Regex("[A-Za-z][A-Za-z0-9+.-]*")

/** Schemes a NAVIGATE command hands to the system rather than loading as a screen. */
private val EXTERNAL_ONLY_SCHEMES = setOf("mailto", "tel")

/**
 * The lowercased scheme of [target]; `""` when it is relative (no `:` before the first `/`, `?` or
 * `#`, so `/a:b` is relative, and not protocol-relative `//...`); `null` when it is a
 * protocol-relative URL (`//host/path`) or its scheme position holds something that is not a valid
 * RFC 3986 scheme (`java\tscript:`, `1http:`). URL parsers strip such characters and would still
 * run the target, so callers fail closed on `null`. Mirrors iOS `RouteTrust.classifyScheme`.
 */
internal fun urlSchemeOf(target: String): String? {
  val trimmed = target.trim { it.isWhitespace() || it.isISOControl() }
  if (trimmed.startsWith("//")) return null
  val stop = trimmed.indexOfFirst { it == ':' || it == '/' || it == '?' || it == '#' }
  if (stop < 0 || trimmed[stop] != ':') return ""
  val candidate = trimmed.substring(0, stop)
  return if (URL_SCHEME_SYNTAX.matches(candidate)) candidate.lowercase() else null
}

/** True when [target] is relative or uses a scheme in [ALLOWED_URL_SCHEMES]. */
internal fun isAllowedUrlScheme(target: String): Boolean {
  val scheme = urlSchemeOf(target) ?: return false
  return scheme.isEmpty() || scheme in ALLOWED_URL_SCHEMES
}

internal fun isUnsafeNavigationScheme(url: String): Boolean = !isAllowedUrlScheme(url)

/**
 * True when an untrusted route's request to [resolvedUrl] must be refused because it is not HTTPS.
 * A debuggable build may use plain http (local dev servers), as iOS does in dev mode.
 */
internal fun isInsecureUntrustedRequest(resolvedUrl: String, trusted: Boolean): Boolean =
  !trusted && !RuntimeEnv.debuggable && !resolvedUrl.trim().lowercase().startsWith("https://")

/**
 * The active `SET_TIMER` timers of each screen, keyed by its store (STATE_SEMANTICS.md §11.2). A
 * non-empty id replaces the active timer with that id; an empty one is anonymous. [cancelAll] ends
 * a screen's timers when it is left.
 */
internal object ScreenTimers {
  private val timers =
    java.util.WeakHashMap<StateStore, MutableMap<String, kotlinx.coroutines.Job>>()
  private var anonymous = 0L

  /** Registers [job] under [id] (replacing and cancelling an active timer with it); its key. */
  @Synchronized
  fun put(store: StateStore, id: String, job: kotlinx.coroutines.Job): String {
    val key = id.ifEmpty { "\u0000anon:${++anonymous}" }
    val active = timers.getOrPut(store) { HashMap() }
    active.remove(key)?.cancel()
    active[key] = job
    return key
  }

  /** Forgets a one-shot timer that ran, unless a newer timer took its id. */
  @Synchronized
  fun finished(store: StateStore, key: String, job: kotlinx.coroutines.Job?) {
    val active = timers[store] ?: return
    if (active[key] === job) active.remove(key)
  }

  @Synchronized
  fun cancel(store: StateStore, id: String) {
    if (id.isEmpty()) return
    timers[store]?.remove(id)?.cancel()
  }

  @Synchronized
  fun cancelAll(store: StateStore) {
    timers.remove(store)?.values?.forEach { it.cancel() }
  }
}

/** The shortest repeating interval, as browsers clamp `setInterval(fn, 0)`. */
private const val MIN_REPEAT_INTERVAL_MS = 4L

/**
 * Bounds a DELAYED command's sleep: untrusted routes get a floor (no zero-delay spin) and a ceiling
 * (no parked coroutine); trusted routes only get the ceiling.
 */
internal fun clampDelayMs(rawDelayMs: Long, isTrusted: Boolean): Long {
  val minDelay = if (!isTrusted) SecurityConstants.MIN_DELAY_MS_UNTRUSTED else 0L
  val maxDelay =
    if (!isTrusted) SecurityConstants.MAX_SLEEP_MS_UNTRUSTED
    else SecurityConstants.MAX_SLEEP_MS_TRUSTED
  return rawDelayMs.coerceAtLeast(0L).coerceIn(minDelay, maxDelay)
}

/**
 * True when [targetUrl] is a route the current layout already declares (an in-page route), in which
 * case navigation only switches `sys.active_route` and never fetches a new layout.
 */
internal fun isKnownInPageRoute(stateStore: StateStore, targetUrl: String): Boolean {
  val cleanUrl = targetUrl.removePrefix("/")
  return stateStore.getState("_aether_known_routes.$cleanUrl") == "true" ||
    stateStore.getState("_aether_known_routes./$cleanUrl") == "true" ||
    stateStore.getState("_aether_route_titles.$cleanUrl") != null ||
    stateStore.getState("_aether_route_titles.$targetUrl") != null
}

/**
 * Whether an untrusted route on [currentRoute] may invalidate [tagPattern]; the same rule as iOS
 * (`SecurityPolicy.swift`) and web (`isUntrustedInvalidationAllowed` in `rpc.ts`).
 *
 * The pattern must be a plain tag glob (letters, digits, `_ . : - *`), must not be only wildcards
 * and dots, and must be scoped to the route: it is the route's tag prefix (`/a/b-c` -> `a_b_c`),
 * bare or as `route:<prefix>`, either alone or followed by a separator (`_ . : -`). The separator
 * keeps `/home` from reaching `homepage_*` with `home*`. A route with no tag prefix (unknown, or
 * `/`) may invalidate nothing. Matching is an anchored glob
 * ([StateStore.invalidationMatchesResource]), so the prefix confines the match.
 */
internal fun isUntrustedInvalidationAllowed(tagPattern: String, currentRoute: String): Boolean {
  if (tagPattern.isEmpty() || tagPattern.all { it == '*' || it == '.' }) return false
  if (!tagPattern.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it in "_.:-*" }) {
    return false
  }
  val cleanRoute = currentRoute.trim('/').replace(Regex("[/.-]"), "_")
  if (cleanRoute.isEmpty()) return false
  fun scopedTo(prefix: String) =
    tagPattern == prefix ||
      (tagPattern.startsWith(prefix) && tagPattern[prefix.length] in INVALIDATION_TAG_SEPARATORS)
  return scopedTo(cleanRoute) || scopedTo("route:$cleanRoute")
}

private const val INVALIDATION_TAG_SEPARATORS = "_.:-"

/**
 * Runs [block] on the dispatcher's [engine], else the viewport's, else a temporary engine over
 * [stateStore]. Route trust lives on the store ([StateStore.setRouteTrusted]), so all three read
 * through the same sandbox.
 */
private inline fun <T> withExpressionEngine(
  stateStore: StateStore,
  engine: AotEngine?,
  viewportState: AetherHostState?,
  block: (AotEngine) -> T,
): T {
  val active = engine ?: viewportState?.getOrCreateEngine(stateStore)
  if (active != null) return block(active)
  val tmp = AotEngine(stateStore)
  try {
    return block(tmp)
  } finally {
    tmp.destroy()
  }
}

/**
 * The stored-string result of the compiled [expr] AST with [rowScope]'s loop variables in scope, or
 * empty when it does not evaluate. The proto is evaluated as is; it is never printed back to
 * source.
 */
internal fun evaluateExprAst(
  expr: ClientExpr,
  stateStore: StateStore,
  engine: AotEngine?,
  viewportState: AetherHostState?,
  rowScope: ClientRowScope = ClientRowScope.NONE,
): String =
  try {
    withExpressionEngine(stateStore, engine, viewportState) {
      it.evaluateAstInRowScope(expr.rawBytes, rowScope)
    }
  } catch (e: Exception) {
    Log.w("Expression evaluation failed: ${e.message}")
    ""
  }

/** [AotEngine.evaluateStateWrites] for [expr], or [AotEngine.EvaluatedStateWrites.EMPTY]. */
internal fun evaluateExprStateWrites(
  expr: ClientExpr,
  stateStore: StateStore,
  engine: AotEngine?,
  viewportState: AetherHostState?,
  rowScope: ClientRowScope = ClientRowScope.NONE,
): AotEngine.EvaluatedStateWrites =
  try {
    withExpressionEngine(stateStore, engine, viewportState) {
      it.evaluateStateWrites(expr.rawBytes, rowScope)
    }
  } catch (e: Exception) {
    Log.w("State-write evaluation failed: ${e.message}")
    AotEngine.EvaluatedStateWrites.EMPTY
  }

/**
 * A cached 2xx resource response exactly as received: [contentType] and raw [body] bytes. A hit is
 * replayed through [StateStore.applyResourceResponse], the same decoder the network path uses, so a
 * protobuf response is never re-encoded as JSON.
 */
class CachedResource(
  val url: String,
  val contentType: String?,
  val body: ByteArray,
  val timestamp: Long = System.currentTimeMillis(),
  /**
   * [url] resolved against the base URL when it was fetched: the server it came from. A relative
   * [url] names a different server in a developer host's origin session (the base URL follows the
   * session), so only a request resolving to the same absolute URL may replay it.
   */
  val resolvedUrl: String? = null,
) {
  /**
   * Whether this entry answers a request for [requested] now: the same URL as written, resolving to
   * the same server it was fetched from.
   */
  fun answers(requested: String, configuredBaseUrl: String? = null): Boolean =
    url == requested &&
      resolvedUrl == RuntimeEnv.resolve(requested, configuredBaseUrl?.ifEmpty { null })
}

object ResourceCacheManager {
  private val cache = java.util.concurrent.ConcurrentHashMap<String, CachedResource>()
  private val registeredUrls = java.util.concurrent.ConcurrentHashMap<String, String>()

  fun get(resourceId: String): CachedResource? = cache[resourceId]

  /** [resolvedUrl] is the absolute URL [body] was fetched from; by default [url] resolved now. */
  fun put(
    resourceId: String,
    url: String,
    contentType: String?,
    body: ByteArray,
    timestamp: Long = System.currentTimeMillis(),
    resolvedUrl: String? = RuntimeEnv.resolve(url),
  ): CachedResource {
    val entry =
      CachedResource(
        url = url,
        contentType = contentType,
        body = body,
        timestamp = timestamp,
        resolvedUrl = resolvedUrl,
      )
    cache[resourceId] = entry
    if (url.isNotEmpty()) {
      registeredUrls[resourceId] = url
    }
    return entry
  }

  fun registerUrl(resourceId: String, url: String) {
    if (resourceId.isNotEmpty() && url.isNotEmpty()) {
      registeredUrls[resourceId] = url
    }
  }

  fun getUrl(resourceId: String): String? = registeredUrls[resourceId] ?: cache[resourceId]?.url

  fun getAllResourceIds(): Set<String> {
    val ids = LinkedHashSet<String>()
    ids.addAll(cache.keys)
    ids.addAll(registeredUrls.keys)
    return ids
  }

  fun evict(resourceId: String): CachedResource? = cache.remove(resourceId)

  /**
   * Drops every entry fetched from [origin] (`scheme://host:port`). A developer host calls this
   * when it closes that origin's session, so nothing the session fetched outlives it.
   */
  fun evictOrigin(origin: String) {
    cache.entries.removeAll { (_, entry) ->
      entry.resolvedUrl?.let { RouteResolver.sameOrigin(it, origin) } == true
    }
  }

  fun clear() {
    cache.clear()
    registeredUrls.clear()
  }
}

/**
 * Host-driven back and forward history (NAVIGATE `history_delta`). The host app's is
 * [NavigationHistoryStack]; a developer host's origin session gets one of its own
 * ([AetherHostState.navigationHistory]).
 */
open class NavigationHistory {
  private val backStack = java.util.concurrent.CopyOnWriteArrayList<String>()
  private val forwardStack = java.util.concurrent.CopyOnWriteArrayList<String>()

  fun recordPush(route: String) {
    if (route.isNotEmpty()) {
      backStack.add(route)
      forwardStack.clear()
    }
  }

  fun recordReplace(route: String) {
    if (route.isNotEmpty()) {
      if (backStack.isNotEmpty()) {
        backStack[backStack.size - 1] = route
      } else {
        backStack.add(route)
      }
      forwardStack.clear()
    }
  }

  fun popBack(steps: Int = 1, fallbackCurrentRoute: String? = null): String? {
    var lastPopped: String? = null
    val count = steps.coerceAtLeast(1)
    for (i in 0 until count) {
      if (backStack.isNotEmpty()) {
        val popped = backStack.removeAt(backStack.size - 1)
        forwardStack.add(popped)
        lastPopped = popped
      } else if (i == 0 && !fallbackCurrentRoute.isNullOrEmpty()) {
        forwardStack.add(fallbackCurrentRoute)
        lastPopped = fallbackCurrentRoute
      }
    }
    return lastPopped
  }

  fun popForward(steps: Int = 1): String? {
    var target: String? = null
    val count = steps.coerceAtLeast(1)
    for (i in 0 until count) {
      if (forwardStack.isNotEmpty()) {
        target = forwardStack.removeAt(forwardStack.size - 1)
        backStack.add(target)
      }
    }
    return target
  }

  fun getForwardStack(): List<String> = forwardStack.toList()

  fun getBackStack(): List<String> = backStack.toList()

  fun clear() {
    backStack.clear()
    forwardStack.clear()
  }
}

/** The host app's history. */
object NavigationHistoryStack : NavigationHistory()

/**
 * Updates `sys.active_route` for an in-page `<Router>` transition. When switching between two
 * distinct non-empty routes, re-seeds `_aether_loc_route` and clears [RouterLocationRegistry]
 * (bumping `_aether_loc_epoch`) before publishing `sys.active_route` so stale same-route entries
 * and subscribers from the previous sub-route are dropped before the new sub-route observes it.
 * Initial `"" -> initialRoute` mounts preserve any host deep-link `_aether_loc_route` and stack.
 */
internal fun setInPageActiveRoute(stateStore: StateStore, newRoute: String) {
  if (stateStore.isClosed) return
  val oldActive = stateStore.getState("sys.active_route").orEmpty()
  if (oldActive.isNotEmpty() && newRoute.isNotEmpty() && oldActive != newRoute) {
    RouterLocationRegistry.seedRoute(stateStore, newRoute)
    RouterLocationRegistry.clear(stateStore)
  }
  stateStore.setState("sys.active_route", newRoute)
}

/**
 * The in-page route a back navigation of [steps] returns to, popping [history] for it, or null when
 * [currentActive] is not one of the page router's sub-routes or is its initial route (back then
 * leaves the screen, as before). The target is the newest in-page route left on the back stack,
 * else the router's initial route (`sys.initial_route`).
 */
internal fun inPageBackTarget(
  stateStore: StateStore,
  history: NavigationHistory,
  steps: Int,
  currentActive: String,
): String? {
  if (currentActive.isEmpty() || !isKnownInPageRoute(stateStore, currentActive)) return null
  val initial = stateStore.getState("sys.initial_route").orEmpty()
  fun same(a: String, b: String) = a.trimStart('/') == b.trimStart('/')
  val stack = history.getBackStack()
  // The entries before the current one (the stack's top is the current route when it was pushed).
  val prior =
    if (stack.lastOrNull()?.let { same(it, currentActive) } == true) stack.dropLast(1) else stack
  val target =
    prior.lastOrNull { isKnownInPageRoute(stateStore, it) }
      ?: initial.takeIf { it.isNotEmpty() && !same(it, currentActive) }
      ?: return null
  history.popBack(steps, currentActive)
  return target
}

/**
 * Fetches [url] for [resourceId] with a GET and drives `resource.<id>.{url,forceRefetch,data,
 * error,status}`, serving the cache unless [forceRefetch] or the cached entry is for another URL.
 *
 * The request prefers protobuf (`Accept: RESOURCE_ACCEPT`). The 2xx body is decoded and applied by
 * the shared core ([StateStore.applyResourceResponse], also used by iOS), which honors the
 * resource's `append_key` / `cursor_key`, writes the bare [resourceId] for non-paginated resources
 * as a layout-authored key under [trusted], and routes every other key through the server-response
 * gate. A body the core cannot decode (non-UTF-8 text, or protobuf without a `StateDelta`) fails
 * like an HTTP error: `status = "error"`, nothing cached.
 */
private fun isResourceRpcAllowed(
  url: String,
  targetUrl: String?,
  trusted: Boolean,
  isGuest: Boolean,
  viewportState: AetherHostState?,
  stateStore: StateStore,
): Boolean =
  if (!isGuest && viewportState == null) trusted
  else McpAppGuestRegistry.isOutboundRpcAllowed(url, targetUrl, viewportState, stateStore)

internal fun executeFetchResource(
  resourceId: String,
  url: String,
  forceRefetch: Boolean,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  trusted: Boolean,
  onStateChanged: (() -> Unit)? = null,
  targetBinding: String = "",
  errorStateKey: String = "",
  onSuccess: (() -> Unit)? = null,
  onError: (() -> Unit)? = null,
  configuredBaseUrl: String? = null,
  viewportState: AetherHostState? = null,
) {
  if (resourceId.isEmpty()) return
  val baseUrl = (configuredBaseUrl ?: viewportState?.serverBaseUrl)?.ifEmpty { null }
  val isGuest = McpAppGuestRegistry.isGuest(stateStore)
  val isolatedSession = isGuest || viewportState?.sessionOrigin != null
  stateStore.setState("resource.$resourceId.url", url)
  stateStore.setState("resource.$resourceId.forceRefetch", forceRefetch.toString())
  if (!isolatedSession) {
    ResourceCacheManager.registerUrl(resourceId, url)
  }

  // The continuations run on the main thread, like a server action's, and write through the gate
  // like any layout command: on an untrusted route a crafted `target_binding` or `error_state_key`
  // cannot reach renderer bookkeeping.
  val finishSuccess = {
    if (targetBinding.isNotEmpty()) {
      val v =
        stateStore.getState(resourceId) ?: stateStore.getState("resource.$resourceId.data") ?: ""
      stateStore.writeGatedState(targetBinding, v, StateWriteSource.LAYOUT_COMMAND, trusted)
    }
    onSuccess?.invoke()
  }
  val finishError = { msg: String ->
    if (errorStateKey.isNotEmpty()) {
      stateStore.writeGatedState(errorStateKey, msg, StateWriteSource.LAYOUT_COMMAND, trusted)
    }
    onError?.invoke()
  }

  // Only an entry fetched from this exact URL may be replayed: a paginated resource asks for a
  // different URL per page, and page 1's body must not answer a request for page 2. The hit is
  // replayed through the same core decoder as a network response, so it lands identically. Exact
  // means the same server too: in a developer host's origin session a relative URL resolves to the
  // session's server, and the host's body must not answer it (nor the reverse).
  val cached =
    if (!forceRefetch && !isolatedSession) {
      ResourceCacheManager.get(resourceId)?.takeIf { it.answers(url, baseUrl) }
    } else {
      null
    }
  if (cached != null) {
    if (
      stateStore.applyResourceResponse(resourceId, cached.contentType, cached.body, trusted) != null
    ) {
      finishSuccess()
      onStateChanged?.invoke()
      return
    }
    // Unreachable for entries this function stored; drop the entry and refetch.
    ResourceCacheManager.evict(resourceId)
  }

  if (url.isEmpty()) {
    stateStore.setResourceLoading(resourceId, false)
    stateStore.setState("resource.$resourceId.status", "loaded")
    finishSuccess()
    onStateChanged?.invoke()
    return
  }

  stateStore.setResourceLoading(resourceId, true)
  onStateChanged?.invoke()

  scope.launch(kotlinx.coroutines.Dispatchers.IO) {
    var succeeded = false
    var errorMsg = ""
    suspend fun fail(msg: String) {
      stateStore.setResourceError(resourceId, msg)
      withContext(kotlinx.coroutines.Dispatchers.Main) {
        finishError(msg)
        onStateChanged?.invoke()
      }
    }
    try {
      val targetUrl = RuntimeEnv.resolve(url, baseUrl)
      if (targetUrl == null) {
        Log.w("No Aether server base URL is configured for resource $resourceId")
        fail(INVALID_URL_MESSAGE)
        return@launch
      }
      if (!isResourceRpcAllowed(url, targetUrl, trusted, isGuest, viewportState, stateStore)) {
        Log.w("Blocked resource fetch for '$resourceId'")
        fail(if (isGuest) "Blocked by connectDomains" else "Blocked by allowedRpc")
        return@launch
      }
      if (isInsecureUntrustedRequest(targetUrl, trusted && !isGuest)) {
        Log.w("Untrusted route blocked from a plain-http resource fetch")
        fail(INSECURE_URL_MESSAGE)
        return@launch
      }
      val connection =
        Auth.openAuthorized(
          url = targetUrl,
          kind = AuthRequestKind.RESOURCE,
          appBaseUrl = RuntimeEnv.baseUrlOrNull(baseUrl),
          trusted = trusted,
          inSession = isolatedSession,
          open = {
            urlConnectionFactory(java.net.URL(targetUrl)).apply {
              requestMethod = "GET"
              connectTimeout = 5000
              readTimeout = 5000
              if (!trusted || isolatedSession) {
                useCaches = false
                instanceFollowRedirects = false
              }
              setRequestProperty("Accept", RESOURCE_ACCEPT)
              setRequestProperty("Accept-Language", resolveAcceptLanguageHeader())
            }
          },
        )
      try {
        val code = connection.responseCode
        if (code in 200..299) {
          val bytes = connection.inputStream.use { it.readBytes() }
          val contentType = connection.contentType
          val cacheable = stateStore.applyResourceResponse(resourceId, contentType, bytes, trusted)
          if (cacheable == null) {
            errorMsg = UNDECODABLE_BODY_MESSAGE
            stateStore.setResourceError(resourceId, errorMsg)
          } else {
            succeeded = true
            if (cacheable && !isolatedSession) {
              // The core never marks a paginated (append) resource cacheable, whose replay would
              // duplicate a page, nor a protobuf response with no `resourceId` value.
              ResourceCacheManager.put(resourceId, url, contentType, bytes, resolvedUrl = targetUrl)
            }
          }
        } else {
          Log.w("Resource GET $url failed with HTTP $code")
          errorMsg = DirectJniBridge.httpErrorMessage(code)
          stateStore.setResourceError(resourceId, errorMsg)
        }
      } finally {
        connection.disconnect()
      }
    } catch (e: Exception) {
      Log.e("Resource fetch failed ($url)", e)
      errorMsg = actionFailureMessage(e)
      stateStore.setResourceError(resourceId, errorMsg)
    }
    withContext(kotlinx.coroutines.Dispatchers.Main) {
      if (succeeded) {
        finishSuccess()
      } else {
        finishError(errorMsg)
      }
      onStateChanged?.invoke()
    }
  }
}

/**
 * Fetches each declarative screen resource in [resourceIds] whose effective URL resolves to a
 * non-empty string, enforcing untrusted RPC allowlists just like `COMMAND_TYPE_FETCH_RESOURCE`.
 */
internal fun fetchDeclarativeResources(
  resourceIds: List<String>,
  stateStore: StateStore,
  viewportState: AetherHostState?,
  scope: kotlinx.coroutines.CoroutineScope,
  onStateChanged: (() -> Unit)? = null,
  forceRefetch: Boolean = false,
) {
  if (resourceIds.isEmpty()) return
  // Fail closed like FETCH_RESOURCE: with no viewport to vouch for the route, it is untrusted.
  val isTrusted = viewportState?.isTrusted ?: false
  val isGuest = McpAppGuestRegistry.isGuest(stateStore)
  val isolatedSession = isGuest || viewportState?.sessionOrigin != null
  val configuredBaseUrl = viewportState?.serverBaseUrl?.ifEmpty { null }
  for (resId in resourceIds) {
    val url = stateStore.resolveRegisteredResourceUrl(resId) ?: ""
    if (url.isEmpty()) continue
    if (!McpAppGuestRegistry.isOutboundRpcAllowed(url, null, viewportState, stateStore)) {
      Log.w("Declarative resource '$resId' blocked: not on RPC/connectDomains allowlist.")
      continue
    }
    // The same request already in flight (a mount and a generation bump in the same frame, say)
    // lands for both; a second GET would only race it.
    if (
      !forceRefetch &&
        stateStore.getState("resource.$resId.status") == "loading" &&
        stateStore.getState("resource.$resId.url") == url
    ) {
      continue
    }
    // An entity set the global arena already holds (hydrated or edited on another screen) paints
    // from the arena, as on web (`rpc.ts`): replaying the cached response body would revert edits
    // made since it was fetched. Within `staleTimeMs` of that fetch nothing more is done; after it,
    // the server is asked again, never the cache.
    var force = forceRefetch
    if (!forceRefetch && stateStore.hydrateEntitySetFromArena(resId)) {
      val cached = if (!isolatedSession) ResourceCacheManager.get(resId) else null
      val staleTimeMs = stateStore.resourceStaleTimeMs(resId)
      val fresh =
        cached != null &&
          cached.answers(url, configuredBaseUrl) &&
          staleTimeMs > 0 &&
          System.currentTimeMillis() - cached.timestamp < staleTimeMs
      if (fresh) {
        onStateChanged?.invoke()
        continue
      }
      force = true
    }
    executeFetchResource(
      resourceId = resId,
      url = url,
      forceRefetch = force,
      stateStore = stateStore,
      scope = scope,
      trusted = isTrusted,
      onStateChanged = onStateChanged,
      viewportState = viewportState,
    )
  }
}

/**
 * Evicts every cached resource [tagPattern] covers ([StateStore.invalidationMatchesResource]: an
 * anchored glob over the id and the resource's tags, as on iOS and web) and refetches it, under the
 * trust of the route that issued the invalidation ([trusted]). An untrusted route on [currentRoute]
 * may only invalidate its own tags ([isUntrustedInvalidationAllowed]).
 */
internal fun executeInvalidateResources(
  tagPattern: String,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  trusted: Boolean,
  currentRoute: String = "",
  onStateChanged: (() -> Unit)? = null,
  configuredBaseUrl: String? = null,
  viewportState: AetherHostState? = null,
) {
  if (tagPattern.isEmpty()) return
  if (!trusted && !isUntrustedInvalidationAllowed(tagPattern, currentRoute)) {
    Log.w("Blocked cache invalidation outside the untrusted route's own tags")
    Log.v { "Blocked invalidation '$tagPattern' on route '$currentRoute'" }
    return
  }
  val isGuest = McpAppGuestRegistry.isGuest(stateStore)
  val isolatedSession = isGuest || viewportState?.sessionOrigin != null
  // The same records as iOS and web.
  stateStore.setState("sys.resources.invalidated", tagPattern)
  stateStore.setState("resource.invalidated.$tagPattern", System.currentTimeMillis().toString())
  val cachedIds =
    if (isolatedSession) {
      emptyList()
    } else {
      ResourceCacheManager.getAllResourceIds().filter {
        stateStore.invalidationMatchesResource(tagPattern, it)
      }
    }
  val registeredIds = stateStore.matchedRegisteredResourceIds(tagPattern)
  val matchedIds = LinkedHashSet<String>(cachedIds.size + registeredIds.size)
  matchedIds.addAll(cachedIds)
  matchedIds.addAll(registeredIds)
  for (resId in matchedIds) {
    val url =
      (if (!isolatedSession) ResourceCacheManager.getUrl(resId) else null)
        ?: stateStore.getState("resource.$resId.url")
        ?: stateStore.resolveRegisteredResourceUrl(resId)
        ?: ""
    if (url.isNotEmpty() && !isResourceRpcAllowed(url, null, trusted, isGuest, viewportState, stateStore)) {
      Log.w("INVALIDATE_RESOURCES refetch '$resId' blocked: not on allowlist.")
      continue
    }
    if (!isolatedSession) {
      ResourceCacheManager.evict(resId)
    }
    if (url.isNotEmpty()) {
      executeFetchResource(
        resourceId = resId,
        url = url,
        forceRefetch = true,
        stateStore = stateStore,
        scope = scope,
        trusted = trusted,
        onStateChanged = onStateChanged,
        configuredBaseUrl = configuredBaseUrl,
        viewportState = viewportState,
      )
    }
  }
  onStateChanged?.invoke()
}

/** Hands [url] to the system (browser, mail, dialer) instead of showing it in-app. */
internal fun openInSystemBrowser(context: android.content.Context?, url: String) {
  if (context == null) return
  try {
    context.startActivity(
      Intent(Intent.ACTION_VIEW, Uri.parse(url.trim())).apply {
        flags = Intent.FLAG_ACTIVITY_NEW_TASK
      }
    )
  } catch (e: Exception) {
    Log.w("No app can open the URL: ${e.message}")
  }
}

private val warnedNoOriginHandler = java.util.concurrent.atomic.AtomicBoolean(false)

/**
 * A `per_origin` app whose host opens no origin in a session is almost certainly set up wrong:
 * every such link then leaves the app. Said once, so the log isn't flooded.
 */
private fun warnNoOriginHandlerOnce() {
  if (warnedNoOriginHandler.compareAndSet(false, true)) {
    Log.w(
      "per_origin policy but the host opened no session (NavigationListener.onOpenOrigin): " +
        "opening other origins in the system browser"
    )
  }
}

/** Whether absolute [url] is on the origin [viewportState]'s routes come from. */
internal fun isSessionOrigin(url: String, viewportState: AetherHostState?): Boolean {
  val base = RuntimeEnv.baseUrlOrNull(viewportState?.serverBaseUrl) ?: return false
  return RouteResolver.sameOrigin(url.trim(), base)
}

/**
 * Navigates [router] to [path]. A route the router has no template for is resolved first
 * ([RouteResolver]: the installed copy, or the app's server) and pushed with its layout; its trust
 * waits in [viewportState] for the navigation command that shows it. [currentRoute], the screen
 * showing now, seeds an empty back stack so the system back gesture returns to it. A route nothing
 * can resolve is logged, not dropped silently.
 */
internal fun navigateToRoute(
  router: Router,
  path: String,
  replace: Boolean,
  transition: ScreenTransition,
  viewportState: AetherHostState?,
  layoutCache: LayoutCache?,
  scope: kotlinx.coroutines.CoroutineScope,
  onStateChanged: (() -> Unit)?,
  currentRoute: String,
) {
  scope.launch(jsDispatcher) {
    try {
      val inSession = viewportState?.sessionOrigin != null
      val hasLocaleOverride = !getAppCompatApplicationLocales().isEmpty
      if (!inSession && !hasLocaleOverride && router.hasRoute(path)) {
        // A registered template runs under the trust it was registered with, or untrusted.
        viewportState?.putPendingRouteTrust(
          path,
          router.registeredTrust(path) ?: AetherHostState.RouteTrust(false, emptyList(), path),
        )
        router.seedRoot(currentRoute)
        if (replace) router.replace(path, emptyList(), transition)
        else router.push(path, emptyList(), transition)
      } else {
        val route =
          withContext(Dispatchers.IO) {
            RouteResolver.resolve(
              path,
              layoutCache,
              viewportState?.serverBaseUrl,
              inSession = inSession,
            )
          }
        if (route == null) {
          Log.w("Navigation failed: no installed or served layout for the route")
          Log.v { "Unresolved route: '$path'" }
          return@launch
        }
        val trust = AetherHostState.RouteTrust(route.isTrusted, route.allowedRpc, path)
        viewportState?.putPendingRouteTrust(path, trust)
        router.seedRoot(currentRoute)
        if (!router.pushLayout(path, route.layoutBytes, transition, replace, trust)) {
          viewportState?.takePendingRouteTrust(path)
          Log.w("Navigation failed: the router did not queue the route")
          return@launch
        }
      }
      withContext(Dispatchers.Main) { onStateChanged?.invoke() }
    } catch (e: Exception) {
      Log.w("Navigation failed: ${e.message}")
    }
  }
}

internal fun triggerRoutePrefetch(
  targetUrl: String,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  scope: kotlinx.coroutines.CoroutineScope,
  viewportState: AetherHostState? = null,
) {
  if (targetUrl.isEmpty()) return
  val isTrusted = viewportState?.isTrusted ?: false
  val isGuest = McpAppGuestRegistry.isGuest(stateStore)
  val isolatedSession = isGuest || viewportState?.sessionOrigin != null
  val configuredBaseUrl = viewportState?.serverBaseUrl?.ifEmpty { null }
  stateStore.setState("prefetch.route.$targetUrl", "true")
  scope.launch(kotlinx.coroutines.Dispatchers.IO) {
    if (!isolatedSession && layoutCache != null) {
      runPrefetch(targetUrl, targetUrl, null, stateStore, layoutCache)
    }
    try {
      val httpUrl = RuntimeEnv.resolveRoute(targetUrl, configuredBaseUrl) ?: return@launch
      val connection =
        Auth.openAuthorized(
          url = httpUrl,
          kind = AuthRequestKind.ROUTE,
          appBaseUrl = RuntimeEnv.baseUrlOrNull(configuredBaseUrl),
          // The asking route's trust, not the target's (STATE_SEMANTICS.md §22 rule 1).
          trusted = isTrusted && !isolatedSession,
          inSession = isolatedSession,
          open = {
            urlConnectionFactory(java.net.URL(httpUrl)).apply {
              requestMethod = "GET"
              setRequestProperty("Accept-Language", resolveAcceptLanguageHeader())
              connectTimeout = 3000
              readTimeout = 3000
              if (!isTrusted || isolatedSession) {
                useCaches = false
                instanceFollowRedirects = false
              }
            }
          },
        )
      try {
        if (connection.responseCode in 200..299) {
          val body = connection.inputStream.use { it.readBytes() }
          // Bytes fetched without the user's identity are not the host's own response.
          if (isTrusted && !isolatedSession) {
            ResourceCacheManager.put(
              "prefetch:$targetUrl",
              targetUrl,
              connection.contentType,
              body,
              resolvedUrl = httpUrl,
            )
          }
        }
      } finally {
        connection.disconnect()
      }
    } catch (_: Exception) {}
  }
}

/**
 * Runs a handler's script payload on the script thread.
 *
 * This is the only path a script takes to the engine. It runs with the route's trust level and RPC
 * allowlist, so an untrusted script is confined exactly as its typed commands are. State the script
 * writes lands in the native store directly; [onStateChanged] is invoked on the main thread
 * afterwards, and every plugin call the script queued is dispatched through
 * [dispatchNativePluginCall].
 */
internal fun runActionScript(
  script: String,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  namespace: String = "",
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  engine: AotEngine? = null,
  viewportState: AetherHostState? = null,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  rowScope: ClientRowScope = ClientRowScope.NONE,
) {
  scope.launch(jsDispatcher) {
    val tempEngine = if (engine == null && viewportState == null) AotEngine(stateStore) else null
    try {
      val activeEngine = engine ?: viewportState?.getOrCreateEngine(stateStore) ?: tempEngine!!
      // The script and its result are server-authored and may carry user data, so neither is
      // logged.
      val effectiveNamespace =
        namespace.ifEmpty { viewportState?.currentRoute?.takeIf { it.isNotEmpty() } ?: "default_static" }
      val response =
        activeEngine.evaluateScript(
          script = script,
          namespaceId = effectiveNamespace,
          isTrusted = viewportState?.isTrusted ?: false,
          allowedRpc = viewportState?.allowedRpc ?: emptyList(),
          rowScope = rowScope,
        )
      McpAppGuestRegistry.notify(stateStore)
      withContext(Dispatchers.Main) { onStateChanged?.invoke() }
      for (call in response.pluginCallsList) {
        dispatchNativePluginCall(
          call = call,
          engine = activeEngine,
          viewportState = viewportState,
          scope = scope,
          context = context,
          onStateChanged = onStateChanged,
          stateStore = stateStore,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
        )
      }
    } catch (e: Exception) {
      Log.e("Action script failed", e)
    } finally {
      tempEngine?.destroy()
    }
  }
}

/**
 * [runActionScript] on the calling thread: evaluates [script] and dispatches the plugin calls it
 * queued before returning. The caller must be on the script thread ([jsDispatcher]); lifecycle
 * scopes use it so their scripts run inside the transaction that mounted them. State the script
 * writes lands in the store, where the caller's drain polls it; [onStateChanged] is not invoked.
 */
internal fun runActionScriptInline(
  script: String,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  namespace: String = "",
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  engine: AotEngine? = null,
  viewportState: AetherHostState? = null,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  rowScope: ClientRowScope = ClientRowScope.NONE,
) {
  val tempEngine = if (engine == null && viewportState == null) AotEngine(stateStore) else null
  try {
    val activeEngine = engine ?: viewportState?.getOrCreateEngine(stateStore) ?: tempEngine!!
    // The script and its result are server-authored and may carry user data, so neither is logged.
    val effectiveNamespace =
      namespace.ifEmpty { viewportState?.currentRoute?.takeIf { it.isNotEmpty() } ?: "default_static" }
    val response =
      activeEngine.evaluateScript(
        script = script,
        namespaceId = effectiveNamespace,
        isTrusted = viewportState?.isTrusted ?: false,
        allowedRpc = viewportState?.allowedRpc ?: emptyList(),
        rowScope = rowScope,
      )
    McpAppGuestRegistry.notify(stateStore)
    for (call in response.pluginCallsList) {
      dispatchNativePluginCall(
        call = call,
        engine = activeEngine,
        viewportState = viewportState,
        scope = scope,
        context = context,
        onStateChanged = onStateChanged,
        stateStore = stateStore,
        navigationListener = navigationListener,
        layoutCache = layoutCache,
      )
    }
  } catch (e: Exception) {
    Log.e("Action script failed", e)
  } finally {
    tempEngine?.destroy()
  }
}

/**
 * Sends [params] to the action endpoint and applies the response to [stateStore] on the main
 * thread.
 *
 * [transport] is `ServerActionParams.mobile_transport`: HTTP+JSON (the default) POSTs JSON to
 * [urlStr]; gRPC calls [grpcPath] through the host's [Grpc.transport] when one is registered, else
 * as gRPC-Web over HTTP to [endpointOrigin] (or the configured server). [timeoutMs], when positive,
 * bounds the gRPC call and is sent as `grpc-timeout`. [inSession] marks a route of an app a
 * developer host opened in a session of its own, which never uses the host's channel.
 *
 * On any failure the optimistic [snapshot] is restored when [rollbackOnError] is set,
 * [errorStateKey] receives the canonical error message (STATE_SEMANTICS §5),
 * `<errorStateKey>_status` the HTTP status (0 when there was no HTTP response) and, for gRPC,
 * `<errorStateKey>_code` the status code, [rollbackId] is set to `"true"`, and [onError] runs; on
 * success [onSuccess] runs after the response has been applied.
 *
 * Every state write -- target key, target binding, response body, error key, optimistic rollback,
 * rollback flag -- goes through [writeGatedState] under [isTrusted], so a failing request cannot be
 * used to set renderer bookkeeping (`rollback_id = "_aether_known_routes./admin"`) and an untrusted
 * route's response cannot leave its sandbox. Mirrors `executeServerAction` in the iOS SDK.
 */
private suspend fun executeServerAction(
  urlStr: String,
  params: Map<String, String>,
  targetKey: String?,
  stateStore: StateStore,
  isTrusted: Boolean,
  snapshot: Map<String, String>? = null,
  rollbackOnError: Boolean = false,
  rollbackId: String? = null,
  errorStateKey: String = "",
  targetBinding: String = "",
  configuredBaseUrl: String? = null,
  transport: Int = ACTION_TRANSPORT_HTTP_JSON,
  /**
   * `FormEncType` number of an HTTP body (`aether_prepare_server_action_request_with_encoding`).
   */
  encType: Int = 0,
  grpcPath: String = "",
  endpointOrigin: String = "",
  timeoutMs: Int = 0,
  inSession: Boolean = false,
  endpointAuth: Int = 0,
  onSuccess: (() -> Unit)? = null,
  onError: (() -> Unit)? = null,
  responseMode: Int = 0,
  method: Int = 0,
  extraHeaders: Map<String, String> = emptyMap(),
  rawBody: String? = null,
  responseBinding: String = "",
  httpErrorsSucceed: Boolean = false,
  responseAsText: Boolean = false,
  /** The dispatching route's path, kept with an offline-queued request (§6a). */
  routePath: String = "",
) {
  suspend fun fail(errorMsg: String, grpcCode: Int? = null, httpStatus: Int = 0) {
    withContext(Dispatchers.Main) {
      // One batch per outcome: subscribers see the error key, the rollback and the flag together
      // instead of rendering an intermediate state.
      stateStore.beginBatch()
      try {
        // `<r>.ok` / `<r>.status` before `on_error` too: `status` is `0` when no response arrived
        // (STATE_SEMANTICS.md §6), as on iOS and web.
        if (responseBinding.isNotEmpty()) {
          stateStore.writeGatedTypedState(
            responseBinding,
            "{\"ok\":false,\"status\":$httpStatus}",
            asJson = true,
            StateWriteSource.SERVER_ACTION,
            isTrusted,
          )
        }
        if (errorStateKey.isNotEmpty()) {
          stateStore.writeGatedState(
            errorStateKey,
            errorMsg,
            StateWriteSource.SERVER_ACTION,
            isTrusted,
          )
          stateStore.writeGatedState(
            "${errorStateKey}_status",
            httpStatus.toString(),
            StateWriteSource.SERVER_ACTION,
            isTrusted,
          )
          if (grpcCode != null) {
            stateStore.writeGatedState(
              "${errorStateKey}_code",
              grpcCode.toString(),
              StateWriteSource.SERVER_ACTION,
              isTrusted,
            )
          }
        }
        if (rollbackOnError && snapshot != null) {
          for ((k, v) in snapshot) {
            stateStore.writeGatedState(k, v, StateWriteSource.SERVER_ACTION, isTrusted)
          }
        }
        if (!rollbackId.isNullOrEmpty()) {
          // Either restore or discard the frame; leaving it on the stack would pin a stale
          // pre-mutation snapshot that a later reuse of the same rollbackId would merge into.
          if (rollbackOnError) {
            stateStore.rollbackEntityMutation(rollbackId)
          } else {
            stateStore.commitEntityMutation(rollbackId)
          }
        }
        if (!rollbackId.isNullOrEmpty()) {
          stateStore.writeGatedState(rollbackId, "true", StateWriteSource.SERVER_ACTION, isTrusted)
        }
      } finally {
        stateStore.commitBatch()
      }
      onError?.invoke()
    }
  }
  val isGrpc = transport == ACTION_TRANSPORT_GRPC
  // The HTTP request as sent, for the offline queue (STATE_SEMANTICS.md §6a); set once it is about
  // to go out, and cleared again as soon as any response arrives.
  var queueableRequest: (() -> Pair<Map<String, String>, ByteArray?>)? = null
  var queueableUrl = ""
  var queueableMethod = ""
  try {
    val prepared =
      DirectJniBridge.prepareServerActionRequest(
        if (isGrpc) ACTION_TRANSPORT_GRPC else ACTION_TRANSPORT_HTTP_JSON,
        urlStr,
        rollbackId.orEmpty(),
        params,
        encType,
      )
    if (isGrpc) {
      val outcome =
        executeGrpcCall(
          framedRequest = prepared.body,
          grpcPath = grpcPath.ifEmpty { DEFAULT_GRPC_PATH },
          rollbackId = rollbackId,
          endpointOrigin = endpointOrigin,
          configuredBaseUrl = configuredBaseUrl,
          timeoutMs = timeoutMs,
          isTrusted = isTrusted,
          inSession = inSession,
          endpointAuth = endpointAuth,
          targetKey = targetKey.orEmpty(),
          targetBinding = targetBinding,
          stateStore = stateStore,
        )
      if (outcome.grpcStatus != GRPC_STATUS_OK) {
        Log.w("gRPC server action failed with status ${outcome.grpcStatus}")
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        val isAuthAction =
          !isGuest &&
            (endpointAuth > 1 || (Auth.policy.enabled && endpointAuth != 1 && !inSession))
        if (outcome.grpcStatus == 16 && isAuthAction) {
          // §22 rule 6: without a provider `sys.auth.status` stays "unknown".
          if (Auth.hasProvider()) {
            withContext(Dispatchers.Main) { stateStore.markAuthSignedOut() }
          }
          fail("unauthenticated", outcome.grpcStatus)
        } else {
          fail(
            outcome.grpcMessage.ifEmpty { "gRPC error ${outcome.grpcStatus}" },
            outcome.grpcStatus,
          )
        }
        return
      }
      withContext(Dispatchers.Main) {
        if (!rollbackId.isNullOrEmpty()) {
          stateStore.commitEntityMutation(rollbackId)
        }
        onSuccess?.invoke()
      }
      return
    }

    // A relative URL is resolved against the host application's configured
    // server, which both callers read off the viewport state. There is no
    // fallback on a release build: see RuntimeEnv.
    val isGuest = McpAppGuestRegistry.isGuest(stateStore)
    val resolvedUrl = RuntimeEnv.resolve(urlStr, configuredBaseUrl)
    if (resolvedUrl == null) {
      Log.w("No Aether server base URL is configured for a relative serverAction URL")
      fail(INVALID_URL_MESSAGE)
      return
    }
    if (
      isGuest && !McpAppGuestRegistry.isOutboundRpcAllowed(urlStr, resolvedUrl, null, stateStore)
    ) {
      Log.w("MCP App guest blocked from a non-allowlisted serverAction")
      fail("Blocked by connectDomains")
      return
    }
    if (isInsecureUntrustedRequest(resolvedUrl, isTrusted && !isGuest)) {
      Log.w("Untrusted route blocked from a plain-http serverAction")
      fail(INSECURE_URL_MESSAGE)
      return
    }
    val isStaticJson =
      method == 0 &&
        urlStr.substringBefore('?').endsWith(".json") &&
        !urlStr.startsWith("/_aether/api/")
    val methodStr =
      when (method) {
        1 -> "GET"
        3 -> "PUT"
        4 -> "PATCH"
        5 -> "DELETE"
        6 -> "HEAD"
        else -> if (isStaticJson) "GET" else "POST"
      }
    val hasBody = !isStaticJson && (rawBody != null || (methodStr != "GET" && methodStr != "HEAD"))
    // A GET or HEAD has no body: its parameters ride on the query string, as on iOS and web.
    val url =
      URL(if (hasBody || isStaticJson) resolvedUrl else appendQueryParams(resolvedUrl, params))
    if (
      OfflineQueue.isQueueable(
        resolvedUrl = url.toString(),
        appBaseUrl = RuntimeEnv.baseUrlOrNull(configuredBaseUrl),
        method = methodStr,
        isGrpc = false,
        inSession = inSession || isGuest,
      )
    ) {
      queueableUrl = url.toString()
      queueableMethod = methodStr
      queueableRequest = {
        val headers = LinkedHashMap<String, String>()
        if (hasBody && rawBody == null) headers["Content-Type"] = prepared.contentType
        headers["Accept"] = prepared.accept
        for ((hk, hv) in extraHeaders) {
          if (!isForbiddenActionRequestHeader(hk)) headers[hk] = hv
        }
        headers to (if (hasBody) rawBody?.toByteArray(Charsets.UTF_8) ?: prepared.body else null)
      }
    }
    // The user's credentials, where the attachment rule allows them (STATE_SEMANTICS.md §22),
    // with one refresh and retry on a 401.
    val conn =
      Auth.openAuthorized(
        url = url.toString(),
        kind = AuthRequestKind.SERVER_ACTION,
        appBaseUrl = RuntimeEnv.baseUrlOrNull(configuredBaseUrl),
        trusted = isTrusted,
        endpointAuth = endpointAuth,
        inSession = inSession || isGuest,
        open = {
          urlConnectionFactory(url).apply {
            requestMethod = methodStr
            if (hasBody) {
              doOutput = true
              if (rawBody == null) {
                setRequestProperty("Content-Type", prepared.contentType)
              }
            }
            setRequestProperty("Accept", prepared.accept)
            // Forbidden headers never leave a typed action (STATE_SEMANTICS.md §6), as on iOS
            // and web.
            for ((hk, hv) in extraHeaders) {
              if (isForbiddenActionRequestHeader(hk)) continue
              setRequestProperty(hk, hv)
            }
            if (!isTrusted || isGuest) {
              useCaches = false
              instanceFollowRedirects = false
            }
          }
        },
        send = { conn ->
          if (hasBody) {
            val bodyBytes = rawBody?.toByteArray(Charsets.UTF_8) ?: prepared.body
            conn.outputStream.use { os -> os.write(bodyBytes) }
          }
        },
      )

    val responseCode = conn.responseCode
    // A response arrived: the server answered, so the action is never queued.
    queueableRequest = null
    val isOk = responseCode in 200..299
    if (responseBinding.isNotEmpty()) {
      withContext(Dispatchers.Main) {
        stateStore.writeGatedTypedState(
          responseBinding,
          "{\"ok\":$isOk,\"status\":$responseCode}",
          asJson = true,
          StateWriteSource.SERVER_ACTION,
          isTrusted,
        )
      }
    }
    if (isOk || httpErrorsSucceed) {
      val stream = if (isOk) conn.inputStream else (conn.errorStream ?: conn.inputStream)
      val responseBytes =
        if (responseCode == 204 || methodStr == "HEAD") ByteArray(0)
        else
          runCatching { stream?.use { it.readBytes() } ?: ByteArray(0) }.getOrDefault(ByteArray(0))
      if (responseMode == 2) {
        val bodyText = responseBytes.toString(Charsets.UTF_8)
        withContext(Dispatchers.Main) {
          stateStore.beginBatch()
          try {
            // `res.json()` lands as the value the body encodes, `res.text()` as the exact text:
            // neither is re-read from its spelling (a text body of `42` stays the string `42`).
            if (!targetKey.isNullOrEmpty()) {
              stateStore.writeGatedTypedState(
                targetKey,
                bodyText,
                asJson = !responseAsText,
                StateWriteSource.SERVER_ACTION,
                isTrusted,
              )
            }
            if (targetBinding.isNotEmpty()) {
              stateStore.writeGatedTypedState(
                targetBinding,
                bodyText,
                asJson = !responseAsText,
                StateWriteSource.SERVER_ACTION,
                isTrusted,
              )
            }
            if (!rollbackId.isNullOrEmpty()) {
              stateStore.commitEntityMutation(rollbackId)
            }
          } finally {
            stateStore.commitBatch()
          }
          onSuccess?.invoke()
        }
      } else {
        val contentType = conn.contentType
        val applied =
          withContext(Dispatchers.Main) {
            applyServerActionResponse(
              contentType,
              responseBytes,
              targetKey,
              targetBinding,
              stateStore,
              isTrusted,
            )
          }
        if (!applied) {
          Log.w("Server action response is not UTF-8 JSON (binary bodies are gRPC-only)")
          fail(UNDECODABLE_BODY_MESSAGE)
          return
        }
        withContext(Dispatchers.Main) {
          if (!rollbackId.isNullOrEmpty()) {
            stateStore.commitEntityMutation(rollbackId)
          }
          onSuccess?.invoke()
        }
      }
    } else {
      Log.w("Server action $methodStr $urlStr failed with HTTP $responseCode")
      val isAuthAction =
        endpointAuth > 1 ||
          Auth.kindFor(
            AuthRequestKind.SERVER_ACTION,
            url.toString(),
            RuntimeEnv.baseUrlOrNull(configuredBaseUrl),
            endpointAuth,
            isTrusted,
            inSession,
          ) != null
      if (responseCode == 401 && isAuthAction) {
        if (Auth.hasProvider()) {
          withContext(Dispatchers.Main) { stateStore.markAuthSignedOut() }
        }
        fail("unauthenticated", httpStatus = responseCode)
      } else {
        fail(DirectJniBridge.httpErrorMessage(responseCode), httpStatus = responseCode)
      }
    }
  } catch (e: kotlinx.coroutines.CancellationException) {
    throw e
  } catch (e: Exception) {
    // No response arrived for an action the app queues while offline: keep the exact request for
    // replay, with its optimistic edits applied, instead of failing it (STATE_SEMANTICS.md §6a).
    val request = queueableRequest
    if (request != null && e is java.io.IOException) {
      val (headers, body) = request()
      if (
        OfflineQueue.enqueue(
          url = queueableUrl,
          method = queueableMethod,
          headers = headers,
          body = body,
          endpointAuth = endpointAuth,
          trusted = isTrusted,
          appBaseUrl = RuntimeEnv.baseUrlOrNull(configuredBaseUrl),
          route = routePath,
          rollbackId = rollbackId,
          stateStore = stateStore,
        )
      ) {
        Log.v { "Server action to $urlStr queued offline (${networkErrorKind(e)})" }
        return
      }
    }
    // The raw error (and the URL) go to the dev log only; the state key gets the canonical message.
    Log.e("Error executing a server action ($urlStr)", e)
    if (isGrpc) {
      fail(actionFailureMessage(e), GRPC_STATUS_UNAVAILABLE)
    } else {
      fail(actionFailureMessage(e))
    }
  }
}

/**
 * [url] with [params] appended as an `application/x-www-form-urlencoded` query string (after any
 * query it already has); [url] itself when there are none.
 */
internal fun appendQueryParams(url: String, params: Map<String, String>): String {
  if (params.isEmpty()) return url
  val query =
    params.entries.joinToString("&") { (k, v) ->
      java.net.URLEncoder.encode(k, "UTF-8") + "=" + java.net.URLEncoder.encode(v, "UTF-8")
    }
  val hashAt = url.indexOf('#')
  val base = if (hashAt >= 0) url.substring(0, hashAt) else url
  val fragment = if (hashAt >= 0) url.substring(hashAt) else ""
  val sep = if (base.contains('?')) "&" else "?"
  return base + sep + query + fragment
}

/** `aether_common::http_errors::INVALID_URL_MESSAGE`. */
internal const val INVALID_URL_MESSAGE = "Invalid URL"

/** `aether_common::http_errors::UNDECODABLE_BODY_MESSAGE`. */
internal const val UNDECODABLE_BODY_MESSAGE = "Undecodable response body"

/** An untrusted route's plain-http request was refused; iOS `ServerActionError.insecureUrl`. */
internal const val INSECURE_URL_MESSAGE = "Insecure URL"

/**
 * The canonical error-key message for [e], a failure before any HTTP response arrived
 * (STATE_SEMANTICS §5): `Invalid URL` for a malformed URL, else `Network error: <kind>`.
 */
internal fun actionFailureMessage(e: Throwable): String =
  if (e is java.net.MalformedURLException) INVALID_URL_MESSAGE
  else DirectJniBridge.networkErrorMessage(networkErrorKind(e))

/** Maps a JVM networking exception onto the fixed `NetworkErrorKind` token set. */
internal fun networkErrorKind(e: Throwable): String =
  when (e) {
    // Before InterruptedIOException, which it extends.
    is java.net.SocketTimeoutException -> "timeout"
    is java.net.UnknownHostException -> "dns"
    is javax.net.ssl.SSLException -> "tls"
    is java.net.ConnectException,
    is java.net.NoRouteToHostException,
    is java.net.PortUnreachableException -> "offline"
    is java.io.InterruptedIOException -> "aborted"
    else -> "unknown"
  }

/**
 * Makes one gRPC server-action call and applies its response, returning the outcome; a non-OK
 * status has applied nothing. Uses the host's [Grpc.transport] when one is registered, else the
 * built-in gRPC-Web transport ([executeGrpcWebCall]). A session's route ([inSession]) and an MCP
 * App guest always use gRPC-Web: the host's channel carries the host's credentials.
 */
private suspend fun executeGrpcCall(
  framedRequest: ByteArray,
  grpcPath: String,
  rollbackId: String?,
  endpointOrigin: String,
  configuredBaseUrl: String?,
  timeoutMs: Int,
  isTrusted: Boolean,
  inSession: Boolean,
  endpointAuth: Int,
  targetKey: String,
  targetBinding: String,
  stateStore: StateStore,
): GrpcActionOutcome {
  val baseMetadata = buildMap {
    put("x-aether-platform", "android")
    if (!rollbackId.isNullOrEmpty()) put("x-aether-rollback-id", rollbackId)
    if (timeoutMs > 0) put("grpc-timeout", "${timeoutMs}m")
  }
  // The user's credentials ride as metadata where the attachment rule allows them
  // (STATE_SEMANTICS.md §22); an `UNAUTHENTICATED` answer refreshes them once and retries once.
  val isGuest = McpAppGuestRegistry.isGuest(stateStore)
  val targetUrl =
    endpointOrigin.trimEnd('/').ifEmpty { null }?.let { it + grpcPath }
      ?: RuntimeEnv.resolve(grpcPath, configuredBaseUrl)
  if (
    isGuest &&
      (targetUrl == null ||
        !McpAppGuestRegistry.isOutboundRpcAllowed(grpcPath, targetUrl, null, stateStore))
  ) {
    return GrpcActionOutcome(GRPC_STATUS_UNAVAILABLE, "Blocked by connectDomains", "", null)
  }
  val attached = targetUrl?.let {
    Auth.attach(
      url = it,
      kind = AuthRequestKind.SERVER_ACTION,
      appBaseUrl = RuntimeEnv.baseUrlOrNull(configuredBaseUrl),
      trusted = isTrusted,
      endpointAuth = endpointAuth,
      inSession = inSession || isGuest,
    )
  }
  fun withCredential(credential: Credential?): Map<String, String> =
    if (credential == null) baseMetadata
    else baseMetadata + credential.headers.mapKeys { it.key.lowercase() }
  val isolatedSession = inSession || isGuest
  val first =
    executeGrpcAttempt(
      framedRequest,
      grpcPath,
      withCredential(attached?.credential),
      endpointOrigin,
      configuredBaseUrl,
      timeoutMs,
      isTrusted,
      isolatedSession,
      isGuest,
      targetKey,
      targetBinding,
      stateStore,
    )
  if (first.grpcStatus != GRPC_STATUS_UNAUTHENTICATED || attached == null) return first
  val fresh = Auth.refresh(attached) ?: return first
  return executeGrpcAttempt(
    framedRequest,
    grpcPath,
    withCredential(fresh),
    endpointOrigin,
    configuredBaseUrl,
    timeoutMs,
    isTrusted,
    isolatedSession,
    isGuest,
    targetKey,
    targetBinding,
    stateStore,
  )
}

/** One gRPC call of [executeGrpcCall], with [metadata] as given. */
private suspend fun executeGrpcAttempt(
  framedRequest: ByteArray,
  grpcPath: String,
  metadata: Map<String, String>,
  endpointOrigin: String,
  configuredBaseUrl: String?,
  timeoutMs: Int,
  isTrusted: Boolean,
  inSession: Boolean,
  isGuest: Boolean,
  targetKey: String,
  targetBinding: String,
  stateStore: StateStore,
): GrpcActionOutcome {
  val host = if (inSession || isGuest) null else Grpc.transport
  if (host == null) {
    return executeGrpcWebCall(
      framedRequest,
      grpcPath,
      metadata,
      endpointOrigin,
      configuredBaseUrl,
      timeoutMs,
      isTrusted,
      isGuest,
      targetKey,
      targetBinding,
      stateStore,
    )
  }
  // The host channel frames messages itself: hand it the bare `FormData`.
  val request = framedRequest.copyOfRange(GRPC_FRAME_HEADER_BYTES, framedRequest.size)
  val response =
    try {
      if (timeoutMs > 0) {
        kotlinx.coroutines.withTimeout(timeoutMs.toLong()) {
          host.unaryCall(grpcPath, request, metadata)
        }
      } else {
        host.unaryCall(grpcPath, request, metadata)
      }
    } catch (e: GrpcException) {
      return GrpcActionOutcome(e.code, e.message.orEmpty(), "", null)
    } catch (e: kotlinx.coroutines.TimeoutCancellationException) {
      return GrpcActionOutcome(GRPC_STATUS_DEADLINE_EXCEEDED, "Deadline exceeded", "", null)
    }
  return withContext(Dispatchers.Main) {
    stateStore.applyActionResponse(response, targetKey, targetBinding, isTrusted)
  }
}

/**
 * The built-in gRPC transport: a gRPC-Web POST (`application/grpc-web+proto`) over the SDK's HTTP
 * stack, to [endpointOrigin] + [grpcPath], or [grpcPath] resolved against the configured server.
 *
 * gRPC-Web rather than gRPC because `HttpURLConnection` cannot read HTTP/2 trailers; the status
 * arrives either as `grpc-status` / `grpc-message` headers (a trailers-only response) or in the
 * trailer frame at the end of the body, both of which the core reads. The service needs a gRPC-Web
 * capable front (Envoy, ConnectRPC, GFE, ...).
 */
private suspend fun executeGrpcWebCall(
  framedRequest: ByteArray,
  grpcPath: String,
  metadata: Map<String, String>,
  endpointOrigin: String,
  configuredBaseUrl: String?,
  timeoutMs: Int,
  isTrusted: Boolean,
  isGuest: Boolean,
  targetKey: String,
  targetBinding: String,
  stateStore: StateStore,
): GrpcActionOutcome {
  val origin = endpointOrigin.trimEnd('/')
  val resolvedUrl =
    if (origin.isNotEmpty()) {
      origin + grpcPath
    } else {
      RuntimeEnv.resolve(grpcPath, configuredBaseUrl)
        ?: throw IllegalStateException(
          "No Aether server base URL is configured for a gRPC server action"
        )
    }
  if (isInsecureUntrustedRequest(resolvedUrl, isTrusted && !isGuest)) {
    Log.w("Untrusted route blocked from a plain-http gRPC call")
    return GrpcActionOutcome(GRPC_STATUS_UNAVAILABLE, INSECURE_URL_MESSAGE, "", null)
  }
  val conn = urlConnectionFactory(URL(resolvedUrl))
  conn.requestMethod = "POST"
  conn.doOutput = true
  conn.setRequestProperty("Content-Type", GRPC_WEB_CONTENT_TYPE)
  conn.setRequestProperty("Accept", GRPC_WEB_CONTENT_TYPE)
  conn.setRequestProperty("x-grpc-web", "1")
  for ((k, v) in metadata) conn.setRequestProperty(k, v)
  if (timeoutMs > 0) {
    conn.connectTimeout = timeoutMs
    conn.readTimeout = timeoutMs
  }
  if (!isTrusted || isGuest) {
    conn.useCaches = false
    conn.instanceFollowRedirects = false
  }
  val responseCode: Int
  val body: ByteArray
  try {
    conn.outputStream.use { os -> os.write(framedRequest) }
    responseCode = conn.responseCode
    body =
      if (responseCode == 200) conn.inputStream.use { it.readBytes() }
      else (conn.errorStream?.use { it.readBytes() } ?: ByteArray(0))
  } catch (e: java.net.SocketTimeoutException) {
    return GrpcActionOutcome(GRPC_STATUS_DEADLINE_EXCEEDED, "Deadline exceeded", "", null)
  }
  val headerStatus = conn.getHeaderField("grpc-status")
  if (responseCode != 200 && headerStatus.isNullOrEmpty()) {
    val code = grpcStatusForHttpStatus(responseCode)
    return GrpcActionOutcome(code, DirectJniBridge.httpErrorMessage(responseCode), "", null)
  }
  val contentType = conn.contentType?.ifEmpty { null } ?: GRPC_WEB_CONTENT_TYPE
  return withContext(Dispatchers.Main) {
    stateStore.applyGrpcActionResponse(
      contentType = contentType,
      body = body,
      grpcStatus = headerStatus,
      grpcMessage = conn.getHeaderField("grpc-message"),
      targetKey = targetKey,
      targetBinding = targetBinding,
      isTrusted = isTrusted,
    )
  }
}

/** The gRPC status for an HTTP error with no `grpc-status`, per the gRPC HTTP/2 spec's table. */
private fun grpcStatusForHttpStatus(httpStatus: Int): Int =
  when (httpStatus) {
    400 -> 13 // INTERNAL
    401 -> 16 // UNAUTHENTICATED
    403 -> 7 // PERMISSION_DENIED
    404 -> 12 // UNIMPLEMENTED
    429,
    502,
    503,
    504 -> GRPC_STATUS_UNAVAILABLE
    else -> 2 // UNKNOWN
  }

/**
 * `Accept` for `FETCH_RESOURCE`: protobuf (a `LayoutResponse` or bare `StateDelta`) preferred, JSON
 * welcome. The header iOS sends (`resourceAccept`). Server actions take theirs from the core
 * (`aether_prepare_server_action_request`): `application/json` over HTTP.
 */
internal const val RESOURCE_ACCEPT = "application/x-protobuf, application/json;q=0.9"

/** `ActionTransport.ACTION_TRANSPORT_HTTP_JSON` (`layout.proto`). */
private const val ACTION_TRANSPORT_HTTP_JSON = 1

/** `ActionTransport.ACTION_TRANSPORT_GRPC` (`layout.proto`). */
internal const val ACTION_TRANSPORT_GRPC = 2

/** The method an endpoint configured as gRPC calls when it names none. */
internal const val DEFAULT_GRPC_PATH = "/aetherux.protocol.AetherActionService/SubmitAction"

/** What the built-in transport sends and accepts. */
internal const val GRPC_WEB_CONTENT_TYPE = "application/grpc-web+proto"

/** A gRPC length-prefixed message starts with a flags byte and a 4-byte big-endian length. */
private const val GRPC_FRAME_HEADER_BYTES = 5

private const val GRPC_STATUS_OK = 0
private const val GRPC_STATUS_DEADLINE_EXCEEDED = 4
private const val GRPC_STATUS_UNAVAILABLE = 14
private const val GRPC_STATUS_UNAUTHENTICATED = 16

/**
 * Applies a successful server-action response to [stateStore] via the shared Rust core, with the
 * same semantics as the web runtime (`rpc.ts`) and the iOS SDK.
 *
 * Returns `false`, having written nothing, when the body is not valid UTF-8 or is a protobuf / gRPC
 * body, which no HTTP+JSON endpoint answers.
 */
internal fun applyServerActionResponse(
  contentType: String?,
  body: ByteArray,
  targetKey: String?,
  targetBinding: String,
  stateStore: StateStore,
  trusted: Boolean,
): Boolean =
  stateStore.applyServerActionResponse(
    contentType = contentType,
    body = body,
    targetKey = targetKey ?: "",
    targetBinding = targetBinding,
    isTrusted = trusted,
  )

/** Encodes [values] as a flat JSON object of strings via the shared Rust core (`serde_json`). */
internal fun encodeJsonStringMap(values: Map<String, String>): String =
  DirectJniBridge.formDataJson(values)

/** The implicit form a field belongs to when it names none and sits under no `<form>`. */
internal const val DEFAULT_FORM_ID = "default"

/** `form_id` (tag 145); empty when the node names none. */
internal fun UpbNode.explicitFormId(vp: Long): String = formIdStr(vp)

/** The id of [this] when it is a `<form>` (`SEMANTIC_TAG_FORM`) with a non-empty id, else null. */
private fun UpbNode.namedFormId(vp: Long): String? {
  if (semanticTag(vp) != SemanticTag.SEMANTIC_TAG_FORM_VALUE) return null
  return id(vp).takeIf { it.isNotEmpty() }
}

/** The nearest ancestor lowered from `<form>`, or an invalid node when there is none. */
internal fun UpbNode.enclosingFormNode(vp: Long): UpbNode {
  var n = parent(vp)
  while (n.isValid) {
    if (n.semanticTag(vp) == SemanticTag.SEMANTIC_TAG_FORM_VALUE) return n
    n = n.parent(vp)
  }
  return n
}

/**
 * The form this node belongs to: its explicit `form_id`, else the id of the nearest enclosing
 * `<form>` whose id is non-empty (id-less `<form>` nodes are transparent), else [DEFAULT_FORM_ID].
 * The same resolution as iOS `owningFormId` and web's `closest('form')`, so a submit button inside
 * a row inside the form still submits it.
 */
internal fun UpbNode.owningFormId(vp: Long): String {
  val explicit = explicitFormId(vp)
  if (explicit.isNotEmpty()) return explicit
  var n = parent(vp)
  while (n.isValid) {
    n.namedFormId(vp)?.let {
      return it
    }
    n = n.parent(vp)
  }
  return DEFAULT_FORM_ID
}

/**
 * The state key a form member's value lives under: its `value` binding, else its `checked` binding,
 * else `input_state_key` (how every toggle, slider, radio and picker binds), else null. Shared by
 * form collection and reset; the same order iOS resolves.
 */
internal fun UpbNode.formFieldStateKey(vp: Long): String? =
  listOf(
      typedStateBindings["value"]?.stateKey,
      typedStateBindings["selected"]?.stateKey,
      typedStateBindings["checked"]?.stateKey,
      inputStateKeyStr(vp),
    )
    .firstOrNull { !it.isNullOrEmpty() }

/**
 * Visits, in document order, every node of the tree under [vp] whose resolved owner is [formId].
 * Mirrors iOS `forEachFormMember`: the nearest named `<form>` (or a non-default container whose id
 * matches [formId]) is carried down, so [DEFAULT_FORM_ID] never swallows fields inside a named
 * `<form>`.
 */
internal fun forEachFormMember(formId: String, vp: Long, body: (UpbNode) -> Unit) {
  if (vp == 0L) return
  val root = UpbBridge.rootNode(vp)
  if (!root.isValid) return
  fun walk(n: UpbNode, ancestorFormId: String) {
    if (!n.isValid) return
    val childAncestor =
      n.namedFormId(vp)
        ?: (if (formId != DEFAULT_FORM_ID && n.id(vp) == formId) formId else null)
        ?: ancestorFormId
    val owner = n.explicitFormId(vp).ifEmpty { childAncestor }
    if (owner == formId) {
      body(n)
    }
    val count = n.childCount(vp)
    for (i in 0 until count) {
      walk(n.child(vp, i), childAncestor)
    }
  }
  walk(root, DEFAULT_FORM_ID)
}

/**
 * The field values of the form [formNodeId] (empty = [DEFAULT_FORM_ID]), keyed by field name and
 * sorted so the same form always serialises to the same string.
 *
 * Registered fields win: a mounted text field's registration carries its live draft, which the
 * store only sees on focus loss. The arena walk then adds every other member that names a field
 * (`form_field_name`, tag 144): a node whose resolved owner is the target form. A member's value is
 * read from its `value` / `checked` / `input_state_key` state binding, else from the state under
 * its own field name, else it is the authored `text_value`. State is read through [controlReadKey]
 * under [trusted] so an untrusted route's `storage.` field submits its sandboxed value. Mirrors iOS
 * `collectFormData`.
 */
internal fun collectFormData(
  formNodeId: String,
  viewportState: AetherHostState?,
  stateStore: StateStore,
  trusted: Boolean = viewportState?.isTrusted ?: false,
): Map<String, String> {
  val targetFormId = formNodeId.ifEmpty { DEFAULT_FORM_ID }
  val fields = java.util.TreeMap<String, String>()
  viewportState?.getFormData(targetFormId)?.let { fields.putAll(it) }
  val vp = viewportState?.getRawHandleOrZero() ?: 0L
  forEachFormMember(targetFormId, vp) { member ->
    val fieldName = member.formFieldNameStr(vp)
    if (fieldName.isNotEmpty() && !fields.containsKey(fieldName)) {
      val stateKey = member.formFieldStateKey(vp) ?: fieldName
      val readKey = controlReadKey(stateKey, trusted)
      fields[fieldName] = stateStore.getState(readKey) ?: member.textValueStr(vp) ?: ""
    }
  }
  return fields
}

/**
 * [fields] as the JSON object `SERIALIZE_FORM` and a submit button store: string values under
 * sorted keys, the one form encoding every platform shares (web serialises the DOM form to the same
 * object; iOS `formDataJson`). A `FormData` proto was considered and dropped: only Google clients
 * would ever speak it, while every server already reads the JSON form.
 */
internal fun formDataJson(fields: Map<String, String>): String =
  encodeJsonStringMap(fields.toSortedMap())

/**
 * `SCROLL_INTO_VIEW` of the node [targetId]: reveals a row past a repeater's window first, scrolls
 * a lazy ScrollView by item, else the eager root scroll by the node's registered coordinates.
 */
internal fun scrollIntoViewById(
  scope: kotlinx.coroutines.CoroutineScope,
  stateStore: StateStore,
  viewportState: AetherHostState?,
  targetId: String,
  animated: Boolean,
  alignBlock: String,
) {
  stateStore.setState("scroll.$targetId.align_block", alignBlock)
  val viewportId = ScrollRegistry.idFor(viewportState)
  val lazyTarget = ScrollRegistry.findLazyScrollTarget(viewportId, targetId)
  if (scrollToUnmountedRow(scope, viewportState, viewportId, targetId, animated, alignBlock)) {
    // A row past a repeater's window: mounted first, then scrolled to.
  } else if (lazyTarget != null) {
    // A lazy ScrollView may not have composed the target yet, so it has no coordinates.
    scope.launch {
      try {
        ScrollRegistry.scrollLazyToId(
          viewportId,
          lazyTarget.first,
          lazyTarget.second,
          targetId,
          animated,
          alignBlock,
        )
      } catch (_: Exception) {}
    }
  } else if (viewportId.isNotEmpty()) {
    val targetY = ScrollRegistry.getCoordinate(viewportId, targetId)
    val scrollViewY = ScrollRegistry.getScrollViewPosition(viewportId)
    val scrollState = ScrollRegistry.getScrollState(viewportId)
    if (targetY != null && scrollViewY != null && scrollState != null) {
      val baseOffset = targetY - scrollViewY
      val targetOffset =
        when (alignBlock) {
          "center" -> baseOffset - (scrollState.viewportSize / 2f)
          "end" -> baseOffset - scrollState.viewportSize.toFloat()
          else -> baseOffset
        }
      scope.launch {
        try {
          if (animated) {
            scrollState.animateScrollTo(targetOffset.toInt())
          } else {
            scrollState.scrollTo(targetOffset.toInt())
          }
        } catch (_: Exception) {}
      }
    }
  }
}

/**
 * Index scrolling of a scroll view that registered no [ScrollItemController] (vertical scrolls and
 * eager rows): resolves logical item `i` ([scrollLogicalItems]) to its node id and scrolls it into
 * view. Null when the target is not in the tree. "nearest" aligns as "start" here.
 */
internal fun scrollIntoViewItemController(
  scope: kotlinx.coroutines.CoroutineScope,
  stateStore: StateStore,
  viewportState: AetherHostState?,
  targetId: String,
): ScrollItemController? {
  val vs = viewportState ?: return null
  val vp = vs.getRawHandleOrZero()
  if (vp == 0L || targetId.isEmpty()) return null
  val target = upbFindById(vp, targetId)
  if (!target.isValid) return null
  fun items(): List<Pair<UpbNode, Long>> {
    val v = vs.getRawHandleOrZero()
    if (v == 0L) return emptyList()
    val t = upbFindById(v, targetId)
    return if (t.isValid) scrollLogicalItems(v, t) else emptyList()
  }
  return ScrollItemController(
    snapMode = target.scrollSnapMode(vp),
    count = { items().size },
    scrollTo = { index, align, animated ->
      val v = vs.getRawHandleOrZero()
      val id = items().getOrNull(index)?.first?.id(v).orEmpty()
      if (id.isNotEmpty()) {
        val block = if (align == "nearest") "start" else align
        scrollIntoViewById(scope, stateStore, vs, id, animated, block)
      }
    },
  )
}

/**
 * Executes a protobuf [ClientAction]: its typed [ClientCommand] list when it has one, otherwise its
 * script payload through the engine.
 *
 * The two encodings are exclusive. The compiler lowers a handler to commands all-or-nothing and
 * emits a script only when it cannot, so an action carrying both is a compiler defect: it is
 * reported once per [actionKey] and its commands win, because they are typed and bounded.
 *
 * An untrusted route's command list is capped at [SecurityConstants.MAX_ACTION_BATCH_UNTRUSTED],
 * the same ceiling BATCH and PARALLEL enforce on their children.
 */
internal fun handleProtoAction(
  action: ClientAction,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  namespace: String = "",
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  engine: AotEngine? = null,
  viewportState: AetherHostState? = null,
  currentPath: String? = null,
  actionKey: String? = null,
  depth: Int = 0,
  userInitiated: Boolean = true,
  /** The event payload bound as `$event` while the action runs (STATE_SEMANTICS.md §10). */
  event: InteractionEvent? = null,
  /** Originating UI interaction telemetry event, forwarded to [NavigationListener.onNavigate]. */
  telemetry: com.google.aetherux.adapter.TelemetryEvent? = null,
  /**
   * Runs a script payload on the calling thread and returns once it (and its plugin calls) ran,
   * instead of launching it on the script thread. For lifecycle scopes (STATE_SEMANTICS.md §11.1),
   * whose actions run inside the transaction; the caller must be on the script thread.
   */
  inlineScript: Boolean = false,
  /** See [handleProtoCommand]'s `formEncType`. */
  formEncType: Int = 0,
) {
  if (depth > SecurityConstants.MAX_RECURSION_DEPTH_TRUSTED) return
  // A gesture opens the viewport's transient activation window ([UserActivation]); a synthetic
  // dispatch (`userInitiated = false`, e.g. a script's `node.click()`) does not.
  if (userInitiated && depth == 0 && action.trigger in UserActivation.GESTURE_TRIGGERS) {
    viewportState?.userActivation?.notifyGesture()
  }
  val keyForTimer = actionKey ?: "proto:${action.trigger}:${action.hashCode()}"
  // Reported before the throttle/debounce early returns: carrying both encodings is a property
  // of the compiled action, and a handler throttled out on its first dispatch would otherwise
  // never report it.
  if ((action.commandsCount > 0 || action.hasCommandsRef()) && action.scriptPayload.isNotEmpty()) {
    reportDualEncoding(keyForTimer)
  }
  // `$event` rides on the row scope (captured now, at gesture time): the engine merges the two
  // `LiteralStruct`s, so every expression the action evaluates sees both.
  val evalScope = action.rowScope.withEvent(event)
  // `Action.once` (STATE_SEMANTICS.md §12): checked before the rate limits, and used up only when
  // the action actually runs.
  val onceKey: String? =
    if (!action.once) null
    else {
      val sessionKey =
        if (action.hasOnceKey()) {
          (engine ?: viewportState?.getOrCreateEngine(stateStore))
            ?.evaluateAstInRowScope(action.onceKey!!.rawBytes, evalScope)
            ?.takeIf { it.isNotEmpty() && it != "null" }
        } else null
      if (sessionKey != null) "key:$sessionKey"
      else "node:${System.identityHashCode(viewportState)}:$keyForTimer"
    }
  if (onceKey != null && OnceRegistry.hasFired(onceKey)) return

  val dispatch: () -> Unit = {
    if (onceKey != null && !OnceRegistry.markFired(onceKey)) {
      // A debounced duplicate that lost the race.
    } else
      run {
        // No viewport means no route to vouch for the layout: fail closed, as iOS does.
        val isTrusted = viewportState?.isTrusted ?: false
        val maxCommands =
          if (isTrusted) SecurityConstants.MAX_ACTION_BATCH_TRUSTED
          else SecurityConstants.MAX_ACTION_BATCH_UNTRUSTED
        // `commands_ref` names command-table entries that run after `commands`; the core evaluates
        // it
        // (in the list row's scope, `row_scope`) and looks the keys up, so the data-bound commands
        // arrive here already typed.
        val referenced =
          if (action.hasCommandsRef()) {
            val refEngine = engine ?: viewportState?.getOrCreateEngine(stateStore)
            if (refEngine == null) {
              Log.w("commands_ref skipped: no engine to evaluate it")
              emptyList()
            } else {
              refEngine.resolveCommandsRef(action.commandsRef!!.rawBytes, evalScope)
            }
          } else {
            emptyList()
          }
        val all =
          if (referenced.isEmpty()) action.commandsList else action.commandsList + referenced
        if (all.isNotEmpty()) {
          if (all.size > maxCommands) {
            Log.w(
              "Action truncated to $maxCommands commands " +
                "(received ${all.size}, trusted=$isTrusted)"
            )
          }
          for (cmd in all.take(maxCommands)) {
            try {
              // An action's own commands run at its depth (0 for a gesture), as on iOS and web;
              // each nested list runs one deeper (STATE_SEMANTICS.md §18, dispatch limits).
              handleProtoCommand(
                cmd = cmd,
                stateStore = stateStore,
                scope = scope,
                navigationListener = navigationListener,
                layoutCache = layoutCache,
                namespace = namespace,
                context = context,
                onStateChanged = onStateChanged,
                engine = engine,
                viewportState = viewportState,
                currentPath = currentPath ?: "",
                depth = depth,
                rowScope = evalScope,
                telemetry = telemetry,
                formEncType = formEncType,
              )
            } catch (e: SecurityException) {
              Log.w("Action command blocked by security boundary: ${e.message}")
            }
          }
        } else if (!action.hasCommandsRef() && action.scriptPayload.isNotEmpty() && inlineScript) {
          runActionScriptInline(
            script = action.scriptPayload,
            stateStore = stateStore,
            scope = scope,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            rowScope = evalScope,
          )
        } else if (!action.hasCommandsRef() && action.scriptPayload.isNotEmpty()) {
          runActionScript(
            script = action.scriptPayload,
            stateStore = stateStore,
            scope = scope,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            rowScope = evalScope,
          )
        }
      }
  }

  if (action.throttleMs > 0) {
    val now = System.currentTimeMillis()
    val lastRun = activeThrottles[keyForTimer] ?: 0L
    if (now - lastRun < action.throttleMs) return
    activeThrottles[keyForTimer] = now
  }
  if (action.debounceMs > 0) {
    activeTimers[keyForTimer]?.cancel()
    activeTimers[keyForTimer] = scope.launch {
      delay(action.debounceMs.toLong())
      activeTimers.remove(keyForTimer)
      dispatch()
    }
    return
  }
  dispatch()
}

/**
 * Directly executes a single protobuf [ClientCommand] across all 22 command types without any JSON
 * string conversions.
 *
 * [rowScope] is the dispatching action's `Action.row_scope`: `INVOKE_HOST_FUNCTION` args are
 * evaluated with it, and nested command lists inherit it.
 *
 * A command the route's policy refuses (a [SecurityException] from an untrusted SHARE, CAMERA or
 * CLIPBOARD without continuations) is skipped at whatever depth it sits, so the commands after it
 * in the same list (an action's, a BATCH's, a CONDITIONAL branch's) still run, as on iOS and web.
 */
internal fun handleProtoCommand(
  cmd: ClientCommand,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  namespace: String = "",
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  engine: AotEngine? = null,
  viewportState: AetherHostState? = null,
  currentPath: String? = null,
  depth: Int = 0,
  rowScope: ClientRowScope = ClientRowScope.NONE,
  telemetry: com.google.aetherux.adapter.TelemetryEvent? = null,
  /**
   * `FormEncType` number of the form submission this command runs for (the submitting button's
   * `form_enc_type`, else its form's), which a `SERVER_ACTION` without its own `enc_type` encodes
   * its HTTP body with; 0 outside a submission.
   */
  formEncType: Int = 0,
) {
  try {
    dispatchProtoCommand(
      cmd,
      stateStore,
      scope,
      navigationListener,
      layoutCache,
      namespace,
      context,
      onStateChanged,
      engine,
      viewportState,
      currentPath,
      depth,
      rowScope,
      telemetry,
      formEncType,
    )
  } catch (e: SecurityException) {
    Log.w("Command blocked by security boundary: ${e.message}")
  }
}

private fun dispatchProtoCommand(
  cmd: ClientCommand,
  stateStore: StateStore,
  scope: kotlinx.coroutines.CoroutineScope,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  context: android.content.Context?,
  onStateChanged: (() -> Unit)?,
  engine: AotEngine?,
  viewportState: AetherHostState?,
  currentPath: String?,
  depth: Int,
  rowScope: ClientRowScope,
  telemetry: com.google.aetherux.adapter.TelemetryEvent?,
  formEncType: Int,
) {
  // No viewport means no route to vouch for the layout: fail closed, as iOS does.
  val isTrusted = viewportState?.isTrusted ?: false
  if (
    depth > SecurityConstants.MAX_RECURSION_DEPTH_TRUSTED ||
      (!isTrusted && depth >= SecurityConstants.MAX_RECURSION_DEPTH_UNTRUSTED)
  ) {
    Log.w(
      "Max recursion depth reached for proto command dispatch " +
        "(depth=$depth, trusted=$isTrusted)"
    )
    return
  }
  if (cmd.once) {
    val sessionKey =
      if (cmd.hasOnceKey()) {
        evaluateExprAst(cmd.onceKey!!, stateStore, engine, viewportState, rowScope).takeIf {
          it.isNotEmpty() && it != "null"
        }
      } else null
    val onceKey =
      if (sessionKey != null) "key:$sessionKey"
      else "cmd:${System.identityHashCode(stateStore)}:${cmd.hashCode()}"
    if (!OnceRegistry.markFired(onceKey)) return
  }
  val safePath = currentPath?.takeIf { it.isNotEmpty() } ?: viewportState?.currentRoute.orEmpty()
  when (cmd.type) {
    CommandType.COMMAND_TYPE_SET_STATE -> {
      if (!cmd.hasSetStateParams()) return
      val p = cmd.setStateParams
      val key =
        if (p.keyExpr != null && p.keyExpr.rawBytes.isNotEmpty()) {
          val k = evaluateExprAst(p.keyExpr, stateStore, engine, viewportState, rowScope)
          if (k.startsWith("storage.") || k.startsWith("session.")) k else ""
        } else {
          p.key
        }
      if (key.isEmpty()) return
      val resolvedValue: String =
        if (p.hasValueExpr()) {
          evaluateExprStateWrites(p.valueExpr, stateStore, engine, viewportState, rowScope).value
        } else {
          // A literal is stored as written, as on iOS and web: `"state.x"` is the string
          // `state.x`, not a read of `x`. Only `value_expr` is evaluated. One shared formatter
          // with SERVER_ACTION below; see `LiteralValues`.
          LiteralValues.literalValueToStateString(p.value)
        }
      // The gate sandboxes an untrusted route's storage./session. keys and drops its writes to the
      // renderer's own sys./_aether keys; a trusted layout keeps typed access to both.
      stateStore.writeGatedState(key, resolvedValue, StateWriteSource.LAYOUT_COMMAND, isTrusted)
      onStateChanged?.invoke()
    }
    CommandType.COMMAND_TYPE_TOGGLE_STATE -> {
      if (!cmd.hasToggleStateParams()) return
      val key = cmd.toggleStateParams.key
      if (key.isNotEmpty()) {
        // Same gate as SET_STATE: the current value is read from the key the route may actually
        // write, so an untrusted route toggles its sandbox copy of a persisted key.
        val targetKey = gatedStateKey(key, StateWriteSource.LAYOUT_COMMAND, isTrusted)
        if (targetKey == null) {
          Log.w("[Aether Security] Dropped TOGGLE_STATE on a reserved key")
          Log.v { "Dropped key was: '$key'" }
        } else {
          val raw = stateStore.getState(targetKey)
          val curr = raw == "true" || raw == "1"
          stateStore.writeGatedState(
            key,
            (!curr).toString(),
            StateWriteSource.LAYOUT_COMMAND,
            isTrusted,
          )
          onStateChanged?.invoke()
        }
      }
    }
    CommandType.COMMAND_TYPE_NAVIGATE -> {
      if (!cmd.hasNavigateParams()) return
      val np = cmd.navigateParams
      val url =
        if (np.hasScreenIdExpr()) {
          evaluateExprAst(np.screenIdExpr, stateStore, engine, viewportState, rowScope)
        } else {
          np.screenId
        }
      val replace = np.replace
      val transition = np.transition
      val router = engine?.getRouter()
      // The viewport's own history: the host's, or an origin session's.
      val history = viewportState?.navigationHistory ?: NavigationHistoryStack
      val historyDelta = np.historyDelta
      val isForwardNavigation = historyDelta >= 1 || url == "router:forward"
      val guestHandle = McpAppGuestRegistry.get(stateStore)
      if (guestHandle != null && !url.startsWith("#")) {
        if (historyDelta <= -1) {
          var remaining = (-historyDelta).coerceAtLeast(1)
          while (remaining > 0 && RouterLocationRegistry.pop(stateStore)) {
            remaining--
          }
          if (remaining == 0) {
            onStateChanged?.invoke()
            return
          }
        }
        if (url.isNotEmpty() && !isForwardNavigation) {
          var targetUrl = url
          if (targetUrl.startsWith("router:push:")) {
            targetUrl = targetUrl.substring("router:push:".length)
          } else if (targetUrl.startsWith("router:replace:")) {
            targetUrl = targetUrl.substring("router:replace:".length)
          }
          if (!isUnsafeNavigationScheme(targetUrl)) {
            val scheme = urlSchemeOf(targetUrl).orEmpty()
            if (scheme == "http" || scheme == "https") {
              guestHandle.openLink(targetUrl)
            } else if (scheme in EXTERNAL_ONLY_SCHEMES) {
              openInSystemBrowser(context, targetUrl)
            }
          }
        }
        return
      }
      if (historyDelta <= -1) {
        var remaining = (-historyDelta).coerceAtLeast(1)
        while (remaining > 0 && RouterLocationRegistry.pop(stateStore)) {
          remaining--
        }
        if (remaining == 0) {
          onStateChanged?.invoke()
          return
        }
        val steps = remaining
        val currentActive = stateStore.getState("sys.active_route") ?: safePath
        // Inside a `<Router>`, the active sub-route is `sys.active_route` (in-page routes never
        // reach the engine router's screen stack), so back returns to the previous in-page
        // route, else to the router's initial route. Only back from the initial route leaves the
        // screen.
        val inPageTarget = inPageBackTarget(stateStore, history, steps, currentActive)
        if (inPageTarget != null) {
          Log.v { "Back within the page router" }
          setInPageActiveRoute(stateStore, inPageTarget)
          onStateChanged?.invoke()
          return
        }
        history.popBack(steps, currentActive)
        if (router != null) {
          scope.launch(jsDispatcher) {
            try {
              repeat(steps) { router.pop() }
              withContext(Dispatchers.Main) { onStateChanged?.invoke() }
            } catch (e: Exception) {
              Log.w("Router pop failed: ${e.message}")
            }
          }
        } else {
          onStateChanged?.invoke()
        }
      } else if (isForwardNavigation) {
        val steps = if (historyDelta >= 1) historyDelta else 1
        val forwardRoute = history.popForward(steps)
        if (!forwardRoute.isNullOrEmpty()) {
          setInPageActiveRoute(stateStore, forwardRoute)
          if (router != null) {
            scope.launch(jsDispatcher) {
              try {
                router.push(forwardRoute, emptyList(), transition)
                withContext(Dispatchers.Main) { onStateChanged?.invoke() }
              } catch (_: Exception) {}
            }
          }
          navigationListener?.onNavigate(forwardRoute, false, telemetry)
          onStateChanged?.invoke()
        }
      } else if (url.isNotEmpty()) {
        var targetUrl = url
        var finalReplace = replace
        if (targetUrl.startsWith("router:push:")) {
          targetUrl = targetUrl.substring("router:push:".length)
          finalReplace = false
        } else if (targetUrl.startsWith("router:replace:")) {
          targetUrl = targetUrl.substring("router:replace:".length)
          finalReplace = true
        }
        // The scheme allowlist applies at every trust level, as on web and iOS.
        if (isUnsafeNavigationScheme(targetUrl)) {
          return
        }
        val scheme = urlSchemeOf(targetUrl).orEmpty()
        // mailto:/tel: always go to the system; an untrusted route's absolute http(s) URL leaves
        // the app too, rather than loading as one of the host's screens.
        if (scheme in EXTERNAL_ONLY_SCHEMES || (!isTrusted && scheme.isNotEmpty())) {
          openInSystemBrowser(context, targetUrl)
          return
        }
        // An absolute URL to an origin this session does not own: the app's policy
        // (`sandbox.external_routes`) decides whether it opens in-app and how far it is believed.
        // An app a developer host opened in a session of its own opens no other origin in-app.
        if (scheme.isNotEmpty() && !isSessionOrigin(targetUrl, viewportState)) {
          val access =
            if (viewportState?.sessionOrigin != null) AppPolicy.ExternalAccess.REFUSE
            else RouteResolver.appPolicy.accessFor(targetUrl)
          when (access) {
            AppPolicy.ExternalAccess.REFUSE -> {
              openInSystemBrowser(context, targetUrl)
              return
            }
            AppPolicy.ExternalAccess.PER_ORIGIN -> {
              if (navigationListener?.onOpenOrigin(targetUrl.trim()) == true) return
              // No session to put it in: shown in place it would share this app's screen, styles,
              // history and caches, so it leaves the app instead (as on iOS).
              warnNoOriginHandlerOnce()
              openInSystemBrowser(context, targetUrl)
              return
            }
            // Shown in place: from another origin, the resolver keeps it untrusted.
            AppPolicy.ExternalAccess.UNTRUSTED -> {}
          }
        }
        if (!isTrusted) {
          if (
            !targetUrl.startsWith("#") &&
              viewportState != null &&
              !viewportState.isDestinationAllowed(targetUrl)
          ) {
            return
          }
        }
        if (targetUrl.startsWith("#")) {
          val targetId = targetUrl.substring(1)
          val viewportId = ScrollRegistry.idFor(viewportState)
          val lazyTarget = ScrollRegistry.findLazyScrollTarget(viewportId, targetId)
          if (
            scrollToUnmountedRow(
              scope,
              viewportState,
              viewportId,
              targetId,
              animated = true,
              alignBlock = "start",
            )
          ) {
            // A row past a repeater's window: mounted first, then scrolled to.
          } else if (lazyTarget != null) {
            // A lazy ScrollView may not have composed the target yet, so it has no coordinates.
            scope.launch {
              try {
                ScrollRegistry.scrollLazyToId(
                  viewportId,
                  lazyTarget.first,
                  lazyTarget.second,
                  targetId,
                  animated = true,
                  alignBlock = "start",
                )
              } catch (_: Exception) {}
            }
          } else if (viewportId.isNotEmpty()) {
            val targetY = ScrollRegistry.getCoordinate(viewportId, targetId)
            val scrollViewY = ScrollRegistry.getScrollViewPosition(viewportId)
            val scrollState = ScrollRegistry.getScrollState(viewportId)
            if (targetY != null && scrollViewY != null && scrollState != null) {
              val targetOffset = targetY - scrollViewY
              scope.launch {
                try {
                  scrollState.animateScrollTo(targetOffset.toInt())
                } catch (_: Exception) {}
              }
            }
          }
        } else {
          stateStore.purgeSandboxState()
          val isKnownInPageRoute = isKnownInPageRoute(stateStore, targetUrl)

          if (finalReplace) {
            history.recordReplace(targetUrl)
          } else {
            history.recordPush(targetUrl)
          }

          if (
            np.prefetchStrategy != PrefetchStrategy.PREFETCH_STRATEGY_NONE &&
              np.prefetchStrategy != PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED
          ) {
            triggerRoutePrefetch(targetUrl, stateStore, layoutCache, scope, viewportState)
          }

          if (isKnownInPageRoute) {
            setInPageActiveRoute(stateStore, targetUrl)
            onStateChanged?.invoke()
          } else {
            val resolvedUrl = resolveRelativeNavigationUrl(targetUrl, safePath)
            if (router != null && navigationListener?.handlesRouteNavigation() != true) {
              navigateToRoute(
                router = router,
                path = resolvedUrl,
                replace = finalReplace,
                transition = transition,
                viewportState = viewportState,
                layoutCache = layoutCache,
                scope = scope,
                onStateChanged = onStateChanged,
                currentRoute = viewportState?.currentRoute?.ifEmpty { null } ?: safePath,
              )
            }
            navigationListener?.onNavigate(resolvedUrl, finalReplace, telemetry)
          }
        }
      }
    }
    CommandType.COMMAND_TYPE_DELAYED -> {
      if (!cmd.hasDelayedCommandParams()) return
      val dp = cmd.delayedCommandParams
      val rawDelayMs =
        if (dp.delayMsExpr != null && dp.delayMsExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(dp.delayMsExpr, stateStore, engine, viewportState, rowScope)
            .toDoubleOrNull()
            ?.takeIf { it.isFinite() }
            ?.toLong() ?: 0L
        } else {
          dp.delayMs.toLong()
        }
      val safeDelay = clampDelayMs(rawDelayMs, isTrusted)
      // Recursion depth is enforced once at the top of handleProtoCommand for every
      // nested dispatch, so the delayed child is bounded the same way as PARALLEL/BATCH.
      if (dp.hasCommand()) {
        scope.launch {
          delay(safeDelay)
          try {
            handleProtoCommand(
              cmd = dp.command,
              stateStore = stateStore,
              scope = scope,
              navigationListener = navigationListener,
              layoutCache = layoutCache,
              namespace = namespace,
              context = context,
              onStateChanged = onStateChanged,
              engine = engine,
              viewportState = viewportState,
              currentPath = safePath,
              depth = depth + 1,
              rowScope = rowScope,
              telemetry = telemetry,
            )
          } catch (e: SecurityException) {
            Log.w("Delayed command blocked by security boundary: ${e.message}")
          }
        }
      }
    }
    CommandType.COMMAND_TYPE_SET_TIMER -> {
      if (!cmd.hasSetTimerParams()) return
      val tp = cmd.setTimerParams
      val id =
        if (tp.hasTimerIdExpr()) {
          evaluateExprAst(tp.timerIdExpr, stateStore, engine, viewportState, rowScope)
        } else {
          tp.timerId
        }
      val rawMs =
        if (tp.hasIntervalMsExpr()) {
          evaluateExprAst(tp.intervalMsExpr, stateStore, engine, viewportState, rowScope)
            .toDoubleOrNull()
            ?.takeIf { it.isFinite() }
            ?.toLong() ?: 0L
        } else {
          tp.intervalMs.toLong()
        }
      val clamped = clampDelayMs(rawMs, isTrusted)
      val interval = if (tp.repeat) clamped.coerceAtLeast(MIN_REPEAT_INTERVAL_MS) else clamped
      val maxBatch =
        if (!isTrusted) SecurityConstants.MAX_ACTION_BATCH_UNTRUSTED
        else SecurityConstants.MAX_ACTION_BATCH_TRUSTED
      val runs = tp.commandsList.take(maxBatch)
      var key = ""
      val job =
        scope.launch(start = kotlinx.coroutines.CoroutineStart.LAZY) {
          do {
            delay(interval)
            for (sub in runs) {
              try {
                handleProtoCommand(
                  cmd = sub,
                  stateStore = stateStore,
                  scope = scope,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = namespace,
                  context = context,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = safePath,
                  depth = depth + 1,
                  rowScope = rowScope,
                  telemetry = telemetry,
                )
              } catch (e: SecurityException) {
                Log.w("Timer command blocked by security boundary: ${e.message}")
              }
            }
          } while (tp.repeat)
          ScreenTimers.finished(stateStore, key, coroutineContext[kotlinx.coroutines.Job])
        }
      key = ScreenTimers.put(stateStore, id, job)
      job.start()
    }
    CommandType.COMMAND_TYPE_CANCEL_TIMER -> {
      if (!cmd.hasCancelTimerParams()) return
      val cp = cmd.cancelTimerParams
      val id =
        if (cp.hasTimerIdExpr()) {
          evaluateExprAst(cp.timerIdExpr, stateStore, engine, viewportState, rowScope)
        } else {
          cp.timerId
        }
      ScreenTimers.cancel(stateStore, id)
    }
    CommandType.COMMAND_TYPE_LET -> {
      if (!cmd.hasLetParams()) return
      val lp = cmd.letParams
      // Each binding sees the ones before it.
      var scoped = rowScope
      for (b in lp.bindingsList) {
        val ast = if (b.hasValueExpr()) b.valueExpr.rawBytes else ByteArray(0)
        scoped =
          withExpressionEngine(stateStore, engine, viewportState) {
            it.rowScopeWith(scoped, b.name, ast)
          }
      }
      for (sub in lp.commandsList) {
        handleProtoCommand(
          cmd = sub,
          stateStore = stateStore,
          scope = scope,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          namespace = namespace,
          context = context,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = viewportState,
          currentPath = safePath,
          depth = depth + 1,
          rowScope = scoped,
          telemetry = telemetry,
        )
      }
    }
    CommandType.COMMAND_TYPE_FOR_EACH -> {
      if (!cmd.hasForEachParams() || !cmd.forEachParams.hasListExpr()) return
      val fp = cmd.forEachParams
      val rows =
        withExpressionEngine(stateStore, engine, viewportState) {
          it.forEachRowScopes(rowScope, fp.listExpr.rawBytes, fp.itemBinding, fp.indexBinding)
        }
      // The whole loop is one batch, so observers see a single update.
      stateStore.beginBatch()
      try {
        for (row in rows) {
          for (sub in fp.commandsList) {
            handleProtoCommand(
              cmd = sub,
              stateStore = stateStore,
              scope = scope,
              navigationListener = navigationListener,
              layoutCache = layoutCache,
              namespace = namespace,
              context = context,
              onStateChanged = null,
              engine = engine,
              viewportState = viewportState,
              currentPath = safePath,
              depth = depth + 1,
              rowScope = row,
              telemetry = telemetry,
            )
          }
        }
      } finally {
        stateStore.commitBatch()
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_PARALLEL -> {
      if (!cmd.hasParallelCommandParams()) return
      val pcp = cmd.parallelCommandParams
      val list = pcp.commandsList
      val maxBatch =
        if (!isTrusted) SecurityConstants.MAX_ACTION_BATCH_UNTRUSTED
        else SecurityConstants.MAX_ACTION_BATCH_TRUSTED
      if (list.size > maxBatch) {
        Log.w(
          "PARALLEL truncated to $maxBatch commands " +
            "(received ${list.size}, trusted=$isTrusted)"
        )
      }
      val maxCount = minOf(maxBatch, list.size)
      // The children run to completion before `on_success` (STATE_SEMANTICS.md §6: all inner
      // commands are awaited, then `on_success` runs once), so `on_success` reads their writes,
      // as on iOS and web. Each child is a synchronous dispatch; an asynchronous one (a request)
      // still launches its own coroutine.
      for (i in 0 until maxCount) {
        handleProtoCommand(
          cmd = list[i],
          stateStore = stateStore,
          scope = scope,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          namespace = namespace,
          context = context,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = viewportState,
          currentPath = safePath,
          depth = depth + 1,
          rowScope = rowScope,
          telemetry = telemetry,
        )
      }
      for (sub in pcp.onSuccessList) {
        handleProtoCommand(
          cmd = sub,
          stateStore = stateStore,
          scope = scope,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          namespace = namespace,
          context = context,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = viewportState,
          currentPath = safePath,
          depth = depth + 1,
          rowScope = rowScope,
          telemetry = telemetry,
        )
      }
    }
    CommandType.COMMAND_TYPE_SERVER_ACTION -> {
      if (!cmd.hasServerActionParams()) return
      val sap = cmd.serverActionParams
      val effectiveUrl =
        if (sap.urlExpr != null && sap.urlExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(sap.urlExpr, stateStore, engine, viewportState, rowScope)
        } else {
          sap.url
        }
      // The allowlist is checked before any optimistic write so a blocked action has nothing to
      // roll back and never briefly shows the optimistic value. A gRPC action must have its method
      // on the list as well as its URL, so configuring an endpoint as gRPC cannot widen what an
      // untrusted route can reach.
      val isGrpc = sap.mobileTransport == ACTION_TRANSPORT_GRPC
      val grpcPath = if (isGrpc) sap.grpcPath.ifEmpty { DEFAULT_GRPC_PATH } else ""
      val guestBlocked =
        McpAppGuestRegistry.isGuest(stateStore) &&
          (!McpAppGuestRegistry.isOutboundRpcAllowed(
            effectiveUrl,
            null,
            viewportState,
            stateStore,
          ) ||
            (isGrpc &&
              !McpAppGuestRegistry.isOutboundRpcAllowed(grpcPath, null, viewportState, stateStore)))
      if (
        guestBlocked ||
          (!McpAppGuestRegistry.isGuest(stateStore) &&
            !isTrusted &&
            !((viewportState?.isRpcAllowed(effectiveUrl) ?: false) &&
              (!isGrpc || viewportState?.isRpcAllowed(grpcPath) == true)))
      ) {
        Log.w("[Aether Security] Route blocked from dispatching unallowed SERVER_ACTION")
        Log.v { "Blocked url was: '$effectiveUrl'" }
        return
      }
      // Optimistic writes and their snapshot use the *effective* (gated) keys, so the rollback in
      // executeServerAction restores exactly what was written and a reserved key is neither
      // written nor "restored" into existence.
      fun gate(key: String): String? = gatedStateKey(key, StateWriteSource.SERVER_ACTION, isTrusted)
      val snapshot = mutableMapOf<String, String>()
      fun rememberBefore(effective: String) {
        if (!snapshot.containsKey(effective)) {
          snapshot[effective] = stateStore.getState(effective) ?: ""
        }
      }
      if (sap.hasOptimisticState() || sap.rollbackOnError) {
        if (sap.targetStateKey.isNotEmpty()) gate(sap.targetStateKey)?.let(::rememberBefore)
      }
      if (sap.hasOptimisticState()) {
        val result =
          evaluateExprStateWrites(sap.optimisticState, stateStore, engine, viewportState, rowScope)
        val evaluated = result.value
        // An expression that evaluated to an object is spread key by key, as iOS and web do;
        // anything else is the target key's optimistic value.
        val optimisticMap = if (result.isObject) result.entries else null
        if (optimisticMap != null) {
          stateStore.beginBatch()
          try {
            for (change in optimisticMap) {
              val effective = gate(change.key)
              if (effective == null) {
                Log.w("[Aether Security] Dropped optimistic write to a reserved key")
                Log.v { "Dropped key was: '${change.key}'" }
                continue
              }
              rememberBefore(effective)
              stateStore.writeGatedState(
                effective,
                change.value,
                StateWriteSource.SERVER_ACTION,
                isTrusted,
              )
            }
          } finally {
            stateStore.commitBatch()
          }
          onStateChanged?.invoke()
        } else if (evaluated.isNotEmpty() && sap.targetStateKey.isNotEmpty()) {
          val effective = gate(sap.targetStateKey)
          if (effective != null) {
            rememberBefore(effective)
            stateStore.writeGatedState(
              effective,
              evaluated,
              StateWriteSource.SERVER_ACTION,
              isTrusted,
            )
            onStateChanged?.invoke()
          }
        }
      }
      val paramsMap = mutableMapOf<String, String>()
      for ((k, valObj) in sap.paramsMap) {
        // Same formatter as SET_STATE above. These two blocks were written
        // independently and disagreed on doubles; `LiteralValues` is the one
        // definition they now share. Params are literals (the compilers emit nothing else) and
        // are sent as written, as on iOS and web.
        paramsMap[k] = LiteralValues.literalValueToStateString(valObj)
      }
      if (sap.paramsExpr != null && sap.paramsExpr.rawBytes.isNotEmpty()) {
        val evaluated =
          evaluateExprStateWrites(sap.paramsExpr, stateStore, engine, viewportState, rowScope)
        if (evaluated.isObject) {
          for ((k, v) in evaluated.entries) {
            paramsMap[k] = v
          }
        }
      }
      val extraHeaders = mutableMapOf<String, String>()
      if (sap.headersExpr != null && sap.headersExpr.rawBytes.isNotEmpty()) {
        val evaluated =
          evaluateExprStateWrites(sap.headersExpr, stateStore, engine, viewportState, rowScope)
        if (evaluated.isObject) {
          for ((k, v) in evaluated.entries) {
            extraHeaders[k] = v
          }
        }
      }
      val rawBody =
        if (sap.bodyExpr != null && sap.bodyExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(sap.bodyExpr, stateStore, engine, viewportState, rowScope)
        } else {
          null
        }
      if (effectiveUrl.isNotEmpty()) {
        // The typed on_success / on_error command lists run through the same dispatch as
        // any other command, one level deeper.
        fun hookRunner(hookCmds: List<ClientCommand>): (() -> Unit)? =
          if (hookCmds.isEmpty()) {
            null
          } else {
            {
              for (hookCmd in hookCmds) {
                handleProtoCommand(
                  cmd = hookCmd,
                  stateStore = stateStore,
                  scope = scope,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = namespace,
                  context = context,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = safePath,
                  depth = depth + 1,
                  rowScope = rowScope,
                )
              }
            }
          }
        scope.launch(kotlinx.coroutines.Dispatchers.IO) {
          executeServerAction(
            urlStr = effectiveUrl,
            params = paramsMap,
            targetKey = sap.targetStateKey.ifEmpty { null },
            stateStore = stateStore,
            snapshot = if (snapshot.isNotEmpty()) snapshot else null,
            rollbackOnError = sap.rollbackOnError,
            isTrusted = isTrusted,
            rollbackId = sap.rollbackId.ifEmpty { null },
            errorStateKey = sap.errorStateKey,
            targetBinding = sap.targetBinding,
            configuredBaseUrl = viewportState?.serverBaseUrl,
            transport = sap.mobileTransport,
            // The action's own encoding, else the submitting form's / button's `form_enc_type`.
            encType = sap.encType.number.takeIf { it != 0 } ?: formEncType,
            grpcPath = grpcPath,
            endpointOrigin = sap.endpointOrigin,
            timeoutMs = sap.timeoutMs,
            inSession = viewportState?.sessionOrigin != null,
            endpointAuth = sap.auth,
            onSuccess = hookRunner(sap.onSuccessList),
            onError = hookRunner(sap.onErrorList),
            responseMode = sap.responseMode,
            method = sap.method,
            extraHeaders = extraHeaders,
            rawBody = rawBody,
            responseBinding = sap.responseBinding,
            httpErrorsSucceed = sap.httpErrorsSucceed,
            responseAsText = sap.responseAsText,
            routePath = safePath,
          )
          withContext(kotlinx.coroutines.Dispatchers.Main) { onStateChanged?.invoke() }
        }
      }
    }
    CommandType.COMMAND_TYPE_FETCH_RESOURCE -> {
      if (!cmd.hasFetchResourceParams()) return
      val frp = cmd.fetchResourceParams
      val isGuest = McpAppGuestRegistry.isGuest(stateStore)
      val isolatedSession = isGuest || viewportState?.sessionOrigin != null
      val rawUrl =
        if (frp.urlExpr != null && frp.urlExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(frp.urlExpr, stateStore, engine, viewportState, rowScope)
        } else {
          frp.url
        }
      val url =
        if (rawUrl.isEmpty() && frp.resourceId.isNotEmpty()) {
          stateStore.resolveRegisteredResourceUrl(frp.resourceId)
            ?: (if (!isolatedSession) ResourceCacheManager.getUrl(frp.resourceId) else null)
            ?: stateStore.getState("resource.${frp.resourceId}.url")
            ?: ""
        } else {
          rawUrl
        }
      if (!isTrusted && url.isEmpty()) {
        // Nothing to fetch. Carrying on would serve the resource cache (keyed by id alone, and
        // filled by any route) without the allowlist check below ever running.
        Log.w("FETCH_RESOURCE with no url ignored on an untrusted route.")
        return
      }
      if (!McpAppGuestRegistry.isOutboundRpcAllowed(url, null, viewportState, stateStore)) {
        Log.w("FETCH_RESOURCE blocked: not on the RPC/connectDomains allowlist.")
        Log.v { "Blocked FETCH_RESOURCE target was: '$url'" }
        return
      }
      val runSubCommands: (List<ClientCommand>) -> Unit = { cmds ->
        for (sub in cmds) {
          handleProtoCommand(
            cmd = sub,
            stateStore = stateStore,
            scope = scope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            currentPath = safePath,
            depth = depth + 1,
            rowScope = rowScope,
            telemetry = telemetry,
          )
        }
      }
      executeFetchResource(
        resourceId = frp.resourceId,
        url = url,
        forceRefetch = frp.forceRefetch,
        stateStore = stateStore,
        scope = scope,
        trusted = isTrusted,
        onStateChanged = onStateChanged,
        targetBinding = frp.targetBinding,
        errorStateKey = frp.errorStateKey,
        onSuccess =
          if (frp.onSuccessList.isNotEmpty()) ({ runSubCommands(frp.onSuccessList) }) else null,
        onError = if (frp.onErrorList.isNotEmpty()) ({ runSubCommands(frp.onErrorList) }) else null,
        viewportState = viewportState,
      )
    }
    CommandType.COMMAND_TYPE_INVALIDATE_RESOURCES -> {
      if (!cmd.hasInvalidateResourcesParams()) return
      val irp = cmd.invalidateResourcesParams
      val tagPattern =
        if (irp.tagPatternExpr != null && irp.tagPatternExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(irp.tagPatternExpr, stateStore, engine, viewportState, rowScope)
        } else {
          irp.tagPattern
        }
      executeInvalidateResources(
        tagPattern = tagPattern,
        stateStore = stateStore,
        scope = scope,
        trusted = isTrusted,
        currentRoute = viewportState?.currentRoute ?: "",
        onStateChanged = onStateChanged,
        viewportState = viewportState,
      )
    }
    CommandType.COMMAND_TYPE_FOCUS_NODE -> {
      if (!cmd.hasFocusNodeParams()) return
      val fnp = cmd.focusNodeParams
      val targetId =
        if (fnp.targetNodeIdExpr != null && fnp.targetNodeIdExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(fnp.targetNodeIdExpr, stateStore, engine, viewportState, rowScope)
            .removePrefix("#")
        } else {
          fnp.targetNodeId
        }
      val selectAll = fnp.selectAll
      if (targetId.isNotEmpty()) {
        FocusRegistry.requestFocus(targetId, viewportState)
        stateStore.setState("sys.focus_target_id", targetId)
        stateStore.setState("sys.focused_node_id", targetId)
        stateStore.setState("sys.blur_target_id", "")
        stateStore.setState("sys.focus.select_all", selectAll.toString())
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_BLUR_NODE -> {
      if (!cmd.hasBlurNodeParams()) return
      val bnp = cmd.blurNodeParams
      val targetId =
        if (bnp.targetNodeIdExpr != null && bnp.targetNodeIdExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(bnp.targetNodeIdExpr, stateStore, engine, viewportState, rowScope)
            .removePrefix("#")
        } else {
          bnp.targetNodeId
        }
      if (targetId.isNotEmpty()) {
        FocusRegistry.blur(targetId, viewportState)
        stateStore.setState("sys.blur_target_id", targetId)
        if (stateStore.getState("sys.focus_target_id") == targetId) {
          stateStore.setState("sys.focus_target_id", "")
        }
        if (stateStore.getState("sys.focused_node_id") == targetId) {
          stateStore.setState("sys.focused_node_id", "")
        }
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_SCROLL_INTO_VIEW -> {
      if (!cmd.hasScrollIntoViewParams()) return
      val siv = cmd.scrollIntoViewParams
      val targetId =
        if (siv.targetNodeIdExpr != null && siv.targetNodeIdExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(siv.targetNodeIdExpr, stateStore, engine, viewportState, rowScope)
            .removePrefix("#")
        } else {
          siv.targetNodeId
        }
      if (targetId.isNotEmpty()) {
        scrollIntoViewById(
          scope,
          stateStore,
          viewportState,
          targetId,
          siv.animated,
          siv.alignBlock.ifEmpty { "start" },
        )
      }
    }
    CommandType.COMMAND_TYPE_SCROLL_NODE -> {
      if (!cmd.hasScrollNodeParams()) return
      val snp = cmd.scrollNodeParams
      val targetId =
        if (snp.targetNodeIdExpr != null && snp.targetNodeIdExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(snp.targetNodeIdExpr, stateStore, engine, viewportState, rowScope)
            .removePrefix("#")
        } else {
          snp.targetNodeId
        }
      if (snp.itemIndex != null || snp.itemIndexExpr != null) {
        // Index scroll (STATE_SEMANTICS.md §13): `item_index_expr` wins, with `$event` in scope.
        val index =
          if (snp.itemIndexExpr != null) {
            evaluateExprAst(snp.itemIndexExpr, stateStore, engine, viewportState, rowScope)
              .toDoubleOrNull()
              ?.takeIf { it.isFinite() }
              ?.toLong()
          } else {
            snp.itemIndex?.toLong()
          } ?: return
        ScrollItemControllers.scrollToItem(
          scope = scope,
          viewportState = viewportState,
          target = targetId,
          index = index,
          align = snp.align,
          animated = snp.animated,
          intervalMs = snp.autoAdvanceIntervalMs,
          loop = snp.autoAdvanceLoop,
          cancelOnInteraction = snp.autoAdvanceCancelOnInteraction,
          fallback = scrollIntoViewItemController(scope, stateStore, viewportState, targetId),
        )
        return
      }
      val evalX =
        if (snp.xExpr != null && snp.xExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(snp.xExpr, stateStore, engine, viewportState, rowScope)
            .toFloatOrNull()
            ?.takeIf { it.isFinite() } ?: 0f
        } else {
          null
        }
      val evalY =
        if (snp.yExpr != null && snp.yExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(snp.yExpr, stateStore, engine, viewportState, rowScope)
            .toFloatOrNull()
            ?.takeIf { it.isFinite() } ?: 0f
        } else {
          null
        }
      val resolvedX = if (!snp.relative && evalX != null) evalX else snp.x
      val resolvedY = if (!snp.relative && evalY != null) evalY else snp.y
      val resolvedDeltaX = if (snp.relative && evalX != null) evalX else snp.deltaX
      val resolvedDeltaY = if (snp.relative && evalY != null) evalY else snp.deltaY
      if (targetId.isNotEmpty()) {
        stateStore.setState(
          "scroll.$targetId.x",
          (if (snp.relative) resolvedDeltaX else resolvedX).toString(),
        )
        stateStore.setState(
          "scroll.$targetId.y",
          (if (snp.relative) resolvedDeltaY else resolvedY).toString(),
        )
      }
      val viewportId = ScrollRegistry.idFor(viewportState)
      scope.launch {
        try {
          ScrollRegistry.scrollNode(
            targetNodeId = targetId,
            viewportId = viewportId,
            x = resolvedX,
            y = resolvedY,
            deltaX = resolvedDeltaX,
            deltaY = resolvedDeltaY,
            relative = snp.relative,
            animated = snp.animated,
            durationMs = snp.durationMs,
            viewportState = viewportState,
          )
        } catch (e: Exception) {
          Log.v { "scrollNode failed: ${e.message}" }
        }
      }
    }
    CommandType.COMMAND_TYPE_MEDIA_CONTROL -> {
      if (!cmd.hasMediaControlParams()) return
      val mcp = cmd.mediaControlParams
      val targetId =
        if (mcp.targetNodeIdExpr != null && mcp.targetNodeIdExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(mcp.targetNodeIdExpr, stateStore, engine, viewportState, rowScope)
        } else {
          mcp.targetNodeId
        }
      if (targetId.isNotEmpty()) {
        val seekTimeSeconds =
          if (mcp.seekTimeSecondsExpr != null && mcp.seekTimeSecondsExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(mcp.seekTimeSecondsExpr, stateStore, engine, viewportState, rowScope)
              .toDoubleOrNull()
              ?.takeIf { it.isFinite() } ?: mcp.seekTimeSeconds.toDouble()
          } else {
            mcp.seekTimeSeconds.toDouble()
          }
        val muted =
          if (mcp.mutedExpr != null && mcp.mutedExpr.rawBytes.isNotEmpty()) {
            val raw =
              evaluateExprAst(mcp.mutedExpr, stateStore, engine, viewportState, rowScope)
                .trim()
                .lowercase()
            raw == "true" || raw == "1"
          } else {
            mcp.muted
          }
        val volume =
          if (mcp.volumeExpr != null && mcp.volumeExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(mcp.volumeExpr, stateStore, engine, viewportState, rowScope)
              .toFloatOrNull()
              ?.takeIf { it.isFinite() } ?: mcp.volume
          } else {
            mcp.volume
          }
        val playbackRate =
          if (mcp.playbackRateExpr != null && mcp.playbackRateExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(mcp.playbackRateExpr, stateStore, engine, viewportState, rowScope)
              .toFloatOrNull()
              ?.takeIf { it.isFinite() && it > 0f } ?: mcp.playbackRate
          } else {
            mcp.playbackRate
          }
        val mediaCmdStr =
          when (mcp.command) {
            MediaCommand.MEDIA_COMMAND_PLAY -> "play"
            MediaCommand.MEDIA_COMMAND_PAUSE -> "pause"
            MediaCommand.MEDIA_COMMAND_STOP -> "stop"
            MediaCommand.MEDIA_COMMAND_SEEK -> "seek"
            MediaCommand.MEDIA_COMMAND_SET_MUTED -> "setMuted"
            MediaCommand.MEDIA_COMMAND_SET_VOLUME -> "setVolume"
            MediaCommand.MEDIA_COMMAND_SET_PLAYBACK_RATE -> "setPlaybackRate"
            MediaCommand.MEDIA_COMMAND_TOGGLE_PLAY -> "togglePlay"
            MediaCommand.MEDIA_COMMAND_TOGGLE_MUTE -> "toggleMute"
            MediaCommand.MEDIA_COMMAND_SEEK_RELATIVE -> "seekRelative"
            MediaCommand.MEDIA_COMMAND_ENTER_FULLSCREEN -> "enterFullscreen"
            MediaCommand.MEDIA_COMMAND_EXIT_FULLSCREEN -> "exitFullscreen"
            MediaCommand.MEDIA_COMMAND_TOGGLE_FULLSCREEN -> "toggleFullscreen"
            MediaCommand.MEDIA_COMMAND_ENTER_PIP -> "enterPip"
            MediaCommand.MEDIA_COMMAND_EXIT_PIP -> "exitPip"
            MediaCommand.MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK -> "requestRemotePlayback"
            else -> ""
          }
        if (mediaCmdStr.isNotEmpty()) {
          stateStore.setState("media.$targetId.command", mediaCmdStr)
        }
        when (mcp.command) {
          MediaCommand.MEDIA_COMMAND_SEEK -> {
            stateStore.setState("media.$targetId.seekTimeSeconds", seekTimeSeconds.toString())
            stateStore.setState("media.$targetId.time", seekTimeSeconds.toString())
          }
          MediaCommand.MEDIA_COMMAND_SEEK_RELATIVE -> {
            val cur =
              stateStore.getState("media.$targetId.currentTime")?.toDoubleOrNull()
                ?: stateStore.getState("media.$targetId.time")?.toDoubleOrNull()
                ?: 0.0
            val next = (cur + seekTimeSeconds).coerceAtLeast(0.0)
            stateStore.setState("media.$targetId.time", next.toString())
            stateStore.setState("media.$targetId.currentTime", next.toString())
          }
          MediaCommand.MEDIA_COMMAND_SET_MUTED ->
            stateStore.setState("media.$targetId.muted", muted.toString())
          MediaCommand.MEDIA_COMMAND_TOGGLE_MUTE -> {
            val curMuted = stateStore.getState("media.$targetId.muted") == "true"
            stateStore.setState("media.$targetId.muted", (!curMuted).toString())
          }
          MediaCommand.MEDIA_COMMAND_SET_VOLUME ->
            stateStore.setState("media.$targetId.volume", volume.toDouble().toString())
          MediaCommand.MEDIA_COMMAND_SET_PLAYBACK_RATE ->
            stateStore.setState(
              "media.$targetId.playbackRate",
              playbackRate.coerceIn(0.25f, 4.0f).toDouble().toString(),
            )
          MediaCommand.MEDIA_COMMAND_ENTER_FULLSCREEN ->
            stateStore.setState("media.$targetId.fullscreen", "true")
          MediaCommand.MEDIA_COMMAND_EXIT_FULLSCREEN ->
            stateStore.setState("media.$targetId.fullscreen", "false")
          MediaCommand.MEDIA_COMMAND_TOGGLE_FULLSCREEN -> {
            val curFs = stateStore.getState("media.$targetId.fullscreen") == "true"
            stateStore.setState("media.$targetId.fullscreen", (!curFs).toString())
          }
          MediaCommand.MEDIA_COMMAND_PLAY -> stateStore.setState("media.$targetId.playing", "true")
          MediaCommand.MEDIA_COMMAND_PAUSE ->
            stateStore.setState("media.$targetId.playing", "false")
          MediaCommand.MEDIA_COMMAND_STOP -> {
            stateStore.setState("media.$targetId.playing", "false")
            stateStore.setState("media.$targetId.time", "0.0")
            stateStore.setState("media.$targetId.currentTime", "0.0")
          }
          MediaCommand.MEDIA_COMMAND_TOGGLE_PLAY -> {
            val curPlaying = stateStore.getState("media.$targetId.playing") == "true"
            stateStore.setState("media.$targetId.playing", (!curPlaying).toString())
          }
          else -> {}
        }
        MediaRegistry.dispatch(
          targetId = targetId,
          command = mediaCmdStr,
          seekTimeSeconds = seekTimeSeconds,
          muted = muted,
          volume = volume,
          playbackRate = playbackRate,
          viewportState = viewportState,
        )
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_DIALOG -> {
      if (!cmd.hasDialogParams()) return
      val dp = cmd.dialogParams
      val targetId = dp.targetNodeId
      val resolvedMessage =
        if (dp.messageExpr != null && dp.messageExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(dp.messageExpr, stateStore, engine, viewportState, rowScope)
        } else {
          dp.message
        }
      val resolvedTitle =
        if (dp.titleExpr != null && dp.titleExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(dp.titleExpr, stateStore, engine, viewportState, rowScope)
        } else {
          dp.title
        }
      if (targetId.isEmpty() && !dp.open) {
        if (dp.presentation != 0) {
          OpenDialogStack.closeTopMost(stateStore, dp.presentation, isTrusted, onStateChanged)
          return
        }
        if (!dp.hasDialogType() && resolvedMessage.isEmpty() && resolvedTitle.isEmpty()) {
          return
        }
      }
      val isNodeTargeted =
        dp.dialogType == DialogParams.DialogType.CUSTOM ||
          (!dp.hasDialogType() && targetId.isNotEmpty())
      val isAlertOrConfirm =
        !isNodeTargeted &&
          ((dp.hasDialogType() &&
            (dp.dialogType == DialogParams.DialogType.ALERT ||
              dp.dialogType == DialogParams.DialogType.CONFIRM)) ||
            (targetId.isEmpty() && (resolvedMessage.isNotEmpty() || resolvedTitle.isNotEmpty())))
      if (isAlertOrConfirm) {
        val isConfirm = dp.dialogType == DialogParams.DialogType.CONFIRM
        val title = resolvedTitle.ifEmpty { if (isConfirm) "Confirm" else "Alert" }
        val message = resolvedMessage
        if (!isTrusted && viewportState != null) {
          val parsedButtons = mutableListOf<AetherHostState.DialogButton>()
          if (isConfirm) {
            parsedButtons.add(AetherHostState.DialogButton(text = "OK", isPrimary = true))
            parsedButtons.add(AetherHostState.DialogButton(text = "Cancel", isPrimary = false))
          }
          viewportState.untrustedDialog.value =
            AetherHostState.DialogModel(
              title = title,
              message = message,
              buttons = parsedButtons,
              onDismiss = { viewportState.untrustedDialog.value = null },
            )
          return
        }
        if (context != null) {
          try {
            val targetKey = dp.targetStateKey
            val targetBinding = dp.targetBinding
            // Layout-authored keys, gated under the route's trust. This native dialog is also
            // reached with no viewport, where `isTrusted` is false: fail closed, as elsewhere.
            fun writeChoice(value: String) {
              for (key in listOf(targetKey, targetBinding)) {
                if (key.isEmpty()) continue
                stateStore.writeGatedState(key, value, StateWriteSource.LAYOUT_COMMAND, isTrusted)
                onStateChanged?.invoke()
              }
            }
            // The button's command list runs after its result is written, one level deeper,
            // so it sees the answer and counts toward the depth cap like any nested list.
            fun runList(cmds: List<ClientCommand>) {
              for (sub in cmds) {
                handleProtoCommand(
                  cmd = sub,
                  stateStore = stateStore,
                  scope = scope,
                  navigationListener = navigationListener,
                  layoutCache = layoutCache,
                  namespace = namespace,
                  context = context,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = viewportState,
                  currentPath = safePath,
                  depth = depth + 1,
                  rowScope = rowScope,
                )
              }
            }
            // Exactly one outcome per dialog: a button, or a dismissal (back or outside tap).
            var answered = false
            fun answer(confirmed: Boolean) {
              if (answered) return
              answered = true
              if (isConfirm) writeChoice(confirmed.toString())
              runList(if (confirmed) dp.onConfirmList else dp.onCancelList)
            }
            val builder =
              android.app.AlertDialog.Builder(context)
                .setTitle(title)
                .setMessage(message)
                .setCancelable(isConfirm || dp.onCancelList.isNotEmpty())
                .setOnCancelListener { answer(false) }
                .setPositiveButton(dp.confirmLabel.ifEmpty { "OK" }) { d, _ ->
                  d.dismiss()
                  answer(true)
                }
            if (isConfirm) {
              builder.setNegativeButton(dp.cancelLabel.ifEmpty { "Cancel" }) { d, _ ->
                d.dismiss()
                answer(false)
              }
            }
            builder.show()
          } catch (_: Exception) {}
        }
      } else if (targetId.isNotEmpty()) {
        val isOpen = dp.open
        if (isOpen) {
          OpenDialogStack.onOpen(targetId, dp.presentation, dp.targetStateKey, dp.targetBinding)
        } else {
          OpenDialogStack.dismiss(targetId)
        }
        stateStore.setState("modal.$targetId.open", isOpen.toString())
        stateStore.setState("dialog.$targetId.open", isOpen.toString())
        stateStore.writeGatedState(
          "${targetId}_visible",
          isOpen.toString(),
          StateWriteSource.LAYOUT_COMMAND,
          isTrusted,
        )
        stateStore.setState("dialog.$targetId.modal", dp.modal.toString())
        if (dp.targetStateKey.isNotEmpty()) {
          stateStore.writeGatedState(
            dp.targetStateKey,
            isOpen.toString(),
            StateWriteSource.LAYOUT_COMMAND,
            isTrusted,
          )
        }
        if (dp.targetBinding.isNotEmpty()) {
          stateStore.writeGatedState(
            dp.targetBinding,
            isOpen.toString(),
            StateWriteSource.LAYOUT_COMMAND,
            isTrusted,
          )
        }
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_TOGGLE_CLASS -> {
      if (!cmd.hasToggleClassParams()) return
      val tcp = cmd.toggleClassParams
      val targetId =
        if (tcp.targetNodeIdExpr != null && tcp.targetNodeIdExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(tcp.targetNodeIdExpr, stateStore, engine, viewportState, rowScope)
            .removePrefix("#")
        } else {
          tcp.targetNodeId
        }
      val className =
        if (tcp.classNameExpr != null && tcp.classNameExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(tcp.classNameExpr, stateStore, engine, viewportState, rowScope)
        } else {
          tcp.className
        }
      if (targetId.isNotEmpty() && className.isNotEmpty()) {
        val key = "class.$targetId.$className"
        val next =
          if (tcp.hasToggle()) {
            tcp.toggle
          } else {
            val current = stateStore.getState(key) == "true"
            !current
          }
        stateStore.setState(key, next.toString())
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_SET_METADATA -> {
      if (!cmd.hasSetMetadataParams()) return
      val smp = cmd.setMetadataParams
      val title =
        if (smp.titleExpr != null && smp.titleExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(smp.titleExpr, stateStore, engine, viewportState, rowScope)
        } else {
          smp.title
        }
      if (title.isNotEmpty()) {
        stateStore.setState("sys.screen_title", title)
        // The host's Activity title belongs to the host: an embedded MCP App guest never sets it
        // (on the web its iframe cannot), nor does an untrusted route of the host app. An origin
        // session's app owns its own screen.
        val ownsHostTitle =
          !McpAppGuestRegistry.isGuest(stateStore) &&
            (isTrusted || viewportState?.sessionOrigin != null)
        if (ownsHostTitle) (context as? android.app.Activity)?.title = title
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_HAPTIC -> {
      if (!cmd.hasHapticParams()) return
      val hp = cmd.hapticParams
      // The pattern played, whether or not the device has a vibrator: the same
      // `sys.haptic.last_type` spellings as iOS and web (STATE_SEMANTICS.md §24).
      stateStore.setState("sys.haptic.last_type", hapticTypeName(hp.pattern))
      onStateChanged?.invoke()
      val vibrator =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
          val vibratorManager = context?.getSystemService(android.os.VibratorManager::class.java)
          vibratorManager?.defaultVibrator ?: context?.getSystemService(Vibrator::class.java)
        } else {
          context?.getSystemService(Vibrator::class.java)
        }
      if (vibrator != null) {
        try {
          if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val effect =
              when (hp.pattern) {
                HapticPattern.HAPTIC_PATTERN_SELECTION ->
                  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    VibrationEffect.createPredefined(VibrationEffect.EFFECT_CLICK)
                  } else {
                    VibrationEffect.createOneShot(20, VibrationEffect.DEFAULT_AMPLITUDE)
                  }
                HapticPattern.HAPTIC_PATTERN_IMPACT_LIGHT ->
                  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    VibrationEffect.createPredefined(VibrationEffect.EFFECT_TICK)
                  } else {
                    VibrationEffect.createOneShot(25, 80)
                  }
                HapticPattern.HAPTIC_PATTERN_IMPACT_MEDIUM ->
                  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    VibrationEffect.createPredefined(VibrationEffect.EFFECT_CLICK)
                  } else {
                    VibrationEffect.createOneShot(50, VibrationEffect.DEFAULT_AMPLITUDE)
                  }
                HapticPattern.HAPTIC_PATTERN_IMPACT_HEAVY ->
                  if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    VibrationEffect.createPredefined(VibrationEffect.EFFECT_HEAVY_CLICK)
                  } else {
                    VibrationEffect.createOneShot(80, 255)
                  }
                HapticPattern.HAPTIC_PATTERN_NOTIFICATION_SUCCESS ->
                  VibrationEffect.createOneShot(100, VibrationEffect.DEFAULT_AMPLITUDE)
                HapticPattern.HAPTIC_PATTERN_NOTIFICATION_WARNING ->
                  VibrationEffect.createWaveform(
                    longArrayOf(0, 80, 80, 80),
                    intArrayOf(0, 120, 0, 120),
                    -1,
                  )
                HapticPattern.HAPTIC_PATTERN_NOTIFICATION_ERROR ->
                  VibrationEffect.createWaveform(
                    longArrayOf(0, 150, 100, 150),
                    intArrayOf(0, 255, 0, 255),
                    -1,
                  )
                HapticPattern.HAPTIC_PATTERN_CUSTOM -> {
                  val dur = hp.durationMs.toLong().coerceIn(10L, 5000L)
                  val intensity = (hp.intensity * 255f).toInt().coerceIn(1, 255)
                  VibrationEffect.createOneShot(dur, intensity)
                }
                else -> VibrationEffect.createOneShot(50, VibrationEffect.DEFAULT_AMPLITUDE)
              }
            vibrator.vibrate(effect)
          } else {
            @Suppress("DEPRECATION") vibrator.vibrate(50)
          }
        } catch (_: Exception) {}
      }
    }
    CommandType.COMMAND_TYPE_CLIPBOARD -> {
      if (!cmd.hasClipboardParams()) return
      val cp = cmd.clipboardParams
      val isRead = cp.action == ClipboardParams.Action.READ
      // The pasteboard is shared with every other app. An untrusted route may never read it (it
      // would see what other apps copied: passwords, one-time codes) and may write it only right
      // after a user gesture ([UserActivation]), as browsers require. iOS, web and the `clipboard`
      // script plugin apply the same rule.
      val runSubCommands: (List<ClientCommand>) -> Unit = { cmds ->
        for (sub in cmds) {
          handleProtoCommand(
            cmd = sub,
            stateStore = stateStore,
            scope = scope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            currentPath = safePath,
            depth = depth + 1,
            rowScope = rowScope,
            telemetry = telemetry,
          )
        }
      }
      // The text a write puts on the pasteboard, evaluated once, before the policy check: an
      // untrusted route may write at most `MAX_CLIPBOARD_CHARS_UNTRUSTED` UTF-16 code units (JS
      // `string.length`), and a longer write is refused whole, never truncated
      // (STATE_SEMANTICS.md §6).
      val textToCopy =
        if (isRead) ""
        else if (cp.textExpr != null && cp.textExpr.rawBytes.isNotEmpty()) {
          evaluateExprAst(cp.textExpr, stateStore, engine, viewportState, rowScope)
        } else {
          cp.text
        }
      val isGuest = McpAppGuestRegistry.isGuest(stateStore)
      val blocked =
        when {
          isTrusted && !isGuest -> null
          isRead -> "clipboard.readText is blocked on untrusted route"
          !hasUserActivation(viewportState) ->
            "clipboard.writeText on an untrusted route needs a user gesture"
          textToCopy.length > SecurityConstants.MAX_CLIPBOARD_CHARS_UNTRUSTED ->
            CLIPBOARD_TOO_LONG_UNTRUSTED_MESSAGE
          else -> null
        }
      if (blocked != null) {
        // A refusal is the promise's rejection: an awaited call with a `catch` takes its
        // `on_error` (as on iOS and web); without one the handler stops, as before.
        if (cp.errorStateKey.isEmpty() && cp.onErrorList.isEmpty()) throw SecurityException(blocked)
        if (cp.errorStateKey.isNotEmpty()) {
          stateStore.writeGatedState(
            cp.errorStateKey,
            blocked,
            StateWriteSource.LAYOUT_COMMAND,
            isTrusted,
          )
        }
        runSubCommands(cp.onErrorList)
        return
      }
      if (isRead) {
        val targetKey = cp.targetStateKey
        val targetBinding = cp.targetBinding
        if (
          (targetKey.isNotEmpty() ||
            targetBinding.isNotEmpty() ||
            cp.onSuccessList.isNotEmpty() ||
            cp.onErrorList.isNotEmpty()) && context != null
        ) {
          val read: () -> Unit = {
            try {
              val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
              val clipText = cm?.primaryClip?.getItemAt(0)?.text?.toString() ?: ""
              if (targetKey.isNotEmpty()) {
                stateStore.setState(targetKey, clipText)
                onStateChanged?.invoke()
              }
              if (targetBinding.isNotEmpty()) {
                stateStore.setState(targetBinding, clipText)
              }
              runSubCommands(cp.onSuccessList)
            } catch (e: Exception) {
              if (cp.errorStateKey.isNotEmpty()) {
                stateStore.setState(cp.errorStateKey, e.message ?: "ClipboardReadFailed")
              }
              runSubCommands(cp.onErrorList)
            }
          }
          // An app a developer host opened from another origin asks the user first.
          if (viewportState == null) {
            read()
          } else {
            viewportState.withCapabilityConsent(
              CapabilityConsent.CAPABILITY_CLIPBOARD_READ,
              denied = {
                Log.w("The user did not allow this app to read the clipboard.")
                if (cp.errorStateKey.isNotEmpty()) {
                  stateStore.setState(cp.errorStateKey, "PermissionDenied")
                }
                runSubCommands(cp.onErrorList)
              },
              granted = read,
            )
          }
        }
      } else if (context != null) {
        try {
          val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
          cm?.setPrimaryClip(ClipData.newPlainText("Aether", textToCopy))
          runSubCommands(cp.onSuccessList)
        } catch (e: Exception) {
          if (cp.errorStateKey.isNotEmpty()) {
            stateStore.setState(cp.errorStateKey, e.message ?: "ClipboardWriteFailed")
          }
          runSubCommands(cp.onErrorList)
        }
      }
    }
    CommandType.COMMAND_TYPE_SHARE -> {
      if (!cmd.hasShareParams()) return
      // The share sheet hands content to another app: an untrusted route or MCP App guest may open
      // it only for a user gesture, and opening it uses the gesture up ([UserActivation]).
      if (
        (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) &&
          viewportState?.userActivation?.consume() != true
      ) {
        throw SecurityException("SecurityError: share on an untrusted route needs a user gesture")
      }
      val sp = cmd.shareParams
      if (context != null) {
        val rawTitle =
          if (sp.titleExpr != null && sp.titleExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(sp.titleExpr, stateStore, engine, viewportState, rowScope)
          } else {
            sp.title
          }
        val title = rawTitle.ifEmpty { "Aether Link" }
        val text =
          if (sp.textExpr != null && sp.textExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(sp.textExpr, stateStore, engine, viewportState, rowScope)
          } else {
            sp.text
          }
        val url =
          if (sp.urlExpr != null && sp.urlExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(sp.urlExpr, stateStore, engine, viewportState, rowScope)
          } else {
            sp.url
          }
        val rawDialogTitle =
          if (sp.dialogTitleExpr != null && sp.dialogTitleExpr.rawBytes.isNotEmpty()) {
            evaluateExprAst(sp.dialogTitleExpr, stateStore, engine, viewportState, rowScope)
          } else {
            sp.dialogTitle
          }
        val dialogTitle = rawDialogTitle.ifEmpty { "Share Link" }
        if (sp.filesList.isNotEmpty() || sp.blobId.isNotEmpty()) {
          val resolvedFiles =
            sp.filesList.map { f ->
              val fname =
                if (f.filenameExpr != null && f.filenameExpr.rawBytes.isNotEmpty()) {
                  evaluateExprAst(f.filenameExpr, stateStore, engine, viewportState, rowScope)
                } else {
                  f.filename
                }
              val fmime =
                if (f.mimeTypeExpr != null && f.mimeTypeExpr.rawBytes.isNotEmpty()) {
                  evaluateExprAst(f.mimeTypeExpr, stateStore, engine, viewportState, rowScope)
                } else {
                  f.mimeType
                }
              val fdataStr =
                if (f.dataExpr != null && f.dataExpr.rawBytes.isNotEmpty()) {
                  evaluateExprAst(f.dataExpr, stateStore, engine, viewportState, rowScope)
                } else {
                  ""
                }
              val furl =
                if (f.urlExpr != null && f.urlExpr.rawBytes.isNotEmpty()) {
                  evaluateExprAst(f.urlExpr, stateStore, engine, viewportState, rowScope)
                } else {
                  f.url
                }
              ResolvedShareFileSpec(
                filename = fname,
                mimeType = fmime,
                dataBytes = f.data,
                dataString = fdataStr,
                url = furl,
              )
            }.let { list ->
              if (sp.blobId.isNotEmpty()) {
                list + ResolvedShareFileSpec("", "", ByteArray(0), "", "", blobId = sp.blobId)
              } else {
                list
              }
            }
          dispatchShareFiles(
            context = context,
            scope = scope,
            title = rawTitle,
            text = text,
            url = url,
            dialogTitle = rawDialogTitle.ifEmpty { "Share" },
            specs = resolvedFiles,
            trusted = isTrusted,
            stateStore = stateStore,
            viewportState = viewportState,
          )
        } else {
          val shareContent =
            when {
              url.isNotEmpty() && text.isNotEmpty() -> "$text\n$url"
              url.isNotEmpty() -> url
              else -> text
            }
          if (shareContent.isNotEmpty()) {
            try {
              val intent =
                Intent(Intent.ACTION_SEND).apply {
                  type = "text/plain"
                  putExtra(Intent.EXTRA_SUBJECT, title)
                  putExtra(Intent.EXTRA_TEXT, shareContent)
                }
              val chooser =
                Intent.createChooser(intent, dialogTitle).apply {
                  flags = Intent.FLAG_ACTIVITY_NEW_TASK
                }
              context.startActivity(chooser)
            } catch (_: Exception) {}
          }
        }
      }
    }
    CommandType.COMMAND_TYPE_CAMERA -> {
      if (!cmd.hasCameraParams()) return
      if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
        throw SecurityException("SecurityError: camera action is blocked on untrusted route")
      }
      val cp = cmd.cameraParams
      val actionStr =
        when (cp.action) {
          CameraParams.Action.SCAN_QR -> "scan_qr"
          CameraParams.Action.CAPTURE_PHOTO -> "capture_photo"
          CameraParams.Action.PICK_IMAGE -> "pick_image"
          CameraParams.Action.REQUEST_PERMISSION -> "request_permission"
          else -> "scan_qr"
        }
      val facingStr =
        when (cp.facing) {
          CameraParams.Facing.FACING_BACK -> "back"
          CameraParams.Facing.FACING_FRONT -> "front"
          else -> "default"
        }
      // The same `sys.camera.*` keys on every platform.
      stateStore.setState("sys.camera.action", actionStr)
      stateStore.setState("sys.camera.facing", facingStr)
      stateStore.setState("sys.camera.quality", cp.quality.toString())
      stateStore.setState("sys.camera.allow_editing", cp.allowEditing.toString())
      // The continuation lists run after the result or the error is written, one level deeper
      // (STATE_SEMANTICS.md §19).
      fun runList(cmds: List<ClientCommand>) {
        for (sub in cmds) {
          handleProtoCommand(
            cmd = sub,
            stateStore = stateStore,
            scope = scope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            currentPath = safePath,
            depth = depth + 1,
            rowScope = rowScope,
          )
        }
      }
      // Exactly one outcome per command, even from an adapter that calls back twice.
      var settled = false
      val onResult: (com.google.aetherux.adapter.CameraResult) -> Unit = { result ->
        if (!settled) {
          settled = true
          when (result) {
            is com.google.aetherux.adapter.CameraResult.Success -> {
              if (cp.targetStateKey.isNotEmpty()) {
                stateStore.setState(cp.targetStateKey, result.value)
              }
              if (cp.targetBinding.isNotEmpty()) {
                stateStore.setState(cp.targetBinding, result.value)
              }
              onStateChanged?.invoke()
              runList(cp.onSuccessList)
            }
            is com.google.aetherux.adapter.CameraResult.Failure -> {
              if (cp.errorStateKey.isNotEmpty()) {
                stateStore.setState(cp.errorStateKey, result.message)
                onStateChanged?.invoke()
              }
              runList(cp.onErrorList)
            }
          }
        }
      }
      val cameraOpts =
        com.google.aetherux.adapter.CameraOptions(
          facing = facingStr,
          quality = cp.quality,
          allowEditing = cp.allowEditing,
        )
      val openCamera: () -> Unit = {
        if (actionStr == "request_permission") {
          com.google.aetherux.adapter.DeviceHardware.requestPermission { granted ->
            onResult(
              if (granted) {
                com.google.aetherux.adapter.CameraResult.Success("granted")
              } else {
                com.google.aetherux.adapter.CameraResult.Failure(
                  com.google.aetherux.adapter.CameraResult.PERMISSION_DENIED
                )
              }
            )
          }
        } else {
          com.google.aetherux.adapter.DeviceHardware.cameraRequest(actionStr, cameraOpts, onResult)
        }
      }
      // An app a developer host opened from another origin asks the user first; a refusal is the
      // same outcome as the system's.
      if (viewportState == null) {
        openCamera()
      } else {
        viewportState.withCapabilityConsent(
          CapabilityConsent.CAPABILITY_CAMERA,
          denied = {
            onResult(
              com.google.aetherux.adapter.CameraResult.Failure(
                com.google.aetherux.adapter.CameraResult.PERMISSION_DENIED
              )
            )
          },
          granted = openCamera,
        )
      }
    }
    CommandType.COMMAND_TYPE_SERIALIZE_FORM -> {
      if (!cmd.hasSerializeFormParams()) return
      val sfp = cmd.serializeFormParams
      val json = formDataJson(collectFormData(sfp.formNodeId, viewportState, stateStore, isTrusted))
      if (sfp.targetStateKey.isNotEmpty()) {
        stateStore.writeGatedState(
          sfp.targetStateKey,
          json,
          StateWriteSource.LAYOUT_COMMAND,
          isTrusted,
        )
      }
      // `target_binding` defaults to `$form` (layout.proto) whether or not a `target_state_key`
      // was also given; web and iOS write both.
      stateStore.writeGatedState(
        sfp.targetBinding.ifEmpty { "\$form" },
        json,
        StateWriteSource.LAYOUT_COMMAND,
        isTrusted,
      )
      onStateChanged?.invoke()
    }
    CommandType.COMMAND_TYPE_BATCH -> {
      if (!cmd.hasBatchParams()) return
      val batchList = cmd.batchParams.commandsList
      val maxBatch =
        if (!isTrusted) SecurityConstants.MAX_ACTION_BATCH_UNTRUSTED
        else SecurityConstants.MAX_ACTION_BATCH_TRUSTED
      if (batchList.size > maxBatch) {
        Log.w(
          "BATCH truncated to $maxBatch commands " +
            "(received ${batchList.size}, trusted=$isTrusted)"
        )
      }
      stateStore.beginBatch()
      try {
        for (sub in batchList.take(maxBatch)) {
          handleProtoCommand(
            cmd = sub,
            stateStore = stateStore,
            scope = scope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = namespace,
            context = context,
            onStateChanged = null,
            engine = engine,
            viewportState = viewportState,
            currentPath = safePath,
            depth = depth + 1,
            rowScope = rowScope,
            telemetry = telemetry,
          )
        }
      } finally {
        stateStore.commitBatch()
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_CONDITIONAL -> {
      if (!cmd.hasConditionalParams()) return
      val cp = cmd.conditionalParams
      // Evaluated once, before either list runs. Only `true` takes the then list; anything else,
      // an evaluation error (empty) included, takes the else list (STATE_SEMANTICS.md §18).
      val taken =
        cp.hasCondition() &&
          evaluateExprAst(cp.condition, stateStore, engine, viewportState, rowScope) == "true"
      val branch = if (taken) cp.thenCommandsList else cp.elseCommandsList
      val maxBatch =
        if (!isTrusted) SecurityConstants.MAX_ACTION_BATCH_UNTRUSTED
        else SecurityConstants.MAX_ACTION_BATCH_TRUSTED
      if (branch.size > maxBatch) {
        Log.w(
          "CONDITIONAL branch truncated to $maxBatch commands " +
            "(received ${branch.size}, trusted=$isTrusted)"
        )
      }
      for (sub in branch.take(maxBatch)) {
        handleProtoCommand(
          cmd = sub,
          stateStore = stateStore,
          scope = scope,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          namespace = namespace,
          context = context,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = viewportState,
          currentPath = safePath,
          depth = depth + 1,
          rowScope = rowScope,
          telemetry = telemetry,
        )
      }
    }
    CommandType.COMMAND_TYPE_SET_LOCALE -> {
      if (!cmd.hasSetLocaleParams()) return
      val slp = cmd.setLocaleParams
      val rawTag =
        if (slp.hasLocaleExpr()) {
          val evaluated =
            evaluateExprAst(slp.localeExpr, stateStore, engine, viewportState, rowScope)
          // An expression that resolves to nothing (empty, or an absent value, which coerces to
          // "null") is not a request to reset to the system locale or to switch to a language
          // named "null"; a reset is the literal `locale: ""`.
          if (evaluated.isBlank() || evaluated == "null") {
            Log.w("SET_LOCALE ignored: the locale expression evaluated to nothing")
            return
          }
          evaluated
        } else {
          slp.locale
        }
      val trimmed = rawTag.trim().replace('_', '-')
      if (trimmed.isNotEmpty() && !BCP47_TAG_REGEX.matches(trimmed)) {
        Log.w("SET_LOCALE ignored: not a BCP 47 tag")
        return
      }
      val targetLocales =
        if (trimmed.isEmpty()) {
          androidx.core.os.LocaleListCompat.getEmptyLocaleList()
        } else {
          val parsed = androidx.core.os.LocaleListCompat.forLanguageTags(trimmed)
          val firstLang = parsed.get(0)?.language
          if (parsed.isEmpty || firstLang.isNullOrBlank() || firstLang == "und") return
          parsed
        }
      val isGuest = McpAppGuestRegistry.isGuest(stateStore)
      val reloadRoute =
        safePath.takeIf { it.isNotBlank() }
          ?: viewportState?.currentRoute?.takeIf { it.isNotBlank() }
      val applyLocale = {
        if (!isGuest) {
          ResourceCacheManager.clear()
          setAppCompatApplicationLocales(targetLocales)
        }
        val effectiveTag =
          if (targetLocales.isEmpty) {
            stateStore.getState("sys.deviceLocale")?.takeIf { it.isNotBlank() }
              ?: resolveAcceptLanguageHeader().substringBefore(",").trim()
          } else {
            targetLocales.toLanguageTags()
          }
        if (effectiveTag.isNotEmpty()) {
          stateStore.setState("sys.locale", effectiveTag)
          val primaryLocale =
            if (!targetLocales.isEmpty) targetLocales.get(0)
            else java.util.Locale.forLanguageTag(effectiveTag)
          val isRtl =
            primaryLocale != null &&
              android.text.TextUtils.getLayoutDirectionFromLocale(primaryLocale) ==
                android.view.View.LAYOUT_DIRECTION_RTL
          stateStore.setState("sys.dir", if (isRtl) "rtl" else "ltr")
          stateStore.bumpLocaleGeneration()
        }
        if (!isGuest) {
          val refreshHandler = viewportState?.routeRefreshHandler
          Log.i(
            "SET_LOCALE -> '${effectiveTag.ifEmpty { "system" }}' " +
              "(Accept-Language: ${resolveAcceptLanguageHeader()}): reloading " +
              if (refreshHandler != null) "through the host" else "through the router queue"
          )
          if (reloadRoute != null && navigationListener != null) {
            navigationListener.onNavigate(reloadRoute, replace = true)
          }
          if (refreshHandler != null) {
            // The host refetches the route (sending the new Accept-Language) and applies it.
            refreshHandler(reloadRoute ?: "")
          } else {
            val activeEngine = engine ?: viewportState?.getOrCreateEngine(stateStore, layoutCache)
            activeEngine?.refreshViewport()
          }
        }
        onStateChanged?.invoke()
      }
      // AppCompat recreates the Activity, which must happen on the main thread; a script's
      // PluginCall reaches here on the JS dispatcher.
      if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) {
        applyLocale()
      } else {
        scope.launch(Dispatchers.Main) { applyLocale() }
      }
    }
    CommandType.COMMAND_TYPE_PATCH_ENTITIES -> {
      if (!cmd.hasPatchEntitiesParams()) return
      val rawBytes = cmd.patchEntitiesParams.rawBytes
      if (rawBytes.isNotEmpty()) {
        val applied = stateStore.applyEntityPatches(rawBytes, isTrusted)
        if (applied > 0) {
          onStateChanged?.invoke()
        }
      }
    }
    CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION -> {
      if (!cmd.hasInvokeHostFunctionParams()) return
      val p = cmd.invokeHostFunctionParams
      if (p.functionId.isEmpty()) return
      val guestHandle = McpAppGuestRegistry.get(stateStore)
      if (guestHandle != null) {
        if (p.functionId == "callTool") {
          val argEngine =
            if (p.args.isEmpty()) null else engine ?: viewportState?.getOrCreateEngine(stateStore)
          val args =
            p.args.mapValues { (_, expr) ->
              if (expr.rawBytes.isEmpty()) ""
              else argEngine?.evaluateAstInRowScope(expr.rawBytes, rowScope) ?: ""
            }
          guestHandle.invokeToolCall(args["name"].orEmpty(), args["arguments"] ?: "{}")
        } else {
          Log.w("INVOKE_HOST_FUNCTION('${p.functionId}'): refused inside MCP App guest")
        }
        return
      }
      // A session screen belongs to an app from another origin, opened in a developer host.
      // The host's functions run with the host's privileges, and `allowUntrusted` only covers
      // this app's own untrusted routes, so a session never reaches them.
      if (viewportState?.sessionOrigin != null) {
        Log.w("INVOKE_HOST_FUNCTION: refused, a session cannot call host functions")
        return
      }
      if (!isTrusted && p.functionId.startsWith("aether.")) {
        Log.w(
          "INVOKE_HOST_FUNCTION: reserved host function '${p.functionId}' is blocked on untrusted routes"
        )
        return
      }
      val argEngine =
        if (p.args.isEmpty()) null else engine ?: viewportState?.getOrCreateEngine(stateStore)
      val args =
        p.args.mapValues { (_, expr) ->
          if (expr.rawBytes.isEmpty()) ""
          else argEngine?.evaluateAstInRowScope(expr.rawBytes, rowScope) ?: ""
        }
      val event =
        if (p.passEvent) InteractionEvent.extractFields(rowScope.bytes) ?: ByteArray(0)
        else ByteArray(0)
      // A typed payload gets the args that name its fields written in, so the handler reads one
      // final message; it still receives every arg.
      val payload = DirectJniBridge.patchHostPayload(p.payloadType, p.payload, args) ?: p.payload
      val deltaCall =
        HostFunctionCall(
          p.functionId,
          p.instanceId,
          args,
          payload,
          p.payloadType,
          event,
          stateStore,
        )
      HostFunctionRegistry.invokeAsync(deltaCall, isTrusted) { outcome ->
        when (outcome) {
          is AsyncHostInvokeOutcome.Completed -> {
            val delta = outcome.reply?.stateDelta
            if (delta != null && delta.isNotEmpty()) {
              applyHostStateDeltaSafely(stateStore, delta, scope, onStateChanged)
            }
          }
          is AsyncHostInvokeOutcome.Failed -> {
            Log.w("INVOKE_HOST_FUNCTION: '${p.functionId}' threw: ${outcome.error.message}")
          }
          AsyncHostInvokeOutcome.Unregistered,
          AsyncHostInvokeOutcome.Denied -> Unit
        }
      }
    }
    CommandType.COMMAND_TYPE_AUTH -> {
      if (!cmd.hasAuthParams()) return
      if (
        !isTrusted ||
          viewportState?.sessionOrigin != null ||
          McpAppGuestRegistry.isGuest(stateStore)
      ) {
        Log.w("AUTH: refused on untrusted route, origin session, or MCP App guest")
        return
      }
      val authParams = cmd.authParams
      val op = authParams.op
      val needsGesture =
        op == AuthParams.Op.AUTH_OP_SIGN_IN || op == AuthParams.Op.AUTH_OP_SWITCH_ACCOUNT
      val resolvedAccountId =
        if (authParams.hasAccountIdExpr()) {
          evaluateExprAst(authParams.accountIdExpr, stateStore, engine, viewportState, rowScope)
        } else {
          authParams.accountId
        }
      val hint = authParams.loginHint
      fun runAuthList(cmds: List<ClientCommand>, errorCode: String?) {
        val nextScope =
          if (errorCode != null) rowScope.withEvent(InteractionEvent.of("error" to errorCode))
          else rowScope
        for (sub in cmds) {
          handleProtoCommand(
            cmd = sub,
            stateStore = stateStore,
            scope = scope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            currentPath = safePath,
            depth = depth + 1,
            rowScope = nextScope,
            telemetry = telemetry,
          )
        }
      }
      if (needsGesture && viewportState != null && !viewportState.userActivation.consume()) {
        Log.w("AUTH: $op requires a user gesture")
        runAuthList(authParams.onErrorList, "user_activation_required")
        return
      }
      if (!Auth.hasProvider()) {
        Log.w("AUTH ($op): no CredentialProvider registered")
        runAuthList(authParams.onErrorList, "unavailable")
        return
      }
      // The provider may block (an interactive sign-in flow, a token refresh): run it off the
      // main thread, then publish `sys.auth.*` and run the continuations on the main thread.
      scope.launch(Dispatchers.Main) {
        val result =
          withContext(Dispatchers.IO) { Auth.runProviderAuthOp(op, resolvedAccountId, hint) }
        val authError = Auth.finishAuthCommand(op, result, stateStore, layoutCache)
        if (authError != null) {
          runAuthList(authParams.onErrorList, authError)
        } else {
          runAuthList(authParams.onSuccessList, null)
        }
        onStateChanged?.invoke()
      }
    }
    CommandType.COMMAND_TYPE_NOTIFICATIONS -> {
      if (!cmd.hasNotificationsParams()) return
      if (
        !isTrusted ||
          viewportState?.sessionOrigin != null ||
          McpAppGuestRegistry.isGuest(stateStore)
      ) {
        Log.w("NOTIFICATIONS: refused on untrusted route, origin session, or MCP App guest")
        return
      }
      val notifParams = cmd.notificationsParams
      val op = notifParams.op
      fun runNotificationsList(cmds: List<ClientCommand>, errorCode: String?) {
        val nextScope =
          if (errorCode != null) rowScope.withEvent(InteractionEvent.of("error" to errorCode))
          else rowScope
        for (sub in cmds) {
          handleProtoCommand(
            cmd = sub,
            stateStore = stateStore,
            scope = scope,
            navigationListener = navigationListener,
            layoutCache = layoutCache,
            namespace = namespace,
            context = context,
            onStateChanged = onStateChanged,
            engine = engine,
            viewportState = viewportState,
            currentPath = safePath,
            depth = depth + 1,
            rowScope = nextScope,
            telemetry = telemetry,
          )
        }
      }
      if (
        op == NotificationsParams.Op.NOTIFICATIONS_OP_REQUEST_PERMISSION &&
          viewportState != null &&
          !viewportState.userActivation.consume()
      ) {
        Log.w("NOTIFICATIONS: $op requires a user gesture")
        runNotificationsList(notifParams.onErrorList, "user_activation_required")
        return
      }
      val handler = NotificationsCommandBridge.handler
      if (handler == null || !handler.isAvailable()) {
        Log.w("NOTIFICATIONS ($op): notifications runtime unavailable")
        runNotificationsList(notifParams.onErrorList, "unavailable")
        return
      }
      scope.launch(Dispatchers.Main) {
        val notifError = handler.execute(op, context, stateStore, layoutCache)
        if (notifError != null) {
          runNotificationsList(notifParams.onErrorList, notifError)
        } else {
          runNotificationsList(notifParams.onSuccessList, null)
        }
        onStateChanged?.invoke()
      }
    }
    else -> {}
  }
}

private val BCP47_TAG_REGEX = Regex("^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$")

/**
 * The refusal of an untrusted clipboard write longer than
 * [SecurityConstants.MAX_CLIPBOARD_CHARS_UNTRUSTED]; the same text on iOS and web.
 */
internal const val CLIPBOARD_TOO_LONG_UNTRUSTED_MESSAGE =
  "clipboard.writeText on an untrusted route is limited to 10000 characters"

/** The `sys.haptic.last_type` spelling of [pattern] (STATE_SEMANTICS.md §24). */
internal fun hapticTypeName(pattern: HapticPattern): String =
  when (pattern) {
    HapticPattern.HAPTIC_PATTERN_SELECTION -> "selection"
    HapticPattern.HAPTIC_PATTERN_IMPACT_LIGHT -> "light"
    HapticPattern.HAPTIC_PATTERN_IMPACT_MEDIUM -> "medium"
    HapticPattern.HAPTIC_PATTERN_IMPACT_HEAVY -> "heavy"
    HapticPattern.HAPTIC_PATTERN_NOTIFICATION_SUCCESS -> "success"
    HapticPattern.HAPTIC_PATTERN_NOTIFICATION_WARNING -> "warning"
    HapticPattern.HAPTIC_PATTERN_NOTIFICATION_ERROR -> "error"
    else -> "custom"
  }
