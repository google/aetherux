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

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import com.google.aetherux.adapter.NavigationListener
import java.net.URL
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Request headers a script may never set on `http.fetch`: they carry ambient credentials or are
 * owned by the transport. The same list as iOS (`forbiddenScriptRequestHeaders`); compared
 * case-insensitively, `Sec-*` and `Proxy-*` as prefixes.
 */
private val forbiddenScriptRequestHeaders =
  setOf(
    "cookie",
    "authorization",
    "host",
    "origin",
    "referer",
    "set-cookie",
    "content-length",
    "connection",
    "transfer-encoding",
  )

internal fun isForbiddenScriptRequestHeader(name: String): Boolean {
  val lower = name.trim().lowercase()
  return lower in forbiddenScriptRequestHeaders ||
    lower.startsWith("sec-") ||
    lower.startsWith("proxy-")
}

/**
 * Request headers a typed `SERVER_ACTION` may never set (`headers_expr`): the script list plus the
 * rollback id the client stamps itself. The same list as iOS and web.
 */
internal fun isForbiddenActionRequestHeader(name: String): Boolean =
  isForbiddenScriptRequestHeader(name) ||
    name.trim().equals("x-aether-rollback-id", ignoreCase = true)

fun dispatchNativePluginCall(
  call: ClientPluginCall,
  engine: AotEngine,
  viewportState: AetherHostState? = null,
  scope: kotlinx.coroutines.CoroutineScope,
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  stateStore: StateStore,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
) {
  dispatchNativePluginCallWithDepth(
    call = call,
    engine = engine,
    viewportState = viewportState,
    scope = scope,
    context = context,
    onStateChanged = onStateChanged,
    stateStore = stateStore,
    navigationListener = navigationListener,
    layoutCache = layoutCache,
    chainDepth = 0,
  )
}

