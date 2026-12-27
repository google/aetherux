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

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.findViewTreeSavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import kotlin.math.roundToInt

// A whole Aether screen hosted as Android Views, without an outer AbstractComposeView: the root
// drawn as one flat scene (FlatHostView), each sized vertical SCROLL_VIEW in it as a direct
// FlatRecyclerView, other hybrid leaves as ComposeViews. A root that is itself such a scroll view
// is mounted directly, filling the view. A root the flat path cannot draw renders through one
// ComposeView instead.

/**
 * Hosts the screen of a [AetherHostState] (its root, or the node [bindViewport] names) as Android
 * Views.
 *
 * When the node's subtree is `FLAT_PURE` or `FLAT_HYBRID` (a sized vertical `SCROLL_VIEW` is an
 * opaque hybrid leaf, so a header above a list qualifies), it is drawn as one flat scene and each
 * such scroll view is mounted as a [FlatRecyclerView] bound directly to the viewport. No Compose
 * runtime runs unless a hybrid leaf needs one. Otherwise (or when the scene build falls back) the
 * node renders through a single child [ComposeView], as an `AbstractComposeView` would.
 *
 * A node that is itself such a scroll view (the classifier lets a vertical one with an explicit
 * width and height in as an opaque hybrid leaf) has no container for a scene to lay it out in, so
 * it is mounted directly as that [FlatRecyclerView] / [FlatScrollView], filling this view, as if
 * wrapped in an implicit full-size container.
 *
 * When the Compose fallback is taken it is logged once ([Log.w], with the fallback reason bits),
 * and if nothing up the view tree provides a `ViewTreeLifecycleOwner` (a plain
 * `android.app.Activity`), this view installs one tied to its attach state, with a
 * `SavedStateRegistryOwner`, so the fallback can compose.
 *
 * Data updates are observed through [AetherHostState.nodeChangeListeners]: a change outside the
 * mounted scroll views rebuilds the scene (a native cache lookup when nothing under the root
 * changed); a change inside one is handled by that list. Call [bindViewport] again after the
 * viewport loads a new layout, and [release] when done.
 *
 * Threading is the view's, not the caller's: the scene build (flex layout, text shaping,
 * flattening) runs off the UI thread. An update applied on a background thread builds there; one
 * applied on the UI thread keeps its state write and reconcile there (so reads after the write see
 * it) and builds on the shared `"AetherFlatPrefetch"` thread, and the scene is bound before the
 * next traversal (waiting at most part of the frame for it, else on a later frame). A synchronous
 * [mountSerializedLayout] builds its first scene there too, and the first measure waits for it
 * ([PerfFlags.backgroundSceneBuild]).
 */
open class FlatScreenView(context: Context) : ViewGroup(context) {
  private var viewportState: AetherHostState? = null
  private var stateStore: StateStore? = null
  private var nodeId = ""
  private var layoutCache: LayoutCache? = null
  private var navigationListener: com.google.aetherux.adapter.NavigationListener? = null
  /**
   * Whether this view applied the bound viewport's layout itself ([mount]), and so owns its
   * lifecycle scopes (STATE_SEMANTICS.md §11.1): it mounted them, and [release] tears them down.
   */
  @Volatile private var ownsLifecycleScopes = false

  private var host: FlatHostView? = null
  private var fallback: ComposeView? = null
  private var hostParams: FlatSceneParams? = null
  private var retainedScene: FlatScene? = null
  private var cachedRootHandle: Long = INVALID_NODE_HANDLE
  private var cachedRootTreeGen: Int = -1
  private var hostRevision = -1L
  private var dirty = true
  private var listening = false
  private var cachedHybridContent: FlatHybridContent? = null
  private val diffMeta = LongArray(4)
  private val prefetchItemScratch = LongArray(1)
  @Volatile private var mountGeneration = 0
  @Volatile private var asyncBootInFlight = false
  /**
   * The key the current screen's measured width is remembered under ([rememberMeasuredWidth]): the
   * bound node id, else the root's id; null when it has neither.
   */
  @Volatile private var measuredWidthKey: String? = null
  /** The in-flight background cold boot, if any (UI thread only). */
  private var pendingColdBoot: PendingColdBoot? = null
  /** The cold boot currently being applied inside [applyPrebuiltColdBoot] (UI thread only). */
  private var activeColdBoot: PendingColdBoot? = null

  /** Mounted scroll lists, by view, with the scroll view handle each renders. */
  private var scrollMounts: java.util.concurrent.ConcurrentHashMap<View, Long>? = null

  /**
   * The list mounted for a bound node that is itself a scroll view ([isRootScrollMount]), filling
   * this view in place of a scene; null otherwise.
   */
  private var rootMount: View? = null
  /** The node [rootMount] renders, and the tree it was mounted for. */
  private var rootMountHandle: Long = INVALID_NODE_HANDLE
  private var rootMountVp = 0L
  /**
   * A root scroll view that could not be mounted (or whose list asked for the fallback) at tree
   * revision [hostRevision]: [update] keeps the fallback until the tree changes instead of retrying
   * on every measure.
   */
  private var rootMountRefusedHandle: Long = INVALID_NODE_HANDLE

  /**
   * The lifecycle and saved-state owner this view installed for the Compose fallback because the
   * view tree had none ([ensureViewTreeOwners]); null when the tree provides its own.
   */
  private var ownedLifecycle: FallbackLifecycleOwner? = null

  /** Whether the current stretch on the Compose fallback was logged ([showFallback]). */
  private var fallbackLogged = false

  /** Whether the bound node is drawn as a flat scene (false: through the Compose fallback). */
  val isFlat: Boolean
    get() =
      (host?.scene != null && host?.visibility == View.VISIBLE) ||
        rootMount?.visibility == View.VISIBLE

  /** The fallback reasons of the last scene build that fell back, or 0. */
  var lastFallbackReasons: Int = 0
    private set

  /** Scene builds (cache hits included), for tests and diagnostics. */
  internal var sceneBuilds = 0
    private set

  /** The flat host, once the node was drawn flat, for tests. */
  internal val flatHostForTest: FlatHostView?
    get() = host

  /** The list mounted for a scroll-view root ([rootMount]), for tests. */
  internal val rootScrollMountForTest: View?
    get() = rootMount

  /** The Compose fallback view, once created, for tests. */
  internal val fallbackForTest: ComposeView?
    get() = fallback

  /**
   * For tests: the state name of the lifecycle owner this view installed for the fallback
   * ([ensureViewTreeOwners]), or null when it installed none.
   */
  internal val ownedLifecycleStateForTest: String?
    get() = ownedLifecycle?.lifecycle?.currentState?.name

  /** For tests: whether the view tree provides both owners a ComposeView needs to compose. */
  internal val hasViewTreeOwnersForTest: Boolean
    get() = findViewTreeLifecycleOwner() != null && findViewTreeSavedStateRegistryOwner() != null

  /**
   * A scene build queued on the shared prefetch thread for [params]. [done] counts down when the
   * native cache holds its scene (or the build gave up), so a UI-thread build for the same params
   * is a cache lookup.
   */
  private class PendingSceneBuild(
    val params: FlatSceneParams,
    @Volatile var skipRendezvousWait: Boolean = false,
  ) {
    val done = java.util.concurrent.CountDownLatch(1)
    /** True once the prefetch thread starts executing this build. */
    @Volatile var started = false
    /** `System.nanoTime()` when the prefetch thread started building, or 0 while queued. */
    @Volatile var startNanos = 0L
    /** How long the native build took, or -1 until it finished. */
    @Volatile var buildNanos = -1L
  }

  private sealed class PendingStateOp {
    abstract fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray

    class FloatOp(val key: String, val value: Double) : PendingStateOp() {
      override fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray =
        vs.applyStateFloatRaw(vp, key, value, scratch)
    }

    class BooleanOp(val key: String, val value: Boolean) : PendingStateOp() {
      override fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray =
        vs.applyStateBooleanRaw(vp, key, value, scratch)
    }

    class StringOp(val key: String, val value: String) : PendingStateOp() {
      override fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray =
        vs.applyStateStringRaw(vp, key, value, scratch)
    }

    class PairsOp(val pairs: Array<String>) : PendingStateOp() {
      override fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray =
        vs.applyDataUpdatePairsRaw(vp, pairs, scratch)
    }

    class ChangedKeysOp(val keys: Array<String>) : PendingStateOp() {
      override fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray =
        vs.applyChangedKeysRaw(vp, keys)
    }

    class CustomOp(val mutation: (AetherHostState) -> LongArray) : PendingStateOp() {
      override fun execute(vs: AetherHostState, vp: Long, scratch: LongArray): LongArray =
        mutation(vs)
    }
  }

  /** The newest background build for a UI-thread data update (UI thread only). */
  private var pendingUpdateBuild: PendingSceneBuild? = null
  /** Handles changed by updates whose background build has not been applied (UI thread only). */
  private var pendingChanged: LongArray? = null
  private val stateOpsLock = Any()
  private val pendingStateOps = ArrayList<PendingStateOp>(4)
  private var pendingBgChanged: LongArray? = null
  private var updateFrameCallbackPosted = false
  /** The background build of a synchronous mount's first scene, until measured (UI thread only). */
  private var pendingMountBuild: PendingSceneBuild? = null
  /**
   * Smoothed duration of this view's recent update builds (0 until one finished; UI thread only):
   * how long the next one is expected to take.
   */
  private var updateBuildEstimateNanos = 0L

  private val updateSink =
    object : FlatScreenUpdateSink {
      override val isExecutingBgBatch: Boolean
        get() = EXECUTING_BG_BATCH_TLS.get() == true

      override val bgScratchBuf: LongArray
        get() = BG_SCRATCH_BUF_TLS.get()!!

      override fun onStateFloat(key: String, value: Double): Boolean =
        enqueueStateOp(PendingStateOp.FloatOp(key, value))

      override fun onStateBoolean(key: String, value: Boolean): Boolean =
        enqueueStateOp(PendingStateOp.BooleanOp(key, value))

      override fun onStateString(key: String, value: String): Boolean =
        enqueueStateOp(PendingStateOp.StringOp(key, value))

      override fun onDataUpdatePairs(pairs: Array<String>, copyPairs: Boolean): Boolean {
        if (Looper.myLooper() != Looper.getMainLooper()) {
          return enqueueStateOp(PendingStateOp.PairsOp(pairs))
        }
        val owned = if (copyPairs) pairs.clone() else pairs
        return enqueueStateOp(PendingStateOp.PairsOp(owned))
      }

      override fun onChangedKeys(keys: Array<String>): Boolean =
        enqueueStateOp(PendingStateOp.ChangedKeysOp(keys))

      override fun onStateMutation(
        expectLargeBuild: Boolean,
        mutation: (AetherHostState) -> LongArray,
      ): Boolean = enqueueStateOp(PendingStateOp.CustomOp(mutation), expectLargeBuild)
    }

  /**
   * Queues a composite state mutation (such as `StateStore.applyStateDelta` followed by
   * [AetherHostState.applyChangedKeys]) to run on the background prefetch thread immediately before
   * building the updated [FlatScene], leaving only the $O(1)$ scene pointer swap on the UI thread.
   */
  @JvmOverloads
  fun submitStateUpdate(
    expectLargeBuild: Boolean = false,
    mutation: (AetherHostState, StateStore) -> LongArray,
  ) {
    val vs = viewportState ?: pendingColdBoot?.viewportState ?: return
    val store = stateStore ?: pendingColdBoot?.stateStore ?: return
    if (!updateSink.onStateMutation(expectLargeBuild) { v -> mutation(v, store) }) {
      mutation(vs, store)
    }
  }

