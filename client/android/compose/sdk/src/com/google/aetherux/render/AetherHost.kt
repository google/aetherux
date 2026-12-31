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

import android.content.Context
import android.content.ContextWrapper
import android.os.Build
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeViewModelStoreOwner
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import com.google.aetherux.adapter.DeviceHardware
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.adapter.RenderTelemetry
import com.google.aetherux.adapter.parseColor
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val jsExecutor = Executors.newSingleThreadExecutor { runnable ->
  Thread(runnable, "aether-js-runtime").apply { isDaemon = true }
}
internal val jsDispatcher = jsExecutor.asCoroutineDispatcher()

val LocalViewportState =
  staticCompositionLocalOf<AetherHostState> {
    error("No active AetherHostState provided by CompositionLocal")
  }

val LocalInert = compositionLocalOf { false }

val LocalOnStateStoreChanged = staticCompositionLocalOf<(() -> Unit)?> { null }

val isRobolectric =
  android.os.Build.FINGERPRINT?.contains("robolectric") == true ||
    System.getProperty("robolectric.classloader.core") != null

// Standard JNI dynamic loader triggers
object ViewportEngine {
  init {
    JniSafe.ensureNativeLoaded()
  }
}

/**
 * Progressive Layout rendering canvas engine using native Jetpack Compose. Natively receives state
 * updates from the Rust Core lock-free queue, completely bypassing dynamic FFI Callback
 * allocations!
 */
data class ScreenFrame(val path: String, val rootNodeId: String, val transition: String? = null) {
  /**
   * Serialized layout payload for this frame, kept so `PopScreen` can restore the underlying screen
   * into the live [AetherHostState] when a pushed screen is popped off the back stack.
   */
  internal var layoutBytes: ByteArray? = null

  /** The route's trust while this frame shows, restored when the screen above it is popped. */
  internal var trust: AetherHostState.RouteTrust? = null

  private val retainedViewportHandleState = androidx.compose.runtime.mutableLongStateOf(0L)

  /**
   * Snapshot viewport handle (`AetherHostState` sharing the screen's `Arc<UpbNodeTree>`) while this
   * frame is off-top on the back stack or animating out in `AnimatedContent`, or `0L` when backed
   * directly by the live [AetherHostState].
   */
  internal var retainedViewportHandle: Long
    get() = retainedViewportHandleState.longValue
    private set(value) {
      retainedViewportHandleState.longValue = value
    }

  internal fun retainFrom(viewportState: AetherHostState) {
    if (retainedViewportHandle == 0L) {
      retainedViewportHandle = viewportState.snapshotRenderTree()
    }
  }

  internal fun releaseRetained() {
    val handle = retainedViewportHandle
    if (handle != 0L) {
      retainedViewportHandle = 0L
      AetherHostState.destroySnapshotHandle(handle)
    }
  }
}

enum class NavDirection {
  FORWARD,
  BACKWARD,
  REPLACE,
}