private fun dispatchNativePluginCallWithDepth(
  call: ClientPluginCall,
  engine: AotEngine,
  viewportState: AetherHostState? = null,
  scope: kotlinx.coroutines.CoroutineScope,
  context: android.content.Context? = null,
  onStateChanged: (() -> Unit)? = null,
  stateStore: StateStore,
  navigationListener: NavigationListener? = null,
  layoutCache: LayoutCache? = null,
  chainDepth: Int,
) {
  val callbackId = call.callbackId
  // No viewport means no route to vouch for the script: fail closed, as iOS does.
  val isTrusted = viewportState?.isTrusted ?: false
  // Open while this dispatch runs synchronously; resolutions after return start a fresh chain
  // (matching iOS `PluginDispatchWindow`).
  val dispatchOpen = java.util.concurrent.atomic.AtomicBoolean(true)
  Log.v { "Native plugin invoked: case=${call.requestCase} callbackId=$callbackId" }

  fun resolvePluginOnJsThread(
    targetEngine: AotEngine,
    result: ClientPluginResult,
    targetScope: kotlinx.coroutines.CoroutineScope,
  ) {
    val nextDepth = if (dispatchOpen.get()) chainDepth + 1 else 0
    dispatchPluginResolutionOnJsThread(targetEngine, result, targetScope) { chainedCalls ->
      if (nextDepth > MAX_PLUGIN_CHAIN_DEPTH) {
        Log.e(
          "Dropping ${chainedCalls.size} chained plugin call(s): " +
            "callback chain exceeded depth $MAX_PLUGIN_CHAIN_DEPTH"
        )
        return@dispatchPluginResolutionOnJsThread
      }
      for (chained in chainedCalls) {
        dispatchNativePluginCallWithDepth(
          call = chained,
          engine = targetEngine,
          viewportState = viewportState,
          scope = targetScope,
          context = context,
          onStateChanged = onStateChanged,
          stateStore = stateStore,
          navigationListener = navigationListener,
          layoutCache = layoutCache,
          chainDepth = nextDepth,
        )
      }
    }
  }

  fun routeCommand(cmd: ClientCommand, currentPath: String? = null) {
    handleProtoCommand(
      cmd = cmd,
      stateStore = stateStore,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      context = context,
      onStateChanged = onStateChanged,
      engine = engine,
      viewportState = viewportState,
      currentPath = currentPath,
    )
  }

  // Runs [granted] once the user allows [capability] for an app a developer host opened from
  // another origin (at once for the host's own routes); otherwise rejects the call.
  fun withConsent(capability: String, purpose: String, granted: () -> Unit) {
    if (viewportState == null) {
      granted()
      return
    }
    viewportState.withCapabilityConsent(
      capability,
      denied = {
        resolvePluginOnJsThread(
          engine,
          pluginError(callbackId, "NotAllowedError: the user did not allow this app to $purpose"),
          scope,
        )
      },
      granted = granted,
    )
  }

  try {
    when (call.requestCase) {
      ClientPluginCall.RequestCase.ROUTER_PUSH,
      ClientPluginCall.RequestCase.ROUTER_REPLACE -> {
        val isReplace = call.requestCase == ClientPluginCall.RequestCase.ROUTER_REPLACE
        val rawPath = if (isReplace) call.routerReplace.path else call.routerPush.path
        val transition = if (isReplace) call.routerReplace.transition else call.routerPush.transition
        val currentRoute = viewportState?.currentRoute?.takeIf { it.isNotEmpty() }
        val navigateCmd =
          ClientCommand(
            type = CommandType.COMMAND_TYPE_NAVIGATE,
            _navigateParams =
              ClientNavigateParams(
                screenId = rawPath,
                replace = isReplace,
                transition = transition,
              ),
          )
        val dispatchNavigate: () -> Unit = { routeCommand(navigateCmd, currentRoute) }

        // The scheme allowlist applies at every trust level, as on web and iOS.
        if (isUnsafeNavigationScheme(rawPath)) {
          Log.w("Script blocked from navigating to a URL scheme that is not allowed.")
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: Unsafe URL scheme"),
            scope,
          )
          return
        }
        val pushScheme = urlSchemeOf(rawPath).orEmpty()
        // NAVIGATE opens these outside the app (`handleProtoCommand`); nothing to prefetch.
        if (
          pushScheme == "mailto" || pushScheme == "tel" || (!isTrusted && pushScheme.isNotEmpty())
        ) {
          dispatchNavigate()
          return
        }
        if (!isTrusted) {
          if (viewportState != null && !viewportState.isDestinationAllowed(rawPath)) {
            Log.w("Untrusted script blocked from navigating to a privileged route.")
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "SecurityError: Destination is not allowed"),
              scope,
            )
            return
          }
        }

        val pathStr = resolveRelativeNavigationUrl(rawPath, currentRoute)
        if (isKnownInPageRoute(stateStore, rawPath)) {
          dispatchNavigate()
          return
        }

        // A pre-derived layout is installed by the lookup itself, before NAVIGATE knows the route's
        // trust: it mounts untrusted, and NAVIGATE then shows it under the route's own trust. Any
        // other route NAVIGATE resolves (its installed copy, or the app's server).
        viewportState?.let { vs ->
          val prior = vs.routeTrust()
          vs.isTrusted = false
          vs.allowedRpc = emptyList()
          if (!loadPreDerivedLayout(vs, pathStr)) vs.restoreRouteTrust(prior)
        }
        dispatchNavigate()
      }
      ClientPluginCall.RequestCase.ROUTER_POP -> {
        if (RouterLocationRegistry.pop(stateStore)) {
          onStateChanged?.invoke()
          return
        }
        routeCommand(
          ClientCommand(
            type = CommandType.COMMAND_TYPE_NAVIGATE,
            _navigateParams = ClientNavigateParams(historyDelta = -1),
          )
        )
      }
      ClientPluginCall.RequestCase.ROUTER_UPDATE_LOCATION -> {
        val req = call.routerUpdateLocation
        val seedRoute =
          stateStore.getState("_aether_loc_route")?.takeIf { it.isNotEmpty() }
            ?: viewportState?.currentRoute?.takeIf { it.isNotEmpty() }
            ?: stateStore.getState("sys.active_route")
            ?: ""
        val allowTitle = isTrusted && McpAppGuestRegistry.get(stateStore) == null
        val vpRef = java.lang.ref.WeakReference(viewportState)
        val storeRef = java.lang.ref.WeakReference(stateStore)
        val navRef = java.lang.ref.WeakReference(navigationListener)
        val titleCallback: ((String) -> Unit)? =
          if (allowTitle && navigationListener != null) {
            { nextTitle ->
              scope.launch(kotlinx.coroutines.Dispatchers.Main) {
                navRef.get()?.onTitleChanged(nextTitle)
              }
            }
          } else {
            null
          }
        val isTitleAllowedNow: () -> Boolean = {
          val vp = vpRef.get()
          val st = storeRef.get()
          vp != null && vp.isTrusted && st != null && !st.isClosed && McpAppGuestRegistry.get(st) == null
        }
        val initialTitle = viewportState?.getTitle()?.takeIf { it.isNotEmpty() }
        RouterLocationRegistry.update(
          store = stateStore,
          seedRoute = seedRoute,
          initialTitle = initialTitle,
          search = req.search,
          hash = req.hash,
          stateJson = req.stateJson,
          hasTitle = req.hasTitle,
          title = req.title,
          replace = req.replace,
          allowTitle = allowTitle,
          isTitleAllowedNow = if (allowTitle) isTitleAllowedNow else null,
          onTitleChanged = titleCallback,
        )
      }
      ClientPluginCall.RequestCase.ROUTER_LOCATION_SUBSCRIBE -> {
        val subId = call.routerLocationSubscribe.subscriptionId
        if (subId.isNotEmpty() && callbackId.isNotEmpty() && !stateStore.isClosed) {
          val storeRef = java.lang.ref.WeakReference(stateStore)
          RouterLocationRegistry.subscribe(stateStore, subId) { envelope ->
            val st = storeRef.get()
            if (st != null && !st.isClosed) {
              resolvePluginOnJsThread(
                engine,
                ClientPluginResult.http(callbackId, 200, envelope),
                scope,
              )
            }
          }
        }
      }
      ClientPluginCall.RequestCase.ROUTER_LOCATION_UNSUBSCRIBE -> {
        val subId = call.routerLocationUnsubscribe.subscriptionId
        if (subId.isNotEmpty()) {
          RouterLocationRegistry.unsubscribe(stateStore, subId)
        }
      }
      ClientPluginCall.RequestCase.ROUTER_RELOAD -> {
        try {
          engine.getRouter().reload()
          scope.launch { onStateChanged?.invoke() }
        } catch (e: Exception) {
          Log.e("Failed to reload the route", e)
        }
      }
      ClientPluginCall.RequestCase.SYSTEM_REFRESH -> {
        try {
          engine.refreshViewport()
          scope.launch { onStateChanged?.invoke() }
        } catch (e: Exception) {
          Log.e("Failed to refresh the viewport", e)
        }
      }
      ClientPluginCall.RequestCase.OPEN_URL -> {
        val url = call.openUrl.url
        val guestHandle = McpAppGuestRegistry.get(stateStore)
        if (guestHandle != null) {
          val scheme = urlSchemeOf(url).orEmpty()
          if (scheme != "http" && scheme != "https") {
            resolvePluginOnJsThread(
              engine,
              pluginError(
                callbackId,
                "SecurityError: Only http(s) links are allowed in MCP App guests",
              ),
              scope,
            )
            return
          }
          guestHandle.openLink(url)
          resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
          return
        }
        // The fixed allowlist every platform uses at every trust level (`ALLOWED_URL_SCHEMES`), so
        // a script cannot fire an intent at an arbitrary app scheme.
        if (!isAllowedUrlScheme(url)) {
          Log.w("Script blocked from opening a URL scheme that is not allowed.")
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: Unsafe URL scheme"),
            scope,
          )
          return
        }
        if (context != null) {
          val intent =
            Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
              flags = Intent.FLAG_ACTIVITY_NEW_TASK
            }
          context.startActivity(intent)
          resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
        } else {
          Log.e("Cannot launch a browser: the Android context is null.")
          resolvePluginOnJsThread(engine, pluginError(callbackId, "Context was null"), scope)
        }
      }
      ClientPluginCall.RequestCase.CAMERA -> {
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          Log.w("Untrusted or MCP App guest script blocked from camera access.")
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: Camera access is blocked on untrusted routes"),
            scope,
          )
          return
        }
        // Routed to the host's `CameraAdapter`, as on iOS; with none installed the call is
        // rejected rather than answered with placeholder data (debuggable builds included).
        val cp = call.camera
        val cameraOpts =
          com.google.aetherux.adapter.CameraOptions(
            facing =
              when (cp.facing) {
                CameraParams.Facing.FACING_BACK -> "back"
                CameraParams.Facing.FACING_FRONT -> "front"
                else -> "default"
              },
            quality = cp.quality,
            allowEditing = cp.allowEditing,
          )
        val deliver: (String?) -> Unit = { uri ->
          resolvePluginOnJsThread(
            engine,
            if (!uri.isNullOrEmpty()) {
              ClientPluginResult.media(callbackId, uri)
            } else {
              pluginError(
                callbackId,
                "No camera adapter is available. Install a CameraAdapter via DeviceHardware.cameraAdapter.",
              )
            },
            scope,
          )
        }
        val openCamera: () -> Unit = {
          when (cp.action) {
            CameraParams.Action.CAPTURE_PHOTO ->
              com.google.aetherux.adapter.DeviceHardware.capturePhoto(cameraOpts, deliver)
            CameraParams.Action.PICK_IMAGE ->
              com.google.aetherux.adapter.DeviceHardware.pickImage(cameraOpts, deliver)
            CameraParams.Action.SCAN_QR ->
              com.google.aetherux.adapter.DeviceHardware.scanQrCode(cameraOpts, deliver)
            else ->
              resolvePluginOnJsThread(
                engine,
                pluginError(callbackId, "Unsupported camera action ${cp.action}"),
                scope,
              )
          }
        }
        // An app a developer host opened from another origin asks the user first.
        withConsent(CapabilityConsent.CAPABILITY_CAMERA, "use the camera", openCamera)
      }
      ClientPluginCall.RequestCase.LOCATION -> {
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          Log.w("Untrusted or MCP App guest script blocked from location access.")
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "SecurityError: Location access is blocked on untrusted routes",
            ),
            scope,
          )
          return
        }
        // No location adapter exists yet (iOS neither): say so instead of a fixed coordinate.
        withConsent(CapabilityConsent.CAPABILITY_LOCATION, "use your location") {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Location is not available on this platform"),
            scope,
          )
        }
      }
      ClientPluginCall.RequestCase.BIOMETRIC_AUTH -> {
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          Log.w("Untrusted or MCP App guest script blocked from biometrics access.")
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "SecurityError: Biometric authentication is blocked on untrusted routes",
            ),
            scope,
          )
          return
        }
        // No biometric prompt is wired up on Android yet. Never a simulated success: a script
        // gating something on this must see a failure.
        resolvePluginOnJsThread(
          engine,
          pluginError(callbackId, "Biometric authentication is not available on this platform"),
          scope,
        )
      }
      ClientPluginCall.RequestCase.TIMER_SET -> {
        val rawDelay = call.timerSet.delayMs
        val delayMs = if (!isTrusted) Math.max(50L, rawDelay) else rawDelay
        val job =
          scope.launch(kotlinx.coroutines.Dispatchers.Default) {
            kotlinx.coroutines.delay(delayMs)
            resolvePluginOnJsThread(engine, ClientPluginResult.timerFired(callbackId), scope)
            activeTimers.remove(callbackId)
          }
        activeTimers[callbackId] = job
      }
      ClientPluginCall.RequestCase.TIMER_CLEAR -> {
        activeTimers.remove(call.timerClear.timerId)?.cancel()
      }
      ClientPluginCall.RequestCase.HTTP_ABORT -> {
        val reqId = call.httpAbort.requestId
        if (reqId.isNotEmpty()) {
          ActiveFetchRegistry.cancel(stateStore, reqId)
        }
      }
      ClientPluginCall.RequestCase.HTTP_FETCH -> {
        val req = call.httpFetch
        val urlStr = req.url
        val resolvedUrl =
          RuntimeEnv.resolve(urlStr, viewportState?.serverBaseUrl)
            ?: throw IllegalStateException(
              "No Aether server base URL is configured for a relative fetch URL"
            )
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        val initialScheme =
          try {
            URL(resolvedUrl).protocol.lowercase()
          } catch (_: Exception) {
            resolvePluginOnJsThread(engine, pluginError(callbackId, "Invalid url parameters"), scope)
            return
          }
        val initialDenial =
          scriptFetchDenialReason(
            rawUrl = urlStr,
            resolvedUrl = resolvedUrl,
            initialScheme = initialScheme,
            viewportState = viewportState,
            stateStore = stateStore,
            isTrusted = isTrusted,
            isGuest = isGuest,
          )
        if (initialDenial != null) {
          Log.w("Script fetch blocked: $initialDenial")
          resolvePluginOnJsThread(engine, pluginError(callbackId, initialDenial), scope)
          return
        }
        if (req.secretHeadersList.isNotEmpty() && (!isTrusted || isGuest)) {
          val msg = "SecurityError: secretHeaders are only allowed on trusted routes"
          Log.w(msg)
          resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
          return
        }
        val allowLoopbackForSecrets =
          isTrusted &&
            !isGuest &&
            viewportState?.sessionOrigin == null &&
            (viewportState?.allowLoopbackHttp == true || RouteResolver.appPolicy.allowLoopbackHttp)
        val blobOwner =
          BlobOwner(
            isTrusted = isTrusted,
            isMcpGuest = isGuest,
            sessionOrigin = viewportState?.sessionOrigin,
          )
        val responseType = req.responseType.trim().lowercase(Locale.ROOT)
        if (responseType !in setOf("", "text", "blob")) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "fetch: unsupported responseType '${req.responseType}'"),
            scope,
          )
          return
        }
        val wantsBlobResponse = responseType == "blob"
        val hasRawBody = req.body.isNotEmpty()
        val hasBlobBody = req.bodyBlobId.isNotEmpty()
        val hasMultipart = req.bodyMultipartList.isNotEmpty()
        val hasSubs = req.bodyBlobSubstitutionsList.isNotEmpty()
        if ((wantsBlobResponse || hasBlobBody || hasMultipart || hasSubs) && (!isTrusted || isGuest)) {
          val msg = "SecurityError: blob fetch options are only allowed on trusted routes"
          Log.w(msg)
          resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
          return
        }
        if (hasSubs && !hasRawBody) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "fetch: bodyBlobSubstitutions requires a non-empty body template"),
            scope,
          )
          return
        }
        val bodyModeCount =
          (if (hasRawBody || hasSubs) 1 else 0) +
            (if (hasBlobBody) 1 else 0) +
            (if (hasMultipart) 1 else 0)
        if (bodyModeCount > 1) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "fetch: body, bodyBlobId, bodyMultipart, and bodyBlobSubstitutions are mutually exclusive (except body with bodyBlobSubstitutions)",
            ),
            scope,
          )
          return
        }
        val initialMethodUpper = req.method.ifEmpty { "GET" }.uppercase(Locale.ROOT)
        if ((hasBlobBody || hasMultipart || hasSubs) && initialMethodUpper in setOf("GET", "HEAD")) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "fetch: GET/HEAD requests may not include a blob body"),
            scope,
          )
          return
        }
        val secretNamespace =
          if (req.secretHeadersList.isNotEmpty()) {
            SecureStorageRegistry.namespace(context, viewportState?.sessionOrigin)
          } else {
            ""
          }
        val effectiveTimeout =
          if (req.timeoutMs > 0) req.timeoutMs.coerceAtMost(MAX_FETCH_TIMEOUT_MS)
          else DEFAULT_FETCH_TIMEOUT_MS
        val effectiveMaxBytesLong: Long =
          if (wantsBlobResponse) {
            val reqCap =
              if (req.maxBytes > 0) {
                req.maxBytes.toLong().coerceAtMost(AetherBlobRegistry.DEFAULT_MAX_STORE_BYTES)
              } else {
                AetherBlobRegistry.DEFAULT_FETCH_MAX_BYTES
              }
            reqCap.coerceAtMost(AetherBlobRegistry.remainingBytes(stateStore))
          } else {
            (if (req.maxBytes > 0) req.maxBytes.coerceAtMost(MAX_HOST_INVOKE_VALUE_BYTES)
            else MAX_HOST_INVOKE_VALUE_BYTES).toLong()
          }
        val effectiveMaxBytes = effectiveMaxBytesLong.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
        val reqId = req.requestId.ifEmpty { callbackId }
        val cacheMode = req.cacheMode.trim().lowercase()
        val active = ActiveFetch()
        val deadlineNanos = System.nanoTime() + effectiveTimeout.toLong() * 1_000_000L
        fun remainingTimeoutMs(): Int? {
          val remNanos = deadlineNanos - System.nanoTime()
          if (remNanos <= 0L) return null
          return ((remNanos + 999_999L) / 1_000_000L).toInt().coerceIn(1, effectiveTimeout)
        }
        val job =
          scope.launch(Dispatchers.IO, start = kotlinx.coroutines.CoroutineStart.LAZY) {
            val injectedSecretValues = ArrayList<String>()
            try {
              var currentUrl = resolvedUrl
              var currentMethod = req.method.ifEmpty { "GET" }.uppercase(Locale.ROOT)
              var currentBody = req.body
              var activeBlobBodyId = req.bodyBlobId
              var activeBlobBodyLen = 0L
              var activeMultipart = req.bodyMultipartList
              var multipartBoundary = ""
              var multipartTotalLen = 0L
              val multipartPartHeaders = ArrayList<ByteArray>()
              val multipartPartBlobIds = ArrayList<String?>()
              val multipartPartInline = ArrayList<ByteArray?>()
              var activePlannedSubs: AetherBlobRegistry.PlannedSubstitution? = null
              var sawHttps = initialScheme == "https"
              val currentHeaders = LinkedHashMap<String, String>()
              for ((k, v) in req.headersMap) {
                if (!isForbiddenScriptRequestHeader(k)) {
                  currentHeaders[k] = v
                }
              }
              val injectedSecretHeaders = HashMap<String, Set<String>>()
              if (req.secretHeadersList.isNotEmpty()) {
                if (req.secretHeadersList.size > SecureStorageRegistry.MAX_SECRET_HEADERS) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(
                      callbackId,
                      "fetch: secretHeaders exceeds maximum of ${SecureStorageRegistry.MAX_SECRET_HEADERS} entries",
                    ),
                    scope,
                  )
                  return@launch
                }
                val parsedInitial = URL(resolvedUrl)
                val initialHost = parsedInitial.host.orEmpty()
                val normalizedInitialHost = SecureStorageRegistry.normalizeHost(initialHost)
                val initialSchemeOk =
                  initialScheme == "https" ||
                    (initialScheme == "http" &&
                      allowLoopbackForSecrets &&
                      isStrictLoopbackHost(initialHost))
                if (!initialSchemeOk || normalizedInitialHost == null) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(
                      callbackId,
                      "SecurityError: secretHeaders require https (or allowlisted loopback http)",
                    ),
                    scope,
                  )
                  return@launch
                }
                val backend = SecureStorageRegistry.resolve(context)
                for (ref in req.secretHeadersList) {
                  if (!SecureStorageRegistry.isValidHeaderToken(ref.headerName)) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "fetch: secretHeaders headerName is not a valid HTTP header token",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  val lower = ref.headerName.lowercase()
                  if (SecureStorageRegistry.isForbiddenSecretHeader(lower)) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "SecurityError: header '${ref.headerName}' may not be set via secretHeaders",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  if (injectedSecretHeaders.containsKey(lower)) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "fetch: duplicate secretHeaders entry '${ref.headerName}'",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  if (!SecureStorageRegistry.isValidKey(ref.secretKey)) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(callbackId, "fetch: secretHeaders secretKey is invalid"),
                      scope,
                    )
                    return@launch
                  }
                  if (
                    ref.prefix.toByteArray(Charsets.UTF_8).size >
                      SecureStorageRegistry.MAX_PREFIX_BYTES ||
                      !SecureStorageRegistry.isPrintableAscii(ref.prefix)
                  ) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "fetch: secretHeaders prefix must contain only printable ASCII characters (0x20-0x7E)",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  val entry =
                    try {
                      backend.get(secretNamespace, ref.secretKey)
                    } catch (e: Exception) {
                      resolvePluginOnJsThread(
                        engine,
                        pluginError(callbackId, "Failed to read secret '${ref.secretKey}'"),
                        scope,
                      )
                      return@launch
                    }
                  if (entry == null) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "Secret '${ref.secretKey}' was not found in secure storage",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  val allowedSet = entry.allowedHosts.mapNotNull { SecureStorageRegistry.normalizeHost(it) }.toSet()
                  if (normalizedInitialHost !in allowedSet) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "SecurityError: secret '${ref.secretKey}' is not allowed for host '$initialHost'",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  if (!SecureStorageRegistry.isPrintableAscii(entry.value)) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "Secret '${ref.secretKey}' contains invalid characters",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  currentHeaders.keys.removeAll { it.trim().lowercase() == lower }
                  val combined = ref.prefix + entry.value
                  injectedSecretValues.add(combined)
                  if (ref.prefix.isNotEmpty()) injectedSecretValues.add(entry.value)
                  currentHeaders[ref.headerName] = combined
                  injectedSecretHeaders[lower] = allowedSet
                }
              }
              if (hasBlobBody) {
                if (!AetherBlobRegistry.isValidBlobId(activeBlobBodyId)) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(callbackId, "fetch: bodyBlobId is invalid"),
                    scope,
                  )
                  return@launch
                }
                val handle = AetherBlobRegistry.stat(stateStore, activeBlobBodyId, blobOwner)
                if (handle == null) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(callbackId, "fetch: blob '$activeBlobBodyId' was not found"),
                    scope,
                  )
                  return@launch
                }
                activeBlobBodyLen = handle.byteLength
                if (currentHeaders.keys.none { it.trim().equals("content-type", ignoreCase = true) }) {
                  currentHeaders["Content-Type"] = handle.mimeType
                }
              } else if (hasMultipart) {
                if (activeMultipart.size > AetherBlobRegistry.MAX_MULTIPART_PARTS) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(
                      callbackId,
                      "fetch: bodyMultipart exceeds maximum of ${AetherBlobRegistry.MAX_MULTIPART_PARTS} parts",
                    ),
                    scope,
                  )
                  return@launch
                }
                multipartBoundary = AetherBlobRegistry.generateMultipartBoundary()
                val crlf = "\r\n".toByteArray(Charsets.UTF_8)
                var total = 0L
                for (part in activeMultipart) {
                  if (!AetherBlobRegistry.isValidMultipartName(part.name)) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(callbackId, "fetch: bodyMultipart part name is invalid"),
                      scope,
                    )
                    return@launch
                  }
                  if (part.blobId.isNotEmpty() && part.value.isNotEmpty()) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "fetch: bodyMultipart part cannot specify both value and blobId",
                      ),
                      scope,
                    )
                    return@launch
                  }
                  if (part.blobId.isNotEmpty()) {
                    val h = AetherBlobRegistry.stat(stateStore, part.blobId, blobOwner)
                    if (h == null) {
                      resolvePluginOnJsThread(
                        engine,
                        pluginError(callbackId, "fetch: blob '${part.blobId}' was not found"),
                        scope,
                      )
                      return@launch
                    }
                    val fn =
                      AetherBlobRegistry.sanitizeName(part.filename.ifEmpty { h.name })
                        .ifEmpty { "blob" }
                    val hdr =
                      "--$multipartBoundary\r\nContent-Disposition: form-data; name=\"${part.name}\"; filename=\"$fn\"\r\nContent-Type: ${h.mimeType}\r\n\r\n"
                        .toByteArray(Charsets.UTF_8)
                    multipartPartHeaders.add(hdr)
                    multipartPartBlobIds.add(part.blobId)
                    multipartPartInline.add(null)
                    total += hdr.size.toLong() + h.byteLength + crlf.size.toLong()
                  } else {
                    val hdr =
                      "--$multipartBoundary\r\nContent-Disposition: form-data; name=\"${part.name}\"\r\n\r\n"
                        .toByteArray(Charsets.UTF_8)
                    val vBytes = part.value.toByteArray(Charsets.UTF_8)
                    multipartPartHeaders.add(hdr)
                    multipartPartBlobIds.add(null)
                    multipartPartInline.add(vBytes)
                    total += hdr.size.toLong() + vBytes.size.toLong() + crlf.size.toLong()
                  }
                  if (total > AetherBlobRegistry.MAX_EXPANDED_BODY_BYTES) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(
                        callbackId,
                        "fetch: multipart body exceeds maximum of ${AetherBlobRegistry.MAX_EXPANDED_BODY_BYTES} bytes",
                      ),
                      scope,
                    )
                    return@launch
                  }
                }
                val closing = "--$multipartBoundary--\r\n".toByteArray(Charsets.UTF_8)
                total += closing.size.toLong()
                if (total > AetherBlobRegistry.MAX_EXPANDED_BODY_BYTES) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(
                      callbackId,
                      "fetch: multipart body exceeds maximum of ${AetherBlobRegistry.MAX_EXPANDED_BODY_BYTES} bytes",
                    ),
                    scope,
                  )
                  return@launch
                }
                multipartTotalLen = total
                currentHeaders.keys.removeAll { it.trim().equals("content-type", ignoreCase = true) }
                currentHeaders["Content-Type"] = "multipart/form-data; boundary=$multipartBoundary"
              } else if (hasSubs) {
                try {
                  activePlannedSubs =
                    AetherBlobRegistry.planSubstitutions(
                      currentBody.toByteArray(Charsets.UTF_8),
                      req.bodyBlobSubstitutionsList,
                      stateStore,
                      blobOwner,
                    )
                } catch (e: Exception) {
                  resolvePluginOnJsThread(
                    engine,
                    pluginError(
                      callbackId,
                      SecureStorageRegistry.redactSecrets(
                        e.message ?: "fetch: invalid bodyBlobSubstitutions",
                        injectedSecretValues,
                      ),
                    ),
                    scope,
                  )
                  return@launch
                }
              }
              for (hop in 0..MAX_FETCH_REDIRECTS) {
                if (active.aborted) return@launch
                val remMs =
                  remainingTimeoutMs()
                    ?: throw java.net.SocketTimeoutException("The operation timed out.")
                val parsedCurrent = URL(currentUrl)
                if (parsedCurrent.protocol.equals("https", ignoreCase = true)) sawHttps = true
                val conn = urlConnectionFactory(parsedCurrent)
                active.conn = conn
                if (active.aborted || active.timedOut) {
                  conn.disconnect()
                  if (active.timedOut && !active.aborted) {
                    throw java.net.SocketTimeoutException("The operation timed out.")
                  }
                  return@launch
                }
                conn.requestMethod = currentMethod
                conn.instanceFollowRedirects = false
                conn.connectTimeout = remMs
                conn.readTimeout = remMs
                var hasCacheControl = false
                for ((k, v) in currentHeaders) {
                  val lowerK = k.trim().lowercase()
                  if (lowerK == "cache-control") hasCacheControl = true
                  try {
                    conn.setRequestProperty(k, v)
                  } catch (e: Exception) {
                    conn.disconnect()
                    if (!active.aborted) {
                      val errMsg =
                        if (injectedSecretHeaders.containsKey(lowerK)) {
                          "fetch: failed to set secret header"
                        } else {
                          SecureStorageRegistry.redactSecrets(
                            e.message ?: "fetch: failed to set header",
                            injectedSecretValues,
                          )
                        }
                      resolvePluginOnJsThread(engine, pluginError(callbackId, errMsg), scope)
                    }
                    return@launch
                  }
                }
                if (cacheMode == "no-store" || cacheMode == "no-cache") {
                  conn.useCaches = false
                  if (!hasCacheControl) conn.setRequestProperty("Cache-Control", cacheMode)
                }
                val hasActiveBlobBody =
                  activeBlobBodyId.isNotEmpty() ||
                    activeMultipart.isNotEmpty() ||
                    activePlannedSubs != null
                if (
                  hasActiveBlobBody &&
                    currentMethod in setOf("POST", "PUT", "PATCH", "DELETE")
                ) {
                  conn.doOutput = true
                  val exactLen =
                    when {
                      activeBlobBodyId.isNotEmpty() -> activeBlobBodyLen
                      activeMultipart.isNotEmpty() -> multipartTotalLen
                      else -> activePlannedSubs!!.totalBytes
                    }
                  if (exactLen > 0L) {
                    conn.setFixedLengthStreamingMode(exactLen)
                  }
                  conn.outputStream.use { os ->
                    when {
                      activeBlobBodyId.isNotEmpty() -> {
                        val opened =
                          AetherBlobRegistry.openInputStream(stateStore, activeBlobBodyId, blobOwner)
                            ?: throw java.io.IOException("fetch: blob '$activeBlobBodyId' was not found")
                        opened.second.use { it.copyTo(os, 16 * 1024) }
                      }
                      activeMultipart.isNotEmpty() -> {
                        val crlf = "\r\n".toByteArray(Charsets.UTF_8)
                        for (i in multipartPartHeaders.indices) {
                          os.write(multipartPartHeaders[i])
                          val bid = multipartPartBlobIds[i]
                          if (bid != null) {
                            val opened =
                              AetherBlobRegistry.openInputStream(stateStore, bid, blobOwner)
                                ?: throw java.io.IOException("fetch: blob '$bid' was not found")
                            opened.second.use { it.copyTo(os, 16 * 1024) }
                          } else {
                            os.write(multipartPartInline[i]!!)
                          }
                          os.write(crlf)
                        }
                        os.write("--$multipartBoundary--\r\n".toByteArray(Charsets.UTF_8))
                      }
                      else -> {
                        for (seg in activePlannedSubs!!.segments) {
                          when (seg) {
                            is AetherBlobRegistry.BodySegment.Literal ->
                              os.write(seg.bytes, seg.offset, seg.length)
                            is AetherBlobRegistry.BodySegment.Blob -> {
                              val opened =
                                AetherBlobRegistry.openInputStream(stateStore, seg.blobId, blobOwner)
                                  ?: throw java.io.IOException("fetch: blob '${seg.blobId}' was not found")
                              opened.second.use { input ->
                                if (seg.base64) {
                                  AetherBlobRegistry.writeBase64Stream(input, os)
                                } else {
                                  input.copyTo(os, 16 * 1024)
                                }
                              }
                            }
                          }
                        }
                      }
                    }
                  }
                } else if (
                  currentBody.isNotEmpty() &&
                    currentMethod in setOf("POST", "PUT", "PATCH", "DELETE")
                ) {
                  conn.doOutput = true
                  conn.outputStream.use { os -> os.write(currentBody.toByteArray(Charsets.UTF_8)) }
                }
                val responseCode = conn.responseCode
                if (responseCode in setOf(301, 302, 303, 307, 308) && !isGuest) {
                  val location = conn.getHeaderField("Location")
                  if (!location.isNullOrEmpty() && hop < MAX_FETCH_REDIRECTS) {
                    val parsedNext =
                      try {
                        URL(parsedCurrent, location)
                      } catch (_: Exception) {
                        null
                      }
                    if (parsedNext != null) {
                      val nextUrl = parsedNext.toString()
                      val effectiveScheme = if (sawHttps) "https" else initialScheme
                      val hopDenial =
                        scriptFetchDenialReason(
                          rawUrl = nextUrl,
                          resolvedUrl = nextUrl,
                          initialScheme = effectiveScheme,
                          viewportState = viewportState,
                          stateStore = stateStore,
                          isTrusted = isTrusted,
                          isGuest = false,
                        )
                      if (hopDenial == null) {
                        if (
                          responseCode in setOf(307, 308) &&
                            (activeBlobBodyId.isNotEmpty() ||
                              activeMultipart.isNotEmpty() ||
                              activePlannedSubs != null) &&
                            !sameHttpOrigin(parsedCurrent, parsedNext)
                        ) {
                          conn.disconnect()
                          active.conn = null
                          if (!active.aborted) {
                            resolvePluginOnJsThread(
                              engine,
                              pluginError(
                                callbackId,
                                "SecurityError: cross-origin redirect with blob body is not allowed",
                              ),
                              scope,
                            )
                          }
                          return@launch
                        }
                        conn.disconnect()
                        active.conn = null
                        if (!sameHttpOrigin(parsedCurrent, parsedNext)) {
                          currentHeaders.keys.removeAll { key ->
                            val lower = key.trim().lowercase()
                            lower in crossOriginStrippedHeaders &&
                              !injectedSecretHeaders.containsKey(lower)
                          }
                        }
                        if (injectedSecretHeaders.isNotEmpty()) {
                          val nextScheme = parsedNext.protocol.lowercase()
                          val nextHost = parsedNext.host.orEmpty()
                          val normNextHost = SecureStorageRegistry.normalizeHost(nextHost)
                          val nextSchemeOk =
                            nextScheme == "https" ||
                              (nextScheme == "http" &&
                                allowLoopbackForSecrets &&
                                isStrictLoopbackHost(nextHost))
                          val toStrip =
                            injectedSecretHeaders.entries
                              .filter { (_, allowedSet) ->
                                !nextSchemeOk || normNextHost == null || normNextHost !in allowedSet
                              }
                              .map { it.key }
                              .toSet()
                          if (toStrip.isNotEmpty()) {
                            currentHeaders.keys.removeAll { it.trim().lowercase() in toStrip }
                            toStrip.forEach { injectedSecretHeaders.remove(it) }
                          }
                        }
                        if (parsedNext.protocol.equals("https", ignoreCase = true)) sawHttps = true
                        currentUrl = nextUrl
                        if (responseCode in setOf(301, 302, 303)) {
                          if (currentMethod !in setOf("GET", "HEAD")) {
                            currentMethod = "GET"
                          }
                          currentBody = ""
                          activeBlobBodyId = ""
                          activeMultipart = emptyList()
                          activePlannedSubs = null
                          currentHeaders.keys.removeAll {
                            val l = it.trim().lowercase(Locale.ROOT)
                            l in redirectGetStrippedBodyHeaders || l == "content-length"
                          }
                        }
                        continue
                      }
                      Log.w("Script fetch redirect blocked: $hopDenial")
                    }
                  }
                }
                val responseHeaders = LinkedHashMap<String, String>()
                val rawHeaders = conn.headerFields
                if (rawHeaders != null) {
                  var headerCount = 0
                  var headerBytes = 0L
                  for ((k, values) in rawHeaders) {
                    if (k == null) continue
                    val valueList = values.orEmpty()
                    headerCount += valueList.size.coerceAtLeast(1)
                    val joined = valueList.joinToString(", ")
                    headerBytes +=
                      k.toByteArray(Charsets.UTF_8).size.toLong() +
                        joined.toByteArray(Charsets.UTF_8).size.toLong()
                    if (
                      headerCount > MAX_FETCH_RESPONSE_HEADERS ||
                        headerBytes > MAX_FETCH_RESPONSE_HEADER_BYTES.toLong()
                    ) {
                      conn.disconnect()
                      if (!active.aborted && !active.timedOut) {
                        resolvePluginOnJsThread(
                          engine,
                          pluginError(
                            callbackId,
                            "Response headers exceed maximum limit ($MAX_FETCH_RESPONSE_HEADERS headers / $MAX_FETCH_RESPONSE_HEADER_BYTES bytes)",
                          ),
                          scope,
                        )
                      } else if (active.timedOut && !active.aborted) {
                        throw java.net.SocketTimeoutException("The operation timed out.")
                      }
                      return@launch
                    }
                    val lower = k.trim().lowercase()
                    if (lower.isEmpty() || lower == "set-cookie" || lower == "set-cookie2") {
                      continue
                    }
                    responseHeaders[lower] = joined
                  }
                }
                val contentLen = conn.contentLengthLong
                if (contentLen > effectiveMaxBytes.toLong()) {
                  conn.disconnect()
                  if (!active.aborted && !active.timedOut) {
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(callbackId, "Response exceeds maxBytes ($effectiveMaxBytes bytes)"),
                      scope,
                    )
                  } else if (active.timedOut && !active.aborted) {
                    throw java.net.SocketTimeoutException("The operation timed out.")
                  }
                  return@launch
                }
                val stream =
                  try {
                    conn.inputStream
                  } catch (_: Exception) {
                    conn.errorStream
                  }
                if (wantsBlobResponse) {
                  val mime = responseHeaders["content-type"] ?: "application/octet-stream"
                  val handle =
                    try {
                      val input = stream ?: java.io.ByteArrayInputStream(ByteArray(0))
                      input.use {
                        AetherBlobRegistry.registerStream(
                          store = stateStore,
                          input = it,
                          maxBytes = effectiveMaxBytesLong,
                          mimeType = mime,
                          context = context,
                          owner = blobOwner,
                          onChunkCheck = {
                            if (active.aborted) throw kotlinx.coroutines.CancellationException()
                            if (active.timedOut || remainingTimeoutMs() == null) {
                              throw java.net.SocketTimeoutException("The operation timed out.")
                            }
                          },
                        )
                      }
                    } catch (e: BlobBudgetExceededException) {
                      conn.disconnect()
                      if (!active.aborted && !active.timedOut) {
                        resolvePluginOnJsThread(
                          engine,
                          pluginError(callbackId, e.message ?: "Response exceeds maxBytes"),
                          scope,
                        )
                      } else if (active.timedOut && !active.aborted) {
                        throw java.net.SocketTimeoutException("The operation timed out.")
                      }
                      return@launch
                    }
                  if (active.timedOut && !active.aborted) {
                    AetherBlobRegistry.release(stateStore, handle.blobId, blobOwner)
                    throw java.net.SocketTimeoutException("The operation timed out.")
                  }
                  if (active.aborted) {
                    AetherBlobRegistry.release(stateStore, handle.blobId, blobOwner)
                    return@launch
                  }
                  resolvePluginOnJsThread(
                    engine,
                    ClientPluginResult.http(
                      callbackId,
                      responseCode,
                      AetherBlobRegistry.handleToJson(handle),
                      responseHeaders,
                    ),
                    scope,
                  )
                  return@launch
                }
                val responseBytes =
                  if (stream == null) {
                    ByteArray(0)
                  } else {
                    val out = java.io.ByteArrayOutputStream()
                    val buf = ByteArray(8192)
                    var total = 0
                    stream.use { input ->
                      while (true) {
                        if (active.aborted) return@launch
                        if (active.timedOut || remainingTimeoutMs() == null) {
                          throw java.net.SocketTimeoutException("The operation timed out.")
                        }
                        val n = input.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > effectiveMaxBytes) {
                          conn.disconnect()
                          if (!active.aborted && !active.timedOut) {
                            resolvePluginOnJsThread(
                              engine,
                              pluginError(
                                callbackId,
                                "Response exceeds maxBytes ($effectiveMaxBytes bytes)",
                              ),
                              scope,
                            )
                          } else if (active.timedOut && !active.aborted) {
                            throw java.net.SocketTimeoutException("The operation timed out.")
                          }
                          return@launch
                        }
                        out.write(buf, 0, n)
                      }
                    }
                    out.toByteArray()
                  }
                if (active.timedOut && !active.aborted) {
                  throw java.net.SocketTimeoutException("The operation timed out.")
                }
                if (!active.aborted) {
                  resolvePluginOnJsThread(
                    engine,
                    ClientPluginResult.http(
                      callbackId,
                      responseCode,
                      responseBytes.toString(Charsets.UTF_8),
                      responseHeaders,
                    ),
                    scope,
                  )
                }
                return@launch
              }
            } catch (_: kotlinx.coroutines.CancellationException) {
              if (active.timedOut && !active.aborted) {
                resolvePluginOnJsThread(
                  engine,
                  pluginError(callbackId, "TimeoutError: The operation timed out."),
                  scope,
                )
              }
            } catch (e: java.net.SocketTimeoutException) {
              if (!active.aborted) {
                val msg =
                  SecureStorageRegistry.redactSecrets(
                    "TimeoutError: ${e.message ?: "Request timed out"}",
                    injectedSecretValues,
                  )
                resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
              }
            } catch (e: Exception) {
              if (!active.aborted) {
                val rawMsg =
                  if (active.timedOut) "TimeoutError: The operation timed out."
                  else e.message ?: "Network error"
                val msg = SecureStorageRegistry.redactSecrets(rawMsg, injectedSecretValues)
                resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
              }
            } finally {
              active.completed = true
              active.watchdog?.cancel()
              try {
                active.conn?.disconnect()
              } catch (_: Exception) {}
              active.conn = null
              if (reqId.isNotEmpty()) ActiveFetchRegistry.removeIfSame(stateStore, reqId, active)
            }
          }
        active.job = job
        // Suspend-only watchdog on `scope`: interrupts blocking socket I/O immediately both on
        // wall-clock timeout and on external `scope` cancellation (without needing internal APIs).
        active.watchdog =
          scope.launch(
            Dispatchers.Default,
            start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED,
          ) {
            try {
              kotlinx.coroutines.delay(effectiveTimeout.toLong())
              active.markTimedOutAndCancel()
            } catch (_: kotlinx.coroutines.CancellationException) {
              if (!active.completed && !active.timedOut) {
                active.cancel()
              }
            }
          }
        if (!active.aborted && reqId.isNotEmpty()) {
          ActiveFetchRegistry.register(stateStore, reqId, active)
        }
        if (active.aborted || !job.start()) {
          active.completed = true
          active.watchdog?.cancel()
          if (reqId.isNotEmpty()) ActiveFetchRegistry.removeIfSame(stateStore, reqId, active)
          if (active.timedOut && !active.aborted) {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "TimeoutError: The operation timed out."),
              scope,
            )
          }
        }
      }
      ClientPluginCall.RequestCase.CLIPBOARD -> {
        val clipParams = call.clipboard
        val isRead = clipParams.action == ClipboardParams.Action.READ
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        // The pasteboard is shared with other apps: an untrusted route or MCP App guest may never
        // read it, may write it only right after a user gesture ([UserActivation]), and may write
        // at most MAX_CLIPBOARD_CHARS_UNTRUSTED characters.
        val message =
          if (isTrusted && !isGuest) null
          else
            untrustedClipboardPluginDenial(
              isRead = isRead,
              hasUserActivation = hasUserActivation(viewportState),
              textLength = clipParams.text.length,
            )
        if (message != null) {
          Log.w(message)
          resolvePluginOnJsThread(engine, pluginError(callbackId, message), scope)
          return
        }
        if (isRead) {
          // An app a developer host opened from another origin asks the user first.
          withConsent(CapabilityConsent.CAPABILITY_CLIPBOARD_READ, "read the clipboard") {
            routeCommand(
              ClientCommand(
                type = CommandType.COMMAND_TYPE_CLIPBOARD,
                _clipboardParams = clipParams,
              )
            )
            val clipboard =
              context?.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            val clipText = clipboard?.primaryClip?.getItemAt(0)?.text?.toString() ?: ""
            resolvePluginOnJsThread(
              engine,
              ClientPluginResult.clipboardText(callbackId, clipText),
              scope,
            )
          }
        } else {
          routeCommand(
            ClientCommand(type = CommandType.COMMAND_TYPE_CLIPBOARD, _clipboardParams = clipParams)
          )
          resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
        }
      }
      ClientPluginCall.RequestCase.DIALOG -> {
        val rawDialog = call.dialog
        val resolvedTitle =
          if (rawDialog.title.isEmpty() && rawDialog.targetNodeId.isEmpty()) {
            "Alert"
          } else {
            rawDialog.title
          }
        val resolvedType =
          if (!rawDialog.hasDialogType()) {
            if (rawDialog.targetNodeId.isNotEmpty()) {
              DialogParams.DialogType.CUSTOM
            } else {
              DialogParams.DialogType.ALERT
            }
          } else {
            rawDialog.dialogType
          }
        val dialogParams = rawDialog.withOverrides(title = resolvedTitle, dialogType = resolvedType)
        routeCommand(
          ClientCommand(type = CommandType.COMMAND_TYPE_DIALOG, _dialogParams = dialogParams)
        )
        resolvePluginOnJsThread(engine, pluginAck(callbackId, downgraded = !isTrusted), scope)
      }
      ClientPluginCall.RequestCase.HAPTIC -> {
        routeCommand(
          ClientCommand(type = CommandType.COMMAND_TYPE_HAPTIC, _hapticParams = call.haptic)
        )
        resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
      }
      ClientPluginCall.RequestCase.SET_LOCALE -> {
        val currentRoute = viewportState?.currentRoute?.takeIf { it.isNotEmpty() }
        routeCommand(
          ClientCommand(
            type = CommandType.COMMAND_TYPE_SET_LOCALE,
            _setLocaleParams = call.setLocale,
          ),
          currentRoute,
        )
        try {
          engine.refreshViewport()
        } catch (_: Exception) {}
        resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
      }
      ClientPluginCall.RequestCase.SSE_SUBSCRIBE -> {
        val req = call.sseSubscribe
        val subId = req.subscriptionId.ifEmpty { callbackId }
        val channels = req.channelsList.map { it.trim() }.filter { it.isNotEmpty() }
        val explicitEndpoint = req.endpoint.trim()
        if (subId.isEmpty() || (channels.isEmpty() && explicitEndpoint.isEmpty())) return
        val rawEndpoint = explicitEndpoint.ifEmpty { "/_aether/api/v1/subscribe" }
        val resolvedUrl =
          RuntimeEnv.resolve(rawEndpoint, viewportState?.serverBaseUrl)
            ?: run {
              resolvePluginOnJsThread(
                engine,
                pluginError(
                  callbackId,
                  "No Aether server base URL is configured for a relative SSE endpoint",
                ),
                scope,
              )
              return
            }
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        if (isGuest) {
          Log.w("Script blocked from an SSE subscription inside an MCP App guest.")
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "SecurityError: SSE subscription to '$resolvedUrl' is blocked for MCP App guests",
            ),
            scope,
          )
          return
        }
        val parsed =
          try {
            URL(resolvedUrl)
          } catch (_: Exception) {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "Invalid SSE endpoint URL"),
              scope,
            )
            return
          }
        val initialScheme = parsed.protocol.lowercase()
        val denial =
          scriptFetchDenialReason(
            rawUrl = rawEndpoint,
            resolvedUrl = resolvedUrl,
            initialScheme = initialScheme,
            viewportState = viewportState,
            stateStore = stateStore,
            isTrusted = isTrusted,
            isGuest = false,
          )
        if (denial != null) {
          Log.w("Script SSE subscription blocked: $denial")
          resolvePluginOnJsThread(engine, pluginError(callbackId, denial), scope)
          return
        }
        val portSuffix = if (parsed.port >= 0) ":${parsed.port}" else ""
        val baseUrl = "${parsed.protocol}://${parsed.host}$portSuffix"
        val pathPart = parsed.path.ifEmpty { "/" }
        val subscribePath =
          if (!parsed.query.isNullOrEmpty()) "$pathPart?${parsed.query}" else pathPart
        val isVerbatim = channels.isEmpty() && explicitEndpoint.isNotEmpty()
        val clientRef = java.util.concurrent.atomic.AtomicReference<SseClient?>()
        val client =
          SseClient(
            baseUrl = baseUrl,
            stateStore = stateStore,
            isTrusted = { viewportState?.isTrusted ?: false },
            onEvent = { ev, data ->
              if (callbackId.isNotEmpty()) {
                resolvePluginOnJsThread(
                  engine,
                  ClientPluginResult.http(callbackId, 200, sseEventEnvelopeJson(ev, data)),
                  scope,
                )
              }
            },
            subscribePath = subscribePath,
            onError = { err ->
              if (callbackId.isNotEmpty()) {
                resolvePluginOnJsThread(
                  engine,
                  ClientPluginResult.http(callbackId, 200, sseErrorEnvelopeJson(err)),
                  scope,
                )
              }
            },
            verbatimEndpoint = isVerbatim,
            autoReconnect = !req.noReconnect,
            onClose = {
              clientRef.get()?.let { SseSubscriptionRegistry.removeIfSame(stateStore, subId, it) }
              if (callbackId.isNotEmpty()) {
                resolvePluginOnJsThread(
                  engine,
                  ClientPluginResult.http(callbackId, 200, "{\"kind\":\"closed\"}"),
                  scope,
                )
              }
            },
            redirectDenialReason = { _, nextUrl, sawHttps ->
              scriptFetchDenialReason(
                rawUrl = nextUrl,
                resolvedUrl = nextUrl,
                initialScheme = if (sawHttps) "https" else initialScheme,
                viewportState = viewportState,
                stateStore = stateStore,
                isTrusted = isTrusted,
                isGuest = false,
              )
            },
          )
        clientRef.set(client)
        SseSubscriptionRegistry.register(stateStore, subId, client)
        if (channels.isEmpty()) {
          client.connect(null)
        } else {
          client.subscribe(channels)
        }
      }
      ClientPluginCall.RequestCase.SSE_UNSUBSCRIBE -> {
        val subId = call.sseUnsubscribe.subscriptionId
        if (subId.isNotEmpty()) {
          SseSubscriptionRegistry.remove(stateStore, subId)
        }
      }
      ClientPluginCall.RequestCase.SECURE_STORAGE_SET -> {
        val req = call.secureStorageSet
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "SecurityError: Aether.secureStorage is only available on trusted routes",
            ),
            scope,
          )
          return
        }
        val key = req.key
        val value = req.value
        val rawHosts = req.allowedHostsList
        if (!SecureStorageRegistry.isValidKey(key)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.secureStorage.set: key must match ^[A-Za-z0-9._-]{1,64}\$"),
            scope,
          )
          return
        }
        val valueBytes = value.toByteArray(Charsets.UTF_8).size
        if (valueBytes == 0 || valueBytes > SecureStorageRegistry.MAX_VALUE_BYTES) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "Aether.secureStorage.set: value must be 1 to ${SecureStorageRegistry.MAX_VALUE_BYTES} bytes",
            ),
            scope,
          )
          return
        }
        if (!SecureStorageRegistry.isPrintableAscii(value)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "Aether.secureStorage.set: value must contain only printable ASCII characters (0x20-0x7E)",
            ),
            scope,
          )
          return
        }
        if (rawHosts.isEmpty() || rawHosts.size > SecureStorageRegistry.MAX_ALLOWED_HOSTS) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "Aether.secureStorage.set: allowedHosts must contain 1 to ${SecureStorageRegistry.MAX_ALLOWED_HOSTS} exact hostnames",
            ),
            scope,
          )
          return
        }
        val hosts = LinkedHashSet<String>(rawHosts.size)
        for (h in rawHosts) {
          val norm = SecureStorageRegistry.normalizeHost(h)
          if (norm == null) {
            resolvePluginOnJsThread(
              engine,
              pluginError(
                callbackId,
                "Aether.secureStorage.set: allowedHosts entry must be an exact hostname without wildcards, schemes, paths, or ports",
              ),
              scope,
            )
            return
          }
          hosts.add(norm)
        }
        val ns = SecureStorageRegistry.namespace(context, viewportState?.sessionOrigin)
        val entry = SecureStorageEntry(value = value, allowedHosts = hosts.toList())
        scope.launch(Dispatchers.IO) {
          try {
            SecureStorageRegistry.resolve(context).set(ns, key, entry)
            resolvePluginOnJsThread(engine, ClientPluginResult.http(callbackId, 200, ""), scope)
          } catch (_: Exception) {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "Aether.secureStorage.set failed for key '$key'"),
              scope,
            )
          }
        }
      }
      ClientPluginCall.RequestCase.SECURE_STORAGE_HAS -> {
        val key = call.secureStorageHas.key
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "SecurityError: Aether.secureStorage is only available on trusted routes",
            ),
            scope,
          )
          return
        }
        if (!SecureStorageRegistry.isValidKey(key)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.secureStorage.has: key must match ^[A-Za-z0-9._-]{1,64}\$"),
            scope,
          )
          return
        }
        val ns = SecureStorageRegistry.namespace(context, viewportState?.sessionOrigin)
        scope.launch(Dispatchers.IO) {
          try {
            val present = SecureStorageRegistry.resolve(context).has(ns, key)
            resolvePluginOnJsThread(
              engine,
              ClientPluginResult.http(callbackId, 200, if (present) "true" else "false"),
              scope,
            )
          } catch (_: Exception) {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "Aether.secureStorage.has failed for key '$key'"),
              scope,
            )
          }
        }
      }
      ClientPluginCall.RequestCase.SECURE_STORAGE_REMOVE -> {
        val key = call.secureStorageRemove.key
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "SecurityError: Aether.secureStorage is only available on trusted routes",
            ),
            scope,
          )
          return
        }
        if (!SecureStorageRegistry.isValidKey(key)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.secureStorage.remove: key must match ^[A-Za-z0-9._-]{1,64}\$"),
            scope,
          )
          return
        }
        val ns = SecureStorageRegistry.namespace(context, viewportState?.sessionOrigin)
        scope.launch(Dispatchers.IO) {
          try {
            SecureStorageRegistry.resolve(context).remove(ns, key)
            resolvePluginOnJsThread(engine, ClientPluginResult.http(callbackId, 200, ""), scope)
          } catch (_: Exception) {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "Aether.secureStorage.remove failed for key '$key'"),
              scope,
            )
          }
        }
      }
      ClientPluginCall.RequestCase.BLOB_STAT -> {
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        if (!isTrusted || isGuest) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: Aether.blobs is only available on trusted routes"),
            scope,
          )
          return
        }
        val blobId = call.blobStat.blobId
        if (!AetherBlobRegistry.isValidBlobId(blobId)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.blobs.stat: blobId is invalid"),
            scope,
          )
          return
        }
        val owner = BlobOwner(true, false, viewportState?.sessionOrigin)
        val handle = AetherBlobRegistry.stat(stateStore, blobId, owner)
        val body = if (handle != null) AetherBlobRegistry.handleToJson(handle) else "null"
        resolvePluginOnJsThread(engine, ClientPluginResult.http(callbackId, 200, body), scope)
      }
      ClientPluginCall.RequestCase.BLOB_RELEASE -> {
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        if (!isTrusted || isGuest) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: Aether.blobs is only available on trusted routes"),
            scope,
          )
          return
        }
        val blobId = call.blobRelease.blobId
        if (!AetherBlobRegistry.isValidBlobId(blobId)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.blobs.release: blobId is invalid"),
            scope,
          )
          return
        }
        val owner = BlobOwner(true, false, viewportState?.sessionOrigin)
        AetherBlobRegistry.release(stateStore, blobId, owner)
        resolvePluginOnJsThread(engine, ClientPluginResult.http(callbackId, 200, ""), scope)
      }
      ClientPluginCall.RequestCase.BLOB_URL -> {
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        if (!isTrusted || isGuest) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: Aether.blobs is only available on trusted routes"),
            scope,
          )
          return
        }
        val blobId = call.blobUrl.blobId
        if (!AetherBlobRegistry.isValidBlobId(blobId)) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.blobs.url: blobId is invalid"),
            scope,
          )
          return
        }
        val owner = BlobOwner(true, false, viewportState?.sessionOrigin)
        val handle = AetherBlobRegistry.stat(stateStore, blobId, owner)
        val body = if (handle != null) "${AetherBlobRegistry.URL_PREFIX}${handle.blobId}" else ""
        resolvePluginOnJsThread(engine, ClientPluginResult.http(callbackId, 200, body), scope)
      }
      ClientPluginCall.RequestCase.HOST_INVOKE -> {
        val req = call.hostInvoke
        val functionId = req.functionId
        val argsJson = req.argsJson
        if (McpAppGuestRegistry.isGuest(stateStore)) {
          val msg = "SecurityError: Aether.host is blocked inside MCP App guests"
          Log.w(msg)
          resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
          return
        }
        if (viewportState?.sessionOrigin != null) {
          val msg = "SecurityError: Host functions are not callable from a session"
          Log.w(msg)
          resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
          return
        }
        if (functionId.isEmpty()) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.host: functionId must not be empty"),
            scope,
          )
          return
        }
        if (functionId.toByteArray(Charsets.UTF_8).size > MAX_HOST_FUNCTION_ID_BYTES) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "Aether.host: functionId exceeds maximum length of $MAX_HOST_FUNCTION_ID_BYTES bytes",
            ),
            scope,
          )
          return
        }
        if (!isTrusted && functionId.startsWith("aether.")) {
          val msg =
            "SecurityError: reserved host function '$functionId' is blocked on untrusted routes"
          Log.w(msg)
          resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
          return
        }
        if (argsJson.toByteArray(Charsets.UTF_8).size > MAX_HOST_INVOKE_VALUE_BYTES) {
          resolvePluginOnJsThread(
            engine,
            pluginError(
              callbackId,
              "Aether.host: args exceed maximum size of $MAX_HOST_INVOKE_VALUE_BYTES bytes",
            ),
            scope,
          )
          return
        }
        val args = parseHostInvokeArgs(argsJson)
        if (args == null) {
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "Aether.host: args must be a JSON object"),
            scope,
          )
          return
        }
        val hostCall =
          HostFunctionCall(
            functionId = functionId,
            instanceId = "",
            args = args,
            payload = ByteArray(0),
            payloadType = "",
            event = ByteArray(0),
            stateStore = stateStore,
            rawArgsJson = argsJson,
          )
        HostFunctionRegistry.invokeAsync(hostCall, isTrusted) { outcome ->
          when (outcome) {
            AsyncHostInvokeOutcome.Unregistered ->
              resolvePluginOnJsThread(
                engine,
                ClientPluginResult.hostInvoke(callbackId, "", handled = false),
                scope,
              )
            AsyncHostInvokeOutcome.Denied ->
              resolvePluginOnJsThread(
                engine,
                pluginError(
                  callbackId,
                  "SecurityError: Host function '$functionId' is not callable from an untrusted route",
                ),
                scope,
              )
            is AsyncHostInvokeOutcome.Completed -> {
              val json = outcome.reply?.resultJson ?: ""
              if (json.toByteArray(Charsets.UTF_8).size > MAX_HOST_INVOKE_VALUE_BYTES) {
                resolvePluginOnJsThread(
                  engine,
                  pluginError(
                    callbackId,
                    "Aether.host: result exceeds maximum size of $MAX_HOST_INVOKE_VALUE_BYTES bytes",
                  ),
                  scope,
                )
                return@invokeAsync
              }
              val delta = outcome.reply?.stateDelta
              if (delta != null && delta.isNotEmpty()) {
                if (!applyHostStateDeltaSafely(stateStore, delta, scope, onStateChanged)) {
                  return@invokeAsync
                }
              }
              resolvePluginOnJsThread(
                engine,
                ClientPluginResult.hostInvoke(callbackId, json, handled = true),
                scope,
              )
            }
            is AsyncHostInvokeOutcome.Failed -> {
              val msg =
                outcome.error.message?.takeIf { it.isNotEmpty() }
                  ?: "Host function '$functionId' failed"
              resolvePluginOnJsThread(engine, pluginError(callbackId, msg), scope)
            }
          }
        }
      }
      ClientPluginCall.RequestCase.SHARE -> {
        // Untrusted or MCP App guest: only for a user gesture, which the SHARE command consumes.
        if (
          (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) &&
            !hasUserActivation(viewportState)
        ) {
          val message = "SecurityError: Share on an untrusted route needs a user gesture"
          Log.w(message)
          resolvePluginOnJsThread(engine, pluginError(callbackId, message), scope)
          return
        }
        if (call.share.blobId.isNotEmpty() && (!isTrusted || McpAppGuestRegistry.isGuest(stateStore))) {
          val message = "SecurityError: sharing blobs is only available on trusted routes"
          Log.w(message)
          resolvePluginOnJsThread(engine, pluginError(callbackId, message), scope)
          return
        }
        val shareParams =
          if (call.share.dialogTitle.isEmpty()) {
            call.share.copy(dialogTitle = "Share")
          } else {
            call.share
          }
        routeCommand(
          ClientCommand(type = CommandType.COMMAND_TYPE_SHARE, _shareParams = shareParams)
        )
        resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
      }
      ClientPluginCall.RequestCase.FOCUS -> {
        if (call.focus.targetNodeId.isEmpty()) {
          resolvePluginOnJsThread(engine, pluginError(callbackId, "targetId empty"), scope)
        } else {
          routeCommand(
            ClientCommand(type = CommandType.COMMAND_TYPE_FOCUS_NODE, _focusNodeParams = call.focus)
          )
          resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
        }
      }
      ClientPluginCall.RequestCase.FILE_PICKER -> {
        if (!isTrusted || McpAppGuestRegistry.isGuest(stateStore)) {
          Log.w("Untrusted or MCP App guest script blocked from file picker access.")
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: File picker is blocked on untrusted routes"),
            scope,
          )
          return
        }
        val pickerOptions =
          com.google.aetherux.adapter.FilePickerOptions(
            mimeTypes = call.filePicker.mimeTypesList,
            multiple = call.filePicker.multiple,
          )
        com.google.aetherux.adapter.DeviceHardware.showFilePicker(pickerOptions) { files ->
          if (files == null) {
            stateStore.setState("sys.device.file_picker", "unavailable")
            onStateChanged?.invoke()
            resolvePluginOnJsThread(
              engine,
              pluginError(
                callbackId,
                "No file picker is available. Install a FilePickerAdapter via DeviceHardware.filePickerAdapter.",
              ),
              scope,
            )
          } else {
            stateStore.setState(
              "sys.device.file_picker",
              if (files.isEmpty()) "cancelled" else "picked",
            )
            files.firstOrNull()?.let {
              stateStore.setState("sys.device.file_picker.uri", it.uri)
              stateStore.setState("sys.device.file_picker.name", it.name)
            }
            onStateChanged?.invoke()
            val wantsHandles = call.filePicker.returnHandles
            if (wantsHandles) {
              if (files.isEmpty()) {
                resolvePluginOnJsThread(engine, ClientPluginResult.http(callbackId, 200, "[]"), scope)
              } else {
                val owner = BlobOwner(true, false, viewportState?.sessionOrigin)
                scope.launch(Dispatchers.IO) {
                  val created = ArrayList<BlobHandle>(files.size)
                  try {
                    for (f in files) {
                      val uri = android.net.Uri.parse(f.uri)
                      val inputStream: java.io.InputStream =
                        when (uri.scheme?.lowercase(Locale.ROOT)) {
                          "content" ->
                            context?.contentResolver?.openInputStream(uri)
                              ?: throw java.io.IOException("Unable to open picked file")
                          "file" -> {
                            val path = uri.path ?: throw java.io.IOException("Invalid file URI")
                            java.io.FileInputStream(java.io.File(path))
                          }
                          else -> throw java.io.IOException("Unsupported picked file URI scheme")
                        }
                      val mime =
                        (if (uri.scheme.equals("content", ignoreCase = true)) {
                          context?.contentResolver?.getType(uri)
                        } else null)
                          ?: AetherBlobRegistry.guessMimeFromName(f.name)
                      val rem = AetherBlobRegistry.remainingBytes(stateStore)
                      val h =
                        inputStream.use { input ->
                          AetherBlobRegistry.registerStream(
                            store = stateStore,
                            input = input,
                            maxBytes = rem,
                            mimeType = mime,
                            name = f.name,
                            context = context,
                            owner = owner,
                            limitLabel = "session budget",
                          )
                        }
                      created.add(h)
                    }
                    resolvePluginOnJsThread(
                      engine,
                      ClientPluginResult.http(
                        callbackId,
                        200,
                        AetherBlobRegistry.handlesToJson(created),
                      ),
                      scope,
                    )
                  } catch (e: Exception) {
                    for (h in created) AetherBlobRegistry.release(stateStore, h.blobId, owner)
                    resolvePluginOnJsThread(
                      engine,
                      pluginError(callbackId, e.message ?: "Failed to read picked file"),
                      scope,
                    )
                  }
                }
              }
            } else {
              val pickedFiles = files.map { ClientPickedFile(uri = it.uri, name = it.name) }
              resolvePluginOnJsThread(
                engine,
                ClientPluginResult.files(callbackId, pickedFiles),
                scope,
              )
            }
          }
        }
      }
      ClientPluginCall.RequestCase.NODE_METHOD -> {
        // `Aether.ref(id).blur()` / `.scrollIntoView()` / `.click()`, as on iOS and web.
        val req = call.nodeMethod
        val targetId = req.targetNodeId
        if (targetId.isEmpty()) {
          resolvePluginOnJsThread(engine, pluginError(callbackId, "targetId empty"), scope)
          return
        }
        when (req.method) {
          NodeMethodRequest.Method.NODE_METHOD_BLUR ->
            routeCommand(
              ClientCommand(
                type = CommandType.COMMAND_TYPE_BLUR_NODE,
                _blurNodeParams = ClientBlurNodeParams(targetId),
              )
            )
          NodeMethodRequest.Method.NODE_METHOD_SCROLL_INTO_VIEW ->
            routeCommand(
              ClientCommand(
                type = CommandType.COMMAND_TYPE_SCROLL_INTO_VIEW,
                _scrollIntoViewParams = req.scrollIntoView.copy(targetNodeId = targetId),
              )
            )
          NodeMethodRequest.Method.NODE_METHOD_CLICK -> {
            // Runs the node's tap action, as `element.click()` runs its click handler. It is not a
            // user gesture (`userInitiated = false`), so it grants no [UserActivation]: a script
            // cannot click its way to the clipboard or share sheet.
            val vs = viewportState
            val vp = vs?.getRawHandleOrZero() ?: 0L
            val action =
              if (vs == null || vp == 0L) null
              else
                upbFindById(vp, targetId)
                  .findProtoAction(vp, "onTap", "onPress", "onClick", viewportState = vs)
            if (action != null) {
              handleProtoAction(
                action = action,
                stateStore = stateStore,
                scope = scope,
                context = context,
                onStateChanged = onStateChanged,
                engine = engine,
                viewportState = vs,
                actionKey = "$targetId:onTap",
                userInitiated = false,
              )
            }
          }
          else -> {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, "Unsupported node method ${req.method}"),
              scope,
            )
            return
          }
        }
        resolvePluginOnJsThread(engine, pluginAck(callbackId), scope)
      }
      ClientPluginCall.RequestCase.REQUEST_NOT_SET -> {
        resolvePluginOnJsThread(
          engine,
          pluginError(callbackId, "Unsupported plugin call ${call.requestCase}"),
          scope,
        )
      }
    }
  } catch (e: Exception) {
    resolvePluginOnJsThread(engine, pluginError(callbackId, e.message ?: "Plugin error"), scope)
  } finally {
    dispatchOpen.set(false)
  }
}

