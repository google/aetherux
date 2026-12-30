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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers", "DiscouragedApi")
@file:OptIn(
  androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
  androidx.compose.foundation.ExperimentalFoundationApi::class,
  androidx.compose.material3.ExperimentalMaterial3Api::class,
)

package com.google.aetherux.render

import android.annotation.SuppressLint
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.adapter.resolveRelativeRouteUrl
import java.net.URL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@androidx.compose.runtime.Stable
class ComposeComponentContext(
  val viewportState: AetherHostState,
  val stateStore: StateStore,
  val scope: CoroutineScope,
  val layoutCache: LayoutCache?,
  val navigationListener: NavigationListener?,
  parent: UpbNode? = null,
  val contentPaddingModifier: Modifier = Modifier,
) {
  internal var leanEnv: LeanRenderEnv? = null
  internal var parentHandle: Long = parent?.handle ?: INVALID_NODE_HANDLE
  val parent: UpbNode?
    get() =
      if (parentHandle != INVALID_NODE_HANDLE && parentHandle != 0L) UpbNode(parentHandle) else null
}

/**
 * Writes a value control's bound state key through the layout-command trust gate.
 *
 * A control's `input_state_key` / `value` binding is authored in the layout, so it is gated exactly
 * as a typed `SET_STATE` to the same key ([gatedStateKey]): an untrusted route cannot bind a toggle
 * to `sys.` bookkeeping, and its `storage.` / `session.` keys land in the sandbox. Returns the key
 * actually written, or `null` when the key was empty or the gate dropped the write. Mirrors
 * `writeControlState` in the iOS SDK.
 */
internal fun writeControlState(
  stateStore: StateStore,
  viewportState: AetherHostState,
  key: String,
  value: String,
): String? {
  if (key.isEmpty() || stateStore.isClosed || viewportState.getRawHandleOrZero() == 0L) return null
  return stateStore.writeGatedState(
    key,
    value,
    StateWriteSource.LAYOUT_COMMAND,
    viewportState.isTrusted,
  )
}

internal fun ComposeComponentContext.writeControlState(key: String, value: String): String? =
  writeControlState(stateStore, viewportState, key, value)

/**
 * Observes a value control's bound [key] through [controlReadKey], the key [writeControlState]
 * writes under this route's trust. Mirrors `observedControlState` in the iOS SDK.
 */
@Composable
internal fun ComposeComponentContext.observeControlState(key: String) =
  stateStore.observeState(controlReadKey(key, viewportState.isTrusted))

/**
 * Normalizes a binding's state key by stripping the `state.` namespace prefix. Returns `null` for a
 * blank key.
 */
fun resolveCleanStateKey(rawKey: String?): String? {
  if (rawKey.isNullOrEmpty()) return null
  return rawKey.trim().removePrefix("state.")
}

typealias ComposeComponentBuilder =
  @Composable (node: UpbNode, layoutModifier: Modifier, context: ComposeComponentContext) -> Unit

/**
 * Opens the connection the lazy view's layout fetch uses.
 *
 * The indirection exists so a test can hand back a connection it can interrogate; production never
 * sets [opener] and gets the plain `java.net.URL` path. Same shape as [RoutePrefetch.observer].
 */
internal object LazyViewHttp {
  /** Replaces the real opener while non-null. Test-only. */
  @Volatile var opener: ((url: String) -> java.net.HttpURLConnection)? = null

  fun open(url: String): java.net.HttpURLConnection =
    opener?.invoke(url) ?: (java.net.URL(url).openConnection() as java.net.HttpURLConnection)
}

/** The outcome of one lazy-view layout request ([fetchLazyLayout]). */
internal sealed interface LazyFetch {
  /** A whole layout response, ready to apply. */
  class Layout(val bytes: ByteArray) : LazyFetch

  /**
   * The server answered for a layout this client advertised but cannot produce (a 304, or a
   * response without its layout that the held layouts cannot complete): ask again without
   * advertising.
   */
  object Again : LazyFetch

  class Failed(val status: Int) : LazyFetch
}

/**
 * A lazy view's loaded layout and the evaluated `url` it was loaded for. The rendered subtree is
 * keyed on [url], so a new target (a bound `src`) never reuses the previous layout's composition.
 */
internal class LoadedLazyView(val url: String, val viewport: AetherHostState)

/**
 * Requests the lazy view layout at [url]. With [advertiseLfhs], the layouts this client recently
 * rendered go out as `X-Aether-LFHs`, so the server may omit one the client holds; [heldLayouts]
 * then splices it back in ([LayoutCache.completeLayoutResponse]). Blocking.
 */