@Composable
fun AetherHost(
  viewportState: AetherHostState,
  stateStore: StateStore,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  navigationListener: NavigationListener? = null,
  activePath: String = "",
  onActivePathChanged: (String) -> Unit = {},
  onRefreshRequired: (String) -> Unit = {},
  onError: (ViewportError) -> Unit = {},
  errorContent: @Composable (ViewportError, onRetry: () -> Unit) -> Unit = { error, onRetry ->
    DefaultErrorContent(error, onRetry)
  },
) {
  val engine =
    remember(viewportState, stateStore, layoutCache) {
      viewportState.getOrCreateEngine(stateStore, layoutCache)
    }
  val router = remember(engine) { engine.getRouter() }

  // Associate the state store with the viewport state immediately upon composition (critical for
  // tests!)
  remember(viewportState, stateStore) {
    viewportState.setStateStore(stateStore)
    true
  }

  // Subscribe to host-injected EntityStoreAdapter binary StateDelta updates if configured
  val entityAdapter = com.google.aetherux.adapter.PlatformAdapterRegistry.entityStoreAdapter
  LaunchedEffect(entityAdapter) {
    if (entityAdapter != null) {
      entityAdapter.observeStateDeltas().collect { deltaBytes ->
        // No `catch (_: UnsatisfiedLinkError)` here. It used to be, with the
        // rationale that the shared library may not be loaded under a pure-JVM
        // unit test -- but the only thing it can catch now is a real failure to
        // load or bind, because `JNI_OnLoad` returns `JNI_ERR` on any
        // registration problem and `System.loadLibrary` throws at load time
        // rather than leaving an individual method unbound. Swallowing that
        // would turn a library that failed to load into an app that silently
        // ignores every entity update.
        DirectJniBridge.nativeEntityArenaApplyDelta(deltaBytes)
      }
    }
  }

  // The screen's lifecycle scopes (STATE_SEMANTICS.md §11.1, `LifecycleScopes`): mounted once its
  // state is applied and derived, re-evaluated after every drained batch and its derivation, and
  // torn down before the next screen replaces it. Their actions dispatch as this canvas's gestures
  // do, but synchronously and with `userInitiated = false`.
  val lifecycleCoroutineScope = rememberCoroutineScope()
  val lifecycleContext = LocalContext.current
  LaunchedEffect(lifecycleContext) { DeviceHardware.installSystemCamera(lifecycleContext) }
  val lifecycle =
    remember(viewportState, stateStore, engine, layoutCache, navigationListener) {
      LifecycleScopeRunner(
        viewportState = viewportState,
        stateStore = stateStore,
        engine = engine,
        scope = lifecycleCoroutineScope,
        context = lifecycleContext,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
      )
    }
  lifecycle.currentPath = activePath
  val latestRouteActivePath = androidx.compose.runtime.rememberUpdatedState(activePath)
  val latestActiveNamespaceRef = remember { arrayOfNulls<() -> String>(1) }
  val latestPluginDispatcher = remember { arrayOfNulls<(List<ClientPluginCall>) -> Unit>(1) }

  // Synchronize initial nodes and run initial state derivation upon startup (critical for tests!)
  LaunchedEffect(viewportState) {
    // Execute initial JS state derivation inside Rust core on the dedicated dispatcher
    if (viewportState.hasScriptModule()) {
      try {
        val derivNs = latestActiveNamespaceRef[0]?.invoke() ?: "default_static"
        val derivResp =
          kotlinx.coroutines.withContext(jsDispatcher) {
            engine.runStateDerivationAndFlush(viewportState, derivNs)
          }
        if (derivResp.pluginCallsList.isNotEmpty()) {
          latestPluginDispatcher[0]?.invoke(derivResp.pluginCallsList)
        }
      } catch (e: Exception) {
        Log.e("Initial state derivation failed", e)
      }
      // Rust-side writes (`__ae_derived_*`, `_error.sandbox`) do not invoke the Kotlin
      // `StateChangeListener`; wake the reactive state loop so they are applied immediately.
      lifecycle.onStateChanged?.invoke()
    }
    // A layout the host applied before this canvas composed mounts its scopes now; the background
    // state loop applies what their actions wrote.
    if (viewportState.lifecycleHasScopes()) {
      try {
        kotlinx.coroutines.withContext(jsDispatcher) { lifecycle.settle() }
      } catch (e: Exception) {
        Log.e("Initial lifecycle scope pass failed", e)
      }
      lifecycle.onStateChanged?.invoke()
    }
  }

  androidx.compose.runtime.DisposableEffect(viewportState, engine, router) {
    onDispose {
      // The canvas is leaving with its screen: the live scopes' teardowns run now, on this thread,
      // while the engine they run on still exists.
      try {
        lifecycle.leave()
      } catch (e: Exception) {
        Log.e("Lifecycle teardown on dispose failed", e)
      }
      ScreenTimers.cancelAll(stateStore)
      RouterLocationRegistry.clear(stateStore)
      router.destroy()
      viewportState.destroyEngine()
    }
  }

  val appContext = LocalContext.current.applicationContext

  // Held by the background loop for the whole poll-to-apply of a batch. The main-thread fast path
  // only ever `tryLock`s it: when the background is mid-batch the main thread defers to it instead
  // of applying a newer batch first (and never blocks waiting). A layout apply holds it from the
  // tree swap until the new generation is published, so no batch reaches the old composition
  // keyed by the new tree's handles.
  val stateApplyMutex = remember { kotlinx.coroutines.sync.Mutex() }

  // Non-blocking, asynchronous layout applicator and state derivation engine!
  // With [trust], the viewport is untrusted while the layout is swapped and takes [trust] before
  // the new layout's state derivation runs, so no script runs under another screen's trust. Without
  // it (a route the SDK did not resolve, such as a registered template), the trust is unchanged.
  suspend fun applyLayoutAndDeriveAsync(
    layoutBytes: ByteArray,
    trust: AetherHostState.RouteTrust? = null,
    onPublishOnMain: () -> Unit = {},
  ) {
    withContext(Dispatchers.IO) {
      // 0. Hold the mount until the styles and tokens the layout names are active (a static
      // `<route>.pb` names them without carrying them), so it never renders stale and restyles.
      LayoutCache.fetchMissingNativeAssets(
        layoutBytes,
        viewportState.serverBaseUrl,
        viewportState.nativeAssetScope,
      )
      // 0a. The outgoing screen leaves: its live scopes' teardowns run before its store is reset.
      if (viewportState.lifecycleHasScopes()) {
        withContext(jsDispatcher) { lifecycle.leave() }
      }
      // Its timers end with it (STATE_SEMANTICS.md §11.2).
      ScreenTimers.cancelAll(stateStore)
      RouterLocationRegistry.clear(stateStore)
      // 1. Apply layout Flatbuffer/Protobuf bytes inside Rust core. A routed screen's state
      // replaces what the store held: the layout's `initial_state` plus the state that arrives with
      // it, nothing left over from an earlier screen or visit.
      if (trust != null) {
        viewportState.isTrusted = false
        viewportState.allowedRpc = emptyList()
        stateStore.setRouteTrusted(false)
        stateStore.resetRouteState()
      }
      var derivPluginCalls: List<ClientPluginCall> = emptyList()
      stateApplyMutex.lock()
      try {
        if (trust != null) {
          viewportState.restoreRouteTrust(trust)
        }
        stateStore.setRouteTrusted(viewportState.isTrusted)
        RouterLocationRegistry.seedRoute(
          stateStore,
          trust?.route?.takeIf { it.isNotEmpty() } ?: viewportState.currentRoute,
        )
        // The new generation reaches Compose only after step 2a: the first frame of the new tree
        // shows its derived state and what its lifecycle scopes' mount actions wrote, never the
        // bare initial state (STATE_SEMANTICS.md §11.1).
        try {
          applySerializedLayout(layoutBytes, viewportState, stateStore, publishGeneration = false)
        } catch (t: Throwable) {
          if (trust != null) {
            viewportState.isTrusted = false
            viewportState.allowedRpc = emptyList()
            stateStore.setRouteTrusted(false)
          }
          throw t
        }
        var committed = false
        val routeNamespace =
          trust?.route?.takeIf { it.isNotEmpty() }
            ?: latestActiveNamespaceRef[0]?.invoke()
            ?: "default_static"
        try {
          if (trust != null) {
            viewportState.currentLayoutBytes = layoutBytes
          }
          // Start any web/media stack the new tree embeds now, in the background, so its one-time
          // startup is not paid on the main thread when the embedding view first composes.
          MediaPrewarm.prewarmIfNeeded(appContext, viewportState.getRawHandle())

          // 2. Execute JS state derivation on the dedicated single-threaded dispatcher when present
          if (viewportState.hasScriptModule()) {
            derivPluginCalls =
              withContext(jsDispatcher) {
                engine.runStateDerivationAndFlush(viewportState, routeNamespace).pluginCallsList
              }
          }

          // 2a. Mount the screen's lifecycle scopes whose guard holds, before its state reaches the
          // tree; what their actions write is polled with the derived changes below.
          if (viewportState.lifecycleHasScopes()) {
            lifecycle.namespace = routeNamespace
            if (trust != null) {
              lifecycle.currentPath = routeNamespace
            }
            withContext(jsDispatcher) { lifecycle.settle() }
          }
          committed = true
        } finally {
          // Publish `layoutVersion` and any `navigationStack` update in the same main-thread turn
          // while holding `stateApplyMutex`. Running `onGenerationChanged()` on `Dispatchers.IO`
          // before resuming to mutate `navigationStack` lets Compose mount a torn intermediate
          // frame (e.g. rendering in the empty-stack branch right before remounting inside
          // `SharedTransitionLayout`).
          withContext(Dispatchers.Main.immediate + NonCancellable) {
            viewportState.onGenerationChanged()
            if (committed && viewportState.getRawHandleOrZero() != 0L) {
              onPublishOnMain()
            }
          }
        }

        // 3. Poll and apply initial derived state changes. Only the keys cross: the native tree
        // reads the new values from the store.
        val changedKeys = stateStore.pollChangedKeys()
        if (changedKeys.isNotEmpty()) {
          if (PerfFlags.optimizedUpdates) {
            try {
              viewportState.applyChangedKeysFromBackground(changedKeys)
            } catch (e: Exception) {
              Log.e("Failed to apply initial derived data update", e)
            }
          } else {
            withContext(Dispatchers.Main) {
              try {
                viewportState.applyChangedKeys(changedKeys)
              } catch (e: Exception) {
                Log.e("Failed to apply initial derived data update", e)
              }
            }
          }
        }
      } finally {
        stateApplyMutex.unlock()
      }
      if (derivPluginCalls.isNotEmpty()) {
        withContext(Dispatchers.Main) { latestPluginDispatcher[0]?.invoke(derivPluginCalls) }
      }
      prewarmUpbTreeTextCache(viewportState.getRawHandle())
    }
  }

  val configuration = LocalConfiguration.current
  var sysDirVersion by remember { androidx.compose.runtime.mutableIntStateOf(0) }
  val layoutVer = viewportState.layoutVersion.intValue
  val systemIsDark = isSystemInDarkTheme()
  val previousSystemIsDarkRef = remember(stateStore) { arrayOfNulls<Boolean>(1) }
  remember(stateStore, systemIsDark) {
    val prev = previousSystemIsDarkRef[0]
    previousSystemIsDarkRef[0] = systemIsDark
    val existingTheme = stateStore.getState("sys.theme")?.trim()?.lowercase()
    if (existingTheme.isNullOrEmpty() || (prev != null && prev != systemIsDark)) {
      stateStore.setState("sys.theme", if (systemIsDark) "dark" else "light")
      stateStore.setState("sys.is_dark", if (systemIsDark) "true" else "false")
    }
    true
  }
  val isDark =
    remember(stateStore, layoutVer, sysDirVersion, systemIsDark) {
      when (stateStore.getState("sys.theme")?.trim()?.lowercase()) {
        "dark" -> true
        "light" -> false
        else -> systemIsDark
      }
    }
  remember(isDark, viewportState, layoutVer) {
    viewportState.applyColorSchemeSync(isDark)
    true
  }
  val isHighContrast = rememberSystemHighContrast()
  val windowInfo = LocalWindowInfo.current
  val density = LocalDensity.current
  val containerWidthDp = with(density) { windowInfo.containerSize.width.toDp() }
  val containerHeightDp = with(density) { windowInfo.containerSize.height.toDp() }

  val view = LocalView.current
  val configMode = LocalScreenData.current.mode

  val stateChangeChannel = remember {
    kotlinx.coroutines.channels.Channel<Unit>(kotlinx.coroutines.channels.Channel.CONFLATED)
  }
  // A scope action's state writes are polled by the drain that ran it; this only wakes the loop
  // for what lands later (a fetch response, a delayed command).
  lifecycle.onStateChanged = { stateChangeChannel.trySend(Unit) }

  val deviceLocaleStr = remember(appContext, configuration) { resolveDeviceLocaleTag(appContext) }
  val previousDeviceLocaleRef = remember(stateStore) { arrayOfNulls<String>(1) }
  remember(stateStore, deviceLocaleStr) {
    val prev = previousDeviceLocaleRef[0]
    previousDeviceLocaleRef[0] = deviceLocaleStr
    stateStore.setState("sys.deviceLocale", deviceLocaleStr)
    if (stateStore.getState("sys.locale").isNullOrEmpty()) {
      stateStore.setState("sys.locale", deviceLocaleStr)
    }
    if (prev != null && prev != deviceLocaleStr) {
      stateStore.bumpLocaleGeneration()
    }
    true
  }

  // Safe background environment updater coroutine (thread-safe UI property reads on Main!)
  LaunchedEffect(
    systemIsDark,
    isHighContrast,
    configuration.fontScale,
    containerWidthDp,
    containerHeightDp,
    configMode,
    deviceLocaleStr,
  ) {
    try {
      Log.v {
        "Environment update triggered: isDark=$systemIsDark, width=$containerWidthDp, " +
          "density=${density.density}"
      }
      // 1. Read all Android View/UI properties safely on the Main thread
      val insets = view.rootWindowInsets
      val safeAreaTop =
        if (configMode != "feed" && insets != null) {
          if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
            insets.getInsetsIgnoringVisibility(android.view.WindowInsets.Type.systemBars()).top
          } else {
            @Suppress("DEPRECATION") insets.stableInsetTop
          }
        } else {
          0
        }
      val safeAreaBottom =
        if (configMode != "feed" && insets != null) {
          if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
            insets.getInsetsIgnoringVisibility(android.view.WindowInsets.Type.systemBars()).bottom
          } else {
            @Suppress("DEPRECATION") insets.stableInsetBottom
          }
        } else {
          0
        }
      val densityScale = density.density
      val safeAreaTopDp = (safeAreaTop / densityScale).toInt()
      val safeAreaBottomDp = (safeAreaBottom / densityScale).toInt()

      val widthDpStr = containerWidthDp.value.toInt().toString()
      val heightDpStr = containerHeightDp.value.toInt().toString()
      val fontScaleStr = configuration.fontScale.toString()
      val osVersion = android.os.Build.VERSION.RELEASE
      val localeStr = resolveDeviceLocaleTag(appContext)

      Log.v {
        "Writing environment state off the main thread: " +
          "theme=${if (systemIsDark) "dark" else "light"}, width=$widthDpStr"
      }
      // 2. Switch to Dispatchers.IO safely only to write to the native stateStore
      withContext(Dispatchers.IO) {
        stateStore.beginBatch()
        try {
          stateStore.setState("sys.platform", "android")
          val effectiveDark =
            when (stateStore.getState("sys.theme")?.trim()?.lowercase()) {
              "dark" -> true
              "light" -> false
              else -> systemIsDark
            }
          if (stateStore.getState("sys.theme").isNullOrEmpty()) {
            stateStore.setState("sys.theme", if (effectiveDark) "dark" else "light")
          }
          stateStore.setState("sys.is_dark", if (effectiveDark) "true" else "false")
          // Mirrors the CSS `prefers-contrast` values.
          stateStore.setState("sys.contrast", if (isHighContrast) "more" else "normal")
          stateStore.setState("sys.os_version", osVersion)
          stateStore.setState("sys.deviceLocale", localeStr)
          if (stateStore.getState("sys.locale").isNullOrEmpty()) {
            stateStore.setState("sys.locale", localeStr)
          }
          stateStore.setState("sys.font_scale", fontScaleStr)
          stateStore.setState("sys.fontScale", fontScaleStr)
          stateStore.setState("sys.safe_area.top", safeAreaTopDp.toString())
          stateStore.setState("sys.safe_area.bottom", safeAreaBottomDp.toString())
          stateStore.setState("sys.safe_area.left", "0")
          stateStore.setState("sys.safe_area.right", "0")

          stateStore.setState("sys.viewport_width", widthDpStr)
          stateStore.setState("sys.viewport_height", heightDpStr)
          stateStore.setState("sys.viewportWidth", widthDpStr)
          stateStore.setState("sys.viewportHeight", heightDpStr)
        } finally {
          stateStore.commitBatch()
        }
        stateChangeChannel.trySend(Unit)
      }
    } catch (e: Exception) {
      Log.e("Failed to update system environment", e)
    }
  }

  val scope = rememberCoroutineScope()
  val context = LocalContext.current
  // Reads the host application's debuggable flag, which decides whether the
  // emulator loopback default and developer-facing UI detail are available.
  // Idempotent, so it costs a field write per composition and needs no init
  // call from the host.
  RuntimeEnv.configureFrom(context)
  val focusManager = androidx.compose.ui.platform.LocalFocusManager.current
  val keyboardController = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
  DisposableEffect(focusManager, keyboardController, viewportState) {
    FocusRegistry.registerBlurHandler(viewportState) {
      focusManager.clearFocus()
      keyboardController?.hide()
    }
    onDispose {}
  }
  val navigationStack = remember { androidx.compose.runtime.mutableStateListOf<ScreenFrame>() }
  latestActiveNamespaceRef[0] = {
    navigationStack.lastOrNull()?.path?.takeIf { it.isNotEmpty() }
      ?: viewportState.currentRoute.takeIf { it.isNotEmpty() }
      ?: latestRouteActivePath.value.takeIf { it.isNotEmpty() }
      ?: "default_static"
  }
  val retainedFrames = remember { mutableListOf<ScreenFrame>() }
  DisposableEffect(viewportState) {
    onDispose {
      for (frame in navigationStack) {
        frame.releaseRetained()
      }
      for (frame in retainedFrames) {
        frame.releaseRetained()
      }
      retainedFrames.clear()
    }
  }
  var lastNavDirection by remember { mutableStateOf(NavDirection.FORWARD) }
  var sandboxError by remember { mutableStateOf<ViewportError?>(null) }

  val colorScheme = if (isDark) "dark" else "light"
  val fontScale = configuration.fontScale.toDouble()
  val viewportWidth = containerWidthDp.value.toDouble()
  val viewportHeight = containerHeightDp.value.toDouble()

  // Safe background environment synchronizer
  LaunchedEffect(colorScheme, fontScale, viewportWidth, viewportHeight) {
    withContext(Dispatchers.IO) {
      engine.updateEnvironment(colorScheme, fontScale, viewportWidth, viewportHeight, "android")
    }
  }

  // Late-bound theme tokens: re-resolve the mounted tree's themed colors for the scheme and
  // invalidate only the nodes that use them. Keyed on the scheme alone: the restyle walks the
  // tree, so a resize must not trigger it.
  LaunchedEffect(isDark, viewportState) {
    withContext(Dispatchers.IO) {
      stateStore.setState("sys.is_dark", if (isDark) "true" else "false")
      viewportState.applyColorSchemeFromBackground(isDark)
    }
  }

  // High-contrast theme tokens (`<key>.hc` / `<key>.hc.dark`): the same restyle as the scheme
  // above, on the contrast axis. Runs once on mount and on every system contrast change.
  LaunchedEffect(isHighContrast, viewportState) {
    withContext(Dispatchers.IO) { viewportState.applyContrastFromBackground(isHighContrast) }
  }

  // The trust a screen the router shows runs under: what the navigation that asked for it set
  // aside, else the trust its template was registered with, else none. Never the outgoing
  // screen's: a template a script reaches on its own must not inherit it.
  fun navigationTrust(path: String): AetherHostState.RouteTrust =
    viewportState.takePendingRouteTrust(path)
      ?: router.registeredTrust(path)
      ?: AetherHostState.RouteTrust(false, emptyList(), path)

  // Suspended helper to handle incoming navigation commands asynchronously
  suspend fun handleNavigationCommand(cmd: ShellNavigationCommand) {
    when (cmd) {
      is ShellNavigationCommand.ReplaceScreen -> {
        val trust = navigationTrust(cmd.path)
        val outgoing = navigationStack.lastOrNull()
        try {
          Log.v { "ReplaceScreen path=${cmd.path}" }
          for (i in 0 until navigationStack.size - 1) {
            val buried = navigationStack[i]
            buried.releaseRetained()
            retainedFrames.remove(buried)
          }
          if (outgoing != null) {
            outgoing.retainFrom(viewportState)
            if (outgoing.retainedViewportHandle != 0L && outgoing !in retainedFrames) {
              retainedFrames.add(outgoing)
            }
          }
          var replacedTitle: String? = null
          applyLayoutAndDeriveAsync(cmd.layoutBytes, trust) {
            val rootId = viewportState.getRootNodeId()
            if (rootId != null) {
              replacedTitle = viewportState.getTitle()
              lastNavDirection = NavDirection.REPLACE
              val newFrame =
                ScreenFrame(cmd.path, rootId, cmd.transition).apply {
                  layoutBytes = cmd.layoutBytes
                  this.trust = viewportState.routeTrust()
                }
              if (outgoing != null && outgoing == newFrame) {
                outgoing.releaseRetained()
                retainedFrames.remove(outgoing)
              }
              navigationStack.clear()
              navigationStack.add(newFrame)
            } else {
              outgoing?.releaseRetained()
              if (outgoing != null) retainedFrames.remove(outgoing)
              Log.w("ReplaceScreen failed: layout has no root node")
            }
          }
          replacedTitle?.let { navigationListener?.onTitleChanged(it) }
        } catch (e: Exception) {
          outgoing?.releaseRetained()
          if (outgoing != null) retainedFrames.remove(outgoing)
          Log.e("Failed to apply ReplaceScreen", e)
        }
      }
      is ShellNavigationCommand.PushScreen -> {
        val trust = navigationTrust(cmd.path)
        // The first push from a screen the host installed: that screen becomes the stack's root, so
        // the back gesture returns to it (the router seeded the same root).
        if (navigationStack.isEmpty()) {
          val rootId = viewportState.getRootNodeId()
          val rootBytes = viewportState.currentLayoutBytes
          if (rootId != null && rootBytes != null) {
            navigationStack.add(
              ScreenFrame(viewportState.currentRoute.ifEmpty { activePath }, rootId).apply {
                layoutBytes = rootBytes
              }
            )
          }
        }
        val outgoing = navigationStack.lastOrNull()
        try {
          Log.v { "PushScreen path=${cmd.path}" }
          if (outgoing != null) {
            outgoing.trust = viewportState.routeTrust()
            outgoing.retainFrom(viewportState)
            if (outgoing.retainedViewportHandle != 0L && outgoing !in retainedFrames) {
              retainedFrames.add(outgoing)
            }
          }
          var pushedTitle: String? = null
          applyLayoutAndDeriveAsync(cmd.layoutBytes, trust) {
            val rootId = viewportState.getRootNodeId()
            if (rootId != null) {
              pushedTitle = viewportState.getTitle()
              lastNavDirection = NavDirection.FORWARD
              val newFrame =
                ScreenFrame(cmd.path, rootId, cmd.transition).apply {
                  layoutBytes = cmd.layoutBytes
                  this.trust = viewportState.routeTrust()
                }
              navigationStack.add(newFrame)
            } else {
              outgoing?.releaseRetained()
              if (outgoing != null) retainedFrames.remove(outgoing)
              Log.w("PushScreen failed: layout has no root node")
            }
          }
          pushedTitle?.let { navigationListener?.onTitleChanged(it) }
        } catch (e: Exception) {
          outgoing?.releaseRetained()
          if (outgoing != null) retainedFrames.remove(outgoing)
          Log.e("Failed to apply PushScreen", e)
        }
      }
      is ShellNavigationCommand.PopScreen -> {
        if (navigationStack.isNotEmpty()) {
          val popped = navigationStack.last()
          popped.retainFrom(viewportState)
          if (popped.retainedViewportHandle != 0L && popped !in retainedFrames) {
            retainedFrames.add(popped)
          }
          val restored =
            if (navigationStack.size >= 2) navigationStack[navigationStack.size - 2] else null
          if (restored != null) {
            restored.releaseRetained()
            retainedFrames.remove(restored)
          }
          val restoredBytes = restored?.layoutBytes
          var poppedRemoved = false
          if (restoredBytes != null && restoredBytes.isNotEmpty()) {
            try {
              var restoredTitle: String? = null
              applyLayoutAndDeriveAsync(
                restoredBytes,
                restored?.trust
                  ?: AetherHostState.RouteTrust(false, emptyList(), restored?.path ?: ""),
              ) {
                restoredTitle = viewportState.getTitle()
                lastNavDirection = NavDirection.BACKWARD
                if (navigationStack.isNotEmpty()) {
                  navigationStack.removeAt(navigationStack.size - 1)
                  poppedRemoved = true
                }
              }
              restoredTitle?.let { navigationListener?.onTitleChanged(it) }
            } catch (e: Exception) {
              Log.e("Failed to restore underlying screen on PopScreen", e)
            }
          }
          if (!poppedRemoved && navigationStack.isNotEmpty()) {
            lastNavDirection = NavDirection.BACKWARD
            navigationStack.removeAt(navigationStack.size - 1)
          }
        }
      }
      is ShellNavigationCommand.ReloadScreen -> {
        Log.v { "Received ReloadScreen path=${cmd.path}" }
        onRefreshRequired(cmd.path)
      }
      is ShellNavigationCommand.RefreshViewport -> {
        val currentPath =
          navigationStack.lastOrNull()?.path
            ?: viewportState.currentRoute.ifEmpty { activePath }.takeIf { it.isNotEmpty() }
        if (currentPath != null) {
          onRefreshRequired(currentPath)
        }
      }
    }
  }

  val mainHandler = remember { android.os.Handler(android.os.Looper.getMainLooper()) }

  // `SET_LOCALE` reloads the active route through the host directly (on the main thread), rather
  // than through the router's queued `RefreshViewport`, which is only polled when the background
  // state loop happens to wake.
  val latestOnRefreshRequired = androidx.compose.runtime.rememberUpdatedState(onRefreshRequired)
  val latestActivePath = androidx.compose.runtime.rememberUpdatedState(activePath)
  DisposableEffect(viewportState) {
    val handler: (String) -> Unit = { requested ->
      val path = requested.ifEmpty {
        navigationStack.lastOrNull()?.path
          ?: viewportState.currentRoute.ifEmpty { latestActivePath.value }
      }
      if (path.isNotEmpty()) {
        if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) {
          latestOnRefreshRequired.value(path)
        } else {
          mainHandler.post { latestOnRefreshRequired.value(path) }
        }
      }
    }
    viewportState.routeRefreshHandler = handler
    onDispose {
      if (viewportState.routeRefreshHandler === handler) viewportState.routeRefreshHandler = null
    }
  }
  val mainDrainScheduled = remember { java.util.concurrent.atomic.AtomicBoolean(false) }
  // Keys the main thread polled but judged too expensive to apply inline; the background loop
  // folds them into its next batch.
  val deferredChangedKeys = remember { java.util.concurrent.ConcurrentLinkedQueue<String>() }

  fun drainStateChangesOnMainLocked(): Boolean {
    val changes = stateStore.pollChangedKeys()
    if (changes.isEmpty()) return false
    // A repeater rebuild or a wide binding fan-out would jank the frame: hand the batch to the
    // background loop, which applies it off the main thread exactly as before the fast path.
    if (!viewportState.canApplyKeysInline(changes)) {
      Log.v { "Main-thread fast path: deferring ${changes.size} costly state changes." }
      deferredChangedKeys.addAll(changes)
      stateChangeChannel.trySend(Unit)
      return false
    }
    Log.v { "Main-thread reactive fast path: polled ${changes.size} state changes." }

    val errVal =
      if ("_error.sandbox" in changes) stateStore.getState("_error.sandbox") ?: "" else null
    if (errVal != null) {
      if (errVal.isNotEmpty()) {
        val type =
          when {
            errVal.contains("out of memory", ignoreCase = true) -> ViewportErrorType.SANDBOX_OOM
            errVal.contains("interrupted", ignoreCase = true) ||
              errVal.contains("timeout", ignoreCase = true) -> ViewportErrorType.SANDBOX_TIMEOUT
            else -> ViewportErrorType.SANDBOX_SCRIPT_ERROR
          }
        val err = ViewportError(type, errVal)
        sandboxError = err
        onError(err)
      } else {
        sandboxError = null
      }
    }

    if (
      "sys.dir" in changes ||
        "sys.locale" in changes ||
        "sys.theme" in changes ||
        "sys.is_dark" in changes
    ) {
      sysDirVersion++
    }

    val focusTarget =
      if ("sys.focus_target_id" in changes) stateStore.getState("sys.focus_target_id") else null
    if (focusTarget != null && focusTarget.isNotEmpty()) {
      val success = FocusRegistry.requestFocus(focusTarget, viewportState)
      Log.v { "Intercepted focus request for target='$focusTarget' success=$success" }
      if (success) {
        stateStore.setState("sys.focus_target_id", "")
      }
    }

    // The batch's lifecycle scope passes, before the batch reaches the tree. This path only runs
    // for a screen without a script module, so there is no derivation and the scopes' actions are
    // typed commands, which run here inline.
    var applied = changes
    if (viewportState.lifecycleHasScopes() && lifecycle.settle(inlineScripts = false)) {
      val scopeChanges = stateStore.pollChangedKeys()
      if (scopeChanges.isNotEmpty()) {
        if (viewportState.canApplyKeysInline(scopeChanges)) {
          applied = changes + scopeChanges
        } else {
          deferredChangedKeys.addAll(scopeChanges)
          stateChangeChannel.trySend(Unit)
        }
      }
    }

    try {
      viewportState.applyChangedKeys(applied)
    } catch (e: Exception) {
      Log.e("Failed to apply data update", e)
    }
    val refetchIds = stateStore.resourcesToRefetchForChangedKeys(applied)
    if (refetchIds.isNotEmpty()) {
      fetchDeclarativeResources(
        resourceIds = refetchIds,
        stateStore = stateStore,
        viewportState = viewportState,
        scope = scope,
        onStateChanged = { stateChangeChannel.trySend(Unit) },
      )
    }
    return true
  }

  fun drainStateChangesOnMain(): Boolean {
    if (!stateApplyMutex.tryLock()) {
      stateChangeChannel.trySend(Unit)
      return false
    }
    try {
      return drainStateChangesOnMainLocked()
    } finally {
      stateApplyMutex.unlock()
    }
  }

  // Always the latest drain (current `viewportState` / `onError`), for the remembered callbacks.
  val latestDrain = androidx.compose.runtime.rememberUpdatedState(::drainStateChangesOnMain)
  val latestViewportState = androidx.compose.runtime.rememberUpdatedState(viewportState)

  // A layout applied before this host mounted answered its `@media` queries for an unknown window
  // size, or for the one a previous host had. Answer them again before the first frame, or a tablet
  // draws the phone layout first. The background loop still handles every key.
  remember(stateStore, viewportState) {
    fun storedDp(key: String) = stateStore.getState(key)?.toDoubleOrNull()?.toInt()
    if (
      viewportWidth > 0.0 &&
        viewportHeight > 0.0 &&
        viewportState.getRawHandleOrZero() != 0L &&
        (storedDp("sys.viewportWidth") != viewportWidth.toInt() ||
          storedDp("sys.viewportHeight") != viewportHeight.toInt())
    ) {
      engine.updateEnvironment(colorScheme, fontScale, viewportWidth, viewportHeight, "android")
      val changes = stateStore.pollChangedKeys()
      deferredChangedKeys.addAll(changes)
      stateChangeChannel.trySend(Unit)
      try {
        viewportState.applyChangedKeys(
          changes.filter { it.startsWith("sys.media.") || it.startsWith("sys.viewport") }
        )
      } catch (e: Exception) {
        Log.e("Failed to apply the window size before the first frame", e)
      }
    }
    true
  }

  // Remembered: it is provided through the *static* `LocalOnStateStoreChanged`, so a new
  // instance per recomposition would invalidate the entire rendered tree.
  val onStateStoreChanged: () -> Unit =
    remember(stateChangeChannel) {
      {
        val vp = latestViewportState.value
        if (
          vp.getRawHandleOrZero() != 0L &&
            PerfFlags.optimizedUpdates &&
            !vp.hasScriptModule() &&
            android.os.Looper.myLooper() == android.os.Looper.getMainLooper()
        ) {
          latestDrain.value()
        }
        stateChangeChannel.trySend(Unit)
      }
    }

  val dispatchPluginCalls: (List<ClientPluginCall>) -> Unit = { calls ->
    for (call in calls) {
      dispatchNativePluginCall(
        call = call,
        engine = engine,
        viewportState = viewportState,
        scope = scope,
        context = context,
        onStateChanged = onStateStoreChanged,
        stateStore = stateStore,
        navigationListener = navigationListener,
        layoutCache = layoutCache,
      )
    }
  }
  latestPluginDispatcher[0] = dispatchPluginCalls

  DisposableEffect(viewportState, onStateStoreChanged) {
    viewportState.stateStoreChangedWakeup = onStateStoreChanged
    onDispose {
      if (viewportState.stateStoreChangedWakeup === onStateStoreChanged) {
        viewportState.stateStoreChangedWakeup = null
      }
    }
  }

  LaunchedEffect(viewportState, layoutVer) {
    val mountResourceIds = stateStore.registeredResourceIdsToFetchOnMount()
    if (mountResourceIds.isNotEmpty()) {
      fetchDeclarativeResources(
        resourceIds = mountResourceIds,
        stateStore = stateStore,
        viewportState = viewportState,
        scope = scope,
        onStateChanged = onStateStoreChanged,
      )
    }
  }

  // High-performance background state and navigation event-driven loop
  LaunchedEffect(stateStore) {
    Log.v { "Background state loop started; reactive push enabled." }

    val mainDrainRunnable = Runnable {
      mainDrainScheduled.set(false)
      val vp = latestViewportState.value
      if (vp.getRawHandleOrZero() == 0L) return@Runnable
      if (PerfFlags.optimizedUpdates && !vp.hasScriptModule()) {
        latestDrain.value()
      } else {
        stateChangeChannel.trySend(Unit)
      }
    }

    val listener =
      object : StateStore.StateChangeListener {
        override fun onStateChanged(key: String, value: String) {
          val vp = latestViewportState.value
          if (vp.getRawHandleOrZero() == 0L) return
          if (
            PerfFlags.optimizedUpdates &&
              !vp.hasScriptModule() &&
              android.os.Looper.myLooper() == android.os.Looper.getMainLooper()
          ) {
            if (mainDrainScheduled.compareAndSet(false, true)) {
              mainHandler.post(mainDrainRunnable)
            }
          } else {
            // Instantly wake up the coroutine on the background thread!
            stateChangeChannel.trySend(Unit)
          }
        }
      }
    stateStore.registerListener(listener)
    val initialVp = latestViewportState.value
    if (
      initialVp.getRawHandleOrZero() != 0L &&
        PerfFlags.optimizedUpdates &&
        !initialVp.hasScriptModule()
    ) {
      latestDrain.value()
    } else {
      stateChangeChannel.trySend(Unit)
    }

    withContext(Dispatchers.IO) {
      try {
        val initialNavCommands = router.pollNavigationCommands()
        if (initialNavCommands.isNotEmpty()) {
          withContext(Dispatchers.Main) {
            for (cmd in initialNavCommands) {
              handleNavigationCommand(cmd)
            }
          }
        }

        for (wakeup in stateChangeChannel) {
          if (viewportState.getRawHandleOrZero() == 0L) break
          var derivedPluginCalls: List<ClientPluginCall> = emptyList()
          // A. Poll and apply state changes (plus any batch the main thread deferred), holding
          // `stateApplyMutex` so the main-thread fast path cannot apply a newer batch first.
          stateApplyMutex.lock()
          try {
            val polled = stateStore.pollChangedKeys()
            val changes =
              if (deferredChangedKeys.isEmpty()) {
                polled
              } else {
                val merged = LinkedHashSet<String>()
                while (true) merged.add(deferredChangedKeys.poll() ?: break)
                merged.addAll(polled)
                merged.toList()
              }
            if (changes.isNotEmpty()) {
              Log.v { "Reactive wakeup: polled ${changes.size} state changes." }

              // Catch sandbox error state updates reactively!
              val errVal =
                if ("_error.sandbox" in changes) {
                  stateStore.getStateUnlessClosed("_error.sandbox") ?: ""
                } else {
                  null
                }
              if (errVal != null) {
                if (errVal.isNotEmpty()) {
                  val type =
                    when {
                      errVal.contains("out of memory", ignoreCase = true) ->
                        ViewportErrorType.SANDBOX_OOM
                      errVal.contains("interrupted", ignoreCase = true) ||
                        errVal.contains("timeout", ignoreCase = true) ->
                        ViewportErrorType.SANDBOX_TIMEOUT
                      else -> ViewportErrorType.SANDBOX_SCRIPT_ERROR
                    }
                  val err = ViewportError(type, errVal)
                  withContext(Dispatchers.Main) {
                    sandboxError = err
                    onError(err)
                  }
                } else {
                  withContext(Dispatchers.Main) { sandboxError = null }
                }
              }
              val drainedChanges =
                if (viewportState.getRawHandleOrZero() != 0L && viewportState.hasScriptModule()) {
                  val derivNs = latestActiveNamespaceRef[0]?.invoke() ?: "default_static"
                  // Switch to jsDispatcher to serialize JS executions thread-safely!
                  derivedPluginCalls =
                    withContext(jsDispatcher) {
                      if (viewportState.getRawHandleOrZero() != 0L) {
                        engine.runStateDerivationAndFlush(viewportState, derivNs).pluginCallsList
                      } else {
                        emptyList()
                      }
                    }

                  // Poll derived changes. `changes + derivedChanges` copies both
                  // lists into a third; a derivation that wrote nothing is the
                  // common case, and there is nothing to merge in it.
                  val derivedChanges = stateStore.pollChangedKeys()
                  if (derivedChanges.isNotEmpty()) {
                    Log.v { "Polled ${derivedChanges.size} derived changes: $derivedChanges" }
                    changes + derivedChanges
                  } else {
                    changes
                  }
                } else {
                  changes
                }

              // The batch's lifecycle scope passes (each followed by derivation), before the batch
              // reaches the tree; what their actions wrote joins it.
              val allChanges =
                if (
                  viewportState.getRawHandleOrZero() != 0L &&
                    viewportState.lifecycleHasScopes() &&
                    withContext(jsDispatcher) { lifecycle.settle() }
                ) {
                  val scopeChanges = stateStore.pollChangedKeys()
                  if (scopeChanges.isNotEmpty()) drainedChanges + scopeChanges else drainedChanges
                } else {
                  drainedChanges
                }

              if (
                "sys.dir" in allChanges ||
                  "sys.locale" in allChanges ||
                  "sys.theme" in allChanges ||
                  "sys.is_dark" in allChanges
              ) {
                withContext(Dispatchers.Main) { sysDirVersion++ }
              }

              val focusTarget =
                if ("sys.focus_target_id" in allChanges) {
                  stateStore.getStateUnlessClosed("sys.focus_target_id")
                } else {
                  null
                }
              if (focusTarget != null && focusTarget.isNotEmpty()) {
                withContext(Dispatchers.Main) {
                  val success = FocusRegistry.requestFocus(focusTarget, viewportState)
                  Log.v { "Intercepted focus request for target='$focusTarget' success=$success" }
                  if (success) {
                    stateStore.setState("sys.focus_target_id", "")
                  }
                }
              }

              if (PerfFlags.optimizedUpdates) {
                try {
                  viewportState.applyChangedKeysFromBackground(allChanges)
                } catch (e: Exception) {
                  Log.e("Failed to apply data update", e)
                }
              } else {
                withContext(Dispatchers.Main) {
                  try {
                    viewportState.applyChangedKeys(allChanges)
                  } catch (e: Exception) {
                    Log.e("Failed to apply data update", e)
                  }
                }
              }
              val refetchIds = stateStore.resourcesToRefetchForChangedKeys(allChanges)
              if (refetchIds.isNotEmpty()) {
                withContext(Dispatchers.Main) {
                  fetchDeclarativeResources(
                    resourceIds = refetchIds,
                    stateStore = stateStore,
                    viewportState = viewportState,
                    scope = scope,
                    onStateChanged = onStateStoreChanged,
                  )
                }
              }
            }
          } finally {
            stateApplyMutex.unlock()
          }
          if (derivedPluginCalls.isNotEmpty()) {
            dispatchPluginCalls(derivedPluginCalls)
          }

          // B. Poll and process navigation commands
          val navCommands = router.pollNavigationCommands()
          if (navCommands.isNotEmpty()) {
            withContext(Dispatchers.Main) {
              for (cmd in navCommands) {
                handleNavigationCommand(cmd)
              }
            }
          }
        }
      } finally {
        mainHandler.removeCallbacks(mainDrainRunnable)
        mainDrainScheduled.set(false)
        stateStore.removeListener(listener)
      }
    }
  }

  // Intercept system back presses asynchronously.
  //
  // This used to go Kotlin -> evaluateScriptDirect -> JS -> Rust to reach
  // Router::pop. Now that a direct binding exists it calls it straight, which
  // takes script compilation and evaluation off the most latency-visible
  // gesture on the platform. Still hopped onto jsDispatcher, because the Router
  // is owned by the engine and stays thread-confined.
  val canPopLocation =
    remember(stateStore) {
      androidx.compose.runtime.mutableStateOf(RouterLocationRegistry.canPop(stateStore))
    }
  androidx.compose.runtime.DisposableEffect(stateStore) {
    val initialRoute = viewportState.currentRoute
    if (initialRoute.isNotEmpty()) {
      RouterLocationRegistry.seedRoute(stateStore, initialRoute)
    }
    val unsubscribe =
      RouterLocationRegistry.observeCanPop(stateStore) { canPop ->
        canPopLocation.value = canPop
      }
    onDispose { unsubscribe() }
  }
  BackHandler(enabled = canPopLocation.value || navigationStack.size > 1) {
    if (RouterLocationRegistry.pop(stateStore)) return@BackHandler
    scope.launch(jsDispatcher) {
      try {
        engine.getRouter().pop()
        // Wake the loop that polls the router, so the PopScreen it queued is applied.
        stateChangeChannel.trySend(Unit)
      } catch (e: Exception) {
        Log.w("System back: router.pop() failed: ${e.message}")
      }
    }
  }

  // Keyed on the active frame's path too: a ReplaceScreen swaps the top frame without changing
  // the stack's size, and must still report the new path.
  val activeFramePath = navigationStack.lastOrNull()?.path
  LaunchedEffect(navigationStack.size, activeFramePath) {
    if (activeFramePath != null) {
      onActivePathChanged(activeFramePath)
    }
  }

  LaunchedEffect(Unit) { syncSharedJsBundle(engine, context, scope) }

  val activeNamespace =
    navigationStack.lastOrNull()?.path?.takeIf { it.isNotEmpty() }
      ?: viewportState.currentRoute.takeIf { it.isNotEmpty() }
      ?: activePath.takeIf { it.isNotEmpty() }
      ?: "default_static"
  lifecycle.namespace = activeNamespace

  val script = viewportState.getScriptModule()
  LaunchedEffect(script, activeNamespace, viewportState.isTrusted) {
    Log.v { "Script module length = ${script.length}" }
    if (script.isNotEmpty()) {
      try {
        val resp =
          withContext(jsDispatcher) {
            engine.evaluateScriptModule(script, activeNamespace, viewportState.isTrusted)
          }
        if (resp.result.startsWith("Boa Exception:")) {
          Log.e("Failed to load companion script: ${resp.result}")
        } else {
          Log.v { "Loaded screen companion script module successfully." }
        }
        if (resp.pluginCallsList.isNotEmpty()) {
          dispatchPluginCalls(resp.pluginCallsList)
        }
      } catch (e: Exception) {
        Log.e("Failed to load companion script", e)
      }
    }
  }

  val rawVp = viewportState.getRawHandleOrZero()
  val sysDirStr =
    remember(stateStore, layoutVer, sysDirVersion) {
      stateStore.getState("sys.dir")?.trim()?.lowercase() ?: "ltr"
    }
  val rootLayoutDirection =
    if (sysDirStr == "rtl") {
      androidx.compose.ui.unit.LayoutDirection.Rtl
    } else {
      androidx.compose.ui.unit.LayoutDirection.Ltr
    }
  val rootLocaleList =
    remember(stateStore, rawVp, layoutVer, sysDirVersion) {
      val rootNode = if (rawVp != 0L) upbRoot(rawVp) else UpbNode(INVALID_NODE_HANDLE)
      val screenOrRootLang = if (rootNode.isValid) rootNode.languageTag(rawVp).trim() else ""
      val tag = screenOrRootLang.ifEmpty { stateStore.getState("sys.locale")?.trim().orEmpty() }
      if (tag.isNotEmpty()) {
        try {
          androidx.compose.ui.text.intl.LocaleList(tag)
        } catch (_: Exception) {
          null
        }
      } else {
        null
      }
    }

  CompositionLocalProvider(
    LocalViewportState provides viewportState,
    // Arena-backed node reads resolve handles against this pointer. Without it
    // they would see the 0L default, which every native read answers with a
    // default value.
    LocalViewportHandle provides rawVp,
    LocalViewportCoroutineScope provides scope,
    LocalActiveNamespace provides activeNamespace,
    LocalEngine provides engine,
    LocalLayoutDirection provides rootLayoutDirection,
    LocalAetherLocaleList provides rootLocaleList,
  ) {
    Theme(isDark = isDark) {
      Box(modifier = modifier, propagateMinConstraints = true) {
        val currentError = sandboxError
        if (currentError != null) {
          val retryAction = {
            scope.launch(jsDispatcher) {
              try {
                stateStore.setState("_error.sandbox", "")
                val retryCalls =
                  engine.runStateDerivationAndFlush(viewportState, activeNamespace).pluginCallsList
                if (retryCalls.isNotEmpty()) {
                  dispatchPluginCalls(retryCalls)
                }
              } catch (e: Exception) {
                Log.e("Failed to recover from sandbox error", e)
              }
            }
            Unit
          }
          // In a box of its own, so the host's minimum size is not forced onto it.
          Box { errorContent(currentError, retryAction) }
        } else if (navigationStack.isNotEmpty()) {
          val activeFrame = navigationStack.lastOrNull()
          // `shared_element_tag` is the web `view-transition-name`: elements carrying the same tag
          // on the outgoing and incoming screen morph into each other during the navigation
          // transition. `SharedTransitionLayout` is the Compose equivalent of the document-level
          // view transition; the scopes reach nodes through the composition locals below.
          SharedTransitionLayout {
            AnimatedContent(
              targetState = activeFrame,
              transitionSpec = {
                val frameTrans = targetState?.transition ?: initialState?.transition
                if (frameTrans == "fade") {
                  fadeIn(animationSpec = tween(150))
                    .togetherWith(fadeOut(animationSpec = tween(150)))
                } else if (frameTrans == "slide-left") {
                  // Authored forward slide. Same spec as the NavDirection.FORWARD
                  // branch below, so an explicit slide-left and an inferred forward
                  // navigation are indistinguishable on screen.
                  (slideInHorizontally(animationSpec = tween(300)) { fullWidth -> fullWidth } +
                      fadeIn(tween(300)))
                    .togetherWith(
                      slideOutHorizontally(animationSpec = tween(300)) { fullWidth ->
                        -fullWidth / 3
                      } + fadeOut(tween(300))
                    )
                } else if (frameTrans == "slide-right") {
                  // Authored backward slide, matching the NavDirection.BACKWARD branch.
                  (slideInHorizontally(animationSpec = tween(300)) { fullWidth -> -fullWidth / 3 } +
                      fadeIn(tween(300)))
                    .togetherWith(
                      slideOutHorizontally(animationSpec = tween(300)) { fullWidth -> fullWidth } +
                        fadeOut(tween(300))
                    )
                } else if (frameTrans == "zoom") {
                  (scaleIn(initialScale = 0.92f, animationSpec = tween(250)) + fadeIn(tween(250)))
                    .togetherWith(
                      scaleOut(targetScale = 0.92f, animationSpec = tween(250)) +
                        fadeOut(tween(250))
                    )
                } else if (frameTrans == "none") {
                  EnterTransition.None.togetherWith(ExitTransition.None)
                } else {
                  when (lastNavDirection) {
                    NavDirection.FORWARD -> {
                      (slideInHorizontally(animationSpec = tween(300)) { fullWidth -> fullWidth } +
                          fadeIn(tween(300)))
                        .togetherWith(
                          slideOutHorizontally(animationSpec = tween(300)) { fullWidth ->
                            -fullWidth / 3
                          } + fadeOut(tween(300))
                        )
                    }
                    NavDirection.BACKWARD -> {
                      (slideInHorizontally(animationSpec = tween(300)) { fullWidth ->
                          -fullWidth / 3
                        } + fadeIn(tween(300)))
                        .togetherWith(
                          slideOutHorizontally(animationSpec = tween(300)) { fullWidth ->
                            fullWidth
                          } + fadeOut(tween(300))
                        )
                    }
                    NavDirection.REPLACE -> {
                      fadeIn(animationSpec = tween(250))
                        .togetherWith(fadeOut(animationSpec = tween(250)))
                    }
                  }
                }
              },
              label = "ScreenTransition",
            ) { frame ->
              if (frame != null) {
                DisposableEffect(frame) {
                  onDispose {
                    frame.releaseRetained()
                    retainedFrames.remove(frame)
                  }
                }
                val retainedVp = frame.retainedViewportHandle
                val isRetainedFrame = retainedVp != 0L
                val frameVp =
                  if (isRetainedFrame) retainedVp else viewportState.getRawHandleOrZero()
                val frameLayoutVersion =
                  if (isRetainedFrame) 0 else viewportState.layoutVersion.intValue
                val foundRoot = upbFindById(frameVp, frame.rootNodeId)
                val rootNode = if (foundRoot.isValid) foundRoot else upbRoot(frameVp)
                if (rootNode.isValid) {
                  val surfaceId = frame.path
                  val renderStartNs =
                    remember(surfaceId, frameLayoutVersion) {
                      if (isRetainedFrame) {
                        System.nanoTime()
                      } else {
                        viewportState.consumeLayoutApplyStartNs() ?: System.nanoTime()
                      }
                    }
                  if (!isRetainedFrame) {
                    frame.layoutBytes = viewportState.currentLayoutBytes ?: frame.layoutBytes
                    SideEffect {
                      RenderTelemetry.begin(
                        surfaceId,
                        startNanoTime = renderStartNs,
                        overwrite = false,
                      )
                    }
                    LaunchedEffect(frame.path, frameLayoutVersion) {
                      RenderTelemetry.complete(surfaceId, success = true)
                    }
                  }
                  // Keyed on the scheme too: a light/dark switch remounts the screen so every
                  // memoized color, painter, and flat paint list re-resolves against the new tokens
                  // (many render paths cache resolved colors and skip recomposition otherwise).
                  key(frame.path, frameLayoutVersion, isDark) {
                    // Inside key(frame.path), so each screen gets its own dedupe set
                    // and concurrency budget for eager prefetch.
                    val prefetchCoordinator = remember { PrefetchCoordinator() }
                    val frameBoundsRoot = remember { BoundsRoot() }
                    val agentToolSession =
                      if (!isRetainedFrame && !McpAppGuestRegistry.isGuest(stateStore)) {
                        // The shown screen's agent tools (`useTool`), for AppFunctions or an in-app
                        // agent (`AgentTools`).
                        val agentContext = LocalContext.current
                        rememberAgentToolSession(
                          viewportState = viewportState,
                          stateStore = stateStore,
                          layoutVersion = frameLayoutVersion,
                          dispatch = { action, key ->
                            handleProtoAction(
                              action = action,
                              stateStore = stateStore,
                              scope = scope,
                              navigationListener = navigationListener,
                              layoutCache = layoutCache,
                              namespace = activeNamespace,
                              context = agentContext,
                              onStateChanged = onStateStoreChanged,
                              viewportState = viewportState,
                              currentPath = frame.path,
                              actionKey = key,
                              userInitiated = false,
                            )
                          },
                          onStateChanged = onStateStoreChanged,
                        )
                      } else {
                        null
                      }
                    CompositionLocalProvider(
                      LocalViewportHandle provides frameVp,
                      LocalViewportRuntime provides viewportState.runtimeScope,
                      LocalActivePath provides frame.path,
                      LocalOnStateStoreChanged provides onStateStoreChanged,
                      LocalAgentToolSession provides agentToolSession,
                      LocalRunActionEnv provides
                        remember(stateStore, layoutCache, navigationListener) {
                          RunActionEnv(stateStore, layoutCache, navigationListener)
                        },
                      LocalPrefetchCoordinator provides prefetchCoordinator,
                      LocalSharedTransitionScope provides this@SharedTransitionLayout,
                      LocalAnimatedVisibilityScope provides this@AnimatedContent,
                      // The viewport root is the bounds root of `BOUNDS_ORIGIN_ROOT` tracks
                      // (§17.7).
                      LocalBoundsRoot provides frameBoundsRoot,
                      LocalBoundsAncestorOffset provides null,
                    ) {
                      // The page canvas, like the web `color_scheme` layer on <body>: a layout
                      // without its own background shows the scheme's, not the host surface.
                      val canvas =
                        Modifier.background(Theme.colorScheme.background)
                          .then(frameBoundsRoot.modifier)
                      WithFixedFrame(rootNode, frameVp, viewportState, canvas) { screenModifier ->
                        RenderComposeNodeSingle(
                          node = rootNode,
                          viewportState = viewportState,
                          stateStore = stateStore,
                          layoutCache = layoutCache,
                          modifier = screenModifier,
                          navigationListener = navigationListener,
                        )
                      }
                    }
                  }
                }
              }
            }
          }
        } else {
          val rootNodeId = viewportState.getRootNodeId()
          if (rootNodeId == null) {
            Box(
              modifier = Modifier.fillMaxSize().padding(24.dp),
              contentAlignment = androidx.compose.ui.Alignment.Center,
            ) {
              androidx.compose.foundation.layout.Column(
                horizontalAlignment = androidx.compose.ui.Alignment.CenterHorizontally
              ) {
                Text(
                  if (RuntimeEnv.debuggable) {
                    "AetherUX Layout Tree not loaded (root node is null)"
                  } else {
                    "This content could not be displayed."
                  },
                  fontSize = 16.sp,
                  color = androidx.compose.ui.graphics.Color(0xFFE11D48),
                  style =
                    androidx.compose.ui.text.TextStyle(
                      fontWeight = androidx.compose.ui.text.font.FontWeight.Bold
                    ),
                  textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
                androidx.compose.foundation.layout.Spacer(
                  modifier = androidx.compose.ui.Modifier.height(12.dp)
                )
                // Developer detail only: it names the layout host and tells the reader to
                // run adb, neither of which belongs on an end user's screen.
                if (RuntimeEnv.debuggable) {
                  Text(
                    "Cause:\nThe server network payload was received, but failed to parse into a " +
                      "valid UIScreen tree.\n\nRoute check: verify the configured layout host " +
                      "serves the requested route.\nLogcat: run `adb logcat -s AetherUX` to see " +
                      "FFI errors.",
                    fontSize = 12.sp,
                    color = androidx.compose.ui.graphics.Color(0xFF475569),
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                  )
                }
              }
            }
          } else {
            val frameVp = viewportState.getRawHandleOrZero()
            val rootNode = upbFindById(frameVp, rootNodeId)
            if (rootNode.isValid) {
              val surfaceId = rootNodeId
              val renderStartNs =
                remember(surfaceId, viewportState.layoutVersion.intValue) {
                  viewportState.consumeLayoutApplyStartNs() ?: System.nanoTime()
                }
              SideEffect {
                RenderTelemetry.begin(surfaceId, startNanoTime = renderStartNs, overwrite = false)
              }
              LaunchedEffect(rootNodeId, viewportState.layoutVersion.intValue) {
                RenderTelemetry.complete(surfaceId, success = true)
              }
              val rootSlotKey: Any =
                if (PerfFlags.optimizedUpdates) rootNode.nodeTypeVal(frameVp) else rootNodeId
              // See the navigation-stack branch: a scheme switch or layout replacement remounts the
              // screen so memoized colors, painters, and flat paint lists re-resolve against the
              // new generation.
              key(rootSlotKey, viewportState.layoutVersion.intValue, isDark) {
                val rootBoundsRoot = remember { BoundsRoot() }
                val agentToolSession =
                  if (!McpAppGuestRegistry.isGuest(stateStore)) {
                    val agentContext = LocalContext.current
                    rememberAgentToolSession(
                      viewportState = viewportState,
                      stateStore = stateStore,
                      layoutVersion = viewportState.layoutVersion.intValue,
                      dispatch = { action, key ->
                        handleProtoAction(
                          action = action,
                          stateStore = stateStore,
                          scope = scope,
                          navigationListener = navigationListener,
                          layoutCache = layoutCache,
                          namespace = activeNamespace,
                          context = agentContext,
                          onStateChanged = onStateStoreChanged,
                          viewportState = viewportState,
                          currentPath = activePath,
                          actionKey = key,
                          userInitiated = false,
                        )
                      },
                      onStateChanged = onStateStoreChanged,
                    )
                  } else {
                    null
                  }
                CompositionLocalProvider(
                  LocalActivePath provides activePath,
                  LocalOnStateStoreChanged provides onStateStoreChanged,
                  LocalAgentToolSession provides agentToolSession,
                  LocalRunActionEnv provides
                    remember(stateStore, layoutCache, navigationListener) {
                      RunActionEnv(stateStore, layoutCache, navigationListener)
                    },
                  // The viewport root is the bounds root of `BOUNDS_ORIGIN_ROOT` tracks (§17.7).
                  LocalBoundsRoot provides rootBoundsRoot,
                  LocalBoundsAncestorOffset provides null,
                ) {
                  RenderComposeNode(
                    node = rootNode,
                    viewportState = viewportState,
                    stateStore = stateStore,
                    layoutCache = layoutCache,
                    modifier =
                    Modifier.background(Theme.colorScheme.background)
                      .then(rootBoundsRoot.modifier),
                    navigationListener = navigationListener,
                  )
                }
              }
            }
          }
        }
        // The overlays are children of the same box as the screen and fill what the host may take
        // (`fillMaxSize` inside each), not what the screen happens to occupy: a host that wraps a
        // short screen grows to show the whole notice while it is up.
        val untrustedDlg = viewportState.untrustedDialog.value
        if (untrustedDlg != null) {
          UntrustedDialogOverlay(dialog = untrustedDlg) {
            viewportState.untrustedDialog.value = null
          }
        }
        // Picture-in-picture shows only the session owner's surface (STATE_SEMANTICS.md §23).
        PipOverlay()
      }
    }
  }
}

