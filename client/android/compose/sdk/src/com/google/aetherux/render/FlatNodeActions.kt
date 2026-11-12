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

// The press prefetch uses the same IO dispatch as RenderButtonNode.
@file:Suppress("GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.content.Context
import android.graphics.Rect
import android.os.Bundle
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityEvent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.customview.widget.ExploreByTouchHelper
import com.google.aetherux.adapter.NavigationListener
import kotlin.math.ceil
import kotlin.math.floor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

// Contract between the flat host view (FlatHostView) and the tap / accessibility pipeline.
// The actions run through the same non-composable functions as the Compose renderer
// (NodeTapActions.kt), so a tap on a flat item and a tap on the Compose item behave the same.

/**
 * What View-side code needs to run a node's tap pipeline outside composition (state store,
 * viewport, navigation, server-action dispatch, ...). Captured once per flat list from its
 * composition by [rememberFlatActionEnv] and handed to every flat item view.
 *
 * The fields mirror what RenderComposeNodeDecoratedBody and RenderButtonNode read from
 * [LeanRenderEnv] or the CompositionLocals. They are refreshed on every recomposition of the list.
 */
internal class FlatActionEnv
internal constructor(
  val viewportState: UiViewportState,
  var stateStore: StateStore,
  var layoutCache: LayoutCache?,
  var navigationListener: NavigationListener?,
  private var _coroutineScope: CoroutineScope? = null,
  var activeNamespace: String,
  var activePath: String,
  var androidContext: Context,
  var engine: AotEngine?,
  var onStateChanged: (() -> Unit)?,
  private var _prefetchCoordinator: PrefetchCoordinator? = null,
  /** `LocalInert` at the list: an inert ancestor disables taps on every item. */
  var parentInert: Boolean,
) {
  var coroutineScope: CoroutineScope
    get() = _coroutineScope ?: viewportState.uiScope.also { _coroutineScope = it }
    set(value) {
      _coroutineScope = value
    }

  var prefetchCoordinator: PrefetchCoordinator
    get() =
      _prefetchCoordinator
        ?: viewportState.runtimeScope.prefetchCoordinator.also { _prefetchCoordinator = it }
    set(value) {
      _prefetchCoordinator = value
    }
}

/**
 * Captures a [FlatActionEnv] from the calling composition. The arguments are the list's own render
 * parameters; the rest comes from the same CompositionLocals the Compose renderer reads.
 */
@Composable
internal fun rememberFlatActionEnv(
  viewportState: UiViewportState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
): FlatActionEnv {
  val coroutineScope = LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val activeNamespace = LocalActiveNamespace.current
  val activePath = LocalActivePath.current
  val androidContext = LocalContext.current
  val engine = LocalEngine.current
  val onStateChanged = LocalOnStateStoreChanged.current
  val prefetchCoordinator = LocalPrefetchCoordinator.current
  val parentInert = LocalInert.current
  val env =
    remember(viewportState) {
      FlatActionEnv(
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        navigationListener = navigationListener,
        _coroutineScope = coroutineScope,
        activeNamespace = activeNamespace,
        activePath = activePath,
        androidContext = androidContext,
        engine = engine,
        onStateChanged = onStateChanged,
        _prefetchCoordinator = prefetchCoordinator,
        parentInert = parentInert,
      )
    }
  env.stateStore = stateStore
  env.layoutCache = layoutCache
  env.navigationListener = navigationListener
  env.coroutineScope = coroutineScope
  env.activeNamespace = activeNamespace
  env.activePath = activePath
  env.androidContext = androidContext
  env.engine = engine
  env.onStateChanged = onStateChanged
  env.prefetchCoordinator = prefetchCoordinator
  env.parentInert = parentInert
  return env
}

/**
 * Runs node actions from View code with the same semantics as the Compose renderer.
 *
 * The gates are the ones RenderComposeNodeDecoratedBody (generic nodes) and RenderButtonNode
 * (BUTTON) evaluate at composition time; they are evaluated here at event time instead, which reads
 * the same tree state because a flat item's scene is rebuilt whenever its subtree changes.
 */
internal object FlatNodeActions {
  /** Runs the click pipeline of node [handle] in tree [vp]. Returns true if anything ran. */
  fun click(env: FlatActionEnv, vp: Long, handle: Long): Boolean {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return false
    val flags = node.renderFlags(vp)
    if (isInert(env, node, vp, flags)) return false
    if (node.nodeTypeVal(vp) == ClientNodeType.BUTTON) return clickButton(env, node, vp, flags)
    val gesture = tapGesture(env, node, vp, flags)
    // Compose only installs `onTap` when there is a tap action or a typed link.
    if (!gesture.hasTapAction && gesture.linkNav == null) return false
    performNodeTap(
      node = node,
      vp = vp,
      tapNodeId = node.id(vp),
      hasTapAction = gesture.hasTapAction,
      eagerTapAction = gesture.eagerTapAction,
      linkNav = gesture.linkNav,
      stateStore = env.stateStore,
      viewportState = env.viewportState,
      scope = env.coroutineScope,
      navigationListener = env.navigationListener,
      layoutCache = env.layoutCache,
      namespace = env.activeNamespace,
      context = env.androidContext,
      onStateChanged = env.onStateChanged,
      engine = env.engine,
      currentPath = env.activePath,
    )
    return true
  }

  /** Runs the long-click pipeline of node [handle]. Returns true if anything ran. */
  fun longClick(env: FlatActionEnv, vp: Long, handle: Long): Boolean {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return false
    val flags = node.renderFlags(vp)
    if (isInert(env, node, vp, flags)) return false
    if (!hasLongPressTrigger(node, vp, flags, env.viewportState)) return false
    return performNodeLongPress(
      node = node,
      vp = vp,
      tapNodeId = node.id(vp),
      stateStore = env.stateStore,
      viewportState = env.viewportState,
      scope = env.coroutineScope,
      navigationListener = env.navigationListener,
      layoutCache = env.layoutCache,
      namespace = env.activeNamespace,
      context = env.androidContext,
      onStateChanged = env.onStateChanged,
      engine = env.engine,
      currentPath = env.activePath,
    )
  }

  /** True when node [handle] has a long-click action (so the host posts a long-press timer). */
  fun hasLongClick(vp: Long, handle: Long): Boolean {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return false
    return hasLongPressTrigger(node, vp, node.renderFlags(vp), null)
  }

  /**
   * The `run_ref` of the styled run with actions of TEXT node [handle] under ([x], [y]) (relative
   * to the text's content box, in px), or -1. The flat scene shapes text through FastText's node
   * cache, so this hit-tests exactly what the host drew.
   */
  fun runRefAt(vp: Long, handle: Long, x: Float, y: Float): Int {
    if (vp == 0L || !UpbNode(handle).isValid) return -1
    return UpbTreeBridge.nativeFastTextHitTest(vp, handle, x, y)
  }

  /** Runs styled run [runRef]'s first action of [triggers]. Returns true if one ran. */
  fun runAction(
    env: FlatActionEnv,
    vp: Long,
    handle: Long,
    runRef: Int,
    triggers: Array<String>,
  ): Boolean {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return false
    if (isInert(env, node, vp, node.renderFlags(vp))) return false
    return dispatchRunAction(
      vp = vp,
      node = node,
      runRef = runRef,
      triggers = triggers,
      stateStore = env.stateStore,
      scope = env.coroutineScope,
      navigationListener = env.navigationListener,
      layoutCache = env.layoutCache,
      namespace = env.activeNamespace,
      context = env.androidContext,
      onStateChanged = env.onStateChanged,
      engine = env.engine,
      viewportState = env.viewportState,
      currentPath = env.activePath,
    )
  }

  /**
   * Runs node [handle]'s first action for lifecycle [trigger] (`onAppear` / `onDisappear`), as
   * NodeRenderer's `LaunchedEffect` / `DisposableEffect` run it. Returns true if one ran.
   */
  fun runTrigger(
    env: FlatActionEnv,
    vp: Long,
    handle: Long,
    trigger: String,
    actionKey: String,
  ): Boolean {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return false
    val action =
      node.findProtoAction(vp, trigger, viewportState = env.viewportState) ?: return false
    runNodeAction(env, vp, handle, action, actionKey, event = null, userInitiated = true)
    return true
  }

  /**
   * Runs [action] of node [handle] with [event] bound as `$event` (a visibility trigger fired by a
   * [VisibilityTracker]), as NodeRenderer's visibility modifier runs it.
   */
  fun runNodeAction(
    env: FlatActionEnv,
    vp: Long,
    handle: Long,
    action: ClientAction,
    actionKey: String,
    event: InteractionEvent?,
    userInitiated: Boolean = false,
  ) {
    if (vp == 0L || !UpbNode(handle).isValid) return
    handleProtoAction(
      action = action,
      stateStore = env.stateStore,
      viewportState = env.viewportState,
      scope = env.coroutineScope,
      navigationListener = env.navigationListener,
      layoutCache = env.layoutCache,
      namespace = env.activeNamespace,
      context = env.androidContext,
      onStateChanged = env.onStateChanged,
      engine = env.engine,
      currentPath = env.activePath,
      actionKey = actionKey,
      userInitiated = userInitiated,
      event = event,
    )
  }

  /**
   * The styled runs with actions of TEXT node [handle] as `(run_ref, text)` pairs, once per run,
   * for accessibility actions named by their text ([text] is the node's text). Empty when none.
   */
  fun runActionLabels(vp: Long, handle: Long, text: String): List<Pair<Int, String>> {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return emptyList()
    val out = ArrayList<Pair<Int, String>>()
    val spans = node.packedTextSpans(vp)
    if (spans != null) {
      val seen = HashSet<Int>()
      var o = 0
      while (o + PACKED_TEXT_SPAN_INTS <= spans.size) {
        val ref = spans[o + 7]
        if ((spans[o + 6] and PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS) != 0 && seen.add(ref)) {
          val start = spans[o].coerceIn(0, text.length)
          val end = spans[o + 1].coerceIn(start, text.length)
          out += ref to text.substring(start, end)
        }
        o += PACKED_TEXT_SPAN_INTS
      }
    }
    val indCount = node.truncationIndicatorStyledRunsCount(vp)
    if (indCount > 0) {
      val indText = node.truncationIndicatorText(vp)
      for (i in 0 until indCount) {
        if (node.truncationIndicatorStyledRunsActionsCount(vp, i) > 0) {
          val start =
            node.truncationIndicatorStyledRunsStartIndex(vp, i).coerceIn(0, indText.length)
          val len = node.truncationIndicatorStyledRunsLength(vp, i).coerceAtLeast(0)
          val end = (start + len).coerceIn(start, indText.length)
          out += (PACKED_TEXT_SPAN_RUN_REF_INDICATOR or i) to indText.substring(start, end)
        }
      }
    }
    return out
  }

  /**
   * The press-start side effects of node [handle] (route warm-up or asset resolution for its link,
   * as Compose's `onPress` and RenderButtonNode's pressed-state effect do). Call on `ACTION_DOWN`
   * over the node; cancel the returned job when the press is cancelled instead of released.
   */
  fun pressStart(env: FlatActionEnv, vp: Long, handle: Long): Job? {
    val node = UpbNode(handle)
    if (vp == 0L || !node.isValid) return null
    val flags = node.renderFlags(vp)
    if (isInert(env, node, vp, flags)) return null
    val gesture = tapGesture(env, node, vp, flags)
    val isButton = node.nodeTypeVal(vp) == ClientNodeType.BUTTON
    if (isButton) {
      // RenderButtonNode warms a hover-prefetch route when the button becomes pressed. That
      // launch is never cancelled, so it is not part of the returned job.
      val lean = PerfFlags.leanComposeNode
      val nav =
        if (!lean || (flags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L) node.linkNavigationVal(vp)
        else null
      if (nav != null && nav.prefetchesOnPress && env.prefetchCoordinator.claim(nav.url)) {
        val coordinator = env.prefetchCoordinator
        val stateStore = env.stateStore
        val layoutCache = env.layoutCache
        env.coroutineScope.launch(Dispatchers.IO) {
          coordinator.withSlot { RoutePrefetch.warm(nav.url, stateStore, layoutCache) }
        }
      }
    }
    val hasGesture =
      gesture.hasTapAction ||
        gesture.hasDoubleTapAction ||
        gesture.hasLongPressAction ||
        gesture.navTarget != null ||
        gesture.linkNav != null
    if (!hasGesture) return null
    return startNodePressPrefetch(
      linkNav = gesture.linkNav,
      navTarget = gesture.navTarget,
      scope = env.coroutineScope,
      prefetchCoordinator = env.prefetchCoordinator,
      stateStore = env.stateStore,
      layoutCache = env.layoutCache,
    )
  }

  /** RenderButtonNode's `onClick`; the M3 button is disabled (no click) when `disabled` is set. */
  private fun clickButton(env: FlatActionEnv, node: UpbNode, vp: Long, flags: Long): Boolean {
    if (node.disabledVal(vp)) return false
    val lean = PerfFlags.leanComposeNode
    val hasClickActions = !lean || (flags and RENDER_FLAG_HAS_ACTIONS) != 0L
    val nav =
      if (!lean || (flags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L) node.linkNavigationVal(vp)
      else null
    return performButtonClick(
      node = node,
      vp = vp,
      buttonTypeCode = node.buttonType(vp),
      eagerTargetFormId = if (lean) null else node.owningFormId(vp),
      hasClickActions = hasClickActions,
      nav = nav,
      stateStore = env.stateStore,
      viewportState = env.viewportState,
      scope = env.coroutineScope,
      navigationListener = env.navigationListener,
      layoutCache = env.layoutCache,
      namespace = env.activeNamespace,
      context = env.androidContext,
      onStateChanged = env.onStateChanged,
      engine = env.engine,
      currentPath = env.activePath,
    )
  }

  /** RenderComposeNodeDecoratedBody's `isInert`, which removes every pointer handler. */
  private fun isInert(env: FlatActionEnv, node: UpbNode, vp: Long, flags: Long): Boolean =
    env.parentInert || ((flags and RENDER_FLAG_HAS_GESTURES_OR_DRAG) != 0L && node.inertVal(vp))

  private fun hasLongPressTrigger(
    node: UpbNode,
    vp: Long,
    flags: Long,
    viewportState: UiViewportState?,
  ): Boolean {
    if ((flags and RENDER_FLAG_HAS_ACTIONS) == 0L) return false
    return (node.scanCanvasActionTriggers(vp, viewportState) and CANVAS_ACTION_ON_LONG_PRESS) != 0
  }

  /** The tap-gesture inputs RenderComposeNodeDecoratedBody computes for a node. */
  private class TapGesture(
    val hasTapAction: Boolean,
    val hasDoubleTapAction: Boolean,
    val hasLongPressAction: Boolean,
    val eagerTapAction: ClientAction?,
    val linkNav: TypedLinkNavigation?,
    val navTarget: String?,
  )

  private fun tapGesture(env: FlatActionEnv, node: UpbNode, vp: Long, flags: Long): TapGesture {
    val actionMask =
      if ((flags and RENDER_FLAG_HAS_ACTIONS) != 0L) {
        node.scanCanvasActionTriggers(vp, env.viewportState)
      } else {
        0
      }
    val rawLinkNav =
      if ((flags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L) node.linkNavigationVal(vp) else null
    val hasTapAction = (actionMask and CANVAS_ACTION_ON_TAP) != 0
    val eagerTapAction =
      if (hasTapAction && rawLinkNav == null && env.layoutCache != null) {
        node.findProtoAction(vp, "onTap", "onPress", "onClick")
      } else {
        null
      }
    val linkNav = if (node.nodeTypeVal(vp) != ClientNodeType.BUTTON) rawLinkNav else null
    return TapGesture(
      hasTapAction = hasTapAction,
      hasDoubleTapAction = (actionMask and CANVAS_ACTION_ON_DOUBLE_TAP) != 0,
      hasLongPressAction = (actionMask and CANVAS_ACTION_ON_LONG_PRESS) != 0,
      eagerTapAction = eagerTapAction,
      linkNav = linkNav,
      navTarget = rawLinkNav?.url ?: extractNavTargetFromAction(eagerTapAction),
    )
  }
}

/**
 * Exposes the [FlatScene.a11yNodes] of one flat item view as virtual views. Set [scene] and [vp] on
 * every bind; clicks route through [FlatNodeActions].
 *
 * The virtual view id of a node is its index in [FlatScene.a11yNodes], which is pre-order, so
 * [getVisibleVirtualViews] reports them in traversal order.
 */
internal class FlatA11yHelper(private val host: View, internal var env: FlatActionEnv) :
  ExploreByTouchHelper(host) {
  var scene: FlatScene? = null
  var vp: Long = 0L

  public override fun getVirtualViewAt(x: Float, y: Float): Int {
    val s = scene ?: return INVALID_ID
    // In pre-order a node's descendants and later siblings come after it, so the last node that
    // contains the point is the topmost one.
    for (i in s.a11yNodeCount - 1 downTo 0) {
      if (x >= s.a11yLeft(i) && x < s.a11yRight(i) && y >= s.a11yTop(i) && y < s.a11yBottom(i)) {
        return i
      }
    }
    return INVALID_ID
  }

  public override fun getVisibleVirtualViews(virtualViewIds: MutableList<Int>) {
    val s = scene ?: return
    for (i in 0 until s.a11yNodeCount) virtualViewIds.add(i)
  }

  override fun onPopulateNodeForVirtualView(virtualViewId: Int, node: AccessibilityNodeInfoCompat) {
    val s = scene
    if (s == null || virtualViewId !in 0 until s.a11yNodeCount) {
      // The scene changed under a stale id: report an empty, unlabeled node.
      node.setBoundsInParent(Rect())
      node.contentDescription = ""
      return
    }
    val i = virtualViewId
    val l = floor(s.a11yLeft(i)).toInt()
    val t = floor(s.a11yTop(i)).toInt()
    val r = maxOf(l + 1, ceil(s.a11yRight(i)).toInt())
    val b = maxOf(t + 1, ceil(s.a11yBottom(i)).toInt())
    @Suppress("DEPRECATION") node.setBoundsInParent(Rect(l, t, r, b))
    val role = s.a11yRole(i)
    val label = s.a11yLabel(i)
    node.className = classNameForRole(role)
    when (role) {
      FlatScene.A11Y_ROLE_LINK -> node.roleDescription = "link"
      FlatScene.A11Y_ROLE_TAB -> node.roleDescription = "tab"
    }
    when (role) {
      FlatScene.A11Y_ROLE_TEXT,
      FlatScene.A11Y_ROLE_HEADING,
      FlatScene.A11Y_ROLE_LINK,
      FlatScene.A11Y_ROLE_TAB,
      FlatScene.A11Y_ROLE_BUTTON -> node.text = label ?: ""
      else -> node.contentDescription = label ?: ""
    }
    // The a11y_label of a node that also shows text: read instead of the text, which stays.
    s.a11yDescription(i)?.let { node.contentDescription = it }
    if (role == FlatScene.A11Y_ROLE_HEADING || s.a11yHeadingLevel(i) > 0) node.isHeading = true
    val flags = s.a11yFlags(i)
    val enabled = (flags and FlatScene.A11Y_FLAG_DISABLED) == 0
    node.isEnabled = enabled
    if ((flags and FlatScene.A11Y_FLAG_SELECTED) != 0) node.isSelected = true
    if ((flags and FlatScene.A11Y_FLAG_CHECKED) != 0) {
      node.isCheckable = true
      node.isChecked = true
    }
    when {
      (flags and FlatScene.A11Y_FLAG_EXPANDED) != 0 -> node.stateDescription = "Expanded"
      (flags and FlatScene.A11Y_FLAG_COLLAPSED) != 0 -> node.stateDescription = "Collapsed"
    }
    when {
      (flags and FlatScene.A11Y_FLAG_LIVE_POLITE) != 0 ->
        node.liveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
      (flags and FlatScene.A11Y_FLAG_LIVE_ASSERTIVE) != 0 ->
        node.liveRegion = View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE
    }
    val tag = s.a11yTestTag(i)
    if (tag != null) node.viewIdResourceName = tag
    if (enabled && (flags and FlatScene.A11Y_FLAG_CLICKABLE) != 0) {
      node.isClickable = true
      node.addAction(AccessibilityNodeInfoCompat.AccessibilityActionCompat.ACTION_CLICK)
    }
    if (enabled && FlatNodeActions.hasLongClick(vp, s.a11yHandle(i))) {
      node.isLongClickable = true
      node.addAction(AccessibilityNodeInfoCompat.AccessibilityActionCompat.ACTION_LONG_CLICK)
    }
    val showsText =
      role == FlatScene.A11Y_ROLE_TEXT ||
        role == FlatScene.A11Y_ROLE_HEADING ||
        role == FlatScene.A11Y_ROLE_LINK ||
        role == FlatScene.A11Y_ROLE_TAB
    if (enabled && showsText && label != null) {
      // Each styled run with actions is a custom action named by its text (`label` is the shown
      // text of a TEXT node; an `a11y_label` goes to `description`).
      for ((ref, runText) in FlatNodeActions.runActionLabels(vp, s.a11yHandle(i), label)) {
        if (ref !in 0 until RUN_ACTION_ID_COUNT) continue
        node.addAction(
          AccessibilityNodeInfoCompat.AccessibilityActionCompat(RUN_ACTION_ID_BASE + ref, runText)
        )
      }
    }
  }

  override fun onPerformActionForVirtualView(
    virtualViewId: Int,
    action: Int,
    arguments: Bundle?,
  ): Boolean {
    val s = scene ?: return false
    if (virtualViewId !in 0 until s.a11yNodeCount) return false
    val handle = s.a11yHandle(virtualViewId)
    return when (action) {
      AccessibilityNodeInfoCompat.ACTION_CLICK -> {
        val ran = FlatNodeActions.click(env, vp, handle)
        if (ran) sendEventForVirtualView(virtualViewId, AccessibilityEvent.TYPE_VIEW_CLICKED)
        ran
      }
      AccessibilityNodeInfoCompat.ACTION_LONG_CLICK -> {
        val ran = FlatNodeActions.longClick(env, vp, handle)
        if (ran) {
          sendEventForVirtualView(virtualViewId, AccessibilityEvent.TYPE_VIEW_LONG_CLICKED)
        }
        ran
      }
      in RUN_ACTION_ID_BASE until RUN_ACTION_ID_BASE + RUN_ACTION_ID_COUNT ->
        FlatNodeActions.runAction(env, vp, handle, action - RUN_ACTION_ID_BASE, RUN_TAP_TRIGGERS)
      else -> false
    }
  }

  companion object {
    /**
     * Custom accessibility action ids of styled runs with actions: `RUN_ACTION_ID_BASE + run_ref`.
     * Outside the framework's standard action ids and bit masks.
     */
    const val RUN_ACTION_ID_BASE = 0x00AE0000
    const val RUN_ACTION_ID_COUNT = 0x10000

    /** The `className` TalkBack sees for an `A11Y_ROLE_*`, as Compose maps its roles. */
    fun classNameForRole(role: Int): String =
      when (role) {
        FlatScene.A11Y_ROLE_TEXT,
        FlatScene.A11Y_ROLE_HEADING,
        FlatScene.A11Y_ROLE_LINK,
        FlatScene.A11Y_ROLE_TAB -> "android.widget.TextView"
        FlatScene.A11Y_ROLE_BUTTON -> "android.widget.Button"
        FlatScene.A11Y_ROLE_IMAGE -> "android.widget.ImageView"
        FlatScene.A11Y_ROLE_PROGRESS -> "android.widget.ProgressBar"
        FlatScene.A11Y_ROLE_CHECKBOX -> "android.widget.CheckBox"
        FlatScene.A11Y_ROLE_SWITCH -> "android.widget.Switch"
        FlatScene.A11Y_ROLE_SLIDER -> "android.widget.SeekBar"
        FlatScene.A11Y_ROLE_RADIO -> "android.widget.RadioButton"
        FlatScene.A11Y_ROLE_COMBOBOX -> "android.widget.Spinner"
        else -> "android.view.View"
      }
  }
}

/**
 * Taps on `HIT_FLAG_DOUBLE_TAP` regions, as Compose's `detectTapGestures(onDoubleTap, onTap)`
 * recognizes them: a release waits the platform double-tap timeout before its single tap, and a
 * second release on the same node within it runs `onDoubleTap` instead. Runnables post on [view].
 */
internal class FlatDoubleTapRecognizer(private val view: View) {
  private var pending: Runnable? = null
  private var pendingHandle = 0L

  /** A release on node [handle]: runs `onDoubleTap`, or schedules [singleTap]. */
  fun onRelease(env: FlatActionEnv, vp: Long, handle: Long, singleTap: () -> Unit) {
    val p = pending
    if (p != null && pendingHandle == handle) {
      view.removeCallbacks(p)
      pending = null
      FlatNodeActions.runTrigger(
        env,
        vp,
        handle,
        "onDoubleTap",
        actionKey = "${UpbNode(handle).id(vp)}:onDoubleTap",
      )
      return
    }
    // A tap waiting on another node completes now (its timeout runs on its own in Compose).
    if (p != null) {
      view.removeCallbacks(p)
      pending = null
      p.run()
    }
    val r = Runnable {
      pending = null
      singleTap()
    }
    pending = r
    pendingHandle = handle
    view.postDelayed(r, ViewConfiguration.getDoubleTapTimeout().toLong())
  }

  /** Drops a waiting single tap (the host is unbound, recycled or detached). */
  fun cancel() {
    pending?.let { view.removeCallbacks(it) }
    pending = null
  }
}