internal fun fetchLazyLayout(
  url: String,
  heldLayouts: LayoutCache?,
  advertiseLfhs: Boolean,
  appBaseUrl: String? = RuntimeEnv.baseUrlOrNull(),
  trusted: Boolean = true,
  inSession: Boolean = false,
): LazyFetch {
  // The user's credentials when the URL is the app's own (or an auth origin), with one refresh and
  // retry on a 401 (STATE_SEMANTICS.md §22). An untrusted route or dev_host session never carries
  // host credentials.
  val conn =
    Auth.openAuthorized(
      url = url,
      kind = AuthRequestKind.LAZY_VIEW,
      appBaseUrl = appBaseUrl,
      trusted = trusted,
      inSession = inSession,
      open = {
        LazyViewHttp.open(url).apply {
          connectTimeout = 3000
          readTimeout = 3000
          requestMethod = "GET"
          if (!trusted || inSession) {
            useCaches = false
            instanceFollowRedirects = false
          }
          setRequestProperty("Accept", LayoutStream.ACCEPT)
          setRequestProperty("Accept-Language", resolveAcceptLanguageHeader())
          setRequestProperty("X-Aether-Client", "native")
          for ((name, value) in LayoutCache.nativeAssetHeaders()) {
            setRequestProperty(name, value)
          }
          if (advertiseLfhs && !inSession) {
            val lfhHeader = LfhCache.getLfhHeaderValue()
            if (lfhHeader.isNotBlank()) {
              setRequestProperty("X-Aether-LFHs", lfhHeader)
            }
          }
        }
      },
    )
  // `inputStream.use` closes the stream but leaves the connection holding its socket in the
  // keep-alive pool, so releasing it needs a finally of its own. A streamed layout's connection
  // stays open until the rest of it has been applied to the lazy view's sub-viewport.
  var streamed = false
  try {
    return when (val status = conn.responseCode) {
      200 -> {
        val complete: (ByteArray) -> ByteArray? = { bytes ->
          if (heldLayouts != null && !inSession) {
            heldLayouts.completeLayoutResponse(bytes)
          } else {
            bytes
          }
        }
        val whole =
          if (LayoutStream.isStream(conn.contentType)) {
            readLayoutStreamShell(conn.inputStream, onClose = { conn.disconnect() }, complete)
              ?.also { streamed = true }
          } else {
            complete(conn.inputStream.use { it.readBytes() })
          }
        if (whole != null) LazyFetch.Layout(whole) else LazyFetch.Again
      }
      304 -> if (advertiseLfhs) LazyFetch.Again else LazyFetch.Failed(status)
      else -> LazyFetch.Failed(status)
    }
  } finally {
    if (!streamed) conn.disconnect()
  }
}

/**
 * Extracts field 1 (`string lfh = 1`, tag `0x0A`) from a serialized `LayoutResponse` without
 * allocating a full `LayoutResponse` message, `ByteString` copies of `visual_tree`/`dynamic_state`,
 * or `StateDelta` submessages on the JVM heap.
 */
private fun extractLayoutResponseLfh(bytes: ByteArray): String {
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
  while (pos < limit) {
    val tag = readVarint()
    if (tag <= 0L) break
    when ((tag and 0x07L).toInt()) {
      0 -> {
        if (readVarint() < 0L && pos >= limit) break
      }
      1 -> {
        pos += 8
        if (pos > limit) break
      }
      2 -> {
        val len = readVarint().toInt()
        if (len < 0 || pos + len > limit) break
        if (tag == 0x0AL && len > 0) {
          lfh = String(bytes, pos, len, Charsets.UTF_8)
        }
        pos += len
      }
      5 -> {
        pos += 4
        if (pos > limit) break
      }
      else -> break
    }
  }
  return lfh
}

/**
 * After a failed load of [url]: closes and forgets a layout [shown] for an earlier url, which is
 * not this target's content. A layout of the same url (a reload for a new active route) stays.
 */
internal fun dropStaleLazyLayout(shown: LoadedLazyView?, url: String, clear: () -> Unit) {
  if (shown != null && shown.url != url) {
    clear()
    shown.viewport.close()
  }
}

@SuppressLint("GlobalCoroutineDispatchers", "DiscouragedApi")
object ComponentRegistry {
  private val registry = mutableMapOf<String, ComposeComponentBuilder>()
  private var defaultRegistry: Map<String, ComposeComponentBuilder> = emptyMap()
  private val overriddenTypes = mutableSetOf<String>()
  private val overriddenBuiltInTypes = mutableSetOf<String>()
  @Volatile private var hasBuiltInPrimitiveOverride = false
  /**
   * Whether the built-in builders are registered. They are registered on first use of the registry
   * ([get], [getCustomFast], [register], [clear]) rather than when the object initializes, so the
   * flat canvas path, which only asks [hasCustomOverride] / [hasAnyCustomOverride], never builds
   * them.
   */
  @Volatile private var defaultsRegistered = false

