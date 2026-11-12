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

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.layout.positionInWindow
import java.util.Collections
import java.util.WeakHashMap
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicLong

private val activeRuntimeScopes: MutableSet<ViewportRuntimeScope> =
  Collections.synchronizedSet(Collections.newSetFromMap(WeakHashMap()))

private fun snapshotActiveScopes(): List<ViewportRuntimeScope> =
  synchronized(activeRuntimeScopes) { activeRuntimeScopes.sortedByDescending { it.scopeOrder } }

/**
 * Per-viewport runtime scope that isolates focus, scroll, media, LFH, prefetch, and custom
 * component overrides per [UiViewportState] instance so multiple `UiViewportCanvas` instances in
 * the same composition or process never collide on node IDs or leak state across viewports.
 */
private val nextViewportId = AtomicLong(1L)

@Stable
class ViewportRuntimeScope internal constructor(registerActive: Boolean) : AutoCloseable {
  constructor() : this(registerActive = true)

  internal val scopeOrder: Long = nextViewportId.getAndIncrement()

  private var _scrollViewportId: String? = null
  internal val scrollViewportId: String
    get() = _scrollViewportId ?: "vp-$scopeOrder".also { _scrollViewportId = it }

  private var _focusRegistry: ScopedFocusRegistry? = null
  val focusRegistry: ScopedFocusRegistry
    get() =
      _focusRegistry
        ?: synchronized(this) {
          _focusRegistry ?: ScopedFocusRegistry().also { _focusRegistry = it }
        }

  private var _scrollRegistry: ScopedScrollRegistry? = null
  val scrollRegistry: ScopedScrollRegistry
    get() =
      _scrollRegistry
        ?: synchronized(this) {
          _scrollRegistry ?: ScopedScrollRegistry().also { _scrollRegistry = it }
        }

  private var _mediaRegistry: ScopedMediaRegistry? = null
  val mediaRegistry: ScopedMediaRegistry
    get() =
      _mediaRegistry
        ?: synchronized(this) {
          _mediaRegistry ?: ScopedMediaRegistry().also { _mediaRegistry = it }
        }

  private var _lfhCache: ScopedLfhCache? = null
  val lfhCache: ScopedLfhCache
    get() =
      _lfhCache ?: synchronized(this) { _lfhCache ?: ScopedLfhCache().also { _lfhCache = it } }

  internal var _prefetchCoordinator: PrefetchCoordinator? = null
  internal val prefetchCoordinator: PrefetchCoordinator
    get() =
      _prefetchCoordinator
        ?: synchronized(this) {
          _prefetchCoordinator ?: PrefetchCoordinator().also { _prefetchCoordinator = it }
        }

  internal var _componentOverrides: ConcurrentHashMap<String, ComposeComponentBuilder>? = null
  internal val componentOverrides: ConcurrentHashMap<String, ComposeComponentBuilder>
    get() =
      _componentOverrides
        ?: synchronized(this) {
          _componentOverrides
            ?: ConcurrentHashMap<String, ComposeComponentBuilder>().also {
              _componentOverrides = it
            }
        }

  init {
    if (registerActive) {
      activeRuntimeScopes.add(this)
    }
  }

  override fun close() {
    activeRuntimeScopes.remove(this)
    _focusRegistry?.clear()
    _scrollRegistry?.clear()
    _scrollViewportId?.let { ScrollRegistry.clearViewport(it) }
    _mediaRegistry?.clear()
    _lfhCache?.clear()
    _componentOverrides?.clear()
  }
}

val LocalViewportRuntime = staticCompositionLocalOf<ViewportRuntimeScope?> { null }

private val defaultRuntimeScope = ViewportRuntimeScope(registerActive = false)

data class MediaControllerHandle(
  val onPlay: () -> Unit = {},
  val onPause: () -> Unit = {},
  val onStop: () -> Unit = {},
  val onSeekTo: (Double) -> Unit = {},
  val onSetMuted: (Boolean) -> Unit = {},
  val onSetVolume: (Float) -> Unit = {},
  val onSetPlaybackRate: (Float) -> Unit = {},
  val onTogglePlay: () -> Unit = {},
  val onToggleMute: () -> Unit = {},
  val onSeekBy: (Double) -> Unit = {},
  val onEnterFullscreen: () -> Unit = {},
  val onExitFullscreen: () -> Unit = {},
  val onToggleFullscreen: () -> Unit = {},
  /**
   * Picture-in-picture (STATE_SEMANTICS.md §23). The baseline `Video` routes these through
   * [MediaSessions], which refuses a node without a clamped `media_pip`.
   */
  val onEnterPip: () -> Unit = {},
  val onExitPip: () -> Unit = {},
  /** Opens the route picker; a no-op without a [RemotePlaybackAdapter] (the Cast module). */
  val onRequestRemotePlayback: () -> Unit = {},
  /** The player's position and state, for the platform media session. */
  val sessionSnapshot: () -> MediaSessionSnapshot = { MediaSessionSnapshot() },
  /** What the player supports beyond playback; a view without Cast does not list REMOTE. */
  val supports: Set<MediaCapability> = emptySet(),
)

