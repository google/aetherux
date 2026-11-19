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

package com.google.aetherux

import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.AndroidComposeTestRule
import androidx.compose.ui.test.onRoot
import com.google.aetherux.protocol.InvalidProtocolBufferException
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.LocalRecompositionProbe
import com.google.aetherux.render.LocalViewportHandle
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RENDER_FLAG_ANY_DECORATION_MASK
import com.google.aetherux.render.RENDER_FLAG_FLATTENABLE
import com.google.aetherux.render.RENDER_FLAG_HAS_A11Y_PROPS
import com.google.aetherux.render.RENDER_FLAG_HAS_ACTIONS
import com.google.aetherux.render.RENDER_FLAG_HAS_ANIMATION
import com.google.aetherux.render.RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX
import com.google.aetherux.render.RENDER_FLAG_HAS_BACKGROUND_COLOR
import com.google.aetherux.render.RENDER_FLAG_HAS_CLASS_SELECTORS
import com.google.aetherux.render.RENDER_FLAG_HAS_GESTURES_OR_DRAG
import com.google.aetherux.render.RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE
import com.google.aetherux.render.RENDER_FLAG_HAS_INTERNAL_LIFECYCLE
import com.google.aetherux.render.RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
import com.google.aetherux.render.RENDER_FLAG_HAS_LOGGING
import com.google.aetherux.render.RENDER_FLAG_HAS_OPACITY
import com.google.aetherux.render.RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT
import com.google.aetherux.render.RENDER_FLAG_HAS_REACTIVE_BINDINGS
import com.google.aetherux.render.RENDER_FLAG_HAS_SEMANTICS_EXTRAS
import com.google.aetherux.render.RENDER_FLAG_HAS_SIZE_CONSTRAINTS
import com.google.aetherux.render.RENDER_FLAG_HAS_TAP_OR_NAV
import com.google.aetherux.render.RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION
import com.google.aetherux.render.RENDER_FLAG_IS_OVERFLOW_HIDDEN
import com.google.aetherux.render.RENDER_FLAG_IS_VOID_ELEMENT
import com.google.aetherux.render.RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE
import com.google.aetherux.render.RENDER_FLAG_STYLE_BACKGROUND_GRADIENT
import com.google.aetherux.render.RENDER_FLAG_STYLE_BORDER
import com.google.aetherux.render.RENDER_FLAG_STYLE_BORDER_SIDES
import com.google.aetherux.render.RENDER_FLAG_STYLE_BOX_SHADOWS
import com.google.aetherux.render.RENDER_FLAG_STYLE_INSET
import com.google.aetherux.render.RENDER_FLAG_STYLE_MARGIN
import com.google.aetherux.render.RENDER_FLAG_STYLE_OUTLINE
import com.google.aetherux.render.RENDER_FLAG_STYLE_PADDING
import com.google.aetherux.render.RENDER_FLAG_STYLE_RADIUS
import com.google.aetherux.render.RENDER_FLAG_STYLE_TRANSFORM
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.UpbBridge
import com.google.aetherux.render.UpbNode
import com.google.aetherux.render.UpbTreeBridge
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.childCount
import com.google.aetherux.render.customTypeStr
import com.google.aetherux.render.forEachChild
import com.google.aetherux.render.nodeTypeVal
import com.google.aetherux.render.parent
import com.google.aetherux.render.renderFlags
import com.google.aetherux.render.resolves
import com.google.aetherux.render.upbRoot
import com.google.api.expr.v1alpha1.Expr
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.lang.reflect.Method
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger

/**
 * Cross-platform Client Render benchmark suite for the Android Compose SDK, shared by the
 * Robolectric runner (`ClientRenderBenchmarkTest`, HotSpot JVM -- JNI annotations such as
 * `@CriticalNative` have no effect there, so its absolute numbers are *not* device numbers) and the
 * emulator/device runner (`ClientRenderDeviceBenchmark`, ART).
 *
 * Every golden route is measured in two separate passes:
 *
 * 1. **Structural pass (untimed).** Mounts the route once with [LocalRecompositionProbe] installed
 *    to count applied node compositions, and records arena node count, a node-type histogram,
 *    pure-layout STACK counts, the number of Compose `LayoutNode`s and semantics nodes, and picks
 *    the state keys used by the update scenario (see [selectUpdateKeys]).
 * 2. **Timed pass.** `warmupIterations` discarded + `measuredIterations` recorded iterations with
 *    **no probe installed** (the probe adds a `SideEffect` + lambda per node). Each iteration uses
 *    a fresh `AetherHostState`/`StateStore` and records:
 *     - `parseUs`: `applySerializedLayout` (UPB arena parse, initial `StateStore` seed, CEL/binding
 *       evaluation and `render_tree` publication across JNI).
 *     - `composeUs`: from publishing the mount (`runOnUiThread { activeMount = spec }`) until
 *       `waitForIdle()` returns, i.e. composition + measure + layout of the new tree (plus whatever
 *       the frame loop draws before idle; `drawIncludedInCompose` in the JSON records whether a
 *       draw pass of the host was observed inside this window).
 *     - `drawUs`: an explicit software `View.draw(Canvas)` of the activity content after idle.
 *       Reported separately and **not** included in `totalUs`.
 *     - `totalUs = parseUs + composeUs`.
 *     - `updateUs` (routes with a bound state key only): from `setState` + `applyDataUpdate` on the
 *       UI thread until `waitForIdle()` returns (native re-evaluation, invalidation, recomposition
 *       and relayout of the changed nodes).
 *
 * An empty-mount baseline (a one-node STACK screen mounted exactly the same way) is measured first
 * and `composeMinusBaselineUs = composeUs.p50 - baseline.composeUs.p50`.
 *
 * [run] prints a table and returns the JSON document; each runner writes it as [JSON_FILE_NAME]
 * (schema shared with iOS; compare runs with `tools/bench_compare.py`).
 *
 * [runAb] is the A/B mode for one [PerfFlags] flag: the same suite, but every route's timed
 * iterations alternate the flag off/on in ABBA order (off, on, on, off, ...) inside one process, so
 * JIT state, thermal drift and machine noise hit both arms alike. It returns one JSON document per
 * arm in the same schema, for `bench_compare.py off.json on.json`.
 *
 * Routes mount into whatever window the runner's activity has; laziness (`lazyScrollByDefault`)
 * only pays off below the fold, so the runners pin a Pixel 8-sized window (the Robolectric runner's
 * `@Config(qualifiers = "w411dp-h914dp-420dpi")`, i.e. 1080x2400 px).
 */
