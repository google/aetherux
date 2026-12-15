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

import android.annotation.SuppressLint
import android.content.Context
import android.view.ViewGroup
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionContext
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCompositionContext
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.rememberNestedScrollInteropConnection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.viewinterop.AndroidView
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.ListUpdateCallback
import androidx.recyclerview.widget.RecyclerView
import dalvik.annotation.optimization.CriticalNative
import kotlin.math.roundToInt

// Flat canvas list host (PerfFlags.flatCanvasLists), option B of the flat canvas plan.
//
// A lazily planned vertical ScrollView ([LazyScrollPlan]) is hosted in a RecyclerView inside an
// AndroidView instead of a LazyColumn. Phase 0 measured the RecyclerView floor well below the
// LazyColumn floor on the same display-list card (6.94 vs 12.34 main-thread ms / 1000 dp on a
// Pixel 8), so the list itself runs on Views.
//
// Items have two holder kinds, chosen per item by view type:
// - FLAT: a [FlatHostView] that replays the item's Rust-built [FlatScene] (layout, paint,
//   glyphs, hit regions, a11y nodes, hybrid mounts) without composing it. Used when the scene
//   builds (FLAT_PURE / FLAT_HYBRID items whose layout and paint the core can reproduce).
// - COMPOSE: a ComposeView holder whose composition has the list's composition as parent
//   (`setParentCompositionContext`), so theme, `LocalViewportState`, density, layout direction and
//   every other CompositionLocal reach the item exactly as in a LazyColumn item. The item body is
//   the same composable the LazyColumn path uses. Placeholders and every item whose scene falls
//   back use it.
//
// The view type must not change between `getItemViewType` and bind, so the adapter decides FLAT by
// building the scene in `getItemViewType` and keeps it per item handle, valid for one tree revision
// and environment; bind then uses that scene. Each item's flat mode (`nativeGetSubtreeFlatMode`)
// is still counted in [FlatListState.modeCounts] when it is bound.

/** `FLAT_MODE_*` in `upb_node_tree.rs`: the whole item can be drawn from a Rust display list. */
const val FLAT_MODE_PURE = 0

/** A flat item with one or two definite-size native leaves (video, native view, ...). */
const val FLAT_MODE_HYBRID = 1

/** The item needs the Compose renderer. */
const val FLAT_MODE_COMPOSE = 2

/**
 * Returns the first and last visible adapter positions of [rv] packed into a `Long` (`(first shl
 * 32) or (last and 0xFFFF_FFFFL)`), or `(NO_POSITION, NO_POSITION)` when nothing is laid out.
 *
 * When `clipToPadding` is false (the [FlatRecyclerView] default), every attached child is within
 * the padded viewport, so reading the first and last attached child's adapter position avoids two
 * separate `OrientationHelper` child walks in `LinearLayoutManager`.
 */
private fun packedVisibleBounds(rv: RecyclerView): Long {
  val childCount = rv.childCount
  if (childCount <= 0) {
    return (RecyclerView.NO_POSITION.toLong() shl 32) or
      (RecyclerView.NO_POSITION.toLong() and 0xFFFF_FFFFL)
  }
  if (!rv.clipToPadding) {
    val first = rv.getChildAdapterPosition(rv.getChildAt(0))
    val last = rv.getChildAdapterPosition(rv.getChildAt(childCount - 1))
    if (first != RecyclerView.NO_POSITION && last != RecyclerView.NO_POSITION) {
      val lo = minOf(first, last)
      val hi = maxOf(first, last)
      return (lo.toLong() shl 32) or (hi.toLong() and 0xFFFF_FFFFL)
    }
  }
  val lm = rv.layoutManager as? LinearLayoutManager
  val first = lm?.findFirstVisibleItemPosition() ?: RecyclerView.NO_POSITION
  val last = lm?.findLastVisibleItemPosition() ?: RecyclerView.NO_POSITION
  return (first.toLong() shl 32) or (last.toLong() and 0xFFFF_FFFFL)
}

/**
 * Observable scroll position of a flat canvas list, the [FlatRecyclerView] counterpart of
 * `LazyListState`: what `onEndReached`, windowed-repeater loading and the scroll registry read.
 * Updated from the RecyclerView's layout and scroll callbacks, on the main thread.
 */
class FlatListState {
  private var _firstVisibleIndex = 0
  private var _lastVisibleIndex = -1
  private var _totalItems = 0
  private var _canScrollForward = false
  private var _canScrollBackward = false
  private var _isScrollInProgress = false
  private var _rawFirstVisible = RecyclerView.NO_POSITION
  private var _rawLastVisible = RecyclerView.NO_POSITION
  private var boundsDirty = false

  /** Adapter position of the first (partly) visible item, or 0 when nothing is laid out. */
  val firstVisibleIndex: Int
    get() {
      syncIfDirty()
      return _firstVisibleIndex
    }

  /** Adapter position of the last (partly) visible item, or -1 when nothing is laid out. */
  val lastVisibleIndex: Int
    get() {
      syncIfDirty()
      return _lastVisibleIndex
    }

  /** Number of items in the adapter. */
  val totalItems: Int
    get() {
      syncIfDirty()
      return _totalItems
    }

  val canScrollForward: Boolean
    get() {
      syncIfDirty()
      return _canScrollForward
    }

  val canScrollBackward: Boolean
    get() {
      syncIfDirty()
      return _canScrollBackward
    }

  /** Whether the list is being dragged or is settling. */
  val isScrollInProgress: Boolean
    get() {
      syncIfDirty()
      return _isScrollInProgress
    }

  /** The attached RecyclerView, or null while it is not composed. */
  internal var view: FlatRecyclerView? = null

  /** Item notifications sent by the adapter so far, for tests and benchmarks. */
  internal val updates = FlatListUpdateCounts()

  /**
   * How many bound items had each flat mode, indexed by `FLAT_MODE_*` (index 3 counts reads that
   * failed). Counted once per bind.
   */
  internal val modeCounts = IntArray(4)

  /** Flat versus Compose binds, scene builds and fallbacks, for tests and diagnostics. */
  internal val flat = FlatHostCounts()

  /** Raw first and last visible adapter positions (`NO_POSITION` when nothing is laid out). */
  internal val rawFirstVisible: Int
    get() {
      syncIfDirty()
      return _rawFirstVisible
    }

  internal val rawLastVisible: Int
    get() {
      syncIfDirty()
      return _rawLastVisible
    }

  @Volatile internal var observeInComposition = false
  private var snapshotTick by mutableIntStateOf(0)

  /**
   * Subscribes the calling Compose `derivedStateOf` or `snapshotFlow` to scroll state changes. When
   * no composition observer is registered (`onEndReached` and windowed repeaters absent), scroll
   * steps mark the state dirty and defer child-bound queries until a caller reads a property.
   */
  internal fun observeScrollState() {
    if (!observeInComposition) {
      observeInComposition = true
      syncIfDirty()
    }
    snapshotTick
  }

  internal fun markDirty() {
    boundsDirty = true
  }

  private fun syncIfDirty() {
    if (boundsDirty) {
      val rv = view
      if (rv != null) {
        sync(rv)
      } else {
        boundsDirty = false
      }
    }
  }

  internal fun sync(rv: RecyclerView) {
    boundsDirty = false
    if (rv.layoutManager !is LinearLayoutManager) return
    val packed = packedVisibleBounds(rv)
    val first = (packed ushr 32).toInt()
    val last = packed.toInt()
    val count = rv.adapter?.itemCount ?: 0
    val firstIdx = if (first == RecyclerView.NO_POSITION) 0 else first
    // When mid-list (first > 0 or last < count - 1), offscreen items exist in that direction, so
    // scrollability is known without walking the child hierarchy via canScrollVertically().
    val hasHeight = rv.height > 0
    val forward = if (hasHeight && last in 0 until count - 1) true else rv.canScrollVertically(1)
    val backward = if (hasHeight && first > 0) true else rv.canScrollVertically(-1)
    val inProgress = rv.scrollState != RecyclerView.SCROLL_STATE_IDLE

    _rawFirstVisible = first
    _rawLastVisible = last
    var changed = false
    if (_firstVisibleIndex != firstIdx) {
      _firstVisibleIndex = firstIdx
      changed = true
    }
    if (_lastVisibleIndex != last) {
      _lastVisibleIndex = last
      changed = true
    }
    if (_totalItems != count) {
      _totalItems = count
      changed = true
    }
    if (_canScrollForward != forward) {
      _canScrollForward = forward
      changed = true
    }
    if (_canScrollBackward != backward) {
      _canScrollBackward = backward
      changed = true
    }
    if (_isScrollInProgress != inProgress) {
      _isScrollInProgress = inProgress
      changed = true
    }
    if (changed && observeInComposition) {
      snapshotTick++
    }
  }

  /**
   * Scrolls so item [index] starts [offsetPx] above the top of the list, like
   * `LazyListState.scrollToItem`. [animated] smooth-scrolls when there is no offset.
   */
  fun scrollToItem(index: Int, offsetPx: Int = 0, animated: Boolean = false) {
    val rv = view ?: return
    val count = rv.adapter?.itemCount ?: 0
    if (count == 0) return
    val target = index.coerceIn(0, count - 1)
    if (animated && offsetPx == 0) {
      rv.smoothScrollToPosition(target)
    } else {
      (rv.layoutManager as? LinearLayoutManager)?.scrollToPositionWithOffset(target, -offsetPx)
    }
  }