/**
 * Exposes a standalone card renderer (Pattern A) to mount individual server-driven UINode layouts
 * inside standard native lists (like Jetpack Compose LazyColumn or Row items).
 */
@Composable
fun CardView(
  node: UpbNode,
  stateStore: StateStore,
  viewportState: AetherHostState? = null,
  modifier: Modifier = Modifier,
  layoutCache: LayoutCache? = null,
  navigationListener: NavigationListener? = null,
) {
  val ownedViewport = if (viewportState == null) remember { AetherHostState() } else null
  if (ownedViewport != null) {
    DisposableEffect(ownedViewport) { onDispose { ownedViewport.close() } }
  }
  val effectiveViewportState = viewportState ?: ownedViewport!!
  Theme(isDark = effectiveViewportState.isDarkScheme(isSystemInDarkTheme())) {
    RenderComposeNode(
      node = node,
      viewportState = effectiveViewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      modifier = modifier,
      navigationListener = navigationListener,
    )
  }
}

val LocalActiveNamespace = staticCompositionLocalOf<String> { "default" }
val LocalActivePath = staticCompositionLocalOf<String> { "" }

/**
 * Text colour from the nearest hovered/pressed ancestor's typed `hover_style` / `active_style`
 * (`text_style.color`). [ownerId] is the node the colour was resolved for, so that node's own TEXT
 * builder treats it as an override of its base colour, while descendants only use it when they have
 * no colour of their own (CSS inheritance).
 */
