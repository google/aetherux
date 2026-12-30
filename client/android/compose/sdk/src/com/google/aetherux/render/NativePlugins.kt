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
      ClientPluginCall.RequestCase.ROUTER_PUSH -> {
        val rawPath = call.routerPush.path
        val transition = call.routerPush.transition
        val currentRoute = viewportState?.currentRoute?.takeIf { it.isNotEmpty() }
        val navigateCmd =
          ClientCommand(
            type = CommandType.COMMAND_TYPE_NAVIGATE,
            _navigateParams = ClientNavigateParams(screenId = rawPath, transition = transition),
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
        routeCommand(
          ClientCommand(
            type = CommandType.COMMAND_TYPE_NAVIGATE,
            _navigateParams = ClientNavigateParams(historyDelta = -1),
          )
        )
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
      ClientPluginCall.RequestCase.HTTP_FETCH -> {
        val req = call.httpFetch
        val urlStr = req.url
        val resolvedUrl =
          RuntimeEnv.resolve(urlStr, viewportState?.serverBaseUrl)
            ?: throw IllegalStateException(
              "No Aether server base URL is configured for a relative fetch URL"
            )
        val isGuest = McpAppGuestRegistry.isGuest(stateStore)
        if (
          !McpAppGuestRegistry.isOutboundRpcAllowed(urlStr, resolvedUrl, viewportState, stateStore)
        ) {
          Log.w("Script blocked from a non-allowlisted fetch.")
          val reason =
            if (isGuest) {
              "SecurityError: Network request to '$resolvedUrl' is blocked by MCP App connectDomains"
            } else {
              "SecurityError: Network request to '$resolvedUrl' is blocked by RPC allowlist"
            }
          resolvePluginOnJsThread(engine, pluginError(callbackId, reason), scope)
          return
        }
        // https only, on every route, as iOS's `ScriptFetchPolicy`; plain http only in a
        // debuggable build.
        if (isInsecureUntrustedRequest(resolvedUrl, trusted = false)) {
          Log.w("Script blocked from a plain-http fetch.")
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: $INSECURE_URL_MESSAGE"),
            scope,
          )
          return
        }
        scope.launch(kotlinx.coroutines.Dispatchers.IO) {
          try {
            val url = java.net.URL(resolvedUrl)
            val conn = urlConnectionFactory(url)
            conn.requestMethod = req.method.ifEmpty { "GET" }
            // The allowlist was checked against this URL only: a redirect could take an
            // untrusted or guest request anywhere, so it is not followed (the 3xx reaches the
            // script).
            if (!isTrusted || isGuest) conn.instanceFollowRedirects = false
            for ((k, v) in req.headersMap) {
              if (!isForbiddenScriptRequestHeader(k)) conn.setRequestProperty(k, v)
            }
            val body = req.body
            if (
              body.isNotEmpty() && (conn.requestMethod == "POST" || conn.requestMethod == "PUT")
            ) {
              conn.doOutput = true
              conn.outputStream.use { os -> os.write(body.toByteArray()) }
            }
            val responseCode = conn.responseCode
            val responseText =
              try {
                conn.inputStream.bufferedReader().use { it.readText() }
              } catch (e: Exception) {
                conn.errorStream?.bufferedReader()?.use { it.readText() } ?: ""
              }
            resolvePluginOnJsThread(
              engine,
              ClientPluginResult.http(callbackId, responseCode, responseText),
              scope,
            )
          } catch (e: Exception) {
            resolvePluginOnJsThread(
              engine,
              pluginError(callbackId, e.message ?: "Network error"),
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
        if (subId.isEmpty() || channels.isEmpty()) return
        val rawEndpoint = req.endpoint.trim().ifEmpty { "/_aether/api/v1/subscribe" }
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
        if (
          isGuest ||
            !McpAppGuestRegistry.isOutboundRpcAllowed(
              rawEndpoint,
              resolvedUrl,
              viewportState,
              stateStore,
            )
        ) {
          Log.w("Script blocked from a non-allowlisted SSE subscription.")
          val reason =
            if (isGuest) {
              "SecurityError: SSE subscription to '$resolvedUrl' is blocked for MCP App guests"
            } else {
              "SecurityError: SSE subscription to '$resolvedUrl' is blocked by RPC allowlist"
            }
          resolvePluginOnJsThread(engine, pluginError(callbackId, reason), scope)
          return
        }
        if (isInsecureUntrustedRequest(resolvedUrl, trusted = false)) {
          Log.w("Script blocked from a plain-http SSE subscription.")
          resolvePluginOnJsThread(
            engine,
            pluginError(callbackId, "SecurityError: $INSECURE_URL_MESSAGE"),
            scope,
          )
          return
        }
        val parsed = URL(resolvedUrl)
        val portSuffix = if (parsed.port >= 0) ":${parsed.port}" else ""
        val baseUrl = "${parsed.protocol}://${parsed.host}$portSuffix"
        val pathPart = parsed.path.ifEmpty { "/" }
        val subscribePath =
          if (!parsed.query.isNullOrEmpty()) "$pathPart?${parsed.query}" else pathPart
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
          )
        SseSubscriptionRegistry.register(stateStore, subId, client)
        client.subscribe(channels)
      }
      ClientPluginCall.RequestCase.SSE_UNSUBSCRIBE -> {
        val subId = call.sseUnsubscribe.subscriptionId
        if (subId.isNotEmpty()) {
          SseSubscriptionRegistry.remove(stateStore, subId)
        }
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
            val pickedFiles = files.map { ClientPickedFile(uri = it.uri, name = it.name) }
            resolvePluginOnJsThread(
              engine,
              ClientPluginResult.files(callbackId, pickedFiles),
              scope,
            )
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
  return try {
    val obj = org.json.JSONObject(argsJson)
    val out = LinkedHashMap<String, String>(obj.length())
    val keys = obj.keys()
    while (keys.hasNext()) {
      val k = keys.next()
      val v = obj.get(k)
      out[k] =
        when (v) {
          org.json.JSONObject.NULL -> "null"
          is String -> v
          else -> v.toString()
        }
    }
    out
  } catch (_: org.json.JSONException) {
    null
  }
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
