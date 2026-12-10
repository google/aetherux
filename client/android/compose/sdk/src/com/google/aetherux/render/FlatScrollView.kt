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
import android.graphics.Canvas
import android.graphics.RenderNode
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewTreeObserver
import android.widget.ScrollView
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Job

/**
 * Direct Android [ScrollView] hosting a non-virtualized (`scroll_virtualized = false`) vertical
 * `NODE_TYPE_SCROLL_VIEW` inside [FlatScreenView] without Compose or
 * [androidx.recyclerview.widget.RecyclerView].
 *
 * All child items are laid out eagerly inside a single [FlatEagerColumnView], with each row backed
 * by its own retained [FlatScene] and hardware [RenderNode] display list.
 */
class FlatScrollView(context: Context) : ScrollView(context) {
  internal val columnView = FlatEagerColumnView(context)

  /** Invoked when a dynamic update introduces a row that cannot be rendered as a flat scene. */
  internal var onFallbackRequired: (() -> Unit)? = null

  private var boundViewportState: AetherHostState? = null
  private var boundNodeId: String = ""
  private var boundNodeHandle: Long = INVALID_NODE_HANDLE
  private var directLazyTarget: LazyScrollTarget? = null
  private var listening = false

  // Scroll-linked state (STATE_SEMANTICS.md §13): the keys, where they are written, and the
  // frame-aligned write pending for the latest scroll.
  private var linkOffsetKey: String? = null
  private var linkProgressKey: String? = null
  private var linkStore: StateStore? = null
  private var linkPending = false
  private var lastLink: Pair<Float, Float>? = null

  /** Whether a scroll-view node is actively bound and planned in this [FlatScrollView]. */
  val isBound: Boolean
    get() = columnView.hasPlan

  /** Number of eagerly laid-out rows currently held by [columnView], for tests and diagnostics. */
  val eagerItemCount: Int
    get() = columnView.entryCount

  /** Number of row scene builds performed by [columnView], for tests and diagnostics. */
  internal val rowSceneBuildsForTest: Int
    get() = columnView.rowSceneBuilds

  private val nodeChangeListener: (LongArray) -> Unit = { changed ->
    if (changed.isNotEmpty()) {
      if (Looper.myLooper() == Looper.getMainLooper()) {
        if (boundViewportState != null) {
          columnView.onNodesChanged(changed)
        }
      } else {
        val vs = boundViewportState
        val vp = vs?.getRawHandleOrZero() ?: 0L
        if (vp != 0L) {
          columnView.prepareUpdateOnBackground(vp, changed)
        }
        MAIN_HANDLER.post {
          if (boundViewportState != null) {
            columnView.onNodesChanged(changed)
          }
        }
      }
    }
  }

  internal fun prepareUpdateOnBackground(vp: Long, changed: LongArray) {
    columnView.prepareUpdateOnBackground(vp, changed)
  }

