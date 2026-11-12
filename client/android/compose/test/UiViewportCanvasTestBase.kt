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
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.RenderComposeNode
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.id
import com.google.common.truth.Truth.assertThat
import org.junit.BeforeClass
import org.junit.Rule

/**
 * Shared fixture for the `UiViewportCanvas` suites: the Compose rule, the native library load and
 * the arena helpers that push test screens through the production entry point.
 */
abstract class UiViewportCanvasTestBase {

  // Outermost: keeps a test's leftover main-looper work from wedging later tests (see the rule).
  @get:Rule(order = 0) val mainLooperDrain = MainLooperDrainRule()

  @get:Rule(order = 1) val composeTestRule = createAndroidComposeRule<ComponentActivity>()

  // --- Arena test helpers ----------------------------------------------------
  //
  // Renderers read node attributes out of the upb arena, so handing a synthetic
  // `TestNode` straight to `RenderComposeNode` leaves nothing to read: the
  // viewport has no tree and every lookup answers with a default. These push a
  // real screen through the same entry point production uses, so a test node is
  // a node the tree can actually find.

  /** A `LiteralValue` holding [s], for `component_props`. */
  protected fun lit(s: String) =
    com.google.aetherux.protocol.LiteralValue.newBuilder().setStringValue(s).build()

  /** A `UINode` of [type] with [id], carrying [props] as component props (or typed actions). */
  protected fun uiNode(
    id: String,
    type: com.google.aetherux.protocol.NodeType,
    props: Map<String, String> = emptyMap(),
    protoActions: List<com.google.aetherux.protocol.Action> = emptyList(),
    build: (com.google.aetherux.protocol.UINode.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.UINode {
    val actionKeys = setOf("onTap", "onPress", "onClick", "onAppear", "onChange", "onSubmit")
    val b = com.google.aetherux.protocol.UINode.newBuilder().setId(id).setType(type)
    for ((k, v) in props) {
      if (k in actionKeys) {
        b.addActions(
          com.google.aetherux.protocol.Action.newBuilder().setTrigger(k).setScriptPayload(v).build()
        )
      } else {
        b.putComponentProps(k, lit(v))
      }
    }
    for (action in protoActions) {
      b.addActions(action)
    }
    build(b)
    return b.build()
  }

  /**
   * Builds a typed [com.google.aetherux.protocol.Command] of [type]; [build] fills in the matching
   * `*_params` member of the payload oneof.
   */
  protected fun cmd(
    type: com.google.aetherux.protocol.CommandType,
    build: (com.google.aetherux.protocol.Command.Builder) -> Unit = {},
  ): com.google.aetherux.protocol.Command {
    val b = com.google.aetherux.protocol.Command.newBuilder().setType(type)
    build(b)
    return b.build()
  }

  /**
   * Builds a typed proto [com.google.aetherux.protocol.Action] for [trigger] carrying [commands].
   *
   * `UpbNode.findProtoAction` -> `handleProtoAction` -> `handleProtoCommand` is the only route
   * production code takes to run a handler, so a test that injects one of these exercises the same
   * dispatch the app uses.
   */
  protected fun protoAction(
    trigger: String,
    vararg commands: com.google.aetherux.protocol.Command,
    debounceMs: Int = 0,
    throttleMs: Int = 0,
  ): com.google.aetherux.protocol.Action {
    val b = com.google.aetherux.protocol.Action.newBuilder().setTrigger(trigger)
    commands.forEach { b.addCommands(it) }
    if (debounceMs > 0) b.setDebounceMs(debounceMs)
    if (throttleMs > 0) b.setThrottleMs(throttleMs)
    return b.build()
  }

  /** A SET_STATE command writing the literal [value] to [key]. */
  protected fun setStateCmd(key: String, value: String): com.google.aetherux.protocol.Command =
    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
      it.setSetStateParams(
        com.google.aetherux.protocol.SetStateParams.newBuilder().setKey(key).setValue(lit(value))
      )
    }

  /** A NAVIGATE command to [screenId], or through history by [historyDelta] when it is not 0. */
  protected fun navigateCmd(
    screenId: String = "",
    historyDelta: Int = 0,
  ): com.google.aetherux.protocol.Command =
    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
      val p = com.google.aetherux.protocol.NavigateParams.newBuilder()
      if (screenId.isNotEmpty()) p.setScreenId(screenId)
      if (historyDelta != 0) p.setHistoryDelta(historyDelta)
      it.setNavigateParams(p)
    }

