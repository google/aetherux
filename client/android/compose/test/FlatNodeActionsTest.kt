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

// The suite shares the com.google.aetherux package with the other client tests in this directory.
@file:Suppress("PackageName")

package com.google.aetherux

import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.render.FlatA11yHelper
import com.google.aetherux.render.FlatActionEnv
import com.google.aetherux.render.FlatNodeActions
import com.google.aetherux.render.FlatScene
import com.google.aetherux.render.HostFunctionCall
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.rememberFlatActionEnv
import com.google.aetherux.render.upbFindById
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The flat host's tap pipeline ([FlatNodeActions]) and accessibility tree ([FlatA11yHelper]),
 * checked against the Compose renderer for the same nodes.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class FlatNodeActionsTest {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  companion object {
    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }

    private const val SCROLL_ID = "page"
    private const val CARD_ID = "card"
  }

  // --- Tree helpers
  // -------------------------------------------------------------------------------

  private fun lit(s: String) =
    com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(s).build()

  private fun dp(v: Float) =
    com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v).build()

  private fun uiNode(
    id: String,
    type: NodeType,
    build: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.UINode {
    val b = com.google.aetherux.protocol.UINode.newBuilder().setId(id).setType(type)
    build(b)
    return b.build()
  }

  private fun text(
    id: String,
    value: String,
    build: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ) =
    uiNode(id, NodeType.NODE_TYPE_TEXT) {
      it.setTextValue(value)
      build(it)
    }

  private fun setState(trigger: String, key: String, value: String) =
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

  private fun vertical() =
    com.google.aetherux.protocol.LayoutStyle.newBuilder()
      .setDirection(com.google.aetherux.protocol.StackDirection.STACK_DIRECTION_VERTICAL)

  /** `ScrollView > STACK(padding 16)` holding [item]: the shape of a list with one item. */
  private fun page(item: com.google.aetherux.protocol.UINode) =
    uiNode(SCROLL_ID, NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
      sv.setLayoutStyle(vertical())
      sv.addChildren(
        uiNode("${SCROLL_ID}_stack", NodeType.NODE_TYPE_STACK) { stack ->
          stack.setLayoutStyle(
            vertical()
              .setGap(dp(16f))
              .setPadding(
                com.google.aetherux.protocol.EdgeInsets.newBuilder()
                  .setTop(dp(16f))
                  .setBottom(dp(16f))
                  .setLeft(dp(16f))
                  .setRight(dp(16f))
              )
          )
          stack.addChildren(item)
        }
      )
    }

  private fun apply(root: com.google.aetherux.protocol.UINode): Pair<UiViewportState, StateStore> {
    val viewportState = UiViewportState()
    val stateStore = StateStore()
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("flat_actions")
        .setRoot(root)
        .build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)
    return viewportState to stateStore
  }

  private class RecordingNavigation : NavigationListener {
    val urls = mutableListOf<String>()

    override fun onNavigate(url: String, replace: Boolean) {
      urls.add(url)
    }

    override fun onTitleChanged(title: String) {}
  }

  /**
   * A card with a heading, body text, a labelled image and a button, tappable as a whole (`onTap`
   * sets `card_tapped`). The button sets `followed`.
   */
  private fun profileCard(): com.google.aetherux.protocol.UINode =
    uiNode(CARD_ID, NodeType.NODE_TYPE_STACK) { card ->
      card.setTestId("card")
      card.setLayoutStyle(vertical().setGap(dp(8f)))
      card.addActions(setState("onTap", "card_tapped", "yes"))
      card.addChildren(text("title", "Ada Lovelace") { it.setA11YHeadingLevel(2) })
      card.addChildren(text("body", "Analyst"))
      card.addChildren(text("price", "\$5") { it.setA11YLabel("Five dollars") })
      card.addChildren(
        uiNode("avatar", NodeType.NODE_TYPE_IMAGE) {
          it.setLayoutStyle(
            com.google.aetherux.protocol.LayoutStyle.newBuilder()
              .setWidth(dp(48f))
              .setHeight(dp(48f))
          )
          it.setUrl("https://example.com/avatar.png")
          it.setImageAlt("Avatar")
        }
      )
      card.addChildren(
        uiNode("follow", NodeType.NODE_TYPE_BUTTON) {
          it.addChildren(text("follow_label", "Follow"))
          it.addActions(setState("onTap", "followed", "yes"))
        }
      )
    }

  /** Builds the flat scene of [itemId] in a 328 dp wide list item, at the activity's density. */
  private fun buildScene(viewportState: UiViewportState, itemId: String): FlatScene {
    val vp = viewportState.getRawHandle()
    val item = upbFindById(vp, itemId)
    assertThat(item.isValid).isTrue()
    val density = composeTestRule.activity.resources.displayMetrics.density
    val result =
      FlatScene.build(
        vp = vp,
        itemHandle = item.handle,
        widthPx = (328 * density).toInt(),
        density = density,
        fontScale = 1f,
        isRtl = false,
        dark = false,
      )
    assertWithMessage("fallback reasons 0x%s", Integer.toHexString(result.fallbackReasons))
      .that(result.scene)
      .isNotNull()
    return result.scene!!
  }

  private fun node(helper: FlatA11yHelper, host: View, id: Int): AccessibilityNodeInfoCompat =
    helper.getAccessibilityNodeProvider(host)!!.createAccessibilityNodeInfo(id)!!

  // --- (a) Tap pipeline: Compose click vs FlatNodeActions.click
  // -------------------------------------

  @Test
  fun stateTapAndLinkNavigationMatchComposeClick() {
    val stateItem =
      uiNode("tap_card", NodeType.NODE_TYPE_STACK) {
        it.setTestId("tap_card")
        it.setLayoutStyle(vertical())
        it.addActions(setState("onTap", "tapped", "yes"))
        it.addChildren(text("tap_label", "Tap me"))
      }
    val navItem =
      uiNode("nav_card", NodeType.NODE_TYPE_STACK) {
        it.setTestId("nav_card")
        it.setLayoutStyle(vertical())
        it.setUrl("/details")
        it.addChildren(text("nav_label", "Open details"))
      }
    val root =
      uiNode("root", NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(vertical())
        it.addChildren(stateItem)
        it.addChildren(navItem)
      }
    val (composeVs, composeStore) = apply(root)
    val (flatVs, flatStore) = apply(root)
    val composeNav = RecordingNavigation()
    val flatNav = RecordingNavigation()
    var env: FlatActionEnv? = null
    composeTestRule.setContent {
      RenderComposeNode(
        nodeId = "root",
        viewportState = composeVs,
        stateStore = composeStore,
        navigationListener = composeNav,
      )
      env = rememberFlatActionEnv(flatVs, flatStore, null, flatNav)
    }
    composeTestRule.waitForIdle()

    composeTestRule.onNodeWithTag("tap_card").performClick()
    composeTestRule.onNodeWithTag("nav_card").performClick()
    composeTestRule.waitForIdle()

    val vp = flatVs.getRawHandle()
    composeTestRule.runOnIdle {
      assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "tap_card").handle)).isTrue()
      assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "nav_card").handle)).isTrue()
      // A node with neither a tap action nor a link runs nothing, as Compose installs no handler.
      assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "tap_label").handle)).isFalse()
      assertThat(FlatNodeActions.hasLongClick(vp, upbFindById(vp, "tap_card").handle)).isFalse()
    }
    composeTestRule.waitForIdle()

    assertThat(composeStore.getState("tapped")).isEqualTo("yes")
    assertThat(flatStore.getState("tapped")).isEqualTo(composeStore.getState("tapped"))
    assertThat(composeNav.urls).containsExactly("/details")
    assertThat(flatNav.urls).isEqualTo(composeNav.urls)
  }

  @Test
  fun buttonClickAndLongPressMatchCompose() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(vertical())
        it.addChildren(
          uiNode("btn", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setTextValue("Save")
            b.setTestId("btn")
            b.addActions(setState("onClick", "saved", "yes"))
          }
        )
        it.addChildren(
          uiNode("disabled_btn", NodeType.NODE_TYPE_BUTTON) { b ->
            b.setTextValue("Nope")
            b.setDisabled(true)
            b.addActions(setState("onClick", "disabled_ran", "yes"))
          }
        )
        it.addChildren(
          uiNode("press_card", NodeType.NODE_TYPE_STACK) { c ->
            c.setTestId("press_card")
            c.setLayoutStyle(vertical())
            c.addActions(setState("onLongPress", "long_pressed", "yes"))
            c.addChildren(text("press_label", "Hold me"))
          }
        )
      }
    val (composeVs, composeStore) = apply(root)
    val (flatVs, flatStore) = apply(root)
    var env: FlatActionEnv? = null
    composeTestRule.setContent {
      RenderComposeNode(nodeId = "root", viewportState = composeVs, stateStore = composeStore)
      env = rememberFlatActionEnv(flatVs, flatStore, null, null)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNodeWithTag("btn").performClick()
    composeTestRule.onNodeWithTag("press_card").performTouchInput { longClick() }
    composeTestRule.waitForIdle()

    val vp = flatVs.getRawHandle()
    composeTestRule.runOnIdle {
      assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "btn").handle)).isTrue()
      assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "disabled_btn").handle)).isFalse()
      val press = upbFindById(vp, "press_card").handle
      assertThat(FlatNodeActions.hasLongClick(vp, press)).isTrue()
      assertThat(FlatNodeActions.longClick(env!!, vp, press)).isTrue()
    }
    composeTestRule.waitForIdle()

    assertThat(composeStore.getState("saved")).isEqualTo("yes")
    assertThat(flatStore.getState("saved")).isEqualTo("yes")
    assertThat(composeStore.getState("disabled_ran")).isNull()
    assertThat(flatStore.getState("disabled_ran")).isNull()
    assertThat(composeStore.getState("long_pressed")).isEqualTo("yes")
    assertThat(flatStore.getState("long_pressed")).isEqualTo("yes")
  }

  // --- (b) FlatA11yHelper over a real scene
  // --------------------------------------------------------

  @Test
  fun a11yHelperExposesSceneNodes() {
    val (viewportState, stateStore) = apply(page(profileCard()))
    val scene = buildScene(viewportState, CARD_ID)
    var env: FlatActionEnv? = null
    composeTestRule.setContent {
      env = rememberFlatActionEnv(viewportState, stateStore, null, null)
    }
    composeTestRule.waitForIdle()

    composeTestRule.runOnIdle {
      val host = View(composeTestRule.activity)
      val helper = FlatA11yHelper(host, env!!)
      helper.scene = scene
      helper.vp = viewportState.getRawHandle()

      val ids = mutableListOf<Int>()
      helper.getVisibleVirtualViews(ids)
      // card, heading, body, price, image, button (its TEXT child is merged into it): pre-order.
      assertThat(ids).containsExactly(0, 1, 2, 3, 4, 5).inOrder()
      assertThat(scene.a11yNodeCount).isEqualTo(6)

      val card = node(helper, host, 0)
      assertThat(card.className.toString()).isEqualTo("android.widget.Button")
      assertThat(card.isClickable).isTrue()
      assertThat(card.viewIdResourceName).isEqualTo("card")
      assertThat(card.actionList.map { it.id }).contains(AccessibilityNodeInfoCompat.ACTION_CLICK)

      val heading = node(helper, host, 1)
      assertThat(heading.className.toString()).isEqualTo("android.widget.TextView")
      assertThat(heading.text.toString()).isEqualTo("Ada Lovelace")
      assertThat(heading.isHeading).isTrue()
      assertThat(heading.isClickable).isFalse()
      // testTag comes from test_id only, never from the node id.
      assertThat(heading.viewIdResourceName).isNull()

      val body = node(helper, host, 2)
      assertThat(body.text.toString()).isEqualTo("Analyst")
      assertThat(body.isHeading).isFalse()

      // A TEXT with an a11y_label keeps its text and reads the label as its description.
      val price = node(helper, host, 3)
      assertThat(price.className.toString()).isEqualTo("android.widget.TextView")
      assertThat(price.text.toString()).isEqualTo("\$5")
      assertThat(price.contentDescription.toString()).isEqualTo("Five dollars")
      assertThat(body.contentDescription).isNull()

      val image = node(helper, host, 4)
      assertThat(image.className.toString()).isEqualTo("android.widget.ImageView")
      assertThat(image.contentDescription.toString()).isEqualTo("Avatar")
      assertThat(image.text).isNull()

      val button = node(helper, host, 5)
      assertThat(button.className.toString()).isEqualTo("android.widget.Button")
      assertThat(button.text.toString()).isEqualTo("Follow")
      assertThat(button.isClickable).isTrue()
      assertThat(button.isEnabled).isTrue()

      // Bounds: the heading is inside the card and above the body.
      val cardBounds = android.graphics.Rect()
      val headingBounds = android.graphics.Rect()
      val bodyBounds = android.graphics.Rect()
      @Suppress("DEPRECATION") card.getBoundsInParent(cardBounds)
      @Suppress("DEPRECATION") heading.getBoundsInParent(headingBounds)
      @Suppress("DEPRECATION") body.getBoundsInParent(bodyBounds)
      assertThat(cardBounds.contains(headingBounds)).isTrue()
      assertThat(headingBounds.bottom).isAtMost(bodyBounds.top)
      assertThat(headingBounds.isEmpty).isFalse()

      // Touch exploration finds the topmost node: the heading, not the card under it.
      assertThat(
          helper.getVirtualViewAt(headingBounds.exactCenterX(), headingBounds.exactCenterY())
        )
        .isEqualTo(1)

      // ACTION_CLICK runs the node's tap pipeline.
      val provider = helper.getAccessibilityNodeProvider(host)!!
      assertThat(provider.performAction(0, AccessibilityNodeInfoCompat.ACTION_CLICK, null)).isTrue()
      assertThat(provider.performAction(5, AccessibilityNodeInfoCompat.ACTION_CLICK, null)).isTrue()
      assertThat(provider.performAction(2, AccessibilityNodeInfoCompat.ACTION_CLICK, null))
        .isFalse()
    }
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("card_tapped")).isEqualTo("yes")
    assertThat(stateStore.getState("followed")).isEqualTo("yes")
  }

  // --- (c) TalkBack traversal order vs Compose
  // ------------------------------------------------------

  /**
   * What TalkBack reads for every semantics node, in pre-order: the content description when there
   * is one, else the text.
   */
  private fun composeLabels(node: SemanticsNode, out: MutableList<Pair<String, Float>>) {
    val texts = node.config.getOrNull(SemanticsProperties.Text)
    val description = node.config.getOrNull(SemanticsProperties.ContentDescription)
    val label =
      description?.joinToString(" ")?.takeIf { it.isNotEmpty() }
        ?: texts?.joinToString(" ") { it.text }?.takeIf { it.isNotEmpty() }
    if (label != null) out.add(label to node.boundsInRoot.top)
    for (child in node.children) composeLabels(child, out)
  }

  @Test
  fun flatTraversalOrderMatchesComposeSemanticsOrder() {
    val root = page(profileCard())
    val (composeVs, composeStore) = apply(root)
    val (flatVs, flatStore) = apply(root)
    val scene = buildScene(flatVs, CARD_ID)
    var env: FlatActionEnv? = null
    composeTestRule.setContent {
      RenderComposeNode(nodeId = CARD_ID, viewportState = composeVs, stateStore = composeStore)
      env = rememberFlatActionEnv(flatVs, flatStore, null, null)
    }
    composeTestRule.waitForIdle()

    val composeOrder = mutableListOf<Pair<String, Float>>()
    composeLabels(composeTestRule.onRoot(useUnmergedTree = true).fetchSemanticsNode(), composeOrder)
    // Pre-order is also the geometric (top-to-bottom) order TalkBack sorts into for this column.
    val tops = composeOrder.map { it.second }
    assertThat(tops).isInOrder()

    val flatOrder = mutableListOf<String>()
    composeTestRule.runOnIdle {
      val host = View(composeTestRule.activity)
      val helper = FlatA11yHelper(host, env!!)
      helper.scene = scene
      helper.vp = flatVs.getRawHandle()
      val ids = mutableListOf<Int>()
      helper.getVisibleVirtualViews(ids)
      for (id in ids) {
        val info = node(helper, host, id)
        val label =
          info.contentDescription?.toString()?.takeIf { it.isNotEmpty() }
            ?: info.text?.toString()?.takeIf { it.isNotEmpty() }
        if (label != null) flatOrder.add(label)
      }
    }
    // Both carry the image's alt text from the start, at the image's place in the tree: the
    // flat node always has, and Compose's loading stand-in has since it took the alt semantics
    // (a browser reads `alt` for an image it has not shown yet).
    assertThat(flatOrder)
      .containsExactly("Ada Lovelace", "Analyst", "Five dollars", "Avatar", "Follow")
      .inOrder()
    assertThat(flatOrder).isEqualTo(composeOrder.map { it.first })
  }

  // --- (c) Data-bound commands and host functions
  // ---------------------------------------------------------

  private fun strExpr(s: String) =
    com.google.api.expr.v1alpha1.Expr.newBuilder()
      .setConstExpr(com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue(s).build())
      .build()

  @Test
  fun commandsRefRunsTableEntriesAndHostFunctionsReceiveEvaluatedArgs() {
    val calls = java.util.Collections.synchronizedList(mutableListOf<HostFunctionCall>())
    HostFunctionRegistry.register("test.record", allowUntrusted = true) { call ->
      calls.add(call)
      null
    }
    try {
      val setFromTable =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE)
          .setSetStateParams(
            com.google.aetherux.protocol.SetStateParams.newBuilder()
              .setKey("from_table")
              .setValue(lit("yes"))
              .build()
          )
          .build()
      val callHost =
        com.google.aetherux.protocol.Command.newBuilder()
          .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION)
          .setInvokeHostFunctionParams(
            com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
              .setFunctionId("test.record")
              .putArgs("who", strExpr("ada"))
              .build()
          )
          .build()
      // `commands_ref` = ["k_set", "k_missing", "k_host"]: run in order, the unknown key skipped.
      val ref =
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setListExpr(
            com.google.api.expr.v1alpha1.Expr.CreateList.newBuilder()
              .addElements(strExpr("k_set"))
              .addElements(strExpr("k_missing"))
              .addElements(strExpr("k_host"))
              .build()
          )
          .build()
      val root =
        uiNode("root", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(vertical())
          it.addChildren(
            uiNode("ref_card", NodeType.NODE_TYPE_STACK) { c ->
              c.setTestId("ref_card")
              c.setLayoutStyle(vertical())
              c.addActions(
                com.google.aetherux.protocol.Action.newBuilder()
                  .setTrigger("onTap")
                  .setCommandsRef(ref)
                  .build()
              )
              c.addChildren(text("ref_label", "Tap me"))
            }
          )
        }
      fun applyWithTable(): Pair<UiViewportState, StateStore> {
        val vs = UiViewportState()
        val store = StateStore()
        val screen =
          com.google.aetherux.protocol.UIScreen.newBuilder()
            .setScreenId("commands_ref")
            .setRoot(root)
            .putCommandTable(
              "k_set",
              com.google.aetherux.protocol.CommandList.newBuilder()
                .addCommands(setFromTable)
                .build(),
            )
            .putCommandTable(
              "k_host",
              com.google.aetherux.protocol.CommandList.newBuilder().addCommands(callHost).build(),
            )
            .build()
        applySerializedLayout(TestLinker.linked(screen), vs, store)
        return vs to store
      }
      val (composeVs, composeStore) = applyWithTable()
      val (flatVs, flatStore) = applyWithTable()
      var env: FlatActionEnv? = null
      composeTestRule.setContent {
        RenderComposeNode(
          nodeId = "root",
          viewportState = composeVs,
          stateStore = composeStore,
          navigationListener = RecordingNavigation(),
        )
        env = rememberFlatActionEnv(flatVs, flatStore, null, RecordingNavigation())
      }
      composeTestRule.waitForIdle()

      composeTestRule.onNodeWithTag("ref_card").performClick()
      composeTestRule.waitForIdle()
      assertThat(composeStore.getState("from_table")).isEqualTo("yes")
      assertThat(calls).hasSize(1)

      val vp = flatVs.getRawHandle()
      composeTestRule.runOnIdle {
        assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "ref_card").handle)).isTrue()
      }
      composeTestRule.waitForIdle()
      assertThat(flatStore.getState("from_table")).isEqualTo("yes")
      assertThat(calls).hasSize(2)
      for (call in calls) {
        assertThat(call.functionId).isEqualTo("test.record")
        assertThat(call.args).containsExactly("who", "ada")
      }
    } finally {
      HostFunctionRegistry.unregister("test.record")
    }
  }

  private fun itemField(field: String) =
    com.google.api.expr.v1alpha1.Expr.newBuilder()
      .setSelectExpr(
        com.google.api.expr.v1alpha1.Expr.Select.newBuilder()
          .setOperand(
            com.google.api.expr.v1alpha1.Expr.newBuilder()
              .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("item"))
          )
          .setField(field)
      )
      .build()

  private fun recordHost(argField: String) =
    com.google.aetherux.protocol.Command.newBuilder()
      .setType(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION)
      .setInvokeHostFunctionParams(
        com.google.aetherux.protocol.InvokeHostFunctionParams.newBuilder()
          .setFunctionId("test.row")
          .putArgs("who", itemField(argField))
          .build()
      )
      .build()

  @Test
  fun listRowVariablesReachCommandsRefAndHostFunctionArgs() {
    val calls = java.util.Collections.synchronizedList(mutableListOf<HostFunctionCall>())
    HostFunctionRegistry.register("test.row", allowUntrusted = true) { call ->
      calls.add(call)
      null
    }
    try {
      // Each row's tap calls the host with its own item, then runs the table entry its item names
      // (`commands_ref` = item.cmd), whose host call also reads the row's item.
      val row =
        uiNode("row", NodeType.NODE_TYPE_STACK) { c ->
          c.setLayoutStyle(vertical())
          c.addActions(
            com.google.aetherux.protocol.Action.newBuilder()
              .setTrigger("onTap")
              .addCommands(recordHost("name"))
              .setCommandsRef(itemField("cmd"))
              .build()
          )
          c.addChildren(text("row_label", "Row"))
        }
      val feed =
        uiNode("feed", NodeType.NODE_TYPE_EACH) {
          it.setRepeater(
            com.google.aetherux.protocol.RepeaterInfo.newBuilder()
              .setItemsStateKey("items")
              .setItemVariableName("item")
          )
          it.addChildren(row)
        }
      val root =
        uiNode("root", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(vertical())
          it.addChildren(feed)
        }
      val vs = UiViewportState()
      val store = StateStore()
      store.setState(
        "items",
        """[{"name":"ada","cmd":"k_nick","nick":"countess"},""" +
          """{"name":"bob","cmd":"k_nick","nick":"builder"}]""",
      )
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("row_scope")
          .setRoot(root)
          .putCommandTable(
            "k_nick",
            com.google.aetherux.protocol.CommandList.newBuilder()
              .addCommands(recordHost("nick"))
              .build(),
          )
          .build()
      applySerializedLayout(TestLinker.linked(screen), vs, store)
      var env: FlatActionEnv? = null
      composeTestRule.setContent {
        env = rememberFlatActionEnv(vs, store, null, RecordingNavigation())
      }
      composeTestRule.waitForIdle()

      val vp = vs.getRawHandle()
      composeTestRule.runOnIdle {
        assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "feed:1:row").handle)).isTrue()
        assertThat(FlatNodeActions.click(env!!, vp, upbFindById(vp, "feed:0:row").handle)).isTrue()
      }
      composeTestRule.waitForIdle()
      assertThat(calls.map { it.args["who"] })
        .containsExactly("bob", "builder", "ada", "countess")
        .inOrder()
    } finally {
      HostFunctionRegistry.unregister("test.row")
    }
  }

  @Test
  fun mountSerializedLayout_asyncColdBootBuildsSceneOnPrefetchThreadAndBindsFlat() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(vertical())
        it.addChildren(text(" async_label", "Cold boot on background thread"))
      }
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("async_boot")
        .setRoot(root)
        .build()
    val linked = TestLinker.linked(screen)

    com.google.aetherux.render.FlatScreenView.ensureColdBootThreadStarted()
    val view = com.google.aetherux.render.FlatScreenView(composeTestRule.activity)
    var started = false
    val finishedLatch = java.util.concurrent.CountDownLatch(1)
    val (vs, _) =
      view.mountSerializedLayout(
        screenBytes = linked,
        prewarmWidthPx = 400,
        forceAsyncColdBoot = true,
        onAsyncStart = { started = true },
        onAsyncFinish = { finishedLatch.countDown() },
      )
    assertThat(started).isTrue()
    val startNs = System.nanoTime()
    while (finishedLatch.count > 0 && System.nanoTime() - startNs < 5_000_000_000L) {
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      Thread.sleep(5)
    }
    org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    assertThat(finishedLatch.count).isEqualTo(0L)
    assertThat(view.isFlat).isTrue()
    assertThat(view.sceneBuilds).isEqualTo(1)
    assertThat(vs.getRawHandleOrZero()).isNotEqualTo(0L)
    view.measure(
      View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY),
      View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.AT_MOST),
    )
    // Measuring at the prewarmed width must be a 100% cache hit with zero extra scene builds.
    assertThat(view.sceneBuilds).isEqualTo(1)
    view.release()
  }

  @Test
  fun mountSerializedLayout_firstMeasureAppliesFinishedColdBootInline() {
    val root =
      uiNode("root", NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(vertical())
        it.addChildren(text("rendezvous_label", "First frame has content"))
      }
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("rendezvous")
        .setRoot(root)
        .build()
    val linked = TestLinker.linked(screen)

    com.google.aetherux.render.FlatScreenView.ensureColdBootThreadStarted()
    val view = com.google.aetherux.render.FlatScreenView(composeTestRule.activity)
    var finishes = 0
    view.mountSerializedLayout(
      screenBytes = linked,
      prewarmWidthPx = 400,
      forceAsyncColdBoot = true,
      onAsyncFinish = { finishes++ },
    )
    // Wait for the background boot only (the prefetch thread is serial), leaving its main-thread
    // apply message unprocessed, as when VSync's traversal runs before that message.
    val bgDone = java.util.concurrent.CountDownLatch(1)
    com.google.aetherux.render.FlatScenePrefetcher.postColdBoot { bgDone.countDown() }
    assertThat(bgDone.await(5, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
    assertThat(view.isFlat).isFalse()

    view.measure(
      View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY),
      View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.AT_MOST),
    )
    // The measure pass picked up the pre-built scene: content on the first frame.
    assertThat(view.isFlat).isTrue()
    assertThat(view.measuredHeight).isGreaterThan(0)
    assertThat(view.sceneBuilds).isEqualTo(1)
    assertThat(finishes).isEqualTo(1)

    // The queued apply message is then a no-op.
    org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    assertThat(view.sceneBuilds).isEqualTo(1)
    assertThat(finishes).isEqualTo(1)
    view.release()
  }

  @Test
  fun deferredViewport_orZeroNeverCreatesNativeSide_getRawHandleDoes() {
    val vs = UiViewportState(deferNativeInit = true)
    val store = StateStore(deferNativeInit = true)
    // A UI-thread reader during a background cold boot sees "no tree" rather than racing it.
    assertThat(vs.getRawHandleOrZero()).isEqualTo(0L)
    assertThat(vs.getRawHandleOrZero()).isEqualTo(0L)
    val handle = vs.getRawHandle()
    assertThat(handle).isNotEqualTo(0L)
    assertThat(vs.getRawHandleOrZero()).isEqualTo(handle)
    assertThat(store.getRawHandle()).isNotEqualTo(0L)
    vs.close()
    store.close()
    assertThat(vs.getRawHandleOrZero()).isEqualTo(0L)
    assertThat(runCatching { vs.getRawHandle() }.exceptionOrNull())
      .isInstanceOf(IllegalStateException::class.java)
    assertThat(runCatching { store.getRawHandle() }.exceptionOrNull())
      .isInstanceOf(IllegalStateException::class.java)
  }

  @Test
  fun prewarmLocalAssetImage_decodesOtaAssetIntoBitmapCacheOffTheLoader() {
    val ctx = composeTestRule.activity
    val name = "flat_prewarm_test.png"
    val dir = java.io.File(ctx.filesDir, "aether_ota_assets").apply { mkdirs() }
    val file = java.io.File(dir, name)
    val bitmap =
      android.graphics.Bitmap.createBitmap(4, 3, android.graphics.Bitmap.Config.ARGB_8888)
    file.outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
    val url = "asset://$name"
    try {
      com.google.aetherux.render.bitmapCache.remove(url)
      assertThat(com.google.aetherux.render.prewarmLocalAssetImage(url, ctx, null)).isTrue()
      val cached = com.google.aetherux.render.bitmapCache[url]
      assertThat(cached).isNotNull()
      assertThat(cached!!.width).isEqualTo(4)
      assertThat(cached.height).isEqualTo(3)
      // Only local assets are prewarmed; everything else stays with the loader.
      assertThat(
          com.google.aetherux.render.prewarmLocalAssetImage("asset://missing.png", ctx, null)
        )
        .isFalse()
      assertThat(
          com.google.aetherux.render.prewarmLocalAssetImage("https://example.com/a.png", ctx, null)
        )
        .isFalse()
    } finally {
      com.google.aetherux.render.bitmapCache.remove(url)
      file.delete()
    }
  }

  @Test
  fun flatScreenView_evaluatesStateUpdatesAndSubmitStateUpdateOnPrefetchThread() {
    val labelExpr =
      com.google.api.expr.v1alpha1.Expr.newBuilder()
        .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName("badge_text"))
        .build()
    val root =
      uiNode("root", NodeType.NODE_TYPE_STACK) {
        it.setLayoutStyle(vertical())
        it.addChildren(
          text("badge", "Initial") { node ->
            node.addStateBindings(
              com.google.aetherux.protocol.StateBinding.newBuilder()
                .setKey("value")
                .setAst(labelExpr)
            )
          }
        )
      }
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId("bg_state")
        .setRoot(root)
        .build()
    val linked = TestLinker.linked(screen)

    com.google.aetherux.render.FlatScreenView.ensureColdBootThreadStarted()
    val view = com.google.aetherux.render.FlatScreenView(composeTestRule.activity)
    var supplierThreadName = ""
    val (vs, store) =
      view.mountSerializedLayout(
        screenBytesSupplier = {
          supplierThreadName = Thread.currentThread().name
          linked
        },
        prewarmWidthPx = 400,
      )
    val bootDone = java.util.concurrent.CountDownLatch(1)
    com.google.aetherux.render.FlatScenePrefetcher.postColdBoot { bootDone.countDown() }
    assertThat(bootDone.await(5, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
    view.measure(
      View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY),
      View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.AT_MOST),
    )
    assertThat(supplierThreadName).isEqualTo("AetherFlatPrefetch")
    assertThat(view.isFlat).isTrue()
    assertThat(view.sceneBuilds).isEqualTo(1)

    // 1. Point state update (applyStateString) runs on AetherFlatPrefetch and rebuilds scene.
    vs.applyStateString("badge_text", "Updated via applyStateString")
    val bgDone1 = java.util.concurrent.CountDownLatch(1)
    com.google.aetherux.render.FlatScenePrefetcher.postColdBoot { bgDone1.countDown() }
    assertThat(bgDone1.await(5, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
    org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    assertThat(store.getState("badge_text")).isEqualTo("Updated via applyStateString")
    assertThat(view.sceneBuilds).isEqualTo(2)

    // 2. Composite state mutation (submitStateUpdate) runs on AetherFlatPrefetch.
    var mutationThreadName = ""
    view.submitStateUpdate { viewport, stateStore ->
      mutationThreadName = Thread.currentThread().name
      stateStore.setState("badge_text", "Updated via submitStateUpdate")
      viewport.applyChangedKeys(listOf("badge_text"))
    }
    val bgDone2 = java.util.concurrent.CountDownLatch(1)
    com.google.aetherux.render.FlatScenePrefetcher.postColdBoot { bgDone2.countDown() }
    assertThat(bgDone2.await(5, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
    org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    assertThat(mutationThreadName).isEqualTo("AetherFlatPrefetch")
    assertThat(store.getState("badge_text")).isEqualTo("Updated via submitStateUpdate")
    assertThat(view.sceneBuilds).isEqualTo(3)

    view.release()
    vs.close()
    store.close()
  }

  @Test
  fun mountSerializedLayout_asyncColdBootPrebuildsLazyAndEagerScrollViewsOnBackgroundThread() {
    for (virtualize in listOf(true, false)) {
      val row =
        uiNode("row", NodeType.NODE_TYPE_STACK) { c ->
          c.setLayoutStyle(vertical().setWidth(dp(200f)).setHeight(dp(36f)))
          c.addChildren(text("row_label", "Row"))
        }
      val each =
        uiNode("rows_each", NodeType.NODE_TYPE_EACH) {
          it.setLayoutStyle(vertical())
          it.setRepeater(
            com.google.aetherux.protocol.RepeaterInfo.newBuilder()
              .setItemsStateKey("set:rows")
              .setItemVariableName("r")
          )
          it.addChildren(row)
        }
      val scroll =
        uiNode("scroll", NodeType.NODE_TYPE_SCROLL_VIEW) { sv ->
          sv.setLayoutStyle(vertical().setWidth(dp(200f)).setHeight(dp(200f)))
          sv.setScrollVirtualized(virtualize)
          sv.addChildren(each)
        }
      val root =
        uiNode("root", NodeType.NODE_TYPE_STACK) {
          it.setLayoutStyle(vertical().setWidth(dp(200f)).setHeight(dp(240f)))
          it.addChildren(scroll)
        }
      val screen =
        com.google.aetherux.protocol.UIScreen.newBuilder()
          .setScreenId("cold_scroll_$virtualize")
          .setRoot(root)
          .build()
      val linked = TestLinker.linked(screen)
      val rowSync =
        com.google.aetherux.render.KeyedEntityListSync<Int>(
          setId = "set:rows",
          entityType = "row",
          keyOf = { it.toString() },
          propertiesOf = { mapOf("id" to it) },
        )
      val deltaBytes = rowSync.diff((1..5).toList())!!
      val responseBytes =
        com.google.aetherux.protocol.LayoutResponse.newBuilder()
          .setVisualTree(linked)
          .setInitialEntities(deltaBytes)
          .build()
          .toByteArray()

      com.google.aetherux.render.FlatScreenView.ensureColdBootThreadStarted()
      val view = com.google.aetherux.render.FlatScreenView(composeTestRule.activity)
      val vs = UiViewportState(deferNativeInit = true)
      val store = StateStore(deferNativeInit = true)
      view.mountSerializedLayout(
        screenBytesSupplier = { responseBytes },
        viewportState = vs,
        stateStore = store,
        prewarmWidthPx = 400,
        forceAsyncColdBoot = true,
      )
      val bgDone = java.util.concurrent.CountDownLatch(1)
      com.google.aetherux.render.FlatScenePrefetcher.postColdBoot { bgDone.countDown() }
      assertThat(bgDone.await(5, java.util.concurrent.TimeUnit.SECONDS)).isTrue()
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()

      assertThat(view.isFlat).isTrue()
      assertThat(view.sceneBuilds).isEqualTo(1)
      val hostView = view.getChildAt(0) as android.view.ViewGroup
      assertThat(hostView.childCount).isEqualTo(1)
      if (virtualize) {
        assertThat(hostView.getChildAt(0))
          .isInstanceOf(com.google.aetherux.render.FlatRecyclerView::class.java)
      } else {
        assertThat(hostView.getChildAt(0))
          .isInstanceOf(com.google.aetherux.render.FlatScrollView::class.java)
      }
      view.measure(
        View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY),
        View.MeasureSpec.makeMeasureSpec(480, View.MeasureSpec.EXACTLY),
      )
      view.layout(0, 0, 400, 480)
      assertThat(view.sceneBuilds).isEqualTo(1)
      view.release()
      vs.close()
      store.close()
    }
  }
}