  /** Scrolls by [deltaPx] (positive moves the content up), like `ScrollableState.scrollBy`. */
  fun scrollBy(deltaPx: Float, animated: Boolean = false) {
    val rv = view ?: return
    val dy = deltaPx.roundToInt()
    if (dy == 0) return
    if (animated) rv.smoothScrollBy(0, dy) else rv.scrollBy(0, dy)
  }

  /**
   * The attached item views with their adapter positions, in layout order. For tests, which do not
   * depend on RecyclerView directly.
   */
  internal fun attachedItemsForTest(): List<Pair<Int, android.view.View>> {
    val rv = view ?: return emptyList()
    return (0 until rv.childCount).map {
      val child = rv.getChildAt(it)
      rv.getChildAdapterPosition(child) to child
    }
  }

  /** Renders every item through Compose ([force]) or lets flat items use the View host again. */
  internal fun setForceComposeForTest(force: Boolean) {
    (view?.adapter as? FlatPlanAdapter)?.apply {
      forceCompose = force
      refreshFlatItems(force = true)
    }
  }

  /** Snapshot of flat/hybrid/compose binding, scene build, and hybrid pool counters. */
  data class Diagnostics(
    val pureBinds: Int,
    val hybridBinds: Int,
    val composeModeBinds: Int,
    val flatHolderBinds: Int,
    val composeHolderBinds: Int,
    val sceneBuilds: Int,
    val memoHits: Int,
    val fallbacks: Int,
    val downgradedSkips: Int,
    val staticComposeSkips: Int,
    val dataUpdateRebinds: Int,
    val hybridPoolCreated: Int,
    val hybridPoolPooled: Int,
  )

  /** Returns a point-in-time snapshot of the list's flat/hybrid/compose diagnostics. */
  fun diagnosticsSnapshot(): Diagnostics {
    val pool = (view?.adapter as? FlatPlanAdapter)?.hybridPool
    return Diagnostics(
      pureBinds = modeCounts[FLAT_MODE_PURE],
      hybridBinds = modeCounts[FLAT_MODE_HYBRID],
      composeModeBinds = modeCounts[FLAT_MODE_COMPOSE],
      flatHolderBinds = flat.flatBinds,
      composeHolderBinds = flat.composeBinds,
      sceneBuilds = flat.sceneBuilds,
      memoHits = flat.memoHits,
      fallbacks = flat.fallbacks,
      downgradedSkips = flat.downgradedSkips,
      staticComposeSkips = flat.staticComposeSkips,
      dataUpdateRebinds = flat.dataUpdateRebinds,
      hybridPoolCreated = pool?.createdCount ?: 0,
      hybridPoolPooled = pool?.pooledCount ?: 0,
    )
  }

  /** Resets per-bind and per-build diagnostic counters (e.g. after benchmark warmup). */
  fun resetDiagnostics() {
    modeCounts.fill(0)
    flat.reset()
  }
}

/** Running totals of the fine-grained notifications a [FlatPlanAdapter] has sent. */
internal class FlatListUpdateCounts {
  var inserted = 0
  var removed = 0
  var moved = 0
  var changed = 0
  /** Plans submitted that needed no notification at all. */
  var unchangedSubmits = 0
}

/** What a [FlatPlanAdapter] did with its items: holder kinds bound and scenes built. */
internal class FlatHostCounts {
  /** Binds of FLAT holders ([FlatHostView]). */
  var flatBinds = 0
  /** Binds of COMPOSE holders (placeholders and fallbacks included). */
  var composeBinds = 0
  /** Native scene builds on the UI thread (each a scene cache hit or a build in Rust). */
  var sceneBuilds = 0
  /** View-type decisions answered from the per-item scene memo. */
  var memoHits = 0
  /** Builds that fell back to Compose. */
  var fallbacks = 0
  /** Fallbacks per reason bit: index `i` counts fallbacks whose reasons had bit `i` set. */
  val fallbackReasons = IntArray(32)
  /** Items kept on Compose because the list had no width yet. */
  var noWidth = 0
  /** Items with hybrid mounts kept on Compose because the list has no hybrid renderer. */
  var noHybridContent = 0
  /** Bound FLAT items rebound because a data update changed a node in their subtree. */
  var dataUpdateRebinds = 0
  /** Items kept on Compose without a build because Rust reported them downgraded. */
  var downgradedSkips = 0
  /** Items kept on Compose without a build because the static classifier marked them COMPOSE. */
  var staticComposeSkips = 0

  fun recordFallback(reasons: Int) {
    fallbacks++
    for (bit in 0 until 32) {
      if ((reasons and (1 shl bit)) != 0) fallbackReasons[bit]++
    }
  }

  fun reset() {
    flatBinds = 0
    composeBinds = 0
    sceneBuilds = 0
    memoHits = 0
    fallbacks = 0
    fallbackReasons.fill(0)
    noWidth = 0
    noHybridContent = 0
    dataUpdateRebinds = 0
    downgradedSkips = 0
    staticComposeSkips = 0
  }
}

/**
 * The RecyclerView of a flat canvas list: vertical [LinearLayoutManager], no item animator (a
 * LazyColumn does not animate item changes by default), padding drawn as content padding.
 *
 * May be hosted directly as an Android [android.view.View] via [bindViewport] (avoiding an outer
 * `AbstractComposeView` / `AndroidComposeView` wrapper) or embedded inside a Compose hierarchy via
 * [FlatRecyclerList].
 */