object MediaRegistry {
  fun register(
    nodeId: String,
    handle: MediaControllerHandle,
    viewportState: UiViewportState? = null,
  ) {
    if (viewportState != null) {
      viewportState.runtimeScope.mediaRegistry.register(nodeId, handle)
    } else {
      defaultRuntimeScope.mediaRegistry.register(nodeId, handle)
    }
  }

  fun unregister(nodeId: String, viewportState: UiViewportState? = null) {
    if (viewportState != null) {
      viewportState.runtimeScope.mediaRegistry.unregister(nodeId)
    } else {
      defaultRuntimeScope.mediaRegistry.unregister(nodeId)
      for (scope in snapshotActiveScopes()) {
        scope.mediaRegistry.unregister(nodeId)
      }
    }
  }

  fun get(nodeId: String, viewportState: UiViewportState? = null): MediaControllerHandle? {
    if (viewportState != null) {
      return viewportState.runtimeScope.mediaRegistry.get(nodeId)
        ?: defaultRuntimeScope.mediaRegistry.get(nodeId)
    }
    defaultRuntimeScope.mediaRegistry.get(nodeId)?.let {
      return it
    }
    for (scope in snapshotActiveScopes()) {
      scope.mediaRegistry.get(nodeId)?.let {
        return it
      }
    }
    return null
  }

  fun clear(viewportState: UiViewportState? = null) {
    if (viewportState != null) {
      viewportState.runtimeScope.mediaRegistry.clear()
    } else {
      defaultRuntimeScope.mediaRegistry.clear()
      for (scope in snapshotActiveScopes()) {
        scope.mediaRegistry.clear()
      }
    }
  }

  fun dispatch(
    targetId: String,
    command: String,
    seekTimeSeconds: Double = 0.0,
    muted: Boolean = false,
    volume: Float = 1.0f,
    playbackRate: Float = 1.0f,
    viewportState: UiViewportState? = null,
  ): Boolean {
    if (viewportState != null) {
      if (
        viewportState.runtimeScope.mediaRegistry.dispatch(
          targetId,
          command,
          seekTimeSeconds,
          muted,
          volume,
          playbackRate,
        )
      ) {
        return true
      }
      return defaultRuntimeScope.mediaRegistry.dispatch(
        targetId,
        command,
        seekTimeSeconds,
        muted,
        volume,
        playbackRate,
      )
    }
    if (
      defaultRuntimeScope.mediaRegistry.dispatch(
        targetId,
        command,
        seekTimeSeconds,
        muted,
        volume,
        playbackRate,
      )
    ) {
      return true
    }
    for (scope in snapshotActiveScopes()) {
      if (
        scope.mediaRegistry.dispatch(
          targetId,
          command,
          seekTimeSeconds,
          muted,
          volume,
          playbackRate,
        )
      ) {
        return true
      }
    }
    return false
  }
}

object FocusRegistry {
  fun register(
    nodeId: String,
    focusRequester: FocusRequester,
    viewportState: UiViewportState? = null,
  ) {
    if (viewportState != null) {
      viewportState.runtimeScope.focusRegistry.register(nodeId, focusRequester)
    } else {
      defaultRuntimeScope.focusRegistry.register(nodeId, focusRequester)
    }
  }

  fun unregister(nodeId: String, viewportState: UiViewportState? = null) {
    if (viewportState != null) {
      viewportState.runtimeScope.focusRegistry.unregister(nodeId)
    } else {
      defaultRuntimeScope.focusRegistry.unregister(nodeId)
      for (scope in snapshotActiveScopes()) {
        scope.focusRegistry.unregister(nodeId)
      }
    }
  }

  fun registerBlurHandler(viewportState: UiViewportState? = null, handler: (String) -> Unit) {
    if (viewportState != null) {
      viewportState.runtimeScope.focusRegistry.registerBlurHandler(handler)
    }
    defaultRuntimeScope.focusRegistry.registerBlurHandler(handler)
  }