  private fun enqueueStateOp(op: PendingStateOp, expectLargeBuild: Boolean = false): Boolean {
    if (!PerfFlags.backgroundSceneBuild) return false
    if (!scrollMounts.isNullOrEmpty() && op !is PendingStateOp.CustomOp) return false
    if (Looper.myLooper() == Looper.getMainLooper()) {
      if (asyncBootInFlight && pendingColdBoot != null) {
        synchronized(stateOpsLock) { pendingStateOps.add(op) }
        return true
      }
      val vs = viewportState ?: return false
      val p = hostParams ?: return false
      val vp = vs.getRawHandleOrZero()
      if (vp == 0L || p.vp != vp) return false
      synchronized(stateOpsLock) { pendingStateOps.add(op) }
      val existing = pendingUpdateBuild
      if (existing != null && !existing.started && existing.params === p) {
        if (expectLargeBuild) existing.skipRendezvousWait = true
      } else {
        val build = PendingSceneBuild(p, skipRendezvousWait = expectLargeBuild)
        pendingUpdateBuild = build
        postStateAndSceneBuild(vs, build)
      }
      if (!updateFrameCallbackPosted) {
        updateFrameCallbackPosted = true
        android.view.Choreographer.getInstance().postFrameCallback(updateFrameCallback)
      }
      return true
    } else {
      val vs = viewportState ?: return false
      val p = hostParams ?: return false
      val vp = vs.getRawHandleOrZero()
      if (vp == 0L || p.vp != vp) return false
      val scratch = BG_SCRATCH_BUF_TLS.get()!!
      val prev = EXECUTING_BG_BATCH_TLS.get() == true
      EXECUTING_BG_BATCH_TLS.set(true)
      val changed =
        try {
          op.execute(vs, vp, scratch)
        } finally {
          EXECUTING_BG_BATCH_TLS.set(prev)
        }
      if (changed.isEmpty()) return true
      prepareScenesForUpdateOnBg(p, changed)
      val msg =
        android.os.Message.obtain(MAIN_HANDLER) {
          android.os.Trace.beginSection(MAIN_APPLY_TRACE_SECTION)
          try {
            if (this.viewportState === vs) {
              vs.invalidateNodesFromBackgroundBuild(vp, changed, nodeListener)
              onNodesChanged(changed)
            }
          } finally {
            android.os.Trace.endSection()
          }
        }
      msg.isAsynchronous = true
      MAIN_HANDLER.sendMessage(msg)
      return true
    }
  }

  private fun prepareScenesForUpdateOnBg(p: FlatSceneParams, changed: LongArray?) {
    if (changed == null || changed.isEmpty()) return
    try {
      FastTextFontRegistry.ensureInitialized()
      if (affectsScene(p.vp, changed)) {
        val items = prefetchItemScratch
        items[0] = p.item
        FlatSceneBridge.nativePrefetchFlatScenes(
          p.vp,
          items,
          0,
          1,
          p.widthPx,
          p.density,
          p.fontScale,
          p.isRtl,
          p.dark,
          PerfFlags.androidNativeTextParity,
        )
      }
      val mounts = scrollMounts
      if (mounts != null && mounts.isNotEmpty()) {
        for (view in mounts.keys) {
          when (view) {
            is FlatScrollView -> view.prepareUpdateOnBackground(p.vp, changed)
            is FlatRecyclerView -> view.prepareUpdateOnBackground(p.vp, changed)
          }
        }
      }
    } catch (_: UnsatisfiedLinkError) {
      // No native library (JVM-only tests): the UI thread builds.
    }
  }

  private fun drainPendingStateOpsOnBg(vs: AetherHostState, vp: Long): LongArray {
    var acc: LongArray? = null
    val scratch = BG_SCRATCH_BUF_TLS.get()!!
    val prev = EXECUTING_BG_BATCH_TLS.get() == true
    EXECUTING_BG_BATCH_TLS.set(true)
    try {
      while (true) {
        val batch: Array<PendingStateOp> =
          synchronized(stateOpsLock) {
            if (pendingStateOps.isEmpty()) {
              val currentAcc = acc
              if (currentAcc != null && currentAcc.isNotEmpty()) {
                pendingBgChanged = mergeHandles(pendingBgChanged, currentAcc)
              }
              return currentAcc ?: EMPTY_LONG_ARRAY
            }
            val arr = pendingStateOps.toTypedArray()
            pendingStateOps.clear()
            arr
          }
        for (op in batch) {
          val changed = op.execute(vs, vp, scratch)
          if (changed.isNotEmpty()) {
            acc = mergeHandles(acc, changed)
          }
        }
      }
    } finally {
      EXECUTING_BG_BATCH_TLS.set(prev)
    }
  }

  private val updateFrameCallback =
    android.view.Choreographer.FrameCallback {
      updateFrameCallbackPosted = false
      val build = pendingUpdateBuild ?: return@FrameCallback
      // In the animation phase, before this frame's traversal: a scene bound here is laid out
      // and drawn in this frame.
      if (build.done.count == 0L) {
        applyUpdateBuild(build)
        return@FrameCallback
      }
      if (build.skipRendezvousWait) return@FrameCallback
      // Wait only for a build expected to land within the budget. One expected to take longer
      // (a large scene) is left to its completion message, landing on a later frame, instead of
      // this frame idling for a build it would not get anyway.
      val budgetNanos = frameBudgetNanos(UPDATE_RENDEZVOUS_FRAME_FRACTION)
      val estimate = updateBuildEstimateNanos
      if (estimate > 0L) {
        val started = build.startNanos
        val remaining = if (started > 0L) estimate - (System.nanoTime() - started) else estimate
        if (remaining > budgetNanos) return@FrameCallback
      }
      if (awaitBounded(build.done, budgetNanos)) applyUpdateBuild(build)
      // Otherwise the build's completion message applies it.
    }

  private val nodeListener: (LongArray) -> Unit = { changed ->
    if (Looper.myLooper() == Looper.getMainLooper()) {
      if (!scheduleUpdateBuild(changed)) onNodesChanged(changed)
    } else {
      val p = hostParams
      if (p != null && changed.isNotEmpty()) {
        FastTextFontRegistry.ensureInitialized()
        val items = prefetchItemScratch
        items[0] = p.item
        FlatSceneBridge.nativePrefetchFlatScenes(
          p.vp,
          items,
          0,
          1,
          p.widthPx,
          p.density,
          p.fontScale,
          p.isRtl,
          p.dark,
          PerfFlags.androidNativeTextParity,
        )
      }
      MAIN_HANDLER.post { onNodesChanged(changed) }
    }
  }

  /**
   * For a data update applied on the UI thread: builds the scene on the shared prefetch thread and
   * binds it before the next traversal ([updateFrameCallback]). Updates arriving before the build
   * is applied coalesce into the newest build. Returns false when the update must be handled
   * synchronously (background builds off, nothing bound yet).
   */
  private fun scheduleUpdateBuild(changed: LongArray): Boolean {
    if (!PerfFlags.backgroundSceneBuild || changed.isEmpty()) return false
    if (!scrollMounts.isNullOrEmpty()) return false
    val vs = viewportState ?: return false
    val p = hostParams ?: return false
    val vp = vs.getRawHandleOrZero()
    if (vp == 0L || p.vp != vp) return false
    if (!affectsScene(vp, changed)) return true
    pendingChanged = mergeHandles(pendingChanged, changed)
    val build = PendingSceneBuild(p)
    pendingUpdateBuild = build
    postStateAndSceneBuild(vs, build)
    if (!updateFrameCallbackPosted) {
      updateFrameCallbackPosted = true
      android.view.Choreographer.getInstance().postFrameCallback(updateFrameCallback)
    }
    return true
  }

  /** Folds [build]'s duration into [updateBuildEstimateNanos] (an exponential moving average). */
  private fun recordUpdateBuildTime(build: PendingSceneBuild) {
    if (build.skipRendezvousWait) return
    val took = build.buildNanos
    if (took < 0L) return
    val prev = updateBuildEstimateNanos
    updateBuildEstimateNanos = if (prev == 0L) took else (prev + took) / 2
  }

  /** Binds [build]'s scene for the pending changes, unless a newer build superseded it. */
  private fun applyUpdateBuild(build: PendingSceneBuild) {
    if (pendingUpdateBuild !== build) return
    pendingUpdateBuild = null
    val vs = viewportState
    val vp = vs?.getRawHandleOrZero() ?: 0L
    val bgChanged =
      synchronized(stateOpsLock) {
        val c = pendingBgChanged
        pendingBgChanged = null
        c
      }
    if (vs != null && vp != 0L && bgChanged != null && bgChanged.isNotEmpty()) {
      vs.invalidateNodesFromBackgroundBuild(vp, bgChanged, nodeListener)
    }
    val changed = mergeHandles(pendingChanged, bgChanged) ?: return
    pendingChanged = null
    onNodesChanged(changed)
  }

  /**
   * Drains any queued [pendingStateOps] and builds [build]'s scene on the shared prefetch thread,
   * then posts completion to the UI thread.
   */
  private fun postStateAndSceneBuild(vs: AetherHostState, build: PendingSceneBuild) {
    val p = build.params
    FlatScenePrefetcher.postColdBoot {
      android.os.Trace.beginSection(UPDATE_BUILD_TRACE_SECTION)
      val start = System.nanoTime()
      build.startNanos = start
      build.started = true
      try {
        val bgChanged = drainPendingStateOpsOnBg(vs, p.vp)
        val combinedChanged =
          synchronized(stateOpsLock) { mergeHandles(pendingChanged, pendingBgChanged) } ?: bgChanged
        if (combinedChanged.isNotEmpty()) {
          prepareScenesForUpdateOnBg(p, combinedChanged)
        }
      } catch (_: UnsatisfiedLinkError) {
        // No native library (JVM-only tests): the UI thread builds.
      } finally {
        build.buildNanos = System.nanoTime() - start
        android.os.Trace.endSection()
        build.done.countDown()
      }
      val msg =
        android.os.Message.obtain(MAIN_HANDLER) {
          android.os.Trace.beginSection(MAIN_APPLY_TRACE_SECTION)
          try {
            recordUpdateBuildTime(build)
            applyUpdateBuild(build)
          } finally {
            android.os.Trace.endSection()
          }
        }
      msg.isAsynchronous = true
      MAIN_HANDLER.sendMessage(msg)
    }
  }

  /**
   * Queues a native scene build of [build]'s params on the shared prefetch thread (the viewport
   * handle table makes a viewport closed meanwhile a no-op), then posts [onDone] to the UI thread.
   */
  private fun postSceneBuild(build: PendingSceneBuild, section: String, onDone: () -> Unit) {
    val p = build.params
    FlatScenePrefetcher.postColdBoot {
      android.os.Trace.beginSection(section)
      val start = System.nanoTime()
      build.startNanos = start
      build.started = true
      try {
        FastTextFontRegistry.ensureInitialized()
        FlatSceneBridge.nativePrefetchFlatScenes(
          p.vp,
          longArrayOf(p.item),
          0,
          1,
          p.widthPx,
          p.density,
          p.fontScale,
          p.isRtl,
          p.dark,
          PerfFlags.androidNativeTextParity,
        )
      } catch (_: UnsatisfiedLinkError) {
        // No native library (JVM-only tests): the UI thread builds.
      } finally {
        build.buildNanos = System.nanoTime() - start
        android.os.Trace.endSection()
        build.done.countDown()
      }
      val msg = android.os.Message.obtain(MAIN_HANDLER) { onDone() }
      msg.isAsynchronous = true
      MAIN_HANDLER.sendMessage(msg)
    }
  }

  /**
   * Starts building a synchronous mount's first scene on the shared prefetch thread, for the width
   * the first measure will use ([prewarmWidthPx], else the current width). Without a known width it
   * does nothing: a build for a guessed width would be wasted work.
   */
  private fun startMountBuild(prewarmWidthPx: Int) {
    pendingMountBuild = null
    if (!PerfFlags.backgroundSceneBuild) return
    val vs = viewportState ?: return
    val vp = vs.getRawHandleOrZero()
    if (vp == 0L) return
    val root = rootHandle(vp)
    if (root == INVALID_NODE_HANDLE) return
    val key = nodeId.ifEmpty { UpbNode(root).id(vp) }
    measuredWidthKey = key.ifEmpty { null }
    // A scroll-view root is mounted directly at measure; it has no scene to build.
    if (isRootScrollMount(vp, root)) return
    val widthPx =
      when {
        prewarmWidthPx > 0 -> prewarmWidthPx
        width > 0 -> width
        // Speculate with the width this screen was last measured at; a wrong guess only costs a
        // rebuild at the first measure.
        else -> rememberedMeasuredWidth(key) ?: return
      }
    val build = PendingSceneBuild(sceneParams(vp, root, widthPx))
    pendingMountBuild = build
    postSceneBuild(build, MOUNT_BUILD_TRACE_SECTION) {}
  }