@SuppressLint("ViewConstructor")
open class FlatRecyclerView
@JvmOverloads
constructor(context: Context, val state: FlatListState = FlatListState()) : RecyclerView(context) {
  private var directViewportState: AetherHostState? = null
  private var directNodeId: String = ""
  private var directLazyTarget: LazyScrollTarget? = null

  init {
    layoutManager = LinearLayoutManager(context, VERTICAL, false)
    itemAnimator = null
    clipToPadding = false
    clipChildren = false
    isNestedScrollingEnabled = false
    addOnScrollListener(
      object : OnScrollListener() {
        override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
          if (state.observeInComposition) {
            state.sync(recyclerView)
          } else {
            state.markDirty()
          }
          (recyclerView.adapter as? FlatPlanAdapter)?.onScrolled(dy)
        }

        override fun onScrollStateChanged(recyclerView: RecyclerView, newState: Int) {
          if (state.observeInComposition) {
            state.sync(recyclerView)
          } else {
            state.markDirty()
          }
          (recyclerView.adapter as? FlatPlanAdapter)?.onScrollStateChanged(newState)
        }
      }
    )
    state.view = this
  }

  override fun setAdapter(adapter: Adapter<*>?) {
    val prev = this.adapter as? FlatPlanAdapter
    super.setAdapter(adapter)
    if (prev != null && prev !== adapter) {
      prev.release()
    }
  }

  override fun swapAdapter(adapter: Adapter<*>?, removeAndRecycleExistingViews: Boolean) {
    val prev = this.adapter as? FlatPlanAdapter
    super.swapAdapter(adapter, removeAndRecycleExistingViews)
    if (prev != null && prev !== adapter) {
      prev.release()
    }
  }

  /**
   * Directly mounts the flat-canvas `NODE_TYPE_SCROLL_VIEW` identified by [nodeId] (or the root
   * node of [viewportState] when [nodeId] is empty) into this [FlatRecyclerView] without an outer
   * `AbstractComposeView` / `AndroidComposeView` wrapper.
   */
  @JvmOverloads
  fun bindViewport(
    viewportState: AetherHostState,
    stateStore: StateStore,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
  ) {
    bindViewport(
      viewportState = viewportState,
      stateStore = stateStore,
      nodeId = nodeId,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      prebuilt = null,
    )
  }

  internal fun bindViewport(
    viewportState: AetherHostState,
    stateStore: StateStore,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
    prebuilt: PrebuiltLazyScrollMount? = null,
  ) {
    FlatScreenView.unpoolRecyclerView(this)
    val wasReleasedDetached = releasedWhileDetached
    dropReleasedAdapter()
    if (wasReleasedDetached) {
      (layoutManager as? LinearLayoutManager)?.scrollToPositionWithOffset(0, 0)
      state.resetDiagnostics()
    }
    // A rebind after [release], which detached the state from this view.
    if (state.view == null) state.view = this
    val vp = viewportState.getRawHandleOrZero()
    if (vp == 0L) return
    if (stateStore.getState("sys.platform").isNullOrEmpty()) {
      stateStore.setState("sys.platform", "android")
    }
    val node =
      prebuilt?.node
        ?: if (nodeId.isNotEmpty()) upbFindById(vp, nodeId)
        else UpbNode(UpbTreeBridge.nativeTreeRoot(vp))
    if (!node.isValid) return
    if (node.hasLayoutStyleBackgroundColorArgb(vp)) {
      background = null
      setBackgroundColor(node.layoutStyleBackgroundColorArgb(vp))
    } else if (background != null) {
      background = null
    }
    if (prebuilt == null) {
      val isVirtualized = node.scrollVirtualizedVal(vp)
      if (
        !isVirtualized &&
          (node.scrollVirtualizedExplicitlyOffVal(vp) || !PerfFlags.lazyScrollByDefault)
      ) {
        return
      }
    }
    val plan =
      prebuilt?.plan
        ?: planLazyScrollItems(
          vp = vp,
          scrollView = node,
          viewportState = viewportState,
          paddingViewportState = viewportState,
          isVirtualized = node.scrollVirtualizedVal(vp),
          observeComposeVersions = false,
        )
        ?: return

    val dm = resources.displayMetrics
    val density = dm.density
    val fontScale = resources.configuration.fontScale
    val isRtl = resources.configuration.layoutDirection == android.view.View.LAYOUT_DIRECTION_RTL
    // The viewport's scheme (an in-app `sys.theme` toggle included), else the system setting.
    val dark =
      viewportState.isDarkScheme(
        (resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
          android.content.res.Configuration.UI_MODE_NIGHT_YES
      )
    val layoutDir = if (isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
    val densityObj = androidx.compose.ui.unit.Density(density, fontScale)
    val left = with(densityObj) { plan.contentPadding.calculateLeftPadding(layoutDir).roundToPx() }
    val top = with(densityObj) { plan.contentPadding.calculateTopPadding().roundToPx() }
    val right =
      with(densityObj) { plan.contentPadding.calculateRightPadding(layoutDir).roundToPx() }
    val bottom = with(densityObj) { plan.contentPadding.calculateBottomPadding().roundToPx() }
    if (
      paddingLeft != left || paddingTop != top || paddingRight != right || paddingBottom != bottom
    ) {
      setPadding(left, top, right, bottom)
    }

    val resolvedNodeId = if (nodeId.isNotEmpty()) nodeId else node.id(vp)
    if (directViewportState !== viewportState || directNodeId != resolvedNodeId) {
      unregisterDirectScrollTargets()
      directViewportState = viewportState
      directNodeId = resolvedNodeId
      if (resolvedNodeId.isNotEmpty()) {
        ScrollRegistry.registerNodeFlatListState(resolvedNodeId, state, viewportState)
      }
    }
    val target =
      directLazyTarget
        ?: LazyScrollTarget(state = null, flat = state).also { directLazyTarget = it }
    target.plan = plan
    target.vp = vp
    ScrollRegistry.registerLazyScrollTarget(ScrollRegistry.idFor(viewportState), target)

    val flatAdapter =
      (adapter as? FlatPlanAdapter)
        ?: FlatPlanAdapter(parentContext = null, state = state, scope = null)
    flatAdapter.itemContent = { itemPlan, idx, itemVp, itemEnv ->
      ComponentRegistry.LazyScrollPlanItem(
        plan = itemPlan,
        idx = idx,
        vp = itemVp,
        extraItemModifier = Modifier,
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        env = itemEnv,
      )
    }
    val hybridContent: FlatHybridContent = { h, parentH, _, mountEnv ->
      RenderComposeNodeSingleLean(
        node = UpbNode(h),
        viewportState = viewportState,
        stateStore = stateStore,
        modifier = Modifier.fillMaxSize(),
        layoutCache = layoutCache,
        parentHandle = parentH,
        navigationListener = navigationListener,
        env = mountEnv,
      )
    }
    val actionEnv =
      FlatActionEnv(
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        _coroutineScope = null,
        activeNamespace = "",
        activePath = viewportState.currentRoute,
        androidContext = context,
        engine = null,
        onStateChanged = null,
        _prefetchCoordinator = null,
        parentInert = false,
      )
    flatAdapter.replan = {
      val curVp = viewportState.getRawHandleOrZero()
      if (curVp == 0L) {
        null
      } else {
        val curNode =
          if (resolvedNodeId.isNotEmpty()) upbFindById(curVp, resolvedNodeId)
          else UpbNode(UpbTreeBridge.nativeTreeRoot(curVp))
        if (!curNode.isValid) {
          null
        } else {
          planLazyScrollItems(
              vp = curVp,
              scrollView = curNode,
              viewportState = viewportState,
              paddingViewportState = viewportState,
              isVirtualized = curNode.scrollVirtualizedVal(curVp),
              observeComposeVersions = false,
            )
            ?.also {
              target.plan = it
              target.vp = curVp
            }
        }
      }
    }
    val overscanRows = node.scrollOverscanCountVal(vp)
    flatAdapter.setEnvironment(
      viewportState = viewportState,
      density = density,
      fontScale = fontScale,
      isRtl = isRtl,
      dark = dark,
      actionEnv = actionEnv,
      hybridContent = hybridContent,
      layoutCache = layoutCache,
      overscanRows = overscanRows,
    )
    if (prebuilt != null) {
      flatAdapter.seedPrebuiltMemos(prebuilt.memos)
      flatAdapter.submitPrebuilt(plan, vp, prebuilt.items)
    } else {
      flatAdapter.submit(plan, vp)
    }
    if (adapter !== flatAdapter) {
      swapAdapter(flatAdapter, true)
    }
  }

  private fun unregisterDirectScrollTargets() {
    val vs = directViewportState
    if (vs != null) {
      if (directNodeId.isNotEmpty()) {
        ScrollRegistry.unregisterNodeScrollTarget(directNodeId, vs)
      }
      directLazyTarget?.let {
        ScrollRegistry.unregisterLazyScrollTarget(ScrollRegistry.idFor(vs), it)
      }
    }
    directViewportState = null
    directNodeId = ""
    directLazyTarget = null
  }

  /** Releases adapter resources and scroll registrations when hosted directly. */
  fun release() {
    unregisterDirectScrollTargets()
    if (state.view === this) state.view = null
    if (background != null) background = null
    val flatAdapter = adapter as? FlatPlanAdapter
    if (isAttachedToWindow || flatAdapter == null) {
      swapAdapter(null, true)
      return
    }
    // Detached: the screen is being torn down (a ViewGroup's children detach before its own
    // onDetachedFromWindow runs) or the mount was removed from its host. `setAdapter(null)` would
    // recycle every attached holder on the UI thread for a list about to be dropped, so release
    // the adapter's resources and leave the holders to be collected with the list. Their scenes
    // retain no native memory (FlatScene.build copies a scene out and frees it), and the
    // RecyclerView's own detach already released its children's compositions.
    flatAdapter.release()
    releasedWhileDetached = true
  }

  /**
   * Set by a [release] that skipped the recycle pass: the released adapter is still installed, and
   * is dropped (recycling then) before the list is shown or bound again.
   */
  private var releasedWhileDetached = false

  private fun dropReleasedAdapter() {
    if (!releasedWhileDetached) return
    releasedWhileDetached = false
    swapAdapter(null, true)
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    dropReleasedAdapter()
  }

  internal fun prepareUpdateOnBackground(vp: Long, changed: LongArray) {
    (adapter as? FlatPlanAdapter)?.prepareUpdateOnBackground(vp, changed)
  }

  override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
    super.onLayout(changed, l, t, r, b)
    if (state.observeInComposition) {
      state.sync(this)
    } else {
      state.markDirty()
    }
    (adapter as? FlatPlanAdapter)?.onLayoutCompleted()
  }

  override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
    super.onSizeChanged(w, h, oldw, oldh)
    // FLAT scenes are built for the list's width; rebuild them when it changes.
    if (oldw != 0 && w != oldw) {
      val contentW = (w - paddingLeft - paddingRight).coerceAtLeast(0)
      (adapter as? FlatPlanAdapter)?.onHostWidthChanged(contentW)
    }
  }
}

/**
 * Renders item `index` of a plan, with the plan's tree handle. The flat list calls it inside each
 * ComposeView holder; the LazyColumn path calls the same body per item.
 */
internal typealias FlatListItemContent =
  @Composable (plan: LazyScrollPlan, index: Int, vp: Long, itemEnv: LeanRenderEnv?) -> Unit

/** What a holder shows: item [index] of [plan]. A move keeps the pair, so it stays consistent. */
internal class FlatItemBinding(val plan: LazyScrollPlan, val index: Int, val vp: Long)

internal class FlatItemHolder(val composeView: ComposeView) : RecyclerView.ViewHolder(composeView) {
  val binding = mutableStateOf<FlatItemBinding?>(null)
  val actionEnv = mutableStateOf<FlatActionEnv?>(null)
  val vpState = mutableLongStateOf(0L)
  var leanEnv: LeanRenderEnv? = null
  var itemContentProvider: (() -> FlatListItemContent?)? = null
}

@Composable
private fun ComposeItemSlot(holder: FlatItemHolder) {
  val b = holder.binding.value
  val content = holder.itemContentProvider?.invoke()
  if (b != null && content != null) {
    content(b.plan, b.index, b.vp, holder.leanEnv)
  }
}

/** A FLAT holder: the item's scene drawn by a [FlatHostView]. */
internal class FlatCanvasHolder(val view: FlatHostView) : RecyclerView.ViewHolder(view) {
  /** The item handle bound now, or 0. */
  var item = 0L
}

/** A scene decision for one item: [scene] (null = Compose) for [params] at tree [revision]. */
internal class FlatSceneMemo(val params: FlatSceneParams, val revision: Long, val scene: FlatScene?)

/**
 * Cold-boot state pre-built on the `"AetherFlatPrefetch"` thread for a virtualized `SCROLL_VIEW`
 * mount so [FlatRecyclerView.bindViewport] and the first [RecyclerView] layout pass do not plan
 * items, extract keys, or build initial visible row scenes on the UI thread.
 */
internal class PrebuiltLazyScrollMount(
  val node: UpbNode,
  val plan: LazyScrollPlan,
  val items: FlatItems,
  val memos: List<FlatSceneMemo>,
)

