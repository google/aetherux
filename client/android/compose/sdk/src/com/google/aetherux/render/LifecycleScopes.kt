/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package com.google.aetherux.render

import com.google.aetherux.adapter.NavigationListener
import kotlinx.coroutines.CoroutineScope

/**
 * Lifecycle scopes (`UIScreen.lifecycle_scopes`, STATE_SEMANTICS.md §11.1) on Android.
 *
 * The core owns the bookkeeping (`core/src/lifecycle.rs`): the screen's scope table, which scopes
 * are live, guard evaluation and the order of a pass. This side runs what a pass returns: each
 * transition's actions synchronously and in order, then derivation, then another pass, until a pass
 * returns nothing (at most [MAX_PASSES]). A caller does this once the screen's state is applied and
 * derived, and after every drained state batch and its derivation, before it applies the batch's
 * keys to the tree, so the transaction is never rendered before its scopes' actions ran.
 */
internal object LifecycleScopes {
  /** Passes one transaction may take (`lifecycle::MAX_PASSES`, the web's bound too). */
  const val MAX_PASSES = 8

  /** `lifecycle::LifecycleKind` numbers. */
  const val KIND_UNMOUNT = 0
  const val KIND_MOUNT = 1

  /** One scope a pass mounted or unmounted, and the actions that run for it, in order. */
  data class Transition(val scopeId: String, val kind: Int, val actions: List<ClientAction>) {
    val isMount: Boolean
      get() = kind == KIND_MOUNT
  }

  /** Decodes a buffer of `AetherHostState.lifecyclePass` / `lifecycleLeave`. */
  fun decode(bytes: ByteArray?): List<Transition> {
    if (bytes == null || bytes.isEmpty()) return emptyList()
    val c = UpbBinaryCursor(bytes)
    val count = c.readInt()
    if (count <= 0) return emptyList()
    val out = ArrayList<Transition>(count)
    for (i in 0 until count) {
      val id = c.readString()
      val kind = c.readInt()
      val n = c.readInt()
      val actions = ArrayList<ClientAction>(n.coerceAtLeast(0))
      for (j in 0 until n) actions.add(ClientProtocolDecoder.readAction(c))
      out.add(Transition(id, kind, actions))
    }
    return out
  }

  /**
   * Runs passes until the scopes settle: each pass's actions through [dispatch] (with the action
   * key it should use), synchronously and in order, then [derive]. Returns whether any scope was
   * mounted or unmounted. Logs when [MAX_PASSES] passes did not settle.
   */
  fun settle(
    viewportState: AetherHostState,
    stateStore: StateStore,
    dispatch: (ClientAction, String) -> Unit,
    derive: () -> Unit,
  ): Boolean {
    if (!viewportState.lifecycleHasScopes()) return false
    var moved = false
    for (pass in 0 until MAX_PASSES) {
      val transitions = decode(viewportState.lifecyclePass(stateStore))
      if (transitions.isEmpty()) return moved
      moved = true
      run(transitions, dispatch)
      derive()
    }
    Log.e(
      "Lifecycle scopes did not settle after $MAX_PASSES passes: their mount and unmount actions " +
        "keep changing what their guards read."
    )
    return moved
  }

  /**
   * The screen is leaving: runs the live scopes' teardowns (deepest first) through [dispatch]. Call
   * before the store is reset for the next screen.
   */
  fun leave(viewportState: AetherHostState, dispatch: (ClientAction, String) -> Unit) {
    run(decode(viewportState.lifecycleLeave()), dispatch)
  }

  private fun run(transitions: List<Transition>, dispatch: (ClientAction, String) -> Unit) {
    for (t in transitions) {
      // Kinds 2 and 3 are a watcher's cleanup and run (`core/src/lifecycle.rs`).
      val phase =
        when (t.kind) {
          KIND_MOUNT -> "mount"
          2 -> "watch-cleanup"
          3 -> "watch"
          else -> "unmount"
        }
      for ((i, action) in t.actions.withIndex()) {
        try {
          dispatch(action, "scope:${t.scopeId}:$phase:$i")
        } catch (e: Exception) {
          Log.e("Lifecycle action failed", e)
        }
      }
    }
  }