/**
 * The error an untrusted route's `clipboard` plugin call receives, or null when it may proceed:
 * reading is never allowed, writing needs a user gesture and at most
 * [SecurityConstants.MAX_CLIPBOARD_CHARS_UNTRUSTED] UTF-16 code units of text. An over-long write
 * is refused whole with the CLIPBOARD command's message, never truncated (STATE_SEMANTICS.md §6).
 */
internal fun untrustedClipboardPluginDenial(
  isRead: Boolean,
  hasUserActivation: Boolean,
  textLength: Int,
): String? =
  when {
    isRead -> "SecurityError: Clipboard read is blocked on untrusted routes"
    !hasUserActivation ->
      "SecurityError: Clipboard write on an untrusted route needs a user gesture"
    textLength > SecurityConstants.MAX_CLIPBOARD_CHARS_UNTRUSTED ->
      CLIPBOARD_TOO_LONG_UNTRUSTED_MESSAGE
    else -> null
  }

private const val MAX_HOST_FUNCTION_ID_BYTES = 256
private const val MAX_HOST_INVOKE_VALUE_BYTES = 256 * 1024

private fun parseHostInvokeArgs(argsJson: String): Map<String, String>? {
  if (argsJson.isEmpty()) return emptyMap()
  val obj = Json.parseObject(argsJson) ?: return null
  val out = LinkedHashMap<String, String>(obj.size)
  for ((k, v) in obj) {
    out[k] = Json.displayString(v) ?: "null"
  }
  return out
}