data class InteractionTextColor(val ownerId: String, val color: Color)

val LocalInteractionTextColor = compositionLocalOf<InteractionTextColor?> { null }

/**
 * Scopes for `shared_element_tag` (web: `view-transition-name`). The screen-level
 * `SharedTransitionLayout` wrapping the navigation `AnimatedContent` provides both; a node whose
 * typed `shared_element_tag` is set attaches `Modifier.sharedElement` keyed by that tag. Outside a
 * screen transition (either local `null`) the tag is a no-op.
 */
val LocalSharedTransitionScope = staticCompositionLocalOf<SharedTransitionScope?> { null }
val LocalAnimatedVisibilityScope = staticCompositionLocalOf<AnimatedVisibilityScope?> { null }

data class ScreenData(val prefetchDefault: String = "none", val mode: String = "screen")

val LocalScreenData = staticCompositionLocalOf { ScreenData() }

val LocalNestingDepth = staticCompositionLocalOf { 0 }

val LocalEngine = staticCompositionLocalOf<AotEngine?> { null }

/**
 * Observer of node render-scope (re)compositions, for tests that assert how much of a screen a
 * state change recomposes. Invoked from a [SideEffect] in [RenderComposeNodeInternal], so it fires
 * once per *applied* composition of that node, never for a skipped one. `null` in production.
 */