/**
 * Adapter over a [LazyScrollPlan]. [submit] turns the difference between the previous plan and the
 * new one into `notifyItemRangeInserted` / `Removed` / `Moved` / `Changed`, never
 * `notifyDataSetChanged`, so rows a tree edit did not touch are neither rebound nor recomposed.
 *
 * The plan is recomputed whenever the tree changes under the ScrollView (node versions are what the
 * core's `TreeDelta` publishes to Kotlin), so its item-level diff is the `TreeDelta` restricted to
 * this list. Items are matched by [LazyScrollPlan.keyAt] (authored id, else handle); a matched item
 * whose node handle, container, gap or placeholder state differs is rebound. An in-place data
 * update keeps the handle, so it is not rebound here: a COMPOSE item's own composition observes the
 * node version, as in a LazyColumn, and a bound FLAT item is rebound by [onNodesChanged] when a
 * changed handle lies in its subtree.
 *
 * Holder kinds (see the file comment): [getItemViewType] returns [FLAT_VIEW_TYPE] when the item's
 * scene builds, else the item's Compose content type. The scene is kept per item handle in [memo],
 * valid for one tree revision and [FlatSceneParams], so bind reuses it and the type a holder was
 * created for always matches what it binds. Flat items need [actionEnv]; without it every item uses
 * Compose.
 */