private fun pluginError(callbackId: String, message: String): ClientPluginResult =
  ClientPluginResult.error(callbackId, message)

private fun pluginAck(callbackId: String, downgraded: Boolean = false): ClientPluginResult =
  ClientPluginResult.ack(
    callbackId,
    if (downgraded) {
      PluginAck.Status.PLUGIN_ACK_STATUS_DOWNGRADED
    } else {
      PluginAck.Status.PLUGIN_ACK_STATUS_SUCCESS
    },
  )

private const val MAX_PLUGIN_CHAIN_DEPTH = 16
private const val DEFAULT_FETCH_TIMEOUT_MS = 30_000
private const val MAX_FETCH_TIMEOUT_MS = 300_000
private const val MAX_FETCH_REDIRECTS = 10
private const val MAX_FETCH_RESPONSE_HEADERS = 128
private const val MAX_FETCH_RESPONSE_HEADER_BYTES = 32 * 1024

private val crossOriginStrippedHeaders =
  setOf("authorization", "proxy-authorization", "cookie", "x-api-key", "x-goog-api-key")

private val redirectGetStrippedBodyHeaders =
  setOf("content-type", "content-encoding", "content-language", "content-location")

internal fun sameHttpOrigin(a: URL, b: URL): Boolean {
  val portA = if (a.port > 0) a.port else a.defaultPort
  val portB = if (b.port > 0) b.port else b.defaultPort
  return a.protocol.equals(b.protocol, ignoreCase = true) &&
    a.host.equals(b.host, ignoreCase = true) &&
    portA == portB
}

