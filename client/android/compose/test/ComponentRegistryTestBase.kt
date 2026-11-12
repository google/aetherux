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

import androidx.activity.ComponentActivity
import androidx.compose.runtime.key
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.render.MediaPrewarm
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.common.truth.Truth.assertThat
import org.junit.BeforeClass
import org.junit.Rule

/**
 * Shared fixture for the ComponentRegistry suites: the Compose rule, the native library load and
 * the arena helpers.
 */
abstract class ComponentRegistryTestBase {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  companion object {
    /**
     * Per-channel difference under which two pixels count as equal in the flat parity test: absorbs
     * edge antialiasing and gradient dithering between the two draw paths.
     */
    const val PARITY_TOLERANCE = 24

    /** Share of an item's pixels allowed above [PARITY_TOLERANCE] (glyph antialiasing). */
    const val PARITY_MAX_DIFFERING = 0.02

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  // --- Arena helpers (mirrors UiViewportCanvasTest) ---------------------------

  protected fun lit(s: String) =
    com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(s).build()

  protected fun uiNode(
    id: String,
    type: NodeType,
    props: Map<String, String> = emptyMap(),
    build: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.UINode {
    val b = com.google.aetherux.protocol.UINode.newBuilder().setId(id).setType(type)
    for ((k, v) in props) {
      b.putComponentProps(k, lit(v))
    }
    build(b)
    return b.build()
  }

  protected fun applyTestScreen(
    viewportState: UiViewportState,
    stateStore: StateStore,
    root: com.google.aetherux.protocol.UINode,
    screenId: String = "test_screen",
  ) {
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder().setScreenId(screenId).setRoot(root).build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)
  }