internal class FlatPlanAdapter(
  private val parentContext: CompositionContext?,
  private val state: FlatListState,
  private val scope: kotlinx.coroutines.CoroutineScope? = null,
) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
  /** Read by holders when they compose; refreshed on every composition of the list. */
  var itemContent: FlatListItemContent? = null

  /** Re-runs the lazy scroll planner when a direct View host receives a structural update. */
  internal var replan: (() -> LazyScrollPlan?)? = null

  /** Keeps every item on Compose. For tests that compare both renderings of the same items. */
  internal var forceCompose = false

  /** Runs FLAT items' taps and accessibility actions. Null keeps every item on Compose. */
  private var actionEnv: FlatActionEnv? = null
  /** Renders hybrid mounts. Null keeps items with hybrid mounts on Compose. */
  private var hybridContent: FlatHybridContent? = null
  private var layoutCache: LayoutCache? = null
  private var viewportState: AetherHostState? = null
  @Volatile private var density = 1f
  @Volatile private var fontScale = 1f
  @Volatile private var isRtl = false
  @Volatile private var dark = false
  @Volatile private var overscanRows = 0

  @Volatile private var plan: LazyScrollPlan? = null
  @Volatile private var vp = 0L
  @Volatile private var items = FlatItems.EMPTY
  private val viewTypes = HashMap<Any, Int>()

  private class PreparedLazyUpdate(
    val rev: Long,
    val vp: Long,
    val plan: LazyScrollPlan,
    val items: FlatItems,
    val oldItems: FlatItems,
    val diffResult: DiffUtil.DiffResult?,
  )

  @Volatile private var pendingPrepared: PreparedLazyUpdate? = null

  private var recycler: RecyclerView? = null
  private val hybridContentProvider: () -> FlatHybridContent? = { hybridContent }
  private val itemContentProvider: () -> FlatListItemContent? = { itemContent }
  private val memo =
    object : java.util.LinkedHashMap<Long, FlatSceneMemo>(64, 0.75f, true) {
      override fun removeEldestEntry(
        eldest: MutableMap.MutableEntry<Long, FlatSceneMemo>
      ): Boolean {
        if (size <= MEMO_LIMIT) return false
        val scene = eldest.value.scene
        if (scene != null && boundFlat.get(eldest.key)?.view?.scene !== scene) {
          FlatScene.recycle(scene)
        }
        return true
      }
    }
  /** Bound FLAT holders by item handle, for [onNodesChanged]. */
  private val boundFlat = android.util.LongSparseArray<FlatCanvasHolder>()
  internal val hybridPool = FlatHybridViewPool()
  private var prefetcher: FlatScenePrefetcher? = null
  private var scrollDirection = 1
  private var lastScrollDy = 0
  private var imagePrefetchDeferred = false
  /**
   * Whether the list has scrolled since it was created; until then [schedulePrefetch] looks only
   * [FlatScenePrefetcher.INITIAL_AHEAD] items ahead.
   */
  private var hasScrolled = false
  private var childSetChanged = true
  private var lastPrefetchFirst = RecyclerView.NO_POSITION
  private var lastPrefetchLast = RecyclerView.NO_POSITION
  private var lastPrefetchDir = 0
  private var lastPrefetchWidth = 0
  private val mainHandler = MAIN_HANDLER

  private fun invalidatePrefetchWindow() {
    childSetChanged = true
    lastPrefetchFirst = RecyclerView.NO_POSITION
    lastPrefetchLast = RecyclerView.NO_POSITION
  }

  private val nodeListener: (LongArray) -> Unit = { changed ->
    if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) {
      onNodesChanged(changed)
    } else {
      val curVp = vp
      if (curVp != 0L && changed.isNotEmpty()) {
        prepareUpdateOnBackground(curVp, changed)
      }
      mainHandler.post { onNodesChanged(changed) }
    }
  }

  internal fun onLayoutCompleted() {
    childSetChanged = true
    schedulePrefetch()
  }

  internal fun onScrolled(dy: Int) {
    lastScrollDy = dy
    val newDir = if (dy > 0) 1 else if (dy < 0) -1 else scrollDirection
    val dirChanged = newDir != scrollDirection
    scrollDirection = newDir
    if (dy != 0 && !hasScrolled) {
      // The first scroll widens the prefetch window from INITIAL_AHEAD to AHEAD.
      hasScrolled = true
      invalidatePrefetchWindow()
    }
    if (!childSetChanged && !dirChanged) return
    schedulePrefetch()
  }

  internal fun onScrollStateChanged(newState: Int) {
    if (newState == RecyclerView.SCROLL_STATE_IDLE) {
      lastScrollDy = 0
      if (imagePrefetchDeferred) {
        imagePrefetchDeferred = false
        invalidatePrefetchWindow()
        schedulePrefetch()
      }
    }
  }

  /**
   * Takes the list composition's environment. A change of density, font scale, direction or theme
   * rebinds the items, since their scenes depend on it.
   */
  fun setEnvironment(
    viewportState: AetherHostState?,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    actionEnv: FlatActionEnv?,
    hybridContent: FlatHybridContent?,
    layoutCache: LayoutCache?,
    overscanRows: Int = 0,
  ) {
    val viewportState = viewportState ?: actionEnv?.viewportState
    if (this.viewportState !== viewportState) {
      this.viewportState?.removeNodeChangeListener(nodeListener)
      viewportState?.addNodeChangeListener(nodeListener)
      this.viewportState = viewportState
    }
    val changed =
      this.density != density ||
        this.fontScale != fontScale ||
        this.isRtl != isRtl ||
        this.dark != dark ||
        (this.actionEnv == null) != (actionEnv == null) ||
        (this.hybridContent == null) != (hybridContent == null)
    this.density = density
    this.fontScale = fontScale
    this.isRtl = isRtl
    this.dark = dark
    this.actionEnv = actionEnv
    this.hybridContent = hybridContent
    this.layoutCache = layoutCache ?: actionEnv?.layoutCache
    this.overscanRows = overscanRows.coerceAtLeast(0)
    if (changed) refreshFlatItems(force = actionEnv != null)
  }

  internal fun onHostWidthChanged(newContentWidthPx: Int) {
    if (newContentWidthPx <= 0) return
    var hasStaleWidth = false
    for (m in memo.values) {
      if (m.params.widthPx != newContentWidthPx) {
        hasStaleWidth = true
        break
      }
    }
    if (!hasStaleWidth) {
      for (i in 0 until boundFlat.size()) {
        val p = boundFlat.valueAt(i).view.params
        if (p != null && p.widthPx != newContentWidthPx) {
          hasStaleWidth = true
          break
        }
      }
    }
    if (hasStaleWidth) {
      refreshFlatItems()
    }
  }

  /**
   * Forgets every scene decision and rebinds all items, when FLAT items are bound (or [force]):
   * their environment or width changed.
   */
  fun refreshFlatItems(force: Boolean = false) {
    invalidatePrefetchWindow()
    if (memo.isEmpty() && boundFlat.size() == 0 && !force) return
    for ((handle, m) in memo) {
      val s = m.scene ?: continue
      if (boundFlat.get(handle)?.view?.scene !== s) {
        FlatScene.recycle(s)
      }
    }
    memo.clear()
    val count = itemCount
    if (count == 0) return
    val rv = recycler
    if (rv != null && rv.isComputingLayout) {
      rv.post { notifyItemRangeChanged(0, itemCount) }
    } else {
      notifyItemRangeChanged(0, count)
    }
  }

  override fun onAttachedToRecyclerView(recyclerView: RecyclerView) {
    recycler = recyclerView
    recyclerView.recycledViewPool.setMaxRecycledViews(FLAT_VIEW_TYPE, FLAT_POOL_SIZE)
  }

  override fun onDetachedFromRecyclerView(recyclerView: RecyclerView) {
    if (recycler === recyclerView) recycler = null
  }

  /** Stops prefetching and update observation (the list left composition). Idempotent. */
  fun release() {
    lastScrollDy = 0
    imagePrefetchDeferred = false
    invalidatePrefetchWindow()
    prefetcher?.release()
    prefetcher = null
    viewportState?.removeNodeChangeListener(nodeListener)
    viewportState = null
    // Holders still bound here were not recycled (a detached list's release skips that pass):
    // stop their image loads, the one piece of their state that keeps working after release.
    for (i in 0 until boundFlat.size()) {
      boundFlat.valueAt(i).view.cancelPendingWork()
    }
    boundFlat.clear()
    for (entry in memo.values) {
      entry.scene?.let { FlatScene.recycle(it) }
    }
    memo.clear()
    hybridPool.releaseAll()
  }

  override fun getItemCount(): Int = plan?.size ?: 0

  override fun getItemViewType(position: Int): Int {
    val p = plan ?: return 0
    if (flatSceneAt(p, position) != null) return FLAT_VIEW_TYPE
    val type = p.contentTypeAt(vp, position, PLACEHOLDER_CONTENT_TYPE)
    return viewTypes.getOrPut(type) { viewTypes.size }
  }

  /** Width items are laid out at: the RecyclerView's width inside its padding, or 0 before it. */
  private fun contentWidth(): Int {
    val rv = recycler ?: return 0
    val lm = rv.layoutManager ?: return 0
    return (lm.width - rv.paddingLeft - rv.paddingRight).coerceAtLeast(0)
  }

  private fun treeRevision(): Long =
    try {
      UpbTreeBridge.nativeTreeRevision(vp)
    } catch (_: UnsatisfiedLinkError) {
      -1L
    }

  private fun paramsAt(p: LazyScrollPlan, position: Int, width: Int) =
    FlatSceneParams(vp, p.itemHandles[position], width, density, fontScale, isRtl, dark)

  private fun isDowngraded(item: Long): Boolean =
    try {
      FlatSceneBridge.nativeGetFlatDowngraded(vp, item) != 0
    } catch (_: UnsatisfiedLinkError) {
      false
    }

  private fun isStaticCompose(item: Long): Boolean =
    try {
      UpbTreeBridge.nativeGetSubtreeFlatMode(vp, item) == FLAT_MODE_COMPOSE
    } catch (_: UnsatisfiedLinkError) {
      false
    }

  /**
   * The scene of item [position], or null when it renders through Compose (placeholder, no
   * [actionEnv], no width yet, or the build fell back). Answered from [memo] while the tree
   * revision and the params are unchanged, so repeated calls return the same answer.
   */
  private fun flatSceneAt(p: LazyScrollPlan, position: Int): FlatScene? =
    flatSceneMemoAt(p, position)?.scene

  private fun flatSceneMemoAt(p: LazyScrollPlan, position: Int): FlatSceneMemo? {
    if (forceCompose || actionEnv == null || p.placeholders[position]) return null
    val width = contentWidth()
    if (width <= 0) {
      // Before the RecyclerView is measured. In practice it is measured before its first layout
      // binds anything; an item bound without a width stays Compose until it is rebound.
      state.flat.noWidth++
      return null
    }
    val params = paramsAt(p, position, width)
    val revision = treeRevision()
    if (revision < 0) return null
    val m = memo[params.item]
    if (m != null && m.params == params && m.revision == revision) {
      state.flat.memoHits++
      return m
    }
    // A scene prefetched by FlatScenePrefetcher sits in the native scene cache: the build below is
    // then a lookup and a copy.
    var scene: FlatScene? = null
    if (isStaticCompose(params.item)) {
      // Statically classified COMPOSE: skip nativeBuildFlatScene and font initialization.
      state.flat.staticComposeSkips++
      val reasons =
        try {
          UpbTreeBridge.nativeGetSubtreeFlatReasons(vp, params.item) or
            FlatScene.SCENE_FALLBACK_NOT_FLAT
        } catch (_: UnsatisfiedLinkError) {
          FlatScene.SCENE_FALLBACK_NOT_FLAT
        }
      state.flat.recordFallback(reasons)
    } else if (isDowngraded(params.item)) {
      // A previous build of this item fell back and its subtree is unedited: it would again.
      state.flat.downgradedSkips++
    } else {
      val result =
        try {
          params.build()
        } catch (_: UnsatisfiedLinkError) {
          return null
        }
      state.flat.sceneBuilds++
      scene = result.scene
      if (scene == null) state.flat.recordFallback(result.fallbackReasons)
    }
    if (scene != null && scene.hybridMountCount > 0 && hybridContent == null) {
      state.flat.noHybridContent++
      scene = null
    }
    val built = FlatSceneMemo(params, revision, scene)
    memo[params.item] = built
    return built
  }

  override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
    val env = actionEnv
    if (viewType == FLAT_VIEW_TYPE && env != null) {
      val view =
        FlatHostView(parent.context, env, parentContext, scope, hybridPool, hybridContentProvider)
      view.layoutParams =
        RecyclerView.LayoutParams(
          ViewGroup.LayoutParams.MATCH_PARENT,
          ViewGroup.LayoutParams.WRAP_CONTENT,
        )
      return FlatCanvasHolder(view)
    }
    val view = ComposeView(parent.context)
    view.clipChildren = false
    view.clipToPadding = false
    view.layoutParams =
      RecyclerView.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT,
        ViewGroup.LayoutParams.WRAP_CONTENT,
      )
    view.setParentCompositionContext(parentContext)
    val holder = FlatItemHolder(view)
    holder.itemContentProvider = itemContentProvider
    holder.actionEnv.value = env
    holder.vpState.longValue = vp
    view.setContent {
      if (parentContext == null) {
        val actEnv = holder.actionEnv.value
        val curVp = holder.vpState.longValue
        if (actEnv != null && curVp != 0L) {
          CompositionLocalProvider(
            LocalInUnboundedVerticalScroll provides true,
            LocalViewportState provides actEnv.viewportState,
            LocalViewportHandle provides curVp,
          ) {
            Theme(
              isDark =
                actEnv.viewportState.isDarkScheme(androidx.compose.foundation.isSystemInDarkTheme())
            ) {
              holder.leanEnv =
                if (PerfFlags.leanComposeNode) {
                  rememberLeanRenderEnv(
                    vp = curVp,
                    viewportState = actEnv.viewportState,
                    stateStore = actEnv.stateStore,
                    layoutCache = actEnv.layoutCache,
                    navigationListener = actEnv.navigationListener,
                    rootHandle = INVALID_NODE_HANDLE,
                    rootParentHandle = INVALID_NODE_HANDLE,
                  )
                } else {
                  null
                }
              ComposeItemSlot(holder)
            }
          }
        } else {
          holder.leanEnv = null
          CompositionLocalProvider(LocalInUnboundedVerticalScroll provides true) {
            ComposeItemSlot(holder)
          }
        }
      } else {
        holder.leanEnv = null
        CompositionLocalProvider(LocalInUnboundedVerticalScroll provides true) {
          ComposeItemSlot(holder)
        }
      }
    }
    return holder
  }

  override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
    val p = plan ?: return
    childSetChanged = true
    var boundScene: FlatScene? = null
    when (holder) {
      is FlatCanvasHolder -> boundScene = bindFlat(holder, p, position)
      is FlatItemHolder -> {
        val env = actionEnv
        if (holder.itemContentProvider !== itemContentProvider) {
          holder.itemContentProvider = itemContentProvider
        }
        if (holder.actionEnv.value !== env) holder.actionEnv.value = env
        if (holder.vpState.longValue != vp) holder.vpState.longValue = vp
        holder.binding.value = FlatItemBinding(p, position, vp)
        state.flat.composeBinds++
      }
    }
    val mode =
      if (p.placeholders[position]) {
        FLAT_MODE_PURE
      } else if (boundScene != null) {
        if (boundScene.hybridMountCount > 0) FLAT_MODE_HYBRID else FLAT_MODE_PURE
      } else {
        try {
          UpbTreeBridge.nativeGetSubtreeFlatMode(vp, p.itemHandles[position])
        } catch (_: UnsatisfiedLinkError) {
          -1
        }
      }
    state.modeCounts[if (mode in FLAT_MODE_PURE..FLAT_MODE_COMPOSE) mode else 3]++
  }

  private fun bindFlat(holder: FlatCanvasHolder, p: LazyScrollPlan, position: Int): FlatScene? {
    untrack(holder)
    val env = actionEnv
    if (env != null && (holder.view.env !== env || holder.view.hybridPool !== hybridPool)) {
      holder.view.rebindEnvironment(
        env = env,
        parentContext = parentContext,
        scope = scope,
        hybridPool = hybridPool,
        hybridContent = hybridContentProvider,
      )
    }
    val m = flatSceneMemoAt(p, position)
    val scene = m?.scene
    if (scene == null || m == null) {
      // The item stopped being flat after its view type was read (it cannot normally: the type is
      // read from the same memo just before bind). Show nothing and let a change re-type it.
      holder.view.unbind()
      setTopMargin(holder, 0)
      notifyChangedLater(holder)
      return null
    }
    holder.view.bind(scene, m.params, layoutCache)
    // The plan's top gap, as the Compose item body takes it (LazyScrollPlanItem): only when the
    // item lays out non-empty. A margin keeps the scene, hit and a11y coordinates unshifted.
    val gap = p.topGapsDp[position]
    setTopMargin(holder, if (gap > 0f && scene.heightPx > 0) (gap * density).roundToInt() else 0)
    holder.item = m.params.item
    boundFlat.put(holder.item, holder)
    state.flat.flatBinds++
    return scene
  }

  private fun setTopMargin(holder: FlatCanvasHolder, px: Int) {
    val lp = holder.view.layoutParams as? RecyclerView.LayoutParams ?: return
    if (lp.topMargin == px) return
    lp.topMargin = px
    holder.view.layoutParams = lp
  }

  private fun untrack(holder: FlatCanvasHolder) {
    if (holder.item != 0L && boundFlat.get(holder.item) === holder) boundFlat.remove(holder.item)
    holder.item = 0L
  }

  override fun onViewRecycled(holder: RecyclerView.ViewHolder) {
    childSetChanged = true
    if (holder is FlatCanvasHolder) {
      untrack(holder)
      holder.view.onRecycled()
    }
  }

  private fun notifyChangedLater(holder: RecyclerView.ViewHolder) {
    mainHandler.post {
      @Suppress("DEPRECATION") val pos = holder.adapterPosition
      if (pos != RecyclerView.NO_POSITION) notifyItemChanged(pos)
    }
  }

  internal fun prepareUpdateOnBackground(vp: Long, changed: LongArray) {
    val currentPlan = plan ?: return
    if (vp == 0L || changed.isEmpty()) return
    val observed = currentPlan.observedHandles
    var structuralChanged = false
    if (observed.isNotEmpty()) {
      for (h in changed) {
        if (observed.any { it == h }) {
          structuralChanged = true
          break
        }
      }
    }
    val activePlan =
      if (structuralChanged) {
        val nextPlan = replan?.invoke() ?: return
        val nextItems = FlatItems.of(nextPlan, vp)
        val prevItems = items
        val diffResult = computeFlatItemDiffResult(prevItems, nextItems)
        pendingPrepared =
          PreparedLazyUpdate(
            rev = treeRevision(),
            vp = vp,
            plan = nextPlan,
            items = nextItems,
            oldItems = prevItems,
            diffResult = diffResult,
          )
        nextPlan
      } else {
        currentPlan
      }

    val width = contentWidth()
    if (width <= 0 || activePlan.size == 0) return
    val limit = minOf(activePlan.size, 24)
    val handles = LongArray(limit)
    var count = 0
    for (i in 0 until limit) {
      if (!activePlan.placeholders[i]) {
        handles[count++] = activePlan.itemHandles[i]
      }
    }
    if (count > 0) {
      try {
        FastTextFontRegistry.ensureInitialized()
        FlatSceneBridge.nativePrefetchFlatScenes(
          vp,
          handles,
          0,
          count,
          width,
          density,
          fontScale,
          isRtl,
          dark,
          PerfFlags.androidNativeTextParity,
        )
      } catch (_: UnsatisfiedLinkError) {
        // Ignore in JVM-only tests without native library.
      }
    }
  }

  /**
   * A data update changed [changed] in place. Every bound FLAT item whose subtree holds one of them
   * is rebound with a fresh scene (the native scene cache dropped the edited path). Changed nodes
   * are walked up to an item root, so the cost is proportional to the edit, not to the list.
   */
  internal fun onNodesChanged(changed: LongArray) {
    if (changed.isNotEmpty()) invalidatePrefetchWindow()
    val replanFn = replan
    val observed = plan?.observedHandles
    var structuralChanged = false
    if (replanFn != null && observed != null && observed.isNotEmpty() && vp != 0L) {
      for (h in changed) {
        if (observed.any { it == h }) {
          structuralChanged = true
          break
        }
      }
      if (structuralChanged) {
        val prep = pendingPrepared?.also { pendingPrepared = null }
        val curRev = treeRevision()
        val rv = recycler
        if (rv != null && rv.isComputingLayout) {
          mainHandler.post {
            val nextPlan =
              if (prep != null && prep.vp == vp && (curRev < 0L || prep.rev == curRev)) {
                prep.plan
              } else {
                replanFn()
              }
            if (nextPlan != null) submit(nextPlan, vp, prep)
          }
        } else {
          val nextPlan =
            if (prep != null && prep.vp == vp && (curRev < 0L || prep.rev == curRev)) {
              prep.plan
            } else {
              replanFn()
            }
          if (nextPlan != null) submit(nextPlan, vp, prep)
        }
      }
    }
    if (boundFlat.size() == 0 || vp == 0L) return
    val postObserved = plan?.observedHandles
    for (h in changed) {
      if (postObserved != null && postObserved.any { it == h }) continue
      var cur = h
      var depth = 0
      while (cur != INVALID_NODE_HANDLE && cur != 0L && depth < MAX_ANCESTOR_WALK) {
        if (postObserved != null && postObserved.any { it == cur }) break
        val holder = boundFlat.get(cur)
        if (holder != null) {
          memo.remove(cur)
          state.flat.dataUpdateRebinds++
          @Suppress("DEPRECATION") val pos = holder.adapterPosition
          val rv = recycler
          if (pos == RecyclerView.NO_POSITION) {
            if (!structuralChanged) notifyChangedLater(holder)
          } else if (rv != null && rv.isComputingLayout) {
            notifyChangedLater(holder)
          } else {
            notifyItemChanged(pos)
          }
          break
        }
        cur = UpbTreeBridge.nativeTreeParent(vp, cur)
        depth++
      }
    }
  }

  /**
   * Queues scene builds for the [FlatScenePrefetcher.AHEAD] items past the visible range in the
   * scroll direction ([FlatScenePrefetcher.INITIAL_AHEAD] before the first scroll), when
   * [FlatScenePrefetcher.enabled]. Called after layout and when the attached child set or scroll
   * direction changes.
   */
  private fun schedulePrefetch() {
    childSetChanged = false
    if (!FlatScenePrefetcher.enabled || actionEnv == null) return
    val p = plan ?: return
    val rv = recycler ?: return
    val width = contentWidth()
    if (width <= 0 || p.size == 0) return
    val packed = packedVisibleBounds(rv)
    val first = (packed ushr 32).toInt()
    val last = packed.toInt()
    if (first == RecyclerView.NO_POSITION || last == RecyclerView.NO_POSITION) return
    if (
      first == lastPrefetchFirst &&
        last == lastPrefetchLast &&
        scrollDirection == lastPrefetchDir &&
        width == lastPrefetchWidth
    ) {
      return
    }
    lastPrefetchFirst = first
    lastPrefetchLast = last
    lastPrefetchDir = scrollDirection
    lastPrefetchWidth = width
    val revision = treeRevision()
    if (revision < 0) return
    val isFastFling =
      rv.scrollState == RecyclerView.SCROLL_STATE_SETTLING &&
        rv.height > 0 &&
        kotlin.math.abs(lastScrollDy) > rv.height
    val shouldPrefetchImages = FlatScenePrefetcher.imagePrefetchEnabled && !isFastFling
    imagePrefetchDeferred = isFastFling && FlatScenePrefetcher.imagePrefetchEnabled
    var work: ArrayList<FlatSceneParams>? = null
    var memoUrls: ArrayList<String>? = null
    val baseAhead =
      if (hasScrolled) FlatScenePrefetcher.AHEAD else FlatScenePrefetcher.INITIAL_AHEAD
    val ahead = maxOf(baseAhead, overscanRows)
    var i = if (scrollDirection >= 0) last + 1 else first - 1
    var inspected = 0
    while (inspected < ahead && i >= 0 && i < p.size) {
      if (!p.placeholders[i]) {
        inspected++
        val params = paramsAt(p, i, width)
        val m = memo[params.item]
        val needsPrefetch =
          (m == null || m.params != params || m.revision != revision) &&
            !isStaticCompose(params.item) &&
            !isDowngraded(params.item)
        if (needsPrefetch) {
          val list = work ?: ArrayList<FlatSceneParams>(ahead).also { work = it }
          list.add(params)
        } else if (shouldPrefetchImages && m != null && m.params == params && m.revision == revision) {
          val scene = m.scene
          if (scene != null && scene.stringsSize > 0) {
            val urls = memoUrls ?: ArrayList<String>().also { memoUrls = it }
            FlatImageLoader.collectSceneImageUrls(
              scene,
              urls,
              limit = FlatImagePrefetcher.MAX_URLS_PER_WINDOW,
            )
          }
        }
      }
      i += if (scrollDirection >= 0) 1 else -1
    }
    val toRequest = work
    val seedUrls = memoUrls ?: emptyList()
    if (toRequest == null && (!shouldPrefetchImages || seedUrls.isEmpty())) {
      if (shouldPrefetchImages) {
        prefetcher?.advanceEmptyImageWindow()
      } else {
        prefetcher?.clearPendingImages()
      }
      return
    }
    val pf = prefetcher ?: FlatScenePrefetcher().also { prefetcher = it }
    if (shouldPrefetchImages) {
      pf.configureImagePrefetch(rv.context, layoutCache)
    }
    pf.request(
      toRequest ?: emptyList(),
      prefetchImages = shouldPrefetchImages,
      seedImageUrls = seedUrls,
    )
  }

  /** The prefetcher, once one was started, for tests. */
  internal val prefetcherForTest: FlatScenePrefetcher?
    get() = prefetcher

  /** Makes [newPlan] (over tree [newVp]) the adapter's data, notifying only what changed. */
  fun submit(newPlan: LazyScrollPlan, newVp: Long) {
    submit(newPlan, newVp, null)
  }

  internal fun seedPrebuiltMemos(memos: List<FlatSceneMemo>) {
    for (i in 0 until memos.size) {
      val m = memos[i]
      memo[m.params.item] = m
      state.flat.sceneBuilds++
    }
  }

  internal fun submitPrebuilt(newPlan: LazyScrollPlan, newVp: Long, newItems: FlatItems) {
    if (plan === newPlan && vp == newVp) return
    invalidatePrefetchWindow()
    val oldItems = items
    plan = newPlan
    vp = newVp
    items = newItems
    dispatchFlatItemDiff(oldItems, newItems, NotifyingUpdates(this, state.updates, recycler), null)
  }

  private fun submit(newPlan: LazyScrollPlan, newVp: Long, prepared: PreparedLazyUpdate?) {
    if (plan === newPlan && vp == newVp) return
    invalidatePrefetchWindow()
    val oldItems = items
    val newItems =
      if (prepared != null && prepared.plan === newPlan && prepared.vp == newVp) {
        prepared.items
      } else {
        FlatItems.of(newPlan, newVp)
      }
    plan = newPlan
    vp = newVp
    items = newItems
    val precomputedDiff =
      if (
        prepared != null &&
          prepared.plan === newPlan &&
          prepared.vp == newVp &&
          prepared.oldItems === oldItems
      ) {
        prepared.diffResult
      } else {
        null
      }
    dispatchFlatItemDiff(
      oldItems,
      newItems,
      NotifyingUpdates(this, state.updates, recycler),
      precomputedDiff,
    )
  }

  /** Forwards [FlatItemUpdates] to the adapter's fine-grained notifications and counts them. */
  private class NotifyingUpdates(
    private val adapter: RecyclerView.Adapter<*>,
    private val counts: FlatListUpdateCounts,
    private val recyclerView: RecyclerView? = null,
  ) : FlatItemUpdates {
    override fun inserted(position: Int, count: Int) {
      counts.inserted += count
      adapter.notifyItemRangeInserted(position, count)
    }

    override fun removed(position: Int, count: Int) {
      counts.removed += count
      adapter.notifyItemRangeRemoved(position, count)
    }

    override fun moved(from: Int, to: Int) {
      counts.moved++
      adapter.notifyItemMoved(from, to)
    }

    override fun changed(position: Int, count: Int) {
      counts.changed += count
      adapter.notifyItemRangeChanged(position, count)
    }

    override fun unchanged() {
      counts.unchangedSubmits++
      recyclerView?.invalidate()
    }
  }

  private companion object {
    /** View type key of an empty-EACH placeholder; never a structural fingerprint. */
    const val PLACEHOLDER_CONTENT_TYPE = -1

    /** View type of FLAT holders; Compose view types count up from 0. */
    const val FLAT_VIEW_TYPE = -2

    /** Recycled FLAT holders kept (RecyclerView's default is 5 per type). */
    const val FLAT_POOL_SIZE = 32

    /** Scene decisions kept; the memo is dropped when it grows past this. */
    const val MEMO_LIMIT = 512

    /** Bound on the ancestor walk from a changed node to an item root. */
    const val MAX_ANCESTOR_WALK = 256

    val MAIN_HANDLER = android.os.Handler(android.os.Looper.getMainLooper())
  }
}