internal fun isStrictLoopbackHost(host: String): Boolean {
  val trimmed = host.trim().lowercase()
  return trimmed == "127.0.0.1" || trimmed == "localhost" || trimmed == "::1" || trimmed == "[::1]"
}

internal fun scriptFetchDenialReason(
  rawUrl: String,
  resolvedUrl: String,
  initialScheme: String,
  viewportState: AetherHostState?,
  stateStore: StateStore,
  isTrusted: Boolean,
  isGuest: Boolean,
): String? {
  val parsed =
    try {
      URL(resolvedUrl)
    } catch (_: Exception) {
      return "SecurityError: Only http(s) URLs may be fetched"
    }
  val scheme = parsed.protocol.lowercase()
  if (scheme != "http" && scheme != "https") {
    return "SecurityError: Only http(s) URLs may be fetched"
  }
  if (initialScheme == "https" && scheme != "https") {
    return "SecurityError: Redirect from https to http is not allowed"
  }
  if (scheme != "https") {
    val allowLoopback =
      isTrusted &&
        !isGuest &&
        viewportState?.sessionOrigin == null &&
        (viewportState?.allowLoopbackHttp == true || RouteResolver.appPolicy.allowLoopbackHttp) &&
        isStrictLoopbackHost(parsed.host.orEmpty())
    if (!RuntimeEnv.debuggable && !allowLoopback) {
      return "SecurityError: $INSECURE_URL_MESSAGE"
    }
  }
  if (!McpAppGuestRegistry.isOutboundRpcAllowed(rawUrl, resolvedUrl, viewportState, stateStore)) {
    return if (isGuest) {
      "SecurityError: Network request to '$resolvedUrl' is blocked by MCP App connectDomains"
    } else {
      "SecurityError: Network request to '$resolvedUrl' is blocked by RPC allowlist"
    }
  }
  return null
}