  /** Renders [root] as the whole screen and returns the store for assertions. */
  protected fun render(
    root: com.google.aetherux.protocol.UINode,
    navigationListener: NavigationListener? = null,
    trusted: Boolean = false,
  ): StateStore {
    val stateStore = StateStore()
    val viewportState = UiViewportState()
    viewportState.isTrusted = trusted
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = root.id,
        viewportState = viewportState,
        stateStore = stateStore,
        navigationListener = navigationListener,
      )
    }
    composeTestRule.waitForIdle()
    return stateStore
  }

  /**
   * A typed [com.google.aetherux.protocol.Action] for [trigger] whose only command sets [key] to
   * [value]. Commands only and no `script_payload`, exactly like the button test above.
   */
  protected fun typedSetState(
    trigger: String,
    key: String,
    value: String,
  ): com.google.aetherux.protocol.Action =
    com.google.aetherux.protocol.Action.newBuilder()
      .setTrigger(trigger)
      .addCommands(
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
          .setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey(key)
              .setValue(lit(value))
          )
      )
      .build()

  protected fun option(label: String, value: String) =
    com.google.aetherux.protocol.SelectOption.newBuilder().setLabel(label).setValue(value)

  protected fun kindsOf(root: com.google.aetherux.protocol.UINode): Set<MediaPrewarm.Kind> {
    val viewportState = UiViewportState()
    applyTestScreen(viewportState, StateStore(), root)
    return MediaPrewarm.kindsInTree(viewportState.getRawHandle())
  }

  // --- Lazy-by-default vertical ScrollView (PerfFlags.lazyScrollByDefault) ---------------

  protected fun dpValue(v: Float) =
    com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v).build()

  protected fun verticalStyle() =
    com.google.aetherux.protocol.LayoutStyle.newBuilder()
      .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)

  /**
   * The shape every compiled route has: `ScrollView > STACK(gap 16, padding 16)` holding [rows]
   * text rows of [rowHeightDp] (ids `<scrollId>_row_<i>`, text `Row <i>`), plus [extraChildren]
   * appended after the rows.
   */
  protected fun paddedPage(
    scrollId: String,
    rows: Int,
    rowHeightDp: Float = 60f,
    extraChildren: List<com.google.aetherux.protocol.UINode> = emptyList(),
    leadingChildren: List<com.google.aetherux.protocol.UINode> = emptyList(),
    buildScroll: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.UINode =
    uiNode(scrollId, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
      sv.setLayoutStyle(verticalStyle())
      buildScroll(sv)
      sv.addChildren(
        uiNode("${scrollId}_stack", NodeType.NODE_TYPE_STACK) { stack ->
          stack.setLayoutStyle(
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
          leadingChildren.forEach { stack.addChildren(it) }
          for (i in 0 until rows) {
            stack.addChildren(
              uiNode("${scrollId}_row_$i", NodeType.NODE_TYPE_TEXT) {
                it.setTextValue("Row $i")
                if (rowHeightDp > 0f) {
                  it.setLayoutStyle(
                    com.google.aetherux.protocol.LayoutStyle.newBuilder()
                      .setHeight(dpValue(rowHeightDp))
                  )
                }
              }
            )
          }
          extraChildren.forEach { stack.addChildren(it) }
        }
      )
    }

  /** Runs [body] with [PerfFlags.lazyScrollByDefault] set to [value], then restores it. */
  protected fun <T> withLazyScrollByDefault(value: Boolean, body: () -> T): T {
    val original = PerfFlags.lazyScrollByDefault
    PerfFlags.lazyScrollByDefault = value
    try {
      return body()
    } finally {
      PerfFlags.lazyScrollByDefault = original
    }
  }

  // --- Flat canvas list host (PerfFlags.flatCanvasLists) ---------------------------------

  /** Runs [body] with [PerfFlags.flatCanvasLists] set to [value], then restores it. */
  protected fun <T> withFlatCanvasLists(value: Boolean, body: () -> T): T {
    val original = PerfFlags.flatCanvasLists
    PerfFlags.flatCanvasLists = value
    try {
      return body()
    } finally {
      PerfFlags.flatCanvasLists = original
    }
  }

  /** A header above a 360x400 dp vertical scroll page of [rows] rows, as one screen. */
  protected fun headerAndSizedList(
    scrollId: String,
    rows: Int,
    extra: List<com.google.aetherux.protocol.UINode> = emptyList(),
  ) =
    uiNode("${scrollId}_root", NodeType.NODE_TYPE_STACK) { root ->
      root.setLayoutStyle(verticalStyle())
      root.addChildren(
        uiNode("${scrollId}_header", NodeType.NODE_TYPE_TEXT) { it.setTextValue("Header") }
      )
      extra.forEach { root.addChildren(it) }
      root.addChildren(
        paddedPage(scrollId, rows = rows, rowHeightDp = 0f) {
          it.setLayoutStyle(verticalStyle().setWidth(dpValue(360f)).setHeight(dpValue(400f)))
        }
      )
    }

  protected fun measureAndLayout(view: android.view.View) {
    view.measure(
      android.view.View.MeasureSpec.makeMeasureSpec(1080, android.view.View.MeasureSpec.EXACTLY),
      android.view.View.MeasureSpec.makeMeasureSpec(1920, android.view.View.MeasureSpec.AT_MOST),
    )
    view.layout(0, 0, view.measuredWidth, view.measuredHeight)
  }

  /**
   * WS9: the same ScrollView slot rendering a new screen (new node handle) starts at the top: the
   * scroll state is keyed to the handle, so no deferred `scrollTo(0)` is needed.
   */
  protected fun assertReusedScrollViewStartsAtTop(lazy: Boolean) {
    val scrollId = "reuse_page_${System.nanoTime()}"
    withLazyScrollByDefault(lazy) {
      try {
        val stateStore = StateStore()
        val viewportState = UiViewportState()
        applyTestScreen(viewportState, stateStore, paddedPage(scrollId, rows = 40))
        composeTestRule.setContent {
          RenderComposeNode(
            nodeId = scrollId,
            viewportState = viewportState,
            stateStore = stateStore,
          )
        }
        composeTestRule.waitForIdle()
        val first = ScrollRegistry.getNodeScrollTarget(scrollId)!!
        val firstScrollable: androidx.compose.foundation.gestures.ScrollableState =
          if (lazy) first.lazyListState!! else first.scrollState!!
        composeTestRule.runOnIdle { firstScrollable.dispatchRawDelta(600f) }
        composeTestRule.waitForIdle()
        if (lazy) {
          assertThat(first.lazyListState!!.firstVisibleItemIndex).isGreaterThan(0)
        } else {
          assertThat(first.scrollState!!.value).isGreaterThan(0)
        }

        composeTestRule.runOnIdle {
          applyTestScreen(
            viewportState,
            stateStore,
            paddedPage(scrollId, rows = 40),
            screenId = "second_screen",
          )
        }
        composeTestRule.waitForIdle()
        val second = ScrollRegistry.getNodeScrollTarget(scrollId)!!
        if (lazy) {
          assertThat(second.lazyListState!!.firstVisibleItemIndex).isEqualTo(0)
          assertThat(second.lazyListState.firstVisibleItemScrollOffset).isEqualTo(0)
        } else {
          assertThat(second.scrollState!!.value).isEqualTo(0)
        }
      } finally {
        ScrollRegistry.unregisterNodeScrollTarget(scrollId)
      }
    }
  }

  protected fun findGoldenFile(relativeSuffix: String): java.io.File {
    for (prefix in listOf("", "../", "../../", "../../../")) {
      val f = java.io.File(prefix + relativeSuffix)
      if (f.exists()) return f
    }
    val srcDir = checkNotNull(System.getenv("TEST_SRCDIR"))
    return java.io.File(srcDir).walkTopDown().first {
      it.isFile && it.path.replace('\\', '/').endsWith(relativeSuffix)
    }
  }
}
