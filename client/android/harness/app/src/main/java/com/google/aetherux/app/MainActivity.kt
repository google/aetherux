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

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.View
import android.view.WindowInsetsController
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material.AlertDialog
import androidx.compose.material.Button
import androidx.compose.material.CircularProgressIndicator
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Surface
import androidx.compose.material.Text
import androidx.compose.material.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.ActivityResultFilePickerAdapter
import com.google.aetherux.adapter.DeviceHardware
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.app.host.AppHostFunctions
import com.google.aetherux.app.native.NativeViewsRegistry
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.AppPolicy
import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthPolicy
import com.google.aetherux.render.CapabilityConsent
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.Intents
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.Notifications
import com.google.aetherux.render.NotificationsPolicy
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.ResolvedRoute
import com.google.aetherux.render.RouteMode
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.RuntimeEnv
import com.google.aetherux.render.SseClient
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applyResolvedRoute
import java.util.concurrent.Executors
import org.json.JSONObject

class MainActivity : ComponentActivity() {

  companion object {
    private const val TAG = "AetherApp"

    /** Built-in host function a developer host provides: forget every origin's answers. */
    private const val RESET_ORIGINS_FUNCTION = "aether.devHost.resetOrigins"

    /**
     * The registry is process-wide and outlives the activity, so the app's functions are registered
     * once per process, not again on every recreation.
     */
    private var appHostFunctionsRegistered = false

    /** Overrides the shipped route bundle in harness tests. */
    @Volatile internal var bundleBytesForTest: (() -> ByteArray?)? = null

    init {
      try {
        System.loadLibrary("aether_client_core_shared")
        Log.i(TAG, "✅ JNI Core library 'aether_client_core_shared' loaded successfully.")
      } catch (e: UnsatisfiedLinkError) {
        Log.e(TAG, "❌ Failed to load JNI library 'aether_client_core_shared': ${e.message}")
      }
    }
  }

  /** Layout requests, one at a time, so a reload never lands under an older one. */
  private val layoutExecutor = Executors.newSingleThreadExecutor()
  private var sseClient: SseClient? = null

  private lateinit var viewportState: AetherHostState
  private lateinit var stateStore: StateStore
  private lateinit var layoutCache: LayoutCache

  private var serverHost: String = "10.0.2.2"
  private var serverPort: Int = 8080
  private var clientVersion: String = SseClient.DEFAULT_CLIENT_VERSION
  private var defaultRoute: String = "/index"

  private var activeScreenPath = mutableStateOf("/index")
  private var isLayoutReady = mutableStateOf(false)
  private var errorMessage = mutableStateOf<String?>(null)

  /** This app's policy for foreign origins, from the bundle it ships. */
  private var appPolicy = AppPolicy.CLOSED

  /** This app's push notifications policy, from the bundle it ships. */
  private var notificationsPolicy = NotificationsPolicy.CLOSED

  /** This app's `base_path`, from the bundle it ships; restored when an origin session closes. */
  private var hostBasePath = ""

  // Developer host only (`"app_kind": "dev_host"`): the app from another origin being shown, a URL
  // waiting for the developer to choose how to open it, and a capability prompt.
  private val activeSession = mutableStateOf<OriginSession?>(null)
  private val pendingOpen = mutableStateOf<String?>(null)

  /** This app's cookie handler, set aside while a session's own jar is installed. */
  private var hostCookieHandler: java.net.CookieHandler? = null
  private val pendingConsent = mutableStateOf<ConsentRequest?>(null)
  private lateinit var originChoices: OriginChoices

  internal val currentSession: OriginSession?
    get() = activeSession.value

  internal val hostViewportState: AetherHostState
    get() = viewportState

  internal val hostStateStore: StateStore
    get() = stateStore

  internal val choices: OriginChoices
    get() = originChoices

  internal fun openOriginForTest(url: String): Boolean = hostNavigationListener.onOpenOrigin(url)