  /** Set only by the thread registering the defaults, while it holds the registry's lock. */
  private var isRegisteringDefaults = false

  /** Whether the calling thread is inside [ensureDefaultsRegistered]. */
  private fun registeringDefaultsOnThisThread(): Boolean =
    isRegisteringDefaults && Thread.holdsLock(this)

  /** Registry keys of the built-ins the lean renderer draws without a registry lookup. */
  private val LEAN_FAST_PATH_BUILTINS =
    setOf(
      ClientNodeType.BOX.registryKey,
      ClientNodeType.STACK.registryKey,
      ClientNodeType.EACH.registryKey,
      ClientNodeType.TEXT.registryKey,
      ClientNodeType.BUTTON.registryKey,
      ClientNodeType.IMAGE.registryKey,
      ClientNodeType.SCROLL_VIEW.registryKey,
    )

  internal fun isBuiltInFastPathType(type: String): Boolean = type in LEAN_FAST_PATH_BUILTINS

  /**
   * Every built-in's registry key ([ClientNodeType.registryKey]). A `custom_type` never resolves to
   * one of these: built-ins dispatch by node type only.
   */
  private val BUILT_IN_KEYS: Set<String> =
    ClientNodeType.entries.mapTo(HashSet()) { it.registryKey }

  internal fun isBuiltInKey(name: String): Boolean = name in BUILT_IN_KEYS

  private fun ensureDefaultsRegistered() {
    if (defaultsRegistered) return
    synchronized(this) {
      if (defaultsRegistered) return
      isRegisteringDefaults = true
      try {
        initMetaAndCustomComponents()
        registerLayoutComponents()
        registerScrollComponents()
        registerTextComponents()
        registerFormComponents()
        registerMediaComponents()
        registerNavigationComponents()
        Log.v { "Registry initialized with keys: ${registry.keys}" }
        defaultRegistry = registry.toMap()
        defaultsRegistered = true
      } finally {
        isRegisteringDefaults = false
      }
    }
  }

  private fun initMetaAndCustomComponents() {
    // NodeType.SUB_LAYOUT_REF: the core resolves the referenced subtree into this node's children
    // before the tree reaches us, so the node is a plain container.
    val subLayoutRefBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
      val vp = LocalViewportHandle.current
      Box(modifier = layoutModifier) {
        node.forEachChild(vp) { child ->
          RenderComposeNodeSingle(
            node = child,
            viewportState = context.viewportState,
            stateStore = context.stateStore,
            modifier = androidx.compose.ui.Modifier,
            parent = node,
            layoutCache = context.layoutCache,
            navigationListener = context.navigationListener,
          )
        }
      }
    }
    register("SUB_LAYOUT_REF", subLayoutRefBuilder)