  fun blur(targetId: String, viewportState: UiViewportState? = null) {
    if (viewportState != null && viewportState.runtimeScope.focusRegistry.blur(targetId)) {
      return
    }
    if (defaultRuntimeScope.focusRegistry.blur(targetId)) {
      return
    }
    if (viewportState == null) {
      for (scope in snapshotActiveScopes()) {
        if (scope.focusRegistry.blur(targetId)) return
      }
    }
  }

  fun requestFocus(nodeId: String, viewportState: UiViewportState? = null): Boolean {
    if (viewportState != null) {
      if (viewportState.runtimeScope.focusRegistry.requestFocus(nodeId)) {
        return true
      }
      return defaultRuntimeScope.focusRegistry.requestFocus(nodeId)
    }
    if (defaultRuntimeScope.focusRegistry.requestFocus(nodeId)) {
      return true
    }
    for (scope in snapshotActiveScopes()) {
      if (scope.focusRegistry.requestFocus(nodeId)) {
        return true
      }
    }
    return false
  }
}

object ScrollRegistry {
  data class NodeScrollTarget(
    val scrollState: ScrollState? = null,
    val lazyListState: LazyListState? = null,
    val isHorizontal: Boolean = false,
    /** A flat canvas list ([PerfFlags.flatCanvasLists]) in place of [lazyListState]. */
    val flatListState: FlatListState? = null,
    /** A flat eager scroll view ([FlatScrollView]) in place of [scrollState]. */
    val flatScrollView: FlatScrollView? = null,
  )

  /** A stable, collision-free id for [viewportState]; `""` when there is none. */
  fun idFor(viewportState: UiViewportState?): String =
    viewportState?.runtimeScope?.scrollViewportId ?: ""

  private val elementYCoordinates = ConcurrentHashMap<String, ConcurrentHashMap<String, Float>>()
  private val elementLayoutCoordinates =
    ConcurrentHashMap<String, ConcurrentHashMap<String, LayoutCoordinates>>()
  private val scrollViewYCoordinates = ConcurrentHashMap<String, Float>()
  private val scrollViewLayoutCoordinates = ConcurrentHashMap<String, LayoutCoordinates>()
  private val activeScrollStates = ConcurrentHashMap<String, ScrollState>()
  private val lazyScrollTargets =
    ConcurrentHashMap<String, CopyOnWriteArrayList<LazyScrollTarget>>()

  internal fun clearViewport(viewportId: String) {
    clear(viewportId)
  }

  fun registerCoordinate(viewportId: String, elementId: String, yOffset: Float) {
    val map = elementYCoordinates.getOrPut(viewportId) { ConcurrentHashMap() }
    map[elementId] = yOffset
  }

  /**
   * Records a placed node's [LayoutCoordinates] reference without computing root-space matrix
   * transforms on placement or scroll frames. The absolute Y offset is resolved lazily in
   * [getCoordinate] only when a scroll action targets [elementId].
   */
  fun registerLayoutCoordinates(
    viewportId: String,
    elementId: String,
    coordinates: LayoutCoordinates,
  ) {
    if (viewportId.isEmpty() || elementId.isEmpty()) return
    val map = elementLayoutCoordinates.getOrPut(viewportId) { ConcurrentHashMap() }
    map[elementId] = coordinates
  }

  fun getCoordinate(viewportId: String, elementId: String): Float? {
    elementYCoordinates[viewportId]?.get(elementId)?.let {
      return it
    }
    val coordinates = elementLayoutCoordinates[viewportId]?.get(elementId) ?: return null
    if (!coordinates.isAttached) return null
    val yInRoot = coordinates.positionInRoot().y
    val currentScroll = activeScrollStates[viewportId]?.value ?: 0
    return yInRoot + currentScroll
  }

  fun registerScrollViewPosition(viewportId: String, yOffset: Float) {
    scrollViewYCoordinates[viewportId] = yOffset
  }

  /**
   * Records a ScrollView's [LayoutCoordinates] reference so its root Y position is only computed on
   * demand in [getScrollViewPosition].
   */
  fun registerScrollViewCoordinates(viewportId: String, coordinates: LayoutCoordinates) {
    if (viewportId.isEmpty()) return
    scrollViewLayoutCoordinates[viewportId] = coordinates
  }

  fun getScrollViewPosition(viewportId: String): Float? {
    scrollViewYCoordinates[viewportId]?.let {
      return it
    }
    val coordinates = scrollViewLayoutCoordinates[viewportId] ?: return null
    if (!coordinates.isAttached) return null
    return coordinates.positionInRoot().y
  }

  fun registerScrollState(viewportId: String, scrollState: ScrollState) {
    if (viewportId.isEmpty()) return
    activeScrollStates[viewportId] = scrollState
  }