  /** A developer host is `singleTask`: an open link or notification tap arrives here when warm. */
  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    if (
      activeSession.value == null &&
        ::stateStore.isInitialized &&
        ::viewportState.isInitialized &&
        Intents.handleIntent(
          activity = this,
          intent = intent,
          stateStore = stateStore,
          viewportState = viewportState,
          layoutCache = if (::layoutCache.isInitialized) layoutCache else null,
          navigationListener = hostNavigationListener,
          policy = notificationsPolicy,
        )
    ) {
      return
    }
    handleOpenLinkIntent(intent)
  }

  /**
   * Opens the dev server an AetherUX open link the system handed this app carries: a QR code
   * scanned with the phone's camera, or a link tapped elsewhere. Only a developer host claims those
   * links (`tools/scaffolder.py`), only a developer host acts on them, and only open links: any
   * other URL another app sends here is ignored. The dev server the link names must be one this
   * app's policy opens in a session (`sandbox.external_routes.allow`), as for one an app navigates
   * to: a link cannot widen the policy.
   */
  private fun handleOpenLinkIntent(intent: Intent?) {
    if (intent?.action != Intent.ACTION_VIEW) return
    val link = intent.dataString ?: return
    if (!isOpenLink(link)) return
    if (!appPolicy.devHost) {
      Log.w(TAG, "Ignoring an open link: this app is not a developer host")
      return
    }
    val target = unwrapOpenLink(link)?.let { extractPairingToken(it).first }
    if (target == null || appPolicy.accessFor(target) != AppPolicy.ExternalAccess.PER_ORIGIN) {
      Log.w(TAG, "Ignoring an open link to a server this app's policy does not open")
      return
    }
    requestOpen(link, fromOutside = true)
  }

  /**
   * Hands URLs from other origins to [requestOpen]. The SDK asks only when this app's policy trusts
   * each origin itself, which only a developer host's can.
   */
  private val hostNavigationListener =
    object : NavigationListener {
      override fun onNavigate(url: String, replace: Boolean) {}

      override fun onOpenOrigin(url: String): Boolean {
        if (!appPolicy.devHost) return false
        runOnUiThread { requestOpen(url) }
        return true
      }
    }

  /** Asks the developer, once per origin and capability, before a session's app uses it. */
  private val capabilityConsent = CapabilityConsent { origin, capability, onResult ->
    if (activeSession.value?.origin != origin) {
      onResult(false)
      return@CapabilityConsent
    }
    val remembered = originChoices.consent(origin, capability)
    if (remembered != null) {
      onResult(remembered)
    } else {
      runOnUiThread {
        if (activeSession.value?.origin != origin) {
          onResult(false)
        } else {
          pendingConsent.value = ConsentRequest(origin, capability, onResult)
        }
      }
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)

    // Host-owned presentation seam for `aether.device.showFilePicker()`. Must be constructed here:
    // it calls registerForActivityResult, which throws once the activity is STARTED.
    DeviceHardware.filePickerAdapter = ActivityResultFilePickerAdapter(this)

    // Enable flat-first rendering with automatic Flat / Hybrid / Compose switching across all
    // vertical ScrollView screens (including short tutorial screens with < 8 items).
    PerfFlags.flatCanvasLists = true
    PerfFlags.lazyScrollMinItems = 1

    originChoices = OriginChoices(this)

    // 1. Initialize SDUI Runtime State & Cache
    viewportState = AetherHostState()
    stateStore = StateStore()
    viewportState.setStateStore(stateStore)
    layoutCache =
      LayoutCache().apply {
        initialize(this@MainActivity)
        // The styles and tokens shipped in the APK (plus any newer server copies persisted over
        // them) are active before the first request, which reports their hashes.
        loadBundledNativeSeed(this@MainActivity)
      }
    stateStore.bindPersistentStorage(layoutCache, "default")

    // 2. Load dynamic network & app configuration from assets
    loadNetworkConfiguration()
    viewportState.serverBaseUrl = "http://$serverHost:$serverPort"
    RouteResolver.clientVersion = clientVersion

    // 3. Register custom native views approved by client_versions.json
    NativeViewsRegistry.registerAll()

    // The app's own host functions (`src/host_functions/android.kt`), before any layout can
    // call one.
    if (!appHostFunctionsRegistered) {
      appHostFunctionsRegistered = true
      AppHostFunctions.registerAll(applicationContext)
    }

    // 4. Offline-First: Attempt to load bundled protobuf assets immediately for offline cold
    // start (honoring any cold-start notification tap route once policy is loaded).
    val offlineLoaded = loadOfflineBundle(isColdLaunch = savedInstanceState == null)
    if (!offlineLoaded) {
      // If no local bundle exists, fetch initial layout from dev server
      fetchLayoutPayload(activeScreenPath.value)
    }

    // 5. Connect to SSE Live-Stream for Hot Reloading in development
    startLiveStreamListener()

    // An open link that launched this app, once its policy is known; not again when the
    // activity is only being recreated.
    if (savedInstanceState == null) handleOpenLinkIntent(intent)

    // 6. Mount Compose UI Viewport
    setContent {
      MaterialTheme {
        val activeViewport = activeSession.value?.viewportState ?: viewportState
        val activeStore = activeSession.value?.stateStore ?: stateStore
        val _themeTick = activeStore.observeState("sys.theme").value
        val _darkTick = activeStore.observeState("sys.is_dark").value
        val isDark = activeViewport.isDarkScheme(isSystemInDarkTheme())
        val systemBarBg = if (isDark) Color(0xFF0F172A) else Color.White
        val view = LocalView.current
        if (!view.isInEditMode) {
          SideEffect {
            if (Build.VERSION.SDK_INT >= 30) {
              val lightBarsMask =
                WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                  WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
              window.insetsController?.setSystemBarsAppearance(
                if (isDark) 0 else lightBarsMask,
                lightBarsMask,
              )
            } else {
              @Suppress("DEPRECATION")
              window.decorView.systemUiVisibility =
                if (isDark) {
                  window.decorView.systemUiVisibility and View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR.inv()
                } else {
                  window.decorView.systemUiVisibility or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                }
            }
          }
        }
        Surface(modifier = Modifier.fillMaxSize(), color = systemBarBg) {
          Box(
            modifier =
              Modifier.fillMaxSize()
                .windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout))
          ) {
            when {
              errorMessage.value != null && !isLayoutReady.value -> {
                ErrorView(
                  message = errorMessage.value ?: "An error occurred",
                  onRetry = {
                    errorMessage.value = null
                    fetchLayoutPayload(activeScreenPath.value)
                  },
                )
              }
              !isLayoutReady.value -> {
                LoadingView()
              }
              else -> {
                AetherHost(
                  viewportState = viewportState,
                  stateStore = stateStore,
                  layoutCache = layoutCache,
                  navigationListener = hostNavigationListener,
                  activePath = activeScreenPath.value,
                  // The SDK resolves and shows routes (installed copy first, or the server in dev
                  // mode) under each route's own trust; the host only tracks where it is, for
                  // reloads.
                  onActivePathChanged = { newPath ->
                    Log.i(TAG, "🧭 Showing: $newPath")
                    activeScreenPath.value = newPath
                  },
                  onRefreshRequired = { path ->
                    if (RouteResolver.mode != RouteMode.DEV) {
                      val localPrefixed =
                        if (RouteResolver.hasLocaleOverride) {
                          RouteResolver.resolveLocalPrefixedForAppLocale(path, layoutCache)
                        } else {
                          RouteResolver.resolveLocal(path, layoutCache)
                        }
                      if (localPrefixed != null) {
                        applyResolvedRoute(localPrefixed, viewportState, stateStore, layoutCache)
                        return@AetherHost
                      }
                    }
                    fetchLayoutPayload(path)
                  },
                  modifier = Modifier.fillMaxSize(),
                )
                // Over the host's canvas, which stays composed so its back stack survives.
                activeSession.value?.let { session ->
                  androidx.compose.runtime.key(session) { OriginSessionView(session) }
                }
              }
            }
            pendingOpen.value?.let { url -> OpenOriginDialog(url) }
            pendingConsent.value?.let { request -> ConsentDialog(request) }
          }
        }
      }
    }
  }

  /**
   * Opens [rawUrl], an app from another origin, once the developer has chosen how: trusted or not.
   * Their own dev server on this device or its emulator's host opens trusted without asking;
   * otherwise a remembered answer is reused, or the developer is asked.
   *
   * A QR code's `?_aether_token=<token>` names the dev server that printed it. It never skips that
   * first question (anyone can print a QR code); it binds the origin to that server, so a response
   * from any other is refused, and when it names a different server than the one remembered,
   * everything remembered for the origin, its storage included, is forgotten first.
   *
   * [rawUrl] may be an AetherUX open link ([unwrapOpenLink]). One that came from outside the app
   * ([fromOutside]) always asks, even for a loopback origin: on a phone, that is whatever happens
   * to listen there, not the developer's own server.
   */
  private fun requestOpen(rawUrl: String, fromOutside: Boolean = false) {
    val unwrapped = unwrapOpenLink(rawUrl)
    if (unwrapped == null) {
      Log.w(TAG, "Dropping an open link without a dev server URL")
      return
    }
    val (url, qrToken) = extractPairingToken(unwrapped)
    val origin = originOf(url) ?: return
    originChoices.recordOrigin(origin)
    if (isLoopbackOrigin(origin) && !fromOutside) {
      openSession(url, origin, trusted = true)
      return
    }
    if (qrToken != null) {
      val paired = originChoices.token(origin)
      if (paired != null && paired != qrToken) forgetOrigin(origin)
      originChoices.setToken(origin, qrToken)
    }
    val remembered = originChoices.trust(origin)
    if (remembered != null) {
      openSession(url, origin, remembered)
    } else {
      pendingOpen.value = url
    }
  }

  /**
   * Shows [url] in a session of its own for [origin]: its own viewport and state store, none of
   * this app's installed routes, and trust from its own server only when the developer [trusted]
   * it. While the session is open, the host's live stream is paused and the session subscribes to
   * [origin]'s stream instead.
   */
  private fun openSession(url: String, origin: String, trusted: Boolean) {
    closeSession(resumeHostStream = false)
    // The session's styles and tokens live in a scope of their own, so nothing its server sends
    // can restyle this app; its viewport is tagged so a response that outlives it is dropped.
    val assetScope = LayoutCache.beginSessionNativeAssets()
    if (assetScope == 0L) {
      Log.w(TAG, "Could not create a native asset scope; not opening $origin")
      startLiveStreamListener()
      return
    }
    stopLiveStreamListener()
    originChoices.recordOrigin(origin)
    val session = OriginSession(origin, url, trusted, layoutCache)
    session.viewportState.nativeAssetScope = assetScope
    session.viewportState.capabilityConsent = capabilityConsent
    // Relative URLs the session's app requests resolve against its own server, at its root: this
    // app's `base_path` says where this app's server mounts its routes, not where the session's
    // does.
    RuntimeEnv.baseUrl = origin
    RuntimeEnv.basePath = ""
    // The session's app gets a cookie jar of its own, in memory, for as long as it is open: it
    // never sends this app's cookies (even to this app's backend) and leaves none behind. Every
    // HttpURLConnection the SDK opens consults the default handler.
    hostCookieHandler = java.net.CookieHandler.getDefault()
    java.net.CookieHandler.setDefault(java.net.CookieManager())
    activeSession.value = session
    Log.i(TAG, "🔓 Opening $origin in its own session (trusted=$trusted)")
    fetchSessionLayout(session, url, initialLoad = true)
    session.startLiveStream(
      clientVersion = clientVersion,
      onReloadRequested = {
        if (activeSession.value === session) {
          Log.i(TAG, "⚡ [Session Hot Reload] Refreshing ${session.activePath.value}")
          fetchSessionLayout(session, session.activePath.value, initialLoad = false)
        }
      },
      onEvent = { event, data ->
        if (event == "compiler_error") {
          Log.e(
            TAG,
            "❌ [Session SSE] Dev server compiler error (${session.origin}): " +
              compilerErrorMessage(data),
          )
        }
      },
    )
  }

  /**
   * Fetches [path] from [session]'s server and applies it to [session]'s viewport and state store.
   * When the first load ([initialLoad]) fails, the session closes; a failed reload leaves the
   * current screen up.
   */
  private fun fetchSessionLayout(
    session: OriginSession,
    path: String,
    initialLoad: Boolean = false,
  ) {
    layoutExecutor.execute {
      val route = RouteResolver.fetch(path, session.origin, layoutCache = null, inSession = true)
      if (route != null) {
        LayoutCache.fetchMissingNativeAssets(
          route.layoutBytes,
          session.origin,
          session.viewportState.nativeAssetScope,
        )
      }
      runOnUiThread {
        if (activeSession.value !== session) return@runOnUiThread
        if (route == null) {
          Log.w(TAG, "Could not load $path")
          if (initialLoad || !session.ready.value) closeSession()
          return@runOnUiThread
        }
        val check =
          verifySessionServerToken(
            session.origin,
            route.serverToken,
            originChoices,
            requireDevServer = appPolicy.requiresDevServer(session.origin),
          )
        if (check == SessionServerCheck.NOT_DEV_SERVER) {
          Log.w(TAG, "${session.origin} is not an aether dev server; not opening it")
          // A developer host opens apps under development, not deployed ones.
          forgetOrigin(session.origin)
          Toast.makeText(
              this,
              "${session.origin.substringAfter("://")} is not an Aether dev server. " +
                "AetherUX opens apps served by \"aether dev\".",
              Toast.LENGTH_LONG,
            )
            .show()
          return@runOnUiThread
        }
        if (check == SessionServerCheck.SERVER_CHANGED) {
          Log.w(TAG, "Server token changed for ${session.origin}; asking again")
          // Another server answers there now: nothing remembered for the old one carries over.
          forgetOrigin(session.origin)
          // A reload refetches the route the session navigated to, which may be a bare path;
          // the prompt needs a URL with an origin to ask about.
          pendingOpen.value = absoluteSessionUrl(session.origin, path)
          return@runOnUiThread
        }
        try {
          applyResolvedRoute(route, session.viewportState, session.stateStore)
          session.activePath.value = path
          session.ready.value = true
        } catch (e: Exception) {
          Log.e(TAG, "Failed to apply the layout from ${session.origin}: ${e.message}")
          if (initialLoad || !session.ready.value) closeSession()
        }
      }
    }
  }

  /**
   * Forgets everything remembered for [origin] (trust, server token, consents) and wipes its
   * persisted storage, closing its session first if it is open: another server answers there.
   */
  private fun forgetOrigin(origin: String) {
    if (activeSession.value?.origin == origin) closeSession()
    originChoices.forget(origin)
    layoutCache.clearNamespace("origin:$origin")
  }

  /** Back to this app's own routes. */
  internal fun closeSession(resumeHostStream: Boolean = true) {
    val session = activeSession.value ?: return
    session.stopLiveStream()
    // The host's cookies come back only once nothing of the session's can send a request.
    java.net.CookieHandler.setDefault(hostCookieHandler)
    hostCookieHandler = null
    // Before the scope ends, so an image loading meanwhile is never cached as the other app's.
    RuntimeEnv.baseUrl = viewportState.serverBaseUrl
    // Before this app's screens show again, so they never compose with the session's styles.
    LayoutCache.endSessionNativeAssets()
    // Nothing the session fetched or warmed outlives it (iOS drops the same on close).
    com.google.aetherux.render.ResourceCacheManager.evictOrigin(session.origin)
    activeSession.value = null
    // Nothing the closed session asked for is granted later.
    pendingConsent.value?.let { pending ->
      if (pending.origin == session.origin) {
        pendingConsent.value = null
        pending.onResult(false)
      }
    }
    RuntimeEnv.basePath = hostBasePath
    session.close()
    if (resumeHostStream) startLiveStreamListener()
  }

  /**
   * The harness's own host functions, which exist only in a developer host. Called once the
   * bundle's policy is known; any other app has them unregistered. Trusted-only (the default), and
   * the SDK never lets a session call them.
   */
  private fun registerDevHostFunctions() {
    if (!appPolicy.devHost) {
      HostFunctionRegistry.unregister(RESET_ORIGINS_FUNCTION)
      return
    }
    HostFunctionRegistry.register(RESET_ORIGINS_FUNCTION) { _ ->
      // Host functions run on the dispatching thread; sessions are UI state. The open session
      // closes before its storage is wiped, so nothing it still holds is written back after.
      runOnUiThread {
        val origins = originChoices.rememberedOrigins() + setOfNotNull(activeSession.value?.origin)
        closeSession()
        for (origin in origins) {
          layoutCache.clearNamespace("origin:$origin")
        }
        originChoices.clear()
        Log.i(TAG, "🧹 Forgot every remembered origin choice and cleared per-origin storage")
      }
      null
    }
  }

  @Composable
  private fun OriginSessionView(session: OriginSession) {
    // The session's own back stack goes first (its canvas registers later); at its root, back
    // returns to this app.
    BackHandler { closeSession() }
    Surface(modifier = Modifier.fillMaxSize()) {
      Column(modifier = Modifier.fillMaxSize()) {
        Row(
          modifier = Modifier.fillMaxWidth().background(Color(0xFF1E293B)).padding(8.dp),
          horizontalArrangement = Arrangement.SpaceBetween,
          verticalAlignment = Alignment.CenterVertically,
        ) {
          Text(
            "${session.origin.substringAfter("://")} · " +
              if (session.trusted) "trusted dev app" else "untrusted",
            color = Color.White,
            fontSize = 12.sp,
          )
          TextButton(onClick = { closeSession() }) { Text("Close", color = Color.White) }
        }
        if (session.ready.value) {
          AetherHost(
            viewportState = session.viewportState,
            stateStore = session.stateStore,
            activePath = session.activePath.value,
            onActivePathChanged = { newPath -> session.activePath.value = newPath },
            onRefreshRequired = { path -> fetchSessionLayout(session, path) },
            modifier = Modifier.fillMaxSize(),
          )
        } else {
          LoadingView()
        }
      }
    }
  }

  @Composable
  private fun OpenOriginDialog(url: String) {
    val origin = originOf(url) ?: return
    fun choose(trusted: Boolean?) {
      pendingOpen.value = null
      if (trusted == null) return
      originChoices.setTrust(origin, trusted)
      openSession(url, origin, trusted)
    }
    AlertDialog(
      onDismissRequest = { choose(null) },
      title = { Text("Open ${origin.substringAfter("://")}?") },
      text = {
        Text(
          "Trusted: the app gets its own storage, calls its own server, and may ask to use the " +
            "camera, as it would in its own build. Untrusted: it runs sandboxed. Either way it " +
            "cannot see this app's data or other apps you open."
        )
      },
      buttons = {
        Row(
          modifier = Modifier.fillMaxWidth().padding(8.dp),
          horizontalArrangement = Arrangement.End,
        ) {
          TextButton(onClick = { choose(null) }) { Text("Cancel") }
          TextButton(onClick = { choose(false) }) { Text("Open untrusted") }
          TextButton(onClick = { choose(true) }) { Text("Open trusted") }
        }
      },
    )
  }

  @Composable
  private fun ConsentDialog(request: ConsentRequest) {
    fun answer(allowed: Boolean) {
      pendingConsent.value = null
      originChoices.setConsent(request.origin, request.capability, allowed)
      request.onResult(allowed)
    }
    AlertDialog(
      onDismissRequest = { answer(false) },
      title = {
        Text(
          "Allow ${request.origin.substringAfter("://")} to ${capabilityLabel(request.capability)}?"
        )
      },
      confirmButton = { TextButton(onClick = { answer(true) }) { Text("Allow") } },
      dismissButton = { TextButton(onClick = { answer(false) }) { Text("Don't allow") } },
    )
  }

  /**
   * Reads the scaffolder-generated `aether_network_config.json`. The `subscribe_path` key it writes
   * is intentionally not read: the SDK's [SseClient] owns the dev-server subscribe endpoint, as it
   * does on iOS. `client_version` is the version this build was stamped with
   * (native_views/README.md §5) and is passed to [SseClient].
   */
  private fun loadNetworkConfiguration() {
    try {
      assets.open("aether_network_config.json").use { stream ->
        val jsonStr = stream.bufferedReader().use { it.readText() }
        val json = JSONObject(jsonStr)
        serverHost = json.optString("host", "10.0.2.2")
        serverPort = json.optInt("port", 8080)
        defaultRoute = json.optString("default_route", "/index")
        clientVersion = json.optString("client_version", SseClient.DEFAULT_CLIENT_VERSION)
        // Anything but an explicit "dev" is a production build: installed routes first.
        RouteResolver.mode =
          if (json.optString("mode") == "dev") RouteMode.DEV else RouteMode.PRODUCTION
        activeScreenPath.value = defaultRoute
        com.google.aetherux.render.RuntimeEnv.baseUrl = "http://$serverHost:$serverPort"
        Log.i(
          TAG,
          "📡 Loaded network config: host=$serverHost, port=$serverPort, route=$defaultRoute, " +
            "mode=${RouteResolver.mode}",
        )
      }
    } catch (e: Exception) {
      com.google.aetherux.render.RuntimeEnv.baseUrl = "http://$serverHost:$serverPort"
      RouteResolver.mode = RouteMode.PRODUCTION
      Log.w(
        TAG,
        "No aether_network_config.json found or failed to parse. Using defaults: ${e.message}",
      )
    }
  }

  /**
   * Installs the app's bundle into the layout cache and shows the default route from it, under the
   * trust the bundler stamped on it from `sandbox.trusted_routes`. A bare `<route>.pb` asset
   * carries no trust and shows untrusted. In dev mode the server's copy is requested right after.
   */
  private fun loadOfflineBundle(isColdLaunch: Boolean = false): Boolean {
    appPolicy = AppPolicy.CLOSED
    RouteResolver.appPolicy = AppPolicy.CLOSED
    notificationsPolicy = NotificationsPolicy.CLOSED
    Auth.policy = AuthPolicy.CLOSED
    Notifications.policy = NotificationsPolicy.CLOSED
    val testBundle = bundleBytesForTest?.invoke()
    if (testBundle != null && testBundle.isNotEmpty()) {
      com.google.aetherux.render.aetheruxClientIngestDeltaBundle(testBundle, layoutCache)
      applyBundledAppPolicies(testBundle)
    } else {
      for (deltaAsset in
        listOf("_aether/bundles/bundle.android.latest.pb", "_aether/bundles/latest.pb")) {
        val deltaBytes =
          try {
            assets.open(deltaAsset).use { stream -> stream.readBytes() }
          } catch (e: Exception) {
            null
          }
        if (deltaBytes != null && deltaBytes.isNotEmpty()) {
          com.google.aetherux.render.aetheruxClientIngestDeltaBundle(deltaBytes, layoutCache)
          applyBundledAppPolicies(deltaBytes)
          break
        }
      }
    }
    registerDevHostFunctions()

    if (isColdLaunch) {
      val coldNotificationRoute =
        Intents.extractInitialRoute(intent, stateStore, notificationsPolicy)
      if (coldNotificationRoute != null) {
        activeScreenPath.value = coldNotificationRoute
      }
    }
    val initialRoute = activeScreenPath.value

    val localizedLocal =
      if (RouteResolver.hasLocaleOverride) {
        RouteResolver.resolveLocalPrefixedForAppLocale(initialRoute, layoutCache)
      } else {
        null
      }
    val installed =
      localizedLocal ?: RouteResolver.resolveLocal(initialRoute, layoutCache) ?: bareRouteAsset()
    if (installed == null) return false
    Log.i(TAG, "📦 Showing the installed '${installed.routeKey}' (trusted=${installed.isTrusted})")
    applyResolvedRoute(installed, viewportState, stateStore, layoutCache)
    isLayoutReady.value = true
    if (
      RouteResolver.mode == RouteMode.DEV ||
        (RouteResolver.hasLocaleOverride && localizedLocal == null)
    ) {
      fetchLayoutPayload(activeScreenPath.value)
    }
    return true
  }

  private fun applyBundledAppPolicies(bundleBytes: ByteArray) {
    // This app's policies come from the bundle it ships, and only there.
    appPolicy = AppPolicy.fromBundle(bundleBytes)
    RouteResolver.appPolicy = appPolicy
    com.google.aetherux.render.MediaSessions.policy =
      com.google.aetherux.render.MediaAppPolicy.fromBundle(bundleBytes)
    Auth.policy = AuthPolicy.fromBundle(bundleBytes)
    Auth.bindStateStore(stateStore, layoutCache)
    notificationsPolicy = NotificationsPolicy.fromBundle(bundleBytes)
    Notifications.configure(
      context = this,
      policy = notificationsPolicy,
      stateStore = stateStore,
      layoutCache = layoutCache,
      viewportState = viewportState,
      navigationListener = hostNavigationListener,
      appVersion = clientVersion,
    )
    hostBasePath = LayoutCache.basePathOf(bundleBytes)
    RuntimeEnv.basePath = hostBasePath
    // Server actions the app queues while offline (`offline.queue`, STATE_SEMANTICS.md §6a).
    com.google.aetherux.render.OfflineQueue.configure(
      context = this,
      policy = com.google.aetherux.render.OfflinePolicy.fromBundle(bundleBytes),
      stateStore = stateStore,
      currentRoute = { activeScreenPath.value },
    )
  }

  /** A loose `<route>.pb` in the APK's assets, which has no trust record: untrusted. */
  private fun bareRouteAsset(): ResolvedRoute? {
    val routeTrimmed = defaultRoute.trim('/').ifEmpty { "index" }
    for (assetName in
      listOf("$routeTrimmed.pb", "index.pb", "main.pb", "_aether/bundles/main.pb")) {
      val bytes =
        try {
          assets.open(assetName).use { it.readBytes() }
        } catch (e: Exception) {
          continue
        }
      if (bytes.isEmpty()) continue
      return ResolvedRoute(
        path = defaultRoute,
        routeKey = assetName,
        layoutBytes = bytes,
        isTrusted = false,
        allowedRpc = emptyList(),
        source = ResolvedRoute.Source.LOCAL,
      )
    }
    return null
  }

  /**
   * Shows [path] from the server (a dev reload, or a first load without an installed copy), under
   * the trust the app's server gives it with `X-Aether-Trust`. Falls back to the installed copy
   * when the server cannot be reached.
   */
  private fun fetchLayoutPayload(path: String) {
    if (activeSession.value != null) return
    val cleanPath = if (path.contains("://") || path.startsWith("/")) path else "/$path"
    Log.i(TAG, "🌐 Requesting the layout for '$cleanPath'")
    layoutExecutor.execute {
      if (activeSession.value != null) return@execute
      val route =
        RouteResolver.fetch(cleanPath, viewportState.serverBaseUrl, layoutCache)
          ?: RouteResolver.resolveLocalForAppLocale(cleanPath, layoutCache)?.also {
            Log.w(
              TAG,
              "Could not reach ${viewportState.serverBaseUrl} for '$cleanPath'; " +
                "showing the installed copy",
            )
          }
      if (route != null && route.source == ResolvedRoute.Source.SERVER) {
        LayoutCache.fetchMissingNativeAssets(
          route.layoutBytes,
          viewportState.serverBaseUrl,
          viewportState.nativeAssetScope,
        )
      }
      if (activeSession.value != null) return@execute
      if (route == null) {
        runOnUiThread {
          if (!isLayoutReady.value) {
            errorMessage.value =
              "Could not load $cleanPath from ${viewportState.serverBaseUrl} or the installed app."
          }
        }
        return@execute
      }
      runOnUiThread {
        try {
          Log.i(TAG, "✨ Showing '$cleanPath' from ${route.source} (trusted=${route.isTrusted})")
          applyResolvedRoute(route, viewportState, stateStore, layoutCache)
          isLayoutReady.value = true
          errorMessage.value = null
        } catch (e: Exception) {
          Log.e(TAG, "Failed to apply the layout: ${e.message}")
          if (!isLayoutReady.value) errorMessage.value = "Failed to apply layout: ${e.message}"
        }
      }
    }
  }

  /**
   * Subscribes to the dev server's Server-Sent Events stream through the SDK's [SseClient], the way
   * the iOS harness does. The client owns reconnection with exponential backoff. A reload signal
   * (`layout_update`, `file_changed`, `resync_required`) refetches the active layout, and a state
   * payload is applied to [stateStore] through the route-trust gate, vouched for by the viewport's
   * trust. Any previous client is closed first, so calling this again moves the stream.
   */
  private fun startLiveStreamListener() {
    stopLiveStreamListener()
    var hasConnectedBefore = false
    val liveStream =
      SseClient(
        baseUrl = "http://$serverHost:$serverPort",
        stateStore = stateStore,
        clientVersion = clientVersion,
        isTrusted = { viewportState.isTrusted },
        onReloadRequested = {
          Log.i(TAG, "⚡ [Hot Reload] Refreshing active layout: ${activeScreenPath.value}")
          fetchLayoutPayload(activeScreenPath.value)
        },
        onEvent = { event, data ->
          when (event) {
            "connected" -> {
              Log.i(TAG, "🟢 [SSE Live-Stream] Connected to Aether Live Stream: $data")
              // The initial layout is already loading; only a reconnect needs a refresh.
              if (hasConnectedBefore) fetchLayoutPayload(activeScreenPath.value)
              hasConnectedBefore = true
            }
            "compiler_error" ->
              Log.e(
                TAG,
                "❌ [SSE Live-Stream] Dev server compiler error: ${compilerErrorMessage(data)}",
              )
            else -> Log.d(TAG, "🔥 [SSE Live-Stream] Event received ($event): $data")
          }
        },
      )
    sseClient = liveStream
    try {
      liveStream.connect()
    } catch (e: Exception) {
      Log.w(TAG, "Could not start SSE live stream listener: ${e.message}")
    }
  }

  private fun stopLiveStreamListener() {
    sseClient?.close()
    sseClient = null
  }

  /** The human-readable message of a `compiler_error` payload, or the raw payload. */
  private fun compilerErrorMessage(data: String): String =
    try {
      val json = JSONObject(data)
      json.optString("message").ifEmpty { json.optString("error").ifEmpty { data } }
    } catch (e: Exception) {
      data
    }

  override fun onResume() {
    super.onResume()
    // Back in the foreground: send what was queued offline (STATE_SEMANTICS.md §6a).
    com.google.aetherux.render.OfflineQueue.flushAsync()
  }

  override fun onDestroy() {
    super.onDestroy()
    // Its handler holds this activity; the next one registers its own.
    HostFunctionRegistry.unregister(RESET_ORIGINS_FUNCTION)
    stopLiveStreamListener()
    layoutExecutor.shutdownNow()
    closeSession(resumeHostStream = false)
    if (::stateStore.isInitialized) {
      Notifications.unbind(stateStore, this)
      com.google.aetherux.render.OfflineQueue.unbind(stateStore)
      Auth.unbind(stateStore)
    }
    viewportState.close()
    stateStore.close()
  }
}

@Composable
fun LoadingView() {
  Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
      CircularProgressIndicator(color = Color(0xFF6366F1))
      Spacer(modifier = Modifier.height(16.dp))
      Text("⚡ Initializing Aether UX...", color = Color.Gray, fontSize = 14.sp)
    }
  }
}

@Composable
fun ErrorView(message: String, onRetry: () -> Unit) {
  Box(
    modifier = Modifier.fillMaxSize().background(Color(0xFFFEF2F2)).padding(24.dp),
    contentAlignment = Alignment.Center,
  ) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
      Text(
        "⚠️ Connection Issue",
        fontWeight = FontWeight.Bold,
        color = Color(0xFF991B1B),
        fontSize = 18.sp,
      )
      Spacer(modifier = Modifier.height(12.dp))
      Text(message, color = Color(0xFFB91C1C), fontSize = 13.sp)
      Spacer(modifier = Modifier.height(20.dp))
      Button(onClick = onRetry) { Text("Retry Connection") }
    }
  }
}
