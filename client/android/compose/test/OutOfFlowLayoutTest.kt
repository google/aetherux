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
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.dp
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.protocol.CssAlign
import com.google.aetherux.protocol.CssDisplay
import com.google.aetherux.protocol.DimensionValue
import com.google.aetherux.protocol.EdgeInsets
import com.google.aetherux.protocol.LayoutStyle
import com.google.aetherux.protocol.OverflowMode
import com.google.aetherux.protocol.PositionType
import com.google.aetherux.protocol.StackDirection
import com.google.aetherux.protocol.UINode
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.common.truth.Truth.assertWithMessage
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Out-of-flow children, scrolling rows and column buttons, beyond what the shared bounds corpus
 * (`conformance/testdata/flex_layout_corpus.json`) can say: percentages, scrolling and touch. Every
 * expected box was measured in Chrome with the framework's own CSS rules, in a 360x640 screen.
 * Each case runs on the standard renderer and on the production fast path.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-mdpi")
class OutOfFlowLayoutTest : AetherHostTestBase() {

  private class Mount(val id: Int, val root: UINode, val viewport: AetherHostState) {
    val store = StateStore()
  }

  private val mount = mutableStateOf<Mount?>(null)
  private var mounts = 0
  private var navigated: String? = null
  private val listener =
    object : NavigationListener {
      override fun onNavigate(url: String, replace: Boolean) {
        navigated = url
      }

      override fun onTitleChanged(title: String) {}
    }

  /** Runs [check] with [root] on screen, on both renderers. */
  private fun onBothPaths(root: UINode, check: (String) -> Unit) {
    if (mounts == 0) {
      composeTestRule.setContent {
        Box(Modifier.size(360.dp, 640.dp).testTag("screen")) {
          mount.value?.let {
            key(it.id) {
              RenderComposeNode(
                nodeId = it.root.id,
                viewportState = it.viewport,
                stateStore = it.store,
                navigationListener = listener,
              )
            }
          }
        }
      }
    }
    val fastFlags =
      listOf(
        "leanComposeNode",
        "flattenBoxStack",
        "lazyScrollByDefault",
        "flatCanvasLists",
        "fastText",
      )
    val saved = fastFlags.associateWith { PerfFlags.get(it)!! }
    try {
      for (fast in listOf(false, true)) {
        for (flag in fastFlags) PerfFlags.set(flag, fast)
        navigated = null
        val next = Mount(++mounts, root, trustedViewportState())
        applyTestScreen(next.viewport, next.store, root)
        composeTestRule.runOnUiThread { mount.value = next }
        composeTestRule.waitForIdle()
        check(if (fast) "fast path" else "standard")
      }
    } finally {
      for ((flag, value) in saved) PerfFlags.set(flag, value)
    }
  }

  private fun assertBox(path: String, id: String, x: Float, y: Float, w: Float, h: Float) {
    val node = composeTestRule.onNodeWithTag(id, useUnmergedTree = true).fetchSemanticsNode()
    val at = node.positionInRoot
    assertWithMessage("$path $id")
      .that(listOf(at.x, at.y, node.size.width.toFloat(), node.size.height.toFloat()))
      .isEqualTo(listOf(x, y, w, h))
  }

  private fun tap(x: Float, y: Float) {
    composeTestRule.onNodeWithTag("screen").performTouchInput { click(Offset(x, y)) }
    composeTestRule.waitForIdle()
  }

  // --- Node builders ---

  private fun node(
    type: String,
    id: String,
    vararg children: UINode,
    url: String = "",
    style: LayoutStyle.Builder.() -> Unit = {},
  ) =
    uiNode(id, nt(type)) {
      it.setTestId(id)
      if (url.isNotEmpty()) it.setUrl(url)
      it.setLayoutStyle(LayoutStyle.newBuilder().apply(style))
      for (child in children) it.addChildren(child)
    }

  private fun box(id: String, w: Float, h: Float, style: LayoutStyle.Builder.() -> Unit = {}) =
    node("BOX", id) {
      setWidth(dpDim(w))
      setHeight(dpDim(h))
      style()
    }

  private fun LayoutStyle.Builder.row() {
    setDirection(StackDirection.STACK_DIRECTION_HORIZONTAL)
  }