  /**
   * Runs [commands] as one typed action through the production dispatch, the way a tap on a node
   * carrying them would.
   */
  protected fun dispatch(
    stateStore: StateStore,
    scope: kotlinx.coroutines.CoroutineScope,
    vararg commands: com.google.aetherux.protocol.Command,
    viewportState: UiViewportState? = null,
    context: android.content.Context? = null,
    navigationListener: NavigationListener? = null,
    currentPath: String? = null,
  ) {
    handleProtoAction(
      action = protoAction("onTap", *commands),
      stateStore = stateStore,
      scope = scope,
      navigationListener = navigationListener,
      context = context,
      viewportState = viewportState,
      currentPath = currentPath,
    )
  }

  /**
   * Polls until [key] holds [expected], then asserts it does. Scripts run on their own thread, so
   * the only honest way to observe one is to wait for it.
   */
  protected fun awaitState(stateStore: StateStore, key: String, expected: String) {
    val deadline = System.currentTimeMillis() + 5_000
    while (System.currentTimeMillis() < deadline && stateStore.getState(key) != expected) {
      org.robolectric.shadows.ShadowLooper.idleMainLooper()
      Thread.sleep(10)
    }
    assertThat(stateStore.getState(key)).isEqualTo(expected)
  }

  /** Makes [root] the viewport's layout, so arena reads against it resolve. */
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

  // --- Proto command coverage -------------------------------------------------
  //
  // One test per CommandType that previously had no proto-path coverage. Each
  // asserts the *terminal* effect -- the clipboard, the started intent, the
  // adapter callback, the navigation listener -- never the JSON encoding, and
  // never a state key that nothing reads. `handleProtoCommand` is the target of
  // the JSON collapse, so these are the tests that have to hold it still.

  /**
   * Runs [body] with a scope whose children are awaited, so `scope.launch` branches are testable.
   */
  protected fun withAwaitedScope(body: (kotlinx.coroutines.CoroutineScope) -> Unit) {
    kotlinx.coroutines.runBlocking { body(this) }
  }

  companion object {
    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  // --- Typed-field parity regressions (B1..B18) --------------------------------

  /** A `DimensionValue` in dp. */
  protected fun dpDim(v: Float) =
    com.google.aetherux.protocol.DimensionValue.newBuilder().setDp(v).build()

  /** A `DimensionValue` as a 0..1 fraction. */
  protected fun pctDim(v: Float) =
    com.google.aetherux.protocol.DimensionValue.newBuilder().setPercentage(v).build()

  protected fun argb(v: Long) =
    com.google.aetherux.protocol.ColorValue.newBuilder().setArgb(v.toInt()).build()

  /** Applies [root] and returns the arena pointer plus the node with [id]. */
  protected fun arenaNode(
    root: com.google.aetherux.protocol.UINode,
    id: String,
  ): Pair<Long, com.google.aetherux.render.UpbNode> {
    val viewportState = trustedViewportState()
    val stateStore = StateStore()
    applyTestScreen(viewportState, stateStore, root)
    val vp = viewportState.getRawHandle()
    val n = com.google.aetherux.render.upbFindById(vp, id)
    assertThat(n.isValid).isTrue()
    return vp to n
  }

  // --- Phase 3A typed-field parity (layout_direction, typography, a11y, borders) ------------

  protected fun layoutStyle() = com.google.aetherux.protocol.LayoutStyle.newBuilder()

  // --- Phase 4b: Rust flex host gaps (README §6.4) -------------------------------------------

  protected fun nt(name: String) = com.google.aetherux.protocol.NodeType.valueOf("NODE_TYPE_$name")

  protected fun boundsOf(tag: String) =
    composeTestRule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot

  protected fun renderRoot(
    root: com.google.aetherux.protocol.UINode,
    renderId: String = root.id,
  ): Pair<UiViewportState, StateStore> {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    applyTestScreen(viewportState, stateStore, root)
    composeTestRule.setContent {
      RenderComposeNode(nodeId = renderId, viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    return viewportState to stateStore
  }
}
