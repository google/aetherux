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

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.performClick
import com.google.aetherux.adapter.NavigationListener
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.ScrollRegistry
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.findProtoAction
import com.google.aetherux.render.handleProtoAction
import com.google.aetherux.render.urlConnectionFactory
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import java.io.File
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Proto command coverage: state writes, batches, navigation, dialogs, clipboard, camera, share,
 * forms, scrolling and the shared transition and scroll vectors.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class AetherHostCommandTest : AetherHostTestBase() {

  /**
   * Proves the typed-action harness reaches the production proto dispatch.
   *
   * This is the entry point every new action test should use. It deliberately asserts the terminal
   * effect (the state the command was supposed to write) rather than any intermediate encoding.
   */
  @Test
  fun testProtoActionHarnessReachesProtoDispatch() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    val root =
      uiNode(
        "tap_target",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON,
        protoActions =
          listOf(
            protoAction(
              "onTap",
              cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
                it.setSetStateParams(
                  com.google.aetherux.protocol.SetStateParams.newBuilder()
                    .setKey("greeting")
                    .setValue(lit("hello from proto"))
                )
              },
            )
          ),
      )
    applyTestScreen(viewportState, stateStore, root)

    val vp = viewportState.getRawHandle()
    val node = com.google.aetherux.render.upbRoot(vp)
    assertThat(node.isValid).isTrue()

    // The production gate: ComponentRegistry only reaches handleProtoAction when this resolves.
    val action = node.findProtoAction(vp, "onTap", viewportState = viewportState)
    assertThat(action).isNotNull()
    assertThat(action!!.commandsCount).isEqualTo(1)

    handleProtoAction(
      action = action,
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
      actionKey = "tap_target:onTap",
    )

    assertThat(stateStore.getState("greeting")).isEqualTo("hello from proto")
    viewportState.close()
  }

  @Test
  fun testProtoToggleStateFlipsInBothDirections() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val toggle =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_STATE) {
        it.setToggleStateParams(
          com.google.aetherux.protocol.ToggleStateParams.newBuilder().setKey("menu_open")
        )
      }

    // Absent reads as false, so the first toggle must turn it on.
    handleProtoCommand(cmd = toggle, stateStore = stateStore, scope = scope)
    assertThat(stateStore.getState("menu_open")).isEqualTo("true")

    handleProtoCommand(cmd = toggle, stateStore = stateStore, scope = scope)
    assertThat(stateStore.getState("menu_open")).isEqualTo("false")
  }

  @Test
  fun testProtoBatchAppliesEveryChildWrite() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    var stateChangedCalls = 0

    fun setStateCmd(key: String, value: String) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) {
        it.setSetStateParams(
          com.google.aetherux.protocol.SetStateParams.newBuilder().setKey(key).setValue(lit(value))
        )
      }

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_BATCH) {
          it.setBatchParams(
            com.google.aetherux.protocol.BatchParams.newBuilder()
              .addCommands(setStateCmd("first", "1"))
              .addCommands(setStateCmd("second", "2"))
              .addCommands(setStateCmd("third", "3"))
          )
        },
      stateStore = stateStore,
      scope = scope,
      onStateChanged = { stateChangedCalls++ },
    )

    assertThat(stateStore.getState("first")).isEqualTo("1")
    assertThat(stateStore.getState("second")).isEqualTo("2")
    assertThat(stateStore.getState("third")).isEqualTo("3")
    // The point of BATCH is one recomposition for N writes, not N recompositions.
    assertThat(stateChangedCalls).isEqualTo(1)
  }

  @Test
  fun testProtoParallelRunsEveryChildCommand() {
    val stateStore = StateStore()
    withAwaitedScope { scope ->
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_PARALLEL) {
            it.setParallelCommandParams(
              com.google.aetherux.protocol.ParallelCommandParams.newBuilder()
                .addCommands(
                  cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) { c ->
                    c.setSetStateParams(
                      com.google.aetherux.protocol.SetStateParams.newBuilder()
                        .setKey("par_a")
                        .setValue(lit("A"))
                    )
                  }
                )
                .addCommands(
                  cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) { c ->
                    c.setSetStateParams(
                      com.google.aetherux.protocol.SetStateParams.newBuilder()
                        .setKey("par_b")
                        .setValue(lit("B"))
                    )
                  }
                )
            )
          },
        stateStore = stateStore,
        scope = scope,
      )
    }
    assertThat(stateStore.getState("par_a")).isEqualTo("A")
    assertThat(stateStore.getState("par_b")).isEqualTo("B")
  }

  @Test
  fun testProtoDelayedRunsItsNestedCommand() {
    val stateStore = StateStore()
    withAwaitedScope { scope ->
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DELAYED) {
            it.setDelayedCommandParams(
              com.google.aetherux.protocol.DelayedCommandParams.newBuilder()
                .setDelayMs(1)
                .setCommand(
                  cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) { c ->
                    c.setSetStateParams(
                      com.google.aetherux.protocol.SetStateParams.newBuilder()
                        .setKey("deferred")
                        .setValue(lit("ran"))
                    )
                  }
                )
            )
          },
        stateStore = stateStore,
        scope = scope,
      )
      assertThat(stateStore.getState("deferred")).isNull()
    }
    assertThat(stateStore.getState("deferred")).isEqualTo("ran")
  }

  @Test
  fun testProtoNavigateNotifiesNavigationListener() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    var navigatedTo: String? = null
    var navigatedReplace: Boolean? = null
    val listener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          navigatedTo = url
          navigatedReplace = replace
        }
      }

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
          it.setNavigateParams(
            com.google.aetherux.protocol.NavigateParams.newBuilder()
              .setScreenId("/profile")
              .setReplace(true)
          )
        },
      stateStore = stateStore,
      scope = scope,
      navigationListener = listener,
      currentPath = "/home",
    )

    assertThat(navigatedTo).isEqualTo("/profile")
    assertThat(navigatedReplace).isTrue()
  }

  /**
   * Regression test: a navigation link inside a modal `NODE_TYPE_DRAWER` (`Popup` subcomposition)
   * whose `onTap` runs `COMMAND_TYPE_NAVIGATE` followed by `COMMAND_TYPE_SET_STATE(sys.drawer_open,
   * false)` must complete the asynchronous navigation on the viewport's root coroutine scope rather
   * than failing with `LeftCompositionCancellationException` when the drawer's `Popup` leaves the
   * composition.
   */
  @Test
  fun testDrawerLinkTapNavigatesAndClosesDrawerWithoutCancellingScope() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    try {
      val targetScreenBytes =
        TestLinker.linked(
          com.google.aetherux.protocol.UIScreen.newBuilder()
            .setScreenId("target_screen")
            .setRoot(
              uiNode("target_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { root ->
                root.addChildren(
                  uiNode("target_text", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
                    t.setTextValue("Arrived at Architecture")
                  }
                )
              }
            )
            .build()
        )

      val homeRoot =
        uiNode("home_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { root ->
          root.addChildren(
            uiNode("drawer", com.google.aetherux.protocol.NodeType.NODE_TYPE_DRAWER) { d ->
              d.setDrawerVisibleKey("sys.drawer_open")
              d.setDrawerModal(true)
              d.addChildren(
                uiNode(
                  "drawer_link",
                  com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT,
                  protoActions =
                    listOf(
                      protoAction(
                        "onTap",
                        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) { c ->
                          c.setNavigateParams(
                            com.google.aetherux.protocol.NavigateParams.newBuilder()
                              .setScreenId("/docs/architecture")
                          )
                        },
                        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_STATE) { c ->
                          c.setSetStateParams(
                            com.google.aetherux.protocol.SetStateParams.newBuilder()
                              .setKey("sys.drawer_open")
                              .setValue(
                                com.google.aetherux.protocol.LiteralValue.newBuilder()
                                  .setBoolValue(false)
                                  .build()
                              )
                          )
                        },
                      )
                    ),
                ) { lnk ->
                  lnk.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_A)
                  lnk.setTextValue("Core Architecture")
                  lnk.setUrl("/docs/architecture")
                }
              )
            }
          )
        }
      applyTestScreen(viewportState, stateStore, homeRoot)
      stateStore.setState("sys.drawer_open", "true")

      val router = viewportState.getOrCreateEngine(stateStore, null).getRouter()
      router.registerRoute(
        "/docs/architecture",
        targetScreenBytes,
        com.google.aetherux.render.AetherHostState.RouteTrust(
          true,
          emptyList(),
          "/docs/architecture",
        ),
      )

      composeTestRule.setContent {
        AetherHost(viewportState = viewportState, stateStore = stateStore, activePath = "/docs")
      }
      composeTestRule.waitForIdle()

      composeTestRule.onNode(hasText("Core Architecture")).performClick()
      composeTestRule.waitUntil(15_000) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        viewportState.currentRoute == "/docs/architecture" &&
          composeTestRule
            .onAllNodes(hasText("Arrived at Architecture"))
            .fetchSemanticsNodes()
            .isNotEmpty()
      }
      composeTestRule.waitForIdle()

      assertThat(stateStore.getState("sys.drawer_open")).isEqualTo("false")
      assertThat(viewportState.currentRoute).isEqualTo("/docs/architecture")
      composeTestRule.onNode(hasText("Arrived at Architecture")).assertExists()
    } finally {
      viewportState.close()
    }
  }

  @Test
  fun testProtoNavigateBlocksDangerousSchemesOnUntrustedRoute() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val reached = mutableListOf<String>()
    val listener =
      object : NavigationListener {
        override fun onNavigate(url: String, replace: Boolean) {
          reached.add(url)
        }
      }

    for (hostile in listOf("javascript:alert(1)", "data:text/html,x", "file:///etc/passwd")) {
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) {
            it.setNavigateParams(
              com.google.aetherux.protocol.NavigateParams.newBuilder().setScreenId(hostile)
            )
          },
        stateStore = stateStore,
        scope = scope,
        navigationListener = listener,
        viewportState = viewportState,
      )
    }

    assertThat(reached).isEmpty()
    viewportState.close()
  }

  @Test
  fun testProtoServerActionRollsBackOptimisticStateWhenRpcIsNotAllowed() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    stateStore.setState("like_count", "7")

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERVER_ACTION) {
          it.setServerActionParams(
            com.google.aetherux.protocol.ServerActionParams.newBuilder()
              .setUrl("https://evil.example/like")
              .setTargetStateKey("like_count")
              .setOptimisticState(
                com.google.api.expr.v1alpha1.Expr.newBuilder()
                  .setConstExpr(
                    com.google.api.expr.v1alpha1.Constant.newBuilder().setStringValue("8")
                  )
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )

    // The optimistic write is applied and then undone, because the endpoint is
    // not on the allowlist for an untrusted route.
    assertThat(stateStore.getState("like_count")).isEqualTo("7")
    viewportState.close()
  }

  @Test
  fun testProtoDialogRoutesUntrustedAlertToTheInAppDialogModel() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.CONFIRM)
              .setTitle("Delete?")
              .setMessage("This cannot be undone.")
          )
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )

    // An untrusted route must never be able to raise a real system AlertDialog;
    // it gets the sandboxed in-app model instead.
    val model = viewportState.untrustedDialog.value
    assertThat(model).isNotNull()
    assertThat(model!!.title).isEqualTo("Delete?")
    assertThat(model.message).isEqualTo("This cannot be undone.")
    assertThat(model.buttons.map { b -> b.text }).containsExactly("OK", "Cancel").inOrder()
    viewportState.close()
  }

  /**
   * Regression test for `AetherHost` rendering `UntrustedDialogOverlay` when `navigationStack` is
   * non-empty (after navigating via `Router`).
   */
  @Test
  fun testUntrustedDialogOverlayRendersWhenNavigationStackIsNonEmpty() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    try {
      val homeRoot =
        uiNode("home_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
          it.addChildren(
            uiNode("go_untrusted", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn ->
              btn.setTextValue("Open Untrusted")
              btn.addActions(
                protoAction(
                  "onTap",
                  cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_NAVIGATE) { c ->
                    c.setNavigateParams(
                      com.google.aetherux.protocol.NavigateParams.newBuilder()
                        .setScreenId("/untrusted_alert")
                    )
                  },
                )
              )
            }
          )
        }
      val untrustedScreenBytes =
        TestLinker.linkedRoot(
          uiNode("untrusted_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
            it.addChildren(
              uiNode("trigger_alert", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn
                ->
                btn.setTextValue("Show Alert")
                btn.addActions(
                  protoAction(
                    "onTap",
                    cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) { c ->
                      c.setDialogParams(
                        com.google.aetherux.protocol.DialogParams.newBuilder()
                          .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.CONFIRM)
                          .setTitle("Untrusted Confirm")
                          .setMessage("Rendered after push")
                      )
                    },
                  )
                )
              }
            )
          }
        )
      applyTestScreen(viewportState, stateStore, homeRoot)
      val router = viewportState.getOrCreateEngine(stateStore, null).getRouter()
      router.registerRoute(
        "/untrusted_alert",
        untrustedScreenBytes,
        com.google.aetherux.render.AetherHostState.RouteTrust(
          false,
          emptyList(),
          "/untrusted_alert",
        ),
      )

      var activePath = "/home"
      composeTestRule.setContent {
        AetherHost(
          viewportState = viewportState,
          stateStore = stateStore,
          activePath = "/home",
          onActivePathChanged = { activePath = it },
        )
      }
      composeTestRule.waitForIdle()

      composeTestRule.onNode(hasText("Open Untrusted")).performClick()
      composeTestRule.waitUntil(15_000) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        viewportState.currentRoute == "/untrusted_alert" &&
          activePath == "/untrusted_alert" &&
          composeTestRule.onAllNodes(hasText("Show Alert")).fetchSemanticsNodes().isNotEmpty()
      }
      composeTestRule.waitForIdle()

      composeTestRule.onNode(hasText("Show Alert")).performClick()
      composeTestRule.waitForIdle()

      composeTestRule.onNode(hasText("Untrusted Confirm")).assertExists()
      composeTestRule.onNode(hasText("Rendered after push")).assertExists()
      composeTestRule.onNode(hasText("OK")).performClick()
      composeTestRule.waitForIdle()
      assertThat(viewportState.untrustedDialog.value).isNull()
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  /**
   * Regression test: `AetherHost` wraps its content and overlays in an outer `Box`, so placing
   * `AetherHost(..., modifier = Modifier.fillMaxSize())` inside a `Column` (e.g. an origin
   * session view) still lays out `UntrustedDialogOverlay` and `PipOverlay` with non-zero bounds.
   */
  @Test
  fun testUntrustedDialogAndPipOverlaysRenderInsideColumnAetherHost() {
    val stateStore = StateStore()
    val viewportState = com.google.aetherux.render.AetherHostState()
    val prevPip = com.google.aetherux.render.MediaSessions.pipSurface.value
    try {
      val root =
        uiNode("col_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
          it.addChildren(
            uiNode("col_btn", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn ->
              btn.setTextValue("Show Notice")
              btn.addActions(
                protoAction(
                  "onTap",
                  cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) { c ->
                    c.setDialogParams(
                      com.google.aetherux.protocol.DialogParams.newBuilder()
                        .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.ALERT)
                        .setTitle("Column Notice")
                        .setMessage("Visible inside Column")
                    )
                  },
                )
              )
            }
          )
        }
      applyTestScreen(viewportState, stateStore, root)
      composeTestRule.setContent {
        Column(modifier = Modifier.fillMaxSize()) {
          androidx.compose.material3.Text("Host Header")
          AetherHost(
            viewportState = viewportState,
            stateStore = stateStore,
            modifier = Modifier.fillMaxSize(),
          )
        }
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasText("Host Header")).assertIsDisplayed()
      composeTestRule.onNode(hasText("Show Notice")).performClick()
      composeTestRule.waitForIdle()

      composeTestRule.onNode(hasText("Column Notice")).assertIsDisplayed()
      composeTestRule.onNode(hasText("Visible inside Column")).assertIsDisplayed()
      composeTestRule.onNode(hasText("Dismiss")).performClick()
      composeTestRule.waitForIdle()
      assertThat(viewportState.untrustedDialog.value).isNull()

      com.google.aetherux.render.MediaSessions.pipSurface.value = {
        androidx.compose.material3.Text("PiP Active")
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasText("PiP Active")).assertIsDisplayed()
    } finally {
      com.google.aetherux.render.MediaSessions.pipSurface.value = prevPip
      viewportState.close()
      stateStore.close()
    }
  }

  /**
   * A host that wraps its content (a banner-sized embed, `Modifier.fillMaxWidth()`) still shows the
   * whole untrusted notice: the overlay takes the room the host may use, not the height of the
   * short screen under it, so nothing of the notice is clipped.
   */
  @Test
  fun testUntrustedDialogIsNotClippedInAWrapContentAetherHost() {
    val stateStore = StateStore()
    val viewportState = com.google.aetherux.render.AetherHostState()
    try {
      val root =
        uiNode("wrap_root", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) {
          it.addChildren(
            uiNode("wrap_btn", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn ->
              btn.setTextValue("Short Screen")
              btn.addActions(
                protoAction(
                  "onTap",
                  cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) { c ->
                    c.setDialogParams(
                      com.google.aetherux.protocol.DialogParams.newBuilder()
                        .setDialogType(com.google.aetherux.protocol.DialogParams.DialogType.ALERT)
                        .setTitle("Wrapped Notice")
                        .setMessage("Whole notice visible")
                    )
                  },
                )
              )
            }
          )
        }
      applyTestScreen(viewportState, stateStore, root)
      composeTestRule.setContent {
        Column(modifier = Modifier.fillMaxSize()) {
          AetherHost(
            viewportState = viewportState,
            stateStore = stateStore,
            modifier = Modifier.fillMaxWidth(),
          )
        }
      }
      composeTestRule.waitForIdle()
      composeTestRule.onNode(hasText("Short Screen")).performClick()
      composeTestRule.waitForIdle()

      for (text in listOf("Wrapped Notice", "Whole notice visible", "Dismiss")) {
        val node = composeTestRule.onNode(hasText(text)).assertIsDisplayed().fetchSemanticsNode()
        // Laid out at its full size, none of it cut off by the host's bounds.
        assertWithMessage(text).that(node.boundsInRoot.height.toInt()).isEqualTo(node.size.height)
        assertWithMessage(text).that(node.size.height).isGreaterThan(0)
      }
      composeTestRule.onNode(hasText("Dismiss")).performClick()
      composeTestRule.waitForIdle()
      assertThat(viewportState.untrustedDialog.value).isNull()
    } finally {
      viewportState.close()
      stateStore.close()
    }
  }

  @Test
  fun testProtoDialogTogglesTargetNodeVisibility() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    fun dialog(open: Boolean, type: com.google.aetherux.protocol.DialogParams.DialogType) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
        it.setDialogParams(
          com.google.aetherux.protocol.DialogParams.newBuilder()
            .setDialogType(type)
            .setTargetNodeId("settings_dialog")
            .setOpen(open)
        )
      }

    handleProtoCommand(
      cmd = dialog(true, com.google.aetherux.protocol.DialogParams.DialogType.CUSTOM),
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(stateStore.getState("dialog.settings_dialog.open")).isEqualTo("true")

    handleProtoCommand(
      cmd = dialog(false, com.google.aetherux.protocol.DialogParams.DialogType.CUSTOM),
      stateStore = stateStore,
      scope = scope,
    )
    assertThat(stateStore.getState("dialog.settings_dialog.open")).isEqualTo("false")
  }

  /**
   * With `optional DialogType dialog_type = 1;` in `DialogParams` (Move 5 / Q4), a `DialogParams`
   * that names a target node and leaves `dialog_type` unset infers node-targeted dialog semantics
   * at runtime (matching iOS).
   */
  @Test
  fun testProtoDialogWithUnsetTypeInfersNodeTargetedWhenTargetNodeIdIsPresent() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_DIALOG) {
          it.setDialogParams(
            com.google.aetherux.protocol.DialogParams.newBuilder()
              .setTargetNodeId("settings_dialog")
              .setOpen(true)
          )
        },
      stateStore = stateStore,
      scope = scope,
    )

    assertThat(stateStore.getState("dialog.settings_dialog.open")).isEqualTo("true")
    assertThat(stateStore.getState("modal.settings_dialog.open")).isEqualTo("true")
  }

  @Test
  fun testProtoToggleClassWritesTheClassStateKey() {
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    fun toggle(explicit: Boolean?) {
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_TOGGLE_CLASS) {
            val params =
              com.google.aetherux.protocol.ToggleClassParams.newBuilder()
                .setTargetNodeId("card")
                .setClassName("selected")
            if (explicit != null) params.setToggle(explicit)
            it.setToggleClassParams(params)
          },
        stateStore = stateStore,
        scope = scope,
      )
    }

    // The `class.<node>.<class>` key is the contract the Rust cascade consumes: the core's
    // data-update path re-merges the node's classes whenever one of these keys changes.
    toggle(explicit = true)
    assertThat(stateStore.getState("class.card.selected")).isEqualTo("true")

    toggle(explicit = false)
    assertThat(stateStore.getState("class.card.selected")).isEqualTo("false")

    // Without an explicit `toggle` the command flips the current value.
    toggle(explicit = null)
    assertThat(stateStore.getState("class.card.selected")).isEqualTo("true")
    toggle(explicit = null)
    assertThat(stateStore.getState("class.card.selected")).isEqualTo("false")
  }

  @Test
  fun testProtoSetMetadataRetitlesTheActivity() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_METADATA) {
          it.setSetMetadataParams(
            com.google.aetherux.protocol.SetMetadataParams.newBuilder().setTitle("Checkout")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )

    // `sys.screen_title` has no production reader; the Activity title does.
    assertThat(context.title.toString()).isEqualTo("Checkout")
    viewportState.close()
  }

  /**
   * The host's Activity title is the host's: an untrusted route of the host app keeps its own
   * `sys.screen_title` but does not retitle the Activity, while an origin session's app (which owns
   * its screen) does.
   */
  @Test
  fun testProtoSetMetadataFromUntrustedRouteLeavesTheActivityTitle() {
    val context = composeTestRule.activity
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    fun setTitle(title: String) =
      cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SET_METADATA) {
        it.setSetMetadataParams(
          com.google.aetherux.protocol.SetMetadataParams.newBuilder().setTitle(title)
        )
      }
    context.title = "Host"

    val untrustedStore = StateStore()
    val untrusted = com.google.aetherux.render.AetherHostState()
    handleProtoCommand(
      cmd = setTitle("Spoofed"),
      stateStore = untrustedStore,
      scope = scope,
      context = context,
      viewportState = untrusted,
    )
    assertThat(untrustedStore.getState("sys.screen_title")).isEqualTo("Spoofed")
    assertThat(context.title.toString()).isEqualTo("Host")

    val sessionStore = StateStore()
    val session =
      com.google.aetherux.render.AetherHostState().apply {
        sessionOrigin = "https://session.example"
      }
    handleProtoCommand(
      cmd = setTitle("Session App"),
      stateStore = sessionStore,
      scope = scope,
      context = context,
      viewportState = session,
    )
    assertThat(context.title.toString()).isEqualTo("Session App")

    untrusted.close()
    session.close()
    untrustedStore.close()
    sessionStore.close()
  }

  @Test
  fun testProtoClipboardWritesReadsAndBlocksReadOnUntrustedRoute() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    val clipboard =
      context.getSystemService(android.content.Context.CLIPBOARD_SERVICE)
        as android.content.ClipboardManager

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
          it.setClipboardParams(
            com.google.aetherux.protocol.ClipboardParams.newBuilder()
              .setAction(com.google.aetherux.protocol.ClipboardParams.Action.WRITE)
              .setText("proto clipboard payload")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString())
      .isEqualTo("proto clipboard payload")

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
          it.setClipboardParams(
            com.google.aetherux.protocol.ClipboardParams.newBuilder()
              .setAction(com.google.aetherux.protocol.ClipboardParams.Action.READ)
              .setTargetStateKey("pasted")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    assertThat(stateStore.getState("pasted")).isEqualTo("proto clipboard payload")

    // Reading the clipboard from an untrusted route is refused: the command is skipped (the
    // commands after it still run, as on iOS and web) and nothing is read.
    viewportState.isTrusted = false
    stateStore.setState("pasted", "untouched")
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
          it.setClipboardParams(
            com.google.aetherux.protocol.ClipboardParams.newBuilder()
              .setAction(com.google.aetherux.protocol.ClipboardParams.Action.READ)
              .setTargetStateKey("pasted")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    assertThat(stateStore.getState("pasted")).isEqualTo("untouched")

    // Writing without a user gesture is blocked too (as on iOS and web): a route acting on its own
    // must not replace what the user copied.
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
          it.setClipboardParams(
            com.google.aetherux.protocol.ClipboardParams.newBuilder()
              .setAction(com.google.aetherux.protocol.ClipboardParams.Action.WRITE)
              .setText("untrusted payload")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString())
      .isEqualTo("proto clipboard payload")

    // So is the share sheet: no chooser is started.
    org.robolectric.Shadows.shadowOf(context).clearNextStartedActivities()
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
          it.setShareParams(
            com.google.aetherux.protocol.ShareParams.newBuilder().setText("untrusted share")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    assertThat(org.robolectric.Shadows.shadowOf(context).nextStartedActivity).isNull()

    // After a user gesture, an untrusted route may write the clipboard; sharing would use the
    // gesture up, so one tap opens at most one share sheet.
    viewportState.userActivation.notifyGesture()
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CLIPBOARD) {
          it.setClipboardParams(
            com.google.aetherux.protocol.ClipboardParams.newBuilder()
              .setAction(com.google.aetherux.protocol.ClipboardParams.Action.WRITE)
              .setText("copied after a tap")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    assertThat(clipboard.primaryClip?.getItemAt(0)?.text?.toString())
      .isEqualTo("copied after a tap")
    assertThat(viewportState.userActivation.consume()).isTrue()
    assertThat(viewportState.userActivation.isActive()).isFalse()
    viewportState.close()
  }

  @Test
  fun testProtoCameraDeliversAdapterResultAndPassesOptionsThrough() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    var seenOptions: com.google.aetherux.adapter.CameraOptions? = null
    com.google.aetherux.adapter.DeviceHardware.cameraAdapter =
      object : com.google.aetherux.adapter.CameraAdapter {
        override fun scanQrCode(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {
          seenOptions = options
          onResult("https://aether.dev/scanned")
        }

        override fun capturePhoto(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {
          onResult(null)
        }
      }

    try {
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CAMERA) {
            it.setCameraParams(
              com.google.aetherux.protocol.CameraParams.newBuilder()
                .setAction(com.google.aetherux.protocol.CameraParams.Action.SCAN_QR)
                .setFacing(com.google.aetherux.protocol.CameraParams.Facing.FACING_FRONT)
                .setQuality(0.5f)
                .setAllowEditing(false)
                .setTargetStateKey("scan_result")
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )

      // The adapter's result is written to target_state_key when scanQrCode completes.
      assertThat(stateStore.getState("scan_result")).isEqualTo("https://aether.dev/scanned")
      assertThat(seenOptions).isNotNull()
      assertThat(seenOptions!!.facing).isEqualTo("front")
      assertThat(seenOptions.quality).isEqualTo(0.5f)
      assertThat(seenOptions.allowEditing).isFalse()
    } finally {
      com.google.aetherux.adapter.DeviceHardware.cameraAdapter = null
    }
    viewportState.close()
  }

  @Test
  fun testProtoCameraIsBlockedOnUntrustedRoute() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    var adapterCalled = false
    com.google.aetherux.adapter.DeviceHardware.cameraAdapter =
      object : com.google.aetherux.adapter.CameraAdapter {
        override fun scanQrCode(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {
          adapterCalled = true
          onResult("leaked")
        }

        override fun capturePhoto(
          options: com.google.aetherux.adapter.CameraOptions,
          onResult: (String?) -> Unit,
        ) {
          adapterCalled = true
          onResult("leaked")
        }
      }

    try {
      // Refused on an untrusted route: skipped without reaching the adapter.
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_CAMERA) {
            it.setCameraParams(
              com.google.aetherux.protocol.CameraParams.newBuilder()
                .setAction(com.google.aetherux.protocol.CameraParams.Action.SCAN_QR)
                .setTargetStateKey("scan_result")
            )
          },
        stateStore = stateStore,
        scope = scope,
        viewportState = viewportState,
      )
      assertThat(adapterCalled).isFalse()
      assertThat(stateStore.getState("scan_result")).isNull()
    } finally {
      com.google.aetherux.adapter.DeviceHardware.cameraAdapter = null
    }
    viewportState.close()
  }

  @Test
  fun testProtoShareStartsASendChooser() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    // Share is trusted-only; a default viewport is trusted.
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
          it.setShareParams(
            com.google.aetherux.protocol.ShareParams.newBuilder()
              .setTitle("Aether")
              .setText("Look at this")
              .setUrl("https://aether.dev")
              .setDialogTitle("Send to")
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    viewportState.close()

    val started = org.robolectric.Shadows.shadowOf(context).nextStartedActivity
    assertThat(started).isNotNull()
    assertThat(started.action).isEqualTo(android.content.Intent.ACTION_CHOOSER)
    val inner =
      started.getParcelableExtra(
        android.content.Intent.EXTRA_INTENT,
        android.content.Intent::class.java,
      )
    assertThat(inner).isNotNull()
    assertThat(inner!!.action).isEqualTo(android.content.Intent.ACTION_SEND)
    assertThat(inner.getStringExtra(android.content.Intent.EXTRA_TEXT))
      .isEqualTo("Look at this\nhttps://aether.dev")
  }

  @Test
  fun testProtoShareFilesWritesSanitizedFileProviderUriAndSupportsMultipleFiles() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val job = kotlinx.coroutines.Job()
    val scope = kotlinx.coroutines.CoroutineScope(job)

    val pngBytes = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47)
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
          it.setShareParams(
            com.google.aetherux.protocol.ShareParams.newBuilder()
              .setTitle("Inline Image")
              .setDialogTitle("Share Photo")
              .addFiles(
                com.google.aetherux.protocol.ShareFile.newBuilder()
                  .setFilename("../../etc/passwd/photo")
                  .setMimeType("image/png")
                  .setData(com.google.aetherux.protocol.UpbByteString.copyFrom(pngBytes))
              )
          )
        },
      stateStore = stateStore,
      scope = scope,
      context = context,
      viewportState = viewportState,
    )
    val deadline1 = System.currentTimeMillis() + 5000
    while (job.children.any { it.isActive } && System.currentTimeMillis() < deadline1) {
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      Thread.sleep(10)
    }
    org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()

    val started = org.robolectric.Shadows.shadowOf(context).nextStartedActivity
    assertThat(started).isNotNull()
    assertThat(started.action).isEqualTo(android.content.Intent.ACTION_CHOOSER)
    val inner =
      started.getParcelableExtra(
        android.content.Intent.EXTRA_INTENT,
        android.content.Intent::class.java,
      )
    assertThat(inner).isNotNull()
    assertThat(inner!!.action).isEqualTo(android.content.Intent.ACTION_SEND)
    assertThat(inner.type).isEqualTo("image/png")
    assertThat(inner.flags and android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION).isNotEqualTo(0)
    val streamUri =
      inner.getParcelableExtra(
        android.content.Intent.EXTRA_STREAM,
        android.net.Uri::class.java,
      )
    assertThat(streamUri).isNotNull()
    assertThat(streamUri!!.scheme).isEqualTo("content")
    assertThat(streamUri.authority).endsWith(".aether_share_provider")
    assertThat(streamUri.lastPathSegment).isEqualTo("photo.png")
    assertThat(inner.clipData).isNotNull()

    // Multi-file share uses ACTION_SEND_MULTIPLE with common MIME type.
    val job2 = kotlinx.coroutines.Job()
    val scope2 = kotlinx.coroutines.CoroutineScope(job2)
    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
          it.setShareParams(
            com.google.aetherux.protocol.ShareParams.newBuilder()
              .setTitle("Bundle")
              .addFiles(
                com.google.aetherux.protocol.ShareFile.newBuilder()
                  .setFilename("a.png")
                  .setMimeType("image/png")
                  .setData(com.google.aetherux.protocol.UpbByteString.copyFrom(pngBytes))
              )
              .addFiles(
                com.google.aetherux.protocol.ShareFile.newBuilder()
                  .setFilename("b.jpg")
                  .setMimeType("image/jpeg")
                  .setData(com.google.aetherux.protocol.UpbByteString.copyFrom(byteArrayOf(0xFF.toByte(), 0xD8.toByte())))
              )
          )
        },
      stateStore = stateStore,
      scope = scope2,
      context = context,
      viewportState = viewportState,
    )
    val deadline2 = System.currentTimeMillis() + 5000
    while (job2.children.any { it.isActive } && System.currentTimeMillis() < deadline2) {
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      Thread.sleep(10)
    }
    org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
    viewportState.close()

    val started2 = org.robolectric.Shadows.shadowOf(context).nextStartedActivity
    assertThat(started2).isNotNull()
    val inner2 =
      started2.getParcelableExtra(
        android.content.Intent.EXTRA_INTENT,
        android.content.Intent::class.java,
      )
    assertThat(inner2).isNotNull()
    assertThat(inner2!!.action).isEqualTo(android.content.Intent.ACTION_SEND_MULTIPLE)
    assertThat(inner2.type).isEqualTo("image/*")
    val uris =
      inner2.getParcelableArrayListExtra(
        android.content.Intent.EXTRA_STREAM,
        android.net.Uri::class.java,
      )
    assertThat(uris).hasSize(2)
    assertThat(inner2.clipData?.itemCount).isEqualTo(2)
  }

  @Test
  fun testProtoShareFileUrlFetchesWithAuthOnTrustedAndBlocksDisallowedOnUntrusted() {
    val context = composeTestRule.activity
    val stateStore = StateStore()
    val prevFactory = urlConnectionFactory
    val requestedUrls = mutableListOf<String>()
    urlConnectionFactory = { url ->
      requestedUrls.add(url.toString())
      object : java.net.HttpURLConnection(url) {
        override fun disconnect() {}
        override fun usingProxy(): Boolean = false
        override fun connect() {}
        override fun getResponseCode(): Int = 200
        override fun getContentType(): String = "image/png"
        override fun getInputStream(): java.io.InputStream =
          java.io.ByteArrayInputStream(byteArrayOf(1, 2, 3, 4))
      }
    }
    try {
      val trustedVp = trustedViewportState().apply { serverBaseUrl = "https://mail.example.com" }
      val job = kotlinx.coroutines.Job()
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
            it.setShareParams(
              com.google.aetherux.protocol.ShareParams.newBuilder()
                .setTitle("Attachment")
                .addFiles(
                  com.google.aetherux.protocol.ShareFile.newBuilder()
                    .setFilename("inline.png")
                    .setUrl("/api/gmail/attachment?id=42")
                )
            )
          },
        stateStore = stateStore,
        scope = kotlinx.coroutines.CoroutineScope(job),
        context = context,
        viewportState = trustedVp,
      )
      val deadline = System.currentTimeMillis() + 5000
      while (job.children.any { it.isActive } && System.currentTimeMillis() < deadline) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        Thread.sleep(10)
      }
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      trustedVp.close()

      assertThat(requestedUrls).containsExactly("https://mail.example.com/api/gmail/attachment?id=42")
      val started = org.robolectric.Shadows.shadowOf(context).nextStartedActivity
      assertThat(started).isNotNull()

      // Untrusted route with user activation: disallowed URL and file:// must not fetch.
      requestedUrls.clear()
      val untrustedVp =
        AetherHostState().apply {
          isTrusted = false
          allowedRpc = emptyList()
          serverBaseUrl = "https://mail.example.com"
        }
      untrustedVp.userActivation.notifyGesture()
      val job2 = kotlinx.coroutines.Job()
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
            it.setShareParams(
              com.google.aetherux.protocol.ShareParams.newBuilder()
                .addFiles(
                  com.google.aetherux.protocol.ShareFile.newBuilder()
                    .setFilename("secret.png")
                    .setMimeType("image/png")
                    .setUrl("/api/gmail/attachment?id=42")
                )
                .addFiles(
                  com.google.aetherux.protocol.ShareFile.newBuilder()
                    .setFilename("passwd.txt")
                    .setMimeType("text/plain")
                    .setUrl("file:///etc/passwd")
                )
            )
          },
        stateStore = stateStore,
        scope = kotlinx.coroutines.CoroutineScope(job2),
        context = context,
        viewportState = untrustedVp,
      )
      val deadline2 = System.currentTimeMillis() + 5000
      while (job2.children.any { it.isActive } && System.currentTimeMillis() < deadline2) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        Thread.sleep(10)
      }
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      // User activation must have been consumed by the share attempt.
      assertThat(untrustedVp.userActivation.consume()).isFalse()
      untrustedVp.close()
      assertThat(requestedUrls).isEmpty()
      assertThat(org.robolectric.Shadows.shadowOf(context).nextStartedActivity).isNull()

      // Network/open failure inside urlConnectionFactory must not crash or cancel the parent job.
      urlConnectionFactory = { throw java.io.IOException("network down") }
      val trustedVp2 = trustedViewportState().apply { serverBaseUrl = "https://mail.example.com" }
      val job3 = kotlinx.coroutines.Job()
      handleProtoCommand(
        cmd =
          cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SHARE) {
            it.setShareParams(
              com.google.aetherux.protocol.ShareParams.newBuilder()
                .addFiles(
                  com.google.aetherux.protocol.ShareFile.newBuilder()
                    .setFilename("offline.png")
                    .setUrl("/api/gmail/attachment?id=99")
                )
                .addFiles(
                  com.google.aetherux.protocol.ShareFile.newBuilder()
                    .setFilename("fallback.txt")
                    .setMimeType("text/plain")
                    .setData(com.google.aetherux.protocol.UpbByteString.copyFromUtf8("ok"))
                )
            )
          },
        stateStore = stateStore,
        scope = kotlinx.coroutines.CoroutineScope(job3),
        context = context,
        viewportState = trustedVp2,
      )
      val deadline3 = System.currentTimeMillis() + 5000
      while (job3.children.any { it.isActive } && System.currentTimeMillis() < deadline3) {
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
        Thread.sleep(10)
      }
      org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
      trustedVp2.close()
      assertThat(job3.isCancelled).isFalse()
      val started3 = org.robolectric.Shadows.shadowOf(context).nextStartedActivity
      assertThat(started3).isNotNull()
    } finally {
      urlConnectionFactory = prevFactory
    }
  }

  @Test
  fun testProtoSerializeFormCollectsNamedFieldsFromTheArena() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())

    val form =
      uiNode("signup", com.google.aetherux.protocol.NodeType.NODE_TYPE_BOX) { b ->
        b.addChildren(
          uiNode("email_field", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) { i ->
            i.setFormFieldName("email")
          }
        )
        b.addChildren(
          uiNode("plan_field", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) { i ->
            i.setFormFieldName("plan")
          }
        )
        // A checkbox binds through `input_state_key`, like every toggle, slider and picker.
        b.addChildren(
          uiNode("tos_box", com.google.aetherux.protocol.NodeType.NODE_TYPE_CHECKBOX) { c ->
            c.setFormFieldName("tos").setInputStateKey("signup_tos")
          }
        )
      }
    applyTestScreen(viewportState, stateStore, form)
    stateStore.setState("email", "ada@example.com")
    stateStore.setState("plan", "pro")
    stateStore.setState("signup_tos", "true")

    handleProtoCommand(
      cmd =
        cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SERIALIZE_FORM) {
          it.setSerializeFormParams(
            com.google.aetherux.protocol.SerializeFormParams.newBuilder()
              .setFormNodeId("signup")
              .setTargetStateKey("submitted")
          )
        },
      stateStore = stateStore,
      scope = scope,
      viewportState = viewportState,
    )

    // The same JSON object web and iOS produce, keys sorted, values as strings.
    val expected = "{\"email\":\"ada@example.com\",\"plan\":\"pro\",\"tos\":\"true\"}"
    assertThat(stateStore.getState("submitted")).isEqualTo(expected)
    // `target_binding` defaults to `$form` even when a `target_state_key` is also set.
    assertThat(stateStore.getState("\$form")).isEqualTo(expected)
    viewportState.close()
  }

  /** The JSON form encoding is deterministic (sorted keys) and RFC 8259 escaped. */
  @Test
  fun testFormDataJsonSortsKeysAndEscapesValues() {
    assertThat(com.google.aetherux.render.formDataJson(mapOf("b" to "2", "a" to "x\"y\n")))
      .isEqualTo("{\"a\":\"x\\\"y\\n\",\"b\":\"2\"}")
    assertThat(com.google.aetherux.render.formDataJson(emptyMap())).isEqualTo("{}")
  }

  /**
   * `<form id="login" onSubmit>` holding a text field and -- inside a row -- a submit button.
   * Tapping the button serialises the enclosing form into `__form_login` as JSON and fires the
   * form's typed `onSubmit`, even though the form is not the button's direct parent.
   */
  @Test
  fun testSubmitButtonSerializesEnclosingFormAndFiresItsOnSubmit() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()

    val form =
      uiNode(
        "login",
        com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK,
        protoActions = listOf(protoAction("onSubmit", setStateCmd("submitted_form", "login"))),
      ) { f ->
        f.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_FORM)
        f.addChildren(
          uiNode("user_field", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) { i ->
            i.setFormFieldName("user").setTextValue("ada")
          }
        )
        f.addChildren(
          uiNode("actions", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { row ->
            row.addChildren(
              uiNode("go", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn ->
                btn.setButtonType(com.google.aetherux.protocol.ButtonType.BUTTON_TYPE_SUBMIT)
                btn.addChildren(
                  uiNode("go_label", com.google.aetherux.protocol.NodeType.NODE_TYPE_TEXT) { t ->
                    t.setTextValue("Sign in")
                  }
                )
              }
            )
          }
        )
      }
    applyTestScreen(viewportState, stateStore, form)

    composeTestRule.setContent {
      AetherHost(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()
    composeTestRule.onNode(hasText("Sign in")).performClick()
    composeTestRule.waitForIdle()

    assertThat(stateStore.getState("__form_login")).isEqualTo("{\"user\":\"ada\"}")
    assertThat(stateStore.getState("submitted_form")).isEqualTo("login")
    viewportState.close()
  }

  /**
   * Controls on an untrusted route read back the sandboxed key they write (`controlReadKey`), form
   * collection reads through the same gate, and the implicit `"default"` form never collects or
   * resets fields inside a named `<form>`. Mirrors iOS
   * `testFormControlsAndMembershipStayIsolatedAndGated`.
   */
  @Test
  fun testFormControlsAndMembershipStayIsolatedAndGated() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    viewportState.isTrusted = false

    val root =
      uiNode("screen", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { s ->
        s.addChildren(
          uiNode("login", com.google.aetherux.protocol.NodeType.NODE_TYPE_STACK) { f ->
            f.setSemanticTag(com.google.aetherux.protocol.SemanticTag.SEMANTIC_TAG_FORM)
            f.addChildren(
              uiNode("user_field", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) { i ->
                i.setFormFieldName("user").setInputStateKey("login.user").setTextValue("anon")
              }
            )
          }
        )
        s.addChildren(
          uiNode("outside_field", com.google.aetherux.protocol.NodeType.NODE_TYPE_INPUT) { i ->
            i.setFormFieldName("outside").setInputStateKey("outside.key").setTextValue("orig")
          }
        )
        s.addChildren(
          uiNode("gated_cb", com.google.aetherux.protocol.NodeType.NODE_TYPE_CHECKBOX) { c ->
            c.setFormFieldName("opt_in")
              .setInputStateKey("storage.opt_in")
              .setTextValue("false")
              .setLabel("Opt in")
          }
        )
        s.addChildren(
          uiNode("outside_submit", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn ->
            btn
              .setButtonType(com.google.aetherux.protocol.ButtonType.BUTTON_TYPE_SUBMIT)
              .setTextValue("Submit Default")
          }
        )
        s.addChildren(
          uiNode("outside_reset", com.google.aetherux.protocol.NodeType.NODE_TYPE_BUTTON) { btn ->
            btn
              .setButtonType(com.google.aetherux.protocol.ButtonType.BUTTON_TYPE_RESET)
              .setTextValue("Reset Default")
          }
        )
      }
    applyTestScreen(viewportState, stateStore, root)
    stateStore.setState("login.user", "ada")
    stateStore.setState("outside.key", "edited")

    composeTestRule.setContent {
      AetherHost(viewportState = viewportState, stateStore = stateStore)
    }
    composeTestRule.waitForIdle()

    // 1. Toggling an untrusted `storage.` checkbox twice writes `sandbox.storage.opt_in` and reads
    // it back via `observeControlState`, so the second click unchecks instead of sticking on true.
    composeTestRule.onNode(hasText("Opt in")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("storage.opt_in")).isNull()
    assertThat(stateStore.getState("sandbox.storage.opt_in")).isEqualTo("true")

    composeTestRule.onNode(hasText("Opt in")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("sandbox.storage.opt_in")).isEqualTo("false")

    composeTestRule.onNode(hasText("Opt in")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("sandbox.storage.opt_in")).isEqualTo("true")

    // 2. Submitting the implicit `"default"` form collects unassigned fields (reading the
    // sandboxed `storage.opt_in`) and skips `<form id="login">` members.
    composeTestRule.onNode(hasText("Submit Default")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("__form_default"))
      .isEqualTo("{\"opt_in\":\"true\",\"outside\":\"edited\"}")

    // 3. Resetting `"default"` restores unassigned fields and leaves `<form id="login">` intact.
    composeTestRule.onNode(hasText("Reset Default")).performClick()
    composeTestRule.waitForIdle()
    assertThat(stateStore.getState("outside.key")).isEqualTo("orig")
    assertThat(stateStore.getState("sandbox.storage.opt_in")).isEqualTo("false")
    assertThat(stateStore.getState("login.user")).isEqualTo("ada")
    viewportState.close()
  }

  @Test
  fun testProtoScrollNodeMovesTheRegisteredScrollState() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val scrollState = androidx.compose.foundation.ScrollState(initial = 0)
    ScrollRegistry.registerNodeScrollState("feed", scrollState)

    try {
      withAwaitedScope { scope ->
        handleProtoCommand(
          cmd =
            cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SCROLL_NODE) {
              it.setScrollNodeParams(
                com.google.aetherux.protocol.ScrollNodeParams.newBuilder()
                  .setTargetNodeId("feed")
                  .setY(240f)
                  .setAnimated(false)
              )
            },
          stateStore = stateStore,
          scope = scope,
          viewportState = viewportState,
        )
      }
      assertThat(scrollState.value).isEqualTo(240)
    } finally {
      ScrollRegistry.unregisterNodeScrollTarget("feed")
    }
    viewportState.close()
  }

  /**
   * The collapsing header's math replays `conformance/testdata/collapsing_header_vectors.json`
   * (§13): per-family metrics, then height, collapsed fraction and snap targets after every step.
   */
  @Test
  fun collapsingHeaderMatchesTheSharedVectors() {
    val suffix = "conformance/testdata/collapsing_header_vectors.json"
    val file =
      listOf(File(suffix), File("../../$suffix"), File("../../../$suffix")).firstOrNull {
        it.isFile
      }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isFile && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    val v = org.json.JSONObject(file.readText())
    val m = com.google.aetherux.render.CollapsingHeaderMath
    val metrics = v.getJSONArray("metrics")
    for (i in 0 until metrics.length()) {
      val c = metrics.getJSONObject(i)
      assertWithMessage("metrics $c")
        .that(m.metrics(c.getInt("variant"), c.getString("family") == "apple"))
        .isEqualTo(c.getDouble("expanded").toFloat() to c.getDouble("collapsed").toFloat())
    }
    val tol = v.getDouble("tolerance").toFloat()
    val sequences = v.getJSONArray("sequences")
    for (i in 0 until sequences.length()) {
      val c = sequences.getJSONObject(i)
      val behavior = c.getInt("behavior")
      val e = c.getDouble("expanded").toFloat()
      val col = c.getDouble("collapsed").toFloat()
      var height = e
      var offset = 0f
      val steps = c.getJSONArray("steps")
      for (j in 0 until steps.length()) {
        val s = steps.getJSONObject(j)
        val next = s.optDouble("offset", Double.NaN).toFloat()
        val delta = if (next.isFinite()) next - offset else 0f
        height = m.height(behavior, e, col, next, height, delta)
        offset = if (next.isFinite()) maxOf(next, 0f) else 0f
        assertWithMessage("height $c step $s").that(height).isWithin(tol).of(s.getDouble("height").toFloat())
        assertWithMessage("fraction $c step $s")
          .that(m.fraction(behavior, e, col, height))
          .isWithin(1e-4f)
          .of(s.getDouble("fraction").toFloat())
        val snapHeight = if (s.has("snap_height")) s.getDouble("snap_height").toFloat() else null
        assertWithMessage("snap_height $s").that(m.snapHeight(behavior, e, col, height)).isEqualTo(snapHeight)
        if (behavior != m.ENTER_ALWAYS) {
          val snapOffset = if (s.has("snap_offset")) s.getDouble("snap_offset").toFloat() else null
          assertWithMessage("snap_offset $s").that(m.snapOffset(behavior, e, col, offset)).isEqualTo(snapOffset)
        }
      }
    }
    val requests = v.getJSONArray("requests")
    for (i in 0 until requests.length()) {
      val c = requests.getJSONObject(i)
      val (e, col) = m.metrics(c.getInt("variant"), c.getString("family") == "apple")
      val got =
        m.fractionRequest(
          c.getInt("behavior"),
          e,
          col,
          c.optDouble("offset", Double.NaN).toFloat(),
          c.optDouble("extent", Double.NaN).toFloat(),
          c.optDouble("height", Double.NaN).toFloat(),
          c.optDouble("requested", Double.NaN).toFloat(),
        )
      val expected =
        if (c.isNull("result")) {
          null
        } else {
          val r = c.getJSONObject("result")
          if (r.has("scroll_to")) {
            com.google.aetherux.render.CollapsingHeaderMath.FractionRequest.ScrollTo(
              r.getDouble("scroll_to").toFloat()
            )
          } else {
            com.google.aetherux.render.CollapsingHeaderMath.FractionRequest.Height(
              r.getDouble("height").toFloat()
            )
          }
        }
      assertWithMessage("request $c").that(got).isEqualTo(expected)
    }
  }

  @Test
  fun sheetDetentsMatchTheSharedVectors() {
    val suffix = "conformance/testdata/sheet_detent_vectors.json"
    val file =
      listOf(File(suffix), File("../../$suffix"), File("../../../$suffix")).firstOrNull {
        it.isFile
      }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isFile && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    val v = org.json.JSONObject(file.readText())
    val m = com.google.aetherux.render.SheetDetentMath
    val resolve = v.getJSONArray("resolve")
    for (i in 0 until resolve.length()) {
      val c = resolve.getJSONObject(i)
      val arr = c.getJSONArray("detents")
      val detents =
        (0 until arr.length()).map { j ->
          val d = arr.getJSONObject(j)
          when {
            d.has("fraction") -> com.google.aetherux.render.SheetDetentSpec.Fraction(d.getDouble("fraction"))
            d.has("height_dp") -> com.google.aetherux.render.SheetDetentSpec.HeightDp(d.getDouble("height_dp"))
            else -> com.google.aetherux.render.SheetDetentSpec.FitContent
          }
        }
      val peek = if (c.has("peek_fraction")) c.getDouble("peek_fraction") else null
      val got = m.resolveDetents(detents, peek, c.getDouble("viewport_height"), c.getDouble("content_height"))
      val exp = c.getJSONArray("expected")
      assertThat(got).hasSize(exp.length())
      for (j in got.indices) {
        assertWithMessage("resolve $c [$j]").that(got[j]).isWithin(1e-4).of(exp.getDouble(j))
      }
    }
    val nearest = v.getJSONArray("nearest")
    for (i in 0 until nearest.length()) {
      val c = nearest.getJSONObject(i)
      val hArr = c.getJSONArray("heights")
      val heights = (0 until hArr.length()).map { hArr.getDouble(it) }
      val expected = if (c.isNull("expected")) null else c.getInt("expected")
      assertWithMessage("nearest $c")
        .that(
          m.nearestDetent(
            heights,
            c.getDouble("current_height"),
            c.getDouble("velocity_y"),
            c.getString("family") == "apple",
            c.getBoolean("dismissible"),
          )
        )
        .isEqualTo(expected)
    }
    val ind = v.getJSONArray("drag_indicator")
    for (i in 0 until ind.length()) {
      val c = ind.getJSONObject(i)
      val explicit = if (c.has("explicit")) c.getBoolean("explicit") else null
      assertWithMessage("indicator $c")
        .that(m.showDragIndicator(explicit, c.getInt("detent_count"), c.getString("family") == "apple"))
        .isEqualTo(c.getBoolean("expected"))
    }
    val bg = v.getJSONArray("background_interaction")
    for (i in 0 until bg.length()) {
      val c = bg.getJSONObject(i)
      val upTo = if (c.has("up_to")) c.getInt("up_to") else null
      assertWithMessage("bg $c")
        .that(m.allowsBackgroundInteraction(c.getBoolean("modal"), c.getInt("active_index"), upTo))
        .isEqualTo(c.getBoolean("expected"))
    }
  }

  @Test
  fun rangeSliderMathMatchesTheSharedVectors() {
    val suffix = "conformance/testdata/range_slider_vectors.json"
    val file =
      listOf(File(suffix), File("../../$suffix"), File("../../../$suffix")).firstOrNull {
        it.isFile
      }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isFile && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    val v = org.json.JSONObject(file.readText())
    val m = com.google.aetherux.render.RangeSliderMath
    val clamp = v.getJSONArray("clamp")
    for (i in 0 until clamp.length()) {
      val c = clamp.getJSONObject(i)
      val (s, e) =
        m.clampRange(
          c.getDouble("start"),
          c.getDouble("end"),
          c.getDouble("min"),
          c.getDouble("max"),
          c.getDouble("step"),
          c.getDouble("min_distance"),
          c.getBoolean("moved_start"),
        )
      assertWithMessage("clamp $c start").that(s).isWithin(1e-4).of(c.getDouble("expected_start"))
      assertWithMessage("clamp $c end").that(e).isWithin(1e-4).of(c.getDouble("expected_end"))
    }
    val step = v.getJSONArray("step")
    for (i in 0 until step.length()) {
      val c = step.getJSONObject(i)
      val (s, e) =
        m.stepRange(
          c.getDouble("start"),
          c.getDouble("end"),
          c.getDouble("min"),
          c.getDouble("max"),
          c.getDouble("step"),
          c.getDouble("min_distance"),
          c.getBoolean("thumb_start"),
          c.getInt("delta_steps"),
        )
      assertWithMessage("step $c start").that(s).isWithin(1e-4).of(c.getDouble("expected_start"))
      assertWithMessage("step $c end").that(e).isWithin(1e-4).of(c.getDouble("expected_end"))
    }
  }

  /**
   * Gesture physics replays `conformance/testdata/gesture_vectors.json` (§31) in both families:
   * bounds (clamp / rubber band), fling projection, release targets and snap indices, and pinch
   * limits. Android itself is the Material family.
   */
  @Test
  fun gesturePhysicsMatchesTheSharedVectors() {
    val suffix = "conformance/testdata/gesture_vectors.json"
    val file =
      listOf(File(suffix), File("../../$suffix"), File("../../../$suffix")).firstOrNull {
        it.isFile
      }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isFile && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    val v = org.json.JSONObject(file.readText())
    val g = com.google.aetherux.render.GesturePhysics
    assertThat(v.getJSONObject("platforms").getString("android")).isEqualTo("material")
    val tol = v.getJSONObject("tolerance")
    fun org.json.JSONObject.num(k: String): Double? = if (has(k) && !isNull(k)) getDouble(k) else null
    val families = listOf("material" to false, "apple" to true)
    val bounds = v.getJSONArray("bounds")
    for (i in 0 until bounds.length()) {
      val c = bounds.getJSONObject(i)
      for ((name, apple) in families) {
        val got =
          g.applyBounds(
            c.getDouble("value"),
            c.num("min"),
            c.num("max"),
            c.getInt("behavior"),
            c.num("coefficient"),
            apple,
            dimension = c.num("dimension"),
          )
        assertWithMessage("bounds $c $name")
          .that(got)
          .isWithin(tol.getDouble("position"))
          .of(c.getJSONObject("expected").getDouble(name))
      }
    }
    val projection = v.getJSONArray("projection")
    for (i in 0 until projection.length()) {
      val c = projection.getJSONObject(i)
      for ((name, apple) in families) {
        val got = c.getDouble("position") + g.flingDistance(c.getDouble("velocity"), apple)
        assertWithMessage("projection $c $name")
          .that(got)
          .isWithin(tol.getDouble("projection"))
          .of(c.getJSONObject("expected").getDouble(name))
      }
    }
    val release = v.getJSONArray("release")
    for (i in 0 until release.length()) {
      val c = release.getJSONObject(i)
      val pts = c.getJSONArray("snap_points").let { a -> List(a.length()) { a.getDouble(it).toFloat() } }
      val indices = mutableListOf<Int>()
      for ((name, apple) in families) {
        val got =
          g.releaseTarget(c.getDouble("position"), c.getDouble("velocity"), pts, c.num("min"), c.num("max"), apple)
        val want = c.getJSONObject("expected").opt(name)
        if (want == null || want == org.json.JSONObject.NULL) {
          assertWithMessage("release $c $name").that(got).isNull()
          continue
        }
        want as org.json.JSONObject
        assertWithMessage("release $c $name").that(got).isNotNull()
        assertWithMessage("release target $c $name")
          .that(got!!.first)
          .isWithin(tol.getDouble("position"))
          .of(want.getDouble("target"))
        val index = if (want.isNull("index")) -1 else want.getInt("index")
        assertWithMessage("release index $c $name").that(got.second).isEqualTo(index)
        indices += got.second
      }
      if (c.getBoolean("same_index")) assertThat(indices.distinct().size).isAtMost(1)
    }
    val fractions = v.getJSONArray("snap_fractions")
    for (i in 0 until fractions.length()) {
      val c = fractions.getJSONObject(i)
      fun floats(k: String) = c.getJSONArray(k).let { a -> List(a.length()) { a.getDouble(it).toFloat() } }
      assertWithMessage("snap_fractions $c")
        .that(g.resolveSnapPoints(floats("points"), floats("fractions"), c.getDouble("size").toFloat()))
        .isEqualTo(floats("expected"))
    }
    val pinch = v.getJSONArray("pinch")
    for (i in 0 until pinch.length()) {
      val c = pinch.getJSONObject(i)
      assertWithMessage("pinch $c")
        .that(g.pinchScale(c.getDouble("start"), c.getDouble("gesture_scale"), c.num("min"), c.num("max")))
        .isWithin(1e-9)
        .of(c.getDouble("expected"))
    }
    // Pinch / rotation bounds and their settle targets (§31.4), per family.
    val transform = v.getJSONArray("transform")
    for (i in 0 until transform.length()) {
      val c = transform.getJSONObject(i)
      for ((name, _) in families) {
        val start = c.getDouble("start")
        val delta = c.getDouble("delta")
        val behavior = c.getInt("behavior")
        val got =
          if (c.getString("kind") == "scale") {
            g.boundedScale(start, delta, c.num("min"), c.num("max"), behavior)
          } else {
            g.boundedRotation(start, delta, c.num("min"), c.num("max"), behavior)
          }
        val want = c.getJSONObject("expected").getJSONObject(name)
        assertWithMessage("transform $c $name")
          .that(got)
          .isWithin(tol.getDouble("transform"))
          .of(want.getDouble("value"))
        assertWithMessage("transform settle $c $name")
          .that(g.transformSettleTarget(got, c.num("min"), c.num("max")))
          .isEqualTo(want.num("settle"))
      }
    }
  }

  /**
   * Springs replay `conformance/testdata/spring_vectors.json` (§30): both platform families'
   * preset tables, spec resolution, sampled trajectories and settle times, plus the timing a spring
   * track resolves to and the Compose spec it animates with.
   */
  @Test
  fun springsMatchTheSharedVectors() {
    val suffix = "conformance/testdata/spring_vectors.json"
    val file =
      listOf(File(suffix), File("../../$suffix"), File("../../../$suffix")).firstOrNull {
        it.isFile
      }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isFile && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    val v = org.json.JSONObject(file.readText())
    val m = com.google.aetherux.render.SpringMath
    val codes = v.getJSONObject("preset_codes")
    val presets = v.getJSONObject("presets")
    for (family in listOf("material", "apple")) {
      val table = presets.getJSONObject(family)
      for (name in table.keys()) {
        val want = table.getJSONObject(name)
        val (z, k) = m.presetValues(codes.getInt(name), apple = family == "apple")
        assertWithMessage("$family $name stiffness").that(k).isWithin(1e-3).of(want.getDouble("stiffness"))
        assertWithMessage("$family $name damping").that(z).isWithin(1e-9).of(want.getDouble("damping_ratio"))
      }
    }
    val resolve = v.getJSONArray("resolve")
    for (i in 0 until resolve.length()) {
      val c = resolve.getJSONObject(i)
      val spec = c.getJSONObject("spec")
      fun opt(k: String): Float? = if (spec.has(k)) spec.getDouble(k).toFloat() else null
      val fields =
        com.google.aetherux.render.SpringFields(
          preset = spec.optInt("preset", 0),
          stiffness = opt("stiffness"),
          dampingRatio = opt("damping_ratio"),
          mass = opt("mass"),
          restThreshold = opt("rest_threshold"),
        )
      val got =
        m.resolve(fields, c.getBoolean("effects_property"), apple = c.getString("family") == "apple")
      val name = c.getString("name")
      if (c.isNull("want")) {
        assertWithMessage(name).that(got).isNull()
        continue
      }
      val w = c.getJSONObject("want")
      assertWithMessage(name).that(got).isNotNull()
      assertWithMessage("$name stiffness").that(got!!.stiffness).isWithin(1e-3).of(w.getDouble("stiffness"))
      assertWithMessage("$name damping").that(got.dampingRatio).isWithin(1e-6).of(w.getDouble("damping_ratio"))
      assertWithMessage("$name mass").that(got.mass).isWithin(1e-6).of(w.getDouble("mass"))
      assertWithMessage("$name rest").that(got.restThreshold).isWithin(1e-6).of(w.getDouble("rest_threshold"))
    }
    fun params(c: org.json.JSONObject) =
      com.google.aetherux.render.SpringMath.Params(
        c.getDouble("stiffness"),
        c.getDouble("damping_ratio"),
        c.getDouble("mass"),
        c.optDouble("rest_threshold", 0.001),
      )
    val samples = v.getJSONArray("samples")
    for (i in 0 until samples.length()) {
      val c = samples.getJSONObject(i)
      val pts = c.getJSONArray("samples")
      for (s in 0 until pts.length()) {
        val row = pts.getJSONArray(s)
        val (x, vel) = m.state(params(c), c.getDouble("initial_velocity"), row.getDouble(0) / 1000.0)
        assertWithMessage("${c.getString("name")} x at ${row.getDouble(0)}").that(x).isWithin(1e-4).of(row.getDouble(1))
        assertWithMessage("${c.getString("name")} v at ${row.getDouble(0)}").that(vel).isWithin(1e-3).of(row.getDouble(2))
      }
    }
    val settle = v.getJSONArray("settle")
    for (i in 0 until settle.length()) {
      val c = settle.getJSONObject(i)
      val got = m.settleMs(params(c), c.getDouble("initial_velocity"))
      assertWithMessage(c.getString("name")).that(got.toDouble()).isWithin(1.0).of(c.getDouble("settle_ms"))
    }
    // A spring track's timing: its settle time, with the track's delay; the AnimationConfig's
    // spring applies only to tracks without their own duration or curve.
    val track =
      com.google.aetherux.render.TypedAnimationTrack(
        propertyCode = 3,
        propertyName = "translateX",
        stops = emptyList(),
        delayMs = 40,
        transitionOnChange = true,
        spring = com.google.aetherux.render.SpringFields(preset = 1),
      )
    val timing = com.google.aetherux.render.TransitionMath.resolveTrackTiming(track, null, 0, 0, "", 0)
    assertThat(timing.spring).isEqualTo(m.resolve(com.google.aetherux.render.SpringFields(preset = 1), false))
    assertThat(timing.durationMs).isEqualTo(m.settleMs(timing.spring!!))
    assertThat(timing.delayMs).isEqualTo(40)
    val inherits = track.copy(spring = null)
    val fromConfig =
      com.google.aetherux.render.TransitionMath.resolveTrackTiming(
        inherits, com.google.aetherux.render.SpringFields(preset = 3), 0, 0, "", 0,
      )
    assertThat(fromConfig.spring?.dampingRatio).isEqualTo(0.6)
    val ownCurve =
      com.google.aetherux.render.TransitionMath.resolveTrackTiming(
        inherits.copy(curve = "linear"), com.google.aetherux.render.SpringFields(preset = 3), 0, 0, "", 0,
      )
    assertThat(ownCurve.spring).isNull()
    // Opacity's platform default is the effects spring.
    val fade = track.copy(propertyCode = 1)
    assertThat(
        com.google.aetherux.render.TransitionMath.resolveTrackTiming(fade, null, 0, 0, "", 0).spring?.stiffness
      )
      .isEqualTo(1600.0)
    assertThat(m.floatSpec(timing, 100f)).isInstanceOf(androidx.compose.animation.core.SpringSpec::class.java)
  }

  /**
   * Declarative transitions replay `conformance/testdata/transition_vectors.json` (§17): curve
   * parsing, the Compose easing actually used (CSS keywords, `cubic-bezier`), timing fallback and
   * batch end.
   */
  @Test
  fun transitionsMatchTheSharedVectors() {
    val suffix = "conformance/testdata/transition_vectors.json"
    val file =
      listOf(File(suffix), File("../../$suffix"), File("../../../$suffix")).firstOrNull {
        it.isFile
      }
        ?: System.getenv("TEST_SRCDIR")?.let { srcDir ->
          File(srcDir).walkTopDown().firstOrNull {
            it.isFile && it.path.replace('\\', '/').endsWith(suffix)
          }
        }
        ?: File(suffix)
    val v = org.json.JSONObject(file.readText())
    val m = com.google.aetherux.render.TransitionMath
    val curves = v.getJSONArray("curves")
    assertThat(curves.length()).isAtLeast(15)
    for (i in 0 until curves.length()) {
      val c = curves.getJSONObject(i)
      val name = c.getString("curve")
      val pts = m.parseCurve(name)
      val want = c.getJSONArray("points")
      for (k in 0 until 4) {
        assertWithMessage("$name point $k")
          .that(pts[k].toDouble())
          .isWithin(1e-6)
          .of(want.getDouble(k))
      }
      val easing = com.google.aetherux.render.resolveComposeEasing(name)
      val samples = c.getJSONArray("samples")
      for (s in 0 until samples.length()) {
        val t = samples.getJSONArray(s).getDouble(0).toFloat()
        val y = samples.getJSONArray(s).getDouble(1)
        assertWithMessage("$name at $t").that(easing.transform(t).toDouble()).isWithin(1e-4).of(y)
      }
    }
    val timing = v.getJSONArray("timing")
    for (i in 0 until timing.length()) {
      val c = timing.getJSONObject(i)
      val tr = c.getJSONObject("track")
      val an = c.getJSONObject("animation")
      val want = c.getJSONObject("want")
      val got =
        m.resolveTiming(
          tr.optInt("duration_ms"),
          tr.optInt("delay_ms"),
          tr.optString("curve"),
          an.optInt("duration_ms"),
          an.optInt("delay_ms"),
          an.optString("curve"),
          c.getInt("transition_duration_ms"),
        )
      assertWithMessage(c.getString("name"))
        .that(got)
        .isEqualTo(
          com.google.aetherux.render.TransitionMath.Timing(
            want.getInt("duration_ms"),
            want.getInt("delay_ms"),
            want.getString("curve"),
          )
        )
    }
    val batches = v.getJSONArray("batches")
    for (i in 0 until batches.length()) {
      val c = batches.getJSONObject(i)
      val started = c.getJSONArray("started")
      val list =
        (0 until started.length()).map {
          started.getJSONArray(it).getInt(0) to started.getJSONArray(it).getInt(1)
        }
      assertWithMessage(c.getString("name")).that(m.batchEndMs(list)).isEqualTo(c.getInt("end_ms"))
    }
  }

  /** The scroll primitives replay `core/src/scroll_primitives.rs`'s vectors (§13). */
  @Test
  fun scrollPrimitivesMatchTheSharedVectors() {
    val p = com.google.aetherux.render.ScrollPrimitives
    val three = floatArrayOf(0f, 100f, 110f, 210f, 220f, 320f)
    data class A(val spans: FloatArray, val s: Float, val e: Float, val snap: Int, val want: Int)
    val active =
      listOf(
        A(three, 0f, 150f, p.SNAP_NONE, 0),
        A(three, 99f, 249f, p.SNAP_NONE, 0),
        A(three, 100f, 250f, p.SNAP_NONE, 1),
        A(three, 105f, 255f, p.SNAP_START, 1),
        A(three, 60f, 210f, p.SNAP_CENTER, 1),
        A(three, 30f, 180f, p.SNAP_CENTER, 0),
        A(three, 31f, 181f, p.SNAP_CENTER, 1),
        A(floatArrayOf(0f, 100f), 200f, 300f, p.SNAP_NONE, -1),
        A(floatArrayOf(0f, 100f), 200f, 300f, p.SNAP_CENTER, -1),
        A(floatArrayOf(), 0f, 100f, p.SNAP_NONE, -1),
      )
    for ((i, v) in active.withIndex()) {
      assertWithMessage("active $i").that(p.activeItem(v.spans, v.s, v.e, v.snap)).isEqualTo(v.want)
    }
    data class L(
      val s: Float,
      val e: Float,
      val off: Float,
      val vp: Float,
      val content: Float,
      val align: String,
      val want: Float,
    )
    val align =
      listOf(
        L(300f, 400f, 0f, 200f, 1000f, "start", 300f),
        L(300f, 400f, 0f, 200f, 1000f, "center", 250f),
        L(300f, 400f, 0f, 200f, 1000f, "end", 200f),
        L(900f, 1000f, 0f, 200f, 1000f, "start", 800f),
        L(0f, 100f, 500f, 200f, 1000f, "center", 0f),
        L(300f, 400f, 250f, 200f, 1000f, "nearest", 250f),
        L(300f, 400f, 350f, 200f, 1000f, "nearest", 300f),
        L(300f, 400f, 0f, 200f, 1000f, "nearest", 200f),
        L(50f, 100f, 0f, 200f, 150f, "end", 0f),
      )
    for ((i, v) in align.withIndex()) {
      assertWithMessage("align $i")
        .that(p.alignOffset(v.s, v.e, v.off, v.vp, v.content, v.align))
        .isEqualTo(v.want)
    }
    assertThat(p.nextAutoAdvance(0, 3, false)).isEqualTo(1)
    assertThat(p.nextAutoAdvance(2, 3, false)).isEqualTo(-1)
    assertThat(p.nextAutoAdvance(2, 3, true)).isEqualTo(0)
    assertThat(p.nextAutoAdvance(0, 1, true)).isEqualTo(-1)
    assertThat(p.nextAutoAdvance(0, 0, true)).isEqualTo(-1)
    assertThat(p.resolveAlign("", p.SNAP_CENTER)).isEqualTo("center")
    assertThat(p.resolveAlign("", p.SNAP_NONE)).isEqualTo("start")
    assertThat(p.clampIndex(9, 4)).isEqualTo(3)
    assertThat(p.clampIndex(-2, 4)).isEqualTo(0)
    assertThat(p.clampIndex(0, 0)).isEqualTo(-1)
    // `SCROLL_LINK_VECTORS` (§13).
    for ((input, want) in
      listOf(
        Triple(0f, 600f, 1800f) to (0f to 0f),
        Triple(300f, 600f, 1800f) to (300f to 0.25f),
        Triple(1200f, 600f, 1800f) to (1200f to 1f),
        Triple(-40f, 600f, 1800f) to (0f to 0f),
        Triple(1260f, 600f, 1800f) to (1200f to 1f),
        Triple(12f, 600f, 400f) to (0f to 0f),
        Triple(123.456f, 600f, 1600f) to (123.5f to 0.1235f),
        Triple(1f, 100f, 103f) to (1f to 0.3333f),
      )) {
      val got = p.scrollLink(input.first, input.second, input.third)
      assertWithMessage("scrollLink $input").that(got.first).isWithin(1e-4f).of(want.first)
      assertWithMessage("scrollLink $input").that(got.second).isWithin(1e-5f).of(want.second)
    }
    // `SCROLL_LINK_RTL_VECTORS` (§13): (position, viewport, content, origin) -> (offset, progress).
    for ((v, want) in
      listOf(
        floatArrayOf(0f, 300f, 1000f, 0f) to (0f to 0f),
        floatArrayOf(350f, 300f, 1000f, 0f) to (350f to 0.5f),
        floatArrayOf(700f, 300f, 1000f, 0f) to (700f to 1f),
        floatArrayOf(-40f, 300f, 1000f, 0f) to (0f to 0f),
        floatArrayOf(760f, 300f, 1000f, 0f) to (700f to 1f),
        floatArrayOf(0f, 300f, 1000f, 1f) to (0f to 0f),
        floatArrayOf(-350f, 300f, 1000f, 1f) to (350f to 0.5f),
        floatArrayOf(-700f, 300f, 1000f, 1f) to (700f to 1f),
        floatArrayOf(25f, 300f, 1000f, 1f) to (0f to 0f),
        floatArrayOf(-780f, 300f, 1000f, 1f) to (700f to 1f),
        floatArrayOf(700f, 300f, 1000f, 2f) to (0f to 0f),
        floatArrayOf(350f, 300f, 1000f, 2f) to (350f to 0.5f),
        floatArrayOf(175f, 300f, 1000f, 2f) to (525f to 0.75f),
        floatArrayOf(0f, 300f, 1000f, 2f) to (700f to 1f),
        floatArrayOf(740f, 300f, 1000f, 2f) to (0f to 0f),
        floatArrayOf(-30f, 300f, 1000f, 2f) to (700f to 1f),
        floatArrayOf(0f, 300f, 200f, 2f) to (0f to 0f),
        floatArrayOf(-10f, 300f, 200f, 1f) to (0f to 0f),
      )) {
      val logical = p.logicalScrollPosition(v[0], v[1], v[2], true, v[3].toInt())
      val got = p.scrollLink(logical, v[1], v[2])
      val label = "rtl ${v.toList()}"
      assertWithMessage(label).that(got.first).isWithin(1e-4f).of(want.first)
      assertWithMessage(label).that(got.second).isWithin(1e-5f).of(want.second)
      assertWithMessage(label)
        .that(p.logicalScrollPosition(v[0], v[1], v[2], false, v[3].toInt()))
        .isEqualTo(v[0])
    }
    // `SCROLL_TRANSITION_PHASE_VECTORS` / `SCROLL_TRANSITION_VALUE_VECTORS` (§13).
    for ((v, want) in
      listOf(
        floatArrayOf(100f, 200f, 0f, 600f) to 0f,
        floatArrayOf(-50f, 50f, 0f, 600f) to -0.5f,
        floatArrayOf(550f, 650f, 0f, 600f) to 0.5f,
        floatArrayOf(-25f, 75f, 0f, 600f) to -0.25f,
        floatArrayOf(-100f, 0f, 0f, 600f) to -1f,
        floatArrayOf(600f, 700f, 0f, 600f) to 1f,
        floatArrayOf(-900f, -800f, 0f, 600f) to -1f,
        floatArrayOf(-200f, 1000f, 0f, 600f) to 0f,
        floatArrayOf(-300f, 500f, 0f, 600f) to -0.1667f,
        floatArrayOf(200f, 1000f, 0f, 600f) to 0.3333f,
        floatArrayOf(950f, 1050f, 1000f, 1600f) to -0.5f,
        floatArrayOf(300f, 300f, 0f, 600f) to 0f,
        floatArrayOf(-10f, -10f, 0f, 600f) to -1f,
        floatArrayOf(0f, 100f, 0f, 0f) to 0f,
      )) {
      assertWithMessage("phase ${v.toList()}")
        .that(p.scrollTransitionPhase(v[0], v[1], v[2], v[3]))
        .isWithin(1e-5f)
        .of(want)
    }
    data class StValue(val phase: Float, val id: Float, val l: Float?, val t: Float?, val want: Float)
    for (v in
      listOf(
        StValue(0f, 1f, 0.3f, 0.3f, 1f),
        StValue(-0.5f, 1f, 0.3f, 0.3f, 0.65f),
        StValue(0.25f, 0f, -20f, 20f, 5f),
        StValue(-0.25f, 0f, -20f, 20f, -5f),
        StValue(1f, 1f, null, 0.5f, 0.5f),
        StValue(-1f, 1f, null, 0.5f, 1f),
        StValue(-2f, 0f, 30f, 30f, 30f),
      )) {
      assertWithMessage("value $v").that(p.scrollTransitionValue(v.phase, v.id, v.l, v.t))
        .isWithin(1e-5f)
        .of(v.want)
    }
    // `LAZY_OFFSET_VECTORS` (§13): sizes (null = never laid out), first index, first offset,
    // spacing, paddings, viewport, can scroll back / forward -> (offset, extent).
    data class Lazy(
      val sizes: List<Float?>,
      val first: Int,
      val firstOffset: Float,
      val spacing: Float,
      val before: Float,
      val after: Float,
      val viewport: Float,
      val back: Boolean,
      val fwd: Boolean,
      val want: Pair<Float, Float>?,
    )
    val mixed = listOf(100f, 40f, 200f, 40f, 100f, 40f)
    for (v in
      listOf(
        Lazy(mixed, 2, 30f, 8f, 0f, 0f, 100f, true, true, 186f to 460f),
        Lazy(mixed, 2, 31f, 8f, 0f, 0f, 100f, true, true, 187f to 460f),
        Lazy(mixed, 3, 0f, 8f, 0f, 0f, 100f, true, true, 364f to 460f),
        Lazy(listOf(null, null, 40f, 60f, 50f, null), 2, 10f, 0f, 16f, 16f, 120f, true, true,
          110f to 212f),
        Lazy(mixed, 0, 0f, 8f, 0f, 0f, 100f, false, true, 0f to 460f),
        Lazy(mixed, 4, 2f, 8f, 0f, 0f, 100f, true, false, 460f to 460f),
        Lazy(listOf(20f, 20f), 0, 0f, 4f, 0f, 0f, 300f, false, false, 0f to 0f),
        Lazy(listOf(null, null), 0, 0f, 0f, 0f, 0f, 300f, false, true, null),
      )) {
      val measured = HashMap<Int, Float>()
      v.sizes.forEachIndexed { i, size -> if (size != null) measured[i] = size }
      val got =
        p.lazyListOffset(
          measured, v.sizes.size, v.first, v.firstOffset, v.spacing, v.before, v.after,
          v.viewport, v.back, v.fwd,
        )
      assertWithMessage("lazy $v").that(got).isEqualTo(v.want)
    }
  }

  /**
   * An index `SCROLL_NODE` clamps the index, takes the snap alignment by default and auto-advances
   * to the last item when it does not loop (§13).
   */
  @Test
  fun indexScrollNodeDrivesTheRegisteredController() {
    val stateStore = StateStore()
    val viewportState = trustedViewportState()
    val calls = mutableListOf<Pair<Int, String>>()
    val controller =
      com.google.aetherux.render.ScrollItemController(
        snapMode = com.google.aetherux.render.ScrollPrimitives.SNAP_CENTER,
        count = { 3 },
        scrollTo = { index, align, _ -> synchronized(calls) { calls.add(index to align) } },
      )
    com.google.aetherux.render.ScrollItemControllers.register(viewportState, "shelf", controller)
    try {
      withAwaitedScope { scope ->
        handleProtoCommand(
          cmd =
            cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SCROLL_NODE) {
              it.setScrollNodeParams(
                com.google.aetherux.protocol.ScrollNodeParams.newBuilder()
                  .setTargetNodeId("shelf")
                  .setItemIndex(9)
              )
            },
          stateStore = stateStore,
          scope = scope,
          viewportState = viewportState,
        )
      }
      assertThat(calls).containsExactly(2 to "center")
      calls.clear()
      withAwaitedScope { scope ->
        handleProtoCommand(
          cmd =
            cmd(com.google.aetherux.protocol.CommandType.COMMAND_TYPE_SCROLL_NODE) {
              it.setScrollNodeParams(
                com.google.aetherux.protocol.ScrollNodeParams.newBuilder()
                  .setTargetNodeId("shelf")
                  .setItemIndex(0)
                  .setAlign("start")
                  .setAutoAdvanceIntervalMs(5)
              )
            },
          stateStore = stateStore,
          scope = scope,
          viewportState = viewportState,
        )
      }
      assertThat(calls).containsExactly(0 to "start", 1 to "start", 2 to "start").inOrder()
    } finally {
      com.google.aetherux.render.ScrollItemControllers.unregister(
        viewportState,
        "shelf",
        controller,
      )
    }
    viewportState.close()
  }
}
