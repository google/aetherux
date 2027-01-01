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

import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.sp
import com.google.aetherux.protocol.MediaPreload
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.CROSS_ORIGIN_MODE_ANONYMOUS
import com.google.aetherux.render.CROSS_ORIGIN_MODE_USE_CREDENTIALS
import com.google.aetherux.render.Canvas2DFramePacing
import com.google.aetherux.render.FETCH_PRIORITY_HIGH
import com.google.aetherux.render.FETCH_PRIORITY_LOW
import com.google.aetherux.render.FLAT_MODE_COMPOSE
import com.google.aetherux.render.FLAT_MODE_PURE
import com.google.aetherux.render.FlatItemUpdates
import com.google.aetherux.render.FlatItems
import com.google.aetherux.render.ImageFetchPolicy
import com.google.aetherux.render.ImageFetchPriority
import com.google.aetherux.render.LazyScrollPlan
import com.google.aetherux.render.LazySiblingContentTypes
import com.google.aetherux.render.LinkRelations
import com.google.aetherux.render.MediaPrewarm
import com.google.aetherux.render.PREFETCH_HEAVY_ITEM_NODES
import com.google.aetherux.render.PREFETCH_LIGHT_ITEM_NODES
import com.google.aetherux.render.PREFETCH_MAX_AHEAD
import com.google.aetherux.render.PREFETCH_MIN_AHEAD
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.REFERRER_POLICY_NO_REFERRER
import com.google.aetherux.render.REFERRER_POLICY_NO_REFERRER_WHEN_DOWNGRADE
import com.google.aetherux.render.REFERRER_POLICY_ORIGIN
import com.google.aetherux.render.REFERRER_POLICY_ORIGIN_WHEN_CROSS_ORIGIN
import com.google.aetherux.render.REFERRER_POLICY_SAME_ORIGIN
import com.google.aetherux.render.REFERRER_POLICY_STRICT_ORIGIN
import com.google.aetherux.render.REFERRER_POLICY_STRICT_ORIGIN_WHEN_CROSS_ORIGIN
import com.google.aetherux.render.REFERRER_POLICY_UNSAFE_URL
import com.google.aetherux.render.REFERRER_POLICY_UNSPECIFIED
import com.google.aetherux.render.ReferrerPolicies
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ResolvedCanvasActions
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.buttonContentTextStyle
import com.google.aetherux.render.child
import com.google.aetherux.render.citeSourceTarget
import com.google.aetherux.render.clearUpbTreeNodeCaches
import com.google.aetherux.render.dispatchFlatItemDiff
import com.google.aetherux.render.embedParamsScript
import com.google.aetherux.render.findProtoAction
import com.google.aetherux.render.overscanWindowPx
import com.google.aetherux.render.resolveCanvasActions
import com.google.aetherux.render.upbRoot
import com.google.aetherux.render.videoShowsPosterUntilPlay
import com.google.aetherux.render.weightedPrefetchAheadFraction
import com.google.common.truth.Truth.assertThat
import kotlinx.coroutines.launch
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Media first-mount cost, lazy-by-default vertical scroll views and the flat canvas list host. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryMediaAndScrollTest : ComponentRegistryTestBase() {

  // --- MEDIA FIRST-MOUNT COST ---------------------------------------------------

  @Test
  fun videoShowsPosterUntilPlayTruthTable() {
    // Autoplay always creates the player.
    assertThat(videoShowsPosterUntilPlay(poster = "p.png", autoPlay = true, preloadNone = true))
      .isFalse()
    assertThat(videoShowsPosterUntilPlay(poster = "", autoPlay = true, preloadNone = true))
      .isFalse()
    assertThat(videoShowsPosterUntilPlay(poster = "p.png", autoPlay = true, preloadNone = false))
      .isFalse()
    assertThat(videoShowsPosterUntilPlay(poster = "", autoPlay = true, preloadNone = false))
      .isFalse()
    // Without autoplay, a poster or preload=none defers the player.
    assertThat(videoShowsPosterUntilPlay(poster = "p.png", autoPlay = false, preloadNone = true))
      .isTrue()
    assertThat(videoShowsPosterUntilPlay(poster = "", autoPlay = false, preloadNone = true))
      .isTrue()
    assertThat(videoShowsPosterUntilPlay(poster = "p.png", autoPlay = false, preloadNone = false))
      .isTrue()
    // Neither: the player is created immediately.
    assertThat(videoShowsPosterUntilPlay(poster = "", autoPlay = false, preloadNone = false))
      .isFalse()
  }

  @Test
  fun videoFacadeDrawsPlayAffordanceUntilTapped() {
    render(
      uiNode("vid", NodeType.NODE_TYPE_VIDEO) {
        it.setMediaPreload(MediaPreload.MEDIA_PRELOAD_NONE)
        it.setMediaControlsVisible(true)
      }
    )
    composeTestRule.onNode(hasText("▶")).assertExists()
    composeTestRule.onNode(hasClickAction()).performClick()
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("▶")).assertDoesNotExist()
    composeTestRule.onNode(hasClickAction()).assertDoesNotExist()
  }

  @Test
  fun videoFacadeHasNoPlayAffordanceWithoutControls() {
    render(
      uiNode("vid_nc", NodeType.NODE_TYPE_VIDEO) {
        it.setMediaPreload(MediaPreload.MEDIA_PRELOAD_NONE)
        it.setMediaControlsVisible(false)
      }
    )
    composeTestRule.onNode(hasText("▶")).assertDoesNotExist()
    composeTestRule.onNode(hasClickAction()).assertExists()
  }

  @Test
  fun videoFacadeRendersPosterViaImageRegistryKey() {
    render(
      uiNode("vid_poster", NodeType.NODE_TYPE_VIDEO) {
        it.setUrl("https://vjs.zencdn.net/v/oceans.mp4")
        it.setMediaPoster("https://vjs.zencdn.net/v/oceans.png")
        it.setImageAlt("Oceans video poster")
        it.setMediaControlsVisible(true)
      }
    )
    composeTestRule.onNode(hasContentDescription("Oceans video poster")).assertExists()
    composeTestRule.onNode(hasText("▶")).assertExists()
  }

  @Test
  fun wrapSrcDocHtmlAddsStandardsModeAndFullHeightResetForFragments() {
    val fragment = "<div style='height:100%;background:#1e293b;'><h3>Hello</h3></div>"
    val wrapped = com.google.aetherux.render.wrapSrcDocHtml(fragment)
    assertThat(wrapped).startsWith("<!DOCTYPE html><html><head>")
    assertThat(wrapped).contains("html,body{margin:0;padding:0;width:100%;height:100%;}")
    assertThat(wrapped).contains("body>*:only-child{min-height:100%;height:auto!important;")
    assertThat(wrapped).endsWith("<body>$fragment</body></html>")

    val fullDoc = "<!DOCTYPE html><html><body><p>Already full</p></body></html>"
    assertThat(com.google.aetherux.render.wrapSrcDocHtml(fullDoc)).isEqualTo(fullDoc)
  }

  @Test
  fun kindsInTreeFindsWebAndMediaNodes() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_BOX) {
        it.addChildren(
          uiNode("col", NodeType.NODE_TYPE_BOX) { c ->
            c.addChildren(uiNode("web", NodeType.NODE_TYPE_HTML) { h -> h.setHtmlSource("<p/>") })
          }
        )
        it.addChildren(uiNode("vid", NodeType.NODE_TYPE_VIDEO))
      }
    assertThat(kindsOf(root)).containsExactly(MediaPrewarm.Kind.WEB, MediaPrewarm.Kind.MEDIA)
  }

  @Test
  fun kindsInTreeIsEmptyWithoutWebOrMedia() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_BOX) {
        it.addChildren(uiNode("t", NodeType.NODE_TYPE_TEXT) { t -> t.setTextValue("hi") })
      }
    assertThat(kindsOf(root)).isEmpty()
    assertThat(MediaPrewarm.kindsInTree(0L)).isEmpty()
  }

  @Test
  fun prewarmStartsEachKindOncePerProcess() {
    val context = RuntimeEnvironment.getApplication()
    MediaPrewarm.resetForTest()
    try {
      MediaPrewarm.prewarm(context, setOf(MediaPrewarm.Kind.WEB))
      assertThat(MediaPrewarm.requestedKindsForTest()).containsExactly(MediaPrewarm.Kind.WEB)
      MediaPrewarm.prewarm(context, setOf(MediaPrewarm.Kind.WEB, MediaPrewarm.Kind.MEDIA))
      MediaPrewarm.prewarm(context, setOf(MediaPrewarm.Kind.WEB, MediaPrewarm.Kind.MEDIA))
      assertThat(MediaPrewarm.requestedKindsForTest())
        .containsExactly(MediaPrewarm.Kind.WEB, MediaPrewarm.Kind.MEDIA)
      assertThat(MediaPrewarm.startCountForTest(MediaPrewarm.Kind.WEB)).isEqualTo(1)
      assertThat(MediaPrewarm.startCountForTest(MediaPrewarm.Kind.MEDIA)).isEqualTo(1)
    } finally {
      MediaPrewarm.resetForTest()
    }
  }

  @Test
  fun prewarmIfNeededWarmsOnlyWhatTheTreeNeeds() {
    val context = RuntimeEnvironment.getApplication()
    MediaPrewarm.resetForTest()
    try {
      val viewportState = AetherHostState()
      applyTestScreen(
        viewportState,
        StateStore(),
        uiNode("root", NodeType.NODE_TYPE_BOX) {
          it.addChildren(uiNode("vid", NodeType.NODE_TYPE_VIDEO))
        },
      )
      MediaPrewarm.prewarmIfNeeded(context, viewportState.getRawHandle())
      MediaPrewarm.prewarmIfNeeded(context, viewportState.getRawHandle())
      assertThat(MediaPrewarm.requestedKindsForTest()).containsExactly(MediaPrewarm.Kind.MEDIA)
      assertThat(MediaPrewarm.startCountForTest(MediaPrewarm.Kind.MEDIA)).isEqualTo(1)
    } finally {
      MediaPrewarm.resetForTest()
    }
  }

  @Test
  fun findProtoActionSkipsProtoDeserializationWhenTriggerDoesNotMatch() {
    clearUpbTreeNodeCaches()
    val viewportState = AetherHostState()
    applyTestScreen(
      viewportState,
      StateStore(),
      uiNode("btn", NodeType.NODE_TYPE_BUTTON) {
        it.addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onTap")
            .addCommands(
              com.google.aetherux.protocol.Command.newBuilder()
                .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
                .setSetStateParams(
                  com.google.aetherux.protocol.SetStateParams.newBuilder()
                    .setKey("clicked")
                    .setValue(lit("true"))
                )
            )
        )
      },
    )
    val vp = viewportState.getRawHandle()
    val root = upbRoot(vp)
    assertThat(root.isValid).isTrue()

    // Non-matching triggers return null without parsing/caching the full UINode proto.
    assertThat(root.findProtoAction(vp, "onAppear", viewportState = viewportState)).isNull()
    assertThat(
        root.findProtoAction(vp, "onDoubleTap", "onLongPress", viewportState = viewportState)
      )
      .isNull()
    assertThat(viewportState.cachedNodeProtos.size).isEqualTo(0)

    // Matching trigger parses and caches the UINode proto.
    val tapAction =
      root.findProtoAction(vp, "onTap", "onPress", "onClick", viewportState = viewportState)
    assertThat(tapAction).isNotNull()
    assertThat(tapAction!!.trigger).isEqualTo("onTap")
    assertThat(viewportState.cachedNodeProtos.size).isEqualTo(1)
  }

  @Test
  fun scrollRegistryIdForIsStableAndPerViewportIsolated() {
    val vpA = AetherHostState()
    val vpB = AetherHostState()
    val idA = ScrollRegistry.idFor(vpA)
    val idB = ScrollRegistry.idFor(vpB)
    assertThat(idA).isNotEmpty()
    assertThat(idA).isEqualTo(ScrollRegistry.idFor(vpA))
    assertThat(idA).isNotEqualTo(idB)
    assertThat(ScrollRegistry.idFor(null)).isEmpty()

    ScrollRegistry.registerCoordinate(idA, "target", 42f)
    assertThat(ScrollRegistry.getCoordinate(idA, "target")).isEqualTo(42f)
    assertThat(ScrollRegistry.getCoordinate(idB, "target")).isNull()

    vpA.close()
    assertThat(ScrollRegistry.getCoordinate(idA, "target")).isNull()
    vpB.close()
  }

  @Test
  fun resolveCanvasActionsSkipsNonCanvasTriggersAndResolvesCanvasTriggersInSinglePass() {
    clearUpbTreeNodeCaches()
    val viewportState = AetherHostState()
    applyTestScreen(
      viewportState,
      StateStore(),
      uiNode("root", NodeType.NODE_TYPE_STACK) { root ->
        root.addChildren(
          uiNode("inp", NodeType.NODE_TYPE_INPUT) {
            it.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onChange")
                .setScriptPayload("/* change */")
            )
          }
        )
        root.addChildren(
          uiNode("card", NodeType.NODE_TYPE_BOX) {
            it.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onAppear")
                .setScriptPayload("/* appear */")
            )
            it.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onClick")
                .setScriptPayload("/* click */")
            )
            it.addActions(
              com.google.aetherux.protocol.Action.newBuilder()
                .setTrigger("onDrop")
                .setScriptPayload("/* drop */")
            )
          }
        )
      },
    )
    val vp = viewportState.getRawHandle()
    val root = upbRoot(vp)
    val inputNode = root.child(vp, 0)
    val cardNode = root.child(vp, 1)

    // Non-canvas trigger ("onChange") returns EMPTY without parsing/caching the UINode proto.
    val inputCanvasActions = inputNode.resolveCanvasActions(vp, viewportState)
    assertThat(inputCanvasActions).isSameInstanceAs(ResolvedCanvasActions.EMPTY)
    assertThat(viewportState.cachedNodeProtos.size).isEqualTo(0)

    // Canvas triggers ("onAppear", "onClick", "onDrop") are resolved in a single pass.
    val cardCanvasActions = cardNode.resolveCanvasActions(vp, viewportState)
    assertThat(cardCanvasActions.onAppear?.trigger).isEqualTo("onAppear")
    assertThat(cardCanvasActions.onTap?.trigger).isEqualTo("onClick")
    assertThat(cardCanvasActions.hasDrop).isTrue()
    assertThat(cardCanvasActions.onDoubleTap).isNull()
    assertThat(viewportState.cachedNodeProtos.size).isEqualTo(1)
    viewportState.close()
  }

  @Test
  fun virtualizedScrollViewFlattensDirectEachChildren() {
    val scrollId = "virt_scroll_${System.nanoTime()}"
    render(
      uiNode(scrollId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setScrollVirtualized(true)
        sv.addChildren(
          uiNode("each_repeater", NodeType.NODE_TYPE_EACH) { each ->
            each.addChildren(
              uiNode("each_item_0", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Flattened Item 0") }
            )
            each.addChildren(
              uiNode("each_item_1", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Flattened Item 1") }
            )
          }
        )
      }
    )
    composeTestRule.waitForIdle()
    val registered = ScrollRegistry.getNodeScrollTarget(scrollId)
    assertThat(registered).isNotNull()
    assertThat(registered?.lazyListState).isNotNull()
    // Both flattened items from the direct Each child are registered directly in the LazyColumn
    assertThat(registered?.lazyListState?.layoutInfo?.totalItemsCount).isEqualTo(2)
    ScrollRegistry.unregisterNodeScrollTarget(scrollId)
  }

  /**
   * A repeater has no box of its own (CSS `display: contents`): its rows are the parent stack's
   * children, so the stack's gap goes between them, as on web.
   */
  @Test
  fun stackGapAppliesBetweenRepeaterRows() {
    val row = { id: String, text: String ->
      uiNode(id, NodeType.NODE_TYPE_TEXT) {
        it.setTextValue(text)
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(20f))
        )
      }
    }
    render(
      uiNode("gap_stack", NodeType.NODE_TYPE_STACK) { stack ->
        stack.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
            .setGap(dpValue(12f))
        )
        stack.addChildren(
          uiNode("gap_each", NodeType.NODE_TYPE_EACH) { each ->
            each.addChildren(row("gap_row_0", "Repeated A"))
            each.addChildren(row("gap_row_1", "Repeated B"))
          }
        )
      }
    )
    composeTestRule.waitForIdle()
    val first = composeTestRule.onNodeWithText("Repeated A").getBoundsInRoot()
    val second = composeTestRule.onNodeWithText("Repeated B").getBoundsInRoot()
    assertThat((second.top - first.bottom).value).isWithin(0.5f).of(12f)
  }

  @Test
  fun lazyScrollByDefaultUnwrapsPageStackAndComposesOnlyVisibleRows() {
    val scrollId = "lazy_page_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      try {
        render(paddedPage(scrollId, rows = 40))
        val target = ScrollRegistry.getNodeScrollTarget(scrollId)
        assertThat(target?.lazyListState).isNotNull()
        assertThat(target?.scrollState).isNull()
        // The wrapper STACK is unwrapped: each of its 40 children is one lazy item.
        assertThat(target!!.lazyListState!!.layoutInfo.totalItemsCount).isEqualTo(40)
        composeTestRule.onNodeWithText("Row 0").assertIsDisplayed()
        // 640dp window, 76dp per row: row 39 is far below the fold and never composed.
        composeTestRule.onNodeWithText("Row 39").assertDoesNotExist()
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  /** Past [LazyScrollPlan.MAX_CONTENT_TYPES] structures, the rarest share one reuse bucket. */
  @Test
  fun siblingContentTypesAreStructuralAndComputedOnce() {
    // No viewport here, so the native batch call fails and every item falls back to its node
    // type; what this pins is that the run is resolved once and reused for every index.
    var handleReads = 0
    val types =
      LazySiblingContentTypes(vp = 0L, count = 3) {
        handleReads++
        0L
      }
    val first = types.at(0)
    assertThat(types.at(1)).isEqualTo(first)
    assertThat(types.at(2)).isEqualTo(first)
    assertThat(handleReads).isEqualTo(3)
    // Out of range never throws; it shares the catch-all bucket.
    assertThat(types.at(9)).isEqualTo(LazyScrollPlan.SHARED_CONTENT_TYPE)
  }

  @Test
  fun weightedPrefetchGrowsWithItemWeightAndIsCapped() {
    assertThat(weightedPrefetchAheadFraction(0f)).isEqualTo(PREFETCH_MIN_AHEAD)
    assertThat(weightedPrefetchAheadFraction(PREFETCH_LIGHT_ITEM_NODES))
      .isEqualTo(PREFETCH_MIN_AHEAD)
    assertThat(weightedPrefetchAheadFraction(24f)).isWithin(1e-4f).of(0.625f)
    assertThat(weightedPrefetchAheadFraction(PREFETCH_HEAVY_ITEM_NODES))
      .isEqualTo(PREFETCH_MAX_AHEAD)
    assertThat(weightedPrefetchAheadFraction(10_000f)).isEqualTo(PREFETCH_MAX_AHEAD)
  }

  @Test
  fun lazyContentTypesFoldTheRarestStructuresIntoOneBucket() {
    val common = LongArray(40) { (it % 3).toLong() }
    val few = common.copyOf()
    LazyScrollPlan.foldRareContentTypes(few)
    assertThat(few).isEqualTo(common)

    // 3 frequent structures plus 20 one-off ones: 23 > 16 distinct.
    val many = common + LongArray(20) { 100L + it }
    LazyScrollPlan.foldRareContentTypes(many)
    assertThat(many.copyOf(40)).isEqualTo(common)
    assertThat(many.toSet().size).isEqualTo(LazyScrollPlan.MAX_CONTENT_TYPES)
    assertThat(many.count { it == LazyScrollPlan.SHARED_CONTENT_TYPE }).isEqualTo(8)
  }

  @Test
  fun lazyScrollByDefaultOffKeepsEagerColumn() {
    val scrollId = "eager_page_${System.nanoTime()}"
    withLazyScrollByDefault(false) {
      try {
        render(paddedPage(scrollId, rows = 40))
        val target = ScrollRegistry.getNodeScrollTarget(scrollId)
        assertThat(target?.scrollState).isNotNull()
        assertThat(target?.lazyListState).isNull()
        composeTestRule.onNodeWithText("Row 39").assertExists()
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  @Test
  fun lazyScrollBelowThresholdStaysEager() {
    val scrollId = "short_page_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      try {
        render(paddedPage(scrollId, rows = PerfFlags.lazyScrollMinItems - 1))
        val target = ScrollRegistry.getNodeScrollTarget(scrollId)
        assertThat(target?.scrollState).isNotNull()
        assertThat(target?.lazyListState).isNull()
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  @Test
  fun flatCanvasListsHostsLazyPageInRecyclerView() {
    val scrollId = "flat_page_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          render(paddedPage(scrollId, rows = 40))
          val target = ScrollRegistry.getNodeScrollTarget(scrollId)
          val flat = target?.flatListState
          assertThat(flat).isNotNull()
          assertThat(target?.lazyListState).isNull()
          assertThat(target?.scrollState).isNull()
          // The same plan as the LazyColumn: the wrapper STACK's 40 rows are 40 items.
          assertThat(flat!!.totalItems).isEqualTo(40)
          assertThat(flat.updates.inserted).isEqualTo(40)
          assertThat(flat.updates.removed).isEqualTo(0)
          // Every attached item is bound, FLAT (FlatHostView) or COMPOSE. These 60dp rows are
          // size-constrained text, which the flat scene builder leaves to Compose; unsized rows
          // are covered by the flat host tests below.
          assertThat(flat.flat.flatBinds + flat.flat.composeBinds).isGreaterThan(0)
          assertThat(flat.attachedItemsForTest()).isNotEmpty()
          // 640dp window, 76dp per row: row 39 is far below the fold and never bound.
          assertThat(flat.attachedItemsForTest().map { it.first }).doesNotContain(39)
          // Every bound item had its flat mode read natively; plain text rows are FLAT_PURE.
          assertThat(flat.modeCounts[3]).isEqualTo(0)
          assertThat(flat.modeCounts[FLAT_MODE_PURE]).isGreaterThan(0)
          assertThat(flat.modeCounts[FLAT_MODE_COMPOSE]).isEqualTo(0)

          composeTestRule.runOnIdle { flat.scrollBy(1200f) }
          composeTestRule.waitForIdle()
          assertThat(flat.firstVisibleIndex).isGreaterThan(0)
          assertThat(flat.canScrollBackward).isTrue()
          assertThat(flat.attachedItemsForTest().map { it.first }).doesNotContain(0)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  /** A new screen (new ScrollView node) gets a fresh list holding the new plan. */
  @Test
  fun flatCanvasListsRebindsNewScreen() {
    val scrollId = "flat_screen_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      withFlatCanvasLists(true) {
        try {
          val stateStore = StateStore()
          val viewportState = AetherHostState()
          applyTestScreen(viewportState, stateStore, paddedPage(scrollId, rows = 40))
          composeTestRule.setContent {
            RenderComposeNode(
              nodeId = scrollId,
              viewportState = viewportState,
              stateStore = stateStore,
            )
          }
          composeTestRule.waitForIdle()
          val first = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          assertThat(first.totalItems).isEqualTo(40)
          composeTestRule.runOnIdle { first.scrollBy(1200f) }
          composeTestRule.waitForIdle()
          assertThat(first.firstVisibleIndex).isGreaterThan(0)

          val added =
            uiNode("${scrollId}_added", NodeType.NODE_TYPE_TEXT) {
              it.setTextValue("Added Row")
              it.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(60f))
              )
            }
          composeTestRule.runOnIdle {
            applyTestScreen(
              viewportState,
              stateStore,
              paddedPage(scrollId, rows = 40, extraChildren = listOf(added)),
              screenId = "second_screen",
            )
          }
          composeTestRule.waitForIdle()
          val second = ScrollRegistry.getNodeScrollTarget(scrollId)!!.flatListState!!
          assertThat(second.totalItems).isEqualTo(41)
          assertThat(second.firstVisibleIndex).isEqualTo(0)
          assertThat(second.updates.removed).isEqualTo(0)
          // The new plan's items are bound (FLAT or COMPOSE) from the top.
          assertThat(second.attachedItemsForTest().map { it.first }).contains(0)
        } finally {
          ScrollRegistry.unregisterNodeScrollTarget(scrollId)
        }
      }
    }
  }

  private class RecordingFlatUpdates : FlatItemUpdates {
    val ops = mutableListOf<String>()

    override fun inserted(position: Int, count: Int) {
      ops += "insert $position+$count"
    }

    override fun removed(position: Int, count: Int) {
      ops += "remove $position+$count"
    }

    override fun moved(from: Int, to: Int) {
      ops += "move $from->$to"
    }

    override fun changed(position: Int, count: Int) {
      ops += "change $position+$count"
    }

    override fun unchanged() {
      ops += "unchanged"
    }
  }

  private fun flatItems(vp: Long, vararg items: Pair<String, Long>) =
    FlatItems(
      vp = vp,
      keys = Array(items.size) { "id:${items[it].first}" },
      handles = LongArray(items.size) { items[it].second },
      containers = LongArray(items.size) { 7L },
      gaps = FloatArray(items.size) { 16f },
      placeholders = BooleanArray(items.size),
    )

  /** The flat list's plan diff: item-level notifications only, never a whole reset. */
  @Test
  fun flatItemDiffReportsItemLevelUpdates() {
    val old = flatItems(1L, "a" to 1L, "b" to 2L, "c" to 3L, "d" to 4L, "e" to 5L)

    // First plan: one range insert.
    RecordingFlatUpdates().also {
      dispatchFlatItemDiff(FlatItems.EMPTY, old, it)
      assertThat(it.ops).containsExactly("insert 0+5")
    }
    // Same items, same tree: nothing.
    RecordingFlatUpdates().also {
      dispatchFlatItemDiff(
        old,
        flatItems(1L, "a" to 1L, "b" to 2L, "c" to 3L, "d" to 4L, "e" to 5L),
        it,
      )
      assertThat(it.ops).containsExactly("unchanged")
    }
    // Insert x after a, remove d, replace e's node (new handle under the same id).
    RecordingFlatUpdates().also {
      dispatchFlatItemDiff(
        old,
        flatItems(1L, "a" to 1L, "x" to 9L, "b" to 2L, "c" to 3L, "e" to 50L),
        it,
      )
      assertThat(it.ops).containsExactly("change 4+1", "remove 3+1", "insert 1+1")
    }
    // Swap b and d: moves, no removals or insertions.
    RecordingFlatUpdates().also {
      dispatchFlatItemDiff(
        old,
        flatItems(1L, "a" to 1L, "d" to 4L, "c" to 3L, "b" to 2L, "e" to 5L),
        it,
      )
      assertThat(it.ops.none { op -> op.startsWith("insert") || op.startsWith("remove") }).isTrue()
      assertThat(it.ops.count { op -> op.startsWith("move") }).isAtLeast(1)
    }
    // Same items on a new tree: every holder rebinds.
    RecordingFlatUpdates().also {
      dispatchFlatItemDiff(
        old,
        flatItems(2L, "a" to 1L, "b" to 2L, "c" to 3L, "d" to 4L, "e" to 5L),
        it,
      )
      assertThat(it.ops).containsExactly("change 0+5")
    }
  }

  @Test
  fun parseSimpleSvgSupportsNegativeViewBoxOriginAndRootFill() {
    val svg =
      """<svg xmlns="http://www.w3.org/2000/svg" height="24px" viewBox="0 -960 960 960" width="24px" fill="#5f6368"><path d="M120-840h720v720H120v-720Z"/></svg>"""
    val data = com.google.aetherux.render.parseSimpleSvg(svg)
    assertThat(data).isNotNull()
    assertThat(data!!.viewBoxMinX).isEqualTo(0f)
    assertThat(data.viewBoxMinY).isEqualTo(-960f)
    assertThat(data.viewBoxWidth).isEqualTo(960f)
    assertThat(data.viewBoxHeight).isEqualTo(960f)
    assertThat(data.paths).hasSize(1)

    val bitmap =
      android.graphics.Bitmap.createBitmap(20, 20, android.graphics.Bitmap.Config.ARGB_8888)
    val canvas = android.graphics.Canvas(bitmap)
    val drawable = com.google.aetherux.render.SimpleSvgDrawable(data)
    drawable.setBounds(0, 0, 20, 20)
    drawable.draw(canvas)
    // Center pixel `(10, 10)` maps to `(480, -480)` in viewBox coordinates, inside the filled rect.
    assertThat(bitmap.getPixel(10, 10)).isNotEqualTo(0)
  }

  // --- PHASE 3 FIELDS: CANVAS PACING, IMAGE FETCH, EMBEDS, OVERSCAN, CITE, REL ----------------

  @Test
  fun canvasFramePacingCapsAtTargetFpsWithSlack() {
    // 0 = every vsync.
    assertThat(Canvas2DFramePacing.minFrameIntervalNanos(0)).isEqualTo(0L)
    assertThat(Canvas2DFramePacing.isFrameDue(1L, 0, isFirstFrame = false)).isTrue()
    // 30 fps: 33.3 ms with a quarter of slack -> 25 ms.
    assertThat(Canvas2DFramePacing.minFrameIntervalNanos(30)).isEqualTo(24_999_999L)
    assertThat(Canvas2DFramePacing.isFrameDue(16_666_666L, 30, isFirstFrame = false)).isFalse()
    assertThat(Canvas2DFramePacing.isFrameDue(33_333_333L, 30, isFirstFrame = false)).isTrue()
    // The first frame always draws.
    assertThat(Canvas2DFramePacing.isFrameDue(0L, 30, isFirstFrame = true)).isTrue()
    // 120 fps on a 120 Hz panel: a vsync a hair early still draws.
    assertThat(Canvas2DFramePacing.isFrameDue(8_300_000L, 120, isFirstFrame = false)).isTrue()
  }

  @Test
  fun canvasWatchKeysNarrowStillRedraws() {
    val watch = listOf("particleCount", "state.gravity")
    assertThat(Canvas2DFramePacing.watchesKey(watch, "particleCount")).isTrue()
    assertThat(Canvas2DFramePacing.watchesKey(watch, "state.particleCount")).isTrue()
    assertThat(Canvas2DFramePacing.watchesKey(watch, "gravity")).isTrue()
    // A path into a watched key, and a key containing one.
    assertThat(Canvas2DFramePacing.watchesKey(listOf("sim"), "sim.speed")).isTrue()
    assertThat(Canvas2DFramePacing.watchesKey(listOf("sim.speed"), "sim")).isTrue()
    assertThat(Canvas2DFramePacing.watchesKey(watch, "title")).isFalse()
    assertThat(Canvas2DFramePacing.watchesKey(listOf("sim"), "simulation")).isFalse()
    // No watch keys: every write redraws, as on the web.
    assertThat(Canvas2DFramePacing.watchesKey(emptyList(), "anything")).isTrue()
  }

  @Test
  fun referrerPolicyFollowsTheSpec() {
    val page = "https://app.example/feed/today?tab=2#top"
    val sameOrigin = "https://app.example/img/a.png"
    val crossOrigin = "https://cdn.example/a.png"
    val downgrade = "http://cdn.example/a.png"
    fun ref(policy: Int, target: String) = ReferrerPolicies.referrerFor(policy, page, target)

    val full = "https://app.example/feed/today?tab=2"
    val origin = "https://app.example/"
    // Default (unset) = strict-origin-when-cross-origin.
    for (p in
      listOf(REFERRER_POLICY_UNSPECIFIED, REFERRER_POLICY_STRICT_ORIGIN_WHEN_CROSS_ORIGIN)) {
      assertThat(ref(p, sameOrigin)).isEqualTo(full)
      assertThat(ref(p, crossOrigin)).isEqualTo(origin)
      assertThat(ref(p, downgrade)).isNull()
    }
    assertThat(ref(REFERRER_POLICY_NO_REFERRER, sameOrigin)).isNull()
    assertThat(ref(REFERRER_POLICY_NO_REFERRER_WHEN_DOWNGRADE, crossOrigin)).isEqualTo(full)
    assertThat(ref(REFERRER_POLICY_NO_REFERRER_WHEN_DOWNGRADE, downgrade)).isNull()
    assertThat(ref(REFERRER_POLICY_ORIGIN, sameOrigin)).isEqualTo(origin)
    assertThat(ref(REFERRER_POLICY_ORIGIN, downgrade)).isEqualTo(origin)
    assertThat(ref(REFERRER_POLICY_ORIGIN_WHEN_CROSS_ORIGIN, sameOrigin)).isEqualTo(full)
    assertThat(ref(REFERRER_POLICY_ORIGIN_WHEN_CROSS_ORIGIN, crossOrigin)).isEqualTo(origin)
    assertThat(ref(REFERRER_POLICY_SAME_ORIGIN, sameOrigin)).isEqualTo(full)
    assertThat(ref(REFERRER_POLICY_SAME_ORIGIN, crossOrigin)).isNull()
    assertThat(ref(REFERRER_POLICY_STRICT_ORIGIN, crossOrigin)).isEqualTo(origin)
    assertThat(ref(REFERRER_POLICY_STRICT_ORIGIN, downgrade)).isNull()
    assertThat(ref(REFERRER_POLICY_UNSAFE_URL, downgrade)).isEqualTo(full)
    // Only http(s) documents refer; a non-default port is part of the origin.
    assertThat(ReferrerPolicies.referrerFor(REFERRER_POLICY_UNSAFE_URL, null, crossOrigin)).isNull()
    assertThat(ReferrerPolicies.referrerFor(REFERRER_POLICY_UNSAFE_URL, "asset://x", crossOrigin))
      .isNull()
    assertThat(
        ReferrerPolicies.referrerFor(REFERRER_POLICY_ORIGIN, "http://dev:8080/a", crossOrigin)
      )
      .isEqualTo("http://dev:8080/")
    // A plain-http page to localhost is no downgrade.
    assertThat(
        ReferrerPolicies.referrerFor(REFERRER_POLICY_STRICT_ORIGIN, page, "http://localhost/a")
      )
      .isEqualTo(origin)
  }

  @Test
  fun imageCredentialsFollowCrossOriginMode() {
    val app = "https://app.example"
    fun asks(mode: Int, url: String) = ImageFetchPolicy.requestsCredentials(mode, url, app)
    assertThat(asks(0, "https://app.example/a.png")).isFalse()
    assertThat(asks(CROSS_ORIGIN_MODE_ANONYMOUS, "https://app.example/a.png")).isTrue()
    assertThat(asks(CROSS_ORIGIN_MODE_ANONYMOUS, "https://cdn.example/a.png")).isFalse()
    assertThat(asks(CROSS_ORIGIN_MODE_USE_CREDENTIALS, "https://cdn.example/a.png")).isTrue()
    assertThat(
        ImageFetchPolicy.requestsCredentials(CROSS_ORIGIN_MODE_ANONYMOUS, "https://a/b", null)
      )
      .isFalse()
  }

  @Test
  fun imageFetchPrioritySchedulesHighBeforeLow() {
    assertThat(ImageFetchPriority.threadPriorityFor(FETCH_PRIORITY_HIGH))
      .isEqualTo(android.os.Process.THREAD_PRIORITY_DEFAULT)
    assertThat(ImageFetchPriority.threadPriorityFor(FETCH_PRIORITY_LOW))
      .isEqualTo(android.os.Process.THREAD_PRIORITY_BACKGROUND)
    assertThat(ImageFetchPriority.threadPriorityFor(0)).isNull()
    assertThat(ImageFetchPriority.yieldsToHighPriority(FETCH_PRIORITY_LOW)).isTrue()
    assertThat(ImageFetchPriority.yieldsToHighPriority(FETCH_PRIORITY_HIGH)).isFalse()
    // A LOW load waits for an in-flight HIGH load to finish.
    val order = java.util.Collections.synchronizedList(mutableListOf<String>())
    kotlinx.coroutines.runBlocking {
      val highStarted = kotlinx.coroutines.CompletableDeferred<Unit>()
      val release = kotlinx.coroutines.CompletableDeferred<Unit>()
      val high = launch {
        ImageFetchPriority.schedule(FETCH_PRIORITY_HIGH) {
          highStarted.complete(Unit)
          release.await()
          order.add("high")
        }
      }
      highStarted.await()
      val low = launch { ImageFetchPriority.schedule(FETCH_PRIORITY_LOW) { order.add("low") } }
      kotlinx.coroutines.yield()
      assertThat(order).isEmpty()
      release.complete(Unit)
      high.join()
      low.join()
    }
    assertThat(order).containsExactly("high", "low").inOrder()
  }

  @Test
  fun embedParamsScriptPostsValidJsonOnly() {
    assertThat(embedParamsScript("")).isNull()
    assertThat(embedParamsScript("{not json")).isNull()
    assertThat(embedParamsScript("{\"a\":1} trailing")).isNull()
    val script = embedParamsScript(" {\"theme\":\"dark\",\"diagnostics\":[1,2]} ")
    assertThat(script).startsWith("window.postMessage({type:'aether:params',params:{")
    assertThat(script).contains("\"theme\":\"dark\"")
    assertThat(script).contains("\"diagnostics\":[1,2]")
    assertThat(script).endsWith("},'*');")
    assertThat(embedParamsScript("42"))
      .isEqualTo("window.postMessage({type:'aether:params',params:42},'*');")
    // U+2028 cannot end the script's line.
    assertThat(embedParamsScript("\"a\u2028b\"")).doesNotContain("\u2028")
  }

  @Test
  fun buttonContentTextStyleKeepsLabelLargeSizeAndWeightButNotItsLetterSpacingOrLineHeight() {
    val labelLarge =
      androidx.compose.ui.text.TextStyle(
        fontSize = 14.sp,
        fontWeight = androidx.compose.ui.text.font.FontWeight.Medium,
        letterSpacing = 0.1.sp,
        lineHeight = 20.sp,
      )
    val style = buttonContentTextStyle(androidx.compose.ui.text.TextStyle.Default, labelLarge)
    assertThat(style.fontSize).isEqualTo(14.sp)
    assertThat(style.fontWeight).isEqualTo(androidx.compose.ui.text.font.FontWeight.Medium)
    // CSS `letter-spacing: normal`; the line height inherits (the core resolves it).
    assertThat(style.letterSpacing).isEqualTo(androidx.compose.ui.unit.TextUnit.Unspecified)
    assertThat(style.lineHeight).isEqualTo(androidx.compose.ui.unit.TextUnit.Unspecified)
    // An ambient letter-spacing / line height from outside the button still applies.
    val outer = androidx.compose.ui.text.TextStyle(letterSpacing = 1.sp, lineHeight = 30.sp)
    val nested = buttonContentTextStyle(outer, labelLarge)
    assertThat(nested.letterSpacing).isEqualTo(1.sp)
    assertThat(nested.lineHeight).isEqualTo(30.sp)
  }

  @Test
  fun overscanWindowCountsRows() {
    assertThat(overscanWindowPx(rows = 0, fixedRowPx = 100, averageItemPx = 50)).isEqualTo(0)
    assertThat(overscanWindowPx(rows = 3, fixedRowPx = 100, averageItemPx = 50)).isEqualTo(300)
    assertThat(overscanWindowPx(rows = 3, fixedRowPx = null, averageItemPx = 50)).isEqualTo(150)
    assertThat(overscanWindowPx(rows = 3, fixedRowPx = 0, averageItemPx = 50)).isEqualTo(150)
    assertThat(overscanWindowPx(rows = 2, fixedRowPx = null, averageItemPx = 0)).isEqualTo(0)
  }

  @Test
  fun citeSourceTargetIsHttpAndTrustGated() {
    val allowAll: (String) -> Boolean = { true }
    val blockAll: (String) -> Boolean = { false }
    assertThat(citeSourceTarget(" https://src.example/q ", true, blockAll))
      .isEqualTo("https://src.example/q")
    assertThat(citeSourceTarget("javascript:alert(1)", true, allowAll)).isNull()
    assertThat(citeSourceTarget("/relative", true, allowAll)).isNull()
    assertThat(citeSourceTarget("", true, allowAll)).isNull()
    assertThat(citeSourceTarget("http://src.example", false, allowAll))
      .isEqualTo("http://src.example")
    assertThat(citeSourceTarget("http://src.example/admin", false, blockAll)).isNull()
  }

  @Test
  fun linkRelationsOpenExternalLinksInTheirOwnContext() {
    assertThat(LinkRelations.tokens(" NoOpener\tnoreferrer "))
      .containsExactly("noopener", "noreferrer")
    assertThat(LinkRelations.opensExternally("external", "https://x.example")).isTrue()
    assertThat(LinkRelations.opensExternally("external", "/in-app")).isFalse()
    assertThat(LinkRelations.opensExternally("nofollow", "https://x.example")).isFalse()
    assertThat(LinkRelations.opensInSeparateContext("noreferrer")).isTrue()
    assertThat(LinkRelations.opensInSeparateContext("external")).isFalse()
    val base = android.content.Intent.FLAG_ACTIVITY_NEW_TASK
    assertThat(LinkRelations.externalIntentFlags("")).isEqualTo(base)
    assertThat(LinkRelations.externalIntentFlags("noopener"))
      .isEqualTo(
        base or
          android.content.Intent.FLAG_ACTIVITY_NEW_DOCUMENT or
          android.content.Intent.FLAG_ACTIVITY_MULTIPLE_TASK
      )
  }

  @Test
  fun svgHitRegionsTransformAndPriorityMatchSpec() {
    val meet = com.google.aetherux.render.computeSvgViewBoxTransform("0 0 100 100", "", 200f, 100f)
    assertThat(meet.toViewRect(10f, 20f, 30f, 40f))
      .usingTolerance(0.01)
      .containsExactly(60f, 20f, 30f, 40f)
      .inOrder()
    assertThat(meet.toSvgPoint(60f, 20f)?.first).isWithin(0.01f).of(10f)
    assertThat(meet.toSvgPoint(60f, 20f)?.second).isWithin(0.01f).of(20f)

    val regions =
      listOf(
        com.google.aetherux.render.ClientSvgHitRegion(
          "sg_outer",
          "subgraph",
          "Cluster",
          5f,
          5f,
          90f,
          90f,
          "",
          "",
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          "node_big",
          "node",
          "Big",
          10f,
          10f,
          50f,
          50f,
          "",
          "",
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          "node_small",
          "node",
          "Small",
          20f,
          20f,
          10f,
          10f,
          "cbSmall",
          "Tip",
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          "tie_1",
          "node",
          "T1",
          70f,
          10f,
          20f,
          20f,
          "",
          "",
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          "tie_2",
          "node",
          "T2",
          70f,
          10f,
          20f,
          20f,
          "",
          "",
        ),
      )

    fun hitAt(vx: Float, vy: Float) =
      com.google.aetherux.render
        .hitTestSvgRegions(regions, "0 0 100 100", "", 200f, 100f, vx, vy)
        ?.id

    assertThat(hitAt(50f + 25f, 25f)).isEqualTo("node_small")
    assertThat(hitAt(50f + 45f, 45f)).isEqualTo("node_big")
    assertThat(hitAt(50f + 80f, 80f)).isEqualTo("sg_outer")
    assertThat(hitAt(50f + 75f, 15f)).isEqualTo("tie_2")
    assertThat(hitAt(50f + 2f, 2f)).isNull()
    assertThat(hitAt(10f, 50f)).isNull()
  }

  @Test
  fun svgHitRegionsFollowPolygonAndPolylineOutlines() {
    val circle = FloatArray(32)
    for (k in 0 until 16) {
      val a = k * 2.0 * Math.PI / 16
      circle[2 * k] = (20 + 20 * Math.cos(a)).toFloat()
      circle[2 * k + 1] = (20 + 20 * Math.sin(a)).toFloat()
    }
    val regions =
      listOf(
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "diamond",
          kind = "node",
          width = 40f,
          height = 40f,
          polygon = floatArrayOf(20f, 0f, 40f, 20f, 20f, 40f, 0f, 20f),
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "circle",
          kind = "node",
          width = 40f,
          height = 40f,
          polygon = circle,
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "edge",
          kind = "message",
          x = 48f,
          y = 48f,
          width = 44f,
          height = 44f,
          polygon = floatArrayOf(50f, 50f, 90f, 50f, 90f, 90f),
          strokeSlop = 2f,
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "odd",
          kind = "node",
          x = 60f,
          width = 10f,
          height = 10f,
          polygon = floatArrayOf(1f, 2f, 3f),
        ),
      )

    fun hitAt(sx: Float, sy: Float) =
      com.google.aetherux.render
        .hitTestSvgRegions(regions, "0 0 100 100", "", 100f, 100f, sx, sy)
        ?.id

    assertThat(hitAt(20f, 20f)).isEqualTo("diamond")
    assertThat(hitAt(8f, 8f)).isEqualTo("circle")
    assertThat(hitAt(1f, 1f)).isNull()
    assertThat(hitAt(70f, 51.5f)).isEqualTo("edge")
    assertThat(hitAt(60f, 80f)).isNull()
    assertThat(hitAt(50f, 90f)).isNull()
    assertThat(hitAt(61f, 1f)).isEqualTo("odd")
  }

  @Test
  fun svgHitRegionsRankNodesOverEdgesOverSubgraphsAndNameEdges() {
    val regions =
      listOf(
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "group",
          kind = "subgraph",
          width = 4f,
          height = 4f,
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "e1",
          kind = "edge",
          width = 10f,
          height = 10f,
          fromId = "A",
          toId = "B",
        ),
        com.google.aetherux.render.ClientSvgHitRegion(
          id = "big",
          kind = "node",
          width = 90f,
          height = 90f,
        ),
      )
    fun hitAt(n: Int) =
      com.google.aetherux.render
        .hitTestSvgRegions(regions.take(n), "0 0 100 100", "", 100f, 100f, 1f, 1f)
        ?.id
    assertThat(hitAt(3)).isEqualTo("big")
    assertThat(hitAt(2)).isEqualTo("e1")
    assertThat(hitAt(1)).isEqualTo("group")
    assertThat(regions[1].a11yName).isEqualTo("A → B")
    assertThat(regions[0].a11yName).isEqualTo("group")
  }

  @Test
  fun svgHitRegionsDispatchTapEventSuppressBlankAreaAndExposeButtonSemantics() {
    fun eventFieldExpr(field: String): com.google.api.expr.v1alpha1.Expr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setSelectExpr(
          com.google.api.expr.v1alpha1.Expr.Select.newBuilder()
            .setOperand(
              com.google.api.expr.v1alpha1.Expr.newBuilder()
                .setIdentExpr(
                  com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("\$event")
                )
            )
            .setField(field)
        )
        .build()

    fun setFromEvent(stateKey: String, field: String): com.google.aetherux.protocol.Command =
      com.google.aetherux.protocol.Command.newBuilder()
        .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
        .setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder()
            .setKey(stateKey)
            .setValueExpr(eventFieldExpr(field))
        )
        .build()

    val svgProto =
      com.google.aetherux.protocol.SvgElement.newBuilder()
        .setType(com.google.aetherux.protocol.SvgElementType.SVG_ELEMENT_TYPE_SVG)
        .setViewBox("0 0 200 100")
        .addHitRegions(
          com.google.aetherux.protocol.SvgHitRegion.newBuilder()
            .setId("sg1")
            .setKind("subgraph")
            .setX(0f)
            .setY(0f)
            .setWidth(120f)
            .setHeight(100f)
        )
        .addHitRegions(
          com.google.aetherux.protocol.SvgHitRegion.newBuilder()
            .setId("A")
            .setKind("node")
            .setLabel("Approve Step")
            .setX(20f)
            .setY(10f)
            .setWidth(60f)
            .setHeight(40f)
            .setCallback("approveCb")
            .setTooltip("Approve tooltip")
        )
        .build()

    val store =
      render(
        uiNode("svg_diagram", NodeType.NODE_TYPE_SVG) { b ->
          b.setTestId("svg_diagram_box")
          b.setA11YLabel("Flowchart diagram")
          b.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dpValue(200f))
              .setHeight(dpValue(100f))
              .setLayoutDirection(com.google.aetherux.protocol.LayoutDirection.LAYOUT_DIRECTION_RTL)
          )
          b.setSvgElement(svgProto)
          b.addActions(
            com.google.aetherux.protocol.Action.newBuilder()
              .setTrigger("onTap")
              .addCommands(setFromEvent("hit_id", "id"))
              .addCommands(setFromEvent("hit_kind", "kind"))
              .addCommands(setFromEvent("hit_label", "label"))
              .addCommands(setFromEvent("hit_cb", "callback"))
              .addCommands(setFromEvent("hit_tip", "tooltip"))
          )
        }
      )

    // Both positive-area hit regions are exposed as separate accessible clickable buttons,
    // positioned in physical left-to-right SVG viewBox coordinates even under RTL layout direction.
    val svgBounds =
      composeTestRule
        .onNode(androidx.compose.ui.test.hasTestTag("svg_diagram_box"))
        .getBoundsInRoot()
    val approveBounds =
      composeTestRule
        .onNode(hasContentDescription("Approve Step") and hasClickAction())
        .assertExists()
        .getBoundsInRoot()
    assertThat((approveBounds.left - svgBounds.left).value).isWithin(0.5f).of(20f)
    assertThat((approveBounds.top - svgBounds.top).value).isWithin(0.5f).of(10f)
    composeTestRule.onNode(hasContentDescription("sg1") and hasClickAction()).assertExists()

    // Accessibility activation dispatches `onTap` with `$event` populated from the region.
    composeTestRule.onNode(hasContentDescription("Approve Step")).performClick()
    composeTestRule.waitForIdle()
    assertThat(store.getState("hit_id")).isEqualTo("A")
    assertThat(store.getState("hit_kind")).isEqualTo("node")
    assertThat(store.getState("hit_label")).isEqualTo("Approve Step")
    assertThat(store.getState("hit_cb")).isEqualTo("approveCb")
    assertThat(store.getState("hit_tip")).isEqualTo("Approve tooltip")

    // Pointer tap in blank space outside all hit regions (`x = 170dp, y = 50dp`) does NOT fire
    // `onTap`.
    store.setState("hit_id", "none")
    val density = composeTestRule.density.density
    composeTestRule
      .onNode(androidx.compose.ui.test.hasTestTag("svg_diagram_box"))
      .performTouchInput {
        click(androidx.compose.ui.geometry.Offset(170f * density, 50f * density))
      }
    composeTestRule.waitForIdle()
    assertThat(store.getState("hit_id")).isEqualTo("none")

    // Pointer tap inside overlapping subgraph + node (`x = 40dp, y = 25dp`) resolves node `A`.
    composeTestRule
      .onNode(androidx.compose.ui.test.hasTestTag("svg_diagram_box"))
      .performTouchInput {
        click(androidx.compose.ui.geometry.Offset(40f * density, 25f * density))
      }
    composeTestRule.waitForIdle()
    assertThat(store.getState("hit_id")).isEqualTo("A")
    assertThat(store.getState("hit_kind")).isEqualTo("node")
  }

  @Test
  fun resolveHtmlImageLongPressHitExtractsRelativeSrcAltAndBlocksUnsafeSchemes() {
    val html =
      """<p>Hi</p><img src="/api/gmail/attachment?id=42&amp;fmt=png" alt="Receipt &amp; Total" />"""
    // WebView resolves relative srcdoc URLs against HTML_SRCDOC_BASE_URL; recover original path + alt.
    val hit =
      com.google.aetherux.render.resolveHtmlImageLongPressHit(
        hitType = android.webkit.WebView.HitTestResult.IMAGE_TYPE,
        hitExtra = "http://localhost:8080/api/gmail/attachment?id=42&fmt=png",
        htmlSource = html,
      )
    assertThat(hit).isNotNull()
    assertThat(hit!!.src).isEqualTo("/api/gmail/attachment?id=42&fmt=png")
    assertThat(hit.alt).isEqualTo("Receipt & Total")

    // Linked image (`SRC_IMAGE_ANCHOR_TYPE`) also resolves.
    val anchorHit =
      com.google.aetherux.render.resolveHtmlImageLongPressHit(
        hitType = android.webkit.WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE,
        hitExtra = "https://cdn.example/photo.png",
        htmlSource = """<a href="https://example.com"><img src="https://cdn.example/photo.png" alt="Photo" /></a>""",
      )
    assertThat(anchorHit).isEqualTo(com.google.aetherux.render.HtmlImageHit("https://cdn.example/photo.png", "Photo"))

    // `./` relative paths and `>` inside quoted `alt` attributes resolve cleanly.
    val dotRelHit =
      com.google.aetherux.render.resolveHtmlImageLongPressHit(
        hitType = android.webkit.WebView.HitTestResult.IMAGE_TYPE,
        hitExtra = "http://localhost:8080/api/img.png",
        htmlSource = """<img src="./api/img.png" alt="a > b" />""",
      )
    assertThat(dotRelHit).isEqualTo(com.google.aetherux.render.HtmlImageHit("./api/img.png", "a > b"))

    // Non-image hits return null so text selection / links remain unaffected.
    assertThat(
        com.google.aetherux.render.resolveHtmlImageLongPressHit(
          hitType = android.webkit.WebView.HitTestResult.SRC_ANCHOR_TYPE,
          hitExtra = "https://cdn.example/photo.png",
          htmlSource = html,
        )
      )
      .isNull()

    // Unsafe schemes are blocked; data:image/ is allowed.
    assertThat(com.google.aetherux.render.isSafeHtmlImageUrl("javascript:alert(1)")).isFalse()
    assertThat(com.google.aetherux.render.isSafeHtmlImageUrl("file:///etc/passwd")).isFalse()
    assertThat(com.google.aetherux.render.isSafeHtmlImageUrl("data:text/html,<h1>x</h1>")).isFalse()
    assertThat(com.google.aetherux.render.isSafeHtmlImageUrl("data:image/png;base64,AAAA")).isTrue()
    assertThat(com.google.aetherux.render.UserActivation.GESTURE_TRIGGERS)
      .contains("onImageLongPress")
  }

  @Test
  fun staticSvgAppliesNegativeOriginViewBoxPreserveAspectRatioAndViewportClip() {
    fun strConst(value: String): com.google.api.expr.v1alpha1.Expr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setConstExpr(
          com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue(value)
        )
        .build()

    fun pathElement(d: String, fill: String): com.google.aetherux.protocol.SvgElement =
      com.google.aetherux.protocol.SvgElement.newBuilder()
        .setType(com.google.aetherux.protocol.SvgElementType.SVG_ELEMENT_TYPE_PATH)
        .setD(strConst(d))
        .setFill(strConst(fill))
        .build()

    fun makeStaticSvgNode(
      id: String,
      widthDp: Float,
      heightDp: Float,
      preserveAspectRatio: String = "",
    ): com.google.aetherux.protocol.UINode {
      // Negative-origin Material Symbols style viewBox:
      // - Centered red square (240..-720, 480x480) maps to the middle 50% of the viewBox.
      // - Blue overflow rect (1040..-720, 480x480) lies entirely past viewBox maxX=960 and
      //   must be clipped cleanly at the SVG viewport edge without painting adjacent siblings.
      val svgProto =
        com.google.aetherux.protocol.SvgElement.newBuilder()
          .setType(com.google.aetherux.protocol.SvgElementType.SVG_ELEMENT_TYPE_SVG)
          .setViewBox("0 -960 960 960")
          .setPreserveAspectRatio(preserveAspectRatio)
          .addChildren(pathElement("M240-720h480v480H240v-480Z", "#FF0000"))
          .addChildren(pathElement("M1040-720h480v480H1040Z", "#0000FF"))
          .build()
      return uiNode(id, NodeType.NODE_TYPE_SVG) { b ->
        b.setTestId(id)
        b.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpValue(widthDp))
            .setHeight(dpValue(heightDp))
        )
        b.setSvgElement(svgProto)
      }
    }

    fun isRed(pixel: Int): Boolean =
      android.graphics.Color.red(pixel) > 200 &&
        android.graphics.Color.green(pixel) < 50 &&
        android.graphics.Color.blue(pixel) < 50

    fun isGreen(pixel: Int): Boolean =
      android.graphics.Color.green(pixel) > 200 &&
        android.graphics.Color.red(pixel) < 50 &&
        android.graphics.Color.blue(pixel) < 50

    fun isWhite(pixel: Int): Boolean =
      android.graphics.Color.red(pixel) > 240 &&
        android.graphics.Color.green(pixel) > 240 &&
        android.graphics.Color.blue(pixel) > 240

    fun isBlue(pixel: Int): Boolean =
      android.graphics.Color.blue(pixel) > 200 &&
        android.graphics.Color.red(pixel) < 50 &&
        android.graphics.Color.green(pixel) < 50

    val root =
      uiNode("svg_clip_row", NodeType.NODE_TYPE_STACK) { row ->
        row.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setWidth(dpValue(120f))
            .setHeight(dpValue(48f))
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFFFFFFFF.toInt())
            )
        )
        // 1) Bounded 24x24 square icon next to a green 24x24 neighbor.
        row.addChildren(makeStaticSvgNode("svg_square", 24f, 24f))
        row.addChildren(
          uiNode("svg_neighbor", NodeType.NODE_TYPE_BOX) { nb ->
            nb.setTestId("svg_neighbor")
            nb.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setWidth(dpValue(24f))
                .setHeight(dpValue(24f))
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF00FF00.toInt())
                )
            )
          }
        )
        // 2) Wide 48x24 slot with xMaxYMid meet: 24x24 square viewBox right-aligns to x in [24, 48).
        row.addChildren(makeStaticSvgNode("svg_wide", 48f, 24f, preserveAspectRatio = "xMaxYMid meet"))
      }

    render(root)
    composeTestRule.waitForIdle()
    val bitmap = composeTestRule.onRoot().captureToImage().asAndroidBitmap()

    val squareBounds = composeTestRule.onNodeWithTag("svg_square").fetchSemanticsNode().boundsInRoot
    val sqW = squareBounds.width
    val sqH = squareBounds.height
    assertThat(sqW).isGreaterThan(0f)
    // Center of 24x24 slot (maps to (480, -480) in viewBox) is red; outer margin (2, 2) stays white.
    assertThat(
        isRed(bitmap.getPixel((squareBounds.left + sqW * 0.5f).toInt(), (squareBounds.top + sqH * 0.5f).toInt()))
      )
      .isTrue()
    assertThat(
        isWhite(bitmap.getPixel((squareBounds.left + sqW * 0.1f).toInt(), (squareBounds.top + sqH * 0.1f).toInt()))
      )
      .isTrue()

    // Overflow blue rect (x in 1040..1520) is clipped and never paints over the adjacent green box.
    val neighborBounds = composeTestRule.onNodeWithTag("svg_neighbor").fetchSemanticsNode().boundsInRoot
    assertThat(
        isGreen(
          bitmap.getPixel(
            neighborBounds.center.x.toInt(),
            neighborBounds.center.y.toInt(),
          )
        )
      )
      .isTrue()
    var blueCount = 0
    for (py in 0 until bitmap.height) {
      for (px in 0 until bitmap.width) {
        if (isBlue(bitmap.getPixel(px, py))) blueCount++
      }
    }
    assertThat(blueCount).isEqualTo(0)

    // Wide 48x24 slot with preserveAspectRatio="xMaxYMid meet" leaves left half (x=12dp) white
    // and places the centered red icon inside the right half (x=36dp, i.e. 75% width).
    val wideBounds = composeTestRule.onNodeWithTag("svg_wide").fetchSemanticsNode().boundsInRoot
    assertThat(
        isWhite(
          bitmap.getPixel(
            (wideBounds.left + wideBounds.width * 0.25f).toInt(),
            wideBounds.center.y.toInt(),
          )
        )
      )
      .isTrue()
    assertThat(
        isRed(
          bitmap.getPixel(
            (wideBounds.left + wideBounds.width * 0.75f).toInt(),
            wideBounds.center.y.toInt(),
          )
        )
      )
      .isTrue()
  }
}