  fun unregisterScrollState(viewportId: String, scrollState: ScrollState) {
    if (viewportId.isEmpty()) return
    activeScrollStates.remove(viewportId, scrollState)
  }

  fun getScrollState(viewportId: String): ScrollState? = activeScrollStates[viewportId]

  /**
   * Whether [viewportId] has a vertical scroll container that scroll-to-id can drive: the eager
   * root [ScrollState] or a lazy ScrollView ([registerLazyScrollTarget]). Nodes with an id only
   * record their coordinates ([registerLayoutCoordinates]) while this holds.
   */
  fun hasScrollContainer(viewportId: String): Boolean =
    activeScrollStates.containsKey(viewportId) ||
      lazyScrollTargets[viewportId]?.isNotEmpty() == true

  /** Registers a composed lazy ScrollView of [viewportId] as a scroll-to-id target. */
  internal fun registerLazyScrollTarget(viewportId: String, target: LazyScrollTarget) {
    if (viewportId.isEmpty()) return
    lazyScrollTargets.getOrPut(viewportId) { CopyOnWriteArrayList() }.addIfAbsent(target)
  }

  internal fun unregisterLazyScrollTarget(viewportId: String, target: LazyScrollTarget) {
    lazyScrollTargets[viewportId]?.remove(target)
  }

  /**
   * The lazy ScrollView of [viewportId] whose items contain the node with id [targetId], with that
   * item's index, or null when no lazy list of the viewport contains it.
   */
  internal fun findLazyScrollTarget(
    viewportId: String,
    targetId: String,
  ): Pair<LazyScrollTarget, Int>? {
    if (viewportId.isEmpty() || targetId.isEmpty()) return null
    val targets = lazyScrollTargets[viewportId] ?: return null
    for (target in targets) {
      val index = target.indexOfId(targetId) ?: continue
      return target to index
    }
    return null
  }

  /**
   * [findLazyScrollTarget], but only a lazy ScrollView with an item that is, or holds, the node
   * ([LazyScrollTarget.itemIndexOfId]): null until the ScrollView has re-planned with rows mounted
   * since its last composition.
   */
  internal fun findLazyScrollItem(
    viewportId: String,
    targetId: String,
  ): Pair<LazyScrollTarget, Int>? {
    if (viewportId.isEmpty() || targetId.isEmpty()) return null
    val targets = lazyScrollTargets[viewportId] ?: return null
    for (target in targets) {
      val index = target.itemIndexOfId(targetId) ?: continue
      return target to index
    }
    return null
  }