  /**
   * [LifecycleScopeRunner.settle] for a surface without a canvas ([FlatScreenView]): every action
   * runs on the calling thread with the viewport's own engine, and the keys the actions wrote are
   * returned for the caller to apply. Empty when no scope moved.
   */
  fun settleDetached(
    viewportState: AetherHostState,
    stateStore: StateStore,
    layoutCache: LayoutCache?,
    navigationListener: NavigationListener?,
    context: android.content.Context?,
  ): List<String> {
    if (!viewportState.lifecycleHasScopes()) return emptyList()
    val runner =
      LifecycleScopeRunner(
        viewportState = viewportState,
        stateStore = stateStore,
        engine = null,
        scope = viewportState.uiScope,
        context = context,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
      )
    runner.currentPath = viewportState.currentRoute
    return if (runner.settle(inlineScripts = true)) stateStore.pollChangedKeys() else emptyList()
  }

  /**
   * [LifecycleScopeRunner.leave] for a caller without a dispatch environment ([applyResolvedRoute],
   * [FlatScreenView]): the teardowns (scripts) run on the calling thread with the viewport's own
   * engine.
   */
  fun leaveDetached(
    viewportState: AetherHostState,
    stateStore: StateStore,
    layoutCache: LayoutCache?,
  ) {
    if (!viewportState.lifecycleHasScopes()) return
    LifecycleScopeRunner(
        viewportState = viewportState,
        stateStore = stateStore,
        engine = null,
        scope = viewportState.uiScope,
        context = null,
        layoutCache = layoutCache,
        navigationListener = null,
      )
      .leave(inlineScripts = true)
  }
}

/**
 * Runs one viewport's lifecycle scopes with the dispatch environment of the surface that shows it.
 *
 * [settle] and [leave] with `inlineScripts = true` run script actions on the calling thread, so
 * they must be called on the script thread ([jsDispatcher]) when the surface has one. With
 * `inlineScripts = false` a script action is launched on the script thread as a gesture's would be,
 * for callers off the script thread on a screen without a script module, where scope actions are
 * typed commands.
 */
internal class LifecycleScopeRunner(
  private val viewportState: AetherHostState,
  private val stateStore: StateStore,
  private val engine: AotEngine?,
  private val scope: CoroutineScope,
  private val context: android.content.Context?,
  private val layoutCache: LayoutCache?,
  private val navigationListener: NavigationListener?,
) {
  /** Told after a command wrote state, as a gesture's dispatch tells the canvas. */
  @Volatile var onStateChanged: (() -> Unit)? = null
  /** The namespace scripts run in. */
  @Volatile var namespace: String = ""
  /** The route commands navigate relative to. */
  @Volatile var currentPath: String = ""

  /** [LifecycleScopes.settle], deriving with this surface's engine when the screen has a module. */
  fun settle(inlineScripts: Boolean = true): Boolean {
    if (viewportState.getRawHandleOrZero() == 0L) return false
    return LifecycleScopes.settle(
      viewportState,
      stateStore,
      dispatch = { action, key -> dispatch(action, key, inlineScripts) },
      derive = {
        if (viewportState.getRawHandleOrZero() != 0L && viewportState.hasScriptModule()) {
          val activeEngine = engine ?: viewportState.getOrCreateEngine(stateStore, layoutCache)
          val derivNs = namespace.ifEmpty { viewportState.currentRoute.ifEmpty { "default_static" } }
          val resp = activeEngine.runStateDerivationAndFlush(viewportState, derivNs)
          for (call in resp.pluginCallsList) {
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
        }
      },
    )
  }

  /** [LifecycleScopes.leave]. */
  fun leave(inlineScripts: Boolean = true) {
    if (viewportState.getRawHandleOrZero() == 0L) return
    LifecycleScopes.leave(viewportState) { action, key -> dispatch(action, key, inlineScripts) }
  }

  private fun dispatch(action: ClientAction, key: String, inlineScripts: Boolean) {
    handleProtoAction(
      action = action,
      stateStore = stateStore,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      namespace = namespace,
      context = context,
      onStateChanged = onStateChanged,
      engine = engine,
      viewportState = viewportState,
      currentPath = currentPath,
      actionKey = key,
      userInitiated = false,
      inlineScript = inlineScripts,
    )
  }
}
