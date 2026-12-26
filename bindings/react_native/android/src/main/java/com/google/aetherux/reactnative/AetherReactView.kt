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

package com.google.aetherux.reactnative

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.widget.FrameLayout
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.ResolvedRoute
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHostView
import com.google.aetherux.render.applyResolvedRoute
import java.net.URI
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import org.json.JSONObject

/**
 * One Aether surface inside a React Native screen: the SDK's [AetherHostView] plus the state,
 * host-call, and navigation wiring the `<AetherHost>` props describe.
 *
 * Free of React Native types so it compiles and is tested against the SDK alone; the view manager
 * (`AetherHostManager`) maps props and events onto it. Every method runs on the main thread.
 */
class AetherReactView(context: Context) : FrameLayout(context) {

  /** Events the surface sends to JavaScript. Called on the main thread. */
  interface Listener {
    fun onStateChange(key: String, value: String)

    fun onHostCall(name: String, args: Map<String, String>)

    fun onNavigate(url: String, replace: Boolean)

    fun onLoadError(message: String)
  }

  var listener: Listener? = null

  private val main = Handler(Looper.getMainLooper())
  private val loader: ExecutorService = Executors.newSingleThreadExecutor()
  private val content = AetherHostView(context)
  /** The surface's state store. */
  val stateStore = StateStore()
  private val viewportState = AetherHostState()

  private var source = ""
  private var sourceOrigin: String? = null
  private var currentUrl = ""
  private var trusted = false
  private var interceptNavigation = false
  private var watchKeys: Set<String> = emptySet()
  internal var hostFunctions: Set<String> = emptySet()
    private set
  internal val isCurrentRouteTrusted: Boolean
    get() = viewportState.isTrusted
  internal val currentLoadedUrl: String
    get() = currentUrl
  internal val currentRouteName: String
    get() = viewportState.currentRoute

  /** The last value written from JavaScript per key, so the write's own echo isn't reported. */
  private val written = HashMap<String, String>()
  private var loadGeneration = 0
  private var applyingRoute = false
  private var closed = false

  private val stateListener =
    object : StateStore.StateChangeListener {
      // May be called off the main thread.
      override fun onStateChanged(key: String, value: String) {
        if (Looper.myLooper() == Looper.getMainLooper() && applyingRoute && key in written) {
          return
        }
        main.post {
          if (!closed && key in watchKeys && written[key] != value) {
            listener?.onStateChange(key, value)
          }
        }
      }
    }

  internal val navigation: NavigationListener =
    object : NavigationListener {
      override fun handlesRouteNavigation(): Boolean = true

      override fun onNavigate(url: String, replace: Boolean) {
        main.post {
          if (closed) return@post
          if (interceptNavigation) {
            listener?.onNavigate(url, replace)
          } else {
            load(resolveAgainst(currentUrl, url))
          }
        }
      }
    }