class RenderBenchmarkHarness(
  private val composeTestRule: AndroidComposeTestRule<*, ComponentActivity>,
  /** Where the numbers come from, e.g. `robolectric-native-hotspot` or `emulator-art-x86_64`. */
  private val environment: String,
  /** Bytes of a golden route by its path relative to `aether_ux/`, or null if missing. */
  private val loadRoute: (String) -> ByteArray?,
  /** Free-form tag recorded in the JSON (CL, flag, experiment name). */
  private val note: String = "",
  private val warmupIterations: Int = WARMUP_ITERATIONS,
  private val measuredIterations: Int = MEASURED_ITERATIONS,
  /** Whether to select and time the data-update scenario (`updateUs`). */
  private val runUpdateScenario: Boolean = true,
) {

  private data class MountSpec(
    val runId: Int,
    val rootId: String,
    val viewportState: AetherHostState,
    val stateStore: StateStore,
    /** Installed only in the untimed structural pass. */
    val probe: ((UpbNode) -> Unit)? = null,
  )

  /** Nearest-lower-rank percentiles over a sample list, in microseconds. */
  private class Stats(values: List<Long>) {
    private val sorted = values.sorted()
    val p50: Long = percentile(sorted, 0.50)
    val p90: Long = percentile(sorted, 0.90)
    val mean: Double = if (sorted.isEmpty()) 0.0 else sorted.average()
  }

  private data class Structure(
    val arenaNodes: Int,
    val nodeTypes: Map<String, Int>,
    val pureLayoutStacks: Int,
    val pureLayoutStacksSoleChildOfBoxOrScroll: Int,
    val pureLayoutStacksWithId: Int,
    val stackRejections: Map<String, Int>,
    /** STACKs the renderer fuses into their parent (`RENDER_FLAG_FLATTENABLE`). */
    val flattenedStacks: Int,
    /** STACKs kept unflattened only by their own padding / margin / flex (WS1 follow-up data). */
    val flattenBlockedByChildBoxModel: Int,
    val composedNodes: Int,
    val layoutNodesRaw: Int,
    val semanticsNodes: Int,
    val updateKeys: Map<String, String>,
    val updateChangedNodes: Int,
    val updateRecomposedNodes: Int,
  )

  private data class RouteResult(
    val route: String,
    val payloadBytes: Int,
    val structure: Structure,
    val coldParse: Stats,
    val parse: Stats,
    val compose: Stats,
    val total: Stats,
    val draw: Stats?,
    val update: Stats?,
    val drawIncludedInCompose: Boolean,
  )

  private val activeMount = mutableStateOf<MountSpec?>(null)
  private val hostDrawPasses = AtomicInteger(0)
  private var runCounter = 0
  private var drawBitmap: Bitmap? = null
  /** Whether the host content is set; `setContent` may only be called once per rule. */
  private var hostReady = false

  /** The animator duration scale [disableAnimations] replaced, or null when it changed nothing. */
  private var savedAnimatorDurationScale: Float? = null

  // --------------------------------------------------------------------------------------------
  // Fixtures and helpers
  // --------------------------------------------------------------------------------------------

  /** A one-node screen used as the empty-mount baseline. */
  private fun emptyScreenBytes(): ByteArray =
    UIScreen.newBuilder()
      .setScreenId("bench_empty")
      .setRoot(UINode.newBuilder().setId("bench_empty_root").setType(NodeType.NODE_TYPE_STACK))
      .build()
      .toByteArray()

  @Composable
  private fun MountedRoute(spec: MountSpec) {
    CompositionLocalProvider(
      LocalViewportState provides spec.viewportState,
      LocalViewportHandle provides spec.viewportState.getRawHandleOrZero(),
    ) {
      val probe = spec.probe
      if (probe != null) {
        CompositionLocalProvider(LocalRecompositionProbe provides probe) { RouteBody(spec) }
      } else {
        RouteBody(spec)
      }
    }
  }

  @Composable
  private fun RouteBody(spec: MountSpec) {
    Theme {
      RenderComposeNode(
        nodeId = spec.rootId,
        viewportState = spec.viewportState,
        stateStore = spec.stateStore,
      )
    }
  }

  private fun mount(spec: MountSpec) {
    composeTestRule.runOnUiThread { activeMount.value = spec }
    composeTestRule.waitForIdle()
  }

  private fun unmount() {
    composeTestRule.runOnUiThread { activeMount.value = null }
    composeTestRule.waitForIdle()
  }

  private fun nextSpec(
    viewportState: AetherHostState,
    stateStore: StateStore,
    probe: ((UpbNode) -> Unit)? = null,
  ): MountSpec {
    val rootId = viewportState.getRootNodeId()
    assertWithMessage("Root ID").that(rootId).isNotNull()
    runCounter += 1
    return MountSpec(runCounter, rootId!!, viewportState, stateStore, probe)
  }

  /** Software-draws the activity content once and returns the elapsed microseconds. */
  private fun timeExplicitDrawUs(): Long {
    var elapsedUs = -1L
    composeTestRule.runOnUiThread {
      val content = composeTestRule.activity.findViewById<View>(android.R.id.content)
      val w = if (content.width > 0) content.width else 1080
      val h = if (content.height > 0) content.height else 1920
      val bitmap =
        drawBitmap?.takeIf { it.width == w && it.height == h }
          ?: Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { drawBitmap = it }
      val canvas = Canvas(bitmap)
      val startNs = System.nanoTime()
      content.draw(canvas)
      elapsedUs = (System.nanoTime() - startNs) / 1_000L
    }
    return elapsedUs
  }

  // --- Structural counting --------------------------------------------------------------------

  private class ArenaCounts {
    var nodes = 0
    val types = sortedMapOf<String, Int>()
    var pureLayoutStacks = 0
    var pureLayoutStacksSoleChild = 0
    /** Pure-layout STACKs that also carry an authored id (see [pureLayoutStackRejections]). */
    var pureLayoutStacksWithId = 0
    /** Why STACKs failed [pureLayoutStackRejections]; one STACK can contribute several reasons. */
    val stackRejections = sortedMapOf<String, Int>()
    var flattenedStacks = 0
    var flattenBlockedByChildBoxModel = 0
    val candidateKeys = linkedSetOf<String>()
  }

  private fun typeName(vp: Long, node: UpbNode): String {
    val type = node.nodeTypeVal(vp)
    return if (type == ClientNodeType.CUSTOM) {
      "CUSTOM:${node.customTypeStr(vp) ?: "?"}"
    } else {
      type.name
    }
  }

  /**
   * Reasons a STACK is *not* a pure-layout STACK; empty means it only lays out its children: no
   * decoration/modifier-producing flag (the mask already covers a11y, actions, gestures, lifecycle
   * and logging) and no reactive bindings, dependency scope, class selectors or local
   * scope/visibility.
   *
   * An authored id is deliberately *not* a rejection: the compiler currently gives every node an
   * id, and an id alone is not id-targeted reactivity (nothing here can tell whether a tree patch
   * or scroll target will name it). It does cost something at render time -- a node with an id
   * subscribes to its version state and checks the scroll registry -- so pure STACKs with an id are
   * counted separately in [ArenaCounts.pureLayoutStacksWithId].
   */
  private fun pureLayoutStackRejections(vp: Long, node: UpbNode): List<String> {
    val reasons = mutableListOf<String>()
    val flags = node.renderFlags(vp)
    for ((name, bit) in DECORATION_FLAG_NAMES) {
      if ((flags and bit) != 0L) reasons += "decoration:$name"
    }
    for ((name, bit) in REACTIVE_FLAG_NAMES) {
      if ((flags and bit) != 0L) reasons += "reactive:$name"
    }
    return reasons
  }

  private fun collectIdents(e: Expr, out: MutableSet<String>) {
    when (e.exprKindCase) {
      Expr.ExprKindCase.IDENT_EXPR -> out.add(e.identExpr.name)
      Expr.ExprKindCase.SELECT_EXPR -> collectIdents(e.selectExpr.operand, out)
      Expr.ExprKindCase.CALL_EXPR -> {
        if (e.callExpr.hasTarget()) collectIdents(e.callExpr.target, out)
        for (arg in e.callExpr.argsList) {
          collectIdents(arg, out)
        }
      }
      Expr.ExprKindCase.LIST_EXPR -> {
        for (elem in e.listExpr.elementsList) {
          collectIdents(elem, out)
        }
      }
      Expr.ExprKindCase.STRUCT_EXPR -> {
        for (entry in e.structExpr.entriesList) {
          collectIdents(entry.value, out)
        }
      }
      else -> {}
    }
  }

  private fun walkArena(vp: Long, node: UpbNode, counts: ArenaCounts) {
    if (!node.resolves(vp)) return
    counts.nodes += 1
    counts.types.merge(typeName(vp, node), 1, Int::plus)
    if (node.nodeTypeVal(vp) == ClientNodeType.STACK) {
      if ((node.renderFlags(vp) and RENDER_FLAG_FLATTENABLE) != 0L) {
        counts.flattenedStacks += 1
      } else if (UpbTreeBridge.nativeTreeFlattenBlockedByChildBoxModel(vp, node.handle)) {
        counts.flattenBlockedByChildBoxModel += 1
      }
      val rejections = pureLayoutStackRejections(vp, node)
      if (rejections.isEmpty()) {
        counts.pureLayoutStacks += 1
        if (node.id(vp).isNotEmpty()) counts.pureLayoutStacksWithId += 1
        val parent = node.parent(vp)
        if (parent.resolves(vp) && parent.childCount(vp) == 1) {
          val parentType = parent.nodeTypeVal(vp)
          if (parentType == ClientNodeType.BOX || parentType == ClientNodeType.SCROLL_VIEW) {
            counts.pureLayoutStacksSoleChild += 1
          }
        }
      } else {
        for (rejection in rejections) {
          counts.stackRejections.merge(rejection, 1, Int::plus)
        }
      }
    }
    if ((node.renderFlags(vp) and RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0L) {
      val bytes = UpbBridge.nativeNodeProtoBytes(vp, node.handle)
      if (bytes != null) {
        try {
          val proto = UINode.parseFrom(bytes)
          for (binding in proto.stateBindingsList) {
            collectIdents(binding.ast, counts.candidateKeys)
          }
          if (proto.hasClassExpr()) collectIdents(proto.classExpr, counts.candidateKeys)
        } catch (_: InvalidProtocolBufferException) {
          // Not a UINode payload; this node just contributes no candidate keys.
        }
      }
    }
    node.forEachChild(vp) { child -> walkArena(vp, child, counts) }
  }

  private fun allMethods(cls: Class<*>): List<Method> {
    val out = mutableListOf<Method>()
    var c: Class<*>? = cls
    while (c != null) {
      out += c.declaredMethods
      c = c.superclass
    }
    return out
  }

  private fun findComposeView(v: View): View? {
    if (v.javaClass.name == "androidx.compose.ui.platform.AndroidComposeView") return v
    if (v is ViewGroup) {
      for (i in 0 until v.childCount) findComposeView(v.getChildAt(i))?.let {
        return it
      }
    }
    return null
  }

  /**
   * Counts every `LayoutNode` in the host composition by reflecting on Compose's internal
   * `Owner.root` / `LayoutNode.children` (both `internal`, hence name-mangled). Returns -1 if the
   * Compose version no longer exposes them this way.
   */
  private fun countLayoutNodes(): Int {
    var result = -1
    composeTestRule.runOnUiThread {
      result =
        try {
          val view = findComposeView(composeTestRule.activity.window.decorView)
          val rootGetter = view?.let {
            allMethods(it.javaClass).firstOrNull { m ->
              m.parameterCount == 0 &&
                m.name.startsWith("getRoot") &&
                m.returnType.simpleName == "LayoutNode"
            }
          }
          val root = rootGetter?.let {
            it.isAccessible = true
            it.invoke(view)
          }
          val childrenGetter = root?.let {
            allMethods(it.javaClass).firstOrNull { m ->
              m.parameterCount == 0 &&
                (m.name == "getChildren" || m.name.startsWith("getChildren$")) &&
                List::class.java.isAssignableFrom(m.returnType)
            }
          }
          if (root == null || childrenGetter == null) {
            -1
          } else {
            childrenGetter.isAccessible = true
            fun walk(n: Any): Int {
              var c = 1
              for (child in childrenGetter.invoke(n) as List<*>) {
                if (child != null) c += walk(child)
              }
              return c
            }
            walk(root)
          }
        } catch (e: ReflectiveOperationException) {
          println("countLayoutNodes: reflection failed: $e")
          -1
        }
    }
    return result
  }

  /** Compose roots across all windows; a dialog or popup adds one. */
  private fun countComposeRoots(): Int =
    composeTestRule.onAllNodes(isRoot()).fetchSemanticsNodes(atLeastOneRootRequired = false).size

  private fun countSemanticsNodes(): Int {
    fun walk(n: SemanticsNode): Int = 1 + n.children.sumOf { walk(it) }
    return walk(composeTestRule.onRoot(useUnmergedTree = true).fetchSemanticsNode())
  }

  /** A different value of the same shape as [current], or null if we should not touch the key. */
  private fun bumpedValue(current: String?): String? {
    val t = current?.trim() ?: return null
    t.toLongOrNull()?.let {
      return (it + 1).toString()
    }
    t.toDoubleOrNull()?.let {
      return (it + 1.5).toString()
    }
    if (t == "true") return "false"
    if (t == "false") return "true"
    if (t.startsWith("{") || t.startsWith("[")) return null
    if (t.length >= 2 && t.startsWith("\"") && t.endsWith("\"")) return t.dropLast(1) + "_bench\""
    return t + "_bench"
  }

  /**
   * Picks up to [MAX_UPDATE_KEYS] seeded state keys that are read by some node's bindings and whose
   * change the native core reports as changing at least one node, together with the new value. Keys
   * that are not seeded (typically `EACH` item locals) or hold JSON objects/arrays are skipped, and
   * so are *structural* updates -- ones that change the number of `LayoutNode`s or of Compose roots
   * (opening a dialog, toggling visibility, switching a route) -- so the scenario stays "update a
   * few nodes in place" rather than "mount a subtree".
   */
  private fun selectUpdateKeys(bytes: ByteArray, candidates: Set<String>): Map<String, String> {
    if (candidates.isEmpty()) return emptyMap()
    val chosen = linkedMapOf<String, String>()
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applySerializedLayout(bytes, viewportState, stateStore)
      mount(nextSpec(viewportState, stateStore))
      // Prefer keys seeded with non-empty values first so routes like 09_todomvc probe scalar
      // filter/count keys before empty-string TextField drafts (which trigger Material 3's 150ms
      // UnfocusedEmpty <-> UnfocusedNotEmpty label transition animation during waitForIdle).
      val (nonEmptyCandidates, emptyCandidates) =
        candidates.partition { !stateStore.getState(it).isNullOrBlank() }
      val orderedCandidates = (nonEmptyCandidates + emptyCandidates).take(MAX_UPDATE_KEY_PROBES)
      for (key in orderedCandidates) {
        val newValue = bumpedValue(stateStore.getState(key)) ?: continue
        val layoutNodesBefore = countLayoutNodes()
        val rootsBefore = countComposeRoots()
        var changed = 0
        composeTestRule.runOnUiThread {
          changed = viewportState.applyDataUpdate(mapOf(key to newValue)).size
        }
        composeTestRule.waitForIdle()
        val structural =
          countLayoutNodes() != layoutNodesBefore || countComposeRoots() != rootsBefore
        if (changed > 0 && !structural) {
          // Keys are probed one at a time, so `newValue` was derived from the seeded value and a
          // fresh store in the timed pass sees the same change.
          chosen[key] = newValue
          if (chosen.size >= MAX_UPDATE_KEYS) break
        }
      }
      unmount()
    } finally {
      viewportState.close()
      stateStore.close()
    }
    return chosen
  }

  /** Applies [updates] as the timed update scenario does; returns the changed-node count. */
  private fun applyUpdate(
    viewportState: AetherHostState,
    @Suppress("UNUSED_PARAMETER") stateStore: StateStore,
    updates: Map<String, String>,
  ): Int {
    var changed = 0
    composeTestRule.runOnUiThread {
      // `applyDataUpdate` writes `updates` into the bound StateStore natively and reconciles
      // affected bindings in a single JNI pass.
      changed = viewportState.applyDataUpdate(updates).size
    }
    composeTestRule.waitForIdle()
    return changed
  }

  /**
   * Untimed structural pass of one route. [presetUpdateKeys] skips key selection and uses the given
   * keys (the A/B mode selects them once so both arms time the same update).
   */
  private fun measureStructure(
    bytes: ByteArray,
    selectUpdates: Boolean = true,
    presetUpdateKeys: Map<String, String>? = null,
  ): Structure {
    val counts = ArenaCounts()
    val composed = AtomicInteger(0)
    val probe: (UpbNode) -> Unit = { composed.incrementAndGet() }

    val layoutNodesRaw: Int
    val semanticsNodes: Int
    val composedNodes: Int
    run {
      val stateStore = StateStore()
      val viewportState = AetherHostState()
      try {
        applySerializedLayout(bytes, viewportState, stateStore)
        val vp = viewportState.getRawHandleOrZero()
        walkArena(vp, upbRoot(vp), counts)
        mount(nextSpec(viewportState, stateStore, probe))
        composedNodes = composed.get()
        layoutNodesRaw = countLayoutNodes()
        semanticsNodes = countSemanticsNodes()
        unmount()
      } finally {
        viewportState.close()
        stateStore.close()
      }
    }

    val updateKeys =
      when {
        presetUpdateKeys != null -> presetUpdateKeys
        !selectUpdates || !runUpdateScenario -> emptyMap()
        else -> selectUpdateKeys(bytes, counts.candidateKeys)
      }
    var updateChanged = 0
    var updateRecomposed = 0
    if (updateKeys.isNotEmpty()) {
      val stateStore = StateStore()
      val viewportState = AetherHostState()
      try {
        applySerializedLayout(bytes, viewportState, stateStore)
        mount(nextSpec(viewportState, stateStore, probe))
        composed.set(0)
        updateChanged = applyUpdate(viewportState, stateStore, updateKeys)
        updateRecomposed = composed.get()
        unmount()
      } finally {
        viewportState.close()
        stateStore.close()
      }
    }

    return Structure(
      arenaNodes = counts.nodes,
      nodeTypes = counts.types,
      pureLayoutStacks = counts.pureLayoutStacks,
      pureLayoutStacksSoleChildOfBoxOrScroll = counts.pureLayoutStacksSoleChild,
      pureLayoutStacksWithId = counts.pureLayoutStacksWithId,
      stackRejections = counts.stackRejections,
      flattenedStacks = counts.flattenedStacks,
      flattenBlockedByChildBoxModel = counts.flattenBlockedByChildBoxModel,
      composedNodes = composedNodes,
      layoutNodesRaw = layoutNodesRaw,
      semanticsNodes = semanticsNodes,
      updateKeys = updateKeys,
      updateChangedNodes = updateChanged,
      updateRecomposedNodes = updateRecomposed,
    )
  }

  // --- Timed pass -----------------------------------------------------------------------------

  /** Timed samples of one route (one arm, in A/B mode), in microseconds. */
  private class Samples {
    val coldParseUs = mutableListOf<Long>()
    val parseUs = mutableListOf<Long>()
    val composeUs = mutableListOf<Long>()
    val totalUs = mutableListOf<Long>()
    val drawUs = mutableListOf<Long>()
    val updateUs = mutableListOf<Long>()
    var drawSeenInCompose = false
    /** Iterations run so far, warmup included. */
    var iterations = 0

    fun toResult(routeName: String, bytes: ByteArray, structure: Structure) =
      RouteResult(
        route = routeName,
        payloadBytes = bytes.size,
        structure = structure,
        coldParse = Stats(coldParseUs),
        parse = Stats(parseUs),
        compose = Stats(composeUs),
        total = Stats(totalUs),
        draw = if (drawUs.isEmpty()) null else Stats(drawUs),
        update = if (updateUs.isEmpty()) null else Stats(updateUs),
        drawIncludedInCompose = drawSeenInCompose,
      )
  }

  /**
   * Runs one timed iteration of a route (fresh viewport and store, mount, explicit draw, optional
   * update, unmount) and, unless it is still within [warmup] iterations of [into], records it.
   */
  private fun timeIteration(
    routeName: String,
    bytes: ByteArray,
    structure: Structure,
    warmup: Int,
    into: Samples,
  ) {
    val record = into.iterations >= warmup
    into.iterations += 1
    // Measure cold parse (empty template archetype cache) into a scratch store/viewport first,
    // which also populates the template archetype cache for the warm parse below.
    PerfFlags.clearTemplateArchetypeCache()
    val coldStore = StateStore()
    val coldViewport = AetherHostState()
    val coldParseStartNs: Long
    val coldParseEndNs: Long
    try {
      coldParseStartNs = System.nanoTime()
      applySerializedLayout(bytes, coldViewport, coldStore)
      coldParseEndNs = System.nanoTime()
    } finally {
      coldViewport.close()
      coldStore.close()
    }

    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      val parseStartNs = System.nanoTime()
      applySerializedLayout(bytes, viewportState, stateStore)
      val parseEndNs = System.nanoTime()

      val vp = viewportState.getRawHandleOrZero()
      assertWithMessage("Root resolves for $routeName").that(upbRoot(vp).resolves(vp)).isTrue()
      val spec = nextSpec(viewportState, stateStore)

      val drawPassesBefore = hostDrawPasses.get()
      val composeStartNs = System.nanoTime()
      composeTestRule.runOnUiThread { activeMount.value = spec }
      composeTestRule.waitForIdle()
      val composeEndNs = System.nanoTime()
      val drewInCompose = hostDrawPasses.get() != drawPassesBefore

      val explicitDrawUs = timeExplicitDrawUs()

      var iterUpdateUs = -1L
      if (structure.updateKeys.isNotEmpty()) {
        val updateStartNs = System.nanoTime()
        applyUpdate(viewportState, stateStore, structure.updateKeys)
        iterUpdateUs = (System.nanoTime() - updateStartNs) / 1_000L
      }

      if (record) {
        val cp = (coldParseEndNs - coldParseStartNs) / 1_000L
        val p = (parseEndNs - parseStartNs) / 1_000L
        val c = (composeEndNs - composeStartNs) / 1_000L
        into.coldParseUs += cp
        into.parseUs += p
        into.composeUs += c
        into.totalUs += p + c
        if (explicitDrawUs >= 0) into.drawUs += explicitDrawUs
        if (iterUpdateUs >= 0) into.updateUs += iterUpdateUs
        into.drawSeenInCompose = into.drawSeenInCompose || drewInCompose
      }

      // Unmount before closing native handles so Compose disposes cleanly.
      unmount()
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  private fun measureRoute(
    routeName: String,
    bytes: ByteArray,
    structure: Structure,
    warmup: Int,
    measured: Int,
  ): RouteResult {
    val samples = Samples()
    repeat(warmup + measured) { timeIteration(routeName, bytes, structure, warmup, samples) }
    return samples.toResult(routeName, bytes, structure)
  }

  /**
   * Times one route for both arms of [flag]: iterations alternate off/on in ABBA order until each
   * arm has run `warmupIterations + measuredIterations` iterations (the first `warmupIterations` of
   * each arm are discarded). Returns (off, on).
   */
  private fun measureRouteAb(
    flag: String,
    routeName: String,
    bytes: ByteArray,
    structureOff: Structure,
    structureOn: Structure,
  ): Pair<RouteResult, RouteResult> {
    val perArm = warmupIterations + measuredIterations
    val off = Samples()
    val on = Samples()
    var step = 0
    while (off.iterations < perArm || on.iterations < perArm) {
      var arm = ABBA_PATTERN[step % ABBA_PATTERN.size]
      step += 1
      if (arm && on.iterations >= perArm) arm = false
      if (!arm && off.iterations >= perArm) arm = true
      PerfFlags.set(flag, arm)
      if (arm) {
        timeIteration(routeName, bytes, structureOn, warmupIterations, on)
      } else {
        timeIteration(routeName, bytes, structureOff, warmupIterations, off)
      }
    }
    return off.toResult(routeName, bytes, structureOff) to
      on.toResult(routeName, bytes, structureOn)
  }

  /** Runs [block] with [flag] set to [value]; the caller restores the flag after the run. */
  private fun <T> withFlag(flag: String, value: Boolean, block: () -> T): T {
    PerfFlags.set(flag, value)
    return block()
  }

  // --------------------------------------------------------------------------------------------
  // Entry point
  // --------------------------------------------------------------------------------------------

  /** Runs the whole suite on the rule's activity; prints a table and returns the JSON document. */
  fun run(): String =
    try {
      disableAnimations()
      runSuite()
    } finally {
      restoreAnimations()
    }

  private fun runSuite(): String {
    checkDecorationFlagTable()
    setUpHostAndPrewarm()

    // Empty-mount baseline: same host, same providers, one-node screen.
    val emptyBytes = emptyScreenBytes()
    val emptyStructure = measureStructure(emptyBytes, selectUpdates = false)
    val baseline =
      measureRoute("_empty_mount", emptyBytes, emptyStructure, warmupIterations, measuredIterations)

    val results = mutableListOf<RouteResult>()
    for (relativePath in GOLDEN_ROUTES) {
      val (routeName, bytes) = loadGoldenRoute(relativePath)
      val structure = measureStructure(bytes)
      checkStructure(routeName, structure)
      results += measureRoute(routeName, bytes, structure, warmupIterations, measuredIterations)
    }
    assertThat(results).hasSize(GOLDEN_ROUTES.size)

    println(renderTable(baseline, results, note))
    return renderJson(baseline, results, note)
  }

  /**
   * A/B mode for one [PerfFlags] flag (see the class KDoc): structural passes run once per arm
   * (update keys are selected with the flag off and reused for the on arm, so both time the same
   * update), timed iterations interleave the arms in ABBA order. Prints both tables and returns the
   * (off, on) JSON documents; their `note` ends in `ab:<flag>=off` / `ab:<flag>=on`. The flag's
   * original value is restored afterwards, also on failure.
   */
  fun runAb(flag: String): Pair<String, String> {
    val original = PerfFlags.get(flag)
    requireNotNull(original) { "Unknown PerfFlags flag '$flag'; known: ${PerfFlags.names}" }
    try {
      disableAnimations()
      checkDecorationFlagTable()
      // Prewarm both code paths.
      withFlag(flag, true) { setUpHostAndPrewarm() }
      withFlag(flag, false) { prewarm() }

      val emptyBytes = emptyScreenBytes()
      val emptyOff = withFlag(flag, false) { measureStructure(emptyBytes, selectUpdates = false) }
      val emptyOn = withFlag(flag, true) { measureStructure(emptyBytes, selectUpdates = false) }
      val (baselineOff, baselineOn) =
        measureRouteAb(flag, "_empty_mount", emptyBytes, emptyOff, emptyOn)

      val resultsOff = mutableListOf<RouteResult>()
      val resultsOn = mutableListOf<RouteResult>()
      for (relativePath in GOLDEN_ROUTES) {
        val (routeName, bytes) = loadGoldenRoute(relativePath)
        val structureOff = withFlag(flag, false) { measureStructure(bytes) }
        val structureOn =
          withFlag(flag, true) {
            measureStructure(bytes, presetUpdateKeys = structureOff.updateKeys)
          }
        checkStructure(routeName, structureOff)
        checkStructure(routeName, structureOn)
        val (off, on) = measureRouteAb(flag, routeName, bytes, structureOff, structureOn)
        resultsOff += off
        resultsOn += on
      }

      val noteOff = abNote(flag, false)
      val noteOn = abNote(flag, true)
      println(renderTable(baselineOff, resultsOff, noteOff))
      println(renderTable(baselineOn, resultsOn, noteOn))
      println(renderAbSummary(flag, resultsOff, resultsOn))
      return renderJson(baselineOff, resultsOff, noteOff) to
        renderJson(baselineOn, resultsOn, noteOn)
    } finally {
      PerfFlags.set(flag, original)
      restoreAnimations()
    }
  }

  private fun abNote(flag: String, value: Boolean): String {
    val arm = "ab:$flag=${if (value) "on" else "off"}"
    return if (note.isEmpty()) arm else "$note $arm"
  }

  /**
   * Off -> on p50s per route and an informational GATE line: suite compose and update p50 medians
   * within 1.10x, no route's compose or update p50 above 1.25x. Robolectric numbers; devices
   * confirm.
   */
  private fun renderAbSummary(flag: String, off: List<RouteResult>, on: List<RouteResult>): String =
    buildString {
      fun ratio(a: Long, b: Long): Double = b.toDouble() / a.coerceAtLeast(1L).toDouble()
      appendLine()
      appendLine("=== ANDROID A/B $flag (off -> on, us p50) ===")
      appendLine(
        String.format(
          Locale.US,
          "%-28s %15s %15s %15s %15s %15s",
          "Route",
          "ColdParse",
          "WarmParse",
          "Compose",
          "Total",
          "Update",
        )
      )
      var worst = "" to 0.0
      for (i in off.indices) {
        val (a, b) = off[i] to on[i]
        val update =
          if (a.update != null && b.update != null) "${a.update.p50}->${b.update.p50}" else "-"
        val ratios =
          listOfNotNull(
            ratio(a.compose.p50, b.compose.p50),
            if (a.update != null && b.update != null) ratio(a.update.p50, b.update.p50) else null,
          )
        ratios.maxOrNull()?.let { if (it > worst.second) worst = a.route to it }
        appendLine(
          String.format(
            Locale.US,
            "%-28s %15s %15s %15s %15s %15s",
            a.route,
            "${a.coldParse.p50}->${b.coldParse.p50}",
            "${a.parse.p50}->${b.parse.p50}",
            "${a.compose.p50}->${b.compose.p50}",
            "${a.total.p50}->${b.total.p50}",
            update,
          )
        )
      }
      val coldParseOff = median(off.map { it.coldParse.p50 })
      val coldParseOn = median(on.map { it.coldParse.p50 })
      val warmParseOff = median(off.map { it.parse.p50 })
      val warmParseOn = median(on.map { it.parse.p50 })
      val composeOff = median(off.map { it.compose.p50 })
      val composeOn = median(on.map { it.compose.p50 })
      val totalOff = median(off.map { it.total.p50 })
      val totalOn = median(on.map { it.total.p50 })
      val updatesOff = off.mapNotNull { it.update?.p50 }
      val updatesOn = on.mapNotNull { it.update?.p50 }
      val updateOff = if (updatesOff.isEmpty()) 0L else median(updatesOff)
      val updateOn = if (updatesOn.isEmpty()) 0L else median(updatesOn)
      val coldParseRatio = ratio(coldParseOff, coldParseOn)
      val warmParseRatio = ratio(warmParseOff, warmParseOn)
      val composeRatio = ratio(composeOff, composeOn)
      val totalRatio = ratio(totalOff, totalOn)
      val updateRatio = ratio(updateOff, updateOn)
      val pass = composeRatio <= 1.10 && updateRatio <= 1.10 && worst.second <= 1.25
      appendLine(
        String.format(
          Locale.US,
          "SUITE MEDIANS: coldParse %d->%d (%.2fx), warmParse %d->%d (%.2fx), compose %d->%d (%.2fx), total %d->%d (%.2fx), update %d->%d (%.2fx)",
          coldParseOff,
          coldParseOn,
          coldParseRatio,
          warmParseOff,
          warmParseOn,
          warmParseRatio,
          composeOff,
          composeOn,
          composeRatio,
          totalOff,
          totalOn,
          totalRatio,
          updateOff,
          updateOn,
          updateRatio,
        )
      )
      appendLine(
        String.format(
          Locale.US,
          "GATE %s (informational): suite compose %d->%d %.2fx, update %d->%d %.2fx (<= 1.10x);" +
            " worst route %s %.2fx (<= 1.25x); confirm on devices",
          if (pass) "PASS" else "FAIL",
          composeOff,
          composeOn,
          composeRatio,
          updateOff,
          updateOn,
          updateRatio,
          worst.first,
          worst.second,
        )
      )
    }

  /** Keeps the diagnostic flag table in sync with the SDK's decoration mask. */
  private fun checkDecorationFlagTable() {
    assertThat(DECORATION_FLAG_NAMES.fold(0L) { acc, (_, bit) -> acc or bit })
      .isEqualTo(RENDER_FLAG_ANY_DECORATION_MASK)
  }

  /** Loads a golden route; returns its display name (file name without `.pb`) and bytes. */
  private fun loadGoldenRoute(relativePath: String): Pair<String, ByteArray> {
    val bytes = loadRoute(relativePath)
    assertWithMessage("Fixture $relativePath").that(bytes).isNotNull()
    return relativePath.substringAfterLast('/').removeSuffix(".pb") to bytes!!
  }

  private fun checkStructure(routeName: String, structure: Structure) {
    assertWithMessage("Arena nodes for $routeName").that(structure.arenaNodes).isGreaterThan(0)
    assertWithMessage("Composed nodes for $routeName")
      .that(structure.composedNodes)
      .isGreaterThan(0)
  }

  /**
   * Mounts the host Compose container once so per-route timings measure Client Render (layout
   * parse + Compose tree build/measure/layout) rather than Activity creation, then runs [prewarm].
   * The host's `drawWithContent` only counts draw passes, so we can tell whether `waitForIdle()`
   * draws.
   */
  private fun setUpHostAndPrewarm() {
    if (!hostReady) {
      hostReady = true
      setUpHost()
    }
    prewarm()
  }

  private fun setUpHost() {
    composeTestRule.setContent {
      Box(
        modifier =
          Modifier.drawWithContent {
            hostDrawPasses.incrementAndGet()
            drawContent()
          },
        propagateMinConstraints = true,
      ) {
        val spec = activeMount.value
        if (spec != null) {
          key(spec.runId) { MountedRoute(spec) }
        }
      }
    }
    composeTestRule.waitForIdle()
  }

  /**
   * System "remove animations" (the renderer's reduced-motion signal,
   * `rememberSystemReducedMotion`): an animated canvas or SVG (07_vector_canvas) draws once, still,
   * instead of requesting a frame forever, which would keep Compose from ever going idle. The
   * harness measures mounts and updates, not animation frames.
   *
   * `ANIMATOR_DURATION_SCALE` is a secure global setting. Robolectric lets the test write it; on a
   * device or emulator the write needs `WRITE_SECURE_SETTINGS`, which an instrumentation process
   * normally lacks, so a [SecurityException] is ignored there: turn animations off on the device
   * first (`adb shell settings put global animator_duration_scale 0`), or a route with an animated
   * canvas never idles. [restoreAnimations] puts back the previous value after the run, so a
   * writable emulator is left as it was.
   */
  private fun disableAnimations() {
    val resolver = composeTestRule.activity.contentResolver
    val key = android.provider.Settings.Global.ANIMATOR_DURATION_SCALE
    val previous = android.provider.Settings.Global.getFloat(resolver, key, 1f)
    if (previous == 0f) return
    try {
      if (android.provider.Settings.Global.putFloat(resolver, key, 0f)) {
        savedAnimatorDurationScale = previous
      }
    } catch (_: SecurityException) {
      // Not writable here; see the KDoc.
    }
  }

  /** Undoes [disableAnimations]; a no-op when it changed nothing. */
  private fun restoreAnimations() {
    val previous = savedAnimatorDurationScale ?: return
    savedAnimatorDurationScale = null
    try {
      android.provider.Settings.Global.putFloat(
        composeTestRule.activity.contentResolver,
        android.provider.Settings.Global.ANIMATOR_DURATION_SCALE,
        previous,
      )
    } catch (_: SecurityException) {
      // Unreachable: the same process wrote it in disableAnimations.
    }
  }

  /**
   * JVM / JIT warmup over routes covering containers, text, interactive controls and gallery
   * primitives, so the first measured routes are not skewed by cold classloading.
   */
  private fun prewarm() {
    for (warmPath in PRE_WARM_ROUTES) {
      val warmBytes = loadRoute(warmPath) ?: continue
      repeat(PRE_LOOP_WARMUP_ITERATIONS) {
        val stateStore = StateStore()
        val viewportState = AetherHostState()
        try {
          applySerializedLayout(warmBytes, viewportState, stateStore)
          mount(nextSpec(viewportState, stateStore))
          timeExplicitDrawUs()
          unmount()
        } finally {
          viewportState.close()
          stateStore.close()
        }
      }
    }
  }

  // --------------------------------------------------------------------------------------------
  // Reporting
  // --------------------------------------------------------------------------------------------

  private fun layoutNodesAttributable(r: RouteResult, baseline: RouteResult): Int =
    if (r.structure.layoutNodesRaw < 0 || baseline.structure.layoutNodesRaw < 0) {
      -1
    } else {
      r.structure.layoutNodesRaw - baseline.structure.layoutNodesRaw
    }

  private fun renderTable(
    baseline: RouteResult,
    results: List<RouteResult>,
    runNote: String,
  ): String = buildString {
    appendLine()
    appendLine("=== ANDROID CLIENT RENDER BENCHMARK ($environment) ===")
    if (runNote.isNotEmpty()) appendLine("note: $runNote")
    appendLine(
      "iterations: $warmupIterations warmup + $measuredIterations timed; all times us (p50)"
    )
    appendLine(
      String.format(
        Locale.US,
        "%-28s %6s %6s %6s %5s %8s %8s %8s %8s %8s %8s",
        "Route",
        "Nodes",
        "LNodes",
        "PStack",
        "PSole",
        "Parse",
        "Compose",
        "C-Base",
        "Total",
        "Draw",
        "Update",
      )
    )
    appendLine("-".repeat(112))
    for (r in listOf(baseline) + results) {
      val layoutNodes =
        if (r === baseline) r.structure.layoutNodesRaw else layoutNodesAttributable(r, baseline)
      appendLine(
        String.format(
          Locale.US,
          "%-28s %6d %6d %6d %5d %8d %8d %8d %8d %8s %8s",
          r.route,
          r.structure.arenaNodes,
          layoutNodes,
          r.structure.pureLayoutStacks,
          r.structure.pureLayoutStacksSoleChildOfBoxOrScroll,
          r.parse.p50,
          r.compose.p50,
          r.compose.p50 - baseline.compose.p50,
          r.total.p50,
          r.draw?.p50?.toString() ?: "-",
          r.update?.p50?.toString() ?: "-",
        )
      )
    }
    appendLine("-".repeat(112))
    val totals = results.map { it.total.p50 }
    appendLine(
      String.format(
        Locale.US,
        "suite total p50: median=%d mean=%.0f sum=%d | compose-baseline sum=%d | " +
          "update routes=%d",
        median(totals),
        totals.average(),
        totals.sum(),
        results.sumOf { it.compose.p50 - baseline.compose.p50 },
        results.count { it.update != null },
      )
    )
    val nodes = results.sumOf { it.structure.arenaNodes }
    val blocked = results.sumOf { it.structure.flattenBlockedByChildBoxModel }
    appendLine(
      String.format(
        Locale.US,
        "stack flattening: flattened=%d | blocked only by child padding/margin/flex=%d " +
          "(%.1f%% of %d nodes)",
        results.sumOf { it.structure.flattenedStacks },
        blocked,
        if (nodes == 0) 0.0 else 100.0 * blocked / nodes,
        nodes,
      )
    )
    appendLine("=====================================================================")
  }

  private fun jsonString(s: String): String = buildString {
    append('"')
    for (ch in s) {
      when {
        ch == '"' -> append("\\\"")
        ch == '\\' -> append("\\\\")
        ch < ' ' -> append(String.format(Locale.US, "\\u%04x", ch.code))
        else -> append(ch)
      }
    }
    append('"')
  }

  private fun statsJson(s: Stats?): String =
    if (s == null) "null" else "{\"p50\":${s.p50},\"p90\":${s.p90},\"mean\":${fmt(s.mean)}}"

  private fun aggregateJson(values: List<Long>): String =
    if (values.isEmpty()) {
      "null"
    } else {
      "{\"median\":${median(values)},\"mean\":${fmt(values.average())}," +
        "\"sum\":${values.sum()},\"n\":${values.size}}"
    }

  private fun countsJson(m: Map<String, Int>): String =
    m.entries.joinToString(",", "{", "}") { "${jsonString(it.key)}:${it.value}" }

  private fun routeJson(r: RouteResult, baseline: RouteResult): String {
    val s = r.structure
    val keys = s.updateKeys.keys.joinToString(",") { jsonString(it) }
    return buildString {
      append("{")
      append("\"route\":${jsonString(r.route)},")
      append("\"payloadBytes\":${r.payloadBytes},")
      append("\"nodes\":${s.arenaNodes},")
      append("\"layoutNodes\":${layoutNodesAttributable(r, baseline)},")
      append("\"layoutNodesRaw\":${s.layoutNodesRaw},")
      append("\"semanticsNodes\":${s.semanticsNodes},")
      append("\"composedNodes\":${s.composedNodes},")
      append("\"nodeTypes\":${countsJson(s.nodeTypes)},")
      append("\"pureLayoutStacks\":${s.pureLayoutStacks},")
      append(
        "\"pureLayoutStacksSoleChildOfBoxOrScroll\":${s.pureLayoutStacksSoleChildOfBoxOrScroll},"
      )
      append("\"pureLayoutStacksWithId\":${s.pureLayoutStacksWithId},")
      append("\"stackRejections\":${countsJson(s.stackRejections)},")
      append("\"flattenedStacks\":${s.flattenedStacks},")
      append("\"flattenBlockedByChildBoxModel\":${s.flattenBlockedByChildBoxModel},")
      append("\"parseUs\":${statsJson(r.parse)},")
      append("\"composeUs\":${statsJson(r.compose)},")
      append("\"composeMinusBaselineUs\":{\"p50\":${r.compose.p50 - baseline.compose.p50}},")
      append("\"totalUs\":${statsJson(r.total)},")
      append("\"drawUs\":${statsJson(r.draw)},")
      append("\"updateUs\":${statsJson(r.update)},")
      append("\"updateKeys\":[$keys],")
      append("\"updateChangedNodes\":${s.updateChangedNodes},")
      append("\"updateRecomposedNodes\":${s.updateRecomposedNodes}")
      append("}")
    }
  }

  private fun renderJson(
    baseline: RouteResult,
    results: List<RouteResult>,
    runNote: String,
  ): String {
    return buildString {
      append("{\n")
      append("\"schemaVersion\":1,\n")
      append("\"platform\":\"android\",\n")
      append("\"environment\":${jsonString(environment)},\n")
      append("\"note\":${jsonString(runNote)},\n")
      append("\"timestampMs\":${System.currentTimeMillis()},\n")
      append(
        "\"iterations\":{\"warmup\":$warmupIterations,\"measured\":$measuredIterations," +
          "\"preLoopWarmup\":$PRE_LOOP_WARMUP_ITERATIONS},\n"
      )
      append(
        "\"composeIncludes\":\"composition+measure+layout until waitForIdle; draw reported " +
          "separately as drawUs (explicit software View.draw)\",\n"
      )
      append("\"drawIncludedInCompose\":${results.any { it.drawIncludedInCompose }},\n")
      append("\"baseline\":${routeJson(baseline, baseline)},\n")
      append("\"routes\":[\n")
      append(results.joinToString(",\n") { routeJson(it, baseline) })
      append("\n],\n")
      append("\"suite\":{")
      append("\"routes\":${results.size},")
      append("\"parseUs\":${aggregateJson(results.map { it.parse.p50 })},")
      append("\"composeUs\":${aggregateJson(results.map { it.compose.p50 })},")
      append(
        "\"composeMinusBaselineUs\":" +
          "${aggregateJson(results.map { it.compose.p50 - baseline.compose.p50 })},"
      )
      append("\"totalUs\":${aggregateJson(results.map { it.total.p50 })},")
      append("\"drawUs\":${aggregateJson(results.mapNotNull { it.draw?.p50 })},")
      append("\"updateUs\":${aggregateJson(results.mapNotNull { it.update?.p50 })},")
      append("\"nodes\":${results.sumOf { it.structure.arenaNodes }},")
      append("\"layoutNodes\":${results.sumOf { layoutNodesAttributable(it, baseline) }},")
      append("\"pureLayoutStacks\":${results.sumOf { it.structure.pureLayoutStacks }},")
      append(
        "\"pureLayoutStacksSoleChildOfBoxOrScroll\":" +
          "${results.sumOf { it.structure.pureLayoutStacksSoleChildOfBoxOrScroll }},"
      )
      append("\"pureLayoutStacksWithId\":${results.sumOf { it.structure.pureLayoutStacksWithId }},")
      val suiteRejections = sortedMapOf<String, Int>()
      for (r in results) {
        for ((k, v) in r.structure.stackRejections) {
          suiteRejections.merge(k, v, Int::plus)
        }
      }
      append("\"stackRejections\":${countsJson(suiteRejections)}")
      append("}\n}\n")
    }
  }

  companion object {
    /** Name of the JSON result file each runner writes. */
    const val JSON_FILE_NAME = "android_render_benchmark.json"

    private const val PRE_LOOP_WARMUP_ITERATIONS = 3
    const val WARMUP_ITERATIONS = 3
    const val MEASURED_ITERATIONS = 15

    /** A/B arm order (false = flag off, true = on), repeated: off, on, on, off, ... */
    private val ABBA_PATTERN = booleanArrayOf(false, true, true, false)
    private const val MAX_UPDATE_KEYS = 3
    private const val MAX_UPDATE_KEY_PROBES = 24

    /** Every flag in [RENDER_FLAG_ANY_DECORATION_MASK], by name (checked against the mask). */
    private val DECORATION_FLAG_NAMES: List<Pair<String, Long>> =
      listOf(
        "STYLE_PADDING" to RENDER_FLAG_STYLE_PADDING,
        "STYLE_MARGIN" to RENDER_FLAG_STYLE_MARGIN,
        "STYLE_RADIUS" to RENDER_FLAG_STYLE_RADIUS,
        "STYLE_BORDER" to RENDER_FLAG_STYLE_BORDER,
        "STYLE_BORDER_SIDES" to RENDER_FLAG_STYLE_BORDER_SIDES,
        "STYLE_OUTLINE" to RENDER_FLAG_STYLE_OUTLINE,
        "STYLE_BOX_SHADOWS" to RENDER_FLAG_STYLE_BOX_SHADOWS,
        "STYLE_TRANSFORM" to RENDER_FLAG_STYLE_TRANSFORM,
        "STYLE_INSET" to RENDER_FLAG_STYLE_INSET,
        "STYLE_BACKGROUND_GRADIENT" to RENDER_FLAG_STYLE_BACKGROUND_GRADIENT,
        "HAS_SIZE_CONSTRAINTS" to RENDER_FLAG_HAS_SIZE_CONSTRAINTS,
        "HAS_ASPECT_RATIO_OR_FLEX" to RENDER_FLAG_HAS_ASPECT_RATIO_OR_FLEX,
        "HAS_BACKGROUND_COLOR" to RENDER_FLAG_HAS_BACKGROUND_COLOR,
        "HAS_OPACITY" to RENDER_FLAG_HAS_OPACITY,
        "HAS_POSITION_OR_ALIGNMENT" to RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT,
        "IS_OVERFLOW_HIDDEN" to RENDER_FLAG_IS_OVERFLOW_HIDDEN,
        "HAS_TRANSITION_OR_ANIMATION" to RENDER_FLAG_HAS_TRANSITION_OR_ANIMATION,
        "HAS_HOVER_OR_ACTIVE_STYLE" to RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE,
        "HAS_TAP_OR_NAV" to RENDER_FLAG_HAS_TAP_OR_NAV,
        "HAS_GESTURES_OR_DRAG" to RENDER_FLAG_HAS_GESTURES_OR_DRAG,
        "HAS_A11Y_PROPS" to RENDER_FLAG_HAS_A11Y_PROPS,
        "HAS_INTERNAL_LIFECYCLE" to RENDER_FLAG_HAS_INTERNAL_LIFECYCLE,
        "IS_VOID_ELEMENT" to RENDER_FLAG_IS_VOID_ELEMENT,
        "HAS_ACTIONS" to RENDER_FLAG_HAS_ACTIONS,
        "HAS_SEMANTICS_EXTRAS" to RENDER_FLAG_HAS_SEMANTICS_EXTRAS,
        "HAS_ANIMATION" to RENDER_FLAG_HAS_ANIMATION,
        "HAS_LOGGING" to RENDER_FLAG_HAS_LOGGING,
      )

    /** Non-decoration flags that still make a STACK more than a pure layout container. */
    private val REACTIVE_FLAG_NAMES: List<Pair<String, Long>> =
      listOf(
        "HAS_REACTIVE_BINDINGS" to RENDER_FLAG_HAS_REACTIVE_BINDINGS,
        "NEEDS_DEPENDENCY_SCOPE" to RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE,
        "HAS_CLASS_SELECTORS" to RENDER_FLAG_HAS_CLASS_SELECTORS,
        "HAS_LOCAL_SCOPE_OR_VISIBILITY" to RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY,
      )

    val GOLDEN_ROUTES =
      listOf(
        "core/test/search_dashboard.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/01_layout_fundamentals.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/03_design_tokens_theming.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/04_navigation_routing.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/05_scroll_repeating_feeds.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/06_gestures_animations.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/07_vector_canvas.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/08_rich_third_party_views.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/09_todomvc.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/10_device_integrations.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/11_inpage_navigation.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/12_streaming_ssr.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/14_offline.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/15_async_resources.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/16_entities.pb",
      )

    private val PRE_WARM_ROUTES =
      listOf(
        "compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/02_interactive_states.pb",
        "compilers/jsx/testdata/golden/aetherux/jsx/13_component_gallery.pb",
      )

    private fun percentile(sortedValues: List<Long>, p: Double): Long {
      if (sortedValues.isEmpty()) return 0L
      val idx = ((sortedValues.size - 1) * p).toInt().coerceIn(0, sortedValues.size - 1)
      return sortedValues[idx]
    }

    private fun median(values: List<Long>): Long = percentile(values.sorted(), 0.50)

    private fun fmt(d: Double): String = String.format(Locale.US, "%.1f", d)
  }
}