  /**
   * Scrolls a lazy ScrollView so the node with id [targetId] lands where [alignBlock] asks, with
   * the same geometry as the eager path in `ActionDispatcher` (its top edge at the viewport's top
   * for `start`, at the middle for `center`, at the bottom for `end`).
   *
   * The node may not be composed, so this first brings its item ([index]) on screen with
   * `scrollToItem`, then corrects by the node's measured offset (its registered coordinates, or the
   * item's lazy-layout offset when the node recorded none). Returns false if [index] is stale.
   */
  internal suspend fun scrollLazyToId(
    viewportId: String,
    target: LazyScrollTarget,
    index: Int,
    targetId: String,
    animated: Boolean,
    alignBlock: String,
  ): Boolean =
    kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) {
      val eager = target.eagerFlat
      if (eager != null) {
        val itemTop = eager.columnView.entryTopPx(index) ?: return@withContext false
        val offsetInViewport = (itemTop - eager.scrollY).toFloat()
        val delta =
          when (alignBlock) {
            "center" -> offsetInViewport - eager.height / 2f
            "end" -> offsetInViewport - eager.height
            else -> offsetInViewport
          }
        if (delta != 0f) {
          val dy = delta.toInt()
          if (animated) eager.smoothScrollBy(0, dy) else eager.scrollBy(0, dy)
        }
        return@withContext true
      }
      val flat = target.flat
      if (flat != null) {
        return@withContext scrollFlatListToId(
          viewportId,
          flat,
          index,
          targetId,
          animated,
          alignBlock,
        )
      }
      val state = target.state ?: return@withContext false
      if (index < 0 || index >= state.layoutInfo.totalItemsCount) return@withContext false
      val visible = state.layoutInfo.visibleItemsInfo.any { it.index == index }
      if (!visible) {
        if (animated) state.animateScrollToItem(index) else state.scrollToItem(index)
      }
      var nodeCoordinates =
        elementLayoutCoordinates[viewportId]?.get(targetId)?.takeIf { it.isAttached }
      if (!visible && nodeCoordinates == null) {
        withFrameNanos {}
        nodeCoordinates =
          elementLayoutCoordinates[viewportId]?.get(targetId)?.takeIf { it.isAttached }
      }
      val listCoordinates = target.coordinates?.takeIf { it.isAttached }
      val info = state.layoutInfo
      val offsetInViewport: Float =
        if (nodeCoordinates != null && listCoordinates != null) {
          nodeCoordinates.positionInRoot().y - listCoordinates.positionInRoot().y
        } else {
          val item =
            info.visibleItemsInfo.firstOrNull { it.index == index } ?: return@withContext true
          // Item offsets count from the content start; the viewport starts `beforeContentPadding`
          // earlier (`viewportStartOffset` is its negation).
          (item.offset - info.viewportStartOffset).toFloat()
        }
      val viewportHeight = info.viewportSize.height.toFloat()
      val delta =
        when (alignBlock) {
          "center" -> offsetInViewport - viewportHeight / 2f
          "end" -> offsetInViewport - viewportHeight
          else -> offsetInViewport
        }
      if (delta != 0f) {
        if (animated) state.animateScrollBy(delta) else state.scrollBy(delta)
      }
      true
    }

  /**
   * [scrollLazyToId] for a flat canvas list: brings item [index] on screen, then corrects by the
   * node's offset from the list's top edge. Item content lives in ComposeView holders, so offsets
   * are compared in window coordinates rather than per-root `positionInRoot`.
   */
  private suspend fun scrollFlatListToId(
    viewportId: String,
    flat: FlatListState,
    index: Int,
    targetId: String,
    animated: Boolean,
    alignBlock: String,
  ): Boolean {
    val rv = flat.view ?: return false
    val count = rv.adapter?.itemCount ?: 0
    if (index < 0 || index >= count) return false
    val layoutManager = rv.layoutManager ?: return false
    var itemView = layoutManager.findViewByPosition(index)
    if (itemView == null) {
      flat.scrollToItem(index)
      withFrameNanos {}
      itemView = layoutManager.findViewByPosition(index)
    }
    val nodeCoordinates =
      elementLayoutCoordinates[viewportId]?.get(targetId)?.takeIf { it.isAttached }
    val offsetInViewport: Float =
      if (nodeCoordinates != null) {
        val listInWindow = IntArray(2)
        rv.getLocationInWindow(listInWindow)
        nodeCoordinates.positionInWindow().y - listInWindow[1]
      } else {
        (itemView ?: return true).top.toFloat()
      }
    val delta =
      when (alignBlock) {
        "center" -> offsetInViewport - rv.height / 2f
        "end" -> offsetInViewport - rv.height
        else -> offsetInViewport
      }
    if (delta != 0f) flat.scrollBy(delta, animated)
    return true
  }

  /** The first lazy ScrollView of [viewportId], the root-scroll fallback of [scrollNode]. */
  internal fun firstLazyScrollTarget(viewportId: String): LazyScrollTarget? =
    lazyScrollTargets[viewportId]?.firstOrNull()

  fun registerNodeScrollState(
    nodeId: String,
    scrollState: ScrollState,
    isHorizontal: Boolean = false,
    viewportState: UiViewportState? = null,
  ) {
    if (viewportState != null) {
      viewportState.runtimeScope.scrollRegistry.registerNodeScrollState(
        nodeId,
        scrollState,
        isHorizontal,
      )
    } else {
      defaultRuntimeScope.scrollRegistry.registerNodeScrollState(nodeId, scrollState, isHorizontal)
    }
  }

  fun registerNodeLazyListState(
    nodeId: String,
    lazyListState: LazyListState,
    isHorizontal: Boolean = false,
    viewportState: UiViewportState? = null,
  ) {
    if (viewportState != null) {
      viewportState.runtimeScope.scrollRegistry.registerNodeLazyListState(
        nodeId,
        lazyListState,
        isHorizontal,
      )
    } else {
      defaultRuntimeScope.scrollRegistry.registerNodeLazyListState(
        nodeId,
        lazyListState,
        isHorizontal,
      )
    }
  }

  /** Registers a flat canvas list ScrollView ([PerfFlags.flatCanvasLists]) by node id. */
  fun registerNodeFlatListState(
    nodeId: String,
    flatListState: FlatListState,
    viewportState: UiViewportState? = null,
  ) {
    val registry = viewportState?.runtimeScope?.scrollRegistry ?: defaultRuntimeScope.scrollRegistry
    registry.registerNodeFlatListState(nodeId, flatListState)
  }

  /** Registers an eager flat ScrollView ([FlatScrollView]) by node id. */
  fun registerNodeFlatScrollView(
    nodeId: String,
    flatScrollView: FlatScrollView,
    viewportState: UiViewportState? = null,
  ) {
    val registry = viewportState?.runtimeScope?.scrollRegistry ?: defaultRuntimeScope.scrollRegistry
    registry.registerNodeFlatScrollView(nodeId, flatScrollView)
  }

  fun unregisterNodeScrollTarget(nodeId: String, viewportState: UiViewportState? = null) {
    if (viewportState != null) {
      viewportState.runtimeScope.scrollRegistry.unregisterNodeScrollTarget(nodeId)
    } else {
      defaultRuntimeScope.scrollRegistry.unregisterNodeScrollTarget(nodeId)
      for (scope in snapshotActiveScopes()) {
        scope.scrollRegistry.unregisterNodeScrollTarget(nodeId)
      }
    }
  }

  fun getNodeScrollTarget(
    nodeId: String,
    viewportState: UiViewportState? = null,
  ): NodeScrollTarget? {
    if (nodeId.isEmpty()) return null
    if (viewportState != null) {
      return viewportState.runtimeScope.scrollRegistry.getNodeScrollTarget(nodeId)
        ?: defaultRuntimeScope.scrollRegistry.getNodeScrollTarget(nodeId)
    }
    defaultRuntimeScope.scrollRegistry.getNodeScrollTarget(nodeId)?.let {
      return it
    }
    for (scope in snapshotActiveScopes()) {
      scope.scrollRegistry.getNodeScrollTarget(nodeId)?.let {
        return it
      }
    }
    return null
  }

  suspend fun scrollNode(
    targetNodeId: String,
    viewportId: String,
    x: Float,
    y: Float,
    deltaX: Float,
    deltaY: Float,
    relative: Boolean,
    animated: Boolean,
    durationMs: Int? = null,
    viewportState: UiViewportState? = null,
  ) {
    val nodeTarget =
      if (targetNodeId.isNotEmpty()) getNodeScrollTarget(targetNodeId, viewportState) else null
    if (nodeTarget != null) {
      val sState = nodeTarget.scrollState
      val lState = nodeTarget.lazyListState
      val axisAbs =
        if (nodeTarget.isHorizontal) {
          if (x != 0f) x else y
        } else {
          if (y != 0f) y else x
        }
      val axisDelta =
        if (nodeTarget.isHorizontal) {
          if (deltaX != 0f) deltaX else deltaY
        } else {
          if (deltaY != 0f) deltaY else deltaX
        }
      if (sState != null) {
        val targetPos = if (relative) (sState.value + axisDelta).toInt() else axisAbs.toInt()
        if (animated) {
          if (durationMs != null && durationMs > 0) {
            sState.animateScrollTo(
              targetPos,
              androidx.compose.animation.core.tween(durationMillis = durationMs),
            )
          } else {
            sState.animateScrollTo(targetPos)
          }
        } else {
          sState.scrollTo(targetPos)
        }
        return
      }
      val fState = nodeTarget.flatListState
      if (fState != null) {
        if (relative) {
          fState.scrollBy(axisDelta, animated)
        } else {
          fState.scrollToItem(0, axisAbs.toInt().coerceAtLeast(0))
        }
        return
      }
      val fScroll = nodeTarget.flatScrollView
      if (fScroll != null) {
        if (relative) {
          val dy = axisDelta.toInt()
          if (animated) fScroll.smoothScrollBy(0, dy) else fScroll.scrollBy(0, dy)
        } else {
          val targetY = axisAbs.toInt().coerceAtLeast(0)
          if (animated) fScroll.smoothScrollTo(0, targetY) else fScroll.scrollTo(0, targetY)
        }
        return
      }
      if (lState != null) {
        if (relative) {
          val targetOffset =
            (lState.firstVisibleItemScrollOffset + axisDelta).toInt().coerceAtLeast(0)
          if (animated) {
            lState.animateScrollToItem(lState.firstVisibleItemIndex, targetOffset)
          } else {
            lState.scrollToItem(lState.firstVisibleItemIndex, targetOffset)
          }
        } else {
          val targetOffset = axisAbs.toInt().coerceAtLeast(0)
          if (animated) {
            lState.animateScrollToItem(0, targetOffset)
          } else {
            lState.scrollToItem(0, targetOffset)
          }
        }
        return
      }
    }

    // A lazy root ScrollView has no absolute pixel position; mirror the per-node lazy handling
    // above (relative = scroll by the delta, absolute = offset from the first item). Prefer it
    // when composed so a nested eager ScrollView does not steal root scroll commands.
    val lazyRoot = if (viewportId.isNotEmpty()) firstLazyScrollTarget(viewportId) else null
    val eagerRoot = lazyRoot?.eagerFlat
    if (eagerRoot != null) {
      if (relative) {
        val dy = (if (deltaY != 0f) deltaY else deltaX).toInt()
        if (animated) eagerRoot.smoothScrollBy(0, dy) else eagerRoot.scrollBy(0, dy)
      } else {
        val targetY = (if (y != 0f) y else x).toInt().coerceAtLeast(0)
        if (animated) eagerRoot.smoothScrollTo(0, targetY) else eagerRoot.scrollTo(0, targetY)
      }
      return
    }
    val flatRoot = lazyRoot?.flat
    if (flatRoot != null) {
      if (relative) {
        flatRoot.scrollBy(if (deltaY != 0f) deltaY else deltaX, animated)
      } else {
        flatRoot.scrollToItem(0, (if (y != 0f) y else x).toInt().coerceAtLeast(0))
      }
      return
    }
    val lazyRootState = lazyRoot?.state
    if (lazyRootState != null) {
      val lState = lazyRootState
      if (relative) {
        val d = if (deltaY != 0f) deltaY else deltaX
        if (animated) lState.animateScrollBy(d) else lState.scrollBy(d)
      } else {
        val targetOffset = (if (y != 0f) y else x).toInt().coerceAtLeast(0)
        if (animated) {
          lState.animateScrollToItem(0, targetOffset)
        } else {
          lState.scrollToItem(0, targetOffset)
        }
      }
      return
    }

    val rootScrollState = if (viewportId.isNotEmpty()) getScrollState(viewportId) else null
    if (rootScrollState != null) {
      val targetPos =
        if (relative) {
          val d = if (deltaY != 0f) deltaY else deltaX
          (rootScrollState.value + d).toInt()
        } else {
          val a = if (y != 0f) y else x
          a.toInt()
        }
      if (animated) {
        rootScrollState.animateScrollTo(targetPos)
      } else {
        rootScrollState.scrollTo(targetPos)
      }
    }
  }

  fun clear(viewportId: String) {
    elementYCoordinates.remove(viewportId)
    elementLayoutCoordinates.remove(viewportId)
    scrollViewYCoordinates.remove(viewportId)
    scrollViewLayoutCoordinates.remove(viewportId)
    activeScrollStates.remove(viewportId)
    lazyScrollTargets.remove(viewportId)
  }
}