  init {
    isFillViewport = false
    overScrollMode = OVER_SCROLL_ALWAYS
    addView(columnView, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    columnView.parentMeasureTargetHeightPx =
      if (MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.UNSPECIFIED) {
        resources.displayMetrics.heightPixels
      } else {
        MeasureSpec.getSize(heightMeasureSpec)
      }
    super.onMeasure(widthMeasureSpec, heightMeasureSpec)
  }

  override fun onScrollChanged(l: Int, t: Int, oldl: Int, oldt: Int) {
    super.onScrollChanged(l, t, oldl, oldt)
    columnView.onParentScrolled(t)
    scheduleScrollLink()
  }

  /** Writes the scroll-linked keys on the next animation frame, at most once per frame. */
  private fun scheduleScrollLink() {
    if ((linkOffsetKey == null && linkProgressKey == null) || linkPending) return
    linkPending = true
    postOnAnimation {
      linkPending = false
      writeScrollLink()
    }
  }

  private fun writeScrollLink() {
    val store = linkStore ?: return
    val vs = boundViewportState ?: return
    val density = resources.displayMetrics.density
    val viewport = (height - paddingTop - paddingBottom).coerceAtLeast(0)
    val extent = ((getChildAt(0)?.height ?: 0) - viewport).coerceAtLeast(0)
    val link = ScrollPrimitives.scrollLink(scrollY / density, 0f, extent / density)
    if (link == lastLink) return
    lastLink = link
    fun fmt(v: Float): String {
      val i = v.toInt()
      return if (v == i.toFloat()) i.toString() else v.toString()
    }
    val trusted = vs.isTrusted
    linkOffsetKey?.let {
      store.writeGatedState(it, fmt(link.first), StateWriteSource.LAYOUT_COMMAND, trusted)
    }
    linkProgressKey?.let {
      store.writeGatedState(it, fmt(link.second), StateWriteSource.LAYOUT_COMMAND, trusted)
    }
  }

  internal fun applyContentPadding(plan: LazyScrollPlan) {
    val dm = resources.displayMetrics
    val density = dm.density
    val fontScale = resources.configuration.fontScale
    val isRtl = resources.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL
    val layoutDir = if (isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
    val densityObj = Density(density, fontScale)
    val left = with(densityObj) { plan.contentPadding.calculateLeftPadding(layoutDir).roundToPx() }
    val top = with(densityObj) { plan.contentPadding.calculateTopPadding().roundToPx() }
    val right =
      with(densityObj) { plan.contentPadding.calculateRightPadding(layoutDir).roundToPx() }
    val bottom = with(densityObj) { plan.contentPadding.calculateBottomPadding().roundToPx() }
    if (
      paddingLeft != left || paddingTop != top || paddingRight != right || paddingBottom != bottom
    ) {
      setPadding(left, top, right, bottom)
      clipToPadding = false
    }
  }

  /**
   * Binds the non-virtualized `NODE_TYPE_SCROLL_VIEW` identified by [nodeId] (or [nodeHandle] when
   * [nodeId] is empty, or the root node of [viewportState] when both are unset) into this
   * [FlatScrollView].
   */
  @JvmOverloads
  fun bindViewport(
    viewportState: AetherHostState,
    stateStore: StateStore,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
    nodeHandle: Long = INVALID_NODE_HANDLE,
  ) {
    bindViewport(
      viewportState = viewportState,
      stateStore = stateStore,
      nodeId = nodeId,
      layoutCache = layoutCache,
      navigationListener = navigationListener,
      nodeHandle = nodeHandle,
      prebuilt = null,
    )
  }

  internal fun bindViewport(
    viewportState: AetherHostState,
    stateStore: StateStore,
    nodeId: String = "",
    layoutCache: LayoutCache? = null,
    navigationListener: com.google.aetherux.adapter.NavigationListener? = null,
    nodeHandle: Long = INVALID_NODE_HANDLE,
    prebuilt: PrebuiltEagerScrollMount? = null,
  ) {
    val vp = viewportState.getRawHandleOrZero()
    if (vp == 0L) {
      prebuilt?.releaseIfUnconsumed()
      return
    }
    val node =
      prebuilt?.node
        ?: when {
          nodeId.isNotEmpty() -> upbFindById(vp, nodeId)
          nodeHandle != INVALID_NODE_HANDLE -> UpbNode(nodeHandle)
          else -> UpbNode(UpbTreeBridge.nativeTreeRoot(vp))
        }
    if (!node.isValid) {
      prebuilt?.releaseIfUnconsumed()
      return
    }

    if (node.hasLayoutStyleBackgroundColorArgb(vp)) {
      setBackgroundColor(node.layoutStyleBackgroundColorArgb(vp))
    }

    val plan: LazyScrollPlan
    if (prebuilt != null) {
      plan = prebuilt.plan
    } else {
      // Materialize any windowed repeaters synchronously so an eager ScrollView mounts all items.
      val pending = pendingRepeaters(node, vp, viewportState, observeComposeVersions = false)
      for (repeaterHandle in pending) {
        viewportState.materializeRepeaterSync(repeaterHandle, -1)
      }

      plan =
        planLazyScrollItems(
          vp = vp,
          scrollView = node,
          viewportState = viewportState,
          paddingViewportState = viewportState,
          isVirtualized = false,
          observeComposeVersions = false,
        ) ?: return

      for (i in 0 until plan.size) {
        if (!plan.placeholders[i]) {
          val mode =
            try {
              UpbTreeBridge.nativeGetSubtreeFlatMode(vp, plan.itemHandles[i])
            } catch (_: UnsatisfiedLinkError) {
              FLAT_MODE_PURE
            }
          if (mode != FLAT_MODE_PURE) return
        }
      }
    }

    applyContentPadding(plan)

    val dm = resources.displayMetrics
    val density = dm.density
    val fontScale = resources.configuration.fontScale
    val isRtl = resources.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL
    val dark =
      (resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
        android.content.res.Configuration.UI_MODE_NIGHT_YES

    val resolvedNodeId = if (nodeId.isNotEmpty()) nodeId else node.id(vp)
    if (boundViewportState !== viewportState || boundNodeId != resolvedNodeId) {
      if (boundViewportState !== viewportState && listening) {
        boundViewportState?.removeNodeChangeListener(nodeChangeListener)
        listening = false
      }
      unregisterScrollTargets()
      boundViewportState = viewportState
      boundNodeId = resolvedNodeId
      if (resolvedNodeId.isNotEmpty()) {
        ScrollRegistry.registerNodeFlatScrollView(resolvedNodeId, this, viewportState)
      }
    }
    boundNodeHandle = node.handle
    linkOffsetKey = node.scrollOffsetKey(vp).ifEmpty { null }
    linkProgressKey = node.scrollProgressKey(vp).ifEmpty { null }
    linkStore = stateStore
    lastLink = null
    scheduleScrollLink()
    val target =
      directLazyTarget
        ?: LazyScrollTarget(state = null, eagerFlat = this).also { directLazyTarget = it }
    target.plan = plan
    target.vp = vp
    ScrollRegistry.registerLazyScrollTarget(ScrollRegistry.idFor(viewportState), target)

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

    columnView.onPlanUpdated = { nextPlan, curVp ->
      applyContentPadding(nextPlan)
      directLazyTarget?.let {
        it.plan = nextPlan
        it.vp = curVp
      }
    }
    columnView.onFallbackRequired = { onFallbackRequired?.invoke() }
    columnView.bind(
      viewportState = viewportState,
      scrollNodeHandle = node.handle,
      scrollNodeId = resolvedNodeId,
      initialPlan = plan,
      density = density,
      fontScale = fontScale,
      isRtl = isRtl,
      dark = dark,
      actionEnv = actionEnv,
      layoutCache = layoutCache,
      prebuilt = prebuilt,
    )
    if (!listening) {
      viewportState.addNodeChangeListener(nodeChangeListener)
      listening = true
    }
  }

  private fun unregisterScrollTargets() {
    val vs = boundViewportState
    if (vs != null) {
      if (boundNodeId.isNotEmpty()) {
        ScrollRegistry.unregisterNodeScrollTarget(boundNodeId, vs)
      }
      directLazyTarget?.let {
        ScrollRegistry.unregisterLazyScrollTarget(ScrollRegistry.idFor(vs), it)
      }
    }
    directLazyTarget = null
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    val vs = boundViewportState
    if (vs != null && !listening) {
      vs.addNodeChangeListener(nodeChangeListener)
      listening = true
    }
  }

  override fun onDetachedFromWindow() {
    if (listening) {
      boundViewportState?.removeNodeChangeListener(nodeChangeListener)
      listening = false
    }
    super.onDetachedFromWindow()
  }

  fun release() {
    if (listening) {
      boundViewportState?.removeNodeChangeListener(nodeChangeListener)
      listening = false
    }
    unregisterScrollTargets()
    boundViewportState = null
    boundNodeId = ""
    boundNodeHandle = INVALID_NODE_HANDLE
    onFallbackRequired = null
    columnView.release()
  }

  private companion object {
    val MAIN_HANDLER = Handler(Looper.getMainLooper())
  }
}

/**
 * Cold-boot state pre-built on the `"AetherFlatPrefetch"` thread for a non-virtualized
 * (`scroll_virtualized = false`) `SCROLL_VIEW` mount so [FlatScrollView.bindViewport] and the first
 * [FlatEagerColumnView.onMeasure] pass do not materialize repeaters, plan items, or build row
 * scenes on the UI thread.
 */
internal class PrebuiltEagerScrollMount(
  val node: UpbNode,
  val plan: LazyScrollPlan,
  val rev: Long,
  val contentWidthPx: Int,
  val entries: ArrayList<FlatEagerColumnView.EagerRowEntry>,
  val entriesByHandle: android.util.LongSparseArray<FlatEagerColumnView.EagerRowEntry>,
  val hasStringsOrLoggedNodes: Boolean,
) {
  private var consumed = false

  fun markConsumed() {
    consumed = true
  }

  fun releaseIfUnconsumed() {
    if (consumed) return
    consumed = true
    for (i in 0 until entries.size) {
      entries[i].release()
    }
    entries.clear()
    entriesByHandle.clear()
  }
}

/**
 * Eager vertical column view inside [FlatScrollView] that lays out all items in [LazyScrollPlan]
 * and records each row into its own [RenderNode] display list.
 */
internal class FlatEagerColumnView(context: Context) : View(context) {
  internal class EagerRowEntry(
    val handle: Long,
    var scene: FlatScene? = null,
    var heightPx: Int = scene?.heightPx ?: 0,
    var renderNode: RenderNode? = null,
    var topGapPx: Int = 0,
    var topPx: Int = 0,
    var bottomPx: Int = 0,
    var dirtyDisplayList: Boolean = true,
    var lastRebuildPass: Int = 0,
  ) {
    /** Runs the row's lifecycle and visibility triggers; null until its scene has any. */
    var visibility: FlatSceneVisibility? = null
    /** The scene [visibility] was last bound to, and the row top it was bound at. */
    var visibilityScene: FlatScene? = null
    var visibilityTopPx: Int = 0

    /** Whether [visibility] is behind the row's scene or position. */
    val visibilityStale: Boolean
      get() {
        val s = scene ?: return false
        return s !== visibilityScene || (visibility != null && visibilityTopPx != topPx)
      }

    /** The row's nodes leave: `onDisappear`, trackers disposed. */
    fun unbindVisibility() {
      visibility?.unbind()
      visibility = null
      visibilityScene = null
    }

    fun release() {
      unbindVisibility()
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        renderNode?.discardDisplayList()
      }
      renderNode = null
      scene?.releaseNative()
      scene = null
    }
  }

  private class PreparedScene(val rev: Long, val widthPx: Int, val scene: FlatScene)

  private class SyncResult(val totalHeight: Int, val survivingCount: Int)

  internal var onPlanUpdated: ((LazyScrollPlan, Long) -> Unit)? = null
  internal var onFallbackRequired: (() -> Unit)? = null

  @Volatile private var viewportState: AetherHostState? = null
  @Volatile private var scrollNodeHandle: Long = INVALID_NODE_HANDLE
  @Volatile private var scrollNodeId: String = ""
  @Volatile private var plan: LazyScrollPlan? = null
  @Volatile private var committedPlan: LazyScrollPlan? = null
  @Volatile private var density: Float = 1f
  @Volatile private var fontScale: Float = 1f
  @Volatile private var isRtl: Boolean = false
  @Volatile private var dark: Boolean = false
  private var actionEnv: FlatActionEnv? = null
  private var layoutCache: LayoutCache? = null

  private val replayer =
    FlatSceneReplayer().apply { iconFontScale = context.resources.configuration.fontScale }
  private var _images: FlatImageLoader? = null
  private val images: FlatImageLoader
    get() =
      _images
        ?: FlatImageLoader(this) { actionEnv!!.coroutineScope }
          .also {
            it.layoutCache = layoutCache
            _images = it
          }

  private val imageSource =
    object : FlatImageSource {
      override fun image(url: String): FlatLoadedImage? = _images?.image(url)
    }
  private var loggedHandles: HashSet<Long>? = null

  private var entries = ArrayList<EagerRowEntry>()
  private var entriesByHandle = android.util.LongSparseArray<EagerRowEntry>()
  @Volatile private var lastMeasuredWidthPx: Int = -1
  internal var parentMeasureTargetHeightPx: Int = 0
  private var lastDrawnWindowTopPx: Int = Int.MAX_VALUE
  private var lastDrawnWindowBottomPx: Int = Int.MIN_VALUE
  private var lastTreeRevision: Long = -1L
  private var structuralDirty: Boolean = true
  private var rebuildPassCounter: Int = 0
  private val diffMeta = LongArray(4)
  private var prefetchHandlesScratch = LongArray(0)
  private var measureHeightsScratch = IntArray(0)

  private val preparedLock = Any()
  private var preparedPlan: LazyScrollPlan? = null
  private var preparedPlanRev: Long = -1L
  private var preparedPlanVp: Long = 0L
  private var lastPreparedRev: Long = -1L
  private var lastPreparedWidthPx: Int = -1
  private val preparedScenes = android.util.LongSparseArray<PreparedScene>()

  private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
  private val longPressTimeout = ViewConfiguration.getLongPressTimeout().toLong()
  private var downX = 0f
  private var downY = 0f
  private var downRowIndex = -1
  private var downHitNode: Long = INVALID_NODE_HANDLE
  private var downRunRef: Int = -1
  private var longPressFired = false
  private var pressJob: Job? = null
  private var longPressRunnable: Runnable? = null

  internal var rowSceneBuilds: Int = 0
    private set

  val hasPlan: Boolean
    get() = plan != null

  val entryCount: Int
    get() = entries.size

  internal fun entryTopPx(index: Int): Int? =
    if (index in 0 until entries.size) entries[index].topPx else null

  fun bind(
    viewportState: AetherHostState,
    scrollNodeHandle: Long,
    scrollNodeId: String,
    initialPlan: LazyScrollPlan,
    density: Float,
    fontScale: Float,
    isRtl: Boolean,
    dark: Boolean,
    actionEnv: FlatActionEnv,
    layoutCache: LayoutCache?,
    prebuilt: PrebuiltEagerScrollMount? = null,
  ) {
    val envChanged =
      this.viewportState !== viewportState ||
        this.density != density ||
        this.fontScale != fontScale ||
        this.isRtl != isRtl ||
        this.dark != dark
    this.viewportState = viewportState
    this.scrollNodeHandle = scrollNodeHandle
    this.scrollNodeId = scrollNodeId
    this.plan = initialPlan
    this.density = density
    this.fontScale = fontScale
    this.isRtl = isRtl
    this.dark = dark
    this.actionEnv = actionEnv
    this.layoutCache = layoutCache
    _images?.layoutCache = layoutCache
    if (envChanged) {
      clearEntries()
      _images?.cancel()
      loggedHandles?.clear()
      lastMeasuredWidthPx = -1
      lastTreeRevision = -1L
    }
    if (prebuilt != null && prebuilt.contentWidthPx > 0) {
      clearEntries()
      prebuilt.markConsumed()
      entries = prebuilt.entries
      entriesByHandle = prebuilt.entriesByHandle
      committedPlan = initialPlan
      lastMeasuredWidthPx = prebuilt.contentWidthPx
      lastTreeRevision = prebuilt.rev
      structuralDirty = false
      var builtCount = 0
      for (i in 0 until entries.size) {
        val s = entries[i].scene
        if (s != null) {
          builtCount++
          if (prebuilt.hasStringsOrLoggedNodes) {
            onSceneBuilt(s)
          }
        }
      }
      rowSceneBuilds += builtCount
      requestLayout()
      invalidate()
      return
    }
    prebuilt?.releaseIfUnconsumed()
    val vp = viewportState.getRawHandleOrZero()
    if (vp != 0L) {
      lastTreeRevision = treeRevision(vp)
    }
    structuralDirty = true
    requestLayout()
    invalidate()
  }

  private fun treeRevision(vp: Long): Long =
    try {
      UpbTreeBridge.nativeTreeRevision(vp)
    } catch (_: UnsatisfiedLinkError) {
      -1L
    }

  private fun resolveScrollNode(vp: Long): UpbNode {
    if (scrollNodeId.isNotEmpty()) {
      val byId = upbFindById(vp, scrollNodeId)
      if (byId.isValid) {
        scrollNodeHandle = byId.handle
        return byId
      }
    }
    return UpbNode(scrollNodeHandle)
  }

  private fun replanNow(vp: Long, vs: AetherHostState): LazyScrollPlan? {
    val node = resolveScrollNode(vp)
    if (!node.isValid) return null
    val pending = pendingRepeaters(node, vp, vs, observeComposeVersions = false)
    for (repeaterHandle in pending) {
      vs.materializeRepeaterSync(repeaterHandle, -1)
    }
    return planLazyScrollItems(
      vp = vp,
      scrollView = node,
      viewportState = vs,
      paddingViewportState = vs,
      isVirtualized = false,
      observeComposeVersions = false,
    )
  }

  private fun viewportScrollY(): Int = (parent as? View)?.scrollY ?: 0

  private fun viewportHeightPx(): Int {
    val parentH =
      (parent as? View)?.let { if (it.height > 0) it.height else it.measuredHeight } ?: 0
    if (parentH > 0) return parentH
    if (parentMeasureTargetHeightPx > 0) return parentMeasureTargetHeightPx
    val selfH = if (height > 0) height else measuredHeight
    if (selfH > 0) return selfH
    return resources.displayMetrics.heightPixels.coerceAtLeast(1)
  }

  internal fun onParentScrolled(scrollY: Int) {
    val vh = viewportHeightPx()
    val visibleTop = scrollY.coerceAtLeast(0)
    val totalH = if (height > 0) height else measuredHeight
    val visibleBottom = scrollY + minOf(vh, totalH)
    if (visibleTop < lastDrawnWindowTopPx || visibleBottom > lastDrawnWindowBottomPx) {
      super.invalidate()
    }
  }

  override fun invalidate() {
    // If an async image finishes loading, mark rows with strings (image URLs) dirty so their
    // RenderNode display lists re-record with the loaded bitmap on the next draw.
    if (_images != null) {
      for (i in 0 until entries.size) {
        val e = entries[i]
        val s = e.scene
        if (s != null && s.stringsSize > 0) {
          e.dirtyDisplayList = true
        }
      }
    }
    super.invalidate()
  }

  internal fun prepareUpdateOnBackground(vp: Long, changed: LongArray) {
    val vs = viewportState ?: return
    val widthPx = lastMeasuredWidthPx
    val currentPlan = plan
    if (vp == 0L || widthPx <= 0 || currentPlan == null || changed.isEmpty()) return
    val rev = treeRevision(vp)
    synchronized(preparedLock) {
      if (rev >= 0L && rev == lastPreparedRev && widthPx == lastPreparedWidthPx) return
      lastPreparedRev = rev
      lastPreparedWidthPx = widthPx
    }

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
        val next = replanNow(vp, vs)
        if (next != null) {
          synchronized(preparedLock) {
            preparedPlan = next
            preparedPlanRev = rev
            preparedPlanVp = vp
          }
          next
        } else {
          currentPlan
        }
      } else {
        currentPlan
      }

    val prev = committedPlan
    val prevHandles = android.util.LongSparseArray<Boolean>(prev?.size ?: 0)
    if (prev != null) {
      for (i in 0 until prev.size) {
        if (!prev.placeholders[i]) {
          prevHandles.put(prev.itemHandles[i], true)
        }
      }
    }

    // Only prebuild up to the viewport + overscan budget of new rows so a 1,000-row replace/append
    // does not build 980 off-screen FlatScenes on the background thread.
    val toBuild = android.util.LongSparseArray<Boolean>()
    var survivingCount = 0
    for (i in 0 until activePlan.size) {
      if (activePlan.placeholders[i]) continue
      val h = activePlan.itemHandles[i]
      if (prevHandles.get(h) != null) {
        survivingCount++
      } else if (
        toBuild.size() < MAX_BACKGROUND_PREBUILD_SCENES &&
          survivingCount < MAX_BACKGROUND_PREBUILD_SCENES
      ) {
        toBuild.put(h, true)
      }
    }

    if (survivingCount > 0) {
      val postObserved = activePlan.observedHandles
      for (h in changed) {
        if (postObserved.isNotEmpty() && postObserved.any { it == h }) continue
        var cur = h
        var depth = 0
        while (cur != INVALID_NODE_HANDLE && cur != 0L && depth < MAX_ANCESTOR_WALK) {
          if (postObserved.isNotEmpty() && postObserved.any { it == cur }) break
          if (prevHandles.get(cur) != null) {
            // Only prebuild scenes for surviving rows within the initial visible window budget.
            if (toBuild.size() < MAX_BACKGROUND_PREBUILD_SCENES) {
              toBuild.put(cur, true)
            }
            break
          }
          cur =
            try {
              UpbTreeBridge.nativeTreeParent(vp, cur)
            } catch (_: UnsatisfiedLinkError) {
              INVALID_NODE_HANDLE
            }
          depth++
        }
      }
    }

    val buildCount = toBuild.size()
    if (buildCount == 0) return
    try {
      FastTextFontRegistry.ensureInitialized()
      val bgMeta = LongArray(4)
      val curDensity = density
      val curFontScale = fontScale
      val curIsRtl = isRtl
      val curDark = dark
      val parity = PerfFlags.androidNativeTextParity
      for (i in 0 until buildCount) {
        val h = toBuild.keyAt(i)
        val ptr =
          FlatSceneBridge.nativeBuildAndDiffFlatScene(
            vp,
            h,
            widthPx,
            curDensity,
            curFontScale,
            curIsRtl,
            curDark,
            parity,
            0L,
            0L,
            bgMeta,
          )
        if (ptr != 0L) {
          val scene = FlatScene.createRetainedFromMeta(ptr, bgMeta)
          FastTextFontRegistry.prewarmSceneFonts(scene.glyphRuns, scene.glyphRunsSize)
          synchronized(preparedLock) {
            preparedScenes.get(h)?.scene?.releaseNative()
            preparedScenes.put(h, PreparedScene(rev, widthPx, scene))
          }
        }
      }
    } catch (_: UnsatisfiedLinkError) {
      // Ignore in JVM-only environments without native library.
    }
  }

  private fun takePreparedPlan(rev: Long, vp: Long): LazyScrollPlan? =
    synchronized(preparedLock) {
      val p = preparedPlan
      if (p != null && preparedPlanVp == vp && (rev < 0L || preparedPlanRev == rev)) {
        preparedPlan = null
        p
      } else {
        null
      }
    }

  private fun takePreparedScene(handle: Long, rev: Long, widthPx: Int): FlatScene? =
    synchronized(preparedLock) {
      val ps = preparedScenes.get(handle) ?: return null
      preparedScenes.remove(handle)
      if (ps.widthPx == widthPx && (rev < 0L || ps.rev == rev)) {
        ps.scene
      } else {
        ps.scene.releaseNative()
        null
      }
    }

  private fun trimPreparedScenesUpTo(rev: Long) {
    synchronized(preparedLock) {
      var i = preparedScenes.size() - 1
      while (i >= 0) {
        val ps = preparedScenes.valueAt(i)
        if (rev < 0L || ps.rev <= rev) {
          ps.scene.releaseNative()
          preparedScenes.removeAt(i)
        }
        i--
      }
    }
  }

  private fun clearPreparedUpdates() {
    synchronized(preparedLock) {
      preparedPlan = null
      preparedPlanRev = -1L
      preparedPlanVp = 0L
      lastPreparedRev = -1L
      lastPreparedWidthPx = -1
      for (i in 0 until preparedScenes.size()) {
        preparedScenes.valueAt(i).scene.releaseNative()
      }
      preparedScenes.clear()
    }
  }

  fun onNodesChanged(changed: LongArray) {
    val vs = viewportState ?: return
    val vp = vs.getRawHandleOrZero()
    if (vp == 0L || changed.isEmpty()) return

    val rev = treeRevision(vp)
    if (rev >= 0L && rev == lastTreeRevision && !structuralDirty) {
      return
    }
    lastTreeRevision = rev

    val currentPlan = plan
    val observed = currentPlan?.observedHandles
    var structuralChanged = false
    if (observed != null && observed.isNotEmpty()) {
      for (h in changed) {
        if (observed.any { it == h }) {
          structuralChanged = true
          break
        }
      }
    }

    if (structuralChanged) {
      val nextPlan = takePreparedPlan(rev, vp) ?: replanNow(vp, vs)
      if (nextPlan != null) {
        plan = nextPlan
        structuralDirty = true
        onPlanUpdated?.invoke(nextPlan, vp)
      }
    }

    val widthPx = lastMeasuredWidthPx
    val pass = ++rebuildPassCounter
    val wasStructuralDirty = structuralDirty
    var survivingCount = entriesByHandle.size()

    try {
      if (wasStructuralDirty) {
        if (widthPx > 0) {
          val syncRes = syncEntriesAndPositions(vp, widthPx, pass, rev)
          survivingCount = syncRes.survivingCount
          if (syncRes.totalHeight != measuredHeight || syncRes.totalHeight != height) {
            requestLayout()
          }
        } else {
          requestLayout()
          survivingCount = 0
        }
      }

      var anyInPlaceUpdated = false
      var anyHeightChanged = false
      if (widthPx > 0 && survivingCount > 0) {
        FastTextFontRegistry.ensureInitialized()
        val scrollY = viewportScrollY()
        val vh = viewportHeightPx()
        val minY = scrollY - vh / 2
        val maxY = scrollY + vh + vh / 2
        val postObserved = plan?.observedHandles
        var offscreenCount = 0
        for (h in changed) {
          if (postObserved != null && postObserved.any { it == h }) continue
          var cur = h
          var depth = 0
          while (cur != INVALID_NODE_HANDLE && cur != 0L && depth < MAX_ANCESTOR_WALK) {
            if (postObserved != null && postObserved.any { it == cur }) break
            val entry = entriesByHandle.get(cur)
            if (entry != null) {
              if (entry.lastRebuildPass != pass) {
                entry.lastRebuildPass = pass
                val inWindow = entry.bottomPx > minY && entry.topPx < maxY
                if (entry.scene != null || inWindow) {
                  val oldHeight = entry.heightPx
                  if (rebuildRowSceneInPlace(vp, entry, widthPx, rev)) {
                    anyInPlaceUpdated = true
                    if (entry.heightPx != oldHeight) {
                      anyHeightChanged = true
                    }
                  }
                } else {
                  if (offscreenCount >= prefetchHandlesScratch.size) {
                    prefetchHandlesScratch =
                      prefetchHandlesScratch.copyOf(maxOf(16, prefetchHandlesScratch.size * 2))
                  }
                  prefetchHandlesScratch[offscreenCount++] = entry.handle
                }
              }
              break
            }
            cur = UpbTreeBridge.nativeTreeParent(vp, cur)
            depth++
          }
        }
        if (offscreenCount > 0) {
          if (measureHeightsScratch.size < offscreenCount) {
            measureHeightsScratch = IntArray(maxOf(offscreenCount, measureHeightsScratch.size * 2))
          }
          val measured =
            try {
              FlatSceneBridge.nativeMeasureEagerRowHeights(
                vp,
                prefetchHandlesScratch,
                0,
                offscreenCount,
                widthPx,
                density,
                fontScale,
                isRtl,
                dark,
                PerfFlags.androidNativeTextParity,
                measureHeightsScratch,
              )
            } catch (_: UnsatisfiedLinkError) {
              0
            }
          if (measured > 0) {
            for (k in 0 until offscreenCount) {
              val newH = measureHeightsScratch[k]
              if (newH >= 0) {
                val e = entriesByHandle.get(prefetchHandlesScratch[k])
                if (e != null && e.heightPx != newH) {
                  e.heightPx = newH
                  anyHeightChanged = true
                }
              }
            }
          }
        }
      }

      if (anyHeightChanged) {
        if (widthPx > 0) {
          val totalHeight = recomputePositions()
          if (totalHeight != measuredHeight || totalHeight != height) {
            requestLayout()
          }
        } else {
          requestLayout()
        }
        super.invalidate()
      } else if (wasStructuralDirty || anyInPlaceUpdated) {
        super.invalidate()
      }
    } finally {
      trimPreparedScenesUpTo(rev)
    }
  }

  private fun recomputePositions(): Int {
    var y = 0
    for (i in 0 until entries.size) {
      val entry = entries[i]
      val hPx = entry.heightPx
      val effectiveGap = if (hPx > 0) entry.topGapPx else 0
      y += effectiveGap
      entry.topPx = y
      y += hPx
      entry.bottomPx = y
    }
    return y
  }

  private var visibilitySyncPosted = false
  private val visibilitySync = Runnable {
    visibilitySyncPosted = false
    syncRowVisibility()
  }
  private val visibilityScrollListener = ViewTreeObserver.OnScrollChangedListener {
    updateRowVisibility()
  }

  /** Single taps on `HIT_FLAG_DOUBLE_TAP` regions wait for a possible second tap. */
  private val doubleTaps = FlatDoubleTapRecognizer(this)
  private var downHitFlags = 0
  private var visibilityScrollObserver: ViewTreeObserver? = null

  /** Binds rows whose scene or position changed, off the measure / draw pass that changed them. */
  private fun scheduleVisibilitySync() {
    if (visibilitySyncPosted || !isAttachedToWindow) return
    visibilitySyncPosted = true
    post(visibilitySync)
  }

  /**
   * Hands each built row's visibility nodes to its [FlatSceneVisibility] (rows at their offset in
   * this column), firing `onAppear` / `onDisappear` for nodes that arrived / left. Rows get their
   * scenes as they near the window, so a row's `onAppear` runs when it is first built rather than
   * with the whole column as an eager Compose `Column` would run it.
   */
  private fun syncRowVisibility() {
    if (!isAttachedToWindow) return
    val env = actionEnv ?: return
    val vp = viewportState?.getRawHandleOrZero() ?: 0L
    if (vp == 0L) return
    for (i in 0 until entries.size) {
      val entry = entries[i]
      if (!entry.visibilityStale) continue
      val s = entry.scene ?: continue
      if (s !== entry.visibilityScene) {
        if (s.visibilityNodeCount > 0 || entry.visibility != null) {
          val v = entry.visibility ?: FlatSceneVisibility(this).also { entry.visibility = it }
          v.bind(env, vp, s, 0f, entry.topPx.toFloat())
        }
        entry.visibilityScene = s
      } else {
        entry.visibility?.moveTo(0f, entry.topPx.toFloat())
      }
      entry.visibilityTopPx = entry.topPx
    }
    syncVisibilityScrollListener()
  }

  private fun updateRowVisibility() {
    for (i in 0 until entries.size) entries[i].visibility?.update()
  }

  private fun unbindRowVisibility() {
    removeCallbacks(visibilitySync)
    visibilitySyncPosted = false
    for (i in 0 until entries.size) entries[i].unbindVisibility()
    syncVisibilityScrollListener()
  }

  /** Listens to window scrolls only while attached and some row tracks a visible ratio. */
  private fun syncVisibilityScrollListener() {
    var want = false
    if (isAttachedToWindow) {
      for (i in 0 until entries.size) {
        if (entries[i].visibility?.tracksRatio == true) {
          want = true
          break
        }
      }
    }
    val current = visibilityScrollObserver
    if (want && current == null) {
      val observer = viewTreeObserver
      observer.addOnScrollChangedListener(visibilityScrollListener)
      visibilityScrollObserver = observer
    } else if (!want && current != null) {
      if (current.isAlive) current.removeOnScrollChangedListener(visibilityScrollListener)
      visibilityScrollObserver = null
    }
  }

  private fun onSceneBuilt(scene: FlatScene) {
    if (scene.stringsSize > 0) {
      images.bind(scene)
    }
    if (scene.loggedNodeCount > 0) {
      val vp = viewportState?.getRawHandleOrZero() ?: 0L
      val set = loggedHandles ?: HashSet<Long>().also { loggedHandles = it }
      for (i in 0 until scene.loggedNodeCount) {
        val handle = scene.loggedHandle(i)
        if (set.add(handle)) {
          com.google.aetherux.adapter.Telemetry.logImpression(
            scene.loggedId(i),
            scene.loggedMetadata(i, vp),
            scene.loggedPayload(i, vp),
          )
        }
      }
    }
  }

  private fun rebuildRowSceneInPlace(
    vp: Long,
    entry: EagerRowEntry,
    widthPx: Int,
    rev: Long,
  ): Boolean {
    val prebuilt = takePreparedScene(entry.handle, rev, widthPx)
    if (prebuilt != null) {
      rowSceneBuilds++
      entry.scene?.releaseNative()
      entry.scene = prebuilt
      entry.heightPx = prebuilt.heightPx
      onSceneBuilt(prebuilt)
      entry.dirtyDisplayList = true
      return true
    }

    val existing = entry.scene
    if (existing == null) {
      val built = ensureRowScene(vp, entry, widthPx, rev, recomputeOnHeightDiff = false)
      return built != null
    }
    val meta = existing.diffMetaScratch
    val prevPtr = existing.nativePtr
    val ptr =
      try {
        FlatSceneBridge.nativeBuildAndDiffFlatScene(
          vp,
          entry.handle,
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
      } catch (_: UnsatisfiedLinkError) {
        return false
      }
    if (ptr == 0L) {
      if (UpbNode(entry.handle).isValid && FlatSceneBridge.nativeFlatSceneLastFallback() != 0) {
        onFallbackRequired?.invoke()
      }
      return false
    }
    rowSceneBuilds++
    try {
      existing.updateFromPreDiffedNative(ptr, meta)
    } catch (t: Throwable) {
      existing.nativePtr = 0L
      FlatSceneBridge.nativeReleaseFlatScene(ptr)
      throw t
    }
    entry.heightPx = existing.heightPx
    onSceneBuilt(existing)
    entry.dirtyDisplayList = true
    return true
  }

  private fun ensureRowScene(
    vp: Long,
    entry: EagerRowEntry,
    widthPx: Int,
    rev: Long = lastTreeRevision,
    recomputeOnHeightDiff: Boolean = true,
  ): FlatScene? {
    entry.scene?.let {
      return it
    }
    val prebuilt = takePreparedScene(entry.handle, rev, widthPx)
    val scene =
      if (prebuilt != null) {
        rowSceneBuilds++
        prebuilt
      } else {
        FastTextFontRegistry.ensureInitialized()
        val ptr =
          try {
            FlatSceneBridge.nativeBuildAndDiffFlatScene(
              vp,
              entry.handle,
              widthPx,
              density,
              fontScale,
              isRtl,
              dark,
              PerfFlags.androidNativeTextParity,
              0L,
              0L,
              diffMeta,
            )
          } catch (_: UnsatisfiedLinkError) {
            return null
          }
        if (ptr == 0L) {
          if (UpbNode(entry.handle).isValid && FlatSceneBridge.nativeFlatSceneLastFallback() != 0) {
            onFallbackRequired?.invoke()
          }
          return null
        }
        rowSceneBuilds++
        FlatScene.createRetainedFromMeta(ptr, diffMeta)
      }
    onSceneBuilt(scene)
    entry.scene = scene
    entry.dirtyDisplayList = true
    if (scene.heightPx != entry.heightPx) {
      entry.heightPx = scene.heightPx
      if (recomputeOnHeightDiff && entries.isNotEmpty()) {
        val totalHeight = recomputePositions()
        if (totalHeight != measuredHeight || totalHeight != height) {
          requestLayout()
        }
      }
    }
    return scene
  }

  private fun recordRowRenderNode(
    entry: EagerRowEntry,
    scene: FlatScene,
    widthPx: Int,
  ): RenderNode? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
      entry.dirtyDisplayList = false
      return null
    }
    val rn =
      entry.renderNode
        ?: RenderNode("AetherEagerRow").also {
          it.clipToBounds = false
          entry.renderNode = it
        }
    val w = scene.widthPx.coerceAtLeast(widthPx)
    val h = scene.heightPx.coerceAtLeast(0)
    rn.setPosition(0, 0, w, h)
    val rc: Canvas = rn.beginRecording(w, h)
    try {
      replayer.draw(rc, scene, if (_images != null) imageSource else null)
    } finally {
      rn.endRecording()
    }
    entry.dirtyDisplayList = false
    return rn
  }