  private fun LayoutStyle.Builder.inset(
    type: PositionType,
    left: DimensionValue? = null,
    top: DimensionValue? = null,
    right: DimensionValue? = null,
    bottom: DimensionValue? = null,
  ) {
    setPosition(type)
    val edges = EdgeInsets.newBuilder()
    if (left != null) edges.setLeft(left)
    if (top != null) edges.setTop(top)
    if (right != null) edges.setRight(right)
    if (bottom != null) edges.setBottom(bottom)
    setInset(edges)
  }

  private fun LayoutStyle.Builder.absolute(
    left: Float? = null,
    top: Float? = null,
    right: Float? = null,
    bottom: Float? = null,
  ) =
    inset(
      PositionType.POSITION_TYPE_ABSOLUTE,
      left?.let(::dpDim),
      top?.let(::dpDim),
      right?.let(::dpDim),
      bottom?.let(::dpDim),
    )

  private fun allEdges(v: DimensionValue) =
    EdgeInsets.newBuilder().setLeft(v).setTop(v).setRight(v).setBottom(v)

  private fun autoDim() = DimensionValue.newBuilder().setAuto(true).build()

  // --- Out of flow ---

  @Test
  fun menuBelowAShortBoxIsAsTallAsItsContent() {
    val root =
      node(
        "BOX",
        "root",
        node(
          "STACK",
          "menu",
          node("STACK", "first", box("label", 70f, 20f)) { setHeight(dpDim(60f)) },
          box("second", 50f, 60f),
        ) {
          inset(PositionType.POSITION_TYPE_ABSOLUTE, left = dpDim(0f), top = pctDim(1f))
        },
      ) {
        setWidth(dpDim(200f))
        setHeight(dpDim(40f))
      }
    onBothPaths(root) {
      assertBox(it, "menu", 0f, 40f, 70f, 120f)
      assertBox(it, "first", 0f, 40f, 70f, 60f)
      assertBox(it, "second", 0f, 100f, 50f, 60f)
    }
  }

  @Test
  fun halfwayDockIsAsWideAsItsItemsNeed() {
    // Between `left: 50%` and the edge there is 180, but its items need 300.
    fun dock(maxWidth: Float) =
      node(
        "STACK",
        "root",
        node("STACK", "dock", box("a", 100f, 30f), box("b", 100f, 30f), box("c", 100f, 30f)) {
          row()
          setOverflowX(OverflowMode.OVERFLOW_MODE_AUTO)
          setMaxWidth(dpDim(maxWidth))
          inset(PositionType.POSITION_TYPE_FIXED, left = pctDim(0.5f), bottom = dpDim(16f))
        },
      ) {
        setWidth(dpDim(360f))
        setHeight(dpDim(640f))
      }
    onBothPaths(dock(maxWidth = 340f)) {
      assertBox(it, "dock", 180f, 594f, 300f, 30f)
      assertBox(it, "c", 380f, 594f, 100f, 30f)
    }
    onBothPaths(dock(maxWidth = 252f)) {
      assertBox(it, "dock", 180f, 594f, 252f, 30f)
      assertBox(it, "c", 348f, 594f, 84f, 30f)
    }
  }

  @Test
  fun pillWithAClippedGrowingLabelIsAsWideAsTheLabel() {
    val label =
      node("BOX", "label", box("text", 70f, 20f)) {
        setFlexGrow(1f)
        setMinWidth(dpDim(0f))
        setOverflow(OverflowMode.OVERFLOW_MODE_HIDDEN)
      }
    val root =
      node(
        "STACK",
        "root",
        node("STACK", "pill", label, box("arrow", 20f, 20f)) {
          row()
          inset(PositionType.POSITION_TYPE_FIXED, left = pctDim(0.5f), top = dpDim(14f))
        },
      ) {
        setWidth(dpDim(360f))
        setHeight(dpDim(640f))
      }
    onBothPaths(root) {
      assertBox(it, "pill", 180f, 14f, 90f, 20f)
      assertBox(it, "label", 180f, 14f, 70f, 20f)
      assertBox(it, "arrow", 250f, 14f, 20f, 20f)
    }
  }