  init {
    addView(content, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
    stateStore.registerListener(stateListener)
    content.mountLayout(viewportState, stateStore, navigation) { error ->
      main.post { if (!closed) listener?.onLoadError(error.message) }
    }
    HostCalls.attach(this)
  }

  /** Shows the route at [url], an absolute URL. */
  fun setSource(url: String) {
    if (url == source) return
    source = url
    sourceOrigin = originOf(url)
    load(url)
  }

  /**
   * Whether a route the app's own server marks trusted may run trusted. False confines every
   * route to the sandbox. Takes effect on the next load.
   */
  fun setTrusted(value: Boolean) {
    if (value == trusted) return
    trusted = value
    if (source.isNotEmpty()) load(currentUrl.ifEmpty { source })
  }

  /** Writes the keys of [json] (a string-to-string object) whose values changed. */
  fun setStateJson(json: String) {
    val state = parseStringMap(json) ?: return
    written.keys.retainAll(state.keys)
    for ((key, value) in state) {
      if (written[key] == value) continue
      written[key] = value
      stateStore.setState(key, value)
    }
  }

  fun setWatchKeys(keys: List<String>) {
    watchKeys = keys.toSet()
  }

  fun setHostFunctions(names: List<String>) {
    val next = names.toSet()
    if (next == hostFunctions) return
    val previous = hostFunctions
    hostFunctions = next
    HostCalls.update(previous, next)
  }

  /** True: navigation requests go to [Listener.onNavigate]. False: the surface loads them. */
  fun setInterceptNavigation(value: Boolean) {
    interceptNavigation = value
  }

  /** Whether this view's surface dispatched a call made from [store]. */
  internal fun owns(store: StateStore?): Boolean = store === stateStore

  internal fun dispatchHostCall(name: String, args: Map<String, String>) {
    if (!closed && name in hostFunctions) listener?.onHostCall(name, args)
  }

  /** Releases the surface. The view can't be used afterwards. */
  fun close() {
    if (closed) return
    closed = true
    loadGeneration++
    HostCalls.detach(this)
    stateStore.removeListener(stateListener)
    content.dispose()
    loader.shutdownNow()
    viewportState.close()
    stateStore.close()
  }

  private fun load(url: String) {
    val generation = ++loadGeneration
    if (url.isBlank()) return
    val pinnedOrigin = sourceOrigin
    val effectiveTrust = trusted && pinnedOrigin != null && pinnedOrigin == originOf(url)
    loader.execute {
      // Trust is pinned to the host-configured `source` origin and gated on the final post-redirect
      // response origin matching it (`RouteResolver.fetch` verifies `sameOrigin(conn.url, appBase)`).
      // Pass `inSession = !effectiveTrust` so untrusted / cross-origin loads never fall back to
      // `RuntimeEnv.baseUrl` or attach `Auth` credentials even for `auth_origins`.
      val route =
        try {
          RouteResolver.fetch(
            url,
            if (effectiveTrust) pinnedOrigin else null,
            null,
            inSession = !effectiveTrust,
          )
        } catch (e: Exception) {
          null
        }
      main.post {
        if (closed || generation != loadGeneration) return@post
        if (route == null) {
          listener?.onLoadError("Could not load $url")
          return@post
        }
        currentUrl = route.finalUrl ?: url
        applyingRoute = true
        try {
          applyResolvedRoute(
            if (effectiveTrust) route else untrusted(route),
            viewportState,
            stateStore,
          )
          reapplyWrittenState()
        } finally {
          applyingRoute = false
        }
      }
    }
  }

  private fun reapplyWrittenState() {
    for ((key, value) in written) {
      if (stateStore.getState(key) != value) {
        stateStore.setState(key, value)
      }
    }
  }

  /**
   * Routes `Aether.host(...)` calls to the view whose surface made them. The SDK's registry is
   * process-wide and keyed by name, so each name is registered once while any view lists it.
   * Main thread only, except the registered handlers, which hop to it.
   */
  internal object HostCalls {
    private val views = LinkedHashSet<AetherReactView>()
    private val counts = HashMap<String, Int>()

    fun attach(view: AetherReactView) {
      views.add(view)
    }

    fun detach(view: AetherReactView) {
      views.remove(view)
      update(view.hostFunctions, emptySet())
    }

    fun update(previous: Set<String>, next: Set<String>) {
      for (name in next - previous) {
        val count = counts[name] ?: 0
        counts[name] = count + 1
        if (count == 0) register(name)
      }
      for (name in previous - next) {
        val count = (counts[name] ?: 0) - 1
        if (count <= 0) {
          counts.remove(name)
          HostFunctionRegistry.unregister(name)
        } else {
          counts[name] = count
        }
      }
    }

    private fun register(name: String) {
      val main = Handler(Looper.getMainLooper())
      // Not callable from untrusted routes: a host call runs app code with app privileges.
      HostFunctionRegistry.register(name) { call ->
        val store = call.stateStore
        val args = call.args
        main.post { views.firstOrNull { it.owns(store) }?.dispatchHostCall(name, args) }
        null
      }
    }
  }

  companion object {
    internal fun parseStringMap(json: String): Map<String, String>? =
      try {
        val obj = JSONObject(json)
        val out = LinkedHashMap<String, String>()
        for (key in obj.keys()) out[key] = obj.optString(key)
        out
      } catch (e: org.json.JSONException) {
        null
      }

    internal fun resolveAgainst(base: String, url: String): String =
      try {
        if (base.isEmpty()) url else URI(base).resolve(url).toString()
      } catch (e: IllegalArgumentException) {
        url
      }

    internal fun originOf(url: String): String? =
      try {
        val uri = URI(url.trim())
        val scheme = uri.scheme?.lowercase()
        val host = uri.host?.lowercase()
        if (
          (scheme != "http" && scheme != "https") ||
            uri.userInfo != null ||
            host == null ||
            host.isEmpty()
        ) {
          null
        } else {
          val port =
            when {
              uri.port != -1 -> uri.port
              scheme == "https" -> 443
              else -> 80
            }
          val hostPart = if (':' in host && !host.startsWith("[")) "[$host]" else host
          "$scheme://$hostPart:$port"
        }
      } catch (_: Exception) {
        null
      }

    private fun untrusted(route: ResolvedRoute): ResolvedRoute =
      if (!route.isTrusted) {
        route
      } else {
        ResolvedRoute(
          path = route.path,
          routeKey = route.routeKey,
          layoutBytes = route.layoutBytes,
          isTrusted = false,
          allowedRpc = route.allowedRpc,
          source = route.source,
          serverToken = route.serverToken,
          finalUrl = route.finalUrl,
        )
      }
  }
}