  private fun syncEntriesAndPositions(
    vp: Long,
    widthPx: Int,
    pass: Int = ++rebuildPassCounter,
    rev: Long = treeRevision(vp),
  ): SyncResult {
    val p = plan ?: return SyncResult(0, 0)
    val widthChanged = widthPx != lastMeasuredWidthPx
    lastMeasuredWidthPx = widthPx
    if (widthChanged) {
      clearEntries()
    }

    FastTextFontRegistry.ensureInitialized()

    val nextEntries = ArrayList<EagerRowEntry>(p.size)
    val nextByHandle = android.util.LongSparseArray<EagerRowEntry>(p.size)
    var survivingCount = 0
    var missingCount = 0
    for (i in 0 until p.size) {
      if (p.placeholders[i]) continue
      val h = p.itemHandles[i]
      val gapDp = p.topGapsDp[i]
      val gapPx = if (gapDp > 0f) (gapDp * density).roundToInt() else 0
      val existing = entriesByHandle.get(h)
      if (existing != null) {
        entriesByHandle.remove(h)
        existing.topGapPx = gapPx
        survivingCount++
        nextEntries.add(existing)
        nextByHandle.put(h, existing)
      } else {
        val prebuilt = takePreparedScene(h, rev, widthPx)
        if (prebuilt != null) {
          rowSceneBuilds++
          onSceneBuilt(prebuilt)
          val entry =
            EagerRowEntry(
              handle = h,
              scene = prebuilt,
              heightPx = prebuilt.heightPx,
              renderNode = null,
              topGapPx = gapPx,
              dirtyDisplayList = true,
              lastRebuildPass = pass,
            )
          nextEntries.add(entry)
          nextByHandle.put(h, entry)
        } else {
          if (missingCount >= prefetchHandlesScratch.size) {
            prefetchHandlesScratch =
              prefetchHandlesScratch.copyOf(maxOf(16, p.size, prefetchHandlesScratch.size * 2))
          }
          prefetchHandlesScratch[missingCount++] = h
          val entry =
            EagerRowEntry(
              handle = h,
              scene = null,
              heightPx = -1,
              renderNode = null,
              topGapPx = gapPx,
              dirtyDisplayList = true,
              lastRebuildPass = pass,
            )
          nextEntries.add(entry)
          nextByHandle.put(h, entry)
        }
      }
    }

    // Release any entries whose handles were removed from the plan (no cross-key pooling).
    for (i in 0 until entriesByHandle.size()) {
      entriesByHandle.valueAt(i).release()
    }

    if (missingCount > 0) {
      if (measureHeightsScratch.size < missingCount) {
        measureHeightsScratch = IntArray(maxOf(missingCount, measureHeightsScratch.size * 2))
      }
      val measuredOk =
        try {
          FlatSceneBridge.nativeMeasureEagerRowHeights(
            vp,
            prefetchHandlesScratch,
            0,
            missingCount,
            widthPx,
            density,
            fontScale,
            isRtl,
            dark,
            PerfFlags.androidNativeTextParity,
            measureHeightsScratch,
          )
        } catch (_: UnsatisfiedLinkError) {
          0
        }
      if (measuredOk == 0) {
        for (k in 0 until missingCount) {
          measureHeightsScratch[k] = -1
        }
      }
      for (k in 0 until missingCount) {
        val h = prefetchHandlesScratch[k]
        val entry = nextByHandle.get(h) ?: continue
        val mHeight = measureHeightsScratch[k]
        if (mHeight >= 0) {
          entry.heightPx = mHeight
        } else {
          val built = ensureRowScene(vp, entry, widthPx, rev, recomputeOnHeightDiff = false)
          if (built == null) {
            nextByHandle.remove(h)
          }
        }
      }
    }

    val scrollY = viewportScrollY()
    val vh = viewportHeightPx()
    val minY = scrollY - vh / 2
    val maxY = scrollY + vh + vh / 2

    val finalEntries = ArrayList<EagerRowEntry>(nextEntries.size)
    var y = 0
    for (i in 0 until nextEntries.size) {
      val entry = nextEntries[i]
      if (nextByHandle.get(entry.handle) == null) continue
      var hPx = entry.heightPx
      val previewGap = if (hPx > 0) entry.topGapPx else 0
      val previewTop = y + previewGap
      val previewBottom = previewTop + hPx
      if (entry.scene == null && previewBottom > minY && previewTop < maxY) {
        val built = ensureRowScene(vp, entry, widthPx, rev, recomputeOnHeightDiff = false)
        if (built == null) {
          nextByHandle.remove(entry.handle)
          continue
        }
        entry.lastRebuildPass = pass
        hPx = built.heightPx
        entry.heightPx = hPx
      }
      val effectiveGap = if (hPx > 0) entry.topGapPx else 0
      y += effectiveGap
      entry.topPx = y
      y += hPx
      entry.bottomPx = y
      finalEntries.add(entry)
    }

    entriesByHandle = nextByHandle
    entries = finalEntries
    committedPlan = p
    structuralDirty = false
    return SyncResult(y, survivingCount)
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    val widthPx =
      if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) {
        val parentPad = (parent as? View)?.let { it.paddingLeft + it.paddingRight } ?: 0
        (resources.displayMetrics.widthPixels - parentPad).coerceAtLeast(0)
      } else {
        MeasureSpec.getSize(widthMeasureSpec)
      }
    val vs = viewportState
    val vp = vs?.getRawHandleOrZero() ?: 0L
    if (vp == 0L || widthPx <= 0 || plan == null) {
      setMeasuredDimension(resolveSize(widthPx.coerceAtLeast(0), widthMeasureSpec), 0)
      return
    }
    val totalHeight =
      if (structuralDirty || widthPx != lastMeasuredWidthPx) {
        syncEntriesAndPositions(vp, widthPx).totalHeight
      } else if (entries.isEmpty()) {
        0
      } else {
        entries[entries.size - 1].bottomPx
      }
    setMeasuredDimension(
      resolveSize(widthPx, widthMeasureSpec),
      resolveSize(totalHeight, heightMeasureSpec),
    )
  }

  override fun onDraw(canvas: Canvas) {
    val list = entries
    val count = list.size
    if (count == 0) return
    val vp = viewportState?.getRawHandleOrZero() ?: 0L
    if (vp == 0L) return

    val scrollY = viewportScrollY()
    val vh = viewportHeightPx()
    val overscan = maxOf(vh / 2, (256f * density).roundToInt())
    val winTop = (scrollY - overscan).coerceAtLeast(0)
    val winBottom = scrollY + vh + overscan
    lastDrawnWindowTopPx = winTop
    lastDrawnWindowBottomPx = winBottom
    val cb = canvas.clipBounds
    val clipTop = if (cb.bottom > cb.top) maxOf(cb.top, winTop) else winTop
    val clipBottom = if (cb.bottom > cb.top) minOf(cb.bottom, winBottom) else winBottom
    val startIdx = findFirstRowIntersecting(list, clipTop)
    val hw = canvas.isHardwareAccelerated
    val w = width.coerceAtLeast(lastMeasuredWidthPx)
    val imgs = if (_images != null) imageSource else null

    for (i in startIdx until count) {
      val entry = list[i]
      if (entry.topPx >= clipBottom) break
      if (entry.bottomPx <= clipTop) continue
      val scene = ensureRowScene(vp, entry, w) ?: continue
      if (hw && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        val currentRn = entry.renderNode
        val rn =
          if (entry.dirtyDisplayList || currentRn == null || !currentRn.hasDisplayList()) {
            recordRowRenderNode(entry, scene, w)
          } else {
            currentRn
          }
        if (rn != null) {
          canvas.save()
          canvas.translate(0f, entry.topPx.toFloat())
          canvas.drawRenderNode(rn)
          canvas.restore()
          continue
        }
      }
      canvas.save()
      canvas.translate(0f, entry.topPx.toFloat())
      replayer.draw(canvas, scene, imgs)
      canvas.restore()
    }
    for (i in 0 until count) {
      if (list[i].visibilityStale) {
        scheduleVisibilitySync()
        break
      }
    }
  }

  private fun findFirstRowIntersecting(list: ArrayList<EagerRowEntry>, yPx: Int): Int {
    var lo = 0
    var hi = list.size - 1
    var ans = list.size
    while (lo <= hi) {
      val mid = (lo + hi) ushr 1
      if (list[mid].bottomPx > yPx) {
        ans = mid
        hi = mid - 1
      } else {
        lo = mid + 1
      }
    }
    return ans.coerceAtMost(list.size)
  }

  private fun findRowAtY(list: ArrayList<EagerRowEntry>, yPx: Float): Int {
    val y = yPx.toInt()
    val idx = findFirstRowIntersecting(list, y)
    if (idx < list.size) {
      val entry = list[idx]
      if (y >= entry.topPx && y < entry.bottomPx) {
        return idx
      }
    }
    return -1
  }

  private fun obtainLongPress(): Runnable =
    longPressRunnable
      ?: Runnable {
          val hit = downHitNode
          if (hit == INVALID_NODE_HANDLE) return@Runnable
          val env = actionEnv ?: return@Runnable
          val vp = viewportState?.getRawHandleOrZero() ?: 0L
          if (vp == 0L) return@Runnable
          if (downRunRef != -1) {
            if (FlatNodeActions.runAction(env, vp, hit, downRunRef, RUN_LONG_PRESS_TRIGGERS)) {
              longPressFired = true
              performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            }
            return@Runnable
          }
          longPressFired = true
          performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
          FlatNodeActions.longClick(env, vp, hit)
          pressJob?.cancel()
          pressJob = null
        }
        .also { longPressRunnable = it }

  private fun cancelTouchPress() {
    downHitFlags = 0
    longPressRunnable?.let { removeCallbacks(it) }
    pressJob?.cancel()
    pressJob = null
    downHitNode = INVALID_NODE_HANDLE
    downRowIndex = -1
    downRunRef = -1
    longPressFired = false
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onTouchEvent(event: MotionEvent): Boolean {
    val env = actionEnv ?: return super.onTouchEvent(event)
    val list = entries
    if (list.isEmpty()) return super.onTouchEvent(event)
    val vp = viewportState?.getRawHandleOrZero() ?: 0L
    if (vp == 0L) return super.onTouchEvent(event)

    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        cancelTouchPress()
        downX = event.x
        downY = event.y
        val rowIdx = findRowAtY(list, event.y)
        downRowIndex = rowIdx
        if (rowIdx >= 0) {
          val entry = list[rowIdx]
          val localY = event.y - entry.topPx
          val s =
            ensureRowScene(vp, entry, width.coerceAtLeast(lastMeasuredWidthPx))
              ?: return super.onTouchEvent(event)
          var hitIdx = s.hitTest(event.x, localY)
          var runRef = -1
          while (hitIdx >= 0 && (s.hitFlags(hitIdx) and FlatScene.HIT_FLAG_RUN_ACTIONS) != 0) {
            runRef =
              FlatNodeActions.runRefAt(
                vp,
                s.hitHandle(hitIdx),
                event.x - s.hitLeft(hitIdx),
                localY - s.hitTop(hitIdx),
              )
            if (runRef != -1) break
            hitIdx = s.hitTest(event.x, localY, below = hitIdx)
          }
          if (hitIdx >= 0) {
            val handle = s.hitHandle(hitIdx)
            downHitNode = handle
            downRunRef = runRef
            if (runRef != -1) {
              postDelayed(obtainLongPress(), longPressTimeout)
              return true
            }
            pressJob = FlatNodeActions.pressStart(env, vp, handle)
            val flags = s.hitFlags(hitIdx)
            downHitFlags = flags
            val longPressable =
              (flags and HIT_FLAG_LONG_PRESS) != 0 || FlatNodeActions.hasLongClick(vp, handle)
            if (longPressable) {
              postDelayed(obtainLongPress(), longPressTimeout)
            }
            return true
          }
        }
      }
      MotionEvent.ACTION_MOVE -> {
        if (downHitNode == INVALID_NODE_HANDLE) return super.onTouchEvent(event)
        if (abs(event.x - downX) > touchSlop || abs(event.y - downY) > touchSlop) {
          cancelTouchPress()
        }
        return true
      }
      MotionEvent.ACTION_UP -> {
        val hit = downHitNode
        val runRef = downRunRef
        val click = hit != INVALID_NODE_HANDLE && !longPressFired
        longPressRunnable?.let { removeCallbacks(it) }
        downHitNode = INVALID_NODE_HANDLE
        downRowIndex = -1
        downRunRef = -1
        longPressFired = false
        if (click && abs(event.x - downX) <= touchSlop && abs(event.y - downY) <= touchSlop) {
          performClick()
          if (runRef != -1) {
            pressJob?.cancel()
            pressJob = null
            FlatNodeActions.runAction(env, vp, hit, runRef, RUN_TAP_TRIGGERS)
          } else if ((downHitFlags and FlatScene.HIT_FLAG_DOUBLE_TAP) != 0) {
            pressJob = null
            doubleTaps.onRelease(env, vp, hit) { FlatNodeActions.click(env, vp, hit) }
          } else {
            // The press job (route prefetch) keeps running into the click's navigation.
            pressJob = null
            FlatNodeActions.click(env, vp, hit)
          }
          return true
        }
        pressJob?.cancel()
        pressJob = null
      }
      MotionEvent.ACTION_CANCEL -> {
        val wasPressed = downHitNode != INVALID_NODE_HANDLE
        cancelTouchPress()
        return wasPressed || super.onTouchEvent(event)
      }
    }
    return super.onTouchEvent(event)
  }

  override fun performClick(): Boolean {
    return super.performClick()
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    scheduleVisibilitySync()
  }

  override fun onDetachedFromWindow() {
    cancelTouchPress()
    doubleTaps.cancel()
    // Leaving the window disposes the column's composables in the Compose renderer.
    unbindRowVisibility()
    super.onDetachedFromWindow()
  }

  private fun clearEntries() {
    for (i in 0 until entries.size) {
      entries[i].release()
    }
    removeCallbacks(visibilitySync)
    visibilitySyncPosted = false
    entries.clear()
    entriesByHandle.clear()
    syncVisibilityScrollListener()
    committedPlan = null
    lastDrawnWindowTopPx = Int.MAX_VALUE
    lastDrawnWindowBottomPx = Int.MIN_VALUE
  }

  fun release() {
    cancelTouchPress()
    doubleTaps.cancel()
    clearPreparedUpdates()
    clearEntries()
    _images?.cancel()
    loggedHandles?.clear()
    plan = null
    viewportState = null
    actionEnv = null
    layoutCache = null
    onPlanUpdated = null
    onFallbackRequired = null
    lastMeasuredWidthPx = -1
    lastTreeRevision = -1L
    structuralDirty = true
  }

  private companion object {
    const val MAX_ANCESTOR_WALK = 256
    const val MAX_BACKGROUND_PREBUILD_SCENES = 24
    const val HIT_FLAG_LONG_PRESS = 1 shl 3
  }
}