val LocalRecompositionProbe = staticCompositionLocalOf<((UpbNode) -> Unit)?> { null }

internal val LocalViewportCoroutineScope = staticCompositionLocalOf<CoroutineScope?> { null }

/**
 * Whether the system asks for high contrast: `UiModeManager.getContrast()` (API 34+) at or above
 * 0.5, the "high" step of the system contrast setting, observed through its change listener. Below
 * API 34 there is no public signal (high-text-contrast is a hidden setting), so this is `false`.
 */
@Composable
internal fun rememberSystemHighContrast(): Boolean {
  if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
    return false
  }
  val context = LocalContext.current
  val uiModeManager =
    remember(context) { context.getSystemService(android.app.UiModeManager::class.java) }
      ?: return false
  var contrast by
    remember(uiModeManager) { androidx.compose.runtime.mutableFloatStateOf(uiModeManager.contrast) }
  DisposableEffect(uiModeManager) {
    val listener = android.app.UiModeManager.ContrastChangeListener { contrast = it }
    uiModeManager.addContrastChangeListener(context.mainExecutor, listener)
    onDispose { uiModeManager.removeContrastChangeListener(listener) }
  }
  return contrast >= HIGH_CONTRAST_THRESHOLD
}

/** `UiModeManager.getContrast()` value from which the system contrast counts as high. */
private const val HIGH_CONTRAST_THRESHOLD = 0.5f