internal class ActiveFetch {
  @Volatile var aborted: Boolean = false
  @Volatile var timedOut: Boolean = false
  @Volatile var completed: Boolean = false
  @Volatile var job: kotlinx.coroutines.Job? = null
  @Volatile var watchdog: kotlinx.coroutines.Job? = null
  @Volatile var conn: java.net.HttpURLConnection? = null

  private fun disconnectAndCancel() {
    try {
      conn?.disconnect()
    } catch (_: Exception) {}
    job?.cancel()
  }

  fun cancel() {
    aborted = true
    watchdog?.cancel()
    disconnectAndCancel()
  }

  fun markTimedOutAndCancel() {
    if (aborted || completed) return
    timedOut = true
    disconnectAndCancel()
  }
}

/** Tracks in-flight script `http.fetch` requests keyed by owning [StateStore]. */
internal object ActiveFetchRegistry {
  private val lock = Any()
  private val byStore =
    java.util.IdentityHashMap<StateStore, MutableMap<String, ActiveFetch>>()

  fun register(store: StateStore, requestId: String, fetch: ActiveFetch) {
    val previous =
      synchronized(lock) {
        val map = byStore.getOrPut(store) { LinkedHashMap() }
        map.put(requestId, fetch)
      }
    previous?.cancel()
  }