  /** The [FlatSceneParams] [update] would use for [widthPx]. */
  private fun sceneParams(vp: Long, root: Long, widthPx: Int): FlatSceneParams {
    val dm = resources.displayMetrics
    val cfg = resources.configuration
    return FlatSceneParams(
      vp = vp,
      item = root,
      widthPx = widthPx,
      density = dm.density,
      fontScale = cfg.fontScale,
      isRtl = cfg.layoutDirection == View.LAYOUT_DIRECTION_RTL,
      dark =
        (cfg.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK).let { night ->
          val systemDark = night == android.content.res.Configuration.UI_MODE_NIGHT_YES
          viewportState?.isDarkScheme(systemDark) ?: systemDark
        },
    )
  }

  /** [frameFraction] of this display's frame interval, in nanoseconds. */
  private fun frameBudgetNanos(frameFraction: Float): Long {
    val refreshHz = display?.refreshRate?.takeIf { it > 1f } ?: 60f
    return (frameFraction * 1_000_000_000f / refreshHz).toLong()
  }

  /** Waits for [latch] up to [budgetNanos]; returns whether it opened. */
  private fun awaitBounded(latch: java.util.concurrent.CountDownLatch, budgetNanos: Long): Boolean {
    if (latch.count == 0L) return true
    android.os.Trace.beginSection(SCENE_RENDEZVOUS_TRACE_SECTION)
    return try {
      latch.await(budgetNanos, java.util.concurrent.TimeUnit.NANOSECONDS)
    } catch (e: InterruptedException) {
      Thread.currentThread().interrupt()
      false
    } finally {
      android.os.Trace.endSection()
    }
  }

  private var _nativeMounts: FlatNativeMounts? = null

  private fun obtainNativeMounts(): FlatNativeMounts =
    _nativeMounts
      ?: object : FlatNativeMounts {
          override fun create(handle: Long, vp: Long): View? {
            val vs = viewportState ?: return null
            val store = stateStore ?: return null
            val node = UpbNode(handle)
            if (!node.isValid || node.type(vp).toClientNodeType() != ClientNodeType.SCROLL_VIEW) {
              return null
            }
            // A horizontal shelf mounts as a hybrid ComposeView (its `LazyRow`), not a native
            // vertical list. Pull-to-refresh scroll views also route through Compose so Material 3
            // `PullToRefreshBox` handles overscroll and indicator state.
            if (
              (node.renderFlags(vp) and RENDER_FLAG_IS_HORIZONTAL_STACK) != 0L ||
                node.hasActionTrigger(vp, "onRefresh", viewportState = vs)
            ) {
              return null
            }
            val id = node.id(vp)
            val explicitlyEager =
              node.scrollVirtualizedExplicitlyOffVal(vp) ||
                (!PerfFlags.lazyScrollByDefault && !node.scrollVirtualizedVal(vp))
            if (explicitlyEager) {
              val prebuilt =
                activeColdBoot?.prebuiltEagerScrollMounts?.get(handle)?.also {
                  activeColdBoot?.prebuiltEagerScrollMounts?.remove(handle)
                }
              val scrollView = FlatScrollView(context)
              scrollView.onFallbackRequired = { showFallback(FALLBACK_CAUSE_SCROLL_VIEW, 0) }
              scrollView.bindViewport(
                vs,
                store,
                id,
                layoutCache,
                navigationListener,
                handle,
                prebuilt,
              )
              if (!scrollView.isBound) {
                scrollView.release()
                return null
              }
              val mounts =
                scrollMounts
                  ?: java.util.concurrent.ConcurrentHashMap<View, Long>().also { scrollMounts = it }
              mounts[scrollView] = handle
              return scrollView
            }
            // The virtualized list binds by id (ScrollRegistry, replanning); an anonymous one stays
            // on Compose.
            if (id.isEmpty()) return null
            val prebuilt =
              activeColdBoot?.prebuiltLazyScrollMounts?.get(handle)?.also {
                activeColdBoot?.prebuiltLazyScrollMounts?.remove(handle)
              }
            val list = acquirePooledRecyclerView(context) ?: FlatRecyclerView(context)
            list.bindViewport(vs, store, id, layoutCache, navigationListener, prebuilt)
            if (list.adapter == null) {
              // The lazy-scroll planner refused the scroll view.
              if (prebuilt != null) {
                for (i in 0 until prebuilt.memos.size) {
                  prebuilt.memos[i].scene?.let { FlatScene.recycle(it) }
                }
              }
              list.release()
              releasePooledRecyclerView(context, list)
              return null
            }
            val mounts =
              scrollMounts
                ?: java.util.concurrent.ConcurrentHashMap<View, Long>().also { scrollMounts = it }
            mounts[list] = handle
            return list
          }

          override fun release(view: View) {
            scrollMounts?.remove(view)
            when (view) {
              is FlatRecyclerView -> {
                view.release()
                releasePooledRecyclerView(context, view)
              }
              is FlatScrollView -> view.release()
            }
          }
        }
        .also { _nativeMounts = it }

  /**
   * Applies [screenBytes] into [viewportState] + [stateStore] and binds this view to render
   * [nodeId].
   *
   * When [PerfFlags.backgroundSceneBuild] is enabled (default), or the native engine is cold
   * (`!FastTextFontRegistry.isInitialized`), or [forceAsyncColdBoot] is true, the entire UPB
   * protobuf parse, repeater expansion, and initial scene build execute on the shared
   * `"AetherFlatPrefetch"` background thread:
   * 1. [FastTextFontRegistry.ensureInitialized] (probing system fonts, `mmap`ping font files,
   *    building `rustybuzz::Face`, pushing locale fallback and glyph advance mode).
   * 2. [applySerializedLayout] (parsing `UIScreen` into the native `EntityArena`, evaluating
   *    initial `StateBinding`s / `StyleOverride`s, expanding repeaters, and warming
   *    `TEMPLATE_ARCHETYPE_CACHE`).
   * 3. Pre-building the initial [FlatScene] for [prewarmWidthPx] (solving flexbox layout, shaping
   *    glyphs via `rustybuzz`, warming `ARCHETYPE_FLAT_SCENE_CACHE`, and materializing the retained
   *    [FlatScene], its platform [android.graphics.fonts.Font]s, and its string table on the
   *    background thread).
   * 4. Posting to the main thread (`Native::MainApply`) to attach the pre-built [FlatScene] to
   *    [FlatHostView] and request layout/draw. If the first measure pass runs before that message,
   *    it waits up to most of a frame for small/medium mounts and applies the scene inline, while
   *    large mounts (`> 32 KB` or `expectLargeTree = true`) yield immediately so the UI thread does
   *    not block.
   */
  @JvmOverloads
  fun mountSerializedLayout(
    screenBytes: ByteArray,
    viewportState: AetherHostState? = null,
    stateStore: StateStore? = null,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
    prewarmWidthPx: Int = 0,
    forceAsyncColdBoot: Boolean = false,
    onAsyncStart: (() -> Unit)? = null,
    onAsyncFinish: ((FlatScreenView) -> Unit)? = null,
  ): Pair<AetherHostState, StateStore> =
    mountSerializedLayoutInternal(
      screenBytes = screenBytes,
      screenBytesSupplier = null,
      viewportState = viewportState,
      stateStore = stateStore,
      nodeId = nodeId,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      prewarmWidthPx = prewarmWidthPx,
      forceAsyncColdBoot = forceAsyncColdBoot,
      expectLargeTree = screenBytes.size > MAX_RENDEZVOUS_MOUNT_BYTES,
      onAsyncStart = onAsyncStart,
      onAsyncFinish = onAsyncFinish,
    )

  /**
   * Overload of [mountSerializedLayout] that produces the serialized layout bytes on the background
   * prefetch thread via [screenBytesSupplier].
   */
  @JvmOverloads
  fun mountSerializedLayout(
    screenBytesSupplier: () -> ByteArray,
    viewportState: AetherHostState? = null,
    stateStore: StateStore? = null,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
    prewarmWidthPx: Int = 0,
    forceAsyncColdBoot: Boolean = false,
    expectLargeTree: Boolean = false,
    onAsyncStart: (() -> Unit)? = null,
    onAsyncFinish: ((FlatScreenView) -> Unit)? = null,
  ): Pair<AetherHostState, StateStore> =
    mountSerializedLayoutInternal(
      screenBytes = null,
      screenBytesSupplier = screenBytesSupplier,
      viewportState = viewportState,
      stateStore = stateStore,
      nodeId = nodeId,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      prewarmWidthPx = prewarmWidthPx,
      forceAsyncColdBoot = forceAsyncColdBoot,
      expectLargeTree = expectLargeTree,
      onAsyncStart = onAsyncStart,
      onAsyncFinish = onAsyncFinish,
    )

