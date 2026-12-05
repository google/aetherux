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

import android.provider.Settings
import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.ClientNodeType
import com.google.aetherux.render.LayoutBoundsProbe
import com.google.aetherux.render.LocalViewportHandle
import com.google.aetherux.render.LocalViewportState
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.Theme
import com.google.aetherux.render.TypedEdge
import com.google.aetherux.render.UpbNode
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.child
import com.google.aetherux.render.childCount
import com.google.aetherux.render.layoutDirectionVal
import com.google.aetherux.render.marginInsets
import com.google.aetherux.render.nodeTypeVal
import com.google.aetherux.render.paddingInsets
import com.google.aetherux.render.paddingWithBorder
import com.google.aetherux.render.renderFlags
import com.google.aetherux.render.transformVal
import com.google.aetherux.render.upbRoot
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import java.util.Base64
import java.util.Locale
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Cross-platform Flexbox & Box-Model Bounding-Box Conformance Suite (Android Jetpack Compose vs Web
 * CSS ground truth, and Android vs iOS).
 *
 * Evaluates:
 * - **Tier A (69 Synthetic Fixed-Leaf Flexbox Cases)**: Isolates container layout math
 *   (`flex_grow`, `flex_shrink`, `min/max` clamping, `justify_content`, `align_items`,
 *   `align_self`, `gap`, `padding`/`margin` border-box, `flex_wrap`, `%` sizing, `aspect_ratio`,
 *   3-level nested dashboard) using explicitly-sized leaf boxes so font metrics cannot mask
 *   container bugs.
 * - **Tier B (18 Golden Routes)**: Measures real-world bounding-box agreement across all 18 golden
 *   routes at a `360x640` logical viewport, separating structural containers (`STACK`, `BOX`,
 *   `SCROLL_VIEW`, `SCREEN`, `ROUTER`, `ROUTE`) from leaf/control nodes (`TEXT`, `BUTTON`, etc.).
 *   Floors gate X, Y, width and height of containers and leaves.
 *
 * Each tier runs in two [RenderMode]s: the standard native tree, and the production fast path
 * (`leanComposeNode`, `flattenBoxStack`, `lazyScrollByDefault`, `flatCanvasLists`, `fastText`).
 * [LayoutBoundsProbe] makes every node measurable in both, including the nodes a flat canvas draws
 * ([LayoutBoundsProbe.collectFlatNodeBounds]), so the fast path must place every node it renders
 * where the standard tree does.
 *
 * **Fonts.** Comparisons across platforms (against the web reference and iOS) draw all text with
 * the same bundled test fonts (`testdata/test_fonts.css`, loaded as the app's fonts through
 * `compilers/jsx/native/testfonts/tokens.android.pb`; the web reference inlines the same faces):
 * text width differences between system fonts are expected, not layout bugs. The fast path vs
 * standard comparison stays on the system fonts a shipped app draws with by default, so native font
 * rendering keeps a gate of its own.
 *
 * **Android vs iOS** (`testdata/mobile_layout_bounds_golden.json`): the standard-mode bounds of
 * every structural container of the golden routes, as each platform measures them. This test checks
 * that Android still measures its own section (so the golden is current), and that Android's live
 * bounds agree with the iOS section within [MOBILE_XW_TOLERANCE_DP] on X/width and
 * [MOBILE_YH_TOLERANCE_DP] on Y/height. `FlexLayoutBoundsTest.swift` does the same from the iOS
 * side. Known divergences are listed, with a reason, in `mobile_layout_bounds_allowlist.json`; an
 * entry that no longer diverges fails the test, so the list only shrinks.
 *
 * Regenerating the Android section of the golden (only when a layout change is intended):
 * ```
 * bazel test //conformance:flex_layout_bounds_test \
 *   --test_env=AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN=1 --test_filter=evaluateCrossPlatformFlexLayoutCorpus
 * ```
 *
 * writes `mobile_layout_bounds_golden.android.json` to the test's undeclared outputs (and prints it
 * as `MOBILE_BOUNDS_GOLDEN_ANDROID` lines); splice it into the golden's `android` section.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class FlexLayoutBoundsTest {

  @get:Rule val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  private data class LayoutRect(val x: Float, val y: Float, val width: Float, val height: Float)

  private data class MountSpec(
    val runId: Int,
    val rootId: String,
    val viewportState: AetherHostState,
    val stateStore: StateStore,
  )

  /** The renderer configuration a corpus run measures. */
  private enum class RenderMode(val label: String) {
    /** The native Compose tree with every fast path off (the reference for the fast path). */
    STANDARD("standard"),
    /** Production fast paths: lean nodes, BOX+STACK fusion, lazy lists drawn by a flat canvas. */
    FAST_PATH("fast_path");

    fun apply() {
      val fast = this == FAST_PATH
      PerfFlags.leanComposeNode = fast
      PerfFlags.flattenBoxStack = fast
      PerfFlags.lazyScrollByDefault = fast
      PerfFlags.flatCanvasLists = fast
      PerfFlags.fastText = fast
    }
  }

  /** Bounds of one rendered screen, and how many of them a flat canvas reported. */
  private class MeasuredScreen(val bounds: Map<String, LayoutRect>, val flatNodes: Int)

  /** Totals of one corpus run plus the per-route bounds the cross-mode checks compare. */
  private class CorpusRun(val mode: RenderMode) {
    var tierACases = 0
    var tierAPassed = 0
    var tierAMatched1dp = 0
    var structWeb = 0
    var structCaptured = 0
    var structExact1dp = 0
    var structWidth1dp = 0
    var structX1dp = 0
    var structY2dp = 0
    var structHeight2dp = 0
    var leafWeb = 0
    var leafCaptured = 0
    var leafWithin2dp = 0
    var leafX2dp = 0
    var leafY2dp = 0
    var leafWidth2dp = 0
    var leafHeight2dp = 0
    var flatNodes = 0
    val tierABounds = LinkedHashMap<String, Map<String, LayoutRect>>()
    val routeBounds = LinkedHashMap<String, Map<String, LayoutRect>>()
    val routeContainers = LinkedHashMap<String, List<String>>()
    val routeLeaves = LinkedHashMap<String, List<String>>()
  }

  private val activeMount = mutableStateOf<MountSpec?>(null)

  /**
   * Bounds are measured with animations off (the system "Remove animations" setting), as a
   * reduced-motion user sees the page: an animated `<canvas>` / `<svg>` (route 07) then draws one
   * still frame instead of running a frame loop, so `waitForIdle` can settle.
   */
  /**
   * Loads the app's design tokens, as a shipped client receives them (`LayoutResponse.tokens`): the
   * web reference (`flex_layout_conformance_test.rs`) resolves the routes' `var(--token)` sizes
   * against the same framework + app tokens.
   */
  @Before
  fun loadAppTokens() {
    useFonts(FontMode.NATIVE)
  }

  /**
   * Which fonts text draws with. The cross-platform comparisons (against the web reference and iOS)
   * draw every platform's text with the same bundled test fonts
   * (`conformance/testdata/test_fonts.css`, which the web reference applies too): text width
   * differences between system fonts are not layout bugs. The same-platform comparisons (fast path
   * vs standard tree) keep the system fonts a shipped app draws with by default.
   */
  private enum class FontMode(val tokens: String) {
    NATIVE("compilers/jsx/native/tokens.android.pb"),
    TEST("compilers/jsx/native/testfonts/tokens.android.pb"),
  }

  /** Loads [mode]'s tokens; their bundled faces resolve to the hermetic test font runfiles. */
  private fun useFonts(mode: FontMode) {
    com.google.aetherux.render.Fonts.fontFileResolver = { src -> findFixture(src) }
    com.google.aetherux.render.TokenResolver.loadBundle(readFixture(mode.tokens).readBytes())
    if (mode == FontMode.TEST) {
      assertWithMessage(
          "the test fonts' default sans family; the core lists: " +
            com.google.aetherux.render.DirectJniBridge.nativeAppFontsEncoded()
        )
        .that(com.google.aetherux.render.Fonts.family("Aether Test Sans"))
        .isNotNull()
    }
  }

  @Before
  fun disableAnimations() {
    Settings.Global.putFloat(
      composeTestRule.activity.contentResolver,
      Settings.Global.ANIMATOR_DURATION_SCALE,
      0f,
    )
  }

  private var runCounter = 0
  private var hostInitialized = false

  private fun ensureHost() {
    if (hostInitialized) return
    hostInitialized = true
    composeTestRule.setContent {
      val spec = activeMount.value
      if (spec != null) {
        key(spec.runId) {
          CompositionLocalProvider(
            LocalViewportState provides spec.viewportState,
            LocalViewportHandle provides spec.viewportState.getRawHandleOrZero(),
          ) {
            Theme {
              Box(
                modifier =
                  Modifier.wrapContentSize(align = Alignment.TopStart, unbounded = true)
                    .size(width = 360.dp, height = 640.dp),
                contentAlignment = Alignment.TopStart,
              ) {
                RenderComposeNode(
                  nodeId = spec.rootId,
                  viewportState = spec.viewportState,
                  stateStore = spec.stateStore,
                )
              }
            }
          }
        }
      }
    }
    composeTestRule.waitForIdle()
  }

  private fun extractNodeBoundsFromScrollRegistry(
    viewportState: AetherHostState,
    viewportId: String,
  ): MutableMap<String, LayoutRect> {
    val field = ScrollRegistry::class.java.getDeclaredField("elementLayoutCoordinates")
    field.isAccessible = true
    @Suppress("UNCHECKED_CAST")
    val allMaps = field.get(ScrollRegistry) as Map<String, Map<String, LayoutCoordinates>>
    val coordsMap = allMaps[viewportId] ?: emptyMap()

    val vp = viewportState.getRawHandleOrZero()
    val density = composeTestRule.density.density
    val rootLoc = IntArray(2)
    composeTestRule.runOnUiThread {
      composeTestRule.activity.findViewById<View>(android.R.id.content).getLocationInWindow(rootLoc)
    }
    val result = LinkedHashMap<String, LayoutRect>()

    // [parentContentWidthDp] is the containing block width percentage padding resolves against.
    fun walk(node: UpbNode, parentContentWidthDp: Float, parentDir: LayoutDirection) {
      if (!node.isValid) return
      val nodeId = node.id(vp)
      val nodeType = node.nodeTypeVal(vp)
      val dir = node.layoutDirectionVal(vp) ?: parentDir
      val innerCoords = if (nodeId.isNotEmpty()) coordsMap[nodeId] else null
      var currentContentWidthDp = parentContentWidthDp
      if (innerCoords != null && innerCoords.isAttached) {
        // `ScrollRegistry.registerLayoutCoordinates` is attached at the tail of `layoutModifier`
        // (after margin, size, offset, border, and padding). Thus `innerCoords` is the node's
        // content-box (or border-box for SCROLL_VIEW, where padding goes to
        // contentPaddingModifier, and for BUTTON / PICKER, which pad their own content inside the
        // control: `skipsOuterBoxPadding` in NodeStyleModifiers.kt). The padding modifier also
        // insets by the border (`paddingWithBorder`).
        val flags = node.renderFlags(vp)
        val padding =
          if (
            nodeType != ClientNodeType.SCROLL_VIEW &&
              nodeType != ClientNodeType.BUTTON &&
              nodeType != ClientNodeType.PICKER &&
              nodeType != ClientNodeType.DATE_PICKER
          ) {
            node.paddingWithBorder(
              vp,
              viewportState,
              flags,
              node.paddingInsets(vp, viewportState),
              dir,
            )
          } else {
            null
          }
        fun edgeDp(edge: TypedEdge?): Float =
          when {
            edge == null -> 0f
            else -> (edge.dp?.value ?: 0f) + parentContentWidthDp * (edge.fraction ?: 0f)
          }
        val pLeft = edgeDp(padding?.effectiveLeft(dir))
        val pTop = edgeDp(padding?.top)
        val pRight = edgeDp(padding?.effectiveRight(dir))
        val pBottom = edgeDp(padding?.bottom)
        // Use window coordinates relative to the content view (`rootLoc`) rather than
        // `positionInRoot()`, so Compose fallback items (`FlatItemHolder`) and hybrid mounts
        // inside a `FlatRecyclerView` (which are hosted in child `ComposeView`s) report their
        // screen-level coordinates rather than item-local coordinates.
        // For nodes with a visual CSS transform (`outerLayerModifier` / `Modifier.graphicsLayer`),
        // `innerCoords` is inside the `placeWithLayer` coordinator so
        // `innerCoords.positionInWindow()`
        // maps `(0, 0)` through the visual transform matrix while `size` stays the untransformed
        // layout size. Walking up to the outermost coordinator on the same `LayoutNode` (before
        // `placeWithLayer`) recovers the untransformed layout box, matching
        // `FLAT_ARRAY_NODE_BOUNDS`
        // and iOS `BoundsCaptureModifier`.
        val size = innerCoords.size
        val borderW = ((size.width.toFloat() / density) + pLeft + pRight).coerceAtLeast(0f)
        val borderH = ((size.height.toFloat() / density) + pTop + pBottom).coerceAtLeast(0f)
        currentContentWidthDp = if (padding != null) size.width.toFloat() / density else borderW
        val borderX: Float
        val borderY: Float
        if (node.transformVal(vp, viewportState, flags) != null) {
          var outerCoords: LayoutCoordinates = innerCoords
          val parentLayout = innerCoords.parentLayoutCoordinates
          while (true) {
            val next = outerCoords.parentCoordinates ?: break
            if (next === parentLayout) break
            outerCoords = next
          }
          val margin = node.marginInsets(vp, viewportState, flags)
          val mLeft = edgeDp(margin?.effectiveLeft(dir))
          val mTop = edgeDp(margin?.top)
          val outerPos = outerCoords.positionInWindow()
          borderX = ((outerPos.x - rootLoc[0]) / density) + mLeft
          borderY = ((outerPos.y - rootLoc[1]) / density) + mTop
        } else {
          val pos = innerCoords.positionInWindow()
          borderX = ((pos.x - rootLoc[0]) / density) - pLeft
          borderY = ((pos.y - rootLoc[1]) / density) - pTop
        }
        result[nodeId] = LayoutRect(x = borderX, y = borderY, width = borderW, height = borderH)
      }
      val count = node.childCount(vp)
      for (i in 0 until count) {
        walk(node.child(vp, i), currentContentWidthDp, dir)
      }
      if (
        nodeId.isNotEmpty() &&
          !result.containsKey(nodeId) &&
          nodeType == ClientNodeType.SCREEN &&
          count > 0
      ) {
        val firstChildId = node.child(vp, 0).id(vp)
        result[firstChildId]?.let { childRect -> result[nodeId] = childRect }
      }
    }

    walk(upbRoot(vp), 360f, LayoutDirection.Ltr)
    return result
  }

  /**
   * Adds the nodes drawn by flat canvas hosts (no Compose layout of their own) to [into], converted
   * from window pixels to dp relative to the Compose root. Returns how many it added.
   */
  private fun addFlatCanvasBounds(into: MutableMap<String, LayoutRect>, vp: Long): Int {
    var flat: List<LayoutBoundsProbe.FlatNodeBounds> = emptyList()
    val rootLoc = IntArray(2)
    composeTestRule.runOnUiThread {
      flat = LayoutBoundsProbe.collectFlatNodeBounds(vp)
      composeTestRule.activity.findViewById<View>(android.R.id.content).getLocationInWindow(rootLoc)
    }
    val density = composeTestRule.density.density
    var added = 0
    for (n in flat) {
      if (into.containsKey(n.nodeId)) continue
      into[n.nodeId] =
        LayoutRect(
          x = (n.left - rootLoc[0]) / density,
          y = (n.top - rootLoc[1]) / density,
          width = n.width / density,
          height = n.height / density,
        )
      added += 1
    }
    return added
  }

  /** The node bounds of [screenBytes] rendered in the current [RenderMode]. */
  private fun measureScreenBounds(screenBytes: ByteArray): MeasuredScreen {
    ensureHost()
    val stateStore = StateStore()
    stateStore.setState("sys.platform", "android")
    val viewportState = AetherHostState()
    val viewportId = ScrollRegistry.idFor(viewportState)
    val dummyScrollState = ScrollState(0)
    LayoutBoundsProbe.clear()
    try {
      ScrollRegistry.registerScrollState(viewportId, dummyScrollState)
      // Mirrors AetherHost, which publishes the viewport size before the
      // first layout; `vw`/`vh` resolve against it.
      stateStore.setState("sys.viewportWidth", "360")
      stateStore.setState("sys.viewportHeight", "640")
      applySerializedLayout(screenBytes, viewportState, stateStore)
      val rootId = viewportState.getRootNodeId()
      assertWithMessage("Root ID must not be null").that(rootId).isNotNull()
      runCounter += 1
      val spec = MountSpec(runCounter, rootId!!, viewportState, stateStore)
      composeTestRule.runOnUiThread { activeMount.value = spec }
      composeTestRule.waitForIdle()
      val captured = extractNodeBoundsFromScrollRegistry(viewportState, viewportId)
      val flatNodes = addFlatCanvasBounds(captured, viewportState.getRawHandleOrZero())
      composeTestRule.runOnUiThread { activeMount.value = null }
      composeTestRule.waitForIdle()
      return MeasuredScreen(captured, flatNodes)
    } finally {
      LayoutBoundsProbe.clear()
      ScrollRegistry.unregisterScrollState(viewportId, dummyScrollState)
      ScrollRegistry.clear(viewportId)
      viewportState.close()
      stateStore.close()
    }
  }

  private fun parseRect(obj: JSONObject): LayoutRect =
    LayoutRect(
      x = obj.getDouble("x").toFloat(),
      y = obj.getDouble("y").toFloat(),
      width = obj.getDouble("width").toFloat(),
      height = obj.getDouble("height").toFloat(),
    )

  /** One width mismatch (> 1 dp) for the report's per-route `width_diffs`. */
  private fun widthDiff(nodeId: String, kind: String, web: LayoutRect, android: LayoutRect) =
    JSONObject()
      .put("id", nodeId)
      .put("kind", kind)
      .put("web", fmtRect(web))
      .put("android", fmtRect(android))

  private fun fmtRect(r: LayoutRect?): String =
    if (r == null) {
      "MISSING"
    } else {
      String.format(Locale.US, "(x=%.1f, y=%.1f, w=%.1f, h=%.1f)", r.x, r.y, r.width, r.height)
    }

  private fun rectJson(r: LayoutRect): JSONObject =
    JSONObject().put("x", r.x).put("y", r.y).put("width", r.width).put("height", r.height)

  private fun pct(n: Int, d: Int): Double = 100.0 * n / max(1, d)

  /**
   * Renders every Tier A case and Tier B route in [mode], prints the report, and returns the
   * totals. Restores the perf flags afterwards.
   */
  private fun evaluateCorpus(mode: RenderMode): CorpusRun {
    val corpus = JSONObject(readFixture(FLEX_CORPUS).readText())
    val saved = PerfFlags.names.associateWith { PerfFlags.get(it) }
    val prevProbe = LayoutBoundsProbe.enabled
    mode.apply()
    LayoutBoundsProbe.enabled = true
    val run = CorpusRun(mode)
    try {
      val reportJson = JSONObject().put("platform", "android_compose").put("mode", mode.label)
      evaluateTierA(corpus.getJSONArray("cases"), run, reportJson)
      evaluateTierB(corpus.getJSONArray("golden_routes"), run, reportJson)
      val outDir = System.getenv("TEST_UNDECLARED_OUTPUTS_DIR")
      if (outDir != null) {
        File(outDir, "android_flex_layout_report.${mode.label}.json")
          .writeText(reportJson.toString(2))
      }
    } finally {
      for ((name, value) in saved) {
        if (value != null && name != "templateArchetypes") PerfFlags.set(name, value)
      }
      LayoutBoundsProbe.enabled = prevProbe
    }
    return run
  }

  private fun evaluateTierA(casesArray: JSONArray, run: CorpusRun, reportJson: JSONObject) {
    val tierAResults = JSONArray()
    println("\n================================================================================")
    println("ANDROID COMPOSE [${run.mode.label}] vs WEB CSS — TIER A: SYNTHETIC FLEXBOX CORPUS")
    println("================================================================================")
    var totalNodes = 0
    for (i in 0 until casesArray.length()) {
      val c = casesArray.getJSONObject(i)
      val id = c.getString("id")
      val category = c.getString("category")
      val nodeOrder = c.getJSONArray("node_order")
      val webBoundsObj = c.getJSONObject("web_bounds")
      // The corpus screens carry inline styles: linked as a server would link them.
      val pbBytes = Base64.getDecoder().decode(c.getString("screen_pb_base64"))
      val androidBounds = measureScreenBounds(TestLinker.linked(pbBytes)).bounds
      run.tierABounds[id] = androidBounds

      var caseMaxDelta = 0f
      var casePassed = true
      val nodeDiffs = mutableListOf<String>()
      val caseNodesJson = JSONObject()
      for (j in 0 until nodeOrder.length()) {
        val nodeId = nodeOrder.getString(j)
        if (!webBoundsObj.has(nodeId)) continue
        val webRect = parseRect(webBoundsObj.getJSONObject(nodeId))
        val andRect = androidBounds[nodeId]
        totalNodes += 1
        val nodeJson = JSONObject().put("web", rectJson(webRect))
        if (andRect == null) {
          casePassed = false
          caseMaxDelta = Float.POSITIVE_INFINITY
          nodeDiffs.add("    - [$nodeId] Web=${fmtRect(webRect)} | Android=MISSING")
          nodeJson.put("android", JSONObject.NULL)
        } else {
          val maxD = maxDelta(andRect, webRect)
          caseMaxDelta = max(caseMaxDelta, maxD)
          nodeJson.put("android", rectJson(andRect)).put("max_delta", maxD)
          if (maxD <= 1.0f) run.tierAMatched1dp += 1
          if (maxD > LEGACY_PASS_THRESHOLD_DP) {
            casePassed = false
            nodeDiffs.add("    - [$nodeId] Web=${fmtRect(webRect)} | Android=${fmtRect(andRect)}")
          }
        }
        caseNodesJson.put(nodeId, nodeJson)
      }
      if (casePassed) run.tierAPassed += 1
      println(
        String.format(
          Locale.US,
          "[%s] %-34s (%-15s) max_delta=%.2fdp",
          if (casePassed) "PASS" else "FAIL",
          id,
          category,
          caseMaxDelta,
        )
      )
      nodeDiffs.forEach(::println)
      tierAResults.put(
        JSONObject()
          .put("id", id)
          .put("category", category)
          .put("passed", casePassed)
          .put("max_delta", if (caseMaxDelta.isInfinite()) -1.0 else caseMaxDelta.toDouble())
          .put("nodes", caseNodesJson)
      )
    }
    run.tierACases = casesArray.length()
    println(
      String.format(
        Locale.US,
        "TIER A SUMMARY [%s]: %d / %d cases passed at <=%.1fdp, %d / %d nodes within <=1.0dp",
        run.mode.label,
        run.tierAPassed,
        run.tierACases,
        LEGACY_PASS_THRESHOLD_DP,
        run.tierAMatched1dp,
        totalNodes,
      )
    )
    reportJson.put("tier_a_cases", tierAResults)
    reportJson.put("tier_a_passed_cases", run.tierAPassed)
    reportJson.put("tier_a_total_cases", run.tierACases)
    reportJson.put("tier_a_matched_nodes_1dp", run.tierAMatched1dp)
    reportJson.put("tier_a_total_nodes", totalNodes)
  }

  private fun evaluateTierB(routesArray: JSONArray, run: CorpusRun, reportJson: JSONObject) {
    val tierBResults = JSONArray()
    println("================================================================================")
    println("ANDROID COMPOSE [${run.mode.label}] vs WEB CSS — TIER B: 18 GOLDEN ROUTES (360x640)")
    println("================================================================================")
    println(
      String.format(
        Locale.US,
        "%-26s | %-11s | %-9s | %-9s | %-9s | %-9s | %-9s | %s",
        "Route",
        "Struct cap",
        "S <=1dp",
        "S W<=1",
        "S Y<=2",
        "S H<=2",
        "Leaf <=2",
        "flat",
      )
    )
    for (i in 0 until routesArray.length()) {
      val r = routesArray.getJSONObject(i)
      val id = r.getString("route_name")
      val containerIds = r.getJSONArray("container_ids")
      val leafIds = r.getJSONArray("leaf_ids")
      val webBoundsObj = r.getJSONObject("web_bounds")

      // The linked twin of the route golden, as native clients receive it.
      val measured = measureScreenBounds(TestLinker.goldenRoute(r.getString("suffix")))
      val androidBounds = measured.bounds
      run.flatNodes += measured.flatNodes
      run.routeBounds[id] = androidBounds
      run.routeContainers[id] = List(containerIds.length()) { containerIds.getString(it) }
      run.routeLeaves[id] = List(leafIds.length()) { leafIds.getString(it) }

      var sWeb = 0
      var sCap = 0
      var s1 = 0
      var sW1 = 0
      var sX1 = 0
      var sY2 = 0
      var sH2 = 0
      var sMax = 0f
      var lWeb = 0
      var lCap = 0
      var l2 = 0
      val sampleStructDiffs = mutableListOf<String>()
      val widthDiffs = JSONArray()

      for (j in 0 until containerIds.length()) {
        val nodeId = containerIds.getString(j)
        if (!webBoundsObj.has(nodeId)) continue
        val webRect = parseRect(webBoundsObj.getJSONObject(nodeId))
        sWeb += 1
        val andRect = androidBounds[nodeId] ?: continue
        sCap += 1
        val dx = abs(andRect.x - webRect.x)
        val dy = abs(andRect.y - webRect.y)
        val dw = abs(andRect.width - webRect.width)
        val dh = abs(andRect.height - webRect.height)
        val maxD = max(max(dx, dy), max(dw, dh))
        sMax = max(sMax, maxD)
        if (dx <= 1.0f) sX1 += 1
        if (dy <= 2.0f) sY2 += 1
        if (dh <= 2.0f) sH2 += 1
        if (dw <= 1.0f) {
          sW1 += 1
        } else if (widthDiffs.length() < MAX_WIDTH_DIFFS) {
          widthDiffs.put(widthDiff(nodeId, "struct", webRect, andRect))
        }
        if (maxD <= 1.0f) {
          s1 += 1
        } else if (sampleStructDiffs.size < 5) {
          sampleStructDiffs.add(
            "      [$nodeId (STRUCT)] Web=${fmtRect(webRect)} | Android=${fmtRect(andRect)}"
          )
        }
        if (maxD <= 1.0f) run.structExact1dp += 1
      }

      for (j in 0 until leafIds.length()) {
        val nodeId = leafIds.getString(j)
        if (!webBoundsObj.has(nodeId)) continue
        val webRect = parseRect(webBoundsObj.getJSONObject(nodeId))
        lWeb += 1
        val andRect = androidBounds[nodeId] ?: continue
        lCap += 1
        if (abs(andRect.x - webRect.x) <= 2.0f) run.leafX2dp += 1
        if (abs(andRect.y - webRect.y) <= 2.0f) run.leafY2dp += 1
        if (abs(andRect.width - webRect.width) <= 2.0f) run.leafWidth2dp += 1
        if (abs(andRect.height - webRect.height) <= 2.0f) run.leafHeight2dp += 1
        if (abs(andRect.width - webRect.width) > 1.0f && widthDiffs.length() < MAX_WIDTH_DIFFS) {
          widthDiffs.put(widthDiff(nodeId, "leaf", webRect, andRect))
        }
        if (maxDelta(andRect, webRect) <= 2.0f) l2 += 1
      }
      run.structWeb += sWeb
      run.structCaptured += sCap
      run.structWidth1dp += sW1
      run.structX1dp += sX1
      run.structY2dp += sY2
      run.structHeight2dp += sH2
      run.leafWeb += lWeb
      run.leafCaptured += lCap
      run.leafWithin2dp += l2

      println(
        String.format(
          Locale.US,
          "%-26s | %4d/%-5d | %4d/%-4d | %4d/%-4d | %4d/%-4d | %4d/%-4d | %4d/%-4d | %d",
          id,
          sCap,
          sWeb,
          s1,
          sCap,
          sW1,
          sCap,
          sY2,
          sCap,
          sH2,
          sCap,
          l2,
          lCap,
          measured.flatNodes,
        )
      )
      sampleStructDiffs.forEach(::println)
      tierBResults.put(
        JSONObject()
          .put("id", id)
          .put("width_diffs", widthDiffs)
          .put("struct_web", sWeb)
          .put("struct_captured", sCap)
          .put("struct_1dp", s1)
          .put("struct_w_1dp", sW1)
          .put("struct_x_1dp", sX1)
          .put("struct_y_2dp", sY2)
          .put("struct_h_2dp", sH2)
          .put("struct_max_delta", sMax.toDouble())
          .put("leaf_web", lWeb)
          .put("leaf_captured", lCap)
          .put("leaf_2dp", l2)
          .put("flat_nodes", measured.flatNodes)
      )
    }
    println("--------------------------------------------------------------------------------")
    println(
      String.format(
        Locale.US,
        "TIER B TOTAL STRUCTURAL [%s]: captured=%d/%d, <=1dp=%d (%.1f%%), W<=1dp=%d, X<=1dp=%d, " +
          "Y<=2dp=%d, H<=2dp=%d",
        run.mode.label,
        run.structCaptured,
        run.structWeb,
        run.structExact1dp,
        pct(run.structExact1dp, run.structCaptured),
        run.structWidth1dp,
        run.structX1dp,
        run.structY2dp,
        run.structHeight2dp,
      )
    )
    println(
      String.format(
        Locale.US,
        "TIER B TOTAL LEAF [%s]: captured=%d/%d, <=2dp=%d (%.1f%%), X<=2dp=%d, Y<=2dp=%d, " +
          "W<=2dp=%d, H<=2dp=%d; flat-canvas nodes=%d",
        run.mode.label,
        run.leafCaptured,
        run.leafWeb,
        run.leafWithin2dp,
        pct(run.leafWithin2dp, run.leafCaptured),
        run.leafX2dp,
        run.leafY2dp,
        run.leafWidth2dp,
        run.leafHeight2dp,
        run.flatNodes,
      )
    )
    println("================================================================================\n")
    reportJson.put("tier_b_routes", tierBResults)
  }

  @Test
  fun evaluateCrossPlatformFlexLayoutCorpus() {
    useFonts(FontMode.TEST)
    val run = standardRun(FontMode.TEST)
    assertThat(run.tierACases).isEqualTo(69)
    assertThat(run.routeBounds).hasSize(18)
    // Tier B floors are against the themed Web reference (app tokens and global stylesheet
    // applied, conformance/flex_layout_conformance_test.rs).
    assertThat(run.tierAPassed).isEqualTo(69)
    assertThat(run.tierAMatched1dp).isEqualTo(315)
    // Measured against the corpus regenerated with every node's id kept and no desktop
    // scrollbar gutter (flex_layout_conformance_test.rs); the routes now carry 16 fewer
    // structural containers than when these floors were first set (Lesson 16's editor
    // replaced two button rows). Raised when sized buttons took their `ae-button-<size>` height
    // natively (the tutorial header's `sm` pills are 32dp, as on web, not the `button` rule's 40).
    // Re-measured against the corpus re-recorded after the showcase's unsized controls became
    // each platform's own: Lesson 16's native `Switch` narrows the label column beside it, and
    // Lesson 09's three `xs` filter pills add up sub-dp text rounding (each pill is within 1dp).
    assertThat(run.structCaptured).isAtLeast(362)
    assertThat(run.structWidth1dp).isAtLeast(344)
    assertThat(run.structX1dp).isAtLeast(357)
    // Container Y / height and leaf X / Y / width / height (within 2dp of web), re-measured with
    // the re-recorded corpus: an unstyled field, switch or select is the platform's own (an M3
    // outlined field is at least 56dp tall), so it and everything below it sit where Android
    // puts them rather than where web does. A regression in vertical layout or text metrics
    // lowers them.
    assertThat(run.structY2dp).isAtLeast(STANDARD_STRUCT_Y2_FLOOR)
    assertThat(run.structHeight2dp).isAtLeast(STANDARD_STRUCT_H2_FLOOR)
    assertThat(run.leafCaptured).isAtLeast(STANDARD_LEAF_CAPTURED_FLOOR)
    assertThat(run.leafWithin2dp).isAtLeast(STANDARD_LEAF_WITHIN2_FLOOR)
    assertThat(run.leafX2dp).isAtLeast(STANDARD_LEAF_X2_FLOOR)
    assertThat(run.leafY2dp).isAtLeast(STANDARD_LEAF_Y2_FLOOR)
    assertThat(run.leafWidth2dp).isAtLeast(STANDARD_LEAF_W2_FLOOR)
    assertThat(run.leafHeight2dp).isAtLeast(STANDARD_LEAF_H2_FLOOR)

    checkMobileBoundsGolden(run)
  }

  /**
   * The production fast path places every node it renders where the standard tree does: Tier A
   * passes as in standard mode, and every Tier B node both modes measure agrees within 1dp.
   */
  @Test
  fun evaluateFastPathFlexLayoutCorpus() {
    // Both modes draw with the same fonts; set them so the result does not depend on test order.
    val standard = standardRun(FontMode.NATIVE)
    useFonts(FontMode.NATIVE)
    val fast = evaluateCorpus(RenderMode.FAST_PATH)
    // The text-free Visual Style Zoo is built to be flat-canvas eligible (eight pure-box lazy
    // items per screen), so it exercises the flat canvas bounds hook the golden routes rarely
    // reach (their items mostly hold controls, which keep a list on Compose).
    val zooFast = measureZoo(RenderMode.FAST_PATH)
    val zooStandard = measureZoo(RenderMode.STANDARD)
    val zooFlatNodes = zooFast.values.sumOf { it.flatNodes }

    val allowlist =
      JSONObject(readFixture(FAST_PATH_ALLOWLIST).readText()).getJSONObject("divergences").let { all
        ->
        all.keys().asSequence().filter { it.startsWith("android/") }.toSet()
      }
    val mismatches = mutableListOf<String>()
    val diverged = mutableSetOf<String>()
    var compared = 0
    fun compare(case: String, fastBounds: Map<String, LayoutRect>, std: Map<String, LayoutRect>) {
      for ((nodeId, f) in fastBounds) {
        val s = std[nodeId] ?: continue
        compared += 1
        if (maxDelta(f, s) > FAST_PATH_TOLERANCE_DP) {
          val key = "android/$case/$nodeId"
          diverged.add(key)
          println("  FAST_PATH_MISMATCH $key: standard=${fmtRect(s)} fast=${fmtRect(f)}")
          if (key !in allowlist) mismatches.add("$key: standard=${fmtRect(s)} fast=${fmtRect(f)}")
        }
      }
    }
    for ((case, b) in fast.tierABounds) compare("tierA:$case", b, standard.tierABounds[case]!!)
    for ((route, b) in fast.routeBounds) {
      val ids = (fast.routeContainers[route]!! + fast.routeLeaves[route]!!).toSet()
      compare(route, b.filterKeys { it in ids }, standard.routeBounds[route]!!)
    }
    val routeCompared = compared
    for ((case, m) in zooFast) compare("zoo:$case", m.bounds, zooStandard[case]!!.bounds)
    println(
      "FAST PATH vs STANDARD: compared=$compared (zoo ${compared - routeCompared}) " +
        "diverged=${diverged.size} (not allowlisted: ${mismatches.size}); flat-canvas nodes: " +
        "routes=${fast.flatNodes} zoo=$zooFlatNodes"
    )
    val fixed = allowlist.filter { it !in diverged }.sorted()
    assertThat(fast.tierAPassed).isEqualTo(69)
    assertThat(fast.tierAMatched1dp).isEqualTo(315)
    // Lazy lists only compose what is on screen (the first 640dp), so the fast path captures
    // fewer route nodes than the eager standard tree. Floors measured when the mode was added.
    assertThat(fast.structCaptured).isAtLeast(FAST_STRUCT_CAPTURED_FLOOR)
    assertThat(fast.leafCaptured).isAtLeast(FAST_LEAF_CAPTURED_FLOOR)
    // Non-vacuous: the flat canvas drew zoo items and the probe measured their nodes.
    assertWithMessage("no zoo node was drawn by a flat canvas in fast-path mode")
      .that(zooFlatNodes)
      .isAtLeast(FAST_ZOO_FLAT_NODES_FLOOR)
    assertThat(compared).isAtLeast(FAST_COMPARED_FLOOR)
    assertWithMessage(
        "fast-path bounds diverge from the standard tree:\n" + mismatches.joinToString("\n")
      )
      .that(mismatches)
      .isEmpty()
    assertWithMessage(
        "fast_path_bounds_allowlist.json entries that no longer diverge (delete them):\n" +
          fixed.joinToString("\n")
      )
      .that(fixed)
      .isEmpty()
  }

  /** Bounds of every Visual Style Zoo case in [mode], by case id. */
  private fun measureZoo(mode: RenderMode): Map<String, MeasuredScreen> {
    val cases = JSONObject(readFixture(ZOO_CORPUS).readText()).getJSONArray("cases")
    val saved = PerfFlags.names.associateWith { PerfFlags.get(it) }
    val prevProbe = LayoutBoundsProbe.enabled
    mode.apply()
    LayoutBoundsProbe.enabled = true
    try {
      return (0 until cases.length()).associate {
        val c = cases.getJSONObject(it)
        // Both modes mount every case under the same LTR harness root, so the comparison is
        // like-for-like for the RTL twins too.
        c.getString("id") to
          measureScreenBounds(
            TestLinker.linked(Base64.getDecoder().decode(c.getString("screen_pb_base64")))
          )
      }
    } finally {
      for ((name, value) in saved) {
        if (value != null && name != "templateArchetypes") PerfFlags.set(name, value)
      }
      LayoutBoundsProbe.enabled = prevProbe
    }
  }

  /** The Android-vs-iOS check described in the class comment. */
  private fun checkMobileBoundsGolden(run: CorpusRun) {
    val live = JSONObject()
    for ((route, bounds) in run.routeBounds) {
      val routeJson = JSONObject()
      for (nodeId in run.routeContainers[route]!!.sorted()) {
        val r = bounds[nodeId] ?: continue
        routeJson.put(nodeId, JSONArray(listOf(r2(r.x), r2(r.y), r2(r.width), r2(r.height))))
      }
      live.put(route, routeJson)
    }
    if (System.getenv("AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN") == "1") {
      System.getenv("TEST_UNDECLARED_OUTPUTS_DIR")?.let {
        File(it, "mobile_layout_bounds_golden.android.json").writeText(live.toString(1))
      }
      for (route in live.keys()) {
        println("MOBILE_BOUNDS_GOLDEN_ANDROID $route ${live.getJSONObject(route)}")
      }
      // Fails, as the corpus generators do in update mode, so the run keeps its log and outputs.
      throw AssertionError("AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN=1: wrote the android section")
    }
    val golden = JSONObject(readFixture(MOBILE_GOLDEN).readText())
    val allowlist =
      JSONObject(readFixture(MOBILE_ALLOWLIST).readText()).getJSONObject("divergences")
    val routes = golden.getJSONObject("routes")
    val stale = mutableListOf<String>()
    val diverged = mutableListOf<String>()
    val divergedKeys = mutableSetOf<String>()
    var compared = 0
    for (route in run.routeBounds.keys) {
      val g = routes.getJSONObject(route)
      val own = g.getJSONObject("android")
      val ios = g.getJSONObject("ios")
      val liveRoute = live.getJSONObject(route)
      // The Android section must be what Android measures now, or the iOS side compares
      // against stale numbers.
      val ids = (own.keys().asSequence() + liveRoute.keys().asSequence()).toSortedSet()
      for (nodeId in ids) {
        val a = liveRoute.optJSONArray(nodeId)
        val b = own.optJSONArray(nodeId)
        if (a == null || b == null || maxArrayDelta(a, b) > GOLDEN_SELF_TOLERANCE_DP) {
          stale.add("$route/$nodeId: golden=$b live=$a")
        }
      }
      for (nodeId in liveRoute.keys()) {
        val a = liveRoute.getJSONArray(nodeId)
        val b = ios.optJSONArray(nodeId) ?: continue
        compared += 1
        val dx = abs(a.getDouble(0) - b.getDouble(0))
        val dy = abs(a.getDouble(1) - b.getDouble(1))
        val dw = abs(a.getDouble(2) - b.getDouble(2))
        val dh = abs(a.getDouble(3) - b.getDouble(3))
        if (
          dx > MOBILE_XW_TOLERANCE_DP ||
            dw > MOBILE_XW_TOLERANCE_DP ||
            dy > MOBILE_YH_TOLERANCE_DP ||
            dh > MOBILE_YH_TOLERANCE_DP
        ) {
          val key = "$route/$nodeId"
          divergedKeys.add(key)
          if (!allowlist.has(key)) diverged.add("$key: android=$a ios=$b")
        }
      }
    }
    val fixed = allowlist.keys().asSequence().filter { it !in divergedKeys }.toList()
    println(
      "ANDROID vs IOS container bounds: compared=$compared diverged=${divergedKeys.size} " +
        "(allowlisted=${divergedKeys.size - diverged.size})"
    )
    assertWithMessage(
        "mobile_layout_bounds_golden.json's android section is stale (rerun with " +
          "AETHER_UPDATE_MOBILE_BOUNDS_GOLDEN=1):\n" +
          stale.take(40).joinToString("\n")
      )
      .that(stale)
      .isEmpty()
    assertThat(compared).isAtLeast(MOBILE_COMPARED_FLOOR)
    assertWithMessage("Android and iOS container bounds diverge:\n" + diverged.joinToString("\n"))
      .that(diverged)
      .isEmpty()
    assertWithMessage(
        "mobile_layout_bounds_allowlist.json entries that no longer diverge (delete them):\n" +
          fixed.joinToString("\n")
      )
      .that(fixed)
      .isEmpty()
  }

  /**
   * The standard-mode corpus run drawn with [fonts], cached per font mode. Fonts are global, so
   * they are applied here rather than inherited from whichever test ran before.
   */
  private fun standardRun(fonts: FontMode): CorpusRun =
    cachedStandardRuns[fonts.name]
      ?: run {
        useFonts(fonts)
        evaluateCorpus(RenderMode.STANDARD).also { cachedStandardRuns[fonts.name] = it }
      }

  companion object {
    private const val FLEX_CORPUS = "conformance/testdata/flex_layout_corpus.json"
    private const val ZOO_CORPUS = "conformance/testdata/visual_style_zoo_corpus.json"
    private const val FAST_PATH_ALLOWLIST = "conformance/testdata/fast_path_bounds_allowlist.json"
    private const val MOBILE_GOLDEN = "conformance/testdata/mobile_layout_bounds_golden.json"
    private const val MOBILE_ALLOWLIST = "conformance/testdata/mobile_layout_bounds_allowlist.json"

    /** Width mismatches recorded per Tier B route in the JSON report. */
    private const val MAX_WIDTH_DIFFS = 40
    /** Per-node tolerance of the legacy Compose layout. */
    private const val LEGACY_PASS_THRESHOLD_DP = 1.0f
    /** Fast path vs standard tree, per edge: both lay out the same tree on the same engine. */
    private const val FAST_PATH_TOLERANCE_DP = 1.0f
    /** Android vs iOS structural containers (plan WS4.2). */
    private const val MOBILE_XW_TOLERANCE_DP = 1.0
    private const val MOBILE_YH_TOLERANCE_DP = 2.0
    /** The golden keeps two decimals; a re-measurement on the same platform must round-trip. */
    private const val GOLDEN_SELF_TOLERANCE_DP = 0.05

    // Measured with the app's design tokens and the shared test fonts (`useFonts(FontMode.TEST)`),
    // against the web reference drawn with the same fonts, and BUTTON / PICKER bounds read as the
    // border box they register. Raised from 139 / 191 / 24 / 300 / 119 / 207 / 312 (container Y /
    // H, leaf within / X / Y / W / H) when both sides drew the same font: the web reference had
    // drawn its system font, so most text-sized nodes differed by font metrics alone. Raised again
    // from 196 / 256 / 160 / 363 / 245 / 337 / 395 when text took CSS's fractional glyph advances
    // (`CssTextMotion`) and form fields their `.ae-input` / `.ae-select` box, and the unlabeled
    // switch stopped reserving M3's 48dp minimum height, and Compose text may break after a hard
    // hyphen as CSS does (`cssDisplayText`).
    private const val STANDARD_STRUCT_Y2_FLOOR = 206
    private const val STANDARD_STRUCT_H2_FLOOR = 254
    private const val STANDARD_LEAF_CAPTURED_FLOOR = 446
    private const val STANDARD_LEAF_WITHIN2_FLOOR = 229
    private const val STANDARD_LEAF_X2_FLOOR = 416
    private const val STANDARD_LEAF_Y2_FLOOR = 250
    private const val STANDARD_LEAF_W2_FLOOR = 398
    private const val STANDARD_LEAF_H2_FLOOR = 391
    private const val FAST_STRUCT_CAPTURED_FLOOR = 222
    private const val FAST_LEAF_CAPTURED_FLOOR = 359
    private const val FAST_ZOO_FLAT_NODES_FLOOR = 918
    private const val FAST_COMPARED_FLOOR = 2093
    private const val MOBILE_COMPARED_FLOOR = 379

    /** The standard-mode run, shared by both tests of one process. */
    /** The standard-mode run of each [FontMode], shared by the tests of one class run. */
    private val cachedStandardRuns = HashMap<String, CorpusRun>()

    private fun r2(v: Float): Double = (v * 100f).roundToInt() / 100.0

    private fun maxDelta(a: LayoutRect, b: LayoutRect): Float =
      max(
        max(abs(a.x - b.x), abs(a.y - b.y)),
        max(abs(a.width - b.width), abs(a.height - b.height)),
      )

    private fun maxArrayDelta(a: JSONArray, b: JSONArray): Double =
      (0 until 4).maxOf { abs(a.getDouble(it) - b.getDouble(it)) }

    /**
     * The runfile whose runfiles path is [rel] or ends with `/[rel]`, looked up in the runfiles
     * manifest.
     */
    private fun manifestRunfile(rel: String): File? {
      val srcDir = System.getenv("TEST_SRCDIR")
      val manifest =
        listOfNotNull(System.getenv("RUNFILES_DIR"), srcDir)
          .map { File(it, "MANIFEST") }
          .firstOrNull { it.isFile } ?: return null
      manifest.useLines { lines ->
        for (line in lines) {
          val fields = line.split(' ', limit = 2)
          if (fields[0] == rel || fields[0].endsWith("/$rel")) {
            val linked = srcDir?.let { File(it, fields[0]) }
            return linked?.takeIf { it.exists() } ?: fields.getOrNull(1)?.let(::File) ?: linked
          }
        }
      }
      return null
    }

    private fun findFixture(relativeSuffix: String): File? {
      val directCandidates =
        listOf(
          File(relativeSuffix),
          File("../$relativeSuffix"),
          File("../../$relativeSuffix"),
          File("../../../$relativeSuffix"),
        )
      for (candidate in directCandidates) {
        if (candidate.exists()) return candidate
      }
      manifestRunfile(relativeSuffix)
        ?.takeIf { it.exists() }
        ?.let {
          return it
        }
      val srcDir = System.getenv("TEST_SRCDIR") ?: return null
      val normalizedSuffix = relativeSuffix.replace('\\', '/')
      return File(srcDir).walkTopDown().firstOrNull { file ->
        file.isFile && file.path.replace('\\', '/').endsWith(normalizedSuffix)
      }
    }

    private fun readFixture(relativeSuffix: String): File {
      val f = findFixture(relativeSuffix)
      assertWithMessage("$relativeSuffix not found in runfiles").that(f).isNotNull()
      return f!!
    }

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }
}