  fun removeIfSame(store: StateStore, requestId: String, fetch: ActiveFetch) {
    synchronized(lock) {
      val map = byStore[store] ?: return
      if (map[requestId] === fetch) {
        map.remove(requestId)
        if (map.isEmpty()) byStore.remove(store)
      }
    }
  }

  fun cancel(store: StateStore, requestId: String): Boolean {
    val removed =
      synchronized(lock) {
        val map = byStore[store] ?: return false
        val fetch = map.remove(requestId)
        if (map.isEmpty()) byStore.remove(store)
        fetch
      }
    removed?.cancel()
    return removed != null
  }

  fun cancelAll(store: StateStore) {
    val all =
      synchronized(lock) {
        val map = byStore.remove(store) ?: return
        ArrayList(map.values)
      }
    for (fetch in all) fetch.cancel()
  }

  fun activeCount(store: StateStore): Int = synchronized(lock) { byStore[store]?.size ?: 0 }
}

internal fun applyHostStateDeltaSafely(
  stateStore: StateStore,
  delta: ByteArray,
  scope: kotlinx.coroutines.CoroutineScope,
  onStateChanged: (() -> Unit)?,
): Boolean {
  try {
    stateStore.applyStateDelta(delta)
  } catch (e: IllegalStateException) {
    Log.w("Ignoring host function StateDelta for closed StateStore: ${e.message}")
    return false
  }
  if (onStateChanged != null) {
    scope.launch { onStateChanged.invoke() }
  }
  return true
}

private fun dispatchPluginResolutionOnJsThread(
  engine: AotEngine,
  result: ClientPluginResult,
  scope: kotlinx.coroutines.CoroutineScope,
  onChainedCalls: ((List<ClientPluginCall>) -> Unit)? = null,
) {
  if (result.callbackId.isEmpty()) return
  scope.launch(jsDispatcher) {
    try {
      val response = engine.resolvePluginResultAndFlush(result)
      McpAppGuestRegistry.notifyByEngine(engine)
      if (response.pluginCallsList.isNotEmpty()) {
        onChainedCalls?.invoke(response.pluginCallsList)
      }
    } catch (e: Exception) {
      Log.e("Failed to resolve a native plugin callback", e)
    }
  }
}

/** Tracks script-owned `Aether.subscribe()` [SseClient] instances keyed by owning [StateStore]. */
internal object SseSubscriptionRegistry {
  private val lock = Any()
  private val byStore =
    java.util.IdentityHashMap<StateStore, MutableMap<String, SseClient>>()

  fun register(store: StateStore, subscriptionId: String, client: SseClient) {
    val previous =
      synchronized(lock) {
        val map = byStore.getOrPut(store) { LinkedHashMap() }
        map.put(subscriptionId, client)
      }
    previous?.close()
  }

  fun remove(store: StateStore, subscriptionId: String): Boolean {
    val removed =
      synchronized(lock) {
        val map = byStore[store] ?: return false
        val client = map.remove(subscriptionId)
        if (map.isEmpty()) byStore.remove(store)
        client
      }
    removed?.close()
    return removed != null
  }

  fun removeIfSame(store: StateStore, subscriptionId: String, client: SseClient): Boolean {
    val removed =
      synchronized(lock) {
        val map = byStore[store] ?: return false
        if (map[subscriptionId] !== client) return false
        map.remove(subscriptionId)
        if (map.isEmpty()) byStore.remove(store)
        true
      }
    if (removed) client.close()
    return removed
  }

  fun closeAll(store: StateStore) {
    val clients = synchronized(lock) { byStore.remove(store)?.values?.toList().orEmpty() }
    for (client in clients) {
      client.close()
    }
  }

  fun activeCount(store: StateStore): Int = synchronized(lock) { byStore[store]?.size ?: 0 }
}

private fun sseEscapeJson(value: String): String {
  val sb = StringBuilder(value.length + 8)
  sb.append('"')
  for (ch in value) {
    when (ch) {
      '"' -> sb.append("\\\"")
      '\\' -> sb.append("\\\\")
      '\b' -> sb.append("\\b")
      '\u000C' -> sb.append("\\f")
      '\n' -> sb.append("\\n")
      '\r' -> sb.append("\\r")
      '\t' -> sb.append("\\t")
      else -> {
        if (ch.code < 0x20) {
          sb.append("\\u%04x".format(ch.code))
        } else {
          sb.append(ch)
        }
      }
    }
  }
  sb.append('"')
  return sb.toString()
}