  @Test
  fun insetsAreFromThePaddingBoxOfABoxAndAStack() {
    for (type in listOf("BOX", "STACK")) {
      val root =
        node(
          type,
          "root",
          box("corner", 20f, 20f) { absolute(top = 0f, right = 0f) },
          node("BOX", "fill") { absolute(0f, 0f, 0f, 0f) },
          box("centered", 40f, 20f) {
            absolute(0f, 0f, 0f, 0f)
            setMargin(allEdges(autoDim()))
          },
          node("BOX", "capped") {
            absolute(left = 0f, top = 0f, right = 0f)
            setHeight(dpDim(20f))
            setMaxWidth(dpDim(80f))
          },
          box("static", 20f, 20f) { setPosition(PositionType.POSITION_TYPE_ABSOLUTE) },
        ) {
          setWidth(dpDim(200f))
          setHeight(dpDim(100f))
          setPadding(allEdges(dpDim(10f)))
        }
      onBothPaths(root) {
        assertBox("$type $it", "corner", 180f, 0f, 20f, 20f)
        assertBox("$type $it", "fill", 0f, 0f, 200f, 100f)
        assertBox("$type $it", "centered", 80f, 40f, 40f, 20f)
        assertBox("$type $it", "capped", 0f, 0f, 80f, 20f)
        assertBox("$type $it", "static", 10f, 10f, 20f, 20f)
      }
    }
  }

  @Test
  fun fixedChildOutsideItsParentTakesTouches() {
    val root =
      node(
        "BOX",
        "root",
        node(
          "BOX",
          "inner",
          node("BOX", "dock", url = "/dock") {
            setWidth(dpDim(80f))
            setHeight(dpDim(30f))
            inset(PositionType.POSITION_TYPE_FIXED, left = dpDim(20f), bottom = dpDim(16f))
          },
        ) {
          setWidth(dpDim(120f))
          setHeight(dpDim(60f))
        },
      ) {
        setWidth(dpDim(320f))
        setHeight(dpDim(200f))
      }
    onBothPaths(root) {
      assertBox(it, "dock", 20f, 594f, 80f, 30f)
      tap(200f, 609f)
      assertWithMessage("$it beside the dock").that(navigated).isNull()
      tap(60f, 609f)
      assertWithMessage("$it on the dock").that(navigated).isEqualTo("/dock")
    }
  }

  @Test
  fun fixedChildStaysPutWhileItsParentScrolls() {
    val root =
      node(
        "STACK",
        "page",
        box("tall", 100f, 900f),
        node("BOX", "host", box("fab", 40f, 40f) {
          inset(PositionType.POSITION_TYPE_FIXED, right = dpDim(16f), bottom = dpDim(16f))
        }) { setHeight(dpDim(10f)) },
      ) {
        setWidth(dpDim(360f))
        setHeight(dpDim(640f))
        setOverflowY(OverflowMode.OVERFLOW_MODE_AUTO)
      }
    onBothPaths(root) {
      assertBox(it, "fab", 304f, 584f, 40f, 40f)
      composeTestRule.onNodeWithTag("screen").performTouchInput {
        down(Offset(180f, 500f))
        moveBy(Offset(0f, -60f))
        moveBy(Offset(0f, -100f))
        up()
      }
      composeTestRule.waitForIdle()
      val tall = composeTestRule.onNodeWithTag("tall", useUnmergedTree = true).fetchSemanticsNode()
      assertWithMessage("$it scrolled").that(tall.positionInRoot.y).isLessThan(-50f)
      assertBox(it, "fab", 304f, 584f, 40f, 40f)
    }
  }

  // --- Buttons ---

  @Test
  fun columnButtonStacksItsChildren() {
    fun button(gap: Float?) =
      node(
        "STACK",
        "root",
        node(
          "BUTTON",
          "button",
          node("STACK", "icon", box("glyph", 40f, 20f)),
          box("label", 60f, 10f),
        ) {
          setDisplay(CssDisplay.CSS_DISPLAY_FLEX)
          setDirection(StackDirection.STACK_DIRECTION_VERTICAL)
          setPadding(allEdges(dpDim(10f)))
          setMinHeight(dpDim(0f))
          if (gap != null) setGap(dpDim(gap))
        },
      ) {
        setWidth(dpDim(300f))
        setAlignItems(CssAlign.CSS_ALIGN_FLEX_START)
      }
    onBothPaths(button(gap = 4f)) {
      assertBox(it, "button", 0f, 0f, 80f, 54f)
      assertBox(it, "icon", 20f, 10f, 40f, 20f)
      assertBox(it, "label", 10f, 34f, 60f, 10f)
    }
    // Web's `button` rule spaces its children by 8px.
    onBothPaths(button(gap = null)) {
      assertBox(it, "button", 0f, 0f, 80f, 58f)
      assertBox(it, "label", 10f, 38f, 60f, 10f)
    }
  }

