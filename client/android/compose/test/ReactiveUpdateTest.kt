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

import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.getBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import com.google.aetherux.protocol.Action
import com.google.aetherux.protocol.Command
import com.google.aetherux.protocol.CommandType
import com.google.aetherux.protocol.DimensionValue
import com.google.aetherux.protocol.EdgeInsets
import com.google.aetherux.protocol.InsertNode
import com.google.aetherux.protocol.LayoutResponse
import com.google.aetherux.protocol.LayoutStyle
import com.google.aetherux.protocol.LiteralValue
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.PatchOpType
import com.google.aetherux.protocol.RepeaterInfo
import com.google.aetherux.protocol.ScrollIntoViewParams
import com.google.aetherux.protocol.StateBinding
import com.google.aetherux.protocol.StateDelta
import com.google.aetherux.protocol.StatePatchOperation
import com.google.aetherux.protocol.TreePatch
import com.google.aetherux.protocol.TreePatches
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.protocol.UpdateNode
import com.google.aetherux.render.LocalRecompositionProbe
import com.google.aetherux.render.PerfFlags
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.TypedEdge
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.classSelectors
import com.google.aetherux.render.id
import com.google.aetherux.render.loggedParent
import com.google.aetherux.render.loggedSiblingIndex
import com.google.aetherux.render.marginInsets
import com.google.aetherux.render.paddingInsets
import com.google.aetherux.render.resolveTokenKeyToDp
import com.google.aetherux.render.telemetryMetadata
import com.google.aetherux.render.textValueStr
import com.google.aetherux.render.upbFindById
import com.google.api.expr.v1alpha1.Constant
import com.google.api.expr.v1alpha1.Expr
import com.google.common.truth.Truth.assertThat
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.runBlocking
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The reactive model's acceptance gates, measured on the production render path.
 *
 * G1: a data update never reissues handles or the tree generation. G2: a state change recomposes
 * exactly the nodes whose rendered fields it changed -- no ancestors, no siblings, no whole-screen
 * invalidation. Every screen here has [SCREEN_NODE_COUNT] nodes so a regression to "recompose
 * everything" is unmistakable in the numbers.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class ReactiveUpdateTest {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  companion object {
    private const val ROOT_ID = "root"
    private const val GROUP_ID = "group"
    private const val BOUND_ID = "bound"
    private const val BOUND_KEY = "counter"
    private const val CARD_ID = "card"
    private const val THEME_KEY = "theme"
    // The native stylesheet resolver is process-global, so the class a test loads into it has to
    // be one no other test mounts before its sheet.

    /** Root + group + 197 static texts + the bound text. */
    private const val SCREEN_NODE_COUNT = 200

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  /** Per-node count of applied compositions of the node's render scope. */
  private val compositions = ConcurrentHashMap<String, Int>()

  private lateinit var stateStore: StateStore
  private lateinit var viewportState: UiViewportState

  // --- Fixtures ---------------------------------------------------------------

  private fun ident(name: String): Expr =
    Expr.newBuilder().setIdentExpr(Expr.Ident.newBuilder().setName(name)).build()

  private fun text(id: String, value: String, boundTo: String? = null): UINode {
    val b = UINode.newBuilder().setId(id).setType(NodeType.NODE_TYPE_TEXT).setTextValue(value)
    if (boundTo != null) {
      b.addStateBindings(StateBinding.newBuilder().setKey("value").setAst(ident(boundTo)))
    }
    return b.build()
  }

  private fun stack(id: String, children: List<UINode>): UINode =
    UINode.newBuilder().setId(id).setType(NodeType.NODE_TYPE_STACK).addAllChildren(children).build()

  private fun input(id: String, stateKey: String): UINode =
    UINode.newBuilder()
      .setId(id)
      .setType(NodeType.NODE_TYPE_INPUT)
      .setInputStateKey(stateKey)
      .build()

  /**
   * `root` holds 100 static texts and `group`; `group` holds 49 static texts, `bound` (text bound
   * to [BOUND_KEY]) and 48 more static texts. The bound node sits two levels down and mid-run so
   * ancestor and sibling recompositions would both show up.
   */
  private fun largeScreen(): UINode {
    val top = (0 until 100).map { text("t_$it", "static $it") }
    val before = (100 until 149).map { text("t_$it", "static $it") }
    val after = (149 until 197).map { text("t_$it", "static $it") }
    val group = stack(GROUP_ID, before + text(BOUND_ID, "0", boundTo = BOUND_KEY) + after)
    return stack(ROOT_ID, top + group)
  }

  /**
   * `card` carries a static selector and a class expression over [THEME_KEY], in a screen big
   * enough that a merge which clobbered unrelated nodes' classes would be visible.
   */
  private fun themedScreen(): UINode {
    // `"theme-" + theme`, the shape a template literal lowers to.
    val classExpr =
      Expr.newBuilder()
        .setCallExpr(
          Expr.Call.newBuilder()
            .setFunction("_+_")
            .addArgs(Expr.newBuilder().setConstExpr(Constant.newBuilder().setStringValue("theme-")))
            .addArgs(ident(THEME_KEY))
        )
        .build()
    val card =
      UINode.newBuilder()
        .setId(CARD_ID)
        .setType(NodeType.NODE_TYPE_STACK)
        .addClassSelectors("card")
        .setClassExpr(classExpr)
        .addChildren(text("card_label", "card"))
        .build()
    return stack(ROOT_ID, (0 until 20).map { text("t_$it", "static $it") } + card)
  }

  /**
   * [initialState] is written before the layout is applied, because the native side evaluates a
   * node's expressions during the mount walk: a key set afterwards would miss the first frame.
   */
  private fun load(root: UINode, initialState: Map<String, String> = emptyMap()) {
    stateStore = StateStore()
    viewportState = UiViewportState()
    for ((key, value) in initialState) stateStore.setState(key, value)
    val screen = UIScreen.newBuilder().setScreenId("reactive_test").setRoot(root).build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)
  }

  private fun render(root: UINode, initialState: Map<String, String> = emptyMap()) {
    load(root, initialState)
    composeTestRule.setContent {
      CompositionLocalProvider(
        LocalRecompositionProbe provides { node -> compositions.merge(node.id, 1, Int::plus) }
      ) {
        RenderComposeNode(nodeId = root.id, viewportState = viewportState, stateStore = stateStore)
      }
    }
    composeTestRule.waitForIdle()
  }

  /** Node ids whose composition count changed since [baseline], with the change. */
  private fun recomposedSince(baseline: Map<String, Int>): Map<String, Int> =
    compositions.mapValues { (id, n) -> n - (baseline[id] ?: 0) }.filterValues { it != 0 }

  private fun handleOf(id: String): Long = upbFindById(viewportState.getRawHandle(), id).handle

  /** The node's merged class list, read off the native tree exactly as the renderer reads it. */
  private fun classesOf(id: String): List<String> =
    upbFindById(viewportState.getRawHandle(), id).classSelectors

  // --- G2 ---------------------------------------------------------------------

  @Test
  fun boundStateChangeRecomposesOnlyTheBoundNode() {
    render(largeScreen())
    assertThat(compositions).hasSize(SCREEN_NODE_COUNT)
    val baseline = HashMap(compositions)
    val boundHandle = handleOf(BOUND_ID)
    val layoutVersion = viewportState.layoutVersion.intValue

    composeTestRule.runOnUiThread {
      stateStore.setState(BOUND_KEY, "1")
      val changed = viewportState.applyDataUpdate(mapOf(BOUND_KEY to "1"))
      assertThat(changed.toList()).containsExactly(boundHandle)
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("1").assertExists()
    assertThat(recomposedSince(baseline)).containsExactly(BOUND_ID, 1)
    assertThat(viewportState.layoutVersion.intValue).isEqualTo(layoutVersion)
  }

  @Test
  fun unboundStateChangeRecomposesNothing() {
    render(largeScreen())
    val baseline = HashMap(compositions)

    composeTestRule.runOnUiThread {
      stateStore.setState("unrelated", "x")
      assertThat(viewportState.applyDataUpdate(mapOf("unrelated" to "x")).toList()).isEmpty()
    }
    composeTestRule.waitForIdle()

    assertThat(recomposedSince(baseline)).isEmpty()
  }

  @Test
  fun treePatchUpdateRecomposesOnlyThePatchedNode() {
    render(largeScreen())
    val baseline = HashMap(compositions)
    val target = "t_57"
    val targetHandle = handleOf(target)
    val patches =
      TreePatches.newBuilder()
        .addPatches(
          TreePatch.newBuilder()
            .setUpdate(
              UpdateNode.newBuilder()
                .setNodeId(target)
                .setNode(TestLinker.linkedNode(text(target, "patched")))
            )
        )
        .build()

    composeTestRule.runOnUiThread {
      assertThat(viewportState.applyTreePatches(patches.toByteArray()).toList())
        .containsExactly(targetHandle)
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("patched").assertExists()
    assertThat(recomposedSince(baseline)).containsExactly(target, 1)
    assertThat(handleOf(target)).isEqualTo(targetHandle)
  }

  @Test
  fun treePatchInsertNodeAppendsSubtreePreservingSiblingHandlesWithoutSiblingRecomposition() {
    render(largeScreen())
    val baseline = HashMap(compositions)
    val groupHandle = handleOf(GROUP_ID)
    val siblingHandles = listOf("t_100", BOUND_ID, "t_196").associateWith(::handleOf)

    val appendedCard =
      TestLinker.linkedNode(
        stack("appended_card", listOf(text("appended_title", "Newly Appended Card")))
      )
    val patches =
      TreePatches.newBuilder()
        .addPatches(
          TreePatch.newBuilder()
            .setInsert(
              InsertNode.newBuilder().setParentId(GROUP_ID).setIndex(-1).setNode(appendedCard)
            )
        )
        .build()

    composeTestRule.runOnUiThread {
      assertThat(viewportState.applyTreePatches(patches.toByteArray()).toList())
        .containsExactly(groupHandle)
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("Newly Appended Card").assertExists()
    for ((id, handle) in siblingHandles) {
      assertThat(handleOf(id)).isEqualTo(handle)
    }
    assertThat(recomposedSince(baseline))
      .containsExactly(GROUP_ID, 1, "appended_card", 1, "appended_title", 1)
  }

  @Test
  fun treePatchSuspenseSubtreeReplacementViaLayoutResponseEnvelope() {
    render(largeScreen())
    val baseline = HashMap(compositions)
    val groupHandle = handleOf(GROUP_ID)
    val topSiblingHandle = handleOf("t_0")

    val resolvedGroup =
      TestLinker.linkedNode(
        stack(GROUP_ID, listOf(text("resolved_title", "", boundTo = "resolved_key")))
      )
    val envelope =
      LayoutResponse.newBuilder()
        .setStateDelta(
          StateDelta.newBuilder()
            .addOperations(
              StatePatchOperation.newBuilder()
                .setOp(PatchOpType.PATCH_OP_REPLACE)
                .setStatePath("resolved_key")
                .setValue(LiteralValue.newBuilder().setStringValue("Loaded Flight Data"))
            )
        )
        .setTreePatches(
          TreePatches.newBuilder()
            .addPatches(
              TreePatch.newBuilder()
                .setUpdate(
                  UpdateNode.newBuilder()
                    .setNodeId(GROUP_ID)
                    .setReplaceChildren(true)
                    .setNode(resolvedGroup)
                )
            )
        )
        .build()

    composeTestRule.runOnUiThread {
      assertThat(viewportState.applyTreePatches(envelope.toByteArray()).toList())
        .containsExactly(groupHandle)
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("Loaded Flight Data").assertExists()
    assertThat(handleOf(GROUP_ID)).isEqualTo(groupHandle)
    assertThat(handleOf("t_0")).isEqualTo(topSiblingHandle)
    assertThat(recomposedSince(baseline)).containsExactly(GROUP_ID, 1, "resolved_title", 1)

    // Old `BOUND_ID` binding inside `group` was forgotten; new `resolved_title` binding is live.
    composeTestRule.runOnUiThread {
      stateStore.setState(BOUND_KEY, "stale")
      assertThat(viewportState.applyDataUpdate(mapOf(BOUND_KEY to "stale")).toList()).isEmpty()
      stateStore.setState("resolved_key", "Updated Flight Data")
      assertThat(
          viewportState.applyDataUpdate(mapOf("resolved_key" to "Updated Flight Data")).toList()
        )
        .containsExactly(handleOf("resolved_title"))
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("Updated Flight Data").assertExists()
  }

  /**
   * An input reads its key straight from the store rather than through a binding the native side
   * evaluates. A programmatic write to that key must still reach the field, and must not recompose
   * anything else.
   */
  @Test
  fun programmaticWriteReachesAnInputWithoutTouchingOtherNodes() {
    val root =
      stack(
        ROOT_ID,
        (0 until 50).map { text("t_$it", "static $it") } +
          input("query", "query") +
          (50 until 100).map { text("t_$it", "static $it") },
      )
    render(root)
    val baseline = HashMap(compositions)

    composeTestRule.runOnUiThread {
      stateStore.setState("query", "hello")
      viewportState.applyDataUpdate(mapOf("query" to "hello"))
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNode(hasSetTextAction()).assertTextContains("hello")
    assertThat(recomposedSince(baseline).keys)
      .containsNoneOf("t_0", "t_49", "t_50", "t_99", ROOT_ID)
  }

  // --- G1 ---------------------------------------------------------------------

  @Test
  fun handlesAndGenerationSurviveASeriesOfDataUpdates() {
    render(largeScreen())
    val handles =
      listOf(ROOT_ID, GROUP_ID, BOUND_ID, "t_0", "t_99", "t_196").associateWith(::handleOf)
    val layoutVersion = viewportState.layoutVersion.intValue

    composeTestRule.runOnUiThread {
      for (i in 1..50) {
        stateStore.setState(BOUND_KEY, i.toString())
        val changed = viewportState.applyDataUpdate(mapOf(BOUND_KEY to i.toString()))
        assertThat(changed.toList()).containsExactly(handles.getValue(BOUND_ID))
      }
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("50").assertExists()
    for ((id, handle) in handles) assertThat(handleOf(id)).isEqualTo(handle)
    assertThat(viewportState.layoutVersion.intValue).isEqualTo(layoutVersion)
    assertThat(compositions.getValue(BOUND_ID)).isAtMost(51)
    assertThat(compositions.getValue("t_0")).isEqualTo(1)
    assertThat(compositions.getValue(GROUP_ID)).isEqualTo(1)
  }

  // --- class_expr -------------------------------------------------------------

  /**
   * A `class_expr` is the author's `className` when it depends on state. Android reads no such
   * field and has no class-to-style table of its own: the native core evaluates the expression,
   * folds the names it produces into `class_selectors`, and re-folds them on a write. What the
   * renderer sees is an ordinary resolved node.
   *
   * This test stands exactly where the regression got through. When the compiler moved dynamic
   * class names off `state_bindings` and onto `class_expr`, the names stopped arriving on Android
   * and every test here still passed, because none of them looked at a class.
   */
  @Test
  fun aClassExpressionAddsItsClassesAndRefoldsThemOnAWrite() {
    render(themedScreen(), initialState = mapOf(THEME_KEY to "dark"))
    val cardHandle = handleOf(CARD_ID)

    // Added, not substituted. The static selector is the node's own and the expression is a delta
    // over it -- a renderer puts classes on elements that the expression knows nothing about.
    assertThat(classesOf(CARD_ID)).containsAtLeast("card", "theme-dark")

    composeTestRule.runOnUiThread {
      stateStore.setState(THEME_KEY, "light")
      // The dependency on `theme` has to have been registered during the mount walk, or the node
      // is never marked changed and the class silently stops tracking state.
      assertThat(viewportState.applyDataUpdate(mapOf(THEME_KEY to "light")).toList())
        .containsExactly(cardHandle)
    }
    composeTestRule.waitForIdle()

    assertThat(classesOf(CARD_ID)).containsAtLeast("card", "theme-light")
    // The old value must go, or a theme toggle accumulates both.
    assertThat(classesOf(CARD_ID)).doesNotContain("theme-dark")
  }

  // --- Repeater append (feed pagination) ---------------------------------------

  private fun feedJson(n: Int): String =
    (0 until n).joinToString(",", "[", "]") { "{\"title\":\"item $it\"}" }

  /**
   * Paginating a feed appends to its repeater: the instances already on screen keep their handles
   * and are not recomposed at all; only the appended rows compose, once each.
   */
  @Test
  fun feedAppendRecomposesOnlyTheAppendedRows() {
    val title =
      Expr.newBuilder()
        .setSelectExpr(Expr.Select.newBuilder().setOperand(ident("item")).setField("title"))
        .build()
    val row =
      UINode.newBuilder()
        .setId("row")
        .setType(NodeType.NODE_TYPE_TEXT)
        .addStateBindings(StateBinding.newBuilder().setKey("value").setAst(title))
        .build()
    val feed =
      UINode.newBuilder()
        .setId("feed")
        .setType(NodeType.NODE_TYPE_EACH)
        .setRepeater(
          RepeaterInfo.newBuilder().setItemsStateKey("items").setItemVariableName("item")
        )
        .addChildren(row)
        .build()
    render(stack(ROOT_ID, listOf(feed)), initialState = mapOf("items" to feedJson(20)))
    composeTestRule.onNodeWithText("item 19").assertExists()
    val firstHandles = (0 until 20).map { handleOf("feed:$it:row") }
    val baseline = HashMap(compositions)

    composeTestRule.runOnUiThread {
      stateStore.setState("items", feedJson(25))
      assertThat(viewportState.applyDataUpdate(mapOf("items" to feedJson(25))).toList())
        .containsExactly(handleOf("feed"))
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("item 24").assertExists()
    assertThat((0 until 20).map { handleOf("feed:$it:row") }).isEqualTo(firstHandles)
    val recomposed = recomposedSince(baseline)
    assertThat(recomposed.keys).containsNoneIn((0 until 20).map { "feed:$it:row" })
    for (i in 20 until 25) assertThat(recomposed).containsEntry("feed:$i:row", 1)
  }

  // --- Repeater window (lazy scroll) --------------------------------------------

  private fun feedScroll(direction: String): UINode {
    val title =
      Expr.newBuilder()
        .setSelectExpr(Expr.Select.newBuilder().setOperand(ident("item")).setField("title"))
        .build()
    val feed =
      UINode.newBuilder()
        .setId("feed")
        .setType(NodeType.NODE_TYPE_EACH)
        .setRepeater(
          RepeaterInfo.newBuilder().setItemsStateKey("items").setItemVariableName("item")
        )
        .addChildren(
          UINode.newBuilder()
            .setId("row")
            .setType(NodeType.NODE_TYPE_TEXT)
            .addStateBindings(StateBinding.newBuilder().setKey("value").setAst(title))
        )
        .build()
    return UINode.newBuilder()
      .setId(ROOT_ID)
      .setType(NodeType.NODE_TYPE_SCROLL_VIEW)
      .setLayoutStyle(
        LayoutStyle.newBuilder()
          .setDirection(
            com.google.aetherux.protocol.StackDirection.valueOf(
              "STACK_DIRECTION_" + direction.uppercase()
            )
          )
      )
      .addChildren(feed)
      .build()
  }

  private fun waitForFeedPending(predicate: (Int) -> Boolean) {
    composeTestRule.waitUntil(timeoutMillis = 5_000) {
      predicate(viewportState.repeaterPending(handleOf("feed")))
    }
  }

  /**
   * A long feed under a lazy vertical scroll mounts only [PerfFlags.repeaterWindow] rows natively,
   * so the initial inflate is bounded by the window rather than the list. Scrolling toward the end
   * mounts more ahead of the user until every row exists.
   */
  @Test
  fun aLazyScrollMountsAWindowOfTheFeedAndWidensItAsItScrolls() {
    val total = 200
    load(feedScroll("vertical"), initialState = mapOf("items" to feedJson(total)))
    // Before anything renders, the core mounted exactly the window.
    assertThat(viewportState.repeaterPending(handleOf("feed")))
      .isEqualTo(total - PerfFlags.repeaterWindow)

    composeTestRule.setContent {
      RenderComposeNode(nodeId = ROOT_ID, viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("item 0").assertExists()
    // The visible rows never reach the end of a 200-row feed, so some stay unmounted.
    assertThat(viewportState.repeaterPending(handleOf("feed"))).isGreaterThan(0)

    val listState = ScrollRegistry.getNodeScrollTarget(ROOT_ID)?.lazyListState
    assertThat(listState).isNotNull()
    try {
      repeat(total) {
        if (viewportState.repeaterPending(handleOf("feed")) == 0) return@repeat
        val before = viewportState.repeaterPending(handleOf("feed"))
        composeTestRule.runOnIdle {
          runBlocking { listState!!.scrollToItem(listState.layoutInfo.totalItemsCount - 1) }
        }
        waitForFeedPending { it < before }
      }
      waitForFeedPending { it == 0 }
      composeTestRule.runOnIdle {
        runBlocking { listState!!.scrollToItem(listState.layoutInfo.totalItemsCount - 1) }
      }
      composeTestRule.waitForIdle()
      assertThat(listState!!.layoutInfo.totalItemsCount).isEqualTo(total)
      composeTestRule.onNodeWithText("item ${total - 1}").assertExists()
    } finally {
      ScrollRegistry.unregisterNodeScrollTarget(ROOT_ID)
    }
  }

  /** [feedScroll] with a "Jump" button above the feed that scrolls [targetId] into view. */
  private fun feedScrollWithJump(targetId: String): UINode {
    val jump =
      UINode.newBuilder()
        .setId("jump")
        .setType(NodeType.NODE_TYPE_BUTTON)
        .setTextValue("Jump")
        .addActions(
          Action.newBuilder()
            .setTrigger("onTap")
            .addCommands(
              Command.newBuilder()
                .setType(CommandType.COMMAND_TYPE_SCROLL_INTO_VIEW)
                .setScrollIntoViewParams(
                  ScrollIntoViewParams.newBuilder().setTargetNodeId(targetId).setAlignBlock("start")
                )
            )
        )
        .build()
    val scroll = feedScroll("vertical")
    return scroll
      .toBuilder()
      .clearChildren()
      .addChildren(jump)
      .addAllChildren(scroll.childrenList)
      .build()
  }

  /**
   * Scrolling to a row past the window mounts the feed up to that row (plus a chunk), not all of
   * it, and lands on it. The rows already mounted keep their handles.
   */
  private fun assertScrollIntoViewLandsOnRow150(targetId: String) {
    // Long enough that the rows mounted ahead of row 150 as it shows leave some pending.
    val total = 400
    load(feedScrollWithJump(targetId), initialState = mapOf("items" to feedJson(total)))
    val window = PerfFlags.repeaterWindow
    val firstHandles = (0 until window).map { handleOf("feed:$it:row") }
    composeTestRule.setContent {
      RenderComposeNode(nodeId = ROOT_ID, viewportState = viewportState, stateStore = stateStore)
    }
    try {
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("item 150").assertDoesNotExist()
      assertThat(upbFindById(viewportState.getRawHandle(), "feed:150:row").isValid).isFalse()

      composeTestRule.onNode(hasClickAction() and hasText("Jump")).performClick()
      composeTestRule.waitUntil(timeoutMillis = 5_000) {
        composeTestRule.onAllNodesWithText("item 150").fetchSemanticsNodes().isNotEmpty()
      }
      composeTestRule.waitForIdle()

      val row = composeTestRule.onNodeWithText("item 150")
      row.assertIsDisplayed()
      // `start`: the row's top edge at the top of the ScrollView (the root, at y = 0).
      assertThat(row.getBoundsInRoot().top.value).isWithin(1f).of(0f)
      assertThat(viewportState.repeaterPending(handleOf("feed"))).isGreaterThan(0)
      assertThat((0 until window).map { handleOf("feed:$it:row") }).isEqualTo(firstHandles)
    } finally {
      ScrollRegistry.unregisterNodeScrollTarget(ROOT_ID)
    }
  }

  /** The row's template root is the `row` text, so `feed:150:row` is the lazy item itself. */
  @Test
  fun scrollIntoViewOfARowPastTheWindowMountsItAndLandsOnIt() {
    assertScrollIntoViewLandsOnRow150("feed:150:row")
  }

  /**
   * The feed's pending count once it stops changing: [LoadWindowedRepeaters] mounts off the main
   * thread, which `waitForIdle` does not wait for.
   */
  private fun settledFeedPending(): Int {
    var previous = -1
    repeat(20) {
      composeTestRule.waitForIdle()
      Thread.sleep(100)
      composeTestRule.waitForIdle()
      val now = viewportState.repeaterPending(handleOf("feed"))
      if (now == previous) return now
      previous = now
    }
    return previous
  }

  /** An id that names no row, or one past the end of the feed, mounts nothing. */
  private fun assertScrollIntoViewMountsNothing(targetId: String) {
    load(feedScrollWithJump(targetId), initialState = mapOf("items" to feedJson(200)))
    composeTestRule.setContent {
      RenderComposeNode(nodeId = ROOT_ID, viewportState = viewportState, stateStore = stateStore)
    }
    try {
      // The window widens on its own while the visible rows near its end; let that finish.
      val pending = settledFeedPending()
      composeTestRule.onNode(hasClickAction() and hasText("Jump")).performClick()
      assertThat(settledFeedPending()).isEqualTo(pending)
      composeTestRule.onNodeWithText("Jump").assertIsDisplayed()
    } finally {
      ScrollRegistry.unregisterNodeScrollTarget(ROOT_ID)
    }
  }

  @Test
  fun scrollIntoViewOfARowPastTheEndOfTheFeedMountsNothing() {
    assertScrollIntoViewMountsNothing("feed:999:row")
  }

  @Test
  fun scrollIntoViewOfAnIdThatNamesNoRowMountsNothing() {
    assertScrollIntoViewMountsNothing("nope")
  }

  /** A horizontal scroll renders eagerly, so it mounts the whole feed. */
  @Test
  fun anEagerScrollMaterializesTheWholeFeed() {
    val total = 120
    load(feedScroll("horizontal"), initialState = mapOf("items" to feedJson(total)))
    composeTestRule.setContent {
      RenderComposeNode(nodeId = ROOT_ID, viewportState = viewportState, stateStore = stateStore)
    }
    try {
      waitForFeedPending { it == 0 }
      composeTestRule.waitForIdle()
      composeTestRule.onNodeWithText("item ${total - 1}").assertExists()
    } finally {
      ScrollRegistry.unregisterNodeScrollTarget(ROOT_ID)
    }
  }

  /** With the window off (0), every row mounts up front, exactly as before windowing. */
  @Test
  fun aZeroWindowMountsTheWholeFeedUpFront() {
    val original = PerfFlags.repeaterWindow
    PerfFlags.repeaterWindow = 0
    try {
      load(feedScroll("vertical"), initialState = mapOf("items" to feedJson(200)))
      assertThat(viewportState.repeaterPending(handleOf("feed"))).isEqualTo(0)
      assertThat(handleOf("feed:199:row")).isNotEqualTo(0L)
    } finally {
      PerfFlags.repeaterWindow = original
    }
  }

  @Test
  fun mainThreadFastPathUpdatesPureCelScreenInUiViewportCanvas() {
    load(largeScreen(), initialState = mapOf(BOUND_KEY to "0"))
    assertThat(viewportState.getScriptModule()).isEmpty()
    composeTestRule.setContent {
      CompositionLocalProvider(
        LocalRecompositionProbe provides { node -> compositions.merge(node.id, 1, Int::plus) }
      ) {
        com.google.aetherux.render.UiViewportCanvas(
          viewportState = viewportState,
          stateStore = stateStore,
        )
      }
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("0").assertExists()
    val baseline = HashMap(compositions)

    composeTestRule.runOnUiThread { stateStore.setState(BOUND_KEY, "42") }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithText("42").assertExists()
    assertThat(recomposedSince(baseline)).containsExactly(BOUND_ID, 1)

    // Verify script_module cache invalidation on layout replacement.
    val scriptedScreen =
      UIScreen.newBuilder()
        .setScreenId("scripted_test")
        .setScriptModule("/* companion script */")
        .setRoot(largeScreen())
        .build()
    composeTestRule.runOnUiThread {
      applySerializedLayout(TestLinker.linked(scriptedScreen), viewportState, stateStore)
    }
    assertThat(viewportState.getScriptModule()).isEqualTo("/* companion script */")
  }

  /**
   * A write that feeds a repeater is structural work of unbounded size: the main-thread fast path
   * must hand it to the background loop rather than rebuild the list inside the frame, and the
   * update must still land.
   */
  @Test
  fun mainThreadFastPathDefersRepeaterWritesToTheBackground() {
    val title =
      Expr.newBuilder()
        .setSelectExpr(Expr.Select.newBuilder().setOperand(ident("item")).setField("title"))
        .build()
    val feed =
      UINode.newBuilder()
        .setId("feed")
        .setType(NodeType.NODE_TYPE_EACH)
        .setRepeater(
          RepeaterInfo.newBuilder().setItemsStateKey("items").setItemVariableName("item")
        )
        .addChildren(
          UINode.newBuilder()
            .setId("row")
            .setType(NodeType.NODE_TYPE_TEXT)
            .addStateBindings(StateBinding.newBuilder().setKey("value").setAst(title))
        )
        .build()
    load(stack(ROOT_ID, listOf(feed)), initialState = mapOf("items" to feedJson(3)))
    assertThat(viewportState.getScriptModule()).isEmpty()
    assertThat(viewportState.canApplyKeysInline(listOf("items"))).isFalse()
    assertThat(viewportState.canApplyKeysInline(listOf("unbound_key"))).isTrue()
    composeTestRule.setContent {
      com.google.aetherux.render.UiViewportCanvas(
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("item 2").assertExists()

    composeTestRule.runOnUiThread { stateStore.setState("items", feedJson(6)) }
    composeTestRule.waitUntil(timeoutMillis = 5_000) {
      composeTestRule.onAllNodesWithText("item 5").fetchSemanticsNodes().isNotEmpty()
    }
    composeTestRule.onNodeWithText("item 0").assertExists()
  }

  @Test
  fun textValueCacheAndCrossSwapInterningEvictOnReactiveUpdate() {
    load(largeScreen(), initialState = mapOf(BOUND_KEY to "initial-val"))
    val vp = viewportState.getRawHandle()
    val staticNode1 = upbFindById(vp, "t_0")
    val boundNode1 = upbFindById(vp, BOUND_ID)
    val staticStr1 = staticNode1.textValueStr(vp)
    assertThat(staticStr1).isEqualTo("static 0")
    // Repeated reads on the same slot return the exact cached reference.
    assertThat(staticNode1.textValueStr(vp)).isSameInstanceAs(staticStr1)
    assertThat(boundNode1.textValueStr(vp)).isEqualTo("initial-val")

    // In-place reactive update evicts the changed slot's textValueCache entry.
    viewportState.applyDataUpdate(mapOf(BOUND_KEY to "updated-val"))
    assertThat(boundNode1.textValueStr(vp)).isEqualTo("updated-val")

    // Re-applying the layout (new generation) interns identical short strings to the same
    // reference.
    load(largeScreen(), initialState = mapOf(BOUND_KEY to "updated-val"))
    val vp2 = viewportState.getRawHandle()
    val staticNode2 = upbFindById(vp2, "t_0")
    val staticStr2 = staticNode2.textValueStr(vp2)
    assertThat(staticStr2).isSameInstanceAs(staticStr1)
  }

  @Test
  fun nonAnimatedRouteSwapWithDifferentRootIdsRendersNewRouteInPlace() {
    val routeA = stack("root_route_a", listOf(text("title_a", "Route A Content")))
    val routeB = stack("root_route_b", listOf(text("title_b", "Route B Content")))
    load(routeA)
    composeTestRule.setContent {
      com.google.aetherux.render.UiViewportCanvas(
        viewportState = viewportState,
        stateStore = stateStore,
      )
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("Route A Content").assertExists()

    val screenB = UIScreen.newBuilder().setScreenId("screen_b").setRoot(routeB).build()
    composeTestRule.runOnUiThread {
      applySerializedLayout(TestLinker.linked(screenB), viewportState, stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithText("Route A Content").assertDoesNotExist()
    composeTestRule.onNodeWithText("Route B Content").assertExists()
  }

  @Test
  fun annotatedTextCacheReturnsSameEntryAndEvictsOnInvalidate() {
    load(largeScreen(), initialState = mapOf(BOUND_KEY to "v1"))
    val vp = viewportState.getRawHandle()
    val boundHandle = upbFindById(vp, BOUND_ID).handle
    val annotated = androidx.compose.ui.text.AnnotatedString("V1")
    viewportState.putCachedAnnotatedText(
      handle = boundHandle,
      textTransformCode = 1,
      rawLabel = "v1",
      transformedLabel = "V1",
      annotated = annotated,
    )
    val hit = viewportState.getCachedAnnotatedText(boundHandle, 1, "v1")
    assertThat(hit).isNotNull()
    assertThat(hit!!.annotated).isSameInstanceAs(annotated)

    // Reactive update on BOUND_KEY invalidates boundHandle and evicts its cache slot.
    viewportState.applyDataUpdate(mapOf(BOUND_KEY to "v2"))
    assertThat(viewportState.getCachedAnnotatedText(boundHandle, 1, "v1")).isNull()
  }

  /**
   * Padding and margin are read with one `nativeTreeEdgeKinds` call that names each edge's
   * `DimensionValue` arm; each edge then reads only that arm. Pins every arm: `dp`, `token_key`,
   * `percentage`, `auto` (margin only), `vw` (ignored here) and an explicit `0dp`.
   */
  @Test
  fun edgeInsetsReadEachEdgeFromItsOwnDimensionArm() {
    fun dim(build: DimensionValue.Builder.() -> Unit) = DimensionValue.newBuilder().apply(build)
    val boxed =
      UINode.newBuilder()
        .setId(CARD_ID)
        .setType(NodeType.NODE_TYPE_STACK)
        .setLayoutStyle(
          LayoutStyle.newBuilder()
            .setPadding(
              EdgeInsets.newBuilder()
                .setLeft(dim { setDp(24f) })
                .setTop(dim { setTokenKey("space-2") })
                .setRight(dim { setPercentage(0.1f) })
                .setEnd(dim { setVw(0.5f) })
            )
            .setMargin(
              EdgeInsets.newBuilder()
                .setLeft(dim { setAuto(true) })
                .setBottom(dim { setDp(0f) })
                .setStart(dim { setDp(24f) })
            )
        )
        .addChildren(text("card_label", "card"))
        .build()
    load(stack(ROOT_ID, listOf(boxed, text("plain", "plain"))))
    val vp = viewportState.getRawHandle()
    val node = upbFindById(vp, CARD_ID)

    val padding = checkNotNull(node.paddingInsets(vp, viewportState))
    assertThat(padding.left).isEqualTo(TypedEdge(dp = 24.dp))
    assertThat(padding.top)
      .isEqualTo(resolveTokenKeyToDp("space-2", viewportState)?.let { TypedEdge(dp = it) })
    assertThat(padding.right).isEqualTo(TypedEdge(fraction = 0.1f))
    assertThat(padding.bottom).isNull()
    assertThat(padding.start).isNull()
    assertThat(padding.end).isNull()

    val margin = checkNotNull(node.marginInsets(vp, viewportState))
    assertThat(margin.left).isSameInstanceAs(TypedEdge.AUTO)
    assertThat(margin.bottom).isEqualTo(TypedEdge(dp = 0.dp))
    assertThat(margin.start).isEqualTo(TypedEdge(dp = 24.dp))
    assertThat(margin.top).isNull()
    // Equal dp edges are interned.
    assertThat(margin.start).isSameInstanceAs(padding.left)

    val plain = upbFindById(vp, "plain")
    assertThat(plain.paddingInsets(vp, viewportState)).isNull()
    assertThat(plain.marginInsets(vp, viewportState)).isNull()
  }

  @Test
  fun veLoggingPayloadHierarchyAndTypedCodecRoundTrip() {
    val binaryPayload = byteArrayOf(0x08, 0x2A, 0x00, 0x7F, 0x12, 0x04, 0x74, 0x65, 0x73, 0x74)
    val child0 =
      UINode.newBuilder()
        .setId("ve_btn_0")
        .setType(NodeType.NODE_TYPE_BUTTON)
        .setTextValue("First")
        .setTrackingId("90101")
        .setTrackingType("BUTTON")
        .setTrackingDescription("0ahUKEwi_first")
        .setLoggingPayload(binaryPayload)
        .build()
    val unloggedSpacer = text("unlogged_spacer", "spacer")
    val child1 =
      UINode.newBuilder()
        .setId("ve_btn_1")
        .setType(NodeType.NODE_TYPE_BUTTON)
        .setTextValue("Second")
        .setTrackingId("90102")
        .setTrackingDescription("0ahUKEwi_second")
        .setTrackingType("CHIP")
        .build()
    val unloggedRow = stack("unlogged_row", listOf(child0, unloggedSpacer, child1))
    val loggedCard =
      UINode.newBuilder()
        .setId("result_card")
        .setType(NodeType.NODE_TYPE_BOX)
        .setTrackingId("90000")
        .setTrackingType("CARD")
        .addChildren(unloggedRow)
        .build()

    load(stack(ROOT_ID, listOf(loggedCard)))
    val vp = viewportState.getRawHandle()

    val cardNode = upbFindById(vp, "result_card")
    val btn0Node = upbFindById(vp, "ve_btn_0")
    val btn1Node = upbFindById(vp, "ve_btn_1")

    // Verify generated `loggingPayload` accessor reads exact bytes out of UPB arena:
    assertThat(btn0Node.loggingPayload(vp)).isEqualTo(binaryPayload)
    assertThat(btn1Node.loggingPayload(vp)).isNull()

    // Verify hierarchy navigation skips `unlogged_row` and `unlogged_spacer`:
    assertThat(btn0Node.loggedParent(vp)).isEqualTo(cardNode)
    assertThat(btn0Node.loggedSiblingIndex(vp)).isEqualTo(0)
    assertThat(btn1Node.loggedParent(vp)).isEqualTo(cardNode)
    assertThat(btn1Node.loggedSiblingIndex(vp)).isEqualTo(1)

    // Verify `telemetryMetadata` includes canonical tracking and hierarchy metadata:
    val meta0 = btn0Node.telemetryMetadata(vp)
    assertThat(meta0["ve"]).isEqualTo("90101")
    assertThat(meta0["trackingType"]).isEqualTo("BUTTON")
    assertThat(meta0["trackingDescription"]).isEqualTo("0ahUKEwi_first")
    assertThat(meta0["parentElementId"]).isEqualTo("result_card")
    assertThat(meta0["siblingIndex"]).isEqualTo("0")

    val meta1 = btn1Node.telemetryMetadata(vp)
    assertThat(meta1["ve"]).isEqualTo("90102")
    assertThat(meta1["trackingDescription"]).isEqualTo("0ahUKEwi_second")
    assertThat(meta1["trackingType"]).isEqualTo("CHIP")
    assertThat(meta1["parentElementId"]).isEqualTo("result_card")
    assertThat(meta1["siblingIndex"]).isEqualTo("1")

    // Verify TypedTelemetryAdapter decodes binary payload on impression and interaction:
    val capturedEvents = mutableListOf<Pair<com.google.aetherux.adapter.TelemetryEvent, Int?>>()
    val codec =
      com.google.aetherux.adapter.TelemetryPayloadCodec<Int> { bytes ->
        if (bytes.size >= 2 && bytes[0] == 0x08.toByte()) bytes[1].toInt() else null
      }
    val previousAdapter = com.google.aetherux.adapter.Telemetry.getAdapter()
    try {
      com.google.aetherux.adapter.Telemetry.register(
        object : com.google.aetherux.adapter.TypedTelemetryAdapter<Int>(codec) {
          override fun onTypedTelemetryEvent(
            event: com.google.aetherux.adapter.TelemetryEvent,
            decodedPayload: Int?,
          ) {
            capturedEvents.add(event to decodedPayload)
          }
        }
      )
      com.google.aetherux.adapter.Telemetry.logImpression(
        "ve_btn_0",
        meta0,
        btn0Node.loggingPayload(vp),
      )
      com.google.aetherux.adapter.Telemetry.logInteraction(
        elementId = "ve_btn_0",
        actionType = "LONG_PRESS",
        metadata = meta0,
        payload = btn0Node.loggingPayload(vp),
      )
      com.google.aetherux.adapter.Telemetry.flushForTest()
    } finally {
      if (previousAdapter != null) {
        com.google.aetherux.adapter.Telemetry.register(previousAdapter)
      }
    }

    assertThat(capturedEvents).hasSize(2)
    assertThat(capturedEvents[0].first.actionType).isEqualTo("IMPRESSION")
    assertThat(capturedEvents[0].first.parentElementId).isEqualTo("result_card")
    assertThat(capturedEvents[0].first.siblingIndex).isEqualTo(0)
    assertThat(capturedEvents[0].second).isEqualTo(42)

    assertThat(capturedEvents[1].first.actionType).isEqualTo("LONG_PRESS")
    assertThat(capturedEvents[1].second).isEqualTo(42)

    // Verify navigation triggered from a logged UI node forwards its TelemetryEvent to
    // NavigationListener.onNavigate:
    val capturedNavigations =
      mutableListOf<Triple<String, Boolean, com.google.aetherux.adapter.TelemetryEvent?>>()
    val navListener =
      object : com.google.aetherux.adapter.NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          capturedNavigations.add(Triple(url, replace, null))
        }

        override fun onNavigate(
          url: String,
          replace: Boolean,
          telemetry: com.google.aetherux.adapter.TelemetryEvent?,
        ) {
          capturedNavigations.add(Triple(url, replace, telemetry))
        }
      }
    com.google.aetherux.render.performNodeTap(
      node = btn0Node,
      vp = vp,
      tapNodeId = "ve_btn_0",
      hasTapAction = false,
      eagerTapAction = null,
      linkNav =
        com.google.aetherux.render.TypedLinkNavigation(
          url = "/result_details",
          targetContext = com.google.aetherux.render.TargetContext.TARGET_CONTEXT_UNSPECIFIED,
          replacesHistoryEntry = false,
          downloadFilename = null,
          prefetchStrategy = com.google.aetherux.render.PrefetchStrategy.PREFETCH_STRATEGY_NONE,
        ),
      stateStore = stateStore,
      viewportState = viewportState,
      scope = kotlinx.coroutines.CoroutineScope(kotlin.coroutines.EmptyCoroutineContext),
      navigationListener = navListener,
      layoutCache = null,
      namespace = "global",
      context = composeTestRule.activity,
      onStateChanged = null,
      engine = null,
      currentPath = "/search",
    )
    assertThat(capturedNavigations).hasSize(1)
    assertThat(capturedNavigations[0].first).isEqualTo("/result_details")
    assertThat(capturedNavigations[0].second).isFalse()
    val navTelemetry = capturedNavigations[0].third
    assertThat(navTelemetry).isNotNull()
    assertThat(navTelemetry!!.elementId).isEqualTo("ve_btn_0")
    assertThat(navTelemetry.parentElementId).isEqualTo("result_card")
    assertThat(navTelemetry.siblingIndex).isEqualTo(0)
    assertThat(navTelemetry.metadata["ve"]).isEqualTo("90101")
    assertThat(navTelemetry.metadata["trackingDescription"]).isEqualTo("0ahUKEwi_first")
    assertThat(navTelemetry.payload).isEqualTo(binaryPayload)
  }
}