class ScopedFocusRegistry {
  private val focusRequesters = ConcurrentHashMap<String, FocusRequester>()
  @Volatile private var blurHandler: ((String) -> Unit)? = null

  fun register(nodeId: String, focusRequester: FocusRequester) {
    if (nodeId.isNotEmpty()) {
      focusRequesters[nodeId] = focusRequester
    }
  }

  fun unregister(nodeId: String) {
    focusRequesters.remove(nodeId)
  }

  fun registerBlurHandler(handler: (String) -> Unit) {
    blurHandler = handler
  }

  fun blur(targetId: String): Boolean {
    val handler = blurHandler ?: return false
    return try {
      handler.invoke(targetId)
      true
    } catch (e: Exception) {
      Log.w("Failed to blur focus target: ${e.message}")
      false
    }
  }

  fun requestFocus(nodeId: String): Boolean {
    val requester = focusRequesters[nodeId] ?: return false
    return try {
      requester.requestFocus()
      true
    } catch (e: Exception) {
      Log.w("Failed to request focus: ${e.message}")
      false
    }
  }

  fun hasTarget(nodeId: String): Boolean = focusRequesters.containsKey(nodeId)

  fun clear() {
    focusRequesters.clear()
    blurHandler = null
  }
}

class ScopedScrollRegistry {
  private val nodeScrollTargets = ConcurrentHashMap<String, ScrollRegistry.NodeScrollTarget>()

