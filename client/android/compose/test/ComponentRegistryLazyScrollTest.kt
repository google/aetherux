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

import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.SemanticTag
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.CANVAS_ACTION_ON_APPEAR
import com.google.aetherux.render.CANVAS_ACTION_ON_DOUBLE_TAP
import com.google.aetherux.render.CANVAS_ACTION_ON_DRAG_END
import com.google.aetherux.render.CANVAS_ACTION_ON_DRAG_START
import com.google.aetherux.render.CANVAS_ACTION_ON_DROP
import com.google.aetherux.render.CANVAS_ACTION_ON_LONG_PRESS
import com.google.aetherux.render.CANVAS_ACTION_ON_TAP
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RENDER_FLAG_ANY_DECORATION_MASK
import com.google.aetherux.render.RENDER_FLAG_FLATTENABLE
import com.google.aetherux.render.RENDER_FLAG_HAS_A11Y_PROPS
import com.google.aetherux.render.RENDER_FLAG_HAS_ABSOLUTE_CHILD
import com.google.aetherux.render.RENDER_FLAG_HAS_BACKGROUND_COLOR
import com.google.aetherux.render.RENDER_FLAG_HAS_CONTAINER_LAYOUT
import com.google.aetherux.render.RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY
import com.google.aetherux.render.RENDER_FLAG_IS_PLAIN_STATIC_TEXT
import com.google.aetherux.render.RENDER_FLAG_MAY_BE_INVALIDATED
import com.google.aetherux.render.RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE
import com.google.aetherux.render.RENDER_FLAG_STYLE_PADDING
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UpbNode
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.canvas2DInfo
import com.google.aetherux.render.child
import com.google.aetherux.render.clearUpbTreeNodeCaches
import com.google.aetherux.render.evalCanvasDisplayList
import com.google.aetherux.render.evalSvgDisplayList
import com.google.aetherux.render.hasActionTrigger
import com.google.aetherux.render.indexInParent
import com.google.aetherux.render.planLazyScrollItems
import com.google.aetherux.render.renderFlags
import com.google.aetherux.render.scanCanvasActionTriggers
import com.google.aetherux.render.svgAnimationInfo
import com.google.aetherux.render.upbFindById
import com.google.aetherux.render.upbRoot
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.util.concurrent.CopyOnWriteArrayList
import kotlinx.coroutines.runBlocking
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Lazy scroll plans and bounds, render flags and fast paths, and box/stack flattening parity. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryLazyScrollTest : ComponentRegistryTestBase() {

  @Test
  fun reusedLazyScrollViewStartsAtTopForNewScreen() {
    assertReusedScrollViewStartsAtTop(lazy = true)
  }

  @Test
  fun lazyScrollWithOverlayOrLifecycleSubtreeStaysEager() {
    val scrollId = "overlay_page_${System.nanoTime()}"
    val dialogContainer =
      uiNode("${scrollId}_dlg_wrap", NodeType.NODE_TYPE_STACK) { wrap ->
        wrap.addChildren(
          uiNode(
            "${scrollId}_dlg",
            NodeType.NODE_TYPE_DIALOG,
            props = mapOf("visible" to "true"),
          ) { dlg ->
            dlg.addChildren(
              uiNode("${scrollId}_dlg_body", NodeType.NODE_TYPE_TEXT) {
                it.setTextValue("Dialog Body")
              }
            )
          }
        )
      }
    withLazyScrollByDefault(true) {
      try {
        render(paddedPage(scrollId, rows = 40, extraChildren = listOf(dialogContainer)))
        val target = ScrollRegistry.getNodeScrollTarget(scrollId)
        assertThat(target?.scrollState).isNotNull()
        assertThat(target?.lazyListState).isNull()
        composeTestRule.onNodeWithText("Row 39").assertExists()
        composeTestRule.onNodeWithText("Dialog Body").assertExists()
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  /**
   * The lazy list must lay out a page exactly like the eager `Column`: same `ScrollView` + wrapper
   * `STACK` padding, same gaps (skipping hidden children and splicing `EACH` instances), and same
   * cross-axis placement (stretched rows, an explicit-width row, a horizontal row of two texts).
   */
  @Test
  fun lazyScrollBoundsMatchEagerColumnForPaddedGappedPage() {
    val scrollId = "bounds_page_${System.nanoTime()}"
    val hiddenStackChild =
      uiNode("${scrollId}_hidden_stack", NodeType.NODE_TYPE_TEXT) {
        it.setHidden(true)
        it.setTextValue("Hidden Stack")
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(24f))
        )
      }
    val eachRepeater =
      uiNode("${scrollId}_each", NodeType.NODE_TYPE_EACH) { each ->
        each.addChildren(
          uiNode("${scrollId}_each_0", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Each 0")
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(20f))
            )
          }
        )
        each.addChildren(
          uiNode("${scrollId}_each_hidden", NodeType.NODE_TYPE_TEXT) {
            it.setHidden(true)
            it.setTextValue("Each Hidden")
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(20f))
            )
          }
        )
        each.addChildren(
          uiNode("${scrollId}_each_1", NodeType.NODE_TYPE_TEXT) {
            it.setTextValue("Each 1")
            it.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(20f))
            )
          }
        )
      }
    val narrow =
      uiNode("${scrollId}_narrow", NodeType.NODE_TYPE_TEXT) {
        it.setTextValue("Narrow")
        it.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpValue(100f))
            .setHeight(dpValue(20f))
        )
      }
    val pair =
      uiNode("${scrollId}_pair", NodeType.NODE_TYPE_STACK) { row ->
        row.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setGap(dpValue(8f))
        )
        row.addChildren(
          uiNode("${scrollId}_l", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Left") }
        )
        row.addChildren(
          uiNode("${scrollId}_r", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Right") }
        )
      }
    val root =
      paddedPage(
        scrollId,
        rows = 8,
        rowHeightDp = 24f,
        leadingChildren = listOf(hiddenStackChild),
        extraChildren = listOf(eachRepeater, narrow, pair),
      ) { sv ->
        sv.setLayoutStyle(
          verticalStyle()
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dpValue(8f))
                .setBottom(dpValue(8f))
                .setLeft(dpValue(12f))
                .setRight(dpValue(12f))
            )
        )
      }
    val texts =
      (0 until 8).map { "Row $it" } + listOf("Each 0", "Each 1", "Narrow", "Left", "Right")

    val stateStore = StateStore()
    val viewportState = AetherHostState()
    applyTestScreen(viewportState, stateStore, root)
    val lazy = mutableStateOf(false)
    val original = PerfFlags.lazyScrollByDefault
    try {
      PerfFlags.lazyScrollByDefault = false
      composeTestRule.setContent {
        key(lazy.value) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = viewportState,
            stateStore = stateStore,
          )
        }
      }
      composeTestRule.waitForIdle()
      assertThat(ScrollRegistry.getNodeScrollTarget(scrollId)?.scrollState).isNotNull()
      val eager = texts.map { composeTestRule.onNodeWithText(it).getBoundsInRoot() }

      PerfFlags.lazyScrollByDefault = true
      composeTestRule.runOnUiThread { lazy.value = true }
      composeTestRule.waitForIdle()
      assertThat(ScrollRegistry.getNodeScrollTarget(scrollId)?.lazyListState).isNotNull()
      val lazyBounds = texts.map { composeTestRule.onNodeWithText(it).getBoundsInRoot() }

      for (i in texts.indices) {
        assertWithMessage("bounds of '${texts[i]}'").that(lazyBounds[i]).isEqualTo(eager[i])
      }
    } finally {
      PerfFlags.lazyScrollByDefault = original
      ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      viewportState.close()
    }
  }

  @Test
  fun lazyScrollIntoViewReachesRowThatIsNotComposedYet() {
    val scrollId = "siv_page_${System.nanoTime()}"
    val targetId = "${scrollId}_row_25"
    val button =
      uiNode("${scrollId}_jump", NodeType.NODE_TYPE_BUTTON) {
        it.setTextValue("Jump")
        it.addActions(
          com.google.aetherux.protocol.Action.newBuilder()
            .setTrigger("onTap")
            .addCommands(
              com.google.aetherux.protocol.Command.newBuilder()
                .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SCROLL_INTO_VIEW)
                .setScrollIntoViewParams(
                  com.google.aetherux.protocol.ScrollIntoViewParams.newBuilder()
                    .setTargetNodeId(targetId)
                    .setAlignBlock("start")
                )
            )
        )
      }
    withLazyScrollByDefault(true) {
      try {
        render(paddedPage(scrollId, rows = 40, leadingChildren = listOf(button)))
        assertThat(ScrollRegistry.getNodeScrollTarget(scrollId)?.lazyListState).isNotNull()
        composeTestRule.onNodeWithText("Row 25").assertDoesNotExist()

        composeTestRule.onNode(hasClickAction() and hasText("Jump")).performClick()
        composeTestRule.waitForIdle()

        val row = composeTestRule.onNodeWithText("Row 25")
        row.assertIsDisplayed()
        // `start`: the row's top edge lands at the top of the ScrollView (the root, at y = 0).
        assertThat(row.getBoundsInRoot().top.value).isWithin(1f).of(0f)
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  @Test
  fun lazyScrollFiresOnEndReachedOnlyAfterScrollingNearTheEnd() {
    val scrollId = "end_page_${System.nanoTime()}"
    withLazyScrollByDefault(true) {
      try {
        val stateStore =
          render(
            paddedPage(scrollId, rows = 40) {
              it.addActions(typedSetState("onEndReached", "ended", "yes"))
            }
          )
        assertThat(ScrollRegistry.getNodeScrollTarget(scrollId)?.lazyListState).isNotNull()
        assertThat(stateStore.getState("ended")).isNull()

        composeTestRule.onNode(hasScrollToIndexAction()).performScrollToIndex(39)
        composeTestRule.waitForIdle()
        assertThat(stateStore.getState("ended")).isEqualTo("yes")
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  /**
   * An outer vertical `ScrollView` with two children (below `lazyScrollMinItems`, and where the
   * inner `unbounded` `ScrollView` receives `Modifier.weight(1f)` from the wrapper `STACK` `Column`
   * loop) stays eager and sets `LocalInUnboundedVerticalScroll = true`. Under
   * `LocalInUnboundedVerticalScroll`, `unbounded` (no explicit `height`/`maxHeight`) stays on its
   * weight-bounded eager path rather than becoming a `LazyColumn`, whereas `bounded` (`height =
   * 200dp`) bounds its own height and renders as a `LazyColumn`.
   */
  @Test
  fun lazyScrollNestedInEagerScrollFallsBackUnlessHeightIsBounded() {
    val outerId = "outer_${System.nanoTime()}"
    val unboundedId = "${outerId}_inner_unbounded"
    val boundedId = "${outerId}_inner_bounded"
    val unbounded = paddedPage(unboundedId, rows = 20)
    val bounded =
      paddedPage(boundedId, rows = 20) { sv ->
        sv.setLayoutStyle(verticalStyle().setHeight(dpValue(200f)))
      }
    val outer =
      uiNode(outerId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setLayoutStyle(verticalStyle())
        sv.addChildren(
          uiNode("${outerId}_stack", NodeType.NODE_TYPE_STACK) { stack ->
            stack.setLayoutStyle(verticalStyle())
            stack.addChildren(bounded)
            stack.addChildren(unbounded)
          }
        )
      }
    withLazyScrollByDefault(true) {
      try {
        render(outer)
        // Outer has 2 children (below lazyScrollMinItems) and `unbounded` gets Modifier.weight(1f)
        // in the wrapper STACK Column loop, so outer stays eager and sets
        // LocalInUnboundedVerticalScroll = true.
        assertThat(ScrollRegistry.getNodeScrollTarget(outerId)?.scrollState).isNotNull()
        // LocalInUnboundedVerticalScroll keeps `unbounded` on its weight-bounded eager path, while
        // `bounded` (height = 200dp) renders as a LazyColumn.
        val inner = ScrollRegistry.getNodeScrollTarget(unboundedId)
        assertThat(inner?.scrollState).isNotNull()
        assertThat(inner?.lazyListState).isNull()
        assertThat(ScrollRegistry.getNodeScrollTarget(boundedId)?.lazyListState).isNotNull()
      } finally {
        listOf(outerId, unboundedId, boundedId).forEach {
          ScrollRegistry.unregisterNodeScrollTarget(it)
        }
      }
    }
  }

  @Test
  fun nonVirtualizedScrollViewRegistersLazyOnPlacedCoordinates() {
    val scrollId = "non_virt_scroll_${System.nanoTime()}"
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    val root =
      uiNode(scrollId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.addChildren(
          uiNode("scroll_child_0", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Child 0") }
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    val vpId = ScrollRegistry.idFor(viewportState)
    assertThat(ScrollRegistry.getScrollViewPosition(vpId)).isNotNull()
    assertThat(ScrollRegistry.getCoordinate(vpId, "scroll_child_0")).isNotNull()
    viewportState.close()
  }

  @Test
  fun renderFlagsBitmaskAndFastPathsRenderCorrectly() {
    val stateStore = StateStore()
    val viewportState = AetherHostState()
    val dp8 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f).build()
    val dp4 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(4f).build()
    val root =
      uiNode("wave2_root", NodeType.NODE_TYPE_STACK) { stack ->
        stack.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
            .setGap(dp8)
        )
        // 1. Plain static anonymous TEXT node: should set RENDER_FLAG_IS_PLAIN_STATIC_TEXT
        // and have 0 decoration mask bits.
        stack.addChildren(
          uiNode("", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Plain Static Text") }
        )
        // 2. Decorated BOX node with background color and a11y label.
        stack.addChildren(
          uiNode("decorated_box", NodeType.NODE_TYPE_BOX) { box ->
            box.setA11YLabel("Decorated Box")
            box.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setBackgroundColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFFFF3366.toInt())
                )
                .setPadding(
                  com.google.aetherux.protocol.EdgeInsets.newBuilder().setTop(dp4).setBottom(dp4)
                )
            )
            box.addChildren(
              uiNode("styled_text", NodeType.NODE_TYPE_TEXT) { txt ->
                txt.setTextValue("Styled Text")
                txt.setSemanticTag(SemanticTag.SEMANTIC_TAG_H2)
              }
            )
          }
        )
      }

    applyTestScreen(viewportState, stateStore, root)
    val vp = viewportState.getRawHandle()
    val upbRootNode = upbRoot(vp)
    val rootFlags = upbRootNode.renderFlags(vp)
    assertThat(rootFlags and RENDER_FLAG_HAS_CONTAINER_LAYOUT).isNotEqualTo(0L)
    assertThat(rootFlags and RENDER_FLAG_ANY_DECORATION_MASK).isEqualTo(0L)

    val plainTextNode = upbRootNode.child(vp, 0)
    val plainTextFlags = plainTextNode.renderFlags(vp)
    assertThat(plainTextFlags and RENDER_FLAG_IS_PLAIN_STATIC_TEXT).isNotEqualTo(0L)
    assertThat(plainTextFlags and RENDER_FLAG_ANY_DECORATION_MASK).isEqualTo(0L)
    assertThat(plainTextFlags and RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE).isEqualTo(0L)

    val decoratedBoxNode = upbRootNode.child(vp, 1)
    val decoratedBoxFlags = decoratedBoxNode.renderFlags(vp)
    assertThat(decoratedBoxFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR).isNotEqualTo(0L)
    assertThat(decoratedBoxFlags and RENDER_FLAG_STYLE_PADDING).isNotEqualTo(0L)
    assertThat(decoratedBoxFlags and RENDER_FLAG_HAS_A11Y_PROPS).isNotEqualTo(0L)
    assertThat(decoratedBoxFlags and RENDER_FLAG_ANY_DECORATION_MASK).isNotEqualTo(0L)

    val styledTextNode = decoratedBoxNode.child(vp, 0)
    val styledTextFlags = styledTextNode.renderFlags(vp)
    assertThat(styledTextFlags and RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY).isNotEqualTo(0L)
    assertThat(styledTextFlags and RENDER_FLAG_IS_PLAIN_STATIC_TEXT).isEqualTo(0L)

    composeTestRule.setContent {
      RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Plain Static Text")).assertExists()
    composeTestRule.onNode(hasText("Styled Text")).assertExists()
    viewportState.close()
  }

  @Test
  fun testFlattenBoxStackFlagAndBoundsParity() {
    assertThat(PerfFlags.flattenBoxStack).isTrue()
    assertThat(PerfFlags.names).contains("flattenBoxStack")
    assertThat(PerfFlags.set("flattenBoxStack", false)).isTrue()
    assertThat(PerfFlags.get("flattenBoxStack")).isEqualTo(false)
    assertThat(PerfFlags.set("flattenBoxStack", true)).isTrue()
    assertThat(PerfFlags.get("flattenBoxStack")).isEqualTo(true)

    val dp12 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f).build()
    val dp8 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f).build()
    val root =
      uiNode("card_box", NodeType.NODE_TYPE_BOX) { box ->
        box.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dp12)
                .setBottom(dp12)
                .setLeft(dp12)
                .setRight(dp12)
            )
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF223344.toInt())
            )
        )
        box.addChildren(
          uiNode("inner_stack", NodeType.NODE_TYPE_STACK) { stack ->
            stack.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setDirection(
                  com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                )
                .setGap(dp8)
            )
            stack.addChildren(
              uiNode("left_txt", NodeType.NODE_TYPE_TEXT) {
                it.setTextValue("Left")
                it.setTestId("left_txt")
              }
            )
            stack.addChildren(
              uiNode("right_txt", NodeType.NODE_TYPE_TEXT) {
                it.setTextValue("Right")
                it.setTestId("right_txt")
              }
            )
          }
        )
      }

    val vpFlattened = AetherHostState()
    val storeFlattened = StateStore()
    applyTestScreen(vpFlattened, storeFlattened, root)
    val rawVp = vpFlattened.getRawHandle()
    val boxNode = upbRoot(rawVp)
    val stackChild = boxNode.child(rawVp, 0)
    assertThat(stackChild.renderFlags(rawVp) and RENDER_FLAG_FLATTENABLE).isNotEqualTo(0L)

    val vpUnflattened = AetherHostState()
    val storeUnflattened = StateStore()
    applyTestScreen(vpUnflattened, storeUnflattened, root)
    val useFlattened = mutableStateOf(true)

    try {
      PerfFlags.flattenBoxStack = true
      composeTestRule.setContent {
        val flat = useFlattened.value
        key(flat) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (flat) vpFlattened else vpUnflattened,
            stateStore = if (flat) storeFlattened else storeUnflattened,
          )
        }
      }
      composeTestRule.waitForIdle()
      val flatLeft = composeTestRule.onNodeWithText("Left").getBoundsInRoot()
      val flatRight = composeTestRule.onNodeWithText("Right").getBoundsInRoot()

      PerfFlags.flattenBoxStack = false
      useFlattened.value = false
      composeTestRule.waitForIdle()
      val unflatLeft = composeTestRule.onNodeWithText("Left").getBoundsInRoot()
      val unflatRight = composeTestRule.onNodeWithText("Right").getBoundsInRoot()

      assertThat(flatLeft).isEqualTo(unflatLeft)
      assertThat(flatRight).isEqualTo(unflatRight)
    } finally {
      PerfFlags.flattenBoxStack = true
      vpFlattened.close()
      vpUnflattened.close()
    }
  }

  @Test
  fun testStackToStackFlatteningEquivalence() {
    val dp12 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f).build()
    val dp6 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(6f).build()
    val root =
      uiNode("outer_stack", NodeType.NODE_TYPE_STACK) { outer ->
        outer.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dp12)
                .setBottom(dp12)
                .setLeft(dp12)
                .setRight(dp12)
            )
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF112233.toInt())
            )
        )
        outer.addChildren(
          uiNode("inner_stack", NodeType.NODE_TYPE_STACK) { inner ->
            inner.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setDirection(
                  com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                )
                .setJustifyContent(
                  com.google.aetherux.protocol.CssJustifyContent.CSS_JUSTIFY_CONTENT_SPACE_BETWEEN
                )
                .setGap(dp6)
            )
            inner.addChildren(
              uiNode("node_a", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Alpha") }
            )
            inner.addChildren(uiNode("node_b", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Beta") })
          }
        )
      }

    val vpFlattened = AetherHostState()
    val storeFlattened = StateStore()
    applyTestScreen(vpFlattened, storeFlattened, root)
    val rawVp = vpFlattened.getRawHandle()
    val outerNode = upbRoot(rawVp)
    val innerStack = outerNode.child(rawVp, 0)
    assertThat(innerStack.renderFlags(rawVp) and RENDER_FLAG_FLATTENABLE).isNotEqualTo(0L)

    val vpUnflattened = AetherHostState()
    val storeUnflattened = StateStore()
    applyTestScreen(vpUnflattened, storeUnflattened, root)
    val useFlattened = mutableStateOf(true)

    try {
      PerfFlags.flattenBoxStack = true
      composeTestRule.setContent {
        val flat = useFlattened.value
        key(flat) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (flat) vpFlattened else vpUnflattened,
            stateStore = if (flat) storeFlattened else storeUnflattened,
          )
        }
      }
      composeTestRule.waitForIdle()
      val flatAlpha = composeTestRule.onNodeWithText("Alpha").getBoundsInRoot()
      val flatBeta = composeTestRule.onNodeWithText("Beta").getBoundsInRoot()

      PerfFlags.flattenBoxStack = false
      useFlattened.value = false
      composeTestRule.waitForIdle()
      val unflatAlpha = composeTestRule.onNodeWithText("Alpha").getBoundsInRoot()
      val unflatBeta = composeTestRule.onNodeWithText("Beta").getBoundsInRoot()

      assertThat(flatAlpha).isEqualTo(unflatAlpha)
      assertThat(flatBeta).isEqualTo(unflatBeta)
    } finally {
      PerfFlags.flattenBoxStack = true
      vpFlattened.close()
      vpUnflattened.close()
    }
  }

  @Test
  fun testScrollViewSoleChildStackFlatteningEquivalence() {
    val dp10 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(10f).build()
    val root =
      uiNode("scroll_root", NodeType.NODE_TYPE_SCROLL_VIEW) { scroll ->
        scroll.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dp10)
                .setBottom(dp10)
                .setLeft(dp10)
                .setRight(dp10)
            )
        )
        scroll.addChildren(
          uiNode("scroll_inner_stack", NodeType.NODE_TYPE_STACK) { inner ->
            inner.setLayoutStyle(com.google.aetherux.protocol.LayoutStyle.newBuilder().setGap(dp10))
            inner.addChildren(
              uiNode("item_1", NodeType.NODE_TYPE_TEXT) { it.setTextValue("ScrollItemOne") }
            )
            inner.addChildren(
              uiNode("item_2", NodeType.NODE_TYPE_TEXT) { it.setTextValue("ScrollItemTwo") }
            )
          }
        )
      }

    val vpFlattened = AetherHostState()
    val storeFlattened = StateStore()
    applyTestScreen(vpFlattened, storeFlattened, root)
    val rawVp = vpFlattened.getRawHandle()
    val scrollNode = upbRoot(rawVp)
    val innerStack = scrollNode.child(rawVp, 0)
    assertThat(innerStack.renderFlags(rawVp) and RENDER_FLAG_FLATTENABLE).isNotEqualTo(0L)

    val vpUnflattened = AetherHostState()
    val storeUnflattened = StateStore()
    applyTestScreen(vpUnflattened, storeUnflattened, root)
    val useFlattened = mutableStateOf(true)

    try {
      PerfFlags.flattenBoxStack = true
      composeTestRule.setContent {
        val flat = useFlattened.value
        key(flat) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (flat) vpFlattened else vpUnflattened,
            stateStore = if (flat) storeFlattened else storeUnflattened,
          )
        }
      }
      composeTestRule.waitForIdle()
      val flatOne = composeTestRule.onNodeWithText("ScrollItemOne").getBoundsInRoot()
      val flatTwo = composeTestRule.onNodeWithText("ScrollItemTwo").getBoundsInRoot()

      PerfFlags.flattenBoxStack = false
      useFlattened.value = false
      composeTestRule.waitForIdle()
      val unflatOne = composeTestRule.onNodeWithText("ScrollItemOne").getBoundsInRoot()
      val unflatTwo = composeTestRule.onNodeWithText("ScrollItemTwo").getBoundsInRoot()

      assertThat(flatOne).isEqualTo(unflatOne)
      assertThat(flatTwo).isEqualTo(unflatTwo)
    } finally {
      PerfFlags.flattenBoxStack = true
      vpFlattened.close()
      vpUnflattened.close()
    }
  }

  @Test
  fun testLeanComposeNodeFlagAndBoundsParity() {
    assertThat(PerfFlags.leanComposeNode).isTrue()
    assertThat(PerfFlags.names).contains("leanComposeNode")
    assertThat(PerfFlags.set("leanComposeNode", false)).isTrue()
    assertThat(PerfFlags.get("leanComposeNode")).isEqualTo(false)
    assertThat(PerfFlags.set("leanComposeNode", true)).isTrue()
    assertThat(PerfFlags.get("leanComposeNode")).isEqualTo(true)

    val dp12 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f).build()
    val dp8 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f).build()
    val root =
      uiNode("n_000001", NodeType.NODE_TYPE_BOX) { box ->
        box.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dp12)
                .setBottom(dp12)
                .setLeft(dp12)
                .setRight(dp12)
            )
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF223344.toInt())
            )
        )
        box.addChildren(
          uiNode("n_000002", NodeType.NODE_TYPE_STACK) { stack ->
            stack.setLayoutStyle(
              com.google.aetherux.protocol.LayoutStyle.newBuilder()
                .setDirection(
                  com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_HORIZONTAL
                )
                .setGap(dp8)
            )
            stack.addChildren(
              uiNode("n_000003", NodeType.NODE_TYPE_TEXT) { it.setTextValue("LeanLeft") }
            )
            stack.addChildren(
              uiNode("explicit_right", NodeType.NODE_TYPE_TEXT) { it.setTextValue("LeanRight") }
            )
          }
        )
      }

    val vpLean = AetherHostState()
    val storeLean = StateStore()
    applyTestScreen(vpLean, storeLean, root)
    val rawVp = vpLean.getRawHandle()
    val boxNode = upbRoot(rawVp)
    val stackChild = boxNode.child(rawVp, 0)
    val autoLeaf = stackChild.child(rawVp, 0)
    val explicitLeaf = stackChild.child(rawVp, 1)
    assertThat(autoLeaf.renderFlags(rawVp) and RENDER_FLAG_MAY_BE_INVALIDATED).isEqualTo(0L)
    assertThat(explicitLeaf.renderFlags(rawVp) and RENDER_FLAG_MAY_BE_INVALIDATED).isNotEqualTo(0L)

    val vpFull = AetherHostState()
    val storeFull = StateStore()
    applyTestScreen(vpFull, storeFull, root)
    val useLean = mutableStateOf(true)

    try {
      PerfFlags.leanComposeNode = true
      composeTestRule.setContent {
        val lean = useLean.value
        key(lean) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (lean) vpLean else vpFull,
            stateStore = if (lean) storeLean else storeFull,
          )
        }
      }
      composeTestRule.waitForIdle()
      val leanLeft = composeTestRule.onNodeWithText("LeanLeft").getBoundsInRoot()
      val leanRight = composeTestRule.onNodeWithText("LeanRight").getBoundsInRoot()

      PerfFlags.leanComposeNode = false
      useLean.value = false
      composeTestRule.waitForIdle()
      val fullLeft = composeTestRule.onNodeWithText("LeanLeft").getBoundsInRoot()
      val fullRight = composeTestRule.onNodeWithText("LeanRight").getBoundsInRoot()

      assertThat(leanLeft).isEqualTo(fullLeft)
      assertThat(leanRight).isEqualTo(fullRight)
    } finally {
      PerfFlags.leanComposeNode = true
      vpLean.close()
      vpFull.close()
    }
  }

  @Test
  fun mergedModifiers_preservesLayoutAndPaintBounds() {
    val dp8 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f).build()
    val dp12 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(12f).build()
    val dp120 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(120f).build()
    val dp200 = com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(200f).build()
    val root =
      uiNode("node_1", NodeType.NODE_TYPE_BOX) { box ->
        box.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setMargin(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dp8)
                .setBottom(dp8)
                .setLeft(dp8)
                .setRight(dp8)
            )
            .setPadding(
              com.google.aetherux.protocol.EdgeInsets.newBuilder()
                .setTop(dp12)
                .setBottom(dp12)
                .setLeft(dp12)
                .setRight(dp12)
            )
            .setMinWidth(dp120)
            .setMaxWidth(dp200)
            .setRadius(
              com.google.aetherux.protocol.BorderRadiusInfo.newBuilder()
                .setTopLeft(dp8)
                .setTopRight(dp8)
                .setBottomLeft(dp8)
                .setBottomRight(dp8)
            )
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF223344.toInt())
            )
            .setBorder(
              com.google.aetherux.protocol.BorderSide.newBuilder()
                .setWidth(2f)
                .setColor(
                  com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(0xFF556677.toInt())
                )
            )
        )
        box.addChildren(uiNode("node_2", NodeType.NODE_TYPE_TEXT) { it.setTextValue("MergedCard") })
      }

    val vpMerged = AetherHostState()
    val storeMerged = StateStore()
    applyTestScreen(vpMerged, storeMerged, root)
    val vpUnmerged = AetherHostState()
    val storeUnmerged = StateStore()
    applyTestScreen(vpUnmerged, storeUnmerged, root)
    val useMerged = mutableStateOf(true)

    try {
      assertThat(PerfFlags.set("mergedModifiers", true)).isTrue()
      composeTestRule.setContent {
        val merged = useMerged.value
        key(merged) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (merged) vpMerged else vpUnmerged,
            stateStore = if (merged) storeMerged else storeUnmerged,
          )
        }
      }
      composeTestRule.waitForIdle()
      val mergedBounds = composeTestRule.onNodeWithText("MergedCard").getBoundsInRoot()

      assertThat(PerfFlags.set("mergedModifiers", false)).isTrue()
      useMerged.value = false
      composeTestRule.waitForIdle()
      val unmergedBounds = composeTestRule.onNodeWithText("MergedCard").getBoundsInRoot()

      assertThat(mergedBounds).isEqualTo(unmergedBounds)
    } finally {
      PerfFlags.mergedModifiers = true
      vpMerged.close()
      vpUnmerged.close()
    }
  }

  @Test
  fun precomputedTreeAndAbi_orderedListAndAbsoluteChildParity() {
    val root =
      uiNode("ol_root", NodeType.NODE_TYPE_STACK) { ol ->
        ol.setSemanticTag(SemanticTag.SEMANTIC_TAG_OL)
        ol.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
        )
        ol.addChildren(
          uiNode("li_1", NodeType.NODE_TYPE_BOX) { li ->
            li.setSemanticTag(SemanticTag.SEMANTIC_TAG_LI)
            li.addChildren(uiNode("t_1", NodeType.NODE_TYPE_TEXT) { it.setTextValue("First") })
          }
        )
        ol.addChildren(
          uiNode("li_2", NodeType.NODE_TYPE_BOX) { li ->
            li.setSemanticTag(SemanticTag.SEMANTIC_TAG_LI)
            li.addChildren(uiNode("t_2", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Second") })
            li.addChildren(
              uiNode("abs_badge", NodeType.NODE_TYPE_TEXT) { badge ->
                badge.setTextValue("Badge")
                badge.setLayoutStyle(
                  com.google.aetherux.protocol.LayoutStyle.newBuilder()
                    .setPosition(com.google.aetherux.protocol.PositionType.POSITION_TYPE_ABSOLUTE)
                )
              }
            )
          }
        )
      }

    val vpOn = AetherHostState()
    val storeOn = StateStore()
    applyTestScreen(vpOn, storeOn, root)
    val vpOff = AetherHostState()
    val storeOff = StateStore()
    applyTestScreen(vpOff, storeOff, root)
    val usePrecomputed = mutableStateOf(true)

    try {
      val rawVp = vpOn.getRawHandle()
      val olNode = upbRoot(rawVp)
      val li1 = olNode.child(rawVp, 0)
      val li2 = olNode.child(rawVp, 1)
      assertThat(li1.indexInParent(rawVp)).isEqualTo(0)
      assertThat(li2.indexInParent(rawVp)).isEqualTo(1)
      assertThat(li1.renderFlags(rawVp) and RENDER_FLAG_HAS_ABSOLUTE_CHILD).isEqualTo(0L)
      assertThat(li2.renderFlags(rawVp) and RENDER_FLAG_HAS_ABSOLUTE_CHILD).isNotEqualTo(0L)

      assertThat(PerfFlags.set("precomputedTreeAndAbi", true)).isTrue()
      composeTestRule.setContent {
        val on = usePrecomputed.value
        key(on) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (on) vpOn else vpOff,
            stateStore = if (on) storeOn else storeOff,
          )
        }
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("1.").assertExists()
      composeTestRule.onNodeWithText("2.").assertExists()
      val boundsOn1 = composeTestRule.onNodeWithText("First").getBoundsInRoot()
      val boundsOn2 = composeTestRule.onNodeWithText("Second").getBoundsInRoot()
      val boundsBadgeOn = composeTestRule.onNodeWithText("Badge").getBoundsInRoot()

      assertThat(PerfFlags.set("precomputedTreeAndAbi", false)).isTrue()
      usePrecomputed.value = false
      composeTestRule.waitForIdle()
      val boundsOff1 = composeTestRule.onNodeWithText("First").getBoundsInRoot()
      val boundsOff2 = composeTestRule.onNodeWithText("Second").getBoundsInRoot()
      val boundsBadgeOff = composeTestRule.onNodeWithText("Badge").getBoundsInRoot()

      assertThat(boundsOn1).isEqualTo(boundsOff1)
      assertThat(boundsOn2).isEqualTo(boundsOff2)
      assertThat(boundsBadgeOn).isEqualTo(boundsBadgeOff)
    } finally {
      PerfFlags.precomputedTreeAndAbi = true
      vpOn.close()
      vpOff.close()
    }
  }

  @Test
  fun optimizedUpdates_a11yLeanNodeAndReactiveUpdateParity() {
    val bindingExpr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("headline"))
        .build()
    val root =
      uiNode("opt_root", NodeType.NODE_TYPE_STACK) { stack ->
        stack.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)
        )
        stack.addChildren(
          uiNode("heading_node", NodeType.NODE_TYPE_TEXT) { h ->
            h.setTextValue("Initial Headline")
            h.setA11YHeadingLevel(2)
            h.setTestId("headline_tid")
            h.setA11YLabel("Headline A11y")
            h.addStateBindings(
              com.google.aetherux.protocol.StateBinding.newBuilder()
                .setKey("value")
                .setAst(bindingExpr)
            )
          }
        )
      }

    val vpOn = AetherHostState()
    val storeOn = StateStore()
    storeOn.setState("headline", "Initial Headline")
    applyTestScreen(vpOn, storeOn, root)
    val vpOff = AetherHostState()
    val storeOff = StateStore()
    storeOff.setState("headline", "Initial Headline")
    applyTestScreen(vpOff, storeOff, root)
    val useOptimized = mutableStateOf(true)

    try {
      assertThat(PerfFlags.set("optimizedUpdates", true)).isTrue()
      composeTestRule.setContent {
        val on = useOptimized.value
        key(on) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = if (on) vpOn else vpOff,
            stateStore = if (on) storeOn else storeOff,
          )
        }
      }
      composeTestRule.waitForIdle()
      composeTestRule
        .onNode(
          SemanticsMatcher.expectValue(SemanticsProperties.TestTag, "headline_tid") and
            SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)
        )
        .assertExists()

      composeTestRule.runOnUiThread {
        storeOn.setState("headline", "Updated Headline")
        vpOn.applyDataUpdate(mapOf("headline" to "Updated Headline"))
      }
      composeTestRule.waitForIdle()
      val boundsOn = composeTestRule.onNodeWithText("Updated Headline").getBoundsInRoot()

      assertThat(PerfFlags.set("optimizedUpdates", false)).isTrue()
      useOptimized.value = false
      composeTestRule.waitForIdle()
      composeTestRule.runOnUiThread {
        storeOff.setState("headline", "Updated Headline")
        vpOff.applyDataUpdate(mapOf("headline" to "Updated Headline"))
      }
      composeTestRule.waitForIdle()
      val boundsOff = composeTestRule.onNodeWithText("Updated Headline").getBoundsInRoot()

      assertThat(boundsOn).isEqualTo(boundsOff)
    } finally {
      PerfFlags.optimizedUpdates = true
      vpOn.close()
      vpOff.close()
    }
  }

  @Test
  fun compositionDefersActionProtoDeserializationUntilInteraction() {
    clearUpbTreeNodeCaches()
    val viewportState = AetherHostState()
    val stateStore = StateStore()
    try {
      val root =
        uiNode("root", NodeType.NODE_TYPE_STACK) { r ->
          r.addChildren(
            uiNode("btn", NodeType.NODE_TYPE_BUTTON) { b ->
              b.setTextValue("Tap Button")
              b.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onClick")
                  .setScriptPayload("/* button click */")
              )
            }
          )
          r.addChildren(
            uiNode("card", NodeType.NODE_TYPE_BOX) { c ->
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onTap")
                  .setScriptPayload("/* card tap */")
              )
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onLongPress")
                  .setScriptPayload("/* card long press */")
              )
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onDragStart")
                  .setScriptPayload("/* drag start */")
              )
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onDragEnd")
                  .setScriptPayload("/* drag end */")
              )
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onDrop")
                  .setScriptPayload("/* drop */")
              )
              c.addChildren(
                uiNode("card_label", NodeType.NODE_TYPE_TEXT) {
                  it.setTextValue("Interactive Card")
                }
              )
            }
          )
        }
      applyTestScreen(viewportState, stateStore, root)
      val vp = viewportState.getRawHandle()
      val upbRootNode = upbRoot(vp)
      val btnNode = upbRootNode.child(vp, 0)
      val cardNode = upbRootNode.child(vp, 1)

      assertThat(btnNode.hasActionTrigger(vp, "onTap", "onPress", "onClick")).isTrue()
      assertThat(btnNode.hasActionTrigger(vp, "onDoubleTap")).isFalse()
      val mask = cardNode.scanCanvasActionTriggers(vp)
      assertThat(mask and CANVAS_ACTION_ON_TAP).isNotEqualTo(0)
      assertThat(mask and CANVAS_ACTION_ON_LONG_PRESS).isNotEqualTo(0)
      assertThat(mask and CANVAS_ACTION_ON_DRAG_START).isNotEqualTo(0)
      assertThat(mask and CANVAS_ACTION_ON_DRAG_END).isNotEqualTo(0)
      assertThat(mask and CANVAS_ACTION_ON_DROP).isNotEqualTo(0)
      assertThat(mask and CANVAS_ACTION_ON_DOUBLE_TAP).isEqualTo(0)
      assertThat(mask and CANVAS_ACTION_ON_APPEAR).isEqualTo(0)
      assertThat(viewportState.cachedNodeProtos.size).isEqualTo(0)

      composeTestRule.setContent {
        RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
      }
      composeTestRule.waitForIdle()

      // Initial composition must not deserialize any UINode protobufs for tap/click/drag handlers.
      assertThat(viewportState.cachedNodeProtos.size).isEqualTo(0)
    } finally {
      viewportState.close()
    }
  }

  @Test
  fun planLazyScrollHoistsFlexGrowWrapperAroundEachAndRejectsAspectRatioWrapper() {
    val vpFlex = AetherHostState()
    val vpAspect = AetherHostState()
    try {
      val scrollWithFlexWrapper =
        uiNode("scroll_flex", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
          sv.addChildren(
            uiNode("wrapper", NodeType.NODE_TYPE_STACK) { w ->
              w.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setFlexGrow(1f)
                  .setGap(com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(8f))
              )
              w.addChildren(uiNode("header", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Header") })
              w.addChildren(
                uiNode("feed_each", NodeType.NODE_TYPE_EACH) { each ->
                  for (i in 0 until 5) {
                    each.addChildren(
                      uiNode("item_$i", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Item $i") }
                    )
                  }
                }
              )
            }
          )
        }
      applyTestScreen(vpFlex, StateStore(), scrollWithFlexWrapper)
      val handleFlex = vpFlex.getRawHandle()
      val planFlex =
        planLazyScrollItems(handleFlex, upbRoot(handleFlex), vpFlex, vpFlex, isVirtualized = false)
      assertThat(planFlex).isNotNull()
      assertThat(planFlex!!.wrapperHandle).isNotEqualTo(0L)
      assertThat(planFlex.size).isEqualTo(6)
      assertThat(planFlex.topGapsDp[1]).isEqualTo(8f)

      val scrollWithAspectWrapper =
        uiNode("scroll_aspect", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
          sv.addChildren(
            uiNode("wrapper_aspect", NodeType.NODE_TYPE_STACK) { w ->
              w.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setDirection(
                    com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL
                  )
                  .setAspectRatio(1.5f)
              )
              w.addChildren(
                uiNode("feed_each", NodeType.NODE_TYPE_EACH) { each ->
                  for (i in 0 until 5) {
                    each.addChildren(
                      uiNode("item_$i", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Item $i") }
                    )
                  }
                }
              )
            }
          )
        }
      applyTestScreen(vpAspect, StateStore(), scrollWithAspectWrapper)
      val handleAspect = vpAspect.getRawHandle()
      val planAspect =
        planLazyScrollItems(
          handleAspect,
          upbRoot(handleAspect),
          vpAspect,
          vpAspect,
          isVirtualized = false,
        )
      // Wrapper with aspect_ratio is rejected by isHoistableWrapper, keeping the ScrollView eager.
      assertThat(planAspect).isNull()
    } finally {
      vpFlex.close()
      vpAspect.close()
    }
  }

  @Test
  fun planLazyScrollFlattensNestedSectionStacksAndMatchesEagerBounds() {
    val scrollId = "nested_sections_${System.nanoTime()}"
    val root =
      uiNode(scrollId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setLayoutStyle(verticalStyle())
        sv.addChildren(
          uiNode("${scrollId}_wrapper", NodeType.NODE_TYPE_STACK) { w ->
            w.setLayoutStyle(
              verticalStyle()
                .setGap(dpValue(16f))
                .setPadding(
                  com.google.aetherux.protocol.EdgeInsets.newBuilder()
                    .setTop(dpValue(16f))
                    .setBottom(dpValue(16f))
                    .setLeft(dpValue(16f))
                    .setRight(dpValue(16f))
                )
            )
            w.addChildren(
              uiNode("${scrollId}_intro", NodeType.NODE_TYPE_BOX) { box ->
                box.setLayoutStyle(
                  com.google.aetherux.protocol.LayoutStyle.newBuilder().setHeight(dpValue(20f))
                )
                box.addChildren(
                  uiNode("${scrollId}_intro_txt", NodeType.NODE_TYPE_TEXT) {
                    it.setTextValue("Intro")
                  }
                )
              }
            )
            w.addChildren(
              uiNode("${scrollId}_section_1", NodeType.NODE_TYPE_STACK) { s1 ->
                s1.setLayoutStyle(verticalStyle().setGap(dpValue(8f)))
                s1.addChildren(
                  uiNode("${scrollId}_s1_h2", NodeType.NODE_TYPE_TEXT) {
                    it.setTextValue("Section 1")
                  }
                )
                s1.addChildren(
                  uiNode("${scrollId}_feed_1_outer_stack", NodeType.NODE_TYPE_STACK) { fOuter ->
                    fOuter.setLayoutStyle(verticalStyle().setGap(dpValue(12f)))
                    fOuter.addChildren(
                      uiNode("${scrollId}_feed_1_stack", NodeType.NODE_TYPE_STACK) { f1 ->
                        f1.setLayoutStyle(verticalStyle().setGap(dpValue(12f)))
                        f1.addChildren(
                          uiNode("${scrollId}_feed_1_each", NodeType.NODE_TYPE_EACH) { each ->
                            each.setLayoutStyle(verticalStyle().setGap(dpValue(4f)))
                            for (i in 0 until 4) {
                              each.addChildren(
                                uiNode("${scrollId}_s1_item_$i", NodeType.NODE_TYPE_TEXT) {
                                  it.setTextValue("S1 Item $i")
                                }
                              )
                            }
                          }
                        )
                      }
                    )
                  }
                )
              }
            )
            w.addChildren(
              uiNode("${scrollId}_section_2", NodeType.NODE_TYPE_STACK) { s2 ->
                s2.setLayoutStyle(verticalStyle().setGap(dpValue(8f)))
                s2.addChildren(
                  uiNode("${scrollId}_s2_h2", NodeType.NODE_TYPE_TEXT) {
                    it.setTextValue("Section 2")
                  }
                )
                s2.addChildren(
                  uiNode("${scrollId}_feed_2_stack", NodeType.NODE_TYPE_STACK) { f2 ->
                    f2.setLayoutStyle(verticalStyle().setGap(dpValue(12f)))
                    f2.addChildren(
                      uiNode("${scrollId}_feed_2_each", NodeType.NODE_TYPE_EACH) { each ->
                        each.setLayoutStyle(verticalStyle().setGap(dpValue(6f)))
                        for (i in 0 until 4) {
                          each.addChildren(
                            uiNode("${scrollId}_s2_item_$i", NodeType.NODE_TYPE_TEXT) {
                              it.setTextValue("S2 Item $i")
                            }
                          )
                        }
                      }
                    )
                  }
                )
                s2.addChildren(
                  uiNode("${scrollId}_footer_stack", NodeType.NODE_TYPE_STACK) { footer ->
                    footer.setLayoutStyle(
                      verticalStyle()
                        .setGap(dpValue(8f))
                        .setMargin(
                          com.google.aetherux.protocol.EdgeInsets.newBuilder().setTop(dpValue(12f))
                        )
                    )
                    footer.addChildren(
                      uiNode("${scrollId}_footer_txt", NodeType.NODE_TYPE_TEXT) {
                        it.setTextValue("Footer")
                      }
                    )
                  }
                )
              }
            )
          }
        )
      }

    val stateStore = StateStore()
    val viewportState = AetherHostState()
    applyTestScreen(viewportState, stateStore, root)
    val vp = viewportState.getRawHandle()
    val feed1Stack = upbRoot(vp).child(vp, 0).child(vp, 1).child(vp, 1).child(vp, 0)
    assertThat(feed1Stack.id(vp)).isEqualTo("${scrollId}_feed_1_stack")
    assertThat(feed1Stack.renderFlags(vp) and RENDER_FLAG_FLATTENABLE).isNotEqualTo(0L)
    val plan =
      planLazyScrollItems(vp, upbRoot(vp), viewportState, viewportState, isVirtualized = false)
    assertThat(plan).isNotNull()
    assertThat(plan!!.size).isEqualTo(12)
    // A repeater has no box (CSS `display: contents`), so its rows are spaced by the stack that
    // holds it (12dp), not by the EACH's own gap (4 / 6dp), which no client honors.
    assertThat(plan.topGapsDp.take(12))
      .containsExactly(0f, 16f, 8f, 12f, 12f, 12f, 16f, 8f, 12f, 12f, 12f, 8f)
      .inOrder()
    assertThat(plan.indexOfId(vp, "${scrollId}_section_1")).isEqualTo(1)
    assertThat(plan.indexOfId(vp, "${scrollId}_feed_1_outer_stack")).isEqualTo(2)
    assertThat(plan.indexOfId(vp, "${scrollId}_feed_1_stack")).isEqualTo(2)
    assertThat(plan.indexOfId(vp, "${scrollId}_feed_1_each")).isEqualTo(2)
    assertThat(plan.indexOfId(vp, "${scrollId}_section_2")).isEqualTo(6)
    assertThat(plan.indexOfId(vp, "${scrollId}_footer_txt")).isEqualTo(11)

    val texts =
      listOf("Intro", "Section 1") +
        (0 until 4).map { "S1 Item $it" } +
        listOf("Section 2") +
        (0 until 4).map { "S2 Item $it" } +
        listOf("Footer")
    val lazy = mutableStateOf(false)
    val original = PerfFlags.lazyScrollByDefault
    try {
      PerfFlags.lazyScrollByDefault = false
      composeTestRule.setContent {
        key(lazy.value) {
          RenderComposeNode(
            nodeId = root.id,
            viewportState = viewportState,
            stateStore = stateStore,
          )
        }
      }
      composeTestRule.waitForIdle()
      assertThat(ScrollRegistry.getNodeScrollTarget(scrollId)?.scrollState).isNotNull()
      val eagerBounds = texts.map { composeTestRule.onNodeWithText(it).getBoundsInRoot() }

      PerfFlags.lazyScrollByDefault = true
      composeTestRule.runOnUiThread { lazy.value = true }
      composeTestRule.waitForIdle()
      assertThat(ScrollRegistry.getNodeScrollTarget(scrollId)?.lazyListState).isNotNull()
      val lazyBounds = texts.map { composeTestRule.onNodeWithText(it).getBoundsInRoot() }

      for (i in texts.indices) {
        assertWithMessage("bounds of '${texts[i]}'").that(lazyBounds[i]).isEqualTo(eagerBounds[i])
      }
    } finally {
      PerfFlags.lazyScrollByDefault = original
      ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      viewportState.close()
    }
  }

  /**
   * Android's side of the cross-platform lazy-scroll contract: every vertical ScrollView of every
   * golden route plans, through [planLazyScrollItems] (the shared Rust planner over JNI), what
   * `conformance/testdata/lazy_scroll_plans.json` pins (the Rust core's `mod golden` writes it).
   * The golden records the whole decision; the gating Kotlin keeps (opt-out, nesting, the minimum
   * item count) is checked as far as the plan shows it.
   */
  /**
   * Lesson 0's content column (`.tutorial-column`: `width: 100%; max-width: 760px; align-self:
   * center`) stays a hoisted lazy wrapper, and on a screen wider than the column its lazy items sit
   * exactly where the eager column puts them: capped and centered, not stretched to the screen.
   */
  @Test
  @Config(qualifiers = "w1200dp-h800dp-mdpi")
  fun centeredColumnWrapperCapsAndCentersLazyItems() {
    val golden =
      com.google.aetherux.protocol.UIScreen.parseFrom(
        TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/00_overview_hub.pb")
      )
    val wrapperId = "n_6GHQV8"
    fun tag(
      n: com.google.aetherux.protocol.UINode,
      underWrapper: Boolean,
    ): com.google.aetherux.protocol.UINode {
      val b = n.toBuilder()
      if (underWrapper) b.setTestId(n.id)
      b.clearChildren()
      for (c in n.childrenList) b.addChildren(tag(c, n.id == wrapperId))
      return b.build()
    }
    val bytes = golden.toBuilder().setRoot(tag(golden.root, false)).build().toByteArray()
    val lazyStore = StateStore()
    val lazyVs = AetherHostState()
    applySerializedLayout(bytes, lazyVs, lazyStore)
    val eagerStore = StateStore()
    val eagerVs = AetherHostState()
    applySerializedLayout(bytes, eagerVs, eagerStore)
    val vp = lazyVs.getRawHandle()
    val wrapper = upbFindById(vp, wrapperId)
    val scrollView =
      UpbNode(com.google.aetherux.render.UpbTreeBridge.nativeTreeParent(vp, wrapper.handle))
    val plan = checkNotNull(planLazyScrollItems(vp, scrollView, lazyVs, lazyVs))
    assertThat(plan.wrapperHandle).isEqualTo(wrapper.handle)
    assertThat(plan.itemMaxWidthDp).isEqualTo(728f)
    val firstItem = UpbNode(plan.itemHandles[0]).id(vp)
    val lazyMode = mutableStateOf(true)
    val originalLazy = PerfFlags.lazyScrollByDefault
    fun firstItemBounds() =
      composeTestRule
        .onAllNodes(androidx.compose.ui.test.hasTestTag(firstItem), useUnmergedTree = true)
        .fetchSemanticsNodes()
        .first()
        .boundsInRoot
    try {
      PerfFlags.lazyScrollByDefault = true
      composeTestRule.setContent {
        val lazy = lazyMode.value
        key(lazy) {
          val vs = if (lazy) lazyVs else eagerVs
          RenderComposeNode(
            nodeId = checkNotNull(vs.getRootNodeId()),
            viewportState = vs,
            stateStore = if (lazy) lazyStore else eagerStore,
          )
        }
      }
      composeTestRule.waitForIdle()
      val lazyBounds = firstItemBounds()
      PerfFlags.lazyScrollByDefault = false
      lazyMode.value = false
      composeTestRule.waitForIdle()
      val eagerBounds = firstItemBounds()
      // mdpi: 1 px per dp. Capped well inside the 1200 dp screen, and centered.
      assertThat(eagerBounds.width).isAtMost(728f + 1f)
      assertThat(eagerBounds.left + eagerBounds.right).isWithin(2f).of(1200f)
      assertThat(lazyBounds.left).isWithin(1f).of(eagerBounds.left)
      assertThat(lazyBounds.width).isWithin(1f).of(eagerBounds.width)
    } finally {
      PerfFlags.lazyScrollByDefault = originalLazy
      lazyVs.close()
      eagerVs.close()
    }
  }

  @Test
  fun lazyScrollPlansMatchTheConformanceGolden() {
    val golden =
      org.json.JSONObject(findGoldenFile("conformance/testdata/lazy_scroll_plans.json").readText())
    var checked = 0
    for (route in golden.keys()) {
      runCatching { findGoldenFile("compilers/jsx/testdata/golden/aetherux/jsx/$route.pb") }
        .getOrNull() ?: continue
      val store = StateStore()
      val vs = AetherHostState()
      try {
        applySerializedLayout(
          TestLinker.goldenRoute("compilers/jsx/testdata/golden/aetherux/jsx/$route.pb"),
          vs,
          store,
        )
        val vp = vs.getRawHandle()
        val entries = golden.getJSONArray(route)
        for (i in 0 until entries.length()) {
          val entry = entries.getJSONObject(i)
          val svId = entry.getString("scroll_view")
          val where = "$route/$svId"
          val plan = planLazyScrollItems(vp, upbFindById(vp, svId), vs, vs, isVirtualized = false)
          if (entry.getBoolean("lazy")) {
            assertWithMessage("$where plans").that(plan).isNotNull()
            plan!!
            assertWithMessage("$where items").that(plan.size).isEqualTo(entry.getInt("items"))
            assertWithMessage("$where placeholders")
              .that((0 until plan.size).count { plan.placeholders[it] })
              .isEqualTo(entry.getInt("placeholders"))
            val wrapper = if (entry.isNull("wrapper")) "" else entry.getString("wrapper")
            assertWithMessage("$where wrapper")
              .that(if (plan.wrapperHandle == 0L) "" else UpbNode(plan.wrapperHandle).id(vp))
              .isEqualTo(wrapper)
            assertWithMessage("$where item_max_width")
              .that(plan.itemMaxWidthDp.toDouble())
              .isEqualTo(entry.optDouble("item_max_width", 0.0))
          } else {
            when (entry.getString("reason")) {
              // Decided by the gating around the planner.
              "Disabled",
              "Horizontal",
              "NestedUnbounded",
              "OptedOut" -> continue
              "BelowMinItems" -> {
                assertWithMessage("$where plans").that(plan).isNotNull()
                assertWithMessage("$where stays below the minimum")
                  .that(plan!!.size)
                  .isLessThan(PerfFlags.lazyScrollMinItems)
              }
              else -> assertWithMessage("$where stays eager").that(plan).isNull()
            }
          }
          checked++
        }
      } finally {
        vs.close()
      }
    }
    assertThat(checked).isAtLeast(18)
  }

  private fun feedItem(i: Int): com.google.aetherux.protocol.LiteralValue {
    fun s(v: String) =
      com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(v).build()
    return com.google.aetherux.protocol.LiteralValue.newBuilder()
      .setStructValue(
        com.google.aetherux.protocol.LiteralStruct.newBuilder()
          .putFields("id", s("feed_$i"))
          .putFields("title", s("Title $i"))
          .putFields("source", s("Source $i"))
          .putFields("category", s("Cat"))
          .putFields("time", s("${i}m"))
          .putFields("imageUrl", s("/images/bath.png"))
      )
      .build()
  }

  private fun feedList(range: IntRange) =
    com.google.aetherux.protocol.LiteralValue.newBuilder()
      .setListValue(
        com.google.aetherux.protocol.LiteralList.newBuilder().addAllItems(range.map(::feedItem))
      )
      .build()

  /**
   * Items appended to a feed above the viewport of a lazy ScrollView compose nothing off-screen,
   * and the viewport stays on the same item. Compose's cache window keeps its range as item
   * indices, which go stale on the insert; without re-anchoring, the next measure composed every
   * inserted card between the stale window start and the new first visible index.
   */
  @Test
  fun lazyScrollAppendAboveViewportComposesNoOffscreenItems() {
    val screen =
      com.google.aetherux.protocol.UIScreen.parseFrom(
        TestLinker.goldenRoute(
          "compilers/jsx/testdata/golden/aetherux/jsx/05_scroll_repeating_feeds.pb"
        )
      )
    val seeded =
      screen.toBuilder().putInitialState("news_feed", feedList(0..3)).build().toByteArray()
    val store = StateStore()
    val vs = AetherHostState()
    applySerializedLayout(seeded, vs, store)
    val vp = vs.getRawHandle()
    val composed = CopyOnWriteArrayList<String>()
    try {
      composeTestRule.setContent {
        androidx.compose.runtime.CompositionLocalProvider(
          com.google.aetherux.render.LocalRecompositionProbe provides
            { n ->
              composed.add(n.id(vp))
            }
        ) {
          RenderComposeNode(
            nodeId = checkNotNull(vs.getRootNodeId()),
            viewportState = vs,
            stateStore = store,
          )
        }
      }
      composeTestRule.waitForIdle()
      val state = checkNotNull(ScrollRegistry.getNodeScrollTarget("n_4I0ZXH")?.lazyListState)
      // Scroll into the second feed (`n_ygpW6z`), so the first feed (`n_IdtOoX`) is above.
      val plan = checkNotNull(planLazyScrollItems(vp, upbFindById(vp, "n_4I0ZXH"), vs, vs))
      val anchorKey = "id:n_ygpW6z:kfeed_2:n_c67cb2"
      val anchorIndex = plan.indexOfKey(vp, anchorKey, hint = 0)
      assertThat(anchorIndex).isAtLeast(0)
      composeTestRule.runOnIdle { runBlocking { state.scrollToItem(anchorIndex, 70) } }
      composeTestRule.waitForIdle()
      assertThat(state.layoutInfo.visibleItemsInfo.first().key).isEqualTo(anchorKey)

      var len = 4
      for (step in 1..2) {
        composed.clear()
        val delta =
          com.google.aetherux.protocol.StateDelta.newBuilder()
            .addOperations(
              com.google.aetherux.protocol.StatePatchOperation.newBuilder()
                .setOp(com.google.aetherux.protocol.PatchOpType.PATCH_OP_ADD)
                .setStatePath("news_feed")
                .setValue(feedList(len until len + 20))
            )
            .build()
        composeTestRule.runOnUiThread {
          store.applyStateDelta(delta.toByteArray())
          vs.applyChangedKeys(listOf("news_feed"))
        }
        composeTestRule.waitForIdle()
        len += 20
        assertWithMessage("append $step composed off-screen cards of the feed above")
          .that(composed.filter { it.startsWith("n_IdtOoX:") })
          .isEmpty()
        assertThat(state.firstVisibleItemIndex).isEqualTo(anchorIndex + 20 * step)
        assertThat(state.firstVisibleItemScrollOffset).isEqualTo(70)
        assertThat(state.layoutInfo.visibleItemsInfo.first().key).isEqualTo(anchorKey)
      }
    } finally {
      ScrollRegistry.unregisterNodeScrollTarget("n_4I0ZXH")
      vs.close()
    }
  }

  @Test
  fun testCanvas2DAndAnimatedSvgRenderViaAe2dDisplayList() {
    val vp = AetherHostState()
    val store = StateStore()
    try {
      val constDouble = { v: Double ->
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setConstExpr(com.google.api.expr.v1alpha1.Constant.newBuilder().setDoubleValue(v))
          .build()
      }
      val constStr = { s: String ->
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setConstExpr(com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue(s))
          .build()
      }

      val canvasNode =
        uiNode("canvas_2d", NodeType.NODE_TYPE_CANVAS) { n ->
          n.setCanvas2D(
            com.google.aetherux.protocol.Canvas2DConfig.newBuilder()
              .setWidth(constDouble(200.0))
              .setHeight(constDouble(100.0))
              .setAnimate(false)
              .setDrawFn("drawTestCanvas")
          )
        }

      val svgNode =
        uiNode("svg_anim", NodeType.NODE_TYPE_SVG) { n ->
          n.setSvgElement(
            com.google.aetherux.protocol.SvgElement.newBuilder()
              .setType(com.google.aetherux.protocol.SvgElementType.SVG_ELEMENT_TYPE_SVG)
              .setViewBox("0 0 100 100")
              .setAnimate(true)
              .addChildren(
                com.google.aetherux.protocol.SvgElement.newBuilder()
                  .setType(com.google.aetherux.protocol.SvgElementType.SVG_ELEMENT_TYPE_CIRCLE)
                  .setCx(constDouble(50.0))
                  .setCy(constDouble(50.0))
                  .setR(constDouble(20.0))
                  .setFill(constStr("#ff0000"))
                  .addChildren(
                    com.google.aetherux.protocol.SvgElement.newBuilder()
                      .setType(com.google.aetherux.protocol.SvgElementType.SVG_ELEMENT_TYPE_ANIMATE)
                      .setAttributeName("r")
                      .addValues("10")
                      .addValues("40")
                      .setDurMs(1000)
                      .setRepeatCount(-1f)
                  )
              )
          )
        }

      val root =
        uiNode("root", NodeType.NODE_TYPE_STACK) {
          it.addChildren(canvasNode)
          it.addChildren(svgNode)
        }

      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("canvas_svg_test")
          .setScriptModule(
            "function drawTestCanvas(ctx, f) { ctx.fillStyle = '#00ff00'; ctx.fillRect(10, 10, 80, 40); }"
          )
          .setRoot(root)
          .build()

      applySerializedLayout(TestLinker.linked(screen), vp, store)
      val rawVp = vp.getRawHandle()

      val upbCanvas = com.google.aetherux.render.upbFindById(rawVp, "canvas_2d")
      val canvasInfo = upbCanvas.canvas2DInfo(rawVp)
      assertThat(canvasInfo.width).isEqualTo(200f)
      assertThat(canvasInfo.height).isEqualTo(100f)

      val canvasAe2d =
        upbCanvas.evalCanvasDisplayList(
          rawVp,
          width = 200.0,
          height = 100.0,
          dpr = 1.0,
          tSec = 0.0,
          dtSec = 0.016,
          isTrusted = true,
        )
      assertThat(canvasAe2d).isNotNull()
      assertThat(canvasAe2d!!.size).isGreaterThan(12)

      val bmp =
        android.graphics.Bitmap.createBitmap(200, 100, android.graphics.Bitmap.Config.ARGB_8888)
      val androidCanvas = android.graphics.Canvas(bmp)
      com.google.aetherux.render.Ae2dCanvasPlayer.render(canvasAe2d, androidCanvas)
      assertThat(bmp.getPixel(30, 30)).isEqualTo(0xFF00FF00.toInt())

      val upbSvg = com.google.aetherux.render.upbFindById(rawVp, "svg_anim")
      val svgInfo = upbSvg.svgAnimationInfo(rawVp)
      assertThat(svgInfo.isAnimated).isTrue()

      val svgT0 = upbSvg.evalSvgDisplayList(rawVp, 100f, 100f, tSec = 0.0)
      val svgTHalf = upbSvg.evalSvgDisplayList(rawVp, 100f, 100f, tSec = 0.5)
      assertThat(svgT0).isNotNull()
      assertThat(svgTHalf).isNotNull()
      assertThat(svgT0!!.toList()).isNotEqualTo(svgTHalf!!.toList())
    } finally {
      vp.close()
    }
  }
}
