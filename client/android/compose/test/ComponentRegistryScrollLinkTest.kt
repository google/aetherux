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

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import com.google.aetherux.protocol.LayoutDirection
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.StackDirection
import com.google.aetherux.render.LazyListOffsetEstimator
import com.google.common.truth.Truth.assertThat
import kotlinx.coroutines.runBlocking
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Scroll-linked state (STATE_SEMANTICS.md §13) of a horizontal scroll view in RTL: the leading
 * (right) edge is 0, the offset grows toward the logical end, and it is clamped at both ends.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ComponentRegistryScrollLinkTest : ComponentRegistryTestBase() {

  @Test
  fun rtlHorizontalScrollWritesTheLogicalOffset() {
    val root =
      uiNode("rtl_feed", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setTestId("rtl_feed")
        sv.setScrollOffsetKey("x")
        sv.setScrollProgressKey("p")
        sv.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setDirection(StackDirection.STACK_DIRECTION_HORIZONTAL)
            .setLayoutDirection(LayoutDirection.LAYOUT_DIRECTION_RTL)
            .setWidth(dpValue(300f))
            .setHeight(dpValue(50f))
        )
        for (i in 0 until 10) {
          sv.addChildren(
            uiNode("rtl_item_$i", NodeType.NODE_TYPE_BOX) { c ->
              c.setTestId("rtl_item_$i")
              c.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(100f))
                  .setHeight(dpValue(50f))
              )
            }
          )
        }
      }
    val store = render(root)
    fun offset() = store.getState("x")?.toFloat()
    fun progress() = store.getState("p")?.toFloat()

    // The first item sits at the leading (right) edge, and nothing has scrolled.
    val first = composeTestRule.onNodeWithTag("rtl_item_0").fetchSemanticsNode().positionInRoot.x
    val second = composeTestRule.onNodeWithTag("rtl_item_1").fetchSemanticsNode().positionInRoot.x
    assertThat(first).isGreaterThan(second)
    assertThat(offset()).isEqualTo(0f)
    assertThat(progress()).isEqualTo(0f)

    // Dragging rightwards reveals the logical end: the offset grows.
    composeTestRule.onNodeWithTag("rtl_feed").performTouchInput { swipeRight() }
    composeTestRule.waitForIdle()
    assertThat(offset()).isGreaterThan(0f)

    // Clamped at the logical end: 1000dp of content in a 300dp viewport.
    repeat(6) {
      composeTestRule.onNodeWithTag("rtl_feed").performTouchInput { swipeRight() }
      composeTestRule.waitForIdle()
    }
    assertThat(offset()).isEqualTo(700f)
    assertThat(progress()).isEqualTo(1f)

    // And at the leading edge.
    repeat(8) {
      composeTestRule.onNodeWithTag("rtl_feed").performTouchInput { swipeLeft() }
      composeTestRule.waitForIdle()
    }
    assertThat(offset()).isEqualTo(0f)
    assertThat(progress()).isEqualTo(0f)
  }

  /**
   * A lazy list with mixed row heights reports the exact offset once its rows have been laid out
   * (`LAZY_OFFSET_VECTORS`): the estimator caches each row's measured size instead of counting the
   * rows above the viewport at the mean of the visible ones.
   */
  @Test
  fun lazyListOffsetCountsMeasuredRowSizes() {
    val heights = List(30) { listOf(100, 40, 200, 40)[it % 4] }
    lateinit var state: LazyListState
    composeTestRule.setContent {
      state = rememberLazyListState()
      LazyColumn(state = state, modifier = Modifier.height(androidx.compose.ui.unit.Dp(300f))) {
        items(heights.size) { i ->
          Box(Modifier.fillMaxWidth().height(androidx.compose.ui.unit.Dp(heights[i].toFloat())))
        }
      }
    }
    composeTestRule.waitForIdle()
    val estimator = LazyListOffsetEstimator()
    val density = 3f // xxhdpi
    assertThat(composeTestRule.runOnIdle { estimator.sample(state) }?.first).isEqualTo(0f)
    // Walk down a row at a time so every row above the viewport gets laid out.
    for (target in 1..7) {
      runBlocking { state.scrollToItem(target, 0) }
      composeTestRule.waitForIdle()
      composeTestRule.runOnIdle { estimator.sample(state) }
    }
    runBlocking { state.scrollToItem(7, 30) }
    composeTestRule.waitForIdle()
    val sample = composeTestRule.runOnIdle { estimator.sample(state) }
    val exact = heights.take(7).sum() * density + 30f
    assertThat(sample?.first).isEqualTo(exact)
    // The content is exact too once every row has been seen: walk to the end.
    for (target in 8 until heights.size) {
      runBlocking { state.scrollToItem(target, 0) }
      composeTestRule.waitForIdle()
      composeTestRule.runOnIdle { estimator.sample(state) }
    }
    runBlocking { state.scrollToItem(7, 30) }
    composeTestRule.waitForIdle()
    val settled = composeTestRule.runOnIdle { estimator.sample(state) }
    assertThat(settled?.first).isEqualTo(exact)
    assertThat(settled?.second).isEqualTo((heights.sum() - 300) * density)
  }

  /**
   * A scroll transition (§13) fades a node by its phase in the scroll view's viewport: half
   * hidden past the trailing edge is half the effect, fully visible is the identity.
   */
  @Test
  fun scrollTransitionFadesByThePhaseInTheViewport() {
    fun box(id: String, height: Float, color: Long, transition: Boolean) =
      uiNode(id, NodeType.NODE_TYPE_BOX) { c ->
        c.setTestId(id)
        c.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpValue(300f))
            .setHeight(dpValue(height))
            .setBackgroundColor(
              com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(color.toInt())
            )
        )
        if (transition) {
          val faded = com.google.aetherux.protocol.ScrollTransitionEffect.newBuilder().setOpacity(0f)
          c.setScrollTransition(
            com.google.aetherux.protocol.ScrollTransition.newBuilder()
              .setLeading(faded)
              .setTrailing(faded)
          )
        }
      }
    val root =
      uiNode("st_feed", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setTestId("st_feed")
        sv.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpValue(300f))
            .setHeight(dpValue(300f))
        )
        sv.addChildren(box("st_spacer", 250f, 0xFFFFFFFF, false))
        sv.addChildren(box("st_card", 100f, 0xFFFF0000, true))
        sv.addChildren(box("st_tail", 600f, 0xFFFFFFFF, false))
      }
    render(root)
    composeTestRule.waitForIdle()
    // The card spans 250..350 dp in a 300 dp viewport: half hidden past the trailing edge, so
    // half faded over the white spacer behind the scroll view's background.
    fun cardPixel(): Int {
      val bounds = composeTestRule.onNodeWithTag("st_card").fetchSemanticsNode().boundsInRoot
      val bitmap = composeTestRule.onRoot().captureToImage().asAndroidBitmap()
      return bitmap.getPixel(bounds.center.x.toInt(), (bounds.top + 10f).toInt())
    }
    fun distanceFromRed(p: Int): Int {
      val r = android.graphics.Color.red(p)
      val g = android.graphics.Color.green(p)
      val b = android.graphics.Color.blue(p)
      return maxOf(255 - r, g, b)
    }
    assertThat(distanceFromRed(cardPixel())).isGreaterThan(60)
    // Scrolled fully into view: the identity.
    composeTestRule.onNodeWithTag("st_feed").performTouchInput {
      swipe(center, center.copy(y = center.y - 300f), 300)
    }
    composeTestRule.waitForIdle()
    assertThat(distanceFromRed(cardPixel())).isLessThan(16)
  }

  /**
   * Horizontal-only swipe handlers (`DRAG_AXIS_HORIZONTAL`) inside a vertical `ScrollView` must
   * yield vertical pans so scrolling still works, while recognizing horizontal left/right swipes.
   */
  @Test
  fun horizontalSwipeRowCoexistsWithVerticalScrollView() {
    fun setStateAction(trigger: String, key: String, value: String) =
      com.google.aetherux.protocol.Action.newBuilder()
        .setTrigger(trigger)
        .addCommands(
          com.google.aetherux.protocol.Command.newBuilder()
            .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
            .setSetStateParams(
              com.google.aetherux.protocol.SetStateParams.newBuilder()
                .setKey(key)
                .setValue(
                  com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(value)
                )
            )
        )
        .build()

    val root =
      uiNode("swipe_feed", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
        sv.setTestId("swipe_feed")
        sv.setScrollOffsetKey("feedScrollY")
        sv.setLayoutStyle(
          com.google.aetherux.protocol.LayoutStyle.newBuilder()
            .setWidth(dpValue(300f))
            .setHeight(dpValue(300f))
        )
        for (i in 0 until 8) {
          sv.addChildren(
            uiNode("row_$i", NodeType.NODE_TYPE_BOX) { row ->
              row.setTestId("row_$i")
              row.setLayoutStyle(
                com.google.aetherux.protocol.LayoutStyle.newBuilder()
                  .setWidth(dpValue(300f))
                  .setHeight(dpValue(100f))
              )
              row.setGesture(
                com.google.aetherux.protocol.GestureConfig.newBuilder()
                  .setDragAxis(com.google.aetherux.protocol.DragAxis.DRAG_AXIS_HORIZONTAL)
              )
              row.addActions(setStateAction("onSwipeLeft", "swipe_result", "left_$i"))
              row.addActions(setStateAction("onSwipeRight", "swipe_result", "right_$i"))
            }
          )
        }
      }

    val store = render(root)
    composeTestRule.waitForIdle()
    assertThat(store.getState("feedScrollY")?.toFloatOrNull() ?: 0f).isEqualTo(0f)

    // 1. Vertical drag starting directly on a swipeable row must scroll the ScrollView and NOT
    // fire horizontal swipe actions.
    composeTestRule.onNodeWithTag("row_1").performTouchInput {
      swipe(center, center.copy(y = center.y - 220f), 200)
    }
    composeTestRule.waitForIdle()
    assertThat(store.getState("feedScrollY")?.toFloatOrNull() ?: 0f).isGreaterThan(20f)
    assertThat(store.getState("swipe_result")).isNull()

    // 2. Horizontal swipes on a visible row must dispatch onSwipeLeft and onSwipeRight.
    composeTestRule.onNodeWithTag("row_2").performTouchInput {
      swipe(center, center.copy(x = center.x - 180f), 150)
    }
    composeTestRule.waitForIdle()
    assertThat(store.getState("swipe_result")).isEqualTo("left_2")

    composeTestRule.onNodeWithTag("row_2").performTouchInput {
      swipe(center, center.copy(x = center.x + 180f), 150)
    }
    composeTestRule.waitForIdle()
    assertThat(store.getState("swipe_result")).isEqualTo("right_2")
  }
}
