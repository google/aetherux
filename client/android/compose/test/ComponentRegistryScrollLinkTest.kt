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

import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
import com.google.aetherux.protocol.LayoutDirection
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.StackDirection
import com.google.common.truth.Truth.assertThat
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
}