  fun registerNodeScrollState(
    nodeId: String,
    scrollState: ScrollState,
    isHorizontal: Boolean = false,
  ) {
    if (nodeId.isNotEmpty()) {
      nodeScrollTargets[nodeId] =
        ScrollRegistry.NodeScrollTarget(scrollState = scrollState, isHorizontal = isHorizontal)
    }
  }

  fun registerNodeLazyListState(
    nodeId: String,
    lazyListState: LazyListState,
    isHorizontal: Boolean = false,
  ) {
    if (nodeId.isNotEmpty()) {
      nodeScrollTargets[nodeId] =
        ScrollRegistry.NodeScrollTarget(lazyListState = lazyListState, isHorizontal = isHorizontal)
    }
  }

  fun registerNodeFlatListState(nodeId: String, flatListState: FlatListState) {
    if (nodeId.isNotEmpty()) {
      nodeScrollTargets[nodeId] = ScrollRegistry.NodeScrollTarget(flatListState = flatListState)
    }
  }

  fun registerNodeFlatScrollView(nodeId: String, flatScrollView: FlatScrollView) {
    if (nodeId.isNotEmpty()) {
      nodeScrollTargets[nodeId] = ScrollRegistry.NodeScrollTarget(flatScrollView = flatScrollView)
    }
  }