private fun sseEventEnvelopeJson(event: String, data: String): String =
  "{\"kind\":\"event\",\"event\":${sseEscapeJson(event)},\"data\":${sseEscapeJson(data)}}"

private fun sseErrorEnvelopeJson(error: String): String =
  "{\"kind\":\"error\",\"error\":${sseEscapeJson(error)}}"

internal data class RouterLocationEntry(
  val pathname: String,
  val search: String,
  val hash: String,
  val stateJson: String,
  val hasTitle: Boolean,
  val title: String,
  val allowTitle: Boolean = false,
)

/**
 * Per-route in-memory same-route `Aether.router` location stack and pop listeners, keyed by owning
 * [StateStore]. Cleared on route swap and `StateStore.close()`.
 */
internal object RouterLocationRegistry {
  private const val MAX_STACK_DEPTH = 200
  private const val MAX_SUBSCRIBERS = 64
  private const val MAX_PATHNAME_BYTES = 16 * 1024
  private const val MAX_SEARCH_BYTES = 64 * 1024
  private const val MAX_HASH_BYTES = 64 * 1024
  private const val MAX_STATE_BYTES = 256 * 1024
  private const val MAX_TITLE_BYTES = 4 * 1024
  private val nextEpoch = java.util.concurrent.atomic.AtomicLong(1L)

  private class StoreBox {
    val stack = ArrayList<RouterLocationEntry>()
    val subscribers = LinkedHashMap<String, (String) -> Unit>()
    val canPopObservers = ArrayList<(Boolean) -> Unit>()
    var onTitleChanged: ((String) -> Unit)? = null
    var isTitleAllowedNow: () -> Boolean = { false }
  }

  private val lock = Any()
  private val byStore = java.util.IdentityHashMap<StateStore, StoreBox>()

  private fun truncateUtf8(value: String, maxBytes: Int): String {
    val bytes = value.toByteArray(Charsets.UTF_8)
    if (bytes.size <= maxBytes) return value
    var end = maxBytes
    while (end > 0 && (bytes[end].toInt() and 0xC0) == 0x80) end--
    return String(bytes, 0, end, Charsets.UTF_8)
  }

  private fun parseRoute(raw: String): Triple<String, String, String> {
    val hIdx = raw.indexOf('#')
    val hash =
      if (hIdx >= 0 && hIdx + 1 < raw.length) truncateUtf8(raw.substring(hIdx), MAX_HASH_BYTES) else ""
    val beforeHash = if (hIdx >= 0) raw.substring(0, hIdx) else raw
    val qIdx = beforeHash.indexOf('?')
    val search =
      if (qIdx >= 0 && qIdx + 1 < beforeHash.length) {
        truncateUtf8(beforeHash.substring(qIdx), MAX_SEARCH_BYTES)
      } else {
        ""
      }
    val pathname = truncateUtf8(if (qIdx >= 0) beforeHash.substring(0, qIdx) else beforeHash, MAX_PATHNAME_BYTES)
    return Triple(pathname, search, hash)
  }

  private fun popEnvelopeJson(entry: RouterLocationEntry, depth: Int): String =
    "{\"kind\":\"pop\",\"pathname\":${sseEscapeJson(entry.pathname)}" +
      ",\"search\":${sseEscapeJson(entry.search)}" +
      ",\"hash\":${sseEscapeJson(entry.hash)}" +
      ",\"stateJson\":${sseEscapeJson(entry.stateJson)}" +
      ",\"hasTitle\":${entry.hasTitle && entry.allowTitle}" +
      ",\"title\":${sseEscapeJson(if (entry.allowTitle) entry.title else "")}" +
      ",\"source\":\"pop\",\"depth\":$depth}"

  fun seedRoute(store: StateStore, route: String) {
    if (!store.isClosed && route.isNotEmpty()) {
      store.setState("_aether_loc_route", route)
    }
  }

  fun update(
    store: StateStore,
    seedRoute: String,
    initialTitle: String? = null,
    search: String,
    hash: String,
    stateJson: String,
    hasTitle: Boolean,
    title: String,
    replace: Boolean,
    allowTitle: Boolean = false,
    isTitleAllowedNow: (() -> Boolean)? = null,
    onTitleChanged: ((String) -> Unit)? = null,
  ): Boolean {
    if (store.isClosed) return false
    val normSearch = if (search == "?") "" else search
    val normHash = if (hash == "#") "" else hash
    val normState = stateJson.ifEmpty { "null" }
    val effHasTitle = allowTitle && hasTitle
    val effTitle = if (effHasTitle) title else ""
    if (
      (normSearch.isNotEmpty() && !normSearch.startsWith("?")) ||
        (normHash.isNotEmpty() && !normHash.startsWith("#")) ||
        normSearch.toByteArray(Charsets.UTF_8).size > MAX_SEARCH_BYTES ||
        normHash.toByteArray(Charsets.UTF_8).size > MAX_HASH_BYTES ||
        normState.toByteArray(Charsets.UTF_8).size > MAX_STATE_BYTES ||
        (effHasTitle && effTitle.toByteArray(Charsets.UTF_8).size > MAX_TITLE_BYTES)
    ) {
      return false
    }
    var observersToNotify: List<(Boolean) -> Unit> = emptyList()
    var newCanPop = false
    var titleToApply: String? = null
    synchronized(lock) {
      val box = byStore.getOrPut(store) { StoreBox() }
      if (allowTitle) {
        if (onTitleChanged != null) box.onTitleChanged = onTitleChanged
        if (isTitleAllowedNow != null) box.isTitleAllowedNow = isTitleAllowedNow
      }
      if (box.stack.isEmpty()) {
        val (p, s, h) = parseRoute(seedRoute)
        val initHasTitle = allowTitle && initialTitle != null
        box.stack.add(
          RouterLocationEntry(
            pathname = p,
            search = s,
            hash = h,
            stateJson = "null",
            hasTitle = initHasTitle,
            title = if (initHasTitle) initialTitle!! else "",
            allowTitle = initHasTitle,
          )
        )
      }
      val wasCanPop = box.stack.size > 1
      val top = box.stack[box.stack.lastIndex]
      if (
        !replace &&
          top.search == normSearch &&
          top.hash == normHash &&
          top.stateJson == normState
      ) {
        return true
      }
      val inheritTitle = allowTitle && !effHasTitle && top.allowTitle && top.hasTitle
      val entry =
        RouterLocationEntry(
          pathname = top.pathname,
          search = normSearch,
          hash = normHash,
          stateJson = normState,
          hasTitle = effHasTitle || inheritTitle,
          title = when {
            effHasTitle -> effTitle
            inheritTitle -> top.title
            else -> ""
          },
          allowTitle = effHasTitle || inheritTitle,
        )
      if (replace) {
        box.stack[box.stack.lastIndex] = entry
      } else {
        if (box.stack.size >= MAX_STACK_DEPTH) box.stack.removeAt(0)
        box.stack.add(entry)
      }
      newCanPop = box.stack.size > 1
      if (newCanPop != wasCanPop && box.canPopObservers.isNotEmpty()) {
        observersToNotify = box.canPopObservers.toList()
      }
      if (effHasTitle && onTitleChanged != null && (!top.hasTitle || top.title != effTitle)) {
        titleToApply = effTitle
      }
    }
    titleToApply?.let { t -> onTitleChanged?.invoke(t) }
    for (obs in observersToNotify) obs(newCanPop)
    return true
  }

  fun pop(store: StateStore): Boolean {
    val envelope: String
    val subs: List<(String) -> Unit>
    val observersToNotify: List<(Boolean) -> Unit>
    val newCanPop: Boolean
    val titleCb: ((String) -> Unit)?
    val checkAllowed: () -> Boolean
    val restoredTitle: String?
    synchronized(lock) {
      val box = byStore[store] ?: return false
      if (box.stack.size <= 1) return false
      val popped = box.stack.removeAt(box.stack.lastIndex)
      val prev = box.stack[box.stack.lastIndex]
      newCanPop = box.stack.size > 1
      envelope = popEnvelopeJson(prev, box.stack.size)
      subs = box.subscribers.values.toList()
      observersToNotify = if (!newCanPop) box.canPopObservers.toList() else emptyList()
      titleCb = box.onTitleChanged
      checkAllowed = box.isTitleAllowedNow
      restoredTitle =
        if (prev.allowTitle && prev.hasTitle && (!popped.hasTitle || prev.title != popped.title)) {
          prev.title
        } else {
          null
        }
    }
    if (restoredTitle != null && !store.isClosed && checkAllowed()) {
      titleCb?.invoke(restoredTitle)
    }
    for (obs in observersToNotify) obs(newCanPop)
    for (sub in subs) sub(envelope)
    return true
  }

  fun canPop(store: StateStore): Boolean =
    synchronized(lock) { (byStore[store]?.stack?.size ?: 0) > 1 }

  fun depth(store: StateStore): Int = synchronized(lock) { byStore[store]?.stack?.size ?: 0 }

  fun current(store: StateStore): RouterLocationEntry? =
    synchronized(lock) { byStore[store]?.stack?.lastOrNull() }

  fun subscribe(store: StateStore, subscriptionId: String, callback: (String) -> Unit) {
    if (store.isClosed) return
    synchronized(lock) {
      val box = byStore.getOrPut(store) { StoreBox() }
      // Bound script-reachable subscribers: locationSubscribe is allowed on untrusted
      // routes, so without a cap a script can grow this map (and every pop's fan-out)
      // without limit. Re-subscribing an existing id still replaces its callback.
      if (subscriptionId in box.subscribers || box.subscribers.size < MAX_SUBSCRIBERS) {
        box.subscribers[subscriptionId] = callback
      }
    }
  }

  fun unsubscribe(store: StateStore, subscriptionId: String) {
    synchronized(lock) {
      val box = byStore[store] ?: return
      box.subscribers.remove(subscriptionId)
      if (box.stack.size <= 1 && box.subscribers.isEmpty() && box.canPopObservers.isEmpty()) {
        byStore.remove(store)
      }
    }
  }

  fun observeCanPop(store: StateStore, observer: (Boolean) -> Unit): () -> Unit {
    val initial: Boolean
    synchronized(lock) {
      val box = byStore.getOrPut(store) { StoreBox() }
      box.canPopObservers.add(observer)
      initial = box.stack.size > 1
    }
    observer(initial)
    return {
      synchronized(lock) {
        val box = byStore[store]
        if (box != null) {
          box.canPopObservers.remove(observer)
          if (box.stack.size <= 1 && box.subscribers.isEmpty() && box.canPopObservers.isEmpty()) {
            byStore.remove(store)
          }
        }
      }
    }
  }

  fun clear(store: StateStore) {
    val observers: List<(Boolean) -> Unit>
    synchronized(lock) {
      val box = byStore[store]
      if (box == null) {
        observers = emptyList()
      } else {
        val hadCanPop = box.stack.size > 1
        box.stack.clear()
        box.subscribers.clear()
        box.onTitleChanged = null
        box.isTitleAllowedNow = { false }
        observers = if (hadCanPop) box.canPopObservers.toList() else emptyList()
        if (box.canPopObservers.isEmpty()) byStore.remove(store)
      }
    }
    if (!store.isClosed) {
      store.setState("_aether_loc_epoch", nextEpoch.getAndIncrement().toString())
    }
    for (obs in observers) obs(false)
  }
}