/**
 * What [dispatchFlatItemDiff] compares of a plan: per item, its key ([LazyScrollPlan.keyAt]), node
 * handle, container, top gap and placeholder state, all captured when the plan is submitted (keys
 * read node ids, which an old tree may no longer answer for).
 */
internal class FlatItems(
  val vp: Long,
  val keys: Array<Any>,
  val handles: LongArray,
  val containers: LongArray,
  val gaps: FloatArray,
  val placeholders: BooleanArray,
) {
  val size: Int
    get() = keys.size

  fun sameContent(i: Int, other: FlatItems, j: Int): Boolean =
    handles[i] == other.handles[j] &&
      containers[i] == other.containers[j] &&
      gaps[i] == other.gaps[j] &&
      placeholders[i] == other.placeholders[j]

  internal companion object {
    val EMPTY =
      FlatItems(0L, emptyArray(), LongArray(0), LongArray(0), FloatArray(0), BooleanArray(0))

    fun of(plan: LazyScrollPlan, vp: Long) =
      FlatItems(
        vp = vp,
        keys = Array(plan.size) { plan.keyAt(vp, it) },
        handles = plan.itemHandles.copyOf(plan.size),
        containers = plan.containerHandles.copyOf(plan.size),
        gaps = plan.topGapsDp.copyOf(plan.size),
        placeholders = plan.placeholders.copyOf(plan.size),
      )
  }
}