  fun unregisterNodeScrollTarget(nodeId: String) {
    nodeScrollTargets.remove(nodeId)
  }

  fun getNodeScrollTarget(nodeId: String): ScrollRegistry.NodeScrollTarget? =
    nodeScrollTargets[nodeId]

  fun clear() {
    nodeScrollTargets.clear()
  }
}

class ScopedMediaRegistry {
  private val controllers = ConcurrentHashMap<String, MediaControllerHandle>()

  fun register(nodeId: String, handle: MediaControllerHandle) {
    if (nodeId.isNotEmpty()) {
      controllers[nodeId] = handle
    }
  }

  fun unregister(nodeId: String) {
    controllers.remove(nodeId)
  }

  fun get(nodeId: String): MediaControllerHandle? = controllers[nodeId]

  fun clear() {
    controllers.clear()
  }

  fun dispatch(
    targetId: String,
    command: String,
    seekTimeSeconds: Double = 0.0,
    muted: Boolean = false,
    volume: Float = 1.0f,
    playbackRate: Float = 1.0f,
  ): Boolean {
    val handle = controllers[targetId] ?: return false
    when (command) {
      "play",
      "0",
      "MEDIA_COMMAND_PLAY" -> handle.onPlay()
      "pause",
      "1",
      "MEDIA_COMMAND_PAUSE" -> handle.onPause()
      "stop",
      "2",
      "MEDIA_COMMAND_STOP" -> handle.onStop()
      "seek",
      "3",
      "MEDIA_COMMAND_SEEK" -> handle.onSeekTo(seekTimeSeconds)
      "set_muted",
      "setMuted",
      "4",
      "MEDIA_COMMAND_SET_MUTED" -> handle.onSetMuted(muted)
      "set_volume",
      "setVolume",
      "5",
      "MEDIA_COMMAND_SET_VOLUME" -> handle.onSetVolume(volume.coerceIn(0f, 1f))
      "set_playback_rate",
      "setPlaybackRate",
      "6",
      "MEDIA_COMMAND_SET_PLAYBACK_RATE" ->
        handle.onSetPlaybackRate(playbackRate.coerceIn(0.25f, 4.0f))
      "toggle_play",
      "togglePlay",
      "7",
      "MEDIA_COMMAND_TOGGLE_PLAY" -> handle.onTogglePlay()
      "toggle_mute",
      "toggleMute",
      "8",
      "MEDIA_COMMAND_TOGGLE_MUTE" -> handle.onToggleMute()
      "seek_relative",
      "seekRelative",
      "seekBy",
      "9",
      "MEDIA_COMMAND_SEEK_RELATIVE" -> handle.onSeekBy(seekTimeSeconds)
      "enter_fullscreen",
      "enterFullscreen",
      "10",
      "MEDIA_COMMAND_ENTER_FULLSCREEN" -> handle.onEnterFullscreen()
      "exit_fullscreen",
      "exitFullscreen",
      "11",
      "MEDIA_COMMAND_EXIT_FULLSCREEN" -> handle.onExitFullscreen()
      "toggle_fullscreen",
      "toggleFullscreen",
      "12",
      "MEDIA_COMMAND_TOGGLE_FULLSCREEN" -> handle.onToggleFullscreen()
      "enter_pip",
      "enterPip",
      "13",
      "MEDIA_COMMAND_ENTER_PIP" -> handle.onEnterPip()
      "exit_pip",
      "exitPip",
      "14",
      "MEDIA_COMMAND_EXIT_PIP" -> handle.onExitPip()
      "request_remote_playback",
      "requestRemotePlayback",
      "15",
      "MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK" -> handle.onRequestRemotePlayback()
      else -> return false
    }
    return true
  }
}

class ScopedLfhCache {
  private val recentLfhs = java.util.LinkedHashSet<String>()

  @Synchronized
  fun addLfh(lfh: String) {
    if (lfh.isEmpty()) return
    recentLfhs.remove(lfh)
    recentLfhs.add(lfh)
    while (recentLfhs.size > 16) {
      val it = recentLfhs.iterator()
      if (it.hasNext()) {
        it.next()
        it.remove()
      }
    }
  }

  @Synchronized fun getLfhHeaderValue(): String = recentLfhs.joinToString(",")

  @Synchronized
  fun clear() {
    recentLfhs.clear()
  }
}