fun resolveThemeColor(
  colorStr: String,
  viewportState: AetherHostState,
  fallbackColors: ColorScheme? = null,
  isDark: Boolean = false,
): Color {
  val clean = colorStr.trim()
  if (clean.startsWith("var(")) {
    val inner = clean.removePrefix("var(").removeSuffix(")").trim()
    val commaIdx = inner.indexOf(',')
    val varName = if (commaIdx >= 0) inner.substring(0, commaIdx).trim() else inner
    val fallbackStr =
      if (commaIdx >= 0) inner.substring(commaIdx + 1).trim().takeIf { it.isNotEmpty() } else null

    val resolved = resolveTokenKeyToColor(varName, viewportState, fallbackColors, isDark = isDark)
    if (resolved != null && resolved != Color.Unspecified) {
      return resolved
    }
    if (fallbackStr != null) {
      return resolveThemeColor(fallbackStr, viewportState, fallbackColors, isDark = isDark)
    }
    return Color.Unspecified
  }
  return parseColor(clean)
}

@Composable
fun resolveThemeColor(colorStr: String): Color {
  return resolveThemeColor(
    colorStr,
    LocalViewportState.current,
    Theme.colorScheme,
    isDark = Theme.isDark,
  )
}

private tailrec fun <T : Any> Context.findOwner(clazz: Class<T>): T? {
  if (clazz.isInstance(this)) {
    @Suppress("UNCHECKED_CAST")
    return this as T
  }
  if (this is ContextWrapper) {
    return baseContext.findOwner(clazz)
  }
  return null
}