/** Receives the item-level changes [dispatchFlatItemDiff] finds, in RecyclerView order. */
internal interface FlatItemUpdates {
  fun inserted(position: Int, count: Int)

  fun removed(position: Int, count: Int)

  fun moved(from: Int, to: Int)

  fun changed(position: Int, count: Int)

  /** The new items equal the old ones; nothing was reported. */
  fun unchanged()
}

internal fun computeFlatItemDiffResult(old: FlatItems, new: FlatItems): DiffUtil.DiffResult? {
  if (old.size == 0 || new.size == 0) return null
  if (old.size == new.size) {
    var same = true
    for (i in 0 until old.size) {
      if (old.keys[i] != new.keys[i] || !old.sameContent(i, new, i)) {
        same = false
        break
      }
    }
    if (same) return null
  }
  return DiffUtil.calculateDiff(
    object : DiffUtil.Callback() {
      override fun getOldListSize() = old.size

      override fun getNewListSize() = new.size

      override fun areItemsTheSame(oldPos: Int, newPos: Int) = old.keys[oldPos] == new.keys[newPos]

      override fun areContentsTheSame(oldPos: Int, newPos: Int) =
        old.sameContent(oldPos, new, newPos)
    },
    /* detectMoves= */ true,
  )
}

/**
 * Reports how [old] became [new] as item insertions, removals, moves and changes (never a whole
 * reset). Items match by key; a matched item whose content differs is changed. A new tree handle
 * with otherwise equal items changes every item, since holders bind against the tree.
 */
internal fun dispatchFlatItemDiff(
  old: FlatItems,
  new: FlatItems,
  out: FlatItemUpdates,
  precomputedDiff: DiffUtil.DiffResult? = null,
) {
  if (old.size == 0) {
    if (new.size > 0) out.inserted(0, new.size) else out.unchanged()
    return
  }
  if (new.size == 0) {
    out.removed(0, old.size)
    return
  }
  if (precomputedDiff == null && old.size == new.size) {
    var same = true
    for (i in 0 until old.size) {
      if (old.keys[i] != new.keys[i] || !old.sameContent(i, new, i)) {
        same = false
        break
      }
    }
    if (same) {
      if (old.vp != new.vp) out.changed(0, new.size) else out.unchanged()
      return
    }
  }
  var reported = 0
  val diff = precomputedDiff ?: computeFlatItemDiffResult(old, new)!!
  diff.dispatchUpdatesTo(
    object : ListUpdateCallback {
      override fun onInserted(position: Int, count: Int) {
        reported++
        out.inserted(position, count)
      }

      override fun onRemoved(position: Int, count: Int) {
        reported++
        out.removed(position, count)
      }

      override fun onMoved(fromPosition: Int, toPosition: Int) {
        reported++
        out.moved(fromPosition, toPosition)
      }

      override fun onChanged(position: Int, count: Int, payload: Any?) {
        reported++
        out.changed(position, count)
      }
    }
  )
  if (reported == 0 && old.vp != new.vp) out.changed(0, new.size)
}

/**
 * Hosts [plan] in a [FlatRecyclerView] inside an `AndroidView`.
 *
 * - CompositionLocals reach the items through the ComposeView holders' parent composition context.
 * - Nested scroll: when nested inside a scrollable Compose parent
 *   ([LocalInUnboundedVerticalScroll]), `rememberNestedScrollInteropConnection` forwards the
 *   RecyclerView's nested scroll (it is a `NestedScrollingChild3`) to Compose parents such as
 *   collapsing app bars. Top-level lists leave `isNestedScrollingEnabled = false` so every
 *   `scrollBy` stays purely inside `RecyclerView`.
 * - `plan.contentPadding` becomes the RecyclerView's padding with `clipToPadding = false`, which is
 *   what `LazyColumn(contentPadding = ...)` does.
 * - FLAT items need [actionEnv] (taps and accessibility actions); [hybridContent] renders hybrid
 *   mounts (items with mounts stay Compose without it); [viewportState] reports in-place data
 *   updates so bound FLAT items rebind; [layoutCache] resolves `asset://` image slots. All are
 *   optional: with no [actionEnv] every item renders through Compose, as before flat painting.
 */