  private fun mountSerializedLayoutInternal(
    screenBytes: ByteArray?,
    screenBytesSupplier: (() -> ByteArray)?,
    viewportState: AetherHostState?,
    stateStore: StateStore?,
    nodeId: String,
    layoutCache: LayoutCache?,
    navigationListener: com.google.aetherux.adapter.NavigationListener?,
    prewarmWidthPx: Int,
    forceAsyncColdBoot: Boolean,
    expectLargeTree: Boolean,
    onAsyncStart: (() -> Unit)?,
    onAsyncFinish: ((FlatScreenView) -> Unit)?,
  ): Pair<AetherHostState, StateStore> {
    val runAsync =
      forceAsyncColdBoot || !FastTextFontRegistry.isInitialized || PerfFlags.backgroundSceneBuild
    if (!runAsync) {
      val vs = viewportState ?: AetherHostState()
      val store = stateStore ?: StateStore()
      if (store.getState("sys.platform").isNullOrEmpty()) {
        store.setState("sys.platform", "android")
      }
      val bytes = screenBytes ?: screenBytesSupplier!!.invoke()
      store.setRouteTrusted(vs.isTrusted)
      applySerializedLayout(bytes, vs, store)
      bindViewport(vs, store, nodeId, layoutCache, navigationListener)
      // The screen's lifecycle scopes mount before its first scene is built.
      ownsLifecycleScopes = true
      val scopeKeys =
        LifecycleScopes.settleDetached(vs, store, layoutCache, navigationListener, context)
      if (scopeKeys.isNotEmpty()) vs.applyChangedKeys(scopeKeys)
      // The tree is in place synchronously (reads after this return see it); its first scene is
      // laid out and flattened off the UI thread, and the first measure waits for it.
      startMountBuild(prewarmWidthPx)
      return vs to store
    }

    dropPendingSceneBuilds()
    val vs = viewportState ?: AetherHostState(deferNativeInit = true)
    val store = stateStore ?: StateStore(deferNativeInit = true)
    vs.flatScreenUpdateSink = updateSink
    val gen = ++mountGeneration
    asyncBootInFlight = true
    val dm = resources.displayMetrics
    val cfg = resources.configuration
    val targetWidthPx =
      when {
        prewarmWidthPx > 0 -> prewarmWidthPx
        width > 0 -> width
        measuredWidth > 0 -> measuredWidth
        else -> dm.widthPixels
      }
    // No width is known yet: the background build speculates with the width this screen was last
    // measured at (see [rememberMeasuredWidth]), else the display width. A wrong guess only costs
    // a rebuild at the first measure.
    val widthIsGuess = prewarmWidthPx <= 0 && width <= 0 && measuredWidth <= 0
    val density = dm.density
    val fontScale = cfg.fontScale
    val isRtl = cfg.layoutDirection == View.LAYOUT_DIRECTION_RTL
    // The viewport's scheme (an in-app `sys.theme` toggle included), else the system setting.
    val dark =
      vs.isDarkScheme(
        (cfg.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
          android.content.res.Configuration.UI_MODE_NIGHT_YES
      )

    val boot =
      PendingColdBoot(
        gen = gen,
        viewportState = vs,
        stateStore = store,
        nodeId = nodeId,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        onAsyncFinish = onAsyncFinish,
        skipFirstFrameWait = expectLargeTree,
      )
    pendingColdBoot = boot
    onAsyncStart?.invoke()
    FlatScenePrefetcher.postColdBoot {
      if (gen != mountGeneration) {
        boot.done.countDown()
        return@postColdBoot
      }
      var prebuiltScene: FlatScene? = null
      var prebuiltParams: FlatSceneParams? = null
      var prebuiltRevision = -1L
      var prebuiltRoot = INVALID_NODE_HANDLE
      var prebuiltTreeGen = -1
      var fallbackReasons = 0
      var prebuiltRootScroll = false
      var prebuiltLazyScrollMounts: android.util.LongSparseArray<PrebuiltLazyScrollMount>? = null
      var prebuiltEagerScrollMounts: android.util.LongSparseArray<PrebuiltEagerScrollMount>? = null
      var bootFailure: Throwable? = null
      android.os.Trace.beginSection(FlatScenePrefetcher.COLD_BOOT_TRACE_SECTION)
      try {
        vs.ensureNativeInitialized()
        store.ensureNativeInitialized()
        if (store.getState("sys.platform").isNullOrEmpty()) {
          store.setState("sys.platform", "android")
        }
        android.os.Trace.beginSection(FAST_TEXT_REGISTRY_INIT_TRACE_SECTION)
        try {
          FastTextFontRegistry.ensureInitialized()
        } finally {
          android.os.Trace.endSection()
        }
        val bytes = screenBytes ?: screenBytesSupplier!!.invoke()
        if (bytes.size > MAX_RENDEZVOUS_MOUNT_BYTES) {
          boot.skipFirstFrameWait = true
        }
        android.os.Trace.beginSection(PARSE_LAYOUT_TRACE_SECTION)
        try {
          store.setRouteTrusted(vs.isTrusted)
          applySerializedLayout(bytes, vs, store)
        } finally {
          android.os.Trace.endSection()
        }
        val vp = vs.getRawHandleOrZero()
        // The screen's lifecycle scopes mount before its first scene is built, here on the boot
        // thread; the keys their actions wrote are reconciled into the tree the scene reads.
        ownsLifecycleScopes = true
        val scopeKeys =
          LifecycleScopes.settleDetached(vs, store, layoutCache, navigationListener, context)
        if (vp != 0L && scopeKeys.isNotEmpty()) {
          vs.applyChangedKeysRaw(vp, scopeKeys.toTypedArray())
        }
        if (vp != 0L) {
          drainPendingStateOpsOnBg(vs, vp)
        }
        if (vp != 0L && targetWidthPx > 0) {
          val treeGen = UpbTreeBridge.nativeTreeGeneration(vp)
          val rootNode =
            if (nodeId.isNotEmpty()) upbFindById(vp, nodeId)
            else UpbNode(UpbTreeBridge.nativeTreeRoot(vp))
          val root = if (rootNode.isValid) rootNode.handle else INVALID_NODE_HANDLE
          if (root != INVALID_NODE_HANDLE) {
            val key = nodeId.ifEmpty { rootNode.id(vp) }
            measuredWidthKey = key.ifEmpty { null }
            val buildWidthPx =
              if (widthIsGuess) rememberedMeasuredWidth(key) ?: targetWidthPx else targetWidthPx
            prebuiltRoot = root
            prebuiltTreeGen = treeGen
            val rootScroll = isRootScrollMount(vp, root)
            // The scroll views whose lists are prebuilt below: a scroll-view root itself
            // (mounted directly, without a scene), else the scene's scroll mounts.
            var mountHandles: LongArray? = null
            var mountWidths: IntArray? = null
            var mountHeights: IntArray? = null
            val fallbackViewportHeightPx =
              (height.takeIf { it > 0 } ?: measuredHeight.takeIf { it > 0 } ?: dm.heightPixels)
                .coerceAtLeast(1)
            if (rootScroll) {
              prebuiltRootScroll = true
              mountHandles = longArrayOf(root)
              mountWidths = intArrayOf(buildWidthPx)
              mountHeights = intArrayOf(fallbackViewportHeightPx)
            } else {
              val meta = LongArray(4)
              android.os.Trace.beginSection(BUILD_SCENE_TRACE_SECTION)
              val ptr =
                try {
                  FlatSceneBridge.nativeBuildAndDiffFlatScene(
                    vp,
                    root,
                    buildWidthPx,
                    density,
                    fontScale,
                    isRtl,
                    dark,
                    PerfFlags.androidNativeTextParity,
                    0L,
                    0L,
                    meta,
                  )
                } finally {
                  android.os.Trace.endSection()
                }
              if (ptr == 0L) {
                fallbackReasons = FlatSceneBridge.nativeFlatSceneLastFallback()
              } else {
                prebuiltRevision = (meta[3] ushr 32)
                val scene = FlatScene.createRetainedFromMeta(ptr, meta)
                android.os.Trace.beginSection(PREWARM_SCENE_ASSETS_TRACE_SECTION)
                try {
                  FastTextFontRegistry.prewarmSceneFonts(scene.glyphRuns, scene.glyphRunsSize)
                  for (i in 0 until scene.stringsSize) {
                    scene.string(i)
                  }
                  // Decode local image slots here so the UI thread's FlatImageLoader.bind is all
                  // cache hits: a miss launches a load coroutine from Native::MainApply, and the
                  // first launch in the process loads kotlinx-coroutines on the UI thread (~2.3 ms
                  // on a video-card feed).
                  FlatImageLoader.prewarmSceneImages(scene, context, layoutCache)
                } finally {
                  android.os.Trace.endSection()
                }
                if (scene.hybridMountCount > 0) {
                  mountHandles = LongArray(scene.hybridMountCount) { scene.mountHandle(it) }
                  mountWidths =
                    IntArray(scene.hybridMountCount) {
                      scene.mountWidth(it).roundToInt().coerceAtLeast(0)
                    }
                  mountHeights =
                    IntArray(scene.hybridMountCount) {
                      scene.mountHeight(it).roundToInt().coerceAtLeast(0)
                    }
                }
                prebuiltScene = scene
                prebuiltParams =
                  FlatSceneParams(
                    vp = vp,
                    item = root,
                    widthPx = buildWidthPx,
                    density = density,
                    fontScale = fontScale,
                    isRtl = isRtl,
                    dark = dark,
                  )
              }
            }
            val handles = mountHandles
            val widths = mountWidths
            val heights = mountHeights
            // A scroll-view root's list prebuild is its first-frame build.
            if (rootScroll) android.os.Trace.beginSection(BUILD_SCENE_TRACE_SECTION)
            try {
              if (handles != null && widths != null) {
                val layoutDir = if (isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
                val densityObj = Density(density, fontScale)
                for (mIdx in handles.indices) {
                  val mountHandle = handles[mIdx]
                  val mountNode = UpbNode(mountHandle)
                  if (
                    !mountNode.isValid ||
                      mountNode.type(vp).toClientNodeType() != ClientNodeType.SCROLL_VIEW
                  ) {
                    continue
                  }
                  val mountWidthPx = widths[mIdx]
                  if (mountWidthPx <= 0) continue
                  val mountHeightPx =
                    (heights?.getOrNull(mIdx)?.takeIf { it > 0 } ?: fallbackViewportHeightPx)
                  val explicitlyEager =
                    mountNode.scrollVirtualizedExplicitlyOffVal(vp) ||
                      (!PerfFlags.lazyScrollByDefault && !mountNode.scrollVirtualizedVal(vp))
                  if (explicitlyEager) {
                    val pending =
                      pendingRepeaters(mountNode, vp, vs, observeComposeVersions = false)
                    for (repeaterHandle in pending) {
                      vs.materializeRepeaterSync(repeaterHandle, -1)
                    }
                    val plan =
                      planLazyScrollItems(
                        vp = vp,
                        scrollView = mountNode,
                        viewportState = vs,
                        paddingViewportState = vs,
                        isVirtualized = false,
                        observeComposeVersions = false,
                      ) ?: continue
                    if (plan.size > 64) {
                      boot.skipFirstFrameWait = true
                    }
                    var allPure = true
                    for (k in 0 until plan.size) {
                      if (
                        !plan.placeholders[k] &&
                          UpbTreeBridge.nativeGetSubtreeFlatMode(vp, plan.itemHandles[k]) !=
                            FLAT_MODE_PURE
                      ) {
                        allPure = false
                        break
                      }
                    }
                    if (!allPure) continue
                    val padLeft =
                      with(densityObj) {
                        plan.contentPadding.calculateLeftPadding(layoutDir).roundToPx()
                      }
                    val padRight =
                      with(densityObj) {
                        plan.contentPadding.calculateRightPadding(layoutDir).roundToPx()
                      }
                    val contentWidthPx = (mountWidthPx - padLeft - padRight).coerceAtLeast(0)
                    val rev = UpbTreeBridge.nativeTreeRevision(vp)
                    prebuiltRevision = rev
                    if (contentWidthPx > 0) {
                      var nonPlaceholderCount = 0
                      for (k in 0 until plan.size) {
                        if (!plan.placeholders[k]) nonPlaceholderCount++
                      }
                      val rowHandles = LongArray(nonPlaceholderCount)
                      val measuredHeightsPx = IntArray(nonPlaceholderCount)
                      var rIdx = 0
                      for (k in 0 until plan.size) {
                        if (!plan.placeholders[k]) {
                          rowHandles[rIdx++] = plan.itemHandles[k]
                        }
                      }
                      val parity = PerfFlags.androidNativeTextParity
                      val measuredOk =
                        if (nonPlaceholderCount == 0) {
                          true
                        } else {
                          FlatSceneBridge.nativeMeasureEagerRowHeights(
                            vp,
                            rowHandles,
                            0,
                            nonPlaceholderCount,
                            contentWidthPx,
                            density,
                            fontScale,
                            isRtl,
                            dark,
                            parity,
                            measuredHeightsPx,
                          ) != 0
                        }
                      val entries =
                        ArrayList<FlatEagerColumnView.EagerRowEntry>(nonPlaceholderCount)
                      val entriesByHandle =
                        android.util.LongSparseArray<FlatEagerColumnView.EagerRowEntry>(
                          nonPlaceholderCount
                        )
                      val rowMeta = LongArray(4)
                      val viewportHeightPx =
                        (height.takeIf { it > 0 }
                            ?: measuredHeight.takeIf { it > 0 }
                            ?: dm.heightPixels)
                          .coerceAtLeast(1)
                      val overscanPx = maxOf(viewportHeightPx / 2, (256f * density).roundToInt())
                      val prebuildBottomPx = viewportHeightPx + overscanPx
                      var y = 0
                      var hasStringsOrLoggedNodes = false
                      var buildFailed = !measuredOk
                      rIdx = 0
                      if (measuredOk) {
                        for (k in 0 until plan.size) {
                          if (plan.placeholders[k]) continue
                          val itemHandle = plan.itemHandles[k]
                          val measuredHPx = measuredHeightsPx[rIdx++]
                          val gapDp = plan.topGapsDp[k]
                          val gapPx = if (gapDp > 0f) (gapDp * density).roundToInt() else 0
                          val tentativeEffectiveGap = if (measuredHPx > 0) gapPx else 0
                          val tentativeTopPx = y + tentativeEffectiveGap
                          val rowScene =
                            if (tentativeTopPx <= prebuildBottomPx) {
                              val rowPtr =
                                FlatSceneBridge.nativeBuildAndDiffFlatScene(
                                  vp,
                                  itemHandle,
                                  contentWidthPx,
                                  density,
                                  fontScale,
                                  isRtl,
                                  dark,
                                  parity,
                                  0L,
                                  0L,
                                  rowMeta,
                                )
                              if (rowPtr == 0L) {
                                buildFailed = true
                                break
                              }
                              FlatScene.createRetainedFromMeta(rowPtr, rowMeta).also { builtScene ->
                                FastTextFontRegistry.prewarmSceneFonts(
                                  builtScene.glyphRuns,
                                  builtScene.glyphRunsSize,
                                )
                                if (builtScene.stringsSize > 0 || builtScene.loggedNodeCount > 0) {
                                  hasStringsOrLoggedNodes = true
                                  for (sIdx in 0 until builtScene.stringsSize) {
                                    builtScene.string(sIdx)
                                  }
                                  FlatImageLoader.prewarmSceneImages(
                                    builtScene,
                                    context,
                                    layoutCache,
                                  )
                                }
                              }
                            } else {
                              null
                            }
                          val hPx = rowScene?.heightPx ?: measuredHPx
                          val effectiveGap = if (hPx > 0) gapPx else 0
                          y += effectiveGap
                          val topPx = y
                          y += hPx
                          val bottomPx = y
                          val entry =
                            FlatEagerColumnView.EagerRowEntry(
                              handle = itemHandle,
                              scene = rowScene,
                              heightPx = hPx,
                              renderNode = null,
                              topGapPx = gapPx,
                              topPx = topPx,
                              bottomPx = bottomPx,
                              dirtyDisplayList = true,
                              lastRebuildPass = 1,
                            )
                          entries.add(entry)
                          entriesByHandle.put(itemHandle, entry)
                        }
                      }
                      if (buildFailed) {
                        for (eIdx in 0 until entries.size) {
                          entries[eIdx].release()
                        }
                      } else {
                        val map =
                          prebuiltEagerScrollMounts
                            ?: android.util.LongSparseArray<PrebuiltEagerScrollMount>(2).also {
                              prebuiltEagerScrollMounts = it
                            }
                        map.put(
                          mountHandle,
                          PrebuiltEagerScrollMount(
                            node = mountNode,
                            plan = plan,
                            rev = rev,
                            contentWidthPx = contentWidthPx,
                            entries = entries,
                            entriesByHandle = entriesByHandle,
                            hasStringsOrLoggedNodes = hasStringsOrLoggedNodes,
                          ),
                        )
                        FlatScrollView::class.java.name
                        FlatEagerColumnView::class.java.name
                      }
                    }
                  } else {
                    val scrollId = mountNode.id(vp)
                    if (scrollId.isEmpty()) continue
                    val plan =
                      planLazyScrollItems(
                        vp = vp,
                        scrollView = mountNode,
                        viewportState = vs,
                        paddingViewportState = vs,
                        isVirtualized = mountNode.scrollVirtualizedVal(vp),
                        observeComposeVersions = false,
                      ) ?: continue
                    val items = FlatItems.of(plan, vp)
                    val padLeft =
                      with(densityObj) {
                        plan.contentPadding.calculateLeftPadding(layoutDir).roundToPx()
                      }
                    val padRight =
                      with(densityObj) {
                        plan.contentPadding.calculateRightPadding(layoutDir).roundToPx()
                      }
                    val contentWidthPx = (mountWidthPx - padLeft - padRight).coerceAtLeast(0)
                    val rev = UpbTreeBridge.nativeTreeRevision(vp)
                    val prewarmLimit = minOf(plan.size, LAZY_COLD_BOOT_PREWARM_ITEMS)
                    val memos = ArrayList<FlatSceneMemo>(prewarmLimit)
                    if (contentWidthPx > 0) {
                      var prewarmedHeightPx = 0
                      var extraAfterViewport = 0
                      for (k in 0 until prewarmLimit) {
                        if (plan.placeholders[k]) continue
                        val itemHandle = plan.itemHandles[k]
                        if (
                          UpbTreeBridge.nativeGetSubtreeFlatMode(vp, itemHandle) ==
                            FLAT_MODE_COMPOSE
                        ) {
                          continue
                        }
                        val itemParams =
                          FlatSceneParams(
                            vp = vp,
                            item = itemHandle,
                            widthPx = contentWidthPx,
                            density = density,
                            fontScale = fontScale,
                            isRtl = isRtl,
                            dark = dark,
                          )
                        val built = itemParams.build().scene
                        if (built != null) {
                          FastTextFontRegistry.prewarmSceneFonts(
                            built.glyphRuns,
                            built.glyphRunsSize,
                          )
                          for (sIdx in 0 until built.stringsSize) {
                            built.string(sIdx)
                          }
                          FlatImageLoader.prewarmSceneImages(built, context, layoutCache)
                          memos.add(FlatSceneMemo(itemParams, rev, built))
                          val gapDp = plan.topGapsDp[k]
                          val gapPx =
                            if (gapDp > 0f && built.heightPx > 0) (gapDp * density).roundToInt()
                            else 0
                          val wasBelowViewport =
                            mountHeightPx > 0 && prewarmedHeightPx < mountHeightPx
                          prewarmedHeightPx += gapPx + built.heightPx
                          if (mountHeightPx > 0 && !wasBelowViewport) {
                            extraAfterViewport++
                            if (extraAfterViewport >= FlatScenePrefetcher.INITIAL_AHEAD) break
                          }
                        }
                      }
                    }
                    val map =
                      prebuiltLazyScrollMounts
                        ?: android.util.LongSparseArray<PrebuiltLazyScrollMount>(2).also {
                          prebuiltLazyScrollMounts = it
                        }
                    map.put(mountHandle, PrebuiltLazyScrollMount(mountNode, plan, items, memos))
                    FlatRecyclerView::class.java.name
                    FlatPlanAdapter::class.java.name
                    FlatCanvasHolder::class.java.name
                    FlatItems::class.java.name
                  }
                }
              }
            } finally {
              if (rootScroll) android.os.Trace.endSection()
            }
          }
        }
        // Pre-warm flat host classes on the background thread so Native::MainApply does not pay DEX
        // class-load overhead on the UI thread.
        FlatHostView::class.java.name
        FlatSceneReplayer::class.java.name
        FlatOps::class.java.name
        FlatActionEnv::class.java.name
        FlatImageLoader::class.java.name
      } catch (t: Throwable) {
        // Rethrown on the main thread below, where the synchronous path would have thrown; a throw
        // here would kill the shared prefetch thread instead.
        bootFailure = t
        prebuiltScene?.releaseNative()
        prebuiltScene = null
        prebuiltParams = null
        if (prebuiltEagerScrollMounts != null) {
          for (i in 0 until prebuiltEagerScrollMounts!!.size()) {
            prebuiltEagerScrollMounts!!.valueAt(i).releaseIfUnconsumed()
          }
          prebuiltEagerScrollMounts = null
        }
        if (prebuiltLazyScrollMounts != null) {
          for (i in 0 until prebuiltLazyScrollMounts!!.size()) {
            val mount = prebuiltLazyScrollMounts!!.valueAt(i)
            for (j in 0 until mount.memos.size) {
              mount.memos[j].scene?.let { FlatScene.recycle(it) }
            }
          }
          prebuiltLazyScrollMounts = null
        }
      } finally {
        android.os.Trace.endSection()
      }
      boot.prebuiltScene = prebuiltScene
      boot.prebuiltParams = prebuiltParams
      boot.prebuiltRevision = prebuiltRevision
      boot.prebuiltRoot = prebuiltRoot
      boot.prebuiltTreeGen = prebuiltTreeGen
      boot.fallbackReasons = fallbackReasons
      boot.prebuiltRootScroll = prebuiltRootScroll
      boot.prebuiltLazyScrollMounts = prebuiltLazyScrollMounts
      boot.prebuiltEagerScrollMounts = prebuiltEagerScrollMounts
      boot.failure = bootFailure
      // Publishes the fields above to a UI thread blocked in awaitColdBootForFirstFrame.
      boot.done.countDown()
      val applyMsg = android.os.Message.obtain(MAIN_HANDLER) { finishColdBoot(boot) }
      applyMsg.isAsynchronous = true
      MAIN_HANDLER.sendMessage(applyMsg)
    }
    return vs to store
  }

  /**
   * Result of one background cold boot. Written by the prefetch thread before [done] counts down;
   * read and applied on the UI thread, once, by whichever of the async apply message or the first
   * measure pass ([awaitColdBootForFirstFrame]) runs first.
   */
  private class PendingColdBoot(
    val gen: Int,
    val viewportState: AetherHostState,
    val stateStore: StateStore,
    val nodeId: String,
    val layoutCache: LayoutCache?,
    val navigationListener: com.google.aetherux.adapter.NavigationListener?,
    val onAsyncFinish: ((FlatScreenView) -> Unit)?,
    @Volatile var skipFirstFrameWait: Boolean = false,
  ) {
    val done = java.util.concurrent.CountDownLatch(1)
    /** UI thread only. */
    var applied = false
    /** UI thread only: a measure pass already waited for this boot. */
    var waited = false
    var prebuiltScene: FlatScene? = null
    var prebuiltParams: FlatSceneParams? = null
    var prebuiltRevision = -1L
    var prebuiltRoot = INVALID_NODE_HANDLE
    var prebuiltTreeGen = -1
    var fallbackReasons = 0
    /** The bound node is a scroll view mounted directly ([isRootScrollMount]); no scene. */
    var prebuiltRootScroll = false
    var prebuiltLazyScrollMounts: android.util.LongSparseArray<PrebuiltLazyScrollMount>? = null
    var prebuiltEagerScrollMounts: android.util.LongSparseArray<PrebuiltEagerScrollMount>? = null
    var failure: Throwable? = null

    fun releaseUnusedPrebuiltScrollMounts() {
      val eager = prebuiltEagerScrollMounts
      if (eager != null) {
        prebuiltEagerScrollMounts = null
        for (i in 0 until eager.size()) {
          eager.valueAt(i).releaseIfUnconsumed()
        }
        eager.clear()
      }
      val lazy = prebuiltLazyScrollMounts
      if (lazy != null) {
        prebuiltLazyScrollMounts = null
        for (i in 0 until lazy.size()) {
          val mount = lazy.valueAt(i)
          for (j in 0 until mount.memos.size) {
            mount.memos[j].scene?.let { FlatScene.recycle(it) }
          }
        }
        lazy.clear()
      }
    }
  }

  /** Applies [boot] on the UI thread unless it was already applied or superseded. */
  private fun finishColdBoot(boot: PendingColdBoot, fromMeasure: Boolean = false) {
    if (boot.applied) return
    boot.applied = true
    if (pendingColdBoot === boot) pendingColdBoot = null
    if (boot.gen != mountGeneration) {
      boot.prebuiltScene?.releaseNative()
      boot.releaseUnusedPrebuiltScrollMounts()
      return
    }
    asyncBootInFlight = false
    boot.failure?.let {
      boot.releaseUnusedPrebuiltScrollMounts()
      throw it
    }
    android.os.Trace.beginSection(MAIN_APPLY_TRACE_SECTION)
    activeColdBoot = boot
    try {
      applyPrebuiltColdBoot(
        viewportState = boot.viewportState,
        stateStore = boot.stateStore,
        nodeId = boot.nodeId,
        layoutCache = boot.layoutCache,
        navigationListener = boot.navigationListener,
        prebuiltScene = boot.prebuiltScene,
        prebuiltParams = boot.prebuiltParams,
        prebuiltRevision = boot.prebuiltRevision,
        prebuiltRoot = boot.prebuiltRoot,
        prebuiltTreeGen = boot.prebuiltTreeGen,
        fallbackReasons = boot.fallbackReasons,
        rootScroll = boot.prebuiltRootScroll,
        fromMeasure = fromMeasure,
      )
      val vp = boot.viewportState.getRawHandleOrZero()
      val bgChanged =
        synchronized(stateOpsLock) {
          val c = pendingBgChanged
          pendingBgChanged = null
          c
        }
      if (vp != 0L && bgChanged != null && bgChanged.isNotEmpty()) {
        boot.viewportState.invalidateNodesFromBackgroundBuild(vp, bgChanged, nodeListener)
      }
      val hasQueuedOps = synchronized(stateOpsLock) { pendingStateOps.isNotEmpty() }
      if (hasQueuedOps) {
        val p = hostParams
        if (p != null && vp != 0L && p.vp == vp) {
          val build = PendingSceneBuild(p)
          pendingUpdateBuild = build
          postStateAndSceneBuild(boot.viewportState, build)
          if (!updateFrameCallbackPosted) {
            updateFrameCallbackPosted = true
            android.view.Choreographer.getInstance().postFrameCallback(updateFrameCallback)
          }
        }
      }
      boot.onAsyncFinish?.invoke(this)
    } finally {
      activeColdBoot = null
      boot.releaseUnusedPrebuiltScrollMounts()
      android.os.Trace.endSection()
    }
  }

  /**
   * Called from the first measure pass while a cold boot is in flight. Waits (bounded by most of a
   * frame interval) for the background boot and applies it inline, so the first frame draws the
   * content instead of an empty view followed by the content one VSync later. If the boot is still
   * running at the deadline (or [PendingColdBoot.skipFirstFrameWait] is set for a large mount) the
   * frame goes ahead empty and the async apply message lands the content on a later frame.
   */
  private fun awaitColdBootForFirstFrame() {
    val boot = pendingColdBoot ?: return
    if (boot.applied || boot.waited) return
    if (boot.done.count == 0L) {
      boot.waited = true
      finishColdBoot(boot, fromMeasure = true)
      return
    }
    if (boot.skipFirstFrameWait) return
    boot.waited = true
    val refreshHz = display?.refreshRate?.takeIf { it > 1f } ?: 60f
    val budgetNanos = (COLD_BOOT_RENDEZVOUS_FRAME_FRACTION * 1_000_000_000f / refreshHz).toLong()
    val ready = run {
      android.os.Trace.beginSection(COLD_BOOT_RENDEZVOUS_TRACE_SECTION)
      try {
        boot.done.await(budgetNanos, java.util.concurrent.TimeUnit.NANOSECONDS)
      } catch (e: InterruptedException) {
        Thread.currentThread().interrupt()
        false
      } finally {
        android.os.Trace.endSection()
      }
    }
    if (ready) finishColdBoot(boot, fromMeasure = true)
  }

  private fun applyPrebuiltColdBoot(
    viewportState: AetherHostState,
    stateStore: StateStore,
    nodeId: String,
    layoutCache: LayoutCache?,
    navigationListener: com.google.aetherux.adapter.NavigationListener?,
    prebuiltScene: FlatScene?,
    prebuiltParams: FlatSceneParams?,
    prebuiltRevision: Long,
    prebuiltRoot: Long,
    prebuiltTreeGen: Int,
    fallbackReasons: Int,
    rootScroll: Boolean,
    fromMeasure: Boolean,
  ) {
    val changedViewport = this.viewportState !== viewportState || this.stateStore !== stateStore
    if (changedViewport) {
      stopListening()
      releaseRootMount()
      detachAndRecycleHost()
      cachedHybridContent = null
      retainedScene?.releaseNative()
      retainedScene = null
      fallback?.let {
        it.disposeComposition()
        removeView(it)
      }
      fallback = null
    }
    rootMountRefusedHandle = INVALID_NODE_HANDLE
    if (stateStore.getState("sys.platform").isNullOrEmpty()) {
      stateStore.setState("sys.platform", "android")
    }
    viewportState.setStateStore(stateStore)
    this.viewportState = viewportState
    this.stateStore = stateStore
    this.nodeId = nodeId
    this.layoutCache = layoutCache
    this.navigationListener = navigationListener
    this.cachedRootHandle = prebuiltRoot
    this.cachedRootTreeGen = prebuiltTreeGen
    if (rootScroll && prebuiltRoot != INVALID_NODE_HANDLE) {
      // Mounted here, while activeColdBoot holds the prebuilt list, as a scene's scroll mounts are
      // in FlatHostView.bind below. On failure this shows the fallback.
      dirty = true
      updateRootScrollMount(viewportState.getRawHandleOrZero(), prebuiltRoot)
    } else if (prebuiltScene != null && prebuiltParams != null) {
      releaseRootMount()
      retainedScene?.releaseNative()
      retainedScene = prebuiltScene
      hostParams = prebuiltParams
      hostRevision = prebuiltRevision
      lastFallbackReasons = 0
      dirty = false
      sceneBuilds++
      val h = host ?: createHost(viewportState).also { host = it }
      fallback?.visibility = View.GONE
      fallbackLogged = false
      h.visibility = View.VISIBLE
      h.bind(prebuiltScene, prebuiltParams, layoutCache)
    } else {
      lastFallbackReasons = fallbackReasons
      dirty = true
    }
    startListening()
    // From the measure pass this view is already being laid out; onMeasure measures the new host.
    if (!fromMeasure) requestLayout()
    invalidate()
  }

  /**
   * Shows node [nodeId] of [viewportState] (its root when empty). Call again after the viewport
   * loads a new layout; the next measure rebuilds the scene.
   */
  @JvmOverloads
  fun bindViewport(
    viewportState: AetherHostState,
    stateStore: StateStore,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
  ) {
    mountGeneration++
    asyncBootInFlight = false
    pendingColdBoot = null
    dropPendingSceneBuilds()
    // A list is bound to one layout of one viewport; the next measure mounts it again.
    releaseRootMount()
    rootMountRefusedHandle = INVALID_NODE_HANDLE
    val changedViewport = this.viewportState !== viewportState || this.stateStore !== stateStore
    if (changedViewport) {
      ownsLifecycleScopes = false
      stopListening()
      detachAndRecycleHost()
      cachedHybridContent = null
      retainedScene?.releaseNative()
      retainedScene = null
      fallback?.let {
        it.disposeComposition()
        removeView(it)
      }
      fallback = null
    }
    if (stateStore.getState("sys.platform").isNullOrEmpty()) {
      stateStore.setState("sys.platform", "android")
    }
    viewportState.setStateStore(stateStore)
    this.viewportState = viewportState
    this.stateStore = stateStore
    this.nodeId = nodeId
    this.layoutCache = layoutCache
    this.navigationListener = navigationListener
    this.cachedRootHandle = INVALID_NODE_HANDLE
    this.cachedRootTreeGen = -1
    dirty = true
    startListening()
    requestLayout()
    invalidate()
  }

  /**
   * Forgets queued background scene builds: their results stay in the native cache but are no
   * longer bound here.
   */
  private fun dropPendingSceneBuilds() {
    pendingUpdateBuild = null
    pendingChanged = null
    pendingMountBuild = null
    synchronized(stateOpsLock) {
      pendingStateOps.clear()
      pendingBgChanged = null
    }
    if (updateFrameCallbackPosted) {
      updateFrameCallbackPosted = false
      android.view.Choreographer.getInstance().removeFrameCallback(updateFrameCallback)
    }
  }

  /** Rebuilds the scene on the next measure (for a change the node listener cannot see). */
  fun refresh() {
    dirty = true
    requestLayout()
    invalidate()
  }

  /** Stops observing the viewport and releases the scene, mounts and fallback composition. */
  fun release() {
    mountGeneration++
    asyncBootInFlight = false
    pendingColdBoot?.viewportState?.let { vs ->
      if (vs.flatScreenUpdateSink === updateSink) {
        vs.flatScreenUpdateSink = null
      }
    }
    pendingColdBoot = null
    dropPendingSceneBuilds()
    stopListening()
    releaseRootMount()
    rootMountRefusedHandle = INVALID_NODE_HANDLE
    detachAndRecycleHost()
    retainedScene?.releaseNative()
    retainedScene = null
    cachedRootHandle = INVALID_NODE_HANDLE
    cachedRootTreeGen = -1
    cachedHybridContent = null
    fallback?.disposeComposition()
    removeAllViews()
    fallback = null
    fallbackLogged = false
    hostParams = null
    scrollMounts?.clear()
    val vs = viewportState
    val store = stateStore
    if (ownsLifecycleScopes && vs != null && store != null) {
      // The screen this view mounted is leaving: its live scopes' teardowns run now.
      try {
        LifecycleScopes.leaveDetached(vs, store, layoutCache)
      } catch (e: Exception) {
        Log.e("Lifecycle teardown on release failed", e)
      }
      ScreenTimers.cancelAll(store)
    }
    ownsLifecycleScopes = false
    viewportState = null
    stateStore = null
    releaseOwnedLifecycle()
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    // Before the children attach: the fallback ComposeView looks the owners up when it does.
    if (fallback != null) ensureViewTreeOwners()
    ownedLifecycle?.moveTo(Lifecycle.State.RESUMED)
    val vs = viewportState ?: return
    startListening()
    val vp = vs.getRawHandleOrZero()
    if (
      vp == 0L ||
        UpbTreeBridge.nativeTreeRevision(vp) != hostRevision ||
        UpbTreeBridge.nativeTreeGeneration(vp) != cachedRootTreeGen
    ) {
      dirty = true
    }
  }

  override fun onDetachedFromWindow() {
    super.onDetachedFromWindow()
    ownedLifecycle?.moveTo(Lifecycle.State.CREATED)
    stopListening()
  }

  private fun startListening() {
    val vs = viewportState ?: return
    vs.flatScreenUpdateSink = updateSink
    if (listening) return
    vs.addNodeChangeListener(nodeListener)
    listening = true
  }

  private fun stopListening() {
    val vs = viewportState
    if (vs != null && vs.flatScreenUpdateSink === updateSink) {
      vs.flatScreenUpdateSink = null
    }
    if (!listening) return
    vs?.removeNodeChangeListener(nodeListener)
    listening = false
  }

  /** The handle of the bound node in tree [vp], or [INVALID_NODE_HANDLE]. */
  private fun rootHandle(vp: Long): Long {
    val gen = UpbTreeBridge.nativeTreeGeneration(vp)
    if (gen == cachedRootTreeGen && cachedRootHandle != INVALID_NODE_HANDLE) {
      return cachedRootHandle
    }
    val node =
      if (nodeId.isNotEmpty()) upbFindById(vp, nodeId)
      else UpbNode(UpbTreeBridge.nativeTreeRoot(vp))
    val h = if (node.isValid) node.handle else INVALID_NODE_HANDLE
    cachedRootTreeGen = gen
    cachedRootHandle = h
    return h
  }

  /**
   * Builds the scene for [widthPx] and shows it, or shows the Compose fallback. Returns whether the
   * node is drawn flat. A no-op when the params and tree revision are unchanged.
   */
  private fun update(widthPx: Int): Boolean {
    val vs = viewportState ?: return false
    val vp = vs.getRawHandleOrZero()
    val root = if (vp == 0L) INVALID_NODE_HANDLE else rootHandle(vp)
    if (root == INVALID_NODE_HANDLE || widthPx <= 0) {
      showFallback(
        if (root == INVALID_NODE_HANDLE) FALLBACK_CAUSE_NO_ROOT else FALLBACK_CAUSE_NO_WIDTH,
        0,
      )
      return false
    }
    if (isRootScrollMount(vp, root)) return updateRootScrollMount(vp, root)
    releaseRootMount()
    val dm = resources.displayMetrics
    val cfg = resources.configuration
    val density = dm.density
    val fontScale = cfg.fontScale
    val isRtl = cfg.layoutDirection == View.LAYOUT_DIRECTION_RTL
    // The viewport's scheme (an in-app `sys.theme` toggle included), else the system setting.
    val dark =
      vs.isDarkScheme(
        (cfg.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
          android.content.res.Configuration.UI_MODE_NIGHT_YES
      )
    val prevParams = hostParams
    val params =
      if (
        prevParams != null &&
          prevParams.vp == vp &&
          prevParams.item == root &&
          prevParams.widthPx == widthPx &&
          prevParams.density == density &&
          prevParams.fontScale == fontScale &&
          prevParams.isRtl == isRtl &&
          prevParams.dark == dark
      ) {
        prevParams
      } else {
        FlatSceneParams(
          vp = vp,
          item = root,
          widthPx = widthPx,
          density = density,
          fontScale = fontScale,
          isRtl = isRtl,
          dark = dark,
        )
      }
    if (!dirty && params === prevParams) {
      val revision = UpbTreeBridge.nativeTreeRevision(vp)
      if (revision == hostRevision) return isFlat
      hostRevision = revision
    }
    dirty = false
    hostParams = params
    sceneBuilds++
    FastTextFontRegistry.ensureInitialized()
    val existing = retainedScene
    val meta = existing?.diffMetaScratch ?: diffMeta
    val prevPtr = existing?.nativePtr ?: 0L
    val ptr =
      FlatSceneBridge.nativeBuildAndDiffFlatScene(
        vp,
        root,
        widthPx,
        density,
        fontScale,
        isRtl,
        dark,
        PerfFlags.androidNativeTextParity,
        0L,
        prevPtr,
        meta,
      )
    val scene =
      if (ptr == 0L) {
        lastFallbackReasons = FlatSceneBridge.nativeFlatSceneLastFallback()
        null
      } else {
        lastFallbackReasons = 0
        hostRevision = (meta[3] ushr 32)
        if (existing == null) {
          FlatScene.createRetainedFromMeta(ptr, meta).also { retainedScene = it }
        } else {
          try {
            existing.updateFromPreDiffedNative(ptr, meta)
          } catch (t: Throwable) {
            existing.nativePtr = 0L
            FlatSceneBridge.nativeReleaseFlatScene(ptr)
            throw t
          }
          existing
        }
      }
    if (scene == null) {
      showFallback(FALLBACK_CAUSE_SCENE_BUILD, lastFallbackReasons)
      return false
    }
    val h = host ?: createHost(vs).also { host = it }
    fallback?.visibility = View.GONE
    fallbackLogged = false
    h.visibility = View.VISIBLE
    h.bind(scene, params, layoutCache)
    return true
  }

  /**
   * Whether bound node [root] of tree [vp] is a scroll view to mount directly as one list, filling
   * this view: a `SCROLL_VIEW` whose subtree is not `FLAT_COMPOSE`. The classifier only lets a
   * vertical scroll view with an explicit width and height (such as `100%` x `100%`) into a flat
   * subtree, as an opaque hybrid leaf, and only when the scroll view itself has no blocker; its
   * items are classified on their own. Inside a container the root scene mounts it at its rect; as
   * the root there is no container to lay it out in, so `nativeBuildAndDiffFlatScene` falls back
   * (`FLAT_REASON_HYBRID_UNSIZED`: its percentage height has no definite parent height).
   */
  private fun isRootScrollMount(vp: Long, root: Long): Boolean {
    val node = UpbNode(root)
    return node.isValid &&
      node.type(vp).toClientNodeType() == ClientNodeType.SCROLL_VIEW &&
      UpbTreeBridge.nativeGetSubtreeFlatMode(vp, root) != FLAT_MODE_COMPOSE
  }

  /**
   * Shows scroll-view root [root] of tree [vp] as one [FlatRecyclerView] / [FlatScrollView] (the
   * list a scene would mount for it inside a container), or the Compose fallback when the list
   * cannot bind. Returns whether it is drawn flat.
   */
  private fun updateRootScrollMount(vp: Long, root: Long): Boolean {
    val existing = rootMount
    if (existing != null && rootMountHandle == root && rootMountVp == vp) {
      // The list observes its own subtree; a change elsewhere has nothing to redraw here.
      dirty = false
      showRootMount(existing)
      return true
    }
    val revision = UpbTreeBridge.nativeTreeRevision(vp)
    if (!dirty && rootMountRefusedHandle == root && revision == hostRevision) return isFlat
    dirty = false
    hostRevision = revision
    releaseRootMount()
    val view = obtainNativeMounts().create(root, vp)
    if (view == null) {
      // The lazy-scroll planner refused it, or a virtualized list has no id to bind by.
      rootMountRefusedHandle = root
      lastFallbackReasons = FlatScene.SCENE_FALLBACK_NOT_FLAT or FLAT_REASON_NODE_TYPE_SCROLL
      showFallback(FALLBACK_CAUSE_ROOT_SCROLL, lastFallbackReasons)
      return false
    }
    rootMountRefusedHandle = INVALID_NODE_HANDLE
    rootMount = view
    rootMountHandle = root
    rootMountVp = vp
    lastFallbackReasons = 0
    addView(view)
    showRootMount(view)
    return true
  }

  /** Makes [view] (the [rootMount]) the visible child: the scene host and fallback are hidden. */
  private fun showRootMount(view: View) {
    host?.let {
      if (it.scene != null) it.unbind()
      it.visibility = View.GONE
    }
    retainedScene?.releaseNative()
    retainedScene = null
    hostParams = null
    fallback?.visibility = View.GONE
    fallbackLogged = false
    view.visibility = View.VISIBLE
  }

  /** Removes and releases the [rootMount], if any. */
  private fun releaseRootMount() {
    val view = rootMount ?: return
    rootMount = null
    rootMountHandle = INVALID_NODE_HANDLE
    rootMountVp = 0L
    removeView(view)
    obtainNativeMounts().release(view)
  }

  private fun detachAndRecycleHost() {
    val h = host ?: return
    host = null
    h.unbind()
    h.nativeMounts = null
    h.nativeMountsSupplier = null
    h.clickObserver = null
    removeView(h)
    releasePooledHostView(context, h)
  }

  private fun createHost(vs: AetherHostState): FlatHostView {
    val store = checkNotNull(stateStore)
    val cache = layoutCache
    val nav = navigationListener
    val env =
      FlatActionEnv(
        viewportState = vs,
        stateStore = store,
        layoutCache = cache,
        navigationListener = nav,
        _coroutineScope = null,
        activeNamespace = "",
        activePath = vs.currentRoute,
        androidContext = context,
        engine = null,
        onStateChanged = null,
        _prefetchCoordinator = null,
        parentInert = false,
      )
    val hybridSupplier: () -> FlatHybridContent? = { obtainHybridContent(vs, store, cache, nav) }
    val pooled = acquirePooledHostView(context)
    val view =
      if (pooled != null) {
        pooled.rebindEnvironment(
          env = env,
          parentContext = null,
          scope = null,
          hybridPool = null,
          hybridContent = hybridSupplier,
        )
        pooled.visibility = View.VISIBLE
        pooled
      } else {
        FlatHostView(
          context = context,
          env = env,
          parentContext = null,
          scope = null,
          hybridPool = null,
          hybridContent = hybridSupplier,
        )
      }
    view.nativeMountsSupplier = { obtainNativeMounts() }
    addView(view)
    return view
  }

  private fun obtainHybridContent(
    vs: AetherHostState,
    store: StateStore,
    cache: LayoutCache?,
    nav: com.google.aetherux.adapter.NavigationListener?,
  ): FlatHybridContent {
    cachedHybridContent?.let {
      return it
    }
    val created: FlatHybridContent = { h, parentH, _, mountEnv ->
      RenderComposeNodeSingleLean(
        node = UpbNode(h),
        viewportState = vs,
        stateStore = store,
        modifier = Modifier.fillMaxSize(),
        layoutCache = cache,
        parentHandle = parentH,
        navigationListener = nav,
        env = mountEnv,
      )
    }
    cachedHybridContent = created
    return created
  }

  /**
   * Renders the node through the Compose fallback. [cause] (a `FALLBACK_CAUSE_*`) and [reasons]
   * (the scene build's fallback bits, or 0) are logged once each time the fallback is entered:
   * drawing a screen through Compose instead of the flat path is a large, otherwise silent, cost.
   */
  private fun showFallback(cause: String, reasons: Int) {
    host?.let {
      it.unbind()
      it.visibility = View.GONE
    }
    retainedScene?.releaseNative()
    retainedScene = null
    hostParams = null
    if (rootMount != null) {
      // The root list asked for the fallback (FlatScrollView.onFallbackRequired): keep it until the
      // tree changes rather than mounting the list again on the next measure.
      rootMountRefusedHandle = rootMountHandle
      viewportState
        ?.getRawHandleOrZero()
        ?.takeIf { it != 0L }
        ?.let { hostRevision = UpbTreeBridge.nativeTreeRevision(it) }
      releaseRootMount()
    }
    val vs = viewportState ?: return
    val store = stateStore ?: return
    if (!fallbackLogged) {
      fallbackLogged = true
      Log.w(
        "FlatScreenView: rendering through the Compose fallback, not the flat path " +
          "(cause=$cause, reasons=0x${Integer.toHexString(reasons)})"
      )
    }
    val existing = fallback
    if (existing != null) {
      existing.visibility = View.VISIBLE
      return
    }
    val cache = layoutCache
    val nav = navigationListener
    val rootVp = vs.getRawHandleOrZero()
    val rootId = nodeId.ifEmpty { UpbNode(UpbTreeBridge.nativeTreeRoot(rootVp)).id(rootVp) }
    val view = ComposeView(context)
    view.setContent {
      CompositionLocalProvider(
        LocalViewportState provides vs,
        LocalViewportHandle provides vs.getRawHandleOrZero(),
      ) {
        Theme(isDark = vs.isDarkScheme(androidx.compose.foundation.isSystemInDarkTheme())) {
          RenderComposeNode(
            nodeId = rootId,
            viewportState = vs,
            stateStore = store,
            layoutCache = cache,
            navigationListener = nav,
          )
        }
      }
    }
    fallback = view
    // A ComposeView composes when it attaches, and throws there without a ViewTreeLifecycleOwner
    // (any Activity that is not a ComponentActivity). Detached, onAttachedToWindow installs them.
    if (isAttachedToWindow) ensureViewTreeOwners()
    addView(view)
  }

  /**
   * Installs a [FallbackLifecycleOwner] on this view as its `ViewTreeLifecycleOwner` and
   * `ViewTreeSavedStateRegistryOwner` where the view tree provides neither, so the Compose fallback
   * can compose in a plain `android.app.Activity`. It is resumed while this view is attached and
   * destroyed by [release]. Call while attached: only then is the tree above this view complete.
   */
  private fun ensureViewTreeOwners() {
    val needsLifecycle = findViewTreeLifecycleOwner() == null
    val needsSavedState = findViewTreeSavedStateRegistryOwner() == null
    if (!needsLifecycle && !needsSavedState) return
    val owner = ownedLifecycle ?: FallbackLifecycleOwner().also { ownedLifecycle = it }
    if (needsLifecycle) setViewTreeLifecycleOwner(owner)
    if (needsSavedState) setViewTreeSavedStateRegistryOwner(owner)
    owner.moveTo(if (isAttachedToWindow) Lifecycle.State.RESUMED else Lifecycle.State.CREATED)
  }

  /** Destroys the owner [ensureViewTreeOwners] installed, and uninstalls it. */
  private fun releaseOwnedLifecycle() {
    val owner = ownedLifecycle ?: return
    ownedLifecycle = null
    if (findViewTreeLifecycleOwner() === owner) setViewTreeLifecycleOwner(null)
    if (findViewTreeSavedStateRegistryOwner() === owner) setViewTreeSavedStateRegistryOwner(null)
    owner.moveTo(Lifecycle.State.DESTROYED)
  }

  /**
   * The minimal lifecycle and saved-state owner the Compose fallback needs where the host provides
   * none (as a `ComponentActivity` would). It never restores state: the fallback's state lives in
   * the viewport's [StateStore].
   */
  private class FallbackLifecycleOwner : LifecycleOwner, SavedStateRegistryOwner {
    private val registry = LifecycleRegistry(this)
    private val savedState = SavedStateRegistryController.create(this)

    init {
      savedState.performRestore(null)
      registry.currentState = Lifecycle.State.CREATED
    }

    override val lifecycle: Lifecycle
      get() = registry

    override val savedStateRegistry: SavedStateRegistry
      get() = savedState.savedStateRegistry

    fun moveTo(state: Lifecycle.State) {
      if (registry.currentState == Lifecycle.State.DESTROYED) return
      registry.currentState = state
    }
  }

  /**
   * A data update changed [changed]. Rebuilds the scene unless every change lies inside a mounted
   * scroll list, which updates itself. The rebuild re-lays out only what the edit invalidated (the
   * native solve and scene caches keep the rest).
   */
  private fun onNodesChanged(changed: LongArray) {
    val vs = viewportState ?: return
    if (changed.isEmpty()) return
    val vp = vs.getRawHandleOrZero()
    if (vp == 0L || !affectsScene(vp, changed)) return
    dirty = true
    val width = hostParams?.widthPx ?: 0
    if (width <= 0) {
      requestLayout()
      return
    }
    val wasFlat = isFlat
    val flat = update(width)
    // `FlatHostView.bind` requests a layout itself when the scene size changes.
    if (flat != wasFlat) requestLayout()
    invalidate()
  }

  private fun affectsScene(vp: Long, changed: LongArray): Boolean {
    val mounts = scrollMounts
    if (mounts == null || mounts.isEmpty()) return true
    for (h in changed) {
      var cur = h
      var depth = 0
      var insideList = false
      while (cur != INVALID_NODE_HANDLE && cur != 0L && depth < MAX_ANCESTOR_WALK) {
        if (cur != h && mounts.containsValue(cur)) {
          insideList = true
          break
        }
        cur = UpbTreeBridge.nativeTreeParent(vp, cur)
        depth++
      }
      if (!insideList) return true
    }
    return false
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    if (asyncBootInFlight) awaitColdBootForFirstFrame()
    if (asyncBootInFlight) {
      setMeasuredDimension(resolveSize(0, widthMeasureSpec), resolveSize(0, heightMeasureSpec))
      return
    }
    val widthPx =
      if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) {
        resources.displayMetrics.widthPixels
      } else {
        MeasureSpec.getSize(widthMeasureSpec)
      }
    pendingMountBuild?.let { build ->
      pendingMountBuild = null
      // Same params: update() below is a cache lookup once the build lands. Otherwise (the build
      // is late, or the width changed) update() builds on this thread.
      if (build.params.widthPx == widthPx) {
        awaitBounded(build.done, frameBudgetNanos(MOUNT_RENDEZVOUS_FRAME_FRACTION))
      }
    }
    pendingUpdateBuild?.let { build ->
      if (!build.skipRendezvousWait && build.params.widthPx == widthPx) {
        if (awaitBounded(build.done, frameBudgetNanos(UPDATE_RENDEZVOUS_FRAME_FRACTION))) {
          applyUpdateBuild(build)
        }
      }
    }
    val flat = update(widthPx)
    val rm = rootMount
    if (flat && rm != null && rm.visibility == View.VISIBLE) {
      // A scroll-view root fills this view, as a full-size container would lay it out.
      val heightPx =
        if (MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.UNSPECIFIED) {
          resources.displayMetrics.heightPixels
        } else {
          MeasureSpec.getSize(heightMeasureSpec)
        }
      measuredWidthKey?.let { rememberMeasuredWidth(it, widthPx) }
      rm.measure(
        MeasureSpec.makeMeasureSpec(widthPx, MeasureSpec.EXACTLY),
        MeasureSpec.makeMeasureSpec(heightPx, MeasureSpec.EXACTLY),
      )
      setMeasuredDimension(
        resolveSize(widthPx, widthMeasureSpec),
        resolveSize(heightPx, heightMeasureSpec),
      )
      return
    }
    val h = host
    val s = h?.scene
    if (flat && h != null && s != null) {
      measuredWidthKey?.let { rememberMeasuredWidth(it, widthPx) }
      h.measure(
        MeasureSpec.makeMeasureSpec(s.widthPx, MeasureSpec.EXACTLY),
        MeasureSpec.makeMeasureSpec(s.heightPx, MeasureSpec.EXACTLY),
      )
      setMeasuredDimension(
        resolveSize(s.widthPx, widthMeasureSpec),
        resolveSize(s.heightPx, heightMeasureSpec),
      )
      return
    }
    val f = fallback
    if (f == null || !isAttachedToWindow) {
      // A ComposeView cannot compose before it is attached to a window; it is measured on the
      // layout pass that follows attachment.
      setMeasuredDimension(resolveSize(0, widthMeasureSpec), resolveSize(0, heightMeasureSpec))
      return
    }
    f.measure(widthMeasureSpec, heightMeasureSpec)
    setMeasuredDimension(
      resolveSize(f.measuredWidth, widthMeasureSpec),
      resolveSize(f.measuredHeight, heightMeasureSpec),
    )
  }

  override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
    for (i in 0 until childCount) {
      val child = getChildAt(i)
      if (child.visibility == View.GONE) continue
      child.layout(0, 0, child.measuredWidth, child.measuredHeight)
    }
  }

  companion object {
    private const val MAX_ANCESTOR_WALK = 256
    private const val MAX_RENDEZVOUS_MOUNT_BYTES = 32_768
    private const val LAZY_COLD_BOOT_PREWARM_ITEMS = 24
    private const val MAX_POOLED_VIEWS_PER_CONTEXT = 4

    // UI-thread Context-keyed pools for released FlatRecyclerView and root FlatHostView instances,
    // allowing back-to-back FlatScreenView mounts within the same Activity/Context to reuse the
    // RecyclerView and its RecycledViewPool of FlatCanvasHolder (FlatHostView + RenderNode) rows.
    private val recyclerViewPools = java.util.WeakHashMap<Context, ArrayDeque<FlatRecyclerView>>()
    private val hostViewPools = java.util.WeakHashMap<Context, ArrayDeque<FlatHostView>>()

    internal fun acquirePooledRecyclerView(context: Context): FlatRecyclerView? {
      if (Looper.myLooper() != Looper.getMainLooper()) return null
      val deque = recyclerViewPools[context] ?: return null
      while (deque.isNotEmpty()) {
        val candidate = deque.removeLast()
        if (candidate.parent == null && !candidate.isAttachedToWindow) {
          candidate.visibility = View.VISIBLE
          return candidate
        }
      }
      return null
    }

    internal fun releasePooledRecyclerView(context: Context, view: FlatRecyclerView) {
      if (Looper.myLooper() != Looper.getMainLooper()) return
      if (view.parent != null || view.isAttachedToWindow) return
      val deque = recyclerViewPools.getOrPut(context) { ArrayDeque(MAX_POOLED_VIEWS_PER_CONTEXT) }
      if (deque.size < MAX_POOLED_VIEWS_PER_CONTEXT && !deque.contains(view)) {
        deque.addLast(view)
      }
    }

    internal fun unpoolRecyclerView(view: FlatRecyclerView) {
      if (Looper.myLooper() != Looper.getMainLooper()) return
      recyclerViewPools[view.context]?.remove(view)
    }

    private fun acquirePooledHostView(context: Context): FlatHostView? {
      if (Looper.myLooper() != Looper.getMainLooper()) return null
      val deque = hostViewPools[context] ?: return null
      while (deque.isNotEmpty()) {
        val candidate = deque.removeLast()
        if (candidate.parent == null && !candidate.isAttachedToWindow) {
          return candidate
        }
      }
      return null
    }

    private fun releasePooledHostView(context: Context, view: FlatHostView) {
      if (Looper.myLooper() != Looper.getMainLooper()) return
      if (view.parent != null || view.isAttachedToWindow) return
      val deque = hostViewPools.getOrPut(context) { ArrayDeque(MAX_POOLED_VIEWS_PER_CONTEXT) }
      if (deque.size < MAX_POOLED_VIEWS_PER_CONTEXT && !deque.contains(view)) {
        deque.addLast(view)
      }
    }

    private const val UPDATE_BUILD_TRACE_SECTION = "AetherFlatPrefetch::UpdateScene"
    private const val MOUNT_BUILD_TRACE_SECTION = "AetherFlatPrefetch::MountScene"
    private const val SCENE_RENDEZVOUS_TRACE_SECTION = "Native::SceneRendezvous"
    /**
     * Fraction of a frame interval the animation phase may wait for a data update's background
     * scene build; the rest is left for traversal, draw and RenderThread.
     */
    private const val UPDATE_RENDEZVOUS_FRAME_FRACTION = 0.5f
    /** As [UPDATE_RENDEZVOUS_FRAME_FRACTION], for a synchronous mount's first measure. */
    private const val MOUNT_RENDEZVOUS_FRAME_FRACTION = 0.75f
    private val EMPTY_LONG_ARRAY = LongArray(0)

    /** Upper bound on remembered screen widths; past it the table starts over. */
    private const val MAX_REMEMBERED_WIDTHS = 256

    /**
     * The width each screen (keyed by bound node id, else root id) was last measured at, so a
     * remount whose width is not known yet -- a feed card, a dialog, a screen re-entered -- can
     * start its first scene build before measure with a width that is usually right. A miss or a
     * changed width just rebuilds at measure, as without it.
     */
    private val lastMeasuredWidths = java.util.concurrent.ConcurrentHashMap<String, Int>()

    private fun rememberedMeasuredWidth(key: String): Int? =
      if (key.isEmpty()) null else lastMeasuredWidths[key]

    private fun rememberMeasuredWidth(key: String, widthPx: Int) {
      if (widthPx <= 0 || lastMeasuredWidths[key] == widthPx) return
      if (lastMeasuredWidths.size >= MAX_REMEMBERED_WIDTHS) lastMeasuredWidths.clear()
      lastMeasuredWidths[key] = widthPx
    }

    private val EXECUTING_BG_BATCH_TLS = ThreadLocal.withInitial { false }
    private val BG_SCRATCH_BUF_TLS = ThreadLocal.withInitial { LongArray(64) }

    /** The sorted union of [a] (may be null) and [b]. */
    private fun mergeHandles(a: LongArray?, b: LongArray?): LongArray? {
      if (a == null || a.isEmpty()) return b
      if (b == null || b.isEmpty()) return a
      val merged = java.util.TreeSet<Long>()
      for (h in a) merged.add(h)
      for (h in b) merged.add(h)
      return merged.toLongArray()
    }

    private const val MAIN_APPLY_TRACE_SECTION = "Native::MainApply"
    private const val COLD_BOOT_RENDEZVOUS_TRACE_SECTION = "Native::ColdBootRendezvous"
    // Sub-steps of the background cold boot (inside `AetherFlatPrefetch::ColdBootMount`), so a
    // startup trace splits font registry init, layout parse, scene build and asset prewarm.
    private const val FAST_TEXT_REGISTRY_INIT_TRACE_SECTION = "Aether::FastTextRegistryInit"
    private const val PARSE_LAYOUT_TRACE_SECTION = "Aether::ParseLayout"
    private const val BUILD_SCENE_TRACE_SECTION = "Aether::BuildScene"
    private const val PREWARM_SCENE_ASSETS_TRACE_SECTION = "Aether::PrewarmSceneAssets"
    /**
     * Fraction of a frame interval the first measure pass may wait for an in-flight cold boot; the
     * rest is left for draw and RenderThread so the first frame still makes its VSync.
     */
    private const val COLD_BOOT_RENDEZVOUS_FRAME_FRACTION = 0.75f
    private val MAIN_HANDLER = Handler(Looper.getMainLooper())

    // Why the Compose fallback was taken, for its log line ([showFallback]).
    /** The viewport has no tree, or no node to bind (`rootHandle` is invalid). */
    private const val FALLBACK_CAUSE_NO_ROOT = "no_root"
    /** Measured at a width of 0. */
    private const val FALLBACK_CAUSE_NO_WIDTH = "no_width"
    /** `nativeBuildAndDiffFlatScene` returned no scene; the reasons are its fallback bits. */
    private const val FALLBACK_CAUSE_SCENE_BUILD = "scene_build"
    /** A scroll-view root's list could not bind ([updateRootScrollMount]). */
    private const val FALLBACK_CAUSE_ROOT_SCROLL = "root_scroll_unmountable"
    /** A mounted eager [FlatScrollView] asked for the fallback (`onFallbackRequired`). */
    private const val FALLBACK_CAUSE_SCROLL_VIEW = "scroll_view"

    /**
     * Warms the shared `"AetherFlatPrefetch"` background thread so the first cold-boot mount does
     * not pay OS thread creation latency on the UI thread.
     */
    @JvmStatic
    fun ensureColdBootThreadStarted() {
      FlatScenePrefetcher.ensureSharedThreadStarted()
    }
  }
}