  // --- Scrolling rows ---

  private fun scrollingRow(vararg items: UINode, style: LayoutStyle.Builder.() -> Unit = {}) =
    node(
      "STACK",
      "root",
      node("STACK", "row", *items) {
        row()
        setOverflowX(OverflowMode.OVERFLOW_MODE_AUTO)
        style()
      },
    ) {
      setWidth(dpDim(200f))
    }

  @Test
  fun rowWithOverflowAutoScrollsSideways() {
    val root =
      scrollingRow(
        box("a", 120f, 30f) { setFlexShrink(0f) },
        box("b", 120f, 30f) { setFlexShrink(0f) },
      ) {
        setGap(dpDim(10f))
        setPadding(allEdges(dpDim(5f)))
      }
    onBothPaths(root) {
      assertBox(it, "row", 0f, 0f, 200f, 40f)
      assertBox(it, "a", 5f, 5f, 120f, 30f)
      assertBox(it, "b", 135f, 5f, 120f, 30f)
      composeTestRule.onNodeWithTag("row", useUnmergedTree = true).performTouchInput { swipeLeft() }
      composeTestRule.waitForIdle()
      // 260 of content in a 200 wide row: it scrolls by 60 and stops.
      assertBox(it, "b", 75f, 5f, 120f, 30f)
      assertBox(it, "row", 0f, 0f, 200f, 40f)
    }
  }

  @Test
  fun rowWithOverflowAutoScrollsASingleChild() {
    val wide =
      node("STACK", "wide", box("a", 180f, 30f), box("b", 180f, 30f)) {
        row()
        setFlexShrink(0f)
      }
    onBothPaths(scrollingRow(wide)) {
      assertBox(it, "row", 0f, 0f, 200f, 30f)
      assertBox(it, "b", 180f, 0f, 180f, 30f)
      composeTestRule.onNodeWithTag("row", useUnmergedTree = true).performTouchInput { swipeLeft() }
      composeTestRule.waitForIdle()
      assertBox(it, "b", 20f, 0f, 180f, 30f)
    }
  }

  @Test
  fun rowWithOverflowAutoStillFlexesItsItems() {
    onBothPaths(scrollingRow(box("a", 120f, 30f), box("b", 120f, 30f))) {
      assertBox(it, "a", 0f, 0f, 100f, 30f)
      assertBox(it, "b", 100f, 0f, 100f, 30f)
    }
    val grow =
      node("BOX", "a") {
        setFlexGrow(1f)
        setHeight(dpDim(30f))
      }
    onBothPaths(scrollingRow(grow, box("b", 50f, 30f))) {
      assertBox(it, "a", 0f, 0f, 150f, 30f)
      assertBox(it, "b", 150f, 0f, 50f, 30f)
    }
  }

  @Test
  fun nestedScrollViewInAFixedCardIsAsTallAsItsContent() {
    val strip =
      node("SCROLL_VIEW", "strip", box("one", 200f, 50f), box("two", 200f, 50f)) {
        row()
        setWidth(pctDim(1f))
      }
    val card =
      node(
        "STACK",
        "card",
        node("STACK", "group", box("label", 50f, 20f), strip) {
          setAlignItems(CssAlign.CSS_ALIGN_FLEX_START)
          setWidth(pctDim(1f))
        },
        box("after", 60f, 30f),
      ) {
        inset(
          PositionType.POSITION_TYPE_FIXED,
          left = dpDim(12f),
          right = dpDim(12f),
          bottom = dpDim(12f),
        )
        setMaxHeight(dpDim(300f))
        setOverflowY(OverflowMode.OVERFLOW_MODE_AUTO)
        setPadding(allEdges(dpDim(10f)))
      }
    val root =
      node("STACK", "root", card) {
        setWidth(dpDim(360f))
        setHeight(dpDim(640f))
      }
    onBothPaths(root) {
      assertBox(it, "card", 12f, 508f, 336f, 120f)
      assertBox(it, "group", 22f, 518f, 316f, 70f)
      assertBox(it, "strip", 22f, 538f, 316f, 50f)
      assertBox(it, "one", 22f, 538f, 200f, 50f)
      assertBox(it, "two", 222f, 538f, 200f, 50f)
      assertBox(it, "after", 22f, 588f, 60f, 30f)
    }
  }
}