@Composable
internal fun FlatRecyclerList(
  plan: LazyScrollPlan,
  vp: Long,
  state: FlatListState,
  modifier: Modifier,
  itemContent: FlatListItemContent,
  actionEnv: FlatActionEnv? = null,
  hybridContent: FlatHybridContent? = null,
  viewportState: AetherHostState? = null,
  layoutCache: LayoutCache? = null,
  overscanRows: Int = 0,
) {
  val parentContext = rememberCompositionContext()
  val inNestedScroll = LocalInUnboundedVerticalScroll.current
  val hostModifier =
    if (inNestedScroll) {
      modifier.nestedScroll(rememberNestedScrollInteropConnection())
    } else {
      modifier
    }
  val scope = rememberCoroutineScope()
  val adapter = remember(state) { FlatPlanAdapter(parentContext, state, scope) }
  adapter.itemContent = itemContent
  val density = LocalDensity.current
  val layoutDirection = LocalLayoutDirection.current
  val padding = plan.contentPadding
  val left = with(density) { padding.calculateLeftPadding(layoutDirection).roundToPx() }
  val top = with(density) { padding.calculateTopPadding().roundToPx() }
  val right = with(density) { padding.calculateRightPadding(layoutDirection).roundToPx() }
  val bottom = with(density) { padding.calculateBottomPadding().roundToPx() }
  // The app's scheme (an in-app `sys.theme` toggle included), not just the system setting.
  val dark = Theme.isDark
  // After the plan is committed and before the list lays out: the adapter turns the plan change
  // into item notifications, which request the RecyclerView's layout. Flat scenes are built for
  // this composition's density, font scale, direction and theme.
  SideEffect {
    adapter.setEnvironment(
      viewportState = viewportState,
      density = density.density,
      fontScale = density.fontScale,
      isRtl = layoutDirection == LayoutDirection.Rtl,
      dark = dark,
      actionEnv = actionEnv,
      hybridContent = hybridContent,
      layoutCache = layoutCache,
      overscanRows = overscanRows,
    )
    adapter.submit(plan, vp)
  }
  // A new list state (a new ScrollView node) gets a new RecyclerView, as a new LazyListState starts
  // a LazyColumn over at the top.
  key(state) {
    AndroidView(
      factory = { context ->
        adapter.setEnvironment(
          viewportState = viewportState,
          density = density.density,
          fontScale = density.fontScale,
          isRtl = layoutDirection == LayoutDirection.Rtl,
          dark = dark,
          actionEnv = actionEnv,
          hybridContent = hybridContent,
          layoutCache = layoutCache,
          overscanRows = overscanRows,
        )
        adapter.submit(plan, vp)
        FlatRecyclerView(context, state).also {
          it.isNestedScrollingEnabled = inNestedScroll
          it.setPadding(left, top, right, bottom)
          it.adapter = adapter
        }
      },
      modifier = hostModifier,
      update = { rv ->
        if (rv.isNestedScrollingEnabled != inNestedScroll) {
          rv.isNestedScrollingEnabled = inNestedScroll
        }
        if (
          rv.paddingLeft != left ||
            rv.paddingTop != top ||
            rv.paddingRight != right ||
            rv.paddingBottom != bottom
        ) {
          rv.setPadding(left, top, right, bottom)
          // Items are laid out inside the padding, so FLAT scenes need the new width.
          adapter.refreshFlatItems()
        }
      },
      onRelease = { rv ->
        if (state.view === rv) state.view = null
        rv.adapter = null
        adapter.release()
      },
    )
  }
}

/**
 * Natives of the flat-canvas scene builder (`flat_scene.rs`, registered from
 * `jni_node_tree::flat_scene_methods`).
 *
 * [nativeBuildFlatScene] lays a FLAT_PURE / FLAT_HYBRID list item out in Rust and flattens it into
 * a display list. It returns an owned snapshot pointer, or 0 when the item must render through
 * Compose; [nativeFlatSceneLastFallback] then returns the reason bits (`FLAT_REASON_*` from the
 * classifier, `SCENE_FALLBACK_*` from the builder). A snapshot is immutable and may be read from
 * any thread; free it exactly once with [nativeReleaseFlatScene]. Build on one thread per viewport
 * (the UI thread or a single prefetch thread): FastText's shaping caches are thread-local.
 *
 * Arrays are copied into caller-owned buffers: size them with [nativeFlatSceneArrayLength], then
 * call [nativeFlatSceneCopyInts] / [nativeFlatSceneCopyFloats], which return the count copied, -2
 * when the buffer is too small, or -1 on failure.
 */
internal object FlatSceneBridge {
  /** Packed `flat_ops` display list (ints). */
  const val ARRAY_PAINT_OPS = 0
  /** Glyph runs, FastText `INTS_PER_POSITIONED_RUN` (10) ints each. */
  const val ARRAY_GLYPH_RUNS = 1
  /** Glyph ids (ints). */
  const val ARRAY_GLYPH_IDS = 2
  /** Interleaved glyph positions (floats, [nativeFlatSceneCopyFloats]). */
  const val ARRAY_GLYPH_POSITIONS = 3
  /** Hit regions, [INTS_PER_HIT_REGION] ints each. */
  const val ARRAY_HIT_REGIONS = 4
  /** Accessibility nodes, [INTS_PER_A11Y_NODE] ints each. */
  const val ARRAY_A11Y_NODES = 5
  /** Hybrid mounts, [INTS_PER_HYBRID_MOUNT] ints each. */
  const val ARRAY_HYBRID_MOUNTS = 6
  /**
   * The string table; [nativeFlatSceneArrayLength] is its size, [nativeFlatSceneString] reads it.
   */
  const val ARRAY_STRINGS = 7
  /** Logged nodes (`RENDER_FLAG_HAS_LOGGING`), [INTS_PER_LOGGED_NODE] ints each. */
  const val ARRAY_LOGGED_NODES = 8
  /**
   * Every laid-out node's border box, [INTS_PER_NODE_BOUNDS] ints each. Read only by
   * [LayoutBoundsProbe] (the layout-bounds conformance tests), never on the render path.
   */
  const val ARRAY_NODE_BOUNDS = 9
  /** Nodes with lifecycle or visibility triggers, [INTS_PER_VISIBILITY_NODE] ints each. */
  const val ARRAY_VISIBILITY_NODES = 10

  /** `l, t, r, b` (float bits), `handleLo`, `handleHi`, `flags`. */
  const val INTS_PER_HIT_REGION = 7
  /**
   * `l, t, r, b` (float bits), `handleLo`, `handleHi`, `role`, `label`, `testTag`, `heading`,
   * `flags`, `description` (string index or -1).
   */
  const val INTS_PER_A11Y_NODE = 12
  /** `handleLo`, `handleHi`, `x, y, w, h` (float bits). */
  const val INTS_PER_HYBRID_MOUNT = 6
  /**
   * `handleLo`, `handleHi`, `id`, `ve`, `trackingType`, `trackingDescription` (string index or -1).
   */
  const val INTS_PER_LOGGED_NODE = 6
  /** `handleLo`, `handleHi`, `l, t, r, b` (float bits, item pixels). */
  const val INTS_PER_NODE_BOUNDS = 6
  /**
   * `handleLo`, `handleHi`, `l, t, r, b` (float bits, item pixels), `id` (string index or -1),
   * `mask` (`FLAT_VISIBILITY_*`).
   */
  const val INTS_PER_VISIBILITY_NODE = 8

  @JvmStatic
  external fun nativeBuildFlatScene(
    viewportHandle: Long,
    itemHandle: Long,
    widthPx: Int,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    /** [PerfFlags.androidNativeTextParity], applied to text as the Compose path does. */
    nativeTextParity: Boolean,
    activeHandle: Long,
  ): Long

  @JvmStatic
  external fun nativeBuildAndDiffFlatScene(
    viewportHandle: Long,
    itemHandle: Long,
    widthPx: Int,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    nativeTextParity: Boolean,
    activeHandle: Long,
    prevScene: Long,
    outMeta: LongArray,
  ): Long

  @JvmStatic
  external fun nativeDiffAndSwapFlatScene(prevScene: Long, newScene: Long, outMeta: LongArray): Int

  @CriticalNative @JvmStatic external fun nativeFlatSceneLastFallback(): Int

  @CriticalNative @JvmStatic external fun nativeReleaseFlatScene(scene: Long)

  @CriticalNative @JvmStatic external fun nativeFlatSceneWidthPx(scene: Long): Int

  @CriticalNative @JvmStatic external fun nativeFlatSceneHeightPx(scene: Long): Int

  @CriticalNative
  @JvmStatic
  external fun nativeFlatSceneDiffMask(prevScene: Long, newScene: Long): Int

  @CriticalNative
  @JvmStatic
  external fun nativeFlatSceneChangedStringsMask(prevScene: Long, newScene: Long): Long

  @CriticalNative @JvmStatic external fun nativeFlatSceneStringHash(scene: Long, index: Int): Long

  @CriticalNative @JvmStatic external fun nativeFlatSceneArrayLength(scene: Long, kind: Int): Int

  @JvmStatic external fun nativeFlatSceneCopyInts(scene: Long, kind: Int, out: IntArray): Int

  @JvmStatic external fun nativeFlatSceneCopyFloats(scene: Long, out: FloatArray): Int

  @JvmStatic external fun nativeFlatSceneString(scene: Long, index: Int): String?

  /**
   * Builds and caches the scenes of `itemHandles[from, to)` in the viewport's scene cache. Returns
   * the number built.
   */
  @JvmStatic
  external fun nativePrefetchFlatScenes(
    viewportHandle: Long,
    itemHandles: LongArray,
    from: Int,
    to: Int,
    widthPx: Int,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    nativeTextParity: Boolean,
  ): Int

  /**
   * Like [nativePrefetchFlatScenes], storing the built/cached count in `outBuilt[0]` and returning
   * NUL-separated UTF-8 `OP_DRAW_IMAGE_SLOT` URLs across those scenes (or null when none).
   */
  @JvmStatic
  external fun nativePrefetchFlatScenesWithUrls(
    viewportHandle: Long,
    itemHandles: LongArray,
    from: Int,
    to: Int,
    widthPx: Int,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    nativeTextParity: Boolean,
    outBuilt: IntArray,
  ): ByteArray?

  /**
   * Measures the height in device pixels of `itemHandles[from, to)` laid out at [widthPx], writing
   * the result into `outHeightsPx[0, to - from)` (`-1` when an item cannot be laid out flat).
   * Returns how many items succeeded (`>= 0`).
   */
  @JvmStatic
  external fun nativeMeasureEagerRowHeights(
    viewportHandle: Long,
    itemHandles: LongArray,
    from: Int,
    to: Int,
    widthPx: Int,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    nativeTextParity: Boolean,
    outHeightsPx: IntArray,
  ): Int

  /** Nonzero once a scene build of [item] fell back, until its subtree is edited. */
  @JvmStatic external fun nativeGetFlatDowngraded(viewportHandle: Long, item: Long): Int
}
