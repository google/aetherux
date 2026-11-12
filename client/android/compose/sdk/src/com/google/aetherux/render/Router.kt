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

import androidx.annotation.Keep

/**
 * High-performance JNI Router wrapper.
 *
 * The `Long` is a generation-tagged handle into a native side table, not a heap address; a stale
 * handle resolves to nothing instead of dereferencing freed memory.
 *
 * Each `AotEngine.getRouter()` installs one table entry, so this is [AutoCloseable] and the owning
 * engine closes it. Previously `destroy()` was a no-op and nothing ever released the native `Arc`,
 * so the router and every route template it held were immortal.
 */
class Router(
  private val nativeHandle: Long,
  private val parentEngine: AotEngine, // Retain parent to prevent GC drop while router is active
) : AutoCloseable {

  private var closed = false

  private fun getRawHandle(): Long = nativeHandle

  /** Compatibility alias for explicit disposal. */
  fun destroy() {
    close()
  }

  @Synchronized
  override fun close() {
    if (closed) return
    closed = true
    nativeDestroy(nativeHandle)
  }

  /** Polls pending navigation commands from the Rust router. */
  fun pollNavigationCommands(): List<ShellNavigationCommand> {
    val handle = getRawHandle()
    try {
      val bytes = nativePollNavigationCommands(handle)
      if (bytes.isEmpty()) return emptyList()

      val payload = ClientNavigationPayload.parseFrom(bytes)
      val list = ArrayList<ShellNavigationCommand>(payload.commandsCount)
      for (protoCmd in payload.commandsList) {
        val type = protoCmd.type
        val path = protoCmd.path
        val cmd =
          when (type) {
            // `layoutBytes` is a proto bytes field. It used to arrive
            // base64'd in params["layout_base64"], which cost a 33%
            // larger payload plus a String and a decode pass per
            // navigation.
            "ReplaceScreen" ->
              ShellNavigationCommand.ReplaceScreen(
                path,
                protoCmd.layoutBytes,
                transitionToken(protoCmd.transition),
              )
            "PushScreen" ->
              ShellNavigationCommand.PushScreen(
                path,
                protoCmd.layoutBytes,
                transitionToken(protoCmd.transition),
              )
            "PopScreen" -> ShellNavigationCommand.PopScreen
            "ReloadScreen" -> ShellNavigationCommand.ReloadScreen(path)
            "RefreshViewport" -> ShellNavigationCommand.RefreshViewport(path)
            else -> throw IllegalArgumentException("Unknown navigation command type: $type")
          }
        list.add(cmd)
      }
      return list
    } finally {
      // Keep the parent engine alive while running this FFI call
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Trust of the templates registered with one, by path: what a screen pushed from that template
   * runs under. A template registered without trust (or by the core itself) runs untrusted.
   */
  private val registeredTrust =
    java.util.concurrent.ConcurrentHashMap<String, UiViewportState.RouteTrust>()

  /**
   * Registers a pre-compiled layout template for a path, with the [trust] a screen pushed from it
   * runs under: the trust of the layout that declares it, for a `<Route>` inside a screen. Without
   * [trust], screens pushed from it run untrusted.
   */
  fun registerRoute(
    path: String,
    layoutBytes: ByteArray,
    trust: UiViewportState.RouteTrust? = null,
  ) {
    val handle = getRawHandle()
    try {
      nativeRegisterRoute(handle, path, layoutBytes)
      if (trust != null) registeredTrust[path] = trust else registeredTrust.remove(path)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /** The trust [registerRoute] gave [path]'s template, or null (untrusted). */
  internal fun registeredTrust(path: String): UiViewportState.RouteTrust? = registeredTrust[path]

  /**
   * Pushes a new route onto the backstack.
   *
   * [transition] travels as the proto enum number, so UNSPECIFIED (0) keeps the existing "let the
   * platform pick" behaviour for callers that omit it.
   */
  fun push(
    path: String,
    params: List<RouteParam>,
    transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
  ) {
    val flatParams =
      Array(params.size * 2) { i ->
        val idx = i / 2
        if (i % 2 == 0) params[idx].key else params[idx].value
      }
    val handle = getRawHandle()
    try {
      nativePush(handle, path, flatParams, transition.number)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Replaces the top of the backstack instead of growing it.
   *
   * The `replace: true` counterpart to [push]; same argument shape, same transition semantics.
   */
  fun replace(
    path: String,
    params: List<RouteParam>,
    transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
  ) {
    val flatParams =
      Array(params.size * 2) { i ->
        val idx = i / 2
        if (i % 2 == 0) params[idx].key else params[idx].value
      }
    val handle = getRawHandle()
    try {
      nativeReplace(handle, path, flatParams, transition.number)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Pops the top of the backstack.
   *
   * Popping the root screen is not an error the caller can act on - a user pressing back on the
   * first screen is ordinary - so this reports nothing.
   */
  fun pop() {
    val handle = getRawHandle()
    try {
      nativePop(handle)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /** Bootstraps the router with an initial route. */
  fun bootstrapNavigation(initialRoute: String) {
    val handle = getRawHandle()
    try {
      nativeBootstrapNavigation(handle, initialRoute)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /** Whether [push] can navigate to [path] without the shell resolving it first. */
  fun hasRoute(path: String): Boolean {
    val handle = getRawHandle()
    try {
      return nativeHasRoute(handle, path)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Records [path], the screen already showing, as the root of an empty back stack, so popping the
   * first pushed screen returns to it. A no-op once the stack has a frame.
   */
  fun seedRoot(path: String) {
    val handle = getRawHandle()
    try {
      nativeSeedRoot(handle, path)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /**
   * Pushes (or, with [replace], replaces the top with) [path] showing [layoutBytes], the layout the
   * shell resolved for it, under [trust]. Returns whether the navigation was queued. The core keeps
   * the layout as [path]'s template, so [trust] is kept with it, as [registerRoute] keeps it: a
   * later visit from the template runs under the trust the route was resolved with.
   */
  fun pushLayout(
    path: String,
    layoutBytes: ByteArray,
    transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
    replace: Boolean = false,
    trust: UiViewportState.RouteTrust? = null,
  ): Boolean {
    val handle = getRawHandle()
    try {
      if (trust != null) registeredTrust[path] = trust else registeredTrust.remove(path)
      return nativePushLayout(handle, path, layoutBytes, emptyArray(), transition.number, replace)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  /** Reloads the current route. */
  fun reload() {
    val handle = getRawHandle()
    try {
      nativeReload(handle)
    } finally {
      JniSafe.reachabilityFence(parentEngine)
      JniSafe.reachabilityFence(this)
    }
  }

  companion object {
    init {
      JniSafe.ensureClassRegistered("com/google/aetherux/render/Router", Router::class.java)
    }

    // Plain native: serializes an unbounded command list into a fresh
    // byte[]. Was @FastNative.
    @JvmStatic @Keep private external fun nativePollNavigationCommands(handle: Long): ByteArray

    // Plain native: copies and retains an entire layout blob.
    @JvmStatic
    @Keep
    private external fun nativeRegisterRoute(handle: Long, path: String, layoutBytes: ByteArray)

    // Plain native: marshals a String[] and can enqueue a whole screen's
    // layout bytes.
    @JvmStatic
    @Keep
    private external fun nativePush(
      handle: Long,
      path: String,
      flatParams: Array<String>,
      transition: Int,
    )

    // Same shape and the same reasoning as nativePush.
    @JvmStatic
    @Keep
    private external fun nativeReplace(
      handle: Long,
      path: String,
      flatParams: Array<String>,
      transition: Int,
    )

    // Plain native: nativePop takes the back stack, the forward stack and
    // the command queue; nativeReload takes the back stack and the command
    // queue. Neither may be fast, because a fast native skips the managed
    // to native thread state transition, so ART still counts the thread
    // runnable and must suspend it at a safepoint it cannot reach while
    // parked on a Rust mutex.
    @JvmStatic @Keep private external fun nativePop(handle: Long)

    @JvmStatic @Keep private external fun nativeReload(handle: Long)

    // Plain native: resolves and pushes the initial route, which can throw.
    @JvmStatic
    @Keep
    private external fun nativeBootstrapNavigation(handle: Long, initialRoute: String)

    // Plain native: takes the route-template mutex.
    @JvmStatic @Keep private external fun nativeHasRoute(handle: Long, path: String): Boolean

    // Plain native: takes the back-stack mutex.
    @JvmStatic @Keep private external fun nativeSeedRoot(handle: Long, path: String)

    // Plain native: copies the layout and enqueues the screen, like nativePush.
    @JvmStatic
    @Keep
    private external fun nativePushLayout(
      handle: Long,
      path: String,
      layoutBytes: ByteArray,
      flatParams: Array<String>,
      transition: Int,
      replace: Boolean,
    ): Boolean

    // Plain native: releasing the slot takes the handle table's allocator
    // mutex and hands back the last Arc, so Drop for the whole router graph
    // runs here -- the same reason AotEngine.nativeDestroy is a plain
    // native. Destructors in that graph release GlobalRefs, and
    // DeleteGlobalRef is a JNI call.
    @JvmStatic @Keep private external fun nativeDestroy(handle: Long)
  }
}

/**
 * Maps the typed [ScreenTransition] onto the token string the animation selector in
 * `UiViewportCanvas` compares against.
 *
 * Returns `null` for UNSPECIFIED, which is how `ShellNavigationCommand` has always spelled "let the
 * platform pick a direction-inferred transition".
 */
private fun transitionToken(t: ScreenTransition): String? =
  when (t) {
    ScreenTransition.SCREEN_TRANSITION_FADE -> "fade"
    ScreenTransition.SCREEN_TRANSITION_SLIDE_LEFT -> "slide-left"
    ScreenTransition.SCREEN_TRANSITION_SLIDE_RIGHT -> "slide-right"
    ScreenTransition.SCREEN_TRANSITION_ZOOM -> "zoom"
    ScreenTransition.SCREEN_TRANSITION_NONE -> "none"
    else -> null
  }

/**
 * Inverse of [transitionToken]: maps a token string supplied by script onto the typed
 * [ScreenTransition].
 *
 * Unknown tokens - including the empty string emitted when a caller omits the option - fall through
 * to UNSPECIFIED, which preserves the direction-inferred default. Matching is exact and
 * case-sensitive; the token vocabulary is generated, not typed by hand.
 */
internal fun screenTransitionFromToken(token: String): ScreenTransition =
  when (token) {
    "fade" -> ScreenTransition.SCREEN_TRANSITION_FADE
    "slide-left" -> ScreenTransition.SCREEN_TRANSITION_SLIDE_LEFT
    "slide-right" -> ScreenTransition.SCREEN_TRANSITION_SLIDE_RIGHT
    "zoom" -> ScreenTransition.SCREEN_TRANSITION_ZOOM
    "none" -> ScreenTransition.SCREEN_TRANSITION_NONE
    else -> ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED
  }

/**
 * Sealed class hierarchy representing platform navigation commands. Replaces the UniFFI generated
 * enum.
 */
sealed class ShellNavigationCommand {
  data class ReplaceScreen(
    val path: String,
    val layoutBytes: ByteArray,
    val transition: String? = null,
  ) : ShellNavigationCommand() {
    override fun equals(other: Any?): Boolean {
      if (this === other) return true
      if (other !is ReplaceScreen) return false
      return path == other.path &&
        layoutBytes.contentEquals(other.layoutBytes) &&
        transition == other.transition
    }

    override fun hashCode(): Int =
      (path.hashCode() * 31 + layoutBytes.contentHashCode()) * 31 + (transition?.hashCode() ?: 0)
  }

  data class PushScreen(
    val path: String,
    val layoutBytes: ByteArray,
    val transition: String? = null,
  ) : ShellNavigationCommand() {
    override fun equals(other: Any?): Boolean {
      if (this === other) return true
      if (other !is PushScreen) return false
      return path == other.path &&
        layoutBytes.contentEquals(other.layoutBytes) &&
        transition == other.transition
    }

    override fun hashCode(): Int =
      (path.hashCode() * 31 + layoutBytes.contentHashCode()) * 31 + (transition?.hashCode() ?: 0)
  }

  object PopScreen : ShellNavigationCommand()

  data class ReloadScreen(val path: String) : ShellNavigationCommand()

  data class RefreshViewport(val path: String) : ShellNavigationCommand()
}

/** Route parameter structure matching the UniFFI signature. */
data class RouteParam(val key: String, val value: String)