class AetherHostView
@JvmOverloads
constructor(context: Context, attrs: android.util.AttributeSet? = null, defStyleAttr: Int = 0) :
  FrameLayout(context, attrs, defStyleAttr) {
  private val composeView = ComposeView(context)

  init {
    addView(
      composeView,
      ViewGroup.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.MATCH_PARENT,
      ),
    )
    composeView.setViewCompositionStrategy(
      ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed
    )

    // Extract and bind lifecycle owners
    context.findOwner(LifecycleOwner::class.java)?.let { composeView.setViewTreeLifecycleOwner(it) }
    context.findOwner(ViewModelStoreOwner::class.java)?.let {
      composeView.setViewTreeViewModelStoreOwner(it)
    }
    context.findOwner(SavedStateRegistryOwner::class.java)?.let {
      composeView.setViewTreeSavedStateRegistryOwner(it)
    }
  }

  /**
   * Shows [viewportState] in this view. [navigationListener] receives the surface's navigation
   * requests (null: the surface keeps its own history), and [onError] its load and render errors.
   */
  @JvmOverloads
  fun mountLayout(
    viewportState: AetherHostState,
    stateStore: StateStore,
    navigationListener: NavigationListener? = null,
    onError: (ViewportError) -> Unit = {},
  ) {
    composeView.setContent {
      AetherHost(
        viewportState = viewportState,
        stateStore = stateStore,
        navigationListener = navigationListener,
        onError = onError,
      )
    }
  }

  /**
   * Disposes the composition now, for a host that drops this view before its lifecycle ends. Call
   * before closing the [AetherHostState] and [StateStore] it shows.
   */
  fun dispose() {
    composeView.disposeComposition()
  }
}