    val lazyViewBuilder: ComposeComponentBuilder = lazyView@{ node, layoutModifier, context ->
      val vp = LocalViewportHandle.current
      when (mcpAppLazySlotMode(node, vp)) {
        McpAppSlotMode.FRAME -> {
          McpAppAetherSlot(node, layoutModifier, context, node.mcpAppSlotEmbedId(vp))
          return@lazyView
        }
        McpAppSlotMode.NOTHING -> return@lazyView
        McpAppSlotMode.ORDINARY -> Unit
      }
      // Typed `url` only (compiler maps lazyTargetUrl/lazy-target-url onto it).
      val rawTargetUrl = node.urlStr(vp) ?: ""

      val compositionActivePath = LocalActivePath.current
      val activeRoute = compositionActivePath.ifEmpty {
        context.stateStore.observeState("_aether_active_route").value
          ?: context.stateStore.observeState("sys.active_route").value
          ?: context.stateStore.observeState("sys.initial_route").value
      }

      // Not keyed on the url: when a bound `src` changes, the previous layout stays on screen until
      // the next one is published (no flash, as on the web), and the subtree below is keyed on
      // the url it was loaded for, so the swap disposes the old subtree's composition.
      var loaded by remember { mutableStateOf<LoadedLazyView?>(null) }
      // A failed load shows the nearest ERROR_BOUNDARY's FALLBACK (`ERROR_BOUNDARIES_KEY`), as
      // Web's `lazy_views.ts` triggers its boundary; a later successful load clears the mark.
      val errorBoundaryId = remember(node.handle, vp) { nearestErrorBoundaryId(vp, node) }
      // Its first load is a suspension source: the nearest SUSPENSE shows its FALLBACK until the
      // load settles (README §7 rule 4d). A later url change keeps the old layout on screen and
      // suspends nothing.
      val suspenseId = remember(node.handle, vp) { nearestSuspenseId(vp, node) }
      val suspenseSource = remember(node.handle, vp) { "lv:$vp:${node.handle}" }
      val settle = { suspenseId?.let { settleSuspense(context.stateStore, suspenseSource) } }

      // Lazy (the default) waits for the view to come within a viewport of the screen; `eager`
      // loads at mount (STATE_SEMANTICS.md "Lazy view loading"). Once it has started, a new url
      // loads at once; after an unload (no url) it waits again, as on the web.
      val waitsForViewport = lazyViewWaitsForViewport(node.loadingStrategyVal(vp))
      var started by remember { mutableStateOf(false) }
      var selfNear by remember { mutableStateOf(false) }
      // In a pending SUSPENSE's hidden content the view has no box: the FALLBACK on screen in its
      // place decides ([suspenseFallbackProbe]).
      val hidingCandidates = remember(node.handle, vp) { hidingSuspenseCandidates(vp, node) }
      val hiddenBy =
        if (hidingCandidates.isEmpty()) null
        else
          hidingSuspenseId(
            context.stateStore.observeState(SUSPENSE_PENDING_KEY).value,
            hidingCandidates,
          )
      val near =
        if (hiddenBy != null) context.viewportState.suspenseFallbackNear[hiddenBy] == true
        else selfNear
      val shouldLoad = !waitsForViewport || started || near

      androidx.compose.runtime.DisposableEffect(Unit) {
        onDispose {
          loaded?.viewport?.close()
          loaded = null
          settle()
        }
      }

      // A url change cancels the load in flight (this effect restarts) and loads the new one.
      LaunchedEffect(rawTargetUrl, activeRoute, shouldLoad) {
        if (rawTargetUrl.isEmpty()) {
          // No route to show: unload, and wait for the next one to come near again.
          loaded?.viewport?.close()
          loaded = null
          started = false
          settle()
        } else {
          // Registered at mount, before a lazy view comes near: the FALLBACK holds until the
          // view has loaded, however long it waits.
          if (loaded == null && suspenseId != null) {
            suspendSuspense(context.stateStore, suspenseId, suspenseSource)
          }
          if (!shouldLoad) return@LaunchedEffect
          started = true
          val parentTrust = context.viewportState.isTrusted
          val parentTrustCeiling = context.viewportState.trustCeiling
          val parentAllowedRpc = context.viewportState.allowedRpc
          val parentBlockedHostRoutes = context.viewportState.blockedHostRoutes
          val parentCurrentRoute = context.viewportState.currentRoute
          val parentServerBaseUrl = context.viewportState.serverBaseUrl
          val parentSessionOrigin = context.viewportState.sessionOrigin
          val parentNativeAssetScope = context.viewportState.nativeAssetScope
          val parentCapabilityConsent = context.viewportState.capabilityConsent
          val parentNavigationHistory = context.viewportState.navigationHistory
          val isGuest = McpAppGuestRegistry.isGuest(context.stateStore)
          val inSession = parentSessionOrigin != null || isGuest
          val configuredBase = parentServerBaseUrl.ifEmpty { null }
          val appBase = RuntimeEnv.baseUrlOrNull(configuredBase)
          kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            try {
              val resolvedRoute = resolveRelativeRouteUrl(rawTargetUrl, activeRoute).trimStart('/')
              val cleanRoute =
                if (resolvedRoute.endsWith(".pb")) resolvedRoute else "${resolvedRoute}.pb"
              val fetchUrlStr =
                if (inSession) {
                  RuntimeEnv.resolve(LayoutCache.routeUrl(cleanRoute, ""), configuredBase)
                } else {
                  RuntimeEnv.resolveRoute(cleanRoute, configuredBase)
                } ?: return@withContext
              Log.v { "Lazy view fetching target layout: '$fetchUrlStr'" }
              // Advertise the layouts this client holds only when it can splice one back in, and
              // never during a dev_host origin session.
              val heldLayouts = if (inSession) null else context.layoutCache
              var fetched =
                fetchLazyLayout(
                  fetchUrlStr,
                  heldLayouts,
                  advertiseLfhs = heldLayouts != null,
                  appBaseUrl = appBase,
                  trusted = parentTrust,
                  inSession = inSession,
                )
              if (fetched is LazyFetch.Again) {
                // A 304, or a response without a layout this client does not hold: ask again
                // for the whole layout.
                fetched =
                  fetchLazyLayout(
                    fetchUrlStr,
                    heldLayouts,
                    advertiseLfhs = false,
                    appBaseUrl = appBase,
                    trusted = parentTrust,
                    inSession = inSession,
                  )
              }
              when (fetched) {
                is LazyFetch.Layout -> {
                  val bytes = fetched.bytes
                  Log.v { "Lazy view received ${bytes.size} bytes for route='$resolvedRoute'" }

                  if (!inSession) {
                    val responseLfh = extractLayoutResponseLfh(bytes)
                    if (responseLfh.isNotBlank()) {
                      LfhCache.addLfh(responseLfh)
                    }
                  }
                  // The viewport owns a native arena from the moment it is constructed, but
                  // nothing can release it until it reaches `loadedViewport`, where the
                  // DisposableEffect above takes ownership. Until then this block is the only
                  // owner, so it closes it on every path that does not publish it: a parse
                  // failure below, or cancellation of this coroutine while the handoff to the
                  // main thread is still pending. There is no finalizer to rescue it.
                  val subViewport = AetherHostState()
                  var published = false
                  try {
                    // The subtree belongs to the parent's route/session and runs under its trust
                    // and native-asset scope.
                    subViewport.isTrusted = parentTrust
                    subViewport.trustCeiling = parentTrustCeiling
                    subViewport.allowedRpc = parentAllowedRpc
                    subViewport.blockedHostRoutes = parentBlockedHostRoutes
                    subViewport.currentRoute = parentCurrentRoute
                    subViewport.serverBaseUrl = parentServerBaseUrl
                    subViewport.sessionOrigin = parentSessionOrigin
                    subViewport.nativeAssetScope = parentNativeAssetScope
                    subViewport.capabilityConsent = parentCapabilityConsent
                    subViewport.navigationHistory = parentNavigationHistory
                    subViewport.setStateStore(context.stateStore)
                    // Its text inherits from the lazy view, as on the web.
                    subViewport.inheritTextFrom(context.viewportState, node)
                    // Same host as the layout; hold the mount until its styles are active.
                    LayoutCache.fetchMissingNativeAssets(
                      bytes,
                      configuredBase,
                      parentNativeAssetScope,
                    )
                    applySerializedLayout(bytes, subViewport, context.stateStore)
                    val subVpHandle = subViewport.getRawHandleOrZero()
                    val rootNode = upbRoot(subVpHandle)
                    Log.v {
                      "Lazy view parsed subcomponent rootNode='${rootNode.id(subVpHandle)}'" +
                        " (type=${rootNode.nodeType.name}, children=${rootNode.childCount(subVpHandle)})"
                    }
                    kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
                      val previous = loaded
                      loaded = LoadedLazyView(rawTargetUrl, subViewport)
                      previous?.viewport?.close()
                      // Inside the block and after the assignment, deliberately.
                      // `withContext` still throws CancellationException if the job is
                      // cancelled once the block has already returned, so a flag set outside
                      // it would close a viewport the composition is now rendering.
                      published = true
                      errorBoundaryId?.let { markErrorBoundary(context.stateStore, it, false) }
                      settle()
                    }
                  } finally {
                    if (!published) subViewport.close()
                  }
                }
                else -> {
                  val status = (fetched as? LazyFetch.Failed)?.status ?: 304
                  Log.w("Lazy view fetch returned HTTP $status")
                  kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
                    dropStaleLazyLayout(loaded, rawTargetUrl) { loaded = null }
                    errorBoundaryId?.let { markErrorBoundary(context.stateStore, it, true) }
                    settle()
                  }
                }
              }
            } catch (e: kotlinx.coroutines.CancellationException) {
              // The view went away; that is not a fetch failure, and swallowing it would
              // leave this coroutine completing normally after its scope was cancelled.
              throw e
            } catch (e: Exception) {
              // The URL layer puts the whole URL in its message, so the detail stays at `v`
              // and the warning names only the kind of failure.
              Log.v { "Lazy view fetch of '$rawTargetUrl' failed: ${e.message}" }
              Log.w("Failed to fetch a lazy view layout")
              kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Main) {
                dropStaleLazyLayout(loaded, rawTargetUrl) { loaded = null }
                errorBoundaryId?.let { markErrorBoundary(context.stateStore, it, true) }
                settle()
              }
            }
          }
          // Settled on every path the load completes by (one that never fetched included); a
          // cancelled load throws past this: its restart re-registers, its disposal settles.
          settle()
        }
      }

      val current = loaded
      val currentViewport = current?.viewport
      val currentRoot = currentViewport?.let { upbRoot(it.getRawHandleOrZero()) }
      val isLoaded = currentViewport != null && currentRoot != null && currentRoot.isValid

      val minHeightDpVal = node.minHeightDp(vp, context.viewportState) ?: 140.dp
      val sizedModifier =
        if (current == null) {
          layoutModifier.heightIn(min = minHeightDpVal)
        } else {
          layoutModifier
        }
      // Watches its own box until it comes near (unclipped, scroll offsets included), and
      // re-checks it when the viewport resizes.
      val boxModifier =
        sizedModifier.nearViewportProbe(enabled = !shouldLoad && hiddenBy == null) { isNear ->
          if (selfNear != isNear) selfNear = isNear
        }

      Box(modifier = boxModifier) {
        if (isLoaded) {
          rememberNodeVersion(context.viewportState, node).intValue
          context.viewportState.paintEpochState.intValue
          currentViewport!!.inheritTextFrom(context.viewportState, node)
          // Keyed on the url the layout was loaded for: a new target's layout is a new subtree,
          // and the old one's remembered state and effects are disposed with it.
          key(current!!.url) {
            val subLayoutCache =
              if (currentViewport.sessionOrigin != null) null else context.layoutCache
            LazyAgentToolsAttachment(
              viewportState = currentViewport,
              stateStore = context.stateStore,
              layoutCache = subLayoutCache,
              navigationListener = context.navigationListener,
            )
            RenderComposeNode(
              node = currentRoot!!,
              viewportState = currentViewport,
              stateStore = context.stateStore,
              modifier = androidx.compose.ui.Modifier,
              parent = node,
              layoutCache = subLayoutCache,
              navigationListener = context.navigationListener,
            )
          }
        } else {
          node.forEachChild(vp) { child ->
            RenderComposeNodeSingle(
              node = child,
              viewportState = context.viewportState,
              stateStore = context.stateStore,
              modifier = androidx.compose.ui.Modifier,
              parent = node,
              layoutCache = context.layoutCache,
              navigationListener = context.navigationListener,
            )
          }
        }
      }
    }

    register("LAZY_VIEW", lazyViewBuilder)

    val errorBoundaryBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
      val vp = LocalViewportHandle.current
      // Set when a lazy view under this boundary fails to load (`ERROR_BOUNDARIES_KEY`).
      val hasError =
        isErroredBoundary(context.stateStore.observeState(ERROR_BOUNDARIES_KEY).value, node.id(vp))
      val fallbackChild = node.children.find { it.nodeTypeVal(vp) == ClientNodeType.FALLBACK }
      val primaryChildren = node.children.filter { it.nodeTypeVal(vp) != ClientNodeType.FALLBACK }

      Box(modifier = layoutModifier) {
        if (hasError && fallbackChild != null) {
          RenderComposeNodeSingle(
            node = fallbackChild,
            viewportState = context.viewportState,
            stateStore = context.stateStore,
            modifier = androidx.compose.ui.Modifier,
            parent = node,
            layoutCache = context.layoutCache,
            navigationListener = context.navigationListener,
          )
        } else {
          for (child in primaryChildren) {
            RenderComposeNodeSingle(
              node = child,
              viewportState = context.viewportState,
              stateStore = context.stateStore,
              modifier = androidx.compose.ui.Modifier,
              parent = node,
              layoutCache = context.layoutCache,
              navigationListener = context.navigationListener,
            )
          }
        }
      }
    }

    register("ERROR_BOUNDARY", errorBoundaryBuilder)

    val fallbackBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
      val vp = LocalViewportHandle.current
      // A pending SUSPENSE's FALLBACK stands where its content will: the lazy views that content
      // hides load once it is near the viewport (STATE_SEMANTICS.md "Lazy view loading").
      Box(modifier = suspenseFallbackProbe(vp, node, context.viewportState, layoutModifier)) {
        node.forEachChild(vp) { child ->
          RenderComposeNodeSingle(
            node = child,
            viewportState = context.viewportState,
            stateStore = context.stateStore,
            modifier = androidx.compose.ui.Modifier,
            parent = node,
            layoutCache = context.layoutCache,
            navigationListener = context.navigationListener,
          )
        }
      }
    }

    register("FALLBACK", fallbackBuilder)

    val suspenseBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
      val vp = LocalViewportHandle.current
      // Under a stack parent a SUSPENSE is `display: contents` (README §7 rule 4d) and the stack
      // lays out its children (`emitStackChild`); this builder runs under any other parent. A
      // pending one shows its FALLBACK and keeps its content composed but hidden, so the loads
      // under it continue; a settled one shows its content.
      val pending =
        isPendingSuspense(context.stateStore.observeState(SUSPENSE_PENDING_KEY).value, node.id(vp))
      SuspenseBox(modifier = layoutModifier) {
        node.forEachChild(vp) { child ->
          val isFallback = child.nodeTypeVal(vp) == ClientNodeType.FALLBACK
          if (!isFallback || pending) {
            key(child.handle) {
              RenderComposeNodeSingle(
                node = child,
                viewportState = context.viewportState,
                stateStore = context.stateStore,
                modifier =
                  if (isFallback) androidx.compose.ui.Modifier
                  else suspenseContentModifier(pending, androidx.compose.ui.Modifier),
                parent = node,
                layoutCache = context.layoutCache,
                navigationListener = context.navigationListener,
              )
            }
          }
        }
      }
    }

    register("SUSPENSE", suspenseBuilder)

    // The Rust core expands an `Each` into its instances at mount and re-expands them on every
    // write to its items or query key (`RepeaterBinding` in core/src/lib.rs), so by the time it
    // reaches Compose it is a stack of already-materialised children: the compiler places the
    // list's `direction`/`gap` on the `Each` node itself.
    register("EACH", stackComponentBuilder)
    // --- 2. CUSTOM NATIVE OVERRIDES AND ESCAPE HATCHES ---

    // A NATIVE_VIEW this client didn't link renders its per-instance fallback: the node's
    // `FALLBACK` child, authored as `fallback` (native_views/README.md §6.3), as on iOS and the
    // web.
    val defaultNativeViewFallback: ComposeComponentBuilder = { node, layoutModifier, context ->
      RenderNativeViewFallback(node, layoutModifier, context)
    }
    val nativeViewBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
      val vp = LocalViewportHandle.current
      // `custom_type` is the native-view registry key; the generic host emits none.
      val customType = node.customTypeStr(vp)
      if (!customType.isNullOrEmpty() && !isBuiltInKey(customType)) {
        val customBuilder =
          context.viewportState.runtimeScope.componentOverrides[customType]
            ?: getComponent(customType)
        if (customBuilder != null) {
          customBuilder(node, layoutModifier, context)
        } else {
          val legacyRenderer = CustomComponentRegistry.get(customType)
          if (legacyRenderer != null) {
            val renderingContext =
              RenderingContext(
                viewportState = context.viewportState,
                stateStore = context.stateStore,
                renderUpbNode = { childNode, childModifier ->
                  RenderComposeNode(
                    node = childNode,
                    viewportState = context.viewportState,
                    stateStore = context.stateStore,
                    modifier = childModifier,
                    parent = node,
                    layoutCache = context.layoutCache,
                    navigationListener = context.navigationListener,
                  )
                },
              )
            legacyRenderer(node.customComponentProps(vp), node.children, renderingContext)
          } else {
            defaultNativeViewFallback(node, layoutModifier, context)
          }
        }
      } else {
        defaultNativeViewFallback(node, layoutModifier, context)
      }
    }
    register("NATIVE_VIEW", nativeViewBuilder)
  }

  @Composable
  @NonRestartableComposable
  internal fun RenderImageNode(
    node: UpbNode,
    vp: Long,
    renderFlags: Long,
    layoutModifier: Modifier,
    viewportState: AetherHostState?,
    layoutCache: LayoutCache?,
    env: LeanRenderEnv? = null,
    stateStore: StateStore? = null,
  ) {
    com.google.aetherux.render.RenderImageNode(
      node = node,
      vp = vp,
      renderFlags = renderFlags,
      layoutModifier = layoutModifier,
      viewportState = viewportState,
      layoutCache = layoutCache,
      env = env,
      stateStore = stateStore,
    )
  }

  @Composable
  @NonRestartableComposable
  internal fun RenderScrollViewNode(
    node: UpbNode,
    vp: Long,
    layoutModifier: Modifier,
    contentPaddingModifier: Modifier,
    viewportState: AetherHostState,
    stateStore: StateStore,
    layoutCache: LayoutCache?,
    navigationListener: NavigationListener?,
    env: LeanRenderEnv? = null,
  ) {
    com.google.aetherux.render.RenderScrollViewNode(
      node = node,
      vp = vp,
      layoutModifier = layoutModifier,
      contentPaddingModifier = contentPaddingModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
    )
  }

  @Composable
  @NonRestartableComposable
  internal fun LazyScrollPlanItem(
    plan: LazyScrollPlan,
    idx: Int,
    vp: Long,
    extraItemModifier: Modifier,
    viewportState: AetherHostState,
    stateStore: StateStore,
    layoutCache: LayoutCache?,
    navigationListener: NavigationListener?,
    env: LeanRenderEnv?,
    itemScope: androidx.compose.foundation.lazy.LazyItemScope? = null,
  ) {
    com.google.aetherux.render.LazyScrollPlanItem(
      plan = plan,
      idx = idx,
      vp = vp,
      extraItemModifier = extraItemModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
      itemScope = itemScope,
    )
  }

  @Composable
  @NonRestartableComposable
  internal fun RenderButtonNode(
    node: UpbNode,
    vp: Long,
    renderFlags: Long,
    layoutModifier: Modifier,
    viewportState: AetherHostState,
    stateStore: StateStore,
    layoutCache: LayoutCache?,
    navigationListener: NavigationListener?,
    env: LeanRenderEnv? = null,
  ) {
    com.google.aetherux.render.RenderButtonNode(
      node = node,
      vp = vp,
      renderFlags = renderFlags,
      layoutModifier = layoutModifier,
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      env = env,
    )
  }

  internal fun semanticBoxBuilder(node: UpbNode, vp: Long): ComposeComponentBuilder? =
    com.google.aetherux.render.semanticBoxBuilder(node, vp)

  /**
   * Registers [builder] under [type]. A [type] that case-folds to a built-in's registry key
   * (`"Text"`, `"ScrollView"`, `"app_bar"`) overrides that built-in and is stored under its key
   * ([ClientNodeType.registryKey]); the rename is logged once. Any other name is a host component,
   * rendered for a CUSTOM node with that `custom_type`.
   */
  fun register(type: String, builder: ComposeComponentBuilder) {
    val registeringDefaults = registeringDefaultsOnThisThread()
    put(if (registeringDefaults) type else builtInKeyFor(type), builder, registeringDefaults)
  }

  /**
   * Registers a native view package's [component] under its exact name. Unlike [register], a name
   * that case-folds to a built-in's key never overrides that built-in: a native view is reached
   * only through a NATIVE_VIEW node's `custom_type`.
   */
  internal fun registerNativeView(component: String, builder: ComposeComponentBuilder) {
    if (component in BUILT_IN_KEYS) {
      Log.w("Native view '$component' has a built-in's name and can never render")
    }
    put(component, builder, registeringDefaults = false)
  }

  private fun put(key: String, builder: ComposeComponentBuilder, registeringDefaults: Boolean) {
    if (!registeringDefaults) {
      ensureDefaultsRegistered()
    }
    registry[key] = builder
    if (!registeringDefaults) {
      if (defaultRegistry[key] === builder) {
        overriddenTypes.remove(key)
        if (overriddenBuiltInTypes.remove(key)) {
          hasBuiltInPrimitiveOverride = overriddenBuiltInTypes.isNotEmpty()
        }
      } else {
        overriddenTypes.add(key)
        if (key in LEAN_FAST_PATH_BUILTINS) {
          overriddenBuiltInTypes.add(key)
          hasBuiltInPrimitiveOverride = true
        }
      }
    }
  }

  /** [name] with case and `_` ignored, the form [builtInKeyFor] matches built-in keys in. */
  private fun foldName(name: String): String =
    name.replace("_", "").uppercase(java.util.Locale.ROOT)

  private val BUILT_IN_KEY_BY_FOLDED_NAME: Map<String, String> =
    ClientNodeType.entries.associate { foldName(it.registryKey) to it.registryKey }

  private val loggedBuiltInAliases: MutableSet<String> =
    java.util.concurrent.ConcurrentHashMap.newKeySet()

  /** The built-in registry key [name] case-folds to, or [name] itself when it names none. */
  internal fun builtInKeyFor(name: String): String {
    if (name in BUILT_IN_KEYS) return name
    val key = BUILT_IN_KEY_BY_FOLDED_NAME[foldName(name)] ?: return name
    if (loggedBuiltInAliases.add(name)) {
      Log.w("Component override '$name' is the built-in '$key'; registered as '$key'")
    }
    return key
  }

  /** Fast O(1) lookup by registry key, without logging. */
  internal fun getCustomFast(type: String): ComposeComponentBuilder? {
    ensureDefaultsRegistered()
    return registry[type]
  }

  /**
   * The host or native-view builder registered for a CUSTOM / NATIVE_VIEW node's `custom_type`
   * [name]; never a built-in, which dispatches by its node type.
   */
  internal fun getComponent(name: String): ComposeComponentBuilder? {
    if (name.isEmpty() || name in BUILT_IN_KEYS) return null
    ensureDefaultsRegistered()
    return registry[name]
  }

  /** The builder for registry key [type]: a [ClientNodeType.registryKey] or a component name. */
  fun get(type: String): ComposeComponentBuilder? {
    ensureDefaultsRegistered()
    val builder = registry[type]
    // `get` runs once per rendered node, so this has to be free when nobody is watching.
    Log.v { "Component lookup type='$type' hit=${builder != null}" }
    return builder
  }

  fun override(type: String, builder: ComposeComponentBuilder) {
    Log.v { "Registering developer override for component type '$type'" }
    register(type, builder)
  }

  /** Whether a host or test registered a non-default builder for [type] (as [register] keys it). */
  fun hasCustomOverride(type: String): Boolean {
    if (overriddenTypes.isEmpty()) return false
    return builtInKeyFor(type) in overriddenTypes
  }

  /** Whether any host or test registered a non-default builder. */
  internal fun hasAnyCustomOverride(): Boolean = overriddenTypes.isNotEmpty()

  /**
   * Whether any host or test registered a non-default builder for a built-in primitive handled by
   * the lean fast path (`BOX`, `STACK`, `EACH`, `TEXT`, `BUTTON`, `SCROLL_VIEW`).
   */
  internal fun hasAnyBuiltInOverride(): Boolean = hasBuiltInPrimitiveOverride

  fun clear() {
    ensureDefaultsRegistered()
    registry.clear()
    overriddenTypes.clear()
    overriddenBuiltInTypes.clear()
    hasBuiltInPrimitiveOverride = false
  }
}
