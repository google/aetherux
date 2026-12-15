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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux

import android.util.Log
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.FlatHostView
import com.google.aetherux.render.FlatOps
import com.google.aetherux.render.FlatScene
import com.google.aetherux.render.FlatSceneReplayer
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.upbFindById
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.math.roundToInt
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLog

/**
 * The flat host (FlatSceneReplayer, FlatHostView, FlatPlanAdapter) and its pixel parity with the
 * Compose holder.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryFlatHostTest : ComponentRegistryTestBase() {

  // --- Flat host (Phase 3): FlatSceneReplayer, FlatHostView, FlatPlanAdapter -----------------

  /** Encodes `core/src/flat_ops.rs` words: Float arguments as float bits, others as ints. */
  private class FlatOpList {
    private val words = ArrayList<Int>()

    fun op(code: Int, vararg args: Number) {
      words += ((args.size + 1) shl 16) or code
      for (a in args) words += if (a is Float) java.lang.Float.floatToRawIntBits(a) else a.toInt()
    }

    fun scene(w: Int, h: Int) =
      FlatScene(
        widthPx = w,
        heightPx = h,
        paintOps = words.toIntArray(),
        glyphRuns = IntArray(0),
        glyphIds = IntArray(0),
        glyphPositions = FloatArray(0),
        strings = arrayOfNulls(0),
        hitRegions = IntArray(0),
        a11yNodes = IntArray(0),
        hybridMounts = IntArray(0),
      )
  }

  private val flatRed = 0xFFFF0000.toInt()

  private val flatBlue = 0xFF0000FF.toInt()

  private val flatGreen = 0xFF00FF00.toInt()

  private val flatBlack = 0xFF000000.toInt()

  private fun drawFlat(scene: FlatScene, replayer: FlatSceneReplayer = FlatSceneReplayer()) =
    android.graphics.Bitmap.createBitmap(
        scene.widthPx,
        scene.heightPx,
        android.graphics.Bitmap.Config.ARGB_8888,
      )
      .also { replayer.draw(android.graphics.Canvas(it), scene) }

  @Test
  fun flatReplayerFillsRectsAndPerCornerRoundRects() {
    val ops = FlatOpList()
    ops.op(FlatOps.OP_DRAW_RECT, 0f, 0f, 50f, 50f, flatRed)
    // Only the bottom-right corner is rounded (radii order tl, tr, br, bl).
    ops.op(FlatOps.OP_DRAW_RRECT, 50f, 50f, 100f, 100f, 0f, 0f, 20f, 0f, flatBlue)
    val replayer = FlatSceneReplayer()
    val bmp = drawFlat(ops.scene(100, 100), replayer)
    assertThat(replayer.lastOpCount).isEqualTo(2)
    assertThat(bmp.getPixel(25, 25)).isEqualTo(flatRed)
    assertThat(bmp.getPixel(75, 25)).isEqualTo(0)
    assertThat(bmp.getPixel(51, 51)).isEqualTo(flatBlue)
    assertThat(bmp.getPixel(98, 51)).isEqualTo(flatBlue)
    assertThat(bmp.getPixel(51, 98)).isEqualTo(flatBlue)
    assertThat(android.graphics.Color.alpha(bmp.getPixel(98, 98))).isEqualTo(0)
  }

  @Test
  fun flatReplayerStrokesSolidAndDashedBordersInside() {
    fun border(style: Int) =
      FlatOpList()
        .apply {
          op(FlatOps.OP_DRAW_BORDER, 0f, 0f, 100f, 100f, 0f, 0f, 0f, 0f, 4f, flatBlack, style)
        }
        .scene(100, 100)
    val solid = drawFlat(border(FlatOps.BORDER_SOLID))
    // The 4px stroke lies inside the box: rows 0..3 are covered, the interior is not.
    assertThat((10 until 90).all { solid.getPixel(it, 2) == flatBlack }).isTrue()
    assertThat(android.graphics.Color.alpha(solid.getPixel(50, 6))).isEqualTo(0)
    assertThat(android.graphics.Color.alpha(solid.getPixel(50, 50))).isEqualTo(0)

    val dashed = drawFlat(border(FlatOps.BORDER_DASHED))
    val covered = (10 until 90).count { android.graphics.Color.alpha(dashed.getPixel(it, 2)) > 200 }
    // 12px on / 12px off: roughly half of the top edge is painted.
    assertThat(covered).isGreaterThan(20)
    assertThat(covered).isLessThan(60)
  }

  @Test
  fun flatReplayerAppliesClipAlphaAndTranslate() {
    val clip = FlatOpList()
    clip.op(FlatOps.OP_PUSH_CLIP_RRECT, 0f, 0f, 50f, 100f, 0f, 0f, 0f, 0f)
    clip.op(FlatOps.OP_DRAW_RECT, 0f, 0f, 100f, 100f, flatRed)
    clip.op(FlatOps.OP_POP_CLIP)
    clip.op(FlatOps.OP_DRAW_RECT, 90f, 0f, 100f, 10f, flatBlue)
    val clipped = drawFlat(clip.scene(100, 100))
    assertThat(clipped.getPixel(25, 50)).isEqualTo(flatRed)
    assertThat(clipped.getPixel(75, 50)).isEqualTo(0)
    // Drawn after the pop: no longer clipped.
    assertThat(clipped.getPixel(95, 5)).isEqualTo(flatBlue)

    val alpha = FlatOpList()
    alpha.op(FlatOps.OP_PUSH_ALPHA, 0f, 0f, 100f, 100f, 0.5f)
    alpha.op(FlatOps.OP_DRAW_RECT, 0f, 0f, 100f, 100f, flatBlack)
    alpha.op(FlatOps.OP_POP_ALPHA)
    val a = android.graphics.Color.alpha(drawFlat(alpha.scene(100, 100)).getPixel(50, 50))
    assertThat(a).isAtLeast(120)
    assertThat(a).isAtMost(135)

    val translate = FlatOpList()
    translate.op(FlatOps.OP_PUSH_TRANSLATE, 60f, 60f)
    translate.op(FlatOps.OP_DRAW_RECT, 0f, 0f, 20f, 20f, flatGreen)
    translate.op(FlatOps.OP_POP_TRANSLATE)
    translate.op(FlatOps.OP_DRAW_RECT, 0f, 0f, 10f, 10f, flatBlue)
    val moved = drawFlat(translate.scene(100, 100))
    assertThat(moved.getPixel(70, 70)).isEqualTo(flatGreen)
    assertThat(moved.getPixel(5, 5)).isEqualTo(flatBlue)
    assertThat(moved.getPixel(15, 15)).isEqualTo(0)
  }

  @Test
  fun flatReplayerRestoresUnbalancedSaves() {
    val ops = FlatOpList()
    ops.op(FlatOps.OP_PUSH_CLIP_RRECT, 0f, 0f, 10f, 10f, 0f, 0f, 0f, 0f)
    ops.op(FlatOps.OP_PUSH_TRANSLATE, 5f, 5f)
    val bmp = android.graphics.Bitmap.createBitmap(20, 20, android.graphics.Bitmap.Config.ARGB_8888)
    val canvas = android.graphics.Canvas(bmp)
    val before = canvas.saveCount
    FlatSceneReplayer().draw(canvas, ops.scene(20, 20))
    assertThat(canvas.saveCount).isEqualTo(before)
  }

  @Test
  fun flatReplayerPaintsLinearGradient() {
    val ops = FlatOpList()
    ops.op(
      FlatOps.OP_DRAW_GRADIENT,
      0f,
      0f,
      100f,
      100f, // rect
      0f,
      0f,
      0f,
      0f, // radii
      FlatOps.GRADIENT_LINEAR,
      0f,
      0f,
      100f,
      0f, // x0, y0, x1, y1
      2, // stops
      0f,
      flatRed,
      1f,
      flatBlue,
    )
    val bmp = drawFlat(ops.scene(100, 100))
    val left = bmp.getPixel(2, 50)
    val right = bmp.getPixel(97, 50)
    assertThat(android.graphics.Color.red(left)).isGreaterThan(200)
    assertThat(android.graphics.Color.blue(left)).isLessThan(50)
    assertThat(android.graphics.Color.blue(right)).isGreaterThan(200)
    assertThat(android.graphics.Color.red(right)).isLessThan(50)
  }

  /** The attached [FlatHostView] for adapter [position], or null. */
  private fun flatHostAt(
    flat: com.google.aetherux.render.FlatListState,
    position: Int,
  ): FlatHostView? =
    flat.attachedItemsForTest().firstOrNull { it.first == position }?.second as? FlatHostView

  /** The flat host counters, for failure messages. */
  private fun flatCountsMessage(flat: com.google.aetherux.render.FlatListState): String {
    val c = flat.flat
    val reasons =
      c.fallbackReasons.withIndex().filter { it.value > 0 }.map { "bit${it.index}=${it.value}" }
    return "flatBinds=${c.flatBinds} composeBinds=${c.composeBinds} sceneBuilds=${c.sceneBuilds} " +
      "memoHits=${c.memoHits} fallbacks=${c.fallbacks} reasons=$reasons noWidth=${c.noWidth} " +
      "noHybridContent=${c.noHybridContent} downgradedSkips=${c.downgradedSkips} " +
      "modes=${flat.modeCounts.toList()} attached=${flat.attachedItemsForTest().map { it.second.javaClass.simpleName }}"
  }

  @Test
  fun flatHostBindsSceneSizedToContentWidth() {
    val scrollId = "flat_host_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          render(paddedPage(scrollId, rows = 40, rowHeightDp = 0f))
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val host = flatHostAt(flat, 0)
          assertWithMessage(flatCountsMessage(flat)).that(host).isNotNull()
          val scene = host!!.scene!!
          val list = host.parent as android.view.View
          // Built at the list's content width; the view is exactly the scene's size.
          assertThat(scene.widthPx).isEqualTo(list.width - list.paddingLeft - list.paddingRight)
          assertThat(host.width).isEqualTo(scene.widthPx)
          assertThat(host.height).isEqualTo(scene.heightPx)
          // An unsized text row: its text height, with glyphs.
          assertThat(scene.heightPx).isGreaterThan(0)
          assertThat(scene.glyphIds).isNotEmpty()
          assertThat(flat.flat.sceneBuilds).isGreaterThan(0)
          assertThat(flat.flat.fallbacks).isEqualTo(0)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostFallsBackToComposeForUnflattenableItem() {
    val scrollId = "flat_fallback_${System.nanoTime()}"
    val input =
      uiNode("${scrollId}_input", NodeType.NODE_TYPE_INPUT) {
        it.putComponentProps("placeholder", lit("Search"))
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          render(paddedPage(scrollId, rows = 40, rowHeightDp = 0f, leadingChildren = listOf(input)))
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val items = flat.attachedItemsForTest().toMap()
          assertThat(items[0]).isNotNull()
          assertThat(items[0]).isNotInstanceOf(FlatHostView::class.java)
          assertThat(items[1]).isInstanceOf(FlatHostView::class.java)
          assertThat(flat.flat.composeBinds).isAtLeast(1)
          assertThat(flat.flat.flatBinds).isAtLeast(1)
          // The input is still a real Compose text field.
          composeTestRule.onNode(hasSetTextAction()).assertExists()
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatCanvasListsKeepsShortMultiComposeStaticPageOnLazyColumn() {
    val scrollId = "flat_multi_compose_${System.nanoTime()}"
    val input1 =
      uiNode("${scrollId}_input1", NodeType.NODE_TYPE_INPUT) {
        it.putComponentProps("placeholder", lit("First input"))
      }
    val input2 =
      uiNode("${scrollId}_input2", NodeType.NODE_TYPE_INPUT) {
        it.putComponentProps("placeholder", lit("Second input"))
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          render(
            paddedPage(
              scrollId,
              rows = 10,
              rowHeightDp = 0f,
              leadingChildren = listOf(input1, input2),
            )
          )
          val target = ScrollRegistry.getNodeScrollTarget(scrollId)
          assertThat(target).isNotNull()
          assertThat(target!!.flatListState).isNull()
          assertThat(target.lazyListState).isNotNull()
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostSubRowScrollSkipsRedundantPrefetchAndSyncsRangeTransitions() {
    val scrollId = "flat_scroll_sync_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          render(paddedPage(scrollId, rows = 80, rowHeightDp = 0f))
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val adapter = flat.view!!.adapter as com.google.aetherux.render.FlatPlanAdapter
          val pf = adapter.prefetcherForTest!!
          val latch1 = java.util.concurrent.CountDownLatch(1)
          pf.postForTest { latch1.countDown() }
          latch1.await(2, java.util.concurrent.TimeUnit.SECONDS)

          val initialFirst = flat.firstVisibleIndex
          val initialLast = flat.lastVisibleIndex
          val initialCalls = pf.calls
          assertThat(initialFirst).isEqualTo(0)
          assertThat(flat.canScrollForward).isTrue()
          assertThat(flat.canScrollBackward).isFalse()

          // The first scroll widens the window from INITIAL_AHEAD to AHEAD, even sub-row.
          composeTestRule.runOnUiThread { flat.scrollBy(2f) }
          val latchWiden = java.util.concurrent.CountDownLatch(1)
          pf.postForTest { latchWiden.countDown() }
          latchWiden.await(2, java.util.concurrent.TimeUnit.SECONDS)
          assertThat(flat.firstVisibleIndex).isEqualTo(initialFirst)
          assertThat(pf.calls).isGreaterThan(initialCalls)
          val widenedCalls = pf.calls

          // A later sub-row scroll of 2px keeps visible item bounds unchanged and skips prefetch.
          composeTestRule.runOnUiThread { flat.scrollBy(2f) }
          val latch2 = java.util.concurrent.CountDownLatch(1)
          pf.postForTest { latch2.countDown() }
          latch2.await(2, java.util.concurrent.TimeUnit.SECONDS)
          assertThat(flat.firstVisibleIndex).isEqualTo(initialFirst)
          assertThat(flat.lastVisibleIndex).isEqualTo(initialLast)
          assertThat(pf.calls).isEqualTo(widenedCalls)
          assertThat(flat.canScrollBackward).isTrue()

          // Scrolling across multiple rows advances visible bounds and triggers a fresh prefetch.
          composeTestRule.runOnUiThread { flat.scrollBy(400f) }
          val latch3 = java.util.concurrent.CountDownLatch(1)
          pf.postForTest { latch3.countDown() }
          latch3.await(2, java.util.concurrent.TimeUnit.SECONDS)
          assertThat(flat.firstVisibleIndex).isGreaterThan(initialFirst)
          assertThat(flat.lastVisibleIndex).isGreaterThan(initialLast)
          assertThat(pf.calls).isGreaterThan(initialCalls)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun directFlatRecyclerViewBindsViewportWithoutComposeWrapper() {
    val scrollId = "direct_rv_${System.nanoTime()}"
    val page = paddedPage(scrollId, rows = 40, rowHeightDp = 0f)
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(viewportState, stateStore, page)
      composeTestRule.runOnUiThread {
        val context = RuntimeEnvironment.getApplication()
        val rv = com.google.aetherux.render.FlatRecyclerView(context)
        assertThat(rv.isNestedScrollingEnabled).isFalse()
        rv.bindViewport(viewportState, stateStore, scrollId)
        rv.measure(
          android.view.View.MeasureSpec.makeMeasureSpec(
            1080,
            android.view.View.MeasureSpec.EXACTLY,
          ),
          android.view.View.MeasureSpec.makeMeasureSpec(1920, android.view.View.MeasureSpec.EXACTLY),
        )
        rv.layout(0, 0, 1080, 1920)
        assertThat(rv.state.totalItems).isEqualTo(40)
        assertThat(rv.state.flat.flatBinds).isGreaterThan(0)
        assertThat(rv.state.flat.composeBinds).isEqualTo(0)
        rv.scrollBy(0, 200)
        assertThat(rv.state.canScrollBackward).isTrue()
        rv.release()
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatScreenViewDrawsRootFlatAndMountsSizedListAsRecyclerView() {
    val scrollId = "flat_screen_${System.nanoTime()}"
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(viewportState, stateStore, headerAndSizedList(scrollId, rows = 40))
      composeTestRule.runOnUiThread {
        val context = RuntimeEnvironment.getApplication()
        val view = com.google.aetherux.render.FlatScreenView(context)
        view.bindViewport(viewportState, stateStore)
        measureAndLayout(view)
        assertThat(view.lastFallbackReasons).isEqualTo(0)
        assertThat(view.isFlat).isTrue()
        val host = view.flatHostForTest!!
        val scene = host.scene!!
        assertThat(scene.hybridMountCount).isEqualTo(1)
        val density = context.resources.displayMetrics.density
        assertThat(scene.mountHeight(0)).isWithin(1f).of(400f * density)
        assertThat(scene.mountY(0)).isGreaterThan(0f)
        val list = host.mountView(0) as com.google.aetherux.render.FlatRecyclerView
        assertThat(list.measuredHeight).isEqualTo(scene.mountHeight(0).roundToInt())
        assertThat(list.state.totalItems).isEqualTo(40)
        assertThat(list.state.flat.flatBinds).isGreaterThan(0)
        assertThat(view.measuredHeight).isEqualTo(scene.heightPx)
        view.release()
        assertThat(view.childCount).isEqualTo(0)
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatScreenViewReleaseSkipsTheMountedListsRecyclePass() {
    val scrollId = "flat_screen_release_${System.nanoTime()}"
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(viewportState, stateStore, headerAndSizedList(scrollId, rows = 40))
      composeTestRule.runOnUiThread {
        val context = RuntimeEnvironment.getApplication()
        val view = com.google.aetherux.render.FlatScreenView(context)
        view.bindViewport(viewportState, stateStore)
        measureAndLayout(view)
        val list =
          view.flatHostForTest!!.mountView(0) as com.google.aetherux.render.FlatRecyclerView
        assertThat(list.childCount).isGreaterThan(0)
        val holders = (0 until list.childCount).map { list.getChildAt(it) }
        // Bound rows keep a copied scene, never a native one: nothing native to free per holder.
        for (row in holders) {
          val scene = (row as? com.google.aetherux.render.FlatHostView)?.scene ?: continue
          assertThat(scene.nativePtr).isEqualTo(0L)
        }
        val adapter = list.adapter as com.google.aetherux.render.FlatPlanAdapter
        var recycled = 0
        list.addRecyclerListener { recycled++ }

        // Never attached here, as a list torn down with its screen is already detached.
        view.release()

        assertThat(recycled).isEqualTo(0)
        assertThat(view.childCount).isEqualTo(0)
        assertThat(adapter.prefetcherForTest).isNull()

        // A released list can still be bound again: it drops the released adapter first.
        list.bindViewport(viewportState, stateStore, scrollId)
        assertThat(list.adapter).isNotSameInstanceAs(adapter)
        assertThat(recycled).isAtLeast(holders.size)
        measureAndLayout(list)
        assertThat(list.state.totalItems).isEqualTo(40)
        list.release()
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatScreenViewFallsBackToComposeForAComposeRoot() {
    val scrollId = "flat_screen_fb_${System.nanoTime()}"
    val dialog = uiNode("${scrollId}_dialog", NodeType.NODE_TYPE_DIALOG)
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(
        viewportState,
        stateStore,
        headerAndSizedList(scrollId, rows = 5, extra = listOf(dialog)),
      )
      composeTestRule.runOnUiThread {
        val view = com.google.aetherux.render.FlatScreenView(RuntimeEnvironment.getApplication())
        view.bindViewport(viewportState, stateStore)
        measureAndLayout(view)
        assertThat(view.isFlat).isFalse()
        assertThat(view.lastFallbackReasons).isNotEqualTo(0)
        assertThat(view.flatHostForTest).isNull()
        assertThat(view.childCount).isEqualTo(1)
        assertThat(view.getChildAt(0))
          .isInstanceOf(androidx.compose.ui.platform.ComposeView::class.java)
        view.release()
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  /**
   * A screen whose root is itself a `100%` x `100%` vertical ScrollView (the shape of a feed
   * screen), with no container around it: [paddedPage] of 40 rows.
   */
  private fun scrollViewRoot(scrollId: String, virtualized: Boolean) =
    paddedPage(scrollId, rows = 40, rowHeightDp = 0f) {
      it.setScrollVirtualized(virtualized)
      it.setLayoutStyle(
        verticalStyle()
          .setWidth(com.google.aetherux.protocol.DimensionValue.newBuilder().setPercentage(1f))
          .setHeight(com.google.aetherux.protocol.DimensionValue.newBuilder().setPercentage(1f))
      )
    }

  @Test
  fun flatScreenViewMountsAVirtualizedScrollViewRootAsARecyclerViewFillingTheView() {
    val scrollId = "flat_root_lazy_${System.nanoTime()}"
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(viewportState, stateStore, scrollViewRoot(scrollId, virtualized = true))
      composeTestRule.runOnUiThread {
        val view = com.google.aetherux.render.FlatScreenView(RuntimeEnvironment.getApplication())
        view.bindViewport(viewportState, stateStore)
        measureAndLayout(view)
        assertThat(view.lastFallbackReasons).isEqualTo(0)
        assertThat(view.isFlat).isTrue()
        assertThat(view.fallbackForTest).isNull()
        val list = view.rootScrollMountForTest as com.google.aetherux.render.FlatRecyclerView
        assertThat(view.childCount).isEqualTo(1)
        // It fills the view, as a full-size container would lay the 100% x 100% list out.
        assertThat(list.measuredWidth).isEqualTo(1080)
        assertThat(list.measuredHeight).isEqualTo(1920)
        assertThat(view.measuredHeight).isEqualTo(1920)
        assertThat(list.state.totalItems).isEqualTo(40)
        // Its visible rows are bound as flat scenes.
        assertThat(list.state.flat.flatBinds).isGreaterThan(0)
        // A remeasure keeps the same list.
        measureAndLayout(view)
        assertThat(view.rootScrollMountForTest).isSameInstanceAs(list)
        view.release()
        assertThat(view.childCount).isEqualTo(0)
        assertThat(view.rootScrollMountForTest).isNull()
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatScreenViewMountsAnEagerScrollViewRootAsAFlatScrollView() {
    val scrollId = "flat_root_eager_${System.nanoTime()}"
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(viewportState, stateStore, scrollViewRoot(scrollId, virtualized = false))
      composeTestRule.runOnUiThread {
        val view = com.google.aetherux.render.FlatScreenView(RuntimeEnvironment.getApplication())
        view.bindViewport(viewportState, stateStore)
        measureAndLayout(view)
        assertThat(view.lastFallbackReasons).isEqualTo(0)
        assertThat(view.isFlat).isTrue()
        assertThat(view.fallbackForTest).isNull()
        val scrollView = view.rootScrollMountForTest as com.google.aetherux.render.FlatScrollView
        assertThat(scrollView.measuredHeight).isEqualTo(1920)
        assertThat(scrollView.eagerItemCount).isEqualTo(40)
        view.release()
        assertThat(view.childCount).isEqualTo(0)
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatScreenViewColdBootMountsAScrollViewRootWithItsPrebuiltList() {
    val scrollId = "flat_root_boot_${System.nanoTime()}"
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("flat_root_boot")
        .setRoot(scrollViewRoot(scrollId, virtualized = true))
        .build()
    val linked = TestLinker.linked(screen)
    com.google.aetherux.render.FlatScreenView.ensureColdBootThreadStarted()
    val view = com.google.aetherux.render.FlatScreenView(composeTestRule.activity)
    val finished = java.util.concurrent.CountDownLatch(1)
    val (vs, store) =
      view.mountSerializedLayout(
        screenBytes = linked,
        prewarmWidthPx = 1080,
        forceAsyncColdBoot = true,
        onAsyncFinish = { finished.countDown() },
      )
    try {
      val startNs = System.nanoTime()
      while (finished.count > 0 && System.nanoTime() - startNs < 5_000_000_000L) {
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        Thread.sleep(5)
      }
      Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      assertThat(finished.count).isEqualTo(0L)
      // Mounted when the boot applied, before any measure, with no scene build.
      assertThat(view.isFlat).isTrue()
      assertThat(view.sceneBuilds).isEqualTo(0)
      val list = view.rootScrollMountForTest as com.google.aetherux.render.FlatRecyclerView
      measureAndLayout(view)
      assertThat(view.rootScrollMountForTest).isSameInstanceAs(list)
      assertThat(view.fallbackForTest).isNull()
      assertThat(list.measuredHeight).isEqualTo(1920)
      assertThat(list.state.totalItems).isEqualTo(40)
      assertThat(list.state.flat.flatBinds).isGreaterThan(0)
      view.release()
    } finally {
      vs.close()
      store.close()
    }
  }

  @Test
  fun flatScreenViewFallbackComposesInAPlainActivityAndIsLoggedOnce() {
    val scrollId = "flat_screen_plain_${System.nanoTime()}"
    val dialog = uiNode("${scrollId}_dialog", NodeType.NODE_TYPE_DIALOG)
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    try {
      applyTestScreen(
        viewportState,
        stateStore,
        headerAndSizedList(scrollId, rows = 5, extra = listOf(dialog)),
      )
      composeTestRule.runOnUiThread {
        ShadowLog.clear()
        // Not a ComponentActivity: nothing in its window provides a ViewTreeLifecycleOwner.
        val activity =
          org.robolectric.Robolectric.buildActivity(android.app.Activity::class.java).setup().get()

        // Attached first: the fallback is created (and attached) by the measure pass.
        val attached = com.google.aetherux.render.FlatScreenView(activity)
        attached.bindViewport(viewportState, stateStore)
        activity.setContentView(attached)
        assertThat(attached.hasViewTreeOwnersForTest).isFalse()
        measureAndLayout(attached)
        measureAndLayout(attached)
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        assertThat(attached.isFlat).isFalse()
        val fallback = attached.fallbackForTest!!
        assertThat(fallback.isAttachedToWindow).isTrue()
        // It composed: its AndroidComposeView is in place.
        assertThat(fallback.childCount).isEqualTo(1)
        assertThat(attached.hasViewTreeOwnersForTest).isTrue()
        assertThat(attached.ownedLifecycleStateForTest).isEqualTo("RESUMED")
        val logged =
          ShadowLog.getLogsForTag("AetherUX").filter { it.msg.contains("Compose fallback") }
        assertThat(logged).hasSize(1)
        assertThat(logged[0].type).isEqualTo(Log.WARN)
        assertThat(logged[0].msg).contains("cause=scene_build")

        // Measured before it is attached: the owners are installed when it attaches.
        val detached = com.google.aetherux.render.FlatScreenView(activity)
        detached.bindViewport(viewportState, stateStore)
        measureAndLayout(detached)
        assertThat(detached.fallbackForTest).isNotNull()
        assertThat(detached.ownedLifecycleStateForTest).isNull()
        activity.setContentView(detached)
        measureAndLayout(detached)
        Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        assertThat(detached.fallbackForTest!!.childCount).isEqualTo(1)
        assertThat(detached.ownedLifecycleStateForTest).isEqualTo("RESUMED")

        // Detached, the owner stops; released, it is destroyed and uninstalled.
        assertThat(attached.isAttachedToWindow).isFalse()
        assertThat(attached.ownedLifecycleStateForTest).isEqualTo("CREATED")
        attached.release()
        assertThat(attached.ownedLifecycleStateForTest).isNull()
        assertThat(attached.hasViewTreeOwnersForTest).isFalse()
        detached.release()
      }
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun flatHostTapRunsTheNodeActions() {
    val scrollId = "flat_tap_${System.nanoTime()}"
    val row =
      uiNode("${scrollId}_tap", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Tap me")
        // Unsized: size-constrained text is left to Compose by the scene builder.
        it.addActions(typedSetState("onTap", "flat_tapped", "yes"))
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val store =
            render(paddedPage(scrollId, rows = 40, rowHeightDp = 0f, leadingChildren = listOf(row)))
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val host = flatHostAt(flat, 0)!!
          val scene = host.scene!!
          assertThat(scene.hitRegionCount).isAtLeast(1)
          val i = scene.hitRegionCount - 1
          val x = (scene.hitLeft(i) + scene.hitRight(i)) / 2f
          val y = (scene.hitTop(i) + scene.hitBottom(i)) / 2f
          var clicked = 0L
          composeTestRule.runOnUiThread {
            host.clickObserver = { clicked = it }
            val t = android.os.SystemClock.uptimeMillis()
            val down =
              android.view.MotionEvent.obtain(t, t, android.view.MotionEvent.ACTION_DOWN, x, y, 0)
            val up =
              android.view.MotionEvent.obtain(
                t,
                t + 40,
                android.view.MotionEvent.ACTION_UP,
                x,
                y,
                0,
              )
            host.dispatchTouchEvent(down)
            host.dispatchTouchEvent(up)
            down.recycle()
            up.recycle()
          }
          composeTestRule.waitForIdle()
          assertThat(clicked).isEqualTo(scene.hitHandle(i))
          assertThat(store.getState("flat_tapped")).isEqualTo("yes")
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostTapOnAStyledRunRunsTheRunAction() {
    val scrollId = "flat_run_${System.nanoTime()}"
    val row =
      uiNode("${scrollId}_text", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("tap here now")
        it.addStyledRuns(
          com.google.aetherux.protocol.StyledRun.newBuilder()
            .setStartIndex(4)
            .setLength(4)
            .addActions(typedSetState("onTap", "run_tapped", "yes"))
        )
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val store =
            render(paddedPage(scrollId, rows = 40, rowHeightDp = 0f, leadingChildren = listOf(row)))
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          // Run actions no longer keep the text off the flat canvas.
          val host = flatHostAt(flat, 0)!!
          val scene = host.scene!!
          val i =
            (0 until scene.hitRegionCount).single {
              (scene.hitFlags(it) and com.google.aetherux.render.FlatScene.HIT_FLAG_RUN_ACTIONS) !=
                0
            }
          val y = (scene.hitTop(i) + scene.hitBottom(i)) / 2f
          fun tap(x: Float) = composeTestRule.runOnUiThread {
            val t = android.os.SystemClock.uptimeMillis()
            val down =
              android.view.MotionEvent.obtain(t, t, android.view.MotionEvent.ACTION_DOWN, x, y, 0)
            val up =
              android.view.MotionEvent.obtain(
                t,
                t + 40,
                android.view.MotionEvent.ACTION_UP,
                x,
                y,
                0,
              )
            host.dispatchTouchEvent(down)
            host.dispatchTouchEvent(up)
            down.recycle()
            up.recycle()
          }
          // "tap": no run there.
          tap(scene.hitLeft(i) + 1f)
          composeTestRule.waitForIdle()
          assertThat(store.getState("run_tapped")).isNull()
          // The "e" of "here" (glyph 5; positions are relative to the text origin).
          tap(scene.hitLeft(i) + scene.glyphPositions[2 * 5] + 1f)
          composeTestRule.waitForIdle()
          assertThat(store.getState("run_tapped")).isEqualTo("yes")
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostRebindsItemInPlaceOnDataUpdate() {
    val scrollId = "flat_data_${System.nanoTime()}"
    val bindingExpr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("flat_headline"))
        .build()
    val bound =
      uiNode("${scrollId}_bound", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Hi")
        it.addStateBindings(
          com.google.aetherux.protocol.StateBinding.newBuilder().setKey("value").setAst(bindingExpr)
        )
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          val viewportState = AetherHostState()
          stateStore.setState("flat_headline", "Hi")
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(scrollId, rows = 40, rowHeightDp = 0f, leadingChildren = listOf(bound)),
          )
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val before = flatHostAt(flat, 0)!!.scene!!
          val rebinds = flat.flat.dataUpdateRebinds

          composeTestRule.runOnUiThread {
            stateStore.setState("flat_headline", "Hello there, wider headline")
            viewportState.applyDataUpdate(mapOf("flat_headline" to "Hello there, wider headline"))
          }
          composeTestRule.waitForIdle()
          val after = flatHostAt(flat, 0)!!.scene!!
          assertThat(flat.flat.dataUpdateRebinds).isGreaterThan(rebinds)
          assertThat(after).isNotSameInstanceAs(before)
          assertThat(after.glyphIds.size).isGreaterThan(before.glyphIds.size)
          // Only the edited item was rebound: the list was not reset.
          assertThat(flat.updates.removed).isEqualTo(0)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostMountsHybridLeafAtItsRect() {
    val scrollId = "flat_hybrid_${System.nanoTime()}"
    val card =
      uiNode("${scrollId}_card", NodeType.NODE_TYPE_STACK) { stack ->
        // A row: the list plan splits an undecorated vertical STACK into one item per child.
        stack.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setGap(dpValue(8f))
        )
        stack.addChildren(
          uiNode("${scrollId}_title", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Media") }
        )
        stack.addChildren(
          uiNode("${scrollId}_native", NodeType.NODE_TYPE_CANVAS) {
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(dpValue(40f))
                .setHeight(dpValue(40f))
            )
          }
        )
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          val viewportState = AetherHostState()
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(scrollId, rows = 40, rowHeightDp = 0f, leadingChildren = listOf(card)),
          )
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          val vp = viewportState.getRawHandle()
          val names =
            mapOf(
              upbFindById(vp, "${scrollId}_card").handle to "card",
              upbFindById(vp, "${scrollId}_title").handle to "title",
              upbFindById(vp, "${scrollId}_native").handle to "canvas",
            )
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val dump =
            flat.attachedItemsForTest().take(4).map { (pos, v) ->
              val h = v as? FlatHostView
              val item = h?.params?.item
              "$pos:${names[item] ?: item}:${h?.scene?.heightPx}:${h?.scene?.hybridMountCount}"
            }
          val host = flatHostAt(flat, 0)
          assertWithMessage("${flatCountsMessage(flat)} items=$dump").that(host).isNotNull()
          // The card is one item: its title and canvas are laid out and painted together.
          assertWithMessage("items=$dump").that(names[host!!.params!!.item]).isEqualTo("card")
          val scene = host.scene!!
          assertWithMessage("items=$dump").that(scene.hybridMountCount).isEqualTo(1)
          val mount = host.mountView(0)!!
          assertThat(mount.left).isEqualTo(scene.mountX(0).roundToInt())
          assertThat(mount.top).isEqualTo(scene.mountY(0).roundToInt())
          assertThat(mount.width).isEqualTo(scene.mountWidth(0).roundToInt())
          assertThat(mount.height).isEqualTo(scene.mountHeight(0).roundToInt())
          // 40dp at xxhdpi, right of the title and the 8dp gap; the row is as tall as the canvas.
          assertThat(mount.width).isEqualTo(120)
          assertThat(mount.left).isGreaterThan(24)
          assertThat(scene.heightPx).isEqualTo(120)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostDispatchesImpressionsAndClicksOffUiThreadAndDeduplicatesSameItemRebind() {
    val scrollId = "flat_telemetry_${System.nanoTime()}"
    val impressions = java.util.concurrent.CopyOnWriteArrayList<Pair<String, Map<String, String>>>()
    val clicks = java.util.concurrent.CopyOnWriteArrayList<Pair<String, Map<String, String>>>()
    val impressionThreads = java.util.concurrent.CopyOnWriteArrayList<String>()
    val clickThreads = java.util.concurrent.CopyOnWriteArrayList<String>()

    val adapter =
      object : com.google.aetherux.adapter.TelemetryAdapter {
        override fun onElementImpression(elementId: String, metadata: Map<String, String>) {
          impressionThreads.add(Thread.currentThread().name)
          impressions.add(elementId to metadata)
        }

        override fun onElementClick(elementId: String, metadata: Map<String, String>) {
          clickThreads.add(Thread.currentThread().name)
          clicks.add(elementId to metadata)
        }

        override fun onRenderStart(surfaceId: String) {}

        override fun onRenderComplete(surfaceId: String, durationMs: Long, success: Boolean) {}
      }

    val bindingExpr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(
          com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("telemetry_title")
        )
        .build()

    val card =
      uiNode("${scrollId}_card", NodeType.NODE_TYPE_STACK) { stack ->
        stack.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setGap(dpValue(8f))
        )
        stack.setTrackingId("ve_card_1")
        stack.setTrackingType("feed_card")
        stack.setTrackingDescription("Primary card")
        stack.addChildren(
          uiNode("${scrollId}_title", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Initial title")
            it.putComponentProps("ve", lit("ve_title_2"))
            it.addStateBindings(
              com.google.aetherux.protocol.StateBinding.newBuilder()
                .setKey("value")
                .setAst(bindingExpr)
            )
          }
        )
        stack.addChildren(
          uiNode("${scrollId}_btn", NodeType.NODE_TYPE_BUTTON) { btn ->
            btn.setTrackingId("ve_btn_3")
            btn.setTrackingType("cta_button")
            btn.addActions(typedSetState("onTap", "btn_clicked", "yes"))
            btn.addChildren(
              uiNode("${scrollId}_btn_lbl", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Tap") }
            )
          }
        )
      }

    com.google.aetherux.adapter.Telemetry.register(adapter)
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          val viewportState = AetherHostState()
          stateStore.setState("telemetry_title", "Initial title")
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(scrollId, rows = 40, rowHeightDp = 0f, leadingChildren = listOf(card)),
          )
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          com.google.aetherux.adapter.Telemetry.flushForTest()

          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val host = flatHostAt(flat, 0)
          assertWithMessage(flatCountsMessage(flat)).that(host).isNotNull()

          // Impressions fired in pre-order on the background `aether-telemetry` thread.
          assertThat(impressions.map { it.first })
            .containsExactly("${scrollId}_card", "${scrollId}_title", "${scrollId}_btn")
            .inOrder()
          // Each carries its place in the logging hierarchy: the nearest logged ancestor and the
          // index among that ancestor's logged children (the top-level card is index 0).
          val cardId = "${scrollId}_card"
          assertThat(impressions[0].second)
            .containsExactlyEntriesIn(
              mapOf(
                "ve" to "ve_card_1",
                "trackingType" to "feed_card",
                "trackingDescription" to "Primary card",
                "siblingIndex" to "0",
              )
            )
          assertThat(impressions[1].second)
            .containsExactlyEntriesIn(
              mapOf("ve" to "ve_title_2", "parentElementId" to cardId, "siblingIndex" to "0")
            )
          val buttonMetadata =
            mapOf(
              "ve" to "ve_btn_3",
              "trackingType" to "cta_button",
              "parentElementId" to cardId,
              "siblingIndex" to "1",
            )
          assertThat(impressions[2].second).containsExactlyEntriesIn(buttonMetadata)
          assertThat(impressionThreads).isNotEmpty()
          assertThat(impressionThreads.all { it == "aether-telemetry" }).isTrue()

          // Same-item in-place data update rebinds the scene without re-firing impressions.
          composeTestRule.runOnUiThread {
            stateStore.setState("telemetry_title", "Updated title")
            viewportState.applyDataUpdate(mapOf("telemetry_title" to "Updated title"))
          }
          composeTestRule.waitForIdle()
          com.google.aetherux.adapter.Telemetry.flushForTest()
          assertThat(impressions).hasSize(3)

          // Tapping the logged button dispatches click telemetry on the background thread.
          val scene = host!!.scene!!
          assertThat(scene.hitRegionCount).isAtLeast(1)
          val hitIdx = scene.hitRegionCount - 1
          val x = (scene.hitLeft(hitIdx) + scene.hitRight(hitIdx)) / 2f
          val y = (scene.hitTop(hitIdx) + scene.hitBottom(hitIdx)) / 2f
          composeTestRule.runOnUiThread {
            val t = android.os.SystemClock.uptimeMillis()
            val down =
              android.view.MotionEvent.obtain(t, t, android.view.MotionEvent.ACTION_DOWN, x, y, 0)
            val up =
              android.view.MotionEvent.obtain(
                t,
                t + 40,
                android.view.MotionEvent.ACTION_UP,
                x,
                y,
                0,
              )
            host.dispatchTouchEvent(down)
            host.dispatchTouchEvent(up)
            down.recycle()
            up.recycle()
          }
          composeTestRule.waitForIdle()
          com.google.aetherux.adapter.Telemetry.flushForTest()
          assertThat(stateStore.getState("btn_clicked")).isEqualTo("yes")
          assertThat(clicks.map { it.first }).containsExactly("${scrollId}_btn")
          assertThat(clicks[0].second).containsExactlyEntriesIn(buttonMetadata)
          assertThat(clickThreads.all { it == "aether-telemetry" }).isTrue()

          // Unbinding and re-binding the item logs a fresh impression.
          val prevParams = host.params!!
          val prevScene = host.scene!!
          composeTestRule.runOnUiThread {
            host.unbind()
            host.bind(prevScene, prevParams, null)
          }
          com.google.aetherux.adapter.Telemetry.flushForTest()
          assertThat(impressions).hasSize(6)
        } finally {
          com.google.aetherux.adapter.Telemetry.clearForTest()
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostRecyclesHybridMountsAcrossUnbindAndRebind() {
    val scrollId = "flat_hybrid_pool_${System.nanoTime()}"
    fun hybridCard(index: Int, leaves: Int) =
      uiNode("${scrollId}_card_$index", NodeType.NODE_TYPE_STACK) { stack ->
        stack.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setGap(dpValue(4f))
        )
        stack.addChildren(
          uiNode("${scrollId}_title_$index", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Card $index")
          }
        )
        for (l in 0 until leaves) {
          stack.addChildren(
            uiNode("${scrollId}_canvas_${index}_$l", NodeType.NODE_TYPE_CANVAS) {
              it.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(32f))
                  .setHeight(dpValue(32f))
              )
            }
          )
        }
      }

    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          val viewportState = AetherHostState()
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(
              scrollId,
              rows = 40,
              rowHeightDp = 0f,
              leadingChildren = listOf(hybridCard(0, 1), hybridCard(1, 1)),
            ),
          )
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val adapter = flat.view!!.adapter as com.google.aetherux.render.FlatPlanAdapter
          val host0 = flatHostAt(flat, 0)!!
          val host1 = flatHostAt(flat, 1)!!
          assertThat(host0.childCount).isEqualTo(1)
          assertThat(host1.childCount).isEqualTo(1)
          assertThat(adapter.hybridPool.createdCount).isEqualTo(2)
          assertThat(adapter.hybridPool.pooledCount).isEqualTo(0)

          // Recycling host0 via onRecycled keeps its ComposeView attached in place so rebinding
          // to another 1-leaf scene reuses the same attached child view without pool churn.
          val child0 = host0.getChildAt(0)
          val params0 = host0.params!!
          val scene0 = host0.scene!!
          composeTestRule.runOnUiThread {
            host0.onRecycled()
            assertThat(host0.childCount).isEqualTo(1)
            assertThat(adapter.hybridPool.pooledCount).isEqualTo(0)
            host0.bind(scene0, params0, null)
          }
          assertThat(host0.getChildAt(0)).isSameInstanceAs(child0)
          assertThat(adapter.hybridPool.createdCount).isEqualTo(2)

          // Explicitly unbinding host0 returns its ComposeView to the pool and detaches it.
          composeTestRule.runOnUiThread { host0.unbind() }
          assertThat(host0.childCount).isEqualTo(0)
          assertThat(adapter.hybridPool.pooledCount).isEqualTo(1)

          // Rebinding host0 reuses the pooled ComposeView without creating a new one.
          composeTestRule.runOnUiThread { host0.bind(scene0, params0, null) }
          assertThat(host0.childCount).isEqualTo(1)
          assertThat(adapter.hybridPool.createdCount).isEqualTo(2)
          assertThat(adapter.hybridPool.pooledCount).isEqualTo(0)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostSkipsSceneBuildForStaticComposeItemAndCachesRuntimeDowngrade() {
    val scrollId = "flat_shortcircuit_${System.nanoTime()}"
    val staticComposeInput =
      uiNode("${scrollId}_input", NodeType.NODE_TYPE_INPUT) {
        it.putComponentProps("placeholder", lit("Static compose"))
      }
    // A row containing a height-only Video leaf: statically FLAT_HYBRID, but at layout time in a
    // horizontal row its width is 0, triggering a runtime downgrade (`FLAT_REASON_HYBRID_UNSIZED |
    // SCENE_FALLBACK_LAYOUT`).
    val runtimeDowngradeRow =
      uiNode("${scrollId}_bad_hybrid", NodeType.NODE_TYPE_STACK) { row ->
        row.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
        )
        row.addChildren(
          uiNode("${scrollId}_video_zero_w", NodeType.NODE_TYPE_VIDEO) {
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(60f))
            )
          }
        )
      }
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          val viewportState = AetherHostState()
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(
              scrollId,
              rows = 40,
              rowHeightDp = 0f,
              leadingChildren = listOf(staticComposeInput, runtimeDowngradeRow),
            ),
          )
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          // Item 0 (INPUT) is statically COMPOSE and skipped without calling nativeBuildFlatScene.
          assertThat(flat.flat.staticComposeSkips).isAtLeast(1)
          // Item 1 (unsized hybrid in row) attempted 1 build, downgraded in Rust, and rendered via
          // Compose.
          val vp = viewportState.getRawHandle()
          val badHandle = upbFindById(vp, "${scrollId}_bad_hybrid").handle
          assertThat(
              com.google.aetherux.render.FlatSceneBridge.nativeGetFlatDowngraded(vp, badHandle)
            )
            .isNotEqualTo(0)

          // Refreshing the adapter's Kotlin memo re-queries item 1 and hits `downgradedSkips`
          // without rebuilding the scene in Rust.
          val buildsBefore = flat.flat.sceneBuilds
          composeTestRule.runOnUiThread {
            (flat.view?.adapter as? com.google.aetherux.render.FlatPlanAdapter)?.refreshFlatItems(
              force = true
            )
          }
          composeTestRule.waitForIdle()
          assertThat(flat.flat.downgradedSkips).isAtLeast(1)
          // Pure text rows hit the native scene cache on refresh, while item 0 and item 1 skip
          // nativeBuildFlatScene altogether.
          assertThat(flat.flat.staticComposeSkips).isAtLeast(2)
          assertThat(flat.flat.sceneBuilds).isAtLeast(buildsBefore)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun flatHostMountsSizedInputControlsAsHybridAndTogglesState() {
    val scrollId = "flat_hybrid_controls_${System.nanoTime()}"
    val switchKey = "${scrollId}_switch_state"
    val hybridControlCard =
      uiNode("${scrollId}_card_0", NodeType.NODE_TYPE_STACK) { row ->
        row.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setGap(dpValue(8f))
        )
        row.addChildren(
          uiNode("${scrollId}_label_0", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Enable notifications")
          }
        )
        row.addChildren(
          uiNode("${scrollId}_switch_0", NodeType.NODE_TYPE_SWITCH) {
            it.setInputStateKey(switchKey)
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(dpValue(52f))
                .setHeight(dpValue(32f))
            )
          }
        )
      }

    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          stateStore.setState(switchKey, "false")
          val viewportState = AetherHostState()
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(
              scrollId,
              rows = 40,
              rowHeightDp = 0f,
              leadingChildren = listOf(hybridControlCard),
            ),
          )
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val adapter = flat.view!!.adapter as com.google.aetherux.render.FlatPlanAdapter
          val host0 = flatHostAt(flat, 0)
          assertThat(host0).isNotNull()
          assertThat(host0!!.childCount).isEqualTo(1)
          assertThat(adapter.hybridPool.createdCount).isEqualTo(1)
          assertThat(flat.flat.flatBinds).isAtLeast(1)
          assertThat(flat.flat.composeBinds).isEqualTo(0)

          composeTestRule.onNode(isToggleable()).performClick()
          composeTestRule.waitForIdle()
          assertThat(stateStore.getState(switchKey)).isEqualTo("true")
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  // --- Flat host pixel parity: Compose holder vs FlatHostView --------------------------------

  private fun argbColor(argb: Long) =
    com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(argb.toInt()).build()

  private fun allRadius(dp: Float) =
    com.google.aetherux.protocol.BorderRadiusInfo.newBuilder()
      .setTopLeft(dpValue(dp))
      .setTopRight(dpValue(dp))
      .setBottomLeft(dpValue(dp))
      .setBottomRight(dpValue(dp))

  private fun allPadding(dp: Float) =
    com.google.aetherux.protocol.EdgeInsets.newBuilder()
      .setTop(dpValue(dp))
      .setBottom(dpValue(dp))
      .setLeft(dpValue(dp))
      .setRight(dpValue(dp))

  /** The parity cases: one list item each, in order. */
  private fun parityItems(prefix: String): List<Pair<String, com.google.aetherux.protocol.UINode>> {
    fun text(id: String, value: String) =
      uiNode("${prefix}_${id}_text", NodeType.NODE_TYPE_TEXT) { it.setTextValue(value) }
    return listOf(
      "card" to
        uiNode("${prefix}_card", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(
            verticalStyle()
              .setBackgroundColor(argbColor(0xFFEEF2FF))
              .setRadius(allRadius(12f))
              .setPadding(allPadding(12f))
          )
          it.addChildren(text("card", "Card title"))
        },
      "dashed" to
        uiNode("${prefix}_dashed", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(
            verticalStyle()
              .setBorder(
                com.google.aetherux.protocol.BorderSide.newBuilder()
                  .setWidth(2f)
                  .setStyle(com.google.aetherux.protocol.BorderStyle.BORDER_STYLE_DASHED)
                  .setColor(argbColor(0xFF334155))
              )
              .setRadius(allRadius(8f))
              .setPadding(allPadding(12f))
          )
          it.addChildren(text("dashed", "Dashed"))
        },
      "shadow" to
        uiNode("${prefix}_shadow", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(
            verticalStyle()
              .setHeight(dpValue(48f))
              .setBackgroundColor(argbColor(0xFFFFFFFF))
              .setRadius(allRadius(8f))
              .addBoxShadows(
                com.google.aetherux.protocol.BoxShadowInfo.newBuilder()
                  .setOffsetY(dpValue(2f))
                  .setBlurRadius(dpValue(6f))
                  .setColor(argbColor(0x40000000))
              )
          )
        },
      "gradient" to
        uiNode("${prefix}_gradient", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(
            verticalStyle()
              .setHeight(dpValue(48f))
              .setRadius(allRadius(8f))
              .setBackgroundGradient(
                com.google.aetherux.protocol.GradientInfo.newBuilder()
                  .setKind(com.google.aetherux.protocol.GradientKind.GRADIENT_KIND_LINEAR)
                  .setAngleDeg(90f)
                  .addStops(
                    com.google.aetherux.protocol.GradientStop.newBuilder()
                      .setColor(argbColor(0xFFEF4444))
                      .setOffset(0f)
                  )
                  .addStops(
                    com.google.aetherux.protocol.GradientStop.newBuilder()
                      .setColor(argbColor(0xFF3B82F6))
                      .setOffset(1f)
                  )
              )
          )
        },
      "opacity" to
        uiNode("${prefix}_opacity", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(
            verticalStyle()
              .setOpacity(0.5f)
              .setBackgroundColor(argbColor(0xFF0EA5E9))
              .setPadding(allPadding(12f))
          )
          it.addChildren(text("opacity", "Faded"))
        },
      "progress" to
        uiNode("${prefix}_progress", NodeType.NODE_TYPE_PROGRESS) { it.setProgressValue(0.4) },
      "button" to
        uiNode("${prefix}_button", NodeType.NODE_TYPE_BUTTON) {
          it.addChildren(text("button", "Follow"))
        },
      // Never loads in Robolectric: both paths draw the loading placeholder. Wrapped in a STACK
      // as in real cards (an IMAGE item root takes the item's fill modifiers in Compose).
      "image" to
        uiNode("${prefix}_image_card", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(verticalStyle())
          it.addChildren(
            uiNode("${prefix}_image", NodeType.NODE_TYPE_IMAGE) { img ->
              img.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(80f))
                  .setHeight(dpValue(45f))
              )
              img.setUrl("https://example.com/parity_thumb.png")
            }
          )
        },
      "padded" to
        uiNode("${prefix}_padded", NodeType.NODE_TYPE_TEXT) {
          it.setTextValue("Padded")
          it.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setPadding(allPadding(12f))
              .setBackgroundColor(argbColor(0xFFFDE68A))
          )
        },
    )
  }

  /** [view] drawn over white into a bitmap of its own size. */
  private fun snapshot(view: android.view.View): android.graphics.Bitmap {
    // A flat host takes its item's top gap as a margin; a Compose holder as padding inside it.
    val top = (view.layoutParams as? android.view.ViewGroup.MarginLayoutParams)?.topMargin ?: 0
    val bmp =
      android.graphics.Bitmap.createBitmap(
        maxOf(view.width, 1),
        maxOf(top + view.height, 1),
        android.graphics.Bitmap.Config.ARGB_8888,
      )
    val canvas = android.graphics.Canvas(bmp)
    canvas.drawColor(android.graphics.Color.WHITE)
    canvas.translate(0f, top.toFloat())
    view.draw(canvas)
    return bmp
  }

  /** Writes both renderings of each case to the test's undeclared outputs, when set. */
  private fun saveParityShots(
    names: List<String>,
    compose: Map<Int, android.graphics.Bitmap>,
    flat: Map<Int, android.graphics.Bitmap>,
  ) {
    val dir = System.getenv("TEST_UNDECLARED_OUTPUTS_DIR") ?: return
    for ((i, name) in names.withIndex()) {
      for ((tag, bmp) in listOf("compose" to compose[i], "flat" to flat[i])) {
        bmp ?: continue
        java.io.FileOutputStream(java.io.File(dir, "parity_${name}_$tag.png")).use {
          bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
        }
      }
    }
  }

  /** Per-case comparison: max channel difference and the share of pixels above [tolerance]. */
  private class ParityResult(
    val name: String,
    val composeSize: String,
    val flatSize: String,
    val maxDiff: Int,
    val differing: Double,
  ) {
    override fun toString() =
      "$name compose=$composeSize flat=$flatSize maxDiff=$maxDiff differing=${"%.4f".format(differing)}"
  }

  private fun compare(
    name: String,
    a: android.graphics.Bitmap,
    b: android.graphics.Bitmap,
    tolerance: Int,
  ): ParityResult {
    val w = minOf(a.width, b.width)
    val h = minOf(a.height, b.height)
    var max = 0
    var over = 0
    for (y in 0 until h) {
      for (x in 0 until w) {
        val p = a.getPixel(x, y)
        val q = b.getPixel(x, y)
        val d =
          maxOf(
            kotlin.math.abs(android.graphics.Color.red(p) - android.graphics.Color.red(q)),
            kotlin.math.abs(android.graphics.Color.green(p) - android.graphics.Color.green(q)),
            kotlin.math.abs(android.graphics.Color.blue(p) - android.graphics.Color.blue(q)),
          )
        if (d > max) max = d
        if (d > tolerance) over++
      }
    }
    // Size mismatches count as fully differing area.
    val total = maxOf(a.width, b.width) * maxOf(a.height, b.height)
    val extra = total - w * h
    return ParityResult(
      name,
      "${a.width}x${a.height}",
      "${b.width}x${b.height}",
      if (extra > 0) 255 else max,
      (over + extra).toDouble() / maxOf(total, 1),
    )
  }

  @Test
  @Config(sdk = [35], qualifiers = "w360dp-h1400dp-xxhdpi")
  fun flatHostPixelParityWithComposeHolder() {
    val scrollId = "flat_parity_${System.nanoTime()}"
    val items = parityItems(scrollId)
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          render(
            paddedPage(
              scrollId,
              rows = 8,
              rowHeightDp = 0f,
              leadingChildren = items.map { it.second },
            )
          )
          val flat = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          val flatShots = HashMap<Int, android.graphics.Bitmap>()
          val kinds = HashMap<Int, String>()
          composeTestRule.runOnIdle {
            for ((pos, v) in flat.attachedItemsForTest()) {
              if (pos < items.size) {
                kinds[pos] = v.javaClass.simpleName
                if (v is FlatHostView) flatShots[pos] = snapshot(v)
              }
            }
          }
          composeTestRule.runOnIdle { flat.setForceComposeForTest(true) }
          composeTestRule.waitForIdle()
          val composeShots = HashMap<Int, android.graphics.Bitmap>()
          composeTestRule.runOnIdle {
            for ((pos, v) in flat.attachedItemsForTest()) {
              if (pos < items.size && v !is FlatHostView) composeShots[pos] = snapshot(v)
            }
          }
          composeTestRule.runOnIdle { flat.setForceComposeForTest(false) }

          val tolerance = PARITY_TOLERANCE
          val results =
            items.indices.mapNotNull { i ->
              val f = flatShots[i]
              val c = composeShots[i]
              if (f == null || c == null) return@mapNotNull null
              if (items[i].first == "image" && c.width == f.width && c.height == f.height) {
                // Compare the 80x45 dp image rect at the item's bottom-left. Under Robolectric the
                // Compose IMAGE placeholder paints past its own bounds over the whole item (open
                // finding, Compose side); the flat host draws it inside the rect.
                val d = c.width / 328f // w360dp page minus 2 x 16 dp padding.
                val (w, h) = (80f * d).toInt() to (45f * d).toInt()
                val crop = { b: android.graphics.Bitmap ->
                  android.graphics.Bitmap.createBitmap(b, 0, b.height - h, w, h)
                }
                return@mapNotNull compare("image", crop(c), crop(f), tolerance)
              }
              compare(items[i].first, c, f, tolerance)
            }
          val report =
            "kinds=$kinds\n" +
              results.joinToString("\n") +
              "\n" +
              "missing=${items.indices.filter { flatShots[it] == null || composeShots[it] == null }.map { items[it].first }}"
          System.err.println("FLAT_PARITY\n$report")
          saveParityShots(items.map { it.first }, composeShots, flatShots)
          // Every case is drawn flat and through Compose.
          assertWithMessage(report).that(results).hasSize(items.size)
          for (r in results) {
            assertWithMessage(report).that(r.composeSize).isEqualTo(r.flatSize)
            assertWithMessage(report).that(r.differing).isLessThan(PARITY_MAX_DIFFERING)
          }
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  @Test
  fun reusedEagerScrollViewStartsAtTopForNewScreen() {
    assertReusedScrollViewStartsAtTop(lazy = false)
  }

  @Test
  @Suppress("EXPERIMENTAL_API_USAGE")
  fun flatImagePrefetcherEnforcesConcurrencyDedupCacheHysteresisBackoffAndRelease() {
    var nowMs = 1_000L
    val cached = HashSet<String>(listOf("https://example.com/cached.png"))
    val started = ArrayList<String>()
    val cancelled = ArrayList<String>()
    val gates = HashMap<String, kotlinx.coroutines.CompletableDeferred<Boolean>>()
    val scope =
      kotlinx.coroutines.CoroutineScope(
        kotlinx.coroutines.SupervisorJob() + kotlinx.coroutines.Dispatchers.Unconfined
      )
    val prefetcher =
      com.google.aetherux.render.FlatImagePrefetcher(
        isCached = { cached.contains(it) },
        loader = { url ->
          started.add(url)
          val gate = kotlinx.coroutines.CompletableDeferred<Boolean>()
          gates[url] = gate
          try {
            gate.await()
          } catch (e: kotlinx.coroutines.CancellationException) {
            cancelled.add(url)
            throw e
          }
        },
        maxConcurrent = 2,
        hysteresisWindows = 2,
        failedTtlMs = 60_000L,
        clockMs = { nowMs },
        scope = scope,
      )

    // URL filtering & NUL decoding helpers.
    assertThat(com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl("https://a/1"))
      .isTrue()
    assertThat(com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl("http://a/1"))
      .isTrue()
    assertThat(com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl("/rel/1.png"))
      .isTrue()
    assertThat(
        com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl("//cdn.example/1.png")
      )
      .isFalse()
    assertThat(com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl("asset://a"))
      .isTrue()
    assertThat(
        com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl(
          "data:image/png;base64,AA"
        )
      )
      .isFalse()
    assertThat(com.google.aetherux.render.FlatImagePrefetcher.isPrefetchableImageUrl("")).isFalse()
    assertThat(
        com.google.aetherux.render.FlatImagePrefetcher.decodeNulUrls(
          "\u0000https://a/1\u0000\u0000asset://b\u0000".toByteArray()
        )
      )
      .containsExactly("https://a/1", "asset://b")
      .inOrder()
    assertThat(com.google.aetherux.render.FlatImagePrefetcher.decodeNulUrls(null)).isEmpty()

    // Window 1: skips cached, dedups duplicates, skips data:, caps concurrency at 2.
    prefetcher.beginWindow(1)
    prefetcher.enqueue(
      1,
      listOf(
        "https://example.com/cached.png",
        "data:image/png;base64,AA",
        "https://example.com/1.png",
        "https://example.com/1.png",
        "https://example.com/2.png",
        "https://example.com/3.png",
      ),
    )
    assertThat(started)
      .containsExactly("https://example.com/1.png", "https://example.com/2.png")
      .inOrder()
    // Stale generation is ignored.
    prefetcher.enqueue(0, listOf("https://example.com/stale.png"))
    prefetcher.finishWindow(1)

    // Window 2 omits 1.png (miss 1 -> stays alive) and 3.png (queued -> dropped immediately).
    prefetcher.beginWindow(2)
    prefetcher.enqueue(2, listOf("https://example.com/2.png"))
    prefetcher.finishWindow(2)
    assertThat(cancelled).isEmpty()

    // Window 3 omits 1.png again (miss 2 -> cancelled, NOT recorded as failed) and queues 4.png,
    // which drains into the freed slot immediately.
    prefetcher.beginWindow(3)
    prefetcher.enqueue(3, listOf("https://example.com/2.png", "https://example.com/4.png"))
    prefetcher.finishWindow(3)
    assertThat(cancelled).containsExactly("https://example.com/1.png")
    // 3.png was dropped when window 2 started, so freeing a slot launches 4.png instead.
    assertThat(started).doesNotContain("https://example.com/3.png")
    assertThat(started).contains("https://example.com/4.png")

    // Window 4 confirms cancelled 1.png is eligible again (starts as soon as 4.png completes).
    prefetcher.beginWindow(4)
    prefetcher.enqueue(4, listOf("https://example.com/1.png"))
    gates.getValue("https://example.com/4.png").complete(true)
    assertThat(started.count { it == "https://example.com/1.png" }).isEqualTo(2)

    // Failure backoff: 2.png fails at t=1_000, skipped at t=60_999, retried at t=61_000.
    gates.getValue("https://example.com/2.png").complete(false)
    nowMs = 60_999L
    prefetcher.beginWindow(5)
    prefetcher.enqueue(5, listOf("https://example.com/2.png"))
    assertThat(started.count { it == "https://example.com/2.png" }).isEqualTo(1)
    nowMs = 61_000L
    prefetcher.beginWindow(6)
    prefetcher.enqueue(6, listOf("https://example.com/2.png"))
    assertThat(started.count { it == "https://example.com/2.png" }).isEqualTo(2)

    // allowRemote=false allows only asset:// URLs.
    prefetcher.beginWindow(7)
    prefetcher.enqueue(
      7,
      listOf("https://example.com/blocked.png", "asset://local.png"),
      allowRemote = false,
    )
    gates.getValue("https://example.com/1.png").complete(true)
    assertThat(started).contains("asset://local.png")
    assertThat(started).doesNotContain("https://example.com/blocked.png")

    // release() cancels all remaining active jobs.
    prefetcher.release()
    assertThat(cancelled).contains("https://example.com/2.png")
    assertThat(cancelled).contains("asset://local.png")
  }

  @Test
  fun flatImagePrefetcherDrainsPendingWhenCancelledBeforeCoroutineStarts() {
    val queued = ArrayDeque<Runnable>()
    val manualDispatcher =
      object : kotlinx.coroutines.CoroutineDispatcher() {
        override fun dispatch(context: kotlin.coroutines.CoroutineContext, block: Runnable) {
          queued.addLast(block)
        }
      }
    val started = ArrayList<String>()
    val prefetcher =
      com.google.aetherux.render.FlatImagePrefetcher(
        isCached = { false },
        loader = { url ->
          started.add(url)
          true
        },
        maxConcurrent = 1,
        hysteresisWindows = 1,
        scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.SupervisorJob() + manualDispatcher),
      )

    // Enqueue 1.png (dispatched but NOT yet started) and 2.png (queued in pending).
    prefetcher.beginWindow(1)
    prefetcher.enqueue(1, listOf("https://example.com/1.png", "https://example.com/2.png"))
    assertThat(queued).hasSize(1)

    // Window 2 keeps only 2.png; 1.png is cancelled before its coroutine body ever runs.
    // finishWindow must immediately drain 2.png without waiting for 1.png's finally block.
    prefetcher.beginWindow(2)
    prefetcher.enqueue(2, listOf("https://example.com/2.png"))
    prefetcher.finishWindow(2)

    while (queued.isNotEmpty()) {
      queued.removeFirst().run()
    }
    assertThat(started).containsExactly("https://example.com/2.png")
    prefetcher.release()
  }
}