internal object SecurityConstants {
  const val MAX_RECURSION_DEPTH_UNTRUSTED = 3
  /**
   * Ceiling on nested command dispatch for trusted routes: a command at a depth above this is
   * refused. The same bound as iOS (`SecurityConstants.maxRecursionDepthTrusted`).
   */
  const val MAX_RECURSION_DEPTH_TRUSTED = 16
  const val MAX_ACTION_BATCH_TRUSTED = 64
  const val MAX_ACTION_BATCH_UNTRUSTED = 8
  const val MIN_DELAY_MS_UNTRUSTED = 50L
  /** Upper bound on a DELAYED command's sleep so a layout cannot park a coroutine indefinitely. */
  const val MAX_SLEEP_MS_UNTRUSTED = 10_000L
  const val MAX_SLEEP_MS_TRUSTED = 30_000L
  const val SANDBOX_PREFIX = "sandbox."
  /**
   * Longest text (UTF-16 code units) an untrusted route may write to the clipboard; a longer write
   * is refused, not truncated (STATE_SEMANTICS.md §6).
   */
  const val MAX_CLIPBOARD_CHARS_UNTRUSTED = 10_000
  const val MAX_CLIPBOARD_SIZE = 10_000
}

/**
 * URL schemes that must never be navigated to from a layout, regardless of trust level. Shared by
 * the proto NAVIGATE command and the Boa `router.push` plugin bridge so both entry points enforce
 * the same rule.
 */
private fun syncSharedJsBundle(
  engine: AotEngine,
  context: Context,
  scope: kotlinx.coroutines.CoroutineScope,
) {
  scope.launch(kotlinx.coroutines.Dispatchers.IO) {
    try {
      val assetCode = context.assets.open("shared_bundle.js").bufferedReader().use { it.readText() }
      withContext(jsDispatcher) { engine.loadJsBundle(assetCode) }
    } catch (e: Exception) {
      Log.v { "Static shared_bundle.js not found in assets: ${e.message}" }
    }
  }
}
